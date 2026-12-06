//! Submit one mapped input at the native CPU controller. The game interprets that input for the
//! current fighter, held item and facing. A new native action acknowledges the press.
use super::command::CmdFacts;
use super::counter::CounterId;
use super::ids::{Table, C};
use super::mash::{Action, Mash};
use super::reaction_pad::{sample, PadPhase};
use super::role::FighterKey;
use super::state::Cpu;
use super::status::{self, Situation};
use super::throw::attack_angle_value;
use crate::model::recording::Inject;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Press {
    #[default]
    Ready,
    Separated,
    Sent(i32),
    InAction(i32),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Delivery {
    press: Press,
    pub(super) owns_pad: bool,
}

impl Delivery {
    pub const fn idle() -> Self {
        Self { press: Press::Ready, owns_pad: false }
    }
    pub fn active(self) -> bool {
        self.owns_pad || self.press != Press::Ready
    }
}

fn needs_shield_release(action: Action) -> bool {
    matches!(action, Action::JAB | Action::F_TILT | Action::U_TILT | Action::D_TILT |
        Action::F_SMASH | Action::D_SMASH | Action::NEUTRAL_B | Action::SIDE_B | Action::DOWN_B |
        Action::DASH | Action::DASH_ATTACK)
}

/// Shield drop, launch, landing and forced interruptions aren't the native action which consumed
/// the final button. No fighter, item, or predicted attack status participates in this decision.
fn observed_action(t: &Table, f: &CmdFacts, action: Action, from: i32) -> bool {
    let st = f.status;
    if st == from || status::in_hitstun(t, st) || status::in_tumble(t, st) || status::in_clatter(t, st)
        || status::in_landing(t, st) || t.is(C::StatusGuardOff, st) || t.is(C::StatusGuardDamage, st)
        || t.is(C::StatusWait, st) || t.is(C::StatusFall, st) || t.is(C::StatusFallAerial, st) {
        return false;
    }
    !(action.is_aerial() && (t.is(C::StatusJumpSquat, st) || t.is(C::StatusJump, st)))
}

impl Mash {
    fn acknowledge(&mut self, f: &CmdFacts, action: Action) {
        self.complete();
        self.rolled.angle_status = self.rolled.attack_angle.map(|_| f.status);
        self.rolled.drift_status = action.is_aerial().then_some(f.status);
        self.delivery.press = Press::InAction(f.status);
    }
}

impl Cpu {
    /// The admitted AI epilogue calls once per controller sample. The second result requests a
    /// playback interrupt; a Playback Slot always stays in the recorder's queue.
    pub fn reaction_frame(&mut self, key: FighterKey, f: &CmdFacts, facing: i8, stock: Inject) -> (Option<Inject>, bool) {
        let ctx = self.context();
        let fighter = &mut self.fighters[key.index()];
        let mash = &mut fighter.mash;
        let t = &self.ids;
        fighter.seen.status = f.status;
        fighter.seen.situation = f.situation;
        mash.delivery.owns_pad = false;
        if self.save_loading {
            return (None, false);
        }
        if let Press::InAction(status) = mash.delivery.press {
            if f.status == status {
                return (None, false);
            }
            mash.delivery.press = Press::Ready;
        }
        if mash.rolled.angle_status.is_some_and(|st| st != f.status) {
            mash.rolled.angle_status = None;
            mash.rolled.attack_angle = None;
        }
        if mash.rolled.drift_status != Some(f.status) {
            mash.rolled.drift_status = None;
        }

        let out = mash.check_buffer(t, &self.settings, &mut self.rng, ctx, f, false);
        let Some(action) = mash.queue.current() else { return (None, out.stop_playback) };
        if action.is_playback() || ctx.playback.running {
            return (None, out.stop_playback);
        }
        let grounded = f.situation == Situation::Ground;
        let in_guard = t.is(C::StatusGuard, f.status) || t.is(C::StatusGuardOn, f.status);
        if let Press::Sent(from) = mash.delivery.press {
            if observed_action(t, f, action, from) || (in_guard && matches!(action, Action::AIR_DODGE | Action::SHIELD)) {
                // Preserve the stick on the first action sample: the native aerial/angle may still read it.
                let angle = attack_angle_value(mash, false, false);
                mash.acknowledge(f, action);
                let tail = if action.is_aerial() || angle.is_some() {
                    sample(action, facing, PadPhase::Action { air_dodge: None, attack_angle: angle })
                        .map(|pad| Inject { buttons: 0, ..pad })
                } else {
                    Some(Inject::NEUTRAL)
                };
                mash.delivery.owns_pad = true;
                return (tail, false);
            }
        }
        if status::in_shieldstun(t, f.status, f.prev_status) || f.in_parry {
            return (None, false);
        }
        let dash = t.is(C::StatusDash, f.status);
        let in_squat = t.is(C::StatusJumpSquat, f.status);
        let pressed = matches!(mash.delivery.press, Press::Sent(_));
        if !(pressed || f.actionable || in_squat || (action == Action::DASH_ATTACK && dash)) {
            return (None, false);
        }

        let mut final_press = true;
        let phase = if (in_guard || t.is(C::StatusGuardOff, f.status)) && needs_shield_release(action) {
            final_press = false;
            PadPhase::Release
        } else if grounded && matches!(action, Action::AIR_DODGE | Action::SHIELD) {
            PadPhase::Guard
        } else if action.is_aerial() && grounded && (mash.rolled.full_hop || mash.rolled.falling_aerial || mash.rolled.aerial_delay != 0) {
            final_press = false;
            if in_squat && !mash.rolled.full_hop { PadPhase::Release } else { PadPhase::Jump }
        } else if action.is_aerial() && !grounded &&
            ((mash.rolled.falling_aerial && !f.falling) || (mash.rolled.aerial_delay != 0 &&
            (!f.cont_attack_air || fighter.counters.get(CounterId::Aerial).should_delay(mash.rolled.aerial_delay)))) {
            return (None, false);
        } else if action == Action::DASH_ATTACK && !dash {
            if !f.cont_dash { return (None, false); }
            final_press = false;
            PadPhase::Dash
        } else if action == Action::DASH_ATTACK {
            PadPhase::DashAttack
        } else {
            if (action == Action::GRAB && f.invalid_catch_frame != 0) ||
                (matches!(action, Action::SHIELD | Action::JAB) && !grounded) ||
                (action == Action::DASH && !f.cont_dash) {
                return (None, false);
            }
            if !pressed && action.is_aerial() && !grounded {
                fighter.counters.get(CounterId::Aerial).full_reset();
            }
            let air_dodge = if action == Action::AIR_DODGE && !grounded {
                fighter.defence.air_dodge_case.map(|dir| super::defence::stick_vector(dir, f.relative_x, 0.0))
            } else { None };
            PadPhase::Action { air_dodge, attack_angle: attack_angle_value(mash, f.situation == Situation::Cliff, false) }
        };
        let Some(mut pad) = sample(action, facing, phase) else { return (None, false) };
        if final_press && action.is_aerial() && grounded {
            // The native short-hop aerial shortcut is Jump plus Attack on the same sample.
            pad.buttons |= super::reaction_pad::JUMP;
        }
        if final_press && !pressed {
            // If stock already holds the very same button, separate the new edge once. An existing
            // shield accompanies a roll/spot-dodge flick without a guard release.
            if mash.delivery.press == Press::Ready && stock.buttons & pad.buttons != 0 &&
                !matches!(action, Action::ROLL_F | Action::ROLL_B | Action::SPOT_DODGE | Action::SHIELD | Action::AIR_DODGE) {
                mash.delivery.press = Press::Separated;
                pad = Inject::NEUTRAL;
            } else {
                mash.delivery.press = Press::Sent(f.status);
            }
        }
        mash.delivery.owns_pad = true;
        (Some(pad), false)
    }
}
