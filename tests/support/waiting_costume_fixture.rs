mod choices {
    // CHOICES
}
use choices::{costume_row, CHOICES};

// [COSTUME_FORM]
// [COSTUME_FORM_IMPL]

// [TRIO_FIGHTER]
// TRIO_FIGHTER_IMPL

mod model {
    pub mod stock_costume_names {
        // STOCK_COSTUME_NAMES
    }
    pub mod trio { pub use crate::TrioFighter; }
}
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
type PaletteEvidence = (bool, u32, usize, u8, u8);
static PALETTE_EVIDENCE: Mutex<Vec<PaletteEvidence>> = Mutex::new(Vec::new());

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
    pub mod diag_log {
        pub fn form_palette(cpu: bool, kind: u32, group: usize, inherited: u8, costume: u8) {
            crate::PALETTE_EVIDENCE.lock().unwrap().push((cpu, kind, group, inherited, costume));
        }
    }
    pub mod roster {
        pub mod kirby_hats {
            pub fn fighter_committed(_: usize, _: u32) {}
        }
    }
}
// COMMIT_OWNED_PICK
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

#[derive(Clone, Copy)]
#[derive(Debug, PartialEq, Eq)]
struct FighterLook { fighter: TrioFighter, costume: Option<u8> }
// FIGHTER_LOOK_IMPL
// RESOLVE_FORM_PALETTE

#[derive(Clone, Copy)]
enum Selection { Direct(FighterLook), Cycle, RefreshPartners }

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
        assert_eq!(generic_palette(role, 0x2b, 7, mario, Selection::Direct(FighterLook::relative(mario)), None), css as u8);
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
    let alph = pikmin.with_form(CostumeForm::decode(2).unwrap()).unwrap();
    let saved = FighterLook::exact(0x2b, 5).unwrap();

    assert_eq!(generic_palette(role, 0x2b, 7, pikmin, Selection::Direct(FighterLook::relative(pikmin)), None), 7);
    assert_eq!(generic_palette(role, 0, 7, pikmin, Selection::Direct(FighterLook::relative(pikmin)), None), 7);
    assert_eq!(generic_palette(role, 0x2b, 7, pikmin, Selection::RefreshPartners, None), 7);
    assert_eq!(generic_palette(role, 0, 3, alph, Selection::Direct(FighterLook::relative(alph)), None), 7);
    assert_eq!(generic_palette(role, 0, 3, alph, Selection::Cycle, Some(1)), 7);
    assert_eq!(generic_palette(role, 0x2b, 6, saved.fighter, Selection::Direct(saved), None), 5);
    assert_eq!(generic_palette(role, 0x2b, 7, pikmin, Selection::Cycle, None), 2);
}

#[test]
fn relative_pick_and_restore_resolve_same_evidence_but_exact_and_plain_do_not() {
    let _guard = SERIAL.lock().unwrap_or_else(|poison| poison.into_inner());
    PALETTE_EVIDENCE.lock().unwrap().clear();
    let role = Role::Cpu;
    let kind = 0x08;
    let fighter = TrioFighter::from_kind(kind).unwrap();
    let female = fighter.with_form(CostumeForm::decode(2).unwrap()).unwrap();
    let look = FighterLook::relative(female);
    assert_eq!(generic_palette(role, kind, 3, female, Selection::Direct(look), None), 6);

    let restored = WaitingValue::ordinary(female, 1, None);
    assert_eq!(restored.costume.or_else(|| resolve_form_palette(role, FighterLook::relative(restored.fighter), 3)), Some(6));

    let exact = FighterLook::exact(kind, 7).unwrap();
    assert_eq!(resolve_form_palette(role, exact, 3), Some(7));
    assert_eq!(resolve_form_palette(role, FighterLook::relative(fighter), 3), None);
    assert_eq!(*PALETTE_EVIDENCE.lock().unwrap(), [(true, kind, 1, 3, 6); 2]);
}

#[test]
fn generic_partner_refresh_and_unobserved_origin_keep_the_live_palette() {
    let _guard = SERIAL.lock().unwrap_or_else(|poison| poison.into_inner());
    let role = Role::Cpu;
    let popo = TrioFighter::from_kind(0x4b).unwrap();
    ORIGINAL_KINDS[role as usize].store(0x4b | (2 << 8), Ordering::Relaxed);
    assert_eq!(generic_palette(role, 0x4b, 3, popo, Selection::RefreshPartners, Some(1)), 3);
    ORIGINAL_KINDS[role as usize].store(u32::MAX, Ordering::Relaxed);
    assert_eq!(generic_palette(role, 0x56, 7, popo, Selection::Direct(FighterLook::relative(popo)), None), 7);
}
