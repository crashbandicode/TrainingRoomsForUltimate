//! Lifetime shared by practice work posted on different threads.
use super::Scene;
use core::sync::atomic::{AtomicU64, Ordering};
use crate::model::lobby_flag;
pub const TRAINING_MODE: u32 = 0x0404_0000;
pub const TRAINING_MELEE: u8 = 0x20;

pub static PRACTICE: PracticeClock = PracticeClock::new();

pub fn eligible(native_training: bool, words: Option<lobby_flag::Scene>, waiting_active: bool) -> Option<Scene> {
    let words = words?;
    if native_training && words.initialized && words.mode == TRAINING_MODE && words.melee == TRAINING_MELEE {
        Some(Scene::Training)
    } else if waiting_active && lobby_flag::is_waiting_room(words) {
        Some(Scene::Lobby)
    } else {
        None
    }
}

const CLOSED: u64 = 0;
const TRAINING: u64 = 1;
const WAITING: u64 = 2;
const DESTROYED: u64 = 3;
const RETIRING: u64 = 4;
const MASK: u64 = 7;
// The session word leaves a byte for an atomic request carried with its origin.
const DATA: u64 = 0xff << 3;
// These two bits are only in the clock. Request mailboxes use their own byte.
const PANEL_VISIBLE: u64 = 1 << 3;
const PANEL_ENTERED: u64 = 1 << 4;
const PANEL_BITS: u64 = PANEL_VISIBLE | PANEL_ENTERED;
const GENERATION: u64 = 1 << 11;

/// A visible input pane on the stock controller-assignment layout is the modal.
pub fn controller_panel_visible(name: &[u8], input_visible: bool) -> bool {
    name == b"controller_entry" && input_visible
}

/// Opaque receipt captured where work originates. A receipt cannot be made by a consumer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Session(u64);

impl Session {
    pub fn scene(self) -> Scene {
        if self.0 & MASK == WAITING { Scene::Lobby } else { Scene::Training }
    }

    pub fn serial(self) -> u64 { self.0 }
}

/// Snapshot taken *before* reading native state, so a callback interrupted by
/// an owner destruction cannot subsequently reopen the destroyed session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Observation(u64);

impl Observation {
    pub fn session(self) -> Option<Session> {
        match self.0 & MASK {
            TRAINING | WAITING => Some(Session(self.0 & !PANEL_BITS)),
            _ => None,
        }
    }
}

/// Only the thread that closed admission receives this receipt. It finishes the
/// synchronous end dispatch before any thread can open the next session.
pub struct Departure { pub owner: Session, retiring: u64, next: u64 }

pub struct PracticeClock(AtomicU64);

impl PracticeClock {
    pub const fn new() -> Self { Self(AtomicU64::new(CLOSED)) }

    pub fn observe(&self) -> Observation { Observation(self.0.load(Ordering::Acquire)) }

    pub fn current(&self) -> Option<Session> {
        let observation = self.observe();
        if observation.0 & PANEL_BITS != 0 { return None; }
        observation.session()
    }

    pub fn controller_panel_blocks(&self) -> bool {
        self.observe().0 & PANEL_BITS != 0
    }

    /// The UI thread reports the stock panel. Keep its entry until the game
    /// thread retires the receipt, even if the panel goes away first.
    /// Returns whether the panel just became visible during admitted practice.
    pub fn observe_controller_panel(&self, visible: bool) -> bool {
        self.0.fetch_update(Ordering::AcqRel, Ordering::Acquire, |word| {
            if (word & PANEL_VISIBLE != 0) == visible { return None; }
            if !visible { return Some(word & !PANEL_VISIBLE); }
            let entered = if Observation(word).session().is_some() { PANEL_ENTERED } else { 0 };
            Some(word | PANEL_VISIBLE | entered)
        }).is_ok_and(|previous| visible && Observation(previous).session().is_some())
    }

    pub fn owns(&self, session: Session) -> bool {
        self.0.load(Ordering::Acquire) == session.0
    }

    fn change(&self, from: Observation, phase: u64) -> Option<u64> {
        let next = (from.0 & !MASK).wrapping_add(GENERATION) | phase;
        self.0.compare_exchange(from.0, next, Ordering::AcqRel, Ordering::Acquire).ok().map(|_| next)
    }

    /// Called by a poll or fighter callback. After the P1 destructor a poll can
    /// still see the dying entry at its old address. Only a gap or a fresh P1
    /// initialization allows another admission.
    pub fn sample(&self, before: Observation, eligible: Option<Scene>, player_present: bool, initialized: bool) -> Option<Departure> {
        let phase = before.0 & MASK;
        if phase & RETIRING != 0 { return None; }
        let blocked = before.0 & PANEL_BITS != 0;
        let desired = match eligible.filter(|_| player_present && !blocked) {
            Some(Scene::Training) => TRAINING,
            Some(Scene::Lobby) => WAITING,
            None => CLOSED,
        };
        if phase == desired { return None; }
        if before.session().is_some() {
            return self.end(before, CLOSED);
        }
        // Suppressed admission is not proof that the destroyed fighter disappeared.
        if phase != DESTROYED || (desired == CLOSED && (!blocked || !player_present))
            || (desired != CLOSED && initialized)
        {
            self.change(before, desired);
        }
        None
    }

    pub fn player_destroyed(&self) -> Option<Departure> {
        // A poll can open or close admission concurrently. Reapply destruction
        // to the word it published; no other thread's progress is required.
        let previous = self.0.fetch_update(Ordering::AcqRel, Ordering::Acquire, |word| {
            let phase = word & MASK;
            if phase == DESTROYED { return None; }
            // A concurrent end still owns the cleanup. Setting its tombstone
            // must not release the barrier before that cleanup completes.
            if phase == RETIRING { return Some(word | 1); }
            if phase == (RETIRING | 1) { return None; }
            let phase = if Observation(word).session().is_some() { RETIRING | 1 } else { DESTROYED };
            Some((word & !MASK).wrapping_add(GENERATION) | phase)
        }).ok()?;
        Observation(previous).session().map(|owner| Departure {
            owner,
            retiring: (previous & !MASK).wrapping_add(GENERATION) | RETIRING | 1,
            next: DESTROYED,
        })
    }

    fn end(&self, before: Observation, next: u64) -> Option<Departure> {
        let owner = before.session()?;
        self.change(before, RETIRING).map(|retiring| Departure { owner, retiring, next })
    }

    pub fn finish(&self, departure: Departure) {
        let retiring = departure.retiring & !PANEL_BITS;
        let base = retiring & !MASK;
        let _ = self.0.fetch_update(Ordering::AcqRel, Ordering::Acquire, |word| {
            let owner = word & !PANEL_BITS;
            let next = base | (word & PANEL_VISIBLE);
            if owner == (base | RETIRING | 1) { return Some(next | DESTROYED); }
            (owner == retiring).then_some(next | departure.next)
        });
    }
}

impl Default for PracticeClock {
    fn default() -> Self { Self::new() }
}

/// A one-element mailbox for small game requests. Even a post that resumes
/// after a new owner has posted cannot replace that newer owner's request.
pub struct Request(AtomicU64);

impl Request {
    pub const fn new() -> Self { Self(AtomicU64::new(0)) }

    pub fn post(&self, clock: &PracticeClock, origin: Session, value: u8) {
        let packed = origin.0 | (u64::from(value) << 3);
        let _ = self.0.fetch_update(Ordering::AcqRel, Ordering::Acquire, |_| {
            clock.owns(origin).then_some(packed)
        });
    }

    pub fn post_if_empty(&self, clock: &PracticeClock, origin: Session, value: u8) {
        let packed = origin.0 | (u64::from(value) << 3);
        let _ = self.0.fetch_update(Ordering::AcqRel, Ordering::Acquire, |word| {
            (clock.owns(origin) && (word & !DATA) != origin.0).then_some(packed)
        });
    }

    pub fn peek(&self, clock: &PracticeClock) -> Option<u8> {
        let word = self.0.load(Ordering::Acquire);
        let origin = clock.current()?;
        (origin.0 == word & !DATA).then_some(((word & DATA) >> 3) as u8)
    }

    pub fn take_if(&self, clock: &PracticeClock, accept: impl FnOnce(u8) -> bool) -> Option<u8> {
        let word = self.0.load(Ordering::Acquire);
        let origin = clock.current()?;
        let value = ((word & DATA) >> 3) as u8;
        if origin.0 != word & !DATA || !accept(value) { return None; }
        self.0.compare_exchange(word, 0, Ordering::AcqRel, Ordering::Acquire).ok()?;
        clock.owns(origin).then_some(value)
    }

    pub fn take(&self, clock: &PracticeClock) -> Option<u8> { self.take_if(clock, |_| true) }

    pub fn clear_for(&self, owner: Session) {
        let _ = self.0.fetch_update(Ordering::AcqRel, Ordering::Acquire, |word|
            (word & !DATA == owner.0).then_some(0));
    }

    pub fn clear(&self) { self.0.store(0, Ordering::Release); }
}

impl Default for Request {
    fn default() -> Self { Self::new() }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activity {
    Recording, Editors, Drills, Cpu, States, Games, GameSpeed, Input, Requests, Pilot, StageLoad, MatchReplayAndVault,
}

impl Activity {
    pub const ALL: [Self; 12] = [Self::Recording, Self::Editors, Self::Drills, Self::Cpu, Self::States,
        Self::Games, Self::GameSpeed, Self::Input, Self::Requests, Self::Pilot, Self::StageLoad, Self::MatchReplayAndVault];
}


#[cfg(test)]
mod controller_panel_tests {
    use super::*;

    fn practice(scene: Scene) -> (PracticeClock, Session) {
        let clock = PracticeClock::new();
        assert!(clock.sample(clock.observe(), Some(scene), true, true).is_none());
        let receipt = clock.current().unwrap();
        (clock, receipt)
    }

    #[test]
    fn only_the_live_native_controller_panel_takes_over() {
        assert!(controller_panel_visible(b"controller_entry", true));
        assert!(!controller_panel_visible(b"controller_entry", false));
        for name in [b"info_training".as_slice(), b"info_waiting", b"TrModPort", b"controller_entry_other"] {
            assert!(!controller_panel_visible(name, true));
        }
    }

    #[test]
    fn controller_panel_revokes_the_menu_before_the_game_poll() {
        for scene in [Scene::Training, Scene::Lobby] {
            let (clock, owner) = practice(scene);
            let menu = Request::new();
            menu.post(&clock, owner, 1);
            assert_eq!(menu.peek(&clock), Some(1));
            let before = clock.observe();
            assert!(clock.observe_controller_panel(true));
            assert!(!clock.observe_controller_panel(true));
            assert!(clock.controller_panel_blocks());
            assert_eq!(clock.current(), None);
            assert!(!clock.owns(owner));
            assert_eq!(menu.peek(&clock), None);
            assert!(clock.sample(before, Some(scene), true, false).is_none());

            let end = clock.sample(clock.observe(), Some(scene), true, false).unwrap();
            assert_eq!(end.owner, owner);
            assert!(clock.sample(clock.observe(), Some(scene), true, false).is_none());
            clock.finish(end);
            assert!(clock.sample(clock.observe(), Some(scene), true, false).is_none());
            assert_eq!(clock.current(), None);

            assert!(!clock.observe_controller_panel(false));
            assert!(clock.sample(clock.observe(), Some(scene), true, false).is_none());
            let fresh = clock.current().unwrap();
            assert_ne!(fresh, owner);
            menu.post(&clock, owner, 2);
            assert_eq!(menu.take(&clock), None);
        }
    }

    #[test]
    fn controller_panel_pulse_still_retires_the_old_receipt() {
        let scene = Scene::Training;
        let (clock, owner) = practice(scene);
        assert!(clock.observe_controller_panel(true));
        assert!(!clock.observe_controller_panel(false));
        assert!(clock.controller_panel_blocks());
        assert_eq!(clock.current(), None);

        let end = clock.sample(clock.observe(), Some(scene), true, false).unwrap();
        assert_eq!(end.owner, owner);
        // There is no second menu to close while the old receipt is retiring.
        assert!(!clock.observe_controller_panel(true));
        assert!(clock.controller_panel_blocks());
        clock.finish(end);
        assert!(clock.controller_panel_blocks());
        assert!(clock.sample(clock.observe(), Some(scene), true, false).is_none());
        assert_eq!(clock.current(), None);

        clock.observe_controller_panel(false);
        assert!(clock.sample(clock.observe(), Some(scene), true, false).is_none());
        assert_ne!(clock.current(), Some(owner));
        assert!(clock.current().is_some());
    }

    #[test]
    fn controller_panel_does_not_release_a_dying_fighter() {
        let scene = Scene::Training;
        let (clock, owner) = practice(scene);
        clock.observe_controller_panel(true);
        let end = clock.sample(clock.observe(), Some(scene), true, false).unwrap();
        assert_eq!(end.owner, owner);
        assert!(clock.player_destroyed().is_none());
        clock.observe_controller_panel(false);
        clock.finish(end);

        assert!(clock.sample(clock.observe(), Some(scene), true, false).is_none());
        assert_eq!(clock.current(), None);
        assert!(clock.sample(clock.observe(), Some(scene), true, true).is_none());
        assert!(clock.current().is_some());
    }
}
