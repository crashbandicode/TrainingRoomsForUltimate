//! The per-layout tick (SPEC-core-05 §4.1, §5): called for every live layout every frame on the UI job
//! thread, and once for a newly registered layout on the main thread. For the Training HUD it resolves the
//! menu's panes once per layout registration, detects the game's pause menu, ends the close window after the
//! menu or the pop-up closes (`flow::close_done`), and draws the worker's frame when it changed.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use hos_lock::Mutex;
use skyline::nn::ui2d::{Layout, Pane, PaneFlag};

use crate::model::input_delay::Owners;
use crate::model::{flow, panes as p};
use crate::model::frame::{fade_alpha, CLOSE_FRAMES};
use crate::runtime::diag_log::diagnostic;
use crate::runtime::published::INPUT_OWNERS;
use crate::runtime::ui::state::{self, CLOSE_COUNT, CLOSING, EXT_SHOWN, FRAME, FRAME_SEQ, LAYOUT_READY, MENU_SHOWN, OPEN, PAUSE_ACTIVE, POLLS_AT_TICK};
use crate::runtime::ui::{chips, thumbs, hud, pane, registry};
use crate::runtime::ui::view::{CoursePanes, Crop, Panes, PinnedCue};
use crate::model::late_hud::{Camera, Count, Decline};
use crate::runtime::{game, scene::{self, PRACTICE}};
use crate::model::practice_games::TargetHudOwner;

const INFO_TRAINING: &[u8] = b"info_training";
const INFO_WAITING: &[u8] = b"info_waiting";

struct Resolved {
    layout: usize,
    panes: Option<Panes>,
    /// The game's own HUD status panel, hidden while the menu shows (SPEC-core-03 §2.2).
    status_r: *mut Pane,
    /// Last complete draw. Writers (including late_cue) are serialized by RESOLVED.
    egg_owner: Option<scene::Session>,
    egg_plates: crate::model::eggs::Plates,
    drawn_seq: u32,
    shown: bool,
    reset_crop: bool,
    parked: bool,
    /// The zone editor's crop window on these panes.
    crop: Crop,
    trace_mode: u8,
    course_panes: CoursePanes,
    // (Pass, zone editor, foreground may draw borders, walk actually drew a border).
    late_menu: (u32, bool, bool, bool),
}

// SAFETY: the pointers are only used on the UI job thread inside the tick.
unsafe impl Send for Resolved {}

static RESOLVED: Mutex<Resolved> = Mutex::new(Resolved {
    layout: 0,
    panes: None,
    status_r: core::ptr::null_mut(),
    egg_owner: None,
    egg_plates: [None; 8],
    drawn_seq: 0,
    shown: false,
    reset_crop: false,
    parked: false,
    crop: Crop::new(),
    trace_mode: 0,
    course_panes: CoursePanes::EMPTY,
    late_menu: (0, false, false, false),
});

/// Set by the registration tick: the layout object is new, so its panes must be resolved again.
static INVALIDATE: AtomicBool = AtomicBool::new(false);
pub(super) fn resolved_layout_live() -> bool { !INVALIDATE.load(Ordering::Acquire) }
pub static TICKS: AtomicU32 = AtomicU32::new(0);
/// How many times `info_training` was registered (a new layout object): the other packages' HUD draws compare it
/// with the value they last saw to know that nothing they wrote to the layout is there any more.
pub static REGISTRATIONS: AtomicU32 = AtomicU32::new(0);
pub static DRAWS: AtomicU32 = AtomicU32::new(0);

/// Process the layout supplied by the current native Calculate callback.
///
/// # Safety
/// `layout` must be non-null and point to a live initialized layout and pane
/// tree for this callback. Native UI access/destruction must be serialized with
/// these reads/writes; regular passes run on the UI job thread. Pass
/// `registration = true` for every new layout lifetime, including address reuse,
/// before regular passes can use cached panes from that lifetime.
pub unsafe fn tick(layout: *mut Layout, registration: bool) {
    // These anchors are installed for native ownership even when the renderer's
    // archive/text/manager closure was refused. Never gate this on injected panes.
    super::native_pause::observe(layout, registration);
    if !state::INSTALLED.load(Ordering::Acquire) { return; }
    let Some(name) = registry::layout_name(layout) else { return };
    super::fighter_tag::observe(layout, name);
    if registration { hud::registered(layout, name); }
    let waiting = name == INFO_WAITING;
    let practice_layout = name == INFO_TRAINING || waiting;
    if practice_layout && registration {
        // HUD consumers compare this generation before using cached containers.
        // Publish it before dispatch, including when a layout address is reused.
        INVALIDATE.store(true, Ordering::Release);
        REGISTRATIONS.fetch_add(1, Ordering::AcqRel);
    }
    // Registration invalidation above must survive a deferred initial calculate:
    // the next regular pass must never use panes from a previous layout lifetime.
    let lobby = if waiting {
        let Ok(active) = crate::runtime::lobby::training::lobby::try_requested() else { return; };
        active
    } else { false };
    if !registration {
        // Only the regular Calculate pass may read other holders' live panes.
        // Its practice HUD walk also observes a panel removed without a final pass.
        if practice_layout && (lobby || !waiting && game::is_training_mode() || PRACTICE.controller_panel_blocks()) {
            let visible = registry::holders().iter().copied().filter_map(|holder| registry::layout_of(holder))
                .any(|candidate| registry::layout_name(candidate)
                    .is_some_and(|candidate_name| controller_panel(candidate, candidate_name)));
            observe_controller_panel(visible);
        } else if controller_panel(layout, name) && PRACTICE.current().is_some() {
            // The native panel can calculate while the practice HUD is paused.
            observe_controller_panel(true);
        }
    }
    let native_panel = PRACTICE.controller_panel_blocks();
    let origin = crate::runtime::scene::receipt();
    let _draw_scope = if practice_layout {
        let stamp = crate::runtime::scene::layout_stamp(origin);
        let Some(scope) = super::draw_scope::DrawScope::enter(stamp) else { return };
        if !crate::runtime::scene::layout_write_admitted() { return; }
        Some(scope)
    } else { None };
    if crate::model::scene::prepare_before_player(practice_layout, origin,
        || if waiting { lobby } else { game::is_training_mode() },
        || prepare_waiting_for_player(layout, waiting)) { return; }
    use crate::runtime::features::{btt, egg_zone, hitbox, target_trace};
    let target_owner = TargetHudOwner::from_active(crate::runtime::features::practice::active());
    let course_foreground = practice_layout && !native_panel && target_owner != TargetHudOwner::Other
        && !OPEN.load(Ordering::Acquire) && !EXT_SHOWN.load(Ordering::Acquire)
        && !state::POPUP.load(Ordering::Acquire) && !state::PROMPT.load(Ordering::Acquire)
        && !CLOSING.load(Ordering::Acquire) && !PAUSE_ACTIVE.load(Ordering::Acquire)
        && !crate::runtime::published::input_owners().covers_hud()
        && !egg_zone::wizard_active() && !target_trace::visible() && !target_trace::armed()
        && target_trace::captured_frames().is_none()
        && crate::runtime::macros::replay_capture::editor_idle_for_hud()
        && super::facts::fact_practice_enabled()
        && scene::current().is_some_and(|scene| match scene {
            crate::model::scene::Scene::Training => !waiting,
            crate::model::scene::Scene::Lobby => waiting && lobby,
        });
    #[cfg(feature = "diag")]
    let course_timer = if course_foreground && !registration { crate::runtime::diag_reload::path_timer() } else { None };
    if course_foreground && !registration && target_owner == TargetHudOwner::Btt {
        btt::advance_path_preview();
    }
    let mut course_hud = if course_foreground { Some(btt::CourseHud::EMPTY) } else { None };
    let drawn = origin.filter(|_| practice_layout).map(|_| hud::run(layout, name, target_owner, course_hud.as_mut(), origin));
    let border = drawn.as_ref().and_then(|d| d.border);
    if origin.is_none() && practice_layout { hitbox::retire_layout_orbs(layout); }
    if !crate::runtime::scene::layout_write_admitted() { return; }
    let egg_summary = course_hud.as_mut().and_then(|hud| {
        let feedback = target_owner.eggs(hitbox::egg_precision_feedback).flatten()?;
        hud.targets = super::view::TargetHud::egg(feedback.number, feedback.impact);
        hud.targets.egg_cue = feedback.caption.map(|caption| (caption, origin.and_then(hitbox::quiz_p1_head)));
        if !registration && hud.targets.egg_cue.is_some_and(|(_, head)| head.is_some()) {
            hud.targets.egg_tag = super::fighter_tag::p1_bounds();
        }
        feedback.summary
    });
    // The zone editor's crop window, left by this layout's hitbox draw (`egg_zone::draw`). Taken on every pass,
    // before any early return, so a set this pass does not use never reaches a later one.
    let rects = crate::runtime::features::egg_zone::crop(layout as usize);
    hud::hud_rule(layout, name, origin);
    hud::cpu_panels(layout, name, origin);
    if !practice_layout {
        return;
    }
    // Attribution (lead, 2026-11-02): the menu's own allocations inside the UI tick are charged here (thumbnails apart).
    let _scope = crate::runtime::alloc::HookScope::enter_hook(crate::runtime::alloc::HookId::MenuDraw);
    if waiting {
        // The waiting layout can outlive a practice request. Hide its whole
        // plugin host when that request ends, even though the layout remains.
        let host = pane::find_child((*layout).root_pane, b"TrModPort");
        if !host.is_null() {
            pane::set_visible(host, lobby);
        }
    }
    if (waiting && !lobby) || (!waiting && !game::is_training_mode()) {
        // The waiting layout can be suspended with its pane tree still live.
        // Clear any overrides before dropping ownership of those panes.
        if let Some(mut r) = RESOLVED.try_lock() {
            if r.layout == layout as usize && !INVALIDATE.load(Ordering::Acquire) {
                hud::menu_status(layout, waiting, origin, r.status_r, false);
                if let Some(panes) = r.panes.as_ref() {
                    thumbs::hide();
                    thumbs::run(panes);
                    chips::hide();
                    chips::run(panes);
                }
                if matches!(r.trace_mode, 3 | 4) {
                    let Resolved { panes, crop, trace_mode, course_panes, .. } = &mut *r;
                    crop.resolved(panes.as_ref());
                    if let Some(panes) = panes.as_ref() { pane::set_visible(panes.container, false); }
                    *trace_mode = 0;
                    *course_panes = CoursePanes::EMPTY;
                }
                // Preserve the HUD visibility transition and redraw on resume.
                r.drawn_seq = FRAME_SEQ.load(Ordering::Acquire).wrapping_sub(1);
            }
        }
        renderer_lost("practice layout inactive");
        return;
    }
    crate::runtime::bridge_state::note_scene(origin, waiting);
    TICKS.fetch_add(1, Ordering::Relaxed);
    // Registration is an initial calculate, not another rendered frame. Only
    // the regular pass advances the shared texture retirement grace.
    if !registration {
        crate::runtime::ui::texture::tick();
    }
    let Some(mut resolved) = RESOLVED.try_lock() else { return };
    let r = &mut *resolved;
    prepare_layout(r, layout, waiting);
    r.parked = false;
    if core::mem::take(&mut r.reset_crop) {
        let Resolved { panes, crop, .. } = r;
        crop.resolved(panes.as_ref());
    }
    let Resolved { panes, status_r, drawn_seq, shown, crop, trace_mode, course_panes, .. } = r;
    let Some(panes) = panes.as_ref() else {
        // The injected archive was refused or the panes are absent: no renderer, so the menu cannot own input (R2-2).
        renderer_lost("panes unresolved");
        return;
    };
    LAYOUT_READY.store(true, Ordering::Release);
    crate::runtime::lobby::training::lobby::set_ui_ready(waiting);
    POLLS_AT_TICK.store(crate::runtime::ui::input::POLLS.load(Ordering::Relaxed), Ordering::Release);

    let open = OPEN.load(Ordering::Acquire);
    // A panel the menu does not own (the clip editor) is drawn with the menu closed.
    let ext = EXT_SHOWN.load(Ordering::Acquire);
    let popup = state::POPUP.load(Ordering::Acquire) || state::PROMPT.load(Ordering::Acquire);
    let mut alpha = 255;
    let mut showing = open || ext || popup;
    if CLOSING.load(Ordering::Acquire) {
        let count = CLOSE_COUNT.fetch_add(1, Ordering::AcqRel).saturating_add(1);
        if flow::close_done(count, state::CLOSE_HELD.load(Ordering::Acquire)) {
            CLOSING.store(false, Ordering::Release);
            if !state::PROMPT.load(Ordering::Acquire) {
                INPUT_OWNERS.fetch_and(!Owners::MENU.bits(), Ordering::AcqRel);
            }
        } else if count < CLOSE_FRAMES && state::CLOSE_FADES.load(Ordering::Acquire) {
            showing = true;
            alpha = if ext || popup { 255 } else { fade_alpha(count) };
        }
    }
    // An input drill's preview hides the menu and the pop-up while it plays (F10); its strip is drawn in their place.
    let hidden = state::PREVIEW_HIDES.load(Ordering::Acquire) && !state::PREVIEW_STRIP.load(Ordering::Acquire);
    let paused = PAUSE_ACTIVE.load(Ordering::Acquire) || native_panel;
    let foreground = !open && !ext && !popup && !paused;
    // Review owns the shared clip transport, which also raises EXT_SHOWN.
    let trace = !open && !popup && !paused && target_trace::visible();
    let frames = foreground.then(target_trace::captured_frames).flatten();
    let capture = foreground && (frames.is_some() || target_trace::armed());
    let visible = showing && !trace && !capture && !paused && !hidden;
    MENU_SHOWN.store(visible, Ordering::Release);
    // The zone editor's crop window (design 3) is drawn on the menu's own rectangles while the menu is closed.
    let editing = !visible && !paused && crate::runtime::features::egg_zone::wizard_active();
    let course_hud = course_hud.as_ref().filter(|_| foreground && !visible && !editing && !trace && !capture);
    let summary = course_hud.and_then(|_| egg_summary.or_else(|| target_owner.btt(btt::precision_summary).flatten()));
    let course = course_hud.is_some_and(|hud| summary.is_some() || hud.paths.is_some() || hud.targets.visible());
    let border_admitted = foreground && !visible && !CLOSING.load(Ordering::Acquire) && !editing && !trace && !capture;
    let border = border.filter(|_| border_admitted);
    if let Some(seq) = crate::runtime::late_hud::pass_seq(layout as usize) {
        r.late_menu = (seq, editing, border_admitted, border.is_some());
    }
    let mode = if course { 3 } else if border.is_some() { 4 } else if trace { 2 } else { u8::from(capture) };
    if *trace_mode != mode {
        if *trace_mode == 2 { panes.trace_leave(); }
        crop.resolved(Some(panes));
        *course_panes = CoursePanes::EMPTY;
        *trace_mode = mode;
    }
    crop.pass(panes, editing || mode != 0, if mode == 0 { rects.as_ref() } else { None });
    if matches!(mode, 3 | 4) { panes.draw_border(border); }
    if let Some(hud) = course_hud.filter(|_| course) {
        course_panes.notice_bottom = hud.notice_bottom;
        let cue = panes.draw_precision(course_panes, &hud.targets, hud.paths.as_ref(), summary, waiting);
        note_late_cue(layout as usize, origin, cue);
    }
    #[cfg(feature = "diag")]
    if let (Some(start), Some(hud)) = (course_timer, course_hud) {
        let drawn = course_panes.visible_dots() as u64;
        let moving = u64::from(hud.targets.moving.count_ones());
        crate::runtime::diag_reload::path_elapsed(start, 31, u64::from(mode), drawn | (moving << 32));
    }
    if capture { panes.draw_capture(frames); }
    if trace {
        crate::runtime::features::target_trace::with_view(|view| panes.draw_trace(view));
    }
    pane::set_visible(panes.container, visible || editing || mode != 0);
    if visible || editing || mode != 0 {
        pane::set_alpha(panes.container, if visible { alpha } else { 255 });
    }
    hud::menu_status(layout, waiting, origin, *status_r, visible);
    let was_shown = *shown;
    *shown = visible;
    if visible {
        let seq = FRAME_SEQ.load(Ordering::Acquire);
        FRAME.with_latest(|frame, fresh| {
            let redraw = fresh || seq != *drawn_seq || !was_shown;
            if redraw {
                thumbs::note_frame(frame);
            }
            // Reconcile the tile overrides with this frame before drawing. Steve's effect
            // residency can change even while the worker keeps showing the same frame.
            let pictures_changed = unsafe { thumbs::run(panes) };
            if redraw || pictures_changed {
                unsafe { panes.draw(frame) };
                chips::note_frame(frame);
                if DRAWS.fetch_add(1, Ordering::Relaxed) == 0 {
                    log(format_args!("[Ui] first draw seq={seq}"));
                }
            }
        });
        *drawn_seq = seq;
    } else {
        thumbs::hide();
        thumbs::run(panes);
        chips::hide();
    }
    // The clip editor's held scrub repeats once per tick while it is in the foreground.
    if !crate::runtime::scene::layout_write_admitted() { return; }
    if !native_panel { crate::runtime::macros::after_layout_draw(); }
    // The DI / SDI chips (SPEC-core-07 section 4.6): the game's own effect texture on the chip pointers while that grid shows.
    if chips::run(panes) {
        FRAME_SEQ.fetch_add(1, Ordering::Release);
    }
    if let Some((session, plates)) = origin.filter(|s| (s.scene() == crate::model::scene::Scene::Lobby) == waiting && scene::receipt() == Some(*s)).zip(drawn.and_then(|d| d.plates)) {
        let root = (*layout).root_pane;
        let [strip, card, sequence, notice, chip] = plates.map(|p| plate_bounds(p, root));
        let [counts,number,cue]=[p::IDX_BUFF_OVERLAY_PANEL,p::IDX_TILE,p::IDX_TILE+1].map(|i|plate_bounds(panes.all[i],root));
        let damage = (!waiting && crate::runtime::features::notices::combo_display() && plate_origin(r.status_r, root).is_some()).then_some(DAMAGE_PANEL);
        let boxes = [strip, card.or(sequence), notice, chip, counts, number, cue, damage];
        r.egg_owner = Some(session);
        r.egg_plates = boxes;
        EGG_PLATES.publish((session,boxes));
    }
}

/// Outer pixel edges (1097,140)–(1258,353) at 1280×720, converted to the centred HUD canvas.
const DAMAGE_PANEL: [f32; 4] = [685.5, 10.5, 927.0, 330.0];

// RESOLVED serializes producers (Calculate/late); RUN serializes readers. A busy draw
// leaves the last complete publication in place without delaying the fighter's birth.
static EGG_PLATES: crate::model::eggs::DrawnPlates = crate::model::eggs::DrawnPlates::new();
pub(crate) fn egg_plates(session:scene::Session) -> Option<crate::model::eggs::Plates> {
    EGG_PLATES.for_owner(session)
}

/// Our flat plates and their containers use translations in the same root canvas as the ring.
/// Calculate hasn't run yet: use THIS draw's local positions and visibility, not last frame's matrix.
unsafe fn plate_origin(mut p: *mut Pane, root: *mut Pane) -> Option<[f32; 2]> {
    let mut at = [0.; 2];
    for _ in 0..pane::WALK_LIMIT {
        let this = p.as_ref()?;
        if !pane::visible(p) || this.alpha == 0 { return None; }
        if p == root { return Some(at); }
        at[0] += this.pos_x; at[1] += this.pos_y;
        p = this.parent;
    }
    None
}

unsafe fn plate_bounds(p: *mut Pane, root: *mut Pane) -> Option<[f32; 4]> {
    let [x,y] = plate_origin(p, root)?;
    let (w,h) = ((*p).size_x / 2., (*p).size_y / 2.);
    (w > 0. && h > 0. && [x,y,w,h].into_iter().all(f32::is_finite)).then_some([x-w,y-h,x+w,y+h])
}

/// The quiz caption a practice pass drew, for the Less Lag late step (`late_cue`).
#[derive(Clone, Copy)]
struct LateCue {
    seq: u32,
    layout: usize,
    origin: Option<scene::Session>,
    cue: Option<PinnedCue>,
}

/// Take the menu renderer before changing any orb pane. Fixed menu, notice and transport
/// contents stay with the walk. All calls run after the UI walk joined.
pub(crate) struct LateMenu(hos_lock::MutexGuard<'static, Resolved>);

pub(crate) fn late_menu(seq: u32, layout: usize) -> Result<LateMenu, Decline> {
    let r = RESOLVED.try_lock().ok_or(Decline::Busy)?;
    if r.late_menu.0 != seq || r.layout != layout || r.panes.is_none() || INVALIDATE.load(Ordering::Acquire) {
        return Err(Decline::Stale);
    }
    Ok(LateMenu(r))
}

impl LateMenu {
    pub(crate) unsafe fn paint(&mut self, border: Option<[f32; 2]>, rects: Option<&[Option<crate::model::egg_zone::CropRect>; crate::model::egg_zone::CROP_RECTS]>,
        trace: Option<&crate::runtime::features::target_trace::Ink>, editor: Option<(&super::view::TargetHud, Option<&super::view::PathHud>)>, camera: &Camera) {
        let Resolved { panes, trace_mode, course_panes, crop, late_menu: (_, editing, border_admitted, walk_border), .. } = &mut *self.0;
        let Some(panes) = panes.as_ref() else { return };
        // A wizard can reproject its border, but only if this walk actually drew it.
        let border = crate::model::late_hud::late_border(border, *walk_border, editor.is_some());
        let project = crate::runtime::features::hitbox::late_projector(camera);
        if *editing && *trace_mode == 0 {
            if let Some(rects) = rects { panes.crop_draw(rects); }
        } else if *trace_mode == 2 {
            if let Some(ink) = trace { panes.trace_geometry(ink, &project); }
        } else if *border_admitted {
            if *trace_mode == 3 {
                if let Some((targets, path)) = editor { panes.course_geometry(course_panes, targets, path, &project); }
            } else if matches!(*trace_mode, 0 | 4) {
                let next = if border.is_some() { 4 } else { 0 };
                if next != *trace_mode {
                    crop.pass(panes, next == 4, None);
                    pane::set_visible(panes.container, next == 4);
                    if next == 4 { pane::set_alpha(panes.container, 255); }
                    *trace_mode = next;
                }
            }
            if matches!(*trace_mode, 3 | 4) { panes.draw_border(border); }
        }
    }
}

static LATE_CUE: Mutex<Option<LateCue>> = Mutex::new(None);

/// Only while a caller is armed and this layout's pass is open (`late_hud::pass_seq`).
fn note_late_cue(layout: usize, origin: Option<scene::Session>, cue: Option<PinnedCue>) {
    let Some(seq) = crate::runtime::late_hud::pass_seq(layout) else { return };
    match LATE_CUE.try_lock() {
        Some(mut slot) => *slot = Some(LateCue { seq, layout, origin, cue }),
        None => crate::runtime::late_hud::count(Count::Busy),
    }
}

/// The Less Lag late step's quiz caption: move the caption pass `seq` pinned to P1's head to the head of the newest
/// sample projected with `camera`. Nothing to do when that pass drew no pinned caption; declines when the pin, the
/// layout or the panes changed since.
///
/// # Safety
/// The main thread after the UI walk joined and before the frame is submitted; `layout` is that pass's live layout.
pub(crate) unsafe fn late_cue(seq: u32, layout: usize, camera: &Camera) -> Result<(), Decline> {
    use crate::runtime::features::hitbox;
    let Some(note) = (*LATE_CUE.try_lock().ok_or(Decline::Busy)?).filter(|note| note.seq == seq && note.layout == layout)
    else { return Ok(()) };
    let Some(pinned) = note.cue else { return Ok(()) };
    let head = hitbox::late_quiz_head(note.origin.ok_or(Decline::Stale)?)?;
    let pin = hitbox::late_projector(camera)(head).filter(|[x, y]| x.abs() <= 960.0 && y.abs() <= 540.0)
        .ok_or(Decline::Stale)?;
    let rect = pinned.moved(pin).ok_or(Decline::Stale)?;
    let mut r = RESOLVED.try_lock().ok_or(Decline::Busy)?;
    if r.layout != layout || INVALIDATE.load(Ordering::Acquire) || r.trace_mode != 3 {
        return Err(Decline::Stale);
    }
    let panes=r.panes.as_ref().ok_or(Decline::Stale)?;
    panes.move_cue(rect);
    let cue=plate_bounds(panes.all[p::IDX_TILE+1],(*(layout as *mut Layout)).root_pane);
    if let Some(owner) = r.egg_owner.filter(|s| Some(*s) == note.origin) {
        r.egg_plates[6] = cue;
        EGG_PLATES.publish((owner, r.egg_plates));
    }
    Ok(())
}

/// Sample only borrowed panes on the UI job thread. The stock in/out
/// animations change the alpha of the controller assignment's input pane.
unsafe fn controller_panel(layout: *mut Layout, name: &[u8]) -> bool {
    use crate::model::scene::session::controller_panel_visible;
    if !controller_panel_visible(name, true) { return false; }
    let root = (*layout).root_pane;
    let input = pane::find_child(root, b"input");
    let visible = 1 << PaneFlag::Visible as u8;
    !input.is_null() && (*root).flags & visible != 0 && (*root).alpha != 0
        && (*input).flags & visible != 0 && (*input).alpha != 0
}

fn observe_controller_panel(visible: bool) {
    if PRACTICE.observe_controller_panel(visible) {
        // The worker may still be reading the card when practice resumes.
        state::POPUP.store(false, Ordering::Release);
        EXT_SHOWN.store(false, Ordering::Release);
        state::release_menu();
    }
}

/// A log line from the tick. The tick runs inside the UI hooks; its lines are the once-per-registration kind (layout
/// resolved, panes absent, renderer lost, first draw): counted as per-load allocations, not as steady-state ones.
fn log(args: core::fmt::Arguments<'_>) {
    crate::model::hook_stats::per_load(|| diagnostic(args));
}

/// The layout cannot draw the menu now: drop the readiness and, if the menu owns Player 1's input, give it back.
fn renderer_lost(reason: &str) {
    crate::runtime::lobby::training::lobby::set_ui_ready(false);
    // SAFETY: on the UI job thread; the textures are released without touching a pane.
    unsafe {
        thumbs::lose_layout();
        chips::lose_layout();
    }
    let was_ready = LAYOUT_READY.swap(false, Ordering::AcqRel);
    if super::menu_app::captures_input() {
        state::release_menu();
        log(format_args!("[Ui] menu released: renderer lost ({reason})"));
    } else if was_ready {
        log(format_args!("[Ui] renderer lost ({reason})"));
    }
}

unsafe fn prepare_layout(r: &mut Resolved, layout: *mut Layout, waiting: bool) {
    if INVALIDATE.swap(false, Ordering::AcqRel) || r.layout != layout as usize {
        resolve(r, layout, waiting);
        r.reset_crop = true;
        r.parked = false;
    }
}

/// A waiting layout can survive a practice closing in place. Hide the plugin's old presentation
/// on this live layout while keeping verified readiness available to the next P1 admission.
unsafe fn prepare_waiting_for_player(layout: *mut Layout, waiting: bool) {
    let Some(mut r) = RESOLVED.try_lock() else { return };
    prepare_layout(&mut r, layout, waiting);
    let ready = r.panes.is_some();
    LAYOUT_READY.store(ready, Ordering::Release);
    crate::runtime::lobby::training::lobby::set_ui_ready(waiting && ready);
    if r.parked { return; }
    let root = (*layout).root_pane;
    if waiting {
        let host = pane::find_child(root, b"TrModPort");
        if !host.is_null() && pane::visible(host) { pane::set_visible(host, false); }
    } else {
        for index in [p::IDX_NOTICE, p::IDX_IV, p::IDX_BTT, p::IDX_MENU] {
            let container = pane::find_child(root, p::name_of(index).as_bytes());
            if !container.is_null() && pane::visible(container) { pane::set_visible(container, false); }
        }
    }
    hud::menu_status(layout, waiting, None, r.status_r, false);
    crate::runtime::features::hitbox::retire_layout_orbs(layout);
    r.parked = crate::runtime::scene::layout_write_admitted();
    r.shown = false;
    r.reset_crop = true;
    crate::runtime::features::hud_draw::redraw_on_admission();
    MENU_SHOWN.store(false, Ordering::Release);
}

// Keep the pane pointer array off frames that only draw an already-resolved layout.
#[inline(never)]
unsafe fn resolve(r: &mut Resolved, layout: *mut Layout, waiting: bool) {
    // The panes the thumbnails were bound to are about to be replaced: drop the textures first.
    thumbs::lose_layout();
    chips::lose_layout();
    r.layout = layout as usize;
    r.panes = None;
    r.status_r = core::ptr::null_mut();
    r.drawn_seq = 0;
    r.shown = false;
    r.course_panes = CoursePanes::EMPTY;
    let layout_name = if waiting { "info_waiting" } else { "info_training" };
    let root = (*layout).root_pane;
    let total = pane::count(root);
    r.status_r = pane::find(root, b"status_R");
    let help = pane::find(root, if waiting { b"option_menu_setting" } else { b"L_staying_help" });
    let menu_root = if waiting { pane::find_child(root, b"TrModPort") } else { root };
    r.egg_owner = None;
    // Waiting readiness covers every hosted panel, including the notification
    // and frame-strip consumers (SPEC-input-06), not just the menu subtree.
    let host_complete = !waiting || [p::IDX_NOTICE, p::IDX_IV].iter()
        .all(|&index| !pane::find_child(menu_root, p::name_of(index).as_bytes()).is_null());
    let mut all = [core::ptr::null_mut(); p::MENU_COUNT];
    let mut missing = 0;
    let container = pane::find_child(menu_root, p::ROOT.as_bytes());
    for (index, slot) in all.iter_mut().enumerate() {
        *slot = if index == p::IDX_MENU { container } else { pane::find(container, p::name_of(index).as_bytes()) };
        missing += usize::from(slot.is_null());
    }
    if container.is_null() {
        log(format_args!("[Ui] layout={layout_name} panes_absent total={total} (stock layout)"));
        return;
    }
    let capacity = if all[p::row_label_index(0)].is_null() { 0 } else { pane::text_capacity(all[p::row_label_index(0)]) };
    log(format_args!(
        "[Ui] layout={layout_name} resolved total={total} holders={} menu_panes={} missing={missing} host_complete={host_complete} text_capacity={capacity} help={} status_r={}",
        registry::holders().len(),
        p::MENU_COUNT,
        !help.is_null(),
        !r.status_r.is_null()
    ));
    if missing == 0 && host_complete {
        #[cfg(feature = "diag")]
        dump_text_box(all[p::row_label_index(0)]);
        let container = all[p::IDX_MENU];
        r.panes = Some(Panes { container, all });
    }
}
/// Diag only: the fields around a text box's buffer length, to check the binding's layout against the game.
#[cfg(feature = "diag")]
unsafe fn dump_text_box(pane: *mut Pane) {
    use skyline::nn::ui2d::TextBox;
    let tb = pane as *mut TextBox;
    let words = core::ptr::addr_of!((*tb).text_buf_len) as *const u16;
    let mut line = [0u16; 24];
    for (i, slot) in line.iter_mut().enumerate() {
        *slot = words.sub(4).add(i).read_unaligned();
    }
    log(format_args!("[Ui] text_box buf_len={} len={} bits={:#x} pos={} size_of_pane={} buffer={:#x} around={line:04x?}",
        (*tb).text_buf_len,
        (*tb).text_len,
        (*tb).bits,
        (*tb).text_position,
        core::mem::size_of::<Pane>(),
        (*tb).text_buf as usize));
}
