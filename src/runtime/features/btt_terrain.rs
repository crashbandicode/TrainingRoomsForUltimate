//! Path terrain adapters for controller poll and the live BTT fighter pass.

use core::cell::OnceCell;

use crate::model::btt::motion::SegmentCheck;
use crate::model::btt_terrain as geometry;
use crate::model::stage_geometry::{Point, Segment, Unread};
use crate::runtime::scene;

use geometry::CourseBatch;
pub(super) use geometry::{CourseCheck, CourseCursor, PointCheck};

use super::{
    egg_zone,
    stage_geometry::{self, FloorRay},
    states,
};

pub(super) fn mapped(stage: i32, from: Point, to: Point) -> SegmentCheck {
    if stage < 0 {
        return SegmentCheck::Unread;
    }
    egg_zone::with_main(stage, Some(SegmentCheck::Pending), |main| {
        geometry::mapped(main, from, to)
    })
    .unwrap_or(SegmentCheck::Pending)
}

struct NativeTerrain {
    blast: [Point; 2],
    ray: FloorRay,
}

impl NativeTerrain {
    fn solid(&self, from: Point, to: Point) -> Result<Option<geometry::RayContact>, Unread> {
        self.solid_except(from, to, None)
    }

    fn solid_except(
        &self, from: Point, to: Point, omit: Option<Segment>,
    ) -> Result<Option<geometry::RayContact>, Unread> {
        // The borrowed edge and its neighbour are consumed before another ray.
        unsafe { self.ray.solid_edge(from, to) }?
            .filter(|&edge| omit.is_none() || geometry::solid_face(edge) != omit)
            .map(|edge| geometry::contact_for_span(from, to, edge, stage_geometry::solid_neighbour))
            .transpose()
            .map(Option::flatten)
    }
}

/// This reader never outlives the real primary fighter callback that made it.
pub(super) struct LiveTerrain {
    fighter: usize,
    stage: i32,
    native: OnceCell<Option<NativeTerrain>>,
}

impl LiveTerrain {
    /// The caller is on an admitted real P1 pass and `fighter` is its live accessor.
    pub(super) unsafe fn new(fighter: usize, stage: i32) -> Self {
        Self {
            fighter,
            stage,
            native: OnceCell::new(),
        }
    }

    fn native(&self) -> Option<&NativeTerrain> {
        self.native.get_or_init(|| {
            if self.stage < 0
                || self.fighter == 0
                || !(scene::is_native_training() || scene::lobby_term())
            {
                return None;
            }
            let (blast, ray) = unsafe { (egg_zone::blast()?, FloorRay::new(self.fighter)?) };
            Some(NativeTerrain { blast, ray })
        })
        .as_ref()
    }

    pub(super) fn certify_placement_point(&self, at: Point, chain_from: Option<Point>) -> PointCheck {
        if states::is_loading() || !unsafe { super::tech_surfaces::guarded() } {
            return PointCheck::Unread;
        }
        let Some(native) = self.native() else {
            return PointCheck::Unread;
        };
        geometry::placement(
            native.blast,
            at,
            chain_from,
            mapped(self.stage, chain_from.unwrap_or(at), at),
            |a, b| native.solid(a, b),
        )
    }

    pub(super) fn cursor_origin(&self, at: Point) -> Option<(Point, Option<Segment>)> {
        let result = if states::is_loading() {
            None
        } else {
            self.native().and_then(|native| geometry::cursor_origin_with_face(native.blast, at, &mut |a, b| native.solid(a, b)))
        };
        #[cfg(feature = "diag")]
        self.observe_cursor(if result.is_some() { 1 } else { 0 }, at, at, result.map(|(at, _)| at));
        result
    }

    pub(super) fn cursor_step(&self, from: Point, to: Point, resting: Option<Segment>) -> Option<(Point, Option<Segment>)> {
        let omit = geometry::departing_face(from, to, resting);
        let result = if states::is_loading() {
            None
        } else {
            self.native().and_then(|native| geometry::cursor_trace_step(native.blast, from, to, &mut |a, b| {
                let omit = omit.filter(|_| geometry::departure_span(from, to, a, b));
                native.solid_except(a, b, omit)
            }))
        };
        #[cfg(feature = "diag")]
        self.observe_cursor(match result {
            Some((at, _)) if at == to => 3,
            Some(_) => 4,
            None => 2,
        }, from, to, result.map(|(at, _)| at));
        result
    }

    // Event 45 reports the origin or span checked on the primary fighter pass.
    // 0/1: no proven origin / witnessed origin. 2/3/4: unread / clear / stopped or slid.
    #[cfg(feature = "diag")]
    fn observe_cursor(&self, kind: u64, from: Point, to: Point, result: Option<Point>) {
        if crate::runtime::diag_reload::path_observing() {
            use crate::runtime::diag_reload::{pack_floats, path_event};
            path_event(45, kind, from, pack_floats(to), pack_floats(result.unwrap_or(from)));
        }
    }

    pub(super) fn segment(&self, from: Point, to: Point) -> SegmentCheck {
        let outcome = self.certify(from, to);
        #[cfg(feature = "diag")]
        if crate::runtime::diag_reload::path_observing() {
            use crate::runtime::diag_reload::{pack_floats, path_event};
            let kind = match outcome {
                SegmentCheck::Clear => 0, SegmentCheck::Clipped(_) => 1,
                SegmentCheck::Pending => 2, SegmentCheck::Unread => 3,
            };
            path_event(22, self.stage as u64, from, pack_floats(to), kind);
        }
        outcome
    }

    fn certify(&self, from: Point, to: Point) -> SegmentCheck {
        // The main outline can stop an entry but does not cover disconnected
        // solids. An otherwise clear span still needs the native query.
        let mapped_result = mapped(self.stage, from, to);
        #[cfg(feature = "diag")]
        let observe_mapped = |kind, end| {
            use crate::runtime::diag_reload::{pack_floats, path_event};
            path_event(42, kind, from, pack_floats(to), pack_floats(end));
        };
        let mapped_to = match mapped_result {
            SegmentCheck::Unread => {
                #[cfg(feature = "diag")]
                observe_mapped(3, to);
                return SegmentCheck::Unread;
            }
            SegmentCheck::Clipped(point) => {
                #[cfg(feature = "diag")]
                observe_mapped(1, point);
                point
            }
            SegmentCheck::Pending => {
                #[cfg(feature = "diag")]
                observe_mapped(2, to);
                to
            }
            SegmentCheck::Clear => {
                #[cfg(feature = "diag")]
                observe_mapped(0, to);
                to
            }
        };
        if states::is_loading() {
            #[cfg(feature = "diag")]
            observe_mapped(4, mapped_to);
            return SegmentCheck::Pending;
        }
        let Some(native) = self.native() else {
            #[cfg(feature = "diag")]
            observe_mapped(5, mapped_to);
            return SegmentCheck::Unread;
        };
        let status = geometry::native(native.blast, from, mapped_to, |a, b| native.solid(a, b));
        if status.is_clear() && mapped_to != to {
            #[cfg(feature = "diag")]
            observe_mapped(6, mapped_to);
            SegmentCheck::Clipped(mapped_to)
        } else {
            status
        }
    }

    pub(super) fn validate_loaded(
        &self,
        batch: CourseBatch,
        cursor: &mut CourseCursor,
    ) -> CourseCheck {
        batch.validate(cursor, |from, to| self.segment(from, to))
    }
}
