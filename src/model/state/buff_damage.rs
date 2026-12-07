//! Decisions for damage read or restored at the start of a training exercise.
//! The game derives Terry GO and Lucario Aura from damage after the start.

use core::fmt::Write;

use crate::model::notify::{Body, BODY_MAX};
use crate::model::storage::FixedPath;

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
pub enum DamageWrite {
    Restore(f32),
    Adjust(f32),
}

impl DamageWrite {
    /// Queue a loaded target as stock Training does: release the second lock for the write,
    /// then restore it before the next game step publishes the damage. Ordinary presets keep
    /// their existing write and a missing native pair leaves the legacy load available.
    pub fn apply<R: FnOnce() -> bool, S: FnMut(bool)>(
        self,
        lock: impl FnOnce() -> Option<(R, S)>,
        write: impl FnOnce(f32),
    ) {
        let (Self::Restore(target) | Self::Adjust(target)) = self;
        let controls = if matches!(self, Self::Restore(_)) { lock() } else { None };
        if let Some((read, mut set)) = controls {
            let prior = read();
            set(false);
            write(target);
            set(prior);
        } else {
            write(target);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    Unchanged,
    Changed { from: f32, to: f32 },
    Unavailable,
}

impl Outcome {
    /// A loaded percent is an absolute target. A standalone preset uses ordinary damage adjustment.
    pub fn damage_write(self, ordinary: Option<f32>) -> Option<DamageWrite> {
        let target = match self {
            Self::Changed { to, .. } => to,
            Self::Unchanged | Self::Unavailable => ordinary?,
        };
        Some(if ordinary.is_some() { DamageWrite::Restore(target) } else { DamageWrite::Adjust(target) })
    }
}

/// Adjust the established damage with the live threshold or aura point. `None` as a preset is Natural.
pub fn adjust(preset: Option<Preset>, before: f32, boundary: Option<f32>) -> Outcome {
    let Some(preset) = preset else {
        return Outcome::Unchanged;
    };
    let Some(boundary) = boundary.filter(|point| point.is_finite() && *point >= 0.0) else {
        return Outcome::Unavailable;
    };
    if !before.is_finite() || before < 0.0 {
        return Outcome::Unavailable;
    }

    let to = match preset {
        Preset::TerryOff | Preset::TerryActive if boundary == 0.0 => return Outcome::Unavailable,
        // Use a full percentage point below the threshold so the HUD also reads below it.
        Preset::TerryOff if before >= boundary => (boundary - 1.0).max(0.0),
        Preset::TerryOff => before,
        Preset::TerryActive => before.max(boundary),
        Preset::AuraMinimum | Preset::AuraNormal | Preset::AuraMaximum => boundary,
    };
    if to == before {
        Outcome::Unchanged
    } else {
        Outcome::Changed { from: before, to }
    }
}

pub fn notice(cpu: bool, preset: Preset, outcome: Outcome) -> Option<Body> {
    let role = if cpu { "CPU" } else { "Player" };
    let label = match preset {
        Preset::TerryOff => "Terry GO Off",
        Preset::TerryActive => "Terry GO Active",
        Preset::AuraMinimum => "Lucario Aura Minimum",
        Preset::AuraNormal => "Lucario Aura Normal",
        Preset::AuraMaximum => "Lucario Aura Maximum",
    };
    match outcome {
        Outcome::Unchanged => None,
        // The label keeps its own line; the percents or the reason start the next (`notice_box::wrap` keeps a newline).
        Outcome::Unavailable => Some(Body::joined(&[role, " ", label, "\nno live damage preset"])),
        Outcome::Changed { from, to } => {
            let mut text = FixedPath::<BODY_MAX>::new();
            let _ = write!(text, "{role} {label}\n{from}% → {to}%");
            Some(Body::copied(text.as_str()))
        }
    }
}
