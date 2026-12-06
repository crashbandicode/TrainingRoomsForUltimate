//! Waiting-room practice support. Never change the game's own mode predicate.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use {crate::runtime::compat::consts::FighterId, crate::engine::compat::menu::OnOff, crate::runtime::compat::menu::MENU};
use crate::runtime::compat::sync::read;

use crate::runtime::lobby::game_mode;

macro_rules! trace {
    ($($arg:tt)*) => { crate::engine::compat::logging::diagnostic(format_args!($($arg)*)) };
}

static NATIVE_UI_BUSY: AtomicBool = AtomicBool::new(false);
static UI_READY: AtomicBool = AtomicBool::new(false);
static WAS_ACTIVE: AtomicBool = AtomicBool::new(false);
static RELEASING: AtomicBool = AtomicBool::new(false);
// Setting-plus-tuple edge for the hazard receipt; UI readiness is not part of it.
static SEEN_ENTRIES: AtomicU32 = AtomicU32::new(0);
static LAST_MODE: AtomicU64 = AtomicU64::new(u64::MAX);

pub fn native_ui_busy() -> bool {
    NATIVE_UI_BUSY.load(Ordering::Acquire)
}

/// Native pause/dialog ownership takes priority over an open editor or delayed input.
pub fn set_native_ui_busy(busy: bool) {
    // R2: the waiting-room native UI busy fact is one producer: the owner bit that the input-delay stage reads
    crate::runtime::compat::common::menu::set_native_ui_owner(busy);
    if NATIVE_UI_BUSY.swap(busy, Ordering::AcqRel) != busy {
        if busy {
            crate::runtime::compat::common::menu::clear_session_state();
            crate::runtime::compat::common::button_config::clear_session_state();
            super::input_delay::clear_session_state();
        }
        trace!("[LobbyPractice] native_ui_busy={busy}");
    }
}

pub fn init() {
    trace!("[LobbyPractice] verified_13_0_5={}", game_mode::init());
}

pub fn is_waiting_scene() -> bool {
    // Shared PracticeScene setup (13.0.5, 0x1790020) explicitly selects melee 0x0d.
    // The normal 0x0701xxxx match mapper never returns that value. Keep the proven
    // local family exact; online activation also needs the actual waiting UI graft.
    // LDN is runtime-tested; the online family is supported by static call paths.
    // The mask is `model::lobby_flag::is_waiting_room`, so this read and the host test stay one copy.
    game_mode::current().is_some_and(|mode| {
        crate::model::lobby_flag::is_waiting_room(crate::model::lobby_flag::Scene {
            initialized: mode.initialized,
            melee: mode.melee,
            mode: mode.mode,
        })
    })
}

fn practice_setting(on: bool) -> bool {
    on || RELEASING.load(Ordering::Acquire)
}

/// The room's readiness as practice reads it: the layout's, or a release under way (`lobby_flag::released_clock`).
fn ui_ready() -> bool {
    UI_READY.load(Ordering::Acquire) || RELEASING.load(Ordering::Acquire)
}

fn requested_in(setting: OnOff) -> bool {
    practice_setting(setting == OnOff::ON) && is_waiting_scene()
}

pub fn requested() -> bool {
    requested_in(read(&MENU).lobby_practice)
}

/// Busy is unknown eligibility: callers must defer, not treat it as departure.
pub fn try_requested() -> Result<bool, crate::runtime::compat::menu::MenuBusy> {
    Ok(requested_in(crate::runtime::compat::menu::try_current_menu()?.lobby_practice))
}

/// The same request and readiness facts as `active`, without waiting on menu edits.
pub fn try_active() -> Result<bool, crate::runtime::compat::menu::MenuBusy> {
    Ok(active_in(crate::runtime::compat::menu::try_current_menu()?.lobby_practice))
}

/// Evaluate waiting practice using settings already sampled by the caller.
pub fn active_in(setting: OnOff) -> bool {
    requested_in(setting) && ui_ready()
}

pub fn active() -> bool {
    requested() && ui_ready()
}

pub fn set_ui_ready(ready: bool) {
    UI_READY.store(ready, Ordering::Release);
}

pub fn entry_id(role: FighterId) -> i32 {
    if role == FighterId::CPU && is_waiting_scene() {
        4
    } else {
        role as i32
    }
}

/// Called before input processing and UI dispatch. Cleanup only touches plugin state;
/// do not roll Smash RNG, dereference departing fighters or request a game status here.
pub fn update() {
    let origin = crate::runtime::scene::PRACTICE.current().filter(|s| s.scene() == crate::model::scene::Scene::Lobby);
    let current = game_mode::current();
    let observed = current.map(|mode| crate::model::lobby_flag::Scene {
        initialized: mode.initialized,
        melee: mode.melee,
        mode: mode.mode,
    });
    let clock = crate::model::lobby_flag::FlagClock {
        last_key: LAST_MODE.load(Ordering::Relaxed),
        ui_ready: UI_READY.load(Ordering::Acquire),
        was_active: WAS_ACTIVE.load(Ordering::Acquire),
    };
    let setting_on = read(&MENU).lobby_practice == OnOff::ON;
    let (practice_on, releasing, stop) = if !setting_on && clock.was_active {
        let holds = crate::runtime::features::edge_juggle::holds_partner();
        crate::model::lobby_flag::release(setting_on, clock.was_active, holds, RELEASING.load(Ordering::Acquire))
    } else {
        (setting_on, false, false)
    };
    RELEASING.store(releasing, Ordering::Release);
    if stop {
        crate::runtime::features::edge_juggle::stop_for_release(origin);
    }
    let (next, decision) = crate::model::lobby_flag::step(crate::model::lobby_flag::released_clock(clock, releasing), observed, practice_on);
    if decision.scene_changed {
        // The new key is stored before the side effects, so a re-entrant tick does not tear the room down twice.
        LAST_MODE.store(next.last_key, Ordering::Relaxed);
        if let Some(mode) = current {
            // A native Training departure need not change lobby::active(). Drop
            // preview values and pending injection at the actual scene boundary.
            crate::runtime::roster::character_roster::scene_changed(mode);
            super::practice::scene_departed();
            crate::runtime::lobby::practice_stage_request::depart();
            // A scene switch invalidates the previous layout even if the next
            // waiting room happens to use the same allocation address.
            UI_READY.store(false, Ordering::Release);
            set_native_ui_busy(false);
            super::ui::native_menu::reset();
            trace!(
                "[LobbyPractice] scene initialized={} melee=0x{:02x} mode=0x{:08x}",
                mode.initialized,
                mode.melee,
                mode.mode
            );
        }
    }
    UI_READY.store(next.ui_ready, Ordering::Release);
    let now = decision.active;
    let previous = WAS_ACTIVE.swap(now, Ordering::AcqRel);
    if now != previous {
        SEEN_ENTRIES.store(0, Ordering::Relaxed);
        crate::runtime::features::cpu::set_lobby(now);
        super::set_session_open(now);
        if now { super::cpu_rolls::request_all(); }
        trace!(
            "[LobbyPractice] active={} mode={:?}",
            now,
            game_mode::current()
        );
    }
    // The practice entry lease is refreshed once per game frame from the P1 body's
    // frame callback, not from every caller of this update.
}

pub unsafe fn observe_fighter(accessor: &mut smash::app::BattleObjectModuleAccessor) {
    if !active() || !crate::runtime::compat::common::is_fighter(accessor) {
        return;
    }
    let entry = smash::app::lua_bind::WorkModule::get_int(
        accessor,
        *smash::lib::lua_const::FIGHTER_INSTANCE_WORK_ID_INT_ENTRY_ID,
    );
    if !(0..8).contains(&entry) {
        return;
    }
    let bit = 1 << entry;
    if SEEN_ENTRIES.fetch_or(bit, Ordering::Relaxed) & bit == 0 {
        crate::runtime::lobby::lobby_stage::observe_loaded();
        trace!(
            "[LobbyPractice] fighter entry={} cpu={} ready_go={}",
            entry,
            crate::runtime::compat::common::is_operation_cpu(accessor),
            crate::runtime::compat::common::is_ready_go()
        );
    }
}
