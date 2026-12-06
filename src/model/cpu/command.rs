//! Situation selection and the once-per-entry Mash roll. The mapped pad owns ordinary reactions.

use super::ids::{Table, C, UNRESOLVED};
use super::mash::{Action, BufferContext, Buffered, Mash};
use super::rng::Rng;
use super::settings::{situation, trigger, CpuSettings, Weights};
use super::status::{self, Situation};

/// What the runtime reads for one command query of a CPU body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CmdFacts {
    pub status: i32,
    pub situation: Situation,
    pub motion_frame: i32,
    /// The motion kind is `dash`.
    pub motion_is_dash: bool,
    /// The motion kind is `just_shield_off` (a parry).
    pub in_parry: bool,
    pub invalid_catch_frame: i32,
    pub cont_dash: bool,
    pub cont_catch_dash: bool,
    pub cont_attack_air: bool,
    pub cont_throw_hi: bool,
    /// The fighter kind.
    pub kind: i32,
    /// Gravity speed y is negative.
    pub falling: bool,
    /// 3-D distance to the player entry; infinity without one.
    pub distance: f32,
    pub prev_status: i32,
    /// Native transition terms or cancel now admit an input.
    pub actionable: bool,
    /// Player X minus this CPU body’s X (air-dodge direction).
    pub relative_x: f32,
}

impl Default for CmdFacts {
    fn default() -> Self {
        Self {
            status: 0,
            situation: Situation::Other,
            motion_frame: 0,
            motion_is_dash: false,
            in_parry: false,
            invalid_catch_frame: 0,
            cont_dash: false,
            cont_catch_dash: false,
            cont_attack_air: false,
            cont_throw_hi: false,
            kind: UNRESOLVED,
            falling: false,
            distance: f32::INFINITY,
            prev_status: 0,
            actionable: false,
            relative_x: 0.0,
        }
    }
}

/// What a command query answers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CmdOut {
    /// Command flag values to OR into the game's answer (the category the query asked for).
    pub bits: u32,
    /// `change_status_request_from_script`: the throw setting’s pummel.
    pub request_status: Option<i32>,
    /// Playback Mash Interrupt: stop the running playback.
    pub stop_playback: bool,
}

/// Which trigger situation last buffered a mash (so a persisting situation does not roll again).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Situ {
    Tech,
    Clatter,
    Tumble,
    Hitstun,
    Parry,
    Footstool,
    Trump,
    Landing,
    Generic,
}

fn row_for(s: &CpuSettings, over: usize, trigger_on: bool) -> Option<Weights<30>> {
    let o = s.overrides[over];
    if !o.is_empty() {
        Some(o)
    } else if trigger_on && !s.mash_state.is_empty() {
        Some(s.mash_state)
    } else {
        None
    }
}

/// The situation that applies now and the row to pick from (SPEC-cpu-01 §5 step 1, in priority order).
pub fn pick_situation(t: &Table, s: &CpuSettings, f: &CmdFacts) -> Option<(Situ, Weights<30>)> {
    let st = f.status;
    let try_row = |situ: Situ, over: usize, trig: u8| row_for(s, over, s.trigger_on(trig)).map(|r| (situ, r));
    if status::in_tech(t, st) {
        return try_row(Situ::Tech, situation::TECH_ACTION, trigger::TECH_OPTION);
    }
    if status::in_clatter(t, st) {
        return try_row(Situ::Clatter, situation::CLATTER, trigger::CLATTER);
    }
    if status::in_tumble(t, st) {
        return try_row(Situ::Tumble, situation::TUMBLE, trigger::TUMBLE);
    }
    if status::in_hitstun(t, st) {
        return try_row(Situ::Hitstun, situation::HITSTUN, trigger::HITSTUN);
    }
    if f.in_parry {
        return try_row(Situ::Parry, situation::PARRY, trigger::PARRY);
    }
    if status::in_footstool(t, st) {
        return try_row(Situ::Footstool, situation::FOOTSTOOL, trigger::FOOTSTOOL);
    }
    if status::in_ledge_trump(t, st) {
        return try_row(Situ::Trump, situation::TRUMP, trigger::LEDGE_TRUMP);
    }
    if status::in_landing(t, st) {
        return try_row(Situ::Landing, situation::LANDING, trigger::LANDING);
    }
    let generic = (s.trigger_on(trigger::GROUNDED) && f.situation == Situation::Ground)
        || (s.trigger_on(trigger::AIRBORNE) && f.situation == Situation::Air)
        || (s.trigger_on(trigger::DISTANCE_CLOSE) && f.distance < 16.0)
        || (s.trigger_on(trigger::DISTANCE_MID) && f.distance < 37.0)
        || (s.trigger_on(trigger::DISTANCE_FAR) && f.distance < 64.0)
        || s.trigger_on(trigger::ALWAYS);
    (generic && !s.mash_state.is_empty()).then_some((Situ::Generic, s.mash_state))
}

impl Mash {
    /// Step 1: choose what to buffer. Returns `StopPlayback` through `CmdOut` when Playback Mash
    /// Interrupt asks for it. Skipped while a save state loads.
    pub fn check_buffer(
        &mut self,
        t: &Table,
        s: &CpuSettings,
        rng: &mut Rng,
        ctx: BufferContext,
        f: &CmdFacts,
        save_loading: bool,
    ) -> CmdOut {
        let mut out = CmdOut::default();
        if save_loading {
            return out;
        }
        // Beginning a dash attack: a new command could cancel it into a roll or a grab.
        let dash_attack_begins = t.is(C::StatusDash, f.status)
            || (t.is(C::StatusAttackDash, f.status) && (f.cont_catch_dash || f.motion_frame <= 2));
        if dash_attack_begins && self.queue.current() == Some(Action::DASH_ATTACK) {
            return out;
        }
        let Some((situ, row)) = pick_situation(t, s, f) else {
            self.latch = None;
            return out;
        };
        // One roll per situation (B8), but a generic trigger (Always, Grounded, Airborne, Distance) lasts as long as it
        // is ticked: it rolls again once the last action is done.
        if self.latch == Some(situ) && !(situ == Situ::Generic && self.queue.is_empty()) {
            return out;
        }
        // A sustained proximity or stance must not replace an already buffered hit response
        // or its follow-up. A new specific situation still takes priority over the old queue.
        if situ == Situ::Generic && !self.queue.is_empty() {
            return out;
        }
        self.latch = Some(situ);
        if let Buffered::StopPlayback = self.external_buffer(s, rng, ctx, &row) {
            out.stop_playback = true;
            // The mash triggers again on a later frame, once the playback has stopped.
            self.latch = None;
        }
        out
    }

}
