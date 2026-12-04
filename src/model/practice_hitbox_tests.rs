lib_unit_tests! {
use super::*;
use crate::model::{btt::{CourseOptions, CoursePrecision, CourseSelection}, eggs, trace_hit::TraceHit};

fn body(slot: u8) -> TraceHit {
    TraceHit {
        object: 5, execution: 1, motion_frame: 8.0, rehit: 0, stopped: false,
        key: TraceKey { kind: 0, motion: 10, slot, part: 0, line: 50, ordinal: 1 },
        pill: eggs::Hit([0.0; 3], [0.0; 3], 1.0, 14.0),
    }
}

#[test]
fn practice_games_share_hitbox_choices() {
    let right = body(1);
    let wrong = body(2);
    let chosen = CourseSelection { key: right.key, number: 7 };
    let rules = CoursePrecision { selections: vec![chosen], options: CourseOptions::default() };
    for (name, target, matching) in [
        ("course red", ContactTarget::Disc([0.0; 2]), true),
        ("flying egg", ContactTarget::Disc([0.0; 2]), true),
        ("CPU struck by selected slot", ContactTarget::Defender { object: 5, slot: 1 }, true),
        ("CPU struck by other slot", ContactTarget::Defender { object: 5, slot: 2 }, false),
    ] {
        let mut run = Attempt::new(3);
        run.start(13, true, 1, 1, |_| NumberedRule { key: chosen.key, number: chosen.number });
        let mut frame = ScoringFrame::new(3);
        for (tick, samples) in [(1, &[wrong][..]), (2, &[wrong, right][..])] {
            frame.begin();
            for &candidate in samples {
                frame.candidate(&run, &rules, candidate, (eggs::ANY, false),
                    [(0, target)], |_, _, _| {});
            }
            frame.observe(&mut run, tick, tick, true);
            let (source, result) = frame.resolve(&mut run, 0);
            if tick == 1 {
                let overlaps = !matches!(target, ContactTarget::Defender { slot: 1, .. });
                assert_eq!(result, if overlaps { Verdict::Wrong } else { Verdict::None }, "{name}");
            } else {
                assert_eq!(result, if matching { Verdict::Valid } else { Verdict::None }, "{name}");
                assert_eq!(source.is_some(), matching, "{name}");
            }
        }
        assert_eq!(run.summary().valid, u32::from(matching), "{name}");
    }
}

#[test]
fn a_replacement_egg_draws_once_and_keeps_attempt_totals() {
    let key = body(1).key;
    let mut run = Attempt::new(2);
    run.start(1, false, 1, 0, |_| unreachable!());
    let mut draws = 0;
    let mut deal = || {
        draws += 1;
        Some(NumberedRule { key, number: draws })
    };
    run.ensure_target(0, 17, &mut deal);
    assert_eq!(run.requirement(0).unwrap().number, 1);
    assert_eq!(run.contact(0, true, []), Verdict::Valid);
    run.ensure_target(0, 17, &mut deal);
    assert_eq!(run.contact(0, true, []), Verdict::None);
    run.ensure_target(0, 18, &mut deal);
    assert_eq!(run.requirement(0).unwrap().number, 2);
    assert_eq!(run.contact(0, true, []), Verdict::Valid);
    assert_eq!((draws, run.summary()), (2, Summary { valid: 2, wrong: 0 }));
}
}