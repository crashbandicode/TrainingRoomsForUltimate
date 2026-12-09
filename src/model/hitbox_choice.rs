//! Numbered attack-script selections shared by the target practice games.

use std::hash::{DefaultHasher, Hash, Hasher};
use serde::{Deserialize, Deserializer, Serialize};
use super::trace_hit::TraceKey;

pub(crate) const MAX_RULE_BYTES: u64 = 4 * 1024;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub struct CourseSelection {
    #[serde(deserialize_with = "read_course_key")]
    pub key: TraceKey,
    pub number: u32,
}

pub fn selected_number(entries: &[CourseSelection], key: TraceKey) -> Option<u32> {
    entries.iter().find(|entry| entry.key.matches(key)).map(|entry| entry.number)
}

fn read_course_key<'de, D: Deserializer<'de>>(input: D) -> Result<TraceKey, D::Error> {
    TraceKey::deserialize(input).map(TraceKey::selection)
}

pub use super::btt::CourseOptions;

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

    pub(crate) fn counts_egg_accuracy(&self) -> bool { self.options.counters && !self.required_hits().is_empty() }

    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn remove_selected(&mut self, key: TraceKey) {
        self.selections.retain(|entry| entry.key != key);
    }

    pub(crate) fn is_default(&self) -> bool {
        self == &ANY_PRECISION
    }

    pub(crate) fn valid(&self) -> bool {
        !(self.options.any_hit && self.options.random) && self.selections.iter().enumerate().all(|(i, selection)| {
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

    /// Eggs bests compare playable requirements. The display number and feedback settings do not affect scoring.
    pub fn egg_best_group(&self, projectiles: bool, draw: super::btt_precision::QuizDraw) -> u64 {
        let keys = self.required_hits();
        if keys.is_empty() && projectiles { return 0; }
        let mut mode = DefaultHasher::new();
        (projectiles, !keys.is_empty() && self.options.random).hash(&mut mode);
        if !keys.is_empty() && self.options.random && draw != super::btt_precision::QuizDraw::Any {
            (draw as u8).hash(&mut mode);
        }
        keys.iter().fold(mode.finish(), |sum, choice| {
            let mut key = DefaultHasher::new();
            choice.key.hash(&mut key);
            sum.wrapping_add(key.finish())
        }).max(1)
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
        serde_json::to_vec(self).is_ok_and(|bytes| bytes.len() as u64 <= MAX_RULE_BYTES)
    }
}

#[cfg(target_os = "switch")]
#[derive(Clone, Copy)]
pub(crate) enum CourseEdit {
    Toggle(CourseSelection),
    Remove(TraceKey),
    Clear,
    Options(CourseOptions),
}

#[cfg(target_os = "switch")]
impl CourseEdit {
    pub(crate) fn apply(self, rules: &mut CoursePrecision) {
        match self {
            Self::Toggle(selection) => rules.toggle(selection),
            Self::Remove(key) => rules.remove_selected(key),
            Self::Clear => rules.selections.clear(),
            Self::Options(options) => rules.options = options,
        }
    }
}
