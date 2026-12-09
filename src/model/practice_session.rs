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
const RETIRING_DESTROYED: u64 = RETIRING | 1;
const MASK: u64 = 7;
// The session word leaves a byte for an atomic request carried with its origin.
const DATA: u64 = 0xff << 3;
const GENERATION: u64 = 1 << 11;
// Only a retiring clock uses the low two data bits for a queued scene. A separate bit
// remembers any first-player initialization, even when a subsequent gap cancels that scene.
const QUEUED_SCENE: u64 = 3 << 3;
const REPLACED_PLAYER: u64 = 1 << 5;
// The clock's modal bits do not overlap its queued scene or replacement flag.
const PANEL_VISIBLE: u64 = 1 << 6;
const PANEL_ENTERED: u64 = 1 << 7;
const PANEL_BITS: u64 = PANEL_VISIBLE | PANEL_ENTERED;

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

    pub fn generation(self) -> u64 { self.0 / GENERATION }
}

/// Snapshot taken *before* reading native state, so a callback interrupted by
/// an owner destruction cannot subsequently reopen the destroyed session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Observation(u64, Option<u64>);

impl Observation {
    pub fn generation(self) -> u64 { self.0 / GENERATION }

    /// Closing, replacing P1 and a modal handoff are not stable windows for a background save.
    pub fn settled(self) -> bool { self.0 & DATA == 0 && matches!(self.0 & MASK, CLOSED | DESTROYED | TRAINING | WAITING) }

    pub fn session(self) -> Option<Session> {
        if self.0 & PANEL_BITS != 0 { return None; }
        self.active_owner()
    }

    // Departure still needs the original receipt after the panel suspends it.
    fn active_owner(self) -> Option<Session> {
        match self.0 & MASK {
            TRAINING | WAITING => Some(Session(self.0 & !DATA)),
            _ => None,
        }
    }
}

/// Only the thread that closed admission receives this receipt. It finishes the
/// synchronous end dispatch before any thread can open the next session.
pub struct Departure { pub owner: Session, retiring: u64, next: u64 }

// A positively sampled new player can arrive while an old reset is finishing its model writes.
const PENDING_TRAINING: u64 = 6;
const PENDING_WAITING: u64 = 7;

pub struct PracticeClock { state: AtomicU64, resets: AtomicU64, destructions: AtomicU64 }

pub struct ResetDispatch<'a>(&'a PracticeClock);
impl Drop for ResetDispatch<'_> {
    fn drop(&mut self) {
        if self.0.resets.fetch_sub(1, Ordering::AcqRel) == 1 { self.0.admit_pending(); }
    }
}

impl PracticeClock {
    pub const fn new() -> Self { Self { state: AtomicU64::new(CLOSED), resets: AtomicU64::new(0), destructions: AtomicU64::new(0) } }

    /// Keep successor admission pending through every plugin cleanup in the original P1 entry destructor.
    pub fn destructor_dispatch(&self) -> ResetDispatch<'_> {
        self.resets.fetch_add(1, Ordering::AcqRel);
        ResetDispatch(self)
    }

    /// Departure still closes immediately. Only admission of the next owner waits for an already-executing
    /// reset to leave its shared model fields. A native initialization observed meanwhile is retained.
    pub fn reset_dispatch(&self, owner: Session) -> Option<ResetDispatch<'_>> {
        let guard = self.destructor_dispatch();
        // Publish the new count into the clock's modification order before a later departure.
        (self.state.fetch_add(0, Ordering::AcqRel) == owner.0).then_some(guard)
    }

    /// Publish a short group of shared fields for their producer. If departure won during
    /// the writes, retract them before a successor can use those same fields. Both callbacks
    /// must be nonblocking; preparing the publication belongs outside this dispatch.
    pub fn publish_for(&self, owner: Session, publish: impl FnOnce(), retract: impl FnOnce()) -> bool {
        let Some(_dispatch) = self.reset_dispatch(owner) else { return false };
        publish();
        // An RMW orders the writes before a later departure, or observes an earlier one.
        if self.state.fetch_add(0, Ordering::AcqRel) == owner.0 { return true; }
        retract();
        false
    }

    fn admit_pending(&self) {
        let _ = self.state.fetch_update(Ordering::AcqRel, Ordering::Acquire, |word| {
            let phase = match word & MASK { PENDING_TRAINING => TRAINING, PENDING_WAITING => WAITING, _ => return None };
            (word & PANEL_BITS == 0 && self.resets.load(Ordering::Acquire) == 0).then_some((word & !MASK) | phase)
        });
    }

    pub fn observe(&self) -> Observation {
        let destruction = self.destructions.load(Ordering::Acquire);
        let word = self.state.load(Ordering::Acquire);
        let retiring = matches!(word & MASK, RETIRING | RETIRING_DESTROYED);
        Observation(word, retiring.then_some(destruction))
    }

    pub fn current(&self) -> Option<Session> { Observation(self.state.load(Ordering::Acquire), None).session() }

    pub fn controller_panel_blocks(&self) -> bool {
        self.state.load(Ordering::Acquire) & PANEL_BITS != 0
    }

    /// The UI thread reports the stock panel. Keep its entry until the game
    /// thread retires the receipt, even if the panel goes away first.
    /// Returns whether the panel just became visible during admitted practice.
    pub fn observe_controller_panel(&self, visible: bool) -> bool {
        self.state.fetch_update(Ordering::AcqRel, Ordering::Acquire, |word| {
            if (word & PANEL_VISIBLE != 0) == visible { return None; }
            if !visible { return Some(word & !PANEL_VISIBLE); }
            let entered = if Observation(word, None).session().is_some() { PANEL_ENTERED } else { 0 };
            Some(word | PANEL_VISIBLE | entered)
        }).is_ok_and(|previous| visible && Observation(previous, None).session().is_some())
    }

    pub fn owns(&self, session: Session) -> bool {
        self.state.load(Ordering::Acquire) == session.0
    }

    /// A retiring session can still return its own native fields during synchronous end dispatch.
    pub fn retiring(&self, owner: Session) -> bool { self.retiring_word(owner).is_some() }

    fn retiring_word(&self, owner: Session) -> Option<u64> {
        let word = self.state.load(Ordering::Acquire);
        let identity = word & !DATA;
        let retiring = (owner.0 & !MASK).wrapping_add(GENERATION) | RETIRING;
        (identity == retiring || identity == (retiring | 1)).then_some(word)
    }

    /// A separately verified surviving object may be returned during P1 destruction, but a
    /// positively initialized replacement P1 ends that old object's scene lifetime.
    pub fn retiring_before_replacement(&self, owner: Session) -> bool {
        self.retiring_word(owner).is_some_and(|word| word & REPLACED_PLAYER == 0)
    }

    /// This departure can hand a borrowed fighter field back before admitting another owner.
    pub fn retiring_without_destruction(&self, owner: Session) -> bool {
        let retiring = (owner.0 & !MASK).wrapping_add(GENERATION) | RETIRING;
        self.state.load(Ordering::Acquire) & !PANEL_BITS == retiring
    }

    /// A callback already using this owner can finish a hand-back after a mode-only close.
    /// Another admission, or the P1 destructor even at the same address, changes the word.
    pub fn closed_without_destruction(&self, owner: Session) -> bool {
        self.state.load(Ordering::Acquire) & !PANEL_BITS == (owner.0 & !MASK).wrapping_add(GENERATION)
    }

    fn change(&self, from: Observation, phase: u64) -> Option<u64> {
        let next = (from.0 & !MASK).wrapping_add(GENERATION) | phase;
        self.state.compare_exchange(from.0, next, Ordering::AcqRel, Ordering::Acquire).ok().map(|_| next)
    }

    /// Called by a poll or fighter callback. After the P1 destructor a poll can
    /// still see the dying entry at its old address. Only a gap or a fresh P1
    /// initialization allows another admission.
    pub fn sample(&self, before: Observation, eligible: Option<Scene>, player_present: bool, initialized: bool) -> Option<Departure> {
        let phase = before.0 & MASK;
        let desired = match eligible.filter(|_| player_present) {
            Some(Scene::Training) => TRAINING,
            Some(Scene::Lobby) => WAITING,
            None => CLOSED,
        };
        if phase == RETIRING || phase == (RETIRING | 1) {
            // Only the P1-init callback can admit a queued scene. A gap or destructor cancels
            // that admission, but cannot make the previous P1's scene objects eligible again.
            let seen = before.0 & QUEUED_SCENE;
            let next = if initialized { desired << 3 } else if seen == desired << 3 { seen } else { 0 };
            let replaced = if initialized { REPLACED_PLAYER } else { before.0 & REPLACED_PLAYER };
            let queued = QUEUED_SCENE | REPLACED_PLAYER;
            if next | replaced != before.0 & queued {
                let base = before.0 & !(DATA | MASK);
                let _ = self.state.fetch_update(Ordering::AcqRel, Ordering::Acquire, |word| {
                    if before.1.is_some_and(|d| self.destructions.load(Ordering::Acquire) != d) { return None; }
                    if word & !PANEL_BITS == before.0 & !PANEL_BITS {
                        return Some((word & !queued) | next | replaced);
                    }
                    // End dispatch finished during the on-init's native reads. Only the same completed
                    // departure and the very same unbroken P1 lifetime may finish that admission.
                    let identity = word & !PANEL_BITS;
                    if initialized && before.1.is_some() && (identity == base || identity == (base | DESTROYED)) {
                        let pending = base | (word & PANEL_VISIBLE);
                        return Some(match desired {
                            TRAINING => pending | PENDING_TRAINING, WAITING => pending | PENDING_WAITING,
                            _ => word.wrapping_add(GENERATION),
                        });
                    }
                    None
                });
                self.admit_pending();
            }
            return None;
        }
        let blocked = before.0 & PANEL_BITS != 0;
        if phase == desired && (!blocked || phase == CLOSED) { return None; }
        if before.active_owner().is_some() {
            return self.end(before, CLOSED);
        }
        if phase == DESTROYED && desired != CLOSED && !initialized { return None; }
        let pending = if desired == TRAINING { PENDING_TRAINING } else { PENDING_WAITING };
        if desired == CLOSED || (!blocked && self.resets.load(Ordering::Acquire) == 0) {
            self.change(before, desired);
        } else {
            if phase != pending { self.change(before, pending); }
            // The last reset may have dropped between testing the count and recording this initialization.
            self.admit_pending();
        }
        None
    }

    pub fn player_destroyed(&self) -> Option<Departure> {
        self.destructions.fetch_add(1, Ordering::AcqRel);
        // A poll can open or close admission concurrently. Reapply destruction
        // to the word it published; no other thread's progress is required.
        let previous = self.state.fetch_update(Ordering::AcqRel, Ordering::Acquire, |word| {
            let phase = word & MASK;
            if phase == DESTROYED { return Some((word & !MASK).wrapping_add(GENERATION) | DESTROYED); }
            // A concurrent end still owns the cleanup. Setting its tombstone
            // must not release the barrier before that cleanup completes.
            if phase == RETIRING { return Some((word & !QUEUED_SCENE) | 1); }
            if phase == (RETIRING | 1) { return (word & QUEUED_SCENE != 0).then_some(word & !QUEUED_SCENE); }
            let phase = if Observation(word, None).active_owner().is_some() { RETIRING | 1 } else { DESTROYED };
            Some((word & !MASK).wrapping_add(GENERATION) | phase)
        }).ok()?;
        Observation(previous, None).active_owner().map(|owner| Departure {
            owner,
            retiring: (previous & !(MASK | DATA)).wrapping_add(GENERATION) | RETIRING_DESTROYED,
            next: DESTROYED,
        })
    }

    fn end(&self, before: Observation, next: u64) -> Option<Departure> {
        let owner = before.active_owner()?;
        self.change(before, RETIRING).map(|retiring| Departure { owner, retiring: retiring & !DATA, next })
    }

    pub fn finish(&self, departure: Departure) {
        let base = departure.retiring & !MASK;
        let _ = self.state.fetch_update(Ordering::AcqRel, Ordering::Acquire, |word| {
            let identity = word & !DATA;
            if identity != departure.retiring && identity != (base | RETIRING | 1) { return None; }
            let phase = match (word & QUEUED_SCENE) >> 3 {
                TRAINING => PENDING_TRAINING,
                WAITING => PENDING_WAITING,
                _ if identity == (base | RETIRING | 1) => DESTROYED,
                _ => departure.next,
            };
            // After a positively seen replacement disappears, a model-only close must not
            // certify the original fighter for a deferred actor or scene-object handback.
            let base = if matches!(phase, CLOSED | DESTROYED) && word & REPLACED_PLAYER != 0 {
                base.wrapping_add(GENERATION)
            } else { base };
            Some(base | phase | (word & PANEL_VISIBLE))
        });
        self.admit_pending();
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
        self.claim_if_empty(clock, origin, value);
    }

    pub fn claim_if_empty(&self, clock: &PracticeClock, origin: Session, value: u8) -> bool {
        let packed = origin.0 | (u64::from(value) << 3);
        self.0.fetch_update(Ordering::AcqRel, Ordering::Acquire, |word| {
            (clock.owns(origin) && (word & !DATA) != origin.0).then_some(packed)
        }).is_ok()
    }

    pub fn peek(&self, clock: &PracticeClock) -> Option<u8> {
        self.stamped(clock).map(|(_, value)| value)
    }

    pub fn peek_for(&self, clock: &PracticeClock, owner: Session) -> Option<u8> {
        self.stamped(clock).and_then(|(issued, value)| (issued == owner).then_some(value))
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

/// The recorder's latest HUD transition and its full playback duration. Only
/// publishers hold a short model dispatch guard; they never borrow the HUD queue.
pub struct PhaseNotice { owner: AtomicU64, event: AtomicU64 }

impl PhaseNotice {
    pub const fn new() -> Self { Self { owner: AtomicU64::new(0), event: AtomicU64::new(0) } }

    pub fn post(&self, clock: &PracticeClock, origin: Session, phase: u8, length: u16, force: bool) {
        let Some(_dispatch) = clock.reset_dispatch(origin) else { return };
        let fields = u64::from(phase) | (u64::from(length) << 8);
        let new_owner = self.owner.load(Ordering::Acquire) != origin.serial();
        let notify = !(new_owner && phase == 0 && !force);
        let _ = self.event.fetch_update(Ordering::AcqRel, Ordering::Acquire, |old| {
            (new_owner || force || old & 0xff_ffff != fields)
                .then(|| (old & !0x1ff_ffff).wrapping_add(1 << 25) | (u64::from(notify) << 24) | fields)
        });
        // The first value for B is installed before any reader can see ownership B.
        // A publisher for A must leave its dispatch before B can be admitted.
        self.owner.store(origin.serial(), Ordering::Release);
    }

    pub fn latest(&self, clock: &PracticeClock, origin: Session) -> Option<(u64, u8, u16, bool)> {
        if self.owner.load(Ordering::Acquire) != origin.serial() { return None; }
        let event = self.event.load(Ordering::Acquire);
        clock.owns(origin).then_some((event, event as u8, (event >> 8) as u16, event & (1 << 24) != 0))
    }
}

impl Default for PhaseNotice { fn default() -> Self { Self::new() } }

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

    #[test]
    fn controller_panel_preserves_replacement_but_defers_its_admission() {
        let scene = Scene::Training;
        let (clock, owner) = practice(scene);
        assert!(clock.observe_controller_panel(true));
        let end = clock.sample(clock.observe(), Some(scene), true, false).unwrap();
        assert!(clock.retiring_without_destruction(owner));
        clock.sample(clock.observe(), Some(Scene::Lobby), true, true);
        assert!(!clock.retiring_before_replacement(owner));
        clock.finish(end);
        assert_eq!(clock.current(), None);
        assert!(clock.controller_panel_blocks());

        clock.observe_controller_panel(false);
        clock.sample(clock.observe(), Some(Scene::Lobby), true, false);
        let fresh = clock.current().unwrap();
        assert_eq!(fresh.scene(), Scene::Lobby);
        assert_ne!(fresh, owner);
    }
}
