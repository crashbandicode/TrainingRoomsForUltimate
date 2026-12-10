//! Two reserved batches. The game owns an unfinished prefix; the writer owns every published end.
//! A reset never touches an in-flight write, allocates a replacement, or reloads settings.
use super::{Batch, Rule, TargetRow};
use crate::model::{owned_ring::OwnedRing, scene::session::Session};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Admission for an already sealed end. A live receipt must agree with the native words;
/// without a receipt only the positively known 13.0.5 ordinary local match tuple is admitted.
pub fn write_admitted(clock: crate::model::scene::session::Observation, words: crate::model::lobby_flag::Scene, lobby_active: bool) -> bool {
    if !clock.settled() || !words.initialized { return false; }
    match clock.session() {
        Some(s) => crate::model::scene::session::eligible(true, Some(words), lobby_active) == Some(s.scene()),
        None => (words.melee, words.mode) == (0x01, 0x0101_0000),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Start {
    pub owner: Session, pub fighter: i32, pub rule: Rule, pub accuracy: bool, pub date: Option<u64>,
}

/// Immutable worker-owned metadata. The live slot and each finished batch share the exact
/// labels from their Start, even if the player edits the menu before the writer catches up.
#[derive(Default)]
pub struct Labels { pub rules: super::CoursePrecision, pub captions: Vec<String>, pub preserve_json: bool }

pub struct Ended { pub start: Start, pub batch: Batch, pub labels: Option<Arc<Labels>> }

struct Transfer { done: OwnedRing<Ended, 2>, free: OwnedRing<Batch, 2>, writing: AtomicUsize }

pub struct Play { transfer: Arc<Transfer>, batch: Option<Batch>, latched: Option<Start>, start: Option<Start>, labels: Option<Arc<Labels>> }
pub struct Writer { transfer: Arc<Transfer>, pending: Option<Ended> }

/// Called on the worker, only while tracking is requested. `&mut` endpoints serialize each end of
/// both mailboxes. There are exactly two batches in free/live/done/pending combined, forever.
pub fn reserve() -> Result<(Play, Writer), std::collections::TryReserveError> {
    let transfer = Arc::new(Transfer { done: OwnedRing::new(), free: OwnedRing::new(), writing: AtomicUsize::new(0) });
    let a = Batch::prepare()?;
    let b = Batch::prepare()?;
    // Empty ring; this is the only producer until the writer receives its endpoint.
    let _ = transfer.free.push(b);
    Ok((Play { transfer: transfer.clone(), latched: None, start: None, batch: Some(a), labels: None }, Writer { transfer, pending: None }))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Begin { Tracked, Off, Busy }

impl Play {
    /// At Start the old Prepared remains in the worker handoff while this reference is replaced.
    pub fn install_labels(&mut self, labels: Arc<Labels>) { self.labels = Some(labels); }
    pub fn current(&self) -> Option<Start> { self.start }
    pub fn has_ends(&self) -> bool { self.transfer.writing.load(Ordering::Acquire) != 0 }
    /// Explicit Start is the only place that can change the date, weights, labels or tracking mode.
    pub fn begin(&mut self, start: Start, live: Option<Session>, enabled: bool) -> Begin {
        self.latched = (enabled && live == Some(start.owner) && start.fighter >= 0).then_some(start);
        self.reset(live)
    }
    /// Call once per automatic reset. A Busy run stays untracked until the next Start/reset.
    pub fn reset(&mut self, live: Option<Session>) -> Begin {
        self.start = None;
        if let Some(batch) = self.batch.as_mut() { batch.restart(); }
        let Some(start) = self.latched.filter(|s| live == Some(s.owner)) else { self.latched = None; return Begin::Off; };
        if self.batch.is_none() { self.batch = self.transfer.free.pop(); }
        if self.batch.is_none() { return Begin::Busy; }
        self.start = Some(start);
        Begin::Tracked
    }
    pub fn discard(&mut self) {
        self.latched = None;
        self.start = None;
        if let Some(batch) = self.batch.as_mut() { batch.restart(); }
    }
    /// `None` is an Any/CPU break without a verified local issuer. Local origin and the owning
    /// primary fighter are checked even on the defender callback and the last tick of a session.
    pub fn target(&mut self, live: Option<Session>, fighter: i32, row: Option<TargetRow>) -> bool {
        let Some(start) = self.start else { return false; };
        if live != Some(start.owner) || fighter != start.fighter { return false; }
        let Some(batch) = self.batch.as_mut() else { return false; };
        if let Some(row) = row { batch.record(row) } else { batch.omit_unverified_break(); false }
    }
    /// Natural finish and explicit Stop have the same end. A duplicate finish posts nothing.
    pub fn end(&mut self, live: Option<Session>) {
        let Some(start) = self.start.take() else { return; };
        if live != Some(start.owner) { self.discard(); return; }
        if let Some(batch) = self.batch.take() {
            // A live batch implies at most one of the two is in the queue. Always retain ownership
            // on refusal rather than dropping an allocation in a game callback.
            self.transfer.writing.fetch_add(1, Ordering::Release);
            if let Err(retained) = self.transfer.done.push(Ended { start, batch, labels: self.labels.clone() }) {
                self.transfer.writing.fetch_sub(1, Ordering::Release);
                self.batch = Some(retained.batch);
                self.start = Some(retained.start);
            }
        }
    }
}

impl Writer {
    pub fn idle(&self) -> bool { self.transfer.writing.load(Ordering::Acquire) == 0 }
    /// Only the file worker calls this. `false` from write retains this exact session at the head
    /// for retry. Practice ownership admits capture; a separate write window admits sealed ends.
    pub fn service(&mut self, admitted: bool, write: impl FnOnce(&Ended) -> bool) -> bool {
        if !admitted { return false; }
        if self.pending.is_none() { self.pending = self.transfer.done.pop(); }
        let Some(end) = &self.pending else { return false; };
        if !write(end) { return false; }
        if let Some(mut end) = self.pending.take() {
            end.batch.restart();
            // Capacity invariant above: at most one other batch can be in `free`.
            let _ = self.transfer.free.push(end.batch);
            self.transfer.writing.fetch_sub(1, Ordering::Release);
        }
        true
    }
}
