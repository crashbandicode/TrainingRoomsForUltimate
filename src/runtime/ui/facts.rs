//! The game facts the menu's entry points need, published from game-synchronized context (lead ruling 2026-11-02: game-state
//! reads run in the frame wrapper or the UI layout tick, never on the free-running menu worker thread, where they would race the
//! game). `macros::frame_after` calls [`publish_frame_facts`] once per game frame on the primary CPU body, so a reader on any thread sees an
//! atomic that is at most one frame old; when no frame has refreshed them for [`FRESH_MS`] (the scene ended, the CPU body is gone)
//! every fact reads as "not ready". No allocation.

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};

use smash::app::{lua_bind::StatusModule, utility, BattleObjectModuleAccessor, Fighter};

use crate::runtime::clock;
use crate::engine::lobby::practice_policy::Context;

/// A fact older than this is stale (two UI polls of the menu worker, a few frames of the game).
pub const FRESH_MS: u64 = 250;

const NO_KIND: i32 = i32::MIN;

static STAMP_MS: AtomicU64 = AtomicU64::new(0);
static FRAME_OWNER: AtomicU64 = AtomicU64::new(0);
static FRAME_NUMBER: AtomicU64 = AtomicU64::new(0);
static READY_GO: AtomicBool = AtomicBool::new(false);
static PRESENT: AtomicBool = AtomicBool::new(false);
static CPU_KIND: AtomicI32 = AtomicI32::new(NO_KIND);
static CPU_STATUS: AtomicI32 = AtomicI32::new(NO_KIND);
static CPU_SITUATION: AtomicI32 = AtomicI32::new(NO_KIND);
static SCENE_OWNER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static WAITING_SCENE: AtomicBool = AtomicBool::new(false);
static WAITING_READY: AtomicBool = AtomicBool::new(false);

/// UI-layout/game-frame boundary only. These scene facts survive a modal applet
/// pausing fighter frames; explicit session retirement invalidates them.
/// Defer unavailable eligibility without publishing a false scene departure.
pub fn try_publish_scene_facts() -> Result<(), crate::runtime::compat::menu::MenuBusy> {
    let context = crate::runtime::lobby::training::practice::try_context()?;
    publish_scene_context(context);
    Ok(())
}

fn publish_scene_context(context: Option<Context>) {
    SCENE_OWNER.store(context.and_then(|_| crate::runtime::scene::PRACTICE.current()).map_or(0, |s| s.serial()), Ordering::Release);
    WAITING_SCENE.store(crate::runtime::lobby::training::lobby::is_waiting_scene(), Ordering::Release);
}


/// Publish the facts of this frame.
///
/// # Safety
/// Called from the frame wrapper of the primary CPU body (`cpu` is that body's live accessor), the game thread.
pub unsafe fn publish_frame_facts(origin: crate::runtime::scene::Session, cpu: &mut BattleObjectModuleAccessor, live: &dyn Fn() -> bool) {
    let context = crate::runtime::lobby::training::practice::context();
    let Ok(menu) = crate::runtime::compat::menu::try_current_menu() else { return; };
    let active = crate::runtime::lobby::training::lobby::active_in(menu.lobby_practice);
    let context = context.filter(|context| *context != Context::Waiting || active);
    if !live() { return; }
    let present = crate::runtime::lobby::training::practice::acquire_frame(origin, context, live);
    let Some(ready) = crate::model::state::read_while_current(live, || Fighter::is_ready_go()) else { return; };
    let Some(status) = crate::model::state::read_while_current(live, || StatusModule::status_kind(cpu)) else { return; };
    let Some(situation) = crate::model::state::read_while_current(live, || StatusModule::situation_kind(cpu)) else { return; };
    let Some(kind) = crate::model::state::read_while_current(live, || utility::get_kind(cpu)) else { return; };
    let waiting = active && crate::runtime::roster::character_roster::waiting_drafts_ready(&menu);
    if !live() { return; }
    publish_scene_context(context);
    if !live() { return; }
    READY_GO.store(ready, Ordering::Release);
    WAITING_READY.store(waiting, Ordering::Release);
    CPU_STATUS.store(status, Ordering::Release);
    CPU_SITUATION.store(situation, Ordering::Release);
    // Package 6's provider is the one implementation of practice is acquired (both practice bodies present, native Training or lobby
    // practice): it reads the game here, on the game thread, and the worker reads the answer (lead, 2026-11-02 merge ruling).
    PRESENT.store(present, Ordering::Release);
    CPU_KIND.store(kind, Ordering::Release);
    FRAME_OWNER.store(origin.serial(), Ordering::Release);
    STAMP_MS.store(clock::uptime_ms().max(1), Ordering::Release);
    FRAME_NUMBER.fetch_add(1, Ordering::Release);
}

/// The scene ended or the bodies were destroyed: nothing is ready until the next frame says so.
pub fn forget_frame_facts() {
    STAMP_MS.store(0, Ordering::Release);
    SCENE_OWNER.store(0, Ordering::Release);
    WAITING_SCENE.store(false, Ordering::Release);
    WAITING_READY.store(false, Ordering::Release);
}

fn fresh() -> bool {
    let stamp = STAMP_MS.load(Ordering::Acquire);
    stamp != 0 && crate::runtime::scene::PRACTICE.current().is_some_and(|s| s.serial() == FRAME_OWNER.load(Ordering::Acquire)) && clock::uptime_ms().saturating_sub(stamp) <= FRESH_MS
}

/// `Fighter::is_ready_go()` as of the last frame.
pub fn fact_ready_go() -> bool {
    fresh() && READY_GO.load(Ordering::Acquire)
}

/// Player 1's body and the CPU's body both exist (the practice session's two fighters).
pub fn fact_fighters_present() -> bool {
    fresh() && PRESENT.load(Ordering::Acquire)
}

/// The CPU's fighter kind as of the last frame.
pub fn fact_cpu_kind() -> Option<i32> {
    let kind = CPU_KIND.load(Ordering::Acquire);
    (fresh() && kind != NO_KIND).then_some(kind)
}

/// Scene validity is explicitly retired, rather than expiring while a keyboard pauses the game.
pub fn fact_scene_enabled() -> bool { crate::runtime::scene::PRACTICE.current().is_some_and(|s| s.serial() == SCENE_OWNER.load(Ordering::Acquire)) }

pub fn fact_waiting_scene() -> bool { WAITING_SCENE.load(Ordering::Acquire) }

pub fn fact_practice_enabled() -> bool {
    fact_scene_enabled()
        && !crate::runtime::roster::character_roster::busy()
        && !crate::runtime::lobby::training::lobby::native_ui_busy()
}

pub fn fact_waiting_ready() -> bool {
    fact_practice_enabled() && fact_ready_go() && fact_fighters_present()
        && WAITING_READY.load(Ordering::Acquire)
}

pub fn fact_cpu_status() -> Option<i32> {
    fresh().then(|| CPU_STATUS.load(Ordering::Acquire)).filter(|status| *status != NO_KIND)
}

pub fn fact_cpu_situation() -> Option<i32> {
    fresh().then(|| CPU_SITUATION.load(Ordering::Acquire)).filter(|situation| *situation != NO_KIND)
}

pub fn fact_frame_number() -> u64 { FRAME_NUMBER.load(Ordering::Acquire) }
