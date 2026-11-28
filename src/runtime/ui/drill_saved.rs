//! The menu worker's saved drill set-ups.
use std::path::Path;

use super::layouts::SavedList;
use crate::editors::setups::{Screens, DRILL};
use crate::model::edge_juggle::{saved::{self, Fit, Saved}, Drill};
use crate::model::menu::Menu;
use crate::runtime::features::{btt::stage_label, edge_juggle::saved as game};

const NO_SETUP: &str = "No set-up to save yet: use Set up… first"; // restriction: drill-setup-none-to-save
const STAGE_UNREAD: &str = "The stage could not be read"; // restriction: edge-juggle-stage-unread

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
                let running = menu.load_drill(self.drill, &file.rows());
                game::load(self.drill, (file.stage, file.form), file.kept());
                let next = if running { "back to Ready with it" } else { "Start plays it" };
                saved::use_file(root, &id, None).map(|()| format!("Loaded {}: {next}", file.name)).map_err(|e| e.to_string())
            }),
            Fit::OtherFloor => Err("This set-up's floor is not on the stage now".to_owned()), // restriction: drill-setup-other-floor
            Fit::Unread => Err(STAGE_UNREAD.to_owned()),
        })
    }

    fn can_save(&mut self, _root: &Path) -> Result<(), String> {
        game::kept(self.drill).map(|_| ()).ok_or_else(|| NO_SETUP.to_owned())
    }

    fn saved_new(&mut self, root: &Path, name: &str, menu: Option<&Menu>) -> Option<Result<String, String>> {
        let menu = menu?;
        Some((|| {
            let kept = game::kept(self.drill).ok_or_else(|| NO_SETUP.to_owned())?;
            let key = game::stage().ok_or_else(|| STAGE_UNREAD.to_owned())?;
            let file = Saved::of(name.trim().to_owned(), self.drill, key, kept, menu.drill_rows(self.drill));
            saved::save_new(root, file).map(|_| format!("Saved {}", name.trim())).map_err(|e| e.to_string())
        })())
    }

    fn new_name(&mut self, root: &Path) -> String {
        game::stage().map_or_else(String::new, |key| saved::default_name(&saved::all(root).0, self.drill, key, &stage_label(key.0)))
    }
}
