//! SPEC-input-07 §7: what the bar shows, and the strip's write-on-change rule.

lib_unit_tests! {
use super::*;
use crate::model::combo::{Aim, Combo, Event, Helper, Settings};
use crate::model::drill::{Advance, Stepped};
use crate::model::frame_strip::Move;
use crate::model::panes::strip_layout::C;

fn reference() -> Combo {
    let link = LinkRec::presses(
        Move::Jab,
        Move::UpTilt,
        Verdict::True(Some(-3)),
        Some((0, 4)),
        &[Event::press(Button::Attack, Aim::Up, 1)],
    );
    Combo::from_links([link, LinkRec { from: Move::UpTilt, ..link }]).unwrap()
}

fn helper(on: bool, target: bool) -> Helper {
    let mut h = Helper::new();
    if target {
        h.set_target(Some(reference()));
    }
    // The settings the bar reads come with each step; a fresh tracker step leaves everything else as it is.
    h.step(&crate::model::frame_strip::Tracker::new(), Settings { on, ..Settings::factory() });
    h
}

fn draw(r: &mut Renderer, h: &Helper, shown: bool) -> Vec<(usize, Look)> {
    let mut writes = Vec::new();
    r.draw(h, &Text::new("Jab loop"), None, shown, (&C, false), |i, look, _| writes.push((i, *look)));
    writes
}

fn the_bar_is_hidden_without_the_strip_the_helper_or_a_target() {
    for (on, target, strip) in [(false, true, true), (true, false, true), (true, true, false)] {
        let mut r = Renderer::new();
        let writes = draw(&mut r, &helper(on, target), strip);
        assert_eq!(writes.len(), 1, "only the container");
        assert!(!writes[0].1.visible);
        assert!(draw(&mut r, &helper(on, target), strip).is_empty(), "and only once");
    }
}

fn shown_it_writes_every_pane_once_and_then_only_changes() {
    let mut r = Renderer::new();
    let h = helper(true, true);
    let writes = draw(&mut r, &h, true);
    assert_eq!(writes.len(), COUNT);
    let at = |i: usize| writes.iter().find(|(j, _)| *j == i).unwrap().1;
    assert!(at(at::CONTAINER).visible);
    assert_eq!(at(at::HEADER).text, Text::new("Jab loop"));
    assert_eq!(at(at::RESULT).text, Text::new("ready: 2 links"));
    assert_eq!(at(at::TITLE).text, Text::new("1 Jab>Up tilt"));
    assert_eq!(at(at::VERDICT).text, Text::new("TRUE -3"), "the recorded verdict, before an attempt");
    assert!(!at(at::TITLE + 2).visible, "a two-link combo uses two cells");
    assert!(!at(at::PILL).visible && !at(at::YOURS).visible);
    // The recorded press is one frame to the right of the window start (0..=4).
    let window = at(at::WINDOW);
    assert_eq!(at(at::RECORDED).x - (window.x - window.w / 2.0), 6.0);
    assert_eq!(window.w, 30.0);
    assert!(draw(&mut r, &h, true).is_empty(), "nothing changed");
    r.invalidate();
    assert_eq!(draw(&mut r, &h, true).len(), COUNT);
}

fn texts_name_verdicts_marks_results_and_reasons() {
    assert_eq!(verdict_text(Verdict::True(Some(-2))), Text::new("TRUE -2"));
    assert_eq!(verdict_text(Verdict::True(None)), Text::new("TRUE"));
    assert_eq!(verdict_text(Verdict::Drop(1)), Text::new("DROP +1"));
    assert_eq!(mark_text(Mark::At(1), "Jump", 1).0, Text::new("on time"));
    assert_eq!(mark_text(Mark::At(2), "Jump", 1), (Text::new("Jump 2f late"), WARN));
    assert_eq!(mark_text(Mark::At(-3), "Attack", 0).0, Text::new("Attack 3f early"));
    assert_eq!(mark_text(Mark::Missing, "Jump", 2), (Text::new("Jump missing"), BAD));
    let s = |outcome, true_links, clean, fault| Summary { outcome, graded: 4, true_links, total: 4, clean, fault };
    assert_eq!(result_text(&s(Outcome::Completed, 4, true, None)), Text::new("clean, 4 of 4"));
    assert_eq!(result_text(&s(Outcome::Completed, 3, false, None)), Text::new("3 of 4 true"));
    assert_eq!(result_text(&s(Outcome::Stopped, 2, false, None)), Text::new("stopped: 2 of 4"));
    assert_eq!(reason_text(&s(Outcome::Completed, 3, false, Some((2, Reason::Drop(1))))), Text::new("L3 DROP +1"));
    assert_eq!(reason_text(&s(Outcome::Completed, 3, false, Some((0, Reason::Off(Button::Jump, -2))))), Text::new("L1 Jump 2f early"));
    assert_eq!(reason_text(&s(Outcome::Completed, 3, false, Some((1, Reason::WrongMove(Move::Aerial))))), Text::new("L2 wrong move: Aerial"));
    use crate::model::spots::Spot;
    assert_eq!(reason_text(&s(Outcome::Completed, 2, false, Some((0, Reason::WrongSpot(Some(Spot::Sour), Spot::Sweet))))), Text::new("L1 Sour, saved Sweet"));
    assert_eq!(reason_text(&s(Outcome::Completed, 2, false, Some((1, Reason::WrongSpot(None, Spot::Late))))), Text::new("L2 no spot, saved Late"));
}

#[test]
fn directional_faults_use_input_step_labels() {
    let s = |fault| Summary { outcome: Outcome::Completed, graded: 2, true_links: 1, total: 2, clean: false, fault: Some(fault) };
    assert_eq!(reason_mode(&s((1, Reason::MissingAim(2))), true), Text::new("S2 2nd direction missing"));
    assert_eq!(reason_mode(&s((0, Reason::WrongAim(1))), true), Text::new("S1 1st direction wrong"));
    assert_eq!(reason_mode(&s((1, Reason::ExtraAim(2))), true), Text::new("S2 extra 2nd direction"));
}

// ---- the sequence bar (mockup `r8-sequence-bar`, Q8 A) ---------------------------------------------------------------

fn clean() -> Summary {
    Summary { outcome: Outcome::Completed, graded: 2, true_links: 2, total: 2, clean: true, fault: None }
}

fn view(at: usize, last: Option<Stepped>, last_name: &str) -> SeqView {
    let mut chips = [Text::EMPTY; CHIPS];
    chips[0] = Text::new("Ryu BnB");
    chips[1] = Text::new("Nair loop combo");
    SeqView {
        name: Text::new("Corner to kill"),
        at,
        steps: 2,
        streak: 4,
        best: 9,
        first: 0,
        chips,
        last,
        last_name: Text::new(last_name),
    }
}

fn draw_seq(h: &Helper, seq: &SeqView) -> Vec<Look> {
    let mut looks = vec![Look::HIDDEN; COUNT];
    Renderer::new().draw(h, &Text::new("Nair loop combo"), Some(seq), true, (&C, false), |i, look, _| looks[i] = *look);
    looks
}

fn a_drilled_sequence_draws_the_corner_card_and_helper_cells() {
    let mut h = helper(true, true);
    h.continue_with(reference());
    let next = Stepped { step: 0, summary: clean(), advance: Advance::Next(1) };
    let looks = draw_seq(&h, &view(1, Some(next), "Ryu BnB"));
    let text = |i: usize| {
        assert!(looks[i].visible, "pane {i} is shown");
        looks[i].text
    };
    assert!(!looks[at::BACKDROP].visible, "the single-combo plate is hidden");
    assert_eq!(C.card.bounds(true), [804.0, 10.0, 288.0, 196.0]);
    assert!(looks[at::SEQ_BACKDROP].x > 648.0 && looks[at::SEQ_PILL].visible);
    assert_eq!(looks[at::SEQ_PILL].color, SEQ_PILL_COLOR);
    assert_eq!(text(at::SEQ_PILL_TEXT), Text::new("SEQUENCE"));
    assert_eq!(text(at::SEQ_NAME), Text::new("Corner to kill"));
    assert_eq!(text(at::SEQ_STEP), Text::new("2 of 2"));
    assert_eq!(text(at::SEQ_LINKS), Text::new("2 links"));
    assert_eq!(text(at::SEQ_TOLERANCE), Text::new("±1f"));
    assert_eq!((text(at::SEQ_STREAK), looks[at::SEQ_STREAK].color), (Text::new("streak 4"), GOOD));
    assert_eq!((text(at::SEQ_BEST), looks[at::SEQ_BEST].color), (Text::new("· best 9"), GOOD));
    // Combo 1 is done (green, with the drawn check), and combo 2 is stacked beneath it.
    assert_eq!((text(at::SEQ_CHIP_TEXT), looks[at::SEQ_CHIP_EDGE].color), (Text::new("1  Ryu BnB"), GOOD));
    assert!(looks[at::SEQ_CHECK_SHORT].visible && looks[at::SEQ_CHECK_LONG].visible);
    assert_eq!((text(at::SEQ_CHIP_TEXT + 1), looks[at::SEQ_CHIP_EDGE + 1].color), (Text::new("2  Nair loop combo"), TEXT));
    assert!(!looks[at::SEQ_CHECK_SHORT + 1].visible && !looks[at::SEQ_CHIP_EDGE + 2].visible);
    assert_eq!(looks[at::SEQ_CHIP_EDGE].y - looks[at::SEQ_CHIP_EDGE + 1].y, 26.0);
    assert_eq!(text(at::SEQ_LANDED), Text::new("Ryu BnB landed"));
    assert_eq!(text(at::RESULT), Text::new("ready: 2 links"));
    assert_eq!(looks[at::SEQ_LANDED].y, looks[at::RESULT].y, "short captions share a row");
    assert!(looks[at::SEQ_LANDED].x < looks[at::RESULT].x);
    assert_eq!((C.card.top - looks[at::RESULT].y, C.card.top - looks[at::SEQ_STREAK].y), (160.0, 184.0));
    assert_eq!((C.card.top - looks[at::SEQ_NAME].y, C.card.top - looks[at::SEQ_CHIP_EDGE].y), (47.0, 73.0));
    // The cells stay below the central strip at full width.
    assert_eq!(text(at::TITLE), Text::new("1 Jab>Up tilt"));
    assert_eq!(looks[at::CELL].w, 309.0);
    assert_eq!(looks[at::CELL].y, C.strip.band_top(false) - 32.0);
    assert!(!looks[at::HEADER].visible && !looks[at::STREAK].visible && !looks[at::PILL].visible);
}

fn after_a_drop_the_bar_names_it_and_restarts_at_combo_one() {
    let mut h = helper(true, true);
    h.restart_with(Some(reference()));
    let fault = Summary { clean: false, fault: Some((1, Reason::Off(Button::Attack, 3))), ..clean() };
    let dropped = Stepped { step: 1, summary: fault, advance: Advance::Dropped };
    let mut seq = view(0, Some(dropped), "Nair loop combo");
    seq.streak = 0;
    let looks = draw_seq(&h, &seq);
    assert_eq!((looks[at::SEQ_LANDED].text, looks[at::SEQ_LANDED].color), (Text::new("Nair loop combo dropped"), BAD));
    assert_eq!((looks[at::REASON].text, looks[at::REASON].color), (Text::new("L2 Attack 3f late"), WARN));
    assert_eq!(looks[at::SEQ_STEP].text, Text::new("restart 1/2"));
    assert!(!looks[at::RESULT].visible);
    let row = |i: usize| C.card.top - looks[i].y;
    assert_eq!((row(at::SEQ_LANDED), row(at::REASON), row(at::SEQ_STREAK)), (146.0, 165.0, 184.0), "three status rows, 19 apart");
    let order = [at::BACKDROP, at::SEQ_BACKDROP, at::RESULT, at::REASON, at::SEQ_PILL];
    assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "status text is drawn over both plates");
    assert_eq!(looks[at::SEQ_CHIP_EDGE].color, TEXT, "combo 1 is current again");
    assert_eq!(looks[at::SEQ_CHIP_EDGE + 1].color, BAD, "the dropped combo");
    assert_eq!((looks[at::SEQ_STREAK].text, looks[at::SEQ_BEST].text), (Text::new("streak 0"), Text::new("· best 9")));
    let gap = Summary { outcome: Outcome::Stopped, graded: 0, true_links: 0, clean: false, fault: None, ..clean() };
    seq.last = Some(Stepped { step: 1, summary: gap, advance: Advance::Dropped });
    assert_eq!(draw_seq(&h, &seq)[at::REASON].text, Text::new("the exchange ended"));
}

fn the_current_combo_is_always_in_a_window_of_three() {
    assert_eq!(CHIPS, 3);
    assert_eq!(SeqView::first_chip(0, 6), 0);
    assert_eq!(SeqView::first_chip(2, 6), 1);
    assert_eq!(SeqView::first_chip(5, 6), 3);
    for total in 1..=16 {
        for current in 0..total {
            let first = SeqView::first_chip(current, total);
            assert!((first..first + CHIPS).contains(&current));
        }
    }
}

fn the_same_content_can_be_placed_in_a_second_layout() {
    use crate::model::panes::{IDX_CB, cb, strip_pane_spec};
    let mut h = helper(true, true);
    h.continue_with(reference());
    let next = Stepped { step: 0, summary: clean(), advance: Advance::Next(1) };
    let seq = view(1, Some(next), "Ryu BnB");
    let mut second = C;
    second.card.left -= 50.0;
    second.card.top -= 12.0;
    second.strip.base_height += 20.0;
    second.strip.width -= 40.0;
    second.card.text_height -= 4.0;
    for seq in [None, Some(&seq)] {
        let card = if seq.is_some() { at::SEQ_BACKDROP } else { at::BACKDROP };
        let draw = |spec: &LayoutSpec| {
            let mut looks = vec![Look::HIDDEN; COUNT];
            Renderer::new().draw(&h, &Text::new("Jab"), seq, true, (spec, false), |i, look, _| looks[i] = *look);
            for i in [at::CELL, card] {
                let pane = strip_pane_spec(spec, IDX_CB + i);
                let look = looks[i];
                assert_eq!((pane.x, pane.y, pane.w), (look.x, look.y, look.w));
            }
            let half_width = spec.strip.width / 2.0;
            for (n, cell) in looks[at::CELL..at::CELL + cb::CELLS].iter().enumerate() {
                let pane = strip_pane_spec(spec, IDX_CB + at::CELL + n);
                assert!(pane.x.abs() + pane.w / 2.0 <= half_width);
                if cell.visible {
                    assert!(cell.x.abs() + cell.w / 2.0 <= half_width);
                }
            }
            for i in [at::TITLE, at::VERDICT, at::OFFSET] {
                let pane = strip_pane_spec(spec, IDX_CB + i);
                assert_eq!(pane.h, spec.card.text_height);
            }
            looks
        };
        let (c, alternative) = (draw(&C), draw(&second));
        assert_ne!(c[at::CELL].y, alternative[at::CELL].y);
        assert_ne!(c[at::CELL].w, alternative[at::CELL].w);
        assert_ne!((c[card].x, c[card].y), (alternative[card].x, alternative[card].y));
        for (a, b) in c.iter().zip(alternative) {
            assert_eq!((a.visible, a.text, a.color), (b.visible, b.text, b.color));
        }
    }
    // A future layout can keep history and the link cells visible together.
    use crate::model::{frame_strip::Tracker, frame_strip_plan as strip_plan};
    second.keep_drill_history = true;
    let mut rule = strip_plan::Look::HIDDEN;
    let (_, history) = strip_plan::Renderer::new().draw_with_spec(
        &Tracker::new(), strip_plan::StripDraw { shown: true, back: None, spots: false, parry: None, history_enabled: true, cells: true, spec: &second },
        |i, look, _| {
            if i == strip_plan::at::SEPARATOR + 1 {
                rule = *look;
            }
        },
    );
    let half_width = second.strip.width / 2.0;
    assert!(history && rule.visible && rule.x.abs() + rule.w / 2.0 <= half_width);
    Renderer::new().draw(
        &h, &Text::new("Jab"), None, true, (&second, history),
        |i, look, _| {
            if i == at::CELL {
                assert!(look.visible && look.x.abs() + look.w / 2.0 <= half_width);
                assert!(look.y < rule.y);
            }
        },
    );
}

/// rc.9: this module's cases in one table. Each case runs on its own thread, as the test harness ran it.
#[test]
fn case_table() {
    crate::test_table::run(&[
        ("the_bar_is_hidden_without_the_strip_the_helper_or_a_target", the_bar_is_hidden_without_the_strip_the_helper_or_a_target as fn()),
        ("shown_it_writes_every_pane_once_and_then_only_changes", shown_it_writes_every_pane_once_and_then_only_changes as fn()),
        ("texts_name_verdicts_marks_results_and_reasons", texts_name_verdicts_marks_results_and_reasons as fn()),
        ("a_drilled_sequence_draws_the_corner_card_and_helper_cells", a_drilled_sequence_draws_the_corner_card_and_helper_cells as fn()),
        ("after_a_drop_the_bar_names_it_and_restarts_at_combo_one", after_a_drop_the_bar_names_it_and_restarts_at_combo_one as fn()),
        ("the_current_combo_is_always_in_a_window_of_three", the_current_combo_is_always_in_a_window_of_three as fn()),
        ("the_same_content_can_be_placed_in_a_second_layout", the_same_content_can_be_placed_in_a_second_layout as fn()),
    ]);
}
}
