use super::{preview, setups, Role, Raw};
use crate::model::state::costume_restore::{Fighter, Restore, Step};
use crate::model::state::settings::Mirroring;
use crate::runtime::roster::character_roster as roster;
use hos_lock::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Load {
    Numbered { slot: usize, mirroring: Mirroring, course: u32 },
    Setup(setups::Ticket),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Progress { Ready, Waiting, Refused }

#[derive(Clone, Copy)]
struct Pending {
    load: Load,
    stage: i32,
    restore: Restore,
}

static PENDING: Mutex<Option<Pending>> = Mutex::new(None);

pub(super) fn pending() -> bool { PENDING.lock().is_some() }

pub(super) fn numbered() -> Option<Load> {
    PENDING.lock().as_ref().map(|pending| pending.load).filter(|load| matches!(load, Load::Numbered { .. }))
}

pub(super) fn cancel(load: Load) {
    let mut pending = PENDING.lock();
    if pending.as_ref().is_some_and(|pending| pending.load == load) {
        *pending = None;
    }
}

/// Preserve the restore only for the roster install it requested.
pub(super) fn on_clear(saved: Option<(usize, u32, u8)>) -> bool {
    let mut pending = PENDING.lock();
    if saved.is_some() && saved == pending.as_ref().and_then(|pending| pending.restore.reloading()) {
        return true;
    }
    *pending = None;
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

pub(super) unsafe fn begin(load: Load, saved: [(i32, Option<u8>); 2]) -> Progress {
    if pending() { return Progress::Refused; }
    let Ok((identity, raws)) = preview::observe() else { return Progress::Refused; };
    let actors = active_pair(identity, &raws);
    advance(Pending { load, stage: identity.stage, restore: Restore::new(actors, saved) }, actors)
}

pub(super) unsafe fn service(load: Load, eligible: bool) -> Progress {
    let Some(pending) = *PENDING.lock() else { return Progress::Refused; };
    if pending.load != load { return Progress::Refused; }
    if pending.restore.reloading().is_some_and(|(role, _, _)| roster::saved_costume_pending(role == Role::Player.index())) {
        return Progress::Waiting;
    }
    if !eligible {
        cancel(load);
        return Progress::Refused;
    }
    let Ok((identity, raws)) = preview::observe() else {
        cancel(load);
        return Progress::Refused;
    };
    if pending.stage != identity.stage {
        cancel(load);
        return Progress::Refused;
    }
    advance(pending, active_pair(identity, &raws))
}

fn advance(mut pending: Pending, live: [Fighter; 2]) -> Progress {
    match pending.restore.step(live) {
        Step::Reload { role, kind, costume } => {
            // A normal save load stops the recorder. Exact restores must do so
            // before the roster admission check, which refuses during playback.
            if super::recorder::recording_or_playback() {
                super::recorder::on_load_request();
            }
            *PENDING.lock() = Some(pending);
            if roster::request_saved_costume(role == Role::Player.index(), kind, costume) {
                Progress::Waiting
            } else {
                cancel(pending.load);
                Progress::Refused
            }
        }
        Step::Ready => {
            cancel(pending.load);
            Progress::Ready
        }
        Step::Refused => {
            cancel(pending.load);
            Progress::Refused
        }
    }
}
