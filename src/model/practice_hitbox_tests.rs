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
fn swept_disc_contacts() {
    let cross = eggs::Hit([10., 0., 0.], [-10., 0., 0.], 2., 14.);
    for y in [5.5, 6., 6.5] {
        let at = [0., y];
        for end in [cross.0, cross.1] {
            assert_eq!(eggs::depth(&eggs::Hit(end, end, 2., 14.), at), None);
        }
        let expected = if y == 5.5 { Some(0.125) } else if y == 6. { Some(0.) } else { None };
        assert_eq!(eggs::Disc(at, Some(at)).depth(&cross, true), expected);
    }
    // Equal velocities, seven units apart throughout. Testing against the final disc alone would hit.
    let moving = eggs::Disc([3., 0.], Some([-17., 0.]));
    assert_eq!(moving.depth(&cross, true), None);
    // Separation -10 -> +10 relative to a disc travelling five world units.
    let moving_cross = eggs::Hit([15.,0.,0.], [-10.,0.,0.], 2., 14.);
    assert_eq!(eggs::Disc([5.,5.5], Some([0.,5.5])).depth(&moving_cross, true), Some(0.125));
    assert_eq!(eggs::Disc([5.,6.02], Some([0.,6.02])).depth(&moving_cross, true), None);
    // The sphere and the disc stay 7 -> 32 apart. Adding the disc's travel
    // to the old endpoint in f32 used to round away the initial clearance.
    let far = eggs::Hit([268435488.,0.,0.], [0.,0.,0.], 2., 14.);
    assert_eq!(eggs::Disc([268435456.,0.], Some([-7.,0.])).depth(&far, true), None);
    let too_far = eggs::Hit([12.,0.,0.], [-100001.,0.,0.], 2., 14.);
    assert_eq!(eggs::Disc([0.;2], Some([0.;2])).depth(&too_far, true), None);
    // A capsule occupies its current spine, independent of the prior disc placement.
    let capsule = eggs::Hit([20., 0., 0.], [23., 0., 0.], 2., 14.);
    assert_eq!(eggs::Disc([0., 0.], Some([21., 0.])).depth(&capsule, false), None);
}

#[test]
fn sweep_continuity() {
    let disc = eggs::Disc([0., 0.], Some([0., 0.]));
    let mut hit = eggs::Hit([10., 0., 0.], [-10., 0., 0.], 2., 14.);
    assert_eq!(eggs::Disc(disc.0, None).depth(&hit, true), None, "target birth");
    assert_eq!(disc.depth(&hit, true), Some(1.));
    hit.1 = hit.0; // a cleared/reused slot publishes zero displacement; no plugin trail survives
    assert_eq!(disc.depth(&hit, true), None);
}

#[test]
fn long_sweep_measures_the_closest_point_not_a_rounded_residual() {
    let diagonal = eggs::Hit([63.,71.,0.], [71.,65.,0.], 1., 14.);
    let disc = eggs::Disc([64.,64.], Some([64.,64.]));
    for trail in [false, true] { assert_eq!(disc.depth(&diagonal, trail), Some(0.)); }
    let h = |a: f32, b: f32| eggs::Hit([a, 0., 0.], [b, 0., 0.], 2., 14.);
    assert_eq!(eggs::depth(&h(268435456., 0.), [-7., 0.]), None);
    assert_eq!(eggs::depth(&h(f32::MAX, -f32::MAX), [0., 5.5]), Some(0.125));
    assert_eq!(eggs::depth(&h(f32::MAX, -f32::MAX), [0., 6.]), Some(0.));
    assert_eq!(eggs::depth(&h(0., 0.), [0., 6.]), Some(0.));
    assert_eq!(eggs::depth(&h(f32::INFINITY, 0.), [0.; 2]), None);
    assert_eq!(eggs::depth(&h(0., 1.), [f32::NAN, 0.]), None);
}

#[test]
fn sweep_route_parity() {
    let mut candidate = body(1);
    candidate.pill = eggs::Hit([10., 0., 0.], [-10., 0., 0.], 2., 14.);
    let rules = CoursePrecision { selections: vec![CourseSelection { key: candidate.key, number: 1 }], options: Default::default() };
    for (old, rule, air, expected) in [(Some([0., 5.5]), eggs::ANY, false, Some(0.125)),
        (None, eggs::ANY, false, None), (Some([0., 5.5]), eggs::AERIALS, false, None)] {
        let disc = eggs::Disc([0., 5.5], old);
        let plain = disc.deepest(rule, air, &[candidate.pill], 1);
        let mut run = Attempt::new(1);
        run.start(1, false, 1, 0, |_| unreachable!());
        let mut frame = ScoringFrame::new(1);
        frame.candidate(&run, &rules, candidate, (rule, air), [(0, ContactTarget::practice(disc, true))], |_, _, _| {});
        frame.observe(&mut run, 1, 1, true);
        assert_eq!((plain, frame.resolve(&mut run, 0).0.map(|(_, d)| d)), (expected, expected));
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
fn weak_selected_cpu_hit_cannot_borrow_power_from_another_damaging_slot() {
    let mut weak = body(1);
    weak.pill.3 = 9.0;
    let strong = body(2);
    let rules = CoursePrecision {
        selections: vec![CourseSelection { key: weak.key, number: 7 }], options: CourseOptions::default(),
    };
    let mut run = Attempt::new(2);
    run.start(0, false, 1, 0, |_| unreachable!());
    let mut frame = ScoringFrame::new(2);
    frame.begin();
    for hit in [weak, strong] {
        let native = ContactTarget::Defender { object: hit.object, slot: hit.key.slot };
        frame.candidate(&run, &rules, hit, (eggs::STRONG, false), [(0, native)], |_, _, _| {});
    }
    frame.observe(&mut run, 1, 1, true);
    assert_eq!(frame.resolve(&mut run, 0), (None, Verdict::Wrong));
    assert_eq!(run.summary(), Summary { valid: 0, wrong: 1 });
}

#[test]
fn projectiles_off_cpu_contacts_keep_each_body_hits_own_power() {
    // Both fighter objects belong to entry 0 (the Ice Climbers). A simultaneous
    // stronger article is excluded regardless of the order of native contacts.
    for fighter in [5, 6] {
        for (rule, base_power, expected) in [
            (eggs::STRONG, 9.0, false), (eggs::STRONG, 14.0, true), (eggs::ANY, 0.0, false), (eggs::ANY, 9.0, true),
        ] {
            for projectile_first in [false, true] {
                let mut attempt = Attempt::new(2);
                attempt.start(0, false, 1, 0, |_| unreachable!());
                let mut frame = ScoringFrame::new(2);
                let mut contacts = [(fighter, true, base_power), (0x1000_1234, false, 24.0)];
                if projectile_first { contacts.reverse(); }
                for (object, player_body, power) in contacts {
                    frame.native_body_contact(object, player_body.then_some((false, power)), rule);
                }
                frame.observe(&mut attempt, 1, 1, true);
                assert_eq!(frame.resolve(&mut attempt, 0).0.map(|source| source.0), expected.then_some(fighter));
            }
        }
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

#[test]
fn quiz_draws_and_expiry() {
    let rules = CoursePrecision { selections: (1..=3).map(|slot| CourseSelection {
        key: body(slot).key, number: 10 * u32::from(slot),
    }).collect(), options: CourseOptions { random: true, ..Default::default() } };
    for policy in [QuizDraw::Any, QuizDraw::Bag, QuizDraw::Keep] {
        let mut attempt = Attempt::new(2);
        attempt.start(0, false, 1, 0, |_| unreachable!());
        let mut deal = QuizDeal::prepare(policy, 3);
        let mut rng = Rng::new(0);
        let mut legacy = rng.clone();
        let mut kept = None;
        let mut completed = Vec::new();
        for serial in 0..48 {
            let requested = deal.for_birth(serial, &rules, kept.is_none(), &mut rng).unwrap();
            let after_deal = rng.clone();
            // Failed placement can retry the same serial before the CPU or disc exists.
            assert_eq!(deal.for_birth(serial, &rules, false, &mut rng), Some(requested));
            attempt.assign_egg(serial, &rules, &mut deal, &mut rng);
            let asked = attempt.requirement(0).unwrap();
            assert_eq!((asked.key, &rng), (rules.selections[requested].key, &after_deal));
            let state = rng.clone();
            attempt.assign_egg(serial, &rules, &mut deal, &mut rng);
            assert_eq!(rng, state, "two contacts on one egg must not draw twice");
            assert_eq!(attempt.requirement(0), Some(asked));
            if policy == QuizDraw::Any { assert_eq!(asked.number, rules.selections[legacy.below(3) as usize].number); }
            if policy == QuizDraw::Keep { if let Some(previous) = kept { assert_eq!(asked, previous, "expired choice"); } }
            if serial % 4 == 1 || serial % 4 == 2 { kept = Some(asked); continue; }
            assert_eq!(attempt.contact(0, true, []), Verdict::Valid);
            completed.push(asked.number);
            kept = None;
        }
        if policy == QuizDraw::Bag { for cycle in completed.as_chunks_mut::<3>().0 {
            cycle.sort(); assert_eq!(*cycle, [10, 20, 30], "an expiry must not spend a choice");
        } }
    }
}

#[test]
fn quiz_single_choice_survives_expiry_break_and_retry() {
    let rule = CourseSelection { key: body(2).key, number: 19 };
    let rules = CoursePrecision { selections: vec![rule], options: CourseOptions { random: true, ..Default::default() } };
    for policy in [QuizDraw::Any, QuizDraw::Keep, QuizDraw::Bag] {
        let mut deal = QuizDeal::prepare(policy, 1);
        let mut run = Attempt::new(2);
        let mut rng = Rng::new(6);
        for _ in 0..2 {
            deal.restart(); run.start(0, false, 1, 0, |_| unreachable!());
            assert_eq!(run.summary(), Summary::default());
            for serial in 1..=3 {
                run.assign_egg(serial, &rules, &mut deal, &mut rng);
                assert_eq!(run.requirement(0), Some(NumberedRule { number: 19, key: rule.key }));
                if serial == 2 { assert_eq!(run.contact(0, true, []), Verdict::Valid); }
            }
        }
    }
}

#[test]
fn quiz_filters_and_exact_hits() {
    let rules = CoursePrecision { selections: [1, 2].map(|slot| CourseSelection { key: body(slot).key, number: slot.into() }).to_vec(),
        options: CourseOptions { random: true, ..Default::default() } };
    for cpu in [false, true] {
        let mut deal = QuizDeal::prepare(QuizDraw::Keep, 2);
        let mut attempt = Attempt::new(4);
        attempt.start(0, false, 1, 0, |_| unreachable!());
        attempt.assign_egg(1, &rules, &mut deal, &mut Rng::new(7));
        let want = attempt.requirement(0).unwrap();
        let other = body(3 - want.key.slot);
        let right = body(want.key.slot);
        let mut frame = ScoringFrame::new(4);
        for (tick, hits, aerial, valid) in [(1, &[other][..], true, false), (2, &[right][..], false, false),
            (3, &[other, right][..], true, true)] {
            frame.begin();
            for &hit in hits {
                let target = if cpu { ContactTarget::Defender { object: hit.object, slot: hit.key.slot } } else { ContactTarget::Disc([0.0; 2]) };
                frame.candidate(&attempt, &rules, hit, (eggs::AERIALS, aerial), [(0, target)], |_, _, _| {});
            }
            frame.observe(&mut attempt, tick, tick, true);
            assert_eq!(frame.resolve(&mut attempt, 0).0.is_some(), valid);
            assert_eq!(attempt.requirement(0), Some(want));
        }
        assert_eq!(attempt.summary(), Summary { valid: 1, wrong: 1 });
        deal.restart(); attempt.start(0, false, 1, 0, |_| unreachable!());
        assert_eq!(deal.current(), None); assert_eq!(attempt.summary(), Summary::default());
        attempt.assign_egg(1, &rules, &mut deal, &mut Rng::new(7));
        assert_eq!(attempt.requirement(0), Some(want));
    }
}

#[test]
fn quiz_score_groups() {
    let mut rules = CoursePrecision { selections: vec![CourseSelection { key: body(1).key, number: 7 }],
        options: CourseOptions { random: true, ..Default::default() } };
    let groups = |r: &CoursePrecision| [QuizDraw::Any, QuizDraw::Bag, QuizDraw::Keep].map(|p| r.egg_best_group(true, p));
    let [a,b,c] = groups(&rules); assert!(a != b && b != c && a != c);
    rules.selections[0].number = 9; assert_eq!(groups(&rules), [a,b,c]);
    rules.options.random = false; let ordinary = groups(&rules)[0]; assert_eq!(groups(&rules), [ordinary;3]);
    rules.options.any_hit = true; assert_eq!(groups(&rules), [0;3]);
    rules.options = CourseOptions { random: true, ..Default::default() }; rules.selections.clear(); assert_eq!(groups(&rules), [0;3]);
}
}
