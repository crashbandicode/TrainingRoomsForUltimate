//! The per-run hand-off. Only menu/INI workers own paths, JSON, label replacement and allocation.
use crate::model::{egg_progress::{self as model, adaptive::Book, files, save::SaveIssue, sessions::{self, Begin, Labels, Play, Start}, Rule, Sample, TargetRow, View, CELLS},
    eggs::{ProgressTarget, Run, TargetDriver}, notify::DEFAULT_COLOR, storage::ROOT};
use crate::runtime::scene::{self, Session};
use super::{hitbox_choice::EggRules, target_precision::PrecisionRun};
use hos_lock::Mutex;
use std::{path::{Path, PathBuf}, ptr, sync::{Arc, atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering}}};
type Point = [f32; 2];

static FILES: Mutex<Option<sessions::Writer>> = Mutex::new(None);
static ENDS: AtomicBool = AtomicBool::new(false);
static REARM: AtomicBool = AtomicBool::new(false);

pub(crate) fn dir() -> PathBuf { Path::new(ROOT).join(files::FOLDER) }
fn note(owner: Session, text: &'static str) { let _ = super::notices::post_required_for(owner, "Eggs-ercise progress", text, 180, DEFAULT_COLOR); }

use model::{Settings, Grade};
pub(super) struct Prepared { start: Start, labels: Arc<Labels>, view: View, adaptive: bool, book: Book }

impl Settings {
    /// Explicit Start, on the menu worker. No folder or file is created by opening a run.
    pub(super) fn read(self, owner: Session) -> Option<Prepared> {
        if !scene::PRACTICE.owns(owner) { return None; }
        let mut now = skyline::nn::time::PosixTime::default();
        let date = (skyline::nn::time::StandardUserSystemClock::GetCurrentTime(&mut now) == 0).then_some(now.time);
        let loaded = files::load_book(&dir());
        let preserve_json = loaded.is_err();
        if let Err(issue) = &loaded { note(owner, issue.start_notice()); }
        let start = Start { owner, fighter: -1, date, accuracy: self.definition.counts_egg_accuracy(), rule: Rule::effective(&self.definition) };
        let labels = Arc::new(Labels { rules: self.definition, captions: self.captions, preserve_json });
        let mut book = loaded.unwrap_or_default();
        book.limits = book.limits.for_run(self.strength);
        Some(Prepared { start, labels, view: if self.accuracy_view { View::Accuracy } else { View::Speed },
            adaptive: self.adaptive, book })
    }
}

pub(super) struct Capture { play: Play, prepared: Option<Prepared>, muted: bool }
pub(super) type Slot = Option<Box<Capture>>;

// Workers serialize on FILES. The consumer under RUN never takes FILES. BoxHandoff returns old
// labels and books to the worker; the single pool endpoint can be lent repeatedly across Starts.
static SETTINGS: crate::model::box_handoff::BoxHandoff<Option<Prepared>> = crate::model::box_handoff::BoxHandoff::new();
static POST_OWNER: AtomicU64 = AtomicU64::new(0);
static PARKED: AtomicPtr<Capture> = AtomicPtr::new(ptr::null_mut());
static POOL: AtomicBool = AtomicBool::new(false);

fn take_parked() -> Slot {
    let p = PARKED.swap(ptr::null_mut(), Ordering::AcqRel);
    // SAFETY: only Box::into_raw below publishes this unique endpoint. Only the swap winner owns it.
    (!p.is_null()).then(|| unsafe { Box::from_raw(p) })
}
pub(super) fn park_capture(slot: &mut Slot) {
    // A single endpoint exists per FILES writer. Owning its Box implies PARKED is empty.
    if let Some(p) = slot.take() { PARKED.store(Box::into_raw(p), Ordering::Release); }
}

pub(super) fn stage_capture(mut ready: Option<Prepared>) {
    let mut writer = FILES.lock();
    REARM.store(true, Ordering::Release);
    let mut first = None;
    if let Some(p) = ready.as_ref().filter(|_| writer.is_none()) {
        if let Ok((play, w)) = sessions::reserve() {
            *writer = Some(w); first = Some(Box::new(Capture { play, prepared: None, muted: false }));
            POOL.store(true, Ordering::Release);
        } else { note(p.start.owner, "No memory: this run is not tracked"); ready = None; }
    }
    park_capture(&mut first);
    POST_OWNER.store(ready.as_ref().map_or(0, |p| p.start.owner.serial()), Ordering::Release);
    SETTINGS.post(ready.map(|p| Box::new(Some(p))));
}

pub(super) fn claim_capture(slot: &mut Slot, owner: Session) {
    // Claim the endpoint before consuming SETTINGS: while posted, its owner excludes worker reap.
    if slot.is_none() { *slot = take_parked(); }
    let Some(p) = slot.as_mut() else { return; };
    p.play.discard();
    let installed = SETTINGS.take(|next| {
        let Some(ready) = next.as_ref().filter(|r| r.start.owner == owner) else { return false; };
        p.play.install_labels(ready.labels.clone()); // old Prepared still owns its old label Arc
        std::mem::swap(&mut p.prepared, next);
        true
    });
    if installed != Some(true) { park_capture(slot); }
}

fn reap_parked(writer: &mut Option<sessions::Writer>) {
    SETTINGS.reap();
    if SETTINGS.pending() {
        let owner = POST_OWNER.load(Ordering::Acquire);
        if scene::PRACTICE.current().is_some_and(|s| s.serial() == owner) { return; }
        if owner != 0 { SETTINGS.post(None); POST_OWNER.store(0, Ordering::Release); }
    }
    // Observe the park before testing the writer: Stop publishes its end first. A busy endpoint
    // stays available to Start. FILES serializes new settings posts with this idle-only retirement.
    if !PARKED.load(Ordering::Acquire).is_null() && writer.as_ref().is_some_and(sessions::Writer::idle) && take_parked().is_some() {
        *writer = None; POOL.store(false, Ordering::Release);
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
    pub(super) fn stopped(&mut self, live: Option<Session>) { self.end(live); self.play.discard(); }
    fn record(&mut self, event: ProgressTarget, grade: Option<Grade>, fighter: Option<i32>, local: bool) {
        let Some(s) = self.play.current() else { return; };
        let Some(fighter) = fighter.filter(|&kind| kind == s.fighter) else { return; };
        let row = (event.expired || local).then(|| {
            let g = grade.filter(|g| g.serial == event.serial);
            let hit = model::attribution(s.rule, self.prepared.as_ref().map_or(0, |p| p.labels.rules.required_hits().len()),
                g.and_then(|g| g.requested), g.and_then(|g| g.winner));
            let mut row = TargetRow::new(event.cell, hit, Sample { frames: event.frames, expired: event.expired, wrong: g.map_or(0, |g| g.wrong) });
            row.incomplete = event.incomplete || s.rule != Rule::Any && g.is_none();
            row
        });
        if Play::target(&mut self.play, scene::PRACTICE.current(), fighter, row) { note(s.owner, "Long run: saving the first 4096 targets"); }
    }
}

/// The scoring slot and its replacement draw share one mutable visit in simulation order.
type Contact<'a> = dyn FnMut(Option<&mut PrecisionRun>, Option<&mut EggRules>, u32, Point) -> Option<(bool, Option<f32>)> + 'a;
pub(super) struct Driver<'a> {
    pub capture: Option<&'a mut Capture>, pub tracker: Option<&'a mut PrecisionRun>, pub rules: Option<&'a mut EggRules>,
    pub generation: u32, pub contact: &'a mut Contact<'a>, pub old: Option<Grade>, pub request: Option<usize>,
}

impl Driver<'_> {
    pub(super) fn finish(&mut self, run: &mut Run, fighter: Option<i32>, local: bool) {
        if let Some(t) = run.take_completed() {
            let grade = self.old.filter(|g| g.serial == t.serial).or_else(|| self.tracker.as_ref()?.grade(t.serial));
            if let Some(c) = self.capture.as_mut() { c.record(t, grade, fighter, local); }
        }
        if let Some(c) = self.capture.as_mut().filter(|_| run.ended()) { c.end(scene::PRACTICE.current()); }
    }
}
impl TargetDriver for Driver<'_> {
    fn birth_camera(&self) -> Option<crate::model::late_hud::Camera> { unsafe { crate::runtime::late_hud::birth_camera() } }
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
        let d = p.book.lottery(p.start.fighter, &p.labels.rules, self.request, p.view, legal)?;
        if d.all_muted && !c.muted { note(p.start.owner, "All reachable cells muted: using even shares"); c.muted = true; }
        d.draw(unit)
    }
}

#[derive(Default)]
pub(super) struct FileWorker { transaction: files::Transaction, retry: model::save::Retry, warned: bool }

fn write_window() -> bool {
    use crate::{model::lobby_flag::Scene as Words, runtime::{lobby::game_mode, published::HOT_SWAP_IN_PROGRESS}};
    let before = scene::PRACTICE.observe();
    if HOT_SWAP_IN_PROGRESS.load(Ordering::Acquire) { return false; }
    let Some(m) = game_mode::current() else { return false; };
    sessions::write_admitted(before, Words { initialized: m.initialized, melee: m.melee, mode: m.mode }, scene::lobby_active())
        && game_mode::current() == Some(m) && scene::PRACTICE.observe() == before && !HOT_SWAP_IN_PROGRESS.load(Ordering::Acquire)
}

fn file_notice(text: &str) {
    super::notices::post_body("Eggs-ercise progress", crate::model::notify::Body::copied(text), 180, DEFAULT_COLOR);
}

impl FileWorker {
    pub(super) fn service(&mut self) {
        if !POOL.load(Ordering::Acquire) { return; }
        let mut slot = FILES.lock();
        reap_parked(&mut slot);
        if REARM.swap(false, Ordering::AcqRel) && self.retry.parked { self.retry.rearm(); self.warned = false; ENDS.store(true, Ordering::Release); }
        if self.retry.parked || !ENDS.swap(false, Ordering::AcqRel) { return; }
        let Some(w) = slot.as_mut() else { return; };
        let admitted = write_window();
        let mut pending = !admitted;
        let retired = w.service(admitted, |e| {
            let result = self.transaction.write(&dir(), e, write_window);
            if let Some(name) = self.transaction.preserved_csv.take() { file_notice(&format!("Original history kept as {name}")); }
            match result {
                Ok(outcome) => {
                    if let files::Outcome::Preserved(_) = outcome { file_notice("adaptive.json kept unchanged; CSV saved"); }
                    if self.transaction.skipped != 0 { file_notice(&format!("Skipped {} invalid target rows", self.transaction.skipped)); }
                    true
                }
                Err(issue) => {
                    self.retry.failed(issue);
                    if self.retry.parked && !self.warned {
                        let file = if matches!(issue, SaveIssue::Json(_)) { files::JSON.to_owned() } else { files::csv_name(e.start.fighter) };
                        file_notice(&format!("{file}: save paused; fix the card and press Start")); self.warned = true;
                    }
                    pending = !self.retry.parked; false
                }
            }
        });
        if retired { *self = Self::default(); }
        if retired || pending { ENDS.store(true, Ordering::Release); }
    }
}
