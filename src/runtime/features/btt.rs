//! Break the Targets (rc.14, `model::btt`, SPEC V2.5), the runtime half. P1's poll keeps the controller from the game while
//! Placing and feeds the cursor; P1's pass runs the clock and breaks the targets with Eggs-ercise's hit test; while the mode
//! is on the camera is the game's fixed one (`btt_camera`); the layout tick draws the targets, their breaks and the cursor
//! (`look`). The menu worker reaches this module through atomics and mailboxes only. The saved layouts (`layouts/`, one file
//! each; btt-5) are the writer thread's on the game's behalf (`service`): game threads do no file I/O and allocate nothing here,
//! they leave a request in an atomic or a mailbox and take this stage's hot five from a published copy (`hos_lock::Published`,
//! read without waiting). The Saved layouts screen also posts Load here so applying positions and rules stays ordered.

use std::{collections::VecDeque, fmt::Write, path::Path};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, AtomicU8, Ordering};

use hos_lock::{Mailbox, Mutex, Published};

pub(super) use crate::model::btt::CourseStart;
pub use crate::model::btt::LOOKS;
use crate::model::btt::{self, Ask, AttemptChange, Btt, CourseFence, CourseOptions, CoursePrecision, CourseRuleBank, CourseSelection,
    Five, Hot, Pad, Phase, PlacementStep, RuleHandle, HEADER, HOT};
use crate::model::btt::motion::PathEdit;
use crate::model::btt_precision::{ContactTarget, NumberedRule, Summary, Verdict};
use crate::model::chords::{field, Sample};
use crate::model::hitbox_choice::CourseEdit;
use super::target_precision::{self, PrecisionRun, PRECISION};
use crate::model::eggs;
use crate::model::notify::DEFAULT_COLOR;
use crate::model::practice_games::Game;
use crate::model::settings::Snapshot;
use crate::model::storage::{FixedPath, ROOT};
use crate::model::store::StoreError;
use crate::model::trace_hit::{TraceHit, TraceKey, POST_SIM_HITS};
use crate::model::wizard::Kind;
use crate::runtime::diag_log::diagnostic;
use super::btt_terrain::{CourseCheck, LiveTerrain};
use crate::runtime::features::{btt_camera, notices};
use crate::runtime::game::natives;
use crate::runtime::ui::view::{PathHud, TargetHud};
use crate::runtime::{published, scene};

/// The mode's state is game-owned. The writer exchanges fixed snapshots and requests through the mailboxes below.
static BTT: Mutex<Btt> = Mutex::new(Btt::IDLE);
/// Projectiles break targets (every settings publish), a Start since the last pass, and whether it was Place targets. Whether
/// the mode is on is the running game (`practice::is`, rc.15 practice menu), no longer the `btt` row.
static RULES: Mutex<CourseRuleBank> = Mutex::new(CourseRuleBank::new());
// The rule handle and the still-eligible anchor slots are one writer snapshot.
static ACTIVE_COURSE: AtomicU64 = AtomicU64::new((u32::MAX as u64) << 32);
const GEOMETRY_UNREADY: u8 = 0;
const GEOMETRY_STATIC: u8 = 1;
const GEOMETRY_MOVING: u8 = 2;
static COURSE_GEOMETRY: AtomicU8 = AtomicU8::new(GEOMETRY_STATIC);
static ACTIVE_TRACE_KEYS: AtomicBool = AtomicBool::new(false);
static COURSE_REVISION: AtomicU32 = AtomicU32::new(0);
static COURSE_REFRESH: AtomicBool = AtomicBool::new(false);
static COURSE_EPOCH: AtomicU32 = AtomicU32::new(0);
static COURSE_FENCE: CourseFence = CourseFence::new();
// The exclusive edit fence protects a single result until the next placement edit.
static PATH_EDIT_RESULT: AtomicU32 = AtomicU32::new(0);
const EDIT_STATUS: u32 = 3;
const EDIT_PENDING: u32 = 1;
const EDIT_APPLIED: u32 = 2;
const EDIT_REJECTED: u32 = 3;

#[derive(Clone, Copy)]
enum CourseAction {
    Load(FixedPath<48>),
    Edit(CourseEdit),
}

#[derive(Clone, Copy)]
enum CourseCommand {
    Menu(CourseAction),
    Path(PathEdit, PathOrigin),
}

#[derive(Clone, Copy)]
struct PathOrigin {
    ticket: u32,
    revision: u32,
    rules: RuleHandle,
    mask: u32,
}

impl PathOrigin {
    fn current(self) -> bool {
        active_course() == (self.rules, self.mask) && course_revision() == self.revision
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct CourseEpoch {
    layout: u32,
    scene: u32,
}

fn course_epoch() -> CourseEpoch {
    CourseEpoch { layout: COURSE_EPOCH.load(Ordering::Acquire), scene: super::practice::btt_scene_generation() }
}

/// Save is a historical input snapshot. Edits of its original layout do not
/// revoke it, but leaving this practice activation does.
fn save_epoch() -> CourseEpoch {
    let (activation, _) = super::practice::activation();
    CourseEpoch { layout: activation as u32, scene: (activation >> 32) as u32 }
}

#[derive(Clone, Copy)]
struct CourseRequest<A = CourseCommand> {
    stage: i32,
    epoch: CourseEpoch,
    action: A,
}

impl CourseRequest {
    fn path(&self) -> Option<(&PathEdit, PathOrigin)> {
        match &self.action {
            CourseCommand::Path(edit, origin) => Some((edit, *origin)),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
enum CourseChange {
    Load(Hot),
    Rules { handle: RuleHandle, prior: RuleHandle, mask: u32 },
    Path(RuleHandle),
}

impl CourseChange {
    fn rules(self) -> RuleHandle {
        match self {
            Self::Load(hot) => hot.rules,
            Self::Rules { handle, .. } | Self::Path(handle) => handle,
        }
    }
}

// The fence bounds the total requests in both mailboxes. Only the writer
// allocates reply storage; the game uses a nonblocking read.
static COURSE_REQUESTS: Mailbox<CourseRequest<CourseAction>, { CourseFence::CAPACITY }> = Mailbox::new();
// begin_edit admits one path only after all menu requests have finished.
static PATH_REQUEST: Mailbox<CourseRequest, 1> = Mailbox::new();
static COURSE_REPLIES: Mutex<VecDeque<(CourseRequest, CourseChange)>> = Mutex::new(VecDeque::new());

#[derive(Default)]
pub(super) struct CourseSweep {
    generation: u32,
    replies: Option<[RuleHandle; CourseFence::CAPACITY]>,
    current_hot: [Option<RuleHandle>; HOT],
    previous_hot: [Option<RuleHandle>; HOT],
}

type GameRuleRoots = [RuleHandle; btt::COURSE_MODE_RULE_ROOTS];
static COURSE_ROOT_REQUEST: AtomicU32 = AtomicU32::new(0);
// A canceled game post may still be in flight when the next generation is requested.
static COURSE_ROOT_READY: Mailbox<(u32, GameRuleRoots, RuleHandle), 2> = Mailbox::new();

fn post_course(stage: i32, action: CourseAction) -> bool {
    let epoch = course_epoch();
    // A delayed menu close loses its options along with its Start on scene departure.
    if matches!(action, CourseAction::Edit(CourseEdit::Options(_))) && menu_generation() != epoch.scene {
        return true;
    }
    if stage < 0 || !crate::runtime::ui::facts::fact_practice_enabled() || !COURSE_FENCE.begin() { return false; }
    if COURSE_REQUESTS.post(CourseRequest { stage, epoch, action }) { return true; }
    complete_course_request();
    false
}

pub(super) fn post_path_edit(stage_id: i32, edit: PathEdit) -> Option<u32> {
    let epoch = course_epoch();
    if stage_id < 0 || stage_id != stage() || !crate::runtime::ui::facts::fact_practice_enabled()
        || !placing() || !course_snapshot_ready() || !COURSE_FENCE.begin_edit()
    {
        return None;
    }
    let (rules, mask) = active_course();
    let revision = course_revision();
    let previous = PATH_EDIT_RESULT.load(Ordering::Relaxed);
    let ticket = (previous & !EDIT_STATUS).wrapping_add(EDIT_STATUS + 1).max(EDIT_STATUS + 1);
    PATH_EDIT_RESULT.store(ticket | EDIT_PENDING, Ordering::Release);
    let action = CourseCommand::Path(edit, PathOrigin { ticket, revision, rules, mask });
    let request = CourseRequest { stage: stage_id, epoch, action };
    if PATH_REQUEST.post(request) { return Some(ticket); }
    finish_course_request(request, false);
    None
}

pub(super) fn path_edit_result(ticket: u32) -> Option<bool> {
    let result = PATH_EDIT_RESULT.load(Ordering::Acquire);
    if result == ticket | EDIT_PENDING { None } else { Some(result == ticket | EDIT_APPLIED) }
}

pub(super) fn retire_course_requests() {
    COURSE_EPOCH.fetch_add(1, Ordering::AcqRel);
}

pub(super) fn post_trace_edit(edit: CourseEdit) -> bool {
    post_course(stage(), CourseAction::Edit(edit))
}

pub fn set_course_options(options: CourseOptions) -> bool {
    post_course(stage(), CourseAction::Edit(CourseEdit::Options(options)))
}

fn active_course() -> (RuleHandle, u32) {
    let value = ACTIVE_COURSE.load(Ordering::Acquire);
    (RuleHandle(value as u32), (value >> 32) as u32)
}

fn course_snapshot_ready() -> bool {
    !COURSE_FENCE.pending() && COURSE_GEOMETRY.load(Ordering::Acquire) != GEOMETRY_UNREADY
}

fn course_contact_ready() -> bool {
    match COURSE_GEOMETRY.load(Ordering::Acquire) {
        GEOMETRY_STATIC => true,
        GEOMETRY_MOVING => !COURSE_FENCE.pending(),
        _ => false,
    }
}

pub(super) fn with_course_definition<R>(read: impl FnOnce(Option<(&CoursePrecision, u64)>) -> R) -> R {
    if !course_snapshot_ready() { return read(None); }
    let (handle, _) = active_course();
    if handle == RuleHandle::ANY {
        return read((course_snapshot_ready() && active_course().0 == handle).then_some((&btt::ANY_PRECISION, 0)));
    }
    let rules = RULES.try_lock();
    read(rules.as_ref().filter(|_| course_snapshot_ready()).and_then(|bank| {
        CourseRuleBank::view(bank, active_course().0)
    }))
}

pub fn with_course_rules<R>(read: impl FnOnce(Option<(&[CourseSelection], CourseOptions)>) -> R) -> R {
    with_course_definition(|definition| read(definition.map(|(rules, _)| (rules.selections.as_slice(), rules.options))))
}

pub fn course_revision() -> u32 {
    COURSE_REVISION.load(Ordering::Acquire)
}

fn publish_course_rules(mode: &Btt, trace_keys: Option<bool>) {
    let pending = mode.pending_hot().map(|hot| hot.rules);
    let geometry = if !mode.paths_current() || pending.is_some() { GEOMETRY_UNREADY }
        else if mode.has_moving_paths() { GEOMETRY_MOVING } else { GEOMETRY_STATIC };
    let handle = pending.unwrap_or_else(|| mode.course_rules());
    let allowed = if pending.is_some() { u32::MAX } else { mode.allowed_path_slots() };
    let value = u64::from(handle.0) | (u64::from(allowed) << 32);
    let changed = ACTIVE_COURSE.load(Ordering::Acquire) != value;
    if !changed && trace_keys.is_none() && COURSE_GEOMETRY.load(Ordering::Acquire) == geometry { return; }
    if changed || geometry == GEOMETRY_UNREADY {
        COURSE_GEOMETRY.store(GEOMETRY_UNREADY, Ordering::Release);
    }
    if let Some(keys) = trace_keys {
        ACTIVE_TRACE_KEYS.store(keys, Ordering::Release);
    }
    if changed {
        ACTIVE_COURSE.store(value, Ordering::Release);
        COURSE_REVISION.fetch_add(1, Ordering::Release);
        COURSE_REFRESH.store(true, Ordering::Release);
    }
    if geometry != GEOMETRY_UNREADY {
        COURSE_GEOMETRY.store(geometry, Ordering::Release);
        wake_course_menu();
    }
}

/// A new hot or kept layout must have its matching cache before it may use
/// any target. The game copies geometry only on a revision and never waits.
fn sync_course_geometry(mode: &mut Btt) -> bool {
    let handle = mode.course_rules();
    let keys = if mode.paths_current() {
        None
    } else if handle == RuleHandle::ANY {
        mode.adopt_paths(handle, &btt::motion::CompiledPaths::EMPTY, 0);
        Some(false)
    } else {
        let Some(bank) = RULES.try_lock() else {
            publish_course_rules(mode, None);
            return false;
        };
        let Some((compiled, signature, trace_keys)) = bank.geometry(handle) else {
            publish_course_rules(mode, None);
            return false;
        };
        mode.adopt_paths(handle, compiled, signature);
        Some(trace_keys)
    };
    publish_course_rules(mode, keys);
    mode.paths_current()
}

/// Finish an input-owned chord in place. If the writer owns the bank, keep
/// both the old published course and the exact selected hot entry until retry.
fn commit_hot_load(mode: &mut Btt, certify: impl Fn(&Hot, &mut btt::TerrainLoad) -> CourseCheck) -> bool {
    if ASKS.has_held() || mode.placement_pending() { return false; }
    let Some(hot) = mode.pending_hot().copied() else { return true; };
    let epoch = course_epoch();
    match check_loaded_terrain(mode, &hot, epoch, certify) {
        CourseCheck::Pending => {
            publish_course_rules(mode, None);
            return false;
        }
        CourseCheck::Reject => {
            mode.cancel_hot_load();
            mode.terrain_load = None;
            notices::post(HEADER, "Could not load the target layout", 120, DEFAULT_COLOR);
            return sync_course_geometry(mode);
        }
        CourseCheck::Accept => {}
    }
    if epoch != course_epoch() { return false; }
    let handle = hot.rules;
    if handle == RuleHandle::ANY || handle == mode.course_rules() && mode.paths_current() {
        mode.terrain_load = None;
        mode.commit_hot_load();
        return sync_course_geometry(mode);
    }
    let Some(bank) = RULES.try_lock() else {
        publish_course_rules(mode, None);
        return false;
    };
    let Some((compiled, signature, trace_keys)) = bank.geometry(handle) else {
        diagnostic(format_args!("[Btt] cached layout rule handle {handle:?} is missing"));
        mode.cancel_hot_load();
        mode.terrain_load = None;
        let ready = mode.paths_current();
        publish_course_rules(mode, None);
        return ready;
    };
    mode.terrain_load = None;
    mode.commit_hot_load();
    mode.adopt_paths(handle, compiled, signature);
    publish_course_rules(mode, Some(trace_keys));
    mode.paths_current()
}

fn check_loaded_terrain(mode: &mut Btt, hot: &Hot, epoch: CourseEpoch, certify: impl Fn(&Hot, &mut btt::TerrainLoad) -> CourseCheck) -> CourseCheck {
    if !hot.moving { return CourseCheck::Accept; }
    let epoch = (epoch.layout, epoch.scene);
    if mode.terrain_load.as_ref().is_none_or(|load| (load.epoch, load.stamp) != (epoch, hot.stamp)) {
        mode.terrain_load = Some(btt::TerrainLoad {
            epoch, stamp: hot.stamp, cursor: Default::default(), check: CourseCheck::Pending,
        });
    }
    let load = mode.terrain_load.as_mut().unwrap();
    if load.check != CourseCheck::Pending { return load.check; }
    certify(hot, load)
}

/// Only P1's primary fighter pass owns live terrain certification.
fn owns_terrain_pass(fighter: usize, stage: i32) -> bool {
    stage >= 0 && unsafe { natives::module_accessor(0) } == Some(fighter)
}

fn certify_loaded_terrain(fighter: usize, stage: i32, hot: &Hot, load: &mut btt::TerrainLoad) -> CourseCheck {
    if !owns_terrain_pass(fighter, stage) { return CourseCheck::Pending; }
    let terrain = unsafe { LiveTerrain::new(fighter, stage) };
    let batch = {
        let Some(bank) = RULES.try_lock() else { return CourseCheck::Pending; };
        let Some((compiled, _, _)) = bank.geometry(hot.rules) else { return CourseCheck::Reject; };
        load.cursor.batch(&hot.at[..usize::from(hot.n)], compiled)
    };
    // Native reads run after the rule-bank guard is dropped.
    load.check = terrain.validate_loaded(batch, &mut load.cursor);
    load.check
}

fn complete_course_request() {
    COURSE_FENCE.complete();
    wake_course_menu();
}

fn finish_course_request(request: CourseRequest, applied: bool) {
    if let Some((_, origin)) = request.path() {
        PATH_EDIT_RESULT.store(origin.ticket | if applied { EDIT_APPLIED } else { EDIT_REJECTED }, Ordering::Release);
        COURSE_FENCE.complete_edit();
        wake_course_menu();
    } else {
        complete_course_request();
    }
}

fn wake_course_menu() {
    if OPEN.load(Ordering::Acquire) && course_snapshot_ready() && COURSE_REFRESH.swap(false, Ordering::AcqRel) {
        crate::runtime::ui::worker::wake();
    }
}

pub fn selected_number(key: TraceKey) -> Option<u32> {
    with_course_rules(|rules| crate::model::hitbox_choice::selected_number(rules?.0, key))
}

pub fn trace_keys_needed() -> bool {
    reading() && ACTIVE_TRACE_KEYS.load(Ordering::Acquire)
}

#[cfg(feature = "diag")]
struct AssignmentNumbers<'a>(&'a crate::model::btt_precision::Attempt, usize);

#[cfg(feature = "diag")]
impl core::fmt::Display for AssignmentNumbers<'_> {
    fn fmt(&self, out: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let mut separator = "";
        for target in 0..self.1 {
            if let Some(rule) = self.0.requirement(target) {
                write!(out, "{separator}{target}:{}", rule.number)?;
                separator = ",";
            }
        }
        if separator.is_empty() { out.write_str("-")?; }
        Ok(())
    }
}

impl PrecisionRun {
    fn prepare_attempt(&mut self, mode: &mut Btt, definition: &CoursePrecision, signature: u64) {
        let Some(change) = mode.attempt_change() else { return; };
        let rules = definition.required_hits();
        let signature = if rules.is_empty() { 0 } else { signature };
        let from_eggs = self.leave_eggs();
        let fresh = change == AttemptChange::Fresh || self.signature != signature || from_eggs;
        if fresh {
            self.attempt.start(self.rng.next_u64(), definition.options.random, mode.red_mask(), rules.len(), |i| {
                NumberedRule { key: rules[i].key, number: rules[i].number }
            });
            self.signature = signature;
            self.options = if rules.is_empty() { CourseOptions::default() } else { definition.options };
        } else {
            self.attempt.retry();
        }
        mode.set_attempt_signatures(signature, self.attempt.assignment_signature());
        mode.show_requirements(definition);
        mode.attempt_ready();
        #[cfg(feature = "diag")]
        if !rules.is_empty() {
            self.log_precision(if fresh { "fresh" } else { "retry" }, mode);
        }
    }

    #[cfg(feature = "diag")]
    fn log_precision(&self, event: &str, mode: &Btt) {
        let tick = super::hitbox::trace_tick();
        let summary = self.attempt.summary();
        crate::runtime::diag_log::enqueue_diagnostic(format_args!(
            "[BttTrace] precision event={event} tick={tick} precision.assignments={} precision.hits={} precision.strikes={} precision.signature={:x} precision.flash={:x} options.random={} options.flash={} options.counters={}",
            AssignmentNumbers(&self.attempt, mode.layout().len()), summary.valid, summary.wrong,
            self.attempt.assignment_signature(), self.attempt.flash_mask(),
            u8::from(self.options.random), u8::from(self.options.flash), u8::from(self.options.counters),
        ));
    }

    /// The caller is P1's guarded, uncovered keeper pass. Record active parts
    /// even if they miss every target, so separation never rearms a strike.
    unsafe fn gather_precision(&mut self, mode: &Btt, at: usize, rule: u8, aerial: bool, definition: &CoursePrecision, projectiles: (&[TraceHit], bool)) {
        self.tick = self.tick.wrapping_add(1);
        self.frame.begin();
        let observe = |candidate: TraceHit, trail| {
            let targets = (0..mode.layout().len()).filter(|&i| mode.precision_target(i))
                .map(|i| (i, ContactTarget::practice(eggs::Disc(mode.next_target_position(i), mode.previous_disc(i, true)), trail)));
            self.frame.candidate(&self.attempt, definition, candidate, (rule, aerial), targets, |_i, _depth, _approved| {
                #[cfg(feature = "diag")]
                {
                    let (i, depth, approved) = (_i, _depth, _approved);
                    if mode.moving_slot(i) && crate::runtime::diag_reload::path_observing() {
                        use crate::runtime::diag_reload::{pack_floats, path_event};
                        let source = (u64::from(candidate.object) << 32) | u64::from(candidate.execution);
                        let detail = ((i as u64) << 48) | (u64::from(candidate.key.slot) << 40)
                            | (u64::from(candidate.key.part) << 32) | (u64::from(candidate.rehit) << 16)
                            | (u64::from(candidate.stopped) << 1) | u64::from(depth.is_some());
                        path_event(33, source, mode.next_target_position(i),
                            pack_floats([candidate.motion_frame, depth.unwrap_or(0.0)]), detail);
                    }
                    if let Some(depth) = depth {
                        if approved {
                            crate::runtime::diag_log::enqueue_diagnostic(format_args!("[BttTrace] contact accepted target={i} key={:?} depth={depth}", candidate.key));
                        } else {
                            crate::runtime::diag_log::enqueue_diagnostic(format_args!(
                                "[BttTrace] contact rejected target={i} key={:?} depth={depth} object={:#x} execution={} motion_frame={:.3} rehit={} stopped={}",
                                candidate.key, candidate.object, candidate.execution, candidate.motion_frame, candidate.rehit, candidate.stopped,
                            ));
                        }
                    }
                }
            });
        };
        let body_complete = target_precision::visit_candidates(at, true, projectiles.0, observe);
        self.frame.observe(&mut self.attempt, self.tick, super::hitbox::trace_tick(), body_complete && projectiles.1);
    }
}

fn precision_visible() -> bool {
    on() && running() && !starting() && course_snapshot_ready()
        && crate::runtime::ui::facts::fact_practice_enabled()
}

pub fn precision_summary() -> Option<Summary> {
    if !precision_visible() { return None; }
    let mode = BTT.try_lock()?;
    if mode.attempt_change().is_some() || !matches!(mode.phase(), Phase::Ready | Phase::Running | Phase::Done) {
        return None;
    }
    let live = PRECISION.get()?.try_lock()?;
    live.options.counters.then_some(live.attempt.summary())
}

pub(crate) type TargetPictures = TargetHud;

fn target_numbers(mode: &Btt, looks: [eggs::Look; LOOKS]) -> TargetHud {
    let mut hud = TargetHud { looks, ..TargetHud::EMPTY };
    let assignments = (precision_visible() && mode.attempt_change().is_none()
        && matches!(mode.phase(), Phase::Ready | Phase::Running))
        .then(|| PRECISION.get().and_then(Mutex::try_lock)).flatten();
    let visible = (0..mode.layout().len()).filter(|&slot| mode.target_visible(slot));
    for (slot, picture) in visible.zip(&hud.looks) {
        if picture.is_none() { break; }
        let bit = 1 << slot;
        if mode.moving_slot(slot) { hud.moving |= bit; }
        if mode.precision_target(slot) {
            if let Some(number) = assignments.as_ref().and_then(|live| live.attempt.requirement(slot)) {
                hud.numbered |= bit;
                hud.numbers[slot] = number.number;
            }
        }
        hud.whole_slots |= bit;
    }
    for (index, point) in mode.wrong_markers() {
        hud.flashing |= 1 << index;
        hud.impacts[index] = point;
    }
    hud
}

pub(crate) struct CourseHud {
    pub(crate) targets: TargetHud,
    pub(crate) paths: Option<PathHud>,
    pub(crate) notice_bottom: Option<f32>,
}

impl CourseHud {
    pub(crate) const EMPTY: Self = Self { targets: TargetHud::EMPTY, paths: None, notice_bottom: None };
}

fn path_hud(mode: &Btt) -> Option<PathHud> {
    if mode.phase() != Phase::Placing { return None; }
    let mut hud = PathHud {
        selected: mode.selected_path_slot(),
        panel: mode.path_panel(),
        vertices_left: mode.path_draft().map(|(_, draft)| btt::motion::MAX_PATH_VERTICES - 1 - draft.via().len()),
        dots: [([0.0; 2], false); btt::PATH_DOTS],
        count: 0,
    };
    mode.visit_path_dots(|point, selected| {
        hud.dots[hud.count] = (point, selected);
        hud.count += 1;
    });
    (hud.panel.is_some() || hud.vertices_left.is_some() || hud.count != 0).then_some(hud)
}

static PROJECTILES: AtomicBool = AtomicBool::new(true);
static STREAK_SETTING: AtomicBool = AtomicBool::new(false);
static START_SAVE: AtomicBool = AtomicBool::new(false);
pub(super) static COURSE: CourseStart = CourseStart::new();
static STREAK_RUN: AtomicBool = AtomicBool::new(false);
/// The projectiles rule of the run: latched by Start (rc.15 practice menu: a running game's settings apply at its next
/// Start), read by the hit path.
static PROJECTILES_RUN: AtomicBool = AtomicBool::new(true);
// One worker publishes the activation (with the transient STARTING bit reused
// for Place). An earlier scene's worker result cannot arm the new scene.
static START: AtomicU64 = AtomicU64::new(0);
// Editor navigation belongs to the current placement activation, including its held Saves.
static PLACING_ENTRY: AtomicU64 = AtomicU64::new(0);
static MENU_GENERATION: AtomicU32 = AtomicU32::new(0);
static DEPARTED: AtomicBool = AtomicBool::new(false);
/// The menu is open: the pass keeps the layout's stage and file current for the Saved layouts screen even with the row Off.
static OPEN: AtomicBool = AtomicBool::new(false);
/// The mode's phase (`Phase as u8`, 0 Off), for the poll and the chords before they take the lock.
static PHASE: AtomicU8 = AtomicU8::new(0);
// High bit permits a step; the low bits supply an optional One Frame strip prompt.
const STEP_NEEDED: u8 = 1 << 7;
static PATH_STEP: AtomicU8 = AtomicU8::new(0);
static PATH_MODAL: AtomicBool = AtomicBool::new(false);

/// A received Load or rule edit waits for the fighter pass even on a static course.
fn reply_step() -> PlacementStep {
    if !COURSE_FENCE.pending() { return PlacementStep::None; }
    let Some(replies) = COURSE_REPLIES.try_lock() else { return PlacementStep::None; };
    match replies.front() {
        Some((request, change)) if request.stage == stage() && request.epoch == course_epoch() => match change {
            CourseChange::Load(_) => PlacementStep::Load,
            CourseChange::Rules { .. } => PlacementStep::Rules,
            CourseChange::Path(_) => PlacementStep::None,
        },
        _ => PlacementStep::None,
    }
}

fn ready_step() -> PlacementStep {
    if matches!(COURSE.state() & CourseStart::MASK, CourseStart::SYNCED | CourseStart::RESTORING) {
        PlacementStep::Restore
    } else if super::states::buff_hold() {
        PlacementStep::Buffs
    } else {
        PlacementStep::None
    }
}

pub(super) fn path_step_pending() -> bool {
    if DEPARTED.load(Ordering::Acquire) { return false; }
    if PHASE.load(Ordering::Acquire) == Phase::Ready as u8 {
        return ready_step() != PlacementStep::None || reply_step() != PlacementStep::None;
    }
    placing() && (PATH_STEP.load(Ordering::Acquire) & STEP_NEEDED != 0 || reply_step() != PlacementStep::None)
}

pub(super) fn path_modal() -> bool { placing() && PATH_MODAL.load(Ordering::Acquire) && !starting() }

/// Called once before drawing each ordinary, foreground Training/room HUD frame.
pub(crate) fn advance_path_preview() {
    if !path_modal() || !on() { return; }
    if let Some(mut mode) = BTT.try_lock() {
        let epoch = crate::runtime::diag_log::btt_epoch();
        if mode.advance_path_preview() {
            crate::runtime::diag_log::btt_path(epoch, crate::model::hw_evidence::BttPath::Preview);
        }
    }
}

fn requested_step(mode: &Btt, held_save: bool) -> PlacementStep {
    if let Some(word) = pending_start() { return start_step(word); }
    if !matches!(mode.phase(), Phase::Placing | Phase::Ready) { return PlacementStep::None; }
    if mode.phase() == Phase::Placing {
        let step = mode.placement_step(held_save);
        if step != PlacementStep::None { return step; }
        if mode.pending_hot().is_some_and(|hot| hot.moving) { return PlacementStep::Load; }
        let word = PLACING_ENTRY.load(Ordering::Acquire);
        if word != 0 && super::practice::is_btt_start(word & !0xc0) {
            return PlacementStep::start(request_entry(word));
        }
    }
    let reply = reply_step();
    if mode.phase() == Phase::Ready && reply == PlacementStep::None { ready_step() } else { reply }
}

fn publish_step(step: PlacementStep, permit: bool, from_poll: bool) {
    let show = step != PlacementStep::None && if from_poll {
        super::game_speed::one_frame() && super::game_speed::current() == crate::model::game_speed::Speed::OneFrame
    } else {
        PATH_STEP.load(Ordering::Relaxed) & !STEP_NEEDED != 0
    };
    let prompt = if show { step as u8 } else { 0 };
    PATH_STEP.store(if permit { STEP_NEEDED | prompt } else { 0 }, Ordering::Release);
}

fn publish_path_input(mode: &Btt, from_poll: bool) {
    let held_save = ASKS.has_held();
    let terrain_pending = mode.pending_hot().is_some_and(|hot| hot.moving)
        || mode.placement_pending() || held_save;
    let step = requested_step(mode, held_save);
    let permit = mode.path_waits_for_frame() || terrain_pending || mode.cursor_move_pending() || step != PlacementStep::None;
    publish_step(step, permit, from_poll);
    PATH_MODAL.store(mode.preview_tick().is_some() || mode.path_panel().is_some(), Ordering::Release);
}

// Render only the still-owned request. The input thread sampled the native speed.
fn step_notice(mode: &Btt) -> Option<&'static str> {
    let code = PATH_STEP.load(Ordering::Acquire) & !STEP_NEEDED;
    if code == 0 || requested_step(mode, ASKS.has_held()) as u8 != code { return None; }
    PlacementStep::notice(code)
}

/// Odd generations are active attempts. Both phase publishers hold the mode lock.
static POST_SIM_ATTEMPT: AtomicU32 = AtomicU32::new(0);
#[cfg(feature = "diag")]
static DIAG: AtomicU32 = AtomicU32::new(0);
/// No stage yet.
const NONE: i32 = i32::MIN;
/// The stage in play (the pass's), for the writer and the Saved layouts screen.
static STAGE: AtomicI32 = AtomicI32::new(NONE);
/// The writer is to list the stage's layouts again (a stage change, or the screen changed a file).
static READ: AtomicBool = AtomicBool::new(false);
/// The game thread's asks, in order; four is more than a player can ask for in one poll of the writer.
static ASKS: Mailbox<(CourseEpoch, Ask), 4> = Mailbox::new();
/// Latest catalog and the last catalog the game thread took.
static RESULT: Published<(i32, Five, CatalogReceipt)> = Published::new((NONE, [None; HOT], CatalogReceipt::EMPTY));
static SEEN: AtomicU32 = AtomicU32::new(0);

/// A catalog replacement can carry unread Saves without changing the new list's order.
#[derive(Clone, Copy)]
struct CatalogReceipt {
    catalog: u32,
    latest_save: u32,
    prior_save: u32,
    latest_omission: u32,
    direct: btt::SaveReceipt,
}

impl CatalogReceipt {
    const EMPTY: Self = Self { catalog: 0, latest_save: 0, prior_save: 0, latest_omission: 0, direct: btt::SaveReceipt::Listed };

    fn after(serial: u32, seen: u32) -> bool {
        serial.wrapping_sub(seen) as i32 > 0
    }

    fn publish(self, seen: u32, same_stage: bool, direct: btt::SaveReceipt) -> Self {
        use btt::SaveReceipt::{BatchOmitted, BatchSaved, Listed, Omitted, OmittedUnnamed};
        let carry = |serial| if same_stage && Self::after(serial, seen) { serial } else { seen };
        let mut next = Self {
            catalog: self.catalog.wrapping_add(1), direct,
            latest_save: carry(self.latest_save),
            prior_save: carry(self.prior_save),
            latest_omission: carry(self.latest_omission),
        };
        if direct != Listed {
            next.prior_save = if matches!(direct, BatchSaved | BatchOmitted) { next.catalog } else { next.latest_save };
            next.latest_save = next.catalog;
            if matches!(direct, Omitted | OmittedUnnamed | BatchOmitted) {
                next.latest_omission = next.catalog;
            }
        }
        next
    }

    fn since(self, seen: u32) -> btt::SaveReceipt {
        use btt::SaveReceipt::{BatchOmitted, BatchSaved, Listed, OmittedUnnamed, SavedUnnamed};
        if !Self::after(self.latest_save, seen) { return Listed; }
        let omitted = Self::after(self.latest_omission, seen);
        if Self::after(self.prior_save, seen) {
            return if omitted { BatchOmitted } else { BatchSaved };
        }
        // Only the original publication verified the saved file at the hot head.
        if self.latest_save == self.catalog { return self.direct; }
        if omitted { OmittedUnnamed } else { SavedUnnamed }
    }
}

fn read_hot_five(stage: i32) -> Option<(Five, btt::SaveReceipt)> {
    let seen = SEEN.load(Ordering::Relaxed);
    if RESULT.generation() == seen { return None; }
    let (listed_stage, five, receipt) = RESULT.read();
    if !CatalogReceipt::after(receipt.catalog, seen) { return None; }
    // Published can switch slots between checking its generation and copying.
    // Acknowledge the serial in the copy so a carried notice is delivered once.
    SEEN.store(receipt.catalog, Ordering::Release);
    if listed_stage != stage { return None; }
    Some((five, receipt.since(seen)))
}
/// The layout reads only plugin-owned state. It never waits for the input
/// poll or the fighter pass, and never follows a game pointer to format text.
pub fn hud() -> crate::model::storage::FixedPath<96> {
    let mut text = FixedPath::new();
    if DEPARTED.load(Ordering::Acquire) { return text; }
    let Some(mode) = BTT.try_lock() else { return text; };
    if let Some(prompt) = step_notice(&mode) {
        let _ = text.write_str(prompt);
        return text;
    }
    let _ = mode.write_notice(&mut text);
    text
}

/// The stage in play, `i32::MIN` before the first.
pub fn stage() -> i32 {
    STAGE.load(Ordering::Acquire)
}

/// The Saved layouts screen changed a file: the writer lists the stage again for the game thread.
pub fn reread() {
    READ.store(true, Ordering::Release);
}

/// A stage's name for a layout's default name: the lobby catalog's, or `Stage <id>`.
pub fn stage_label(stage: i32) -> String {
    match crate::editors::setups::stage_name(Some(stage)) {
        "unknown stage" => format!("Stage {stage}"),
        name => name.to_owned(),
    }
}

/// Every settings publish: whether projectiles break targets.
pub fn publish(snapshot: &Snapshot) {
    STREAK_SETTING.store(eggs::choice(snapshot, "btt_hit_streak") == 1, Ordering::Release);
    START_SAVE.store(eggs::choice(snapshot, "btt_start_save") == 1, Ordering::Release);
    PROJECTILES.store(snapshot.get("btt_projectiles").is_none_or(|r| r.get(1) == Some(&1)), Ordering::Release);
}

/// Break the Targets is the running game.
fn on() -> bool {
    super::practice::is(Game::Btt)
}

pub fn projectiles() -> bool {
    PROJECTILES_RUN.load(Ordering::Acquire)
}

/// The ATTACK hook tracks otherwise undiscoverable projectiles for ordinary courses as well.
pub(super) fn projectile_receipts_needed() -> bool {
    on() && projectiles()
}

/// The menu opened (the menu worker; atomics only).
pub fn menu_opened() {
    MENU_GENERATION.store(super::practice::btt_scene_generation(), Ordering::Release);
    OPEN.store(true, Ordering::Release);
    wake_course_menu();
}

/// The menu closed (the menu worker; atomics only). A close alone starts nothing (rc.15 practice menu, Q1).
pub fn menu_closed() {
    OPEN.store(false, Ordering::Release);
}

/// The menu worker must commit Start against the scene in which it opened.
pub(crate) fn menu_generation() -> u32 {
    MENU_GENERATION.load(Ordering::Acquire)
}

/// Start (the menu worker, `practice::start`): Place targets or an empty
/// layout opens Placing. An existing layout opens Ready.
pub(crate) fn prepare_start() { target_precision::prepare(); }

pub(super) fn start(place: bool, activation: u64, entry: Option<btt::PathEntry>) {
    STREAK_RUN.store(STREAK_SETTING.load(Ordering::Acquire), Ordering::Release);
    PROJECTILES_RUN.store(PROJECTILES.load(Ordering::Acquire), Ordering::Release);
    let place = if place { super::practice::STARTING } else { 0 };
    // Only BTT uses this request word. Two unused bits of its game byte travel
    // with the same scene/activation CAS as Place and never enter ACTIVE.
    START.store(activation | place | entry.map_or(0, entry_bits), Ordering::Release);
}

fn entry_bits(entry: btt::PathEntry) -> u64 {
    const { assert!(Game::Btt.code() & 0xc0 == 0) };
    match entry {
        btt::PathEntry::Trace => 0x40,
        btt::PathEntry::Options => 0x80,
        btt::PathEntry::Preview => 0xc0,
    }
}

fn request_entry(request: u64) -> Option<btt::PathEntry> {
    match request & 0xc0 {
        0x40 => Some(btt::PathEntry::Trace),
        0x80 => Some(btt::PathEntry::Options),
        0xc0 => Some(btt::PathEntry::Preview),
        _ => None,
    }
}

/// Bind navigation to the existing activation. A real Start still retires its predecessor.
pub(super) fn open_placing_entry(scene: u32, entry: btt::PathEntry) -> bool {
    let (activation, game) = super::practice::activation();
    if game != Some(Game::Btt) || activation & super::practice::STARTING != 0
        || (activation >> 32) as u32 != scene || starting() || !placing()
    {
        return false;
    }
    PLACING_ENTRY.store(activation | entry_bits(entry), Ordering::Release);
    true
}

fn take_placing_entry() -> Option<btt::PathEntry> {
    let request = PLACING_ENTRY.load(Ordering::Acquire);
    if request == 0 { return None; }
    PLACING_ENTRY.compare_exchange(request, 0, Ordering::AcqRel, Ordering::Acquire).ok()?;
    if !super::practice::is_btt_start(request & !0xc0) { return None; }
    request_entry(request)
}

/// A Start is on its way to the next pass.
pub fn starting() -> bool {
    pending_start().is_some()
}

fn pending_start() -> Option<u64> {
    let request = START.load(Ordering::Acquire);
    (request != 0 && super::practice::is_btt_start(request & !0xc0)).then_some(request)
}

fn start_step(word: u64) -> PlacementStep {
    let entry = request_entry(word);
    if entry.is_none() && word & super::practice::STARTING != 0 { PlacementStep::Place }
    else { PlacementStep::start(entry) }
}

fn take_start() -> Option<(bool, Option<btt::PathEntry>)> {
    let request = pending_start()?;
    START.compare_exchange(request, 0, Ordering::AcqRel, Ordering::Acquire).ok()?;
    Some((request & super::practice::STARTING != 0, request_entry(request)))
}

/// Snapshot on the game thread. A concurrent layout/menu write can defer one frame.
pub(crate) fn lockon_targets() -> Option<[Option<crate::model::lockon::Target>; btt::MAX]> {
    let mode = BTT.try_lock()?;
    if !course_contact_ready() { return None; }
    let targets = mode.lockon_targets(false);
    #[cfg(feature = "diag")]
    if let (Some((frames, key)), Some(target)) = (mode.path_sample(), targets[0]) {
        crate::runtime::diag_reload::path_event(10, key, target.at, u64::from(frames), 0);
    }
    Some(targets)
}

/// Placing: the save-state chords are the layout's and P1's controller is the cursor's (the chords' poll asks).
pub fn placing() -> bool {
    !DEPARTED.load(Ordering::Acquire) && PHASE.load(Ordering::Acquire) == Phase::Placing as u8
}

/// Publish the phase and placing bit while the BTT lock is held.
fn set_phase(phase: Phase) {
    if phase != Phase::Placing && PHASE.load(Ordering::Relaxed) == Phase::Placing as u8 {
        discard_held_saves();
        PLACING_ENTRY.store(0, Ordering::Release);
        PATH_STEP.store(0, Ordering::Release);
    }
    let attempt = POST_SIM_ATTEMPT.load(Ordering::Relaxed);
    if (attempt & 1 != 0) != (phase == Phase::Running) {
        POST_SIM_ATTEMPT.store(attempt.wrapping_add(1), Ordering::Release);
    }
    PHASE.store(phase as u8, Ordering::Release);
    published::WIZARDS.set_up(Kind::BttPlacing, phase == Phase::Placing);
}

/// Eligible to hand a completed geometry sample to the current attempt.
pub(super) fn post_sim_attempt() -> Option<u32> {
    let attempt = POST_SIM_ATTEMPT.load(Ordering::Acquire);
    (attempt & 1 != 0 && !DEPARTED.load(Ordering::Acquire) && on() && projectiles() && super::btt_projectiles::ready() && !starting()
        && course_contact_ready() && !super::states::buff_hold() && !published::input_owners().covers_strip())
        .then_some(attempt)
}

/// The phase published by the game thread, for the practice menu.
pub(super) fn session_status() -> crate::model::practice_games::SessionStatus {
    use crate::model::practice_games::SessionStatus;
    match PHASE.load(Ordering::Acquire) {
        p if p == Phase::Placing as u8 => SessionStatus::PlacingTargets,
        p if p == Phase::Ready as u8 => SessionStatus::Ready,
        p if p == Phase::Running as u8 => SessionStatus::Running,
        p if p == Phase::Done as u8 => SessionStatus::Finished,
        _ => SessionStatus::Preparing,
    }
}

/// A practice game is running (Placing, Ready, Running or Done): Hide CPU's rule reads it beside `eggs_running()` (V2.6).
pub fn running() -> bool {
    !DEPARTED.load(Ordering::Acquire) && PHASE.load(Ordering::Acquire) != Phase::Off as u8
}

/// The mode needs P1's pills: it is the running game, its phase is not Off, or a Start is waiting.
pub fn reading() -> bool {
    on() || running() || DEPARTED.load(Ordering::Acquire)
}

/// Nothing to do: it is not the running game, the mode is not running and no menu is open.
pub fn idle() -> bool {
    !reading() && !OPEN.load(Ordering::Acquire)
        && !(COURSE_FENCE.pending() && crate::runtime::ui::facts::fact_practice_enabled())
}

/// The placement gesture may claim a direction before new shortcuts are considered.
/// # Safety
/// `controller` is the live P1 Controller for this poll.
pub(super) unsafe fn with_placement_gesture(controller: usize, sample: Sample) -> (Sample, Option<[f32; 2]>) {
    if !running() || !on() || starting() {
        return (sample, None);
    }
    let stick = placing().then(|| [0, 1].map(|i| ((controller + field::STICKS[i]) as *const f32).read_volatile()));
    (BTT.lock().placement_shortcuts(sample, stick.unwrap_or_default()), stick)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PollOwner { Btt, StockPause, Other }

/// One P1 poll (`chords::on_poll`, the game's input thread, before the game maps the controller): while Placing the cursor
/// takes the stick and the buttons; in Ready the first input starts the clock. `keys` is the Save and Load chords' passing,
/// asked of the detector only while Placing. Return whether to hide the whole controller and the
/// logical button mask withheld by handback, and whether this poll admits a pending Step.
///
/// # Safety
/// `controller` is the live `Controller` the poll passed.
pub unsafe fn poll(origin: scene::Session, controller: usize, sample: Sample, keys: Option<(u16, u16)>, owner: PollOwner, placement_taken: u16, native_step_pressed: bool, placement_stick: Option<[f32; 2]>) -> (bool, u16, bool) {
    let phase = PHASE.load(Ordering::Acquire);
    if DEPARTED.load(Ordering::Acquire) { return (false, 0, false); }
    let start = pending_start();
    if let Some(word) = start { publish_step(start_step(word), true, true); }
    if phase == Phase::Off as u8 { return (false, 0, false); }
    let mut mode = BTT.lock();
    let buttons = Pad { held: sample.held, pressed: sample.pressed, ..Pad::default() };
    if owner != PollOwner::Btt || !on() || !running() || start.is_some() {
        let stepping = owner == PollOwner::Btt && start.is_some() &&
            mode.placement_step_admitted(buttons, placement_taken, native_step_pressed) &&
            PATH_STEP.load(Ordering::Acquire) & !STEP_NEEDED != 0;
        return (false, mode.suspend_input(buttons, owner == PollOwner::StockPause), stepping);
    }
    let before_game = mode.game_button_mask(0);
    mode.continue_game_button_handback(sample.held);
    let stick = placement_stick.unwrap_or_else(|| [0, 1].map(|i| ((controller + field::STICKS[i]) as *const f32).read_volatile()));
    let attack_stick = [2, 3].map(|i| ((controller + field::STICKS[i]) as *const f32).read_volatile());
    let (save_binding, load_binding) = keys.unwrap_or_default();
    let capture = crate::runtime::bridge_state::PracticeCapture::in_session(Game::Btt, Some(origin));
    let save_at = save_epoch();
    mode.cursor_epoch(super::egg_zone::epoch());
    let provisional = super::game_speed::one_frame()
        && super::game_speed::current() == crate::model::game_speed::Speed::OneFrame;
    if mode.pending_hot().is_some() {
        let step = 1 << crate::model::chords::logical::ZL;
        let needs_step = provisional && path_step_pending();
        let stepping = needs_step && mode.placement_step_admitted(buttons, placement_taken, native_step_pressed);
        // Keep the moving Load modal, but let a fresh Step run its proof pass.
        let taken = if needs_step && !stepping { !step } else { u16::MAX };
        mode.placement_buttons(buttons, placement_taken | taken);
        if !commit_hot_load(&mut mode, |_, _| CourseCheck::Pending) {
            mode.set_cursor_provisional(provisional);
            publish_path_input(&mode, true);
            return (mode.phase() == Phase::Placing, mode.game_button_mask(before_game), stepping);
        }
        dispatch(&mut mode, true, save_at);
    }
    if mode.pending_hot().is_none() {
        apply_course_changes(&mut mode, stage(), false, |_, _| CourseCheck::Pending);
    }
    let layout_before = mode.placement_revision();
    mode.set_path_pad_style(sample.gamecube);
    mode.settle_path_edit(path_edit_result);
    let save = placement_taken != u16::MAX && mode.eligible_placement_chord(buttons, save_binding);
    let load = placement_taken != u16::MAX && mode.eligible_placement_chord(buttons, load_binding);
    let layout_taken = if save { save_binding } else { 0 } | if load { load_binding } else { 0 };
    let stepping = provisional && path_step_pending()
        && mode.placement_step_admitted(buttons, placement_taken | layout_taken, native_step_pressed);
    let step_taken = mode.placement_step_taken(stepping);
    let taken = placement_taken | layout_taken | step_taken;
    let pad = mode.placement_buttons(Pad {
        stick, save: save && step_taken == 0, load: load && step_taken == 0, ..buttons
    }, taken);
    let pad = if taken == u16::MAX && mode.phase() == Phase::Placing {
        Pad { stick: [0.; 2], ..pad }
    } else { pad };
    let pad = mode.path_input(pad, &mut post_path_edit);
    // A course restore or the buffs of a run's start hold Ready: the first input cannot start the clock yet.
    let hide = if mode.phase() == Phase::Ready
        && (COURSE.state() & CourseStart::MASK != 0 || !course_snapshot_ready() || !mode.paths_current() || super::states::buff_hold())
    {
        mode.ready_buttons(buttons, u16::MAX);
        mode.interrupt_input();
        false
    } else {
        let pad = mode.ready_buttons(pad, step_taken);
        let session = mode.snap_session();
        mode.feed_snap_cursor_with_faces(pad, attack_stick, provisional, stop_trace_pen, |free, delta| {
            super::tech::snap_hover(session, free, delta)
        })
    };
    if mode.pending_hot().is_some() || layout_before != mode.placement_revision() {
        // A chord or a placement edit supersedes requests for the preceding layout.
        retire_course_requests();
    }
    if mode.pending_hot().is_some() {
        mode.placement_buttons(buttons, u16::MAX);
        let _ = commit_hot_load(&mut mode, |_, _| CourseCheck::Pending);
    }
    let _ = sync_course_geometry(&mut mode);
    if mode.path_draft().is_some() {
        let stage = mode.stage_id();
        mode.sample_path_cursor(false, |from, to| super::btt_terrain::mapped(stage, from, to), &mut post_path_edit);
    }
    dispatch(&mut mode, true, save_at);
    publish_path_input(&mode, true);
    set_phase(mode.phase());
    // Input-owned changes (cursor, count, phase) are published here: no fighter pass runs while the game is held.
    if !starting() {
        capture.submit(|| mode.practice_fields());
    }
    (hide, mode.game_button_mask(before_game), stepping)
}

// This poll-side lookup only sees the cached outline. A miss leaves the
// visible cursor unchanged and hands one step to the admitted fighter pass.
fn stop_trace_pen(stage: i32, from: [f32; 2], to: [f32; 2]) -> Option<([f32; 2], Option<[[f32; 2]; 2]>)> {
    let clipped = super::egg_zone::with_main(stage, None, |main| {
        (main.len() >= 3).then(|| crate::model::edge_juggle::perfect::stop_cursor_with_face(main, from, to))
    }).flatten();
    #[cfg(feature = "diag")]
    if let Some((clipped, _)) = clipped.filter(|&(point, _)| point != to) {
        use crate::runtime::diag_reload::{pack_floats, path_event};
        path_event(23, stage as u64, from, pack_floats(to), pack_floats(clipped));
    }
    clipped
}

/// Post in input order, under the game-owned mode lock; no worker takes it. A run's start (`init`: a Start, Plus from Placing,
/// a loaded layout; not a purple break or Done) enters Ready by its course restore when that is on, else asks for the buffs.
fn dispatch(mode: &mut Btt, init: bool, save_at: CourseEpoch) {
    if let Some(ask) = mode.take_ask() {
        let posted = if ask.save_needs_check() {
            let posted = ASKS.post_held((save_at, ask));
            // Scene retirement does not take BTT. Cover a departure between
            // its mailbox scan and this reservation becoming readable.
            if save_at != save_epoch() || DEPARTED.load(Ordering::Acquire) {
                discard_held_saves();
            }
            posted
        } else {
            let epoch = if matches!(ask, Ask::Save(..)) { save_at } else { course_epoch() };
            ASKS.post((epoch, ask))
        };
        if !posted {
            diagnostic(format_args!("[Btt] layout ask dropped {ask:?}: the writer is behind"));
        }
    }
    // Dispatch Start once the selected layout and its last submitted edit are adopted.
    let reload = mode.pending_hot().is_none() && course_snapshot_ready() && mode.take_reload() && on();
    if reload && START_SAVE.load(Ordering::Acquire) {
        let ticket = COURSE.queue();
        if !ASKS.post((course_epoch(), Ask::Race(ticket))) {
            COURSE.finish(ticket);
            notices::post(HEADER, "Could not start the save-state load", 120, DEFAULT_COLOR);
        }
    } else if reload && init {
        super::states::request_buffs(super::hitbox::target_buff_roles(Game::Btt));
    }
    publish_course_roots(mode);
}

/// The layout tick reads the input-driven editor.
pub(crate) fn editor_pictures(active: bool,
    paths: Option<&mut Option<PathHud>>) -> Option<TargetPictures> {
    if !active || !running() {
        return None;
    }
    let mode = BTT.lock();
    if !mode.paths_current() { return None; }
    let looks = mode.editor_pictures()?;
    #[cfg(feature = "diag")]
    if mode.phase() == Phase::Placing && crate::runtime::diag_reload::path_observing() {
        use crate::runtime::diag_reload::path_event;
        let draft = mode.path_draft();
        for slot in 0..mode.layout().len() {
            let edit = mode.path_edit(slot);
            let vertices = draft.filter(|(i, _)| *i == slot).map_or_else(
                || edit.map_or(0, |e| u64::from(e.len) + 1), |(_, d)| d.via().len() as u64 + 1);
            let speed = u64::from(edit.map_or(0, |e| e.speed));
            path_event(20, slot as u64 + 1, mode.target_position(slot), mode.preview_tick().map_or(u64::MAX, u64::from),
                vertices | (speed << 32));
        }
        if let Some(panel) = mode.path_panel() {
            path_event(21, u64::from(panel.slot) + 1, mode.layout()[usize::from(panel.slot)], u64::from(panel.row),
                u64::from(panel.back_and_forth) | (u64::from(panel.can_undo) << 1) | (u64::from(panel.has_path) << 2)
                | (u64::from(panel.preview) << 3) | (u64::from(panel.speed) << 32));
        }
    }
    if let Some(paths) = paths { *paths = path_hud(&mode); }
    Some(target_numbers(&mode, looks))
}

/// Read active targets and break animations after the stock simulation step.
pub(crate) fn overlay_pictures(#[cfg(feature = "diag")] sample_id: u32) -> TargetPictures {
    if !running() {
        return TargetPictures::EMPTY;
    }
    BTT.try_lock().map_or(TargetPictures::EMPTY, |mut mode| {
        if !mode.paths_current() { return TargetPictures::EMPTY; }
        let pictures = mode.sample_simulation_pictures();
        #[cfg(feature = "diag")]
        if let (Some((frames, key)), Some((at, look))) = (mode.path_sample(), pictures[0]) {
            crate::runtime::diag_reload::path_event(4, key, at, u64::from(frames),
                (u64::from(sample_id) << 32) | look.picture as u64);
        }
        target_numbers(&mode, pictures)
    })
}

fn discard_held_saves() {
    ASKS.resolve_held(|(_, ask)| *ask = Ask::Discard);
}

/// Native scene departure is independent of an entry lease or a fighter frame.
pub(super) fn retire_scene() {
    DEPARTED.store(true, Ordering::Release);
    discard_held_saves();
    published::WIZARDS.set_up(Kind::BttPlacing, false);
    btt_camera::request(btt::BTT_PLACEMENT_OWNER, false);
}

fn retire_departed_mode(mode: &mut Btt, outside_practice: bool) -> bool {
    if !(DEPARTED.load(Ordering::Acquire) || outside_practice && mode.phase() != Phase::Off) { return false; }
    mode.close_menu(false, false);
    publish_path_input(mode, false);
    let _ = mode.take_ask();
    mode.take_reload();
    if crate::model::hit_streak::Streak::enabled(&mode.streak) { mode.streak.restart(false); }
    set_phase(Phase::Off);
    super::hitbox::expire_trace_receipts();
    DEPARTED.store(false, Ordering::Release);
    true
}

/// The reset hub ran (an L+R+A reset or a new Training scene; the game thread): a run starts over. A changed stage
/// does not come through here: the pass sees the new stage id and calls the mode's `enter`.
pub fn reset() {
    let mut mode = BTT.lock();
    if !retire_departed_mode(&mut mode, false) {
        mode.reset();
        discard_held_saves();
        publish_path_input(&mode, false);
        set_phase(mode.phase());
        super::hitbox::expire_trace_receipts();
    }
}

fn apply_course_changes(mode: &mut Btt, stage: i32, fighter_pass: bool, certify: impl Fn(&Hot, &mut btt::TerrainLoad) -> CourseCheck) {
    if ASKS.has_held() || mode.placement_pending() { return; }
    loop {
        let Some(mut ready) = COURSE_REPLIES.try_lock() else { return; };
        let Some(&(request, change)) = ready.front() else { return; };
        if request.stage != stage || request.epoch != course_epoch() {
            ready.pop_front();
            finish_course_request(request, false);
            continue;
        }
        if !fighter_pass && !matches!(change, CourseChange::Path(_)) { return; }

        if let CourseChange::Load(hot) = change {
            if hot.moving {
                drop(ready);
                let check = check_loaded_terrain(mode, &hot, request.epoch, &certify);
                if check == CourseCheck::Pending { return; }
                let Some(replies) = COURSE_REPLIES.try_lock() else { return; };
                ready = replies;
                // The worker can discard a stale reply while its stage rays are in flight.
                if request.epoch != course_epoch() { continue; }
                if check == CourseCheck::Reject {
                    mode.terrain_load = None;
                    notices::post(HEADER, "Could not load the target layout", 120, DEFAULT_COLOR);
                    ready.pop_front();
                    finish_course_request(request, false);
                    continue;
                }
            }
        }
        let path = request.path().filter(|(edit, origin)| origin.current()
            && mode.path_edit_matches(edit, origin.rules, origin.mask));
        if path.is_some_and(|(edit, _)| !mode.path_edit_anchor_settled(edit.slot)) { return; }

        // Keep the old layout if the writer owns the immutable revision.
        let Some(bank) = RULES.try_lock() else { return; };
        let handle = change.rules();
        let applied = bank.geometry(handle).is_some_and(|(compiled, signature, trace_keys)| {
            if request.epoch != course_epoch() || DEPARTED.load(Ordering::Acquire) { return false; }
            match change {
                CourseChange::Load(hot) => {
                    mode.terrain_load = None;
                    mode.apply_used_layout(hot);
                }
                CourseChange::Rules { handle, prior, mask } => {
                    if (mode.course_rules(), mode.allowed_path_slots()) != (prior, mask) { return false; }
                    mode.replace_course_rules(handle);
                }
                CourseChange::Path(handle) => {
                    if path.is_none() { return false; }
                    mode.apply_path_edit(handle);
                }
            }
            mode.adopt_paths(handle, compiled, signature);
            if matches!(mode.phase(), Phase::Ready | Phase::Running | Phase::Done) {
                mode.close_menu(true, false);
            }
            publish_course_rules(mode, Some(trace_keys));
            true
        });
        ready.pop_front();
        finish_course_request(request, applied);
        // Dispatch this file's accepted use/binding before another Load can replace it.
        if applied && matches!(change, CourseChange::Load(_)) { return; }
    }
}

/// Score selected contacts once per clock tick, after seeing every overlap.
unsafe fn score_attempt(
    mode: &mut Btt,
    at: usize,
    tick: bool,
    rule: u8,
    aerial: bool,
    projectiles: (&[TraceHit], bool),
    mut hit: impl FnMut(usize, [f32; 2], u64, Contact) -> Option<[f32; 2]>,
) -> u8 {
    if !mode.paths_current() || mode.pending_hot().is_some() { return 0; }
    if !matches!(mode.phase(), Phase::Ready | Phase::Running | Phase::Done) {
        return mode.pass_indexed_with_key(tick, |i, spot, key| hit(i, spot, key, Contact::Ordinary(None)));
    }

    let mut precision = PRECISION.get().and_then(Mutex::try_lock);
    let live = mode.phase() == Phase::Running;
    let restricted = with_course_definition(|course| {
        let (definition, signature) = course?;
        let restricted = !definition.required_hits().is_empty();
        if let Some(run) = precision.as_deref_mut() {
            run.prepare_attempt(mode, definition, signature);
        }
        if mode.attempt_change().is_some() || !course_snapshot_ready() { return None; }
        if live && tick && restricted {
            precision.as_deref_mut()?.gather_precision(mode, at, rule, aerial, definition, projectiles);
        }
        Some(restricted)
    }).filter(|_| course_snapshot_ready());
    // Static purple contacts are still valid while precision or the clock waits.
    if restricted.is_none() && mode.has_moving_paths() { return 0; }

    #[cfg(feature = "diag")]
    let before = precision.as_deref().map(|run| run.attempt.summary());
    let red = mode.red_mask();
    let mut wrong = 0u32;
    let mut moving_break = false;
    let epoch = crate::runtime::diag_log::btt_epoch();
    let previous: [_; btt::MAX] = core::array::from_fn(|i| mode.previous_disc(i, tick && restricted.is_some()));
    let broken = mode.pass_indexed_with_key(tick && restricted.is_some(), |i, spot, key| {
        if red >> i & 1 == 0 {
            return hit(i, spot, key, Contact::Ordinary(previous[i]));
        }
        let impact = match restricted {
            Some(false) => hit(i, spot, key, Contact::Ordinary(previous[i])),
            Some(true) if tick => {
                let run = precision.as_deref_mut()?;
                let (selected, decision) = run.frame.resolve(&mut run.attempt, i);
                if decision == Verdict::Wrong { wrong |= 1 << i; }
                selected.and_then(|(source, depth)| hit(i, spot, key, Contact::Selected(source, depth)))
            }
            _ => None,
        };
        moving_break |= impact.is_some() && Btt::is_moving_target_key(key);
        impact
    });
    if moving_break {
        use crate::model::hw_evidence::BttPath;
        crate::runtime::diag_log::btt_path(epoch, if restricted == Some(true) { BttPath::SelectedBreak } else { BttPath::AnyBreak });
    }
    #[cfg(feature = "diag")]
    if let Some(run) = precision.as_deref() {
        if Some(run.attempt.summary()) != before {
            run.log_precision("contact", mode);
        }
    }
    if let Some(run) = precision.filter(|run| run.options.flash) {
        mode.wrong_feedback(run.attempt.flash_mask(), wrong);
    }
    broken
}

/// Called only during the admitted P1 placement pass.
#[inline(never)]
unsafe fn move_cursor_live(mode: &mut Btt, at: usize, stage: i32, save_at: CourseEpoch) {
    let outline = super::egg_zone::epoch();
    mode.cursor_epoch(outline);
    let current = || save_at == save_epoch() && !DEPARTED.load(Ordering::Acquire)
        && outline == super::egg_zone::epoch();
    if !current() { return; }
    let terrain = LiveTerrain::new(at, stage);
    let snapped = mode.resolve_snap_cursor(|origin, point| {
        btt::snap_point_check(point, origin, |at, from| {
            if current() { terrain.certify_placement_point(at, from) }
            else { crate::model::btt_terrain::PointCheck::Unread }
        }) == crate::model::btt_terrain::PointCheck::Legal && current()
    });
    if !snapped { mode.resolve_cursor_move_with_rest(
        |point| terrain.cursor_origin(point).filter(|&(at, _)| {
            current() && super::btt_terrain::mapped(stage, at, at) != crate::model::btt::motion::SegmentCheck::Unread
        }),
        |from, to, resting| {
            let (to, mapped_face) = stop_trace_pen(stage, from, to).unwrap_or((to, None));
            let (at, face) = terrain.cursor_step(from, to, resting).filter(|_| current())?;
            // A native slide can redirect toward a second face in the cached
            // main body. Only the face at the published point can become rest.
            if at != to && stop_trace_pen(stage, from, at).is_some_and(|(checked, _)| checked != at) {
                return Some((from, None));
            }
            Some((at, face.or(if at == to { mapped_face } else { None })))
        },
    ); }
    if !current() {
        mode.clear_cursor_move();
        if save_at != save_epoch() || DEPARTED.load(Ordering::Acquire) { mode.discard_placements(); }
    }
}

/// Resolve held snapshots and pending targets on the admitted P1 pass.
#[inline(never)]
unsafe fn check_placements_live(mode: &mut Btt, at: usize, stage: i32, save_at: CourseEpoch) {
    let outline = super::egg_zone::epoch();
    mode.cursor_epoch(outline);
    let scope = mode.placement_scope();
    let terrain = LiveTerrain::new(at, stage);
    let current = || save_at == save_epoch() && !DEPARTED.load(Ordering::Acquire);
    let check = |point, chain_from| {
        use crate::model::btt_terrain::PointCheck;
        if !current() || outline != super::egg_zone::epoch() { return PointCheck::Unread; }
        let checked = terrain.certify_placement_point(point, chain_from);
        if current() && outline == super::egg_zone::epoch() { checked } else { PointCheck::Unread }
    };
    let mut refused_save = false;
    ASKS.resolve_held(|(epoch, ask)| {
        if *epoch != save_at || !current() {
            *ask = Ask::Discard;
            return;
        }
        // A held Save independently checks its chord-time points from axial open air.
        ask.check_save(|point| check(point, None));
        if !current() {
            *ask = Ask::Discard;
        } else {
            refused_save |= matches!(ask, Ask::Discard);
        }
    });
    if current() {
        mode.check_placements_with(scope, check);
        if refused_save { mode.refused_save(); }
    } else {
        mode.discard_placements();
    }
}

type TargetHit<'a> = dyn FnMut(usize, [f32; 2], u64, Contact, &[TraceHit]) -> Option<(u32, [f32; 2])> + 'a;

/// P1's pass (`at`: the fighter's accessor, `top` its top joint; entry 0, Ice Climbers' Nana too; the game thread), after the fighter
/// pass's reads: the stage, the layout file, the menu close, the run, the notice and the camera. `hit(spot)` says whether a live hit
/// of P1's breaks a target there (the caller's pills and rule); the number of breaks is returned (the hitlag).
///
/// # Safety
/// `at` is a live fighter's accessor.
#[inline(never)]
unsafe fn pass(actor: super::hitbox::CollisionFighter, facts: crate::model::scene::Facts, top: [f32; 3], hits: &[eggs::Hit], rule: u8, aerial: bool, hit: &mut TargetHit<'_>) -> u8 {
    let (origin, at) = (actor.origin, actor.accessor);
    let owners = published::input_owners();
    let stage = natives::stage_id();
    let editing = on() && (placing() || starting());
    let blast = if editing && stage >= 0 && !super::states::is_loading() {
        super::egg_zone::blast()
    } else {
        None
    };
    if blast.is_some() && btt::warm_placement_outline(facts, editing, owns_terrain_pass(at, stage)) {
        super::egg_zone::prepare_body(at, stage);
    }
    let capture = crate::runtime::bridge_state::PracticeCapture::in_session(Game::Btt, Some(origin));
    let Some(mut mode) = BTT.try_lock() else { return 0; };
    retire_departed_mode(&mut mode, false);
    let save_at = save_epoch();
    let on = on();
    let mut broken = 0;
    mode.cursor_epoch(super::egg_zone::epoch());
    mode.sense(blast, top[1]);
    {
        let was_placing = mode.phase() == Phase::Placing;
        if stage >= 0 && mode.enter(stage) {
            PLACING_ENTRY.store(0, Ordering::Release);
            discard_held_saves();
            super::hitbox::expire_trace_receipts();
            COURSE.cancel();
            retire_course_requests();
            if was_placing { btt_camera::interrupt_placement(); }
            STAGE.store(stage, Ordering::Release);
            READ.store(true, Ordering::Release);
        }
        if let Some((five, saved)) = read_hot_five(stage) {
            mode.adopt(five, saved);
        }
        if !on || starting() {
            mode.clear_cursor_move();
            mode.discard_placements();
            discard_held_saves();
        } else if mode.phase() == Phase::Placing && !owners.covers_strip() && !super::states::buff_hold()
            && owns_terrain_pass(at, stage)
        {
            if !super::states::is_loading() && save_at == save_epoch() && !DEPARTED.load(Ordering::Acquire) {
                super::tech::snap_scan(origin, at, stage, mode.snap_session());
                if scene::receipt() != Some(origin) {
                    return 0;
                }
            }
            if mode.placement_pending() || ASKS.has_held() {
                check_placements_live(&mut mode, at, stage, save_at);
            }
            if mode.cursor_move_pending() {
                move_cursor_live(&mut mode, at, stage, save_at);
            }
        }
        publish_path_input(&mode, false);
        let certify = |hot: &Hot, load: &mut btt::TerrainLoad| certify_loaded_terrain(at, stage, hot, load);
        if mode.pending_hot().is_some() && commit_hot_load(&mut mode, certify) {
            dispatch(&mut mode, true, save_at);
        }
        if mode.pending_hot().is_none() {
            apply_course_changes(&mut mode, stage, true, certify);
        }
        let paths_current = sync_course_geometry(&mut mode);
        let start = (paths_current && course_snapshot_ready()).then(take_start).flatten();
        if start.is_some() {
            mode.streak.restart(STREAK_RUN.load(Ordering::Acquire));
        }
        if !on && mode.phase() != Phase::Off {
            mode.close_menu(false, false);
        } else if let Some((place, entry)) = start.filter(|_| on) {
            if entry.is_none() || mode.phase() != Phase::Placing {
                mode.close_menu(true, place);
            }
            if let Some(entry) = entry {
                mode.choose_path_entry(entry);
            }
            #[cfg(feature = "diag")]
            if start == Some((false, None)) && crate::runtime::diag_reload::path_requested()
                && mode.start_path_spike([top[0] + 8.0, top[1] + 6.0])
            {
                let _ = sync_course_geometry(&mut mode);
            }
        }
        if on && mode.phase() == Phase::Placing && paths_current && course_snapshot_ready()
            && !mode.placement_pending() && !ASKS.has_held()
        {
            if let Some(entry) = take_placing_entry() { mode.choose_path_entry(entry); }
        }
        dispatch(&mut mode, true, save_at);
        if on && !super::states::buff_hold() && paths_current && course_contact_ready() {
            let tick = mode.keeper(at) && !owners.covers_strip();
            if mode.phase() == Phase::Placing && !owners.covers_strip() && owns_terrain_pass(at, stage) {
                mode.settle_path_edit(path_edit_result);
                if mode.path_draft().is_some() {
                    let terrain = LiveTerrain::new(at, stage);
                    mode.sample_path_cursor(true, |from, to| terrain.segment(from, to), &mut post_path_edit);
                }
                publish_path_input(&mode, false);
            }
            let owner = if mode.phase() == Phase::Running && !owners.covers_strip() {
                super::btt_projectiles::sample(&mut mode.streak, actor, hits.iter().any(|h| h.3 > 0.0), true, None)
            } else {
                None
            };
            let mut post_sim = [TraceHit::EMPTY; POST_SIM_HITS];
            let (projectile_n, projectile_complete) = if mode.phase() == Phase::Running {
                post_sim_attempt()
                    .and_then(|attempt| super::hitbox::take_btt_projectiles(at, attempt, &mut post_sim))
                    .map(|(n, complete, _)| (n, complete))
                    // Missing evidence only completes a pass that excludes projectiles.
                    .unwrap_or((0, !projectiles()))
            } else {
                (0, false)
            };
            let post_sim = &post_sim[..projectile_n];
            if let Some((_, body)) = owner {
                for hit in post_sim {
                    mode.streak.projectile(body, hit.object, || true);
                }
            }
            #[cfg(feature = "diag")]
            let timer = if tick { crate::runtime::diag_reload::path_timer() } else { None };
            let mut sources = [None; btt::MAX];
            broken = score_attempt(&mut mode, at, tick, rule, aerial, (post_sim, projectile_complete), |slot, spot, key, contact| {
                let scored = hit(slot, spot, key, contact, post_sim);
                #[cfg(feature = "diag")]
                crate::runtime::diag_reload::path_event(8, key, scored.map_or(spot, |(_, impact)| impact),
                    scored.map_or(u64::MAX, |(source, _)| u64::from(source)), slot as u64);
                if owner.is_some() {
                    sources[slot] = scored.map(|(source, _)| source);
                }
                scored.map(|(_, impact)| impact)
            });
            #[cfg(feature = "diag")]
            if let Some(start) = timer {
                crate::runtime::diag_reload::path_elapsed(start, 30, mode.phase() as u64, mode.layout().len() as u64);
            }
            #[cfg(feature = "diag")]
            if crate::runtime::diag_reload::path_observing() {
                for slot in 0..mode.layout().len() {
                    if let Some((frames, key)) = mode.path_slot_sample(slot) {
                        crate::runtime::diag_reload::path_event(1, key, mode.target_position(slot), u64::from(frames),
                            mode.phase() as u64 | (u64::from(tick) << 8) | (u64::from(broken) << 16) | ((slot as u64) << 24));
                    }
                }
            }
            if let Some((owner, body)) = owner {
                for source in sources.into_iter().flatten() {
                    mode.streak.hit(owner, source);
                }
                mode.streak.end(body);
            }
        }
    }
    let phase = mode.phase();
    set_phase(phase);
    if on {
        capture.submit(|| mode.practice_fields());
    }
    #[cfg(feature = "diag")]
    if let Some(text) = mode.notice() {
        // For the Eden rows: a line per change, and while Running (its clock changes every frame) every tenth, or on a break.
        if phase != Phase::Running || broken > 0 || DIAG.fetch_add(1, Ordering::Relaxed) % 10 == 0 {
            let (n, cursor) = (mode.layout().len(), mode.draw_cursor());
            diagnostic(format_args!("[Btt] phase={phase:?} n={n} cursor={cursor:?} p1={top:?} text=\"{}\"", text.as_str()));
        }
    }
    dispatch(&mut mode, false, save_at);
    drop(mode);
    #[cfg(feature = "diag")]
    if let Some(blast) = blast.filter(|_| phase == Phase::Placing) {
        super::hitbox::observe_placement_extent(stage, blast);
    }
    // Placement alone owns Fixed; Start, Off and UI/scene ownership restore the saved native mode.
    btt_camera::request(btt::BTT_PLACEMENT_OWNER, btt::wants_camera(phase, owners.covers_strip(), facts));
    broken
}

fn load_course_for_play(root: &Path, id: &str, course_stage: i32, stamp: u64, epoch: CourseEpoch) -> Result<btt::Layout, StoreError> {
    let (layout, recency) = btt::finish_layout_use(root, id, course_stage, stamp)?;
    if stage() == course_stage && course_epoch() == epoch {
        if let Some(save) = layout.start_save.as_deref() {
            crate::engine::rr_host::bind_named(root, save);
        }
    }
    note_load_order(recency);
    Ok(layout)
}

fn note_load_order(result: btt::LayoutUse) {
    if result == btt::LayoutUse::OrderUnchanged {
        notices::post(HEADER, "Loaded. The layout size limit kept its saved order", 120, DEFAULT_COLOR);
    }
}

/// Menu Load joins the writer's ordered course commands.
pub fn use_course(id: &str, stage: i32) -> Result<(), String> {
    let mut fixed = FixedPath::new();
    fixed.write_str(id).map_err(|_| format!("No layout {id}"))?;
    post_course(stage, CourseAction::Load(fixed)).then_some(())
        .ok_or_else(|| "Could not queue the target layout".to_owned())
}

fn service_course_requests(root: &Path) -> bool {
    let mut rules_changed = false;
    COURSE_REPLIES.lock().retain(|(request, _)| {
        let live = request.epoch == course_epoch();
        if !live { finish_course_request(*request, false); }
        live
    });
    let mut process = |request: CourseRequest| {
        if request.stage != stage() || request.epoch != course_epoch() {
            finish_course_request(request, false);
            return;
        }
        let change = match request.action {
            CourseCommand::Menu(CourseAction::Load(id)) => {
                let file = id.as_str();
                match btt::load_candidate(root, file, request.stage) {
                    Ok(layout) => RULES.lock().intern_layout(&layout)
                        .map(|rules| CourseChange::Load(btt::hot_layout(file, &layout, rules))),
                    Err(why) => {
                        diagnostic(format_args!("[Btt] menu layout {file:?}: {why}"));
                        notices::post(HEADER, "Could not load the target layout", 120, DEFAULT_COLOR);
                        None
                    }
                }
            }
            CourseCommand::Path(edit, origin) => {
                if origin.current() {
                    RULES.lock().revise_path(origin.rules, origin.mask, &edit).map(CourseChange::Path)
                } else {
                    None
                }
            }
            CourseCommand::Menu(CourseAction::Edit(edit)) => {
                let (current, allowed) = {
                    let ready = COURSE_REPLIES.lock();
                    match ready.back().filter(|(from, _)| (from.stage, from.epoch) == (request.stage, request.epoch)) {
                        Some((_, CourseChange::Load(hot))) => (hot.rules, u32::MAX),
                        Some((_, CourseChange::Rules { handle, mask, .. })) => (*handle, *mask),
                        Some((_, CourseChange::Path(_))) | None => active_course(),
                    }
                };
                let mut bank = RULES.lock();
                bank.get(current).cloned().and_then(|mut rules| {
                    edit.apply(&mut rules);
                    if !rules.fits_record() {
                        notices::post(HEADER, "Course rules exceed 4 KiB", 120, DEFAULT_COLOR);
                        return None;
                    }
                    let handle = bank.revise_precision(current, allowed, &rules)?;
                    (handle != current).then_some(CourseChange::Rules { handle, prior: current, mask: allowed })
                })
            }
        };
        rules_changed |= change.is_some();
        let mut ready = COURSE_REPLIES.lock();
        if let Some(change) = change.filter(|_| request.epoch == course_epoch()) {
            ready.push_back((request, change));
        } else {
            finish_course_request(request, false);
        }
    };
    COURSE_REQUESTS.drain(|menu| process(CourseRequest {
        stage: menu.stage, epoch: menu.epoch, action: CourseCommand::Menu(menu.action),
    }));
    PATH_REQUEST.drain(process);
    rules_changed
}

// Called under the existing game guard after posting its layout requests.
fn publish_course_roots(mode: &Btt) {
    let generation = COURSE_ROOT_REQUEST.load(Ordering::Acquire);
    if generation == 0 || ASKS.has_pending() { return; }
    if COURSE_ROOT_REQUEST.compare_exchange(generation, 0, Ordering::AcqRel, Ordering::Relaxed).is_err() {
        return;
    }
    let game = mode.course_rule_roots();
    let (active, _) = active_course();
    COURSE_ROOT_READY.post((generation, game, active));
}

fn request_course_roots(sweep: &mut CourseSweep) {
    let max_roots = btt::COURSE_MODE_RULE_ROOTS + 2 * HOT + CourseFence::CAPACITY + 1;
    if RULES.lock().len() <= 2 * max_roots { return; }

    // The game can adopt these replies after publishing its own roots. Pin
    // them before requesting the snapshot. The published hot five stays fixed
    // until this writer finishes or cancels the sweep on its next poll.
    let mut replies = [RuleHandle::ANY; CourseFence::CAPACITY];
    for (out, (_, change)) in replies.iter_mut().zip(COURSE_REPLIES.lock().iter()) {
        *out = change.rules();
    }
    sweep.replies = Some(replies);
    sweep.generation = sweep.generation.wrapping_add(1).max(1);
    COURSE_ROOT_REQUEST.store(sweep.generation, Ordering::Release);
}

fn reclaim_course_rules(sweep: &mut CourseSweep) {
    let Some(replies) = sweep.replies.take() else { return };
    // Let the ordinary edit/load work resume this poll even if the game
    // changed scenes or could not acknowledge in time.
    COURSE_ROOT_REQUEST.store(0, Ordering::Release);
    let mut roots = None;
    COURSE_ROOT_READY.drain(|(generation, game, active)| {
        if generation == sweep.generation { roots = Some((game, active)); }
    });
    let Some((game, active)) = roots else { return };
    RULES.lock().retain_live(|handle| {
        handle == active || game.contains(&handle) || replies.contains(&handle)
            || sweep.previous_hot.contains(&Some(handle))
            || sweep.current_hot.contains(&Some(handle))
    });
}

/// The writer thread, every poll: the game thread's asks (a Save makes a new file, a Load uses one, a Delete removes one), then,
/// when anything changed or was asked for, this stage's hot five for the game thread.
pub(super) fn service(sweep: &mut CourseSweep) {
    use btt::SaveReceipt;
    let (root, mut asked, mut saved) = (Path::new(ROOT), false, SaveReceipt::Listed);
    let mut newest_saved = None;
    ASKS.drain(|(epoch, ask)| {
        asked = true;
        let done = match ask {
            Ask::Save(stage, n, at, purple, handle, allowed, omitted)
                if !ask.save_needs_check() && epoch == save_epoch() && !DEPARTED.load(Ordering::Acquire) => {
                let course = RULES.lock().saved_course(handle, allowed, n);
                course.ok_or_else(|| StoreError::Io(std::io::Error::other("target rule handle missing"))).and_then(|(precision, paths)| {
                    btt::save_new_with_paths(root, stage, &stage_label(stage), &at[..usize::from(n)], u64::from(purple),
                        START_SAVE.load(Ordering::Acquire).then(|| crate::engine::rr_host::bound_id(root)).flatten(),
                        (precision, paths)).map(|id| {
                        newest_saved = Some(id);
                        saved = saved.after_save(omitted != 0);
                    })
                })
            }
            Ask::Save(..) | Ask::Discard => Ok(()),
            Ask::Use(stage, id, stamp) => load_course_for_play(root, id.as_str(), stage, stamp, epoch).map(|_| ()),
            Ask::Delete(id) => btt::delete(root, id.as_str()),
            Ask::Race(ticket) => { COURSE.advance(ticket); Ok(()) }
        };
        if let Err(why) = done {
            diagnostic(format_args!("[Btt] layout {ask:?} failed: {why}"));
            let message = if matches!((ask, why), (Ask::Save(..), StoreError::FileTooLarge { .. })) {
                "Layout size limit exceeded"
            } else {
                "Could not save the target layouts"
            };
            notices::post(HEADER, message, 120, DEFAULT_COLOR);
        }
    });
    reclaim_course_rules(sweep);
    let rules_changed = service_course_requests(root);
    let stage = stage();
    let rebuild = (READ.swap(false, Ordering::AcqRel) || asked) && stage != NONE;
    if rebuild {
        let (all, skipped) = btt::all(root);
        let (rows, hot) = btt::listed(&all, stage);
        publish_hot_five(&rows, hot, stage, saved, newest_saved.as_deref(), sweep);
        #[cfg(feature = "diag")]
        {
            let first = rows.first().map_or("", |r| r.1.name.as_str());
            diagnostic(format_args!("[Btt] layouts stage={stage} files={} hot={hot} skipped={skipped} saved={} first=\"{first}\"", rows.len(), saved != SaveReceipt::Listed));
        }
        #[cfg(not(feature = "diag"))]
        let _ = skipped;
    }
    if rebuild || rules_changed { request_course_roots(sweep); }
}

// Keep the five-layout snapshots off the call path that loads a saved recording.
#[inline(never)]
fn publish_hot_five(rows: &[(String, btt::Layout)], hot: usize, stage: i32, saved: btt::SaveReceipt,
    newest_saved: Option<&str>, sweep: &mut CourseSweep,
) {
    let (previous_stage, _, previous) = RESULT.read();
    let five = {
        let mut bank = RULES.lock();
        btt::five_with_rules(rows, hot, |layout| bank.intern_layout(layout))
    };
    sweep.previous_hot = sweep.current_hot;
    sweep.current_hot = five.each_ref().map(|slot| slot.as_ref().map(|entry| entry.rules));
    // A later Use or Delete can change the hot head before this publication.
    let named_save = five[0].as_ref().is_some_and(|first| newest_saved == Some(first.id.as_str()));
    let direct = if named_save { saved } else { saved.without_name() };
    let receipt = previous.publish(SEEN.load(Ordering::Acquire), previous_stage == stage, direct);
    RESULT.publish((stage, five, receipt));
}

#[derive(Clone, Copy)]
enum Contact {
    Ordinary(Option<[f32; 2]>),
    Selected(u32, f32),
}

fn post_sim_projectile_hit(
    hits: &[TraceHit], spot: [f32; 2], rule: u8, aerial: bool, deepest: bool,
    mut best: Option<(u32, f32)>,
) -> Option<(u32, f32)> {
    for hit in hits {
        if !eggs::counts(rule, aerial, hit.pill.3) { continue; }
        if let Some(depth) = eggs::depth(&hit.pill, spot) {
            if !deepest { return Some((hit.object, depth)); }
            if best.is_none_or(|(_, previous)| depth > previous) {
                best = Some((hit.object, depth));
            }
        }
    }
    best
}

static USABLE: AtomicBool = AtomicBool::new(false);
pub fn set_usable(on: bool) { USABLE.store(on, Ordering::Release); }

/// # Safety
/// Called on the game thread with a live fighter or null.
/// Break the Targets' pass (`runtime::features::btt`): Player 1's entry-0 fighters read the same pills Eggs-ercise does, while the mode
/// needs them. Idle (the mode Off, no menu open) it does nothing; with a menu open and the row Off it only keeps the stage's layouts current.
pub unsafe fn frame(fighter: usize, origin: Option<scene::Session>) -> Option<()> {
    if !USABLE.load(Ordering::Acquire) || idle() || fighter == 0 { return None; }
    let origin = origin.filter(|s| scene::receipt() == Some(*s))?;
    let facts = scene::facts();
    if crate::model::scene::scene(facts).is_none() {
        btt_camera::request(btt::BTT_PLACEMENT_OWNER, false);
        if !facts.busy {
            if let Some(mut mode) = BTT.try_lock() {
                retire_departed_mode(&mut mode, true);
                let _ = take_start();
            }
        }
        return None;
    }
    if scene::receipt() != Some(origin) { return None; }
    let entry = ((fighter + crate::model::lra_reset::FIGHTER_ENTRY_ID_FIELD) as *const i32).read();
    (entry == 0).then_some(())?;
    let actor = super::hitbox::CollisionFighter::capture(origin, natives::fighter_accessor(fighter))?;
    if !actor.collision_live() { return None; }
    let at = actor.accessor;
    let (top, hits, n, aerial, _, trails) = if on() || running() { super::hitbox::p1_read(actor, true)? } else { Default::default() };
    let rule = super::hitbox::egg_rule();
    let mut melee = false;
    let grader = super::input_display::grader_live();
    let fighter_id = actor.life.id;
    let broke = pass(actor, facts, top, &hits[..n], rule, aerial, &mut |slot, spot, key, contact, post_sim| {
        #[cfg(feature = "diag")]
        if crate::runtime::diag_reload::path_observing() {
            use crate::runtime::diag_reload::{pack_floats, path_event};
            path_event(2, key, spot, n as u64, u64::from(rule));
            for (index, h) in hits[..n].iter().enumerate() {
                path_event(3, (u64::from(fighter_id) << 32) | index as u64, [h.0[0], h.0[1]],
                    pack_floats([h.1[0], h.1[1]]), pack_floats([h.2, h.3]));
            }
        }
        let previous = match contact {
            Contact::Selected(source, depth) => {
                melee |= source == fighter_id;
                super::input_display::target_grade(depth);
                return Some((source, spot));
            }
            Contact::Ordinary(previous) => previous,
        };
        if let Some(depth) = eggs::Disc(spot, previous).deepest(rule, aerial, &hits[..n], trails) {
            melee = true;
            super::input_display::target_grade(depth);
            Some((fighter_id, spot))
        } else {
            let helper = super::lockon::hit(origin, at, slot + 1, key, rule, aerial, projectiles());
            let mut source = helper.map(|(source, _)| source);
            let depth = eggs::other_break(grader, helper.is_some(), |deepest| {
                let stock = super::btt_projectiles::hit(
                    actor,
                    spot,
                    rule,
                    aerial,
                    projectiles(),
                    if deepest { crate::model::btt::Search::Deepest } else { crate::model::btt::Search::First }, true,
                );
                let (projectile, depth) = if deepest || stock.is_none() {
                    post_sim_projectile_hit(post_sim, spot, rule, aerial, deepest, stock)
                } else {
                    stock
                }?;
                source = source.or(Some(projectile));
                Some(depth)
            })?;
            if let Some(depth) = depth {
                super::input_display::target_grade(depth);
            }
            source.map(|source| (source, helper.and_then(|(_, placed_at)| placed_at).unwrap_or(spot)))
        }
    });
    // V2.1: the fighter whose attack broke a target freezes, as on a hit.
    let frames = (broke > 0 && melee).then(scene::facts).and_then(eggs::hitlag)?;
    if scene::receipt() != Some(origin) { return None; }
    let _ = natives::set_hit_stop_frame(at, frames, false);
    Some(())
}
