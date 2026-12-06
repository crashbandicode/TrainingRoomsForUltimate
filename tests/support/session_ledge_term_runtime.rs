#![allow(dead_code)]
use std::cell::Cell;

const BODY: usize = 0x2200;
const CLIMB: i32 = 77;
const ENTRY: i32 = 1;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Probe { Original, TrapOptions, Status }

#[derive(Clone, Copy)]
enum Replacement { Practice, Entry }

thread_local! {
    static TRAP: Cell<bool> = const { Cell::new(false) };
    static INACTIVE: Cell<bool> = const { Cell::new(false) };
    static STOCK: Cell<bool> = const { Cell::new(true) };
    static INTERRUPT: Cell<Option<(Probe, Replacement)>> = const { Cell::new(None) };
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
    pub mod cpu {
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
        pub use crate::model::scene::session::{PRACTICE, Session};
        pub fn receipt() -> Option<Session> { PRACTICE.current() }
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
    pub unsafe fn trap_options(accessor: usize) -> Option<Weights<10>> {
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
    struct Cpu { scene: Scene, roles: RoleTable, fighters: [Fighter; FighterKey::COUNT] }
    impl Cpu {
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
        scene: Scene::Training, roles: RoleTable::new(), fighters: [Fighter { ledge: Ledge }; FighterKey::COUNT],
    })));
    fn with<T>(f: impl FnOnce(&mut Cpu) -> T) -> Option<T> { Some(f(CPU.try_lock()?.as_mut()?)) }

    pub(super) fn replace(replacement: Replacement) {
        let clock = &runtime::scene::PRACTICE;
        let mut guard = CPU.try_lock().unwrap();
        let cpu = guard.as_mut().unwrap();
        match replacement {
            Replacement::Practice => {
                if let Some(end) = clock.player_destroyed() { clock.finish(end); }
                assert!(clock.sample(clock.observe(), Some(Scene::Training), true, true).is_none());
                cpu.roles.observe_scene(None);
                cpu.roles.observe_scene(Some(Scene::Training));
            }
            Replacement::Entry => cpu.roles.retire_entry(ENTRY as u32),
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
        pub(super) fn status_kind(accessor: usize) -> i32 {
            assert_eq!(accessor, super::BODY);
            super::probe(super::Probe::Status);
            41
        }
    }
    enum C { TermContCliffClimb }
    fn konst(_: C) -> i32 { CLIMB }
    fn taunt_denied(_: usize, _: i32) -> bool { false }
    fn original(accessor: usize, term: i32) -> bool {
        assert_eq!(accessor, BODY);
        assert_eq!(term, CLIMB);
        probe(Probe::Original);
        STOCK.with(Cell::get)
    }
    macro_rules! call_original { ($($arg:expr),*) => { original($($arg),*) }; }
    macro_rules! cpu_event_on_change { ($id:expr, $slot:expr, $value:expr, $($arg:tt)*) => {{
        let _: (usize, usize, Option<u64>, _) = ($id, $slot, $value, format_args!($($arg)*));
    }}; }
    macro_rules! cpu_event_rearm { ($id:expr, $slot:expr) => { let _ = ($id, $slot); }; }
    mod ev { pub const CLIMB_DENIED: usize = 0; }
    mod counts_index { pub const TRANSITION_TERM: usize = 0; }
    fn bump(_: usize) {}
    struct HookScope;
    enum HookId { CpuTransitionTerm }
    impl HookScope { fn enter_hook(_: HookId) -> Self { Self } }

    #[derive(Clone, Copy)]
    // FRAME_OWNER

    // TERM_HOOK
}

#[test]
fn reused_accessor_cannot_take_an_old_ordinary_or_trap_ledge_decision() {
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
