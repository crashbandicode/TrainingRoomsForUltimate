//! The save-state rows of the settings as one small `Copy` value the per-frame code reads without
//! allocating (`model::settings::Snapshot` keeps rows in vectors). Built from a snapshot at boot and at
//! every menu commit; the runtime replaces the published copy as a whole (the same contract as
//! `model::cpu::settings::CpuSettings`).

use serde_json::Value;

use super::buff::{self, Cells};
use crate::model::cpu::settings::Weights;
use crate::model::settings::Snapshot;

/// Mirroring (SPEC-state-01 §2.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mirroring {
    #[default]
    None,
    Alternate,
    Random,
}

/// How a load treats a role's damage (Save Dmg, SPEC-state-01 §5.3 step 8a).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DamageMode {
    /// Leave the respawn damage (0%).
    #[default]
    Default,
    /// The saved percent.
    SaveState,
    /// Uniform between the range's two ends.
    Random,
}

/// The Buffs editor's kept keys, `[Player, CPU]`: each a flat array of a role's cells.
pub const BUFF_KEYS: [&str; 2] = ["player_buffs", "cpu_buffs"];

/// Each role's buff cells, `[Player, CPU]` (`buff::DEFS` names the indices; `0` is Natural).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Buffs {
    pub cells: [Cells; 2],
}

impl Default for Buffs {
    fn default() -> Self {
        Self { cells: [[0; buff::CELLS]; 2] }
    }
}

impl Buffs {
    /// One role's kept array: a short one pads Natural, and a value its cell does not take reads Natural. The decoder of the
    /// published settings, the editor and the defaults alike.
    pub fn decode(value: Option<&Value>) -> Cells {
        let items = value.and_then(Value::as_array);
        let mut cells = [0; buff::CELLS];
        for d in buff::DEFS.iter().filter(|d| d.index != buff::NONE) {
            let at = usize::from(d.index);
            let v = items.and_then(|a| a.get(at)).and_then(Value::as_u64).map_or(0, |v| v.min(255) as u8);
            cells[at] = d.domain.normal(v);
        }
        cells
    }

    pub fn encode(cells: &Cells) -> Value {
        Value::Array(cells.iter().map(|v| Value::from(*v)).collect())
    }

    pub fn from_snapshot(snapshot: &Snapshot) -> Self {
        Self { cells: BUFF_KEYS.map(|key| Self::decode(snapshot.extra().get(key))) }
    }

    /// Whether the fighter has an override to apply on a load or drill start, for Player (0) or CPU (1).
    /// Nana answers for the Ice Climbers because her placement starts their wait.
    pub fn selected(&self, role: usize, kind: i32) -> bool {
        let cells = &self.cells[role & 1];
        match buff::BuffKind::of(kind) {
            Some(buff::BuffKind::Joker) => cells[4] != 0,
            Some(fighter) => buff::defs(fighter).iter().any(|d| d.value(cells) != 0),
            None => false,
        }
    }
}

/// The state rows, as a hook reads them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StateSettings {
    pub enable: bool,
    /// Save State Slot, `0..SLOTS`.
    pub slot: u8,
    pub randomize: Weights<5>,
    pub mirroring: Mirroring,
    pub autoload: bool,
    pub respawn_invincibility: bool,
    pub damage_player: DamageMode,
    /// Player damage range in half percents.
    pub limits_player: (u16, u16),
    pub damage_cpu: DamageMode,
    /// CPU damage range in half percents.
    pub limits_cpu: (u16, u16),
    pub buffs: Buffs,
}

impl Default for StateSettings {
    fn default() -> Self {
        StateSettings {
            enable: true,
            slot: 0,
            randomize: Weights::default(),
            mirroring: Mirroring::None,
            autoload: false,
            respawn_invincibility: false,
            damage_player: DamageMode::Default,
            limits_player: (0, 300),
            damage_cpu: DamageMode::Default,
            limits_cpu: (0, 300),
            buffs: Buffs { cells: [[0; buff::CELLS]; 2] },
        }
    }
}

fn first(row: Option<&[u8]>) -> Option<usize> {
    row?.iter().position(|v| *v != 0)
}

fn on(row: Option<&[u8]>, default: bool) -> bool {
    // `OnOff` is `[On, Off]`.
    match first(row) {
        Some(0) => true,
        Some(_) => false,
        None => default,
    }
}

fn damage(row: Option<&[u8]>) -> DamageMode {
    match first(row) {
        Some(1) => DamageMode::SaveState,
        Some(2) => DamageMode::Random,
        _ => DamageMode::Default,
    }
}

fn limits(row: Option<&[u8]>) -> (u16, u16) {
    match row {
        Some(row) => super::super::settings::half_ends(row),
        None => (0, 300),
    }
}

impl StateSettings {
    pub fn from_snapshot(snapshot: &Snapshot) -> Self {
        let row = |id: &str| snapshot.get(id);
        StateSettings {
            enable: on(row("save_state_enable"), true),
            slot: first(row("save_state_slot")).map_or(0, |i| i.min(4) as u8),
            randomize: Weights::from_row(row("randomize_slots").unwrap_or(&[])),
            mirroring: match first(row("save_state_mirroring")) {
                Some(1) => Mirroring::Alternate,
                Some(2) => Mirroring::Random,
                _ => Mirroring::None,
            },
            autoload: on(row("save_state_autoload"), false),
            respawn_invincibility: on(row("respawn_invincibility"), false),
            damage_player: damage(row("save_damage_player")),
            limits_player: limits(row("save_damage_limits_player")),
            damage_cpu: damage(row("save_damage_cpu")),
            limits_cpu: limits(row("save_damage_limits_cpu")),
            buffs: Buffs::from_snapshot(snapshot),
        }
    }
}
