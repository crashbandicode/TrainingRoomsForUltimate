//! Waiting-room reset adapter. Native facts are read outside all state locks.
use super::{Raw, Role, ACTIVE, LOADING};
use crate::engine::lobby::practice_policy::Context;
use crate::model::input_delay::MappedInputs;
use crate::model::state::quick_reset::{Pose, QuickReset};
use crate::runtime::features::{input_delay, notices};
use crate::runtime::game::natives;
use crate::runtime::lobby::training::practice;
use crate::runtime::macros::named_macros;
use crate::runtime::published;
use hos_lock::Mutex;
use std::sync::atomic::Ordering;

static QUICK: Mutex<QuickReset> = Mutex::new(QuickReset::new());
const NOT_READY: &str = "Wait for both practice fighters to finish loading";

pub(super) fn clear() {
    QUICK.lock().clear();
}

unsafe fn entries() -> Option<[usize; 2]> {
    if practice::context() != Some(Context::Waiting) || !practice::enabled() {
        return None;
    }
    Some([practice::entry(0)?, practice::entry(1)?])
}

pub(super) unsafe fn observe(origin: crate::runtime::scene::Session, raw: &Raw, nana: bool) {
    if !super::origin_live(origin) || nana || LOADING.load(Ordering::Acquire) {
        return;
    }
    let Some(entries) = entries() else { return };
    if !QUICK.lock().needs_pose(entries, raw.role.index()) {
        return;
    }
    let waiting = super::with_origin(origin, |s| {
        s.ids
            .is(crate::model::state::ids::C::StatusWait, raw.status)
    })
    .unwrap_or(false);
    if !waiting {
        return;
    }
    let actor = crate::runtime::features::placement::Actor { origin, accessor: raw.accessor, object: raw.object_id };
    let live = || actor.live();
    let Some([x, y, percent, lr]) = super::pose_fields(raw.accessor, &live) else { return; };
    let Some(stage) = crate::model::state::read_while_current(&live, || natives::stage_id()) else { return; };
    let pose = Pose {
        x, y, lr, percent,
        kind: raw.kind,
        situation: raw.situation,
        stage,
    };
    let mut quick = QUICK.lock();
    if super::PRACTICE.owns(origin) { quick.observe(entries, raw.role.index(), true, pose); }
}

/// On the game thread only. A temporary pair never reaches the slot writer.
unsafe fn request_for(origin: crate::runtime::scene::Session) -> Result<(), &'static str> {
    if !super::origin_live(origin) || !ACTIVE.load(Ordering::Acquire) || !practice::owned() {
        return Err(NOT_READY);
    }
    let entries = entries().ok_or(NOT_READY)?;
    let pair = QUICK.lock().pair(entries).ok_or(NOT_READY)?;
    let accepted = super::begin_temporary(origin, pair.map(Pose::record));
    if !accepted {
        return Err("A restore is already in progress");
    }
    // The waiting room's L + R + A restarts a drill's set as Training's reset hub does.
    if !super::origin_live(origin) { return Err(NOT_READY); }
    crate::runtime::features::session::reset(origin, crate::runtime::features::session::Reset::Waiting);
    if super::origin_live(origin) { super::hud_load(Role::Player.index(), true); }
    if super::origin_live(origin) { super::hud_load(Role::Cpu.index(), true); }
    Ok(())
}

/// Returns true when this chord owns the mapped poll, including while held.
/// # Safety
/// `controller` and `out` are the live mapping-call controller and output.
pub(crate) unsafe fn on_input(controller: usize, out: *mut MappedInputs) -> bool {
    if controller == 0 {
        return false;
    }
    let Some(origin) = crate::runtime::scene::receipt().filter(|&owner| super::origin_live(owner)) else { return false; };
    let raw = crate::runtime::macros::port::input::Controller::read(controller)
        .current_buttons
        .0;
    let eligible = practice::context() == Some(Context::Waiting)
        && practice::enabled()
        && practice::owned()
        && published::lra_reset()
        && !published::input_owners().any()
        && !named_macros::hook_queries().panel_visible;
    // rc.9 C14: the same AI check as Record's refusal (B4). It runs the pilot's export, so it is asked outside the lock,
    // and only while the chord is held where it counts; the model uses the answer of the chord's first poll.
    let p1_ai = eligible
        && QuickReset::chord_held(raw)
        && crate::model::recording::p1_driven_by_ai(
            natives::is_operation_cpu(0),
            crate::runtime::p1::cpu_pilot::emitting(),
            crate::runtime::ui::pilot_export(),
        );
    let quick = {
        let mut state = QUICK.lock();
        if !super::PRACTICE.owns(origin) { return false; }
        state.input(raw, eligible, || p1_ai)
    };
    if quick.refused {
        notices::refuse(crate::model::state::quick_reset::AI_REFUSAL);
        #[cfg(feature = "diag")]
        crate::runtime::diag_log::diagnostic(format_args!("[QuickReset] refused ai=true"));
    }
    let (consume, request_now) = (quick.consume, quick.request);
    if !consume || !super::origin_live(origin) {
        return false;
    }
    input_delay::clear(crate::model::input_delay::Clear::TrainingReset);
    if !super::origin_live(origin) { return false; }
    *out = MappedInputs::NEUTRAL;
    if request_now && request_for(origin) == Err(NOT_READY) {
        notices::upsert(
            0x28,
            "Quick Reset",
            NOT_READY,
            120,
            crate::model::notify::DEFAULT_COLOR,
        );
    }
    true
}
