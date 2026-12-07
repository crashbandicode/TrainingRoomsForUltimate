//! The settings file (SPEC-core-04, decisions S1 and S2): `sd:/ultimate/TrainingRooms/settings.json`.
//!
//! ```text
//! { "menu":          { "<setting id>": [<u8>, …], … },
//!   "defaults_menu": { "<setting id>": [<u8>, …], … },
//!   "recording_roles": { "popup": "player" | "cpu", "page": "player" | "cpu" },
//!   …other top-level keys of the fork (mii_preferences, stage_preferences) kept as they are }
//! ```
//!
//! Every setting is an array of small integers, one element per option in the option set's
//! declaration order (`0` not selected, `1` selected, `2..=5` a weight on a weighted row); a slider
//! is `[lower, upper]`; damage sliders append two half-percent flags when needed. The shape and the
//! ids are the fork's, checked against two real files from the fork (`tests/fixtures/fork-menu-*.json`).
//!
//! Reading is field by field (S2): a field that does not parse takes its factory value, the rest of
//! the file still loads, and `Loaded::issues` lists what was wrong so the caller keeps a renamed
//! copy of the file. A key the table below does not know is kept verbatim and written back, so a
//! file written by a later build (or by the fork, for rows this build does not have yet) survives
//! a save; the retired keys `update_policy` and `menu_open_start_press` are read and dropped.
//! The factory table (`DEFS`, in `model::factory`) holds every row of the menu with a plain array
//! value; the rows whose value is not one (the fork's rosters, hats, Mii picks and stage
//! preferences) are generally kept verbatim. Known Character Cycle values migrate legacy rank arrays on read.

use super::hitbox_choice::CoursePrecision;
use std::fmt;

use serde::de::{Deserialize, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};

/// Top-level key holding the page id the menu opens on (Q5; SPEC-core-04 §3.1).
pub const LAST_PAGE_KEY: &str = "last_page";
/// The fork's top-level `mii_preferences` key, preserved verbatim (package 6 reads it).
#[cfg(test)]
pub const MII_PREFERENCES_KEY: &str = "mii_preferences";
/// Largest weight on a weighted row.
pub const WEIGHT_MAX: u8 = 5;
/// Keys older builds wrote that nothing reads any more (SPEC-core-01 §6, SPEC-core-02 question 4;
/// `character_item` since decision N6, converted once by the first-boot import).
/// `input_display` and `input_display_status` since the frame strip replaced the input log (SPEC-input-06 §3.1;
/// `input_display` is migrated first).
pub const RETIRED: [&str; 5] =
    ["update_policy", "menu_open_start_press", "character_item", "input_display", "input_display_status"];

/// How a row's array is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// One option selected (`1`), the rest `0`.
    Single,
    /// One practice fighter or move, with an optional costume group on its selected byte.
    Fighter,
    /// Each option on (`1`) or off (`0`).
    Multiple,
    /// Each option `0..=WEIGHT_MAX`.
    Weighted,
    /// `[lower, upper]`, `lower <= upper <= max` (Tech ranges: their declared scale).
    Slider { max: u8 },
    /// `[lower, upper]` in whole percents, `lower <= upper <= max`, with `lower half, upper half`
    /// (0 or 1 each) appended when an end has a half percent.
    HalfSlider { max: u8 },
    /// The optional range of a delay row (N3): empty (no range) or `[min, max]` as **option
    /// indices** of the row's own value set, `min <= max <= RANGE_INDEX_MAX`. Absent from the file
    /// while empty.
    Range,
}

/// Largest option index a delay range may name (the delay rows have 31 options, `0..=30`).
pub const RANGE_INDEX_MAX: u8 = 30;

impl Kind {
    pub const fn max(self) -> u8 {
        match self {
            Kind::Single | Kind::Multiple | Kind::Fighter => 1,
            Kind::Weighted => WEIGHT_MAX,
            Kind::Slider { max } | Kind::HalfSlider { max } => max,
            Kind::Range => RANGE_INDEX_MAX,
        }
    }
}

/// One row of the factory table (SPEC-core-02 §2.7).
#[derive(Clone, Copy, Debug)]
pub struct Def {
    pub id: &'static str,
    pub kind: Kind,
    /// Number of elements in the array.
    pub len: usize,
    pub default: &'static [u8],
}

pub use super::factory::{DEFS, INPUT_DELAY, LRA_RESET, STAGE_HAZARDS};

/// The table row called `id`, with its index.
pub fn def(id: &str) -> Option<(usize, &'static Def)> {
    DEFS.iter().enumerate().find(|(_, def)| def.id == id)
}

/// Whether the row is a half-percent damage slider.
pub fn is_half_slider(id: &str) -> bool {
    def(id).is_some_and(|(_, def)| matches!(def.kind, Kind::HalfSlider { .. }))
}

/// A damage row's ends in half percents; missing elements read as zero.
pub fn half_ends(row: &[u8]) -> (u16, u16) {
    let end = |index| u16::from(row.get(index).copied().unwrap_or(0)) * 2
        + u16::from(row.get(index + 2).copied().unwrap_or(0).min(1));
    (end(0), end(1))
}

/// The canonical damage row for ends in half percents: length 2 when both are whole, 4 otherwise.
pub fn half_row(lower: u16, upper: u16) -> ([u8; 4], usize) {
    let row = [(lower / 2) as u8, (upper / 2) as u8, (lower % 2) as u8, (upper % 2) as u8];
    let len = if row[2] == 0 && row[3] == 0 { 2 } else { 4 };
    (row, len)
}

/// Write a half-percent count as a percentage.
pub fn write_half(units: u16, out: &mut impl fmt::Write) -> fmt::Result {
    write!(out, "{}", units / 2)?;
    if !units.is_multiple_of(2) { out.write_str(".5")?; }
    Ok(())
}

/// Why a value or a file was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The text is not JSON.
    Syntax(String),
    /// The top level is not an object.
    NotAnObject,
    /// `menu` or `defaults_menu` is present but is not an object.
    SnapshotNotAnObject,
    /// A key appears twice in one object.
    DuplicateKey,
    NotAnArray,
    /// An element is not an integer in `0..=255`.
    ElementNotAByte,
    /// An element is above the row's largest value.
    ElementAboveMax,
    /// A plain slider or nonempty delay range does not have exactly two elements.
    BadSliderLength,
    /// A damage range is neither a pair of whole percents nor a pair with both half flags.
    BadDamageRangeLength,
    /// A slider's `lower` is above its `upper`.
    BadSliderRange,
    /// A stage id or its array of four normalized Off-stage zone coordinates.
    BadEggZone,
    BadEggPrecision,
    /// `Snapshot::set` was given an id this build has no row for.
    UnknownId,
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Reason::Syntax(message) => write!(f, "not JSON: {message}"),
            Reason::NotAnObject => f.write_str("top level is not an object"),
            Reason::SnapshotNotAnObject => f.write_str("not an object"),
            Reason::DuplicateKey => f.write_str("duplicate key"),
            Reason::NotAnArray => f.write_str("not an array"),
            Reason::ElementNotAByte => f.write_str("element is not an integer 0..=255"),
            Reason::ElementAboveMax => f.write_str("element above the row's largest value"),
            Reason::BadSliderLength => f.write_str("slider needs exactly two elements"),
            Reason::BadDamageRangeLength => f.write_str("damage range needs two or four elements"),
            Reason::BadSliderRange => f.write_str("slider range is not lower <= upper"),
            Reason::BadEggZone => f.write_str("expected a native stage id and four byte coordinates"),
            Reason::BadEggPrecision => f.write_str("invalid Eggs-ercise hitbox choices"),
            Reason::UnknownId => f.write_str("no such setting"),
        }
    }
}

/// Check one row's JSON value against its table row and return the elements: a longer array loses
/// its extra elements, a shorter one leaves the tail off (SPEC-core-04 §3.2, SPEC-core-02 §5).
pub fn parse_row(def: &Def, value: &Value) -> Result<Vec<u8>, Reason> {
    let Value::Array(items) = value else {
        return Err(Reason::NotAnArray);
    };
    if matches!(def.kind, Kind::HalfSlider { .. }) && !matches!(items.len(), 2 | 4) {
        return Err(Reason::BadDamageRangeLength);
    }
    let mut elements = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        // rc.15: keep the seven-slot file layout; the retired colour-mode slot has no meaning.
        if def.id == super::legend::ROW && index == 3 {
            elements.push(0);
            continue;
        }
        let byte = item.as_u64().and_then(|n| u8::try_from(n).ok()).ok_or(Reason::ElementNotAByte)?;
        let max = if matches!(def.kind, Kind::HalfSlider { .. }) && index >= 2 {
            1
        } else {
            super::tech_settings::scale(def.id).map_or(def.kind.max(), |s| s.max)
        };
        if byte > max && !(def.kind == Kind::Fighter && fighter_form_value(def.id, index, byte)) {
            return Err(Reason::ElementAboveMax);
        }
        elements.push(byte);
    }
    if def.kind == Kind::Range && elements.is_empty() {
        return Ok(elements);
    }
    if let Kind::HalfSlider { max } = def.kind {
        let (lower, upper) = half_ends(&elements);
        if lower > u16::from(max) * 2 || upper > u16::from(max) * 2 {
            return Err(Reason::ElementAboveMax);
        }
        if lower > upper {
            return Err(Reason::BadSliderRange);
        }
        let (row, len) = half_row(lower, upper);
        return Ok(row[..len].to_vec());
    }
    if matches!(def.kind, Kind::Slider { .. } | Kind::Range) {
        let &[lower, upper] = elements.as_slice() else {
            return Err(Reason::BadSliderLength);
        };
        if lower > upper {
            return Err(Reason::BadSliderRange);
        }
        return Ok(elements);
    }
    // Two-slot Spawn area was a dropdown. Three slots are independent checklist bits.
    let legacy_area = def.id == "eggsercise_area" && elements.len() == 2;
    // The original four unchecked paths used Pop up. Preserve that choice in old saves.
    if def.id == super::eggs::ROW_PATHS && elements.as_slice() == [0; 4] {
        elements.push(1);
    }
    elements.resize(def.len, 0);
    // Single rows use the first selected option, as the menu displays them. Old files may
    // contain several; normalize at both file load and Snapshot::set so defaults/writeback
    // cannot preserve a displayed On whose typed value also contains Off. Keep None intact.
    if matches!(def.kind, Kind::Single | Kind::Fighter) || legacy_area {
        if let Some(first) = elements.iter().position(|v| *v != 0) {
            elements[first + 1..].fill(0);
        }
    }
    Ok(elements)
}

fn fighter_form_value(id: &str, index: usize, value: u8) -> bool {
    use super::mashout::moves;
    let kind = if id == moves::ATTACKER_ROW {
        moves::scenario(index).map(|move_| move_.attacker_kind)
    } else {
        super::edge_juggle::picker::fighter_kind_at(index)
    };
    kind.is_some_and(|kind| crate::model::trio::TrioFighter::from_pick_value(kind, value).is_some())
}

fn kept_value(id: &str, value: Value) -> Result<Value, Reason> {
    if id == Snapshot::EGG_PRECISION_KEY && !decode_egg_precision(&value).is_some_and(|rules| rules.valid()) {
        return Err(Reason::BadEggPrecision);
    }
    if matches!(id, "player_roster" | "cpu_roster") {
        use super::ordered_roster::{OrderedFighterRoster, CYCLE_VALUES};
        if value.as_array().is_some_and(|values| values.len() == CYCLE_VALUES) {
            return Ok(value);
        }
        if let Ok(roster) = serde_json::from_value::<OrderedFighterRoster>(value.clone()) {
            return Ok(Value::from(roster.values()));
        }
    }
    Ok(value)
}

fn decode_egg_precision(value: &Value) -> Option<CoursePrecision> {
    CoursePrecision::deserialize(value).ok()
}

/// One of the two snapshots: the current settings, or the player's saved defaults.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    /// One entry per `DEFS` row, same order.
    rows: Vec<Vec<u8>>,
    /// Keys this build does not know, kept verbatim.
    extra: Map<String, Value>,
}

impl Snapshot {
    pub const EGG_PRECISION_KEY: &str = "eggsercise_precision";

    pub fn egg_names(&self, rules: &CoursePrecision) -> super::egg_names::Book {
        super::egg_names::reconcile(self.extra.get(super::egg_names::KEY), &rules.selections, None)
    }

    pub fn sync_egg_names(&mut self, rules: &CoursePrecision, capture: Option<(super::trace_hit::TraceKey, super::egg_names::Special)>) {
        let names = super::egg_names::reconcile(self.extra.get(super::egg_names::KEY), &rules.selections, capture);
        if names.is_empty() { self.extra.remove(super::egg_names::KEY); }
        else { self.extra.insert(super::egg_names::KEY.to_owned(), serde_json::json!(names)); }
    }

    /// An older settings file starts with ordinary hits and no recorded selections.
    pub fn egg_precision(&self) -> CoursePrecision {
        self.extra.get(Self::EGG_PRECISION_KEY).and_then(decode_egg_precision).unwrap_or_default()
    }

    /// Every known row at its factory value.
    pub fn factory() -> Self {
        Self { rows: DEFS.iter().map(|def| def.default.to_vec()).collect(), extra: Map::new() }
    }

    /// A known row's elements.
    pub fn get(&self, id: &str) -> Option<&[u8]> {
        def(id).map(|(index, _)| self.rows[index].as_slice())
    }

    /// Replace a known row (the menu's commit). The value is checked like a file's.
    pub fn set(&mut self, id: &str, elements: &[u8]) -> Result<(), Reason> {
        let (index, def) = def(id).ok_or(Reason::UnknownId)?;
        let value = Value::Array(elements.iter().map(|b| Value::from(*b)).collect());
        self.rows[index] = parse_row(def, &value)?;
        Ok(())
    }

    /// The keys this build keeps without knowing them.
    pub fn extra(&self) -> &Map<String, Value> {
        &self.extra
    }

    /// Replace a kept key (a row whose value is not a plain array: the fighter rosters, the hats, the stage list). A key the factory
    /// table knows is a row and goes through [`Snapshot::set`].
    pub fn set_kept(&mut self, key: &str, value: Value) -> Result<(), Reason> {
        if def(key).is_some() {
            return Err(Reason::UnknownId);
        }
        self.extra.insert(key.to_string(), kept_value(key, value)?);
        Ok(())
    }

    /// Input Delay in frames: the first selected option; an empty selection means 0
    /// (SPEC-input-03 §2.1).
    pub fn input_delay(&self) -> u8 {
        let row = &self.rows[INPUT_DELAY];
        row.iter().position(|v| *v != 0).map_or(0, |i| i.min(30) as u8)
    }

    /// L+R+A Reset: On when the first option (`On`) is set. Neither option set reads as Off.
    pub fn lra_reset(&self) -> bool {
        self.rows[LRA_RESET][0] != 0
    }

    /// HUD (Display & Controls, default On): the first option (`On`) set, or neither set.
    pub fn hud(&self) -> bool {
        self.get("hud").is_none_or(|row| row.first().copied().unwrap_or(0) != 0 || row.iter().all(|v| *v == 0))
    }

    /// Ask before switching fighter (Recording, default On): the first option (`On`) set, or neither set.
    pub fn fighter_prompt(&self) -> bool {
        self.get("fighter_prompt").is_none_or(|row| row.first().copied().unwrap_or(0) != 0 || row.iter().all(|v| *v == 0))
    }

    /// Stage Hazards: On when the first option (`On`) is set.
    pub fn stage_hazards(&self) -> bool {
        self.rows[STAGE_HAZARDS][0] != 0
    }

    /// Lobby Items (Fighters & Stages, default On, the native behaviour): the first option (`On`) set, or neither set.
    pub fn lobby_items(&self) -> bool {
        self.get("lobby_items").is_none_or(|row| row.first().copied().unwrap_or(0) != 0 || row.iter().all(|v| *v == 0))
    }

    fn to_value(&self) -> Value {
        let mut object = self.extra.clone();
        for (def, row) in DEFS.iter().zip(&self.rows) {
            // An empty delay range is "no range": the key is absent (SPEC-core-04 §3.1).
            if def.kind == Kind::Range && row.is_empty() {
                continue;
            }
            object.insert(def.id.to_owned(), Value::Array(row.iter().map(|b| Value::from(*b)).collect()));
        }
        Value::Object(object)
    }
}

/// The sparse, cold overrides. Native IDs already distinguish each stage form.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EggZones(Vec<(u16, [u8; 4])>);

impl EggZones {
    pub const KEY: &str = "egg_zones";

    pub fn get(&self, stage: u16) -> Option<[u8; 4]> {
        self.0.binary_search_by_key(&stage, |entry| entry.0).ok().map(|index| self.0[index].1)
    }

    pub fn set(&mut self, stage: u16, zone: [u8; 4]) {
        match self.0.binary_search_by_key(&stage, |entry| entry.0) {
            Ok(index) => self.0[index].1 = zone,
            Err(index) => self.0.insert(index, (stage, zone)),
        }
    }

    fn to_value(&self) -> Option<Value> {
        (!self.0.is_empty()).then(|| Value::Object(self.0.iter().map(|(id, zone)| {
            (id.to_string(), Value::Array(zone.iter().map(|&bin| Value::from(bin)).collect()))
        }).collect()))
    }

    fn parse(value: Value, issues: &mut Vec<Issue>) -> Self {
        let mut saved = Self::default();
        if let Value::Object(stages) = value {
            for (key, bins) in stages {
                let entry = key.parse::<u16>().ok().filter(|&id| {
                    i32::from(id) < super::cpu::tech::stage::STAGE_COUNT && key == id.to_string()
                }).zip(serde_json::from_value::<[u8; 4]>(bins).ok());
                if let Some((stage, zone)) = entry {
                    saved.set(stage, zone);
                } else {
                    issues.push(Issue { at: format!("{}.{key}", Self::KEY), reason: Reason::BadEggZone });
                }
            }
        } else {
            issues.push(Issue { at: Self::KEY.to_owned(), reason: Reason::BadEggZone });
        }
        saved
    }
}

/// The whole file.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub menu: Snapshot,
    pub defaults: Snapshot,
    pub egg_zones: EggZones,
    /// Other top-level keys, kept verbatim (the fork's `mii_preferences`, `stage_preferences`).
    pub extra: Map<String, Value>,
}

impl Settings {
    pub fn factory() -> Self {
        Self { menu: Snapshot::factory(), defaults: Snapshot::factory(), egg_zones: EggZones::default(), extra: Map::new() }
    }

    /// The page the menu was last left on (`last_page`, SPEC-core-04 §3.1): a top-level string, kept
    /// with the other top-level keys. `None` when absent or not a string.
    pub fn last_page(&self) -> Option<&str> {
        self.extra.get(LAST_PAGE_KEY).and_then(Value::as_str)
    }

    /// The preserved `mii_preferences` extra as its JSON value (read-only; absent when the file has none).
    /// It is written back unchanged with the other top-level keys.
    #[cfg(test)]
    pub fn mii_preferences(&self) -> Option<&Value> {
        self.extra.get(MII_PREFERENCES_KEY)
    }

    /// Record the page the menu is left on; the next close writes it.
    pub fn set_last_page(&mut self, page_id: &str) {
        self.extra.insert(LAST_PAGE_KEY.to_owned(), Value::from(page_id));
    }

    /// Top-level flag set after the Training intro notices have been shown.
    /// It is not a menu row: page reset restores snapshot rows only.
    pub const INTRO_SEEN_KEY: &str = "intro_seen";

    /// The recording roles are a top-level key, not a menu row; a file without it reads Player for both.
    pub const RECORDING_ROLES_KEY: &str = "recording_roles";

    /// The pop-up's Record role, then the page's view.
    pub fn recording_roles(&self) -> [super::recording_menu::ViewRole; 2] {
        use super::recording_menu::ViewRole;
        let object = self.extra.get(Self::RECORDING_ROLES_KEY).and_then(Value::as_object);
        let role = |key: &str| {
            if object.and_then(|o| o.get(key)).and_then(Value::as_str) == Some("cpu") {
                ViewRole::Cpu
            } else {
                ViewRole::Player
            }
        };
        [role("popup"), role("page")]
    }

    /// Record both roles for the next settings write.
    pub fn set_recording_roles(&mut self, roles: [super::recording_menu::ViewRole; 2]) {
        self.extra.insert(Self::RECORDING_ROLES_KEY.to_owned(), serde_json::json!({
            "popup": roles[0].diag(), "page": roles[1].diag(),
        }));
    }

    /// True when this file records that the intro notices were shown.
    pub fn intro_seen(&self) -> bool {
        self.extra.get(Self::INTRO_SEEN_KEY).and_then(Value::as_bool).unwrap_or(false)
    }

    /// Record that the intro notices were shown. A later save writes the key back with the other top-level keys.
    pub fn mark_intro_seen(&mut self) {
        self.extra.insert(Self::INTRO_SEEN_KEY.to_owned(), Value::Bool(true));
    }

    /// The waiting room's saved Training partners and behavior (`lobby_persist::KEY`, a top-level key like
    /// `intro_seen`, not a menu row).
    pub fn lobby_practice_panel(&self) -> super::lobby_persist::Saved {
        super::lobby_persist::Saved::from_value(self.extra.get(super::lobby_persist::KEY))
    }

    /// Record the waiting room's pair; a later save writes it with the other top-level keys.
    pub fn set_lobby_practice_panel(&mut self, saved: super::lobby_persist::Saved) {
        match saved.to_value() {
            Some(value) => self.extra.insert(super::lobby_persist::KEY.to_owned(), value),
            None => self.extra.remove(super::lobby_persist::KEY),
        };
    }

    /// The file's contents: pretty-printed JSON, for hand editing (SPEC-core-04 question 6). Key
    /// order is not part of the format.
    pub fn to_json(&self) -> String {
        let mut object = self.extra.clone();
        object.insert("menu".to_owned(), self.menu.to_value());
        object.insert("defaults_menu".to_owned(), self.defaults.to_value());
        if let Some(zones) = self.egg_zones.to_value() {
            object.insert(EggZones::KEY.to_owned(), zones);
        }
        serde_json::to_string_pretty(&Value::Object(object)).unwrap_or_default()
    }
}

/// One thing that was wrong in a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    /// Where: empty for the file, `menu`, `defaults_menu`, or `menu.<id>` / `defaults_menu.<id>`.
    pub at: String,
    pub reason: Reason,
}

/// What reading a file produced.
#[derive(Clone, Debug, PartialEq)]
pub struct Loaded {
    pub settings: Settings,
    /// Empty for a clean file. Otherwise the caller keeps a renamed copy (S2) and logs these.
    pub issues: Vec<Issue>,
}

impl Loaded {
    pub fn corrupt(&self) -> bool {
        !self.issues.is_empty()
    }
}

/// The fields of one JSON object, in order, with every repeated key noted.
#[derive(Default)]
struct Entries {
    items: Vec<(String, Value)>,
    duplicates: Vec<String>,
}

impl Entries {
    fn put(&mut self, key: String, value: Value) {
        if self.items.iter().any(|(k, _)| *k == key) {
            self.duplicates.push(key);
        } else {
            self.items.push((key, value));
        }
    }
}

struct EntriesVisitor;

impl<'de> Visitor<'de> for EntriesVisitor {
    type Value = Entries;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Entries, A::Error> {
        let mut entries = Entries::default();
        while let Some(key) = map.next_key::<String>()? {
            let value = map.next_value::<Value>()?;
            entries.put(key, value);
        }
        Ok(entries)
    }
}

/// A snapshot value: its fields when it is an object, otherwise just the fact that it is not.
enum Nested {
    Object(Entries),
    Other,
}

struct NestedVisitor;

impl<'de> Visitor<'de> for NestedVisitor {
    type Value = Nested;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("any JSON value")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Nested, A::Error> {
        EntriesVisitor.visit_map(map).map(Nested::Object)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Nested, A::Error> {
        while seq.next_element::<IgnoredAny>()?.is_some() {}
        Ok(Nested::Other)
    }

    fn visit_bool<E>(self, _: bool) -> Result<Nested, E> {
        Ok(Nested::Other)
    }

    fn visit_i64<E>(self, _: i64) -> Result<Nested, E> {
        Ok(Nested::Other)
    }

    fn visit_u64<E>(self, _: u64) -> Result<Nested, E> {
        Ok(Nested::Other)
    }

    fn visit_f64<E>(self, _: f64) -> Result<Nested, E> {
        Ok(Nested::Other)
    }

    fn visit_str<E>(self, _: &str) -> Result<Nested, E> {
        Ok(Nested::Other)
    }

    fn visit_unit<E>(self) -> Result<Nested, E> {
        Ok(Nested::Other)
    }

    fn visit_none<E>(self) -> Result<Nested, E> {
        Ok(Nested::Other)
    }

    fn visit_some<D: Deserializer<'de>>(self, d: D) -> Result<Nested, D::Error> {
        d.deserialize_any(NestedVisitor)
    }
}

impl<'de> Deserialize<'de> for Nested {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(NestedVisitor)
    }
}

/// The top-level object: the two snapshots with their duplicates noted, every other key verbatim.
#[derive(Default)]
struct Top {
    menu: Option<Nested>,
    defaults: Option<Nested>,
    others: Entries,
    /// `menu` or `defaults_menu` appeared more than once.
    repeated: Vec<&'static str>,
}

struct TopVisitor;

impl<'de> Visitor<'de> for TopVisitor {
    type Value = Top;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Top, A::Error> {
        let mut top = Top::default();
        while let Some(key) = map.next_key::<String>()? {
            match key.as_str() {
                "menu" => {
                    let nested = map.next_value::<Nested>()?;
                    if top.menu.replace(nested).is_some() {
                        top.repeated.push("menu");
                    }
                }
                "defaults_menu" => {
                    let nested = map.next_value::<Nested>()?;
                    if top.defaults.replace(nested).is_some() {
                        top.repeated.push("defaults_menu");
                    }
                }
                _ => {
                    let value = map.next_value::<Value>()?;
                    top.others.put(key, value);
                }
            }
        }
        Ok(top)
    }
}

impl<'de> Deserialize<'de> for Top {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_map(TopVisitor)
    }
}

fn snapshot_from(label: &'static str, nested: Option<Nested>, issues: &mut Vec<Issue>) -> Snapshot {
    let mut snapshot = Snapshot::factory();
    let entries = match nested {
        None => return snapshot,
        Some(Nested::Other) => {
            issues.push(Issue { at: label.to_owned(), reason: Reason::SnapshotNotAnObject });
            return snapshot;
        }
        Some(Nested::Object(entries)) => entries,
    };
    // SPEC-input-06 §3.1: a file from before the frame strip takes its row from the retired `input_display`.
    let strip = super::frame_strip::ROW;
    let migrated = (!entries.items.iter().any(|(id, _)| id == strip))
        .then(|| entries.items.iter().find(|(id, _)| id == super::frame_strip::OLD_ROW))
        .flatten()
        .and_then(|(_, value)| value.as_array()?.iter().map(|v| v.as_u64().filter(|v| *v <= 1).map(|v| v as u8)).collect::<Option<Vec<u8>>>())
        .map(|old| super::frame_strip::migrate(&old));
    if let (Some(row), Some((index, _))) = (migrated, def(strip)) {
        snapshot.rows[index] = row.to_vec();
    }
    for (id, value) in entries.items {
        if RETIRED.contains(&id.as_str()) {
            continue;
        }
        // rc.14: the two-option Hitbox Visualization row became a checklist (`legend::migrate`).
        let old = (id == super::legend::ROW).then(|| value.as_array().map(|a| a.iter().map(|v| v.as_u64().unwrap_or(0).min(1) as u8).collect::<Vec<_>>())).flatten();
        let value = old.and_then(|old| super::legend::migrate(&old)).map_or(value, |row| row.to_vec().into());
        let old_trim = (id == "recording_crop").then(|| {
            value.as_array()?.iter().map(|v| v.as_u64().filter(|v| *v <= 1).map(|v| v as u8)).collect::<Option<Vec<_>>>()
        }).flatten();
        let value = old_trim.and_then(|old| super::trim::Trim::migrate(&old)).map_or(value, |row| row.to_vec().into());
        match def(&id) {
            Some((index, def)) => match parse_row(def, &value) {
                Ok(row) => snapshot.rows[index] = row,
                Err(reason) => issues.push(Issue { at: format!("{label}.{id}"), reason }),
            },
            None => match kept_value(&id, value) {
                Ok(value) => { snapshot.extra.insert(id, value); }
                Err(reason) => issues.push(Issue { at: format!("{label}.{id}"), reason }),
            },
        }
    }
    for id in entries.duplicates {
        issues.push(Issue { at: format!("{label}.{id}"), reason: Reason::DuplicateKey });
        // A key that was given twice has no single value to trust: a known row takes its factory value.
        if let Some((index, def)) = def(&id) {
            snapshot.rows[index] = def.default.to_vec();
        }
    }
    // The Buffs editor's per-role keys: a role without its key takes the legacy checklist's buffs; a present key wins.
    let legacy = super::state::buff::migrate(snapshot.get("buff_state").unwrap_or(&[]));
    if legacy.iter().any(|v| *v != 0) {
        for key in super::state::settings::BUFF_KEYS {
            snapshot.extra.entry(key).or_insert_with(|| super::state::settings::Buffs::encode(&legacy));
        }
    }
    snapshot.sync_egg_names(&snapshot.egg_precision(), None);
    snapshot
}

/// Read the file's contents. Never fails: whatever cannot be read takes its factory value and is
/// listed in `Loaded::issues`.
pub fn parse(text: &str) -> Loaded {
    let mut issues = Vec::new();
    let top = match serde_json::from_str::<Top>(text) {
        Ok(top) => top,
        Err(error) => {
            let reason = if error.is_data() { Reason::NotAnObject } else { Reason::Syntax(error.to_string()) };
            issues.push(Issue { at: String::new(), reason });
            return Loaded { settings: Settings::factory(), issues };
        }
    };
    for label in &top.repeated {
        issues.push(Issue { at: (*label).to_owned(), reason: Reason::DuplicateKey });
    }
    for key in &top.others.duplicates {
        issues.push(Issue { at: key.clone(), reason: Reason::DuplicateKey });
    }
    let menu = snapshot_from("menu", top.menu, &mut issues);
    let defaults = snapshot_from("defaults_menu", top.defaults, &mut issues);
    let mut extra = Map::new();
    let mut egg_zones = EggZones::default();
    for (key, value) in top.others.items {
        if key == EggZones::KEY {
            egg_zones = EggZones::parse(value, &mut issues);
        } else if !RETIRED.contains(&key.as_str()) {
            extra.insert(key, value);
        }
    }
    Loaded { settings: Settings { menu, defaults, egg_zones, extra }, issues }
}

/// `parse` for the bytes of a file: text that is not UTF-8 is a corrupt file like any other.
pub fn parse_bytes(bytes: &[u8]) -> Loaded {
    match std::str::from_utf8(bytes) {
        Ok(text) => parse(text),
        Err(error) => Loaded {
            settings: Settings::factory(),
            issues: vec![Issue { at: String::new(), reason: Reason::Syntax(format!("not UTF-8: {error}")) }],
        },
    }
}

/// Close of the menu, as far as the file is concerned (SPEC-core-04 §5).
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseReason {
    /// The player closed the menu.
    Closed,
    /// Every controller was unplugged: nothing is written (SPEC-core-03 §2.3).
    AllControllersUnplugged,
}

/// Whether closing the menu for `reason` writes the file.
#[cfg(test)]
pub const fn writes_on_close(reason: CloseReason) -> bool {
    matches!(reason, CloseReason::Closed)
}

/// The steps of a commit, in order: the globals features read are replaced before the write is
/// queued, so features see the change from the next frame (SPEC-core-04 §5).
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommitStep {
    Publish,
    QueueWrite,
}

#[cfg(test)]
pub const COMMIT_ORDER: [CommitStep; 2] = [CommitStep::Publish, CommitStep::QueueWrite];

/// How the file is written.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteMode {
    /// A writer thread with a 64 KiB stack takes the jobs.
    Thread,
    /// The thread could not be created: write on the caller (SPEC-core-04 §6 "Thread failure").
    Synchronous,
}

/// The stack of the writer thread and the boot-time loader thread (SPEC-core-04 §5, §8, amended 2026-11-02: the sizes come from
/// the measured thread table, `model::thread_stacks`; the loader keeps its own thread).
#[cfg(test)]
pub const WRITER_STACK_BYTES: usize = crate::model::thread_stacks::of(crate::model::thread_stacks::ThreadId::IniWriter).bytes;
#[cfg(test)]
pub const LOADER_STACK_BYTES: usize = crate::model::thread_stacks::of(crate::model::thread_stacks::ThreadId::SettingsLoad).bytes;

#[cfg(test)]
pub const fn write_mode(writer_thread_started: bool) -> WriteMode {
    if writer_thread_started {
        WriteMode::Thread
    } else {
        WriteMode::Synchronous
    }
}

#[cfg(test)]
mod tests {
    lib_unit_tests! {
    use super::*;

    fn factory_round_trips() {
        let factory = Settings::factory();
        assert_eq!(parse(&factory.to_json()).settings, factory);
    }

    fn an_old_file_without_recording_roles_reads_player() {
        use crate::model::recording_menu::ViewRole::Player;
        let loaded = parse(r#"{"menu":{},"defaults_menu":{}}"#);
        assert!(loaded.issues.is_empty(), "{:?}", loaded.issues);
        assert_eq!(loaded.settings.recording_roles(), [Player, Player]);
        assert!(!loaded.settings.to_json().contains("recording_roles"));
    }

    fn recording_roles_round_trip_and_ignore_bad_values() {
        use crate::model::recording_menu::ViewRole::{Cpu, Player};
        for roles in [[Cpu, Player], [Player, Cpu]] {
            let mut settings = Settings::factory();
            settings.set_recording_roles(roles);
            let loaded = parse(&settings.to_json());
            assert!(loaded.issues.is_empty(), "{:?}", loaded.issues);
            assert_eq!(loaded.settings.recording_roles(), roles);
        }
        for (value, roles) in [
            (serde_json::json!(3), [Player, Player]),
            (serde_json::json!({"popup":"zzz","page":7}), [Player, Player]),
            (serde_json::json!({"popup":"cpu"}), [Cpu, Player]),
        ] {
            let input = serde_json::json!({"menu":{}, "defaults_menu":{}, "recording_roles":value});
            let loaded = parse(&input.to_string());
            assert!(loaded.issues.is_empty(), "{:?}", loaded.issues);
            assert_eq!(loaded.settings.recording_roles(), roles);
            let saved: Value = serde_json::from_str(&loaded.settings.to_json()).unwrap();
            assert_eq!(saved["recording_roles"], input["recording_roles"]);
        }
    }

    fn hit_streak_defaults_to_off_in_new_and_old_settings() {
        let old = parse(r#"{"menu":{"eggsercise":[0,1,0,0,0]},"defaults_menu":{"btt":[0,1]}}"#);
        assert!(old.issues.is_empty(), "{:?}", old.issues);
        for settings in [Settings::factory(), old.settings] {
            for id in ["eggsercise_hit_streak", "btt_hit_streak"] {
                assert_eq!(settings.menu.get(id), Some(&[1, 0][..]), "{id} menu");
                assert_eq!(settings.defaults.get(id), Some(&[1, 0][..]), "{id} defaults");
            }
        }
    }

    fn hit_streak_choices_round_trip_independently() {
        let mut settings = Settings::factory();
        settings.menu.set("eggsercise_hit_streak", &[0, 1]).unwrap();
        settings.defaults.set("btt_hit_streak", &[0, 1]).unwrap();

        let loaded = parse(&settings.to_json());
        assert!(loaded.issues.is_empty(), "{:?}", loaded.issues);
        assert_eq!(loaded.settings.menu.get("eggsercise_hit_streak"), Some(&[0, 1][..]));
        assert_eq!(loaded.settings.menu.get("btt_hit_streak"), Some(&[1, 0][..]));
        assert_eq!(loaded.settings.defaults.get("eggsercise_hit_streak"), Some(&[1, 0][..]));
        assert_eq!(loaded.settings.defaults.get("btt_hit_streak"), Some(&[0, 1][..]));
    }

    #[test]
    fn eggs_hitbox_invalid_rule_recovers_only_its_snapshot_field() {
        let selection = serde_json::json!({"key":{"kind":8,"motion":33,"slot":0,"part":1,"line":26},"number":7});
        for invalid in [
            serde_json::json!({"selections":[selection, selection]}),
            serde_json::json!({"options":{"any":true,"random":true}}),
            serde_json::json!({"selections":"wrong shape"}),
        ] {
            let original = serde_json::json!({
                "menu":{"eggsercise_precision":invalid, "eggsercise_projectiles":[1,0]},
                "defaults_menu":{"eggsercise_precision":{"selections":[selection]}}
            });
            let load = parse(&original.to_string());
            assert_eq!(load.issues.len(), 1);
            assert_eq!(load.issues[0].at, "menu.eggsercise_precision");
            assert!(load.settings.menu.extra().get("eggsercise_precision").is_none());
            assert_eq!(load.settings.menu.get("eggsercise_projectiles"), Some(&[1,0][..]));
            assert_eq!(load.settings.defaults.extra()["eggsercise_precision"], original["defaults_menu"]["eggsercise_precision"]);
        }
    }

    #[test]
    fn eggs_hitbox_downgrade_keeps_current_and_default_choices_on_rewrite() {
        let raw = |number: u32, slot: u8, pick: [u8; 2]| serde_json::json!({
            "eggsercise_precision": {"selections": [{"key": {"kind":8,"motion":33,"slot":slot,"part":1,"line":26,"ordinal":2},
                "number":number}], "options":{"flash":false,"counters":true,"random":true}},
            "eggsercise_projectiles":pick
        });
        let original = serde_json::json!({"menu":raw(7,0,[1,0]),"defaults_menu":raw(11,1,[0,1])});
        // This uses the production v0.5.0 parse/edit/rewrite API and runs verbatim on that version.
        let mut load = parse(&original.to_string());
        assert!(load.issues.is_empty());
        load.settings.menu.set("hud", &[0, 1]).unwrap();
        let written: Value = serde_json::from_str(&load.settings.to_json()).unwrap();
        for slot in ["menu", "defaults_menu"] {
            for key in ["eggsercise_precision", "eggsercise_projectiles"] {
                assert_eq!(written[slot][key], original[slot][key], "{slot}.{key}");
            }
        }
    }

    #[test]
    fn legacy_names_migrate_beside_rules() {
        let choice = |number: u32, ordinal: u32| serde_json::json!({"number":number,"key":{
            "kind":0,"motion":super::super::hash40::hash40("attack_air_b"),"line":3,"slot":1,"part":0,"ordinal":ordinal}});
        let rules = serde_json::json!({"selections":[choice(9,2),choice(4,1)]});
        let settings = parse(&serde_json::json!({"menu":{"eggsercise_precision":rules}}).to_string()).settings;
        let saved: Value = serde_json::from_str(&settings.to_json()).unwrap();
        let names = &saved["menu"]["eggsercise_names"];
        assert_eq!(names["4"]["suffix"], 1, "first saved number gets first move-local suffix");
        assert_eq!(names["9"]["suffix"], 2);
        assert_eq!(saved["menu"]["eggsercise_precision"], rules);
        assert!(saved["defaults_menu"].get("eggsercise_names").is_none());
    }

    #[test]
    fn quiz_names_preserve_full_legacy_record_and_wildcard() {
        let choices: Vec<_> = (0..65).map(|i| serde_json::json!({"number":100-i,
            "key":{"kind":7,"motion":8,"slot":0,"part":0,"line":100+i}})).collect();
        let rules = serde_json::json!({"selections":choices,"options":{"random":true}});
        assert!(rules.to_string().len() > 4096);
        let source = serde_json::json!({"menu":{"eggsercise_precision":rules},"defaults_menu":{"eggsercise_precision":rules}});
        let loaded = parse(&source.to_string());
        assert!(loaded.issues.is_empty());
        let mut settings = loaded.settings;
        let current = settings.menu.egg_precision();
        let mut book = settings.menu.egg_names(&current);
        book.get_mut(&100).unwrap().rename("kept wildcard");
        settings.menu.set_kept(super::super::egg_names::KEY, serde_json::json!(book)).unwrap();
        let saved: Value = serde_json::from_str(&settings.to_json()).unwrap();
        for slot in ["menu", "defaults_menu"] { assert_eq!(saved[slot]["eggsercise_precision"], rules); }
        let restored = parse(&saved.to_string()).settings;
        let restored_rules = restored.menu.egg_precision();
        let wildcard = restored_rules.selections[0];
        assert_eq!(wildcard.number, 100);
        assert!(wildcard.key.matches(super::super::trace_hit::TraceKey { line: (17 << 48) | 100, ordinal: 4, ..wildcard.key }));
        assert!(!wildcard.key.matches(super::super::trace_hit::TraceKey { line: 101, ..wildcard.key }));
        assert_eq!(restored.menu.egg_names(&restored_rules)[&100].caption(None), "kept wildcard");
        assert_eq!(restored.defaults.egg_names(&restored.defaults.egg_precision())[&100].caption(None), "move 65");
    }

    #[test]
    fn eggs_hitbox_settings_default_to_unrestricted_with_projectiles_on() {
        let old = parse(r#"{"menu":{"eggsercise":[0,1,0,0,0]},"defaults_menu":{}}"#);
        assert!(old.issues.is_empty());
        for settings in [Settings::factory(), old.settings] {
            for snapshot in [&settings.menu, &settings.defaults] {
                assert_eq!(snapshot.get("eggsercise_projectiles"), Some(&[0, 1][..]));
                assert!(snapshot.extra().get(Snapshot::EGG_PRECISION_KEY).is_none());
                assert_eq!(snapshot.egg_precision(), CoursePrecision::default());
            }
        }
    }

    #[test]
    fn eggs_hitbox_selections_and_projectiles_round_trip_independently() {
        let rules = |number: u32, ordinal: u32| serde_json::json!({
            "selections": [{"key":{"kind":8,"motion":12345,"slot":2,"part":1,"line":26,"ordinal":ordinal},"number":number}],
            "options":{"flash":true,"counters":false,"any":true}
        });
        let current = rules(7, 1);
        let defaults = rules(13, 2);
        let input = serde_json::json!({
            "menu":{"eggsercise_precision":current, "eggsercise_projectiles":[1,0], "btt_projectiles":[0,1]},
            "defaults_menu":{"eggsercise_precision":defaults,"eggsercise_projectiles":[0,1],"btt_projectiles":[1,0]}
        });
        let mut loaded = parse(&input.to_string());
        assert!(loaded.issues.is_empty());
        // An unrelated menu edit and save pass the rule through the legacy unknown-key storage path.
        loaded.settings.menu.set("hud", &[0, 1]).unwrap();
        let restored = parse(&loaded.settings.to_json());
        assert!(restored.issues.is_empty());
        for (snapshot, expected, projectile, btt) in [
            (&restored.settings.menu, current, [1, 0], [0, 1]),
            (&restored.settings.defaults, defaults, [0, 1], [1, 0]),
        ] {
            assert_eq!(snapshot.extra()["eggsercise_precision"], expected);
            let precision: CoursePrecision = serde_json::from_value(expected).unwrap();
            assert_eq!(snapshot.egg_precision(), precision);
            assert!(precision.options.any_hit);
            assert_eq!(precision.selections.len(), 1);
            assert_eq!(snapshot.get("eggsercise_projectiles"), Some(projectile.as_slice()));
            assert_eq!(snapshot.get("btt_projectiles"), Some(btt.as_slice()));
        }
    }

    fn a_bad_row_defaults_and_is_reported() {
        let loaded = parse(r#"{"menu":{"lra_reset":"x","stage_hazards":[1,0]}}"#);
        assert_eq!(loaded.issues.len(), 1);
        assert!(loaded.settings.menu.lra_reset());
        assert!(loaded.settings.menu.stage_hazards());
    }

    fn retired_hitbox_colour_slot_is_ignored_in_both_snapshots_and_round_trips() {
        for obsolete in [serde_json::json!(0), serde_json::json!(1), serde_json::json!(255), serde_json::json!(-1),
                         serde_json::json!("obsolete"), Value::Null, serde_json::json!({}), serde_json::json!([])] {
            let saved = serde_json::json!({
                "menu": {"hitbox_vis": [1, 0, 1, obsolete.clone(), 1, 0, 1], "lra_reset": [0, 1]},
                "defaults_menu": {"hitbox_vis": [0, 1, 0, obsolete, 0, 1, 0], "lra_reset": [1, 0]}
            });
            let loaded = parse(&saved.to_string());
            assert!(loaded.issues.is_empty(), "{:?}", loaded.issues);
            assert_eq!(loaded.settings.menu.get("hitbox_vis"), Some([1, 0, 1, 0, 1, 0, 1].as_slice()));
            assert_eq!(loaded.settings.defaults.get("hitbox_vis"), Some([0, 1, 0, 0, 0, 1, 0].as_slice()));
            assert!(!loaded.settings.menu.lra_reset());
            assert!(loaded.settings.defaults.lra_reset());
            assert_eq!(parse(&loaded.settings.to_json()).settings, loaded.settings);
        }
        let mut snapshot = Snapshot::factory();
        snapshot.set("hitbox_vis", &[1, 0, 1, 255, 1, 0, 1]).unwrap();
        assert_eq!(snapshot.get("hitbox_vis"), Some([1, 0, 1, 0, 1, 0, 1].as_slice()));
        assert_eq!(snapshot.set("hitbox_vis", &[1, 0, 1, 255, 2, 0, 1]), Err(Reason::ElementAboveMax));
        let (_, def) = def("hitbox_vis").unwrap();
        assert_eq!(parse_row(def, &serde_json::json!([1, 0, "bad", null, 1, 0, 1])), Err(Reason::ElementNotAByte));
    }

    fn cycle_settings_migrate_and_round_trip_both_roles_and_defaults() {
        use crate::model::ordered_roster::OrderedFighterRoster;
        use crate::model::trio::{TrioFighter, CHOICES};

        let pos = |kind| CHOICES.iter().position(|(candidate, _)| *candidate == kind).unwrap();
        let mut player = vec![0u8; CHOICES.len() + 1];
        player[0] = 4; // The previously recorded rank-one Alph cycle.
        player[pos(0x2b) + 1] = 1;
        let mut cpu = vec![0u8; CHOICES.len() * 2 + 1];
        cpu[pos(0x56) + 1] = 1;
        cpu[CHOICES.len() + 1 + pos(0x56)] = 2;
        let raw = serde_json::json!({
            "menu": {"player_roster": player, "cpu_roster": cpu, "unrelated": {"a": 42}},
            "defaults_menu": {"player_roster": cpu, "cpu_roster": player}
        });
        let loaded = parse(&raw.to_string());
        assert!(loaded.issues.is_empty(), "{:?}", loaded.issues);
        let saved = serde_json::from_str::<Value>(&loaded.settings.to_json()).unwrap();
        let read = |snapshot: &str, role: &str, kind, expected| {
            let value = saved[snapshot][role].clone();
            assert_eq!(value[0], 0);
            let roster = serde_json::from_value::<OrderedFighterRoster>(value).unwrap();
            assert_eq!(roster.fighters(), [TrioFighter::from_encoded(expected).unwrap()]);
            assert_eq!(roster.choice(kind).unwrap().encoded(), expected);
        };
        read("menu", "player_roster", 0x2b, 0x22b);
        read("menu", "cpu_roster", 0x56, 0x256);
        read("defaults_menu", "player_roster", 0x56, 0x256);
        read("defaults_menu", "cpu_roster", 0x2b, 0x22b);
        assert_eq!(saved["menu"]["unrelated"], raw["menu"]["unrelated"]);
        assert_eq!(parse(&saved.to_string()).settings.to_json(), loaded.settings.to_json());
    }

    fn practice_fighter_rows_validate_the_selected_kinds_forms_on_write_and_load() {
        let mut settings = Settings::factory();
        let kind = 0x56;
        let edge = (0..def("edge_cpu_fighter").unwrap().1.len)
            .find(|&index| super::super::edge_juggle::picker::fighter_kind_at(index) == Some(kind)).unwrap();
        let moves = super::super::mashout::moves::ATTACKER_ROW;
        let attacker = (0..def(moves).unwrap().1.len)
            .find(|&index| super::super::mashout::moves::scenario(index).is_some_and(|move_| move_.attacker_kind == kind)).unwrap();
        for (key, index) in [(moves, attacker), ("edge_cpu_fighter", edge), ("juggle_cpu_fighter", edge), ("trap_cpu_fighter", edge)] {
            let mut row = vec![0u8; def(key).unwrap().1.len];
            row[index] = 3;
            settings.menu.set(key, &row).unwrap();
            settings.defaults.set(key, &row).unwrap();
            row[index] = 4;
            assert_eq!(settings.menu.set(key, &row), Err(Reason::ElementAboveMax), "{key}");
        }
        let contents = settings.to_json();
        let loaded = parse(&contents);
        assert_eq!(loaded.settings, settings);
        assert!(loaded.issues.is_empty(), "{:?}", loaded.issues);
    }

    /// rc.9: this module's cases in one table. Each case runs on its own thread, as the test harness ran it.
    #[test]
    fn case_table() {
        crate::test_table::run(&[
            ("an_old_file_without_recording_roles_reads_player", an_old_file_without_recording_roles_reads_player as fn()),
            ("recording_roles_round_trip_and_ignore_bad_values", recording_roles_round_trip_and_ignore_bad_values as fn()),
            ("factory_round_trips", factory_round_trips as fn()),
            ("cycle_settings_migrate_and_round_trip_both_roles_and_defaults", cycle_settings_migrate_and_round_trip_both_roles_and_defaults as fn()),
            ("practice_fighter_rows_validate_the_selected_kinds_forms_on_write_and_load", practice_fighter_rows_validate_the_selected_kinds_forms_on_write_and_load as fn()),
            ("retired_hitbox_colour_slot_is_ignored_in_both_snapshots_and_round_trips", retired_hitbox_colour_slot_is_ignored_in_both_snapshots_and_round_trips as fn()),
            ("a_bad_row_defaults_and_is_reported", a_bad_row_defaults_and_is_reported as fn()),
            ("hit_streak_defaults_to_off_in_new_and_old_settings", hit_streak_defaults_to_off_in_new_and_old_settings as fn()),
            ("hit_streak_choices_round_trip_independently", hit_streak_choices_round_trip_independently as fn()),
        ]);
    }
    }
}
