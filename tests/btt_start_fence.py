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
    editor = (ROOT / "src/model/btt_editor.rs").read_text()
    motion = (ROOT / "src/model/btt_motion.rs").read_text()
    poll = item(runtime, "pub unsafe fn poll(")
    fighter_pass = item(runtime, "unsafe fn pass(")
    placing = item(btt, "fn placing(")
    assert "format_args!(\"{UNVERIFIED_POSITION}\")" in placing, "an early A must report its refusal"
    assert "mode.feed_snap_cursor_with_faces(pad, attack_stick, provisional, stop_trace_pen," in poll, "only One Frame may publish an unverified step"
    warm = fighter_pass.index("btt::warm_placement_outline(facts, editing, owns_terrain_pass(at, stage))")
    assert warm < fighter_pass.index("super::egg_zone::prepare_body(at, stage)")
    assert "mode.draw_cursor()" in fighter_pass, "native cursor diagnostics must observe the same publication as HUD"
    assert "move_cursor_live(&mut mode, at, stage, save_at)" in fighter_pass, "only the admitted fighter pass may retry a cursor step"
    assert "move_cursor_live(" not in poll, "the poll must not read native terrain"
    assert "mode.cursor_epoch(super::egg_zone::epoch())" in poll, "input must revoke stale proof before the chord"
    assert "mode.cursor_epoch(super::egg_zone::epoch())" in fighter_pass, "the fighter must check the same outline epoch"
    assert fighter_pass.index("check_placements_live(") < fighter_pass.index("move_cursor_live("), "settle chord-time proof before moving"
    placement = item(runtime, "unsafe fn check_placements_live(")
    assert "ask.check_save(|point| check(point, None));" in placement, "held Save must use an independent axial witness"
    assert "mode.check_placements_with(scope, check)" in placement, "live A must retain its scoped proof"
    assert "terrain.certify_placement_point(point, chain_from)" in placement, "both callers share guarded admission"
    check_work = item(fighter_pass, "if mode.placement_pending() || ASKS.has_held() {")
    check_placements = fighter_pass.index("check_placements_live(&mut mode, at, stage, save_at)")
    admission_start = fighter_pass.rindex("} else if ", 0, check_placements) + len("} else if ")
    placement_admission = fighter_pass[admission_start:fighter_pass.index("{", admission_start)].strip()
    placement_owner = item(runtime, "fn owns_terrain_pass(") if "fn owns_terrain_pass(" in runtime else ""
    practice = (ROOT / "src/runtime/features/practice.rs").read_text()
    menu_start = item(practice, "pub fn start(game:")
    menu_navigation = menu_start[menu_start.index("    let scene ="):menu_start.index("    // A running game's")]
    editor_admission = item(fighter_pass, "if on && mode.phase() == Phase::Placing && paths_current")
    native_geometry = (ROOT / "src/runtime/features/stage_geometry.rs").read_text()
    speed = (ROOT / "src/model/lobby_speed.rs").read_text()
    chords = (ROOT / "src/runtime/features/chords.rs").read_text()
    chord_step = chords[chords.index("    let (step_hidden, step_take) ="):chords.index("    crate::runtime::features::game_speed::frame_step_poll(")]
    solid_edge = item(native_geometry, "pub(super) unsafe fn solid_edge(")
    select = poll[poll.index("    if mode.pending_hot().is_some()"):poll.index("    let _ = sync_course_geometry(")]
    dispatch = poll[poll.rindex("\n    dispatch("):poll.rindex("\n    publish_path_input(")]
    functions = "\n".join(item(btt, name) for name in (
        "pub fn phase(", "fn red(", "fn ready(", "fn restart(", "pub fn take_ask(",
        "pub(crate) fn interrupt_input(",
        "pub(crate) fn placement_pending(", "pub(crate) fn placement_step(", "fn start_placed(",
        "pub(crate) fn check_placements(", "pub(crate) fn check_placements_with(", "fn save(&mut self)",
        "pub fn red_mask(", "pub fn attempt_change(", "pub fn has_moving_paths(",
        "pub fn take_reload(", "pub(crate) fn feed_snap_cursor_with_faces(", "fn feed_cursor_inner(", "fn load(&mut self, pick:", "pub fn apply(",
        "pub(crate) fn pending_hot(", "pub(crate) fn commit_hot_load(", "pub(crate) fn cancel_hot_load(",
        "pub(crate) fn apply_used_layout(", "pub(crate) fn placement_revision(",
        "pub(crate) fn path_edit_matches(", "pub fn layout(", "pub fn course_rules(", "pub fn allowed_path_slots(", "pub fn paths_current(",
        "pub(crate) fn adopt_paths(", "fn placed_path_index(", "fn moving_slot(",
        "pub(crate) fn replace_course_rules(", "pub fn set_attempt_signatures(", "pub fn pass_indexed(",
        "pub fn pass_indexed_with_key(", "pub fn target_position(", "pub fn previous_disc(", "fn sampled_position(", "pub fn target_key(", "pub(crate) const fn is_moving_target_key(",
    ))
    probe = r"""
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
PHASE
#[derive(Clone, Copy, Default)]
PAD
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
ATTEMPT_CHANGE
const MAX: usize = 30;
const PLUS: u8 = 12;
const MINUS: u8 = 13;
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
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct RuleHandle(u32);
impl RuleHandle { const ANY: Self = Self(0); }
const MOVING_KEY_TAG: u64 = 0xff80_0000_0000_0000;
mod btt {
    pub(super) use super::MAX;
    pub use super::placing_navigation::PathEntry;
    #[derive(Clone, Copy, Eq, PartialEq)]
    #[repr(u8)]
    PLACEMENT_STEP
    PLACEMENT_STEP_NOTICE
    pub type TerrainLoad = ();
    pub mod motion {
        SOURCE_PATH_SLOT
        #[derive(Clone, Copy)]
        pub struct CompiledPaths;
        pub struct PathEdit { pub slot: u8, pub anchor: [f32; 2] }
        impl CompiledPaths {
            pub fn index(&self, _: usize) -> Option<usize> { None }
            pub fn sample(&self, _: &[[f32; 2]], _: u32, _: u32) -> [[f32; 2]; 6] { [[0.0; 2]; 6] }
            pub fn signature(&self, _: u32) -> u64 { 0 }
            pub fn placement_signature(&self, _: &[[f32; 2]], allowed: u32) -> u64 { self.signature(allowed) }
        }
    }
}
use btt::{motion, PlacementStep};
#[derive(Clone, Copy, Debug)]
HOT
#[derive(Clone, Copy, Debug)]
ASK
CHECK_SAVE_CONST
CLAMP_TO_BLAST
#[derive(Clone, Copy)]
PLACEMENT_SCOPE
#[derive(Clone, Copy, Debug)]
PLACEMENT_PROOF
PLACEMENT_PROOF_IMPL
impl Ask {
    SAVE_NEEDS_CHECK
}
#[derive(PartialEq)]
enum PointCheck { Legal }
SNAP_CHECK
type CursorFace = [[f32; 2]; 2];
type CursorContact = ([f32; 2], Option<CursorFace>);
type SnapProject<'a> = dyn FnMut([f32; 2], [f32; 2]) -> Option<([f32; 2], Option<[f32; 2]>)> + 'a;
mod tech {
    pub fn snap_hover(_:u32, _:[f32;2], _:[f32;2]) -> Option<([f32;2],Option<[f32;2]>)> { unreachable!() }
}
fn point_refusal(_: PointCheck) -> Option<&'static str> { None }
RADIUS_CONST
APART_CONST
TOO_CLOSE_FN
mod editor {
    BUTTON_HANDBACK
    HAND_BACK_IMPL
}
struct Btt {
    placement_input: editor::ButtonHandback,
    phase: Phase, stage: i32, n: usize, purple: u64, broken: u64, at: [[f32; 2]; MAX],
    bursts: [Option<([f32; 2], u16)>; 2], frames: u32, left: u16, neutral_sticks: u8, clean: bool,
    reload: bool, was: u16, layout_pending: bool, msg: ((), u16), streak: Streak,
    attempt_change: Option<AttemptChange>, wrong_flash: u32, queued: u8, queued_purple: u32, start_queued: bool, rules: RuleHandle,
    here: f32, cursor: [f32; 2], blast: Option<[[f32; 2]; 2]>, rep: u8,
    placement_revision: u32, terrain_load: Option<()>,
    queued_proof: PlacementProof, queued_snap:u32,
    course_signature: u64, assignment_signature: u64, five: [Option<Hot>; 1], ask: Option<Ask>,
    pending_hot: Option<Hot>, allowed_paths: u32, paths_handle: RuleHandle, paths: motion::CompiledPaths,
    path_signature: u64, path_generation: u32, poses: [[[f32; 2]; 6]; 2],
}
impl Btt {
    CLOSE_MENU_FN
    START_MODEL_FN
    fn done(&mut self) { self.phase = Phase::Done; }
    fn none(&mut self) {}
    fn say(&mut self, _: bool, _: std::fmt::Arguments) {}
    // This fence fixture drives Load and Start without entering a target panel.
    fn clear_path_editor(&mut self) {}
    fn settled_path_anchor(&mut self, _: usize, _: Option<usize>) {} // fixture has no open editor
    fn discard_placements(&mut self) { self.queued = 0; self.start_queued = false; }
    fn clear_cursor_move(&mut self) {}
    fn placement_scope(&self) -> PlacementScope { PlacementScope { stage: self.stage, stamp: 0 } }
    fn snap_session(&self) -> u32 { 1 }
    fn set_cursor_provisional(&mut self, _: bool) {}
    fn cursor_move_pending(&self) -> bool { false }
    fn preview_tick(&self) -> Option<u32> { None }
    fn path_waits_for_frame(&self) -> bool { false }
    fn path_draft(&self) -> Option<u8> { None }
    fn path_panel(&self) -> Option<u8> { None }
    fn set_path_pad_style(&mut self, _: bool) {}
    fn resume_placement_input(&mut self) {}
    fn game_button_mask(&self, before: u16) -> u16 { before }
    fn ready_buttons(&mut self, pad: Pad, taken: u16) -> Pad {
        Pad { pressed: pad.pressed & !taken, ..pad }
    }
    fn eligible_placement_chord(&self, _: Pad, binding: u16) -> bool { binding != 0 }
    fn placement_step_admitted(&self, _: Pad, _: u16, pressed: bool) -> bool { pressed }
    fn placement_step_taken(&self, stepping: bool) -> u16 { if stepping { u16::MAX } else { 0 } }
    fn placement_buttons(&mut self, pad: Pad, taken: u16) -> Pad {
        Pad { held: pad.held & !taken, pressed: pad.pressed & !taken, ..pad }
    }
    fn settle_path_edit(&mut self, _: impl FnMut(u32) -> Option<bool>) {}
    fn path_input(&mut self, pad: Pad, _: &mut impl FnMut(i32, ()) -> Option<u32>) -> Pad { pad }
    fn wrong_feedback(&mut self, _: u32, _: u32) {}
    // The production Plus branch and hot-five Load call are the only placement
    // controls this probe sends. Cursor, camera and other controls are absent.
    fn placing(&mut self, p: Pad, _: u16, _: Option<bool>, _: Option<&mut SnapProject<'_>>, _: impl FnMut(i32, [f32; 2], [f32; 2]) -> Option<CursorContact>) {
        let pressed = |x: u8| p.pressed & bit(x) != 0;
        let pick = 0;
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
COURSE_EPOCH_STRUCT
COURSE_EPOCH_ROOT_FN
fn save_epoch() -> CourseEpoch { course_epoch() }
static DEPARTED: AtomicBool = AtomicBool::new(false);
struct Queue(std::sync::Mutex<Vec<(CourseEpoch, Ask)>>, AtomicBool);
impl Queue {
    fn post(&self, ask: (CourseEpoch, Ask)) -> bool { self.0.lock().unwrap().push(ask); true }
    fn post_held(&self, _: (CourseEpoch, Ask)) -> bool { self.1.store(true, Ordering::Release); true }
    fn has_held(&self) -> bool { self.1.load(Ordering::Acquire) }
}
static ASKS: Queue = Queue(std::sync::Mutex::new(Vec::new()), AtomicBool::new(false));
fn discard_held_saves() { ASKS.1.store(false, Ordering::Release); }
struct CourseStart(AtomicU32);
COURSE_IMPL
static COURSE: CourseStart = CourseStart::new();
struct CourseFence(AtomicU32);
COURSE_FENCE_IMPL
static COURSE_FENCE: CourseFence = CourseFence::new();
static COURSE_EPOCH: AtomicU32 = AtomicU32::new(0);
RETIRE_FN
fn publish_course_roots(_: &Btt) {}
GEOMETRY_STATE
CONTACT_READY
static WRITER_BUSY: AtomicBool = AtomicBool::new(false);
struct Rules;
static RULES: Rules = Rules;
impl Rules {
    fn try_lock(&self) -> Option<&Self> { (!WRITER_BUSY.load(Ordering::Acquire)).then_some(self) }
    fn geometry(&self, _: RuleHandle) -> Option<(&motion::CompiledPaths, u64, bool)> { Some((&motion::CompiledPaths, 0, false)) }
}
fn publish_course_rules(mode: &Btt, _: Option<bool>) {
    let state = if !mode.paths_current() || mode.pending_hot().is_some() { GEOMETRY_UNREADY }
        else if mode.has_moving_paths() { GEOMETRY_MOVING } else { GEOMETRY_STATIC };
    COURSE_GEOMETRY.store(state, Ordering::Release);
}
fn sync_course_geometry(mode: &mut Btt) -> bool {
    publish_course_rules(mode, None);
    mode.paths_current()
}
SNAPSHOT_READY
#[derive(Clone, Copy)]
enum CourseCheck { Pending, Reject, Accept }
static TERRAIN_REJECT: AtomicBool = AtomicBool::new(false);
fn check_loaded_terrain(_: &mut Btt, hot: &Hot, _: CourseEpoch, _: impl Fn(&Hot, &mut btt::TerrainLoad) -> CourseCheck) -> CourseCheck {
    if !hot.moving { CourseCheck::Accept }
    else if TERRAIN_REJECT.load(Ordering::Acquire) { CourseCheck::Reject }
    else { CourseCheck::Pending }
}
fn apply_course_changes(_: &mut Btt, _: i32, _: bool, _: impl Fn(&Hot, &mut btt::TerrainLoad) -> CourseCheck) {}
fn path_edit_result(_: u32) -> Option<bool> { None }
fn post_path_edit(_: i32, _: ()) -> Option<u32> { None }
fn stage() -> i32 { 10 }
COMMIT_HOT
static START_SAVE: AtomicBool = AtomicBool::new(true);
enum Game { Btt }
mod hitbox { pub fn target_buff_roles(_: super::Game) {} }
mod states {
    pub(super) static BUFF: super::AtomicBool = super::AtomicBool::new(false);
    pub fn buff_hold() -> bool { BUFF.load(super::Ordering::Acquire) }
    pub fn request_buffs(_: ()) { panic!("the course restore must take precedence over buffs"); }
}
mod egg_zone {
    pub fn with_main<T>(_: i32, _: Option<T>, _: impl FnOnce(&[[[f32; 2]; 2]]) -> T) -> Option<T> { None }
}
mod model {
    pub mod game_speed {
        #[derive(PartialEq)]
        pub enum Speed { X1, OneFrame }
    }
    pub mod hw_evidence { pub enum BttPath { SelectedBreak, AnyBreak } }
    pub mod edge_juggle {
        pub mod perfect {
            pub fn stop_cursor_with_face(_: &[[[f32; 2]; 2]], _: [f32; 2], to: [f32; 2]) -> ([f32; 2], Option<[[f32; 2]; 2]>) { (to, None) }
        }
    }
}
STOP_TRACE_PEN_FN
DISPATCH_FN

#[derive(Clone, Copy)]
enum Contact { Ordinary(Option<[f32; 2]>), Selected(u32, f32) }
#[derive(PartialEq)]
enum Verdict { Wrong }
struct TraceHit;
struct Attempt;
impl Attempt { fn flash_mask(&self) -> u32 { 0 } }
struct Frame;
impl Frame {
    fn resolve(&mut self, _: &mut Attempt, _: usize) -> (Option<(u32, f32)>, Verdict) { unreachable!() }
}
struct Options { flash: bool }
struct Precision { options: Options, attempt: Attempt, frame: Frame }
impl Precision {
    fn prepare_attempt(&mut self, _: &mut Btt, _: &Definition, _: u64) { unreachable!() }
    fn gather_precision(&mut self, _: &mut Btt, _: usize, _: u8, _: bool, _: &Definition, _: (&[TraceHit], bool)) { unreachable!() }
}
struct Mutex;
impl Mutex { fn try_lock(&self) -> Option<&mut Precision> { None } }
static PRECISION: std::sync::OnceLock<Mutex> = std::sync::OnceLock::new();
struct Definition;
impl Definition { fn required_hits(&self) -> &[u8] { &[] } }
fn with_course_definition<T>(read: impl FnOnce(Option<(&Definition, u64)>) -> T) -> T {
    assert!(WRITER_BUSY.load(Ordering::Acquire));
    read(None)
}
SCORE_ATTEMPT

fn score_with_writer_held(b: &mut Btt, id: FixedPath<48>) {
    let score = |b: &mut Btt, contact: bool, slots: &mut Vec<usize>| unsafe {
        score_attempt(b, 0, true, 0, false, (&[], false), |slot, spot, _, kind| {
            assert!(matches!(kind, Contact::Ordinary(_)));
            slots.push(slot);
            contact.then_some(spot)
        })
    };
    assert!(COURSE_FENCE.begin());
    for (geometry, contact) in [(GEOMETRY_UNREADY, false), (GEOMETRY_STATIC, true), (GEOMETRY_MOVING, false)] {
        COURSE_GEOMETRY.store(geometry, Ordering::Release);
        assert_eq!(course_contact_ready(), contact);
        assert!(!course_snapshot_ready());
    }
    COURSE_FENCE.complete();
    assert!(course_contact_ready(), "current moving geometry resumes when the course fence clears");
    COURSE_GEOMETRY.store(GEOMETRY_STATIC, Ordering::Release);
    WRITER_BUSY.store(true, Ordering::Release);
    b.purple = 2;
    b.attempt_change = None;
    let mut slots = Vec::new();
    assert_eq!(score(b, false, &mut slots), 0);
    assert_eq!(slots, [1], "a static ordinary purple must still be checked with the writer held");
    assert_eq!((b.phase, b.frames, b.broken), (Phase::Running, 1, 0));

    slots.clear();
    b.path_signature = 1;
    assert_eq!(score(b, true, &mut slots), 0);
    assert!(slots.is_empty(), "a moving course cannot score with precision held");
    assert_eq!(b.frames, 1);
    b.path_signature = 0;
    b.paths_handle = RuleHandle(90);
    assert_eq!(score(b, true, &mut slots), 0);
    assert!(slots.is_empty(), "a course must not use the preceding geometry");
    b.paths_handle = b.rules;
    b.pending_hot = Some(Hot { id, name: FixedPath("pending"), n: 1, moving: false, stamp: 13, at: b.at, purple: 0, rules: RuleHandle(91) });
    assert_eq!(score(b, true, &mut slots), 0);
    assert!(slots.is_empty(), "a pending hot selection must suppress the preceding course");
    b.pending_hot = None;
    assert_eq!(score(b, true, &mut slots), 1);
    assert_eq!((b.phase, b.attempt_change), (Phase::Ready, Some(AttemptChange::Retry)));
    b.phase = Phase::Running;
    b.reload = false;
    WRITER_BUSY.store(false, Ordering::Release);
}

struct Sample { held: u16, pressed: u16, gamecube: bool }
fn poll(mode: &mut Btt, held: u16, pressed: u16, load: bool) -> bool {
    poll_result(mode, held, pressed, load).0
}
fn poll_result(mut mode: &mut Btt, held: u16, pressed: u16, load: bool) -> (bool, u16, bool) {
    let before_game = mode.game_button_mask(0);
    let sample = Sample { held, pressed, gamecube: false };
    let stick = [0.0; 2];
    let attack_stick = [0.0; 2];
    let save_binding = 0;
    let load_binding = if load { 1 << 6 } else { 0 };
    let save_at = save_epoch();
    let provisional = false;
    let buttons = Pad { held: sample.held, pressed: sample.pressed, ..Pad::default() };
    let placement_taken = 0;
    let native_step_pressed = true;
    SELECT
    let _ = sync_course_geometry(&mut mode);
    DISPATCH
    (hide, mode.game_button_mask(before_game), stepping)
}
fn assert_clock_held(b: &mut Btt, state: u32) {
    poll(b, 1, 1, false);
    b.pass_indexed(true, |_, _| false);
    assert_eq!((COURSE.state() & CourseStart::MASK, b.phase, b.frames), (state, Phase::Ready, 0));
}
fn check_refused_hot_start(mode: &mut Btt) {
    let old_layout = mode.layout().to_vec();
    let old_rules = mode.rules;
    let step = |mode: &mut Btt| {
        let at = POPO;
        let stage = stage();
        let owners = Owners;
        PLACEMENT_ADMISSION
            mode.check_placements(|_| PointCheck::Legal);
        }
        if mode.pending_hot().is_some() && commit_hot_load(mode, |_, _| CourseCheck::Reject) {
            dispatch(mode, true, save_epoch());
        }
        sync_course_geometry(mode);
        dispatch(mode, true, save_epoch());
    };
    // Run both real dispatch branches. Buff requests in the second scenario
    // would hit the fixture's existing panic if the refused Start escapes.
    for restore in [true, false] {
        START_SAVE.store(restore, Ordering::Release);
        mode.five[0].as_mut().unwrap().moving = true;
        let before_load = course_epoch();
        poll(mode, bit(PLUS), bit(PLUS), true);
        assert!(mode.pending_hot().is_some() && mode.start_queued);
        let load_epoch = course_epoch();
        // Admitting the chord retires requests for the preceding layout while keeping its binding.
        assert_eq!(load_epoch, CourseEpoch { layout: before_load.layout.wrapping_add(1), ..before_load });
        TERRAIN_REJECT.store(true, Ordering::Release);
        step(mode);
        assert!(mode.pending_hot().is_none(), "the moving layout was refused");
        step(mode);
        assert_eq!((mode.phase(), mode.layout(), mode.rules), (Phase::Placing, old_layout.as_slice(), old_rules),
            "a refused Load must not run the prior bound course on the next primary pass");
        assert!(mode.attempt_change.is_none() && !mode.reload);
        assert!(ASKS.0.lock().unwrap().is_empty(), "no Use, Race or restore was requested");
        assert_eq!(COURSE.state() & CourseStart::MASK, 0);
        assert_eq!(course_epoch(), load_epoch, "refusal must not advance the epoch again");
        TERRAIN_REJECT.store(false, Ordering::Release);
    }
    START_SAVE.store(true, Ordering::Release);
    poll(mode, 0, 0, false);
    poll(mode, bit(PLUS), bit(PLUS), false);
    assert_eq!(mode.phase(), Phase::Ready, "fresh Plus can start the retained course");
    assert_eq!((mode.layout(), mode.rules), (old_layout.as_slice(), old_rules));
    assert!(matches!(ASKS.0.lock().unwrap().as_slice(), [ (epoch, Ask::Race(_)) ]
        if *epoch == course_epoch()));
    COURSE.cancel();
    ASKS.0.lock().unwrap().clear();
    mode.phase = Phase::Placing;
}

fn menu_fade_keeps_the_flat_panes_until_release() {
    let point = Some([1200.0, 0.0]);
    let (foreground, editing, trace, capture) = (true, false, false, false);
    for (visible, closing, expected) in [(true, true, None), (false, true, None), (false, false, point)] {
        let border = point;
        let closing = AtomicBool::new(closing);
        BORDER_GATE
        assert_eq!(border, expected, "visible={visible} closing={closing:?}");
    }
}

fn main() {
    menu_fade_keeps_the_flat_panes_until_release();
    let id = FixedPath("new-course");
    let mut saved = [[0.0; 2]; MAX];
    saved[..2].copy_from_slice(&[[70.0, 0.0], [80.0, 0.0]]);
    let mut b = Btt {
        placement_input: editor::ButtonHandback::EMPTY,
        phase: Phase::Placing, stage: 10, n: 1, purple: 0, broken: 0, at: [[0.0; 2]; MAX],
        bursts: [None; 2], frames: 0, left: 0, neutral_sticks: 0, clean: false, reload: false, was: 0,
        layout_pending: false, msg: ((), 0), streak: Streak,
        attempt_change: None, wrong_flash: 0, queued: 0, queued_purple: 0, start_queued: false, rules: RuleHandle(0),
        here: 0., cursor: [0.; 2], blast: None, rep: 0,
        placement_revision: 0, terrain_load: None, queued_proof: PlacementProof::EMPTY, queued_snap:0, course_signature: 1, assignment_signature: 2,
        five: [Some(Hot { id, name: FixedPath("New course"), n: 2, moving: true, stamp: 13,
            at: saved, purple: 0, rules: RuleHandle(7) })],
        ask: None, pending_hot: None, allowed_paths: u32::MAX, paths_handle: RuleHandle::ANY,
        paths: motion::CompiledPaths, path_signature: 0, path_generation: 0, poses: [[[0.0; 2]; 6]; 2],
    };
    if matches!(std::env::var("BTT_START_FENCE_CASE").as_deref(), Ok("nana")) {
        check_primary_placement_admission(&mut b);
        return;
    }
    if matches!(std::env::var("BTT_START_FENCE_CASE").as_deref(), Ok("step-cue")) {
        placing_navigation::check_frozen_requests(&mut b);
        return;
    }
    // Native terrain may take several admitted passes. A rejection keeps
    // the exact active layout and cannot queue the candidate's save binding.
    poll(&mut b, 0, 0, true);
    assert!(b.pending_hot().is_some());
    assert!(!course_snapshot_ready());
    TERRAIN_REJECT.store(true, Ordering::Release);
    poll(&mut b, 0, 0, false);
    assert!(b.pending_hot().is_none());
    assert!(course_snapshot_ready());
    assert_eq!((b.n, b.queued, b.rules.0), (1, 0, 0));
    assert!(ASKS.0.lock().unwrap().is_empty());

    b.five[0].as_mut().unwrap().moving = false;
    WRITER_BUSY.store(true, Ordering::Release);
    poll(&mut b, 0, 0, true);
    assert_eq!((b.n, b.queued, b.rules.0), (1, 0, 0));
    assert!(b.pending_hot().is_some());
    assert!(!course_snapshot_ready());
    poll(&mut b, bit(PLUS), bit(PLUS), false);
    assert_eq!(b.phase, Phase::Placing, "while the writer is busy, the preceding layout stays in Placement");
    WRITER_BUSY.store(false, Ordering::Release);
    poll(&mut b, 0, 0, false);
    assert_eq!((&b.at[..b.n], b.queued, b.rules.0), (&saved[..2], 0, 7));
    assert!(course_snapshot_ready());
    assert_eq!(COURSE_EPOCH.load(Ordering::Acquire), 2);
    poll(&mut b, bit(PLUS), bit(PLUS), false);
    assert_eq!(b.phase, Phase::Ready);
    assert_eq!(b.attempt_change, Some(AttemptChange::Fresh));
    let ticket = {
        let asks = ASKS.0.lock().unwrap();
        let [(use_epoch, Ask::Use(10, actual_id, 13)), (race_epoch, Ask::Race(ticket))] = asks.as_slice() else {
            panic!("layout binding must precede the race: {asks:?}");
        };
        assert_eq!(*actual_id, id);
        assert_eq!((*use_epoch, *race_epoch), (course_epoch(), course_epoch()));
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
    score_with_writer_held(&mut b, id);
    b.purple = 0; // The preceding scoring scenario intentionally marked slot 2 purple.
    ASKS.0.lock().unwrap().clear();
    b.phase = Phase::Placing;
    let next = b.five[0].as_mut().unwrap();
    next.id = FixedPath("second-course");
    next.rules = RuleHandle(8);
    next.stamp = 14;
    next.n = 1;
    b.attempt_change = None;
    TERRAIN_REJECT.store(false, Ordering::Release);
    check_refused_hot_start(&mut b);
    b.five[0].as_mut().unwrap().moving = false;

    // Separate polls while simulation is held: an admitted Plus owns the
    // original two-red layout and its current binding, not this later Load.
    b.at[2] = [25.0, 18.0];
    b.queued = 1;
    poll(&mut b, bit(PLUS), bit(PLUS), false);
    poll(&mut b, 0, 0, false);
    assert!(b.start_queued && b.phase == Phase::Placing);
    poll(&mut b, 0, 0, true);
    assert!(b.pending_hot().is_none(), "later Load cannot queue over a held Start");
    assert!(ASKS.0.lock().unwrap().is_empty());
    b.n += usize::from(core::mem::take(&mut b.queued));
    b.start_queued = false;
    b.start_placed(false);
    dispatch(&mut b, true, save_epoch());
    assert_eq!((b.n, b.red_mask().count_ones(), b.rules, b.phase), (3, 3, RuleHandle(7), Phase::Ready));
    assert!(matches!(ASKS.0.lock().unwrap().as_slice(), [(_, Ask::Race(_))]),
        "Start retains the existing binding, so there is no later Ask::Use");
    COURSE.cancel();
    ASKS.0.lock().unwrap().clear();
    b.phase = Phase::Placing;

    // A Load and Plus admitted in a single poll still bind then start.
    WRITER_BUSY.store(true, Ordering::Release);
    poll(&mut b, bit(PLUS), bit(PLUS), true);
    assert!(b.pending_hot().is_some());
    assert_eq!(COURSE.state() & CourseStart::MASK, 0, "same-poll Load and Plus started the old bound save");
    assert!(ASKS.0.lock().unwrap().is_empty(), "no worker request may leave before the layout is committed");
    WRITER_BUSY.store(false, Ordering::Release);
    poll(&mut b, 0, 0, false);
    assert_eq!(b.rules, RuleHandle(8));
    let asks = ASKS.0.lock().unwrap();
    let [(use_epoch, Ask::Use(10, actual_id, 14)), (race_epoch, Ask::Race(_))] = asks.as_slice() else {
        panic!("the retained start must follow the new layout binding: {asks:?}");
    };
    assert_eq!(*actual_id, FixedPath("second-course"));
    assert_eq!((*use_epoch, *race_epoch), (course_epoch(), course_epoch()));
    drop(asks);
    // Release submitted a path, then Plus arrived before the writer replied.
    COURSE.cancel();
    ASKS.0.lock().unwrap().clear();
    b.phase = Phase::Placing;
    let edit = motion::PathEdit { slot: 0, anchor: b.at[0] };
    assert!(COURSE_FENCE.begin_edit());
    poll(&mut b, bit(PLUS), bit(PLUS), false);
    assert_eq!(b.phase, Phase::Ready);
    assert!(ASKS.0.lock().unwrap().is_empty(), "start escaped before the accepted edit");
    assert!(b.path_edit_matches(&edit, b.rules, b.allowed_paths), "Plus discarded the submitted path");
    b.restart(AttemptChange::Fresh); // accepted edit refreshes the still-held Ready course
    COURSE_FENCE.complete_edit();
    dispatch(&mut b, true, save_epoch());
    dispatch(&mut b, true, save_epoch());
    assert!(matches!(ASKS.0.lock().unwrap().as_slice(), [(_, Ask::Race(_))]));
    assert!(!b.path_edit_matches(&edit, b.rules, b.allowed_paths));
    close_options::check();
    b.phase = Phase::Placing;
    step_load::check(&mut b);
    check_primary_placement_admission(&mut b);
    placing_navigation::check(&mut b);
}

const POPO: usize = 0x20_000;
const NANA: usize = 0x30_000;
mod natives {
    pub unsafe fn module_accessor(entry: u32) -> Option<usize> {
        (entry == 0).then_some(super::POPO)
    }
}
PLACEMENT_OWNER
struct Owners;
impl Owners {
    fn covers_strip(&self) -> bool { false }
}

fn check_primary_placement_admission(mode: &mut Btt) {
    mode.phase = Phase::Placing;
    mode.queued = 1;
    mode.start_queued = true;
    assert!(ASKS.post_held((save_epoch(), Ask::Discard)));
    let stage = stage();
    let owners = Owners;
    let mut certified = 0;
    let mut dispatched = 0;
    let mut pass = |mode: &mut Btt, at| {
        PLACEMENT_ADMISSION
            CHECK_WORK
                certified += 1;
                mode.queued = 0;
                mode.start_queued = false;
                if ASKS.has_held() {
                    discard_held_saves();
                    dispatched += 1;
                }
            }
        }
        (certified, dispatched)
    };
    assert_eq!(pass(mode, NANA), (0, 0), "partner must leave the held batch untouched");
    assert!(mode.start_queued && mode.queued == 1 && ASKS.has_held());
    assert_eq!(pass(mode, POPO), (1, 1), "only the primary may certify and release Save");
    assert_eq!(pass(mode, POPO), (1, 1), "same work cannot be certified twice");
    assert!(!mode.placement_pending() && !ASKS.has_held());
}

// A menu close in One Frame must leave both the placement queue and the input-time Save
// in the same activation until the lead fighter certifies them.
mod placing_navigation {
    use super::{ASKS, Ask, Btt, COURSE, Ordering, Phase, PlacementStep, PointCheck, save_epoch};
    use std::sync::atomic::AtomicU64;
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum PathEntry { Trace, Options, Preview }
    #[derive(Clone, Copy, PartialEq)]
    pub enum Game { Btt }
    impl Game { pub const fn code(self) -> u8 { 1 } }
    pub(super) mod practice {
        use super::*;
        pub const STARTING: u64 = 0x100;
        pub static ACTIVE: AtomicU64 = AtomicU64::new(0);
        pub fn activation() -> (u64, Option<Game>) { (ACTIVE.load(Ordering::Acquire), Some(Game::Btt)) }
        pub fn is_btt_start(word: u64) -> bool { word as u8 == Game::Btt.code() && word & !STARTING == activation().0 }
    }
    struct How { btt_menu_scene: Option<u32>, btt_path_entry: Option<PathEntry> }
    pub(super) static PLACING_ENTRY: AtomicU64 = AtomicU64::new(0);
    static START: AtomicU64 = AtomicU64::new(0);
    PENDING_START
    START_STEP
    TAKE_START
    fn placing() -> bool { true }
    fn starting() -> bool { pending_start().is_some() }
    fn btt_scene_generation() -> u32 { (practice::activation().0 >> 32) as u32 }
    ENTRY_BITS
    REQUEST_ENTRY
    OPEN_ENTRY
    TAKE_ENTRY
    fn menu(game: Game, how: How) {
        MENU_NAVIGATION
        // A normal new Start increments the activation and invalidates old held Saves.
        practice::ACTIVE.fetch_add(0x200, Ordering::AcqRel);
    }
    fn course_snapshot_ready() -> bool { true }
    pub(super) fn check_frozen_requests(mode: &mut Btt) {
        let activation = (7u64 << 32) | 0x201;
        practice::ACTIVE.store(activation, Ordering::Release);
        super::game_speed::HELD.store(true, Ordering::Release);
        let mut failures = Vec::new();
        let mut check = |name, mode: &Btt, expected| {
            super::step_load::publish_path_input(mode, true);
            let shown = super::step_load::step_notice(mode);
            if shown != expected { failures.push((name, expected, shown)); }
        };
        for (entry, cue) in [(PathEntry::Preview, "Step to preview course"),
                             (PathEntry::Trace, "Step to open Trace"),
                             (PathEntry::Options, "Step to open Target options")] {
            menu(Game::Btt, How { btt_menu_scene: Some(7), btt_path_entry: Some(entry) });
            check("menu entry before fighter pass", mode, Some(cue));
            assert_eq!(take_placing_entry(), Some(entry));
            check("consumed entry", mode, None);
        }
        menu(Game::Btt, How { btt_menu_scene: Some(7), btt_path_entry: Some(PathEntry::Preview) });
        check("Preview before retirement", mode, Some("Step to preview course"));
        practice::ACTIVE.fetch_add(0x200, Ordering::AcqRel);
        assert_eq!(super::step_load::step_notice(mode), None, "render retired pending Preview before another poll");
        assert_eq!(take_placing_entry(), None);
        practice::ACTIVE.store(activation, Ordering::Release);
        mode.load(0);
        check("moving hot Load", mode, Some("Step to load layout"));
        mode.cancel_hot_load();
        mode.queued = 1;
        super::poll(mode, super::bit(super::PLUS), super::bit(super::PLUS), false);
        check("Plus behind queued target", mode, Some("Step to start course"));
        mode.discard_placements();
        check("settled", mode, None);
        for (red, place, cue, expected) in [
            (0, false, "Step to start course", Phase::Placing),
            (1, false, "Step to start course", Phase::Ready),
            (1, true, "Step to place targets", Phase::Placing),
        ] {
            mode.phase = Phase::Off;
            mode.n = red;
            START.store(activation | if place { practice::STARTING } else { 0 }, Ordering::Release);
            check("fresh menu request before fighter pass", mode, Some(cue));
            let (open_placing, entry) = take_start().unwrap();
            assert_eq!(entry, None);
            mode.close_menu(true, open_placing);
            assert_eq!(mode.phase(), expected, "fighter pass applied menu request");
            assert_eq!(super::step_load::step_notice(mode), None, "consumed request still displayed");
        }
        mode.phase = Phase::Ready;
        let ticket = COURSE.queue();
        check("writer fetching bound state", mode, None);
        assert!(COURSE.advance(ticket));
        check("writer rebinding state", mode, None);
        assert!(COURSE.advance(ticket + 1));
        check("Ready waiting for a fighter to restore", mode, Some("Step to restore starting state"));
        assert!(COURSE.advance(ticket + 2));
        check("Ready during restore", mode, Some("Step to restore starting state"));
        COURSE.finish(ticket + 3);
        super::states::BUFF.store(true, Ordering::Release);
        check("Ready waiting for selected buffs", mode, Some("Step to apply buffs"));
        super::game_speed::HELD.store(false, Ordering::Release);
        check("ordinary speed with buffs", mode, None);
        super::states::BUFF.store(false, Ordering::Release);
        super::game_speed::HELD.store(true, Ordering::Release);
        check("Ready waiting only for gameplay input", mode, None);
        assert!(failures.is_empty(), "pre-step strip mismatches: {failures:?}");
    }
    pub fn check(mode: &mut Btt) {
        let original = (7u64 << 32) | 0x201;
        for entry in [PathEntry::Preview, PathEntry::Trace, PathEntry::Options] {
            practice::ACTIVE.store(original, Ordering::Release);
            mode.phase = Phase::Placing;
            mode.n = 1;
            mode.at[0] = [-30.0, 12.0];
            mode.at[1] = [20.0, 31.0];
            mode.queued = 1;
            mode.start_queued = false;
            mode.save();
            let snapshot = mode.take_ask().unwrap();
            assert!(snapshot.save_needs_check());
            assert!(ASKS.post_held((save_epoch(), snapshot)));
            menu(Game::Btt, How { btt_menu_scene: Some(7), btt_path_entry: Some(entry) });
            assert_eq!(practice::activation().0, original, "Paths retired the held Save activation");
            let mut opened = None;
            let mut pass = |mode: &Btt| {
                let on = true;
                let paths_current = true;
                EDITOR_ADMISSION
                opened.take()
            };
            assert_eq!(pass(mode), None, "editor entered before placement and Save certification");
            mode.check_placements(|_| PointCheck::Legal);
            assert_eq!(mode.layout(), &[[-30.0, 12.0], [20.0, 31.0]]);
            let Ask::Save(_, 2, saved, ..) = snapshot else { panic!("lost held Save"); };
            assert_eq!(&saved[..2], mode.layout());
            assert_eq!(pass(mode), None, "held Save lost its ordering");
            super::discard_held_saves();
            assert_eq!(pass(mode), Some(entry));
            assert_eq!(pass(mode), None);
            menu(Game::Btt, How { btt_menu_scene: Some(7), btt_path_entry: Some(entry) });
            menu(Game::Btt, How { btt_menu_scene: Some(7), btt_path_entry: None });
            assert_eq!(take_placing_entry(), None, "a retired activation delivered its old editor");
        }
    }
}

use step_load::publish_path_input;

mod game_speed {
    use super::{AtomicBool, Ordering, model::game_speed::Speed};
    pub(super) static HELD: AtomicBool = AtomicBool::new(false);
    pub fn one_frame() -> bool { true }
    pub fn current() -> Speed {
        if HELD.load(Ordering::Relaxed) { Speed::OneFrame } else { Speed::X1 }
    }
}

mod step_load {
    use super::{ASKS, Ask, AtomicBool, AtomicU8, Btt, COURSE_FENCE, CourseEpoch, Hot, Ordering, Phase, btt, course_epoch, discard_held_saves, save_epoch, stage};
    use std::{collections::VecDeque, sync::{Mutex, MutexGuard}};

    use super::{COURSE, CourseStart, PlacementStep, placing_navigation::{PLACING_ENTRY, pending_start, request_entry, start_step}};
    REPLY_STEP
    READY_STEP
    REQUESTED_STEP
    PUBLISH_STEP
    STEP_NEEDED
    static PATH_STEP: AtomicU8 = AtomicU8::new(0);
    static PATH_MODAL: AtomicBool = AtomicBool::new(false);
    static DEPARTED: AtomicBool = AtomicBool::new(false);
    static PHASE: AtomicU8 = AtomicU8::new(Phase::Placing as u8);
    struct CourseRequest { stage: i32, epoch: CourseEpoch }
    enum CourseChange { Load(Hot), Rules {}, Path(()) }
    struct Replies(Mutex<VecDeque<(CourseRequest, CourseChange)>>);
    impl Replies {
        fn try_lock(&self) -> Option<MutexGuard<'_, VecDeque<(CourseRequest, CourseChange)>>> {
            self.0.try_lock().ok()
        }
    }
    static COURSE_REPLIES: Replies = Replies(Mutex::new(VecDeque::new()));

    PLACING_FN
    PATH_STEP_FN
    PUBLISH_PATH_INPUT_FN

    mod lobby_speed {
        STEP_BUTTONS
        STEP_MASK
        STEP_TAKE
        STEP_ROUTING
        STEP_INPUT
    }

    fn step(style: u32, owned: u32, hold_open: bool) -> (bool, bool) {
        let current = lobby_speed::step_mask(style);
        let just_down = current;
        let step_take = lobby_speed::step_take(style, hold_open, owned);
        let chord_bits = u32::MAX;
        let handback = 0;
        let pending_step = path_step_pending() && step_take == 0;
        CHORD_STEP
        assert_eq!(step_take, lobby_speed::step_take(style, hold_open, owned));
        (pressed, held)
    }

    STEP_NOTICE

    pub(super) fn check(b: &mut Btt) {
        let mut hot = b.five[0].unwrap();
        hot.moving = true;
        let check = |expected| {
            for style in [5, 7] {
                assert_eq!(step(style, 0, false), (expected, expected));
                assert_eq!(step(style, lobby_speed::step_mask(style), false), (false, false));
                assert_eq!(step(style, 0, true), (false, false));
            }
        };
        check(false);
        b.queued = 1;
        let prompt = || PATH_STEP.load(Ordering::Acquire) & !STEP_NEEDED;
        publish_path_input(b, true);
        check(true);
        assert_eq!(prompt(), 0, "ordinary speed never shows the Step prompt");
        super::game_speed::HELD.store(true, Ordering::Relaxed);
        publish_path_input(b, true);
        assert_eq!(prompt(), btt::PlacementStep::Target as u8);
        assert!(ASKS.post_held((save_epoch(), Ask::Discard)));
        publish_path_input(b, true);
        check(true);
        assert_eq!(prompt(), btt::PlacementStep::Save as u8);
        publish_path_input(b, false);
        assert_eq!(prompt(), btt::PlacementStep::Save as u8, "hold persists until certification");
        b.queued = 0;
        discard_held_saves();
        publish_path_input(b, false);
        check(false);
        assert_eq!(prompt(), 0, "the admitted pass cleared the step prompt");

        // The chord owns the exact held load. Native certification needs another real pass.
        b.pending_hot = Some(hot);
        publish_path_input(b, false);
        check(true);
        assert_eq!(prompt(), 0, "Load still admits a step without claiming it is a Save");
        b.pending_hot = None;
        publish_path_input(b, false);
        check(false);

        // Static and moving menu loads and rule edits are adopted on a fighter pass.
        // A pending writer result or a retired reply does not grant a Step.
        assert!(COURSE_FENCE.begin());
        let request = || CourseRequest { stage: stage(), epoch: course_epoch() };
        COURSE_REPLIES.0.lock().unwrap().push_back((request(), CourseChange::Rules {}));
        check(true);
        publish_path_input(b, true);
        assert_eq!(step_notice(b), Some("Step to apply target requirements"));
        COURSE_REPLIES.0.lock().unwrap().pop_front();
        hot.moving = false;
        COURSE_REPLIES.0.lock().unwrap().push_back((request(), CourseChange::Load(hot)));
        check(true);
        publish_path_input(b, true);
        assert_eq!(step_notice(b), Some("Step to load layout"));
        COURSE_REPLIES.0.lock().unwrap().pop_front();
        publish_path_input(b, true);
        assert_eq!(step_notice(b), None);
        hot.moving = true;
        let mut wrong_stage = request();
        wrong_stage.stage += 1;
        COURSE_REPLIES.0.lock().unwrap().push_back((wrong_stage, CourseChange::Load(hot)));
        check(false);
        COURSE_REPLIES.0.lock().unwrap().pop_front();
        COURSE_REPLIES.0.lock().unwrap().push_back((request(), CourseChange::Load(hot)));
        check(true);
        {
            let _writer = COURSE_REPLIES.0.lock().unwrap();
            check(false);
        }
        DEPARTED.store(true, Ordering::Release);
        check(false);
        DEPARTED.store(false, Ordering::Release);
        super::practice::SCENE.fetch_add(1, Ordering::AcqRel);
        check(false);
        COURSE_REPLIES.0.lock().unwrap().pop_front();
        COURSE_FENCE.complete();
    }
}

mod runtime {
    pub mod diag_log {
        pub fn btt_epoch() -> u32 { 0 }
        pub fn btt_path(_: u32, _: crate::model::hw_evidence::BttPath) {}
    }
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
    use super::{AtomicU32, CourseEpoch, CourseFence, Ordering};
    COURSE_EPOCH_FN
    use std::sync::Mutex;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    COURSE_OPTIONS
    #[derive(Debug)]
    enum CourseEdit { Options(CourseOptions) }
    #[derive(Debug)]
    enum CourseAction { Edit(CourseEdit) }
    #[derive(Debug)]
    struct CourseRequest { stage: i32, epoch: CourseEpoch, action: CourseAction }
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
        assert_eq!((*stage, actual.layout, actual.scene, *actual_options), (10, epoch, super::practice::btt_scene_generation(), options));
        assert!(COURSE_FENCE.pending());
        posted.clear();
        complete_course_request();
    }

    pub fn check() {
        let options = CourseOptions { flash: true, counters: false, random: true, any_hit: false };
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
    geometry = runtime[runtime.index("const GEOMETRY_UNREADY:"):
                       runtime.index(";", runtime.index("static COURSE_GEOMETRY:")) + 1]
    tick = (ROOT / "src/runtime/ui/tick.rs").read_text()
    border_gate = tick.split("let border = border.filter(", 1)[1].split(";", 1)[0]
    replacements = dict([
        ("BORDER_GATE", "let border = border.filter(" + border_gate.replace("CLOSING.load", "closing.load") + ";"),
        ("PHASE", item(btt, "pub enum Phase")),
        ("PAD", item(btt, "pub struct Pad")),
        ("ATTEMPT_CHANGE", item(btt, "pub enum AttemptChange")),
        ("HOT", item(btt, "pub struct Hot").replace('#[cfg(target_os = "switch")]', "")
                 .replace('#[cfg(any(test, target_os = "switch"))]', "")),
        ("ASK", item(btt, "pub enum Ask")),
        ("PLACEMENT_SCOPE", item(btt, "pub(crate) struct PlacementScope")),
        ("PLACEMENT_PROOF", item(btt, "struct PlacementProof")),
        ("PLACEMENT_PROOF_IMPL", item(btt, "impl PlacementProof").replace('#[cfg(any(test, target_os = "switch"))]', "")),
        ("CHECK_SAVE_CONST", next(line for line in btt.splitlines() if line.startswith("const CHECK_SAVE:"))),
        ("CLOSE_MENU_FN", item(btt, "pub fn close_menu(").replace("FixedPath::new()", "()")),
        ("START_MODEL_FN", item(btt, "fn start(&mut self)")),
        ("CLAMP_TO_BLAST", item(btt, "fn clamp_to_blast(")),
        ("PLACEMENT_STEP", item(btt, "pub(crate) enum PlacementStep")),
        ("PLACEMENT_STEP_NOTICE", item(btt, "impl PlacementStep")),
        ("STEP_NEEDED", next(line for line in runtime.splitlines() if line.startswith("const STEP_NEEDED:"))),
        ("SAVE_NEEDS_CHECK", item(btt, "pub(crate) fn save_needs_check(")),
        ("PLUS_BRANCH", item(btt, "if pressed(PLUS)")),
        ("FUNCTIONS", functions),
        ("SOURCE_PATH_SLOT", item(motion, "fn source_path_slot(").replace("fn ", "pub(crate) fn ", 1)),
        ("SNAP_CHECK", item(btt, "pub(crate) fn snap_point_check(")),
        ("SELECT", select.replace("crate::model::chords::logical::ZL", "6").replace("path_step_pending()", "step_load::path_step_pending()").replace("super::tech", "tech").replace("super::states", "states").replace("super::egg_zone", "egg_zone")),
        ("COURSE_IMPL", item(btt, "impl CourseStart {")),
        ("COURSE_FENCE_IMPL", item(btt, "impl CourseFence {")),
        ("RETIRE_FN", item(runtime, "pub(super) fn retire_course_requests()").removeprefix("pub(super) ")),
        ("STOP_TRACE_PEN_FN", item(runtime, "fn stop_trace_pen(").replace("super::egg_zone", "egg_zone")),
        ("DISPATCH_FN", item(runtime, "fn dispatch(").replace("super::states", "states").replace("super::hitbox", "hitbox")),
        ("DISPATCH", dispatch),
        ("COMMIT_HOT", item(runtime, "fn commit_hot_load(")),
        ("SCORE_ATTEMPT", item(runtime, "unsafe fn score_attempt(")),
        ("GEOMETRY_STATE", geometry),
        ("CONTACT_READY", item(runtime, "fn course_contact_ready(")),
        ("SNAPSHOT_READY", item(runtime, "fn course_snapshot_ready(")),
        ("COURSE_EPOCH_STRUCT", "#[derive(Clone, Copy, Debug, PartialEq, Eq)]\n" + item(runtime, "struct CourseEpoch")),
        ("COURSE_EPOCH_ROOT_FN", item(runtime, "fn course_epoch(").replace("super::practice", "practice")),
        ("COURSE_EPOCH_FN", item(runtime, "fn course_epoch(")),
        ("COURSE_OPTIONS", "\n".join(line for line in item(btt, "pub struct CourseOptions").splitlines() if "#[serde" not in line)),
        ("MENU_GENERATION_FN", item(runtime, "pub(crate) fn menu_generation(")),
        ("POST_COURSE_FN", item(runtime, "fn post_course(")),
        ("SET_COURSE_OPTIONS_FN", item(runtime, "pub fn set_course_options(")),
        ("PLACING_FN", item(runtime, "pub fn placing(")),
        ("PATH_STEP_FN", item(runtime, "pub(super) fn path_step_pending(")),
        ("BUTTON_HANDBACK", item(editor, "pub(super) struct ButtonHandback {")),
        ("HAND_BACK_IMPL", item(editor, "impl ButtonHandback {")),
        ("RADIUS_CONST", next(line for line in (ROOT / "src/model/eggs.rs").read_text().splitlines() if "const RADIUS:" in line)),
        ("APART_CONST", next(line for line in btt.splitlines() if "const APART:" in line)),
        ("TOO_CLOSE_FN", item(btt, "fn too_close(")),
        ("ENTRY_BITS", item(runtime, "fn entry_bits(").replace("btt::PathEntry", "PathEntry")),
        ("REQUEST_ENTRY", "pub(super) " + item(runtime, "fn request_entry(").replace("btt::PathEntry", "PathEntry")),
        ("OPEN_ENTRY", item(runtime, "pub(super) fn open_placing_entry(").replace("super::practice", "practice").replace("btt::PathEntry", "PathEntry")),
        ("TAKE_ENTRY", item(runtime, "fn take_placing_entry(").replace("super::practice", "practice").replace("btt::PathEntry", "PathEntry")),
        ("MENU_NAVIGATION", menu_navigation.replace("super::btt::open_placing_entry", "open_placing_entry")),
        ("EDITOR_ADMISSION", editor_admission.replace("mode.choose_path_entry(entry)", "opened = Some(entry)")),
        ("PLACEMENT_OWNER", placement_owner),
        ("CHECK_WORK", check_work[:check_work.index("{") + 1]),
        ("PLACEMENT_ADMISSION", "        if " + placement_admission.replace("super::states", "states") + " {"),
        ("REPLY_STEP", item(runtime, "fn reply_step(")),
        ("READY_STEP", item(runtime, "fn ready_step(")),
        ("REQUESTED_STEP", item(runtime, "fn requested_step(").replace("super::practice::is_btt_start", "super::placing_navigation::practice::is_btt_start")),
        ("PUBLISH_STEP", item(runtime, "fn publish_step(")),
        ("STEP_NOTICE", "pub(super) " + item(runtime, "fn step_notice(")),
        ("TAKE_START", item(runtime, "fn take_start(").replace("super::practice", "practice").replace("btt::PathEntry", "PathEntry")),
        ("START_STEP", "pub(super) " + item(runtime, "fn start_step(").replace("super::practice", "practice")),
        ("PENDING_START", "pub(super) " + item(runtime, "fn pending_start(").replace("super::practice", "practice")),
        ("PUBLISH_PATH_INPUT_FN", "pub(super) " + item(runtime, "fn publish_path_input(")),
        ("STEP_BUTTONS", next(line for line in speed.splitlines() if line.startswith("pub const STEP_BUTTONS:"))),
        ("STEP_MASK", item(speed, "pub const fn step_mask(")),
        ("STEP_TAKE", item(speed, "pub const fn step_take(")),
        ("STEP_ROUTING", item(speed, "pub const fn step_routing(")),
        ("STEP_INPUT", item(speed, "pub const fn step_input(")),
        ("CHORD_STEP", chord_step),
    ])
    probe = "\n".join(replacements.get(line.strip(), line) for line in probe.splitlines())
    with tempfile.TemporaryDirectory() as tmp:
        d = Path(tmp)
        (d / "probe.rs").write_text(probe)
        subprocess.run([os.environ.get("RUSTC", "rustc"), "--edition=2021", "-Awarnings",
                        d / "probe.rs", "-o", d / "probe"], check=True)
        subprocess.run([d / "probe"], check=True)
        subprocess.run([d / "probe"], env={**os.environ, "BTT_START_FENCE_CASE": "step-cue"}, check=True)
        guard = item(solid_edge, "if !super::tech_surfaces::guarded()")
        assert "return Err(Unread);" in guard and solid_edge.index(guard) + len(guard) < solid_edge.index("cast(self.cast"), (
            "a failed Tech surface guard must prevent the solid-edge cast and borrowed line reads"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
