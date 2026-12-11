//! End-of-run Eggs-ercise data. Only compact, worker-reserved target rows are mutated during play.
use super::{hitbox_choice::{CoursePrecision, CourseSelection}, trace_hit::TraceKey};

pub mod adaptive;
pub mod browse;
pub mod export;
pub mod files;
pub mod history;
pub mod plot;
pub mod save;
pub mod sessions;

/// tr-primary-4 ruling 2026-12-09 17:36Z. Excess targets do not displace earlier ones.
pub const MAX_TARGETS: usize = 4096;
pub const MAX_JSON_BYTES: usize = 1024 * 1024;
pub const CELLS: usize = 11;
pub const TRACK: &str = "eggsercise_progress";
pub const ADAPTIVE: &str = "eggsercise_adaptive";
pub const ADAPT_TO: &str = "eggsercise_adapt_to";
pub const STRENGTH: &str = "eggsercise_strength";
pub const CELL_NAMES: [&str; CELLS] = ["low_left", "low_middle", "low_right", "mid_left", "mid_middle", "mid_right",
    "high_left", "high_middle", "high_right", "off_left", "off_right"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rule { Any, Selected, Quiz }

impl Rule {
    pub fn effective(rules: &CoursePrecision) -> Self {
        if rules.required_hits().is_empty() { Self::Any } else if rules.options.random { Self::Quiz } else { Self::Selected }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View { Speed, Accuracy }

pub struct Settings { pub definition: CoursePrecision, pub captions: Vec<String>, pub adaptive: bool, pub accuracy_view: bool, pub strength: Option<usize> }

#[derive(Clone, Copy)]
pub struct Grade { pub serial: u32, pub wrong: u32, pub requested: Option<u32>, pub winner: Option<u32> }

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Hitbox { Any, Unassigned, Trace(TraceKey) }

impl Hitbox {
    pub fn trace(key: TraceKey) -> Self { Self::Trace(key.selection()) }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Series { pub fighter: i32, pub rule: Rule, pub hitbox: Hitbox }

impl Series {
    pub(super) fn csv_valid(self, incomplete: bool) -> bool {
        self.valid() || incomplete && self.fighter >= 0 && self.rule == Rule::Quiz && self.hitbox == Hitbox::Unassigned
    }
    pub fn valid(self) -> bool {
        self.fighter >= 0 && match (self.rule, self.hitbox) {
            (Rule::Any, Hitbox::Any) | (Rule::Selected, Hitbox::Unassigned) => true,
            (Rule::Selected | Rule::Quiz, Hitbox::Trace(k)) => k.motion != 0 && k == k.selection()
                && i32::from(k.slot) < super::hitbox::SLOTS,
            _ => false,
        }
    }
}

/// A saved exact occurrence wins over an old frame-qualified rule, then a wildcard. Equal-specificity
/// matches have identical canonical keys. List order and display numbering never split a series.
pub fn matched_choice(choices: &[CourseSelection], live: TraceKey) -> Option<usize> {
    choices.iter().enumerate().filter(|(_, c)| c.key.matches(live))
        .max_by_key(|(_, c)| (c.key.ordinal != 0, c.key != c.key.without_write_frame()))
        .map(|(i, _)| i)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitIndex { Any, Unassigned, Choice(u32) }

pub fn attribution(rule: Rule, count: usize, requested: Option<u32>, winner: Option<u32>) -> HitIndex {
    let index = match rule {
        Rule::Any => return HitIndex::Any,
        Rule::Quiz => requested,
        Rule::Selected => winner.or((count == 1).then_some(0)),
    };
    index.map_or(HitIndex::Unassigned, HitIndex::Choice)
}

/// Frames are target age at contact, or the full configured expiry. A recovery can resolve later.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample { pub frames: u32, pub wrong: u32, pub expired: bool }

impl Sample {
    pub fn value(self, view: View, accuracy: bool) -> Option<f64> {
        match view {
            View::Speed => Some(f64::from(self.frames)),
            View::Accuracy if accuracy => {
                let valid = f64::from(u8::from(!self.expired));
                let total = valid + f64::from(self.wrong);
                (total > 0.0).then(|| valid / total)
            }
            _ => None,
        }
    }
}

/// A run keeps its Start-time choice list and labels. Store the index into that immutable list, not
/// a key, String or transient object id, for each completed target.
#[derive(Clone, Copy, Debug)]
pub struct TargetRow { frames: u32, wrong: u32, choice: u32, pub cell: u8, expired: bool, pub incomplete: bool }

impl TargetRow {
    pub fn completed(event: super::eggs::ProgressTarget, rule: Rule, choices: usize, grade: Option<Grade>, local: bool) -> Option<Self> {
        (event.expired || local).then(|| {
            let g = grade.filter(|g| g.serial == event.serial);
            let hit = attribution(rule, choices, g.and_then(|g| g.requested), g.and_then(|g| g.winner));
            let mut row = Self::new(event.cell, hit, Sample { frames: event.frames, expired: event.expired, wrong: g.map_or(0, |g| g.wrong) });
            row.incomplete = event.incomplete || rule != Rule::Any && g.is_none();
            row
        })
    }

    pub fn new(cell: u8, hit: HitIndex, sample: Sample) -> Self {
        let choice = match hit { HitIndex::Any => u32::MAX, HitIndex::Unassigned => u32::MAX - 1, HitIndex::Choice(i) => i };
        Self { cell, choice, frames: sample.frames, wrong: sample.wrong, expired: sample.expired, incomplete: false }
    }

    pub fn sample(self) -> Sample { Sample { frames: self.frames, wrong: self.wrong, expired: self.expired } }

    pub fn choice_index(self) -> Option<usize> { (self.choice < u32::MAX - 1).then_some(self.choice as usize) }

    pub fn hitbox(self, choices: &[CourseSelection]) -> Option<(Hitbox, Option<u32>)> {
        if self.choice == u32::MAX { Some((Hitbox::Any, None)) }
        else if self.choice == u32::MAX - 1 { Some((Hitbox::Unassigned, None)) }
        else { choices.get(self.choice as usize).map(|c| (Hitbox::trace(c.key), Some(c.number))) }
    }
}

pub struct Batch { rows: Vec<TargetRow>, truncated: bool, omitted_nonlocal: u64 }

impl Batch {
    /// Only the worker calls this, only for a tracked run. Allocation failure is reportable.
    pub fn prepare() -> Result<Self, std::collections::TryReserveError> {
        let mut rows = Vec::new();
        rows.try_reserve_exact(MAX_TARGETS)?;
        Ok(Self { rows, truncated: false, omitted_nonlocal: 0 })
    }
    /// `true` exactly once, on the first target omitted. No resize or release on the game thread.
    pub fn record(&mut self, row: TargetRow) -> bool {
        if self.rows.len() < MAX_TARGETS { self.rows.push(row); false } else { !std::mem::replace(&mut self.truncated, true) }
    }
    pub fn rows(&self) -> &[TargetRow] { &self.rows }
    pub fn truncated(&self) -> bool { self.truncated }
    pub fn omit_unverified_break(&mut self) { self.omitted_nonlocal = self.omitted_nonlocal.saturating_add(1); }
    pub fn omitted(&self) -> u64 { self.omitted_nonlocal }
    pub fn restart(&mut self) { self.rows.clear(); self.truncated = false; self.omitted_nonlocal = 0; }
}

/// The actual fitted center at birth, never the position at break. Bounds cover reachable floor
/// and air, with indices increasing bottom-to-top, left-to-right. Offstage uses the zone's side.
pub fn cell_of(bounds: [[f32; 2]; 2], at: [f32; 2], off: Option<super::egg_zone::Side>) -> Option<u8> {
    if !at.into_iter().all(f32::is_finite) { return None; }
    if let Some(side) = off { return Some(9 + side as u8); }
    let third = |axis: usize| {
        let (lo, hi, n) = (bounds[0][axis], bounds[1][axis], at[axis]);
        if !lo.is_finite() || !hi.is_finite() || lo > hi { return None; }
        if hi == lo { return Some(1); }
        let bin = (f64::from(n) - f64::from(lo)) * 3.0 / (f64::from(hi) - f64::from(lo));
        Some((bin as u8).min(2))
    };
    Some(third(1)? * 3 + third(0)?)
}

#[cfg(test)]
lib_unit_tests! { mod tests; }
