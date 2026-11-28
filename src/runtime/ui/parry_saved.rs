//! Parry practice's saved practices (`artifacts/rc15-parry/DESIGN.md` §5) on the shared saved-file list (`layouts::SavedList`):
//! `parry/<id>.json` through the `Store`, references only. Use wires the CPU's active macro and Loop and turns Parry practice
//! On; a practice whose macro or start save was deleted is listed unusable and refuses Use.

use std::path::Path;

use super::layouts::SavedList;
use crate::engine::library::LoopCount;
use crate::engine::parry_practice::{check, Practice, Usable, DIR};
use crate::engine::rr_host::{parry_check, parry_use, parry_wiring, PARRY_MACRO_MISSING, PARRY_NO_RECORDING, PARRY_START_SAVE_MISSING};
use crate::model::menu::Menu;
use crate::model::store::{self, lowest_free, Store};

fn refusal(usable: Usable) -> Option<&'static str> {
    match usable {
        Usable::Yes => None,
        Usable::MacroMissing => Some(PARRY_MACRO_MISSING),
        Usable::StartSaveMissing => Some(PARRY_START_SAVE_MISSING),
    }
}

#[derive(Default)]
pub struct ParryPractices {
    rows: Vec<(String, Practice, Usable)>,
}

impl ParryPractices {
    fn practice(&self, id: &str) -> Result<(Practice, Usable), String> {
        self.rows.iter().find(|r| r.0 == id).map(|r| (r.1.clone(), r.2)).ok_or_else(|| format!("No practice {id}"))
    }

    fn finish(&self, root: &Path, id: Option<&str>, p: Practice, done: String) -> Result<String, String> {
        let library = Store::<Practice>::new(root.join(DIR));
        store::used_write(&library, &store::used_all(&library).0, id, p).map(|_| done).map_err(|e| e.to_string())
    }
}

impl SavedList for ParryPractices {
    fn title(&self) -> &'static str {
        "Saved parry practices"
    }

    fn naming(&self) -> &'static str {
        "Name practice"
    }

    fn saved_rows(&mut self, root: &Path) -> (Vec<(String, String, String)>, usize, usize) {
        let (files, skipped) = store::used_all(&Store::<Practice>::new(root.join(DIR)));
        let (listed, hot) = store::used_listed(&files);
        self.rows = listed.into_iter().map(|(id, p)| { let (opens, start) = parry_check(root, &p.macro_id); (id, p, check(opens, start)) }).collect();
        let rows = self.rows.iter().map(|(id, p, u)| {
            let loops = match p.loop_count { LoopCount::Infinite => "∞".to_owned(), LoopCount::Finite(n) => n.to_string() };
            let detail = refusal(*u).map_or_else(|| format!("{} · Loop {loops}", p.macro_id), |why| format!("unusable · {why}"));
            (id.clone(), p.name.clone(), detail)
        });
        (rows.collect(), hot, skipped)
    }

    fn footer(&self, cursor: usize, skipped: usize) -> String {
        let first = self.rows.get(cursor).map_or("No saved practices yet: Save this parry practice saves one", |r| refusal(r.2).unwrap_or(&r.1.name));
        format!("{first}\nA open   B back{}", if skipped > 0 { format!("   {skipped} skipped") } else { String::new() })
    }

    fn saved_rename(&mut self, root: &Path, id: &str, name: &str) -> Result<String, String> {
        let p = Practice { name: name.trim().to_owned(), ..self.practice(id)?.0 };
        let done = format!("Renamed to {}", p.name);
        self.finish(root, Some(id), p, done)
    }

    fn saved_copy(&mut self, root: &Path, id: &str) -> Result<String, String> {
        let p = self.practice(id)?.0;
        let files = store::used_all(&Store::<Practice>::new(root.join(DIR))).0;
        let name = lowest_free(|n| format!("{} {n}", p.name.trim()), files.iter().map(|e| e.1.name.as_str()));
        self.finish(root, None, Practice { name, ..p }, "Duplicated: the copy is at the top".to_owned())
    }

    fn saved_remove(&mut self, root: &Path, id: &str) -> Result<String, String> {
        let name = self.practice(id)?.0.name;
        Store::<Practice>::new(root.join(DIR)).delete(id).map(|()| format!("Deleted {name}")).map_err(|e| e.to_string())
    }

    /// Use: the CPU's active macro and Loop become the practice's, and Parry practice turns On with its set.
    fn saved_use(&mut self, root: &Path, id: &str, menu: Option<&mut Menu>) -> Result<String, String> {
        let (p, usable) = self.practice(id)?;
        if let Some(why) = refusal(usable) {
            return Err(why.to_owned());
        }
        parry_use(root, &p.macro_id, p.loop_count)?;
        if let Some(menu) = menu {
            menu.parry_on(usize::from(p.set));
        }
        let done = format!("Loaded {}: close the menu and press ZR+Up", p.name);
        self.finish(root, Some(id), p, done)
    }

    /// Save this parry practice: the CPU's active macro and Loop, and the session row's set.
    fn saved_new(&mut self, root: &Path, name: &str, _menu: Option<&Menu>) -> Option<Result<String, String>> {
        let Some((macro_id, loop_count)) = parry_wiring(root) else { return Some(Err(PARRY_NO_RECORDING.to_owned())) };
        let set = if crate::runtime::features::parry::chosen_free() { 2 } else { 1 };
        let p = Practice { schema_version: 1, name: name.trim().to_owned(), macro_id, loop_count, set, used: 0 };
        let done = format!("Saved {}", p.name);
        Some(self.finish(root, None, p, done))
    }

    fn new_name(&mut self, root: &Path) -> String {
        let files = store::used_all(&Store::<Practice>::new(root.join(DIR))).0;
        lowest_free(|n| format!("Parry practice {n}"), files.iter().map(|e| e.1.name.as_str()))
    }
}
