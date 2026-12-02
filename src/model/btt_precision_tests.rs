lib_unit_tests! {
use super::*;

const BODY: Part = Part { object: 1, part: 0 };
const NEXT_PART: Part = Part { object: 1, part: 1 };
const ARTICLE: Part = Part {
    object: 0x1000_0010,
    part: 0,
};

fn wrong(part: Part) -> WrongContact {
    WrongContact { part, interval: 0 }
}

fn issuer(execution: u32, frame: f32, stopped: bool) -> IssuerClock {
    IssuerClock { execution, frame, stopped }
}

fn observe(play: &mut Attempt, tick: u32, complete: bool, parts: &[Part]) {
    let active: Vec<_> = parts.iter().map(|&part| ObservedPart {
        part, clock: Some(issuer(1, tick as f32, false)),
    }).collect();
    play.observe_frame(tick, tick, complete, &active);
}

fn rules() -> [NumberedRule; 3] {
    [2, 6, 300].map(|number| NumberedRule {
        key: TraceKey {
            kind: 0,
            motion: 1,
            slot: 0,
            part: 0,
            line: u64::from(number),
            ordinal: 0,
        },
        number,
    })
}

fn attempt(mask: u32) -> Attempt {
    let mut play = Attempt::new(4);
    play.start(0, false, mask, 0, |_| unreachable!());
    play
}

#[test]
fn correct_contact_wins_without_wrong_even_when_other_parts_overlap() {
    let mut play = attempt(0b11);
    observe(&mut play, 1, true, &[BODY, ARTICLE]);
    assert_eq!(
        play.contact(0, true, [wrong(BODY), wrong(ARTICLE)]),
        Verdict::Valid
    );
    assert_eq!(play.contact(0, true, [wrong(BODY)]), Verdict::None);
    assert_eq!(play.summary(), Summary { valid: 1, wrong: 0 });
    assert!(!play.flashing(0));
}

#[test]
fn same_part_reissue_and_separation_without_clear_cannot_rearm() {
    let mut play = attempt(1);
    observe(&mut play, 1, true, &[BODY, BODY]);
    assert_eq!(
        play.contact(0, false, [wrong(BODY), wrong(BODY)]),
        Verdict::Wrong
    );
    observe(&mut play, 2, true, &[BODY]);
    assert_eq!(play.contact(0, false, []), Verdict::None);
    observe(&mut play, 3, true, &[BODY]);
    assert_eq!(play.contact(0, false, [wrong(BODY)]), Verdict::None);
    assert_eq!(play.summary().wrong, 1);
}

#[test]
fn absence_in_incomplete_samples_cannot_rearm_or_decide_wrong() {
    let mut play = attempt(0b11);
    observe(&mut play, 1, true, &[BODY]);
    assert_eq!(play.contact(0, false, [wrong(BODY)]), Verdict::Wrong);
    observe(&mut play, 2, false, &[]);
    assert_eq!(play.contact(1, false, [wrong(ARTICLE)]), Verdict::None);
    assert_eq!(play.contact(1, true, []), Verdict::Valid);
    observe(&mut play, 3, true, &[BODY]);
    assert_eq!(play.contact(0, false, [wrong(BODY)]), Verdict::None);
    assert_eq!(play.summary(), Summary { valid: 1, wrong: 1 });
}

#[test]
fn detached_part_and_fresh_parts_rearm_independently() {
    let mut play = attempt(1);
    observe(&mut play, 1, true, &[BODY]);
    assert_eq!(play.contact(0, false, [wrong(BODY)]), Verdict::Wrong);
    observe(&mut play, 2, true, &[NEXT_PART, ARTICLE]);
    assert_eq!(
        play.contact(0, false, [wrong(NEXT_PART), wrong(ARTICLE)]),
        Verdict::Wrong
    );
    observe(&mut play, 3, true, &[BODY, NEXT_PART, ARTICLE]);
    assert_eq!(
        play.contact(0, false, [wrong(BODY), wrong(ARTICLE)]),
        Verdict::Wrong
    );
    assert_eq!(play.summary().wrong, 4);
}

#[test]
fn rehit_uses_the_overlapping_slots_interval_and_each_targets_last_contact() {
    let mut play = attempt(0b11);
    let mut frame = ScoringFrame::new(4);
    let pass = |frame: &mut ScoringFrame, play: &mut Attempt, tick, motion, contacts: &[(usize, u16)]| {
        frame.begin();
        for &(target, interval) in contacts {
            let slot = frame.track(ARTICLE, issuer(9, motion, false), interval);
            frame.overlap(target, slot, ARTICLE.object, 1.0, false);
        }
        frame.observe(play, tick, tick, true);
        [frame.resolve(play, 0).1, frame.resolve(play, 1).1]
    };
    assert_eq!(pass(&mut frame, &mut play, 1, 10.0, &[(0, 6), (0, 3)]), [Verdict::Wrong, Verdict::None]);
    assert_eq!(pass(&mut frame, &mut play, 2, 11.0, &[(0, 3), (1, 3)]), [Verdict::None, Verdict::Wrong]);
    // An overwritten slot in the same part still uses the previous contact.
    assert_eq!(pass(&mut frame, &mut play, 3, 12.75, &[(0, 3), (1, 3)]), [Verdict::None; 2]);
    assert_eq!(pass(&mut frame, &mut play, 4, 13.0, &[(0, 6), (1, 3)]), [Verdict::None; 2]);
    assert_eq!(pass(&mut frame, &mut play, 5, 13.25, &[(0, 3), (1, 3)]), [Verdict::Wrong, Verdict::None]);
    assert_eq!(pass(&mut frame, &mut play, 6, 14.0, &[(0, 3), (1, 3)]), [Verdict::None, Verdict::Wrong]);
    assert_eq!(pass(&mut frame, &mut play, 7, 17.0, &[(0, 0), (1, 0)]), [Verdict::None; 2]);
    assert_eq!(play.summary().wrong, 4);
}

#[test]
fn rehit_requires_progress_through_complete_samples_and_a_live_motion() {
    let mut play = attempt(1);
    let mut frame = ScoringFrame::new(4);
    let pass = |frame: &mut ScoringFrame, play: &mut Attempt, tick, serial, motion, stopped, complete, execution| {
        frame.begin();
        let slot = frame.track(BODY, issuer(execution, motion, stopped), 3);
        frame.overlap(0, slot, BODY.object, 1.0, false);
        frame.observe(play, tick, serial, complete);
        frame.resolve(play, 0).1
    };
    assert_eq!(pass(&mut frame, &mut play, 1, 10, 1.0, false, true, 7), Verdict::Wrong);
    assert_eq!(pass(&mut frame, &mut play, 2, 11, 2.0, false, true, 7), Verdict::None);
    assert_eq!(pass(&mut frame, &mut play, 3, 12, 2.0, true, true, 7), Verdict::None);
    assert_eq!(pass(&mut frame, &mut play, 4, 13, 4.0, true, true, 7), Verdict::None);
    assert_eq!(pass(&mut frame, &mut play, 5, 14, 4.0, false, true, 7), Verdict::None);
    assert_eq!(pass(&mut frame, &mut play, 6, 15, 6.0, false, false, 7), Verdict::None);
    assert_eq!(pass(&mut frame, &mut play, 7, 16, 8.0, false, true, 7), Verdict::None);
    assert_eq!(pass(&mut frame, &mut play, 8, 17, 11.0, false, true, 7), Verdict::Wrong);
    assert_eq!(pass(&mut frame, &mut play, 9, 19, 20.0, false, true, 7), Verdict::None);
    assert_eq!(pass(&mut frame, &mut play, 10, 20, 0.0, false, true, 8), Verdict::None);
    assert_eq!(pass(&mut frame, &mut play, 11, 21, 0.0, false, true, 8), Verdict::None);
    assert_eq!(pass(&mut frame, &mut play, 12, 22, 3.0, false, true, 8), Verdict::Wrong);
    assert_eq!(pass(&mut frame, &mut play, 13, 23, 1.0, false, true, 8), Verdict::None);
}

#[test]
fn flash_is_per_target_and_expires_across_tick_wrap() {
    let mut play = attempt(0b11);
    let start = u32::MAX - 1;
    observe(&mut play, start, true, &[BODY]);
    assert_eq!(play.contact(0, false, [wrong(BODY)]), Verdict::Wrong);
    assert!(play.flashing(0));
    assert!(!play.flashing(1));
    observe(&mut play, start.wrapping_add(1), true, &[BODY]);
    assert_eq!(play.contact(1, false, [wrong(BODY)]), Verdict::Wrong);
    observe(&mut play, start.wrapping_add(FLASH_TICKS), true, &[BODY]);
    assert!(!play.flashing(0));
    assert!(play.flashing(1));
    play.retry();
    assert!(!play.flashing(1));
}

#[test]
fn accuracy_ignores_whiffs_rounds_and_resets_for_retry() {
    let mut play = attempt(0b111);
    observe(&mut play, 1, true, &[BODY]);
    assert_eq!(play.contact(0, false, []), Verdict::None);
    assert_eq!(play.summary().percent(), None);
    assert_eq!(play.contact(3, true, [wrong(BODY)]), Verdict::None);
    assert_eq!(play.contact(0, false, [wrong(BODY)]), Verdict::Wrong);
    assert_eq!(play.contact(0, true, []), Verdict::Valid);
    assert_eq!(play.contact(1, true, []), Verdict::Valid);
    assert_eq!(play.summary().percent(), Some(67));
    assert_eq!(play.contact(2, true, []), Verdict::Valid);
    assert_eq!(play.summary().percent(), Some(75));
    play.retry();
    assert_eq!(play.summary().percent(), None);
    observe(&mut play, 2, true, &[BODY]);
    assert_eq!(play.contact(0, false, [wrong(BODY)]), Verdict::Wrong);
}

#[test]
fn seeded_deal_is_stable_keeps_original_numbers_and_skips_hazards() {
    let mut play = Attempt::new(4);
    let rules = rules();
    let mask = 0b1111_1101;
    play.start(0, true, mask, rules.len(), |i| rules[i]);
    let dealt = core::array::from_fn::<_, 8, _>(|i| play.requirement(i));
    let signature = play.assignment_signature();
    assert_ne!(signature, 0);
    assert_eq!(dealt[1], None);
    assert!(dealt.iter().flatten().all(|rule| rules.contains(rule)));
    assert!(dealt.iter().flatten().any(|rule| rule.number == 300));
    play.retry();
    assert_eq!(signature, play.assignment_signature());
    assert_eq!(dealt, core::array::from_fn(|i| play.requirement(i)));
    play.start(0, true, mask, rules.len(), |i| rules[i]);
    assert_eq!(signature, play.assignment_signature());
    assert_eq!(dealt, core::array::from_fn(|i| play.requirement(i)));
    play.start(1, true, mask, rules.len(), |i| rules[i]);
    assert_ne!(signature, play.assignment_signature());
}

#[test]
fn no_random_means_any_approved_and_single_rule_keeps_its_number() {
    let mut play = Attempt::new(4);
    let [first, second, _] = rules();
    play.start(0, false, 0b11, 2, |_| unreachable!());
    for i in 0..2 {
        assert_eq!(play.requirement(i), None);
        assert!(play.accepts(i, first.key, |_| true));
        assert!(play.accepts(i, second.key, |_| true));
        assert!(!play.accepts(i, first.key, |_| false));
    }
    assert_eq!(play.assignment_signature(), 0);
    play.start(0, true, 0b11, 1, |_| second);
    assert_eq!(play.requirement(0), Some(second));
    assert_eq!(play.requirement(1), Some(second));
    assert!(!play.accepts(0, first.key, |_| true));
    assert!(play.accepts(0, second.key, |_| false));
    play.start(0, true, 1, 0, |_| unreachable!());
    assert_eq!(play.requirement(0), None);
    assert_eq!(play.assignment_signature(), 0);
}

#[test]
fn track_capacity_can_replace_detached_parts_without_growing() {
    let mut play = Attempt::new(1);
    play.start(0, false, 1, 0, |_| unreachable!());
    observe(&mut play, 1, true, &[BODY]);
    assert_eq!(play.contact(0, false, [wrong(BODY)]), Verdict::Wrong);
    observe(&mut play, 2, true, &[BODY, ARTICLE]);
    assert_eq!(play.contact(0, false, [wrong(ARTICLE)]), Verdict::None);
    observe(&mut play, 3, true, &[ARTICLE]);
    assert_eq!(play.contact(0, false, [wrong(ARTICLE)]), Verdict::Wrong);
    assert_eq!(play.parts.capacity(), 1);
}

#[test]
fn repeated_frame_and_same_tick_cannot_count_twice_even_when_serial_wraps() {
    let mut play = attempt(1);
    let mut frame = ScoringFrame::new(4);
    frame.begin();
    let slot = frame.track(BODY, issuer(1, 3.0, false), 1);
    frame.overlap(0, slot, BODY.object, 1.0, false);
    frame.observe(&mut play, u32::MAX, u32::MAX, true);
    assert_eq!(frame.resolve(&mut play, 0).1, Verdict::Wrong);
    assert_eq!(frame.resolve(&mut play, 0).1, Verdict::None);
    frame.begin();
    let slot = frame.track(BODY, issuer(1, 4.0, false), 1);
    frame.overlap(0, slot, BODY.object, 1.0, false);
    frame.observe(&mut play, 0, 0, true);
    assert_eq!(frame.resolve(&mut play, 0).1, Verdict::Wrong);
    assert_eq!(frame.resolve(&mut play, 0).1, Verdict::None);
    frame.observe(&mut play, 1, 1, true);
    assert_eq!(frame.resolve(&mut play, 0).1, Verdict::None);
    frame.begin();
    frame.observe(&mut play, 2, 1, true);
    frame.begin();
    let slot = frame.track(BODY, issuer(1, 4.0, false), 1);
    frame.overlap(0, slot, BODY.object, 1.0, false);
    frame.observe(&mut play, 3, 2, true);
    assert_eq!(frame.resolve(&mut play, 0).1, Verdict::None);
}

#[test]
fn deal_signature_tracks_layout_and_actual_rule() {
    let mut play = Attempt::new(4);
    let [mut rule, _, _] = rules();
    play.start(0, true, 0b11, 1, |_| rule);
    let same_rule = play.assignment_signature();
    play.start(1000, true, 0b11, 1, |_| rule);
    assert_eq!(same_rule, play.assignment_signature());
    play.start(0, true, 0b101, 1, |_| rule);
    assert_ne!(same_rule, play.assignment_signature());
    rule.key.line += 1;
    play.start(0, true, 0b11, 1, |_| rule);
    assert_ne!(same_rule, play.assignment_signature());
}

#[test]
fn assignment_uses_directional_trace_key_matching() {
    let mut play = Attempt::new(4);
    let [mut choice, _, _] = rules();
    let early = TraceKey {
        line: choice.key.line | (3 << 48),
        ..choice.key
    };
    let late = TraceKey {
        line: choice.key.line | (6 << 48),
        ..choice.key
    };
    play.start(0, true, 1, 1, |_| choice);
    assert!(play.accepts(0, early, |_| false));
    assert!(play.accepts(0, late, |_| false));
    choice.key = early;
    play.start(0, true, 1, 1, |_| choice);
    assert!(play.accepts(0, early, |_| false));
    assert!(!play.accepts(0, late, |_| true));
}

#[test]
fn random_assignments_pin_legacy_signatures_and_distinguish_ordinals() {
    let mut play = Attempt::new(4);
    let [legacy, _, _] = rules();
    play.start(0, true, 1, 1, |_| legacy);
    assert_eq!(play.assignment_signature(), 0xd966_3814_e757_0244);

    let key = |ordinal, stamp| serde_json::from_value(serde_json::json!({
        "kind": legacy.key.kind,
        "motion": legacy.key.motion,
        "slot": legacy.key.slot,
        "part": legacy.key.part,
        "line": legacy.key.line | (stamp << 48),
        "ordinal": ordinal,
    })).unwrap();
    let first = NumberedRule { key: key(1_u32, 3_u64), ..legacy };
    let drifted = NumberedRule { key: key(1, 6), ..legacy };
    let other = NumberedRule { key: key(2, 3), ..legacy };
    play.start(0, true, 1, 1, |_| first);
    let first_signature = play.assignment_signature();
    assert!(play.accepts(0, drifted.key, |_| false));
    assert!(!play.accepts(0, other.key, |_| true));
    play.start(0, true, 1, 1, |_| drifted);
    assert_eq!(play.assignment_signature(), first_signature);
    play.start(0, true, 1, 1, |_| other);
    assert_ne!(play.assignment_signature(), first_signature);
}

#[test]
fn frame_keeps_deepest_correct_and_defers_wrong_until_all_contacts() {
    let mut play = attempt(0b11);
    let mut frame = ScoringFrame::new(4);
    frame.begin();
    let body = frame.track(BODY, issuer(1, 0.0, false), 0);
    let article = frame.track(ARTICLE, issuer(1, 0.0, false), 0);
    frame.overlap(0, body, BODY.object, 9.0, false);
    frame.overlap(0, article, ARTICLE.object, 2.0, true);
    frame.overlap(0, body, BODY.object, 4.0, true);
    frame.overlap(1, article, ARTICLE.object, 1.0, false);
    frame.observe(&mut play, 1, 1, true);
    assert_eq!(
        frame.resolve(&mut play, 0),
        (Some((BODY.object, 4.0)), Verdict::Valid)
    );
    assert_eq!(frame.resolve(&mut play, 1), (None, Verdict::Wrong));
    assert_eq!(play.summary(), Summary { valid: 1, wrong: 1 });
    assert_eq!(play.flash_mask(), 0b10);
}

#[test]
fn frame_gap_and_working_set_overflow_suppress_wrong_without_rearm() {
    let mut play = attempt(0b11);
    let mut frame = ScoringFrame::new(1);
    frame.begin();
    let body = frame.track(BODY, issuer(1, 0.0, false), 0);
    frame.overlap(0, body, BODY.object, 1.0, false);
    frame.observe(&mut play, 1, 1, true);
    assert_eq!(frame.resolve(&mut play, 0), (None, Verdict::Wrong));

    frame.begin();
    let article = frame.track(ARTICLE, issuer(1, 0.0, false), 0);
    assert_eq!(frame.track(BODY, issuer(1, 0.0, false), 0), None);
    frame.overlap(1, article, ARTICLE.object, 1.0, false);
    frame.observe(&mut play, 2, 2, true);
    assert_eq!(frame.resolve(&mut play, 1), (None, Verdict::None));

    frame.begin();
    let article = frame.track(ARTICLE, issuer(1, 0.0, false), 0);
    frame.overlap(1, article, ARTICLE.object, 1.0, false);
    frame.observe(&mut play, 3, 3, false);
    assert_eq!(frame.resolve(&mut play, 1), (None, Verdict::None));

    frame.begin();
    let body = frame.track(BODY, issuer(1, 0.0, false), 0);
    frame.overlap(0, body, BODY.object, 1.0, false);
    frame.overlap(1, body, BODY.object, 1.0, true);
    frame.observe(&mut play, 4, 4, true);
    assert_eq!(frame.resolve(&mut play, 0), (None, Verdict::None));
    assert_eq!(
        frame.resolve(&mut play, 1),
        (Some((BODY.object, 1.0)), Verdict::Valid)
    );
}
}
