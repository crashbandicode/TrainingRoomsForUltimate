use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

const ENTRY_CONTROLLER: usize = 0x4178;
const ENTRY_RANK: usize = 0x37;
const CONTROLLER_AI: usize = 0x58;
const AI_SET_RANK: usize = 0;
const ENTRY: usize = 100;
const CPU: usize = 200;
const AI: usize = 300;
const CPU_INDEX: i32 = 1;

static MODE: AtomicU64 = AtomicU64::new(1);
static ATTACHED: AtomicUsize = AtomicUsize::new(CPU);
static INTERPOSE: AtomicUsize = AtomicUsize::new(0);
static SETS: AtomicUsize = AtomicUsize::new(0);
static MIRRORS: AtomicUsize = AtomicUsize::new(0);

mod scene {
    use super::*;
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub struct Session(u64);
    pub fn receipt() -> Option<Session> {
        match MODE.load(Ordering::Relaxed) {
            0 => None,
            serial => Some(Session(serial)),
        }
    }
}
mod game {
    pub mod natives {
        pub unsafe fn fighter_entry(index: i32) -> usize {
            assert_eq!(index, super::super::CPU_INDEX);
            super::super::ENTRY
        }
    }
}
mod field {
    use super::*;
    pub unsafe fn child(parent: usize, offset: usize) -> Option<usize> {
        match (parent, offset) {
            (ENTRY, ENTRY_CONTROLLER) => Some(ATTACHED.load(Ordering::Relaxed)),
            (CPU | 201, CONTROLLER_AI) => Some(AI),
            _ => None,
        }
    }
    pub unsafe fn write_unchecked<T>(entry: usize, offset: usize, value: T) where T: Into<u8> {
        assert_eq!((entry, offset, value.into()), (ENTRY, ENTRY_RANK, 81));
        MIRRORS.fetch_add(1, Ordering::Relaxed);
    }
}
extern "C" fn native_rank(controller: usize, rank: i32) {
    assert_eq!(controller, ATTACHED.load(Ordering::Relaxed));
    assert_eq!(rank, 81);
    SETS.fetch_add(1, Ordering::Relaxed);
    match INTERPOSE.swap(0, Ordering::Relaxed) {
        1 => MODE.store(0, Ordering::Relaxed),
        2 => ATTACHED.store(201, Ordering::Relaxed),
        _ => (),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
// CPU_LEVEL_RANK

#[test]
fn session_cpu_rank_runtime_interposition() {
    let old = scene::receipt().unwrap();
    let start = native_rank as *const () as usize;
    let owned = unsafe { cpu_controller(old, CPU_INDEX).unwrap() };

    // The next practice reuses the same entry and AI addresses. A cannot make either write.
    MODE.store(2, Ordering::Relaxed);
    assert!(!unsafe { apply_rank(old, CPU_INDEX, owned, start, 81) });
    assert_eq!(SETS.load(Ordering::Relaxed), 0);
    assert_eq!(MIRRORS.load(Ordering::Relaxed), 0);

    let current = scene::receipt().unwrap();
    INTERPOSE.store(1, Ordering::Relaxed);
    assert!(!unsafe { apply_rank(current, CPU_INDEX, owned, start, 81) });
    assert_eq!(SETS.load(Ordering::Relaxed), 1);
    assert_eq!(MIRRORS.load(Ordering::Relaxed), 0);

    MODE.store(3, Ordering::Relaxed);
    let current = scene::receipt().unwrap();
    INTERPOSE.store(2, Ordering::Relaxed);
    assert!(!unsafe { apply_rank(current, CPU_INDEX, owned, start, 81) });
    assert_eq!(SETS.load(Ordering::Relaxed), 2);
    assert_eq!(MIRRORS.load(Ordering::Relaxed), 0);

    let new = unsafe { cpu_controller(current, CPU_INDEX).unwrap() };
    assert!(unsafe { apply_rank(current, CPU_INDEX, new, start, 81) });
    assert_eq!(SETS.load(Ordering::Relaxed), 3);
    assert_eq!(MIRRORS.load(Ordering::Relaxed), 1);
}
