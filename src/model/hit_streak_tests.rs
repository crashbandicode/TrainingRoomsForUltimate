lib_unit_tests! {
use super::{Motion, PositiveDamage, Streak};

const P1: u32 = 0;
const WEAPON: u32 = 0x1000_0001;
const WEAPON2: u32 = 0x1000_0002;

fn live() -> Streak {
    let mut streak = Streak::EMPTY;
    streak.restart(true);
    streak
}

fn frame(streak: &mut Streak, status: i32, kind: u64, frame: f32, attack: bool, weapons: &[(u32, bool)]) {
    let body = streak.begin(P1, Motion { status, kind, frame }, attack);
    for &(id, has_hitbox) in weapons {
        streak.projectile(body, id, || has_hitbox);
    }
    streak.end(body);
}

fn jab(streak: &mut Streak) {
    frame(streak, 3, 3, 3.0, true, &[]);
    streak.hit(P1, P1);
    frame(streak, 0, 0, 0.0, false, &[]);
}

#[test]
fn hit_increments_and_multihit_counts_once() {
    let mut streak = live();
    frame(&mut streak, 3, 3, 3.0, true, &[]);
    streak.hit(P1, P1);
    assert_eq!(streak.counts(), (1, 1));
    frame(&mut streak, 3, 3, 4.0, false, &[]);
    frame(&mut streak, 3, 3, 8.0, true, &[]);
    streak.hit(P1, P1);
    streak.hit(P1, P1);
    assert_eq!(streak.counts(), (1, 1));

    // A different attack motion in the same status opens another move.
    frame(&mut streak, 3, 4, 0.0, false, &[]);
    frame(&mut streak, 3, 4, 4.0, true, &[]);
    streak.hit(P1, P1);
    assert_eq!(streak.counts(), (2, 2));
}

#[test]
fn whiff_resets_current_and_keeps_best() {
    let mut streak = live();
    jab(&mut streak);
    jab(&mut streak);
    frame(&mut streak, 3, 3, 3.0, true, &[]);
    frame(&mut streak, 3, 3, 5.0, false, &[]);
    assert_eq!(streak.counts(), (2, 2), "recovery is still part of the attack");
    frame(&mut streak, 0, 0, 0.0, false, &[]);
    assert_eq!(streak.counts(), (0, 2));
    jab(&mut streak);
    assert_eq!(streak.counts(), (1, 2));
}

#[test]
fn expiring_projectile_is_a_delayed_whiff() {
    let mut streak = live();
    jab(&mut streak);
    frame(&mut streak, 4, 4, 6.0, false, &[(WEAPON, true), (WEAPON2, true)]);
    frame(&mut streak, 0, 0, 0.0, false, &[(WEAPON, false), (WEAPON2, true)]);
    frame(&mut streak, 0, 0, 1.0, false, &[(WEAPON2, false)]);
    assert_eq!(streak.counts(), (1, 1), "an inactive hitbox is not expiry");
    frame(&mut streak, 0, 0, 2.0, false, &[]);
    assert_eq!(streak.counts(), (0, 1));
}

#[test]
fn projectile_hit_counts_once() {
    let mut streak = live();
    frame(&mut streak, 4, 4, 6.0, false, &[(WEAPON, true), (WEAPON2, true)]);
    frame(&mut streak, 0, 0, 0.0, false, &[(WEAPON, true), (WEAPON2, true)]);
    streak.hit(P1, WEAPON);
    streak.hit(P1, WEAPON2);
    assert_eq!(streak.counts(), (1, 1));
    frame(&mut streak, 0, 0, 1.0, false, &[]);
    assert_eq!(streak.counts(), (1, 1));
}

#[test]
fn body_and_projectile_are_one_move() {
    let mut streak = live();
    frame(&mut streak, 4, 4, 4.0, true, &[]);
    streak.hit(P1, P1);
    frame(&mut streak, 4, 4, 6.0, false, &[(WEAPON, true)]);
    frame(&mut streak, 0, 0, 0.0, false, &[(WEAPON, true)]);
    streak.hit(P1, WEAPON);
    assert_eq!(streak.counts(), (1, 1));
}

#[test]
fn no_attack_ignores_grabs_dodges_and_movement() {
    let mut streak = live();
    jab(&mut streak);
    for status in 30..34 {
        frame(&mut streak, status, status as u64, 0.0, false, &[(WEAPON, false)]);
    }
    frame(&mut streak, 0, 0, 0.0, false, &[]);
    assert_eq!(streak.counts(), (1, 1));
}

#[test]
fn round_restart_keeps_session_best() {
    let mut streak = live();
    jab(&mut streak);
    jab(&mut streak);
    frame(&mut streak, 4, 4, 6.0, false, &[(WEAPON, true)]);
    streak.restart(false);
    assert_eq!(streak.counts(), (0, 2));
    jab(&mut streak);
    assert_eq!(streak.counts(), (0, 2));
    streak.restart(true);
    jab(&mut streak);
    assert_eq!(streak.counts(), (1, 2));
}

#[test]
fn status_preserving_restart_ends_prior_move() {
    let mut streak = live();
    jab(&mut streak);
    frame(&mut streak, 3, 3, 14.0, true, &[]);
    frame(&mut streak, 3, 3, 0.0, false, &[]);
    assert_eq!(streak.counts(), (0, 1));
    frame(&mut streak, 3, 3, 4.0, true, &[]);
    streak.hit(P1, P1);
    assert_eq!(streak.counts(), (1, 1));
}

#[test]
fn a_delayed_article_keeps_its_spawning_move() {
    let mut streak = live();
    frame(&mut streak, 4, 4, 4.0, true, &[(WEAPON, false)]);
    streak.hit(P1, P1);
    frame(&mut streak, 0, 0, 0.0, false, &[(WEAPON, false)]);
    frame(&mut streak, 3, 3, 2.0, true, &[(WEAPON, true)]);
    streak.hit(P1, WEAPON);
    assert_eq!(streak.counts(), (1, 1));
    streak.hit(P1, P1);
    assert_eq!(streak.counts(), (2, 2));
}

#[test]
fn final_sample_can_credit_native_hit_before_projectile_expiry() {
    let mut streak = live();
    frame(&mut streak, 4, 4, 4.0, false, &[(WEAPON, true)]);
    let body = streak.begin(P1, Motion { status: 0, kind: 0, frame: 0.0 }, false);
    streak.hit(P1, WEAPON);
    streak.end(body);
    assert_eq!(streak.counts(), (1, 1));
}

#[test]
fn disc_spends_only_the_winning_issuer() {
    for enabled in [false, true] {
        let mut s = Streak::EMPTY;
        s.restart(enabled);
        let tilt = Motion { status: 3, kind: 4, frame: 7.0 };
        let body = s.begin(P1, tilt, true);
        s.projectile(body, WEAPON, || true);
        s.projectile(body, WEAPON2, || true);
        let w = s.plain_disc(body, || Some(0.3), None, false, |_| unreachable!()).unwrap();
        assert_eq!(w.0.source, P1);
        assert!(s.plain_disc(body, || None, None, true, |_| Some((WEAPON2, 1.))).is_none());
        s.end_disc(body, |_| true);
        s.begin(P1, Motion { frame: 13.0, ..tilt }, false);
        s.end_disc(body, |_| true); // Live article with no observed damaging slot.
        s.begin(P1, Motion { frame: 21.0, ..tilt }, true);
        assert!(!s.egg_available(body));
        s.begin(P1, Motion { frame: 1.0, ..tilt }, true);
        assert!(s.egg_available(body));
        s.end_disc(body, |id| id != WEAPON);
        assert_eq!(s.plain_disc(body, || None, None, true, |_| Some((WEAPON2, 1.))).unwrap().0.source, WEAPON2);
        assert!(!s.egg_available(body));
        assert_eq!(s.counts(), (0, 0)); // The disc allowance never awards a streak.
    }
}

#[test]
fn disc_roles_survive_pair_replacement() {
    let tilt = Motion { status: 3, kind: 4, frame: 7. };
    for on in [false, true] {
        let mut s = Streak::EMPTY;
        s.restart(on);
        for (partner, life) in [(false, 31), (true, 32), (false, 41), (true, 42)] {
            let index = s.begin_disc(partner, life, 0, tilt, true);
            assert!(s.plain_disc(index, || Some(1.), None, false, |_| None).is_some());
        }
        for (partner, life) in [(false, 41), (true, 42)] {
            let index = s.begin_disc(partner, life, 0, Motion { frame: 8., ..tilt }, true);
            assert!(!s.egg_available(index));
        }
    }
}

#[test]
fn disc_identity_lifecycle() {
    let mut s = live();
    let tilt = Motion { status: 3, kind: 4, frame: 7.0 };
    for (life, restore) in [(u64::from(P1), 0), (u64::from(P1), 1), (u64::from(P1) + (1 << 32), 1)] {
        let body = s.begin_disc(false, life, restore, tilt, true);
        assert!(s.plain_disc(body, || None, None, false, |_| Some((WEAPON, 1.))).is_some());
        s.begin_disc(false, life, restore, tilt, true);
        assert!(!s.egg_available(body));
    }
    s.restart(false);
    let body = s.begin(P1, tilt, true);
    assert!(s.egg_available(body));
}

#[test]
fn helper_rollover() {
    use crate::model::eggs::TargetEvent::{Hit, Pending, Recovered};
    let m = Motion { kind: 3, status: 3, frame: 9. };
    for (spent,event) in [(false,Hit),(false,Pending),(true,Hit)] {
        let mut s = live();
        let first = s.begin_disc(false, P1.into(), 2, Motion { kind: 1, ..m }, true);
        let opener = s.plain_disc(first, || Some(0.2), None, false, |_| None).unwrap();
        s.finish_disc(10, Hit, Some(opener.0));
        assert_eq!(s.counts(), (1,1));
        let i = s.begin_disc(false, P1.into(), 2, m, true);
        if spent {
            let w = s.plain_disc(i, || Some(0.4), None, false, |_| None).unwrap();
            s.finish_disc(11, Hit, Some(w.0));
        }
        s.helper_damage(11, i, P1, PositiveDamage::checked(2., 4.).unwrap());
        s.begin_disc(false, P1.into(), 2, Motion { frame: 1., ..m }, true);
        let h = s.read_helper(true, 11, |_| unreachable!());
        let w = s.plain_disc(i, || None, h, false, |_| None);
        assert_eq!(w.is_some(), !spent);
        if let Some(w) = w { s.finish_disc(12, event, Some(w.0)); }
        if event == Pending { assert_eq!(s.counts(), (1,1)); s.finish_disc(12, Recovered, None); }
        assert_eq!(s.counts(), (2,2), "credit the issuing family exactly once");
        assert!(s.read_helper(true, 11, |_| unreachable!()).is_none());
        let fresh = s.plain_disc(i, || Some(0.1), None, false, |_| None).expect("new move's own allowance");
        s.finish_disc(13, Hit, Some(fresh.0));
        assert_eq!(s.counts(), (3,3), "new move's own streak credit");
    }
}

#[test]
fn ignored_helper_body_matches_no_contact_through_rollover() {
    use crate::model::{eggs::TargetEvent::Hit, hitbox::FighterGenerations};
    let lives = FighterGenerations::new();
    let life = lives.stamp(P1).unwrap().bits();
    let m = Motion { status: 3, kind: 6, frame: 4. };
    let history = |contact| {
        let mut s = live();
        let b = s.begin_disc(false, life, 0, Motion { kind: 5, ..m }, false);
        s.projectile(b, WEAPON, || true);
        s.begin_disc(false, life, 0, m, false);
        let old = s.plain_disc(b, || None, None, false, |_| Some((WEAPON, 1.))).unwrap().0;
        s.finish_disc(8, Hit, Some(old));
        assert_eq!(s.counts(), (1, 1));
        assert!(!s.egg_available(b));
        if contact {
            s.observe_helper((false, life, 0), m, 8, P1, PositiveDamage::checked(0., 1.).unwrap(), &lives);
        }
        let h = s.read_helper(true, 8, |_| unreachable!());
        assert!(h.is_none());
        assert!(s.plain_disc(b, || None, h, false, |_| None).is_none());
        s.begin_disc(false, life, 0, Motion { frame: 5., ..m }, false);
        s.end(b);
        s.begin_disc(false, life, 0, Motion { kind: 7, ..m }, false);
        assert!(s.egg_available(b));
        s.counts()
    };
    let miss = history(false);
    assert_eq!(miss, (1, 1));
    assert_eq!(history(true), miss);
}

#[test]
fn eligible_helper_body_credits_unsampled_slot() {
    use crate::model::{eggs::TargetEvent::Hit, hitbox::FighterGenerations};
    let lives = FighterGenerations::new();
    let life = lives.stamp(P1).unwrap().bits();
    let m = Motion { status: 3, kind: 6, frame: 4. };
    let mut s = live();
    let b = s.begin_disc(false, life, 0, m, true);
    let first = s.plain_disc(b, || Some(1.), None, false, |_| None).unwrap().0;
    s.finish_disc(8, Hit, Some(first));
    assert!(!s.egg_available(b));
    // The native event is the first observation of the next move, and its only damaging slot.
    s.observe_helper((false, life, 0), Motion { kind: 7, ..m }, 8, P1, PositiveDamage::checked(0., 1.).unwrap(), &lives);
    let h = s.read_helper(true, 8, |_| unreachable!());
    let winner = s.plain_disc(b, || None, h, false, |_| None).unwrap().0;
    s.finish_disc(9, Hit, Some(winner));
    assert!(!s.egg_available(b));
    assert_eq!(s.counts(), (2, 2));
}

#[test]
fn rolled_article_cannot_spend_the_move_at_read() {
    use crate::model::eggs::TargetEvent::Hit;
    let mut s = live();
    let m = Motion { status:3, kind:5, frame:8. };
    let b = s.begin_disc(false,P1.into(),0,m,true);
    s.projectile(b,WEAPON,|| true);
    s.begin_disc(false,P1.into(),0,Motion {kind:6,..m},false);
    s.helper_damage(7,b,WEAPON,PositiveDamage::checked(0.,1.).unwrap());
    s.begin_disc(false,P1.into(),0,Motion {kind:7,..m},true);
    let h = s.read_helper(true,7,|_| unreachable!());
    let w = s.plain_disc(b,|| None,h,false,|_| None).unwrap().0;
    s.finish_disc(8,Hit,Some(w));
    assert_eq!(s.counts(), (1,1));
    assert!(s.egg_available(b));
    let w = s.plain_disc(b,|| Some(0.5),None,false,|_| None).unwrap().0;
    s.finish_disc(9,Hit,Some(w));
    assert_eq!(s.counts(), (2,2));
}

#[test]
fn mixed_helper_sources() {
    for first in [WEAPON,P1] {
        let mut s = live();
        let i = s.begin_disc(false, P1.into(), 0, Motion { status: 1, kind: 8, frame: 7. }, true);
        let n = s.begin_disc(true, 17, 0, Motion { status: 1, kind: 8, frame: 7. }, true);
        s.plain_disc(i, || Some(0.2), None, false, |_| None).unwrap();
        for value in [0., -1., f32::NAN, f32::INFINITY, f32::EPSILON] {
            if let Some(damage) = PositiveDamage::checked(16., value) { s.helper_damage(7, n, WEAPON2, damage); }
        }
        assert!(s.read_helper(true, 7, |_| unreachable!()).is_none());
        s.helper_damage(7, if first == WEAPON { n } else { i }, first, PositiveDamage::checked(0., 4.).unwrap());
        s.helper_damage(7, i, P1, PositiveDamage::checked(4., 4.).unwrap());
        let native = s.read_helper(true, 7, |_| unreachable!());
        let result = s.plain_disc(i, || None, native, false, |_| None);
        assert_eq!(result.map(|w| (w.0.source,w.1,w.2)), (first == WEAPON).then_some((WEAPON,false,None)));
        s.finish_disc(8, crate::model::eggs::TargetEvent::Hit, result.map(|w| w.0));
        assert!(s.read_helper(true, 7, |_| unreachable!()).is_none());
        assert_eq!(s.egg_available(n), first != WEAPON);
    }
}

#[test]
fn helper_life_boundaries() {
    use crate::model::hitbox::FighterGenerations;
    let motion = Motion { kind: 5, status: 4, frame: 7. };
    let nana = 0x10001;
    for change in ["retired", "replaced", "restored", "new run key"] {
        let lives = FighterGenerations::new();
        let mut s = live();
        let p = s.begin_disc(false, lives.stamp(P1).unwrap().bits(), 0, motion, true);
        let n = s.begin_disc(true, lives.stamp(nana).unwrap().bits(), 0, motion, true);
        s.helper_damage(7, n, nana, PositiveDamage::checked(0., 1.).unwrap());
        assert!(s.read_helper(true, 7, |_| unreachable!()).is_some());
        let mut key = 7;
        match change {
            "retired" => lives.retire(nana), // no subsequent sample of the retired role
            "replaced" => { s.begin_disc(true, lives.stamp(nana+1).unwrap().bits(), 0, motion, true); }
            "restored" => { s.begin_disc(false, lives.stamp(P1).unwrap().bits(), 1, motion, true); }
            _ => key += 1 << 32, // same target serial, different Eggs generation
        }
        s.validate_helper(key, &lives);
        assert!(s.read_helper(true, key, |_| unreachable!()).is_none(), "{change}");
        s.helper_damage(key, p, P1, PositiveDamage::checked(1., 1.).unwrap());
        assert_eq!(s.read_helper(true, key, |_| unreachable!()).unwrap().source, P1, "{change}");
    }
}

#[test]
fn partner_helper_priority() {
    use crate::model::eggs::TargetEvent::Hit;
    let motion = Motion { kind: 5, status: 4, frame: 7. };
    let nana = 0x10001;
    for keeper_overlaps in [true, false] {
        let mut s = live();
        let p = s.begin_disc(false, P1.into(), 0, motion, true);
        let n = s.begin_disc(true, nana.into(), 0, motion, true);
        s.helper_damage(7, n, nana, PositiveDamage::checked(0., 1.).unwrap());
        // Even an authorized busy fallback must not displace a retained, eligible issuer.
        let native = s.read_helper(false, 7, |_| unreachable!());
        let (winner, melee, depth) = s.plain_disc(p, || keeper_overlaps.then_some(0.5), native, true, |deepest| {
            assert!(!keeper_overlaps && deepest);
            Some((WEAPON,1.5))
        }).unwrap();
        let (winner_id, loser_id, loser_body) = if keeper_overlaps { (P1,nana,n) } else { (nana,P1,p) };
        assert_eq!((winner.source, melee, depth), (winner_id, keeper_overlaps, Some(if keeper_overlaps { 0.5 } else { 1.5 })));
        s.finish_disc(8, Hit, Some(winner));
        assert_eq!(s.counts(), (1,1));
        assert_eq!(s.egg_available(p), !keeper_overlaps);
        let (loser,_,_) = s.plain_disc(loser_body, || Some(1.), None, false, |_| None).unwrap();
        assert_eq!(loser.source, loser_id);
        s.finish_disc(9, Hit, Some(loser));
        assert_eq!(s.counts(), (2,2), "independent credit for the other role's same-numbered serial");
    }
}

#[test]
fn impact_article_family() {
    use crate::model::eggs::TargetEvent::Hit;
    let motion = Motion { kind: 5, status: 4, frame: 7. };
    let sibling = WEAPON + (1 << 16); // Same instance bits, distinct full object ID.
    for known in [None, Some(0), Some(1)] {
        let mut s = live();
        let i = s.begin_disc(false, P1.into(), 0, motion, false);
        if known == Some(0) { s.projectile(i, WEAPON, || true); }
        s.begin_disc(false, P1.into(), 0, Motion { kind: 6, ..motion }, true);
        if known == Some(1) { s.projectile(i, WEAPON, || true); }
        s.projectile(i, sibling, || true);
        s.helper_damage(7, i, WEAPON, PositiveDamage::checked(0., 1.).unwrap());
        s.projectile(i, WEAPON, || true); // First ordinary sample of the unknown ID, after native impact.
        let native = s.read_helper(true, 7, |_| unreachable!());
        let (w,_,_) = s.plain_disc(i, || None, native, false, |_| unreachable!()).unwrap();
        assert_eq!(w.source, WEAPON);
        s.finish_disc(8, Hit, Some(w));
        let first = u32::from(known.is_some());
        assert_eq!(s.counts(), (first,first), "article's own credit: {known:?}");
        s.end_disc(i, |_| true);
        s.projectile(i, WEAPON, || true);
        s.helper_damage(8, i, WEAPON, PositiveDamage::checked(1., 1.).unwrap());
        assert!(s.read_helper(true, 8, |_| unreachable!()).is_none());
        assert!(!s.egg_available(i));
        assert!(s.plain_disc(i, || Some(1.), None, false, |_| unreachable!()).is_none());
        s.begin_disc(false, P1.into(), 0, Motion { kind: 7, ..motion }, true);
        let (body,_,_) = s.plain_disc(i, || Some(1.), None, false, |_| None).unwrap();
        s.finish_disc(9, Hit, Some(body));
        assert_eq!(s.counts(), (first+1,first+1), "new move receives its own credit: {known:?}");
        assert!(s.plain_disc(i, || None, None, false, |_| Some((sibling,1.))).is_none());
    }
}

#[test]
fn rapid_jab_phases_keep_one_disc_allowance() {
    let mut s = Streak::EMPTY;
    for (i, (name, frame)) in [("attack_100_start", 8.), ("attack_100", 1.),
            ("attack_100", 12.), ("attack_100", 0.), ("attack_100_end", 0.)].into_iter().enumerate() {
        let m = Motion { kind: crate::model::hash40::hash40(name), frame, status: 7 }.practice();
        let index = s.begin(P1, m, true);
        assert_eq!(s.plain_disc(index, || Some(1.), None, false, |_| None).is_some(), i == 0);
    }
}

#[test]
fn full_sample_never_blocks_a_new_articles_first_break() {
    let mut s = live();
    let index = s.begin(P1, Motion { status: 3, kind: 4, frame: 7. }, true);
    for n in 0..128 { s.projectile(index, WEAPON+n, || false); }
    for first in [true,false] {
        assert_eq!(s.plain_disc(index, || None, None, false, |_| Some((WEAPON+128,1.))).is_some(), first);
    }
}
}
