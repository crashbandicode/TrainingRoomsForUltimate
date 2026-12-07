use std::cell::Cell;

const BODY: usize = 0x2200;
const CLIMB: i32 = 0x1e00_0049;
const CLIFF_WAIT: i32 = 119;
// Distinct non-climb, non-appeal term IDs in the native ABI fixture.
const JUMP: i32 = 0x1000;
const DROP: i32 = 0x1001;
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
    static WAIT_TEST: Cell<bool> = const { Cell::new(false) };
    static CPU_PAD: Cell<model::recording::Inject> = const { Cell::new(model::recording::Inject::NEUTRAL) };
    static PHASE: Cell<Option<model::recording::Phase>> = const { Cell::new(None) };
    static TO_CLIMB: Cell<bool> = const { Cell::new(false) };
    static LEDGE_FACING: Cell<f32> = const { Cell::new(1.0) };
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
    pub mod input_delay {
        // MAPPED_INPUTS
    }
    pub mod game_speed { pub const FRAME: u8 = 12; }
    pub mod hash40 {
        // HASH40
    }
    pub mod recording {
        use super::input_delay::MappedInputs;
        // RECORDING_MODEL
    }
    pub mod cpu {
        pub mod ids {
            // CPU_IDS
        }
        pub mod hash {
            // CPU_HASH
        }
        pub mod counter {
            // COUNTERS
        }
        pub mod playback {
            // PLAYBACK_STATE
        }
        pub mod ledge {
            use super::{counter::{CounterId, Counters}, ids::{C, Table}, playback::PlaybackState, settings::Weights};
            // LEDGE_POLICY
        }
        pub mod role {
            // ROLE_TABLE
        }
        pub mod settings {
            #[derive(Clone, Copy)]
            pub struct Weights<const N: usize>(pub [u8; N]);
            impl<const N: usize> Weights<N> {
                // WEIGHTS_EMPTY
            }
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
        fn eligible() -> Option<crate::model::cpu::role::Scene> {
            crate::IS_TRAINING.load(std::sync::atomic::Ordering::Acquire).then_some(crate::model::cpu::role::Scene::Training)
        }
        // RUNTIME_RECEIPT
    }
}
mod engine {
    pub mod rr_host {
        use std::sync::atomic::{AtomicU8, Ordering};
        const ROLE_CPU: u8 = 2;
        static CAP_ROLE: AtomicU8 = AtomicU8::new(0);
        pub fn mark_cpu_take() { CAP_ROLE.store(ROLE_CPU, Ordering::Release); }
        pub fn clear_cpu_take() { CAP_ROLE.store(0, Ordering::Release); crate::PHASE.set(None); }
        pub fn cpu_role_phase_for(_: crate::runtime::scene::Session) -> Option<crate::model::recording::Phase> { crate::PHASE.get() }
        pub fn slot_owed() -> bool { false }
        // PAD_OWNER
    }
}
mod mashout { pub unsafe fn owns_cpu(_: usize) -> bool { false } }
mod btt_camera { pub fn placing() -> bool { false } }

mod edge_juggle {
    use super::*;
    use model::cpu::settings::Weights;
    pub unsafe fn trap_options(_session: crate::model::scene::session::Session, accessor: usize) -> Option<Weights<10>> {
        assert_eq!(accessor, BODY);
        probe(Probe::TrapOptions);
        TRAP.with(Cell::get).then_some(Weights([0; 10]))
    }
    pub unsafe fn trap_inactive(_: usize) -> bool { INACTIVE.with(Cell::get) }
    pub unsafe fn controls_cpu(_: usize) -> bool { false }
    pub fn suspends_cpu_settings(_: model::cpu::role::FighterKey) -> bool { false }
}

mod cpu {
    use super::*;
    use crate::model::cpu::{role::{FighterKey, FrameReceipt, RoleTable, Scene}, settings::Weights};

    use model::cpu::{counter::Counters, ids::{C as NativeConst, Table}, ledge::{Ledge, TermQuery, option}, playback::PlaybackState};

    #[derive(Clone, Copy)]
    struct Fighter { ledge: Ledge, counters: Counters }
    struct Settings { taunts: bool, ledge_state: Weights<10> }
    struct Cpu {
        settings: Settings, scene: Scene, roles: RoleTable, fighters: [Fighter; FighterKey::COUNT],
        ids: Table, playback: PlaybackState,
    }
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
        fn ledge_transition_term(&self, key: FighterKey, status: i32, term: i32, original: bool, owed: bool) -> bool {
            assert_eq!(i32::from(key.entry), ENTRY);
            ORDINARY.with(|n| n.set(n.get() + 1));
            if WAIT_TEST.with(Cell::get) { self.configured_wait(key, status, term, original, owed) } else { false }
        }
        // CPU_RULE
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
        settings: Settings { taunts: false, ledge_state: Weights([0; 10]) },
        scene: Scene::Training, roles: RoleTable::new(),
        fighters: [Fighter { ledge: Ledge::new(), counters: Counters::new() }; FighterKey::COUNT],
        ids: Table::unresolved(),
        playback: PlaybackState { running: false, owed: false, recording: false, standby: false, queued: false },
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

    pub(super) fn configure_wait() {
        replace(Replacement::Practice);
        WAIT_TEST.with(|enabled| enabled.set(true));
        with(|cpu| {
            cpu.ids = Table::with(&[(NativeConst::StatusCliffWait, CLIFF_WAIT), (NativeConst::TermContCliffClimb, CLIMB)]);
            cpu.settings.ledge_state.0[usize::from(option::WAIT)] = 1;
            let ledge = &mut cpu.fighters[FighterKey::new(ENTRY, false).unwrap().index()].ledge;
            *ledge = Ledge { case: Some(option::WAIT), ..Ledge::new() };
        }).unwrap();
    }

    fn role_scene() -> Option<Scene> { try_role_scene().ok()? }
    fn try_role_scene() -> Result<Option<Scene>, ()> { Ok(runtime::scene::receipt().map(|session| session.scene())) }
    mod role_adapter {
        use super::*;
        pub(super) fn role(cpu: &mut Cpu, scene: Option<Scene>, accessor: usize) -> Option<FighterKey> {
            cpu.roles.observe_scene(scene);
            cpu.roles.find(scene, accessor)
        }
    }
    mod natives {
        pub(super) unsafe fn is_flag(_: usize, flag: i32) -> bool {
            if flag == super::C::CliffFlagToClimb as i32 { return super::TO_CLIMB.get(); }
            if super::KIRBY_READ.with(std::cell::Cell::take) {
                super::replace(super::Replacement::Practice);
                super::publish_appeal(super::BODY + 0x200, 0);
            }
            false
        }
        pub(super) unsafe fn set_flag(accessor: usize, value: bool, flag: i32) {
            assert_eq!((accessor, flag), (super::BODY, super::C::CliffFlagToClimb as i32));
            super::TO_CLIMB.set(value);
        }
        pub(super) fn status_kind(accessor: usize) -> i32 {
            assert_eq!(accessor, super::BODY);
            super::probe(super::Probe::Status);
            if super::WAIT_TEST.with(std::cell::Cell::get) { super::CLIFF_WAIT } else { 41 }
        }
    }
    use std::sync::atomic::Ordering;
    use model::cpu::ids::UNRESOLVED;
    const FIGHTER_KIND_FIELD: usize = 0;
    #[repr(i32)]
    #[derive(Clone, Copy)]
    pub(super) enum C { TermContCliffClimb = CLIMB, TermContAppealU, TermContAppealS, TermContAppealLw, KirbyFlagCopy, KindKirby, KindNana, QuakeKindNone, StatusCliffWait = CLIFF_WAIT, CliffFlagToClimb }
    mod sites_pkg2 { pub const STATUS_KIND_OFFSET: usize = 1; pub const WORK_IS_FLAG_OFFSET: usize = 2; pub const WORK_SET_FLAG_OFFSET: usize = 3; }
    mod game { pub fn granted(_: usize) -> bool { true } }
    // RETIRE_CLIMB
    pub(super) fn retire(live: &dyn Fn() -> bool) { unsafe { retire_previous_climb(BODY, live); } }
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

fn apply_cpu_control(drive: &mut model::recording::CpuRoleDrive) -> model::recording::ControlOut {
    let control = drive.control();
    CPU_PAD.with(|pad| pad.set(control.write.expect("an owned take delivers a complete CPU pad sample")));
    PHASE.set(Some(drive.phase()));
    if control.hold_cliff_timer { cpu::retire(&|| true); }
    // Native ABI stand-in for these two full-axis samples only. Neutral does not clear a pending climb.
    if CPU_PAD.get().clamped_x == LEDGE_FACING.get() { TO_CLIMB.set(true); }
    control
}

fn take_on_wait() -> model::recording::CpuRoleDrive {
    use model::recording::CpuRoleDrive;
    engine::rr_host::clear_cpu_take();
    cpu::configure_wait();
    TRAP.with(|active| active.set(false));
    INACTIVE.with(|inactive| inactive.set(false));
    STOCK.with(|stock| stock.set(true));
    let mut drive = CpuRoleDrive::idle();
    drive.begin();
    engine::rr_host::mark_cpu_take();
    drive
}

#[test]
fn wait_veto_survives_neutral_cpu_record_lockout_and_standby() {
    use model::{input_delay::MappedInputs, recording::{CpuRoleDrive, Inject, LOCKOUT_FRAMES, Phase}};
    let _guard = SUITE.lock().unwrap_or_else(|e| e.into_inner());
    let native = || unsafe { cpu::cpu_transition_term_hook(BODY, CLIMB) };
    cpu::configure_wait();
    engine::rr_host::clear_cpu_take();
    ORDINARY.with(|count| count.set(0));
    for _ in 0..140 {
        assert!(!native(), "stock climb allowed before the CPU Record chord");
    }
    assert_eq!(ORDINARY.with(Cell::get), 140);

    let mut drive = CpuRoleDrive::idle();
    drive.begin();
    engine::rr_host::mark_cpu_take();
    assert_eq!(drive.phase(), Phase::Lockout);
    let first = apply_cpu_control(&mut drive);
    assert_eq!(first.write, Some(Inject::NEUTRAL));
    assert!(first.hold_cliff_timer);
    let lockout = native();
    for _ in 1..LOCKOUT_FRAMES {
        assert!(drive.control().hold_cliff_timer);
    }
    assert_eq!(drive.phase(), Phase::Standby);
    let mut mapped = MappedInputs::NEUTRAL;
    assert_eq!(drive.poll(&mut mapped), None);
    let standby = apply_cpu_control(&mut drive);
    assert_eq!(standby.write, Some(Inject::NEUTRAL));
    assert!(standby.hold_cliff_timer);
    let standby_answer = native();
    for term in [JUMP, DROP] {
        assert!(unsafe { cpu::cpu_transition_term_hook(BODY, term) }, "neutral take changed unrelated term {term}");
    }
    engine::rr_host::clear_cpu_take();
    assert_eq!((lockout, standby_answer), (false, false),
        "the next stock-true climb after 140 Wait denials, and the neutral Standby climb, must remain denied");
}

#[test]
fn driven_climb_and_unrelated_cliff_terms_keep_the_stock_answer() {
    use model::{input_delay::MappedInputs, recording::{LOCKOUT_FRAMES, Phase}};
    let _guard = SUITE.lock().unwrap_or_else(|e| e.into_inner());
    let mut drive = take_on_wait();
    for _ in 0..LOCKOUT_FRAMES {
        assert!(drive.control().hold_cliff_timer);
    }
    let mut mapped = MappedInputs { lstick_x: 120, ..MappedInputs::NEUTRAL };
    assert_eq!(drive.poll(&mut mapped).unwrap().lstick_x, 120);
    assert_eq!(mapped, MappedInputs::NEUTRAL);
    assert_eq!(drive.phase(), Phase::Recording);
    // A left-edge holder faces into the stage. Full right is a real toward-stage sample.
    let delivered = apply_cpu_control(&mut drive);
    assert_eq!(CPU_PAD.with(Cell::get).clamped_x, 1.0);
    assert_eq!(delivered.write.unwrap().clamped_x, 1.0);
    assert!(!delivered.hold_cliff_timer);
    for stock in [true, false] {
        STOCK.with(|original| original.set(stock));
        for term in [CLIMB, JUMP, DROP] {
            assert_eq!(unsafe { cpu::cpu_transition_term_hook(BODY, term) }, stock, "term {term}");
        }
    }
    engine::rr_host::clear_cpu_take();
}

#[test]
fn old_climb_is_consumed_before_taunt_and_a_new_climb_belongs_to_either_facing() {
    use model::{input_delay::MappedInputs, recording::{LOCKOUT_FRAMES, Phase}};
    let _guard = SUITE.lock().unwrap_or_else(|e| e.into_inner());
    for facing in [-1, 1] {
        LEDGE_FACING.set(f32::from(facing));
        let mut drive = take_on_wait();
        TO_CLIMB.set(true); // previous AI stick requested climb while Wait repeatedly vetoed the term
        cpu::retire(&|| false);
        assert!(TO_CLIMB.get(), "a retired body cannot consume a pending command");
        for _ in 0..LOCKOUT_FRAMES { apply_cpu_control(&mut drive); }
        assert!(!TO_CLIMB.get());
        let native = || unsafe { cpu::cpu_transition_term_hook(BODY, CLIMB) };
        let mut taunt = MappedInputs { buttons: 0x1000, ..MappedInputs::NEUTRAL };
        drive.poll(&mut taunt).unwrap();
        apply_cpu_control(&mut drive);
        assert_eq!(drive.phase(), Phase::Recording);
        assert!(!native(), "starting Recording did not command climb");
        let mut toward = MappedInputs { lstick_x: facing * 120, ..MappedInputs::NEUTRAL };
        drive.poll(&mut toward).unwrap();
        apply_cpu_control(&mut drive);
        assert!(native());
        let mut neutral = MappedInputs::NEUTRAL;
        drive.poll(&mut neutral).unwrap();
        apply_cpu_control(&mut drive);
        assert!(native(), "preserve this owner's buffered command after release");
        INTERRUPT.set(Some((Probe::Status, Replacement::Entry)));
        TO_CLIMB.set(false);
        assert!(native(), "a replacement must keep stock");
        engine::rr_host::clear_cpu_take();
        assert!(!native(), "hand back to ordinary Wait");
    }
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
