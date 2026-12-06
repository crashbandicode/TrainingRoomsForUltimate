lib_unit_tests! {
use super::*;
use crate::model::chords::{logical, ChordSet, Detector, Sample};
use crate::model::chords::Request;
use crate::model::menu_shortcuts::MenuShortcuts;
use logical::{DPAD_LEFT as LEFT, DPAD_RIGHT as RIGHT, STICK_R as R3};

fn bits(buttons: &[u8]) -> u16 {
    buttons.iter().fold(0u16, |set, button| set | (1 << button))
}

fn sample(held: &[u8], pressed: &[u8]) -> Sample {
    Sample { held: bits(held), pressed: bits(pressed), ..Sample::default() }
}

#[test]
fn r3_alone_hides_nothing_and_opens_nothing() {
    let mut scroll = Scroll::new();
    assert_eq!(scroll.poll(sample(&[R3], &[R3]), false, true), ScrollEvent::Idle);
    assert!(!scroll.is_open());
    assert_eq!(scroll.hidden(), 0);
    assert_eq!(scroll.poll(sample(&[LEFT], &[LEFT]), false, true), ScrollEvent::Idle);
    let mut detector = Detector::new();
    detector.poll(&ChordSet::factory(), sample(&[R3], &[R3]).with_strip(true), false);
    assert_eq!(detector.hidden(), 0);
    assert_eq!(detector.scroll_event(), ScrollEvent::Idle);
    assert_eq!(scroll.poll(sample(&[R3, LEFT], &[LEFT]), false, true), ScrollEvent::Opened(Dir::Back));
}

#[test]
fn an_editable_menu_shortcut_owns_the_scroll_opening_poll() {
    for dir in [LEFT, RIGHT] {
        let mut set = ChordSet::factory();
        set.shortcuts = MenuShortcuts::new(Chord(bits(&[R3, dir])), Chord::NONE);
        let input = sample(&[R3, dir], &[dir]).with_strip(true);
        let mut detector = Detector::new();
        detector.poll(&set, input, false);
        assert!(detector.consume(Request::OpenMenu));
        assert!(!detector.scroll_open(), "the same edge also opened scrollback");

        detector.poll(&ChordSet::factory(), input, false);
        assert!(detector.scroll_open(), "without the menu binding the scroll chord wins");
    }
}

#[test]
fn a_held_direction_repeats() {
    let mut scroll = Scroll::new();
    assert_eq!(scroll.poll(sample(&[R3, LEFT], &[LEFT]), false, true), ScrollEvent::Opened(Dir::Back));
    for poll in 1..=40 {
        let expected = if [18, 24, 30, 36].contains(&poll) { ScrollEvent::Step(Dir::Back) } else { ScrollEvent::Held };
        assert_eq!(scroll.poll(sample(&[R3, LEFT], &[]), false, true), expected, "poll {poll}");
    }
    assert_eq!(scroll.poll(sample(&[R3, RIGHT], &[RIGHT]), false, true), ScrollEvent::Step(Dir::Forward));
    for poll in 1..=18 {
        let expected = if poll == 18 { ScrollEvent::Step(Dir::Forward) } else { ScrollEvent::Held };
        assert_eq!(scroll.poll(sample(&[R3, RIGHT], &[]), false, true), expected);
    }
}

#[test]
fn letting_go_of_r3_returns_to_live_at_once() {
    let mut scroll = Scroll::new();
    assert_eq!(scroll.poll(sample(&[R3, LEFT], &[LEFT]), false, true), ScrollEvent::Opened(Dir::Back));
    assert_eq!(scroll.poll(sample(&[R3, RIGHT], &[RIGHT]), false, true), ScrollEvent::Step(Dir::Forward));
    assert_eq!(scroll.poll(sample(&[LEFT], &[]), false, true), ScrollEvent::Closed);
    assert!(!scroll.is_open());
    let mut detector = Detector::new();
    let chords = ChordSet::factory();
    detector.poll(&chords, sample(&[R3, LEFT], &[LEFT]).with_strip(true), false);
    detector.poll(&chords, sample(&[LEFT], &[]).with_strip(true), false);
    assert_eq!(detector.scroll_event(), ScrollEvent::Closed);
    assert!(!detector.scroll_open());
}

#[test]
fn a_step_back_stops_at_the_oldest_column() {
    assert_eq!(stepped(None, Dir::Back, 700, 600), Some((700, 685)));
    let mut view = None;
    for _ in 0..100 { view = stepped(view, Dir::Back, 700, 600); }
    assert_eq!(view, Some((700, 160)));
    assert_eq!(stepped(view, Dir::Back, 700, 600), Some((700, 160)));
    assert_eq!(stepped(Some((700, 100)), Dir::Back, 700, 600), Some((700, 160)));
    assert_eq!(stepped(Some((700, 690)), Dir::Forward, 700, 600), None);
    for kept in [0, 59, 60] {
        assert_eq!(stepped(None, Dir::Back, 700, kept), None);
        assert_eq!(stepped(None, Dir::Forward, 700, kept), None);
    }
    assert_eq!(stepped(None, Dir::Back, 0, 0), None);
}

#[test]
fn strip_fix_steps_count_from_the_scrolls_own_now() {
    // Opened at column 650; play has since recorded up to 700.
    assert_eq!(stepped(Some((650, 635)), Dir::Back, 700, 600), Some((650, 620)));
    assert_eq!(stepped(Some((650, 620)), Dir::Forward, 700, 600), Some((650, 635)));
    assert_eq!(stepped(Some((650, 640)), Dir::Forward, 700, 600), None, "forward past the scroll's now is live");
    // The history kept no window newer than the scroll's now: it counts from live, the view going on from the oldest.
    assert_eq!(stepped(Some((150, 140)), Dir::Back, 700, 600), Some((700, 160)));
    assert_eq!(stepped(Some((160, 145)), Dir::Forward, 700, 600), Some((700, 175)));
}

#[test]
fn strip_fix_the_cursor_word_keeps_the_scrolls_now() {
    for (count, view) in [(150, None), (150, Some((150, 135))), (1950, Some((210, 150))),
                          (u32::MAX, Some((u32::MAX - 1740, u32::MAX - 1800)))] {
        assert_eq!(unpack(pack(count, view)), (count, view));
    }
    // 65,535 columns or more since the scroll's now: still a view, older than the history.
    assert_eq!(unpack((70_000u64 << 32) | (0xffff << 16) | 15), (70_000, Some((70_000 - 0xffff, 70_000 - 0xffff - 15))));
    assert_eq!(unpack((65_600u64 << 32) | (0xffff << 16) | 1740).1, Some((65, 1)));
}

#[test]
fn the_scroll_runs_on_the_one_practice_poll() {
    let delay = include_str!("../runtime/features/input_delay.rs");
    let poll = delay.split("fn note(").nth(1).unwrap().split("\n}\n").next().unwrap();
    assert!(poll.contains("scene::is_training()"));
    assert!(poll.contains("chords::on_poll(controller, out, Some(origin))"));
    let chords = include_str!("../runtime/features/chords.rs");
    let poll = chords.split("pub unsafe fn on_poll(").nth(1).unwrap().split("\n}\n").next().unwrap();
    assert!(poll.contains("detector.scroll_event()"));
    assert!(poll.contains("input_display::on_scroll("));
    let display = include_str!("../runtime/features/input_display.rs");
    let scroll = display.split("pub fn on_scroll(").nth(1).unwrap().split("\n}\n").next().unwrap();
    assert!(!scroll.contains("scene::"));
}

#[test]
fn the_hud_pass_tells_the_bridge_how_far_back_it_drew() {
    let hud = include_str!("../runtime/features/hud_draw.rs");
    assert!(hud.contains("note_strip_scroll(origin, scroll)"));
    assert!(hud.contains("note_strip_scroll(origin, (0, 0))"));
    let worker = include_str!("../runtime/ui/worker.rs");
    assert!(worker.contains("bridge_state::strip_scroll(now)"));
}
}
