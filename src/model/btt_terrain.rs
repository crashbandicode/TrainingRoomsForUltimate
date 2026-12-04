//! Solid stage certification for authored, center-line target motion.

use super::btt::motion::{CompiledPaths, SegmentCheck};
use super::edge_juggle::perfect::{inside_main, stop_cursor, Point, Segment};
use super::stage_geometry::Unread;
use super::tech::surface::Line;

pub(crate) fn mapped(main: &[Segment], from: Point, to: Point) -> SegmentCheck {
    if !from.into_iter().chain(to).all(f32::is_finite) {
        return SegmentCheck::Unread;
    }
    if main.len() < 3 {
        return SegmentCheck::Pending;
    }
    if inside_main(main, from) {
        return SegmentCheck::Unread;
    }
    let stop = stop_cursor(main, from, to);
    if stop == to {
        SegmentCheck::Clear
    } else {
        SegmentCheck::Clipped(stop)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CourseCheck {
    Pending,
    Reject,
    Accept,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct CourseCursor {
    slot: usize,
    span: usize,
}

const SPANS_PER_PASS: usize = 2;

pub(crate) struct CourseBatch {
    spans: [Option<Segment>; SPANS_PER_PASS],
    next: CourseCursor,
    finished: bool,
}

impl CourseCursor {
    pub(crate) fn batch(self, anchors: &[Point], paths: &CompiledPaths) -> CourseBatch {
        let mut next = self;
        let mut finished = false;
        let spans = core::array::from_fn(|_| {
            while let Some(&anchor) = anchors.get(next.slot) {
                if let Some(segment) = paths.segment(next.slot, anchor, next.span) {
                    next.span += 1;
                    return Some(segment);
                }
                next.slot += 1;
                next.span = 0;
            }
            finished = true;
            None
        });
        CourseBatch {
            spans,
            next,
            finished,
        }
    }
}

impl CourseBatch {
    pub(crate) fn validate(
        self,
        cursor: &mut CourseCursor,
        mut segment: impl FnMut(Point, Point) -> SegmentCheck,
    ) -> CourseCheck {
        for [from, to] in self.spans.into_iter().flatten() {
            match segment(from, to) {
                SegmentCheck::Clear => {}
                SegmentCheck::Pending => return CourseCheck::Pending,
                SegmentCheck::Clipped(_) | SegmentCheck::Unread => return CourseCheck::Reject,
            }
        }
        *cursor = self.next;
        if self.finished {
            CourseCheck::Accept
        } else {
            CourseCheck::Pending
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct RayContact {
    t: f64,
    ends: Segment,
    corner: Option<Point>,
    before: bool,
    after: bool,
}

type Wide = [f64; 2];

fn delta(a: Wide, b: Wide) -> Wide {
    [a[0] - b[0], a[1] - b[1]]
}
fn cross(a: Wide, b: Wide) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn wide(point: Point) -> Wide {
    point.map(f64::from)
}
fn world(a: super::tech::Vec2) -> Point {
    [a.x, a.y]
}

// The native normal selects the outside; the exact endpoint delta defines
// the plane, including true parallel travel along a sloped surface.
fn signed_edge(line: Line) -> Result<Wide, Unread> {
    if !line.valid() || line.passable {
        return Err(Unread);
    }
    let [a, b] = line.ends.map(|point| wide(world(point)));
    let edge = delta(b, a);
    let normal = [f64::from(line.normal.x), f64::from(line.normal.y)];
    let handedness = cross(edge, normal);
    if handedness > 0.0 {
        Ok(edge)
    } else if handedness < 0.0 {
        Ok([-edge[0], -edge[1]])
    } else {
        Err(Unread)
    }
}

/// Copy-derived intersection. For a vertex, the two adjacent half-planes
/// determine whether the route enters the solid or only touches its corner.
pub(crate) fn contact(
    from: Point,
    to: Point,
    line: Line,
    neighbour: impl FnOnce(Line, usize) -> Option<Line>,
) -> Result<Option<RayContact>, Unread> {
    let ends = line.ends.map(world);
    let [a, b] = ends.map(wide);
    let origin = wide(from);
    let travel = delta(wide(to), origin);
    let edge = delta(b, a);
    let offset = delta(a, origin);
    let determinant = cross(travel, edge);
    if determinant == 0.0 {
        return Err(Unread);
    }
    let t = cross(offset, edge) / determinant;
    let u = cross(offset, travel) / determinant;
    if t > 1.0 {
        // The game's native end window admits a line just beyond the span.
        return Ok(None);
    }
    if !(0.0..=1.0).contains(&t) || !(0.0..=1.0).contains(&u) {
        // The native start/edge window can hide a further in-span contact.
        return Err(Unread);
    }
    let normal_edge = signed_edge(line)?;
    let side = cross(normal_edge, travel);
    let (before, after) = if u == 0.0 || u == 1.0 {
        let end = usize::from(u == 1.0);
        let shared = line.ends[end];
        let other = neighbour(line, end).ok_or(Unread)?;
        let opposite = other.ends[super::tech::discovery::far_end(shared, other).ok_or(Unread)?];
        let other_side = cross(signed_edge(other)?, travel);
        let bend = cross(
            normal_edge,
            delta(wide(world(opposite)), wide(world(shared))),
        );
        if bend < 0.0 {
            (
                side > 0.0 && other_side > 0.0,
                side < 0.0 && other_side < 0.0,
            )
        } else if bend > 0.0 {
            (
                side > 0.0 || other_side > 0.0,
                side < 0.0 || other_side < 0.0,
            )
        } else if side == 0.0 || side.signum() == other_side.signum() {
            (side > 0.0, side < 0.0)
        } else {
            return Err(Unread);
        }
    } else {
        (side > 0.0, side < 0.0)
    };
    let corner = (u == 0.0 || u == 1.0).then(|| ends[usize::from(u == 1.0)]);
    Ok(Some(RayContact {
        t,
        ends,
        corner,
        before,
        after,
    }))
}

fn point_clear(
    at: Point,
    [[_, bottom], [_, top]]: [Point; 2],
    cast: &mut impl FnMut(Point, Point) -> Result<Option<RayContact>, Unread>,
) -> Result<bool, Unread> {
    for y in [top, bottom] {
        if y == at[1] {
            continue;
        }
        if cast(at, [at[0], y])?.is_some_and(|contact| contact.t > 0.0 && contact.before) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// A real-pass query. No sample is certified from one blocked or ambiguous
/// ray. An endpoint can hide a later crossing, so inspect the reverse cast.
pub(crate) fn native(
    blast: [Point; 2],
    from: Point,
    to: Point,
    mut cast: impl FnMut(Point, Point) -> Result<Option<RayContact>, Unread>,
) -> SegmentCheck {
    let [[left, bottom], [right, top]] = blast;
    let visible = |[x, y]: Point| (left..=right).contains(&x) && (bottom..=top).contains(&y);
    if !visible(from) || !visible(to) || point_clear(from, blast, &mut cast) != Ok(true) {
        return SegmentCheck::Unread;
    }
    if from == to {
        return SegmentCheck::Clear;
    }
    scan(from, to, 2, &mut cast).unwrap_or(SegmentCheck::Unread)
}

fn scan(
    from: Point,
    to: Point,
    remaining: u8,
    cast: &mut impl FnMut(Point, Point) -> Result<Option<RayContact>, Unread>,
) -> Result<SegmentCheck, Unread> {
    let first = cast(from, to)?;
    if let Some(first) = first {
        if first.t == 1.0 {
            return Ok(SegmentCheck::Clear);
        }
        if first.after && !first.before {
            return Ok(SegmentCheck::Clipped(contact_point(from, to, first)));
        }
        if first.before && first.t > 0.0 {
            return Err(Unread);
        }
    }
    let Some(last) = cast(to, from)? else {
        return Ok(SegmentCheck::Clear);
    };
    if last.t == 1.0 && first.is_none_or(|hit| hit.t == 0.0)
        || first.is_some_and(|hit| {
            hit.corner.is_some() && hit.corner == last.corner && !last.before && !last.after
        })
        || first.is_none() && last.t == 0.0 && !last.after
    {
        return Ok(SegmentCheck::Clear);
    }
    // Two different contacts can mask the open interval between them. Split
    // only on the original line and retain the course if it cannot be read
    // within a fixed number of passes.
    let [a, b] = [wide(from), wide(to)];
    let t = f64::midpoint(first.map_or(0.0, |hit| hit.t), 1.0 - last.t);
    let split = core::array::from_fn(|axis| (a[axis] + (b[axis] - a[axis]) * t) as f32);
    if remaining == 0
        || split == from
        || split == to
        || cross(delta(wide(split), a), delta(b, a)) != 0.0
    {
        return Err(Unread);
    }
    let first = scan(from, split, remaining - 1, cast)?;
    if first.is_clear() {
        scan(split, to, remaining - 1, cast)
    } else {
        Ok(first)
    }
}

fn contact_point(from: Point, to: Point, hit: RayContact) -> Point {
    let a = wide(from);
    let b = wide(to);
    let interpolate = |t| core::array::from_fn(|axis| (a[axis] + (b[axis] - a[axis]) * t) as f32);
    let point = hit.corner.unwrap_or_else(|| interpolate(hit.t));
    let [start, end] = hit.ends.map(wide);
    let edge = delta(end, start);
    let side = |point| cross(edge, delta(wide(point), start));
    let original = side(from);
    if side(point) == 0.0 || side(point).signum() == original.signum() {
        return point;
    }
    // Rounding to f32 can move a clipped point into a sloped edge. As with
    // the mapped outline, keep the closest tested point on the approach.
    let mut clear = from;
    let (mut lower, mut upper) = (0.0, hit.t);
    for _ in 0..f32::MANTISSA_DIGITS {
        let middle = f64::midpoint(lower, upper);
        let candidate = interpolate(middle);
        if side(candidate) == 0.0 || side(candidate).signum() == original.signum() {
            lower = middle;
            clear = candidate;
        } else {
            upper = middle;
        }
    }
    clear
}

#[cfg(test)]
lib_unit_tests! {
    use super::*;
    use crate::model::{btt::SavedPath, tech::Vec2};

    const BODY: [Segment; 4] = [
        [[2.0, -2.0], [4.0, -2.0]],
        [[4.0, -2.0], [4.0, 2.0]],
        [[4.0, 2.0], [2.0, 2.0]],
        [[2.0, 2.0], [2.0, -2.0]],
    ];
    const NORMALS: [Point; 4] = [[0., -1.], [1., 0.], [0., 1.], [-1., 0.]];
    const BLAST: [Point; 2] = [[-20.0, -20.0], [20.0, 20.0]];

    fn edge(index: usize) -> Line {
        let vec = |[x, y]| Vec2 { x, y };
        Line {
            id: index + 1,
            ends: BODY[index].map(vec),
            normal: vec(NORMALS[index]),
            floor: index == 2,
            wall: index % 2 == 1,
            passable: false,
        }
    }

    // Nearest two-sided exact contact from the supported geometry, with an
    // intervening one-way platform at y=5 intentionally absent for false.
    fn fixture(from: Point, to: Point) -> Result<Option<RayContact>, Unread> {
        let travel = delta(wide(to), wide(from));
        let mut nearest: Option<RayContact> = None;
        for (index, [a, b]) in BODY.into_iter().enumerate() {
            let offset = delta(wide(a), wide(from));
            let along = delta(wide(b), wide(a));
            let divisor = cross(travel, along);
            if divisor == 0.0 {
                continue;
            }
            let t = cross(offset, along) / divisor;
            let u = cross(offset, travel) / divisor;
            if (0.0..=1.0).contains(&t)
                && (0.0..=1.0).contains(&u)
                && nearest.is_none_or(|hit| t < hit.t)
            {
                nearest = contact(from, to, edge(index), |_, end| {
                    Some(edge((index + if end == 0 { 3 } else { 1 }) % BODY.len()))
                })?;
            }
        }
        Ok(nearest)
    }

    #[test]
    fn btt_terrain_mapped_clips_first_entry_and_checks_saved_anchor_interior() {
        assert_eq!(mapped(&BODY, [0., 0.], [8., 0.]), SegmentCheck::Clipped([2., 0.]));
        assert_eq!(mapped(&BODY, [8., 0.], [0., 0.]), SegmentCheck::Clipped([4., 0.]));
        assert_eq!(mapped(&BODY, [3., -4.], [3., 4.]), SegmentCheck::Clipped([3., -2.]));
        assert_eq!(mapped(&BODY, [0., 2.], [8., 2.]), SegmentCheck::Clear);
        assert_eq!(mapped(&BODY, [2., 0.], [0., 0.]), SegmentCheck::Clear);
        assert_eq!(mapped(&BODY, [3., 0.], [0., 0.]), SegmentCheck::Unread);
        assert_eq!(mapped(&[], [0., 0.], [8., 0.]), SegmentCheck::Pending);
    }

    #[test]
    fn btt_terrain_native_walls_and_undersides_clip_without_the_biased_native_point() {
        assert_eq!(native(BLAST, [0., 0.], [8., 0.], fixture).clip([8., 0.]), Some([2., 0.]));
        assert_eq!(native(BLAST, [8., 0.], [0., 0.], fixture), SegmentCheck::Clipped([4., 0.]));
        assert_eq!(native(BLAST, [3., -4.], [3., 4.], fixture), SegmentCheck::Clipped([3., -2.]));
        assert_eq!(native(BLAST, [3., 9.], [3., 4.], fixture), SegmentCheck::Clear);
        assert_eq!(native(BLAST, [3., 0.], [0., 0.], fixture), SegmentCheck::Unread);
        assert_eq!(
            native(BLAST, [0., 0.], [8., 0.], |_, _| Err(Unread)),
            SegmentCheck::Unread
        );
    }

    #[test]
    fn btt_terrain_native_corner_tangency_retreat_and_endpoint_approach() {
        assert_eq!(native(BLAST, [0., 2.], [8., 2.], fixture), SegmentCheck::Clear);
        assert_eq!(native(BLAST, [2., 0.], [0., 0.], fixture), SegmentCheck::Clear);
        assert_eq!(native(BLAST, [0., 0.], [2., 0.], fixture), SegmentCheck::Clear);
        assert_eq!(native(BLAST, [0., 4.], [4., 0.], fixture), SegmentCheck::Clipped([2., 2.]));
        assert_eq!(native(BLAST, [0., 4.], [4., 8.], fixture), SegmentCheck::Clear);
    }

    #[test]
    fn btt_terrain_saved_sparse_spans_are_checked_including_chords_and_exact_anchor() {
        let anchors = [[-5., 0.], [0.0125, -2.5], [5., 1.]];
        let paths = CompiledPaths::compile(&anchors, &[
            SavedPath { slot: 1, via: vec![[20, -40], [40, -40], [60, -25]], speed: 512, back_and_forth: false },
            SavedPath { slot: 2, via: vec![[0, 10]], speed: 2048, back_and_forth: true },
        ]).unwrap();
        let mut cursor = CourseCursor::default();
        let mut walked = Vec::new();
        let first = cursor.batch(&anchors, &paths).validate(&mut cursor, |from, to| {
            walked.push([from, to]);
            native(BLAST, from, to, fixture)
        });
        assert_eq!(first, CourseCheck::Pending);
        assert_eq!(walked, [[anchors[1], [2., -4.]], [[2., -4.], [4., -4.]]]);
        let second = cursor.batch(&anchors, &paths).validate(&mut cursor, |from, to| {
            walked.push([from, to]);
            native(BLAST, from, to, fixture)
        });
        assert_eq!(second, CourseCheck::Reject);
        assert_eq!(walked[2..], [[[4., -4.], [6., -2.5]], [anchors[2], [0., 1.]]]);
    }

    #[test]
    fn btt_terrain_pending_batch_does_not_advance_and_static_never_calls_stage() {
        let mut cursor = CourseCursor::default();
        let anchors = [[0., 0.]];
        let paths = CompiledPaths::compile(&anchors, &[
            SavedPath { slot: 0, via: vec![[0, 10]], speed: 1024, back_and_forth: false },
        ]).unwrap();
        assert_eq!(
            cursor.batch(&anchors, &paths).validate(&mut cursor, |_, _| SegmentCheck::Pending),
            CourseCheck::Pending
        );
        assert_eq!(
            cursor.batch(&anchors, &paths).validate(&mut cursor, |a, b| {
                assert_eq!([a, b], [[0.0, 0.0], [0.0, 1.0]]);
                SegmentCheck::Clear
            }),
            CourseCheck::Accept
        );
        assert_eq!(
            CourseCursor::default().batch(&anchors, &CompiledPaths::EMPTY)
                .validate(&mut cursor, |_, _| panic!("static load received a ray")),
            CourseCheck::Accept
        );
    }
}
