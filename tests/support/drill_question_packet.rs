use std::sync::atomic::{AtomicBool, Ordering};

mod menu {
    pub mod input {
        // BUTTONS
    }
    pub mod chord {
        #[derive(Clone, Copy)]
        pub struct Chord(pub u16);
        impl Chord {
            pub fn is_empty(self) -> bool { self.0 == 0 }
        }
    }
    pub struct Menu { pub file_open: bool }
    impl Menu {
        pub fn note_repeats(&mut self, _: u8) {}
        pub fn chord_poll(&mut self, _: u16, _: u16) -> bool { false }
        pub fn recording(&self) -> &Self { self }
        pub fn popup_open(&self) -> bool { false }
    }
}
mod chords {
    // CHORD_BITS
}
mod adapter {
    // ADAPTER
}
mod events {
// RING
}
mod frame {
    pub const CLOSE_FRAMES: u32 = 1;
}
mod flow {
// FLOW
}

use adapter::{Adapter, Style};
use events::{Event, Packet, Ring};
use flow::{Phase, Seen};
use menu::{chord::Chord, input::Button, Menu};

static INPUT: Ring<8> = Ring::new();
static OPEN: AtomicBool = AtomicBool::new(true);
static POPUP: AtomicBool = AtomicBool::new(false);
static QUESTION: AtomicBool = AtomicBool::new(true);
static LAYOUT_READY: AtomicBool = AtomicBool::new(true);
static PROMPT: AtomicBool = AtomicBool::new(false);
static FRAMES: std::sync::Mutex<Vec<Phase>> = std::sync::Mutex::new(Vec::new());

struct Session {
    menu: Option<Menu>,
    phase: Phase,
    input_generation: u32,
}
mod named_macros {
    pub fn fighter_prompt_up() -> bool { super::QUESTION.load(super::Ordering::Acquire) }
    pub fn recording_fighter_question_up() -> bool { fighter_prompt_up() }
}

fn save_roles(_: &Menu) {}
fn publish_popup(_: bool) {}
fn publish_frame(s: &Session) { FRAMES.lock().unwrap().push(s.phase); }
fn publish_jumps(_: &Session) {}

fn sync_panels(s: &mut Session) {
    let question = named_macros::fighter_prompt_up();
    (s.phase, _) = flow::next(s.phase, Seen {
        menu_open: true,
        panel_visible: question,
        prompt_visible: question,
        ..Seen::default()
    });
}

// Stand in for the two leaf actions: confirm the fighter question or go back from
// the still-open Recording file (recording_menu::press_file). The existing
// foreign_combo_drill_from_recording_file test covers the real models.
fn press(button: Button, s: &mut Session) {
    if flow::model_takes_presses(true, false, s.phase, false) {
        assert_eq!(button, Button::B);
        s.menu.as_mut().unwrap().file_open = false;
    } else {
        assert_eq!(button, Button::A);
        QUESTION.store(false, Ordering::Release);
    }
    sync_panels(s);
}

// OPEN_FRAME

// HANDLE_EVENTS

#[test]
fn question_to_file_handoff_respects_the_physical_poll_boundary() {
    QUESTION.store(true, Ordering::Release);
    let mut s = Session { menu: Some(Menu { file_open: true }), phase: Phase::Menu, input_generation: INPUT.generation() };
    sync_panels(&mut s);
    assert_eq!(s.phase, Phase::Panel);

    let mut p1 = Adapter::new();
    let mut poll = |bits, s: &mut Session| {
        let step = p1.poll(bits, Style::Pro, true, true, [Chord(0); 2]);
        assert!(INPUT.push(INPUT.generation(), Event::Poll(Packet::from_step(&step))));
        let (generation, event) = INPUT.pop().unwrap();
        assert_eq!(generation, s.input_generation);
        handle(event, s);
    };
    let a = 1 << adapter::bit::A;
    let b = 1 << adapter::bit::B;
    poll(a | b, &mut s);
    assert!(!named_macros::fighter_prompt_up(), "A answered the file's fighter question");
    assert_eq!(s.phase, Phase::Menu);
    assert!(s.menu.as_ref().unwrap().file_open, "B of the same physical poll fell through to the file");

    poll(b, &mut s);  // still held, no new edge
    assert!(s.menu.as_ref().unwrap().file_open);
    poll(0, &mut s);
    poll(b, &mut s);
    assert!(!s.menu.as_ref().unwrap().file_open, "a fresh B goes back from the file");
}

#[test]
fn explicit_reopen_draws_for_the_same_owner_as_its_first_physical_poll() {
    // Reopen can race the worker's closed-menu sync: the surviving question
    // can still be in the reset Menu phase or already visible as a Prompt.
    for (pending, standalone) in [(true, false), (true, true), (false, false)] {
        QUESTION.store(pending, Ordering::Release);
        PROMPT.store(standalone, Ordering::Release);
        FRAMES.lock().unwrap().clear();
        let reset = flow::after_session_reset(Phase::Panel);
        let phase = if standalone {
            flow::next(reset, Seen { prompt_visible: true, ..Seen::default() }).0
        } else { reset };
        let generation = INPUT.generation();
        let mut s = Session { menu: Some(Menu { file_open: true }), phase, input_generation: generation };
        let mut pad = Adapter::new();
        let key = if pending { adapter::bit::A } else { adapter::bit::B };
        let first = pad.poll(1 << key, Style::Pro, true, true, [Chord(0); 2]);
        assert!(INPUT.push(generation, Event::Open));
        assert!(INPUT.push(generation, Event::Poll(Packet::from_step(&first))));

        let (_, opened) = INPUT.pop().unwrap();
        // Dequeue both before assertions so a deliberate red leaves no packet in the next test.
        let (_, first_poll) = INPUT.pop().unwrap();
        handle(opened, &mut s);
        let owner = if pending { Phase::Panel } else { Phase::Menu };
        let drawn = FRAMES.lock().unwrap().clone();
        assert_eq!(drawn, [owner], "very first publication on Open");
        assert_eq!(s.phase, owner, "owner before the next packet is drained");
        assert_eq!(named_macros::fighter_prompt_up(), pending, "opening consumed the pending answer");
        assert!(!PROMPT.load(Ordering::Acquire), "standalone prompt still owns the reopened menu");

        handle(first_poll, &mut s);
        assert!(!named_macros::fighter_prompt_up(), "first A did not answer the survivor");
        assert_eq!(s.menu.as_ref().unwrap().file_open, pending,
                   "question gets A; ordinary file gets its first B");
    }
}
