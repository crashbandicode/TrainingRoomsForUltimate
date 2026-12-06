lib_unit_tests! {
use super::*;
use crate::model::frame_strip::{Button, Move, Sample, Shown, Verdict, AIMS, MARKS, TAGS};
use crate::model::frame_strip_plan::{at, Look, Renderer, StripDraw, COUNT};
use crate::model::input_delay::MappedInputs;
use crate::model::panes::strip_layout::C;
use crate::model::spacing::{Grade, Taken};
use crate::model::spots::Spot;
use crate::model::strip_scroll::{Cursor, Dir, ScrollEvent};

fn idle() -> Sample {
    Sample { actionable: true, ..Sample::default() }
}

fn attack(mv: Move, status: i32, frame: u32) -> Sample {
    Sample { attack: Some(mv), status, motion_frame: frame as f32, ..Sample::default() }
}

fn busy(tracker: &mut Tracker, back: &mut Back, frames: usize) {
    for _ in 0..frames {
        tracker.step(Sample::default(), Sample::default(), MappedInputs::NEUTRAL);
        back.record(tracker);
    }
}

fn looks(tracker: &Tracker) -> Vec<Look> {
    let mut looks = vec![Look::HIDDEN; COUNT];
    Renderer::new().draw_with_spec(tracker,
        StripDraw { shown: true, back: None, spots: true, parry: None, history_enabled: true, cells: false, spec: &C },
        |index, look, _| looks[index] = *look);
    looks
}

/// Thirty seconds of busy frames, one column each.
const THIRTY_SECONDS: u32 = 1800;

fn press_frame(frame: u32) -> bool { frame * 16 % 60 < 16 }
fn aim_frame(frame: u32) -> bool { frame % 15 == 5 }
fn mark_frame(frame: u32) -> bool { matches!(frame % 15, 7 | 14) }
fn tag_frame(frame: u32) -> bool { matches!(frame % 15, 3 | 11) }
fn link_frame(frame: u32) -> bool { frame % 15 == 9 }

/// Busy play at the live strip's capacity: every 60 frames hold 16 presses, 4 direction marks, 8 spot marks, 8 grade
/// tags and 4 links, each put into the tracker's own ring on its frame.
fn dense(tracker: &mut Tracker, back: &mut Back, frames: u32) {
    for _ in 0..frames {
        let frame = tracker.frame() + 1;
        let buttons = if press_frame(frame) { 1 + frame % 2 } else { 0 };
        tracker.step(Sample::default(), Sample::default(), MappedInputs { buttons, ..MappedInputs::NEUTRAL });
        if aim_frame(frame) {
            tracker.aims[tracker.aim_head] = Some(Aim { frame, dir: (frame % 8) as u8 });
            tracker.aim_head = (tracker.aim_head + 1) % AIMS;
        }
        if mark_frame(frame) {
            tracker.marks[tracker.mark_head] = Some(Mark { frame, lane: 1, spot: Spot::Sweet });
            tracker.mark_head = (tracker.mark_head + 1) % MARKS;
        }
        if tag_frame(frame) {
            tracker.push_tag(1, Grade::Good);
        }
        if link_frame(frame) {
            tracker.history.rotate_right(1);
            tracker.history[0] = Some(Link {
                verdict: Verdict::True(Some(0)), hit: frame, free: None, actionable: frame - 4, press: frame - 3,
                input: 1, window: None, from: Move::Jab, to: Move::Jab, shown: [Shown::default(); 2],
                variants: [0; 2], owners: [0; 2], spot: None,
            });
        }
        back.record(tracker);
    }
}

/// The frames of `kind` up to `newest`, newest first, at most `keep` of them.
fn newest_first(kind: fn(u32) -> bool, newest: u32, keep: usize) -> Vec<u32> {
    (1..=newest).rev().filter(|frame| kind(*frame)).take(keep).collect()
}

/// What the history holds, newest first: columns, presses, direction marks, spot marks, grade tags and links.
fn kept(back: &Back) -> [Vec<u32>; 6] {
    [
        (0..back.kept).map(|i| back.columns[(back.head + COLUMNS - 1 - i) % COLUMNS].frame).collect(),
        back.presses.newest_first().map(|press| press.frame).collect(),
        back.aims.newest_first().map(|aim| aim.frame).collect(),
        back.marks.newest_first().map(|mark| mark.frame).collect(),
        back.tags.newest_first().map(|tag| tag.frame).collect(),
        back.links.newest_first().map(|link| link.hit).collect(),
    ]
}

#[test]
fn the_history_keeps_thirty_seconds_of_columns_and_no_more() {
    assert_eq!((COLUMNS, PRESSES, NOTES, LINKS), (1800, 480, 240, 120));
    assert_eq!(COLUMNS, 30 * WINDOW);
    assert_eq!(PRESSES, 30 * crate::model::frame_strip::PRESSES);
    const { assert!(NOTES >= 30 * AIMS && NOTES >= 30 * MARKS && NOTES >= 30 * TAGS) };
    assert_eq!(LINKS, 30 * HISTORY);
    let mut tracker = Tracker::new();
    let mut back = Back::new();
    busy(&mut tracker, &mut back, 1900);
    assert_eq!(back.span(), (1900, 1800));
    let mut oldest = tracker;
    let mut boundary = tracker;
    assert_eq!(back.rewind(&mut oldest, 100, back.span().0), Some(1740));
    assert_eq!(oldest.columns().next().unwrap().frame, 101);
    assert_eq!(oldest.columns().last().unwrap().frame, 160);
    assert_eq!(back.rewind(&mut boundary, 160, back.span().0), Some(1740));
    assert_eq!(oldest.columns().collect::<Vec<_>>(), boundary.columns().collect::<Vec<_>>());
    assert!(core::mem::size_of::<Back>() <= 34 * 1024, "{} bytes", core::mem::size_of::<Back>());
}

#[test]
fn the_history_tells_how_many_columns_back_a_view_is() {
    let mut tracker = Tracker::new();
    let mut back = Back::new();
    assert_eq!(back.columns_back(5, back.span().0), 0);
    busy(&mut tracker, &mut back, 1900);
    assert_eq!(back.columns_back(1885, back.span().0), 15);
    assert_eq!(back.columns_back(1900, back.span().0), 0);
    assert_eq!(back.columns_back(100, back.span().0), 1740);
    assert_eq!(back.columns_back(0, back.span().0), 0);
    assert_eq!(back.columns_back(1901, back.span().0), 0);
}

#[test]
fn the_oldest_entries_drop_first_and_in_order() {
    let mut tracker = Tracker::new();
    let mut back = Back::new();
    let mut frames = 0;
    for more in [THIRTY_SECONDS, 1, 59, 600, 1800] {
        dense(&mut tracker, &mut back, more);
        frames += more;
        assert_eq!(back.span(), (frames, THIRTY_SECONDS), "after {frames} frames");
        let expected = [
            newest_first(|_| true, frames, COLUMNS),
            newest_first(press_frame, frames, PRESSES),
            newest_first(aim_frame, frames, NOTES),
            newest_first(mark_frame, frames, NOTES),
            newest_first(tag_frame, frames, NOTES),
            newest_first(link_frame, frames, LINKS),
        ];
        for (index, (have, want)) in kept(&back).iter().zip(&expected).enumerate() {
            assert_eq!(have, want, "ring {index} after {frames} frames");
        }
        // Thirty seconds at this pace fill the press, spot-mark, tag and link rings exactly: nothing of them is
        // dropped before its column is.
        let oldest_column = frames - THIRTY_SECONDS + 1;
        for index in [1, 3, 4, 5] {
            let oldest = expected[index].last().copied().unwrap_or(0);
            assert!((oldest_column..oldest_column + 15).contains(&oldest), "ring {index} after {frames} frames");
        }
    }
}

#[test]
fn thirty_seconds_at_the_live_strips_capacity_keep_every_chip_mark_and_link() {
    let mut tracker = Tracker::new();
    let mut back = Back::new();
    dense(&mut tracker, &mut back, THIRTY_SECONDS);
    for anchor in [60, 75, 900, 1799, 1800] {
        let mut view = tracker;
        assert_eq!(back.rewind(&mut view, anchor, back.span().0), Some(THIRTY_SECONDS - anchor), "view at {anchor}");
        let window = |kind: fn(u32) -> bool, keep: usize| -> Vec<u32> {
            newest_first(kind, anchor, keep).into_iter().filter(|frame| frame + 60 > anchor).collect()
        };
        assert_eq!(view.columns().map(|column| column.frame).collect::<Vec<_>>(), (anchor - 59..=anchor).collect::<Vec<_>>());
        let presses: Vec<u32> = view.presses().map(|press| press.frame).collect();
        assert_eq!((presses.len(), &presses), (16, &window(press_frame, 16)), "presses at {anchor}");
        let aims: Vec<u32> = view.aims().map(|aim| aim.frame).collect();
        assert_eq!((aims.len(), &aims), (4, &window(aim_frame, 4)), "direction marks at {anchor}");
        let marks: Vec<u32> = view.marks().map(|mark| mark.frame).collect();
        assert_eq!((marks.len(), &marks), (8, &window(mark_frame, 8)), "spot marks at {anchor}");
        let tags: Vec<u32> = view.tags().map(|tag| tag.frame).collect();
        assert_eq!((tags.len(), &tags), (8, &window(tag_frame, 8)), "grade tags at {anchor}");
        let links: Vec<u32> = view.history().map(|link| link.hit).collect();
        assert_eq!((links.len(), &links), (4, &window(link_frame, 4)), "links at {anchor}");
    }
}

#[test]
fn rv_scroll_time_after_a_long_idle_matches_the_kept_view() {
    use crate::model::bridge_state::{scroll_stamp, strip_scroll};
    let mut tracker = Tracker::new();
    let mut back = Back::new();
    busy(&mut tracker, &mut back, 90);
    let anchor = back.span().0;
    for _ in 0..18_000 {
        tracker.step(idle(), idle(), MappedInputs::NEUTRAL);
        back.record(&tracker);
    }
    busy(&mut tracker, &mut back, 1);
    let columns = back.columns_back(anchor, back.span().0);
    assert!(columns > 0 && columns <= 32, "quiet columns should freeze, got {columns}");
    let frames = back.rewind(&mut tracker, anchor, back.span().0).unwrap();
    assert_eq!(frames, 18_001);
    let stamp = scroll_stamp(500_000, columns, frames);
    assert_eq!(strip_scroll(stamp, 500_001, 500), (columns, 300_016));
    assert_eq!(strip_scroll(stamp, 500_501, 500), (0, 0));
}

#[test]
fn a_missed_frame_is_caught_up() {
    let mut tracker = Tracker::new();
    let mut back = Back::new();
    busy(&mut tracker, &mut back, 5);
    for buttons in [1, 0, 2] {
        tracker.step(Sample::default(), Sample::default(), MappedInputs { buttons, ..MappedInputs::NEUTRAL });
    }
    back.record(&tracker);
    assert_eq!(back.span(), (8, 8));
    let mut view = tracker;
    assert_eq!(back.rewind(&mut view, 8, back.span().0), Some(0));
    assert_eq!(view.columns().map(|column| column.frame).collect::<Vec<_>>(), (1..=8).collect::<Vec<_>>());
    assert_eq!(view.presses().map(|press| (press.frame, press.button)).collect::<Vec<_>>(),
               [(8, Button::Special), (6, Button::Attack)]);
}

#[test]
fn a_view_of_the_past_draws_what_was_live_then() {
    let mut tracker = Tracker::new();
    let mut back = Back::new();
    busy(&mut tracker, &mut back, 60);
    let a = MappedInputs { buttons: 1, ..MappedInputs::NEUTRAL };
    let up_a = MappedInputs { buttons: 1, lstick_y: 100, ..MappedInputs::NEUTRAL };
    for frame in 1..=26u32 {
        let (p1, input) = match frame {
            1 | 2 | 20 => (idle(), MappedInputs::NEUTRAL),
            3..=6 => (attack(Move::Jab, 0x27, frame - 3), if frame == 3 { a } else { MappedInputs::NEUTRAL }),
            7..=10 => (Sample { stop: true, active: true, ..attack(Move::Jab, 0x27, 4) }, MappedInputs::NEUTRAL),
            11..=19 => (Sample { active: frame == 11, ..attack(Move::Jab, 0x27, frame - 6) }, MappedInputs::NEUTRAL),
            21..=25 => (attack(Move::UpTilt, 0x2b, frame - 21), if frame == 21 { up_a } else { MappedInputs::NEUTRAL }),
            _ => (Sample { stop: true, active: true, ..attack(Move::UpTilt, 0x2b, 5) }, MappedInputs::NEUTRAL),
        };
        let cpu = match frame {
            0..=6 => idle(),
            7..=10 => Sample { stop: true, hitstun: true, reaction: Some(18.0), ..Sample::default() },
            26 => Sample { stop: true, hitstun: true, reaction: Some(30.0), ..Sample::default() },
            f if f < 29 => Sample { hitstun: true, reaction: Some(18.0 - (f - 11) as f32), ..Sample::default() },
            _ => idle(),
        };
        let taken = Taken { hits: [if frame == 26 { Some(Grade::Good) } else { None }, None], earlier: None };
        tracker.step_graded(p1, cpu, input, taken);
        back.record(&tracker);
    }
    assert!(tracker.history().next().is_some());
    let then = tracker;
    let anchor = back.span().0;
    busy(&mut tracker, &mut back, 200);
    assert_eq!(back.rewind(&mut tracker, anchor, back.span().0), Some(200));
    let (expected, actual) = (looks(&then), looks(&tracker));
    for index in (at::RUN..at::WINDOW_BAR)
        .chain(at::READ_VALUE + 1..at::READ_VALUE + 3)
        .chain(at::READ_SUB + 1..at::READ_SUB + 3)
        .chain(at::PILL..COUNT)
    {
        assert_eq!(actual[index], expected[index], "pane {index}");
    }
}

#[test]
fn the_view_stands_still_while_frames_arrive() {
    let mut tracker = Tracker::new();
    let mut back = Back::new();
    busy(&mut tracker, &mut back, 150);
    let (anchor, now) = (100, 150);
    let mut first = tracker;
    assert_eq!(back.rewind(&mut first, anchor, now), Some(50));
    assert_eq!(back.columns_back(anchor, now), 50);
    let columns: Vec<_> = first.columns().collect();
    busy(&mut tracker, &mut back, 30);
    let mut second = tracker;
    assert_eq!(back.rewind(&mut second, anchor, now), Some(50), "measured from the scroll's now, not from live");
    assert_eq!(back.columns_back(anchor, now), 50);
    assert_eq!(second.columns().collect::<Vec<_>>(), columns);
    let mut live = tracker;
    assert_eq!(back.rewind(&mut live, anchor, back.span().0), Some(80));
}

#[test]
fn a_cleared_strip_has_no_past() {
    let mut tracker = Tracker::new();
    let mut back = Back::new();
    busy(&mut tracker, &mut back, 100);
    tracker.clear();
    let mut cleared = tracker;
    assert_eq!(back.rewind(&mut cleared, 60, back.span().0), None);
    busy(&mut tracker, &mut back, 1);
    assert_eq!(back.span(), (1, 1));
    let mut fresh = tracker;
    assert_eq!(back.rewind(&mut fresh, 60, back.span().0), None);
}

#[test]
fn scrollback_review_each_timeline_reset_invalidates_the_published_cursor() {
    let native = include_str!("../runtime/features/input_display.rs");
    for boundary in ["fn session_clear()", "fn fighter_initialised()"] {
        let body = native.split_once(boundary).unwrap().1.split_once("\n}").unwrap().0;
        assert!(body.contains("invalidate_strip()"), "{boundary} must invalidate the shared cursor");
    }
    let invalidate = native.split_once("fn invalidate_strip()").unwrap().1.split_once("\n}").unwrap().0;
    assert!(invalidate.contains("STRIP_REVISION.fetch_add(") && invalidate.contains("SCROLL.clear()"));
    let sample = native.split_once("fn sample_frame(").unwrap().1.split_once("\n}").unwrap().0;
    assert!(sample.contains("APPLIED_REVISION.swap(revision, Ordering::Relaxed) != revision") && sample.contains("clear_live_strip(&mut tracker)"));
    let clear = native.split_once("fn clear_live_strip(").unwrap().1.split_once("\n}").unwrap().0;
    assert!(clear.contains("SCROLL.clear()") && clear.contains("tracker.clear_live_strip("));
    let cursor = Cursor::new();
    let mut tracker = Tracker::new();
    let mut back = Back::new();
    for _ in 0..100 {
        tracker.step(Sample::default(), Sample::default(), MappedInputs::NEUTRAL);
        cursor.record(&mut back, &tracker);
    }
    cursor.publish_selection(ScrollEvent::Opened(Dir::Back), true);
    assert_eq!(anchor(&cursor), 85);
    tracker.clear();
    cursor.clear();
    // Miss enough records to overtake the old timeline's last frame: frame numbers alone cannot detect the reset.
    for _ in 0..105 { tracker.step(Sample::default(), Sample::default(), MappedInputs::NEUTRAL); }
    cursor.record(&mut back, &tracker);
    assert_eq!(back.span(), (60, 60));
    for _ in 0..30 {
        tracker.step(Sample::default(), Sample::default(), MappedInputs::NEUTRAL);
        cursor.record(&mut back, &tracker);
    }
    cursor.publish_selection(ScrollEvent::Held, true);
    assert_eq!(anchor(&cursor), 0, "the former column 85 exists again, but the view stays live");
    cursor.publish_selection(ScrollEvent::Step(Dir::Back), true);
    assert_eq!(anchor(&cursor), 75);
}

/// P1 plays on while R3 is held: each frame a non-quiet sample (a move, then a dash with the stick turning), recorded
/// on the frame step through the shared cursor, and one held poll, as in the runtime.
fn play_while_scrolled(tracker: &mut Tracker, back: &mut Back, cursor: &Cursor, frames: u32) {
    for frame in 0..frames {
        let (p1, input) = if frame % 2 == 0 {
            (attack(Move::Jab, 0x27, frame % 20), MappedInputs::NEUTRAL)
        } else {
            (idle(), MappedInputs { lstick_x: if frame % 4 == 1 { 100 } else { -100 }, ..MappedInputs::NEUTRAL })
        };
        tracker.step(p1, idle(), input);
        cursor.record(back, tracker);
        cursor.publish_selection(ScrollEvent::Held, true);
    }
}

/// What the HUD draws for the cursor's selection: the frames and columns behind, and the view's columns.
fn drawn(back: &Back, tracker: &Tracker, cursor: &Cursor) -> (Option<u32>, u32, Vec<u32>) {
    let mut view = *tracker;
    let (frames, columns) = match cursor.view() {
        Some((now, anchor)) => (back.rewind(&mut view, anchor, now), back.columns_back(anchor, now)),
        None => (None, 0),
    };
    (frames, columns, view.columns().map(|column| column.frame).collect())
}

/// The selected view's newest column, 0 for live.
fn anchor(cursor: &Cursor) -> u32 {
    cursor.view().map_or(0, |(_, anchor)| anchor)
}

#[test]
fn strip_fix_moving_while_scrolled_keeps_the_view_and_its_label() {
    let cursor = Cursor::new();
    let mut tracker = Tracker::new();
    let mut back = Back::new();
    for _ in 0..150 {
        tracker.step(Sample::default(), Sample::default(), MappedInputs::NEUTRAL);
        cursor.record(&mut back, &tracker);
    }
    cursor.publish_selection(ScrollEvent::Opened(Dir::Back), true);
    let opened = drawn(&back, &tracker, &cursor);
    assert_eq!((opened.0, opened.1), (Some(15), 15));
    assert_eq!(opened.2, (76..=135).collect::<Vec<_>>());
    play_while_scrolled(&mut tracker, &mut back, &cursor, 120);
    assert_eq!(back.span().0, 270, "the history kept recording while scrolled");
    assert_eq!(drawn(&back, &tracker, &cursor), opened, "no D-pad step: the view and its label stay");
}

#[test]
fn strip_fix_a_scroll_held_past_the_history_counts_from_live_again() {
    let cursor = Cursor::new();
    let mut tracker = Tracker::new();
    let mut back = Back::new();
    for _ in 0..150 {
        tracker.step(Sample::default(), Sample::default(), MappedInputs::NEUTRAL);
        cursor.record(&mut back, &tracker);
    }
    cursor.publish_selection(ScrollEvent::Opened(Dir::Back), true);
    play_while_scrolled(&mut tracker, &mut back, &cursor, 1700);
    let held = drawn(&back, &tracker, &cursor);
    assert_eq!((held.0, held.1, held.2.first().copied()), (Some(15), 15, Some(76)));
    // The history drops the window of the scroll's now: the oldest window, measured from live.
    play_while_scrolled(&mut tracker, &mut back, &cursor, 100);
    let oldest = drawn(&back, &tracker, &cursor);
    assert_eq!((oldest.0, oldest.1), (Some(1740), 1740));
    assert_eq!(oldest.2, (151..=210).collect::<Vec<_>>());
    cursor.publish_selection(ScrollEvent::Step(Dir::Forward), true);
    let forward = drawn(&back, &tracker, &cursor);
    assert_eq!((forward.0, forward.1), (Some(1725), 1725));
    // A count that goes back is another timeline: the view is gone.
    tracker.clear();
    for _ in 0..10 { tracker.step(Sample::default(), Sample::default(), MappedInputs::NEUTRAL); }
    cursor.record(&mut back, &tracker);
    assert_eq!((back.span().0, cursor.view()), (10, None));
}

#[test]
fn strip_fix_steps_count_from_the_scrolls_own_now() {
    let cursor = Cursor::new();
    let mut tracker = Tracker::new();
    let mut back = Back::new();
    for _ in 0..150 {
        tracker.step(Sample::default(), Sample::default(), MappedInputs::NEUTRAL);
        cursor.record(&mut back, &tracker);
    }
    cursor.publish_selection(ScrollEvent::Opened(Dir::Back), true);
    play_while_scrolled(&mut tracker, &mut back, &cursor, 100);
    cursor.publish_selection(ScrollEvent::Step(Dir::Back), true);
    let two = drawn(&back, &tracker, &cursor);
    assert_eq!((two.0, two.1), (Some(30), 30), "two steps back are 30 columns, however long P1 moved");
    assert_eq!(two.2, (61..=120).collect::<Vec<_>>());
    play_while_scrolled(&mut tracker, &mut back, &cursor, 40);
    cursor.publish_selection(ScrollEvent::Step(Dir::Forward), true);
    let one = drawn(&back, &tracker, &cursor);
    assert_eq!((one.0, one.1), (Some(15), 15));
    assert_eq!(one.2, (76..=135).collect::<Vec<_>>());
    cursor.publish_selection(ScrollEvent::Step(Dir::Forward), true);
    assert_eq!(drawn(&back, &tracker, &cursor).0, None, "forward past the scroll's now is live");
    cursor.publish_selection(ScrollEvent::Step(Dir::Back), true);
    cursor.publish_selection(ScrollEvent::Closed, false);
    assert_eq!(drawn(&back, &tracker, &cursor).0, None, "release is live");
}

/// Columns 1 to `columns`, recorded through the cursor with the scroll closed.
fn recorded(columns: u32) -> (Cursor, Tracker, Back) {
    let (cursor, mut tracker, mut back) = (Cursor::new(), Tracker::new(), Back::new());
    for _ in 0..columns {
        tracker.step(Sample::default(), Sample::default(), MappedInputs::NEUTRAL);
        cursor.record(&mut back, &tracker);
    }
    (cursor, tracker, back)
}

#[test]
fn strip_fix_a_view_pushed_out_of_the_history_clamps_and_counts_from_its_now() {
    let (cursor, mut tracker, mut back) = recorded(150);
    cursor.publish_selection(ScrollEvent::Opened(Dir::Back), true);
    for _ in 0..5 { cursor.publish_selection(ScrollEvent::Step(Dir::Back), true); }
    assert_eq!(cursor.view(), Some((150, 60)));
    // Play pushes columns 1 to 50 out: the view clamps to the oldest kept window, still counted from the scroll's now.
    play_while_scrolled(&mut tracker, &mut back, &cursor, 1700);
    let clamped = drawn(&back, &tracker, &cursor);
    assert_eq!((clamped.0, clamped.1), (Some(40), 40));
    assert_eq!(clamped.2, (51..=110).collect::<Vec<_>>());
    play_while_scrolled(&mut tracker, &mut back, &cursor, 39);
    let last = drawn(&back, &tracker, &cursor);
    assert_eq!((last.0, last.1), (Some(1), 1), "the last view older than the scroll's now");
    assert_eq!(last.2, (90..=149).collect::<Vec<_>>());
    // No window older than the scroll's now is kept: it counts from live, the view the oldest kept window.
    play_while_scrolled(&mut tracker, &mut back, &cursor, 1);
    assert_eq!(back.span(), (1890, 1800));
    let rebased = drawn(&back, &tracker, &cursor);
    assert_eq!((rebased.0, rebased.1), (Some(1740), 1740));
    assert_eq!(rebased.2, (91..=150).collect::<Vec<_>>());
    cursor.publish_selection(ScrollEvent::Step(Dir::Back), true);
    assert_eq!(cursor.view(), Some((1890, 150)));
    assert_eq!(drawn(&back, &tracker, &cursor), rebased);
}

#[test]
fn strip_fix_forward_steps_stop_at_the_scrolls_now_while_play_continues() {
    let (cursor, mut tracker, mut back) = recorded(150);
    cursor.publish_selection(ScrollEvent::Opened(Dir::Back), true);
    for _ in 0..3 { cursor.publish_selection(ScrollEvent::Step(Dir::Back), true); }
    for newest in [105, 120, 135] {
        play_while_scrolled(&mut tracker, &mut back, &cursor, 200);
        cursor.publish_selection(ScrollEvent::Step(Dir::Forward), true);
        let view = drawn(&back, &tracker, &cursor);
        assert_eq!((view.0, view.1), (Some(150 - newest), 150 - newest));
        assert_eq!(view.2, (newest - 59..=newest).collect::<Vec<_>>(), "no column recorded after the scroll opened");
    }
    // The step past the scroll's now is live, as before; the next step back opens a new now there.
    cursor.publish_selection(ScrollEvent::Step(Dir::Forward), true);
    assert_eq!(drawn(&back, &tracker, &cursor), (None, 0, (691..=750).collect()));
    cursor.publish_selection(ScrollEvent::Step(Dir::Back), true);
    assert_eq!(cursor.view(), Some((750, 735)));
    assert_eq!(drawn(&back, &tracker, &cursor).1, 15);
}

#[test]
fn strip_fix_releasing_r3_after_a_long_scroll_returns_to_live() {
    let (cursor, mut tracker, mut back) = recorded(150);
    cursor.publish_selection(ScrollEvent::Opened(Dir::Back), true);
    // Past the 65,535 columns the cursor word counts behind the scroll's now.
    play_while_scrolled(&mut tracker, &mut back, &cursor, 66_000);
    let held = drawn(&back, &tracker, &cursor);
    assert_eq!((held.0, held.1), (Some(1740), 1740));
    assert_eq!(held.2, (64_351..=64_410).collect::<Vec<_>>());
    cursor.publish_selection(ScrollEvent::Step(Dir::Forward), true);
    assert_eq!(drawn(&back, &tracker, &cursor).1, 1725);
    cursor.publish_selection(ScrollEvent::Closed, false);
    assert_eq!(cursor.view(), None);
    assert_eq!(drawn(&back, &tracker, &cursor), (None, 0, (66_091..=66_150).collect()));
    play_while_scrolled(&mut tracker, &mut back, &cursor, 10);
    cursor.publish_selection(ScrollEvent::Opened(Dir::Back), true);
    assert_eq!(cursor.view(), Some((66_160, 66_145)));
    assert_eq!(drawn(&back, &tracker, &cursor).1, 15);
}
}
