//! Fixed-subunit sampling and bounded trace geometry for target paths.

use super::{SavedPath, MAX};

const SUBUNITS: i32 = 1024;
pub(crate) const MAX_PATH_VERTICES: usize = 24;
pub(crate) const MAX_MOVING_PATHS: usize = 6;
const MAX_VIA: usize = MAX_PATH_VERTICES - 1;
const NO_PATH: u8 = u8::MAX;

/// A placement-owned snapshot of one route. A zero length removes the path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PathEdit {
    pub(crate) slot: u8,
    pub(crate) anchor: [f32; 2],
    pub(crate) via: [[i32; 2]; MAX_VIA],
    pub(crate) len: u8,
    pub(crate) speed: u32,
    pub(crate) back_and_forth: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SegmentCheck {
    Clear,
    Clipped([f32; 2]),
    Pending,
    Unread,
}

impl SegmentCheck {
    pub(crate) fn clip(self, to: [f32; 2]) -> Option<[f32; 2]> {
        match self {
            Self::Clear => Some(to),
            Self::Clipped(point) => Some(point),
            Self::Pending | Self::Unread => None,
        }
    }

    pub(crate) fn is_clear(self) -> bool {
        self == Self::Clear
    }
}

#[cfg(any(test, feature = "diag"))]
pub(super) const SPIKE_PATH: [[i32; 2]; 2] = [[0, 0], [32 * SUBUNITS, 0]];
#[cfg(any(test, feature = "diag"))]
pub(super) const SPIKE_SPEED: u32 = SUBUNITS as u32 / 2;
#[cfg(any(test, feature = "diag"))]
pub(super) const SPIKE_SLOT: usize = 0;

#[derive(Clone, Copy)]
pub(super) struct MotionPath<const N: usize> {
    knots: [[i32; 2]; N],
    distance_at: [u32; N],
    speed: u32,
    len: u8,
    back_and_forth: bool,
}

impl<const N: usize> MotionPath<N> {
    const EMPTY: Self = Self {
        knots: [[0; 2]; N],
        distance_at: [0; N],
        speed: 0,
        len: 0,
        back_and_forth: false,
    };

    fn length(&self) -> u32 {
        self.distance_at
            .get(usize::from(self.len).wrapping_sub(1))
            .copied()
            .unwrap_or(0)
    }

    fn distance(&self, tick: u32) -> u32 {
        let length = u64::from(self.length());
        let travel = u64::from(tick) * u64::from(self.speed);
        if self.back_and_forth && length > 0 {
            (length - length.abs_diff(travel % (2 * length))) as u32
        } else {
            travel.min(length) as u32
        }
    }

    fn span_at(&self, distance: u32) -> (usize, usize, u32, u32) {
        let len = usize::from(self.len);
        let end = self.distance_at[..len].partition_point(|&at| at <= distance);
        if end == len {
            return (len - 1, len - 1, 0, 1);
        }
        // The upper bound skips zero spans, including duplicates at a bend.
        let from = self.distance_at[end - 1];
        (end - 1, end, distance - from, self.distance_at[end] - from)
    }

    #[cfg(any(test, feature = "diag"))]
    pub(super) fn new(offsets: [[i32; 2]; N], speed: u32) -> Self {
        let mut path = Self { knots: offsets, len: N as u8, speed, back_and_forth: true, ..Self::EMPTY };
        if let Some((&start, via)) = offsets.split_first() {
            measure(start, via.iter().copied().map(Some), |i, at| path.distance_at[i] = at)
                .expect("bounded diagnostic path");
        }
        path
    }

    #[cfg(any(test, feature = "diag"))]
    fn offset(&self, tick: u32) -> [i32; 2] {
        if self.len == 0 {
            return [0; 2];
        }
        let (from, to, progress, span) = self.span_at(self.distance(tick));
        core::array::from_fn(|axis| {
            let a = i64::from(self.knots[from][axis]);
            let delta = i64::from(self.knots[to][axis]) - a;
            let step = (delta.unsigned_abs() * u64::from(progress) / u64::from(span)) as i64;
            (a + step * delta.signum()) as i32
        })
    }

    #[cfg(any(test, feature = "diag"))]
    pub(super) fn position(&self, anchor: [f32; 2], tick: u32) -> [f32; 2] {
        let offset = self.offset(tick);
        core::array::from_fn(|axis| {
            if offset[axis] == 0 {
                anchor[axis]
            } else {
                anchor[axis] + world(offset[axis])
            }
        })
    }
}

impl MotionPath<MAX_PATH_VERTICES> {
    fn authored_position_at(&self, anchor: [f32; 2], distance: u32) -> [f32; 2] {
        if distance == 0 {
            return anchor;
        }
        let (from, to, progress, span) = self.span_at(distance);
        let start = if from == 0 {
            anchor
        } else {
            tenth_world(self.knots[from])
        };
        if progress == 0 {
            return start;
        }
        // The arc length is fixed-point. Interpolate on the authored segment
        // so a knot clipped to a solid boundary stays on that boundary.
        let end = tenth_world(self.knots[to]);
        let fraction = f64::from(progress) / f64::from(span);
        core::array::from_fn(|axis| {
            let a = f64::from(start[axis]);
            (a + (f64::from(end[axis]) - a) * fraction) as f32
        })
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(super) fn visit_dots(&self, anchor: [f32; 2], budget: u32, mut visit: impl FnMut([f32; 2])) {
        let length = self.length();
        if length == 0 {
            visit(anchor);
            return;
        }
        let intervals = length.div_ceil(4 * SUBUNITS as u32).min(budget - 1);
        for i in 0..=intervals {
            let distance = u64::from(i) * u64::from(length) / u64::from(intervals);
            visit(self.authored_position_at(anchor, distance as u32));
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct CompiledPaths {
    paths: [MotionPath<MAX_PATH_VERTICES>; MAX_MOVING_PATHS],
    by_slot: [u8; MAX],
    signatures: [u64; MAX_MOVING_PATHS],
}

// A placement keeps the original slots in an immutable rule handle. The
// rank of a retained bit is its current target number. Newly added targets
// beyond the mapped slots stay static until the next authored path revision.
pub(super) fn live_path_slot(slots: u32, source: usize) -> Option<usize> {
    let bit = 1 << source;
    (slots & bit != 0).then_some((slots & (bit - 1)).count_ones() as usize)
}

pub(super) fn source_path_slot(mut slots: u32, live: usize) -> Option<usize> {
    if live < slots.trailing_ones() as usize { return Some(live); }
    if live >= slots.count_ones() as usize { return None; }
    for _ in 0..live { slots &= slots - 1; }
    Some(slots.trailing_zeros() as usize)
}

impl CompiledPaths {
    pub(crate) const EMPTY: Self = Self {
        paths: [MotionPath::EMPTY; MAX_MOVING_PATHS],
        by_slot: [NO_PATH; MAX],
        signatures: [0; MAX_MOVING_PATHS],
    };

    #[cfg(test)]
    pub(crate) fn compile(anchors: &[[f32; 2]], paths: &[SavedPath]) -> Option<Self> {
        let mut result = Self::EMPTY;
        result.compile_into_empty(anchors, paths)?;
        Some(result)
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(super) fn compile_into_empty(&mut self, anchors: &[[f32; 2]], paths: &[SavedPath]) -> Option<()> {
        inspect_paths(anchors, paths, |i, slot, anchor, path, distance_at| {
            let route = &mut self.paths[i];
            let len = path.via.len() + 1;
            route.knots[1..len].copy_from_slice(&path.via);
            route.len = len as u8;
            route.speed = path.speed;
            route.back_and_forth = path.back_and_forth;
            route.distance_at = distance_at;
            self.by_slot[slot] = i as u8;
            self.signatures[i] = route_signature(anchor, slot, &path.via, path.speed, path.back_and_forth);
        })
    }

    pub(crate) fn validate(anchors: &[[f32; 2]], paths: &[SavedPath]) -> bool {
        inspect_paths(anchors, paths, |_, _, _, _, _| {}).is_some()
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(super) fn retain_slots(&mut self, allowed_slots: u32) {
        for (slot, index) in self.by_slot.iter_mut().enumerate() {
            if allowed_slots & (1 << slot) == 0 {
                *index = NO_PATH;
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn contains(&self, slot: usize) -> bool {
        self.by_slot.get(slot).is_some_and(|&i| i != NO_PATH)
    }

    pub(crate) fn index(&self, slot: usize) -> Option<usize> {
        self.by_slot.get(slot).filter(|&&i| i != NO_PATH).map(|&i| usize::from(i))
    }

    /// Authored span for bounded stage validation, with the original anchor.
    #[cfg(any(test, target_os = "switch"))]
    pub(crate) fn segment(&self, slot: usize, anchor: [f32; 2], span: usize) -> Option<[[f32; 2]; 2]> {
        let path = &self.paths[self.index(slot)?];
        (span + 1 < usize::from(path.len)).then(|| {
            let from = if span == 0 { anchor } else { tenth_world(path.knots[span]) };
            [from, tenth_world(path.knots[span + 1])]
        })
    }

    pub(crate) fn path_edit(&self, slot: usize, anchor: [f32; 2]) -> Option<PathEdit> {
        let path = &self.paths[self.index(slot)?];
        let mut via = [[0; 2]; MAX_VIA];
        let len = usize::from(path.len) - 1;
        via[..len].copy_from_slice(&path.knots[1..=len]);
        Some(PathEdit { slot: slot as u8, anchor, via, len: len as u8, speed: path.speed,
            back_and_forth: path.back_and_forth })
    }

    /// One sample per moving slot for the whole keeper interval.
    pub(crate) fn sample(&self, anchors: &[[f32; 2]], allowed: u32, tick: u32) -> [[f32; 2]; MAX_MOVING_PATHS] {
        let mut poses = [[0.0; 2]; MAX_MOVING_PATHS];
        for (source, &index) in self.by_slot.iter().enumerate() {
            if index == NO_PATH { continue; }
            if let Some(&anchor) = live_path_slot(allowed, source).and_then(|slot| anchors.get(slot)) {
                let index = usize::from(index);
                let path = &self.paths[index];
                poses[index] = path.authored_position_at(anchor, path.distance(tick));
            }
        }
        poses
    }

    #[cfg(test)]
    pub(super) fn position(&self, slot: usize, anchor: [f32; 2], tick: u32) -> [f32; 2] {
        self.route(slot).map_or(anchor, |path| path.authored_position_at(anchor, path.distance(tick)))
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(super) fn route(&self, slot: usize) -> Option<&MotionPath<MAX_PATH_VERTICES>> {
        self.index(slot).map(|index| &self.paths[index])
    }

    pub(crate) fn signature(&self, allowed_slots: u32) -> u64 {
        let mut routes = self
            .by_slot
            .iter()
            .copied()
            .enumerate()
            .filter(|&(slot, path)| allowed_slots & (1 << slot) != 0 && path != NO_PATH)
            .map(|(_, path)| self.signatures[usize::from(path)]);
        fold_signatures(&mut routes)
    }

    pub(super) fn placement_signature(&self, anchors: &[[f32; 2]], allowed: u32) -> u64 {
        if allowed == u32::MAX { return self.signature(allowed); }
        let mut routes = self.by_slot.iter().copied().enumerate().filter_map(|(source, index)| {
            if index == NO_PATH { return None; }
            let slot = live_path_slot(allowed, source)?;
            let anchor = *anchors.get(slot)?;
            let index = usize::from(index);
            if slot == source { return Some(self.signatures[index]); }
            let path = &self.paths[index];
            Some(route_signature(anchor, slot, &path.knots[1..usize::from(path.len)], path.speed, path.back_and_forth))
        });
        fold_signatures(&mut routes)
    }
}

fn fold_signatures(routes: &mut impl Iterator<Item = u64>) -> u64 {
    let Some(first) = routes.next() else { return 0 };
    routes.fold(first, hash_word).max(1)
}

fn inspect_paths(
    anchors: &[[f32; 2]],
    paths: &[SavedPath],
    mut visit: impl FnMut(usize, usize, [f32; 2], &SavedPath, [u32; MAX_PATH_VERTICES]),
) -> Option<()> {
    if paths.len() > MAX_MOVING_PATHS {
        return None;
    }
    let mut seen = 0u32;
    for (i, path) in paths.iter().enumerate() {
        let slot = usize::from(path.slot);
        let anchor = *anchors.get(slot)?;
        if slot >= MAX
            || seen & (1 << slot) != 0
            || !(1..=MAX_VIA).contains(&path.via.len())
            || !matches!(path.speed, 512 | 1024 | 2048)
        {
            return None;
        }
        seen |= 1 << slot;
        let mut distance_at = [0; MAX_PATH_VERTICES];
        let start = [fixed_anchor(anchor[0])?, fixed_anchor(anchor[1])?];
        let points = path.via.iter().map(|&[x, y]| Some([fixed_tenth(x)?, fixed_tenth(y)?]));
        if measure(start, points, |i, at| distance_at[i] = at)? == 0 { return None; }
        visit(i, slot, anchor, path, distance_at);
    }
    Some(())
}

fn measure(
    mut previous: [i32; 2],
    points: impl Iterator<Item = Option<[i32; 2]>>,
    mut visit: impl FnMut(usize, u32),
) -> Option<u32> {
    let mut total = 0u32;
    for (i, point) in points.enumerate() {
        let next = point?;
        let dx = u64::from(next[0].abs_diff(previous[0]));
        let dy = u64::from(next[1].abs_diff(previous[1]));
        // A sum above u64::MAX already has a root above u32::MAX.
        let length = (dx * dx).checked_add(dy * dy)?.isqrt() as u32;
        total = total.checked_add(length)?;
        visit(i + 1, total);
        previous = next;
    }
    Some(total)
}

fn route_signature(anchor: [f32; 2], slot: usize, via: &[[i32; 2]], speed: u32, back_and_forth: bool) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325;
    for word in [
        slot as u32,
        anchor[0].to_bits(),
        anchor[1].to_bits(),
        via.len() as u32,
        speed,
        u32::from(back_and_forth),
    ] {
        hash = hash_word(hash, u64::from(word));
    }
    for &point in via {
        for coord in point {
            hash = hash_word(hash, u64::from(coord as u32));
        }
    }
    hash
}

fn hash_word(hash: u64, word: u64) -> u64 {
    word.to_le_bytes().into_iter().fold(hash, |h, byte| {
        (h ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)
    })
}

fn rounded_i32(value: f64) -> Option<i32> {
    let value = value.round();
    (f64::from(i32::MIN)..=f64::from(i32::MAX))
        .contains(&value)
        .then_some(value as i32)
}

fn fixed_anchor(value: f32) -> Option<i32> {
    rounded_i32(f64::from(value) * f64::from(SUBUNITS))
}

fn fixed_tenth(value: i32) -> Option<i32> {
    let scaled = i64::from(value) * i64::from(SUBUNITS);
    i32::try_from((scaled + 5 * scaled.signum()) / 10).ok()
}

#[cfg(any(test, feature = "diag"))]
fn world(value: i32) -> f32 {
    value as f32 / SUBUNITS as f32
}

/// A draft stores only the accepted follow-up vertices; vertex zero is the original anchor.
pub struct PathDraft {
    anchor: [f32; 2],
    via: [[i32; 2]; MAX_VIA],
    len: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftSample {
    Unchanged,
    Accepted,
    Full,
    Blocked,
}

impl PathDraft {
    pub fn new(anchor: [f32; 2]) -> Self {
        Self {
            anchor,
            via: [[0; 2]; MAX_VIA],
            len: 0,
        }
    }

    pub fn via(&self) -> &[[i32; 2]] {
        &self.via[..self.len]
    }

    /// The draft has no published route yet. Bound its measure to its accepted vertices.
    #[cfg(any(test, target_os = "switch"))]
    pub(super) fn render_path(&self) -> Option<MotionPath<MAX_PATH_VERTICES>> {
        let len = self.len + 1;
        let mut route = MotionPath { len: len as u8, ..MotionPath::EMPTY };
        route.knots[1..len].copy_from_slice(self.via());
        let start = [fixed_anchor(self.anchor[0])?, fixed_anchor(self.anchor[1])?];
        let points = self.via().iter().map(|&[x, y]| Some([fixed_tenth(x)?, fixed_tenth(y)?]));
        measure(start, points, |i, at| route.distance_at[i] = at)?;
        Some(route)
    }

    pub fn sample(
        &mut self,
        cursor: [f32; 2],
        clip: impl FnOnce([f32; 2], [f32; 2]) -> Option<[f32; 2]>,
        mut segment_clear: impl FnMut([f32; 2], [f32; 2]) -> bool,
    ) -> DraftSample {
        if self.len == MAX_VIA {
            return DraftSample::Full;
        }
        if !cursor.into_iter().chain(self.anchor).all(f32::is_finite) {
            return DraftSample::Blocked;
        }
        let last = self.vertex(self.len);
        let Some(clipped) = clip(last, cursor) else {
            return DraftSample::Blocked;
        };
        if clipped == last {
            return DraftSample::Unchanged;
        }
        let [Some(x), Some(y)] = clipped.map(|value| rounded_i32(f64::from(value) * 10.0)) else {
            return DraftSample::Blocked;
        };
        if fixed_tenth(x).is_none() || fixed_tenth(y).is_none() {
            return DraftSample::Blocked;
        }
        let next = [x, y];
        let point = tenth_world(next);
        if point == last {
            return DraftSample::Unchanged;
        }
        if !segment_clear(last, point) {
            return DraftSample::Blocked;
        }
        if self.len > 0 {
            let previous = self.vertex(self.len - 1);
            if can_extend(previous, last, point) && segment_clear(previous, point) {
                self.via[self.len - 1] = next;
                return DraftSample::Accepted;
            }
        }
        self.via[self.len] = next;
        self.len += 1;
        if self.len == MAX_VIA {
            DraftSample::Full
        } else {
            DraftSample::Accepted
        }
    }

    fn vertex(&self, index: usize) -> [f32; 2] {
        if index == 0 {
            self.anchor
        } else {
            tenth_world(self.via[index - 1])
        }
    }
}

fn tenth_world(point: [i32; 2]) -> [f32; 2] {
    point.map(|axis| (f64::from(axis) / 10.0) as f32)
}

fn can_extend(from: [f32; 2], mid: [f32; 2], to: [f32; 2]) -> bool {
    let [dx, dy] = [
        f64::from(to[0]) - f64::from(from[0]),
        f64::from(to[1]) - f64::from(from[1]),
    ];
    let [mx, my] = [
        f64::from(mid[0]) - f64::from(from[0]),
        f64::from(mid[1]) - f64::from(from[1]),
    ];
    let length_sq = dx * dx + dy * dy;
    let along = dx * mx + dy * my;
    let cross = dx * my - dy * mx;
    length_sq > 0.0 && (0.0..=length_sq).contains(&along) && cross * cross <= 0.25 * length_sq
}

#[cfg(test)]
mod tests {
    lib_unit_tests! {
    use super::*;

    #[test]
    fn path_sampler_reverses_with_exact_carry() {
        let path = MotionPath::new([[0, 0], [10, 0]], 7);
        let expected = [0, 7, 6, 1, 8, 5, 2, 9, 4, 3, 10, 3];
        for (tick, x) in expected.into_iter().enumerate() {
            assert_eq!(path.offset(tick as u32), [x, 0]);
        }
        let fast = MotionPath::new([[0, 0], [10, 0]], u32::MAX);
        assert_eq!(fast.offset(u32::MAX), [5, 0]);
    }

    #[test]
    fn path_sampler_uses_length_across_bends_and_skips_zero_spans() {
        let path = MotionPath::new([[0, 0], [0, 0], [3, 4], [3, 4], [3, 8], [3, 8]], 1);
        assert_eq!(path.offset(0), [0, 0]);
        assert_eq!(path.offset(3), [1, 2]);
        assert_eq!(path.offset(5), [3, 4]);
        assert_eq!(path.offset(7), [3, 6]);
        assert_eq!(path.offset(9), [3, 8]);
        assert_eq!(path.offset(11), [3, 6]);
        assert_eq!(path.offset(18), [0, 0]);
        let zero = MotionPath::new([[0, 0]; 3], u32::MAX);
        assert_eq!(zero.position([1.234, -5.678], u32::MAX), [1.234, -5.678]);
        assert_eq!(MotionPath::new([], 512).position([1.234, -5.678], 1), [1.234, -5.678]);
    }

    fn route(slot: u8, via: &[[i32; 2]], speed: u32, back_and_forth: bool) -> SavedPath {
        SavedPath { slot, via: via.to_vec(), speed, back_and_forth }
    }

    #[test]
    fn draft_dots_include_the_anchor_and_latest_accepted_end() {
        let anchor = [0.0, 0.0];
        let mut draft = PathDraft::new(anchor);
        let mut dots = Vec::new();
        draft.render_path().unwrap().visit_dots(anchor, 6, |point| dots.push(point));
        assert_eq!(dots, [anchor]);

        assert_eq!(draft.sample([12.0, 0.0], |_, to| Some(to), |_, _| true), DraftSample::Accepted);
        assert_eq!(draft.sample([12.0, 8.0], |_, to| Some(to), |_, _| true), DraftSample::Accepted);
        assert_eq!(draft.sample([30.0, 8.0], |_, to| Some(to), |_, _| false), DraftSample::Blocked);
        dots.clear();
        draft.render_path().unwrap().visit_dots(anchor, 6, |point| dots.push(point));
        assert_eq!(dots, [anchor, [4.0, 0.0], [8.0, 0.0], [12.0, 0.0], [12.0, 4.0], [12.0, 8.0]]);
    }

    #[test]
    fn compiled_polyline_carries_across_bends_and_reversal_or_stops() {
        let anchor = [0.0, 0.0];
        let via = [[30, 40], [30, 40], [30, 65]];
        let bounce = CompiledPaths::compile(&[anchor], &[route(0, &via, 2048, true)]).unwrap();
        let stop = CompiledPaths::compile(&[anchor], &[route(0, &via, 2048, false)]).unwrap();
        assert_eq!(bounce.position(0, anchor, 3), [3.0, 5.0]);
        assert_eq!(bounce.position(0, anchor, 4), [3.0, 6.0]);
        assert_eq!(bounce.position(0, anchor, 5), [3.0, 4.0]);
        assert_eq!(stop.position(0, anchor, 4), [3.0, 6.5]);
        assert_eq!(stop.position(0, anchor, u32::MAX), [3.0, 6.5]);
        assert_eq!(bounce.position(0, anchor, 15), anchor);
    }

    #[test]
    fn authored_anchor_and_tangent_endpoint_are_exact() {
        let anchor = [-0.0f32, 1.234567f32];
        let forwards = CompiledPaths::compile(&[anchor], &[route(0, &[[20, 1]], 2048, false)]).unwrap();
        let bounced = CompiledPaths::compile(&[anchor], &[route(0, &[[20, 1]], 2048, true)]).unwrap();
        assert_eq!(forwards.position(0, anchor, 0).map(f32::to_bits), anchor.map(f32::to_bits));
        assert_eq!(bounced.position(0, anchor, 0).map(f32::to_bits), anchor.map(f32::to_bits));
        assert_eq!(forwards.position(0, anchor, 3), [2.0, 0.1]);
        assert_eq!(CompiledPaths::EMPTY.position(0, anchor, u32::MAX).map(f32::to_bits), anchor.map(f32::to_bits));

        let tangent = [0.0, 0.1];
        let path = CompiledPaths::compile(&[tangent], &[route(0, &[[40, 1]], 512, true)]).unwrap();
        for tick in 0..300 {
            assert_eq!(path.position(0, tangent, tick)[1].to_bits(), tangent[1].to_bits());
        }
    }

    #[test]
    fn supported_speeds_and_repeated_compilation_have_identical_samples() {
        let anchor = [0.0, 0.0];
        let points = [[600, 0]];
        for (speed, end) in [(512, 120), (1024, 60), (2048, 30)] {
            let paths = [route(0, &points, speed, true)];
            let a = CompiledPaths::compile(&[anchor], &paths).unwrap();
            let b = CompiledPaths::compile(&[anchor], &paths).unwrap();
            assert_eq!(a.position(0, anchor, end - 1)[0], 60.0 - world(speed as i32));
            assert_eq!(a.position(0, anchor, end), [60.0, 0.0]);
            assert_eq!(a.position(0, anchor, end + 1), a.position(0, anchor, end - 1));
            for tick in [0, 1, end, end + 1, 2 * end, u32::MAX] {
                assert_eq!(a.position(0, anchor, tick).map(f32::to_bits), b.position(0, anchor, tick).map(f32::to_bits));
            }
        }
    }

    #[test]
    fn fast_motion_exposes_only_the_sampled_disc() {
        let anchor = [-3.0, 0.0];
        let path = CompiledPaths::compile(&[anchor], &[route(0, &[[30, 0]], 2048, false)]).unwrap();
        let discs = [0, 1, 2, 3].map(|tick| path.position(0, anchor, tick));
        assert_eq!(discs, [[-3.0, 0.0], [-1.0, 0.0], [1.0, 0.0], [3.0, 0.0]]);
        let overlaps_pill = |x: f32, centre: [f32; 2]| (x - centre[0]).powi(2) + 3.95f32.powi(2) < 4.0f32.powi(2);
        assert_eq!(discs.map(|centre| overlaps_pill(-1.0, centre)), [false, true, false, false]);
        assert_eq!(discs.map(|centre| overlaps_pill(0.0, centre)), [false; 4]);
        assert!(overlaps_pill(0.0, [0.0, 0.0])); // Only a sweep would credit this crossing.
    }

    #[test]
    fn arc_length_accepts_the_largest_span_and_rejects_a_root_of_two_to_the_32() {
        let start = [i32::MIN; 2];
        let distance = |end| measure(start, core::iter::once(Some(end)), |_, _| {});
        assert_eq!(distance([i32::MAX, i32::MIN]), Some(u32::MAX));
        assert_eq!(distance([i32::MAX; 2]), None);
    }

    #[test]
    fn limits_cover_six_sparse_full_routes_and_overflow_is_rejected() {
        let anchors = [[0.0; 2]; MAX];
        let points: [[i32; 2]; MAX_VIA] = core::array::from_fn(|i| [10 * (i + 1) as i32, 0]);
        let paths = [29, 5, 2, 1, 11, 20].map(|slot| route(slot, &points, 1024, false));
        let full = CompiledPaths::compile(&anchors, &paths).unwrap();
        assert!(paths.iter().all(|p| full.contains(p.slot as usize)));
        assert!(!full.contains(28));
        assert!(!full.contains(MAX));
        assert_eq!(full.position(29, anchors[29], 24), [23.0, 0.0]);
        assert!(core::mem::size_of::<CompiledPaths>() <= 2048);
        let mut too_many = paths.to_vec();
        too_many.push(route(6, &points, 1024, false));
        assert!(CompiledPaths::compile(&anchors, &too_many).is_none());
        assert!(CompiledPaths::compile(&anchors, &[route(0, &[[1, 0]; MAX_PATH_VERTICES], 1024, false)]).is_none());

        let end_to_end = [[9_000_000, 0], [-9_000_000, 0]];
        let start = [-900_000.0, 0.0];
        let long = CompiledPaths::compile(&[start], &[route(0, &end_to_end, 2048, false)]).unwrap();
        assert_eq!(long.paths[0].length(), 3_686_400_000);
        assert_eq!(long.position(0, start, u32::MAX), start);
        let overflow = [end_to_end[0], end_to_end[1], end_to_end[0]];
        assert!(CompiledPaths::compile(&[start], &[route(0, &overflow, 2048, false)]).is_none());
        assert!(!CompiledPaths::validate(&[start], &[route(0, &overflow, 2048, false)]));

        // Manhattan distance exceeds u32, but the 45-degree Euclidean span fits.
        let diagonal = [route(0, &[[13_000_000, 13_000_000]], 512, true)];
        let far = [[-1_300_000.0; 2]];
        assert!(CompiledPaths::validate(&far, &diagonal));
        assert!(CompiledPaths::compile(&far, &diagonal).is_some());
    }

    #[test]
    fn invalid_routes_are_rejected_without_requiring_static_anchors_to_fit() {
        let anchors = [[0.0; 2], [f32::MAX; 2]];
        for path in [
            route(0, &[], 1024, true),
            route(0, &[[0, 0]; 2], 1024, true),
            route(0, &[[10, 0]], 1000, true),
            route(0, &[[i32::MAX, 0]], 1024, true),
            route(1, &[[10, 0]], 1024, true),
            route(2, &[[10, 0]], 1024, true),
        ] {
            assert!(CompiledPaths::compile(&anchors, &[path]).is_none());
        }
        let valid = route(0, &[[0, 0], [10, 0]], 1024, true);
        assert!(CompiledPaths::compile(&anchors, &[valid.clone(), valid.clone()]).is_none());
        assert!(CompiledPaths::compile(&anchors, &[valid]).is_some());
    }

    #[test]
    fn signature_depends_on_each_allowed_route_and_ignores_record_order() {
        let anchors = [[0.0; 2], [2.0, 0.0]];
        let via = [[0, 10], [10, 10]];
        let first = route(0, &via, 512, true);
        let second = route(1, &via, 1024, false);
        let a = CompiledPaths::compile(&anchors, &[first.clone(), second.clone()]).unwrap();
        let b = CompiledPaths::compile(&anchors, &[second, first.clone()]).unwrap();
        assert_eq!(a.signature(u32::MAX), b.signature(u32::MAX));
        assert_ne!(a.signature(1), a.signature(2));
        assert_eq!(a.signature(1 << 2), 0);
        assert_eq!(a.signature(0), 0);
        assert_eq!(CompiledPaths::EMPTY.signature(u32::MAX), 0);
        let modified_anchor = CompiledPaths::compile(&[[0.001, 0.0]], &[first]).unwrap();
        assert_ne!(a.signature(1), modified_anchor.signature(1));
        for changed in [route(0, &via, 1024, true), route(0, &via, 512, false), route(0, &[via[1], via[0]], 512, true)] {
            let c = CompiledPaths::compile(&anchors, &[changed]).unwrap();
            assert_ne!(a.signature(1), c.signature(1));
        }
    }

    fn identity_clip(_: [f32; 2], to: [f32; 2]) -> Option<[f32; 2]> {
        Some(to)
    }

    #[test]
    fn draft_keeps_an_unmoved_off_grid_anchor_out_of_the_trace() {
        let anchor = [1.234, -5.678];
        let mut draft = PathDraft::new(anchor);
        assert_eq!(draft.sample(anchor, identity_clip, |_, _| true), DraftSample::Unchanged);
        assert_eq!(draft.sample([8.0, 0.0], |from, _| Some(from), |_, _| true), DraftSample::Unchanged);
        assert!(draft.via().is_empty());
    }

    #[test]
    fn draft_clips_before_quantization_and_respects_valid_boundary_and_retreat() {
        let mut draft = PathDraft::new([0.0, 0.0]);
        let clip = |_: [f32; 2], to: [f32; 2]| Some([to[0].min(2.0), to[1]]);
        let clear = |_: [f32; 2], to: [f32; 2]| to[0] <= 2.0;
        assert_eq!(draft.sample([4.0, 0.14], clip, clear), DraftSample::Accepted);
        assert_eq!(draft.sample([2.0, 1.01], clip, clear), DraftSample::Accepted);
        assert_eq!(draft.sample([1.0, 1.01], clip, clear), DraftSample::Accepted);
        assert_eq!(draft.via(), &[[20, 1], [20, 10], [10, 10]]);

        let mut draft = PathDraft::new([0.0, 0.0]);
        let outside_after_round = |_: [f32; 2], _: [f32; 2]| Some([2.06, 0.0]);
        assert_eq!(draft.sample([4.0, 0.0], outside_after_round, |_, to| to[0] <= 2.06), DraftSample::Blocked);
        assert!(draft.via().is_empty());
    }

    #[test]
    fn draft_checks_both_segments_and_preserves_a_corner_if_shortcut_is_blocked() {
        let mut draft = PathDraft::new([0.0, 0.0]);
        assert_eq!(draft.sample([1.0, 0.5], identity_clip, |_, _| true), DraftSample::Accepted);
        let mut tested = Vec::new();
        let status = draft.sample([2.0, 0.0], identity_clip, |from, to| {
            tested.push((from, to));
            from != [0.0, 0.0]
        });
        assert_eq!(status, DraftSample::Accepted);
        assert_eq!(tested, [([1.0, 0.5], [2.0, 0.0]), ([0.0, 0.0], [2.0, 0.0])]);
        assert_eq!(draft.via(), &[[10, 5], [20, 0]]);
        assert_eq!(draft.sample([3.0, 0.0], identity_clip, |_, _| false), DraftSample::Blocked);
        assert_eq!(draft.via(), &[[10, 5], [20, 0]]);

        let mut straight = PathDraft::new([0.0, 0.0]);
        straight.sample([1.0, 0.5], identity_clip, |_, _| true);
        straight.sample([2.0, 0.0], identity_clip, |_, _| true);
        assert_eq!(straight.via(), &[[20, 0]]);
        assert_eq!(straight.sample([2.04, 0.01], identity_clip, |_, _| panic!("duplicate")), DraftSample::Unchanged);
        assert_eq!(straight.sample([2.1, 0.0], |_, _| None, |_, _| panic!("missing clip")), DraftSample::Blocked);
    }

    #[test]
    fn draft_freezes_in_place_once_the_24th_vertex_is_kept() {
        let mut draft = PathDraft::new([0.0, 0.0]);
        for i in 1..=MAX_VIA {
            let status = draft.sample([2.0 * i as f32, 2.0 * (i % 2) as f32], identity_clip, |_, _| true);
            assert_eq!(status, if i == MAX_VIA { DraftSample::Full } else { DraftSample::Accepted });
        }
        let before = draft.via().to_vec();
        assert_eq!(draft.sample([100.0, 0.0], |_, _| panic!("full draft"), |_, _| panic!("full draft")), DraftSample::Full);
        assert_eq!(draft.via(), before);
    }

    }
}
