//! Worker-side captions. Matching and scoring never consult this metadata.
use std::collections::{BTreeMap, BTreeSet};
use serde::{Deserialize, Serialize};
use super::{hitbox_choice::CourseSelection, move_names::{Names, Normal, Slot}, trace_hit::TraceKey};

pub const KEY: &str = "eggsercise_names";
// Leaves room for a suffix and the longest u32 number even on the small HUD label.
const NAME_BYTES: usize = 32;

fn bounded(text: &str) -> &str {
    let text = text.trim();
    &text[..text.floor_char_boundary(NAME_BYTES.min(text.len()))]
}

pub fn article(key: TraceKey) -> bool { !(0..0x4000_0000).contains(&key.kind) }

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct Special { pub slot: u8, pub fighter: Option<(u64, u8)> }

impl Special {
    fn caption(self, names: Option<&Names>) -> &str {
        let (slot, common) = match self.slot {
            0 => (Slot::Neutral, "neutral special"), 1 => (Slot::Side, "side special"),
            2 => (Slot::Up, "up special"), _ => (Slot::Down, "down special"),
        };
        self.fighter.and_then(|(id, variant)| names?.special(id, slot, variant)).unwrap_or(common)
    }
}

fn short(normal: Normal) -> &'static str {
    use Normal::*;
    match normal {
        NeutralAir => "nair", ForwardAir => "fair", BackAir => "bair", UpAir => "uair", DownAir => "dair",
        ForwardTilt => "ftilt", UpTilt => "utilt", DownTilt => "dtilt", ForwardSmash => "fsmash",
        UpSmash => "usmash", DownSmash => "dsmash", Jab1 => "jab1", Jab2 => "jab2", Jab3 => "jab3",
        _ => normal.name().unwrap_or("move"),
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Entry {
    key: TraceKey,
    suffix: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    special: Option<Special>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    alias: String,
}

impl Entry {
    fn group(&self) -> (i32, u8, Option<Special>) {
        let normal = if article(self.key) { Normal::Unknown } else { Normal::of(self.key.motion) };
        (self.key.kind, normal as u8, self.special)
    }
    pub fn caption(&self, names: Option<&Names>) -> String {
        if !self.alias.is_empty() { return self.alias.clone(); }
        let base = if article(self.key) { "projectile" } else if let Some(s) = self.special { s.caption(names) }
            else { short(Normal::of(self.key.motion)) };
        format!("{} {}", bounded(base), self.suffix)
    }
    pub fn rename(&mut self, name: &str) { self.alias = bounded(name).to_owned(); }
    pub fn reset_alias(&mut self, saved: &Self) -> bool {
        if self.alias == saved.alias { return false; }
        self.alias.clone_from(&saved.alias);
        true
    }
}

pub type Book = BTreeMap<u32, Entry>;

/// Discard orphaned metadata, never a rule. Assign only missing suffixes, in
/// saved # order, after reserving every surviving suffix (even across holes).
pub fn reconcile(raw: Option<&serde_json::Value>, choices: &[CourseSelection], capture: Option<(TraceKey, Special)>) -> Book {
    let mut book = Book::new();
    for c in choices {
        let stored = raw.and_then(|v| v.get(c.number.to_string())).and_then(|v| Entry::deserialize(v).ok())
            .filter(|e| e.key == c.key);
        let mut entry = stored.unwrap_or_else(|| Entry { key: c.key, suffix: 0, alias: String::new(),
            special: capture.filter(|(k, _)| k.selection() == c.key).map(|(_, s)| s) });
        entry.special = entry.special.filter(|s| !article(c.key) && s.slot < 4);
        let alias = bounded(&entry.alias).to_owned();
        entry.alias = alias;
        book.insert(c.number, entry);
    }
    let mut used = BTreeMap::<_, BTreeSet<u32>>::new();
    for entry in book.values_mut() {
        if entry.suffix != 0 && !used.entry(entry.group()).or_default().insert(entry.suffix) { entry.suffix = 0; }
    }
    let mut next = BTreeMap::new();
    for entry in book.values_mut().filter(|e| e.suffix == 0) {
        let group = entry.group();
        let first = next.entry(group).or_insert(1);
        let reserved = used.entry(group).or_default();
        while reserved.contains(first) { *first += 1; }
        entry.suffix = *first;
        *first += 1;
    }
    book
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn choice_names_survive_edits() {
        let choice = |number, ordinal| CourseSelection { number, key: TraceKey { kind: 0,
            motion: crate::model::hash40::hash40("attack_air_b"), slot: 1, part: 0, line: 23, ordinal } };
        let (first, second, third) = (choice(8, 1), choice(11, 2), choice(3, 3));
        let mut book = reconcile(None, &[second, first], None);
        assert_eq!(book[&11].caption(None), "bair 2");
        book.get_mut(&11).unwrap().rename(" 撃撃撃撃撃撃撃撃撃撃撃撃 ");
        let saved = serde_json::to_value(book).unwrap();
        let mut book = reconcile(Some(&saved), &[second, third], None);
        assert_eq!(book[&3].caption(None), "bair 1");
        assert_eq!(book[&11].caption(None), "撃".repeat(10));
        book.get_mut(&11).unwrap().rename("");
        assert_eq!(book[&11].caption(None), "bair 2");
        for (kind, expected) in [(-1, "projectile 1"), (7, "move 1")] {
            let c = CourseSelection { key: TraceKey { kind, motion: 123, ..first.key }, ..first };
            assert_eq!(reconcile(None, &[c], None)[&8].caption(None), expected);
        }
    }
}
