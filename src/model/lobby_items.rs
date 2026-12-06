//! Lobby Items (Phase 2 N11, `docs/ROADMAP.md`): the waiting-room practice's item spawner, pure half.
//!
//! The runtime hooks the spawner's own switch test (`main+0x15d9a80`, `cbz w8` on the spawner control's `+0x30` byte) and the
//! timed generator's lottery test (`main+0x15499b4`, `tbz w0,#0`; the spawner's switch doesn't gate that generator, #62): in a
//! qualified waiting scene with the row Off each hands the native a zero, so the native takes its own "off" or "lottery
//! declined" path.
//! Nothing is written to the game and nothing is restored: On is "leave the native alone". Items already on the stage are removed
//! once per Off edge, through the native removal, from Player 1's frame (never per frame, never inside the item manager's update).

/// Whether the spawner's switch reads as off this frame: only in a qualified waiting scene, only with the row Off.
pub const fn suppress(waiting: bool, on: bool) -> bool {
    waiting && !on
}

/// One removal per Off edge: the row turned Off in a waiting scene, or a waiting scene began with it Off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Removal {
    visit: u64,
    /// The row as last seen in this waiting scene; `None` outside one.
    last_on: Option<bool>,
    owed: bool,
}

impl Removal {
    pub const fn new() -> Self {
        Self { visit: 0, last_on: None, owed: false }
    }

    /// True exactly when the caller removes the existing items now (and once). `allowed` (the native item gate and an idle
    /// roster) is asked only while a removal is owed; a refusal keeps it owed for a later frame. Turning On cancels it; leaving
    /// the waiting scene forgets it.
    pub fn step(&mut self, visit: crate::model::scene::session::Session, on: bool, allowed: impl FnOnce() -> bool) -> bool {
        if self.visit != visit.serial() {
            *self = Self { visit: visit.serial(), ..Self::new() };
        }
        if on {
            self.owed = false;
        } else if self.last_on != Some(false) {
            self.owed = true;
        }
        self.last_on = Some(on);
        if self.owed && allowed() {
            self.owed = false;
            return true;
        }
        false
    }

    /// A removal is owed and waits for the gate or the roster.
    #[cfg(test)]
    pub fn owed(&self) -> bool {
        self.owed
    }
}

/// The ids of at most `N` active items, collected before any is removed (removing shifts the native list). Zero ids (an empty
/// slot the native returned) are skipped.
pub fn collect<const N: usize>(count: usize, mut id_at: impl FnMut(usize) -> u32) -> ([u32; N], usize) {
    let mut ids = [0u32; N];
    let mut n = 0;
    for index in 0..count.min(N) {
        let id = id_at(index);
        if id != 0 {
            ids[n] = id;
            n += 1;
        }
    }
    (ids, n)
}

/// Read all ids before the first removal shifts the list. A native read or removal can retire the visit.
pub fn remove_present<const N: usize>(count: usize, live: impl Fn() -> bool, mut active: impl FnMut(usize) -> usize,
    mut object_id: impl FnMut(usize) -> u32, mut remove: impl FnMut(u32)) -> usize {
    let (ids, found) = collect::<N>(count, |index| {
        if !live() { return 0; }
        let item = active(index);
        if item != 0 && live() { object_id(item) } else { 0 }
    });
    let mut removed = 0;
    for id in &ids[..found] {
        if !live() { break; }
        remove(*id);
        removed += 1;
    }
    removed
}

#[cfg(test)]
mod tests {
    lib_unit_tests! {
    use super::*;

    fn leaving_the_waiting_scene_forgets_everything() {
        use crate::model::scene::{session::PracticeClock, Scene};
        let clock = PracticeClock::new();
        let enter = || {
            clock.sample(clock.observe(), Some(Scene::Lobby), true, true);
            clock.current().unwrap()
        };
        let mut r = Removal::new();
        let a = enter();
        assert!(r.step(a, false, || true));
        assert!(!r.step(a, false, || panic!("the first removal was paid")));
        clock.finish(clock.player_destroyed().unwrap());
        // The frame hook admits no intervening CSS or real-match call to Removal.
        let b = enter();
        assert_ne!(a, b);
        assert!(!r.step(b, false, || false));
        assert!(r.owed());
        assert!(r.step(b, false, || true));
        assert!(!r.step(b, false, || panic!("one opening removal per room")));
        assert!(!r.step(b, true, || false));
        assert!(r.step(b, false, || true));
    }

    fn only_the_same_manager_and_visit_can_remove_collected_items() {
        use core::cell::Cell;
        for retire in ["active", "object", "remove", "never"] {
            let live = Cell::new(true);
            let mut removed = Vec::new();
            let n = remove_present::<4>(3, || live.get(),
                |index| { if retire == "active" { live.set(false); } index + 1 },
                |item| { if retire == "object" { live.set(false); } item as u32 },
                |id| { removed.push(id); if retire == "remove" { live.set(false); } });
            let want: &[u32] = match retire { "remove" => &[1], "never" => &[1, 2, 3], _ => &[] };
            assert_eq!(removed, want);
            assert_eq!(n, want.len());
        }
    }

    fn collect_takes_the_ids_first_skips_empty_slots_and_caps() {
        let (ids, n) = collect::<4>(3, |i| [7, 0, 9][i]);
        assert_eq!(&ids[..n], &[7, 9]);
        let (ids, n) = collect::<2>(5, |i| i as u32 + 1);
        assert_eq!(&ids[..n], &[1, 2]);
        assert_eq!(collect::<2>(0, |_| unreachable!()).1, 0);
    }

    /// rc.9: this module's cases in one table. Each case runs on its own thread, as the test harness ran it.
    #[test]
    fn case_table() {
        crate::test_table::run(&[
            ("only_the_same_manager_and_visit_can_remove_collected_items", only_the_same_manager_and_visit_can_remove_collected_items as fn()),
            ("leaving_the_waiting_scene_forgets_everything", leaving_the_waiting_scene_forgets_everything as fn()),
            ("collect_takes_the_ids_first_skips_empty_slots_and_caps", collect_takes_the_ids_first_skips_empty_slots_and_caps as fn()),
        ]);
    }
    }
}
