//! Both end products see exactly the same resolved rows. Only `target=0` is CSV-only.
use super::{adaptive::Book, history::{empty_session, CsvRow}, sessions::Ended, CourseSelection, Hitbox, Series, CELLS};
use std::io::{self, Write};

/// Borrowed only on the writer. `choices` and `captions` belong to the explicit Start, not
/// to the menu currently open. The sequence number comes from the
/// fighter file and is retained until the whole end transaction is settled.
pub struct Export<'a> {
    pub session: u64, pub end: &'a Ended, pub choices: &'a [CourseSelection], pub captions: &'a [String],
}

impl Export<'_> {
    fn targets(&self, mut visit: impl FnMut(CsvRow<'_>) -> io::Result<()>) -> io::Result<u32> {
        let start = self.end.start;
        let mut n = 0;
        for (i, &target) in self.end.batch.rows().iter().enumerate() {
            let Some((hitbox, number)) = target.hitbox(self.choices) else { continue; };
            let series = Series { fighter: start.fighter, rule: start.rule, hitbox };
            if !series.csv_valid(target.incomplete) || usize::from(target.cell) >= CELLS { continue; }
            let name = match hitbox {
                Hitbox::Any => "Any hit", Hitbox::Unassigned => "Unassigned",
                Hitbox::Trace(_) => match target.choice_index().and_then(|i| self.captions.get(i)) { Some(name) => name.as_str(), None => continue },
            };
            n += 1;
            visit(CsvRow { session: self.session, target: i as u32 + 1, date: start.date, series, number, cell: target.cell,
                sample: target.sample(), incomplete: target.incomplete, accuracy: !target.incomplete && start.accuracy && start.rule != super::Rule::Any,
                truncated: self.end.batch.truncated(), omitted: self.end.batch.omitted(), name })?;
        }
        Ok(n)
    }

    pub fn append(&self, w: &mut impl Write) -> io::Result<u32> {
        let written = self.targets(|r| r.write(w))?;
        if written == 0 {
            let s = self.end.start;
            empty_session(w, self.session, s.date, s.fighter, s.rule, self.end.batch.omitted())?;
        }
        Ok(self.end.batch.rows().len() as u32 - written)
    }

    /// Run on the writer's latest book, only after a successful CSV append. For a JSON-only
    /// retry, retain the prepared bytes or load the last durable book, never re-observe an
    /// already updated in-memory book. Empty runs do not create a group or a cell.
    pub fn observe(&self, book: &mut Book) -> io::Result<()> {
        self.targets(|r| { if !r.incomplete { book.record(r.series, r.cell, r.sample, r.accuracy); } Ok(()) }).map(|_| ())
    }
}
