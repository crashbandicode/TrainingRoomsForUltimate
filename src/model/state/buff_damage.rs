//! Damage decisions for the Terry GO and Lucario Aura presets.

use crate::model::notify::Body;

pub const NOTICE_HEADER: &str = "Damage Preset";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    TerryOff,
    TerryActive,
    AuraMinimum,
    AuraNormal,
    AuraMaximum,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    Unchanged,
    Changed { from: f32, to: f32 },
    Unavailable,
}

pub fn adjust(_preset: Option<Preset>, _before: f32, _boundary: Option<f32>) -> Outcome {
    Outcome::Unchanged
}

pub fn notice(_cpu: bool, _preset: Preset, _outcome: Outcome) -> Option<Body> {
    None
}
