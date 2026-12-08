use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::{Acquire, AcqRel, Release}};

mod runtime {
    pub mod scene {
        pub type Session = u64;
        pub struct Clock;
        pub static PRACTICE: Clock = Clock;
        pub static SERIAL: super::super::AtomicU64 = super::super::AtomicU64::new(1);
        impl Clock {
            pub fn owns(&self, owner: Session) -> bool { receipt() == Some(owner) }
        }
        pub fn receipt() -> Option<Session> { Some(SERIAL.load(super::super::Acquire)) }
    }
    pub mod lobby { pub mod training { pub use crate::practice; } }
}
pub mod practice {
    pub fn enabled() -> bool { true }
    pub fn owned() -> bool { true }
}
const IDLE: u32 = 0;
const ARMED: u32 = 1;
const RECORDING: u32 = 2;
const FINISH: u32 = 3;
const PHASE: u32 = 7;
static STATUS: AtomicU32 = AtomicU32::new(IDLE);
static EDGE: AtomicBool = AtomicBool::new(false);
static SWITCH_AT_BODY: AtomicBool = AtomicBool::new(false);

mod chords {
    use super::*;
    #[derive(Copy, Clone)] pub enum Request { InputRecord }
    struct Holder { detector: Detector }
    struct Detector;
    impl Detector { fn consume(&mut self, _: Request) -> bool { EDGE.swap(false, AcqRel) } }
    struct Lock(std::sync::Mutex<Holder>);
    impl Lock { fn lock(&self) -> std::sync::MutexGuard<'_,Holder> { self.0.lock().unwrap() } }
    static STATE: Lock = Lock(std::sync::Mutex::new(Holder { detector: Detector }));
    fn retire_detector(_: &mut Holder) {}
    fn note_pending(_: &Holder) {}
    // CHORD_OWNER
}
mod features {
    use super::*;
    pub mod hitbox { pub fn expire_trace_receipts() {} }
    pub mod target_trace {
        use super::*;
        use runtime::scene;
        mod worker { pub fn wake() {} }
        fn status() -> u32 { STATUS.load(Acquire) }
        fn phase() -> u32 { status() & PHASE }
        // TRACE_CAS
        // TRACE_CHORD
        pub fn record_chord_owned() -> bool { matches!(phase(), ARMED | RECORDING | FINISH) }
    }
    pub mod recorder {
        use super::*;
        use chords::Request;
        use runtime::scene;
        use std::sync::atomic::Ordering;
        static ENABLED: AtomicBool = AtomicBool::new(true);
        mod recording_host { pub fn player_tint() -> Option<u8> { None } }
        mod natives {
            use super::*;
            pub fn module_accessor(_: usize) -> Option<usize> {
                if SWITCH_AT_BODY.swap(false, AcqRel) {
                    scene::SERIAL.store(2, Release);
                    STATUS.store(8 | ARMED, Release);
                    EDGE.store(true, Release);
                }
                Some(77)
            }
        }
        fn load_consts() -> bool { true }
        fn tint(_: scene::Session, _: usize, _: u8) {}
        // TINT_PLAYER
    }
    pub fn late_phase(owner: u64) { target_trace::record_chord(owner); }
}

#[test]
fn a_suspended_player_cannot_consume_or_act_on_the_next_practice_record_press() {
    runtime::scene::SERIAL.store(1, Release);
    STATUS.store(ARMED, Release);
    SWITCH_AT_BODY.store(true, Release);
    unsafe { features::recorder::tint_player(1, 77); }
    assert!(EDGE.load(Acquire), "B retains its new Record chord");
    assert_eq!(STATUS.load(Acquire), 8 | ARMED);
    features::late_phase(1);
    assert_eq!(STATUS.load(Acquire), 8 | ARMED, "a delayed accepted A edge cannot move B to Recording");
    unsafe { features::recorder::tint_player(2, 77); }
    assert!(!EDGE.load(Acquire));
    assert_eq!(STATUS.load(Acquire), 8 | RECORDING);
    features::late_phase(1);
    assert_eq!(STATUS.load(Acquire), 8 | RECORDING, "a delayed A edge cannot finish B's recording");
    EDGE.store(true, Release);
    unsafe { features::recorder::tint_player(2, 77); }
    assert_eq!(STATUS.load(Acquire), 8 | FINISH);

    // Native Change Stage replaces the terrain, not the practice or P1 body.
    STATUS.store(8 | ARMED, Release);
    EDGE.store(true, Release); // Start was pressed for the outgoing take.
    STATUS.store(16 | ARMED, Release); // The worker arms a fresh take after activation.
    unsafe { features::recorder::tint_player(2, 77); }
    assert_eq!(STATUS.load(Acquire), 16 | ARMED, "an outgoing stage press started the successor take");
}
