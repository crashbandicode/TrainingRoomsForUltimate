//! Switch side of the recording worker. Decisions live in `engine::rr_host`, which the host tests compile.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::engine::macros::InputFrame;
use crate::engine::rr_host::{self, Tick};
use crate::model::flow::{self, NameStep};
use crate::model::input_delay::MappedInputs;
use crate::runtime::macros::named_macros::fighter_label;
use crate::runtime::scene;

pub(crate) const NAME_TOKEN: u64 = 1 << 62;
static NAME_ASKED: AtomicBool = AtomicBool::new(false);
const NOTICE_ID: u8 = 0x2C;
const NOTICE_COLOR: [u8; 4] = [255, 255, 255, 255];

pub fn on_chords(session: crate::runtime::scene::Session, cpu: super::recorder::Body, record: bool, play_player: bool, play_cpu: bool) {
    if !(record || play_player || play_cpu) { return; }
    let Some(origin) = rr_host::Work::current().filter(|work| work.session == session) else { return };
    // A Record that starts keeps both fighters as they are now: the start save is where the macro starts
    // (RECORDING-REDESIGN, "Start save"), and the macro keeps the recorded role's speed (PLAY-MOMENTUM).
    if record && rr_host::capture_role() == 0 {
        let Some(ticket) = rr_host::CaptureStart::issue(origin) else { return; };
        // SAFETY: the chord step runs on the game thread with the CPU body already resolved for that chord.
        if !unsafe { record_start(ticket, Some(cpu), None) } { return; }
    }
    if origin.live() && crate::runtime::scene::receipt() == Some(session) {
        rr_host::on_chords(record, play_player, play_cpu);
    }
}

/// A placement supplies its accepted poses and reads both capture seeds from this pass.
///
/// # Safety
/// Native game thread.
pub(super) unsafe fn placed_record_start(ticket: rr_host::CaptureStart, start: rr_host::RecordStart) -> bool {
    if !record_start_live(ticket) { return false; }
    record_start(ticket, super::recorder::cpu_body(), Some(start))
}

unsafe fn seed_both(session: scene::Session, cpu: Option<super::recorder::Body>, store: impl Fn(usize, Option<crate::engine::macros::ReplayFrame>)) {
    if scene::receipt() != Some(session) { return; }
    for (slot, body) in [super::recorder::body_of(0), cpu].into_iter().enumerate() {
        if scene::receipt() != Some(session) { return; }
        let frame = if let Some(body) = body {
            let actor = super::placement::Actor { origin: session, accessor: body.accessor, object: body.object_id };
            if !actor.live() { return; }
            let module = &mut *(body.accessor as *mut smash::app::BattleObjectModuleAccessor);
            let Some(frame) = crate::runtime::macros::replay_capture::state_if_current(module, &|| actor.live()) else { return; };
            Some(frame)
        } else { None };
        if scene::receipt() != Some(session) { return; }
        store(slot, frame);
    }
}

/// FS-027 / FS-031: a Recording-page take is open (`rr_host::taking`), for the busy guards.
pub fn taking() -> bool {
    rr_host::taking()
}

/// Whether the worker's capture runs, so that a Record chord now stops it.
pub fn capturing() -> bool {
    rr_host::capture_role() != 0
}

/// Both role bodies as the game holds them at the Record chord: Player 1's (entry 0's active body) and the practice
/// CPU's (`cpu`, which the chord step resolved). Kind, pose and summed speed are read from the bodies now, never from
/// a frame-published pose or accessor. Native reads only; no allocation.
///
/// # Safety
/// Game thread; `cpu` was resolved this frame.
unsafe fn record_start(ticket: rr_host::CaptureStart, cpu: Option<super::recorder::Body>, placed: Option<rr_host::RecordStart>) -> bool {
    if !record_start_live(ticket) { return false; }
    let bodies = [super::recorder::body_of(0), cpu];
    let mut poses = [None; 2];
    let mut identities = [None; 2];
    let mut seeds = [None; 2];
    for (slot, body) in bodies.into_iter().enumerate() {
        let Some(body) = body else { continue; };
        let live = || record_body_live(ticket, body);
        if !live() { return false; }
        if placed.is_none() {
            poses[slot] = live_body(body, &live);
            if poses[slot].is_none() { return false; }
        }
        let kind = ((body.fighter + super::recorder::FIGHTER_KIND_FIELD) as *const i32).read();
        identities[slot] = super::move_names::fighter_id(body.accessor, kind);
        if !live() { return false; }
        let module = &mut *(body.accessor as *mut smash::app::BattleObjectModuleAccessor);
        seeds[slot] = crate::runtime::macros::replay_capture::state_if_current(module, &live);
        if seeds[slot].is_none() { return false; }
    }
    if !bodies.into_iter().flatten().all(|body| record_body_live(ticket, body)) || !record_start_live(ticket) {
        return false;
    }
    let start = placed.unwrap_or_else(|| rr_host::RecordStart::at_chord(poses));
    rr_host::post_record_start_for(ticket, start, identities, seeds)
}

fn record_start_live(ticket: rr_host::CaptureStart) -> bool {
    ticket.capture_start_live()
        && crate::runtime::scene::receipt() == Some(ticket.owner_session())
        && ticket.capture_start_live()
}

unsafe fn record_body_live(ticket: rr_host::CaptureStart, body: super::recorder::Body) -> bool {
    record_start_live(ticket)
        && super::placement::Actor { origin: ticket.owner_session(), accessor: body.accessor, object: body.object_id }.live()
        && ticket.capture_start_live()
}

/// A role body's kind, pose and summed speed, read from the game now (`None` without a body). The kind is the fighter
/// object's, as the save states record it; the speed is `fighter_speed`'s (the named layer's `snapshot_start`
/// reading), at rest when it is not finite. The kinetic rows are the named-macro unit's (R2-1): read only once that
/// unit's closure passed.
///
/// # Safety
/// Game thread; `body` was resolved this frame.
unsafe fn live_body(body: super::recorder::Body, live: &impl Fn() -> bool) -> Option<(rr_host::StartPose, (f32, f32))> {
    use crate::runtime::game::natives;
    let at = body.accessor;
    let fighter_kind = ((body.fighter + super::recorder::FIGHTER_KIND_FIELD) as *const i32).read();
    let situation_kind = natives::situation_kind(at);
    if !live() { return None; }
    let x = natives::pos_x(at);
    if !live() { return None; }
    let y = natives::pos_y(at);
    if !live() { return None; }
    let percent = natives::damage(at, 0);
    if !live() { return None; }
    let lr = natives::lr(at);
    if !live() { return None; }
    let (speed_x, speed_y) = fighter_speed_while(at, live).unwrap_or_default();
    if !live() { return None; }
    let pose = rr_host::StartPose {
        fighter_kind, situation_kind, x, y, percent, lr,
        start_state: crate::model::state::record::StartState::Standard,
    };
    let finite = |v: f32| if v.is_finite() { v } else { 0.0 };
    Some((pose, (finite(speed_x), finite(speed_y))))
}

/// The named-macro kinetic guards also cover these reads on a current training body.
pub(super) unsafe fn fighter_speed(accessor: usize) -> Option<(f32, f32)> {
    let origin = scene::receipt()?;
    let actor = super::placement::Actor::from_live_accessor(origin, accessor)?;
    fighter_speed_while(accessor, &|| actor.live())
}

pub(super) unsafe fn fighter_speed_while(accessor: usize, live: &dyn Fn() -> bool) -> Option<(f32, f32)> {
    use smash::app::{lua_bind::KineticModule, BattleObjectModuleAccessor};
    use smash::lib::lua_const::KINETIC_ENERGY_RESERVE_ATTRIBUTE_MAIN;
    if !crate::runtime::macros::ready() || accessor == 0 {
        return None;
    }
    let module = accessor as *mut BattleObjectModuleAccessor;
    let x = crate::model::state::read_while_current(live, || KineticModule::get_sum_speed_x(module, *KINETIC_ENERGY_RESERVE_ATTRIBUTE_MAIN))?;
    let y = crate::model::state::read_while_current(live, || KineticModule::get_sum_speed_y(module, *KINETIC_ENERGY_RESERVE_ATTRIBUTE_MAIN))?;
    Some((x, y))
}

#[inline(never)]
unsafe fn playback_actor(session: scene::Session, slot: usize) -> Option<super::placement::Actor> {
    let live = || scene::receipt() == Some(session);
    let entry = if slot == 0 { 0 } else { i32::from(super::cpu::primary_entry_now()) };
    let body = super::recorder::body_of_while(entry, &live)?;
    let actor = super::placement::Actor { origin: session, accessor: body.accessor, object: body.object_id };
    (actor.live() && super::states::fighter_accessor(slot) == body.accessor).then_some(actor)
}

/// PLAY-MOMENTUM (primary 2026-11-08 23:03Z, reading (b)): on the game frame a run's first input after its warp is
/// injected, the playing role gets the start speed it is owed (`rr_host::take_start_speed`): the recorded speed with
/// "Keep recorded speed", zero with "Start at rest". As the named layer's `apply_ready_speed`: x relative to the facing it
/// was recorded with; in the air the control energy's x and the gravity's y, on the ground the motion energy's x.
///
/// # Safety
/// Game thread.
unsafe fn apply_start_speed(session: scene::Session, role: crate::engine::library::Role) {
    use smash::app::{lua_bind::*, BattleObjectModuleAccessor};
    use smash::lib::lua_const::*;
    if scene::receipt() != Some(session) { return; }
    let Some(start) = rr_host::take_start_speed(role) else { return };
    // The kinetic rows (kinetic_get_energy and the two set_speed thunks) are the named-macro unit's (R2-1).
    if !crate::runtime::macros::ready() {
        return;
    }
    let slot = match role {
        crate::engine::library::Role::Player => 0,
        crate::engine::library::Role::Cpu => 1,
    };
    let Some(actor) = playback_actor(session, slot) else { return; };
    let live = || actor.live();
    use crate::model::state::read_while_current;
    let module = actor.accessor as *mut BattleObjectModuleAccessor;
    let Some(lr) = read_while_current(&live, || PostureModule::lr(module)) else { return; };
    let x = start.speed.0 * start.facing * lr;
    let Some(situation) = read_while_current(&live, || StatusModule::situation_kind(module)) else { return; };
    let air = situation == *SITUATION_KIND_AIR;
    if air {
        set_normal_speed(actor, module, *FIGHTER_KINETIC_ENERGY_ID_CONTROL, x);
        if !live() { return; }
        let gravity = KineticModule::get_energy(module, *FIGHTER_KINETIC_ENERGY_ID_GRAVITY)
            as *mut smash::app::FighterKineticEnergyGravity;
        if !gravity.is_null() && live() {
            FighterKineticEnergyGravity::set_speed(gravity, start.speed.1);
        }
    } else {
        set_normal_speed(actor, module, *FIGHTER_KINETIC_ENERGY_ID_MOTION, x);
    }
    #[cfg(feature = "diag")]
    {
        crate::runtime::diag_log::diagnostic(format_args!(
            "[RecordingHost] start_speed slot={slot} air={air} x={x} y={} pos_x={} sum_x={} sum_y={}",
            start.speed.1,
            read_while_current(&live, || PostureModule::pos_x(module)).unwrap_or(f32::NAN),
            read_while_current(&live, || KineticModule::get_sum_speed_x(module, *KINETIC_ENERGY_RESERVE_ATTRIBUTE_MAIN)).unwrap_or(f32::NAN),
            read_while_current(&live, || KineticModule::get_sum_speed_y(module, *KINETIC_ENERGY_RESERVE_ATTRIBUTE_MAIN)).unwrap_or(f32::NAN)
        ));
        OBSERVE[slot].store(8, core::sync::atomic::Ordering::Relaxed);
    }
}

/// Diag build: how many more injected frames of each role log their motion after a start speed (the PLAY-MOMENTUM Eden
/// row compares "Keep recorded speed" with "Start at rest").
#[cfg(feature = "diag")]
static OBSERVE: [core::sync::atomic::AtomicU8; 2] = [const { core::sync::atomic::AtomicU8::new(0) }; 2];

/// Diag build: one motion line of the role's run while `OBSERVE` lasts.
///
/// # Safety
/// Game thread.
#[cfg(feature = "diag")]
unsafe fn observe_start(session: scene::Session, role: crate::engine::library::Role) {
    use smash::app::{lua_bind::*, BattleObjectModuleAccessor};
    use smash::lib::lua_const::KINETIC_ENERGY_RESERVE_ATTRIBUTE_MAIN;
    let slot = match role {
        crate::engine::library::Role::Player => 0,
        crate::engine::library::Role::Cpu => 1,
    };
    let left = OBSERVE[slot].load(core::sync::atomic::Ordering::Relaxed);
    if left == 0 || !crate::runtime::macros::ready() {
        return;
    }
    let Some(actor) = playback_actor(session, slot) else { return; };
    let live = || actor.live();
    use crate::model::state::read_while_current;
    let accessor = actor.accessor;
    OBSERVE[slot].store(left - 1, core::sync::atomic::Ordering::Relaxed);
    let module = accessor as *mut BattleObjectModuleAccessor;
    crate::runtime::diag_log::diagnostic(format_args!(
        "[RecordingHost] start_observed slot={slot} n={} pos_x={} sum_x={} status={}",
        9 - left,
        read_while_current(&live, || PostureModule::pos_x(module)).unwrap_or(f32::NAN),
        read_while_current(&live, || KineticModule::get_sum_speed_x(module, *KINETIC_ENERGY_RESERVE_ATTRIBUTE_MAIN)).unwrap_or(f32::NAN),
        read_while_current(&live, || StatusModule::status_kind(module)).unwrap_or(-1)
    ));
}

#[cfg(not(feature = "diag"))]
unsafe fn observe_start(_session: scene::Session, _role: crate::engine::library::Role) {}

/// # Safety
/// Game thread; `module` is a live fighter's accessor.
unsafe fn set_normal_speed(actor: super::placement::Actor, module: *mut smash::app::BattleObjectModuleAccessor, energy_id: i32, x: f32) {
    use smash::app::lua_bind::{KineticEnergyNormal, KineticModule};
    if !actor.live() { return; }
    let energy = KineticModule::get_energy(module, energy_id) as *mut smash::app::KineticEnergyNormal;
    if !energy.is_null() && actor.live() {
        KineticEnergyNormal::set_speed(energy, &smash::phx::Vector2f { x, y: 0.0 });
    }
}

pub use rr_host::{cpu_playback, cpu_playback_blocks_drill, cpu_role_after_chord_for, cpu_role_control_for, cpu_role_phase_for, note_load, note_mash};
pub(crate) use rr_host::player_tint;

/// # Safety
/// `out` is null or the live mapped-input record for this poll.
pub unsafe fn cpu_role_poll_for(origin: scene::Session, out: *mut MappedInputs) -> bool {
    if out.is_null() {
        return false;
    }
    rr_host::cpu_role_poll_for(origin, unsafe { &mut *out })
}

/// The CPU run's frame for this game frame (the AI epilogue, game thread); its first one after a warp gets the start speed.
pub(crate) fn take_cpu_frame(session: scene::Session) -> Option<InputFrame> {
    let frame = rr_host::take_cpu_frame_seeded(|| unsafe { seed_both(session, super::recorder::cpu_body(), rr_host::play_seed); });
    if frame.is_some() {
        // SAFETY: called from the AI epilogue on the game thread (`recorder::host_cpu`).
        unsafe {
            observe_start(session, crate::engine::library::Role::Cpu);
            apply_start_speed(session, crate::engine::library::Role::Cpu);
        }
    }
    frame
}

/// # Safety
/// `out` is null or a live mapped-input record for this poll.
pub unsafe fn on_player_poll(session: scene::Session, out: *mut MappedInputs, poll: rr_host::PlayerPoll) {
    if rr_host::on_player_poll_seeded(out, poll, || seed_both(session, super::recorder::cpu_body(), rr_host::play_seed)) {
        observe_start(session, crate::engine::library::Role::Player);
        apply_start_speed(session, crate::engine::library::Role::Player);
    }
}

pub fn service() {
    // The boxes the frame emptied (a named load, a bound save) come back here to be dropped: the game never frees one.
    super::states::reap_posts();
    if let Some(live) = crate::runtime::published::live() {
        super::state_effects::refresh_aura_points(&live.states.buffs);
    }
    let root = Path::new(crate::model::storage::ROOT);
    if !crate::model::store::RECORDING_ROOT.ready(|| {
        root.is_dir() || {
            let _ = std::fs::create_dir_all(root);
            root.is_dir()
        }
    }) {
        return;
    }
    rr_host::reap_interrupted();
    let Some(origin) = rr_host::Work::current() else { return };
    take_mismatch_answer();
    let player = rr_host::live_pose(0).saved();
    let cpu = rr_host::live_pose(1).saved();
    if player.fighter_kind >= 0 {
        rr_host::set_role_fighter(crate::engine::library::Role::Player, player.fighter_kind);
    }
    if cpu.fighter_kind >= 0 {
        rr_host::set_role_fighter(crate::engine::library::Role::Cpu, cpu.fighter_kind);
    }
    rr_host::set_strip_sample(super::combo::strip_sample());
    rr_host::set_record_trim(super::recorder::settings().trim);
    rr_host::set_playback_indicator(super::recorder::settings().indicator);
    rr_host::set_playback_delay(super::recorder::settings().delay);
    if player.fighter_kind >= 0 {
        rr_host::set_fighter_label(&fighter_label(player.fighter_kind));
    }
    rr_host::play_track_service(root);
    // Migration first. Nothing records into the old numbered slots any more (rc.12 TR2), so it finds them empty.
    if !rr_host::migrated() {
        let tick = rr_host::service_at(root, &Default::default(), &rr_host::today(), player, cpu);
        if origin.live() { apply(&tick, origin); }
        sync_bound(root, origin);
        offer_drill_question(origin);
        return;
    }
    sync_bound(root, origin);
    sync_slots(root);
    place_commit(root);
    // The model decides what this pass does: a take's positions, then whatever waits.
    if let Some(tick) = rr_host::worker_tick(root, player, cpu) {
        if origin.live() { apply(&tick, origin); }
    }
    offer_drill_question(origin);
}

/// Change placement: the picker confirmed a placement on a save, and the worker writes the file and answers the
/// visit: the written pair, or that the write failed. The picker takes the answer only while that visit still waits;
/// it then starts the pair's one load itself, or puts both fighters back and says so.
/// Keep the pair's temporaries off the worker's separate `service_at` / `save_input` stack path.
#[inline(never)]
fn place_commit(root: &Path) {
    let Some((commit, save, relink)) = super::record_place::take_commit() else { return };
    match rr_host::commit_placement(root, &save, relink.as_deref(), commit) {
        rr_host::Placed::Refused { ticket, name } => {
            // A picker that could not be told still gets the refusal, from here.
            if !super::record_place::post_placed(ticket, None) {
                let mut text = String::new();
                let _ = crate::model::record_place::write_not_saved(&name, &mut text);
                super::notices::upsert(NOTICE_ID, "Input Recording", &text, 240, NOTICE_COLOR); // restriction: place-save-write
            }
        }
        rr_host::Placed::Saved { ticket, pair, notice } => {
            super::record_place::post_placed(ticket, Some(*pair));
            super::notices::upsert(NOTICE_ID, "Change placement", &notice, 240, NOTICE_COLOR);
        }
    }
}

/// Change placement: hand the save the worker read to the placement picker, as the picker shows a save.
fn place_open(origin: rr_host::Work, open: &rr_host::PlaceOpen) {
    use crate::model::record_place::{saved_fighter, Who};
    // As the Recording panels, by their one check: both practice fighters are there, and no record, playback or load
    // is in progress.
    let practice = crate::runtime::ui::facts::fact_practice_enabled();
    if let Some(text) = crate::runtime::ui::external::practice_wait(practice) {
        super::notices::upsert(NOTICE_ID, "Change placement", text, 240, NOTICE_COLOR);
        return;
    }
    let [p1, cpu] = [saved_fighter(&open.pair[0]), saved_fighter(&open.pair[1])];
    super::record_place::open_save(origin, super::record_place::SaveOpen {
        ticket: 0,
        save: open.save.clone(),
        relink: open.relink.clone(),
        name: open.name.clone(),
        saved: [p1.0, cpu.0],
        ledge: [p1.1, cpu.1],
        edit: if open.edit == crate::engine::library::Role::Cpu { Who::Cpu } else { Who::P1 },
        shared: open.shared,
        rule: super::recorder::settings().shared,
    });
}

/// Save writes the bound save; the save-state machine's active slot holds the bound save (RECORDING.md, "Save states
/// only warp").
fn sync_bound(root: &Path, origin: rr_host::Work) {
    let course = super::btt::COURSE.state();
    #[cfg(feature = "diag")]
    rr_host::write_saved_with(root, super::writer::diag_bound_hold);
    #[cfg(not(feature = "diag"))]
    rr_host::write_saved_with(root, || {});
    if !origin.live() { return; }
    if let Some((target, pair)) = rr_host::bound_sync_target(root) {
        super::states::post_bound(origin, target, pair);
    }
    if origin.live() && course & super::btt::CourseStart::MASK == super::btt::CourseStart::REBOUND {
        super::btt::COURSE.advance(course);
    }
}

/// rc.12 TR1: the macro each Playback Slot was last given (the worker's own record).
static HELD: std::sync::Mutex<[Option<String>; 5]> = std::sync::Mutex::new([None, None, None, None, None]);

/// Copy the index's Playback Slots on boot and after a change. A slot whose macro is gone is emptied.
fn sync_slots(root: &Path) {
    if !rr_host::migrated() {
        return;
    }
    let Some(announce) = rr_host::take_slots_dirty() else { return };
    let Ok(index) = crate::engine::library::RecordingIndex::load(root) else { return };
    let library = crate::engine::macros::Library::new(root.join(crate::engine::library::MACROS_DIR));
    let mut held = HELD.lock().unwrap();
    for (slot, wanted) in rr_host::slot_changes(index.slots(), &held) {
        let recording = wanted.as_deref().and_then(|id| library.load(id).ok());
        let result = rr_host::set_slot(slot, recording.as_ref());
        slot_copied(recording.as_ref().map_or("", |r| r.name.as_str()), slot, announce, result);
        held[slot] = wanted;
    }
}

/// Announce a Playback Slot change requested from the menu.
pub(crate) fn slot_copied(name: &str, slot: usize, announce: bool, result: Result<(), crate::model::recording::ImportRefusal>) {
    if !announce {
        return;
    }
    let text = match result {
        Ok(()) if name.is_empty() => format!("Playback Slot {} is empty now", slot + 1),
        Ok(()) => format!("{name} plays as Playback Slot {}", slot + 1),
        Err(error) => error.message(),
    };
    super::notices::upsert(NOTICE_ID, "Recording", &text, 240, NOTICE_COLOR);
}

fn take_mismatch_answer() {
    let Some((ticket, choice)) = crate::runtime::macros::named_macros::take_recording_fighter_choice() else {
        return;
    };
    let answer = match choice {
        Some(crate::engine::macro_ui::macro_panel::FighterChoice::Switch) => {
            rr_host::MismatchChoice::Switch
        }
        Some(crate::engine::macro_ui::macro_panel::FighterChoice::Keep) => rr_host::MismatchChoice::Keep,
        None => rr_host::MismatchChoice::Cancel,
    };
    if ticket == 0 {
        rr_host::answer_mismatch(answer);
    } else {
        rr_host::answer_drill(ticket, answer);
    }
}

fn open_mismatch(ask: &rr_host::MismatchAsk) -> bool {
    let recorded = if ask.recorded_kind >= 0 {
        fighter_label(ask.recorded_kind)
    } else {
        ask.recorded_label.clone()
    };
    let current = if ask.current_kind >= 0 {
        fighter_label(ask.current_kind)
    } else {
        ask.current_label.clone()
    };
    crate::runtime::macros::named_macros::open_recording_fighter_prompt(
        ask.drill_ticket, ask.role, recorded, current,
    )
}

fn offer_drill_question(origin: rr_host::Work) {
    // A refused open leaves the exact valid question pending until the current
    // modal is closed. No new selection or input is synthesized by the retry.
    if let Some(ask) = rr_host::unshown_drill_question(|| {
        origin.live() && crate::runtime::macros::named_macros::recording_drill_question_can_open()
    }) {
        if open_mismatch(&ask) { rr_host::note_drill_question_shown(ask.drill_ticket); }
    }
}

fn apply(tick: &Tick, origin: rr_host::Work) {
    if let Some(ask) = tick.mismatch.as_ref().filter(|ask| ask.drill_ticket == 0) {
        open_mismatch(ask);
    }
    if let Some(target) = tick.switch_mii {
        if !SWITCH_MII.post((origin, target)) {
            emit(&["screen=mismatch switch_mii=dropped".to_string()]);
        }
        crate::runtime::ui::worker::wake();
    } else if let Some(kind) = tick.switch_kind {
        // The roster admits it on the next game frame (`roster_requests`: the lock-free runtime); the answer was never used here.
        if tick.switch_player {
            crate::runtime::roster::roster_requests::request_player_kind(origin.session, kind as u32);
        } else {
            crate::runtime::roster::roster_requests::request_cpu_kind(origin.session, kind as u32);
        }
    }
    if let Some(name) = &tick.switch_name {
        if let Some(kind) = (0..128u32).find(|kind| {
            fighter_label(*kind as i32) == name.as_str()
        }).filter(|_| origin.live()) {
            crate::runtime::roster::roster_requests::request_player_kind(origin.session, kind);
        }
    }
    if let Some(home) = tick.home {
        super::states::request_preview_home(origin, home);
    }
    if let Some(id) = &tick.warp {
        if let Some(pair) = tick.warp_pair.clone() {
            super::states::request_named_load(origin, tick.warp_make_pass, *pair);
        } else {
            let root = std::path::Path::new(crate::model::storage::ROOT);
            let saves = crate::model::store::Store::<crate::engine::library::NamedSave>::new(
                root.join(crate::engine::library::SAVES_DIR),
            );
            if let Ok(save) = saves.load(id) {
                // Edit placement's offset for the playing role (primary 2026-11-08 #70 (a)).
                super::states::request_named_load(origin, tick.warp_make_pass, rr_host::warp_pair(save, tick.warp_place));
            } else {
                // No restore was asked for, so none will land.
                rr_host::warp_landed();
            }
        }
    }
    if let Some(open) = &tick.place {
        place_open(origin, open);
    }
    for text in &tick.notices {
        super::notices::upsert(NOTICE_ID, "Recording", text, 240, NOTICE_COLOR);
    }
    if let Some(offer) = &tick.keyboard {
        crate::runtime::macros::named_macros::offer_external_name_titled(
            NAME_TOKEN,
            offer.header,
            &offer.draft,
            "Name",
        );
        NAME_ASKED.store(true, Ordering::Release);
    }
    emit(&tick.diags);
}

/// A recording Switch for a CPU macro recorded on an exact Mii, waiting for the game callback.
static SWITCH_MII: hos_lock::Mailbox<(rr_host::Work, crate::engine::mii::replay::Target), 2> = hos_lock::Mailbox::new();

/// Game callback only, beside `named_macros::service_character_request`: the Switch goes to the existing replay-catalog
/// request with the macro's `playback_target()` (primary 2026-11-08 #54 (a)). The Mii machinery is used through its API
/// only; it waits while the CPU cannot reload, and the newest Switch wins.
pub fn service_switch_request() {
    let Ok(context) = crate::runtime::roster::character_roster::try_cpu_request_context() else { return; };
    if !crate::runtime::roster::character_roster::cpu_reload_ready_in(&context) {
        return;
    }
    let mut newest = None;
    SWITCH_MII.drain(|(origin, target)| { if rr_host::Work::live(origin) { newest = Some(target); } });
    let Some(target) = newest else { return };
    let accepted = crate::runtime::roster::character_roster::mii_replay::request_named_in(&context, target);
    #[cfg(feature = "diag")]
    crate::runtime::diag_log::diagnostic(format_args!(
        "[PracticeRecording] screen=mismatch switch_mii=1 kind={} accepted={}",
        target.kind(),
        u8::from(accepted)
    ));
    #[cfg(not(feature = "diag"))]
    let _ = accepted;
}

fn emit(lines: &[String]) {
    #[cfg(feature = "diag")]
    {
        for line in lines {
            crate::runtime::diag_log::diagnostic(format_args!("[PracticeRecording] {line}"));
        }
    }
    #[cfg(not(feature = "diag"))]
    let _ = lines;
}

pub(crate) fn take_typed_name() -> Option<String> {
    let name = crate::runtime::macros::named_macros::take_confirmed_name_for(NAME_TOKEN);
    if name.is_some() { NAME_ASKED.store(false, Ordering::Release); }
    name
}

/// One worker pass over the page's name draft (`flow::name_step`). True: the page's keyboard was cancelled.
pub(crate) fn settle_name(page: bool) -> bool {
    use crate::runtime::macros::named_macros;
    let asked = NAME_ASKED.load(Ordering::Acquire) && !named_macros::confirmed_name_waiting(NAME_TOKEN);
    let step = flow::name_step(page, asked, named_macros::external_name_open(NAME_TOKEN));
    if !page || step == NameStep::Cancel { NAME_ASKED.store(false, Ordering::Release); }
    if step == NameStep::Discard { named_macros::discard_external_name(NAME_TOKEN); }
    step == NameStep::Cancel
}
