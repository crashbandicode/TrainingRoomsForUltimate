//! Training ↔ smash-match-data adapter, built against the shared crate's HEAD
//! `faac04e1a49bebd33cb2fd8f0967e120eabca899`. The shared crate supplies the
//! model, archive I/O, validation and clip resolution; it ships no consumer
//! adapters. Everything Training-specific is owned here, in `live_frame.rs`
//! (`LiveInput::project`) and in `replay.rs` (`ReplayTrack::export`):
//! * header and provenance: the `training_native_f32` layout, the opaque
//!   serializer-counter raw unit, partial channel declarations, `Clocks::NONE`;
//! * actor lifecycle derived from native object ids (spawn, form change, despawn);
//! * canonical native f32 inputs and kinematics, bit-exact in the timeline;
//! * the one-pass `Projector` into Training's compact cache, which quantises
//!   analog values only at this consumer boundary (B7–B9 bounds on actors,
//!   manifest/timeline/line sizes and event count);
//! * Switch-compatible staging: the absent-destination manifest rewrite and a
//!   same-parent publish rename, instead of the shared `Recorder::finish`.
//!
//! Host tests include a HEAD `Recorder` parity oracle and selected-boundary
//! checks against known source frames.
//!
//! Canonical native observations, published together with a compact editor cache.
//! All JSONL work belongs on a serialized worker, never on a menu/frame callback.
//! `Before` is the proposed pre-fighter-callback phase, pending runtime qualification;
//! it is not an acceptance claim about input application order.
//! Native XYZ ABI, body transitions, retained-float heap headroom, SD throughput/
//! queue drops and same-parent target directory rename still need parent acceptance.
//! Published files must remain immutable during canonical load: the bounded
//! prescan/reopen protocol does not protect against concurrent external replacement.
//! Host tests below are implementation evidence only after the parent runs them.

use std::{collections::BTreeMap, fs::{self, File, OpenOptions}, io::{self, BufRead, BufReader},
    path::{Path, PathBuf}, sync::atomic::{AtomicU64, Ordering}};
use smash_match_data::{archive::{self, ArchiveWriter}, model::*, validate::{self, StreamChecker}, WriteOptions};
use crate::engine::mii::replay::{ReplayMiis, MAX_ENCODED_LEN};
use crate::model::store::{create_record_dir, RECORDING_ROOT};
use {crate::engine::macros::capture_archive::{decode_file_id, encode_file_id, validate_game_version,
    validate_replay_id, validate_replay_name, MAX_CAPTURE_TRACKS}, crate::engine::macros::live_frame::{LiveFrame, LiveInput, LiveSession}, crate::engine::macros::CaptureArchive, crate::engine::macros::CaptureSaveOutcome, crate::engine::macros::ReplayFrame, crate::engine::macros::ReplaySession, crate::engine::macros::ReplayTrack, crate::engine::macros::SavedCapture, crate::engine::macros::StartState, crate::engine::macros::MAX_FRAMES};

const MAX_ACTORS: usize = 1024;
const MAX_MANIFEST: u64 = 1024 * 1024;
const MAX_TIMELINE: u64 = 256 * 1024 * 1024;
const MAX_LINE: usize = 16 * 1024;
// State + input + possible form change per sample, raw per group, replacement
// spawn/despawn per actor, optional Mii metadata, two recording boundaries and one End.
const MAX_EVENTS: u64 = (3 * MAX_CAPTURE_TRACKS * MAX_FRAMES + MAX_FRAMES + 2 * MAX_ACTORS + 4) as u64;
const LAYOUT: &str = "training_native_f32";
const COUNTER: &str = "smash13_0_5_serializer_counter_u32le";
const MII_REPLAY: &str = "training_mii_replay_v1";
const BREAK_REASON: &str = "native record continued without live play (match phase change)";
const PHASE_NOTE: &str = "State(Before) is the proposed pre-fighter-callback phase, NOT an acceptance claim; input application order and Effective inputs are pending runtime qualification.";
static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

fn bad(message: impl ToString) -> io::Error { io::Error::new(io::ErrorKind::InvalidData, message.to_string()) }
fn archive_write_error(error: archive::ArchiveError) -> io::Error {
    if let archive::ArchiveError::Io { path, .. } = &error {
        RECORDING_ROOT.write_failed(path);
    }
    bad(error)
}

fn check_header(header: &CaptureHeader) -> io::Result<()> {
    if let Some(issue) = validate::validate_header(header).into_iter().find(|i| i.is_error()) {
        return Err(bad(format!("shared header: {issue:?}")));
    }
    Ok(())
}
fn check_event(checker: &mut StreamChecker, event: &Event) -> io::Result<()> {
    if let Some(issue) = checker.check(event).into_iter().find(|i| i.is_error()) {
        return Err(bad(format!("shared event: {issue:?}")));
    }
    Ok(())
}

fn header(id: &str, name: &str, version: &str, entries: &[u8]) -> CaptureHeader {
    let axes = AxisLayout { encoding: AxisEncoding::F32, min: None, max: None,
        neutral: None, float_scale: None, note: None };
    let mut source = Source::live_match();
    source.description = Some(name.into());
    CaptureHeader { capture_id: id.into(), recorder: ToolVersion::new("Training", "shared-capture-1"),
        game: GameBuild::ultimate(version), source,
        rules: Rules { target: RulesetTarget::Competitive, ..Rules::default() },
        entries: entries.iter().copied().map(FighterEntry::new).collect(),
        input_layouts: vec![InputLayout { id: LAYOUT.into(), description: Some("Native ControlModule observations".into()),
            buttons: ButtonLayout { width_bits: 32, ..ButtonLayout::default() },
            left_stick: axes.clone(), right_stick: axes, raw_encoding: None }],
        channels: ChannelSupport { inputs: Supply::partial(PHASE_NOTE),
            kinematics: Supply::partial(PHASE_NOTE), situation: Supply::partial(PHASE_NOTE),
            lifecycle: Supply::partial("First observation, native object replacement and form changes only; no observed death/respawn."),
            ..ChannelSupport::default() },
        notes: vec![PHASE_NOTE.into(), "Serializer counter is opaque raw provenance, not a tick/input_seq/record clock. All samples explicit; actual rules, stage and controllers unknown.".into()],
        ..CaptureHeader::default() }
}

fn identity(entry: u8, frame: &LiveFrame) -> io::Result<ActorIdentity> {
    Ok(ActorIdentity { entry: Some(entry), fighter_kind: Some(frame.start.fighter_kind),
        costume: Some(u8::try_from(frame.start.costume).map_err(bad)?),
        native_object_id: Some(frame.body), ..ActorIdentity::default() })
}

fn validate_session(session: &LiveSession) -> io::Result<usize> {
    if session.tracks.is_empty() || session.tracks.len() > MAX_CAPTURE_TRACKS { return Err(bad("expected 1..8 tracks")); }
    let mut seen = [false; 8];
    let mut actors = 0;
    let mut longest = 0;
    for track in &session.tracks {
        let entry = usize::try_from(track.entry).map_err(bad)?;
        if entry >= 8 || seen[entry] { return Err(bad("duplicate or invalid fighter entry")); }
        seen[entry] = true;
        if track.frames.is_empty() || track.frames.len() > MAX_FRAMES { return Err(bad("invalid track length")); }
        longest = longest.max(track.frames.len());
        let mut body = None;
        for frame in &track.frames {
            if !frame.is_valid() { return Err(bad("invalid native frame")); }
            identity(entry as u8, frame)?;
            if body != Some(frame.body) { actors += 1; body = Some(frame.body); }
        }
    }
    if actors > MAX_ACTORS { return Err(bad("too many actor incarnations")); }
    session.first_counter.ok_or_else(|| bad("missing serializer counter"))?;
    // Breaks (P-TIMER): ascending inside the frames, each resuming past the counter before it.
    if session.breaks.len() > crate::engine::macros::MAX_BREAKS { return Err(bad("too many capture breaks")); }
    let mut previous_index = 0;
    for b in &session.breaks {
        let before = b.index.checked_sub(1).and_then(|i| session.counter_at(i));
        if b.index <= previous_index || b.index as usize >= longest
            || before.is_none_or(|before| before.checked_add(1).is_none_or(|next| b.counter <= next)) {
            return Err(bad("invalid capture break"));
        }
        previous_index = b.index;
    }
    session.counter_at((longest - 1) as u32).ok_or_else(|| bad("serializer counter wraps"))?;
    Ok(longest)
}

#[derive(Clone, Debug)]
pub struct SharedCaptureArchive { root: PathBuf }

impl SharedCaptureArchive {
    pub fn new(root: impl Into<PathBuf>) -> Self { Self { root: root.into() } }

    fn require_absolute(&self) -> io::Result<()> {
        if !self.root.is_absolute() { return Err(bad("shared archive root must be absolute")); }
        Ok(())
    }

    #[cfg(test)]
    pub fn save_with_outcome(&self, replay_id: &str, replay_name: &str, game_version: &str,
        session: &LiveSession) -> io::Result<CaptureSaveOutcome> {
        self.save_with_miis(replay_id, replay_name, game_version, session, None)
    }

    /// The optional replay Mii payload and editor cache publish in the same bundle rename.
    /// An existing capture keeps its original association, including unavailable metadata.
    #[cfg(test)]
    pub fn save_with_miis(&self, replay_id: &str, replay_name: &str, game_version: &str,
        session: &LiveSession, miis: Option<&ReplayMiis>) -> io::Result<CaptureSaveOutcome> {
        self.save_with_stage(replay_id, replay_name, game_version, session, miis, None)
    }

    pub fn save_with_stage(&self, replay_id: &str, replay_name: &str, game_version: &str,
        session: &LiveSession, miis: Option<&ReplayMiis>,
        stage_key: Option<crate::model::edge_juggle::saved::StageKey>) -> io::Result<CaptureSaveOutcome> {
        self.require_absolute()?;
        validate_replay_id(replay_id).map_err(bad)?;
        validate_replay_name(replay_name).map_err(bad)?;
        validate_game_version(game_version).map_err(bad)?;
        let longest = validate_session(session)?;
        let id = encode_file_id(replay_id);
        let final_dir = self.root.join(format!("{id}.smd"));
        if publication_path_exists(&final_dir)? {
            same_identity(&self.load(&id)?, replay_id, replay_name, game_version, miis)?;
            return Ok(CaptureSaveOutcome { id, created: false });
        }
        // A pre-existing legacy capture remains authoritative for its identity.
        let legacy = self.root.join(format!("{id}.tmrc"));
        if publication_path_exists(&legacy)? {
            same_identity(&CaptureArchive::new(&self.root).load(&id)?, replay_id, replay_name, game_version, miis)?;
            return Ok(CaptureSaveOutcome { id, created: false });
        }
        create_record_dir(&self.root)?;
        let staging = self.create_staging(&id)?;
        let entries: Vec<u8> = session.tracks.iter().map(|t| t.entry as u8).collect();
        let h = header(&id, replay_name, game_version, &entries);
        check_header(&h)?;
        let mut checker = StreamChecker::new(&h);
        let mut projector = Projector::new(&h)?;
        let mut writer = ArchiveWriter::create(&staging, Manifest::new(h),
            &WriteOptions { flush_each_event: false, overwrite: false }).map_err(archive_write_error)?;
        let mut seq = 0;
        let mut emit = |body| -> io::Result<()> {
            let event = Event { seq, clocks: Clocks::NONE, body };
            projector.consume(&event)?;
            check_event(&mut checker, &event)?;
            writer.write_event(&event).map_err(archive_write_error)?;
            seq += 1;
            Ok(())
        };
        emit(EventBody::Boundary(BoundaryKind::RecordingStart))?;
        if let Some(miis) = miis {
            emit(EventBody::Raw(RawUnit {
                raw: RawBytes::new(MII_REPLAY, &miis.to_bytes()), source_offset: None,
            }))?;
        }
        let mut tracks: Vec<_> = session.tracks.iter().collect();
        tracks.sort_by_key(|t| t.entry);
        let mut active: [Option<(ActorId, ActorIdentity)>; 8] = std::array::from_fn(|_| None);
        let mut next_actor = 0;
        for index in 0..longest {
            let counter = session.counter_at(index as u32).ok_or_else(|| bad("missing counter"))?;
            // P-TIMER: the native record went on without live play before this frame (sudden death).
            if session.breaks.iter().any(|b| b.index as usize == index) {
                emit(EventBody::Gap { actor: None, reason: Some(BREAK_REASON.into()) })?;
            }
            emit(EventBody::Raw(RawUnit { raw: RawBytes::new(COUNTER, &counter.to_le_bytes()), source_offset: Some(0x200078) }))?;
            for track in &tracks {
                let Some(frame) = track.frames.get(index) else { continue };
                let entry = track.entry as u8;
                let ident = identity(entry, frame)?;
                let slot = &mut active[entry as usize];
                if slot.as_ref().is_some_and(|(_, old)| old.native_object_id != ident.native_object_id) {
                    emit(EventBody::Lifecycle { actor: slot.as_ref().ok_or_else(|| bad("missing actor"))?.0,
                        event: LifecycleEvent::Despawn { cause: DespawnCause::Unknown } })?;
                    *slot = None;
                }
                let actor = if let Some((actor, old)) = slot {
                    if *old != ident {
                        emit(EventBody::Lifecycle { actor: *actor, event: LifecycleEvent::FormChange { identity: ident.clone() } })?;
                        *old = ident;
                    }
                    *actor
                } else {
                    let actor = ActorId(next_actor); next_actor += 1;
                    emit(EventBody::Lifecycle { actor, event: LifecycleEvent::Spawn { identity: ident.clone(), cause: SpawnCause::Unknown } })?;
                    *slot = Some((actor, ident)); actor
                };
                emit(EventBody::State { actor, phase: Phase::Before,
                    sample: FighterSample::unsupported().with_kinematics(Kinematics {
                        position: Vec3::new(frame.x, frame.y, frame.position_z), facing: frame.start.facing,
                        velocity: Some(Vec3::new(frame.start.speed_x, frame.start.speed_y, frame.speed_z)),
                    }).with_situation(Situation { situation_kind: frame.start.situation, status_kind: frame.start.status,
                        grounded: None, hitstop_frames: None }) })?;
                let [lx, ly, rx, ry] = frame.input.axes;
                emit(EventBody::Input(InputEvent { actor: Some(actor), entry: Some(entry), controller: None,
                    origin: InputOrigin::Effective, layout: LAYOUT.into(), buttons: Channel::Observed(Buttons::new(frame.input.buttons)),
                    left_stick: Channel::Observed(Stick::F32 { x: lx, y: ly }),
                    right_stick: Channel::Observed(Stick::F32 { x: rx, y: ry }), raw: None }))?;
            }
        }
        emit(EventBody::Boundary(BoundaryKind::RecordingEnd))?;
        // End.events counts the preceding lines, not itself.
        let preceding = writer.events_written();
        let end = Event { seq: preceding, clocks: Clocks::NONE, body: EventBody::End { events: preceding } };
        projector.consume(&end)?;
        check_event(&mut checker, &end)?;
        writer.write_event(&end).map_err(archive_write_error)?;
        writer.flush().map_err(archive_write_error)?;
        let mut manifest = writer.manifest().clone();
        manifest.completion = if session.truncated { Completion::truncated("Training native capture was truncated") } else { Completion::complete() };
        manifest.completion.events = Some(writer.events_written());
        manifest.completion.last_seq = writer.last_seq();
        manifest.actors = checker.actor_summaries();
        manifest.boundaries = checker.boundaries().to_vec();
        drop(writer);
        // Sync through a write-capable handle without truncation. Buffer flush
        // alone is not a durability barrier on every host filesystem.
        let synced = OpenOptions::new().write(true).truncate(false)
            .open(staging.join(TIMELINE_FILE)).and_then(|file| file.sync_all());
        // Only this exclusive staging directory's own open manifest is removed.
        // Switch cannot replace an existing destination with rename.
        let cleared_manifest = synced.and_then(|()| fs::remove_file(staging.join(MANIFEST_FILE)));
        RECORDING_ROOT.watch_write(&staging, cleared_manifest)?;
        archive::write_manifest(&staging, &manifest).map_err(archive_write_error)?;
        let (mut projected, projected_miis) = projector.finish(session.truncated)?;
        // The identity read with the capture goes into the editor cache's header; the timeline has no field for it.
        for track in &mut projected.tracks {
            let live = session.tracks.iter().find(|live| live.entry == track.entry).ok_or_else(|| bad("missing live track"))?;
            if track.frames.len() != live.frames.len() { return Err(bad("live track length disagrees with projection")); }
            track.fighter = live.fighter;
            for (frame, live) in track.frames.iter_mut().zip(&live.frames) { frame.pose = live.pose; }
        }
        CaptureArchive::new(&staging).save_with_stage(replay_id, replay_name, game_version, &projected, projected_miis.as_ref(), stage_key)?;
        prescan(&staging.join(TIMELINE_FILE))?;
        bounded_file(&staging.join(MANIFEST_FILE), MAX_MANIFEST)?;
        // Caller serializes publication. Never replace a concurrently appearing path.
        if publication_path_exists(&final_dir)? || publication_path_exists(&legacy)? {
            return Err(bad("capture destination appeared during publication"));
        }
        RECORDING_ROOT.watch_write(&final_dir, fs::rename(&staging, &final_dir))?;
        Ok(CaptureSaveOutcome { id, created: true })
    }

    fn create_staging(&self, id: &str) -> io::Result<PathBuf> {
        for _ in 0..64 {
            let nonce = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let path = self.root.join(format!(".{id}.smd-{nonce}.tmp"));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(path),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return RECORDING_ROOT.watch_write(&path, Err(e)),
            }
        }
        Err(io::Error::new(io::ErrorKind::AlreadyExists, "staging retry limit reached"))
    }

    /// Canonical streaming re-projection for host/off-thread use only. Never
    /// mutates the canonical capture or repairs its derived editor cache.
    pub fn load(&self, id: &str) -> io::Result<SavedCapture> {
        self.require_absolute()?;
        let replay_id = decode_file_id(id).map_err(bad)?;
        let dir = self.root.join(format!("{id}.smd"));
        if !fs::symlink_metadata(&dir)?.file_type().is_dir() { return Err(bad("capture is not a directory")); }
        bounded_file(&dir.join(MANIFEST_FILE), MAX_MANIFEST)?;
        let manifest = archive::read_manifest(&dir).map_err(bad)?;
        if manifest.actors.len() > MAX_ACTORS || manifest.timeline_file != TIMELINE_FILE { return Err(bad("invalid shared manifest bounds/path")); }
        let name = manifest.capture.source.description.as_deref().ok_or_else(|| bad("missing replay title"))?;
        let version = manifest.capture.game.version.as_deref().ok_or_else(|| bad("missing game version"))?;
        validate_replay_name(name).map_err(bad)?;
        validate_game_version(version).map_err(bad)?;
        let entries: Vec<u8> = manifest.capture.entries.iter().map(|e| e.entry).collect();
        if manifest.capture != header(id, name, version, &entries) { return Err(bad("unexpected capture identity/provenance/layout")); }
        check_header(&manifest.capture)?;
        prescan(&dir.join(TIMELINE_FILE))?;
        let mut projector = Projector::new(&manifest.capture)?;
        let mut checker = StreamChecker::new(&manifest.capture);
        let mut reader = archive::open_timeline(&dir, &manifest).map_err(bad)?;
        while let Some(event) = reader.next_event().map_err(bad)? {
            // Project first: its actor/channel restrictions bound checker state.
            projector.consume(&event)?;
            check_event(&mut checker, &event)?;
        }
        let truncated = match reader.completeness() {
            Some(Completeness::Complete) => false,
            Some(Completeness::DeclaredTruncated { .. }) => true,
            _ => return Err(bad("incomplete shared timeline")),
        };
        if manifest.actors != checker.actor_summaries() || manifest.boundaries != checker.boundaries()
            || manifest.completion.events != Some(checker.accepted()) || manifest.completion.last_seq != checker.last_seq() {
            return Err(bad("manifest derived metadata disagrees with timeline"));
        }
        let (mut session, miis) = projector.finish(truncated)?;
        let cache = CaptureArchive::new(&dir).load(id)?;
        same_identity(&cache, &replay_id, name, version, miis.as_ref())?;
        if !same_projection(&session, &cache.session) { return Err(bad("compact cache disagrees with canonical timeline")); }
        for track in &mut session.tracks {
            let cached = cache.session.tracks.iter().find(|cached| cached.entry == track.entry).ok_or_else(|| bad("missing cache track"))?;
            if track.frames.len() != cached.frames.len() { return Err(bad("cache track length disagrees with projection")); }
            track.fighter = cached.fighter;
            for (frame, cached) in track.frames.iter_mut().zip(&cached.frames) { frame.pose = cached.pose; }
        }
        Ok(SavedCapture { replay_id, replay_name: name.into(), game_version: version.into(), session, miis, stage_key: cache.stage_key })
    }
}

// A filesystem error here can stop publication before mkdir; an absent destination is ordinary.
fn publication_path_exists(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(err) => RECORDING_ROOT.watch_write(path, Err(err)),
    }
}
fn bounded_file(path: &Path, limit: u64) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.file_type().is_file() || meta.len() > limit { return Err(bad("shared file type/size exceeds bound")); }
    Ok(())
}
fn prescan(path: &Path) -> io::Result<()> {
    bounded_file(path, MAX_TIMELINE)?;
    let mut reader = BufReader::new(File::open(path)?);
    let (mut line, mut lines, mut total) = (0usize, 0u64, 0u64);
    loop {
        let buf = reader.fill_buf()?;
        if buf.is_empty() { break; }
        for &byte in buf {
            line += 1; total += 1;
            if line > MAX_LINE || total > MAX_TIMELINE { return Err(bad("timeline line/size exceeds bound")); }
            if byte == b'\n' { lines += 1; line = 0; }
            if lines > MAX_EVENTS { return Err(bad("timeline event count exceeds bound")); }
        }
        let len = buf.len(); reader.consume(len);
    }
    if line != 0 || lines == 0 { return Err(bad("empty or unterminated timeline")); }
    Ok(())
}
fn same_identity(saved: &SavedCapture, id: &str, name: &str, version: &str, miis: Option<&ReplayMiis>) -> io::Result<()> {
    if saved.replay_id != id || saved.replay_name != name || saved.game_version != version { return Err(bad("capture identity mismatch")); }
    if saved.miis.as_ref() != miis { return Err(bad("capture Mii association mismatch")); }
    Ok(())
}
fn same_projection(a: &ReplaySession, b: &ReplaySession) -> bool {
    a.truncated == b.truncated && a.breaks == b.breaks && a.tracks.len() == b.tracks.len() && a.tracks.iter().zip(&b.tracks).all(|(a,b)| {
        a.entry == b.entry && a.quantized_analog == b.quantized_analog && a.frames.len() == b.frames.len()
            && a.frames.iter().zip(&b.frames).all(|(a,b)| a.input == b.input
                && a.start.fighter_kind == b.start.fighter_kind && a.start.costume == b.start.costume
                && a.start.situation == b.start.situation && a.start.status == b.start.status
                && [a.x,a.y,a.start.facing,a.start.speed_x,a.start.speed_y].map(f32::to_bits)
                    == [b.x,b.y,b.start.facing,b.start.speed_x,b.start.speed_y].map(f32::to_bits))
    })
}

struct ProjectedActor { identity: ActorIdentity, alive: bool }
struct Projector {
    miis: Option<ReplayMiis>,
    tracks: Vec<ReplayTrack>, slots: [Option<usize>; 8],
    actors: BTreeMap<ActorId, ProjectedActor>, active: [Option<ActorId>; 8],
    pending: Option<(ActorId, Kinematics, Situation)>,
    counter: Option<u32>, group: usize, last_entry: Option<u8>, group_samples: usize,
    started: bool, stopped: bool, ended: bool, seq: u64,
    /// A global Gap was just read: the next counter may jump (P-TIMER).
    gap: bool, breaks: Vec<u32>,
}

impl Projector {
    fn new(h: &CaptureHeader) -> io::Result<Self> {
        if h.entries.is_empty() || h.entries.len() > MAX_CAPTURE_TRACKS { return Err(bad("invalid projected roster")); }
        let mut slots = [None; 8];
        let mut tracks = Vec::new();
        for entry in &h.entries {
            if entry.entry >= 8 || slots[entry.entry as usize].is_some() { return Err(bad("duplicate/invalid projected entry")); }
            slots[entry.entry as usize] = Some(tracks.len());
            tracks.push(ReplayTrack { fighter: None, entry: entry.entry as i32, frames: Vec::new(), quantized_analog: false });
        }
        Ok(Self { miis: None, tracks, slots, actors: BTreeMap::new(), active: [None; 8], pending: None,
            counter: None, group: 0, last_entry: None, group_samples: 0, started: false, stopped: false, ended: false, seq: 0,
            gap: false, breaks: Vec::new() })
    }

    fn consume(&mut self, e: &Event) -> io::Result<()> {
        if e.seq != self.seq || e.clocks != Clocks::NONE || self.ended { return Err(bad("unexpected event ordering/clocks")); }
        self.seq += 1;
        if self.pending.is_some() && !matches!(e.body, EventBody::Input(_)) { return Err(bad("state must be immediately followed by input")); }
        match &e.body {
            EventBody::Boundary(BoundaryKind::RecordingStart) if !self.started && e.seq == 0 => self.started = true,
            EventBody::Boundary(BoundaryKind::RecordingEnd) if self.started && !self.stopped && self.group_samples > 0 => self.stopped = true,
            EventBody::End { events } if self.stopped && *events == e.seq => self.ended = true,
            EventBody::Raw(raw) if raw.raw.encoding == MII_REPLAY => {
                if !self.started || self.stopped || e.seq != 1 || self.miis.is_some()
                    || self.counter.is_some() || raw.source_offset.is_some()
                    || raw.raw.hex.len() > 2 * MAX_ENCODED_LEN {
                    return Err(bad("invalid replay Mii placement or bounds"));
                }
                self.miis = Some(ReplayMiis::from_bytes(&raw.raw.bytes().map_err(bad)?).map_err(bad)?);
            }
            EventBody::Raw(raw) if self.started && !self.stopped => {
                if raw.raw.encoding != COUNTER || raw.source_offset != Some(0x200078) || raw.raw.hex.len() != 8 { return Err(bad("invalid serializer provenance")); }
                let bytes: [u8;4] = raw.raw.bytes().map_err(bad)?.try_into().map_err(|_| bad("counter width"))?;
                let value = u32::from_le_bytes(bytes);
                if let Some(previous) = self.counter {
                    let next = previous.checked_add(1);
                    let resumed = self.gap && next.is_some_and(|next| value > next);
                    if self.group_samples == 0 || (next != Some(value) && !resumed) || (self.gap && !resumed) {
                        return Err(bad("counter gap/wrap or empty group"));
                    }
                    self.group += 1;
                    if resumed {
                        if self.breaks.len() >= crate::engine::macros::MAX_BREAKS { return Err(bad("too many capture breaks")); }
                        self.breaks.push(self.group as u32);
                    }
                } else if self.gap { return Err(bad("gap before the first sample group")); }
                self.gap = false;
                if self.group >= MAX_FRAMES { return Err(bad("too many sample groups")); }
                self.counter = Some(value); self.last_entry = None; self.group_samples = 0;
            }
            EventBody::Gap { actor: None, reason: Some(reason) } if self.counter.is_some() && !self.stopped && !self.gap
                && self.group_samples > 0 && reason == BREAK_REASON => self.gap = true,
            EventBody::Lifecycle { actor, event } if self.counter.is_some() && !self.stopped => {
                match event {
                    LifecycleEvent::Spawn { identity, cause: SpawnCause::Unknown } => {
                        let entry = self.identity_entry(identity)?;
                        if self.actors.len() >= MAX_ACTORS || self.actors.contains_key(actor) || self.active[entry].is_some() { return Err(bad("actor limit/reuse or overlapping entry")); }
                        self.actors.insert(*actor, ProjectedActor { identity: identity.clone(), alive: true });
                        self.active[entry] = Some(*actor);
                    }
                    LifecycleEvent::FormChange { identity } => {
                        let entry = self.identity_entry(identity)?;
                        let old = self.actors.get_mut(actor).ok_or_else(|| bad("unknown actor"))?;
                        if !old.alive || self.active[entry] != Some(*actor) || old.identity.entry != identity.entry
                            || old.identity.native_object_id != identity.native_object_id { return Err(bad("invalid form identity")); }
                        old.identity = identity.clone();
                    }
                    LifecycleEvent::Despawn { cause: DespawnCause::Unknown } => {
                        let old = self.actors.get_mut(actor).ok_or_else(|| bad("unknown actor"))?;
                        let entry = old.identity.entry.ok_or_else(|| bad("missing entry"))? as usize;
                        if !old.alive || self.active[entry] != Some(*actor) { return Err(bad("invalid despawn")); }
                        old.alive = false; self.active[entry] = None;
                    }
                    _ => return Err(bad("unsupported lifecycle")),
                }
            }
            EventBody::State { actor, phase: Phase::Before, sample } if self.counter.is_some() && !self.stopped => {
                let observed = self.actors.get(actor).ok_or_else(|| bad("unknown state actor"))?;
                if !observed.alive { return Err(bad("state for inactive actor")); }
                let (Channel::Observed(k), Channel::Observed(s)) = (&sample.kinematics, &sample.situation) else { return Err(bad("missing explicit state")); };
                if !matches!(sample.animation, Channel::Unsupported) || !matches!(sample.vitals, Channel::Unsupported)
                    || k.velocity.is_none() || s.grounded.is_some() || s.hitstop_frames.is_some() { return Err(bad("unexpected state channels")); }
                self.pending = Some((*actor, *k, *s));
            }
            EventBody::Input(input) if !self.stopped => {
                let (actor, k, s) = self.pending.take().ok_or_else(|| bad("input without explicit before state"))?;
                let ident = &self.actors.get(&actor).ok_or_else(|| bad("missing input identity"))?.identity;
                let entry = ident.entry.ok_or_else(|| bad("missing entry"))?;
                if input.actor != Some(actor) || input.entry != Some(entry) || input.controller.is_some()
                    || input.origin != InputOrigin::Effective || input.layout != LAYOUT || input.raw.is_some()
                    || self.last_entry.is_some_and(|last| entry <= last) { return Err(bad("mixed actor/entry/layout or sample order")); }
                let (Channel::Observed(buttons), Channel::Observed(Stick::F32 { x: lx, y: ly }),
                    Channel::Observed(Stick::F32 { x: rx, y: ry })) = (&input.buttons, &input.left_stick, &input.right_stick)
                    else { return Err(bad("missing native axes/buttons")); };
                let native = LiveInput { buttons: buttons.bits, axes: [*lx,*ly,*rx,*ry] };
                let velocity = k.velocity.ok_or_else(|| bad("missing velocity"))?;
                if !native.is_finite() || !k.position.is_finite() || !velocity.is_finite() || !k.facing.is_finite() { return Err(bad("non-finite sample")); }
                let track = &mut self.tracks[self.slots[entry as usize].ok_or_else(|| bad("undeclared entry"))?];
                if track.frames.len() != self.group || track.frames.len() >= MAX_FRAMES { return Err(bad("noncontiguous or oversized track")); }
                let (input, quantized) = native.project();
                track.quantized_analog |= quantized;
                if track.frames.len() == track.frames.capacity() {
                    let target = track.frames.capacity().saturating_mul(2).clamp(256, MAX_FRAMES);
                    track.frames.try_reserve_exact(target - track.frames.len()).map_err(bad)?;
                }
                track.frames.push(ReplayFrame { pose: crate::engine::macros::PackedPose::NONE, input, x: k.position.x, y: k.position.y,
                    start: StartState { fighter_kind: ident.fighter_kind.ok_or_else(|| bad("missing kind"))?,
                        costume: ident.costume.ok_or_else(|| bad("missing costume"))? as u32,
                        facing: k.facing, situation: s.situation_kind, status: s.status_kind,
                        speed_x: velocity.x, speed_y: velocity.y } });
                self.last_entry = Some(entry); self.group_samples += 1;
            }
            _ => return Err(bad("unexpected shared event")),
        }
        Ok(())
    }

    fn identity_entry(&self, i: &ActorIdentity) -> io::Result<usize> {
        let entry = i.entry.ok_or_else(|| bad("missing actor entry"))? as usize;
        if entry >= 8 || self.slots[entry].is_none() || i.fighter_kind.is_none_or(|k| k < 0)
            || i.costume.is_none() || i.native_object_id.is_none() || i.controller.is_some()
            || i.control != ControlKind::Unknown || i.fighter_name.is_some() || i.form.is_some() || i.team.is_some() {
            return Err(bad("invalid actor identity"));
        }
        Ok(entry)
    }

    fn finish(self, truncated: bool) -> io::Result<(ReplaySession, Option<ReplayMiis>)> {
        if !self.ended || self.pending.is_some() || self.tracks.iter().any(|t| t.frames.is_empty()) { return Err(bad("empty or unfinished projection")); }
        if self.gap { return Err(bad("gap without a following sample group")); }
        Ok((ReplaySession { tracks: self.tracks, truncated, breaks: self.breaks }, self.miis))
    }
}

#[cfg(test)]
mod tests {
    lib_unit_tests! {
    use super::*;
    use crate::engine::macros::live_frame::LiveTrack;
    use smash_match_data_oracle::{validate_capture, CaptureExt};
    

    struct Fixture(crate::test_scratch::Scratch);
    struct RestorePermissions(Vec<PathBuf>, fs::Permissions);
    /// `open` made read-only by the portable call: on Unix a folder then refuses changes to its entries. Windows
    /// ignores the attribute on a folder, so there the two tests below find the folder open and show nothing.
    fn read_only(open: &fs::Permissions) -> fs::Permissions {
        let mut locked = open.clone();
        locked.set_readonly(true);
        locked
    }
    impl Drop for RestorePermissions {
        fn drop(&mut self) {
            for path in &self.0 { let _ = fs::set_permissions(path, self.1.clone()); }
        }
    }
    impl Fixture {
        fn new() -> Self {
            Self(crate::test_scratch::Scratch::new("training-shared-test"))
        }
        fn archive(&self) -> SharedCaptureArchive { SharedCaptureArchive::new(&self.0) }
        fn publish(&self, s: &LiveSession) -> PathBuf {
            let outcome = self.archive().save_with_outcome("native-id", "Native title", "13.0.5", s).unwrap();
            assert!(outcome.created);
            self.0.join(format!("{}.smd", outcome.id))
        }
        fn load(&self) -> io::Result<SavedCapture> { self.archive().load(&encode_file_id("native-id")) }
    }
    fn frame(axes: [f32;4]) -> LiveFrame {
        LiveFrame { pose: crate::engine::macros::PackedPose::NONE, input: LiveInput { buttons: 0x80000201, axes },
            start: StartState { speed_x: -0.0, speed_y: f32::from_bits(1), status: 14,
                ..StartState::neutral(18, 2, -1.0) },
            x: -0.0, y: f32::from_bits(2), position_z: f32::from_bits(0x80000001),
            speed_z: f32::from_bits(3), body: 91 }
    }
    fn session() -> LiveSession {
        LiveSession { tracks: vec![LiveTrack { fighter: None, entry: 1, frames: vec![
            frame([-0.0, f32::from_bits(1), 0.49999997 / 120.0, 2.0]),
            frame([-2.0, -0.5 / 120.0, 0.5 / 120.0, f32::from_bits(0x80000001)]),
        ] }], truncated: false, first_counter: Some(123), breaks: Vec::new() }
    }

    fn replay_save_rechecks_a_failed_root_but_keeps_readiness_for_invalid_data() {
        use crate::model::store::RECORDING_ROOT;

        let scratch = Fixture::new();
        let root = scratch.0.join("TrainingRooms");
        let displaced = scratch.0.join("displaced");
        fs::create_dir(&root).unwrap();
        let archive = SharedCaptureArchive::new(root.join("replay_captures"));
        let capture = session();

        RECORDING_ROOT.with_test_root(&root, || {
            let mut checks = 0;
            let mut probe = || {
                checks += 1;
                root.is_dir()
            };
            assert!(RECORDING_ROOT.ready(&mut probe));
            assert!(archive.save_with_stage("native-id", "Native title", "13.0.5", &capture, None, None).unwrap().created);

            let mut invalid = capture.clone();
            invalid.tracks.clear();
            let Err(error) = archive.save_with_stage("invalid", "Native title", "13.0.5", &invalid, None, None) else { panic!("invalid session must fail"); };
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
            assert!(RECORDING_ROOT.ready(|| panic!("invalid capture must preserve root readiness")));

            let Err(error) = archive.save_with_stage("native-id", "Conflicting title", "13.0.5", &capture, None, None) else { panic!("conflicting metadata must fail"); };
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
            assert_eq!(error.to_string(), "capture identity mismatch");
            assert!(RECORDING_ROOT.ready(|| panic!("conflicting metadata must preserve root readiness")));

            fs::rename(&root, &displaced).unwrap();
            fs::write(&root, b"blocks directory access").unwrap();
            let result = archive.save_with_stage("another-id", "Another title", "13.0.5", &capture, None, None);
            assert!(result.is_err(), "the live save must fail against the replaced root");
            assert_eq!(fs::read(&root).unwrap(), b"blocks directory access");
            fs::remove_file(&root).unwrap();
            fs::rename(&displaced, &root).unwrap();

            assert!(RECORDING_ROOT.ready(&mut probe));
            assert!(RECORDING_ROOT.ready(&mut probe));
            assert_eq!(checks, 2, "the failed write must cause exactly one root recheck");
            assert!(archive.save_with_stage("another-id", "Another title", "13.0.5", &capture, None, None).unwrap().created);
            assert!(!archive.save_with_stage("native-id", "Native title", "13.0.5", &capture, None, None).unwrap().created);
        });
    }

    fn bytes_in(dir: &Path) -> BTreeMap<String, Vec<u8>> {
        fs::read_dir(dir).unwrap().map(|item| {
            let item = item.unwrap();
            (item.file_name().to_string_lossy().into_owned(), fs::read(item.path()).unwrap())
        }).collect()
    }

    /// A real saved bundle with an older plain file of the same id beside it. The folder that holds the captures
    /// cannot be changed, so the delete cannot start: every byte stays and the shared archive still loads.
    fn a_delete_that_cannot_start_changes_nothing_in_a_real_bundle() {
        let f = Fixture::new();
        let dir = f.publish(&session());
        let id = encode_file_id("native-id");
        let archive = CaptureArchive::new(&f.0);
        let twin = f.0.join(format!("{id}.tmrc"));
        fs::copy(dir.join(format!("{id}.tmrc")), &twin).unwrap();
        let (before, twin_before) = (bytes_in(&dir), fs::read(&twin).unwrap());
        assert!(before.len() >= 3, "the manifest, the timeline and the editor's file");
        let open = fs::metadata(&f.0).unwrap().permissions();
        let _restore = RestorePermissions(vec![f.0.path().to_path_buf()], open.clone());
        fs::set_permissions(&f.0, read_only(&open)).unwrap();
        let locked = fs::write(f.0.join("probe"), b"").is_err();
        let result = archive.delete(&id);
        fs::set_permissions(&f.0, open).unwrap();
        if !locked {
            return; // a process that may write anywhere, or a system whose read-only folders still take changes (Windows): nothing to show here
        }
        assert!(result.is_err());
        assert_eq!(bytes_in(&dir), before);
        assert_eq!(fs::read(&twin).unwrap(), twin_before);
        assert!(f.load().is_ok(), "the shared archive loads");
        assert_eq!(archive.list().unwrap().entries.len(), 1);
        assert!(archive.delete(&id).unwrap(), "the same delete then finishes");
        assert!(!dir.exists() && !twin.exists() && archive.list().unwrap().entries.is_empty());
    }

    /// The same bundle, whose own files cannot be removed. Either nothing changed, or the capture left the list in one
    /// step with its twin and what could not be removed is whole under a name the list ignores. Another delete's
    /// leftover is never touched.
    fn a_delete_is_all_or_nothing_for_a_real_bundle() {
        let f = Fixture::new();
        let dir = f.publish(&session());
        let id = encode_file_id("native-id");
        let archive = CaptureArchive::new(&f.0);
        let twin = f.0.join(format!("{id}.tmrc"));
        fs::copy(dir.join(format!("{id}.tmrc")), &twin).unwrap();
        let foreign = f.0.join(format!(".{id}.smd-0.del"));
        fs::create_dir(&foreign).unwrap();
        fs::write(foreign.join("keep"), b"kept").unwrap();
        let (before, twin_before) = (bytes_in(&dir), fs::read(&twin).unwrap());
        let moved = f.0.join(format!(".{id}.smd-1.del"));
        let open = fs::metadata(&dir).unwrap().permissions();
        let _restore = RestorePermissions(vec![dir.clone(), moved.clone()], open.clone());
        fs::set_permissions(&dir, read_only(&open)).unwrap();
        let locked = fs::write(dir.join("probe"), b"").is_err();
        let result = archive.delete(&id);
        for path in [&dir, &moved] {
            let _ = fs::set_permissions(path, open.clone());
        }
        if !locked {
            return; // a process that may write anywhere, or a system whose read-only folders still take changes (Windows): nothing to show here
        }
        assert!(result.is_err());
        let listed = archive.list().unwrap();
        assert!(listed.skipped.is_empty(), "never a broken row");
        if listed.entries.is_empty() {
            assert!(!dir.exists() && !twin.exists(), "gone from the list, and the twin with it");
            assert_eq!(bytes_in(&moved), before, "what could not be removed is whole, under a name the list ignores");
        } else {
            assert_eq!(bytes_in(&dir), before, "or nothing changed");
            assert_eq!(fs::read(&twin).unwrap(), twin_before, "the twin included");
            assert!(f.load().is_ok(), "and the shared archive loads");
        }
        assert_eq!(fs::read(foreign.join("keep")).unwrap(), b"kept", "another delete's leftover is not this one's");
    }

    /// The same bundle, whose plain file of the same id cannot go (a folder has its name). The bundle comes back under
    /// its own name: every byte as it was, the shared archive loads, it is listed once and nothing is left over.
    fn a_delete_that_cannot_remove_the_plain_file_puts_the_real_bundle_back() {
        let f = Fixture::new();
        let dir = f.publish(&session());
        let id = encode_file_id("native-id");
        let archive = CaptureArchive::new(&f.0);
        let before = bytes_in(&dir);
        fs::create_dir(f.0.join(format!("{id}.tmrc"))).unwrap();
        assert!(archive.delete(&id).is_err());
        assert_eq!(bytes_in(&dir), before);
        assert!(f.load().is_ok(), "the shared archive loads");
        let listed = archive.list().unwrap();
        assert!(listed.entries.len() == 1 && listed.skipped.is_empty());
        assert!(!f.0.join(format!(".{id}.smd-0.del")).exists(), "nothing is left under the other name");
    }

    /// tr-primary-2 14:51:40Z: a capture written for the Recordings list keeps each entry's fighter identity, from the
    /// live hook's events through the written archive to the editor cache the menu loads. One written without it has none.
    fn a_written_capture_keeps_each_entrys_fighter_identity() {
        use crate::engine::macros::handoff::{FixedReplayId, FixedReplayTitle, LiveArchive, LiveEvent, LiveTokens};
        let fighter = crate::model::move_names::FighterId { chara: 0xb2, specials: [0, 2, 1, 0] };
        let mut tokens = LiveTokens::new();
        let mut archive = LiveArchive::new();
        let key = tokens.start_record(0);
        archive.apply(1, LiveEvent::Start { key }, 0);
        archive.apply(2, LiveEvent::Sample { key, entry: 1, tick: 20, sample: frame([0.0; 4]), stage_word: 0 }, 0);
        archive.apply(3, LiveEvent::Fighter { key, entry: 1, fighter }, 0);
        archive.apply(4, LiveEvent::Sample { key, entry: 1, tick: 21, sample: frame([0.0; 4]), stage_word: 0 }, 0);
        archive.apply(5, LiveEvent::Finish { partial: false }, 0);
        archive.apply(6, LiveEvent::Bind { save: 11, key }, 0);
        let title = FixedReplayTitle::new(&"Native title".encode_utf16().collect::<Vec<_>>()).unwrap();
        let commit = archive.apply(7, LiveEvent::Commit { save: 11, id: FixedReplayId::new("native-id").unwrap(), title, miis: false }, 0).unwrap();
        assert_eq!(commit.session.tracks[0].fighter, Some(fighter));
        let written = Fixture::new();
        written.publish(&commit.session);
        let id = encode_file_id("native-id");
        assert_eq!(CaptureArchive::new(&written.0).load(&id).unwrap().session.tracks[0].fighter, Some(fighter));
        assert_eq!(written.load().unwrap().session.tracks[0].fighter, Some(fighter));
        let plain = Fixture::new();
        plain.publish(&session());
        assert_eq!(CaptureArchive::new(&plain.0).load(&id).unwrap().session.tracks[0].fighter, None);
        // Archives written before the key existed.
        let old = CaptureArchive::new(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/vault-recording-sides"));
        let entries = old.list().unwrap().entries;
        assert!(!entries.is_empty());
        for entry in entries {
            assert!(old.load(&entry.id).unwrap().session.tracks.iter().all(|track| track.fighter.is_none()));
        }
    }

    /// A capture written with its entry's fighter identity, deleted. A delete that cannot remove the plain file puts
    /// the bundle back with every byte, the identity still read from it; the delete that finishes leaves nothing listed.
    fn a_capture_with_its_fighter_identity_is_put_back_whole_and_deleted_whole() {
        let fighter = crate::model::move_names::FighterId { chara: 0xb2, specials: [0, 2, 1, 0] };
        let mut named = session();
        named.tracks[0].fighter = Some(fighter);
        let f = Fixture::new();
        let dir = f.publish(&named);
        let id = encode_file_id("native-id");
        let archive = CaptureArchive::new(&f.0);
        let before = bytes_in(&dir);
        let blocker = f.0.join(format!("{id}.tmrc"));
        fs::create_dir(&blocker).unwrap();
        assert!(archive.delete(&id).is_err());
        assert_eq!(bytes_in(&dir), before);
        assert_eq!(f.load().unwrap().session.tracks[0].fighter, Some(fighter), "the shared archive keeps the identity");
        assert!(!f.0.join(format!(".{id}.smd-0.del")).exists(), "nothing is left under the other name");
        fs::remove_dir(&blocker).unwrap();
        assert_eq!(archive.load(&id).unwrap().session.tracks[0].fighter, Some(fighter), "and so does the editor's file");
        assert!(archive.delete(&id).unwrap(), "the same delete then finishes");
        assert!(!dir.exists() && archive.list().unwrap().entries.is_empty());
    }

    /// P-TIMER: regular time, a stretch with no live play, then sudden death. The `.smd` keeps the true counters with
    /// one global Gap before the resumed frame; the cache and the canonical load both return the break, complete.
    fn a_sudden_death_break_round_trips_with_its_gap_and_true_counters() {
        let mut s = session();
        for _ in 0..2 { let f = s.tracks[0].frames[0]; s.tracks[0].frames.push(f); }
        s.breaks = vec![crate::engine::macros::CaptureBreak { index: 2, counter: 123 + 2 + 300 }];
        let fixture = Fixture::new();
        let dir = fixture.publish(&s);
        let timeline = fs::read_to_string(dir.join(TIMELINE_FILE)).unwrap();
        assert_eq!(timeline.matches("\"gap\"").count() + timeline.matches("\"Gap\"").count(), 1, "one gap event");
        let loaded = fixture.load().unwrap();
        assert!(!loaded.session.truncated);
        assert_eq!(loaded.session.breaks, vec![2]);
        assert_eq!(loaded.session.tracks[0].frames.len(), 4);
        let cache = CaptureArchive::new(&dir).load(&encode_file_id("native-id")).unwrap();
        assert_eq!(cache.session.breaks, vec![2]);
        // A break that does not jump, or sits outside the frames, is refused before publication.
        for b in [crate::engine::macros::CaptureBreak { index: 2, counter: 125 },
                  crate::engine::macros::CaptureBreak { index: 4, counter: 999 },
                  crate::engine::macros::CaptureBreak { index: 0, counter: 999 }] {
            let mut bad_break = s.clone();
            bad_break.breaks = vec![b];
            assert!(Fixture::new().archive().save_with_outcome("native-id", "Native title", "13.0.5", &bad_break).is_err(), "{b:?}");
        }
    }

    fn replay_miis_publish_with_the_canonical_timeline_and_cache() {
        let mut raw = vec![0; 106];
        raw[..4].copy_from_slice(&[1, 1, 1, 72]);
        raw[20] = 0x5a;
        raw[102] = 1;
        for miis in [ReplayMiis::from_bytes(&[1, 0]).unwrap(), ReplayMiis::from_bytes(&raw).unwrap()] {
            let f = Fixture::new();
            let mut s = session();
            for frame in &mut s.tracks[0].frames { frame.start.fighter_kind = 72; }
            let saved = f.archive().save_with_miis("native-id", "Native title", "13.0.5", &s, Some(&miis)).unwrap();
            assert!(saved.created);
            let dir = f.0.join(format!("{}.smd", saved.id));
            let canonical = f.load().unwrap();
            let cache = CaptureArchive::new(&dir).load(&saved.id).unwrap();
            assert_eq!(canonical.miis.as_ref(), Some(&miis));
            assert_eq!(cache.miis, canonical.miis);
            assert!(same_projection(&canonical.session, &cache.session));
            let capture = Capture::load(&dir).unwrap();
            let EventBody::Raw(event) = &capture.events[1].body else { panic!("missing Mii metadata") };
            assert_eq!(event.raw.encoding, MII_REPLAY);
            assert_eq!(event.raw.bytes().unwrap(), miis.to_bytes());
            assert_eq!(event.source_offset, None);
            let files = [MANIFEST_FILE.to_owned(), TIMELINE_FILE.to_owned(), format!("{}.tmrc", saved.id)];
            let before: Vec<_> = files.iter().map(|p| fs::read(dir.join(p)).unwrap()).collect();
            assert!(!f.archive().save_with_miis("native-id", "Native title", "13.0.5", &s, Some(&miis)).unwrap().created);
            assert!(f.archive().save_with_outcome("native-id", "Native title", "13.0.5", &s).is_err());
            for (file, bytes) in files.iter().zip(before) { assert_eq!(fs::read(dir.join(file)).unwrap(), bytes); }
        }
    }

    fn partial_capture_and_identity_transitions_survive_one_pass() {
        let f = Fixture::new(); let mut s = session();
        s.truncated = true;
        s.tracks[0].frames[1].start.fighter_kind = 19;
        let mut replacement = s.tracks[0].frames[1]; replacement.body = 92;
        replacement.start.fighter_kind = 20; replacement.start.costume = 3;
        s.tracks[0].frames.push(replacement);
        // Original roster order is retained while samples interleave by entry.
        s.tracks.insert(0, LiveTrack { fighter: None, entry: 7, frames: vec![frame([0.0;4])] });
        let dir = f.publish(&s); let capture = Capture::load(&dir).unwrap();
        assert!(matches!(capture.completeness, Completeness::DeclaredTruncated { .. }));
        assert!(validate_capture(&capture).iter().all(|i| !i.is_error()));
        assert_eq!(capture.manifest.actors.len(),3);
        assert_eq!(capture.manifest.actors.iter().map(|a| a.form_changes).sum::<u32>(),1);
        assert!(capture.events.iter().all(|e| !matches!(e.body, EventBody::Boundary(BoundaryKind::MatchEnd))));
        let loaded = f.load().unwrap(); assert!(loaded.session.truncated);
        assert_eq!(loaded.session.tracks.iter().map(|t| t.entry).collect::<Vec<_>>(),[7,1]);
        let t = &loaded.session.tracks[1];
        assert_eq!(t.frames.iter().map(|f| (f.start.fighter_kind,f.start.costume)).collect::<Vec<_>>(),[(18,2),(19,2),(20,3)]);
        assert!(t.export(&t.window().unwrap(),"mixed","13.0.5",&[14]).is_err());
    }

    fn pose_session() -> LiveSession {
        use crate::engine::macros::{PackedPose, Pose};
        let mut s = session();
        s.truncated = true;
        s.tracks[0].frames[1].start.fighter_kind = 19;
        let mut replacement = s.tracks[0].frames[1];
        replacement.body = 92;
        replacement.start.fighter_kind = 20;
        replacement.start.costume = 3;
        s.tracks[0].frames.push(replacement);
        s.tracks.insert(0, LiveTrack { fighter: None, entry: 7, frames: vec![frame([0.0; 4])] });
        for track in &mut s.tracks {
            for (index, frame) in track.frames.iter_mut().enumerate() {
                frame.pose = PackedPose::pack(Pose { motion: 100 + track.entry as u64 * 10 + index as u64,
                    frame: index as f32 + 0.5 });
            }
        }
        s
    }

    fn assert_poses(expected: &LiveSession, actual: &ReplaySession) {
        assert_eq!(actual.tracks.len(), expected.tracks.len());
        for track in &expected.tracks {
            let found = actual.tracks.iter().find(|actual| actual.entry == track.entry).unwrap();
            assert_eq!(found.frames.len(), track.frames.len());
            for (expected, actual) in track.frames.iter().zip(&found.frames) {
                assert_eq!(actual.pose, expected.pose, "entry {}", track.entry);
            }
        }
    }

    fn a_published_bundle_keeps_each_pose_in_its_cache_and_none_in_the_timeline() {
        let f = Fixture::new();
        let s = pose_session();
        let dir = f.publish(&s);
        let id = encode_file_id("native-id");
        let manifest = archive::read_manifest(&dir).unwrap();
        assert_eq!(manifest.capture, header(&id, "Native title", "13.0.5", &[7, 1]));
        let timeline = fs::read_to_string(dir.join(TIMELINE_FILE)).unwrap();
        assert_eq!(timeline.matches("\"animation\"").count(), 4);
        assert_eq!(timeline.matches("\"animation\":\"unsupported\"").count(), 4);
        let cache = CaptureArchive::new(&dir).load(&id).unwrap();
        assert_poses(&s, &cache.session);
    }

    fn the_canonical_load_returns_the_caches_poses() {
        let f = Fixture::new();
        let s = pose_session();
        let dir = f.publish(&s);
        let canonical = f.load().unwrap();
        assert_poses(&s, &canonical.session);
        let cache = CaptureArchive::new(&dir).load(&encode_file_id("native-id")).unwrap();
        for (track, cached) in canonical.session.tracks.iter().zip(&cache.session.tracks) {
            assert_eq!(track.entry, cached.entry);
            assert_eq!(track.frames.iter().map(|f| f.pose).collect::<Vec<_>>(),
                cached.frames.iter().map(|f| f.pose).collect::<Vec<_>>());
        }
    }

    /// rc.9: this module's cases in one table. Each case runs on its own thread, as the test harness ran it.
    #[test]
    fn case_table() {
        crate::test_table::run(&[
            ("a_published_bundle_keeps_each_pose_in_its_cache_and_none_in_the_timeline", a_published_bundle_keeps_each_pose_in_its_cache_and_none_in_the_timeline as fn()),
            ("the_canonical_load_returns_the_caches_poses", the_canonical_load_returns_the_caches_poses as fn()),
            ("a_sudden_death_break_round_trips_with_its_gap_and_true_counters", a_sudden_death_break_round_trips_with_its_gap_and_true_counters as fn()),
            ("a_delete_that_cannot_start_changes_nothing_in_a_real_bundle", a_delete_that_cannot_start_changes_nothing_in_a_real_bundle as fn()),
            ("a_delete_is_all_or_nothing_for_a_real_bundle", a_delete_is_all_or_nothing_for_a_real_bundle as fn()),
            ("a_delete_that_cannot_remove_the_plain_file_puts_the_real_bundle_back", a_delete_that_cannot_remove_the_plain_file_puts_the_real_bundle_back as fn()),
            ("a_written_capture_keeps_each_entrys_fighter_identity", a_written_capture_keeps_each_entrys_fighter_identity as fn()),
            ("a_capture_with_its_fighter_identity_is_put_back_whole_and_deleted_whole", a_capture_with_its_fighter_identity_is_put_back_whole_and_deleted_whole as fn()),
            ("replay_miis_publish_with_the_canonical_timeline_and_cache", replay_miis_publish_with_the_canonical_timeline_and_cache as fn()),
            ("replay_save_rechecks_a_failed_root_but_keeps_readiness_for_invalid_data", replay_save_rechecks_a_failed_root_but_keeps_readiness_for_invalid_data as fn()),
            ("partial_capture_and_identity_transitions_survive_one_pass", partial_capture_and_identity_transitions_survive_one_pass as fn()),
        ]);
    }
    }
}
