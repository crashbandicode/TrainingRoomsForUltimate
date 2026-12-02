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
    end: u16,
}

struct Observation {
    raw: TraceKey,
    pill: Hit,
    object: u32,
    execution: u32,
    id: u16,
    uses_frame: bool,
    body: bool,
}

impl Observation {
    fn selection(&self) -> TraceKey {
        if self.uses_frame { self.raw } else { self.raw.without_write_frame() }
    }
    fn source(&self) -> (u32, u32) {
        (self.object, self.execution)
    }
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

    /// Approximate a translation of the native Fixed camera using its current
    /// projection. Keep the original depth if panning alone fits the image.
    /// Test both depth directions: either may be away from the stage.
    pub(crate) fn camera_shift(
        &self,
        project: impl Fn([f32; 3]) -> Option<[f32; 2]>,
    ) -> Option<([f32; 3], bool)> {
        let mut best = None;
        for depth in [0.0, 8.0, -8.0, 24.0, -24.0, 48.0, -48.0, 96.0, -96.0, 192.0, -192.0, MAX_CAMERA_SHIFT, -MAX_CAMERA_SHIFT] {
            let Some((shift, overflow)) = self.pan(depth, &project) else { continue };
            if overflow <= 0.0 { return Some((shift, true)); }
            // Ignore changes smaller than a canvas unit when only a partial fit exists.
            if best.is_none_or(|(_, previous)| overflow < previous - 1.0) {
                best = Some((shift, overflow));
            }
        }
        best.map(|(shift, _)| (shift, false))
    }

    fn pan(
        &self,
        depth: f32,
        project: &impl Fn([f32; 3]) -> Option<[f32; 2]>,
    ) -> Option<([f32; 3], f32)> {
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
            if tx.abs().max(ty.abs()) < 1.0 { break; }
            shift[0] = (shift[0] + (tx * by - ty * bx) / determinant).clamp(-MAX_CAMERA_SHIFT, MAX_CAMERA_SHIFT);
            shift[1] = (shift[1] + (ax * ty - ay * tx) / determinant).clamp(-MAX_CAMERA_SHIFT, MAX_CAMERA_SHIFT);
        }
        let [low, high] = self.projected(shift, project)?;
        let overflow = (-PREVIEW_SIDE - low[0]).max(high[0] - PREVIEW_SIDE)
            .max(PREVIEW_BOTTOM - low[1]).max(high[1] - PREVIEW_TOP);
        Some((shift, overflow))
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

    /// On the worker, test whether identical literals appeared at separate
    /// write frames within one execution, then number the resulting rules.
    pub(crate) fn finish(&mut self) -> bool {
        let mut order = Vec::new();
        if order.try_reserve_exact(self.hits.len()).is_err() { return false; }
        order.extend(0..self.hits.len() as u16);
        self.order(&mut order, false);
        let mut rest = order.as_mut_slice();
        while let Some(&first) = rest.first() {
            let literals = self.hits[usize::from(first)].raw.without_write_frame();
            let mut n = 1;
            let mut qualified = false;
            while n < rest.len() {
                let hit = &self.hits[usize::from(rest[n])];
                if hit.raw.without_write_frame() != literals { break; }
                let prior = &self.hits[usize::from(rest[n - 1])];
                qualified |= hit.source() == prior.source() && hit.raw.line != prior.raw.line;
                n += 1;
            }
            let (family, after) = rest.split_at_mut(n);
            rest = after;
            if qualified { self.order(family, true); }
            let mut begin = 0;
            while begin < family.len() {
                let line = self.hits[usize::from(family[begin])].raw.line;
                let end = if qualified {
                    begin + family[begin..].iter().take_while(|&&index| self.hits[usize::from(index)].raw.line == line).count()
                } else { family.len() };
                let first = family[begin..end].iter().copied().min().unwrap();
                for &index in &family[begin..end] {
                    let hit = &mut self.hits[usize::from(index)];
                    hit.id = first;
                    hit.uses_frame = qualified;
                }
                begin = end;
            }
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

    /// Sort only the indices, keeping the geometry in recorded order.
    #[inline(never)]
    fn order(&self, indices: &mut [u16], by_stamp: bool) {
        indices.sort_unstable_by(|&a, &b| {
            let left = &self.hits[usize::from(a)];
            let right = &self.hits[usize::from(b)];
            if by_stamp { return left.raw.line.cmp(&right.raw.line); }
            let key = |hit: &Observation| {
                let raw = hit.raw;
                (raw.kind, raw.motion, raw.slot, raw.part, raw.without_write_frame().line, hit.source(), raw.line)
            };
            key(left).cmp(&key(right))
        });
    }

    /// Full storage ends the take on the last complete frame.
    pub(crate) fn push(&mut self, pose: Option<TracePose>, body: u32, z: f32, hits: &[TraceHit]) -> bool {
        if self.frames.len() == self.frames.capacity() { return false; }
        if let Some(frame) = pose {
            if hits.len() > self.hits.capacity() - self.hits.len() { return false; }
            let offset = [-frame.at[0], -frame.at[1], -z];
            for hit in hits {
                self.hits.push(Observation { raw: hit.key, pill: translate(hit.pill, offset), object: hit.object,
                    execution: hit.execution, id: 0, uses_frame: false, body: hit.object == body });
            }
            self.anchor.get_or_insert(frame);
        }
        self.frames.push(Frame { pose, end: self.hits.len() as u16 });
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
        Some((hit.raw, hit.selection()))
    }
}

#[cfg(test)]
#[path = "target_trace_tests.rs"]
mod tests;
