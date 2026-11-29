//! Ledge Trap: the stage clock, the round time and the CPU's pad on its way to the ledge.
use super::perfect::{Correction, FLICK_JUMP};
use super::{Observation, Outcome};
use crate::model::cpu::ids::{C, UNRESOLVED};
use crate::model::cpu::settings::Weights;
use crate::model::stage_geometry::{Place, Unread};

/// The CPU's start beside a ledge: this far outside it, at its height.
pub const HANG_OUT: f32 = 8.0;
/// Frames after release in which the CPU has to hang, stand or be touched; else the attempt is not counted.
pub const HANG_FRAMES: u32 = 120;
pub const REACH_FRAMES: u8 = 30;

pub fn cliff_no_catch_write(drill: super::Drill, work_id: i32) -> Option<(i32, i32)> {
    (drill == super::Drill::LedgeTrap && work_id != UNRESOLVED).then_some((work_id, 0))
}

pub fn reach_pad(toward: i8, buttons: u32) -> Option<Correction> {
    matches!(toward, -1 | 1).then(|| Trap::new(Rules::DEFAULT).pad(false, f32::from(toward), buttons))
}

/// The CPU is in hitlag or hitstun.
pub fn stunned(damage_stop: bool, status: i32, id: impl Fn(C) -> i32) -> bool {
    let first = id(C::StatusDamage);
    damage_stop || first != UNRESOLVED && (first..id(C::StatusDamageFall)).contains(&status)
}

/// A CPU knocked down or tripped, from the floor to the end of its getup.
const DOWNED: [C; 16] = [
    C::StatusDown, C::StatusDownContinue, C::StatusDownWait, C::StatusDownWaitContinue, C::StatusDownDamage, C::StatusLayDown,
    C::StatusDownStand, C::StatusDownStandFb, C::StatusDownStandAttack, C::StatusSlip, C::StatusSlipDamage, C::StatusSlipWait,
    C::StatusSlipStand, C::StatusSlipStandAttack, C::StatusSlipStandF, C::StatusSlipStandB,
];

/// The CPU is knocked down or tripped and has not finished getting up.
pub fn downed(status: i32, id: impl Fn(C) -> i32) -> bool {
    status != UNRESOLVED && DOWNED.iter().any(|c| id(*c) == status)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rules {
    /// Frames the CPU may stand on the stage.
    pub fail: u16,
    /// Frames a round lasts; none: until a KO.
    pub time: Option<u16>,
}

impl Rules {
    pub const DEFAULT: Self = Self { fail: 120, time: Some(1800) };

    /// From the selected options of the Fail after and Round time rows.
    pub fn from_settings(fail: usize, time: usize) -> Self {
        Self {
            fail: [120, 150, 180][fail.min(2)],
            time: [Some(1200), Some(1800), Some(3600), None][time.min(3)],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trap {
    pub rules: Rules,
    clock: u16,
    engaged: bool,
    damaged: bool,
}

impl Trap {
    pub const fn new(rules: Rules) -> Self {
        Self { rules, clock: 0, engaged: false, damaged: false }
    }

    /// Frames the CPU has stood on the stage in the running count.
    pub const fn clock(self) -> u16 {
        self.clock
    }

    /// One Live frame: `frames` since release; `touched`: Player 1 has hit or grabbed the CPU this attempt.
    pub fn step(&mut self, frames: u32, touched: bool, observed: Observation) -> Option<Outcome> {
        if observed.dead_or_rebirthing {
            return Some(if touched { Outcome::KeptOffKo } else { Outcome::Unresolved });
        }
        if observed.player_ko {
            return Some(Outcome::PlayerKo);
        }
        self.damaged |= observed.hit;
        self.engaged |= observed.hanging || observed.grounded || touched;
        if !self.engaged {
            return (frames >= HANG_FRAMES).then_some(Outcome::Unresolved);
        }
        if observed.grabbed || observed.hanging || !observed.on_run {
            self.clock = 0;
        } else if observed.grounded && !observed.stunned && !(observed.downed && self.damaged) {
            self.clock = self.clock.saturating_add(1);
            if self.clock >= self.rules.fail {
                return Some(Outcome::OnStage);
            }
        }
        self.rules.time.filter(|limit| frames >= u32::from(*limit)).map(|_| Outcome::KeptOffTime)
    }

    /// The CPU's pad on a Live frame: toward the stage until the attempt is engaged, neutral while it hangs.
    pub fn pad(self, hanging: bool, toward: f32, buttons: u32) -> Correction {
        if hanging || !self.engaged {
            Correction {
                stick: Some([if hanging { 0.0 } else { toward }, 0.0]),
                release: buttons & !FLICK_JUMP,
                ..Correction::default()
            }
        } else {
            Correction::default()
        }
    }
}

/// Player 1's start for a crosshair at `at`: the floor under it, else the point itself in open air.
pub fn player_start(floor: Option<[f32; 2]>, place: Result<Place, Unread>, at: [f32; 2]) -> Option<[f32; 2]> {
    floor.or_else(|| (place == Ok(Place::Open)).then_some(at))
}

/// The Ledge options row as the CPU ledge step's weights: none ticked reads as all four.
pub fn options(row: &[u8]) -> Weights<10> {
    let mut weights = [0; 10];
    let n = row.len().min(4);
    weights[..n].copy_from_slice(&row[..n]);
    if weights[..4].iter().all(|weight| *weight == 0) {
        weights[..4].fill(1);
    }
    Weights(weights)
}
