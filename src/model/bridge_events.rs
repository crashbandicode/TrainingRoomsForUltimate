use core::fmt::Write;
use std::collections::VecDeque;

pub use crate::model::adapter::Direction;

/// The bridge's `StateApiV1` event limit (ssbu-hw-bridge `state::EVENT_MAX`): a longer text is refused, never cut.
pub const EVENT_MAX: usize = 240;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Hold { dir: Direction, polls: u32, fires: u32, jump: bool },
    RoomChange { row: i32, index: u32 },
    RoomApplied { partners: u32, behavior: u32 },
}

impl Event {
    pub fn text(self) -> String {
        match self {
            Self::Hold { dir, polls, fires, jump } => {
                let dir = match dir {
                    Direction::Up => "up",
                    Direction::Right => "right",
                    Direction::Down => "down",
                    Direction::Left => "left",
                };
                format!("hold dir={dir} polls={polls} fires={fires} jump={}", u8::from(jump))
            }
            Self::RoomChange { row, index } => format!("room.panel row={row} index={index}"),
            Self::RoomApplied { partners, behavior } => format!("room.panel applied partners={partners} behavior={behavior}"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clip {
    pub ctx: &'static str,
    pub total: u32,
    pub start: u32,
    pub end: u32,
    pub cursor: u32,
    pub playing: bool,
    pub handle: &'static str,
    pub running: bool,
    /// Where a preview plays: `p1`, `cpu`, or `none` for a source with no preview.
    pub target: &'static str,
    /// Every mark of the take, and the mark at or nearest the cursor.
    pub marks: u32,
    pub mark: Option<(u32, Option<u32>)>,
    pub text: MoveText,
    /// The scrub's position state (`scrub_track::Pos::word`); written only when it is not `none`.
    pub pos: &'static str,
    pub pose: [&'static str; 2],
    pub fighter: [&'static str; 2],
}

/// The strip's move text on a `clip` line: at most 48 bytes, cut at a character; a quote, a backslash or a control
/// character is written as an apostrophe, so the quoted value never needs an escape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MoveText { bytes: [u8; 48], len: u8 }

impl MoveText {
    pub fn new(text: &str) -> Self {
        let mut out = Self { bytes: [0; 48], len: 0 };
        for c in text.chars() {
            let c = if c == '"' || c == '\\' || c.is_control() { '\'' } else { c };
            let mut buffer = [0u8; 4];
            let unit = c.encode_utf8(&mut buffer).as_bytes();
            let at = usize::from(out.len);
            if at + unit.len() > out.bytes.len() { break; }
            out.bytes[at..at + unit.len()].copy_from_slice(unit);
            out.len += unit.len() as u8;
        }
        out
    }

    pub fn as_str(&self) -> &str { core::str::from_utf8(&self.bytes[..usize::from(self.len)]).unwrap_or("") }
}

impl Clip {
    fn line(self, pos: bool, fighters: bool, move_text: bool) -> String {
        let mut line = format!("clip ctx={} total={} in={} out={} cursor={} playing={} handle={} running={}",
            self.ctx, self.total, self.start, self.end, self.cursor, u8::from(self.playing), self.handle, u8::from(self.running));
        if pos && !matches!(self.pos, "" | "none") {
            let _ = write!(line, " pos={}", self.pos);
        }
        if fighters && !self.fighter[0].is_empty() {
            let _ = write!(line, " pose.p1={} pose.cpu={} fighter.p1={} fighter.cpu={}",
                self.pose[0], self.pose[1], self.fighter[0], self.fighter[1]);
        }
        let _ = write!(line, " target={} marks={} mark=", self.target, self.marks);
        let _ = match self.mark {
            Some((start, Some(end))) => write!(line, "{start}-{end}"),
            Some((start, None)) => write!(line, "{start}-none"),
            None => line.write_str("none"),
        };
        if move_text { let _ = write!(line, " move=\"{}\"", self.text.as_str()); }
        line
    }

    pub fn text(self) -> String { self.line(true, true, true) }

    pub fn lines(self) -> (String, Option<String>) {
        let text = self.text();
        if text.len() <= EVENT_MAX { return (text, None); }
        let mut pos = !matches!(self.pos, "" | "none");
        let mut fighters = !self.fighter[0].is_empty();
        let mut move_text = true;
        let main = loop {
            let line = self.line(pos, fighters, move_text);
            if line.len() <= EVENT_MAX { break line; }
            if move_text { move_text = false; }
            else if fighters { fighters = false; }
            else if pos { pos = false; }
            else { break line; }
        };
        let mut more = format!("clip.more cursor={}", self.cursor);
        if !pos && !matches!(self.pos, "" | "none") { let _ = write!(more, " pos={}", self.pos); }
        if !fighters && !self.fighter[0].is_empty() {
            let _ = write!(more, " pose.p1={} pose.cpu={} fighter.p1={} fighter.cpu={}",
                self.pose[0], self.pose[1], self.fighter[0], self.fighter[1]);
        }
        if !move_text { let _ = write!(more, " move=\"{}\"", self.text.as_str()); }
        (main, Some(more))
    }
}

#[derive(Default)]
pub struct ClipSeen {
    seen: Option<Clip>,
    stage: u8,
    skipped: u32,
}

impl ClipSeen {
    pub fn send(&mut self, current: Option<Clip>, mut send: impl FnMut(&str) -> i32) {
        if current != self.seen {
            if self.stage != 0 { self.skipped = self.skipped.saturating_add(1); }
            self.seen = current;
            self.stage = 1;
        }
        if self.stage == 0 { return; }
        if self.skipped != 0 {
            if send(&format!("clip lost={}", self.skipped)) != 0 { return; }
            self.skipped = 0;
        }
        let (main, more) = self.seen.map_or_else(|| ("clip closed".to_string(), None), Clip::lines);
        if self.stage == 1 {
            if send(&main) != 0 { return; }
            self.stage = if more.is_some() { 2 } else { 0 };
        }
        if self.stage == 2 {
            if let Some(more) = more {
                if send(&more) == 0 { self.stage = 0; }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fed {
    pub p1: u32,
    pub cpu: u32,
    pub run: [u32; 2],
    pub preview: bool,
    pub hides: bool,
}

pub struct FedText {
    bytes: [u8; 96],
    len: usize,
}

impl FedText {
    pub const fn new() -> Self { Self { bytes: [0; 96], len: 0 } }
    pub fn as_str(&self) -> &str { core::str::from_utf8(&self.bytes[..self.len]).unwrap_or("") }
}

impl Default for FedText {
    fn default() -> Self { Self::new() }
}

impl core::fmt::Write for FedText {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let n = s.len().min(self.bytes.len() - self.len);
        self.bytes[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
        self.len += n;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FedSeen {
    seen: Fed,
    unsent: bool,
    late: u32,
}

impl FedSeen {
    pub fn skip(&mut self) { self.late = self.late.saturating_add(1); }

    pub fn sample(&mut self, now: Fed, mut send: impl FnMut(&str) -> i32) {
        if now != self.seen {
            self.seen = now;
            self.unsent = true;
        }
        if !self.unsent { self.late = 0; return; }
        if self.late != 0 {
            let mut text = FedText::new();
            let _ = write!(text, "fed lost={}", self.late);
            if send(text.as_str()) != 0 {
                self.late = self.late.saturating_add(1);
                return;
            }
            self.late = 0;
        }
        let mut text = FedText::new();
        let _ = write!(text, "fed p1={} cpu={} run.p1={} run.cpu={} preview={} hides={}", self.seen.p1, self.seen.cpu, self.seen.run[0], self.seen.run[1], u8::from(self.seen.preview), u8::from(self.seen.hides));
        if send(text.as_str()) == 0 { self.unsent = false; } else { self.late = 1; }
    }

    pub fn words(self) -> [u64; 3] {
        [u64::from(self.seen.p1) << 32 | u64::from(self.seen.cpu),
            u64::from(self.seen.run[0]) << 32 | u64::from(self.seen.run[1]),
            u64::from(self.late) << 32 | u64::from(self.seen.preview) | u64::from(self.seen.hides) << 1 | u64::from(self.unsent) << 2]
    }

    pub fn from_words(words: [u64; 3]) -> Self {
        Self {
            seen: Fed { p1: (words[0] >> 32) as u32, cpu: words[0] as u32, run: [(words[1] >> 32) as u32, words[1] as u32], preview: words[2] & 1 != 0, hides: words[2] & 2 != 0 },
            unsent: words[2] & 4 != 0,
            late: (words[2] >> 32) as u32,
        }
    }
}

#[derive(Default)]
pub struct Outbox {
    entries: VecDeque<(Event, u64)>,
    lost: u64,
}

impl Outbox {
    pub fn accept(&mut self, event: Event, now_ms: u64) {
        if self.entries.len() == 16 {
            self.entries.pop_front();
            self.lost(1);
        }
        self.entries.push_back((event, now_ms));
    }

    pub fn lost(&mut self, count: u32) {
        self.lost = self.lost.saturating_add(u64::from(count));
    }

    pub fn flush(&mut self, now_ms: u64, mut send: impl FnMut(&str) -> i32) {
        loop {
            while self.entries.front().is_some_and(|(_, at)| now_ms.saturating_sub(*at) > 2000) {
                self.entries.pop_front();
                self.lost(1);
            }
            if self.lost != 0 {
                if send(&format!("events lost={}", self.lost)) != 0 { return; }
                self.lost = 0;
            }
            let Some((event, _)) = self.entries.front().copied() else { return };
            if send(&event.text()) != 0 { return; }
            self.entries.pop_front();
        }
    }
}

#[cfg(test)]
#[path = "bridge_events_tests.rs"]
mod tests;
