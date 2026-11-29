//! The menu worker's saved drill set-ups.
use std::path::Path;

use super::layouts::SavedList;
use crate::editors::setups::{Screens, DRILL};
use crate::model::edge_juggle::{saved::{self, Fit, Saved}, Drill};
use crate::model::menu::Menu;
use crate::runtime::features::{btt::stage_label, edge_juggle::saved as game};
use crate::runtime::macros::{named_macros, replay_capture};
use crate::model::menu::input::Button;
use crate::model::settings::Snapshot;

const NO_SETUP: &str = "No set-up to save yet: use Set up… first"; // restriction: drill-setup-none-to-save

/// The worker's file list and outstanding floor check for one drill.
pub struct DrillSetups {
    drill: Drill,
    rows: Vec<(String, Saved)>,
    pending: Option<(u32, String)>,
}

impl DrillSetups {
    /// A list for one game.
    pub fn new(drill: Drill) -> Self { Self { drill, rows: Vec::new(), pending: None } }

    fn file(&self, id: &str) -> Result<Saved, String> {
        self.rows.iter().find(|row| row.0 == id).map(|row| row.1.clone()).ok_or_else(|| format!("No set-up {id}"))
    }
}

impl SavedList for DrillSetups {
    fn title(&self) -> &'static str { "Saved set-ups" }
    fn list_title(&self) -> String { format!("Saved set-ups · {}", stage_label(game::stage().map_or(-1, |key| key.0))) }
    fn naming(&self) -> &'static str { "Name set-up" }
    fn screens(&self) -> &'static Screens { &DRILL }

    fn saved_rows(&mut self, root: &Path) -> (Vec<(String, String, String)>, usize, usize) {
        let Some(key) = game::stage() else {
            self.rows.clear();
            return (Vec::new(), 0, 0);
        };
        let (files, skipped) = saved::all(root);
        let hot;
        (self.rows, hot) = saved::listed(&files, self.drill, key);
        (self.rows.iter().map(|(id, file)| (id.clone(), file.name.clone(), file.detail())).collect(), hot, skipped)
    }

    fn footer(&self, cursor: usize, skipped: usize) -> String { saved::list_footer(&self.rows, cursor, skipped) }

    fn saved_rename(&mut self, root: &Path, id: &str, name: &str) -> Result<String, String> {
        saved::use_file(root, id, Some(name)).map(|()| format!("Renamed to {}", name.trim())).map_err(|e| e.to_string())
    }

    fn saved_copy(&mut self, root: &Path, id: &str) -> Result<String, String> {
        let file = self.file(id)?;
        saved::duplicate(root, id, &stage_label(file.stage)).map(|_| "Duplicated: the copy is at the top".to_owned()).map_err(|e| e.to_string())
    }

    fn saved_remove(&mut self, root: &Path, id: &str) -> Result<String, String> {
        let name = self.file(id)?.name;
        saved::library(root).delete(id).map(|()| format!("Deleted {name}")).map_err(|e| e.to_string())
    }

    fn saved_use(&mut self, _root: &Path, id: &str, _menu: Option<&mut Menu>) -> Result<String, String> {
        let file = self.file(id)?;
        let generation = game::ask(self.drill, (file.stage, file.form), file.p1, file.run);
        self.pending = Some((generation, id.to_owned()));
        Ok(format!("Loading {}…", file.name))
    }

    fn settled(&mut self, root: &Path, menu: Option<&mut Menu>) -> Option<Result<String, String>> {
        let (generation, id) = self.pending.as_ref()?;
        let answer = game::answer(*generation)?;
        let id = id.clone();
        self.pending = None;
        let menu = menu?;
        Some(match answer {
            Fit::Loads => self.file(&id).and_then(|file| {
                let (file, running) = saved::load_into(root, &id, &file, menu).map_err(|e| e.to_string())?;
                game::load(self.drill, (file.stage, file.form), file.kept(), file.facing);
                let next = if running { "back to Ready with it" } else { "Start plays it" };
                Ok(format!("Loaded {}: {next}", file.name))
            }),
            Fit::OtherFloor => Err("This set-up's floor is not on the stage now".to_owned()), // restriction: drill-setup-other-floor
            Fit::Unread => Err(saved::STAGE_UNREAD.to_owned()),
        })
    }

    fn can_save(&mut self, _root: &Path) -> Result<(), String> {
        game::kept(self.drill).map(|_| ()).ok_or_else(|| NO_SETUP.to_owned())
    }

    fn saved_new(&mut self, root: &Path, name: &str, menu: Option<&Menu>) -> Option<Result<String, String>> {
        let menu = menu?;
        Some((|| {
            let kept = game::kept(self.drill).ok_or_else(|| NO_SETUP.to_owned())?;
            let key = game::stage().ok_or_else(|| saved::STAGE_UNREAD.to_owned())?;
            let file = Saved::of(name.trim().to_owned(), self.drill, key, kept, menu.drill_rows(self.drill));
            saved::save_new(root, file).map(|_| format!("Saved {}", name.trim())).map_err(|e| e.to_string())
        })())
    }

    fn new_name(&mut self, root: &Path) -> String {
        game::stage().map_or_else(String::new, |key| saved::default_name(&saved::all(root).0, self.drill, key, &stage_label(key.0)))
    }
}

const FRAME_NAME_TOKEN: u64 = 1 << 61;
const DRILLS: [Drill; 3] = [Drill::GuardEdge, Drill::Juggler, Drill::LedgeTrap];

#[derive(Clone, Copy)]
enum FramePane {
    Asked,
    Naming { drill: Drill, token: u64 },
}

/// The worker-owned game choice and naming state for a captured frame.
pub struct FrameQuestion {
    fit: game::FrameFit,
    rows: [saved::Rows; 3],
    cursor: usize,
    pane: FramePane,
    note: Option<String>,
}

impl FrameQuestion {
    /// Open the question with one snapshot of each game's menu rows.
    pub fn open(fit: game::FrameFit, snapshot: &Snapshot) -> Option<Self> {
        let cursor = fit.ask.game.map(|drill| drill as usize)
            .unwrap_or_else(|| fit.fits.iter().position(Result::is_ok).unwrap_or(0));
        let settings_rows = DRILLS.map(|drill| saved::Rows::read(snapshot, drill));
        let rows = DRILLS.into_iter().map(|drill| crate::engine::macro_ui::macro_panel::LibraryRow {
            id: drill.game().title().to_owned(), label: drill.game().title().to_owned(),
        }).collect();
        let title = format!("Make drill set-up · frame {}", fit.ask.frame);
        named_macros::open_frame_question(rows, title).then_some(Self { fit, rows: settings_rows, cursor, pane: FramePane::Asked, note: None })
    }

    /// Whether the game choice is still on screen.
    pub fn asked(&self) -> bool { matches!(self.pane, FramePane::Asked) }

    /// Apply one question press; false closes the question.
    pub fn press(&mut self, button: Button) -> bool {
        match button {
            Button::Up => { self.cursor = crate::model::menu::stepped(self.cursor, DRILLS.len(), false); self.note = None; }
            Button::Down => { self.cursor = crate::model::menu::stepped(self.cursor, DRILLS.len(), true); self.note = None; }
            Button::B => return false,
            Button::A => match self.fit.fits[self.cursor] {
                Err(why) => {
                    let text = why.text().to_owned();
                    replay_capture::notify(text.clone());
                    self.note = Some(text);
                }
                Ok(_) => {
                    let drill = DRILLS[self.cursor];
                    let Some(key) = self.fit.key else { return true };
                    let root = Path::new(crate::model::storage::ROOT);
                    let name = saved::frame_name(&saved::all(root).0, drill, key, self.fit.ask.frame, &stage_label(key.0));
                    named_macros::close_frame_question_list();
                    named_macros::offer_external_name_titled(FRAME_NAME_TOKEN, "Name set-up", &name, "Saving this set-up");
                    self.pane = FramePane::Naming { drill, token: FRAME_NAME_TOKEN };
                }
            },
            _ => {}
        }
        true
    }

    /// Complete a confirmed name and save, or wait for the keyboard.
    pub fn tick(&mut self) -> bool {
        let FramePane::Naming { drill, token } = self.pane else { return true };
        if let Some(name) = named_macros::take_confirmed_name_for(token) {
            let Some(key) = self.fit.key else { return false };
            let Ok(kept) = self.fit.fits[drill as usize] else { return false };
            let file = Saved::from_frame(name.trim().to_owned(), drill, key, kept, self.rows[drill as usize],
                saved::FrameSource { facing: [self.fit.ask.you_facing, self.fit.ask.other_facing],
                    capture: self.fit.ask.capture.as_str(), frame: self.fit.ask.frame });
            let note = match saved::save_new(Path::new(crate::model::storage::ROOT), file) {
                Ok(_) => format!("Saved {}: it is in {}'s Saved set-ups", name.trim(), drill.game().title()),
                Err(error) => error.to_string(),
            };
            replay_capture::notify(note);
            return false;
        }
        named_macros::external_name_open(token) || named_macros::confirmed_name_waiting(token)
    }

    /// Retire the question and any outstanding naming request.
    pub fn close(&self) {
        match self.pane {
            FramePane::Asked => named_macros::close_frame_question_list(),
            FramePane::Naming { token, .. } => named_macros::discard_external_name(token),
        }
        named_macros::end_frame_question();
    }

    /// Draw the game rows and their captured start options.
    pub fn paint(&self, menu: &Menu, frame: &mut crate::model::frame::Frame) {
        let drill = DRILLS[self.cursor];
        let percent = if drill == Drill::Juggler { crate::model::edge_juggle::JUGGLE_PERCENT }
            else { self.rows[drill as usize].percent };
        let footer = saved::frame_footer(&self.fit.fits[self.cursor], drill, percent);
        let rows: Vec<_> = DRILLS.into_iter().map(|drill| (drill.game().title().to_owned(), String::new())).collect();
        crate::model::screens::hot_list_frame(menu, &format!("Make drill set-up · frame {}", self.fit.ask.frame),
            &footer, &rows, self.cursor, 0, frame);
        frame.dialog = true;
        frame.white_cursor = false;
        frame.crumb.clear();
        let _ = core::fmt::Write::write_fmt(&mut frame.crumb, format_args!("Make drill set-up · frame {}", self.fit.ask.frame));
        frame.hint.clear();
        let _ = core::fmt::Write::write_str(&mut frame.hint, "Up/Down move   A choose   B cancel");
        if let Some(note) = &self.note {
            frame.help[1].clear();
            let _ = core::fmt::Write::write_str(&mut frame.help[1], note);
        }
    }
}
