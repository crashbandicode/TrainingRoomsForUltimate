//! The input recorder, the runtime half (SPEC-input-01): the glue between the game and
//! `model::recording`.
//!
//! Entry points:
//! * `on_p1_poll` (from the P1 input poll, after the input delay): stores the frame while recording
//!   and neutralises P1's output while the recorder owns P1.
//! * `on_ai_frame` (the inline hook at the AI control function's epilogue): the CPU's control frame.
//!   Checks the controller is the CPU entry's own (rule R3: never Nana, never an AI-driven P1), starts a
//!   mash-triggered playback, injects the frame, runs the end-of-run check and the chords, applies the
//!   phase tint and posts the phase notice.
//! * `tint_player` (from Player 1's fighter frame, `cpu::fighter_frame`): Player 1's fighter is red while its own take is open.
//! * `request_playback` / `stop`: the entry points the CPU behaviours and hubs call.
//!
//! Contract (as the CPU runtime's): game reads happen with no lock held (a game call can re-enter one
//! of this plugin's hooks), the model is called under one short lock, the answer is applied after the
//! lock is released. Nothing allocates in a hook.
//!
//! The per-frame work is in the AI hook instead of the fighter on-frame wrapper because the controller
//! write and the end check belong to the same CPU control frame; the end check follows the injection
//! immediately (SPEC-input-01 §5.2 step 3 runs just after step 2 in the same frame).
//!
//! NOT YET SWITCH-RUN.

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, Ordering};

use skyline::hooks::InlineCtx;

#[path = "cpu_pad.rs"]
mod cpu_pad;
use cpu_pad::CpuPad;
use super::recording_host;
use crate::engine::rr_host;

use crate::model::chords::Request;
use crate::model::cpu::facts::PlaybackStart;
use crate::model::cpu::ids::{C, UNRESOLVED};
use crate::model::cpu::role::FighterKey;
use crate::model::cpu::status;
use crate::model::input_delay::{MappedInputs, Owners};
use crate::model::recording::{record_chord, Inject, MashCtx, Phase, RecordRefusal, RecorderSettings};
use crate::model::sites_pkg4;
use crate::runtime::alloc::{HookId, HookScope};
use crate::runtime::features::{chords, cpu, hide_cpu, input_display, notices, states};
use crate::runtime::game::{self, natives};
use crate::runtime::macros::named_macros;
use crate::runtime::{published, scene};
use crate::runtime::ui::pilot_export;

/// The recorder's hook was installed with every row of its closure (`model::capabilities`, review R2-1): until
/// boot says so, the entry points the other features call (`on_p1_poll`, `request_playback`)
/// do nothing and read no native.
static ENABLED: AtomicBool = AtomicBool::new(false);
static PARTNER_HISTORY: AtomicBool = AtomicBool::new(false);

pub(crate) fn set_partner_history_verified(on: bool) { PARTNER_HISTORY.store(on, Ordering::Release); }

pub(crate) fn partner_history_verified() -> bool { PARTNER_HISTORY.load(Ordering::Acquire) }

/// Boot: the recorder's closure passed its guards and `ai_epilogue` is installed.
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Release);
}

// The constants the recorder needs, taken from the CPU runtime's table once it exists.
static CONSTS_READY: AtomicU8 = AtomicU8::new(0);
static KIND_SHULK: AtomicI32 = AtomicI32::new(UNRESOLVED);
static FLAG_SHULK_DIAL: AtomicI32 = AtomicI32::new(UNRESOLVED);
static STATUS_CLIFF_CATCH: AtomicI32 = AtomicI32::new(UNRESOLVED);
static MODEL_COLOR_BLEND: AtomicI32 = AtomicI32::new(UNRESOLVED);
static INT_COLOR: AtomicI32 = AtomicI32::new(UNRESOLVED);

/// P1 polls still to be made neutral (the native keyboard's closing press must not become a gameplay input).
static SWALLOW: AtomicU8 = AtomicU8::new(0);

/// Fighter object and entry layout (read from the owned 13.0.5 `main`; `tests/input_sites.rs` and the
/// on-init notes): the fighter kind at +0xc; the entry's controller at +0x4178 (the body and accessor
/// fields are in `game::natives`).
pub(crate) const FIGHTER_KIND_FIELD: usize = 0xc;
const ENTRY_CONTROLLER_FIELD: usize = 0x4178;
const AI_CONTROLLER_FIELD: usize = 0x8;

#[cfg(feature = "diag")]
mod counts {
    use std::sync::atomic::{AtomicU32, Ordering};

    pub const POLL: usize = 0;
    pub const AI_FRAME: usize = 1;
    pub const INJECT: usize = 2;
    pub const NOTE: usize = 3;
    static COUNTS: [AtomicU32; 4] = [const { AtomicU32::new(0) }; 4];
    const REPORT_EVERY: u32 = 600;

    pub fn bump(which: usize) {
        COUNTS[which].fetch_add(1, Ordering::Relaxed);
    }

    /// One line per `REPORT_EVERY` AI frames: the hook invocation counts and the allocation count since
    /// boot (review R5: the count after the hooks have run, not only at install).
    pub fn report_if_due() {
        if COUNTS[AI_FRAME].load(Ordering::Relaxed) < REPORT_EVERY {
            return;
        }
        let take = |i: usize| COUNTS[i].swap(0, Ordering::Relaxed);
        crate::runtime::diag_log::diagnostic(format_args!(
            "[TrainingRooms] input_hook_counts p1_poll={} ai_frame={} inject={} notice_tick={} heap_allocations={}",
            take(POLL),
            take(AI_FRAME),
            take(INJECT),
            take(NOTE),
            crate::runtime::alloc::hook_allocations()
        ));
    }
}

/// The diag build counts the hook; the shipped build's body is empty.
fn bump(_which: usize) {
    #[cfg(feature = "diag")]
    counts::bump(_which);
}

fn report_counts() {
    #[cfg(feature = "diag")]
    counts::report_if_due();
}

const COUNT_POLL: usize = 0;
const COUNT_AI_FRAME: usize = 1;
const COUNT_INJECT: usize = 2;
const COUNT_NOTICE: usize = 3;

/// One recorder event line (diag build only: the shipped build writes nothing per event, playbook).
fn event(_name: &str, _key_a: &str, _a: i64, _key_b: &str, _b: i64) {
    #[cfg(feature = "diag")]
    crate::runtime::diag_log::diagnostic(format_args!("[PracticeRecording] {_name} {_key_a}={_a} {_key_b}={_b}"));
}

/// The recorder rows as the last publish left them (the named layer reads Recording Trigger and Save State Playback).
/// Read wait-free from `published::Live` (stream/sync); the factory rows before the first publish.
pub fn settings() -> RecorderSettings {
    crate::runtime::published::live().map_or(RecorderSettings::factory(), |live| live.recorder)
}

/// The CPU runtime's constants (ready once the game's table answers).
fn load_consts() -> bool {
    if CONSTS_READY.load(Ordering::Acquire) != 0 {
        return true;
    }
    let Some(table) = cpu::ids() else { return false };
    KIND_SHULK.store(table.get(C::KindShulk), Ordering::Release);
    FLAG_SHULK_DIAL.store(table.get(C::WorkFlagShulkDial), Ordering::Release);
    STATUS_CLIFF_CATCH.store(table.get(C::StatusCliffCatch), Ordering::Release);
    MODEL_COLOR_BLEND.store(table.get(C::ModelColorBlend), Ordering::Release);
    INT_COLOR.store(table.get(C::WorkIntColor), Ordering::Release);
    CONSTS_READY.store(1, Ordering::Release);
    true
}

pub(super) unsafe fn maintain_cliff_rest(accessor: usize, live: &dyn Fn() -> bool) {
    if !live() { return; }
    let rest = cpu::konst(C::WorkIntCliffRestTime);
    let wait = cpu::konst(C::StatusCliffWait);
    if [rest, wait].contains(&UNRESOLVED)
        || ![
            crate::model::sites_pkg2::STATUS_KIND_OFFSET,
            crate::model::sites_pkg2::WORK_GET_INT_OFFSET,
            sites_pkg4::WORK_SET_INT_OFFSET,
        ].into_iter().all(game::granted)
    {
        return;
    }
    if game::natives::status_kind(accessor) != wait {
        return;
    }
    if let Some(value) = crate::model::recording::cliff_rest_refresh(true, natives::get_int(accessor, rest))
        .filter(|_| live())
    {
        natives::set_int(accessor, value, rest);
    }
}

/// A fighter entry's active body, resolved now (no pointer is kept between frames).
#[derive(Clone, Copy)]
pub(crate) struct Body {
    entry_ptr: usize,
    pub(crate) fighter: usize,
    pub(crate) accessor: usize,
    pub(super) object_id: u32,
    entry_id: i32,
}

pub(crate) unsafe fn cpu_body() -> Option<Body> {
    body_of(i32::from(cpu::primary_entry_now()))
}

/// `module` is the practice CPU's own body: a practice scene is live (`scene::current`), and `module` is the active body of package 2's
/// primary CPU entry (`cpu::primary_entry_now`; never Nana, the entry's second body). The named layer's per-fighter work and the clip
/// preview run for this body only (the fork's `practice::primary_cpu`, which package 6 retired in favour of these owners).
///
/// # Safety
/// `module` is a live fighter's accessor; the package 4 natives must have passed their guards.
pub(crate) unsafe fn is_primary_cpu_body(module: &smash::app::BattleObjectModuleAccessor) -> bool {
    scene::current().is_some()
        && cpu_body().is_some_and(|body| body.accessor == module as *const smash::app::BattleObjectModuleAccessor as usize)
}

/// Keep the frame's original CPU body through each subsequent native fact query.
pub(crate) unsafe fn primary_fact_owner(origin: scene::Session, module: &smash::app::BattleObjectModuleAccessor) -> Option<impl Fn() -> bool> {
    let accessor = module as *const _ as usize;
    let live = || scene::receipt() == Some(origin);
    let body = body_of_while(i32::from(cpu::primary_entry_now()), &live)?;
    if body.accessor != accessor { return None; }
    let actor = super::placement::Actor { origin, accessor, object: body.object_id };
    actor.live().then_some(move || actor.live())
}

/// The active body of `entry_id` (0 is P1), using the guarded F11 bank reader.
///
/// # Safety
/// The package 4 natives must have passed their guards.
pub(crate) unsafe fn body_of(entry_id: i32) -> Option<Body> {
    body_of_while(entry_id, &|| true)
}

pub(super) unsafe fn body_of_while(entry_id: i32, live: &dyn Fn() -> bool) -> Option<Body> {
    let entry_ptr = crate::model::state::read_while_current(live, || natives::fighter_entry(entry_id))?;
    let fighter = natives::entry_active_body(entry_ptr);
    if fighter == 0 {
        return None;
    }
    let accessor = natives::fighter_accessor(fighter);
    (accessor != 0).then(|| Body { entry_ptr, fighter, accessor, object_id: natives::battle_object_id(accessor), entry_id })
}

pub(super) fn facing_of(lr: f32) -> i8 {
    if lr >= 0.0 {
        1
    } else {
        -1
    }
}

// ---- the P1 poll stage --------------------------------------------------------------------------------

/// P1's final mapped record after the input delay: store while recording, neutralise while the recorder
/// owns P1. `out` is the game's 8-byte record.
///
/// # Safety
/// `out` is the record the game just mapped.
pub unsafe fn on_p1_poll(session: scene::Session, out: *mut MappedInputs) {
    if !ENABLED.load(Ordering::Acquire) || out.is_null() || scene::receipt() != Some(session) {
        return;
    }
    // Nested in the input hook that calls it, so an allocation of the poll stage is charged here (R5 attribution).
    let _scope = HookScope::enter_hook(HookId::RecorderPoll);
    bump(COUNT_POLL);
    let poll = rr_host::PlayerPoll::capture(session);
    let before = *out;
    let mut next = before;
    if SWALLOW.load(Ordering::Relaxed) > 0 {
        SWALLOW.fetch_sub(1, Ordering::Relaxed);
        next = MappedInputs::NEUTRAL;
    }
    // CPU-role menu record owns this poll: lockout, standby, then the player's frame.
    if !recording_host::cpu_role_poll_for(session, &mut next) && !rr_host::slot_running() {
        recording_host::on_player_poll(session, &mut next, poll);
    }
    if next != before && scene::receipt() == Some(session) {
        *out = next;
    }
}

// ---- the CPU control stage ----------------------------------------------------------------------------

/// The inline hook at the AI control function's epilogue: `x19` is the AI object and `*(x19 + 8)` the
/// controller it just wrote.
#[skyline::hook(offset = sites_pkg4::AI_EPILOGUE_OFFSET, inline)]
pub unsafe fn ai_epilogue(ctx: &mut InlineCtx) {
    let _scope = HookScope::enter_hook(HookId::RecorderAi);
    on_ai_frame(ctx.registers[19].x() as usize);
}

unsafe fn on_ai_frame(ai: usize) {
    // Native Training or an active lobby practice (the hot swap check below stops the recorder).
    if ai == 0 {
        return;
    }
    let Some(session) = scene::receipt() else { return };
    let controller = ((ai + AI_CONTROLLER_FIELD) as *const usize).read();
    if controller == 0 {
        return;
    }
    let native_training = session.scene() == crate::model::scene::Scene::Training;
    if published::HOT_SWAP_IN_PROGRESS.load(Ordering::Acquire) {
        stop(session);
        return;
    }
    // Rule R3: the recorder owns only the primary CPU entry's controller, never Nana's or P1's.
    let primary = cpu_body();
    let owns_controller = |entry_ptr: usize| {
        entry_ptr != 0 && ((entry_ptr + ENTRY_CONTROLLER_FIELD) as *const usize).read() == controller
    };
    let matched = primary.filter(|body| owns_controller(body.entry_ptr));
    // The waiting room has the one practice CPU: only native Training walks the other entries.
    crate::runtime::bridge_state::note_ai_think(matched.map(|body| body.entry_id), |entry| {
        native_training && owns_controller(natives::fighter_entry(entry))
    });
    let (body, main_cpu) = if let Some(body) = matched {
        (body, true)
    } else {
        if !native_training { return; }
        let Some(entry) = (1..8).find(|&id| owns_controller(natives::fighter_entry(id))) else { return };
        let Some(body) = body_of(entry) else { return };
        (body, false)
    };
    let mut output = CpuPad::new(ai, controller);
    if main_cpu {
        apply_cpu_frame(session, ai, body, &mut output);
    } else {
        reaction_pad(session, body, &mut output);
    }
    output.finish(|| partner_history_verified() && scene::receipt() == Some(session)
        && owns_controller(natives::fighter_entry(body.entry_id)));
}

unsafe fn apply_cpu_frame(session: scene::Session, ai: usize, body: Body, controller: &mut CpuPad) {
    // A mash observation belongs to this CPU poll, including polls taken by an exclusive owner.
    struct PollEnd(scene::Session);
    impl Drop for PollEnd { fn drop(&mut self) { cpu::reaction::clear(self.0); } }
    let _end = PollEnd(session);
    let buttons = controller.read().buttons;
    let reach = super::edge_juggle::controls_cpu(body.accessor)
        .then(|| super::edge_juggle::reach_pad(session, buttons)).flatten();
    if let Some((reach, [x, y])) = reach.and_then(|reach| reach.stick.map(|stick| (reach, stick))) {
        write_controller(session, controller, Inject {
            buttons: (buttons & !reach.release) | reach.press,
            stick_x: x, stick_y: y, clamped_x: x, clamped_y: y,
        });
        return;
    }
    if let Some(hold) = super::btt_camera::placement_pad(buttons) {
        write_controller(session, controller, Inject { buttons: (buttons & !hold.release) | hold.press, ..Inject::NEUTRAL });
        return;
    }
    if crate::model::edge_juggle::drill_owns_pad(
        super::edge_juggle::controls_cpu(body.accessor),
        busy_for_drill(),
    ) {
        let mut pad = controller.read();
        let stock = super::edge_juggle::StockPad {
            buttons: pad.buttons, stick: [pad.stick_x, pad.stick_y], clamped_x: pad.clamped_x,
        };
        let correction = super::edge_juggle::ai_correction(session, ai, body.accessor, stock);
        if correction.stick.is_some() || correction.press != 0 || correction.release != 0 {
            if let Some([x, y]) = correction.stick {
                pad.stick_x = x;
                pad.clamped_x = x;
                if y != pad.stick_y { pad.stick_y = y; pad.clamped_y = y; }
            }
            pad.buttons = (pad.buttons & !correction.release) | correction.press;
            write_controller(session, controller, pad);
        }
        return;
    }
    if !load_consts() {
        return;
    }
    if super::mashout::owns_cpu(body.accessor) {
        write_controller(session, controller, super::mashout::control(session));
        return;
    }
    bump(COUNT_AI_FRAME);
    let settings = settings();
    let key = FighterKey::new(body.entry_id, false);
    let facing = facing_of(natives::lr(body.accessor));
    let kind = ((body.fighter + FIGHTER_KIND_FIELD) as *const i32).read();
    let dial = FLAG_SHULK_DIAL.load(Ordering::Acquire);
    let shulk = kind == KIND_SHULK.load(Ordering::Acquire) && dial != UNRESOLVED && game::natives::is_flag(body.accessor, dial);

    // A playback the mash queue asked for starts before this frame's injection (§5.2 step 2).
    if let Some(key) = key {
        mash_start(session, &settings, key, body, facing);
    }

    let cpu_playing = rr_host::playback_roles()[1];
    if cpu_playing && settings.mash_interrupt && !published::input_owners().any()
        && !states::is_loading() && !rr_host::taking() && !rr_host::previewing() && !super::parry::on()
        && key.is_some_and(|key| cpu::reaction::interrupt(session, key, body.accessor))
        && scene::receipt() == Some(session) {
        interrupt_playback(session);
    }
    if scene::receipt() != Some(session) { return; }
    let control = rr_host::slot_control_for(session, shulk);
    if let Some(refusal) = rr_host::take_slot_refusal_for(session) {
        notices::refuse(refusal.text());
    }
    if let Some(write) = control {
        bump(COUNT_INJECT);
        write_controller(session, controller, write);
    }
    // Preserve the sample already captured by P1 if this chord ends its take.
    let role = recording_host::cpu_role_control_for(session);

    let queue_head = key.and_then(cpu::mash_head);
    if let Some(slot) = rr_host::slot_post_for(session) {
        event("playback_complete", "slot", i64::from(slot), "", 0);
        if queue_head.is_some() {
            if let Some(key) = key {
                cpu::mash_pop(key);
            }
        }
    }
    // A start owns this very poll, including the stock AI sample already waiting at the epilogue.
    let role = if chord_step(session, body) { recording_host::cpu_role_control_for(session) } else { role };
    if let Some(write) = role.write {
        bump(COUNT_INJECT);
        write_controller(session, controller, write);
    }
    if role.hold_cliff_timer {
        if let Some(actor) = super::placement::Actor::from_live_accessor(session, body.accessor) {
            maintain_cliff_rest(body.accessor, &|| actor.live());
        }
    }

    // The phase: tint every frame it lasts, the notice once per change.
    let (phase, length) = if let Some(phase) = recording_host::cpu_role_phase_for(session) {
        (phase, 0)
    } else {
        rr_host::slot_phase()
    };
    if let Some(rgb) = phase.tint() {
        tint(session, body.accessor, rgb);
    }
    if scene::receipt() != Some(session) { return; }
    notices::post_phase(session, phase, length, false);
    let state = recording_host::cpu_playback(queue_head.is_some());
    cpu::set_playback(session, state);
    bump(COUNT_NOTICE);
    let library_wrote = role.write.is_none() && host_cpu(session, controller);
    if control.is_none() && role.write.is_none() && !library_wrote {
        reaction_pad(session, body, controller);
    }
    report_counts();
}

/// One frame of a recorded fighter's colour-blend tint: written on every frame it lasts, as the phase tint always was.
unsafe fn tint(session: scene::Session, accessor: usize, [r, g, b]: [f32; 3]) {
    let blend = MODEL_COLOR_BLEND.load(Ordering::Acquire);
    if blend != UNRESOLVED && scene::receipt() == Some(session) {
        natives::set_color_rgb(accessor, r, g, b, blend);
    }
}

/// Player 1's fighter frame in a practice scene (`cpu::fighter_frame`, entry 0; Training and the waiting room): on every
/// frame of Player 1's take (`rr_host::player_tint`) entry 0's active body is the Player role's red, never Nana, as the
/// CPU's. It does not depend on the CPU's AI frame, which a drill, a placement or Mash Out skips.
///
/// # Safety
/// `accessor` is the live accessor of the entry-0 fighter whose frame just ran.
pub(crate) unsafe fn tint_player(session: scene::Session, accessor: usize) {
    if !ENABLED.load(Ordering::Acquire) {
        return;
    }
    if super::target_trace::record_chord_owned()
        && crate::runtime::lobby::training::practice::enabled()
        && natives::module_accessor(0) == Some(accessor)
        && chords::consume_for(session, Request::InputRecord)
    {
        super::target_trace::record_chord(session);
    }
    let Some(rgb) = recording_host::player_tint() else { return };
    if load_consts() && natives::module_accessor(0) == Some(accessor) {
        tint(session, accessor, rgb);
    }
}

unsafe fn write_controller(session: scene::Session, controller: &mut CpuPad, write: Inject) {
    if scene::receipt() != Some(session) { return; }
    controller.replace(write);
}

unsafe fn host_cpu(session: scene::Session, controller: &mut CpuPad) -> bool {
    // CPU-role recording captures the player poll; this controller receives CPU playback.
    // The macro owns the pad through the start restore, including before its first queued frame.
    if let Some(write) = crate::engine::rr_host::cpu_controller(|| recording_host::take_cpu_frame(session)) {
        write_controller(session, controller, write);
        true
    } else { false }
}

/// All exclusive owners of this CPU pad have declined. This is the sole call-in
/// for reaction input, including Training's other live CPU roles.
unsafe fn reaction_pad(session: scene::Session, body: Body, controller: &mut CpuPad) {
    if published::input_owners().any() || states::is_loading() || rr_host::roster_occupied()
        || !scene::PRACTICE.owns(session) { return; }
    let Some(key) = cpu::role_of(body.accessor) else { return };
    let stock = controller.read();
    let contribution = cpu::reaction_contribution(session, key, body.accessor, stock);
    if let Some(pad) = contribution.filter(|_| scene::receipt() == Some(session)) {
        write_controller(session, controller, pad);
    }
}

unsafe fn mash_start(session: scene::Session, settings: &RecorderSettings, key: FighterKey, body: Body, facing: i8) {
    let idle = rr_host::cpu_idle();
    if !idle {
        return;
    }
    let Some(head) = cpu::mash_head(key) else { return };
    let Some(take) = rr_host::slot_take(head) else { return };
    let Some(table) = cpu::ids() else { return };
    let status = game::natives::status_kind(body.accessor);
    let in_hitstun = status::in_hitstun(&table, status);
    let in_hitstop = natives::is_stop(body.accessor);
    let needs = crate::model::recording::mash_needs_term(idle, settings, Some(head), in_hitstun);
    let term_enabled = needs
        && match crate::model::recording::term_for_status(&table, take.status()) {
            Some(c) => {
                let term = table.get(c);
                term != UNRESOLVED && game::natives::is_enable_transition_term(body.accessor, term)
            }
            None => cpu::actionable(body.accessor),
        };
    let start = crate::model::recording::mash_should_start(
        idle,
        settings,
        &MashCtx { head_slot: Some(head), in_hitstun, in_hitstop, term_enabled },
    );
    let Some(slot) = start else { return };
    if scene::receipt() != Some(session) { return; }
    let result = rr_host::slot_start_mash_for(session, slot, take, facing);
    match result {
        Ok(Some(started)) => {
            event("playback_mash", "slot", i64::from(started.slot), "frames", i64::from(started.frames));
        }
        Ok(None) => {}
        Err(refusal) => {
            // The queue would ask again every frame: drop the head and say why.
            cpu::mash_pop(key);
            notices::refuse(refusal.text());
        }
    }
}

/// Record, Play on Player 1, and Play on CPU. The hook only posts the flags.
unsafe fn chord_step(session: scene::Session, body: Body) -> bool {
    let play_player = chords::consume_for(session, Request::PlayPlayer);
    let playback = chords::consume_for(session, Request::InputPlayback);
    let record = !super::target_trace::record_chord_owned() && chords::consume_for(session, Request::InputRecord);
    if super::record_place::wizard_active() {
        return false;
    }
    let playback = playback && !hide_cpu::refuses_play();
    if states::is_loading() {
        if record || playback || play_player {
            event("chord_ignored_loading", "record", i64::from(record), "playback", i64::from(playback));
        }
        return false;
    }
    // rc.9 C14: Play on Player 1 is refused while an AI drives Player 1 (decision B4's AI fact).
    let play_player = match crate::model::recording::play_player_chord(play_player, || {
        crate::model::recording::p1_driven_by_ai(
            natives::is_operation_cpu(0),
            crate::runtime::p1::cpu_pilot::emitting(),
            pilot_export(),
        )
    }) {
        Ok(play) => play,
        Err(text) => {
            notices::refuse(text);
            event("play_player_refused", "reason", 1, "", 0);
            false
        }
    };
    // A Record that would start the worker's capture asks the same refusals as every other record start.
    let record = match record_chord(record, recording_host::capturing(), || record_refusal()) {
        Ok(record) => record,
        Err(refusal) => {
            notices::refuse(refusal.text());
            let reason = refusal as i64;
            event("record_refused", "reason", reason, "", 0);
            false
        }
    };
    let record = match crate::model::record_place::chord(record, recording_host::capturing(), settings().place && super::record_place::installed()) {
        crate::model::record_place::Chord::Pass(record) => record,
        crate::model::record_place::Chord::Wizard => {
            super::record_place::open(session);
            false
        }
    };
    recording_host::on_chords(session, body, record, play_player, playback);
    recording_host::cpu_role_after_chord_for(session)
}

unsafe fn begin_playback(owner: super::cpu::FrameOwner, slot: u8, facing: i8, ledge: bool) {
    let catch = ledge && STATUS_CLIFF_CATCH.load(Ordering::Acquire) != UNRESOLVED && cpu_body().is_some_and(|b| {
        owner.accessor().is_some() && game::natives::status_kind(b.accessor) == STATUS_CLIFF_CATCH.load(Ordering::Acquire)
    });
    if owner.accessor().is_none() { return; }
    let result = rr_host::slot_start_ledge_for(owner.session, slot, facing, ledge.then_some(catch));
    match result {
        Ok(Some(started)) => event("playback_shortcut", "slot", i64::from(started.slot), "frames", i64::from(started.frames)),
        Ok(None) => {}
        Err(refusal) => notices::refuse(refusal.text()),
    }
}

/// Why a recording (numbered or named) is not started now: a fighter is missing, a save state is loading.
/// The order lives in the model (`record_refusal`, host-tested); these are the live facts, all guarded per-frame reads.
unsafe fn record_refusal() -> Option<RecordRefusal> {
    crate::model::recording::record_refusal(
        natives::fighter_entry(0) != 0,
        states::is_loading(),
    )
}

/// The CPU's fighter kind now (diag lines of the named layer's roster row).
#[cfg(feature = "diag")]
pub fn cpu_kind() -> Option<i32> {
    crate::runtime::ui::facts::fact_cpu_kind()
}

/// The phase published by the last game callback or reset, read by the diagnostic worker.
#[cfg(feature = "diag")]
pub fn phase() -> Phase {
    notices::recorder_phase()
}

/// P1's next `frames` polls read as neutral (see `SWALLOW`).
pub fn swallow_p1(frames: u8) {
    SWALLOW.store(frames, Ordering::Release);
}

// ---- entry points for the other features ---------------------------------------------------------------

/// A playback the CPU behaviours ask for (the ledge options, SPEC-cpu-03): `FrameOut::playback`.
pub(super) fn request_playback(owner: super::cpu::FrameOwner, start: PlaybackStart) {
    if !ENABLED.load(Ordering::Acquire) || owner.accessor().is_none() {
        return;
    }
    // SAFETY: called from the CPU runtime's frame wrapper on a live CPU body.
    unsafe {
        let Some(body) = cpu_body() else { return };
        if !load_consts() {
            return;
        }
        if owner.accessor().is_none() { return; }
        let facing = facing_of(natives::lr(body.accessor));
        if owner.accessor().is_none() { return; }
        begin_playback(owner, start.slot, facing, start.ledge);
    }
}

/// The recorder is in a phase other than Idle (the record lockout, standby, recording or a playback).
pub fn recording_or_playback() -> bool {
    rr_host::slot_running() || recording_host::taking()
}

pub(super) fn busy_for_drill() -> bool {
    recording_or_playback() || recording_host::cpu_playback_blocks_drill()
}

/// The replay editor holds the input (`Owners::REPLAY_EDITOR`; the editor is the named-macro layer, S4-4, so
/// this is false until that layer exists and sets the owner bit).
pub fn replay_editor_occupied() -> bool {
    let owners = published::input_owners();
    owners.contains(Owners::REPLAY_EDITOR) || owners.contains(Owners::REPLAY_LOADING)
}

/// Playback Mash Interrupt (SPEC-cpu-01 §3, decision B5): the CPU's mash asked the running playback to stop. A
/// recording in progress is not touched.
fn interrupt_playback(session: scene::Session) {
    // restriction: parry-mash-ignored
    if super::parry::on() {
        return;
    }
    recording_host::note_mash();
    let stopped = settings().mash_interrupt && rr_host::slot_stop_for(session);
    // The CPU sees the playback gone before the next injection, also when only the Recording page's run stopped (REC-027).
    cpu::set_playback(session, recording_host::cpu_playback(false));
    if stopped {
        // The same bookkeeping as `stop`.
        notices::post_phase(session, Phase::Idle, 0, true);
        event("playback_interrupt", "mash", 1, "", 0);
    }
}
/// A save-state load request, mash interrupt, session end, hot swap or reset (decision B8).
fn stop(origin: scene::Session) {
    event("recorder_stop", "running", i64::from(rr_host::slot_running()), "", 0);
    rr_host::slot_stop_for(origin);
    notices::post_phase(origin, Phase::Idle, 0, true);
}

fn cancel_load_trace(origin: scene::Session) -> bool {
    let Some(_dispatch) = scene::PRACTICE.reset_dispatch(origin) else { return false };
    super::target_trace::record_cancel();
    true
}

/// A save-state load was accepted (package 3).
pub fn on_load_request(origin: scene::Session) {
    if !cancel_load_trace(origin) { return; }
    stop(origin);
    let Some(_dispatch) = scene::PRACTICE.reset_dispatch(origin) else { return };
    // SAV-002: the Recording pages macros play in rr_host, which stop does not reach.
    recording_host::note_load();
}

/// A restore initiated by recording, placement or preview.
pub fn on_owned_load(origin: scene::Session, make_pass: Option<u32>) {
    if !cancel_load_trace(origin) { return; }
    stop(origin);
    let Some(_dispatch) = scene::PRACTICE.reset_dispatch(origin) else { return };
    rr_host::note_owned_load(make_pass);
}

/// The diagnostic names the interrupted role while its capture is still observable.
pub(super) fn clear_playback(cause: crate::model::input_delay::Clear) {
    #[cfg(feature = "diag")]
    let role = rr_host::capture_role();
    rr_host::clear_playback(cause);
    #[cfg(feature = "diag")]
    if role != 0 && matches!(cause, crate::model::input_delay::Clear::TrainingReset | crate::model::input_delay::Clear::Session) {
        crate::runtime::diag_log::diagnostic(format_args!("[SessionGate] take_discard cause={cause:?} role={role} recording={}", rr_host::capture_role()));
    }
}

/// The Training reset hub's step: the L+R+A reset stops the recorder (decision B8).
pub fn on_reset(origin: scene::Session, cause: crate::model::input_delay::Clear) {
    {
        let Some(_dispatch) = scene::PRACTICE.reset_dispatch(origin) else { return };
        super::target_trace::record_cancel();
        clear_playback(cause);
    }
    stop(origin);
}

pub(super) fn end_practice() {
    clear_playback(crate::model::input_delay::Clear::Session);
    SWALLOW.store(0, Ordering::Release);
}

/// Body lease reset during a same-session roster change.
pub fn session_clear(origin: Option<scene::Session>, keep_clip: bool) {
    super::target_trace::session_clear();
    super::record_place::session_clear();
    if let Some(origin) = origin { rr_host::slot_stop_for(origin); }
    named_macros::clear_session(keep_clip);
    chords::session_clear();
    if let Some(origin) = origin { notices::session_clear(origin); }
    input_display::session_clear();
    super::parry::reset();
    // The menu's session ends with the same departure (package 5; the fork cleared its menu and chord state together).
    crate::runtime::ui::clear_session_state();
}
