//! Named drill set-ups.
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{perfect::Segment, Drill, Kept, Setup, StartRefusal};
use crate::model::store::{Record, Store, StoreError};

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

    fn validate(&self) -> Result<(), StoreError> { Ok(()) }
    fn name(&self) -> &str { &self.name }
    fn summary(&self, id: &str) -> Self::Summary { (id.to_owned(), self.clone()) }
}

impl Saved {
    pub fn of(name: String, game: Drill, key: StageKey, _kept: Kept, _rows: Rows) -> Self {
        Self {
            schema_version: 1, name, game, stage: key.0, form: key.1, run: [[0.0, 0.0], [1.0, 0.0]],
            used: 0, cpu: [0.0; 2], p1: [0.0; 2], percent: 0, cpu_default: false, under: false,
            facing: None, options: Options::default(), source: None,
        }
    }
    pub fn kept(&self) -> Kept {
        Kept { run: self.run, setup: Setup { cpu: self.cpu, p1: self.p1, percent: self.percent }, unmoved: self.cpu_default, under: self.under }
    }
    pub fn rows(&self) -> Rows { Rows::default() }
    pub fn detail(&self) -> String { String::new() }
}

pub fn library(root: &Path) -> Store<Saved> { Store::new(root.join(DIR)) }
pub fn all(_root: &Path) -> (Vec<(String, Saved)>, usize) { (Vec::new(), 0) }
pub fn listed(_all: &[(String, Saved)], _drill: Drill, _key: StageKey) -> (Vec<(String, Saved)>, usize) {
    (Vec::new(), 0)
}
pub fn fit(_now: StageKey, _file: StageKey, _run: Segment, _found: Result<Segment, StartRefusal>) -> Fit {
    Fit::OtherFloor
}
pub fn own_start(_kept: Option<(StageKey, Kept)>, _own_floor: bool, _now: StageKey) -> Option<Kept> { None }
pub fn default_name(_all: &[(String, Saved)], _drill: Drill, _key: StageKey, _stage_name: &str) -> String {
    String::new()
}
pub fn save_new(_root: &Path, _saved: Saved) -> Result<String, StoreError> { Err(StoreError::NoFreeId) }
pub fn use_file(_root: &Path, _id: &str, _name: Option<&str>) -> Result<(), StoreError> { Err(StoreError::NoFreeId) }
pub fn duplicate(_root: &Path, _id: &str, _stage_name: &str) -> Result<String, StoreError> { Err(StoreError::NoFreeId) }
pub fn list_footer(_rows: &[(String, Saved)], _cursor: usize, _skipped: usize) -> String { String::new() }
