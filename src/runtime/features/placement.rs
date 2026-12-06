use super::{cpu::konst, native_loan::BorrowAccess, states, stage_geometry::{FloorRay, RayProbe}};
use crate::engine::macro_ui::scrub_track::can_stand;
use crate::model::cpu::ids::{C, UNRESOLVED};
use crate::model::crosshair::{self, BodyRead, CpuPreview, HoldClock, Origin, PreviewAct};
use crate::model::stage_geometry::{classify, Unread};
use crate::runtime::{game::{self, natives}, scene, state_natives as state};

/// Identity of the practice-owned fighter a placement action was issued for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Actor {
    pub(super) origin: scene::Session,
    pub(super) accessor: usize,
    pub(super) object: u32,
}

impl Actor {
    #[inline(never)]
    pub(super) unsafe fn from_live_accessor(origin: scene::Session, accessor: usize) -> Option<Self> {
        if accessor == 0 || !states::origin_live(origin) { return None; }
        let actor = Self { origin, accessor, object: natives::battle_object_id(accessor) };
        actor.live().then_some(actor)
    }

    /// Resolve an original native relationship by full object id while its source remains live.
    #[inline(never)]
    pub(super) unsafe fn related(self, object: u32) -> Option<Self> {
        use crate::model::state::read_while_current;
        let current = || self.live();
        if !read_while_current(&current, || state::object_is_active(object))? { return None; }
        let accessor = read_while_current(&current, || state::object_accessor(object))?;
        let actor = Self { origin: self.origin, object, accessor };
        (accessor != 0 && actor.live()).then_some(actor)
    }

    #[inline(never)]
    pub(super) unsafe fn live(self) -> bool {
        states::origin_live(self.origin)
            && state::object_is_active(self.object)
            && states::origin_live(self.origin)
            && state::object_accessor(self.object) == self.accessor
            && states::origin_live(self.origin)
    }
}

/// A placement borrows native sleep until its next wake or a same-mode practice close.
pub(super) struct SleepLoan {
    access: BorrowAccess,
    held: std::cell::UnsafeCell<Option<Actor>>,
}

// The nonblocking BorrowAccess serializes the cell. Callers never hold a cell reference across a native call.
unsafe impl Sync for SleepLoan {}

impl SleepLoan {
    pub(super) const fn new() -> Self {
        Self { access: BorrowAccess::new(), held: std::cell::UnsafeCell::new(None) }
    }

    pub(super) unsafe fn set_placement_sleep(&self, actor: Actor, asleep: bool, live: &dyn Fn() -> bool) -> bool {
        let Some(_access) = self.access.enter(|| self.return_placement_sleep(actor.origin)) else { return false; };
        if !live() { return false; }
        if asleep { *self.held.get() = Some(actor); }
        state::set_sleep(actor.accessor, asleep);
        if !asleep {
            let held = &mut *self.held.get();
            if *held == Some(actor) { *held = None; }
        }
        true
    }

    pub(super) fn end_placement_loan(&self, origin: scene::Session) {
        self.access.return_loan(|| unsafe { self.return_placement_sleep(origin) });
    }

    unsafe fn return_placement_sleep(&self, origin: scene::Session) {
        let Some(actor) = (&mut *self.held.get()).take_if(|actor| actor.origin == origin) else { return; };
        let returning = || super::scrub_hold::retiring_in_place(origin);
        if returning() && state::object_is_active(actor.object)
            && state::object_accessor(actor.object) == actor.accessor && returning()
        {
            state::set_sleep(actor.accessor, false);
        }
    }
}

/// The floor point a fighter stands on for a crosshair at `at`. With `platforms`, the first floor at or below the
/// crosshair's own height (one unit of slack above it), so a crosshair moved down past a platform finds the floor
/// under that platform; without, the main floor only, cast from the camera's top. `None`: no floor there, or the
/// floor reads are not granted.
pub(super) unsafe fn floor_under(body: usize, [x, y]: [f32; 2], platforms: bool) -> Option<[f32; 2]> {
    let [_, _, top, bottom] = natives::camera_limit_range()?;
    let ray = FloorRay::new(body)?;
    let top = if platforms { (y + 1.0).min(top) } else { top };
    let floor = ray.floor(x, [top, bottom], platforms)?;
    Some([x, floor.height(x)?])
}

#[inline(never)]
pub(super) unsafe fn ground_for(body: usize, [x, y]: [f32; 2], facing: f32, live: &dyn Fn() -> bool) {
    if !live() { return; }
    state::clear_speed_all(body);
    if !live() { return; }
    state::init_pos(body, &state::Vector3f { x, y, z: 0.0 });
    if !live() { return; }
    state::set_lr(body, facing);
    if !live() { return; }
    state::set_situation_kind(body, konst(C::SituationGround));
}

/// Stand on a floor point; the caller has checked the constants and grants.
#[inline(never)]
pub(super) unsafe fn stand_for(body: usize, at: [f32; 2], facing: f32, live: &dyn Fn() -> bool) {
    ground_for(body, at, facing, live);
    if !live() { return; }
    state::status_request(body, konst(C::StatusWait));
}

/// Place in the air; the caller has checked the constants and grants and requests the status. `init_pos`, as
/// `ground`: a fighter standing on a platform keeps its ground contact through `set_pos` and is pulled back onto it.
#[inline(never)]
pub(super) unsafe fn lift_for(body: usize, [x, y]: [f32; 2], facing: f32, live: &dyn Fn() -> bool) {
    if !live() { return; }
    state::clear_speed_all(body);
    if !live() { return; }
    state::init_pos(body, &state::Vector3f { x, y, z: 0.0 });
    if !live() { return; }
    state::set_lr(body, facing);
    if !live() { return; }
    state::set_situation_kind(body, konst(C::SituationAir));
}

/// Request Fall after the caller has checked the constants and grants.
#[inline(never)]
pub(super) unsafe fn fall_for(body: usize, live: &dyn Fn() -> bool) {
    if !live() { return; }
    state::status_request(body, konst(C::StatusFall));
}

/// Like Tech practice, reapply the hold because MotionModule sleep leaves physics running.
/// The caller has checked the constants and grants.
pub(super) unsafe fn hold_for(
    body: usize, [x, y]: [f32; 2], live: &dyn Fn() -> bool, sleep: &dyn Fn(bool) -> bool,
) -> bool {
    if !live() || !sleep(true) { return false; }
    if !live() { return false; }
    state::clear_speed_all(body);
    if !live() { return false; }
    state::set_pos(body, &state::Vector3f { x, y, z: 0.0 });
    live()
}

/// The constants and granted natives a picker's CPU preview reads and writes: the placement set and the body's own
/// position, situation and facing.
fn preview_ready() -> bool {
    use crate::model::{sites_pkg2 as s2, sites_pkg3 as s, sites_pkg4 as s4};
    ![C::StatusWait, C::StatusFall, C::SituationGround, C::SituationAir].map(konst).contains(&UNRESOLVED)
        && [
            s::STATE_CLEAR_SPEED_ALL_OFFSET,
            s::STATE_INIT_POS_OFFSET,
            s::STATE_SET_POS_OFFSET,
            s::STATE_SET_LR_OFFSET,
            s::STATE_SET_SITUATION_KIND_OFFSET,
            s::STATE_STATUS_REQUEST_OFFSET,
            s::STATE_SET_SLEEP_OFFSET,
            s2::POS_X_OFFSET,
            s2::POS_Y_OFFSET,
            s2::SITUATION_KIND_OFFSET,
            s4::POSTURE_LR_OFFSET,
        ]
        .into_iter()
        .all(game::granted)
}

/// One frame of a picker's hold on the CPU's body at its picked start (`model::crosshair::CpuPreview`): placed awake
/// with a Fall request first, then held asleep there, as the drill's own start does. With the body at the point the
/// game draws it there, or its own magnifier with the direction pointer when the point is out of the camera's view;
/// the game's `FLAG_IS_LOUPE` is read back. `Some(asleep)`; `None` when the preview cannot run here.
pub(super) unsafe fn track_preview(slot: &mut Option<CpuPreview>, body: usize, id: u32) -> bool {
    if !preview_ready() {
        return false;
    }
    crosshair::ensure_preview(slot, id, || Origin {
        at: [natives::pos_x(body), natives::pos_y(body)],
        grounded: natives::situation_kind(body) == konst(C::SituationGround),
        facing: natives::lr(body),
    });
    let loupe = konst(C::WorkFlagIsLoupe);
    if let Some(preview) = slot {
        preview.magnified = loupe != UNRESOLVED && natives::is_flag(body, loupe);
    }
    true
}

/// The hold's clock (`HoldClock`): the game's own frames of the bodies the holds hold.
static CLOCK: HoldClock = HoldClock::new();

/// The game ran a frame of this fighter: the fighter-frame wrapper, for every fighter, first thing after the
/// game's frame function returns.
pub(super) unsafe fn ran(fighter: usize) {
    CLOCK.ran(natives::fighter_accessor(fighter));
}

/// Read by the release tracer at the hold's seam, before this frame's write: the body's id with its flags (bit 32
/// the game has it on the ground, 33 a floor stand is asked, 34 its speed was read, 35 the hold reports it moved,
/// 36 and 37 this frame's act: 0 lift, 1 hold, 2 stand) and the game frame's low 24 bits from bit 40, then three
/// pairs of f32 words: the point asked for on this frame, where the game left the body, and its speed. The diag
/// build's `placement_probe` reads the body's animation and status beside it.
#[inline(never)]
#[no_mangle]
pub extern "C" fn placement_hold_seam(meta: u64, asked: u64, seen: u64, speed: u64) {
    std::hint::black_box((meta, asked, seen, speed));
}

/// `preview` for either fighter and either place (the placement picker). `grounded`: the body stands on its floor
/// point, awake, every frame; a body the hold had put to sleep is woken first.
#[inline(never)]
pub(super) unsafe fn hold_at(slot: &mut Option<CpuPreview>, body: usize, id: u32, at: [f32; 2], grounded: bool, live: &dyn Fn() -> bool, sleep: &dyn Fn(bool) -> bool) -> Option<bool> {
    if !live() { return None; }
    if !preview_ready() {
        *slot = None;
        return None;
    }
    // The body as the game left it, before this frame's write. A hold that cannot read the body's speed cannot
    // tell a moved body from a falling one: it does not run.
    let Some((speed_x, speed_y)) = super::recording_host::fighter_speed(body) else {
        *slot = None;
        return None;
    };
    let read = BodyRead {
        at: [natives::pos_x(body), natives::pos_y(body)],
        landed: natives::situation_kind(body) == konst(C::SituationGround),
        speed: Some([speed_x, speed_y]),
        frame: CLOCK.frame(usize::from(natives::module_accessor(0) != Some(body)), body),
    };
    let act = crosshair::hold_step(slot, id, grounded, || Origin { at: read.at, grounded: read.landed, facing: natives::lr(body) });
    if let Some(preview) = slot {
        preview.observe(at, read, grounded);
    }
    let pack = |[low, high]: [f32; 2]| u64::from(low.to_bits()) | (u64::from(high.to_bits()) << 32);
    let meta = u64::from(id) | (u64::from(read.landed) << 32) | (u64::from(grounded) << 33) | (1 << 34)
        | (u64::from(slot.is_some_and(|preview| preview.displaced.is_some())) << 35) | ((act as u64) << 36)
        | (u64::from(read.frame & 0xff_ffff) << 40);
    placement_hold_seam(meta, pack(at), pack(read.at), pack([speed_x, speed_y]));
    #[cfg(feature = "diag")]
    super::placement_probe::hold_state(meta, body);
    if !live() { return None; }
    if act != PreviewAct::Hold && slot.is_some_and(|preview| preview.asleep) {
        if !sleep(false) { return None; }
        if let Some(preview) = slot { preview.asleep = false; }
    }
    let asleep = match act {
        PreviewAct::Lift => {
            if !live() { return None; }
            lift_for(body, at, natives::lr(body), live);
            fall_for(body, live);
            false
        }
        PreviewAct::Hold => {
            if !live() { return None; }
            if let Some(preview) = slot { preview.asleep = true; }
            if !hold_for(body, at, live, sleep) { return None; }
            true
        }
        PreviewAct::Stand => {
            if !live() { return None; }
            stand_for(body, at, natives::lr(body), live);
            false
        }
    };
    if !live() { return None; }
    let loupe = konst(C::WorkFlagIsLoupe);
    if let Some(preview) = slot {
        preview.asleep = asleep;
        preview.magnified = loupe != UNRESOLVED && natives::is_flag(body, loupe);
    }
    Some(asleep)
}

/// The shared stage rule for a point, through this body's own ray: free for a body to be at (over the stage, in
/// open air or under the stage), not inside a solid and not past a blast line. A stage that cannot be read frees
/// nothing.
pub(super) unsafe fn free_at(body: usize, at: [f32; 2]) -> bool {
    let Some(blast) = super::tech_surfaces::blast_bounds() else { return false };
    can_stand(RayProbe::new(body).ok_or(Unread).and_then(|mut stage| classify(&mut stage, blast, at)))
}

/// Let go of a body the clip editor's scrub had posed. Its plain animation (`motion`: standing or falling) starts
/// with no blend from the pose, and the game makes the body's ground shape again from those joints, before
/// `restore` writes its place. The box the game pushes fighters by is taken from that shape when the place is
/// written: made from the posed joints, it pushed the two fighters apart after the release. Facing and situation
/// come first, so the shape is the one of the side the body will face. The no-blend is a one-shot of the game's:
/// it is armed only when the change is certain to follow (its native granted, and the fighter has the animation).
#[inline(never)]
pub(super) unsafe fn restore_posed(body: usize, origin: Origin, motion: u64, live: &dyn Fn() -> bool) {
    use crate::model::sites_pkg2::MOTION_CHANGE_HOOK_OFFSET;
    if !live() { return; }
    state::set_lr(body, origin.facing);
    if !live() { return; }
    state::set_situation_kind(body, konst(if origin.grounded { C::SituationGround } else { C::SituationAir }));
    if game::granted(MOTION_CHANGE_HOOK_OFFSET) && natives::is_anim_resource(body, motion) && live() {
        natives::set_next_no_comp(body);
    }
    if !live() { return; }
    natives::change_motion(body, motion, 0.0, 1.0, true);
    if !live() { return; }
    natives::ground_update_shape(body, true);
    restore_for(body, origin, live);
}

/// Put a previewed body back where its picker found it. A preview only exists where `preview_ready` held.
#[inline(never)]
pub(super) unsafe fn restore_for(body: usize, origin: Origin, live: &dyn Fn() -> bool) {
    if origin.grounded {
        stand_for(body, origin.at, origin.facing, live);
    } else {
        lift_for(body, origin.at, origin.facing, live);
        fall_for(body, live);
    }
}
