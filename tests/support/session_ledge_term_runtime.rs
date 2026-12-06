use std::cell::Cell;

const BODY: usize = 0x2200;
const CLIMB: i32 = 77;
const ENTRY: i32 = 1;
const NANA: usize = BODY + 8;
static IS_TRAINING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
static SUITE: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[derive(Clone, Copy, PartialEq, Eq)]
enum Probe { Original, TrapOptions, Status }

#[derive(Clone, Copy)]
enum Replacement { Practice, Entry, Outside }

thread_local! {
    static TRAP: Cell<bool> = const { Cell::new(false) };
    static INACTIVE: Cell<bool> = const { Cell::new(false) };
    static STOCK: Cell<bool> = const { Cell::new(true) };
    static INTERRUPT: Cell<Option<(Probe, Replacement)>> = const { Cell::new(None) };
    static KIRBY_READ: Cell<bool> = const { Cell::new(false) };
    static APPEAL_CHANGE: Cell<Option<(usize, i32, bool)>> = const { Cell::new(None) };
    static ORDINARY: Cell<u8> = const { Cell::new(0) };
    static TRAPPED: Cell<u8> = const { Cell::new(0) };
}

fn probe(at: Probe) {
    let Some((probe, replacement)) = INTERRUPT.with(Cell::get) else { return };
    if probe != at { return; }
    INTERRUPT.with(|next| next.set(None));
    cpu::replace(replacement);
}

mod model {
    pub mod lobby_flag {
        pub struct Scene { pub initialized: bool, pub mode: u32, pub melee: u8 }
        pub fn is_waiting_room(_: Scene) -> bool { false }
    }
    pub mod taunts {
        // TAUNT_POLICY
    }
    pub mod cpu {
        pub mod ids { pub const UNRESOLVED: i32 = -1; }
        pub mod role {
            // ROLE_TABLE
        }
        pub mod settings {
            #[derive(Clone, Copy)]
            pub struct Weights<const N: usize>(pub [u8; N]);
        }
    }
    pub mod scene {
        pub use super::cpu::role::Scene;
        pub mod session {
            // PRACTICE_CLOCK
        }
    }
}

mod runtime {
    pub mod scene {
        pub use crate::model::scene::session::{PRACTICE, Request, Session};
        fn eligible() -> Option<crate::model::cpu::role::Scene> {
            crate::IS_TRAINING.load(std::sync::atomic::Ordering::Acquire).then_some(crate::model::cpu::role::Scene::Training)
        }
        // RUNTIME_RECEIPT
    }
}
mod engine {
    pub mod rr_host {
        pub fn slot_owed() -> bool { false }
    }
}
mod edge_juggle {
    use super::*;
    use model::cpu::settings::Weights;
    pub unsafe fn trap_options(_session: crate::model::scene::session::Session, accessor: usize) -> Option<Weights<10>> {
        assert_eq!(accessor, BODY);
        probe(Probe::TrapOptions);
        TRAP.with(Cell::get).then_some(Weights([0; 10]))
    }
    pub unsafe fn trap_inactive(_: usize) -> bool { INACTIVE.with(Cell::get) }
}

mod cpu {
    use super::*;
    use crate::model::cpu::{role::{FighterKey, FrameReceipt, RoleTable, Scene}, settings::Weights};

    #[derive(Clone, Copy)]
    struct Ledge;
    impl Ledge { fn bound_released(self) -> bool { false } }
    #[derive(Clone, Copy)]
    struct Fighter { ledge: Ledge }
    struct Settings { taunts: bool }
    struct Cpu { settings: Settings, scene: Scene, roles: RoleTable, fighters: [Fighter; FighterKey::COUNT] }
    impl Cpu {
        fn substitute_motion(&self, key: FighterKey, motion: u64) -> u64 {
            assert_eq!(i32::from(key.entry), ENTRY);
            assert_eq!(motion, 0x22aa);
            0x33bb
        }
        fn quake_suppressed(&self, status: i32) -> bool {
            assert_eq!(status, 41);
            true
        }
        fn ledge_transition_term(&self, key: FighterKey, _: i32, _: i32, _: bool, _: bool) -> bool {
            assert_eq!(i32::from(key.entry), ENTRY);
            ORDINARY.with(|n| n.set(n.get() + 1));
            false
        }
        fn trap_transition_term(&self, key: FighterKey, _: i32, _: i32, _: bool, _: Weights<10>) -> bool {
            assert_eq!(i32::from(key.entry), ENTRY);
            TRAPPED.with(|n| n.set(n.get() + 1));
            false
        }
    }

    struct CpuLock(std::sync::Mutex<Option<Cpu>>);
    impl CpuLock {
        fn try_lock(&self) -> Option<std::sync::MutexGuard<'_, Option<Cpu>>> { self.0.try_lock().ok() }
    }
    static CPU: CpuLock = CpuLock(std::sync::Mutex::new(Some(Cpu {
        settings: Settings { taunts: false }, scene: Scene::Training, roles: RoleTable::new(), fighters: [Fighter { ledge: Ledge }; FighterKey::COUNT],
    })));
    fn adopt_playback(_: &mut Cpu) {}
    fn with<T>(f: impl FnOnce(&mut Cpu) -> T) -> Option<T> { Some(f(CPU.try_lock()?.as_mut()?)) }

    pub(super) fn replace(replacement: Replacement) {
        let clock = &runtime::scene::PRACTICE;
        let mut guard = CPU.try_lock().unwrap();
        let cpu = guard.as_mut().unwrap();
        match replacement {
            Replacement::Practice => {
                IS_TRAINING.store(true, Ordering::Release);
                if let Some(end) = clock.player_destroyed() { clock.finish(end); }
                assert!(clock.sample(clock.observe(), Some(Scene::Training), true, true).is_none());
                cpu.roles.observe_scene(None);
                cpu.roles.observe_scene(Some(Scene::Training));
            }
            Replacement::Entry => cpu.roles.retire_entry(ENTRY as u32),
            Replacement::Outside => {
                IS_TRAINING.store(false, Ordering::Release);
                if let Some(end) = clock.player_destroyed() { clock.finish(end); }
                cpu.roles.observe_scene(None);
                return;
            }
        }
        assert!(cpu.roles.set(cpu.roles.receipt(ENTRY).unwrap(), BODY, FighterKey::new(ENTRY, false).unwrap()));
    }

    fn role_of(accessor: usize) -> Option<FighterKey> {
        let scene = try_role_scene().ok()?;
        with(|cpu| role_adapter::role(cpu, scene, accessor)).flatten()
    }
    fn try_role_scene() -> Result<Option<Scene>, ()> { Ok(runtime::scene::receipt().map(|session| session.scene())) }
    mod role_adapter {
        use super::*;
        pub(super) fn role(cpu: &mut Cpu, scene: Option<Scene>, accessor: usize) -> Option<FighterKey> {
            cpu.roles.observe_scene(scene);
            cpu.roles.find(scene, accessor)
        }
    }
    mod natives {
        pub(super) unsafe fn is_flag(_: usize, _: i32) -> bool {
            if super::KIRBY_READ.with(std::cell::Cell::take) {
                super::replace(super::Replacement::Practice);
                super::publish_appeal(super::BODY + 0x200, 0);
            }
            false
        }
        pub(super) fn status_kind(accessor: usize) -> i32 {
            assert_eq!(accessor, super::BODY);
            super::probe(super::Probe::Status);
            41
        }
    }
    use std::sync::atomic::Ordering;
    use model::cpu::ids::UNRESOLVED;
    const FIGHTER_KIND_FIELD: usize = 0;
    #[repr(i32)]
    #[derive(Clone, Copy)]
    pub(super) enum C { TermContCliffClimb = CLIMB, TermContAppealU, TermContAppealS, TermContAppealLw, KirbyFlagCopy, KindKirby, KindNana, QuakeKindNone }
    fn konst(id: C) -> i32 { id as i32 }
    // TAUNT_ROWS
    pub(super) fn publish_appeal(body: usize, kind: i32) {
        unsafe { taunt_frame((&kind as *const i32) as usize, body, runtime::scene::receipt().unwrap(), true); }
    }
    fn original(accessor: usize, term: i32) -> bool {
        if term == CLIMB {
            assert_eq!(accessor, BODY);
            probe(Probe::Original);
        } else if let Some((body, kind, new_practice)) = APPEAL_CHANGE.with(Cell::take) {
            if new_practice { replace(Replacement::Practice); }
            publish_appeal(body, kind);
        }
        STOCK.with(Cell::get)
    }
    fn motion_original(accessor: usize, motion: u64, a: f32, b: f32, c: bool, d: f32, e: bool, f: bool) -> u64 {
        assert_eq!((accessor, a, b, c, d, e, f), (BODY, 4.0, 0.75, true, 2.0, false, true));
        motion
    }
    fn quake_original(accessor: usize, kind: i32, pos: *const [f32; 3]) -> u64 {
        assert_eq!(accessor, BODY);
        assert_eq!(pos, &POSITION as *const [f32; 3]);
        kind as u64
    }
    macro_rules! call_original {
        ($accessor:expr, $term:expr) => { original($accessor, $term) };
        ($accessor:expr, $kind:expr, $pos:expr) => { quake_original($accessor, $kind, $pos) };
        ($accessor:expr, $motion:expr, $($arg:expr),+) => { motion_original($accessor, $motion, $($arg),+) };
    }
    macro_rules! cpu_event { ($($arg:tt)*) => {{ let _ = format_args!($($arg)*); }}; }
    macro_rules! cpu_event_on_change { ($id:expr, $slot:expr, $value:expr, $($arg:tt)*) => {{
        let _: (usize, usize, Option<u64>, _) = ($id, $slot, $value, format_args!($($arg)*));
    }}; }
    macro_rules! cpu_event_rearm { ($id:expr, $slot:expr) => { let _ = ($id, $slot); }; }
    mod ev { pub const CLIMB_DENIED: usize = 0; pub const TAUNT: usize = 1; }
    mod counts_index {
        pub const TRANSITION_TERM: usize = 0;
        pub const MOTION_CHANGE: usize = 1;
        pub const QUAKE_POS: usize = 2;
    }
    fn bump(_: usize) {}
    struct HookScope;
    enum HookId { CpuTransitionTerm, CpuMotionChange, CpuQuakePos }
    impl HookScope { fn enter_hook(_: HookId) -> Self { Self } }

    #[derive(Clone, Copy)]
    // FRAME_OWNER

    // TAUNT_FUNCTIONS
    // TERM_HOOK
}

#[test]
fn reused_accessor_cannot_take_an_old_ordinary_or_trap_ledge_decision() {
    let _guard = SUITE.lock().unwrap_or_else(|e| e.into_inner());
    let native = || unsafe { cpu::cpu_transition_term_hook(BODY, CLIMB) };
    cpu::replace(Replacement::Practice);
    for trap in [false, true] {
        TRAP.with(|active| active.set(trap));
        for (at, owner) in [
            (Probe::Original, Replacement::Practice),
            (Probe::Original, Replacement::Entry),
            (Probe::TrapOptions, Replacement::Entry),
            (Probe::Status, Replacement::Practice),
            (Probe::Status, Replacement::Entry),
        ] {
            ORDINARY.with(|n| n.set(0));
            TRAPPED.with(|n| n.set(0));
            INTERRUPT.with(|next| next.set(Some((at, owner))));
            assert!(native(), "stale callback must keep stock; trap={trap}");
            assert!(INTERRUPT.with(Cell::get).is_none());
            assert_eq!((ORDINARY.with(Cell::get), TRAPPED.with(Cell::get)), (0, 0));

            assert!(!native(), "next callback may deny the same live accessor");
            assert_eq!((ORDINARY.with(Cell::get), TRAPPED.with(Cell::get)), if trap { (0, 1) } else { (1, 0) });
        }
    }
    TRAP.with(|active| active.set(false));
    INACTIVE.with(|inactive| inactive.set(true));
    assert!(native(), "an installed but inactive trap yields to stock");
    STOCK.with(|stock| stock.set(false));
    assert!(!native(), "a stock denial cannot be granted");
}

#[test]
fn stock_appeal_cannot_adopt_a_reused_accessor_or_another_p1_body() {
    let _guard = SUITE.lock().unwrap_or_else(|e| e.into_inner());
    let term = cpu::C::TermContAppealU as i32;
    for (body, kind) in [(BODY, 0), (NANA, cpu::C::KindNana as i32)] {
        cpu::replace(Replacement::Practice);
        cpu::publish_appeal(body, kind);
        let stock = || unsafe { cpu::cpu_transition_term_hook(body, term) };
        assert!(!stock(), "Taunts Off applies to either published P1 body");
        for native_training in [true, false] {
            IS_TRAINING.store(native_training, std::sync::atomic::Ordering::Release);
            assert_eq!(runtime::scene::receipt().is_some(), native_training);
            APPEAL_CHANGE.with(|change| change.set(Some((body, kind, true))));
            assert!(stock(), "a successor mask cannot deny an incoming practice or real-match appeal");
            assert!(APPEAL_CHANGE.with(Cell::get).is_none());
            assert!(!stock(), "a new query in the new practice uses its own publication");
        }
        let other = body + 0x100;
        APPEAL_CHANGE.with(|change| change.set(Some((other, kind, false))));
        assert!(stock(), "the original body left this slot during stock");
        assert!(!unsafe { cpu::cpu_transition_term_hook(other, term) });
    }
}


#[test]
fn old_kirby_native_read_cannot_displace_the_new_practices_published_body() {
    let _guard = SUITE.lock().unwrap_or_else(|e| e.into_inner());
    cpu::replace(Replacement::Practice);
    KIRBY_READ.with(|flag| flag.set(true));
    cpu::publish_appeal(BODY, cpu::C::KindKirby as i32);
    assert!(!KIRBY_READ.with(Cell::get));
    let term = cpu::C::TermContAppealU as i32;
    assert!(unsafe { cpu::cpu_transition_term_hook(BODY, term) });
    assert!(!unsafe { cpu::cpu_transition_term_hook(BODY + 0x200, term) });
}

static POSITION: [f32; 3] = [3.0, 9.0, -2.0];

fn keeps_stock_arguments_after_native_status_replaces_the_issuer(native: impl Fn() -> u64, stock: u64, live: u64) {
    let _guard = SUITE.lock().unwrap_or_else(|error| error.into_inner());
    for replacement in [Replacement::Outside, Replacement::Practice, Replacement::Entry] {
        cpu::replace(Replacement::Practice);
        assert_eq!(native(), live);
        INTERRUPT.with(|slot| slot.set(Some((Probe::Status, replacement))));
        assert_eq!(native(), stock);
        assert!(INTERRUPT.with(Cell::get).is_none());
        if matches!(replacement, Replacement::Outside) {
            assert_eq!(native(), stock);
            cpu::replace(Replacement::Practice);
        }
        assert_eq!(native(), live);
    }
}

#[test]
fn tech_motion_keeps_its_stock_arguments_if_the_issuer_is_replaced() {
    keeps_stock_arguments_after_native_status_replaces_the_issuer(
        || unsafe { cpu::cpu_motion_change_hook(BODY, 0x22aa, 4.0, 0.75, true, 2.0, false, true) }, 0x22aa, 0x33bb,
    );
}

#[test]
fn missed_tech_quake_keeps_its_stock_arguments_if_the_issuer_is_replaced() {
    keeps_stock_arguments_after_native_status_replaces_the_issuer(
        || unsafe { cpu::cpu_quake_pos_hook(BODY, 5, &POSITION) }, 5, cpu::C::QuakeKindNone as u64,
    );
}
