//! Package 4, the named-macro / replay layer (S4-4), game side. The files are the fork's `src/training/named_macros.rs`, `src/replay_*.rs`,
//! `src/live_replay.rs` (the fork's `src/capture_plugin.rs` is superseded by `runtime::deluxe_row`), carried by `tools/carry_pkg4.py` (stage m5q; recorded edits in
//! `docs/provenance/pkg4-carry-ledger.md`). They name the fork's mixed modules; `runtime::compat` and the lobby `training` facade meet
//! those names (package 6's shims, extended in place), and `port` holds what depends on a package that is not merged yet.
//!
//! This module is also the carried files' `super::`: the fork's `training` module names they reach through their parent
//! (`practice`, `lobby`, `save_states`) are re-exported here.

// The carried files print their event lines with `println!`: inside this module that is the plugin's diagnostics ring (no Skyline logger,
// no allocation), by textual macro scope, so the carried text stays as it is.
macro_rules! println {
    ($($arg:tt)*) => {
        $crate::runtime::diag_log::diagnostic(format_args!($($arg)*))
    };
}

#[cfg(feature = "diag")]
pub(crate) mod diag;
pub(crate) mod live_replay;
pub(crate) mod named_macros;
pub(crate) mod port;
pub(crate) mod identity;
pub(crate) mod replay_move_start;
pub(crate) mod replay_capture;
pub(crate) mod replay_store;
mod scenario_scan;

// The fork's `training` names the carried files reach through `super::`.
pub(crate) use crate::runtime::lobby::training::{lobby, practice};

/// Package 3's save-state facade.
pub(crate) mod save_states {
    pub(crate) use crate::runtime::lobby::training::save_states::is_loading;
}

use crate::runtime::alloc::{HookId, HookScope};
use crate::runtime::published;

use std::sync::atomic::{AtomicBool, Ordering};

/// Every row the layer calls passed its guard and install ran.
static READY: AtomicBool = AtomicBool::new(false);

pub(crate) fn ready() -> bool {
    READY.load(Ordering::Acquire)
}

/// Boot: the replay-capture preference and writer, the named library's selected macro, the capture adapter's guards and hooks (the seam
/// installer decides; the guarded adapter remains resident regardless of the initial preference). Returns `(named layer ready, live capture adapter ready)`.
pub(crate) fn install(rows_ok: bool) -> (bool, bool) {
    // R2-1: every game call the layer makes is a guarded row (NamedMacros, plus the recorder's own); a rejected row leaves the whole layer off.
    if !rows_ok {
        return (false, false);
    }
    replay_store::init();
    named_macros::init();
    replay_capture::init();
    // The Deluxe Plugins-page row (Q7, deluxe stream): after the INI seeded the preference, before the adapter decides
    // whether to install (a registered row keeps it resident even while the INI says off).
    crate::runtime::deluxe_row::register();
    live_replay::init();
    // Publish only after boot has finished mutating the worker-owned layer state.
    READY.store(true, Ordering::Release);
    crate::runtime::ui::worker::wake();
    #[cfg(feature = "diag")]
    diag::start();
    (true, replay_store::toggle().is_ready())
}

/// One fighter's frame, before the game's own on-frame function (the shared per-fighter wrapper): the capture observers sample the state
/// the game is about to advance.
///
/// # Safety
/// `fighter` is the live fighter object the game is running a frame of.
pub(crate) unsafe fn frame_before(fighter: usize) {
    if fighter == 0 || !ready() {
        return;
    }
    let _scope = HookScope::enter_hook(HookId::LiveReplay);
    let fighter = &mut *(fighter as *mut smash::app::Fighter);
    step(11);
    step(12);
    replay_capture::before_frame(fighter);
    step(13);
    step(0);
}

/// The same fighter's frame, after the game's on-frame function.
///
/// # Safety
/// As `frame_before`.
pub(crate) unsafe fn frame_after(fighter: usize) {
    if fighter == 0 || !ready() {
        return;
    }
    let _scope = HookScope::enter_hook(HookId::LiveReplay);
    let fighter = &mut *(fighter as *mut smash::app::Fighter);
    step(21);
    step(22);
    replay_capture::after_frame(fighter);
    step(0);
}

/// Frame services belonging to the practice session that entered the native frame.
pub(crate) unsafe fn practice_frame_after(fighter: usize, origin: Option<crate::runtime::scene::Session>) {
    use crate::runtime::scene::receipt;
    if !ready() || fighter == 0 { return; }
    let Some(owner) = origin.filter(|_| receipt() == origin) else { return; };
    let fighter = &mut *(fighter as *mut smash::app::Fighter);
    if let Some(module) = fighter.battle_object.module_accessor.as_mut() {
        step(23);
        {
            let _scope = HookScope::enter_hook(HookId::NamedService);
            named_macros::hold_panel_fighter(owner, module);
        }
        step(24);
        if let Some(live) = crate::runtime::features::recorder::primary_fact_owner(owner, module) {
            step(27);
            // The facts the menu's entry points read (game reads stay in this wrapper, never on the menu worker).
            crate::runtime::ui::facts::publish_frame_facts(owner, module, &live);
            crate::runtime::ui::worker::wake();
            // Once per game frame, on the CPU body: the keyboard, the character request and the reload of the clip editor.
            step(28);
            let _scope = HookScope::enter_hook(HookId::NamedService);
            step(29);
            step(30);
            step(31);
            #[cfg(feature = "diag")]
            {
                step(32);
                diag::frame_done();
            }
            if receipt() == origin { identity::service(); }
            if receipt() == origin { named_macros::service_character_request(); }
            if receipt() == origin { crate::runtime::features::recording_host::service_switch_request(); }
            if receipt() == origin { replay_capture::service_reload_request(); }
        }
    }
    step(0);
}

/// Diag build: the step of the layer's per-fighter work in progress (0: none), so the diag thread's watchdog can say where a stalled
/// game thread stopped (s4-07: a stall after a cross-fighter macro load).
#[inline(always)]
fn step(_n: u8) {
    #[cfg(feature = "diag")]
    diag::STEP.store(_n, std::sync::atomic::Ordering::Relaxed);
}

/// After the Training layout drew (the UI tick, once per drawn frame): the clip editor's held scrub repeats (the layer's `after_draw`).
/// A boundary of the layer like `frame_after`: nothing runs until its install set READY.
pub(crate) fn after_layout_draw() {
    if !ready() {
        return;
    }
    if crate::runtime::ui::facts::try_publish_scene_facts().is_err() { return; }
    if let Some(origin) = crate::runtime::scene::receipt() { port::post_clip_draw(origin); }
}

/// The replay editor holds the input while its panel (or the capture browser) is up: the owner bit the input stages read.
pub(crate) fn sync_owner(origin: Option<crate::runtime::scene::Session>) {
    use crate::model::input_delay::Owners;
    let Some(origin) = origin else { return };
    // A fighter switch asked from the open editor is a load as well: the roster's gates must not wait for the editor.
    let held = (replay_capture::panel_visible() && !replay_capture::fighter_load()) || replay_capture::browser_visible();
    // The editor parked on its own load (a recorded Mii's import, then the CPU's install) keeps P1 neutral but must
    // not hold the gates that load waits on (#68).
    let loading = replay_capture::loading() || replay_capture::fighter_load();
    crate::runtime::scene::PRACTICE.publish_for(origin, || {
        for (owner, on) in [(Owners::REPLAY_EDITOR, held), (Owners::REPLAY_LOADING, loading)] {
            if on {
                published::INPUT_OWNERS.fetch_or(owner.bits(), std::sync::atomic::Ordering::AcqRel);
            } else {
                published::INPUT_OWNERS.fetch_and(!owner.bits(), std::sync::atomic::Ordering::AcqRel);
            }
        }
    }, || {
        published::INPUT_OWNERS.fetch_and(!(Owners::REPLAY_EDITOR.bits() | Owners::REPLAY_LOADING.bits()), std::sync::atomic::Ordering::AcqRel);
    });
}

pub(crate) fn post_editor_press(origin: crate::runtime::scene::Session, buttons: u32, gamecube: bool, press: u32) {
    if !ready() || !named_macros::hook_queries().clip_foreground { return; }
    use port::input::{Buttons, Controller, ControllerStyle};
    port::post_clip_input(origin, Controller {
        current_buttons: Buttons(buttons),
        just_down: Buttons(press),
        just_release: Buttons(0),
        style: if gamecube { ControllerStyle::GCController } else { ControllerStyle::Other },
    });
}

/// P1's physical controls while the clip editor is in the foreground (the Replay Window's own controls): `out` is made neutral.
///
/// # Safety
/// `controller` is the live `Controller` of the mapping call (or 0); `out` the record the game just mapped.
pub(crate) unsafe fn on_p1_input(origin: crate::runtime::scene::Session, controller: usize, out: *mut crate::model::input_delay::MappedInputs) {
    if controller == 0 || !ready() { return; }
    let input = port::input::Controller::read(controller);
    // Query-before-guard ordering cannot miss an arm preceding a closed publish.
    use crate::model::macro_handoff::{route_clip_input, ClipInputRoute};
    use crate::runtime::features::input_delay::reset_commanded;
    let route = route_clip_input(named_macros::hook_queries, || {
        replay_capture::owns_close_input(crate::runtime::scene::is_training(), input.current_buttons.b())
    });
    match route {
        ClipInputRoute::Pass => return,
        // A parked editor still owns B cancellation; only the worker reads RELOAD.
        ClipInputRoute::Forward if !reset_commanded(controller) => port::post_clip_input(origin, input),
        ClipInputRoute::Consume | ClipInputRoute::Forward => {}
    }
    if crate::runtime::scene::receipt() == Some(origin) { *out = crate::model::input_delay::MappedInputs::NEUTRAL; }
}
