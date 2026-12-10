//! Commit a completed session on the writer thread. Retrying a failed JSON replacement must not
//! append the session again. No device or path knowledge here; tests can fail each storage step.
use std::io::{self, BufWriter, Write};

pub trait Append: Write {
    /// Position at EOF and return the rollback offset.
    fn begin(&mut self) -> io::Result<u64>;
    fn sync(&mut self) -> io::Result<()>;
    fn rollback(&mut self, original: u64) -> io::Result<()>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveIssue { Csv(io::ErrorKind), CsvRollback, Json(io::ErrorKind), Hold }

impl SaveIssue {
    pub fn csv(e: io::Error) -> Self { Self::Csv(e.kind()) }
    pub fn json(e: io::Error) -> Self { Self::Json(e.kind()) }
}

/// A sealed end survives every failure. Card-busy retries are bounded per file; a parked head
/// has no disk work until the next explicit Start. A scene hold consumes no attempts.
#[derive(Default)]
pub struct Retry { attempts: u8, json: bool, pub parked: bool }
impl Retry {
    pub fn failed(&mut self, issue: SaveIssue) {
        use io::ErrorKind::{Interrupted, ResourceBusy, WouldBlock};
        if issue == SaveIssue::Hold { return; }
        let json = matches!(issue, SaveIssue::Json(_));
        if json != self.json { self.attempts = 0; self.json = json; }
        if matches!(issue, SaveIssue::Csv(Interrupted | ResourceBusy | WouldBlock) | SaveIssue::Json(Interrupted | ResourceBusy | WouldBlock)) && self.attempts < 3 {
            self.attempts += 1;
        } else { self.parked = true; }
    }
    pub fn rearm(&mut self) { *self = Self::default(); }
}

#[derive(Default)]
pub struct Save { csv_done: bool, json_done: bool, rollback_failed: bool }

impl Save {
    pub fn csv_done(&self) -> bool { self.csv_done }
    // A failed rollback left an ambiguous prefix. On the next explicit Start it has to be
    // inspected for recovery by the transaction before a new append can run.
    pub fn rollback_failed(&self) -> bool { self.rollback_failed }
    pub fn recovered(&mut self) { self.rollback_failed = false; }
    /// The worker may retry this exact batch. Reject further appends if even restoring the partial
    /// file failed. For a malformed/oversize JSON, omit `replace` and report the original read issue.
    pub fn commit<A: Append>(
        &mut self, csv: &mut A, rows: impl FnOnce(&mut BufWriter<&mut A>) -> io::Result<()>,
        replace: Option<impl FnOnce() -> io::Result<()>>,
    ) -> Result<(), SaveIssue> {
        if self.rollback_failed { return Err(SaveIssue::CsvRollback); }
        if !self.csv_done {
            let original = csv.begin().map_err(SaveIssue::csv)?;
            let mut w = BufWriter::new(&mut *csv);
            let result = (if original == 0 { super::history::header(&mut w) } else { Ok(()) })
                .and_then(|_| rows(&mut w)).and_then(|_| w.flush());
            // BufWriter::drop would try to write again after a failed flush. Disarm it before rollback.
            let _ = w.into_parts();
            if let Err(error) = result.and_then(|_| csv.sync()) {
                if csv.rollback(original).is_err() { self.rollback_failed = true; return Err(SaveIssue::CsvRollback); }
                return Err(SaveIssue::csv(error));
            }
            self.csv_done = true;
        }
        if !self.json_done {
            if let Some(write) = replace { write().map_err(SaveIssue::json)?; }
            self.json_done = true;
        }
        Ok(())
    }
}
