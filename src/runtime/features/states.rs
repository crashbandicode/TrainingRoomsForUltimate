//! Save states, the runtime half (package 3, SPEC-state-01): the glue between the game and
//! `model::state`.
//!
//! Contract (the same as the CPU behaviours'): every hook first reads what it needs from the game with no
//! lock held (a game call can re-enter one of these hooks), then takes the one `STATE` lock for the pure
//! decision, releases it, and applies the answer. Nothing here allocates in a hook (the counting allocator's
//! `HookScope` wraps every entry point); the slot file is read at boot and written by its own thread.
//!
//! * `on_fighter_frame` runs once per fighter per game frame, called from the shared per-frame wrapper
//!   (`cpu::on_frame`) after the game's own frame work.
//! * The hooks (`get_param_int`, `set_dead_rumble`, `req_quake`, `play_se`, `effect_req`,
//!   `effect_req_follow`, the star-KO query) make a load silent and instant (SPEC-state-01 §4.1); each
//!   reads two flags the frame step publishes (`LOADING`, `KILLING`) and the three settings bits.
//! * Chords: this step pulls the Save and Load chords from package 4's chord engine and calls `request_save` /
//!   `request_load` (a diag build also reads request files from the Eden profile, `diag_triggers`).
//!
//! NOT YET SWITCH-RUN: compiled for the Switch, not run on Eden or the console.

use std::path::Path;
use crate::engine::mii::lifetime::Configuration;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering};

use hos_lock::Mutex;
use skyline::hooks::InlineCtx;

use crate::model::cpu::hash::hash40;
use crate::model::cpu::rng::Rng;
use crate::model::input_delay::Clear;
use crate::model::{lra_reset, sites_pkg3 as s};
use crate::model::state::buff::{BuffFacts, BuffKind, BuffState, Luma};
use crate::model::state::buff_damage::{self, Preset};
use crate::model::state::{charge, persist};
use crate::model::btt::CourseStart;
use crate::model::state::file::{SaveFile, SLOTS};
use crate::model::state::hooks::{self, DeathParam};
use crate::model::cpu::ids::C as CpuId;
use crate::model::state::ids::{self, Table, C, UNRESOLVED};
use crate::model::state::machine::{Cut, Done, FrameIn, Machine, Out, Placing, Request, Role, StatusNow, damage_preset_cells};
use crate::model::state::pokemon::{self, Descriptor, Kinds, KirbyKinds, PtWait, Sound, SwitchEffect};
use crate::model::state::record::{Marker, SavedState};
use crate::model::state::refused::{Action, Refused};
use crate::model::state::settings::StateSettings;
use crate::model::storage::{self, FixedPath};
use crate::runtime::alloc::HookScope;
use crate::runtime::diag_log::diagnostic;
use crate::runtime::features::{chords, recorder, reset_hub, state_effects, state_restore};
use crate::runtime::game::{self, natives};
use crate::runtime::{state_natives as n, hub, scene};
use crate::engine::rr_host::BoundTarget;

mod costume_restore;
mod wing;
mod quick_reset;
mod preview;
pub(crate) mod setups;
pub(crate) use quick_reset::on_input as on_quick_reset_input;
pub(crate) use preview::request_home as request_preview_home;

/// Everything the per-frame step owns, behind one lock.
struct State {
    machine: Machine,
    captures: [crate::model::state::machine::PairCapture<(SavedState, Option<Configuration>)>; SLOTS],
    capture_targets: [BoundTarget; SLOTS],
    bound_target: BoundTarget,
    saved_miis: [[Option<crate::engine::mii::lifetime::Configuration>; 5]; 2],
    settings: StateSettings,
    rng: Rng,
    ids: Table,
    /// The two roles' fighter kinds as last seen (an item that needs a fighter's data is granted only
    /// when one of them is that fighter).
    last_kinds: [i32; 2],
    /// One buff bookkeeping per record (SPEC-state-03 OQ 5): player, CPU.
    buff: [BuffState; 2],
    /// The body (battle object ID) each record's buff step runs on.
    buff_actor: [Option<u32>; 2],
    /// One trainer-switch wait per record (SPEC-state-05 open question 2): player, CPU.
    pt_wait: [PtWait; 2],
}

static DEPARTED: AtomicBool = AtomicBool::new(false);

pub(super) fn end_practice(owner: scene::Session) {
    wing::end(owner);
    DEPARTED.store(true, Ordering::Release);
    SAVE_REQUEST.clear();
    LOAD_REQUEST.clear();
    quick_reset::clear();
    preview::clear();
    costume_restore::on_clear(None);
    setups::retire_session();
    for flag in [&SAVE_IN_FLIGHT, &LOADING, &KILLING, &TEMPORARY] { flag.store(false, Ordering::Release); }
    BUFF_REQUEST.clear();
    for cell in &BUFF_ACC { cell.store(0, Ordering::Release); }
    for cell in &FIGHTER_ACC { cell.store(0, Ordering::Release); }
    for cell in &UNWIND { cell.store(0, Ordering::Release); }
    for cell in &MAC_KO { cell.store(0, Ordering::Release); }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

/// A load is in progress / killing (the hooks read these without the lock).
static LOADING: AtomicBool = AtomicBool::new(false);
static KILLING: AtomicBool = AtomicBool::new(false);
static TEMPORARY: AtomicBool = AtomicBool::new(false);
/// The settings bits the hooks need (`StateSettings::enable`, `autoload`, `respawn_invincibility`).
static ENABLE: AtomicBool = AtomicBool::new(true);
static AUTOLOAD: AtomicBool = AtomicBool::new(false);
static RESPAWN_INVINCIBILITY: AtomicBool = AtomicBool::new(false);
/// The chord latches: set by the chord engine, consumed once by the first eligible fighter callback.
use crate::model::scene::session::{Request as SessionRequest, PRACTICE};
static SAVE_REQUEST: SessionRequest = SessionRequest::new();
static LOAD_REQUEST: SessionRequest = SessionRequest::new();
/// A recording's start save, applied as a temporary pair so a numbered slot is left alone. The recording worker posts it (it
/// allocates and drops the box); game threads take it (`NAMED_TAKE`) and move the pair out, never freeing (the lock-free runtime:
/// a plugin thread never takes a lock the fighter frame waits on).
static NAMED_LOAD: crate::model::box_handoff::BoxHandoff<(crate::engine::rr_host::Work, Option<u32>, [SavedState; 2])> = crate::model::box_handoff::BoxHandoff::new();
/// Game threads take or discard the posted `NAMED_LOAD` one at a time (the fighter frame, the session clear): the hand-off's
/// consumer contract. No plugin thread takes it.
static NAMED_TAKE: Mutex<()> = Mutex::new(());
/// The slot file needs writing (the writer thread takes it).
static DIRTY: AtomicBool = AtomicBool::new(false);

/// Set by boot once every site of the save states passed its guard and the hooks are installed; the
/// frame step does nothing before that (it calls the natives unguarded).
static ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn set_active(on: bool) {
    ACTIVE.store(on, Ordering::Release);
}

static CONSTS_READY: AtomicBool = AtomicBool::new(false);
static CONST_ATTEMPTS: AtomicU32 = AtomicU32::new(0);
/// The accessor of the fighter each record is buffing right now (0 when none), and whether it is Wii Fit:
/// the effect, sound, heal and wing hooks read these without the lock.
static BUFF_ACC: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];
static BUFF_WIIFIT: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];
/// Each role's Little Mac KO meter cell (`0` Natural or another fighter, else the percent + 1): what the meter hook shows.
static MAC_KO: [AtomicU8; 2] = [const { AtomicU8::new(0) }; 2];
/// The drill request, Stop and the game-owned hold in one atomic publication.
static BUFF_REQUEST: SessionRequest = SessionRequest::new();
const CANCEL_BUFFS: u8 = 4;
const BUFF_HELD: u8 = 8;
pub const PLAYER: u8 = 1;
pub const CPU: u8 = 2;
pub const BOTH: u8 = 3;
/// The interrupted Sephiroth's full object ID plus one (zero when none).
static UNWIND: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
/// `phx::Hash40` of the names the hooks compare (set once at `init`).
static HASHES: [AtomicU64; 15] = [const { AtomicU64::new(0) }; 15];
const H_FLYING_PLATE: usize = 10;
const H_CHANGE_LIGHT: usize = 11;
const H_SE_CHANGE_APPEAR: usize = 12;
const H_SE_BALL_OPEN: usize = 13;
const H_SE_BALL_SWING: usize = 14;

/// The game constants the Pokemon Trainer, Kirby and Sora rules need without the lock (hooks and the
/// per-frame dead test read these; set once by `ensure_consts`).
static CONSTS: [AtomicI32; ids::COUNT] = [const { AtomicI32::new(UNRESOLVED) }; ids::COUNT];

fn konst(c: C) -> i32 {
    CONSTS[c as usize].load(Ordering::Acquire)
}

fn is_pokemon_kind(kind: i32) -> bool {
    [C::KindPokemonSquirtle, C::KindPokemonIvysaur, C::KindPokemonCharizard].iter().any(|k| konst(*k) == kind && konst(*k) != UNRESOLVED)
}

/// The fighter objects of the two records (accessor and entry id), refreshed every frame: Kirby's hat
/// restore reads the opponent's.
static FIGHTER_ACC: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];
static FIGHTER_ENTRY: [AtomicI32; 2] = [const { AtomicI32::new(-1) }; 2];
const H_COMMON: usize = 0;
const H_DEAD_REBIRTH_WAIT: usize = 1;
const H_REBIRTH_MOVE: usize = 2;
const H_REBIRTH_WAIT: usize = 3;
const H_REBIRTH_INVINCIBLE: usize = 4;
const H_REBIRTH_INVINCIBLE_ADD: usize = 5;
const H_REBIRTH_MOVE_TRAINER: usize = 6;
const H_PARAM_MBALL: usize = 7;
const H_CHANGE_FLY: usize = 8;
const H_SE_SILENT: usize = 9;
/// `sys_score_aura`, kept apart (a hook compares it on every follow request).
static SCORE_AURA: AtomicU64 = AtomicU64::new(0);

const CONST_ATTEMPT_LIMIT: u32 = 900;

/// The fighter object's layout (as in `cpu.rs`): kind +0xc, entry id +0x10, module accessor +0x20.
const FIGHTER_KIND_FIELD: usize = 0xc;
const FIGHTER_ENTRY_FIELD: usize = lra_reset::FIGHTER_ENTRY_ID_FIELD;
const FIGHTER_ACCESSOR_FIELD: usize = 0x20;

/// How often each hook ran (the diag build writes the counts: review R5 wants the hook activity seen).
#[cfg(feature = "diag")]
mod counts {
    use std::sync::atomic::{AtomicU32, Ordering};

    pub const FRAME: usize = 0;
    pub use super::counts_index::*;
    static COUNTS: [AtomicU32; 13] = [const { AtomicU32::new(0) }; 13];
    const REPORT_EVERY: u32 = 600;

    pub fn bump(which: usize) {
        COUNTS[which].fetch_add(1, Ordering::Relaxed);
    }

    pub fn report_if_due() {
        if COUNTS[FRAME].load(Ordering::Relaxed) < REPORT_EVERY {
            return;
        }
        let take = |i: usize| COUNTS[i].swap(0, Ordering::Relaxed);
        crate::runtime::diag_log::diagnostic(format_args!(
            "[TrainingRooms] state_hook_counts frames={} param={} quake={} sound={} effect={} follow={} rumble={} star_ko={} se_silenced={} se_passed={} switch_fx={} decide={} copy_hook={} heap_allocations={}",
            take(FRAME),
            take(PARAM),
            take(QUAKE),
            take(SOUND),
            take(EFFECT),
            take(FOLLOW),
            take(RUMBLE),
            take(STAR_KO),
            take(SE_SILENCED),
            take(SE_PASSED),
            take(SWITCH_FX),
            take(DECIDE),
            take(COPY_HOOK),
            crate::runtime::alloc::hook_allocations()
        ));
    }
}

/// The diag build counts the hook; the shipped build's body is empty.
fn bump(_which: usize) {
    #[cfg(feature = "diag")]
    counts::bump(_which);
}

mod counts_index {
    pub const PARAM: usize = 1;
    pub const QUAKE: usize = 2;
    pub const SOUND: usize = 3;
    pub const EFFECT: usize = 4;
    pub const FOLLOW: usize = 5;
    pub const RUMBLE: usize = 6;
    pub const STAR_KO: usize = 7;
    /// Trainer, Kirby and Sora sounds silenced while loading / matching sounds that passed while loading.
    pub const SE_SILENCED: usize = 8;
    pub const SE_PASSED: usize = 9;
    /// Switch effects made size 0, decide hook rewrites, Kirby copy hook writes.
    pub const SWITCH_FX: usize = 10;
    pub const DECIDE: usize = 11;
    pub const COPY_HOOK: usize = 12;
}

/// A line for the diag build, or for a subscribed hardware bridge (`export::wanted`): otherwise the shipped NRO writes the
/// install line and nothing else.
macro_rules! state_diag {
    ($($arg:tt)*) => {
        if crate::runtime::export::wanted() {
            diagnostic(format_args!($($arg)*));
        }
    };
}

/// The last published settings generation the state machine adopted (only read and written under `STATE`).
static ADOPTED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Run `f` on the state; a newly published value (`published::Live`) is adopted first (stream/sync: the menu worker publishes
/// through `published`, never through this lock).
fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    with_owner(None, f)
}

fn with_origin<R>(origin: scene::Session, f: impl FnOnce(&mut State) -> R) -> Option<R> {
    if !origin_live(origin) { return None; }
    with_owner(Some(origin), f)
}

#[inline(never)]
pub(super) fn origin_live(origin: scene::Session) -> bool {
    scene::receipt() == Some(origin) && !crate::runtime::published::HOT_SWAP_IN_PROGRESS.load(Ordering::Acquire)
}

fn with_owner<R>(origin: Option<scene::Session>, f: impl FnOnce(&mut State) -> R) -> Option<R> {
    let mut guard = STATE.lock();
    if origin.is_some_and(|owner| !PRACTICE.owns(owner)) { return None; }
    let state = guard.as_mut()?;
    if DEPARTED.swap(false, Ordering::AcqRel) {
        for capture in &mut state.captures { capture.begin(); }
        state.machine.cancel_all();
        drop_buffs(state);
        state.pt_wait.iter_mut().for_each(PtWait::clear);
        state.last_kinds = [-1; 2];
    }
    if let Some(live) = crate::runtime::published::live_if_newer(&ADOPTED) {
        adopt(state, live.states, origin.or_else(|| PRACTICE.current()));
    }
    Some(f(state))
}

pub(super) fn standby_status() -> i32 {
    with(|state| state.ids.get(C::StatusStandby)).unwrap_or(UNRESOLVED)
}

pub(super) fn finish_start() {
    with(|state| state.machine.finish_start());
}

pub(super) fn set_start_states(on: bool) {
    with(|state| state.machine.set_start_states(on));
}

/// Create the state at boot (before any hook is installed): the slot table, the settings and the
/// generator seed.
pub fn init(settings: StateSettings, file: SaveFile, bound_target: BoundTarget, seed: u64) {
    // The writer thread keeps its own copy (boot, before any hook): Saves reach it through `hand_to_writer`.
    *WRITER_FILE.lock() = Some(file.clone());
    let saved_miis = setups::saved_identities(&file);
    let file = file.into_game_records();
    *STATE.lock() = Some(State {
        machine: Machine::new(file),
        captures: [const { crate::model::state::machine::PairCapture::new() }; SLOTS],
        capture_targets: [BoundTarget::UNBOUND; SLOTS],
        bound_target,
        saved_miis,
        settings,
        rng: Rng::new(seed),
        ids: Table::unresolved(),
        last_kinds: [-1, -1],
        buff: [BuffState::new(); 2],
        buff_actor: [None; 2],
        pt_wait: [PtWait::new(); 2],
    });
    set_flags(&settings);
    for (slot, name) in HASHES.iter().zip([
        "common",
        "dead_rebirth_wait_frame",
        "rebirth_move_frame",
        "rebirth_wait_frame",
        "rebirth_invincible_frame",
        "rebirth_invincible_add_frame",
        "rebirth_move_frame_trainer",
        "param_mball",
        "change_fly_frame",
        "se_silent",
        "sys_flying_plate",
        "ptrainer_change_light",
        "se_ptrainer_change_appear",
        "se_ptrainer_ball_open",
        "se_ptrainer_ball_swing",
    ]) {
        slot.store(hash40(name), Ordering::Release);
    }
    SCORE_AURA.store(hash40("sys_score_aura"), Ordering::Release);
}

/// The publishing thread's half of a publish (atomics only): the flags the hooks test before they take `STATE`, and, when the
/// feature is off, the cancel of whatever runs (done by `adopt` at the next hook under `STATE`; the flags clear now).
pub(crate) fn set_flags(settings: &StateSettings) {
    if !settings.enable && ENABLE.load(Ordering::Acquire) {
        super::btt::COURSE.cancel();
        CANCEL.store(true, Ordering::Release);
        LOADING.store(false, Ordering::Release);
        KILLING.store(false, Ordering::Release);
    }
    ENABLE.store(settings.enable, Ordering::Release);
    AUTOLOAD.store(settings.autoload, Ordering::Release);
    RESPAWN_INVINCIBILITY.store(settings.respawn_invincibility, Ordering::Release);
}

fn any_buffing() -> bool {
    BUFF_ACC.iter().any(|a| a.load(Ordering::Acquire) != 0)
}

fn fighter_buffing(accessor: usize) -> bool {
    accessor != 0 && BUFF_ACC.iter().any(|a| a.load(Ordering::Acquire) == accessor)
}

/// A menu commit or the first publish. Turning Enable Save States Off cancels every load in progress
/// (SPEC-state-01 §5.6).
/// A published value reaches the state machine (at the next hook, under `STATE`): turning the feature off cancels what runs. The
/// flags were set by the publishing thread (`set_flags`).
fn adopt(state: &mut State, settings: StateSettings, origin: Option<scene::Session>) {
    if CANCEL.swap(false, Ordering::AcqRel) || (state.settings.enable && !settings.enable) {
        if state.machine.is_loading() {
            drop_buffs(state);
        }
        state.machine.cancel_save_states();
        for capture in &mut state.captures { capture.begin(); }
        if let Some(origin) = origin { publish_buff_hold(origin, state.machine.buff_hold()); }
    }
    state.settings = settings;
}

/// Retire this actor and its hook publications. Only an actor still buffing may have raised the wing rule: its own next
/// frame lowers it (`unwind_buff_actor`, Sephiroth only).
fn drop_buff_actor(state: &mut State, slot: usize) {
    state.buff[slot].clear();
    let buffing = BUFF_ACC[slot].swap(0, Ordering::AcqRel) != 0;
    if let Some(id) = state.buff_actor[slot].take().filter(|_| buffing) {
        UNWIND[slot].store(u64::from(id) + 1, Ordering::Release);
    }
    BUFF_WIIFIT[slot].store(false, Ordering::Release);
}

fn drop_buffs(state: &mut State) {
    (0..2).for_each(|slot| drop_buff_actor(state, slot));
}

/// A drill start asks for its roles' buffs (any thread, lock-free). Only roles whose live fighter has a non-Natural selection
/// count, and none while the step cannot run, so nothing holds for them.
pub fn request_buffs(roles: u8) {
    if let Some(origin) = PRACTICE.current() { request_buffs_for(origin, roles); }
}

pub(super) fn request_buffs_for(origin: scene::Session, roles: u8) {
    request_roles(origin, roles, |role| crate::engine::rr_host::live_pose(role).fighter_kind);
}

/// Request buffs for a newly confirmed pair before the recorder samples the new bodies.
///
/// # Safety
/// Each requested role must have a live fighter module accessor on this game frame.
pub(super) unsafe fn request_pair_buffs_for(origin: scene::Session, roles: u8, p1: usize, cpu: usize) {
    if !origin_live(origin) { return; }
    request_roles(origin, roles, |role| {
        if !origin_live(origin) { return UNRESOLVED; }
        natives::fighter_kind([p1, cpu][role]).unwrap_or(UNRESOLVED)
    });
}

fn request_roles(origin: scene::Session, roles: u8, kind: impl Fn(usize) -> i32) {
    if roles == 0 || !PRACTICE.owns(origin) || !ACTIVE.load(Ordering::Acquire) || !CONSTS_READY.load(Ordering::Acquire) {
        return;
    }
    let Some(live) = crate::runtime::published::live() else { return };
    let asked = |role: usize| roles & 1 << role != 0 && live.states.buffs.selected(role, kind(role));
    let selected = (0..2).filter(|role| asked(*role)).fold(0u8, |bits, role| bits | 1 << role);
    // A newly confirmed Natural fighter replaces the outgoing role's pending request.
    update_buff_request(origin, |word| (word & !roles) | selected);
}

/// Stop clears earlier requests and asks the fighter frame to retire the running actors.
pub(super) fn cancel_buffs(origin: scene::Session) {
    update_buff_request(origin, |word| (word & BUFF_HELD) | CANCEL_BUFFS);
}

fn update_buff_request(origin: scene::Session, edit: impl Fn(u8) -> u8) {
    BUFF_REQUEST.post_if_empty(&PRACTICE, origin, 0);
    BUFF_REQUEST.update(&PRACTICE, origin, edit);
}

/// Claim `roles` and a Stop in one atomic update that moves claimed roles into the held bit: a later same-role Start
/// survives it, and no reader sees neither.
fn admit_buff_requests(origin: scene::Session, state: &mut State, roles: u8) {
    let mask = CANCEL_BUFFS | roles;
    let held = |taken: u8| if taken & BOTH != 0 { BUFF_HELD } else { 0 };
    let asked = BUFF_REQUEST
        .update(&PRACTICE, origin, |word| (word & !mask) | held(word & mask))
        .map_or(0, |word| word & mask);
    if asked & CANCEL_BUFFS != 0 && state.machine.cancel_buffs() {
        drop_buffs(state);
    }
    state.machine.begin_buffs(asked & BOTH);
}

/// A newly accepted restore covers all pending drill roles and retires the outgoing casts.
fn cover_buff_requests(origin: scene::Session, state: &mut State) {
    drop_buffs(state);
    admit_buff_requests(origin, state, BOTH);
    publish_buff_hold(origin, state.machine.buff_hold());
}

fn publish_buff_hold(origin: scene::Session, held: bool) {
    let flag = if held { BUFF_HELD } else { 0 };
    update_buff_request(origin, |word| (word & !BUFF_HELD) | flag);
}

/// The drills' hold, from a request until the last selected role's buffs applied (or the real load that took them over landed).
pub fn buff_hold() -> bool {
    BUFF_REQUEST.peek(&PRACTICE).unwrap_or(0) & (BOTH | BUFF_HELD) != 0
}

/// A publish turned the feature off: the running save or load is cancelled at the next `with`.
static CANCEL: AtomicBool = AtomicBool::new(false);

/// The chord engine's calls (package 4): the Save and Load chords passed.
pub fn request_save(origin: scene::Session) {
    SAVE_REQUEST.post(&PRACTICE, origin, 1);
}

pub fn request_load(origin: scene::Session) {
    LOAD_REQUEST.post(&PRACTICE, origin, 1);
}

/// Warp to a named save's pair. The next player frame starts it as a temporary load (a newer request replaces one not taken yet).
pub fn request_named_load(origin: crate::engine::rr_host::Work, make_pass: Option<u32>, pair: [SavedState; 2]) {
    if origin.live() { NAMED_LOAD.post(Some(Box::new((origin, make_pass, pair)))); }
}

/// The recording worker, each pass: drop the boxes the game emptied (`NAMED_LOAD`, `BOUND_POST`; a post does it too).
pub fn reap_posts() {
    NAMED_LOAD.reap();
    BOUND_POST.reap();
    let stalls = NAMED_LOAD.take_stalls() + BOUND_POST.take_stalls();
    if stalls != 0 {
        crate::runtime::diag_log::diagnostic(format_args!("[TrainingRooms] state posts deferred={stalls} (both retire slots full)"));
    }
}

/// Move a posted pair out of its box, leaving never-saved records (no heap) for the worker to drop.
fn take_pair(pair: &mut [SavedState; 2]) -> [SavedState; 2] {
    core::mem::replace(pair, [SavedState::never_saved(), SavedState::never_saved()])
}

/// The bound save for the active slot, posted by the recording worker with its Mii identities split off (the worker
/// may allocate and free; the frame step only moves them). A plugin thread never takes `STATE` (tests/hook_locks.rs),
/// so the player's frame step applies the post under it, which also makes it the hand-off's one consumer at a time.
struct BoundPost {
    origin: crate::engine::rr_host::Work,
    target: BoundTarget,
    pair: [SavedState; 2],
    miis: [Option<crate::engine::mii::lifetime::Configuration>; 2],
}

static BOUND_RETRY: AtomicBool = AtomicBool::new(false);
static BOUND_POST: crate::model::box_handoff::BoxHandoff<BoundPost> = crate::model::box_handoff::BoxHandoff::new();

impl BoundPost {
    /// What a taken post leaves in its box: never-saved records, no Mii (no heap).
    fn emptied(origin: crate::engine::rr_host::Work) -> Self {
        BoundPost { origin, target: BoundTarget::UNBOUND, pair: [SavedState::never_saved(), SavedState::never_saved()], miis: [None, None] }
    }
}

/// The bound save becomes the active slot (`rr_host::bound_sync`, on the recording worker): Load, Auto-load on death
/// and their mirroring, damage and buffs act on that slot, so they act on the bound save. `None` (nothing bound)
/// empties the slot, and an empty slot loads nothing (`Machine::begin_load`). A newer post replaces one not yet applied.
pub fn post_bound(origin: crate::engine::rr_host::Work, target: BoundTarget, pair: Option<[SavedState; 2]>) {
    if !origin.live() {
        crate::engine::rr_host::request_bound_copy();
        return;
    }
    let mut pair = pair.unwrap_or_else(|| [SavedState::never_saved(), SavedState::never_saved()]);
    let miis = [setups::saved_identity(&pair[0]), setups::saved_identity(&pair[1])];
    for record in &mut pair {
        record.mii = None;
    }
    if origin.live() {
        BOUND_POST.post(Some(Box::new(BoundPost { origin, target, pair, miis })));
    } else {
        crate::engine::rr_host::request_bound_copy();
    }
}

/// The player's frame step: the posted bound save goes into the active slot, unless a save or a load holds the slot
/// now (then it waits for a later frame).
fn apply_bound_post(origin: scene::Session) -> bool {
    if !BOUND_POST.pending() || costume_restore::pending() {
        return !BOUND_RETRY.load(Ordering::Acquire);
    }
    with_origin(origin, |state| {
        if state.machine.setup_busy() {
            return !BOUND_RETRY.load(Ordering::Acquire);
        }
        let Some(post) = BOUND_POST.take(|post| {
            (post.origin.session == origin && post.origin.live())
                .then(|| {
                    let source = post.origin;
                    core::mem::replace(post, BoundPost::emptied(source))
                })
        }) else { return !BOUND_RETRY.load(Ordering::Acquire); };
        let Some(post) = post else {
            BOUND_RETRY.store(true, Ordering::Release);
            crate::engine::rr_host::request_bound_copy();
            return false;
        };
        let slot = usize::from(state.settings.slot).min(SLOTS - 1);
        let settings = state.settings;
        if !state.machine.bind_setup(slot, post.pair, false, &settings, &mut state.rng) {
            return !BOUND_RETRY.load(Ordering::Acquire);
        }
        state.bound_target = post.target;
        state.saved_miis[0][slot] = post.miis[0];
        state.saved_miis[1][slot] = post.miis[1];
        state_diag!("[TrainingRooms] state bound_slot slot={} player_x={} cpu_x={}", slot + 1,
            state.machine.record(Role::Player, slot).x, state.machine.record(Role::Cpu, slot).x);
        BOUND_RETRY.store(false, Ordering::Release);
        true
    }).unwrap_or(false)
}

/// Cancel every pending load (scene departure, hot swap: SPEC-state-01 §6.11).
pub fn cancel_pending() {
    let origin = PRACTICE.current();
    with_owner(origin, |state| {
        if let Some(origin) = origin { BUFF_REQUEST.clear_for(origin); }
        for capture in &mut state.captures { capture.begin(); }
        state.machine.cancel_all();
        drop_buffs(state);
        state.pt_wait.iter_mut().for_each(PtWait::clear);
    });
    for slot in FIGHTER_ACC.iter() {
        slot.store(0, Ordering::Release);
    }
    LOADING.store(false, Ordering::Release);
    KILLING.store(false, Ordering::Release);
    TEMPORARY.store(false, Ordering::Release);
    // A cancelled load never lands; a Play held for it must not wait forever.
    if super::record_place::load_cancelled() {
        crate::engine::rr_host::abort_warp();
    } else {
        crate::engine::rr_host::warp_landed();
    }
    MAC_KO.iter().for_each(|mac| mac.store(0, Ordering::Release));
    // A hat restore the hat engine queued for the load that was cancelled does not apply later (SPEC-state-05 §5.2 step 6).
    if crate::runtime::roster::running() {
        crate::runtime::roster::kirby_hats::cancel_pending();
    }
}

pub(crate) fn clear_session(saved: Option<(usize, u32, u8)>) {
    with(|_| setups::clear_facts());
    if !costume_restore::on_clear(saved) {
        setups::cancel_held_restore();
        super::btt::COURSE.cancel();
    }
    cancel_pending();
    quick_reset::clear();
    preview::clear();
    SAVE_REQUEST.clear();
    SAVE_IN_FLIGHT.store(false, Ordering::Release);
    LOAD_REQUEST.clear();
    let _take = NAMED_TAKE.lock();
    NAMED_LOAD.discard();
}

/// Native roster callback, after it releases its role lock.
#[cold]
#[inline(never)]
pub(crate) fn refuse_setup_costume_reload(role: usize, entry: usize, kind: u32, costume: u8) {
    if let Some(ticket) = costume_restore::refuse_setup_reload(role, entry, kind, costume) {
        setups::answer_failed_costume_reload(ticket);
    }
}

/// The roster's existing waiting-room lifetime decision, rather than a practice
/// active edge, retires Setup drafts. Serialize this epoch with game commits.
pub(crate) fn retire_setup_session() {
    with(|_| setups::retire_session());
}

fn role_of_entry(entry: i32) -> Option<Role> {
    Role::for_scene(scene::current()?, entry)
}

/// A save-state load owns the fighters, including its exact costume check.
pub fn is_loading() -> bool {
    costume_pending() || is_placing()
}

/// The ordinary placement machine is active. Roster requests for a saved
/// palette run before this phase. The save-state parameter hooks use it too.
pub(crate) fn is_placing() -> bool {
    LOADING.load(Ordering::Acquire)
}

pub(crate) fn costume_pending() -> bool {
    costume_restore::pending()
}

/// What the hooks need of the settings: the three bits, as a `StateSettings`.
fn hook_settings() -> StateSettings {
    StateSettings {
        enable: ENABLE.load(Ordering::Acquire) || TEMPORARY.load(Ordering::Acquire),
        autoload: AUTOLOAD.load(Ordering::Acquire),
        respawn_invincibility: RESPAWN_INVINCIBILITY.load(Ordering::Acquire),
        ..StateSettings::default()
    }
}

/// A temporary restore of `pair` (a named save, the quick reset, the preview checkpoint): when the machine takes it, the
/// load, kill and temporary flags go up. Whether it was taken.
fn begin_temporary(origin: scene::Session, pair: [SavedState; 2]) -> bool {
    if costume_restore::pending() { return false; }
    with_origin(origin, |state| {
        let accepted = state.machine.begin_temporary(pair);
        if accepted {
            cover_buff_requests(origin, state);
            LOADING.store(true, Ordering::Release);
            KILLING.store(true, Ordering::Release);
            TEMPORARY.store(true, Ordering::Release);
        }
        accepted
    })
    .unwrap_or(false)
}

/// # Safety
/// A fighter's frame on the game thread, as `on_fighter_frame`.
unsafe fn take_named_load(frame_origin: scene::Session) -> bool {
    let named = {
        let _take = NAMED_TAKE.lock();
        if !PRACTICE.owns(frame_origin) { return false; }
        NAMED_LOAD.take(|(origin, make_pass, pair)| {
            (origin.session == frame_origin && origin.live()).then(|| (*origin, *make_pass, take_pair(pair)))
        }).flatten()
    };
    let Some((origin, make_pass, pair)) = named.filter(|(origin, _, _)| origin.live()) else { return false };
    announce_load(frame_origin, begin_temporary(origin.session, pair), || recorder::on_owned_load(frame_origin, make_pass))
}

/// The placement picker's pair, started as a named save's is. The picker took it from its own hand-off on Player 1's
/// frame while its visit still waited, so a pair posted for a visit that ended never comes here, and the named
/// hand-off (a Play's warp) is never replaced by a placement. Whether the load was taken.
///
/// # Safety
/// Player 1's frame on the game thread, as `take_named_load`.
pub(super) unsafe fn begin_placed(origin: scene::Session, pair: [SavedState; 2]) -> bool {
    announce_load(origin, begin_temporary(origin, pair), || recorder::on_owned_load(origin, None))
}

unsafe fn begin_numbered_costume_load(origin: scene::Session, slot: usize, course: u32) {
    let Some((saved, mirroring)) = with_origin(origin, |state| {
        let saved = [Role::Player, Role::Cpu].map(|role| {
            let record = state.machine.record(role, slot);
            (record.fighter_kind, record.costume)
        });
        (saved, state.settings.mirroring)
    }) else { return; };
    let load = costume_restore::Load::Numbered { slot, mirroring, course };
    let progress = costume_restore::begin(origin, load, saved);
    finish_numbered_costume_load(origin, load, progress);
}

unsafe fn finish_numbered_costume_load(origin: scene::Session, load: costume_restore::Load, progress: costume_restore::Progress) -> bool {
    use costume_restore::{Load, Progress};
    let Load::Numbered { slot, mirroring, course } = load else { return false; };
    if !origin_live(origin) || progress == Progress::Waiting { return false; }
    let accepted = progress == Progress::Ready && with_origin(origin, |state| {
        let settings = StateSettings { mirroring, ..state.settings };
        if !settings.enable || !state.machine.start_checked_load(slot, &settings, &mut state.rng) { return false; }
        cover_buff_requests(origin, state);
        LOADING.store(true, Ordering::Release);
        KILLING.store(true, Ordering::Release);
        true
    }).unwrap_or(false);
    costume_restore::cancel(Some(origin), load);
    if origin_live(origin) && !announce_load(origin, accepted, || recorder::on_load_request(origin)) {
        if course & CourseStart::MASK == CourseStart::RESTORING { super::btt::COURSE.finish(course); }
        crate::runtime::features::notices::refuse(crate::model::state::setup_transaction::Refusal::Ownership.message());
    }
    accepted
}

/// A temporary load that was taken is told to the recorder and the HUD.
unsafe fn announce_load(origin: scene::Session, accepted: bool, notify: impl FnOnce()) -> bool {
    if accepted && origin_live(origin) {
        notify();
        if origin_live(origin) { hud_load(Role::Player.index(), true); }
        if origin_live(origin) { hud_load(Role::Cpu.index(), true); }
        true
    } else {
        false
    }
}

/// Ask the game's table for every constant, once. Called from the frame step outside its `HookScope`.
fn ensure_consts() -> bool {
    if CONSTS_READY.load(Ordering::Acquire) {
        return true;
    }
    if CONST_ATTEMPTS.fetch_add(1, Ordering::Relaxed) >= CONST_ATTEMPT_LIMIT {
        return false;
    }
    let mut table = Table::unresolved();
    // SAFETY: only reached from the frame step, installed after `lua_const_lookup` passed its guard.
    let missing = table.resolve(|key| unsafe { game::lua_const(key) });
    if missing == ids::COUNT {
        return false; // the game's table is not built yet; ask again next frame
    }
    state_restore::set_pikmin_statuses(table.get(C::PikminStatusAttackAir), table.get(C::PikminStatusAttackHi4Landing));
    for (slot, value) in CONSTS.iter().zip(table.values()) {
        slot.store(*value, Ordering::Release);
    }
    if missing > 0 {
        let mut names = FixedPath::<400>::new();
        for name in table.missing().take(8) {
            let _ = std::fmt::Write::write_fmt(&mut names, format_args!("{name} "));
        }
        diagnostic(format_args!("[TrainingRooms] state constants missing={missing}: {}", names.as_str()));
    }
    with(|state| state.ids = table);
    CONSTS_READY.store(true, Ordering::Release);
    true
}

// ---- the per-fighter frame --------------------------------------------------------------------------

/// The raw facts of one fighter body, read from the game with no lock held.
struct Raw {
    entry: i32,
    role: Role,
    kind: i32,
    accessor: usize,
    object_id: u32,
    status: i32,
    prev_status: i32,
    situation: i32,
    fighter: usize,
}

fn retire_replaced_buff_actor(state: &mut State, raw: &Raw) {
    let slot = raw.role.index();
    if state.buff_actor[slot].is_some_and(|actor| actor != raw.object_id) {
        drop_buff_actor(state, slot);
        state.machine.cancel_direct_role(raw.role);
    }
}

unsafe fn unwind_buff_actor(origin: scene::Session, raw: &Raw) {
    let pending = &UNWIND[raw.role.index()];
    let marker = pending.swap(0, Ordering::AcqRel);
    if marker != 0 { wing::unwind(origin, raw.role.index(), (marker - 1) as u32); }
}

impl Raw {
    fn actor(&self, origin: scene::Session) -> super::placement::Actor {
        super::placement::Actor { origin, object: self.object_id, accessor: self.accessor }
    }
}

unsafe fn pose_fields(accessor: usize, live: &dyn Fn() -> bool) -> Option<[f32; 4]> {
    use crate::model::state::read_while_current;
    Some([
        read_while_current(live, || natives::pos_x(accessor))?,
        read_while_current(live, || natives::pos_y(accessor))?,
        read_while_current(live, || natives::damage(accessor, 0))?,
        read_while_current(live, || natives::lr(accessor))?,
    ])
}

/// Run the save-state step for one fighter (the object the game just ran a frame of). Called by the
/// shared frame wrapper inside its hook scope.
///
/// # Safety
/// `fighter` is the fighter object pointer the game passed to its on-frame function.
pub unsafe fn on_fighter_frame(fighter: usize, origin: scene::Session) {
    if fighter == 0 || !origin_live(origin) {
        return;
    }
    if !CONSTS_READY.load(Ordering::Acquire) {
        // rc.12: a Save or Load pressed before the step can run is answered now (requests arise only in Training).
        refuse_pending(origin, true, Refused::NotReady);
        return;
    }
    let entry = ((fighter + FIGHTER_ENTRY_FIELD) as *const i32).read();
    let accessor = ((fighter + FIGHTER_ACCESSOR_FIELD) as *const usize).read();
    if accessor == 0 {
        return;
    }
    let scene_facts = scene::facts();
    if !crate::model::scene::is_training(scene_facts) {
        return;
    }
    let Some(role) = role_of_entry(entry) else { return };
    if !origin_live(origin) { return; }
    #[cfg(feature = "diag")]
    if entry == 0 && ((fighter + FIGHTER_KIND_FIELD) as *const i32).read() != konst(C::KindNana) {
        counts::bump(counts::FRAME);
    }
    let kind = ((fighter + FIGHTER_KIND_FIELD) as *const i32).read();
    let nana = kind == konst(C::KindNana);
    let Some(actor) = super::placement::Actor::from_live_accessor(origin, accessor) else { return; };
    let current = || actor.live();
    use crate::model::state::read_while_current;
    let Some(status) = read_while_current(&current, || natives::status_kind(accessor)) else { return; };
    let Some(prev_status) = read_while_current(&current, || natives::prev_status_kind(accessor, 0)) else { return; };
    let Some(situation) = read_while_current(&current, || natives::situation_kind(accessor)) else { return; };
    let raw = Raw {
        entry,
        role,
        kind,
        accessor,
        object_id: actor.object,
        status,
        prev_status,
        situation,
        fighter,
    };
    if !origin_live(origin) { return; }
    use crate::model::state_export::{FRAME_NANA, FRAME_PLAYER};
    let flags = if nana { FRAME_NANA } else { 0 } | if role == Role::Player { FRAME_PLAYER } else { 0 };
    crate::runtime::export::fighter_frame(origin, || crate::model::state_export::FighterFrame {
        entry, kind, status: raw.status, situation: raw.situation, flags, reserved: 0, accessor, fighter,
    });
    // An interrupted Sephiroth step lowers the wing rule it raised, on the same body only.
    if !nana {
        unwind_buff_actor(origin, &raw);
    }
    quick_reset::observe(origin, &raw, nana);
    if role == Role::Player && !nana {
        setups::service(origin);
        if let Some(load @ costume_restore::Load::Numbered { course, .. }) = costume_restore::numbered(origin) {
            let current_course = course == 0 || super::btt::COURSE.state() == course;
            let result = if ENABLE.load(Ordering::Acquire) && current_course {
                costume_restore::service(origin, load, true)
            } else {
                costume_restore::cancel(Some(origin), load);
                costume_restore::Progress::Refused
            };
            if finish_numbered_costume_load(origin, load, result) { return; }
        }
    }
    // The role's live pose is published before the Save States gate: the recording worker reads it whatever Save
    // States says (combined run rc15-ib-1f7e0174: with Off it kept the previous CPU).
    let live = if nana {
        None
    } else {
        let Some([x, y, percent, lr]) = pose_fields(accessor, &current) else { return; };
        Some((role.index(), crate::engine::rr_host::StartPose {
            fighter_kind: raw.kind,
            situation_kind: raw.situation,
            x, y, percent, lr,
            start_state: crate::model::state::record::StartState::Standard,
        }))
    };
    if !nana {
        let capture = crate::engine::rr_host::capture_role() != 0;
        let play = crate::engine::rr_host::play_sampling();
        if capture || play {
            let Some(frame) = crate::runtime::macros::replay_capture::state_if_current(&mut *(accessor as *mut smash::app::BattleObjectModuleAccessor), &current) else { return; };
            if capture { crate::engine::macro_ui::scrub_track::TAKE.live(role.index(), &frame); }
            if play { crate::engine::rr_host::play_live(role.index(), &frame); }
        }
    }
    if !origin_live(origin) { return; }
    let save_state_step = crate::engine::rr_host::fighter_frame(live, crate::engine::rr_host::save_state_step(
        ENABLE.load(Ordering::Acquire), TEMPORARY.load(Ordering::Acquire),
        || !costume_pending() && !nana && !reset_hub::cpu_operated(fighter) && (take_named_load(origin) || preview::take_home(origin)),
    ));
    if !origin_live(origin) { return; }
    if !save_state_step {
        // rc.12: with Save States Off a Save or Load press is refused once, not kept for when it goes On.
        refuse_pending(origin, !nana && !reset_hub::cpu_operated(fighter), Refused::Off);
        // A drill start's direct buffs apply whatever Save States says (the machine then services nothing else).
        if !buff_hold() {
            return;
        }
    }
    // rc.12: a CPU drives Player 1 (the CPU's body is the CPU's own), so no body takes the Load: say so.
    if save_state_step && role == Role::Player && !nana && reset_hub::cpu_operated(fighter)
        && chords::consume_for(origin, crate::model::chords::Request::LoadState)
    {
        crate::runtime::features::notices::save_state_refused(Action::Load, Refused::PlayerIsCpu);
    }

    #[cfg(feature = "diag")]
    if DUMP.peek(&PRACTICE).is_some_and(|roles| roles & (1 << raw.role.index()) != 0) && current() {
        let dump = || -> Option<()> {
            let [x, y, damage, facing] = pose_fields(accessor, &current)?;
            diagnostic(format_args!(
                "[TrainingRooms] state pos entry={} kind={} x={} y={} lr={} dmg={} status={} situation={}",
                raw.entry,
                raw.kind,
                x, y, facing, damage,
                raw.status,
                raw.situation
            ));
            if let Some(ids) = with_origin(origin, |s| s.ids.clone()) {
                if BuffKind::of(raw.kind) == Some(BuffKind::Joker) && ids.resolved(C::JokerRebelGauge) && ids.resolved(C::JokerDispatchWait) {
                    let doyle = state_effects::live_article(actor, &ids, C::ArticleJokerDoyle, C::KindJokerDoyle);
                    let life = doyle.filter(|_| ids.resolved(C::DoyleLife)).and_then(|d| read_while_current(&|| current() && d.live(), || natives::get_float(d.accessor, ids.get(C::DoyleLife))));
                    let flag = |c| if ids.resolved(c) { read_while_current(&current, || natives::is_flag(accessor, ids.get(c))) } else { Some(false) };
                    diagnostic(format_args!("[TrainingRooms] state joker entry={} exists={} life={life:?} gauge={} summon={} reserve={} wait={}",
                        raw.entry, flag(C::JokerDoyleExists)?, read_while_current(&current, || natives::get_float(accessor, ids.get(C::JokerRebelGauge)))?,
                        flag(C::JokerSummon)?, flag(C::JokerReserve)?, read_while_current(&current, || natives::get_int(accessor, ids.get(C::JokerDispatchWait)))?));
                }
                if ids.is(C::KindSteve, raw.kind) {
                    if let Some(steve) = state_restore::steve_read(accessor, &ids, &current) {
                        diagnostic(format_args!("[TrainingRooms] state steve entry={} {steve:?}", raw.entry));
                    }
                }
                if ids.is(C::KindOlimar, raw.kind) {
                    diagnostic(format_args!("[TrainingRooms] state olimar entry={} line={:?}", raw.entry, state_restore::olimar_line(accessor, &ids, &current)));
                    // Every Pikmin in the article's ring (until its first null, at most 8): its battle object id, whether it
                    // is active, and a live one's colour, bloom count, BLOOM_STATE, damage and status.
                    let article = ids.get(C::ArticleOlimarPikmin);
                    if ids.resolved(C::ArticleOlimarPikmin) && read_while_current(&current, || n::article_is_exist(accessor, article))? {
                        for no in 0..8 {
                            let child = read_while_current(&current, || n::article_get_from_no(accessor, article, no))?;
                            if child == 0 { break; }
                            let attached = || current() && n::article_get_from_no(accessor, article, no) == child && current();
                            let object = read_while_current(&attached, || n::article_object_id(child))?;
                            let active = object >> 28 == 1 && read_while_current(&current, || n::object_is_active(object))?;
                            let body = if active { actor.related(object) } else { None };
                            let read = |c| body.filter(|_| ids.resolved(c)).and_then(|p|
                                read_while_current(&|| current() && p.live(), || natives::get_int(p.accessor, ids.get(c)))).unwrap_or(-1);
                            diagnostic(format_args!(
                                "[TrainingRooms] state pikmin entry={} no={no} id={object:#x} active={active} colour={} count={} bloom={} dmg={} status={}",
                                raw.entry, read(C::PikminVariation), read(C::PikminBloomCount), read(C::PikminBloomState),
                                body.and_then(|p| read_while_current(&|| current() && p.live(), || natives::damage(p.accessor, 0))).unwrap_or(-1.0),
                                body.and_then(|p| read_while_current(&|| current() && p.live(), || natives::status_kind(p.accessor))).unwrap_or(-1)));
                        }
                    }
                }
                let (luma, at) = if ids.is(C::KindRosalina, raw.kind) { state_effects::luma(actor, &ids) } else { (None, Default::default()) };
                if let Some(luma) = luma {
                    let frame = if at == Luma::Away { read_while_current(&|| current() && luma.live(), || natives::get_int(luma.accessor, ids.get(C::TicoStandbyFrame)))? } else { 0 };
                    diagnostic(format_args!("[TrainingRooms] state luma entry={} at={at:?} status={} dmg={} frame={}", raw.entry,
                        read_while_current(&|| current() && luma.live(), || natives::status_kind(luma.accessor)).unwrap_or(-1), read_while_current(&|| current() && luma.live(), || natives::damage(luma.accessor, 0)).unwrap_or(-1.0), frame));
                }
                let partner = if ids.is(C::KindPopo, raw.kind) { state_effects::nana(actor, &ids) } else { None };
                if let Some(partner) = partner.filter(|p| p.live()) {
                    diagnostic(format_args!("[TrainingRooms] state nana entry={} dmg={}", raw.entry, read_while_current(&|| current() && partner.live(), || natives::damage(partner.accessor, 0))?));
                }
                if raw.entry == 0 && !nana {
                    diagnostic(format_args!("[TrainingRooms] state item entry=0 {:?}", crate::runtime::features::item_bridge::snapshot(accessor, &current)));
                }
                diagnostic(format_args!(
                    "[TrainingRooms] state charge entry={} {:?}",
                    raw.entry,
                    charge::read(&ids, raw.kind, &Fields(accessor, &ids, &current))
                ));
                // The module accessor (a bridge `chain` reads its modules), then the resource buffs' fields no charge entry
                // reads (floats, then ints), for this fighter only.
                diagnostic(format_args!("[TrainingRooms] state acc entry={} acc={accessor:#x}", raw.entry));
                let fields: (&[C], &[C]) = match BuffKind::of(raw.kind) {
                    Some(BuffKind::Krool) => (&[C::KroolWaistLife], &[]),
                    Some(BuffKind::Inkling) => (&[C::InklingInk], &[]),
                    Some(BuffKind::MinMin) => (&[], &[C::MinMinPunchKindR]),
                    Some(BuffKind::Robin) => (&[], &[C::RobinYellowRevival, C::RobinRedRevival, C::RobinGreenRevival, C::RobinPurpleRevival, C::RobinHudMagicKind]),
                    _ => (&[], &[]),
                };
                for c in fields.0.iter().chain(fields.1).filter(|c| ids.resolved(**c)) {
                    let value = if fields.0.contains(c) { charge::Work::get_float(&Fields(accessor, &ids, &current), ids.get(*c)) } else { read_while_current(&current, || natives::get_int(accessor, ids.get(*c)))? as f32 };
                    diagnostic(format_args!("[TrainingRooms] state meter entry={} {c:?}={value}", raw.entry));
                }
                if ids.is(C::KindKirby, raw.kind) {
                    // The copy flag, the copy-chara int, and the copy module's kind (SPEC-state-05 open question 5).
                    let copy_module = || n::work_get_int64(accessor, 0x1000_0106) as usize;
                    let module = read_while_current(&current, copy_module)?;
                    let module_kind = if module != 0 && module.is_multiple_of(8) {
                        let attached = || current() && copy_module() == module && current();
                        read_while_current(&attached, || ((module + 0x17398) as *const i32).read())?
                    } else { -999 };
                    diagnostic(format_args!("[TrainingRooms] state kirby entry={} copy_flag={} on_start={} chara={} module_kind={module_kind}",
                        raw.entry,
                        read_while_current(&current, || natives::is_flag(accessor, ids.get(C::KirbyFlagCopy)))?,
                        read_while_current(&current, || natives::is_flag(accessor, ids.get(C::KirbyFlagCopyOnStart)))?,
                        read_while_current(&current, || natives::get_int(accessor, ids.get(C::KirbyIntCopyChara)))?));
                }
                if is_pokemon_kind(raw.kind) {
                    let trainer = state_restore::trainer_of(actor, konst(C::LinkNoPtrainer));
                    diagnostic(format_args!(
                        "[TrainingRooms] state pokemon entry={} kind={} trainer={} trainer_status={} trainer_situation={}",
                        raw.entry,
                        raw.kind,
                        trainer.is_some(),
                        trainer.and_then(|t| read_while_current(&|| current() && t.live(), || natives::status_kind(t.accessor))).unwrap_or(-999),
                        trainer.and_then(|t| read_while_current(&|| current() && t.live(), || natives::situation_kind(t.accessor))).unwrap_or(-999)
                    ));
                }
            }
            current().then_some(())
        };
        if dump().is_none() { return; }
        // Both bodies are dumped, in whichever order the game runs them (a switched Pokemon runs after the CPU).
        if !nana {
            DUMP.update(&PRACTICE, origin, |roles| roles & !(1 << raw.role.index()));
        }
    }
    if !origin_live(origin) { return; }
    // A diag copy request: give Kirby the opponent's hat through the game's own routine.
    #[cfg(feature = "diag")]
    if raw.entry == 0 && !nana && COPY_REQ.peek(&PRACTICE).is_some() {
        if let Some(ids) = with(|s| s.ids.clone()) {
            if ids.is(C::KindKirby, raw.kind) && COPY_REQ.take_for(&PRACTICE, origin).is_some() {
                let opponent_kind = with(|s| s.last_kinds[1]).unwrap_or(-1);
                let opponent_entry = FIGHTER_ENTRY[1].load(Ordering::Acquire);
                diagnostic(format_args!("[TrainingRooms] state diag_copy kind={opponent_kind} entry={opponent_entry}"));
                if origin_live(origin) { n::kirby_copy_setup(accessor, opponent_entry, opponent_kind); }
            }
        }
    }
    if !nana {
        FIGHTER_ACC[role.index()].store(accessor, Ordering::Release);
        FIGHTER_ENTRY[role.index()].store(entry, Ordering::Release);
    }
    if !origin_live(origin) { return; }
    // The Pokemon dead test (SPEC-state-01 §3): the one switching frame the plain test misses.
    let switching = is_pokemon_kind(kind)
        && pokemon::switching_frame_is_dead(
            raw.status == konst(C::StatusWait),
            raw.prev_status == konst(C::StatusNone),
            raw.status == konst(C::StatusWait) && raw.prev_status == konst(C::StatusNone) && {
                let trainer = state_restore::trainer_of(actor, konst(C::LinkNoPtrainer));
                trainer.and_then(|t| read_while_current(&|| t.live(), || natives::status_kind(t.accessor))) == Some(konst(C::PtStatusRestartChange))
            },
        );
    let costume_pending = costume_restore::pending();
    let (save_chord, load_chord, ticket, course_load, bound_ready) = if save_state_step && !costume_pending {
        // The chord engine is pull-based (SPEC-input-04 §2): this per-fighter step consumes the Save and Load chords
        // and latches them for the first eligible fighter (a Load only on a non-CPU-operated, non-Nana body).
        if chords::consume_for(origin, crate::model::chords::Request::SaveState) {
            SAVE_REQUEST.post(&PRACTICE, origin, 1);
        }
        if !nana && !reset_hub::cpu_operated(fighter) && chords::consume_for(origin, crate::model::chords::Request::LoadState) {
            LOAD_REQUEST.post(&PRACTICE, origin, 1);
        }
        if SAVE_REQUEST.peek(&PRACTICE).is_some() && PRACTICE.owns(origin) {
            SAVE_IN_FLIGHT.store(true, Ordering::Release);
        }
        let save_chord = SAVE_REQUEST.take_if(&PRACTICE, |_| PRACTICE.owns(origin)).is_some();
        // The Load chord is read only on a non-CPU-operated, non-Nana fighter's callback.
        let can_load = !nana && !reset_hub::cpu_operated(fighter);
        let ticket = super::btt::COURSE.state();
        let bound_ready = if can_load { apply_bound_post(origin) } else { !BOUND_RETRY.load(Ordering::Acquire) };
        let load_chord = can_load && bound_ready && LOAD_REQUEST.take_if(&PRACTICE, |_| PRACTICE.owns(origin)).is_some();
        let course_load = can_load && bound_ready && ticket & CourseStart::MASK == CourseStart::SYNCED && !BOUND_POST.pending()
            && super::btt::COURSE.advance(ticket);
        (save_chord, load_chord, ticket, course_load, bound_ready)
    } else {
        (false, false, 0, false, !BOUND_RETRY.load(Ordering::Acquire))
    };
    let stage_id = natives::stage_id();
    let suspend_autoload = costume_pending || !bound_ready || super::edge_juggle::running();
    let out = with_origin(origin, |state| {
        if !nana {
            retire_replaced_buff_actor(state, &raw);
        }
        let pending = BUFF_REQUEST.peek(&PRACTICE).unwrap_or(0);
        if pending & (BOTH | CANCEL_BUFFS) != 0 {
            let roles = if !nana && pending & BOTH != 0 {
                state.machine.buff_request_mask(role, save_chord)
            } else {
                0
            };
            admit_buff_requests(origin, state, roles);
        }
        let ids = &state.ids;
        if !nana {
            state.last_kinds[raw.role.index()] = raw.kind;
            // Cell 7 is the KO Meter (`buff::DEFS`).
            let mac = if ids.is(C::KindLittleMac, raw.kind) { state.settings.buffs.cells[raw.role.index()][7] } else { 0 };
            MAC_KO[raw.role.index()].store(mac, Ordering::Release);
        }
        let dead = ids.is(C::StatusDead, raw.status) || ids.is(C::StatusStandby, raw.status) || switching;
        let input = FrameIn {
            entry: raw.role.index() as i32,
            nana,
            popo: ids.is(C::KindPopo, raw.kind) && !nana_removed(raw.entry),
            kind: raw.kind,
            dead,
            status: if ids.is(C::StatusWait, raw.status) {
                StatusNow::Wait
            } else if ids.is(C::StatusFall, raw.status) {
                StatusNow::Fall
            } else if ids.is(C::StatusCliffCatch, raw.status) || ids.is(C::StatusCliffCatchMove, raw.status) {
                StatusNow::CliffCatch
            } else {
                StatusNow::Other
            },
            prev_rebirth: ids.is(C::StatusRebirth, raw.prev_status),
            standby: ids.is(C::StatusStandby, raw.status),
            stage_id,
            situation: ids.situations(),
            save_chord,
            load_chord: load_chord || course_load,
            suspend_autoload,
            kirby: ids.is(C::KindKirby, raw.kind),
            pokemon: ids.is(C::KindPokemonSquirtle, raw.kind) || ids.is(C::KindPokemonIvysaur, raw.kind) || ids.is(C::KindPokemonCharizard, raw.kind),
            buffable: damage_preset_cells(raw.kind).is_none() && state.settings.buffs.selected(raw.role.index(), raw.kind),
        };
        let mut settings = state.settings;
        // The enable flag is published before the settings snapshot.
        settings.enable &= save_state_step;
        if course_load { settings.randomize = Default::default(); }
        let out = state.machine.frame(&input, &settings, &mut state.rng);
        if out.stop_playback {
            cover_buff_requests(origin, state);
        }
        LOADING.store(state.machine.is_loading(), Ordering::Release);
        KILLING.store(state.machine.is_killing(), Ordering::Release);
        TEMPORARY.store(state.machine.temporary_active(), Ordering::Release);
        publish_buff_hold(origin, state.machine.buff_hold());
        if let Some(slot) = out.saved_notice {
            state.captures[slot].begin();
            state.capture_targets[slot] = state.bound_target;
        }
        let capture = out.capture.map(|slot| state.captures[slot].serial());
        (out, capture)
    });
    if let Some((out, capture)) = out {
        if let Some(slot) = out.costume_slot {
            begin_numbered_costume_load(origin, slot, if course_load { ticket + 1 } else { 0 });
        }
        let finish = out.restored.is_some() || course_load && out.refused.is_some();
        apply(origin, &raw, nana, out, capture);
        let course = if course_load { ticket + 1 } else { ticket };
        if finish && course & CourseStart::MASK == CourseStart::RESTORING && origin_live(origin) {
            super::btt::COURSE.finish(course);
        }
    } else if course_load && origin_live(origin) { super::btt::COURSE.finish(ticket + 1); }
    #[cfg(feature = "diag")]
    counts::report_if_due();
}

/// rc.12: the pending Save (and the Load, when this body may take it) are consumed and refused for `why`.
#[cold]
#[inline(never)]
fn refuse_pending(origin: scene::Session, load_here: bool, why: Refused) {
    if !origin_live(origin) { return; }
    let ticket = super::btt::COURSE.state();
    if load_here && ticket & CourseStart::MASK == CourseStart::SYNCED {
        super::btt::COURSE.finish(ticket);
        crate::runtime::features::notices::save_state_refused(Action::Load, why);
    }
    if SAVE_REQUEST.take_if(&PRACTICE, |_| PRACTICE.owns(origin)).is_some() | chords::consume_for(origin, crate::model::chords::Request::SaveState) {
        crate::runtime::features::notices::save_state_refused(Action::Save, why);
    }
    if load_here && (LOAD_REQUEST.take_if(&PRACTICE, |_| PRACTICE.owns(origin)).is_some() | chords::consume_for(origin, crate::model::chords::Request::LoadState)) {
        crate::runtime::features::notices::save_state_refused(Action::Load, why);
    }
}

/// Solo Popo (the roster cycle's feature) has removed Nana from this role: there is no second body to hand the record to, so a load
/// must not wait for her (SPEC-state-01 §5.3 step 9: the fork skips the hand-off then; `character_roster::solo_popo_active` is the
/// fact it published for exactly this). Lock-free reads, safe inside the machine's lock.
fn nana_removed(entry: i32) -> bool {
    crate::runtime::roster::running() && crate::runtime::roster::character_roster::solo_popo_active(entry != 0)
}

/// The per-role "state load started / completed" notification of the Mii HUD portrait (SPEC-state-01 section 9): the roster cycle's
/// presentation check observes the role's HUD card when a load starts and compares it when that role's restore completes (a load must
/// change no card). Only while the cycle runs and its install recorded the main image base.
unsafe fn hud_load(role: usize, started: bool) {
    let base = if crate::runtime::roster::running() { crate::runtime::roster::character_roster::main_base() } else { 0 };
    if base == 0 {
        return;
    }
    if started {
        crate::runtime::roster::presentation::state_load_started(base, role);
    } else {
        crate::runtime::roster::presentation::state_load_completed(base, role);
    }
}


/// Do what the frame asked, with no lock held.
unsafe fn apply(origin: scene::Session, raw: &Raw, nana: bool, out: Out, capture_ticket: Option<u64>) {
    if !origin_live(origin) { return; }
    if !nana {
        unwind_buff_actor(origin, raw);
    }
    let accessor = raw.accessor;
    if let Some(cut) = out.cut {
        // The peer may already have submitted the first of two required start targets.
        super::record_place::load_cancelled();
        let role = match raw.role { Role::Player => "player", Role::Cpu => "cpu" };
        let reason = match cut { Cut::Death => "death", Cut::Timeout => "timeout" };
        crate::runtime::diag_log::diagnostic(format_args!(
            "[TrainingRooms] save_state placement ended role={role} reason={reason}"
        ));
    }
    if out.stop_playback {
        if !origin_live(origin) { return; }
        recorder::on_load_request(origin);
        // The Mii HUD portrait's state-load check (SPEC-state-01 section 9: the per-role "load started" notification): both records load.
        if !origin_live(origin) { return; }
        hud_load(0, true);
        if !origin_live(origin) { return; }
        hud_load(1, true);
        state_diag!("[TrainingRooms] state load_request entry={}", raw.entry);
    }
    if out.pokemon_predeath {
        if !origin_live(origin) { return; }
        state_restore::pt_predeath(raw.actor(origin), &pt_ids());
    }
    if out.force_dead {
        let dead = with_origin(origin, |s| s.ids.get(C::StatusDead)).unwrap_or(UNRESOLVED);
        if dead != UNRESOLVED && origin_live(origin) { natives::change_status_force(accessor, dead, true); }
        state_diag!("[TrainingRooms] state kill entry={}", raw.entry);
    }
    if out.cleanup {
        respawn_cleanup(origin, raw);
        state_diag!("[TrainingRooms] state cleanup entry={}", raw.entry);
    }
    if let Some(placing) = out.placing {
        place(origin, accessor, &placing);
        if out.run_hub {
            if !origin_live(origin) { return; }
            hub::run(origin, Clear::SaveStateLoad);
        }
        if placing.request.is_none() {
            state_diag!("[TrainingRooms] state placed entry={} x={} y={} lr={}", raw.entry, placing.x, placing.y, placing.lr);
        }
    }
    if let Some(done) = out.done {
        finish(origin, raw, &done);
    }
    if let Some(marker) = out.wait {
        run_wait(origin, raw, marker);
    }
    if let Some(start) = out.start {
        if !origin_live(origin) { return; }
        super::record_place::load_target(super::placement::Actor {
            origin, accessor: raw.accessor, object: raw.object_id,
        }, raw.role.index(), start);
    }
    if let Some((slot, ticket)) = out.capture.zip(capture_ticket) {
        capture(origin, raw, nana, slot, ticket);
    }
    if let Some((action, why)) = out.refused {
        crate::runtime::features::notices::save_state_refused(action, why);
    }
    if let Some(slot) = out.saved_notice {
        state_diag!("[TrainingRooms] state saved_notice slot={}", slot + 1);
        crate::runtime::features::notices::saved(slot);
    }
    if let Some(ledge) = out.restored {
        if !origin_live(origin) { return; }
        crate::engine::rr_host::warp_landed();
        // SPEC-core-06: the hitbox visualizer's held spheres go and come back from the restored state (no game call here).
        crate::runtime::features::hitbox::on_state_restored();
        state_diag!("[TrainingRooms] state restored ledge={ledge}");
        // rc.12 smoke row e: a placed Load says so in the release log, as a refused one does. The records follow the entry,
        // not its operator (SPEC-state-01 §8), so a Load while CPU Pilot drives Player 1 is placed; `p1_pilot` names it.
        crate::runtime::diag_log::diagnostic(format_args!("[TrainingRooms] save_state loaded ledge={ledge} p1_pilot={}",
            crate::model::recording::p1_driven_by_ai(false, false, crate::runtime::ui::pilot_export())));
    }
}

/// The respawn cleanup (SPEC-state-01 §5.2 and §4): stop sounds, remove every article not on the
/// keep-list and every item in the match, put animcmd to sleep, pause SE, stop rumble, clear slow and
/// zoom, kill the critical-hit screen effects and stop every quake.
unsafe fn respawn_cleanup(origin: scene::Session, raw: &Raw) {
    use crate::model::state::read_while_current;
    let accessor = raw.accessor;
    let kind = raw.kind;
    let actor = super::placement::Actor { origin, accessor, object: raw.object_id };
    let live = || actor.live();
    if !origin_live(origin) { return; }
    if !live() { return; }
    n::stop_all_sound(accessor);
    for article in 0..ids::ARTICLE_COUNT {
        let Some(exists) = read_while_current(&live, || n::article_is_exist(accessor, article)) else { return; };
        if !exists || with(|state| state.ids.keeps_article(kind, article)).unwrap_or(false) { continue; }
        let Some(object) = read_while_current(&live, || n::article_get(accessor, article)) else { return; };
        if object != 0 {
            let Some(id) = read_while_current(&live, || n::article_object_id(object)) else { return; };
            n::article_remove_object(accessor, id);
        }
    }
    let Some(manager) = read_while_current(&live, || n::item_manager()) else { return; };
    if manager != 0 {
        let items_live = || live() && n::item_manager() == manager;
        // Removal shifts active indices. Keep the original manager through the complete enumeration.
        let mut found = [0u32; 64];
        let Some(count) = read_while_current(&items_live, || n::item_active_count(manager)) else { return; };
        let count = (count as usize).min(found.len());
        for (index, slot) in found.iter_mut().enumerate().take(count) {
            let Some(item) = read_while_current(&items_live, || n::item_active(manager, index as u64)) else { return; };
            if item != 0 {
                let Some(id) = read_while_current(&items_live, || n::item_object_id(item)) else { return; };
                *slot = id;
            }
        }
        for id in found.iter().take(count).filter(|id| **id != 0) {
            if !items_live() { return; }
            n::item_remove(manager, *id);
        }
    }
    if !live() { return; }
    n::set_sleep(accessor, true);
    if !live() { return; }
    n::pause_se_all(accessor, true);
    if !live() { return; }
    n::stop_rumble(accessor, true);
    if !live() { return; }
    n::slow_clear_whole(accessor);
    if !live() { return; }
    n::camera_zoom_out(accessor, 0);
    if !live() { return; }
    n::effect_kill_kind(accessor, hash40("sys_bg_criticalhit"));
    if !live() { return; }
    n::effect_remove_screen(accessor, hash40("bg_criticalhit"));
    let (first, last) = (konst(C::QuakeKindNone), konst(C::QuakeKindMax));
    if first != UNRESOLVED && last != UNRESOLVED {
        for kind in first..=last {
            if !live() { return; }
            n::camera_stop_quake(accessor, kind);
        }
    }
}

/// One placement frame (SPEC-state-01 §5.3 steps 2 to 7).
unsafe fn place(origin: scene::Session, accessor: usize, placing: &Placing) {
    if !origin_live(origin) { return; }
    n::stop_all_sound(accessor);
    if !origin_live(origin) { return; }
    n::set_sleep(accessor, false);
    if !origin_live(origin) { return; }
    n::pause_se_all(accessor, false);
    if !origin_live(origin) { return; }
    n::stop_rumble(accessor, false);
    if !origin_live(origin) { return; }
    n::clear_speed_all(accessor);
    if !origin_live(origin) { return; }
    let pos = n::Vector3f { x: placing.x, y: placing.y, z: 0.0 };
    if placing.grounded {
        n::init_pos(accessor, &pos);
    } else {
        n::set_pos(accessor, &pos);
    }
    if !origin_live(origin) { return; }
    n::set_lr(accessor, placing.lr);
    if let Some(request) = placing.request {
        let wanted = with_origin(origin, |s| match request {
            Request::Wait => s.ids.get(C::StatusWait),
            Request::Fall => s.ids.get(C::StatusFall),
        })
        .unwrap_or(UNRESOLVED);
        if wanted != UNRESOLVED {
            if !origin_live(origin) { return; }
            n::status_request(accessor, wanted);
        }
    }
}

/// A fighter has just been placed (§5.3 step 8): the damage, then what the milestones add (charges,
/// buffs, the item snapshot, the fighter-specific restores).
unsafe fn finish(origin: scene::Session, raw: &Raw, done: &Done) {
    if !origin_live(origin) { return; }
    let accessor = raw.accessor;
    hud_load(raw.role.index(), false);
    // Diag: which Ice Climbers path this load took (Solo Popo removes Nana: no hand-off).
    if with_origin(origin, |s| s.ids.is(C::KindPopo, raw.kind)).unwrap_or(false) {
        state_diag!("[TrainingRooms] state popo entry={} nana_removed={}", raw.entry, nana_removed(raw.entry));
    }
    apply_damage_preset(origin, raw.accessor, raw.kind, raw.role, done.damage);
    if done.reset_sound {
        if !origin_live(origin) { return; }
        n::play_se_no3d(accessor, hash40("se_system_position_reset"));
    }
    // Charges (SPEC-state-02): only when the saved kind equals the current kind (the machine checked).
    if let Some(saved) = &done.charge {
        if let Some(ids) = with_origin(origin, |s| s.ids.clone()) {
            let plan = charge::plan_write(&ids, raw.kind, saved);
            if !origin_live(origin) { return; }
            state_effects::run_charge(origin, accessor, raw.fighter, raw.entry, &ids, &plan);
        }
    }
    // Steve's materials and tools (SPEC-state-05 §5.4), only for Steve.
    if let Some(steve) = &done.steve {
        if let Some(ids) = with_origin(origin, |s| s.ids.clone()) {
            if ids.is(C::KindSteve, raw.kind) {
                if !origin_live(origin) { return; }
                state_restore::steve_write(origin, accessor, &ids, steve);
            }
        }
    }
    // The player's held-item snapshot (SPEC-state-04 §5.1): the player record only, never Nana.
    if let Some(item) = &done.item {
        if !origin_live(origin) { return; }
        crate::runtime::features::item_bridge::restore(origin, accessor, item);
    }
    // Pokemon Trainer (SPEC-state-05 §5.1 step 4): the trainer may switch again.
    if done.pokemon_switch {
        if !origin_live(origin) { return; }
        state_restore::pt_raise_switch(raw.actor(origin), &pt_ids());
    }
    // Kirby (§5.2 step 2): the saved hat comes back when the opponent is the fighter it came from.
    if let Some(saved) = &done.charge {
        if let (Some(copied), Some(true)) = (saved.int_z, saved.has_charge) {
            if with_origin(origin, |s| s.ids.is(C::KindKirby, raw.kind)).unwrap_or(false) {
                kirby_copy(origin, accessor, raw.role, copied);
            }
        }
    }
    state_diag!(
        "[TrainingRooms] state done damage={:?} item={} charge={} steve={} next={}",
        done.damage,
        done.item.is_some(),
        done.charge.is_some(),
        done.steve.is_some(),
        done.next.name()
    );
}

/// The role's damage preset, unless the running drill sets that role's damage itself.
fn selected_damage_preset(kind: i32, role: Role) -> Option<Preset> {
    let slot = damage_preset_cells(kind).filter(|_| !super::practice::sets_damage(role == Role::Cpu))?;
    let live = crate::runtime::published::live()?;
    let code = live.states.buffs.cells[role.index()][slot];
    match (slot, code) {
        (21, 1) => Some(Preset::TerryOff),
        (21, 2) => Some(Preset::TerryActive),
        (22, 1) => Some(Preset::AuraMinimum),
        (22, 2) => Some(Preset::AuraNormal),
        (22, 3) => Some(Preset::AuraMaximum),
        _ => None,
    }
}

/// Use the restore's planned percent, or compare against the live percent after a drill or native reset.
unsafe fn apply_damage_preset(origin: scene::Session, accessor: usize, kind: i32, role: Role, base: Option<f32>) {
    if !origin_live(origin) { return; }
    let adjustment = selected_damage_preset(kind, role).map(|preset| {
        let before = base.unwrap_or_else(|| natives::damage(accessor, 0));
        let target = origin_live(origin).then(|| state_effects::damage_preset(accessor, preset)).flatten();
        let outcome = buff_damage::adjust(Some(preset), before, target);
        (preset, outcome)
    });
    let outcome = adjustment.map_or(buff_damage::Outcome::Unchanged, |(_, outcome)| outcome);
    if let Some(write) = outcome.damage_write(base) {
        if !origin_live(origin) { return; }
        write.apply(|| n::second_damage_lock(accessor), |target| state_effects::set_damage(origin, accessor, target));
    }
    // A running drill keeps the notice box for its own lines: a preset notice would only show after Stop.
    if let Some((preset, outcome)) = adjustment.filter(|_| super::practice::active().is_none()) {
        super::notices::damage_preset(role == Role::Cpu, preset, outcome);
    }
}

/// `WorkModule` reads for the charge table.
struct Fields<'a>(usize, &'a Table, &'a dyn Fn() -> bool);

impl charge::Work for Fields<'_> {
    fn olimar_line(&self) -> charge::Line {
        // SAFETY: only used from the frame step with a live fighter's accessor.
        unsafe { state_restore::olimar_line(self.0, self.1, self.2) }
    }
    fn get_int(&self, id: i32) -> i32 {
        // SAFETY: only used from the frame step with a live fighter's accessor.
        if !(self.2)() { return 0; }
        unsafe { natives::get_int(self.0, id) }
    }
    fn get_float(&self, id: i32) -> f32 {
        if !(self.2)() { return 0.0; }
        unsafe { natives::get_float(self.0, id) }
    }
    fn get_flag(&self, id: i32) -> bool {
        if !(self.2)() { return false; }
        unsafe { natives::is_flag(self.0, id) }
    }
}

/// The game constants of the Pokemon Trainer rules, as `state_restore` takes them.
fn pt_ids() -> state_restore::PtIds {
    state_restore::PtIds {
        link: konst(C::LinkNoPtrainer),
        enable_flag: konst(C::PtFlagEnableChange),
        mball: konst(C::PtArticleMball),
        all_target: konst(C::ArticleAllTarget),
        run: konst(C::PtStatusRun),
        ground: konst(C::SituationGround),
        air: konst(C::SituationAir),
    }
}

/// A feature's wait (SPEC-state-01 §5.4): `ApplyBuff` runs the buff step, `WaitForPokemonSwitch` the
/// trainer's five frames (SPEC-state-05 §5.1 step 5), `WaitForCopyAbility` ends whenever Kirby's copy-start
/// flag is clear (the copy hook consumes it and writes the charge, §5.2 steps 4 and 5).
unsafe fn run_wait(origin: scene::Session, raw: &Raw, marker: Marker) {
    if !origin_live(origin) { return; }
    let role = raw.role;
    match marker {
        Marker::ApplyBuff => apply_buff(origin, raw, role),
        Marker::WaitForPokemonSwitch => pt_wait(origin, raw, role),
        Marker::WaitForCopyAbility => {
            let flag = konst(C::KirbyFlagCopyOnStart);
            if flag == UNRESOLVED || !natives::is_flag(raw.accessor, flag) {
                with_origin(origin, |s| s.machine.finish_wait(role));
            }
        }
        _ => _ = with_origin(origin, |s| s.machine.finish_wait(role)),
    }
}

/// One `WaitForPokemonSwitch` frame for the Pokemon of `raw`.
unsafe fn pt_wait(origin: scene::Session, raw: &Raw, role: Role) {
    if !origin_live(origin) { return; }
    let ids = pt_ids();
    let owner = raw.actor(origin);
    let Some(trainer) = state_restore::trainer_of(owner, ids.link) else {
        if !owner.live() { return; }
        // No trainer to wait for (the trainer left, or the link did not resolve): the switch is over.
        with_origin(origin, |s| {
            s.pt_wait[role.index()].clear();
            s.machine.finish_wait(role);
        });
        return;
    };
    let live = || owner.live() && trainer.live();
    let Some(status) = crate::model::state::read_while_current(&live, || natives::status_kind(trainer.accessor)) else { return; };
    let Some(situation) = crate::model::state::read_while_current(&live, || natives::situation_kind(trainer.accessor)) else { return; };
    let (in_run, airborne) = (status == ids.run, situation == ids.air);
    let Some(out) = with_origin(origin, |s| s.pt_wait[role.index()].step(in_run, airborne)) else { return };
    if !origin_live(origin) { return; }
    state_restore::pt_apply(trainer, &ids, &out);
    if out.done {
        with_origin(origin, |s| s.machine.finish_wait(role));
        state_diag!("[TrainingRooms] state pt_switch_done entry={} grounded={}", raw.entry, out.ground_and_run);
    }
}

/// Kirby's hat (SPEC-state-05 §5.2 step 2): give the copy routine the opponent's entry id and the saved kind
/// when the opponent is the fighter the hat came from, or in its family. While the roster cycle runs, the hat engine takes the
/// restore instead (step 6: it services the hat asynchronously from its own sources, does not need the opponent in the match and
/// waits for this load to finish, `kirby_hats::on_frame`).
unsafe fn kirby_copy(origin: scene::Session, accessor: usize, role: Role, copied: i32) {
    if !origin_live(origin) { return; }
    if let Some(kind) = u32::try_from(copied).ok().filter(|_| crate::runtime::roster::running()) {
        crate::runtime::roster::kirby_hats::restore(origin, accessor as *mut smash::app::BattleObjectModuleAccessor, kind);
        return;
    }
    let opponent = 1 - role.index();
    let opponent_accessor = FIGHTER_ACC[opponent].load(Ordering::Acquire);
    if opponent_accessor == 0 {
        return;
    }
    let opponent_entry = FIGHTER_ENTRY[opponent].load(Ordering::Acquire);
    let Some((opponent_kind, kinds)) = with_origin(origin, |s| (s.last_kinds[opponent], kirby_kinds(&s.ids))) else { return };
    let trainer_valid = opponent_kind == kinds.none && crate::model::state::read_while_current(&|| origin_live(origin), || super::recorder::body_of(opponent_entry))
        .flatten().filter(|b| b.accessor == opponent_accessor).is_some_and(|b| {
            let actor = super::placement::Actor { origin, accessor: b.accessor, object: b.object_id };
            state_restore::trainer_of(actor, konst(C::LinkNoPtrainer)).is_some()
        });
    let accepted = pokemon::kirby_accepts(copied, opponent_kind, trainer_valid, &kinds);
    state_diag!("[TrainingRooms] state kirby_copy copied={} opponent_kind={} entry={} accepted={}", copied, opponent_kind, opponent_entry, accepted);
    if accepted {
        if !origin_live(origin) { return; }
        n::kirby_copy_setup(accessor, opponent_entry, copied);
    }
}

fn kirby_kinds(ids: &Table) -> KirbyKinds {
    KirbyKinds {
        pokemon: pokemon_kinds(ids),
        pyra: ids.get(C::KindPyra),
        mythra: ids.get(C::KindMythra),
        none: -1,
    }
}

fn pokemon_kinds(ids: &Table) -> Kinds {
    Kinds { squirtle: ids.get(C::KindPokemonSquirtle), ivysaur: ids.get(C::KindPokemonIvysaur), charizard: ids.get(C::KindPokemonCharizard) }
}

/// One `ApplyBuff` frame for the fighter of `raw` (SPEC-state-03 §5).
unsafe fn apply_buff(origin: scene::Session, raw: &Raw, role: Role) {
    if !origin_live(origin) { return; }
    let actor = raw.actor(origin);
    let live = || actor.live();
    use crate::model::state::read_while_current;
    if !live() { return; }
    let accessor = raw.accessor;
    // Facts first, with no lock held.
    let ids = with_origin(origin, |s| s.ids.clone());
    let Some(ids) = ids else { return };
    let Some(kind) = BuffKind::of(raw.kind) else {
        with_origin(origin, |s| s.machine.finish_wait(role));
        return;
    };
    if damage_preset_cells(raw.kind).is_some() {
        apply_damage_preset(origin, raw.accessor, raw.kind, role, None);
        with_origin(origin, |state| {
            state.machine.finish_wait(role);
            publish_buff_hold(origin, state.machine.buff_hold());
        });
        return;
    }
    // Olimar's line; the partner body the step writes to: Luma (and where it is) or Nana.
    let (mut pikmin, mut body, mut luma) = (charge::Line::default(), None, Luma::Gone);
    let doyle_exists = kind == BuffKind::Joker && ids.resolved(C::JokerDoyleExists) && natives::is_flag(accessor, ids.get(C::JokerDoyleExists));
    match kind {
        BuffKind::Joker if doyle_exists => body = state_effects::live_article(actor, &ids, C::ArticleJokerDoyle, C::KindJokerDoyle),
        BuffKind::Olimar => pikmin = state_restore::olimar_line(accessor, &ids, &live),
        BuffKind::Rosalina => (body, luma) = state_effects::luma(actor, &ids),
        BuffKind::IceClimbers => body = state_effects::nana(actor, &ids),
        _ => {}
    }
    let is = |c: C, status: i32| ids.is(c, status);
    if !live() { return; }
    let doyle_life = if let Some(doyle) = body.filter(|_| kind == BuffKind::Joker && ids.resolved(C::DoyleLife)) {
        let current = || live() && doyle.live();
        let private = hash40("param_private");
        let Some(base) = read_while_current(&current, || n::get_param_int(accessor, private, 0xb27aed961)) else { return; };
        let Some(scale) = read_while_current(&current, || natives::get_param_float(accessor, private, 0x16b1b2ebcd)) else { return; };
        let Some(life) = read_while_current(&current, || natives::get_float(doyle.accessor, ids.get(C::DoyleLife))) else { return; };
        Some((life, crate::model::state::buff::doyle_max_life(base, scale)))
    } else { None };
    let facts = BuffFacts {
        doyle_exists, doyle_life,
        hero_cast_now: is(C::HeroStatusSpecialLwStart, raw.status),
        hero_cast_before: is(C::HeroStatusSpecialLwStart, raw.prev_status),
        shulk_action_now: is(C::ShulkStatusAction, raw.status),
        shulk_action_before: is(C::ShulkStatusAction, raw.prev_status),
        wii_success_now: is(C::WiiFitStatusSuccess, raw.status),
        wii_success_before: is(C::WiiFitStatusSuccess, raw.prev_status),
        wii_effective_frames: if kind == BuffKind::WiiFit && ids.resolved(C::WiiFitEffectiveFrame) {
            natives::get_int(accessor, ids.get(C::WiiFitEffectiveFrame))
        } else {
            0
        },
        mac_meter_max: if kind == BuffKind::LittleMac && ids.resolved(C::LittleMacMax) { natives::get_float(accessor, ids.get(C::LittleMacMax)) } else { 0.0 },
        wing_activated: kind == BuffKind::Sephiroth && ids.resolved(C::SephirothOneWinged) && natives::is_flag(accessor, ids.get(C::SephirothOneWinged)),
        pikmin,
        luma,
        weapon_in_use: match kind {
            BuffKind::Steve => ids.resolved(C::SteveHeldTool) && natives::get_int(accessor, ids.get(C::SteveHeldTool)) != -1,
            // FIGHTER_TANTAN_GENERATE_ARTICLE_SPIRALRIGHT, generated for the extended right ARM.
            BuffKind::MinMin => n::article_is_exist(accessor, 1),
            _ => false,
        },
    };
    if !live() || body.is_some_and(|partner| !partner.live()) { return; }
    let Some((out, first)) = with_origin(origin, |state| {
        let slot = role.index();
        let first = state.buff_actor[slot].replace(raw.object_id).is_none();
        let cells = state.settings.buffs.cells[slot];
        let out = state.buff[slot].step(kind, &cells, &facts, &mut state.rng);
        BUFF_ACC[slot].store(if out.buffing { accessor } else { 0 }, Ordering::Release);
        BUFF_WIIFIT[slot].store(out.buffing && kind == BuffKind::WiiFit, Ordering::Release);
        (out, first)
    }) else { return };
    if first {
        state_diag!("[TrainingRooms] state buff_begin entry={} kind={:?}", raw.entry, kind);
    }
    if !origin_live(origin) { return; }
    wing::update(origin, raw, out.wing_flags_on, out.wing_flags_off);
    state_effects::run_buff(origin, accessor, raw.fighter, body, raw.entry, &ids, &out);
    if !origin_live(origin) { return; }
    #[cfg(feature = "diag")]
    {
        let rebuild = out.plan.iter().any(|step| matches!(step, charge::Step::OlimarLine(_)));
        if out.luma_wait.is_some() || out.luma_away || out.pikmin.is_some() || rebuild {
            state_diag!("[TrainingRooms] state buff_write entry={} luma={luma:?} wait={:?} away={} pikmin={:?} rebuild={rebuild}",
                raw.entry, out.luma_wait, out.luma_away, out.pikmin);
        }
    }
    // Diag: each field the resource plan wrote, read back from the game on the same frame.
    #[cfg(feature = "diag")]
    for step in out.plan.iter() {
        let (c, float) = match step {
            charge::Step::SetInt(c, _) => (c, false),
            charge::Step::SetFloat(c, _) => (c, true),
            charge::Step::Ink(_) => (C::InklingInk, true),
            charge::Step::PunchKind(_) => (C::MinMinPunchKindR, false),
            charge::Step::Steve(_) => {
                diagnostic(format_args!("[TrainingRooms] state buff_read entry={} {:?}", raw.entry, state_restore::steve_read(accessor, &ids, &|| origin_live(origin))));
                continue;
            }
            _ => continue,
        };
        if ids.resolved(c) {
            let value = if float { charge::Work::get_float(&Fields(accessor, &ids, &|| origin_live(origin)), ids.get(c)) } else { natives::get_int(accessor, ids.get(c)) as f32 };
            diagnostic(format_args!("[TrainingRooms] state buff_read entry={} {c:?}={value}", raw.entry));
        }
    }
    if out.done {
        with_origin(origin, |state| {
            state.buff_actor[role.index()] = None;
            state.machine.finish_wait(role);
            publish_buff_hold(origin, state.machine.buff_hold());
        });
        state_diag!("[TrainingRooms] state buff_done entry={} kind={:?}", raw.entry, kind);
    }
}

/// The fighter's module accessor its last frame ran with (0 before one ran, and after a scene departure or hot swap,
/// `cancel_pending`). Game thread only.
pub fn fighter_accessor(slot: usize) -> usize {
    FIGHTER_ACC.get(slot).map_or(0, |cell| cell.load(Ordering::Acquire))
}

/// Read the stock colour from the currently active fighter's checked accessor.
pub(crate) unsafe fn body_costume(kind: u32, accessor: usize) -> Option<u8> {
    use crate::engine::swap::trio::TrioFighter;
    if !TrioFighter::supports_form(kind) || accessor == 0 { return None; }
    let field = super::cpu::konst(CpuId::WorkIntColor);
    if field == UNRESOLVED { return None; }
    u8::try_from(natives::get_int(accessor, field)).ok().filter(|costume| *costume < 8)
}

/// Read value-only fighter state without changing a numbered slot, requesting
/// persistence or emitting the Save effect. All native calls stay outside locks.
unsafe fn read_record(origin: scene::Session, raw: &Raw) -> Option<SavedState> {
    use crate::model::state::read_while_current;
    let actor = super::placement::Actor { origin, accessor: raw.accessor, object: raw.object_id };
    let live = || actor.live();
    let role = raw.role;
    let accessor = raw.accessor;
    let ids = with_origin(origin, |s| s.ids.clone());
    let (charge, copy_charge) = if let Some(ids) = ids
        .as_ref() {
            let fields = Fields(accessor, ids, &live);
            if ids.is(C::KindKirby, raw.kind) {
                // §5.2 step 1: the copy flag and the copied fighter's kind, then its charge values; the
                // copied fighter's own flag goes to `copy_charge`.
                let has_copy = read_while_current(&live, || natives::is_flag(accessor, ids.get(C::KirbyFlagCopy)))?;
                let copied = read_while_current(&live, || natives::get_int(accessor, ids.get(C::KirbyIntCopyChara)))?;
                charge::read_kirby(ids, has_copy, copied, &fields)
            } else {
                (charge::read(ids, raw.kind, &fields), None)
            }
        } else { Default::default() };
    let state = SavedState {
        x: read_while_current(&live, || natives::pos_x(accessor))?,
        y: read_while_current(&live, || natives::pos_y(accessor))?,
        percent: read_while_current(&live, || natives::damage(accessor, 0))?,
        lr: read_while_current(&live, || natives::lr(accessor))?,
        situation_kind: raw.situation,
        start_state: crate::model::state::record::StartState::Standard,
        marker: Marker::NoAction,
        fighter_kind: raw.kind,
        costume: read_while_current(&live, || body_costume(raw.kind as u32, accessor))?,
        charge,
        copy_charge,
        steve: ids.as_ref().filter(|ids| ids.is(C::KindSteve, raw.kind)).and_then(|ids| state_restore::steve_read(accessor, ids, &live)),
        // The player's held item (the CPU stores none).
        held_item: (role == Role::Player).then(|| crate::runtime::features::item_bridge::snapshot(accessor, &live)),
        saved_stage: Some(read_while_current(&live, || natives::stage_id())?),
        mii: None,
    };
    live().then_some(state)
}

/// The Save step (§5.5 step 2): read the values, store them, write the file when both are done.
unsafe fn capture(origin: scene::Session, raw: &Raw, nana: bool, slot: usize, ticket: u64) {
    if nana || scene::receipt() != Some(origin) { return; }
    let role = raw.role;
    let accessor = raw.accessor;
    let Some(state) = read_record(origin, raw) else { return };
    // Capture only the settled, exact value belonging to this loaded role.
    // JSON conversion belongs to the writer, never to this hook. A not-yet-ready
    // Mii remains explicitly absent (Setup Save refuses it until saved again).
    let mii = (crate::runtime::roster::running() && crate::model::state::setup::MII_KINDS.contains(&raw.kind))
        .then(|| crate::runtime::roster::character_roster::current_mii_configuration(role.index()))
        .flatten()
        .filter(|value| value.canonical().class as i32 == raw.kind);
    if scene::receipt() != Some(origin) { return; }
    let write = with(|s| {
        if !PRACTICE.owns(origin) { return false; }
        let Some(pair) = s.captures[slot].give(ticket, role, (state, mii)) else { return false };
        // Queue the complete pair as one publication. A full writer mailbox
        // leaves both the live slot and its last saved file intact.
        if !hand_to_writer(slot, s.capture_targets[slot], &pair) { return false; }
        for (role, (record, identity)) in [Role::Player, Role::Cpu].into_iter().zip(pair) {
            s.saved_miis[role.index()][slot] = identity;
            s.machine.capture(role, slot, record);
        }
        true
    }).unwrap_or(false);
    // The save flash.
    let attributes = with(|s| {
        [C::EffectNoJointScale, C::EffectFollow, C::EffectConcludeStatus]
            .iter()
            .fold(0u32, |mask, c| mask | s.ids.get(*c) as u32)
    })
    .unwrap_or(0);
    if scene::receipt() == Some(origin) { natives::req_on_joint(accessor, hash40("sys_deku_flash"), hash40("top"), 0.25, attributes); }
    if write {
        DIRTY.store(true, Ordering::Release);
        state_diag!("[TrainingRooms] state saved slot={} entry={} (file queued)", slot + 1, raw.entry);
    }
}

/// The per-frame wrapper's one call (`cpu::on_frame`): constants first, then the fighter.
pub fn frame(fighter: usize, origin: Option<scene::Session>) {
    if !ACTIVE.load(Ordering::Acquire) { return; }
    let Some(origin) = origin.filter(|&owner| origin_live(owner)) else { return; };
    if !ensure_consts() { return; }
    adopt_reload(origin);
    // The previous frames' captures are with the writer now: the Save is in flight while a marker is left.
    if SAVE_IN_FLIGHT.load(Ordering::Relaxed) && SAVE_REQUEST.peek(&PRACTICE).is_none() {
        with_origin(origin, |s| SAVE_IN_FLIGHT.store(s.machine.save_marked(), Ordering::Release));
    }
    // SAFETY: `fighter` is the object the game passed to its on-frame function.
    unsafe { on_fighter_frame(fighter, origin) };
}

// ---- the hooks of SPEC-state-01 §4.1 ----------------------------------------------------------------

fn param_of(kind: u64, name: u64) -> Option<DeathParam> {
    let h = |i: usize| HASHES[i].load(Ordering::Acquire);
    if kind == h(H_COMMON) {
        return Some(match name {
            n if n == h(H_DEAD_REBIRTH_WAIT) => DeathParam::DeadRebirthWaitFrame,
            n if n == h(H_REBIRTH_MOVE) => DeathParam::RebirthMoveFrame,
            n if n == h(H_REBIRTH_WAIT) => DeathParam::RebirthWaitFrame,
            n if n == h(H_REBIRTH_INVINCIBLE) => DeathParam::RebirthInvincibleFrame,
            n if n == h(H_REBIRTH_INVINCIBLE_ADD) => DeathParam::RebirthInvincibleAddFrame,
            n if n == h(H_REBIRTH_MOVE_TRAINER) => DeathParam::RebirthMoveFrameTrainer,
            _ => return None,
        });
    }
    if kind == h(H_PARAM_MBALL) && name == h(H_CHANGE_FLY) {
        return Some(DeathParam::ChangeFlyFrame);
    }
    None
}

/// `WorkModule::get_param_int`: the respawn parameters of a death.
#[skyline::hook(offset = s::STATE_GET_PARAM_INT_OFFSET)]
pub unsafe fn state_get_param_int_hook(accessor: usize, kind: u64, name: u64) -> i32 {
    let _scope = HookScope::enter();
    bump(counts_index::PARAM);
    let live = scene::receipt().filter(|&owner| origin_live(owner));
    if let Some((origin, param)) = live.zip(param_of(kind, name)) {
        if let Some(value) = hooks::param_override(param, &hook_settings(), LOADING.load(Ordering::Acquire), true) {
            if param == DeathParam::DeadRebirthWaitFrame {
                // The jostle and Shulk cleanups that ride on this override (SPEC-state-01 §4).
                let jostle = konst(C::WorkIntJostle);
                if jostle != UNRESOLVED && origin_live(origin) && natives::get_int(accessor, jostle) > 1
                    && origin_live(origin) {
                    natives::set_int(accessor, 1, jostle);
                }
                let flash = konst(C::WorkIntShulkFlash);
                if flash != UNRESOLVED && origin_live(origin) {
                    natives::set_int(accessor, 0, flash);
                    if origin_live(origin) { n::effect_remove_common(accessor, hash40("monad_arts_damage_buster")); }
                    if origin_live(origin) { n::effect_remove_common(accessor, hash40("monad_arts_damage_smash")); }
                }
            }
            if origin_live(origin) { return value; }
        }
    }
    call_original!(accessor, kind, name)
}

/// `sv_fighter_util::set_dead_rumble`: no death rumble in Training.
#[skyline::hook(offset = s::STATE_SET_DEAD_RUMBLE_OFFSET)]
pub unsafe fn state_set_dead_rumble_hook(lua_state: usize) -> u64 {
    let _scope = HookScope::enter();
    bump(counts_index::RUMBLE);
    if (ENABLE.load(Ordering::Acquire) || TEMPORARY.load(Ordering::Acquire)) && scene::is_training() {
        return 0;
    }
    call_original!(lua_state)
}

/// `CameraModule::req_quake`: no quake while killing.
#[skyline::hook(offset = s::STATE_REQ_QUAKE_OFFSET)]
pub unsafe fn state_req_quake_hook(accessor: usize, kind: i32) -> u64 {
    let _scope = HookScope::enter();
    bump(counts_index::QUAKE);
    let none = konst(C::QuakeKindNone);
    if none != UNRESOLVED && hooks::quake_suppressed(KILLING.load(Ordering::Acquire)) && scene::is_training() {
        return call_original!(accessor, none);
    }
    call_original!(accessor, kind)
}

/// `SoundModule::play_se`: `se_silent` while killing.
#[skyline::hook(offset = s::STATE_PLAY_SE_OFFSET)]
pub unsafe fn state_play_se_hook(accessor: usize, hash: u64, a: bool, b: bool, c: bool, d: bool, kind: u32) -> u64 {
    let _scope = HookScope::enter();
    bump(counts_index::SOUND);
    if hooks::sound_silenced(KILLING.load(Ordering::Acquire)) && scene::is_training() {
        return call_original!(accessor, HASHES[H_SE_SILENT].load(Ordering::Acquire), a, b, c, d, kind);
    }
    call_original!(accessor, hash, a, b, c, d, kind)
}

/// `EffectModule::req`: size 0 while a load is in progress (throw explosions, the Ice Climbers' squall).
#[skyline::hook(offset = s::STATE_EFFECT_REQ_OFFSET)]
pub unsafe fn state_effect_req_hook(
    accessor: usize,
    effect: u64,
    pos: *const n::Vector3f,
    rot: *const n::Vector3f,
    size: f32,
    a: u32,
    b: i32,
    c: bool,
    d: i32,
) -> u64 {
    let _scope = HookScope::enter();
    bump(counts_index::EFFECT);
    // The Pokemon Trainer switch effects first (SPEC-state-05 §4.1), then the load rule.
    if switch_effect_hidden(accessor, effect) {
        return call_original!(accessor, effect, pos, rot, 0.0, a, b, c, d);
    }
    // A buffing fighter keeps its visuals (SPEC-state-03 §5.2).
    if hooks::effect_hidden(LOADING.load(Ordering::Acquire), fighter_buffing(accessor)) && scene::is_training() {
        return call_original!(accessor, effect, pos, rot, 0.0, a, b, c, d);
    }
    call_original!(accessor, effect, pos, rot, size, a, b, c, d)
}

/// Whether a request is one of the trainer's switch effects on a trainer-family object, to be made size 0.
/// The effect hash is compared first (two compares), the object's kind only for those effects.
unsafe fn switch_effect_hidden(accessor: usize, effect: u64) -> bool {
    let class = if effect == HASHES[H_FLYING_PLATE].load(Ordering::Acquire) {
        SwitchEffect::FlyingPlate
    } else if effect == HASHES[H_CHANGE_LIGHT].load(Ordering::Acquire) || effect == pokemon::CHANGE_LIGHT_RAW {
        SwitchEffect::ChangeLight
    } else {
        return false;
    };
    if !pokemon::switch_effect_hidden(class, LOADING.load(Ordering::Acquire)) { return false; }
    let Some(origin) = scene::receipt().filter(|&owner| origin_live(owner)) else { return false; };
    let kind = n::object_kind(accessor);
    let hidden = kind == -1 || [C::KindPokemonSquirtle, C::KindPokemonIvysaur, C::KindPokemonCharizard, C::WeaponPtrainer, C::WeaponMball].iter().any(|k| konst(*k) == kind);
    if hidden {
        bump(counts_index::SWITCH_FX);
    }
    state_diag!("[TrainingRooms] state switch_fx effect={:#x} class={:?} object_kind={} hidden={}", effect, class, kind, hidden);
    hidden && origin_live(origin)
}

/// `EffectModule::req_on_joint`: the trainer-switch size rule only (SPEC-state-05 §4.1).
#[skyline::hook(offset = s::STATE_EFFECT_REQ_ON_JOINT_HOOK_OFFSET)]
pub unsafe fn state_effect_req_on_joint_hook(
    accessor: usize,
    effect: u64,
    joint: u64,
    pos: *const [f32; 3],
    rot: *const [f32; 3],
    size: f32,
    pos_rand: *const [f32; 3],
    rot_rand: *const [f32; 3],
    a: bool,
    b: u32,
    c: i32,
    d: i32,
) -> u64 {
    let _scope = HookScope::enter();
    bump(counts_index::EFFECT);
    if switch_effect_hidden(accessor, effect) {
        return call_original!(accessor, effect, joint, pos, rot, 0.0, pos_rand, rot_rand, a, b, c, d);
    }
    call_original!(accessor, effect, joint, pos, rot, size, pos_rand, rot_rand, a, b, c, d)
}

/// `EffectModule::req_follow`: `sys_score_aura` at size 0 while a load is in progress.
#[skyline::hook(offset = s::STATE_EFFECT_REQ_FOLLOW_OFFSET)]
pub unsafe fn state_effect_req_follow_hook(
    accessor: usize,
    effect: u64,
    joint: u64,
    pos: *const n::Vector3f,
    rot: *const n::Vector3f,
    size: f32,
    a: bool,
    b: u32,
    c: i32,
    d: i32,
    e: i32,
    f: i32,
    g: bool,
    h: bool,
) -> u64 {
    let _scope = HookScope::enter();
    bump(counts_index::FOLLOW);
    if effect == SCORE_AURA.load(Ordering::Acquire) && hooks::score_aura_hidden(LOADING.load(Ordering::Acquire)) && scene::is_training() {
        return call_original!(accessor, effect, joint, pos, rot, 0.0, a, b, c, d, e, f, g, h);
    }
    call_original!(accessor, effect, joint, pos, rot, size, a, b, c, d, e, f, g, h)
}

/// The stage's "can star KO" query: false in Training, so a death is followed by the respawn at once.
#[skyline::hook(offset = s::STATE_NO_STAR_KO_OFFSET)]
pub unsafe fn state_no_star_ko_hook(a0: usize, a1: usize, a2: usize, a3: usize, a4: usize, a5: usize, a6: usize, a7: usize) -> u64 {
    let _scope = HookScope::enter();
    bump(counts_index::STAR_KO);
    if (ENABLE.load(Ordering::Acquire) || TEMPORARY.load(Ordering::Acquire)) && scene::is_training() {
        return 0;
    }
    call_original!(a0, a1, a2, a3, a4, a5, a6, a7)
}

// ---- the buff hooks (SPEC-state-03 §4) --------------------------------------------------------------

/// `FighterSpecializer_Jack::check_doyle_summon_dispatch`: no summon cutscene while buffing.
#[skyline::hook(offset = s::STATE_JOKER_SUMMON_OFFSET)]
pub unsafe fn state_joker_summon_hook(accessor: usize, a: bool, b: bool) -> u32 {
    let _scope = HookScope::enter();
    let origin = scene::receipt();
    let result = call_original!(accessor, a, b);
    let Some(origin) = origin.filter(|&owner| origin_live(owner)) else { return result; };
    let summon = konst(C::JokerStatusSummon);
    if summon != UNRESOLVED && result == summon as u32 && fighter_buffing(accessor) {
        let status = natives::status_kind(accessor);
        if origin_live(origin) {
            return hooks::summon_reply(result, summon, true, status);
        }
    }
    result
}

/// The shared UI-update routine (entry data, value): a role's Little Mac KO meter reads its chosen value while that role loads or
/// buffs. The routine's own first words read the fighter entry id at `+0` and bound it below 8 (`ldr w8,[x0]; cmp w8,#8`,
/// guarded), so another role, a Natural one or a mirror's other Mac keeps the native value, and progression after is native.
#[skyline::hook(offset = s::STATE_MAC_METER_OFFSET)]
pub unsafe fn state_mac_meter_hook(entry: usize, value: i32) -> u64 {
    let _scope = HookScope::enter();
    let loading = LOADING.load(Ordering::Acquire);
    let role = (entry != 0 && (loading || any_buffing())).then(|| role_of_entry((entry as *const i32).read())).flatten();
    let role = role.filter(|r| loading || BUFF_ACC[r.index()].load(Ordering::Acquire) != 0);
    let code = role.filter(|_| scene::is_training()).map_or(0, |r| MAC_KO[r.index()].load(Ordering::Acquire));
    if code != 0 {
        return call_original!(entry, i32::from(code) - 1);
    }
    call_original!(entry, value)
}

/// The damage module's add-damage routine (module, amount, kind): Wii Fit does not heal while buffing.
#[skyline::hook(offset = s::STATE_WIIFIT_HEAL_OFFSET)]
pub unsafe fn state_wiifit_heal_hook(module: usize, amount: f32, kind: i32) -> u64 {
    let _scope = HookScope::enter();
    if module != 0 && BUFF_WIIFIT.iter().any(|w| w.load(Ordering::Acquire)) {
        let accessor = ((module + 8) as *const usize).read();
        let wii_buffing = BUFF_ACC.iter().zip(BUFF_WIIFIT.iter()).any(|(a, w)| w.load(Ordering::Acquire) && a.load(Ordering::Acquire) == accessor);
        if wii_buffing && scene::is_training() {
            return call_original!(module, 0.0, kind);
        }
    }
    call_original!(module, amount, kind)
}

/// `EffectModule::req_screen`: Sephiroth's wing background is replaced by `bg` while he is buffed.
#[skyline::hook(offset = s::STATE_REQ_SCREEN_OFFSET)]
pub unsafe fn state_req_screen_hook(accessor: usize, hash: u64, a: bool, b: bool, c: bool) -> u64 {
    let _scope = HookScope::enter();
    const WING_BACKGROUND: u64 = 0x10DCB5700E;
    if hash == WING_BACKGROUND && fighter_buffing(accessor) && scene::is_training() {
        return call_original!(accessor, hash40("bg"), a, b, c);
    }
    call_original!(accessor, hash, a, b, c)
}

/// The fighter sound module's `play_se`: every sound is `se_silent` while a record is buffing. The hash is
/// the first argument after the module (the register order of the `lua_bind` thunk this one sits under).
#[skyline::hook(offset = s::STATE_FIGHTER_PLAY_SE_OFFSET)]
pub unsafe fn state_fighter_play_se_hook(a0: usize, a1: u64, a2: usize, a3: usize, a4: usize, a5: usize, a6: usize, a7: usize) -> u64 {
    let _scope = HookScope::enter();
    bump(counts_index::SOUND);
    if let Some(origin) = scene::receipt().filter(|&owner| origin_live(owner)) {
        if (any_buffing() || fighter_sound_silenced(a0, a1)) && origin_live(origin) {
            return call_original!(a0, HASHES[H_SE_SILENT].load(Ordering::Acquire), a2, a3, a4, a5, a6, a7);
        }
    }
    call_original!(a0, a1, a2, a3, a4, a5, a6, a7)
}

/// The Pokemon Trainer, Kirby and Sora sound silences (SPEC-state-05 §4.1). The hash is classified first
/// (a few compares); the object's status is read only for the two status-dependent sounds while loading.
unsafe fn fighter_sound_silenced(module: usize, hash: u64) -> bool {
    let sound = if hash == HASHES[H_SE_CHANGE_APPEAR].load(Ordering::Acquire)
        || hash == HASHES[H_SE_BALL_OPEN].load(Ordering::Acquire)
        || hash == HASHES[H_SE_BALL_SWING].load(Ordering::Acquire)
    {
        Sound::TrainerSwitch
    } else if pokemon::KIRBY_COPY_SE.contains(&hash) {
        Sound::KirbyCopy
    } else if hash == pokemon::SORA_SPELL_SE {
        Sound::SoraSpell
    } else {
        return false;
    };
    let loading = LOADING.load(Ordering::Acquire);
    if !loading {
        return false;
    }
    // The sound module's owner accessor is the pointer at `+8`, as for the damage module.
    let owner = if module == 0 { 0 } else { ((module + 8) as *const usize).read() };
    let status = if owner == 0 { UNRESOLVED } else { natives::status_kind(owner) };
    let (drinking, above) = match sound {
        Sound::KirbyCopy => (status == konst(C::KirbyStatusDrink), false),
        Sound::SoraSpell => {
            let n1 = konst(C::TrailStatusSpecialN1);
            (false, n1 != UNRESOLVED && status != UNRESOLVED && status >= n1)
        }
        _ => (false, false),
    };
    let silenced = pokemon::sound_silenced(sound, loading, drinking, above);
    bump(if silenced { counts_index::SE_SILENCED } else { counts_index::SE_PASSED });
    state_diag!("[TrainingRooms] state se hash={:#x} sound={:?} status={} silenced={}", hash, sound, status, silenced);
    silenced
}

// ---- Pokemon Trainer decide and Kirby copy (SPEC-state-05 §5.1 step 3, §5.2 step 4) ----------------------

/// The inline hook at the store of the game's chosen Pokemon index: while a load runs, `w8` becomes the
/// saved Pokemon's index (`x20 + 0x10` is the entry id; `x9` is the descriptor: count at `+0x14`, three
/// kinds at `+0x18`, `+0x1c`, `+0x20`). Anything that does not check out leaves the register alone.
#[skyline::hook(offset = s::STATE_POKEMON_DECIDE_OFFSET, inline)]
pub unsafe fn state_pokemon_decide_hook(ctx: &mut InlineCtx) {
    let _scope = HookScope::enter();
    let Some(origin) = scene::receipt().filter(|&owner| origin_live(owner)) else { return; };
    if !LOADING.load(Ordering::Acquire) { return; }
    let (entry_object, descriptor) = (ctx.registers[20].x() as usize, ctx.registers[9].x() as usize);
    if entry_object == 0 || descriptor == 0 || descriptor % 8 != 0 {
        return;
    }
    let entry = ((entry_object + 0x10) as *const i32).read();
    let Some(role) = role_of_entry(entry) else { return };
    let Some((saved, kinds)) = with_origin(origin, |s| {
        (s.machine.restoring_record(role, &s.settings).fighter_kind, pokemon_kinds(&s.ids))
    }) else {
        return;
    };
    let read = |offset: usize| ((descriptor + offset) as *const u32).read();
    let found = Descriptor { count: read(0x14), kinds: [read(0x18), read(0x1c), read(0x20)] };
    state_diag!("[TrainingRooms] state pt_decide entry={} saved={} descriptor={:?}", entry, saved, found);
    if let Some(index) = pokemon::decide_index(saved, Some(found), kinds) {
        bump(counts_index::DECIDE);
        if origin_live(origin) { ctx.registers[8].set_x(index as u64); }
    } else {
        state_diag!("[TrainingRooms] state pt_decide_rejected entry={} saved={}", entry, saved);
    }
}

/// Kirby's per-frame copy routine `(param, kirby fighter)`: while a load runs, whether the copy start flag
/// was set is remembered before the original (which clears it); if it was, the copied charge is written
/// from the record and the wait ends. Then, as the fork does (`src/training/character_specific/kirby.rs:37`),
/// the Kirby hats' step runs with this Kirby's own body, so each role's Kirby serves its own request.
#[skyline::hook(offset = s::STATE_KIRBY_OPFF_OFFSET)]
pub unsafe fn state_kirby_opff_hook(param: usize, fighter: usize) -> u64 {
    let _scope = HookScope::enter();
    let origin = scene::receipt().filter(|&owner| origin_live(owner));
    let body = if fighter != 0 && origin.is_some() {
        let accessor = ((fighter + FIGHTER_ACCESSOR_FIELD) as *const usize).read();
        (accessor != 0).then(|| (accessor, natives::battle_object_id(accessor)))
    } else {
        None
    };
    let started = body.is_some_and(|(accessor, _)| LOADING.load(Ordering::Acquire) && {
        let flag = konst(C::KirbyFlagCopyOnStart);
        flag != UNRESOLVED && natives::is_flag(accessor, flag)
    });
    let result = call_original!(param, fighter);
    let Some(origin) = origin.filter(|&owner| origin_live(owner)) else { return result; };
    let Some((accessor, object_id)) = body else { return result; };
    if ((fighter + FIGHTER_ACCESSOR_FIELD) as *const usize).read() != accessor
        || natives::battle_object_id(accessor) != object_id
    {
        return result;
    }
    if started {
        kirby_copy_started(origin, fighter);
    }
    if origin_live(origin) && KIRBY_HATS.load(Ordering::Acquire) {
        let _step = HookScope::enter_hook(crate::model::hook_stats::HookId::RosterKirby);
        crate::runtime::roster::kirby_hats::on_frame(accessor as *mut _);
    }
    result
}

/// The Kirby hats' step in `state_kirby_opff_hook` runs: boot set it when the roster cycle started and the hook
/// was installed for it (`state_boot::install`).
pub static KIRBY_HATS: AtomicBool = AtomicBool::new(false);

unsafe fn kirby_copy_started(origin: scene::Session, fighter: usize) {
    let entry = ((fighter + FIGHTER_ENTRY_FIELD) as *const i32).read();
    let accessor = ((fighter + FIGHTER_ACCESSOR_FIELD) as *const usize).read();
    let Some(role) = role_of_entry(entry) else { return };
    let Some((ids, plan)) = with_origin(origin, |s| {
        let record = s.machine.restoring_record(role, &s.settings);
        (s.ids.clone(), charge::plan_kirby(&s.ids, &record.charge, record.copy_charge.as_ref()))
    }) else {
        return;
    };
    if !origin_live(origin) { return; }
    state_effects::run_charge(origin, accessor, fighter, entry, &ids, &plan);
    bump(counts_index::COPY_HOOK);
    with_origin(origin, |s| s.machine.finish_wait(role));
    state_diag!("[TrainingRooms] state kirby_copy_started entry={} steps={}", entry, plan.iter().count());
}
// ---- the slot file ----------------------------------------------------------------------------------

fn save_path() -> Option<FixedPath<128>> {
    FixedPath::<128>::in_root(storage::file::SAVE_STATES)
}

/// Read the slot file (the boot calls this on a thread with an explicit stack). A missing or unusable
/// file gives the defaults; an unusable one is copied aside, never moved (review R1).
pub fn load_file() -> SaveFile {
    let Some(path) = save_path() else { return SaveFile::default() };
    let (file, outcome) = persist::load(Path::new(path.as_str()));
    match outcome {
        persist::Outcome::Read | persist::Outcome::Missing => {}
        persist::Outcome::Defaulted { why, kept } => {
            diagnostic(format_args!("[TrainingRooms] save_states.json unusable ({why:?}); defaults, copy kept={kept:?}"));
        }
        persist::Outcome::Unreadable => {
            diagnostic(format_args!("[TrainingRooms] save_states.json unreadable; defaults, file untouched"));
        }
    }
    file
}

/// The writer thread's own copy of the save file (stream/sync, lead decision (a)): the file boot loaded, plus every record a Save
/// captured, applied in capture order. Taken by boot and the writer thread only; the game's hooks never wait on it.
static WRITER_FILE: Mutex<Option<SaveFile>> = Mutex::new(None);
/// The writer is between taking the captures and finishing the file.
static WRITING: AtomicBool = AtomicBool::new(false);
/// A Save from its request until both bodies' captures are with the writer: set before the request is taken, cleared at
/// a later frame's start once no Save marker is left. With the handoff, `DIRTY` and `WRITING` it leaves no gap.
static SAVE_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

/// The bridge's fixture restore (state export): the slots of the file as restored on disk, built on the plugin thread; the
/// next practice frame swaps them in (`adopt_reload`, no allocation in the hook).
struct Reload {
    machine: Machine,
    saved_miis: [[Option<Configuration>; 5]; 2],
}
static RELOAD: Mutex<Option<Reload>> = Mutex::new(None);
static RELOAD_DUE: AtomicBool = AtomicBool::new(false);

/// Nothing accepted is still on its way to the slot file: no Save or Load waiting for its frame, no capture waiting for the
/// writer, the writer not writing, no restored file waiting for its frame.
pub fn settled() -> bool {
    SAVE_REQUEST.peek(&PRACTICE).is_none() && LOAD_REQUEST.peek(&PRACTICE).is_none()
        && [&SAVE_IN_FLIGHT, &DIRTY, &WRITING, &RELOAD_DUE].iter().all(|flag| !flag.load(Ordering::Acquire))
        && HANDOFF_STATE.iter().all(|cell| cell.load(Ordering::Acquire) == SLOT_EMPTY)
}

/// The slot file was restored on disk (plugin thread): the writer's copy and, at the next practice frame, the live slots
/// follow it, so a later Save can't write the session's captures back.
pub fn reload_from_disk() {
    let file = load_file();
    *WRITER_FILE.lock() = Some(file.clone());
    let saved_miis = setups::saved_identities(&file);
    let old = RELOAD.lock().replace(Reload { machine: Machine::new(file.into_game_records()), saved_miis });
    drop(old);
    RELOAD_DUE.store(true, Ordering::Release);
}

fn adopt_reload(origin: scene::Session) {
    if !RELOAD_DUE.load(Ordering::Relaxed) {
        return;
    }
    let Some(mut pending) = RELOAD.try_lock() else { return };
    let Some(reload) = pending.as_mut() else { return };
    let swapped = with_origin(origin, |s| {
        reload.machine.set_start_states(super::record_place::installed());
        drop_buffs(s);
        for capture in &mut s.captures { capture.begin(); }
        core::mem::swap(&mut s.machine, &mut reload.machine);
        publish_buff_hold(origin, false);
        core::mem::swap(&mut s.saved_miis, &mut reload.saved_miis);
    });
    if swapped.is_some() {
        RELOAD_DUE.store(false, Ordering::Release);
    }
}

const HANDOFF_SLOTS: usize = 4; // Eight fighter records, published two at a time.
const SLOT_EMPTY: u8 = 0;
const SLOT_WRITING: u8 = 1;
const SLOT_FULL: u8 = 2;
const SLOT_READING: u8 = 3;
struct CapturedPair {
    sequence: u64,
    slot: usize,
    target: BoundTarget,
    pair: [(SavedState, Option<Configuration>); 2],
}
type Captured = Option<CapturedPair>;
struct HandoffSlot(std::cell::UnsafeCell<Captured>);
// SAFETY: a slot's cell is touched only by the one thread that moved its state to SLOT_WRITING or SLOT_READING.
unsafe impl Sync for HandoffSlot {}
/// Captured records on their way to the writer: fixed slots claimed by compare-exchange (any game thread may capture), drained by
/// the writer; a sequence number keeps the capture order. A full mailbox drops the record and counts it.
static HANDOFF: [HandoffSlot; HANDOFF_SLOTS] = [const { HandoffSlot(std::cell::UnsafeCell::new(None)) }; HANDOFF_SLOTS];
static HANDOFF_STATE: [std::sync::atomic::AtomicU8; HANDOFF_SLOTS] = [const { std::sync::atomic::AtomicU8::new(SLOT_EMPTY) }; HANDOFF_SLOTS];
static HANDOFF_SEQ: AtomicU64 = AtomicU64::new(0);
static HANDOFF_DROPPED: AtomicU32 = AtomicU32::new(0);

/// A Save captured `state` for `role` in `slot` (game thread): the writer's copy follows. Never waits, no heap.
fn hand_to_writer(slot: usize, target: BoundTarget, pair: &[(SavedState, Option<Configuration>); 2]) -> bool {
    let seq = HANDOFF_SEQ.fetch_add(1, Ordering::AcqRel);
    for (i, cell) in HANDOFF_STATE.iter().enumerate() {
        if cell.compare_exchange(SLOT_EMPTY, SLOT_WRITING, Ordering::Acquire, Ordering::Relaxed).is_ok() {
            // SAFETY: the slot is ours between SLOT_WRITING and SLOT_FULL.
            unsafe { *HANDOFF[i].0.get() = Some(CapturedPair { sequence: seq, slot, target, pair: pair.clone() }) };
            cell.store(SLOT_FULL, Ordering::Release);
            return true;
        }
    }
    HANDOFF_DROPPED.fetch_add(1, Ordering::Relaxed);
    false
}

/// The writer applies the captured records to its copy, oldest first (as `Machine::capture` stores them).
fn take_captured(file: &mut SaveFile) {
    let mut binding = setups::take_writer_bind();
    let mut taken: [Captured; HANDOFF_SLOTS] = [const { None }; HANDOFF_SLOTS];
    for (i, cell) in HANDOFF_STATE.iter().enumerate() {
        if cell.compare_exchange(SLOT_FULL, SLOT_READING, Ordering::Acquire, Ordering::Relaxed).is_ok() {
            // SAFETY: the slot is ours between SLOT_READING and SLOT_EMPTY.
            taken[i] = unsafe { (*HANDOFF[i].0.get()).take() };
            cell.store(SLOT_EMPTY, Ordering::Release);
        }
    }
    taken.sort_by_key(|record| record.as_ref().map_or(u64::MAX, |record| record.sequence));
    let mut saved = None;
    // A setup bind applied in this batch, and whether it restored (A) or only bound (Y).
    let mut setup: Option<bool> = None;
    for CapturedPair { sequence, slot, target, pair } in taken.into_iter().flatten() {
        if binding.as_ref().is_some_and(|job| job.sequence() < sequence) {
            let job = binding.take().unwrap();
            setup = Some(setup.unwrap_or(false) || job.restore());
            setups::apply_writer_bind(file, job);
        }
        saved = Some((slot, target));
        for (records, (mut state, mii)) in [&mut file.player, &mut file.cpu].into_iter().zip(pair) {
            state.marker = Marker::NoAction;
            state.attach_mii(mii).expect("validated Mii configuration serialization");
            records[slot] = state;
        }
    }
    // The slot is the bound save: what Save put there is written into that file on the worker
    // (`rr_host::write_saved_with`), with the Mii identities just attached.
    let saved_pair = saved.map(|(slot, target)| {
        let slot = slot.min(SLOTS - 1);
        (target, [file.player[slot].clone(), file.cpu[slot].clone()])
    });
    if let Some(binding) = binding {
        setup = Some(setup.unwrap_or(false) || binding.restore());
        setups::apply_writer_bind(file, binding);
    }
    if let Some((target, pair)) = saved_pair {
        crate::engine::rr_host::save_captured(target, pair);
    }
    // Setups stay a separate library from save states (#69 (b)): a setup restore only moves the fighters, and the slot
    // gets the bound save back once the restore has landed. A setup bound with Y stays in the slot as Load's target
    // until the bound save changes (SETUP-Y-BIND).
    if let Some(restore) = setup {
        crate::engine::rr_host::setup_bound(restore);
    }
    if saved.is_some() || setup.is_some() {
        crate::runtime::ui::worker::wake();
    }
    let dropped = HANDOFF_DROPPED.swap(0, Ordering::Relaxed);
    if dropped != 0 {
        diagnostic(format_args!("[TrainingRooms] save-state records dropped before the writer took them: {dropped}"));
    }
}
/// The writer thread: whenever a Save marked the file dirty, write the whole table through the atomic
/// replace. A failed write keeps the old file and is retried (the file stays dirty).
pub fn start_writer() {
    let spawned = crate::runtime::threads::spawn(crate::model::thread_stacks::ThreadId::StateWriter, || loop {
        std::thread::sleep(std::time::Duration::from_millis(200));
        // WRITING before DIRTY is taken: the two overlap, so a pending write is never invisible.
        WRITING.store(true, Ordering::Release);
        if !DIRTY.swap(false, Ordering::AcqRel) {
            WRITING.store(false, Ordering::Release);
            continue;
        }
        let Some(path) = save_path() else {
            WRITING.store(false, Ordering::Release);
            continue;
        };
        let mut mirror = WRITER_FILE.lock();
        let Some(file) = mirror.as_mut() else {
            WRITING.store(false, Ordering::Release);
            continue;
        };
        take_captured(file);
        let written = persist::save(Path::new(path.as_str()), file);
        WRITING.store(false, Ordering::Release);
        if let Err(error) = written {
            DIRTY.store(true, Ordering::Release);
            diagnostic(format_args!("[TrainingRooms] save_states.json write failed: {error}; the old file stays"));
            std::thread::sleep(std::time::Duration::from_secs(5));
        } else {
            state_diag!("[TrainingRooms] state file_written");
        }
    });
    if spawned.is_err() {
        diagnostic(format_args!("[TrainingRooms] save-state writer thread did not start"));
    }
}

/// Diag build: dump both fighters' positions at their next frames.
#[cfg(feature = "diag")]
static DUMP: scene::Request = scene::Request::new();

#[cfg(feature = "diag")]
fn request_dump(origin: scene::Session) {
    DUMP.post(&PRACTICE, origin, BOTH);
}

/// Diag build: Kirby copies the opponent through the game's own routine at his next frame.
#[cfg(feature = "diag")]
static COPY_REQ: scene::Request = scene::Request::new();

#[cfg(feature = "diag")]
fn request_copy(origin: scene::Session) {
    COPY_REQ.post(&PRACTICE, origin, 1);
}

/// Diag build: the Eden tests drive the Save and Load chords by creating request files in the profile's
/// `TrainingRooms` folder (`diag-save.req`, `diag-load.req`), which this thread consumes. Not in the
/// shipped NRO.
#[cfg(feature = "diag")]
pub fn start_diag_triggers() {
    let _ = crate::runtime::threads::spawn(crate::model::thread_stacks::ThreadId::StateDiag, || loop {
        std::thread::sleep(std::time::Duration::from_millis(100));
        // A settings file dropped by the test script replaces the live settings (the menu is not built yet).
        if let Some(path) = FixedPath::<128>::in_root("diag-settings.json") {
            if let Ok(bytes) = std::fs::read(path.as_str()) {
                let _ = std::fs::remove_file(path.as_str());
                let loaded = crate::model::settings::parse_bytes(&bytes);
                crate::runtime::published::publish(&loaded.settings.menu, 0, [None; 2]);
                crate::runtime::compat::menu::apply_kept(&loaded.settings);
                diagnostic(format_args!("[TrainingRooms] state diag_settings applied issues={}", loaded.issues.len()));
            }
        }
        // Process memory held back from the discretionary admissions, in bytes (`process_memory::DIAG_RESERVE`).
        if let Some(path) = FixedPath::<128>::in_root("diag-memory-reserve.req") {
            if let Ok(text) = std::fs::read_to_string(path.as_str()) {
                let _ = std::fs::remove_file(path.as_str());
                let bytes = text.trim().parse::<u64>().unwrap_or(0);
                crate::runtime::roster::character_roster::process_memory::DIAG_RESERVE
                    .store(bytes, Ordering::Release);
                diagnostic(format_args!("[TrainingRooms] state diag_memory_reserve bytes={bytes}"));
            }
        }
        if let Some(path) = FixedPath::<128>::in_root("diag-memory-leave.req") {
            if let Ok(text) = std::fs::read_to_string(path.as_str()) {
                let _ = std::fs::remove_file(path.as_str());
                let leave = text.trim().parse::<u64>().unwrap_or(0);
                let before = crate::engine::preload::preload_metrics::MemorySample::capture().headroom();
                let (held, result) = unsafe {crate::runtime::roster::character_roster::process_memory::diag_leave(leave)};
                let headroom = crate::engine::preload::preload_metrics::MemorySample::capture().headroom();
                diagnostic(format_args!("[TrainingRooms] state diag_memory_leave leave={} held={} result={:#x} before={:?} headroom={:?}",
                    leave, held, result, before, headroom));
            }
        }
        for (name, action) in [
            ("diag-save.req", request_save as fn(scene::Session)),
            ("diag-load.req", request_load as fn(scene::Session)),
            ("diag-pos.req", request_dump as fn(scene::Session)),
            ("diag-copy.req", request_copy as fn(scene::Session)),
        ] {
            if let Some(path) = FixedPath::<128>::in_root(name) {
                let origin = PRACTICE.current();
                if std::fs::remove_file(path.as_str()).is_ok() {
                    let Some(origin) = origin else { continue };
                    action(origin);
                    diagnostic(format_args!("[TrainingRooms] state diag_request {name}"));
                }
            }
        }
    });
}
