//! Current native entry ownership for save/record/preview. No retained pointers
//! are dereferenced: each callback resolves the manager and current body again.
use hos_lock::Mutex;
use smash::{app::{self, lua_bind::*, BattleObjectModuleAccessor}, lib::lua_const::*};
use {crate::runtime::compat::common, crate::engine::seams::native_fields};
use super::practice_policy::{Context, Entries, EntryLease};

static OWNED: Mutex<EntryLease> = Mutex::new(EntryLease::new());

pub fn context() -> Option<Context> {
    crate::runtime::scene::receipt().map(|session| match session.scene() {
        crate::model::scene::Scene::Training => Context::Training,
        crate::model::scene::Scene::Lobby => Context::Waiting,
    })
}

/// Fresh ownership context without waiting on a game-side menu edit.
/// Native Training does not depend on a waiting-room menu request.
pub fn try_context() -> Result<Option<Context>, crate::runtime::compat::menu::MenuBusy> {
    let context = context();
    if context == Some(Context::Waiting) && !super::lobby::try_active()? { return Ok(None); }
    Ok(context)
}

pub fn enabled() -> bool {
    enabled_in(context())
}
fn enabled_in(current_context: Option<Context>) -> bool {
    current_context.is_some() && !crate::runtime::roster::character_roster::busy() && !super::lobby::native_ui_busy()
}

pub unsafe fn entry(role: usize) -> Option<usize> {
    if !enabled() { return None; }
    let context = context()?;
    let index = if role == 0 { 0 } else { context.cpu_entry() };
    native_entry(index)
}

/// Native Training panels also hold extra CPUs. They have entry receipts for
/// releasing that stop, but never acquire either save/record slot.
pub unsafe fn panel_entry_in(
    current_context: Option<Context>, module: &BattleObjectModuleAccessor, live: &dyn Fn() -> bool,
) -> Option<usize> {
    if !enabled_in(current_context) || !live() || !common::is_fighter(module) || !live() { return None; }
    let context = current_context?;
    let index = WorkModule::get_int(module as *const _ as *mut BattleObjectModuleAccessor,
        *FIGHTER_INSTANCE_WORK_ID_INT_ENTRY_ID);
    if !(0..8).contains(&index)
        || (context == Context::Waiting && context.role(index).is_none()) || !live() { return None; }
    native_entry_while(index, live)
}

unsafe fn native_entry(index: i32) -> Option<usize> {
    native_entry_while(index, &|| true)
}

unsafe fn native_entry_while(index: i32, live: &dyn Fn() -> bool) -> Option<usize> {
    let manager = native_fields::child(crate::runtime::compat::sync::read(&common::FIGHTER_MANAGER_ADDR), 0)?;
    let entry = FighterManager::get_fighter_entry(manager as *mut app::FighterManager,
        app::FighterEntryID(index)) as usize;
    (live() && native_fields::object(entry)
        && native_fields::read::<u32>(entry, 0xe0) == Some(index as u32)).then_some(entry)
}

unsafe fn entries(current_context: Option<Context>) -> Option<Entries> {
    if !enabled_in(current_context) { return None; }
    let context = current_context?;
    Some(Entries { context, player: native_entry(0)?, cpu: native_entry(context.cpu_entry())? })
}

pub unsafe fn acquire() -> bool {
    acquire_in(context())
}

/// Same lease acquisition using the caller's freshly resolved eligibility.
pub unsafe fn acquire_in(current_context: Option<Context>) -> bool {
    let Some(current) = entries(current_context) else { return false; };
    if common::try_get_module_accessor(crate::runtime::compat::consts::FighterId::Player).is_none()
        || common::try_get_module_accessor(crate::runtime::compat::consts::FighterId::CPU).is_none() { return false; }
    OWNED.lock().acquire(current)
}

/// Both native entry pointers and active bodies must belong to this frame's practice before its lease is published.
pub(crate) unsafe fn acquire_frame(origin: crate::runtime::scene::Session, context: Option<Context>, live: &dyn Fn() -> bool) -> bool {
    if !enabled_in(context) || !live() { return false; }
    let Some(context) = context else { return false; };
    let Some(player) = native_entry_while(0, live) else { return false; };
    let Some(cpu) = native_entry_while(context.cpu_entry(), live) else { return false; };
    let has_body = |entry| crate::runtime::game::natives::fighter_accessor(crate::runtime::game::natives::entry_active_body(entry)) != 0;
    if !live() || !has_body(player) || !has_body(cpu) { return false; }
    let Some(mut lease) = OWNED.try_lock() else { return false; };
    crate::runtime::scene::PRACTICE.owns(origin) && lease.acquire(Entries { context, player, cpu })
}

fn clear_scenario_lease() {
    crate::engine::macro_ui::scrub_track::SLOT.with(|block| { block.set_stage_owned(false); });
}

pub fn forget() { clear_scenario_lease(); OWNED.lock().retire(); }

/// Whether a practice session (the entry lease) is held now.
pub fn owned() -> bool { OWNED.lock().active() }

/// Invoked before consumer callbacks and before native entry destruction.
pub fn retire() {
    clear_scenario_lease();
    let owned = OWNED.lock().retire();
    if owned || crate::engine::rr_host::previewing() || super::recording_or_playback() {
        super::clear_session_state(false);
    }
}

/// Once per game frame, from the P1 body's frame callback: retire a lease whose
/// entries were replaced and resume suspended waiting drafts. The two native entry
/// resolutions below are the only per-frame cost; immediate retirement on entry
/// destruction or scene change does not wait for this.
pub unsafe fn refresh() {
    if !enabled() { return; }
    if !OWNED.lock().active() && !super::named_macros::suspended() { return; }
    let current = entries(context());
    let replaced = OWNED.lock().replaced(current);
    if replaced { retire(); }
    if current.is_some() { super::named_macros::resume_waiting(); }
}

pub fn entry_departed(entry: usize, owner: u32) {
    if owner == 0 { crate::runtime::scene::player_destroyed(); }
    crate::runtime::features::cpu::entry_departed(owner);
    super::named_macros::forget_stopped_entry(entry);
    super::tech::forget_hidden_entry(owner as usize);
    let owned = OWNED.lock().owns(entry);
    if owner == 0 { forget(); }
    else if owned {
        if super::lobby::is_waiting_scene() { super::named_macros::suspend_waiting(); }
        retire();
    }
}

pub fn scene_departed() {
    crate::runtime::scene::poll(false);
    super::tech::forget_hidden_scene();
    forget();
}

pub unsafe fn role(module: &BattleObjectModuleAccessor) -> Option<usize> {
    role_in(context(), module)
}
pub unsafe fn role_in(current_context: Option<Context>, module: &BattleObjectModuleAccessor) -> Option<usize> {
    role_in_while(current_context, module, &|| true)
}

pub(crate) unsafe fn role_in_while(
    current_context: Option<Context>, module: &BattleObjectModuleAccessor, live: &dyn Fn() -> bool,
) -> Option<usize> {
    if !enabled_in(current_context) || !live() || !common::is_fighter(module) || !live() { return None; }
    current_context?.role(WorkModule::get_int(module as *const _ as *mut BattleObjectModuleAccessor,
        *FIGHTER_INSTANCE_WORK_ID_INT_ENTRY_ID))
}

/// The controller mapping that operates the Training CPU under native CPU
/// Behavior=Control: the CPU entry's own mapping index, only while a valid native
/// FighterInformation positively reports a controller operator. P1, waiting scenes,
/// an AI-owned CPU and every unqualified read refuse.
pub fn cpu_operator(player_idx: i32) -> bool {
    player_idx == crate::runtime::compat::consts::FighterId::CPU as i32
        && context() == Some(Context::Training)
        && common::try_get_module_accessor(crate::runtime::compat::consts::FighterId::CPU)
            .is_some_and(|cpu| common::operation_cpu(unsafe { &mut *cpu }) == Some(false))
}
