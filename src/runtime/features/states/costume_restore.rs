use super::{preview, setups, Role, Raw};
use crate::model::state::costume_restore::{Fighter, Restore, Step};
use crate::model::state::settings::Mirroring;
use crate::runtime::roster::character_roster as roster;
use hos_lock::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Load {
    Numbered { slot: usize, mirroring: Mirroring, course: u32 },
    Setup(setups::Ticket),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Progress { Ready, Waiting, Refused }

#[derive(Clone, Copy)]
struct Pending {
    origin: crate::runtime::scene::Session,
    load: Load,
    stage: i32,
    restore: Restore,
}

static PENDING: Mutex<Option<Pending>> = Mutex::new(None);
static IN_PROGRESS: AtomicBool = AtomicBool::new(false);

pub(super) fn pending() -> bool { IN_PROGRESS.load(Ordering::Acquire) }

pub(super) fn numbered(origin: crate::runtime::scene::Session) -> Option<Load> {
    if !pending() { return None; }
    PENDING.lock().as_ref().filter(|pending| pending.origin == origin).map(|pending| pending.load).filter(|load| matches!(load, Load::Numbered { .. }))
}

pub(super) fn cancel(origin: Option<crate::runtime::scene::Session>, load: Load) {
    let mut pending = PENDING.lock();
    if pending.as_ref().is_some_and(|pending| pending.load == load && origin.is_none_or(|owner| pending.origin == owner)) {
        *pending = None;
        IN_PROGRESS.store(false, Ordering::Release);
    }
}

pub(super) fn holds(origin: crate::runtime::scene::Session, load: Load) -> bool {
    PENDING.lock().as_ref().is_some_and(|pending| pending.origin == origin && pending.load == load)
}

/// A native install can remain owned after a terminal refusal. End only the
/// named Setup that asked for this exact entry and palette, and leave INSTALL alone.
pub(super) fn refuse_setup_reload(role: usize, entry: usize, kind: u32, costume: u8) -> Option<setups::Ticket> {
    if !pending() { return None; }
    let mut pending = PENDING.lock();
    let current = pending.as_ref()?;
    let Load::Setup(ticket) = current.load else { return None; };
    if !super::PRACTICE.owns(current.origin) || !current.restore.matches_reload(role, entry, kind, costume) {
        return None;
    }
    *pending = None;
    IN_PROGRESS.store(false, Ordering::Release);
    Some(ticket)
}

/// Preserve the restore only for the roster install it requested.
pub(super) fn on_clear(saved: Option<(usize, u32, u8)>) -> bool {
    let mut pending = PENDING.lock();
    if saved.is_some() && saved == pending.as_ref().filter(|pending| super::PRACTICE.owns(pending.origin)).and_then(|pending| pending.restore.reloading()) {
        return true;
    }
    *pending = None;
    IN_PROGRESS.store(false, Ordering::Release);
    false
}

fn active_pair(identity: preview::Identity, raws: &[Raw; 2]) -> [Fighter; 2] {
    std::array::from_fn(|role| Fighter {
        entry: identity.entries[role],
        body: raws[role].object_id,
        kind: raws[role].kind,
        costume: unsafe { super::body_costume(raws[role].kind as u32, raws[role].accessor) },
    })
}

pub(super) unsafe fn begin(origin: crate::runtime::scene::Session, load: Load, saved: [(i32, Option<u8>); 2]) -> Progress {
    if !super::origin_live(origin) || pending() { return Progress::Refused; }
    let Ok((identity, raws)) = preview::observe() else { return Progress::Refused; };
    let actors = active_pair(identity, &raws);
    advance(Pending { origin, load, stage: identity.stage, restore: Restore::new(actors, saved) }, actors)
}

pub(super) unsafe fn service(origin: crate::runtime::scene::Session, load: Load, eligible: bool) -> Progress {
    if !super::origin_live(origin) { return Progress::Refused; }
    let snapshot = { let held = PENDING.lock(); *held };
    let Some(pending) = snapshot else { return Progress::Refused; };
    if pending.origin != origin || pending.load != load { return Progress::Refused; }
    if pending.restore.reloading().is_some_and(|(role, _, _)| roster::saved_costume_pending(role == Role::Player.index())) {
        return Progress::Waiting;
    }
    if !eligible {
        cancel(Some(origin), load);
        return Progress::Refused;
    }
    let Ok((identity, raws)) = preview::observe() else {
        cancel(Some(origin), load);
        return Progress::Refused;
    };
    if pending.stage != identity.stage {
        cancel(Some(origin), load);
        return Progress::Refused;
    }
    advance(pending, active_pair(identity, &raws))
}

fn advance(mut pending: Pending, live: [Fighter; 2]) -> Progress {
    if !super::origin_live(pending.origin) { return Progress::Refused; }
    match pending.restore.step(live) {
        Step::Reload { role, kind, costume } => {
            {
                let mut current = PENDING.lock();
                if !super::PRACTICE.owns(pending.origin) { return Progress::Refused; }
                *current = Some(pending);
                IN_PROGRESS.store(true, Ordering::Release);
            }
            if crate::model::state::costume_restore::admit_load_swap(
                || super::origin_live(pending.origin) && roster::request_saved_costume(pending.origin, role == Role::Player.index(), kind, costume),
                || { if super::origin_live(pending.origin) { super::recorder::on_load_request(pending.origin); } },
            ) {
                Progress::Waiting
            } else {
                cancel(Some(pending.origin), pending.load);
                Progress::Refused
            }
        }
        // The caller releases the hold after it publishes the normal load.
        Step::Ready => Progress::Ready,
        Step::Refused => {
            cancel(Some(pending.origin), pending.load);
            Progress::Refused
        }
    }
}
