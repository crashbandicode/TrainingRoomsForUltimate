//! The per-run hand-off. Only menu/INI workers own paths, JSON, label replacement and allocation.
use crate::model::{egg_progress::{self as model, adaptive::Book, files, save::SaveIssue, sessions::{self, Begin, Labels, Play, Start}, Rule, Sample, TargetRow, View, CELLS},
    eggs::{ProgressTarget, Run, TargetDriver}, hitbox_choice::CoursePrecision, notify::DEFAULT_COLOR, storage::ROOT};
use crate::runtime::scene::{self, Session};
use super::{hitbox_choice::EggRules, target_precision::PrecisionRun};
use hos_lock::Mutex;
use std::{path::{Path, PathBuf}, sync::{Arc, atomic::{AtomicBool, AtomicU64, Ordering}}, time::{SystemTime, UNIX_EPOCH}};
type Point = [f32; 2];

static FILES: Mutex<Option<sessions::Writer>> = Mutex::new(None);
static ENDS: AtomicBool = AtomicBool::new(false);
static NEXT: AtomicU64 = AtomicU64::new(1);

pub(crate) fn dir() -> PathBuf { Path::new(ROOT).join(files::FOLDER) }
fn note(owner: Session, text: &'static str) { let _ = super::notices::post_required_for(owner, "Eggs-ercise progress", text, 180, DEFAULT_COLOR); }

use model::{Settings, Grade};
pub(super) struct Prepared { start: Start, labels: Arc<Labels>, rules: CoursePrecision, view: View, adaptive: bool, book: Book }

impl Settings {
    /// Explicit Start, on the menu worker. No folder or file is created by opening a run.
    pub(super) fn read(self, owner: Session) -> Option<Prepared> {
        if !scene::PRACTICE.owns(owner) { return None; }
        let Some(date) = SystemTime::now().duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs()) else {
            note(owner, "Clock unavailable: this run is not tracked"); return None;
        };
        let loaded = files::load_book(&dir());
        let preserve_json = loaded.is_err();
        if let Err(issue) = &loaded { note(owner, issue.start_notice()); }
        let labels = Arc::new(Labels { choices: self.definition.required_hits().to_vec(), captions: self.captions, preserve_json });
        let start = Start { owner, fighter: -1, date, accuracy: self.definition.options.counters,
            rule: Rule::effective(&self.definition), settings: NEXT.fetch_add(1, Ordering::Relaxed) };
        Some(Prepared { start, labels, rules: self.definition, view: if self.accuracy_view { View::Accuracy } else { View::Speed },
            adaptive: self.adaptive, book: loaded.unwrap_or_default() })
    }
}

pub(super) struct Capture { play: Play, prepared: Option<Prepared>, muted: bool, stopped: bool }
pub(super) type Slot = Option<Box<Capture>>;

/// Menu worker. `slot` is borrowed only for the hand-off, never while reading the card.
pub(super) fn install(slot: &mut Slot, ready: Option<Prepared>) {
    if let Some(p) = slot.as_mut() { p.play.discard(); p.prepared = None; }
    let Some(ready) = ready else { retire(slot); return; };
    if slot.is_none() {
        let Ok((play, writer)) = sessions::reserve() else { note(ready.start.owner, "No memory: this run is not tracked"); return; };
        *FILES.lock() = Some(writer);
        *slot = Some(Box::new(Capture { play, prepared: None, muted: false, stopped: false }));
    }
    if let Some(p) = slot.as_mut() { p.play.install_labels(ready.labels.clone()); p.prepared = Some(ready); p.stopped = false; }
}

/// Worker only: release both allocations when a tracking-off Start or scene exit no longer needs them.
pub(super) fn retire(slot: &mut Slot) {
    if slot.as_ref().is_some_and(|p| !p.play.has_ends() && (p.stopped || p.prepared.as_ref().is_none_or(|c| !scene::PRACTICE.owns(c.start.owner)))) {
        *slot = None; *FILES.lock() = None;
    }
}

impl Capture {
    pub(super) fn begin_capture(&mut self, run: &mut Run, owner: Session, fighter: Option<i32>, explicit: bool) {
        let live = scene::PRACTICE.current().filter(|s| *s == owner);
        let Some(p) = self.prepared.as_mut() else { run.track_progress(false); return; };
        self.muted = false;
        let begin = if explicit {
            p.start.fighter = fighter.unwrap_or(-1);
            self.play.begin(p.start, live, true)
        } else { Play::reset(&mut self.play, live) };
        run.track_progress(begin == Begin::Tracked); run.set_adaptive(p.adaptive);
        if begin == Begin::Busy { note(owner, "Progress busy: this run is not tracked"); }
    }
    pub(super) fn active(&self) -> bool { self.play.current().is_some() }
    pub(super) fn end(&mut self, live: Option<Session>) {
        self.play.end(live);
        if self.play.has_ends() { ENDS.store(true, Ordering::Release); }
    }
    pub(super) fn stopped(&mut self, live: Option<Session>) { self.end(live); self.play.discard(); self.stopped = true; }
    fn record(&mut self, event: ProgressTarget, grade: Option<Grade>, fighter: Option<i32>, local: bool) {
        let Some(s) = self.play.current() else { return; };
        let Some(fighter) = fighter.filter(|&kind| kind == s.fighter) else { return; };
        let row = (event.expired || local).then(|| {
            let g = grade.filter(|g| g.serial == event.serial);
            let hit = model::attribution(s.rule, self.prepared.as_ref().map_or(0, |p| p.rules.required_hits().len()),
                g.and_then(|g| g.requested), g.and_then(|g| g.winner));
            TargetRow::new(event.cell, hit, Sample { frames: event.frames, expired: event.expired, wrong: g.map_or(0, |g| g.wrong) })
        });
        if Play::target(&mut self.play, scene::PRACTICE.current(), fighter, row) { note(s.owner, "Long run: saving the first 4096 targets"); }
    }
}

/// The scoring slot and its replacement draw share one mutable visit in simulation order.
pub(super) struct Driver<'a, F> {
    pub capture: Option<&'a mut Capture>, pub tracker: Option<&'a mut PrecisionRun>, pub rules: Option<&'a mut EggRules>,
    pub generation: u32, pub contact: F, pub old: Option<Grade>, pub request: Option<usize>,
}

impl<F> Driver<'_, F> {
    pub(super) fn finish(&mut self, run: &mut Run, fighter: Option<i32>, local: bool) {
        if let Some(t) = run.take_completed() {
            let grade = self.old.filter(|g| g.serial == t.serial).or_else(|| self.tracker.as_ref()?.grade(t.serial));
            if let Some(c) = self.capture.as_mut() { c.record(t, grade, fighter, local); }
        }
        if let Some(c) = self.capture.as_mut().filter(|_| run.ended()) { c.end(scene::PRACTICE.current()); }
    }
}
impl<F: FnMut(Option<&mut PrecisionRun>, Option<&mut EggRules>, u32, Point) -> Option<(bool, Option<f32>)>> TargetDriver for Driver<'_, F> {
    fn disc_contact(&mut self, serial: u32, at: Point) -> Option<(bool, Option<f32>)> {
        (self.contact)(self.tracker.as_deref_mut(), self.rules.as_deref_mut(), serial, at)
    }
    fn before_birth(&mut self, serial: u32, completed: Option<ProgressTarget>) {
        if let Some((tracker, rules)) = self.tracker.as_deref_mut().zip(self.rules.as_deref_mut()) {
            self.old = completed.and_then(|t| tracker.grade(t.serial));
            self.request = tracker.reserve_birth(self.generation, serial, rules);
        }
    }
    fn choose_birth_cell(&mut self, legal: [bool; CELLS], unit: f64) -> Option<usize> {
        let c = self.capture.as_deref_mut()?;
        let p = c.prepared.as_ref()?;
        let d = p.book.lottery(p.start.fighter, &p.rules, self.request, p.view, legal)?;
        if d.all_muted && !c.muted { note(p.start.owner, "All reachable cells muted: using even shares"); c.muted = true; }
        d.draw(unit)
    }
}

#[derive(Default)]
pub(super) struct FileWorker { transaction: files::Transaction, warned: Option<SaveIssue> }
impl FileWorker {
    pub(super) fn service(&mut self) {
        super::hitbox::service_progress_control();
        if !ENDS.swap(false, Ordering::AcqRel) { return; }
        let mut slot = FILES.lock();
        let Some(w) = slot.as_mut() else { return; };
        let mut retry = false;
        let retired = w.service(scene::PRACTICE.current(), |e| {
            match self.transaction.write(&dir(), e, || scene::PRACTICE.owns(e.start.owner)) {
                Ok(outcome) => {
                    if let files::Outcome::Preserved(_) = outcome { note(e.start.owner, "adaptive.json kept unchanged; CSV saved"); }
                    true
                }
                Err(issue) => {
                    if self.warned != Some(issue) {
                        let file = if issue == SaveIssue::Json { files::JSON.to_owned() } else { files::csv_name(e.start.fighter) };
                        let text = format!("{file}: {}", if issue == SaveIssue::CsvRollback { "could not undo partial append" } else { "save pending; retrying" });
                        super::notices::post_body("Eggs-ercise progress", crate::model::notify::Body::copied(&text), 180, DEFAULT_COLOR);
                        self.warned = Some(issue);
                    }
                    retry = true; false
                }
            }
        });
        if retired { *self = Self::default(); }
        if retired || retry { ENDS.store(true, Ordering::Release); }
    }
}
