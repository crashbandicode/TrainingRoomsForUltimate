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
    DroppingShield,
    Launching,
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
        Self {
            press: Press::Ready,
            owns_pad: false,
        }
    }
    pub fn active(self) -> bool {
        self.owns_pad || self.press != Press::Ready
    }
}

fn needs_shield_release(action: Action) -> bool {
    matches!(
        action,
        Action::JAB
            | Action::F_TILT
            | Action::U_TILT
            | Action::D_TILT
            | Action::F_SMASH
            | Action::D_SMASH
            | Action::NEUTRAL_B
            | Action::SIDE_B
            | Action::DOWN_B
            | Action::DASH
            | Action::DASH_ATTACK
    )
}

/// Shield drop, launch, landing and forced interruptions aren't the native action which consumed
/// the final button. No fighter, item, or predicted attack status participates in this decision.
fn observed_action(t: &Table, f: &CmdFacts, action: Action, from: i32) -> bool {
    let st = f.status;
    if st == from
        || status::in_hitstun(t, st)
        || status::in_tumble(t, st)
        || status::in_clatter(t, st)
        || status::in_landing(t, st)
        || t.is(C::StatusGuardOff, st)
        || t.is(C::StatusGuardDamage, st)
        || t.is(C::StatusWait, st)
        || t.is(C::StatusFall, st)
        || t.is(C::StatusFallAerial, st)
    {
        return false;
    }
    if (t.is(C::StatusGuardOn, st) || t.is(C::StatusGuard, st)) && !matches!(action, Action::SHIELD | Action::AIR_DODGE)
    {
        return false;
    }
    !(action.is_aerial() && (t.is(C::StatusJumpSquat, st) || t.is(C::StatusJump, st)))
}

impl Mash {
    fn next_phase(
        &mut self,
        t: &Table,
        f: &CmdFacts,
        action: Action,
        counters: &mut super::counter::Counters,
        air_dodge: Option<(f32, f32)>,
    ) -> Option<(PadPhase, bool)> {
        let grounded = f.situation == Situation::Ground;
        let in_guard = t.is(C::StatusGuard, f.status) || t.is(C::StatusGuardOn, f.status);
        if status::in_shieldstun(t, f.status, f.prev_status) || f.in_parry {
            return None;
        }
        let dash = t.is(C::StatusDash, f.status);
        let in_squat = t.is(C::StatusJumpSquat, f.status);
        let dropping = self.delivery.press == Press::DroppingShield;
        if !(f.actionable
            || in_squat
            || (dropping && t.is(C::StatusGuardOff, f.status))
            || (action == Action::DASH_ATTACK && dash))
        {
            return None;
        }

        let mut final_press = true;
        let phase = if (in_guard || t.is(C::StatusGuardOff, f.status)) && needs_shield_release(action) {
            final_press = false;
            self.delivery.press = Press::DroppingShield;
            PadPhase::Release
        } else if grounded && !in_guard && matches!(action, Action::ROLL_F | Action::ROLL_B | Action::SPOT_DODGE) {
            // From standstill, hold Guard first. Flick the stick when the game raises the shield.
            final_press = false;
            PadPhase::Guard
        } else if grounded && matches!(action, Action::AIR_DODGE | Action::SHIELD) {
            PadPhase::Guard
        } else if action.is_aerial()
            && grounded
            && (in_guard
                || self.delivery.press == Press::Launching
                || self.rolled.full_hop
                || self.rolled.falling_aerial
                || self.rolled.aerial_delay != 0)
        {
            final_press = false;
            self.delivery.press = Press::Launching;
            if in_squat && !self.rolled.full_hop {
                PadPhase::Release
            } else {
                PadPhase::Jump
            }
        } else if action.is_aerial()
            && !grounded
            && ((self.rolled.falling_aerial && !f.falling)
                || (self.rolled.aerial_delay != 0
                    && (!f.cont_attack_air || counters.get(CounterId::Aerial).should_delay(self.rolled.aerial_delay))))
        {
            return None;
        } else if action == Action::DASH_ATTACK && !dash {
            if !f.cont_dash {
                return None;
            }
            final_press = false;
            PadPhase::Dash
        } else if action == Action::DASH_ATTACK {
            PadPhase::DashAttack
        } else {
            if (action == Action::GRAB && f.invalid_catch_frame != 0)
                || (matches!(action, Action::SHIELD | Action::JAB) && !grounded)
                || (action == Action::DASH && !f.cont_dash)
            {
                return None;
            }
            if action.is_aerial() && !grounded {
                counters.get(CounterId::Aerial).full_reset();
            }
            let air_dodge = if action == Action::AIR_DODGE && !grounded {
                air_dodge
            } else {
                None
            };
            PadPhase::Action {
                air_dodge,
                attack_angle: attack_angle_value(self, f.situation == Situation::Cliff, false),
            }
        };
        Some((phase, final_press))
    }

    // Holding Attack or a flick until a status changes can charge a smash or add an extra jump.
    // Release the button on the next poll. Preserve a directional aerial or angle until the game
    // reads it, and a legitimate held guard or full hop for as long as that input is required.
    fn after_press(&self, action: Action, facing: i8, f: &CmdFacts, t: &Table, accepted: bool) -> Inject {
        let angle = attack_angle_value(self, false, false);
        if action.is_aerial() || matches!(action, Action::F_TILT | Action::F_SMASH) {
            return sample(
                action,
                facing,
                PadPhase::Action {
                    attack_angle: angle,
                    air_dodge: None,
                },
            )
            .map(|pad| Inject { buttons: 0, ..pad })
            .unwrap_or(Inject::NEUTRAL);
        }
        let hold_guard = action == Action::SHIELD
            || action == Action::AIR_DODGE && f.situation == Situation::Ground
            || !accepted && matches!(action, Action::SPOT_DODGE | Action::ROLL_F | Action::ROLL_B);
        if hold_guard {
            return Inject {
                buttons: super::reaction_pad::GUARD,
                ..Inject::NEUTRAL
            };
        }
        if action == Action::JUMP && self.rolled.full_hop && t.is(C::StatusJumpSquat, f.status) {
            return Inject {
                buttons: super::reaction_pad::JUMP,
                ..Inject::NEUTRAL
            };
        }
        Inject::NEUTRAL
    }

    fn acknowledge(&mut self, f: &CmdFacts, action: Action) {
        self.complete();
        self.rolled.angle_status = self.rolled.attack_angle.map(|_| f.status);
        self.rolled.drift_status = action.is_aerial().then_some(f.status);
        self.delivery.press = Press::InAction(f.status);
    }
}

impl Cpu {
    /// Called with the CPU table already acquired. The native controller owner validates
    /// the scene again before it writes a pad.
    pub fn in_reaction_session<R>(
        &mut self,
        clock: &crate::model::scene::session::PracticeClock,
        session: crate::model::scene::session::Session,
        apply: impl FnOnce(&mut Self) -> R,
    ) -> Option<R> {
        clock.owns(session).then(|| apply(self))
    }

    pub fn wants_playback_interrupt(&self, key: FighterKey) -> bool {
        self.playback.running
            && !self.playback.recording
            && !self.playback.standby
            && !self.playback.queued
            && self.settings.playback_mash
            && !self.save_loading
            && self.wants_reaction(key)
    }

    /// Active playback keeps its controller. Its owner can observe the menu's interrupt rule
    /// without submitting an input or advancing the physical press.
    pub fn reaction_interrupt(&self, key: FighterKey, f: &CmdFacts) -> bool {
        let ctx = self.context();
        if !self.wants_playback_interrupt(key) {
            return false;
        }
        // Peek at exactly the roll that normal scheduling would make. The exclusive owner
        // retains both the queue and the RNG stream until the stop has been accepted.
        let mut mash = self.fighters[key.index()].mash;
        mash.check_buffer(&self.ids, &self.settings, &mut self.rng.clone(), ctx, f, false)
            .stop_playback
    }

    /// The admitted AI epilogue calls once per controller sample. The second result requests a
    /// playback interrupt; a Playback Slot always stays in the recorder's queue.
    pub fn reaction_frame(
        &mut self,
        key: FighterKey,
        f: &CmdFacts,
        facing: i8,
        stock: Inject,
    ) -> (Option<Inject>, bool) {
        if self.playback.running {
            return (None, self.reaction_interrupt(key, f));
        }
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
            // A follow-up may use a legal cancel window, including Jump from held Guard.
            if f.status == status && (mash.queue.is_empty() || !f.actionable) {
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
        let Some(action) = mash.queue.current() else {
            return (None, out.stop_playback);
        };
        if action.is_playback() {
            return (None, out.stop_playback);
        }
        let grounded = f.situation == Situation::Ground;
        let in_guard = t.is(C::StatusGuard, f.status) || t.is(C::StatusGuardOn, f.status);
        if let Press::Sent(from) = mash.delivery.press {
            let accepted = observed_action(t, f, action, from)
                || (in_guard && matches!(action, Action::AIR_DODGE | Action::SHIELD));
            let pad = mash.after_press(action, facing, f, t, accepted);
            if accepted {
                mash.acknowledge(f, action);
            }
            mash.delivery.owns_pad = true;
            return (Some(pad), false);
        }
        let air_dodge = fighter
            .defence
            .air_dodge_case
            .map(|dir| super::defence::stick_vector(dir, f.relative_x, 0.0));
        let Some((phase, final_press)) = mash.next_phase(t, f, action, &mut fighter.counters, air_dodge) else {
            return (None, false);
        };
        let Some(mut pad) = sample(action, facing, phase) else {
            return (None, false);
        };
        if final_press && action.is_aerial() && grounded {
            // The native short-hop aerial shortcut is Jump plus Attack on the same sample.
            pad.buttons |= super::reaction_pad::JUMP;
        }
        if final_press {
            // If stock already holds the very same button, separate the new edge once. An existing
            // shield accompanies a roll/spot-dodge flick without a guard release.
            if mash.delivery.press == Press::Ready
                && stock.buttons & pad.buttons != 0
                && !matches!(
                    action,
                    Action::ROLL_F | Action::ROLL_B | Action::SPOT_DODGE | Action::SHIELD | Action::AIR_DODGE
                )
            {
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
