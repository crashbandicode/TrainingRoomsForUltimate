//! CPU behaviours, the runtime half (package 2): the glue between the game and `model::cpu`.
//!
//! Contract (see `model::cpu::state`): every hook first reads what it needs from the game with no lock
//! held (a game call can re-enter one of these hooks), then takes the one `CPU` lock for the pure
//! decision, releases it, and applies the answer. Nothing here allocates in a hook (the counting
//! allocator's `HookScope` wraps every entry point).
//!
//! * `on_frame` wraps the fighter vtable's on-frame slot: after the game's own frame it registers each
//!   CPU-role body (the role table maps a module accessor to the body's state), ticks the clock once
//!   per simulation frame from the primary body, runs `Cpu::frame` and applies its answer.
//! * The hooks (`cpu_sdi_hook`, `cpu_stick_x_hook`, `cpu_stick_y_hook`, `cpu_clatter_start_hook`,
//!   `cpu_transition_term_hook`) answer from the role table by accessor pointer and call the original
//!   for every body that is not a CPU role.
//! * The game's constants (status kinds, terms, work ids) are asked from the game's own table by name,
//!   once, on the first frame after the table exists (`ensure_consts`).
//!
//! NOT YET SWITCH-RUN: compiled for the Switch, not run on Eden or the console.

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use hos_lock::Mutex;

use crate::engine::lobby::practice_policy::Context;
use crate::model::cpu::defence::SdiAnswer;
use crate::model::cpu::command::CmdFacts;
use crate::model::cpu::facts::{FrameFacts, FrameOut, TechFacts};
use crate::model::cpu::shield::{ButtonAnswer, OosFacts};
use crate::model::cpu::tech::{self, is_tech_situation, StageClass, TechChange, TechRequest};
use crate::model::cpu::status;
use crate::model::cpu::hash::hash40;
use crate::model::cpu::playback::PlaybackState;
use crate::model::cpu::ids::{self, Table, C, UNRESOLVED};
use crate::model::cpu::role::{is_cpu_role, FighterKey, FrameReceipt, Scene, LOBBY_CPU_ENTRY};
use crate::model::cpu::settings::CpuSettings;
use crate::model::cpu::state::Cpu;
use crate::model::cpu::status::Situation;
use crate::model::lra_reset::{self, HubStep};
use crate::model::sites_pkg2;
use crate::model::storage::FixedPath;
use crate::runtime::alloc::{HookId, HookScope};
use crate::runtime::diag_log::diagnostic;
use crate::runtime::features::{hide_cpu, notices, recorder, reset_hub, states};
use crate::runtime::game::{self, natives};

#[path = "cpu_role_adapter.rs"]
mod role_adapter;

/// The CPU behaviours' state; `None` until `init`.
static DEPARTED: AtomicBool = AtomicBool::new(false);

pub(super) fn end_practice(owner: crate::runtime::scene::Session) {
    SHIELD_ACCESS.return_loan(|| unsafe { release_shield_multiplier() });
    clear_taunts(owner);
    DEPARTED.store(true, Ordering::Release);
    hide_cpu::end_practice(owner);
    forget_player_position();
}

static CPU: Mutex<Option<Cpu>> = Mutex::new(None);

// The few resolved constants a hook compares before it takes the lock.
static CONSTS_READY: AtomicBool = AtomicBool::new(false);
/// Separate from capability admission: enabled only after non-hook UI initialization.
pub(super) static TECH_INIT: crate::model::cpu::tech_init::Init = crate::model::cpu::tech_init::Init::new();

/// Existing heartbeat callback: no native lookup and no wait for game readiness.
pub fn service_tech_init() {
    static HITLAG_BINDING: crate::model::tech_hitlag::Binding = crate::model::tech_hitlag::Binding::new();
    if !HITLAG_BINDING.ready(|| super::tech::bind_hitlag(super::tech_hitlag::PROVIDER)) {
        return;
    }
    TECH_INIT.service(|ids| unsafe { super::tech::init(ids) });
}
static CONST_ATTEMPTS: AtomicU32 = AtomicU32::new(0);
/// Every game constant the hooks read, by `C`: filled by `ensure_consts`, `UNRESOLVED` until then.
static CONSTS: [AtomicI32; ids::COUNT] = [const { AtomicI32::new(UNRESOLVED) }; ids::COUNT];
/// The three `sys_clatter` effect attributes OR-ed, or 0 when one did not resolve.
static CLATTER_EFFECT_ATTRIBUTES: AtomicU32 = AtomicU32::new(0);
/// `phx::Hash40` of `just_shield_off`, the parry animation.
static PARRY_MOTION: AtomicU64 = AtomicU64::new(0);
/// `phx::Hash40` of `dash`, `just_shield_off` (already above) and `sys_smash_flash_s`.
static DASH_MOTION: AtomicU64 = AtomicU64::new(0);
static FLASH_EFFECT: AtomicU64 = AtomicU64::new(0);
/// rc.13 Taunts (`model::taunts`): Player 1's bodies (slot 0, and slot 1 for Nana) with their denied appeals, published by
/// `taunt_frame` for the transition-term hook.
static TAUNTS: [crate::model::taunts::Publication; 2] = [const { crate::model::taunts::Publication::new() }; 2];
/// The mash hooks and natives were installed.
static MASH_ON: AtomicBool = AtomicBool::new(false);
/// `phx::Hash40` of `common`, `shield_dec1` and `shield_recovery1` (the parameter hook compares them).
static PARAM_HASHES: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
/// SPEC-cpu-04's hooks and natives were installed (the frame wrapper reads the tech facts only then).
static TECH_ON: AtomicBool = AtomicBool::new(false);
/// The five tech effects hidden while a tech animation plays (`phx::Hash40`), set with the constants.
static TECH_EFFECTS: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];
/// The player entry's last seen x (an `f32`'s bits), for the In / Out rule.
static PLAYER_X: AtomicU32 = AtomicU32::new(0);
static PLAYER_Y: AtomicU32 = AtomicU32::new(0);
static PLAYER_Z: AtomicU32 = AtomicU32::new(0);
/// The player entry has been seen this session (its position is valid for the distance triggers).
static PLAYER_VALID: AtomicBool = AtomicBool::new(false);

/// Diag: the save-state-loading fact the CPU last saw (logged on change).
static LAST_SAVE_LOADING: AtomicBool = AtomicBool::new(false);

/// The scene the behaviours are live in (decision B4; the waiting room is package 6's).
static LOBBY: AtomicBool = AtomicBool::new(false);

/// Frames to keep asking for the constants before giving up (the table is built early; a game whose
/// table never answers must not cost a call per frame for ever).
const CONST_ATTEMPT_LIMIT: u32 = 900;

/// The diag build counts how often each hook ran, so the per-frame budget is measured, not estimated
/// (docs/implementation-packages.md (removed after v0.2.0-rc.1; see that tag), package 2). The shipped build compiles all of this away.
#[cfg(feature = "diag")]
mod counts {
    use std::sync::atomic::{AtomicU32, Ordering};

    pub const FRAME: usize = 0;
    pub use super::counts_index::*;
    static COUNTS: [AtomicU32; 11] = [const { AtomicU32::new(0) }; 11];
    /// One line per this many primary-body frames.
    const REPORT_EVERY: u32 = 600;

    pub fn bump(which: usize) {
        COUNTS[which].fetch_add(1, Ordering::Relaxed);
    }

    /// Called once per primary-body frame: write and clear the counts every `REPORT_EVERY` frames.
    pub fn report_if_due() {
        if COUNTS[FRAME].load(Ordering::Relaxed) < REPORT_EVERY {
            return;
        }
        let take = |i: usize| COUNTS[i].swap(0, Ordering::Relaxed);
        crate::runtime::diag_log::diagnostic(format_args!(
            "[TrainingRooms] cpu_hook_counts frames={} sdi={} stick_x={} stick_y={} clatter_start={} transition_term={} motion_change={} quake_pos={} command_flag={} air_kind={} stick_dir={} heap_allocations={}",
            take(FRAME),
            take(SDI),
            take(STICK_X),
            take(STICK_Y),
            take(CLATTER_START),
            take(TRANSITION_TERM),
            take(MOTION_CHANGE),
            take(QUAKE_POS),
            take(COMMAND_FLAG),
            take(AIR_KIND),
            take(STICK_DIR),
            crate::runtime::alloc::hook_allocations()
        ));
    }
}

/// The hook indices, the same in both builds (the shipped `bump` ignores them).
mod counts_index {
    pub const SDI: usize = 1;
    pub const STICK_X: usize = 2;
    pub const STICK_Y: usize = 3;
    pub const CLATTER_START: usize = 4;
    pub const TRANSITION_TERM: usize = 5;
    pub const MOTION_CHANGE: usize = 6;
    pub const QUAKE_POS: usize = 7;
    pub const COMMAND_FLAG: usize = 8;
    pub const AIR_KIND: usize = 9;
    pub const STICK_DIR: usize = 10;
}

/// One line for an answer a behaviour gave, in the diag build or for a subscribed hardware bridge (`export::wanted`).
/// The line is formatted on the caller's stack into the fixed ring: nothing allocates.
macro_rules! cpu_event {
    ($($arg:tt)*) => {{
        if crate::runtime::export::wanted() {
            diagnostic(format_args!("[TrainingRooms] cpu_event {}", format_args!($($arg)*)));
        }
    }};
}

/// Log an answer only when it differs from the last one logged for the same hook and body, so a
/// per-frame hook costs one line per change. `None` (the hook gave no answer) re-arms the line.
macro_rules! cpu_event_on_change {
    ($hook:expr, $body:expr, $value:expr, $($arg:tt)*) => {{
        if crate::runtime::export::wanted() && seen($hook, $body, $value) {
            cpu_event!($($arg)*);
        }
    }};
}

/// The hook gave no answer for this body; the next answer is logged again.
macro_rules! cpu_event_rearm {
    ($hook:expr, $body:expr) => {{
        if crate::runtime::export::wanted() {
            let _ = seen($hook, $body, None);
        }
    }};
}

/// The hooks that log on change (an index into `LAST_SEEN`).
mod ev {
    pub const AIRDODGE: usize = 0;
    pub const SDI_NONE: usize = 1;
    pub const TECH: usize = 2;
    pub const CMD1: usize = 4;
    pub const CMD2: usize = 5;
    pub const AIR_KIND: usize = 6;
    pub const STICK_DIR: usize = 7;
    pub const CROUCH: usize = 8;
    pub const GUARD_ON: usize = 9;
    pub const GUARD_OFF: usize = 10;
    pub const FULL_HOP: usize = 11;
    pub const TILT: usize = 12;
    pub const SHIELD_PARAM: usize = 13;
    pub const CLIMB_DENIED: usize = 14;
    pub const STATUS: usize = 15;
    pub const ROLE: usize = 16;
    pub const DI_CALL: usize = 17;
    pub const TECH_CALL: usize = 18;
    pub const OOS_CALL: usize = 19;
    pub const TAUNT: usize = 20;
    pub const HIDE: usize = 21;
    #[cfg(feature = "diag")]
    pub const TAG: usize = 22;
    pub const COUNT: usize = 23;
}

static LAST_SEEN: [[AtomicU64; 16]; ev::COUNT] = [const { [const { AtomicU64::new(u64::MAX) }; 16] }; ev::COUNT];

/// True when `value` is an answer and differs from the one logged last for (`hook`, `body`).
fn seen(hook: usize, body: usize, value: Option<u64>) -> bool {
    let new = value.unwrap_or(u64::MAX);
    let old = LAST_SEEN[hook][body & 15].swap(new, Ordering::Relaxed);
    value.is_some() && old != new
}

/// The diag build counts the hook; the shipped build's body is empty.
fn bump(_which: usize) {
    #[cfg(feature = "diag")]
    counts::bump(_which);
}

/// The last published settings generation the CPU adopted (only read and written under `CPU`).
static ADOPTED: AtomicU32 = AtomicU32::new(0);

#[cfg(feature = "diag")]
pub fn adopted_settings_generation() -> u32 {
    ADOPTED.load(Ordering::Acquire)
}

/// Run `f` on the CPU state; a newly published value (`published::Live`) is adopted first. `CPU` is taken by game threads only
/// (stream/sync): the menu worker publishes through `published`, never through this lock.
fn with<R>(f: impl FnOnce(&mut Cpu) -> R) -> Option<R> {
    let mut guard = CPU.lock();
    let cpu = guard.as_mut()?;
    if DEPARTED.swap(false, Ordering::AcqRel) {
        role_adapter::scene_departed(cpu);
        hide_cpu::publish(crate::runtime::scene::PRACTICE.current(), cpu);
    }
    if crate::runtime::scene::PRACTICE.current().is_some() {
        if let Some(live) = crate::runtime::published::live_if_newer(&ADOPTED) {
            cpu.publish(live.cpu, crate::runtime::published::take_rerolls());
        }
    }
    adopt_playback(cpu);
    Some(f(cpu))
}

/// Product launch ownership: no wait on the CPU state from a hook.
pub(super) fn tech_player_receipt() -> Result<Option<FrameReceipt>, ()> {
    role_adapter::try_player_receipt(|| CPU.try_lock(), try_role_scene().map_err(|_| ()))
}

/// P1's entry incarnation exists for human control too; the CPU-role table only registers opponents.
pub(crate) fn pilot_player_frame(frame: FrameReceipt) -> bool {
    CPU.try_lock().is_some_and(|guard| guard.as_ref().is_some_and(|cpu| cpu.roles.receipt(0) == Some(frame)))
}

/// Check the lifetime of a copied Tech outline from input without observing native state.
pub(super) fn cached_tech_player_matches(receipt: FrameReceipt) -> bool {
    CPU.try_lock().is_some_and(|guard| guard.as_ref().is_some_and(|cpu| cpu.roles.current(receipt)))
}

/// Create the state (boot, before any hook is installed).
pub fn init(settings: CpuSettings, seed: u64) {
    *CPU.lock() = Some(Cpu::new(settings, seed));
}

/// The CPU takes the choices of the `reroll::*` bits again (package 6: the waiting room's practice start re-rolls every cached choice
/// from the live menu).
pub fn request_rerolls(rerolls: u8) {
    with(|cpu| cpu.request_rerolls(rerolls));
}

/// A practice body departed (package 6): its hidden-tech record is dropped.
pub fn forget_hidden_entry(entry: usize) {
    with(|cpu| cpu.forget_hidden_entry(entry));
}

/// The practice scene ended (package 6): no hidden-tech record survives it.
pub fn forget_hidden_scene() {
    with(Cpu::forget_hidden);
}

/// Numeric native owner id, captured BEFORE any nested entry/body destruction.
pub fn entry_departed(owner: u32) {
    let origin = crate::runtime::scene::PRACTICE.current();
    hide_cpu::entry_departed(owner);
    with(|cpu| {
        role_adapter::entry_departed(cpu, owner);
        hide_cpu::publish(origin, cpu);
    });
    if owner == 0 { forget_player_position(); }
    if owner == 1 || owner == LOBBY_CPU_ENTRY as u32 { super::edge_juggle::practice_cpu::cpu_entry_departed(); }
}

/// Unconditional scene retirement, including when no save/record lease exists.
pub fn scene_departed() {
    let origin = crate::runtime::scene::PRACTICE.current();
    with(|cpu| {
        role_adapter::scene_departed(cpu);
        hide_cpu::publish(origin, cpu);
    });
    hide_cpu::restore();
    forget_player_position();
    if let Some(owner) = origin { clear_taunts(owner); }
}

fn forget_player_position() {
    PLAYER_VALID.store(false, Ordering::Release);
    PLAYER_X.store(0, Ordering::Relaxed);
    PLAYER_Y.store(0, Ordering::Relaxed);
    PLAYER_Z.store(0, Ordering::Relaxed);
}
/// Package 6 sets this when the waiting room's practice is active.
pub fn set_lobby(on: bool) {
    LOBBY.store(on, Ordering::Release);
    crate::runtime::scene::set_lobby_active(on);
    with(|cpu| cpu.scene = if on { Scene::Lobby } else { Scene::Training });
}

/// One step of the Training reset hub (`reset_hub::run`), for every body.
pub fn hub_step(step: HubStep) {
    with(|cpu| cpu.hub_step(step));
}

fn player_pos() -> (f32, f32, f32) {
    (
        f32::from_bits(PLAYER_X.load(Ordering::Relaxed)),
        f32::from_bits(PLAYER_Y.load(Ordering::Relaxed)),
        f32::from_bits(PLAYER_Z.load(Ordering::Relaxed)),
    )
}

fn player_pos_valid() -> bool {
    PLAYER_VALID.load(Ordering::Relaxed)
}

fn player_x() -> f32 {
    f32::from_bits(PLAYER_X.load(Ordering::Relaxed))
}

/// The constant table once the game's table has answered (package 4's recorder reads its own ids).
pub fn ids() -> Option<Table> {
    if !CONSTS_READY.load(Ordering::Acquire) {
        return None;
    }
    CPU.lock().as_ref().map(|cpu| cpu.ids.clone())
}

/// `SITUATION_KIND_GROUND` once the game's constants are resolved, else `UNRESOLVED`.
pub fn situation_ground() -> i32 {
    konst(C::SituationGround)
}

/// The entry of the primary CPU body for the current scene.
pub fn primary_entry_now() -> u8 {
    primary_entry(LOBBY.load(Ordering::Acquire))
}

/// The playback slot (0..=4) at the head of body key's mash queue, when the head is a Playback Slot.
pub fn mash_head(key: FighterKey) -> Option<u8> {
    with(|cpu| cpu.fighters[key.index()].mash.queue.current().and_then(|a| a.playback_slot())).flatten()
}

/// Aerial Drift for the body `key` at `cpu_x` facing `lr`: the recorder writes it to the CPU's controller.
pub fn aerial_drift(key: FighterKey, cpu_x: f32, lr: f32) -> Option<Option<f32>> {
    with(|cpu| cpu.aerial_drift(key, player_x() - cpu_x, lr)).flatten()
}

/// The recorder is done with the head (the playback it asked for ended or was refused).
pub fn mash_pop(key: FighterKey) {
    with(|cpu| {
        cpu.fighters[key.index()].mash.queue.complete();
    });
}

/// The recorder's state, for the CPU specs that yield to a playback (decisions B5 / N4).
static RECORDER_PLAYBACK: crate::runtime::scene::Request = crate::runtime::scene::Request::new();

pub fn set_playback(origin: crate::runtime::scene::Session, state: PlaybackState) {
    RECORDER_PLAYBACK.post(&crate::runtime::scene::PRACTICE, origin, state.bits());
}

/// Called with CPU borrowed before a decision can use the recorder's state.
fn adopt_playback(cpu: &mut Cpu) {
    cpu.playback = PlaybackState::from_bits(RECORDER_PLAYBACK.peek(&crate::runtime::scene::PRACTICE).unwrap_or(0));
}

fn admitted_role_scene(scene: Option<Scene>, context: Option<Context>) -> Option<Scene> {
    let scene = match (scene, context) {
        (Some(Scene::Training), Some(Context::Training)) => Some(Scene::Training),
        (Some(Scene::Lobby), Some(Context::Waiting)) => Some(Scene::Lobby),
        _ => None,
    };
    if scene.is_none() { forget_player_position(); }
    scene
}

/// Fresh native context, not a remembered Lobby flag or a later CPU frame.
fn role_scene() -> Option<Scene> {
    admitted_role_scene(crate::runtime::scene::current(), crate::runtime::lobby::training::practice::context())
}

/// Unknown menu eligibility is Busy, never a scene departure or a new receipt.
fn try_role_scene() -> Result<Option<Scene>, crate::runtime::compat::menu::MenuBusy> {
    let scene = crate::runtime::scene::current();
    let context = crate::runtime::lobby::training::practice::try_context()?;
    Ok(admitted_role_scene(scene, context))
}

/// All accessor-only hooks pass through current scene AND generation admission.
pub(super) fn role_of(accessor: usize) -> Option<FighterKey> {
    let scene = Some(role_scene()?);
    // The selected Mash attacker belongs to its real-move plan, including while it holds P1.
    if unsafe { super::mashout::owns_cpu(accessor) || super::edge_juggle::controls_cpu(accessor) } {
        return None;
    }
    with(|cpu| role_adapter::role(cpu, scene, accessor))
        .flatten()
        .filter(|&key| {
            !(super::edge_juggle::suspends_cpu_settings(key)
                || key.entry == primary_entry(scene == Some(Scene::Lobby)) && super::btt_camera::placing())
        })
}

/// A command query produces the existing mash decision. The AI epilogue owns its delivery.
pub(super) mod reaction {
    use super::{FighterKey, CPU};
    use crate::runtime::scene::{self, Request, Session, PRACTICE};

    static MASH_STOP: Request = Request::new();

    pub(super) fn observed(owner: Session, key: FighterKey) {
        MASH_STOP.post(&PRACTICE, owner, key.index() as u8);
    }

    pub(in crate::runtime::features) fn interrupt(session: Session, key: FighterKey, accessor: usize) -> bool {
        MASH_STOP.peek(&PRACTICE) == Some(key.index() as u8) && scene::receipt() == Some(session)
            && CPU.lock().as_ref().is_some_and(|cpu| cpu.roles.accessor_of(Some(cpu.scene), key) == Some(accessor))
    }

    pub(in crate::runtime::features) fn clear(owner: Session) { MASH_STOP.clear_for(owner); }
}

/// Native aerial drift is the current reaction input source.
pub(super) unsafe fn reaction_contribution(session: crate::runtime::scene::Session, key: FighterKey,
    accessor: usize, stock: crate::model::recording::Inject) -> Option<crate::model::recording::Inject> {
    if !crate::runtime::scene::PRACTICE.owns(session) { return None; }
    let facing = f32::from(recorder::facing_of(natives::lr(accessor)));
    let x = aerial_drift(key, natives::pos_x(accessor), facing)??;
    Some(crate::model::recording::Inject { stick_x: x, clamped_x: x, ..stock })
}

/// Ask the game's table for every constant, once. Returns whether the table is ready. Called from the
/// frame wrapper outside its `HookScope` (it copies a table, no heap, but the log line formats text).
fn ensure_consts() -> bool {
    if CONSTS_READY.load(Ordering::Acquire) {
        return true;
    }
    if CONST_ATTEMPTS.fetch_add(1, Ordering::Relaxed) >= CONST_ATTEMPT_LIMIT {
        return false;
    }
    let mut table = Table::unresolved();
    // SAFETY: only reached from the frame wrapper, installed after `lua_const_lookup` passed its guard.
    let missing = table.resolve(|key| unsafe { game::lua_const(key) });
    if missing == ids::COUNT {
        return false; // the game's table is not built yet; ask again next frame
    }
    for (slot, value) in CONSTS.iter().zip(table.values()) {
        slot.store(*value, Ordering::Release);
    }
    PARRY_MOTION.store(hash40("just_shield_off"), Ordering::Release);
    DASH_MOTION.store(hash40("dash"), Ordering::Release);
    FLASH_EFFECT.store(hash40("sys_smash_flash_s"), Ordering::Release);
    for (slot, name) in PARAM_HASHES.iter().zip(["common", "shield_dec1", "shield_recovery1"]) {
        slot.store(hash40(name), Ordering::Release);
    }
    for (slot, name) in TECH_EFFECTS.iter().zip(["sys_nopassive", "sys_down_smoke", "sys_passive", "sys_crown", "sys_crown_collision"]) {
        slot.store(hash40(name), Ordering::Release);
    }
    let attributes = [C::EffectNoJointScale, C::EffectFollow, C::EffectConcludeStatus];
    if attributes.iter().all(|c| table.resolved(*c)) {
        CLATTER_EFFECT_ATTRIBUTES.store(attributes.iter().fold(0u32, |mask, c| mask | table.get(*c) as u32), Ordering::Release);
    }
    if missing > 0 {
        let mut names = FixedPath::<400>::new();
        for name in table.missing().take(6) {
            let _ = std::fmt::Write::write_fmt(&mut names, format_args!("{name} "));
        }
        diagnostic(format_args!("[TrainingRooms] cpu constants missing={missing}: {}", names.as_str()));
    }
    if crate::runtime::export::wanted() {
        // The resolved table by name, so a log's status, term and work ids can be read by name.
        let mut line = FixedPath::<700>::new();
        let mut count = 0;
        for (name, value) in table.resolved_entries() {
            let _ = std::fmt::Write::write_fmt(&mut line, format_args!("{name}={value} "));
            count += 1;
            if count % 6 == 0 {
                diagnostic(format_args!("[TrainingRooms] cpu_ids {}", line.as_str()));
                line = FixedPath::new();
            }
        }
        if count % 6 != 0 {
            diagnostic(format_args!("[TrainingRooms] cpu_ids {}", line.as_str()));
        }
    }
    TECH_INIT.publish(&table);
    with(|cpu| cpu.ids = table);
    CONSTS_READY.store(true, Ordering::Release);
    true
}

// ---- the per-frame dispatch ---------------------------------------------------------------------------

static ORIGINAL_FRAME: AtomicUsize = AtomicUsize::new(0);

type OnFrame = extern "C" fn(usize, usize, usize, usize, usize, usize, usize, usize) -> usize;

/// Fighter object layout (read from the owned 13.0.5 `main`, `tests/cpu_sites.rs` and the on-init
/// notes): the fighter kind at +0xc, the entry id at +0x10, the module accessor pointer at +0x20.
const FIGHTER_KIND_FIELD: usize = 0xc;
const FIGHTER_ENTRY_FIELD: usize = lra_reset::FIGHTER_ENTRY_ID_FIELD;
const FIGHTER_ACCESSOR_FIELD: usize = 0x20;

extern "C" fn on_frame(a0: usize, a1: usize, a2: usize, a3: usize, a4: usize, a5: usize, a6: usize, a7: usize) -> usize {
    // The waiting-room clock, on every fighter frame and every station, before this frame reads the scene.
    crate::runtime::lobby::update();
    // Revoke an ended scope BEFORE the original can enter role-based hooks.
    // A receipt captured now cannot register after destruction in a callback.
    let origin = crate::runtime::scene::receipt();
    let receipt = origin.and_then(|_| {
        let _scope = HookScope::enter();
        let scene = role_scene();
        let entry = if a0 == 0 { -1 } else {
            unsafe { ((a0 + FIGHTER_ENTRY_FIELD) as *const i32).read() }
        };
        let (receipt, retired) = with(|cpu| {
            let had_roles = cpu.roles.any();
            let receipt = role_adapter::before_frame(cpu, scene, entry);
            let retired = had_roles && !cpu.roles.any();
            if retired {
                hide_cpu::publish(origin, cpu);
            }
            (receipt, retired)
        }).unwrap_or((None, false));
        if retired { recorder::session_clear(origin, false); }
        receipt
    });
    let pilot = unsafe { crate::runtime::p1::incoming(a0, origin.zip(receipt)) };
    // SAFETY: `ORIGINAL_FRAME` holds the guarded original on-frame address (set by `install_frame`).
    let original: OnFrame = unsafe { std::mem::transmute(ORIGINAL_FRAME.load(Ordering::Acquire)) };
    // Package 4, S4-4: the capture observers and the clip preview see the state the game is about to advance.
    unsafe { crate::runtime::macros::frame_before(a0) };
    let result = original(a0, a1, a2, a3, a4, a5, a6, a7);
    unsafe { crate::runtime::macros::frame_after(a0) };
    if origin.is_none() || crate::runtime::scene::receipt() != origin { return result; }
    unsafe { super::placement::ran(a0) };
    unsafe { crate::runtime::roster::character_roster::mii_hud_portrait::hold_portrait_body(a0) };
    unsafe { crate::runtime::macros::practice_frame_after(a0, origin) };
    let ready = ensure_consts();
    let _scope = HookScope::enter_hook(HookId::CpuFrame);
    if ready {
        // SAFETY: `a0` is the fighter object the game just ran a frame of.
        unsafe { fighter_frame(a0, receipt, origin) };
        unsafe { crate::runtime::features::mashout::frame(a0, origin, receipt) };
        // SPEC-core-06: the hitbox visualizer's pass (a readiness boundary: nothing until boot installed it), after the combo and
        // before the save states (SPEC-core-01 §5.2).
        unsafe { let _ = super::btt::frame(a0, origin); }
        let mut kept_cursor = None;
        // Open the live Edge plan before HB1 samples P1 for its first CPU think.
        unsafe { super::edge_juggle::frame(a0, origin) };
        unsafe { crate::runtime::features::hitbox::frame(a0, origin, &mut kept_cursor) };
        // Product hold/restore uses the existing post-native seam and fresh lifetime receipt.
        unsafe { super::tech_adapter::frame(a0, receipt, origin) };
        unsafe { crate::runtime::features::tech::frame(a0, origin) };
        // S0 research only, after the ordinary hide and practice-game passes.
        #[cfg(feature = "diag")]
        unsafe {
            let scene = role_scene();
            let fresh = receipt.filter(|&r| {
                with(|cpu| role_adapter::current_frame(cpu, scene, r)).unwrap_or(false)
            });
            crate::runtime::features::tech_spike::frame(a0, fresh);
            super::stage_probe::frame(a0);
        }
        let primary_p1 = a0 != 0
            && unsafe { ((a0 + FIGHTER_ENTRY_FIELD) as *const i32).read() } == 0
            && unsafe { ((a0 + FIGHTER_KIND_FIELD) as *const i32).read() } != konst(C::KindNana);
        if primary_p1 {
            let want_camera = super::btt_camera::update_placement();
            unsafe { super::btt_camera::frame(origin, want_camera) };
        }
        // The Eggs-ercise CPU target's player tag: the game turns its flag off for the placed CPU, so when the pass just run asked
        // for it, the flag is written on again, the one write after the placement.
        if let (Some(accessor), Some(frame), Some(session)) = (kept_cursor, receipt, origin) {
            unsafe { hide_cpu::write_kept_cursor(FrameOwner { session, frame, accessor }, konst(C::WorkFlagCursor)) };
        }
        // Package 3: the save-state step runs on the same per-fighter callback, after the CPU's.
        {
            let _state = HookScope::enter_hook(HookId::StateFrame);
            crate::runtime::features::states::frame(a0, origin);
        }
        unsafe { super::record_place::frame(a0, origin) };
        if primary_p1 {
            unsafe { super::lockon::update_practice_items(a0, origin) };
        }
        // Package 6: the CPU-as-P1 fallback's step (nothing when the pilot is absent-and-not-installed or present).
        unsafe { crate::runtime::p1::frame(pilot) };
        // Package 6: Player 1's body refreshes the waiting-room practice entry lease, once per game frame.
        unsafe { crate::runtime::lobby::frame(a0, origin) };
    }
    result
}

/// The entry whose first body is the primary CPU body (the clock ticks from it).
fn primary_entry(lobby: bool) -> u8 {
    if lobby {
        LOBBY_CPU_ENTRY as u8
    } else {
        1
    }
}

unsafe fn fighter_frame(fighter: usize, receipt: Option<FrameReceipt>, origin: Option<crate::runtime::scene::Session>) {
    if fighter == 0 {
        return;
    }
    let entry = ((fighter + FIGHTER_ENTRY_FIELD) as *const i32).read();
    let accessor = ((fighter + FIGHTER_ACCESSOR_FIELD) as *const usize).read();
    if accessor == 0 || !lra_reset::entry_id_valid(entry) {
        return;
    }
    // The shared scene wrapper (pkg6 D4): native Training or an active lobby practice, never during a hot swap.
    let scene_now = role_scene();
    let training = scene_now.is_some();
    let current_frame = receipt.is_some_and(|receipt|
        with(|cpu| role_adapter::current_frame(cpu, scene_now, receipt)).unwrap_or(false));
    if entry == 0 {
        // A disabled override returns the borrowed parameter within practice.
        let Some(origin) = origin else { return };
        damage_multiplier_frame(origin, training);
        // rc.13 Taunts: also outside Training, where it publishes "deny nothing".
        taunt_frame(fighter, accessor, origin, training && current_frame);
        // The player entry: remember where it stands (a body's In / Out is relative to it).
        if training && current_frame {
            frame_advantage(accessor);
            // SPEC-input-06: the frame strip's frame (nothing unless the display is enabled and On).
            crate::runtime::features::input_display::sample_frame(accessor, origin);
            PLAYER_X.store(natives::pos_x(accessor).to_bits(), Ordering::Relaxed);
            mash_player_position(accessor);
            // Fix round 2026-11-23, F3: Player 1's fighter is red while its own take is open.
            recorder::tint_player(origin, accessor);
        }
        return;
    }
    if !training {
        let cleared = with(|cpu| {
            if crate::runtime::scene::PRACTICE.current().is_some_and(|owner| Some(owner) != origin) { return false; }
            let any = cpu.roles.any();
            if any {
                cpu.clear_session();
                hide_cpu::publish(origin, cpu);
            }
            any
        });
        // Package 4's session state (recorder, chords, notices) goes with it; outside the CPU lock.
        if cleared == Some(true) {
            recorder::session_clear(origin, false);
        }
        return;
    }
    let Some(session) = origin.filter(|s| crate::runtime::scene::receipt() == Some(*s)) else { return };
    let Some(receipt) = receipt.filter(|_| current_frame) else { return };
    let scene = scene_now.unwrap_or(Scene::Training);
    let lobby = scene == Scene::Lobby;
    // Training's No. of CPUs decides whether an entry above 1 is a CPU or one of TR's parked entries (`is_cpu_role`).
    let cpus = if scene == Scene::Training && entry >= 2 {
        crate::runtime::roster::character_roster::training_cpu_quantity()
    } else {
        None
    };
    if !is_cpu_role(scene, entry, reset_hub::cpu_operated(fighter), cpus) {
        with(|cpu| {
            if crate::runtime::scene::PRACTICE.owns(session) && cpu.roles.current(receipt) {
                cpu.roles.forget(accessor);
                hide_cpu::publish(Some(session), cpu);
            }
        });
        return;
    }
    let kind = ((fighter + FIGHTER_KIND_FIELD) as *const i32).read();
    let partner = konst(C::KindNana) == kind;
    let Some(key) = FighterKey::new(entry, partner) else { return };

    // Read the facts with no lock held.
    let save_loading = states::is_loading();
    let status = natives::status_kind(accessor);
    let prev_status = natives::prev_status_kind(accessor, 0);
    let situation = natives::situation_kind(accessor);
    let prev_situation = natives::prev_situation_kind(accessor);
    let motion_frame = natives::motion_frame(accessor) as i32;
    let cpu_x = natives::pos_x(accessor);
    let (catch_cliff, cont_cliff_attack) = ledge_facts(accessor, situation);
    let (falling, reserve_dive) = mash_facts(accessor);
    let penalty_flag = konst(C::WorkFlagDisableEscapePenalty);
    let penalty_disabled = penalty_flag != UNRESOLVED && natives::is_flag(accessor, penalty_flag);
    let primary = !key.partner && key.entry == primary_entry(lobby);
    let tech = tech_facts(accessor, status, primary);
    let speed = crate::runtime::features::game_speed::current();
    let practice_owned = super::mashout::owns_cpu(accessor)
        || super::edge_juggle::suspends_cpu_settings(key)
        || key.entry == primary_entry(lobby) && super::btt_camera::placing();
    let trap = super::edge_juggle::trap_options(session, accessor);

    let out = with(|cpu| {
        if !crate::runtime::scene::PRACTICE.owns(session) || !cpu.roles.set(receipt, accessor, key) { return None; }
        let facts = FrameFacts {
            status,
            prev_status,
            situation: Situation::of(&cpu.ids, situation),
            prev_situation: Situation::of(&cpu.ids, prev_situation),
            motion_frame,
            player_x: player_x(),
            cpu_x,
            catch_cliff,
            cont_cliff_attack,
            tech,
            falling,
            reserve_dive,
            penalty_disabled,
            request: hide_cpu::requested(),
        };
        cpu.fighters[key.index()].kind = kind;
        // A save state loading is package 3's fact (`states::is_loading`, the load machine's own flag).
        cpu.save_loading = save_loading;
        if crate::runtime::export::wanted() && LAST_SAVE_LOADING.swap(save_loading, Ordering::AcqRel) != save_loading {
            cpu_event!("save_loading={save_loading}");
        }
        if primary {
            cpu.tick_update(speed);
            #[cfg(feature = "diag")]
            {
                counts::bump(counts::FRAME);
            }
        }
        let out = match trap {
            Some(options) if practice_owned => cpu.trap_frame(key, &facts, options),
            _ if practice_owned => cpu.practice_frame(key),
            _ => cpu.frame(key, &facts),
        };
        let sample_id = hide_cpu::needs_id(cpu, key);
        if !sample_id {
            cpu.fighters[key.index()].object_id = None;
            hide_cpu::publish(Some(session), cpu);
        }
        Some((out, sample_id))
    }).flatten();
    cpu_event_on_change!(
        ev::ROLE,
        key.index(),
        Some(accessor as u64),
        "role entry={} partner={} kind={kind} lobby={lobby} accessor={accessor:#x}",
        key.entry,
        key.partner
    );
    cpu_event_on_change!(
        ev::STATUS,
        key.index(),
        Some((u64::from(status as u32) << 32) | u64::from(situation as u32)),
        "status entry={} partner={} status={status} prev={prev_status} situation={situation} motion_frame={motion_frame}",
        key.entry,
        key.partner
    );
    #[cfg(feature = "diag")]
    cursor_probe(key, accessor);
    if let Some((out, sample_id)) = out {
        let owner = FrameOwner { session, frame: receipt, accessor };
        if sample_id { owner.publish_hidden_id(key); }
        cpu_event_on_change!(
            ev::HIDE,
            key.index(),
            out.vanish.map(u64::from),
            "hide entry={} partner={} hidden={:?} tag={:?} panels={:#04b}",
            key.entry,
            key.partner,
            out.vanish,
            crate::model::cpu::hide::tag(out.vanish),
            hide_cpu::panels(Some(session))
        );
        let _ = apply(owner, out);
    }
    #[cfg(feature = "diag")]
    counts::report_if_due();
}

/// Diag build: the CPU body's two cursor flags (its player tag), one line when either changes, beside the `hide entry=` and
/// `status entry=` lines. While a practice game moves the CPU every tick (the Eggs-ercise CPU target's flight) the tag is
/// gone; this line says whether the game turned the flags off or the flags stayed on (rc.14 cpu-tag-target).
#[cfg(feature = "diag")]
unsafe fn cursor_probe(key: FighterKey, accessor: usize) {
    let [cursor, name] = [C::WorkFlagCursor, C::WorkFlagNameCursor].map(|id| {
        let flag = konst(id);
        flag != UNRESOLVED && natives::is_flag(accessor, flag)
    });
    cpu_event_on_change!(
        ev::TAG,
        key.index(),
        Some(u64::from(cursor) | u64::from(name) << 1),
        "cursor entry={} partner={} flag={cursor} name_flag={name}",
        key.entry,
        key.partner
    );
}

// ---- the per-feature facts and appliers of the frame wrapper (R2-1) -----------------------------------------
//
// The frame wrapper belongs to the CPU core and reads only the core's natives itself. Everything another
// feature needs (the ledge, mash, tech and defence natives) is in a function that checks its feature's own
// install flag first, so a feature whose rows were rejected is never reached from the wrapper
// (`model::capabilities`: these functions are the declared boundaries of `tests/capabilities.rs`).

/// SPEC-cpu-03's hook was installed (the wrapper reads the ledge facts only then).
static LEDGE_ON: AtomicBool = AtomicBool::new(false);
/// SPEC-cpu-02's hooks and natives were installed (the wrapper applies the clatter only then).
static DEFENCE_ON: AtomicBool = AtomicBool::new(false);

pub(super) fn ledge_on() -> bool {
    LEDGE_ON.load(Ordering::Acquire)
}

pub fn set_ledge_on(on: bool) {
    LEDGE_ON.store(on, Ordering::Release);
}

pub fn set_defence_on(on: bool) {
    DEFENCE_ON.store(on, Ordering::Release);
}

/// The ledge facts: a hanging fighter's catch-cliff flag and whether the cliff attack transition is open.
unsafe fn ledge_facts(accessor: usize, situation: i32) -> (bool, bool) {
    if !LEDGE_ON.load(Ordering::Acquire) || situation != konst(C::SituationCliff) {
        return (false, false);
    }
    let flag = konst(C::WorkFlagCatchCliff);
    let term = konst(C::TermContCliffAttack);
    (
        flag != UNRESOLVED && natives::is_flag(accessor, flag),
        term != UNRESOLVED && natives::is_enable_transition_term(accessor, term),
    )
}

/// The mash's facts: whether the fighter is falling and has reserved a dive.
unsafe fn mash_facts(accessor: usize) -> (bool, bool) {
    if !MASH_ON.load(Ordering::Acquire) {
        return (false, false);
    }
    let gravity = konst(C::KineticGravity);
    let dive = konst(C::WorkFlagReserveDive);
    (
        gravity != UNRESOLVED && natives::sum_speed_y(accessor, gravity) < 0.0,
        dive != UNRESOLVED && natives::is_flag(accessor, dive),
    )
}

/// The player's y and z for the mash's distance triggers.
unsafe fn mash_player_position(accessor: usize) {
    if !MASH_ON.load(Ordering::Acquire) {
        return;
    }
    PLAYER_Y.store(natives::pos_y(accessor).to_bits(), Ordering::Relaxed);
    PLAYER_Z.store(natives::pos_z(accessor).to_bits(), Ordering::Relaxed);
    PLAYER_VALID.store(true, Ordering::Relaxed);
}

/// The facts only the tech specs read. The cursor offset is the primary body's; the lay-down lock-out
/// parameters are read only in that status.
unsafe fn tech_facts(accessor: usize, status: i32, primary: bool) -> TechFacts {
    if !TECH_ON.load(Ordering::Acquire) {
        return TechFacts::default();
    }
    let mut tech = TechFacts { end_frame: natives::motion_end_frame(accessor) as i32, ..TechFacts::default() };
    let cursor = konst(C::WorkFloatCursorOffsetY);
    if primary && cursor != UNRESOLVED {
        tech.cursor_offset = natives::get_float(accessor, cursor);
    }
    if status == konst(C::StatusLayDown) {
        let common = hash40("common");
        tech.damage = natives::damage(accessor, 0);
        tech.laydown_base = natives::get_param_float(accessor, common, hash40("laydown_no_action_frame"));
        tech.laydown_max = natives::get_param_float(accessor, common, hash40("laydown_no_action_frame_max"));
        tech.laydown_damage_max = natives::get_param_float(accessor, common, hash40("laydown_damage_max"));
    }
    tech
}

/// The original practice and native fighter entry that produced this decision.
#[derive(Clone, Copy)]
pub(crate) struct FrameOwner {
    pub(crate) session: crate::runtime::scene::Session,
    frame: FrameReceipt,
    accessor: usize,
}

impl FrameOwner {
    /// Capture before stock can destroy or replace the body. Keep ordinary role policy at decision time.
    #[inline(never)]
    pub(super) fn capture(accessor: usize) -> Option<Self> {
        let session = crate::runtime::scene::PRACTICE.current()?;
        let guard = CPU.try_lock()?;
        let cpu = guard.as_ref()?;
        let key = cpu.roles.find(Some(cpu.scene), accessor)?;
        let frame = cpu.roles.receipt(i32::from(key.entry))?;
        drop(guard);
        (crate::runtime::scene::receipt() == Some(session)).then_some(Self { session, frame, accessor })
    }

    /// Called only for a hidden fighter. No game getter runs under the CPU mutex.
    unsafe fn publish_hidden_id(self, key: FighterKey) {
        let Some(accessor) = self.accessor() else { return };
        let id = natives::battle_object_id(accessor);
        if crate::runtime::scene::receipt() != Some(self.session) { return; }
        let Some(mut guard) = CPU.try_lock() else { return };
        let Some(cpu) = guard.as_mut() else { return };
        if crate::runtime::scene::PRACTICE.owns(self.session) && cpu.roles.owns_accessor(self.frame, accessor)
            && cpu.roles.accessor_of(Some(cpu.scene), key) == Some(accessor) && hide_cpu::needs_id(cpu, key) {
            cpu.fighters[key.index()].object_id = Some(id);
            hide_cpu::publish(Some(self.session), cpu);
        }
    }

    #[inline(never)]
    pub(super) fn body_slot(self) -> Option<usize> {
        let guard = CPU.try_lock()?;
        let cpu = guard.as_ref()?;
        cpu.roles.owns_accessor(self.frame, self.accessor).then_some(())?;
        Some(cpu.roles.find(Some(cpu.scene), self.accessor)?.index())
    }

    fn role(self) -> Option<FighterKey> {
        let key = role_of(self.accessor()?)?;
        self.accessor().map(|_| key)
    }

    fn decide<T>(self, decision: impl FnOnce(&mut Cpu) -> T) -> Option<T> {
        let mut guard = CPU.try_lock()?;
        let cpu = guard.as_mut()?;
        (crate::runtime::scene::PRACTICE.owns(self.session) && cpu.roles.owns_accessor(self.frame, self.accessor))
            .then(|| { adopt_playback(cpu); decision(cpu) })
    }

    #[inline(never)]
    pub(crate) fn accessor(self) -> Option<usize> {
        if crate::runtime::scene::receipt() != Some(self.session) { return None; }
        let current = CPU.try_lock().is_some_and(|guard| guard.as_ref().is_some_and(|cpu|
            cpu.roles.owns_accessor(self.frame, self.accessor)));
        (current && crate::runtime::scene::PRACTICE.owns(self.session)).then_some(self.accessor)
    }
}

/// Do what the frame asked, with no lock held: the core's own requests, then each feature's, each behind its
/// own install flag.
unsafe fn apply(owner: FrameOwner, out: FrameOut) -> Option<()> {
    hide_cpu::apply(owner, out.vanish, [konst(C::WorkFlagCursor), konst(C::WorkFlagNameCursor)])?;
    if let Some(value) = out.stale_flag {
        let flag = konst(C::WorkFlagDisableEscapePenalty);
        if flag != UNRESOLVED {
            natives::set_flag(owner.accessor()?, value, flag);
        }
        cpu_event!("stale_flag value={value} resolved={}", flag != UNRESOLVED);
    }
    apply_defence(owner, &out)?;
    if let Some(status) = out.request_status {
        cpu_event!("request_status status={status} from={}", natives::status_kind(owner.accessor()?));
        natives::change_status_request(owner.accessor()?, status);
    }
    apply_mash(owner, &out)?;
    apply_tech(owner, &out)?;
    // A playback request goes straight to the recorder (package 4's `request_playback`): the one path.
    if let Some(start) = out.playback {
        recorder::request_playback(owner, start);
        cpu_event!("playback_request slot={} ledge={}", start.slot, start.ledge);
    }
    Some(())
}

/// SPEC-cpu-02: the clatter.
unsafe fn apply_defence(owner: FrameOwner, out: &FrameOut) -> Option<()> {
    if !DEFENCE_ON.load(Ordering::Acquire) {
        return Some(());
    }
    if let Some(delta) = out.clatter {
        cpu_event!("clatter delta={delta:.3} status={}", natives::status_kind(owner.accessor()?));
        natives::add_clatter_time(owner.accessor()?, delta);
        let attributes = CLATTER_EFFECT_ATTRIBUTES.load(Ordering::Acquire);
        if attributes != 0 {
            natives::req_on_joint(owner.accessor()?, hash40("sys_clatter"), hash40("hip"), 1.0, attributes);
        }
    }
    Some(())
}

/// SPEC-cpu-01: the fast fall.
unsafe fn apply_mash(owner: FrameOwner, out: &FrameOut) -> Option<()> {
    if !MASH_ON.load(Ordering::Acquire) {
        return Some(());
    }
    if out.fast_fall {
        cpu_event!("fast_fall from={}", natives::status_kind(owner.accessor()?));
        let dive = konst(C::WorkFlagReserveDive);
        if dive != UNRESOLVED {
            natives::set_flag(owner.accessor()?, true, dive);
        }
        let attribute = konst(C::EffectConcludeStatus);
        if attribute != UNRESOLVED {
            let pos = [natives::pos_x(owner.accessor()?), natives::pos_y(owner.accessor()?), 0.0];
            natives::effect_req(owner.accessor()?, FLASH_EFFECT.load(Ordering::Acquire), &pos, &[0.0; 3], 2.0, (0, 0, true, attribute));
        }
    }
    Some(())
}

/// SPEC-cpu-04: the forced status, the cursor and the hidden model and effects of a tech animation.
unsafe fn apply_tech(owner: FrameOwner, out: &FrameOut) -> Option<()> {
    if !TECH_ON.load(Ordering::Acquire) {
        return Some(());
    }
    if let Some(status) = out.force_status {
        cpu_event!("force_status status={status} from={}", natives::status_kind(owner.accessor()?));
        natives::change_status_force(owner.accessor()?, status, true);
    }
    let cursor = konst(C::WorkFloatCursorOffsetY);
    if let (Some(value), true) = (out.hide.cursor, cursor != UNRESOLVED) {
        cpu_event!("hide cursor={value:.1}");
        natives::set_float(owner.accessor()?, value, cursor);
    }
    if let Some(visible) = out.hide.model_visible {
        cpu_event!("hide model_visible={visible}");
        natives::set_whole(owner.accessor()?, visible);
    }
    if out.hide.hide_effects {
        cpu_event!("hide effects status={}", natives::status_kind(owner.accessor()?));
        for effect in &TECH_EFFECTS {
            natives::set_visible_kind(owner.accessor()?, effect.load(Ordering::Acquire), false);
        }
    }
    Some(())
}
/// Replace the on-frame vtable slot with the wrapper. Only after the slot and the original passed
/// their guards (`boot`).
pub fn install_frame() {
    let base = game::text_base();
    ORIGINAL_FRAME.store(base + sites_pkg2::CPU_ON_FRAME_OFFSET, Ordering::Release);
    let slot = (base + sites_pkg2::CPU_ON_FRAME_SLOT_OFFSET) as *mut usize;
    // SAFETY: the slot is a writable `.data` pointer that held the original's address.
    unsafe { slot.write_volatile(on_frame as *const () as usize) };
}

// ---- SPEC-cpu-02 hooks ----------------------------------------------------------------------------------

/// `FighterControlModuleImpl::check_hit_stop_delay_command(accessor, out)`: the SDI answer for a CPU
/// body (decision N9: unset means no SDI, the original is not called).
#[skyline::hook(offset = sites_pkg2::SDI_HOOK_OFFSET)]
pub unsafe fn cpu_sdi_hook(accessor: usize, out: *mut [f32; 2]) -> u64 {
    let _scope = HookScope::enter_hook(HookId::CpuSdi);
    bump(counts_index::SDI);
    if let Some((owner, key)) = FrameOwner::capture(accessor).and_then(|owner| Some((owner, owner.role()?))) {
        let cpu_x = natives::pos_x(accessor);
        match owner.decide(|cpu| cpu.sdi_query(key, player_x(), cpu_x)) {
            Some(SdiAnswer::Input(x, y)) if owner.accessor().is_some() => {
                *out = [x, y];
                cpu_event_rearm!(ev::SDI_NONE, key.index());
                cpu_event!("sdi_input entry={} x={x:.3} y={y:.3}", key.entry);
                return 1;
            }
            Some(SdiAnswer::NoInput) if owner.accessor().is_some() => {
                cpu_event_on_change!(ev::SDI_NONE, key.index(), Some(0), "sdi_none entry={}", key.entry);
                return 0;
            }
            _ => {}
        }
    }
    call_original!(accessor, out)
}

fn air_dodge_stick(owner: FrameOwner) -> Option<(f32, f32)> {
    let key = owner.role()?;
    // SAFETY: `accessor` is a CPU body the frame wrapper registered; the native is a guarded site.
    let cpu_x = unsafe { natives::pos_x(owner.accessor()?) };
    let answer = owner.decide(|cpu| cpu.air_dodge_stick(key, player_x(), cpu_x)).flatten();
    match answer {
        Some((x, y)) => cpu_event_on_change!(
            ev::AIRDODGE,
            key.index(),
            Some((u64::from(x.to_bits()) << 32) | u64::from(y.to_bits())),
            "airdodge_stick entry={} x={x:.3} y={y:.3} player_x={:.1} cpu_x={cpu_x:.1}",
            key.entry,
            player_x()
        ),
        None => cpu_event_rearm!(ev::AIRDODGE, key.index()),
    }
    answer.filter(|_| owner.accessor().is_some())
}

/// `ControlModule::get_stick_x(accessor)`: the air-dodge direction out of hitstun.
#[skyline::hook(offset = sites_pkg2::STICK_X_HOOK_OFFSET)]
pub unsafe fn cpu_stick_x_hook(accessor: usize) -> f32 {
    let _scope = HookScope::enter_hook(HookId::CpuStickX);
    bump(counts_index::STICK_X);
    let incoming = FrameOwner::capture(accessor);
    let original = call_original!(accessor);
    let Some(owner) = incoming else { return original };
    air_dodge_stick(owner).map_or(original, |(x, _)| x)
}

/// `ControlModule::get_stick_y(accessor)`: the same pick as x for the episode. Crouch (SPEC-cpu-06)
/// answers after this one when it is built.
#[skyline::hook(offset = sites_pkg2::STICK_Y_HOOK_OFFSET)]
pub unsafe fn cpu_stick_y_hook(accessor: usize) -> f32 {
    let _scope = HookScope::enter_hook(HookId::CpuStickY);
    bump(counts_index::STICK_Y);
    let incoming = FrameOwner::capture(accessor);
    let original = call_original!(accessor);
    let Some(owner) = incoming else { return original };
    if let Some((_, y)) = air_dodge_stick(owner) {
        return y;
    }
    // Crouch answers when the air-dodge direction does not (SPEC-cpu-06 section 4).
    let Some(key) = owner.role() else { return original };
    let crouch = owner.decide(|cpu| cpu.crouch_stick(key)).flatten();
    match crouch {
        Some(y) => cpu_event_on_change!(ev::CROUCH, key.index(), Some(u64::from(y.to_bits())), "crouch entry={} y={y:.3}", key.entry),
        None => cpu_event_rearm!(ev::CROUCH, key.index()),
    }
    crouch.filter(|_| owner.accessor().is_some()).unwrap_or(original)
}

/// `ControlModule::start_clatter(accessor, initial, auto, manual, a, b, c, d)`: remember the manual
/// recovery rate as the clatter step; the original always runs.
#[skyline::hook(offset = sites_pkg2::CLATTER_START_HOOK_OFFSET)]
pub unsafe fn cpu_clatter_start_hook(
    accessor: usize,
    initial: f32,
    auto_rate: f32,
    manual_rate: f32,
    a: i8,
    b: i32,
    c: bool,
    d: bool,
) -> u64 {
    let _scope = HookScope::enter_hook(HookId::CpuClatterStart);
    bump(counts_index::CLATTER_START);
    let p1 = crate::runtime::features::mashout::seed_token(accessor);
    crate::model::mashout::admission::start_dispatch(
        p1.is_some(),
        || call_original!(accessor, initial, auto_rate, manual_rate, a, b, c, d),
        || {
            if DEFENCE_ON.load(Ordering::Acquire) {
                if let Some(key) = role_of(accessor) {
                    with(|cpu| cpu.clatter_start(key, manual_rate));
                    cpu_event!("clatter_start entry={} manual_rate={manual_rate:.3} initial={initial:.1}", key.entry);
                }
            }
        },
        || {
            if let Some(token) = p1 { crate::runtime::features::mashout::seed_after(accessor, token, a, b, c, d); }
        },
    )
}

// ---- SPEC-cpu-03 hook -----------------------------------------------------------------------------------

/// `WorkModule::is_enable_transition_term(accessor, term)`: the native automatic ledge climb is denied
/// while a CPU body waits, delays or waits for its playback; Player 1's taunts are denied while Taunts is Off in
/// practice (rc.13, `model::taunts`). Every other query is the original's.
#[skyline::hook(offset = sites_pkg2::TRANSITION_TERM_HOOK_OFFSET)]
pub unsafe fn cpu_transition_term_hook(accessor: usize, term: i32) -> bool {
    let _scope = HookScope::enter_hook(HookId::CpuTransitionTerm);
    bump(counts_index::TRANSITION_TERM);
    let cliff_climb = term == konst(C::TermContCliffClimb);
    let owner = if cliff_climb { FrameOwner::capture(accessor) } else { None };
    let appeal = if cliff_climb { None } else { taunt_publisher(accessor, term) };
    let original = call_original!(accessor, term);
    if !original {
        return original;
    }
    if !cliff_climb {
        return !appeal.is_some_and(|(origin, slot)| taunt_denied(accessor, term, origin, slot));
    }
    let Some(owner) = owner.filter(|owner| owner.accessor().is_some()) else { return original };
    if let Some(options) = super::edge_juggle::trap_options(owner.session, accessor) {
        return trap_climb(owner, term, original, options).unwrap_or(original);
    }
    if owner.accessor().is_none() || super::edge_juggle::trap_inactive(accessor) {
        return original;
    }
    let Some(key) = owner.role() else { return original };
    let status = natives::status_kind(accessor);
    if owner.accessor().is_none() { return original; }
    let owed = crate::engine::rr_host::slot_owed();
    let decision = owner.decide(|cpu| {
        let answer = cpu.ledge_transition_term(key, status, term, original, owed);
        (answer, answer && cpu.fighters[key.index()].ledge.bound_released())
    });
    let Some((answer, released)) = decision.filter(|_| owner.accessor().is_some()) else { return original };
    climb_answer(key, status, answer, released)
}

unsafe fn trap_climb(owner: FrameOwner, term: i32, original: bool, options: crate::model::cpu::settings::Weights<10>) -> Option<bool> {
    let scene = try_role_scene().ok()?;
    let accessor = owner.accessor()?;
    let status = natives::status_kind(accessor);
    owner.accessor()?;
    let (key, answer, released) = owner.decide(|cpu| {
        let key = role_adapter::role(cpu, scene, accessor)?;
        Some((key, cpu.trap_transition_term(key, status, term, original, options), cpu.fighters[key.index()].ledge.bound_released()))
    })??;
    owner.accessor()?;
    Some(climb_answer(key, status, answer, released))
}

fn climb_answer(key: FighterKey, status: i32, answer: bool, released: bool) -> bool {
    if answer && released {
        cpu_event_on_change!(ev::CLIMB_DENIED, key.index(), Some(2), "climb_bound_release entry={} status={status}", key.entry);
    } else if answer {
        cpu_event_rearm!(ev::CLIMB_DENIED, key.index());
    } else {
        cpu_event_on_change!(ev::CLIMB_DENIED, key.index(), Some(1), "climb_denied entry={} status={status}", key.entry);
    }
    answer
}

/// Capture the publishing P1 slot before stock runs. Nana publishes separately
/// from the leader and need not have the leader's role-table entry.
fn taunt_publisher(accessor: usize, term: i32) -> Option<(crate::runtime::scene::Session, usize)> {
    let terms = [C::TermContAppealU, C::TermContAppealS, C::TermContAppealLw].map(konst);
    if accessor == 0 || !crate::model::taunts::denies(terms, u8::MAX, term) { return None; }
    let origin = crate::runtime::scene::receipt()?;
    let slot = TAUNTS.iter().position(|row| row.read().is_some_and(|body| body.origin == origin.serial() && body.accessor == accessor))?;
    Some((origin, slot))
}

/// A true stock answer may be denied by the latest mask of that same body and practice.
fn taunt_denied(accessor: usize, term: i32, origin: crate::runtime::scene::Session, slot: usize) -> bool {
    let terms = [C::TermContAppealU, C::TermContAppealS, C::TermContAppealLw].map(konst);
    TAUNTS[slot].read().is_some_and(|body| body.origin == origin.serial() && body.accessor == accessor
        && crate::model::taunts::denies(terms, body.mask, term))
        && crate::runtime::scene::receipt() == Some(origin)
}

/// Retirement clears the publication without using a fighter or a native WorkModule read.
fn clear_taunts(owner: crate::runtime::scene::Session) {
    for (_slot, row) in TAUNTS.iter().enumerate() {
        row.retire(owner.serial());
        cpu_event_on_change!(ev::TAUNT, _slot, Some(0), "taunts entry=0 slot={_slot} kind={} mask=0 practice=false", UNRESOLVED);
    }
}

/// rc.13 Taunts: publish this Player 1 body (slot 1 for Nana) and its denied appeals for the transition-term hook, once per
/// frame; `accessor` 0 forgets both bodies. `practice` is the frame wrapper's own scene test: anywhere else the mask is 0.
unsafe fn taunt_frame(fighter: usize, accessor: usize, origin: crate::runtime::scene::Session, practice: bool) {
    let kind = if fighter == 0 { UNRESOLVED } else { ((fighter + FIGHTER_KIND_FIELD) as *const i32).read() };
    let flag = konst(C::KirbyFlagCopy);
    let hat = practice && kind == konst(C::KindKirby) && flag != UNRESOLVED && natives::is_flag(accessor, flag);
    let on = !practice || with(|cpu| cpu.settings.taunts).unwrap_or(true);
    let mask = crate::model::taunts::denied_mask(on, practice, hat);
    let slots = if accessor == 0 { 0..2 } else { let s = usize::from(kind == konst(C::KindNana)); s..s + 1 };
    if crate::runtime::scene::receipt() != Some(origin) { return; }
    for slot in slots {
        TAUNTS[slot].publish(crate::model::taunts::Body { origin: origin.serial(), accessor, mask },
            || crate::runtime::scene::PRACTICE.owns(origin));
        cpu_event_on_change!(ev::TAUNT, slot, Some(u64::from(mask)), "taunts entry=0 slot={slot} kind={kind} mask={mask} practice={practice}");
    }
}

// ---- SPEC-cpu-04 hooks ----------------------------------------------------------------------------------

/// Whether the SPEC-cpu-04 hooks and natives are installed (the frame wrapper reads their facts then).
pub fn set_tech_on(on: bool) {
    TECH_ON.store(on, Ordering::Release);
}

/// `MotionModule::change_motion(accessor, motion, ...)`: the tech and getup animations follow the held
/// roll directions (SPEC-cpu-04 section 5, "Motion").
#[skyline::hook(offset = sites_pkg2::MOTION_CHANGE_HOOK_OFFSET)]
pub unsafe fn cpu_motion_change_hook(accessor: usize, motion: u64, a: f32, b: f32, c: bool, d: f32, e: bool, f: bool) -> u64 {
    let _scope = HookScope::enter_hook(HookId::CpuMotionChange);
    bump(counts_index::MOTION_CHANGE);
    let replacement = FrameOwner::capture(accessor).and_then(|owner| {
        let key = owner.role()?;
        let replacement = owner.decide(|cpu| cpu.substitute_motion(key, motion))?;
        if replacement == motion { return None; }
        let accessor = owner.accessor()?;
        cpu_event!("motion_substitute from={motion:#x} to={replacement:#x} status={}", natives::status_kind(accessor));
        owner.accessor().map(|_| replacement)
    });
    call_original!(accessor, replacement.unwrap_or(motion), a, b, c, d, e, f)
}

/// `CameraModule::req_quake_pos(accessor, kind, pos)`: no shake for a CPU in the missed-tech status
/// while Hide Tech Animations is On (SPEC-cpu-04 section 4).
#[skyline::hook(offset = sites_pkg2::QUAKE_POS_HOOK_OFFSET)]
pub unsafe fn cpu_quake_pos_hook(accessor: usize, kind: i32, pos: *const [f32; 3]) -> u64 {
    let _scope = HookScope::enter_hook(HookId::CpuQuakePos);
    bump(counts_index::QUAKE_POS);
    let none = konst(C::QuakeKindNone);
    let replacement = FrameOwner::capture(accessor).filter(|_| none != UNRESOLVED).and_then(|owner| {
        owner.role()?;
        let status = natives::status_kind(owner.accessor()?);
        if !owner.decide(|cpu| cpu.quake_suppressed(status))? { return None; }
        cpu_event!("quake_suppressed status={status} kind={kind}");
        owner.accessor().map(|_| none)
    });
    call_original!(accessor, replacement.unwrap_or(kind), pos)
}

// ---- SPEC-cpu-05 hooks ----------------------------------------------------------------------------------

/// The game's `CommonParams` object, captured when the game fills it from its parameter file (0 until then).
static COMMON_PARAMS: AtomicUsize = AtomicUsize::new(0);
// Every loader fill invalidates the previous object before the game initializes the new one.
static SHIELD_ACCESS: super::native_loan::BorrowAccess = super::native_loan::BorrowAccess::new();
static COMMON_FILL: AtomicU64 = AtomicU64::new(0);
static BORROW_FILL: AtomicU64 = AtomicU64::new(0);
static SHIELD_ORIGINAL: super::native_loan::Word = super::native_loan::Word::new();

/// Inline hook on the `mov x19, x0` of the function that fills `CommonParams`: x0 is the object.
#[skyline::hook(offset = sites_pkg2::COMMON_PARAMS_FILL_OFFSET, inline)]
pub unsafe fn cpu_common_params_hook(ctx: &mut skyline::hooks::InlineCtx) {
    let _scope = HookScope::enter();
    let params = ctx.registers[0].x() as usize;
    COMMON_PARAMS.store(params, Ordering::Release);
    COMMON_FILL.fetch_add(1, Ordering::AcqRel);
    cpu_event!("common_params object={params:#x}");
}

// ---- SPEC-cpu-04 fixed camera ---------------------------------------------------------------------------

/// The camera class of the stage the game is on now.
unsafe fn stage_class_now() -> StageClass {
    let id = natives::stage_id();
    tech::stage_class(id, natives::stage_form(id))
}

/// Write the fixed centre into the camera manager (`manager + 0xbd0`, three floats of the game's vector).
unsafe fn write_camera_centre(owner: crate::runtime::scene::Session, manager: usize, centre: Option<[f32; 3]>) {
    if let (Some(centre), true) = (centre, manager != 0) {
        super::btt_camera::write_centre(owner, manager, centre);
    }
}

/// Inline hook right after the prologue of the camera manager's change-active-camera function (x0 the manager,
/// w1 the requested mode): for the fixed mode in Training, the stage's centre (or the remembered default) goes
/// into the manager before the game acts.
#[skyline::hook(offset = sites_pkg2::CAMERA_MODE_HOOK_OFFSET, inline)]
pub unsafe fn cpu_camera_mode_hook(ctx: &mut skyline::hooks::InlineCtx) {
    let _scope = HookScope::enter();
    let Some(owner) = crate::runtime::scene::receipt() else { return; };
    let mode = ctx.registers[1].w() as i32;
    if mode != tech::CAMERA_MODE_FIXED || crate::runtime::scene::current().is_none() {
        return;
    }
    let manager = ctx.registers[0].x() as usize;
    let class = stage_class_now();
    // Break the Targets holds the Fixed camera: the game's own centre goes in, not Hide Tech's (an atomic, read before the lock).
    let held = super::btt_camera::holding();
    let centre = with(|cpu| crate::runtime::scene::PRACTICE.owns(owner).then(|| cpu.camera_mode(class, mode, held)).flatten()).flatten();
    cpu_event!("camera_mode mode={mode} class={class:?} stage={} write={centre:?}", natives::stage_id());
    write_camera_centre(owner, manager, centre);
}

/// The Training fixed-camera setup (`values` first field: the centre the game uses). The centre is remembered as
/// the stage default; after the game copied it into the manager, the stage's value replaces it (Hide Tech
/// Animations On) so the caller's own struct is never written.
#[skyline::hook(offset = sites_pkg2::FIXED_CAMERA_SETUP_HOOK_OFFSET)]
pub unsafe fn cpu_camera_setup_hook(unused: usize, values: *const [f32; 3]) {
    let _scope = HookScope::enter();
    let origin = crate::runtime::scene::receipt();
    let camera = origin.map(|_| super::btt_camera::manager());
    call_original!(unused, values);
    let Some(owner) = origin else { return; };
    if crate::runtime::scene::receipt() != Some(owner) || camera != Some(super::btt_camera::manager()) { return; }
    if values.is_null() || crate::runtime::scene::current().is_none() {
        return;
    }
    let game = values.read();
    let class = stage_class_now();
    let held = super::btt_camera::holding();
    let centre = with(|cpu| crate::runtime::scene::PRACTICE.owns(owner).then(|| cpu.camera_setup(class, game, held)).flatten()).flatten();
    cpu_event!("camera_setup game={game:?} class={class:?} stage={} write={centre:?}", natives::stage_id());
    if let Some(manager) = camera { write_camera_centre(owner, manager, centre); }
}

/// Return only the value this session borrowed, while the native owner is current.
unsafe fn release_shield_multiplier() {
    let params = COMMON_PARAMS.load(Ordering::Acquire);
    let field = (params + sites_pkg2::SHIELD_DAMAGE_MUL_FIELD) as *mut u32;
    let current_fill = COMMON_FILL.load(Ordering::Acquire);
    let same_owner = params != 0 && current_fill == BORROW_FILL.load(Ordering::Acquire);
    SHIELD_ORIGINAL.restore(if same_owner { field as usize } else { 0 },
        || field.read_volatile(), |original| field.write_volatile(original));
}

unsafe fn damage_multiplier_frame(origin: crate::runtime::scene::Session, training: bool) {
    let Some(_borrow) = SHIELD_ACCESS.enter(|| release_shield_multiplier()) else { return };
    let infinite = with(|cpu| cpu.settings.shield_state == crate::model::cpu::settings::ShieldMode::Infinite);
    if !training || infinite == Some(false) {
        release_shield_multiplier();
        return;
    }
    if infinite != Some(true) || crate::runtime::scene::receipt() != Some(origin) { return; }
    let fill = COMMON_FILL.load(Ordering::Acquire);
    let params = COMMON_PARAMS.load(Ordering::Acquire);
    if params == 0 { return; }
    let field = (params + sites_pkg2::SHIELD_DAMAGE_MUL_FIELD) as *mut f32;
    let current = field.read_volatile();
    if current == 0.0 || COMMON_FILL.load(Ordering::Acquire) != fill
        || COMMON_PARAMS.load(Ordering::Acquire) != params || crate::runtime::scene::receipt() != Some(origin) { return; }
    if BORROW_FILL.swap(fill, Ordering::AcqRel) != fill {
        SHIELD_ORIGINAL.restore(0, || 0, |_| {});
    }
    SHIELD_ORIGINAL.remember(field as usize, current.to_bits(), 0);
    field.write_volatile(0.0);
}

fn is_guard_button(button: i32) -> bool {
    button != UNRESOLVED && (button == konst(C::ButtonGuard) || button == konst(C::ButtonGuardHold))
}

fn is_jump_button(button: i32) -> bool {
    button != UNRESOLVED && (button == konst(C::ButtonJump) || button == konst(C::ButtonFlickJump))
}

/// The shield's answer for the guard buttons, else the full hop's for the jump buttons.
fn guard_button_answer(owner: FrameOwner, button: i32, on_query: bool) -> Option<bool> {
    let guard = is_guard_button(button);
    if !guard && !is_jump_button(button) {
        return None;
    }
    let key = owner.role()?;
    if guard {
        let answer = match owner.decide(|cpu| cpu.guard_button(key, on_query))? {
            ButtonAnswer::Held(value) => Some(value),
            ButtonAnswer::Original => None,
        };
        match answer {
            Some(value) => cpu_event_on_change!(
                if on_query { ev::GUARD_ON } else { ev::GUARD_OFF },
                key.index(),
                Some(u64::from(value)),
                "guard_button entry={} on_query={on_query} held={value}",
                key.entry
            ),
            None => cpu_event_rearm!(if on_query { ev::GUARD_ON } else { ev::GUARD_OFF }, key.index()),
        }
        answer.filter(|_| owner.accessor().is_some())
    } else {
        let answer = owner.decide(|cpu| cpu.full_hop_button(key, on_query)).flatten();
        match answer {
            Some(value) => cpu_event_on_change!(ev::FULL_HOP, key.index(), Some(u64::from(value)), "full_hop_button entry={} on_query={on_query} held={value}", key.entry),
            None => cpu_event_rearm!(ev::FULL_HOP, key.index()),
        }
        answer.filter(|_| owner.accessor().is_some())
    }
}

/// `ControlModule::check_button_on(accessor, button)`: the guard buttons read as held while a CPU
/// body should hold its shield.
#[skyline::hook(offset = sites_pkg2::CHECK_BUTTON_ON_HOOK_OFFSET)]
pub unsafe fn cpu_check_button_on_hook(accessor: usize, button: i32) -> bool {
    let _scope = HookScope::enter_hook(HookId::CpuCheckButtonOn);
    let incoming = FrameOwner::capture(accessor);
    let original = call_original!(accessor, button);
    let Some(owner) = incoming else { return original };
    guard_button_answer(owner, button, true).unwrap_or(original)
}

/// `ControlModule::check_button_off(accessor, button)`: the guard buttons do not read as released.
#[skyline::hook(offset = sites_pkg2::CHECK_BUTTON_OFF_HOOK_OFFSET)]
pub unsafe fn cpu_check_button_off_hook(accessor: usize, button: i32) -> bool {
    let _scope = HookScope::enter_hook(HookId::CpuCheckButtonOff);
    let incoming = FrameOwner::capture(accessor);
    let original = call_original!(accessor, button);
    let Some(owner) = incoming else { return original };
    guard_button_answer(owner, button, false).unwrap_or(original)
}

fn shield_tilt(owner: FrameOwner) -> Option<(f32, f32)> {
    let key = owner.role()?;
    // SAFETY: `accessor` is a CPU body the frame wrapper registered; the native is a guarded site.
    let cpu_x = unsafe { natives::pos_x(owner.accessor()?) };
    let tilt = owner.decide(|cpu| cpu.shield_tilt_stick(key, player_x(), cpu_x)).flatten();
    match tilt {
        Some((x, y)) => cpu_event_on_change!(
            ev::TILT,
            key.index(),
            Some((u64::from(x.to_bits()) << 32) | u64::from(y.to_bits())),
            "shield_tilt entry={} x={x:.3} y={y:.3} player_x={:.1} cpu_x={cpu_x:.1}",
            key.entry,
            player_x()
        ),
        None => cpu_event_rearm!(ev::TILT, key.index()),
    }
    tilt.filter(|_| owner.accessor().is_some())
}

/// `ControlModule::get_stick_x_no_clamp(accessor)`: the shield tilt.
#[skyline::hook(offset = sites_pkg2::STICK_X_NO_CLAMP_HOOK_OFFSET)]
pub unsafe fn cpu_stick_x_no_clamp_hook(accessor: usize) -> f32 {
    let _scope = HookScope::enter_hook(HookId::CpuStickXNoClamp);
    let incoming = FrameOwner::capture(accessor);
    let original = call_original!(accessor);
    let Some(owner) = incoming else { return original };
    shield_tilt(owner).map_or(original, |(x, _)| x)
}

/// `ControlModule::get_stick_y_no_clamp(accessor)`: the shield tilt.
#[skyline::hook(offset = sites_pkg2::STICK_Y_NO_CLAMP_HOOK_OFFSET)]
pub unsafe fn cpu_stick_y_no_clamp_hook(accessor: usize) -> f32 {
    let _scope = HookScope::enter_hook(HookId::CpuStickYNoClamp);
    let incoming = FrameOwner::capture(accessor);
    let original = call_original!(accessor);
    let Some(owner) = incoming else { return original };
    shield_tilt(owner).map_or(original, |(_, y)| y)
}

/// `WorkModule::get_param_float(accessor, kind, name)`: shield decay and regeneration for a CPU body
/// while the decay override is active; every other parameter is the original's (the first compare
/// is on the parameter type hash, so the common case costs two integer compares).
#[skyline::hook(offset = sites_pkg2::SHIELD_PARAM_HOOK_OFFSET)]
pub unsafe fn cpu_shield_param_hook(accessor: usize, kind: u64, name: u64) -> f32 {
    let _scope = HookScope::enter_hook(HookId::CpuShieldParam);
    let incoming = FrameOwner::capture(accessor);
    let original = call_original!(accessor, kind, name);
    let Some(owner) = incoming else { return original };
    if kind != PARAM_HASHES[0].load(Ordering::Acquire) {
        return original;
    }
    let decay = name == PARAM_HASHES[1].load(Ordering::Acquire);
    if !decay && name != PARAM_HASHES[2].load(Ordering::Acquire) {
        return original;
    }
    let Some(key) = owner.role() else { return original };
    let value = owner.decide(|cpu| cpu.shield_param(key, decay)).flatten();
    match value {
        Some(v) => cpu_event_on_change!(
            ev::SHIELD_PARAM,
            key.index(),
            Some((u64::from(decay) << 32) | u64::from(v.to_bits())),
            "shield_param entry={} decay={decay} value={v:.4} original={original:.4}",
            key.entry
        ),
        None => cpu_event_rearm!(ev::SHIELD_PARAM, key.index()),
    }
    value.filter(|_| owner.accessor().is_some()).unwrap_or(original)
}

// ---- the `common` script module's hooks (called from `cpu_common`) -------------------------------------

/// The module accessor of a script object (`L2CFighterBase`): the pointer at +0x40, which the owned
/// 13.0.5 `common` module loads from its first argument before every `lua_bind` call (checked on
/// `correctDamageVectorCommon` and `sub_guard_cont`). A pointer that is no registered CPU body does
/// nothing, so a wrong offset can only make the hooks inert.
pub(crate) unsafe fn script_accessor(fighter: usize) -> usize {
    if fighter == 0 {
        return 0;
    }
    ((fighter + 0x40) as *const usize).read()
}

/// DI: before the game corrects a damage vector, write the DI stick floats for a CPU body.
pub(crate) unsafe fn di_before(accessor: usize) {
    let incoming = FrameOwner::capture(accessor);
    if super::tech_adapter::di_before(accessor) { return; }
    cpu_event_on_change!(ev::DI_CALL, 0, Some(accessor as u64), "di_before accessor={accessor:#x} role={}", role_of(accessor).is_some());
    let Some(owner) = incoming else { return };
    let Some(key) = owner.role() else { return };
    let (x, y) = (konst(C::WorkFloatVecorCorrectStickX), konst(C::WorkFloatVecorCorrectStickY));
    if x == UNRESOLVED || y == UNRESOLVED {
        return;
    }
    let cpu_x = natives::pos_x(accessor);
    if let Some(Some((vx, vy))) = owner.decide(|cpu| cpu.di_correction(key, player_x(), cpu_x)) {
        let Some(accessor) = owner.accessor() else { return };
        natives::set_float(accessor, vx, x);
        let Some(accessor) = owner.accessor() else { return };
        natives::set_float(accessor, vy, y);
        cpu_event!("di entry={} x={vx:.3} y={vy:.3} player_x={:.1} cpu_x={cpu_x:.1}", key.entry, player_x());
    }
}

/// Tech: the status a CPU body's script is about to change to, or the one to request instead. `passive`
/// asks the script's own "is passive enabled".
pub(super) unsafe fn tech_request(owner: FrameOwner, requested: i32, passive: impl FnOnce() -> bool) -> Option<i32> {
    let accessor = owner.accessor()?;
    cpu_event_on_change!(ev::TECH_CALL, 0, Some((accessor as u64) ^ ((requested as u32 as u64) << 48)), "tech_call accessor={accessor:#x} requested={requested} role={}", role_of(accessor).is_some());
    let key = owner.role()?;
    if !owner.decide(|cpu| is_tech_situation(&cpu.ids, requested))? {
        return None;
    }
    let term = |c: C| Some(term_on(owner.accessor()?, c));
    let request = TechRequest {
        requested,
        second_prev: natives::prev_status_kind(owner.accessor()?, 1),
        passive: term(C::TermPassive)?,
        passive_wall: term(C::TermPassiveWall)?,
        passive_ceil: term(C::TermPassiveCeil)?,
        script_passive_enabled: { owner.accessor()?; passive() },
    };
    match owner.decide(|cpu| cpu.tech_status_change(key, &request))? {
        TechChange::Status(status) => {
            cpu_event!(
                "tech requested={requested} answer={status} passive={} wall={} ceil={} script_passive={}",
                request.passive,
                request.passive_wall,
                request.passive_ceil,
                request.script_passive_enabled
            );
            owner.accessor().map(|_| status)
        }
        TechChange::Unchanged => {
            cpu_event_on_change!(
                ev::TECH,
                key.index(),
                Some(requested as u32 as u64),
                "tech_unchanged requested={requested} passive={} wall={} ceil={} script_passive={}",
                request.passive,
                request.passive_wall,
                request.passive_ceil,
                request.script_passive_enabled
            );
            None
        }
    }
}

/// Out of shield: after the script continuation, the dodge or roll status to change to, if any.
pub(super) unsafe fn oos_after(owner: FrameOwner) -> Option<i32> {
    let accessor = owner.accessor()?;
    cpu_event_on_change!(ev::OOS_CALL, 0, Some(accessor as u64), "oos_call accessor={accessor:#x} role={}", role_of(accessor).is_some());
    let key = owner.role()?;
    let prev = natives::prev_status_kind(owner.accessor()?, 0);
    let status_now = natives::status_kind(owner.accessor()?);
    let motion = natives::motion_kind(owner.accessor()?);
    let term = konst(C::TermContEscape);
    let cont_escape = term != UNRESOLVED && natives::is_enable_transition_term(owner.accessor()?, term);
    let parry = PARRY_MOTION.load(Ordering::Acquire);
    let escape = owner.decide(|cpu| {
        let facts = OosFacts {
            left_shieldstun: cpu.ids.is(C::StatusGuardDamage, prev),
            shielding: status::shielding(&cpu.ids, status_now),
            in_parry: motion == parry,
            cont_escape,
        };
        cpu.out_of_shield(key, &facts).escape_status
    })
    .flatten();
    if let Some(status) = escape {
        cpu_event!("oos_escape entry={} status={status} from={status_now} prev={prev}", key.entry);
    }
    escape.filter(|_| owner.accessor().is_some())
}

// ---- SPEC-cpu-01 and SPEC-cpu-06 hooks ------------------------------------------------------------------

/// Whether the mash hooks and natives are installed.
pub fn set_mash_on(on: bool) {
    MASH_ON.store(on, Ordering::Release);
}

pub(super) fn konst(c: C) -> i32 {
    CONSTS[c as usize].load(Ordering::Acquire)
}

unsafe fn term_on(accessor: usize, c: C) -> bool {
    let id = konst(c);
    id != UNRESOLVED && natives::is_enable_transition_term(accessor, id)
}

/// Everything a command query reads from the game, with no lock held.
unsafe fn command_facts(owner: FrameOwner, key: FighterKey) -> Option<CmdFacts> {
    let (px, py, pz) = (player_pos().0, player_pos().1, player_pos().2);
    let (cx, cy, cz) = (natives::pos_x(owner.accessor()?), natives::pos_y(owner.accessor()?), natives::pos_z(owner.accessor()?));
    let distance = if player_pos_valid() { ((cx - px).powi(2) + (cy - py).powi(2) + (cz - pz).powi(2)).sqrt() } else { f32::INFINITY };
    let invalid = konst(C::WorkIntInvalidCatchFrame);
    let gravity = konst(C::KineticGravity);
    let motion = natives::motion_kind(owner.accessor()?);
    let situation = natives::situation_kind(owner.accessor()?);
    let status = natives::status_kind(owner.accessor()?);
    let mut facts = CmdFacts {
        status,
        situation: crate::model::cpu::status::Situation::Other,
        motion_frame: natives::motion_frame(owner.accessor()?) as i32,
        motion_is_dash: motion == DASH_MOTION.load(Ordering::Acquire),
        in_parry: motion == PARRY_MOTION.load(Ordering::Acquire),
        invalid_catch_frame: if invalid != UNRESOLVED { natives::get_int(owner.accessor()?, invalid) } else { 0 },
        cont_dash: term_on(owner.accessor()?, C::TermContDash),
        cont_catch_dash: term_on(owner.accessor()?, C::TermContCatchDash),
        cont_attack_air: term_on(owner.accessor()?, C::TermContAttackAir),
        cont_throw_hi: term_on(owner.accessor()?, C::TermContThrowHi),
        kind: UNRESOLVED,
        falling: gravity != UNRESOLVED && natives::sum_speed_y(owner.accessor()?, gravity) < 0.0,
        distance,
        prev_status: natives::prev_status_kind(owner.accessor()?, 0),
    };
    // The situation and the fighter kind are classified under the lock (they need the table).
    owner.decide(|cpu| {
        facts.situation = crate::model::cpu::status::Situation::of(&cpu.ids, situation);
        facts.kind = cpu.fighters[key.index()].kind;
    })?;
    Some(facts)
}

/// `ControlModule::get_command_flag_cat(accessor, category)`: the mash's bits (category 1) or the throw
/// bits (category 2) of a CPU body are ORed into the game's answer.
#[skyline::hook(offset = sites_pkg2::COMMAND_FLAG_HOOK_OFFSET)]
pub unsafe fn cpu_command_flag_hook(accessor: usize, category: i32) -> u32 {
    let _scope = HookScope::enter();
    bump(counts_index::COMMAND_FLAG);
    let incoming = FrameOwner::capture(accessor);
    let original = call_original!(accessor, category);
    let cat2 = category == konst(C::CatCommand2);
    if category == UNRESOLVED || (!cat2 && category != konst(C::CatCommand1)) {
        return original;
    }
    let Some(owner) = incoming else { return original };
    let Some(key) = owner.role() else { return original };
    if !owner.decide(|cpu| cpu.wants_commands(key, cat2)).unwrap_or(false) {
        return original;
    }
    let Some(facts) = command_facts(owner, key) else { return original };
    let Some(out) = owner.decide(|cpu| cpu.command_flags(key, cat2, &facts)) else { return original };
    if let Some(status) = out.request_status {
        let Some(accessor) = owner.accessor() else { return original };
        cpu_event!("command_request_status entry={} status={status} from={}", key.entry, natives::status_kind(accessor));
        let Some(accessor) = owner.accessor() else { return original };
        natives::change_status_request(accessor, status);
    }
    if out.stop_playback {
        cpu_event!("playback_stop entry={}", key.entry);
        reaction::observed(owner.session, key);
    }
    if crate::runtime::export::wanted() {
        let (queued, latched) = owner.decide(|cpu| cpu.mash_debug(key)).unwrap_or((false, false));
        let Some(accessor) = owner.accessor() else { return original };
        let status = natives::status_kind(accessor);
        let state = (u64::from(status as u32) << 20) ^ (u64::from(out.bits) << 2) ^ (u64::from(queued) << 1) ^ u64::from(latched);
        cpu_event_on_change!(
            if cat2 { ev::CMD2 } else { ev::CMD1 },
            key.index(),
            Some(state),
            "command_query entry={} cat={} status={status} bits={:#x} request={:?} queued={queued} latched={latched} situation={:?}",
            key.entry,
            if cat2 { 2 } else { 1 },
            out.bits,
            out.request_status,
            facts.situation
        );
    }
    if owner.accessor().is_some() { original | out.bits } else { original }
}

/// `ControlModule::get_attack_air_kind(accessor)`: the queued aerial's kind for a CPU body.
#[skyline::hook(offset = sites_pkg2::ATTACK_AIR_KIND_HOOK_OFFSET)]
pub unsafe fn cpu_attack_air_kind_hook(accessor: usize) -> i32 {
    let _scope = HookScope::enter();
    bump(counts_index::AIR_KIND);
    let incoming = FrameOwner::capture(accessor);
    let original = call_original!(accessor);
    let Some(owner) = incoming else { return original };
    let Some(key) = owner.role() else { return original };
    let kind = owner.decide(|cpu| cpu.attack_air_kind(key)).flatten();
    match kind {
        Some(k) => cpu_event_on_change!(ev::AIR_KIND, key.index(), Some(k as u32 as u64), "attack_air_kind entry={} kind={k} original={original}", key.entry),
        None => cpu_event_rearm!(ev::AIR_KIND, key.index()),
    }
    kind.filter(|_| owner.accessor().is_some()).unwrap_or(original)
}

/// `ControlModule::get_stick_dir(accessor)`: the attack angle of a CPU body.
#[skyline::hook(offset = sites_pkg2::STICK_DIR_HOOK_OFFSET)]
pub unsafe fn cpu_stick_dir_hook(accessor: usize) -> f32 {
    let _scope = HookScope::enter();
    bump(counts_index::STICK_DIR);
    let incoming = FrameOwner::capture(accessor);
    let original = call_original!(accessor);
    let Some(owner) = incoming else { return original };
    let Some(key) = owner.role() else { return original };
    let angle = owner.decide(|cpu| cpu.attack_angle(key)).flatten();
    match angle {
        Some(a) => cpu_event_on_change!(ev::STICK_DIR, key.index(), Some(u64::from(a.to_bits())), "stick_dir entry={} angle={a:.3} original={original:.3}", key.entry),
        None => cpu_event_rearm!(ev::STICK_DIR, key.index()),
    }
    angle.filter(|_| owner.accessor().is_some()).unwrap_or(original)
}

/// The primary CPU's live accessor for the frame strip (SPEC-input-06 §5.1): resolved through the live manager and
/// matched against the role the CPU core tracks, never a saved pointer.
pub(crate) unsafe fn strip_cpu(player: usize) -> Option<usize> {
    let scene = role_scene()?;
    let fresh = game::natives::module_accessor(i32::from(primary_entry(scene == Scene::Lobby)))?;
    with(|cpu| role_adapter::primary_cpu(cpu, scene, player, fresh)).flatten()
}

/// Whether a fighter can act now: any of the five transition terms or a cancel (SPEC-cpu-07 §3).
pub(crate) unsafe fn actionable(accessor: usize) -> bool {
    term_on(accessor, C::TermContEscapeAir)
        || term_on(accessor, C::TermContAttackAir)
        || term_on(accessor, C::TermContGuardOn)
        || term_on(accessor, C::TermContEscape)
        || term_on(accessor, C::TermDownStand)
        || natives::is_enable_cancel(accessor)
}

/// Frame advantage, on the player entry's frame: reads both fighters only while the row is On.
unsafe fn frame_advantage(player: usize) {
    if !MASH_ON.load(Ordering::Acquire) {
        return;
    }
    // The replay editor or a replay capture loading holds the screen: the measurement clears and waits (SPEC-cpu-07 §3).
    if recorder::replay_editor_occupied() {
        with(|cpu| cpu.advantage.reset());
        return;
    }
    if !with(|cpu| cpu.settings.frame_advantage && cpu.settings.mash_state.is_empty()).unwrap_or(false) {
        // Off, or a mashing CPU: the state clears and nothing is read.
        with(|cpu| cpu.advantage.reset());
        return;
    }
    let scene = role_scene();
    // Resolve through the live manager first. Never use a retained accessor to
    // discover whether that same accessor is alive; no CPU lock spans natives.
    let fresh_cpu = scene.and_then(|scene|
        game::natives::module_accessor(i32::from(primary_entry(scene == Scene::Lobby))));
    let Some((player, cpu_accessor)) = with(|cpu|
        role_adapter::measurement(cpu, scene, player, fresh_cpu)).flatten() else { return };
    let (p, c) = (actionable(player), actionable(cpu_accessor));
    // Where a hit begins (F14): the CPU body's hitstop and status.
    let (stop, status) = (natives::is_stop(cpu_accessor), natives::status_kind(cpu_accessor));
    if let Some(Some(value)) = with(|cpu| cpu.frame_advantage(p, c, stop, status)) {
        // The notification (SPEC-cpu-07 §2): package 4's notices show it, clearing every other one. Not while the
        // frame strip shows the same number (SPEC-input-06 §3.5): the notice would cover the strip.
        if !crate::runtime::features::input_display::sampling() {
            notices::post_frame_advantage(value);
        }
        cpu_event!("frame_advantage value={value}");
    }
}
