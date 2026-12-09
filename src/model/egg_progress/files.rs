//! File-worker adapter for the two user-editable progress files. Reads never create a folder.
use super::{adaptive::{Book, FileIssue}, browse::Page, export::Export, history::{self, Filter}, save::{Append, Save, SaveIssue}, sessions::Ended};
use crate::model::store;
use std::{fs::{self, File, OpenOptions}, io::{self, BufReader, Seek, SeekFrom, Write}, path::{Path, PathBuf}};

pub const FOLDER: &str = "progress";
pub const JSON: &str = "adaptive.json";

// Numeric game kind, not a nickname or a localized display string. Stable and reversible on SD.
pub fn csv_name(kind: i32) -> String { format!("{kind}.csv") }

fn input(path: &Path) -> io::Result<Option<File>> {
    // Skyline's File::open does not reliably return NotFound; try_exists retains the typed error.
    if path.try_exists()? { File::open(path).map(Some) } else { Ok(None) }
}

pub fn load_book(dir: &Path) -> Result<Book, FileIssue> {
    store::with_file_errors(|| {
        let path = dir.join(JSON);
        let Some(file) = input(&path).map_err(|_| FileIssue::Unreadable)? else { return Ok(Book::default()); };
        let len = file.metadata().map_err(|_| FileIssue::Unreadable)?.len();
        Book::read(BufReader::new(file), len)
    })
}

pub fn fighters(dir: &Path, current: i32) -> io::Result<Vec<i32>> {
    store::with_file_errors(|| {
        let mut kinds = vec![current];
        if dir.try_exists()? {
            for entry in fs::read_dir(dir)? {
                let entry = entry?;
                let name = entry.file_name();
                let Some(s) = name.to_str().and_then(|n| n.strip_suffix(".csv")) else { continue; };
                if let Ok(kind) = s.parse::<i32>() {
                    if kind >= 0 && s == kind.to_string() && entry.file_type()?.is_file() {
                        if let Err(i) = kinds.binary_search(&kind) { kinds.insert(i, kind); }
                    }
                }
            }
        }
        Ok(kinds)
    })
}

pub fn page(dir: &Path, book: Option<&Book>, f: Filter) -> io::Result<Page> {
    page_while(dir, book, f, || true)
}

pub fn page_while(dir: &Path, book: Option<&Book>, f: Filter, live: impl Fn() -> bool) -> io::Result<Page> {
    struct Source<F>(File, F);
    impl<F: Fn() -> bool> io::Read for Source<F> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if !(self.1)() { return Err(io::ErrorKind::ConnectionAborted.into()); }
            self.0.read(buf)
        }
    }
    store::with_file_errors(|| match input(&dir.join(csv_name(f.fighter)))? {
        Some(file) => Page::read(BufReader::new(Source(file, live)), book, f), None => Page::read(io::empty(), book, f),
    })
}

/// Delay opening or creating the append handle until `Save` actually needs it: JSON-only retries
/// do not require a writable CSV. After a partial flush, truncate and sync the previous length.
struct Csv { path: PathBuf, file: Option<File> }
impl Csv { fn file(&mut self) -> io::Result<&mut File> { self.file.as_mut().ok_or(io::ErrorKind::NotConnected.into()) } }
impl Write for Csv {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> { self.file()?.write(b) }
    fn flush(&mut self) -> io::Result<()> { self.file()?.flush() }
}
impl Append for Csv {
    fn begin(&mut self) -> io::Result<u64> {
        let mut file = OpenOptions::new().create(true).append(true).open(&self.path)?;
        let pos = file.seek(SeekFrom::End(0))?; self.file = Some(file); Ok(pos)
    }
    fn sync(&mut self) -> io::Result<()> { self.file()?.sync_all() }
    fn rollback(&mut self, original: u64) -> io::Result<()> { self.file()?.set_len(original)?; self.sync() }
}

/// Exactly one of these belongs to the head of the ordered queue, even across retry passes.
#[derive(Default)]
pub struct Transaction { session: Option<u64>, save: Save, pub preserved_csv: Option<String>, pub skipped: u32 }

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome { Saved, Preserved(FileIssue) }

impl Transaction {
    /// One observable file-worker transaction boundary, including scan, append/sync and replace.
    #[inline(never)]
    pub fn write(&mut self, dir: &Path, end: &Ended, owns: impl Fn() -> bool) -> Result<Outcome, SaveIssue> {
        store::with_file_errors(|| self.write_inner(dir, end, owns))
    }

    // Claim an unused destination without any exists/rename overwrite race. Only unlink the bad
    // history after the entire copy is synced. On any failure the original is still available.
    fn preserve(&mut self, path: &Path, mut file: File, allowed: &dyn Fn() -> bool) -> Result<u64, SaveIssue> {
        file.rewind().map_err(SaveIssue::csv)?;
        let last = history::tail_session(BufReader::new(&file)).map_err(SaveIssue::csv)?;
        file.rewind().map_err(SaveIssue::csv)?;
        let base = path.file_name().and_then(|s| s.to_str()).ok_or(SaveIssue::Csv(io::ErrorKind::InvalidInput))?;
        for i in 1..=u64::MAX {
            if !allowed() { return Err(SaveIssue::Hold); }
            let name = format!("{base}.unreadable-{i}");
            let dest = path.with_file_name(&name);
            let mut copy = match OpenOptions::new().write(true).create_new(true).open(&dest) {
                Ok(f) => f, Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue, Err(e) => return Err(SaveIssue::csv(e)),
            };
            // Keep reads and writes bounded and recheck between chunks of a large history.
            let mut buf = [0u8; 8192];
            loop {
                use std::io::Read;
                let n = file.read(&mut buf).map_err(SaveIssue::csv)?; if n == 0 { break; }
                if !allowed() { return Err(SaveIssue::Hold); }
                copy.write_all(&buf[..n]).map_err(SaveIssue::csv)?;
            }
            if !allowed() { return Err(SaveIssue::Hold); }
            copy.sync_all().map_err(SaveIssue::csv)?; drop(copy); drop(file);
            if !allowed() { return Err(SaveIssue::Hold); }
            fs::remove_file(path).map_err(SaveIssue::csv)?;
            self.preserved_csv = Some(name); self.save.recovered();
            return Ok(last.checked_add(1).unwrap_or(1));
        }
        Err(SaveIssue::Csv(io::ErrorKind::AlreadyExists))
    }

    fn write_inner(&mut self, dir: &Path, end: &Ended, owns: impl Fn() -> bool) -> Result<Outcome, SaveIssue> {
        if !owns() { return Err(SaveIssue::Hold); }
        let labels = end.labels.as_ref().ok_or(SaveIssue::Csv(io::ErrorKind::InvalidData))?;
        fs::create_dir_all(dir).map_err(SaveIssue::csv)?;
        let path = dir.join(csv_name(end.start.fighter));
        if !self.save.csv_done() {
            let id = match input(&path).map_err(SaveIssue::csv)? {
                Some(file) => match history::scan(BufReader::new(&file), |_| Ok(())) {
                    Ok(last) if last != u64::MAX && !self.save.rollback_failed() => last + 1,
                    Err(e) if e.kind() != io::ErrorKind::InvalidData => return Err(SaveIssue::csv(e)),
                    _ => self.preserve(&path, file, &owns)?,
                },
                None => { self.save.recovered(); 1 },
            };
            self.session = Some(self.session.unwrap_or(1).max(id));
        }
        let session = self.session.ok_or(SaveIssue::Csv(io::ErrorKind::InvalidData))?;
        let export = Export { session, end, choices: labels.rules.required_hits(), captions: &labels.captions };
        let mut csv = Csv { path, file: None };
        let mut outcome = Outcome::Saved;
        if !owns() { return Err(SaveIssue::Hold); }
        let mut held = false;
        let result = self.save.commit(&mut csv, |w| { self.skipped = export.append(w)?; Ok(()) }, Some(|| {
            if !owns() { held = true; return Err(io::ErrorKind::Interrupted.into()); }
            // Every retry starts from the last durable book, never an already-observed in-memory copy.
            if labels.preserve_json { return Ok(()); }
            // A tmp is the staged replacement in the dest -> bak -> dest swap. An old backup
            // alone is not evidence of an interrupted swap: deleting the book resets scores.
            let json = dir.join(JSON);
            if store::with_suffix(&json, ".tmp").try_exists()? { store::restore_backup(&store::with_suffix(&json, ".bak"), &json)?; }
            let mut book = match load_book(dir) {
                Ok(b) => b,
                Err(issue) => { outcome = Outcome::Preserved(issue); return Ok(()); }
            };
            export.observe(&mut book)?;
            let bytes = match book.encode() { Ok(b) => b, Err(issue) => { outcome = Outcome::Preserved(issue); return Ok(()); } };
            if !owns() { held = true; return Err(io::ErrorKind::Interrupted.into()); }
            store::write_replace(&json, &bytes)
        }));
        if held { return Err(SaveIssue::Hold); } result?;
        Ok(outcome)
    }
}
