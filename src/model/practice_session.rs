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
const GENERATION: u64 = 1 << 11;

/// Opaque receipt captured where work originates. A receipt cannot be made by a consumer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Session(u64);

impl Session {
    pub fn scene(self) -> Scene {
        if self.0 & MASK == WAITING { Scene::Lobby } else { Scene::Training }
    }

    pub fn serial(self) -> u64 { self.0 }

    pub fn generation(self) -> u64 { self.0 / GENERATION }
}

/// Snapshot taken *before* reading native state, so a callback interrupted by
/// an owner destruction cannot subsequently reopen the destroyed session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Observation(u64);

impl Observation {
    pub fn generation(self) -> u64 { self.0 / GENERATION }

    pub fn session(self) -> Option<Session> {
        match self.0 & MASK {
            TRAINING | WAITING => Some(Session(self.0)),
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

    pub fn current(&self) -> Option<Session> { self.observe().session() }

    pub fn owns(&self, session: Session) -> bool {
        self.0.load(Ordering::Acquire) == session.0
    }

    /// A retiring session can still return its own native fields during synchronous end dispatch.
    pub fn retiring(&self, owner: Session) -> bool {
        let word = self.0.load(Ordering::Acquire);
        let retiring = (owner.0 & !MASK).wrapping_add(GENERATION) | RETIRING;
        word == retiring || word == (retiring | 1)
    }

    /// This departure can hand a borrowed fighter field back before admitting another owner.
    pub fn retiring_without_destruction(&self, owner: Session) -> bool {
        let retiring = (owner.0 & !MASK).wrapping_add(GENERATION) | RETIRING;
        self.0.load(Ordering::Acquire) == retiring
    }

    /// A callback already using this owner can finish a hand-back after a mode-only close.
    /// Another admission, or the P1 destructor even at the same address, changes the word.
    pub fn closed_without_destruction(&self, owner: Session) -> bool {
        self.0.load(Ordering::Acquire) == (owner.0 & !MASK).wrapping_add(GENERATION)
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
        let desired = match eligible.filter(|_| player_present) {
            Some(Scene::Training) => TRAINING,
            Some(Scene::Lobby) => WAITING,
            None => CLOSED,
        };
        if phase == desired { return None; }
        if before.session().is_some() {
            return self.end(before, CLOSED);
        }
        if phase != DESTROYED || desired == CLOSED || initialized {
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
        let base = departure.retiring & !MASK;
        let _ = self.0.fetch_update(Ordering::AcqRel, Ordering::Acquire, |word| {
            if word == (base | RETIRING | 1) { return Some(base | DESTROYED); }
            (word == departure.retiring).then_some(base | departure.next)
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

    /// Retain the highest-priority request posted by this practice.
    pub fn post_max(&self, clock: &PracticeClock, origin: Session, value: u8) {
        let _ = self.0.fetch_update(Ordering::AcqRel, Ordering::Acquire, |word| {
            let previous = if word & !DATA == origin.0 { ((word & DATA) >> 3) as u8 } else { 0 };
            clock.owns(origin).then_some(origin.0 | (u64::from(value.max(previous)) << 3))
        });
    }

    pub fn post_if_empty(&self, clock: &PracticeClock, origin: Session, value: u8) {
        let packed = origin.0 | (u64::from(value) << 3);
        let _ = self.0.fetch_update(Ordering::AcqRel, Ordering::Acquire, |word| {
            (clock.owns(origin) && (word & !DATA) != origin.0).then_some(packed)
        });
    }

    pub fn peek(&self, clock: &PracticeClock) -> Option<u8> {
        self.stamped(clock).map(|(_, value)| value)
    }

    fn stamped(&self, clock: &PracticeClock) -> Option<(Session, u8)> {
        let word = self.0.load(Ordering::Acquire);
        let origin = clock.current()?;
        (origin.0 == word & !DATA).then_some((origin, ((word & DATA) >> 3) as u8))
    }

    /// A native recheck must return the issuer of the observed command, even if a new practice
    /// installed a visually identical command while the native predicate was running.
    pub fn live_owner(&self, clock: &PracticeClock, receipt: impl FnOnce() -> Option<Session>) -> Option<Session> {
        let (owner, _) = self.stamped(clock)?;
        (receipt() == Some(owner) && clock.owns(owner)).then_some(owner)
    }

    /// Change an existing request only while the same origin still owns it; return the preceding data.
    pub fn update(&self, clock: &PracticeClock, origin: Session, edit: impl Fn(u8) -> u8) -> Option<u8> {
        let previous = self.0.fetch_update(Ordering::AcqRel, Ordering::Acquire, |word| {
            if word & !DATA != origin.0 || !clock.owns(origin) { return None; }
            Some(origin.0 | (u64::from(edit(((word & DATA) >> 3) as u8)) << 3))
        }).ok()?;
        Some(((previous & DATA) >> 3) as u8)
    }

    pub fn take_if(&self, clock: &PracticeClock, accept: impl FnOnce(u8) -> bool) -> Option<u8> {
        let word = self.0.load(Ordering::Acquire);
        let origin = clock.current()?;
        let value = ((word & DATA) >> 3) as u8;
        if origin.0 != word & !DATA || !accept(value) { return None; }
        self.0.compare_exchange(word, 0, Ordering::AcqRel, Ordering::Acquire).ok()?;
        clock.owns(origin).then_some(value)
    }

    /// Consume only the command issued for this callback, even if another session has already posted.
    pub fn take_for(&self, clock: &PracticeClock, owner: Session) -> Option<u8> {
        self.take_if(clock, |_| clock.owns(owner))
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
