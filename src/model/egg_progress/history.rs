//! A streaming view of one fighter's append-only CSV. Session number, not wall clock, orders runs.
use super::{Hitbox, Rule, Sample, Series, TraceKey, View, CELL_NAMES, MAX_TARGETS};
use std::{collections::VecDeque, fmt, io::{self, BufRead, Write}, str::FromStr};

impl fmt::Display for Hitbox {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Any => f.write_str("any"), Self::Unassigned => f.write_str("unassigned"),
            Self::Trace(k) => write!(f, "{}:{:x}:{}:{}:{:x}:{}", k.kind, k.motion, k.slot, k.part, k.line, k.ordinal),
        }
    }
}
impl FromStr for Hitbox {
    type Err = &'static str;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if s == "any" { return Ok(Self::Any); }
        if s == "unassigned" { return Ok(Self::Unassigned); }
        let parse = || {
            let mut v = s.split(':');
            let key = TraceKey { kind: v.next()?.parse().ok()?, motion: u64::from_str_radix(v.next()?, 16).ok()?,
                slot: v.next()?.parse().ok()?, part: v.next()?.parse().ok()?, line: u64::from_str_radix(v.next()?, 16).ok()?,
                ordinal: v.next()?.parse().ok()? };
            (v.next().is_none() && key == key.selection()).then_some(Self::Trace(key))
        };
        parse().ok_or("invalid hitbox key")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Filter { pub fighter: i32, pub rule: Rule, pub hitbox: Option<Hitbox>, pub view: View }

fn median(values: &mut [f64]) -> Option<f64> {
    if values.is_empty() { return None; }
    let n = values.len();
    let (lower, &mut upper, _) = values.select_nth_unstable_by(n / 2, f64::total_cmp);
    if n % 2 == 1 { Some(upper) } else { Some((lower.iter().copied().fold(0., f64::max) + upper) / 2.) }
}

#[derive(Debug, Default)]
pub struct Chart {
    pub recent: VecDeque<(u64, f64)>, pub first: Vec<f64>, pub best: Option<f64>,
}
impl Chart {
    pub fn baseline(&self) -> Option<f64> {
        let mut first = [0.0; 5];
        let n = self.first.len().min(first.len());
        first[..n].copy_from_slice(&self.first[..n]);
        median(&mut first[..n])
    }
}

pub struct Trend { filter: Filter, id: Option<u64>, values: Vec<f64>, chart: Chart }

impl Trend {
    pub fn new(filter: Filter) -> Self { Self { filter, id: None, values: Vec::new(), chart: Chart::default() } }

    pub fn target(&mut self, id: u64, series: Series, sample: Sample, enabled: bool) -> io::Result<()> {
        if self.id != Some(id) {
            if self.id.is_some_and(|last| last >= id) { return Err(invalid()); }
            self.close();
            self.id = Some(id);
        }
        if series.fighter == self.filter.fighter && series.rule == self.filter.rule && self.filter.hitbox.is_none_or(|k| k == series.hitbox) {
            if let Some(v) = sample.value(self.filter.view, enabled) {
                if self.values.len() == MAX_TARGETS { return Err(invalid()); }
                self.values.push(v);
            }
        }
        Ok(())
    }

    fn close(&mut self) {
        if let Some((id, m)) = self.id.zip(median(&mut self.values)) {
            self.chart.best = Some(self.chart.best.map_or(m, |b| match self.filter.view { View::Speed => b.min(m), View::Accuracy => b.max(m) }));
            if self.chart.recent.len() == 20 { self.chart.recent.pop_front(); }
            self.chart.recent.push_back((id, m));
            if self.chart.first.len() < 5 { self.chart.first.push(m); }
        }
        self.values.clear();
    }
    pub fn finish(mut self) -> Chart { self.close(); self.chart }
}

const COLUMNS: [&str; 17] = ["session", "target", "start_utc_epoch_s", "fighter", "rule", "hitbox", "trace_number", "cell",
    "frames", "expired", "accuracy_tracked", "valid_hits", "wrong_hits", "truncated", "omitted_nonlocal", "incomplete", "display_name"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CsvRow<'a> {
    pub session: u64, pub target: u32, pub date: Option<u64>, pub series: Series, pub number: Option<u32>, pub cell: u8,
    pub sample: Sample, pub accuracy: bool, pub incomplete: bool, pub truncated: bool, pub omitted: u64, pub name: &'a str,
}

pub fn header(w: &mut impl Write) -> io::Result<()> { writeln!(w, "{}\r", COLUMNS.join(",")) }

impl Rule {
    fn tag(self) -> &'static str { match self { Self::Any => "any", Self::Selected => "selected", Self::Quiz => "quiz" } }
    fn parse_tag(tag: &str) -> Option<Self> { match tag { "any" => Some(Self::Any), "selected" => Some(Self::Selected), "quiz" => Some(Self::Quiz), _ => None } }
}

// A JSON key is the three CSV identity fields, in CSV order. The lottery uses typed keys and
// never formats or allocates one in simulation.
impl fmt::Display for Series {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { write!(f, "{},{},{}", self.fighter, self.rule.tag(), self.hitbox) }
}

impl serde::Serialize for Series {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> { s.collect_str(self) }
}
impl<'de> serde::Deserialize<'de> for Series {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = <String as serde::Deserialize>::deserialize(d)?;
        let parse = || {
            let mut key = text.splitn(3, ',');
            let s = Self { fighter: key.next()?.parse().ok()?, rule: Rule::parse_tag(key.next()?)?, hitbox: key.next()?.parse().ok()? };
            s.valid().then_some(s)
        };
        parse().ok_or_else(|| serde::de::Error::custom("invalid series key"))
    }
}

/// With no exportable targets a single metadata record carries the date and the actual omission
/// count. It advances the session number but is never passed to either sample consumer.
pub fn empty_session(w: &mut impl Write, session: u64, date: Option<u64>, fighter: i32, rule: Rule, omitted: u64) -> io::Result<()> {
    prefix(w, session, 0, date, fighter, rule)?;
    writeln!(w, ",,,,,,,,0,{omitted},,\"\"\r")
}

fn prefix(w: &mut impl Write, session: u64, target: u32, date: Option<u64>, fighter: i32, rule: Rule) -> io::Result<()> {
    write!(w, "{session},{target},")?;
    if let Some(t) = date { write!(w, "{t}")?; }
    write!(w, ",{fighter},{},", rule.tag())
}

impl CsvRow<'_> {
    pub fn write(&self, w: &mut impl Write) -> io::Result<()> {
        let s = self.series;
        let cell = CELL_NAMES.get(usize::from(self.cell)).ok_or_else(invalid)?;
        prefix(w, self.session, self.target, self.date, s.fighter, s.rule)?;
        write!(w, "{},", s.hitbox)?;
        if let Some(n) = self.number { write!(w, "{n}")?; }
        write!(w, ",{cell},{},{},{},", self.sample.frames, u8::from(self.sample.expired), u8::from(self.accuracy))?;
        if self.accuracy { write!(w, "{},{}", u8::from(!self.sample.expired), self.sample.wrong)?; } else { w.write_all(b",")?; }
        write!(w, ",{},{},{},\"", u8::from(self.truncated), self.omitted, u8::from(self.incomplete))?;
        for (i, part) in self.name.split('"').enumerate() {
            if i != 0 { w.write_all(b"\"\"")?; }
            w.write_all(part.as_bytes())?;
        }
        w.write_all(b"\"\r\n")
    }
}

fn invalid() -> io::Error { io::Error::new(io::ErrorKind::InvalidData, "Invalid Eggs-ercise CSV") }

/// Salvage numbering only. A broken schema or torn last caption does not erase a legible row
/// prefix. Never interpret a physical newline in a quoted caption as another session.
pub(super) fn tail_session(mut r: impl BufRead) -> io::Result<u64> {
    let (mut last, mut id, mut numeric, mut prefix, mut quoted) = (0, 0u64, true, true, false);
    loop {
        let buf = r.fill_buf()?; if buf.is_empty() { break; }
        let n = buf.len();
        for &b in buf {
            if b == b'\n' && !quoted { id = 0; numeric = true; prefix = true; continue; }
            if prefix {
                if b == b',' { if numeric && id != 0 { last = last.max(id); } prefix = false; }
                else if numeric && b.is_ascii_digit() { match id.checked_mul(10).and_then(|v| v.checked_add(u64::from(b - b'0'))) { Some(v) => id = v, None => numeric = false } }
                else { numeric = false; }
            }
            if b == b'"' { quoted = !quoted; }
        }
        r.consume(n);
    }
    Ok(last)
}

/// Parse one record, including commas, double quotes and newlines in a display label. No full-file
/// or full-line buffer. The machine fields fit in the width of the longest possible machine key.
/// Only retain the UI caption's 64 UTF-16 units worth of UTF-8 bytes; longer labels still scan.
struct Fields { bytes: [Vec<u8>; COLUMNS.len()], label_clipped: bool }
impl Fields {
    fn new() -> Self { Self { bytes: Default::default(), label_clipped: false } }
    fn push(&mut self, col: usize, b: u8) -> io::Result<()> {
        const KEY_WIDTH: usize = "-2147483648:ffffffffffffffff:255:255:ffffffffffffffff:4294967295".len();
        let field = &mut self.bytes[col];
        if col == COLUMNS.len() - 1 && field.len() == 3 * 64 { self.label_clipped = true; }
        else if col < COLUMNS.len() - 1 && field.len() == KEY_WIDTH { return Err(invalid()); }
        else { field.push(b); }
        Ok(())
    }
    fn text(&self, i: usize) -> io::Result<&str> {
        std::str::from_utf8(&self.bytes[i]).or_else(|e| {
            if i == COLUMNS.len() - 1 && self.label_clipped && e.error_len().is_none() {
                std::str::from_utf8(&self.bytes[i][..e.valid_up_to()])
            } else { Err(e) }
        }).map_err(|_| invalid())
    }
    fn parse<T: FromStr>(&self, i: usize) -> io::Result<T> { self.text(i)?.parse().map_err(|_| invalid()) }
    fn optional<T: FromStr>(&self, i: usize) -> io::Result<Option<T>> { (!self.bytes[i].is_empty()).then(|| self.parse(i)).transpose() }
    fn flag(&self, i: usize) -> io::Result<bool> {
        match self.text(i)? { "1" => Ok(true), "0" => Ok(false), _ => Err(invalid()) }
    }
    fn row(&self) -> io::Result<CsvRow<'_>> {
        let expired = self.flag(9)?;
        let accuracy = self.flag(10)?;
        let wrong = if accuracy {
            if self.flag(11)? == expired { return Err(invalid()); }
            self.parse(12)?
        } else {
            if !self.bytes[11].is_empty() || !self.bytes[12].is_empty() { return Err(invalid()); }
            0
        };
        let rule = Rule::parse_tag(self.text(4)?).ok_or_else(invalid)?;
        let series = Series { fighter: self.parse(3)?, rule, hitbox: self.parse(5)? };
        let incomplete = self.flag(15)?;
        if !series.csv_valid(incomplete) || accuracy && (incomplete || rule == Rule::Any) { return Err(invalid()); }
        let name = self.text(7)?;
        let cell = CELL_NAMES.iter().position(|&c| c == name).ok_or_else(invalid)? as u8;
        Ok(CsvRow { session: self.parse(0)?, target: self.parse(1)?, date: self.optional(2)?, series,
            number: self.optional(6)?, cell, sample: Sample { frames: self.parse(8)?, wrong, expired },
            accuracy, incomplete, truncated: self.flag(13)?, omitted: self.parse(14)?, name: self.text(16)? })
    }
    fn reset(&mut self) { self.bytes.iter_mut().for_each(Vec::clear); self.label_clipped = false; }
}

/// Returns the last session exactly once per scan, independent of the query. An empty new file has
/// no history. A partial append or malformed header is an error, not permission to append over it.
pub fn scan(mut r: impl BufRead, mut visit: impl FnMut(CsvRow<'_>) -> io::Result<()>) -> io::Result<u64> {
    scan_csv(&mut r, &mut visit)
}
// Browsing and finding the next session number share the same record decoder in the NRO.
fn scan_csv(r: &mut dyn BufRead, visit: &mut dyn FnMut(CsvRow<'_>) -> io::Result<()>) -> io::Result<u64> {
    #[derive(Clone, Copy, PartialEq)] enum State { Start, Plain, Quoted, Closed, Cr }
    let mut fields = Fields::new();
    let (mut state, mut col, mut first, mut last, mut index, mut metadata) = (State::Start, 0, true, 0, 0u32, false);
    loop {
        let chunk = r.fill_buf()?;
        if chunk.is_empty() { break; }
        let n = chunk.len();
        for &b in chunk {
            match (state, b) {
                (State::Quoted, b'"') => state = State::Closed,
                (State::Quoted, _) => fields.push(col, b)?,
                (State::Closed, b'"') => { fields.push(col, b)?; state = State::Quoted; }
                (State::Cr, b) if b != b'\n' => return Err(invalid()),
                (_, b'\n') => {
                    if col + 1 != COLUMNS.len() { return Err(invalid()); }
                    if first {
                        if !fields.bytes.iter().zip(COLUMNS).all(|(f, h)| f == h.as_bytes()) { return Err(invalid()); }
                        first = false;
                    } else {
                        let id: u64 = fields.parse(0)?;
                        if id < last || id == 0 || id == last && metadata { return Err(invalid()); }
                        let new = id != last;
                        if new { index = 0; last = id; }
                        metadata = fields.text(1)? == "0";
                        if metadata {
                            let _: Option<u64> = fields.optional(2)?;
                            let f: i32 = fields.parse(3)?;
                            let _: u64 = fields.parse(14)?;
                            if !new || f < 0 || !matches!(fields.text(4)?, "any" | "selected" | "quiz")
                                || fields.bytes[5..13].iter().any(|b| !b.is_empty()) || fields.flag(13)? || !fields.bytes[15].is_empty() { return Err(invalid()); }
                        } else {
                            let row = fields.row()?;
                            if row.target <= index || row.target as usize > MAX_TARGETS { return Err(invalid()); }
                            index = row.target;
                            visit(row)?;
                        }
                    }
                    fields.reset(); col = 0; state = State::Start;
                }
                (_, b'\r') => state = State::Cr,
                (_, b',') => { col += 1; if col == COLUMNS.len() { return Err(invalid()); } state = State::Start; }
                (State::Start, b'"') => state = State::Quoted,
                (State::Closed | State::Cr, _) | (_, b'"') => return Err(invalid()),
                (_, _) => { fields.push(col, b)?; state = State::Plain; }
            }
        }
        r.consume(n);
    }
    if col != 0 || state != State::Start { return Err(invalid()); }
    Ok(last)
}
