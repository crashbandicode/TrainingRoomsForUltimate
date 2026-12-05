//! Bounded, portable storage for captured live-match replay observations.
//!
//! Capture writes happen after a match on a serialized worker. This module does
//! no per-frame I/O and never interprets native replay bytes.

use std::{
    fs::{self, File, FileType, OpenOptions},
    io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use serde::{Deserialize, Serialize};
use crate::engine::mii::replay::ReplayMiis;
use crate::model::store::{create_record_dir, RECORDING_ROOT};

use {crate::engine::macros::InputFrame, crate::engine::macros::ReplayFrame, crate::engine::macros::ReplaySession, crate::engine::macros::ReplayTrack, crate::engine::macros::SkippedFile, crate::engine::macros::StartState, crate::engine::macros::MAX_FRAMES, crate::engine::macros::MAX_GAME_VERSION_BYTES};

const MAGIC: &[u8; 8] = b"TMRCAP01";
const FIXED_HEADER_BYTES: usize = 12;
const CAPTURE_SCHEMA_VERSION: u32 = 2;
const TEMP_CREATE_ATTEMPTS: usize = 64;
static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

/// Largest JSON metadata header, before any frame samples.
pub const MAX_CAPTURE_HEADER_BYTES: usize = 16 * 1024;
/// Largest number of concurrent fighter entries represented in a capture.
pub const MAX_CAPTURE_TRACKS: usize = 8;
/// Explicit binary record size: input (8), start state (28), position (8), and pose (8).
pub const CAPTURE_RECORD_BYTES: usize = 52;
pub const LEGACY_CAPTURE_RECORD_BYTES: usize = 44;
pub use crate::model::capture_id::{MAX_CAPTURE_BROWSER_ID_BYTES, MAX_CAPTURE_REPLAY_ID_BYTES};
/// Maximum UTF-8 byte length of the display name stored in the header.
pub const MAX_CAPTURE_REPLAY_NAME_BYTES: usize = 1024;
/// Hard file bound: fixed header + JSON header + every allowed track sample.
pub const MAX_CAPTURE_FILE_BYTES: u64 = (FIXED_HEADER_BYTES
    + MAX_CAPTURE_HEADER_BYTES
    + MAX_FRAMES * MAX_CAPTURE_TRACKS * CAPTURE_RECORD_BYTES) as u64;

/// Metadata shown by a replay picker. `id` is lowercase hex UTF-8 for the
/// original native replay id and is accepted by [`CaptureArchive::load`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureEntry {
    pub id: String,
    pub replay_name: String,
    pub game_version: String,
    pub tracks: usize,
    pub frames: usize,
    pub truncated: bool,
    pub sides: Vec<(i32, i32)>,
}

/// A fully decoded capture, including the original native replay identity.
#[derive(Clone, Debug)]
pub struct SavedCapture {
    pub replay_id: String,
    pub replay_name: String,
    pub game_version: String,
    pub session: ReplaySession,
    /// Owned native replay metadata. `None` means unavailable, including legacy files;
    /// an empty `ReplayMiis` means the header was read and contained no Mii entries.
    pub miis: Option<ReplayMiis>,
    pub stage_key: Option<crate::model::edge_juggle::saved::StageKey>,
}

/// A duplicate keeps the already-published capture; it did not persist new samples.
pub struct CaptureSaveOutcome {
    pub id: String,
    pub created: bool,
}

/// Valid capture metadata plus files that could not be listed safely.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CaptureListing {
    /// Sorted by replay name (case-insensitive), then stable file id.
    pub entries: Vec<CaptureEntry>,
    pub skipped: Vec<SkippedFile>,
}

/// Portable replay-capture archive rooted at a caller-selected directory.
#[derive(Clone, Debug)]
pub struct CaptureArchive {
    dir: PathBuf,
}

impl CaptureArchive {
    /// Constructs an archive without performing I/O. The directory is created
    /// only when attempting to save a new capture.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// Lists bounded metadata and the first record of each track.
    /// A missing directory is an empty archive and invalid files are reported
    /// in `skipped` without being changed or removed.
    pub fn list(&self) -> io::Result<CaptureListing> {
        let mut listing = CaptureListing::default();
        let read_dir = match fs::read_dir(&self.dir) {
            Ok(read_dir) => read_dir,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(listing),
            Err(err) => return Err(err),
        };

        for item in read_dir {
            let item = match item {
                Ok(item) => item,
                Err(err) => {
                    listing.skipped.push(SkippedFile {
                        file: String::new(),
                        reason: format!("unreadable directory entry: {err}"),
                    });
                    continue;
                }
            };
            let file = item.file_name().to_string_lossy().into_owned();
            let Some((id, shared)) = file.strip_suffix(".smd").map(|id| (id, true))
                .or_else(|| file.strip_suffix(".tmrc").map(|id| (id, false))) else {
                continue;
            };

            let result = (|| {
                decode_file_id(id).map_err(invalid_data)?;
                let path = if shared {
                    if !item.file_type()?.is_dir() {
                        return Err(invalid_data("shared capture path is not a directory"));
                    }
                    item.path().join(format!("{id}.tmrc"))
                } else {
                    if self.shared_cache_path(id)?.is_some() { return Ok(None); }
                    item.path()
                };
                if !shared && !item.file_type()?.is_file() {
                    return Err(invalid_data("capture path is not a regular file"));
                }
                let (mut capture, header) = open_capture(&path, id)?;
                let record_bytes = capture_record_bytes(header.schema_version)?;
                let mut sides = Vec::with_capacity(header.tracks.len());
                for track in &header.tracks {
                    let mut first = [0u8; CAPTURE_RECORD_BYTES];
                    read_exact_capture(&mut capture, &mut first[..record_bytes], "sample data")?;
                    sides.push((track.entry, read_i32(&first, 8)));
                    capture.seek(SeekFrom::Current(i64::from(track.frames - 1) * record_bytes as i64))?;
                }
                Ok(Some(CaptureEntry {
                    id: id.to_owned(),
                    replay_name: header.replay_name,
                    game_version: header.game_version,
                    tracks: header.tracks.len(),
                    frames: header
                        .tracks
                        .iter()
                        .map(|track| track.frames as usize)
                        .max()
                        .unwrap_or(0),
                    truncated: header.truncated,
                    sides,
                }))
            })();

            match result {
                Ok(Some(entry)) => listing.entries.push(entry),
                Ok(None) => {}
                Err(err) => listing.skipped.push(SkippedFile {
                    file,
                    reason: err.to_string(),
                }),
            }
        }

        listing.entries.sort_by(|a, b| {
            a.replay_name
                .to_lowercase()
                .cmp(&b.replay_name.to_lowercase())
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(listing)
    }

    /// Loads a capture by its lowercase-hex file id and validates every sample.
    pub fn load(&self, id: &str) -> io::Result<SavedCapture> {
        let replay_id = decode_file_id(id).map_err(invalid_input)?;
        // The canonical bundle publishes this derived cache in the same rename.
        // Menu/frame code never parses the potentially large shared JSONL stream.
        let path = self.shared_cache_path(id)?.unwrap_or_else(|| self.capture_path(id));
        let (file, header) = open_capture(&path, id)?;
        let record_bytes = capture_record_bytes(header.schema_version)?;
        let mut reader = BufReader::new(file);
        let mut tracks = Vec::with_capacity(header.tracks.len());

        for track_header in &header.tracks {
            let mut frames = Vec::with_capacity(track_header.frames as usize);
            for frame_index in 0..track_header.frames {
                let frame = read_frame(&mut reader, record_bytes)?;
                if let Some(problem) = frame_problem(&frame) {
                    return Err(invalid_data(format!(
                        "invalid sample in entry {} frame {}: {problem}",
                        track_header.entry, frame_index
                    )));
                }
                frames.push(frame);
            }
            tracks.push(ReplayTrack {
                fighter: track_header.recorded_fighter,
                entry: track_header.entry,
                frames,
                quantized_analog: track_header.quantized_analog,
            });
        }

        let mut trailing = [0u8; 1];
        if reader.read(&mut trailing)? != 0 {
            return Err(invalid_data("capture contains trailing sample bytes"));
        }

        Ok(SavedCapture {
            replay_id,
            replay_name: header.replay_name,
            game_version: header.game_version,
            miis: header.miis,
            stage_key: header.stage_key,
            session: ReplaySession {
                tracks,
                truncated: header.truncated,
                breaks: header.breaks,
            },
        })
    }

    /// Saves a new capture without replacing an existing replay id. Saves for
    /// this archive must be serialized by the caller. The returned value is
    /// the stable lowercase-hex filename id used by `load` and `list`.
    #[cfg(test)]
    pub fn save(
        &self,
        replay_id: &str,
        replay_name: &str,
        game_version: &str,
        session: &ReplaySession,
    ) -> io::Result<String> {
        self.save_with_outcome(replay_id, replay_name, game_version, session).map(|saved| saved.id)
    }

    #[cfg(test)]
    pub fn save_with_outcome(
        &self,
        replay_id: &str,
        replay_name: &str,
        game_version: &str,
        session: &ReplaySession,
    ) -> io::Result<CaptureSaveOutcome> {
        self.save_with_miis(replay_id, replay_name, game_version, session, None)
    }

    /// Publishes replay metadata with the same atomic write as the input samples.
    /// A conflicting association never replaces or upgrades a published capture.
    #[cfg(test)]
    pub fn save_with_miis(
        &self,
        replay_id: &str,
        replay_name: &str,
        game_version: &str,
        session: &ReplaySession,
        miis: Option<&ReplayMiis>,
    ) -> io::Result<CaptureSaveOutcome> {
        self.save_with_stage(replay_id, replay_name, game_version, session, miis, None)
    }

    pub fn save_with_stage(
        &self,
        replay_id: &str,
        replay_name: &str,
        game_version: &str,
        session: &ReplaySession,
        miis: Option<&ReplayMiis>,
        stage_key: Option<crate::model::edge_juggle::saved::StageKey>,
    ) -> io::Result<CaptureSaveOutcome> {
        validate_replay_id(replay_id).map_err(invalid_input)?;
        validate_replay_name(replay_name).map_err(invalid_input)?;
        validate_game_version(game_version).map_err(invalid_input)?;
        let id = encode_file_id(replay_id);
        if let Some(path) = self.shared_cache_path(&id)? {
            ensure_existing_identity(&path, &id, replay_id, replay_name, game_version,
                fs::symlink_metadata(&path)?.file_type(), miis)?;
            return Ok(CaptureSaveOutcome { id, created: false });
        }
        let destination = self.capture_path(&id);

        if let Some(file_type) = file_type_if_exists(&destination)? {
            ensure_existing_identity(
                &destination,
                &id,
                replay_id,
                replay_name,
                game_version,
                file_type,
                miis,
            )?;
            return Ok(CaptureSaveOutcome { id, created: false });
        }

        validate_session(session).map_err(invalid_input)?;
        let header = CaptureHeader {
            schema_version: CAPTURE_SCHEMA_VERSION,
            replay_id: replay_id.to_owned(),
            replay_name: replay_name.to_owned(),
            game_version: game_version.to_owned(),
            miis: miis.cloned(),
            stage_key,
            truncated: session.truncated,
            breaks: session.breaks.clone(),
            tracks: session
                .tracks
                .iter()
                .map(|track| TrackHeader {
                    entry: track.entry,
                    frames: track.frames.len() as u32,
                    quantized_analog: track.quantized_analog,
                    recorded_fighter: track.fighter,
                })
                .collect(),
        };
        let header_bytes = serde_json::to_vec(&header)
            .map_err(|err| invalid_input(format!("could not encode capture header: {err}")))?;
        if header_bytes.len() > MAX_CAPTURE_HEADER_BYTES {
            return Err(invalid_input(format!(
                "capture header is {} bytes (maximum {MAX_CAPTURE_HEADER_BYTES})",
                header_bytes.len()
            )));
        }
        let expected_len = expected_file_len(header_bytes.len(), &header.tracks, CAPTURE_RECORD_BYTES)?;
        if expected_len > MAX_CAPTURE_FILE_BYTES {
            return Err(invalid_input(format!(
                "capture would be {expected_len} bytes (maximum {MAX_CAPTURE_FILE_BYTES})"
            )));
        }

        create_record_dir(&self.dir)?;
        let temporary = write_capture_temp(&self.dir, &id, &header_bytes, session)?;

        match file_type_if_exists(&destination) {
            Ok(Some(file_type)) => {
                let _ = fs::remove_file(&temporary);
                ensure_existing_identity(
                    &destination,
                    &id,
                    replay_id,
                    replay_name,
                    game_version,
                    file_type,
                    miis,
                )?;
                Ok(CaptureSaveOutcome { id, created: false })
            }
            Ok(None) => match RECORDING_ROOT.watch_write(&destination, fs::rename(&temporary, &destination)) {
                Ok(()) => Ok(CaptureSaveOutcome { id, created: true }),
                Err(err) => {
                    let _ = fs::remove_file(&temporary);
                    Err(err)
                }
            },
            Err(err) => {
                let _ = fs::remove_file(&temporary);
                Err(err)
            }
        }
    }

    /// Removes a capture: its `.smd` folder with all in it and a plain file of the same id. `Ok(false)`: none was there.
    /// All or nothing for what the list shows: the folder leaves the list by one rename to a fresh name the list
    /// ignores, and comes back if the plain file cannot go. An error before that changed nothing; an error after it
    /// leaves what could not be removed under that name, never a broken row.
    pub fn delete(&self, id: &str) -> io::Result<bool> {
        decode_file_id(id).map_err(invalid_data)?;
        let plain = self.capture_path(id);
        if self.shared_cache_path(id)?.is_none() {
            return remove_if_there(&plain);
        }
        let dir = self.dir.join(format!("{id}.smd"));
        // A name nothing has: a leftover of an earlier delete is not this one's to touch.
        let mut names = (0..64).map(|n| self.dir.join(format!(".{id}.smd-{n}.del")));
        let gone = loop {
            let name = names.next().ok_or_else(|| invalid_data("too many unfinished capture deletes"))?;
            if file_type_if_exists(&name)?.is_none() {
                break name;
            }
        };
        fs::rename(&dir, &gone)?;
        if let Err(err) = remove_if_there(&plain) {
            // The folder hid that file: without it the plain file would be listed alone. Put the folder back.
            fs::rename(&gone, &dir)?;
            return Err(err);
        }
        for item in fs::read_dir(&gone)? {
            fs::remove_file(item?.path())?;
        }
        fs::remove_dir(gone)?;
        Ok(true)
    }

    fn capture_path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.tmrc"))
    }

    fn shared_cache_path(&self, id: &str) -> io::Result<Option<PathBuf>> {
        let dir = self.dir.join(format!("{id}.smd"));
        match file_type_if_exists(&dir)? {
            Some(kind) if kind.is_dir() => Ok(Some(dir.join(format!("{id}.tmrc")))),
            Some(_) => Err(invalid_data("shared capture path is not a directory")),
            None => Ok(None),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct CaptureHeader {
    schema_version: u32,
    replay_id: String,
    replay_name: String,
    game_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    miis: Option<ReplayMiis>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stage_key: Option<crate::model::edge_juggle::saved::StageKey>,
    truncated: bool,
    tracks: Vec<TrackHeader>,
    /// P-TIMER: frame indices where play resumed after a stretch with no live play (sudden death). Absent when
    /// empty, so a capture without one keeps the original bytes and older files read as having none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    breaks: Vec<u32>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct TrackHeader {
    entry: i32,
    frames: u32,
    quantized_analog: bool,
    /// The entry's fighter identity, in a combo file's key; absent in a capture written before it was read.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::model::combo_record::fighter_key")]
    recorded_fighter: Option<crate::model::move_names::FighterId>,
}

#[derive(Deserialize)]
struct HeaderVersion {
    schema_version: u32,
}

fn open_capture(path: &Path, file_id: &str) -> io::Result<(File, CaptureHeader)> {
    let path_type = fs::symlink_metadata(path)?.file_type();
    if !path_type.is_file() {
        return Err(invalid_data("capture path is not a regular file"));
    }
    let mut file = File::open(path)?;
    let file_len = file.metadata()?.len();
    let header = read_capture_header(&mut file, file_len, file_id)?;
    Ok((file, header))
}

fn read_capture_header(
    file: &mut File,
    file_len: u64,
    file_id: &str,
) -> io::Result<CaptureHeader> {
    if file_len > MAX_CAPTURE_FILE_BYTES {
        return Err(invalid_data(format!(
            "capture file is {file_len} bytes (maximum {MAX_CAPTURE_FILE_BYTES})"
        )));
    }
    if file_len < FIXED_HEADER_BYTES as u64 {
        return Err(invalid_data("truncated capture file header"));
    }

    let mut fixed = [0u8; FIXED_HEADER_BYTES];
    read_exact_capture(file, &mut fixed, "fixed header")?;
    if &fixed[..MAGIC.len()] != MAGIC {
        return Err(invalid_data("invalid capture magic"));
    }
    let header_len = u32::from_le_bytes([fixed[8], fixed[9], fixed[10], fixed[11]]) as usize;
    if header_len == 0 || header_len > MAX_CAPTURE_HEADER_BYTES {
        return Err(invalid_data(format!(
            "capture header length {header_len} is outside 1..={MAX_CAPTURE_HEADER_BYTES}"
        )));
    }
    if file_len < (FIXED_HEADER_BYTES + header_len) as u64 {
        return Err(invalid_data("truncated capture JSON header"));
    }

    let mut header_bytes = vec![0u8; header_len];
    read_exact_capture(file, &mut header_bytes, "JSON header")?;
    let version: HeaderVersion = serde_json::from_slice(&header_bytes)
        .map_err(|err| invalid_data(format!("malformed capture JSON header: {err}")))?;
    let record_bytes = capture_record_bytes(version.schema_version)?;
    let header: CaptureHeader = serde_json::from_slice(&header_bytes)
        .map_err(|err| invalid_data(format!("malformed capture JSON header: {err}")))?;
    validate_header(&header, file_id)?;

    let expected_len = expected_file_len(header_len, &header.tracks, record_bytes)?;
    if expected_len != file_len {
        return Err(if expected_len > file_len {
            invalid_data(format!(
                "truncated capture samples: expected {expected_len} bytes, found {file_len}"
            ))
        } else {
            invalid_data(format!(
                "capture has trailing bytes: expected {expected_len}, found {file_len}"
            ))
        });
    }
    Ok(header)
}

fn validate_header(header: &CaptureHeader, file_id: &str) -> io::Result<()> {
    capture_record_bytes(header.schema_version)?;
    validate_replay_id(&header.replay_id).map_err(invalid_data)?;
    validate_replay_name(&header.replay_name).map_err(invalid_data)?;
    validate_game_version(&header.game_version).map_err(invalid_data)?;
    if encode_file_id(&header.replay_id) != file_id {
        return Err(invalid_data(
            "capture replay id does not encode to its filename",
        ));
    }
    if header.tracks.is_empty() || header.tracks.len() > MAX_CAPTURE_TRACKS {
        return Err(invalid_data(format!(
            "capture must have 1..={MAX_CAPTURE_TRACKS} tracks"
        )));
    }

    let mut entries = [false; MAX_CAPTURE_TRACKS];
    for track in &header.tracks {
        if !(0..MAX_CAPTURE_TRACKS as i32).contains(&track.entry) {
            return Err(invalid_data(format!(
                "capture entry {} is outside 0..{}",
                track.entry,
                MAX_CAPTURE_TRACKS - 1
            )));
        }
        let entry = track.entry as usize;
        if std::mem::replace(&mut entries[entry], true) {
            return Err(invalid_data(format!(
                "duplicate capture entry {}",
                track.entry
            )));
        }
        if track.frames == 0 || u64::from(track.frames) > MAX_FRAMES as u64 {
            return Err(invalid_data(format!(
                "entry {} has {} frames (allowed: 1..={MAX_FRAMES})",
                track.entry, track.frames
            )));
        }
    }
    let longest = header.tracks.iter().map(|track| track.frames).max().unwrap_or(0);
    if header.breaks.len() > crate::engine::macros::MAX_BREAKS
        || header.breaks.iter().any(|b| *b == 0 || *b >= longest)
        || header.breaks.windows(2).any(|w| w[0] >= w[1])
    {
        return Err(invalid_data("capture breaks must ascend inside the frames, at most MAX_BREAKS"));
    }
    Ok(())
}

fn capture_record_bytes(schema: u32) -> io::Result<usize> {
    match schema {
        1 => Ok(LEGACY_CAPTURE_RECORD_BYTES),
        CAPTURE_SCHEMA_VERSION => Ok(CAPTURE_RECORD_BYTES),
        _ => Err(invalid_data(format!(
            "unsupported capture schema version {schema} (supported: 1, {CAPTURE_SCHEMA_VERSION})"
        ))),
    }
}

fn expected_file_len(header_len: usize, tracks: &[TrackHeader], record_bytes: usize) -> io::Result<u64> {
    let sample_bytes = tracks
        .iter()
        .try_fold(0u64, |total, track| {
            total.checked_add(u64::from(track.frames).checked_mul(record_bytes as u64)?)
        })
        .ok_or_else(|| invalid_data("capture size calculation overflowed"))?;
    (FIXED_HEADER_BYTES as u64)
        .checked_add(header_len as u64)
        .and_then(|total| total.checked_add(sample_bytes))
        .ok_or_else(|| invalid_data("capture size calculation overflowed"))
}

pub(crate) fn validate_replay_id(replay_id: &str) -> Result<(), &'static str> {
    if replay_id.is_empty() {
        return Err("replay id is empty");
    }
    if replay_id.len() > MAX_CAPTURE_REPLAY_ID_BYTES {
        return Err("replay id exceeds 96 UTF-8 bytes");
    }
    if replay_id.chars().any(char::is_control) {
        return Err("replay id contains control characters");
    }
    Ok(())
}

pub(crate) fn validate_replay_name(replay_name: &str) -> Result<(), &'static str> {
    if replay_name.is_empty() {
        return Err("replay name is empty");
    }
    if replay_name.len() > MAX_CAPTURE_REPLAY_NAME_BYTES {
        return Err("replay name exceeds 1024 UTF-8 bytes");
    }
    if replay_name.chars().any(char::is_control) {
        return Err("replay name contains control characters");
    }
    Ok(())
}

pub(crate) fn validate_game_version(game_version: &str) -> Result<(), &'static str> {
    if game_version.len() > MAX_GAME_VERSION_BYTES {
        return Err("game version exceeds 32 UTF-8 bytes");
    }
    if game_version.chars().any(char::is_control) {
        return Err("game version contains control characters");
    }
    Ok(())
}

fn validate_session(session: &ReplaySession) -> Result<(), String> {
    if session.tracks.is_empty() || session.tracks.len() > MAX_CAPTURE_TRACKS {
        return Err(format!(
            "capture must have 1..={MAX_CAPTURE_TRACKS} tracks"
        ));
    }
    let mut entries = [false; MAX_CAPTURE_TRACKS];
    for track in &session.tracks {
        if !(0..MAX_CAPTURE_TRACKS as i32).contains(&track.entry) {
            return Err(format!(
                "capture entry {} is outside 0..{}",
                track.entry,
                MAX_CAPTURE_TRACKS - 1
            ));
        }
        let entry = track.entry as usize;
        if std::mem::replace(&mut entries[entry], true) {
            return Err(format!("duplicate capture entry {}", track.entry));
        }
        if track.frames.is_empty() || track.frames.len() > MAX_FRAMES {
            return Err(format!(
                "entry {} has {} frames (allowed: 1..={MAX_FRAMES})",
                track.entry,
                track.frames.len()
            ));
        }
        for (frame_index, frame) in track.frames.iter().enumerate() {
            if let Some(problem) = frame_problem(frame) {
                return Err(format!(
                    "invalid sample in entry {} frame {frame_index}: {problem}",
                    track.entry
                ));
            }
        }
    }
    let longest = session.tracks.iter().map(|track| track.frames.len() as u32).max().unwrap_or(0);
    if session.breaks.len() > crate::engine::macros::MAX_BREAKS
        || session.breaks.iter().any(|b| *b == 0 || *b >= longest)
        || session.breaks.windows(2).any(|w| w[0] >= w[1])
    {
        return Err("capture breaks must ascend inside the frames, at most MAX_BREAKS".into());
    }
    Ok(())
}

fn frame_problem(frame: &ReplayFrame) -> Option<&'static str> {
    if frame.start.fighter_kind < 0 {
        return Some("fighter kind is negative");
    }
    if !frame.start.facing.is_finite() {
        return Some("facing is not finite");
    }
    if !frame.start.speed_x.is_finite() {
        return Some("horizontal speed is not finite");
    }
    if !frame.start.speed_y.is_finite() {
        return Some("vertical speed is not finite");
    }
    if !frame.x.is_finite() || !frame.y.is_finite() {
        return Some("position is not finite");
    }
    None
}

fn ensure_existing_identity(
    path: &Path,
    file_id: &str,
    replay_id: &str,
    replay_name: &str,
    game_version: &str,
    file_type: FileType,
    miis: Option<&ReplayMiis>,
) -> io::Result<()> {
    if !file_type.is_file() {
        return Err(invalid_data("capture path already exists and is not a regular file"));
    }
    let (_, header) = open_capture(path, file_id)?;
    if header.miis.as_ref() != miis {
        return Err(invalid_data("capture Mii association mismatch"));
    }
    if header.replay_id != replay_id
        || header.replay_name != replay_name
        || header.game_version != game_version
    {
        return Err(invalid_data(
            "capture id already exists with incompatible replay metadata",
        ));
    }
    Ok(())
}

fn remove_if_there(path: &Path) -> io::Result<bool> {
    match fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err),
    }
}

fn file_type_if_exists(path: &Path) -> io::Result<Option<FileType>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata.file_type())),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

fn write_capture_temp(
    dir: &Path,
    file_id: &str,
    header_bytes: &[u8],
    session: &ReplaySession,
) -> io::Result<PathBuf> {
    for _ in 0..TEMP_CREATE_ATTEMPTS {
        let counter = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
        // Switch std has no process IDs. Exclusive create plus a counter also
        // avoids stale temporary files retained across process restarts.
        let path = dir.join(format!(".{file_id}.{counter}.tmp"));
        // Switch std requires create as well as create_new for a missing path.
        let file = match OpenOptions::new().write(true).create(true).create_new(true).truncate(false).open(&path) {
            Ok(file) => file,
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return RECORDING_ROOT.watch_write(&path, Err(err)),
        };

        let result = (|| {
            let mut writer = BufWriter::with_capacity(64 * 1024, file);
            writer.write_all(MAGIC)?;
            writer.write_all(&(header_bytes.len() as u32).to_le_bytes())?;
            writer.write_all(header_bytes)?;
            for track in &session.tracks {
                for frame in &track.frames {
                    write_frame(&mut writer, frame)?;
                }
            }
            writer.flush()?;
            writer.get_ref().sync_all()
        })();
        if let Err(err) = result {
            let _ = fs::remove_file(&path);
            return RECORDING_ROOT.watch_write(&path, Err(err));
        }
        return Ok(path);
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not allocate an exclusive capture temporary file",
    ))
}

fn write_frame(writer: &mut impl Write, frame: &ReplayFrame) -> io::Result<()> {
    let mut record = [0u8; CAPTURE_RECORD_BYTES];
    record[0..4].copy_from_slice(&frame.input.buttons.to_le_bytes());
    record[4] = frame.input.lstick_x as u8;
    record[5] = frame.input.lstick_y as u8;
    record[6] = frame.input.rstick_x as u8;
    record[7] = frame.input.rstick_y as u8;
    record[8..12].copy_from_slice(&frame.start.fighter_kind.to_le_bytes());
    record[12..16].copy_from_slice(&frame.start.costume.to_le_bytes());
    record[16..20].copy_from_slice(&frame.start.facing.to_le_bytes());
    record[20..24].copy_from_slice(&frame.start.situation.to_le_bytes());
    record[24..28].copy_from_slice(&frame.start.status.to_le_bytes());
    record[28..32].copy_from_slice(&frame.start.speed_x.to_le_bytes());
    record[32..36].copy_from_slice(&frame.start.speed_y.to_le_bytes());
    record[36..40].copy_from_slice(&frame.x.to_le_bytes());
    record[40..44].copy_from_slice(&frame.y.to_le_bytes());
    record[44..52].copy_from_slice(&frame.pose.to_le_bytes());
    writer.write_all(&record)
}

fn read_frame(reader: &mut impl Read, record_bytes: usize) -> io::Result<ReplayFrame> {
    let mut record = [0u8; CAPTURE_RECORD_BYTES];
    read_exact_capture(reader, &mut record[..record_bytes], "sample data")?;
    let frame = ReplayFrame {
        pose: if record_bytes == CAPTURE_RECORD_BYTES {
            crate::engine::macros::PackedPose::from_le_bytes(record[44..52].try_into().unwrap())
        } else { crate::engine::macros::PackedPose::NONE },
        input: InputFrame {
            buttons: read_u32(&record, 0),
            lstick_x: record[4] as i8,
            lstick_y: record[5] as i8,
            rstick_x: record[6] as i8,
            rstick_y: record[7] as i8,
        },
        start: StartState {
            fighter_kind: read_i32(&record, 8),
            costume: read_u32(&record, 12),
            facing: read_f32(&record, 16),
            situation: read_i32(&record, 20),
            status: read_i32(&record, 24),
            speed_x: read_f32(&record, 28),
            speed_y: read_f32(&record, 32),
        },
        x: read_f32(&record, 36),
        y: read_f32(&record, 40),
    };
    Ok(frame)
}

fn read_u32(record: &[u8; CAPTURE_RECORD_BYTES], offset: usize) -> u32 {
    u32::from_le_bytes([
        record[offset],
        record[offset + 1],
        record[offset + 2],
        record[offset + 3],
    ])
}

fn read_i32(record: &[u8; CAPTURE_RECORD_BYTES], offset: usize) -> i32 {
    i32::from_le_bytes([
        record[offset],
        record[offset + 1],
        record[offset + 2],
        record[offset + 3],
    ])
}

fn read_f32(record: &[u8; CAPTURE_RECORD_BYTES], offset: usize) -> f32 {
    f32::from_bits(read_u32(record, offset))
}

fn read_exact_capture(reader: &mut impl Read, buffer: &mut [u8], part: &str) -> io::Result<()> {
    reader.read_exact(buffer).map_err(|err| {
        if err.kind() == io::ErrorKind::UnexpectedEof {
            invalid_data(format!("truncated capture {part}"))
        } else {
            err
        }
    })
}

pub(crate) fn encode_file_id(replay_id: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(replay_id.len() * 2);
    for byte in replay_id.as_bytes() {
        encoded.push(HEX[(byte >> 4) as usize] as char);
        encoded.push(HEX[(byte & 0x0f) as usize] as char);
    }
    encoded
}

pub(crate) fn decode_file_id(file_id: &str) -> Result<String, &'static str> {
    if file_id.is_empty()
        || file_id.len() > MAX_CAPTURE_REPLAY_ID_BYTES * 2
        || !file_id.len().is_multiple_of(2)
    {
        return Err("capture file id must be even-length lowercase hex for 1..=96 bytes");
    }
    let mut decoded = Vec::with_capacity(file_id.len() / 2);
    for pair in file_id.as_bytes().as_chunks::<2>().0 {
        let high = hex_nibble(pair[0]).ok_or("capture file id is not lowercase hex")?;
        let low = hex_nibble(pair[1]).ok_or("capture file id is not lowercase hex")?;
        decoded.push((high << 4) | low);
    }
    let replay_id = String::from_utf8(decoded).map_err(|_| "capture file id is not UTF-8")?;
    validate_replay_id(&replay_id)?;
    if encode_file_id(&replay_id) != file_id {
        return Err("capture file id is not canonical lowercase hex");
    }
    Ok(replay_id)
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

fn invalid_input(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.into())
}

fn invalid_data(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

#[cfg(test)]
mod tests {
    lib_unit_tests! {
    use super::*;
    use std::io::{Seek, SeekFrom};

    struct TestDir(crate::test_scratch::Scratch);

    impl TestDir {
        fn new() -> Self {
            Self(crate::test_scratch::Scratch::new("training-mod-capture"))
        }
    }

    fn sample_session() -> ReplaySession {
        let first = ReplayFrame {
            pose: crate::engine::macros::PackedPose::NONE,
            input: InputFrame {
                buttons: 0xa1b2_c3d4,
                lstick_x: -127,
                lstick_y: 64,
                rstick_x: 12,
                rstick_y: -9,
            },
            start: StartState {
                fighter_kind: 18,
                costume: 3,
                facing: -1.0,
                situation: 2,
                status: 0x1234,
                speed_x: 1.25,
                speed_y: -2.5,
            },
            x: -17.25,
            y: 21.5,
        };
        let mut second = first;
        second.input.buttons = 0x5566_7788;
        second.start.status = 99;
        second.x = 8.5;
        second.y = -0.25;
        ReplaySession {
            tracks: vec![
                ReplayTrack {
                    fighter: None,
                    entry: 3,
                    frames: vec![first, second],
                    quantized_analog: true,
                },
                ReplayTrack {
                    fighter: None,
                    entry: 0,
                    frames: vec![first],
                    quantized_analog: false,
                },
            ],
            truncated: true,
            breaks: Vec::new(),
        }
    }

    fn assert_frame_eq(left: &ReplayFrame, right: &ReplayFrame) {
        assert_eq!(left.input, right.input);
        assert_eq!(left.start, right.start);
        assert_eq!(left.x, right.x);
        assert_eq!(left.y, right.y);
    }

    fn capture_file(header: &[u8]) -> Vec<u8> {
        let mut file = Vec::with_capacity(FIXED_HEADER_BYTES + header.len());
        file.extend_from_slice(MAGIC);
        file.extend_from_slice(&(header.len() as u32).to_le_bytes());
        file.extend_from_slice(header);
        file
    }

    fn mii_metadata_roundtrips_and_conflicting_duplicates_preserve_the_capture() {
        let empty = ReplayMiis::from_bytes(&[1, 0]).unwrap();
        // Synthetic stored entry: Brawler, distinct appearance, neutral special 2.
        let mut raw = vec![0; 106];
        raw[..4].copy_from_slice(&[1, 1, 0, 72]);
        raw[20] = 0x5a;
        raw[102] = 1;
        let opponent = ReplayMiis::from_bytes(&raw).unwrap();
        for expected in [None, Some(&empty), Some(&opponent)] {
            let temp = TestDir::new();
            let archive = CaptureArchive::new(&temp.0);
            let session = sample_session();
            let saved = archive.save_with_miis("native-id", "Match", "13.0.5", &session, expected).unwrap();
            assert!(saved.created);
            assert_eq!(archive.load(&saved.id).unwrap().miis.as_ref(), expected);
            let path = archive.capture_path(&saved.id);
            let before = fs::read(&path).unwrap();
            assert!(!archive.save_with_miis("native-id", "Match", "13.0.5", &session, expected).unwrap().created);
            for conflict in [None, Some(&empty), Some(&opponent)] {
                if conflict != expected {
                    assert!(archive.save_with_miis("native-id", "Match", "13.0.5", &session, conflict).is_err());
                }
            }
            assert_eq!(fs::read(path).unwrap(), before);
        }
    }

    fn saves_and_reopens_explicit_samples_and_truncation_metadata() {
        let temp = TestDir::new();
        let archive = CaptureArchive::new(&temp.0);
        let original = sample_session();
        let id = archive
            .save("native-replay-雪", "Training session 雪", "13.0.5", &original)
            .unwrap();
        let loaded = archive.load(&id).unwrap();

        assert_eq!(loaded.replay_id, "native-replay-雪");
        assert_eq!(loaded.replay_name, "Training session 雪");
        assert_eq!(loaded.game_version, "13.0.5");
        assert!(loaded.session.truncated);
        assert_eq!(loaded.session.tracks.len(), 2);
        for (expected, actual) in original.tracks.iter().zip(&loaded.session.tracks) {
            assert_eq!(actual.entry, expected.entry);
            assert_eq!(actual.quantized_analog, expected.quantized_analog);
            assert_eq!(actual.frames.len(), expected.frames.len());
            for (expected_frame, actual_frame) in expected.frames.iter().zip(&actual.frames) {
                assert_frame_eq(expected_frame, actual_frame);
            }
        }
    }

    fn ids_are_separate_from_duplicate_unicode_display_names() {
        let temp = TestDir::new();
        let archive = CaptureArchive::new(&temp.0);
        let first = archive
            .save("原生 id 一", "Shared 名", "v1", &sample_session())
            .unwrap();
        let second = archive
            .save("native/id-two", "Shared 名", "v1", &sample_session())
            .unwrap();
        let third = archive
            .save("a-native-id", "shared 名", "v1", &sample_session())
            .unwrap();

        assert_ne!(first, second);
        assert_eq!(first, encode_file_id("原生 id 一"));
        assert_ne!(first, "Shared 名");
        assert_eq!(archive.load(&first).unwrap().replay_id, "原生 id 一");
        assert_eq!(archive.load(&second).unwrap().replay_id, "native/id-two");
        assert_eq!(archive.load(&third).unwrap().replay_id, "a-native-id");
        let listing = archive.list().unwrap();
        assert_eq!(listing.entries.len(), 3);
        assert!(listing
            .entries
            .iter()
            .all(|entry| entry.replay_name.to_lowercase() == "shared 名"));
        let mut expected_ids = vec![first, second, third];
        expected_ids.sort();
        assert_eq!(
            listing.entries.iter().map(|entry| entry.id.clone()).collect::<Vec<_>>(),
            expected_ids
        );
    }

    fn duplicate_save_preserves_published_bytes_and_rejects_other_identity() {
        let temp = TestDir::new();
        let archive = CaptureArchive::new(&temp.0);
        let first_session = sample_session();
        let id = archive
            .save("native-id", "Same replay", "v1", &first_session)
            .unwrap();
        let path = temp.0.join(format!("{id}.tmrc"));
        let before = fs::read(&path).unwrap();

        let mut later_session = sample_session();
        later_session.tracks[0].frames[0].input.buttons = 0xdead_beef;
        assert_eq!(
            archive
                .save("native-id", "Same replay", "v1", &later_session)
                .unwrap(),
            id
        );
        assert!(archive
            .save("native-id", "Renamed replay", "v1", &later_session)
            .is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
        assert_eq!(
            archive.load(&id).unwrap().session.tracks[0].frames[0]
                .input
                .buttons,
            first_session.tracks[0].frames[0].input.buttons
        );
    }

    fn rejects_invalid_game_version_on_save_before_creating_the_archive() {
        let temp = TestDir::new();
        let archive_dir = temp.0.join("archive");
        let archive = CaptureArchive::new(&archive_dir);
        let too_long = "v".repeat(MAX_GAME_VERSION_BYTES + 1);
        for game_version in [too_long.as_str(), "bad\u{7}version"] {
            let err = archive
                .save("native-id", "A replay", game_version, &sample_session())
                .unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        }
        assert!(!archive_dir.exists());
    }

    fn rejects_invalid_game_versions_in_headers_without_removing_files() {
        let temp = TestDir::new();
        let archive = CaptureArchive::new(&temp.0);
        let too_long = "v".repeat(MAX_GAME_VERSION_BYTES + 1);
        let invalid_versions = [
            ("long-version", too_long),
            ("control-version", "bad\u{7}version".to_owned()),
        ];

        for (replay_id, game_version) in &invalid_versions {
            let header = CaptureHeader {
                schema_version: CAPTURE_SCHEMA_VERSION,
                replay_id: (*replay_id).to_owned(),
                replay_name: "Bad game version".to_owned(),
                game_version: game_version.as_str().to_owned(),
                miis: None,
                stage_key: None,
                truncated: false,
                tracks: Vec::new(),
                breaks: Vec::new(),
            };
            let bytes = capture_file(&serde_json::to_vec(&header).unwrap());
            fs::write(
                temp.0
                    .join(format!("{}.tmrc", encode_file_id(replay_id))),
                bytes,
            )
            .unwrap();
        }

        let listing = archive.list().unwrap();
        assert!(listing.entries.is_empty());
        assert_eq!(listing.skipped.len(), 2);
        assert!(listing
            .skipped
            .iter()
            .all(|file| file.reason.contains("game version")));
        for (replay_id, _) in &invalid_versions {
            let id = encode_file_id(replay_id);
            assert!(archive.load(&id).is_err());
            assert!(temp.0.join(format!("{id}.tmrc")).exists());
        }
    }

    fn listing_uses_header_only_while_load_validates_samples() {
        let temp = TestDir::new();
        let archive = CaptureArchive::new(&temp.0);
        let id = archive
            .save("metadata-only", "Header entry", "v1", &sample_session())
            .unwrap();
        let path = temp.0.join(format!("{id}.tmrc"));
        let bytes = fs::read(&path).unwrap();
        let header_len = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as u64;
        let first_x = FIXED_HEADER_BYTES as u64 + header_len + 36;
        let mut file = OpenOptions::new().write(true).open(&path).unwrap();
        file.seek(SeekFrom::Start(first_x)).unwrap();
        file.write_all(&f32::NAN.to_le_bytes()).unwrap();
        file.sync_all().unwrap();

        let listing = archive.list().unwrap();
        assert_eq!(listing.entries.len(), 1);
        assert_eq!(listing.entries[0].frames, 2);
        assert!(listing.skipped.is_empty());
        assert_eq!(archive.load(&id).unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert!(path.exists());
    }

    fn malformed_truncated_oversized_and_unsupported_files_are_reported_and_kept() {
        let temp = TestDir::new();
        let archive = CaptureArchive::new(&temp.0);
        fs::create_dir_all(&temp.0).unwrap();

        let truncated_id = encode_file_id("truncated");
        fs::write(
            temp.0.join(format!("{truncated_id}.tmrc")),
            &MAGIC[..],
        )
        .unwrap();
        let malformed_id = encode_file_id("malformed");
        fs::write(
            temp.0.join(format!("{malformed_id}.tmrc")),
            capture_file(b"{not json"),
        )
        .unwrap();
        let unsupported_id = encode_file_id("unsupported");
        fs::write(
            temp.0.join(format!("{unsupported_id}.tmrc")),
            capture_file(br#"{"schema_version":3}"#),
        )
        .unwrap();
        let oversized_id = encode_file_id("oversized");
        let oversized_path = temp.0.join(format!("{oversized_id}.tmrc"));
        File::create(&oversized_path)
            .unwrap()
            .set_len(MAX_CAPTURE_FILE_BYTES + 1)
            .unwrap();

        let listing = archive.list().unwrap();
        assert!(listing.entries.is_empty());
        assert_eq!(listing.skipped.len(), 4);
        let reasons = listing
            .skipped
            .iter()
            .map(|file| file.reason.as_str())
            .collect::<Vec<_>>();
        assert!(reasons.iter().any(|reason| reason.contains("truncated")));
        assert!(reasons.iter().any(|reason| reason.contains("malformed")));
        assert!(reasons.iter().any(|reason| reason.contains("unsupported")));
        assert!(reasons.iter().any(|reason| reason.contains("maximum")));
        for id in [truncated_id, malformed_id, unsupported_id, oversized_id] {
            assert!(temp.0.join(format!("{id}.tmrc")).exists());
            assert!(archive.load(&id).is_err());
        }
    }

    fn pose_session() -> ReplaySession {
        use crate::engine::macros::{PackedPose, Pose};
        let frame = |n: u32, kind| ReplayFrame {
            pose: PackedPose::pack(Pose { motion: 100 + u64::from(n), frame: n as f32 + 0.5 }),
            input: InputFrame { buttons: n, ..InputFrame::default() },
            start: StartState::neutral(kind, 0, 1.0), x: n as f32, y: -(n as f32),
        };
        ReplaySession { tracks: vec![
            ReplayTrack { fighter: None, entry: 0, frames: vec![frame(1, 5), frame(2, 5), frame(3, 5)], quantized_analog: false },
            ReplayTrack { fighter: None, entry: 3, frames: vec![frame(4, 9)], quantized_analog: false },
        ], truncated: false, breaks: Vec::new() }
    }

    fn manual_capture(id: &str, schema: u32, record_size: usize) -> Vec<u8> {
        let session = pose_session();
        let header = serde_json::json!({
            "schema_version": schema, "replay_id": id, "replay_name": "Match",
            "game_version": "13.0.5", "truncated": false,
            "tracks": [
                {"entry": 0, "frames": 3, "quantized_analog": false},
                {"entry": 3, "frames": 1, "quantized_analog": false}
            ]
        });
        let mut bytes = capture_file(&serde_json::to_vec(&header).unwrap());
        for frame in session.tracks.iter().flat_map(|track| &track.frames) {
            let mut record = [0u8; 44];
            record[0..4].copy_from_slice(&frame.input.buttons.to_le_bytes());
            record[8..12].copy_from_slice(&frame.start.fighter_kind.to_le_bytes());
            record[16..20].copy_from_slice(&frame.start.facing.to_le_bytes());
            record[36..40].copy_from_slice(&frame.x.to_le_bytes());
            record[40..44].copy_from_slice(&frame.y.to_le_bytes());
            bytes.extend_from_slice(&record);
            if record_size == 52 { bytes.extend_from_slice(&frame.pose.to_le_bytes()); }
        }
        bytes
    }

    fn a_capture_is_written_as_schema_2_with_52_byte_records_and_keeps_each_pose() {
        let temp = TestDir::new();
        let archive = CaptureArchive::new(&temp.0);
        let session = pose_session();
        let id = archive.save("schema2", "Match", "13.0.5", &session).unwrap();
        let bytes = fs::read(archive.capture_path(&id)).unwrap();
        let len = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
        let header: serde_json::Value = serde_json::from_slice(&bytes[12..12 + len]).unwrap();
        assert_eq!(header["schema_version"], 2);
        assert_eq!(bytes.len(), 12 + len + 4 * 52);
        assert_eq!(&bytes[12 + len + 44..12 + len + 52], &session.tracks[0].frames[0].pose.to_le_bytes());
        let loaded = archive.load(&id).unwrap();
        for (expected, actual) in session.tracks.iter().zip(&loaded.session.tracks) {
            assert_eq!(expected.entry, actual.entry);
            assert_eq!(expected.frames.len(), actual.frames.len());
            for (expected, actual) in expected.frames.iter().zip(&actual.frames) {
                assert_eq!(actual.pose, expected.pose);
            }
        }
        let foreign = crate::engine::macros::PackedPose([0, 0x500]);
        let mut bytes = bytes;
        bytes[12 + len + 44..12 + len + 52].copy_from_slice(&foreign.to_le_bytes());
        fs::write(archive.capture_path(&id), bytes).unwrap();
        assert_eq!(archive.load(&id).unwrap().session.tracks[0].frames[0].pose, foreign);
    }

    fn a_schema_1_capture_loads_with_no_pose() {
        let temp = TestDir::new();
        let id = encode_file_id("old");
        fs::write(temp.0.join(format!("{id}.tmrc")), manual_capture("old", 1, 44)).unwrap();
        let loaded = CaptureArchive::new(&temp.0).load(&id).unwrap();
        for (expected, actual) in pose_session().tracks.iter().zip(&loaded.session.tracks) {
            assert_eq!(expected.entry, actual.entry);
            assert_eq!(expected.frames.len(), actual.frames.len());
            for (expected, actual) in expected.frames.iter().zip(&actual.frames) {
                assert_frame_eq(expected, actual);
                assert_eq!(actual.pose, crate::engine::macros::PackedPose::NONE);
            }
        }
    }

    fn the_list_strides_by_the_files_schema() {
        let temp = TestDir::new();
        for (name, schema, size) in [("old", 1, 44), ("new", 2, 52)] {
            let id = encode_file_id(name);
            fs::write(temp.0.join(format!("{id}.tmrc")), manual_capture(name, schema, size)).unwrap();
        }
        let listing = CaptureArchive::new(&temp.0).list().unwrap();
        assert!(listing.skipped.is_empty(), "{:?}", listing.skipped);
        assert_eq!(listing.entries.len(), 2);
        for entry in listing.entries {
            assert_eq!(entry.sides, [(0, 5), (3, 9)]);
            assert_eq!(entry.frames, 3);
        }
    }

    fn saving_over_a_schema_1_capture_keeps_the_old_file() {
        let temp = TestDir::new();
        let id = encode_file_id("old");
        let path = temp.0.join(format!("{id}.tmrc"));
        let before = manual_capture("old", 1, 44);
        fs::write(&path, &before).unwrap();
        let outcome = CaptureArchive::new(&temp.0).save_with_outcome("old", "Match", "13.0.5", &pose_session()).unwrap();
        assert_eq!(outcome.id, id);
        assert!(!outcome.created);
        assert_eq!(fs::read(path).unwrap(), before);
    }

    fn a_capture_cut_short_or_padded_is_refused_at_either_record_size() {
        for (schema, size, cut) in [(2, 52, true), (2, 44, false), (1, 52, false)] {
            let temp = TestDir::new();
            let id = encode_file_id("bad");
            let mut bytes = manual_capture("bad", schema, size);
            if cut { bytes.truncate(bytes.len() - 8); }
            fs::write(temp.0.join(format!("{id}.tmrc")), bytes).unwrap();
            let archive = CaptureArchive::new(&temp.0);
            assert!(archive.load(&id).is_err());
            let listing = archive.list().unwrap();
            assert!(listing.entries.is_empty());
            assert_eq!(listing.skipped.len(), 1);
            assert_eq!(listing.skipped[0].file, format!("{id}.tmrc"));
        }
    }

    fn schema_3_is_refused() {
        let temp = TestDir::new();
        let id = encode_file_id("future");
        fs::write(temp.0.join(format!("{id}.tmrc")), manual_capture("future", 3, 52)).unwrap();
        let archive = CaptureArchive::new(&temp.0);
        assert!(archive.load(&id).is_err());
        let listing = archive.list().unwrap();
        assert!(listing.entries.is_empty());
        assert_eq!(listing.skipped.len(), 1);
        assert!(listing.skipped[0].reason.contains("unsupported"));
    }

    fn two_sides() -> ReplaySession {
        let frame = |buttons, kind| ReplayFrame {
            pose: crate::engine::macros::PackedPose::NONE,
            input: InputFrame { buttons, ..InputFrame::default() },
            start: StartState::neutral(kind, 0, 1.0), x: 0.0, y: 0.0,
        };
        ReplaySession { tracks: vec![
            ReplayTrack { fighter: None, entry: 0, frames: vec![frame(1, 7), frame(2, 7)], quantized_analog: false },
            ReplayTrack { fighter: None, entry: 1, frames: vec![frame(101, 8), frame(102, 8)], quantized_analog: false },
        ], truncated: false, breaks: Vec::new() }
    }

    fn a_saved_capture_lists_each_side_with_its_fighter() {
        let temp = TestDir::new();
        let archive = CaptureArchive::new(&temp.0);
        let id = archive.save("two-sides", "Match", "13.0.5", &two_sides()).unwrap();
        let listing = archive.list().unwrap();
        assert_eq!(listing.entries.len(), 1);
        assert_eq!(listing.entries[0].id, id);
        assert_eq!(listing.entries[0].sides, [(0, 7), (1, 8)]);
    }

    fn a_capture_file_with_no_new_key_reads_back_both_sides() {
        let temp = TestDir::new();
        let archive = CaptureArchive::new(&temp.0);
        let id = encode_file_id("old-file");
        let header = br#"{"schema_version":1,"replay_id":"old-file","replay_name":"Old","game_version":"13.0.5","truncated":false,"tracks":[{"entry":0,"frames":2,"quantized_analog":false},{"entry":1,"frames":2,"quantized_analog":false}]}"#;
        let mut bytes = capture_file(header);
        for (buttons, kind) in [(1u32, 7i32), (2, 7), (101, 8), (102, 8)] {
            let mut record = [0u8; 44];
            record[0..4].copy_from_slice(&buttons.to_le_bytes());
            record[8..12].copy_from_slice(&kind.to_le_bytes());
            record[16..20].copy_from_slice(&1.0f32.to_le_bytes());
            bytes.extend_from_slice(&record);
        }
        fs::write(temp.0.join(format!("{id}.tmrc")), bytes).unwrap();
        let saved = archive.load(&id).unwrap();
        assert_eq!(saved.session.tracks[0].frames.iter().map(|f| f.input.buttons).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(saved.session.tracks[1].frames.iter().map(|f| f.input.buttons).collect::<Vec<_>>(), [101, 102]);
        assert_eq!(archive.list().unwrap().entries[0].sides, [(0, 7), (1, 8)]);
    }

    fn a_capture_being_written_is_not_listed_until_it_is_committed() {
        let temp = TestDir::new();
        let archive = CaptureArchive::new(&temp.0);
        let session = two_sides();
        let id = encode_file_id("staged");
        let header = CaptureHeader { schema_version: CAPTURE_SCHEMA_VERSION, replay_id: "staged".into(), replay_name: "Staged".into(),
            game_version: "13.0.5".into(), miis: None, stage_key: None, truncated: false, breaks: Vec::new(),
            tracks: session.tracks.iter().map(|track| TrackHeader {
                entry: track.entry, frames: track.frames.len() as u32, quantized_analog: track.quantized_analog,
                recorded_fighter: track.fighter,
            }).collect() };
        let staged = write_capture_temp(&temp.0, &id, &serde_json::to_vec(&header).unwrap(), &session).unwrap();
        assert!(archive.list().unwrap().entries.is_empty());
        fs::rename(staged, temp.0.join(format!("{id}.tmrc"))).unwrap();
        let listed = archive.list().unwrap().entries;
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, id);
        assert_eq!(listed[0].sides, [(0, 7), (1, 8)]);
    }

    fn delete_removes_a_bundle_and_a_plain_capture_and_the_listing_drops_them() {
        let temp = TestDir::new();
        let archive = CaptureArchive::new(&temp.0);
        let plain = archive.save("plain", "Plain", "13.0.5", &two_sides()).unwrap();
        let kept = archive.save("kept", "Kept", "13.0.5", &two_sides()).unwrap();
        let bundle = encode_file_id("bundle");
        let dir = temp.0.join(format!("{bundle}.smd"));
        fs::create_dir_all(&dir).unwrap();
        assert_eq!(CaptureArchive::new(&dir).save("bundle", "Bundle", "13.0.5", &two_sides()).unwrap(), bundle);
        fs::write(dir.join("manifest.json"), b"{}").unwrap();
        fs::write(dir.join("timeline.jsonl"), b"\n").unwrap();
        // An older plain file of the same id beside the folder: the list shows the folder, the delete takes both.
        fs::copy(dir.join(format!("{bundle}.tmrc")), temp.0.join(format!("{bundle}.tmrc"))).unwrap();
        assert_eq!(archive.list().unwrap().entries.len(), 3);

        assert!(archive.delete(&bundle).unwrap());
        assert!(!dir.exists() && !temp.0.join(format!("{bundle}.tmrc")).exists());
        assert!(archive.delete(&plain).unwrap());
        let listing = archive.list().unwrap();
        assert_eq!(listing.entries.iter().map(|entry| entry.id.as_str()).collect::<Vec<_>>(), [kept.as_str()]);
        assert!(listing.skipped.is_empty());
        let left: Vec<_> = fs::read_dir(&temp.0).unwrap().map(|item| item.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(left, [format!("{kept}.tmrc")], "nothing is left behind, and the other capture is untouched");

        assert!(!archive.delete(&plain).unwrap(), "already gone");
        assert!(archive.delete("../kept").is_err(), "only a capture id names a file");
        assert!(archive.delete(&format!("{kept}.tmrc")).is_err());
        assert!(archive.load(&kept).is_ok());
        assert!(!CaptureArchive::new(temp.0.join("absent")).delete(&kept).unwrap(), "no folder yet: nothing to delete");
    }

    fn a_delete_that_fails_after_it_commits_never_lists_a_broken_capture() {
        let temp = TestDir::new();
        let archive = CaptureArchive::new(&temp.0);
        let id = encode_file_id("bundle");
        let dir = temp.0.join(format!("{id}.smd"));
        fs::create_dir_all(dir.join("not-a-file")).unwrap();
        CaptureArchive::new(&dir).save("bundle", "Bundle", "13.0.5", &two_sides()).unwrap();
        fs::copy(dir.join(format!("{id}.tmrc")), temp.0.join(format!("{id}.tmrc"))).unwrap();
        assert!(archive.delete(&id).is_err(), "a folder inside is not this module's to remove");
        let listed = archive.list().unwrap();
        assert!(listed.entries.is_empty() && listed.skipped.is_empty(), "the capture left the list whole, not half");
        assert!(!dir.exists() && !temp.0.join(format!("{id}.tmrc")).exists());
        assert!(temp.0.join(format!(".{id}.smd-0.del")).join("not-a-file").is_dir(), "the rest waits under a name the list ignores");
        assert!(!archive.delete(&id).unwrap(), "nothing of that id is listed any more");
    }

    /// rc.9: this module's cases in one table. Each case runs on its own thread, as the test harness ran it.
    #[test]
    fn case_table() {
        crate::test_table::run(&[
            ("a_capture_is_written_as_schema_2_with_52_byte_records_and_keeps_each_pose", a_capture_is_written_as_schema_2_with_52_byte_records_and_keeps_each_pose as fn()),
            ("a_schema_1_capture_loads_with_no_pose", a_schema_1_capture_loads_with_no_pose as fn()),
            ("the_list_strides_by_the_files_schema", the_list_strides_by_the_files_schema as fn()),
            ("saving_over_a_schema_1_capture_keeps_the_old_file", saving_over_a_schema_1_capture_keeps_the_old_file as fn()),
            ("a_capture_cut_short_or_padded_is_refused_at_either_record_size", a_capture_cut_short_or_padded_is_refused_at_either_record_size as fn()),
            ("schema_3_is_refused", schema_3_is_refused as fn()),
            ("delete_removes_a_bundle_and_a_plain_capture_and_the_listing_drops_them", delete_removes_a_bundle_and_a_plain_capture_and_the_listing_drops_them as fn()),
            ("a_delete_that_fails_after_it_commits_never_lists_a_broken_capture", a_delete_that_fails_after_it_commits_never_lists_a_broken_capture as fn()),
            ("a_saved_capture_lists_each_side_with_its_fighter", a_saved_capture_lists_each_side_with_its_fighter as fn()),
            ("a_capture_file_with_no_new_key_reads_back_both_sides", a_capture_file_with_no_new_key_reads_back_both_sides as fn()),
            ("a_capture_being_written_is_not_listed_until_it_is_committed", a_capture_being_written_is_not_listed_until_it_is_committed as fn()),
            ("mii_metadata_roundtrips_and_conflicting_duplicates_preserve_the_capture", mii_metadata_roundtrips_and_conflicting_duplicates_preserve_the_capture as fn()),
            ("saves_and_reopens_explicit_samples_and_truncation_metadata", saves_and_reopens_explicit_samples_and_truncation_metadata as fn()),
            ("ids_are_separate_from_duplicate_unicode_display_names", ids_are_separate_from_duplicate_unicode_display_names as fn()),
            ("duplicate_save_preserves_published_bytes_and_rejects_other_identity", duplicate_save_preserves_published_bytes_and_rejects_other_identity as fn()),
            ("rejects_invalid_game_version_on_save_before_creating_the_archive", rejects_invalid_game_version_on_save_before_creating_the_archive as fn()),
            ("rejects_invalid_game_versions_in_headers_without_removing_files", rejects_invalid_game_versions_in_headers_without_removing_files as fn()),
            ("listing_uses_header_only_while_load_validates_samples", listing_uses_header_only_while_load_validates_samples as fn()),
            ("malformed_truncated_oversized_and_unsupported_files_are_reported_and_kept", malformed_truncated_oversized_and_unsupported_files_are_reported_and_kept as fn()),
        ]);
    }
    }
}
