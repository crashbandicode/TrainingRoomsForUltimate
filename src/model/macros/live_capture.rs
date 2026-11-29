//! Bounded observations associated with native replay records, not the latest match.
//! The adapter supplies verified record/reset events and native serializer counts.
//! This module neither recognizes game modes nor decides whether a save succeeded.

use std::collections::VecDeque;
use std::sync::Arc;

use {crate::engine::macros::LiveFrame, crate::engine::macros::LiveSession, crate::engine::macros::LiveTrack, crate::engine::macros::MAX_FRAMES};

/// An incarnation changes even when the game resets/reuses the same native index.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeRecordKey {
    pub generation: u64,
    pub index: u32,
}

/// Includes the active record. Older evicted records are unavailable, never rebound
/// to the newest capture. At most 4 * 8 * MAX_FRAMES samples are retained internally.
pub const MAX_RETAINED_CAPTURES: usize = 4;
const ENTRIES: usize = 8;
/// The frames a track's storage grows by: a tenth of the limit, a minute of play.
const GROWTH: usize = MAX_FRAMES / 10;

/// First worker transition only. Flags: gap=1, invalid sample=2, late start=4.
#[cfg(any(feature = "diag", test))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FirstSeal {
    pub key: NativeRecordKey,
    pub reason: SealReason,
    pub flags: u8,
    pub entry: Option<i32>,
    /// Entry length, or total retained samples for a record-wide partial finish.
    pub frames: u32,
    pub first: Option<u32>,
    pub last: Option<u32>,
    pub next: Option<u32>,
}
#[cfg(any(feature = "diag", test))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SealReason { Sample, Reservation, Limit, Explicit, PartialFinish }
#[cfg(any(feature = "diag", test))]
impl std::fmt::Display for FirstSeal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let reason = match self.reason {
            SealReason::Sample => "sample", SealReason::Reservation => "reservation",
            SealReason::Limit => "limit", SealReason::Explicit => "explicit",
            SealReason::PartialFinish => "partial_finish",
        };
        write!(f, "record={}:{} reason={} flags={} entry={:?} frames={} first={:?} last={:?} next={:?}",
            self.key.generation, self.key.index, reason, self.flags, self.entry,
            self.frames, self.first, self.last, self.next)
    }
}

struct LiveRecord {
    session: LiveSession,
    last_tick: [Option<u32>; ENTRIES],
    sealed: [bool; ENTRIES],
}

struct Record {
    key: NativeRecordKey,
    live: Option<LiveRecord>,
    saved: Option<Arc<LiveSession>>,
    stage_key: Option<crate::model::edge_juggle::saved::StageKey>,
}

pub struct LiveCapturePool {
    generation: u64,
    active: Option<NativeRecordKey>,
    records: VecDeque<Record>,
    #[cfg(any(feature = "diag", test))]
    first_seal: Option<FirstSeal>,
}

impl Default for LiveCapturePool {
    fn default() -> Self { Self::new() }
}

impl LiveCapturePool {
    pub const fn new() -> Self {
        Self { generation: 0, active: None, records: VecDeque::new(),
            #[cfg(any(feature = "diag", test))]
            first_seal: None,
        }
    }

    /// Drop only pool ownership. A save already bound to an Arc remains valid.
    pub fn clear(&mut self) {
        self.active = None;
        self.records.clear();
        #[cfg(any(feature = "diag", test))]
        { self.first_seal = None; }
    }

    pub fn start_record(&mut self, index: u32) -> NativeRecordKey {
        #[cfg(any(feature = "diag", test))]
        { self.first_seal = None; }
        self.finish_record();
        self.records.retain(|record| record.key.index != index);
        while self.records.len() >= MAX_RETAINED_CAPTURES {
            self.records.pop_front();
        }
        self.generation += 1;
        let key = NativeRecordKey { generation: self.generation, index };
        self.records.push_back(Record {
            key,
            live: Some(LiveRecord {
                session: LiveSession { tracks: Vec::with_capacity(ENTRIES),
                    truncated: false, first_counter: None, breaks: Vec::new() },
                last_tick: [None; ENTRIES],
                sealed: [false; ENTRIES],
            }),
            saved: None,
            stage_key: None,
        });
        self.active = Some(key);
        key
    }

    /// Worker handoff: preserve the game owner's monotonic incarnation even
    /// after a dropped event retired a prior timeline.
    pub fn start_record_owned(&mut self, key: NativeRecordKey) -> bool {
        if key.generation <= self.generation { return false; }
        self.generation = key.generation - 1;
        self.start_record(key.index);
        true
    }

    #[cfg(test)]
    pub fn active_key(&self) -> Option<NativeRecordKey> { self.active }

    /// Existing worker consumes this after applying the event, before releasing its lock.
    /// Formatting happens only after that lock is released.
    #[cfg(any(feature = "diag", test))]
    pub fn take_first_seal(&mut self) -> Option<FirstSeal> { self.first_seal.take() }

    /// A native prefix reset replaces a slot without changing its numeric index.
    /// Previously bound immutable snapshots remain owned by their save operation.
    pub fn invalidate_record(&mut self, index: u32) {
        #[cfg(any(feature = "diag", test))]
        if self.first_seal.is_some_and(|note| note.key.index == index) { self.first_seal = None; }
        if self.active.is_some_and(|key| key.index == index) { self.active = None; }
        self.records.retain(|record| record.key.index != index);
    }

    #[cfg(test)]
    pub fn key_for_index(&self, index: u32) -> Option<NativeRecordKey> {
        self.records.iter().find(|record| record.key.index == index).map(|record| record.key)
    }

    /// Skip redundant native getters for a repeated callback. A different count
    /// still reaches push(), which detects and seals gaps/backwards movement.
    #[cfg(test)]
    pub fn wants_sample(&self, key: NativeRecordKey, entry: i32, tick: u32) -> bool {
        if self.active != Some(key) || !(0..ENTRIES as i32).contains(&entry) { return false; }
        self.records.back().and_then(|record| record.live.as_ref()).is_some_and(|live| {
            !live.sealed[entry as usize] && live.last_tick[entry as usize] != Some(tick)
        })
    }

    /// Reject one fighter's discontinuous sample without ending other tracks.
    /// A stale key cannot seal an entry in a newer native-record incarnation.
    pub fn seal_entry(&mut self, key: NativeRecordKey, entry: i32) {
        if self.active != Some(key) || !(0..ENTRIES as i32).contains(&entry) { return; }
        if let Some(live) = self.records.back_mut().and_then(|record| record.live.as_mut()) {
            #[cfg(any(feature = "diag", test))]
            observe_seal(&mut self.first_seal, live, key, SealReason::Explicit, 0, Some(entry), None);
            live.sealed[entry as usize] = true;
            live.session.truncated = true;
        }
    }

    pub fn push(&mut self, key: NativeRecordKey, entry: i32, tick: u32,
                sample: LiveFrame) -> bool {
        if self.active != Some(key) || !(0..ENTRIES as i32).contains(&entry) { return false; }
        let Some(live) = self.records.back_mut().and_then(|record| record.live.as_mut()) else {
            return false;
        };
        let slot = entry as usize;
        if live.sealed[slot] || live.last_tick[slot] == Some(tick) { return false; }
        let gap = match live.last_tick[slot] {
            Some(last) => last.checked_add(1) != Some(tick)
                && !(sample.is_valid() && resumes_after_break(live, slot, last, tick)),
            // The editor carries crop indexes across fighters. A late-starting
            // track must not silently shift the selected match time.
            None => live.session.first_counter.is_some_and(|first| first != tick),
        };
        if gap || !sample.is_valid() {
            #[cfg(any(feature = "diag", test))]
            observe_seal(&mut self.first_seal, live, key, SealReason::Sample,
                u8::from(gap) | (u8::from(!sample.is_valid()) << 1)
                    | (u8::from(gap && live.last_tick[slot].is_none()) << 2),
                Some(entry), Some(tick));
            live.sealed[slot] = true;
            live.session.truncated = true;
            return false;
        }
        let track_index = match live.session.tracks.iter().position(|track| track.entry == entry) {
            Some(index) => index,
            None => {
                live.session.tracks.push(LiveTrack { fighter: None, entry, frames: Vec::new() });
                live.session.tracks.len() - 1
            }
        };
        // A full track takes one more step of storage here, on the worker, up to the limit: it holds what it
        // recorded, never the ten minutes from its first sample.
        let frames = &mut live.session.tracks[track_index].frames;
        let limit = frames.len() == MAX_FRAMES;
        if limit || frames.len() == frames.capacity() && frames.try_reserve_exact(GROWTH.min(MAX_FRAMES - frames.len())).is_err() {
            // A fighter whose first step failed leaves no empty track.
            if frames.is_empty() { live.session.tracks.pop(); }
            #[cfg(any(feature = "diag", test))]
            observe_seal(&mut self.first_seal, live, key,
                if limit { SealReason::Limit } else { SealReason::Reservation }, 0, Some(entry), Some(tick));
            live.sealed[slot] = true;
            live.session.truncated = true;
            return false;
        }
        frames.push(sample);
        live.session.first_counter.get_or_insert(tick);
        live.last_tick[slot] = Some(tick);
        true
    }

    /// The identity of an entry's fighter, read once by the hook after the entry's first sample.
    pub fn name_entry(&mut self, key: NativeRecordKey, entry: i32, fighter: crate::model::move_names::FighterId) {
        if self.active != Some(key) { return; }
        let Some(live) = self.records.back_mut().and_then(|record| record.live.as_mut()) else { return };
        if let Some(track) = live.session.tracks.iter_mut().find(|track| track.entry == entry) { track.fighter = Some(fighter); }
    }

    pub fn finish_record(&mut self) {
        let Some(key) = self.active.take() else { return };
        if let Some(record) = self.records.iter_mut().find(|record| record.key == key) {
            record.saved = record.live.take().filter(|live| !live.session.tracks.is_empty())
                .map(|mut live| {
                    for track in &mut live.session.tracks { track.frames.shrink_to_fit(); }
                    Arc::new(live.session)
                });
        }
        self.records.retain(|record| record.live.is_some() || record.saved.is_some());
    }

    /// Preserve a valid prefix when the native record itself becomes discontinuous.
    pub fn finish_partial(&mut self) {
        if let Some(_key) = self.active {
            if let Some(live) = self.records.back_mut().and_then(|record| record.live.as_mut()) {
                #[cfg(any(feature = "diag", test))]
                observe_seal(&mut self.first_seal, live, _key, SealReason::PartialFinish, 0, None, None);
                live.session.truncated = true;
            }
        }
        self.finish_record();
    }

    /// Called at the native indexed-copy boundary, separately from save success.
    /// The caller bounds outstanding saves; clones share immutable frame storage.
    pub fn snapshot(&mut self, key: NativeRecordKey) -> Option<Arc<LiveSession>> {
        if self.active == Some(key) { self.finish_record(); }
        self.records.iter().find(|record| record.key == key)?.saved.clone()
    }

    pub fn note_stage(&mut self, key: NativeRecordKey, stage_key: Option<crate::model::edge_juggle::saved::StageKey>) {
        if let Some(record) = self.records.iter_mut().find(|record| record.key == key) {
            if record.stage_key.is_none() { record.stage_key = stage_key; }
        }
    }

    pub fn stage_key(&self, key: NativeRecordKey) -> Option<crate::model::edge_juggle::saved::StageKey> {
        self.records.iter().find(|record| record.key == key).and_then(|record| record.stage_key)
    }
}

/// A forward jump from `last` to `tick` is a phase break, not a discontinuity, when the
/// whole record went without live play in between: no admitted fighter was sampled at
/// any counter inside the gap (the TIME! to sudden-death transition, a pause), and this
/// fighter's track ends exactly where the timeline does. The first fighter to resume
/// records the break; the others must resume at the same counter and frame index.
/// Time is never compressed: the break keeps every later frame's true counter.
fn resumes_after_break(live: &mut LiveRecord, slot: usize, last: u32, tick: u32) -> bool {
    if tick <= last { return false; }
    let Some(len) = live.session.tracks.iter().find(|t| t.entry == slot as i32)
        .map(|t| t.frames.len() as u32) else { return false };
    if let Some(b) = live.session.breaks.last() {
        if b.counter == tick { return b.index == len; }
        if b.counter > last { return false; }
    }
    // Every admitted, unsealed fighter stopped at the same counter, and there are at least two:
    // a lone track cannot tell a stretch without play from its own dropped callbacks.
    let mut stopped_together = 0;
    for track in &live.session.tracks {
        let other = track.entry as usize;
        if live.sealed[other] { continue; }
        if live.last_tick[other] != Some(last) { return false; }
        stopped_together += 1;
    }
    let longest = live.session.tracks.iter().map(|t| t.frames.len() as u32).max().unwrap_or(0);
    if stopped_together < 2 || len != longest || live.session.breaks.len() >= crate::engine::macros::MAX_BREAKS
        || live.session.breaks.try_reserve(1).is_err() {
        return false;
    }
    live.session.breaks.push(crate::engine::macros::CaptureBreak { index: len, counter: tick });
    true
}

/// Pure worker facts, shared by every actual sealing branch. No native reads or allocation.
#[cfg(any(feature = "diag", test))]
fn observe_seal(out: &mut Option<FirstSeal>, live: &LiveRecord, key: NativeRecordKey,
                reason: SealReason, flags: u8, entry: Option<i32>, next: Option<u32>) {
    if live.session.truncated { return; }
    let frames = live.session.tracks.iter().filter(|t| entry.is_none_or(|e| e == t.entry))
        .map(|t| t.frames.len() as u32).sum();
    *out = Some(FirstSeal { key, reason, flags, entry, frames, first: live.session.first_counter,
        last: entry.and_then(|e| live.last_tick[e as usize]), next });
}

#[cfg(test)]
#[path = "worker_first_seal_tests.rs"]
mod worker_first_seal_tests;

#[cfg(test)]
mod tests {
    lib_unit_tests! {
    use super::*;
    use {crate::engine::macros::LiveInput, crate::engine::macros::StartState};

    fn sample(buttons: u32) -> LiveFrame {
        LiveFrame { pose: crate::engine::macros::PackedPose::NONE, input: LiveInput { buttons, ..LiveInput::default() },
            start: StartState::neutral(8, 0, 1.0), x: 0.0, y: 0.0,
            position_z: 0.0, speed_z: 0.0, body: 1 }
    }

    fn a_live_sample_keeps_its_pose_through_the_pool() {
        let mut pool = LiveCapturePool::new();
        let key = pool.start_record(0);
        let pose = crate::engine::macros::PackedPose([0x3456_789a, 0x000c_8012]);
        let mut frame = sample(7);
        frame.pose = pose;
        assert!(pool.push(key, 1, 0, frame));
        assert_eq!(pool.snapshot(key).unwrap().tracks[0].frames[0].pose, pose);
    }

    fn duplicates_do_not_advance_and_gaps_never_compress_time() {
        for bad_tick in [9, 6] {
            let mut pool = LiveCapturePool::new();
            let key = pool.start_record(0);
            assert!(pool.push(key, 0, 7, sample(1)));
            assert!(!pool.wants_sample(key, 0, 7));
            assert!(!pool.push(key, 0, 7, sample(99)));
            assert!(pool.wants_sample(key, 0, bad_tick));
            assert!(!pool.push(key, 0, bad_tick, sample(2)));
            assert!(!pool.push(key, 0, 8, sample(3)));
            assert!(pool.push(key, 1, 7, sample(4)));
            assert!(pool.push(key, 1, 8, sample(5)));
            let saved = pool.snapshot(key).unwrap();
            assert!(saved.truncated);
            assert_eq!(saved.tracks[0].frames.len(), 1);
            assert_eq!(saved.tracks[1].frames.len(), 2);
        }
    }

    fn frame_limit_stops_one_track_without_stopping_other_fighters() {
        let mut pool = LiveCapturePool::new();
        let key = pool.start_record(0);
        assert!(pool.push(key, 1, 0, sample(41)));
        for tick in 0..MAX_FRAMES as u32 {
            assert!(pool.push(key, 0, tick, sample(tick)));
        }
        assert!(!pool.push(key, 0, MAX_FRAMES as u32, sample(99)));
        assert!(pool.push(key, 1, 1, sample(42)));
        let saved = pool.snapshot(key).unwrap();
        assert!(saved.truncated);
        assert_eq!(saved.tracks[1].frames.len(), MAX_FRAMES);
        assert_eq!(saved.tracks[0].frames.len(), 2);
    }

    fn a_fighter_resuming_elsewhere_or_backwards_seals_and_breaks_are_bounded() {
        let mut pool = LiveCapturePool::new();
        let key = pool.start_record(0);
        for tick in 0..4 {
            for entry in 0..2 { assert!(pool.push(key, entry, tick, sample(tick))); }
        }
        assert!(pool.push(key, 0, 20, sample(20)));
        assert!(!pool.push(key, 1, 21, sample(21)), "not the break's counter");
        assert!(!pool.push(key, 0, 19, sample(19)), "backwards");
        let saved = pool.snapshot(key).unwrap();
        assert!(saved.truncated);
        assert_eq!(saved.breaks.len(), 1);

        let mut pool = LiveCapturePool::new();
        let key = pool.start_record(1);
        let mut tick = 0;
        for _ in 0..=crate::engine::macros::MAX_BREAKS {
            for entry in 0..2 { assert!(pool.push(key, entry, tick, sample(tick))); }
            tick += 5;
        }
        assert!(!pool.push(key, 0, tick, sample(tick)), "one break more than MAX_BREAKS seals");
        let saved = pool.snapshot(key).unwrap();
        assert!(saved.truncated);
        assert_eq!(saved.breaks.len(), crate::engine::macros::MAX_BREAKS);
    }

    /// replay-mem, 2026-11-27: a fighter's first sample reserved all 36,000 frames, 2,736,000 B a fighter and record.
    fn a_tracks_storage_grows_with_its_frames_and_the_limit_is_no_reservation() {
        let minute = 60 * 60;
        assert_eq!(std::mem::size_of::<LiveFrame>() * MAX_FRAMES, 2_736_000);
        let held = |pool: &LiveCapturePool| {
            pool.records.back().unwrap().live.as_ref().unwrap().session.tracks[0].frames.capacity()
        };
        let mut pool = LiveCapturePool::new();
        let key = pool.start_record(0);
        assert!(pool.push(key, 0, 0, sample(0)));
        assert!(held(&pool) <= minute, "the first sample reserved {} frames", held(&pool));
        for tick in 1..MAX_FRAMES as u32 {
            assert!(pool.push(key, 0, tick, sample(tick)));
            let (recorded, held) = (tick as usize + 1, held(&pool));
            assert!(held < recorded + minute && held <= MAX_FRAMES, "{held} frames held for {recorded} recorded");
        }
        assert_eq!(held(&pool), MAX_FRAMES, "a full track holds the limit exactly");
        assert!(!pool.push(key, 0, MAX_FRAMES as u32, sample(9)), "and the limit is still the limit");
        let saved = pool.snapshot(key).unwrap();
        assert!(saved.truncated);
        assert_eq!((saved.tracks[0].frames.len(), saved.tracks[0].frames.capacity()), (MAX_FRAMES, MAX_FRAMES));
        assert!(saved.tracks[0].frames.iter().enumerate().all(|(at, frame)| frame.input.buttons == at as u32));
        // A short record keeps what it recorded and no more.
        let key = pool.start_record(1);
        for tick in 0..100 {
            assert!(pool.push(key, 0, tick, sample(tick)) && pool.push(key, 1, tick, sample(tick + 7)));
        }
        let short = pool.snapshot(key).unwrap();
        assert!(!short.truncated);
        for (track, first) in short.tracks.iter().zip([0, 7]) {
            assert_eq!((track.frames.len(), track.frames.capacity(), track.frames[0].input.buttons), (100, 100, first));
        }
    }

    /// The storage grows where it was reserved before: on the menu worker. The capture hooks hold tokens and post events.
    fn the_capture_hooks_only_post_and_the_worker_alone_holds_the_frames() {
        let runtime = include_str!("../../runtime/macros/live_replay.rs");
        assert!(runtime.contains("struct HookPool { tokens: LiveTokens }"), "the hooks' pool holds no frames");
        let hook = runtime.split_once("    fn push(&mut self, key: NativeRecordKey, entry: i32, tick: u32, sample: LiveFrame) -> bool {")
            .unwrap().1.split_once("\n    }").unwrap().0;
        assert!(hook.contains("post(LiveEvent::Sample { key, entry, tick, sample, stage_word:"), "a sample is posted");
        let worker = runtime.split_once("pub fn worker_events() {").unwrap().1.split_once("\n}\n").unwrap().0;
        assert_eq!((runtime.matches("ARCHIVE.lock()").count(), worker.matches("ARCHIVE.lock()").count()), (2, 2),
            "only the worker opens the archive");
        assert_eq!(include_str!("handoff.rs").matches("self.pool.push(key, entry, tick, sample)").count(), 1,
            "and the archive is where a sample reaches the pool");
    }

    /// rc.9: this module's cases in one table. Each case runs on its own thread, as the test harness ran it.
    #[test]
    fn case_table() {
        crate::test_table::run(&[
            ("the_capture_hooks_only_post_and_the_worker_alone_holds_the_frames", the_capture_hooks_only_post_and_the_worker_alone_holds_the_frames as fn()),
            ("a_tracks_storage_grows_with_its_frames_and_the_limit_is_no_reservation", a_tracks_storage_grows_with_its_frames_and_the_limit_is_no_reservation as fn()),
            ("a_live_sample_keeps_its_pose_through_the_pool", a_live_sample_keeps_its_pose_through_the_pool as fn()),
            ("duplicates_do_not_advance_and_gaps_never_compress_time", duplicates_do_not_advance_and_gaps_never_compress_time as fn()),
            ("frame_limit_stops_one_track_without_stopping_other_fighters", frame_limit_stops_one_track_without_stopping_other_fighters as fn()),
            ("a_fighter_resuming_elsewhere_or_backwards_seals_and_breaks_are_bounded", a_fighter_resuming_elsewhere_or_backwards_seals_and_breaks_are_bounded as fn()),
        ]);
    }
    }
}
