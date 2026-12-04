"""Run BTT placement, Ready, and menu-close decisions against delayed course work."""
import os
from pathlib import Path
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]


def item(text, start):
    at = text.index(start)
    depth = 0
    for end in range(text.index("{", at), len(text)):
        depth += (text[end] == "{") - (text[end] == "}")
        if not depth:
            return text[at:end + 1]
    raise ValueError(start)


def main():
    btt = (ROOT / "src/model/btt.rs").read_text()
    runtime = (ROOT / "src/runtime/features/btt.rs").read_text()
    poll = item(runtime, "pub unsafe fn poll(")
    select = poll[poll.index("let hide = "):poll.index("    publish_course_rules(")]
    dispatch = poll[poll.index("    dispatch("):poll.rindex("    hide")]
    functions = "\n".join(item(btt, name) for name in (
        "pub fn phase(", "fn red(", "fn ready(", "fn restart(", "pub fn take_ask(",
        "pub fn take_reload(", "pub fn feed(", "fn load(&mut self, pick:", "pub fn apply(",
        "pub(crate) fn replace_course_rules(", "pub fn set_attempt_signatures(", "pub fn pass_indexed(",
        "pub fn pass_indexed_with_key(", "pub fn target_position(", "fn position_at(", "pub fn target_key(",
    ))
    probe = r"""
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
PHASE
PAD
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
ATTEMPT_CHANGE
const MAX: usize = 30;
const PLUS: u8 = 12;
const DEAD: f32 = 0.3;
fn bit(x: u8) -> u16 { 1 << x }
struct Streak;
impl Streak {
    fn enabled(&self) -> bool { false }
    fn restart(&mut self, _: bool) {}
}
mod eggs { pub fn age<T>(_: &mut T, _: bool) {} }
fn result_tick(_: &mut u16, _: bool) -> bool { false }
#[derive(Clone, Copy, Debug, PartialEq)]
struct FixedPath<const N: usize>(&'static str);
impl<const N: usize> FixedPath<N> {
    fn as_str(&self) -> &str { self.0 }
}
#[derive(Clone, Copy, Debug)]
struct RuleHandle(u32);
#[derive(Clone, Copy, Debug)]
HOT
#[derive(Clone, Copy, Debug)]
ASK
struct Btt {
    phase: Phase, stage: i32, n: usize, purple: u64, broken: u64, at: [[f32; 2]; MAX],
    bursts: [Option<([f32; 2], u16)>; 2], frames: u32, left: u16, still: bool,
    reload: bool, was: u16, layout_pending: bool, msg: ((), u16), streak: Streak,
    attempt_change: Option<AttemptChange>, wrong_flash: u32, unchecked: u8, rules: RuleHandle,
    course_signature: u64, assignment_signature: u64, five: [Option<Hot>; 1], ask: Option<Ask>,
}
impl Btt {
    fn done(&mut self) { self.phase = Phase::Done; }
    fn none(&mut self) {}
    fn say(&mut self, _: bool, _: std::fmt::Arguments) {}
    // The production Plus branch and hot-five Load call are the only placement
    // controls this probe sends. Cursor, camera and other controls are absent.
    fn placing(&mut self, p: Pad, _: u16) {
        let pressed = |x: u8| p.pressed & bit(x) != 0;
        PLUS_BRANCH
        if p.load { self.load(0); }
    }
    FUNCTIONS
}
const HEADER: &str = "";
const DEFAULT_COLOR: [u8; 4] = [0; 4];
fn diagnostic(_: std::fmt::Arguments) {}
mod notices { pub fn post(_: &str, _: &str, _: u16, _: [u8; 4]) {} }
fn on() -> bool { true }
struct Queue(std::sync::Mutex<Vec<Ask>>);
impl Queue {
    fn post(&self, ask: Ask) -> bool { self.0.lock().unwrap().push(ask); true }
}
static ASKS: Queue = Queue(std::sync::Mutex::new(Vec::new()));
struct CourseStart(AtomicU32);
COURSE_IMPL
static COURSE: CourseStart = CourseStart::new();
struct CourseFence(AtomicU32);
COURSE_FENCE_IMPL
static COURSE_FENCE: CourseFence = CourseFence::new();
static COURSE_EPOCH: AtomicU32 = AtomicU32::new(0);
RETIRE_FN
fn publish_course_roots(_: &Btt) {}
static START_SAVE: AtomicBool = AtomicBool::new(true);
enum Game { Btt }
mod hitbox { pub fn target_buff_roles(_: super::Game) {} }
mod states {
    pub fn buff_hold() -> bool { false }
    pub fn request_buffs(_: ()) { panic!("the course restore must take precedence over buffs"); }
}
DISPATCH_FN
struct Sample { held: u16, pressed: u16 }
fn poll(mut mode: &mut Btt, held: u16, pressed: u16, load: bool) {
    let sample = Sample { held, pressed };
    let stick = [0.0; 2];
    let save = false;
    SELECT
    DISPATCH
    let _ = hide;
}
fn assert_clock_held(b: &mut Btt, state: u32) {
    poll(b, 1, 1, false);
    b.pass_indexed(true, |_, _| false);
    assert_eq!((COURSE.state() & CourseStart::MASK, b.phase, b.frames), (state, Phase::Ready, 0));
}
fn main() {
    let id = FixedPath("new-course");
    let mut saved = [[0.0; 2]; MAX];
    saved[..2].copy_from_slice(&[[70.0, 0.0], [80.0, 0.0]]);
    let mut b = Btt {
        phase: Phase::Placing, stage: 10, n: 1, purple: 0, broken: 0, at: [[0.0; 2]; MAX],
        bursts: [None; 2], frames: 0, left: 0, still: false, reload: false, was: 0,
        layout_pending: false, msg: ((), 0), streak: Streak,
        attempt_change: None, wrong_flash: 0, unchecked: 1, rules: RuleHandle(0),
        course_signature: 1, assignment_signature: 2,
        five: [Some(Hot { id, name: FixedPath("New course"), n: 2, at: saved, purple: 0, rules: RuleHandle(7) })],
        ask: None,
    };
    poll(&mut b, 0, 0, true);
    assert_eq!((&b.at[..b.n], b.unchecked, b.rules.0), (&saved[..2], 0, 7));
    assert_eq!(COURSE_EPOCH.load(Ordering::Acquire), 1);
    poll(&mut b, bit(PLUS), bit(PLUS), false);
    assert_eq!(b.phase, Phase::Ready);
    assert_eq!(b.attempt_change, Some(AttemptChange::Fresh));
    let ticket = {
        let asks = ASKS.0.lock().unwrap();
        let [Ask::Use(10, actual_id), Ask::Race(ticket)] = asks.as_slice() else {
            panic!("layout binding must precede the race: {asks:?}");
        };
        assert_eq!(*actual_id, id);
        *ticket
    };

    // A worker is withheld at each step. The active run must not consume
    // gameplay input or tick before the new layout's save-state is ready.
    assert_clock_held(&mut b, 1);
    for (step, state) in [CourseStart::REBOUND, CourseStart::SYNCED, CourseStart::RESTORING].into_iter().enumerate() {
        assert!(COURSE.advance(ticket + step as u32));
        assert_clock_held(&mut b, state);
    }
    COURSE.finish(ticket + 3);
    poll(&mut b, 1, 1, false);
    b.pass_indexed(true, |_, _| false);
    assert_eq!((COURSE.state() & CourseStart::MASK, b.phase, b.frames), (0, Phase::Running, 1));
    close_options::check();
}

mod runtime {
    pub mod ui {
        pub mod facts {
            pub fn fact_practice_enabled() -> bool { true }
        }
    }
}

mod practice {
    use super::{AtomicU32, Ordering};
    pub static SCENE: AtomicU32 = AtomicU32::new(1);
    pub fn btt_scene_generation() -> u32 { SCENE.load(Ordering::Acquire) }
}

mod close_options {
    use super::{AtomicU32, CourseFence, Ordering};
    use std::sync::Mutex;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    COURSE_OPTIONS
    #[derive(Debug)]
    enum CourseEdit { Options(CourseOptions) }
    #[derive(Debug)]
    enum CourseAction { Edit(CourseEdit) }
    #[derive(Debug)]
    struct CourseRequest { stage: i32, epoch: u32, action: CourseAction }
    struct Requests(Mutex<Vec<CourseRequest>>);

    static COURSE_REQUESTS: Requests = Requests(Mutex::new(Vec::new()));
    static COURSE_FENCE: CourseFence = CourseFence::new();
    static COURSE_EPOCH: AtomicU32 = AtomicU32::new(0);
    static MENU_GENERATION: AtomicU32 = AtomicU32::new(1);

    impl Requests {
        fn post(&self, request: CourseRequest) -> bool {
            self.0.lock().unwrap().push(request);
            true
        }
    }

    fn stage() -> i32 { 10 }
    fn complete_course_request() { COURSE_FENCE.complete(); }
    MENU_GENERATION_FN
    RETIRE_FN
    POST_COURSE_FN
    SET_COURSE_OPTIONS_FN

    fn expect_post(options: CourseOptions, epoch: u32) {
        assert!(set_course_options(options));
        let mut posted = COURSE_REQUESTS.0.lock().unwrap();
        let [CourseRequest { stage, epoch: actual, action: CourseAction::Edit(CourseEdit::Options(actual_options)) }] =
            posted.as_slice() else { panic!("expected one course options request, got {posted:?}"); };
        assert_eq!((*stage, *actual, *actual_options), (10, epoch, options));
        assert!(COURSE_FENCE.pending());
        posted.clear();
        complete_course_request();
    }

    pub fn check() {
        let options = CourseOptions { flash: true, counters: false, random: true };
        expect_post(options, 0);

        // A close retained the old opening while Training left and returned to the same stage.
        super::practice::SCENE.store(2, Ordering::Release);
        retire_course_requests();
        assert!(set_course_options(options), "a retired opening needs no refusal");
        let posted = COURSE_REQUESTS.0.lock().unwrap();
        assert!(posted.is_empty(), "retired menu opening queued options in the new Training scene: {posted:?}");
        drop(posted);
        assert!(!COURSE_FENCE.pending(), "retired menu opening consumed a course request slot");

        // The same action remains usable on a new opening of that stage.
        MENU_GENERATION.store(2, Ordering::Release);
        expect_post(options, 1);
    }
}
"""
    replacements = dict([
        ("PHASE", item(btt, "pub enum Phase")),
        ("PAD", item(btt, "pub struct Pad")),
        ("ATTEMPT_CHANGE", item(btt, "pub enum AttemptChange")),
        ("HOT", item(btt, "pub struct Hot")),
        ("ASK", item(btt, "pub enum Ask")),
        ("PLUS_BRANCH", item(btt, "if pressed(PLUS)")),
        ("FUNCTIONS", functions),
        ("SELECT", select.replace("super::states", "states")),
        ("COURSE_IMPL", item(btt, "impl CourseStart {")),
        ("COURSE_FENCE_IMPL", item(btt, "impl CourseFence {")),
        ("RETIRE_FN", item(runtime, "pub(super) fn retire_course_requests()").removeprefix("pub(super) ")),
        ("DISPATCH_FN", item(runtime, "fn dispatch(").replace("super::states", "states").replace("super::hitbox", "hitbox")),
        ("DISPATCH", dispatch),
        ("COURSE_OPTIONS", item(btt, "pub struct CourseOptions")),
        ("MENU_GENERATION_FN", item(runtime, "pub(crate) fn menu_generation(")),
        ("POST_COURSE_FN", item(runtime, "fn post_course(")),
        ("SET_COURSE_OPTIONS_FN", item(runtime, "pub fn set_course_options(")),
    ])
    probe = "\n".join(replacements.get(line.strip(), line) for line in probe.splitlines())
    with tempfile.TemporaryDirectory() as tmp:
        d = Path(tmp)
        (d / "probe.rs").write_text(probe)
        subprocess.run([os.environ.get("RUSTC", "rustc"), "--edition=2021", "-Awarnings",
                        d / "probe.rs", "-o", d / "probe"], check=True)
        return subprocess.run([d / "probe"]).returncode


if __name__ == "__main__":
    raise SystemExit(main())
