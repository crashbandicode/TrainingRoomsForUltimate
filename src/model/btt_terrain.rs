//! Solid stage certification for authored, center-line target motion.

use super::btt::motion::{CompiledPaths, SegmentCheck};
use super::edge_juggle::perfect::{inside_main, project_cursor, stop_cursor_with, Point, Segment};
use super::stage_geometry::Unread;
use super::tech::{picker, surface::{Line, Surfaces}, Vec2};

/// For a point inside the closed outline, its depth is the shortest distance
/// to a boundary segment. A segment's capsule is convex, so containing both
/// endpoints proves the bound throughout this interior interval, even for a
/// concave outline. The crossing walk checks each distinct interval.
fn shallow_interval(main: &[Segment], start: Wide, end: Wide) -> bool {
    main.iter().any(|segment| {
        let ends = segment.map(wide);
        near_segment(ends, start) && near_segment(ends, end)
    })
}

fn near_segment([a, b]: [Wide; 2], point: Wide) -> bool {
    let edge = delta(b, a);
    let dot = |u: Wide, v: Wide| u[0] * v[0] + u[1] * v[1];
    let length2 = dot(edge, edge);
    if length2 == 0.0 {
        return false;
    }
    let offset = delta(point, a);
    let t = (dot(offset, edge) / length2).clamp(0.0, 1.0);
    let normal = [offset[0] - t * edge[0], offset[1] - t * edge[1]];
    dot(normal, normal) <= MAX_INWARD_DEPTH * MAX_INWARD_DEPTH
}

pub(crate) fn mapped(main: &[Segment], from: Point, to: Point) -> SegmentCheck {
    if !from.into_iter().chain(to).all(f32::is_finite) {
        return SegmentCheck::Unread;
    }
    if main.len() < 3 {
        return SegmentCheck::Pending;
    }
    if inside_main(main, from) && !shallow_interval(main, wide(from), wide(from)) {
        return SegmentCheck::Unread;
    }
    let stop = stop_cursor_with(main, from, to, Some(shallow_interval));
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
    shallow_start: bool,
    shallow_end: bool,
    near_vertex: bool,
}

// Event 40 at btt_path_sample. In release, neither calls nor operands exist.
#[cfg(all(feature = "diag", target_os = "switch"))]
#[repr(u64)]
enum RayPredicate {
    Parallel = 1,
    BeyondNativeEnd,
    IntersectionOutsideSpan,
    ContactNormalUnread,
    CornerNeighbourUnread,
    CornerOppositeEndUnread,
    CornerNormalUnread,
    CornerConflictingNormals,
    InteriorContact,
    CornerContact,
    OriginRayUnread = 20,
    OriginInsideSolid,
    OutsideBlast,
    StationaryClear,
    ForwardRayUnread = 30,
    ForwardEndpointClear,
    ForwardEntryClipped,
    ForwardExitUnread,
    ReverseRayUnread,
    ReverseMissClear,
    ReverseEndpointClear,
    ReverseSameCornerClear,
    ReverseOriginClear,
    SplitExhausted,
    SplitAtEndpoint,
    SplitOffLine,
}

macro_rules! ray_predicate {
    ($reason:ident, $from:expr, $to:expr, $detail:expr) => {{
        #[cfg(all(feature = "diag", target_os = "switch"))]
        {
            use crate::runtime::{pack_floats, path_event};
            path_event(40, RayPredicate::$reason as u64, $from, pack_floats($to), pack_floats($detail));
        }
    }};
}

type Wide = [f64; 2];

pub(crate) const MAX_INWARD_DEPTH: f64 = 0.001;
const NATIVE_START: f64 = -0.000_01_f32 as f64;
const NATIVE_END: f64 = 1.000_01_f32 as f64;

fn delta(a: Wide, b: Wide) -> Wide {
    [a[0] - b[0], a[1] - b[1]]
}
fn cross(a: Wide, b: Wide) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn wide(point: Point) -> Wide {
    point.map(f64::from)
}
fn world(a: Vec2) -> Point {
    [a.x, a.y]
}

pub(crate) fn depth_within_cap(ends: Segment, outward_left: bool, point: Point) -> bool {
    let [a, b] = ends.map(wide);
    let edge = if outward_left { delta(b, a) } else { delta(a, b) };
    shallow_side(edge, delta(wide(point), a))
}

fn shallow_side(edge: Wide, offset: Wide) -> bool {
    let side = cross(edge, offset);
    let len2 = edge[0] * edge[0] + edge[1] * edge[1];
    len2 > 0.0 && (side >= 0.0 || side * side <= MAX_INWARD_DEPTH * MAX_INWARD_DEPTH * len2)
}

/// BTT displays the exact world point supplied by the Tech picker only when
/// the rounded position still meets the same inward cap as terrain placement.
pub(crate) fn snap_surface(
    surfaces: &Surfaces, free: Point, motion: Point, range: [f32; 4],
) -> (Point, Option<Point>) {
    let (free, spot) = picker::project_hover(surfaces, Vec2 { x: free[0], y: free[1] }, motion, range, None);
    let point = spot.and_then(|spot| {
        let point = world(spot.point());
        let edge = signed_face(spot.line).ok()?;
        let offset = delta(wide(point), wide(world(spot.line.ends[0])));
        shallow_side(edge, offset).then_some(point)
    });
    (world(free), point)
}

fn signed_edge(line: Line) -> Result<Wide, Unread> {
    if line.passable {
        return Err(Unread);
    }
    signed_face(line)
}

// The normal selects the outside; the exact endpoint delta defines the plane.
fn signed_face(line: Line) -> Result<Wide, Unread> {
    if !line.valid() {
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

/// Exact copied geometry identifies the finite face across the cached and
/// native readers. The native normal supplies the canonical endpoint order.
pub(crate) fn solid_face(line: Line) -> Option<Segment> {
    let edge = signed_edge(line).ok()?;
    let [a, b] = line.ends.map(world);
    Some(if delta(wide(b), wide(a)) == edge { [a, b] } else { [b, a] })
}

/// Ignore this exact contact if the leg ends open, or strictly retreats from
/// within the permitted rounding depth without yet reaching the open side.
fn nonblocking_resting_face(from: Point, to: Point, resting: Option<Segment>) -> Option<Segment> {
    resting.filter(|&[a, b]| {
        let edge = delta(wide(b), wide(a));
        cross(edge, delta(wide(to), wide(a))) >= 0.0 || cross(edge, delta(wide(to), wide(from))) > 0.0
    })
}

/// A redirected slide is a different leg. Only the original straight span
/// and its collinear subdivisions may exclude its departing face.
pub(crate) fn departure_span(from: Point, to: Point, a: Point, b: Point) -> bool {
    let travel = delta(wide(to), wide(from));
    [a, b].into_iter().all(|point| {
        (0..2).all(|axis| (from[axis].min(to[axis])..=from[axis].max(to[axis])).contains(&point[axis]))
            && (point == from || point == to || cross(travel, delta(wide(point), wide(from))) == 0.0)
    })
}

/// Copy-derived intersection. For a vertex, the two adjacent half-planes
/// determine whether the route enters the solid or only touches its corner.
pub(crate) fn contact_for_span(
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
        ray_predicate!(Parallel, from, to, [0.; 2]);
        return Err(Unread);
    }
    let t = cross(offset, edge) / determinant;
    let u = cross(offset, travel) / determinant;
    if !(0.0..=1.0).contains(&t) {
        let interior = u > 0.0 && u < 1.0;
        if t > 1.0 {
            ray_predicate!(BeyondNativeEnd, from, to, [t as f32, u as f32]);
            if !interior || t > NATIVE_END {
                return Ok(None);
            }
        } else {
            ray_predicate!(IntersectionOutsideSpan, from, to, [t as f32, u as f32]);
            if !interior || !(NATIVE_START..0.0).contains(&t) {
                return Err(Unread);
            }
        }
    } else if !(0.0..=1.0).contains(&u) {
        ray_predicate!(IntersectionOutsideSpan, from, to, [t as f32, u as f32]);
        return Err(Unread);
    }
    let normal_edge = match signed_edge(line) {
        Ok(edge) => edge,
        Err(_) if t > 1.0 => return Ok(None),
        Err(why) => {
            ray_predicate!(ContactNormalUnread, from, to, [t as f32, u as f32]);
            return Err(why);
        }
    };
    let side = cross(normal_edge, travel);
    let outward_left = edge == normal_edge;
    let mut shallow_start = depth_within_cap(ends, outward_left, from);
    let mut shallow_end = depth_within_cap(ends, outward_left, to);
    let (before, after) = if u == 0.0 || u == 1.0 {
        let end = usize::from(u == 1.0);
        let shared = line.ends[end];
        let other = neighbour(line, end).ok_or_else(|| {
            ray_predicate!(CornerNeighbourUnread, from, to, [t as f32, u as f32]);
            Unread
        })?;
        let opposite_end = super::tech::discovery::far_end(shared, other).ok_or_else(|| {
            ray_predicate!(CornerOppositeEndUnread, from, to, [t as f32, u as f32]);
            Unread
        })?;
        let opposite = other.ends[opposite_end];
        let other_normal = signed_edge(other).inspect_err(|_| {
            ray_predicate!(CornerNormalUnread, from, to, [t as f32, u as f32]);
        })?;
        let shared = wide(world(shared));
        shallow_start &= shallow_side(other_normal, delta(origin, shared));
        shallow_end &= shallow_side(other_normal, delta(wide(to), shared));
        let other_side = cross(other_normal, travel);
        let bend = cross(
            normal_edge,
            delta(wide(world(opposite)), shared),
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
            ray_predicate!(CornerConflictingNormals, from, to, [side as f32, other_side as f32]);
            return Err(Unread);
        }
    } else {
        (side > 0.0, side < 0.0)
    };
    let corner = (u == 0.0 || u == 1.0).then(|| ends[usize::from(u == 1.0)]);
    #[cfg(all(feature = "diag", target_os = "switch"))]
    if corner.is_some() {
        ray_predicate!(CornerContact, from, to, [t as f32, u as f32]);
    } else if (0.0..=1.0).contains(&t) {
        ray_predicate!(InteriorContact, from, to, [t as f32, u as f32]);
    }
    let edge_end = u.min(1.0 - u);
    let near_vertex = edge_end * edge_end * (edge[0] * edge[0] + edge[1] * edge[1])
        <= MAX_INWARD_DEPTH * MAX_INWARD_DEPTH;
    Ok(Some(RayContact {
        t,
        ends: if outward_left { ends } else { [ends[1], ends[0]] },
        corner,
        before,
        after,
        shallow_start,
        shallow_end,
        near_vertex,
    }))
}

fn strict_contact(hit: Option<RayContact>) -> Result<Option<RayContact>, Unread> {
    match hit {
        Some(hit) if hit.t < 0.0 => Err(Unread),
        Some(hit) if hit.t > 1.0 => Ok(None),
        _ => Ok(hit),
    }
}

fn same_surface(a: RayContact, b: RayContact) -> bool {
    match (a.corner, b.corner) {
        (Some(a), Some(b)) => a == b,
        (None, None) => a.ends == b.ends || a.ends == [b.ends[1], b.ends[0]],
        _ => false,
    }
}

fn in_span(hit: RayContact) -> bool {
    (0.0..=1.0).contains(&hit.t)
}

fn confirms_shallow_end(
    from: Point, to: Point, hit: RayContact,
    cast: &mut SolidCast<'_>,
) -> bool {
    let near_inside = |face: RayContact| {
        let inside = if hit.before { from } else { to };
        near_segment(face.ends.map(wide), wide(inside))
    };
    let end_is_shallow = (if hit.before { hit.shallow_start } else { hit.shallow_end }) && near_inside(hit);
    (end_is_shallow || !hit.before && hit.near_vertex)
        && cast(to, from).is_ok_and(|opposite| opposite.is_some_and(|opposite| {
            if !in_span(opposite) { return false; }
            if end_is_shallow && same_surface(hit, opposite)
                && hit.before == opposite.after && hit.after == opposite.before
            {
                let opposite_shallow = if hit.before { opposite.shallow_end } else { opposite.shallow_start };
                return opposite_shallow && near_inside(opposite);
            }
            !hit.before && opposite.after && !opposite.before
                && confirms_corner_graze(from, to, hit, opposite)
        }))
}

// Both guarded rays agree on a real shared vertex. The disk about that
// boundary point is convex, so the full interval between the crossings fits.
fn confirms_corner_graze(from: Point, to: Point, first: RayContact, last: RayContact) -> bool {
    if !first.near_vertex || !last.near_vertex || first.t > 1.0 - last.t {
        return false;
    }
    let Some(vertex) = first.ends.into_iter().find(|p| last.ends.contains(p)) else {
        return false;
    };
    let vertex = wide(vertex);
    let origin = wide(from);
    let leg = delta(wide(to), origin);
    let near = |t: f64| {
        let offset = delta([origin[0] + leg[0] * t, origin[1] + leg[1] * t], vertex);
        offset[0] * offset[0] + offset[1] * offset[1] <= MAX_INWARD_DEPTH * MAX_INWARD_DEPTH
    };
    near(first.t) && near(1.0 - last.t)
}

fn confirms_beyond_end(from: Point, to: Point, past: Option<RayContact>, back: RayContact) -> bool {
    let Some(front) = past else { return false; };
    if !same_surface(front, back)
        || !front.shallow_start || !front.shallow_end
        || !back.shallow_start || !back.shallow_end
        || front.before != back.after || front.after != back.before
    {
        return false;
    }
    let [dx, dy] = delta(wide(to), wide(from));
    let excess = front.t - 1.0;
    excess * excess * (dx * dx + dy * dy) <= MAX_INWARD_DEPTH * MAX_INWARD_DEPTH
}

fn point_clear(
    at: Point,
    [[_, bottom], [_, top]]: [Point; 2],
    cast: &mut SolidCast<'_>,
) -> Result<bool, Unread> {
    let mut inside = false;
    let mut shallow = false;
    for y in [top, bottom] {
        if y == at[1] {
            continue;
        }
        let end = [at[0], y];
        let contact = cast(at, end).and_then(strict_contact).inspect_err(|_| {
            ray_predicate!(OriginRayUnread, at, end, [0.; 2]);
        })?;
        if let Some(contact) = contact.filter(|contact| contact.t > 0.0 && contact.before) {
            ray_predicate!(OriginInsideSolid, at, end, [contact.t as f32, 0.]);
            inside = true;
            // A distant end of a steep face can have a close supporting
            // line. The actual exit edge must witness a shallow position.
            shallow |= contact.shallow_start && near_segment(contact.ends.map(wide), wide(at));
        }
    }
    Ok(!inside || shallow)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PointCheck {
    Legal,
    InsideSolid,
    OutsideBlast,
    Unread,
}

fn in_blast([[left, bottom], [right, top]]: [Point; 2], [x, y]: Point) -> bool {
    (left..=right).contains(&x) && (bottom..=top).contains(&y)
}

#[cfg(test)]
fn point(
    blast: [Point; 2], at: Point, mapped_point: SegmentCheck,
    solid: impl FnMut(Point, Point) -> Result<Option<RayContact>, Unread>,
) -> PointCheck {
    placement(blast, at, None, mapped_point, solid)
}

/// A chain begins at a native air witness. Its owner verifies stage, outline
/// epoch and placement session before providing the saved origin here.
pub(crate) fn placement(
    blast: [Point; 2], at: Point, chain_from: Option<Point>, mapped_span: SegmentCheck,
    mut solid: impl FnMut(Point, Point) -> Result<Option<RayContact>, Unread>,
) -> PointCheck {
    if !at.into_iter().all(f32::is_finite) {
        return PointCheck::Unread;
    }
    if !in_blast(blast, at) {
        return PointCheck::OutsideBlast;
    }
    // The closed outline can immediately reject its deep interior. It
    // does not establish exterior space around disconnected solid bodies.
    if matches!(mapped_span, SegmentCheck::Unread | SegmentCheck::Clipped(_)) {
        return PointCheck::InsideSolid;
    }
    if let Some(from) = chain_from {
        if !in_blast(blast, from) { return PointCheck::Unread; }
        if from == at { return PointCheck::Legal; }
        // Certify the exact queued centre. A clipped or redirected point
        // belongs to the cursor only and cannot authorize the old centre.
        return match scan(from, at, 2, &mut solid, None) {
            Ok(SegmentCheck::Clear) => PointCheck::Legal,
            Ok(SegmentCheck::Clipped(_)) => PointCheck::InsideSolid,
            _ => PointCheck::Unread,
        };
    }
    match point_clear(at, blast, &mut solid) {
        Ok(true) => {}
        Ok(false) => return PointCheck::InsideSolid,
        Err(_) => return PointCheck::Unread,
    }
    placement_from_air(blast, at, &mut solid)
}

pub(crate) type SolidCast<'a> = dyn FnMut(Point, Point) -> Result<Option<RayContact>, Unread> + 'a;

/// Certify a candidate already checked against the blast bounds. A first
/// entering face on a full guarded span establishes the air side of that
/// contact. Begin in that witnessed interval, then use the trace classifier.
pub(crate) fn placement_from_air(
    blast: [Point; 2],
    at: Point,
    cast: &mut SolidCast<'_>,
) -> PointCheck {
    placement_air(blast, at, cast, None)
}

fn placement_air(
    [[left, bottom], [right, top]]: [Point; 2],
    at: Point,
    cast: &mut SolidCast<'_>,
    mut cursor_seed: Option<&mut Option<Point>>,
) -> PointCheck {
    let [x, y] = at;
    let middle = left.midpoint(right);
    let axes = [
        [[x, top], [x, bottom]],
        [[left, y], [right, y]],
        [[middle, top], [middle, bottom]],
    ];
    let mut clipped = false;
    for (index, [a, b]) in axes.into_iter().enumerate() {
        if index == 2 && middle == x {
            continue;
        }
        for (from, to) in [(a, b), (b, a)] {
            let Ok(Some(entry)) = cast(from, to).and_then(strict_contact) else {
                continue;
            };
            if entry.before || !entry.after || entry.t <= 0.0 {
                continue;
            }
            let from = wide(from);
            let travel = delta(wide(to), from);
            let axis = usize::from(travel[0] == 0.0);
            let mut air = from.map(|value| value as f32);
            air[axis] = (from[axis] + travel[axis] * (entry.t * 0.5)) as f32;
            // The rounded origin must remain strictly on the approach side.
            let air_t = (f64::from(air[axis]) - from[axis]) / travel[axis];
            if !(0.0..entry.t).contains(&air_t) {
                continue;
            }
            if let Some(seed) = cursor_seed.as_deref_mut() {
                let distance = |[x, y]: Point| (x - at[0]).powi(2) + (y - at[1]).powi(2);
                if seed.is_none_or(|prior| distance(air) < distance(prior)) {
                    *seed = Some(air);
                }
            }
            if air == at {
                return PointCheck::Legal;
            }
            let candidate_t = (f64::from(at[axis]) - from[axis]) / travel[axis];
            if at[1 - axis] == air[1 - axis] && candidate_t > entry.t
                && !near_segment(entry.ends.map(wide), wide(at))
            {
                // This same approach already saw a real entry. A shorter
                // native ray missing it cannot turn the approach into air.
                clipped = true;
                continue;
            }
            let mut face = None;
            let blocking_face = cursor_seed.is_some().then_some(&mut face);
            match scan(air, at, 2, cast, blocking_face) {
                Ok(SegmentCheck::Clear) => return PointCheck::Legal,
                Ok(SegmentCheck::Clipped(_)) => clipped = true,
                _ => {}
            }
        }
    }
    if clipped { PointCheck::InsideSolid } else { PointCheck::Unread }
}

/// Obtain a certified seed after scene entry, cache loss or a cached move.
#[cfg(test)]
pub(crate) fn cursor_air_origin(blast: [Point; 2], at: Point, cast: &mut SolidCast<'_>) -> Option<Point> {
    cursor_origin_with_face(blast, at, cast).map(|(point, _)| point)
}

pub(crate) fn cursor_origin_with_face(
    blast: [Point; 2], at: Point, cast: &mut SolidCast<'_>,
) -> Option<(Point, Option<Segment>)> {
    if !in_blast(blast, at) { return None; }
    let mut seed = None;
    if placement_air(blast, at, cast, Some(&mut seed)) == PointCheck::Legal {
        return Some((at, None));
    }
    let seed = seed?;
    // Initial placement can face a wall. Recover to the certified contact
    // instead of leaving an unproved cursor frozen inside it.
    cursor_trace_step(blast, seed, at, cast).or(Some((seed, None)))
}

#[cfg(test)]
fn cursor_step_from_air(
    blast: [Point; 2], from: Point, to: Point, cast: &mut SolidCast<'_>,
) -> Option<Point> {
    cursor_trace_step(blast, from, to, cast).map(|(point, _)| point)
}

#[cfg(test)]
pub(crate) fn cursor_trace_with_rest(
    blast: [Point; 2], from: Point, to: Point, resting: Option<Segment>, cast: &mut SolidCast<'_>,
) -> Option<(Point, Option<Segment>)> {
    cursor_step_with_face(blast, from, to, resting, &mut |a, b, omit| {
        cast(a, b).map(|hit| hit.filter(|hit| omit != Some(hit.ends)))
    })
}

pub(crate) fn cursor_step_with_face(
    blast: [Point; 2], from: Point, to: Point, resting: Option<Segment>,
    cast: &mut dyn FnMut(Point, Point, Option<Segment>) -> Result<Option<RayContact>, Unread>,
) -> Option<(Point, Option<Segment>)> {
    let open = nonblocking_resting_face(from, to, resting);
    cursor_trace_step(blast, from, to, &mut |a, b| {
        cast(a, b, open.filter(|_| departure_span(from, to, a, b)))
    })
}

/// Follow a requested step from the last certified position. If the trace
/// enters a face, project the requested endpoint along the finite face using
/// the Tech picker projection, then certify that short tangential leg too.
pub(crate) fn cursor_trace_step(
    blast: [Point; 2], from: Point, to: Point, cast: &mut SolidCast<'_>,
) -> Option<(Point, Option<Segment>)> {
    if !in_blast(blast, from) || !in_blast(blast, to) { return None; }
    if from == to { return Some((from, None)); }
    let mut face = None;
    let stop = match scan(from, to, 2, cast, Some(&mut face)).ok()? {
        SegmentCheck::Clear => return Some((to, None)),
        SegmentCheck::Clipped(stop) => stop,
        _ => return None,
    };
    let ends = face?;
    let Some(along) = project_cursor(ends, to) else { return Some((stop, face)); };
    if along == stop || !in_blast(blast, along) { return Some((stop, face)); }
    let mut next_face = None;
    match scan(stop, along, 2, cast, Some(&mut next_face)) {
        Ok(SegmentCheck::Clear) => Some((along, face)),
        Ok(SegmentCheck::Clipped(at)) => Some((at, next_face)),
        _ => Some((stop, face)),
    }
}

/// A real-pass query. No sample is certified from one blocked or ambiguous
/// ray. An endpoint can hide a later crossing, so inspect the reverse cast.
pub(crate) fn native(
    blast: [Point; 2],
    from: Point,
    to: Point,
    mut cast: impl FnMut(Point, Point) -> Result<Option<RayContact>, Unread>,
) -> SegmentCheck {
    if !in_blast(blast, from) || !in_blast(blast, to) {
        ray_predicate!(OutsideBlast, from, to, [0.; 2]);
        return SegmentCheck::Unread;
    }
    if point_clear(from, blast, &mut cast) != Ok(true) {
        return SegmentCheck::Unread;
    }
    if from == to {
        ray_predicate!(StationaryClear, from, to, [0.; 2]);
        return SegmentCheck::Clear;
    }
    scan(from, to, 2, &mut cast, None).unwrap_or(SegmentCheck::Unread)
}

fn scan(
    from: Point,
    to: Point,
    remaining: u8,
    cast: &mut SolidCast<'_>,
    mut face: Option<&mut Option<Segment>>,
) -> Result<SegmentCheck, Unread> {
    let forward = cast(from, to).inspect_err(|_| {
        ray_predicate!(ForwardRayUnread, from, to, [0.; 2]);
    })?;
    if forward.is_some_and(|hit| hit.t < 0.0) {
        ray_predicate!(ForwardRayUnread, from, to, [0.; 2]);
        return Err(Unread);
    }
    let first = forward.filter(|hit| in_span(*hit));
    if let Some(first) = first {
        if first.t == 1.0 {
            ray_predicate!(ForwardEndpointClear, from, to, [first.t as f32, 0.]);
            return Ok(SegmentCheck::Clear);
        }
        if first.after && !first.before {
            if face.is_none() && confirms_shallow_end(from, to, first, cast) {
                return Ok(SegmentCheck::Clear);
            }
            if let Some(face) = face { *face = Some(first.ends); }
            let stop = contact_point(from, to, first);
            ray_predicate!(ForwardEntryClipped, from, to, stop);
            return Ok(SegmentCheck::Clipped(stop));
        }
        if first.before && first.t > 0.0 {
            if face.is_none() && !first.after && confirms_shallow_end(from, to, first, cast) {
                return Ok(SegmentCheck::Clear);
            }
            ray_predicate!(ForwardExitUnread, from, to, [first.t as f32, 0.]);
            return Err(Unread);
        }
    }
    let Some(last) = cast(to, from).map(|hit| hit.filter(|hit| hit.t <= 1.0)).inspect_err(|_| {
        ray_predicate!(ReverseRayUnread, from, to, [0.; 2]);
    })? else {
        ray_predicate!(ReverseMissClear, from, to, [0.; 2]);
        return Ok(SegmentCheck::Clear);
    };
    if last.t < 0.0 {
        if confirms_beyond_end(from, to, forward.filter(|hit| hit.t > 1.0), last) {
            return Ok(SegmentCheck::Clear);
        }
        ray_predicate!(ReverseRayUnread, from, to, [0.; 2]);
        return Err(Unread);
    }
    if last.t == 1.0 && first.is_none_or(|hit| hit.t == 0.0) {
        ray_predicate!(ReverseEndpointClear, from, to, [last.t as f32, 0.]);
        return Ok(SegmentCheck::Clear);
    }
    if first.is_some_and(|hit| {
        hit.corner.is_some() && hit.corner == last.corner && !last.before && !last.after
    }) {
        ray_predicate!(ReverseSameCornerClear, from, to, [last.t as f32, 0.]);
        return Ok(SegmentCheck::Clear);
    }
    if first.is_none() && last.t == 0.0 && !last.after {
        ray_predicate!(ReverseOriginClear, from, to, [last.t as f32, 0.]);
        return Ok(SegmentCheck::Clear);
    }
    // Two different contacts can mask the open interval between them. Split
    // only on the original line and retain the course if it cannot be read
    // within a fixed number of passes.
    let [a, b] = [wide(from), wide(to)];
    let t = f64::midpoint(first.map_or(0.0, |hit| hit.t), 1.0 - last.t);
    let split = core::array::from_fn(|axis| (a[axis] + (b[axis] - a[axis]) * t) as f32);
    if remaining == 0 {
        ray_predicate!(SplitExhausted, from, to, split);
        return Err(Unread);
    }
    if split == from || split == to {
        ray_predicate!(SplitAtEndpoint, from, to, split);
        return Err(Unread);
    }
    if cross(delta(wide(split), a), delta(b, a)) != 0.0 {
        ray_predicate!(SplitOffLine, from, to, split);
        return Err(Unread);
    }
    let first = scan(from, split, remaining - 1, cast, face.as_deref_mut())?;
    if first.is_clear() {
        scan(split, to, remaining - 1, cast, face)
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
pub(crate) fn four_boxes(
    from: Point, to: Point,
) -> Result<Option<RayContact>, Unread> {
    use crate::model::tech::{surface::Line, Vec2};
    let boxes = [
        [[-1., 3.], [1., 4.]], [[-1., -4.], [1., -3.]],
        [[3., -1.], [4., 1.]], [[-4., -1.], [-3., 1.]],
    ];
    let mut nearest = None;
    for (index, [low, high]) in boxes.into_iter().enumerate() {
        for axis in 0..2 {
            let travel = to[axis] - from[axis];
            if travel == 0. { continue; }
            let other = 1 - axis;
            for (side, bound) in [low, high].into_iter().enumerate() {
                let t = (bound[axis] - from[axis]) / travel;
                let along = from[other] + (to[other] - from[other]) * t;
                if !(0.0..=1.0).contains(&t) || !(low[other]..high[other]).contains(&along)
                    || nearest.is_some_and(|(old, _)| old <= t) { continue; }
                let make = |xy: [f32; 2]| Vec2 { x: xy[0], y: xy[1] };
                let mut a = low;
                let mut b = high;
                a[axis] = bound[axis];
                b[axis] = bound[axis];
                let mut normal = [0., 0.];
                normal[axis] = if side == 0 { -1. } else { 1. };
                let line = Line { id: index * 4 + axis * 2 + side + 1, ends: [make(a), make(b)],
                    normal: make(normal), floor: axis == 1 && side == 1, wall: axis == 0, passable: false };
                nearest = Some((t, line));
            }
        }
    }
    match nearest {
        Some((_, line)) => contact_for_span(from, to, line, |_, _| {
            panic!("these fixture rays only hit the interiors of the box faces")
        }),
        None => Ok(None),
    }
}

#[cfg(test)]
lib_unit_tests! {
    use crate::model::btt::SavedPath;

    #[test]
    fn snap_rejects_excess_inward_rounding_of_the_tech_point() {
        let mut surfaces = Surfaces::EMPTY;
        let line = Line {
            ends: [Vec2 { x: 16_384., y: 16_384. }, Vec2 { x: 16_484., y: 16_446.5 }],
            normal: Vec2 { x: -0.625, y: 1. },
            floor: true,
            ..edge(0)
        };
        assert!(surfaces.push(line));
        let free = [16_401., 16_415.];
        let range = [16_300., 16_600., 16_600., 16_300.];
        let (_, tech) = picker::project_hover(&surfaces, Vec2 { x: free[0], y: free[1] }, [0.; 2], range, None);
        let tech_point = world(tech.unwrap().point());
        assert_eq!(tech_point, [16_410.158, 16_400.348]);
        assert!(!depth_within_cap(line.ends.map(world), true, tech_point));
        assert_eq!(snap_surface(&surfaces, free, [0.; 2], range), (free, None));
    }

    #[test]
    fn btt_snap_matches_the_tech_input_picker_on_targetable_faces() {
        use crate::model::{btt::{placing_motion, Pad}, chords::logical::DPAD_UP, tech::picker::Picker};

        let mut surfaces = Surfaces::EMPTY;
        let line = |id, a, b, normal, floor, wall, passable| Line { id, ends: [a, b], normal, floor, wall, passable };
        let v = |x, y| Vec2 { x, y };
        for surface in [
            line(11, v(-40., 0.), v(40., 0.), v(0., 1.), true, false, false),
            line(12, v(40., 0.), v(40., -20.), v(1., 0.), false, true, false),
            line(13, v(40., -20.), v(-40., -20.), v(0., -1.), false, false, false),
            line(14, v(-20., 10.), v(20., 10.), v(0., 1.), true, false, true),
            line(15, v(-20., 20.), v(20., 20.), v(0., 1.), true, false, true),
        ] {
            assert!(surfaces.push(surface));
        }
        let range = [-60., 60., 35., -30.];
        for (seed, pads) in [
            (v(0., 4.), [
                (Pad { held: 1 << DPAD_UP, ..Pad::default() }, 11),
                (Pad { stick: [0., 1.], ..Pad::default() }, 14),
                (Pad { stick: [1., 0.], ..Pad::default() }, 14),
            ]),
            (v(0., 14.25), [(Pad { stick: [0., 1.], ..Pad::default() }, 15); 3]),
            (v(47., -8.), [(Pad::default(), 12); 3]),
            (v(0., -24.), [(Pad::default(), 13); 3]),
        ] {
            let mut tech = Picker::EMPTY;
            tech.enter(0, seed);
            let mut free = world(seed);
            let (mut held, mut repeat) = (0, 0);
            for (pad, id) in pads {
                let delta = placing_motion(&pad, held, &mut repeat);
                tech.feed(pad, &surfaces, range, None);
                let hovered = tech.hovered.unwrap();
                assert_eq!(hovered.line.id, id);
                let (next, point) = snap_surface(&surfaces, free, delta, range);
                assert_eq!((next, point), (world(tech.cursor), Some(world(hovered.point()))));
                held = pad.held;
                free = next;
            }
        }
    }

    const BODY: [Segment; 4] = [
        [[2.0, -2.0], [4.0, -2.0]],
        [[4.0, -2.0], [4.0, 2.0]],
        [[4.0, 2.0], [2.0, 2.0]],
        [[2.0, 2.0], [2.0, -2.0]],
    ];
    const NORMALS: [Point; 4] = [[0., -1.], [1., 0.], [0., 1.], [-1., 0.]];
    const BLAST: [Point; 2] = [[-20.0, -20.0], [20.0, 20.0]];

    fn contact(
        from: Point, to: Point, line: Line, neighbour: impl FnOnce(Line, usize) -> Option<Line>,
    ) -> Result<Option<RayContact>, Unread> {
        contact_for_span(from, to, line, neighbour).and_then(strict_contact)
    }

    fn edge(index: usize) -> Line {
        let vec = |[x, y]: Point| Vec2 { x, y };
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
    fn four_box_placement_preserves_only_the_exact_certified_point_or_clear_span() {
        let blast = [[-10., -10.], [10., 10.]];
        let query = |at, from| placement(blast, at, from, SegmentCheck::Pending, four_boxes);
        assert_eq!(query([0., 0.], None), PointCheck::InsideSolid);
        assert_eq!(query([0., 0.], Some([1., 1.])), PointCheck::Legal);
        assert_eq!(placement(blast, [0., 0.], Some([0., 0.]), SegmentCheck::Pending,
            |_, _| panic!("the exact checked point needs no fresh axial witness")), PointCheck::Legal);
        assert_eq!(query([3.5, 0.], Some([0., 0.])), PointCheck::InsideSolid);
        assert_eq!(query([11., 0.], Some([11., 0.])), PointCheck::OutsideBlast);
    }

    #[test]
    fn mapped_surface_allowance_checks_points_starts_and_the_whole_inside_interval() {
        let wall = [
            [[0., -5.], [2., -5.]], [[2., -5.], [2., 5.]],
            [[2., 5.], [0., 5.]], [[0., 5.], [0., -5.]],
        ];
        let shallow = [0.000_99, 0.];
        let deep = [0.001_01, 0.];
        assert_eq!(mapped(&wall, shallow, shallow), SegmentCheck::Clear);
        assert_eq!(mapped(&wall, deep, deep), SegmentCheck::Unread);
        assert_eq!(mapped(&wall, shallow, [-1., 0.]), SegmentCheck::Clear);
        assert_eq!(mapped(&wall, [-1., -2.], shallow), SegmentCheck::Clear);
        assert_eq!(mapped(&wall, [-1., 0.], deep), SegmentCheck::Clipped([0., 0.]));
        // Both ends are shallow, but the intervening path crosses the body.
        assert!(!mapped(&wall, shallow, [1.999_01, 0.]).is_clear());
        assert_eq!(mapped(&wall, [-0.000_5, 4.999_5], [0.000_5, 5.000_5]), SegmentCheck::Clear);
        assert_eq!(mapped(&wall, [-0.5, 4.999_1], [0.5, 4.999_1]), SegmentCheck::Clear);
        assert!(!mapped(&wall, [-0.5, 4.998_9], [0.5, 4.998_9]).is_clear());
    }

    // Copied f32 ends reconstructed from the two logged L3 t/u pairs.
    // They reproduce both logged pairs when the exact t/u values are
    // rounded to the diagnostic's f32 transport.
    fn measured_l3() -> Line {
        Line {
            ends: [
                Vec2 { x: -79.985_6, y: -8.318_714 },
                Vec2 { x: -64.394_71, y: -25.111 },
            ],
            normal: Vec2 { x: -0.733, y: -0.681 },
            floor: false, wall: false, ..edge(0)
        }
    }

    fn paired_surface(from: Point, to: Point, line: Line) -> SegmentCheck {
        native([[-240., -140.], [240., 192.]], from, to, |a, b| {
            if [a, b] == [from, to] || [a, b] == [to, from] {
                contact_for_span(a, b, line, |_, _| None)
            } else {
                Ok(None)
            }
        })
    }

    #[test]
    fn btt_terrain_measured_l3_endpoint_pairs_allow_only_the_certified_leg() {
        let line = measured_l3();
        for (from, to) in [
            ([-80., -9.3], [-79.047_165, -9.329_473_5]),
            ([-80., -9.], [-79.362_59, -8.989_74]),
        ] {
            assert_eq!(paired_surface(from, to, line), SegmentCheck::Clear, "{from:?} to {to:?}");
        }
    }

    // Native Battlefield COL_00_Floor01, in copied asset order. The top
    // has three separate collinear faces; include its short edges too.
    fn battlefield_cursor_vertices() -> [Point; 10] {
        [
            [41.416_157, -40.118_07], [-41.396_2, -40.098_976],
            [-64.394_71, -25.111], [-79.985_6, -8.318_714],
            [-79.985_6, 0.000_259_507_94], [-74.985_6, 0.000_259_507_94],
            [74.989_3, 0.000_259_507_94], [79.989_3, 0.000_259_507_94],
            [79.989_3, -8.318_714], [64.387_29, -25.103_106],
        ]
    }

    fn battlefield_cursor_outline() -> [Segment; 10] {
        let points = battlefield_cursor_vertices();
        core::array::from_fn(|i| [points[i], points[(i + 1) % points.len()]])
    }

    fn battlefield_cursor_face(index: usize) -> Line {
        let outline = battlefield_cursor_outline();
        let normals = [
            [-0.000_230_552_09, -1.], [-0.545_985_3, -0.837_794_8],
            [-0.732_835_77, -0.680_405_56], [-1., 0.],
            [0., 1.], [0., 1.], [0., 1.], [1., 0.],
            [0.732_434_2, -0.680_837_87], [0.547_131_24, -0.837_046_8],
        ];
        let v = |[x, y]: Point| Vec2 { x, y };
        Line {
            id: index + 1,
            ends: outline[index].map(v),
            normal: v(normals[index]),
            floor: (4..=6).contains(&index),
            wall: index == 3 || index == 7,
            passable: false,
        }
    }

    fn battlefield_cursor_cast(a: Point, b: Point, face: Line) -> Result<Option<RayContact>, Unread> {
        contact_for_span(a, b, face, |_, _| panic!("the modeled cast hits a finite face interior"))
    }

    const BATTLEFIELD_CURSOR_BLAST: [Point; 2] = [[-240., -140.], [240., 192.]];

    fn replay_battlefield_outward_stick(start: Point, end: Point, stick: Point, expire: bool) {
        use crate::model::btt::{Btt, Pad};

        let blast = BATTLEFIELD_CURSOR_BLAST;
        let slope = battlefield_cursor_face(2);
        let outline = battlefield_cursor_outline();
        let cast = |a, b| battlefield_cursor_cast(a, b, slope);
        let forward = cast(start, end).unwrap().unwrap();
        let reverse = cast(end, start).unwrap().unwrap();
        assert!(forward.before && !forward.after && (NATIVE_START..0.0).contains(&forward.t));
        assert!(reverse.after && !reverse.before && (1.0..=NATIVE_END).contains(&reverse.t));
        let mut remembered = crate::model::edge_juggle::perfect::CursorLines::EMPTY;
        remembered.remember(forward.ends);
        assert_eq!(remembered.clip(start, end), end);

        for warm in [false, true] {
            let mut mode = Btt::IDLE;
            mode.sense(Some(blast), 0.0);
            mode.enter(0);
            mode.close_menu(true, true);
            let entry = [start[0] - 1.0, start[1]];
            let inside = [start[0] + 1.0, start[1]];
            mode.resolve_cursor_move_with_rest(|_| Some((entry, None)), |_, _, _| panic!("no movement queued"));
            mode.feed_snap_cursor(Pad { stick: [1., 0.], ..Pad::default() }, [0.; 2], false,
                |_, _, _| None, |_, _| unreachable!());
            mode.resolve_cursor_move_with_rest(|_| unreachable!(), |from, to, resting| {
                assert_eq!(resting, None);
                assert_eq!([from, to], [entry, inside]);
                // A genuine entering L3 cast from the air side produces the
                // actual rounded hardware coordinate. Any new slide leg is unread.
                let stopped = cursor_trace_with_rest(blast, from, to, resting, &mut |a, b| {
                    if [a, b] == [from, to] { cast(a, b) } else { Err(Unread) }
                });
                assert_eq!(stopped, Some((start, Some(forward.ends))));
                stopped
            });
            assert_eq!(mode.draw_cursor(), Some(start));
            if expire {
                mode.cursor_epoch(1);
                mode.resolve_cursor_move_with_rest(|_| Some((start, None)), |_, _, _| panic!("no movement queued"));
            }

            let clip = |_, from, to| warm.then(|| {
                crate::model::edge_juggle::perfect::stop_cursor(&outline, from, to)
            });
            // One poll of each stick leased for 147 ms in the native receipts.
            let pad = Pad { stick, ..Pad::default() };
            mode.feed_snap_cursor(pad, [0.; 2], false, clip, |_, _| {
                panic!("the retreat did not hold a snap shoulder")
            });
            assert_eq!(mode.draw_cursor(), Some(start), "draw waits for the real pass");
            mode.resolve_cursor_move_with_rest(|_| panic!("the last displayed point is certified"), |from, to, resting| {
                assert_eq!(resting, (!expire).then_some(forward.ends));
                assert_eq!([from, to], [start, end]);
                assert_eq!(clip(0, from, to).unwrap_or(to), end);
                cursor_trace_with_rest(blast, from, to, resting, &mut |a, b| {
                    if [a, b] == [from, to] { return cast(a, b); }
                    assert_eq!([a, b], [to, from]);
                    Ok(None)
                })
            });
            let expected = if expire { start } else { end };
            assert_eq!(mode.draw_cursor(), Some(expected), "outward retreat, warm={warm}, stick={stick:?}");
        }
    }

    #[test]
    fn battlefield_cached_stops_record_the_native_underside_face() {
        use crate::model::edge_juggle::perfect::stop_cursor_with_face;
        // Native placement-poll registers from the three consecutive L3 stops on Yoga.
        // The pass returned u=0.06833046 on L3, measured from the lip.
        // Preserve its native endpoint order in the f32 Tech projection.
        let mut outline = battlefield_cursor_outline();
        outline[2].reverse();
        let face = solid_face(battlefield_cursor_face(2));
        let point = |bits: u64| [f32::from_bits((bits >> 32) as u32), f32::from_bits(bits as u32)];
        for (from, requested, stopped) in [
            (0xc29df6c9c1186004, 0xc29b0863c1029a58, 0xc29dd72ec117754b),
            (0xc29dd72ec117754b, 0xc29ae8c8c101afa0, 0xc29dd72ec117754f),
            (0xc29dd72ec117754f, 0xc29ae8c8c101afa4, 0xc29dd72ec1177550),
        ] {
            assert_eq!(stop_cursor_with_face(&outline, point(from), point(requested)), (point(stopped), face));
        }
    }

    #[test]
    fn battlefield_underside_contact_allows_the_recorded_outward_stick() {
        for expired in [false, true] {
            replay_battlefield_outward_stick(
                [-78.922_16, -9.464_111], [-80.602_16, -10.749_461], [-0.84, -0.642_674_74], expired,
            );
        }
    }

    #[test]
    fn battlefield_underside_xps_replays_all_three_observed_npad_strokes() {
        let start = [-78.920_61, -9.465_778];
        // XPS Npad active samples, prior to each observed release to zero.
        // Model the normalized float axes from these sampled integer words.
        for (raw, end) in [
            ([-26_023_i16, -19_910], [-80.508_97, -10.681_025_5]),
            ([0, -32_767], [start[0], -11.465_778]),
            ([-32_767, 0], [-80.920_61, start[1]]),
        ] {
            let stick = raw.map(|axis| f32::from(axis) / f32::from(i16::MAX));
            replay_battlefield_outward_stick(start, end, stick, false);
        }
    }

    fn assert_battlefield_face_slide(index: usize, start: Point, stick: Point, direction: f64) {
        use crate::model::btt::{Btt, Pad};
        use crate::model::edge_juggle::perfect::stop_cursor_with_face;

        let outline = battlefield_cursor_outline();
        let ends = outline[index];
        let face = battlefield_cursor_face(index);
        let [a, b] = ends.map(wide);
        let edge = delta(b, a);
        for warm in [true, false] {
            let mut mode = Btt::IDLE;
            mode.sense(Some(BATTLEFIELD_CURSOR_BLAST), 0.0);
            mode.enter(0);
            mode.close_menu(true, true);
            mode.resolve_cursor_move_with_rest(|_| Some((start, Some(ends))), |_, _, _| unreachable!());
            let mut mapped = None;
            let mut certified = None;
            mode.feed_snap_cursor_with_faces(Pad { stick, ..Pad::default() }, [0.; 2], false,
                |_, x, y| { let m = warm.then(|| stop_cursor_with_face(&outline, x, y)); mapped = Some((x,y,m)); m }, |_, _| unreachable!());
            mode.resolve_cursor_move_with_rest(|_| unreachable!(), |from, to, rest| {
                let result = cursor_step_with_face(BATTLEFIELD_CURSOR_BLAST, from, to, rest, &mut |x, y, omit| {
                    let [det, t, u] = battlefield_native_parameters(x, y, ends);
                    if det == 0. || !(NATIVE_START..=NATIVE_END).contains(&f64::from(t)) || !(0.0..=1.0).contains(&u) {
                        return Ok(None);
                    }
                    if omit == Some(ends) { return Ok(None); }
                    contact_for_span(x, y, face, |_, end| {
                        let adjacent = (index + if end == 0 { outline.len() - 1 } else { 1 }) % outline.len();
                        Some(battlefield_cursor_face(adjacent))
                    })
                });
                certified = Some((from,to,rest,result));
                result
            });
            let at = mode.draw_cursor().unwrap();
            let travel = delta(wide(at), wide(start));
            assert!(direction * (travel[0] * edge[0] + travel[1] * edge[1]) > 0.,
                "face {index}, {start:?} -> {at:?}, stick {stick:?}, warm {warm}, mapped {mapped:?}, pass {certified:?}");
            assert!(depth_within_cap(ends, true, at));
        }
    }

    #[test]
    fn battlefield_face_slide_trial_underside() {
        assert_battlefield_face_slide(0, [-34.13354, -40.10065], [-0.84, 0.36023], 1.);
    }

    #[test]
    fn battlefield_face_slide_ends_at_a_second_face_or_releases_at_a_convex_end() {
        use crate::model::btt::{Btt, Pad};
        use crate::model::edge_juggle::perfect::stop_cursor_with_face;

        for blocker in [true, false] {
            let (start, floor) = if blocker {
                ([1.5, 0.], [[0., 0.], [4., 0.]])
            } else {
                ([3.5, 2.], [[2., 2.], [4., 2.]])
            };
            let mut mode = Btt::IDLE;
            mode.sense(Some(BLAST), 0.);
            mode.enter(0);
            mode.close_menu(true, true);
            mode.resolve_cursor_move_with_rest(|_| Some((start, Some(floor))), |_, _, _| unreachable!());
            let mut poll = || {
                mode.feed_snap_cursor_with_faces(Pad { stick: [0.8, -0.5], ..Pad::default() }, [0.; 2], false,
                    |_, a, b| (!blocker).then(|| stop_cursor_with_face(&BODY, a, b)), |_, _| unreachable!());
                mode.resolve_cursor_move_with_rest(|_| unreachable!(), |from, to, rest| {
                    cursor_trace_with_rest(BLAST, from, to, rest, &mut fixture)
                });
                mode.draw_cursor().unwrap()
            };
            if blocker {
                assert_eq!(poll(), [2., 0.], "the native cast finds the distinct wall");
            } else {
                assert_eq!(poll(), [4., 2.]);
                assert_eq!(poll(), [5.6, 1.], "leave the finite floor around its convex end");
            }
        }
    }

    #[test]
    fn battlefield_face_slide_strict_departure_can_end_inside_the_certified_sliver() {
        use crate::model::btt::{Pad, placing_motion};
        let ends = battlefield_cursor_outline()[1];
        let face = battlefield_cursor_face(1);
        let from = [-45.169392, -37.64001];
        let stick = [0.5445666, -0.3548914];
        let motion = placing_motion(&Pad { stick, ..Pad::default() }, 0, &mut 0);
        let to = core::array::from_fn(|i| from[i] + motion[i]);
        let [a, b] = ends.map(wide);
        let edge = delta(b, a);
        let side = |point| cross(edge, delta(wide(point), a));
        assert!(side(from) < side(to) && side(to) < 0. && depth_within_cap(ends, true, from));
        let mut cast = |x, y, omit| {
            let [det, t, u] = battlefield_native_parameters(x, y, ends);
            let window = NATIVE_START as f32..=NATIVE_END as f32;
            if det.abs() < f32::EPSILON || !window.contains(&t) || !window.contains(&u) || omit == Some(ends) {
                return Ok(None);
            }
            battlefield_cursor_cast(x, y, face)
        };
        assert!(matches!(cast(from, to, None), Ok(None)));
        assert!(cast(to, from, None).is_err(), "the reverse raw face reconstructs behind its origin");
        let result = cursor_step_with_face(BATTLEFIELD_CURSOR_BLAST, from, to, Some(ends), &mut cast);
        assert_eq!(result, Some((to, None)));
    }

    #[test]
    fn battlefield_face_slide_open_span_checks_reverse_and_redirected_legs() {
        let floor = [[0., 0.], [4., 0.]];
        let from = [1., 0.000_01];
        let to = [3., 0.];
        assert_eq!(nonblocking_resting_face(from, to, Some(floor)), Some(floor));
        assert_eq!(nonblocking_resting_face(from, [3., -f32::MIN_POSITIVE], Some(floor)), None);
        assert!(!departure_span(from, to, from, [2., 1.]));
        let mut reverse = false;
        let result = cursor_step_with_face(BLAST, from, to, Some(floor), &mut |a, b, omit| {
            if [a, b] == [from, to] {
                assert_eq!(omit, Some(floor));
                return Ok(None); // the raw ray returned this same resting face
            }
            reverse |= [a, b] == [to, from];
            fixture(a, b) // a different wall crosses the projected leg at x=2
        });
        assert!(reverse);
        assert!(result.is_none_or(|(at, _)| at[0] <= 2.));
    }

    #[test]
    fn battlefield_face_slide_both_directions_on_every_face() {
        for (index, ends) in battlefield_cursor_outline().into_iter().enumerate() {
            let [a, b] = ends.map(wide);
            let edge = delta(b, a);
            let tangent = edge.map(|x| x / edge[0].hypot(edge[1]));
            for fraction in [0.05, 0.50, 0.95] {
                let start = core::array::from_fn(|i| (a[i] + fraction * edge[i]) as f32);
                for sign in [-1., 1.] {
                    let inward = [tangent[1], -tangent[0]];
                    let stick = core::array::from_fn(|i| (0.36 * inward[i] + sign * 0.84 * tangent[i]) as f32);
                    assert_battlefield_face_slide(index, start, stick, sign);
                }
            }
        }
    }

    #[test]
    fn battlefield_outward_retreat_on_all_finite_faces_and_near_both_ends() {
        use crate::model::btt::{Pad, placing_motion};
        use crate::model::edge_juggle::perfect::{CursorLines, stop_cursor};

        let outline = battlefield_cursor_outline();
        for (index, ends) in outline.into_iter().enumerate() {
            let face = battlefield_cursor_face(index);
            let [a, b] = ends.map(wide);
            let edge = delta(b, a);
            assert_eq!(signed_edge(face).unwrap(), edge, "copied face {index} must point air-left");
            let length = edge[0].hypot(edge[1]);
            let tangent = edge.map(|axis| axis / length);
            let outward = [-tangent[1], tangent[0]];
            let normal = wide(world(face.normal));
            let dot = |x: Wide, y: Wide| x[0] * y[0] + x[1] * y[1];
            assert!(dot(normal, outward) > 0.9999, "asset normal {index}");

            let mut remembered = CursorLines::EMPTY;
            remembered.remember(ends);
            // A mathematically exact tangent can be represented by the two
            // copied ends even when an interior f32 point rounds off the line.
            let [start, end] = ends;
            assert_eq!(cross(edge, delta(wide(end), wide(start))), 0.0);
            assert_eq!(battlefield_native_parameters(start, end, ends)[0], 0.0);
            assert_eq!(stop_cursor(&outline, start, end), end, "tangent, face {index}");
            let slide = cursor_trace_with_rest(BATTLEFIELD_CURSOR_BLAST, start, end, Some(ends), &mut |_, _| Ok(None));
            assert_eq!(slide, Some((end, None)), "tangent, face {index}");

            for fraction in [0.05_f64, 0.5, 0.95] {
                let point = |distance: f64| -> Point {
                    core::array::from_fn(|i| (a[i] + fraction * edge[i] + distance * outward[i]) as f32)
                };
                let approach = point(1.0);
                let inside = point(-1.0);
                let hit = battlefield_cursor_cast(approach, inside, face).unwrap().unwrap();
                let stopped = contact_point(approach, inside, hit);
                // Check the actual rounded stop and a nearby air-side stop
                // for which native endpoint ranking may still return the face.
                for from in [stopped, point(0.000_008)] {
                    let inward = delta(wide(inside), wide(from));
                    assert!(dot(outward, inward) < 0.0, "inward, face {index} at {fraction}");
                    let toward_solid = cursor_trace_with_rest(
                        BATTLEFIELD_CURSOR_BLAST, from, inside, Some(ends), &mut |x, y| {
                            // Yield the real entering face for the original leg.
                            // A further slide remains unread in this fixture.
                            if [x, y] == [from, inside] { battlefield_cursor_cast(x, y, face) }
                            else { Err(Unread) }
                        },
                    );
                    let (at, contact) = toward_solid.expect("inward movement must retain its certified stop");
                    assert_eq!(contact, Some(ends));
                    assert_ne!(at, inside);
                    assert!(depth_within_cap(ends, true, at), "inward depth, face {index} at {fraction}");

                    for side in [-0.6_f64, 0.0, 0.6] {
                        let label = || format!("face={index} fraction={fraction} tangent={side}");
                        let stick = core::array::from_fn(|i| (0.8 * (outward[i] + side * tangent[i])) as f32);
                        let pad = Pad { stick, ..Pad::default() };
                        let motion = placing_motion(&pad, 0, &mut 0);
                        let to: Point = core::array::from_fn(|i| from[i] + motion[i]);
                        let travel = delta(wide(to), wide(from));
                        assert!(dot(outward, travel) > 0.0, "{}", label());
                        if side != 0.0 {
                            assert!(dot(tangent, travel) * side > 0.5, "{}", label());
                        }
                        assert_eq!(stop_cursor(&outline, from, to), to, "{}", label());
                        assert_eq!(remembered.clip(from, to), to, "{}", label());

                        let cast = |x, y| battlefield_cursor_cast(x, y, face);
                        let before = cast(from, to).unwrap().unwrap();
                        let after = cast(to, from).unwrap().unwrap();
                        assert!(before.before && !before.after && (NATIVE_START..=0.0).contains(&before.t), "{}", label());
                        assert!(after.after && !after.before && (1.0..=NATIVE_END).contains(&after.t), "{}", label());
                        for reverse in [Some(after), None] {
                            let resolved = cursor_trace_with_rest(
                                BATTLEFIELD_CURSOR_BLAST, from, to, Some(ends), &mut |x, y| {
                                    if [x, y] == [from, to] { return cast(x, y); }
                                    assert_eq!([x, y], [to, from]);
                                    Ok(reverse)
                                },
                            );
                            assert_eq!(resolved.map(|(point, _)| point), Some(to), "{}", label());
                        }
                    }
                }
            }
        }
    }

    // Reproduce the parameter admission in stock 13.0.5 main+0x526934.
    // The native wrapper first reconstructs the endpoint from a float delta.
    fn battlefield_native_parameters(from: Point, to: Point, ends: Segment) -> [f32; 3] {
        let difference = |a: Point, b: Point| [a[0] - b[0], a[1] - b[1]];
        let cross32 = |a: Point, b: Point| a[0] * b[1] - a[1] * b[0];
        let displacement = difference(to, from);
        let end = [from[0] + displacement[0], from[1] + displacement[1]];
        let ray = difference(end, from);
        let edge = difference(ends[1], ends[0]);
        let offset = difference(ends[0], from);
        let det = cross32(ray, edge);
        [det, cross32(offset, edge) / det, cross32(offset, ray) / det]
    }

    #[test]
    fn battlefield_nearly_tangent_outward_retreat_respects_native_parameter_admission() {
        use crate::model::edge_juggle::perfect::{CursorLines, stop_cursor};

        let outline = battlefield_cursor_outline();
        let window = NATIVE_START as f32..=NATIVE_END as f32;
        for (index, ends) in outline.into_iter().enumerate() {
            let face = battlefield_cursor_face(index);
            let [a, b] = ends.map(wide);
            let edge = signed_edge(face).unwrap();
            let length = edge[0].hypot(edge[1]);
            let tangent = edge.map(|q| q / length);
            let outward = [-tangent[1], tangent[0]];
            let from: Point = core::array::from_fn(|i| {
                (f64::midpoint(a[i], b[i]) + 0.000_008 * outward[i]) as f32
            });
            let gap = cross(edge, delta(wide(from), a)) / length;
            assert!(gap > 0.0 && gap < MAX_INWARD_DEPTH, "face {index}");

            let mut remembered = CursorLines::EMPTY;
            remembered.remember(ends);
            for admitted in [true, false] {
                // Orient each long tangential leg within blast bounds. The
                // reverse t/u can round differently depending on the direction.
                let along = match (admitted, index) {
                    (true, 1 | 8) | (_, 6 | 7) => -165.0,
                    _ => 165.0,
                };
                let nominal_t = if admitted { 0.000_007_5 } else { 0.000_025 };
                let to: Point = core::array::from_fn(|i| {
                    (f64::from(from[i]) + along * tangent[i] + gap / nominal_t * outward[i]) as f32
                });
                let ray = delta(wide(to), wide(from));
                let travel = ray[0].hypot(ray[1]);
                let perpendicular = cross(edge, ray) / length;
                assert!(perpendicular > 0.0 && perpendicular / travel < 0.01, "face {index}");
                assert!(in_blast(BATTLEFIELD_CURSOR_BLAST, to), "face {index}");
                assert_eq!(stop_cursor(&outline, from, to), to, "face {index}");
                assert_eq!(remembered.clip(from, to), to, "face {index}");

                // Perpendicular separation and ray distance behind the start
                // differ by the inverse sine of the angle to the face.
                let ray_excess = gap * travel / perpendicular;
                assert!(ray_excess > MAX_INWARD_DEPTH, "face {index}: {ray_excess}");

                // Validate both endpoint orders, including the observed L3
                // order in the native diagnostic. Keep u inside on both rays
                // so this fixture discriminates the t-window alone.
                for order in [ends, [ends[1], ends[0]]] {
                    let [f_det, f_t, f_u] = battlefield_native_parameters(from, to, order);
                    let [r_det, r_t, r_u] = battlefield_native_parameters(to, from, order);
                    assert!(f_det.abs() >= f32::EPSILON && r_det.abs() >= f32::EPSILON, "face {index}");
                    assert!((0.0..1.0).contains(&f_u) && (0.0..1.0).contains(&r_u), "face {index}");
                    if admitted {
                        assert!(f_t < 0.0 && r_t > 1.0 && window.contains(&f_t) && window.contains(&r_t),
                            "face {index}: forward {f_t}, reverse {r_t}");
                    } else {
                        assert!(f_t < *window.start() && r_t > *window.end(),
                            "face {index}: forward {f_t}, reverse {r_t}");
                    }
                }

                let mut cast = |x, y| {
                    assert!([x, y] == [from, to] || [x, y] == [to, from]);
                    let [det, t, u] = battlefield_native_parameters(x, y, ends);
                    if det.abs() < f32::EPSILON || !window.contains(&t) || !window.contains(&u) {
                        // No native line enters ranking outside either window.
                        return Ok(None);
                    }
                    let hit = battlefield_cursor_cast(x, y, face)?.unwrap();
                    if x == from {
                        assert!(hit.before && !hit.after && hit.t < 0.0, "face {index}");
                    } else {
                        assert!(hit.after && !hit.before && hit.t > 1.0, "face {index}");
                    }
                    Ok(Some(hit))
                };
                let result = cursor_trace_with_rest(BATTLEFIELD_CURSOR_BLAST, from, to, Some(ends), &mut cast);
                assert_eq!(result.map(|(at, _)| at), Some(to), "face {index}, native admitted={admitted}");
            }
        }
    }

    #[test]
    fn battlefield_outward_retreat_stops_for_a_distinct_solid_in_the_span() {
        let start = [-78.922_16, -9.464_111];
        let end = [-80.602_16, -10.749_461];
        let slope = battlefield_cursor_face(2);
        let blast = BATTLEFIELD_CURSOR_BLAST;

        // A thin disconnected rectangle across the segment. Starting and
        // ending points are outside its east and west walls respectively.
        let east = -80.2;
        let west = -80.4;
        let wall = |x, normal, id| Line {
            id,
            ends: [Vec2 { x, y: -11. }, Vec2 { x, y: -9. }],
            normal: Vec2 { x: normal, y: 0. },
            floor: false, wall: true, ..slope
        };
        let enter_forward = wall(east, 1., 20);
        let enter_reverse = wall(west, -1., 21);
        assert!(start[0] > east && end[0] < west);
        let from_right = battlefield_cursor_cast(start, end, enter_forward).unwrap().unwrap();
        let from_left = battlefield_cursor_cast(end, start, enter_reverse).unwrap().unwrap();
        assert!(in_span(from_right) && from_right.after && !from_right.before);
        assert!(in_span(from_left) && from_left.after && !from_left.before);
        assert!(!same_surface(from_right, from_left));

        // Model the outward face winning the forward ranking at native t<0,
        // but the reverse ray encountering the actual obstruction first.
        let mut queried = false;
        let mut cast = |a, b| {
            if [a, b] == [start, end] { return battlefield_cursor_cast(a, b, slope); }
            if [a, b] == [end, start] { queried = true; return Ok(Some(from_left)); }
            // If the existing split scan asks for a shorter leg, use the
            // first actual rectangle crossing, with no synthetic blocker.
            let mut contacts = [None; 2];
            for (slot, line) in contacts.iter_mut().zip([enter_forward, enter_reverse]) {
                if (a[0].min(b[0])..=a[0].max(b[0])).contains(&line.ends[0].x) && a[0] != b[0] {
                    *slot = battlefield_cursor_cast(a, b, line)?.filter(|hit| in_span(*hit));
                }
            }
            Ok(contacts.into_iter().flatten().min_by(|x, y| x.t.total_cmp(&y.t)))
        };
        let resolved = cursor_trace_with_rest(blast, start, end, Some(slope.ends.map(world)), &mut cast);
        assert!(queried, "the copied slope cannot decide whether the outward span is clear");
        assert!(resolved.is_none_or(|(at, _)| at[0] >= east), "crossed disconnected solid: {resolved:?}");

        // A direct ordinary entering contact must also stop or slide.
        let mut cast = |a, b| battlefield_cursor_cast(a, b, enter_forward);
        let (at, face) = cursor_trace_step(blast, start, end, &mut cast).unwrap();
        assert!(at[0] >= east && at != end);
        assert_eq!(face, Some(from_right.ends));
    }

    #[test]
    fn battlefield_underside_signed_retreat_keeps_ambiguous_casts_strict() {
        let start = [-78.922_16, -9.464_111];
        let end = [-80.602_16, -10.749_461];
        let slope = battlefield_cursor_face(2);
        let blast = [[-240., -140.], [240., 192.]];
        let contact = |a, b| contact_for_span(a, b, slope, |_, _| unreachable!());

        let resting = slope.ends.map(world);
        let moved = resting.map(|[x, y]| [x + 1., y]);
        for prior in [None, Some(moved), Some([resting[1], resting[0]])] {
            let mut cast = |a, b| if [a, b] == [start, end] { contact(a, b) } else { Ok(None) };
            assert_eq!(cursor_trace_with_rest(blast, start, end, prior, &mut cast), None);
            // The same unrelated face winning both rays does not establish rest.
            let mut paired = |a, b| contact(a, b);
            assert_eq!(cursor_trace_with_rest(blast, start, end, prior, &mut paired), None);
        }
        let mut cast = |a, b| if [a, b] == [start, end] { contact(a, b) } else { Err(Unread) };
        assert_eq!(cursor_trace_with_rest(blast, start, end, Some(resting), &mut cast), None);
        // A native reverse ray can hit another solid closer than L3.
        let obstruction = Line {
            ends: [Vec2 { x: -80., y: -11. }, Vec2 { x: -80., y: -9. }],
            normal: Vec2 { x: -1., y: 0. }, wall: true, ..slope
        };
        let mut cast = |a, b| {
            if [a, b] == [start, end] { contact(a, b) }
            else { contact_for_span(a, b, obstruction, |_, _| unreachable!()) }
        };
        assert_eq!(cursor_trace_with_rest(blast, start, end, Some(resting), &mut cast), None);

        // The same tolerated native endpoint pair cannot certify a saved path.
        let route = |a, b| {
            if [a, b] == [start, end] || [a, b] == [end, start] { contact(a, b) }
            else { Ok(None) }
        };
        assert_eq!(native(blast, start, end, route), SegmentCheck::Unread);
        assert_eq!(placement(blast, end, Some(start), SegmentCheck::Pending, route), PointCheck::Unread);
        let batch = CourseBatch {
            spans: [Some([start, end]), None],
            next: CourseCursor::default(),
            finished: true,
        };
        assert_eq!(batch.validate(&mut CourseCursor::default(), |a, b| native(blast, a, b, route)),
            CourseCheck::Reject, "the same span still refuses a loaded authored path");
    }

    #[test]
    fn btt_terrain_point_and_origin_allow_shallow_floor_but_refuse_deep_floor() {
        for (y, expected) in [
            (2., PointCheck::Legal),
            (1.999_001, PointCheck::Legal),
            (1.998_999, PointCheck::InsideSolid),
        ] {
            let at = [3., y];
            assert_eq!(point(BLAST, at, SegmentCheck::Pending, fixture), expected);
            assert_eq!(
                native(BLAST, at, [3., 6.], fixture),
                if expected == PointCheck::Legal { SegmentCheck::Clear } else { SegmentCheck::Unread },
            );
        }
    }


    #[test]
    fn btt_terrain_native_point_uses_finite_exit_geometry() {
        // Off-main polygon. At x=0, the only vertical contacts are the
        // short sloping roof segment and the floor at y=-5.
        let vertices = [
            [-5., -5.], [5., -5.], [5., 11.],
            [0.000_025, 11.], [-0.000_025, 10.], [-5., 10.],
        ];
        let ring: [Segment; 6] = core::array::from_fn(|i| {
            [vertices[i], vertices[(i + 1) % vertices.len()]]
        });
        let vec = |[x, y]: Point| Vec2 { x, y };
        let roof = Line {
            ends: ring[3].map(vec),
            normal: Vec2 { x: -1., y: 0.000_05 },
            ..edge(2)
        };
        let floor = Line { ends: ring[0].map(vec), ..edge(0) };
        let cast = |a: Point, b: Point| {
            let mut faces = [(-5., floor), (10.5, roof)];
            if b[1] < a[1] {
                faces.reverse();
            }
            let span = a[1].min(b[1])..=a[1].max(b[1]);
            faces.into_iter()
                .find(|(y, _)| span.contains(y))
                .map_or(Ok(None), |(_, face)| contact_for_span(a, b, face, |_, _| None))
        };
        let deep = [0., 0.];
        assert_eq!(mapped(&ring, deep, deep), SegmentCheck::Unread);
        // The roof plane is about 0.000525 away, but the exit is at y=10.5.
        let roof_hit = cast(deep, [0., 20.]).unwrap().unwrap();
        assert!(roof_hit.before && roof_hit.shallow_start);
        assert_eq!(roof_hit.t, 0.525);
        assert_eq!(point(BLAST, deep, SegmentCheck::Pending, cast), PointCheck::InsideSolid);
        assert_eq!(native(BLAST, deep, [0., 16.], cast), SegmentCheck::Unread);

        let shallow = [0., 10.499_5];
        let outside = [0., 16.];
        let exit = cast(shallow, outside).unwrap().unwrap();
        let entry = cast(outside, shallow).unwrap().unwrap();
        assert!(exit.before && entry.after && same_surface(exit, entry));
        assert_eq!(point(BLAST, shallow, SegmentCheck::Pending, cast), PointCheck::Legal);
        assert_eq!(native(BLAST, shallow, outside, cast), SegmentCheck::Clear);
    }

    #[test]
    fn btt_terrain_native_shallow_leg_uses_finite_exit_geometry() {
        let face = Line {
            ends: [Vec2 { x: 0., y: 0. }, Vec2 { x: 1., y: 0. }],
            ..edge(2)
        };
        let outside = [-1., 1. / 4096.];
        let past_face = [5., -3. / 4096.];
        let contact = contact_for_span(outside, past_face, face, |_, _| None).unwrap().unwrap();
        assert_eq!(contact.t, 0.25);
        assert!(contact.shallow_end);
        assert_eq!(paired_surface(outside, past_face, face), SegmentCheck::Clipped([0.5, 0.]));
        assert_eq!(paired_surface(past_face, outside, face), SegmentCheck::Unread);

        let above_face = [0., 1. / 4096.];
        let below_face = [0.75, -1. / 4096.];
        assert_eq!(paired_surface(above_face, below_face, face), SegmentCheck::Clear);
        assert_eq!(paired_surface(below_face, above_face, face), SegmentCheck::Clear);
    }

    #[test]
    fn btt_terrain_endpoint_pair_keeps_misses_and_mismatched_faces_strict() {
        let from = [-80., -9.];
        let to = [-79.362_59, -8.989_74];
        let face = measured_l3();
        let different = Line {
            ends: face.ends.map(|point| Vec2 { x: point.x + 0.000_001, y: point.y - 0.000_001 }),
            ..face
        };
        for forward in [None, Some(different)] {
            let outcome = native(BLAST.map(|p| p.map(|x| x * 10.)), from, to, |a, b| {
                if [a, b] == [from, to] {
                    forward.map_or(Ok(None), |line| contact_for_span(a, b, line, |_, _| None))
                } else if [a, b] == [to, from] {
                    contact_for_span(a, b, face, |_, _| None)
                } else {
                    Ok(None)
                }
            });
            assert_eq!(outcome, SegmentCheck::Unread);
        }
    }

    #[test]
    fn btt_terrain_endpoint_overshoot_exceeding_cap_is_still_unread_within_native_window() {
        let x = 1. / 512.;
        let line = Line {
            ends: [Vec2 { x, y: -1. }, Vec2 { x, y: 1. }],
            normal: Vec2 { x: -1., y: 0. }, ..edge(1)
        };
        let start = [-200., 0.];
        let end = [0., 0.];
        let front = contact_for_span(start, end, line, |_, _| None).unwrap().unwrap();
        let back = contact_for_span(end, start, line, |_, _| None).unwrap().unwrap();
        assert!(front.t > 1. && back.t < 0., "both returns are in the native tolerance window");
        assert_eq!(paired_surface(start, end, line), SegmentCheck::Unread);
    }

    #[test]
    fn btt_terrain_inward_depth_is_inclusive_at_exact_cap() {
        // The edge has length 125. The boundary point's signed area is
        // -0.125, for inward distance 0.001 with no f32 decimal rounding.
        let face = [[0., 0.], [44., 117.]];
        let boundary = [0.375, 1.];
        assert!(depth_within_cap(face, false, [boundary[0], 0.999_999_94]));
        assert!(depth_within_cap(face, false, boundary));
        assert!(!depth_within_cap(face, false, [boundary[0], 1.000_000_1]));
    }

    #[test]
    fn btt_terrain_native_shallow_face_and_corner_entry_preserve_deeper_clipping() {
        let short = 1. / 2048.;
        let deep = 1. / 512.;
        for (from, outside, shallow, inside, clipped) in [
            ([3., 3.], [3., 2.], [3., 2. - short], [3., 2. - deep], [3., 2.]),
            ([1., 3.], [2., 2.], [2. + short, 2. - short], [2. + deep, 2. - deep], [2., 2.]),
        ] {
            assert_eq!(native(BLAST, from, outside, fixture), SegmentCheck::Clear);
            assert_eq!(native(BLAST, from, shallow, fixture), SegmentCheck::Clear);
            assert_eq!(native(BLAST, from, inside, fixture), SegmentCheck::Clipped(clipped));
        }
    }

    #[test]
    fn btt_terrain_adjacent_face_graze_checks_both_crossings() {
        let shallow = 1. / 2048.;
        let deep = 1. / 256.;
        assert_eq!(native(BLAST, [1., 1. - shallow], [3., 3. - shallow], fixture), SegmentCheck::Clear);
        assert_eq!(
            native(BLAST, [1., 1. - deep], [3., 3. - deep], fixture),
            SegmentCheck::Clipped([2., 2. - deep]),
        );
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
    fn btt_terrain_mapped_endpoint_and_disconnected_native_contact_take_different_branches() {
        let from = [3., 6.];
        let requested = [3., 0.];
        let mapped_end = [3., 2.];
        assert_eq!(mapped(&BODY, from, requested), SegmentCheck::Clipped(mapped_end));
        assert_eq!(
            native(BLAST, from, mapped_end, fixture),
            SegmentCheck::Clear,
            "the native ray only reaches the mapped boundary at its destination",
        );

        let distant_main = BODY.map(|line| line.map(|[x, y]| [x + 10., y]));
        assert_eq!(mapped(&distant_main, from, requested), SegmentCheck::Clear);
        assert_eq!(
            native(BLAST, from, requested, fixture),
            SegmentCheck::Clipped(mapped_end),
            "the native ray must clip a solid omitted by the mapped outline",
        );
    }

    #[test]
    fn btt_terrain_non_corner_contact_needs_no_neighbour_and_vertex_requires_one() {
        let interior = contact([0., 0.], [3., 0.], edge(3), |_, _| {
            panic!("an interior contact read a neighbouring line")
        }).unwrap().unwrap();
        assert!(interior.corner.is_none());
        assert!(interior.after && !interior.before);
        assert_eq!(contact_point([0., 0.], [3., 0.], interior), [2., 0.]);

        let mut requested = None;
        let missing = contact([0., 4.], [4., 0.], edge(3), |line, end| {
            requested = Some((line.id, end));
            None
        });
        assert!(matches!(missing, Err(Unread)));
        assert_eq!(requested, Some((edge(3).id, 0)));
        let vertex = contact([0., 4.], [4., 0.], edge(3), |_, _| Some(edge(2)))
            .unwrap().unwrap();
        assert_eq!(vertex.corner, Some([2., 2.]));
        assert!(vertex.after && !vertex.before);
    }

    // Battlefield's mapped L3 endpoints are published to three decimals.
    // These fixtures model native line returns, which the release take did not record.
    fn battlefield_l3(from: Point, to: Point) -> Result<Option<RayContact>, Unread> {
        let line = Line {
            ends: [Vec2 { x: -79.986, y: -8.319 }, Vec2 { x: -64.395, y: -25.111 }],
            normal: Vec2 { x: -0.733, y: -0.681 },
            floor: false, wall: false, ..edge(0)
        };
        contact(from, to, line, |_, _| panic!("A6 hit the interior of L3"))
    }

    #[test]
    fn battlefield_l3_tenth_rounding_moves_the_two_observed_ends_to_opposite_sides() {
        let from = [-84.0, -9.989_74];
        let end: Point = [-78.434_135, -9.989_74];
        let rounded = end.map(|v| (v * 10.0).round() / 10.0);
        assert_eq!(rounded, [-78.4, -10.0]);
        let hit = battlefield_l3(from, rounded).unwrap().unwrap();
        assert!(hit.t > 0.0 && hit.t < 1.0 && hit.after && !hit.before && hit.corner.is_none());

        let other: Point = [-79.362_59, -8.989_74];
        let rounded = other.map(|v| (v * 10.0).round() / 10.0);
        assert_eq!(rounded, [-79.4, -9.0]);
        assert!(battlefield_l3([-84.0, other[1]], rounded).unwrap().is_none());
    }

    #[test]
    fn battlefield_l3_reverse_ray_return_behind_the_origin_yields_unread() {
        let blast = [[-240., -140.], [240., 190.]];
        let start = [-84., -8.989_74];
        let air = [-79.4, -9.0];
        assert_eq!(native(blast, start, air, |_, _| Ok(None)), SegmentCheck::Clear);
        // Some native queries can return an edge just behind the ray origin.
        // Feed that return only on the reversed span, after the forward miss.
        assert!(battlefield_l3(air, start).is_err());
        assert_eq!(native(blast, start, air, |a, b| {
            if a == air && b == start { battlefield_l3(a, b) } else { Ok(None) }
        }), SegmentCheck::Unread);
    }

    #[test]
    fn native_end_window_can_return_a_farther_wall_while_the_ray_crosses_a_nearer_one() {
        // 13.0.5 main+0x526974..0x5269dc ranks eligible lines by this
        // single-precision key and keeps the earlier candidate on equality.
        let start = [-100.0_f32, 0.0];
        let end = [0.0, 0.0];
        let key = |x: f32| {
            let t = (start[0] - x) / (start[0] - end[0]);
            t.clamp(0.0, 1.0) * 0.99
        };
        assert!(key(-80.0) < key(-20.0));
        let gap = 2_f32.powi(-20);
        assert_eq!(key(-gap), key(gap));

        let wall = |x| Line {
            ends: [Vec2 { x, y: -1.0 }, Vec2 { x, y: 1.0 }],
            normal: Vec2 { x: -1.0, y: 0.0 },
            floor: false, wall: true, ..edge(0)
        };
        let exact = |from, to, x| contact(from, to, wall(x), |_, _| unreachable!());
        assert!(exact(start, end, -gap).unwrap().unwrap().t < 1.0);
        assert!(exact(start, end, gap).unwrap().is_none());
        // The farther line ranked first on the forward cast and wins on the
        // reverse cast too: its negative t receives a native key of zero.
        let status = native([[-200., -20.], [200., 20.]], start, end, |from, to| {
            if from[0] == to[0] { Ok(None) } else { exact(from, to, gap) }
        });
        assert_eq!(status, SegmentCheck::Unread);
        // The actual native adapter preserves the two records. The nearer
        // wall can hide at most this fixture's gap, 2^-20 world units.
        assert_eq!(paired_surface(start, end, wall(gap)), SegmentCheck::Clear);

        // The shallow side of a known, almost parallel solid: 0.619846
        // units after first contact, but only 0.0000005084 inward.
        let from = [-2.5, -1.0];
        let a = [-69.541_86, -27.816_81];
        let b = [142.168_8, 56.867_653];
        let ring = |lift: f32| {
            let a = [a[0], a[1] + lift];
            let b = [b[0], b[1] + lift];
            let c = [b[0], -100.0];
            let d = [a[0], -100.0];
            [[a, b], [b, c], [c, d], [d, a]]
        };
        assert_eq!(mapped(&ring(0.0), from, end), SegmentCheck::Clear);
        assert_eq!(paired_surface(from, end, wall(gap)), SegmentCheck::Clear);
        assert_ne!(mapped(&ring(0.001_2), from, end), SegmentCheck::Clear);
    }

    #[test]
    fn btt_terrain_cold_cursor_moves_slides_and_rejects_unproved_starts() {
        assert_eq!(cursor_air_origin(BLAST, [3., 3.], &mut fixture), Some([3., 3.]));
        // Both faces are safe; the nearest witnessed approach in this
        // fixture is horizontal from the right.
        assert_eq!(cursor_air_origin(BLAST, [3., 0.], &mut fixture), Some([4., 0.]));
        assert_eq!(cursor_air_origin(BLAST, [3., 0.], &mut |_, _| Ok(None)), None);
        assert_eq!(
            cursor_step_from_air(BLAST, [0., 3.], [1., 4.], &mut |_, _| Ok(None)),
            Some([1., 4.]),
        );
        assert_eq!(
            cursor_step_from_air(BLAST, [2.2, 3.], [3.8, 1.5], &mut fixture),
            Some([3.8, 2.]),
        );
        assert_eq!(
            cursor_step_from_air(BLAST, [1., -1.], [3., 1.], &mut fixture),
            Some([2., 1.]),
        );
        assert_eq!(
            cursor_step_from_air(BLAST, [3., 3.], [3., 1.999_5], &mut fixture),
            Some([3., 2.]),
            "a physical cursor cannot seed the next native cast inside the face",
        );
        assert_eq!(cursor_step_from_air(BLAST, [0., 3.], [1., 4.], &mut |_, _| Err(Unread)), None);
    }

    #[test]
    fn btt_terrain_placement_requires_an_open_air_witness_without_an_outline() {
        let at = [3., 0.];
        let only_placement_origin_misses = |a, b| {
            if a == at { Ok(None) } else { fixture(a, b) }
        };
        assert_eq!(
            point(BLAST, at, SegmentCheck::Pending, only_placement_origin_misses),
            PointCheck::InsideSolid,
            "candidate-origin misses cannot override an entry from verified open air",
        );
        assert_eq!(
            point(BLAST, at, SegmentCheck::Pending, |_, _| Ok(None)),
            PointCheck::Unread,
            "even several misses do not prove a candidate-by-candidate open origin",
        );
        // A mapped exterior result pertains only to the main body; the
        // same native entry vetoes the point in this disconnected body.
        assert_eq!(
            point(BLAST, at, SegmentCheck::Clear, only_placement_origin_misses),
            PointCheck::InsideSolid,
        );
        // The exact entry on the full column cannot disappear merely
        // because all shorter legs were missed by the native reader.
        let full_axes_only = |a: Point, b: Point| {
            if a.into_iter().chain(b).any(|axis| axis.abs() == 20.) {
                fixture(a, b)
            } else {
                Ok(None)
            }
        };
        assert_eq!(
            point(BLAST, at, SegmentCheck::Pending, full_axes_only),
            PointCheck::InsideSolid,
        );
        for at in [[3., 3.], [3., -3.], [1., 0.], [8., 0.], [3., 2.], [3., 1.999_5]] {
            assert_eq!(
                point(BLAST, at, SegmentCheck::Pending, fixture),
                PointCheck::Legal,
                "a known approach remains open or within the surface allowance at {at:?}",
            );
        }
    }

    #[test]
    fn btt_terrain_point_admission_distinguishes_interior_boundary_and_blast() {
        assert_eq!(point(BLAST, [3., 0.], SegmentCheck::Pending, fixture), PointCheck::InsideSolid);
        let inside = [3., 0.];
        assert_eq!(point(BLAST, inside, mapped(&BODY, inside, inside), |_, _| Ok(None)),
            PointCheck::InsideSolid, "a native miss cannot admit the mapped body's interior");
        assert_eq!(point(BLAST, [3., 2.], SegmentCheck::Pending, fixture), PointCheck::Legal);
        assert_eq!(point(BLAST, [3., 2.01], SegmentCheck::Pending, fixture), PointCheck::Legal);
        assert_eq!(point(BLAST, [-2., 0.], SegmentCheck::Pending, fixture), PointCheck::Legal);
        let do_not_cast = |_, _| panic!("out-of-bounds points must not reach the solid ray");
        assert_eq!(
            point(BLAST, [21., 0.], SegmentCheck::Pending, do_not_cast),
            PointCheck::OutsideBlast,
        );
        assert_eq!(
            point(BLAST, [f32::NAN, 0.], SegmentCheck::Pending, do_not_cast),
            PointCheck::Unread,
        );
        assert_eq!(
            point(BLAST, [0., 0.], SegmentCheck::Pending, |_, _| Err(Unread)),
            PointCheck::Unread,
        );

    }

    #[test]
    fn btt_terrain_point_and_path_allow_through_platforms() {
        // The midpoint lies over the solid body. It provides the
        // air witness for the offstage point and the platform tip.
        let centered_blast = [[-14., -20.], [20., 20.]];
        for at in [[3., 5.], [2., 4.], [4., 6.], [3., 4.], [3., 6.], [1., 4.], [5., 6.]] {
            assert_eq!(point(centered_blast, at, SegmentCheck::Pending, fixture), PointCheck::Legal, "{at:?}");
        }
        for (from, to) in [([3., 4.], [3., 6.]), ([3., 6.], [3., 4.])] {
            assert_eq!(native(BLAST, from, to, fixture), SegmentCheck::Clear);
        }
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
