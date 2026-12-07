use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::{AcqRel, Acquire, Release}};
use std::sync::{Mutex, MutexGuard};
static OWNER: AtomicU64 = AtomicU64::new(1);
static EPOCH: AtomicU32 = AtomicU32::new(11);
static STATUS: AtomicU32 = AtomicU32::new(10);
static INTERPOSE: AtomicU32 = AtomicU32::new(0);
static STATE_READS: AtomicUsize = AtomicUsize::new(0);
static GAPS: AtomicU64 = AtomicU64::new(11 << 32);
static CAPTURED: AtomicU32 = AtomicU32::new(0);
static FULL: AtomicBool = AtomicBool::new(false);
const PHASE: u32 = 7;
const FINISH: u32 = 3;
fn status() -> u32 { STATUS.load(Acquire) }
fn transition(_: u32, _: u32) -> bool { false }
mod worker { pub fn wake() {} }
mod scene {
    pub static PRACTICE: Clock = Clock;
    pub struct Clock;
    impl Clock {
        pub fn reset_dispatch(&self, owner: u64) -> Option<()> {
            (super::OWNER.load(super::Acquire) == owner).then_some(())
        }
    }
}
mod hitbox {
    #[derive(Clone, Copy)] pub struct Life { pub id: u32 }
    #[derive(Clone, Copy)] pub struct QueuedFighter { pub origin: u64, pub accessor: usize, pub life: Life, pub trace_epoch: u32 }
    impl QueuedFighter {
        pub fn trace_owned(self) -> bool {
            super::OWNER.load(super::Acquire) == self.origin && super::EPOCH.load(super::Acquire) == self.trace_epoch
        }
        pub fn trace_player_live(self) -> bool { self.trace_owned() }
    }
}
extern crate self as smash;
pub mod app { pub struct BattleObjectModuleAccessor(pub u8); }
mod facts { pub fn fact_practice_enabled() -> bool { true } }
fn interpose(step: u32) {
    assert!(SESSION.try_lock().is_some(), "native read ran with the trace session held");
    if INTERPOSE.compare_exchange(step, 0, AcqRel, Acquire).is_ok() {
        OWNER.store(2, Release); EPOCH.store(12, Release); STATUS.store(18, Release); GAPS.store(12 << 32, Release);
    }
}
fn root_z(_: usize) -> Option<f32> { interpose(1); Some(2.0) }
struct Pose([u32; 2]); impl Pose { fn get(&self) -> Option<()> { Some(()) } }
struct Start { facing: f32, fighter_kind: i32, status: i32 }
struct Frame { x: f32, y: f32, start: Start, pose: Pose }
mod replay_capture {
    pub fn state_if_current(_: &mut crate::app::BattleObjectModuleAccessor, live: &dyn Fn() -> bool) -> Option<crate::Frame> {
        assert!(live()); super::STATE_READS.fetch_add(1, super::AcqRel);
        super::interpose(2);
        live().then_some(crate::Frame { x: 0.0, y: 0.0, start: crate::Start { facing: 1.0, fighter_kind: 7, status: 42 }, pose: crate::Pose([1, 2]) })
    }
}
#[derive(Clone, Copy)] struct TracePose { at: [f32; 2], kind: i32, facing: f32, motion: [u32; 2] }
struct TraceHit;
// Keep both inputs as the metadata witness; step 3 retires the source after classification.
mod input_display {
    pub fn trace_special(status: i32, identity: impl FnOnce(usize) -> Option<(u64,u8)>) -> Option<(i32, i32)> {
        Some((status, identity(2)?.0 as i32))
    }
}
mod move_names {
    pub fn trace_identity(_: usize, kind: i32, _: usize, live: &dyn Fn() -> bool) -> Option<(u64,u8)> {
        super::interpose(3); live().then_some((kind as u64, 2))
    }
}
#[derive(Default)] struct TraceTake(Vec<(bool, Option<(i32, i32)>)>);
impl TraceTake {
    fn len(&self) -> usize { self.0.len() }
    fn push(&mut self, pose: Option<TracePose>, _: u32, _: f32, _: &[TraceHit]) -> bool { self.0.push((pose.is_some(), None)); true }
    fn mark_special(&mut self, special: Option<(i32, i32)>) { self.0.last_mut().unwrap().1 = special; }
}
struct Session { epoch: u32, pending: Option<TraceTake> }
struct Slot(Mutex<Option<Session>>);
impl Slot { fn try_lock(&self) -> Option<MutexGuard<'_, Option<Session>>> { self.0.try_lock().ok() } }
static SESSION: Slot = Slot(Mutex::new(None));
mod target_trace {
    use super::*;
    // ACTUAL_PUSH_GAPS
    // ACTUAL_SAMPLE
}
#[test]
fn trace_sample_lifetime_interposition() {
    let mut actor = app::BattleObjectModuleAccessor(7);
    let accessor = &mut actor as *mut _ as usize;
    let fighter = hitbox::QueuedFighter { origin: 1, life: hitbox::Life { id: 9 }, accessor, trace_epoch: 11 };
    for interrupt in [1, 2, 3] {
        OWNER.store(1, Release); EPOCH.store(11, Release); STATUS.store(10, Release); GAPS.store(11 << 32, Release);
        *SESSION.try_lock().unwrap() = Some(Session { epoch: 8, pending: Some(TraceTake::default()) });
        STATE_READS.store(0, Release); INTERPOSE.store(interrupt, Release);
        unsafe { target_trace::sample(fighter, (10, 11), Some(&[])) };
        assert_eq!(STATE_READS.load(Acquire), usize::from(interrupt >= 2));
        assert_eq!(CAPTURED.load(Acquire), 0);
        assert_eq!(SESSION.try_lock().unwrap().as_ref().unwrap().pending.as_ref().unwrap().len(), 0);
        assert_eq!(GAPS.load(Acquire), 12 << 32);
    }
    EPOCH.store(13, Release); // Restore invalidates old geometry within the same recording.
    let next = hitbox::QueuedFighter { origin: 2, trace_epoch: 13, ..fighter };
    *SESSION.try_lock().unwrap() = Some(Session { epoch: 16, pending: Some(TraceTake::default()) });
    let busy = SESSION.try_lock().unwrap();
    unsafe { target_trace::sample(fighter, (10, 11), None) };
    assert_eq!(GAPS.load(Acquire), 12 << 32);
    unsafe { target_trace::sample(next, (18, 12), None) };
    assert_eq!(GAPS.load(Acquire), (12 << 32) | 1);
    unsafe { target_trace::sample(next, (18, 11), None) }; // prior take, same practice and status
    assert_eq!(GAPS.load(Acquire), (12 << 32) | 1);
    drop(busy);
    unsafe { target_trace::sample(next, (18, 12), Some(&[])) };
    unsafe { target_trace::sample(next, (18, 12), None) };
    assert_eq!(SESSION.try_lock().unwrap().as_ref().unwrap().pending.as_ref().unwrap().0,
        [(false, None), (true, Some((42, 7))), (false, None)]);
}
