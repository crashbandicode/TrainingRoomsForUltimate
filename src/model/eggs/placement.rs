//! Condition the existing floor/air picker on an actual fitted birth cell. Intersect each floor
//! with the inverse of its path fit; sampling the whole stage and rejecting misses could silently
//! remove a narrow reachable cell (or spin forever when a hand edit forces it).
use super::*;
use crate::model::egg_progress::{cell_of, CELLS};

#[derive(Clone, Copy)]
pub(super) struct Birth { pub disc: Point, pub motion: Option<Motion>, pub perch: bool, pub vx: f32 }

pub(super) struct Places([Option<(Birth, f32, u64)>; CELLS]);

impl Places {
    pub fn new() -> Self { Self([None; CELLS]) }
    pub fn offer(&mut self, i: usize, p: Birth, penalty: f32, tie: u64) {
        if self.0[i].is_none_or(|(_, s, t)| penalty < s || penalty == s && tie > t) {
            self.0[i] = Some((p, penalty, tie));
        }
    }
    pub fn legal(&self) -> [bool; CELLS] { core::array::from_fn(|i| self.0[i].is_some()) }
    pub fn get(&self, i: usize) -> Option<Birth> { self.0.get(i)?.map(|s| s.0) }
}

type Band = [f32; 2];
pub type Plates = [Option<[f32; 4]>; 8];
use crate::model::scene::session::Session;
/// Writers hold the layout owner; readers hold the run owner. No native pane escapes its draw.
pub struct DrawnPlates(hos_lock::TripleBuffer<Option<(Session,Plates)>>);
impl Default for DrawnPlates { fn default() -> Self { Self::new() } }
impl DrawnPlates {
    pub const fn new() -> Self { Self(hos_lock::TripleBuffer::new(None)) }
    pub fn publish(&self, sample: (Session, Plates)) { self.0.write(Some(sample)); }
    pub fn for_owner(&self, owner: Session) -> Option<Plates> { self.0.read().0.filter(|(s, _)| *s == owner).map(|(_, p)| p) }
}
use crate::model::{hitbox_orbs as orbs, late_hud::Camera};
/// One birth's camera and current canvas plates. World cuts accelerate the ordinary front view;
/// only the projected swept ring decides acceptance, including with a tilted camera.
pub(super) struct Panels<'a> { boxes: &'a Plates, camera: Option<Camera>, cuts: [Rect; 8], n: usize }

impl<'a> Panels<'a> {
    pub const EMPTY: Self = Self { boxes: &[None;8], camera: None, cuts: [[[0.;2];2];8], n: 0 };
    pub fn projected(camera: Camera, boxes: &'a Plates) -> Self {
        let mut out = Self { boxes, camera: Some(camera), ..Self::EMPTY };
        let Some((s,o))=camera.flat_axes() else { return out };
        let pad = (RADIUS * s[0].max(s[1])).min(orbs::MAX_PANE / 2.) + 4.;
        for &[l,b,r,t] in boxes.iter().flatten() {
            out.cuts[out.n] = [[(l-pad-o[0])/s[0], (b-pad-o[1])/s[1]], [(r+pad-o[0])/s[0], (t+pad-o[1])/s[1]]];
            out.n += 1;
        }
        out
    }
    pub(super) fn any(&self) -> bool { self.camera.is_some() }
    pub(super) fn covers(&self, birth: Birth, top: f32, speed: u8, body: Point) -> bool {
        let Some(cam)=self.camera else { return false };
        let at=birth.motion.map_or(birth.disc, |m| m.at);
        let other=if let Some((m,mut flight))=birth.motion.and_then(|m| Some((m,m.flight?))) {
            let delta=flight.advance(speed,[body[0]-at[0],body[1]-at[1]]);
            core::array::from_fn(|i|(at[i]+delta[i]*m.scale).clamp(m.bounds[0][i],m.bounds[1][i]))
        } else {
            let (launch,g)=launch(top,at[1],speed);
            let end=[at[0]+birth.vx*(2.*launch/g*(1.+BOUNCE)),at[1]+launch*launch/(2.*g)];
            birth.motion.map_or(end, |m| core::array::from_fn(|i|end[i].clamp(m.bounds[0][i],m.bounds[1][i])))
        };
        // The entire pop-up arc lies in this world box, including its second apex and final drift.
        // With a finite camera on one side of the eye plane, extrema of a projected rectangle
        // are at its corners. Use the actual ring's projected edge points at all four.
        let mut bounds=[[f32::INFINITY;2],[f32::NEG_INFINITY;2]];
        let mut radius=0f32;
        for x in [at[0],other[0]] { for y in [at[1],other[1]] {
            let world=[x,y,0.]; let c=orbs::to_canvas(cam.screen(world),cam.half);
            let edges=orbs::edge_points(world,RADIUS).map(|p|cam.screen(p));
            if !c.into_iter().chain(edges.into_iter().flatten()).all(f32::is_finite) { return true; }
            radius=radius.max(orbs::projected_radius(c,edges,cam.half));
            for i in 0..2 { bounds[0][i]=bounds[0][i].min(c[i]); bounds[1][i]=bounds[1][i].max(c[i]); }
        }}
        let pad=radius.min(orbs::MAX_PANE/2.)+4.;
        self.boxes.iter().flatten().any(|&[l,b,r,t]| bounds[1][0]+pad>=l && bounds[0][0]-pad<=r && bounds[1][1]+pad>=b && bounds[0][1]-pad<=t)
    }
    /// Visit disjoint pieces before floor/path clipping. An angled projection has no rectangular
    /// world cut; its candidates still go through the same projected ring test.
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
        cut(rect, &self.cuts[..self.n], visit);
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
    pub spacing: f32, pub lift: f32, pub path: Option<Path>, pub speed: u8,
}

impl Onstage<'_> {
    pub fn populate(&self, places: &mut Places, fit: impl Fn(Floor) -> Option<Rect>, rng: &mut u32, panels: &Panels, preferred: impl Fn(usize,bool) -> bool) {
        let can_fit = self.spans.iter().any(|s| fit(s.1).is_some());
        let mut matched = false;
        for (j, &(span, floor)) in self.spans.iter().enumerate() {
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
                            if cell_of(self.grid, at, None) != Some(i as u8) { continue; }
                            let dist = |p: Point, q: Point| (p[0] - q[0]).hypot(p[1] - q[1]);
                            let from_last = self.last.map_or(0.0, |l| self.spacing - dist([at[0], at[1] + self.lift], l));
                            let short = from_last.max(P1_GAP - dist(at, self.body)).max(0.0);
                            let vx = (2.0 * unit(rng) - 1.0) * DRIFT_SPEED * SPEEDS[usize::from(self.speed)];
                            let birth = Birth { disc, motion, perch: motion.is_some() || disc[1] > bottom, vx };
                            if panels.covers(birth,self.top,self.speed,self.body) { continue; }
                            let same = preferred(j,above_floor(disc[1],h));
                            matched |= same;
                            places.offer(i, birth, short, (u64::from(same)<<32) | u64::from(next(rng)));
                            if short == 0.0 && (same || !preferred(j,air)) { break; }
                        }
                    }
                    });
                }
            }
        }
        // A match only breaks a spacing tie, both inside one cell and between cells.
        if matched {
            let rank = |(_,s,t): (Birth,f32,u64)| (s,t <= u64::from(u32::MAX));
            let best = places.0.iter().flatten().copied().map(rank).reduce(|a,b| if a < b {a} else {b});
            for p in &mut places.0 { if p.is_some() && p.map(rank) != best { *p=None; } }
        }
    }
}

#[cfg(test)]
mod tests {
    lib_unit_tests! {
    use super::*;
    use crate::model::{edge_juggle::perfect::Outline, egg_progress::adaptive::{CellStats, Limits, distribution}, egg_zone::Stage};

    fn camera(tilt: f32) -> Camera {
        let id=core::array::from_fn(|i|core::array::from_fn(|j|f32::from(i==j)));
        let mut projection=id; projection[0][0]=10./960.; projection[1][1]=10./540.; projection[1][0]=tilt/960.;
        Camera::new(id,projection,[0.;2],CANVAS_HALF)
    }
    struct Forced { want: usize, serial: Option<u32>, legal: [bool; CELLS], actual: Option<usize> }
    impl TargetDriver for Forced {
        fn birth_camera(&self) -> Option<Camera> { Some(camera(0.)) }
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
        let spawn = |adaptive, path, plates: Plates, seed, ceiling| {
            let mut run = Run::IDLE;
            run.plates=Some(plates);
            run.start([FREE, ANY, NORMAL, DISC, WHOLE], seed);
            run.configure(path, 0); run.track_progress(true); run.set_adaptive(adaptive);
            run.set_blast([[-150.,-60.],[150.,100.]]); run.set_floors(&[[[-55.,0.],[55.,0.]]]);
            run.see(true, || Some(View(view.0,view.1,view.2,Some([-40.,ceiling]))));
            let mut driver = Forced { want: 4, serial: None, legal: [false;CELLS], actual: None };
            let pass=Pass { tick:false,y:0.,hits:&[],air:false,kind:6 };
            // Ordinary uses no learned lottery. Keep the forced driver's ordering assertions
            // for Adaptive; run ordinary through its own contact driver and the same camera.
            struct Random;
            impl TargetDriver for Random {
                fn birth_camera(&self)->Option<Camera> {Some(camera(0.))}
                fn disc_contact(&mut self,_:u32,_:Point)->Option<(bool,Option<f32>)>{None}
            }
            if adaptive { run.pass_driven(pass,&mut driver,NO_HULL); } else { run.pass_driven(pass,&mut Random,NO_HULL); }
            (run,driver)
        };
        let mut boxes = [None;8];
        // Birth radius 40 + 4 gap. The only remaining horizontal band is 100..101 on canvas.
        boxes[0] = Some([-960.,-540.,56.,540.]); boxes[1] = Some([145.,-540.,960.,540.]);
        let covered = [Some([-960.,-540.,960.,540.]);8];
        let (above,_) = spawn(false,1,covered,0,90.);
        assert!(above.egg_at().unwrap()[1]*10.-44.>540., "the tall stage fits Axe above the plate");
        assert_eq!(above.panel_fallbacks,0);
        for adaptive in [false,true] { for seed in 0..24 {
            let (mut run,driver) = spawn(adaptive,0,boxes,seed,8.);
            assert_eq!(run.panel_fallbacks,0);
            let at = run.egg_at().unwrap(); assert!(at[0]>10. && at[0]<10.1);
            // The original lottery saw the three floor cells; its forced middle cell still
            // has clear space. The filtered search must keep it, without a second lottery.
            if adaptive { assert_eq!(driver.legal, core::array::from_fn(|i| (3..6).contains(&i))); assert_eq!(run.spawn_cell,Some(4)); }
            run.see(true, || Some(View([12.;2], [300.;2], view.2, view.3))); run.plates=Some(covered);
            assert_eq!(run.egg_at(), Some(at));
            // Whole stage may place an Axe above the viewport on a tall stage. Keep this
            // fixture's entire fitted range inside the covering plate (scale 10, top <= 50).
            for path in [0,1,2,4,8] {
                let (normal,_) = spawn(adaptive,path,[None;8],seed,54.);
                let (fallback,_) = spawn(adaptive,path,covered,seed,54.);
                assert_eq!(fallback.egg_at(), normal.egg_at()); assert!(fallback.egg_at().is_some());
                assert_eq!(fallback.rng,normal.rng);
                assert_eq!((normal.panel_fallbacks,fallback.panel_fallbacks),(0,1),"adaptive={adaptive} path={path} seed={seed}");
            }
        }}
        // A clear original takes no substitute draw, even with visible plates.
        for seed in [0,7,100,56789] {
            let (base,_)=spawn(false,0,[None;8],seed,90.);
            let (run,_)=spawn(false,0,[Some([900.,490.,958.,536.]);8],seed,90.);
            assert_eq!((run.egg_at(),run.rng,run.panel_fallbacks),(base.egg_at(),base.rng,0));
        }
        // e45c21ed9, floor only: three reachable cells, manual weight on the middle one.
        for (seed,rng) in [(0,927463856),(7,1556770654),(100,1394320132),(56789,2850209972)] {
            for plates in [[None;8],[Some([900.,490.,958.,536.]);8]] {
                let (run,d)=spawn(true,0,plates,seed,8.);
                assert_eq!(d.legal,core::array::from_fn(|i|(3..6).contains(&i)));
                assert_eq!((run.egg_at().unwrap().map(f32::to_bits),run.rng,run.panel_fallbacks),([3245342720,1082130432],rng,0));
            }
        }
    }

    #[test]
    fn an_offstage_corner_missed_by_the_original_probes_cannot_admit_a_birth() {
        let ledges=[[-50.,0.],[50.,0.]]; let mut outline=Outline::new(); outline.add(ledges);
        let zone=Stage::new(0,[-145.,140.,125.,-100.],ledges,outline,[Some(-145.),None],&[]).unwrap().resolve(None);
        assert!(zone.rect(Side::Right).is_none()); let corner=zone.rect(Side::Left).unwrap()[0];
        let shown=[Some([850.,400.,955.,535.]);8];
        for adaptive in [false,true] { for plates in [None,Some([None;8]),Some(shown)] {
            let mut run=Run::IDLE; run.start([TIMED,ANY,NORMAL,DISC,OFF_STAGE],682);
            run.set_zone(zone); run.track_progress(true); run.set_adaptive(adaptive); run.plates=plates;
            let probes=std::cell::Cell::new(0); let clear=|_:&Zone,s,a,b| { assert_eq!(s,Side::Left); probes.set(probes.get()+1); a==corner && b==corner };
            let mut control=run;
            assert!(control.offstage_candidate(zone,Side::Left,None,&clear,&Panels::projected(camera(0.),&shown),None).is_some(),"a panel-position search alone would find this corner");
            probes.set(0); let before=run.frames;
            let mut d=Forced { want:9,serial:None,legal:[false;CELLS],actual:None };
            let end=(0..64+usize::from(!adaptive)).fold(run.rng,|r,_| r.wrapping_mul(1_664_525).wrapping_add(1_013_904_223));
            run.pass_driven(Pass{tick:true,y:0.,hits:&[],air:false,kind:6},&mut d,&clear);
            assert_eq!((probes.get(),run.egg_at(),run.serial,run.clock_started,run.frames,run.rng,run.panel_fallbacks),(32,None,0,false,before,end,0));
        }}
    }

    #[test]
    fn projected_bounce_covers_the_apex_and_rest_and_uses_the_tilted_ring() {
        let b=Birth { disc:[0.,4.],motion:None,vx:0.1,perch:false };
        // The first ring spans x=-40..40, y=0..80. Neither the apex plate nor the
        // far-right edge of the final landing intersects that birth ring.
        for box_in in [[0.,245.,90.,260.],[125.,30.,135.,45.]] {
            let boxes=[Some(box_in);8]; assert!(Panels::projected(camera(0.),&boxes).covers(b,90.,NORMAL,[0.;2]));
        }
        let boxes=[Some([90.,80.,100.,100.]);8];
        assert!(Panels::projected(camera(10.),&boxes).covers(Birth {disc:[0.,10.],vx:0.,..b},10.,NORMAL,[0.;2]));
        assert!(!Panels::projected(camera(0.),&boxes).covers(Birth {disc:[0.,10.],vx:0.,..b},10.,NORMAL,[0.;2]));
    }

    #[test]
    fn first_draw_busy_walk_keeps_the_same_practice_owners_plates() {
        use crate::model::scene::{Scene,session::PracticeClock};
        let slot=DrawnPlates::new();
        let parents=hos_lock::Mutex::new(());
        for scene in [Scene::Training,Scene::Lobby] {
            let clock=PracticeClock::new(); clock.sample(clock.observe(),Some(scene),true,true);
            let owner=clock.current().unwrap(); assert!(slot.for_owner(owner).is_none());
            let mut boxes=[None;8]; boxes[0]=Some([-960.,-540.,960.,540.]);
            let draw=|boxes|if let Some(_layout)=parents.try_lock() { slot.publish((owner,boxes)); };
            draw(boxes); let busy=parents.lock(); draw([None;8]);
            let mut run=Run::IDLE; run.plates=slot.for_owner(owner);
            run.start([FREE,ANY,NORMAL,DISC,WHOLE],9); assert_eq!(run.plates,Some(boxes));
            run.see(true,||Some(View([10.;2],[0.;2],[-80.,80.],Some([-40.,90.]))));
            run.track_progress(true); run.set_adaptive(true);
            let mut driver=Forced{want:4,actual:None,legal:[false;CELLS],serial:None};
            run.pass_driven(Pass{tick:true,y:0.,hits:&[],air:false,kind:8},&mut driver,NO_HULL);
            assert!(run.egg_at().is_some()); assert_eq!(run.panel_fallbacks,1);
            drop(busy); draw([None;8]); assert_eq!(slot.for_owner(owner),Some([None;8]));
        }
    }

    #[test]
    fn panel_preference_yields_to_spacing_and_checks_the_air_corner() {
        let geometry = |spans,body| Onstage { spans, grid:[[-60.,4.],[180.,129.]], top:140., last:None, body,
            spacing:0., lift:0., path:None, speed:NORMAL };
        let gap_spans = [([-30.,30.],[[-40.,0.],[40.,0.]])];
        let corner_spans = [([0.,10.],[[-10.,0.],[20.,0.]])];
        let mut sides = [None;8]; sides[0]=Some([-960.,-2000.,-144.,2000.]); sides[1]=Some([144.,-2000.,960.,2000.]);
        let mut right = [None;8]; right[0]=Some([164.,-2000.,960.,2000.]);
        let (gap,corner)=(Panels::projected(camera(0.),&sides),Panels::projected(camera(0.),&right));
        let (mut zero,mut rescued)=(0,0);
        for seed in 0..128 {
            let pick = |geo: Onstage<'_>, panels: &Panels, want: Option<bool>| {
                let mut places=Places::new(); let mut rng=seed;
                geo.populate(&mut places, |_|None, &mut rng, panels, |_,air| Some(air)==want);
                places.0.into_iter().flatten().next()
            };
            if pick(geometry(&gap_spans,[0.,8.]),&gap,None).is_some_and(|p|p.1==0.) {
                let (birth,short,_) = pick(geometry(&gap_spans,[0.,8.]),&gap,Some(false)).unwrap();
                assert_eq!(short,0.); assert!(birth.disc[1]>4.); zero+=1;
            }
            let (air,_,_) = pick(geometry(&corner_spans,[-100.,8.]),&corner,Some(true)).unwrap();
            assert!(air.disc[1]>4. && !corner.covers(air,140.,NORMAL,[-100.,8.]));
            if air.disc==[0.,29.] && pick(geometry(&corner_spans,[-100.,8.]),&corner,None).is_some_and(|p|p.0.disc[1]==4.) { rescued+=1; }
        }
        assert!(zero>0 && rescued>0,"spaced alternatives {zero}, rescued corners {rescued}");
    }

    #[test]
    fn positive_rise_rounded_to_the_floor_requests_a_ground_substitute() {
        let mut run=Run::IDLE; run.start([FREE,ANY,NORMAL,DISC,WHOLE],1_859_987_305);
        run.set_floors(&[[[-50.,54.],[50.,54.]]]); run.sense([200.,0.]);
        let mut spread=None;
        let (birth,_,_)=run.pick_onstage((View([10.;2],[0.;2],[-80.,80.],Some([-50.,130.])),WHOLE),None,NO_HULL,
            &mut Ordinary(&mut |_,_|None),&Panels::EMPTY,(None,&mut spread)).unwrap();
        // Third LCG word is 262: positive height 25/2^24 rounds away from centre 58.
        assert!(birth.perch); assert_eq!(birth.disc[1],58.); assert_eq!(spread,Some((0,false)));
    }

    #[test]
    fn sloped_disconnected_platforms_exclude_empty_cells() {
        let spans = [([-40., -30.], [[-50., 0.], [-20., 9.]]), ([30., 40.], [[20., 50.], [50., 44.]])];
        let grid = spawn_bounds(&spans, 100.);
        let mut places = Places::new();
        Onstage { spans: &spans, grid, top: 100., last: None, body: [0.;2], spacing: MIN_GAP, lift: 0., path: None, speed: NORMAL }
            .populate(&mut places, |_| None, &mut 1, &Panels::EMPTY, |_,_| false);
        let legal = places.legal();
        assert!(legal[0] && legal[8]);
        for i in [1,2,4,6,7,9,10] { assert!(!legal[i], "no floor or reachable air for cell {i}"); }
        for (i, p) in places.0.into_iter().enumerate() {
            if let Some((p, _, _)) = p { assert_eq!(cell_of(grid, p.disc, None), Some(i as u8)); }
        }
    }
    }
}
