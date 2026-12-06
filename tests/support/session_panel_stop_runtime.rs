use std::sync::{Mutex, MutexGuard};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

mod model {
    pub mod lobby_flag {
        pub struct Scene { pub initialized: bool, pub mode: u32, pub melee: u8 }
        pub fn is_waiting_room(_: Scene) -> bool { false }
    }
}
mod scene {
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub enum Scene { Training, Lobby }
    mod practice {
        // PRACTICE_SESSION
    }
    pub use practice::{PRACTICE, Session};
    pub fn receipt() -> Option<Session> { PRACTICE.current() }
    pub fn can_return_to(owner: Session) -> bool {
        PRACTICE.owns(owner) || PRACTICE.retiring_before_replacement(owner) || PRACTICE.closed_without_destruction(owner)
    }
}

static PANEL_STOPS: Mutex<Vec<PanelStop>> = Mutex::new(Vec::new());
const PANEL_STOPS_CAPACITY: usize = 16;
fn lock_write<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> { lock.lock().unwrap() }

struct BattleObjectModuleAccessor;
static ASLEEP: AtomicBool = AtomicBool::new(false);
static WRITES: AtomicUsize = AtomicUsize::new(0);
static REENTER_GETTER: AtomicBool = AtomicBool::new(false);
static ACCESSOR: AtomicUsize = AtomicUsize::new(0x8800);
static OBJECT: u32 = 0x1122;

mod state_natives {
    use super::*;
    pub fn object_is_active(id: u32) -> bool { id == OBJECT }
    pub fn object_accessor(_: u32) -> usize { ACCESSOR.load(SeqCst) }
}

use stop_module as StopModule;
mod stop_module {
    use super::*;
    pub fn is_special_stop(_: *mut BattleObjectModuleAccessor) -> bool {
        if REENTER_GETTER.swap(false, SeqCst) {
            leave(true);
            enter(); // The same object ID and accessor are reused.
        }
        ASLEEP.load(SeqCst)
    }
    pub fn set_special_stop(_: *mut BattleObjectModuleAccessor, stop: bool) {
        // Native code can synchronously reach forget_stopped_entry.
        assert!(PANEL_STOPS.try_lock().is_ok(), "native setter ran under the panel owner lock");
        ASLEEP.store(stop, SeqCst);
        WRITES.fetch_add(1, SeqCst);
    }
}

// PANEL_SNIPPETS

fn enter() -> scene::Session {
    use scene::{PRACTICE, Scene};
    PRACTICE.sample(PRACTICE.observe(), Some(Scene::Training), true, true);
    PRACTICE.current().unwrap()
}

fn leave(destroyed: bool) {
    use scene::PRACTICE;
    let departure = if destroyed {
        PRACTICE.player_destroyed().unwrap()
    } else {
        PRACTICE.sample(PRACTICE.observe(), None, false, false).unwrap()
    };
    PRACTICE.finish(departure);
}

fn stop(origin: scene::Session) -> PanelStop {
    PanelStop { origin, object: OBJECT, accessor: 0x8800, entry: 0x4400 }
}

#[test]
fn session_panel_stop_runtime_interposition() {
    let a = enter();
    REENTER_GETTER.store(true, SeqCst);
    unsafe { acquire_panel_stop(stop(a)); }
    let b = scene::PRACTICE.current().unwrap();
    assert_ne!(a, b);
    assert_eq!(WRITES.load(SeqCst), 0, "A and B had the same accessor but different ownership");
    assert!(PANEL_STOPS.lock().unwrap().is_empty());

    ASLEEP.store(true, SeqCst);
    unsafe { acquire_panel_stop(stop(b)); }
    assert_eq!(WRITES.load(SeqCst), 0, "special stop set by stock was not borrowed");
    ASLEEP.store(false, SeqCst);
    unsafe { acquire_panel_stop(stop(b)); }
    assert!(ASLEEP.load(SeqCst));

    leave(false);
    ACCESSOR.store(0x9900, SeqCst);
    unsafe { return_panel_stop(stop(b)); }
    assert_eq!(WRITES.load(SeqCst), 1, "another accessor cannot receive the hand-back");
    ACCESSOR.store(0x8800, SeqCst);
    unsafe { return_panel_stop(stop(b)); }
    assert_eq!(WRITES.load(SeqCst), 2, "mode-close hand-back to the same registered actor");
    assert!(!ASLEEP.load(SeqCst));

    let c = enter();
    ASLEEP.store(true, SeqCst);
    unsafe { return_panel_stop(stop(b)); }
    assert_eq!(WRITES.load(SeqCst), 2, "B cannot clear the next practice's stop");
    assert_ne!(b, c);
}
