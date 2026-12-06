//! Worker-to-game setup transactions. The only game-owned lock is taken by
//! service; UI reads a small facts copy and moves already-allocated jobs.
use super::costume_restore::{self, Load, Progress};
use crate::editors::setups::Res;
use crate::engine::mii::lifetime::Configuration;
pub(crate) use crate::model::state::setup_transaction::{Target, Ticket};
use crate::model::state::{
    file::SaveFile,
    machine::Role,
    record::SavedState,
    setup::{SetupRecord, MII_KINDS},
    setup_transaction::{self, Exchange, Facts, Prepared, Refusal},
};
use std::sync::atomic::{AtomicU64, Ordering};

static SESSION: AtomicU64 = AtomicU64::new(1);
/// What the game observed for the worker's transactions: a triple buffer the game writes (under `FACTS_WRITER`: callbacks on
/// more than one game thread take turns) and the menu worker reads (`facts`); neither side waits (the lock-free runtime: no plugin
/// thread takes a lock a game callback waits on).
static FACTS: hos_lock::TripleBuffer<Option<Facts<Configuration>>> = hos_lock::TripleBuffer::new(None);
/// The game's writers of `FACTS` take turns on this: only a value is copied while it is held (no native call, allocation or
/// `STATE` access). No plugin thread takes it.
static FACTS_WRITER: hos_lock::Mutex<()> = hos_lock::Mutex::new(());

/// Game threads: replace the facts the worker reads.
fn write_facts(origin: Option<crate::runtime::scene::Session>, facts: Option<Facts<Configuration>>) {
    let _turn = FACTS_WRITER.lock();
    if origin.is_some_and(|s| !super::PRACTICE.owns(s)) { return; }
    FACTS.write(facts);
}
static JOBS: Exchange<Job> = Exchange::new();
/// The game owns this existing job box until both costumes are ready. The
/// original exchange continues to own its reply/persistence lifetime.
static HELD_RESTORE: hos_lock::Mutex<Option<(Ticket, Box<Job>)>> = hos_lock::Mutex::new(None);
const BUSY: &str = "A setup is already being saved or restored";
const COSTUME_FAILED: &str = "Setup costume reload failed";

enum Action {
    /// `here`: both fighters where they stand now (Save setup here); otherwise the bound save's slot.
    Snapshot {
        pair: [SavedState; 2],
        miis: [Option<Configuration>; 2],
        here: bool,
    },
    Bind {
        prepared: Prepared<Configuration>,
        restore: bool,
    },
}
struct Job {
    target: Target,
    action: Action,
    result: Result<(), &'static str>,
    sequence: u64,
}
pub(crate) enum Outcome {
    Snapshot(SetupRecord),
    Bound,
}

fn decode(record: &SavedState) -> Result<Option<Configuration>, &'static str> {
    if !MII_KINDS.contains(&record.fighter_kind) {
        return Ok(None);
    }
    let value = record
        .mii
        .clone()
        .ok_or("Exact Mii identity missing; save this slot again")?;
    let config: Configuration =
        serde_json::from_value(value).map_err(|_| "Saved Mii identity is invalid")?;
    if config.canonical().class as i32 != record.fighter_kind {
        return Err("Saved Mii identity has the wrong class");
    }
    Ok(Some(config))
}

/// One record's saved Mii, as `saved_identities` reads a slot (`None` when it has none or it does not decode).
pub(super) fn saved_identity(record: &SavedState) -> Option<Configuration> {
    decode(record).ok().flatten()
}

pub(super) fn saved_identities(file: &SaveFile) -> [[Option<Configuration>; 5]; 2] {
    [&file.player, &file.cpu]
        .map(|records| std::array::from_fn(|i| decode(&records[i]).ok().flatten()))
}

pub(super) fn retire_session() {
    SESSION.fetch_add(1, Ordering::AcqRel);
    cancel_held_restore();
    clear_facts();
}

pub(super) fn clear_facts() {
    write_facts(None, None);
}

/// The menu worker (the one reader of `FACTS`): the facts the game wrote last.
fn facts() -> Result<Facts<Configuration>, &'static str> {
    let facts = FACTS.read().0.ok_or(Refusal::Ownership.message())?;
    if facts.session != SESSION.load(Ordering::Acquire) {
        return Err(Refusal::Session.message());
    }
    Ok(facts)
}

pub(crate) fn open(slot: usize, enabled: bool) -> Result<Target, &'static str> {
    if slot >= 5 {
        return Err(Refusal::Slot.message());
    }
    let facts = facts()?;
    Ok(Target {
        session: facts.session,
        slot,
        enabled,
    })
}

fn prepare(record: &SetupRecord) -> Result<Prepared<Configuration>, &'static str> {
    let pair = [
        record.player.to_saved(record.stage_id),
        record.cpu.to_saved(record.stage_id),
    ];
    let miis = [decode(&pair[0])?, decode(&pair[1])?];
    Prepared::new(record, miis).map_err(|_| "Setup contains invalid saved fighter values")
}

pub(crate) fn validate_selection(target: Target, record: &SetupRecord, restore: bool) -> Res<()> {
    prepare(record)?
        .validate(target, &facts()?, restore)
        .map_err(Refusal::message)
}

fn enqueue(target: Target, action: Action) -> Result<Ticket, &'static str> {
    let job = Box::new(Job {
        target,
        action,
        result: Ok(()),
        sequence: 0,
    });
    JOBS.submit(job).map_err(|_| BUSY)
}

pub(crate) fn request_snapshot(target: Target, here: bool) -> Result<Ticket, &'static str> {
    if target.slot >= 5 {
        return Err(Refusal::Slot.message());
    }
    let facts = facts()?;
    if target.session != facts.session {
        return Err(Refusal::Session.message());
    }
    if here {
        facts.here(target).map_err(Refusal::message)?;
    }
    enqueue(
        target,
        Action::Snapshot {
            pair: std::array::from_fn(|_| SavedState::never_saved()),
            miis: [None; 2],
            here,
        },
    )
}

pub(crate) fn request_bind(target: Target, record: &SetupRecord, restore: bool) -> Res<Ticket> {
    let prepared = prepare(record)?;
    prepared
        .validate(target, &facts()?, restore)
        .map_err(Refusal::message)?;
    enqueue(target, Action::Bind { prepared, restore })
}

/// Keep polling accepted tickets on the worker even if a panel closes. The job
/// allocation and any serialization are retired here, never on a game hook.
pub(crate) fn poll(ticket: Ticket) -> Option<Result<Outcome, &'static str>> {
    if JOBS
        .cancel_pending_if(ticket, |job| {
            job.target.session != SESSION.load(Ordering::Acquire)
        })
        .is_some()
    {
        return Some(Err(Refusal::Session.message()));
    }
    let job = JOBS.poll(ticket)?;
    Some((|| {
        job.result?;
        if job.target.session != SESSION.load(Ordering::Acquire) {
            return Err(Refusal::Session.message());
        }
        match job.action {
            Action::Snapshot { pair, miis, .. } => {
                setup_transaction::export_pair("Setup", pair, miis).map(Outcome::Snapshot)
            }
            Action::Bind { .. } => Ok(Outcome::Bound),
        }
    })())
}

pub(super) fn cancel_held_restore() {
    let held = HELD_RESTORE.lock().take();
    if let Some((ticket, mut job)) = held {
        costume_restore::cancel(None, Load::Setup(ticket));
        job.result = Err(Refusal::Ownership.message());
        JOBS.finish_game(ticket, job, false);
        crate::runtime::ui::worker::wake();
    }
}

/// Native service runs while a visible install suspends the P1 callback.
pub(super) fn answer_failed_costume_reload(ticket: Ticket) {
    let job = {
        let mut held = HELD_RESTORE.lock();
        if held.as_ref().is_some_and(|(owner, _)| *owner == ticket) {
            held.take().map(|(_, job)| job)
        } else {
            None
        }
    };
    if let Some(job) = job {
        finish_restore_refusal(ticket, job, COSTUME_FAILED);
    }
}

fn finish_restore_refusal(ticket: Ticket, mut job: Box<Job>, reason: &'static str) {
    job.result = Err(reason);
    JOBS.finish_game(ticket, job, false);
    crate::runtime::ui::worker::wake();
}

/// P1 game callback, before the ordinary enable gate (Y also works when disabled).
pub(super) unsafe fn service(origin: crate::runtime::scene::Session) {
    if !super::origin_live(origin) { return; }
    let session = SESSION.load(Ordering::Acquire);
    let observed = super::preview::observe().ok();
    let numbered_pending = costume_restore::numbered(origin).is_some();
    let current = observed.as_ref().and_then(|(identity, _)| {
        super::with_origin(origin, |state| Facts {
            session,
            owned: true,
            busy: numbered_pending || state.machine.setup_busy(),
            enabled: state.settings.enable,
            stage: identity.stage,
            kinds: identity.kinds,
            miis: identity.miis,
            situations: state.ids.situations(),
        })
    });
    write_facts(Some(origin), current);
    let held = {
        let mut held = HELD_RESTORE.lock();
        if !super::PRACTICE.owns(origin) { return; }
        held.take()
    };
    let resumed = held.is_some();
    let Some((ticket, mut job)) = held.or_else(|| JOBS.take_game()) else { return; };
    let load = Load::Setup(ticket);
    if let Action::Bind { prepared, restore: true } = &job.action {
        let saved = prepared.saved_costumes();
        if saved.iter().any(|(_, costume)| costume.is_some()) {
            let eligible = current.as_ref().is_some_and(|facts| prepared.validate(job.target, facts, true).is_ok());
            let progress = if resumed {
                costume_restore::service(origin, load, eligible)
            } else if eligible {
                costume_restore::begin(origin, load, saved)
            } else {
                // The ordinary transaction below reports the specific eligibility failure.
                Progress::Ready
            };
            match progress {
                Progress::Waiting => {
                    let mut held = HELD_RESTORE.lock();
                    if super::PRACTICE.owns(origin) && costume_restore::holds(origin, load) {
                        *held = Some((ticket, job));
                    } else {
                        drop(held);
                        finish_restore_refusal(ticket, job, COSTUME_FAILED);
                    }
                    return;
                }
                Progress::Refused => {
                    finish_restore_refusal(ticket, job, Refusal::Ownership.message());
                    return;
                }
                Progress::Ready => {}
            }
        }
    }
    let mut writing = false;
    let mut loading = false;
    job.result = (|| {
        let mut current = current.ok_or(Refusal::Ownership.message())?;
        if job.target.session != session || session != SESSION.load(Ordering::Acquire) {
            return Err(Refusal::Session.message());
        }
        if job.target.slot >= 5 {
            return Err(Refusal::Slot.message());
        }
        // Native observations are complete; both records and typed saved-Mii
        // values are now read/committed under one game-owner lock.
        super::with_origin(origin, |state| {
            if job.target.session != SESSION.load(Ordering::Acquire) {
                return Err(Refusal::Session.message());
            }
            current.busy = numbered_pending || state.machine.setup_busy();
            current.enabled = state.settings.enable;
            if current.busy {
                return Err(Refusal::Busy.message());
            }
            match &mut job.action {
                Action::Snapshot { here: true, .. } => {
                    current.here(job.target).map_err(Refusal::message)?
                }
                Action::Snapshot { pair, miis, .. } => {
                    *pair = [
                        state.machine.record(Role::Player, job.target.slot).clone(),
                        state.machine.record(Role::Cpu, job.target.slot).clone(),
                    ];
                    *miis = [
                        state.saved_miis[0][job.target.slot],
                        state.saved_miis[1][job.target.slot],
                    ];
                }
                Action::Bind { prepared, restore } => {
                    prepared
                        .validate(job.target, &current, *restore)
                        .map_err(Refusal::message)?;
                    if !state.machine.bind_setup(
                        job.target.slot,
                        prepared.pair(),
                        *restore,
                        &state.settings,
                        &mut state.rng,
                    ) {
                        return Err(Refusal::Busy.message());
                    }
                    let miis = prepared.miis();
                    state.saved_miis[0][job.target.slot] = miis[0];
                    state.saved_miis[1][job.target.slot] = miis[1];
                    job.sequence = super::HANDOFF_SEQ.fetch_add(1, Ordering::AcqRel);
                    writing = true;
                    loading = *restore;
                    if loading {
                        super::cover_buff_requests(origin, state);
                        super::LOADING.store(true, Ordering::Release);
                        super::KILLING.store(true, Ordering::Release);
                    }
                }
            }
            Ok(())
        })
        .unwrap_or(Err(Refusal::Ownership.message()))?;
        // Save setup here: both running bodies, read with Save's own reader and kept only if the same fighters (stage,
        // exact Miis) are still there after the read. No slot is written.
        if let (Action::Snapshot { pair, miis, here: true }, Some((identity, raws))) = (&mut job.action, &observed) {
            if !super::origin_live(origin) { return Err(Refusal::Ownership.message()); }
            let player = super::read_record(origin, &raws[0]).ok_or(Refusal::Ownership.message())?;
            if !super::origin_live(origin) { return Err(Refusal::Ownership.message()); }
            *pair = [player, super::read_record(origin, &raws[1]).ok_or(Refusal::Ownership.message())?];
            *miis = identity.miis;
            if super::preview::observe().ok().map(|v| v.0) != Some(*identity) || !super::origin_live(origin) {
                return Err(Refusal::Ownership.message());
            }
        }
        Ok(())
    })();
    costume_restore::cancel(Some(origin), load);
    JOBS.finish_game(ticket, job, writing);
    if writing {
        super::DIRTY.store(true, Ordering::Release);
    }
    super::announce_load(origin, loading, || crate::runtime::features::recorder::on_load_request(origin));
    crate::runtime::ui::worker::wake();
}

pub(super) struct WriterBind {
    ticket: Ticket,
    job: Box<Job>,
}
impl WriterBind {
    pub(super) fn sequence(&self) -> u64 {
        self.job.sequence
    }
    /// A in the Setup library binds and restores; Y binds only (`rr_host::setup_bound`).
    pub(super) fn restore(&self) -> bool {
        matches!(self.job.action, Action::Bind { restore: true, .. })
    }
}
pub(super) fn take_writer_bind() -> Option<WriterBind> {
    JOBS.take_writer()
        .map(|(ticket, job)| WriterBind { ticket, job })
}

/// Merge in the same sequence order as ordinary captures. The full pair enters
/// the writer mirror together; existing persist retry keeps it dirty on failure.
pub(super) fn apply_writer_bind(file: &mut SaveFile, binding: WriterBind) {
    let Action::Bind { prepared, .. } = &binding.job.action else {
        unreachable!()
    };
    let mut pair = prepared.pair();
    for (saved, mii) in pair.iter_mut().zip(prepared.miis()) {
        saved
            .attach_mii(mii)
            .expect("validated Mii configuration serialization");
    }
    let [player, cpu] = pair;
    file.player[binding.job.target.slot] = player;
    file.cpu[binding.job.target.slot] = cpu;
    JOBS.finish_writer(binding.ticket, binding.job);
    crate::runtime::ui::worker::wake();
}
