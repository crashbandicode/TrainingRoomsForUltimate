//! Both end products see exactly the same resolved rows. Only `target=0` is CSV-only.
use super::{adaptive::Book, history::{empty_session, CsvRow}, sessions::Ended, CourseSelection, Hitbox, Series, CELLS};
use std::io::{self, Write};

/// Borrowed only on the writer. `choices` and `captions` belong to the explicit Start identified
/// by `end.start.settings`, not to the menu currently open. The sequence number comes from the
/// fighter file and is retained until the whole end transaction is settled.
pub struct Export<'a> {
    pub session: u64, pub end: &'a Ended, pub choices: &'a [CourseSelection], pub captions: &'a [String],
}

impl Export<'_> {
    fn targets(&self, mut visit: impl FnMut(CsvRow<'_>) -> io::Result<()>) -> io::Result<()> {
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "Progress batch does not match its Start");
        let start = self.end.start;
        for (i, &target) in self.end.batch.rows().iter().enumerate() {
            let (hitbox, number) = target.hitbox(self.choices).ok_or_else(invalid)?;
            let series = Series { fighter: start.fighter, rule: start.rule, hitbox };
            if !series.valid() || usize::from(target.cell) >= CELLS { return Err(invalid()); }
            let name = match hitbox {
                Hitbox::Any => "Any hit", Hitbox::Unassigned => "Unassigned",
                Hitbox::Trace(_) => self.captions.get(target.choice_index().ok_or_else(invalid)?).ok_or_else(invalid)?.as_str(),
            };
            visit(CsvRow { session: self.session, target: (i + 1) as u32, date: start.date, series, number, cell: target.cell,
                sample: target.sample(), accuracy: start.accuracy, truncated: self.end.batch.truncated(), omitted: self.end.batch.omitted(), name })?;
        }
        Ok(())
    }

    pub fn append(&self, w: &mut impl Write) -> io::Result<()> {
        if self.end.batch.rows().is_empty() {
            let s = self.end.start;
            empty_session(w, self.session, s.date, s.fighter, s.rule, self.end.batch.omitted())
        } else { self.targets(|r| r.write(w)) }
    }

    /// Run on the writer's latest book, only after a successful CSV append. For a JSON-only
    /// retry, retain the prepared bytes or load the last durable book, never re-observe an
    /// already updated in-memory book. Empty runs do not create a group or a cell.
    pub fn observe(&self, book: &mut Book) -> io::Result<()> {
        self.targets(|r| { book.record(r.series, r.cell, r.sample, r.accuracy); Ok(()) })
    }
}
