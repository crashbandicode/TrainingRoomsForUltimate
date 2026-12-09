//! Worker-side editable scores and the fixed eleven-cell lottery used by both the map and spawner.
use super::{CoursePrecision, Hitbox, Rule, Sample, Series, View, CELLS, MAX_JSON_BYTES};
use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub alpha: f32, pub sparse_samples: u64, pub sparse_bonus: f32,
    pub min_even_share: f32, pub max_even_share: f32,
}

impl Default for Limits {
    fn default() -> Self { Self { alpha: 0.25, sparse_samples: 3, sparse_bonus: 0.25, min_even_share: 0.5, max_even_share: 3.0 } }
}

impl Limits {
    fn valid(&self) -> bool {
        self.alpha > 0.0 && self.alpha <= 1.0 && self.sparse_bonus.is_finite() && self.sparse_bonus >= 0.0
            && (0.0..=1.0).contains(&self.min_even_share) && self.max_even_share.is_finite() && self.max_even_share >= 1.0
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Metric { pub score: f64, pub samples: u64 }

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CellStats {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speed: Option<Metric>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accuracy: Option<Metric>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weight: Option<f32>,
}

impl CellStats {
    fn empty(&self) -> bool { self.speed.is_none() && self.accuracy.is_none() && self.weight.is_none() }
    fn valid(&self) -> bool {
        let measured = |m: Metric, max| m.samples > 0 && (0.0..=max).contains(&m.score);
        self.weight.is_none_or(|w| w.is_finite() && w >= 0.0)
            && self.speed.is_none_or(|m| measured(m, f64::from(u32::MAX)))
            && self.accuracy.is_none_or(|m| measured(m, 1.0))
    }
    pub fn metric(&self, view: View) -> Option<Metric> {
        match view { View::Speed => self.speed, View::Accuracy => self.accuracy }
    }
    pub fn observe(&mut self, sample: Sample, accuracy: bool, alpha: f32) {
        for (dest, view) in [(&mut self.speed, View::Speed), (&mut self.accuracy, View::Accuracy)] {
            if let Some(value) = sample.value(view, accuracy) {
                *dest = Some(dest.map_or(Metric { score: value, samples: 1 }, |old| Metric {
                    score: old.score + f64::from(alpha) * (value - old.score), samples: old.samples.saturating_add(1),
                }));
            }
        }
    }
}

// Cell names remain editable JSON fields; neither reading a name nor indexing a sample allocates.
macro_rules! named_cells {
    ($($name:ident),+) => {
        #[derive(Debug, Default, Deserialize, Serialize)]
        #[serde(default, deny_unknown_fields)]
        struct Cells { $(#[serde(skip_serializing_if = "CellStats::empty")] $name: CellStats),+ }
        impl Cells {
            fn values(&self) -> [CellStats; CELLS] { [$(self.$name),+] }
            fn at(&mut self, index: usize) -> &mut CellStats { [$( &mut self.$name ),+][index] }
        }
    }
}
named_cells!(low_left, low_middle, low_right, mid_left, mid_middle, mid_right, high_left, high_middle, high_right, off_left, off_right);

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Group { series: Series, cells: Box<Cells> }

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Book { version: u32, pub limits: Limits, groups: Vec<Group> }

impl Default for Book {
    fn default() -> Self { Self { version: 1, limits: Limits::default(), groups: Vec::new() } }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileIssue { TooLarge, Invalid, Unreadable }

impl FileIssue {
    /// Explicit Start can fall back without treating the player's file as a blank score book.
    pub fn start_notice(self) -> &'static str {
        match self {
            Self::TooLarge => "Adaptive file too large; using even shares",
            Self::Invalid => "Invalid adaptive.json; using even shares",
            // restriction: eggs-adaptive-unreadable
            Self::Unreadable => "Cannot read adaptive.json; using even shares",
        }
    }
}

impl Book {
    pub fn read(reader: impl Read, declared: u64) -> Result<Self, FileIssue> {
        use crate::model::store::{read_bounded_stream, StoreError};
        let bytes = read_bounded_stream(reader, declared, MAX_JSON_BYTES as u64).map_err(|e| match e {
            StoreError::FileTooLarge { .. } => FileIssue::TooLarge, _ => FileIssue::Unreadable,
        })?;
        Self::decode(&bytes)
    }

    /// Worker checks length before reserving, then reads at most the limit plus one byte. A failure
    /// is distinct from a new book: continue on even shares and do not replace the user's file.
    pub fn decode(bytes: &[u8]) -> Result<Self, FileIssue> {
        if bytes.len() > MAX_JSON_BYTES { return Err(FileIssue::TooLarge); }
        let mut book: Self = serde_json::from_slice(bytes).map_err(|_| FileIssue::Invalid)?;
        if book.version != 1 || !book.limits.valid() || book.groups.iter().any(|g| !g.series.valid()
            || g.cells.values().iter().any(|c| !c.valid())) { return Err(FileIssue::Invalid); }
        book.groups.sort_unstable_by_key(|g| g.series);
        if book.groups.windows(2).any(|pair| pair[0].series == pair[1].series) { return Err(FileIssue::Invalid); }
        Ok(book)
    }

    /// A growing book must remain readable under the same size limit. Never publish over-budget JSON.
    pub fn encode(&self) -> Result<Vec<u8>, FileIssue> {
        struct Limited(Vec<u8>);
        impl Write for Limited {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                if bytes.len() > MAX_JSON_BYTES - self.0.len() { return Err(io::ErrorKind::FileTooLarge.into()); }
                self.0.extend_from_slice(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> io::Result<()> { Ok(()) }
        }
        let mut out = Limited(Vec::new());
        serde_json::to_writer_pretty(&mut out, self).map_err(|e| if e.io_error_kind() == Some(io::ErrorKind::FileTooLarge) {
            FileIssue::TooLarge
        } else { FileIssue::Invalid })?;
        Ok(out.0)
    }

    fn index(&self, series: Series) -> Result<usize, usize> { self.groups.binary_search_by_key(&series, |g| g.series) }
    pub fn map(&self, series: Series) -> [CellStats; CELLS] {
        self.index(series).map(|i| self.groups[i].cells.values()).unwrap_or_default()
    }

    /// Only reads the Start snapshot. The game can apply the exact legal-cell mask discovered
    /// for this flight without allocating or updating the history it is sampling.
    pub fn lottery(&self, fighter: i32, rules: &CoursePrecision, requested: Option<usize>, view: View, legal: [bool; CELLS]) -> Option<Distribution> {
        let rule = Rule::effective(rules);
        let for_key = |hitbox| distribution(&self.map(Series { fighter, rule, hitbox }), &self.limits, view, legal);
        let choices = rules.required_hits();
        Some(match rule {
            Rule::Any => for_key(Hitbox::Any),
            Rule::Quiz => for_key(Hitbox::trace(choices.get(requested?)?.key)),
            Rule::Selected => selected_mix(choices.iter().map(|c| for_key(Hitbox::trace(c.key)))),
        })
    }
    pub fn record(&mut self, series: Series, cell: u8, sample: Sample, accuracy: bool) {
        let i = self.index(series).unwrap_or_else(|i| {
            self.groups.insert(i, Group { series, cells: Box::default() }); i
        });
        self.groups[i].cells.at(cell as usize).observe(sample, accuracy, self.limits.alpha);
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Distribution { pub shares: [f64; CELLS], pub all_muted: bool }

impl Distribution {
    pub fn draw(&self, unit: f64) -> Option<usize> {
        let mut remainder = unit;
        let mut last = None;
        for (i, &share) in self.shares.iter().enumerate() {
            if share <= 0.0 { continue; }
            if remainder < share { return Some(i); }
            remainder -= share;
            last = Some(i);
        }
        last // the top edge, or a rounding residue; no disabled cell can win
    }
}

/// Scores are the EWMA shown on the map. Difficulty is time (or the error fraction) relative to
/// the current reachable cells' mean. An unseen cell starts at the mean. Pull the normalized
/// lottery toward even just far enough to meet BOTH limits without changing rank or total mass.
pub fn distribution(map: &[CellStats; CELLS], limits: &Limits, view: View, legal: [bool; CELLS]) -> Distribution {
    let n = legal.iter().filter(|&&v| v).count() as f64;
    let mut d = Distribution::default();
    if n == 0.0 { return d; }
    let badness = |m: Metric| match view { View::Speed => m.score, View::Accuracy => 1.0 - m.score };
    let (sum, known) = map.iter().zip(legal).filter(|(_, ok)| *ok).filter_map(|(cell, _)| cell.metric(view))
        .fold((0.0, 0u32), |(s, k), m| (s + badness(m), k + 1));
    let even = 1.0 / n;
    for (i, share) in d.shares.iter_mut().enumerate().filter(|(i, _)| legal[*i]) {
        let m = map[i].metric(view);
        *share = m.filter(|_| sum > 0.0).map_or(1.0, |m| (badness(m) / sum) * f64::from(known));
        if m.map_or(0, |m| m.samples) < limits.sparse_samples { *share += f64::from(limits.sparse_bonus); }
    }
    let total: f64 = d.shares.iter().sum();
    let lo = f64::from(limits.min_even_share);
    let hi = f64::from(limits.max_even_share);
    let mut scale = 1.0f64;
    for (s, _) in d.shares.iter_mut().zip(legal).filter(|(_, ok)| *ok) {
        *s = *s / total * n;
        if *s < lo { scale = scale.min((1.0 - lo) / (1.0 - *s)); }
        if *s > hi { scale = scale.min((hi - 1.0) / (*s - 1.0)); }
    }
    let mut manual = false;
    for (i, s) in d.shares.iter_mut().enumerate().filter(|(i, _)| legal[*i]) {
        let auto = (1.0 + scale * (*s - 1.0)).clamp(lo, hi);
        *s = if let Some(w) = map[i].weight { manual = true; f64::from(w) * even } else { auto * even };
    }
    if manual {
        let sum: f64 = d.shares.iter().sum();
        if sum == 0.0 { d.all_muted = true; d.shares = legal.map(|ok| if ok { even } else { 0.0 }); }
        else { for s in &mut d.shares { *s /= sum; } }
    }
    d
}

/// In Selected no winner is known yet. Average complete normalized lotteries, not counts or scores
/// from unlike series. In Quiz only the requested choice contributes. Caller supplies legal cells.
pub fn selected_mix(lotteries: impl Iterator<Item = Distribution>) -> Distribution {
    let mut mixed = Distribution::default();
    let mut count = 0usize;
    for d in lotteries {
        count += 1;
        for (sum, share) in mixed.shares.iter_mut().zip(d.shares) { *sum += share; }
        mixed.all_muted |= d.all_muted;
    }
    if count > 0 { for share in &mut mixed.shares { *share /= count as f64; } }
    mixed
}
