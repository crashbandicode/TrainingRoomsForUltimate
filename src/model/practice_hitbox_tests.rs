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
fn disc_routes_against_no_contact() {
    use crate::model::{egg_progress as p, hit_streak::{Motion, Streak}};
    // Same active slots and ticks in both runs. Only the repeat pills' coordinates differ.
    let flight = |ruled: bool, overlap: bool, article_finish: bool| {
        let mut game = eggs::Run::IDLE;
        game.start([eggs::FREE, eggs::ANY, eggs::NORMAL, eggs::DISC, eggs::WHOLE], 19);
        game.track_progress(true);
        game.see(true, || Some(eggs::View([14.;2], [0.;2], [-70.,70.], Some([-50.,70.]))));
        game.step(true, 0., &[], false, 6);
        let fighter = body(1).object;
        let mut streak = Streak::EMPTY;
        streak.restart(true);
        let rules = CoursePrecision { selections: [1,2].map(|n| CourseSelection { key: body(n).key, number: n.into() }).to_vec(),
            options: CourseOptions { random: true, counters: true, flash: true, ..Default::default() } };
        let mut deal = QuizDeal::prepare(QuizDraw::Bag, 2);
        let mut rng = Rng::new(17);
        let mut attempt = Attempt::new(4);
        attempt.start(0, false, 1, 0, |_| unreachable!());
        let mut frame = ScoringFrame::new(4);
        let mut saved = p::Batch::prepare().unwrap();
        let mut journal = Vec::new();
        for tick in 1..=4 {
            let serial = game.target_id();
            if ruled { attempt.assign_egg(serial, &rules, &mut deal, &mut rng); }
            let asked = attempt.requirement(0);
            let slot = asked.map_or(1, |r| r.key.slot);
            // First break, repeat with wrong slot, repeat with right slot, new attack.
            let offset = if !overlap && (2..=3).contains(&tick) { 1000. } else { 0. };
            let fresh_body = tick == 4;
            let mut hit = body(if tick == 2 { 3-slot } else { slot });
            let [x,y] = game.egg_at().unwrap();
            hit.pill = eggs::Hit([x+offset,y,0.], [x+offset,y,0.], 2., 14.);
            let motion = Motion { status: 3, kind: 4, frame: if fresh_body { 1. } else { 6. + tick as f32 } };
            let index = streak.begin_disc(false, fighter.into(), 0, motion, true);
            let candidates = if article_finish {
                let article = TraceHit { object: 0x10000003, ..hit };
                streak.projectile(index, article.object, || true);
                vec![article]
            } else { vec![hit] };
            let mut winner = None;
            let pass = eggs::Pass { tick: true, y: 0., hits: &[], air: false, kind: 6 };
            game.pass_contact(pass, |_, at| {
                frame.begin();
                let disc = eggs::Disc(at, None);
                if ruled {
                    let sample = streak.ruled_sample(index);
                    let moves = sample.with_articles(article_finish.then_some(sample));
                    for &h in &candidates {
                        frame.egg_candidate(&attempt, &rules, h, (eggs::ANY,false), (Some(disc), false), Some(moves));
                    }
                    frame.observe(&mut attempt, tick, tick, true);
                    winner = frame.resolve(&mut attempt,0).0.and_then(|w| streak.ruled_disc(moves, w));
                } else {
                    winner = streak.plain_disc(index, || (!article_finish).then(|| disc.deepest(eggs::ANY,false,&[hit.pill],0)).flatten(), None, true, |deepest| {
                        let mut best = None;
                        let search = if deepest { crate::model::btt::Search::Deepest } else { crate::model::btt::Search::First };
                        for h in candidates.iter().filter(|h| h.object != fighter) {
                            if search.consider(&mut best, h.object, &[h.pill], at, eggs::ANY, false) { break; }
                        }
                        best
                    });
                }
                winner.map(|(_,melee,d)| (melee,d))
            }, &|_,_,_,_| false);
            streak.finish_disc(game.target_id().into(), game.event(), winner.map(|w| w.0));
            streak.end_disc(index, |_| true);
            let broken = tick == 1 || tick == 4;
            assert_eq!(winner.map(|w| w.0.source), broken.then_some(if article_finish { 0x10000003 } else { fighter }));
            assert_eq!(game.event(), if broken { eggs::TargetEvent::Hit } else { eggs::TargetEvent::None });
            let score = 1 + u32::from(tick == 4);
            assert_eq!((game.score, attempt.summary(), attempt.flash_mask()),
                (score, Summary { valid: if ruled {score} else {0}, wrong:0 }, 0));
            let credit = if article_finish {1} else {score};
            assert_eq!(streak.counts(), (credit,credit));
            let completed = game.take_completed();
            assert_eq!(completed.is_some(), broken);
            if let Some(t) = completed {
                assert_eq!((t.serial,t.frames,t.expired,t.incomplete), (score,if tick==1 {1} else {3},false,false));
                let grade = ruled.then(|| p::Grade { serial, requested:deal.current().map(|i| i as u32), winner:frame.egg_choice(), wrong:attempt.egg_wrong(serial).unwrap() });
                saved.record(p::TargetRow::completed(t, if ruled {p::Rule::Quiz} else {p::Rule::Any}, 2, grade, true).unwrap());
            }
            journal.push((game.target_id(), game.egg_at(), game.score, completed, asked, rng.clone(), streak.counts()));
        }
        let records: Vec<_> = saved.rows().iter().map(|r| (r.cell,r.sample(),r.choice_index(),r.incomplete)).collect();
        (journal,records)
    };
    for article in [true,false] {
        for ruled in [true,false] { assert_eq!(flight(ruled,true,article),flight(ruled,false,article)); }
        let scores = |ruled| flight(ruled,true,article).0.into_iter().map(|(id,at,score,row,_,_,s)| (id,at,score,row,s)).collect::<Vec<_>>();
        assert_eq!(scores(false),scores(true));
    }
}

#[test]
fn fresh_post_sim_article_scores_without_spending_next_move() { held_article_history(false, true); }

#[test]
fn spent_post_sim_article_cannot_score_after_rollover() { held_article_history(true, true); }

#[test]
fn layout_held_fresh_ruled_article() { held_article_history(false, false); }

#[test]
fn layout_held_spent_ruled_article() { held_article_history(true, false); }

// Compile the actual shared RUN and producer against fixed native reads, as in the native-UI draw probe.
mod held_layout {
    use super::eggs;
    use crate::model::{hit_streak::{ArticleMotion, Motion, Streak}, hitbox::FighterLife, trace_hit::{PostSimFrame, PostSimStamp, TraceHit}};
    use hos_lock::Mutex;
    use std::sync::atomic::{AtomicU32, Ordering};
    mod egg_progress { pub type Slot = Option<()>; }
    mod smash { pub mod lib { pub mod lua_const { pub const FIGHTER_KIND_NANA: &i32 = &76; } } }
    mod natives { pub fn fighter_kind(_: usize) -> Option<i32> { Some(6) } }
    static RESTORE_EPOCH: AtomicU32 = AtomicU32::new(0);
    #[derive(Clone, Copy)]
    struct QueuedFighter { origin: Motion, life: FighterLife, accessor: usize }
    type CollisionFighter = QueuedFighter;
    impl QueuedFighter { fn trace_player_live(self) -> bool { true } }
    mod states { pub(super) fn is_loading() -> bool { false } }
    fn egg_cpu_target() -> bool { false }
    mod btt_projectiles { pub(super) fn practice_motion(owner: super::CollisionFighter) -> Option<super::Motion> { Some(owner.origin.practice()) } }
    mod binding {
        use super::*;
        include!(concat!(env!("OUT_DIR"),"/egg_article_publication.rs"));
        pub(super) fn state<R>(f: impl FnOnce(&mut eggs::Run, &mut Streak) -> R) -> R {
            let EggState { run, streak, progress, cpu_streak_dirty } = &mut *RUN.lock();
            assert!(progress.is_none() && !*cpu_streak_dirty);
            f(run, streak)
        }
        pub(super) fn publish(stamp: PostSimStamp, hits: &[TraceHit], m: Motion) {
            let layout = RUN.lock();
            assert!(RUN.try_lock().is_none());
            BTT_PROJECTILES.get_or_init(|| Mutex::new(PostSimFrame::new()));
            let actor = QueuedFighter { origin:m, accessor:stamp.source.accessor, life:FighterLife::from_bits(stamp.source.object.into()) };
            unsafe { publish_btt_projectiles(stamp, hits, true, actor); }
            drop(layout);
        }
        pub(super) fn take(next: PostSimStamp, out: &mut [TraceHit]) -> Option<(usize,bool,Option<ArticleMotion>)> {
            BTT_PROJECTILES.get()?.try_lock()?.take(next,out)
        }
    }
    pub(super) static CASE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    pub(super) fn state<R>(f: impl FnOnce(&mut eggs::Run, &mut Streak) -> R) -> R { binding::state(f) }
    pub(super) fn publish(s: PostSimStamp, h: &[TraceHit], m: Motion) { binding::publish(s,h,m); }
    pub(super) fn take(s: PostSimStamp, out: &mut [TraceHit]) -> Option<(usize,bool,Option<ArticleMotion>)> { binding::take(s,out) }
}

fn held_article_history(spend_m: bool, rollover: bool) {
    use crate::model::{hit_streak::{ArticleMotion, Motion, Streak}, trace_hit::{PostSimStamp, Source}};
    let _case = held_layout::CASE.lock().unwrap();
    let fighter = body(1).object;
    let motion = Motion { status: 3, kind: body(1).key.motion, frame: 6. };
    held_layout::state(|game, streak| {
    *game = eggs::Run::IDLE;
    game.start([eggs::FREE, eggs::ANY, eggs::NORMAL, eggs::DISC, eggs::WHOLE], 19);
    game.see(true, || Some(eggs::View([14.;2], [0.;2], [-70.,70.], Some([-50.,70.]))));
    game.step(true, 0., &[], false, 6);
    streak.restart(false);
    streak.begin_disc(false, fighter.into(), 0, motion, true);
    });
    let mut attempt = Attempt::new(2);
    attempt.start(0, false, 1, 0, |_| unreachable!());
    let mut frame = ScoringFrame::new(2);
    let shot = TraceKey { kind: !1, ..body(1).key };
    let rules = CoursePrecision { selections: vec![CourseSelection { key: body(1).key, number: 1 }, CourseSelection { key: shot, number: 2 }], options: Default::default() };
    let mut deal = QuizDeal::prepare(QuizDraw::Bag, 2);
    let mut rng = Rng::new(17);
    let hit_at = |object, [x,y]: [f32;2]| TraceHit { object, pill: eggs::Hit([x,y,0.], [x,y,0.], 2., 14.), ..body(1) };
    let mut score = |game: &mut eggs::Run, streak: &mut Streak, prior: Option<ArticleMotion>, hit: TraceHit, tick, current: Motion| {
        let (_, moves) = streak.ruled_keeper((false,fighter.into(),0), prior, std::iter::once(hit.object), |s| {
            Some((fighter,s.begin_disc(false,fighter.into(),0,current,hit.object == fighter)))
        }).unwrap();
        game.pass_contact(eggs::Pass { tick: true, y: 0., hits: &[], air: false, kind: 6 }, |serial, at| {
            attempt.assign_egg(serial, &rules, &mut deal, &mut rng);
            frame.begin();
            frame.egg_candidate(&attempt, &rules, hit, (eggs::ANY,false), (Some(eggs::Disc(at,None)), false), Some(moves));
            frame.observe(&mut attempt, tick, tick, true);
            let (winner, verdict) = frame.resolve(&mut attempt,0);
            assert_eq!(verdict, if winner.is_some() { Verdict::Valid } else { Verdict::None });
            let (_, melee, depth) = streak.ruled_disc(moves, winner?)?;
            Some((melee, depth))
        }, &|_,_,_,_| false);
        assert_eq!(attempt.summary(), Summary { valid:game.score, wrong:0 });
    };
    let (stamp, articles) = held_layout::state(|game,streak| {
    if spend_m {
        let hit = hit_at(fighter, game.egg_at().unwrap());
        score(game, streak, None, hit, 1, motion);
        assert_eq!(game.score, 1);
    }
    let source = Source { object: fighter, accessor: 0x1000, epoch: 0 };
    let stamp = PostSimStamp { source, attempt: game.target_id() * 2, tick: 2 };
    let articles = [TraceHit { key: shot, ..hit_at(0x10000003, game.egg_at().unwrap()) }];
    (stamp, articles)
    });
    held_layout::publish(stamp, &articles, motion);
    // The sole pill is gone. Only the preceding batch can break this target.
    let next = PostSimStamp { tick: 3, ..stamp };
    let mut out = [TraceHit::EMPTY];
    let (count, complete, sampled) = held_layout::take(next, &mut out).unwrap();
    assert_eq!((count, complete), (1,true));
    assert!(held_layout::take(next, &mut out).is_none());
    assert_eq!(sampled.unwrap().motion, Some(motion)); // Not the fail-open arm.
    held_layout::state(|game,streak| {
    score(game, streak, sampled, out[0], 3, Motion { frame: if rollover {1.} else {7.}, ..motion });
    assert_eq!(game.score, 1);
    assert_eq!(streak.egg_available(0), rollover);
    let hit = hit_at(fighter, game.egg_at().unwrap());
    score(game, streak, None, hit, 4, Motion { frame: if rollover {2.} else {1.}, ..motion });
    assert_eq!(game.score, 2);
    assert!(!streak.egg_available(0));
    });
}

#[test]
fn ruled_batch_binding_requires_current_life_and_role() {
    use crate::model::hit_streak::{ArticleMotion, Motion, Streak};
    let motion = Motion { status:3, kind:10, frame:6. };
    let raw = ArticleMotion { fighter:5, restore:2, partner:Some(false), motion:None };
    for (sample, eligible) in [(raw,true), (ArticleMotion { fighter:(1u64<<32)|5, ..raw },false),
        (ArticleMotion { restore:1,..raw },false), (ArticleMotion { partner:Some(true),..raw },false)] {
        let mut streak = Streak::EMPTY;
        let (_, moves) = streak.ruled_keeper((false,5,2),Some(sample),std::iter::once(99),|s| Some((5,s.begin_disc(false,5,2,motion,false)))).unwrap();
        assert_eq!(moves.serial(99).is_some(),eligible);
        assert!(moves.serial(5).is_some());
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
