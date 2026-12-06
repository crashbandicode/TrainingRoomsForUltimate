//! What the menu's three actors share: the input hook (game thread), the menu worker and the layout tick
//! (UI job thread). Atomics and one mutex-guarded frame; nothing here allocates.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};


use crate::model::frame::Frame;

/// The menu owns Player 1's input and is showing (set by the input hook when a chord passes, cleared by
/// the worker when the menu closes).
pub static OPEN: AtomicBool = AtomicBool::new(false);
/// The recording pop-up is showing. It does not set `OPEN`: B closes the pop-up and leaves a closed menu closed.
pub static POPUP: AtomicBool = AtomicBool::new(false);
/// The input hook saw RecordingPopup. The worker toggles the pop-up and clears this.
pub static POPUP_REQ: AtomicBool = AtomicBool::new(false);
/// The menu or the pop-up closed and the close window runs (SPEC-core-03 §2.3, `flow::close_done`): 15 real frames of
/// discarded input (and the menu's fade), then until the action buttons held at its first poll are released.
pub static CLOSING: AtomicBool = AtomicBool::new(false);
/// Real frames since the close, counted by the layout tick.
pub static CLOSE_COUNT: AtomicU32 = AtomicU32::new(0);
/// The buttons the close window still waits for: `flow::CLOSE_HELD_START`, then what each P1 poll shows still held.
pub static CLOSE_HELD: AtomicU32 = AtomicU32::new(0);
/// The close window fades the panel out (the menu's close). The pop-up's close does not: it vanishes on the press.
pub static CLOSE_FADES: AtomicBool = AtomicBool::new(true);
/// The menu is on screen this frame (the HUD layouts hide while it is, SPEC-core-05 §2).
pub static MENU_SHOWN: AtomicBool = AtomicBool::new(false);
/// An input drill's take previews under the open menu or pop-up (F10): the tick does not draw them, and the worker
/// gives Player 1's presses to the preview alone. Set and cleared by the worker.
/// A lost renderer leaves it to the worker's next pass, which also stops the player.
pub static PREVIEW_HIDES: AtomicBool = AtomicBool::new(false);
/// The worker published the previewed take's strip: the tick draws that frame while `PREVIEW_HIDES` hides the menu.
pub static PREVIEW_STRIP: AtomicBool = AtomicBool::new(false);
/// A panel the menu does not own is on screen with the menu closed (the replay window's clip editor): the tick draws the frame.
pub static EXT_SHOWN: AtomicBool = AtomicBool::new(false);
/// The layer's fighter question is up with the menu closed (`flow::Phase::Prompt`): the tick draws the worker's frame and the
/// input hook sends Player 1's presses to the worker, as for the pop-up. Set and cleared by the worker.
pub static PROMPT: AtomicBool = AtomicBool::new(false);
/// The standalone CPU pilot plugin is on the card (Q11): found by its exported state symbol at boot.
pub static PILOT_PRESENT: AtomicBool = AtomicBool::new(false);
/// The game's own pause menu is open (`L_staying_help` left its rest position), SPEC-core-03 §2.4.
pub static PAUSE_ACTIVE: AtomicBool = AtomicBool::new(false);
/// What the menu shows takes ZL + Up / Down as jumps (`Menu::takes_jumps`, a page or a popup list): set by the worker
/// after every event, read by the input hook before each poll (review MN-1). A closed menu opens on a page.
pub static JUMPS: AtomicBool = AtomicBool::new(true);

/// The frame the worker last built, and its sequence number (the tick draws when it changed). A wait-free triple buffer (stream/sync):
/// the worker is its one writer and the UI tick its one reader, so neither waits on the other.
pub static FRAME: hos_lock::TripleBuffer<Frame> = hos_lock::TripleBuffer::new(Frame::new());
pub static FRAME_SEQ: AtomicU32 = AtomicU32::new(0);

/// The UI anchors and the menu worker are installed (the guards passed): set once at boot (review R2-2).
pub static INSTALLED: AtomicBool = AtomicBool::new(false);
/// The tick resolved the menu's panes in the Training HUD layout now registered (the injected archive was accepted).
pub static LAYOUT_READY: AtomicBool = AtomicBool::new(false);
/// `input::POLLS` at the layout tick's last run: the input hook compares it to tell that the layout is gone.
pub static POLLS_AT_TICK: AtomicU32 = AtomicU32::new(0);
/// How many times the menu's ownership was released because its renderer was lost.
pub static RELEASES: AtomicU32 = AtomicU32::new(0);

/// The open menu holds the fighters that are not Player 1 now (`flow::menu_holds_cpu`). Atomic reads only.
pub fn holds_cpu(previewing: bool) -> bool {
    use crate::engine::rr_host;
    use crate::runtime::features::{recorder, recording_host, states};
    let previewing = previewing || PREVIEW_HIDES.load(Ordering::Acquire) || rr_host::previewing();
    crate::model::flow::menu_holds_cpu(OPEN.load(Ordering::Acquire), previewing, states::is_loading(),
        recorder::recording_or_playback() || recording_host::cpu_playback_blocks_drill()
            || rr_host::player_playback_blocks_preview())
}

/// The facts `model::readiness` decides on.
pub fn readiness_facts(polls: u32) -> crate::model::readiness::Facts {
    use crate::model::input_delay::Owners;
    let native_panel = crate::runtime::scene::PRACTICE.controller_panel_blocks();
    let closing = CLOSING.load(Ordering::Acquire);
    let owner = crate::runtime::published::input_owners().contains(Owners::MENU);
    crate::model::readiness::Facts {
        installed: INSTALLED.load(Ordering::Acquire),
        layout_ready: !native_panel && LAYOUT_READY.load(Ordering::Acquire),
        pause_active: PAUSE_ACTIVE.load(Ordering::Acquire),
        closing,
        owns_input: !native_panel && (owner || closing || OPEN.load(Ordering::Acquire)),
        polls_since_tick: polls.wrapping_sub(POLLS_AT_TICK.load(Ordering::Acquire)),
        clip: crate::runtime::macros::named_macros::hook_queries().clip_editor_open,
    }
}

/// The menu lost its renderer: give Player 1 back at once. Nothing is committed (as when every controller is
/// unplugged, SPEC-core-03 §2.3); the worker's model is rebuilt from the committed settings at the next opening.
pub fn release_menu() {
    use crate::model::input_delay::Owners;
    if OPEN.swap(false, Ordering::AcqRel) {
        crate::runtime::ui::menu_app::note_open();
    }
    PROMPT.store(false, Ordering::Release);
    POPUP_REQ.store(false, Ordering::Release);
    CLOSING.store(false, Ordering::Release);
    CLOSE_COUNT.store(0, Ordering::Release);
    MENU_SHOWN.store(false, Ordering::Release);
    crate::runtime::published::INPUT_OWNERS.fetch_and(!Owners::MENU.bits(), Ordering::AcqRel);
    RELEASES.fetch_add(1, Ordering::Relaxed);
    // Renderer loss/overflow cancels queued physical polls too, even when the
    // ring is full. Old confirmation cannot run after a later opening.
    crate::runtime::ui::worker::push_reset();
}
