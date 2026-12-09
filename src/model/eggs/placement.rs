//! Condition the existing floor/air picker on an actual fitted birth cell. Intersect each floor
//! with the inverse of its path fit; sampling the whole stage and rejecting misses could silently
//! remove a narrow reachable cell (or spin forever when a hand edit forces it).
use super::*;
use crate::model::egg_progress::{cell_of, CELLS};

#[derive(Clone, Copy)]
pub(super) struct Birth { pub disc: Point, pub motion: Option<Motion>, pub perch: bool, pub vx: f32 }

pub(super) struct Places([Option<(Birth, f32, u32)>; CELLS]);

impl Places {
    pub fn new() -> Self { Self([None; CELLS]) }
    pub fn offer(&mut self, i: usize, p: Birth, penalty: f32, tie: u32) {
        if self.0[i].is_none_or(|(_, s, t)| penalty < s || penalty == s && tie > t) {
            self.0[i] = Some((p, penalty, tie));
        }
    }
    pub fn legal(&self) -> [bool; CELLS] { core::array::from_fn(|i| self.0[i].is_some()) }
    pub fn get(&self, i: usize) -> Option<Birth> { self.0.get(i)?.map(|s| s.0) }
}

type Band = [f32; 2];
fn intersect(a: Band, b: Band) -> Option<Band> {
    let (lo, hi) = (a[0].max(b[0]), a[1].min(b[1]));
    (lo <= hi).then_some([lo, hi])
}

/// Boundary belongs to the higher bin, as in `cell_of`. Use the first representable coordinate
/// at or above the exact cut, rather than a tolerance that depends on the width of the stage.
fn band([a, b]: Band, bin: usize) -> Option<Band> {
    let all = [f32::NEG_INFINITY, f32::INFINITY];
    if a == b { return (bin == 1).then_some(all); }
    let edge = |third: usize| {
        let cut = (f64::from(a) * (3 - third) as f64 + f64::from(b) * third as f64) / 3.0;
        let f = cut as f32;
        if f64::from(f) < cut { f.next_up() } else { f }
    };
    Some([if bin == 0 { all[0] } else { edge(bin) }, if bin == 2 { all[1] } else { edge(bin + 1).next_down() }])
}

/// The preimage of an output band through `anchor.clamp(lo, hi)`. Anchors anywhere past an edge
/// are candidates only in the cell in which the motion would really be drawn.
fn before_fit(cell: Band, fit: Option<Band>) -> Option<Band> {
    let Some(fit) = fit else { return Some(cell) };
    let [lo, hi] = intersect(cell, fit)?;
    Some([if lo == fit[0] { f32::NEG_INFINITY } else { lo }, if hi == fit[1] { f32::INFINITY } else { hi }])
}

/// Points on a possibly sloped floor with height in `height`. The flat/point cases have no
/// division. Both endpoints are already clipped to the original usable floor span.
fn floor_slice(floor: Floor, x: Band, height: Band) -> Option<Band> {
    let (a, b) = (floor_at(floor, x[0]), floor_at(floor, x[1]));
    let bounds = intersect([a.min(b), a.max(b)], height)?;
    if a == b { return Some(x); }
    let at = |h| (f64::from(x[0]) + (f64::from(x[1]) - f64::from(x[0]))
        * (f64::from(h) - f64::from(a)) / (f64::from(b) - f64::from(a))) as f32;
    let [c, d] = bounds.map(at);
    intersect(x, [c.min(d), c.max(d)])
}

fn next(r: &mut u32) -> u32 { *r = r.wrapping_mul(1_664_525).wrapping_add(1_013_904_223); *r }
fn unit(r: &mut u32) -> f32 { (next(r) >> 8) as f32 / (1u32 << 24) as f32 }
fn within([lo, hi]: Band, t: f32) -> f32 { (lo + (hi - lo) * t).clamp(lo, hi) }

pub(super) struct Onstage<'a> {
    pub spans: &'a [FloorSpan], pub grid: Rect, pub top: f32, pub last: Option<Point>, pub body: Point,
    pub spacing: f32, pub lift: f32, pub path: Option<Path>, pub speed: f32,
}

impl Onstage<'_> {
    pub fn populate(&self, places: &mut Places, fit: impl Fn(Floor) -> Option<Rect>, rng: &mut u32) {
        let can_fit = self.spans.iter().any(|s| fit(s.1).is_some());
        for &(span, floor) in self.spans {
            let bounds = fit(floor);
            if can_fit && bounds.is_none() { continue; }
            for right in [true, false] {
                if !right && bounds.is_none() { continue; }
                let mut span = span;
                if bounds.is_some() && matches!(self.path, Some(Path::Missile)) {
                    let side = if right { [f32::NEG_INFINITY, self.body[0]] } else { [self.body[0].next_up(), f32::INFINITY] };
                    let Some(x) = intersect(span, side) else { continue };
                    span = x;
                }
                let fit = bounds.map(|b| Motion::fit(self.path, b, right).1.map(|v| [v[0].min(b[1][0]), v[1].min(b[1][1])]));
                for i in 0..9 {
                    let dimension = |axis: usize, index| before_fit(band([self.grid[0][axis], self.grid[1][axis]], index)?,
                        fit.map(|r| [r[0][axis], r[1][axis]]));
                    let Some(x) = dimension(0, i % 3).and_then(|b| intersect(span, b)) else { continue };
                    let Some(y) = dimension(1, i / 3) else { continue };
                    for air in [false, true] {
                        if air && self.top - RADIUS < y[0] { continue; }
                        let heights = if air { [y[0] - RADIUS - REACH, (y[1] - RADIUS).min(self.top - 4.0 * RADIUS)] }
                            else { [y[0] - RADIUS, y[1] - RADIUS] };
                        let Some(xs) = floor_slice(floor, x, heights) else { continue };
                        // Prefer an interior random point. If it is too near P1 or the previous egg,
                        // check the corners of this clipped floor strip before accepting the shortfall.
                        let sample = [unit(rng), unit(rng)];
                        for [tx, ty] in [sample, [0., 0.], [1., 0.], [0., 1.], [1., 1.]] {
                            let at = within(xs, tx);
                            let h = floor_at(floor, at);
                            let room = self.top - h - 2.0 * RADIUS;
                            if air && room < 2.0 * RADIUS { continue; }
                            let bottom = h + RADIUS;
                            let Some(ys) = intersect(y, [bottom, if air { bottom + REACH.min(room) } else { bottom }]) else { continue };
                            let disc = [at, within(ys, ty)];
                            let motion = bounds.map(|b| {
                                let mut m = Motion::new(self.path, disc, b, None, right);
                                m.at = [0, 1].map(|axis| m.at[axis].min(b[1][axis]));
                                m
                            });
                            let at = motion.map_or(disc, |m| m.at);
                            if cell_of(self.grid, at, None) != Some(i as u8) { continue; }
                            let dist = |p: Point, q: Point| (p[0] - q[0]).hypot(p[1] - q[1]);
                            let from_last = self.last.map_or(0.0, |l| self.spacing - dist([at[0], at[1] + self.lift], l));
                            let short = from_last.max(P1_GAP - dist(at, self.body)).max(0.0);
                            let vx = (2.0 * unit(rng) - 1.0) * DRIFT_SPEED * self.speed;
                            places.offer(i, Birth { disc, motion, perch: motion.is_some() || disc[1] > bottom, vx }, short, next(rng));
                            if short == 0.0 { break; }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    lib_unit_tests! {
    use super::*;
    use crate::model::{edge_juggle::perfect::Outline, egg_progress::adaptive::{CellStats, Limits, distribution}, egg_zone::Stage};

    struct Forced { want: usize, serial: Option<u32>, legal: [bool; CELLS], actual: Option<usize> }
    impl TargetDriver for Forced {
        fn before_birth(&mut self, serial: u32, _: Option<ProgressTarget>) { self.serial = Some(serial); }
        fn choose_birth_cell(&mut self, legal: [bool; CELLS], unit: f64) -> Option<usize> {
            assert_eq!(self.serial, Some(1), "must deal before coordinate lottery");
            self.legal = legal;
            let weights = core::array::from_fn(|i| CellStats { weight: Some(f32::from(i == self.want)), ..Default::default() });
            self.actual = distribution(&weights, &Limits::default(), crate::model::egg_progress::View::Speed, legal).draw(unit);
            self.actual
        }
        fn disc_contact(&mut self, serial: u32, _: Point) -> Option<(bool, Option<f32>)> {
            assert_eq!(self.serial, Some(serial)); assert!(self.actual.is_some()); None
        }
    }

    #[test]
    fn forced_weights_move_the_actual_birth_and_never_pick_an_illegal_path_or_side() {
        let hull = [[-50., 0.], [50., 0.], [35., -25.], [-35., -25.]];
        let mut outline = Outline::new();
        for i in 0..4 { outline.add([hull[i], hull[(i + 1) % 4]]); }
        let stage = Stage::new(0, [-145., 140., 125., -100.], [hull[0], hull[1]], outline, [Some(-145.), Some(140.)], &[]).unwrap();
        let zone = stage.resolve(None);
        let pass = || Pass { tick: false, y: 0., hits: &[], air: false, kind: 6 };
        let grid = [[-40., 4.], [40., 29.]];
        for path in [0, 1, 2, 4, 8] {
            for want in 0..CELLS {
                let mut run = Run::IDLE;
                run.start([FREE, ANY, NORMAL, DISC, WHOLE], want as u32);
                run.set_areas((1 << WHOLE) | (1 << OFF_STAGE));
                run.track_progress(true); run.set_adaptive(true); run.configure(path, 0);
                run.set_zone(zone); run.set_blast([[-145., -100.], [140., 125.]]);
                run.set_floors(&[[hull[0], hull[1]]]);
                run.see(true, || Some(View([14.; 2], [0.; 2], [-80., 80.], Some([-50., 80.]))));
                let mut driver = Forced { want, serial: None, legal: [false; CELLS], actual: None };
                let clear = |z: &Zone, side, a, b| stage.allows_move(z, side, a, b);
                run.pass_driven(pass(), &mut driver, &clear);
                let actual = driver.actual.unwrap();
                if path == 0 { assert_eq!(driver.legal, [true; CELLS]); }
                if driver.legal[want] { assert_eq!(actual, want); }
                let birth = run.egg_at().unwrap();
                let side = run.motion.and_then(|m| m.side);
                if let Some(side) = side { assert!(clear(&zone, side, birth, birth)); }
                assert_eq!(cell_of(grid, birth, side), Some(actual as u8), "path={path} want={want} at={birth:?}");
                assert_eq!(run.spawn_cell, Some(actual as u8));
                if path != 0 { assert!(run.motion.unwrap().flight.is_some()); }
            }
        }
    }

    #[test]
    fn sloped_disconnected_platforms_exclude_empty_cells() {
        let spans = [([-40., -30.], [[-50., 0.], [-20., 9.]]), ([30., 40.], [[20., 50.], [50., 44.]])];
        let grid = spawn_bounds(&spans, 100.);
        let mut places = Places::new();
        Onstage { spans: &spans, grid, top: 100., last: None, body: [0.;2], spacing: MIN_GAP, lift: 0., path: None, speed: 1. }
            .populate(&mut places, |_| None, &mut 1);
        let legal = places.legal();
        assert!(legal[0] && legal[8]);
        for i in [1,2,4,6,7,9,10] { assert!(!legal[i], "no floor or reachable air for cell {i}"); }
        for (i, p) in places.0.into_iter().enumerate() {
            if let Some((p, _, _)) = p { assert_eq!(cell_of(grid, p.disc, None), Some(i as u8)); }
        }
    }
    }
}
