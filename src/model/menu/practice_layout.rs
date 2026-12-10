//! Conditional practice fields and cursor ownership. A changed list keeps the same row,
//! even when a field above it appears. A retired field returns to its controller.
use super::*;
use crate::model::tech_settings::{self, Mode};
use crate::model::egg_progress::{TRACK, ADAPTIVE, ADAPT_TO, STRENGTH};

impl Menu {
    /// Independent switches at the bottom of an existing chooser. A switch is never a fifth
    /// session goal or a fourth geographic area; old files and Left/Right retain their meaning.
    fn attached_switch(&self, row: usize) -> Option<(&'static str, &'static str)> {
        match ROWS[row].id {
            "eggsercise" => Some((TRACK, "Track progress")),
            "eggsercise_area" if self.progress_on(TRACK) => Some((ADAPTIVE, "Adaptive")),
            _ => None,
        }
    }
    fn progress_on(&self, id: &str) -> bool { self.get(id).get(1) == Some(&1) }
    pub fn popup_count(&self, row: usize) -> usize { self.option_count(row) + usize::from(self.attached_switch(row).is_some()) }
    pub fn popup_switch(&self, row: usize, i: usize) -> Option<(&'static str, bool)> {
        let (id, label) = self.attached_switch(row)?;
        (i == self.option_count(row)).then(|| (label, self.progress_on(id)))
    }
    pub(super) fn flip_popup_switch(&mut self, row: usize, i: usize) -> bool {
        let Some((_, on)) = self.popup_switch(row, i) else { return false };
        if let Some((id, _)) = self.attached_switch(row) { self.put_one_hot(id, usize::from(!on)); }
        true
    }
    pub fn fixed_tech_value(&self, id: &str) -> bool {
        tech_settings::scale(id).is_some_and(|s| tech_settings::mode(&self.settings.menu, s.mode) == Mode::Set)
    }

    pub fn egg_choice_count(&self) -> usize { self.egg_rules.selections.len() }

    pub(super) fn practice_visible(&self, row: &Row) -> bool {
        match row.id {
            "edge_reaction" => self.practice_cpu_pick(Drill::GuardEdge).mode() == cpu_picker::Mode::Perfect,
            "edge_zoom_window" => matches!(self.practice_cpu_pick(Drill::GuardEdge).mode(), cpu_picker::Mode::Drill(cpu_picker::DrillId::Zoom)),
            "eggsercise_zone" => self.get("eggsercise_area").get(2).is_some_and(|v| *v != 0),
            ADAPT_TO | STRENGTH => self.progress_on(TRACK) && self.progress_on(ADAPTIVE),
            "btt_requirement" => self.hitbox_game() != Game::Eggs,
            "eggsercise_quiz_pin" | "eggsercise_quiz_draw" => self.egg_rules.options.random,
            super::super::egg_names::KEY => self.hitbox_game() == Game::Eggs && self.egg_choice_count() != 0,
            "tech_di_direction" => tech_settings::selected(&self.settings.menu, "tech_di") == 2,
            id if matches!(row.control, Control::Slider) => !tech_settings::scale(id).is_some_and(|s| tech_settings::mode(&self.settings.menu, s.mode) == Mode::Auto),
            _ => true,
        }
    }

    pub(super) fn row_position(&self, group: u8, row: usize) -> (usize, bool) {
        if let Some(cursor) = self.sub_rows(group).position(|r| r == row) { return (cursor, true); }
        let controller = match ROWS[row].id {
            "edge_reaction" | "edge_zoom_window" => "edge_difficulty",
            "eggsercise_zone" => "eggsercise_area",
            ADAPT_TO | STRENGTH => "eggsercise_area",
            "eggsercise_quiz_pin" | "eggsercise_quiz_draw" => "egg_requirement",
            "tech_di_direction" => "tech_di",
            id => tech_settings::scale(id).map_or("", |s| s.mode),
        };
        (self.sub_rows(group).position(|r| ROWS[r].id == controller).unwrap_or(0), false)
    }

    pub(super) fn changing_layout(&self, id: &str) -> Option<(usize, usize)> {
        self.stack.iter().enumerate().rev().find_map(|(at, screen)| {
            let Screen::Rows { group, cursor } = *screen else { return None };
            let changes = match group {
                table::EDGE => matches!(id, "edge_difficulty" | "edge_cpu_fighter"),
                g if g == game_group(Game::Eggs) => id == "btt_requirement",
                table::EGG_FLIGHT => matches!(id, "eggsercise_area" | TRACK | ADAPTIVE),
                table::TECH_ATTEMPT => id == "tech_di",
                table::LAUNCH_DAMAGE..=table::LAUNCH_DELAY => ROWS.iter().any(|r| r.group == group && r.id == id && r.title == "Mode"),
                _ => false,
            };
            changes.then(|| self.sub_row(group, cursor).map(|row| (at, row))).flatten()
        })
    }

    pub(super) fn restore_layout_focus(&mut self, focus: Option<(usize, usize)>) {
        if let Some((at, row)) = focus {
            let group = ROWS[row].group;
            let (cursor, retained) = self.row_position(group, row);
            if !retained { self.stack.truncate(at + 1); }
            self.stack[at] = Screen::Rows { group, cursor };
        }
    }
}
