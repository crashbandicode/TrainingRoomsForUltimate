//! Shared, demand-driven native source ownership for copy abilities and items.
//! Native entries are borrowed only at their own loader callback. Requests,
//! leases and epochs contain values; every game accessor is resolved afresh.
use super::native_source_capacity::managed as capacity;
use crate::engine::preload::give_back::ReportedMarks;
use super::{aligned, finish_install, native_source, read, InstallToken};
use super::{ready_forms, INSTALL};
use super::mii_ordinary_player::native as coexist;
use crate::engine::swap::source_lifetime::{
    Holder, LeaseToken, LoadToken, NativeEntry, SceneEpoch, SourceBook,
    SourceToken,
};
use crate::engine::swap::source_lifetime::{Phase, SourceKey};
use skyline::hooks::InlineCtx;
use crate::runtime::scene::{self, Session};
use super::native_service::ServiceEntryContext;
use smash::app::{self, lua_bind::*, sv_battle_object};
use smash::lib::lua_const::*;
use std::convert::TryFrom;
use std::sync::atomic::{AtomicBool, Ordering};
use hos_lock::Mutex;
use crate::engine::swap::source_load::{verdict, Unfinished, Verdict};
use crate::engine::swap::source_load::STALL_TICKS;
use crate::engine::swap::capacity_creation::{self as creation, Refusal, Waiting};

/// The once-per-load reports at the bound (FAIL 2). Native has not completed the load and keeps it
/// with its INSTALL token; or native completed it, its managed proof failed, and the load is failed
/// with INSTALL released. Both keep the `stalled` prefix the Eden rows grep.
const STALL_RETAINED: &str = "stalled; native ownership retained";
const STALL_FAILED: &str = "stalled; native completion proven, scene proof failed: load failed, INSTALL released";
const NATIVE_WITHOUT_RESOURCES: &str = "native completion without usable resources";

// P1 hat, CPU hat, P1 item, then (portrait feature) P1 portrait, CPU portrait.
const CHANNELS: usize = 5;
/// Portrait wants carry the loaded configuration and avoid the other owner's bust row.
pub const PORTRAIT_CHANNELS: [usize; 2] = super::mii_hud_portrait_policy::SOURCE_CHANNELS;
const LEASES: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Want {
    origin: Session,
    epoch: SceneEpoch,
    kind: u32,
    configuration:Option<crate::engine::mii::lifetime::Configuration>,
    /// Portrait exclusion mask; zero preserves ordinary hat/item selection.
    avoid: u8,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Source {
    origin: Session,
    token: SourceToken,
    load: LoadToken,
    install: Option<InstallToken>,
    kind: u32,
    ticks: u16,
    prefetched: bool,
    measurement: Option<crate::engine::preload::preload_metrics::OperationStamp>,
    configuration:Option<crate::engine::mii::lifetime::Configuration>,
    original: Option<coexist::helpers::OriginalRow>,
    created_destination: Option<crate::engine::mii::ordinary_cpu::CreatedDestination>,
    created_descriptor: Option<[u8; 0x70]>,
    /// GS-PANIC: committed process charge when the load was admitted; its measured charge is logged at ready.
    memory_committed: Option<u64>,
}

#[derive(Clone, Copy)]
struct FirstLoad {
    wanted: Want,
    reservation: capacity::Reservation,
    previous: Option<Source>,
    before: capacity::Preflight,
    ticks: u16,
}

/// Event-only evidence; none of these fields participates in admission or release.
#[derive(Clone, Copy, PartialEq, Eq)]
struct CleanupObservation {
    retiring: Option<Source>,
    current_actors: Option<capacity::Actors>,
    retiring_actors: Option<capacity::Actors>,
    masks: [(u8, u8); 2], // current/retiring: seen, valid; diagnostic only.
    cleaned: [[Option<capacity::Actor>; 3]; 2],
    last_actor: Option<(Option<SourceToken>, usize)>,
    ready_actors: u32,
    actor_events: u32,
    valid_actors: u32,
    ready_cleanups: u32,
    destroy_seen: bool,
    listeners_before: Option<u64>,
    listener_removed: Option<bool>,
}

impl CleanupObservation {
    const fn new() -> Self {
        Self {
            retiring: None,
            current_actors: None,
            retiring_actors: None,
            masks: [(0, 0); 2],
            cleaned: [[None; 3]; 2],
            last_actor: None,
            ready_actors: 0,
            actor_events: 0,
            valid_actors: 0,
            ready_cleanups: 0,
            destroy_seen: false,
            listeners_before: None,
            listener_removed: None,
        }
    }
}

struct Capacity {
    origin: Option<Session>,
    attempted: Option<SceneEpoch>,
    stable: Option<(Want, capacity::Preflight, u16, u8)>,
    reservation: Option<(SceneEpoch, capacity::Reservation)>,
    load: Option<(SourceToken, capacity::Preflight)>,
    first_load: Option<FirstLoad>,
    observation: CleanupObservation,
    /// lobby-preload D: which creation waits were logged in this scene.
    waiting: Waiting<SceneEpoch>,
}
impl Capacity {
    const NEW:Self=Self {origin:None,attempted:None,stable:None,reservation:None,load:None,
        first_load:None,observation:CleanupObservation::new(),
        waiting:Waiting::NEW};
}
fn capacity_index(slot:u32)->usize {
    crate::engine::preload::cycle_preload_capacity::capacity_index(slot as usize)
        .expect("capacity access requires a validated extra slot")
}


#[derive(Clone, Copy)]
enum Consumer {
    Reserved,
    Hat { body: u32, kind: u32, slot: u32 },
    Item { body: u32, kind: i32 },
    /// Held only while a portrait render is queued. Scene departure and `release` end it.
    Portrait,
}

#[derive(Clone, Copy)]
struct LiveLease {
    origin: Session,
    token: LeaseToken,
    source: SourceToken,
    consumer: Consumer,
    settle_polls: u8,
}

struct State {
    intent_owner: Option<Session>,
    book: SourceBook<8, LEASES>,
    sources: [Option<Source>; 8],
    wants: [Option<Want>; CHANNELS],
    preload: [Option<Want>; crate::runtime::roster::cycle_preload::MAX_TARGETS],
    /// Why each `preload` target is planned (P-HOT §5.1): a fighter target or a hat-only one.
    preload_purpose: [Option<crate::engine::preload::hat_slots::Purpose>; crate::runtime::roster::cycle_preload::MAX_TARGETS],
    preload_failed: u128,
    preload_settled: bool,
    preload_limit: u8,
    refusals: [Option<(Want, &'static str)>; CHANNELS],
    leases: [Option<LiveLease>; LEASES],
    failed: u128,
    capacities: [Capacity; crate::engine::preload::cycle_preload_capacity::ALL_EXTRA_SLOTS.len()],
    /// lobby-preload D: a creation preflight refusal standing in this scene and the refused
    /// extra's position in the creation order. Only the readiness line reads it.
    creation_hold: Option<(SceneEpoch, u8)>,
    /// rc.14 mem-headroom F2: the created helper slots (one bit per slot) a cycle group held for memory needs the room of
    /// (`give_back::choose`); the next pause retires them ([`pause_opening`]).
    give_back: Option<(Session, SceneEpoch, u8)>,
    reported_give_back: ReportedMarks,
}

impl State {
    /// A waiting practice can stop without destroying its native entries.
    /// Clear our scheduler's decisions for the next run. An already issued
    /// install or retained native consumer stays pinned until it actually ends.
    fn adopt(&mut self, origin: Session) -> bool {
        if !scene::PRACTICE.owns(origin) { return false; }
        if self.intent_owner != Some(origin) {
            self.intent_owner = Some(origin);
            self.wants.fill(None);
            self.refusals.fill(None);
            self.preload.fill(None);
            self.preload_purpose.fill(None);
            self.preload_failed = 0;
            self.preload_settled = false;
            self.failed = 0;
            self.creation_hold = None;
            self.give_back = None;
            self.reported_give_back = ReportedMarks::EMPTY;
            for capacity in &mut self.capacities {
                capacity.stable = None;
                capacity.first_load = None;
                capacity.attempted = None;
                capacity.waiting = Waiting::NEW;
            }
        }
        true
    }
}

static STATE: Mutex<State> = Mutex::new(State {
    intent_owner: None,
    book: SourceBook::new(),
    sources: [None; 8],
    wants: [None; CHANNELS],
    preload: [None; crate::runtime::roster::cycle_preload::MAX_TARGETS],
    preload_purpose: [None; crate::runtime::roster::cycle_preload::MAX_TARGETS],
    preload_failed: 0,
    preload_settled: false,
    preload_limit: 0,
    refusals: [None; CHANNELS],
    leases: [None; LEASES],
    failed: 0,
    capacities: [const { Capacity::NEW }; crate::engine::preload::cycle_preload_capacity::ALL_EXTRA_SLOTS.len()],
    creation_hold: None,
    give_back: None,
    reported_give_back: ReportedMarks::EMPTY,
});
/// P-HOT §3.5.1 (operator decisions "B" and "1"): entry 3 borrowed by the fifth Kirby hat while one CPU is visible.
/// F9 reads `current()` (a borrowed entry 3 holds no CPU rotation fighter) and ends the borrow with
/// `release(Release::Retired | Release::Promoted)`; a new scene ends it too. Lock order: STATE, then ENTRY3_BORROW.
pub(crate) static ENTRY3_BORROW: Mutex<crate::engine::preload::hat_slots::BorrowBook<u32, SceneEpoch>> =
    Mutex::new(crate::engine::preload::hat_slots::BorrowBook::new());
static HAS_CONSUMERS: AtomicBool = AtomicBool::new(false);
/// LOG-REFUSED: the (slot, reason) pairs whose memory refusal of a kind was already logged in this scene, one
/// bit per kind (`reason` = what × admission, [`refusal_reason`]); cleared by `scene_changed`. A preload refused on
/// every loader callback logs once per scene, slot, kind and reason.
static MEMORY_REFUSED: Mutex<[[u128; 4]; 8]> = Mutex::new([[0; 4]; 8]);

/// The reason index of a refusal line: what was refused (a preload or the helper owner created for one) × the
/// admission (refused or deferred).
fn refusal_reason(what: &str, admission: crate::engine::swap::body_bank::memory::Admission) -> usize {
    usize::from(what != "preload") * 2 + usize::from(admission == crate::engine::swap::body_bank::memory::Admission::Defer)
}

/// GS-PANIC (`process_memory`): what the helper loads in flight hold against the process budget, the whole
/// measured cost of each until it settles (ready, failed or departed releases its INSTALL token). Takes the
/// source lock; never call it with that lock held.
pub(super) fn helper_outstanding() -> u64 {
    use crate::engine::swap::body_bank::memory;
    STATE.lock().sources.iter().flatten().filter(|source| source.install.is_some())
        .map(|source| memory::helper_outstanding(memory::helper_cost(source.kind)))
        .fold(0, u64::saturating_add)
}

/// GS-PANIC: `[CharacterSources] memory … phase=helper`: the committed charge of one helper load from its admission
/// to ready, next to its estimate (`tools/group_memory_costs.py` reads these lines as exact observations).
fn log_helper_memory(slot: u32, kind: u32, before: Option<u64>) {
    use crate::engine::swap::body_bank::memory;
    let after = crate::engine::preload::preload_metrics::MemorySample::capture();
    let committed = after.committed.get();
    let (members, count) = memory::helper_members(kind);
    let delta = before.zip(committed).map(|(b, a)| i128::from(a) - i128::from(b));
    crate::engine::compat::logging::diagnostic(format_args!(
        "[CharacterSources] memory slot={} kinds={:x?} phase=helper committed={:?}->{:?} delta={} estimate={} headroom={:?}",
        slot, &members[..count], before, committed, delta.map_or_else(|| "na".to_string(), |d| d.to_string()),
        memory::helper_cost(kind).total(), after.headroom()));
}

/// GS-PANIC: a speculative helper load the process cannot hold now stays in the plan. LOG-REFUSED: the line uses the
/// shipped `[ProcessMemory]` tag (release builds print it, Surface R-GSP7), once per scene, slot, kind and reason.
fn memory_refused(slot: u32, kind: u32, decision: crate::engine::swap::body_bank::memory::Decision,
    cost: crate::engine::swap::body_bank::memory::GroupCost, what: &str) {
    let reason = refusal_reason(what, decision.admission);
    let first = {
        let mut seen = MEMORY_REFUSED.lock();
        let bits = &mut seen[(slot as usize).min(7)][reason];
        let bit = 1u128 << (kind & 127);
        let first = *bits & bit == 0;
        *bits |= bit;
        first
    };
    if !first { return; }
    crate::engine::compat::logging::diagnostic(format_args!(
        "[ProcessMemory] refused consumer=helper slot={} kind=0x{:x} what={} admission={:?} headroom={:?} outstanding={} need={} prefetch={} build={}; stays planned",
        slot, kind, what, decision.admission, decision.headroom, decision.outstanding, decision.need, cost.prefetch, cost.build));
}

/// PAUSE-HELPER (`model::pause_helper`): capacity slots retired at a pause-open and waiting to be created again.
/// Lock order: STATE, then PAUSE.
static PAUSE: Mutex<crate::model::pause_helper::Ledger<{ crate::engine::preload::cycle_preload_capacity::ALL_EXTRA_SLOTS.len() }>> =
    Mutex::new(crate::model::pause_helper::Ledger::new());

/// The pause is opening: the running state's exit block (`0x1558f4c`) is about to walk entries 1-7. Every helper entry
/// this plugin created that the walk would reach with no actor is retired first, through the native single-slot
/// retire; any other actorless entry it walks is reported (the plugin does not own it). No plugin lock is held across
/// the native retire (its destructor callback takes them).
pub(super) unsafe fn pause_opening() {
    let Some(origin) = scene::receipt() else { return; };
    use super::native_source_capacity::{entry_at, entry_facts, retire_at};
    let mut exposed = 0u8;
    for slot in 1..8usize {
        let entry = entry_at(slot);
        if entry == 0 || !aligned(entry as *const u8) || !entry_facts(entry).exposed() {
            continue;
        }
        exposed = exposed.saturating_add(1);
        let facts = entry_facts(entry);
        let index = crate::engine::preload::cycle_preload_capacity::capacity_index(slot).filter(|index| {
            let state = STATE.lock();
            let cap = &state.capacities[*index];
            cap.origin == Some(origin) && cap.reservation.is_some_and(|(_, value)| value.entry == entry && !value.entry_destroyed && !value.owner_retired)
        });
        let ok = match index.filter(|index| PAUSE.lock().begin(*index, entry)) {
            Some(index) => {
                let ok = retire_at(origin, slot, entry);
                if !ok { PAUSE.lock().refused(index); }
                ok
            }
            None => false,
        };
        crate::engine::compat::logging::diagnostic(format_args!(
            "[PauseHelper] pause opening: actorless entry slot={} entry=0x{:x} ours={} phase={} mark=0x{:x} retired={}",
            slot, entry, index.is_some(), facts.phase, facts.mark, ok));
    }
    #[cfg(feature = "diag")]
    crate::engine::compat::logging::diagnostic(format_args!("[PauseHelper] pause opening exposed={}", exposed));
    #[cfg(not(feature = "diag"))]
    let _ = exposed;
    if scene::receipt() == Some(origin) { give_back_at_pause(origin); }
}

/// rc.14 mem-headroom F2: a created helper slot's give-back facts (`give_back::Candidate`: its plan place, its measured
/// cost, whether nothing uses it), its entry and its source's kind; None when the slot holds no current source on our own
/// live created entry. Values only (STATE held by the caller).
fn give_back_candidate(state: &State, slot: usize) -> Option<(crate::engine::preload::give_back::Candidate, usize, u32)> {
    let index = crate::engine::preload::cycle_preload_capacity::capacity_index(slot)?;
    let (epoch, value) = state.capacities[index].reservation?;
    if !state.capacities[index].origin.is_some_and(|s| scene::PRACTICE.owns(s)) || !state.book.is_current(epoch) || value.entry == 0 || value.entry_destroyed || value.owner_retired {
        return None;
    }
    let source = state.sources[slot].filter(|source| Some(source.origin) == state.capacities[index].origin
        && state.book.is_current(source.token.epoch()) && source.token.entry() == NativeEntry(value.entry as u64))?;
    let ready = state.book.phase(slot) == Ok(Phase::Ready) && source.install.is_none();
    let leased = state.leases.iter().flatten().any(|live| live.source == source.token);
    let requested = state.wants.iter().flatten().any(|want| want.kind == source.kind);
    let place = plan_targets(state).iter()
        .position(|want| want.is_some_and(|want| want.kind == source.kind && want.configuration == source.configuration))
        .and_then(|place| u8::try_from(place).ok());
    let cost = crate::engine::swap::body_bank::memory::helper_cost(source.kind).total();
    Some((crate::engine::preload::give_back::Candidate { slot: slot as u8, place, cost, idle: ready && !leased && !requested },
        value.entry, source.kind))
}

/// rc.14 mem-headroom F2 (the primary 2026-11-15 ~06:20Z): a cycle group of `owner` is held for memory `shortfall` bytes
/// short and no parked group is left to free (`body_bank::release_for_capacity`). The farthest idle created helpers whose
/// room covers it are marked (`give_back::choose`; none when all of them would not make the room); the next pause
/// retires them ([`give_back_at_pause`]). Logged when the marks change. Takes the source lock; never call it with a
/// bank lock held.
pub(super) fn give_back_for(owner: u32, group: usize, shortfall: u64) {
    let Some(origin) = scene::receipt() else { return; };
    use crate::engine::preload::cycle_preload_capacity::ALL_EXTRA_SLOTS;
    use crate::engine::preload::give_back::{choose, Candidate};
    let mut candidates = [Candidate { slot: 0, place: None, cost: 0, idle: false }; ALL_EXTRA_SLOTS.len()];
    let mut kinds = [u32::MAX; 8];
    let mut count = 0;
    let mut state = STATE.lock();
    for slot in ALL_EXTRA_SLOTS {
        if let Some((candidate, _, kind)) = give_back_candidate(&state, slot) {
            candidates[count] = candidate;
            count += 1;
            kinds[slot] = kind;
        }
    }
    let marked = choose(&candidates[..count], shortfall);
    let epoch = state.book.epoch();
    let changed = state.reported_give_back.changed(owner, group, marked);
    if scene::PRACTICE.owns(origin) { state.give_back = (marked != 0).then_some((origin, epoch, marked)); }
    drop(state);
    if changed {
        crate::engine::compat::logging::diagnostic(format_args!(
            "[GroupSwap] give-back owner={} group={} shortfall={} marked={:#b} created={:x?} helpers={}; the next pause retires them",
            owner, group, shortfall, marked, kinds, count));
    }
}

/// rc.14 mem-headroom (diag): every helper source for the `[MemoryCensus]` line, by entry slot: its kind, Ready, leased,
/// marked to give its memory back.
#[cfg(feature = "diag")]
pub(crate) fn census_helpers() -> [Option<crate::engine::preload::give_back::Helper>; 8] {
    let state = STATE.lock();
    let marked = state.give_back.filter(|(s, epoch, _)| scene::PRACTICE.owns(*s) && state.book.is_current(*epoch)).map_or(0, |(_, _, marked)| marked);
    std::array::from_fn(|slot| {
        let source = state.sources[slot].filter(|source| state.book.is_current(source.token.epoch()))?;
        Some(crate::engine::preload::give_back::Helper { slot: slot as u8, kind: source.kind,
            ready: state.book.phase(slot) == Ok(Phase::Ready) && source.install.is_none(),
            leased: state.leases.iter().flatten().any(|live| live.source == source.token),
            marked: marked & (1 << slot) != 0 })
    })
}

/// rc.14 mem-headroom F2: whether the next pause retires a marked helper (the notice's "load after you pause").
pub(crate) fn give_back_pending() -> bool {
    let state = STATE.lock();
    state.give_back.is_some_and(|(s, epoch, marked)| scene::PRACTICE.owns(s) && marked != 0 && state.book.is_current(epoch))
}

/// rc.14 mem-headroom F2, at the pause-open after [`pause_opening`]'s actorless retires: each marked helper still idle is
/// retired, only while the cycle still waits for memory (`give_back::at_pause`) and no native install runs, through the
/// same native single-slot retire and PAUSE ledger; its destructor callback ([`on_destroy`]) drops its source. The room is
/// then on its way (`body_bank::note_room_freed`). Never mid-game: this is the only caller. No plugin lock is held across
/// the native retire.
unsafe fn give_back_at_pause(origin: Session) {
    use super::native_source_capacity::{entry_at, entry_facts, retire_at};
    let marked = {
        let state = STATE.lock();
        state.give_back.filter(|(s, epoch, _)| scene::PRACTICE.owns(*s) && state.book.is_current(*epoch)).map_or(0, |(_, _, marked)| marked)
    };
    if marked == 0 { return; }
    let waits = super::process_memory::cycle_waiting() > 0;
    let install = INSTALL.active();
    let mut idle = 0u8;
    let mut entries = [(0usize, u32::MAX); 8];
    {
        let state = STATE.lock();
        for slot in (0..8usize).filter(|slot| marked & (1 << slot) != 0) {
            if let Some((candidate, entry, kind)) = give_back_candidate(&state, slot) {
                if candidate.idle { idle |= 1 << slot; }
                entries[slot] = (entry, kind);
            }
        }
    }
    let retire = if install { 0 } else { crate::engine::preload::give_back::at_pause(marked, idle, waits) };
    let mut retired = 0u8;
    for slot in (0..8usize).filter(|slot| retire & (1 << slot) != 0) {
        let (entry, kind) = entries[slot];
        let Some(index) = crate::engine::preload::cycle_preload_capacity::capacity_index(slot) else { continue; };
        if entry == 0 || entry_at(slot) != entry || !aligned(entry as *const u8) || entry_facts(entry).phase == 3 { continue; }
        if !PAUSE.lock().begin(index, entry) { continue; }
        let ok = retire_at(origin, slot, entry);
        if ok { retired |= 1 << slot; } else { PAUSE.lock().refused(index); }
        crate::engine::compat::logging::diagnostic(format_args!(
            "[GroupSwap] give-back retire slot={} entry=0x{:x} kind=0x{:x} retired={}", slot, entry, kind, ok));
    }
    {
        // Retired or not wanted any more: the marks go; a native install kept them for the next pause.
        let mut state = STATE.lock();
        if !install { state.give_back = None; }
    }
    crate::engine::compat::logging::diagnostic(format_args!(
        "[GroupSwap] give-back at pause marked={:#b} idle={:#b} cycle_waits={} install={} retired={:#b}",
        marked, idle, waits, install, retired));
    if retired != 0 { super::body_bank::note_room_freed(); }
}

/// A retire this ledger began has both native completions: the slot may be created again in this scene.
fn pause_retire_completed(state: &mut State, index: usize, complete: bool, path: &str) {
    if complete {
        state.capacities[index].attempted = None;
        state.capacities[index].stable = None;
        crate::engine::compat::logging::diagnostic(format_args!(
            "[PauseHelper] retire complete capacity={} path={} reservation_cleared={}; creation allowed again",
            index, path, state.capacities[index].reservation.is_none()));
    }
}

/// Retires only speculative intent. Native loads/leases keep their normal owner.
pub(crate) fn pause_preload() {
    let mut state=STATE.lock(); state.preload=[None;crate::runtime::roster::cycle_preload::MAX_TARGETS];state.preload_settled=false;
}
pub(crate) fn preload_epoch()->SceneEpoch {STATE.lock().book.epoch()}

/// The helper load holding INSTALL now, for a queued visible request's waiting line (FAIL 2):
/// (slot, kind, loader callbacks, speculative). None: a visible transaction or a capacity
/// creation holds it, or nothing does. Values only.
pub(crate) fn install_holder() -> Option<(u32, u32, u16, bool)> {
    let state = STATE.lock();
    state.sources.iter().flatten().find(|source| source.install.is_some())
        .map(|source| (source.token.slot() as u32, source.kind, source.ticks, source.prefetched))
}

/// Current retained helper generations consume warm capacity even when leased
/// or finishing a load. Do not admit a body bank by counting only idle Ready
/// speculative sources; that would undercount a hat/portrait consumer.
pub(super) fn warm_occupancy() -> usize {
    let state = STATE.lock();
    state.sources.iter().flatten()
        .filter(|source| state.book.is_current(source.token.epoch())).count()
}

pub(crate) fn metrics() -> crate::engine::preload::preload_metrics::Preload {
    let settings=crate::runtime::roster::cycle_preload_config::snapshot();
    let state=STATE.lock();
    let mut result=crate::engine::preload::preload_metrics::Preload {slots:settings.slots,effective:state.preload_limit,
        fighters:settings.fighters,hats:settings.hats,..Default::default()};
    for (slot,source) in state.sources.iter().enumerate().filter_map(|(slot,s)|s.map(|s|(slot,s))) {
        if !source.prefetched || !state.book.is_current(source.token.epoch()) {continue;}
        result.busy|=source.install.is_some();
        if state.leases.iter().flatten().any(|lease|lease.source==source.token) {continue;}
        if state.book.phase(slot)==Ok(Phase::Ready) {
            result.entries|=1<<slot;
            if usize::from(result.resident)<result.kinds.len() {
                result.kinds[usize::from(result.resident)]=Some(source.kind);
            }
            result.resident=result.resident.saturating_add(1);
        }
    }
    result
}

pub(crate) fn resident(target:crate::runtime::roster::cycle_preload::Target,hat:bool)->bool {
    let state=STATE.lock();
    state.sources.iter().enumerate().any(|(slot,s)|s.is_some_and(|s|
        (s.kind==target.kind || (!hat && target.configuration.is_none()
            && crate::engine::preload::cycle_preload_policy::fighter_group(s.kind)==crate::engine::preload::cycle_preload_policy::fighter_group(target.kind)))
            && s.configuration==target.configuration
            && state.book.is_current(s.token.epoch()) && state.book.phase(slot)==Ok(Phase::Ready)))
}

/// Read-only readiness of the active speculative plan: one lock, no native
/// traversal, allocation, or scheduler change. A resident counts only when it is
/// a current-epoch Ready source matching an active plan target, so stale
/// residents, failed loads, and still-loading sources (leased or not) do not.
/// `set_preload_plan` drops a failed kind from `state.preload`, so the caller's
/// unfiltered `desired` plan (index-aligned with it) keeps failed targets in the
/// denominator instead of letting the plan quietly shrink to "all ready".
pub(crate) fn preload_readiness(blocked:bool,
    desired:&[Option<crate::runtime::roster::cycle_preload::Target>;crate::runtime::roster::cycle_preload::MAX_TARGETS])->crate::engine::preload::cycle_preload_policy::Readiness {
    let configured=crate::runtime::roster::cycle_preload_config::snapshot().slots;
    let state=STATE.lock();
    let failed=state.preload_failed|state.failed;
    let plan:[Option<(u32,_)>;crate::runtime::roster::cycle_preload::MAX_TARGETS]=std::array::from_fn(|i|
        state.preload[i].map(|want|(want.kind,want.configuration)).or_else(||desired[i]
            .filter(|target|failed&(1u128<<target.kind)!=0)
            .map(|target|(target.kind,target.configuration))));
    let ready:[Option<(u32,_)>;8]=std::array::from_fn(|slot|state.sources[slot]
        .filter(|s|state.book.is_current(s.token.epoch()) && state.book.phase(slot)==Ok(Phase::Ready))
        .map(|s|(s.kind,s.configuration)));
    crate::engine::preload::cycle_preload_policy::readiness(configured,shown_limit(&state),blocked,plan,
        |(kind,_)|failed&(1u128<<kind)!=0,ready)
}

/// F9-SEAT-NOTICE (primary 2026-11-08 23:03Z, reading A): Training's seats 2 and 3 for the readiness notice, with the
/// targets `purpose_view` gives them (an armed Reload, else the parked member) against the current Ready source on
/// each entry, and a standing memory refusal (`f9_gate::seat_held`). A live seat, an entry without a member and every
/// other scene are `None`. Lock order as `purpose_view`: STATE, then the borrow record and the F9 gate.
pub(crate) unsafe fn seat_states()->[Option<crate::model::parked_entries::SeatState>;2] {
    if !crate::runtime::compat::common::is_native_training_mode() {return [None;2];}
    let quantity=native_source::training_cpu_quantity();
    let state=STATE.lock();
    let borrowed=ENTRY3_BORROW.lock().current().filter(|b|state.book.is_current(b.epoch)).is_some();
    [2u32,3].map(|slot|{
        if quantity.is_some_and(|count|slot<=count) {return None;}
        let member=crate::runtime::roster::f9_gate::override_seat(slot).or_else(||crate::model::parked_entries::parked_seat(
            slot,quantity,borrowed,crate::runtime::roster::f9_gate::seat_member(slot)))?;
        let ready=state.sources[slot as usize].filter(|s|state.book.is_current(s.token.epoch())
            && state.book.phase(slot as usize)==Ok(Phase::Ready)).map(|s|(s.kind,s.configuration));
        Some(crate::model::parked_entries::seat_state(member,ready,crate::runtime::roster::f9_gate::seat_held(slot)))
    })
}

/// The readiness line's capacity (lobby-preload D). While a creation preflight refusal stands in
/// this scene, the extras from the refused one on cannot be created, so the line counts what the
/// scene holds (`limited`) instead of reporting `Loading` for the whole visit. Planning, metrics
/// and creation keep `preload_limit`.
fn shown_limit(state:&State)->u8 {
    if let Some((_,position))=state.creation_hold.filter(|(epoch,_)|state.book.is_current(*epoch)) {
        return creation::held_limit(usize::from(state.preload_limit),
            crate::engine::preload::cycle_preload_capacity::BASE_HELPERS,Some(usize::from(position))) as u8;
    }
    state.preload_limit
}

pub(crate) unsafe fn preload_hat_target(role:usize,kind:u32)->Option<crate::runtime::roster::cycle_preload::Target> {
    if !(0x48..=0x4a).contains(&kind) {return Some(crate::runtime::roster::cycle_preload::Target::fighter(kind));}
    if super::mii_managed_helper::admission_ready(true) {
        return super::mii_managed_helper::configuration(role,kind).ok()
            .map(|configuration|crate::runtime::roster::cycle_preload::Target {kind,configuration:Some(configuration)});
    }
    let _=role;
    None
}

unsafe fn helper_target(target: crate::runtime::roster::cycle_preload::Target)
    -> Option<crate::runtime::roster::cycle_preload::Target> {
    crate::engine::swap::trio::TrioFighter::from_kind(target.kind)?;
    let target=if (0x48..=0x4a).contains(&target.kind) {
        if !super::mii_managed_helper::admission_ready(true) {return None;}
        let hats=super::mii_ordinary_cpu::helper_origin_hats()?;
        crate::runtime::roster::cycle_preload::Target {configuration:Some(
            crate::engine::mii::ordinary_cpu::helper_configuration(target.configuration?,hats).ok()?),..target}
    }else{target};
    Some(target)
}

pub(crate) unsafe fn set_preload_plan(origin: Session, epoch:SceneEpoch,targets:[Option<crate::runtime::roster::cycle_preload::Target>;crate::runtime::roster::cycle_preload::MAX_TARGETS],
    purposes:[Option<crate::engine::preload::hat_slots::Purpose>;crate::runtime::roster::cycle_preload::MAX_TARGETS]) {
    let Ok(backend)=qualified_backend() else {return;};
    let limit=preload_limit(backend);
    let targets=std::array::from_fn::<_,{crate::runtime::roster::cycle_preload::MAX_TARGETS},_>(|i|
        targets[i].filter(|_|i<limit));
    // Resolve exact helper compatibility outside STATE and without publishing a
    // consumer request. A speculative Mii never substitutes another appearance.
    let targets=targets.map(|target|target.and_then(|target| helper_target(target)));
    let mut state=STATE.lock();
    if !state.adopt(origin) || !state.book.is_current(epoch) {return;}
    let plan=targets.map(|t|t.filter(|t|(state.preload_failed|state.failed) & (1u128<<t.kind)==0)
        .map(|t|Want {origin, epoch:state.book.epoch(),kind:t.kind,configuration:t.configuration,
            avoid:0}));
    if plan!=state.preload {state.preload_settled=false;state.preload=plan;}
    state.preload_purpose=purposes;
    ENTRY3_BORROW.lock().departed(state.book.epoch());
}

fn note_preload_settled() {
    let settings=crate::runtime::roster::cycle_preload_config::snapshot();
    if !settings.measurements {return;}
    let settled={let mut state=STATE.lock();
        let settled=!state.preload_settled && state.preload.iter().any(Option::is_some)
            && state.preload.iter().flatten().all(|want|state.sources.iter().enumerate().any(|(i,s)|
                s.is_some_and(|s|s.kind==want.kind && s.configuration==want.configuration
                    && state.book.is_current(s.token.epoch()) && state.book.phase(i)==Ok(Phase::Ready))));
        if settled {state.preload_settled=true;} settled};
    if settled {crate::engine::preload::preload_metrics::snapshot(true,crate::engine::preload::preload_metrics::Label::Settled,
        crate::runtime::roster::cycle_preload::frame(),metrics());}
}

fn want_exact(want:Want)->bool {
    crate::engine::preload::cycle_preload_policy::exact_mii(want.kind,want.configuration.is_some())
}

/// Demand precedes speculative preload on the ordinary helper pair. Created
/// capacity stays ordinary-only in RC; exact saved Miis retain native helper slots.
fn selected_request(state:&State,slot:u32,menu_open:bool)->Option<(Want,bool)> {
    let extra_owned=reservation_for(state,slot).is_some();
    let exact_supported=!extra_owned || reservation_for(state,slot)
        .is_some_and(|owner|created_exact_supported(owner.backend()));
    let supported=|want:Want| exact_supported || !want_exact(want);
    if let Some(want)=pending_request_for(state,Some(slot),menu_open).filter(|want|supported(*want)) {
        return Some((want,false));
    }
    let settings=crate::runtime::roster::cycle_preload_config::snapshot();
    if menu_open || (!CALLBACK_SLOTS.contains(&slot) && !extra_owned) || settings.slots==0 {
        return None;
    }
    let sources=std::array::from_fn(|i|state.sources[i].filter(|s|state.book.is_current(s.token.epoch())
        && state.book.phase(s.token.slot())!=Ok(Phase::Failed)).map(|s|Want {
            origin:s.origin,epoch:s.token.epoch(),kind:s.kind,configuration:s.configuration,
            avoid:0}));
    let targets:[Option<Want>;crate::runtime::roster::cycle_preload::MAX_TARGETS]=std::array::from_fn(|i|state.preload[i].filter(|w|scene::PRACTICE.owns(w.origin) && i<usize::from(settings.slots)
        && (state.preload_failed|state.failed)&(1u128<<w.kind)==0));
    // P-HOT (LANE-HOT-SLOTS-REPORT.md §5.1, §3.5.1): Training's helper entries by purpose.
    let targets=purpose_view(state,slot as usize,targets);
    let seat=parked_seat_view(state,slot,&targets);
    // Scheduling grants no native admission; the created destination must still
    // pass its full registration, protected-record and source-lifetime checks.
    let targets=crate::engine::preload::cycle_preload_policy::schedulable(targets,exact_supported,want_exact);
    let (replaceable,demand)=(state.book.can_replace(slot as usize)==Ok(true),state.wants.iter().any(Option::is_some));
    if seat {
        crate::engine::preload::cycle_preload_policy::seat_missing(targets,sources,slot as usize,replaceable,demand)
    } else {
        crate::engine::preload::cycle_preload_policy::missing(targets,sources,slot as usize,replaceable,demand)
    }.map(|want|(want,true))
}

/// Inbox 06:16Z (Eden rc6-bg-pf4): `purpose_view` gave Training's entry `slot` its seat's member alone (an armed Reload,
/// else the parked member, in `purpose_view`'s order; `seat_states` counts the parked one). That seat is judged on its own entry
/// (`cycle_preload_policy::seat_missing`): its member on the other seat's entry doesn't count for it. Lock order as
/// `purpose_view`: STATE (held by the caller), then the borrow record and the F9 gate.
fn parked_seat_view(state:&State,slot:u32,view:&[Option<Want>;crate::runtime::roster::cycle_preload::MAX_TARGETS])->bool {
    if !matches!(slot,2|3) || !unsafe{crate::runtime::compat::common::is_native_training_mode()} {return false;}
    let mut wants=view.iter().flatten();
    let (Some(only),None)=(wants.next(),wants.next()) else {return false;};
    let member=crate::runtime::roster::f9_gate::override_seat(slot).or_else(||{
        let quantity=unsafe{native_source::training_cpu_quantity()};
        if quantity.is_some_and(|count|slot<=count) {return None;}
        let borrowed=ENTRY3_BORROW.lock().current().filter(|b|state.book.is_current(b.epoch)).is_some();
        crate::model::parked_entries::parked_seat(slot,quantity,borrowed,crate::runtime::roster::f9_gate::seat_member(slot))
    });
    member==Some((only.kind,only.configuration))
}

/// P-HOT §5.1: the targets Training's helper `slot` may load, by purpose (`hat_slots::slot_view`): the created entries
/// take hat-only targets first, entry 2 fighter targets only, entry 3 fighter targets and the fifth hat only through
/// the borrow (§3.5.1 rule 1). While entry 3 is borrowed it keeps the borrowed hat and nothing else, even when the plan
/// no longer wants it (rule 2: F9 ends a borrow, P-HOT never replaces it). The waiting rooms keep the one plan order.
fn purpose_view(state:&State,slot:usize,targets:[Option<Want>;crate::runtime::roster::cycle_preload::MAX_TARGETS])
    ->[Option<Want>;crate::runtime::roster::cycle_preload::MAX_TARGETS] {
    use crate::engine::preload::hat_slots::{slot_view,Purpose,SlotFacts,BORROW_ENTRY};
    let Some(origin) = scene::PRACTICE.current() else { return [None; crate::runtime::roster::cycle_preload::MAX_TARGETS]; };
    let training=unsafe{crate::runtime::compat::common::is_native_training_mode()};
    let record=if training {ENTRY3_BORROW.lock().current().filter(|b|state.book.is_current(b.epoch))} else {None};
    // F9: a queued Reload owns entries 2 and 3. A live CPU is not a helper seat. A parked seat
    // loads the CPU rotation's member, not whatever fighter the merged plan lists first. A Mii
    // member loads with its own configuration, through the Mii helper (`f9_gate` arms no other).
    if training {
        // A HUD portrait render that wants or holds a helper goes first (covrest-12).
        if matches!(slot, 2 | 3) && crate::model::parked_entries::seat_load_waits(portrait_waits(state)) {
            return [None; crate::runtime::roster::cycle_preload::MAX_TARGETS];
        }
        if let Some((kind, configuration)) = crate::runtime::roster::f9_gate::override_seat(slot as u32) {
            let want = targets.iter().flatten().copied()
                .find(|want| want.kind == kind && want.configuration == configuration).unwrap_or(Want {
                origin, epoch: state.book.epoch(),
                kind,
                configuration,
                avoid: 0,
            });
            let mut only = [None; crate::runtime::roster::cycle_preload::MAX_TARGETS];
            only[0] = Some(want);
            return only;
        }
        let quantity = unsafe { native_source::training_cpu_quantity() };
        if matches!(slot, 2 | 3) && quantity.is_some_and(|count| slot as u32 <= count) {
            return [None; crate::runtime::roster::cycle_preload::MAX_TARGETS];
        }
        // A parked seat holds its member whether or not the plan lists it (reading A: the first raise shows the seats).
        if let Some((kind, configuration)) = crate::model::parked_entries::parked_seat(slot as u32, quantity,
            record.is_some(), crate::runtime::roster::f9_gate::seat_member(slot as u32)) {
            let want = targets.iter().flatten().copied()
                .find(|want| want.kind == kind && want.configuration == configuration).unwrap_or(Want {
                origin, epoch: state.book.epoch(),
                kind,
                configuration,
                avoid: 0,
            });
            let want = if slot == BORROW_ENTRY { borrow_offer(state, &targets, want) } else { want };
            let mut only = [None; crate::runtime::roster::cycle_preload::MAX_TARGETS];
            only[0] = Some(want);
            return only;
        }
    }
    let borrowed=record.and_then(|b|targets.iter().flatten().copied().find(|w|w.kind==b.kind&&w.configuration.is_none()));
    if slot==BORROW_ENTRY && record.is_some() && borrowed.is_none() {return [None;crate::runtime::roster::cycle_preload::MAX_TARGETS];}
    let plan=std::array::from_fn(|i|targets[i].map(|w|(w,state.preload_purpose[i].unwrap_or(Purpose::Fighter))));
    let extras=crate::engine::preload::cycle_preload_capacity::EXTRA_SLOTS;
    let (created_busy,borrow_open)=borrow_gates(state,&targets,training);
    slot_view(plan,SlotFacts{training,slot,created:extras.contains(&slot),created_busy,borrow_open,borrowed})
}

fn borrow_gates(state:&State,targets:&[Option<Want>;crate::runtime::roster::cycle_preload::MAX_TARGETS],training:bool)->(bool,bool) {
    use crate::engine::preload::hat_slots::{borrow_admitted,BORROW_ENTRY};
    let extras=crate::engine::preload::cycle_preload_capacity::EXTRA_SLOTS;
    let in_plan=|s:usize|state.sources[s].filter(|source|state.book.is_current(source.token.epoch()))
        .is_some_and(|source|targets.iter().flatten().any(|w|w.kind==source.kind&&w.configuration==source.configuration));
    // §5.1: the borrow waits for the created entries the plan may use; one not created yet is not in use.
    let created_busy=crate::engine::preload::hat_slots::created_busy(extras.iter().map(|s|reservation_for(state,*s as u32).is_some()&&in_plan(*s)),
        // rc.14 creation-hold: the borrow keeps waiting only for the created entries before a refused one (unchanged).
        if training {let (allowance,hold)=created_plan(state,Backend::Training); creation::ended_allowance(allowance,hold)} else {0});
    let borrow_open=training&&borrow_admitted(unsafe{native_source::training_cpu_quantity()},
        crate::runtime::ui::state::PAUSE_ACTIVE.load(Ordering::Acquire),state.book.can_replace(BORROW_ENTRY)==Ok(true));
    (created_busy,borrow_open)
}

/// F15: the parked entry 3 uses `hat_slots::seat_offer` to prefer an unheld hat when the borrow opens.
fn borrow_offer(state:&State,targets:&[Option<Want>;crate::runtime::roster::cycle_preload::MAX_TARGETS],member:Want)->Want {
    use crate::engine::preload::hat_slots::Purpose;
    let plan:[Option<(Want,Purpose)>;crate::runtime::roster::cycle_preload::MAX_TARGETS]=
        std::array::from_fn(|i|targets[i].map(|w|(w,state.preload_purpose[i].unwrap_or(Purpose::Fighter))));
    let (created_busy,borrow_open)=borrow_gates(state,targets,true);
    let held=|target:Want|state.sources.iter().flatten().any(|s|state.book.is_current(s.token.epoch())
        && state.book.phase(s.token.slot())!=Ok(Phase::Failed) && s.kind==target.kind && s.configuration==target.configuration);
    crate::engine::preload::hat_slots::seat_offer(plan,member,held,created_busy,borrow_open)
}

/// A HUD portrait job wants a helper (its channel's request) or holds one until its render is done (its lease).
fn portrait_waits(state: &State) -> bool {
    {
        PORTRAIT_CHANNELS.iter().any(|channel| state.wants[*channel].is_some())
            || state.leases.iter().flatten().any(|live| matches!(live.consumer, Consumer::Portrait))
    }
}

/// The plan targets a helper request reads (`selected_request`'s filter: the Cycle Preload cap, no failed kind).
fn plan_targets(state:&State)->[Option<Want>;crate::runtime::roster::cycle_preload::MAX_TARGETS] {
    let slots=usize::from(crate::runtime::roster::cycle_preload_config::snapshot().slots);
    std::array::from_fn(|i|state.preload[i].filter(|w|i<slots && (state.preload_failed|state.failed)&(1u128<<w.kind)==0))
}

/// What the existing helper or created entry `slot` may load of the plan: its purpose view.
fn helper_view(state:&State,slot:u32)->[Option<Want>;crate::runtime::roster::cycle_preload::MAX_TARGETS] {
    purpose_view(state,slot as usize,plan_targets(state))
}

/// What creation may offer of the created entries this scene's plan may use: a creation the preflight refused ends it
/// with that entry while the hold stands (`creation_hold`). The refused entry is still offered, so its preflight runs
/// again on each helper callback and a pass clears the hold (`creation::held_allowance`).
fn created_allowance(state:&State,backend:Backend)->usize {
    let (allowance,hold)=created_plan(state,backend);
    creation::held_allowance(allowance,hold)
}

/// The created entries this scene's plan may use (`hat_slots::created_allowance`), counted by the plan's purposes, and
/// the position of a creation the preflight refused in this scene while that hold stands (`creation_hold`).
fn created_plan(state:&State,backend:Backend)->(usize,Option<usize>) {
    use crate::engine::preload::hat_slots::Purpose;
    let helpers=backend.helpers();
    let extras=crate::engine::preload::cycle_preload_capacity::extra_slots(backend);
    let created=candidates(backend).iter().filter(|slot|!helpers.contains(*slot)&&extras.contains(&(**slot as usize))).count();
    let (mut fighters,mut hats)=(0,0);
    for (_,purpose) in plan_targets(state).iter().zip(state.preload_purpose.iter()).filter(|(want,_)|want.is_some()) {
        if *purpose==Some(Purpose::Hat) {hats+=1;} else {fighters+=1;}
    }
    let allowance=crate::engine::preload::hat_slots::created_allowance(fighters,hats,helpers.len(),created,backend==Backend::Training);
    (allowance,state.creation_hold.filter(|(epoch,_)|state.book.is_current(*epoch)).map(|(_,position)|usize::from(position)))
}

/// P-HOT §3.5.1 rule 2: a speculative hat-only load admitted on Training's entry 3 publishes the borrow record.
fn publish_borrow(state:&State,slot:u32,wanted:Want,speculative:bool) {
    use crate::engine::preload::hat_slots::{Purpose,BORROW_ENTRY};
    if !speculative || slot as usize!=BORROW_ENTRY || !unsafe{crate::runtime::compat::common::is_native_training_mode()} {return;}
    let hat=state.preload.iter().zip(state.preload_purpose.iter())
        .any(|(w,p)|*w==Some(wanted)&&*p==Some(Purpose::Hat));
    if hat && ENTRY3_BORROW.lock().publish(wanted.kind,state.book.epoch(),u64::from(crate::runtime::roster::cycle_preload::frame())) {
        crate::engine::compat::logging::diagnostic(format_args!("[HatSlots] entry 3 borrowed kind=0x{:x} (fifth hat, one CPU)",wanted.kind));
    }
}

#[derive(Clone, Copy)]
pub struct Lease {
    origin: Session,
    token: LeaseToken,
    pub slot: u32,
    pub kind: u32,
}

/// Three qualified backends share one book. Training keeps parked CPUs 2/3 beside
/// visible 0/1. The waiting backends (exact local wireless and Quickplay, one shared
/// PracticeScene shape) keep witnessed entries 5/6 beside visible 0/4. Arenas and
/// every other slot stay out. Callback dispatch is the union, so a departing owned
/// actor is still serviced after its scene ends.
const CALLBACK_SLOTS: [u32; 4] = [2, 3, 5, 6];

use crate::engine::mii::backend::Layout as Backend;

unsafe fn callback_slot(entry: *const u8, slot: u32) -> bool {
    use crate::engine::preload::cycle_preload_capacity::source_callback;
    let third = true;
    if slot != 4 { return source_callback(slot, third, None, None); }
    {
        use crate::engine::preload::cycle_preload_capacity::CallbackIdentity;
        let backend = qualified_backend().ok();
        let state = STATE.lock();
        let current = backend.map(|layout| CallbackIdentity {
            layout, epoch: state.book.epoch(), entry: entry as usize,
        });
        let registered = reservation_for(&state, slot).map(|value| CallbackIdentity {
            layout: value.backend(), epoch: state.book.epoch(), entry: value.entry,
        });
        source_callback(slot, third, current, registered)
    }
}

fn candidates(backend: Backend) -> [u32; crate::engine::preload::cycle_preload_capacity::SOURCE_SLOTS] {
    crate::engine::preload::cycle_preload_capacity::slots_with_waiting(backend,
        true,true,
        true,true)
}

/// The plan arrives budgeted (`hat_slots::budgeted`: fighter look-ahead within `helper_budget`, hats within Ready
/// Hats), so only the Cycle Preload cap and the scene's helper slots limit it here. Cutting it again to the fighter
/// remainder dropped every hat when the windows and groups held the fighters (rc6-hot-xps1 hs06, 2026-11-08).
fn preload_limit(backend: Backend) -> usize {
    let slots = crate::runtime::roster::cycle_preload_config::snapshot().slots;
    crate::engine::preload::cycle_preload_capacity::target_count_with_waiting(
        slots, backend,
        true,true,
        true,true)
}

/// Called on the visible practice frame's sparse planning boundary, before its
/// baseline/settings snapshot. Metrics read this value without native traversal.
pub(crate) unsafe fn refresh_preload_capacity() -> u8 {
    let limit=qualified_backend().map_or(0,preload_limit) as u8;
    STATE.lock().preload_limit=limit;
    limit
}

/// Scene-specific created capacity. Quickplay and the additional waiting seats
/// require the lobby candidate; every use still checks the retained native owner.
fn third_source_backend(backend: Backend) -> bool {
    backend == Backend::Training
        || (backend == Backend::Ldn)
        || (backend == Backend::Quickplay)
}

fn created_exact_supported(_backend:Backend)->bool {
    crate::engine::preload::cycle_preload_policy::created_mii_sources()
}

fn reservation(state: &State) -> Option<capacity::Reservation> {reservation_for(state,7)}

fn reservation_for(state:&State,slot:u32)->Option<capacity::Reservation> {
    let index=crate::engine::preload::cycle_preload_capacity::capacity_index(slot as usize)?;
    state.capacities[index].reservation
        .filter(|(epoch,value)|state.book.is_current(*epoch) && !value.entry_destroyed && !value.owner_retired)
        .map(|(_,value)|value)
}

/// Waiting's native helpers 5/6 are not created capacity. Only an exact retained
/// reservation identifies a created entry, including during departure.
fn is_capacity_entry(entry:*const u8,slot:u32)->bool {
    if slot==7 {return true;}
    if let Some(index)=crate::engine::preload::cycle_preload_capacity::capacity_index(slot as usize) {
        return STATE.lock().capacities[index].reservation
            .is_some_and(|(_,value)|value.entry==entry as usize);
    }
    let _=entry;
    false
}


unsafe fn usable(entry: *const u8, slot: u32, kind: u32, backend: Backend) -> bool {
    if is_capacity_entry(entry,slot) {
        let (current, source) = {
            let state=STATE.lock();
            (reservation_for(&state,slot),state.sources[slot as usize])
        };
        if let Some(source)=source.filter(|source|source.created_destination.is_some()) {
            let Some(configuration)=source.configuration else {return false;};
            let ready={
                let state=STATE.lock();
                if state.sources[slot as usize]!=Some(source) {return false;}
                let Ok(ready)=state.book.ready(slot as usize) else {return false;};
                ready
            };
            let Ok(receipt)=super::mii_managed_helper::created_ready_receipt(ready,configuration)
                else {return false;};
            return backend==Backend::Training && source.kind==kind
                && current.is_some_and(|owner|capacity::ready_created(owner,entry,kind,receipt.destination));
        }
        return third_source_backend(backend)
            && current.is_some_and(|value| capacity::ready(value, entry, kind));
    }
    native_source::ready(entry, slot, kind).is_some()
        && (!backend.waiting() || waiting_layout(entry, slot, backend))
}

/// The witnessed waiting shape (manager 0/4/5/6, CPU selection rows) that local
/// wireless and Quickplay share. An extended scene is admitted only through our exact
/// current epoch/reservation; an isolated diagnostic claimant never becomes a
/// managed helper backend.
unsafe fn waiting_layout(entry: *const u8, slot: u32, backend: Backend) -> bool {
    if native_source::exact_waiting_layout(entry, slot) { return true; }
    if backend == Backend::Ldn || (backend == Backend::Quickplay) {
        let owner = reservation(&STATE.lock());
        if owner.is_some_and(|owner| capacity::owned_ldn_helper(owner, entry, slot)) {
            return true;
        }
    }
    false
}

/// Initialized melee 0x0d with lobby practice already active, in one of the two
/// waiting families the shared PracticeScene setup builds: local wireless
/// (`0x02010000`) or Quickplay (`0x070101xx`). Arenas and every other family stay out.
fn waiting_backend() -> Option<Backend> {
    let mode = crate::runtime::lobby::game_mode::current()?;
    Backend::scene(mode.initialized, mode.melee, mode.mode, super::lobby::active())
        .filter(|backend| backend.waiting())
}

/// Scene qualification only. The waiting manager and selection table are checked
/// later, on the target's own loader callback, and only when a request needs
/// a new install.
unsafe fn qualified_backend() -> Result<Backend, &'static str> {
    let training_closed = crate::runtime::compat::common::is_native_training_mode()
        && !crate::model::parked_entries::training_quantity_open(native_source::training_cpu_quantity());
    if training_closed {
        return Err("Character resource loading is not available in this scene yet");
    }
    if crate::runtime::compat::common::is_native_training_mode() {
        return Ok(Backend::Training);
    }
    waiting_backend().ok_or("Character resource loading is not available in this scene yet")
}

/// Returns None while the native loader works. A queue entry does not pin an old
/// source; the returned lease does, even before the consumer has been created.
pub unsafe fn prepare_item(origin: Session, kind: u32, holder: Holder) -> Result<Option<Lease>, &'static str> {
    prepare_with(origin, 2, kind, holder, None, 0)
}

pub unsafe fn prepare(
    origin: Session, channel: usize,
    kind: u32,
    holder: Holder,
) -> Result<Option<Lease>, &'static str> {
    if PORTRAIT_CHANNELS.contains(&channel) {
        return Err("Portrait channels require prepare_portrait");
    }
    prepare_with(origin, channel, kind, holder, None, 0)
}

/// Exclusive portrait lease. The configuration is the one the visible owner loaded.
/// Nothing here resolves a different saved identity to fit a helper.
pub unsafe fn prepare_portrait(
    origin: Session, channel: usize,
    kind: u32,
    configuration: crate::engine::mii::lifetime::Configuration,
    holder: Holder,
    avoid: u8,
) -> Result<Option<Lease>, &'static str> {
    if !PORTRAIT_CHANNELS.contains(&channel) {
        return Err("Invalid portrait channel");
    }
    if !(0x48..=0x4a).contains(&kind) || configuration.canonical().class as u32 != kind {
        return Err("Portrait requires the loaded Mii class and its exact configuration");
    }
    prepare_with(origin, channel, kind, holder, Some(configuration), avoid)
}

unsafe fn prepare_with(
    origin: Session, channel: usize,
    kind: u32,
    holder: Holder,
    exact: Option<crate::engine::mii::lifetime::Configuration>,
    avoid: u8,
) -> Result<Option<Lease>, &'static str> {
    if scene::receipt() != Some(origin) { return Ok(None); }
    if channel >= CHANNELS {
        return Err("Invalid source request");
    }
    let Some(kind_bit) = 1u128
        .checked_shl(kind)
        .filter(|_| crate::engine::swap::trio::TrioFighter::from_kind(kind).is_some())
    else {
        return Err("This character's resources are unsupported");
    };
    // Unqualified scenes leave requests, channels and counters untouched.
    let backend = qualified_backend()?;
    {
        // A consumer polls prepare until success/error. Deliver its exact
        // request's refusal before it can resolve/requeue or read native rows.
        let state = STATE.lock();
        if let Some(refusal) = state.refusals[channel].as_ref()
            .filter(|(want, _)| want.origin == origin && want.kind == kind && state.book.is_current(want.epoch)) {
            return Err(refusal.1);
        }
    }
    let configuration=if (0x48..=0x4a).contains(&kind) {
        if channel == 2 {return Err("Mii helpers are limited to copy hats");}
        let queued={
            if let Some(c) = exact {
                if !super::mii_managed_helper::admission_ready(true) {
                    return Ok(None);
                }
                let hats = super::mii_ordinary_cpu::helper_origin_hats()
                    .ok_or("Captured helper hat tokens are unavailable")?;
                Some(crate::engine::mii::ordinary_cpu::helper_configuration(c, hats)?)
            } else {
                let state=STATE.lock();
                state.wants[channel]
                    .filter(|w|w.origin==origin&&w.kind==kind&&state.book.is_current(w.epoch)).and_then(|w|w.configuration)
            }
        };
        Some(match queued {
            Some(c) => c,
            None => {
                // Automatic lobby restoration can arrive before the new
                // lifetime's catalog and immutable role captures. This is the
                // same transient admission gate used by helper installation,
                // not a failed configuration. Keep the consumer pending until
                // capture finishes; resolve real configuration errors afterward.
                if !super::mii_managed_helper::admission_ready(true) {
                    return Ok(None);
                }
                super::mii_managed_helper::configuration(channel, kind)?
            }
        })
    } else {None};
    let wanted = {
        let mut state = STATE.lock();
        if !state.adopt(origin) { return Ok(None); }
        if state.failed & kind_bit != 0 {
            state.wants[channel] = None;
            return Err("This character's resources failed to load in this practice session");
        }
        let wanted = Want {
            origin, epoch: state.book.epoch(),
            kind,configuration,
            avoid,
        };
        { state.refusals[channel] = None; }
        state.wants[channel] = Some(wanted);
        wanted
    };
    for slot in candidates(backend).iter().copied().filter(|slot| *slot < 8 && slot_allowed(avoid, *slot)) {
        let helper = slot as usize;
        let ready = {
            let state = STATE.lock();
            let Ok(ready) = state.book.ready(helper) else {
                continue;
            };
            if state.book.key(helper).ok().flatten().map(|key| key.kind) != Some(kind)
                || state.sources[helper].is_none_or(|s|s.origin != origin || s.configuration!=wanted.configuration) {
                continue;
            }
            {
                // A portrait never shares any live lease. Hats and items skip a helper
                // only while its portrait render is still the consumer.
                let portrait = PORTRAIT_CHANNELS.contains(&channel);
                if state.leases.iter().flatten().any(|live| live.source == ready.source()
                    && (portrait || !super::mii_hud_portrait_policy::hat_may_share(
                        matches!(live.consumer, Consumer::Portrait))))
                {
                    continue;
                }
            }
            ready
        };
        // Native readiness can reenter hooks. Hold no bookkeeping mutex here.
        let Some(entry) = native_source::entry(slot) else {
            continue;
        };
        if ready.source().entry() != NativeEntry(entry as u64)
            || !usable(entry, slot, kind, backend)
        {
            continue;
        }
        if let Some(c)=wanted.configuration {
            if !super::mii_managed_helper::ready(ready,c) {continue;}
        }
        let mut state = STATE.lock();
        if !scene::PRACTICE.owns(origin) || state.wants[channel] != Some(wanted)
            || !state.book.is_current(wanted.epoch)
            || state.book.ready(helper) != Ok(ready)
        {
            continue;
        }
        let Some(index) = state.leases.iter().position(Option::is_none) else {
            state.wants[channel] = None;
            return Err("Too many live character items or abilities");
        };
        let token = match state.book.acquire(ready, holder) {
            Ok(token) => token,
            Err(_) => {
                state.wants[channel] = None;
                return Err("Character resource lease could not be acquired");
            }
        };
        state.leases[index] = Some(LiveLease {
            origin, token,
            source: ready.source(),
            consumer: Consumer::Reserved,
            settle_polls: 0,
        });
        state.wants[channel] = None;
        HAS_CONSUMERS.store(true, Ordering::Release);
        return Ok(Some(Lease { origin, token, slot, kind }));
    }
    Ok(None)
}

/// True only for an otherwise serviceable demand blocked by actual leases on
/// every created source in the selected capacity backend. Loading, native busy,
/// failed/unknown ownership and mere queued wants retain the normal timeout.
pub fn waiting_for_capacity(channel: usize) -> bool {
    unsafe {
        if channel >= CHANNELS || admission_blocked() { return false; }
        let Ok(backend) = qualified_backend() else { return false; };
        let slots = candidates(backend);
        if !third_source_backend(backend) { return false; }
        let (wanted, sources) = {
            let state = STATE.lock();
            let Some(wanted) = state.wants[channel] else {
                return false;
            };
            if pending_request(&state) != Some(wanted)
                || !capacity::source_kind(wanted.kind)
                || state.failed & (1u128 << wanted.kind) != 0
                || reservation(&state).is_none()
            {
                return false;
            }
            let mut sources = [None; crate::engine::preload::cycle_preload_capacity::SOURCE_SLOTS];
            for (i, slot) in slots.iter().copied().map(|slot| slot as usize).enumerate() {
                if slot >= state.sources.len() {continue;}
                if !backend.helpers().contains(&(slot as u32))
                    && reservation_for(&state,slot as u32).is_none() {continue;}
                let Some(source) = state.sources[slot] else {
                    return false;
                };
                if source.install.is_some()
                    || !state.book.is_current(source.token.epoch())
                    || state.book.phase(slot) != Ok(Phase::Ready)
                    || state.book.can_replace(slot) != Ok(false)
                {
                    return false;
                }
                sources[i] = Some(source);
            }
            (wanted, sources)
        };
        for (slot, source) in slots.iter().copied().zip(sources)
            .filter_map(|(slot, source)|source.map(|source|(slot,source))) {
            let Some(entry) = native_source::entry(slot) else {
                return false;
            };
            if source.token.entry() != NativeEntry(entry as u64)
                || !usable(entry, slot, source.kind, backend)
            {
                return false;
            }
        }
        if admission_blocked() {
            return false;
        }
        let state = STATE.lock();
        state.wants[channel] == Some(wanted)
            && state.book.is_current(wanted.epoch)
            && slots.iter().copied().map(|slot| slot as usize)
                .zip(sources)
                .filter_map(|(slot,source)|source.map(|source|(slot,source)))
                .all(|(slot, source)| {
                    state.sources[slot] == Some(source)
                        && state.book.phase(slot) == Ok(Phase::Ready)
                        && state.book.can_replace(slot) == Ok(false)
                })
    }
}

pub fn cancel(channel: usize) {
    let mut state = STATE.lock();
    if let Some(want) = state.wants.get_mut(channel) {
        *want = None;
    }
    if let Some(refusal) = state.refusals.get_mut(channel) {
        *refusal = None;
    }
    {
        for capacity in &mut state.capacities {capacity.stable=None;capacity.first_load=None;}
    }
}

pub fn release(lease: Lease) {
    let mut state = STATE.lock();
    state.book.release(lease.token);
    for live in &mut state.leases {
        if live.is_some_and(|live| live.token == lease.token) { *live = None; }
    }
    HAS_CONSUMERS.store(state.leases.iter().any(Option::is_some), Ordering::Release);
    drop(state);
}

fn retain(lease: Lease, consumer: Consumer) {
    let mut state = STATE.lock();
    if let Some(live) = state.leases.iter_mut().flatten().find(|live| live.origin == lease.origin && live.token == lease.token) {
        live.consumer = consumer;
    }
    drop(state);
}

pub fn retain_hat(lease: Lease, body: u32) {
    retain(lease, Consumer::Hat { body, kind: lease.kind, slot: lease.slot });
}

/// A live hat lease names this Kirby body (its copy source is retained for it).
/// Value receipt for the body-bank departure gate: a Kirby with such a lease is
/// not parked, because a parked copy source lease is unqualified. Takes the
/// source lock briefly; never call while holding the bank lock.
// Its only caller is the body bank.
pub fn hat_lease_on_body(body: u32) -> bool {
    STATE.lock().leases.iter().flatten()
        .any(|live| matches!(live.consumer, Consumer::Hat { body: id, .. } if id == body))
}

pub fn retain_item(lease: Lease, body: u32, kind: i32) {
    retain(lease, Consumer::Item { body, kind });
}

/// The portrait lease stays live until the adapter releases it or the scene departs.
pub fn retain_portrait(lease: Lease) {
    retain(lease, Consumer::Portrait);
}

pub fn portrait_lease_valid(lease: Lease, holder: Holder) -> bool {
    let state = STATE.lock();
    scene::PRACTICE.owns(lease.origin) && state.book.validate_lease(lease.token, holder)
        && state.leases.iter().flatten().any(|live| live.origin == lease.origin && live.token == lease.token)
}

pub fn portrait_ready(lease: Lease, holder: Holder) -> Option<crate::engine::swap::source_lifetime::ReadyToken> {
    let state = STATE.lock();
    if !scene::PRACTICE.owns(lease.origin) { return None; }
    state.book.leased_ready(lease.token, holder)
}

/// Renderer-specific parked admission. Created destinations require their
/// sealed exact-Mii capability and the full current source proof; being an
/// allocated slot alone never widens the ordinary helper predicate.
pub(super) unsafe fn portrait_render_ready(entry: *const u8, lease: Lease, holder: Holder) -> bool {
    if scene::receipt() != Some(lease.origin) { return false; }
    let source = {
        let state = STATE.lock();
        let Some(ready) = state.book.leased_ready(lease.token, holder) else { return false; };
        let Some(source) = state.sources.get(lease.slot as usize).copied().flatten()
            .filter(|s| s.token == ready.source() && s.install.is_none())
            else { return false; };
        source
    };
    if source.token.entry() != NativeEntry(entry as u64) { return false; }
    if let Some(destination) = source.created_destination {
        let Some(configuration) = source.configuration else { return false; };
        let Some(ready) = portrait_ready(lease, holder) else { return false; };
        let Ok(receipt) = super::mii_managed_helper::created_ready_receipt(ready, configuration)
            else { return false; };
        return receipt.destination == destination
            && qualified_backend() == Ok(Backend::Training)
            && native_source::ready_created(entry, lease.slot, source.kind, destination).is_some()
            && portrait_ready(lease, holder) == Some(ready);
    }
    super::mii_backend::current().is_some_and(|l| l.helpers().contains(&lease.slot))
        && native_source::parked_ready(entry, lease.slot, source.kind)
        && portrait_lease_valid(lease, holder)
}

/// Native copy changes retain earlier kinds' object groups. Copy loss destroys
/// their objects and clears the groups; unused native entries have key -1.
/// Read only from a freshly resolved Kirby, and retain on an unknown layout.
/// The bounds cover the roster and observed native records without allowing an
/// unexpected count to turn a frame callback into an unbounded memory walk.
pub(crate) unsafe fn retained_copy_kinds(body: *mut app::BattleObjectModuleAccessor) -> Option<u128> {
    let context = WorkModule::get_int64(body, 0x10000106) as *const u8;
    if !aligned(context) { return None; }
    let container = read::<*const u8>(context, 0x258);
    if !aligned(container) { return None; }
    let count = usize::try_from(read::<i32>(container, 0x10)).ok()?;
    if count > 128 { return None; }
    let entries = read::<*const u8>(container, 0x18);
    if count != 0 && !aligned(entries) { return None; }
    let mut kinds = 0u128;
    for index in 0..count {
        let entry = entries.add(index * 0x10);
        let key = read::<i32>(entry, 0);
        let group = read::<*const u8>(entry, 8);
        if key == -1 && group.is_null() { continue; }
        let bit = if key == -1 { 0 } else {
            1u128.checked_shl(u32::try_from(key).ok()?)?
        };
        if !aligned(group) { return None; }
        let count = usize::try_from(read::<i32>(group, 0x10)).ok()?;
        if count > 32 { return None; }
        let records = read::<*const u8>(group, 0x18);
        if count != 0 && !aligned(records) { return None; }
        for record in 0..count {
            let objects = read::<i64>(records, record * 0x348 + 0x18);
            if objects < 0 { return None; }
            if key == -1 && objects != 0 { return None; }
            if objects != 0 { kinds |= bit; break; }
        }
    }
    Some(kinds)
}

/// Called after Kirby's original frame callback, while every old source is still
/// leased. Use native full copy loss (the silent KO variant), including its
/// kind-specific cleanup, instead of clearing fields or just changing the hat.
/// This candidate requires the source-reuse/KO runtime regression before release.
pub unsafe fn clear_hat_for_switch(body: *mut app::BattleObjectModuleAccessor) -> Result<(), &'static str> {
    let origin = scene::receipt().ok_or("Kirby is still changing characters")?;
    clear_hat_in(origin, body)
}

pub unsafe fn clear_hat_in(origin: Session, body: *mut app::BattleObjectModuleAccessor)
    -> Result<(), &'static str>
{
    if scene::receipt() != Some(origin) { return Err("Kirby is still changing characters"); }
    if !WorkModule::is_flag(body, *FIGHTER_KIRBY_INSTANCE_WORK_ID_FLAG_COPY) {
        return if retained_copy_kinds(body) == Some(0) { Ok(()) }
            else { Err("Kirby's previous copy is still being cleared") };
    }
    let Some(before) = retained_copy_kinds(body) else {
        return Err("Kirby's previous copy resources are not ready");
    };
    let entry = WorkModule::get_int(body, *FIGHTER_INSTANCE_WORK_ID_INT_ENTRY_ID);
    let object = crate::runtime::compat::common::try_get_fighter_object(entry)
        .filter(|object| {
            let object = &(*object.as_ptr()).battle_object;
            crate::model::entry_cells::cleanup_identity_matches(
                body as usize, (*body).battle_object_id,
                object.module_accessor as usize, object.battle_object_id)
        })
        .ok_or("Kirby is still changing characters")?;
    let base = super::BASE.load(Ordering::Acquire);
    // Seam row `sources.kirby_copy_clear` (Called). The `character_sources` group is authoritative (SEAMS-ALL):
    // the row decides; the 4-word check is the shadow compare. One check per user request, not per frame.
    if base == 0 || !crate::runtime::seams::seam_install::site("sources.kirby_copy_clear",
        std::slice::from_raw_parts((base + 0xb96770) as *const u32, 4)
            == [0xd10243ff, 0xa9036ffc, 0xa90467fa, 0xa9055ff8])
    { return Err("Native Kirby copy cleanup is unavailable for this game build"); }
    let clear: unsafe extern "C" fn(*mut app::Fighter, i32) =
        std::mem::transmute(base + 0xb96770);
    // The P1 sweep can run later in this same frame. Pin through that sweep and
    // the next one if this request is cancelled before its next Kirby callback.
    {
        let mut state = STATE.lock();
        for live in state.leases.iter_mut().flatten() {
            if matches!(live.consumer, Consumer::Hat { body: id, .. }
                if id == (*body).battle_object_id) { live.settle_polls = 2; }
        }
    }
    if scene::receipt() != Some(origin) { return Err("Kirby is still changing characters"); }
    clear(object.as_ptr(), 0);
    if scene::receipt() != Some(origin) { return Err("Kirby is still changing characters"); }
    let after = retained_copy_kinds(body);
    crate::engine::compat::logging::diagnostic(format_args!(
        "[KirbyHats] native cleanup body=0x{:x} groups_before=0x{:x} groups_after={:?}",
        (*body).battle_object_id, before, after));
    if WorkModule::is_flag(body, *FIGHTER_KIRBY_INSTANCE_WORK_ID_FLAG_COPY)
        || after != Some(0)
    { return Err("Kirby's previous copy is still being cleared"); }
    Ok(())
}

/// Recheck on a later Kirby callback before preparing a replacement. Native
/// cleanup has returned and had a frame to settle; no new copy owns these leases.
/// `leases_released` belongs to the same unstarted pending request/body.
/// A waiting request may have acquired its replacement hat lease after this finished.
pub unsafe fn finish_hat_clear(body: *mut app::BattleObjectModuleAccessor, leases_released: bool)
    -> Result<(), &'static str>
{
    if WorkModule::is_flag(body, *FIGHTER_KIRBY_INSTANCE_WORK_ID_FLAG_COPY)
        || retained_copy_kinds(body) != Some(0)
    { return Err("Kirby's previous copy is still being cleared"); }
    // Native copy state must still be validated before skipping completed work.
    if leases_released { return Ok(()); }
    let mut state = STATE.lock();
    let mut released = 0;
    for index in 0..LEASES {
        let Some(live) = state.leases[index] else { continue; };
        if matches!(live.consumer, Consumer::Hat { body: id, .. }
            if id == (*body).battle_object_id)
        {
            state.book.release(live.token);
            state.leases[index] = None;
            released += 1;
        }
    }
    HAS_CONSUMERS.store(state.leases.iter().any(Option::is_some), Ordering::Release);
    if released != 0 {
        crate::engine::compat::logging::diagnostic(format_args!(
            "[KirbyHats] cleanup settled body=0x{:x} released={}",
            (*body).battle_object_id, released));
    }
    Ok(())
}

// At most one group walk per P1/CPU Kirby in this callback, even when several
// old hats retain leases. No pointer or observation survives the callback.
type HatObservation = Option<(u32, Option<u128>)>;

unsafe fn consumer_alive(consumer: Consumer, hats: &mut [HatObservation; 2]) -> bool {
    let (id, category) = match consumer {
        Consumer::Reserved => return true,
        // Released by the portrait adapter after the queue drains, or by scene departure.
        Consumer::Portrait => return true,
        Consumer::Hat { body, .. } => (body, *BATTLE_OBJECT_CATEGORY_FIGHTER),
        Consumer::Item { body, .. } => (body, *BATTLE_OBJECT_CATEGORY_ITEM),
    };
    if !sv_battle_object::is_active(id) { return false; }
    let body = sv_battle_object::module_accessor(id);
    if body.is_null() || app::utility::get_category(&mut *body) != category { return false; }
    match consumer {
        Consumer::Reserved => true,
        Consumer::Portrait => true,
        Consumer::Item { kind, .. } => app::utility::get_kind(&mut *body) == kind,
        Consumer::Hat { kind, slot, .. } => {
            if app::utility::get_kind(&mut *body) != *FIGHTER_KIND_KIRBY { return false; }
            // Keep both old and new sources across native copy reconstruction.
            if WorkModule::is_flag(body, *FIGHTER_KIRBY_INSTANCE_WORK_ID_FLAG_COPY_ON_START)
                || (WorkModule::is_flag(body, *FIGHTER_KIRBY_INSTANCE_WORK_ID_FLAG_COPY)
                    && WorkModule::get_int(body, *FIGHTER_KIRBY_INSTANCE_WORK_ID_INT_COPY_CHARA) as u32 == kind
                    && WorkModule::get_int(body, *FIGHTER_KIRBY_INSTANCE_WORK_ID_INT_COPY_CHARA_SLOT_NO) as u32 == slot)
            { return true; }
            let observed = if let Some((_, kinds)) = hats.iter().flatten().find(|(seen, _)| *seen == id) {
                *kinds
            } else if let Some(observation) = hats.iter_mut().find(|seen| seen.is_none()) {
                let kinds = retained_copy_kinds(body);
                *observation = Some((id, kinds));
                kinds
            } else {
                None // Another live body is departing; wait for native destruction.
            };
            observed.is_none_or(|kinds| kinds & (1u128 << kind) != 0)
        }
    }
}

fn f9_hat_release(how: crate::model::parked_entries::Release) -> crate::engine::preload::hat_slots::Release {
    match how {
        crate::model::parked_entries::Release::Retired => crate::engine::preload::hat_slots::Release::Retired,
        crate::model::parked_entries::Release::Promoted => crate::engine::preload::hat_slots::Release::Promoted,
    }
}

/// HUD publication and a Promoted release. Not a Reload.
unsafe fn f9_publish(origin: Session, decision: crate::model::parked_entries::Decision) {
    for publish in decision.publish.into_iter().flatten() {
        if scene::receipt() != Some(origin) { return; }
        crate::runtime::roster::f9_gate::mark_promoted(publish.owner);
        if let Some(entry) = native_source::entry(publish.owner) {
            super::refresh_hud_in(origin, entry, publish.owner, publish.kind);
        }
    }
    if let Some(how) = decision.release_now {
        let _ = ENTRY3_BORROW.lock().release(f9_hat_release(how));
    }
}

fn f9_thrown(slot: u32) -> Option<u32> {
    let state = STATE.lock();
    state.leases.iter().flatten().find_map(|live| {
        if live.source.slot() as u32 != slot {
            return None;
        }
        match live.consumer {
            Consumer::Item { body, .. } => Some(body),
            _ => None,
        }
    })
}

/// The parked body on `slot`, or empty when the entry is not readable.
unsafe fn f9_body(slot: u32) -> crate::model::parked_entries::Body {
    match native_source::entry(slot) {
        Some(entry) => f9_body_of(entry, slot),
        None => crate::model::parked_entries::Body::Empty,
    }
}

/// `entry` is the fighter entry for `slot`, or null. The body cell is read only
/// when `+0x4150` publishes cell 0; `parked_ready` then decides Ready. An
/// unpublished entry is in flight only while this plugin's own install on that
/// slot is (the book's Loading phase), never from its loader byte, which is
/// residue on an entry nothing installed (Eden covrest-04/05).
unsafe fn f9_body_of(entry: *const u8, slot: u32) -> crate::model::parked_entries::Body {
    let (aligned_entry, installed) = if aligned(entry) {
        (true, read::<u64>(entry, 0x4150))
    } else {
        (false, 0)
    };
    let own_load_in_flight = || STATE.lock().book.phase(slot as usize) == Ok(Phase::Loading);
    crate::model::parked_entries::classify_parked_body(aligned_entry, installed, own_load_in_flight, || unsafe {
        let body = read::<*const u8>(entry, 0x4160);
        if !aligned(body) {
            return None;
        }
        let kind = read::<u32>(body, 0xc);
        let id = read::<u32>(body, 8);
        Some((id, kind, native_source::parked_ready(entry, slot, kind)))
    })
}

/// One observation of No. of CPUs from the loader callback. The first change in a scene only
/// records the count. A raise publishes when the pause menu is already closed, and always
/// withholds a Reload of entry 2 or 3 until a later frame.
unsafe fn f9_note(origin: Session) {
    let quantity = native_source::training_cpu_quantity();
    let seen = crate::runtime::roster::f9_gate::observe_quantity(origin, quantity);
    if !seen.changed || seen.previous.is_none() {
        return;
    }
    let seats = match seen.fixed {
        [Some(entry2), Some(entry3)] => Some(crate::model::parked_entries::Seats { entry2, entry3 }),
        _ => None,
    };
    let borrowed_kind = ENTRY3_BORROW.lock().current().map(|borrow| borrow.kind);
    let kirby_has_copy = crate::runtime::compat::common::try_get_module_accessor(
        crate::runtime::compat::common::consts::FighterId::Player,
    )
    .is_some_and(|body| WorkModule::is_flag(body, *FIGHTER_KIRBY_INSTANCE_WORK_ID_FLAG_COPY));
    let facts = crate::model::parked_entries::CountFacts {
        previous: seen.previous,
        quantity,
        borrowed_kind,
        entry2: f9_body(2),
        entry3: f9_body(3),
        seats,
        thrown_from_entry3: f9_thrown(3),
        kirby_has_copy,
    };
    let decision = crate::model::parked_entries::on_count(facts);
    let pause = crate::runtime::ui::state::PAUSE_ACTIVE.load(Ordering::Acquire);
    crate::runtime::roster::f9_gate::begin_raise(origin, decision, crate::runtime::roster::cycle_preload::frame(), pause);
    if !pause {
        f9_publish(origin, decision);
    }
}

unsafe fn f9_cutover(origin: Session, after: crate::model::parked_entries::After) {
    let Some(cut) = after.cutover else { return };
    if cut.clear_hat {
        if let Some(body) = crate::runtime::compat::common::try_get_module_accessor(
            crate::runtime::compat::common::consts::FighterId::Player,
        ) {
            if scene::receipt() == Some(origin) && clear_hat_in(origin, body).is_ok() {
                if let Some(kind) = cut.copy_kind {
                    if scene::receipt() != Some(origin) { return; }
                    crate::runtime::state_natives::kirby_copy_setup(body as usize, after.slot as i32, kind as i32);
                }
            }
        }
    }
    if let Some(id) = cut.item {
        let manager = crate::runtime::state_natives::item_manager();
        if manager != 0 && scene::receipt() == Some(origin) {
            crate::runtime::state_natives::item_remove(manager, id);
        }
    }
}

/// Player 1's frame, after the loader callbacks of the previous frame. Applies a paused raise's
/// publication on the close, and arms the queued Reload only on a frame after that.
unsafe fn f9_player_frame(origin: Session) {
    let frame = crate::runtime::roster::cycle_preload::frame();
    let pause = crate::runtime::ui::state::PAUSE_ACTIVE.load(Ordering::Acquire);
    match crate::runtime::roster::f9_gate::poll(origin, frame, pause) {
        crate::runtime::roster::f9_gate::Step::Wait => {}
        crate::runtime::roster::f9_gate::Step::Activate => f9_publish(origin, crate::runtime::roster::f9_gate::decision()),
        crate::runtime::roster::f9_gate::Step::Reload => {
            for after in crate::runtime::roster::f9_gate::armed().into_iter().flatten() {
                if let Some(how) = after.release {
                    let _ = ENTRY3_BORROW.lock().release(f9_hat_release(how));
                }
                f9_cutover(origin, after);
            }
        }
    }
    if !pause && scene::receipt() == Some(origin) {
        f9_reproof(origin);
    }
}

/// Reading B (primary 2026-11-08 16:44Z; Eden covrest-11): a seat the game activated and parked again keeps its
/// identity but not its Mii record bytes, and the Mii owners refuse every snapshot until its Mii proof is taken again.
/// Once a promoted seat is parked (its entry above No. of CPUs) and parked ready, re-record it. A seat with no exact
/// Mii keeps its proof (its helper proof matched in covrest-11).
unsafe fn f9_reproof(origin: Session) {
    let quantity = native_source::training_cpu_quantity();
    for slot in [2u32, 3] {
        if !crate::runtime::roster::f9_gate::reproof_pending(slot) || quantity.is_none_or(|count| slot <= count) {
            continue;
        }
        let seat = {
            let state = STATE.lock();
            state.sources[slot as usize]
                .filter(|source| source.origin == origin && state.book.is_current(source.token.epoch()))
                .and_then(|source| Some((state.book.ready(slot as usize).ok()?, source.configuration?)))
        };
        let Some((ready, configuration)) = seat else {
            crate::runtime::roster::f9_gate::clear_reproof(slot);
            continue;
        };
        match super::mii_managed_helper::reproof_parked(ready, configuration) {
            Ok(None) => {}
            Ok(Some((descriptor, record))) => {
                crate::runtime::roster::f9_gate::clear_reproof(slot);
                crate::engine::compat::logging::diagnostic(format_args!(
                    "[CharacterSources] F9 seat proof slot={} descriptor_changed={} record_changed={}",
                    slot, descriptor, record
                ));
            }
            Err(reason) => {
                crate::runtime::roster::f9_gate::clear_reproof(slot);
                crate::engine::compat::logging::diagnostic(format_args!(
                    "[CharacterSources] F9 seat proof kept slot={} reason={}",
                    slot, reason
                ));
            }
        }
    }
}

/// Once on the current P1 frame, not once per helper or per fighter. Thrown
/// items retain their lease until their actual native item object ends.
pub unsafe fn on_frame(body: *mut app::BattleObjectModuleAccessor) {
    if crate::runtime::compat::common::try_get_module_accessor(crate::runtime::compat::common::consts::FighterId::Player)
        == Some(body)
    {
        if let Some(origin) = scene::receipt() { f9_player_frame(origin); }
    }
    if !HAS_CONSUMERS.load(Ordering::Acquire) { return; }
    if crate::runtime::compat::common::try_get_module_accessor(crate::runtime::compat::common::consts::FighterId::Player)
        != Some(body) { return; }
    let mut state = STATE.lock();
    let mut hats = [None; 2];
    for index in 0..LEASES {
        let Some(mut live) = state.leases[index] else { continue; };
        if live.settle_polls != 0 {
            live.settle_polls -= 1;
            state.leases[index] = Some(live);
            continue;
        }
        // An issued hat, item or render may still hold its native resource
        // when practice closes without native destruction. Its old lease
        // cannot authorize new work; only the actual consumer releases it.
        if !consumer_alive(live.consumer, &mut hats) {
            state.book.release(live.token);
            state.leases[index] = None;
        }
    }
    HAS_CONSUMERS.store(state.leases.iter().any(Option::is_some), Ordering::Release);
    drop(state);
}

pub fn scene_changed() {
    crate::runtime::roster::f9_gate::reset();
    super::mii_managed_helper::depart();
    // LOG-REFUSED: refusal lines are bounded per scene.
    *MEMORY_REFUSED.lock() = [[0; 4]; 8];
    {
        *PAUSE.lock() = crate::model::pause_helper::Ledger::new();
    }
    let mut state = STATE.lock();
    let mut registry = coexist::registry();
    state.intent_owner = None;
    state.wants = [None; CHANNELS];
    state.preload = [None; crate::runtime::roster::cycle_preload::MAX_TARGETS];
    state.preload_failed = 0;
    state.preload_settled = false;
    state.preload_limit = 0;
    { state.refusals = [None; CHANNELS]; }
    state.leases = [None; LEASES];
    state.failed = 0;
    {
        for capacity in &mut state.capacities {capacity.stable=None;capacity.attempted=None;capacity.first_load=None;}
        // Keep the old reservation until both actual native boundaries arrive.
        state.creation_hold = None;
        state.give_back = None;
        state.reported_give_back = ReportedMarks::EMPTY;
    }
    state
        .book
        .depart_scene()
        .expect("native scene epoch exhausted");
    {
        for slot in 0..state.sources.len() {
            let helper = state.sources[slot].map_or(coexist::helpers::Helper::Unmanaged,
                |source| coexist::helpers::Helper::Unavailable { token: source.token, phase: Phase::Departed });
            registry.source(state.book.epoch(), slot, helper);
        }
        drop(registry);
    }
    HAS_CONSUMERS.store(false, Ordering::Release);
    // In-flight native loads stay owned until their callback completes or the
    // real native destructor runs. No old intent is published after departure.
    drop(state);
    crate::runtime::roster::cycle_preload::scene_end();
}

/// Finish a load this entry already owns. True means this callback must not
/// start another install. Pending Mii completion reaches the normal tick commit;
/// a SourceBook complete() failure keeps the previous tick copy.
unsafe fn service_owned(_ctx: &ServiceEntryContext, entry: *mut u8, slot: u32) -> bool {
    let is_capacity=is_capacity_entry(entry,slot);
    let index = slot as usize;
    let (original, departed) = {
        let state = STATE.lock();
        let Some(source) = state.sources[index] else {
            return false;
        };
        if source.token.entry() != NativeEntry(entry as u64) {
            return true;
        }
        if source.install.is_none() {
            return state.book.phase(index) == Ok(Phase::Departed);
        }
        (source, !scene::PRACTICE.owns(source.origin) || !state.book.is_current(source.token.epoch()))
    };
    if original.configuration.is_some()
        && super::mii_managed_helper::retained_terminal(original.token) {
        return true;
    }
    let mut source = original;
    source.ticks = source.ticks.saturating_add(1);
    if let Some(stamp)=source.measurement.as_mut() {stamp.frame(false);}
    let native_done = match source.created_destination {
        Some(destination) => native_source::parked_created_ready(entry, slot, source.kind, destination),
        None => native_source::parked_ready(entry, slot, source.kind),
    };
    let native_ready = || native_source::ready(entry, slot, source.kind);
    let capacity_observation = if is_capacity {
        let state = STATE.lock();
        (
            reservation_for(&state,slot),
            state
                .capacities[capacity_index(slot)]
                .load
                .filter(|(token, _)| *token == source.token)
                .map(|(_, before)| before),
        )
    } else {
        (None, None)
    };
    let complete = if is_capacity {
        // Scene departure never releases a pending created-entry load: full
        // acceptance or its actual destructor does. A load native has completed
        // whose proof never holds ends at `source_load::verdict` (FAIL 2).
        !departed
            && native_done
            && capacity_observation
                .0
                .zip(capacity_observation.1)
                .is_some_and(|(owner, before)| {
                        if let Some(destination) = source.created_destination {
                            return capacity::loaded_created(_ctx, entry, owner, before, source.kind, destination);
                        }
                        capacity::loaded(_ctx, entry, owner, before, source.kind)
                })
    } else {
        native_done && (departed || native_ready().is_some())
    };
    let complete = complete && source.created_descriptor
        .is_none_or(|expected| read::<[u8; 0x70]>(entry, 0) == expected);
    let stalled = if is_capacity && source.ticks == STALL_TICKS {
        Some(capacity::stalled_checks(
            _ctx,
            entry,
            capacity_observation.0,
            capacity_observation.1,
            source.kind,
        ))
    } else {
        None
    };
    // FAIL 2: on a created entry, native completion is the entry's own actor,
    // control and archive readiness beside `native_done`. Read only at the bound.
    let entry_ready = is_capacity && native_done && source.ticks >= STALL_TICKS
        && capacity_observation.0.is_some_and(|owner| {
            if let Some(destination)=source.created_destination {
                return capacity::ready_created(owner,entry,source.kind,destination);
            }
            capacity::ready(owner, entry, source.kind)
        });
    let ready_actors = (is_capacity && complete).then(|| capacity::actors_at(entry, slot, source.kind)).flatten();
    let complete = complete && (!is_capacity || ready_actors.is_some());
    let mii_completion=if source.configuration.is_some() && complete && !departed {
        match super::mii_managed_helper::completed_details(source.token,source.ticks) {
            Ok(proof)=>proof,Err(reason)=>{
                super::mii_managed_helper::refuse_completion(source.token,reason);
                return true;
            }
        }
    } else {None};
    let mii_proof = mii_completion.as_ref().map(|completion| completion.mii);
    let complete=complete && (source.configuration.is_none() || mii_proof.is_some());
    let proof = if complete && !departed {
        let observed = {
            if is_capacity { mii_completion.as_ref().map(|completion| completion.proof) }
            else { coexist::helpers::observe(entry as usize, slot) }
        };
        observed.filter(|proof| {
            if mii_proof.is_some() {
                return source.original.is_some_and(|old|coexist::helpers::OriginalRow {
                    index:proof.original.index,..old}==proof.original);
            }
            Some(proof.original)==source.original
        })
    } else { None };
    if mii_proof.is_some() && proof.is_none() {
        super::mii_managed_helper::refuse_completion(source.token,"managed original row/provenance changed at completion");
        return true;
    }
    let complete=complete && (source.configuration.is_none() || proof.is_some());
    let mut state = STATE.lock();
    if state.sources[index] != Some(original) {
        return true;
    }
    if !source.install.is_some_and(|token| INSTALL.owns(token)) { return true; }
    let mut registry = (complete || (native_done && source.ticks >= STALL_TICKS && !departed))
        .then(coexist::registry);
    let departed = !scene::PRACTICE.owns(source.origin) || !state.book.is_current(source.token.epoch());
    let mut finished = None;
    let mut event = None;
    if complete && (!is_capacity || !departed)
        && (source.configuration.is_none() || !departed) {
        if !departed {
            if state.book.complete(source.load).is_err() { return true; }
            event = Some("ready");
        }
        finished = source.install.take();
    } else {
        // One rule for both helper kinds: native completed and the managed proof
        // still fails at the bound -> fail the load and release INSTALL; native
        // not completed -> keep the token and report once (FAIL 2).
        let unfinished = Unfinished {
            ticks: source.ticks, native_done, entry_ready, departed,
            created: is_capacity, exact_mii: source.configuration.is_some(),
        };
        match verdict(unfinished) {
            Verdict::Fail => {
                if state.book.fail(source.load).is_ok() {
                    finished = source.install.take();
                    // A native helper without usable resources retires the kind for the
                    // scene; a created entry's failed scene proof fails only this attempt,
                    // and the planner retries the kind (`Unfinished::fails_kind`).
                    if unfinished.fails_kind() {
                        state.failed |= 1u128 << source.kind;
                        for want in &mut state.wants {
                            if want.is_some_and(|want| want.kind == source.kind) {
                                *want = None;
                            }
                        }
                    }
                    event = Some(if is_capacity { STALL_FAILED } else { NATIVE_WITHOUT_RESOURCES });
                }
            }
            Verdict::Retain => event = Some(STALL_RETAINED),
            Verdict::Wait => {}
        }
    }
    if complete && !departed && source.configuration.is_some() {
        // Only a completed selector transaction can advance this managed row's index anchor.
        // The visible roles' immutable saved-original snapshots remain untouched.
        source.original=proof.map(|p|p.original);
    }
    state.sources[index] = Some(source);
    {
        if let Some(registry) = registry.as_mut() {
            let ready = state.book.ready(index);
            let helper = match (ready, state.book.key(index), proof) {
                (Ok(ready),Ok(Some(key)),Some(proof))
                    if !departed && ready.source()==source.token && proof.kind==key.kind
                        && proof.costume==key.costume && mii_proof.is_some() =>
                    coexist::helpers::Helper::Ready {ready,key,proof},
                (Ok(ready), Ok(Some(key)), Some(proof))
                    if !departed && ready.source() == source.token && proof.kind == key.kind
                        && proof.costume == key.costume && !(0x48..=0x4a).contains(&key.kind) =>
                    coexist::helpers::Helper::Ready { ready, key, proof },
                _ => coexist::helpers::Helper::Unavailable { token: source.token,
                    phase: state.book.phase(index).expect("registered source slot") },
            };
            registry.source(state.book.epoch(), index, helper);
            if matches!(helper,coexist::helpers::Helper::Ready {..}) {
                if let Some(ordinal)=registry.helpers.ordinal(index) {registry.helpers.miis[ordinal]=mii_proof;}
                if let Some(ordinal)=registry.helpers.created_ordinal(index) {
                    registry.helpers.created_miis[ordinal] = mii_completion.as_ref()
                        .and_then(|completion| completion.created)
                        .filter(|receipt| receipt.source == source.token
                            && Some(receipt.mii.configuration) == source.configuration);
                }
            }
        }
        drop(registry);
    }
    if finished.is_some() && source.configuration.is_some() {
        super::mii_managed_helper::release(source.token);
    }
    if is_capacity && finished.is_some() {
        state.capacities[capacity_index(slot)].load = None;
        if event == Some("ready") {
            let count = ready_actors.map_or(0, |actors| actors.count());
            state.capacities[capacity_index(slot)].observation.ready_actors =
                state.capacities[capacity_index(slot)].observation.ready_actors.saturating_add(count);
            { state.capacities[capacity_index(slot)].observation.current_actors = ready_actors; }
        }
    }
    drop(state);
    if is_capacity && event == Some("ready") {
        crate::engine::compat::logging::diagnostic(format_args!(
            "[ManagedSourceCleanup] canonical ready source={:?} kind=0x{:x} actors={:x?}",
            source.token, source.kind, ready_actors));
    }
    if event==Some("ready") {
        if let Some(proof)=mii_proof {
            crate::engine::compat::logging::diagnostic(format_args!("[MiiHelper] exact parked completion source={:?} proof={:?}",source.token,proof));
        }
    }
    if let Some(token) = finished {
        finish_install(token, "managed source completion");
        if let Some(stamp)=source.measurement {
            stamp.finish(u32::from(source.ticks),if departed {crate::engine::preload::preload_metrics::Outcome::Departed}
                else if event==Some("ready") {crate::engine::preload::preload_metrics::Outcome::Ready}
                else {crate::engine::preload::preload_metrics::Outcome::Failed},metrics());
        }
        note_preload_settled();
        if event == Some("ready") {
            log_helper_memory(slot, source.kind, source.memory_committed);
        }
    }
    if let Some(event) = event {
        // The bound's checks, with what differed from the commit-time scene and input rows
        // (FAIL 2: names the other owner's change), then the verdict.
        if let Some(checks) = stalled.filter(|_| matches!(event, STALL_RETAINED | STALL_FAILED)) {
            crate::engine::compat::logging::diagnostic(format_args!(
                "[CharacterSources] stalled slot={} kind=0x{:x} ticks={} reservation={} preflight={} owned={} snapshot={:?} scene={:?} original_resources={:?} inputs={:?} ready={:?} native_done={} departed={} entry_ready={} scene_diff_hex={:x?} input_rows_hex={:x?} input_fields_equal={:?} changed_rows={:x?}; {}",
                slot, source.kind, source.ticks, checks.reservation, checks.preflight, checks.owned,
                checks.snapshot, checks.scene, checks.original_resources, checks.inputs,
                checks.ready, native_done, departed, entry_ready, checks.scene_diff, checks.input_rows,
                checks.input_fields_equal, checks.changed_rows,
                event.strip_prefix("stalled; ").unwrap_or(event)));
            return true;
        }
        crate::engine::compat::logging::diagnostic(format_args!(
            "[CharacterSources] {} slot={} kind=0x{:x} ticks={}",
            event, slot, source.kind, source.ticks
        ));
    }
    true
}

/// Only a proven configuration mismatch retires an unsubmitted exact intent.
/// Keep a per-channel receipt so its consumer observes Err instead of requeueing.
fn refuse_want(wanted: Want, slot: u32, reason: &'static str) {
    let mut state = STATE.lock();
    if !scene::PRACTICE.owns(wanted.origin) { return; }
    let mut refused = false;
    for channel in 0..CHANNELS {
        if state.wants[channel] == Some(wanted) {
            state.wants[channel] = None;
            state.refusals[channel] = Some((wanted, reason));
            refused = true;
        }
    }
    drop(state);
    if refused {
        crate::engine::compat::logging::diagnostic(format_args!(
            "[MiiHelper] admission refused slot={} epoch={:?} kind={:#x} reason={}",
            slot, wanted.epoch, wanted.kind, reason));
    }
}

fn slot_allowed(avoid: u8, slot: u32) -> bool {
    super::mii_hud_portrait_policy::slot_may_install(avoid, slot)
}



fn pending_request(state: &State) -> Option<Want> {
    pending_request_for(state, None, false)
}

/// The first unsatisfied want this slot may install. An avoided slot neither
/// satisfies the want nor installs it. `slot == None` is the previous global walk.
fn pending_request_for(state: &State, slot: Option<u32>, menu_open: bool) -> Option<Want> {
    // Exact portrait requests depend on the loaded fighter, not menu preferences.
    // Hats/items still wait for menu close, even when a hat carries a Mii payload.
    // Filter before finding a want so a pending hat cannot hide a portrait.
    state.wants.iter().enumerate().filter_map(|(channel, want)| {
        want.filter(|want| scene::PRACTICE.owns(want.origin) && super::mii_hud_portrait_policy::source_channel_admitted(
            channel, want.configuration.is_some(), menu_open))
    }).find(|want| {
        slot.is_none_or(|slot| super::mii_hud_portrait_policy::slot_may_install(want.avoid, slot))
            && state.book.is_current(want.epoch) && !state.sources.iter().flatten().any(|source|
            source.origin == want.origin && source.kind == want.kind && source.configuration==want.configuration
                && super::mii_hud_portrait_policy::slot_may_install(want.avoid, source.token.slot() as u32)
                && state.book.is_current(source.token.epoch())
                && state.book.phase(source.token.slot()) != Ok(Phase::Failed))
    })
}


fn ready_still_requested(state: &State, index: usize) -> bool {
    state.book.phase(index) == Ok(Phase::Ready) && state.sources[index].is_some_and(|source|
state.wants.iter().flatten().any(|want|
            want.origin == source.origin && scene::PRACTICE.owns(want.origin)
                && super::mii_hud_portrait_policy::slot_may_install(want.avoid, index as u32)
                && want.kind == source.kind && want.configuration==source.configuration))
}

/// Hard gates apply to every source. Only an exact portrait may pass the
/// separate mod-menu gate; it never relaxes native UI, save/preview ownership,
/// native readiness, or the single installer. Also used by the portrait wait
/// budget so deliberately deferred acquisition cannot expire during playback.
unsafe fn admission_blocker() -> Option<&'static str> {
    if INSTALL.active() { Some("another source install") }
    else if !crate::runtime::compat::common::is_ready_go() { Some("ready-go") }
    else if super::lobby::native_ui_busy() { Some("native UI") }
    else if super::training::save_states::is_loading() { Some("save-state restore") }
    else if super::training::recording_or_playback() { Some("recording or playback") }
    else if crate::engine::rr_host::previewing() { Some("replay preview") }
    else { None }
}

pub unsafe fn portrait_admission_blocker() -> Option<&'static str> {
    admission_blocker()
}

unsafe fn admission_blocked() -> bool {
    admission_blocker().is_some() || super::menu::captures_input()
}

unsafe fn visible_ready(backend: Backend) -> bool {
    let [left, right] = backend.visible();
    let Some(first) = native_source::entry(left) else { return false; };
    let Some(second) = native_source::entry(right) else { return false; };
    if backend.waiting() && first == second { return false; }
    ready_forms(first, left).is_some() && ready_forms(second, right).is_some()
}

/// Training's first install still requires outer 0, guard 0, this entry, and
/// visible 0/1. Its later installs require parked_ready of the managed kind.
/// A waiting first install also requires loader 14 and parked_ready of descriptor
/// +0x18. Every new waiting install requires distinct ready 0/4 and the witnessed
/// manager shape before any selection-table read.
unsafe fn native_admission(
    entry: *const u8, slot: u32, backend: Backend, managed: Option<u32>,
) -> bool {
    if let Some(kind) = managed {
        if !native_source::parked_ready(entry, slot, kind) { return false; }
        if backend.waiting() && !visible_ready(backend) { return false; }
    } else {
        if read::<u8>(entry, 0x5920) != 0 || read::<u8>(entry, 0x5935) != 0 { return false; }
        if backend.waiting() && read::<u8>(entry, 0x591c) != 14 { return false; }
        if native_source::entry(slot) != Some(entry) { return false; }
        if !visible_ready(backend) { return false; }
        if backend.waiting()
            && !native_source::parked_ready(entry, slot, read::<u32>(entry, 0x18))
        { return false; }
    }
    !backend.waiting() || waiting_layout(entry, slot, backend)
}

fn helpers_unavailable(state: &State, backend: Backend) -> bool {
    backend.helpers().iter().copied().all(|slot| {
        let index = slot as usize;
        ready_still_requested(state, index) || state.book.can_replace(index) != Ok(true)
    })
}

#[derive(Clone,Copy,PartialEq,Eq)]
struct CreationIntent {extra:u32,wanted:Want,speculative:bool}

/// One shared admission policy for every additional helper. A requested cache
/// count never makes an unowned native entry usable.
fn creation_intent(state:&State,backend:Backend,speculative:bool)->Option<CreationIntent> {
    use crate::engine::preload::cycle_preload_capacity as policy;
    let settings=crate::runtime::roster::cycle_preload_config::snapshot();
    let slots = settings.slots;
    let slots = super::body_bank::helper_budget(slots);
    let limit=policy::target_count_with_waiting(slots,backend,true,
        true,true,true);
    if !speculative {
        if limit<=policy::BASE_HELPERS {return None;}
        let wanted=pending_request(state)?;
        let extra=policy::extra_slots(backend)[0] as u32;
        let owner=&state.capacities[capacity_index(extra)];
        return (third_source_backend(backend) && helpers_unavailable(state,backend)
            && owner.reservation.is_none() && owner.attempted!=Some(wanted.epoch)
            && if want_exact(wanted) { created_exact_supported(backend) }
                else { capacity::source_kind(wanted.kind) })
            .then_some(CreationIntent {extra,wanted,speculative});
    }
    if state.wants.iter().any(Option::is_some) {return None;}
    // P-HOT §5.1: as many created entries as the plan needs by purpose; the hats are not cut to the fighter
    // remainder that `limit` carries (rc6-hot-xps1 hs06).
    let (position,extra)=policy::extra_slots(backend).iter().copied().enumerate()
        .take(created_allowance(state,backend))
        .find(|(_,slot)|state.capacities[capacity_index(*slot as u32)].reservation.is_none())?;
    let owner=&state.capacities[capacity_index(extra as u32)];
    if owner.attempted==Some(state.book.epoch()) {return None;}
    // Existing helpers must first be filled or actively leased. Never create a
    // new native owner merely because an existing free helper has not run yet.
    // One whose purpose view admits no plan target can never be filled by it.
    // Primary 2026-11-09 09:47Z (Eden final-xps-hot hs06): a parked F9 seat holding its own seat member is filled too
    // (`hat_slots::creation_filled`); reading A keeps that member outside a hats-only plan.
    for slot in candidates(backend).iter().copied().take(backend.helpers().len()+position) {
        let view=helper_view(state,slot);
        let filled=state.sources[slot as usize].is_some_and(|source|crate::engine::preload::hat_slots::creation_filled(
            state.book.is_current(source.token.epoch()) && state.book.phase(slot as usize)==Ok(Phase::Ready),
            state.preload.iter().flatten().any(|want|want.kind==source.kind && want.configuration==source.configuration),
            state.book.can_replace(slot as usize)==Ok(true),
            parked_seat_view(state,slot,&view)
                && view.iter().flatten().any(|want|want.kind==source.kind && want.configuration==source.configuration)));
        if crate::engine::preload::hat_slots::holds_back_creation(view,filled) {return None;}
    }
    // Exact Miis use the separately qualified Training destination capability.
    let wanted=state.preload.iter().copied().flatten().filter(|w| scene::PRACTICE.owns(w.origin)).find(|want|
        (if want_exact(*want) { created_exact_supported(backend) } else { capacity::source_kind(want.kind) })
        && !state.sources.iter().enumerate().any(|(slot,source)|
            source.is_some_and(|source|source.origin == want.origin && source.kind==want.kind && source.configuration==want.configuration
                && state.book.is_current(source.token.epoch()) && state.book.phase(slot)!=Ok(Phase::Failed))))?;
    Some(CreationIntent {extra:extra as u32,wanted,speculative})
}

/// Retain the native claim until real retirement, including a failed post-call
/// qualification. Each slot has one attempt per scene and serializes via INSTALL.
unsafe fn create_capacity(origin: Session, ctx:&ServiceEntryContext,entry:*const u8,slot:u32,intent:CreationIntent) {
    let grace = if intent.speculative {
        let Some(generation) = crate::runtime::roster::cycle_preload::speculative_admission() else { return; };
        Some(generation)
    } else { None };
    let Ok(backend)=qualified_backend() else {return;};
    let helpers=backend.helpers();
    if !helpers.contains(&slot) || !candidates(backend).contains(&intent.extra)
        || admission_blocker().is_some()
        || super::menu::captures_input() {return;}
    let index=capacity_index(intent.extra);
    let wanted=intent.wanted;
    if wanted.origin != origin || scene::receipt() != Some(origin) { return; }
    {let state=STATE.lock();
     if !scene::PRACTICE.owns(origin) || creation_intent(&state,backend,intent.speculative)!=Some(intent) {return;}}
    let before=match capacity::preflight_checked(ctx,entry,slot,intent.extra) {
        Ok(before)=>before,
        Err(refusal)=>{
            let first={
                let mut state=STATE.lock();
                if !scene::PRACTICE.owns(origin) { return; }
                state.capacities[index].stable=None;
                // lobby-preload D: the readiness line counts what the scene holds while this stands.
                let position=crate::engine::preload::cycle_preload_capacity::extra_slots(backend).iter()
                    .position(|extra|*extra as u32==intent.extra).unwrap_or(0);
                state.creation_hold=Some((wanted.epoch,position as u8));
                state.capacities[index].waiting.noted(wanted.epoch,refusal)
            };
            if first {creation_waiting(intent,slot,refusal);}
            return;
        }
    };
    let (stable,note)={
        let mut state=STATE.lock();
        if !scene::PRACTICE.owns(origin) || creation_intent(&state,backend,intent.speculative)!=Some(intent) {
            state.capacities[index].stable=None;return;
        }
        state.creation_hold=None;
        let owner=&mut state.capacities[index];
        let restarted=owner.stable.is_some_and(|(old,observed,_,_)|old==wanted && observed!=before);
        let (ticks,seen)=owner.stable.filter(|(old,observed,_,_)|*old==wanted && *observed==before)
            .map_or((1,0),|(_,_,ticks,seen)|(ticks.saturating_add(1),seen));
        let seen=seen|u8::from(slot==helpers[0])|(u8::from(slot==helpers[1])<<1);
        owner.stable=Some((wanted,before,ticks,seen));
        // lobby-preload D: a preflight that passes but never stays stable, or is seen from one
        // helper only, is the other silent wait; noted once per scene, never a refusal.
        let note=if restarted && owner.waiting.restarted(wanted.epoch) {Some(Refusal::Unstable)}
            else if backend.waiting() && seen!=3 && ticks==creation::ONE_HELPER_TICKS {Some(Refusal::OneHelper)}
            else {None};
        (ticks>=30 && (!backend.waiting() || seen==3),
            note.filter(|refusal|owner.waiting.noted(wanted.epoch,*refusal)))
    };
    if let Some(refusal)=note {creation_waiting(intent,slot,refusal);}
    if !stable {return;}
    // GS-PANIC (`process_memory`): a helper owner created for a speculative target exists only to host that load,
    // so it is admitted with that load's measured cost; a creation for a demand load is not refused here.
    // rc.6 window admission (primary 2026-11-09 13:28Z): it also leaves what the cycle waits for (`admit_created`).
    if intent.speculative {
        let cost = crate::engine::swap::body_bank::memory::helper_cost(wanted.kind);
        let (decision, _) = super::process_memory::admit_created(cost);
        if decision.admission != crate::engine::swap::body_bank::memory::Admission::Admit {
            memory_refused(intent.extra, wanted.kind, decision, cost, "capacity creation");
            return;
        }
    }
    let Some(install)=INSTALL.try_begin(false) else {return;};
    {
        let mut state=STATE.lock();
        if !scene::PRACTICE.owns(origin) || creation_intent(&state,backend,intent.speculative)!=Some(intent)
            || grace.is_some_and(|generation| !crate::runtime::roster::cycle_preload::speculative_admission_current(generation)) {
            drop(state);finish_install(install,"capacity intent changed");return;
        }
        // Creating an extra owner does not consume the speculative install opportunity.
        state.capacities[index].attempted=Some(wanted.epoch);
        state.capacities[index].stable=None;
    }
    let created=capacity::create_reserved(origin,ctx,entry,slot,before);
    let current = scene::receipt() == Some(origin);
    // lobby-preload A, the R-LP-1 safety evidence: every visible exact Mii the preflight proved is
    // proved again after the native call (same committed authority, descriptor and record).
    let visible_mii_kept=if current && created.is_some() {capacity::visible_mii_kept(&before)} else {[None;2]};
    // lobby-preload B, the R-LP-B1 safety evidence: every visible body-bank window admitted by its
    // committed bank is captured again after the native call and must be unchanged.
    let visible_bank_kept=if scene::receipt() == Some(origin) && created.is_some() {capacity::visible_bank_kept(ctx,entry,slot,&before)} else {[None;2]};
    if let Some(value)=created {
        let mut state=STATE.lock();
        state.capacities[index].origin=Some(origin);
        state.capacities[index].reservation=Some((wanted.epoch,value));
        state.capacities[index].first_load=None;
        state.capacities[index].observation=CleanupObservation::new();
    }
    finish_install(install,"native capacity creation returned");
    crate::engine::compat::logging::diagnostic(format_args!(
        "[CharacterSources] capacity creation epoch={:?} backend={:?} slot={} speculative={} qualified={} entry=0x{:x} owner=0x{:x} visible_mii_kept={:?} visible_bank_kept={:?}",
        wanted.epoch,backend,intent.extra,intent.speculative,created.is_some(),
        created.map_or(0,|r|r.entry),created.map_or(0,|r|r.resource),visible_mii_kept,visible_bank_kept));
    if visible_mii_kept.contains(&Some(false)) {
        crate::engine::compat::logging::diagnostic(format_args!(
            "[CharacterSources] capacity creation changed a visible exact Mii slot={} visible_mii_kept={:?}: native creation beside a visible Mii is NOT safe (R-LP-1 fail)",
            intent.extra,visible_mii_kept));
    }
    if visible_bank_kept.contains(&Some(false)) {
        crate::engine::compat::logging::diagnostic(format_args!(
            "[CharacterSources] capacity creation changed a visible body bank slot={} visible_bank_kept={:?}: native creation beside a visible body bank is NOT safe (R-LP-B1 fail)",
            intent.extra,visible_bank_kept));
    }
}

/// lobby-preload D: once per (scene, extra, reason). A refused preflight is evaluated again on
/// every helper loader callback (the designed wait, not a retry loop); this line reports it.
fn creation_waiting(intent:CreationIntent,slot:u32,refusal:Refusal) {
    crate::engine::compat::logging::diagnostic(format_args!(
        "[CharacterSources] capacity creation waiting slot={} callback={} epoch={:?} want=0x{:x} speculative={} reason={}; preflight repeats on each helper callback",
        intent.extra,slot,intent.wanted.epoch,intent.wanted.kind,intent.speculative,refusal));
}

/// Only called with the current native loader callback's argument.
/// Already-owned loads run before any scene, mode or ownership gate.
unsafe fn capacity_preflight_for(ctx: &ServiceEntryContext, entry: *const u8,
    owner: capacity::Reservation, previous: Option<Source>)
    -> Result<capacity::Preflight, capacity::LoadDecline> {
    if let Some(source) = previous.filter(|source| source.created_destination.is_some()) {
        let ready = {
            let state = STATE.lock();
            if state.sources[source.token.slot()] != Some(source) {
                return Err(capacity::LoadDecline::Owned);
            }
            state.book.ready(source.token.slot()).map_err(|_| capacity::LoadDecline::Parked)?
        };
        let configuration = source.configuration.ok_or(capacity::LoadDecline::PreviousKind)?;
        let receipt = super::mii_managed_helper::created_ready_receipt(ready, configuration)
            .map_err(|_| capacity::LoadDecline::Parked)?;
        return capacity::load_preflight_created(ctx, entry, owner, receipt);
    }
    if let Some(source) = previous {
        if let Some(expected) = source.created_descriptor {
            let state = STATE.lock();
            if state.sources[source.token.slot()] != Some(source)
                || state.book.ready(source.token.slot()).map(|ready| ready.source()) != Ok(source.token) {
                return Err(capacity::LoadDecline::Owned);
            }
            drop(state);
            return capacity::load_preflight_retained(ctx, entry, owner, source.kind, expected);
        }
    }
    capacity::load_preflight_checked(ctx, entry, owner, previous.map(|source| source.kind))
}

/// Inbox 06:16Z (diag): why helper entries 2 and 3 took no load, one line per change of reason.
#[cfg(feature = "diag")]
fn note_skip(slot: u32, reason: &'static str) {
    static SEEN: Mutex<[&str; 2]> = Mutex::new(["", ""]);
    if !matches!(slot, 2 | 3) { return; }
    let mut seen = SEEN.lock();
    let i = (slot - 2) as usize;
    if seen[i] != reason {
        seen[i] = reason;
        crate::engine::compat::logging::diagnostic(format_args!("[CharacterSources] service slot={} {}", slot, reason));
    }
}

// rc.8 R5: not inlined into the poll's entry, so the gate's hand-over (`PriorFirst`, 7.9 KB) is only on these chains.
#[inline(never)]
pub unsafe fn service(origin: Option<Session>, ctx: &ServiceEntryContext, entry: *mut u8, slot: u32) {
    // rc.8 R5: the gate, the capacity creation and the load each run in their own frame, one after the other, so their
    // chains don't stack on each other (the native service poll's stacks are sized to the deepest).
    let mut prior_first = PriorFirst::default();
    let Some(is_capacity) = service_gate(origin, ctx, entry, slot, &mut prior_first) else { return; };
    if is_capacity && STATE.lock().capacities[capacity_index(slot)].origin != origin { return; }
    let Some(origin) = origin.filter(|s| scene::receipt() == Some(*s)) else { return; };
    service_capacity(origin, ctx, entry, slot);
    if scene::receipt() != Some(origin) { return; }
    service_load(origin, ctx, entry, slot, is_capacity, &prior_first);
}

/// What `service_gate` hands the load: the capacity entry's first-load stability, taken at the gate (empty without
/// `managed-third-source-alpha`).
#[derive(Default)]
struct PriorFirst(Option<FirstLoad>);

/// `service`'s gate: the callback's slot, F9's hand-over and an owned slot end it (`None`); otherwise the load runs.
#[inline(never)]
unsafe fn service_gate(origin: Option<Session>, ctx: &ServiceEntryContext, entry: *mut u8, slot: u32, prior_first: &mut PriorFirst) -> Option<bool> {
    // Diag (F9 research): one line per change of No. of CPUs seen by the native loader callback, with the slot it served, so an
    // Eden row tells whether this callback runs while the pause menu is open (before the game activates a parked entry).
    #[cfg(feature = "diag")]
    {
        static SEEN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);
        let quantity = native_source::training_cpu_quantity().unwrap_or(u32::MAX - 1);
        if SEEN.swap(quantity, Ordering::Relaxed) != quantity {
            crate::engine::compat::logging::diagnostic(format_args!("[CharacterSources] cpu_quantity={quantity} seen_by_service slot={slot}"));
        }
    }
    let is_capacity=is_capacity_entry(entry,slot);
    if !callback_slot(entry, slot) {
        return None;
    }
    // Every entry7 callback starts with no saved stability. Restore it only
    // after a valid first-load observation; any early decline resets the run.
    { prior_first.0 = if is_capacity {
        STATE.lock().capacities[capacity_index(slot)].first_load.take()
    } else {
        None
    }; }
    if let Some(owner) = origin.filter(|s| scene::receipt() == Some(*s)) {
        f9_note(owner);
        if let crate::model::parked_entries::Body::Ready { kind, .. } = f9_body_of(entry, slot) {
            if scene::PRACTICE.owns(owner) { crate::runtime::roster::f9_gate::clear_armed_if(slot, kind); }
        }
    }
    if service_owned(ctx, entry, slot) {
        #[cfg(feature = "diag")] note_skip(slot, "owned");
        return None;
    }
    if crate::runtime::roster::f9_gate::block_new_load(slot) {
        #[cfg(feature = "diag")] note_skip(slot, "F9 handover");
        return None;
    }
    Some(is_capacity)
}

/// `service`'s capacity creation for ordinary and speculative demand, before the load.
#[inline(never)]
unsafe fn service_capacity(origin: Session, ctx: &ServiceEntryContext, entry: *mut u8, slot: u32) {
    // Ordinary demand can require additional capacity before the idle return.
    // Its existing budget and helper-availability checks remain authoritative.
    if admission_blocker().is_none() {
        if let Ok(backend) = qualified_backend() {
            let intent = { creation_intent(&STATE.lock(), backend, false) };
            if let Some(intent) = intent { create_capacity(origin, ctx, entry, slot, intent); }
        }
    }
    if usize::from(crate::runtime::roster::cycle_preload_config::snapshot().slots)>crate::engine::preload::cycle_preload_capacity::BASE_HELPERS && !super::preload_blocked()
        && !super::menu::captures_input() {
        if let Ok(backend)=qualified_backend() {
            let intent={creation_intent(&STATE.lock(),backend,true)};
            if let Some(intent)=intent {create_capacity(origin, ctx,entry,slot,intent);}
        }
    }
}

/// `service` after its capacity creation: the selected want's checks, its preflight and the load (rc.8 R5: outlined, so
/// the poll's other chains don't stack on this frame).
#[inline(never)]
unsafe fn service_load(origin: Session, ctx: &ServiceEntryContext, entry: *mut u8, slot: u32, is_capacity: bool, prior_first: &PriorFirst) {
    // Only the capacity entry's preflight reads these.
    let index = slot as usize;
    let prior_first = prior_first.0;
    let initial = {
        let mut state = STATE.lock();
        if !state.adopt(origin) { return; }
        // Idle: no native snapshots, log formatting, or allocation.
        // Per-slot: a want this helper may take is not hidden by an earlier avoided want.
        let Some(request) = selected_request(&state, slot, false) else {
            #[cfg(feature = "diag")] note_skip(slot, "idle");
            return;
        };
        (
            request,
            !ready_still_requested(&state, index) && state.book.can_replace(index) == Ok(true),
            state.sources[index],
        )
    };
    // Check the menu only after finding work: idle loader callbacks retain the
    // original allocation-free fast path. Re-select under the same channel rule
    // used at commit, without holding the source mutex while reading menu state.
    let menu_open = super::menu::captures_input();
    let ((wanted, speculative), replaceable, previous) = if menu_open {
        let state = STATE.lock();
        let Some(request) = selected_request(&state, slot, true) else { return; };
        (request, !ready_still_requested(&state, index) && state.book.can_replace(index) == Ok(true),
            state.sources[index])
    } else { initial };
    if wanted.origin != origin || scene::receipt() != Some(origin) { return; }
    if speculative {
        if let Some(_reason) = super::preload_blocked_reason() {
            #[cfg(feature = "diag")] note_skip(slot, _reason);
            return;
        }
    }
    let grace = if speculative {
        let Some(generation) = crate::runtime::roster::cycle_preload::speculative_admission() else {
            #[cfg(feature = "diag")] note_skip(slot, "grace deferred");
            return;
        };
        Some(generation)
    } else { None };
    if !replaceable {
        #[cfg(feature = "diag")] note_skip(slot, "not replaceable");
        return;
    }
    if admission_blocker().is_some() {
        #[cfg(feature = "diag")] note_skip(slot, "admission blocker");
        return;
    }
    #[cfg(feature = "diag")] note_skip(slot, "load");
    let Ok(backend) = qualified_backend() else {
        return;
    };
    if (backend==Backend::Training || wanted.configuration.is_some())
        && !super::mii_managed_helper::admission_ready(wanted.configuration.is_some()) {return;}
    if !candidates(backend).contains(&slot) {
        return;
    }
    let (capacity_load, first_load_callbacks) = if is_capacity {
        // Only this module's current reservation can admit 7. An isolated
        // R3+X experiment's entry never becomes a managed source.
        if !(if want_exact(wanted) { created_exact_supported(backend) }
            else { capacity::source_kind(wanted.kind) }) {
            return;
        }
        let owner = { reservation_for(&STATE.lock(),slot) };
        let Some(owner) = owner else {
            return;
        };
        let Some(before) =
            capacity_preflight_for(ctx, entry, owner, previous).ok()
        else {
            return;
        };
        let ticks = if previous.is_none() {
            let ticks = prior_first
                .filter(|old| {
                    old.wanted == wanted
                        && old.reservation == owner
                        && old.previous == previous
                        && old.before == before
                })
                .map_or(1, |old| old.ticks.saturating_add(1));
            let mut state = STATE.lock();
            if !scene::PRACTICE.owns(origin) || selected_request(&state, slot, menu_open) != Some((wanted,speculative))
                || state.sources[index] != previous
                || reservation_for(&state,slot) != Some(owner)
            {
                return;
            }
            state.capacities[capacity_index(slot)].first_load = Some(FirstLoad {
                wanted,
                reservation: owner,
                previous,
                before,
                ticks,
            });
            if ticks < 30 {
                return;
            }
            ticks
        } else {
            0
        };
        (Some(before), ticks)
    } else {
        (None, 0)
    };
    if !is_capacity && !native_admission(entry, slot, backend, previous.map(|source| source.kind)) {
        return;
    }
    let Some(costume) = native_source::inherited_costume(slot) else {
        return;
    };
    if wanted.configuration.is_some_and(|c| if is_capacity {
        !super::mii_managed_helper::created_slot_eligible(slot,c)
    } else { !super::mii_managed_helper::slot_eligible(slot,c) }) {
        return;
    }
    // GS-PANIC (`process_memory`): a helper load is a native Reload of a helper entry (files and bodies; s30 L8292
    // `[TrioBoundary] reload … owner=2 incoming=(1, [52 …` at 63 MiB aborted in the page commit). A speculative load
    // is discretionary: it starts only when the headroom covers its measured cost beside what every other consumer
    // still holds; otherwise it stays in the plan and a later callback tries again. A demand load (a visible request
    // waits for it) is not refused here. Both hold their cost while in flight (`helper_outstanding`).
    // rc.6 window admission (primary 2026-11-09 13:28Z): a created entry's load also leaves what the cycle waits for;
    // rc.14 mem-headroom F1: so does a seat's (`memory::speculative_admission`).
    let memory_cost = crate::engine::swap::body_bank::memory::helper_cost(wanted.kind);
    let memory_committed = if speculative {
        let (decision, sample) = super::process_memory::admit_speculative(memory_cost);
        // F9-SEAT-NOTICE: a seat held for memory counts in the readiness notice until a load on it is admitted.
        crate::runtime::roster::f9_gate::note_seat_memory(slot, wanted.kind,
            decision.admission != crate::engine::swap::body_bank::memory::Admission::Admit);
        if decision.admission != crate::engine::swap::body_bank::memory::Admission::Admit {
            memory_refused(slot, wanted.kind, decision, memory_cost, "preload");
            return;
        }
        sample.committed.get()
    } else {
        crate::engine::preload::preload_metrics::MemorySample::capture().committed.get()
    };
    let Some(install) = INSTALL.try_begin(false) else {
        return;
    };
    if is_capacity {
        let owner = reservation_for(&STATE.lock(),slot);
        if owner.and_then(|owner| {
            capacity_preflight_for(ctx, entry, owner, previous).ok()
        }) != capacity_load
            || capacity_load.is_none()
        {
            STATE.lock().capacities[capacity_index(slot)].first_load = None;
            finish_install(install, "capacity load preflight changed");
            return;
        }
    }
    let mii_prepared=match wanted.configuration {
        Some(c)=>match if is_capacity {
            super::mii_managed_helper::prepare_created(entry as usize,slot,c,wanted.epoch)
        } else { super::mii_managed_helper::prepare(entry as usize,slot,c) } {
            Ok(p)=>Some(p),Err(reason)=>{
                if speculative {STATE.lock().preload_failed|=1u128<<wanted.kind;}
                // A resolved row/hash mismatch belongs to this exact payload.
                // Table availability, live hat, snapshot and provenance errors
                // remain pending; a different helper callback may be eligible.
                if reason == "saved appearance hint/hash mismatch" {
                    refuse_want(wanted,slot,reason);
                }
                finish_install(install,reason);
                return;
            }
        },None=>None,
    };
    let original = match previous {
        // Missing first-install proof stays missing for this native lifetime.
        Some(source) => {
            if is_capacity {
                // Both capacity preflights just revalidated this exact source
                // and its original row under G. A new exact install additionally
                // captures that same origin in Prepared; ordinary replacement
                // performs no Mii publication and retains the qualified origin.
                if mii_prepared.as_ref().is_some_and(|prepared|
                    source.original.is_some_and(|original| original != prepared.original())) {
                    finish_install(install, "created original row changed");
                    return;
                }
                source.original.or_else(|| mii_prepared.as_ref().map(|prepared| prepared.original()))
            } else {
                if source.original.is_some_and(|original|
                    coexist::helpers::observe(entry as usize, slot)
                        .is_none_or(|now| now.original != original)) {
                    finish_install(install, "managed original row changed");
                    return;
                }
                source.original
            }
        }
        None => if is_capacity {
            mii_prepared.as_ref().map(|prepared| prepared.original())
        } else {coexist::helpers::original(entry as usize, slot)},
    };
    let created_descriptor = if is_capacity {
        let exact = mii_prepared.as_ref().map(|prepared| prepared.descriptors().1);
        Some(exact.unwrap_or_else(|| {
            let forms = super::Forms::starting(wanted.kind);
            let mut descriptor = super::native_fighter_install::Descriptor::copy_from(entry);
            descriptor.request_group(super::native_fighter_install::Group {
                count: forms.count, kinds: forms.kinds, actor_count: forms.actor_count,
            });
            *descriptor.bytes()
        }))
    } else { None };
    let measurement=crate::engine::preload::preload_metrics::OperationStamp::begin(
        speculative && crate::runtime::roster::cycle_preload_config::snapshot().measurements,
        crate::engine::preload::preload_metrics::Operation::Background,crate::engine::preload::preload_metrics::Target::Fighter,
        wanted.kind,false,0);
    let mut state = STATE.lock();
    // Same per-slot selection as initiation. Slot 7 capacity probes stay on the global walk.
    if !scene::PRACTICE.owns(origin) || selected_request(&state, slot, menu_open) != Some((wanted,speculative))
        || grace.is_some_and(|generation| !crate::runtime::roster::cycle_preload::speculative_admission_current(generation))
        || state.sources[index] != previous
        || ready_still_requested(&state, index)
        || state.book.can_replace(index) != Ok(true)
    {
        if is_capacity {
            state.capacities[capacity_index(slot)].first_load = None;
        }
        drop(state);
        finish_install(install, "managed source intent changed");
        return;
    }
    if !INSTALL.owns(install) {
        drop(state);
        finish_install(install, "managed exact install owner changed");
        return;
    }
    let mut registry = Some(coexist::registry());
    let key = SourceKey { kind: wanted.kind, costume };
    let load = match state.book.begin_install(index, wanted.epoch, NativeEntry(entry as u64), key) {
        Ok(load) => load,
        Err(_) => {
            if is_capacity {
                state.capacities[capacity_index(slot)].first_load = None;
            }
            drop(registry);
            drop(state);
            finish_install(install, "managed source admission rejected");
            return;
        }
    };
    if let Some(generation) = grace {
        crate::runtime::roster::cycle_preload::speculative_admission_committed(generation);
    }
    state.sources[index] = Some(Source {
        origin, token: load.source(),
        load,
        install: Some(install),
        kind: wanted.kind,
        ticks: 0,
        prefetched: speculative,
        measurement,
        configuration:wanted.configuration,
        created_destination: mii_prepared.as_ref().and_then(|prepared| prepared.created_destination()),
        created_descriptor,
        original,
        memory_committed,
    });
    publish_borrow(&state, slot, wanted, speculative);
    {
        if let Some(registry)=registry.as_mut() {
            registry.source(state.book.epoch(), index,
                coexist::helpers::Helper::Unavailable { token: load.source(), phase: Phase::Loading });
        }
        drop(registry);
    }
    if let Some(prepared)=mii_prepared {
        if let Err(reason)=super::mii_managed_helper::bind(origin,prepared,load,install) {
            drop(state);
            crate::engine::compat::logging::diagnostic(format_args!("[MiiHelper] bind refused; INSTALL retained source={:?} reason={}",load.source(),reason));
            return;
        }
    }
    if is_capacity {
        state.capacities[capacity_index(slot)].load = capacity_load.map(|before| (load.source(), before));
        state.capacities[capacity_index(slot)].first_load = None;
        // A replacement publishes its new source before native release of the
        // old actor. Retain the old generation solely to attribute that event.
        state.capacities[capacity_index(slot)].observation.retiring = previous;
        {
            let observed = &mut state.capacities[capacity_index(slot)].observation;
            observed.retiring_actors = observed.current_actors.take();
            observed.masks = [(0, 0), observed.masks[0]];
            observed.cleaned = [[None; 3], observed.cleaned[0]];
        }
    }
    drop(state);
    if first_load_callbacks != 0 {
        crate::engine::compat::logging::diagnostic(format_args!(
            "[CharacterSources] first capacity load stable slot={} callbacks={}",
            slot, first_load_callbacks
        ));
    }
    crate::engine::compat::logging::diagnostic(format_args!(
        "[CharacterSources] install slot={} kind=0x{:x}",
        slot, wanted.kind
    ));
    let submitted = if wanted.configuration.is_some() {
        match super::mii_managed_helper::install(origin, load.source()) {
            Some(true) => true,
            Some(false) => {
                crate::engine::compat::logging::diagnostic(format_args!("[MiiHelper] native submit refused; INSTALL retained source={:?}", load.source()));
                return;
            }
            None => false,
        }
    } else { native_source::install(origin, entry, wanted.kind) };
    if !submitted {
        // Nothing reached the native loader. Never leave INSTALL held waiting
        // for a completion callback or destructor for this unissued generation.
        let mut state = STATE.lock();
        if state.sources[index].is_some_and(|s| s.load == load) {
            let _ = state.book.fail(load);
            state.sources[index] = previous;
        }
        drop(state);
        if wanted.configuration.is_some() { super::mii_managed_helper::release(load.source()); }
        finish_install(install, "practice ended before source submission");
    }
}

/// Association uses the native destructor's current actor and current entry7,
/// including old actors released while a new managed install is pending.
pub(super) unsafe fn capacity_actor_cleanup(ctx: &InlineCtx) {
    for slot in crate::engine::preload::cycle_preload_capacity::ALL_EXTRA_SLOTS {capacity_actor_cleanup_at(ctx,slot as u32);}
}
unsafe fn capacity_actor_cleanup_at(ctx: &InlineCtx, slot:u32) {
    let (saved, current, observation) = {
        let state = STATE.lock();
        let Some(saved) = state.capacities[capacity_index(slot)].reservation else {
            return;
        };
        (saved, state.sources[slot as usize], state.capacities[capacity_index(slot)].observation)
    };
    let association = {
        let actor = ctx.registers[20].x() as usize;
        if observation.retiring_actors.is_some_and(|set| set.unretired(actor, observation.masks[1].0)) {
            observation.retiring.map(|source| (source, observation.retiring_actors, 1))
        } else {
            current.filter(|_| observation.current_actors.is_none_or(|set| set.contains(actor)))
                .map(|source| (source, observation.current_actors, 0))
        }
    };
    let event = association.and_then(|(source, actors, group)|
        capacity::actor_cleanup_observation(ctx, saved.1, source.kind, actors, observation.cleaned[group][0]));
    let Some(event) = event else {
        return;
    };
    let source = association.map(|(source, _, _)| source);
    let source = source.filter(|source| {
            source.token.epoch() == saved.0
                && source.token.entry() == NativeEntry(saved.1.entry as u64)
        });
    let key = (source.map(|source| source.token), event.actor);
    let group = association.map(|(_, _, group)| group).unwrap_or(0);
    if observation.masks[group].0 & (1 << event.index) != 0 { return; }
    if observation.last_actor == Some(key) {
        return;
    }
    let valid = event.valid && source.is_some();
    let mut state = STATE.lock();
    if state.capacities[capacity_index(slot)].reservation != Some(saved)
        || state.sources[slot as usize] != current
        || state.capacities[capacity_index(slot)].observation != observation
    {
        return;
    }
    let observed = &mut state.capacities[capacity_index(slot)].observation;
    observed.last_actor = Some(key);
    {
        observed.masks[group].0 |= 1 << event.index;
        observed.cleaned[group][event.index] = event.record;
        if valid { observed.masks[group].1 |= 1 << event.index; }
    }
    observed.actor_events = observed.actor_events.saturating_add(1);
    if valid {
        observed.valid_actors = observed.valid_actors.saturating_add(1);
        if source.is_some_and(|source| source.install.is_none()) {
            observed.ready_cleanups = observed.ready_cleanups.saturating_add(1);
        }
    }
    let masks = observed.masks;
    drop(state);
    crate::engine::compat::logging::diagnostic(format_args!(
        "[ManagedSourceCleanup] canonical cleanup source={:?} retiring={} index={} masks={:?} record={:x?}",
        key.0, group == 1, event.index, masks, event.record));
    crate::engine::compat::logging::diagnostic(format_args!(
        "[ManagedSourceCleanup] actor epoch={:?} entry=0x{:x} owner=0x{:x} actor=0x{:x} kind=0x{:x} source={:?} pending={:?} identity={} entry_associated=true resource_associated={} native_return={} valid={} input={:x?}",
        saved.0, saved.1.entry, saved.1.resource, event.actor, event.kind,
        key.0, source.map(|source| source.install.is_some()),
        event.identity, event.resource_associated, event.returned, valid, event.input));
}

/// The entry destructor owns entry now; read the current service outside STATE.
unsafe fn capacity_destroying(entry: *const u8,slot:u32) {
    let saved = STATE.lock().capacities[capacity_index(slot)].reservation;
    let Some(saved) = saved.filter(|(_, value)| {
        value.entry == entry as usize && !value.entry_destroyed && !value.owner_retired
    }) else {
        return;
    };
    let before = capacity::listener_count(saved.1);
    let mut state = STATE.lock();
    if state.capacities[capacity_index(slot)].reservation == Some(saved) {
        state.capacities[capacity_index(slot)].observation.destroy_seen = true;
        state.capacities[capacity_index(slot)].observation.listeners_before = before;
    }
}

pub(super) unsafe fn capacity_listener_removed(ctx: &InlineCtx) {
    for slot in crate::engine::preload::cycle_preload_capacity::ALL_EXTRA_SLOTS {capacity_listener_removed_at(ctx,slot as u32);}
}
unsafe fn capacity_listener_removed_at(ctx: &InlineCtx, slot:u32) {
    let (saved, observation) = {
        let state = STATE.lock();
        let Some(saved) = state.capacities[capacity_index(slot)].reservation else {
            return;
        };
        (saved, state.capacities[capacity_index(slot)].observation)
    };
    if ctx.registers[19].x() as usize != saved.1.entry
        || !saved.1.entry_destroyed
        || !observation.destroy_seen
        || observation.listener_removed.is_some()
    {
        return;
    }
    let after = capacity::listener_after(ctx, saved.1);
    let removed = observation
        .listeners_before
        .zip(after)
        .is_some_and(|(before, after)| before.checked_sub(1) == Some(after));
    let mut state = STATE.lock();
    if state.capacities[capacity_index(slot)].reservation != Some(saved) || state.capacities[capacity_index(slot)].observation != observation {
        return;
    }
    state.capacities[capacity_index(slot)].observation.listener_removed = Some(removed);
    drop(state);
    crate::engine::compat::logging::diagnostic(format_args!(
        "[ManagedSourceCleanup] listener epoch={:?} entry=0x{:x} owner=0x{:x} before={:?} after={:?} removed={}",
        saved.0, saved.1.entry, saved.1.resource, observation.listeners_before, after, removed));
}

/// Numeric association at the actual owner cleanup boundary, after its native
/// destructor body. Never dereference a saved owner, including allocator reuse.
pub(super) fn capacity_owner_retired(owner: usize)->bool {
    crate::engine::preload::cycle_preload_capacity::ALL_EXTRA_SLOTS.iter().any(|slot|capacity_owner_retired_at(owner,*slot as u32))
}
fn capacity_owner_retired_at(owner: usize, slot:u32) -> bool {
    let mut state = STATE.lock();
    let Some((epoch, mut value)) = state.capacities[capacity_index(slot)].reservation else {
        return false;
    };
    if value.resource != owner || value.owner_retired {
        return false;
    }
    value.owner_retired = true;
    state.capacities[capacity_index(slot)].first_load = None;
    state.capacities[capacity_index(slot)].reservation = if value.entry_destroyed {
        None
    } else {
        Some((epoch, value))
    };
    let complete = PAUSE.lock().owner_retired(capacity_index(slot));
    pause_retire_completed(&mut state, capacity_index(slot), complete, "owner-cleanup");
    let observed = state.capacities[capacity_index(slot)].observation;
    let cleared = state.capacities[capacity_index(slot)].reservation.is_none();
    drop(state);
    crate::engine::compat::logging::diagnostic(format_args!(
        "[CharacterSources] capacity owner retired owner=0x{:x} entry_destroyed={}",
        owner, value.entry_destroyed
    ));
    crate::engine::compat::logging::diagnostic(format_args!(
        "[ManagedSourceCleanup] retirement epoch={:?} entry=0x{:x} owner=0x{:x} entry_destroyed={} reservation_cleared={} ready_actors={} actor_events={} valid_actors={} ready_cleanups={} listener_removed={:?}",
        epoch, value.entry, owner, value.entry_destroyed, cleared, observed.ready_actors,
        observed.actor_events, observed.valid_actors, observed.ready_cleanups, observed.listener_removed));
    true
}

/// The synchronous native entry destructor owns this argument. Keep the full
/// admission token beside it until this callback, including across mode changes.
pub unsafe fn on_destroy(entry: *const u8, slot: u32) {
    let is_capacity=is_capacity_entry(entry,slot);
    if slot >= 8 {
        return;
    }
    if is_capacity {
        capacity_destroying(entry,slot);
    }
    let mut state = STATE.lock();
    if is_capacity {
        if let Some((epoch, mut value)) = state.capacities[capacity_index(slot)].reservation {
            if value.entry == entry as usize {
                let index = capacity_index(slot);
                state.capacities[index].first_load = None;
                value.entry_destroyed = true;
                // PAUSE-HELPER F1: a pause retire whose owner stays live is complete now; the owner is reused.
                let kept = PAUSE.lock().retiring(index, entry as usize)
                    .then(|| capacity::reuse_owner(slot as usize, entry as usize, value.resource));
                let reused = kept.is_some_and(|(kept, _)| kept);
                state.capacities[index].reservation = if value.owner_retired || reused {
                    None
                } else {
                    Some((epoch, value))
                };
                if let Some((_, owner)) = kept {
                    crate::engine::compat::logging::diagnostic(format_args!(
                        "[PauseHelper] entry destroyed slot={} owner=0x{:x} live={:x?} reused={}",
                        slot, value.resource, owner, reused));
                }
                let complete = if reused { PAUSE.lock().reused(index, entry as usize) }
                    else { PAUSE.lock().destroyed(index, entry as usize) };
                pause_retire_completed(&mut state, index, complete, if reused { "owner-reuse" } else { "owner-cleanup" });
            }
        }
    }
    let Some(source) = state.sources[slot as usize] else {
        return;
    };
    if source.token.entry() != NativeEntry(entry as u64) {
        return;
    }
    let current=state.book.is_current(source.token.epoch());
    let destruction = (
        state.book.phase(slot as usize),
        !state.book.is_current(source.token.epoch()),
    );
    let mut registry = Some(coexist::registry());
    let released = match state.book.native_destroyed(source.token) {
        Ok(released) => released,
        Err(error) => {
            drop(registry);
            drop(state);
            crate::engine::compat::logging::diagnostic(format_args!(
                "[CharacterSources] destructor identity rejected slot={} error={:?}",
                slot, error
            ));
            return;
        }
    };
    for live in &mut state.leases {
        if live.is_some_and(|live| live.source == source.token) {
            *live = None;
        }
    }
    HAS_CONSUMERS.store(state.leases.iter().any(Option::is_some), Ordering::Release);
    state.sources[slot as usize] = None;
    {
        if let Some(registry)=registry.as_mut() {
            registry.source(state.book.epoch(), slot as usize, coexist::helpers::Helper::Unmanaged);
        }
        drop(registry);
    }
    super::mii_managed_helper::release(source.token);
    if is_capacity {
        state.capacities[capacity_index(slot)].load = None;
    }
    drop(state);
    if is_capacity {
        crate::engine::compat::logging::diagnostic(format_args!(
            "[ManagedSourceCleanup] entry destruction source={:?} phase={:?} ticks={} departed={} pending_install={:?} gate_active={}",
            source.token, destruction.0, source.ticks, destruction.1, source.install, INSTALL.active()));
    }
    if let Some(install) = source.install {
        finish_install(install, "managed source destroyed");
        if let Some(stamp)=source.measurement {
            stamp.finish(u32::from(source.ticks),crate::engine::preload::preload_metrics::Outcome::Departed,metrics());
        }
    }
    if source.prefetched && current {
        let now=metrics();
        if now.resident==0 && !now.busy {
            crate::engine::preload::preload_metrics::snapshot(crate::runtime::roster::cycle_preload_config::snapshot().measurements,
                crate::engine::preload::preload_metrics::Label::Retired,crate::runtime::roster::cycle_preload::frame(),now);
        }
    }
    crate::engine::compat::logging::diagnostic(format_args!(
        "[CharacterSources] destroyed slot={} tracked_leases={}",
        slot, released
    ));
}
