//! Named drill set-ups.
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{perfect::Segment, Drill, Kept, Setup, StartRefusal};
use crate::model::recording_menu::{hot_five, ordered};
use crate::model::store::{lowest_free, Record, Store, StoreError};

pub const DIR: &str = "drill_setups";
pub type StageKey = (i32, u32);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub under_stage: bool,
    pub jumps_used: bool,
    pub ledge: [u8; 4],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rows {
    pub percent: u16,
    pub options: Options,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Source {
    pub capture: String,
    pub frame: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    pub schema_version: u32,
    pub name: String,
    pub game: Drill,
    pub stage: i32,
    pub form: u32,
    pub run: Segment,
    #[serde(default)]
    pub used: u64,
    pub cpu: [f32; 2],
    pub p1: [f32; 2],
    pub percent: u16,
    pub cpu_default: bool,
    #[serde(default)]
    pub under: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facing: Option<[f32; 2]>,
    #[serde(default)]
    pub options: Options,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    Loads,
    OtherFloor,
    Unread,
}

impl Record for Saved {
    type Error = StoreError;
    type Summary = (String, Saved);
    const SCHEMA_VERSIONS: &'static [u32] = &[1];
    const MAX_FILE_BYTES: u64 = 4096;

    fn validate(&self) -> Result<(), StoreError> {
        let name = self.name.trim();
        let named = !name.is_empty() && name.chars().count() <= 48 && !name.chars().any(char::is_control);
        let finite = self.run.iter().flatten().chain(self.cpu.iter()).chain(self.p1.iter())
            .chain(self.facing.iter().flatten()).all(|v| v.is_finite());
        if self.schema_version == 1 && named && self.stage >= 0 && self.form <= 2 && finite
            && self.run[0][0] < self.run[1][0] && self.percent <= 300 {
            Ok(())
        } else {
            Err(StoreError::Parse(<serde_json::Error as serde::de::Error>::custom("not a drill set-up")))
        }
    }
    fn name(&self) -> &str { &self.name }
    fn summary(&self, id: &str) -> Self::Summary { (id.to_owned(), self.clone()) }
}

impl Saved {
    pub fn of(name: String, game: Drill, key: StageKey, kept: Kept, rows: Rows) -> Self {
        let options = match game {
            Drill::GuardEdge => Options { under_stage: rows.options.under_stage || kept.under, jumps_used: rows.options.jumps_used, ledge: [0; 4] },
            Drill::Juggler => Options::default(),
            Drill::LedgeTrap => Options { ledge: rows.options.ledge, ..Options::default() },
        };
        Self {
            schema_version: 1, name, game, stage: key.0, form: key.1, run: kept.run,
            used: 0, cpu: kept.setup.cpu, p1: kept.setup.p1,
            percent: if game == Drill::Juggler { kept.setup.percent } else { rows.percent },
            cpu_default: kept.unmoved, under: kept.under, facing: None, options, source: None,
        }
    }
    pub fn kept(&self) -> Kept {
        Kept { run: self.run, setup: Setup { cpu: self.cpu, p1: self.p1, percent: self.percent }, unmoved: self.cpu_default, under: self.under }
    }
    pub fn rows(&self) -> Rows { Rows { percent: self.percent, options: self.options } }
    pub fn detail(&self) -> String {
        let place = match self.game {
            Drill::Juggler => format!("height {:.0}", self.cpu[1] - self.p1[1]),
            _ if self.cpu[0] < self.run[0][0].midpoint(self.run[1][0]) => "left ledge".to_owned(),
            _ => "right ledge".to_owned(),
        };
        format!("{place} · CPU {}%{}{}", self.percent, if self.under { " · under the stage" } else { "" },
            if self.source.is_some() { " · from a replay" } else { "" })
    }
}

pub fn library(root: &Path) -> Store<Saved> { Store::new(root.join(DIR)) }
pub fn all(root: &Path) -> (Vec<(String, Saved)>, usize) {
    if !root.join(DIR).exists() { return (Vec::new(), 0); }
    library(root).list().map_or((Vec::new(), 1), |listing| (listing.entries, listing.skipped.len()))
}
pub fn listed(all: &[(String, Saved)], drill: Drill, key: StageKey) -> (Vec<(String, Saved)>, usize) {
    let mine: Vec<_> = all.iter().filter(|e| e.1.game == drill && (e.1.stage, e.1.form) == key).cloned().collect();
    let hot = hot_five(mine.iter().map(|e| (e.0.as_str(), e.1.used)));
    (ordered(&mine, &hot, |e| &e.0, |e| &e.1.name).into_iter().cloned().collect(), hot.len())
}
pub fn fit(now: StageKey, file: StageKey, run: Segment, found: Result<Segment, StartRefusal>) -> Fit {
    if now != file { return Fit::OtherFloor; }
    match found {
        Err(StartRefusal::Unread) => Fit::Unread,
        Ok(found) if found == run => Fit::Loads,
        _ => Fit::OtherFloor,
    }
}
pub fn own_start(kept: Option<(StageKey, Kept)>, own_floor: bool, now: StageKey) -> Option<Kept> {
    kept.filter(|(key, _)| own_floor && *key == now).map(|(_, kept)| kept)
}
pub fn default_name(all: &[(String, Saved)], drill: Drill, key: StageKey, stage_name: &str) -> String {
    lowest_free(|n| format!("Set-up {n} · {stage_name}"),
        all.iter().filter(|e| e.1.game == drill && (e.1.stage, e.1.form) == key).map(|e| e.1.name.as_str()))
}
fn next_use(all: &[(String, Saved)]) -> u64 { all.iter().map(|e| e.1.used).max().unwrap_or(0) + 1 }
pub fn save_new(root: &Path, mut saved: Saved) -> Result<String, StoreError> {
    saved.used = next_use(&all(root).0);
    library(root).save_new(&saved)
}
pub fn use_file(root: &Path, id: &str, name: Option<&str>) -> Result<(), StoreError> {
    let (all, lib) = (all(root).0, library(root));
    let mut saved = lib.load(id)?;
    if let Some(name) = name { saved.name = name.trim().to_owned(); }
    saved.used = next_use(&all);
    lib.overwrite(id, &saved)
}
pub fn duplicate(root: &Path, id: &str, stage_name: &str) -> Result<String, StoreError> {
    let mut saved = library(root).load(id)?;
    saved.name = default_name(&all(root).0, saved.game, (saved.stage, saved.form), stage_name);
    save_new(root, saved)
}
pub fn list_footer(rows: &[(String, Saved)], cursor: usize, skipped: usize) -> String {
    let first = rows.get(cursor).map_or_else(
        || "No saved set-ups on this stage yet: Save this set-up… saves one".to_owned(),
        |(_, saved)| format!("{} · {}", saved.name, saved.detail()),
    );
    format!("{first}\nA open   B back{}", if skipped > 0 { format!("   {skipped} skipped") } else { String::new() })
}
