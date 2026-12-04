//! Stage geometry reads shared by runtime features.
use crate::model::mashout::entry;
use crate::model::sites_mashout::{self, FLOOR_RAY, FLOOR_RAY_IMPL};
use crate::model::tech::discovery::{decode, far_end};
use crate::model::tech::surface::{Kind, Line, Source, Surfaces};
use crate::model::tech::Vec2;
use crate::runtime::game;

// This 13.0.5 ray reads and writes all 16 bytes of its Vector2f references.
#[repr(C, align(16))]
pub(super) struct RayPoint(pub(super) [f32; 4]);

type RayCast = unsafe extern "C" fn(usize, *const RayPoint, *const RayPoint, *mut RayPoint, bool) -> usize;

/// The game's floor ray. The one place its pointer is made; each caller passes its own admission first.
pub(super) unsafe fn native_ray(base: usize) -> RayCast { core::mem::transmute(base + FLOOR_RAY) }

/// The one invocation of the game's floor ray. The caller has passed its own admission and owns the hit buffer.
pub(super) unsafe fn cast(
    ray: RayCast, accessor: usize, origin: [f32; 2], delta: [f32; 2], platforms: bool, hit: &mut RayPoint,
) -> usize {
    ray(accessor, &RayPoint([origin[0], origin[1], 0., 0.]), &RayPoint([delta[0], delta[1], 0., 0.]), hit, platforms)
}

pub(super) struct FloorRay {
    accessor: usize,
    cast: RayCast,
}

impl FloorRay {
    /// Validate the exact borrowed-line and endpoint reader contract before any ray.
    pub(super) unsafe fn new(p1: usize) -> Option<Self> {
        if !sites_mashout::SITES.iter().filter(|site| sites_mashout::placement_floor(site))
            .all(|site| game::granted(site.offset) && game::read_window(site.offset) == site.guard)
        {
            return None;
        }
        let base = game::text_base();
        let ground = ((p1 + 0x58) as *const usize).read();
        if ground == 0 {
            return None;
        }
        let vtable = (ground as *const usize).read();
        if (vtable != base + 0x4f87560 && vtable != base + 0x4f6d8b0)
            || ((vtable + 0x668) as *const usize).read() != base + FLOOR_RAY_IMPL
        {
            return None;
        }
        let cast = native_ray(base);
        Some(Self { accessor: p1, cast })
    }

    /// The caller must consume the borrowed line on this game-thread pass.
    pub(super) unsafe fn borrowed_line(
        &self, x: f32, [top, bottom]: [f32; 2], platforms: bool,
    ) -> Option<usize> {
        if ![x, top, bottom].into_iter().all(f32::is_finite) || top <= bottom {
            return None;
        }
        let mut hit = RayPoint([0.; 4]);
        let line = cast(self.cast, self.accessor, [x, top], [0., bottom - top], platforms, &mut hit);
        (line != 0).then_some(line)
    }

    /// The native result is borrowed only until the next query. Copy its current geometry.
    pub(super) unsafe fn floor(&self, x: f32, limits: [f32; 2], platforms: bool) -> Option<entry::PlacementFloor> {
        let line = self.borrowed_line(x, limits, platforms)?;
        let flags = ((line + 0xc4) as *const u32).read();
        let normal_y = ((line + 0xa4) as *const f32).read();
        if !normal_y.is_finite() {
            return None;
        }
        if !crate::model::stage_geometry::is_placement_floor(flags, normal_y, platforms) {
            return None;
        }
        let vertices = ((line + 0x88) as *const [usize; 2]).read();
        if vertices.contains(&0) {
            return None;
        }
        let ends = vertices.map(|ptr| ((ptr + 0x10) as *const [f32; 2]).read());
        let stationary = ends == vertices.map(|ptr| ((ptr + 0x20) as *const [f32; 2]).read());
        Some(entry::PlacementFloor { ends, stationary, flags })
    }
}

use crate::model::stage_geometry::{is_placement_floor, Met, Point, Probe, Unread};

// Event 41 reports the borrowed-ray outcome, before model contact classification.
#[cfg(feature = "diag")]
fn observe_solid_ray(reason: u64, from: Point, to: Point, detail: Point) {
    use crate::runtime::diag_reload::{pack_floats, path_event};
    path_event(41, reason, from, pack_floats(to), pack_floats(detail));
}

impl FloorRay {
    /// Copy a solid contact on an arbitrary span while the native line is live.
    /// The native hit position is biased toward the origin.
    pub(super) unsafe fn solid_edge(&self, from: Point, to: Point) -> Result<Option<Line>, Unread> {
        // This reads more than the floor ray's placement contract.
        if !super::tech_surfaces::guarded() {
            #[cfg(feature = "diag")]
            observe_solid_ray(1, from, to, [0.; 2]);
            return Err(Unread);
        }
        let delta = [to[0] - from[0], to[1] - from[1]];
        if !from.into_iter().chain(to).chain(delta).all(f32::is_finite) || from == to {
            #[cfg(feature = "diag")]
            observe_solid_ray(2, from, to, delta);
            return Err(Unread);
        }
        let mut hit = RayPoint([0.; 4]);
        let id = cast(self.cast, self.accessor, from, delta, false, &mut hit);
        if id == 0 {
            #[cfg(feature = "diag")]
            observe_solid_ray(3, from, to, [0.; 2]);
            return Ok(None);
        }
        let line = FrameOutlineReader {
            #[cfg(feature = "diag")]
            observed_ray: Some([from, to]),
        }
        .frame_read_line(id)
        .ok_or(Unread)?;
        if line.passable {
            #[cfg(feature = "diag")]
            observe_solid_ray(4, from, to, [hit.0[0], hit.0[1]]);
            return Err(Unread);
        }
        #[cfg(feature = "diag")]
        observe_solid_ray(5, from, to, [hit.0[0], hit.0[1]]);
        Ok(Some(line))
    }

    /// The first line of any kind from `from` straight down or up to the height `to`, copied as world geometry.
    unsafe fn first(&self, [x, y]: Point, to: f32, platforms: bool) -> Result<Option<Met>, Unread> {
        if ![x, y, to].into_iter().all(f32::is_finite) || to == y {
            return Err(Unread);
        }
        let mut hit = RayPoint([0.; 4]);
        let line = cast(self.cast, self.accessor, [x, y], [0., to - y], platforms, &mut hit);
        if line == 0 {
            return Ok(None);
        }
        let flags = ((line + 0xc4) as *const u32).read();
        let normal_y = ((line + 0xa4) as *const f32).read();
        let vertices = ((line + 0x88) as *const [usize; 2]).read();
        if !normal_y.is_finite() || vertices.contains(&0) {
            return Err(Unread);
        }
        let ends = vertices.map(|ptr| ((ptr + 0x10) as *const [f32; 2]).read());
        Ok(Some(Met { ends, stand: is_placement_floor(flags, normal_y, true), through: flags & 0x2000 != 0 }))
    }
}

impl Probe for &FloorRay {
    fn first(&mut self, from: Point, to: f32, platforms: bool) -> Result<Option<Met>, Unread> {
        // A FloorRay can only be created after admitting the placement-floor reads.
        unsafe { FloorRay::first(self, from, to, platforms) }
    }
}

/// The stage for this pass of Player 1's frame, read by the placement ray. Never kept across frames.
pub(super) struct RayProbe(FloorRay);
impl RayProbe {
    pub(super) unsafe fn new(p1: usize) -> Option<Self> { FloorRay::new(p1).map(Self) }
}
impl Probe for RayProbe {
    fn first(&mut self, from: Point, to: f32, platforms: bool) -> Result<Option<Met>, Unread> {
        // SAFETY: built on this pass from the live Player 1 (`new`'s contract).
        unsafe { self.0.first(from, to, platforms) }
    }
}

#[derive(Default)]
struct FrameOutlineReader {
    #[cfg(feature = "diag")]
    observed_ray: Option<[Point; 2]>,
}

impl FrameOutlineReader {
    #[cfg(feature = "diag")]
    fn observe_decode_rejection(&self, reason: u64) {
        if let Some([from, to]) = self.observed_ray {
            observe_solid_ray(reason, from, to, [0.; 2]);
        }
    }

    fn frame_read_line(&mut self, id: usize) -> Option<Line> {
        // The id is a borrowed line from the guarded no-cull ray or its
        // checked next-line call. This reader is confined to one native pass.
        let aligned = |address: usize| address >= 0x10000 && address & 7 == 0 && address >> 47 == 0;
        if !aligned(id) {
            #[cfg(feature = "diag")]
            self.observe_decode_rejection(10);
            return None;
        }
        unsafe {
            let owner = ((id + 0x118) as *const usize).read();
            if !aligned(owner) {
                #[cfg(feature = "diag")]
                self.observe_decode_rejection(11);
                return None;
            }
            if ((owner + 8) as *const i64).read() == -1 {
                #[cfg(feature = "diag")]
                self.observe_decode_rejection(12);
                return None;
            }
            if ((id + 0x100) as *const u8).read() == 0 {
                #[cfg(feature = "diag")]
                self.observe_decode_rejection(13);
                return None;
            }
            let vertices = ((id + 0x88) as *const [usize; 2]).read();
            if !vertices.into_iter().all(aligned) {
                #[cfg(feature = "diag")]
                self.observe_decode_rejection(14);
                return None;
            }
            let ends = vertices.map(|ptr| {
                let [x, y] = ((ptr + 0x10) as *const [f32; 2]).read();
                Vec2 { x, y }
            });
            let [x, y] = ((id + 0xa0) as *const [f32; 2]).read();
            let line = decode(id, ends, Vec2 { x, y }, ((id + 0xc5) as *const u8).read());
            #[cfg(feature = "diag")]
            if line.is_none() {
                self.observe_decode_rejection(15);
            }
            line
        }
    }

    fn frame_next_line(&mut self, line: Line, end: usize) -> Option<(usize, usize)> {
        let shared = *line.ends.get(end)?;
        if self.frame_read_line(line.id)? != line {
            return None;
        }
        unsafe {
            const NEXT: usize = 0x15cbc60;
            if !game::granted(NEXT) {
                return None;
            }
            let call: extern "C" fn(usize, *const RayPoint) -> usize =
                std::mem::transmute(game::text_base() + NEXT);
            let id = call(line.id, &RayPoint([shared.x, shared.y, 0.0, 0.0]));
            let next = self.frame_read_line(id)?;
            far_end(shared, next).map(|end| (id, end))
        }
    }
}

/// An exact corner from the current pass, with both solid sides checked.
pub(super) fn solid_neighbour(line: Line, end: usize) -> Option<Line> {
    if !unsafe { super::tech_surfaces::guarded() } {
        return None;
    }
    let mut reader = FrameOutlineReader::default();
    let (id, _) = reader.frame_next_line(line, end)?;
    reader.frame_read_line(id).filter(|other| !other.passable)
}

impl Source for FrameOutlineReader {
    fn read(&mut self, id: usize) -> Option<Line> {
        self.frame_read_line(id)
    }

    fn next(&mut self, line: Line, end: usize) -> Option<(usize, usize)> {
        self.frame_next_line(line, end)
    }
}

/// One closed outline walked in the current native frame, into the caller's `walk`.
unsafe fn closed_walk(ray: &FloorRay, x: f32, limits: [f32; 2], walk: &mut Surfaces) -> Option<()> {
    use crate::model::tech::surface::{Walk, MAX_LINES};
    if !super::tech_surfaces::guarded() || !game::granted(0x15cbc60) {
        return None;
    }
    let seed = ray.borrowed_line(x, limits, false)?;
    let mut reader = FrameOutlineReader::default();
    let line = reader.read(seed)?;
    if line.kind() != Some(Kind::Floor) || line.passable {
        return None;
    }
    walk.begin(seed, 0);
    for _ in 0..MAX_LINES {
        match walk.step(&mut reader) {
            Walk::More => {}
            Walk::Closed => return Some(()),
            _ => return None,
        }
    }
    None
}

/// Copy one closed outline in the current native Training frame. The returned
/// geometry has no raw line identities or borrowed native pointers.
pub(super) unsafe fn training_outline(
    ray: &FloorRay, x: f32, limits: [f32; 2],
) -> Option<(crate::model::edge_juggle::perfect::Outline, Option<[[f32; 2]; 2]>)> {
    let mut walk = Surfaces::EMPTY;
    closed_walk(ray, x, limits, &mut walk)?;
    Some(crate::model::stage_geometry::outline_of(&walk))
}
