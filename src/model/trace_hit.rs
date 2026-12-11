//! Stable ATTACK identity and a single live sample for trace and target scoring.
use super::eggs;
#[cfg(any(test, target_os = "switch"))]
use super::hitbox::{self, Cell};
use core::hash::{Hash, Hasher};
use serde::{Deserialize, Serialize};

/// A script line and its issuing object kind and motion, portable across object lifetimes.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct TraceKey {
    pub kind: i32,
    pub motion: u64,
    pub slot: u8,
    pub part: u8,
    pub line: u64,
    #[serde(default, skip_serializing_if = "ordinal_is_legacy")]
    pub ordinal: u32,
}

fn ordinal_is_legacy(ordinal: &u32) -> bool { *ordinal == 0 }

impl Hash for TraceKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.kind.hash(state);
        self.motion.hash(state);
        self.slot.hash(state);
        self.part.hash(state);
        self.selection().line.hash(state);
        if self.ordinal != 0 { self.ordinal.hash(state); }
    }
}

/// Geometry at one simulation pass. Object ID is transient and groups contacts by part.
#[derive(Clone, Copy, Debug)]
pub struct TraceHit {
    pub key: TraceKey,
    pub object: u32,
    pub execution: u32,
    /// Issuer motion at observation, distinct from the authored write frame in the key.
    pub motion_frame: f32,
    pub pill: eggs::Hit,
    pub rehit: u16,
    pub stopped: bool,
}

// Forty-eight fingerprint bits, scoped to a kind/motion/slot/part. The remaining
// sixteen store an observed write frame in sixteenth-frame units plus one.
// The upper field is kept on live keys for old stamp-qualified course rules.
const LITERAL_BITS: u32 = 48;
const LITERAL_MASK: u64 = (1 << LITERAL_BITS) - 1;

impl TraceKey {
    pub fn same_literals(self, other: Self) -> bool {
        self.kind == other.kind && self.motion == other.motion && self.slot == other.slot && self.part == other.part
            && self.line & LITERAL_MASK == other.line & LITERAL_MASK
    }

    pub fn without_write_frame(self) -> Self {
        Self { line: self.line & LITERAL_MASK, ..self }
    }

    /// Store the occurrence without its runtime write frame. Keep the original
    /// frame or wildcard of a previously saved rule.
    pub fn selection(self) -> Self {
        if self.ordinal == 0 { self } else { self.without_write_frame() }
    }

    pub fn matches(self, live: Self) -> bool {
        self.same_literals(live) && if self.ordinal == 0 {
            self.line >> LITERAL_BITS == 0 || self.line == live.line
        } else {
            self.ordinal == live.ordinal
        }
    }
}

#[cfg(any(test, target_os = "switch"))]
impl TraceKey {
    pub(crate) fn from_attack(kind: i32, motion: u64, frame: f32, cell: impl Fn(usize) -> Cell) -> Option<Self> {
        let slot = u8::try_from(cell(1).int()).ok()?;
        let part = u8::try_from(cell(2).int()).ok()?;
        if slot >= hitbox::SLOTS as u8 || !frame.is_finite() || motion == 0 {
            return None;
        }
        let shape = hitbox::parse(hitbox::ATTACK, &cell)?;
        let bits = |float: f32| if float == 0.0 { 0 } else { u64::from(float.to_bits()) };
        let second = [cell(13), cell(14), cell(15)];
        let capsule = second.iter().any(|cell| cell.tag != Cell::NIL.tag);
        // Hash command arguments before any live setters run. Damage and size can depend on charge.
        let fingerprint = [shape.joint, u64::from(capsule)]
            .into_iter()
            .chain((5..=8).map(|i| cell(i).int() as u64))
            .chain(shape.a.into_iter().chain(second.map(Cell::float)).map(bits))
            .fold(0xcbf29ce484222325_u64, |hash, word| {
                (hash ^ word).wrapping_mul(0x100000001b3)
            });
        let write = (frame.max(0.0) * 16.0).round() as u16;
        let line = (fingerprint & LITERAL_MASK) | (u64::from(write.saturating_add(1)) << LITERAL_BITS);
        Some(Self { kind, motion, slot, part, line, ordinal: 0 })
    }
}

/// Native kinds overlap between fighters and weapons. Use separate signed ranges.
#[cfg(any(test, target_os = "switch"))]
pub(crate) fn source_kind(category: u32, raw_kind: i32) -> Option<i32> {
    if !(0..0x4000_0000).contains(&raw_kind) { return None; }
    match category {
        0 => Some(raw_kind),
        1 => Some(!raw_kind),
        4 => Some(raw_kind | 0x4000_0000),
        _ => None,
    }
}

/// A generated child must report either its own validated parent or that parent's root.
#[cfg(any(test, target_os = "switch"))]
pub(crate) fn owned_by(root: u32, parent: u32, reported: u32) -> bool {
    reported == root || reported == parent
}

/// Native modules can own fewer slots than the visualizer's fixed maximum.
#[cfg(any(test, target_os = "switch"))]
pub(crate) fn slot_limit(count: u32) -> i32 {
    if count <= 16 { count.min(hitbox::SLOTS as u32) as i32 } else { 0 }
}

#[cfg(any(test, target_os = "switch"))]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Source {
    pub object: u32,
    pub accessor: usize,
    pub epoch: u32,
}

#[cfg(any(test, target_os = "switch"))]
impl Source {
    pub(crate) const EMPTY: Self = Self { object: 0, accessor: 0, epoch: 0 };
}

#[cfg(any(test, target_os = "switch"))]
pub(crate) const WRITE_LIMIT: usize = 128;

#[cfg(any(test, target_os = "switch"))]
pub(crate) const POST_SIM_HITS: usize = 24;

#[cfg(any(test, target_os = "switch"))]
use super::hit_streak::ArticleMotion;

#[cfg(any(test, target_os = "switch"))]
impl TraceHit {
    pub(crate) const EMPTY: Self = Self {
        key: TraceKey { kind: 0, motion: 0, slot: 0, part: 0, line: 0, ordinal: 0 },
        object: 0,
        execution: 0,
        motion_frame: 0.0,
        pill: eggs::Hit([0.0; 3], [0.0; 3], 0.0, 0.0),
        rehit: 0,
        stopped: false,
    };
}

#[cfg(any(test, target_os = "switch"))]
#[derive(Clone, Copy)]
pub(crate) struct PostSimStamp {
    pub source: Source,
    pub attempt: u32,
    pub tick: u32,
}

/// The game thread owns publication and consumption. Reserve once during install.
#[cfg(any(test, target_os = "switch"))]
pub(crate) struct PostSimFrame {
    stamp: Option<(PostSimStamp, Option<ArticleMotion>)>,
    complete: bool,
    hits: Vec<TraceHit>,
}

#[cfg(any(test, target_os = "switch"))]
impl PostSimFrame {
    pub(crate) fn new() -> Self {
        Self { stamp: None, complete: false, hits: Vec::with_capacity(POST_SIM_HITS) }
    }

    pub(crate) fn publish(&mut self, stamp: PostSimStamp, hits: &[TraceHit], complete: bool, ruled: Option<ArticleMotion>) {
        let n = hits.len().min(POST_SIM_HITS);
        self.hits.clear();
        self.hits.extend_from_slice(&hits[..n]);
        self.stamp = Some((stamp, ruled));
        self.complete = complete && n == hits.len();
    }

    pub(crate) fn take(&mut self, now: PostSimStamp, out: &mut [TraceHit]) -> Option<(usize, bool, Option<ArticleMotion>)> {
        let (stamp, ruled) = self.stamp.take()?;
        if stamp.source != now.source || stamp.attempt != now.attempt || now.tick.wrapping_sub(stamp.tick) != 1 {
            return None;
        }
        let n = out.len().min(self.hits.len());
        out[..n].copy_from_slice(&self.hits[..n]);
        Some((n, self.complete && n == self.hits.len(), ruled))
    }
}

#[cfg(any(test, target_os = "switch"))]
const MOTION_LIMIT: usize = 64;

#[cfg(any(test, target_os = "switch"))]
struct Motion {
    source: Source,
    kind: u64,
    frame: f32,
    execution: u32,
    missed_fingerprint: bool,
    projectile: bool,
}

#[cfg(any(test, target_os = "switch"))]
struct Write {
    source: Source,
    key: TraceKey,
    execution: u32,
    current: bool,
}

/// Retain each fingerprint for the issuing motion execution. Only the last
/// successful write to a slot can supply live geometry.
#[cfg(any(test, target_os = "switch"))]
pub(crate) struct Writes {
    keys: Vec<Write>,
    motions: Vec<Motion>,
    serial: u32,
    pressured_epoch: Option<u32>,
}

#[cfg(any(test, target_os = "switch"))]
impl Writes {
    pub(crate) fn new() -> Self {
        Self { keys: Vec::with_capacity(WRITE_LIMIT), motions: Vec::with_capacity(MOTION_LIMIT),
            serial: 0, pressured_epoch: None }
    }

    pub(crate) fn observe(&mut self, source: Source, motion: u64, frame: f32) -> u32 {
        let index = self.motions.iter().position(|entry| entry.source == source);
        if let Some(index) = index {
            let entry = &mut self.motions[index];
            if entry.kind == motion && frame >= entry.frame {
                entry.frame = frame;
                return entry.execution;
            }
            self.keys.retain(|write| write.source != source);
        } else if self.motions.len() == MOTION_LIMIT {
            self.pressured_epoch = Some(source.epoch);
            return 0;
        } else if self.pressured_epoch == Some(source.epoch) {
            // This source may have written while no slot was available. Observe
            // its current execution, then resume on its next motion boundary.
            self.motions.push(Motion { source, kind: motion, frame, execution: 0, missed_fingerprint: false, projectile: false });
            return 0;
        }
        self.serial = self.serial.wrapping_add(1).max(1);
        let projectile = index.is_some_and(|index| self.motions[index].projectile);
        let entry = Motion { source, kind: motion, frame, execution: self.serial, missed_fingerprint: false, projectile };
        if let Some(index) = index {
            self.motions[index] = entry;
        } else {
            self.motions.push(entry);
        }
        self.serial
    }

    /// Discard retired sources at the capacity boundary, never a live count.
    pub(crate) fn prune_at_limit(&mut self, mut active: impl FnMut(Source) -> bool) {
        if self.keys.len() < WRITE_LIMIT && self.motions.len() < MOTION_LIMIT { return; }
        let previous = self.motions.len();
        self.motions.retain(|entry| active(entry.source));
        if self.motions.len() != previous {
            self.keys.retain(|write| self.motions.iter().any(|entry| entry.source == write.source));
        }
    }

    pub(crate) fn invalidate_slot(&mut self, source: Source, slot: u8) {
        for write in &mut self.keys {
            if write.source == source && write.key.slot == slot {
                write.current = false;
            }
        }
    }

    pub(crate) fn put(&mut self, source: Source, mut key: TraceKey, execution: u32) -> Option<TraceKey> {
        if execution == 0 { return None; }
        self.invalidate_slot(source, key.slot);
        let motion = self.motions.iter_mut().find(|entry| {
            entry.source == source && entry.kind == key.motion && entry.execution == execution
        })?;
        if let Some(index) = self.keys.iter().position(|write| {
            write.source == source && write.execution == execution && write.key.same_literals(key)
        }) {
            key.ordinal = self.keys[index].key.ordinal.checked_add(1)?;
            self.keys.remove(index);
        } else {
            if motion.missed_fingerprint || self.keys.len() == WRITE_LIMIT {
                // Future unseen fingerprints in this execution may be repeats.
                motion.missed_fingerprint = true;
                return None;
            }
            key.ordinal = 1;
        }
        self.keys.push(Write { source, key, execution, current: true });
        Some(key)
    }

    pub(crate) fn get(&self, source: Source, slot: u8, part: u8, motion: u64, execution: u32) -> Option<TraceKey> {
        self.keys.iter().rev().find_map(|write| {
            let key = write.key;
            (write.current && write.source == source && write.execution == execution
                && key.slot == slot && key.part == part && key.motion == motion).then_some(key)
        })
    }

    /// The command hook discovers sources outside ArticleModule's visible ring.
    /// Keep discovery through a motion change, independent of keyed geometry.
    pub(crate) fn remember_projectile(&mut self, source: Source) {
        if matches!(source.object >> 28, 1 | 4) {
            if let Some(index) = self.motions.iter().position(|entry| entry.source == source) {
                let mut entry = self.motions.remove(index);
                entry.projectile = true;
                self.motions.push(entry);
            }
        }
    }

    /// A snapshot contains only addresses to revalidate once the cache unlocks.
    pub(crate) fn projectiles(&self, epoch: u32, out: &mut [Source]) -> Option<usize> {
        let mut n = 0;
        for entry in self.motions.iter().rev().filter(|entry| entry.projectile && entry.source.epoch == epoch) {
            *out.get_mut(n)? = entry.source;
            n += 1;
        }
        Some(n)
    }

    pub(crate) fn clear(&mut self) {
        self.keys.clear();
        self.motions.clear();
        self.pressured_epoch = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::hitbox::{TAG_FLOAT, TAG_INT};

    fn int(value: i64) -> Cell { Cell { raw: value as u64, tag: TAG_INT } }
    fn float(value: f32) -> Cell { Cell { raw: u64::from(value.to_bits()), tag: TAG_FLOAT } }

    fn segment(early: bool) -> [Cell; 15] {
        [
            int(0), int(0), int(0x0003_1ed9_1fca), float(if early { 6.0 } else { 8.0 }),
            int(if early { 270 } else { 70 }), int(60), int(if early { 125 } else { 0 }),
            int(if early { 55 } else { 74 }), float(if early { 6.0 } else { 4.0 }),
            float(0.0), float(if early { 2.0 } else { 4.0 }), float(0.0),
            if early { Cell::NIL } else { float(0.0) },
            if early { Cell::NIL } else { float(14.0) },
            if early { Cell::NIL } else { float(0.0) },
        ]
    }

    fn issue(stack: &[Cell; 15], frame: f32) -> TraceKey {
        TraceKey::from_attack(-42, 0x0007_23d7_54d9, frame, |i| stack[i - 1]).unwrap()
    }

    #[test]
    fn same_segment_slot_distinguishes_thunder_spike_and_bolt() {
        let spike = issue(&segment(true), 0.0);
        let bolt = issue(&segment(false), 3.0);
        assert_eq!((spike.kind, spike.motion, spike.slot, spike.part), (bolt.kind, bolt.motion, bolt.slot, bolt.part));
        assert_ne!(spike.line, bolt.line);
        assert_ne!(spike.line, issue(&segment(false), 0.0).line);
    }

    #[test]
    fn last_write_frame_distinguishes_identical_attack_literals() {
        assert_ne!(issue(&segment(true), 0.0).line, issue(&segment(true), 3.0).line);
    }

    #[test]
    fn ordinary_line_matches_across_observed_motion_frame_drift() {
        let first = issue(&segment(true), 1.0);
        let repeated = issue(&segment(true), 1.3125);
        let selected = first.without_write_frame();
        assert!(first.same_literals(repeated));
        assert_ne!(first, repeated);
        assert!(selected.matches(repeated));
        assert!(!selected.matches(issue(&segment(false), 1.3125)));
        assert!(!selected.matches(TraceKey { part: selected.part + 1, ..repeated }));
    }

    #[test]
    fn an_identical_line_with_a_required_write_frame_matches_only_that_write() {
        let first = issue(&segment(true), 0.0);
        let repeated = issue(&segment(true), 3.0);
        assert!(first.same_literals(repeated));
        assert!(first.matches(first));
        assert!(!first.matches(repeated));
        assert!(!first.matches(first.without_write_frame()));
        assert!(first.without_write_frame().matches(repeated));
    }

    fn publish(writes: &mut Writes, source: Source, key: TraceKey, frame: f32) -> TraceKey {
        let execution = writes.observe(source, key.motion, frame);
        writes.put(source, key, execution);
        writes.get(source, key.slot, key.part, key.motion, execution).unwrap()
    }

    #[test]
    fn observed_attack_occurrence_matches_across_fractional_write_frames() {
        let source = Source { object: 9, accessor: 0x1234000, epoch: 12 };
        let mut writes = Writes::new();
        let first = publish(&mut writes, source, issue(&segment(true), 15.0), 15.0);
        writes.observe(source, first.motion, 25.0);
        let repeated = publish(&mut writes, source, issue(&segment(true), 15.3125), 15.3125);
        assert_eq!(first.without_write_frame(), repeated.without_write_frame());
        assert_eq!(serde_json::to_value(first).unwrap()["ordinal"].as_u64(), Some(1));
        assert!(first.matches(repeated));
    }

    #[test]
    fn same_literal_occurrences_survive_interleaving_and_reset_on_rewind() {
        let source = Source { object: 9, accessor: 0x1234000, epoch: 12 };
        let mut writes = Writes::new();
        let first = publish(&mut writes, source, issue(&segment(true), 15.0), 15.0);
        let other = publish(&mut writes, source, issue(&segment(false), 17.0), 17.0);
        let second = publish(&mut writes, source, issue(&segment(true), 19.0), 19.0);
        assert_eq!(serde_json::to_value(other).unwrap()["ordinal"].as_u64(), Some(1));
        assert_eq!(serde_json::to_value(second).unwrap()["ordinal"].as_u64(), Some(2));
        assert!(!first.without_write_frame().matches(second));
        assert!(first.matches(publish(&mut writes, source, issue(&segment(true), 15.0), 15.0)));
    }

    #[test]
    fn ordinal_does_not_rebase_after_history_pressure() {
        let mut writes = Writes::new();
        let source = Source { object: 9, accessor: 0x1234000, epoch: 12 };
        let temporary = Source { object: 10, ..source };
        let template = issue(&segment(true), 0.0);
        let key = |index: usize| TraceKey { line: (template.line & !LITERAL_MASK) | index as u64, ..template };
        let run = writes.observe(source, template.motion, 1.0);
        for index in 0..WRITE_LIMIT - 1 {
            assert_eq!(writes.put(source, key(index), run).unwrap().ordinal, 1);
        }
        assert_eq!(publish(&mut writes, temporary, key(WRITE_LIMIT - 1), 1.0).ordinal, 1);
        assert!(writes.put(source, key(WRITE_LIMIT), run).is_none());
        assert!(writes.get(source, template.slot, template.part, template.motion, run).is_none());
        writes.prune_at_limit(|live| live != temporary);
        assert!(writes.put(source, key(WRITE_LIMIT), run).is_none());
        assert_eq!(writes.put(source, key(0), run).unwrap().ordinal, 2);
        let new_run = writes.observe(source, template.motion, 0.0);
        assert_ne!(new_run, run);
        assert_eq!(writes.put(source, key(WRITE_LIMIT), new_run).unwrap().ordinal, 1);
    }

    #[test]
    fn source_capacity_recovers_on_its_own_motion_boundary() {
        let mut writes = Writes::new();
        let start = Source { object: 9, accessor: 0x1234000, epoch: 12 };
        let source = |offset: usize| Source { object: start.object + offset as u32, ..start };
        let first = issue(&segment(true), 15.0);
        assert_eq!(publish(&mut writes, start, first, 15.0).ordinal, 1);
        for index in 1..MOTION_LIMIT {
            assert_ne!(writes.observe(source(index), first.motion, 15.0), 0);
        }
        let refused = source(MOTION_LIMIT);
        assert_eq!(writes.observe(refused, first.motion, 15.0), 0);
        writes.prune_at_limit(|live| live != source(1));
        assert_eq!(writes.observe(refused, first.motion, 18.0), 0);
        assert_eq!(writes.observe(refused, first.motion, 19.0), 0);
        assert_eq!(publish(&mut writes, start, first, 19.0).ordinal, 2);
        assert_eq!(publish(&mut writes, refused, first, 15.0).ordinal, 1);
    }

    #[test]
    fn an_unreadable_shape_never_rebases_observed_writes() {
        let mut writes = Writes::new();
        let source = Source { object: 9, accessor: 0x1234000, epoch: 12 };
        let first = issue(&segment(true), 15.0);
        let run = writes.observe(source, first.motion, 15.0);
        assert_eq!(writes.put(source, first, run).unwrap().ordinal, 1);
        writes.invalidate_slot(source, first.slot);
        assert!(writes.get(source, first.slot, first.part, first.motion, run).is_none());
        let repeated = publish(&mut writes, source, issue(&segment(true), 19.0), 19.0);
        assert_eq!(repeated.ordinal, 2);
    }

    #[test]
    fn legacy_keys_read_without_ordinal_and_preserve_frame_qualification() {
        let raw = issue(&segment(true), 15.0);
        let stamped: TraceKey = serde_json::from_value(serde_json::to_value(raw).unwrap()).unwrap();
        assert_eq!(stamped.ordinal, 0);
        assert_eq!(stamped.selection(), stamped);
        assert!(serde_json::to_value(stamped).unwrap().get("ordinal").is_none());
        assert!(stamped.matches(TraceKey { ordinal: 1, ..raw }));
        let drift = TraceKey { ordinal: 1, ..issue(&segment(true), 15.3125) };
        assert!(!stamped.matches(drift));
        assert!(stamped.without_write_frame().matches(drift));
        assert!(!drift.selection().matches(stamped));
    }

    #[test]
    fn damage_size_and_signed_zero_do_not_change_the_key() {
        let original = issue(&segment(true), 0.0);
        let mut charge = segment(true);
        charge[3] = float(34.0);
        charge[8] = float(2.0);
        charge[9] = float(-0.0);
        assert_eq!(original, issue(&charge, -0.0));
    }

    #[test]
    fn raw_fighter_and_weapon_kinds_have_disjoint_keys() {
        assert_eq!(source_kind(0, 25), Some(25));
        assert_eq!(source_kind(1, 25), Some(!25));
        assert_eq!(source_kind(4, 25), Some(0x4000_0019));
        assert_eq!(source_kind(2, 25), None);
        assert_eq!(source_kind(0, -1), None);
    }

    #[test]
    fn receipt_follows_reissues_and_refuses_other_lifetimes() {
        let mut writes = Writes::new();
        let source = Source { object: 9, accessor: 0x1234000, epoch: 12 };
        let spike = issue(&segment(true), 0.0);
        let bolt = issue(&segment(false), 3.0);
        let execution = writes.observe(source, spike.motion, 0.0);
        writes.put(source, spike, execution);
        assert_eq!(writes.get(source, 0, spike.part, spike.motion, execution), Some(TraceKey { ordinal: 1, ..spike }));
        assert_eq!(writes.observe(source, bolt.motion, 3.0), execution);
        writes.put(source, bolt, execution);
        assert_eq!(writes.get(source, 0, spike.part, spike.motion, execution), Some(TraceKey { ordinal: 1, ..bolt }));
        assert_eq!(writes.get(Source { epoch: 13, ..source }, 0, spike.part, spike.motion, execution), None);
        assert_eq!(writes.get(Source { accessor: 0x2345000, ..source }, 0, spike.part, spike.motion, execution), None);
        assert_eq!(writes.get(source, 0, spike.part + 1, spike.motion, execution), None);
        assert_eq!(writes.get(source, 0, spike.part, spike.motion + 1, execution), None);
        writes.clear();
        assert_eq!(writes.get(source, 0, spike.part, spike.motion, execution), None);
    }

    #[test]
    fn same_motion_restart_cannot_inherit_old_write_execution() {
        let mut writes = Writes::new();
        let source = Source { object: 9, accessor: 0x1234000, epoch: 12 };
        let line = issue(&segment(true), 2.0);
        let first = writes.observe(source, line.motion, 0.0);
        assert_eq!(writes.observe(source, line.motion, 2.0), first);
        writes.put(source, line, first);
        assert_eq!(writes.observe(source, line.motion, 9.0), first);
        let second = writes.observe(source, line.motion, 1.0);
        assert_ne!(first, second);
        assert_eq!(writes.get(source, line.slot, line.part, line.motion, second), None);
        let drift = issue(&segment(true), 2.25);
        assert_eq!(writes.observe(source, drift.motion, 2.25), second);
        assert!(line.same_literals(drift));
        assert_ne!(writes.observe(source, drift.motion + 1, 2.25), second);
    }

    #[test]
    fn projectile_ownership_accepts_immediate_parent_or_root_only() {
        assert!(owned_by(25, 25, 25));
        assert!(owned_by(25, 30, 25));
        assert!(owned_by(25, 30, 30));
        assert!(!owned_by(25, 30, 31));
        assert!(!owned_by(25, 25, 30));
    }

    #[test]
    fn guarded_slot_count_bounds_every_slot_read() {
        assert_eq!(slot_limit(0), 0);
        assert_eq!(slot_limit(1), 1);
        assert_eq!(slot_limit(16), 8);
        assert_eq!(slot_limit(u32::MAX), 0);
        assert_eq!(slot_limit(17), 0);
    }

    #[test]
    fn post_simulation_geometry_is_delivered_once_to_the_next_pass() {
        assert!(std::mem::size_of::<TraceHit>() <= 80);
        let source = Source { object: 8, accessor: 0x1234000, epoch: 12 };
        let hit = TraceHit {
            key: issue(&segment(true), 0.0), object: 0x1008_0000, execution: 9, motion_frame: 2.0,
            pill: eggs::Hit([1.0, 2.0, 3.0], [1.0, 2.0, 3.0], 4.0, 5.0), rehit: 3, stopped: true,
        };
        let mut frame = PostSimFrame::new();
        let mut out = [TraceHit::EMPTY; 2];
        let stamp = PostSimStamp { source, attempt: 7, tick: u32::MAX };
        let next = PostSimStamp { tick: 0, ..stamp };
        frame.publish(stamp, &[hit], true, None);
        assert_eq!(frame.take(next, &mut out), Some((1, true, None)));
        assert_eq!(out[0].object, hit.object);
        assert_eq!(out[0].key, hit.key);
        assert_eq!((out[0].motion_frame, out[0].rehit, out[0].stopped), (2.0, 3, true));
        assert_eq!(frame.take(next, &mut out), None);
    }

    #[test]
    fn post_simulation_geometry_rejects_wrong_owner_epoch_attempt_and_late_pass() {
        let source = Source { object: 8, accessor: 0x1234000, epoch: 12 };
        let stamp = PostSimStamp { source, attempt: 7, tick: 20 };
        let next = PostSimStamp { tick: 21, ..stamp };
        let mut frame = PostSimFrame::new();
        for wrong in [
            PostSimStamp { source: Source { object: 9, ..source }, ..next },
            PostSimStamp { source: Source { accessor: source.accessor + 16, ..source }, ..next },
            PostSimStamp { source: Source { epoch: 13, ..source }, ..next },
            PostSimStamp { attempt: 9, ..next },
            PostSimStamp { tick: 22, ..next },
            stamp,
        ] {
            frame.publish(stamp, &[], true, None);
            assert_eq!(frame.take(wrong, &mut []), None);
            assert_eq!(frame.take(next, &mut []), None);
        }
        frame.publish(stamp, &[], false, None);
        assert_eq!(frame.take(next, &mut []), Some((0, false, None)));
        frame.publish(stamp, &[], true, None);
        assert_eq!(frame.take(next, &mut []), Some((0, true, None)));
        frame.publish(stamp, &[TraceHit::EMPTY], true, None);
        assert_eq!(frame.take(next, &mut []), Some((0, false, None)));
        frame.publish(stamp, &[TraceHit::EMPTY; POST_SIM_HITS + 1], true, None);
        let mut out = [TraceHit::EMPTY; POST_SIM_HITS];
        assert_eq!(frame.take(next, &mut out), Some((POST_SIM_HITS, false, None)));
    }

    #[test]
    fn projectile_receipt_discovery_keeps_early_then_late_on_one_source() {
        let mut writes = Writes::new();
        let body = Source { object: 8, accessor: 0x1234000, epoch: 12 };
        let old = Source { object: 0x1007_0000, accessor: 0x2345000, epoch: 11 };
        let first = Source { object: 0x1008_0000, accessor: 0x3456000, epoch: 12 };
        let second = Source { object: 0x1009_0000, accessor: 0x4567000, epoch: 12 };
        let spike = issue(&segment(true), 0.0);
        let late = issue(&segment(false), 3.0);
        for source in [body, old, first, second] {
            let run = writes.observe(source, spike.motion, 0.0);
            writes.put(source, spike, run);
            writes.remember_projectile(source);
        }
        let mut out = [Source::EMPTY; 2];
        assert_eq!(writes.projectiles(12, &mut out), Some(2));
        assert!(out == [second, first]);
        assert_eq!(writes.projectiles(12, &mut out[..1]), None);

        let run = writes.observe(first, late.motion, 3.0);
        writes.put(first, late, run);
        writes.put(first, TraceKey { slot: 1, ..late }, run);
        writes.remember_projectile(first);
        assert_eq!(writes.projectiles(12, &mut out), Some(2));
        assert!(out == [first, second]);
        assert_eq!(writes.get(first, 0, late.part, late.motion, run), Some(TraceKey { ordinal: 1, ..late }));
        let next_motion = late.motion + 1;
        let next_run = writes.observe(first, next_motion, 0.0);
        assert_eq!(writes.get(first, 0, late.part, next_motion, next_run), None);
        assert_eq!(writes.projectiles(12, &mut out), Some(2));
        assert!(out == [first, second]);
        assert_eq!(writes.projectiles(13, &mut out), Some(0));
    }

}
