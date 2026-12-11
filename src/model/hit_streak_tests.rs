lib_unit_tests! {
use super::{Motion, Streak};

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
        // Both projectiles overlap. Looking at both must not spend the runner-up.
        for id in [WEAPON, WEAPON2] { assert!(s.egg_available(body, id, false)); }
        assert!(s.egg_available(body, WEAPON2, true));
        assert!(s.egg_available(body, P1, true));
        assert!(!s.egg_available(body, WEAPON2, false));
        assert!(s.egg_available(body, WEAPON, true));
        s.end_disc(body, |_| true);
        s.begin(P1, Motion { frame: 13.0, ..tilt }, false);
        s.end_disc(body, |_| true); // Live article with no observed damaging slot.
        s.begin(P1, Motion { frame: 21.0, ..tilt }, true);
        for id in [P1, WEAPON, WEAPON2] { assert!(!s.egg_available(body, id, false)); }
        s.begin(P1, Motion { frame: 1.0, ..tilt }, true);
        assert!(s.egg_available(body, P1, false));
        s.end_disc(body, |id| id != WEAPON);
        assert!(s.egg_available(body, WEAPON, false));
        assert!(!s.egg_available(body, WEAPON2, false));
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
            assert!(s.egg_available(index, life as u32, true));
        }
        for (partner, life) in [(false, 41), (true, 42)] {
            let index = s.begin_disc(partner, life, 0, Motion { frame: 8., ..tilt }, true);
            assert!(!s.egg_available(index, life as u32, false));
        }
    }
}

#[test]
fn disc_identity_lifecycle() {
    let mut s = live();
    let tilt = Motion { status: 3, kind: 4, frame: 7.0 };
    for (life, restore) in [(u64::from(P1), 0), (u64::from(P1), 1), (u64::from(P1) + (1 << 32), 1)] {
        let body = s.begin_disc(false, life, restore, tilt, true);
        for id in [P1, WEAPON] { assert!(s.egg_available(body, id, true)); }
        s.begin_disc(false, life, restore, tilt, true);
        for id in [P1, WEAPON] { assert!(!s.egg_available(body, id, false)); }
    }
    s.restart(false);
    let body = s.begin(P1, tilt, true);
    for id in [P1, WEAPON] { assert!(s.egg_available(body, id, false)); }
}

#[test]
fn helper_rollover() {
    use crate::model::eggs::TargetEvent::{Hit, Pending, Recovered};
    let m = Motion { kind: 3, status: 3, frame: 9. };
    for (spent,event) in [(false,Hit),(false,Pending),(true,Hit)] {
        let mut s = live();
        let first = s.begin_disc(false, P1.into(), 2, Motion { kind: 1, ..m }, true);
        let opener = s.plain_disc(first, || Some(0.2), None, false, |_,_| None).unwrap();
        s.finish_disc(10, Hit, Some((first,opener.0)));
        assert_eq!(s.counts(), (1,1));
        let i = s.begin_disc(false, P1.into(), 2, m, true);
        if spent {
            let w = s.plain_disc(i, || Some(0.4), None, false, |_,_| None).unwrap();
            s.finish_disc(11, Hit, Some((i,w.0)));
        }
        s.helper_damage(11, i, P1, (2., 4.));
        s.begin_disc(false, P1.into(), 2, Motion { frame: 1., ..m }, true);
        let h = s.read_helper(true, 11, i, || unreachable!());
        let w = s.plain_disc(i, || None, h, false, |_,_| None);
        assert_eq!(w.is_some(), !spent);
        if let Some(w) = w { s.finish_disc(12, event, Some((i,w.0))); }
        if event == Pending { assert_eq!(s.counts(), (1,1)); s.finish_disc(12, Recovered, None); }
        assert_eq!(s.counts(), (2,2), "credit the issuing family exactly once");
        assert!(s.read_helper(true, 11, i, || unreachable!()).is_none());
        let fresh = s.plain_disc(i, || Some(0.1), None, false, |_,_| None).expect("new move's own allowance");
        s.finish_disc(13, Hit, Some((i,fresh.0)));
        assert_eq!(s.counts(), (3,3), "new move's own streak credit");
    }
}

#[test]
fn mixed_helper_sources() {
    for first in [WEAPON,P1] {
        let mut s = live();
        let i = s.begin_disc(false, P1.into(), 0, Motion { status: 1, kind: 8, frame: 7. }, true);
        s.plain_disc(i, || Some(0.2), None, false, |_,_| None).unwrap();
        for value in [0., -1., f32::NAN, f32::INFINITY, f32::EPSILON] { s.helper_damage(7, i, WEAPON2, (16., value)); }
        assert!(s.read_helper(true, 7, i, || unreachable!()).is_none());
        s.helper_damage(7, i, first, (0., 4.));
        s.helper_damage(7, i, P1, (4., 4.));
        let native = s.read_helper(true, 7, i, || unreachable!());
        let result = s.plain_disc(i, || None, native, false, |_,_| None);
        assert_eq!(result.map(|w| (w.0.source,w.1,w.2)), (first == WEAPON).then_some((WEAPON,false,None)));
        s.finish_disc(8, crate::model::eggs::TargetEvent::Hit, result.map(|w| (i,w.0)));
        assert!(s.read_helper(true, 7, i, || unreachable!()).is_none());
        assert_eq!(s.egg_available(i, WEAPON, false), first != WEAPON);
    }
}

#[test]
fn rapid_jab_phases_keep_one_disc_allowance() {
    let mut s = Streak::EMPTY;
    for (i, (name, frame)) in [("attack_100_start", 8.), ("attack_100", 1.),
            ("attack_100", 12.), ("attack_100", 0.), ("attack_100_end", 0.)].into_iter().enumerate() {
        let m = Motion { kind: crate::model::hash40::hash40(name), frame, status: 7 }.practice();
        let index = s.begin(P1, m, true);
        assert_eq!(s.egg_available(index, P1, true), i == 0);
    }
}

#[test]
fn full_sample_never_blocks_a_new_articles_first_break() {
    let mut s = live();
    let index = s.begin(P1, Motion { status: 3, kind: 4, frame: 7. }, true);
    for n in 0..128 { s.projectile(index, WEAPON+n, || false); }
    // No available slot: fail open, even on repeat. A tracked sibling still gets exactly one.
    assert!(s.egg_available(index, WEAPON+128, true));
    assert!(s.egg_available(index, WEAPON+128, false));
    assert!(s.egg_available(index, WEAPON, true));
    assert!(!s.egg_available(index, WEAPON, false));
}
}
