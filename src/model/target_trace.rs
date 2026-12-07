//! Session trace data. Retain pose and collision samples from the same observer tick.
use crate::model::{eggs::Hit, trace_hit::{TraceHit, TraceKey}};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TracePose {
    pub at: [f32; 2],
    pub kind: i32,
    pub facing: f32,
    pub motion: [u32; 2],
}

struct Frame {
    pose: Option<TracePose>,
    // The trace stores a Hash40, one variant and one slot. Zero means no slot.
    special: u64,
    end: u16,
}

#[test]
fn quiz_review_trace_frame_cost() {
    let old = size_of::<(Option<TracePose>, u16)>();
    let actual = size_of::<Frame>();
    assert!(actual <= old + 8, "{actual} bytes per frame, previously {old}; a slot, variant and Hash40 fit in one word");
}

struct Observation {
    raw: TraceKey,
    pill: Hit,
    id: u16,
    body: bool,
}

pub(crate) struct TraceTake {
    frames: Vec<Frame>,
    hits: Vec<Observation>,
    anchor: Option<TracePose>,
    slot_collisions: u8,
}

pub(crate) struct Hitboxes<'a>(core::slice::Iter<'a, Observation>);

impl Iterator for Hitboxes<'_> {
    type Item = (u16, TraceKey, Hit);

    fn next(&mut self) -> Option<Self::Item> {
        let hit = self.0.next()?;
        Some((hit.id, hit.raw, hit.pill))
    }
}

/// Both ends move with the fighter's root. An equal pair stays a sphere.
pub(crate) fn translate(Hit(a, b, radius, damage): Hit, offset: [f32; 3]) -> Hit {
    let [x, y, z] = offset;
    Hit([a[0] + x, a[1] + y, a[2] + z], [b[0] + x, b[1] + y, b[2] + z], radius, damage)
}

pub(crate) const PANEL_TOP: f32 = -240.0;
pub(crate) const TRACE_CALLOUT_WIDTH: f32 = 350.0;
pub(crate) const TRACE_CALLOUT_HEIGHT: f32 = 48.0;

pub(crate) struct TraceCallout {
    pub(crate) label: [f32; 2],
    pub(crate) leader: [[f32; 2]; 4],
}

/// Prefer the space below the orb. Reverse the leader when that space would
/// put its caption or any dash into the editor panel.
pub(crate) fn callout([x, y]: [f32; 2], extent: f32) -> TraceCallout {
    let half = TRACE_CALLOUT_HEIGHT / 2.0;
    let min_y = PANEL_TOP + half + 10.0;
    let max_y = 540.0 - half - 10.0;
    let below = y - extent - 108.0;
    let direction = if below >= min_y { -1.0 } else { 1.0 };
    let end = (y + direction * (extent + 108.0)).clamp(min_y, max_y);
    let x = x.clamp(-955.0, 955.0);
    let label_x = x.clamp(-950.0 + TRACE_CALLOUT_WIDTH / 2.0, 950.0 - TRACE_CALLOUT_WIDTH / 2.0);
    let start = (y + direction * (extent + 9.0)).clamp(PANEL_TOP + 9.0, 531.0);
    let leader_end = end - direction * (half + 6.0);
    let leader = core::array::from_fn(|i| {
        let t = (i as f32 + 0.5) / 4.0;
        [x + (label_x - x) * t, start + (leader_end - start) * t]
    });
    TraceCallout { label: [label_x, end], leader }
}

const PREVIEW_BOTTOM: f32 = PANEL_TOP + 24.0;
const PREVIEW_TOP: f32 = 504.0;
const PREVIEW_SIDE: f32 = 912.0;
pub(crate) const MAX_CAMERA_SHIFT: f32 = 384.0;
const PREVIEW_CENTRE: [f32; 2] = [0.0, (PREVIEW_TOP + PREVIEW_BOTTOM) * 0.5];

/// World envelope for the native fighter and both ends of every recorded pill.
#[derive(Clone, Copy)]
pub(crate) struct PreviewBounds {
    low: [f32; 3],
    high: [f32; 3],
}

impl PreviewBounds {
    pub(crate) fn new(root: [f32; 3]) -> Self {
        Self { low: root, high: root }
    }

    pub(crate) fn include_capsule(&mut self, a: [f32; 3], b: [f32; 3], radius: f32) {
        for axis in 0..3 {
            self.low[axis] = self.low[axis].min(a[axis].min(b[axis]) - radius);
            self.high[axis] = self.high[axis].max(a[axis].max(b[axis]) + radius);
        }
    }

    fn projected(
        &self,
        shift: [f32; 3],
        project: &impl Fn([f32; 3]) -> Option<[f32; 2]>,
    ) -> Option<[[f32; 2]; 2]> {
        let mut low = [f32::INFINITY; 2];
        let mut high = [f32::NEG_INFINITY; 2];
        for corner in 0..8 {
            let world = core::array::from_fn(|i| {
                (if corner & (1 << i) == 0 { self.low[i] } else { self.high[i] }) - shift[i]
            });
            let point = project(world)?;
            if !point.iter().all(|value| value.is_finite()) { return None; }
            for axis in 0..2 {
                low[axis] = low[axis].min(point[axis]);
                high[axis] = high[axis].max(point[axis]);
            }
        }
        Some([low, high])
    }

    #[cfg(all(target_os = "switch", feature = "diag"))]
    pub(crate) fn projected_now(
        &self,
        project: &impl Fn([f32; 3]) -> Option<[f32; 2]>,
    ) -> Option<[[f32; 2]; 2]> {
        self.projected([0.0; 3], project)
    }

    /// Frame the whole envelope with the live Fixed projection. Keep its depth
    /// once well sized. For a small pose, use half the usable width or height
    /// so the fighter and nearby volumes can be read without filling the HUD.
    pub(crate) fn camera_shift(
        &self,
        [current_z, fixed_z]: [f32; 2],
        project: impl Fn([f32; 3]) -> Option<[f32; 2]>,
    ) -> Option<([f32; 3], bool)> {
        const USEFUL_FILL: f32 = 0.40;
        const TARGET_FILL: f32 = 0.52;
        let base = self.pan(0.0, &project);
        let fits = base.is_some_and(|(_, overflow, _)| overflow <= 0.0);
        let fill = base.map_or(0.0, |(_, _, fill)| fill);
        let answer = |(shift, overflow, _): ([f32; 3], f32, f32)| (shift, overflow <= 0.0);
        if fits && fill >= USEFUL_FILL { return base.map(answer); }

        // Native Training Fixed can start thousands of units from the stage.
        // Derive the search interval from its depth, keeping the near endpoint
        // on the camera side of every projected corner.
        let side = (fixed_z - self.low[2].midpoint(self.high[2])).signum();
        let edge = if side > 0.0 { self.high[2] } else { self.low[2] };
        let distance = (fixed_z - edge) * side;
        if !current_z.is_finite() || !distance.is_finite() || distance <= 0.0 {
            return base.map(answer);
        }
        let endpoint = if fits {
            edge + side * (distance * 0.04).max(4.0).min(distance)
        } else {
            fixed_z + side * distance.max(MAX_CAMERA_SHIFT)
        };
        let depth_limit = endpoint - current_z;
        if depth_limit * side * (if fits { -1.0 } else { 1.0 }) <= 0.0 {
            return base.map(answer);
        }

        let mut best = base;
        let (mut lower, mut upper) = (0.0, 1.0);
        for probe in 0..9 {
            let fraction = if probe == 0 { upper } else { f32::midpoint(lower, upper) };
            let Some(candidate) = self.pan(fraction * depth_limit, &project) else {
                upper = fraction;
                continue;
            };
            let (_, overflow, extent) = candidate;
            if fits {
                // Keep a real magnification, preferring the closest fit to
                // the target fill. Reject clipping even at the near limit.
                if overflow <= 0.0 && extent > fill + 0.02
                    && best.is_none_or(|(_, _, size)| (extent - TARGET_FILL).abs() < (size - TARGET_FILL).abs())
                {
                    best = Some(candidate);
                }
                if overflow > 0.0 || extent >= TARGET_FILL {
                    upper = fraction;
                } else {
                    lower = fraction;
                }
            } else if overflow <= 0.0 {
                best = Some(candidate);
                upper = fraction;
            } else {
                if best.is_none_or(|(_, previous, _)| overflow < previous - 1.0) {
                    best = Some(candidate);
                }
                lower = fraction;
            }
        }
        // The Training stage can project equal x/y identically for every
        // sampled world z. Changing the native Fixed camera distance still
        // changes its view. Use the rendered extent and remeasure after settle.
        if let Some((mut shift, overflow, size)) = base {
            if best.is_some_and(|(delta, _, _)| delta[2] == 0.0)
                && size > 0.0 && (fits || (current_z - fixed_z) * side < 0.0)
            {
                let distance_now = (current_z - edge) * side;
                let target = (distance_now * size / TARGET_FILL).clamp(4.0, distance.max(4.0));
                shift[2] = edge + target * side - current_z;
                return Some((shift, overflow <= 0.0));
            }
        }
        best.map(answer)
    }

    fn pan(
        &self,
        depth: f32,
        project: &impl Fn([f32; 3]) -> Option<[f32; 2]>,
    ) -> Option<([f32; 3], f32, f32)> {
        let mut shift = [0.0, 0.0, depth];
        for _ in 0..2 {
            let [low, high] = self.projected(shift, project)?;
            let [tx, ty] = core::array::from_fn(|i| low[i].midpoint(high[i]) - PREVIEW_CENTRE[i]);
            let [x, y, z] = core::array::from_fn(|i| self.low[i].midpoint(self.high[i]) - shift[i]);
            let [ox, oy] = project([x, y, z])?;
            let [px, py] = project([x + 1.0, y, z])?;
            let [qx, qy] = project([x, y + 1.0, z])?;
            let [ax, ay, bx, by] = [px - ox, py - oy, qx - ox, qy - oy];
            let determinant = ax * by - ay * bx;
            // Retain only samples in camera space with positive screen axes.
            if !determinant.is_finite() || determinant <= 0.0001 || ax <= 0.0 || by <= 0.0 { return None; }
            if tx.abs().max(ty.abs()) < 16.0
                && low[0] >= -PREVIEW_SIDE && high[0] <= PREVIEW_SIDE
                && low[1] >= PREVIEW_BOTTOM && high[1] <= PREVIEW_TOP
            { break; }
            shift[0] = (shift[0] + (tx * by - ty * bx) / determinant).clamp(-MAX_CAMERA_SHIFT, MAX_CAMERA_SHIFT);
            shift[1] = (shift[1] + (ax * ty - ay * tx) / determinant).clamp(-MAX_CAMERA_SHIFT, MAX_CAMERA_SHIFT);
        }
        let [low, high] = self.projected(shift, project)?;
        let overflow = (-PREVIEW_SIDE - low[0]).max(high[0] - PREVIEW_SIDE)
            .max(PREVIEW_BOTTOM - low[1]).max(high[1] - PREVIEW_TOP);
        let fill = ((high[0] - low[0]) / (2.0 * PREVIEW_SIDE))
            .max((high[1] - low[1]) / (PREVIEW_TOP - PREVIEW_BOTTOM));
        Some((shift, overflow, fill))
    }
}

impl TraceTake {
    /// Reserve everything before the game takes ownership of the Record chord.
    pub(crate) fn new(frames: usize, hits: usize) -> Option<Self> {
        if hits > usize::from(u16::MAX) - 8 { return None; }
        let mut take = Self { frames: Vec::new(), hits: Vec::new(), anchor: None, slot_collisions: 0 };
        take.frames.try_reserve_exact(frames).ok()?;
        take.hits.try_reserve_exact(hits).ok()?;
        Some(take)
    }

    pub(crate) fn len(&self) -> usize { self.frames.len() }
    pub(crate) fn anchor(&self) -> Option<TracePose> { self.anchor }
    pub(crate) fn pose(&self, at: usize) -> Option<TracePose> { self.frames.get(at)?.pose }

    pub(crate) fn mark_special(&mut self, special: Option<super::egg_names::Special>) {
        if let Some(frame) = self.frames.last_mut() {
            frame.special = special.map_or(0, |s| ((u64::from(s.slot) + 1) << 56) |
                s.fighter.map_or(0, |(hash, variant)| hash | ((u64::from(variant) + 1) << 40)));
        }
    }
    pub(crate) fn special(&self, at: usize, raw: TraceKey) -> Option<super::egg_names::Special> {
        let frame = self.frames.get(at)?;
        let pose = frame.pose?;
        let motion = u64::from(pose.motion[0]) | (u64::from(pose.motion[1] & 255) << 32);
        let slot = ((frame.special >> 56) as u8).checked_sub(1)?;
        let variant = ((frame.special >> 40) as u8).checked_sub(1);
        (raw.kind == pose.kind && raw.motion == motion && self.frame_hits(at).iter().any(|h| h.body && h.raw == raw))
            .then_some(super::egg_names::Special { slot, fighter: variant.map(|v| (frame.special & 0xff_ffff_ffff, v)) })
    }

    fn first_hit(&self, at: usize) -> usize {
        at.checked_sub(1).map_or(0, |prev| usize::from(self.frames[prev].end))
    }

    pub(crate) fn activity(&self, at: usize) -> Option<bool> {
        let frame = self.frames.get(at)?;
        frame.pose.map(|_| usize::from(frame.end) > self.first_hit(at))
    }

    fn frame_hits(&self, at: usize) -> &[Observation] {
        let Some(frame) = self.frames.get(at) else { return &[] };
        &self.hits[self.first_hit(at)..usize::from(frame.end)]
    }

    pub(crate) fn slot_collision(&self, slot: u8) -> bool {
        slot < 8 && self.slot_collisions & (1 << slot) != 0
    }

    pub(crate) fn hitboxes(&self, at: usize) -> Hitboxes<'_> {
        Hitboxes(self.frame_hits(at).iter())
    }

    /// Group sampled shapes by the write they select, keeping their recorded geometry in order.
    pub(crate) fn finish(&mut self) -> bool {
        let mut order = Vec::new();
        if order.try_reserve_exact(self.hits.len()).is_err() { return false; }
        order.extend(0..self.hits.len() as u16);
        order.sort_unstable_by_key(|&i| (self.hits[usize::from(i)].raw.selection(), i));
        let mut previous = None;
        let mut first = 0;
        for index in order {
            let hit = &mut self.hits[usize::from(index)];
            let key = hit.raw.selection();
            if previous != Some(key) {
                previous = Some(key);
                first = index;
            }
            hit.id = first;
        }

        // First occurrence owns the display ID. Body slots have eight reserved
        // IDs, so projectiles cannot take their numbers before the body uses them.
        let mut native_used = 0u8;
        let mut slots_seen = 0u8;
        let mut next = 8;
        for index in 0..self.hits.len() {
            let first = usize::from(self.hits[index].id);
            let id = if index == first {
                let hit = &self.hits[index];
                let slot = hit.raw.slot;
                if slot < 8 {
                    let bit = 1 << slot;
                    self.slot_collisions |= slots_seen & bit;
                    slots_seen |= bit;
                }
                if hit.body && slot < 8 && native_used & (1 << slot) == 0 {
                    native_used |= 1 << slot;
                    u16::from(slot)
                } else {
                    next += 1;
                    next - 1
                }
            } else { self.hits[first].id };
            self.hits[index].id = id;
        }
        true
    }

    /// Full storage ends the take on the last complete frame.
    pub(crate) fn push(&mut self, pose: Option<TracePose>, body: u32, z: f32, hits: &[TraceHit]) -> bool {
        if self.frames.len() == self.frames.capacity() { return false; }
        if let Some(frame) = pose {
            if hits.len() > self.hits.capacity() - self.hits.len() { return false; }
            let offset = [-frame.at[0], -frame.at[1], -z];
            for hit in hits {
                self.hits.push(Observation { raw: hit.key, pill: translate(hit.pill, offset), id: 0, body: hit.object == body });
            }
            self.anchor.get_or_insert(frame);
        }
        self.frames.push(Frame { pose, end: self.hits.len() as u16, special: 0 });
        true
    }

}

#[derive(Default)]
pub(crate) struct TraceCursor {
    pub(crate) frame: usize,
    pub(crate) focus: Option<u16>,
}

impl TraceCursor {
    pub(crate) fn seek(&mut self, take: &TraceTake, delta: i32) {
        self.frame = self.frame.saturating_add_signed(delta as isize).min(take.len().saturating_sub(1));
        let mut first = None;
        for hit in take.frame_hits(self.frame) {
            if self.focus == Some(hit.id) { return; }
            first = Some(first.map_or(hit.id, |id: u16| id.min(hit.id)));
        }
        self.focus = first;
    }

    pub(crate) fn browse(&mut self, take: &TraceTake, direction: i32) {
        let Some(current) = self.focus else { return };
        // Reversing the order means both directions can pick a minimum.
        let orient = |id: u16| if direction < 0 { !id } else { id };
        let here = orient(current);
        let mut first = u16::MAX;
        let mut next = None;
        for hit in take.frame_hits(self.frame) {
            let id = orient(hit.id);
            first = first.min(id);
            if id > here { next = Some(next.map_or(id, |prior: u16| prior.min(id))); }
        }
        self.focus = Some(orient(next.unwrap_or(first)));
    }

    pub(crate) fn focused_keys(&self, take: &TraceTake) -> Option<(TraceKey, TraceKey)> {
        let focus = self.focus?;
        let hit = take.frame_hits(self.frame).iter().find(|hit| hit.id == focus)?;
        Some((hit.raw, hit.raw.selection()))
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct ReviewSelection {
    selected: Option<core::num::NonZeroUsize>,
    clear_armed: bool,
}

impl ReviewSelection {
    pub(crate) fn editing(&self) -> bool { self.selected.is_some() }

    pub(crate) fn index(&self, len: usize) -> Option<usize> {
        if len == 0 { return None; }
        self.selected.map(|index| (index.get() - 1).min(len - 1))
    }

    pub(crate) fn browse(&mut self, entries: &[super::btt::CourseSelection], direction: i32) {
        self.interrupt_clear();
        let len = entries.len();
        if len == 0 {
            self.selected = None;
            return;
        }
        let forward = direction > 0;
        let next = self.index(len).map_or_else(
            || if forward { 0 } else { len - 1 },
            |index| super::menu::stepped(index, len, forward),
        );
        self.selected = core::num::NonZeroUsize::new(next + 1);
    }

    pub(crate) fn focused(&self, entries: &[super::btt::CourseSelection]) -> Option<super::btt::CourseSelection> {
        self.index(entries.len()).map(|index| entries[index])
    }

    pub(crate) fn remove(&mut self, entries: &[super::btt::CourseSelection]) -> Option<TraceKey> {
        self.interrupt_clear();
        self.focused(entries).map(|entry| entry.key)
    }

    pub(crate) fn frame_focus(&mut self) {
        self.selected = None;
        self.interrupt_clear();
    }

    pub(crate) fn clear_armed(&self) -> bool { self.clear_armed }

    pub(crate) fn interrupt_clear(&mut self) { self.clear_armed = false; }

    pub(crate) fn clear(&mut self, entries: &[super::btt::CourseSelection]) -> bool {
        let confirm = self.clear_armed && !entries.is_empty();
        self.clear_armed = !entries.is_empty() && !confirm;
        confirm
    }
}

#[cfg(test)]
#[path = "target_trace_tests.rs"]
mod tests;
