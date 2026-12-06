//! One owned mapped controller sample for a CPU Mash action. The caller owns eligibility and timing.

use super::mash::Action;
use crate::model::recording::Inject;

// The game's mapped buttons, shared by the frame-strip reader and the CPU pad writer.
const ATTACK: u32 = 0x1;
const SPECIAL: u32 = 0x2;
pub(super) const JUMP: u32 = 0x4;
pub(super) const GUARD: u32 = 0x8;
const GRAB: u32 = 0x10;

// A partial deflection for tilt rather than the full deflection used for a smash.
const TILT: f32 = 0.6;
const ANGLE_Y: f32 = 0.35;
// Complement of ANGLE_Y on a unit circle.
const ANGLED_SMASH_X: f32 = 0.936_749_7;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum PadPhase {
    Release,
    Guard,
    Jump,
    Dash,
    DashAttack,
    Action {
        /// Stage-relative axes from the air-dodge setting, or None for a neutral Guard sample.
        air_dodge: Option<(f32, f32)>,
        /// The configured side-attack angle: -1 down, 0 level or 1 up.
        attack_angle: Option<f32>,
    },
}

fn pad(buttons: u32, stick_x: f32, stick_y: f32) -> Inject {
    let dead_zone = |axis: f32| if axis.abs() < 0.2 { 0.0 } else { axis };
    Inject {
        buttons,
        stick_x,
        stick_y,
        clamped_x: dead_zone(stick_x),
        clamped_y: dead_zone(stick_y),
    }
}

/// Playback slots keep the recorder's path. Every other result owns the mapped buttons and left
/// stick for this sample. The caller uses the current body's facing and supplies the action phase.
pub(super) fn sample(action: Action, facing: i8, phase: PadPhase) -> Option<Inject> {
    if action.0 >= Action::PLAYBACK_FIRST {
        return None;
    }
    let forward = if facing < 0 { -1.0 } else { 1.0 };
    Some(match phase {
        PadPhase::Release => Inject::NEUTRAL,
        PadPhase::Guard => pad(GUARD, 0.0, 0.0),
        PadPhase::Jump => pad(JUMP, 0.0, 0.0),
        PadPhase::Dash => pad(0, forward, 0.0),
        PadPhase::DashAttack => pad(ATTACK, 0.0, 0.0),
        PadPhase::Action {
            air_dodge,
            attack_angle,
        } => match action {
            Action::AIR_DODGE => {
                let (x, y) = air_dodge.unwrap_or((0.0, 0.0));
                pad(GUARD, x, y)
            }
            Action::JUMP => pad(JUMP, 0.0, 0.0),
            Action::SHIELD => pad(GUARD, 0.0, 0.0),
            Action::SPOT_DODGE => pad(GUARD, 0.0, -1.0),
            Action::ROLL_F => pad(GUARD, forward, 0.0),
            Action::ROLL_B => pad(GUARD, -forward, 0.0),
            Action::NAIR | Action::JAB => pad(ATTACK, 0.0, 0.0),
            Action::FAIR => pad(ATTACK, forward, 0.0),
            Action::BAIR => pad(ATTACK, -forward, 0.0),
            Action::UAIR | Action::U_SMASH => pad(ATTACK, 0.0, 1.0),
            Action::DAIR | Action::D_SMASH => pad(ATTACK, 0.0, -1.0),
            Action::NEUTRAL_B => pad(SPECIAL, 0.0, 0.0),
            Action::SIDE_B => pad(SPECIAL, forward, 0.0),
            Action::UP_B => pad(SPECIAL, 0.0, 1.0),
            Action::DOWN_B => pad(SPECIAL, 0.0, -1.0),
            Action::F_SMASH | Action::F_TILT => {
                // Keep X dominant. An angled smash keeps a full-length radial flick.
                let y = attack_angle.unwrap_or(0.0) * ANGLE_Y;
                let x = if action == Action::F_TILT {
                    TILT
                } else if y == 0.0 {
                    1.0
                } else {
                    ANGLED_SMASH_X
                };
                pad(ATTACK, x * forward, y)
            }
            Action::U_TILT => pad(ATTACK, 0.0, TILT),
            Action::D_TILT => pad(ATTACK, 0.0, -TILT),
            Action::GRAB => pad(GRAB, 0.0, 0.0),
            Action::DASH | Action::DASH_ATTACK => pad(0, forward, 0.0),
            _ => return None,
        },
    })
}

#[cfg(test)]
mod tests {
    lib_unit_tests! {
        use super::*;

        const PRESS: PadPhase = PadPhase::Action { air_dodge: None, attack_angle: None };

        #[test]
        fn reaction_pad_maps_each_live_action_in_both_facings() {
            let cases = [
                (Action::AIR_DODGE, 0x8, 0.0, 0.0),
                (Action::JUMP, 0x4, 0.0, 0.0),
                (Action::SHIELD, 0x8, 0.0, 0.0),
                (Action::SPOT_DODGE, 0x8, 0.0, -1.0),
                (Action::ROLL_F, 0x8, 1.0, 0.0),
                (Action::ROLL_B, 0x8, -1.0, 0.0),
                (Action::NAIR, 0x1, 0.0, 0.0),
                (Action::FAIR, 0x1, 1.0, 0.0),
                (Action::BAIR, 0x1, -1.0, 0.0),
                (Action::UAIR, 0x1, 0.0, 1.0),
                (Action::DAIR, 0x1, 0.0, -1.0),
                (Action::NEUTRAL_B, 0x2, 0.0, 0.0),
                (Action::SIDE_B, 0x2, 1.0, 0.0),
                (Action::UP_B, 0x2, 0.0, 1.0),
                (Action::DOWN_B, 0x2, 0.0, -1.0),
                (Action::F_SMASH, 0x1, 1.0, 0.0),
                (Action::U_SMASH, 0x1, 0.0, 1.0),
                (Action::D_SMASH, 0x1, 0.0, -1.0),
                (Action::JAB, 0x1, 0.0, 0.0),
                (Action::F_TILT, 0x1, 0.6, 0.0),
                (Action::U_TILT, 0x1, 0.0, 0.6),
                (Action::D_TILT, 0x1, 0.0, -0.6),
                (Action::GRAB, 0x10, 0.0, 0.0),
                (Action::DASH, 0, 1.0, 0.0),
                (Action::DASH_ATTACK, 0, 1.0, 0.0),
            ];
            assert_eq!(cases.len(), usize::from(Action::PLAYBACK_FIRST));
            for (index, (action, buttons, x, y)) in cases.into_iter().enumerate() {
                assert_eq!(usize::from(action.0), index);
                for facing in [-1, 1] {
                    let x = x * f32::from(facing);
                    assert_eq!(
                        sample(action, facing, PRESS),
                        Some(Inject { buttons, stick_x: x, stick_y: y, clamped_x: x, clamped_y: y }),
                        "action {action:?}, facing {facing}",
                    );
                }
            }
        }

        #[test]
        fn reaction_pad_distinguishes_preparation_from_attack() {
            assert_eq!(sample(Action::DAIR, 1, PadPhase::Release), Some(Inject::NEUTRAL));
            let jump = sample(Action::DAIR, 1, PadPhase::Jump).unwrap();
            let dair = sample(Action::DAIR, 1, PRESS).unwrap();
            assert_eq!((jump.buttons, jump.stick_y), (0x4, 0.0));
            assert_eq!((dair.buttons, dair.stick_y), (0x1, -1.0));

            let dash = sample(Action::DASH_ATTACK, -1, PadPhase::Dash).unwrap();
            let attack = sample(Action::DASH_ATTACK, -1, PadPhase::DashAttack).unwrap();
            assert_eq!((dash.buttons, dash.stick_x), (0, -1.0));
            assert_eq!((attack.buttons, attack.stick_x), (0x1, 0.0));
            assert_eq!(sample(Action::SPOT_DODGE, 1, PadPhase::Guard).unwrap().buttons, 0x8);
        }

        #[test]
        fn reaction_pad_keeps_world_relative_air_dodge_axes() {
            let diagonal = core::f32::consts::FRAC_1_SQRT_2;
            let directional = PadPhase::Action { air_dodge: Some((-diagonal, diagonal)), attack_angle: None };
            for facing in [-1, 1] {
                let got = sample(Action::AIR_DODGE, facing, directional).unwrap();
                assert_eq!(got.buttons, 0x8);
                assert_eq!((got.stick_x, got.stick_y), (-diagonal, diagonal));
                assert_eq!((got.clamped_x, got.clamped_y), (-diagonal, diagonal));
            }
        }

        #[test]
        fn reaction_pad_applies_the_configured_angle_only_to_side_attacks() {
            for angle in [-1.0, 1.0] {
                let phase = PadPhase::Action { air_dodge: None, attack_angle: Some(angle) };
                for facing in [-1, 1] {
                    let tilt = sample(Action::F_TILT, facing, phase).unwrap();
                    let smash = sample(Action::F_SMASH, facing, phase).unwrap();
                    assert_eq!(tilt.stick_x, 0.6 * f32::from(facing));
                    assert_eq!(tilt.stick_y, 0.35 * angle);
                    assert_eq!(smash.stick_y, tilt.stick_y);
                    assert_eq!(smash.stick_x.signum(), f32::from(facing));
                    let length_squared = smash.stick_x * smash.stick_x + smash.stick_y * smash.stick_y;
                    assert!((length_squared - 1.0).abs() <= f32::EPSILON);
                    for action in [Action::JAB, Action::U_TILT, Action::D_SMASH, Action::DAIR, Action::SIDE_B] {
                        assert_eq!(sample(action, facing, phase), sample(action, facing, PRESS));
                    }
                }
            }
        }

        #[test]
        fn reaction_pad_never_claims_playback_slots() {
            for index in usize::from(Action::PLAYBACK_FIRST)..Action::COUNT {
                for phase in [
                    PadPhase::Release, PadPhase::Guard, PadPhase::Jump, PadPhase::Dash,
                    PadPhase::DashAttack, PRESS,
                ] {
                    assert_eq!(sample(Action(index as u8), 1, phase), None);
                }
            }
        }
    }
}
