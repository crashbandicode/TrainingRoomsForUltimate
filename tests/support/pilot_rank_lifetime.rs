use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

static SERVICE: AtomicUsize = AtomicUsize::new(0);
static OBJECT: AtomicUsize = AtomicUsize::new(10);
static PRESENT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
static DECISION: AtomicU64 = AtomicU64::new(0);
static PHASE: AtomicUsize = AtomicUsize::new(1); // A, mode-only closing, real match, B
static LOCAL_BODY: AtomicUsize = AtomicUsize::new(10);
static CTRL: AtomicUsize = AtomicUsize::new(0);
static AI: AtomicUsize = AtomicUsize::new(0);
static RANDOM: AtomicUsize = AtomicUsize::new(0);
static RANK: AtomicUsize = AtomicUsize::new(92);
static BASE: AtomicUsize = AtomicUsize::new(0);
static READ_WANTED: AtomicU64 = AtomicU64::new(0);
fn clear_output() {}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Session(u64);
impl Session { fn serial(self) -> u64 { self.0 } }
struct Clock;
static PRACTICE: Clock = Clock;
impl Clock {
    fn owns(&self, owner: Session) -> bool { PHASE.load(Ordering::Relaxed) as u64 == owner.0 }
    fn retiring_without_destruction(&self, owner: Session) -> bool {
        owner.0 == 1 && PHASE.load(Ordering::Relaxed) == 2
    }
    fn closed_without_destruction(&self, _: Session) -> bool { false }
}
mod runtime {
    pub mod features { pub mod cpu {
        use crate::{CPU, model::cpu::role::FrameReceipt};
        // ACTUAL_PLAYER_FRAME
    } }
    pub mod scene {
        pub(crate) use crate::Session;
        pub(crate) fn receipt() -> Option<Session> { crate::current_scene().map(|s| Session(s.0)) }
        pub(crate) fn can_return_in_mode(owner: crate::Session) -> bool {
            crate::PRACTICE.retiring_without_destruction(owner)
        }
    }
    pub mod roster { pub mod character_roster { pub fn busy() -> bool { false } } }
}
mod model { pub mod cpu { pub mod role {
// ACTUAL_ROLE
} } }
struct Cpu { roles: model::cpu::role::RoleTable }
static CPU: Mutex<Option<Cpu>> = Mutex::new(Some(Cpu { roles: model::cpu::role::RoleTable::new() }));
struct BattleObjectModuleAccessor(u8);
mod p1 {
    use super::*;
    // ACTUAL_P1
}
use p1::PilotOwner;
#[derive(Clone, Copy, PartialEq, Eq)]
struct Scene(u64);
impl Scene { fn key(self) -> u64 { self.0 } }
fn current_scene() -> Option<Scene> {
    match PHASE.load(Ordering::Relaxed) { 1 => Some(Scene(1)), 4 => Some(Scene(4)), _ => None }
}
#[derive(Clone, Copy)]
struct Binding {
    scene: Scene, local_entry: i32, peer_entry: i32, bodies: [usize; 2], local_boid: u32,
    peer_boid: u32, ctrl: usize, ai: usize, slot: u8,
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct Native { ctrl: usize, ai: usize, service: usize, random: usize, slot: u8 }
mod natives {
    pub fn fighter_entry(entry: i32) -> usize { entry as usize + 20 }
    pub fn entry_active_body(entry: usize) -> usize {
        if entry == 20 { crate::LOCAL_BODY.load(crate::Ordering::Relaxed) } else { 11 }
    }
    pub fn fighter_accessor(body: usize) -> usize { body }
    pub fn battle_object_id(body: usize) -> u32 { if body == crate::LOCAL_BODY.load(crate::Ordering::Relaxed) { crate::OBJECT.load(crate::Ordering::Relaxed) as u32 } else { 11 } }
}
mod core_native {
    use super::*;
    pub mod offsets { pub const AI_SET_RANK: usize = 0; }
    pub fn controller(_: usize, _: usize) -> Result<(usize, usize), ()> { Ok((CTRL.load(Ordering::Relaxed), 7)) }
    pub fn resolve(_: usize, ctrl: usize, _: usize, slot: u8) -> Result<Native, ()> {
        Ok(Native { ctrl, ai: AI.load(Ordering::Relaxed), slot, service: SERVICE.load(Ordering::Relaxed), random: RANDOM.load(Ordering::Relaxed) })
    }
    pub fn service(_: usize) -> Option<usize> { Some(SERVICE.load(Ordering::Relaxed)) }
    pub fn rank(_: Native) -> i32 { RANK.load(Ordering::Relaxed) as i32 }
    pub fn ai_stream(_: usize) -> Option<usize> { Some(RANDOM.load(Ordering::Relaxed)) }
}
mod field {
    pub unsafe fn read_unchecked<T: Copy>(address: usize, offset: usize) -> T { ((address + offset) as *const T).read_volatile() }
    pub unsafe fn write_unchecked<T: Copy>(address: usize, offset: usize, value: T) { ((address + offset) as *mut T).write_volatile(value); }
}
unsafe fn read<T: Copy>(address: usize) -> T { field::read_unchecked(address, 0) }
unsafe fn ptr(address: usize) -> Option<usize> { Some(read(address)) }
struct Mutex<T>(std::sync::Mutex<T>);
impl<T> Mutex<T> {
    const fn new(value: T) -> Self { Self(std::sync::Mutex::new(value)) }
    fn try_lock(&self) -> Option<std::sync::MutexGuard<'_, T>> { self.0.try_lock().ok() }
}
mod native_loan {
// ACTUAL_LOAN
}
use native_loan::BorrowAccess;
mod transaction {
// ACTUAL_TRANSACTION
}
// ACTUAL_VISIT_AND_RANK
// ACTUAL_DEPARTURE

unsafe extern "C" fn restore_rank(ctrl: usize, rank: i32) {
    assert_eq!(ctrl, CTRL.load(Ordering::Relaxed));
    RANK.store(rank as usize, Ordering::Relaxed);
    field::write_unchecked(RANDOM.load(Ordering::Relaxed), 0, [8u8; 20]);
}

use core_native::service as ai_service_singleton;

struct Run { owner: PilotOwner, binding: Binding, random: [u8; 20] }
mod core_pad {
    pub fn from_ai(buttons: u32, x: f32, y: f32) -> u32 { assert_eq!((x,y), (1.0,-0.5)); buttons }
    pub fn pack(buttons: u32) -> u64 { u64::from(buttons) }
}
unsafe fn stock_reset(ai: usize) {
    assert_eq!(ai, AI.load(Ordering::Relaxed));
    assert_eq!(read::<u8>(SERVICE.load(Ordering::Relaxed) + 0x80), 1);
}
unsafe fn stock_think(ai: usize) {
    assert_eq!(ai, AI.load(Ordering::Relaxed));
    let ctrl = CTRL.load(Ordering::Relaxed);
    field::write_unchecked(ctrl, 0xc, 55u32);
    field::write_unchecked(ctrl, 0x10, 1.0f32);
    field::write_unchecked(ctrl, 0x14, -0.5f32);
}
// ACTUAL_ARM
// ACTUAL_THINK
mod cpu_pilot {
    use super::*;
    pub(super) fn installed() -> bool { PRESENT.load(Ordering::Relaxed) }
    pub(super) unsafe fn on_frame(owner: PilotOwner, _: &mut BattleObjectModuleAccessor) {
        let n = core_native::resolve(0, CTRL.load(Ordering::Relaxed), 7, 0).unwrap();
        let scene = current_scene().unwrap();
        let binding = Binding { scene, local_entry: 0, peer_entry: if scene.0 == 4 {4} else {1},
            bodies: [LOCAL_BODY.load(Ordering::Relaxed), 11], local_boid: 10, peer_boid: 11, ctrl: n.ctrl, ai: n.ai, slot: 0 };
        let visit = PilotVisit { owner, binding, n };
        let Some(random) = arm_native(visit, 81) else { return; };
        let mut run = Run { owner, binding, random };
        if let Some(pad) = think(&mut run, n) { DECISION.store(pad, Ordering::Relaxed); }
    }
}

#[test]
fn p1_native_selection_and_handback() {
    let mut fighter = BattleObjectModuleAccessor(0);
    let local = &mut fighter as *mut _ as usize;
    LOCAL_BODY.store(local, Ordering::Relaxed);
    let mut service_mem = [0u8; 0xa0];
    let service = service_mem.as_mut_ptr() as usize;
    SERVICE.store(service, Ordering::Relaxed);
    let mut ctrl_mem = [0usize; 15];
    let mut ai_mem = [0usize; 46];
    let mut stream = [3u8; 20];
    let ctrl = ctrl_mem.as_mut_ptr() as usize;
    let ai = ai_mem.as_mut_ptr() as usize;
    let random = stream.as_mut_ptr() as usize;
    CTRL.store(ctrl, Ordering::Relaxed);
    AI.store(ai, Ordering::Relaxed);
    RANDOM.store(random, Ordering::Relaxed);
    BASE.store(restore_rank as *const () as usize, Ordering::Relaxed);
    unsafe {
        field::write_unchecked(ctrl, 0x58, ai);
        field::write_unchecked(ai, 8, ctrl);
    }
    let binding = Binding { scene: Scene(1), local_entry: 0, peer_entry: 1, bodies: [local, 11],
        local_boid: 10, peer_boid: 11, ctrl, ai, slot: 0 };
    let entry_frame = |mode| {
        let mut cpu = CPU.try_lock().unwrap();
        let roles = &mut cpu.as_mut().unwrap().roles;
        roles.observe_scene(Some(mode));
        let frame = roles.receipt(0).unwrap();
        assert!(!roles.owns_accessor(frame, local), "ordinary P1 has no registered CPU role");
        frame
    };
    let owner = unsafe { p1::incoming(local, Some((Session(1), entry_frame(model::cpu::role::Scene::Training)))) }.unwrap();
    let visit = PilotVisit { owner, binding, n: Native { ctrl, ai, service, random, slot: 0 } };
    assert!(unsafe { visit.pilot_current() });
    let issue = || { *RANK_LOAN.try_lock().unwrap() = Some(RankLoan { visit, previous: 17 }); };
    issue();
    PHASE.store(2, Ordering::Relaxed);
    assert!(!unsafe { visit.pilot_current() });
    end_practice(owner.session);
    assert_eq!(RANK.load(Ordering::Relaxed), 17, "mode-only retirement returns the surviving actor's rank");
    assert_eq!(stream, [3; 20]);
    // Same storage in a real match and then B; neither may inherit A's queued return.
    for phase in [3, 4] {
        issue();
        RANK.store(99, Ordering::Relaxed);
        PHASE.store(phase, Ordering::Relaxed);
        assert!(!unsafe { visit.pilot_current() });
        end_practice(owner.session);
        assert_eq!(RANK.load(Ordering::Relaxed), 99);
    }
    PHASE.store(1, Ordering::Relaxed);
    issue();
    let active = RANK_ACCESS.enter(|| unsafe { return_retired(owner.session) }).unwrap();
    PHASE.store(2, Ordering::Relaxed);
    end_practice(owner.session);
    assert_eq!(RANK.load(Ordering::Relaxed), 99);
    drop(active);
    assert_eq!(RANK.load(Ordering::Relaxed), 17);
    // A's practice persists but stock replaced its actual controller.
    PHASE.store(1, Ordering::Relaxed);
    issue();
    RANK.store(99, Ordering::Relaxed);
    CTRL.store(81, Ordering::Relaxed);
    assert!(!unsafe { visit.pilot_actor_returnable() });
    end_practice(owner.session);
    assert_eq!(RANK.load(Ordering::Relaxed), 99);
    CTRL.store(ctrl, Ordering::Relaxed);
    for (serial, mode) in [(1, model::cpu::role::Scene::Training), (4, model::cpu::role::Scene::Lobby)] {
        PHASE.store(serial, Ordering::Relaxed);
        let frame = entry_frame(mode);
        let issue = || unsafe { p1::incoming(local, Some((Session(serial as u64), frame))) };
        assert!(unsafe { p1::incoming(11, Some((Session(serial as u64), frame))) }.is_none());
        DECISION.store(0, Ordering::Relaxed);
        unsafe { p1::frame(issue()) };
        assert_eq!(DECISION.load(Ordering::Relaxed), 55);
        DECISION.store(0, Ordering::Relaxed);
        let late = issue();
        OBJECT.store(77, Ordering::Relaxed);
        unsafe { p1::frame(late) };
        assert_eq!(DECISION.load(Ordering::Relaxed), 0);
        OBJECT.store(10, Ordering::Relaxed);
        let late = issue();
        CPU.try_lock().unwrap().as_mut().unwrap().roles.retire_entry(0);
        unsafe { p1::frame(late) };
        assert_eq!(DECISION.load(Ordering::Relaxed), 0);
        PRESENT.store(false, Ordering::Relaxed);
        assert!(unsafe { p1::incoming(local, Some((Session(serial as u64), entry_frame(mode)))) }.is_none());
        PRESENT.store(true, Ordering::Relaxed);
    }

}
