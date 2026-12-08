//! The clip editor's scrub, the game side (`model::macro_ui::scrub_track`): while In or Out is selected, each role's
//! body is held where the recording had it on that frame, the way a placement picker holds one (`placement`), and
//! put back when nothing is asked of it any more. A held body of the recorded fighter is also given that frame's
//! animation (`model::macro_ui::scrub_pose`), so the scrub shows the move.
//!
//! It runs on a role's own fighter frame, in Training and in the waiting room's practice. It reads the editor's
//! block through the published slot and takes no lock a plugin thread can hold: the holds' lock is only ever tried,
//! and only here.
//!
//! NOT YET SWITCH-RUN.
use super::{native_loan::BorrowAccess, placement};
use super::stage_geometry::RayProbe;
use crate::engine::macro_ui::scrub_pose::{asked_of, decide, drawn, partner_sleep, takes_partner, Act, FALL, WAIT};
use crate::engine::macro_ui::scrub_track::{can_stand, in_bounds, Ask, Block, Spot, POSE_NONE, POSE_SHOWN, SEEN_HELD, SEEN_IDLE, SEEN_OFF, SLOT};
use crate::engine::macros::{PackedPose, Pose};
use crate::model::crosshair::CpuPreview;
use crate::model::stage_geometry::{classify, Unread};
use crate::runtime::{game::natives, lobby::training::practice, scene, state_natives as state};

static SCRUB_ACCESS: BorrowAccess = BorrowAccess::new();

#[derive(Clone, Copy)]
struct Actor {
    origin: scene::Session,
    accessor: usize,
    object: u32,
}

impl Actor {
    #[inline(never)]
    unsafe fn from_live_accessor(origin: scene::Session, accessor: usize) -> Option<Self> {
        if !super::states::origin_live(origin) || accessor == 0 { return None; }
        let actor = Self { origin, accessor, object: natives::battle_object_id(accessor) };
        actor.live().then_some(actor)
    }

    #[inline(never)]
    unsafe fn live(self) -> bool {
        self.same(|| super::states::origin_live(self.origin))
    }

    unsafe fn same(self, allowed: impl Fn() -> bool) -> bool {
        self.accessor != 0 && allowed() && state::object_is_active(self.object)
            && state::object_accessor(self.object) == self.accessor && allowed()
    }
}

pub(super) fn retiring_in_place(owner: scene::Session) -> bool {
    let clock = &scene::PRACTICE;
    let same_owner = || clock.retiring_without_destruction(owner) || clock.closed_without_destruction(owner);
    if !same_owner() { return false; }
    let same_mode = match owner.scene() {
        crate::model::scene::Scene::Training => scene::is_native_training(),
        crate::model::scene::Scene::Lobby => scene::waiting_room_now(),
    };
    same_mode && same_owner()
}

pub(super) fn end_practice(owner: scene::Session) {
    if !super::record_place::installed() { return; }
    SCRUB_ACCESS.return_loan(|| {
        SLOT.with(|block| {
            if block.owned_by(owner) { unsafe { unwind(owner, block) } }
        });
    });
}

unsafe fn unwind(owner: scene::Session, block: &Block) {
    let Some(mut holds) = block.holds.try_lock() else { return; };
    for (index, hold) in holds.iter_mut().enumerate() {
        let Some(hold) = hold.take() else { continue; };
        let accessor = block.hold_accessor(index);
        let actor = Actor { origin: owner, accessor, object: hold.body() };
        let returning = || actor.same(|| retiring_in_place(owner));
        restore_hold(block, index, &hold, accessor, &returning);
        block.set_pose(index, POSE_NONE, PackedPose::NONE);
        block.set_seen(index, SEEN_IDLE);
    }
}

/// # Safety
/// The fighter frame of the role in `slot` (0 Player 1, 1 the CPU) on the game thread; `accessor` is that
/// fighter's own module accessor.
pub(super) unsafe fn frame(origin: scene::Session, slot: usize, accessor: usize) {
    if !practice::enabled() || !practice::owned() {
        return;
    }
    let Some(actor) = Actor::from_live_accessor(origin, accessor) else { return; };
    SLOT.with(|block| {
        if !block.owned_by(origin) || !actor.live() { return; }
        let Some(_loan) = SCRUB_ACCESS.enter(|| unwind(origin, block)) else { return; };
        let trace = (slot == 0).then(|| super::target_trace::HoldVisit::capture(block,
            placement::Actor { origin, accessor, object: actor.object })).flatten();
        if slot == 0 { super::scenario_copy::frame(block, accessor); }
        // Read before the ask: a frame that read an older ask reports the older generation (`Block::released`).
        let generation = block.generation();
        let Some(mut holds) = block.holds.try_lock() else { return };
        if !actor.live() { return; }
        // A hold made on another body (a swapped fighter, a new scene): the hold is dropped, for both roles, until the
        // editor asks for another frame.
        if holds[slot].is_some_and(|hold| hold.body() != actor.object || block.hold_accessor(slot) != actor.accessor) {
            // `forget` clears both roles' pose reports; the other role's body is still the one the scrub posed, and
            // its own frame lets it go by that report.
            let partner = block.pose(slot ^ 1);
            block.forget();
            block.set_pose(slot ^ 1, partner.0, partner.1);
        }
        // Nobody is asked any more: the other role's body is put back here too, on this callback, so the game never
        // tests the two fighters against each other with one home and one still held. It stays asleep and keeps its
        // hold: its own frame wakes it and lets it go (`put_back`).
        let ask = if super::target_trace::may_hold() { block.frame_ask(generation) } else { Ask::None };
        if let (Ask::None, Some(hold)) = (ask, holds[slot ^ 1].as_mut()) {
            if let Some(partner) = other_body(slot).and_then(|body| Actor::from_live_accessor(origin, body)).filter(|body| hold.body() == body.object && block.hold_accessor(slot ^ 1) == body.accessor) {
                put_back(block, slot ^ 1, hold, partner);
            }
        }
        let began = holds[slot].is_none();
        let seen = match point(block, &ask, &holds, slot, accessor) {
            Some(spot) => hold(block, generation, slot, &mut holds[slot], actor, spot),
            None => release(block, slot, &mut holds[slot], actor),
        };
        // This role's hold began here: the other role's first hold step runs here too, so neither body is free
        // beside a held one for a frame, to be pushed before its hold reads where it stands (`takes_partner`). It
        // is left asleep at its point: its own frames place it awake, as a hold that began on its own frame.
        if takes_partner(began, holds[slot].is_some(), holds[slot ^ 1].is_some()) {
            if let Some(partner) = other_body(slot).and_then(|body| Actor::from_live_accessor(origin, body)) {
                if let Some(spot) = point(block, &ask, &holds, slot ^ 1, partner.accessor) {
                    let taken = hold(block, generation, slot ^ 1, &mut holds[slot ^ 1], partner, spot);
                    block.set_seen(slot ^ 1, taken);
                    if let Some(hold) = holds[slot ^ 1].as_mut() {
                        leave_asleep(hold, partner);
                    }
                }
            }
        }
        if !actor.live() { return; }
        block.set_seen(slot, seen);
        block.ack(slot, generation);
        if let Some(trace) = trace {
            // Lift has placed the body but deliberately leaves it awake. The pose setter runs at Hold.
            let lifting = seen == SEEN_HELD && holds[slot].is_some_and(|h| !h.asleep);
            super::target_trace::hold_result(block, trace, lifting);
        }
    });
}

/// The other role's body, found as the placement picker finds the two: the CPU's for Player 1, Player 1's for the
/// CPU.
unsafe fn other_body(slot: usize) -> Option<usize> {
    if slot == 0 {
        super::recorder::cpu_body().map(|body| body.accessor)
    } else {
        natives::module_accessor(0)
    }
}

/// Nobody is asked any more, and this is the other role's frame: the body goes back where its hold found it, a
/// posed one with its plain animation and its ground shape made again. It is not woken here and its hold stays:
/// its own frame, after the game's frame function of that body, wakes it and lets it go (`partner_sleep`).
unsafe fn put_back(block: &Block, index: usize, hold: &mut CpuPreview, actor: Actor) {
    let accessor = actor.accessor;
    let live = || actor.live();
    if block.pose(index).0 == POSE_SHOWN {
        placement::restore_posed(accessor, hold.origin(), if hold.origin().grounded { WAIT } else { FALL }, &live);
        block.set_pose(index, POSE_NONE, PackedPose::NONE);
    } else {
        placement::restore_for(accessor, hold.origin(), &live);
    }
    leave_asleep(hold, actor);
}

/// A body placed from the other role's frame is asleep when that frame ends (`partner_sleep`): one still being
/// placed awake is put to sleep, and the hold is told (`CpuPreview::rest`).
unsafe fn leave_asleep(hold: &mut CpuPreview, actor: Actor) {
    let accessor = actor.accessor;
    if let Some(asleep) = partner_sleep(hold.asleep) {
        if !actor.live() { return; }
        hold.rest();
        state::set_sleep(accessor, asleep);
    }
}

/// Where this role's body is asked to be. The group's home is where the hold found the target role's body: its
/// hold's origin, which the block keeps when the target is let go while its partner is held (`Block::point`), or
/// where it stands now when it was not held.
unsafe fn point(block: &Block, ask: &Ask, holds: &[Option<CpuPreview>; 2], slot: usize, accessor: usize) -> Option<Spot> {
    block.point_for(ask, slot, |target| holds[target].map(|hold| hold.origin().at), |target| {
        if target == slot {
            return Some([natives::pos_x(accessor), natives::pos_y(accessor)]);
        }
        let pose = crate::engine::rr_host::live_pose(target);
        (pose.fighter_kind >= 0).then_some([pose.x, pose.y])
    })
}

/// Hold the body at `spot`, facing as recorded, and show the frame's animation on it (`pose`). A point outside the
/// camera's limits, one the stage rule does not let a body stand at (inside a solid, past a blast line), or one the
/// game pushed this body sideways off under this request (`Block::pushed`: a wall beside it, a floor's end) is not
/// taken: the body goes back, or stays, where the hold found it. `generation`: the request, as the frame read it
/// before the ask.
unsafe fn hold(block: &Block, generation: u32, index: usize, slot: &mut Option<CpuPreview>, actor: Actor, spot: Spot) -> u32 {
    let accessor = actor.accessor;
    let live = || actor.live();
    if !live() { return SEEN_IDLE; }
    let Some(limits) = natives::camera_limit_range() else { return release(block, index, slot, actor) };
    let body = actor.object;
    if !in_bounds(spot.at, limits) || block.refused(index, generation, body, spot.at) || !block.standable(index, generation, spot.at, || stands(accessor, spot.at)) {
        release(block, index, slot, actor);
        return SEEN_OFF;
    }
    if slot.is_some_and(|hold| hold.body() != actor.object || block.hold_accessor(index) != accessor) {
        *slot = None;
    }
    block.claim_hold_accessor(index, accessor);
    let sleep = |asleep| {
        if !live() { return false; }
        state::set_sleep(accessor, asleep);
        true
    };
    let Some(asleep) = placement::hold_at(slot, accessor, body, spot.at, false, &live, &sleep) else {
        block.set_pose(index, POSE_NONE, PackedPose::NONE);
        return SEEN_IDLE;
    };
    // The hold's report is about the write of the frame before; the body is where the game left it until this write.
    if block.pushed(index, generation, body, spot.at, slot.and_then(|hold| hold.displaced).map(|moved| moved.at)) {
        release(block, index, slot, actor);
        return SEEN_OFF;
    }
    if !live() { return SEEN_IDLE; }
    state::set_lr(accessor, spot.facing);
    pose(block, index, actor, spot, asleep);
    SEEN_HELD
}

/// The shared stage rule for a point, read by the placement ray through this role's own body on its own frame. The
/// block asks it again for a new shown frame or a changed world point. A stage that cannot be read lets nobody stand.
unsafe fn stands(accessor: usize, at: [f32; 2]) -> bool {
    let Some(blast) = super::tech_surfaces::blast_bounds() else { return false };
    can_stand(RayProbe::new(accessor).ok_or(Unread).and_then(|mut stage| classify(&mut stage, blast, at)))
}

/// The frame's animation on a held body (SM1). The scrub sets it once to make the body its own, and again only
/// when the game shows another animation or frame; at rate 0 and without its script lines: the scripts sleep
/// under the hold, and the game would otherwise run them up to the frame the animation starts at, hitbox lines
/// included. A body is asked only for an animation it has: the game starts one without that test. The role's
/// frame then reports what the game shows. `asleep`: the hold's own report for this frame. The body's kind is
/// the role's, as its fighter frame published it.
unsafe fn pose(block: &Block, index: usize, actor: Actor, spot: Spot, asleep: bool) {
    let accessor = actor.accessor;
    let live = || actor.live();
    if !live() { return; }
    let mut owned = block.pose(index).0 == POSE_SHOWN;
    let kind = crate::engine::rr_host::live_pose(index).fighter_kind;
    let read = || {
        if !live() { return None; }
        let motion = natives::motion_kind(accessor);
        if !live() { return None; }
        let frame = natives::motion_frame(accessor);
        live().then_some((motion, frame))
    };
    let asked = asked_of(spot.pose, |motion| live() && natives::is_anim_resource(accessor, motion));
    let Some(before) = read() else { return; };
    match decide(spot.kind, asked, kind, asleep, owned, before) {
        Act::Set(pose) => {
            // The pose starts from a normal hit status: the game sets this move's
            // intangible frames itself, and would leave an earlier pose's on the body (hardware, 2026-11-28).
            if !live() { return; }
            super::hide_cpu::hurtbox_normal(accessor);
            if !live() { return; }
            // If change_motion reenters departure, hand back the posed loan.
            block.set_pose(index, POSE_SHOWN, PackedPose::pack(pose));
            owned |= natives::change_motion(accessor, pose.motion, pose.frame, 0.0, false);
            // A set the game did not take leaves nothing of the scrub's on the body: the report below says none.
            if live() && natives::motion_kind(accessor) != pose.motion {
                if !live() { return; }
                natives::change_motion(accessor, FALL, 0.0, 1.0, true);
            }
        }
        Act::Plain => {
            if !live() { return; }
            super::hide_cpu::hurtbox_normal(accessor);
            if !live() { return; }
            natives::change_motion(accessor, FALL, 0.0, 1.0, true);
        }
        Act::Keep => {}
    }
    if !live() { return; }
    let Some(shown) = read() else { return; };
    let state = drawn(spot.kind, asked, kind, asleep, owned, shown);
    block.set_pose(index, state, PackedPose::pack(Pose { motion: shown.0, frame: shown.1 }));
    #[cfg(feature = "diag")]
    super::scrub_pose_probe::note(index, block.shown(), state, spot.pose, shown);
}

/// Let the body go: awake again and back where the hold found it. A body the scrub posed gets its plain animation
/// first, with no blend from the pose, and its ground shape made again before its place is written
/// (`placement::restore_posed`); it is woken last, so it never wakes with a move on it. Any other body is let go
/// as before. A hold of another body (a swapped fighter, a new scene) is only forgotten.
unsafe fn release(block: &Block, index: usize, slot: &mut Option<CpuPreview>, actor: Actor) -> u32 {
    let accessor = actor.accessor;
    let live = || actor.live();
    if !live() { return SEEN_IDLE; }
    if let Some(hold) = slot.as_ref() {
        if hold.body() == actor.object && block.hold_accessor(index) == accessor {
            restore_hold(block, index, hold, accessor, &live);
            if !live() { return SEEN_IDLE; }
            #[cfg(feature = "diag")]
            super::scrub_pose_probe::note(index, block.shown(), POSE_NONE, PackedPose::NONE, (natives::motion_kind(accessor), natives::motion_frame(accessor)));
        }
        *slot = None;
    }
    block.set_pose(index, POSE_NONE, PackedPose::NONE);
    SEEN_IDLE
}

unsafe fn restore_hold(block: &Block, index: usize, hold: &CpuPreview, accessor: usize, live: &dyn Fn() -> bool) {
    if block.pose(index).0 == POSE_SHOWN {
        placement::restore_posed(accessor, hold.origin(), if hold.origin().grounded { WAIT } else { FALL }, live);
        if hold.asleep && live() {
            state::set_sleep(accessor, false);
        }
    } else {
        if hold.asleep && live() {
            state::set_sleep(accessor, false);
        }
        placement::restore_for(accessor, hold.origin(), live);
    }
}
