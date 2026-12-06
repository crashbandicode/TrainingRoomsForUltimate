use std::sync::{atomic::{AtomicU8, AtomicUsize, Ordering}, Mutex};

mod model {
    pub mod cpu {
        pub mod ids { pub const UNRESOLVED: i32 = -1; }
    }
    pub mod lobby_flag {
        #[derive(Clone, Copy)]
        pub struct Scene { pub initialized: bool, pub mode: u32, pub melee: u8 }
        pub fn is_waiting_room(_: Scene) -> bool { false }
    }
    pub mod taunts {
// TAUNT_POLICY
    }
}
mod runtime {
    pub mod scene {
        use std::sync::atomic::{AtomicBool, Ordering};
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Scene { Training, Lobby }
        mod practice_session {
// PRACTICE_SESSION
        }
        pub use practice_session::{Request, Session, PRACTICE};
        pub static NATIVE_TRAINING: AtomicBool = AtomicBool::new(false);
        fn eligible() -> Option<Scene> {
            NATIVE_TRAINING.load(Ordering::Acquire).then_some(Scene::Training)
        }
// RUNTIME_RECEIPT
    }
}
use model::cpu::ids::UNRESOLVED;
use runtime::scene::{NATIVE_TRAINING, PRACTICE, Scene, Session};

const FIGHTER_KIND_FIELD: usize = 0;
#[repr(i32)]
#[derive(Clone, Copy)]
enum C { TermContAppealU, TermContAppealS, TermContAppealLw, KirbyFlagCopy, KindKirby, KindNana }
fn konst(id: C) -> i32 { id as i32 }
mod natives { pub unsafe fn is_flag(_: usize, _: i32) -> bool { false } }
struct Settings { taunts: bool }
struct Cpu { settings: Settings }
fn with<T>(f: impl FnOnce(&mut Cpu) -> T) -> Option<T> {
    Some(f(&mut Cpu { settings: Settings { taunts: false } }))
}
macro_rules! cpu_event_on_change { ($($ignored:tt)*) => {} }

// CPU_SNIPPETS

const REUSED_ACCESSOR: usize = 0x2000;
const APPEAL: i32 = C::TermContAppealU as i32;
static TEST_OWNER: Mutex<()> = Mutex::new(());

fn publish(accessor: usize, origin: Option<Session>) {
    unsafe { taunt_frame(0, accessor, PUBLISH_ORIGIN); }
}

fn current_denial(accessor: usize, term: i32) -> bool {
    taunt_publisher(accessor, term).is_some_and(|(origin, slot)| taunt_denied(accessor, term, origin, slot))
}

fn depart() {
    NATIVE_TRAINING.store(false, Ordering::Release);
    if let Some(end) = PRACTICE.player_destroyed() { PRACTICE.finish(end); }
}

fn practice() -> Session {
    NATIVE_TRAINING.store(true, Ordering::Release);
    let observation = PRACTICE.observe();
    assert!(PRACTICE.sample(observation, Some(Scene::Training), true, true).is_none());
    runtime::scene::receipt().expect("native Training and a newly initialized P1")
}

fn begin() -> (std::sync::MutexGuard<'static, ()>, Session) {
    let guard = TEST_OWNER.lock().unwrap_or_else(|e| e.into_inner());
    depart();
    publish(0, None);
    let first = practice();
    publish(REUSED_ACCESSOR, Some(first));
    assert!(current_denial(REUSED_ACCESSOR, APPEAL), "Taunts Off denies the practice appeal");
    assert!(!current_denial(REUSED_ACCESSOR + 8, APPEAL), "this mask belongs to one body");
    (guard, first)
}

#[test]
fn same_accessor_in_match_before_the_typed_clock_observes_departure() {
    let (_guard, first) = begin();
    NATIVE_TRAINING.store(false, Ordering::Release);
    assert_eq!(PRACTICE.current(), Some(first), "no departure callback has run");
    assert_eq!(runtime::scene::receipt(), None, "the native mode has already changed");
    assert!(!current_denial(REUSED_ACCESSOR, APPEAL), "the old mask must not deny the match appeal");
}

#[test]
fn same_accessor_in_match_after_practice_retires() {
    let (_guard, _) = begin();
    depart();
    assert!(PRACTICE.current().is_none(), "the practice receipt is retired");
    assert!(!current_denial(REUSED_ACCESSOR, APPEAL), "retired practice must not deny the match appeal");
}

#[test]
fn same_accessor_in_next_practice_requires_its_own_publication() {
    let (_guard, first) = begin();
    depart();
    let next = practice();
    assert_ne!(first, next);
    let inherited = current_denial(REUSED_ACCESSOR, APPEAL);
    publish(REUSED_ACCESSOR, Some(next));
    assert!(current_denial(REUSED_ACCESSOR, APPEAL), "the same mask still denies the new practice appeal after publication");
    assert!(!inherited, "an old publication must not deny the new practice appeal");
}
