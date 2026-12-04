//! Path terrain adapters for controller poll and the live BTT fighter pass.

use core::cell::OnceCell;

use crate::model::btt::motion::SegmentCheck;
use crate::model::btt_terrain as geometry;
use crate::model::stage_geometry::Point;
use crate::runtime::scene;

use geometry::CourseBatch;
pub(super) use geometry::{CourseCheck, CourseCursor};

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
        let mapped_to = match mapped(self.stage, from, to) {
            SegmentCheck::Unread => return SegmentCheck::Unread,
            SegmentCheck::Clipped(point) => point,
            _ => to,
        };
        if states::is_loading() {
            return SegmentCheck::Pending;
        }
        let Some(native) = self.native.get_or_init(|| {
            if self.stage < 0
                || self.fighter == 0
                || !(scene::is_native_training() || scene::lobby_term())
            {
                return None;
            }
            let (blast, ray) = unsafe { (egg_zone::blast()?, FloorRay::new(self.fighter)?) };
            Some(NativeTerrain { blast, ray })
        }) else {
            return SegmentCheck::Unread;
        };
        let status = geometry::native(native.blast, from, mapped_to, |a, b| {
            // The borrowed edge and its neighbour are consumed before another ray.
            unsafe { native.ray.solid_edge(a, b) }?
                .map(|edge| geometry::contact(a, b, edge, stage_geometry::solid_neighbour))
                .transpose()
                .map(Option::flatten)
        });
        if status.is_clear() && mapped_to != to {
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
