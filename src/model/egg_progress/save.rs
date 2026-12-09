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
pub enum SaveIssue { Csv, CsvRollback, Json }

#[derive(Default)]
pub struct Save { csv_done: bool, json_done: bool, rollback_failed: bool }

impl Save {
    /// The worker may retry this exact batch. Reject further appends if even restoring the partial
    /// file failed. For a malformed/oversize JSON, omit `replace` and report the original read issue.
    pub fn commit<A: Append>(
        &mut self, csv: &mut A, rows: impl FnOnce(&mut BufWriter<&mut A>) -> io::Result<()>,
        replace: Option<impl FnOnce() -> io::Result<()>>,
    ) -> Result<(), SaveIssue> {
        if self.rollback_failed { return Err(SaveIssue::CsvRollback); }
        if !self.csv_done {
            let original = csv.begin().map_err(|_| SaveIssue::Csv)?;
            let mut w = BufWriter::new(&mut *csv);
            let result = (if original == 0 { super::history::header(&mut w) } else { Ok(()) })
                .and_then(|_| rows(&mut w)).and_then(|_| w.flush());
            // BufWriter::drop would try to write again after a failed flush. Disarm it before rollback.
            let _ = w.into_parts();
            if result.and_then(|_| csv.sync()).is_err() {
                if csv.rollback(original).is_err() { self.rollback_failed = true; return Err(SaveIssue::CsvRollback); }
                return Err(SaveIssue::Csv);
            }
            self.csv_done = true;
        }
        if !self.json_done {
            if let Some(write) = replace { write().map_err(|_| SaveIssue::Json)?; }
            self.json_done = true;
        }
        Ok(())
    }
}
