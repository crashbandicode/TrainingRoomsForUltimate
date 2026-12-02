//! Stable ATTACK identity and a single live sample for trace and target scoring.
use super::eggs;
#[cfg(any(test, target_os = "switch"))]
use super::hitbox::{self, Cell};
use serde::{Deserialize, Serialize};

/// A script line and its issuing object kind and motion, portable across object lifetimes.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub struct TraceKey {
    pub kind: i32,
    pub motion: u64,
    pub slot: u8,
    pub part: u8,
    pub line: u64,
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
// Zero in the upper field means the selected line has no frame qualification.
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

    /// The selected line requires an exact frame only for otherwise identical writes.
    pub fn matches(self, live: Self) -> bool {
        self.same_literals(live) && (self.line >> LITERAL_BITS == 0 || self.line == live.line)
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
        Some(Self { kind, motion, slot, part, line })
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
impl TraceHit {
    pub(crate) const EMPTY: Self = Self {
        key: TraceKey { kind: 0, motion: 0, slot: 0, part: 0, line: 0 },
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
    stamp: Option<PostSimStamp>,
    complete: bool,
    hits: Vec<TraceHit>,
}

#[cfg(any(test, target_os = "switch"))]
impl PostSimFrame {
    pub(crate) fn new() -> Self {
        Self { stamp: None, complete: false, hits: Vec::with_capacity(POST_SIM_HITS) }
    }

    pub(crate) fn publish(&mut self, stamp: PostSimStamp, hits: &[TraceHit], complete: bool) {
        let n = hits.len().min(POST_SIM_HITS);
        self.hits.clear();
        self.hits.extend_from_slice(&hits[..n]);
        self.stamp = Some(stamp);
        self.complete = complete && n == hits.len();
    }

    pub(crate) fn take(&mut self, now: PostSimStamp, out: &mut [TraceHit]) -> Option<(usize, bool)> {
        let stamp = self.stamp.take()?;
        if stamp.source != now.source || stamp.attempt != now.attempt || now.tick.wrapping_sub(stamp.tick) != 1 {
            return None;
        }
        let n = out.len().min(self.hits.len());
        out[..n].copy_from_slice(&self.hits[..n]);
        Some((n, self.complete && n == self.hits.len()))
    }
}

/// Recent command writes and their current motion executions. Both buffers
/// reserve their full capacity before any game hook runs.
#[cfg(any(test, target_os = "switch"))]
pub(crate) struct Writes {
    keys: Vec<(Source, TraceKey, u32)>,
    motions: Vec<(Source, u64, f32, u32)>,
    serial: u32,
}

#[cfg(any(test, target_os = "switch"))]
impl Writes {
    pub(crate) fn new() -> Self {
        Self { keys: Vec::with_capacity(WRITE_LIMIT), motions: Vec::with_capacity(64), serial: 0 }
    }

    pub(crate) fn observe(&mut self, source: Source, motion: u64, frame: f32) -> u32 {
        // A repeated use of the same move changes the motion or rewinds it
        // between the two writes. Compare consecutive simulation observations.
        if let Some(entry) = self.motions.iter_mut().find(|entry| entry.0 == source) {
            if entry.1 == motion && frame >= entry.2 {
                entry.2 = frame;
                return entry.3;
            }
            self.serial = self.serial.wrapping_add(1).max(1);
            *entry = (source, motion, frame, self.serial);
        } else {
            self.serial = self.serial.wrapping_add(1).max(1);
            if self.motions.len() == self.motions.capacity() { self.motions.remove(0); }
            self.motions.push((source, motion, frame, self.serial));
        }
        self.serial
    }

    pub(crate) fn put(&mut self, source: Source, key: TraceKey, execution: u32) {
        if let Some(index) = self.keys.iter().position(|(from, old, _)| *from == source && old.slot == key.slot) {
            self.keys.remove(index);
        } else if self.keys.len() == self.keys.capacity() {
            self.keys.remove(0);
        }
        self.keys.push((source, key, execution));
    }

    pub(crate) fn get(&self, source: Source, slot: u8, part: u8, motion: u64, execution: u32) -> Option<TraceKey> {
        self.keys.iter().rev().find_map(|&(from, key, run)| {
            (from == source && key.slot == slot && key.part == part && key.motion == motion && run == execution).then_some(key)
        })
    }

    /// The command hook discovers sources outside ArticleModule's visible ring.
    /// A snapshot contains only addresses to revalidate once the cache unlocks.
    pub(crate) fn projectiles(&self, epoch: u32, out: &mut [Source]) -> Option<usize> {
        let mut n = 0;
        for &(source, _, _) in self.keys.iter().rev() {
            if source.epoch == epoch && matches!(source.object >> 28, 1 | 4)
                && !out[..n].contains(&source)
            {
                *out.get_mut(n)? = source;
                n += 1;
            }
        }
        Some(n)
    }

    pub(crate) fn clear(&mut self) {
        self.keys.clear();
        self.motions.clear();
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
        assert_eq!(writes.get(source, 0, spike.part, spike.motion, execution), Some(spike));
        assert_eq!(writes.observe(source, bolt.motion, 3.0), execution);
        writes.put(source, bolt, execution);
        assert_eq!(writes.get(source, 0, spike.part, spike.motion, execution), Some(bolt));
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
        assert!(std::mem::size_of::<TraceHit>() <= 72);
        let source = Source { object: 8, accessor: 0x1234000, epoch: 12 };
        let hit = TraceHit {
            key: issue(&segment(true), 0.0), object: 0x1008_0000, execution: 9, motion_frame: 2.0,
            pill: eggs::Hit([1.0, 2.0, 3.0], [1.0, 2.0, 3.0], 4.0, 5.0), rehit: 3, stopped: true,
        };
        let mut frame = PostSimFrame::new();
        let mut out = [TraceHit::EMPTY; 2];
        let stamp = PostSimStamp { source, attempt: 7, tick: u32::MAX };
        let next = PostSimStamp { tick: 0, ..stamp };
        frame.publish(stamp, &[hit], true);
        assert_eq!(frame.take(next, &mut out), Some((1, true)));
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
            frame.publish(stamp, &[], true);
            assert_eq!(frame.take(wrong, &mut []), None);
            assert_eq!(frame.take(next, &mut []), None);
        }
        frame.publish(stamp, &[], false);
        assert_eq!(frame.take(next, &mut []), Some((0, false)));
        frame.publish(stamp, &[], true);
        assert_eq!(frame.take(next, &mut []), Some((0, true)));
        frame.publish(stamp, &[TraceHit::EMPTY], true);
        assert_eq!(frame.take(next, &mut []), Some((0, false)));
        frame.publish(stamp, &[TraceHit::EMPTY; POST_SIM_HITS + 1], true);
        let mut out = [TraceHit::EMPTY; POST_SIM_HITS];
        assert_eq!(frame.take(next, &mut out), Some((POST_SIM_HITS, false)));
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
        }
        let mut out = [Source::EMPTY; 2];
        assert_eq!(writes.projectiles(12, &mut out), Some(2));
        assert!(out == [second, first]);
        assert_eq!(writes.projectiles(12, &mut out[..1]), None);

        let run = writes.observe(first, late.motion, 3.0);
        writes.put(first, late, run);
        writes.put(first, TraceKey { slot: 1, ..late }, run);
        assert_eq!(writes.projectiles(12, &mut out), Some(2));
        assert!(out == [first, second]);
        assert_eq!(writes.get(first, 0, late.part, late.motion, run), Some(late));
        assert_eq!(writes.projectiles(13, &mut out), Some(0));
    }

}
