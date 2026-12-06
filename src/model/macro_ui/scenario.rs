//! Scenario marks from recorded bodies and copied stage geometry.
use std::fmt::Write as _;

use crate::engine::macros::{ReplayFrame, ReplaySession};
use crate::model::cpu::ids::UNRESOLVED;
use crate::model::edge_juggle::{saved::StageKey, trap::HANG_OUT};
use crate::model::stage_geometry::{classify, floor_run, nearest_ledge, Copied, Met, Place, Point, Probe, Unread, SLACK};

/// Which drill a mark becomes. The discriminants are the cache file's numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind { OffStage = 0, Juggle = 1, LedgeTrap = 2 }

/// The resolved game numbers used by the detectors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ids {
    pub ground: i32,
    pub air: i32,
    pub cliff: i32,
    pub damage: i32,
    pub damage_fall: i32,
    pub falls: [i32; 3],
    pub kos: [i32; 3],
}

/// One fighter on one frame, as the capture keeps it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body { pub at: Point, pub situation: i32, pub status: i32 }
impl Body {
    pub fn of(frame: &ReplayFrame) -> Self {
        Self { at: [frame.x, frame.y], situation: frame.start.situation, status: frame.start.status }
    }
}

/// Copied stage lines, blast lines and the camera's top.
pub struct Stage<'a> { pub lines: &'a [Met], pub blast: [f32; 4], pub camera_top: f32 }

/// A run of qualifying frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark { pub kind: Kind, pub start: u32, pub len: u32 }

/// Juggle's height is a design guess to tune on captures.
pub const JUGGLE_HEIGHT: f32 = 20.0;
/// Juggle's sideways reach is a design guess to tune on captures.
pub const JUGGLE_REACH: f32 = 40.0;
/// A hanging fighter is this near its ledge at most: only a guard against a nonsense frame;
/// which ledge is decided by the nearest open-air ledge being an end of P's floor run.
/// Measured hang offsets on Battlefield: Hero 19.2, Mii Gunner 12.8, Mario 10.8,
/// Kirby 10.7 (12.7 while catching), Pikachu 10.1.
pub const HANG_BOUND: f32 = 4.0 * HANG_OUT;
/// The design's minimum run length.
pub const MIN_RUN: u32 = 12;
/// The design's maximum bridged gap.
pub const BRIDGE: u32 = 6;
/// The design's maximum marks per role set.
pub const MAX_MARKS: usize = 256;
/// The design's number of marks shown.
pub const SHOWN: usize = 16;
/// The detector version in the cache key.
pub const VERSION: u32 = 2;
/// The design's floor-fit sampling interval.
pub const FIT_STEP: u32 = 30;
/// The design's floor-fit numerator.
pub const FIT_NUM: u32 = 9;
/// The design's floor-fit denominator.
pub const FIT_DEN: u32 = 10;

pub fn pack_stage(key: StageKey) -> u64 {
    (key.0 as u32 as u64) | ((key.1 as u64) << 32) | (1u64 << 63)
}

pub fn unpack_stage(word: u64) -> Option<StageKey> {
    (word & (1u64 << 63) != 0).then_some((word as u32 as i32, ((word >> 32) as u32) & 0x7fff_ffff))
}

fn is(value: i32, id: i32) -> bool { id != UNRESOLVED && value == id }

fn not_ko(status: i32, ids: &Ids) -> bool {
    status != UNRESOLVED && ids.kos.iter().all(|&id| id != UNRESOLVED && status != id)
}

fn juggle_status(status: i32, ids: &Ids) -> bool {
    status != UNRESOLVED && ((ids.damage != UNRESOLVED && ids.damage_fall != UNRESOLVED
        && (ids.damage..ids.damage_fall).contains(&status))
        || is(status, ids.damage_fall) || ids.falls.iter().any(|&id| is(status, id)))
}

fn near_ledge(stage: &mut impl Probe, blast: [f32; 4], p: Body, o: Body, reach: bool) -> Result<bool, Unread> {
    let Some(run) = floor_run(stage, blast, p.at)? else { return Ok(false) };
    let ledge = if reach {
        let Some(hanging) = nearest_ledge(stage, blast, o.at)? else { return Ok(false) };
        if !run.ledges.contains(&Some(hanging))
            || (hanging.at[0] - o.at[0]).hypot(hanging.at[1] - o.at[1]) > HANG_BOUND
        {
            return Ok(false);
        }
        hanging
    } else {
        let side = usize::from(o.at[0] >= p.at[0]);
        let Some(ledge) = run.ledges[side] else { return Ok(false) };
        ledge
    };
    Ok((p.at[0] - ledge.at[0]).abs() <= (run.ends[1][0] - run.ends[0][0]) / 2.0)
}

fn qualifies_in(ids: &Ids, probe: &mut impl Probe, blast: [f32; 4], camera_top: f32,
    p: Body, o: Body) -> Result<Option<Kind>, Unread>
{
    if !p.at.into_iter().chain(o.at).all(f32::is_finite) { return Ok(None); }
    if is(o.situation, ids.cliff) && is(p.situation, ids.ground)
        && near_ledge(probe, blast, p, o, true)?
    {
        return Ok(Some(Kind::LedgeTrap));
    }
    if is(o.situation, ids.air) && not_ko(o.status, ids) && is(p.situation, ids.ground)
        && matches!(classify(probe, blast, o.at)?, Place::Open | Place::Under)
        && near_ledge(probe, blast, p, o, false)?
    {
        return Ok(Some(Kind::OffStage));
    }
    if is(o.situation, ids.air) && juggle_status(o.status, ids) && not_ko(p.status, ids)
        && p.at[1] < o.at[1] && (p.at[0] - o.at[0]).abs() <= JUGGLE_REACH
        && o.at[1] < camera_top && classify(probe, blast, o.at)? == Place::OverStage
    {
        let Some(line) = probe.first([o.at[0], o.at[1] + SLACK], blast[3], true)? else { return Ok(None) };
        if line.stand && line.height(o.at[0]).is_some_and(|y| o.at[1] - y >= JUGGLE_HEIGHT) {
            return Ok(Some(Kind::Juggle));
        }
    }
    Ok(None)
}

/// The first mark kind frame `(p, o)` qualifies for, with P as you.
pub fn qualifies(ids: &Ids, stage: &Stage<'_>, p: Body, o: Body) -> Result<Option<Kind>, Unread> {
    qualifies_in(ids, &mut Copied(stage.lines), stage.blast, stage.camera_top, p, o)
}

/// Feeds frame answers in order and keeps their runs.
pub struct Runs {
    marks: Vec<Mark>,
    open: Option<Mark>,
    gap: u32,
}

impl Default for Runs { fn default() -> Self { Self::new() } }
impl Runs {
    pub fn new() -> Self { Self { marks: Vec::with_capacity(MAX_MARKS), open: None, gap: 0 } }

    fn close(&mut self) {
        if let Some(mark) = self.open.take() {
            if mark.len >= MIN_RUN && self.marks.len() < MAX_MARKS { self.marks.push(mark); }
        }
        self.gap = 0;
    }

    /// `broke` means the capture is discontinuous immediately before this frame.
    pub fn push(&mut self, frame: u32, kind: Option<Kind>, broke: bool) {
        if broke { self.close(); }
        match (self.open, kind) {
            (Some(run), Some(kind)) if run.kind == kind => {
                self.open = Some(Mark { len: frame.saturating_sub(run.start).saturating_add(1), ..run });
                self.gap = 0;
            }
            (_, Some(kind)) => {
                self.close();
                self.open = Some(Mark { kind, start: frame, len: 1 });
            }
            (Some(_), None) => {
                self.gap += 1;
                if self.gap > BRIDGE { self.close(); }
            }
            (None, None) => {}
        }
    }

    /// Close the last run and give the marks.
    pub fn finish(mut self) -> Vec<Mark> { self.close(); self.marks }
}

/// Scan one frame slice into the role set's runs.
pub fn scan(ids: &Ids, stage: &Stage<'_>, breaks: &[u32], from: u32, to: u32,
    bodies: impl Fn(u32) -> Option<(Body, Body)>, runs: &mut Runs) -> Result<(), Unread>
{
    for frame in from..to {
        let kind = match bodies(frame) {
            Some((p, o)) => qualifies(ids, stage, p, o)?,
            None => None,
        };
        runs.push(frame, kind, breaks.binary_search(&frame).is_ok());
    }
    Ok(())
}

/// Whether a capture belongs to the stage in play.
pub fn fits(recorded: Option<StageKey>, now: StageKey, ids: &Ids, stage: &Stage<'_>, frames: u32,
    bodies: impl Fn(u32) -> Option<(Body, Body)>) -> Result<bool, Unread>
{
    if let Some(key) = recorded { return Ok(key == now); }
    let mut samples = 0u64;
    let mut standing = 0u64;
    let mut probe = Copied(stage.lines);
    for frame in (0..frames).step_by(FIT_STEP as usize) {
        if let Some((p, o)) = bodies(frame) {
            for body in [p, o] {
                if !is(body.situation, ids.ground) { continue; }
                samples += 1;
                if body.at.into_iter().all(f32::is_finite)
                    && probe.first([body.at[0], body.at[1] + SLACK], body.at[1] - SLACK, true)?
                        .is_some_and(|line| line.stand)
                {
                    standing += 1;
                }
            }
        }
    }
    Ok(samples > 0 && standing * u64::from(FIT_DEN) >= samples * u64::from(FIT_NUM))
}

/// The marks file name for a capture and stage key.
pub fn cache_name(capture: &str, key: StageKey) -> String { format!("{capture}.{}-{}.json", key.0, key.1) }

/// Whether a marks file name belongs to this capture.
pub fn cache_of(name: &str, capture: &str) -> bool {
    name.strip_prefix(capture).is_some_and(|suffix| suffix.starts_with('.') && suffix.ends_with(".json"))
}

/// The two role sets of a cache record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cache { pub frames: u32, pub key: StageKey, pub sets: [Vec<Mark>; 2] }
impl Cache {
    pub const MAX_BYTES: usize = 16 * 1024;

    /// Compact JSON with the schema, detector version, key and both role sets.
    pub fn to_json(&self) -> String { Self::encode(self.frames, self.key, &self.sets) }

    fn encode(frames: u32, key: StageKey, sets: &[Vec<Mark>; 2]) -> String {
        let mut json = format!(r#"{{"schema_version":1,"detector":{VERSION},"frames":{frames},"stage":{},"form":{},"sets":["#,
            key.0, key.1);
        for (role, set) in sets.iter().enumerate() {
            if role != 0 { json.push(','); }
            json.push('[');
            for (index, mark) in set.iter().enumerate() {
                if index != 0 { json.push(','); }
                write!(json, "[{},{},{}]", mark.kind as u32, mark.start, mark.len).expect("write to String");
            }
            json.push(']');
        }
        json.push_str("]}");
        json
    }

    /// Read only a supported, bounded record for this frame count and stage.
    pub fn from_json(text: &str, frames: u32, key: StageKey) -> Option<Self> {
        if text.len() > Self::MAX_BYTES { return None; }
        let json: serde_json::Value = serde_json::from_str(text).ok()?;
        if json.get("schema_version")?.as_u64()? != 1 || json.get("detector")?.as_u64()? != u64::from(VERSION)
            || json.get("frames")?.as_u64()? != u64::from(frames)
            || json.get("stage")?.as_i64()? != i64::from(key.0) || json.get("form")?.as_u64()? != u64::from(key.1)
        {
            return None;
        }
        let sets = json.get("sets")?.as_array()?;
        if sets.len() != 2 { return None; }
        let mut result = [Vec::new(), Vec::new()];
        for (input, output) in sets.iter().zip(result.iter_mut()) {
            let input = input.as_array()?;
            if input.len() > MAX_MARKS { return None; }
            let mut end = 0;
            for entry in input {
                let entry = entry.as_array()?;
                if entry.len() != 3 { return None; }
                let kind = match entry[0].as_u64()? { 0 => Kind::OffStage, 1 => Kind::Juggle, 2 => Kind::LedgeTrap, _ => return None };
                let start = u32::try_from(entry[1].as_u64()?).ok()?;
                let len = u32::try_from(entry[2].as_u64()?).ok()?;
                let next = start.checked_add(len)?;
                if len == 0 || start < end || next > frames { return None; }
                output.push(Mark { kind, start, len });
                end = next;
            }
        }
        Some(Self { frames, key, sets: result })
    }
}

/// Why a capture has no scenario marks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why { OtherStage, StageUnread, StageTooBig }

/// The current stage of a capture's scenario scan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase { Off, Copying, Scanning, Ready, Refused(Why) }

/// An editor's stage copy and two role sets.
pub struct Scenario {
    phase: Phase,
    capture: Option<String>,
    recorded: Option<StageKey>,
    key: Option<StageKey>,
    total: u32,
    role: usize,
    cursor: u32,
    attached: bool,
    run: Option<Runs>,
    sets: [Vec<Mark>; 2],
}

impl Scenario {
    /// Two-track captures wait for a stage copy; other sessions stay off.
    pub fn new(session: &ReplaySession, capture: Option<String>, recorded: Option<StageKey>) -> Self {
        let total = if session.tracks.len() == 2 {
            u32::try_from(session.tracks[0].frames.len().min(session.tracks[1].frames.len())).unwrap_or(u32::MAX)
        } else { 0 };
        Self { phase: if session.tracks.len() == 2 { Phase::Copying } else { Phase::Off },
            capture, recorded, key: None, total, role: 0, cursor: 0, attached: false, run: None, sets: [Vec::new(), Vec::new()] }
    }

    pub fn phase(&self) -> Phase { self.phase }

    fn bodies(session: &ReplaySession, role: usize, frame: u32) -> Option<(Body, Body)> {
        let p = session.tracks.get(role)?.frames.get(frame as usize)?;
        let o = session.tracks.get(role ^ 1)?.frames.get(frame as usize)?;
        Some((Body::of(p), Body::of(o)))
    }

    /// Fit the copied stage and use a compatible saved cache, or begin scanning.
    pub fn staged(&mut self, session: &ReplaySession, ids: &Ids, stage: &Stage<'_>, key: StageKey,
        cached: Option<&str>) -> Result<(), Unread>
    {
        if self.phase != Phase::Copying { return Ok(()); }
        let fit = match fits(self.recorded, key, ids, stage, self.total, |at| Self::bodies(session, 0, at)) {
            Ok(fit) => fit,
            Err(error) => { self.refuse(Why::StageUnread); return Err(error); }
        };
        if !fit { self.refuse(Why::OtherStage); return Ok(()); }
        self.key = Some(key);
        if let Some(cache) = self.capture.as_ref().and(cached).and_then(|text| Cache::from_json(text, self.total, key)) {
            self.sets = cache.sets;
            self.phase = Phase::Ready;
        } else {
            self.run = Some(Runs::new());
            self.phase = Phase::Scanning;
        }
        Ok(())
    }

    pub fn refuse(&mut self, why: Why) {
        self.phase = Phase::Refused(why);
        self.run = None;
        self.sets = [Vec::new(), Vec::new()];
    }

    /// Scan at most `frames` role-frames and emit a saved cache only at completion.
    pub fn advance(&mut self, session: &ReplaySession, ids: &Ids, stage: &Stage<'_>,
        frames: u32) -> Result<Option<String>, Unread>
    {
        if self.phase != Phase::Scanning { return Ok(None); }
        let mut remaining = frames;
        loop {
            if self.cursor == self.total {
                self.sets[self.role] = self.run.take().expect("scanning has a run").finish();
                self.role += 1;
                if self.role == 2 {
                    self.phase = Phase::Ready;
                    return Ok(self.capture.as_ref().map(|_|
                        Cache::encode(self.total, self.key.expect("scanning has a stage key"), &self.sets)));
                }
                self.cursor = 0;
                self.run = Some(Runs::new());
            }
            if remaining == 0 { return Ok(None); }
            let to = self.cursor.saturating_add(remaining).min(self.total);
            let role = self.role;
            if let Err(error) = scan(ids, stage, &session.breaks, self.cursor, to,
                |at| Self::bodies(session, role, at), self.run.as_mut().expect("scanning has a run"))
            {
                self.refuse(Why::StageUnread);
                return Err(error);
            }
            remaining -= to - self.cursor;
            self.cursor = to;
        }
    }

    /// The complete role set, or no marks until both sets are ready.
    pub fn marks(&self, track: usize) -> &[Mark] {
        if self.phase == Phase::Ready { self.sets.get(track).map_or(&[], Vec::as_slice) } else { &[] }
    }

    pub fn capture(&self) -> Option<&str> { self.capture.as_deref() }

    pub fn frames(&self) -> u32 { self.total }

    /// Bind this editor to its block once, even if an older editor left the block live.
    pub fn attach_copy(&mut self) -> bool { !std::mem::replace(&mut self.attached, true) }
}

fn distance(mark: Mark, cursor: u32) -> u32 {
    let last = mark.start.saturating_add(mark.len.saturating_sub(1));
    if cursor < mark.start { mark.start - cursor }
    else { cursor.saturating_sub(last) }
}

/// The nearest marks in frame order, mapped to bar units.
pub fn shown(marks: &[Mark], cursor: u32, total: u32, width: u16) -> ([(u16, u16, u8); SHOWN], u8) {
    let mut indices = [0usize; SHOWN];
    let mut count = 0usize;
    for (i, &mark) in marks.iter().enumerate() {
        let key = (distance(mark, cursor), i);
        let at = (0..count).find(|&j| key < (distance(marks[indices[j]], cursor), indices[j])).unwrap_or(count);
        if at >= SHOWN { continue; }
        let next_count = (count + 1).min(SHOWN);
        for j in (at + 1..next_count).rev() { indices[j] = indices[j - 1]; }
        indices[at] = i;
        count = next_count;
    }
    indices[..count].sort_unstable();
    let mut result = [(0, 0, 0); SHOWN];
    let unit = |frame: u32| -> u16 {
        if total == 0 { 0 } else { (u64::from(frame.min(total)) * u64::from(width) / u64::from(total)) as u16 }
    };
    for (slot, &index) in result.iter_mut().zip(&indices[..count]) {
        let mark = marks[index];
        *slot = (unit(mark.start), unit(mark.start.saturating_add(mark.len)), mark.kind as u8);
    }
    (result, count as u8)
}

/// The mark under the playhead and its number.
pub fn under(marks: &[Mark], cursor: u32) -> Option<(usize, Mark)> {
    marks.iter().copied().enumerate().find(|(_, mark)| cursor >= mark.start
        && u64::from(cursor) < u64::from(mark.start) + u64::from(mark.len))
}

/// The first frame of the next or previous mark, wrapping.
pub fn step(marks: &[Mark], cursor: u32, forward: bool) -> Option<u32> {
    if marks.is_empty() { return None; }
    if forward {
        Some(marks.iter().find(|mark| mark.start > cursor).unwrap_or(&marks[0]).start)
    } else {
        let before = under(marks, cursor).map_or(cursor, |(_, mark)| mark.start);
        Some(marks.iter().rev().find(|mark| mark.start < before).unwrap_or(&marks[marks.len() - 1]).start)
    }
}

/// The move line's mark text.
pub fn line(index: usize, count: usize, mark: Mark) -> String {
    let name = match mark.kind { Kind::OffStage => "Off stage", Kind::Juggle => "Juggle", Kind::LedgeTrap => "Ledge trap" };
    format!("{name} · mark {} of {count} · {} frames", index + 1, mark.len)
}

/// The stage-copy column spacing from the design.
pub const COPY_STEP: f32 = 2.0;
/// The stage-copy buffer limit from the design.
pub const COPY_LINES: usize = 256;

/// The game-side copy's state, kept in the open editor's block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyState { Wanted, Sweeping, Done, Failed(Why) }

/// A fixed stage buffer shared by the fighter frame and worker.
pub struct StageCopy {
    pub state: CopyState,
    pub sweep: Option<Sweep>,
    pub lines: [Met; COPY_LINES],
    pub len: usize,
    pub blast: [f32; 4],
    pub camera_top: f32,
    pub key: Option<StageKey>,
    pub ids: Option<Ids>,
    #[cfg(feature = "diag")]
    pub scan_micros: u128,
}

impl Default for StageCopy {
    fn default() -> Self { Self::new() }
}
impl StageCopy {
    pub fn new() -> Self {
        Self { state: CopyState::Wanted, sweep: None,
            lines: [Met { ends: [[0.0; 2]; 2], stand: false, through: false }; COPY_LINES],
            len: 0, blast: [0.0; 4], camera_top: 0.0, key: None, ids: None,
            #[cfg(feature = "diag")]
            scan_micros: 0 }
    }
}

/// A resumable, allocation-free sweep of stage columns and line ends.
pub struct Sweep {
    blast: [f32; 4],
    x: f32,
    next: usize,
    done: bool,
}

/// A sweep needs another slice, finished, filled its output, or could not read.
#[derive(Debug)]
pub enum Swept { More, Done, Full, Unread }

impl Sweep {
    pub fn new(blast: [f32; 4]) -> Self {
        let done = !blast.into_iter().all(f32::is_finite) || blast[0] > blast[1] || blast[2] <= blast[3];
        Self { blast, x: blast[0], next: 0, done }
    }

    /// Read at most `columns` columns into the caller's buffer.
    pub fn step(&mut self, stage: &mut impl Probe, columns: usize, out: &mut [Met], len: &mut usize) -> Swept {
        if self.done { return Swept::Done; }
        if *len > out.len() { return Swept::Full; }
        for _ in 0..columns {
            let (x, mut y) = if self.next / 2 < *len {
                let [a, b] = out[self.next / 2].ends;
                let (left, right) = if a[0] <= b[0] { (a, b) } else { (b, a) };
                let (end, dir) = if self.next & 1 == 0 { (left, -1.0) } else { (right, 1.0) };
                self.next += 1;
                (end[0] + dir * 0.25, end[1] + SLACK)
            } else if self.x <= self.blast[1] {
                let x = self.x;
                let next = x + COPY_STEP;
                self.x = if next > x { next } else { f32::INFINITY };
                (x, self.blast[2])
            } else {
                self.done = true;
                return Swept::Done;
            };
            let bottom = self.blast[3];
            while y > bottom {
                let line = match stage.first([x, y], bottom, true) {
                    Ok(Some(line)) => line,
                    Ok(None) => break,
                    Err(_) => return Swept::Unread,
                };
                if !line.ends.into_iter().flatten().all(f32::is_finite) { return Swept::Unread; }
                let height = line.height(x);
                if height.is_some() && !out[..*len].iter().any(|old|
                    old.ends == line.ends || old.ends == [line.ends[1], line.ends[0]])
                {
                    if *len == out.len() { return Swept::Full; }
                    out[*len] = line;
                    *len += 1;
                }
                let height = height.unwrap_or(line.ends[0][1].max(line.ends[1][1]));
                let next = (height - 1e-5 * (bottom - height).abs()).next_down();
                if !next.is_finite() || next >= y { break; }
                y = next;
            }
        }
        Swept::More
    }
}

#[cfg(test)]
mod tests {
    lib_unit_tests! {
    use super::*;
    use crate::model::stage_geometry::{classify, floor_run, Copied, Met, Point, Probe, Unread};

    const IDS: Ids = Ids {
        ground: 1, air: 2, cliff: 3, damage: 10, damage_fall: 15,
        falls: [16, 17, 18], kos: [20, 21, 22],
    };
    const BLAST: [f32; 4] = [-240.0, 240.0, 190.0, -140.0];

    fn met(a: Point, b: Point, stand: bool, through: bool) -> Met {
        Met { ends: [a, b], stand, through }
    }

    fn lines() -> Vec<Met> {
        vec![
            met([-80.0, 0.0], [80.0, 0.0], true, false),
            met([-80.0, 0.0], [-60.0, -30.0], false, false),
            met([-60.0, -30.0], [60.0, -30.0], false, false),
            met([60.0, -30.0], [80.0, 0.0], false, false),
            met([-20.0, 30.0], [20.0, 30.0], true, true),
        ]
    }

    fn battlefield() -> Vec<Met> {
        vec![
            met([-79.986, 0.0], [79.989, 0.0], true, false),
            met([-79.986, 0.0], [0.0, -40.1], false, false),
            met([0.0, -40.1], [79.989, 0.0], false, false),
            met([-57.6, 27.2], [-20.0, 27.2], true, true),
            met([20.0, 27.2], [57.6, 27.2], true, true),
            met([-18.8, 54.4], [18.8, 54.4], true, true),
        ]
    }

    fn stage(lines: &[Met]) -> Stage<'_> {
        Stage { lines, blast: BLAST, camera_top: 150.0 }
    }

    fn body(at: Point, situation: i32, status: i32) -> Body {
        Body { at, situation, status }
    }

    fn mark(kind: Kind, start: u32, len: u32) -> Mark { Mark { kind, start, len } }

    fn assert_none(p: Body, o: Body) {
        assert_eq!(qualifies(&IDS, &stage(&lines()), p, o), Ok(None));
    }

    fn a_frame_cannot_qualify_for_two_scenario_rules() {
        let lines = lines();
        let stage = stage(&lines);
        let only_off = Ids { cliff: UNRESOLVED, damage: UNRESOLVED, damage_fall: UNRESOLVED,
            falls: [UNRESOLVED; 3], ..IDS };
        let only_juggle = Ids { ground: UNRESOLVED, ..IDS };
        let only_ledge = Ids { air: UNRESOLVED, ..IDS };
        let kinds = [Kind::OffStage, Kind::Juggle, Kind::LedgeTrap];
        let situations = [IDS.ground, IDS.air, IDS.cliff, UNRESOLVED];
        let statuses = [(0, 0), (0, IDS.damage), (0, IDS.damage_fall), (0, IDS.falls[0]),
            (0, IDS.kos[0]), (IDS.kos[0], IDS.damage), (UNRESOLVED, IDS.damage), (0, UNRESOLVED)];
        let xs = [-120.0, -80.0, -40.0, 0.0, 40.0, 80.0, 120.0];
        let ys = [-35.0, -5.0, 0.0, 10.0, 30.0, 50.0, 80.0];
        let mut hits = [0usize; 3];
        for px in xs { for py in ys { for ox in xs { for oy in ys {
            for ps in situations { for os in situations { for (p_status, o_status) in statuses {
                let p = body([px, py], ps, p_status);
                let o = body([ox, oy], os, o_status);
                let answers = [only_off, only_juggle, only_ledge].map(|ids|
                    qualifies(&ids, &stage, p, o).unwrap());
                let mut matched = None;
                for (i, answer) in answers.into_iter().enumerate() {
                    if let Some(kind) = answer {
                        assert_eq!(kind, kinds[i]);
                        assert!(matched.is_none(), "{p:?} {o:?}: {matched:?} and {kind:?}");
                        hits[i] += 1;
                        matched = Some(kind);
                    }
                }
                assert_eq!(qualifies(&IDS, &stage, p, o), Ok(matched), "{p:?} {o:?}");
            }}}
        }}}}
        assert!(hits.into_iter().all(|count| count > 0), "{hits:?}");
    }

    fn off_requires_air() {
        assert_none(body([40.0, 0.0], IDS.ground, 0), body([100.0, 10.0], IDS.ground, 0));
    }
    fn off_requires_the_other_not_ko() {
        assert_none(body([40.0, 0.0], IDS.ground, 0), body([100.0, 10.0], IDS.air, IDS.kos[0]));
    }
    fn off_requires_player_ground() {
        assert_none(body([40.0, 0.0], IDS.air, 0), body([100.0, 10.0], IDS.air, 0));
    }
    fn off_requires_open_or_under() {
        assert_none(body([40.0, 0.0], IDS.ground, 0), body([40.0, -10.0], IDS.air, 0));
    }
    fn off_requires_a_floor_run() {
        assert_none(body([100.0, 0.0], IDS.ground, 0), body([110.0, 10.0], IDS.air, 0));
    }
    fn off_requires_a_ledge_on_the_other_side() {
        let lines = [
            met([-80.0, 0.0], [240.0, 0.0], true, false),
            met([-80.0, -30.0], [240.0, -30.0], false, false),
        ];
        assert_eq!(qualifies(&IDS, &stage(&lines), body([100.0, 0.0], IDS.ground, 0),
            body([200.0, -60.0], IDS.air, 0)), Ok(None));
    }
    fn off_requires_nearness_to_the_ledge() {
        assert_none(body([-40.0, 0.0], IDS.ground, 0), body([100.0, 10.0], IDS.air, 0));
    }

    fn ledge_requires_cliff() {
        assert_none(body([30.0, 0.0], IDS.ground, 0), body([80.0, -5.0], IDS.ground, 0));
    }
    fn ledge_requires_player_ground() {
        assert_none(body([30.0, 0.0], IDS.air, 0), body([80.0, -5.0], IDS.cliff, 0));
    }
    fn ledge_requires_a_floor_run() {
        assert_none(body([100.0, 0.0], IDS.ground, 0), body([80.0, -5.0], IDS.cliff, 0));
    }
    fn ledge_requires_an_open_side_ledge() {
        let lines = [met([-80.0, 0.0], [240.0, 0.0], true, false)];
        assert_eq!(qualifies(&IDS, &stage(&lines), body([150.0, 0.0], IDS.ground, 0),
            body([239.0, -5.0], IDS.cliff, 0)), Ok(None));
    }
    fn ledge_requires_reach() {
        assert_none(body([30.0, 0.0], IDS.ground, 0), body([80.0, -32.1], IDS.cliff, 0));
    }
    fn battlefield_hero_hang_is_a_ledge_trap() {
        assert_eq!(qualifies(&IDS, &stage(&battlefield()), body([-40.0, 0.0], IDS.ground, 0),
            body([-82.6, -19.0], IDS.cliff, 0)), Ok(Some(Kind::LedgeTrap)));
    }
    fn battlefield_kirby_and_mario_hangs_are_ledge_traps() {
        let lines = battlefield();
        for at in [[-84.78, -9.6], [-81.70, -10.70]] {
            assert_eq!(qualifies(&IDS, &stage(&lines), body([-40.0, 0.0], IDS.ground, 0),
                body(at, IDS.cliff, 0)), Ok(Some(Kind::LedgeTrap)), "{at:?}");
        }
    }
    fn battlefield_mirrored_hero_hang_is_a_ledge_trap() {
        assert_eq!(qualifies(&IDS, &stage(&battlefield()), body([40.0, 0.0], IDS.ground, 0),
            body([82.58, -19.0], IDS.cliff, 0)), Ok(Some(Kind::LedgeTrap)));
    }
    fn battlefield_nonsense_hang_is_not_a_ledge_trap() {
        assert_eq!(qualifies(&IDS, &stage(&battlefield()), body([-40.0, 0.0], IDS.ground, 0),
            body([-82.6, -32.5], IDS.cliff, 0)), Ok(None));
    }
    fn ledge_requires_the_opponents_own_floor_run() {
        let lines = [
            met([-80.0, 0.0], [0.0, 0.0], true, false),
            met([12.0, 0.0], [92.0, 0.0], true, false),
        ];
        let p = body([-5.0, 0.0], IDS.ground, 0);
        let hanging = |x| body([x, -3.0], IDS.cliff, 0);
        assert_eq!(qualifies(&IDS, &stage(&lines), p, hanging(1.0)), Ok(Some(Kind::LedgeTrap)));
        assert_eq!(qualifies(&IDS, &stage(&lines), p, hanging(11.0)), Ok(None));
    }
    fn ledge_requires_nearness() {
        assert_none(body([-30.0, 0.0], IDS.ground, 0), body([80.0, -5.0], IDS.cliff, 0));
    }

    fn juggle_requires_air() {
        assert_none(body([0.0, 0.0], IDS.air, 0), body([10.0, 50.0], IDS.ground, IDS.damage));
    }
    fn juggle_requires_a_hitstun_tumble_or_fall() {
        assert_none(body([0.0, 0.0], IDS.air, 0), body([10.0, 50.0], IDS.air, 9));
    }
    fn juggle_requires_player_not_ko() {
        assert_none(body([0.0, 0.0], IDS.air, IDS.kos[0]), body([10.0, 50.0], IDS.air, IDS.damage));
    }
    fn juggle_requires_player_lower() {
        assert_none(body([0.0, 50.0], IDS.air, 0), body([10.0, 50.0], IDS.air, IDS.damage));
    }
    fn juggle_requires_sideways_reach() {
        assert_none(body([-31.0, 0.0], IDS.air, 0), body([10.0, 50.0], IDS.air, IDS.damage));
    }
    fn juggle_requires_other_below_camera() {
        assert_none(body([0.0, 0.0], IDS.air, 0), body([10.0, 150.0], IDS.air, IDS.damage));
    }
    fn juggle_requires_over_stage() {
        assert_none(body([60.0, 0.0], IDS.air, 0), body([100.0, 50.0], IDS.air, IDS.damage));
    }
    fn juggle_requires_twenty_units_above_the_nearest_platform() {
        assert_none(body([0.0, 0.0], IDS.air, 0), body([10.0, 49.9], IDS.air, IDS.damage));
    }
    fn juggle_requires_the_first_line_to_be_standable() {
        let lines = [
            met([-80.0, 0.0], [80.0, 0.0], true, false),
            met([-20.0, 30.0], [20.0, 30.0], false, false),
        ];
        assert_eq!(qualifies(&IDS, &stage(&lines), body([0.0, 0.0], IDS.air, 0),
            body([10.0, 50.0], IDS.air, IDS.damage)), Ok(None));
    }

    fn off_stage_clauses_and_under_stage() {
        let lines = lines();
        let view = stage(&lines);
        let p = body([40.0, 0.0], IDS.ground, 0);
        let o = body([100.0, 10.0], IDS.air, 0);
        assert_eq!(qualifies(&IDS, &view, p, o), Ok(Some(Kind::OffStage)));
        assert_eq!(qualifies(&IDS, &view, body([0.0, 0.0], IDS.ground, 0),
            body([10.0, -60.0], IDS.air, 0)), Ok(Some(Kind::OffStage)));
        for (p, o) in [
            (p, body(o.at, IDS.ground, 0)),
            (p, body(o.at, IDS.air, IDS.kos[0])),
            (body(p.at, IDS.air, 0), o),
            (p, body([40.0, -10.0], IDS.air, 0)),
            (body([100.0, 0.0], IDS.ground, 0), o),
            (body([-40.0, 0.0], IDS.ground, 0), o),
        ] {
            assert_eq!(qualifies(&IDS, &view, p, o), Ok(None), "{p:?} {o:?}");
        }
        let no_ledge = [met([-80.0, 0.0], [240.0, 0.0], true, false)];
        assert_eq!(qualifies(&IDS, &stage(&no_ledge), body([100.0, 0.0], IDS.ground, 0),
            body([241.0, 10.0], IDS.air, 0)), Ok(None));
    }

    fn ledge_trap_clauses_and_distance_boundary() {
        let lines = lines();
        let view = stage(&lines);
        let p = body([30.0, 0.0], IDS.ground, 0);
        let o = body([80.0, -5.0], IDS.cliff, 0);
        assert_eq!(qualifies(&IDS, &view, p, o), Ok(Some(Kind::LedgeTrap)));
        assert_eq!(qualifies(&IDS, &view, p, body([80.0, -32.0], IDS.cliff, 0)), Ok(Some(Kind::LedgeTrap)));
        for (p, o) in [
            (p, body(o.at, IDS.ground, 0)),
            (body(p.at, IDS.air, 0), o),
            (body([100.0, 0.0], IDS.ground, 0), o),
            (p, body([80.0, -32.1], IDS.cliff, 0)),
            (body([-30.0, 0.0], IDS.ground, 0), o),
        ] {
            assert_eq!(qualifies(&IDS, &view, p, o), Ok(None), "{p:?} {o:?}");
        }
        let no_ledge = [met([-80.0, 0.0], [240.0, 0.0], true, false)];
        assert_eq!(qualifies(&IDS, &stage(&no_ledge),
            body([150.0, 0.0], IDS.ground, 0), body([239.0, -5.0], IDS.cliff, 0)), Ok(None));
    }

    fn juggle_clauses_and_platform_height() {
        let lines = lines();
        let stage = stage(&lines);
        let p = body([0.0, 0.0], IDS.ground, 0);
        let o = body([10.0, 50.0], IDS.air, IDS.damage);
        for status in [10, 14, 15, 16, 17, 18] {
            assert_eq!(qualifies(&IDS, &stage, p, body(o.at, IDS.air, status)), Ok(Some(Kind::Juggle)));
        }
        for (p, o) in [
            (p, body(o.at, IDS.ground, IDS.damage)),
            (p, body(o.at, IDS.air, 9)),
            (body(p.at, IDS.ground, IDS.kos[0]), o),
            (body([0.0, 50.0], IDS.ground, 0), o),
            (body([-31.0, 0.0], IDS.ground, 0), o),
            (p, body([10.0, 150.0], IDS.air, IDS.damage)),
            (p, body([10.0, 49.9], IDS.air, IDS.damage)),
        ] {
            assert_eq!(qualifies(&IDS, &stage, p, o), Ok(None), "{p:?} {o:?}");
        }
        assert_eq!(qualifies(&IDS, &stage, body([60.0, 0.0], IDS.air, 0),
            body([100.0, 50.0], IDS.air, IDS.damage)), Ok(None));
    }

    fn unresolved_and_nonfinite_inputs_never_match() {
        let lines = lines();
        let stage = stage(&lines);
        let p = body([0.0, 0.0], IDS.ground, 0);
        let o = body([10.0, 50.0], IDS.air, IDS.damage);
        let mut ids = IDS;
        ids.air = crate::model::cpu::ids::UNRESOLVED;
        assert_eq!(qualifies(&ids, &stage, p, body(o.at, ids.air, o.status)), Ok(None));
        ids = IDS;
        ids.kos[0] = crate::model::cpu::ids::UNRESOLVED;
        assert_eq!(qualifies(&ids, &stage, p, o), Ok(None));
        assert_eq!(qualifies(&ids, &stage, body([40.0, 0.0], IDS.ground, 0),
            body([100.0, 10.0], IDS.air, 0)), Ok(None));
        for at in [[f32::NAN, 0.0], [0.0, f32::INFINITY]] {
            assert_eq!(qualifies(&IDS, &stage, Body { at, ..p }, o), Ok(None));
            assert_eq!(qualifies(&IDS, &stage, p, Body { at, ..o }), Ok(None));
        }
    }

    struct NoReads;
    impl Probe for NoReads {
        fn first(&mut self, _: Point, _: f32, _: bool) -> Result<Option<Met>, Unread> {
            panic!("unexpected stage read")
        }
    }

    fn cheap_filters_precede_stage_reads() {
        let p = body([0.0, 0.0], IDS.air, 0);
        let o = body([10.0, 0.0], IDS.ground, 0);
        assert_eq!(qualifies_in(&IDS, &mut NoReads, BLAST, 150.0, p, o), Ok(None));
    }

    fn runs_bridge_gaps_split_breaks_and_drop_short_runs() {
        let k = Kind::OffStage;
        let mut runs = Runs::new();
        for n in 0..11 { runs.push(n, Some(k), false); }
        runs.push(11, None, true);
        for n in 20..26 { runs.push(n, Some(k), false); }
        for n in 26..32 { runs.push(n, None, false); }
        for n in 32..38 { runs.push(n, Some(k), false); }
        for n in 38..45 { runs.push(n, None, false); }
        for n in 45..57 { runs.push(n, Some(Kind::Juggle), false); }
        for n in 57..69 { runs.push(n, Some(k), n == 57); }
        for n in 69..72 { runs.push(n, None, false); }
        assert_eq!(runs.finish(), [
            mark(k, 20, 18), mark(Kind::Juggle, 45, 12), mark(k, 57, 12),
        ]);
        let mut runs = Runs::new();
        for n in 0..24 { runs.push(n, Some(k), n == 12); }
        assert_eq!(runs.finish(), [mark(k, 0, 12), mark(k, 12, 12)]);
        let mut runs = Runs::new();
        for n in 0..24 {
            runs.push(n, Some(if n < 12 { k } else { Kind::Juggle }), false);
        }
        assert_eq!(runs.finish(), [mark(k, 0, 12), mark(Kind::Juggle, 12, 12)]);
        let mut runs = Runs::new();
        for n in 0..31 {
            runs.push(n, if (12..19).contains(&n) { None } else { Some(k) }, false);
        }
        assert_eq!(runs.finish(), [mark(k, 0, 12), mark(k, 19, 12)]);
    }

    fn body_is_the_capture_frame_position_and_state() {
        use crate::engine::macros::{InputFrame, PackedPose, ReplayFrame, StartState};
        let mut start = StartState::neutral(7, 0, 1.0);
        start.situation = IDS.air;
        start.status = IDS.damage;
        let frame = ReplayFrame { input: InputFrame::default(), start, x: -13.0, y: 29.0, pose: PackedPose::NONE };
        assert_eq!(Body::of(&frame), body([-13.0, 29.0], IDS.air, IDS.damage));
    }

    fn only_256_marks_are_kept() {
        let mut runs = Runs::new();
        for n in 0..257 * 12 {
            runs.push(n, Some(Kind::Juggle), n % 12 == 0);
        }
        let marks = runs.finish();
        assert_eq!(marks.len(), 256);
        assert_eq!(marks.last(), Some(&mark(Kind::Juggle, 255 * 12, 12)));
    }

    fn sliced_scan_equals_one_scan() {
        let lines = lines();
        let stage = stage(&lines);
        let bodies = |i| {
            let p = body([0.0, 0.0], IDS.ground, 0);
            let o = match i {
                10..=39 => body([100.0, 10.0], IDS.air, 0),
                70..=99 => body([10.0, 50.0], IDS.air, IDS.damage),
                140..=169 => body([80.0, -5.0], IDS.cliff, 0),
                _ => body([10.0, 0.0], IDS.ground, 0),
            };
            Some((p, o))
        };
        let mut once = Runs::new();
        scan(&IDS, &stage, &[120], 0, 200, bodies, &mut once).unwrap();
        let mut sliced = Runs::new();
        for (from, to) in [(0, 33), (33, 115), (115, 200)] {
            scan(&IDS, &stage, &[120], from, to, bodies, &mut sliced).unwrap();
        }
        let expected = [mark(Kind::OffStage, 10, 30), mark(Kind::Juggle, 70, 30), mark(Kind::LedgeTrap, 140, 30)];
        assert_eq!(once.finish(), expected);
        assert_eq!(sliced.finish(), expected);
    }

    fn scan_splits_at_breaks_and_missing_track_frames() {
        let lines = lines();
        let stage = stage(&lines);
        let pair = (body([40.0, 0.0], IDS.ground, 0), body([100.0, 10.0], IDS.air, 0));
        let mut runs = Runs::new();
        scan(&IDS, &stage, &[20], 0, 40, |_| Some(pair), &mut runs).unwrap();
        assert_eq!(runs.finish(), [mark(Kind::OffStage, 0, 20), mark(Kind::OffStage, 20, 20)]);
        let mut runs = Runs::new();
        scan(&IDS, &stage, &[], 0, 31, |frame| if (12..19).contains(&frame) { None } else { Some(pair) }, &mut runs).unwrap();
        assert_eq!(runs.finish(), [mark(Kind::OffStage, 0, 12), mark(Kind::OffStage, 19, 12)]);
    }

    fn fit_uses_key_or_nine_tenths_of_ground_samples() {
        let lines = lines();
        let stage = stage(&lines);
        let body_pair = |good: u32| move |i: u32| {
            let at = if i / FIT_STEP < good { [0.0, 0.0] } else { [100.0, 0.0] };
            Some((body(at, IDS.ground, 0), body([0.0, 50.0], IDS.air, 0)))
        };
        assert_eq!(fits(Some((3, 1)), (3, 1), &IDS, &stage, 0, |_| None), Ok(true));
        assert_eq!(fits(Some((3, 1)), (3, 0), &IDS, &stage, 0, |_| None), Ok(false));
        assert_eq!(fits(None, (3, 0), &IDS, &stage, 300, body_pair(9)), Ok(true));
        assert_eq!(fits(None, (3, 0), &IDS, &stage, 300, body_pair(8)), Ok(false));
        assert_eq!(fits(None, (3, 0), &IDS, &stage, 300, |_| None), Ok(false));
        let two_ground = |good: u32| move |i: u32| Some((body([0.0, 0.0], IDS.ground, 0),
            body(if i / FIT_STEP < good { [0.0, 0.0] } else { [100.0, 0.0] }, IDS.ground, 0)));
        assert_eq!(fits(None, (3, 0), &IDS, &stage, 150, two_ground(4)), Ok(true));
        assert_eq!(fits(None, (3, 0), &IDS, &stage, 150, two_ground(3)), Ok(false));
    }

    fn cache_round_trips_and_rejects_incompatible_records() {
        let cache = Cache { frames: 100, key: (3, 0),
            sets: [vec![mark(Kind::OffStage, 1, 12), mark(Kind::Juggle, 20, 13)], vec![]] };
        let json = cache.to_json();
        assert_eq!(Cache::from_json(&json, 100, (3, 0)), Some(cache));
        assert_eq!(cache_name("ab", (3, 0)), "ab.3-0.json");
        assert!(cache_of("ab.3-0.json", "ab"));
        assert!(!cache_of("abc.3-0.json", "ab"));
        assert!(!cache_of("ab.3-0.json.tmp", "ab"));
        let file = |sets: &str| format!(r#"{{"schema_version":1,"detector":2,"frames":100,"stage":3,"form":0,"sets":{sets}}}"#);
        for bad in [
            "not json".into(),
            json.replace(r#""schema_version":1"#, r#""schema_version":2"#),
            json.replace(r#""detector":2"#, r#""detector":1"#),
            file("[[[3,0,12]],[]]"), file("[[[0,95,12]],[]]"),
            file("[[[0,20,12],[1,10,12]],[]]"),
            file("[[[0,10,12],[1,21,12]],[]]"),
            file("[[[0,0,0]],[]]"), file("[[[0,4294967295,2]],[]]"),
            " ".repeat(Cache::MAX_BYTES + 1),
        ] {
            assert_eq!(Cache::from_json(&bad, 100, (3, 0)), None, "{bad}");
        }
        let too_many = format!(r#"{{"schema_version":1,"detector":2,"frames":1000,"stage":3,"form":0,"sets":[[{}],[]]}}"#,
            (0..257).map(|i| format!("[0,{i},1]")).collect::<Vec<_>>().join(","));
        assert_eq!(Cache::from_json(&too_many, 1000, (3, 0)), None);
        assert_eq!(Cache::from_json(&json, 101, (3, 0)), None);
        assert_eq!(Cache::from_json(&json, 100, (3, 1)), None);
    }

    fn old_detector_cache_is_refused() {
        let old = r#"{"schema_version":1,"detector":1,"frames":100,"stage":3,"form":0,"sets":[[[0,1,12]],[]]}"#;
        assert_eq!(Cache::from_json(old, 100, (3, 0)), None);
    }

    fn shown_under_step_and_text() {
        let marks: Vec<_> = (0..20).map(|i| mark(Kind::OffStage, i * 20, 12)).collect();
        let (shown_marks, count) = shown(&marks, 190, 400, 100);
        assert_eq!(count, 16);
        assert_eq!(shown_marks[0], (10, 13, 0));
        assert_eq!(shown_marks[15], (85, 88, 0));
        assert_eq!(under(&marks, 190), Some((9, marks[9])));
        assert_eq!(under(&marks, 199), None);
        assert_eq!(step(&marks, 190, false), Some(160));
        assert_eq!(step(&marks, 190, true), Some(200));
        assert_eq!(step(&marks, 0, false), Some(380));
        assert_eq!(step(&marks, 399, true), Some(0));
        assert_eq!(step(&[], 0, true), None);
        assert_eq!(step(&marks[..1], 5, false), Some(0));
        let (units, _) = shown(&[mark(Kind::Juggle, 390, 100)], 390, 400, 100);
        assert_eq!(units[0].1, 100);
        let ties: Vec<_> = (0..17).map(|i| mark(Kind::OffStage, i * 20, 11)).collect();
        let (units, count) = shown(&ties, 165, 340, 340);
        assert_eq!(count, 16);
        assert_eq!(units[0].0, 0);
        assert_eq!(units[15].0, 300);
        for (kind, name) in [(Kind::OffStage, "Off stage"), (Kind::Juggle, "Juggle"), (Kind::LedgeTrap, "Ledge trap")] {
            assert_eq!(line(4, 14, mark(kind, 0, 58)), format!("{name} · mark 5 of 14 · 58 frames"));
        }
    }

    fn swept(stage: &[Met], batch: usize, capacity: usize) -> Result<Vec<Met>, Swept> {
        let mut probe = Copied(stage);
        let mut sweep = Sweep::new(BLAST);
        let mut result = vec![met([0.0, 0.0], [0.0, 0.0], false, false); capacity];
        let mut len = 0;
        loop {
            match sweep.step(&mut probe, batch, &mut result, &mut len) {
                Swept::More => continue,
                Swept::Done => { result.truncate(len); return Ok(result); }
                other => return Err(other),
            }
        }
    }

    fn sweep_finds_lines_in_slices_and_matches_geometry() {
        let original = lines();
        let small = swept(&original, 1, 256).unwrap();
        let large = swept(&original, 1000, 256).unwrap();
        assert_eq!(small, large);
        assert_eq!(small.len(), original.len());
        for line in &original { assert_eq!(small.iter().filter(|found| *found == line).count(), 1); }
        let mut reversed = original.clone();
        reversed.push(Met { ends: [original[0].ends[1], original[0].ends[0]], ..original[0] });
        assert_eq!(swept(&reversed, 1000, 256).unwrap().len(), original.len());
        assert!(matches!(swept(&original, 1000, original.len() - 1), Err(Swept::Full)));
        for x in (-210..=210).step_by(7) {
            for y in (-100..=150).step_by(7) {
                let point = [x as f32, y as f32];
                assert_eq!(classify(&mut Copied(&small), BLAST, point), classify(&mut Copied(&original), BLAST, point), "{point:?}");
                assert_eq!(floor_run(&mut Copied(&small), BLAST, point), floor_run(&mut Copied(&original), BLAST, point), "{point:?}");
            }
        }
    }

    fn sweep_discovers_joined_narrow_lines_and_reports_unread() {
        let lines = [
            met([-10.0, 0.0], [0.5, 0.0], true, false),
            met([0.5, 0.0], [1.5, 0.0], true, false),
            met([1.5, 0.0], [10.0, 0.0], true, false),
        ];
        let result = swept(&lines, 1, 256).unwrap();
        assert_eq!(result.len(), 3);
        for line in lines { assert!(result.contains(&line)); }
        struct Gone;
        impl Probe for Gone {
            fn first(&mut self, _: Point, _: f32, _: bool) -> Result<Option<Met>, Unread> { Err(Unread) }
        }
        let mut sweep = Sweep::new(BLAST);
        let mut result = [met([0.0, 0.0], [0.0, 0.0], false, false); 4];
        assert!(matches!(sweep.step(&mut Gone, 1, &mut result, &mut 0), Swept::Unread));
    }

    fn sweep_skips_vertical_lines_and_reaches_what_is_below() {
        struct Vertical(bool);
        impl Probe for Vertical {
            fn first(&mut self, _: Point, _: f32, _: bool) -> Result<Option<Met>, Unread> {
                if self.0 {
                    self.0 = false;
                    Ok(Some(met([0.0, 20.0], [0.0, 10.0], false, false)))
                } else {
                    Ok(Some(met([-2.0, 0.0], [2.0, 0.0], true, false)))
                }
            }
        }
        let mut sweep = Sweep::new([0.0, 0.0, 30.0, -10.0]);
        let mut buffer = [met([0.0, 0.0], [0.0, 0.0], false, false); 4];
        let mut len = 0;
        assert!(matches!(sweep.step(&mut Vertical(true), 1, &mut buffer, &mut len), Swept::More));
        assert_eq!(&buffer[..len], &[met([-2.0, 0.0], [2.0, 0.0], true, false)]);
        assert!(matches!(Sweep::new([f32::NAN, 1.0, 1.0, -1.0]).step(&mut NoReads, 1, &mut buffer, &mut len), Swept::Done));
    }

    fn sweep_capacity_is_the_callers_buffer() {
        let many: Vec<_> = (0..257).map(|i|
            met([-10.0, 100.0 - i as f32 * 0.5], [10.0, 100.0 - i as f32 * 0.5], true, true)).collect();
        assert!(matches!(swept(&many, 1000, 256), Err(Swept::Full)));
        let copied = swept(&many, 1000, 300).unwrap();
        assert_eq!(copied.len(), 257);
        for line in many { assert!(copied.contains(&line)); }
    }

    fn scenario_session() -> crate::engine::macros::ReplaySession {
        use crate::engine::macros::{InputFrame, PackedPose, ReplayFrame, ReplaySession, ReplayTrack, StartState};
        let frame = |at: Point, situation| {
            let mut start = StartState::neutral(7, 0, 1.0);
            start.situation = situation;
            ReplayFrame { input: InputFrame::default(), start, x: at[0], y: at[1], pose: PackedPose::NONE }
        };
        let first = (0..40).map(|i| if i < 20 {
            frame([-40.0, 0.0], IDS.ground)
        } else { frame([100.0, 10.0], IDS.air) }).collect();
        let second = (0..40).map(|i| if i < 20 {
            frame([-100.0, 10.0], IDS.air)
        } else { frame([40.0, 0.0], IDS.ground) }).collect();
        ReplaySession { tracks: vec![
            ReplayTrack { entry: 0, frames: first, quantized_analog: false, fighter: None },
            ReplayTrack { entry: 1, frames: second, quantized_analog: false, fighter: None },
        ], truncated: false, breaks: Vec::new() }
    }

    fn scenario_session_with_later_move() -> crate::engine::macros::ReplaySession {
        let mut session = scenario_session();
        for track in &mut session.tracks { track.frames[35].input.buttons = 1; }
        session
    }

    fn scenario_is_off_unless_exactly_two_tracks() {
        let session = scenario_session();
        let mut one = session.clone();
        one.tracks.pop();
        let mut three = session.clone();
        three.tracks.push(three.tracks[0].clone());
        for session in [&one, &three] {
            let scenario = Scenario::new(session, Some("abc".into()), None);
            assert_eq!(scenario.phase(), Phase::Off);
            assert!(scenario.marks(0).is_empty());
        }
        assert_eq!(Scenario::new(&session, None, None).phase(), Phase::Copying);
    }

    fn scenario_refuses_a_different_stage_before_trying_cache() {
        let session = scenario_session();
        let lines = lines();
        let mut scenario = Scenario::new(&session, Some("abc".into()), Some((3, 0)));
        scenario.staged(&session, &IDS, &stage(&lines), (4, 0), Some("not json")).unwrap();
        assert_eq!(scenario.phase(), Phase::Refused(Why::OtherStage));
        assert!(scenario.marks(0).is_empty());
        assert_eq!(scenario.advance(&session, &IDS, &stage(&lines), 100).unwrap(), None);
        let mut unknown = Scenario::new(&session, None, None);
        unknown.staged(&session, &IDS, &stage(&[]), (4, 0), None).unwrap();
        assert_eq!(unknown.phase(), Phase::Refused(Why::OtherStage));
        let mut unread = Scenario::new(&session, None, None);
        unread.refuse(Why::StageUnread);
        assert_eq!(unread.phase(), Phase::Refused(Why::StageUnread));
        assert!(unread.marks(0).is_empty());
    }

    fn scenario_uses_valid_cache_and_rejects_stale_cache() {
        let session = scenario_session();
        let lines = lines();
        let cached = Cache { frames: 40, key: (3, 0),
            sets: [vec![mark(Kind::Juggle, 0, 12)], vec![mark(Kind::LedgeTrap, 20, 12)]] }.to_json();
        let mut hit = Scenario::new(&session, Some("abc".into()), Some((3, 0)));
        hit.staged(&session, &IDS, &stage(&lines), (3, 0), Some(&cached)).unwrap();
        assert_eq!(hit.phase(), Phase::Ready);
        assert_eq!(hit.marks(0), [mark(Kind::Juggle, 0, 12)]);
        assert_eq!(hit.marks(1), [mark(Kind::LedgeTrap, 20, 12)]);
        assert_eq!(hit.advance(&session, &IDS, &stage(&lines), 100).unwrap(), None);
        let stale = cached.replace(r#""detector":2"#, r#""detector":1"#);
        let mut miss = Scenario::new(&session, Some("abc".into()), Some((3, 0)));
        miss.staged(&session, &IDS, &stage(&lines), (3, 0), Some(&stale)).unwrap();
        assert_eq!(miss.phase(), Phase::Scanning);
        assert!(miss.marks(0).is_empty());
    }

    fn scenario_slices_both_roles_and_returns_json_once() {
        let session = scenario_session();
        let lines = lines();
        let mut small = Scenario::new(&session, Some("abc".into()), Some((3, 0)));
        let mut large = Scenario::new(&session, Some("abc".into()), Some((3, 0)));
        for state in [&mut small, &mut large] {
            state.staged(&session, &IDS, &stage(&lines), (3, 0), None).unwrap();
            assert_eq!(state.phase(), Phase::Scanning);
            assert!(state.marks(0).is_empty());
        }
        let mut json = None;
        for _ in 0..80 {
            let next = small.advance(&session, &IDS, &stage(&lines), 1).unwrap();
            assert!(json.is_none() || next.is_none());
            if next.is_some() { json = next; }
        }
        let large_json = large.advance(&session, &IDS, &stage(&lines), 100).unwrap();
        assert_eq!(small.phase(), Phase::Ready);
        assert_eq!(large.phase(), Phase::Ready);
        assert_eq!(small.marks(0), [mark(Kind::OffStage, 0, 20)]);
        assert_eq!(small.marks(1), [mark(Kind::OffStage, 20, 20)]);
        assert_eq!(small.marks(0), large.marks(0));
        assert_eq!(small.marks(1), large.marks(1));
        assert_eq!(json, large_json);
        assert!(json.is_some());
        assert_eq!(small.advance(&session, &IDS, &stage(&lines), 1).unwrap(), None);
        assert_eq!(small.capture(), Some("abc"));
        assert!(small.marks(2).is_empty());
        let mut unsaved = Scenario::new(&session, None, Some((3, 0)));
        unsaved.staged(&session, &IDS, &stage(&lines), (3, 0), None).unwrap();
        assert_eq!(unsaved.advance(&session, &IDS, &stage(&lines), 100).unwrap(), None);
        assert_eq!(unsaved.phase(), Phase::Ready);
    }

    fn scenario_keeps_only_two_bounded_role_sets() {
        assert!(std::mem::size_of::<Mark>() * 2 * MAX_MARKS <= 6 * 1024);
        let session = scenario_session();
        let lines = lines();
        let mut state = Scenario::new(&session, Some("abc".into()), Some((3, 0)));
        state.staged(&session, &IDS, &stage(&lines), (3, 0), None).unwrap();
        let first = state.run.as_ref().unwrap().marks.as_ptr();
        assert_eq!(state.advance(&session, &IDS, &stage(&lines), 40).unwrap(), None);
        assert_eq!(state.sets[0].as_ptr(), first);
        let second = state.run.as_ref().unwrap().marks.as_ptr();
        assert!(state.advance(&session, &IDS, &stage(&lines), 40).unwrap().is_some());
        assert_eq!(state.phase(), Phase::Ready);
        assert_eq!(state.sets[1].as_ptr(), second);
        assert!(state.run.is_none());
        assert!(state.sets.iter().map(Vec::capacity).sum::<usize>() * std::mem::size_of::<Mark>() <= 6 * 1024);
        let source = include_str!("scenario.rs");
        let advance = source.split_once("    pub fn advance(").unwrap().1
            .split_once("    pub fn marks(").unwrap().0;
        assert!(!advance.contains("self.sets.clone()"));
    }

    fn capture_stage_word_round_trips_and_zero_is_unknown() {
        assert_eq!(unpack_stage(0), None);
        for key in [(0, 0), (3, 1), (125, 2), (i32::MAX, 0x7fff_ffff)] {
            let word = pack_stage(key);
            assert_eq!(word, (key.0 as u32 as u64) | ((key.1 as u64) << 32) | (1u64 << 63));
            assert_eq!(unpack_stage(word), Some(key));
        }
    }

    fn capture_stage_header_round_trips_and_old_header_is_none() {
        let temp = crate::test_scratch::Scratch::new("scenario-stage-header");
        let archive = crate::engine::macros::CaptureArchive::new(temp.path());
        for (id, stage) in [("old", None), ("new", Some((42, 2)))] {
            let saved = archive.save_with_stage(id, "Match", "13.0.5", &scenario_session(), None, stage).unwrap();
            let bytes = std::fs::read(temp.path().join(format!("{}.tmrc", saved.id))).unwrap();
            let len = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
            let json: serde_json::Value = serde_json::from_slice(&bytes[12..12 + len]).unwrap();
            assert_eq!(json.get("stage_key").is_some(), stage.is_some());
            assert_eq!(archive.load(&saved.id).unwrap().stage_key, stage);
        }
    }

    fn capture_stage_wiring_is_owned_by_the_record_and_writer() {
        let live = include_str!("../../runtime/macros/live_replay.rs");
        let start = live.split_once("unsafe fn start_recording(").unwrap().1
            .split_once("#[skyline::hook",).unwrap().0;
        assert!(start.contains("CAPTURE_STAGE.store(0, Ordering::Release)"));
        let frame = live.split_once("pub unsafe fn before_frame(").unwrap().1
            .split_once("pub unsafe fn after_frame(").unwrap().0;
        assert!(frame.contains("capture.pool.wants_sample(key, entry, tick)"));
        assert!(frame.contains("publish_capture_stage()"));
        assert!(live.contains("natives::stage_id()") && live.contains("natives::stage_form(id)"));
        assert!(live.contains("stage_word: CAPTURE_STAGE.load(Ordering::Acquire)"));
        let writer = include_str!("../../runtime/macros/replay_store.rs");
        assert!(writer.contains("saved.stage_key"));
        assert!(!writer.contains("CAPTURE_STAGE"));
        assert!(writer.contains("archive.save_with_stage("));
        let editor = include_str!("../../runtime/macros/replay_capture.rs");
        assert!(editor.contains("saved.stage_key"));
        assert!(editor.contains(".with_scenario(id.strip_prefix(\"saved:\").map(str::to_owned), stage_key)"));
    }

    fn capture_stage_follows_bound_record_not_latest_global_word() {
        use crate::engine::macros::handoff::{FixedReplayId, FixedReplayTitle, LiveArchive, LiveEvent};
        use crate::engine::macros::{LiveFrame, LiveInput, NativeRecordKey, PackedPose, StartState};
        let mut archive = LiveArchive::new();
        let frame = LiveFrame { input: LiveInput::default(), start: StartState::neutral(8, 0, 1.0),
            x: 0.0, y: 0.0, position_z: 0.0, speed_z: 0.0, body: 1, pose: PackedPose::NONE };
        let first = NativeRecordKey { generation: 1, index: 0 };
        let second = NativeRecordKey { generation: 2, index: 1 };
        let id = FixedReplayId::new("test").unwrap();
        let title = FixedReplayTitle::new(&[77]).unwrap();
        archive.apply(1, LiveEvent::Start { key: first }, 0);
        archive.apply(2, LiveEvent::Sample { key: first, entry: 0, tick: 0, sample: frame, stage_word: pack_stage((3, 0)) }, 0);
        archive.apply(3, LiveEvent::Finish { partial: false }, 0);
        archive.apply(4, LiveEvent::Bind { save: 1, key: first }, 0);
        archive.apply(5, LiveEvent::Start { key: second }, 0);
        archive.apply(6, LiveEvent::Sample { key: second, entry: 0, tick: 0, sample: frame, stage_word: pack_stage((5, 2)) }, 0);
        archive.apply(7, LiveEvent::Finish { partial: false }, 0);
        archive.apply(8, LiveEvent::Bind { save: 2, key: second }, 0);
        let later = archive.apply(9, LiveEvent::Commit { save: 2, id, title, miis: false }, 0).unwrap();
        let earlier = archive.apply(10, LiveEvent::Commit { save: 1, id, title, miis: false }, 0).unwrap();
        assert_eq!(earlier.stage_key, Some((3, 0)));
        assert_eq!(later.stage_key, Some((5, 2)));
    }

    fn editor_with_scenario_marks() -> crate::engine::macro_ui::clip_panel::ClipEditor {
        use crate::engine::macro_ui::clip_panel::ClipEditor;
        let mut editor = ClipEditor::new(scenario_session_with_later_move(), vec![IDS.ground]).unwrap()
            .with_scenario(Some("capture".into()), Some((3, 0)));
        let cache = Cache { frames: 40, key: (3, 0), sets: [
            vec![Mark { kind: Kind::OffStage, start: 0, len: 12 },
                Mark { kind: Kind::Juggle, start: 15, len: 12 }],
            vec![Mark { kind: Kind::LedgeTrap, start: 25, len: 12 }],
        ] }.to_json();
        let lines = lines();
        let (session, scenario) = editor.scenario_parts();
        scenario.staged(session, &IDS, &stage(&lines), (3, 0), Some(&cache)).unwrap();
        assert_eq!(scenario.phase(), Phase::Ready);
        editor
    }

    fn editor_steps_marks_in_role_order_and_uses_playhead() {
        use crate::engine::macro_ui::clip_panel::{ClipAction, Handle};
        let mut editor = editor_with_scenario_marks();
        let (marks, count) = editor.shown_marks();
        assert_eq!(count, 2);
        assert_eq!(marks[0], (0, 480, 0));
        assert_eq!(editor.view().move_text, "Off stage · mark 1 of 2 · 12 frames");
        editor.on_action(ClipAction::SelectIn);
        assert_ne!(editor.view().move_text, "Off stage · mark 1 of 2 · 12 frames");
        editor.on_action(ClipAction::StepMark { forward: true });
        assert_eq!((editor.view().handle, editor.view().cursor), (Handle::Playhead, 15));
        assert_eq!(editor.view().shown, Some(15));
        assert_eq!(editor.view().move_text, "Juggle · mark 2 of 2 · 12 frames");
        editor.on_action(ClipAction::StepMark { forward: true });
        assert_eq!(editor.view().cursor, 0, "wrap forward");
        editor.on_action(ClipAction::StepMark { forward: false });
        assert_eq!(editor.view().cursor, 15, "wrap backward");
        editor.on_action(ClipAction::NextFighter);
        assert_eq!(editor.shown_marks().1, 1);
        editor.on_action(ClipAction::StepMark { forward: true });
        assert_eq!(editor.view().cursor, 25);
        assert_eq!(editor.view().move_text, "Ledge trap · mark 1 of 1 · 12 frames");
    }

    fn editor_marks_are_only_for_the_opened_two_fighter_capture() {
        use crate::engine::macro_ui::clip_panel::ClipAction;
        let mut editor = editor_with_scenario_marks().with_previous(Some(scenario_session()));
        editor.on_action(ClipAction::ToggleCapture);
        assert_eq!(editor.shown_marks().1, 0);
        let cursor = editor.view().cursor;
        editor.on_action(ClipAction::StepMark { forward: true });
        assert_eq!(editor.view().cursor, cursor);
        editor.on_action(ClipAction::ToggleCapture);
        assert_eq!(editor.shown_marks().1, 2);
    }

    fn a_frame_setup_uses_the_mark_under_the_playhead_and_refuses_another_stage() {
        use crate::engine::macro_ui::clip_panel::ClipAction;
        use crate::model::edge_juggle::Drill;
        let mut editor = editor_with_scenario_marks().with_previous(Some(scenario_session()));
        assert_eq!(editor.frame_game(), Some(Drill::GuardEdge));
        assert!(!editor.frame_stage_blocked());
        editor.on_action(ClipAction::Nudge(12));
        assert_eq!(editor.frame_game(), None);
        editor.on_action(ClipAction::StepMark { forward: true });
        assert_eq!(editor.frame_game(), Some(Drill::Juggler));
        editor.on_action(ClipAction::NextFighter);
        editor.on_action(ClipAction::StepMark { forward: true });
        assert_eq!(editor.frame_game(), Some(Drill::LedgeTrap));
        editor.scenario_parts().1.refuse(Why::OtherStage);
        assert!(editor.frame_stage_blocked());
        assert_eq!(editor.view().scenario_notice, "");
        assert_eq!(editor.view().move_text, "No scenario marks: another stage");
        editor.on_action(ClipAction::ToggleCapture);
        assert!(!editor.frame_stage_blocked());
        assert_eq!(editor.frame_game(), None);
        editor.on_action(ClipAction::ToggleCapture);
        assert!(editor.frame_stage_blocked());
        editor.scenario_parts().1.refuse(Why::StageUnread);
        assert!(!editor.frame_stage_blocked());
    }

    fn editor_scenario_key_texts_and_composed_lines_fit() {
        use crate::engine::macro_ui::clip_panel::{clip_help, ClipEditor};
        use crate::engine::macro_ui::scrub_track::Pos;
        let mut editor = ClipEditor::new(scenario_session_with_later_move(), vec![IDS.ground]).unwrap()
            .with_scenario(Some("capture".into()), Some((3, 0)));
        let snap_hint = "Press ZL+Y to snap to the move start, then X to preview.";
        assert_eq!(clip_help(&editor.view(), "ZL/ZR", "ZL", 0).notice, snap_hint);
        for (why, text) in [
            (Why::OtherStage, "No scenario marks: another stage"),
            (Why::StageUnread, "No scenario marks: stage unreadable"),
            (Why::StageTooBig, "No scenario marks: stage unreadable"),
        ] {
            editor.scenario_parts().1.refuse(why);
            assert_eq!(clip_help(&editor.view(), "ZL/ZR", "ZL", 0).notice, snap_hint);
            assert_eq!(editor.view().move_text, text);
        }
        let ready = editor_with_scenario_marks();
        let mut view = ready.view();
        let help = clip_help(&view, "ZL/ZR", "ZL", 0);
        assert_eq!(help.notice, "Plus / Minus: scenario marks.");
        assert!(help.controls.contains("+/- marks. "));
        for line in [&help.primary, &help.controls, &help.notice, &view.move_text,
            &format!("{} {}", help.follow, help.notice)] {
            assert!(line.encode_utf16().count() <= 160, "{line}");
        }
        view.fighter_line = "fighter unavailable".into();
        assert_eq!(clip_help(&view, "ZL/ZR", "ZL", 0).notice, "fighter unavailable");
        view.fighter_line = "fighter loading".into();
        view.fighters = ["loading", ""];
        let loading = clip_help(&view, "ZL/ZR", "ZL", 0);
        assert_eq!(loading.primary, "fighter loading");
        assert_ne!(loading.notice, "Plus / Minus: scenario marks.");
        view.fighters = ["", ""];
        view.fighter_line.clear();
        view.pos = Pos::Off;
        assert_eq!(clip_help(&view, "ZL/ZR", "ZL", 0).notice, Pos::Off.text());
    }

    fn scenario_marks_use_heap_block_and_spare_rectangles() {
        use crate::engine::macro_ui::scrub_track::Block;
        use crate::model::panes;
        let block = Block::new();
        let mut marks = [(0, 0, 0); SHOWN];
        marks[0] = (10, 90, Kind::OffStage as u8);
        marks[1] = (100, 120, Kind::Juggle as u8);
        marks[2] = (140, 200, Kind::LedgeTrap as u8);
        block.set_marks(&marks, 3);
        assert_eq!(block.marks(), (marks, 3));
        block.set_marks(&marks, 0);
        assert_eq!(block.marks(), ([(0, 0, 0); SHOWN], 0));
        let first = 2 * crate::engine::macro_ui::clip_marks::SHOWN_MARKS;
        assert!(first + 2 * SHOWN <= 2 * panes::TILES);
        for i in first..first + 2 * SHOWN {
            let spec = panes::spec(panes::IDX_TILE_STRIPE + i);
            assert!(matches!(spec.kind, panes::Kind::Rect { .. }) && !spec.visible);
        }
        let worker = include_str!("../../runtime/macros/replay_capture.rs");
        assert!(worker.contains("editor.clip.shown_marks(); block.set_marks(&marks, count)"));
        let draw = include_str!("../../runtime/ui/view.rs");
        assert!(draw.contains("SLOT.with(|block| block.marks())"));
        assert!(draw.contains("2 * move_slots"));
        assert_eq!(panes::SCENARIO_COLOURS, [[240, 150, 40, 255], [70, 150, 255, 255], [170, 110, 240, 255]]);
    }

    fn scenario_every_notice_fits_the_composed_strip_line() {
        use crate::engine::macro_ui::clip_panel::{clip_help, Handle};
        let mut view = editor_with_scenario_marks().view();
        view.fighter_keys = true;
        for handle in [Handle::Playhead, Handle::In, Handle::Out] {
            view.handle = handle;
            view.scenario_notice = "Plus / Minus: scenario marks.";
            let help = clip_help(&view, "ZL or ZR", "ZL", 0);
            let composed = format!("{} {}", help.follow, help.notice);
            assert!(composed.encode_utf16().count() <= 160, "{composed}");
            assert!(help.controls.encode_utf16().count() <= 160, "{}", help.controls);
            let mut frame = crate::model::frame::Frame::new();
            crate::editors::clip::clip_frame(&view, "Fighter", 0, &mut frame);
            assert_eq!(frame.help[1].string_lossy(), composed);
        }
        for text in ["Finding scenario marks…", "No scenario marks: another stage",
            "No scenario marks: stage unreadable"] {
            assert!(text.len() <= 48, "{text}");
            view.move_text = text.into();
            assert!(view.move_text.encode_utf16().count() <= 160, "{text}");
            let mut frame = crate::model::frame::Frame::new();
            crate::editors::clip::clip_frame(&view, "Fighter", 0, &mut frame);
            assert_eq!(frame.rows[1].value.string_lossy(), text);
        }
    }

    fn scenario_move_line_shows_refusal_and_scanning() {
        use crate::engine::macro_ui::clip_panel::{clip_help, ClipEditor};
        let mut editor = ClipEditor::new(scenario_session_with_later_move(), vec![IDS.ground]).unwrap()
            .with_scenario(Some("capture".into()), Some((3, 0)));
        editor.note_fighters([Some(8), Some(18)], true);
        let fighter = editor.view().fighter_line;
        assert!(!fighter.is_empty());
        for (phase, text) in [
            (Phase::Copying, "Finding scenario marks…"),
            (Phase::Scanning, "Finding scenario marks…"),
            (Phase::Refused(Why::OtherStage), "No scenario marks: another stage"),
            (Phase::Refused(Why::StageUnread), "No scenario marks: stage unreadable"),
            (Phase::Refused(Why::StageTooBig), "No scenario marks: stage unreadable"),
        ] {
            editor.scenario_parts().1.phase = phase;
            let view = editor.view();
            assert_eq!(view.move_text, text);
            assert_eq!(clip_help(&view, "ZL/ZR", "ZL", 0).notice, fighter);
        }
        let source = include_str!("clip_panel.rs");
        for old in ["No scenario marks: this recording is from another stage.",
            "No scenario marks: this stage can't be read."] {
            assert!(!source.contains(old), "{old}");
        }
    }

    fn editor_without_move_marks() -> crate::engine::macro_ui::clip_panel::ClipEditor {
        use crate::engine::macro_ui::clip_panel::ClipEditor;
        let mut editor = ClipEditor::new(scenario_session(), vec![IDS.ground]).unwrap()
            .with_scenario(Some("capture".into()), Some((3, 0)));
        editor.note_fighters([Some(8), Some(18)], true);
        assert_eq!(editor.view().mark_total, 0);
        assert!(!editor.view().fighter_line.is_empty());
        editor
    }

    #[test]
    fn scenario_no_moves_other_stage() {
        let mut editor = editor_without_move_marks();
        editor.scenario_parts().1.phase = Phase::Refused(Why::OtherStage);
        assert_eq!(editor.view().move_text, "No scenario marks: another stage");
    }

    #[test]
    fn scenario_no_moves_stage_unreadable() {
        let mut editor = editor_without_move_marks();
        editor.scenario_parts().1.phase = Phase::Refused(Why::StageUnread);
        assert_eq!(editor.view().move_text, "No scenario marks: stage unreadable");
    }

    #[test]
    fn scenario_no_moves_copying() {
        let mut editor = editor_without_move_marks();
        editor.scenario_parts().1.phase = Phase::Copying;
        assert_eq!(editor.view().move_text, "Finding scenario marks…");
    }

    #[test]
    fn scenario_no_moves_scanning() {
        let mut editor = editor_without_move_marks();
        editor.scenario_parts().1.phase = Phase::Scanning;
        assert_eq!(editor.view().move_text, "Finding scenario marks…");
    }

    #[test]
    fn scenario_no_moves_ready_and_in_handle_keep_placeholder() {
        use crate::engine::macro_ui::clip_panel::ClipAction;
        let mut editor = editor_without_move_marks();
        editor.scenario_parts().1.phase = Phase::Ready;
        assert_eq!(editor.view().move_text, "No move marks yet: X previews and marks them");
        editor.scenario_parts().1.phase = Phase::Refused(Why::OtherStage);
        editor.on_action(ClipAction::SelectIn);
        assert_eq!(editor.view().move_text, "No move marks yet: X previews and marks them");
    }

    fn scenario_move_line_keeps_real_text_and_exclusions() {
        use crate::engine::macro_ui::clip_panel::{ClipAction, ClipEditor};
        use crate::engine::macros::MacroRecording;
        let mut session = scenario_session();
        session.tracks[0].frames[0].input.buttons = 1;
        let mut moved = ClipEditor::new(session, vec![IDS.ground]).unwrap()
            .with_scenario(Some("capture".into()), Some((3, 0)));
        let actual = moved.view().move_text;
        assert!(actual.starts_with("Start of "), "{actual}");
        moved.scenario_parts().1.refuse(Why::OtherStage);
        assert_eq!(moved.view().move_text, actual);

        let mut marked = editor_with_scenario_marks();
        let mut baseline = editor_with_scenario_marks();
        assert_eq!(marked.view().move_text, "Off stage · mark 1 of 2 · 12 frames");
        marked.on_action(ClipAction::Nudge(12));
        baseline.on_action(ClipAction::Nudge(12));
        assert_eq!(marked.view().move_text, "No move here");
        marked.scenario_parts().1.refuse(Why::OtherStage);
        marked.on_action(ClipAction::SelectIn);
        baseline.on_action(ClipAction::SelectIn);
        assert_eq!(marked.view().move_text, baseline.view().move_text);
        marked.on_action(ClipAction::SelectOut);
        baseline.on_action(ClipAction::SelectOut);
        assert_eq!(marked.view().move_text, baseline.view().move_text);

        let mut empty = ClipEditor::new(scenario_session(), vec![IDS.ground]).unwrap()
            .with_scenario(Some("capture".into()), Some((3, 0)));
        empty.scenario_parts().1.refuse(Why::OtherStage);
        assert_eq!(empty.view().move_text, "No scenario marks: another stage");

        let mut previous = ClipEditor::new(scenario_session_with_later_move(), vec![IDS.ground]).unwrap()
            .with_scenario(Some("capture".into()), Some((3, 0))).with_previous(Some(scenario_session_with_later_move()));
        previous.scenario_parts().1.refuse(Why::OtherStage);
        previous.on_action(ClipAction::ToggleCapture);
        assert_eq!(previous.view().move_text, "No move here");

        let session = scenario_session_with_later_move();
        let recording = MacroRecording::new("Test", "13.0.5", session.tracks[0].frames[0].start,
            session.tracks[0].frames.iter().map(|frame| frame.input).collect()).unwrap();
        let mut file = ClipEditor::macro_file(recording, true).unwrap();
        file.scenario_parts().1.refuse(Why::OtherStage);
        assert_eq!(file.view().move_text, "No move here");
        let mut single = scenario_session_with_later_move();
        single.tracks.pop();
        let mut one = ClipEditor::new(single, vec![IDS.ground]).unwrap();
        one.scenario_parts().1.refuse(Why::OtherStage);
        assert_eq!(one.view().move_text, "No move here");
    }

    fn scenario_plus_uses_the_raw_edge_before_modal_pause_suppression() {
        use crate::model::adapter::{Adapter, Style};
        use crate::model::menu::chord::Chord;
        use crate::model::chords::{self, logical};
        let mut adapter = Adapter::new();
        let plus = 1u16 << logical::PLUS;
        let poll = |adapter: &mut Adapter, held| adapter.poll(held, Style::Pro, false, false, [Chord(0); 2]);
        assert_eq!(poll(&mut adapter, chords::bit::PLUS).pressed, plus);
        assert_eq!(poll(&mut adapter, chords::bit::PLUS).pressed, 0, "a hold does not repeat");
        assert_eq!(poll(&mut adapter, 0).pressed, 0);
        assert_eq!(poll(&mut adapter, chords::bit::PLUS).pressed, plus);
        assert_eq!(chords::modal_plus(0, [chords::bit::PLUS, 0, chords::bit::PLUS, 0]),
                   (chords::bit::PLUS, [0, chords::bit::PLUS, 0, 0]));
        let hook = include_str!("../../runtime/features/input_delay.rs");
        assert!(hook.find("ui::input::on_p1_poll(origin, state)").unwrap() < hook.find("chords::on_poll(controller, out, Some(origin))").unwrap());
        let input = include_str!("../../runtime/ui/input.rs");
        assert!(input.contains("step.pressed == 1 << crate::model::chords::logical::PLUS"));
        assert!(input.contains("post_editor_press(origin, buttons, style.is_gamecube(), bit::PLUS)"));
        let editor = include_str!("../../runtime/macros/replay_capture.rs");
        assert!(editor.contains("p.plus() { Some(ClipAction::StepMark { forward: true }) }"));
        assert!(editor.contains("p.minus() { Some(ClipAction::StepMark { forward: false }) }"));
    }

    fn scenario_cache_limits_reach_the_worker() {
        let session = scenario_session();
        let lines = lines();
        let marks = (0..=MAX_MARKS).map(|i| format!("[0,{i},1]")).collect::<Vec<_>>().join(",");
        let oversized_set = format!(r#"{{"schema_version":1,"detector":2,"frames":40,"stage":3,"form":0,"sets":[[],[{marks}]]}}"#);
        for cached in [oversized_set, " ".repeat(Cache::MAX_BYTES + 1)] {
            let mut state = Scenario::new(&session, Some("abc".into()), Some((3, 0)));
            state.staged(&session, &IDS, &stage(&lines), (3, 0), Some(&cached)).unwrap();
            assert_eq!(state.phase(), Phase::Scanning);
            assert!(state.marks(0).is_empty() && state.marks(1).is_empty());
        }
        let worker = include_str!("../../runtime/macros/scenario_scan.rs");
        assert!(worker.contains("store::read_bounded("));
        assert!(worker.contains("Cache::MAX_BYTES as u64"));
        assert!(worker.contains("scenario.staged(session, &ids, &stage, key, cached.as_deref())"));
        let store = include_str!("../store.rs");
        assert!(store.contains(".take(max.saturating_add(1))"));
    }

    fn scenario_swapping_track_roles_swaps_sets() {
        let session = scenario_session();
        let mut swapped = session.clone();
        swapped.tracks.swap(0, 1);
        let lines = lines();
        let mut original = Scenario::new(&session, None, Some((3, 0)));
        let mut reversed = Scenario::new(&swapped, None, Some((3, 0)));
        original.staged(&session, &IDS, &stage(&lines), (3, 0), None).unwrap();
        reversed.staged(&swapped, &IDS, &stage(&lines), (3, 0), None).unwrap();
        original.advance(&session, &IDS, &stage(&lines), 100).unwrap();
        reversed.advance(&swapped, &IDS, &stage(&lines), 100).unwrap();
        assert_eq!(original.marks(0), reversed.marks(1));
        assert_eq!(original.marks(1), reversed.marks(0));
    }

    fn scenario_stops_at_the_shorter_track() {
        let mut session = scenario_session();
        session.tracks[1].frames.truncate(25);
        let lines = lines();
        let mut state = Scenario::new(&session, Some("abc".into()), Some((3, 0)));
        state.staged(&session, &IDS, &stage(&lines), (3, 0), None).unwrap();
        let json = state.advance(&session, &IDS, &stage(&lines), 100).unwrap().unwrap();
        assert_eq!(state.marks(0), [mark(Kind::OffStage, 0, 20)]);
        assert!(state.marks(1).is_empty());
        assert!(Cache::from_json(&json, 25, (3, 0)).is_some());
    }

    fn scenario_copy_is_heap_owned_gated_and_nonblocking() {
        use crate::engine::macro_ui::scrub_track::{Block, Slot};
        let block = Block::new();
        assert_eq!(block.stage.lock().state, CopyState::Wanted);
        assert!(!block.stage_active());
        assert!(!block.stage_owned());
        assert!(!block.set_stage_owned(true));
        assert!(block.stage_owned());
        assert!(block.set_stage_owned(false));
        assert!(!block.stage_owned());
        block.set_stage_active(true);
        let slot = Slot::new();
        assert!(slot.publish(block).is_ok());
        slot.close();
        assert!(slot.empty());
        let frame = include_str!("../../runtime/features/scrub_hold.rs");
        let frame = frame.split_once("pub(super) unsafe fn frame(").unwrap().1
            .split_once("unsafe fn other_body(").unwrap().0;
        assert!(frame.find("!practice::enabled() || !practice::owned()").unwrap() < frame.find("SLOT.with(").unwrap());
        assert!(frame.find("if slot == 0 { super::scenario_copy::frame(block, accessor); }").unwrap()
            < frame.find("block.holds.try_lock()").unwrap());
        let copy = include_str!("../../runtime/features/scenario_copy.rs");
        assert!(copy.contains("block.stage.try_lock()"));
        assert!(!copy.contains(".lock()"));
        assert!(!copy.contains("Box::") && !copy.contains("Vec::") && !copy.contains("String::")
            && !copy.contains("format!("));
        assert!(copy.contains("super::tech_surfaces::blast_bounds()"));
        assert!(copy.contains("natives::camera_limit_range()"));
        assert!(copy.contains("natives::stage_id()") && copy.contains("natives::stage_form(id)"));
        assert!(copy.contains(".step(&mut probe, 24, lines, len)"));
        assert!(copy.contains("if !block.set_stage_owned(true) { crate::runtime::ui::worker::wake(); }"));
        let practice = include_str!("../../runtime/lobby/training/practice.rs");
        assert!(practice.contains("block.set_stage_owned(false)"));
        for name in ["pub fn forget()", "pub fn retire()"] {
            let body = practice.split_once(name).unwrap().1.split_once('}').unwrap().0;
            assert!(body.contains("clear_scenario_lease()"));
        }
        let departed = practice.split_once("pub fn scene_departed()").unwrap().1.split_once('}').unwrap().0;
        assert!(departed.contains("crate::runtime::scene::poll(false)") && departed.contains("forget()"));
    }

    fn scenario_worker_uses_bounded_cache_and_keeps_the_scan_awake() {
        let worker = include_str!("../../runtime/macros/scenario_scan.rs");
        assert!(worker.contains("fact_practice_enabled()"));
        assert!(worker.contains("block.stage_owned()"));
        assert!(!worker.contains("training::practice::owned()"));
        assert!(worker.contains("store::read_bounded("));
        assert!(worker.contains("Cache::MAX_BYTES as u64"));
        assert!(worker.contains("scenario.advance(session, &ids, &stage, 512)"));
        assert!(worker.contains("crate::runtime::ui::worker::wake()"));
        assert!(worker.contains("store::write_replace"));
        assert!(worker.contains("scenario::cache_of(&name, capture)"));
        assert!(worker.contains("store::CatalogListing::open(&dir)"));
        let capture = include_str!("../../runtime/macros/replay_capture.rs");
        let service = capture.split_once("fn scrub_service() {").unwrap().1
            .split_once("fn hold_play(").unwrap().0;
        assert!(service.contains("super::scenario_scan::service(&mut editor.clip, block);"));
        assert!(capture.contains("super::scenario_scan::delete(id);"));
        assert!(capture.contains(".with_scenario(id.strip_prefix(\"saved:\").map(str::to_owned),"));
    }

    #[test]
    fn case_table() {
        crate::test_table::run(&[
            ("a_frame_cannot_qualify_for_two_scenario_rules", a_frame_cannot_qualify_for_two_scenario_rules as fn()),
            ("off_requires_air", off_requires_air as fn()),
            ("off_requires_the_other_not_ko", off_requires_the_other_not_ko as fn()),
            ("off_requires_player_ground", off_requires_player_ground as fn()),
            ("off_requires_open_or_under", off_requires_open_or_under as fn()),
            ("off_requires_a_floor_run", off_requires_a_floor_run as fn()),
            ("off_requires_a_ledge_on_the_other_side", off_requires_a_ledge_on_the_other_side as fn()),
            ("off_requires_nearness_to_the_ledge", off_requires_nearness_to_the_ledge as fn()),
            ("ledge_requires_cliff", ledge_requires_cliff as fn()),
            ("ledge_requires_player_ground", ledge_requires_player_ground as fn()),
            ("ledge_requires_a_floor_run", ledge_requires_a_floor_run as fn()),
            ("ledge_requires_an_open_side_ledge", ledge_requires_an_open_side_ledge as fn()),
            ("ledge_requires_reach", ledge_requires_reach as fn()),
            ("battlefield_hero_hang_is_a_ledge_trap", battlefield_hero_hang_is_a_ledge_trap as fn()),
            ("battlefield_kirby_and_mario_hangs_are_ledge_traps", battlefield_kirby_and_mario_hangs_are_ledge_traps as fn()),
            ("battlefield_mirrored_hero_hang_is_a_ledge_trap", battlefield_mirrored_hero_hang_is_a_ledge_trap as fn()),
            ("battlefield_nonsense_hang_is_not_a_ledge_trap", battlefield_nonsense_hang_is_not_a_ledge_trap as fn()),
            ("ledge_requires_the_opponents_own_floor_run", ledge_requires_the_opponents_own_floor_run as fn()),
            ("ledge_requires_nearness", ledge_requires_nearness as fn()),
            ("juggle_requires_air", juggle_requires_air as fn()),
            ("juggle_requires_a_hitstun_tumble_or_fall", juggle_requires_a_hitstun_tumble_or_fall as fn()),
            ("juggle_requires_player_not_ko", juggle_requires_player_not_ko as fn()),
            ("juggle_requires_player_lower", juggle_requires_player_lower as fn()),
            ("juggle_requires_sideways_reach", juggle_requires_sideways_reach as fn()),
            ("juggle_requires_other_below_camera", juggle_requires_other_below_camera as fn()),
            ("juggle_requires_over_stage", juggle_requires_over_stage as fn()),
            ("juggle_requires_twenty_units_above_the_nearest_platform", juggle_requires_twenty_units_above_the_nearest_platform as fn()),
            ("juggle_requires_the_first_line_to_be_standable", juggle_requires_the_first_line_to_be_standable as fn()),
            ("off_stage_clauses_and_under_stage", off_stage_clauses_and_under_stage as fn()),
            ("ledge_trap_clauses_and_distance_boundary", ledge_trap_clauses_and_distance_boundary as fn()),
            ("juggle_clauses_and_platform_height", juggle_clauses_and_platform_height as fn()),
            ("unresolved_and_nonfinite_inputs_never_match", unresolved_and_nonfinite_inputs_never_match as fn()),
            ("cheap_filters_precede_stage_reads", cheap_filters_precede_stage_reads as fn()),
            ("runs_bridge_gaps_split_breaks_and_drop_short_runs", runs_bridge_gaps_split_breaks_and_drop_short_runs as fn()),
            ("only_256_marks_are_kept", only_256_marks_are_kept as fn()),
            ("body_is_the_capture_frame_position_and_state", body_is_the_capture_frame_position_and_state as fn()),
            ("sliced_scan_equals_one_scan", sliced_scan_equals_one_scan as fn()),
            ("scan_splits_at_breaks_and_missing_track_frames", scan_splits_at_breaks_and_missing_track_frames as fn()),
            ("fit_uses_key_or_nine_tenths_of_ground_samples", fit_uses_key_or_nine_tenths_of_ground_samples as fn()),
            ("cache_round_trips_and_rejects_incompatible_records", cache_round_trips_and_rejects_incompatible_records as fn()),
            ("old_detector_cache_is_refused", old_detector_cache_is_refused as fn()),
            ("shown_under_step_and_text", shown_under_step_and_text as fn()),
            ("sweep_finds_lines_in_slices_and_matches_geometry", sweep_finds_lines_in_slices_and_matches_geometry as fn()),
            ("sweep_discovers_joined_narrow_lines_and_reports_unread", sweep_discovers_joined_narrow_lines_and_reports_unread as fn()),
            ("sweep_skips_vertical_lines_and_reaches_what_is_below", sweep_skips_vertical_lines_and_reaches_what_is_below as fn()),
            ("sweep_capacity_is_the_callers_buffer", sweep_capacity_is_the_callers_buffer as fn()),
            ("scenario_is_off_unless_exactly_two_tracks", scenario_is_off_unless_exactly_two_tracks as fn()),
            ("scenario_refuses_a_different_stage_before_trying_cache", scenario_refuses_a_different_stage_before_trying_cache as fn()),
            ("scenario_uses_valid_cache_and_rejects_stale_cache", scenario_uses_valid_cache_and_rejects_stale_cache as fn()),
            ("scenario_slices_both_roles_and_returns_json_once", scenario_slices_both_roles_and_returns_json_once as fn()),
            ("scenario_keeps_only_two_bounded_role_sets", scenario_keeps_only_two_bounded_role_sets as fn()),
            ("capture_stage_word_round_trips_and_zero_is_unknown", capture_stage_word_round_trips_and_zero_is_unknown as fn()),
            ("capture_stage_header_round_trips_and_old_header_is_none", capture_stage_header_round_trips_and_old_header_is_none as fn()),
            ("capture_stage_wiring_is_owned_by_the_record_and_writer", capture_stage_wiring_is_owned_by_the_record_and_writer as fn()),
            ("capture_stage_follows_bound_record_not_latest_global_word", capture_stage_follows_bound_record_not_latest_global_word as fn()),
            ("editor_steps_marks_in_role_order_and_uses_playhead", editor_steps_marks_in_role_order_and_uses_playhead as fn()),
            ("editor_marks_are_only_for_the_opened_two_fighter_capture", editor_marks_are_only_for_the_opened_two_fighter_capture as fn()),
            ("a_frame_setup_uses_the_mark_under_the_playhead_and_refuses_another_stage", a_frame_setup_uses_the_mark_under_the_playhead_and_refuses_another_stage as fn()),
            ("editor_scenario_key_texts_and_composed_lines_fit", editor_scenario_key_texts_and_composed_lines_fit as fn()),
            ("scenario_marks_use_heap_block_and_spare_rectangles", scenario_marks_use_heap_block_and_spare_rectangles as fn()),
            ("scenario_every_notice_fits_the_composed_strip_line", scenario_every_notice_fits_the_composed_strip_line as fn()),
            ("scenario_move_line_shows_refusal_and_scanning", scenario_move_line_shows_refusal_and_scanning as fn()),
            ("scenario_move_line_keeps_real_text_and_exclusions", scenario_move_line_keeps_real_text_and_exclusions as fn()),
            ("scenario_plus_uses_the_raw_edge_before_modal_pause_suppression", scenario_plus_uses_the_raw_edge_before_modal_pause_suppression as fn()),
            ("scenario_cache_limits_reach_the_worker", scenario_cache_limits_reach_the_worker as fn()),
            ("scenario_swapping_track_roles_swaps_sets", scenario_swapping_track_roles_swaps_sets as fn()),
            ("scenario_stops_at_the_shorter_track", scenario_stops_at_the_shorter_track as fn()),
            ("scenario_copy_is_heap_owned_gated_and_nonblocking", scenario_copy_is_heap_owned_gated_and_nonblocking as fn()),
            ("scenario_worker_uses_bounded_cache_and_keeps_the_scan_awake", scenario_worker_uses_bounded_cache_and_keeps_the_scan_awake as fn()),
        ]);
    }
    }
}
