//! Named drill set-ups.
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use super::{perfect::Segment, Drill, Kept, Setup, StartRefusal};
use crate::model::menu::Menu;
use crate::model::recording_menu::{hot_five, ordered};
use crate::model::settings::WEIGHT_MAX;
use crate::model::store::{lowest_free, Record, Store, StoreError};

/// Folder holding the three drills' set-ups.
pub const DIR: &str = "drill_setups";
/// Native stage id and form.
pub type StageKey = (i32, u32);

/// CPU percent and start options in the menu rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rows {
    /// CPU starting damage.
    pub percent: u16,
    /// Guard the Edge permits starts under the stage.
    pub under_stage: bool,
    /// Guard the Edge starts the CPU with its jumps used.
    pub jumps_used: bool,
    /// Ledge Trap's four option weights.
    pub ledge: [u8; 4],
}

impl Rows {
    pub fn read(_snapshot: &crate::model::settings::Snapshot, _drill: Drill) -> Self {
        Self::default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameRefusal {
    Unread,
    NoFloor,
    NoLedge,
    NotOffStage,
    NotAboveStage,
    NotAtLedge,
}

impl FrameRefusal {
    pub fn text(self) -> &'static str { "" }
}

pub fn frame_fit(
    _stage: &mut impl crate::model::stage_geometry::Probe, _drill: Drill, _blast: [f32; 4],
    _camera: [f32; 4], _you: [f32; 2], _other: [f32; 2],
) -> Result<Kept, FrameRefusal> {
    Err(FrameRefusal::Unread)
}

/// A named start on one stage and floor run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    /// File format version.
    pub schema_version: u32,
    /// Display name.
    pub name: String,
    /// The game this set-up serves.
    pub game: Drill,
    /// Native stage id.
    pub stage: i32,
    /// Native stage form.
    pub form: u32,
    /// Ends of the floor run.
    pub run: Segment,
    /// Folder-wide use order.
    #[serde(default)]
    pub used: u64,
    /// CPU start.
    pub cpu: [f32; 2],
    /// Player 1 start.
    pub p1: [f32; 2],
    /// CPU starting damage.
    pub percent: u16,
    /// The CPU start follows the fighter's default.
    pub cpu_default: bool,
    /// The wizard confirmed a start under the stage.
    #[serde(default)]
    pub under: bool,
    /// Guard the Edge permits starts under the stage.
    #[serde(default)]
    pub under_stage: bool,
    /// Guard the Edge starts the CPU with its jumps used.
    #[serde(default)]
    pub jumps_used: bool,
    /// Ledge Trap's four option weights.
    #[serde(default)]
    pub ledge: [u8; 4],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facing: Option<[f32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capture: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<u32>,
}

/// The game's answer to a saved floor check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// The stage and floor match.
    Loads,
    /// The stage or floor is different.
    OtherFloor,
    /// The floor could not be read.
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
        let finite = self.run.iter().flatten().chain(self.cpu.iter()).chain(self.p1.iter()).all(|v| v.is_finite());
        let options_fit = match self.game {
            Drill::GuardEdge => !self.under || self.under_stage,
            Drill::LedgeTrap => self.ledge.iter().all(|&weight| weight <= WEIGHT_MAX),
            Drill::Juggler => true,
        };
        if self.schema_version == 1 && named && self.stage >= 0 && self.form <= 2 && finite
            && self.run[0][0] < self.run[1][0] && self.percent <= 300 && options_fit {
            Ok(())
        } else {
            Err(StoreError::Parse(<serde_json::Error as serde::de::Error>::custom("not a drill set-up")))
        }
    }
    fn name(&self) -> &str { &self.name }
    fn summary(&self, id: &str) -> Self::Summary { (id.to_owned(), self.clone()) }
}

impl Saved {
    /// Capture the kept start and this game's menu options.
    pub fn of(name: String, game: Drill, key: StageKey, kept: Kept, rows: Rows) -> Self {
        let options = match game {
            Drill::GuardEdge => Rows { under_stage: rows.under_stage || kept.under, jumps_used: rows.jumps_used, ..Rows::default() },
            Drill::Juggler => Rows::default(),
            Drill::LedgeTrap => Rows { ledge: rows.ledge, ..Rows::default() },
        };
        Self {
            schema_version: 1, name, game, stage: key.0, form: key.1, run: kept.run,
            used: 0, cpu: kept.setup.cpu, p1: kept.setup.p1,
            percent: if game == Drill::Juggler { kept.setup.percent } else { rows.percent },
            cpu_default: kept.unmoved, under: kept.under,
            under_stage: options.under_stage, jumps_used: options.jumps_used, ledge: options.ledge,
            facing: None, capture: None, frame: None,
        }
    }
    pub fn from_frame(name: String, drill: Drill, key: StageKey, kept: Kept, rows: Rows,
        _facing: [f32; 2], _capture: &str, _frame: u32) -> Self {
        Self::of(name, drill, key, kept, rows)
    }
    /// The start to keep in the game engine.
    pub fn kept(&self) -> Kept {
        Kept { run: self.run, setup: Setup { cpu: self.cpu, p1: self.p1, percent: self.percent }, unmoved: self.cpu_default, under: self.under }
    }
    /// The menu values to apply on load.
    pub fn rows(&self) -> Rows {
        Rows { percent: self.percent, under_stage: self.under_stage, jumps_used: self.jumps_used, ledge: self.ledge }
    }
    /// Short stage-position and percent detail for the list.
    pub fn detail(&self) -> String {
        let place = match self.game {
            Drill::Juggler => format!("height {:.0}", self.cpu[1] - self.p1[1]),
            _ if self.cpu[0] < self.run[0][0].midpoint(self.run[1][0]) => "left ledge".to_owned(),
            _ => "right ledge".to_owned(),
        };
        format!("{place} · CPU {}%{}", self.percent, if self.under { " · under the stage" } else { "" })
    }
}

/// The on-card store.
pub fn library(root: &Path) -> Store<Saved> { Store::new(root.join(DIR)) }
/// All readable files and the number skipped.
pub fn all(root: &Path) -> (Vec<(String, Saved)>, usize) {
    if !root.join(DIR).exists() { return (Vec::new(), 0); }
    library(root).list().map_or((Vec::new(), 1), |listing| (listing.entries, listing.skipped.len()))
}
/// This game's files on the stage, hot five first.
pub fn listed(all: &[(String, Saved)], drill: Drill, key: StageKey) -> (Vec<(String, Saved)>, usize) {
    let mine: Vec<_> = all.iter().filter(|e| e.1.game == drill && (e.1.stage, e.1.form) == key).cloned().collect();
    let hot = hot_five(mine.iter().map(|e| (e.0.as_str(), e.1.used)));
    (ordered(&mine, &hot, |e| &e.0, |e| &e.1.name).into_iter().cloned().collect(), hot.len())
}
/// Whether a saved floor matches the current stage and floor.
pub fn fit(now: StageKey, file: StageKey, run: Segment, found: Result<Segment, StartRefusal>) -> Fit {
    if now != file { return Fit::OtherFloor; }
    match found {
        Err(StartRefusal::Unread) => Fit::Unread,
        Ok(found) if found == run => Fit::Loads,
        _ => Fit::OtherFloor,
    }
}
/// Pack an optional stage and form for publication.
pub fn stage_word(key: Option<StageKey>) -> u64 {
    key.map_or(u64::MAX, |(id, form)| ((id as u32 as u64) << 32) | u64::from(form))
}
/// Unpack a published stage and form.
pub fn stage_of(word: u64) -> Option<StageKey> {
    (word != u64::MAX).then_some(((word >> 32) as u32 as i32, word as u32))
}
/// One menu-pass reading of the stage and an optional floor check.
pub fn read_stage(word: &AtomicU64, now: Option<StageKey>, ask: Option<(StageKey, Segment)>,
    found: impl FnOnce() -> Result<Segment, StartRefusal>) -> Option<Fit> {
    word.store(stage_word(now), Ordering::Release);
    let (key, run) = ask?;
    Some(match now {
        None => Fit::Unread,
        Some(now) if now != key => Fit::OtherFloor,
        Some(now) => fit(now, key, run, found()),
    })
}
/// A file-loaded start for its own stage, if there is one.
pub fn own_start(kept: Option<(StageKey, Kept)>, own_floor: bool, now: StageKey) -> Option<Kept> {
    kept.filter(|(key, _)| own_floor && *key == now).map(|(_, kept)| kept)
}
/// The lowest available set-up name for this game and stage.
pub fn default_name(all: &[(String, Saved)], drill: Drill, key: StageKey, stage_name: &str) -> String {
    lowest_free(|n| format!("Set-up {n} · {stage_name}"),
        all.iter().filter(|e| e.1.game == drill && (e.1.stage, e.1.form) == key).map(|e| e.1.name.as_str()))
}
pub fn frame_name(_all: &[(String, Saved)], _drill: Drill, _key: StageKey, _frame: u32, _stage_name: &str) -> String {
    String::new()
}
pub fn frame_footer(_fit: &Result<Kept, FrameRefusal>, _drill: Drill, _percent: u16) -> String {
    String::new()
}
fn next_use(all: &[(String, Saved)]) -> u64 { all.iter().map(|e| e.1.used).max().unwrap_or(0) + 1 }
/// Save a new file as the most recently used.
pub fn save_new(root: &Path, mut saved: Saved) -> Result<String, StoreError> {
    saved.used = next_use(&all(root).0);
    library(root).save_new(&saved)
}
/// Mark a file used, optionally renaming it.
pub fn use_file(root: &Path, id: &str, name: Option<&str>) -> Result<(), StoreError> {
    let (all, lib) = (all(root).0, library(root));
    let mut saved = lib.load(id)?;
    if let Some(name) = name { saved.name = name.trim().to_owned(); }
    saved.used = next_use(&all);
    lib.overwrite(id, &saved)
}
/// A load of the record the floor check answered for: its use is written to the card first; only then do the menu
/// rows change. An error leaves the rows, the queued start and the file as they were.
pub fn load_into(root: &Path, id: &str, checked: &Saved, menu: &mut Menu) -> Result<(Saved, bool), StoreError> {
    let mut stamped = checked.clone();
    stamped.used = next_use(&all(root).0);
    library(root).overwrite(id, &stamped)?;
    let running = menu.load_drill(stamped.game, &stamped.rows());
    Ok((stamped, running))
}
/// Save a newly named copy as the most recently used.
pub fn duplicate(root: &Path, id: &str, stage_name: &str) -> Result<String, StoreError> {
    let mut saved = library(root).load(id)?;
    saved.name = default_name(&all(root).0, saved.game, (saved.stage, saved.form), stage_name);
    save_new(root, saved)
}
/// The selected file's detail and list controls.
pub fn list_footer(rows: &[(String, Saved)], cursor: usize, skipped: usize) -> String {
    let first = rows.get(cursor).map_or_else(
        || "No saved set-ups on this stage yet: Save this set-up… saves one".to_owned(),
        |(_, saved)| format!("{} · {}", saved.name, saved.detail()),
    );
    format!("{first}\nA open   B back{}", if skipped > 0 { format!("   {skipped} skipped") } else { String::new() })
}
