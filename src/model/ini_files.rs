//! The small INI files this package owns: `button_config.ini` (SPEC-input-04 §7, draft 9 N7) and the
//! file transaction every plugin-written small file follows (review R1: never lose the old content,
//! never leave a half file).
//!
//! Reading is fail-closed (review R4, SPEC-input-04 §7): a missing, unreadable, oversized or
//! invalid-UTF-8 file gives the defaults; a bad value falls back per slot (`MenuShortcuts::parse`).
//! Writing is a transaction: a temporary name in the same folder is written and synced, then renamed
//! over the file; where the filesystem's rename will not replace a file (FAT on Horizon) the old file
//! moves to `<name>.bak` first and goes back if the swap fails. A failed write leaves the old file as
//! it was and removes the temporary one.
//!
//! The helper is the same rule the shared `store` uses for its JSON entries; it is written here for
//! files that are not store entries and is to be replaced by the storage transaction of the review's
//! fix stream (r1fix) when that lands on the integration branch.

use std::fs;
use std::io::{self, Read};
use std::path::Path;

use super::menu::chord::Chord;
use super::store::with_suffix;
use super::menu_shortcuts::{self, MenuShortcuts, DEFAULT_INI, DEFAULT_SHORTCUTS};

/// What reading a small file gave.
#[derive(Debug, PartialEq, Eq)]
pub enum FileRead {
    Missing,
    /// The whole file, within the cap.
    Bytes(Vec<u8>),
    /// More than the cap, or an I/O error half way: nothing is used.
    Rejected(Reject),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reject {
    TooLarge,
    Unreadable,
    NotUtf8,
}

/// Read at most `max` bytes of `path`; one byte more than `max` is read to tell an oversized file from
/// one of exactly `max`.
pub fn read_capped(path: &Path, max: usize) -> FileRead {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return FileRead::Missing,
        Err(_) => return FileRead::Rejected(Reject::Unreadable),
    };
    let mut bytes = Vec::new();
    if file.take(max as u64 + 1).read_to_end(&mut bytes).is_err() {
        return FileRead::Rejected(Reject::Unreadable);
    }
    if bytes.len() > max {
        return FileRead::Rejected(Reject::TooLarge);
    }
    FileRead::Bytes(bytes)
}

/// The shortcuts a read gave: defaults for anything but a clean UTF-8 file.
pub fn shortcuts_from(read: &FileRead) -> MenuShortcuts {
    match read {
        FileRead::Bytes(bytes) => match std::str::from_utf8(bytes) {
            Ok(text) => MenuShortcuts::parse(text),
            Err(_) => DEFAULT_SHORTCUTS,
        },
        _ => DEFAULT_SHORTCUTS,
    }
}

/// Read `button_config.ini` at `path` (SPEC-input-04 §7). The file is created with the default text
/// when it is absent (the only write at boot); a failure to create it is returned for the diagnostics
/// and the defaults are used.
pub fn load_shortcuts(path: &Path) -> (MenuShortcuts, Option<io::Error>) {
    let read = read_capped(path, menu_shortcuts::MAX_BYTES);
    if read == FileRead::Missing {
        let created = write_atomic(path, DEFAULT_INI.as_bytes()).err();
        return (DEFAULT_SHORTCUTS, created);
    }
    (shortcuts_from(&read), None)
}

/// The N7 write: the two slots replaced in the file's own text (comments and unknown lines kept), as
/// a transaction. On failure, the old text remains available and the writer keeps the change pending
/// for its next pass.
pub fn write_shortcuts(path: &Path, shortcuts: MenuShortcuts) -> io::Result<()> {
    update_text(path, menu_shortcuts::MAX_BYTES, DEFAULT_INI, |text| shortcuts.to_ini_text(text))
}

/// Read and publish under the same filesystem error scope. If the last rollback could not move
/// the backup home, use it as the source of comments and unrelated keys for the next write.
pub(crate) fn update_text(
    path: &Path,
    max: usize,
    fallback: &str,
    update: impl FnOnce(&str) -> String,
) -> io::Result<()> {
    super::store::replace_with(path, |tmp| {
        let read = source_for_update(path, max, read_capped)?;
        let original = match &read {
            FileRead::Bytes(bytes) => std::str::from_utf8(bytes).unwrap_or(fallback),
            _ => fallback,
        };
        super::store::write_synced(tmp, update(original).as_bytes())
    })
}

fn source_for_update(
    path: &Path,
    max: usize,
    read: impl FnOnce(&Path, usize) -> FileRead,
) -> io::Result<FileRead> {
    // Pinned Skyline open() loses NotFound; try_exists() preserves its typed result.
    let backup;
    let source = if path.try_exists()? {
        path
    } else {
        backup = with_suffix(path, ".bak");
        if !backup.try_exists()? {
            return Ok(FileRead::Missing);
        }
        &backup
    };
    match read(source, max) {
        FileRead::Missing | FileRead::Rejected(Reject::Unreadable) => Err(io::Error::other("INI read failed")),
        content => Ok(content),
    }
}

#[cfg(test)]
mod tests {
    lib_unit_tests! {
    use super::*;

    #[test]
    fn ini_update_distinguishes_missing_files_from_skyline_open_errors() {
        let scratch = crate::test_scratch::Scratch::new("tr-ini-open-error");
        let path = scratch.join("settings.ini");
        let backup = scratch.join("settings.ini.bak");
        let read = |file: &Path, max| {
            if file == path.as_path() || !file.is_file() {
                // An open of an absent file on Skyline reports Other (514), not NotFound.
                FileRead::Rejected(Reject::Unreadable)
            } else {
                read_capped(file, max)
            }
        };

        assert_eq!(source_for_update(&path, 64, read).unwrap(), FileRead::Missing);
        fs::write(&backup, b"retained").unwrap();
        assert_eq!(source_for_update(&path, 64, read).unwrap(), FileRead::Bytes(b"retained".to_vec()));

        fs::write(&path, b"current").unwrap();
        assert!(source_for_update(&path, 64, read).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"current");
        assert_eq!(fs::read(&backup).unwrap(), b"retained");
    }
    }
}

/// Why the chord editor refuses a chord (SPEC-input-04 question 6 (b), the recommendation: refuse the
/// permanent chord and a duplicate slot; allow overlap with the six chord rows).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditRefusal {
    /// The chord equals the permanent `B + D-pad Up`.
    Permanent,
    /// The chord equals the other shortcut slot.
    SameAsOther,
}

impl EditRefusal {
    pub const fn text(self) -> &'static str {
        match self {
            EditRefusal::Permanent => "B + D-pad Up always opens the menu",
            EditRefusal::SameAsOther => "The other shortcut already uses this",
        }
    }
}

/// Check an edit of slot `slot` to `chord` against the rules above. An empty chord disables the slot
/// and is always allowed.
pub fn check_edit(current: MenuShortcuts, slot: usize, chord: Chord) -> Result<MenuShortcuts, EditRefusal> {
    if !chord.is_empty() {
        if chord == menu_shortcuts::DEFAULT_OPEN_MENU_CONFIG {
            return Err(EditRefusal::Permanent);
        }
        if current.slots()[1 - (slot & 1)] == chord {
            return Err(EditRefusal::SameAsOther);
        }
    }
    Ok(current.with_slot(slot & 1, chord))
}

/// Write `bytes` to `path` as a transaction (see the module doc): the Store's one write, `store::write_replace`.
pub use super::store::write_replace as write_atomic;

/// A `.bak` without its file means a crash inside the swap above: put it back.
pub fn restore_orphaned_backup(path: &Path) {
    let backup = with_suffix(path, ".bak");
    let _ = super::store::restore_backup(&backup, path);
}
