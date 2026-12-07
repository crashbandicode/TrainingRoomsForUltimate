use std::cell::{Cell, RefCell};

use model::cpu::ids::C;
use model::cpu::role::{FighterKey, Scene};
use model::recording::Inject;
use runtime::scene::{self, Session};

const BODY: usize = 0x2200;
const ENTRY: i32 = 1;
const STOCK: Inject = Inject { buttons: 0x20, stick_x: -0.25, stick_y: 0.125, clamped_x: -0.25, clamped_y: 0.0 };
const REACTION_BUTTON: u32 = 0x01;

static SUITE: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[derive(Clone, Copy, Debug)]
enum Replacement { Entry, Practice }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Read {
    Status, MotionFrame, Motion, PositionX, PositionY, PositionZ, Situation,
    PreviousStatus, WorkInt, SpeedY, Cancel, Facing, PlayerPosition, Term(C),
}

thread_local! {
    static REENTER: Cell<Option<(C, Replacement)>> = const { Cell::new(None) };
    static REPLACED: Cell<bool> = const { Cell::new(false) };
    static CALLS: RefCell<Vec<Read>> = const { RefCell::new(Vec::new()) };
    static STALE: RefCell<Vec<Read>> = const { RefCell::new(Vec::new()) };
    static INTERRUPTS: Cell<u32> = const { Cell::new(0) };
}

fn native(read: Read) {
    assert!(cpu::unlocked(), "CPU lock held across native {read:?}");
    CALLS.with_borrow_mut(|calls| calls.push(read));
    if REPLACED.with(Cell::get) {
        STALE.with_borrow_mut(|calls| calls.push(read));
    }
    if let (Read::Term(term), Some((reenter, replacement))) = (read, REENTER.with(Cell::get)) {
        if term == reenter {
            REENTER.with(Cell::take);
            cpu::replace(replacement);
            REPLACED.with(|done| done.set(true));
        }
    }
}

mod model {
    pub mod lobby_flag {
        pub struct Scene { pub initialized: bool, pub mode: u32, pub melee: u8 }
        pub fn is_waiting_room(_: Scene) -> bool { false }
    }

    pub mod scene {
        pub use super::cpu::role::Scene;
        pub mod session {
            // PRACTICE_CLOCK
        }
    }

    pub mod cpu {
        pub mod ids {
            pub const UNRESOLVED: i32 = -1;

            #[derive(Clone, Copy, Debug, PartialEq, Eq)]
            pub enum C {
                WorkIntInvalidCatchFrame, KineticGravity, TermContCatchDash, TermContDash,
                TermContEscapeAir, TermContAttackAir, TermContGuardOn, TermContEscape, TermDownStand,
            }
        }

        pub mod status {
            #[derive(Clone, Copy)]
            pub enum Situation { Other, Ground }
            impl Situation {
                pub fn of(_: &(), situation: i32) -> Self {
                    assert_eq!(situation, 1);
                    Self::Ground
                }
            }
        }

        pub mod role {
            // ROLE_TABLE
        }

        pub mod rng {
            // RNG
        }

        pub mod command {
            use super::ids::UNRESOLVED;
            use super::status::Situation;
            // COMMAND_FACTS
        }

        pub mod state {
            pub use crate::cpu::Cpu;
        }
    }

    pub mod recording {
        // INJECT
    }
}

mod runtime {
    pub mod scene {
        pub use crate::model::scene::session::{PRACTICE, Session};
        fn eligible() -> Option<crate::Scene> { Some(crate::Scene::Training) }
        // RUNTIME_RECEIPT
    }

    pub mod game {
        pub mod natives {
            use crate::{BODY, C, Read, native};

            fn body(accessor: usize, read: Read) {
                assert_eq!(accessor, BODY);
                native(read);
            }

            pub unsafe fn status_kind(accessor: usize) -> i32 { body(accessor, Read::Status); 12 }
            pub unsafe fn motion_frame(accessor: usize) -> f32 { body(accessor, Read::MotionFrame); 4.0 }
            pub unsafe fn motion_kind(accessor: usize) -> u64 { body(accessor, Read::Motion); 2 }
            pub unsafe fn pos_x(accessor: usize) -> f32 { body(accessor, Read::PositionX); 2.0 }
            pub unsafe fn pos_y(accessor: usize) -> f32 { body(accessor, Read::PositionY); 3.0 }
            pub unsafe fn pos_z(accessor: usize) -> f32 { body(accessor, Read::PositionZ); 2.0 }
            pub unsafe fn situation_kind(accessor: usize) -> i32 { body(accessor, Read::Situation); 1 }
            pub unsafe fn prev_status_kind(accessor: usize, _: i32) -> i32 { body(accessor, Read::PreviousStatus); 10 }
            pub unsafe fn get_int(accessor: usize, _: i32) -> i32 { body(accessor, Read::WorkInt); 0 }
            pub unsafe fn sum_speed_y(accessor: usize, _: i32) -> f32 { body(accessor, Read::SpeedY); -1.0 }
            pub unsafe fn lr(accessor: usize) -> f32 { body(accessor, Read::Facing); 1.0 }
            pub unsafe fn is_enable_cancel(accessor: usize) -> bool { body(accessor, Read::Cancel); true }

            pub unsafe fn is_enable_transition_term(accessor: usize, id: i32) -> bool {
                let term = [
                    C::TermContCatchDash, C::TermContDash, C::TermContEscapeAir, C::TermContAttackAir,
                    C::TermContGuardOn, C::TermContEscape, C::TermDownStand,
                ].into_iter().find(|term| *term as i32 == id).expect("known stock transition term");
                body(accessor, Read::Term(term));
                term == C::TermContCatchDash
            }
        }
    }
}

mod cpu {
    use super::*;
    use model::cpu::{command::CmdFacts, ids::UNRESOLVED, rng::Rng, role::{FrameReceipt, RoleTable}};
    use runtime::{game::natives, scene::PRACTICE};
    use std::sync::{Mutex, MutexGuard, atomic::{AtomicBool, AtomicU64, Ordering}};

    pub struct Cpu {
        pub roles: RoleTable,
        pub ids: (),
        scene: Scene,
        queue: u32,
        rng: Rng,
    }

    impl Cpu {
        // REACTION_SESSION

        pub fn wants_reaction(&self, key: FighterKey) -> bool { key == role_key() }

        pub fn wants_playback_interrupt(&self, key: FighterKey) -> bool { key == role_key() }

        pub fn reaction_frame(&mut self, key: FighterKey, facts: &CmdFacts, facing: i8, stock: Inject)
            -> (Option<Inject>, bool) {
            assert_eq!(key, role_key());
            assert_eq!((facing, facts.status), (1, 12));
            assert!(facts.actionable && facts.falling && facts.cont_catch_dash);
            self.queue += 1;
            self.rng.next_u64();
            (Some(Inject { buttons: stock.buttons | REACTION_BUTTON, ..stock }), false)
        }

        pub fn aerial_drift(&self, _: FighterKey, _: f32, _: f32) -> Option<Option<f32>> { None }

        pub fn reaction_interrupt(&self, key: FighterKey, facts: &CmdFacts) -> bool {
            assert_eq!(key, role_key());
            INTERRUPTS.with(|count| count.set(count.get() + 1));
            facts.cont_catch_dash
        }
    }

    struct CpuLock(Mutex<Option<Cpu>>);
    impl CpuLock {
        fn try_lock(&self) -> Option<MutexGuard<'_, Option<Cpu>>> { self.0.try_lock().ok() }
    }

    static CPU: CpuLock = CpuLock(Mutex::new(Some(Cpu {
        roles: RoleTable::new(), ids: (), scene: Scene::Training, queue: 0, rng: Rng::new(73),
    })));
    static MASH_ON: AtomicBool = AtomicBool::new(true);
    static PARRY_MOTION: AtomicU64 = AtomicU64::new(3);

    fn role_key() -> FighterKey { FighterKey::new(ENTRY, false).unwrap() }
    pub fn unlocked() -> bool { CPU.try_lock().is_some() }

    pub fn replace(replacement: Replacement) {
        let mut guard = CPU.try_lock().expect("native reentry did not inherit the CPU lock");
        let cpu = guard.as_mut().unwrap();
        let old = PRACTICE.current();
        let before = cpu.roles.receipt(ENTRY);
        match replacement {
            Replacement::Practice => {
                if let Some(end) = PRACTICE.player_destroyed() { PRACTICE.finish(end); }
                assert!(PRACTICE.sample(PRACTICE.observe(), Some(Scene::Training), true, true).is_none());
                cpu.roles.observe_scene(None);
                cpu.roles.observe_scene(Some(Scene::Training));
                assert_ne!(old, PRACTICE.current());
            }
            Replacement::Entry => {
                cpu.roles.retire_entry(ENTRY as u32);
                assert_eq!(old, PRACTICE.current());
            }
        }
        if let Some(before) = before { assert!(!cpu.roles.current(before)); }
        assert!(cpu.roles.set(cpu.roles.receipt(ENTRY).unwrap(), BODY, role_key()));
    }

    pub fn model_effects() -> (u32, Rng) {
        let guard = CPU.try_lock().unwrap();
        let cpu = guard.as_ref().unwrap();
        (cpu.queue, cpu.rng.clone())
    }

    pub fn controller_role(session: Session, accessor: usize) -> Option<FighterKey> {
        if scene::receipt() != Some(session) { return None; }
        role_of(accessor)
    }

    pub fn role_of(accessor: usize) -> Option<FighterKey> {
        let guard = CPU.try_lock()?;
        guard.as_ref()?.roles.find(Some(Scene::Training), accessor)
    }

    fn adopt_playback(_: &mut Cpu) {}
    fn konst(c: C) -> i32 { c as i32 }
    fn player_pos() -> Option<(f32, f32, f32)> {
        native(Read::PlayerPosition);
        Some((5.0, 3.0, 2.0))
    }

    #[derive(Clone, Copy)]
    // FRAME_OWNER

    // ACTIONABLE_CONSTANT
    // TERM_AND_ACTIONABLE

    pub mod reaction {
        // CPU_REACTION
    }
}

mod recorder {
    use super::*;

    pub fn facing_of(value: f32) -> i8 { if value < 0.0 { -1 } else { 1 } }

    mod published {
        pub struct Owners;
        impl Owners { pub fn any(&self) -> bool { false } }
        pub fn input_owners() -> Owners { Owners }
    }

    mod states { pub fn is_loading() -> bool { false } }
    mod rr_host { pub fn roster_occupied() -> bool { false } }

    #[derive(Clone, Copy)]
    struct Body { accessor: usize }

    struct CpuPad { value: Inject, writes: u32 }
    impl CpuPad {
        fn read(&self) -> Inject { self.value }
        fn replace(&mut self, value: Inject) {
            self.writes += 1;
            self.value = value;
        }
    }

    // RECORDER_PAD

    pub fn sample(session: Session) -> (Inject, u32) {
        let mut pad = CpuPad { value: STOCK, writes: 0 };
        unsafe { reaction_pad(session, Body { accessor: BODY }, &mut pad); }
        (pad.value, pad.writes)
    }
}

fn reset() -> Session {
    cpu::replace(Replacement::Practice);
    REENTER.with(Cell::take);
    REPLACED.with(|done| done.set(false));
    CALLS.with_borrow_mut(Vec::clear);
    STALE.with_borrow_mut(Vec::clear);
    INTERRUPTS.with(|count| count.set(0));
    scene::receipt().unwrap()
}

fn check_replacement(term: C, replacement: Replacement, interrupt: bool) {
    let _guard = SUITE.lock().unwrap_or_else(|err| err.into_inner());
    let session = reset();
    let before = cpu::model_effects();
    REENTER.with(|plan| plan.set(Some((term, replacement))));
    if interrupt {
        let key = FighterKey::new(ENTRY, false).unwrap();
        assert!(!unsafe { cpu::reaction::interrupt(session, key, BODY) });
        assert_eq!(INTERRUPTS.with(Cell::get), 0, "stale callback reached the model interrupt decision");
    } else {
        assert_eq!(recorder::sample(session), (STOCK, 0), "stale contribution wrote the real recorder pad");
    }
    assert_eq!(cpu::model_effects(), before, "stale callback advanced a model queue or RNG boundary");
    assert!(REENTER.with(Cell::get).is_none() && REPLACED.with(Cell::get), "reentry never occurred");
    let successor = scene::receipt().unwrap();
    assert_eq!(cpu::controller_role(successor, BODY), FighterKey::new(ENTRY, false));
    let stale = STALE.with_borrow(Clone::clone);
    assert!(stale.is_empty(), "native getters after {term:?} replaced the owner ({replacement:?}): {stale:?}");
}

#[test]
fn contribution_catch_dash_retires_same_accessor() {
    check_replacement(C::TermContCatchDash, Replacement::Entry, false);
}

#[test]
fn contribution_own_term_retires_same_accessor() {
    check_replacement(C::TermContDash, Replacement::Entry, false);
}

#[test]
fn later_actionable_term_ends_getters_before_other_terms_or_cancel() {
    check_replacement(C::TermContGuardOn, Replacement::Entry, false);
}

#[test]
fn interrupt_catch_dash_retires_same_accessor() {
    check_replacement(C::TermContCatchDash, Replacement::Entry, true);
}

#[test]
fn interrupt_catch_dash_cannot_read_through_reopened_practice() {
    check_replacement(C::TermContCatchDash, Replacement::Practice, true);
}

#[test]
fn intact_owner_reaches_actionable_and_preserves_stock_axes_and_interrupt() {
    let _guard = SUITE.lock().unwrap_or_else(|err| err.into_inner());
    let session = reset();
    let (queue, rng) = cpu::model_effects();
    assert_eq!(recorder::sample(session), (Inject { buttons: STOCK.buttons | REACTION_BUTTON, ..STOCK }, 1));
    let (after, after_rng) = cpu::model_effects();
    assert_eq!(after, queue + 1);
    assert_ne!(after_rng, rng);
    assert!(CALLS.with_borrow(|calls| calls.contains(&Read::Cancel)));
    let key = FighterKey::new(ENTRY, false).unwrap();
    assert!(unsafe { cpu::reaction::interrupt(session, key, BODY) });
    assert_eq!(INTERRUPTS.with(Cell::get), 1);
    assert_eq!(cpu::model_effects(), (after, after_rng));
}
