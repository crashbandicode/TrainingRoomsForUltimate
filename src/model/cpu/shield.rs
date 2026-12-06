//! CPU shield behaviour (SPEC-cpu-05): holding the shield, the decay override, the number of hits on
//! shield and the reaction time before an out-of-shield action, the out-of-shield decision itself,
//! the shield tilt and the shield damage multiplier. Pure: the button, parameter and stick hooks and
//! the script continuation answer from the settings and the body's state. One state per fighter body
//! (decision B6); the tilt's In / Out are opponent-relative on both sides (decision B7) and a changed
//! Shield Tilt applies at the next CPU frame (decision Q18 A).

use super::counter::{Counter, CounterId};
use super::defence::stick_vector;
use super::mash::{Action, Step};
use super::rng::Rng;
use super::settings::{situation, trigger, CpuSettings, ShieldMode};

/// The game's shield damage multiplier is only ever 0.0 (Infinite, in Training) or the value the game
/// booted with; this is the value to write this frame. `cached` is the game's boot value observed on
/// the first look, `None` until then (nothing is written until it is known).
pub fn damage_multiplier(mode: ShieldMode, in_training: bool, cached: Option<f32>) -> Option<f32> {
    if in_training && mode == ShieldMode::Infinite {
        Some(0.0)
    } else {
        cached
    }
}

/// Whether the decay and regeneration parameters are overridden now (SPEC-cpu-05 §5 "Decay override"):
/// Infinite and Constant always; Hold until the first hit on this shield; None never (native decay).
pub const fn decay_override_active(mode: ShieldMode, decay_enabled: bool) -> bool {
    match mode {
        ShieldMode::Infinite | ShieldMode::Constant => true,
        ShieldMode::Hold => !decay_enabled,
        ShieldMode::None => false,
    }
}

/// The values the parameter hook answers while the override is active.
pub const SHIELD_DECAY_OVERRIDE: f32 = 0.0;
pub const SHIELD_RECOVERY_OVERRIDE: f32 = 999.0;

/// What `should_hold` reads from the game and the other features.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HoldFacts {
    pub playback_running: bool,
    pub standby: bool,
    pub save_state_loading: bool,
    pub was_airborne: bool,
    /// The mash queue's current action asks for the shield (`SHIELD`, or `AIR_DODGE` while grounded).
    pub queue_requests_shield: bool,
}

/// "Should hold shield" (SPEC-cpu-05 §5 "Holding the shield").
pub fn should_hold(mode: ShieldMode, f: &HoldFacts) -> bool {
    !f.playback_running
        && !f.standby
        && !f.save_state_loading
        && !f.was_airborne
        && (f.queue_requests_shield || mode != ShieldMode::None)
}

/// Whether the current mash action asks for the shield: `SHIELD`, or `AIR_DODGE` while grounded.
pub fn queue_requests_shield(current: Option<Action>, grounded: bool) -> bool {
    matches!(current, Some(a) if a == Action::SHIELD || (a == Action::AIR_DODGE && grounded))
}

/// The answer of a guard-button query for a CPU body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonAnswer {
    /// No opinion: the original answer (or, for the jump buttons, SPEC-cpu-06's rule).
    Original,
    /// Report the button as held / not held.
    Held(bool),
}

/// The configured hold answers the guard query. The caller yields while a reaction owns the pad.
pub fn guard_button(on_query: bool, hold: bool) -> ButtonAnswer {
    if hold { ButtonAnswer::Held(on_query) } else { ButtonAnswer::Original }
}

/// What the script continuation reads when the body has just left shieldstun.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OosFacts {
    /// The previous native status was `GUARD_DAMAGE`, and the current status differs.
    pub left_shieldstun: bool,
    /// The body is still shielding.
    pub shielding: bool,
    /// The parry animation is playing.
    pub in_parry: bool,
}

/// One body's shield state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shield {
    /// Hits on shield still to take before an out-of-shield action (the offset).
    pub offset: u16,
    /// Reaction frames rolled on the first frame of the latest shieldstun.
    pub reaction: u16,
    /// The latch "was in shieldstun" (edge detection).
    pub was_in_shieldstun: bool,
    /// This hit can buffer a shieldstun action once, after its offset and reaction time.
    reaction_pending: bool,
    /// Hold: the first hit on this shield has happened, so normal decay applies.
    pub decay_enabled: bool,
    /// The tilt direction held (an index of the Direction list), re-read on a reset and on a row change.
    pub tilt: Option<u8>,
}

impl Shield {
    pub const fn new() -> Self {
        Self { offset: 0, reaction: 0, was_in_shieldstun: false, reaction_pending: false, decay_enabled: false, tilt: None }
    }

    /// Re-read the Shield Tilt row (the reset bundle, and the next CPU frame after the row changed).
    pub fn reread_tilt(&mut self, s: &CpuSettings) {
        self.tilt = s.shield_tilt;
    }

    /// The hit count before an out-of-shield action: the row's pick, plus the hit that is taken off as it lands.
    pub fn roll_offset(&mut self, s: &CpuSettings, rng: &mut Rng) {
        self.offset = s.oos_offset.pick(rng).saturating_add(1);
    }

    /// The per-frame part (SPEC-cpu-05 §5): the hit offset resets whenever the body is out of its shield (idle,
    /// hitstun, or straight back from an out-of-shield action: a held shield goes up on the same frame as `WAIT`);
    /// the first frame of each shieldstun rolls the reaction delay and takes one hit off the offset; the
    /// Hold decay flag drops whenever the status is not `GUARD`.
    pub fn frame(
        &mut self,
        s: &CpuSettings,
        rng: &mut Rng,
        out_of_shield: bool,
        in_shieldstun: bool,
        status_is_guard: bool,
        reaction_counter: &mut Counter,
    ) {
        if out_of_shield {
            self.roll_offset(s, rng);
            self.reaction_pending = false;
            reaction_counter.full_reset();
        }
        if in_shieldstun && !self.was_in_shieldstun {
            self.reaction = s.reaction_time.pick(rng);
            self.offset = self.offset.saturating_sub(1);
            self.reaction_pending = true;
            reaction_counter.full_reset();
        }
        self.was_in_shieldstun = in_shieldstun;
        if !status_is_guard {
            self.decay_enabled = false;
        }
    }

    /// After authentic shieldstun, buffer its action once. The reaction planner supplies the input
    /// using the live status on the CPU's next eligible controller sample.
    pub fn out_of_shield(&mut self, step: Step, f: &OosFacts) {
        if !f.left_shieldstun {
            return;
        }
        let Step { s, rng, counters, mash, ctx, .. } = step;
        if s.shield_state == ShieldMode::Hold {
            self.decay_enabled = true;
        }
        if !self.reaction_pending {
            return;
        }
        let counter = counters.get(CounterId::Reaction);
        if self.offset == 0 && f.shielding {
            if self.reaction != 0 {
                counter.counting = true;
            }
            if counter.frames < u32::from(self.reaction) || f.in_parry {
                return;
            }
            if s.trigger_on(trigger::SHIELDSTUN) {
                let row = s.overrides[situation::SHIELDSTUN];
                let row = if row.is_empty() { s.mash_state } else { row };
                mash.external_buffer(s, rng, ctx, &row);
            }
        }
        self.reaction_pending = false;
        counter.full_reset();
    }

    /// The stick the shield tilt answers for a body whose tilt is held (`None`: the native stick).
    pub fn tilt_stick(&self, player_x: f32, cpu_x: f32) -> Option<(f32, f32)> {
        self.tilt.map(|dir| stick_vector(dir, player_x, cpu_x))
    }
}
