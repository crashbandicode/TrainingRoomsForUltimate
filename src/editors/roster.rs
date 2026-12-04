//! The portrait roster grid (Player Character, CPU Character, Character Cycles, Kirby Hats): package 6's roster rules
//! (`engine::swap::roster_grid`: ranks, All, the shared Aegis / Pokemon Trainer slots and their previewed form) applied to the menu's
//! kept values, and the tile labels the menu draws. The approved menu's one-page 13 x 7 grid (MENU-PROPOSAL); the grid's cell `i` is
//! the roster grid's cell `i` (six rows of 13, a centred last row of 9).
//!
//! Values (the menu snapshot's kept keys, the forms the typed menu reads):
//! - a pick (`player_character`, `cpu_character`): one-hot over the roster catalog (`engine::swap::trio::CHOICES`);
//! - a cycle (`player_roster`, `cpu_roster`): ordered roster values with the stored form for each member;
//! - hat orders: `[all, ranks...]` over the same catalog.

use core::fmt::Write;

use serde::Deserialize;
use serde_json::Value;

use crate::engine::swap::cycle_members::{cycle_members, number_of, numbered, roster_of, slot_zero_exclusion};
use crate::engine::swap::roster_grid::{
    catalog_index, css_order, group_kind, group_rank, is_all, select_all, CellContent, CellInfo, Outcome, Role, RosterGrid, CELLS, ROWS,
};
use crate::engine::swap::ordered_roster::OrderedFighterRoster;
use crate::engine::swap::trio::{CostumeForm, TrioFighter, CHOICES};
use crate::model::fighter_choices::COSTUME_ROWS;
use crate::model::frame::{Frame, Text};
use crate::model::screens::TILE_GREYED;
use crate::model::menu::grid::RosterUse;
use crate::model::menu::input::Button;
use crate::model::menu::Menu;
use crate::model::state::buff::BuffKind;
use crate::model::state::settings::Buffs;

/// What a cycle grid numbers for one role (P-CYCLE, the rows' evidence): which catalog kinds carry a number (a mask over
/// `trio::CHOICES` indices), the highest number, and the slot-0 kind the 0 names.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Numbers {
    pub mask: [u64; 3],
    pub count: u8,
    pub slot_zero: Option<u32>,
}

/// What a press changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Nothing,
    /// The values of the active key changed: write them back.
    Changed,
    /// A on the fighter a pick already stores: it is still a load the player asked for (LEAD-1).
    /// For a numbered cycle member, A keeps its rank and commits any previewed form.
    Repicked,
    /// Toggle the active role's independent Ice Climbers preference.
    ToggleSolo,
    /// Only what is shown changed (a previewed form, the role).
    Shown,
}

/// The editor of one open roster grid: the roster rules' cursor-free state (role, previewed forms) for one use.
#[derive(Clone, Copy, Debug)]
pub struct RosterEditor {
    grid: RosterGrid,
    use_: RosterUse,
    mii: MiiTiles,
}

/// What this opening admits per Mii class tile (`[Brawler, Swordfighter, Gunner]`) and where each role's cycle returns
/// to. The picks and the hats come from `CatalogMenu`'s checks (`editors::mii::MiiList::tiles`): the fork's
/// `roster_excluded`, `mii_cycle_admitted`, `hat_cell_disabled` and `roster_slot_zero`
/// (`training_mod_tui/src/containers/app.rs` 563-685). Each cycle's Mii admission and both slot 0s are the runtime's
/// own, published (`character_roster::cycle_facts`), so the grid numbers exactly what cycles (P-CYCLE, P1-CYCLE). The
/// default admits no Mii tile and knows no slot 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MiiTiles {
    /// `alpha_player_cycle`: Player picks (a manual pick, not the cycle).
    pub player: [bool; 3],
    /// The Player cycle's admission as the Player Mii owner walks it (`cycle_members::player_admission`, published).
    pub player_cycle: [bool; 3],
    /// `alpha_cpu_cycle`: CPU picks (a manual pick, not the cycle).
    pub cpu: [bool; 3],
    /// The CPU cycle's admission as the CPU Mii owner walks it (`cycle_members::cpu_admission`, published).
    pub cpu_cycle: [bool; 3],
    /// `alpha_helper_hat`: Kirby hats.
    pub hat: [bool; 3],
    /// Each role's slot 0 as the runtime returns to it (`[Player, CPU]`: the scene's original kind), when a practice
    /// scene is up. The saved pick stands in otherwise.
    pub slot_zero: [Option<u32>; 2],
}

fn mii_class(kind: u32) -> Option<usize> {
    (0x48..=0x4a).contains(&kind).then(|| (kind - 0x48) as usize)
}

impl MiiTiles {
    /// Whether a Mii class tile may be chosen for this use and role; `None` for every other tile.
    pub fn admitted(&self, use_: RosterUse, role: Role, kind: u32) -> Option<bool> {
        let k = mii_class(kind).filter(|_| !matches!(use_, RosterUse::Mashout | RosterUse::Buffs))?;
        Some(match (use_, role) {
            (RosterUse::Hats, _) => self.hat[k],
            (RosterUse::PlayerPick, _) => self.player[k],
            (RosterUse::Cycles, Role::Player) => self.player_cycle[k],
            (RosterUse::CpuPick | RosterUse::PracticeCpu(_), _) => self.cpu[k],
            (RosterUse::Cycles, Role::Cpu) => self.cpu_cycle[k],
            // Mash out and Buffs admit what their tables list (the filter above returns first).
            (RosterUse::Mashout | RosterUse::Buffs, _) => true,
        })
    }

    /// The fork's `roster_slot_zero` for a Mii original: a class the role's cycle does not number (for the CPU, its
    /// captured Mii has no other configuration of the class). Any other original keeps its slot 0.
    fn original_slot_zero(&self, role: Role, kind: u32) -> bool {
        let Some(k) = mii_class(kind) else { return true };
        match role {
            Role::Cpu => !self.cpu_cycle[k],
            Role::Player => !self.player_cycle[k],
        }
    }
}

/// The worker's roster editor lives only while its own grid is the top screen: leaving the grid (B, or L / R to
/// another page) drops it, with any form previewed and not picked, so the next opening starts from the saved values.
pub fn retain(editor: &mut Option<RosterEditor>, menu: &Menu) {
    use crate::model::menu::{grid::GridKind, Screen};
    let open = match menu.screen() {
        Some(Screen::Grid { layout, .. }) => match layout.kind {
            GridKind::Roster(use_) => Some(use_),
            _ => None,
        },
        _ => None,
    };
    if editor.is_some_and(|e| Some(e.use_()) != open) {
        *editor = None;
    }
}

fn kinds() -> Vec<u32> {
    CHOICES.iter().map(|(kind, _)| *kind).collect()
}

impl RosterEditor {
    pub fn new(use_: RosterUse) -> Self {
        let role = if matches!(use_, RosterUse::CpuPick | RosterUse::PracticeCpu(_)) {
            Role::Cpu
        } else {
            Role::Player
        };
        Self { grid: RosterGrid::new(role), use_, mii: MiiTiles::default() }
    }

    /// Start each role on its saved costume previews.
    pub fn from_menu(use_: RosterUse, menu: &Menu) -> Self {
        let mut editor = Self::new(use_);
        editor.restore_costume_previews(menu);
        editor
    }

    fn restore_costume_previews(&mut self, menu: &Menu) {
        self.grid.clear_costume_previews();
        let kept = menu.kept(self.key());
        if self.use_ == RosterUse::Cycles {
            let roster = Self::kept_cycle(kept);
            for row in COSTUME_ROWS {
                if let Some(choice) = roster.choice(row.kind) {
                    self.grid.set_costume_preview(choice);
                }
            }
        } else if self.pick() {
            if let Some(choice) = kept.and_then(|value| TrioFighter::deserialize(value).ok()) {
                self.grid.set_costume_preview(choice);
            }
        }
    }

    /// This opening's Mii admissions (the worker sets them from the mounted catalog before a press or a draw).
    pub fn set_mii(&mut self, mii: MiiTiles) {
        self.mii = mii;
    }

    /// A Mii class tile the catalog does not admit for the editing role: it cannot be chosen and draws greyed.
    fn mii_blocked(&self, kind: u32) -> bool {
        self.mii.admitted(self.use_, self.grid.role(), kind) == Some(false)
    }

    fn selectable(&self, info: CellInfo) -> bool {
        use crate::model::mashout::picker::{self, Chip};
        match info.content {
            CellContent::Fighter(kind) => match self.use_ {
                RosterUse::Buffs => BuffKind::of(kind as i32).is_some(),
                RosterUse::Mashout => picker::pickable(Chip::Fighter(kind)),
                _ => !self.mii_blocked(kind),
            },
            CellContent::All => self.use_ != RosterUse::Buffs && !self.pick(),
            CellContent::Unsupported => false,
        }
    }

    fn step(&self, cell: usize, button: Button) -> Option<usize> {
        let here = self.grid.info(cell)?;
        let admitted = |&i: &usize| self.grid.info(i).is_some_and(|info| self.selectable(info));
        if matches!(button, Button::Left | Button::Right) {
            return (1..=CELLS).map(|n| {
                (cell + if button == Button::Right { n } else { CELLS - n }) % CELLS
            }).find(admitted);
        }
        (0..CELLS).filter_map(|i| Some((i, self.grid.info(i)?)))
            .filter(|(_, tile)| self.selectable(*tile))
            .min_by_key(|(_, tile)| {
                let distance = if button == Button::Down { ROWS + tile.row - here.row } else { ROWS + here.row - tile.row };
                ((distance - 1) % ROWS, tile.column.abs_diff(here.column), tile.column)
            }).map(|(i, _)| i)
    }

    pub fn use_(&self) -> RosterUse {
        self.use_
    }

    fn pick(&self) -> bool {
        matches!(self.use_, RosterUse::PlayerPick | RosterUse::CpuPick)
    }

    pub fn solo_key(&self) -> &'static str {
        if self.grid.role() == Role::Cpu { "solo_popo_cpu" } else { "solo_popo_player_cycle" }
    }

    pub fn solo_enabled(&self, menu: &crate::model::menu::Menu) -> bool {
        flag_on(menu, self.solo_key())
    }

    /// Apply one editor input to the menu snapshot, preserving the other role's settings.
    pub fn apply(&mut self, menu: &mut crate::model::menu::Menu, cell: usize, button: Button) {
        if matches!(button, Button::Left | Button::Right | Button::Up | Button::Down) {
            if let Some(next) = self.step(cell, button) { menu.picker_focus(next); }
            return;
        }
        if matches!(self.use_, RosterUse::Mashout | RosterUse::PracticeCpu(_) | RosterUse::Buffs) {
            self.apply_practice_picker(menu, cell, button);
        } else {
            self.apply_roster(menu, cell, button);
        }
        if matches!(button, Button::X | Button::ZR) && self.grid.info(cell).is_some_and(|info| !self.selectable(info)) {
            if let Some(next) = self.step(cell, Button::Right) { menu.picker_focus(next); }
        }
    }

    fn apply_roster(&mut self, menu: &mut Menu, cell: usize, button: Button) {
        let kept = menu.kept(self.key());
        let cycle = (self.use_ == RosterUse::Cycles).then(|| Self::kept_cycle(kept));
        let mut values = match cycle {
            Some(roster) => roster.rank_values().to_vec(),
            None => self.values(kept),
        };
        let effect = self.press(cell, button, &mut values);
        if button == Button::ZR && effect == Effect::Shown {
            self.restore_costume_previews(menu);
        }
        match (effect, cycle) {
            (Effect::Changed | Effect::Repicked, Some(previous)) => {
                let Some(mut roster) = previous.with_rank_values(&values) else { return };
                if button == Button::A {
                    if let Some(choice) = self.grid.info(cell).and_then(CellInfo::choice) {
                        roster.set_choice(choice);
                    }
                }
                if roster != previous {
                    menu.set_kept(self.key(), Self::value_of(&roster.values()));
                }
            }
            (Effect::Changed, None) => menu.set_kept(self.key(), Self::value_of(&values)),
            (Effect::ToggleSolo, _) => {
                let on = !self.solo_enabled(menu);
                menu.set_kept(self.solo_key(), serde_json::json!([u8::from(on), u8::from(!on)]));
            }
            (Effect::Repicked | Effect::Nothing | Effect::Shown, _) => {}
        }
        // A pick press is a request even when the stored value does not change; the close dispatches it (LEAD-1).
        if self.pick() && matches!(effect, Effect::Changed | Effect::Repicked) {
            if let Some(choice) = self.grid.info(cell).and_then(CellInfo::choice) {
                menu.note_pick(self.use_ == RosterUse::CpuPick, choice.encoded());
            }
        }
    }

    /// The kept key this editor writes now (the order keys follow the role ZR chose).
    pub fn key(&self) -> &'static str {
        match (self.use_, self.grid.role()) {
            (RosterUse::PlayerPick, _) => "player_character",
            (RosterUse::CpuPick, _) => "cpu_character",
            (RosterUse::Cycles, Role::Player) => "player_roster",
            (RosterUse::Cycles, Role::Cpu) => "cpu_roster",
            (RosterUse::Hats, Role::Player) => "player_kirby_hats",
            (RosterUse::Hats, Role::Cpu) => "cpu_kirby_hats",
            // The pickers keep no roster key: their popups write their own rows and keys.
            (RosterUse::Mashout | RosterUse::PracticeCpu(_) | RosterUse::Buffs, _) => "",
        }
    }

    /// Mash out's grid: the open puts the cursor on the saved choice's chip (`MASHOUT_SEEK`), X previews a shared slot's
    /// next form, and A on a chip opens its popup (the All cell is the Random chip).
    fn apply_practice_picker(&mut self, menu: &mut Menu, cell: usize, button: Button) {
        use crate::model::mashout::picker::Chip;
        if cell == usize::from(crate::model::menu::MASHOUT_SEEK) {
            if self.use_ != RosterUse::Buffs {
                self.grid.clear_costume_previews();
                if let Some(choice) = self.practice_choice(menu) {
                    self.grid.set_costume_preview(choice);
                }
            }
            let saved = if self.use_ == RosterUse::Buffs {
                menu.env().fighter_kinds[usize::from(menu.buffs_cpu())].map(Chip::Fighter)
            } else { self.practice_chip(menu) };
            let home = match saved {
                Some(Chip::Fighter(kind)) => {
                    self.grid.focus_kind(kind);
                    (0..CELLS).find(|c| self.grid.info(*c).and_then(|i| i.kind()) == Some(kind))
                }
                _ => None,
            };
            let preferred = home.unwrap_or(CELLS - 1);
            let next = if self.grid.info(preferred).is_some_and(|i| self.selectable(i)) {
                Some(preferred)
            } else {
                (0..CELLS).find(|&i| self.grid.info(i).is_some_and(|i| self.selectable(i)))
            };
            if let Some(cell) = next { menu.picker_focus(cell); }
            return;
        }
        let Some(info) = self.grid.info(cell) else { return };
        match (button, info.content) {
            (Button::X, CellContent::Fighter(kind)) => {
                self.grid.focus_kind(kind);
                self.grid.cycle_form();
            }
            (Button::A, CellContent::Fighter(_) | CellContent::All) => {
                let fighter = info.kind();
                match self.use_ {
                    RosterUse::Buffs => {
                        if let Some(kind) = fighter.and_then(|kind| BuffKind::of(kind as i32)) {
                            menu.buffs_open(kind);
                        }
                    }
                    RosterUse::PracticeCpu(game) => {
                        if !fighter.is_some_and(|kind| self.mii_blocked(kind)) {
                            menu.open_practice_cpu(game, info.choice(), cell);
                        }
                    }
                    _ => menu.mashout_open(fighter.map_or(Chip::Random, Chip::Fighter), cell, info.form()),
                }
            }
            _ => {}
        }
    }

    fn practice_chip(&self, menu: &Menu) -> Option<crate::model::mashout::picker::Chip> {
        use crate::model::mashout::picker::{self, Chip};
        match self.use_ {
            RosterUse::PracticeCpu(game) => Some(menu.practice_cpu_pick(game).fighter_choice().map_or(Chip::Random, |choice| Chip::Fighter(choice.kind()))),
            RosterUse::Mashout => menu.mashout_config().and_then(picker::chip_of),
            _ => None,
        }
    }

    fn practice_choice(&self, menu: &Menu) -> Option<TrioFighter> {
        match self.use_ {
            RosterUse::PracticeCpu(game) => menu.practice_cpu_pick(game).fighter_choice(),
            RosterUse::Mashout => menu.mashout_config()?.attacker_choice(),
            _ => None,
        }
    }

    /// The pickers' tiles: the fighter's name ("> " on the saved choice's chip), "Random" ("Current CPU", "All") on the All
    /// cell, and every chip with nothing to pick greyed. Buffs marks each role's configured fighters in that role's badge,
    /// and tints the cursor with the editing role.
    pub fn decorate_mashout(&self, frame: &mut Frame, menu: &Menu) {
        use crate::model::mashout::picker::Chip;
        let buffs = (self.use_ == RosterUse::Buffs).then(|| Buffs::from_snapshot(&menu.settings().menu));
        frame.tile_roster_grid = true;
        frame.tile_cpu = buffs.is_none() || menu.buffs_cpu();
        frame.tile_sig = 0x8000_0002;
        let saved = self.practice_chip(menu);
        let saved_form = self.practice_choice(menu).and_then(TrioFighter::form);
        for cell in 0..CELLS.min(frame.tiles.len()) {
            let Some(info) = self.grid.info(cell) else { continue };
            frame.tile_n[cell] = info.stock_tile();
            frame.tile_sig = frame.tile_sig.wrapping_mul(16777619) ^ u32::from(frame.tile_n[cell]);
            let chip = match info.content {
                CellContent::Fighter(kind) => Some(Chip::Fighter(kind)),
                CellContent::All => Some(Chip::Random),
                CellContent::Unsupported => None,
            };
            let name = match (chip == Some(Chip::Random), self.use_) {
                (false, _) => info.label,
                (true, RosterUse::PracticeCpu(_)) => "Current CPU",
                (true, RosterUse::Buffs) => "All",
                (true, _) => "Random",
            };
            let mut label = Text::<28>::new();
            let picked = chip.is_some() && chip == saved && saved_form.is_none_or(|form| info.form() == Some(form));
            let _ = write!(label, "{}{}", if picked { "> " } else { "" }, name);
            frame.tiles[cell] = label;
            let kind = info.kind().map(|kind| kind as i32);
            if let Some(buffs) = &buffs {
                for (role, badges) in frame.tile_badges.iter_mut().enumerate() {
                    if kind.is_some_and(|kind| buffs.selected(role, kind)) {
                        let _ = badges[cell].write_str("+");
                    }
                }
            }
            if !self.selectable(info) && frame.tile_state[cell] == 0 {
                frame.tile_state[cell] = TILE_GREYED;
            }
        }
    }

    fn kept_cycle(kept: Option<&Value>) -> OrderedFighterRoster {
        kept.and_then(|value| OrderedFighterRoster::deserialize(value).ok())
            .unwrap_or_else(OrderedFighterRoster::all)
    }

    /// The pick or rank values the grid displays and edits. A malformed or missing key uses its factory choice.
    pub fn values(&self, kept: Option<&Value>) -> Vec<u8> {
        if self.use_ == RosterUse::Cycles {
            return Self::kept_cycle(kept).rank_values().to_vec();
        }
        let want = if self.pick() { CHOICES.len() } else { CHOICES.len() + 1 };
        let parsed: Option<Vec<u8>> = kept.and_then(Value::as_array).and_then(|a| {
            let v: Option<Vec<u8>> = a.iter().map(|x| x.as_u64().and_then(|n| u8::try_from(n).ok())).collect();
            v.filter(|v| v.len() == want)
        });
        parsed.unwrap_or_else(|| {
            let mut v = vec![0u8; want];
            v[0] = 1;
            v
        })
    }

    /// The JSON the kept key stores.
    pub fn value_of(values: &[u8]) -> Value {
        Value::Array(values.iter().map(|v| Value::from(*v)).collect())
    }

    /// A pick/add, R remove, Y Solo Popo on Ice Climbers, X form, ZR role.
    pub fn press(&mut self, cell: usize, button: Button, values: &mut [u8]) -> Effect {
        let Some(info) = self.grid.info(cell) else { return Effect::Nothing };
        match (button, info.content) {
            (Button::ZR, _) if !self.pick() => {
                self.grid.toggle_role();
                Effect::Shown
            }
            (Button::X, CellContent::Fighter(kind)) => {
                if self.use_ == RosterUse::Hats && TrioFighter::supports_form(kind) {
                    return Effect::Nothing;
                }
                self.grid.focus_kind(kind);
                if self.grid.cycle_form() {
                    Effect::Shown
                } else {
                    Effect::Nothing
                }
            }
            (Button::A, CellContent::Fighter(kind)) if self.mii_blocked(kind) => Effect::Nothing,
            (Button::A, CellContent::Fighter(kind)) if self.pick() => {
                let Some(index) = CHOICES.iter().position(|(k, _)| *k == kind) else { return Effect::Nothing };
                let Some(choice) = info.choice() else { return Effect::Nothing };
                let pick = choice.pick_value();
                if values.get(index) == Some(&pick) {
                    return Effect::Repicked;
                }
                values.fill(0);
                values[index] = pick;
                Effect::Changed
            }
            (Button::A, CellContent::All) if !self.pick() => {
                select_all(&kinds(), values);
                Effect::Changed
            }
            (Button::A, CellContent::Fighter(kind)) => {
                self.grid.focus_kind(kind);
                if self.grid.confirm(&kinds(), values) == Outcome::RosterChanged {
                    Effect::Changed
                } else if self.use_ == RosterUse::Cycles && info.form().is_some() {
                    Effect::Repicked
                } else {
                    Effect::Nothing
                }
            }
            (Button::Y, CellContent::Fighter(0x4b)) if self.use_ == RosterUse::Cycles => Effect::ToggleSolo,
            (Button::R, CellContent::Fighter(kind)) if !self.pick() => {
                self.grid.focus_kind(kind);
                if self.grid.remove(&kinds(), values) {
                    Effect::Changed
                } else {
                    Effect::Nothing
                }
            }
            _ => Effect::Nothing,
        }
    }

    /// Write the tiles' labels (the fighter name only; the pick's `> ` chosen marker stays) and the role
    /// on the second help line. The fork's corner badges and Solo Popo markers are separate frame fields
    /// (`decorate_badges`), drawn by the renderer at the cells' corners.
    pub fn decorate(&self, frame: &mut Frame, values: &[u8]) {
        frame.tile_roster_grid = true;
        frame.tile_cpu = self.grid.role() == Role::Cpu;
        frame.tile_sig = 0x8000_0000 | u32::from(frame.tile_cpu);
        for cell in 0..CELLS.min(frame.tiles.len()) {
            let Some(info) = self.grid.info(cell) else { continue };
            frame.tile_n[cell] = info.stock_tile();
            frame.tile_sig = frame.tile_sig.wrapping_mul(16777619) ^ u32::from(frame.tile_n[cell]);
            let mut label = Text::<28>::new();
            match info.content {
                CellContent::All => _ = label.write_str("All"),
                CellContent::Unsupported => _ = label.write_str(info.label),
                CellContent::Fighter(kind) if self.pick() => {
                    let chosen = CHOICES.iter().position(|(k, _)| *k == kind)
                        .and_then(|i| values.get(i).copied())
                        .is_some_and(|saved| {
                            let preview = info.form();
                            saved == preview.map_or(1, |form| form.code() + 1)
                                || saved == 1 && preview == Some(CostumeForm::FIRST)
                        });
                    let _ = write!(label, "{}{}", if chosen { "> " } else { "" }, info.label);
                }
                CellContent::Fighter(_) => _ = label.write_str(info.label),
            }
            frame.tiles[cell] = label;
            if !self.selectable(info) && frame.tile_state[cell] == 0 {
                frame.tile_state[cell] = TILE_GREYED;
            }
        }
        if !self.pick() {
            frame.help[1].clear();
            let _ = write!(frame.help[1], "Editing the {} list.", if self.grid.role() == Role::Player { "Player" } else { "CPU" });
        }
        // The fork's " - unavailable" (`training/ui/roster_grid.rs` 304-308) for the focused Mii tile.
        let focus = usize::from(frame.tile_focus);
        if let Some(info) = self.grid.info(focus).filter(|info| info.kind().is_some_and(|kind| self.mii_blocked(kind))) {
            frame.help[1].clear();
            let _ = write!(frame.help[1], "{} - unavailable", info.label); // restriction: mii-class-unavailable
        }
    }

    /// Fill the fork's per-role corner badges (`roster_grid.rs:227-251`: the order number; "All" on the All cell),
    /// All-stripes (`:213-225`: the cell is in that role's All order) and Solo Popo "S" flags (`:253-271`, cycles
    /// only) from the menu's kept keys, for both roles at once. Picks keep none.
    pub fn decorate_badges(&self, frame: &mut Frame, menu: &Menu) -> [Numbers; 2] {
        let (kinds, hats) = (kinds(), self.use_ == RosterUse::Hats);
        let original_solo = flag_on(menu, "solo_popo_original");
        let mut numbers = [Numbers::default(); 2];
        if self.pick() {
            return numbers;
        }
        for (r, role) in [Role::Player, Role::Cpu].into_iter().enumerate() {
            let pick = Self::new([RosterUse::PlayerPick, RosterUse::CpuPick][r]);
            let mut editor = *self;
            editor.grid = RosterGrid::new(role);
            let kept = menu.kept(editor.key());
            let picked = pick.values(menu.kept(pick.key()));
            // The runtime's slot 0 (the scene's original), not the saved pick the runtime overwrites with the fighter it
            // loaded: the 0 names the fighter the cycle returns to.
            let original_choice = self.mii.slot_zero[r].and_then(TrioFighter::from_encoded).or_else(|| {
                picked.iter().zip(&kinds).find_map(|(&value, &kind)| TrioFighter::from_pick_value(kind, value))
            });
            let original = original_choice.map(TrioFighter::kind);
            let solo = flag_on(menu, ["solo_popo_player_cycle", "solo_popo_cpu"][r]);
            // The fork's `role_cycle_exclusion` (app.rs:690-703): the CPU has one Solo setting for both.
            let original_solo = if r == 0 { original_solo } else { solo };
            let (all, badges) = if hats {
                let values = editor.values(kept);
                (is_all(&values), roster_badges(self.use_, &values, None, role, &self.mii))
            } else {
                let roster = Self::kept_cycle(kept);
                let excluded = slot_zero_exclusion(original_choice, roster, original_solo, solo);
                (is_all(&roster.rank_values()), cycle_badges(roster, excluded, role, &self.mii))
            };
            numbers[r].slot_zero = original;
            for (i, badge) in badges.iter().enumerate() {
                if let Some(n) = badge.filter(|n| *n > 0) {
                    numbers[r].mask[i / 64] |= 1 << (i % 64);
                    numbers[r].count = numbers[r].count.max(n);
                }
            }
            for (cell, info) in (0..CELLS).filter_map(|c| Some((c, self.grid.info(c)?))) {
                let badge = info.kind().and_then(|k| badges[catalog_index(&kinds, k)?]);
                let text = &mut frame.tile_badges[r][cell];
                text.clear();
                if all && info.content == CellContent::All {
                    let _ = text.write_str("All");
                } else if let Some(n) = badge {
                    let _ = write!(text, "{n}");
                }
                frame.tile_stripes[r][cell] = all && badge.is_some_and(|n| n > 0);
            }
            frame.tile_solo[r] = !hats && solo;
        }
        numbers
    }
}

/// A kept `[on, off]` toggle reads On.
fn flag_on(menu: &Menu, key: &str) -> bool {
    menu.kept(key) == Some(&serde_json::json!([1, 0]))
}

/// `roster_badges` with no Mii admitted (the host tests' form for the non-Mii rules).
#[cfg(test)]
pub fn roster_badges_from_values(use_: RosterUse, values: &[u8], excluded: Option<u32>) -> Vec<Option<u8>> {
    roster_badges(use_, values, excluded, Role::Player, &MiiTiles::default())
}

/// The fork's corner-badge model (`training_mod_tui/src/containers/app.rs:745-799`) on TrainingRooms' data: one
/// role's order number per catalog kind; `Some(0)` the slot-0 badge; `None` no badge. `excluded` is the role's
/// cycle exclusion (`cycle_exclusion`, the fork's `role_cycle_exclusion`); its group takes the slot-0 badge in
/// the cycles (`roster_slot_zero`, app.rs:621-643; a Mii original only by `MiiTiles::original_slot_zero`). Kirby
/// takes no hat badge (app.rs:564-573), and nor does a Mii tile the catalog does not admit for `role` (app.rs:785-789).
pub fn roster_badges(use_: RosterUse, values: &[u8], excluded: Option<u32>, role: Role, mii: &MiiTiles) -> Vec<Option<u8>> {
    if use_ == RosterUse::Cycles {
        return cycle_badges(roster_of(values), excluded, role, mii);
    }
    let kinds = kinds();
    let unbadged = |kind: u32| (use_ == RosterUse::Hats && group_kind(kind) == 0x06)
        || mii.admitted(use_, role, kind) == Some(false);
    let all = is_all(values);
    let skip = (use_ == RosterUse::Hats).then_some(0x06);
    let mut order: Vec<u32> = if all { css_order(&kinds, values, skip) } else { Vec::new() };
    order.retain(|kind| !unbadged(*kind));
    let groups: Vec<u32> = order.into_iter().map(group_kind).collect();
    let number = |kind| groups.iter().position(|g| *g == group_kind(kind));
    let badge = |kind| match () {
        _ if unbadged(kind) => None,
        _ if all => number(kind).map(|i| i as u8 + 1),
        _ => group_rank(&kinds, values, kind),
    };
    kinds.iter().map(|&kind| badge(kind)).collect()
}

fn cycle_badges(roster: OrderedFighterRoster, excluded: Option<u32>, role: Role, mii: &MiiTiles) -> Vec<Option<u8>> {
    // Number the same admitted members that the role's cycle walker will load.
    let admitted = [0x48, 0x49, 0x4a].map(|kind| mii.admitted(RosterUse::Cycles, role, kind) == Some(true));
    let members = cycle_members(roster, admitted);
    let order = numbered(&members, excluded);
    kinds().into_iter().map(|kind| {
        if excluded == Some(group_kind(kind)) && mii.original_slot_zero(role, kind) {
            Some(0)
        } else if mii.admitted(RosterUse::Cycles, role, kind) == Some(false) {
            None
        } else {
            number_of(&order, kind).and_then(|n| u8::try_from(n).ok())
        }
    }).collect()
}

#[cfg(test)]
mod tests {
    lib_unit_tests! {
    use super::*;

    fn cell_of(kind: u32) -> usize {
        let grid = RosterGrid::new(Role::Player);
        (0..CELLS).find(|c| grid.info(*c).and_then(|i| i.kind()) == Some(kind)).expect("kind on the grid")
    }

    fn a_pick_is_one_hot_and_a_second_pick_moves_it() {
        let mut editor = RosterEditor::new(RosterUse::PlayerPick);
        let mut values = editor.values(None);
        assert_eq!(values.len(), CHOICES.len());
        assert_eq!(editor.press(cell_of(0x58), Button::A, &mut values), Effect::Changed); // Steve
        assert_eq!(values.iter().filter(|v| **v != 0).count(), 1);
        assert_eq!(editor.press(cell_of(0x58), Button::A, &mut values), Effect::Repicked);
        assert_eq!(editor.press(cell_of(0x00), Button::A, &mut values), Effect::Changed); // Mario
        assert_eq!(values[CHOICES.iter().position(|(k, _)| *k == 0x00).unwrap()], 1);
        assert_eq!(editor.key(), "player_character");
    }

    fn an_order_ranks_adds_removes_and_switches_role() {
        let mut editor = RosterEditor::new(RosterUse::Cycles);
        let mut values = editor.values(None);
        assert_eq!(values[0], 1, "factory: All");
        assert_eq!(editor.press(cell_of(0x58), Button::A, &mut values), Effect::Changed);
        assert_eq!(editor.press(cell_of(0x07), Button::A, &mut values), Effect::Changed); // Fox
        assert_eq!(values[0], 0);
        let kinds = kinds();
        assert_eq!(group_rank(&kinds, &values, 0x58), Some(1));
        assert_eq!(group_rank(&kinds, &values, 0x07), Some(2));
        assert_eq!(editor.press(cell_of(0x58), Button::R, &mut values), Effect::Changed);
        assert_eq!(group_rank(&kinds, &values, 0x07), Some(1));
        assert_eq!(editor.press(0, Button::ZR, &mut values), Effect::Shown);
        assert_eq!(editor.key(), "cpu_roster");
        let mut frame = Frame::new();
        editor.decorate(&mut frame, &values);
        assert!(frame.help[1].string_lossy().contains("CPU"));
    }

    fn solo_popo_persists_independently_for_each_role() {
        use crate::model::{menu::{Env, Menu}, settings::Settings};
        let mut menu = Menu::new(Settings::factory(), Env::default());
        let mut editor = RosterEditor::new(RosterUse::Cycles);
        let cell = cell_of(0x4b);
        for _ in 0..2 {
            assert!(!editor.solo_enabled(&menu));
            editor.apply(&mut menu, cell, Button::X);
            editor.apply(&mut menu, cell, Button::A);
            editor.apply(&mut menu, cell, Button::Y);
            assert!(editor.solo_enabled(&menu));
            editor.apply(&mut menu, cell, Button::ZR);
        }
        let mut editor = RosterEditor::from_menu(RosterUse::Cycles, &menu);
        assert_eq!(editor.grid.info(cell).unwrap().label, "Nana leads");
        assert!(editor.solo_enabled(&menu));
        editor.apply(&mut menu, cell, Button::Y);
        assert!(!editor.solo_enabled(&menu));
        assert_eq!(menu.kept("solo_popo_cpu"), Some(&serde_json::json!([1, 0])));
        assert_eq!(menu.settings().menu.get("solo_popo_original"), Some(&[0, 1][..]));
    }

    fn cycles_values(picks: &[u32]) -> Vec<u8> {
        // `[all, ranks...]` over the catalog: rank 1.. for the picked kinds in order.
        let mut values = vec![0u8; CHOICES.len() + 1];
        values[0] = 0;
        for (rank, kind) in picks.iter().enumerate() {
            let index = CHOICES.iter().position(|(k, _)| *k == *kind).expect("picked kind in catalog");
            values[index + 1] = rank as u8 + 1;
        }
        values
    }

    fn badge_of(badges: &[Option<u8>], kind: u32) -> Option<u8> {
        badges[CHOICES.iter().position(|(k, _)| *k == kind).expect("kind in catalog")]
    }

    fn hats_badge_the_hat_order_and_hide_the_solo_markers() {
        let hats = cycles_values(&[0x0b, 0x07]); // Captain Falcon 1, Fox 2
        let badges = roster_badges_from_values(RosterUse::Hats, &hats, Some(0x00));
        assert_eq!(badge_of(&badges, 0x0b), Some(1));
        assert_eq!(badge_of(&badges, 0x07), Some(2));
        assert_eq!(badge_of(&badges, 0x06), None, "Kirby cannot be a hat");
        assert_eq!(badge_of(&badges, 0x49), None, "no Mii helper hat without an admitting catalog");
        // The Solo Popo markers are cycles-only: the hats view hides them (decorate_badges).
        let mut frame = Frame::new();
        let editor = RosterEditor::new(RosterUse::Hats);
        editor.decorate(&mut frame, &hats);
        let cycles = cycles_values(&[0x58]); // the cycle order must not leak into the hats view
        let kept = [("player_kirby_hats", &hats[..]), ("player_roster", &cycles[..]), ("solo_popo_player_cycle", &[1u8, 0][..])];
        editor.decorate_badges(&mut frame, &menu_with_kept(&kept));
        assert!(!frame.tile_solo[0]);
        assert_eq!(frame.tile_badges[0][cell_of(0x0b)].string_lossy(), "1", "the hats view badges the hat order");
        assert_eq!(frame.tile_badges[0][cell_of(0x07)].string_lossy(), "2");
        assert!(frame.tile_badges[0][cell_of(0x58)].is_empty(), "not the cycle order's Steve");
    }

    fn mii_tiles_follow_the_catalog_admission() {
        // No catalog: no Mii tile can be chosen (the fork greyed them, " - unavailable") and none takes a badge.
        let brawler = cell_of(0x48);
        for use_ in [RosterUse::PlayerPick, RosterUse::CpuPick, RosterUse::Cycles, RosterUse::Hats] {
            let mut editor = RosterEditor::new(use_);
            let mut values = editor.values(None);
            assert_eq!(editor.press(brawler, Button::A, &mut values), Effect::Nothing, "{use_:?}");
            let mut frame = Frame::new();
            frame.tile_focus = brawler as u8;
            editor.decorate(&mut frame, &values);
            assert_eq!(frame.tile_state[brawler], TILE_GREYED, "{use_:?}");
            assert!(frame.help[1].string_lossy().ends_with(" - unavailable"), "{use_:?}");
            assert_eq!(frame.tile_state[cell_of(0x07)], 0, "other fighters stay as they are");
        }
        // The Player cycle admits the Brawler: it can be added and takes its number; the CPU cycle still does not.
        let mii = MiiTiles { player: [true, false, false], player_cycle: [true, false, false], ..MiiTiles::default() };
        let mut editor = RosterEditor::new(RosterUse::Cycles);
        editor.set_mii(mii);
        let mut values = cycles_values(&[0x07]);
        assert_eq!(editor.press(brawler, Button::A, &mut values), Effect::Changed);
        let badges = roster_badges(RosterUse::Cycles, &values, None, Role::Player, &mii);
        assert_eq!(badge_of(&badges, 0x07), Some(1));
        assert_eq!(badge_of(&badges, 0x48), Some(2), "an admitted Mii takes its number");
        assert_eq!(badge_of(&badges, 0x49), None, "a class with no admitted Mii takes none");
        assert_eq!(badge_of(&roster_badges(RosterUse::Cycles, &values, None, Role::Cpu, &mii), 0x48), None);
        assert_eq!(editor.press(0, Button::ZR, &mut values), Effect::Shown);
        assert_eq!(editor.press(brawler, Button::A, &mut values), Effect::Nothing, "the CPU cycle does not admit it");
        // Hats follow the helper admission only.
        let mut hats = RosterEditor::new(RosterUse::Hats);
        hats.set_mii(MiiTiles { hat: [true, false, false], ..MiiTiles::default() });
        let mut values = hats.values(None);
        values[0] = 0;
        assert_eq!(hats.press(brawler, Button::A, &mut values), Effect::Changed);
    }

    /// LEAD-1 (hardware ccd9befd, run-7 03:15Z / run-9 03:51Z): after a Player Swapping cycle P1 was Mr. Game & Watch
    /// while the stored pick was still Fox. A on the "> Fox" tile did nothing, so the pick was dropped without a notice.
    /// A pick of the stored fighter is still one load the player asked for.
    fn a_pick_of_the_stored_fighter_still_asks_for_that_load() {
        let mut editor = RosterEditor::new(RosterUse::PlayerPick);
        let mut values = editor.values(None);
        assert_eq!(editor.press(cell_of(0x07), Button::A, &mut values), Effect::Changed); // Fox stored
        let stored = values.clone();
        assert_ne!(editor.press(cell_of(0x07), Button::A, &mut values), Effect::Nothing,
            "a pick of the stored fighter is a request, not nothing");
        assert_eq!(values, stored, "the stored value itself does not change");
    }

    /// The pick reaches the close through the menu's outbox for both roles, the stored one included.
    fn every_pick_press_is_noted_for_the_close() {
        use crate::model::{menu::{Env, Menu}, settings::Settings};
        let mut menu = Menu::new(Settings::factory(), Env::default());
        let mut player = RosterEditor::new(RosterUse::PlayerPick);
        player.apply(&mut menu, cell_of(0x07), Button::A);
        assert_eq!(menu.take_outbox().picks, [Some(0x07), None], "a changed pick");
        player.apply(&mut menu, cell_of(0x07), Button::A);
        assert_eq!(menu.take_outbox().picks, [Some(0x07), None], "the stored pick again");
        let mut cpu = RosterEditor::new(RosterUse::CpuPick);
        cpu.apply(&mut menu, cell_of(0x58), Button::A);
        cpu.apply(&mut menu, cell_of(0x58), Button::A);
        assert_eq!(menu.take_outbox().picks, [None, Some(0x158)], "the shown Steve form");
        let mut cycles = RosterEditor::new(RosterUse::Cycles);
        cycles.apply(&mut menu, cell_of(0x07), Button::A);
        assert_eq!(menu.take_outbox().picks, [None, None], "a cycle order edit is not a pick");
        player.apply(&mut menu, cell_of(0x07), Button::X);
        assert_eq!(menu.take_outbox().picks, [None, None], "X previews a form, it picks nothing");
    }

    /// LEAD-1 review F3: a repick is the player's edit of the pick key. The menu opened on Fox; a swap finishing while it is
    /// open writes Pikachu into the live settings; A on "> Fox" must commit Fox (MENU-CLOSE: the player's edit wins).
    fn a_repick_is_the_players_edit_over_a_live_writeback() {
        use crate::model::{menu::{Env, Menu}, settings::Settings};
        let mut fox = RosterEditor::new(RosterUse::PlayerPick);
        let mut values = fox.values(None);
        fox.press(cell_of(0x07), Button::A, &mut values);
        let mut opened = Settings::factory();
        opened.menu.set_kept("player_character", RosterEditor::value_of(&values)).unwrap();
        let mut menu = Menu::new(opened.clone(), Env::default());
        let mut live = opened;
        let mut pikachu = vec![0u8; values.len()];
        pikachu[CHOICES.iter().position(|(k, _)| *k == 0x08).unwrap()] = 1;
        live.menu.set_kept("player_character", RosterEditor::value_of(&pikachu)).unwrap();
        RosterEditor::new(RosterUse::PlayerPick).apply(&mut menu, cell_of(0x07), Button::A);
        let committed = menu.commit_onto(&live);
        assert_eq!(committed.menu.extra().get("player_character"), Some(&RosterEditor::value_of(&values)),
            "the repicked Fox, not the written-back Pikachu");
    }

    /// A minimal menu stub for decorate_badges: the kept keys as JSON arrays.
    fn menu_with_kept(kept: &[(&'static str, &[u8])]) -> crate::model::menu::Menu {
        use crate::model::{menu::{Env, Menu}, settings::Settings};
        let mut menu = Menu::new(Settings::factory(), Env::default());
        for (key, values) in kept {
            menu.set_kept(key, serde_json::json!(values.to_vec()));
        }
        menu
    }


    #[test]
    fn costume_tiles_preview_stock_portraits_and_names() {
        for (kind, portrait, initial_name, alternate_name) in [
            (0x2b, 4, "Olimar", "Alph"),
            (0x56, 1, "Byleth", "Byleth"),
        ] {
            let cell = cell_of(kind);
            let mut editor = RosterEditor::new(RosterUse::PlayerPick);
            let mut values = editor.values(None);
            let mut before = Frame::new();
            editor.decorate(&mut before, &values);
            assert_eq!(before.tiles[cell].string_lossy(), initial_name);
            assert_eq!(before.tile_n[cell], kind as u16);

            assert_eq!(editor.press(cell, Button::X, &mut values), Effect::Shown);
            let mut after = Frame::new();
            editor.decorate(&mut after, &values);
            assert_eq!(after.tiles[cell].string_lossy(), alternate_name);
            assert_eq!(after.tile_n[cell], kind as u16 | portrait << 8);
            assert_ne!(after.tile_sig, before.tile_sig);
            assert_eq!(
                before.tile_n.iter().zip(after.tile_n).filter(|(a, b)| **a != *b).count(),
                1,
            );

            assert_eq!(editor.press(cell, Button::X, &mut values), Effect::Shown);
            editor.decorate(&mut after, &values);
            assert_eq!(after.tile_n, before.tile_n);
            assert_eq!(after.tile_sig, before.tile_sig);
        }
    }

    #[test]
    fn other_costume_rows_still_pair_by_position_for_every_target() {
        for row in crate::model::fighter_choices::COSTUME_ROWS.iter().filter(|row| row.kind != 0x08) {
            for source in row.groups {
                for (position, &inherited) in source.0.iter().enumerate() {
                    for (index, target) in row.groups.iter().enumerate() {
                        let expected = target.0[position.min(target.0.len() - 1)];
                        assert_eq!(row.palette(index, inherited), Some(expected));
                    }
                }
            }
        }
    }

    #[test]
    fn stock_leads_and_pikachu_gender_keep_colour_position() {
        for (kind, from, to, label) in [
            (0x4b, 2, 6, "Nana leads"), (0x4b, 6, 2, "Popo leads"),
            (0x08, 0, 6, "Pikachu (F)"), (0x08, 1, 6, "Pikachu (F)"),
            (0x08, 2, 6, "Pikachu (F)"), (0x08, 3, 6, "Pikachu (F)"),
            (0x08, 4, 6, "Pikachu (F)"), (0x08, 5, 6, "Pikachu (F)"),
            (0x08, 6, 0, "Pikachu (M)"), (0x08, 7, 0, "Pikachu (M)"),
        ] {
            let initial = TrioFighter::at_costume(kind, from).unwrap();
            let next = initial.next_form().expect("stock form");
            assert_eq!(next.name(), label);
            assert_eq!(next.requested_costume(from), Some(to));
            assert_eq!(next.next_form(), Some(initial));
        }
    }

    #[test]
    fn character_picks_cycle_every_stock_variant_while_buffs_and_hats_keep_the_kind() {
        for (name, count) in [
            ("Robin", 2), ("Corrin", 2), ("Wii Fit Trainer", 2), ("Inkling", 2),
            ("Bowser Jr.", 8), ("Hero", 4), ("Steve", 4), ("Villager", 2), ("Ice Climbers", 2), ("Pikachu", 2),
        ] {
            let &(kind, _) = CHOICES.iter().find(|(_, label)| *label == name).unwrap();
            let cell = cell_of(kind);
            for palette in 0..8 {
                assert!(TrioFighter::at_costume(kind, palette).and_then(|pick| pick.form()).is_some(), "{name} {palette}");
            }
            for (role, picker) in [RosterUse::PlayerPick, RosterUse::CpuPick].into_iter().enumerate() {
                let mut menu = menu_with_kept(&[]);
                let mut editor = RosterEditor::new(picker);
                let mut buffs = RosterEditor::new(RosterUse::Buffs);
                for group in 0..count {
                    editor.apply(&mut menu, cell, Button::A);
                    let pick = TrioFighter::from_encoded(menu.take_outbox().picks[role].unwrap()).unwrap();
                    assert_eq!(pick.kind(), kind);
                    assert_eq!(pick.form().map(|f| f.index()), Some(group), "{name}");
                    if let Some(expected) = BuffKind::of(kind as i32) {
                        buffs.apply(&mut menu, cell, Button::A);
                        assert_eq!(menu.buffs_pop().unwrap().kind, expected);
                        buffs.apply(&mut menu, cell, Button::X);
                    }
                    editor.apply(&mut menu, cell, Button::X);
                }
                assert_eq!(editor.grid.info(cell).unwrap().stock_tile(), kind as u16);
            }
            let mut hats = RosterEditor::new(RosterUse::Hats);
            let mut values = hats.values(None);
            assert_eq!(hats.press(cell, Button::X, &mut values), Effect::Nothing);
        }
    }

    #[test]
    fn costume_picker_dispatch_and_settings_preserve_both_roles() {
        use crate::engine::compat::menu::TrainingModpackMenu;
        use crate::model::{menu::Env, settings::{self, Settings}};

        let mut menu = Menu::new(Settings::factory(), Env::default());
        let mut player = RosterEditor::new(RosterUse::PlayerPick);
        let mut cpu = RosterEditor::new(RosterUse::CpuPick);
        player.apply(&mut menu, cell_of(0x2b), Button::A);
        cpu.apply(&mut menu, cell_of(0x56), Button::A);
        let first = menu.take_outbox().picks;

        player.apply(&mut menu, cell_of(0x2b), Button::X);
        assert_eq!(menu.take_outbox().picks, [None; 2]);
        player.apply(&mut menu, cell_of(0x2b), Button::A);
        cpu.apply(&mut menu, cell_of(0x56), Button::X);
        cpu.apply(&mut menu, cell_of(0x56), Button::A);
        let second = menu.take_outbox().picks;
        for (role, kind) in [0x2b, 0x56].into_iter().enumerate() {
            let first = first[role].expect("first form dispatch");
            let second = second[role].expect("second form dispatch");
            assert_eq!(first & 0xff, kind);
            assert_eq!(second & 0xff, kind);
            assert_ne!(first, second);
        }

        let loaded = settings::parse(&menu.settings().to_json());
        let typed = TrainingModpackMenu::from_snapshot(&loaded.settings.menu);
        assert_eq!(typed.player_character.kind(), 0x2b);
        assert_eq!(typed.player_character.name(), "Alph");
        assert_eq!(typed.cpu_character.kind(), 0x56);
        assert_eq!(crate::engine::swap::cycle_members::role_views(&typed).map(|role| Some(role.selected)), second);
    }

    #[test]
    fn previewing_forms_and_shared_fighters_keeps_each_tile_independent() {
        let mut menu = menu_with_kept(&[]);
        let mut editor = RosterEditor::from_menu(RosterUse::PlayerPick, &menu);
        let original = menu.kept("player_character").cloned();
        let olimar = cell_of(0x2b);
        let byleth = cell_of(0x56);
        let trainer = cell_of(0x24);
        let aegis = cell_of(0x5a);
        let tile = |editor: &RosterEditor, cell| editor.grid.info(cell).unwrap().stock_tile();

        editor.apply(&mut menu, olimar, Button::X);
        editor.apply(&mut menu, byleth, Button::X);
        for kind in [0x25, 0x26, 0x24] {
            editor.apply(&mut menu, trainer, Button::X);
            assert_eq!(tile(&editor, trainer), kind);
        }
        for kind in [0x5b, 0x5a] {
            editor.apply(&mut menu, aegis, Button::X);
            assert_eq!(tile(&editor, aegis), kind);
        }
        assert_eq!(tile(&editor, olimar), 0x042b);
        assert_eq!(tile(&editor, byleth), 0x0156);
        editor.apply(&mut menu, olimar, Button::X);
        assert_eq!(tile(&editor, olimar), 0x002b);
        assert_eq!(tile(&editor, byleth), 0x0156);
        assert_eq!(menu.take_outbox().picks, [None; 2]);
        assert_eq!(menu.kept("player_character"), original.as_ref());
    }

    #[test]
    fn cycle_editor_writes_forms_next_to_member_ranks() {
        let mut menu = menu_with_kept(&[]);
        let mut editor = RosterEditor::from_menu(RosterUse::Cycles, &menu);
        let fox = cell_of(0x07);
        let olimar = cell_of(0x2b);
        let byleth = cell_of(0x56);
        let olimar_slot = CHOICES.iter().position(|&(kind, _)| kind == 0x2b).unwrap();
        let byleth_slot = CHOICES.iter().position(|&(kind, _)| kind == 0x56).unwrap();

        editor.apply(&mut menu, fox, Button::A);
        editor.apply(&mut menu, olimar, Button::A);
        let first = menu.kept("player_roster").unwrap().clone();
        editor.apply(&mut menu, olimar, Button::X);
        assert_eq!(menu.kept("player_roster"), Some(&first), "X only previews");
        editor.apply(&mut menu, olimar, Button::A);
        let player = menu.kept("player_roster").unwrap().clone();

        assert_eq!(player[0], 0, "new writes may only keep All in the header");
        assert_eq!(player[1 + olimar_slot], 2, "a form change keeps the fighter's rank");
        assert_eq!(player[1 + CHOICES.len() + olimar_slot], 2, "the alternate form belongs to Olimar's member");
        assert_eq!(player[1 + CHOICES.len() + byleth_slot], 0, "unranked Byleth has no chosen form");

        editor.apply(&mut menu, olimar, Button::ZR);
        editor.apply(&mut menu, byleth, Button::X);
        editor.apply(&mut menu, byleth, Button::A);
        let cpu = menu.kept("cpu_roster").unwrap();
        assert_eq!(cpu[0], 0);
        assert_eq!(cpu[1 + byleth_slot], 1);
        assert_eq!(cpu[1 + CHOICES.len() + byleth_slot], 2);
        assert_eq!(cpu[1 + CHOICES.len() + olimar_slot], 0);
        assert_eq!(menu.kept("player_roster"), Some(&player));

        let mut reopened = RosterEditor::from_menu(RosterUse::Cycles, &menu);
        assert_eq!(reopened.grid.info(olimar).unwrap().stock_tile(), 0x042b);
        assert_eq!(reopened.grid.info(byleth).unwrap().stock_tile(), 0x0056);
        reopened.apply(&mut menu, byleth, Button::ZR);
        assert_eq!(reopened.grid.info(olimar).unwrap().stock_tile(), 0x002b);
        assert_eq!(reopened.grid.info(byleth).unwrap().stock_tile(), 0x0156);
    }

    #[test]
    fn costume_cycle_rank_and_all_survive_reboot_for_each_role() {
        use crate::engine::compat::menu::TrainingModpackMenu;
        use crate::engine::swap::trio::TrioFighter;
        use crate::model::{menu::Env, settings::{self, Settings}};

        let mut menu = Menu::new(Settings::factory(), Env::default());
        let mut editor = RosterEditor::new(RosterUse::Cycles);
        let all = (0..CELLS).find(|&cell| editor.grid.info(cell).is_some_and(|info| info.content == CellContent::All)).unwrap();

        for (kind, preview) in [(0x2b, true), (0x56, false)] {
            let cell = cell_of(kind);
            editor.apply(&mut menu, cell_of(0x07), Button::A);
            if preview {
                editor.apply(&mut menu, cell, Button::X);
            }
            editor.apply(&mut menu, cell, Button::A);
            let values = editor.values(menu.kept(editor.key()));
            assert_eq!(group_rank(&kinds(), &values, 0x07), Some(1));
            assert_eq!(group_rank(&kinds(), &values, kind), Some(2));
            editor.apply(&mut menu, all, Button::A);
            let values = editor.values(menu.kept(editor.key()));
            assert_eq!(group_rank(&kinds(), &values, kind), None);
            editor.apply(&mut menu, cell, Button::ZR);
        }

        let loaded = settings::parse(&menu.settings().to_json());
        let typed = TrainingModpackMenu::from_snapshot(&loaded.settings.menu);
        let player = typed.player_roster.fighters();
        let cpu = typed.cpu_roster.fighters();
        let alph = player.iter().find(|f| f.kind() == 0x2b).unwrap();
        let cpu_byleth = cpu.iter().find(|f| f.kind() == 0x56).unwrap();
        assert_eq!(alph.name(), "Alph");
        assert_ne!(*cpu_byleth, TrioFighter::from_kind(0x56).unwrap(), "an explicit first costume is a choice too");
        assert_eq!(cpu.iter().find(|f| f.kind() == 0x2b).copied(), TrioFighter::from_kind(0x2b));
    }

    /// rc.9: this module's cases in one table. Each case runs on its own thread, as the test harness ran it.
    #[test]
    fn case_table() {
        crate::test_table::run(&[
            ("a_pick_is_one_hot_and_a_second_pick_moves_it", a_pick_is_one_hot_and_a_second_pick_moves_it as fn()),
            ("an_order_ranks_adds_removes_and_switches_role", an_order_ranks_adds_removes_and_switches_role as fn()),
            ("solo_popo_persists_independently_for_each_role", solo_popo_persists_independently_for_each_role as fn()),
            ("hats_badge_the_hat_order_and_hide_the_solo_markers", hats_badge_the_hat_order_and_hide_the_solo_markers as fn()),
            ("mii_tiles_follow_the_catalog_admission", mii_tiles_follow_the_catalog_admission as fn()),
            ("a_pick_of_the_stored_fighter_still_asks_for_that_load", a_pick_of_the_stored_fighter_still_asks_for_that_load as fn()),
            ("every_pick_press_is_noted_for_the_close", every_pick_press_is_noted_for_the_close as fn()),
            ("a_repick_is_the_players_edit_over_a_live_writeback", a_repick_is_the_players_edit_over_a_live_writeback as fn()),
        ]);
    }
    }
}
