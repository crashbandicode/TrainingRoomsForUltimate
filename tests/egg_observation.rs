//! Exercise the same capture-lock, refresh and poll selection as the ordinary helper.
//! Only the native damage/last-source sample is supplied here; neither scorer has geometry.
#[path = "../src/runtime/features/lockon/observation.rs"]
mod observation;
use crate::model::hit_streak::{Motion, PositiveDamage, Streak};
use hos_lock::Mutex;
use observation::Observation;

const KEY: u64 = (22 << 32) | 9;
const ARTICLE: u32 = 0x1000_0049;
const MODULE: usize = 0x10000;
const TICKET: u32 = 18;

fn setup() -> (Observation, Mutex<Streak>, usize) {
    let obs = Observation::new();
    obs.publish(obs.revision(), KEY, TICKET, MODULE, 44);
    let mut streak = Streak::EMPTY;
    let body = streak.begin_disc(false, 5, 2, Motion { status: 3, kind: 6, frame: 7. }, true);
    (obs, Mutex::new(streak), body)
}

#[test]
fn held_capture_polls_once_for_this_target() {
    let (obs, run, body) = setup();
    let (s, key, _) = obs.receiver(MODULE, || TICKET).unwrap();
    let layout = run.lock();
    assert!(obs.capture(s, &run).is_none());
    drop(layout);
    assert!(!obs.take_missed(KEY + 1, TICKET));
    assert!(!obs.take_missed(KEY, TICKET + 2));
    let mut streak = run.lock();
    let mut polls = 0;
    let mut damage = 0.;
    for first in [true, false] {
        let h = streak.read_helper(!obs.take_missed(key, TICKET), key, |_| {
            polls += 1;
            crate::model::lockon::take_damage(&mut damage, 2.).then_some((body,ARTICLE))
        });
        let w = streak.plain_disc(body, || None, h, false, |_| None);
        assert_eq!(w.map(|w| w.0.source), first.then_some(ARTICLE));
        assert!(!streak.egg_available(body));
    }
    assert_eq!(polls, 1);
}

#[test]
fn busy_partner_hit_uses_polled_root_not_keeper() {
    let (obs, run, keeper) = setup();
    let n = run.lock().begin_disc(true, 17, 2, Motion {kind:4,status:3,frame:9.}, true);
    let (s,key,_) = obs.receiver(MODULE, || TICKET).unwrap();
    let layout = run.lock();
    assert!(obs.capture(s,&run).is_none());
    drop(layout);
    let mut g = run.lock();
    let h = g.read_helper(!obs.take_missed(key,TICKET), key, |_| Some((n,ARTICLE)));
    assert_eq!(g.plain_disc(keeper, || None, h, false, |_| None).unwrap().0.source, ARTICLE);
    assert!(g.egg_available(keeper));
    assert!(!g.egg_available(n));
}

#[test]
fn busy_refresh_keeps_capture_live() {
    let (obs, run, body) = setup();
    let layout = run.lock();
    let skipped = obs.refresh(obs.revision(), run.try_lock().map(|_| KEY), |a,b| *a == b);
    assert!(skipped.is_none());
    drop(layout);
    let (s, key, _) = obs.receiver(MODULE, || TICKET).expect("same live receiver after busy refresh");
    let mut g = obs.capture(s, &run).unwrap();
    g.helper_damage(key, body, ARTICLE, PositiveDamage::checked(0., 2.).unwrap());
    drop(g);
    let mut g = run.lock();
    let h = g.read_helper(!obs.take_missed(key, TICKET), key, |_| panic!("no miss: polling not permitted"));
    let w = g.plain_disc(body, || None, h, false, |_| None).unwrap();
    assert_eq!(w.0.source, ARTICLE);
    assert!(!g.egg_available(body));
}

#[test]
fn replacement_rejects_delayed_capture() {
    let (obs, run, _) = setup();
    let (s, _, _) = obs.receiver(MODULE, || TICKET).unwrap();
    assert!(obs.receiver(MODULE + 8, || TICKET).is_none());
    assert!(obs.receiver(MODULE, || TICKET + 2).is_none());
    let layout = run.lock();
    assert!(obs.capture(s, &run).is_none());
    // Same-target successful maintenance must not erase the outstanding miss either.
    let (_, same) = obs.refresh(s, Some(KEY), |a,b| *a == b).unwrap();
    obs.publish(same, KEY, TICKET, MODULE, 44);
    assert!(obs.take_missed(KEY, TICKET));
    assert!(obs.capture(s, &run).is_none());
    let (next_key, new) = obs.refresh(s, Some(KEY + 1), |a,b| *a == b).unwrap();
    assert!(obs.receiver(MODULE, || TICKET).is_none()); // before native retire/create
    obs.publish(new, next_key, TICKET + 2, MODULE, 45); // reuse the old address
    assert!(obs.capture(s, &run).is_none()); // late event for the retired slot
    assert!(!obs.take_missed(next_key, TICKET + 2));
    let (next, k, id) = obs.receiver(MODULE, || TICKET + 2).unwrap();
    assert_eq!((k, id), (next_key, 45));
    obs.revoke(); // teardown during refresh; its publisher may not resurrect it
    obs.publish(next, next_key, TICKET + 2, MODULE, 45);
    assert!(obs.receiver(MODULE, || TICKET + 2).is_none());
    drop(layout);
    assert!(obs.capture(s, &run).is_none()); // old source cannot write a normal receipt either
}

#[test]
fn retained_receipt_precedes_missed_last_source() {
    let (obs, run, body) = setup();
    let (s, key, _) = obs.receiver(MODULE, || TICKET).unwrap();
    obs.capture(s, &run).unwrap().helper_damage(key, body, ARTICLE, PositiveDamage::checked(0., 2.).unwrap());
    let layout = run.lock();
    assert!(obs.capture(s, &run).is_none()); // a later source hit during the layout read
    drop(layout);
    let mut g = run.lock();
    let missed = obs.take_missed(key, TICKET);
    assert!(missed);
    let h = g.read_helper(!missed, key, |_| panic!("the earlier eligible receipt is known"));
    let winner = g.plain_disc(body, || None, h, false, |_| None).unwrap();
    assert_eq!(winner.0.source, ARTICLE);
    assert!(!g.egg_available(body));
}

#[test]
fn reinitialised_issuer_does_not_inherit_busy_damage() {
    use crate::model::hitbox::FighterGenerations;
    let (obs, run, body) = setup();
    let lives = FighterGenerations::new(); let old = lives.stamp(5).unwrap();
    let layout = run.lock(); let (s, _, _) = obs.receiver(MODULE, || TICKET).unwrap();
    assert!(obs.capture(s, &run).is_none()); // Old body's native damage, positive while busy.
    lives.retire(5); obs.forget_missed();
    assert!(obs.capture(s, &run).is_none()); // Also reject an in-flight pre-retirement publisher.
    drop(layout);
    let mut g = run.lock(); let new = lives.stamp(5).unwrap(); assert_ne!(old, new);
    assert_eq!(body, g.begin_disc(false, new.bits(), 2, Motion {status:3,kind:6,frame:7.}, true));
    let h = g.read_helper(!obs.take_missed(KEY,TICKET), KEY, |_| panic!("old baseline cannot charge new life"));
    assert!(g.plain_disc(body, || None, h, false, |_| None).is_none()); assert!(g.egg_available(body));
    let (fresh, _, _) = obs.receiver(MODULE, || TICKET).unwrap(); assert_ne!(s,fresh);
    assert!(obs.capture(fresh,&run).is_none()); // A genuine later positive hit from the new body.
    let h = g.read_helper(!obs.take_missed(KEY,TICKET),KEY, |_| Some((body,5)));
    assert_eq!(g.plain_disc(body, || None, h, false, |_| None).unwrap().0.source,5);
    assert!(!g.egg_available(body)); assert!(!obs.take_missed(KEY,TICKET));
}
