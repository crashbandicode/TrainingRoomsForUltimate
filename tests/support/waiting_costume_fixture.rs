mod choices {
    // CHOICES
}
use choices::{pair_index, CHOICES, COSTUME_PAIRS};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
// [COSTUME_FORM]
// [COSTUME_FORM_IMPL]

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrioFighter(u32);
// TRIO_FIGHTER_IMPL

mod engine {
    pub mod mii {
        pub mod backend {
            pub struct Layout;
            impl Layout {
                // CONTINUATION
                // QUICKPLAY_FAMILY
            }
        }
        pub mod lifetime {
            #[derive(Clone, Copy, Debug, PartialEq, Eq)]
            pub struct Configuration;
        }
    }
}
mod character_memory {
    // WAITING_SESSION
}
mod remembered {
    // WAITING_VALUE
}

use std::sync::{Mutex, MutexGuard};
use character_memory::WaitingSession;
use engine::mii::lifetime::Configuration;

struct Lock<T>(Mutex<T>);
impl<T> Lock<T> {
    const fn new(value: T) -> Self { Self(Mutex::new(value)) }
    fn lock(&self) -> MutexGuard<'_, T> { self.0.lock().unwrap() }
}

#[derive(Clone, Copy)]
enum Role { Player, Cpu }
#[derive(Clone, Copy)]
struct Requester;
type Forms = u8;
type WaitingValue = remembered::Value<TrioFighter, Forms>;
static WAITING_MEMORY: Lock<WaitingSession<WaitingValue>> = Lock::new(WaitingSession::empty());
static MENU: Lock<[Option<TrioFighter>; 2]> = Lock::new([None; 2]);
static SERIAL: Mutex<()> = Mutex::new(());

impl Role {
    fn sync_selection(self, fighter: TrioFighter, _: Requester) {
        MENU.lock()[self as usize] = Some(fighter);
    }
}
mod mii_backend {
    pub fn current() -> Option<Layout> { Some(Layout) }
    pub struct Layout;
    impl Layout {
        pub fn waiting(&self) -> bool { true }
    }
}
mod mii_saved_alpha {
    pub fn current_generation(_: u32) -> u64 { 11 }
}
mod runtime {
    pub mod roster {
        pub mod kirby_hats {
            pub fn fighter_committed(_: usize, _: u32) {}
        }
    }
}
// COMMIT_OWNED_PICK
// SETTLED_COSTUME

#[test]
fn exact_waiting_return_waits_for_the_live_resource_palette() {
    use std::cell::Cell;

    let calls = Cell::new(0);
    let read = |value| {
        let calls = &calls;
        move || {
            calls.set(calls.get() + 1);
            value
        }
    };
    assert_eq!(settled_costume(None, 6, false, read(None)), Some(true));
    assert_eq!(settled_costume(Some(3), 6, true, read(None)), Some(false));
    assert_eq!(calls.get(), 0, "no resource read without a matching requested descriptor");
    assert_eq!(settled_costume(Some(3), 3, true, read(None)), None);
    assert_eq!(settled_costume(Some(3), 3, true, read(Some(6))), Some(false));
    assert_eq!(settled_costume(Some(3), 3, true, read(Some(3))), Some(true));
    assert_eq!(settled_costume(Some(3), 3, false, read(None)), Some(true));
}

fn settled_after_excursion(role: Role, kind: u32, costume: u8) -> TrioFighter {
    {
        let mut memory = WAITING_MEMORY.lock();
        *memory = WaitingSession::empty();
        memory.scene_changed(true, 0x0d, 0x02010000);
        memory.observe(role as usize, WaitingValue::ordinary(TrioFighter::from_kind(0x43).unwrap(), 1, None));
    }
    commit_owned_pick(role, 11, kind, costume, 1, None, Some(2), false, Requester);
    let mut memory = WAITING_MEMORY.lock();
    assert!(memory.scene_changed(true, 0x01, 0x02010000));
    assert!(memory.scene_changed(true, 0x0d, 0x02010000));
    assert!(!memory.observe(role as usize, WaitingValue::ordinary(TrioFighter::from_kind(0x43).unwrap(), 1, None)));
    let saved = memory.restore_target(role as usize).unwrap();
    assert_eq!(saved.cursor, Some(2));
    assert!(saved.owned);
    assert_eq!(MENU.lock()[role as usize], TrioFighter::at_costume(kind, costume), "menu persists only the selected form");
    saved.fighter
}

#[test]
fn cpu_restores_byleth_c03_from_a_fresh_c06_entry() {
    let _serial = SERIAL.lock().unwrap_or_else(|poison| poison.into_inner());
    let saved = settled_after_excursion(Role::Cpu, 0x56, 3);
    assert_eq!(saved.requested_costume(6), Some(3));
}

#[test]
fn player_restores_alph_c05_from_a_fresh_c00_entry() {
    let _serial = SERIAL.lock().unwrap_or_else(|poison| poison.into_inner());
    let saved = settled_after_excursion(Role::Player, 0x2b, 5);
    assert_eq!(saved.requested_costume(0), Some(5));
}

#[test]
fn unchanged_legacy_kind_inherits_the_native_palette() {
    let _serial = SERIAL.lock().unwrap_or_else(|poison| poison.into_inner());
    let saved = settled_after_excursion(Role::Cpu, 0x43, 3);
    assert_eq!(saved, TrioFighter::from_kind(0x43).unwrap());
    assert_eq!(saved.requested_costume(6), None);
}
