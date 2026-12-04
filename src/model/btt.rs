//! Break the Targets (rc.14, `artifacts/rc14-eggsercise/SPEC.md` §V2.5): place up to thirty targets on the stage, zoomed out, then
//! break them all against the clock. The target, its hit test (`eggs::breaks`) and its break animation are Eggs-ercise's; this
//! module is the state: Placing (the cursor and the layout), Ready, Running and Done, the placing box, the session's bests,
//! the layout kept per stage, and the saved layouts (btt-5, `artifacts/rc14-btt-layouts/DESIGN.md`): one file each in
//! `layouts/`, in Recording's convention (the hot five per stage, a new file on every save). Pure and host-tested
//! (`btt_tests.rs`, `btt_files_tests.rs`); the runtime half feeds it P1's poll and pass and draws `marks`. The game thread's half
//! allocates nothing; the file functions run on the writer thread and the menu worker.

use core::fmt::{self, Write};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
#[cfg(any(test, target_os = "switch"))]
use std::sync::atomic::{AtomicU32, Ordering};

use serde::{Deserialize, Deserializer, Serialize};

#[cfg(any(test, target_os = "switch"))]
use super::btt_terrain::PointCheck;
use super::chords::logical::{A, B, DPAD_DOWN, DPAD_LEFT, DPAD_RIGHT, DPAD_UP, MINUS, PLUS, X, Y, ZL};
use super::eggs::{self, Bursts, END_FRAMES, RADIUS};
use super::panes::{EggLook, EggPicture, EGG_WHOLE};
use super::practice_games::{record_time, result_tick};
use super::recording_menu::{hot_five, ordered};
use super::storage::FixedPath;
use super::store::{lowest_free, Record, Store, StoreError};
use super::trace_hit::TraceKey;

#[path = "btt_editor.rs"]
mod editor;
pub use editor::PathEntry;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PathPanel {
    pub slot: u8,
    pub row: u8,
    pub speed: u32,
    pub back_and_forth: bool,
    pub can_undo: bool,
    pub has_path: bool,
    pub preview: bool,
}


#[path = "btt_motion.rs"]
pub mod motion;

// A negative nonfinite x cannot be a static XY key.
const MOVING_KEY_TAG: u64 = 0xff80_0000_0000_0000;

pub const ROW: &str = "btt";
pub const ROW_PLACE: &str = "btt_place";
pub const ROW_LAYOUTS: &str = "btt_layouts";
pub const HEADER: &str = "Break the Targets";
/// At most thirty targets in one course.
pub const MAX: usize = 30;
/// The hot five: a stage's saved layouts used last (Recording's convention), which the chords step through.
pub const HOT: usize = 5;
/// The saved layouts' folder, one file each, under the data folder.
pub const DIR: &str = "layouts";
/// The pictures `look` returns: the targets, the break animations, the cursor.
pub const LOOKS: usize = MAX + 3;
/// The cursor's units a frame at full tilt, and the stick's dead zone (which is also what starts a run).
const SPEED: f32 = 2.0;
const DEAD: f32 = 0.3;
/// Frames a question stands (a second) or a message shows.
const ASK: u16 = 60;
const SHOW: u16 = 120;
/// A precision course applies the ordinary break rule and XY overlap to the chosen source line.
pub fn trace_contact(selected: &[super::trace_hit::TraceKey], hit: &super::trace_hit::TraceHit, rule: u8, aerial: bool, at: [f32; 2]) -> Option<f32> {
    (selected.iter().any(|key| key.matches(hit.key)) && eggs::counts(rule, aerial, hit.pill.3))
        .then(|| eggs::depth(&hit.pill, at)).flatten()
}

/// Two targets nearer than this overlap.
const APART: f32 = 2.0 * RADIUS;
/// Stages whose layout the session remembers, and the bests it keeps.
const KEPT: usize = 8;

#[derive(Clone, Copy)]
struct KeptLayout {
    stage: i32,
    at: [[f32; 2]; MAX],
    n: usize,
    purple: u64,
    rules: RuleHandle,
    allowed_paths: u32,
}

impl KeptLayout {
    const EMPTY: Self = Self { stage: i32::MIN, at: [[0.0; 2]; MAX], n: 0, purple: 0, rules: RuleHandle::ANY, allowed_paths: u32::MAX };
}
#[cfg(any(test, target_os = "switch"))]
pub(crate) const COURSE_MODE_RULE_ROOTS: usize = 3 + KEPT + HOT;
const BESTS: usize = 16;
const DPAD: u16 = 1 << DPAD_UP | 1 << DPAD_DOWN | 1 << DPAD_LEFT | 1 << DPAD_RIGHT;

const fn bit(button: u8) -> u16 {
    1 << button
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Off,
    Placing,
    Ready,
    Running,
    Done,
}

/// One P1 poll in logical buttons (`chords::logical`): the left stick, the buttons held and newly pressed, and whether the
/// Save State Save or Load chord passed (the configured chords, so a moved chord is used here too).
#[derive(Clone, Copy, Debug, Default)]
pub struct Pad {
    pub stick: [f32; 2],
    pub held: u16,
    pub pressed: u16,
    pub save: bool,
    pub load: bool,
}

/// A saved layout as the game thread holds it: its file's id, its name (cut to fit) and its first `n` targets.
#[derive(Clone, Copy, Debug)]
pub struct Hot {
    pub id: FixedPath<48>,
    pub name: FixedPath<64>,
    pub n: u8,
    #[cfg(target_os = "switch")]
    pub(crate) moving: bool,
    #[cfg(any(test, target_os = "switch"))]
    pub(crate) stamp: u64,
    pub at: [[f32; 2]; MAX],
    pub purple: u64,
    pub rules: RuleHandle,
}

/// This stage's hot five, newest first, the empty ones last.
pub type Five = [Option<Hot>; HOT];

/// What the game thread asks of the writer thread, which does the file work: Save (a new file: the stage and the targets), a
/// use of a file (Load), Delete.
#[derive(Clone, Copy, Debug)]
pub enum Ask {
    // The final byte is the queued count marked with CHECK_SAVE, or the
    // number of points excluded after verification.
    Save(i32, u8, [[f32; 2]; MAX], u32, RuleHandle, u32, u8),
    Use(i32, FixedPath<48>, u64),
    Delete(FixedPath<48>),
    Race(u32),
    Discard,
}

const CHECK_SAVE: u8 = 0x80;

/// Authority for exact queued coordinates under one cursor witness.
/// The mask indexes the immutable chord-time points in the live batch.
#[derive(Clone, Copy, Debug)]
struct PlacementProof {
    origin: [f32; 2],
    stamp: u32,
    slots: u32,
}

impl PlacementProof {
    const EMPTY: Self = Self { origin: [0.; 2], stamp: 0, slots: 0 };

    fn bind(&mut self, stamp: u32, origin: [f32; 2], slot: usize) {
        if self.slots == 0 {
            self.stamp = stamp;
            self.origin = origin;
        }
        if self.stamp == stamp && self.origin == origin {
            self.slots |= 1 << slot;
        }
    }

    #[cfg(any(test, target_os = "switch"))]
    fn origin_for(self, stamp: u32, slot: usize) -> Option<[f32; 2]> {
        (self.stamp == stamp && self.slots & (1 << slot) != 0).then_some(self.origin)
    }
}

#[cfg(any(test, target_os = "switch"))]
#[derive(Clone, Copy)]
pub(crate) struct PlacementScope {
    stage: i32,
    stamp: u32,
}

#[cfg(any(test, target_os = "switch"))]
#[derive(Clone, Copy, Eq, PartialEq)]
#[repr(u8)]
pub(crate) enum PlacementStep {
    None,
    Target,
    Save,
}

#[cfg(any(test, target_os = "switch"))]
impl PlacementStep {
    pub(crate) fn notice(code: u8) -> Option<&'static str> {
        match code {
            code if code == Self::Target as u8 => Some("Step to place target"),
            code if code == Self::Save as u8 => Some("Step to check targets and save layout"),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SaveReceipt {
    Listed,
    Saved,
    Omitted,
    SavedUnnamed,
    OmittedUnnamed,
    BatchSaved,
    BatchOmitted,
}

impl SaveReceipt {
    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn after_save(self, omitted: bool) -> Self {
        match self {
            Self::Listed => if omitted { Self::Omitted } else { Self::Saved },
            Self::Saved | Self::SavedUnnamed | Self::BatchSaved if !omitted => Self::BatchSaved,
            _ => Self::BatchOmitted,
        }
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn without_name(self) -> Self {
        match self {
            Self::Saved => Self::SavedUnnamed,
            Self::Omitted => Self::OmittedUnnamed,
            _ => self,
        }
    }
}

impl Ask {
    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn save_needs_check(&self) -> bool {
        matches!(*self, Self::Save(_, _, _, _, _, _, queued) if queued & CHECK_SAVE != 0)
    }

    /// Certify the pending suffix of the snapshot captured at the Save chord.
    /// Earlier confirmed and loaded positions are left at their original coordinates.
    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn check_save(&mut self, mut check: impl FnMut([f32; 2]) -> PointCheck) -> u8 {
        let Self::Save(_, count, at, purple, _, _, queued) = self else { return 0; };
        let original = usize::from(*count);
        if *queued & CHECK_SAVE == 0 { return 0; }
        let settled = original - usize::from(*queued & !CHECK_SAVE);
        let mut kept = settled;
        let original_purple = *purple;
        *purple &= (1 << settled) - 1;
        for slot in settled..original {
            let point = at[slot];
            if check(point) == PointCheck::Legal && !too_close(&at[..kept], point) {
                at[kept] = point;
                *purple |= ((original_purple >> slot) & 1) << kept;
                kept += 1;
            }
        }
        let omitted = (original - kept) as u8;
        *queued = omitted;
        *count = kept as u8;
        if kept == 0 { *self = Self::Discard; }
        omitted
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub struct CourseSelection {
    #[serde(deserialize_with = "read_course_key")]
    pub key: TraceKey,
    pub number: u32,
}

fn read_course_key<'de, D: Deserializer<'de>>(input: D) -> Result<TraceKey, D::Error> {
    TraceKey::deserialize(input).map(TraceKey::selection)
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(default)]
pub struct CourseOptions {
    pub flash: bool,
    pub counters: bool,
    pub random: bool,
    /// Opt out without destroying the selected identities. Old files omit this field.
    #[serde(rename = "any")]
    pub any_hit: bool,
}

impl Serialize for CourseOptions {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut options = serializer.serialize_struct("CourseOptions", 3)?;
        options.serialize_field("flash", &self.flash)?;
        options.serialize_field("counters", &self.counters)?;
        // Replace the legacy field while suspended so even a full 4 KiB course can opt out.
        if self.any_hit { options.serialize_field("any", &true)?; }
        else { options.serialize_field("random", &self.random)?; }
        options.end()
    }
}

impl Hash for CourseOptions {
    fn hash<H: Hasher>(&self, state: &mut H) {
        // Keep the exact three legacy bytes for existing best-time keys.
        (self.flash, self.counters, self.random).hash(state);
        if self.any_hit { true.hash(state); }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct CoursePrecision {
    pub selections: Vec<CourseSelection>,
    pub options: CourseOptions,
}

pub(crate) static ANY_PRECISION: CoursePrecision = CoursePrecision {
    selections: Vec::new(),
    options: CourseOptions { flash: false, counters: false, random: false, any_hit: false },
};

impl CoursePrecision {
    pub(crate) fn required_hits(&self) -> &[CourseSelection] {
        if self.options.any_hit { &[] } else { &self.selections }
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn remove_selected(&mut self, key: TraceKey) {
        self.selections.retain(|entry| entry.key != key);
    }

    fn is_default(&self) -> bool {
        self == &ANY_PRECISION
    }

    fn valid(&self) -> bool {
        self.selections.iter().enumerate().all(|(i, selection)| {
            selection.key.motion != 0 && i32::from(selection.key.slot) < super::hitbox::SLOTS
                && selection.key == selection.key.selection()
                && !self.selections[..i].iter().any(|prior| prior.key == selection.key || prior.number == selection.number)
        })
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn toggle(&mut self, mut selection: CourseSelection) {
        if let Some(index) = self.selections.iter().position(|prior| prior.key.matches(selection.key)) {
            self.selections.remove(index);
        } else {
            selection.key = selection.key.selection();
            if self.is_default() {
                self.options.flash = true;
                self.options.counters = true;
            }
            let used = |number| self.selections.iter().any(|prior| prior.number == number);
            if used(selection.number) {
                selection.number = (0..).find(|number| !used(*number)).unwrap();
            }
            self.selections.push(selection);
        }
    }

    /// Rules in a different order still describe the same course. Random
    /// assignments have their own attempt signature.
    pub fn signature(&self) -> u64 {
        if self.is_default() { return 0; }
        let mut options = DefaultHasher::new();
        self.options.hash(&mut options);
        self.selections.iter().fold(options.finish(), |signature, selection| {
            let mut entry = DefaultHasher::new();
            selection.hash(&mut entry);
            signature.wrapping_add(entry.finish())
        })
    }

    #[cfg(target_os = "switch")]
    pub(crate) fn fits_record(&self) -> bool {
        serde_json::to_vec(self).is_ok_and(|bytes| bytes.len() as u64 <= Layout::LEGACY_FILE_BYTES)
    }
}

/// A session-local identity in the writer's immutable course rule bank.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct RuleHandle(pub(crate) u32);

impl RuleHandle {
    pub const ANY: Self = Self(0);
}

#[cfg(any(test, target_os = "switch"))]
struct CourseGeometry {
    authored: Vec<SavedPath>,
    anchors: [[u32; 2]; motion::MAX_MOVING_PATHS],
    compiled: motion::CompiledPaths,
    signature: u64,
}

#[cfg(any(test, target_os = "switch"))]
type CoursePaths = std::sync::Arc<CourseGeometry>;

#[cfg(target_os = "switch")]
pub(crate) struct TerrainLoad {
    pub(crate) epoch: (u32, u32),
    pub(crate) stamp: u64,
    pub(crate) cursor: super::btt_terrain::CourseCursor,
    pub(crate) check: super::btt_terrain::CourseCheck,
}

#[cfg(any(test, target_os = "switch"))]
impl CourseGeometry {
    fn build(authored: Vec<SavedPath>, anchors: [[u32; 2]; motion::MAX_MOVING_PATHS],
        fill: impl FnOnce(&mut motion::CompiledPaths, &[SavedPath]) -> Option<()>) -> Option<CoursePaths> {
        let mut owned = CoursePaths::new(Self { authored, anchors, compiled: motion::CompiledPaths::EMPTY, signature: 0 });
        let geometry = CoursePaths::get_mut(&mut owned)?;
        fill(&mut geometry.compiled, &geometry.authored)?;
        geometry.signature = geometry.compiled.signature(u32::MAX);
        Some(owned)
    }
}

#[cfg(any(test, target_os = "switch"))]
struct CourseDefinition {
    id: RuleHandle,
    precision: CoursePrecision,
    precision_signature: u64,
    paths: Option<CoursePaths>,
}

#[cfg(any(test, target_os = "switch"))]
pub(crate) struct CourseRuleBank {
    entries: Vec<CourseDefinition>,
    last: u32,
}

#[cfg(any(test, target_os = "switch"))]
impl CourseRuleBank {
    pub(crate) const fn new() -> Self {
        Self { entries: Vec::new(), last: 0 }
    }

    #[cfg(test)]
    pub(crate) fn intern(&mut self, rules: &CoursePrecision) -> RuleHandle {
        self.intern_definition(rules, None)
    }

    pub(crate) fn intern_layout(&mut self, layout: &Layout) -> Option<RuleHandle> {
        let paths = layout.paths.as_deref().unwrap_or_default();
        if paths.is_empty() {
            return Some(self.intern_definition(&layout.precision, None));
        }
        if paths.len() > motion::MAX_MOVING_PATHS { return None; }
        let mut anchors = [[0; 2]; motion::MAX_MOVING_PATHS];
        for (out, path) in anchors.iter_mut().zip(paths) {
            *out = layout.targets.get(usize::from(path.slot))?.map(f32::to_bits);
        }
        let paths = self.find_paths(paths, &anchors).or_else(|| {
            CourseGeometry::build(paths.to_vec(), anchors, |compiled, paths| compiled.compile_into_empty(&layout.targets, paths))
        })?;
        Some(self.intern_definition(&layout.precision, Some(paths)))
    }

    /// Edit a single slot in the exact immutable revision the editor saw.
    pub(crate) fn revise_path(&mut self, current: RuleHandle, mask: u32, edit: &motion::PathEdit) -> Option<RuleHandle> {
        let slot = usize::from(edit.slot);
        let via = edit.via.get(..usize::from(edit.len))?;
        if slot >= MAX { return None; }

        let paths = if current == RuleHandle::ANY { None } else {
            self.entries[self.index(current).ok()?].paths.as_deref()
        };
        let old = paths.and_then(|paths| {
            let source = motion::source_path_slot(mask, slot)? as u8;
            let index = paths.authored.binary_search_by_key(&source, |path| path.slot).ok()?;
            Some((&paths.authored[index], paths.anchors[index]))
        });
        let anchor = edit.anchor.map(f32::to_bits);
        if let Some((old, old_anchor)) = old {
            if old_anchor != anchor
                || old.via.as_slice() == via && old.speed == edit.speed && old.back_and_forth == edit.back_and_forth
            {
                return None;
            }
        } else if via.is_empty() {
            return None;
        }

        let mut authored = Vec::new();
        let mut targets = [[0.0; 2]; MAX];
        if let Some(paths) = paths {
            for (path, anchor) in paths.authored.iter().zip(paths.anchors) {
                let Some(index) = motion::live_path_slot(mask, usize::from(path.slot)) else { continue; };
                if index != slot {
                    authored.push(SavedPath { slot: index as u8, ..path.clone() });
                    targets[index] = anchor.map(f32::from_bits);
                }
            }
        }
        if !via.is_empty() {
            if authored.len() == motion::MAX_MOVING_PATHS { return None; }
            let index = authored.partition_point(|path| path.slot < edit.slot);
            authored.insert(index, SavedPath { slot: edit.slot, via: via.to_vec(), speed: edit.speed,
                back_and_forth: edit.back_and_forth });
            targets[slot] = edit.anchor;
        }

        let paths = if authored.is_empty() { None } else {
            let mut anchors = [[0; 2]; motion::MAX_MOVING_PATHS];
            for (out, path) in anchors.iter_mut().zip(&authored) {
                *out = targets[usize::from(path.slot)].map(f32::to_bits);
            }
            Some(self.find_paths(&authored, &anchors).or_else(|| {
                CourseGeometry::build(authored, anchors, |compiled, paths| compiled.compile_into_empty(&targets, paths))
            })?)
        };
        let precision = self.get(current)?.clone();
        Some(self.intern_definition(&precision, paths))
    }

    /// A precision change retains the immutable path set, except for slots
    /// already removed by the placement editor. Keep their cached lengths.
    pub(crate) fn revise_precision(&mut self, current: RuleHandle, mask: u32, rules: &CoursePrecision) -> Option<RuleHandle> {
        let paths = if current == RuleHandle::ANY { None } else {
            self.entries[self.index(current).ok()?].paths.as_ref()
        };
        let paths = match paths {
            Some(paths) if paths.authored.iter().all(|path| mask & (1 << path.slot) != 0) => Some(paths.clone()),
            Some(paths) => {
                let mut authored = Vec::new();
                let mut anchors = [[0; 2]; motion::MAX_MOVING_PATHS];
                for (index, path) in paths.authored.iter().enumerate() {
                    if mask & (1 << path.slot) == 0 { continue; }
                    anchors[authored.len()] = paths.anchors[index];
                    authored.push(path.clone());
                }
                if authored.is_empty() { None } else {
                    Some(self.find_paths(&authored, &anchors).or_else(|| {
                        CourseGeometry::build(authored, anchors, |compiled, _| {
                            *compiled = paths.compiled;
                            compiled.retain_slots(mask);
                            Some(())
                        })
                    })?)
                }
            }
            None => None,
        };
        Some(self.intern_definition(rules, paths))
    }

    fn find_paths(&self, authored: &[SavedPath], anchors: &[[u32; 2]; motion::MAX_MOVING_PATHS]) -> Option<CoursePaths> {
        self.entries.iter().filter_map(|entry| entry.paths.as_ref())
            .find(|paths| paths.anchors == *anchors && paths.authored == authored)
            .cloned()
    }

    fn intern_definition(&mut self, rules: &CoursePrecision, paths: Option<CoursePaths>) -> RuleHandle {
        if rules.is_default() && paths.is_none() { return RuleHandle::ANY; }
        let precision_signature = rules.signature();
        let same_paths = |existing: &Option<CoursePaths>| match (existing, &paths) {
            (None, None) => true,
            (Some(a), Some(b)) => CoursePaths::ptr_eq(a, b),
            _ => false,
        };
        if let Some(entry) = self.entries.iter().find(|entry| entry.precision_signature == precision_signature
            && entry.precision == *rules && same_paths(&entry.paths))
        {
            return entry.id;
        }
        loop {
            self.last = self.last.wrapping_add(1).max(1);
            let id = RuleHandle(self.last);
            if let Err(index) = self.index(id) {
                self.entries.insert(index, CourseDefinition { id, precision: rules.clone(), precision_signature, paths });
                return id;
            }
        }
    }

    fn index(&self, id: RuleHandle) -> Result<usize, usize> {
        self.entries.binary_search_by_key(&id, |entry| entry.id)
    }

    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn retain_live(&mut self, mut live: impl FnMut(RuleHandle) -> bool) {
        self.entries.retain(|entry| live(entry.id));
    }

    pub(crate) fn view(&self, rules: RuleHandle) -> Option<(&CoursePrecision, u64)> {
        if rules == RuleHandle::ANY { return Some((&ANY_PRECISION, 0)); }
        let entry = &self.entries[self.index(rules).ok()?];
        Some((&entry.precision, entry.precision_signature))
    }

    pub(crate) fn get(&self, rules: RuleHandle) -> Option<&CoursePrecision> {
        self.view(rules).map(|(rules, _)| rules)
    }

    pub(crate) fn geometry(&self, rules: RuleHandle) -> Option<(&motion::CompiledPaths, u64, bool)> {
        if rules == RuleHandle::ANY { return Some((&motion::CompiledPaths::EMPTY, 0, false)); }
        let entry = &self.entries[self.index(rules).ok()?];
        let (compiled, signature) = entry.paths.as_ref().map_or((&motion::CompiledPaths::EMPTY, 0), |paths| (&paths.compiled, paths.signature));
        Some((compiled, signature, !entry.precision.required_hits().is_empty()))
    }

    pub(crate) fn saved_course(&self, rules: RuleHandle, mask: u32, count: u8) -> Option<(CoursePrecision, Vec<SavedPath>)> {
        let precision = self.get(rules)?.clone();
        let paths = self.authored_paths(rules)?.iter().filter_map(|path| {
            let slot = motion::live_path_slot(mask, usize::from(path.slot))? as u8;
            (slot < count).then(|| SavedPath { slot, ..path.clone() })
        }).collect();
        Some((precision, paths))
    }

    pub(crate) fn authored_paths(&self, rules: RuleHandle) -> Option<&[SavedPath]> {
        if rules == RuleHandle::ANY { return Some(&[]); }
        let entry = &self.entries[self.index(rules).ok()?];
        Some(entry.paths.as_ref().map_or(&[], |paths| paths.authored.as_slice()))
    }
}

#[cfg(test)]
#[path = "btt_course_paths_tests.rs"]
mod course_paths_tests;

/// Reserves capacity for each worker request until its reply is applied or
/// rejected. Scoring remains closed throughout that interval.
#[derive(Default)]
#[cfg(any(test, target_os = "switch"))]
pub(crate) struct CourseFence(AtomicU32);

#[cfg(any(test, target_os = "switch"))]
impl CourseFence {
    pub(crate) const CAPACITY: usize = 4;
    pub(crate) const fn new() -> Self { Self(AtomicU32::new(0)) }

    pub(crate) fn begin(&self) -> bool {
        self.0.fetch_update(Ordering::AcqRel, Ordering::Acquire, |pending| {
            (pending < Self::CAPACITY as u32).then_some(pending + 1)
        }).is_ok()
    }

    // An editor release must finish before another course command can see its revision.
    const EDIT: u32 = Self::CAPACITY as u32 + 1;
    pub(crate) fn begin_edit(&self) -> bool {
        self.0.compare_exchange(0, Self::EDIT, Ordering::AcqRel, Ordering::Acquire).is_ok()
    }

    pub(crate) fn pending(&self) -> bool { self.0.load(Ordering::Acquire) != 0 }
    pub(crate) fn complete(&self) { self.0.fetch_sub(1, Ordering::AcqRel); }
    pub(crate) fn complete_edit(&self) { self.0.store(0, Ordering::Release); }
}

/// One ticket per start; a worker replying after cancellation cannot advance the next race.
#[derive(Default)]
pub struct CourseStart(std::sync::atomic::AtomicU32);
impl CourseStart {
    pub const MASK: u32 = 7;
    pub const REBOUND: u32 = 2;
    pub const SYNCED: u32 = 3;
    pub const RESTORING: u32 = 4;
    pub const fn new() -> Self { Self(std::sync::atomic::AtomicU32::new(0)) }
    pub fn queue(&self) -> u32 {
        use std::sync::atomic::Ordering::*;
        let next = |v: u32| (v & !7).wrapping_add(8) | 1;
        next(self.0.fetch_update(AcqRel, Acquire, |v| Some(next(v))).unwrap())
    }
    pub fn advance(&self, from: u32) -> bool {
        use std::sync::atomic::Ordering::*;
        self.0.compare_exchange(from, from.wrapping_add(1), AcqRel, Acquire).is_ok()
    }
    pub fn state(&self) -> u32 { self.0.load(std::sync::atomic::Ordering::Acquire) }
    pub fn finish(&self, ticket: u32) {
        use std::sync::atomic::Ordering::*;
        let _ = self.0.compare_exchange(ticket, ticket & !7, AcqRel, Acquire);
    }
    pub fn cancel(&self) { self.0.fetch_and(!7, std::sync::atomic::Ordering::AcqRel); }
}

/// Constrain the center to the same world rectangle used by path tracing.
fn clamp_to_blast(at: [f32; 2], blast: Option<[[f32; 2]; 2]>) -> [f32; 2] {
    let Some([min, max]) = blast else { return at };
    core::array::from_fn(|axis| at[axis].clamp(min[axis], max[axis]))
}

/// A moving slot's path. Its anchor is the corresponding entry in `Layout::targets`.
#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub(crate) struct SavedPath {
    pub(crate) slot: u8,
    pub(crate) via: Vec<[i32; 2]>,
    pub(crate) speed: u32,
    pub(crate) back_and_forth: bool,
}

fn invalid_saved_paths<E: serde::de::Error>() -> E {
    E::custom("invalid target paths")
}

fn order_saved_paths(paths: &mut [SavedPath]) -> Option<()> {
    if paths.len() > motion::MAX_MOVING_PATHS { return None; }
    for i in 1..paths.len() {
        let mut at = i;
        while at != 0 && paths[at - 1].slot > paths[at].slot {
            paths.swap(at - 1, at);
            at -= 1;
        }
    }
    Some(())
}

fn read_saved_paths<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Vec<SavedPath>>, D::Error> {
    // A present value must be an array. In particular, null cannot stand in for an absent field.
    let mut paths = Vec::<SavedPath>::deserialize(deserializer)?;
    order_saved_paths(&mut paths).ok_or_else(invalid_saved_paths::<D::Error>)?;
    Ok(Some(paths))
}

/// A saved layout's file, `layouts/<id>.json`: its name, its stage (the native id), its use number and its 1 to 30 targets.
/// Each save, load, duplicate and rename stamps the file with one more than the folder's highest use: the hot five's order,
/// with no clock (two uses in one second still order).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    pub schema_version: u32,
    pub name: String,
    pub stage: i32,
    #[serde(default)]
    pub used: u64,
    pub targets: Vec<[f32; 2]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub purple: Vec<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_save: Option<String>,
    #[serde(default, skip_serializing_if = "CoursePrecision::is_default")]
    pub precision: CoursePrecision,
    #[serde(default, deserialize_with = "read_saved_paths", skip_serializing_if = "Option::is_none")]
    pub(crate) paths: Option<Vec<SavedPath>>,
}

impl Layout {
    pub(crate) const LEGACY_FILE_BYTES: u64 = 4 * 1024;
    const MOTION_FILE_BYTES: u64 = 12 * 1024;

    #[cfg(any(test, target_os = "switch"))]
    fn play_stamp(&self) -> u64 {
        let mut state = DefaultHasher::new();
        self.stage.hash(&mut state);
        self.targets.len().hash(&mut state);
        for at in &self.targets {
            at.map(f32::to_bits).hash(&mut state);
        }
        self.purple.hash(&mut state);
        self.precision.selections.hash(&mut state);
        self.precision.options.hash(&mut state);
        self.paths.hash(&mut state);
        self.start_save.hash(&mut state);
        state.finish()
    }

    fn validated_bytes(&self) -> Result<Vec<u8>, StoreError> {
        let name = self.name.trim();
        let named = !name.is_empty() && name.chars().count() <= NAME_CHARS && !name.chars().any(char::is_control);
        let targets = (1..=MAX).contains(&self.targets.len()) && self.targets.iter().flatten().all(|v| v.is_finite());
        if !Self::SCHEMA_VERSIONS.contains(&self.schema_version) || !named || self.stage < 0 || !targets
            || self.purple.iter().any(|&i| usize::from(i) >= self.targets.len())
            || self.schema_version < 3 && !self.precision.is_default()
            || self.precision.options.any_hit && self.precision.options.random
        {
            return Err(StoreError::Parse(<serde_json::Error as serde::de::Error>::custom("not a target layout")));
        }
        let paths_valid = match (self.schema_version, self.paths.as_deref()) {
            (4, Some(paths)) => !paths.is_empty() && motion::CompiledPaths::validate(&self.targets, paths),
            (4, None) | (_, Some(_)) => false,
            (_, None) => true,
        };
        if !paths_valid {
            return Err(StoreError::Parse(invalid_saved_paths()));
        }
        let max = self.file_byte_limit();
        let encoded = serde_json::to_vec(self)?;
        let bytes = encoded.len() as u64;
        if bytes > max { return Err(StoreError::FileTooLarge { bytes, max }); }
        if self.schema_version == 4 {
            let bytes = serde_json::to_vec(&self.precision)?.len() as u64;
            if bytes > Self::LEGACY_FILE_BYTES {
                return Err(StoreError::FileTooLarge { bytes, max: Self::LEGACY_FILE_BYTES });
            }
        }
        if !self.precision.valid() {
            return Err(StoreError::Parse(<serde_json::Error as serde::de::Error>::custom("invalid target precision rules")));
        }
        Ok(encoded)
    }
}

/// A name's most characters (the keyboard's, as Recording's Rename).
const NAME_CHARS: usize = 48;

impl Record for Layout {
    type Error = StoreError;
    type Summary = (String, Layout);
    const SCHEMA_VERSIONS: &'static [u32] = &[1, 2, 3, 4];
    const MAX_FILE_BYTES: u64 = Self::MOTION_FILE_BYTES;

    fn file_byte_limit(&self) -> u64 {
        if self.schema_version == 4 { Self::MOTION_FILE_BYTES } else { Self::LEGACY_FILE_BYTES }
    }

    fn validate(&self) -> Result<(), StoreError> {
        self.validated_bytes().map(drop)
    }

    fn encode(&self) -> Result<Option<Vec<u8>>, StoreError> {
        self.validated_bytes().map(Some)
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn summary(&self, id: &str) -> (String, Layout) {
        (id.to_owned(), self.clone())
    }
}

/// Menu and feature workers share one library. Hold this across the entire
/// read/allocate/write transaction, including the shared name and use counters.
static LAYOUT_WRITES: hos_lock::Mutex<()> = hos_lock::Mutex::new(());

/// The saved layouts' folder under the data folder (`root`).
fn library(root: &Path) -> Store<Layout> {
    Store::new(root.join(DIR))
}

/// Every saved layout, and how many files could not be read. A missing folder is empty: whether it is there decides, not the
/// error's kind (on the console a missing file's error is not `NotFound`; Eden btt-2 and btt-4-1).
pub fn all(root: &Path) -> (Vec<(String, Layout)>, usize) {
    if !root.join(DIR).exists() {
        return (Vec::new(), 0);
    }
    library(root).list().map_or((Vec::new(), 1), |listing| (listing.entries, listing.skipped.len()))
}

/// This stage's layouts in Recording's order (`recording_menu::hot_five` and `ordered`): the five used last, newest
/// first, then the rest by name; and how many of them are the hot five.
pub fn listed(all: &[(String, Layout)], stage: i32) -> (Vec<(String, Layout)>, usize) {
    let mine: Vec<_> = all.iter().filter(|e| e.1.stage == stage).collect();
    let hot = hot_five(mine.iter().map(|e| (e.0.as_str(), e.1.used)));
    (ordered(&mine, &hot, |e| &e.0, |e| &e.1.name).into_iter().copied().cloned().collect(), hot.len())
}

/// The game thread's copy of the hot five (the first `hot` of `listed`), in fixed storage.
#[cfg(any(test, target_os = "switch"))]
pub(crate) fn five_with_rules(listed: &[(String, Layout)], hot: usize, mut rule_for: impl FnMut(&Layout) -> Option<RuleHandle>) -> Five {
    let entries = listed.iter().take(hot).filter_map(|(id, layout)| {
        Some(hot_layout(id, layout, rule_for(layout)?))
    });
    let mut out = [None; HOT];
    for (slot, entry) in out.iter_mut().zip(entries) {
        *slot = Some(entry);
    }
    out
}

#[cfg(any(test, target_os = "switch"))]
pub(crate) fn hot_layout(id: &str, layout: &Layout, rules: RuleHandle) -> Hot {
    let mut hot = Hot { id: FixedPath::new(), name: FixedPath::new(), n: layout.targets.len().min(MAX) as u8,
        at: [[0.0; 2]; MAX], purple: 0, rules, stamp: layout.play_stamp(),
        #[cfg(target_os = "switch")]
        moving: layout.paths.as_ref().is_some_and(|paths| !paths.is_empty()) };
    let _ = (hot.id.write_str(cut(id, 48)), hot.name.write_str(cut(&layout.name, 64)));
    for (d, t) in hot.at.iter_mut().zip(&layout.targets) {
        *d = *t;
    }
    for &i in &layout.purple {
        if usize::from(i) < MAX { hot.purple |= 1u64 << i; }
    }
    hot
}
#[cfg(test)]
fn five(listed: &[(String, Layout)], hot: usize) -> Five {
    five_with_rules(listed, hot, |_| Some(RuleHandle::ANY))
}

/// `s` cut to at most `max` bytes, on a character's edge.
#[cfg(any(test, target_os = "switch"))]
fn cut(s: &str, max: usize) -> &str {
    let mut end = s.len().min(max);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn next_use(all: &[(String, Layout)], existing: u64) -> u64 {
    all.iter().map(|e| e.1.used).fold(existing, u64::max).saturating_add(1)
}

/// Save: `targets` on `stage` as a new file (never over another), named `Layout N · <stage>` with the lowest N this stage's
/// files leave free, and used last. Its id.
#[cfg(test)]
pub(crate) fn save_new_with_precision(root: &Path, stage: i32, stage_name: &str, targets: &[[f32; 2]], purple: u64,
    start_save: Option<String>, precision: &CoursePrecision,
) -> Result<String, StoreError> {
    save_new_with_paths(root, stage, stage_name, targets, purple, start_save, (precision.clone(), Vec::new()))
}

#[cfg(any(test, target_os = "switch"))]
pub(crate) fn save_new_with_paths(root: &Path, stage: i32, stage_name: &str, targets: &[[f32; 2]], purple: u64,
    start_save: Option<String>, (precision, mut paths): (CoursePrecision, Vec<SavedPath>),
) -> Result<String, StoreError> {
    let _mutation = LAYOUT_WRITES.lock();
    let purple = marked_targets(targets.len(), purple).collect();
    let paths = if paths.is_empty() { None } else {
        order_saved_paths(&mut paths).ok_or_else(|| StoreError::Parse(invalid_saved_paths()))?;
        Some(paths)
    };
    write_new_locked(root, stage_name, Layout {
        schema_version: 1, name: String::new(), stage, used: 0, targets: targets.to_vec(), purple, start_save,
        precision, paths,
    })
}

fn marked_targets(n: usize, mask: u64) -> impl Iterator<Item = u8> {
    (0..n.min(MAX)).filter(move |i| mask >> i & 1 != 0).map(|i| i as u8)
}

fn write_new_locked(root: &Path, stage_name: &str, mut layout: Layout) -> Result<String, StoreError> {
    let (all, _) = all(root);
    let names = all.iter().filter(|e| e.1.stage == layout.stage).map(|e| e.1.name.as_str());
    layout.name = lowest_free(|n| format!("Layout {n} · {stage_name}"), names);
    layout.used = next_use(&all, 0);
    layout.schema_version = if layout.paths.is_some() { 4 } else if !layout.precision.is_default() { 3 }
        else if layout.purple.is_empty() && layout.start_save.is_none() { 1 } else { 2 };
    library(root).save_new(&layout)
}

#[cfg(test)]
fn save_new(root: &Path, stage: i32, stage_name: &str, targets: &[[f32; 2]], purple: u64, start_save: Option<String>) -> Result<String, StoreError> {
    save_new_with_precision(root, stage, stage_name, targets, purple, start_save, &ANY_PRECISION)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LayoutUse {
    Updated,
    OrderUnchanged,
}

/// A use of the file `id` makes it newest, except when a Load's new use stamp would put the file over its size limit.
/// Loading still succeeds in that case. Decode failures and an oversized rename remain errors.
pub fn use_file(root: &Path, id: &str, name: Option<&str>) -> Result<LayoutUse, StoreError> {
    let Some(name) = name else {
        return load_for_use(root, id, None).map(|(_, order)| order);
    };
    let _mutation = LAYOUT_WRITES.lock();
    let lib = library(root);
    let mut layout = lib.load(id)?;
    layout.name = name.trim().to_owned();
    update_use(&lib, id, &mut layout, false)
}

/// Play exactly the record that qualified. Check the requested stage before
/// touching its file or scanning the other layouts to advance its use stamp.
pub(crate) fn load_for_use(root: &Path, id: &str, stage: Option<i32>) -> Result<(Layout, LayoutUse), StoreError> {
    load_for_use_matching(root, id, stage, |_| true)
}

#[cfg(any(test, target_os = "switch"))]
pub(crate) fn load_candidate(root: &Path, id: &str, stage: i32) -> Result<Layout, StoreError> {
    let layout = library(root).load(id)?;
    if layout.stage == stage { Ok(layout) } else { Err(StoreError::NotFound(id.to_owned())) }
}

#[cfg(any(test, target_os = "switch"))]
pub(crate) fn finish_layout_use(root: &Path, id: &str, stage: i32, stamp: u64) -> Result<(Layout, LayoutUse), StoreError> {
    load_for_use_matching(root, id, Some(stage), |layout| layout.play_stamp() == stamp)
}

fn load_for_use_matching(root: &Path, id: &str, stage: Option<i32>, matches: impl FnOnce(&Layout) -> bool) -> Result<(Layout, LayoutUse), StoreError> {
    let _mutation = LAYOUT_WRITES.lock();
    let lib = library(root);
    let mut layout = lib.load(id)?;
    if stage.is_some_and(|stage| stage != layout.stage) || !matches(&layout) {
        return Err(StoreError::NotFound(id.to_owned()));
    }
    let order = update_use(&lib, id, &mut layout, true)?;
    Ok((layout, order))
}

fn update_use(lib: &Store<Layout>, id: &str, layout: &mut Layout, keep_on_limit: bool) -> Result<LayoutUse, StoreError> {
    let previous = layout.used;
    layout.used = lib.list_excluding(Some(id)).map_or_else(
        |_| next_use(&[], previous),
        |listing| next_use(&listing.entries, previous),
    );
    match lib.overwrite(id, layout) {
        Ok(()) => Ok(LayoutUse::Updated),
        Err(StoreError::FileTooLarge { .. }) if keep_on_limit => {
            layout.used = previous;
            Ok(LayoutUse::OrderUnchanged)
        }
        Err(error) => Err(error),
    }
}

/// Duplicate: a copy of `id` as a new file, `Layout N · <stage>`, used last. The copy's id.
pub fn duplicate(root: &Path, id: &str, stage_name: &str) -> Result<String, StoreError> {
    let _mutation = LAYOUT_WRITES.lock();
    let mut layout = library(root).load(id)?;
    let purple = layout.purple.iter().fold(0u64, |mask, &i| mask | 1u64 << i);
    layout.purple.clear();
    layout.purple.extend(marked_targets(layout.targets.len(), purple));
    write_new_locked(root, stage_name, layout)
}

/// Delete a saved course without racing a worker's outstanding use stamp.
pub fn delete(root: &Path, id: &str) -> Result<(), StoreError> {
    let _mutation = LAYOUT_WRITES.lock();
    library(root).delete(id)
}

/// A count and its noun: `1 target`, `6 targets`, `1 file`.
fn counted(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

pub fn targets_label(n: usize) -> String {
    counted(n, "target", "targets")
}

/// The Saved layouts list's two footer lines: the layout under the cursor, then the keys (and the files skipped, if any).
pub fn list_footer(rows: &[(String, Layout)], cursor: usize, skipped: usize) -> String {
    let first = rows.get(cursor).map_or_else(
        || "No saved layouts on this stage yet. ZL + Down saves one while placing".to_owned(),
        |(_, l)| format!("{} · {}", l.name, targets_label(l.targets.len())),
    );
    let note = if skipped > 0 { format!("   {} skipped", counted(skipped, "file", "files")) } else { String::new() };
    format!("{first}\nA open   B back{note}")
}

/// How `projectile_breaks` searches: not at all, until the first qualifying overlap (a break only), or for the deepest (a grade).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Search {
    Off,
    First,
    Deepest,
}

/// Only P1's owned pool and ArticleModule supply objects; Off performs no discovery or hit reads. An article's hit counts as
/// `Breaks on` (`rule`, with `aerial` Player 1's own status) allows that hit (rc.15, both practice games: docs/DECISIONS.md).
pub fn projectile_breaks(
    search: Search, rule: u8, aerial: bool, spot: [f32; 2], pool: impl IntoIterator<Item = usize>, get: impl Fn(i32, i32) -> usize + Copy,
    read: impl FnMut(usize) -> Option<([eggs::Hit; super::hitbox::SLOTS as usize], usize)>,
) -> Option<f32> {
    projectile_contact(search, rule, aerial, spot, pool, get, read).map(|(_, depth)| depth)
}

/// The same overlap, with the winning article for attributing the scored hit.
pub fn projectile_contact(
    search: Search, rule: u8, aerial: bool, spot: [f32; 2], pool: impl IntoIterator<Item = usize>, get: impl Fn(i32, i32) -> usize + Copy,
    mut read: impl FnMut(usize) -> Option<([eggs::Hit; super::hitbox::SLOTS as usize], usize)>,
) -> Option<(usize, f32)> {
    if search == Search::Off {
        return None;
    }
    let mut best = None;
    for article in pool.into_iter().chain(super::hitbox::article_instances(true, get)) {
        if !pointer_ok(article) {
            continue;
        }
        let Some((hits, n)) = read(article) else { continue };
        for hit in &hits[..n] {
            if hit.3 <= 0.0 || !eggs::counts(rule, aerial, hit.3) {
                continue;
            }
            if let Some(depth) = eggs::depth(hit, spot) {
                match search {
                    Search::Off => return None,
                    Search::First => return Some((article, depth)),
                    Search::Deepest if best.is_none_or(|(_, previous)| depth > previous) => best = Some((article, depth)),
                    Search::Deepest => {}
                }
            }
        }
    }
    best
}

fn remove_slot_bit(mask: u32, slot: usize) -> u32 {
    let lower = (1 << slot) - 1;
    (mask & lower) | ((mask >> 1) & !lower)
}

/// Shared placing controls, without stage bounds or projection.
pub fn placing_motion(p: &Pad, was: u16, repeat_age: &mut u8) -> [f32; 2] {
    let (tilt, unit) = placing_parts(p, was, repeat_age);
    [0, 1].map(|i| tilt[i] + unit[i])
}

// Keep the two terms so BTT retains its original (cursor + tilt) + unit rounding.
fn placing_parts(p: &Pad, was: u16, repeat_age: &mut u8) -> ([f32; 2], [f32; 2]) {
    let down = |k: u8| p.held & bit(k) != 0;
    let pad = p.held & DPAD;
    *repeat_age = repeat_age.saturating_add(1) * u8::from(pad != 0 && pad == was & DPAD);
    let repeat = *repeat_age == 0 || *repeat_age >= 15 && *repeat_age % 2 == 1;
    let step = f32::from(pad != 0 && !down(ZL) && !down(B) && repeat);
    let unit = [[DPAD_RIGHT, DPAD_LEFT], [DPAD_UP, DPAD_DOWN]].map(|[hi, lo]| step * (f32::from(down(hi)) - f32::from(down(lo))));
    let tilt = [0, 1].map(|i| p.stick[i] * SPEED * f32::from(p.stick[i].abs() >= DEAD));
    (tilt, unit)
}

fn too_close(targets: &[[f32; 2]], [x, y]: [f32; 2]) -> bool {
    targets.iter().any(|&[tx, ty]| (tx - x).hypot(ty - y) < APART)
}

// restriction: btt-placement-terrain
const UNVERIFIED_POSITION: &str = "Cannot verify this position · target not placed";

#[cfg(any(test, target_os = "switch"))]
fn point_refusal(check: PointCheck) -> Option<&'static str> {
    // restriction: btt-placement-terrain
    match check {
        PointCheck::Legal => None,
        // restriction: btt-placement-terrain
        PointCheck::InsideSolid => Some("Inside stage · target not placed"),
        PointCheck::OutsideBlast => Some("Outside blast lines · target not placed"),
        PointCheck::Unread => Some(UNVERIFIED_POSITION), // restriction: btt-placement-terrain
    }
}

/// A snap can leave the previous air chain. Admit its exact center through
/// the chain first, then independently certify that center when necessary.
#[cfg(any(test, target_os = "switch"))]
pub(crate) fn snap_point_check(
    point: [f32; 2],
    origin: Option<[f32; 2]>,
    mut check: impl FnMut([f32; 2], Option<[f32; 2]>) -> PointCheck,
) -> PointCheck {
    let chain = check(point, origin);
    if chain == PointCheck::Legal || origin.is_none() {
        chain
    } else {
        check(point, None)
    }
}

type CursorFace = [[f32; 2]; 2];
type CursorContact = ([f32; 2], Option<CursorFace>);

type SnapProject<'a> = dyn FnMut([f32; 2], [f32; 2]) -> Option<([f32; 2], Option<[f32; 2]>)> + 'a;

/// The layout's identity for the session's best: its target positions to half a unit, in no order.
fn key(at: &[[f32; 2]], purple: u64) -> u64 {
    let h = |v: f32, m: u64| ((v * 2.0).round() as i64 as u64).wrapping_mul(m);
    at.iter().fold(at.len() as u64, |k, p| k.wrapping_add(h(p[0], 0x9E37_79B9_7F4A_7C15) ^ h(p[1], 0xC2B2_AE3D_27D4_EB4F)))
        ^ purple.wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AttemptChange {
    Fresh,
    Retry,
}

#[cfg(any(test, target_os = "switch"))]
pub(crate) const PATH_DOTS: usize = 96;

#[derive(Clone, Copy, PartialEq, Eq)]
enum SnapHold { Up, Active, Standby }

/// The mode's state. Fixed storage, no allocation: a game thread owns it.
pub struct Btt {
    phase: Phase,
    /// The current layout, which of its targets this run has broken, and the cursor.
    at: [[f32; 2]; MAX],
    n: usize,
    #[cfg(any(test, feature = "diag"))]
    path: Option<motion::MotionPath<2>>,
    editor: editor::PathEditor,
    paths: motion::CompiledPaths,
    poses: [[[f32; 2]; motion::MAX_MOVING_PATHS]; 2],
    paths_handle: RuleHandle,
    // Surviving source slots in the current rule handle, in target order.
    allowed_paths: u32,
    path_signature: u64,
    path_generation: u32,
    broken: u64,
    attempt_change: Option<AttemptChange>,
    wrong_flash: u32,
    wrong_impacts: [[f32; 2]; motion::MAX_MOVING_PATHS],
    purple: u64,
    rules: RuleHandle,
    kind: bool,
    queued: u8,
    queued_purple: u32,
    queued_snap: u32,
    queued_proof: PlacementProof,
    start_queued: bool,
    placement_revision: u32,
    #[cfg(target_os = "switch")]
    pub(crate) terrain_load: Option<TerrainLoad>,
    reload: bool,
    bursts: Bursts,
    layout_pending: bool,
    cursor: [f32; 2],
    cursor_certified: Option<[f32; 2]>,
    cursor_proof: u32,
    #[cfg(any(test, target_os = "switch"))]
    cursor_epoch: u32,
    cursor_provisional: bool,
    cursor_move: Option<[[f32; 2]; 2]>,
    cursor_rest: Option<CursorFace>,
    cursor_pending_face: Option<CursorFace>,
    /// Free aim while the hold owns input. The displayed point is the projection.
    snap_aim: Option<[f32; 2]>,
    snap_hold: SnapHold,
    snap_certified: bool,
    /// The existing movement slot holds a projection pending native certification.
    snap_pending: bool,
    cursor_lines: super::edge_juggle::perfect::CursorLines,
    /// The clock in game frames, and the frames left of Done.
    frames: u32,
    left: u16,
    /// The last poll's buttons, the D-pad repeat counter and whether B is still a clean undo.
    was: u16,
    placement_input: editor::ButtonHandback,
    rep: u8,
    clean: bool,
    /// Bit 0 tracks a neutral movement stick, bit 1 a neutral attack stick, on the previous Ready poll.
    neutral_sticks: u8,
    /// The message showing (or the question standing) and the frames it has left.
    msg: (FixedPath<96>, u16),
    /// The saved layout chosen with ZL + Left / Right (an index into `five`), this stage's hot five, and the ask for the writer.
    pick: Option<usize>,
    five: Five,
    pending_hot: Option<Hot>,
    ask: Option<Ask>,
    stage: i32,
    /// The current stage blast bounds and P1's height for the initial cursor.
    blast: Option<[[f32; 2]; 2]>,
    here: f32,
    kept: [KeptLayout; KEPT],
    /// The session's best per layout (its key, frames), and the one of the run just done.
    best: [Option<(u64, u32)>; BESTS],
    course_signature: u64,
    // Set when the immutable course is adopted for the attempt.
    requirement_hud: RequirementHud,
    assignment_signature: u64,
    top: u32,
    pub(crate) streak: super::hit_streak::Streak,
    #[cfg(any(test, feature = "diag"))]
    shown: FixedPath<96>,
    /// The clock keeper (`keeper`) and its rivals' passes since its last.
    owner: (usize, u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RequirementHud {
    Empty,
    AnyHit,
    Single(u32),
    AnySelected,
    Random,
}

impl Btt {
    pub const IDLE: Btt = Btt {
        phase: Phase::Off,
        at: [[0.0; 2]; MAX],
        n: 0,
        #[cfg(any(test, feature = "diag"))]
        path: None,
        editor: editor::PathEditor::EMPTY,
        paths: motion::CompiledPaths::EMPTY,
        poses: [[[0.0; 2]; motion::MAX_MOVING_PATHS]; 2],
        paths_handle: RuleHandle::ANY,
        allowed_paths: u32::MAX,
        path_signature: 0,
        path_generation: 0,
        broken: 0,
        attempt_change: None,
        wrong_flash: 0,
        wrong_impacts: [[0.0; 2]; motion::MAX_MOVING_PATHS],
        purple: 0,
        rules: RuleHandle::ANY,
        kind: false,
        queued: 0,
        queued_purple: 0,
        queued_snap: 0,
        queued_proof: PlacementProof::EMPTY,
        start_queued: false,
        placement_revision: 0,
        #[cfg(target_os = "switch")]
        terrain_load: None,
        reload: false,
        bursts: [None; 2],
        layout_pending: false,
        cursor: [0.0; 2],
        cursor_certified: None,
        cursor_proof: 1,
        #[cfg(any(test, target_os = "switch"))]
        cursor_epoch: 0,
        cursor_provisional: false,
        cursor_move: None,
        cursor_rest: None,
        cursor_pending_face: None,
        snap_aim: None,
        snap_hold: SnapHold::Up,
        snap_certified: false,
        snap_pending: false,
        cursor_lines: super::edge_juggle::perfect::CursorLines::EMPTY,
        frames: 0,
        left: 0,
        was: 0,
        placement_input: editor::ButtonHandback::EMPTY,
        rep: 0,
        clean: false,
        neutral_sticks: 0,
        msg: (FixedPath::new(), 0),
        pick: None,
        five: [None; HOT],
        pending_hot: None,
        ask: None,
        stage: i32::MIN,
        blast: None,
        here: 0.0,
        kept: [KeptLayout::EMPTY; KEPT],
        best: [None; BESTS],
        course_signature: 0,
        requirement_hud: RequirementHud::Empty,
        assignment_signature: 0,
        top: 0,
        streak: super::hit_streak::Streak::EMPTY,
        #[cfg(any(test, feature = "diag"))]
        shown: FixedPath::new(),
        owner: (0, 2),
    };

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn attempt_change(&self) -> Option<AttemptChange> { self.attempt_change }

    pub fn attempt_ready(&mut self) { self.attempt_change = None; }

    pub fn show_requirements(&mut self, course: &CoursePrecision) {
        self.requirement_hud = match course.required_hits() {
            [] if course.options.any_hit => RequirementHud::AnyHit,
            [] => RequirementHud::Empty,
            _ if course.options.random => RequirementHud::Random,
            [hit] => RequirementHud::Single(hit.number),
            _ => RequirementHud::AnySelected,
        };
    }

    pub fn red_mask(&self) -> u32 { self.red() as u32 }

    pub fn wrong_feedback(&mut self, flash: u32, wrong: u32) {
        self.wrong_flash = if self.phase == Phase::Running { flash } else { 0 };
        let mut impacts = self.wrong_flash & wrong;
        while impacts != 0 {
            let slot = impacts.trailing_zeros() as usize;
            impacts &= impacts - 1;
            if self.precision_target(slot) && self.moving_slot(slot) {
                if let Some(index) = self.placed_path_index(slot) {
                    self.wrong_impacts[index] = self.target_position(slot);
                }
            }
        }
        if wrong != 0 && self.phase == Phase::Running && self.msg.1 == 0 {
            self.say(false, format_args!("Wrong hit"));
            self.msg.1 = super::btt_precision::FLASH_TICKS as u16;
        }
    }

    pub fn precision_target(&self, index: usize) -> bool {
        index < self.n && (self.purple | self.broken) & (1 << index) == 0
    }

    pub fn layout(&self) -> &[[f32; 2]] {
        &self.at[..self.n]
    }

    /// The sample committed by the last keeper pass, or the anchor before the first one.
    pub fn target_position(&self, slot: usize) -> [f32; 2] {
        self.sampled_position(slot, false)
    }

    /// The pose the next accepted keeper pass will score.
    pub fn next_target_position(&self, slot: usize) -> [f32; 2] {
        self.sampled_position(slot, true)
    }

    fn sampled_position(&self, slot: usize, next: bool) -> [f32; 2] {
        let anchor = self.at[slot];
        if let Some(tick) = self.preview_tick() {
            if tick > 0 {
                if let Some(index) = self.placed_path_index(slot) { return self.poses[0][index]; }
            }
            return anchor;
        }
        if !matches!(self.phase, Phase::Running | Phase::Done) || self.frames <= u32::from(!next) {
            return anchor;
        }
        #[cfg(any(test, feature = "diag"))]
        if let Some(path) = self.path.as_ref().filter(|_| slot == motion::SPIKE_SLOT) {
            return path.position(anchor, self.frames - u32::from(!next));
        }
        if self.path_signature == 0 { return anchor; }
        self.placed_path_index(slot).map_or(anchor, |index| self.poses[usize::from(next)][index])
    }

    fn placed_path_index(&self, slot: usize) -> Option<usize> {
        self.paths.index(motion::source_path_slot(self.allowed_paths, slot)?)
    }

    pub(crate) fn moving_slot(&self, slot: usize) -> bool {
        #[cfg(any(test, feature = "diag"))]
        if self.path.is_some() && slot == motion::SPIKE_SLOT { return true; }
        self.path_signature != 0 && self.placed_path_index(slot).is_some()
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn target_visible(&self, slot: usize) -> bool {
        slot < self.n && self.broken & (1 << slot) == 0
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn wrong_markers(&self) -> impl Iterator<Item = (usize, [f32; 2])> + '_ {
        (0..self.n)
            .filter(|&slot| self.phase == Phase::Running && self.precision_target(slot)
                && self.wrong_flash & (1 << slot) != 0 && self.moving_slot(slot))
            .filter_map(|slot| {
                let index = self.placed_path_index(slot)?;
                Some((index, self.wrong_impacts[index]))
            })
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn visit_path_dots(&self, mut visit: impl FnMut([f32; 2], bool)) {
        if self.phase != Phase::Placing || !self.paths_current() { return; }
        let draft = self.path_draft();
        if self.path_signature == 0 && draft.is_none() { return; }
        let draft_slot = draft.map(|(slot, _)| slot);
        let draft_path = draft.and_then(|(_, draft)| draft.render_path());
        let selected = draft_slot.or_else(|| self.selected_path_slot());
        let routes = || self.layout().iter().enumerate().filter_map(|(slot, &anchor)| {
            let route = if draft_slot == Some(slot) {
                draft_path.as_ref()
            } else {
                motion::source_path_slot(self.allowed_paths, slot).and_then(|source| self.paths.route(source))
            };
            Some((slot, anchor, route?))
        });
        let count = routes().count();
        for (index, (slot, anchor, route)) in routes().enumerate() {
            let budget = PATH_DOTS / count + usize::from(index < PATH_DOTS % count);
            route.visit_dots(anchor, budget as u32, |point| visit(point, selected == Some(slot)));
        }
    }

    pub fn paths_current(&self) -> bool { self.paths_handle == self.rules }

    #[cfg(any(test, target_os = "switch"))]
    pub fn has_moving_paths(&self) -> bool {
        #[cfg(any(test, feature = "diag"))]
        if self.path.is_some() { return true; }
        self.path_signature != 0
    }

    pub fn allowed_path_slots(&self) -> u32 { self.allowed_paths }

    /// An undo/option snapshot from the active immutable route, with the exact anchor.
    pub(crate) fn path_edit(&self, slot: usize) -> Option<motion::PathEdit> {
        let &anchor = self.layout().get(slot)?;
        if !self.paths_current() { return None; }
        let source = motion::source_path_slot(self.allowed_paths, slot)?;
        let mut edit = self.paths.path_edit(source, anchor)?;
        edit.slot = slot as u8;
        Some(edit)
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn path_edit_matches(&self, edit: &motion::PathEdit, prior: RuleHandle, mask: u32) -> bool {
        (self.phase == Phase::Placing || self.phase == Phase::Ready && self.reload)
            && self.paths_current() && self.rules == prior && self.allowed_paths == mask
            && self.layout().get(usize::from(edit.slot)).is_some_and(|at| at.map(f32::to_bits) == edit.anchor.map(f32::to_bits))
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn path_edit_anchor_settled(&self, slot: u8) -> bool {
        usize::from(slot) < self.n
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn apply_path_edit(&mut self, handle: RuleHandle) {
        self.allowed_paths = u32::MAX;
        // Retracing an identical route after slot reuse can reuse its immutable handle.
        if self.rules == handle {
            self.path_signature = self.paths.signature(self.allowed_paths);
            self.path_generation = self.path_generation.wrapping_add(1);
        }
        self.replace_course_rules(handle);
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn placement_revision(&self) -> u32 { self.placement_revision }

    /// The writer compiled the geometry for this immutable course. Install it once,
    /// together with its best-time signature, while the game owns the mode.
    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn adopt_paths(&mut self, handle: RuleHandle, compiled: &motion::CompiledPaths, signature: u64) {
        if handle != self.rules || self.paths_current() { return; }
        self.paths = *compiled;
        self.paths_handle = handle;
        self.path_signature = if self.allowed_paths == u32::MAX { signature }
            else { compiled.placement_signature(self.layout(), self.allowed_paths) };
        self.path_generation = self.path_generation.wrapping_add(1);
        if self.path_signature != 0 && self.frames != 0 && matches!(self.phase, Phase::Running | Phase::Done) {
            self.poses = [self.frames - 1, self.frames].map(|tick| self.paths.sample(self.layout(), self.allowed_paths, tick));
        }
    }

    fn refresh_placement_signature(&mut self) {
        self.path_signature = self.paths.placement_signature(self.layout(), self.allowed_paths);
    }

    /// Moving helpers retain their identity over a run and retire on a new attempt.
    pub fn target_key(&self, slot: usize, [x, y]: [f32; 2]) -> u64 {
        if self.moving_slot(slot) {
            return MOVING_KEY_TAG | (u64::from(self.path_generation) << 8) | slot as u64;
        }
        (u64::from(x.to_bits()) << 32) | u64::from(y.to_bits())
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(crate) const fn is_moving_target_key(key: u64) -> bool { key & MOVING_KEY_TAG == MOVING_KEY_TAG }

    pub fn course_rules(&self) -> RuleHandle { self.rules }

    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn course_rule_roots(&self) -> [RuleHandle; COURSE_MODE_RULE_ROOTS] {
        let mut roots = [RuleHandle::ANY; COURSE_MODE_RULE_ROOTS];
        roots[0] = self.rules;
        if let Some(Ask::Save(_, _, _, _, rules, ..)) = self.ask {
            roots[1] = rules;
        }
        for (out, entry) in roots[2..2 + KEPT].iter_mut().zip(&self.kept) {
            *out = entry.rules;
        }
        for (out, saved) in roots[2 + KEPT..2 + KEPT + HOT].iter_mut().zip(&self.five) {
            if let Some(saved) = saved { *out = saved.rules; }
        }
        if let Some(hot) = self.pending_hot() {
            roots[2 + KEPT + HOT] = hot.rules;
        }
        roots
    }

    pub(crate) fn replace_course_rules(&mut self, rules: RuleHandle) {
        self.rules = rules;
        self.set_attempt_signatures(0, 0);
    }

    pub fn set_attempt_signatures(&mut self, course: u64, assignments: u64) {
        self.course_signature = course;
        self.assignment_signature = assignments;
    }

    fn best_key(&self) -> u64 {
        let layout = key(self.layout(), self.purple);
        // The fixed diagnostic course has its own session best at the same anchor.
        #[cfg(any(test, feature = "diag"))]
        let layout = if self.path.is_some() { layout ^ 0xa9ac_7d21_558e_5cc3 } else { layout };
        layout ^ self.path_signature.rotate_left(7) ^ self.course_signature.rotate_left(17) ^ self.assignment_signature.rotate_left(39)
    }

    fn red(&self) -> u64 {
        ((1u64 << self.n) - 1) & !self.purple
    }

    pub fn take_reload(&mut self) -> bool {
        core::mem::take(&mut self.reload)
    }

    /// Each breakable slot keeps its index as other targets are broken.
    pub fn lockon_spots(&self) -> [Option<[f32; 2]>; MAX] {
        core::array::from_fn(|i| {
            self.lockon_slot_live(i).then(|| self.target_position(i))
        })
    }

    /// Native helpers can use the committed pose or the pose for the next interval.
    pub fn lockon_targets(&self, next: bool) -> [Option<super::lockon::Target>; MAX] {
        core::array::from_fn(|slot| self.lockon_slot_live(slot).then(|| {
            let at = if next { self.next_target_position(slot) } else { self.target_position(slot) };
            super::lockon::Target { key: self.target_key(slot, at), at }
        }))
    }

    fn lockon_slot_live(&self, slot: usize) -> bool {
        self.phase == Phase::Running && slot < self.n && self.broken >> slot & 1 == 0
    }

    pub fn practice_fields(&self) -> super::practice_state::Fields {
        use super::practice_state::Fields;
        let phase = match self.phase {
            Phase::Off => "off",
            Phase::Placing => "placing",
            Phase::Ready => "ready",
            Phase::Running => "live",
            Phase::Done => "done",
        };
        Fields {
            phase,
            wizard_step: if self.phase == Phase::Placing { "targets" } else { "" },
            wizard_selection: self.pick.map_or("", |_| "saved_layout"),
            wizard_value: self.pick.map(|index| index as u32),
            wizard_point: self.draw_cursor(),
            score: Some(self.broken.count_ones()),
            target_count: Some(self.red().count_ones()),
            attempt_frames: Some(self.frames),
            remaining_frames: (self.phase == Phase::Done).then_some(u32::from(self.left)),
            best: super::practice_games::best_time(&self.best, self.best_key()),
            last_outcome: if self.phase == Phase::Done { "complete" } else { "" },
            ..Fields::default()
        }
    }

    pub fn cursor(&self) -> Option<[f32; 2]> {
        (self.phase == Phase::Placing).then_some(self.cursor)
    }

    /// What to draw: each unbroken target, the break animations, the cursor (the pools of `panes::EGG_POOLS`).
    pub fn look(&self) -> [Option<([f32; 2], EggLook)>; LOOKS] {
        self.look_with_cursor(self.cursor())
    }

    pub(crate) fn draw_cursor(&self) -> Option<[f32; 2]> {
        if self.phase != Phase::Placing { return None; }
        if self.cursor_provisional { Some(self.cursor) } else { self.cursor_certified }
    }

    fn look_with_cursor(&self, at: Option<[f32; 2]>) -> [Option<([f32; 2], EggLook)>; LOOKS] {
        let mut pointer = EGG_WHOLE;
        pointer.picture = EggPicture::Cursor;
        pointer.purple = self.kind;
        let hovered = at.and_then(|_| self.hovered_removal_slot());
        if hovered.is_some_and(|slot| slot >= self.n) { pointer.scale = 1.25; }
        let live = (0..self.n).filter(|i| self.broken >> i & 1 == 0);
        let whole = live.map(|i| {
            let purple = self.purple >> i & 1 != 0;
            let wrong = self.phase == Phase::Running && !purple && self.wrong_flash >> i & 1 != 0
                && !(self.placed_path_index(i).is_some() && self.moving_slot(i));
            let scale = if hovered == Some(i) { 1.25 } else { EGG_WHOLE.scale };
            (self.target_position(i), EggLook { purple, wrong, scale, ..EGG_WHOLE })
        });
        let bursts = self.bursts.into_iter().flatten().map(eggs::burst);
        let cursor = at.filter(|_| self.preview_tick().is_none()).map(|c| (c, pointer));
        let mut out = [None; LOOKS];
        for (slot, pic) in out.iter_mut().zip(whole.chain(bursts).chain(cursor)) {
            *slot = Some(pic);
        }
        out
    }

    /// Input can start a run before the game advances. Its committed layout remains
    /// visible until the first active-target sample, when the world board takes over.
    pub fn editor_pictures(&self) -> Option<[eggs::Look; LOOKS]> {
        match self.phase {
            Phase::Placing | Phase::Ready => Some(self.look_with_cursor(self.draw_cursor())),
            Phase::Running | Phase::Done if self.layout_pending => {
                let mut pictures = [None; LOOKS];
                for (i, (slot, &at)) in pictures.iter_mut().zip(self.layout()).enumerate() {
                    *slot = Some((at, EggLook { purple: self.purple >> i & 1 != 0, ..EGG_WHOLE }));
                }
                Some(pictures)
            }
            _ => None,
        }
    }

    /// Active targets and their break animation advance with the simulation.
    pub fn sample_simulation_pictures(&mut self) -> [eggs::Look; LOOKS] {
        if matches!(self.phase, Phase::Running | Phase::Done) {
            self.layout_pending = false;
            self.look()
        } else {
            [None; LOOKS]
        }
    }

    pub fn five(&self) -> &Five {
        &self.five
    }

    /// What the writer thread is to do (a Save, a Load's use, a Delete), once.
    pub fn take_ask(&mut self) -> Option<Ask> {
        self.ask.take()
    }

    fn count(&self) -> usize {
        self.five.iter().flatten().count()
    }

    /// Whether `fighter`'s pass ticks the clock: the first to pass keeps it, and another takes it after the keeper missed two
    /// passes in a row (a swap replaced it); Ice Climbers' Nana passes too and does not tick it twice.
    pub fn keeper(&mut self, fighter: usize) -> bool {
        self.owner.1 += 1;
        if self.owner.0 == fighter || self.owner.1 > 2 {
            self.owner = (fighter, 0);
        }
        self.owner.1 == 0
    }

    /// Say `args` (a message, or a question for a second); true when that question was standing: it is answered.
    fn say(&mut self, ask: bool, args: fmt::Arguments) -> bool {
        let mut text = FixedPath::<96>::new();
        let _ = text.write_fmt(args);
        let yes = ask && self.msg.1 > 0 && self.msg.0.as_str() == text.as_str();
        self.msg = [(text, [SHOW, ASK][usize::from(ask)]), (FixedPath::new(), 0)][usize::from(yes)];
        yes
    }

    /// The writer thread listed this stage's layouts: its hot five. The chosen layout stays chosen while it is in the five;
    /// `saved` answers a Save, whose new file is the first of the five and is chosen.
    pub fn adopt(&mut self, five: Five, receipt: SaveReceipt) {
        let saved = receipt != SaveReceipt::Listed;
        let chosen = self.pick.and_then(|p| self.five[p]).map(|h| h.id);
        self.five = five;
        let same = chosen.and_then(|id| five.iter().position(|h| h.is_some_and(|h| h.id.as_str() == id.as_str())));
        let count = self.count();
        self.pick = if saved { Some(0) } else { same.or(self.pick.map(|p| p.min(count.saturating_sub(1)))) }.filter(|p| *p < count);
        match (receipt, five[0].as_ref()) {
            (SaveReceipt::Listed, _) => {}
            (SaveReceipt::Saved, Some(first)) => {
                self.say(false, format_args!("Saved: {}", first.name.as_str()));
            }
            (SaveReceipt::Omitted, Some(first)) => {
                // restriction: btt-placement-terrain
                self.say(false, format_args!("Saved · refused targets left out · {}", first.name.as_str()));
            }
            (SaveReceipt::Saved | SaveReceipt::SavedUnnamed, _) => {
                self.say(false, format_args!("Layout saved"));
            }
            (SaveReceipt::Omitted | SaveReceipt::OmittedUnnamed, _) => {
                // restriction: btt-placement-terrain
                self.say(false, format_args!("Saved · refused targets left out"));
            }
            (SaveReceipt::BatchSaved, _) => {
                self.say(false, format_args!("Layouts saved"));
            }
            (SaveReceipt::BatchOmitted, _) => {
                // restriction: btt-placement-terrain
                self.say(false, format_args!("Layouts saved · refused targets left out"));
            }
        }
    }

    /// Facts from the live fighter pass, also used by input while simulation is held.
    pub fn sense(&mut self, blast: Option<[[f32; 2]; 2]>, here: f32) {
        self.blast = blast;
        if here.is_finite() {
            self.here = here;
        }
    }

    /// Explicit diagnostic fixture for a fresh, empty placement. It belongs only
    /// to this session and follows the ordinary Ready and Retry lifecycle.
    #[cfg(any(test, feature = "diag"))]
    pub fn start_path_spike(&mut self, anchor: [f32; 2]) -> bool {
        if self.phase != Phase::Placing || self.n != 0 || !anchor.into_iter().all(f32::is_finite) {
            return false;
        }
        self.at[motion::SPIKE_SLOT] = anchor;
        self.n = 1;
        self.purple = 0;
        self.replace_course_rules(RuleHandle::ANY);
        self.path = Some(motion::MotionPath::new(motion::SPIKE_PATH, motion::SPIKE_SPEED));
        self.restart(AttemptChange::Fresh);
        true
    }

    /// Keeper frame count and helper identity for the diagnostic trace.
    #[cfg(any(test, feature = "diag"))]
    pub fn path_sample(&self) -> Option<(u32, u64)> {
        self.path_slot_sample(motion::SPIKE_SLOT)
    }

    #[cfg(any(test, feature = "diag"))]
    pub fn path_slot_sample(&self, slot: usize) -> Option<(u32, u64)> {
        self.moving_slot(slot).then(|| (self.frames, self.target_key(slot, self.at[slot])))
    }

    #[cfg(any(test, feature = "diag"))]
    fn discard_path_spike(&mut self) {
        if self.path.take().is_some() {
            self.n = 0;
            self.broken = 0;
            self.bursts = [None; 2];
            self.layout_pending = false;
        }
    }

    fn start(&mut self) {
        #[cfg(any(test, feature = "diag"))]
        self.discard_path_spike();
        (self.phase, self.broken, self.bursts) = (Phase::Placing, 0, [None; 2]);
        self.resume_placement_input();
        self.clear_cursor_move();
        self.cursor = clamp_to_blast([0.0, self.here + 15.0], self.blast);
        self.attempt_change = None;
        self.wrong_flash = 0;
    }

    fn ready(&mut self, change: AttemptChange) {
        self.clear_cursor_move();
        self.clear_path_editor();
        self.path_generation = self.path_generation.wrapping_add(1);
        if self.attempt_change != Some(AttemptChange::Fresh) {
            self.attempt_change = Some(change);
        }
        self.wrong_flash = 0;
        if self.streak.enabled() {
            self.streak.restart(true);
        }
        (self.phase, self.broken, self.bursts) = (Phase::Ready, 0, [None; 2]);
        (self.frames, self.left) = (0, 0);
        self.interrupt_input();
    }

    pub(crate) fn interrupt_input(&mut self) {
        self.neutral_sticks = 0;
        self.resume_placement_input();
    }

    fn restart(&mut self, change: AttemptChange) {
        self.ready(change);
        self.reload = true;
    }

    /// The stage in play (every pass): a new one keeps this stage's layout for the session and takes its own, empty if it has
    /// none, and opens Ready or Placing as the layout says. True when it changed: the stage's saved layouts are to be listed.
    pub fn enter(&mut self, stage: i32) -> bool {
        if stage == self.stage {
            return false;
        }
        #[cfg(any(test, feature = "diag"))]
        self.discard_path_spike();
        self.clear_path_editor();
        self.pending_hot = None;
        let old = self.kept.iter().position(|k| k.stage == self.stage);
        let i = old.unwrap_or_else(|| {
            self.kept.rotate_left(1);
            KEPT - 1
        });
        self.discard_placements();
        self.kept[i] = KeptLayout { stage: self.stage, at: self.at, n: self.n, purple: self.purple, rules: self.rules, allowed_paths: self.allowed_paths };
        let KeptLayout { at, n, purple, rules, allowed_paths, .. } = self.kept.iter().find(|k| k.stage == stage)
            .copied().unwrap_or(KeptLayout::EMPTY);
        (self.stage, self.at, self.n, self.purple, self.five, self.pick) = (stage, at, n, purple, [None; HOT], None);
        self.allowed_paths = allowed_paths;
        self.replace_course_rules(rules);
        self.refresh_placement_signature();
        match self.phase {
            Phase::Off => {}
            _ if self.red() != 0 => self.ready(AttemptChange::Fresh),
            _ => self.start(),
        }
        true
    }

    /// The menu closed: Off stops; Place targets, or no targets, opens Placing; otherwise Ready, every target back.
    pub fn close_menu(&mut self, on: bool, place: bool) {
        self.clear_cursor_move();
        self.clear_path_editor();
        self.discard_placements();
        (self.was, self.rep, self.clean, self.msg) = (0, 0, false, (FixedPath::new(), 0));
        match (on, place || self.red() == 0) {
            (false, _) => {
                self.pending_hot = None;
                #[cfg(any(test, feature = "diag"))]
                self.discard_path_spike();
                self.phase = Phase::Off;
                self.attempt_change = None;
                self.wrong_flash = 0;
            }
            (_, true) => self.start(),
            _ => self.restart(AttemptChange::Fresh),
        }
    }

    /// The reset hub ran (an L+R+A reset, or a new Training scene): a run starts over, Placing stays. A new stage
    /// goes through `enter` instead.
    pub fn reset(&mut self) {
        self.clear_cursor_move();
        self.discard_placements();
        if matches!(self.phase, Phase::Ready | Phase::Running | Phase::Done) {
            self.ready(AttemptChange::Retry);
        }
    }

    /// One P1 poll, before the game maps it: true while the game must not see the controller (Placing). In Ready the first
    /// gameplay input starts the clock: a fighter button, or either stick leaving its dead zone after neutral.
    #[cfg(test)]
    pub fn feed(&mut self, p: Pad) -> bool {
        let hidden = self.feed_cursor(p, [0.0; 2], |_, _, to| to);
        self.check_placements(|_| PointCheck::Legal);
        self.commit_hot_load();
        hidden
    }

    pub fn feed_cursor(&mut self, p: Pad, attack_stick: [f32; 2], stop_pen: fn(i32, [f32; 2], [f32; 2]) -> [f32; 2]) -> bool {
        self.feed_cursor_inner(p, attack_stick, None, None, |stage, from, to| Some((stop_pen(stage, from, to), None)))
    }

    #[cfg(test)]
    pub(crate) fn feed_cursor_with(
        &mut self,
        p: Pad,
        attack_stick: [f32; 2],
        provisional: bool,
        mut stop_pen: impl FnMut(i32, [f32; 2], [f32; 2]) -> Option<[f32; 2]>,
    ) -> bool {
        self.set_cursor_provisional(provisional);
        self.feed_cursor_inner(p, attack_stick, Some(provisional), None, |s, a, b| stop_pen(s, a, b).map(|at| (at, None)))
    }

    #[cfg(test)]
    pub(crate) fn feed_snap_cursor(
        &mut self,
        p: Pad,
        attack_stick: [f32; 2],
        provisional: bool,
        mut stop_pen: impl FnMut(i32, [f32; 2], [f32; 2]) -> Option<[f32; 2]>,
        project: impl FnMut([f32; 2], [f32; 2]) -> Option<([f32; 2], Option<[f32; 2]>)>,
    ) -> bool {
        self.feed_snap_cursor_with_faces(p, attack_stick, provisional,
            |s, a, b| stop_pen(s, a, b).map(|at| (at, None)), project)
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn feed_snap_cursor_with_faces(
        &mut self,
        p: Pad,
        attack_stick: [f32; 2],
        provisional: bool,
        stop_pen: impl FnMut(i32, [f32; 2], [f32; 2]) -> Option<CursorContact>,
        mut project: impl FnMut([f32; 2], [f32; 2]) -> Option<([f32; 2], Option<[f32; 2]>)>,
    ) -> bool {
        self.set_cursor_provisional(provisional);
        self.feed_cursor_inner(p, attack_stick, Some(provisional), Some(&mut project), stop_pen)
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn set_cursor_provisional(&mut self, provisional: bool) {
        if !provisional && self.cursor_provisional {
            self.cursor = self.cursor_certified.unwrap_or(self.cursor);
        }
        self.cursor_provisional = provisional;
    }

    fn feed_cursor_inner(
        &mut self,
        p: Pad,
        attack_stick: [f32; 2],
        provisional: Option<bool>,
        snap: Option<&mut SnapProject<'_>>,
        stop_pen: impl FnMut(i32, [f32; 2], [f32; 2]) -> Option<CursorContact>,
    ) -> bool {
        let was = core::mem::replace(&mut self.was, p.held);
        let hide = self.phase == Phase::Placing;
        match self.phase {
            // A Plus waiting for native placement certification already owns
            // this course. Later polls cannot make more placement edits.
            Phase::Placing if !self.start_queued => self.placing(p, was, provisional, snap, stop_pen),
            Phase::Ready => {
                let tilted = |stick: [f32; 2]| u8::from(stick.iter().any(|v| v.abs() >= DEAD));
                let sticks = tilted(p.stick) | (tilted(attack_stick) << 1);
                let pause = (p.held | p.pressed) & (bit(PLUS) | bit(MINUS)) != 0;
                if !pause && (p.pressed != 0 || sticks & self.neutral_sticks != 0) {
                    self.msg.1 = 0;
                    (self.phase, self.layout_pending) = (Phase::Running, true);
                }
                self.neutral_sticks = !sticks & 3;
            }
            _ => {}
        }
        hide
    }

    fn placing(
        &mut self,
        p: Pad,
        was: u16,
        provisional: Option<bool>,
        snap: Option<&mut SnapProject<'_>>,
        mut stop_pen: impl FnMut(i32, [f32; 2], [f32; 2]) -> Option<CursorContact>,
    ) {
        let down = |k: u8| p.held & bit(k) != 0;
        let pressed = |k: u8| p.pressed & bit(k) != 0;
        let (zl, held_b, pick, count) = (down(ZL), down(B), self.pick.unwrap_or(0), self.count());
        self.msg.1 = self.msg.1.saturating_sub(1);
        let (tilt, unit) = placing_parts(&p, was, &mut self.rep);
        let from = self.cursor;
        let proposed = core::array::from_fn(|i| from[i] + tilt[i] + unit[i]);
        let to = clamp_to_blast(proposed, self.blast);
        let motion = [tilt[0] + unit[0], tilt[1] + unit[1]];
        let snapped = snap.is_some_and(|project| self.snap_motion(p, motion, provisional == Some(true), project));
        if !snapped && to != from && (self.cursor_move.is_none() || provisional == Some(true)) {
            let mapped = stop_pen(self.stage, from, to);
            let (next, mut face) = mapped.unwrap_or((to, None));
            if let Some(provisional) = provisional {
                let (mut known, remembered) = self.cursor_lines.clip_with_face(from, next);
                if known != next {
                    face = remembered;
                    if mapped.is_some() {
                        // A remembered face can redirect motion back across the
                        // main outline. Publish only a point both checks allow.
                        (known, face) = stop_pen(self.stage, from, known)
                            .filter(|&(checked, _)| self.cursor_lines.clip(from, checked) == checked)
                            .map(|(checked, mapped)| (checked, mapped.or(remembered.filter(|_| checked == known))))
                            .unwrap_or((from, None));
                    }
                }
                let next = known;
                if provisional { self.cursor = next; }
                if next != from || (face.is_some() && self.cursor_move.is_none()) {
                    let seed = self.cursor_move.map_or(from, |leg| leg[0]);
                    self.cursor_move = Some([seed, next]);
                    self.cursor_pending_face = face;
                }
            } else {
                self.cursor = next;
            }
        }
        // A clean B release removes the target under the cursor, or undoes the last placement.
        if pressed(B) || held_b && p.pressed != 0 {
            self.clean = p.pressed == bit(B);
        }
        // Retire the arm on its first release.
        if !held_b && core::mem::take(&mut self.clean) && was & bit(B) != 0 {
            self.remove_placement();
        }
        if pressed(A) && !zl && !self.start_queued {
            if let Some([_, at]) = self.cursor_move.filter(|_| self.snap_pending) {
                self.put(at, true);
            } else if self.snap_hold == SnapHold::Active && !self.snap_certified {
                self.say(false, format_args!("{UNVERIFIED_POSITION}")); // restriction: btt-placement-terrain
            } else if provisional.is_none() || self.draw_cursor().is_some() {
                self.put(self.cursor, false);
            } else {
                self.say(false, format_args!("{UNVERIFIED_POSITION}")); // restriction: btt-placement-terrain
            }
        }
        if pressed(X) && !zl {
            self.kind = !self.kind;
            self.say(false, format_args!("{}", if self.kind { "Next: purple, don't break" } else { "Next: red" }));
        }
        if pressed(PLUS) {
            // A Load admitted in this same poll supplies the course for Start.
            if self.queued != 0 || p.load && self.five[pick].is_some() {
                self.start_queued = true;
            } else {
                self.start_placed(false);
            }
            if self.start_queued || self.phase == Phase::Ready {
                // Place owns the accepted Start press until its physical up,
                // including when the fighter pass enters Ready later.
                self.placement_input.hand_back(p.held);
            }
        }
        // The saved layouts: ZL + Y twice deletes the chosen one, ZL + Left / Right step through the hot five, and the Save and
        // Load chords save a new file or load the chosen one.
        let chosen = self.five[pick];
        match chosen {
            Some(h) if pressed(Y) && zl && self.say(true, format_args!("ZL + Y again to delete {}", h.name.as_str())) => self.erase(h),
            None if pressed(Y) && zl => self.none(),
            _ if pressed(Y) && !zl && self.say(true, format_args!("Y again to clear all")) => {
                if self.n != 0 || self.placement_pending() { self.placement_revision = self.placement_revision.wrapping_add(1); }
                self.discard_placements();
                (self.n, self.purple) = (0, 0);
                self.clear_removed_path_edits();
                self.allowed_paths = 0;
                self.path_signature = 0;
            }
            _ => {}
        }
        for (k, d) in [(DPAD_RIGHT, 1), (DPAD_LEFT, count.saturating_sub(1))] {
            match count {
                _ if !zl || !pressed(k) => {}
                0 => self.none(),
                // The first step shows the newest; then one along, round the five.
                _ => (self.pick, self.msg.1) = (Some(self.pick.map_or(0, |p| (p + d) % count)), 0),
            }
        }
        if p.save {
            self.save();
        }
        if p.load {
            self.load(pick);
        }
    }

    fn snap_motion(&mut self, p: Pad, motion: [f32; 2], provisional: bool, project: &mut SnapProject<'_>) -> bool {
        if !self.snap_held(p, motion, self.snap_hold == SnapHold::Active) {
            self.suspend_snap_hold(p);
            // Release retains the latest point, including one awaiting the next pass.
            return self.snap_pending;
        }
        self.snap_hold = SnapHold::Active;
        let aim = self.snap_aim.unwrap_or(self.cursor);
        let Some((free, at)) = project(aim, motion) else { return true; };
        self.snap_aim = Some(free);
        let at = at.filter(|&point| self.blast.is_some() && point.into_iter().all(f32::is_finite)
            && clamp_to_blast(point, self.blast) == point);
        let Some(at) = at else {
            if self.snap_pending {
                if let Some([from, _]) = self.cursor_move.take() { self.cursor = self.cursor_certified.unwrap_or(from); }
                self.snap_pending = false;
            }
            self.snap_certified = false;
            return true;
        };
        self.snap_pending = self.cursor_certified != Some(at);
        self.snap_certified |= !self.snap_pending;
        self.cursor_pending_face = None;
        self.cursor_move = self.snap_pending.then_some([self.cursor_certified.unwrap_or(self.cursor), at]);
        if provisional { self.cursor = at; }
        true
    }

    fn release_snap_hold(&mut self) {
        self.snap_aim = None;
        self.snap_hold = SnapHold::Up;
        self.snap_certified = false;
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn snap_session(&self) -> u32 {
        self.cursor_proof
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn cursor_move_pending(&self) -> bool {
        self.phase == Phase::Placing && (self.cursor_move.is_some() || self.cursor_certified.is_none())
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn cursor_epoch(&mut self, epoch: u32) {
        if self.cursor_epoch != epoch {
            self.cursor_epoch = epoch;
            self.clear_cursor_move();
        }
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn placement_scope(&self) -> PlacementScope {
        PlacementScope { stage: self.stage, stamp: self.cursor_proof }
    }

    pub(crate) fn clear_cursor_move(&mut self) {
        if self.snap_pending && self.cursor_provisional {
            if let Some([from, _]) = self.cursor_move {
                self.cursor = self.cursor_certified.unwrap_or(from);
            }
        }
        self.cursor_proof = self.cursor_proof.wrapping_add(1).max(1);
        self.queued_proof = PlacementProof::EMPTY;
        self.cursor_move = None;
        self.cursor_rest = None;
        self.cursor_pending_face = None;
        self.release_snap_hold();
        self.snap_pending = false;
        self.queued_snap = 0;
        self.cursor_certified = None;
        self.cursor_provisional = false;
        self.cursor_lines = super::edge_juggle::perfect::CursorLines::EMPTY;
    }

    /// One live primary pass publishes a checked point and remembers a solid
    /// face when it blocked travel. Input-owned A and Save have already copied
    /// the point they saw when their chord arrived.
    #[cfg(test)]
    pub(crate) fn resolve_cursor_move(
        &mut self,
        prove: impl FnOnce([f32; 2]) -> Option<[f32; 2]>,
        step: impl FnOnce([f32; 2], [f32; 2]) -> Option<CursorContact>,
    ) {
        self.resolve_cursor_move_with_rest(|at| prove(at).map(|point| (point, None)), |from, to, _| step(from, to));
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn resolve_cursor_move_with_rest(
        &mut self,
        prove: impl FnOnce([f32; 2]) -> Option<CursorContact>,
        step: impl FnOnce([f32; 2], [f32; 2], Option<CursorFace>) -> Option<CursorContact>,
    ) {
        let requested = self.cursor_move.take();
        let pending_face = self.cursor_pending_face.take();
        let seed = requested.map_or(self.cursor, |leg| leg[0]);
        let Some((from, rest)) = self.cursor_certified.map(|at| (at, self.cursor_rest)).or_else(|| prove(seed)) else {
            self.cursor = seed;
            self.cursor_rest = None;
            return;
        };
        let to = requested.map_or(from, |leg| self.cursor_lines.clip(from, leg[1]));
        let (at, face) = if from == to { (from, None) } else { step(from, to, rest).unwrap_or((from, None)) };
        let (at, face) = if self.cursor_lines.clip(from, at) == at { (at, face) } else { (from, None) };
        let pending_face = pending_face.filter(|_| requested.is_some_and(|[origin, end]| {
            at == end && (at != from || from == origin)
        }));
        let same_face = rest.filter(|&[a, b]| {
            if at == from { return true; }
            let [ax, ay] = a.map(f64::from);
            let [bx, by] = b.map(f64::from);
            let [fx, fy] = from.map(f64::from);
            let [tx, ty] = at.map(f64::from);
            let [dx, dy] = [bx - ax, by - ay];
            let along = dx * (tx - ax) + dy * (ty - ay);
            dx * (ty - fy) == dy * (tx - fx) && (0.0..=dx * dx + dy * dy).contains(&along)
        });
        self.cursor_rest = face.or(pending_face).or(same_face);
        if let Some(face) = face { self.cursor_lines.remember(face); }
        self.cursor = at;
        self.cursor_certified = Some(at);
    }

    /// A projection owns this pass even when native certification refuses it.
    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn resolve_snap_cursor(
        &mut self,
        check: impl FnOnce(Option<[f32; 2]>, [f32; 2]) -> bool,
    ) -> bool {
        if !core::mem::take(&mut self.snap_pending) { return false; }
        if let Some([from, at]) = self.cursor_move.take() {
            let proved = self.cursor_certified;
            if check(proved, at) {
                self.snap_certified |= self.snap_hold == SnapHold::Active;
                self.cursor = at;
                self.cursor_certified = Some(at);
                if proved != Some(at) { self.cursor_rest = None; }
            } else {
                self.cursor = proved.unwrap_or(from);
            }
        }
        true
    }

    fn none(&mut self) {
        self.say(false, format_args!("No saved layouts on this stage yet"));
    }

    /// A queues this exact cursor point for the next primary fighter pass.
    fn put(&mut self, at: [f32; 2], snapped: bool) {
        let slot = self.n + usize::from(self.queued);
        if slot == MAX {
            self.say(false, format_args!("{MAX} targets: B removes a target"));
        } else if too_close(self.layout(), at) {
            self.say(false, format_args!("Too close to another target"));
        } else {
            self.at[slot] = at;
            if snapped { self.queued_snap |= 1 << slot; }
            if self.kind { self.queued_purple |= 1 << slot; }
            if let Some(origin) = self.cursor_certified {
                self.queued_proof.bind(self.cursor_proof, origin, slot);
            }
            self.queued += 1;
            self.placement_revision = self.placement_revision.wrapping_add(1);
            self.msg.1 = 0;
        }
    }

    fn remove_placement(&mut self) {
        let count = self.n + usize::from(self.queued);
        let Some(slot) = self.hovered_removal_slot().or_else(|| count.checked_sub(1)) else { return; };
        self.at.copy_within(slot + 1..count, slot);
        self.queued_purple = remove_slot_bit(self.queued_purple, slot);
        self.queued_snap = remove_slot_bit(self.queued_snap, slot);
        self.queued_proof.slots = remove_slot_bit(self.queued_proof.slots, slot);
        self.remove_path_editor_slot(slot);
        if slot < self.n {
            self.n -= 1;
            self.purple = u64::from(remove_slot_bit(self.purple as u32, slot));
            if let Some(source) = motion::source_path_slot(self.allowed_paths, slot) {
                // A removed source can never follow a newly placed target.
                self.allowed_paths &= if slot == self.n { (1 << source) - 1 } else { !(1 << source) };
            }
            self.refresh_placement_signature();
            self.path_generation = self.path_generation.wrapping_add(1);
        } else {
            self.queued -= 1;
        }
        self.placement_revision = self.placement_revision.wrapping_add(1);
    }

    pub(crate) fn discard_placements(&mut self) {
        for slot in self.n..self.n + usize::from(self.queued) {
            self.settled_path_anchor(slot, None);
        }
        self.queued = 0;
        self.queued_purple = 0;
        self.queued_snap = 0;
        self.queued_proof = PlacementProof::EMPTY;
        self.start_queued = false;
    }

    pub(crate) fn placement_pending(&self) -> bool {
        self.queued != 0 || self.start_queued && self.pending_hot.is_none()
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn refused_save(&mut self) {
        // restriction: btt-placement-terrain
        self.say(false, format_args!("No layout saved · all targets were refused"));
    }

    fn start_placed(&mut self, preserve_notice: bool) {
        if self.red() == 0 {
            if !preserve_notice { self.say(false, format_args!("Place at least one red target")); }
        } else {
            if !preserve_notice { self.msg.1 = 0; }
            self.restart(AttemptChange::Fresh);
        }
    }

    /// Only the admitted P1 pass checks queued placements. Save/load own their
    /// independent input-time snapshots. Never mutate a loaded anchor.
    #[cfg(test)]
    pub(crate) fn check_placements(&mut self, mut check: impl FnMut([f32; 2]) -> PointCheck) {
        self.check_placements_with(self.placement_scope(), |point, _| check(point));
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn check_placements_with(
        &mut self,
        scope: PlacementScope,
        mut check: impl FnMut([f32; 2], Option<[f32; 2]>) -> PointCheck,
    ) {
        let count = usize::from(core::mem::take(&mut self.queued));
        let purple = u64::from(core::mem::take(&mut self.queued_purple));
        let snapped = core::mem::take(&mut self.queued_snap);
        let proof = core::mem::replace(&mut self.queued_proof, PlacementProof::EMPTY);
        let mut last_refusal = None;
        for slot in self.n..self.n + count {
            let point = self.at[slot];
            let chain_from = if self.stage == scope.stage { proof.origin_for(scope.stamp, slot) } else { None };
            let result = if snapped & (1 << slot) != 0 {
                snap_point_check(point, chain_from, &mut check)
            } else {
                check(point, chain_from)
            };
            if let Some(why) = point_refusal(result) {
                last_refusal = Some(why);
                self.settled_path_anchor(slot, None);
            } else if too_close(self.layout(), point) {
                last_refusal = Some("Too close to another target");
                self.settled_path_anchor(slot, None);
            } else {
                let kept = self.n;
                self.at[kept] = point;
                self.purple |= ((purple >> slot) & 1) << kept;
                self.n += 1;
                self.settled_path_anchor(slot, Some(kept));
            }
        }
        if let Some(why) = last_refusal { self.say(false, format_args!("{why}")); }
        if self.pending_hot.is_none() && core::mem::take(&mut self.start_queued) {
            self.start_placed(last_refusal.is_some());
        }
    }

    /// Save the input-time layout as a new file. The queued tail settles on the
    /// next fighter pass; later edits do not alter the snapshot.
    fn save(&mut self) {
        let count = self.n + usize::from(self.queued);
        if count == 0 {
            self.say(false, format_args!("Place at least one target"));
        } else {
            // Rounding can put a certified point in solid terrain or change a path's first span.
            let purple = self.purple as u32 | self.queued_purple;
            let queued = if self.queued == 0 { 0 } else { self.queued | CHECK_SAVE };
            self.ask = Some(Ask::Save(self.stage, count as u8, self.at, purple, self.rules,
                self.allowed_paths, queued));
        }
    }

    /// Capture the exact hot entry under the chord. Its anchors stay inactive
    /// until the game can install that entry's compiled geometry.
    fn load(&mut self, pick: usize) {
        match self.five[pick] {
            Some(hot) => {
                self.ask = None;
                self.pending_hot = Some(hot);
            }
            None => self.none(),
        }
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn pending_hot(&self) -> Option<&Hot> {
        self.pending_hot.as_ref()
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn commit_hot_load(&mut self) {
        if let Some(hot) = self.pending_hot.take() {
            let start = self.start_queued;
            self.apply_used_layout(hot);
            if start {
                self.start_placed(false);
            }
        }
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn apply_used_layout(&mut self, hot: Hot) {
        self.apply(hot);
        self.ask = Some(Ask::Use(self.stage, hot.id, hot.stamp));
    }

    #[cfg(target_os = "switch")]
    pub(crate) fn cancel_hot_load(&mut self) {
        if self.pending_hot.take().is_some() {
            // A simultaneous Start belongs to this layout, even when Load fails.
            self.start_queued = false;
        }
    }

    /// A saved layout becomes the layout, still Placing, to edit or start (the chord, or Load on the Saved layouts screen).
    pub fn apply(&mut self, h: Hot) {
        self.resume_placement_input();
        self.clear_cursor_move();
        self.clear_path_editor();
        #[cfg(any(test, feature = "diag"))]
        self.discard_path_spike();
        self.discard_placements();
        (self.at, self.n, self.purple) = (h.at, usize::from(h.n).min(MAX), h.purple);
        self.allowed_paths = u32::MAX;
        self.path_signature = self.paths.signature(self.allowed_paths);
        self.replace_course_rules(h.rules);
        self.say(false, format_args!("Loaded: {}", h.name.as_str()));
    }

    /// Delete: the file goes (the writer's), and the five close up at once so a second ZL + Y cannot ask for it again.
    fn erase(&mut self, h: Hot) {
        let mut rest = self.five.into_iter().flatten().filter(|o| o.id.as_str() != h.id.as_str());
        self.five = core::array::from_fn(|_| rest.next());
        let count = self.count();
        self.pick = self.pick.filter(|p| *p < count);
        self.ask = Some(Ask::Delete(h.id));
        self.say(false, format_args!("Deleted: {}", h.name.as_str()));
    }

    /// One pass of Player 1 (`tick`: the clock's frame): the clock runs while Running, and `hit(spot)` says whether a live hit of P1's
    /// breaks the unbroken target there (`eggs::breaks`; the caller also owns the hitlag and the break animation). The last target
    /// ends the run on that frame. The number of targets broken; the notice is the caller's to take (`notice`), after the pass.
    #[cfg(test)]
    pub fn pass(&mut self, tick: bool, mut hit: impl FnMut([f32; 2]) -> bool) -> u8 {
        self.pass_indexed(tick, |_, at| hit(at))
    }

    pub fn pass_indexed(&mut self, tick: bool, mut hit: impl FnMut(usize, [f32; 2]) -> bool) -> u8 {
        self.pass_indexed_with_key(tick, |slot, at, _| hit(slot, at).then_some(at))
    }

    /// Score the committed sample. A hit returns the centre where its break occurred.
    pub fn pass_indexed_with_key(&mut self, tick: bool, mut hit: impl FnMut(usize, [f32; 2], u64) -> Option<[f32; 2]>) -> u8 {
        let was = self.broken;
        eggs::age(&mut self.bursts, tick);
        if tick && matches!(self.phase, Phase::Ready | Phase::Running) { self.msg.1 = self.msg.1.saturating_sub(1); }
        match self.phase {
            Phase::Running => {
                self.frames += u32::from(tick);
                if tick && self.path_signature != 0 {
                    self.poses[0] = self.poses[1];
                    self.poses[1] = self.paths.sample(self.layout(), self.allowed_paths, self.frames);
                }
                for i in 0..self.n {
                    if self.broken >> i & 1 != 0 {
                        continue;
                    }
                    let at = self.target_position(i);
                    if let Some(impact) = hit(i, at, self.target_key(i, at)) {
                        if self.purple >> i & 1 != 0 {
                            self.restart(AttemptChange::Retry);
                            self.bursts[0] = Some((impact, 0));
                            self.say(false, format_args!("Purple target broken: start over"));
                            return 1;
                        }
                        self.broken |= 1 << i;
                        self.bursts = [Some((impact, 0)), self.bursts[0]];
                    }
                }
                if self.broken & self.red() == self.red() {
                    self.done();
                }
            }
            Phase::Done if result_tick(&mut self.left, tick) => self.restart(AttemptChange::Retry),
            _ => {}
        }
        (self.broken & !was).count_ones() as u8
    }

    /// The run is over: the clock stops, and the session's best for this layout.
    fn done(&mut self) {
        (self.phase, self.left) = (Phase::Done, END_FRAMES);
        let k = self.best_key();
        self.top = record_time(&mut self.best, k, self.frames);
    }

    /// A pending target or Save can request a step without an active path editor.
    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn placement_step(&self, held_save: bool) -> PlacementStep {
        if self.phase != Phase::Placing || self.path_draft().is_some() {
            PlacementStep::None
        } else if held_save {
            PlacementStep::Save
        } else if self.placement_pending() {
            PlacementStep::Target
        } else {
            PlacementStep::None
        }
    }

    /// The notice's text when it changed since the last call (a standing notice: until the next change).
    #[cfg(any(test, feature = "diag"))]
    pub fn notice(&mut self) -> Option<FixedPath<96>> {
        let mut text = FixedPath::<96>::new();
        let _ = self.write_notice(&mut text);
        let changed = text.as_str() != self.shown.as_str();
        self.shown = text;
        changed.then_some(text)
    }

    /// The notice: placing controls, red targets broken and the clock, the result, or a message.
    pub fn write_notice(&self, out: &mut impl Write) -> fmt::Result {
        let clock = |f: u32| (f * 5 / 3 / 6000, f * 5 / 3 / 100 % 60, f * 5 / 3 % 100);
        let ((m, s, c), n, got) = (clock(self.frames), self.red().count_ones(), self.broken.count_ones());
        match self.phase {
            Phase::Off => Ok(()),
            Phase::Placing | Phase::Ready | Phase::Running if self.msg.1 > 0 => out.write_str(self.msg.0.as_str()),
            Phase::Placing => {
                if let Some(message) = self.write_path_notice(out) { return message; }
                write!(out, "{}/{MAX}   ", self.n)?;
                match self.pick.and_then(|p| self.five[p].map(|h| (p + 1, h))) {
                    None => self.write_place_controls(out),
                    Some((i, h)) => write!(out, "{i}/{} {}: {}", self.count(), h.name.as_str(), h.n),
                }
            }
            Phase::Ready | Phase::Running => {
                write!(out, "{got}/{n} {m}:{s:02}.{c:02}")?;
                if self.attempt_change.is_none() {
                    match self.requirement_hud {
                        RequirementHud::Empty => {}
                        RequirementHud::AnyHit => out.write_str(" · Any hit")?,
                        RequirementHud::Single(number) => write!(out, " · #{number}")?,
                        RequirementHud::AnySelected => out.write_str(" · Any selected")?,
                        RequirementHud::Random => out.write_str(" · Random per target")?,
                    }
                }
                self.streak.write(out)
            }
            Phase::Done => {
                let (bm, bs, bc) = clock(self.top);
                write!(out, "Done! {n} in {m}:{s:02}.{c:02} ")?;
                write!(out, "(best {bm}:{bs:02}.{bc:02})")?;
                self.streak.write(out)
            }
        }
    }
}

/// Where the mode takes the game's camera for the fixed placement view: wherever
/// the practice is live, native Training or an active waiting-room practice (`scene::is_training`; rc.14, 11-15: the LDN pass
/// showed the camera local to the console). Elsewhere the game's own camera and the fallback box.
pub const fn own_camera(facts: super::scene::Facts) -> bool {
    super::scene::is_training(facts)
}

/// Native Training and an active local waiting room can read the same
/// current outline from their canonical P1 pass.
pub const fn warm_placement_outline(facts: super::scene::Facts, editing: bool, primary: bool) -> bool {
    editing && primary && super::scene::is_training(facts)
}

/// Placement alone owns the zoomed-out view; all exits restore the saved native mode.
pub const fn wants_camera(phase: Phase, covered: bool, facts: super::scene::Facts) -> bool {
    matches!(phase, Phase::Placing) && !covered && own_camera(facts)
}

/// The camera mode that is Training's Fixed camera (`cpu::tech::CAMERA_MODE_FIXED`).
pub const FIXED: i32 = super::cpu::tech::CAMERA_MODE_FIXED;
/// Frames between two asks while the game keeps taking the camera back (its own Training Camera option, a reset).
pub const RETRY: u32 = 10;

/// A game object's address as the plugin may dereference it: aligned, and not in the first pages.
pub const fn pointer_ok(p: usize) -> bool {
    p >= 0x1_0000 && p & 7 == 0
}

pub const BTT_PLACEMENT_OWNER: u8 = 1;
pub const TECH_CAMERA_OWNER: u8 = 2;
pub const EGG_ZONE_OWNER: u8 = 4;
pub const EDGE_JUGGLE_OWNER: u8 = 8;
pub const TECH_PLACEMENT_OWNER: u8 = 16;
const INTERRUPTED: u8 = 32;
pub const RECORD_PLACE_OWNER: u8 = 64;
pub const TRACE_CAMERA_OWNER: u8 = 128;
const PLACEMENT_OWNERS: u8 = BTT_PLACEMENT_OWNER | EGG_ZONE_OWNER | EDGE_JUGGLE_OWNER | TECH_PLACEMENT_OWNER | RECORD_PLACE_OWNER;

/// Lock-free owner requests; the game thread alone steps the camera state.
pub struct CameraRequests(std::sync::atomic::AtomicU8);
impl CameraRequests {
    pub const fn idle() -> Self { Self(std::sync::atomic::AtomicU8::new(0)) }
    pub fn request(&self, owner: u8, want: bool) {
        use std::sync::atomic::Ordering;
        if want { self.0.fetch_or(owner, Ordering::AcqRel); }
        else { self.0.fetch_and(!owner, Ordering::AcqRel); }
    }
    pub fn interrupt(&self) {
        self.request(INTERRUPTED, true);
    }

    pub fn placement(&self, covered: bool) -> bool {
        let owners = self.0.load(std::sync::atomic::Ordering::Acquire);
        !covered && placement_wanted(owners)
    }

    pub fn camera_wanted(&self, covered: bool) -> bool {
        use std::sync::atomic::Ordering;
        let owners = self.0.fetch_update(Ordering::AcqRel, Ordering::Acquire, |owners| {
            (owners & INTERRUPTED != 0).then_some(owners & TECH_CAMERA_OWNER)
        }).unwrap_or_else(|owners| owners);
        !covered && (owners & TECH_CAMERA_OWNER != 0 || (owners & INTERRUPTED == 0 && owners & TRACE_CAMERA_OWNER != 0) || placement_wanted(owners))
    }
}

fn placement_wanted(owners: u8) -> bool {
    owners & INTERRUPTED == 0 && owners & PLACEMENT_OWNERS != 0
}

/// The game-thread camera state keeps the native mode seen before taking Fixed.
#[derive(Clone, Copy, Debug)]
pub struct Camera {
    saved: Option<i32>,
    cool: u32,
}

impl Camera {
    pub const IDLE: Camera = Camera { saved: None, cool: 0 };

    /// The mode took the camera from the game and has not given it back: the Hide Tech camera hooks stand down.
    pub fn holding(&self) -> bool {
        self.saved.is_some()
    }

    /// One pass of Player 1: `want` the Fixed camera, `mode` the game's now (`None`: no camera manager, the scene is over). It
    /// asks (`Some(mode)`) for the Fixed camera at most once in `RETRY` frames while the game is in another mode, and gives the camera back
    /// at once, to the mode first seen, when it is not wanted. The first mode is retained even when it was already Fixed.
    pub fn step(&mut self, want: bool, mode: Option<i32>) -> Option<i32> {
        self.cool = self.cool.saturating_sub(1);
        let Some(now) = mode else {
            self.saved = None;
            return None;
        };
        if want { self.saved.get_or_insert(now); }
        match (want, self.saved) {
            (true, _) if now != FIXED && self.cool == 0 => {
                self.cool = RETRY;
                Some(FIXED)
            }
            (false, Some(back)) => {
                self.saved = None;
                (now != back).then_some(back)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "btt_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "btt_hover_remove_tests.rs"]
mod btt_hover_remove_tests;
#[cfg(test)]
#[path = "btt_path_course_tests.rs"]
mod path_course_tests;
#[cfg(test)]
#[path = "btt_files_tests.rs"]
mod files_tests;
#[cfg(test)]
#[path = "btt_camera_tests.rs"]
mod camera_tests;

#[cfg(test)]
mod practice_fields_tests {
    lib_unit_tests! {
    use super::*;

    #[test]
    fn btt_practice_fields_publish_layout_and_completed_clock() {
        let mut game = Btt::IDLE;
        game.close_menu(true, true);
        assert_eq!(game.practice_fields().wizard_step, "targets");
        game.phase = Phase::Done;
        game.n = 2;
        game.broken = 3;
        game.frames = 81;
        game.best[0] = Some((key(game.layout(), 0), 75));
        let state = game.practice_fields();
        assert_eq!((state.phase, state.score, state.target_count, state.attempt_frames, state.best),
            ("done", Some(2), Some(2), Some(81), Some(75)));
    }

    #[test]
    fn btt_input_alone_moves_the_published_phase() {
        use crate::model::chords::logical::{A, PLUS};

        let mut mode = Btt::IDLE;
        mode.close_menu(true, true);
        assert_eq!(mode.practice_fields().phase, "placing");
        let place = 1u16 << A;
        assert!(mode.feed(Pad { held: place, pressed: place, ..Pad::default() }));
        let confirm = 1u16 << PLUS;
        assert!(mode.feed(Pad { held: confirm, pressed: confirm, ..Pad::default() }));
        assert_eq!(mode.practice_fields().phase, "ready");
        assert!(!mode.feed(Pad { held: place, pressed: place, ..Pad::default() }));
        assert_eq!(mode.practice_fields().phase, "live");
    }
    }
}
