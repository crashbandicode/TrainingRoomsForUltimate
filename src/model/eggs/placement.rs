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
/// World rectangles forbidden to a birth centre, using the camera that draws the disc.
/// Strip, combo card, notice, recording chip, counter plate, two target labels and native damage.
#[derive(Clone, Copy, Debug, Default)]
pub struct Panels { rects: [Rect; 8], n: usize }

impl Panels {
    pub const EMPTY: Self = Self { rects: [[[0.; 2]; 2]; 8], n: 0 };
    pub fn projected(view: View, boxes: [Option<[f32; 4]>; 8]) -> Self {
        let View(s, o, ..) = view;
        let pad = (RADIUS * s[0].max(s[1])).min(super::super::hitbox_orbs::MAX_PANE / 2.) + 4.;
        let mut out = Self::EMPTY;
        for [l,b,r,t] in boxes.into_iter().flatten() {
            out.rects[out.n] = [[(l-pad-o[0])/s[0], (b-pad-o[1])/s[1]], [(r+pad-o[0])/s[0], (t+pad-o[1])/s[1]]];
            out.n += 1;
        }
        out
    }
    pub(super) fn any(&self) -> bool { self.n != 0 }
    pub(super) fn covers(&self, [x,y]: Point) -> bool {
        self.rects[..self.n].iter().any(|&[[l,b],[r,t]]| l <= x && x <= r && b <= y && y <= t)
    }
    /// Visit the disjoint uncovered pieces. Split only on real panel edges, so even a one-float
    /// slit reaches the same floor/path intersection as an unobstructed cell.
    pub(super) fn open(&self, rect: Rect, visit: &mut dyn FnMut(Rect)) {
        fn cut(a: Rect, panels: &[Rect], visit: &mut dyn FnMut(Rect)) {
            let Some((&p, rest)) = panels.split_first() else { visit(a); return };
            let [[l,b],[r,t]] = a;
            if p[1][0] < l || p[0][0] > r || p[1][1] < b || p[0][1] > t { cut(a, rest, visit); return; }
            let (x,z) = (l.max(p[0][0]), r.min(p[1][0]));
            if l < x { cut([[l,b],[x.next_down(),t]], rest, visit); }
            if z < r { cut([[z.next_up(),b],[r,t]], rest, visit); }
            if b < p[0][1] { cut([[x,b],[z,p[0][1].next_down()]], rest, visit); }
            if p[1][1] < t { cut([[x,p[1][1].next_up()],[z,t]], rest, visit); }
        }
        cut(rect, &self.rects[..self.n], visit);
    }
}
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

/// Invert both axes of the flight clamp, restricted to the original zone.
pub(super) fn anchors(zone: Rect, output: Rect, fit: Rect) -> Option<Rect> {
    let axis = |i: usize| intersect([zone[0][i], zone[1][i]], before_fit([output[0][i], output[1][i]], Some([fit[0][i], fit[1][i]]))?);
    let ([l,r],[b,t]) = (axis(0)?,axis(1)?);
    Some([[l,b],[r,t]])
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
    pub fn populate(&self, places: &mut Places, fit: impl Fn(Floor) -> Option<Rect>, rng: &mut u32, panels: &Panels) {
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
                    let cell = |axis: usize, index| band([self.grid[0][axis], self.grid[1][axis]], index);
                    let (Some(x), Some(y)) = (cell(0, i % 3), cell(1, i / 3)) else { continue };
                    panels.open([[x[0],y[0]],[x[1],y[1]]], &mut |piece| {
                    let dimension = |axis: usize| before_fit([piece[0][axis],piece[1][axis]], fit.map(|r| [r[0][axis], r[1][axis]]));
                    let Some(x) = dimension(0).and_then(|b| intersect(span, b)) else { return };
                    let Some(y) = dimension(1) else { return };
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
                            if panels.covers(at) || cell_of(self.grid, at, None) != Some(i as u8) { continue; }
                            let dist = |p: Point, q: Point| (p[0] - q[0]).hypot(p[1] - q[1]);
                            let from_last = self.last.map_or(0.0, |l| self.spacing - dist([at[0], at[1] + self.lift], l));
                            let short = from_last.max(P1_GAP - dist(at, self.body)).max(0.0);
                            let vx = (2.0 * unit(rng) - 1.0) * DRIFT_SPEED * self.speed;
                            places.offer(i, Birth { disc, motion, perch: motion.is_some() || disc[1] > bottom, vx }, short, next(rng));
                            if short == 0.0 { break; }
                        }
                    }
                    });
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
    fn birth_clearance_uses_visible_fitted_centres() {
        let view = View([10.; 2], [0.; 2], [-80.,80.], Some([-40.,90.]));
        let spawn = |adaptive, path, panels: Panels, seed| {
            let mut run = Run::IDLE;
            run.start([FREE, ANY, NORMAL, DISC, WHOLE], seed);
            run.configure(path, 0); run.track_progress(true); run.set_adaptive(adaptive);
            run.set_blast([[-150.,-60.],[150.,100.]]); run.set_floors(&[[[-55.,0.],[55.,0.]]]);
            run.see(true, || Some(view)); run.panels = panels;
            let mut driver = Forced { want: 4, serial: None, legal: [false;CELLS], actual: None };
            run.pass_driven(Pass { tick:false,y:0.,hits:&[],air:false,kind:6 }, &mut driver, NO_HULL);
            (run,driver)
        };
        let mut boxes = [None;8];
        // Birth radius 40 + 4 gap. The only remaining horizontal band is 100..101 on canvas.
        boxes[0] = Some([-960.,-540.,56.,540.]); boxes[1] = Some([145.,-540.,960.,540.]);
        let slit = Panels::projected(view, boxes);
        let covered = Panels::projected(view, [Some([-960.,-540.,960.,540.]);8]);
        for adaptive in [false,true] { for seed in 0..24 {
            let (mut run,driver) = spawn(adaptive,0,slit,seed);
            assert_eq!(run.panel_fallbacks,0);
            let at = run.egg_at().unwrap(); assert!(at[0]>10. && at[0]<10.1);
            if adaptive { assert_eq!(driver.legal, core::array::from_fn(|i| matches!(i,1|4|7))); }
            run.see(true, || Some(View([12.;2], [300.;2], view.2, view.3))); run.panels = covered;
            assert_eq!(run.egg_at(), Some(at));
            for path in [0,1,2,4,8] {
                let (normal,_) = spawn(adaptive,path,Panels::projected(view,[None;8]),seed);
                let (fallback,_) = spawn(adaptive,path,covered,seed);
                assert_eq!(fallback.egg_at(), normal.egg_at()); assert!(fallback.egg_at().is_some());
                assert_eq!((normal.panel_fallbacks,fallback.panel_fallbacks),(0,1));
            }
        }}
    }

    #[test]
    fn sloped_disconnected_platforms_exclude_empty_cells() {
        let spans = [([-40., -30.], [[-50., 0.], [-20., 9.]]), ([30., 40.], [[20., 50.], [50., 44.]])];
        let grid = spawn_bounds(&spans, 100.);
        let mut places = Places::new();
        Onstage { spans: &spans, grid, top: 100., last: None, body: [0.;2], spacing: MIN_GAP, lift: 0., path: None, speed: 1. }
            .populate(&mut places, |_| None, &mut 1, &Panels::EMPTY);
        let legal = places.legal();
        assert!(legal[0] && legal[8]);
        for i in [1,2,4,6,7,9,10] { assert!(!legal[i], "no floor or reachable air for cell {i}"); }
        for (i, p) in places.0.into_iter().enumerate() {
            if let Some((p, _, _)) = p { assert_eq!(cell_of(grid, p.disc, None), Some(i as u8)); }
        }
    }
    }
}
