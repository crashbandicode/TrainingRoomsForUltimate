//! A small-file writer slot. Each pass receives the latest requested value, if any.
use std::io;

/// A failed value stays in the slot until it is written or replaced by a newer request.
/// Return its error once so the writer can notify the player. An empty slot means settled.
pub fn service<T: PartialEq>(pending: &mut Option<T>, newest: Option<T>, write: impl FnOnce(&T) -> io::Result<()>) -> io::Result<()> {
    let changed = newest.as_ref().is_some_and(|value| Some(value) != pending.as_ref());
    if newest.is_some() {
        *pending = newest;
    }
    if let Some(value) = pending.as_ref() {
        match write(value) {
            Ok(()) => *pending = None,
            Err(error) if changed => return Err(error),
            Err(_) => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    lib_unit_tests! {
    use super::*;
    use std::fs;

    #[test]
    fn refused_rename_retries_on_tick_and_saves_a_later_change() {
        let root = crate::test_scratch::Scratch::new("tr-pending-settings");
        let file = root.join("settings.json");
        let staged = root.join("settings.json.tmp");
        let backup = root.join("settings.json.bak");
        fs::write(&file, "old").unwrap();
        fs::create_dir(&backup).unwrap(); // Refuse file-to-backup rename until the test releases it.
        let mut pending = None;
        let mut writes = 0;
        let mut attempt = |value: &&str| {
            writes += 1;
            fs::write(&staged, value)?;
            fs::rename(&file, &backup)?;
            fs::rename(&staged, &file)?;
            fs::remove_file(&backup)
        };

        let first = service(&mut pending, Some("first"), &mut attempt);
        let repeat = service(&mut pending, None, &mut attempt);
        let same = service(&mut pending, Some("first"), &mut attempt);
        let later = service(&mut pending, Some("second"), &mut attempt);
        let before = fs::read_to_string(&file).unwrap();
        fs::remove_dir(&backup).unwrap();
        let recover = service(&mut pending, None, &mut attempt);
        let idle = service(&mut pending, None, &mut attempt);
        let after = fs::read_to_string(&file).unwrap();

        assert!(first.is_err() && later.is_err(), "one error for each distinct unsaved value");
        assert!(repeat.is_ok() && same.is_ok(), "retry of the same value is quiet");
        assert!(recover.is_ok() && idle.is_ok());
        assert_eq!(before, "old");
        assert_eq!(after, "second", "next writer tick commits the most recent change");
        assert!(pending.is_none());
        assert_eq!(writes, 5, "idle tick after success does no I/O");
    }
    }
}
