mod model {
    pub mod lobby_flag {
        // LOBBY
    }
    pub mod scene {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Scene { Training, Lobby }
        pub mod session {
            // CLOCK
        }
    }
    pub mod input_delay {
        pub struct Owners(u8);
        impl Owners {
            pub const MENU: Self = Self(1);
            pub const REPLAY_EDITOR: Self = Self(8);
            pub const REPLAY_LOADING: Self = Self(32);
            pub fn bits(self) -> u8 { self.0 }
        }
    }
    pub mod chords {
        // CHORD_BITS
    }
    pub mod menu {
        pub mod chord {
            // CHORD
        }
        pub mod input {
            // BUTTONS
        }
        pub struct Menu;
        impl Menu {
            pub fn note_repeats(&mut self, _: u8) {}
            pub fn chord_poll(&mut self, _: u16, _: u16) -> bool { false }
        }
    }
    pub mod adapter {
        // ADAPTER
    }
    pub mod flow {
        // FLOW
    }
    pub mod ui_events {
        // RING
    }
}

mod runtime {
    pub mod scene { pub use crate::model::scene::session::{Session, PRACTICE}; }
    pub mod published {
        use std::sync::atomic::AtomicU8;
        use std::sync::atomic::{AtomicBool, Ordering};
        pub static INTERRUPT: AtomicBool = AtomicBool::new(false);
        pub struct Mask(AtomicU8);
        impl std::ops::Deref for Mask {
            type Target = AtomicU8;
            fn deref(&self) -> &AtomicU8 { &self.0 }
        }
        impl Mask {
            pub fn fetch_or(&self, bits: u8, order: Ordering) -> u8 {
                if INTERRUPT.swap(false, Ordering::AcqRel) {
                    // Stop at the real raw-owner write, after POPUP has risen. The game
                    // sees and dismisses the panel, and offers a successor immediately.
                    use super::{scene::PRACTICE, ui};
                    let scene = Some(PRACTICE.current().unwrap().scene());
                    ui::report_visibility(true);
                    let end = PRACTICE.sample(PRACTICE.observe(), scene, true, false).unwrap();
                    PRACTICE.finish(end);
                    ui::report_visibility(false);
                    PRACTICE.sample(PRACTICE.observe(), scene, true, false);
                    assert!(PRACTICE.current().is_none(), "admitted successor during old publication");
                }
                self.0.fetch_or(bits, order)
            }
        }
        pub static INPUT_OWNERS: Mask = Mask(AtomicU8::new(0));
    }
    pub mod features {
        pub mod input_delay { pub fn retire_native_pause() {} }
    }
    pub mod macros {
        use super::published;
        mod replay_capture {
            pub fn panel_visible() -> bool { true }
            pub fn fighter_load() -> bool { false }
            pub fn browser_visible() -> bool { false }
            pub fn loading() -> bool { false }
        }
        // CLIP_OWNER
    }
    pub mod ui {
        use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
        use crate::model::{adapter::{Adapter, Style}, flow, input_delay::Owners, menu::chord::Chord,
            ui_events::{Event, Packet, Ring}};
        use crate::runtime::{published::INPUT_OWNERS, scene::PRACTICE};
        pub mod facts { pub fn forget_frame_facts() {} }
        pub mod input { pub fn reset_session() {} }
        pub mod menu_app { pub fn note_open() {} }
        pub mod state {
            use super::*;
            pub static OPEN: AtomicBool = AtomicBool::new(false);
            pub static EXT_SHOWN: AtomicBool = AtomicBool::new(false);
            pub static POPUP: AtomicBool = AtomicBool::new(false);
            pub static PROMPT: AtomicBool = AtomicBool::new(false);
            pub static PAUSE_ACTIVE: AtomicBool = AtomicBool::new(false);
            pub static CLOSING: AtomicBool = AtomicBool::new(false);
            pub static MENU_SHOWN: AtomicBool = AtomicBool::new(false);
            pub static CLOSE_COUNT: AtomicU32 = AtomicU32::new(0);
            pub static CLOSE_HELD: AtomicU32 = AtomicU32::new(0);
            pub static CLOSE_FADES: AtomicBool = AtomicBool::new(false);
            pub static RELEASES: AtomicU32 = AtomicU32::new(0);
            pub static FRAME_SEQ: AtomicU32 = AtomicU32::new(0);
            // RELEASE
        }
        pub mod worker {
            use super::*;
            use super::state::*;
            pub static INPUT: Ring<8> = Ring::new();
            static OPEN_REQUEST: AtomicU64 = AtomicU64::new(0);
            static OPENED_IN: AtomicU64 = AtomicU64::new(0);
            static DROPPED: AtomicU32 = AtomicU32::new(0);
            pub fn wake() {}
            // PUBLISH
            pub fn open_recording_popup() { publish_popup(true); }
            pub fn start_menu(a: crate::runtime::scene::Session) { OPENED_IN.store(a.serial(), Ordering::Release); }
            pub fn show_clip(layer_owner: Option<crate::runtime::scene::Session>) {
                // CLIP_PUBLISHED
            }
        }
        use state::*;
        // CLEAR
        // OBSERVE

        pub fn report_visibility(visible: bool) { observe_controller_panel(visible); }

        pub fn draws_plugin_surface() -> bool {
            let native_panel = PRACTICE.controller_panel_blocks();
            let (trace, capture, hidden) = (false, false, false);
            // DRAW
            visible
        }

        pub fn raw_poll(state: &mut (Adapter, u32), buttons: u32) {
            let style = Style::Pro;
            let allowed = !PRACTICE.controller_panel_blocks();
            let (wizard, chord_open, raw_open) = (false, false, allowed);
            let shortcuts = [Chord::NONE; 2];
            // GENERATION
            // POPUP_FOR_INPUT
            // POLL_FOR_INPUT
            // QUEUE_INPUT
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Surface { RecordingPopup, Clip }

#[test]
fn an_idle_recording_popup_stays_hidden_after_the_panel() {
    check_handback(Surface::RecordingPopup, false);
}

#[test]
fn an_idle_clip_stays_hidden_after_the_panel() {
    check_handback(Surface::Clip, false);
}

#[test]
fn a_worker_finishing_a_popup_poll_cannot_repossess_the_new_practice() {
    check_handback(Surface::RecordingPopup, true);
}

#[test]
fn a_worker_finishing_a_clip_frame_cannot_repaint_in_the_new_practice() {
    check_handback(Surface::Clip, true);
}

#[test]
fn retirement_between_popup_and_owner_writes_unwinds_before_the_new_owner() {
    use runtime::{published::{INPUT_OWNERS, INTERRUPT}, scene::PRACTICE, ui};
    use std::sync::atomic::Ordering::{Acquire, Release};
    if let Some(end) = PRACTICE.sample(PRACTICE.observe(), None, false, false) { PRACTICE.finish(end); }
    ui::clear_session_state();
    PRACTICE.sample(PRACTICE.observe(), Some(model::scene::Scene::Lobby), true, true);
    let old = PRACTICE.current().unwrap();
    ui::worker::start_menu(old);
    INPUT_OWNERS.store(4, Release); // Native UI's unrelated bit must survive the retraction.
    INTERRUPT.store(true, Release);
    ui::worker::open_recording_popup();
    assert!(!INTERRUPT.load(Acquire));
    let fresh = PRACTICE.current().unwrap();
    assert_ne!(fresh, old);
    assert_eq!(INPUT_OWNERS.load(Acquire), 4);
    assert!(!ui::draws_plugin_surface());
    ui::worker::start_menu(fresh);
    ui::worker::open_recording_popup();
    assert!(ui::draws_plugin_surface());
    assert_eq!(INPUT_OWNERS.swap(0, std::sync::atomic::Ordering::AcqRel), 5);
}

#[test]
fn a_delayed_clip_owner_cannot_neutralize_the_reassigned_pad() {
    use runtime::{macros, published::INPUT_OWNERS, scene::PRACTICE};
    use std::sync::atomic::Ordering::{Acquire, Release};
    let scene = Some(model::scene::Scene::Lobby);
    if let Some(end) = PRACTICE.sample(PRACTICE.observe(), None, false, false) { PRACTICE.finish(end); }
    PRACTICE.sample(PRACTICE.observe(), scene, true, true);
    let origin = PRACTICE.current();
    assert!(origin.is_some());
    // SYNC_OWNER
    assert_eq!(INPUT_OWNERS.load(Acquire), 8);
    runtime::ui::report_visibility(true);
    let departed = PRACTICE.sample(PRACTICE.observe(), scene, true, false).unwrap();
    INPUT_OWNERS.store(0, Release); // features::input_delay::end_practice
    PRACTICE.finish(departed);
    runtime::ui::report_visibility(false);
    PRACTICE.sample(PRACTICE.observe(), scene, true, false);
    assert_ne!(PRACTICE.current().unwrap(), origin.unwrap());
    // SYNC_OWNER
    let raw = INPUT_OWNERS.swap(0, std::sync::atomic::Ordering::AcqRel);
    assert_eq!(raw, 0, "late clip worker reclaimed raw P1 ownership after reassignment");
}

fn check_handback(surface: Surface, delayed: bool) {
    use std::sync::atomic::Ordering::Acquire;
    use model::{adapter::Adapter, chords::bit, menu::{input::Button, Menu}, scene::Scene, ui_events::Event};
    use runtime::{published::INPUT_OWNERS, scene::PRACTICE, ui};
    use ui::worker::INPUT;

    // The nested fixture runner executes serially. Restore the common starting
    // state even if the other red case ended before its first input polls.
    if let Some(end) = PRACTICE.sample(PRACTICE.observe(), None, false, false) {
        ui::clear_session_state();
        PRACTICE.finish(end);
    }
    ui::state::POPUP.store(false, std::sync::atomic::Ordering::Release);
    ui::state::EXT_SHOWN.store(false, std::sync::atomic::Ordering::Release);
    while INPUT.pop().is_some() {}

    let scene = Some(if delayed { Scene::Lobby } else { Scene::Training });
    assert!(PRACTICE.sample(PRACTICE.observe(), scene, true, true).is_none());
    let a = PRACTICE.current().unwrap();
    ui::worker::start_menu(a);
    let mut adapter = (Adapter::new(), INPUT.generation());
    match surface {
        Surface::RecordingPopup => {
            ui::worker::open_recording_popup();
            assert_ne!(INPUT_OWNERS.load(Acquire), 0);
        }
        Surface::Clip => {
            ui::worker::show_clip(Some(a));
            ui::state::release_menu();
            assert!(ui::draws_plugin_surface(), "ordinary menu release preserves clip handoff");
        }
    }
    assert!(ui::draws_plugin_surface());

    // The worker makes no progress while UI and game complete the panel cycle.
    ui::report_visibility(true);
    assert!(!ui::draws_plugin_surface());
    let departed = PRACTICE.sample(PRACTICE.observe(), scene, true, false).unwrap();
    assert_eq!(departed.owner, a);
    // Requests retires the queue on a panel departure, even with the same fighter body.
    ui::worker::push_reset();
    PRACTICE.finish(departed);
    assert!(PRACTICE.current().is_none());
    ui::report_visibility(false);
    assert!(PRACTICE.sample(PRACTICE.observe(), scene, true, false).is_none());
    assert_ne!(PRACTICE.current().unwrap(), a);

    if delayed {
        // The old Poll was already inside handle/save_roles, or sync_panels had
        // already selected Phase::Clip. Resume its production publication now.
        match surface {
            Surface::RecordingPopup => ui::worker::open_recording_popup(),
            Surface::Clip => ui::worker::show_clip(Some(a)),
        }
        assert!(!ui::draws_plugin_surface(), "late {surface:?} repainted across controller reassignment");
    }
    assert_eq!(INPUT_OWNERS.load(Acquire), 0);
    assert!(!ui::draws_plugin_surface(), "A's {surface:?} would repaint before B's explicit input");
    ui::raw_poll(&mut adapter, bit::A);
    assert_eq!(INPUT.pop(), None, "held stock confirmation is a baseline");
    ui::raw_poll(&mut adapter, 0);
    assert_eq!(INPUT.pop(), None);

    ui::raw_poll(&mut adapter, bit::B | bit::DPAD_UP);
    assert_eq!(INPUT.pop(), Some((INPUT.generation(), Event::Open)));
    ui::raw_poll(&mut adapter, bit::B | bit::DPAD_UP | bit::A);
    let Some((generation, Event::Poll(packet))) = INPUT.pop() else { panic!("fresh A must reach B's opening"); };
    assert_eq!(generation, INPUT.generation());
    assert_eq!(packet.presses(&mut Menu).collect::<Vec<_>>(), [Button::A]);
}
