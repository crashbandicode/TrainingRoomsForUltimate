//! Reload a practice player or CPU through the game's asynchronous entry/resource loader.
//! Requests contain values and entry identities, never retained game pointers.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;
use hos_lock::Mutex as OwnerMutex;

use skyline::hooks::{getRegionAddress, InlineCtx, Region};
use {crate::engine::compat::menu::OnOff, crate::engine::compat::menu::TrainingModpackMenu, crate::engine::swap::trio::TrioFighter, crate::runtime::compat::menu::MENU};
use {crate::runtime::compat::sync::lock_write, crate::runtime::compat::sync::read as setting};

use crate::engine::swap::character_memory::WaitingSession;
use crate::engine::swap::body_bank::memory::{ReloadRoom, ReloadWait};
use crate::engine::mii::ordinary_player::{persists_selection, Requester};
use crate::engine::swap::cycle_members::{admitted, over_pending, Admission};
use crate::engine::swap::trio::FighterLook;
use crate::runtime::compat::common::{
    button_config, game_mode,
    input::{Buttons, MappedInputs},
    menu,
};
use crate::runtime::{lobby::training::{self, lobby}, scene};
use crate::engine::swap::character_forms::{
    configured_forms, cycle_position, next_cycle, next_from_original, partner_preference,
    picked_forms, refresh_partner_forms, EntryState, Forms, PresentedReceipt, Rebuild,
};

#[path = "native_service.rs"]
mod native_service;
use native_service::ServiceEntryContext;

#[path = "native_body_bank.rs"]
pub(crate) mod body_bank;

#[path = "native_install.rs"]
mod native_install;
use native_install::{InstallGate, InstallToken};

#[path = "native_fighter_install.rs"]
mod native_fighter_install;

#[path = "native_reload_pose.rs"]
mod native_reload_pose;

use crate::engine::swap::native_hud_refresh as native_hud_refresh;

#[path = "native_source.rs"]
mod native_source;
#[path = "native_source_capacity.rs"]
mod native_source_capacity;
pub(super) use native_source_capacity::{prepare_load_contract, VerifiedLoad};
#[path = "character_sources.rs"]
pub mod sources;
/// GS-PANIC: the process-memory admission every fighter load the mod starts goes through.
#[path = "process_memory.rs"]
pub(crate) mod process_memory;

macro_rules! trace {
    ($($arg:tt)*) => { crate::engine::compat::logging::diagnostic(format_args!($($arg)*)) };
}

#[path="../mii/mii_saved_alpha.rs"]
pub(crate) mod mii_saved_alpha;
#[path="../mii/mii_catalog_request.rs"]
pub(crate) mod mii_catalog_request;
#[path="../mii/mii_backend.rs"]
mod mii_backend;
#[path="../mii/mii_saved_fingerprints.rs"]
mod mii_saved_fingerprints;

#[path="../mii/mii_ordinary_player.rs"]
mod mii_ordinary_player;
#[path="../mii/mii_ordinary_cpu.rs"]
mod mii_ordinary_cpu;
#[path="../mii/mii_selector_native.rs"]
mod mii_selector_native;
#[path="../mii/mii_managed_helper.rs"]
mod mii_managed_helper;
#[path="../mii/mii_auto_init.rs"]
mod mii_auto_init;
#[path="../mii/mii_replay.rs"]
pub(crate) mod mii_replay;
pub(crate) use crate::engine::mii_root::mii_hud_portrait_policy as mii_hud_portrait_policy;
#[path="../mii/mii_hud_portrait.rs"]
pub(crate) mod mii_hud_portrait; // WP-P: `swap_native::presentation` reads the card slot through `slot_of_owner`

/// Settled loaded Mii for a practice role. Role 0 is Player and role 1 is CPU.
/// The value is that role's original, saved, or discovered configuration only
/// while its class is the loaded descriptor and no transaction is in flight.
/// Replay receipts, helpers, and the other role are not returned.
pub fn current_mii_configuration(role: usize) -> Option<crate::engine::mii::lifetime::Configuration> {
    match role {
        0 => mii_ordinary_player::current_configuration(),
        1 => mii_ordinary_cpu::current_configuration(),
        _ => None,
    }
}

static BASE: AtomicUsize = AtomicUsize::new(0);
// Positive completion, unlike BASE (stored before later owners may refuse installation).
static MASHOUT_READY: AtomicBool = AtomicBool::new(false);
pub(crate) fn mashout_ready() -> bool {
    MASHOUT_READY.load(Ordering::Acquire)
        && crate::runtime::roster::character_lifecycle::native_hooks_ready()
}
/// The main image base this module installed with (0 before install); for the WP-P
/// readback facade's lifecycle hooks outside this module (its only callers, in
/// `training/save_states.rs`, are compiled with the same feature).
pub(crate) fn main_base() -> usize { BASE.load(Ordering::Acquire) }
static INSTALL: InstallGate = InstallGate::new();
static OWNED_BUTTONS: AtomicU32 = AtomicU32::new(0);
/// The CPU operator's consumed chord: mapping index (high word) and buttons (low word).
static OPERATOR_BUTTONS: AtomicU64 = AtomicU64::new(0);
// The first ready body of this native entry supplies its character-select kind.
// Reloads retain the entry, so a practice replacement must not overwrite this.
static ORIGINAL_KINDS: [AtomicU32; 2] = [AtomicU32::new(u32::MAX), AtomicU32::new(u32::MAX)];
static SOLO_ACTIVE: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
/// Set by `allow_portrait` when native reset rebuilt a role's Mii publication. Value-only:
/// that role's next service callback revalidates the receipt and body, then republishes.
static REBUILT: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
static STATES: [OwnerMutex<State>; 2] = [OwnerMutex::new(State::empty()), OwnerMutex::new(State::empty())];
static WAITING_MEMORY: OwnerMutex<WaitingSession<WaitingValue>> = OwnerMutex::new(WaitingSession::empty());
static EDITOR_RETURN: OwnerMutex<crate::engine::mii::editor_return::EditorReturn> =
    OwnerMutex::new(crate::engine::mii::editor_return::EditorReturn::new());
type WaitingValue=crate::engine::mii::remembered::Value<TrioFighter,Forms>;

pub(crate) fn arm_editor_return(fighters: [Option<u32>; 2]) {
    EDITOR_RETURN.lock().arm(fighters);
}

fn retry_editor_return(role: Role, kind: u32) -> bool {
    let Some(target) = EDITOR_RETURN.lock().observe(role as usize, kind) else { return false; };
    let accepted = match role {
        Role::Player => request_player_kind(target),
        Role::Cpu => request_cpu_kind(target),
    };
    if accepted {
        EDITOR_RETURN.lock().accepted(role as usize, target);
    }
    accepted
}

/// Loaded configuration, or an explicit original restoration. Absence is `NotMii`.
#[derive(Clone, Copy, Debug)]
pub(crate) enum PortraitIntent {
    Exact(crate::engine::mii::lifetime::Configuration),
    Original { original_kind: u32 },
    NotMii,
}
fn commit_owned_pick(role: Role, generation: u64, kind: u32, costume: u8, forms: Forms,
    configuration: Option<crate::engine::mii::lifetime::Configuration>, cursor: Option<usize>,
    original: bool, requester: Requester) {
    let Some(fighter) = TrioFighter::at_costume(kind, costume) else { return };
    role.sync_selection(fighter, requester);
    let mut memory = WAITING_MEMORY.lock();
    if !mii_backend::current().is_some_and(|l| l.waiting())
        || mii_saved_alpha::current_generation(role as u32) != generation { return; }
    memory.commit(role as usize, WaitingValue {
        fighter, forms, cursor, configuration, costume: fighter.form().map(|_| costume), owned: true, original,
    });
    drop(memory);
    crate::runtime::roster::kirby_hats::fighter_committed(role as usize, kind);
}
fn restore_owned(role:Role,value:WaitingValue)->bool {
    // Evaluate the role adapter even when the remembered value is already owned.
    // Missing qualification never falls through to a kind-only Mii load.
    value.owned | match role {
        Role::Player => mii_ordinary_player::request_restore(value),
        Role::Cpu => mii_ordinary_cpu::request_restore(value),
    }
}
fn observe_mii_origin(role:Role,generation:u64,kind:u32,forms:Forms,
    configuration:Option<crate::engine::mii::lifetime::Configuration>) {
    let (Some(configuration),Some(fighter))=(configuration,TrioFighter::from_kind(kind)) else{return;};
    let mut memory=WAITING_MEMORY.lock();
    if !mii_backend::current().is_some_and(|l|l.waiting())
        || mii_saved_alpha::current_generation(role as u32)!=generation {return;}
    // observe preserves a same-lobby remembered choice; a fresh room clears both roles.
    let fresh = memory.observe(role as usize,WaitingValue {fighter,forms,cursor:None,
        configuration:Some(configuration),costume:None,owned:true,original:true});
    drop(memory);
    if fresh { retire_waiting_lobby(); }
}

fn retire_waiting_lobby() {
    crate::runtime::roster::kirby_hats::fresh_lobby();
    training::named_macros::waiting_scene_changed(false);
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Role {
    Player,
    Cpu,
}

impl Role {
    fn enabled(self) -> bool {
        self.enabled_with(|| setting(&MENU))
    }
    fn enabled_with(self, read_menu: impl FnOnce() -> TrainingModpackMenu) -> bool {
        self == Self::Cpu || read_menu().trio_practice == OnOff::ON
    }
    /// The applied fighter becomes the role's persisted choice only for the user's own request
    /// (`ordinary_player::persists_selection`; a practice game's temporary CPU fighter never does).
    fn sync_selection(self, fighter: TrioFighter, owner: Requester) {
        if !persists_selection(owner) {
            return;
        }
        let mut m = lock_write(&MENU);
        match self {
            Self::Player => m.player_character = fighter,
            Self::Cpu => m.cpu_character = fighter,
        }
    }
}

/// Owner of a fighter the roster observes or settles without an ordinary-CPU request receipt: a practice game's live
/// temporary CPU fighter is `Practice` (`mashout::temporary_cpu_selection`), everything else the user's.
fn live_owner(role: Role, kind: u32) -> Requester {
    if role == Role::Cpu && (crate::runtime::features::mashout::temporary_cpu_selection(kind)
        || crate::runtime::features::edge_juggle::practice_cpu::temporary(kind))
    {
        Requester::Practice
    } else {
        Requester::User
    }
}

fn state_for(role: Role) -> &'static OwnerMutex<State> {
    &STATES[role as usize]
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Scope {
    session: crate::runtime::scene::Session,
    mode: u32,
    owner: u32,
}

impl Scope {
    fn waiting(self) -> bool {
        self.mode != 0x04040000
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Selection {
    Direct(FighterLook),
    Cycle,
    RefreshPartners,
}

impl Selection {
    fn direct(fighter: TrioFighter) -> Self {
        Self::Direct(FighterLook::relative(fighter))
    }
}

fn user_form_pick(requester: Requester, look: FighterLook) -> bool {
    requester.user_choice() && look.fighter.form().is_some()
}

fn resolve_form_palette(role: Role, look: FighterLook, inherited: u8) -> Option<u8> {
    let costume = look.requested_costume(inherited)?;
    if let (None, Some(form)) = (look.costume(), look.fighter.form()) {
        crate::runtime::diag_log::form_palette(matches!(role, Role::Cpu), look.kind(), form.index(), inherited, costume);
    }
    Some(costume)
}

/// Placement excludes all swaps. The preceding palette phase admits only its own request.
const RECORDING_BUSY: &str = "Finish recording or playback before swapping";

fn recording_blocks(owner: Requester) -> bool {
    use crate::engine::rr_host;
    let occupied = rr_host::roster_occupied();
    let taking = rr_host::taking();
    crate::model::state::costume_restore::recording_blocks_swap(owner.owns_reload(taking), occupied || taking)
}

fn state_blocks_roster(restores_costume: bool) -> bool {
    training::save_states::is_loading() || (training::save_states::costume_pending() && !restores_costume)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Request {
    scope: Scope,
    epoch: usize,
    entry: usize,
    selection: Selection,
    age: usize,
    reload_wait: ReloadWait,
    restoring: bool,
    requester: Requester,
    /// One explicit Direct load the user chose outside the cycle (a combo's Switch,
    /// `request_player_kind`, or a portrait pick): admitted even while the role's cycle is off.
    once: bool,
}

#[derive(Clone, Copy, Debug)]
struct Active {
    install: InstallToken,
    scope: Scope,
    epoch: usize,
    revision: usize,
    entry: usize,
    target: TrioFighter,
    forms: Forms,
    slot: Option<usize>,
    partner_preference: Option<bool>,
    costume: Option<u8>,
    requester: Requester,
    ticks: usize,
    phase: u32,
    departed: bool,
}

struct State {
    epoch: usize,
    revision: usize,
    pending: Option<Request>,
    active: Option<Active>,
    cursor: Option<usize>,
    partner_preference: Option<bool>,
    loaded: Option<(usize, u32, u32)>,
    observed: Option<(usize, u32)>,
    /// Native-reset portrait admission for an accepted Mii-adapter publication.
    /// Read only by `allow_portrait`; never a CPU idleness input.
    presented: PresentedReceipt,
}

impl State {
    const fn empty() -> Self {
        Self {
            epoch: 0,
            revision: 0,
            pending: None,
            active: None,
            cursor: None,
            partner_preference: None,
            loaded: None,
            observed: None,
            presented: PresentedReceipt::NONE,
        }
    }

    fn commit_slot(&mut self, cursor: Option<usize>, partner_preference: Option<bool>) {
        self.cursor = cursor;
        self.partner_preference = partner_preference;
    }
}

fn scope(role: Role) -> Option<Scope> {
    scope_with(role, || lobby::active())
}
fn scope_with(role: Role, read_active: impl FnOnce() -> bool) -> Option<Scope> {
    let session = crate::runtime::scene::receipt()?;
    let mode = game_mode::current()?;
    if !mode.initialized {
        return None;
    }
    if mode.melee == 0x20 && mode.mode == 0x04040000 {
        Some(Scope {
            session,
            mode: mode.mode,
            owner: role as u32,
        })
    } else if read_active() {
        Some(Scope {
            session,
            mode: mode.mode,
            owner: if role == Role::Player { 0 } else { 4 },
        })
    } else {
        None
    }
}

pub fn busy() -> bool {
    INSTALL.suspends_practice()
}

/// Speculation cannot take the installer ahead of an accepted visible operation.
pub(crate) fn preload_blocked() -> bool {
    preload_blocked_reason().is_some()
}

/// `preload_blocked`'s first holding clause, named for the diag lines (inbox 06:16Z).
pub(crate) fn preload_blocked_reason() -> Option<&'static str> {
    // Capture the immutable visible origins before speculative loads can take
    // INSTALL. The same native backend qualification serves Training and waiting.
    if mii_auto_init::initializing() && unsafe {mii_backend::ready()} {return Some("mii auto-init");}
    if INSTALL.active() {return Some("INSTALL");}
    if crate::runtime::roster::kirby_hats::preload_pending() {return Some("kirby hats");}
    for (role,s) in STATES.iter().enumerate() {
        let s=s.lock();
        if s.pending.is_some() {return Some(if role==0 {"player request pending"} else {"cpu request pending"});}
        if s.active.is_some() {return Some(if role==0 {"player request active"} else {"cpu request active"});}
    }
    if let Some(reason)=mii_ordinary_player::preload_pending_reason() {return Some(reason);}
    if let Some(reason)=mii_ordinary_cpu::preload_pending_reason() {return Some(reason);}
    None
}

/// What the body bank's group lifecycle reads before each tick (`native_body_bank::group_lifecycle`).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Foreground {
    /// A foreground request waits for INSTALL and for nothing else.
    pub(crate) waiting: bool,
    /// What the lifecycle's own role's waiting press resolves to.
    pub(crate) target: Option<crate::runtime::roster::cycle_preload::Target>,
}

/// Primary 2026-11-09 07:17Z and 07:34Z: a foreground request is served before the body bank's next speculative step
/// (`body_bank::speculative_step_admitted`) while it waits for INSTALL and for nothing else: a P1 or CPU press here
/// (outside the menu's input grace), a press a Mii owner keeps with every other `begin` blocker clear, a hat request's
/// source load. Not the per-frame partner refresh, and not a request kept for the menu, a recording or a Kirby not yet
/// idle: those waits are their owners', and nothing holds the loads for them. `target` is what `role`'s own press
/// resolves to, so the lifecycle lets the step serving it through (`body_bank::serving_step`).
pub(crate) unsafe fn foreground(role: usize, entry: *const u8, owner: u32) -> Foreground {
    let mut f = Foreground { waiting: crate::runtime::roster::kirby_hats::foreground_pending(), target: None };
    if !menu::captures_input() {
        for r in [Role::Player, Role::Cpu] {
            let request = state_for(r).lock().pending.filter(|p| !matches!(p.selection, Selection::RefreshPartners));
            let Some(request) = request else { continue; };
            f.waiting = true;
            if r as usize == role && request.entry == entry as usize && request.scope.owner == owner {
                f.target = match request.selection {
                    Selection::Direct(target) => Some(target.kind()),
                    Selection::Cycle => ready_kind(entry, owner).and_then(|current|
                        cycle_step(&setting(&MENU), r, current, state_for(r).lock().cursor)).map(|(kind, _)| kind),
                    Selection::RefreshPartners => None,
                }.map(crate::runtime::roster::cycle_preload::Target::fighter);
            }
        }
    }
    if let Some(target) = mii_ordinary_player::foreground(role == Role::Player as usize) {
        f.waiting = true;
        f.target = f.target.or(target);
    }
    if let Some(target) = mii_ordinary_cpu::foreground(role == Role::Cpu as usize) {
        f.waiting = true;
        f.target = f.target.or(target);
    }
    f
}

/// A cycle press's next fighter kind and slot from the live `current` (`service_body`; `foreground` for its target).
fn cycle_step(m: &TrainingModpackMenu, role: Role, current: u32, cursor: Option<usize>) -> Option<(u32, Option<usize>)> {
    let kinds: Vec<_> = roster(m, role).iter().map(|fighter| fighter.kind()).collect();
    let original = cycle_original(role);
    // Slot 0 is told apart from a numbered slot of the same group (Ice Climbers whose
    // Solo preference differs) by the cursor, which a by-group search cannot see.
    let at_original = cursor.is_none() && original.is_some_and(|kind| cycle_position(&[kind], current).is_some());
    if at_original { next_from_original(&kinds, original) } else { next_cycle(current, cursor, &kinds, original) }
}

/// What may pause the Fighters notice: the accepted visible operations of `preload_blocked` only.
/// Visible roster and Mii installs take INSTALL with practice suspended; the preloader's own
/// speculative helper loads, hat-source loads and group prefetches take it without (and a hat
/// request is asset work), so they never read as a pause (C116.2 console "Paused 2/3").
pub(crate) fn notice_blocked() -> bool {
    notice_blocked_with(|| unsafe {mii_backend::ready()})
}
fn notice_blocked_with(backend_ready: impl FnOnce() -> bool) -> bool {
    if mii_auto_init::initializing() && backend_ready() {return true;}
    if INSTALL.suspends_practice()
        || STATES.iter().any(|s| {let s=s.lock();
            s.pending.is_some() || s.active.is_some()}) {return true;}
    if mii_ordinary_player::preload_pending() {return true;}
    if mii_ordinary_cpu::preload_pending() {return true;}
    false
}

pub(crate) fn preload_targets(menu: &TrainingModpackMenu, role:usize)
    -> [Option<crate::runtime::roster::cycle_preload::Target>;crate::runtime::roster::cycle_preload::MAX_TARGETS] {
    let role=if role==0 {Role::Player}else{Role::Cpu};
    if !role.enabled() {return [None;crate::runtime::roster::cycle_preload::MAX_TARGETS];}
    if role==Role::Player {
        if let Some(targets)=mii_ordinary_player::preload_targets(menu) {return targets;}
    }
    if role==Role::Cpu {
        if let Some(targets)=mii_ordinary_cpu::preload_targets(menu) {return targets;}
    }
    let (mut current,mut cursor)={let s=state_for(role).lock();
        let Some((_,kind))=s.observed else {return [None;crate::runtime::roster::cycle_preload::MAX_TARGETS];}; (kind,s.cursor)};
    let mut kinds=crate::engine::swap::ordered_roster::KindList::new(0);
    for f in roster_fixed(menu,role).iter() {kinds.push(f.kind());}
    let original=cycle_original(role);
    let mut targets=[None;crate::runtime::roster::cycle_preload::MAX_TARGETS];
    for target in &mut targets {
        let at_original=cursor.is_none() && original.is_some_and(|k|cycle_position(&[k],current).is_some());
        let Some((kind,next))=(if at_original {next_from_original(&kinds,original)}
            else {next_cycle(current,cursor,&kinds,original)}) else {break;};
        *target=Some(crate::runtime::roster::cycle_preload::Target::fighter(kind));
        current=kind;cursor=next;
    }
    targets
}

/// Hat continuation waits for the remembered practice fighter, including owned
/// Mii transitions, instead of acting on a briefly ready CSS body after return.
pub fn waiting_choice_settled(role: usize) -> bool {
    if busy() { return false; }
    if STATES[role].lock().observed.is_none_or(|(_, kind)| kind != 6) {
        return false;
    }
    // The other role's automatic replacement would cancel a newly queued hat.
    // Wait for both, without nesting roster/memory locks into hat acquisition.
    if STATES.iter().any(|state| {
        let state = state.lock();
        state.pending.is_some() || state.active.is_some()
    }) { return false; }
    let memory = WAITING_MEMORY.lock();
    !memory.restoration_pending([Role::Player.enabled(), Role::Cpu.enabled()])
}

/// Drafts resume after both returning entries have been observed and remembered
/// choices reconciled. Resuming on the first ready CSS body would let the later
/// automatic roster install close an unfinished panel as ordinary swap cleanup.
pub fn waiting_drafts_ready(menu: &TrainingModpackMenu) -> bool {
    if busy() { return false; }
    if STATES.iter().any(|state| {
        let state = state.lock();
        state.observed.is_none() || state.pending.is_some() || state.active.is_some()
    }) { return false; }
    !WAITING_MEMORY.lock()
        .restoration_pending([Role::enabled_with(Role::Player, || *menu), true])
}

/// Suspending installs that ended without the fighter applied (CRASH-0900: a deferred L+R+A reset is cancelled
/// when this moves; `lra_reset::install_ended_ok`).
static INSTALL_ABORTS: AtomicU32 = AtomicU32::new(0);
pub(crate) fn install_aborts() -> u32 {
    INSTALL_ABORTS.load(Ordering::Acquire)
}
fn finish_install(token: InstallToken, reason: &str) -> bool {
    let suspending = INSTALL.owns(token) && INSTALL.suspends_practice();
    let finished = INSTALL.finish(token);
    if finished && suspending && !crate::model::lra_reset::install_ended_ok(reason) {
        INSTALL_ABORTS.fetch_add(1, Ordering::AcqRel);
    }
    if reason == "managed source destroyed" {
        trace!(
            "[NativeInstall] managed destructor token={:?} finished={} gate_active_after={}",
            token,
            finished,
            INSTALL.active()
        );
    }
    if !finished {
        trace!(
            "[NativeInstall] ignored stale completion token={:?} reason={}",
            token,
            reason
        );
    }
    finished
}

fn original_kind(role: Role) -> Option<u32> {
    let value = ORIGINAL_KINDS[role as usize].load(Ordering::Acquire);
    (value != u32::MAX).then_some(value & 0xff)
}
fn original_pick(role: Role) -> Option<(TrioFighter, u8)> {
    let value = ORIGINAL_KINDS[role as usize].load(Ordering::Acquire);
    let costume = (value >> 8) as u8;
    TrioFighter::at_costume(value & 0xff, costume).map(|fighter| (fighter, costume))
}

/// Published only from a ready native descriptor, not from an unapplied preference.
pub fn solo_popo_active(cpu: bool) -> bool {
    let role = if cpu { Role::Cpu } else { Role::Player };
    scope(role).is_some() && SOLO_ACTIVE[role as usize].load(Ordering::Acquire)
}

/// Forms for a fighter that is not at a known numbered slot: slot 0 or a direct pick.
fn requested_forms(m: &TrainingModpackMenu, role: Role, kind: u32) -> Forms {
    requested_forms_at(m, role, kind, None)
}

/// `slot` is the numbered cycle position holding the fighter. The same Ice Climbers kind
/// takes the original preference at Player slot 0 and the cycle's at a numbered slot.
fn requested_forms_at(m: &TrainingModpackMenu, role: Role, kind: u32, slot: Option<usize>) -> Forms {
    configured_forms(m, role == Role::Cpu, original_kind(role), kind, slot.is_some())
}

/// A palette-only restore of an explicitly chosen Ice Climbers load keeps the live partners.
unsafe fn saved_partner_forms(entry: *const u8, owner: u32, kind: u32, retain: bool) -> Option<Forms> {
    if !retain || kind != 0x4b { return None; }
    ready_forms(entry, owner).filter(|&(_, live)| live == kind).map(|(forms, _)| forms)
}

fn publish_partners(role: Role, forms: Forms) {
    SOLO_ACTIVE[role as usize].store(forms == Forms::solo_popo(), Ordering::Release);
}

/// Ordinary slot 0 for this role. A CPU Mii class kind is not a saved identity;
/// that return belongs to the saved-Mii cycle, not a default Swordfighter load.
fn cycle_original(role: Role) -> Option<u32> {
    let kind = original_kind(role)?;
    if role == Role::Cpu && (0x48..=0x4a).contains(&kind) {
        return None;
    }
    Some(kind)
}

fn notify_args(role: Role, args: std::fmt::Arguments<'_>) {
    let title = if role == Role::Player {
        "Player Character"
    } else {
        "CPU Character"
    };
    training::ui::notifications::notification_args(title.into(), args, 180);
}

fn notify_selection(role: Role, fighter: TrioFighter, slot: Option<usize>) {
    match slot {
        Some(index) => notify_args(role, format_args!("{}. {}", index + 1, fighter.name())),
        None if cycle_original(role) == Some(fighter.kind()) => notify_args(role, format_args!("0. {}", fighter.name())),
        None => notify(role, fighter.name().into()),
    }
}

fn roster(m: &TrainingModpackMenu, role: Role) -> Vec<TrioFighter> {
    roster_fixed(m, role).to_vec()
}

/// `roster` without heap (the preload planner's per-tick form).
fn roster_fixed(m: &TrainingModpackMenu, role: Role) -> crate::engine::swap::ordered_roster::FighterList {
    let excluded = cycle_excluded(m, role);
    // P-CYCLE: the one cycle list (`cycle_members`), with no Mii class: this loader cannot load a Mii, and while it
    // serves the cycle no Mii owner does, so the menu's published admission is none too.
    let roster = match role {
        Role::Player => m.player_roster,
        Role::Cpu => m.cpu_roster,
    };
    crate::engine::swap::cycle_members::cycle_members_excluding(roster, crate::engine::swap::cycle_members::NO_MII, excluded)
}

/// Ready Fighters shortfall: the role's live fighter and cycle cursor, as the walkers step from them.
fn cycle_slot(role: Role) -> Option<(u32, Option<usize>)> {
    let s = state_for(role).lock();
    s.observed.map(|(_, kind)| (kind, s.cursor))
}

/// The fighter group slot 0 takes out of the numbered cycle (`roster_grid::cycle_exclusion`).
fn cycle_excluded(m: &TrainingModpackMenu, role: Role) -> Option<u32> {
    if separate_original_group(m, role as usize).is_some() { return None; }
    cycle_original(role)
}

pub(super) fn separate_original_group(m: &TrainingModpackMenu, index: usize) -> Option<u32> {
    let role = if index == 0 { Role::Player } else { Role::Cpu };
    let roster = if index == 0 { m.player_roster } else { m.cpu_roster };
    crate::engine::swap::cycle_members::allowed_original_group(original_pick(role).map(|p| p.0),
        roster, index == 0 && m.solo_popo_original != m.solo_popo_player_cycle)
}

/// The CPU cycle's Mii admission as the CPU Mii owner last computed it (`cycle_members::cpu_admission`, published from
/// its service; none while it is not qualified). Every CPU cycle walker and the menu read this one answer (P-CYCLE).
pub(crate) fn cpu_cycle_admission() -> crate::engine::swap::cycle_members::MiiAdmission {
    return mii_ordinary_cpu::published_admission();
}

/// The Player cycle's Mii admission as the Player Mii owner last computed it (`cycle_members::player_admission`,
/// published from its service; none while it is not qualified). Every Player cycle walker and the menu read this one
/// answer (P1-CYCLE).
pub(crate) fn player_cycle_admission() -> crate::engine::swap::cycle_members::MiiAdmission {
    return mii_ordinary_player::published_admission();
}

/// What the portrait grid shows of the cycles (P-CYCLE, P1-CYCLE): each role's Mii admission, and each role's slot 0
/// (`[Player, CPU]`: the scene's original kind, the fighter the cycle returns to) while a practice scene has one.
/// Atomics only: the menu worker reads them, never an owner.
pub fn cycle_facts() -> (crate::engine::swap::cycle_members::MiiAdmission, crate::engine::swap::cycle_members::MiiAdmission, [Option<u32>; 2]) {
    (player_cycle_admission(), cpu_cycle_admission(), [Role::Player, Role::Cpu].map(|r| original_pick(r).map(|(f, _)| f.encoded())))
}

/// Numbered slot of `kind`'s group in `role`'s current cycle.
fn locate(m: &TrainingModpackMenu, role: Role, kind: u32) -> Option<usize> {
    // No heap: the settings re-plan runs on the game frame (`compat::menu::service_roster_change`).
    let mut kinds = crate::engine::swap::ordered_roster::KindList::new(0);
    for fighter in roster_fixed(m, role).iter() {
        kinds.push(fighter.kind());
    }
    cycle_position(&kinds, kind)
}

fn notify(role: Role, message: std::borrow::Cow<'static, str>) {
    let title = if role == Role::Player {
        "Player Character"
    } else {
        "CPU Character"
    };
    training::ui::notifications::notification(title.into(), message, 180);
}

/// Called after committing menu values. Editing an unrelated option must not
/// replace a fighter, and navigating/highlighting a fighter is not a request.
/// LEAD-1: this is the roster lists' re-plan only; fighter loads come from the versioned dispatch record ([`menu_dispatch`]).
pub fn settings_changed(previous: &TrainingModpackMenu) {
    let current = setting(&MENU);
    roster_settings_changed(previous, &current);
}

/// LEAD-1 (review R1/R2): the fighter loads one publication caused (a changed selection, Player Swapping turning On, the menu
/// close's explicit pick), at most one per role per cause (`compat::menu::DISPATCH`). The target is the record's, the committed
/// pick, never a later game-side writeback of the live menu, so a load completing after the publish cannot erase the pick.
pub fn menu_dispatch(due: [Option<crate::engine::swap::cycle_members::RoleDispatch>; 2]) {
    for role in [Role::Player, Role::Cpu] {
        let Some(cause) = due[role as usize] else { continue };
        let Some(fighter) = TrioFighter::from_encoded(cause.target) else {
            trace!("[CharacterRoster] menu dispatch role={:?} kind=0x{:x}: not a roster fighter", role, cause.target);
            continue;
        };
        let admission = queue_admitted(role, Selection::direct(fighter), false, cause.once);
        trace!("[CharacterRoster] menu dispatch role={:?} kind=0x{:x} once={} cause={} admission={:?}",
            role, cause.target, cause.once, cause.cause, admission);
    }
}

/// The roster-list part of a settings change: the preload grace and each role's numbered cursor (no fighter request).
fn roster_settings_changed(previous: &TrainingModpackMenu, current: &TrainingModpackMenu) {
    let current = *current;
    if previous.player_roster != current.player_roster
        || previous.cpu_roster != current.cpu_roster
        || previous.player_kirby_hats != current.player_kirby_hats
        || previous.cpu_kirby_hats != current.cpu_kirby_hats
        || previous.solo_popo_original != current.solo_popo_original
        || previous.solo_popo_player_cycle != current.solo_popo_player_cycle
        || previous.solo_popo_cpu != current.solo_popo_cpu
        || previous.trio_practice != current.trio_practice
    {
        crate::runtime::roster::cycle_preload::reset_admission_grace();
    }
    for role in [Role::Player, Role::Cpu] {
        // No heap (`roster_fixed`, the trace's `DebugIter`): this runs on the game frame (`compat::menu::service_roster_change`).
        if *roster_fixed(previous, role) != *roster_fixed(&current, role) {
            let mut state = state_for(role).lock();
            state.revision = state.revision.wrapping_add(1);
            // A numbered fighter keeps its slot intent through an edit (Ice Climbers can be
            // both slot 0 and numbered). A removed entry keeps a stale hint: the
            // next cycle validates it by kind, while Solo preference still follows
            // the numbered origin until an explicit return to slot 0.
            let live = state.observed.map(|(_, kind)| kind);
            state.cursor = state.cursor.map(|old|
                live.and_then(|kind| locate(&current, role, kind)).unwrap_or(old));
            trace!(
                "[CharacterRoster] settings role={:?} size={} kinds={:x?}",
                role,
                roster_fixed(&current, role).len(),
                crate::engine::compat::fixed::DebugIter(roster_fixed(&current, role).iter().map(|f| f.kind()))
            );
        }
    }
}

fn queue(role: Role, selection: Selection) {
    queue_request(role, selection, false);
}

fn queue_request(role: Role, selection: Selection, restoring: bool) {
    queue_admitted(role, selection, restoring, false);
}

/// `once`: one explicit Direct load outside the cycle; the role's cycle setting
/// (Player Swapping) does not refuse it and is not changed by it.
/// The result says what became of the request (LEAD-1 review F4); every outcome a user's request can see that is not
/// Accepted or Superseded has already shown its notice.
fn queue_admitted(role: Role, selection: Selection, restoring: bool, once: bool) -> Admission {
    // An automatic partner refresh reconciles the live fighter, so it belongs to that fighter's owner (Mash out's
    // temporary CPU is Practice): it never persists the practice fighter into the user's choice.
    let owner = match selection {
        Selection::RefreshPartners => state_for(role).lock().observed.map_or(Requester::User, |(_, kind)| live_owner(role, kind)),
        _ => Requester::User,
    };
    queue_owned(role, selection, restoring, once, owner)
}

/// `queue_admitted` on behalf of `owner`: the ordinary CPU owner keeps it with the request, and the receipt and the
/// persisted choice follow it at completion (`ordinary_player::cpu_receipt`).
fn queue_owned(role: Role, selection: Selection, restoring: bool, once: bool, owner: Requester) -> Admission {
    queue_admitted_with(role, selection, restoring, once, owner, || setting(&MENU), || scope(role))
}
fn queue_admitted_with(role: Role, selection: Selection, restoring: bool, once: bool, owner: Requester,
    read_menu: impl Fn() -> TrainingModpackMenu, read_scope: impl FnOnce() -> Option<Scope>) -> Admission {
    // FAIL 2: a user's request leaves one line on every path, including the ones that drop it.
    let refresh = matches!(selection, Selection::RefreshPartners);
    let saved_costume = owner == Requester::SavedCostume;
    let user = !restoring && !refresh && owner.user_choice();
    if !admitted(role.enabled_with(&read_menu), once, refresh) {
        if user {
            trace!("[CharacterRoster] request ignored role={:?} selection={:?}: this role's roster cycle is off", role, selection);
        }
        return Admission::Unavailable;
    }
    if BASE.load(Ordering::Acquire) == 0 || !crate::runtime::roster::character_lifecycle::native_hooks_ready() {
        trace!("[CharacterRoster] request ignored role={:?} selection={:?}: native hooks unavailable", role, selection);
        notify(role, "Unavailable on this game version".into());
        return Admission::Unavailable;
    }
    let Some(scope) = read_scope() else {
        if user {
            trace!("[CharacterRoster] request ignored role={:?} selection={:?}: not a practice scene", role, selection);
            // LEAD-1 review R3a: a user's request outside practice is told, never dropped silently.
            notify(role, "Not a practice scene".into());
        }
        return Admission::Unavailable;
    };
    let occupied = if busy() {
        Some(crate::engine::mii::ordinary_cpu::SWAP_BUSY_NOTICE)
    } else if recording_blocks(owner) {
        Some(RECORDING_BUSY)
    } else if state_blocks_roster(saved_costume) {
        Some("Wait for the save-state restore to finish")
    } else if lobby::native_ui_busy() {
        Some("Close the current game menu before swapping")
    } else if button_config::has_pending_request() {
        Some("Finish the current shortcut before swapping")
    } else {
        None
    };
    if let Some(reason) = occupied {
        if user {
            trace!("[CharacterRoster] request rejected: {}", reason);
            notify(role, reason.into());
        }
        return Admission::Busy;
    }
    sources::pause_preload();
    if crate::runtime::roster::cycle_preload_config::snapshot().measurements
        && !restoring && !matches!(selection,Selection::RefreshPartners) {
        let target=match selection {Selection::Direct(f)=>Some(crate::runtime::roster::cycle_preload::Target::fighter(f.kind())),Selection::Cycle=>
            preload_targets(&read_menu(),role as usize)[0],_=>None};
        if let Some(target)=target {crate::runtime::roster::cycle_preload::request(role as usize,false,target);}
    }
    let user_request = user;
    // LEAD-1 review R3c: an ordinary Mii owner reports what it did (admitted, refused as busy with its own notice, unavailable
    // with its own notice, or a coalesced refresh); `None` leaves the request to the next owner.
    if let Some(admission)=mii_ordinary_player::intercept_with(role,selection,user_request,owner,&read_menu){
        if user {trace!("[CharacterRoster] request handed to the ordinary Mii owner role={:?} selection={:?} admission={:?}",role,selection,admission);}
        return admission;
    }
    // The CPU owner logs its own acceptance or refusal.
    if let Some(admission)=mii_ordinary_cpu::intercept_with(role,selection,user_request,owner,&read_menu){return admission;}
    if let Some(accepted)=mii_saved_alpha::intercept_with(role,selection,&read_menu){
        if user {trace!("[CharacterRoster] request handed to the saved Mii owner role={:?} selection={:?}",role,selection);}
        return if accepted { Admission::Accepted } else { Admission::Owned };
    }
    let mut state = state_for(role).lock();
    // The callback's restore peek may race a manual request. The role lock also
    // protects manual enqueue/cancellation: never overwrite newer explicit intent.
    if restoring
        && (state.pending.is_some()
            || state.active.is_some()
            || !matches!(selection, Selection::Direct(target)
                if WAITING_MEMORY.lock().restore_target(role as usize).is_some_and(|v|!v.owned && v.fighter==target.fighter)))
    {
        return Admission::Superseded;
    }
    let Some((entry, _)) = state.observed else {
        drop(state);
        trace!("[CharacterRoster] request rejected: no current practice entry");
        if !matches!(selection, Selection::RefreshPartners) {
            notify(
                role,
                "Wait for the practice character to finish loading".into(),
            );
        }
        return Admission::Unavailable;
    };
    // LEAD-1 review F4: a load the user chose never silently replaces a user's load still waiting; an automatic one (a
    // restore, a partner refresh) it supersedes.
    let admission = if once && user {
        over_pending(state.pending.map(|p| !p.restoring && !matches!(p.selection, Selection::RefreshPartners)))
    } else {
        Admission::Accepted
    };
    if admission == Admission::Busy {
        drop(state);
        trace!("[CharacterRoster] request rejected: {}", crate::engine::swap::cycle_members::FIGHTER_STILL_LOADING);
        notify(role, crate::engine::swap::cycle_members::FIGHTER_STILL_LOADING.into());
        return admission;
    }
    // A newer request takes the place of one still waiting.
    if let Some(replaced) = state.pending {
        clip_dropped(role, replaced.selection, !replaced.restoring && replaced.requester.user_choice());
    }
    state.pending = Some(Request {
        scope,
        epoch: state.epoch,
        entry,
        selection,
        age: 0,
        reload_wait: ReloadWait::NEW,
        restoring,
        requester: owner,
        once,
    });
    if scope.waiting() && user {
        WAITING_MEMORY.lock().manual_request(role as usize);
    }
    trace!(
        "[CharacterRoster] queued owner={} entry=0x{:x} epoch={} selection={:?}",
        scope.owner,
        entry,
        state.epoch,
        selection
    );
    admission
}

/// True when visible loaders have finished and a CPU request can be queued.
pub fn cpu_reload_ready() -> bool {
    cpu_reload_ready_with(|| scope(Role::Cpu), notice_blocked)
}
fn cpu_reload_ready_with(read_scope: impl FnOnce() -> Option<Scope>, blocked: impl FnOnce() -> bool) -> bool {
    if blocked()
        || training::recording_or_playback()
        || training::save_states::is_loading()
        || lobby::native_ui_busy()
        || button_config::has_pending_request()
        || menu::captures_input()
    {
        return false;
    }
    let state = state_for(Role::Cpu).lock();
    state.pending.is_none() && state.observed.is_some() && read_scope().is_some()
}

/// Fresh menu/scope values for this game callback; Busy is handled before a mailbox drains.
pub struct CpuRequestContext {
    pub menu: TrainingModpackMenu,
    scope: Option<Scope>,
    active: bool,
}
pub fn try_cpu_request_context() -> Result<CpuRequestContext, crate::runtime::compat::menu::MenuBusy> {
    let menu = crate::runtime::compat::menu::try_current_menu()?;
    let active = lobby::try_active()?;
    Ok(CpuRequestContext { menu, scope: scope_with(Role::Cpu, || active), active })
}
pub fn cpu_reload_ready_in(context: &CpuRequestContext) -> bool {
    cpu_reload_ready_with(|| context.scope, || notice_blocked_with(|| unsafe { mii_backend::ready_with(context.active) }))
}

/// Ask the existing loader to change the CPU to `kind`. Values only.
/// True when any loader accepted it. A kind outside the roster notifies once and does not queue.
pub fn request_cpu_kind(kind: u32) -> bool {
    request_cpu_kind_with(kind, |fighter| queue_admitted(Role::Cpu, Selection::direct(fighter), false, false))
}
pub fn request_cpu_kind_in(context: &CpuRequestContext, kind: u32) -> bool {
    request_cpu_kind_with(kind, |fighter| {
        queue_admitted_with(Role::Cpu, Selection::direct(fighter), false, false, Requester::RecordingSwitch, || context.menu, || context.scope)
    })
}
fn request_cpu_kind_with(kind: u32, enqueue_fighter: impl FnOnce(TrioFighter) -> Admission) -> bool {
    let Some(fighter) = TrioFighter::from_kind(kind) else {
        notify(Role::Cpu, "Named macro fighter is not available".into());
        return false;
    };
    if state_for(Role::Cpu).lock().pending.is_some() {
        return false;
    }
    matches!(enqueue_fighter(fighter), Admission::Accepted | Admission::Superseded)
}

/// `request_cpu_kind` for a practice game's own temporary CPU fighter (Mash out's attacker and its restore): applied
/// without the CPU Character receipt and never persisted as the user's choice.
pub fn request_practice_cpu(look: FighterLook) -> bool {
    crate::runtime::scene::receipt().is_some_and(|session| request_practice_cpu_in(session, look))
}

pub fn request_practice_cpu_in(session: crate::runtime::scene::Session, look: FighterLook) -> bool {
    if state_for(Role::Cpu).lock().pending.is_some() {
        return false;
    }
    matches!(queue_admitted_with(Role::Cpu, Selection::Direct(look), false, false, Requester::Practice,
        || setting(&MENU), || scope(Role::Cpu).filter(|s| s.session == session)), Admission::Accepted | Admission::Superseded)
}

/// The caller supplies the live CPU kind and its checked accessor on the game thread.
pub(crate) unsafe fn observed_practice_cpu(kind: u32, accessor: usize) -> Option<FighterLook> {
    if TrioFighter::supports_form(kind) {
        let colour = crate::runtime::features::states::body_costume(kind, accessor)?;
        FighterLook::exact(kind, colour)
    } else {
        TrioFighter::from_kind(kind).map(FighterLook::relative)
    }
}

/// Restore the checked palette from a state; either role can request a one-off load.
pub(in crate::runtime) fn request_saved_costume(origin: crate::runtime::scene::Session, player: bool, kind: u32, costume: u8) -> bool {
    let Some(pick) = FighterLook::exact(kind, costume) else { return false; };
    let role = if player { Role::Player } else { Role::Cpu };
    let admitted = queue_admitted_with(role, Selection::Direct(pick), false, true, Requester::SavedCostume,
        || setting(&MENU), || scope(role).filter(|scope| scope.session == origin));
    matches!(admitted, Admission::Accepted | Admission::Superseded)
}

pub(in crate::runtime) fn saved_costume_pending(player: bool) -> bool {
    let role = if player { Role::Player } else { Role::Cpu };
    let pending = { let state = state_for(role).lock(); state.active.is_some() || state.pending.is_some() };
    pending || if player { mii_ordinary_player::preload_pending() } else { mii_ordinary_cpu::preload_pending() }
}

fn clear_roster_session(player: bool, kind: u32, colour: u8, saved: bool) {
    training::clear_session_state_for(!saved && super::roster_requests::owns_install(player, kind),
        saved.then_some((usize::from(!player), kind, colour)));
}

/// Player 1's fighter kind as the loader last observed it (None before a practice entry).
pub fn player_kind() -> Option<u32> {
    state_for(Role::Player).lock().observed.map(|(_, kind)| kind)
}

pub fn cpu_kind() -> Option<u32> {
    state_for(Role::Cpu).lock().observed.map(|(_, kind)| kind)
}

/// Ask the existing loader to change Player 1 to `kind` (a combo's recorded
/// fighter, SPEC-input-07 §4a): the Direct request a Player Character pick makes,
/// as one explicit load the user chose, so Player Swapping Off does not refuse it
/// (that setting keeps the plugin from cycling P1 on its own; it is not changed).
/// True when a loader accepted the request; otherwise its notice says why.
pub fn request_player_kind(kind: u32) -> bool {
    request_owned_kind(Role::Player, kind, Requester::User)
}

pub(super) fn request_recording_kind(player: bool, kind: u32, owner: Requester) -> bool {
    request_owned_kind(if player { Role::Player } else { Role::Cpu }, kind, owner)
}

fn request_owned_kind(role: Role, kind: u32, owner: Requester) -> bool {
    let Some(fighter) = TrioFighter::from_kind(kind) else {
        return false;
    };
    if state_for(role).lock().pending.is_some() {
        return false;
    }
    matches!(queue_owned(role, Selection::direct(fighter), false, role == Role::Player, owner), Admission::Accepted | Admission::Superseded)
}

/// The clip editor's B (`roster_requests`): a user's direct request for `kind` that still waits, with no load begun for
/// it, is removed. False when there is none: the roster has begun, dropped or never held it.
pub(crate) fn withdraw_direct(player: bool, kind: u32) -> bool {
    let mut state = state_for(if player { Role::Player } else { Role::Cpu }).lock();
    let waits = state.pending.is_some_and(|request| !request.restoring && request.requester.user_choice()
        && matches!(request.selection, Selection::Direct(fighter) if fighter.kind() == kind));
    if waits {
        state.pending = None;
    }
    waits
}

/// The roster gives up a request after admission: the clip editor's switch is told (`roster_requests::note_drop`).
/// The request's two facts by value: a reference would put the whole request on the caller's stack.
#[inline(never)]
fn clip_dropped(role: Role, selection: Selection, user: bool) {
    if let (Selection::Direct(fighter), true) = (selection, user) {
        super::roster_requests::note_drop(role == Role::Player, Some(fighter.kind()));
    }
}

fn clip_commits(role: Role, selection: Selection, user: bool) -> bool {
    match (user, selection) {
        (true, Selection::Direct(f)) => super::roster_requests::commit_direct(role == Role::Player, f.kind()),
        _ => true,
    }
}

/// Runs before the delay queue. Consume only our request, giving conflicting
/// save/record/menu requests precedence. Preserve suppression through a held
/// chord so it cannot turn into a delayed taunt or a player trio request.
pub fn handle_input(out: &mut MappedInputs) {
    let player = button_config::consume_player_cycle_request();
    let cpu = button_config::consume_cpu_cycle_request();
    if player || cpu {
        if let Some(reason) = chord_dropped() {
            trace!("[CharacterRoster] cycle chord dropped player={} cpu={}: {}", player, cpu, reason);
        } else {
            OWNED_BUTTONS.store(out.buttons.bits(), Ordering::Relaxed);
            if player && cpu {
                notify(
                    Role::Player,
                    "Use different mappings for player and CPU".into(),
                );
            } else {
                queue(
                    if player { Role::Player } else { Role::Cpu },
                    Selection::Cycle,
                );
            }
        }
    }
    suppress_owned_buttons(out);
}

/// Why a consumed cycle chord does not reach the loader: another shortcut or the menu
/// owns this input. FAIL 2: the drop is logged, never silent.
fn chord_dropped() -> Option<&'static str> {
    if button_config::has_pending_request() {
        Some("another shortcut pending")
    } else if menu::captures_input() {
        Some("menu captures input")
    } else {
        None
    }
}

/// Keep a consumed chord suppressed through the native body-loading interval,
/// when the rest of the practice hooks intentionally return early.
pub fn suppress_owned_buttons(out: &mut MappedInputs) {
    let owned = OWNED_BUTTONS.load(Ordering::Relaxed) & out.buttons.bits();
    OWNED_BUTTONS.store(owned, Ordering::Relaxed);
    out.buttons.remove(Buttons::from_bits_truncate(owned));
}

/// The controller operating the CPU under native Behavior=Control
/// (`practice::cpu_operator`). Its CPU cycle chord queues the CPU role only, through
/// P1's gates and loader; P1's chord and its suppression stay separate.
pub fn handle_cpu_operator_input(player_idx: i32, out: &mut MappedInputs, cycle: bool) {
    if cycle {
        if let Some(reason) = chord_dropped() {
            trace!("[CharacterRoster] operator cycle chord dropped controller={}: {}", player_idx, reason);
        } else {
            OPERATOR_BUTTONS.store(operator_buttons(player_idx, out.buttons.bits()), Ordering::Relaxed);
            queue(Role::Cpu, Selection::Cycle);
        }
    }
    suppress_operator_buttons(player_idx, out);
}

/// The operator's consumed chord stays suppressed on its own mapping only, including
/// through the native body-loading interval.
pub fn suppress_operator_buttons(player_idx: i32, out: &mut MappedInputs) {
    let stored = OPERATOR_BUTTONS.load(Ordering::Relaxed);
    if stored >> 32 != u64::from(player_idx as u32) {
        return;
    }
    let owned = stored as u32 & out.buttons.bits();
    OPERATOR_BUTTONS.store(operator_buttons(player_idx, owned), Ordering::Relaxed);
    out.buttons.remove(Buttons::from_bits_truncate(owned));
}

fn operator_buttons(player_idx: i32, buttons: u32) -> u64 {
    (u64::from(player_idx as u32) << 32) | u64::from(buttons)
}

/// Cancel plugin intent immediately. An already installed native reload belongs
/// to the native scene teardown; never clear its flags or force its state ahead.
pub fn scene_changed(mode: game_mode::Mode) {
    EDITOR_RETURN.lock().scene_changed();
    // CRASH-0900 review R3: a deferred L+R+A reset never outlives its scene.
    crate::model::lra_reset::lifecycle_exit();
    crate::runtime::diag_log::retire_evidence();
    body_bank::scene_changed();
    mii_saved_alpha::scene_changed();
    body_bank::adopt_scene_generation();
    sources::scene_changed();
    mii_hud_portrait::scene_changed();
    crate::runtime::roster::character_items::scene_changed();
    let same_lobby = WAITING_MEMORY
        .lock()
        .scene_changed(mode.initialized, mode.melee, mode.mode);
    crate::runtime::roster::kirby_hats::scene_changed(same_lobby);
    training::named_macros::waiting_scene_changed(same_lobby);
    OWNED_BUTTONS.store(0, Ordering::Relaxed);
    OPERATOR_BUTTONS.store(0, Ordering::Relaxed);
    for role in [Role::Player, Role::Cpu] {
        ORIGINAL_KINDS[role as usize].store(u32::MAX, Ordering::Release);
        SOLO_ACTIVE[role as usize].store(false, Ordering::Release);
        // Whatever load the role had, the Mii owners' included, goes with the scene.
        super::roster_requests::note_drop(role == Role::Player, None);
        let mut state = state_for(role).lock();
        state.epoch = state.epoch.wrapping_add(1);
        state.pending = None;
        state.commit_slot(None, None);
        state.loaded = None;
        state.observed = None;
        state.presented.retire();
        REBUILT[role as usize].store(false, Ordering::Release);
        if let Some(active) = state.active.as_mut() {
            active.departed = true;
            trace!("[CharacterRoster] scene departure during reload owner={} target=0x{:x} phase=0x{:x}; native teardown owns cancellation",
                active.scope.owner, active.target.kind(), active.phase);
        }
    }
}

#[inline]
fn aligned(ptr: *const u8) -> bool {
    crate::engine::seams::native_fields::object(ptr as usize)
}

// Required entry fields are borrowed only inside the qualified roster callback
// or install transaction. This helper neither owns nor extends their lifetime.
#[inline]
unsafe fn read<T: Copy>(entry: *const u8, offset: usize) -> T {
    crate::engine::seams::native_fields::read_unchecked(entry as usize, offset)
}

unsafe fn active_body(entry: *const u8, owner: u32, kind: u32) -> bool {
    ready_kind(entry, owner) == Some(kind)
}

unsafe fn ready_kind(entry: *const u8, owner: u32) -> Option<u32> {
    ready_forms(entry, owner).map(|(_, kind)| kind)
}

/// Borrow the outgoing pose only within the qualified visible loader callback.
/// All ordinary/exact-Mii reloads share this preflight; parked sources do not.
unsafe fn capture_reload_pose(origin: scene::Session, entry: *mut u8, owner: u32) -> Option<OwnedReloadPose> {
    use smash::app::{lua_bind::{PostureModule, StatusModule}, BattleObjectModuleAccessor};
    use smash::lib::lua_const::{FIGHTER_STATUS_KIND_DEAD, FIGHTER_STATUS_KIND_REBIRTH,
        FIGHTER_STATUS_KIND_ENTRY, FIGHTER_STATUS_KIND_STANDBY};
    let owned = ReloadOwner::capture(origin, entry, owner)?;
    let pose = native_reload_pose::capture(BASE.load(Ordering::Acquire), entry as usize, owner, |module| {
        if module != owned.accessor || !owned.live() { return None; }
        let module = module as *mut BattleObjectModuleAccessor;
        let status = StatusModule::status_kind(module);
        if !owned.live() { return None; }
        let ready = crate::runtime::compat::common::is_ready_go();
        if !owned.live() { return None; }
        if !ready || [*FIGHTER_STATUS_KIND_DEAD, *FIGHTER_STATUS_KIND_REBIRTH,
            *FIGHTER_STATUS_KIND_ENTRY, *FIGHTER_STATUS_KIND_STANDBY].contains(&status)
        {
            return Some(native_reload_pose::SpawnPose::Native);
        }
        let position = PostureModule::pos(module);
        if !owned.live() || position.is_null() { return None; }
        let position = [(*position).x, (*position).y, (*position).z];
        let facing = PostureModule::lr(module);
        owned.live().then_some(native_reload_pose::SpawnPose::Current(position, facing))
    })?;
    Some(OwnedReloadPose { owned, pose })
}

/// The visible callback and the outgoing active cell, carried until native dispatch.
#[derive(Clone, Copy)]
struct ReloadOwner {
    origin: scene::Session,
    mode: Option<game_mode::Mode>,
    owner: u32,
    entry: *mut u8,
    index: usize,
    actor: *const u8,
    object_id: u32,
    accessor: usize,
    information: usize,
}

impl ReloadOwner {
    #[inline(never)]
    unsafe fn capture(origin: scene::Session, entry: *mut u8, owner: u32) -> Option<Self> {
        let mode = game_mode::current();
        if scene::receipt() != Some(origin) || native_source::entry(owner) != Some(entry.cast_const())
            || !scene::PRACTICE.owns(origin)
        { return None; }
        let index = read::<u8>(entry, 0x5918) as usize;
        if index >= 3 || index >= read::<u32>(entry, 0x14) as usize { return None; }
        let actor = read::<*const u8>(entry, 0x4160 + index * 8);
        if !aligned(actor) || read::<usize>(actor, 0) != BASE.load(Ordering::Acquire) + 0x4f80210 {
            return None;
        }
        let object_id = read::<u32>(actor, 8);
        let accessor = read::<usize>(actor, 0x20);
        let information = read::<usize>(entry, 0xf8);
        let owned = Self { origin, mode, owner, entry, index, actor, object_id, accessor, information };
        (aligned(accessor as *const u8) && aligned(information as *const u8) && owned.bound()).then_some(owned)
    }

    /// Only raw fields, after the current entry has been proved by the manager or by the locked Mii map.
    unsafe fn bound(self) -> bool {
        scene::PRACTICE.owns(self.origin) && read::<u32>(self.entry, 0xe0) == self.owner
            && read::<usize>(self.entry, 0xf8) == self.information
            && read::<u8>(self.entry, 0x5918) as usize == self.index
            && read::<*const u8>(self.entry, 0x4160 + self.index * 8) == self.actor
            && read::<u32>(self.actor, 8) == self.object_id
            && read::<usize>(self.actor, 0x20) == self.accessor
    }

    /// Native G may wait across a mode transition ahead of the practice clock.
    /// Under G, prove the original raw mode and binding without another game call.
    unsafe fn bound_in_mode(self, install: InstallToken) -> bool {
        self.mode.is_some() && game_mode::current() == self.mode && INSTALL.owns(install) && self.bound()
    }

    #[inline(never)]
    unsafe fn live(self) -> bool {
        scene::receipt() == Some(self.origin) && native_source::entry(self.owner) == Some(self.entry.cast_const())
            && scene::receipt() == Some(self.origin) && self.bound()
    }

    unsafe fn permits(self, install: InstallToken) -> bool {
        INSTALL.owns(install) && self.live() && INSTALL.owns(install)
    }
}

struct OwnedReloadPose {
    owned: ReloadOwner,
    pose: native_reload_pose::ReloadPose,
}

/// Same callback and entry as preflight, INSTALL owned, no intervening retirement.
/// Stage before native teardown so its asynchronous constructor sees this pose.
unsafe fn reload_at_pose(
    base: usize,
    descriptor: &native_fighter_install::Descriptor,
    pose: OwnedReloadPose,
    costume: Option<u8>,
    install: InstallToken,
) -> bool {
    if !prepare_visible_reload(pose.owned, install, costume.is_some()) { return false; }
    body_bank::retire_for_canonical(pose.owned.entry, descriptor.bytes());
    issue_visible_reload(base, descriptor, pose, costume, install)
}

unsafe fn prepare_visible_reload(owned: ReloadOwner, install: InstallToken, costume: bool) -> bool {
    let live = || owned.permits(install);
    if !live() { return false; }
    if costume {
        body_bank::before_costume_reload(owned.entry, &live);
    } else {
        body_bank::before_reload(owned.entry, &live);
    }
    live()
}

/// After the final native re-resolution, the costume and pose stores have no callbacks before INSTALL.
unsafe fn issue_visible_reload(
    base: usize,
    descriptor: &native_fighter_install::Descriptor,
    pose: OwnedReloadPose,
    costume: Option<u8>,
    install: InstallToken,
) -> bool {
    let OwnedReloadPose { owned, pose } = pose;
    if !owned.permits(install) { return false; }
    if let Some(costume) = costume {
        crate::runtime::roster::presentation::publish_costume(base, owned.owner, costume);
    }
    pose.stage();
    native_fighter_install::install(base, owned.entry, descriptor, native_fighter_install::Flags::Reload);
    true
}

unsafe fn ready_forms(entry: *const u8, owner: u32) -> Option<(Forms, u32)> {
    if !aligned(entry) || read::<u32>(entry, 0xe0) != owner {
        return None;
    }
    if let Some(ready) = body_bank::ready_forms(entry, owner) {
        return Some(ready);
    }
    let state = EntryState {
        count: read(entry, 0x14),
        kinds: [read(entry, 0x18), read(entry, 0x1c), read(entry, 0x20)],
        actor_count: read(entry, 0x28),
        installed: read(entry, 0x4150),
        index: read(entry, 0x5918),
        previous_or_next: read(entry, 0x5919),
        pending: read(entry, 0x591a),
        flags: read(entry, 0x591f),
        outer: read(entry, 0x5920),
        loader: read(entry, 0x591c),
        changing: read(entry, 0x5934),
        guard: read(entry, 0x5935),
    };
    TrioFighter::from_kind(state.kinds[0])?;
    let (forms, live_kind) = state.ready()?;
    for index in 0..forms.count as usize {
        let body = read::<*const u8>(entry, 0x4160 + index * 8);
        if !aligned(body)
            || read::<usize>(body, 0) != BASE.load(Ordering::Acquire) + 0x4f80210
            || read::<u32>(body, 0xc) != forms.kinds[index]
            || read::<u64>(body, 0x10) != u64::from(owner)
            || read::<u8>(body, 0x3a) != forms.body_state(index, state.index)
            || !aligned(read::<*const u8>(body, 0x20))
        {
            return None;
        }
    }
    Some((forms, live_kind))
}

/// `ready_forms` without the roster catalog admission: single-kind Mii entries only.
unsafe fn ready_single_mii(entry: *const u8, owner: u32) -> Option<u32> {
    if !aligned(entry) || read::<u32>(entry, 0xe0) != owner {
        return None;
    }
    let state = EntryState {
        count: read(entry, 0x14),
        kinds: [read(entry, 0x18), read(entry, 0x1c), read(entry, 0x20)],
        actor_count: read(entry, 0x28),
        installed: read(entry, 0x4150),
        index: read(entry, 0x5918),
        previous_or_next: read(entry, 0x5919),
        pending: read(entry, 0x591a),
        flags: read(entry, 0x591f),
        outer: read(entry, 0x5920),
        loader: read(entry, 0x591c),
        changing: read(entry, 0x5934),
        guard: read(entry, 0x5935),
    };
    if !(0x48..=0x4a).contains(&state.kinds[0]) {
        return None;
    }
    // A Mii one-member bank window (flags 4, count 1, `R` holding the Mii identity)
    // is the same single body as the canonical entry (MII-GROUPS-DESIGN §4): the
    // value rule `single_mii_bank_window` names the window shape, the bank proves
    // its own descriptor and body receipts, and the body checks below still apply.
    let ready = state.ready().or_else(|| {
        let forms = crate::engine::swap::body_bank::single_mii_bank_window(state)?;
        body_bank::ready_forms(entry, owner).filter(|(bank_forms, _)| *bank_forms == forms)
    });
    let (forms, live_kind) = ready?;
    if forms.count != 1 {
        return None;
    }
    let body = read::<*const u8>(entry, 0x4160);
    if !aligned(body)
        || read::<usize>(body, 0) != BASE.load(Ordering::Acquire) + 0x4f80210
        || read::<u32>(body, 0xc) != live_kind
        || read::<u64>(body, 0x10) != u64::from(owner)
        || read::<u8>(body, 0x3a) != forms.body_state(0, state.index)
        || !aligned(read::<*const u8>(body, 0x20))
    {
        return None;
    }
    Some(live_kind)
}

/// Existing readiness readers only; no native calls or Rust mutexes (also used under G lock).
pub(crate) unsafe fn mii_saved_cpu_visible_ready(entry: *const u8, owner: u32, kind: u32) -> bool {
    if !(0x48..=0x4a).contains(&kind) { return false; }
    match owner {
        0 => ready_forms(entry, owner).is_some_and(|(_, kind)| kind == 9),
        1 => ready_single_mii(entry, owner) == Some(kind),
        _ => false,
    }
}

/// Training's No. of CPUs as the game holds it, for the CPU frame wrapper's role rule (`model::cpu::role::is_cpu_role`):
/// `None` outside native Training, before this cycle's boot or when the count's rows failed. Reads only: no lock, no
/// native call, no allocation (it runs inside the fighter frame hook).
pub(crate) unsafe fn training_cpu_quantity() -> Option<u32> {
    native_source::training_cpu_quantity()
}

/// Called before G lock; the current probe may already own INSTALL, never a roster replacement.
pub(crate) unsafe fn mii_cpu_probe_roster_idle() -> bool {
    crate::model::parked_entries::training_quantity_open(native_source::training_cpu_quantity())
        && !crate::runtime::roster::f9_gate::handover_pending()
        && STATES.iter().all(|state| {
            let state = state.lock();
            state.active.is_none() && state.pending.is_none() && state.loaded.is_none()
        })
}

// This current native callback owns entry lifetime. Cached numeric identities
// below are compared only; no saved fighter/entry/module pointer is dereferenced.
// Pre-service dispatch only. Returning here never suppresses the native call.
unsafe fn service(ctx: &ServiceEntryContext, entry: *mut u8) {
    crate::runtime::roster::hang_trace::ROSTER_SERVICE.hit();
    if !aligned(entry) {
        return;
    }
    let owner = read::<u32>(entry, 0xe0);
    let origin = crate::runtime::scene::receipt();
    body_bank::service(entry, owner, origin);
    sources::service(origin, ctx, entry, owner);
    mii_hud_portrait::service(entry, owner);
    republish_after_rebuild(entry, owner);
    if !matches!(owner, 0 | 1 | 4) {
        return;
    }
    mii_catalog_request::service();
    mii_auto_init::service(entry,owner);
    mii_replay::service(entry,owner);
    if mii_ordinary_player::service(origin,entry,owner){return;}
    if mii_ordinary_cpu::service(origin,entry,owner){return;}
    if mii_saved_alpha::service(origin,entry,owner){return;}
    service_body(origin,entry,owner,ctx.caller_lr());
}

// The ordinary roster's local snapshots must not sit under the Mii install/service frames.
#[inline(never)]
unsafe fn service_body(origin:Option<scene::Session>,entry:*mut u8,owner:u32,_caller_lr:usize) {
    let role = if owner == 0 { Role::Player } else { Role::Cpu };
    let active = state_for(role).lock().active;
    if let Some(mut active) = active {
        if active.entry != entry as usize || active.scope.owner != owner {
            return;
        }
        active.ticks += 1;
        let phase = u32::from(read::<u8>(entry, 0x5920))
            | (u32::from(read::<u8>(entry, 0x591c)) << 8)
            | (u32::from(read::<u8>(entry, 0x5935)) << 16);
        if phase != active.phase {
            active.phase = phase;
            trace!(
                "[CharacterRoster] phase owner={} target=0x{:x} outer={} loader={} guard={} tick={}",
                owner,
                active.target.kind(),
                phase & 255,
                (phase >> 8) & 255,
                phase >> 16,
                active.ticks
            );
        }
        if !active.departed
            && scope(role) == Some(active.scope)
            && ready_forms(entry, owner) == Some((active.forms, active.target.kind()))
            && active.costume.is_none_or(|colour| read::<u8>(entry, 0x41) == colour && body_bank::resource_costume(owner) == Some(colour))
            && read::<u32>(entry, 0x18) == active.target.kind()
            && read::<u8>(entry, 0x5918) == 0
        {
            let mut state = state_for(role).lock();
            if state.epoch != active.epoch
                || state.active.map(|current| current.install) != Some(active.install)
            {
                return;
            }
            state.active = None;
            state.loaded = Some((entry as usize, owner, active.target.kind()));
            state.observed = Some((entry as usize, active.target.kind()));
            state.cursor = active.slot.map(|old| {
                if state.revision == active.revision { old }
                else { locate(&setting(&MENU), role, active.target.kind()).unwrap_or(old) }
            });
            if active.scope.waiting() {
                WAITING_MEMORY
                    .lock()
                    .commit(role as usize, WaitingValue::ordinary(active.target, active.forms, active.slot)
                        .with_costume(read(entry, 0x41)));
            }
            state.partner_preference = active.partner_preference;
            drop(state);
            if active.scope.waiting() {
                crate::runtime::roster::kirby_hats::fighter_committed(role as usize, active.target.kind());
            }
            publish_partners(role, active.forms);
            let requester = if active.requester.user_choice() { live_owner(role, active.target.kind()) } else { active.requester };
            role.sync_selection(active.target, requester);
            mii_hud_portrait::before_refresh(entry, owner, active.target.kind());
            refresh_hud(entry, owner, active.target.kind());
            if owner == 0 {
                mii_ordinary_player::complete_generic(entry, active.install, active.target.kind());
            }
            if role == Role::Cpu {
                mii_ordinary_cpu::complete_generic(entry, active.install, active.target.kind(), active.slot);
            }
            crate::runtime::roster::cycle_preload::foreground_settled();
            finish_install(active.install, "roster ready");
            crate::runtime::roster::cycle_preload::completed(role as usize,false,active.target.kind());
            trace!("[CharacterRoster] complete owner={} target={} kind=0x{:x} slot={:?} ticks={} body_id=0x{:x}",
                owner, active.target.name(), active.target.kind(), active.slot.map(|i| i+1),
                active.ticks, read::<u32>(read::<*const u8>(entry, 0x4160), 8));
            if persists_selection(requester) {
                notify_selection(role, active.target, active.slot);
            }
        } else {
            // Departure cancels plugin intent, but the native entry may finish
            // before it is destroyed. Release only serialization; never publish
            // its old selection, HUD or readiness into the new scene.
            if active.departed
                && ready_forms(entry, owner) == Some((active.forms, active.target.kind()))
                && read::<u8>(entry, 0x5918) == 0
            {
                let mut state = state_for(role).lock();
                if state.active.map(|current| current.install) == Some(active.install) {
                    state.active = None;
                    drop(state);
                    finish_install(active.install, "departed roster completed");
                    trace!("[CharacterRoster] departed install completed owner={}; selection remains cancelled", owner);
                }
                return;
            }
            if active.ticks == 600 {
                trace!("[CharacterRoster] reload stalled owner={} phase=0x{:x} departed={}; no forced native advance", owner, phase, active.departed);
            }
            let mut state = state_for(role).lock();
            if let Some(current) = state.active.as_mut() {
                if current.entry == active.entry && current.epoch == active.epoch {
                    // Preserve a scene-change cancellation from another callback.
                    current.ticks = active.ticks;
                    current.phase = active.phase;
                }
            }
        }
        return;
    }
    if INSTALL.active() {
        return;
    } // Serialize player and CPU resource mutations.
    let request = state_for(role).lock().pending;
    let Some(mut request) = request else {
        // Display the live fighter in the picker, including the initial CSS choice.
        // This permits choosing the same menu fighter again after a cycle.
        if let Some(current_scope) =
            scope(role).filter(|s| s.owner == owner && !menu::captures_input())
        {
            let Some((forms, kind)) = ready_forms(entry, owner) else {
                return;
            };
            if let Some(fighter) = TrioFighter::at_costume(kind, read(entry, 0x41)) {
                let ready_menu = (kind == 0x4b && crate::runtime::compat::common::is_ready_go()).then(|| setting(&MENU));
                let mut state = state_for(role).lock();
                // A new same-owner preview can coexist with a departing entry
                // before the mode changes. Keep the identity acquired for this
                // scene until its destructor or scene invalidation releases it.
                if state
                    .observed
                    .is_some_and(|(identity, _)| identity != entry as usize)
                {
                    return;
                }
                let newly_observed = state.observed != Some((entry as usize, kind));
                if newly_observed {
                    let _ = ORIGINAL_KINDS[role as usize].compare_exchange(
                        u32::MAX,
                        kind | u32::from(read::<u8>(entry, 0x41)) << 8,
                        Ordering::AcqRel,
                        Ordering::Acquire,
                    );
                    state.observed = Some((entry as usize, kind));
                    if state.loaded.is_some_and(|(identity, loaded_owner, _)| {
                        identity == entry as usize && loaded_owner == owner
                    }) {
                        state.loaded = Some((entry as usize, owner, kind));
                    }
                    state.presented.observe(entry as usize, owner, kind);
                    trace!(
                        "[CharacterRoster] observed owner={} entry=0x{:x} kind=0x{:x} epoch={}",
                        owner,
                        entry as usize,
                        kind,
                        state.epoch
                    );
                }
                let refresh = ready_menu.as_ref().is_some_and(|menu| refresh_partner_forms(
                    requested_forms_at(menu, role, kind, state.cursor), forms, &mut state.partner_preference,
                ));
                drop(state);
                publish_partners(role, forms);
                if newly_observed {
                    // Exact native origin capture supplies a saved Mii default. A kind-only
                    // observation must not suppress its configuration on a later return.
                    let exact_origin_pending=mii_backend::current().is_some_and(|l|l.waiting())
                        && (0x48..=0x4a).contains(&kind)
                        && ((role==Role::Player)
                            || (role==Role::Cpu));
                    let fresh_lobby = current_scope.waiting() && {
                        let mut memory = WAITING_MEMORY.lock();
                        if exact_origin_pending {
                            // A Mii's exact origin is captured later; a different fighter is already a new pick.
                            memory.arrived(role as usize, |origin| origin.fighter == fighter)
                        } else {
                            memory.observe(role as usize, WaitingValue::ordinary(fighter,forms,None))
                        }
                    };
                    if fresh_lobby {
                        trace!("[CharacterRoster] fresh waiting lobby; cleared both practice choices");
                        retire_waiting_lobby();
                    }
                    role.sync_selection(fighter, live_owner(role, fighter.kind()));
                }
                if !current_scope.waiting() && retry_editor_return(role, kind) {
                    return;
                }
                // A ready entry can precede the scene's first gameplay frame.
                // Reloading it during stage initialization races the native
                // fighter/script setup. Reconcile persisted Solo only once the
                // match is active; menu changes use the same native boundary.
                if refresh {
                    queue(role, Selection::RefreshPartners);
                    return;
                }
                if current_scope.waiting() && role.enabled() {
                    let target = WAITING_MEMORY.lock().restore_target(role as usize);
                    if let Some(target) = target {
                        if restore_owned(role,target) {return;}
                        let colour = read(entry, 0x41);
                        let same_body = target.fighter.kind() == kind && target.forms == forms;
                        if same_body && target.requested_costume(colour).is_none_or(|wanted| wanted == colour) {
                            WAITING_MEMORY.lock().commit(role as usize, target);
                            crate::runtime::roster::kirby_hats::fighter_committed(role as usize, kind);
                            let configured = requested_forms_at(&setting(&MENU), role, kind, target.cursor);
                            state_for(role).lock().commit_slot(target.cursor, partner_preference(configured, forms));
                            role.sync_selection(fighter, live_owner(role, kind));
                        } else {
                            queue_request(role, Selection::direct(target.fighter), true);
                        }
                    }
                }
            }
        }
        return;
    };
    if request.scope.owner != owner || request.entry != entry as usize || origin != Some(request.scope.session) {
        return;
    }
    let current_scope = scope(role);
    let mut state = state_for(role).lock();
    if state.pending != Some(request) || !scene::PRACTICE.owns(request.scope.session) { return; }
    let refresh = matches!(request.selection, Selection::RefreshPartners);
    let user_request = !request.restoring && request.requester.user_choice();
    if request.epoch != state.epoch || current_scope != Some(request.scope) || !admitted(role.enabled(), request.once, refresh) {
        state.pending = None;
        clip_dropped(role, request.selection, user_request);
        trace!("[CharacterRoster] dropped stale request at native boundary");
        return;
    }
    request.age += 1;
    // A committed menu change waits for the menu's normal input release grace.
    if menu::captures_input() && request.age < 180 {
        state.pending = Some(request);
        return;
    }
    state.pending = None;
    let current = ready_kind(entry, owner);
    if recording_blocks(request.requester) {
        drop(state);
        if !request.restoring { notify(role, RECORDING_BUSY.into()); }
        clip_dropped(role, request.selection, user_request);
        return;
    }
    if menu::captures_input()
        || lobby::native_ui_busy()
        || button_config::has_pending_request()
        || training::save_states::is_loading()
        || current.is_none()
    {
        drop(state);
        if !request.restoring {
            trace!(
                "[CharacterRoster] rejected at native boundary: fighter not idle or another action owns practice"
            );
            notify(role, "Character swap unavailable during this action".into());
        }
        clip_dropped(role, request.selection, user_request);
        return;
    }
    let current = current.unwrap();
    let m = setting(&MENU);
    let (target, slot) = match request.selection {
        Selection::Direct(look) => (look.fighter, None),
        Selection::RefreshPartners => (TrioFighter::from_kind(current).unwrap(), state.cursor),
        Selection::Cycle => {
            let Some((kind, slot)) = cycle_step(&m, role, current, state.cursor) else {
                drop(state);
                notify(role, "Select a character for this cycle".into());
                return;
            };
            let target = match slot {
                Some(_) => match role { Role::Player => m.player_roster, Role::Cpu => m.cpu_roster }.choice(kind),
                None => original_pick(role).map(|(fighter, _)| fighter),
            };
            let Some(target) = target else { return; };
            (target, slot)
        }
    };
    let remembered = if request.restoring {
        let Some(value) = WAITING_MEMORY.lock().restore_target(role as usize)
            .filter(|value| !value.owned && value.fighter == target) else { return; };
        Some(value)
    } else { None };
    let slot=remembered.map_or(slot,|v|v.cursor);
    let configured = requested_forms_at(&m, role, target.kind(), slot);
    let direct = !request.restoring && matches!(request.selection, Selection::Direct(look)
        if user_form_pick(request.requester, look));
    let live_forms = ready_forms(entry, owner);
    let saved_forms = live_forms.filter(|&(_, live)| request.requester == Requester::SavedCostume
        && live == 0x4b && live == target.kind() && state.partner_preference.is_some()).map(|(forms, _)| forms);
    let forms = picked_forms(configured, direct, original_kind(role), remembered.map(|v| v.forms).or(saved_forms));
    let partner_preference = partner_preference(configured, forms);
    let inherited: u8 = read(entry, 0x41);
    // As on the owned Mii routes, an ordinary replacement starts from this role's CSS palette.
    let original_slot = matches!(request.selection, Selection::Cycle) && slot.is_none();
    let ordinary_replacement = target.kind() != current && !TrioFighter::supports_form(target.kind());
    let costume = if let Some(value) = remembered.filter(|v| v.costume.is_some()) {
        value.costume
    } else if original_slot || ordinary_replacement {
        original_pick(role).map(|(_, colour)| colour).filter(|&colour| colour <= 7)
    } else if let Selection::Direct(look) = request.selection {
        resolve_form_palette(role, look, inherited)
    } else {
        resolve_form_palette(role, FighterLook::relative(target), inherited)
    };
    let saved_costume = request.requester == Requester::SavedCostume;
    let same_body = live_forms == Some((forms, target.kind()));
    if same_body && costume.is_none_or(|wanted| wanted == inherited) {
        if !clip_commits(role, request.selection, user_request) { return; }
        state.commit_slot(slot, partner_preference);
        if request.scope.waiting() {
            WAITING_MEMORY.lock().commit(role as usize, WaitingValue::ordinary(target, forms, slot)
                .with_costume(inherited));
        }
        drop(state);
        if request.scope.waiting() {
            crate::runtime::roster::kirby_hats::fighter_committed(role as usize, target.kind());
        }
        let requester = if request.requester.user_choice() { live_owner(role, target.kind()) } else { request.requester };
        role.sync_selection(target, requester);
        if persists_selection(requester) {
            notify_selection(role, target, slot);
        }
        trace!(
            "[CharacterRoster] already active owner={} kind=0x{:x} slot={:?}",
            owner,
            current,
            slot.map(|i| i + 1)
        );
        return;
    }
    let Some(pose) = capture_reload_pose(request.scope.session, entry, owner) else {
        drop(state);
        notify(role, "Character swap unavailable: current position not ready".into());
        clip_dropped(role, request.selection, user_request);
        return;
    };
    let outgoing = native_fighter_install::Descriptor::copy_from(entry);
    let mut descriptor = outgoing;
    if let Some(colour) = costume { descriptor.set_costume(colour); }
    descriptor.request_group(native_fighter_install::Group {
        count: forms.count, kinds: forms.kinds, actor_count: forms.actor_count,
    });
    // Leave the press visible and do not nest the roster lock with the release watch or either bank.
    state.pending = Some(request);
    drop(state);
    let mut wait = request.reload_wait;
    let room = body_bank::reload_room(owner, descriptor.bytes(), outgoing.bytes(), &mut wait);
    if !pose.owned.live() { return; }
    let mut state = state_for(role).lock();
    if state.pending != Some(request) || state.epoch != request.epoch || !scene::PRACTICE.owns(request.scope.session) { return; }
    request.reload_wait = wait;
    let costume_write = match room {
        Ok((ReloadRoom::Fits, write)) => { state.pending = None; write }
        Ok((ReloadRoom::Freeing, _)) => { state.pending = Some(request); return; }
        Ok((ReloadRoom::Short, _)) => {
            state.pending = None;
            if request.restoring { WAITING_MEMORY.lock().manual_request(role as usize); }
            drop(state);
            clip_dropped(role, request.selection, user_request);
            // restriction: reload-short-memory
            notify(role, "Not enough memory to load this fighter".into());
            return;
        }
        Err(reason) => {
            state.pending = None;
            if request.restoring { WAITING_MEMORY.lock().manual_request(role as usize); }
            drop(state);
            trace!("[CharacterRoster] reload admission owner={} reason={}", owner, reason);
            clip_dropped(role, request.selection, user_request);
            return;
        }
    };
    let Some(install_token) = INSTALL.try_begin(true) else {
        state.pending = Some(request);
        return;
    };
    if !clip_commits(role, request.selection, user_request) {
        drop(state);
        finish_install(install_token, "clip switch withdrawn before reload");
        return;
    }
    let active = Active {
        install: install_token,
        scope: request.scope,
        epoch: state.epoch,
        revision: state.revision,
        entry: entry as usize,
        target,
        forms,
        slot,
        partner_preference,
        costume,
        requester: request.requester,
        ticks: 0,
        phase: u32::MAX,
        departed: false,
    };
    state.loaded = None;
    state.presented.retire();
    REBUILT[role as usize].store(false, Ordering::Release);
    state.active = Some(active);
    drop(state);
    let owned = pose.owned;
    if owned.permits(install_token) {
        clear_roster_session(role == Role::Player, target.kind(), descriptor.costume(), saved_costume);
    }
    trace!("[CharacterRoster] install owner={} entry=0x{:x} from=0x{:x} to=0x{:x} slot={:?} epoch={} mode=0x{:x}",
        owner, entry as usize, current, target.kind(), slot.map(|i| i+1), active.epoch, active.scope.mode);
    if owner == 0 {
        mii_ordinary_player::begin_generic(owned, install_token, descriptor.bytes());
    }
    if role == Role::Cpu {
        mii_ordinary_cpu::begin_generic(owned, install_token, descriptor.bytes());
    }
    let base = BASE.load(Ordering::Acquire);
    if !reload_at_pose(base, &descriptor, pose, costume_write, install_token) {
        let mut state = state_for(role).lock();
        if state.active.is_some_and(|current| current.install == install_token) { state.active = None; }
        drop(state);
        mii_ordinary_player::cancel_generic(install_token);
        mii_ordinary_cpu::cancel_generic(install_token);
        if scene::PRACTICE.owns(owned.origin) { clip_dropped(role, request.selection, user_request); }
        finish_install(install_token, "visible roster retired before native reload");
    }
}

/// Called before native entry destruction, while that argument is still owned.
pub unsafe fn on_destroy(entry: *const u8) {
    if !aligned(entry) {
        return;
    }
    let owner = read::<u32>(entry, 0xe0);
    // The numeric role, entry lease and roster consumers below all belong to this destruction.
    // A P1 on-init during native handback is retained and admitted after the full tail returns.
    let _destructor = (owner == 0).then(|| crate::runtime::scene::PRACTICE.destructor_dispatch());
    if let Some(origin) = crate::runtime::scene::receipt() {
        crate::model::lra_reset::RESET_OWED.scope(&crate::runtime::scene::PRACTICE, origin).entry_destroyed(owner);
    }
    // R3-1: revoke both body registrations before body-bank/nested destruction.
    training::practice::entry_departed(entry as usize, owner);
    body_bank::on_destroy(entry);
    mii_saved_alpha::on_destroy(entry,owner);
    mii_ordinary_player::on_destroy(entry);
    mii_ordinary_cpu::on_destroy(entry);
    sources::on_destroy(entry, owner);
    mii_hud_portrait::on_destroy(entry, owner);
    if !matches!(owner, 0 | 1 | 4) {
        return;
    }
    let role = if owner == 0 { Role::Player } else { Role::Cpu };
    let mut state = state_for(role).lock();
    let practice_departure = role == Role::Player
        && (state
            .observed
            .is_some_and(|(identity, _)| identity == entry as usize)
            || state
                .active
                .is_some_and(|active| active.entry == entry as usize));
    if role == Role::Player
        && lobby::is_waiting_scene()
        && (state
            .observed
            .is_some_and(|(identity, _)| identity == entry as usize)
            || state.active.is_some_and(|a| {
                a.entry == entry as usize
                    && a.epoch == state.epoch
                    && !a.departed
                    && a.scope.waiting()
            }))
    {
        WAITING_MEMORY.lock().player_departed();
    }
    if state.pending.is_some_and(|r| r.entry == entry as usize)
        || state.observed.is_some_and(|(identity, _)| identity == entry as usize)
        || state.active.is_some_and(|a| a.entry == entry as usize)
    {
        // The role's entry goes, and any load of the role with it.
        super::roster_requests::note_drop(role == Role::Player, None);
    }
    if state.pending.is_some_and(|r| r.entry == entry as usize) {
        trace!(
            "[CharacterRoster] canceled queued request on entry destruction owner={} entry=0x{:x}",
            owner,
            entry as usize
        );
        state.pending = None;
    }
    if state
        .loaded
        .is_some_and(|(identity, _, _)| identity == entry as usize)
    {
        state.loaded = None;
        state.cursor = None;
    }
    state.presented.retire_entry(entry as usize);
    if state.observed.is_some_and(|(identity, _)| identity == entry as usize) {
        REBUILT[role as usize].store(false, Ordering::Release);
    }
    if state
        .observed
        .is_some_and(|(identity, _)| identity == entry as usize)
    {
        trace!(
            "[CharacterRoster] invalidated observed entry before destruction owner={} entry=0x{:x}",
            owner,
            entry as usize
        );
        state.observed = None;
        // Mii adapters publish a cursor without setting the ordinary loader's
        // `loaded` receipt. Retire it with the observed entry as well: Training
        // -> CSS -> Training can keep the same mode tuple, and a new CSS fighter
        // must start at slot 0. Lobby continuation lives in WAITING_MEMORY.
        state.commit_slot(None, None);
        ORIGINAL_KINDS[role as usize].store(u32::MAX, Ordering::Release);
        SOLO_ACTIVE[role as usize].store(false, Ordering::Release);
    }
    if state.active.is_some_and(|a| a.entry == entry as usize) {
        trace!("[CharacterRoster] entry_destroy owner={} active={:?}; references invalidated before native destruction", owner, state.active);
        let active = state.active.take().unwrap();
        state.cursor = None;
        finish_install(active.install, "roster destroyed");
    }
    drop(state);
    if practice_departure {
        // Native Training -> CSS -> Training retains the same mode tuple. The
        // actual P1 entry destructor is also a scene boundary for plugin intent.
        crate::model::lra_reset::lifecycle_exit();
        crate::runtime::diag_log::retire_evidence();
        sources::scene_changed();
        mii_hud_portrait::scene_changed();
        crate::runtime::roster::kirby_hats::practice_departed(lobby::is_waiting_scene());
        crate::runtime::roster::character_items::scene_changed();
        trace!("[CharacterRoster] practice consumers invalidated on P1 entry destruction");
    }
}

/// Exact Miis keep their single-body proof. An ordinary bank is admitted only
/// through its owned descriptor and all current body receipts; flags4 alone is
/// never enough. Presentation names the active logical member, not kind word0.
unsafe fn presentation_ready(entry: *const u8, owner: u32, kind: u32) -> bool {
    if !active_body(entry, owner, kind) { return false; }
    if body_bank::ready_kind(entry, owner) == Some(kind) { return true; }
    read::<u32>(entry, 0x18) == kind && read::<u8>(entry, 0x5918) == 0
}

/// Called only after a Mii adapter accepts its exact completion, while its
/// current callback and INSTALL token are still owned. Publish presentation only;
/// original CSS identity and saved configuration/preferences remain untouched.
unsafe fn publish_mii_presentation(
    entry: *const u8,
    owner: u32,
    generation: u64,
    kind: u32,
    portrait: PortraitIntent,
    requester: Requester,
) {
    let Some(logical)=mii_backend::current().and_then(|l|l.logical(owner)) else{return;};
    let role = if owner == 0 { Role::Player } else { Role::Cpu };
    let Some(fighter) = TrioFighter::at_costume(kind, read(entry, 0x41)) else { return; };
    if scope(role).is_none_or(|s|s.owner!=owner)
        || mii_saved_alpha::current_generation(logical as u32) != generation
        || !presentation_ready(entry, owner, kind)
    {
        return;
    }
    let mut state = state_for(role).lock();
    if mii_saved_alpha::current_generation(logical as u32) != generation
        || state.active.is_some()
        || state.pending.is_some()
        || state.observed.is_some_and(|(identity, _)| identity != entry as usize)
        || state.loaded.is_some_and(|(identity, loaded_owner, _)| {
            identity != entry as usize || loaded_owner != owner
        })
    {
        return;
    }
    state.observed = Some((entry as usize, kind));
    // Never `loaded`: that receipt gates saved-CPU idleness. Native reset admits
    // this publication through the presentation-only receipt instead.
    state.presented.publish(entry as usize, owner, kind);
    // This publication supersedes a reset deferred during its INSTALL.
    REBUILT[role as usize].store(false, Ordering::Release);
    drop(state);
    role.sync_selection(fighter, requester);
    if mii_hud_portrait::should_defer_hud(owner, kind, portrait) {
        // The exact texture does not exist yet. Keep the previous portrait and let the
        // service callback refresh and bind after the render proof. A rejected hold
        // still paints the new kind, so the old portrait cannot stick.
        let accepted = mii_hud_portrait::request(entry, owner, generation, kind, portrait, true);
        if policy_rejected_hud(accepted) {
            mii_hud_portrait::before_refresh(entry, owner, kind);
            refresh_hud(entry, owner, kind);
        }
    } else {
        mii_hud_portrait::before_refresh(entry, owner, kind);
        refresh_hud(entry, owner, kind);
        mii_hud_portrait::request(entry, owner, generation, kind, portrait, false);
    }
    // WP-P shadow readback (rule 5): the card after this publication, value-only. A deferred
    // exact bust is still pending here; the exact job's own bind is read back by the reset
    // and state-load hooks, so only a non-exact publication is judged against "no bust".
    if !matches!(portrait, PortraitIntent::Exact(_)) {
        crate::runtime::roster::presentation::shadow_readback(BASE.load(Ordering::Acquire), owner, kind, false, "publish");
    }
}

/// The publish site is the engine entry-service callback, after
/// `mii_hud_portrait::service` has returned, so this call does not hold that
/// function's `ServiceCallback`. Rejection still falls back here.
fn policy_rejected_hud(accepted: bool) -> bool {
    mii_hud_portrait_policy::rejected_deferral(true, accepted, true, true)
        == mii_hud_portrait_policy::HudStep::RefreshFallback
}

/// Native reset owns the HUD pane. Admit eligible ordinary publications into its
/// lookup and defer costume-group or Mii refresh to the entry service.
/// Both native reset hooks arrive here: one short roster lock, no native calls.
pub unsafe fn allow_portrait(ctx: &mut InlineCtx, entry_id: u64, entry: *const u8) {
    if entry_id > 1 {
        return;
    }
    let role = if entry_id == 0 {
        Role::Player
    } else {
        Role::Cpu
    };
    if busy() {
        // The caller already qualified native Training. INSTALL may be inside a
        // native call made with the roster lock held: record no pointers and take
        // no lock here. The service callback evaluates the current receipt later.
        REBUILT[role as usize].store(true, Ordering::Release);
        return;
    }
    let owner = entry_id as u32;
    if scope(role).is_none_or(|s| s.owner != owner || s.mode != 0x04040000) {
        return;
    }
    let rebuild = {
        let state = state_for(role).lock();
        state.presented.rebuild(state.loaded, entry as usize, owner, ctx.registers[0].x() as u32)
    };
    match rebuild {
        Rebuild::Admit((_, owner, kind)) => {
            if active_body(entry, owner, kind) {
                ctx.registers[8].set_x(0);
            }
        }
        Rebuild::Republish(_) => REBUILT[role as usize].store(true, Ordering::Release),
        Rebuild::Native => {}
    }
}

/// Native reset uses the cached CSS palette. After the reset, revalidate the
/// publication on the live Training owner and refresh it once. Wait while any
/// INSTALL is active so another operation cannot consume this notification.
unsafe fn republish_after_rebuild(entry: *mut u8, owner: u32) {
    let role = match owner {
        0 => Role::Player,
        1 => Role::Cpu,
        _ => return,
    };
    if !REBUILT[role as usize].load(Ordering::Acquire) || busy() {
        return;
    }
    if scope(role).is_none_or(|s| s.owner != owner || s.mode != 0x04040000) {
        REBUILT[role as usize].store(false, Ordering::Release);
        return;
    }
    let Some(live) = ready_kind(entry, owner) else { return; };
    let rebuild = {
        let state = state_for(role).lock();
        // Temporary loading and a coexisting preview entry must not consume the
        // visible owner's notification. Its publication or destruction retires it.
        if state.active.is_some() || state.pending.is_some()
            || state.observed.is_some_and(|(identity, _)| identity != entry as usize)
        {
            return;
        }
        state.presented.rebuild(state.loaded, entry as usize, owner, live)
    };
    REBUILT[role as usize].store(false, Ordering::Release);
    let Rebuild::Republish((_, _, kind)) = rebuild else { return; };
    if TrioFighter::supports_form(kind) {
        // The native listener reads the live owner's E+0x19 for this slot.
        refresh_hud(entry, owner, kind);
    } else {
        mii_hud_portrait::represent(entry, owner, kind);
    }
    // WP-P shadow readback after the native reset republish (the L+R+A class).
    crate::runtime::roster::presentation::shadow_readback(BASE.load(Ordering::Acquire), owner, kind, false, "native reset");
}

#[repr(C)]
struct PortraitEvent {
    vtable: usize,
    event_type: u32,
    entry: u32,
    active_index: u32,
    kind: u32,
}

/// Full reload emits body-ID event1e but not the portrait event1d. Find only
/// the registered HUD listener now and invoke its native functor. The native
/// dispatch depth/deferred-removal protocol protects iterator lifetime: removal
/// is postponed while depth != 0, and the flush runs when this call returns the
/// depth to zero. The functor itself runs on this caller. Publication and the
/// later portrait service are both the 650010 entry callback, so a deferred
/// refresh uses that same callback and does not hop threads.
unsafe fn refresh_hud(entry: *const u8, owner: u32, kind: u32) {
    let Some(origin) = crate::runtime::scene::receipt() else { return; };
    refresh_hud_in(origin, entry, owner, kind);
}

/// Resolve the dispatch table from the live singleton rather than reusing the saved dispatcher pointer.
unsafe fn hud_dispatcher(symbol: usize) -> Option<*mut u8> {
    let fighter_manager = std::ptr::read_volatile(symbol as *const *mut u8);
    if !aligned(fighter_manager) { return None; }
    let manager = read::<*mut u8>(fighter_manager, 0);
    aligned(manager).then_some(manager)
}

unsafe fn return_hud_dispatch_depth(
    origin: crate::runtime::scene::Session, symbol: usize, manager: *mut u8, depth: u32,
) -> bool {
    if !crate::runtime::scene::can_return_in_mode(origin) || hud_dispatcher(symbol) != Some(manager)
        || read::<u32>(manager, 0x18) != depth + 1
    {
        return false;
    }
    crate::engine::seams::native_fields::write_unchecked(manager as usize, 0x18, depth);
    true
}

unsafe fn refresh_hud_in(origin: crate::runtime::scene::Session, entry: *const u8, owner: u32, kind: u32) {
    let role = if owner == 0 { Role::Player } else { Role::Cpu };
    let current_scope = scope(role).filter(|s| s.session == origin);
    let waiting_cpu = owner == 4 && current_scope.is_some_and(|s| s.owner == owner);
    let ordinary = owner <= 3 && current_scope.is_some_and(|s| s.mode == 0x04040000);
    if !ordinary && !waiting_cpu {
        trace!(
            "[CharacterRoster] HUD skipped: owner={} scope={:?} game={:?}",
            owner,
            scope(role),
            game_mode::current()
        );
        return;
    }
    let base = BASE.load(Ordering::Acquire);
    let symbol = setting(&crate::runtime::compat::common::FIGHTER_MANAGER_ADDR);
    let hud_singleton = read::<usize>(base as *const u8, 0x52c3420);
    if symbol == 0 || hud_singleton == 0 {
        trace!(
            "[CharacterRoster] HUD skipped: manager_symbol=0x{:x} hud_singleton=0x{:x}",
            symbol,
            hud_singleton
        );
        return;
    }
    // Native65617c/656194 resolve the dispatcher through the FighterManager.
    let Some(manager) = hud_dispatcher(symbol) else { return };
    let live = || crate::runtime::scene::receipt() == Some(origin) && hud_dispatcher(symbol) == Some(manager);
    let list_count = read::<u32>(manager, 0);
    if list_count <= 0x1d {
        trace!(
            "[CharacterRoster] HUD skipped: manager=0x{:x} list_count={}",
            manager as usize,
            list_count
        );
        return;
    }
    let lists = read::<*mut u8>(manager, 8);
    if !aligned(lists) {
        trace!(
            "[CharacterRoster] HUD skipped: lists=0x{:x} list_count={}",
            lists as usize,
            list_count
        );
        return;
    }
    let sentinel = lists.add(0x2c0);
    let event = PortraitEvent {
        vtable: base + 0x4f82ef8,
        event_type: 0x1d,
        entry: read(entry, 0x41e4),
        active_index: {
            { if body_bank::ready_kind(entry, owner) == Some(kind) {
                u32::from(read::<u8>(entry, 0x5918))
            } else { 0 } }
        },
        kind,
    };
    if event.entry != owner {
        trace!(
            "[CharacterRoster] HUD skipped: event_entry={} owner={}",
            event.entry,
            owner
        );
        return;
    }
    let depth = read::<u32>(manager, 0x18);
    if depth == u32::MAX {
        trace!("[CharacterRoster] HUD skipped: invalid dispatch depth");
        return;
    }
    if !live() { return; }
    crate::engine::seams::native_fields::write_unchecked(manager as usize, 0x18, depth + 1);
    let mut node = read::<*const u8>(sentinel, 0);
    let mut delivered = 0;
    let mut visited = 0;
    while node != sentinel && aligned(node) && visited < 64 && live() {
        visited += 1;
        let listener = read::<*mut u8>(node, 0x10);
        if aligned(listener) {
            trace!(
                "[CharacterRoster] HUD listener owner={} vtable=0x{:x} member=0x{:x}",
                owner,
                read::<usize>(listener, 0).wrapping_sub(base),
                read::<usize>(listener, 0x18).wrapping_sub(base)
            );
        }
        if aligned(listener)
            && read::<usize>(listener, 0) == base + 0x5063320
            && read::<usize>(listener, 0x18) == base + 0x1377b40
            && read::<usize>(listener, 0x20) == 0
            && aligned(read::<*const u8>(listener, 0x10))
            && read::<usize>((base + 0x5063320) as *const u8, 0x18) == base + 0x1378ad0
        {
            if waiting_cpu {
                refresh_waiting_icon(origin, listener, owner, kind, base);
            } else {
                let invoke: unsafe extern "C" fn(*mut u8, *const PortraitEvent) =
                    std::mem::transmute(base + 0x1378ad0);
                let hud = pointer_chain(base as *const u8, &[0x52c3420, 8, 0])
                    .map_or(0, |root| root as usize);
                native_hud_refresh::without_roster_animation(hud, owner, || {
                    if live() { invoke(listener, &event); }
                });
            }
            delivered += 1;
        }
        if !live() { break; }
        node = read::<*const u8>(node, 0);
    }
    if return_hud_dispatch_depth(origin, symbol, manager, depth)
        && depth == 0 && live() && read::<u32>(manager, 0x1c) != 0
    {
        let flush: unsafe extern "C" fn(*mut u8) = std::mem::transmute(base + 0x37ae770);
        flush(manager);
    }
    trace!(
        "[CharacterRoster] HUD refresh owner={} kind=0x{:x} delivered={} listeners={}",
        owner,
        kind,
        delivered,
        visited
    );
}

/// Diagnostic: how many listeners the FighterManager's dispatcher holds for `event_type`, with
/// their vtable offsets (a read-only walk of the same list `refresh_hud` dispatches on; nothing is
/// invoked). Body event `0x1e` is what `0x655f60` case 7 posts after a group exchange with the ids
/// of `cell[+0x5910]` and `cell[+0x5918]`; whether anything listens in Training bounds how much the
/// stand-in "previous body" id matters (C116.2 `previous_cell_index`).
#[cfg(feature = "diag")]
pub(crate) unsafe fn trace_event_listeners(label: &str, event_type: u32) {
    let base = BASE.load(Ordering::Acquire);
    let symbol = setting(&crate::runtime::compat::common::FIGHTER_MANAGER_ADDR);
    if symbol == 0 {
        return;
    }
    let fighter_manager = std::ptr::read_volatile(symbol as *const *mut u8);
    if !aligned(fighter_manager) {
        return;
    }
    let manager = read::<*mut u8>(fighter_manager, 0);
    if !aligned(manager) || read::<u32>(manager, 0) <= event_type {
        return;
    }
    let lists = read::<*mut u8>(manager, 8);
    if !aligned(lists) {
        return;
    }
    // List heads are 0x18 bytes apart behind an 8-byte header: `0x2c0` for `0x1d`, `0x2d8` for `0x1e`.
    let sentinel = lists.add(8 + 0x18 * event_type as usize);
    let mut node = read::<*const u8>(sentinel, 0);
    let mut vtables = Vec::new();
    while node != sentinel && aligned(node) && vtables.len() < 64 {
        let listener = read::<*mut u8>(node, 0x10);
        vtables.push(if aligned(listener) { read::<usize>(listener, 0).wrapping_sub(base) } else { 0 });
        node = read::<*const u8>(node, 0);
    }
    trace!("{} event=0x{:x} listeners={} vtables={:x?}", label, event_type, vtables.len(), vtables);
}

/// Waiting HUD construction at 14ede24 uses the same eight-record presentation
/// table as ordinary Training, with a distinct inner vtable. Check that fresh
/// registry-owned object before admitting CPU4; never cache a pane or HUD pointer.
unsafe fn refresh_waiting_icon(origin: crate::runtime::scene::Session, listener: *const u8, owner: u32, kind: u32, base: usize) {
    match waiting_icon_in(listener, owner, kind, base, || crate::runtime::scene::receipt() == Some(origin)) {
        Ok(costume) => trace!(
            "[CharacterRoster] waiting icon owner={} kind=0x{:x} refreshed=true costume={}",
            owner,
            kind,
            costume
        ),
        Err(reason) => trace!(
            "[CharacterRoster] waiting icon owner={} kind=0x{:x} refreshed=false reason=\"{}\"",
            owner,
            kind,
            reason
        ),
    }
}

/// CPU4's waiting-card icon pane, read fresh through the generation-checked waiting UI
/// handle for both the local and the online waiting controller. No texture assignment
/// and no heap use.
pub(super) unsafe fn waiting_icon_pane(base: usize, owner: u32) -> Option<*const u8> {
    if owner != 4 {
        return None;
    }
    waiting_icon_source(base).map(|(_, pane)| pane)
}

/// Hide CPU in a waiting room: CPU4's partner card in `info_waiting` (`tp_0N`: window, damage, portrait), the parent of
/// the partner portrait `waiting_partner_icon` resolves as the game's damage setters do. Read fresh each time, only a
/// pane named like a partner card is returned (`hide::room_card`), nothing is cached and nothing is allocated. `None` until
/// the roster's own seam gate passed (`BASE`), so the waiting-UI natives are only called on a checked game.
pub(crate) unsafe fn waiting_cpu_card() -> Option<*mut skyline::nn::ui2d::Pane> {
    use skyline::nn::ui2d::Pane;
    let base = BASE.load(Ordering::Acquire);
    if base == 0 {
        return None;
    }
    let picture = pointer_chain(waiting_icon_pane(base, 4)?, &[8])?;
    let card = pointer_chain(picture, &[core::mem::offset_of!(Pane, parent)])?;
    let name = read::<[u8; 25]>(card, core::mem::offset_of!(Pane, name));
    crate::model::cpu::hide::room_card(&name).then_some(card as *mut Pane)
}

/// Undo a custom waiting portrait with the same native kind assignment used by
/// ordinary swaps. Resolve the registered listener and generation-checked pane
/// now; never use a saved UI address during departure. Success retires its native
/// texture override, allowing the portrait batch to be destroyed afterward.
pub(super) unsafe fn restore_waiting_kind_icon(origin: crate::runtime::scene::Session, base: usize, kind: u32) -> bool {
    waiting_icon_source(base).is_some_and(|(listener, _)| waiting_icon_in(listener, 4, kind, base, || crate::runtime::scene::can_return_to(origin)).is_ok())
}

/// F-HUD-c readback for `[Hud] readback … icon=` (diag): CPU4's bound waiting icon against the icon its body's own
/// costume names (`R+0x64` of the CPU entry, the word the body's files are keyed on), plus the row colour the publisher
/// reads. Value only; the cache lookup is the one `waiting_icon` makes. Err when the card or `R` is not present.
pub(crate) unsafe fn waiting_icon_observation(
    base: usize, kind: u32,
) -> Result<crate::engine::swap::swap_model::presentation::WaitingIconObservation, &'static str> {
    use crate::engine::swap::swap_model::presentation as model;
    let (listener, _) = waiting_icon_source(base).ok_or("waiting card unavailable")?;
    let (icon, ui) = waiting_partner_icon(listener, model::WAITING_CPU_OWNER, base, false)
        .ok_or("waiting card unavailable")?;
    let r = native_source::resource_owner(model::WAITING_CPU_OWNER).ok_or("CPU resource owner unavailable")?;
    let body_costume = read::<u32>(r, 0x64);
    let expected = waiting_icon_texture(ui, base, kind, model::waiting_icon_costume(kind, body_costume))
        .map_or(0, |(_, word)| word);
    let picture = pointer_chain(icon, &[8]).ok_or("partner picture absent")?;
    Ok(model::WaitingIconObservation {
        body_costume,
        row_costume: row_colour(base, model::WAITING_CPU_OWNER),
        bound: crate::engine::seams::native_fields::read::<usize>(picture as usize, 0x130).ok_or("partner picture unreadable")?,
        expected,
    })
}

unsafe fn waiting_icon_source(base: usize) -> Option<(*const u8, *const u8)> {
    let symbol = setting(&crate::runtime::compat::common::FIGHTER_MANAGER_ADDR);
    if symbol == 0 || read::<usize>(base as *const u8, 0x52c3420) == 0 {
        return None;
    }
    let fighter_manager = read::<*mut u8>(symbol as *const u8, 0);
    if !aligned(fighter_manager) {
        return None;
    }
    let manager = read::<*mut u8>(fighter_manager, 0);
    if !aligned(manager) || read::<u32>(manager, 0) <= 0x1d {
        return None;
    }
    let lists = read::<*mut u8>(manager, 8);
    if !aligned(lists) {
        return None;
    }
    let sentinel = lists.add(0x2c0);
    let mut node = read::<*const u8>(sentinel, 0);
    let mut visited = 0;
    while node != sentinel && aligned(node) && visited < 64 {
        visited += 1;
        let listener = read::<*mut u8>(node, 0x10);
        if aligned(listener)
            && read::<usize>(listener, 0) == base + 0x5063320
            && read::<usize>(listener, 0x18) == base + 0x1377b40
            && read::<usize>(listener, 0x20) == 0
            && aligned(read::<*const u8>(listener, 0x10))
            && read::<usize>((base + 0x5063320) as *const u8, 0x18) == base + 0x1378ad0
        {
            if let Some(pane) = waiting_card_pane(listener, base) {
                return Some((listener, pane));
            }
        }
        node = read::<*const u8>(node, 0);
    }
    None
}

unsafe fn waiting_card_pane(listener: *const u8, base: usize) -> Option<*const u8> {
    waiting_partner_icon(listener, 4, base, false).map(|(icon, _)| icon)
}

/// Resolve CPU `owner`'s partner icon pane and the waiting UI root that owns its
/// texture cache, through the game's generation-checked waiting UI handle (136aef8).
/// The local (`view+0xd3a == 0`) and online waiting controllers differ only in their
/// offsets; presentation ID -> visible partner index is resolved exactly as the native
/// damage setters do (13cecb0 / 13d0f50), never assuming CPU4 is pane zero. `log`
/// traces rejections for the swap path; the per-tick portrait path stays silent.
/// Reads only; no heap use; no address survives this call.
unsafe fn waiting_partner_icon(
    listener: *const u8, owner: u32, base: usize, log: bool,
) -> Option<(*const u8, *const u8)> {
    if owner != 4 {
        return None;
    }
    let hud = read::<*const u8>(listener, 0x10);
    let inner = read::<*const u8>(hud, 0x20);
    if !aligned(inner) || read::<usize>(inner, 0) != base + 0x5062f60 {
        if log {
            trace!("[CharacterRoster] waiting HUD rejected: inner=0x{:x}", inner as usize);
        }
        return None;
    }
    let records = read::<*const u8>(inner, 0x18);
    if records as usize != base + 0x52c5730 {
        if log {
            trace!("[CharacterRoster] waiting HUD rejected: records=0x{:x}", records as usize);
        }
        return None;
    }
    let slot = read::<i32>(records, owner as usize * 0x260 + 0xc);
    if log {
        trace!("[CharacterRoster] waiting HUD owner={} presentation_slot={}", owner, slot);
    }
    if !(0..8).contains(&slot) {
        return None;
    }
    let root = pointer_chain(base as *const u8, &[0x52c3420, 8, 0])?;
    let context = read::<*const u8>(root, 0xb98);
    if !aligned(context) {
        return None;
    }
    let handle = [base + 0x5063bc0, context as usize, read::<u32>(root, 0xba0) as usize];
    let valid: unsafe extern "C" fn(*const usize) -> bool = std::mem::transmute(base + 0x138b6c0);
    if !valid(handle.as_ptr())
        || pointer_chain(base as *const u8, &[0x52c3420, 8, 0]) != Some(root)
        || read::<*const u8>(root, 0xb98) != context
        || read::<u32>(root, 0xba0) as usize != handle[2]
    {
        return None;
    }
    let view = pointer_chain(context, &[0])?;
    let online = read::<u8>(view, 0xd3a) != 0;
    let controller = pointer_chain(view, &[if online { 0xa50 } else { 0x420 }])?;
    let control_state = pointer_chain(controller, &[0])?;
    if read::<u8>(control_state, 0x14) == 0 {
        return None;
    }
    let mut indices = [i32::MIN; 3];
    let entries = if online {
        let collection = pointer_chain(controller, &[0x2f0])?;
        if read::<u8>(collection, 0) == 0 {
            return None;
        }
        let begin = read::<*const u8>(collection, 0x18);
        let end = read::<usize>(collection, 0x20);
        let length = end.wrapping_sub(begin as usize);
        if !aligned(begin) || length > 12 || !length.is_multiple_of(4) {
            return None;
        }
        for (i, value) in indices.iter_mut().enumerate().take(length / 4) {
            *value = read::<i32>(begin, i * 4);
        }
        read::<*const u8>(collection, 8)
    } else {
        for (i, value) in indices.iter_mut().enumerate() {
            *value = read::<i32>(controller, 0x150 + i * 4);
        }
        read::<*const u8>(controller, 0x148)
    };
    if !aligned(entries) {
        return None;
    }
    let index = indices.iter().position(|&i| {
        (0..8).contains(&i) && read::<i32>(entries, i as usize * 0x1d8 + 0x50) == slot
    })?;
    let ui = pointer_chain(controller, &[if online { 8 } else { 0x130 }, 0x80])?;
    let partners = pointer_chain(ui, &[if online { 0x20 } else { 0x220 }])?;
    let icon = pointer_chain(partners, &[0x98 + index * 0x58])?;
    Some((icon, ui))
}

/// Repaint CPU4's waiting-card icon as native builds it (`0x13ce298–0x13ce2b4`: `0x323f330(cache, ui_chara, costume, 0)`
/// then `0x3778b80`), at the costume the entry's bodies wear (F-HUD-c): the CPU row's colour `E[4]+0x19`, the byte the
/// entry allocation hands the descriptor (`0x14ec1f8–0x14ec204` → `R+0x64`) and Training's portrait setter `0x13639d0`
/// reads (`crate::engine::swap::swap_model::presentation`). Returns the costume bound.
unsafe fn waiting_icon_in(listener: *const u8, owner: u32, kind: u32, base: usize, permitted: impl Fn() -> bool) -> Result<u32, &'static str> {
    use crate::engine::swap::swap_model::presentation as model;
    let (icon, ui) = waiting_partner_icon(listener, owner, base, true).ok_or("waiting card unavailable")?;
    let costume = model::waiting_icon_costume(kind, row_colour(base, owner));
    let (image, _) = waiting_icon_texture(ui, base, kind, costume).inspect_err(|reason| {
        trace!(
            "[CharacterRoster] waiting icon texture missing kind=0x{:x} costume={} reason=\"{}\"",
            kind,
            costume,
            reason
        );
    })?;
    let assign: unsafe extern "C" fn(*const u8, *const u8) = std::mem::transmute(base + 0x3778b80);
    // Only the texture binding changes; partner descriptor, damage and CSS
    // stay native. Native setter retains/releases the texture reference.
    // restriction: native-request-owner
    if !permitted() { return Err("waiting card unavailable"); }
    assign(icon, image);
    Ok(costume)
}

/// The waiting UI's cached small stock icon for `kind` at `costume` (`0x323f330`, a lookup that never loads) and its
/// texture word `**(image + 8)`, the value `0x3778b80` binds on the partner picture. Err when the cache holds none.
unsafe fn waiting_icon_texture(
    ui: *const u8, base: usize, kind: u32, costume: u32,
) -> Result<(*const u8, usize), &'static str> {
    let cache = pointer_chain(ui, &[0, 0x78]).ok_or("waiting UI cache unavailable")?;
    let texture: unsafe extern "C" fn(*const u8, u64, u32, u32) -> *const u8 =
        std::mem::transmute(base + 0x323f330);
    let image = texture(cache, fighter_kind_hash(base, kind), costume, 0);
    let image_data = pointer_chain(image, &[8]).ok_or("icon image unreadable")?;
    match read::<usize>(image_data, 0) {
        0 => Err("icon texture not cached"),
        word => Ok((image, word)),
    }
}

/// The entry colour of presentation row `E[owner]` (`main+0x52c5730 + 0x260*owner + 0x19`): static main-image rows,
/// read by value. Callers pass the waiting CPU (owner 4).
#[inline]
unsafe fn row_colour(base: usize, owner: u32) -> u32 {
    use crate::engine::swap::swap_model::presentation as model;
    u32::from(read::<u8>(
        (base + model::PRESENTATION_ROWS_OFFSET) as *const u8,
        owner as usize * model::PRESENTATION_ROW_STRIDE + model::PRESENTATION_ROW_COLOUR,
    ))
}

// These are the local/online waiting HUD's resource-registration callbacks,
// before its native load barrier and pane construction. Append small stock icons
// to that same owned loader so swaps need no asynchronous UI work or saved panes.
static WAITING_ICON_CONSTRUCTOR: AtomicU64 = AtomicU64::new(0);

struct WaitingIconLoader {
    constructor: u64,
    generation: u64,
    mode: crate::runtime::lobby::game_mode::Mode,
    context: *const u8,
    loader: *const u8,
}

impl WaitingIconLoader {
    unsafe fn capture(context: *const u8) -> Option<Self> {
        use crate::runtime::lobby::game_mode;
        // Either verified constructor supersedes an interrupted registration, even
        // before P1 or when the next constructor reuses the same two addresses.
        let constructor = WAITING_ICON_CONSTRUCTOR.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
        let generation = scene::PRACTICE.observe().generation();
        let mode = game_mode::current()?;
        let loader = waiting_icon_loader(context)?;
        Some(Self { constructor, generation, mode, context, loader })
    }

    unsafe fn live(&self) -> bool {
        use crate::runtime::lobby::game_mode;
        WAITING_ICON_CONSTRUCTOR.load(Ordering::Acquire) == self.constructor
            && scene::PRACTICE.observe().generation() == self.generation
            && game_mode::current() == Some(self.mode)
            && waiting_icon_loader(self.context) == Some(self.loader)
    }
}

unsafe fn waiting_icon_loader(context: *const u8) -> Option<*const u8> {
    pointer_chain(context, &[0x50, 0, 8, 0, 0xcd0, 0x28])
}

#[skyline::hook(offset = 0x13cdc00)]
unsafe fn load_local_waiting_icons(context: *const u8) {
    let owner = WaitingIconLoader::capture(context);
    original!()(context);
    if let Some(owner) = owner { preload_waiting_icons(owner); }
}

#[skyline::hook(offset = 0x13d0360)]
unsafe fn load_online_waiting_icons(context: *const u8) {
    let owner = WaitingIconLoader::capture(context);
    original!()(context);
    if let Some(owner) = owner { preload_waiting_icons(owner); }
}

unsafe fn preload_waiting_icons(owner: WaitingIconLoader) {
    // Settings are loaded before waiting entry. The practice menu cannot open
    // while Lobby Practice is off; enabling it takes effect on the next entry.
    // The persisted setting is available before P1, the waiting HUD's native
    // load barrier and pane creation.
    if setting(&MENU).lobby_practice != OnOff::ON {
        trace!("[CharacterRoster] waiting icon preload skipped: Lobby Practice off");
        return;
    }
    if !owner.live() { return; }
    let loader = owner.loader;
    let base = BASE.load(Ordering::Acquire);
    let request: unsafe extern "C" fn(*const u8, *const u64, i64, u32) =
        std::mem::transmute(base + 0x323c4e0);
    // Saved forms can restore any stock palette on the two paired tiles.
    use crate::engine::swap::swap_model::presentation as model;
    let cpu_costume = row_colour(base, model::WAITING_CPU_OWNER);
    let mut count = 0;
    for fighter in TrioFighter::available() {
        let costume = model::waiting_icon_costume(fighter.kind(), cpu_costume);
        let colours = if TrioFighter::supports_form(fighter.kind()) { 0..=7 } else { costume..=costume };
        for colour in colours {
            if !owner.live() { return; }
            let hash = fighter_picture_hash(base, fighter.kind(), colour, 0);
            if hash & 0xffffffffff != 0 {
                if !owner.live() { return; }
                request(loader, &hash, i64::from(read::<i32>(loader, 0x70)), read(loader, 0x68));
                count += 1;
            }
        }
    }
    trace!("[CharacterRoster] waiting icon preload requested={} costume={} loader=0x{:x}; native load barrier retained", count, cpu_costume, loader as usize);
}

/// Native UI key builder shared by waiting-icon preloads and menu portraits.
unsafe fn fighter_picture_hash(base: usize, kind: u32, costume: u32, picture: u32) -> u64 {
    let key: unsafe extern "C" fn(u64, u32, u32) -> u64 = std::mem::transmute(base + 0x3238a70);
    key(fighter_kind_hash(base, kind), costume, picture)
}

/// The roster-grid stock icon, queried on the UI job thread. The native builder supplies patch
/// paths, names and regional costume remapping. `picture=2` is the game's stock-icon set
/// (`chara_2`, the 64×64 flat head icon — the art the fork's menu showed, its SmashWiki
/// stock-icon PNGs, which the operator asked the character grids to use; 2026-11-03 decision
/// amended 2026-11-04, SPEC-core-07 Q16), loaded at run time through the game's mod-aware
/// file-resource service instead of baked into the layout. `picture=0` is the game's 128×128
/// `chara_0` portrait crop, not the stock icon.
///
/// Each tile supplies its preview costume (0 for ordinary tiles), independently of the presentation row: the grid lists every
/// fighter, and the costume a live entry wears is not a property of the list. The first cut read
/// the role's presentation row (`E[0]`/`E[1]`) here; that byte belongs to the match entries, so a
/// grid followed whatever the entries wore (Eden glm-icons-03: the CPU list drew every fighter at
/// costume 7, wedding Mario and pink DK) or named files that do not exist (glm-gifs-04 and
/// glm-mods-10: blank text tiles; the byte then held a value without a `chara_2_*` file). The
/// tracepoints on the key builder `main+0x3238a70` (glm-icons-03 out/04-trace-grid) captured
/// costume 0 for the Player page and costume 7 for the CPU page of the same grid.
pub(crate) unsafe fn menu_stock_icon_hash(kind: u32, costume: u32) -> Option<u64> {
    let base = BASE.load(Ordering::Acquire);
    // init publishes BASE only after the enforcing character_roster seam gate
    // accepts roster.kind_hash and roster.icon_hash (both 64-byte guards).
    // These carried seams are not members of game::Granted's core Site tables.
    if base == 0 { return None; }
    let hash = fighter_picture_hash(base, kind, costume, 2);
    (hash & 0xffffffffff != 0).then_some(hash)
}

/// # Safety
/// The guarded roster seam must be called from the game thread.
pub(crate) unsafe fn ui_chara_hash(kind: u32) -> Option<u64> {
    let base = BASE.load(Ordering::Acquire);
    if base == 0 { return None; }
    // SAFETY: `BASE` is published only after the roster seam passes its guard.
    let hash = unsafe { fighter_kind_hash(base, kind) };
    let chara = hash & 0xff_ffff_ffff;
    (hash >> 56 == 0xc1 && chara != 0).then_some(chara)
}

// Both icon paths use this roster module's published, verified text base.
// The conversion borrows no native object and retains no address.
#[inline]
unsafe fn fighter_kind_hash(base: usize, kind: u32) -> u64 {
    let convert: unsafe extern "C" fn(u32) -> u64 = std::mem::transmute(base + 0x138c9b0);
    convert(kind)
}

#[inline]
unsafe fn pointer_chain(object: *const u8, offsets: &[usize]) -> Option<*const u8> {
    crate::engine::seams::native_fields::chain(object as usize, offsets).map(|address| address as *const u8)
}

/// Seam-table rows (`native_seams::rows_a1`) the roster subtree needs: the native service entry, the two
/// lifecycle sites, every function it calls or compares, the waiting-icon hooks and the spawn-pose loads.
/// WP-A1 shadow: the word checks below still decide until `character_roster` is flipped to authoritative.
const ROSTER_SEAMS: &[&str] = &["roster.native_service", "lifecycle.reload_entry", "lifecycle.destruction_entry",
    "roster.listener_identity", "roster.listener_dispatch", "roster.guard_13639d0", "roster.hud_flush",
    "roster.icon_valid", "roster.kind_hash", "roster.icon_texture", "roster.waiting_local_icons",
    "roster.waiting_online_icons", "roster.icon_hash", "roster.icon_request", "roster.icon_assign",
    "roster.spawn_pose_loads", "roster.spawn_pose_facing"];

pub fn init(load_contract: Option<VerifiedLoad>) {
    unsafe {
        let base = getRegionAddress(Region::Text) as usize;
        let legacy = [
            (
                0x650010,
                [0xd103c3ffu32, 0xa9096ffc, 0xa90a67fa, 0xa90b5ff8],
            ),
            (
                0x653240,
                [0xd101c3ffu32, 0xf90013f9, 0xa9035ff8, 0xa90457f6],
            ),
            (
                0x652160,
                [0xd10103ffu32, 0xa90157f6, 0xa9024ff4, 0xa9037bfd],
            ),
            (
                0x1377b40,
                [0xf9401000u32, 0xb40000e0, 0xf9400009, 0x29418828],
            ),
            (
                0x1378ad0,
                [0xa9410808u32, 0xf9401009, 0x8b890500, 0x36000069],
            ),
            (
                0x13639d0,
                [0xd10203ffu32, 0xf9001bf9, 0xa9045ff8, 0xa90557f6],
            ),
            (
                0x37ae770,
                [0xb9401c08u32, 0x340007e8, 0xa9bb67fa, 0xa9015ff8],
            ),
            (
                0x138b6c0,
                [0xf9400408u32, 0xb4000168u32, 0xf9400108u32, 0x3974e909u32],
            ),
            (
                0x138c9b0,
                [0xf81d0ff5u32, 0xa9014ff4u32, 0xa9027bfdu32, 0x910083fdu32],
            ),
            (
                0x323f330,
                [0xd100c3ffu32, 0xf9000bf3u32, 0xa9027bfdu32, 0x910083fdu32],
            ),
            (
                0x13cdc00,
                [0xf81e0ff3u32, 0xa9017bfdu32, 0x910043fdu32, 0xf9402808u32],
            ),
            (
                0x13d0360,
                [0xf81e0ff3u32, 0xa9017bfdu32, 0x910043fdu32, 0xf9402808u32],
            ),
            (
                0x3238a70,
                [0xd106c3ffu32, 0xa91667fcu32, 0xa9175ff8u32, 0xa91857f6u32],
            ),
            (
                0x323c4e0,
                [0xd10243ffu32, 0xf9001bfbu32, 0xa90467fau32, 0xa9055ff8u32],
            ),
            (
                0x3778b80,
                [0xd100c3ffu32, 0xa9014ff4u32, 0xa9027bfdu32, 0x910083fdu32],
            ),
        ].iter().all(|&(offset, words)| {
            let stock = std::slice::from_raw_parts((base + offset) as *const u32, 4) == words;
            if !stock {
                trace!(
                    "[CharacterRoster] fingerprint mismatch +0x{:x}; disabled",
                    offset
                );
            }
            stock
        })
        // Constructor's position/facing loads used by native_reload_pose. These
        // sites are read-only and are not lifecycle-hook patch locations.
        && [(0x656f54, 0xf9407e88u32), (0x656f58, 0x3dc27d00u32), (0x656f70, 0xb949e109u32)].iter().all(|&(offset, word)| {
            let stock = crate::engine::seams::native_fields::read_unchecked::<u32>(base, offset) == word;
            if !stock {
                trace!("[CharacterRoster] spawn-pose fingerprint mismatch +0x{:x}; disabled", offset);
            }
            stock
        });
        if !crate::runtime::seams::seam_install::gate("character_roster", ROSTER_SEAMS, legacy) {
            if legacy {
                trace!("[CharacterRoster] seam guard refused; disabled");
            }
            return;
        }
        BASE.store(base, Ordering::Release);
    mii_saved_alpha::init(base);
    mii_managed_helper::init_storage();
    mii_replay::init();
        // Validate the original destructor range before capacity installs its
        // listener-removed hook at 0x652214 inside that range. The Mii gate's
        // own patch at 0x6510f4 is outside all capacity fingerprint ranges.
        if !mii_ordinary_player::init(base) {return;}
        native_source_capacity::init(base, load_contract);
        mii_ordinary_cpu::init();
        native_service::install(base);
        body_bank::install(base);
        mii_hud_portrait::init(base);
        skyline::install_hooks!(load_local_waiting_icons, load_online_waiting_icons);
        MASHOUT_READY.store(true, Ordering::Release);
        trace!("[CharacterRoster] native async loader installed; ordinary P1/CPU1; waiting_enabled={}; one existing entry per role; no manual loader pumping", true);
    }
}
