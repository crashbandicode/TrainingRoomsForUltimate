//! Shared practice placement and Trace Review camera (rc.14, `artifacts/rc14-eggsercise/SPEC.md` §V2.5 `camera`), the runtime half of
//! `model::btt_camera`: the game's own Training Fixed camera (mode 4) shows the whole stage while the mode is Placing, and the camera the game was in comes back on every placement exit. The switch is the game's own `change_active_camera`
//! (`game::natives::change_active_camera`), asked from Player 1's pass on the game thread with no lock held (the camera hooks
//! take the CPU lock). The row is the camera unit's: a rejected guard turns off this camera and nothing else (boundaries in
//! `tests/capabilities.rs`). Eden evidence: `tmp-deluxe/btt-camera/FINDINGS.md`, run `d2-btt-cam-1`.

use std::sync::atomic::{AtomicBool, Ordering};

use std::cell::Cell;

use crate::model::btt::{self as model, Camera, CameraRequests};
use crate::model::{scene::Scene, sites_pkg2, target_trace::MAX_CAMERA_SHIFT};
use crate::runtime::game::{self, natives};
use crate::runtime::{published, scene};

/// The camera unit's rows passed their guards (boot sets it); nothing here asks the game before.
static USABLE: AtomicBool = AtomicBool::new(false);
/// This mode holds the Fixed camera: the Hide Tech camera hooks put the game's own centre in, not Hide Tech's (`holding`).
static HOLD: AtomicBool = AtomicBool::new(false);
static RETIRED: AtomicBool = AtomicBool::new(false);
static MODE_LOAN: super::native_loan::Word = super::native_loan::Word::new();
static CENTRE_LOANS: [super::native_loan::Word; 3] = [const { super::native_loan::Word::new() }; 3];

static MODE_ACCESS: super::native_loan::BorrowAccess = super::native_loan::BorrowAccess::new();
static CENTRE_ACCESS: super::native_loan::BorrowAccess = super::native_loan::BorrowAccess::new();
static CENTRE_OWNER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

unsafe fn current_camera(owner: scene::Session, expected: usize) -> bool {
    expected != 0 && scene::receipt() == Some(owner) && manager() == expected
}

pub(super) unsafe fn write_centre(owner: scene::Session, camera: usize, value: [f32; 3]) {
    let Some(_borrow) = CENTRE_ACCESS.enter(|| restore_centre(owner)) else { return; };
    if !current_camera(owner, camera) { return; }
    if CENTRE_OWNER.swap(owner.serial(), Ordering::AcqRel) != owner.serial() {
        for loan in &CENTRE_LOANS { loan.restore(0, || 0, |_| {}); }
    }
    let field = (camera + sites_pkg2::CAMERA_CENTRE_FIELD) as *mut [f32; 3];
    let previous = field.read_volatile();
    for (i, loan) in CENTRE_LOANS.iter().enumerate() {
        loan.remember(field as usize + 4 * i, previous[i].to_bits(), value[i].to_bits());
    }
    if current_camera(owner, camera) { field.write_volatile(value); }
}

/// A mode change may run the native centre setup synchronously. Each loan has
/// its own nonblocking transaction, and the centre is handed back after the mode.
pub(super) fn end_practice(owner: scene::Session) {
    RETIRED.store(true, Ordering::Release);
    HOLD.store(false, Ordering::Release);
    OWNERS.clear();
    MODE_ACCESS.return_loan(|| restore_native(owner));
}

unsafe fn retiring_camera(owner: scene::Session) -> usize {
    if !scene::can_return_to(owner) { return 0; }
    let same_mode = match owner.scene() {
        Scene::Training => scene::is_native_training(),
        Scene::Lobby => scene::waiting_room_now(),
    };
    if same_mode && scene::can_return_to(owner) { manager() } else { 0 }
}

fn restore_native(owner: scene::Session) {
    if !USABLE.load(Ordering::Acquire) { return; }
    HOLD.store(false, Ordering::Release);
    if MODE_LOAN.held() {
        unsafe {
            let camera = retiring_camera(owner);
            let at = if camera == 0 { 0 } else { camera + sites_pkg2::CAMERA_MODE_FIELD };
            MODE_LOAN.restore(at, || (at as *const u32).read_volatile(), |original| {
                if retiring_camera(owner) == camera { natives::change_active_camera(camera, original as i32); }
            });
        }
    }
    CENTRE_ACCESS.return_loan(|| restore_centre(owner));
}

fn restore_centre(owner: scene::Session) {
    if CENTRE_OWNER.compare_exchange(owner.serial(), 0, Ordering::AcqRel, Ordering::Acquire).is_err() { return; }
    for (i, loan) in CENTRE_LOANS.iter().enumerate() {
        unsafe {
            let camera = retiring_camera(owner);
            let at = if camera == 0 { 0 } else { camera + sites_pkg2::CAMERA_CENTRE_FIELD + 4 * i };
            loan.restore(at, || (at as *const u32).read_volatile(), |original| {
                if retiring_camera(owner) == camera { (at as *mut u32).write_volatile(original); }
            });
        }
    }
}
/// Owners publish atomically; only the game thread holds save/restore state.
static OWNERS: CameraRequests = CameraRequests::idle();
struct GameCamera(Cell<Option<(scene::Session, usize, Camera)>>);
// SAFETY: only frame(), on the game thread, accesses this cell; state is copied and committed before native calls.
// Switch std thread_local! allocates TLS boxes, so the single game-thread state stays in static storage.
unsafe impl Sync for GameCamera {}
static CAMERA: GameCamera = GameCamera(Cell::new(None));

#[derive(Clone, Copy)]
struct ReviewCamera {
    owner: scene::Session,
    scene: Scene,
    manager: usize,
    stage: i32,
    saved: [f32; 3],
    fixed_depth: Option<f32>,
    settle: u8,
    request: u32,
    adjustments: u8,
}

struct ReviewSlot(Cell<Option<ReviewCamera>>);
// SAFETY: as for CAMERA, only the primary fighter's game pass reads or writes this slot.
unsafe impl Sync for ReviewSlot {}
static REVIEW: ReviewSlot = ReviewSlot(Cell::new(None));

/// Save before taking Fixed (its native setup may itself write the centre), and
/// restore on every same-manager exit, including a preview that began in Fixed.
unsafe fn review_camera(
    owner: scene::Session, want: bool, stage: Option<(Scene, i32)>, manager: usize, previous: Option<ReviewCamera>,
) -> Option<ReviewCamera> {
    let next = match (want, previous) {
        (false, previous) => {
            if let Some(p) = previous {
                write_centre(p.owner, manager, p.saved);
            }
            None
        }
        (true, Some(p)) => Some(p),
        (true, None) if manager != 0 => stage.and_then(|(scene, stage)| {
            let saved = ((manager + sites_pkg2::CAMERA_CENTRE_FIELD) as *const [f32; 3]).read_volatile();
            saved.into_iter().all(f32::is_finite).then_some(ReviewCamera {
                owner, scene, manager, stage, saved, fixed_depth: None, settle: 3, request: u32::MAX, adjustments: 0,
            })
        }),
        _ => None,
    };
    REVIEW.0.set(next);
    next
}

unsafe fn frame_review(mut review: ReviewCamera) {
    if review.settle > 0 {
        review.settle -= 1;
        REVIEW.0.set(Some(review));
        return;
    }
    let Some(frame) = super::target_trace::camera_frame() else { return; };
    if review.request != frame.request {
        review.request = frame.request;
        review.adjustments = 0;
    }
    if !current_camera(review.owner, review.manager) { return; }
    let field = (review.manager + sites_pkg2::CAMERA_CENTRE_FIELD) as *mut [f32; 3];
    let centre = field.read_volatile();
    if !centre.into_iter().all(f32::is_finite) { return; }
    let fixed_depth = *review.fixed_depth.get_or_insert(centre[2]);
    let depth = [centre[2], fixed_depth];
    if review.adjustments >= 2 {
        #[cfg(feature = "diag")]
        if review.adjustments == 2 {
            let _ = super::hitbox::trace_preview_shift(frame, depth);
            review.adjustments = 3; // report the final rendered bounds once
            REVIEW.0.set(Some(review));
        }
        return;
    }
    let Some((shift, fits)) = super::hitbox::trace_preview_shift(frame, depth) else { return; };
    if !super::target_trace::camera_frame_current(&frame) { return; }
    review.adjustments += 1;
    review.settle = 3; // projection reads the rendered camera, which lags a native centre write
    let mut next = core::array::from_fn(|axis| centre[axis] + shift[axis]);
    for (axis, value) in next[..2].iter_mut().enumerate() {
        let base = review.saved[axis];
        *value = value.clamp(base - MAX_CAMERA_SHIFT, base + MAX_CAMERA_SHIFT);
    }
    if next.iter().all(|v| v.is_finite()) && next.iter().zip(centre).any(|(a, b)| (a - b).abs() >= 0.25) {
        write_centre(review.owner, review.manager, next);
    } else {
        review.adjustments = 2;
    }
    #[cfg(feature = "diag")]
    crate::runtime::diag_log::enqueue_diagnostic(format_args!(
        "[TargetTrace] frame-camera cursor={} projected_fit={} shift={shift:?} centre={next:?}",
        frame.cursor, u8::from(fits),
    ));
    #[cfg(not(feature = "diag"))]
    let _ = fits;
    REVIEW.0.set(Some(review));
}

pub fn set_usable(on: bool) {
    USABLE.store(on, Ordering::Release);
}

/// Whether the mode holds the Fixed camera now: read by `cpu_camera_mode_hook` and `cpu_camera_setup_hook` before they take the CPU
/// lock (an atomic, no lock).
pub fn holding() -> bool {
    HOLD.load(Ordering::Acquire)
}

/// The camera manager, `**(main + 0x52b8f00)`, or 0 when either pointer does not read as an object.
pub(super) unsafe fn manager() -> usize {
    let first = ((game::text_base() + sites_pkg2::CAMERA_MANAGER_SLOT_OFFSET) as *const usize).read_volatile();
    let manager = if model::pointer_ok(first) { (first as *const usize).read_volatile() } else { 0 };
    if model::pointer_ok(manager) {
        manager
    } else {
        0
    }
}

/// Editors publish their game-thread placement state. Tech may also own the camera during a run.
pub(super) fn request(owner_bit: u8, want: bool) {
    OWNERS.request(owner_bit, want);
}

/// End the borrowed session even if a feature opens a fresh editor in the same P1 pass.
pub(crate) fn interrupt_placement() {
    OWNERS.interrupt();
}

/// Both CPU dispatch paths use the same session as the camera. This is an
/// atomic read, independent of whether the native camera rows were admitted.
pub(super) fn placing() -> bool {
    OWNERS.placement(covered()) || super::record_place::holding()
}

fn covered() -> bool {
    published::input_owners().covers_strip() || super::states::is_loading()
}

pub(super) fn placement_pad(buttons: u32) -> Option<crate::model::edge_juggle::perfect::Correction> {
    if placing() { crate::model::edge_juggle::Phase::Place.held_pad(buttons) } else { None }
}

/// Finalize both holds after the primary player's editor passes.
pub(super) fn update_placement() -> bool {
    OWNERS.request(model::EGG_ZONE_OWNER, super::egg_zone::wizard_active());
    OWNERS.request(model::EDGE_JUGGLE_OWNER, super::edge_juggle::placement_active());
    OWNERS.request(model::RECORD_PLACE_OWNER, super::record_place::placement_active());
    OWNERS.request(model::TRACE_CAMERA_OWNER, super::target_trace::visible());
    OWNERS.camera_wanted(covered())
}

/// Step once per game frame, after placing owners publish their requests.
/// # Safety
/// Player 1's non-Nana game-thread callback; no plugin lock is held.
pub unsafe fn frame(origin: Option<scene::Session>, want: bool) {
    if !USABLE.load(Ordering::Acquire) { return; }
    let Some(owner) = origin else { return; };
    let Some(_borrow) = MODE_ACCESS.enter(|| restore_native(owner)) else { return; };
    if scene::receipt() != Some(owner) { return; }
    if RETIRED.swap(false, Ordering::AcqRel) { CAMERA.0.set(None); REVIEW.0.set(None); }
    let manager = manager();
    let scene = scene::current();
    let previous = REVIEW.0.get();
    if let Some(review) = previous {
        if scene.is_none() && review.manager == manager && scene::practice_scene() == Some(review.scene) {
            // A fighter swap can temporarily suppress practice while retaining
            // the same camera. Defer the restoration until native reads are safe.
            HOLD.store(false, Ordering::Release);
            return;
        }
    }
    let want_review = want && super::target_trace::visible();
    let stage = scene.filter(|_| manager != 0 && (want_review || previous.is_some()))
        .map(|scene| (scene, natives::stage_id()));
    let same_camera = previous.filter(|p| p.owner == owner && p.manager == manager && stage == Some((p.scene, p.stage)));
    if previous.is_some() && same_camera.is_none() {
        CAMERA.0.set(None);
    }
    if !current_camera(owner, manager) { CAMERA.0.set(None); HOLD.store(false, Ordering::Release); return; }
    let review = review_camera(owner, want_review, stage, manager, same_camera);
    let mode = (manager != 0 && scene.is_some()).then(|| ((manager + sites_pkg2::CAMERA_MODE_FIELD) as *const i32).read_volatile());
    let mut camera = CAMERA.0.get().filter(|(s, m, _)| *s == owner && *m == manager)
        .map_or(Camera::IDLE, |(_, _, camera)| camera);
    let act = camera.step(want, mode);
    HOLD.store(camera.holding(), Ordering::Release);
    CAMERA.0.set(Some((owner, manager, camera)));
    let Some(to) = act else {
        if let (Some(review), Some(model::FIXED)) = (review, mode) {
            frame_review(review);
        }
        return;
    };
    if !current_camera(owner, manager) { return; }
    let changed = natives::change_active_camera(manager, to);
    // The native may have reentered departure or replaced the manager. A
    // synchronous handback still needs the actual mode written by this call.
    let active = current_camera(owner, manager);
    if !active && retiring_camera(owner) != manager { return; }
    if let Some(before) = mode {
        let at = manager + sites_pkg2::CAMERA_MODE_FIELD;
        MODE_LOAN.remember(at, before as u32, (at as *const u32).read_volatile());
    }
    if !current_camera(owner, manager) { return; }
    // Returning to a user's original Fixed mode runs its native setup hook.
    // Reapply the saved centre only after that hook has returned.
    if to == model::FIXED && review.is_none() {
        if let Some(p) = same_camera {
            write_centre(p.owner, manager, p.saved);
        }
    }
    #[cfg(feature = "diag")]
    crate::runtime::diag_log::enqueue_diagnostic(format_args!(
        "[Btt] camera want={want} mode_before={mode:?} mode_after={} changed={changed:?}",
        ((manager + sites_pkg2::CAMERA_MODE_FIELD) as *const i32).read_volatile()
    ));
    #[cfg(not(feature = "diag"))]
    let _ = changed;
}
