use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
static OWNER: AtomicUsize = AtomicUsize::new(1);
static BODY: AtomicUsize = AtomicUsize::new(5);
static STAGE: AtomicUsize = AtomicUsize::new(4);
static INTERRUPT: AtomicUsize = AtomicUsize::new(0);
static Y_READS: AtomicUsize = AtomicUsize::new(0);
mod placement {
    #[derive(Clone, Copy)] pub(crate) struct Actor { pub origin: usize, pub accessor: usize }
    impl Actor { pub fn live(self) -> bool { crate::OWNER.load(crate::Relaxed) == self.origin && crate::BODY.load(crate::Relaxed) == self.accessor } }
}
mod model { pub mod state {
    // ACTUAL_READ
} }
mod natives {
    use super::*;
    pub fn module_accessor(_: usize) -> Option<usize> { Some(BODY.load(Relaxed)) }
    pub fn stage_id() -> i32 { STAGE.load(Relaxed) as i32 }
    pub fn pos_x(_: usize) -> f32 {
        match INTERRUPT.swap(0, Relaxed) { 1 => OWNER.store(2, Relaxed), 2 => BODY.store(6, Relaxed), 3 => STAGE.store(5, Relaxed), _ => () }
        1.0
    }
    pub fn pos_y(_: usize) -> f32 { Y_READS.fetch_add(1, Relaxed); 2.0 }
}
mod trace {
    use super::*;
    fn root_z(_: usize) -> Option<f32> { Some(3.0) }
    // SOURCE
    // ROOT
    pub(super) unsafe fn sample(actor: placement::Actor) -> Option<[f32; 3]> { held_root(actor.accessor, &|| held_source(actor, 4)) }
}
#[test]
fn trace_held_pose_interposition() {
    for changed in [1, 2, 3, 0] {
        OWNER.store(1, Relaxed); BODY.store(5, Relaxed); STAGE.store(4, Relaxed); Y_READS.store(0, Relaxed);
        INTERRUPT.store(changed, Relaxed);
        let root = unsafe { trace::sample(placement::Actor { origin: 1, accessor: 5 }) };
        assert_eq!(root, (changed == 0).then_some([1.0, 2.0, 3.0]));
        assert_eq!(Y_READS.load(Relaxed), usize::from(changed == 0));
    }
}
