//! Fixed-capacity surface snapshot; native discovery is spread over frames.
use super::{add, dot, finite, scale, sub, Vec2};

use crate::model::tech_settings::{Config, Mode};

pub const MAX_LINES: usize = 64;
pub const END_MARGIN: f32 = 5.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Floor,
    Wall,
    Ceiling,
}

/// Stock floor passive rejects these materials if the native line exposes its material.
/// Scope this to floor contacts; other transition paths may use a different check.
pub fn damaging_material(kind: Option<Kind>, flags: u8, material: u32) -> bool {
    kind == Some(Kind::Floor)
        && flags & 0x10 == 0
        && matches!(material, 0x12..=0x14 | 0x1f | 0x24 | 0x25)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaterialHint {
    Here,
    All,
    Some,
}

impl MaterialHint {
    pub const fn text(self) -> &'static str {
        match self {
            Self::Here => "Damaging surface: tech fails",
            Self::All => "All draws: tech fails on damaging surfaces",
            Self::Some => "Some draws: tech fails on damaging surfaces",
        }
    }
}

/// Every eligible target contributes, even when its material is unverified.
#[derive(Clone, Copy, Debug, Default)]
pub struct MaterialDraws {
    damaging: bool,
    other: bool,
}

impl MaterialDraws {
    pub fn observe(&mut self, damaging: bool) {
        self.damaging |= damaging;
        self.other |= !damaging;
    }

    pub fn hint(self, config: Config) -> Option<MaterialHint> {
        if !self.damaging {
            return None;
        }
        if self.other {
            return Some(MaterialHint::Some);
        }
        let random = config.surface != 4
            || config.start.mode == Mode::Random
            || config.start.mode == Mode::Auto && config.time.mode == Mode::Random
            || config.di == 3
            || config.facing == 3
            || [config.damage, config.speed, config.hit_damage, config.angle, config.delay]
                .into_iter()
                .any(|n| n.mode == Mode::Random && n.lo < n.hi);
        Some(if random { MaterialHint::All } else { MaterialHint::Here })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub id: usize,
    pub ends: [Vec2; 2],
    pub normal: Vec2,
    pub floor: bool,
    pub wall: bool,
    pub passable: bool,
}

/// Closest finite-line parameter used by both surface pickers.
pub(crate) fn segment_projection([a, b]: [Vec2; 2], cursor: Vec2) -> Option<f32> {
    let d = sub(b, a);
    let n = dot(d, d);
    (finite(cursor) && n > 0.0 && n.is_finite())
        .then(|| (dot(sub(cursor, a), d) / n).clamp(0.0, 1.0))
}

impl Line {
    /// Geometry validity is independent of whether a line can be targeted.
    pub fn valid(self) -> bool {
        self.ends.into_iter().all(finite)
            && finite(self.normal)
            && self.length().is_finite()
            && self.length() > 0.0
    }
    pub fn kind(self) -> Option<Kind> {
        if !self.ends.into_iter().all(finite) || !finite(self.normal) {
            return None;
        }
        if self.passable {
            return (self.normal.y > 0.0 && !self.wall).then_some(Kind::Floor);
        }
        if self.floor || self.normal.y >= 0.7 {
            Some(Kind::Floor)
        } else if self.wall {
            Some(Kind::Wall)
        } else {
            (self.normal.y < 0.0).then_some(Kind::Ceiling)
        }
    }
    pub fn length(self) -> f32 {
        let d = sub(self.ends[1], self.ends[0]);
        dot(d, d).sqrt()
    }
    /// The world point at `t` along the line, from its first end, or from its second when `far`.
    pub fn at(self, t: f32, far: bool) -> Vec2 {
        let [a, b] = if far { [self.ends[1], self.ends[0]] } else { self.ends };
        add(a, scale(sub(b, a), t))
    }
    /// The parameter (0 to 1, from the first end) of the point of the line nearest `cursor`.
    pub fn project(self, cursor: Vec2) -> Option<f32> {
        if !self.valid() { return None; }
        segment_projection(self.ends, cursor)
    }
    pub fn snap(self, cursor: Vec2) -> Option<Vec2> {
        self.project(cursor).map(|t| self.at(t, false))
    }
    /// Endpoints are compared exactly: even a small moved line is excluded.
    pub fn stationary(self, now: Self) -> bool {
        self == now
    }
    /// `unit` is uniform in [0,1]; Random excludes both five-unit corner margins.
    pub fn random_point(self, now: Self, unit: f32) -> Option<Vec2> {
        let length = self.length();
        if !self.stationary(now)
            || self.kind().is_none()
            || !length.is_finite()
            || length < 2.0 * END_MARGIN
            || !(0.0..=1.0).contains(&unit)
        {
            return None;
        }
        let t = (END_MARGIN + unit * (length - 2.0 * END_MARGIN)) / length;
        Some(add(self.ends[0], scale(sub(self.ends[1], self.ends[0]), t)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoverError {
    Incomplete,
    MissingSurface,
}
impl RecoverError {
    pub const fn message(self) -> &'static str {
        match self {
            Self::Incomplete => "Surface discovery incomplete",
            Self::MissingSurface => "Selected surface no longer exists",
        }
    }
}

/// Pure world geometry only: no borrowed collision id survives rediscovery.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RememberedSpot {
    /// Where on the line, measured from `ends[0]`.
    t: f32,
    ends: [Vec2; 2],
    normal: Vec2,
    floor: bool,
    wall: bool,
    passable: bool,
}
impl RememberedSpot {
    /// `far`: `t` is measured from the line's second end, which is then kept first.
    pub(super) fn capture(line: Line, t: f32, far: bool) -> Self {
        Self {
            t,
            ends: if far { [line.ends[1], line.ends[0]] } else { line.ends },
            normal: line.normal,
            floor: line.floor,
            wall: line.wall,
            passable: line.passable,
        }
    }
    /// Exact geometry/kind rebinding after fresh discovery; never nearest.
    /// The line as read now, the parameter, and whether it is measured from that line's second end (its ends came back
    /// the other way round).
    pub fn resolve(self, surfaces: &Surfaces) -> Result<(Line, f32, bool), RecoverError> {
        if surfaces.state != Walk::Closed {
            return Err(RecoverError::Incomplete);
        }
        let line = surfaces
            .lines()
            .find(|line| {
                (line.ends == self.ends || line.ends == [self.ends[1], self.ends[0]])
                    && line.normal == self.normal
                    && line.floor == self.floor
                    && line.wall == self.wall
                    && line.passable == self.passable
            })
            .ok_or(RecoverError::MissingSurface)?;
        Ok((line, self.t, line.ends != self.ends))
    }
}

/// `next` follows the native neighbour at the far endpoint. The adapter resolves
/// which endpoint of the returned line is shared and returns its *far* end.
pub trait Source {
    fn read(&mut self, id: usize) -> Option<Line>;
    fn next(&mut self, line: Line, far_end: usize) -> Option<(usize, usize)>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Walk {
    More,
    Closed,
    Broken,
    Full,
}

/// Borrowed line ids are scoped to the native stage/form and the owned Training
/// receipt, which carries scene generation (and conservatively entry generation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StageEpoch {
    pub stage: i32,
    pub form: u32,
    pub training: crate::model::cpu::role::FrameReceipt,
}
pub struct Surfaces {
    epoch: Option<StageEpoch>,
    lines: [Option<Line>; MAX_LINES],
    len: usize,
    cursor: Option<(usize, usize)>,
    seed: usize,
    pub state: Walk,
}
impl Surfaces {
    pub const EMPTY: Self = Self {
        epoch: None,
        lines: [None; MAX_LINES],
        len: 0,
        cursor: None,
        seed: 0,
        state: Walk::Broken,
    };
    /// Clear walk, cursor, seed and every raw line id before using a new epoch.
    pub fn bind(&mut self, epoch: StageEpoch) -> bool {
        if self.epoch == Some(epoch) {
            return false;
        }
        *self = Self {
            epoch: Some(epoch),
            ..Self::EMPTY
        };
        true
    }

    pub const fn epoch(&self) -> Option<StageEpoch> {
        self.epoch
    }
    /// Explicit Training reset can retire collision ids within the same epoch.
    pub fn discard(&mut self) {
        *self = Self {
            epoch: self.epoch,
            ..Self::EMPTY
        };
    }
    pub fn begin(&mut self, seed: usize, far_end: usize) {
        *self = Self {
            epoch: self.epoch,
            cursor: Some((seed, far_end)),
            seed,
            state: Walk::More,
            ..Self::EMPTY
        };
    }
    pub fn lines(&self) -> impl Iterator<Item = Line> + '_ {
        self.lines[..self.len].iter().flatten().copied()
    }
    pub fn push(&mut self, line: Line) -> bool {
        if self.lines().any(|l| l.id == line.id) {
            return true;
        }
        if self.len == MAX_LINES || !line.valid() {
            return false;
        }
        self.lines[self.len] = Some(line);
        self.len += 1;
        true
    }
    /// One native line per invocation; a repeat other than the seed is broken.
    pub fn step(&mut self, source: &mut impl Source) -> Walk {
        if self.state != Walk::More {
            return self.state;
        }
        let result = (|| {
            let (id, end) = self.cursor?;
            if end > 1 {
                return None;
            }
            let line = source.read(id)?;
            if line.id != id || !line.valid() {
                return None;
            }
            if !self.push(line) {
                self.state = Walk::Full;
                return None;
            }
            let next = source.next(line, end)?;
            if next.0 == self.seed {
                self.state = Walk::Closed;
            } else if self.lines().any(|l| l.id == next.0) {
                return None;
            } else if self.len == MAX_LINES {
                self.state = Walk::Full;
            }
            self.cursor = Some(next);
            Some(())
        })();
        if result.is_none() && self.state == Walk::More {
            self.state = Walk::Broken;
        }
        self.state
    }
    /// The targetable line nearest `cursor`, with the parameter of its nearest point.
    pub fn nearest(&self, cursor: Vec2, kind: Option<Kind>) -> Option<(Line, f32)> {
        let away = |(l, t): &(Line, f32)| dot(sub(l.at(*t, false), cursor), sub(l.at(*t, false), cursor));
        self.lines()
            .filter(|l| l.kind().is_some() && (kind.is_none() || l.kind() == kind))
            .filter_map(|l| l.project(cursor).map(|t| (l, t)))
            .min_by(|a, b| away(a).total_cmp(&away(b)))
    }
}

/// Segment crossing. A passable platform blocks only a downward crossing from above.
pub fn crossing(a: Vec2, b: Vec2, line: Line) -> Option<f32> {
    let r = sub(b, a);
    if line.passable && (dot(sub(a, line.ends[0]), line.normal) < 0.0 || dot(r, line.normal) >= 0.0)
    {
        return None;
    }
    let s = sub(line.ends[1], line.ends[0]);
    let cross = |u: Vec2, v: Vec2| u.x * v.y - u.y * v.x;
    let denom = cross(r, s);
    if denom == 0.0 {
        return None;
    }
    let d = sub(line.ends[0], a);
    let (t, u) = (cross(d, s) / denom, cross(d, r) / denom);
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some(t)
}
