//! Worker-side stage handoff, sliced scenario scan and marks cache.
use std::path::PathBuf;

use crate::engine::macro_ui::clip_panel::ClipEditor;
use crate::engine::macro_ui::scenario::{self, Cache, CopyState, Ids, Phase, Stage, StageCopy, Why};
use crate::engine::macro_ui::scrub_track::Block;
use crate::model::edge_juggle::saved::StageKey;
use smash::lib::lua_const::*;

fn ids() -> Ids {
    Ids { ground: *SITUATION_KIND_GROUND, air: *SITUATION_KIND_AIR, cliff: *SITUATION_KIND_CLIFF,
        damage: *FIGHTER_STATUS_KIND_DAMAGE, damage_fall: *FIGHTER_STATUS_KIND_DAMAGE_FALL,
        falls: [*FIGHTER_STATUS_KIND_FALL, *FIGHTER_STATUS_KIND_FALL_AERIAL, *FIGHTER_STATUS_KIND_FALL_SPECIAL],
        kos: [*FIGHTER_STATUS_KIND_DEAD, *FIGHTER_STATUS_KIND_STANDBY, *FIGHTER_STATUS_KIND_REBIRTH] }
}

fn directory() -> PathBuf {
    std::path::Path::new(crate::model::storage::ROOT).join("replay_marks")
}

fn read_cache(capture: &str, key: StageKey) -> Option<String> {
    let path = directory().join(scenario::cache_name(capture, key));
    let bytes = crate::model::store::read_bounded(&path, Cache::MAX_BYTES as u64).ok()?;
    String::from_utf8(bytes).ok()
}

fn write_cache(capture: &str, key: StageKey, json: &str) {
    let dir = directory();
    if std::fs::create_dir_all(&dir).is_ok() {
        let _ = crate::model::store::write_replace(&dir.join(scenario::cache_name(capture, key)), json.as_bytes());
    }
}

pub(super) fn delete(id: &str) {
    let Some(capture) = id.strip_prefix("saved:") else { return };
    let dir = directory();
    let mut listing = crate::model::store::CatalogListing::open(&dir);
    while listing.step(None) {}
    if let Some(files) = listing.finish() {
        for stem in files.keys() {
            let name = format!("{stem}.json");
            if scenario::cache_of(&name, capture) {
                let _ = std::fs::remove_file(dir.join(name));
            }
        }
    }
}

/// Called while the worker owns the editor; the stage is borrowed only while the block is locked.
pub(super) fn service(editor: &mut ClipEditor, block: &Block) {
    if !crate::runtime::ui::facts::fact_practice_enabled() {
        block.set_stage_owned(false);
        block.set_stage_active(false);
        return;
    }
    let (session, scenario) = editor.scenario_parts();
    if !matches!(scenario.phase(), Phase::Copying | Phase::Scanning) {
        block.set_stage_active(false);
        return;
    }
    let mut copy = block.stage.lock();
    if scenario.attach_copy() {
        block.set_stage_active(false);
        *copy = StageCopy::new();
    }
    block.set_stage_active(true);
    if !block.stage_owned() { return; }
    match copy.state {
        CopyState::Failed(why) => { scenario.refuse(why); block.set_stage_active(false); return; }
        CopyState::Wanted | CopyState::Sweeping => return,
        CopyState::Done => {}
    }
    let Some(key) = copy.key else { scenario.refuse(Why::StageUnread); block.set_stage_active(false); return };
    let ids = *copy.ids.get_or_insert_with(ids);
    let stage = Stage { lines: &copy.lines[..copy.len], blast: copy.blast, camera_top: copy.camera_top };
    let mut hit = false;
    if scenario.phase() == Phase::Copying {
        let cached = scenario.capture().and_then(|capture| read_cache(capture, key));
        if scenario.staged(session, &ids, &stage, key, cached.as_deref()).is_err() {
            block.set_stage_active(false);
            return;
        }
        hit = scenario.phase() == Phase::Ready;
    }
    #[cfg(feature = "diag")]
    let start = std::time::Instant::now();
    let output = if scenario.phase() == Phase::Scanning {
        match scenario.advance(session, &ids, &stage, 512) {
            Ok(output) => output,
            Err(_) => { block.set_stage_active(false); return; }
        }
    } else { None };
    #[cfg(feature = "diag")]
    { copy.scan_micros += start.elapsed().as_micros(); }
    if let (Some(capture), Some(json)) = (scenario.capture(), output.as_deref()) {
        write_cache(capture, key, json);
    }
    if scenario.phase() == Phase::Scanning {
        crate::runtime::ui::worker::wake();
    } else if scenario.phase() == Phase::Ready {
        block.set_stage_active(false);
        crate::runtime::diag_log::diagnostic(format_args!(
            "[Scenario] marks capture={} stage={}-{} lines={} frames={} sets={}/{} ms={} cache={}",
            scenario.capture().unwrap_or("unsaved"), key.0, key.1, copy.len, scenario.frames(),
            scenario.marks(0).len(), scenario.marks(1).len(), {
                #[cfg(feature = "diag")]
                { copy.scan_micros / 1000 }
                #[cfg(not(feature = "diag"))]
                { 0 }
            }, if scenario.capture().is_none() { "none" } else if hit { "hit" } else { "miss" }));
    } else {
        block.set_stage_active(false);
    }
}
