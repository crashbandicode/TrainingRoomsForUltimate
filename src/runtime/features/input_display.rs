//! The input display: the frame strip (SPEC-input-06; operator decision INPUT-VIZ option A, 2026-11-05). It replaced
//! the input log of SPEC-input-02.
//!
//! - The P1 poll (after the input delay) keeps P1's latest mapped inputs.
//! - Once per game frame, on P1's entry callback (`cpu::fighter_frame`), both fighters are read and the tracker
//!   (`model::frame_strip`) takes one step.
//! - The HUD tick (`hud_draw`) turns the tracker into pane writes (`model::frame_strip_plan`), writing only what
//!   changed.
//!
//! Every read is a guarded native (`game::natives`). The hitstun-left read is optional: when its work id or
//! `WorkModule::get_float` is unavailable, a true combo shows no margin and everything else is drawn (SPEC-input-06 §4).

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use hos_lock::Mutex;
use skyline::hooks::InlineCtx;

use crate::engine::{library::Role, rr_host};
use crate::model::frame_strip::ids::{Table, C};
use crate::model::frame_strip::{angle_of, Move, Sample, Settings, Tracker, RESET_COMMAND};
use crate::model::move_names::PUBLISHED;
use crate::model::spacing::{Grade, Grader, Lanes};
use crate::model::frame_strip_plan::{Changed, StripDraw, Look, Renderer};
use crate::model::panes::strip_layout::C;
use crate::model::input_delay::{self, MappedInputs, Owners, Sticks};
use crate::runtime::alloc::{HookId, HookScope};
use crate::runtime::game::natives;
use crate::runtime::{published, state_natives};

/// The display's natives passed their guards (`model::capabilities`): until boot says so, nothing here reads the game.
static ENABLED: AtomicBool = AtomicBool::new(false);
/// The hitstun-left read may run (`reaction_left`).
static REACTION_ON: AtomicBool = AtomicBool::new(false);
/// The side-attack motion read may run (`p1_motion`).
static ANGLE_ON: AtomicBool = AtomicBool::new(false);
/// The directional-special position reads may run (`p1_position`).
static AIM_ON: AtomicBool = AtomicBool::new(false);
/// P1's fighter read may run (`p1_fighter`).
static KIND_ON: AtomicBool = AtomicBool::new(false);
static GRADER_LIVE: AtomicBool = AtomicBool::new(false);
static FIGHTER_READ: AtomicBool = AtomicBool::new(false);
static EGG_CONTACT_READ: AtomicBool = AtomicBool::new(false);
static OWNER_ON: AtomicBool = AtomicBool::new(false);
static LANES: Lanes = Lanes::new();
static GRADER: Grader = Grader::new();
static DEPARTED: AtomicBool = AtomicBool::new(false);

pub(super) fn end_practice() {
    invalidate_strip();
    DEPARTED.store(true, Ordering::Release);
    CLEAR_DUE.store(true, Ordering::Release);
    GRADER_LIVE.store(false, Ordering::Release);
    skip_frame(true);
}

static CLEAR_DUE: AtomicBool = AtomicBool::new(false);
/// The acting side of the last sampled frame was the CPU (a Make pass on the CPU, `rr_host::make_actor_cpu`).
static ACTOR_CPU: AtomicBool = AtomicBool::new(false);
/// P1's latest mapped inputs, packed (`pack`).
static INPUTS: AtomicU64 = AtomicU64::new(0);
/// The constants resolved once (`ids`).
static IDS_READY: AtomicBool = AtomicBool::new(false);

pub(super) fn trace_special(status: i32, identity: impl FnOnce(usize) -> Option<(u64, u8)>) -> Option<crate::model::egg_names::Special> {
    use crate::model::{egg_names::Special, frame_strip::Move};
    let slot = match IDS.try_lock()?.as_ref()?.attack(status)? {
        Move::NeutralSpecial => 0, Move::SideSpecial => 1, Move::UpSpecial => 2, Move::DownSpecial => 3,
        _ => return None,
    };
    Some(Special { slot: slot as u8, fighter: identity(slot) })
}
static IDS: Mutex<Option<Table>> = Mutex::new(None);
// Only P1 mutates the live tracker. Reset publishes a new timeline immediately,
// including while P1 or a task worker holds an old frame.
static STRIP_REVISION: AtomicU32 = AtomicU32::new(0);
static APPLIED_REVISION: AtomicU32 = AtomicU32::new(0);
static STRIP_VIEW: hos_lock::TripleBuffer<Option<(u32, Tracker)>> = hos_lock::TripleBuffer::new(None);
static INVALIDATE: AtomicBool = AtomicBool::new(false);
static TRACKER: Mutex<Tracker> = Mutex::new(Tracker::new());
static BACK: Mutex<crate::model::frame_strip::back::Back> = Mutex::new(crate::model::frame_strip::back::Back::new());
static SCROLL: crate::model::strip_scroll::Cursor = crate::model::strip_scroll::Cursor::new();
static RENDERER: Mutex<Renderer> = Mutex::new(Renderer::new());

/// Boot: the display's closure passed its guards.
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Release);
}

pub(super) fn settings() -> Settings {
    published::live().map_or(Settings::factory(), |live| live.input_display)
}

/// The strip's panes were found in the layout last resolved (`hud_draw`, once per registration).
static PANES: AtomicBool = AtomicBool::new(false);

/// `hud_draw` resolved the layout's panes: whether the strip's container is there.
pub fn set_panes(found: bool) {
    PANES.store(found, Ordering::Release);
}

/// Whether the strip is sampling, and so owns the frame advantage (`model::frame_strip::strip_owns_advantage`): boot
/// enabled it, the row is On and the layout has its panes.
pub fn sampling() -> bool {
    if !ENABLED.load(Ordering::Acquire) {
        return false;
    }
    // rc.15 Parry practice: the strip shows while it runs, even with the Input Display row Off (operator Q2, 2026-11-17).
    let settings = settings();
    crate::model::frame_strip::strip_owns_advantage(true, settings.samples(super::parry::on()), PANES.load(Ordering::Acquire))
}

/// P1's damage on the frame before (`f32` bits), for Parry practice's body-hit test.
static P1_DAMAGE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Parry practice's frame (`model::parry::Frame`) from P1's strip sample: the parry flag only during GUARD_DAMAGE and the
/// window only on GUARD_OFF frames, each through its guarded native (`None` when its row or id is unavailable).
///
/// # Safety
/// `player` is P1's live accessor, on the game thread inside its frame.
unsafe fn parry_frame(player: usize, ids: &Table, p1: &Sample, inputs: MappedInputs) -> crate::model::parry::Frame {
    use crate::model::sites_pkg2::{WORK_GET_INT_OFFSET, WORK_IS_FLAG_OFFSET};
    use crate::runtime::game::granted;
    let before = f32::from_bits(P1_DAMAGE.swap(p1.damage.to_bits(), Ordering::AcqRel));
    let guard_damage = ids.is(C::GuardDamage, p1.status);
    let guard_off = ids.is(C::GuardOff, p1.status);
    let just_shield = (guard_damage && granted(WORK_IS_FLAG_OFFSET) && ids.resolved(C::JustShield))
        .then(|| natives::is_flag(player, ids.get(C::JustShield)));
    let just_frame = (guard_off && granted(WORK_GET_INT_OFFSET) && ids.resolved(C::JustFrame))
        .then(|| natives::get_int(player, ids.get(C::JustFrame)));
    crate::model::parry::Frame {
        stop: p1.stop,
        gained: p1.damage > before,
        guard_damage,
        guard_off,
        just_shield,
        just_frame,
        shield_held: inputs.buttons & (0x8 | 0x10000) != 0,
        armed: false,
    }
}

fn pack(m: MappedInputs) -> u64 {
    let b = |v: i8| u64::from(v as u8);
    u64::from(m.buttons) | b(m.lstick_x) << 32 | b(m.lstick_y) << 40 | b(m.rstick_x) << 48 | b(m.rstick_y) << 56
}

fn unpack(v: u64) -> MappedInputs {
    let b = |shift: u32| (v >> shift) as u8 as i8;
    MappedInputs { buttons: v as u32, lstick_x: b(32), lstick_y: b(40), rstick_x: b(48), rstick_y: b(56) }
}

/// One P1 poll after the delay: keep the mapped record's buttons (what the fighter acts on) with the physical sticks
/// of the same delayed poll (`Sticks`: the record's own sticks carry the C-stick on a C-stick attack's first frames).
///
/// # Safety
/// `out` is the delayed mapped record of the poll (or null).
pub unsafe fn on_p1_poll(_controller: usize, out: *const MappedInputs, sticks: Sticks, command: bool) {
    if !ENABLED.load(Ordering::Acquire) || out.is_null() || rr_host::menu_hides_strip(published::input_owners().contains(Owners::MENU)) {
        return;
    }
    INPUTS.store(pack(input_delay::with_reset_command(sticks.onto(*out), command)), Ordering::Release);
}

/// The constants, resolved through the game's own table on first use (`None` until the table answers anything).
unsafe fn ids() -> Option<Table> {
    if !IDS_READY.load(Ordering::Acquire) {
        let mut table = Table::unresolved();
        let missing = table.resolve(|key| crate::runtime::game::lua_const(key));
        if missing == crate::model::frame_strip::ids::COUNT {
            return None;
        }
        // Logged from the local table: a guard is a temporary that lives to the end of its statement, and the lock is
        // not reentrant, so taking `IDS` more than once in one statement would wait on itself.
        #[cfg(feature = "diag")]
        crate::runtime::diag_log::diagnostic(format_args!(
            "[FrameStrip] constants resolved missing={missing} reaction_frame={} attack={:#x} attack_hi3={:#x} final={:#x}",
            table.get(C::ReactionFrame),
            table.get(C::Attack),
            table.get(C::AttackHi3),
            table.get(C::Final)
        ));
        *IDS.lock() = Some(table);
        IDS_READY.store(true, Ordering::Release);
    }
    IDS.lock().clone()
}

/// The hitstun left (SPEC-input-06 §4): `WorkModule::get_float` is the CPU tech unit's row, so the read runs only
/// while that unit's closure passed (boot); otherwise `None`, and a true combo shows no margin.
unsafe fn reaction_left(accessor: usize, id: i32) -> Option<f32> {
    if !REACTION_ON.load(Ordering::Acquire) {
        return None;
    }
    Some(natives::get_float(accessor, id))
}

/// Boot: the hitstun-left read's row passed its guard (the CPU tech unit's closure).
pub fn set_reaction(on: bool) {
    REACTION_ON.store(on, Ordering::Release);
}

/// The animation's hash40, when the CPU mash unit's closure passed; 0 otherwise.
unsafe fn p1_motion(accessor: usize) -> u64 {
    if !ANGLE_ON.load(Ordering::Acquire) {
        return 0;
    }
    natives::motion_kind(accessor)
}

/// Boot: the angle read's row passed its guard.
pub fn set_angle_read(on: bool) {
    ANGLE_ON.store(on, Ordering::Release);
}

/// Player 1's position; the position reads are the Recording unit's rows.
unsafe fn p1_position(accessor: usize) -> Option<(f32, f32)> {
    if !AIM_ON.load(Ordering::Acquire) {
        return None;
    }
    Some((natives::pos_x(accessor), natives::pos_y(accessor)))
}

/// Boot: the directional-special position reads' rows passed their guards.
pub fn set_aim_read(on: bool) {
    AIM_ON.store(on, Ordering::Release);
}

/// P1's fighter, for a saved combo's "recorded on" (SPEC-input-07 §4, metadata only): `utility::get_kind` is the CPU
/// core unit's row, so the read runs only while that unit's closure passed (boot); otherwise `None`, and a save
/// records no fighter.
unsafe fn p1_fighter(accessor: usize) -> Option<i32> {
    if !KIND_ON.load(Ordering::Acquire) {
        return None;
    }
    natives::fighter_kind(accessor)
}

/// Boot: the fighter read's row passed its guard (the CPU core unit's closure).
pub fn set_fighter_read(on: bool) {
    KIND_ON.store(on, Ordering::Release);
}

unsafe fn lane_player() -> bool {
    if !KIND_ON.load(Ordering::Acquire) {
        return false;
    }
    !natives::is_operation_cpu(i32::from(crate::runtime::features::cpu::primary_entry_now()))
}

/// Install the shared site once if either guarded consumer will use it.
pub fn install_damage_hook(readers: crate::model::sites_hitbox::DamageReaders) -> bool {
    FIGHTER_READ.store(readers.grader, Ordering::Release);
    EGG_CONTACT_READ.store(readers.eggs, Ordering::Release);
    if !readers.any() {
        return false;
    }
    skyline::install_hook!(spacing_hit);
    true
}

pub fn set_owner_read(on: bool) {
    OWNER_ON.store(on, Ordering::Release);
}

pub(super) unsafe fn attacker_owner(origin: crate::runtime::scene::Session, id: u32) -> Option<u32> {
    if !OWNER_ON.load(Ordering::Acquire) || crate::runtime::scene::receipt() != Some(origin) || !state_natives::object_is_active(id) {
        return None;
    }
    if crate::runtime::scene::receipt() != Some(origin) { return None; }
    let key = smash::app::sv_battle_object::module_accessor(id) as usize;
    super::hitbox::article_owner(origin, id, key)
}

pub fn grader_live() -> bool {
    GRADER_LIVE.load(Ordering::Relaxed)
}

pub fn target_grade(depth: f32) {
    if !GRADER_LIVE.load(Ordering::Relaxed) {
        return;
    }
    GRADER.target(Grade::of(depth));
}

unsafe fn guarded_read(at: usize) -> Option<u64> {
    (at >= 0x1000 && at & 7 == 0 && at >> 47 == 0).then(|| (at as *const u64).read())
}

#[skyline::hook(offset = crate::model::sites_hitbox::SPACING_HIT_HANDLER_OFFSET, inline)]
unsafe fn spacing_hit(ctx: &mut InlineCtx) {
    let readers = crate::model::sites_hitbox::DamageReaders {
        grader: FIGHTER_READ.load(Ordering::Acquire),
        eggs: EGG_CONTACT_READ.load(Ordering::Acquire),
    };
    if !(readers.grader && grader_live() || readers.eggs && super::hitbox::egg_native_needed()) { return; }
    let _scope = HookScope::enter_hook(HookId::SpacingHit);
    let module = ctx.registers[19].x() as usize;
    let entry = ctx.registers[20].x() as usize;
    crate::model::sites_hitbox::DamageReaders::dispatch(readers, || grade_native_hit(module, entry), || {
        // The guarded prologue loads this collision's ATTACK slot into w26.
        super::hitbox::egg_native_hit(module, entry, ctx.registers[26].w() as u8);
    });
}

unsafe fn grade_native_hit(module: usize, entry: usize) {
    if !GRADER_LIVE.load(Ordering::Relaxed) { return; }
    let Some(origin) = crate::runtime::scene::receipt() else { return };
    let read = |at| unsafe { guarded_read(at) };
    if let Some((lane, grade)) =
        crate::model::spacing::hook(true, read, |id| unsafe { attacker_owner(origin, id) }, module, entry, [LANES.get(0), LANES.get(1)])
    {
        if crate::runtime::scene::receipt() == Some(origin) { GRADER.hit(lane, grade); }
    }
}

/// Whether a spot is wanted (rc.14 SP3/SP4): *Spot labels* or *Match sweet/sour spot* On. Only then the strip reads the hitboxes'
/// launch numbers, the charge, the weights and the knockback received (spots-3: no cost while both are Off).
fn spots_wanted() -> bool {
    published::live().is_some_and(|live| live.input_display.spots || live.combo.match_spot)
}

/// The attacker's battle object id and the attack slot this fighter's damage record 0 keeps (`sites_hitbox::damage_record`), read raw when
/// both relied rows passed their guards, and the damage the record says the hit dealt (0.0 unless its own row passed too); every pointer is
/// checked first (Eden answers 0 for an unmapped read).
///
/// # Safety
/// `accessor` is a live fighter or Sandbag accessor, on the game thread.
pub(super) unsafe fn struck(accessor: usize) -> Option<(u32, u8, f32)> {
    use crate::model::sites_hitbox::{damage_record as r, DAMAGE_DEALT_OFFSET};
    let (source, slot, record) = struck_record(accessor)?;
    let dealt = if crate::runtime::game::granted(DAMAGE_DEALT_OFFSET) { ((record + r::DEALT) as *const f32).read() } else { 0.0 };
    Some((source, slot, dealt))
}

pub(super) unsafe fn struck_record(accessor: usize) -> Option<(u32, u8, usize)> {
    use crate::model::sites_hitbox::{damage_record as r, DAMAGE_HIT_IDS_OFFSET, DAMAGE_RECORD_OFFSET};
    use crate::runtime::game::granted;
    if !granted(DAMAGE_RECORD_OFFSET) || !granted(DAMAGE_HIT_IDS_OFFSET) {
        return None;
    }
    let pointer = |p: usize| p >= 0x1000 && p & 7 == 0 && p >> 47 == 0;
    let module = Some(((accessor + r::MODULE) as *const usize).read()).filter(|&p| pointer(p))?;
    let record = Some(((module + r::RECORDS) as *const usize).read()).filter(|&p| pointer(p))?;
    Some((((record + r::ATTACKER) as *const u32).read(), ((record + r::SLOT) as *const u8).read(), record))
}

/// One fighter's frame (SPEC-input-06 §4); `spots`: read what the spot of a hit needs (`spots_wanted`).
unsafe fn sample(accessor: usize, ids: &Table, p1: bool, spots: bool) -> Sample {
    let status = natives::status_kind(accessor);
    let prev = natives::prev_status_kind(accessor, 0);
    let hitstun = ids.hitstun(status);
    let reaction = if !p1 && hitstun && ids.resolved(C::ReactionFrame) {
        reaction_left(accessor, ids.get(C::ReactionFrame))
    } else {
        None
    };
    // Facing and airborne are in the display's closure (`state_lr`, `situation_kind`). A rejected row turns the
    // display off. A default here would record every combo as right-facing and grounded.
    let lr = natives::lr(accessor);
    let situation = natives::situation_kind(accessor);
    // The attack slots' launch numbers, for the spot of a hit (rc.14, SP1): both fighters', read from the game's own `AttackData`; P1's
    // busy frames need whether any slot is active either way.
    let (active, powers) = if spots || p1 {
        crate::model::hitbox::powers(&mut super::hitbox::GameAttacks(accessor))
    } else {
        (false, Default::default())
    };
    let powers = if spots { powers } else { Default::default() };
    let read = |f: unsafe fn(usize) -> f32| if spots { f(accessor) } else { 0.0 };
    // The record names the hit only on the frame its knockback was written (the game clears it on the next).
    let launched = if spots { natives::damage_reaction(accessor) } else { 0.0 };
    let struck = if spots && launched > 0.0 { struck(accessor) } else { None };
    let attack = if p1 { ids.attack(status) } else { None };
    let named = if p1 { ids.named_move(status) } else { None };
    let motion = if p1 && (attack.is_some() || named.is_some()) { p1_motion(accessor) } else { 0 };
    Sample {
        stop: natives::is_stop(accessor),
        hitstun,
        shieldstun: ids.shieldstun(status, prev),
        actionable: crate::runtime::features::cpu::actionable(accessor),
        active: p1 && active,
        damage: natives::damage(accessor, 0),
        powers,
        power_mul: read(natives::attack_power_mul),
        weight: read(natives::weight),
        launched,
        struck: struck.map(|(id, slot, _)| (id, slot)),
        dealt: struck.map_or(0.0, |(_, _, dealt)| dealt),
        object_id: if spots { ((accessor + natives::ACCESSOR_OBJECT_ID_FIELD) as *const u32).read() } else { 0 },
        attack,
        named,
        motion,
        angle: if matches!(attack, Some(Move::SideTilt | Move::SideSmash)) { angle_of(motion) } else { None },
        pos: if p1 { p1_position(accessor) } else { None },
        reaction,
        shielding: ids.shielding(status),
        status,
        motion_frame: natives::motion_frame(accessor),
        facing: if lr < 0.0 { -1 } else { 1 },
        airborne: ids.resolved(C::SituationAir) && situation == ids.get(C::SituationAir),
    }
}

fn skip_frame(discard: bool) {
    LANES.set(0, None);
    LANES.set(1, None);
    if discard {
        GRADER.skip();
    }
}

/// One game frame, on P1's entry callback in Training or lobby practice (`cpu::fighter_frame`). `player` is P1's
/// accessor; the primary CPU's comes from the live manager (`cpu::strip_cpu`).
///
/// # Safety
/// `player` is P1's live module accessor; the call is made on the game thread inside the fighter's frame.
pub unsafe fn sample_frame(player: usize, origin: crate::runtime::scene::Session) {
    if !ENABLED.load(Ordering::Acquire) {
        GRADER_LIVE.store(false, Ordering::Relaxed);
        skip_frame(false);
        return;
    }
    let revision = STRIP_REVISION.load(Ordering::Acquire);
    if DEPARTED.swap(false, Ordering::AcqRel) { super::combo::session_clear(); }
    let settings = settings();
    let grader = settings.grader;
    let panes = PANES.load(Ordering::Acquire);
    let parry = super::parry::on();
    let sampling = crate::model::frame_strip::strip_owns_advantage(true, settings.samples(parry), panes);
    let shown = crate::model::frame_strip::strip_owns_advantage(true, settings.on || parry, panes);
    if GRADER_LIVE.load(Ordering::Relaxed) != grader {
        GRADER_LIVE.store(grader, Ordering::Relaxed);
    }
    let input_drill = crate::engine::rr_host::input_observation_wanted() || super::combo::input_observation_wanted();
    let take = rr_host::capture_role();
    let preview = rr_host::preview_role();
    let watching = take != 0 || preview.is_some();
    if player == 0 {
        skip_frame(true);
        return;
    }
    if !sampling && !input_drill && !watching {
        skip_frame(true);
        return;
    }
    if input_drill && rr_host::menu_hides_strip(published::input_owners().contains(Owners::MENU)) {
        skip_frame(true);
        return;
    }
    if crate::runtime::features::states::is_loading() {
        CLEAR_DUE.store(true, Ordering::Relaxed);
        skip_frame(true);
        super::parry::reset();
        return;
    }
    let Some(cpu) = crate::runtime::features::cpu::strip_cpu(player) else {
        skip_frame(true);
        return;
    };
    let read = |at| unsafe { guarded_read(at) };
    crate::model::spacing::publish_lanes(
        &LANES,
        grader,
        FIGHTER_READ.load(Ordering::Acquire),
        read,
        [player, cpu],
        |lane| unsafe {
            if lane == 0 {
                (natives::battle_object_id(player), true)
            } else {
                (natives::battle_object_id(cpu), lane_player())
            }
        },
    );
    let Some(ids) = ids() else {
        skip_frame(true);
        return;
    };
    let cpu_accessor = cpu;
    let spots = spots_wanted();
    let cpu_pass = crate::engine::rr_host::make_actor_cpu();
    if ACTOR_CPU.swap(cpu_pass, Ordering::Relaxed) != cpu_pass {
        CLEAR_DUE.store(true, Ordering::Relaxed);
    }
    let order = crate::model::frame_strip::acting(cpu_pass);
    let p1 = sample(player, &ids, order[0] == 0, spots);
    let cpu = sample(cpu, &ids, order[0] == 1, spots);
    let watched = if take != 0 {
        let fed = rr_host::captured_frames();
        (fed > 0).then(|| (rr_host::CAPTURE_RUN, fed - 1, if take == 1 { (&p1, player) } else { (&cpu, cpu_accessor) }))
    } else if let Some(role) = preview {
        rr_host::fed_run(role).and_then(|(run, fed)| {
            (fed > 0).then(|| (run, fed - 1, if role == Role::Player { (&p1, player) } else { (&cpu, cpu_accessor) }))
        })
    } else {
        None
    };
    if let Some((run, index, (s, accessor))) = watched {
        let mv = ids.attack(s.status).or(ids.named_move(s.status));
        rr_host::watch_feed(run, index, crate::engine::macro_ui::clip_marks::Seen {
            busy: !s.actionable && !s.hitstun && !s.shieldstun,
            mv,
            status: s.status,
            motion_frame: s.motion_frame,
            stop: s.stop,
            // SAFETY: `accessor` is the watched fighter's live accessor of this frame.
            motion: crate::engine::macro_ui::clip_marks::watched_motion(s.motion, mv.is_some(), || unsafe { p1_motion(accessor) }),
        });
    }
    if !sampling && !input_drill {
        skip_frame(true);
        return;
    }
    let taken = GRADER.take();
    #[cfg(feature = "diag")]
    {
        probe_module(0, player, &p1, cpu.damage);
        probe_module(1, cpu_accessor, &cpu, p1.damage);
        probe_damage(0, player, &p1);
        probe_damage(1, cpu_accessor, &cpu);
    }
    #[cfg(not(feature = "diag"))]
    let _ = cpu_accessor;
    // Diag build: P1's busy frames, once per classification. Motion frame changes every frame, so it
    // is not part of the key; logging it each frame rotated practice-diagnostics.log about once a minute
    // and the row gates lost their lines (rc.5 wire-fix, 2026-11-07).
    #[cfg(feature = "diag")]
    {
        static LAST: Mutex<Option<(i32, bool, bool, bool, Option<crate::model::frame_strip::Move>)>> =
            Mutex::new(None);
        let key = (p1.status, p1.stop, p1.active, p1.actionable, p1.attack);
        let mut last = LAST.lock();
        if *last != Some(key) {
            *last = Some(key);
            if !p1.actionable || p1.active || p1.stop {
                crate::runtime::diag_log::diagnostic(format_args!(
                    "[FrameStrip] p1 status={:#x} stop={} active={} actionable={} attack={:?} mf={}",
                    p1.status, p1.stop, p1.active, p1.actionable, p1.attack, p1.motion_frame
                ));
            }
        }
    }
    let physical_inputs = unpack(INPUTS.load(Ordering::Acquire));
    let mut inputs = if cpu_pass { crate::engine::rr_host::make_cpu_inputs() } else { physical_inputs };
    inputs.buttons |= physical_inputs.buttons & RESET_COMMAND;
    // P1's fighter, for a saved combo's "recorded on" (metadata; the existing guarded read, no new native site).
    let p1_kind = if shown || input_drill { p1_fighter([player, cpu_accessor][order[0]]) } else { None };
    let physical_kind = if cpu_pass {
        let kind = crate::engine::rr_host::live_pose(0).fighter_kind;
        (kind >= 0).then_some(kind)
    } else { p1_kind };
    let Some(mut tracker) = TRACKER.try_lock() else {
        GRADER.finish(false);
        return;
    };
    if STRIP_REVISION.load(Ordering::Acquire) != revision || crate::runtime::scene::receipt() != Some(origin) {
        GRADER.finish(false);
        return;
    }
    let new_timeline = APPLIED_REVISION.swap(revision, Ordering::Relaxed) != revision;
    let cleared = CLEAR_DUE.swap(false, Ordering::Relaxed) || new_timeline;
    if cleared {
        clear_live_strip(&mut tracker);
        super::parry::reset();
    }
    #[cfg(feature = "diag")]
    let (check, advantage) = (tracker.stun_check, tracker.advantage());
    let samples = [p1, cpu];
    tracker.step_graded(samples[order[0]], samples[order[1]], inputs, taken);
    if let Some(mut back) = BACK.try_lock() {
        SCROLL.record(&mut back, &tracker);
    }
    if shown || input_drill {
        if let Some(snap) = tracker.snaps().last() {
            let tolerance = super::combo::settings().tolerance;
            crate::engine::rr_host::observe_input(snap, tracker.late(), tolerance, tracker.contact_now());
        }
        // The combo helper reads the same step (SPEC-input-07 §3); lock order TRACKER, then the helper's.
        // SAFETY: `player` is the live P1 accessor of this frame.
        PUBLISHED.observe_player(physical_kind, |kind| unsafe { super::move_names::fighter_id(player, kind) });
        crate::runtime::features::combo::after_strip(&tracker, p1_kind, origin);
    }
    if super::parry::on() {
        let capture = crate::runtime::bridge_state::PracticeCapture::in_session(crate::model::practice_games::Game::Parry, Some(origin));
        super::parry::step(parry_frame(player, &ids, &p1, physical_inputs), physical_kind, tracker.newest().unwrap_or(0), capture);
    }
    STRIP_VIEW.write(Some((revision, *tracker)));
    let recorded = STRIP_REVISION.load(Ordering::Acquire) == revision;
    if !recorded {
        SCROLL.clear();
        PUBLISHED.set_player(None);
    }
    GRADER.finish(recorded);
    #[cfg(feature = "diag")]
    {
        let (check_now, link, advantage_now) = (tracker.stun_check, tracker.latest_link(), tracker.advantage());
        let (read, mark) = (tracker.spot_read.take(), tracker.marks().next());
        drop(tracker);
        if let Some((frame, landed, launch, powers)) = read {
            crate::runtime::diag_log::diagnostic(format_args!(
                "[Spots] stop frame={frame} gained={:.3} launched={:.3} mul={:.4} before={:.3} weight={:.2} attacker={:.3} recorded={:?} powers={powers:?} newest_mark={mark:?}",
                landed.gained, landed.launched, launch.mul, launch.percent, launch.weight, launch.attacker, landed.slot
            ));
        }
        if advantage_now != advantage {
            if let Some(a) = advantage_now {
                crate::runtime::diag_log::diagnostic(format_args!(
                    "[FrameStrip] advantage value={} on_shield={} p1={} cpu={}",
                    a.value, a.on_shield, a.p1, a.cpu
                ));
            }
        }
        diag_frame(&cpu, check, check_now, link);
    }
}

/// Diag build (spots-2 probe): the `AttackModule` floats that scale a hitbox's damage, read raw from the module at accessor `+0xa0` on
/// every frame a fighter attacks or is in the side-smash family, once per change. `AttackModule::get_power` (vtable slot 0x158,
/// `main+0x3dd580`) multiplies `AttackData.power` by the floats at `+0xf0`, `+0xf4`, `+0xe0` (then adds `+0xe4`), `+0xf8`, `+0xfc`,
/// `+0x100`, `+0x104` and `+0x210`, and blends `+0x20c` by its float argument; the charge of a smash is one of them or none of them.
/// The line pairs each fighter's raw floats with its status, motion frame, damage and both fighters' damage, so the Eden probe fits
/// the damage a hit added against every candidate. Every address is type-checked first (Eden answers 0 for an unmapped read).
#[cfg(feature = "diag")]
fn probe_module(who: usize, accessor: usize, s: &Sample, other_damage: f32) {
    use std::fmt;
    /// The module offsets read: `get_power`'s floats, `+0x108` (customize ratio), `+0x1e0` (power up), `+0x208..+0x214`.
    const OFFSETS: [usize; 20] = [0xe0, 0xe4, 0xe8, 0xec, 0xf0, 0xf4, 0xf8, 0xfc, 0x100, 0x104, 0x108, 0x10c, 0x1e0, 0x1e4, 0x208, 0x20c, 0x210, 0x214, 0x238, 0x23c];
    struct Fields([u32; 20]);
    impl fmt::Display for Fields {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            for (i, bits) in self.0.iter().enumerate() {
                write!(f, "{}{:#x}={:?}", if i == 0 { "" } else { " " }, OFFSETS[i], f32::from_bits(*bits))?;
            }
            Ok(())
        }
    }
    static LAST: Mutex<[Option<(i32, bool, bool, [u32; 20])>; 2]> = Mutex::new([None, None]);
    /// Game frames the strip sampled (one per `sample_frame`), so a status's length in frames reads off two lines.
    static FRAME: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let frame = if who == 0 { FRAME.fetch_add(1, Ordering::Relaxed) + 1 } else { FRAME.load(Ordering::Relaxed) };
    let family = (0x2d..=0x2f).contains(&s.status);
    let attacking = s.powers.iter().any(|p| p.damage > 0.0);
    if accessor == 0 || !(attacking || family) {
        return;
    }
    // SAFETY: a read of the live fighter's accessor field; the module pointer is checked (non-null, 8-aligned, a user address) before every field read.
    let module = unsafe { ((accessor + 0xa0) as *const usize).read() };
    if module < 0x1000 || module & 7 != 0 || module >> 47 != 0 {
        return;
    }
    let mut bits = [0u32; 20];
    for (slot, off) in bits.iter_mut().zip(OFFSETS) {
        // SAFETY: inside the AttackModule object (its fields end past 0x23c), read-only.
        *slot = unsafe { ((module + off) as *const u32).read() };
    }
    let key = (s.status, s.stop, attacking, bits);
    let mut last = LAST.lock();
    if last[who] == Some(key) {
        return;
    }
    last[who] = Some(key);
    drop(last);
    crate::runtime::diag_log::diagnostic(format_args!(
        "[SpotsProbe] frame={} who={} status={:#x} stop={} active={} mf={} damage={:.3} other_damage={:.3} powers={:?} fields: {}",
        frame,
        ["p1", "cpu"][who],
        s.status,
        s.stop,
        attacking,
        s.motion_frame,
        s.damage,
        other_damage,
        s.powers,
        Fields(bits)
    ));
}

/// Diag build (spots-3 probe): the fighter's own damage record 0 as the hit handler (`main+0x402cc0`) leaves it, read raw from the
/// DamageModule (accessor `+0xa8`, records from module `+0x18`): the knockback stored at `+0x10` (what `DamageModule::reaction` returns), and
/// the hit's ids copied beside it (attacker object `+0x44`, attack slot `+0x52`, `+0x53`, `+0x55`), once per change, with the thunk's value
/// and the hitstun left. Shows whether the knockback is still there when the strip samples the hit and whether `+0x52` names the slot.
/// Every pointer is type-checked first (Eden answers 0 for an unmapped read).
#[cfg(feature = "diag")]
fn probe_damage(who: usize, accessor: usize, s: &Sample) {
    static LAST: Mutex<[Option<(bool, u32, u32, u32)>; 2]> = Mutex::new([None, None]);
    let pointer = |p: usize| p >= 0x1000 && p & 7 == 0 && p >> 47 == 0;
    if !pointer(accessor) {
        return;
    }
    // SAFETY: the live fighter's accessor; each pointer is checked before it is followed, and the record's fields lie inside its 0x1c0 bytes.
    let (kb, ids, more, after) = unsafe {
        let module = ((accessor + 0xa8) as *const usize).read();
        if !pointer(module) {
            return;
        }
        let rec = ((module + 0x18) as *const usize).read();
        if !pointer(rec) {
            return;
        }
        let word = |at: usize| ((rec + at) as *const u32).read();
        (word(0x10), word(0x50), word(0x44), [word(0x160), word(0x1a0), word(0x8), word(0xc)])
    };
    let key = (s.stop, kb, ids, more);
    let mut last = LAST.lock();
    if last[who] == Some(key) {
        return;
    }
    last[who] = Some(key);
    drop(last);
    crate::runtime::diag_log::diagnostic(format_args!(
        "[SpotsKB] who={} stop={} damage={:.3} thunk={:.3} rec10={:.3} rec50={ids:#010x} slot={} attacker={more:#x} rec160={:.3} rec1a0={:#x} rec08={:.3} rec0c={:.3} weight={:.2} hitstun={:?}",
        ["p1", "cpu"][who],
        s.stop,
        s.damage,
        s.launched,
        f32::from_bits(kb),
        (ids >> 16) & 0xff,
        f32::from_bits(after[0]),
        after[1],
        f32::from_bits(after[2]),
        f32::from_bits(after[3]),
        s.weight,
        s.reaction,
    ));
}

/// Diag build: the hitstun reads and every prediction checked against the free frame seen (SPEC-input-06 §4, `K`),
/// and each new link.
#[cfg(feature = "diag")]
fn diag_frame(cpu: &Sample, before: Option<(u32, u32)>, now: Option<(u32, u32)>, link: Option<crate::model::frame_strip::Link>) {
    use crate::runtime::diag_log::diagnostic;
    static LAST_LINK: Mutex<Option<crate::model::frame_strip::Link>> = Mutex::new(None);
    if let Some(r) = cpu.reaction {
        diagnostic(format_args!("[FrameStrip] reaction r={r} stop={} actionable={}", cpu.stop, cpu.actionable));
    }
    if now != before {
        if let Some((predicted, seen)) = now {
            diagnostic(format_args!("[FrameStrip] stun_check predicted={predicted} seen={seen} k={}", crate::model::frame_strip::K));
        }
    }
    let mut last = LAST_LINK.lock();
    if link != *last {
        *last = link;
        if let Some(l) = link {
            diagnostic(format_args!(
                "[FrameStrip] link verdict={:?} hit={} free={:?} actionable={} press={} input={} window={:?} from={:?} to={:?}",
                l.verdict, l.hit, l.free, l.actionable, l.press, l.input, l.window, l.from, l.to
            ));
        }
    }
}

/// Session clear: leaving Training, a hot swap, a lobby change.
pub fn session_clear() {
    GRADER_LIVE.store(false, Ordering::Relaxed);
    LANES.set(0, None);
    LANES.set(1, None);
    GRADER.skip();
    invalidate_strip();
    crate::runtime::features::combo::session_clear();
}

pub fn on_scroll(event: crate::model::strip_scroll::ScrollEvent, open: bool) {
    SCROLL.publish_selection(event, open);
}

fn invalidate_strip() {
    STRIP_REVISION.fetch_add(1, Ordering::AcqRel);
    SCROLL.clear();
    PUBLISHED.set_player(None);
}

fn clear_live_strip(tracker: &mut Tracker) {
    SCROLL.clear();
    tracker.clear_live_strip(&PUBLISHED);
}

/// The game initialised a fighter object again (`reset_hub::on_init`): a Training reset, a CPU replaced, a respawn.
/// Nothing on the strip happened in this timeline any more, as after a save-state load (review IV-4: a hit just
/// after a reset showed a link spanning it). Kept out of line: the follow-up Eden rows arm its entry on release.
#[inline(never)]
pub fn fighter_initialised() {
    if ENABLED.load(Ordering::Acquire) {
        invalidate_strip();
    }
}

/// The plugin's layout was registered again: every pane is written again.
pub fn on_layout_registered() {
    INVALIDATE.store(true, Ordering::Release);
}

/// One HUD tick: hand every pane write the strip needs to `apply`. Shown unless a menu is open, the row is Off or
/// boot did not enable the display. Returns how many panes were written.
pub fn hud_tick(
    shown: bool,
    draw_settings: Settings,
    parry: Option<&crate::model::parry::View>,
    cells: bool,
    labels: [bool; 2],
    mut apply: impl FnMut(usize, &Look, Changed),
) -> Option<(bool, [Option<u8>; 2], (u32, u32))> {
    // The renderer serializes the single reader of STRIP_VIEW across UI task workers.
    let mut renderer = RENDERER.try_lock()?;
    let revision = STRIP_REVISION.load(Ordering::Acquire);
    let mut tracker = STRIP_VIEW.with_latest(|view, _| {
        view.as_ref().filter(|(stamp, _)| *stamp == revision).map_or_else(Tracker::new, |(_, tracker)| *tracker)
    });
    let (back, columns) = if let Some((now, anchor)) = SCROLL.view() {
        let kept = BACK.try_lock()?;
        let back = kept.rewind(&mut tracker, anchor, now);
        (back, if back.is_some() { kept.columns_back(anchor, now) } else { 0 })
    } else { (None, 0) };
    if INVALIDATE.swap(false, Ordering::AcqRel) { renderer.invalidate(); }
    let (_, history) = renderer.draw_with_spec(
        &tracker, StripDraw { shown, back, spots: draw_settings.spots, parry, history_enabled: draw_settings.link_history, cells, spec: &C },
        |local, look, changed| {
            #[cfg(feature = "diag")]
            if local == crate::model::frame_strip_plan::at::CONTAINER && changed.visible {
                crate::runtime::diag_log::diagnostic(format_args!(
                    "[FrameStrip] shown={} on={}", look.visible, sampling(),
                ));
            }
            apply(local, look, changed)
        },
    );
    let aims = if shown { crate::model::frame_strip_plan::aims_drawn(&tracker, labels) } else { [None; 2] };
    Some((history, aims, if shown { (columns, back.unwrap_or(0)) } else { (0, 0) }))
}
