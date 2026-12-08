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
static GAPS: AtomicU64 = AtomicU64::new(1 << 32);
static SWITCH_AT_BODY: AtomicBool = AtomicBool::new(false);
static REARM_AT_CAS: AtomicBool = AtomicBool::new(false);

mod chords {
    use super::*;
    use features::target_trace;
    #[derive(Copy, Clone)] pub enum Request { InputRecord }
    struct State { detector: Detector, record_owner: Option<(u32, u32)> }
    struct Detector;
    impl Detector { fn consume(&mut self, _: Request) -> bool { EDGE.swap(false, AcqRel) } }
    struct Lock(std::sync::Mutex<State>);
    impl Lock { fn lock(&self) -> std::sync::MutexGuard<'_,State> { self.0.lock().unwrap() } }
    static STATE: Lock = Lock(std::sync::Mutex::new(State { detector: Detector, record_owner: None }));
    fn retire_detector(_: &mut State) {}
    fn note_pending(_: &State) {}
    pub fn press() {
        bind_record(&mut STATE.lock(), super::target_trace::record_owner());
        EDGE.store(true, Release);
    }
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
        type Game = ();
        struct TraceTake;
        impl TraceTake { fn new(_: usize, _: usize) -> Option<Self> { Some(Self) } }
        const MAX_FRAMES: usize = 1;
        const MAX_HITS: usize = 1;
        struct Session { pending: Option<TraceTake> }
        impl Session { fn bind(&mut self, _: Game) {} }
        struct Lock(std::sync::Mutex<Session>);
        impl Lock { fn lock(&self) -> std::sync::MutexGuard<'_, Session> { self.0.lock().unwrap() } }
        static SESSION: Lock = Lock(std::sync::Mutex::new(Session { pending: None }));
        static CAPTURED: AtomicU32 = AtomicU32::new(0);
        static FULL: AtomicBool = AtomicBool::new(false);
        fn worker_session(s: &mut Session, _: u32) -> &mut Session { s }
        mod replay_capture { pub fn capture_ready() -> bool { true } pub fn editor_open() -> bool { false } }
        fn interpose_at_cas() {
            if REARM_AT_CAS.swap(false, AcqRel) {
                record_cancel();
                assert_eq!(status(), 16 | IDLE);
                assert!(arm(()));
                assert_eq!(record_owner(), Some((16 | ARMED, 2)));
            }
        }
        // TRACE_ARM
        // TRACE_CANCEL
        // TRACE_CAS
        // TRACE_CHORD
        // TRACE_OWNER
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
                    chords::press();
                }
                Some(77)
            }
        }
        fn load_consts() -> bool { true }
        fn tint(_: scene::Session, _: usize, _: u8) {}
        // TINT_PLAYER
    }
    pub fn late_phase(owner: u64) { target_trace::record_chord(owner, (ARMED, 1)); }
}
use features::target_trace;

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
    chords::press();
    unsafe { features::recorder::tint_player(2, 77); }
    assert_eq!(STATUS.load(Acquire), 8 | FINISH);

    // Native Change Stage replaces the terrain, not the practice or P1 body.
    STATUS.store(8 | ARMED, Release);
    chords::press(); // Start was pressed for the outgoing take.
    STATUS.store(16 | ARMED, Release); // The worker arms a fresh take after activation.
    unsafe { features::recorder::tint_player(2, 77); }
    assert_eq!(STATUS.load(Acquire), 16 | ARMED, "an outgoing stage press started the successor take");
    features::target_trace::record_chord(2, (8 | ARMED, 1)); // Already consumed on the old stage.
    assert_eq!(STATUS.load(Acquire), 16 | ARMED);
    chords::press();
    GAPS.store(2 << 32, Release); // Same stage and phase, another take.
    unsafe { features::recorder::tint_player(2, 77); }
    assert_eq!(STATUS.load(Acquire), 16 | ARMED);
    chords::press();
    unsafe { features::recorder::tint_player(2, 77); }
    assert_eq!(STATUS.load(Acquire), 16 | RECORDING);
    chords::press(); // Stop must not become ordinary Record on retirement.
    STATUS.store(24 | IDLE, Release);
    assert!(!chords::consume_record(2, None));
    chords::press();
    assert!(chords::consume_record(2, None));

    // Run the real cancel and arm after the old Start's validation, immediately before its CAS.
    GAPS.store(1 << 32, Release);
    STATUS.store(16 | ARMED, Release);
    chords::press();
    REARM_AT_CAS.store(true, Release);
    unsafe { features::recorder::tint_player(2, 77); }
    assert!(!REARM_AT_CAS.load(Acquire));
    assert_eq!(target_trace::record_owner(), Some((16 | ARMED, 2)), "the old Start changed the rearmed take at the CAS boundary");
    chords::press();
    unsafe { features::recorder::tint_player(2, 77); }
    assert_eq!(target_trace::record_owner(), Some((16 | RECORDING, 2)));
}
