use std::sync::atomic::{AtomicBool, Ordering};

use hos_lock::Mutex;

use super::tech_surfaces::{self, Found};
use super::{cpu::konst, notices, placement, practice, recorder, states};
use crate::engine::{library::Role, rr_host};
use crate::model::btt::Pad;
use crate::model::chords::{field, logical as key, Sample};
use crate::model::cpu::ids::{C, UNRESOLVED};
use crate::model::crosshair::{CpuPreview, Marks};
use crate::model::notify::{Body, DEFAULT_COLOR};
use crate::model::record_place::{
    self, Act, Answer, Commit, End, Fighter, Kept, Leave, Live, Orders, Outcome, Place, Plan, Raw, Release, Seen, Setup,
    Shared, SharedStart, Shown, Status, Sync, Watch, Who, Wizard, CHECK_FRAMES, LIVE_FRAMES, READY_FRAMES,
};
use crate::model::state::{machine::StartWait, record::{SavedState, StartState}};
use crate::model::storage::FixedPath;
use crate::model::tech::surface::MAX_LINES;
use crate::model::wizard::Kind;
use crate::runtime::{game::{self, natives}, published, scene, state_natives as state};

const NOTICE: u8 = 0x36;
/// Frames a save asked for may take to be written before the picker lets the fighters go.
const SAVE_FRAMES: u16 = 180;
/// Frames a save's picker waits for the menu to close before the request is dropped.
const OPEN_FRAMES: u8 = 120;
/// What `OPEN` asks for: Record placement, or the save the worker posted.
const OPEN_RECORD: u8 = 1;
const OPEN_SAVE: u8 = 2;
type Stage = (i32, u32);

/// A save the worker asks the picker to open on (`open_save`): the visit's ticket (given there), the save's file,
/// the macro a copy is linked to, the save's name as the notice shows it, its two halves as the wizard shows them,
/// and the macros that start from it.
pub(crate) struct SaveOpen {
    pub ticket: u32,
    pub save: String,
    pub relink: Option<String>,
    pub name: String,
    pub saved: Setup,
    pub ledge: [bool; 2],
    pub edit: Who,
    pub shared: Shared,
    pub rule: SharedStart,
}

static OPEN: scene::Request = scene::Request::new();
static PAGES: AtomicBool = AtomicBool::new(false);
static HOLDING: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static WATCHING: AtomicBool = AtomicBool::new(false);
static LOAD_ACTIVE: AtomicBool = AtomicBool::new(false);
static CLEAR: AtomicBool = AtomicBool::new(false);
static CANCEL_LOAD: AtomicBool = AtomicBool::new(false);
static WAKE: AtomicBool = AtomicBool::new(false);
static SLEEP: [placement::SleepLoan; 2] = [const { placement::SleepLoan::new() }; 2];
static INSTALLED: AtomicBool = AtomicBool::new(false);
static SHOWN: hos_lock::TripleBuffer<Shown> = hos_lock::TripleBuffer::new(Shown::IDLE);

struct Engine {
    kept: Kept,
    session: Option<Session>,
    targets: [Option<(placement::Actor, StartWait)>; 2],
    pending_wake: [Option<placement::Actor>; 2],
    shown: Shown,
    published: Shown,
    watch: Option<(Watch, bool)>,
    /// Frames the save asked for has waited for the menu to close.
    waited: u8,
    /// How the open picker's walk of the stage's floors went (`tech::floors`).
    traced: Found,
    /// The save asked for and the worker's answer to a confirmed placement. The recording worker puts both here,
    /// replaces them and drops them; a fighter frame only reads them and moves the answer's pair out, and never
    /// empties or drops either. No static is added for them.
    asked: Option<Box<SaveOpen>>,
    answer: Option<Box<Answer>>,
    /// Counts the visits to a save: each one's ticket.
    visits: u32,
}

enum Session {
    Pages {
        origin: scene::Session,
        wizard: Wizard,
        stage: Stage,
        recorded: Who,
        notice: FixedPath<224>,
        pad: Pad,
        /// Each fighter's own body at its spot (`placement::hold_at`).
        holds: [Option<CpuPreview>; 2],
        held_by: [Option<placement::Actor>; 2],
        /// The save the wizard is opened on.
        save: Option<Visit>,
    },
    Start(Start),
}

impl Session {
    fn owner(&self) -> scene::Session {
        match self {
            Self::Pages { origin, .. } => *origin,
            Self::Start(start) => start.owner,
        }
    }
}

/// A visit to a save: its ticket, the frames since its save was asked for, and whether the worker has taken it.
#[derive(Clone, Copy)]
struct Visit {
    ticket: u32,
    saving: Option<u16>,
    sent: bool,
}

/// The engine for the recording worker: tried a few times, never waited for. A fighter frame only ever tries
/// this lock too, so the worker holding it for a moment costs that frame its step at most.
fn worker_engine() -> Option<hos_lock::MutexGuard<'static, Engine>> {
    (0..96).find_map(|tries| {
        ENGINE.try_lock().or_else(|| {
            // A frame holds the engine for a part of its step: first yield, then sleep a millisecond a try.
            if tries < 64 {
                std::thread::yield_now();
            } else {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            None
        })
    })
}

/// The name of the save the visit `ticket` is on, as the worker gave it.
fn save_name(engine: &Engine, ticket: u32) -> &str {
    engine.asked.as_deref().filter(|open| open.ticket == ticket).map_or("", |open| open.name.as_str())
}

struct Start {
    owner: scene::Session,
    origin: Option<rr_host::Work>,
    sync: Sync,
    kind: StartKind,
    stage: Option<Stage>,
    orders: Orders,
    seen: [Option<Seen>; 2],
    status: [i32; 2],
    raw: [[Option<Raw>; 3]; 2],
    actors: [Option<placement::Actor>; 2],
    slept: [Option<placement::Actor>; 2],
    live_given: bool,
    idle_frames: u16,
    checked: bool,
    notice: FixedPath<224>,
}

enum StartKind {
    Record { setup: Setup, stage: Stage, recorded: Who },
    Load,
}

static ENGINE: Mutex<Engine> = Mutex::new(Engine {
    kept: Kept::new(),
    session: None,
    targets: [None; 2],
    pending_wake: [None; 2],
    shown: Shown::IDLE,
    published: Shown::IDLE,
    watch: None,
    waited: 0,
    traced: Found::More,
    asked: None,
    answer: None,
    visits: 0,
});

struct Publishing(hos_lock::MutexGuard<'static, Engine>);

impl core::ops::Deref for Publishing {
    type Target = Engine;
    fn deref(&self) -> &Engine { &self.0 }
}

impl core::ops::DerefMut for Publishing {
    fn deref_mut(&mut self) -> &mut Engine { &mut self.0 }
}

impl Drop for Publishing {
    fn drop(&mut self) { publish(&mut self.0); }
}

fn lock_engine() -> Option<Publishing> {
    ENGINE.try_lock().map(Publishing)
}

fn publish(engine: &mut Engine) {
    let mut shown = engine.shown;
    match &engine.session {
        None => shown.stage = record_place::Stage::Idle,
        Some(Session::Pages { wizard, recorded, .. }) => {
            shown.stage = record_place::Stage::Pages;
            shown.page = wizard.page;
            shown.edit = wizard.edit;
            shown.recorded = *recorded;
            shown.plans = wizard.plans();
        }
        Some(Session::Start(start)) => {
            shown.stage = record_place::Stage::Start;
            shown.recorded = match start.kind {
                StartKind::Record { recorded, .. } => recorded,
                StartKind::Load => Who::P1,
            };
            shown.plans = [*start.sync.plan(Who::P1), *start.sync.plan(Who::Cpu)];
        }
    }
    if shown != engine.published {
        SHOWN.write(shown);
        engine.published = shown;
    }
    engine.shown = shown;
}

pub fn shown() -> Shown {
    SHOWN.read().0
}

pub fn install(dependencies: bool) -> bool {
    states::set_start_states(dependencies);
    INSTALLED.store(dependencies, Ordering::Release);
    dependencies
}

pub(super) fn installed() -> bool {
    INSTALLED.load(Ordering::Acquire)
}

impl Start {
    fn new(owner: scene::Session, plans: [Plan; 2], count: u16, kind: StartKind, stage: Option<Stage>) -> Self {
        Self {
            owner,
            origin: rr_host::Work::current().filter(|work| work.session == owner),
            sync: Sync::new(plans, count),
            kind,
            stage,
            orders: Orders { acts: [Act::None; 2], live: false, count: None, end: None },
            seen: [None; 2],
            status: [UNRESOLVED; 2],
            raw: [[None; 3]; 2],
            actors: [None; 2],
            slept: [None; 2],
            live_given: false,
            idle_frames: 0,
            checked: false,
            notice: FixedPath::new(),
        }
    }
}

fn announce(up: bool) {
    published::WIZARDS.set_up(Kind::RecordPlacing, up);
}

fn stop_watch(engine: &mut Engine) {
    engine.watch = None;
    WATCHING.store(false, Ordering::Release);
}

fn clear_engine(engine: &mut Engine) {
    if CLEAR.swap(false, Ordering::AcqRel) {
        stop_watch(engine);
        engine.session = None;
        engine.targets = [None; 2];
        engine.waited = 0;
        engine.kept = Kept::new();
        CANCEL_LOAD.store(false, Ordering::Release);
        engine.pending_wake = [None; 2];
        WAKE.store(false, Ordering::Release);
    } else if let Some(Session::Start(start)) = engine.session.as_ref().filter(|session|
        matches!(session, Session::Start(Start { kind: StartKind::Record { .. }, origin, .. }) if !origin.is_some_and(rr_host::Work::live))) {
        if start.origin.is_some_and(|work| scene::PRACTICE.owns(work.session)) {
            engine.pending_wake = start.slept;
            WAKE.store(start.slept.iter().any(Option::is_some), Ordering::Release);
        }
        engine.session = None;
        HOLDING.store(false, Ordering::Release);
        ACTIVE.store(false, Ordering::Release);
        announce(false);
    } else if CANCEL_LOAD.swap(false, Ordering::AcqRel) {
        if let Some(Session::Start(Start { kind: StartKind::Load, slept, .. })) = &engine.session {
            engine.pending_wake = *slept;
            WAKE.store(slept.iter().any(Option::is_some), Ordering::Release);
            engine.session = None;
            if LOAD_ACTIVE.swap(false, Ordering::AcqRel) {
                rr_host::abort_warp();
            }
            HOLDING.store(false, Ordering::Release);
            ACTIVE.store(false, Ordering::Release);
        }
        engine.targets = [None; 2];
    }
}

/// The picker may open: none is open, and no practice game runs (that is refused).
fn may_open() -> bool {
    if ACTIVE.load(Ordering::Acquire) {
        return false;
    }
    if practice::active().is_some() {
        notices::refuse(record_place::PRACTICE_ACTIVE); // restriction: record-place-practice
        return false;
    }
    true
}

pub(super) fn open(origin: scene::Session) {
    if states::origin_live(origin) && may_open() {
        OPEN.post(&scene::PRACTICE, origin, OPEN_RECORD);
    }
}

/// Change placement: the worker asks the picker to open on a save it read, and the visit gets its ticket. The save
/// asked for before goes back to the worker here, which drops it. Worker thread.
pub(crate) fn open_save(origin: rr_host::Work, open: SaveOpen) {
    if !origin.live() || !INSTALLED.load(Ordering::Acquire) || !may_open() {
        return;
    }
    let mut open = Box::new(open);
    let Some(mut engine) = worker_engine() else { return };
    if !origin.live() { return; }
    engine.visits = engine.visits.wrapping_add(1).max(1);
    open.ticket = engine.visits;
    let old = core::mem::replace(&mut engine.asked, Some(open));
    OPEN.post(&scene::PRACTICE, origin.session, OPEN_SAVE);
    drop(engine);
    drop(old);
}

/// A placement the picker confirmed and no worker pass has taken yet, with the save's file and the macro a copy is
/// linked to. Worker thread; a pass that finds the engine in use comes back on the next.
pub(crate) fn take_commit() -> Option<(Commit, String, Option<String>)> {
    if !PAGES.load(Ordering::Acquire) {
        return None;
    }
    let mut engine = ENGINE.try_lock()?;
    let engine = &mut *engine;
    let Some(Session::Pages { wizard, stage, save: Some(visit), .. }) = &mut engine.session else { return None };
    if visit.saving.is_none() || visit.sent {
        return None;
    }
    let open = engine.asked.as_deref().filter(|open| open.ticket == visit.ticket)?;
    visit.sent = true;
    Some((wizard.commit(visit.ticket, stage.0), open.save.clone(), open.relink.clone()))
}

/// The worker's answer for the visit `ticket`: the pair it wrote, to load once, or `None` when the save could not
/// be written. The picker takes it only while that visit still waits. The answer before it is dropped here.
/// False when the engine could not be had: the visit then ends by its own wait. Worker thread.
pub(crate) fn post_placed(ticket: u32, pair: Option<[SavedState; 2]>) -> bool {
    let answer = Some(Box::new(Answer { ticket, pair }));
    let Some(mut engine) = worker_engine() else { return false };
    let old = core::mem::replace(&mut engine.answer, answer);
    drop(engine);
    drop(old);
    true
}

pub fn wizard_active() -> bool {
    PAGES.load(Ordering::Acquire) || HOLDING.load(Ordering::Acquire)
}

pub(super) fn placement_active() -> bool {
    PAGES.load(Ordering::Acquire) && !published::input_owners().covers_strip()
}

pub(super) fn holding() -> bool {
    HOLDING.load(Ordering::Acquire)
}

fn post_text(old: &mut FixedPath<224>, header: &'static str, text: FixedPath<224>) {
    if old.as_str() != text.as_str() {
        notices::upsert(NOTICE, header, text.as_str(), u16::MAX, DEFAULT_COLOR);
        *old = text;
    }
}

unsafe fn actor_live(actor: placement::Actor, role: usize) -> bool {
    if !states::origin_live(actor.origin) { return false; }
    let current = if role == 0 {
        natives::module_accessor(0)
    } else {
        recorder::cpu_body().map(|body| body.accessor)
    };
    current == Some(actor.accessor) && actor.live()
}

unsafe fn wake(slept: [Option<placement::Actor>; 2]) {
    for (role, actor) in slept.into_iter().enumerate() {
        if let Some(actor) = actor.filter(|&actor| actor_live(actor, role)) {
            SLEEP[role].set_placement_sleep(actor, false, &|| actor_live(actor, role));
        }
    }
}

unsafe fn leave(origin: scene::Session, engine: &mut Engine, how: Leave) {
    if !states::origin_live(origin) || engine.session.as_ref().is_some_and(|session| session.owner() != origin) { return; }
    if let Some(session) = engine.session.take() {
        match session {
            Session::Pages { holds, held_by, .. } => {
                super::btt_camera::interrupt_placement();
                let_go(holds, held_by, how);
            }
            Session::Start(start) => {
                wake(start.slept);
                if !states::origin_live(origin) { return; }
                if matches!(start.kind, StartKind::Load) {
                    rr_host::abort_warp();
                    states::finish_start();
                }
            }
        }
    }
    if !states::origin_live(origin) { return; }
    engine.targets = [None; 2];
    engine.waited = 0;
    OPEN.clear_for(origin);
    PAGES.store(false, Ordering::Release);
    HOLDING.store(false, Ordering::Release);
    ACTIVE.store(false, Ordering::Release);
    LOAD_ACTIVE.store(false, Ordering::Release);
    notices::clear(NOTICE);
    announce(false);
}

/// The picker lets go of the bodies it held (`record_place::release`). A body that is still the one it took is
/// woken, and after a cancel put back where it stood, unless a save state is loading. Any other body is left alone.
unsafe fn let_go(holds: [Option<CpuPreview>; 2], held_by: [Option<placement::Actor>; 2], how: Leave) {
    let loading = states::is_loading();
    for (role, (hold, actor)) in holds.into_iter().zip(held_by).enumerate() {
        let (Some(hold), Some(actor)) = (hold, actor) else { continue };
        let live = || actor_live(actor, role);
        let release = record_place::release(how, actor.object == hold.body() && live(), loading);
        if release != Release::Nothing && hold.asleep && live() {
            SLEEP[role].set_placement_sleep(actor, false, &|| actor_live(actor, role));
        }
        if release == Release::PutBack {
            placement::restore_for(actor.accessor, hold.origin(), &live);
        }
    }
}

unsafe fn end(engine: &mut Engine, start: Start, outcome: End) {
    if !states::origin_live(start.owner) { return; }
    engine.shown.ends += 1;
    engine.shown.end = Some((matches!(start.kind, StartKind::Record { .. }), outcome, start.live_given));
    engine.shown.frames = start.raw;
    if outcome == End::Started && start.live_given {
        engine.watch = Some((Watch::new(), matches!(start.kind, StartKind::Record { .. })));
        WATCHING.store(true, Ordering::Release);
    }
    let states = [start.sync.plan(Who::P1).state, start.sync.plan(Who::Cpu).state];
    let kind = match &start.kind {
        StartKind::Record { .. } => "record",
        StartKind::Load => "load",
    };
    let (result, who) = match outcome {
        End::Started => ("started", "-"),
        End::Refused(Who::P1) => ("refused", "p1"),
        End::Refused(Who::Cpu) => ("refused", "cpu"),
    };
    crate::runtime::diag_log::diagnostic(format_args!(
        "[TrainingRooms] record_place kind={kind} end={result} who={who} p1={} cpu={} p1_status={} cpu_status={}",
        states[0].key(), states[1].key(), start.status[0], start.status[1]
    ));
    wake(start.slept);
    if !states::origin_live(start.owner) { return; }
    notices::clear(NOTICE);
    match outcome {
        End::Started => match start.kind {
            StartKind::Record { setup, stage, .. } => engine.kept.put(stage, setup),
            StartKind::Load => states::finish_start(),
        },
        End::Refused(who) => {
            let mut text = FixedPath::<224>::new();
            match start.kind {
                StartKind::Record { .. } => {
                    let _ = record_place::write_refusal(true, who, states[who.index()], &mut text);
                    notices::post_body("Input Recording", Body::copied(text.as_str()), 120, DEFAULT_COLOR); // restriction: record-place-start
                }
                StartKind::Load => {
                    rr_host::abort_warp();
                    let _ = record_place::write_refusal(false, who, states[who.index()], &mut text);
                    notices::post_body("Input Recording", Body::copied(text.as_str()), 120, DEFAULT_COLOR); // restriction: record-place-load
                    states::finish_start();
                }
            }
        }
    }
    engine.targets = [None; 2];
    PAGES.store(false, Ordering::Release);
    HOLDING.store(false, Ordering::Release);
    ACTIVE.store(false, Ordering::Release);
    LOAD_ACTIVE.store(false, Ordering::Release);
    announce(false);
}

unsafe fn give_live(start: &Start) {
    let owner_live = || states::origin_live(start.owner);
    if !owner_live() { return; }
    match &start.kind {
        StartKind::Record { recorded, .. } => {
            let Some(ticket) = start.origin.and_then(rr_host::CaptureStart::issue) else { return; };
            let work_live = || ticket.capture_start_live() && owner_live();
            if !work_live() { return; }
            let mut poses = [rr_host::live_pose(0), rr_host::live_pose(1)];
            if !work_live() { return; }
            for who in [Who::P1, Who::Cpu] {
                let plan = start.sync.plan(who);
                let pose = &mut poses[who.index()];
                pose.situation_kind = konst(match plan.place {
                    Place::OnStage => C::SituationGround,
                    Place::OffStage => C::SituationAir,
                });
                pose.x = plan.at[0];
                pose.y = plan.at[1];
                pose.percent = plan.percent.unwrap_or(pose.percent);
                pose.start_state = plan.state;
            }
            let pose = rr_host::RecordStart { poses, speeds: [(0.0, 0.0); 2] };
            if !super::recording_host::placed_record_start(ticket, pose) || !work_live() { return; }
            rr_host::set_record_role(if *recorded == Who::Cpu { Role::Cpu } else { Role::Player });
            if !work_live() { return; }
            rr_host::on_chords(true, false, false);
            if !work_live() { return; }
            rr_host::cpu_role_begin_placed_for(start.owner);
            notices::clear(NOTICE);
            announce(false);
        }
        StartKind::Load => rr_host::start_gate(false),
    }
}

pub unsafe fn poll(origin: scene::Session, controller: usize, sample: Sample, block: bool) -> bool {
    if !INSTALLED.load(Ordering::Acquire) || !states::origin_live(origin) { return false; }
    if !ACTIVE.load(Ordering::Acquire) {
        return false;
    }
    let Some(mut engine) = lock_engine() else {
        return HOLDING.load(Ordering::Acquire) || PAGES.load(Ordering::Acquire) && !block;
    };
    if !states::origin_live(origin) { return false; }
    clear_engine(&mut engine);
    let Some(session) = engine.session.take() else { return false };
    if session.owner() != origin {
        engine.session = Some(session);
        return false;
    }
    match session {
        Session::Pages { origin, wizard, stage, recorded, notice, mut pad, holds, held_by, save } => {
            if !block {
                pad.pressed |= sample.pressed;
                pad.held = sample.held;
                pad.stick = [0, 1].map(|i| ((controller + field::STICKS[i]) as *const f32).read_volatile());
            }
            engine.session = Some(Session::Pages { origin, wizard, stage, recorded, notice, pad, holds, held_by, save });
            !block
        }
        Session::Start(mut start) => {
            if !block && !start.live_given && matches!(start.kind, StartKind::Record { .. })
                && sample.pressed & (1u16 << key::B) != 0
            {
                engine.session = Some(Session::Start(start));
                leave(origin, &mut engine, Leave::Other);
                return true;
            }
            let ready = matches!(start.kind, StartKind::Record { .. }) || rr_host::start_ready();
            start.orders = start.sync.tick(std::mem::take(&mut start.seen), ready);
            start.idle_frames = 0;
            if let (Some(count), StartKind::Record { .. }) = (start.orders.count, &start.kind) {
                let mut text = FixedPath::<224>::new();
                let _ = record_place::write_ready(count, &mut text);
                post_text(&mut start.notice, "Recording", text);
            }
            if start.orders.live {
                HOLDING.store(false, Ordering::Release);
                start.live_given = true;
                give_live(&start);
            }
            if let Some(outcome) = start.orders.end {
                let hide = !start.live_given;
                end(&mut engine, start, outcome);
                return hide;
            }
            let hide = !start.live_given;
            engine.session = Some(Session::Start(start));
            hide
        }
    }
}

unsafe fn stage() -> Option<Stage> {
    if !INSTALLED.load(Ordering::Acquire) { return None; }
    let id = natives::stage_id();
    Some((id, natives::stage_form(id)?))
}

fn fit([x, y]: [f32; 2], [left, right, top, bottom]: [f32; 4]) -> Option<[f32; 2]> {
    (x.is_finite() && y.is_finite() && left <= right && bottom <= top)
        .then(|| [x.clamp(left, right), y.clamp(bottom, top)])
}

fn granted(standby: i32) -> bool {
    if !INSTALLED.load(Ordering::Acquire) { return false; }
    use crate::model::{sites_pkg2 as s2, sites_pkg3 as s3, sites_pkg4 as s4};
    let constants = [
        C::StatusWait, C::StatusFall, C::StatusDamageFall, C::StatusFallSpecial,
        C::StatusTreadDamageAir, C::StatusDown, C::StatusSlip, C::StatusDead,
        C::StatusRebirth, C::SituationGround, C::SituationAir, C::FlagDownUp,
        C::WorkIntJumpCount,
    ];
    standby != UNRESOLVED && constants.into_iter().all(|id| konst(id) != UNRESOLVED)
        && [
            s3::STATE_CLEAR_SPEED_ALL_OFFSET, s3::STATE_INIT_POS_OFFSET, s3::STATE_SET_POS_OFFSET,
            s3::STATE_SET_LR_OFFSET, s3::STATE_SET_SITUATION_KIND_OFFSET, s3::STATE_STATUS_REQUEST_OFFSET,
            s3::STATE_SET_SLEEP_OFFSET, s3::STATE_HEAL_OFFSET, s3::STATE_ADD_DAMAGE_OFFSET,
            s4::WORK_SET_INT_OFFSET, s4::POSTURE_LR_OFFSET, s2::STATUS_KIND_OFFSET,
            s2::SITUATION_KIND_OFFSET, s2::POS_X_OFFSET, s2::POS_Y_OFFSET, s2::DAMAGE_OF_OFFSET,
            s2::WORK_IS_FLAG_OFFSET, s2::WORK_SET_FLAG_OFFSET, s2::MOTION_FRAME_OFFSET,
            s2::CHANGE_STATUS_FORCE_OFFSET, s2::MOTION_KIND_OFFSET, s2::MOTION_CHANGE_HOOK_OFFSET,
        ].into_iter().all(game::granted)
}

struct DownAccess(placement::Actor, usize);

impl record_place::DownBody for DownAccess {
    fn force_down(&mut self) {
        unsafe {
            if actor_live(self.0, self.1) {
                natives::change_status_force(self.0.accessor, konst(C::StatusDown), false);
            }
        }
    }

    fn face(&self) -> Option<(bool, u64)> {
        unsafe {
            let body = self.0.accessor;
            let live = || actor_live(self.0, self.1);
            if !live() || natives::status_kind(body) != konst(C::StatusDown) || !live() { return None; }
            let up = natives::is_flag(body, konst(C::FlagDownUp));
            live().then(|| (up, natives::motion_kind(body)))
        }
    }

    fn set_face(&mut self, up: bool, motion: u64) {
        unsafe {
            if !actor_live(self.0, self.1) { return; }
            natives::set_flag(self.0.accessor, up, konst(C::FlagDownUp));
            if !actor_live(self.0, self.1) { return; }
            natives::change_motion(self.0.accessor, motion, 0.0, 1.0, true);
        }
    }
}

unsafe fn act(actor: placement::Actor, role: usize, plan: Plan, action: Act, slept: &mut Option<placement::Actor>) -> bool {
    let live = || actor_live(actor, role);
    if !live() { return false; }
    let body = actor.accessor;
    let sleep = |asleep| SLEEP[role].set_placement_sleep(actor, asleep, &live);
    let lr = natives::lr(body);
    match action {
        Act::None => {}
        Act::Write => {
            let damage = natives::damage(body, 0);
            if plan.percent.is_some() && !damage.is_finite() {
                return false;
            }
            match plan.place {
                Place::OnStage => placement::stand_for(body, plan.at, lr, &live),
                Place::OffStage => {
                    placement::lift_for(body, plan.at, lr, &live);
                    if !live() { return false; }
                    natives::set_int(body, 1, konst(C::WorkIntJumpCount));
                    placement::fall_for(body, &live);
                }
            }
            if let Some(percent) = plan.percent {
                if !live() { return false; }
                state::heal(body, -damage);
                if !live() { return false; }
                state::add_damage(body, percent);
            }
        }
        Act::Hold => {
            if !placement::hold_for(body, plan.at, &live, &sleep) { return false; }
            *slept = Some(actor);
        }
        Act::Request => {
            match plan.place {
                Place::OnStage => {
                    if plan.state == StartState::Standard {
                        placement::stand_for(body, plan.at, lr, &live);
                    } else {
                        placement::ground_for(body, plan.at, lr, &live);
                    }
                }
                Place::OffStage => {
                    placement::lift_for(body, plan.at, lr, &live);
                    if !sleep(false) { return false; }
                    *slept = None;
                }
            }
            match plan.state {
                StartState::Standard => {}
                StartState::MissedTechUp | StartState::MissedTechDown => {
                    record_place::enter_down(&mut DownAccess(actor, role), record_place::down_face(plan.state).unwrap());
                }
                _ if live() => natives::change_status_force(body, konst(record_place::first_status(plan.state, plan.place)), false),
                _ => return false,
            }
        }
    }
    live()
}

unsafe fn read_raw(accessor: usize) -> Raw {
    Raw {
        status: natives::status_kind(accessor),
        situation: natives::situation_kind(accessor),
        at: [natives::pos_x(accessor), natives::pos_y(accessor)],
        damage: natives::damage(accessor, 0),
        lr: natives::lr(accessor),
        motion_frame: natives::motion_frame(accessor),
        face_up: natives::is_flag(accessor, konst(C::FlagDownUp)),
        motion: natives::motion_kind(accessor),
    }
}

/// The clip editor's scrub hold (`scrub_hold`) for a role's own body, behind this picker's rows: it places bodies
/// with the same natives. Nothing is read while no editor is open.
unsafe fn scrub(origin: scene::Session, fighter: usize) {
    if fighter == 0 || !crate::engine::macro_ui::scrub_track::SLOT.live() { return; }
    use crate::runtime::lobby::training::practice;
    if !practice::enabled() || !practice::owned() { return; }
    let accessor = natives::fighter_accessor(fighter);
    let slot = if natives::module_accessor(0) == Some(accessor) {
        0
    } else if recorder::cpu_body().is_some_and(|body| body.fighter == fighter) {
        1
    } else {
        return;
    };
    super::scrub_hold::frame(origin, slot, accessor);
}

pub unsafe fn frame(fighter: usize, origin: Option<scene::Session>) {
    if !INSTALLED.load(Ordering::Acquire) { return; }
    let Some(origin) = origin.filter(|&owner| states::origin_live(owner)) else { return; };
    scrub(origin, fighter);
    if !states::origin_live(origin) { return; }
    if fighter == 0 || OPEN.peek(&scene::PRACTICE).is_none() && !ACTIVE.load(Ordering::Acquire)
        && !CANCEL_LOAD.load(Ordering::Acquire) && !WATCHING.load(Ordering::Acquire)
        && !WAKE.load(Ordering::Acquire) {
        return;
    }
    let Some(p1) = natives::module_accessor(0) else { return };
    let accessor = natives::fighter_accessor(fighter);
    let cpu = recorder::cpu_body();
    let who = if accessor == p1 {
        Who::P1
    } else if cpu.is_some_and(|body| body.fighter == fighter) {
        Who::Cpu
    } else {
        return;
    };
    let Some(actor) = placement::Actor::from_live_accessor(origin, accessor) else { return; };
    let standby = if ACTIVE.load(Ordering::Acquire) && !PAGES.load(Ordering::Acquire) {
        states::standby_status()
    } else {
        UNRESOLVED
    };
    let Some(mut engine) = lock_engine() else { return };
    if !actor_live(actor, who.index()) { return; }
    clear_engine(&mut engine);
    if engine.session.as_ref().is_some_and(|session| session.owner() != origin) { return; }
    if let Some(Session::Pages { holds, held_by, .. }) = &engine.session {
        let active = [Some(natives::battle_object_id(p1)), cpu.map(|b| natives::battle_object_id(b.accessor))];
        if !record_place::page_bodies_present(holds, active)
            || held_by[who.index()].is_some_and(|held| held != actor)
        {
            leave(origin, &mut engine, Leave::Other);
            return;
        }
    }
    if who == Who::P1 {
        if WAKE.swap(false, Ordering::AcqRel) {
            wake(std::mem::take(&mut engine.pending_wake));
        }
        if !actor_live(actor, who.index()) { return; }
        let leaving = engine.session.as_ref().is_some_and(|session| {
            let (before_live, record, old_stage) = match session {
                Session::Pages { stage, .. } => (true, true, Some(*stage)),
                Session::Start(start) => (!start.live_given, matches!(start.kind, StartKind::Record { .. }), start.stage),
            };
            before_live && (scene::current().is_none()
                || published::HOT_SWAP_IN_PROGRESS.load(Ordering::Acquire)
                || record && (published::input_owners().covers_strip() || states::is_loading())
                || stage() != old_stage || cpu.is_none() || practice::active().is_some())
        });
        if leaving {
            leave(origin, &mut engine, Leave::Other);
            return;
        }
        let asked = OPEN.take_for(&scene::PRACTICE, origin).unwrap_or(0);
        if asked != 0 && engine.session.is_none() && actor_live(actor, who.index()) {
            let covered = published::input_owners().covers_strip() || states::is_loading();
            if asked == OPEN_SAVE && covered {
                // The menu that asked is still closing: the save waits for it, for a moment.
                engine.waited += 1;
                if engine.waited < OPEN_FRAMES {
                    OPEN.post_if_empty(&scene::PRACTICE, origin, OPEN_SAVE);
                } else {
                    engine.waited = 0;
                }
            } else if let (Some(cpu), Some(stage), Some(camera)) = (cpu, stage(), natives::camera_limit_range()) {
                engine.waited = 0;
                let blast = tech_surfaces::training_blast_bounds();
                let reach = |place| record_place::reach(place, camera, blast);
                // The save asked for is read where the worker put it. A Record start does not look at it.
                let open = engine.asked.as_deref().filter(|_| asked == OPEN_SAVE)
                    .map(|open| (open.ticket, open.saved, open.ledge, open.edit, open.shared, open.rule));
                let opened = match open {
                    Some((ticket, saved, ledge, edit, shared, rule)) => {
                        // A save's spots are shown fitted to this stage; the file keeps its own until one is edited.
                        let fitted = saved.map(|fighter| fit(fighter.at, reach(fighter.place)).map(|at| Fighter { at, ..fighter }));
                        let visit = Visit { ticket, saving: None, sent: false };
                        match fitted {
                            [Some(first), Some(second)] => {
                                Some((Wizard::for_save([first, second], ledge, edit).sharing(shared, rule), Some(visit)))
                            }
                            _ => None,
                        }
                    }
                    None if asked == OPEN_SAVE => None,
                    None => {
                        let live = [p1, cpu.accessor].map(|body| {
                            let at = [natives::pos_x(body), natives::pos_y(body)];
                            (at, natives::damage(body, 0), placement::floor_under(body, at, true))
                        });
                        record_place::defaults(live, |at| fit(at, reach(Place::OffStage)))
                            .map(|defaults| (Wizard::new(defaults, engine.kept.get(stage)), None))
                    }
                };
                if let Some((mut wizard, save)) = opened {
                    let [left, right, top, _] = camera;
                    wizard.set_home(placement::floor_under(p1, [left.midpoint(right), top], false));
                    let recorded = if rr_host::record_role() == Role::Cpu { Who::Cpu } else { Who::P1 };
                    if !actor_live(actor, who.index()) { return; }
                    stop_watch(&mut engine);
                    engine.traced = Found::More;
                    engine.session = Some(Session::Pages {
                        origin, wizard, stage, recorded, notice: FixedPath::new(), pad: Pad::default(), holds: [None; 2],
                        held_by: [None; 2], save,
                    });
                    ACTIVE.store(true, Ordering::Release);
                    PAGES.store(true, Ordering::Release);
                    announce(true);
                }
            }
        }
    }
    let sample = engine.watch.as_mut().and_then(|(watch, record)| watch.step(who).map(|i| (i, *record)));
    if let Some((i, record)) = sample {
        let tick = if record { rr_host::captured_frames() } else { rr_host::played_frames() };
        engine.shown.live[who.index()][i] = Some(Live { frames: LIVE_FRAMES[i], tick, raw: read_raw(accessor) });
    }
    if engine.watch.as_ref().is_some_and(|(watch, _)| watch.done()) {
        stop_watch(&mut engine);
    }
    let Some(session) = engine.session.take() else { return };
    match session {
        Session::Pages { origin, mut wizard, stage, recorded, mut notice, mut pad, mut holds, mut held_by, mut save } => {
            if who == Who::P1 {
                let camera = natives::camera_limit_range();
                let saving = match &mut save {
                    Some(Visit { ticket, saving: Some(frames), .. }) => {
                        *frames = frames.saturating_add(1);
                        Some((*ticket, *frames > SAVE_FRAMES))
                    }
                    _ => None,
                };
                if let Some((ticket, late)) = saving {
                    // The save is with the worker: both fighters wait at their spots for its answer. An answer
                    // for another visit is given back unread; one that comes after this visit ended is never taken.
                    pad.pressed = 0;
                    if !actor_live(actor, who.index()) {
                        engine.session = Some(Session::Pages { origin, wizard, stage, recorded, notice, pad, holds, held_by, save });
                        leave(origin, &mut engine, Leave::Other);
                        return;
                    }
                    let answer = record_place::take_answer(&mut engine.answer, ticket);
                    if answer.is_some() || late {
                        engine.session = Some(Session::Pages { origin, wizard, stage, recorded, notice, pad, holds, held_by, save });
                        match answer {
                            Some(Some(pair)) => {
                                // Written: the picker lets go and its pair loads once, as a named save's does.
                                leave(origin, &mut engine, Leave::Other);
                                drop(engine);
                                states::begin_placed(origin, pair);
                            }
                            Some(None) => {
                                // Not written: both fighters go back, as for B, and the notice says so.
                                let mut text = FixedPath::<224>::new();
                                let _ = record_place::write_not_saved(save_name(&engine, ticket), &mut text);
                                leave(origin, &mut engine, Leave::Cancel);
                                notices::post_body("Input Recording", Body::copied(text.as_str()), 120, DEFAULT_COLOR); // restriction: place-save-write
                            }
                            None => leave(origin, &mut engine, Leave::Other),
                        }
                        return;
                    }
                } else {
                    let edited = wizard.setup[wizard.edit.index()];
                    let blast = tech_surfaces::training_blast_bounds();
                    // The stage's traced floors, from the one outline Tech practice traces. Until it is traced, and
                    // on a frame it is in use, the fighter stands on the floor under a free crosshair.
                    let mut floors = [[[0.0; 2]; 2]; MAX_LINES];
                    let count = camera
                        .and_then(|camera| super::tech::floors(origin, p1, stage, camera, &mut engine.traced, &mut floors))
                        .unwrap_or(0);
                    if !actor_live(actor, who.index()) {
                        engine.session = Some(Session::Pages { origin, wizard, stage, recorded, notice, pad, holds, held_by, save });
                        leave(origin, &mut engine, Leave::Other);
                        return;
                    }
                    let outcome = wizard.step_on(&pad,
                        |at| camera.and_then(|camera| fit(at, record_place::reach(edited.place, camera, blast))),
                        |at| placement::floor_under(p1, at, true),
                        |at| blast.and_then(|blast| {
                            let mut stage = super::stage_geometry::RayProbe::new(p1)?;
                            record_place::off_stage_spot(&mut stage, blast, at)
                        }), &floors[..count]);
                    pad.pressed = 0;
                    match outcome {
                        Outcome::Closed => {
                            engine.session = Some(Session::Pages { origin, wizard, stage, recorded, notice, pad, holds, held_by, save });
                            leave(origin, &mut engine, Leave::Cancel);
                            return;
                        }
                        Outcome::Start => match &mut save {
                            Some(visit) => {
                                // A save: the worker takes the placement on its next pass, writes the file and
                                // answers.
                                (visit.saving, visit.sent) = (Some(0), false);
                                crate::runtime::ui::worker::wake();
                            }
                            None => {
                                // A Record start places both fighters itself: a body held asleep is woken for it.
                                let_go(holds, held_by, Leave::Other);
                                if !actor_live(actor, who.index()) {
                                    leave(origin, &mut engine, Leave::Other);
                                    return;
                                }
                                let setup = wizard.setup;
                                let start = Start::new(origin, wizard.plans(), READY_FRAMES,
                                    StartKind::Record { setup, stage, recorded }, Some(stage));
                                stop_watch(&mut engine);
                                engine.shown.live = [[None; 2]; 2];
                                PAGES.store(false, Ordering::Release);
                                HOLDING.store(true, Ordering::Release);
                                engine.session = Some(Session::Start(start));
                                return;
                            }
                        },
                        Outcome::Open => {
                            let mut text = FixedPath::<224>::new();
                            let (header, name) = match &save {
                                Some(visit) => ("Change placement", save_name(&engine, visit.ticket)),
                                None => ("Recording", ""),
                            };
                            // The card reserves space for the readbacks and controls before fitting the save name.
                            let bodies = holds.map(|hold| hold.and_then(|hold| hold.displaced).map(|moved| moved.at));
                            if wizard.write_text_at(recorded, name, bodies, &mut text).is_err() {
                                text = FixedPath::new();
                                let _ = wizard.write_text(recorded, name, &mut text);
                            }
                            post_text(&mut notice, header, text);
                        }
                    }
                }
            }
            // The fighter's own body stands on its floor point, or is held at its spot in the air.
            let fighter = wizard.setup[who.index()];
            if !actor_live(actor, who.index()) {
                engine.session = Some(Session::Pages { origin, wizard, stage, recorded, notice, pad, holds, held_by, save });
                leave(origin, &mut engine, Leave::Other);
                return;
            }
            held_by[who.index()] = Some(actor);
            let live = || actor_live(actor, who.index());
            let sleep = |asleep| SLEEP[who.index()].set_placement_sleep(actor, asleep, &live);
            placement::hold_at(&mut holds[who.index()], accessor, actor.object, fighter.at,
                fighter.place == Place::OnStage, &live, &sleep);
            if holds[who.index()].is_none() { held_by[who.index()] = None; }
            if !actor_live(actor, who.index()) {
                engine.session = Some(Session::Pages { origin, wizard, stage, recorded, notice, pad, holds, held_by, save });
                leave(origin, &mut engine, Leave::Other);
                return;
            }
            // The crosshair carried the body into the ground and the game landed it: it leaves the ground again
            // as soon as its spot is free air.
            if let Some(hold) = holds[who.index()].as_mut().filter(|hold| hold.displaced.is_some_and(|moved| moved.landed)) {
                let floor = placement::floor_under(accessor, fighter.at, true).map(|floor| floor[1]);
                if record_place::leaves_ground(placement::free_at(accessor, fighter.at), fighter.at[1], floor) {
                    hold.lift_again();
                }
            }
            engine.session = Some(Session::Pages { origin, wizard, stage, recorded, notice, pad, holds, held_by, save });
            super::hitbox::publish_setup(origin, || sampled_marks(&engine).map(super::hitbox::SampledSetup::Record));
        }
        Session::Start(mut start) => {
            if who == Who::P1 {
                start.idle_frames = start.idle_frames.saturating_add(1);
                if start.idle_frames > CHECK_FRAMES {
                    end(&mut engine, start, End::Refused(Who::P1));
                    return;
                }
            }
            if !start.checked {
                if !granted(standby) {
                    end(&mut engine, start, End::Refused(Who::P1));
                    return;
                }
                start.checked = true;
            }
            let i = who.index();
            if start.actors[i].is_some_and(|previous| previous != actor) {
                end(&mut engine, start, End::Refused(who));
                return;
            }
            start.actors[i] = Some(actor);
            let before_status = natives::status_kind(accessor);
            let usable = ![konst(C::StatusDead), konst(C::StatusRebirth), standby].contains(&before_status);
            let plan = *start.sync.plan(who);
            let action = start.orders.acts[i];
            if usable && !act(actor, i, plan, action, &mut start.slept[i]) {
                if !states::origin_live(origin) { return; }
                end(&mut engine, start, End::Refused(who));
                return;
            }
            let requested = usable && action == Act::Request;
            if requested {
                start.orders.acts[i] = Act::None;
            }
            if !actor_live(actor, i) {
                end(&mut engine, start, End::Refused(who));
                return;
            }
            let raw = read_raw(accessor);
            if !actor_live(actor, i) {
                end(&mut engine, start, End::Refused(who));
                return;
            }
            let raw_status = raw.status;
            let situation = raw.situation;
            let standard = konst(record_place::first_status(StartState::Standard, plan.place));
            let expected = konst(record_place::first_status(plan.state, plan.place));
            let status = if raw_status == standard {
                Status::Standard
            } else if plan.state != StartState::Standard && raw_status == expected {
                Status::State
            } else {
                Status::Other
            };
            start.status[i] = raw_status;
            start.raw[i].rotate_left(1);
            start.raw[i][2] = Some(raw);
            start.seen[i] = Some(Seen {
                usable,
                requested,
                status,
                grounded: if situation == konst(C::SituationGround) { Some(true) }
                    else if situation == konst(C::SituationAir) { Some(false) } else { None },
                face_up: raw.face_up,
                motion: raw.motion,
                at: raw.at,
                damage: raw.damage,
            });
            engine.session = Some(Session::Start(start));
        }
    }
}

pub fn look(active: bool) -> Marks {
    (active && PAGES.load(Ordering::Acquire)).then(|| ENGINE.try_lock().and_then(|e| sampled_marks(&e))).flatten()
        .unwrap_or(Marks { looks: [None; crate::model::btt::LOOKS], pointer: None })
}

fn sampled_marks(engine: &Engine) -> Option<Marks> {
    match &engine.session {
        Some(Session::Pages { wizard, holds, .. }) => {
            // A fighter whose own body is at its spot gets no mark. The game shows an out-of-view body in its
            // magnifier; without the game HUD the magnifier is hidden too, so the border pointer stays.
            let held = [holds[0].is_some(), holds[1].is_some()];
            Some(wizard.marks(held).shown(held[wizard.edit.index()] && published::hud()))
        }
        _ => None,
    }
}

pub(super) fn load_target(actor: placement::Actor, role: usize, target: StartWait) {
    if !INSTALLED.load(Ordering::Acquire) { return; }
    let origin = actor.origin;
    if !states::origin_live(origin) { return; }
    if role >= 2 {
        return;
    }
    let Some(mut engine) = lock_engine() else { return };
    if !states::origin_live(origin) { return; }
    clear_engine(&mut engine);
    if matches!(engine.session, Some(Session::Pages { .. } | Session::Start(Start { kind: StartKind::Record { .. }, .. }))) {
        // A load places the fighters itself: the picker only wakes the bodies it held.
        unsafe { leave(origin, &mut engine, Leave::Other) };
    }
    if engine.session.is_some() || !states::origin_live(origin) {
        return;
    }
    if !unsafe { actor_live(actor, role) } { return; }
    engine.targets[role] = Some((actor, target));
    let [Some((p1_actor, p1)), Some((cpu_actor, cpu))] = engine.targets else { return };
    if p1_actor.origin != origin || cpu_actor.origin != origin { return; }
    let pair_live = || unsafe { actor_live(p1_actor, 0) && actor_live(cpu_actor, 1) };
    if !pair_live() { return; }
    let plans = [p1, cpu].map(|target| Plan {
        place: if target.grounded { Place::OnStage } else { Place::OffStage },
        at: [target.x, target.y],
        state: target.state,
        percent: None,
    });
    let current_stage = unsafe { stage() };
    if !pair_live() { return; }
    engine.targets = [None; 2];
    stop_watch(&mut engine);
    engine.shown.live = [[None; 2]; 2];
    let mut start = Start::new(origin, plans, 0, StartKind::Load, current_stage);
    start.actors = [Some(p1_actor), Some(cpu_actor)];
    engine.session = Some(Session::Start(start));
    ACTIVE.store(true, Ordering::Release);
    LOAD_ACTIVE.store(true, Ordering::Release);
    HOLDING.store(true, Ordering::Release);
    rr_host::start_gate(true);
    rr_host::warp_landed();
}

pub(super) fn load_cancelled() -> bool {
    let dropped = LOAD_ACTIVE.swap(false, Ordering::AcqRel);
    CANCEL_LOAD.store(true, Ordering::Release);
    if dropped {
        HOLDING.store(false, Ordering::Release);
        ACTIVE.store(false, Ordering::Release);
    }
    if let Some(mut engine) = lock_engine() {
        clear_engine(&mut engine);
        engine.targets = [None; 2];
    }
    dropped
}

pub(super) fn end_placement_sleep(origin: scene::Session) {
    if !INSTALLED.load(Ordering::Acquire) { return; }
    for loan in &SLEEP {
        loan.end_placement_loan(origin);
    }
}

pub(super) fn session_clear() {
    WATCHING.store(false, Ordering::Release);
    OPEN.clear();
    PAGES.store(false, Ordering::Release);
    HOLDING.store(false, Ordering::Release);
    ACTIVE.store(false, Ordering::Release);
    if LOAD_ACTIVE.swap(false, Ordering::AcqRel) {
        rr_host::abort_warp();
    }
    CLEAR.store(true, Ordering::Release);
    announce(false);
    if let Some(mut engine) = lock_engine() {
        clear_engine(&mut engine);
    }
}
