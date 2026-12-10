//! Progress is a menu-owned screen. Its uncapped CSV scan runs on IniWriter. A new filter,
//! another menu opening or B immediately invalidates the previous worker reply.
use crate::model::{egg_progress::{browse::{Action, Page}, files, history::Filter, plot::Plot, Rule}, frame::Frame, menu::{input::Button, Menu}};
use crate::runtime::{features::egg_progress, scene::{self, Session}};
use core::fmt::Write;
use hos_lock::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy)]
struct Request { owner: Session, id: u64, filter: Filter, p1: i32, tracking: bool }
struct Table { page: Page, fighters: Vec<i32>, plot: Plot }
type ResultSlot = Option<(u64, Result<Box<Table>, ()>)>;
static REQUEST: Mutex<Option<Request>> = Mutex::new(None);
static REPLY: Mutex<ResultSlot> = Mutex::new(None);
static SERIAL: AtomicU64 = AtomicU64::new(0);

/// IniWriter only. Neither side holds a shared lock around disk I/O.
pub(crate) fn service() {
    let Some(req) = REQUEST.lock().take() else { return; };
    let current = || SERIAL.load(Ordering::Acquire) == req.id && scene::PRACTICE.owns(req.owner);
    if !current() { return; }
    let dir = egg_progress::dir();
    let answer = (|| {
        let fighters = files::fighters(&dir, req.p1).ok()?;
        let book = files::load_book(&dir).ok();
        if !current() { return None; }
        let page = files::page_while(&dir, book.as_ref(), req.filter, current).ok()?;
        let fighter = crate::engine::swap::trio::TrioFighter::from_kind(req.filter.fighter as u32)
            .map_or_else(|| format!("Fighter {}", req.filter.fighter), |f| f.name().to_owned());
        let plot = Plot::menu(&page, &fighter, req.tracking);
        Some(Box::new(Table { page, fighters, plot }))
    })().ok_or(());
    let mut reply = REPLY.lock();
    if current() { *reply = Some((req.id, answer)); }
}

#[derive(Default)]
pub(super) struct Ui { id: Option<u64>, owner: Option<Session>, p1: i32, tracking: bool, data: Option<Box<Table>>, failed: bool }
impl Ui {
    fn query_history(&mut self, owner: Session, f: Filter) {
        let id = SERIAL.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
        self.id = Some(id); self.owner = Some(owner); self.data = None; self.failed = false;
        *REPLY.lock() = None;
        *REQUEST.lock() = Some(Request { owner, id, filter: f, p1: self.p1, tracking: self.tracking });
    }
    pub(super) fn sync(&mut self, menu: Option<&Menu>, owner: Option<Session>) -> bool {
        use crate::model::menu::{table::Editor, Screen};
        let panel = menu.filter(|m| matches!(m.screen(), Some(Screen::External(Editor::EggProgress))));
        let open = panel.zip(owner);
        if self.owner.is_some() && open.is_none_or(|(_, s)| Some(s) != self.owner) {
            SERIAL.fetch_add(1, Ordering::AcqRel); *REQUEST.lock() = None; *REPLY.lock() = None; *self = Self::default();
        }
        let Some((m, owner)) = open else { return false; };
        if self.owner.is_none() {
            self.tracking = m.settings().menu.get(crate::model::egg_progress::TRACK).is_some_and(|row| row.get(1) == Some(&1));
            self.p1 = m.env().fighter_kinds[0].map_or(0, |v| v as i32);
            self.query_history(owner, Filter::enter(self.p1, Rule::effective(&m.settings().menu.egg_precision()))); return true;
        }
        if let Some(id) = self.id {
            if let Some((serial, answer)) = REPLY.lock().take() {
                if id == serial { self.failed = answer.is_err(); self.data = answer.ok(); self.id = None; return true; }
            }
        }
        false
    }
    pub(super) fn pending(&self) -> bool { self.id.is_some() }
    pub(super) fn history_button(&mut self, b: Button) {
        if let Some((table, owner)) = self.data.as_ref().zip(self.owner) {
            if let Action::Read(f) = Page::press(&table.page, b, &table.fighters) { self.query_history(owner, f); }
        }
    }
    pub(super) fn paint(&self, f: &mut Frame) {
        let _ = f.title.write_str("Eggs-ercise · Progress");
        if let Some(t) = &self.data { t.plot.frame(f); } else {
            let _ = f.crumb.write_str(if self.failed { "Could not read fighter history" } else { "Reading fighter history…" });
        }
        let _ = f.hint.write_str(Plot::HINT);
    }
}
