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
    pub mod swap {
        pub mod trio {
            pub use crate::TrioFighter;
        }
    }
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

mod native_fighter_install { pub const COSTUME: usize = 0x41; }

mod body_bank {
    thread_local! {
        static RESOURCE: std::cell::Cell<[Option<u8>; 5]> = const { std::cell::Cell::new([None; 5]) };
    }

    pub fn set_resource(owner: u32, costume: Option<u8>) {
        RESOURCE.with(|values| {
            let mut colours = values.get();
            colours[owner as usize] = costume;
            values.set(colours);
        });
    }

    unsafe fn resource_costume(owner: u32) -> Option<u8> {
        RESOURCE.with(|values| values.get()[owner as usize])
    }

    // MANAGED_COSTUME_CHANGE
}

fn managed_return_waits_for_exact_role_palette(owner: u32, fighter: u32, desired: u8, other: u8) {
    let mut same = [0u8; 0x70];
    same[0x18..0x1c].copy_from_slice(&fighter.to_le_bytes());
    same[0x41] = desired;
    let other_owner = if owner == 0 { 4 } else { 0 };
    body_bank::set_resource(other_owner, Some(desired));

    body_bank::set_resource(owner, None);
    assert_eq!(unsafe { body_bank::costume_change(owner, &same, &same, true) }, Some(false), "committed descriptor already selects this costume");
    assert_eq!(unsafe { body_bank::costume_change(owner, &same, &same, false) }, Some(false));
    body_bank::set_resource(owner, Some(other));
    assert_eq!(unsafe { body_bank::costume_change(owner, &same, &same, true) }, Some(true));
    body_bank::set_resource(owner, Some(desired));
    assert_eq!(unsafe { body_bank::costume_change(owner, &same, &same, true) }, Some(false));
}

#[test]
fn p1_manager_waits_for_the_current_p1_palette() {
    managed_return_waits_for_exact_role_palette(0, 0x2b, 5, 0);
}

#[test]
fn cpu_manager_waits_for_the_current_waiting_cpu_palette() {
    managed_return_waits_for_exact_role_palette(4, 0x56, 3, 6);
}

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
    assert_eq!(settled_costume(Some(3), 3, true, read(None)), Some(true), "the committed descriptor proves the no-op");
    assert_eq!(settled_costume(Some(3), 3, true, read(Some(6))), Some(false));
    assert_eq!(settled_costume(Some(3), 3, true, read(Some(3))), Some(true));
    assert_eq!(settled_costume(Some(3), 3, false, read(None)), Some(true));
}

fn settled_after_excursion(role: Role, kind: u32, costume: u8) -> WaitingValue {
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
    drop(memory);
    assert_eq!(saved.cursor, Some(2));
    assert!(saved.owned);
    assert_eq!(Some(saved.fighter), TrioFighter::at_costume(kind, costume), "remember the look beside the fighter choice");
    assert_eq!(MENU.lock()[role as usize], TrioFighter::at_costume(kind, costume), "menu persists only the selected form");
    saved
}

#[test]
fn cpu_restores_byleth_c03_from_a_fresh_c06_entry() {
    let _serial = SERIAL.lock().unwrap_or_else(|poison| poison.into_inner());
    let saved = settled_after_excursion(Role::Cpu, 0x56, 3);
    assert_eq!(saved.costume, Some(3));
    assert_eq!(saved.requested_costume(6), Some(3));
    let original = WaitingValue { original: true, ..saved };
    assert!(original.matches_original(saved.fighter, saved.forms, None, Some(3)));
    assert!(!original.matches_original(saved.fighter, saved.forms, None, Some(7)));
}

#[test]
fn player_restores_alph_c05_from_a_fresh_c00_entry() {
    let _serial = SERIAL.lock().unwrap_or_else(|poison| poison.into_inner());
    let saved = settled_after_excursion(Role::Player, 0x2b, 5);
    assert_eq!(saved.costume, Some(5));
    assert_eq!(saved.requested_costume(0), Some(5));
    let original = WaitingValue { original: true, ..saved };
    assert!(original.matches_original(saved.fighter, saved.forms, None, Some(5)));
    assert!(!original.matches_original(saved.fighter, saved.forms, None, Some(4)));
}

#[test]
fn unchanged_legacy_kind_inherits_the_native_palette() {
    let _serial = SERIAL.lock().unwrap_or_else(|poison| poison.into_inner());
    let saved = settled_after_excursion(Role::Cpu, 0x43, 3);
    assert_eq!(saved.fighter, TrioFighter::from_kind(0x43).unwrap());
    assert_eq!(saved.costume, None);
    assert_eq!(saved.requested_costume(6), None);
}

use std::sync::atomic::{AtomicU32, Ordering};

static ORIGINAL_KINDS: [AtomicU32; 2] = [AtomicU32::new(u32::MAX), AtomicU32::new(u32::MAX)];
// ORIGINAL_PICK

enum Selection { Direct, Cycle, RefreshPartners }

fn generic_palette(
    role: Role, current: u32, inherited: u8, target: TrioFighter, selection: Selection, slot: Option<usize>,
) -> u8 {
    struct Request { selection: Selection }
    let request = Request { selection };
    let _ = (role, current);
    let remembered: Option<WaitingValue> = None;
    // GENERIC_PALETTE
    costume.unwrap_or(inherited)
}

#[test]
fn generic_reload_leaves_the_alph_palette_with_its_body() {
    let _guard = SERIAL.lock().unwrap_or_else(|poison| poison.into_inner());
    for (role, css) in [(Role::Player, 2), (Role::Cpu, 3)] {
        ORIGINAL_KINDS[role as usize].store(0x2b | (css << 8), Ordering::Relaxed);
        let mario = TrioFighter::MARIO;
        assert_eq!(generic_palette(role, 0x2b, 7, mario, Selection::Direct, None), css as u8);
        assert_eq!(generic_palette(role, 0x2b, 7, mario, Selection::Cycle, Some(0)), css as u8);
    }
}

#[test]
fn generic_original_cycle_reuses_the_unpaired_css_palette() {
    let _guard = SERIAL.lock().unwrap_or_else(|poison| poison.into_inner());
    ORIGINAL_KINDS[Role::Cpu as usize].store(5 << 8, Ordering::Relaxed);
    assert_eq!(generic_palette(Role::Cpu, 0x56, 7, TrioFighter::MARIO, Selection::Cycle, None), 5);
}

#[test]
fn generic_palette_preserves_explicit_forms_and_exact_returns() {
    let _guard = SERIAL.lock().unwrap_or_else(|poison| poison.into_inner());
    let role = Role::Player;
    ORIGINAL_KINDS[role as usize].store(0x2b | (2 << 8), Ordering::Relaxed);
    let pikmin = TrioFighter::from_kind(0x2b).unwrap();
    let alph = pikmin.with_form(CostumeForm::Second).unwrap();
    let saved = TrioFighter::saved_costume(0x2b, 5).unwrap();

    assert_eq!(generic_palette(role, 0x2b, 7, pikmin, Selection::Direct, None), 7);
    assert_eq!(generic_palette(role, 0, 7, pikmin, Selection::Direct, None), 7);
    assert_eq!(generic_palette(role, 0x2b, 7, pikmin, Selection::RefreshPartners, None), 7);
    assert_eq!(generic_palette(role, 0, 3, alph, Selection::Direct, None), 7);
    assert_eq!(generic_palette(role, 0, 3, alph, Selection::Cycle, Some(1)), 7);
    assert_eq!(generic_palette(role, 0x2b, 6, saved, Selection::Direct, None), 5);
    assert_eq!(generic_palette(role, 0x2b, 7, pikmin, Selection::Cycle, None), 2);
}

#[test]
fn generic_partner_refresh_and_unobserved_origin_keep_the_live_palette() {
    let _guard = SERIAL.lock().unwrap_or_else(|poison| poison.into_inner());
    let role = Role::Cpu;
    let popo = TrioFighter::from_kind(0x4b).unwrap();
    ORIGINAL_KINDS[role as usize].store(0x4b | (2 << 8), Ordering::Relaxed);
    assert_eq!(generic_palette(role, 0x4b, 3, popo, Selection::RefreshPartners, Some(1)), 3);
    ORIGINAL_KINDS[role as usize].store(u32::MAX, Ordering::Relaxed);
    assert_eq!(generic_palette(role, 0x56, 7, popo, Selection::Direct, None), 7);
}
