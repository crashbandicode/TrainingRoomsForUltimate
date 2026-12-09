//! Session-only practice-game trace. The menu worker owns allocation and transport.
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::AcqRel, Ordering::Acquire, Ordering::Release};

use crate::engine::macro_ui::scrub_track::{self, Ask, Block, SLOT};
use crate::engine::macros::MAX_FRAMES;
use crate::model::eggs::Hit;
use crate::model::hitbox_choice::{CourseEdit, CourseSelection};
use crate::model::practice_games::Game;
use super::hitbox_choice;
use crate::model::scene::Scene;
use crate::model::target_trace::{translate, PreviewBounds, ReviewSelection, TraceCursor, TracePose, TraceTake};
use crate::model::trace_hit::{TraceHit, TraceKey};
use crate::runtime::{game::natives, lobby::training::practice, macros::replay_capture, scene, ui::{facts, worker}};

const IDLE: u32 = 0;
const ARMED: u32 = 1;
const RECORDING: u32 = 2;
const FINISH: u32 = 3;
const REVIEW: u32 = 4;
const PHASE: u32 = 7;
const NONE: u32 = u32::MAX;
const MAX_HITS: usize = 8192;

struct Session {
    epoch: u32,
    owner: Game,
    egg_edits: Vec<EggEdit>,
    pending: Option<TraceTake>,
    take: Option<Arc<TraceTake>>,
    cursor: TraceCursor,
    selection: ReviewSelection,
    playing: bool,
    confirm_ready: bool,
    held: Option<(usize, [f32; 3])>,
    refused: bool,
    truncated: bool,
}

const EDIT_CAPACITY: usize = crate::model::btt::CourseFence::CAPACITY;
type Special = crate::model::egg_names::Special;
type EggEdit = (u32, CourseEdit, Option<Special>);
static EDITS_PENDING: AtomicBool = AtomicBool::new(false);

impl Session {
    fn bind(&mut self, owner: Game) {
        self.owner = owner;
        if owner == Game::Eggs && self.egg_edits.capacity() == 0 {
            self.egg_edits.reserve_exact(EDIT_CAPACITY);
        }
    }

    fn post_edit(&mut self, edit: CourseEdit, special: Option<Special>) -> bool {
        if self.owner == Game::Btt { return super::btt::post_trace_edit(edit); }
        if self.egg_edits.len() == EDIT_CAPACITY { return false; }
        self.egg_edits.push((super::practice::btt_scene_generation(), edit, special));
        EDITS_PENDING.store(true, Release);
        worker::wake();
        true
    }
}

/// Drain the existing editor session before the worker opens another menu. Only the
/// owning worker allocates the bounded edit buffer and persists the resulting choices.
pub(crate) fn service_egg_edits(mut apply: impl FnMut(CourseEdit, Option<Special>)) {
    if !EDITS_PENDING.swap(false, AcqRel) { return; }
    let batch: [Option<EggEdit>; EDIT_CAPACITY] = {
        let mut stored = SESSION.lock();
        let Some(session) = stored.as_mut() else { return };
        let mut edits = session.egg_edits.drain(..);
        core::array::from_fn(|_| edits.next())
    };
    for (scene, edit, special) in batch.into_iter().flatten() {
        if scene == super::practice::btt_scene_generation() && facts::fact_practice_enabled() {
            apply(edit, special);
        }
    }
}

static SESSION: hos_lock::Mutex<Option<Session>> = hos_lock::Mutex::new(None);
// High word: take serial. Low word: stage epoch and phase. Rearm and Record compare the whole word.
static STATUS: AtomicU64 = AtomicU64::new(IDLE as u64);
static CAPTURED: AtomicU32 = AtomicU32::new(0);
static GAPS: AtomicU64 = AtomicU64::new(0);
static FULL: AtomicBool = AtomicBool::new(false);
static BACK: AtomicU32 = AtomicU32::new(NONE);
static SCRUB_EPOCH: AtomicU32 = AtomicU32::new(NONE);

// The worker advances the request on every Review open or cursor move.
// Only the P1 scrub acknowledgement writes this value; only the camera pass reads it.
static CAMERA_REQUEST: AtomicU32 = AtomicU32::new(0);
static CAMERA_FRAME: hos_lock::TripleBuffer<Option<CameraFrame>> = hos_lock::TripleBuffer::new(None);

#[derive(Clone, Copy)]
pub(super) struct CameraFrame {
    status: u32,
    pub request: u32,
    #[cfg(feature = "diag")]
    pub cursor: usize,
    pub origin: scene::Session,
    pub scene: Scene,
    pub stage: i32,
    pub accessor: usize,
    pub body: u32,
    pub root: [f32; 3],
    pub bounds: PreviewBounds,
}

fn camera_request_current(frame: &CameraFrame) -> bool {
    status() == frame.status && visible() && CAMERA_REQUEST.load(Acquire) == frame.request && scene::PRACTICE.owns(frame.origin)
}

pub(super) fn camera_frame_current(frame: &CameraFrame) -> bool {
    if !super::record_place::installed() { return false; }
    let actor = super::placement::Actor { origin: frame.origin, object: frame.body, accessor: frame.accessor };
    unsafe { camera_request_current(frame) && held_source(actor, frame.stage) && camera_request_current(frame) }
}

pub(super) fn camera_frame() -> Option<CameraFrame> {
    if !visible() { return None; }
    let (frame, _) = hos_lock::TripleBuffer::read(&CAMERA_FRAME);
    frame.filter(camera_frame_current)
}


fn status() -> u32 { STATUS.load(Acquire) as u32 }
fn phase() -> u32 { status() & PHASE }
fn transition(word: u64, next: u32) -> bool {
    STATUS.compare_exchange(word, (word & !u64::from(PHASE)) | u64::from(next), AcqRel, Acquire).is_ok()
}

fn worker_session(stored: &mut Option<Session>, current: u32) -> &mut Session {
    let epoch = current & !PHASE;
    if stored.as_ref().is_none_or(|session| session.epoch != epoch) {
        *stored = Some(Session {
            epoch, owner: Game::Btt, egg_edits: Vec::new(),
            pending: None, take: None, cursor: TraceCursor::default(), selection: ReviewSelection::default(),
            playing: false, confirm_ready: false, held: None, refused: false, truncated: false,
        });
    }
    stored.as_mut().unwrap()
}

pub(crate) fn arm(owner: Game) -> bool {
    let word = STATUS.load(Acquire);
    let current = word as u32;
    if current & PHASE != IDLE || !replay_capture::capture_ready() || replay_capture::editor_open() {
        return false;
    }
    let Some(take) = TraceTake::new(MAX_FRAMES, MAX_HITS) else { return false };
    let mut stored = SESSION.lock();
    let session = worker_session(&mut stored, current);
    session.pending = Some(take);
    let next = (word & !u64::from(u32::MAX)).wrapping_add(1 << 32);
    GAPS.store(next, Release);
    session.bind(owner);
    CAPTURED.store(0, Release);
    FULL.store(false, Release);
    STATUS.compare_exchange(word, next | u64::from(current | ARMED), AcqRel, Acquire).is_ok()
}

pub(crate) fn armed() -> bool { phase() == ARMED && facts::fact_practice_enabled() }
pub(crate) fn busy() -> bool { phase() != IDLE }
pub(super) fn record_owner() -> Option<(u32, u32)> {
    let word = STATUS.load(Acquire);
    matches!(word as u32 & PHASE, ARMED | RECORDING | FINISH).then_some((word as u32, (word >> 32) as u32))
}
pub(super) fn wants_sample() -> bool { phase() == RECORDING }
pub(super) fn sample_status() -> Option<(u32, u32)> {
    record_owner().filter(|(current, _)| current & PHASE == RECORDING)
}

pub(super) fn record_chord(origin: scene::Session, (current, serial): (u32, u32)) {
    if !practice::enabled() || !practice::owned() || scene::receipt() != Some(origin) { return; }
    let word = (u64::from(serial) << 32) | u64::from(current);
    match current & PHASE {
        ARMED if transition(word, RECORDING) => {
            super::hitbox::expire_trace_receipts();
            worker::wake();
        }
        RECORDING if transition(word, FINISH) => worker::wake(),
        _ => {}
    }
}

pub(crate) fn captured_frames() -> Option<usize> {
    let current = status();
    if current & PHASE != RECORDING || !facts::fact_practice_enabled() { return None; }
    let frames = CAPTURED.load(Acquire) as usize;
    (current == status()).then_some(frames)
}

fn push_gaps(take: &mut TraceTake) -> bool {
    let gaps = GAPS.fetch_and(!u64::from(u32::MAX), AcqRel) as u32;
    (0..gaps).all(|_| take.push(None, 0, 0.0, &[]))
}

fn depth_granted() -> bool {
    crate::runtime::game::granted(crate::model::sites_pkg2::POS_Z_OFFSET)
}

/// Trace's 3D position is optional for both the capture and the pose holder.
unsafe fn root_z(accessor: usize) -> Option<f32> {
    if !depth_granted() { return None; }
    Some(natives::pos_z(accessor))
}

/// An unavailable observation in this recording is a gap. A retired recording has no successor frame.
pub(super) unsafe fn sample(fighter: super::hitbox::QueuedFighter, (current, serial): (u32, u32), hits: Option<&[TraceHit]>) {
    use smash::app::BattleObjectModuleAccessor;
    let word = (u64::from(serial) << 32) | u64::from(current);
    let owned = || fighter.trace_owned() && STATUS.load(Acquire) == word;
    if !owned() || !facts::fact_practice_enabled() { return; }
    let live = || owned() && fighter.trace_player_live();
    let pose = hits.and_then(|_| {
        if !live() { return None; }
        let z = root_z(fighter.accessor)?;
        if !live() { return None; }
        let state = replay_capture::state_if_current(&mut *(fighter.accessor as *mut BattleObjectModuleAccessor), &live)?;
        let valid = state.pose.get().is_some()
            && [state.x, state.y, z, state.start.facing].iter().all(|value| value.is_finite());
        let pose = TracePose { at: [state.x, state.y], kind: state.start.fighter_kind,
            facing: state.start.facing, motion: state.pose.0 };
        let special = super::input_display::trace_special(state.start.status, |slot|
            super::move_names::trace_identity(fighter.accessor, pose.kind, slot, &live));
        Some((valid.then_some(pose), fighter.life.id, z, special))
    });
    // Only model/atomic operations from here through the commit. No game getter runs under SESSION.
    let Some(_dispatch) = scene::PRACTICE.reset_dispatch(fighter.origin) else { return; };
    if !owned() { return; }
    let Some(mut stored) = SESSION.try_lock() else {
        let _ = GAPS.fetch_update(AcqRel, Acquire, |word| (word >> 32 == u64::from(serial))
            .then(|| (word & !u64::from(u32::MAX)) | u64::from((word as u32).saturating_add(1))));
        return;
    };
    let Some(take) = stored.as_mut().filter(|s| s.epoch == current & !PHASE)
        .and_then(|s| s.pending.as_mut()) else { return };
    if !owned() { return; }
    let (pose, body, z, special) = pose.unwrap_or((None, 0, 0.0, None));
    let hits = hits.unwrap_or_default();
    let remaining = push_gaps(take);
    #[cfg(feature = "diag")]
    let index = take.len();
    if remaining && take.push(pose, body, z, hits) {
        take.mark_special(special);
        CAPTURED.store(take.len() as u32, Release);
        #[cfg(feature = "diag")]
        if let Some(pose) = pose.filter(|_| crate::runtime::diag_reload::path_observing()) {
            use crate::runtime::diag_reload::{pack_floats, path_event};
            if let Some(animation) = crate::engine::macros::PackedPose(pose.motion).get() {
                path_event(29, index as u64, pose.at, animation.motion, pack_floats([animation.frame, pose.facing]));
            }
            for hit in hits {
                let Hit(a, b, radius, _) = hit.pill;
                let key = (u64::from(hit.key.ordinal) << 32) | u64::from(hit.key.slot);
                path_event(28, key, [a[0], a[1]], pack_floats([b[0], b[1]]),
                    ((index as u64) << 32) | u64::from(radius.to_bits()));
            }
        }
        #[cfg(feature = "diag")]
        crate::runtime::diag_log::enqueue_diagnostic(format_args!(
            "[TargetTrace] capture tick={} cursor={index} hits={} available={}",
            super::hitbox::trace_tick(), hits.len(), u8::from(pose.is_some()),
        ));
    } else {
        FULL.store(true, Release);
        if transition(word, FINISH) { worker::wake(); }
    }
}

/// Retirement is also called on the game thread. Only the worker frees the take.
pub(crate) fn session_clear() {
    let _ = STATUS.fetch_update(AcqRel, Acquire, |word| {
        let epoch = (word as u32 & !PHASE).wrapping_add(PHASE + 1);
        Some((word & !u64::from(u32::MAX)) | u64::from(epoch))
    });
    super::btt::retire_course_requests();
    worker::wake();
}

pub(super) fn record_cancel() {
    let word = STATUS.load(Acquire);
    if word as u32 & PHASE != IDLE && transition(word, IDLE) {
        worker::wake();
    }
}

pub(crate) fn available() -> bool {
    if !facts::fact_practice_enabled() { return false; }
    SESSION.try_lock().is_some_and(|stored| stored.as_ref()
        .is_some_and(|s| s.epoch == status() & !PHASE && s.take.is_some()))
}

pub(crate) fn visible() -> bool {
    phase() == REVIEW && facts::fact_practice_enabled()
}

pub(crate) fn take_menu_request() -> bool {
    BACK.swap(NONE, AcqRel) == (status() & !PHASE) && facts::fact_practice_enabled()
}

/// Normal Crop has no Trace epoch. A Trace request loses ownership as soon
/// as its session or editor ends, including before the worker next runs.
pub(crate) fn normal_hold() { SCRUB_EPOCH.store(NONE, Release); }

pub(super) fn may_hold() -> bool {
    let owner = SCRUB_EPOCH.load(Acquire);
    owner == NONE || status() == (owner | REVIEW)
}

fn open_review(session: &mut Session, word: u64) -> bool {
    let Some(take) = session.take.as_ref() else { return false };
    CAMERA_REQUEST.fetch_add(1, AcqRel);
    if !transition(word, REVIEW) { return false; }
    session.cursor = TraceCursor::default();
    session.cursor.seek(take, 0);
    session.selection = ReviewSelection::default();
    session.playing = false;
    session.confirm_ready = false;
    session.held = None;
    session.refused = false;
    replay_capture::trace_session_changed(false);
    true
}

pub(crate) fn review(owner: Game) -> bool {
    let word = STATUS.load(Acquire);
    let current = word as u32;
    if current & PHASE != IDLE || !replay_capture::capture_ready() || replay_capture::editor_open() {
        return false;
    }
    let mut stored = SESSION.lock();
    let session = worker_session(&mut stored, current);
    session.bind(owner);
    open_review(session, word)
}

/// A trace entering or using Review has first use of the shared scrub hold.
pub(crate) fn scrub_priority() -> bool {
    matches!(phase(), FINISH | REVIEW) && facts::fact_practice_enabled()
}

/// Share the regular Clip Editor's position and pose hold from the periodic worker.
#[inline(never)]
pub(crate) fn service() -> bool {
    let origin = crate::runtime::scene::PRACTICE.current();
    let word = STATUS.load(Acquire);
    let current = word as u32;
    if current & PHASE == IDLE {
        if let Some(mut stored) = SESSION.try_lock() {
            if stored.as_ref().is_some_and(|s| s.epoch != current & !PHASE) {
                *stored = None;
            } else if let Some(session) = stored.as_mut() {
                session.pending = None;
            }
        }
        return false;
    }
    if !matches!(current & PHASE, FINISH | REVIEW) || !facts::fact_practice_enabled() {
        return false;
    }
    let mut stored = SESSION.lock();
    if STATUS.load(Acquire) != word { return false; }
    let session = worker_session(&mut stored, current);
    if current & PHASE == FINISH {
        let valid = if let Some(mut take) = session.pending.take() {
            let truncated = FULL.swap(false, AcqRel) || !push_gaps(&mut take);
            if take.anchor().is_some() && take.finish() {
                session.take = Some(Arc::new(take));
                session.truncated = truncated;
                true
            } else { false }
        } else { false };
        if !(valid && open_review(session, word)) {
            if transition(word, IDLE) { BACK.store(current & !PHASE, Release); }
            return false;
        }
    }
    let epoch = current & !PHASE;
    if status() != (epoch | REVIEW) { return false; }
    let clock = &crate::runtime::scene::PRACTICE;
    let Some(origin) = origin.filter(|&owner| clock.owns(owner)) else { return false; };
    SCRUB_EPOCH.store(epoch, Release);
    if !SLOT.empty() && SLOT.with(|block| !block.owned_by(origin)) == Some(true) {
        SLOT.withdraw();
    }
    if SLOT.reap() && clock.owns(origin) {
        let _ = SLOT.publish(Block::new_for(origin));
    }
    if let Some(take) = session.take.as_ref() {
        let frame = session.cursor.frame;
        let ask = Ask::trace_frame(take, frame);
        SLOT.with(|block| {
            if block.owned_by(origin) && clock.owns(origin) { block.ask_at(Some(frame as u32), ask); }
        });
    }
    true
}

#[derive(Clone, Copy)]
pub(super) struct HoldVisit {
    actor: super::placement::Actor,
    stage: i32,
    generation: u32,
    status: u32,
    request: u32,
}

unsafe fn held_source(actor: super::placement::Actor, stage: i32) -> bool {
    actor.live() && natives::module_accessor(0) == Some(actor.accessor) && actor.live()
        && natives::stage_id() == stage && actor.live()
}

impl HoldVisit {
    pub(super) unsafe fn capture(block: &Block, actor: super::placement::Actor) -> Option<Self> {
        if !visible() || !block.owned_by(actor.origin) || !actor.live() { return None; }
        let (generation, status, request) = (block.generation(), status(), CAMERA_REQUEST.load(Acquire));
        let stage = crate::model::state::read_while_current(&|| actor.live(), || natives::stage_id())?;
        let visit = Self { actor, stage, generation, status, request };
        visit.model_current(block).then_some(visit)
    }

    fn model_current(self, block: &Block) -> bool {
        scene::PRACTICE.owns(self.actor.origin) && block.owned_by(self.actor.origin) && self.generation == block.generation()
            && self.status == status() && self.status & PHASE == REVIEW && self.request == CAMERA_REQUEST.load(Acquire)
    }
}

unsafe fn held_root(accessor: usize, live: &dyn Fn() -> bool) -> Option<[f32; 3]> {
    use crate::model::state::read_while_current;
    let z = read_while_current(live, || root_z(accessor))??;
    let x = read_while_current(live, || natives::pos_x(accessor))?;
    let y = read_while_current(live, || natives::pos_y(accessor))?;
    let root = [x, y, z];
    root.iter().all(|point| point.is_finite()).then_some(root)
}

/// The P1 pass acknowledges its original review, stage and body after the hold.
pub(super) unsafe fn hold_result(block: &Block, visit: HoldVisit, lifting: bool) {
    use scrub_track::{POSE_SHOWN, SEEN_HELD};
    if !visit.model_current(block) || !practice::owned() { return; }
    {
        let Some(_dispatch) = scene::PRACTICE.reset_dispatch(visit.actor.origin) else { return; };
        if !visit.model_current(block) { return; }
        hos_lock::TripleBuffer::write(&CAMERA_FRAME, None);
    }
    let Some(frame) = block.shown() else { return };
    let held = block.seen(0) == SEEN_HELD && block.pose(0).0 == POSE_SHOWN
        && !matches!(block.ask(), Ask::None);
    let live = || visit.model_current(block) && held_source(visit.actor, visit.stage) && visit.model_current(block);
    if !live() { return; }
    let root = held.then(|| held_root(visit.actor.accessor, &live)).flatten();
    if !live() { return; }
    let Some(_dispatch) = scene::PRACTICE.reset_dispatch(visit.actor.origin) else { return; };
    let Some(mut stored) = SESSION.try_lock() else { return };
    if !visit.model_current(block) { return; }
    let Some(session) = stored.as_mut().filter(|s| s.epoch == visit.status & !PHASE && s.cursor.frame == frame as usize) else { return };
    #[cfg(feature = "diag")]
    let first = session.held.is_none();
    session.held = root.map(|root| (frame as usize, root));
    session.refused = !lifting && !matches!(block.ask(), Ask::None) && session.held.is_none();
    super::hitbox::publish_setup(visit.actor.origin, || sampled_ink(session).map(super::hitbox::SampledSetup::Trace));
    if let (Some((cursor, root)), Some(take)) = (session.held, session.take.as_ref()) {
        let mut bounds = PreviewBounds::new(root);
        for (_, _, pill) in take.hitboxes(cursor) {
            let Hit(a, b, radius, _) = translate(pill, root);
            bounds.include_capsule(a, b, radius);
        }
        let snapshot = CameraFrame {
            status: visit.status, request: visit.request, origin: visit.actor.origin, scene: visit.actor.origin.scene(),
            accessor: visit.actor.accessor, body: visit.actor.object, stage: visit.stage, root, bounds,
            #[cfg(feature = "diag")]
            cursor,
        };
        if camera_request_current(&snapshot) {
            hos_lock::TripleBuffer::write(&CAMERA_FRAME, Some(snapshot));
        }
    }

    #[cfg(feature = "diag")]
    if first && session.held.is_some() {
        let active = session.take.as_ref().and_then(|take| take.activity(frame as usize)).unwrap_or(false);
        crate::runtime::diag_log::diagnostic(format_args!(
            "[TargetTrace] view cursor={frame} active={} ready=1", u8::from(active),
        ));
    }
}

fn move_cursor(session: &mut Session, delta: i32) {
    if let Some(take) = session.take.as_ref() {
        let before = session.cursor.frame;
        session.cursor.seek(take, delta);
        if session.cursor.frame != before {
            CAMERA_REQUEST.fetch_add(1, AcqRel);
            session.held = None;
            session.refused = false;
        }
    }
}

pub(crate) fn step(delta: i32) {
    if !visible() { return; }
    if let Some(session) = SESSION.lock().as_mut() {
        if !session.playing {
            session.selection.interrupt_clear();
            move_cursor(session, delta);
        }
    }
    service();
}

pub(crate) fn playback_tick() -> bool {
    if !visible() { return false; }
    {
        let mut stored = SESSION.lock();
        let Some(session) = stored.as_mut().filter(|s| s.playing) else { return false };
        move_cursor(session, 1);
        if session.take.as_ref().is_some_and(|take| session.cursor.frame + 1 >= take.len()) {
            session.playing = false;
        }
    }
    service();
    true
}

pub(crate) struct ReviewInput {
    pub delta: i32,
    pub browse: i32,
    pub selected: i32,
    pub back: bool,
    pub play: bool,
    pub confirm: bool,
    pub held_a: bool,
    pub clear: bool,
}

enum Edit {
    Toggle { frame: usize, raw: TraceKey, number: u16 },
    Remove(TraceKey),
    Clear,
}

fn selection_input(session: &mut Session, browse: i32, clear: bool) -> Option<Edit> {
    hitbox_choice::with_rules(session.owner, |rules| {
        let (entries, _) = rules?;
        if browse != 0 {
            session.selection.browse(entries, browse);
            None
        } else if clear {
            session.selection.clear(entries).then_some(Edit::Clear)
        } else {
            session.selection.remove(entries).map(Edit::Remove)
        }
    })
}

pub(crate) fn input(input: ReviewInput) {
    let word = STATUS.load(Acquire);
    let current = word as u32;
    if current & PHASE != REVIEW || !visible() { return; }
    {
        let mut stored = SESSION.lock();
        let Some(session) = stored.as_mut().filter(|s| s.epoch == current & !PHASE) else { return };
        let accept = session.confirm_ready && input.confirm;
        if !input.held_a { session.confirm_ready = true; }
        if input.back || input.play || input.delta != 0 || input.browse != 0 || input.selected != 0 || input.confirm {
            session.selection.interrupt_clear();
        }
        let edit = if session.playing {
            if input.back || input.play { session.playing = false; }
            None
        } else if input.back {
            if transition(word, IDLE) {
                session.held = None;
                SLOT.close();
                replay_capture::trace_session_changed(true);
                BACK.store(current & !PHASE, Release);
            }
            None
        } else if input.play {
            let at_end = session.take.as_ref().is_some_and(|take| session.cursor.frame + 1 >= take.len());
            if at_end { move_cursor(session, i32::MIN); }
            session.selection.frame_focus();
            session.playing = true;
            None
        } else if input.delta != 0 {
            move_cursor(session, input.delta);
            None
        } else if input.selected != 0 || (input.clear && input.browse == 0) {
            selection_input(session, input.selected, input.clear)
        } else if input.browse == 0 && accept && session.selection.editing() {
            selection_input(session, 0, false)
        } else if let Some(take) = session.take.as_ref() {
            if input.browse != 0 {
                session.selection.frame_focus();
                session.cursor.browse(take, input.browse);
            }
            if accept && session.held.is_some() {
                session.cursor.focus.zip(session.cursor.focused_keys(take))
                    .map(|(number, (raw, _))| Edit::Toggle { frame: session.cursor.frame, raw, number })
            } else { None }
        } else {
            None
        };
        if let Some(edit) = edit.filter(|_| visible()) {
            let queued = match edit {
                Edit::Toggle { frame: _frame, raw, number } => {
                    let special = session.take.as_ref().and_then(|take| take.special(_frame, raw));
                    let queued = session.post_edit(CourseEdit::Toggle(CourseSelection { key: raw, number: u32::from(number) }), special);
                    #[cfg(feature = "diag")]
                    {
                        let key = raw.selection();
                        crate::runtime::diag_log::diagnostic(format_args!(
                            "[TargetTrace] choose cursor={_frame} queued={queued} number={number} slot={} line={} selected_line={} ordinal={}",
                            raw.slot, raw.line, key.line, key.ordinal,
                        ));
                    }
                    queued
                }
                Edit::Remove(key) => session.post_edit(CourseEdit::Remove(key), None),
                Edit::Clear => session.post_edit(CourseEdit::Clear, None),
            };
            let owner = session.owner;
            drop(stored);
            if !queued {
                super::notices::post(owner.title(), "Selection did not change", 120,
                    crate::model::notify::DEFAULT_COLOR);
            }
        }
    }
    service();
}

pub(crate) struct TraceView {
    owner: Game,
    pub cursor: usize,
    pub total: usize,
    pub playing: bool,
    pub ready: bool,
    pub pose_refused: bool,
    pub truncated: bool,
    pub selection: ReviewSelection,
    take: Arc<TraceTake>,
    root: Option<[f32; 3]>,
    focus: Option<u16>,
}

#[derive(Clone, Copy)]
pub(crate) struct TraceShape {
    pub id: u16,
    pub key: TraceKey,
    pub pill: Hit,
    pub focused: bool,
}

/// Value picture of one acknowledged hold. Its digits and pills have the same selection and root.
#[derive(Clone, Copy)]
pub(crate) struct Ink {
    rows: [Option<(TraceShape, Option<u32>)>; crate::model::trace_hit::POST_SIM_HITS],
    #[cfg(feature = "diag")]
    pub cursor: usize,
}

impl Ink {
    fn new(shapes: impl Iterator<Item = TraceShape>, number: impl Fn(TraceKey) -> Option<u32>, _cursor: usize) -> Self {
        let mut rows = [None; crate::model::trace_hit::POST_SIM_HITS];
        for (slot, shape) in rows.iter_mut().zip(shapes) { *slot = Some((shape, number(shape.key))); }
        Self { rows, #[cfg(feature = "diag")] cursor: _cursor }
    }

    pub(crate) fn shapes(&self) -> impl Iterator<Item = (TraceShape, Option<u32>)> + '_ {
        self.rows.iter().map_while(|&row| row)
    }
}

/// Picture of the hold just acknowledged by P1. No second acquisition of SESSION.
fn sampled_ink(s: &Session) -> Option<Ink> {
    if status() != (s.epoch | REVIEW) { return None; }
    let take = s.take.as_ref()?;
    let cursor = s.cursor.frame;
    let root = s.held.filter(|(frame, _)| *frame == cursor).map(|(_, root)| root);
    let shapes = TraceShapes { hits: take.hitboxes(if root.is_some() { cursor } else { take.len() }),
        root: root.unwrap_or_default(), focus: if s.selection.editing() { None } else { s.cursor.focus } };
    hitbox_choice::with_rules(s.owner, |rules| {
        let (entries, _) = rules?;
        Some(Ink::new(shapes, |key| crate::model::hitbox_choice::selected_number(entries, key), cursor))
    })
}

pub(crate) struct TraceShapes<'a> {
    hits: crate::model::target_trace::Hitboxes<'a>,
    root: [f32; 3],
    focus: Option<u16>,
}

impl Iterator for TraceShapes<'_> {
    type Item = TraceShape;

    fn next(&mut self) -> Option<Self::Item> {
        let (id, key, pill) = self.hits.next()?;
        Some(TraceShape { id, key, pill: translate(pill, self.root), focused: self.focus == Some(id) })
    }
}

impl TraceView {
    pub(crate) fn ink(&self) -> Ink { Ink::new(self.shapes(), |key| self.selected_number(key), self.cursor) }

    pub(crate) fn selected_number(&self, key: TraceKey) -> Option<u32> {
        hitbox_choice::selected_number(self.owner, key)
    }

    pub(crate) fn frame(&self, index: usize) -> Option<bool> { self.take.activity(index) }

    pub(crate) fn slot_collision(&self, slot: u8) -> bool { self.take.slot_collision(slot) }

    pub(crate) fn selected_edit(&self) -> Option<(usize, Option<(usize, crate::model::btt::CourseSelection)>)> {
        hitbox_choice::with_rules(self.owner, |rules| {
            let (entries, _) = rules?;
            let item = self.selection.index(entries.len()).map(|index| (index + 1, entries[index]));
            Some((entries.len(), item))
        })
    }

    pub(crate) fn shapes(&self) -> TraceShapes<'_> {
        let index = if self.ready { self.cursor } else { self.total };
        TraceShapes { hits: self.take.hitboxes(index), root: self.root.unwrap_or_default(), focus: self.focus }
    }
}

#[inline(never)]
fn view() -> Option<TraceView> {
    if !visible() { return None; }
    let current = status();
    let view = {
        let stored = SESSION.try_lock()?;
        let session = stored.as_ref().filter(|s| s.epoch == current & !PHASE)?;
        let take = Arc::clone(session.take.as_ref()?);
        let cursor = session.cursor.frame;
        let root = session.held.filter(|(index, _)| *index == cursor).map(|(_, root)| root);
        TraceView { owner: session.owner, cursor, total: take.len(), playing: session.playing,
            ready: root.is_some(), pose_refused: session.refused, truncated: session.truncated,
            selection: session.selection, take, root,
            focus: if session.selection.editing() { None } else { session.cursor.focus } }
    };
    (current == status() && visible()).then_some(view)
}

pub(crate) fn with_view<R>(read: impl FnOnce(&TraceView) -> R) -> Option<R> {
    Some(read(&view()?))
}
