//! Runtime zone setup, P1 wizard and overlay. Native results are copied
//! on a primary fighter pass. Only stage coordinates survive the pass.

use std::fmt::Write;
use std::sync::atomic::{AtomicU32, Ordering};

use hos_lock::Mutex;

use crate::model::chords::{field, Sample};
use crate::model::edge_juggle::perfect::{self, Outline, Point, Segment};
use crate::model::egg_zone::{blast_rect, crop_window, CropRect, CropView, LayoutCrop, Outcome, Side, Stage, Step, Wizard, Zone, CROP_RECTS};
use crate::model::eggs::View;
use crate::model::input_delay::Owners;
use crate::model::notify::DEFAULT_COLOR;
use crate::model::storage::FixedPath;
use crate::model::wizard::Kind;
use crate::runtime::{game::natives, published, scene, ui::worker};

use super::{stage_geometry::{self, FloorRay}, notices, states, tech_surfaces};

const NOTICE: u8 = 0x35;
const INSET_BACKING: [u8; 4] = [10, 15, 27, 235];

enum Terrain {
    Body(i32, Outline),
    Zone(Stage),
}

impl Terrain {
    fn zone(&self) -> Option<&Stage> {
        match self { Self::Zone(stage) => Some(stage), Self::Body(..) => None }
    }

    fn main(&self) -> (i32, &[Segment]) {
        match self {
            Self::Body(id, outline) => (*id, outline.segments()),
            Self::Zone(stage) => (stage.id(), stage.main_segments()),
        }
    }
}

struct State {
    epoch: u32,
    stage: Option<Terrain>,
    wizard: Option<Wizard>,
}

static STATE: Mutex<State> = Mutex::new(State {
    epoch: 0,
    stage: None,
    wizard: None,
});
static EPOCH: AtomicU32 = AtomicU32::new(1);
static REQUEST: AtomicU32 = AtomicU32::new(0);
static LIVE: AtomicU32 = AtomicU32::new(0);
static BACK: AtomicU32 = AtomicU32::new(0);

/// The crop window `draw` computed in this pass and the layout it was drawn for, taken by that layout's menu tick
/// (`ui::tick`) right after the draw. The tick reads no camera itself: the projection stays behind the hitbox unit's draw.
static CROP: Mutex<Option<LayoutCrop>> = Mutex::new(None);

pub fn request() {
    REQUEST.store(epoch(), Ordering::Release);
}

pub(super) fn epoch() -> u32 {
    EPOCH.load(Ordering::Acquire)
}

pub fn wizard_active() -> bool {
    LIVE.load(Ordering::Acquire) == epoch()
}

/// This pass's crop window for `layout`, once; `None` when the editor's guide was not drawn for it in this pass.
pub fn crop(layout: usize) -> Option<[Option<CropRect>; CROP_RECTS]> {
    let mut slot = CROP.try_lock()?;
    LayoutCrop::take(&mut slot, layout)
}

pub fn take_menu_request() -> bool {
    BACK.swap(0, Ordering::AcqRel) == epoch()
}

fn close() {
    if LIVE.swap(0, Ordering::AcqRel) != 0 {
        published::WIZARDS.set_up(Kind::EggZone, false);
        notices::clear(NOTICE);
    }
}

pub fn menu_opened() {
    REQUEST.store(0, Ordering::Release);
    close();
}

pub fn reset() {
    // Invalidate a read already in flight, without taking the geometry lock.
    EPOCH.fetch_add(1, Ordering::AcqRel);
    menu_opened();
    BACK.store(0, Ordering::Release);
}

pub fn with_stage<T>(read: impl FnOnce(&Stage) -> T) -> Option<T> {
    let state = STATE.try_lock()?;
    (state.epoch == epoch())
        .then_some(state.stage.as_ref().and_then(Terrain::zone))
        .flatten()
        .map(read)
}

pub fn with_main<T>(id: i32, busy: Option<T>, read: impl FnOnce(&[Segment]) -> T) -> Option<T> {
    let Some(state) = STATE.try_lock() else { return busy; };
    let (cached, main) = state.stage.as_ref()?.main();
    (state.epoch == epoch() && cached == id).then(|| read(main))
}

pub fn preferences(stage: &Stage) -> Option<[u8; 4]> {
    worker::egg_zone(stage.id())
}

/// Guarded world AABB for both Eggsercise practice scenes.
pub unsafe fn blast() -> Option<[Point; 2]> {
    let range = if scene::is_native_training() {
        tech_surfaces::training_blast_bounds()
    } else if scene::lobby_term() {
        tech_surfaces::blast_bounds()
    } else {
        None
    }?;
    let [left, right, top, bottom] = range;
    (range.into_iter().all(f32::is_finite) && left < right && bottom < top)
        .then(|| blast_rect(range))
}

#[derive(PartialEq, Eq)]
pub enum Geometry {
    Pending,
    Ready,
    Unavailable,
}

/// Call with the current primary P1 accessor. Native calls run outside the
/// state lock so fighter, input and HUD callbacks can read the last snapshot.
pub unsafe fn prepare(p1: usize) -> Geometry {
    let generation = epoch();
    let id = natives::stage_id();
    let Some(mut state) = STATE.try_lock() else {
        return Geometry::Pending;
    };
    if state.epoch == generation && state.stage.as_ref().and_then(Terrain::zone).is_some_and(|s| s.id() == id) {
        return Geometry::Ready;
    }
    // A same-match stage change retires both the geometry and the editor.
    if state.stage.is_some() {
        close();
    }
    state.epoch = generation;
    state.stage = None;
    state.wizard = None;
    drop(state);

    if id < 0 || !scene::is_training() || states::is_loading() {
        return Geometry::Pending;
    }
    let stage = read_stage(p1, id);
    let Some(mut state) = STATE.try_lock() else {
        return Geometry::Pending;
    };
    if generation != epoch() || state.epoch != generation {
        return Geometry::Pending;
    }
    if let Some(stage) = stage {
        state.stage = Some(Terrain::Zone(stage));
    }
    match state.stage.as_ref().and_then(Terrain::zone) {
        Some(stage) if stage.id() == id => Geometry::Ready,
        Some(_) => Geometry::Pending,
        None => Geometry::Unavailable,
    }
}

/// BTT needs only the closed solid body, including on stages with no usable Egg zone.
pub unsafe fn prepare_body(p1: usize, id: i32) {
    let generation = epoch();
    if id < 0 || with_main(id, Some(()), |_| ()).is_some() || states::is_loading() { return; }
    let Some((outline, _, _)) = read_body(p1) else { return; };
    let Some(mut state) = STATE.try_lock() else { return; };
    if generation != epoch() || state.epoch == generation && state.stage.as_ref().is_some_and(|s| s.main().0 == id) { return; }
    if state.wizard.is_some() { close(); }
    state.epoch = generation;
    state.stage = Some(Terrain::Body(id, outline));
    state.wizard = None;
}

unsafe fn read_body(p1: usize) -> Option<(Outline, [f32; 4], [f32; 4])> {
    let [[left, bottom], [right, top]] = blast()?;
    let camera = natives::camera_limit_range()?;
    let range = [left, right, top, bottom];
    let (mid, limits) = perfect::outline_probe(camera, range)?;
    let ray = FloorRay::new(p1)?;
    let (outline, _) = stage_geometry::training_outline(&ray, mid, limits)?;
    Some((outline, range, camera))
}

unsafe fn read_stage(p1: usize, id: i32) -> Option<Stage> {
    let (outline, range, camera) = read_body(p1)?;
    let mut probe = stage_geometry::RayProbe::new(p1)?;
    Stage::read(id, range, camera, outline, &mut probe).ok().flatten()
}

/// The editor's state for the optional test bridge (`zone.*`). Call it before `LIVE` changes.
fn publish(origin: Option<scene::Session>, stage: &Stage, wizard: Wizard, last: u8) {
    crate::runtime::bridge_state::note_zone(origin, || {
        let zone = wizard.zone(stage);
        crate::model::bridge_state::ZoneEditor {
            stage: stage.id(), step: wizard.step() as u8, bins: wizard.bins(), last,
            vertical: zone.vertical(), sides: Side::BOTH.map(|side| zone.horizontal(side)),
        }
    });
}

/// A request arrives from the menu after it has committed the selected rows.
pub unsafe fn frame(fighter: usize) {
    let origin = scene::PRACTICE.current();
    let generation = epoch();
    if REQUEST.load(Ordering::Acquire) != generation && !wizard_active() {
        return;
    }
    let owners = published::input_owners();
    if !scene::is_training() || states::is_loading() || owners.contains(Owners::REPLAY_EDITOR) {
        close();
        REQUEST.store(0, Ordering::Release);
        return;
    }
    if owners.covers_hud() {
        close();
        return;
    }
    if fighter == 0 {
        return;
    }
    let Some(p1) = natives::module_accessor(0).filter(|&a| a == natives::fighter_accessor(fighter))
    else {
        return;
    };
    if prepare(p1) == Geometry::Unavailable {
        if REQUEST
            .compare_exchange(generation, 0, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            let _ = notices::post_required(
                "Off-stage zone",
                "No usable Off stage zone on this stage.",
                120,
                DEFAULT_COLOR,
            );
        }
        return;
    }
    let Some(mut state) = STATE.try_lock() else {
        return;
    };
    if generation != epoch() || state.epoch != generation {
        return;
    }
    let Some(stage) = state.stage.as_ref().and_then(Terrain::zone) else {
        return;
    };
    let saved = preferences(stage);
    if REQUEST
        .compare_exchange(generation, 0, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
    {
        let wizard = Wizard::new(saved);
        let zone = wizard.zone(stage);
        publish(origin, stage, wizard, 0);
        state.wizard = Some(wizard);
        published::WIZARDS.set_up(Kind::EggZone, true);
        LIVE.store(generation, Ordering::Release);
        prompt(wizard.step(), zone);
    }
}

fn prompt(step: Step, zone: Zone) {
    let mut preview = FixedPath::<128>::new();
    let body = match step {
        Step::Top => "1/5 Top · Stick up/down · A next · B cancel · X defaults",
        Step::Bottom => "2/5 Bottom · Stick up/down · A next · B back · X defaults",
        Step::Inner => "3/5 Inner edges · Stick left/right · A next · B back · X defaults",
        Step::Outer => "4/5 Outer edges · Stick left/right · A next · B back · X defaults",
        Step::Preview => {
            let [bottom, top] = zone.vertical();
            let _ = write!(preview,
                "5/5 Preview · Y {bottom:.0}…{top:.0}");
            for (side, label) in [(Side::Left, "L"), (Side::Right, "R")] {
                if let Some([lo, hi]) = zone.horizontal(side) {
                    let _ = write!(preview, " · {label} {lo:.0}…{hi:.0}");
                }
            }
            let _ = write!(preview, " · A/+ apply · B back · X defaults");
            preview.as_str()
        }
    };
    notices::show_now(NOTICE, "Off-stage zone", body, u16::MAX, DEFAULT_COLOR);
}

pub unsafe fn poll(controller: usize, sample: Sample) -> bool {
    let origin = scene::PRACTICE.current();
    if !wizard_active() {
        return false;
    }
    let generation = epoch();
    let Some(mut state) = STATE.try_lock() else {
        return true;
    };
    if state.epoch != generation || !wizard_active() {
        return false;
    }
    let State {
        stage: Some(Terrain::Zone(stage)),
        wizard: Some(wizard),
        ..
    } = &mut *state
    else {
        return false;
    };
    let before = *wizard;
    let stick = [0, 1].map(|i| ((controller + field::STICKS[i]) as *const f32).read_volatile());
    let outcome = wizard.input(stage, stick, sample.pressed);
    match outcome {
        Outcome::Cancel => {
            publish(origin, stage, *wizard, crate::model::bridge_state::ZoneEditor::CANCELLED);
            state.wizard = None;
            close();
            BACK.store(generation, Ordering::Release);
        }
        Outcome::Apply(bins) if worker::request_egg_zone(stage.id(), bins) => {
            publish(origin, stage, *wizard, crate::model::bridge_state::ZoneEditor::APPLIED);
            state.wizard = None;
            close();
            notices::post("Off-stage zone", "Applied", 90, DEFAULT_COLOR);
        }
        _ => {
            if *wizard != before { publish(origin, stage, *wizard, 0); }
            if wizard.prompts_after(before) { prompt(wizard.step(), wizard.zone(stage)); }
        }
    }
    true
}

struct Display {
    zone: Zone,
    span: [f32; 2],
    inward: [f32; 2],
    step: Step,
    samples: [Option<Point>; 10],
    overview: Option<Outline>,
}

fn display(map: impl Fn(Point) -> Point) -> Option<Display> {
    if !wizard_active() {
        return None;
    }
    let state = STATE.try_lock()?;
    if state.epoch != epoch() || !wizard_active() {
        return None;
    }
    let stage = state.stage.as_ref()?.zone()?;
    let wizard = state.wizard?;
    let zone = wizard.zone(stage);
    let [bottom, top] = zone.vertical();
    let [left, right] = zone.horizontal_span()?;
    let [lo, hi] = [[left, bottom], [right, top]].map(map);
    let overview = (lo[0] < -940.0 || lo[1] < -500.0 || hi[0] > 940.0 || hi[1] > 500.0)
        .then(|| *stage.outline());
    Some(Display {
        zone,
        span: [left, right],
        inward: stage.inner_limit(),
        step: wizard.step(),
        samples: stage.samples(&zone),
        overview,
    })
}

/// Leave this pass's crop window for `layout` in the `CROP` slot and return the spots of the sample targets. On the
/// shared orb bands it paints only the overview inset's backing and contour, when a bar is outside the camera.
pub fn draw(layout: usize, view: View, mut line: impl FnMut(Segment, f32, [u8; 4])) -> [Option<Point>; 10] {
    let View(scale, origin, ..) = view;
    let map = |p: Point| [p[0] * scale[0] + origin[0], p[1] * scale[1] + origin[1]];
    let Some(display) = display(map) else { return [None; 10] };
    let crop_view = |project: &dyn Fn(Point) -> Point| CropView {
        vertical: display.zone.vertical().map(|y| project([0.0, y])[1]),
        sides: Side::BOTH.map(|side| display.zone.horizontal(side).map(|span| span.map(|x| project([x, 0.0])[0]))),
        limits: display.inward.map(|x| project([x, 0.0])[0]),
    };
    let inset = display.overview.as_ref().map(|outline| {
        let [bottom, top] = display.zone.vertical();
        let [left, right] = display.span;
        let origin = [left.midpoint(right), bottom.midpoint(top)];
        let span = outline.segments().iter().flatten().fold(
            (right - left).max(top - bottom),
            |span, p| span.max(2.0 * (p[0] - origin[0]).abs()).max(2.0 * (p[1] - origin[1]).abs()),
        );
        let scale = 218.0 / span;
        // One backing and up to 64 contour segments use at most 65 of the 172 bands.
        line([[681.0, 347.0], [919.0, 347.0]], 238.0, INSET_BACKING);
        let overview = |p: Point| {
            [
                800.0 + (p[0] - origin[0]) * scale,
                347.0 + (p[1] - origin[1]) * scale,
            ]
        };
        // Show enough of the traced contour to locate the valid strips.
        for &segment in outline.segments() {
            line(segment.map(overview), 3.0, [240, 240, 255, 230]);
        }
        crop_view(&overview)
    });
    if let Some(mut crop) = CROP.try_lock() {
        LayoutCrop::publish(&mut crop, layout, crop_window(crop_view(&map), inset, display.step));
    }
    display.samples
}
