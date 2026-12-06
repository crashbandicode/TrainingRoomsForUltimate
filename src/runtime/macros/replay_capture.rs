//! Observe the latest native Vault replay without changing its input or simulation.
//!
//! Call `before_frame` / `after_frame` around the existing original fighter-frame
//! callback, outside the Training-only gate. Export uses the same portable macro
//! as manual recording. A replay is selected and played through the native Vault;
//! its captured timeline remains available when returning to Training.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::convert::TryFrom;

use smash::app::{self, lua_bind::*, BattleObjectModuleAccessor, Fighter};
use smash::lib::lua_const::*;
use crate::engine::library::Role;
use crate::engine::macro_ui::clip_marks::{Span, WATCH_SPANS};
use crate::engine::rr_host;
use {crate::engine::macros::InputFrame, crate::engine::macros::LiveFrame, crate::engine::macros::LiveInput, crate::engine::macros::ReplayFrame, crate::engine::macros::ReplaySession, crate::engine::macros::StartState, crate::engine::macros::MAX_FRAMES};
use {crate::engine::macro_ui::macro_panel::{fighter_gate, ClipAsk, FighterGate, FighterRoles, FighterSide, LibraryRow, Pad, View}, crate::engine::macro_ui::clip_browser::{ClipBrowser, Effect as BrowserEffect}, crate::engine::macro_ui::clip_panel::{direction_action, scrub_repeat_step, shoulder_action, ClipAction, ClipEditor, ClipEffect, ClipView, CloseInputGuard, FighterOutcome, PreviewTail, FIGHTER_REFUSED}};
use crate::model::recording_menu::{RecordingScreens, ViewRole};

use crate::runtime::features::target_trace;
use crate::runtime::lobby::game_mode;
use crate::runtime::game::{self, natives};
use crate::runtime::roster::{character_roster, roster_requests};
use crate::runtime::ui::facts;
use crate::runtime::scene;
use crate::model::sites_pkg2::{MOTION_FRAME_OFFSET, MOTION_KIND_OFFSET};
use crate::engine::macros::{PackedPose, Pose};

const REPLAY_MODE_13_0_5: u32 = 0x05010100;
// Native calibration: all 4,222 post-frame samples exactly recovered the mapped
// buttons/left axes with this scale. The mapped callback precedes that fighter
// simulation tick; replay itself never calls that callback. AI values may be off-grid.
// The120-scale conversion now lives in LiveInput::project, at the consumer seam.
static ENABLED: AtomicBool = AtomicBool::new(false);
static EDITOR: Mutex<Option<Editor>> = Mutex::new(None);
static TAIL: Mutex<PreviewTail> = Mutex::new(PreviewTail::new());
static BROWSER: Mutex<Option<Browser>> = Mutex::new(None);
static REVISION: AtomicU64 = AtomicU64::new(1);
static SELECTION_REVISION: AtomicU64 = AtomicU64::new(1);
static HOLD: Mutex<(i32, u32, bool)> = Mutex::new((0, 0, false));
static TARGET_TAP: Mutex<crate::engine::macro_ui::clip_panel::TargetTap> = Mutex::new(crate::engine::macro_ui::clip_panel::TargetTap::new());
static RELOAD: Mutex<Option<Reload>> = Mutex::new(None);
static FAILED_SELECTION: AtomicU64 = AtomicU64::new(0);
/// A recording's opening waited three seconds for the CPU and was dropped (`take_recording_timeout`).
static RECORDING_TIMED_OUT: AtomicBool = AtomicBool::new(false);
pub const CPU_NOT_SETTLED: &str = "CPU did not settle; capture opening cancelled";
static CLOSE_ARM: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static CLOSE_INPUT: hos_lock::Mutex<CloseInputGuard> = hos_lock::Mutex::new(CloseInputGuard::new());
#[cfg(feature = "named-input-trace")]
static CLOSE_TRACE_LEFT: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "named-input-trace")]
static CLOSE_TRACE_ID: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "named-input-trace")]
const CLOSE_TRACE_LIMIT: u64 = 600;
use crate::engine::mii::{inventory::MiiClass, lifetime::Configuration, replay::{RawMii,Target}};
struct Browser { origin: scene::Session, ui: ClipBrowser, revision: u64, request: Option<crate::engine::macro_ui::recordings::OpenRequest> }
/// `switch` is set only by an answered Switch prompt: the recorded fighter is then
/// requested once, and cleared when that request settles, fails or is cancelled. An
/// editor without it never changes the CPU, whatever fighter the track recorded.
struct Editor { origin: scene::Session, clip:ClipEditor, association:[Result<RawMii,String>;8], resolved:[Option<Configuration>;8], resolve_failed:u8, switch:bool, then_player:bool, fighter_generation:u64, source:Option<(String,bool)>, capture_id:Option<String>, request:Option<crate::engine::macro_ui::recordings::OpenRequest> }
impl std::ops::Deref for Editor {type Target=ClipEditor;fn deref(&self)->&ClipEditor {&self.clip}}
impl std::ops::DerefMut for Editor {fn deref_mut(&mut self)->&mut ClipEditor {&mut self.clip}}
impl Editor {
    /// Recorded Mii of one track. `previous` is the older capture, which keeps no
    /// exact association.
    fn raw_for(&self,entry:i32,kind:i32,previous:bool)->Result<crate::engine::mii::replay::RawMii,String> {
        if previous { return Err("Previous capture has no exact Mii association".into()); }
        let entry=usize::try_from(entry).map_err(|_|"Invalid capture entry")?;
        let raw=self.association.get(entry).ok_or("Invalid capture entry")?.as_ref().map_err(|error| error.clone())?;
        if raw.class().kind()!=kind as u32 { return Err("Capture fighter identity changed".into()); }
        Ok(*raw)
    }
    fn raw(&self)->Result<crate::engine::mii::replay::RawMii,String> {
        let view=self.view();
        self.raw_for(view.entry,view.fighter_kind,view.previous_selected)
    }
    /// The recorded identity a Switch would load. `Ok(None)` is a Mii whose exact
    /// configuration is not resolved yet. Preview and Keep never need either
    /// (`engine::macro_ui::replay_target::clip_target`, host-tested).
    fn target_for(&self,entry:i32,kind:i32,previous:bool)->Result<Option<Target>,String> {
        let raw=self.raw_for(entry,kind,previous);
        let index=usize::try_from(entry).ok().filter(|index|*index<self.resolved.len());
        crate::engine::macro_ui::replay_target::clip_target(kind, raw.as_ref().map_err(String::as_str),
            index.and_then(|index|self.resolved[index]), index.is_some_and(|index|self.resolve_failed & (1 << index) != 0),
            true)
    }
    fn target(&self)->Result<Option<Target>,String> {
        let view=self.view();
        self.target_for(view.entry,view.fighter_kind,view.previous_selected)
    }
    /// One selection's fighter gate against the settled CPU. Only the exact
    /// readiness predicate counts as a match, so a same-class Mii whose exact
    /// configuration is unknown or different is a mismatch.
    fn gate_for(&self,entry:i32,kind:i32,previous:bool,current:Option<i32>)->FighterGate {
        let target=self.target_for(entry,kind,previous);
        let switchable=target.is_ok();
        let matches=target.ok().flatten().is_some_and(|target|
            crate::runtime::macros::named_macros::recorded_target_matches(target,current));
        let prompt=crate::runtime::macros::port::sync::read(&crate::runtime::compat::menu::MENU).fighter_prompt==crate::engine::compat::menu::OnOff::ON;
        fighter_gate(prompt,switchable,matches)
    }
}
/// What the open fighter prompt will do with its answer. `action` is the track or
/// capture change held back until then; None means the editor's opening track.
#[derive(Clone,Copy)]
struct Pending { revision:u64, action:Option<ClipAction> }
static PENDING: Mutex<Option<Pending>> = Mutex::new(None);
static FRAME_NO_SECOND: AtomicBool = AtomicBool::new(false);
/// Resolve recorded metadata before asking, without changing the CPU or track.
/// This uses the existing native-service loading window and its safety gates.
#[derive(Clone,Copy)]
struct ResolveSelection { action:Option<ClipAction>, entry:usize }
type ResolveTicket = crate::runtime::roster::character_roster::mii_replay::Ticket;
struct Reload { editor:Editor, requested:bool, ticks:u32, revision:u64,
    selection:Option<ResolveSelection>,
    resolving:Option<ResolveTicket>, resolve_error:Option<String> }
pub(crate) fn selection_revision()->u64 {SELECTION_REVISION.load(Ordering::Acquire)}
fn target_ready(target:Target,current:Option<i32>)->bool {
    let Some(_kind)=current else {return false;};
    crate::runtime::macros::identity::clip_ready(target)
}
use crate::engine::macros::handoff::{VaultArchive as Capture, VaultEvent};
static CAPTURE: Mutex<Capture> = Mutex::new(Capture::new());

// Only native callbacks own the in-flight pair and native replay epoch.
struct VaultHook {
    epoch: u64, recording: bool, truncated: bool, counts: [usize; 8],
    pending: [Option<ReplayFrame>; 8],
    /// The entries whose fighter identity this capture has posted.
    named: [bool; 8],
}
static VAULT_HOOK: hos_lock::Mutex<VaultHook> = hos_lock::Mutex::new(VaultHook {
    epoch: 0, recording: false, truncated: false, counts: [0; 8], pending: [None; 8], named: [false; 8],
});
// rc.8 R4: the slots are sized in `handoff::REPLAY_EVENT_SLOTS`, which says what a full mailbox does.
static VAULT_EVENTS: hos_lock::Mailbox<VaultEvent, { crate::engine::macros::handoff::REPLAY_EVENT_SLOTS }> = hos_lock::Mailbox::new();
/// rc.8 §7 (diag): the most vault events waiting at once (`diag_log`'s `[MailboxPeak]`).
#[cfg(feature = "diag")]
pub(crate) fn vault_high_water() -> u32 { VAULT_EVENTS.high_water() }
static VAULT_DROPPED_EPOCH: AtomicU64 = AtomicU64::new(0);

fn post_vault(epoch: u64, event: VaultEvent) -> bool {
    let posted = VAULT_EVENTS.post(event);
    if !posted { VAULT_DROPPED_EPOCH.store(epoch, Ordering::Release); }
    crate::runtime::ui::worker::wake();
    posted
}

/// Worker entry, before UI commands may open the captured timeline.
pub fn worker_vault_events() {
    // Only this worker uses the scratch; allocate directly on its heap once.
    static SCRATCH: Mutex<Vec<(u64, usize)>> = Mutex::new(Vec::new());
    let mut scratch = SCRATCH.lock().unwrap();
    if scratch.is_empty() { scratch.resize(crate::engine::macros::handoff::REPLAY_EVENT_SLOTS, (0, 0)); }
    VAULT_EVENTS.drain_with_scratch(&mut scratch, |event| {
        CAPTURE.lock().unwrap().apply(event, VAULT_DROPPED_EPOCH.load(Ordering::Acquire));
    });
    let dropped = VAULT_EVENTS.take_dropped();
    if dropped != 0 {
        let epoch = VAULT_DROPPED_EPOCH.load(Ordering::Acquire);
        CAPTURE.lock().unwrap().note_loss(epoch);
        println!("[MacroHandoff] vault_events_dropped={dropped} epoch={epoch}");
    }
}

pub fn init() {
    // This verifies the owned 13.0.5 scene-access boundary before direct reads.
    ENABLED.store(game_mode::init(), Ordering::Release);
}

fn in_replay() -> bool {
    ENABLED.load(Ordering::Acquire)
        && game_mode::current().is_some_and(|mode| {
            mode.initialized && mode.melee == 0 && mode.mode == REPLAY_MODE_13_0_5
        })
}

/// Clone once when opening the replay-window editor, not on each render frame.
pub fn latest() -> Option<ReplaySession> {
    let capture = CAPTURE.lock().unwrap();
    capture.session.tracks.iter().any(|t| !t.frames.is_empty())
        .then(|| capture.session.clone())
}

pub(crate) fn notify(message: String) {
    if let Some(editor) = EDITOR.lock().unwrap().as_mut() {
        editor.report_error(message);
        crate::runtime::macros::port::sync::assign(&crate::runtime::compat::common::menu::MENU_RECEIVED_INPUT, true);
        return;
    }
    crate::runtime::lobby::training::ui::notifications::notification("Clip Editor".into(), message.into(), 180);
}

fn notify_recording(message: String, screen: Option<&mut RecordingScreens>) {
    if crate::runtime::ui::state::OPEN.load(Ordering::Acquire)
        && EDITOR.lock().unwrap().is_none()
        && screen.is_some_and(|screen| screen.refuse(message.clone())) {
        return;
    }
    notify(message);
}

/// Show a pending frame-request refusal on the editor's notice line.
pub fn report_frame_error() {
    if FRAME_NO_SECOND.swap(false, Ordering::AcqRel) && panel_visible() {
        notify(crate::engine::macro_ui::clip_panel::NO_SECOND_FIGHTER.into());
    }
}

pub fn open_editor() {
    open_browser(None);
}

fn open_browser(expected_revision: Option<u64>) {
    let Some(origin) = scene::PRACTICE.current() else { return; };
    if !crate::runtime::ui::facts::fact_practice_enabled() || !crate::runtime::ui::facts::fact_ready_go() || !crate::runtime::ui::facts::fact_fighters_present()
        || crate::runtime::lobby::training::recording_or_playback()
        || crate::runtime::macros::save_states::is_loading()
        || crate::runtime::roster::character_roster::busy() || crate::engine::rr_host::previewing() || loading()
    {
        notify("Open the replay window in idle practice".into());
        return;
    }
    let (rows, skipped) = browser_rows();
    if rows.is_empty() {
        notify("Save a replay with match capture on, or play one in Vault first".into());
        return;
    }
    {
        let mut browser = BROWSER.lock().unwrap();
        // A refusal may rescan the library, but must not reopen after Cancel or
        // interruption while that I/O was in flight.
        if expected_revision.is_some_and(|revision|
            !browser.as_ref().is_some_and(|b| b.origin == origin && b.revision == revision && b.ui.opening())) { return; }
        if !scene::PRACTICE.owns(origin) || crate::runtime::macros::named_macros::suspended() || !crate::runtime::ui::facts::fact_practice_enabled() { return; }
        *browser = Some(Browser { origin, ui: ClipBrowser::new(rows, skipped),
            revision: REVISION.fetch_add(1, Ordering::Relaxed) + 1, request: None });
    }
    crate::runtime::macros::port::sync::assign(&crate::runtime::compat::common::menu::MENU_RECEIVED_INPUT, true);
}

/// The Replay window's rows as storage has them now, and how many files were skipped.
fn browser_rows() -> (Vec<LibraryRow>, usize) {
    let mut rows = Vec::new();
    {
        let capture = CAPTURE.lock().unwrap();
        if capture.session.tracks.iter().any(|track| !track.frames.is_empty()) {
            rows.push(LibraryRow { id: "latest".into(), label: "Latest Vault capture".into() });
        }
        if capture.previous.is_some() {
            rows.push(LibraryRow { id: "previous".into(), label: "Previous Vault capture".into() });
        }
    }
    let mut skipped = 0;
    match crate::runtime::macros::replay_store::archive().list() {
        Ok(listing) => {
            skipped = listing.skipped.len();
            rows.extend(listing.entries.into_iter().map(|entry| LibraryRow {
                id: format!("saved:{}", entry.id),
                label: format!("{} · {}f{}", entry.replay_name, entry.frames,
                    if entry.truncated { " (partial)" } else { "" }),
            }));
        }
        Err(error) => notify(format!("Saved capture library: {error}")),
    }
    (rows, skipped)
}

/// Deletes one capture: a Vault capture of this boot from memory, a saved one from the card. A failure is reported and
/// leaves it in storage; the caller lists again afterwards.
pub fn delete_recording(id: &str) {
    let deleted = match id {
        "latest" | "previous" => {
            CAPTURE.lock().unwrap().forget(id == "latest");
            Ok(true)
        }
        _ => id.strip_prefix("saved:").ok_or_else(|| "Unknown replay capture".to_owned())
            .and_then(|id| crate::runtime::macros::replay_store::archive().delete(id).map_err(|error| error.to_string())),
    };
    if let Err(error) = deleted {
        notify(format!("Saved capture library: {error}"));
    } else if matches!(deleted, Ok(true)) {
        super::scenario_scan::delete(id);
    }
}

pub fn recordings() -> Vec<crate::model::recording_menu::RecordingFile> {
    use crate::engine::macro_ui::recordings::rows;
    let mut result = {
        let capture = CAPTURE.lock().unwrap();
        rows(Some(&capture.session), capture.previous.as_ref(), &[], kind_label)
    };
    match crate::runtime::macros::replay_store::archive().list() {
        Ok(listing) => result.extend(rows(None, None, &listing.entries, kind_label)),
        Err(error) => notify(format!("Saved capture library: {error}")),
    }
    result
}

pub fn open_recording(id: &str, request: crate::engine::macro_ui::recordings::OpenRequest, screen: Option<&mut RecordingScreens>) {
    let Some(origin) = scene::PRACTICE.current() else { return; };
    if !crate::runtime::ui::facts::fact_practice_enabled() || !crate::runtime::ui::facts::fact_ready_go() || !crate::runtime::ui::facts::fact_fighters_present()
        || crate::runtime::lobby::training::recording_or_playback()
        || crate::runtime::macros::save_states::is_loading()
        || crate::runtime::roster::character_roster::busy() || crate::engine::rr_host::previewing() || loading()
    {
        notify_recording("Open the replay window in idle practice".into(), screen);
        return;
    }
    RECORDING_TIMED_OUT.store(false, Ordering::Release);
    let (ui, effect) = crate::engine::macro_ui::recordings::open_one(id, crate::runtime::ui::facts::fact_waiting_scene());
    let revision = REVISION.fetch_add(1, Ordering::Relaxed) + 1;
    {
        let mut browser = BROWSER.lock().unwrap();
        if !scene::PRACTICE.owns(origin) { return; }
        *browser = Some(Browser { origin, ui, revision, request: Some(request) });
    }
    browser_effect(effect, revision, screen);
    crate::runtime::macros::port::sync::assign(&crate::runtime::compat::common::menu::MENU_RECEIVED_INPUT, true);
}

/// A recording's opening from the Recordings screen waits for the CPU to be idle (the waiting room).
pub fn recording_waiting() -> bool {
    BROWSER.lock().unwrap().as_ref().is_some_and(|b| b.request.is_some() && b.ui.pending())
}

/// B on the waiting recording's screen: that opening is dropped.
pub fn cancel_recording() {
    let revision = BROWSER.lock().unwrap().as_ref().filter(|b| b.request.is_some()).map(|b| b.revision);
    if let Some(revision) = revision { close_editor_revision(false, Some(revision)); }
}

/// The wait ended after three seconds with the CPU still busy (read once).
pub fn take_recording_timeout() -> bool { RECORDING_TIMED_OUT.swap(false, Ordering::AcqRel) }

/// The decoded source is small ownership metadata; its buffers remain worker-owned.
struct CaptureSource {
    session: ReplaySession,
    name: String,
    previous: Option<ReplaySession>,
    miis: Option<crate::engine::mii::replay::ReplayMiis>,
    stage_key: Option<crate::model::edge_juggle::saved::StageKey>,
}

fn open_capture(id: &str, revision: u64) -> Result<(), String> {
    let source = read_capture_source(id)?;
    install_capture_source(source, revision, id)
}

/// A saved file uses the Replay window's editor and keyboard.
pub fn open_file_editor(id: &str, combo: bool, player: bool) {
    let Some(origin) = scene::PRACTICE.current() else { return; };
    let root = std::path::Path::new(crate::model::storage::ROOT);
    let result = if combo {
        crate::model::combo_record::ComboLibrary::new(root.join("combos")).load(id)
            .map_err(|error| error.to_string()).and_then(ClipEditor::combo_file)
    } else {
        crate::engine::macros::Library::new(root.join(crate::engine::library::MACROS_DIR)).load_edited(id)
            .map_err(|error| error.to_string()).and_then(|recording| ClipEditor::macro_file(recording, player))
    };
    let editor = match result { Ok(editor) => editor, Err(error) => { notify(error); return; } };
    if !capture_ready() { return; }
    {
        let mut owner = EDITOR.lock().unwrap();
        if !scene::PRACTICE.owns(origin) { return; }
        *owner = Some(Editor { origin, clip: editor,
            association: std::array::from_fn(|_| Err(String::new())), resolved: [None; 8], resolve_failed: 0, switch: false, then_player: false, fighter_generation:0, source: Some((id.to_owned(), player)), capture_id: None, request: None });
    }
    PENDING.lock().unwrap().take();
    SELECTION_REVISION.fetch_add(1, Ordering::AcqRel);
    REVISION.fetch_add(1, Ordering::Relaxed);
    *HOLD.lock().unwrap() = (0, 0, false);
    crate::runtime::macros::port::sync::assign(&crate::runtime::compat::common::menu::MENU_RECEIVED_INPUT, true);
}

static FILE_NAME: Mutex<Option<crate::engine::rr_runtime::ClipFile>> = Mutex::new(None);

fn name_file(file: crate::engine::rr_runtime::ClipFile) {
    let (title, name) = match &file {
        crate::engine::rr_runtime::ClipFile::Macro(recording) => ("Name macro", recording.name.as_str()),
        crate::engine::rr_runtime::ClipFile::Combo(recording) => (match recording.unit_kind() {
            crate::model::combo_record::UnitKind::Link => "Name combo",
            crate::model::combo_record::UnitKind::Step => "Name drill",
        }, recording.name.as_str()),
    };
    let request = EDITOR.lock().unwrap().as_ref().and_then(|editor| editor.request);
    let title = match request {
        Some(request) if request.make == crate::model::recording_menu::Make::Drill => "Name drill",
        Some(_) => "Name macro",
        None => title,
    };
    crate::runtime::macros::named_macros::offer_external_name_titled(
        crate::engine::macro_ui::macro_panel::CLIP_NAME_TOKEN, title, name, "Save as a new file");
    *FILE_NAME.lock().unwrap() = Some(file);
}

fn service_file_name() {
    let token = crate::engine::macro_ui::macro_panel::CLIP_NAME_TOKEN;
    if let Some(name) = crate::runtime::macros::named_macros::take_confirmed_name_for(token) {
        let file = FILE_NAME.lock().unwrap().take();
        if let Some(file) = file {
            let request = EDITOR.lock().unwrap().as_ref().and_then(|editor| editor.request);
            if let (Some(request), crate::engine::rr_runtime::ClipFile::Macro(recording)) = (request, &file) {
                let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                let role = clip_play_role();
                match crate::engine::rr_runtime::generate(std::path::Path::new(crate::model::storage::ROOT), (**recording).clone(), &name, request.make, role, at) {
                    Ok(crate::engine::rr_runtime::Generated::Macro(id)) => crate::runtime::diag_log::diagnostic(format_args!("[ClipEditor] saved_new={id}")),
                    Ok(crate::engine::rr_runtime::Generated::Pass(ask)) => { close_editor(); crate::engine::rr_host::request_make(ask); }
                    Err(error) => notify(error.to_string()),
                }
                return;
            }
            let source = EDITOR.lock().unwrap().as_ref().and_then(|editor| editor.source.clone());
            let follow = source.as_ref().and_then(|(id, player)| {
                matches!(file, crate::engine::rr_runtime::ClipFile::Macro(_))
                    .then_some((if *player { crate::engine::library::Role::Player } else { crate::engine::library::Role::Cpu }, id.as_str()))
            });
            match crate::engine::rr_runtime::save_clip_file(std::path::Path::new(crate::model::storage::ROOT), file, &name, follow) {
                Ok(id) => {
                    crate::runtime::diag_log::diagnostic(format_args!("[ClipEditor] saved_new={id}"));
                }
                Err(error) => notify(error.to_string()),
            }
        }
    } else if !crate::runtime::macros::named_macros::external_name_open(token) {
        FILE_NAME.lock().unwrap().take();
    }
}

/// Finish archive/JSON decoding before reserving the large editor construction frame.
#[inline(never)]
fn read_capture_source(id: &str) -> Result<CaptureSource, String> {
    let (session, name, previous, miis, stage_key) = match id {
        "latest" => (
            latest().ok_or("No latest Vault capture")?,
            "Latest Vault capture".to_owned(),
            CAPTURE.lock().unwrap().previous.clone(),
            None,
            None,
        ),
        "previous" => (
            CAPTURE.lock().unwrap().previous.clone().ok_or("No previous Vault capture")?,
            "Previous Vault capture".to_owned(),
            None,
            None,
            None,
        ),
        _ => {
            let id = id.strip_prefix("saved:").ok_or("Unknown replay capture")?;
            let saved = crate::runtime::macros::replay_store::archive().load(id).map_err(|error| error.to_string())?;
            if saved.game_version != "13.0.5" {
                return Err(format!("Capture is for Smash {}, expected 13.0.5", saved.game_version));
            }
            (saved.session, saved.replay_name, None, saved.miis, saved.stage_key)
        }
    };
    Ok(CaptureSource { session, name, previous, miis, stage_key })
}

/// The editor publication fence and its payload live only after decoding has unwound.
#[inline(never)]
fn install_capture_source(source: CaptureSource, revision: u64, id: &str) -> Result<(), String> {
    let CaptureSource { session, name, previous, miis, stage_key } = source;
    // Inspect the full owned session once, before ClipEditor selects/crops a track.
    let association=std::array::from_fn(|entry| {
        let miis=miis.as_ref().ok_or_else(||"This capture has no exact Mii configuration; ordinary Mii preferences cannot substitute".to_string())?;
        let kind=session.tracks.iter().find(|track|track.entry==entry as i32)
            .and_then(|track|track.frames.first()).map(|frame|frame.start.fighter_kind as u32)
            .ok_or_else(||"Capture track is absent".to_string())?;
        session.mii_for_track(miis,entry as i32,kind).map_err(str::to_string)
    });
    let result = ClipEditor::new(session, clean_statuses().to_vec())
        .map(|editor| editor.with_move_rules(crate::runtime::macros::replay_move_start::rules()).with_scenario(id.strip_prefix("saved:").map(str::to_owned), stage_key));
    match result {
        Ok(mut editor) => {
            // Do not take preview/named-UI locks under BROWSER: their visibility
            // paths can acquire it. Lifecycle retirement below is the publication
            // fence, with the native mode/status checked again before publication.
            if !capture_ready() { return Err("Practice changed before the capture could open".into()); }
            let mut browser = BROWSER.lock().unwrap();
            let Some(origin) = browser.as_ref().filter(|b| b.revision == revision && b.ui.opening())
                .map(|b| b.origin).filter(|&owner| scene::PRACTICE.owns(owner)) else {
                return Ok(()); // Cancel/departure owns this result; never publish it late.
            };
            if crate::runtime::macros::named_macros::suspended() || !crate::runtime::ui::facts::fact_practice_enabled() {
                return Err("Practice changed before the capture could open".into());
            }
            let current = crate::runtime::ui::facts::fact_cpu_kind()
                .ok_or("Wait for the practice CPU before opening a capture")?;
            if !crate::runtime::ui::facts::fact_cpu_status().is_some_and(|status| clean_statuses().contains(&status)) {
                return Err("Open the clip editor while the CPU is idle or falling".into());
            }
            let request = browser.as_ref().and_then(|b| b.request);
            if let Some(request) = request {
                if !editor.select_entry(i32::from(request.entry)) { return Err(crate::engine::rr_runtime::EMPTY_RECORDING.into()); }
                editor.set_play_target(request.player);
            } else {
                editor.select_kind(current);
            }
            {
                let mut installed = EDITOR.lock().unwrap();
                if !scene::PRACTICE.owns(origin) { return Ok(()); }
                *installed = Some(Editor {origin,clip:editor.with_name(name).with_previous(previous),
                    association,resolved:[None;8],resolve_failed:0,switch:false,then_player:false,fighter_generation:0,source:None,capture_id:Some(id.to_owned()),request});
            }
            PENDING.lock().unwrap().take();
            browser.take();
            drop(browser);
            SELECTION_REVISION.fetch_add(1,Ordering::AcqRel);
            crate::runtime::macros::named_macros::cancel_character_selection();
            REVISION.fetch_add(1, Ordering::Relaxed);
            *HOLD.lock().unwrap() = (0, 0, false);
            FAILED_SELECTION.store(0, Ordering::Relaxed);
            crate::runtime::macros::port::sync::assign(&crate::runtime::compat::common::menu::QUICK_MENU_ACTIVE, false);
            // The opening track is the first explicit selection. The editor stays
            // inert behind the prompt; nothing reloads the CPU unless Switch is chosen.
            gate_selection(None, Some(current));
            if let Some(request) = request {
                crate::runtime::diag_log::diagnostic(format_args!("[ClipEditor] recording id={id} entry={} plays_on={} make={} play={}",
                    request.entry, if request.player { "player" } else { "cpu" },
                    match request.make { crate::model::recording_menu::Make::Macro => "macro", crate::model::recording_menu::Make::Combo => "combo", crate::model::recording_menu::Make::Drill => "drill" },
                    u8::from(request.play)));
            }
        }
        Err(error) => return Err(error),
    }
    crate::runtime::macros::port::sync::assign(&crate::runtime::compat::common::menu::MENU_RECEIVED_INPUT, true);
    Ok(())
}

/// Ask once for one explicit selection when its recorded fighter is not the
/// settled CPU. `action` is the held-back track/capture change, or None for the
/// opening track. Returns true when a prompt now owns the selection. A prompt that
/// cannot open degrades to Keep: the selection proceeds on the current CPU.
fn gate_selection(action: Option<ClipAction>, current: Option<i32>) -> bool {
    let (gate, recorded, unresolved, player, other) = {
        let editor = EDITOR.lock().unwrap();
        let Some(editor) = editor.as_ref() else { return false; };
        let player = editor.plays_on_player() == Some(true);
        if !matches!(editor.context(), crate::engine::macro_ui::clip_panel::ClipContext::Replay { .. }) { return false; }
        let (entry, kind, previous) = match action {
            Some(action) => match editor.peek_selection(action) { Some(candidate) => candidate, None => return false },
            None => { let view = editor.view(); (view.entry, view.fighter_kind, view.previous_selected) }
        };
        let unresolved = matches!(editor.target_for(entry, kind, previous), Ok(None))
            .then(|| editor.raw_for(entry, kind, previous).ok().map(|raw| (entry as usize, raw)))
            .flatten();
        let other = editor.peek_other_kind(action).and_then(|kind| {
            let p1 = Some(rr_host::live_pose(0).fighter_kind).filter(|k| *k >= 0)?;
            (p1 != kind).then(|| FighterSide { role: ViewRole::Player, recorded: kind_label(kind), current: kind_label(p1) })
        });
        (editor.gate_for(entry, kind, previous, current), kind_label(kind), unresolved, player, other)
    };
    // Resolve appearance metadata independently of the user's fighter choice.
    // Keep can then export the original Mii, and an already-matching Mii does not
    // prompt just because this selection lacks a loader acknowledgement.
    if let Some((entry, raw)) = unresolved {
        let revision = SELECTION_REVISION.load(Ordering::Acquire);
        match crate::runtime::roster::character_roster::mii_replay::resolve(raw, revision) {
            Ok(receive) => {
                let taken = EDITOR.lock().unwrap().take();
                if let Some(mut editor) = taken {
                    editor.pause();
                    *RELOAD.lock().unwrap() = Some(Reload { editor, requested:false, ticks:0,
                        revision, selection:Some(ResolveSelection { action, entry }), resolving:Some(receive), resolve_error:None });
                    stop_preview();
                    crate::runtime::macros::port::sync::assign(&crate::runtime::compat::common::menu::QUICK_MENU_ACTIVE, false);
                    crate::runtime::macros::port::sync::assign(&crate::runtime::compat::common::menu::MENU_RECEIVED_INPUT, true);
                    return true;
                }
            }
            Err(error) => {
                if let Some(editor) = EDITOR.lock().unwrap().as_mut() { editor.resolve_failed |= 1 << entry; }
                notify(format!("{error}; inputs can still preview on the current CPU"));
                return false;
            }
        }
    }
    if player || gate != FighterGate::Prompt { return false; }
    let revision = SELECTION_REVISION.load(Ordering::Acquire);
    *PENDING.lock().unwrap() = Some(Pending { revision, action });
    let ask = ClipAsk { plays: FighterSide { role: ViewRole::Cpu, recorded,
        current: current.map_or_else(|| "CPU".to_owned(), kind_label) }, other };
    let opened = crate::runtime::macros::named_macros::open_clip_fighter_prompt(revision, ask);
    if opened {
        // The question owns the pad: a running preview stops and restores, and the
        // editor shows it paused whichever way the question is answered.
        stop_preview();
        if let Some(editor) = EDITOR.lock().unwrap().as_mut() { editor.pause(); }
    } else {
        PENDING.lock().unwrap().take();
    }
    opened
}

fn kind_label(kind: i32) -> String { crate::runtime::macros::named_macros::fighter_label(kind) }

/// The prompt's answer, from the named panel. Roles apply the held-back selection;
/// Cancel drops it (the opening selection's Cancel closes the editor).
/// A selection that moved on since the question was asked is never applied.
pub fn fighter_choice(choice: Option<FighterRoles>) {
    let Some(pending) = PENDING.lock().unwrap().take() else { return; };
    if pending.revision != SELECTION_REVISION.load(Ordering::Acquire) { return; }
    match (choice, pending.action) {
        (None, None) => close_editor(),
        (None, Some(_)) => {}
        (Some(roles), action) => {
            if let Some(action) = action { apply_action(action); }
            if let Some(editor) = EDITOR.lock().unwrap().as_mut() {
                if roles.cpu { editor.switch = true; }
                editor.then_player = roles.player;
            }
        }
    }
    crate::runtime::macros::port::sync::assign(&crate::runtime::compat::common::menu::MENU_RECEIVED_INPUT, true);
}

pub fn browser_queries() -> (bool, bool) {
    BROWSER.lock().unwrap().as_ref().map_or((false, false), |browser|
        (browser.ui.pending(), browser.ui.release_cpu(false)))
}

pub fn browser_visible() -> bool {
    !crate::runtime::macros::named_macros::suspended() && BROWSER.lock().unwrap().is_some()
}

pub fn browser_view() -> Option<View> {
    BROWSER.lock().unwrap().as_ref().and_then(|b| b.ui.view())
}

pub fn browser_input(pad: Pad) {
    let waiting = crate::runtime::ui::facts::fact_waiting_scene();
    let (effect, revision) = {
        let mut browser = BROWSER.lock().unwrap();
        let Some(browser) = browser.as_mut() else { return };
        (browser.ui.on_pad(pad, waiting), browser.revision)
    };
    browser_effect(effect, revision, None);
    crate::runtime::macros::port::sync::assign(&crate::runtime::compat::common::menu::MENU_RECEIVED_INPUT, true);
}

fn browser_effect(effect: BrowserEffect, revision: u64, screen: Option<&mut RecordingScreens>) {
    match effect {
        BrowserEffect::Open(id) => {
            if let Err(error) = open_capture(&id, revision) {
                let listed = BROWSER.lock().unwrap().as_ref().is_none_or(|b| b.request.is_none());
                let recording = BROWSER.lock().unwrap().as_ref().is_some_and(|b| b.revision == revision && b.request.is_some());
                if listed { open_browser(Some(revision)); }
                // A busy/departed practice context may refuse the rescan too.
                // Retire only the old owner, never a newly opened browser.
                close_editor_revision(false, Some(revision));
                if recording { notify_recording(error, screen); } else { notify(error); }
            }
        }
        BrowserEffect::Close => { close_editor_revision(false, Some(revision)); }
        BrowserEffect::Delete(id) => {
            delete_recording(&id);
            let (rows, skipped) = browser_rows();
            let listed = BROWSER.lock().unwrap().as_mut().is_some_and(|b| b.revision == revision && b.ui.relist(rows, skipped));
            if !listed {
                close_editor_revision(false, Some(revision));
            }
        }
        BrowserEffect::TimedOut => {
            let recording = BROWSER.lock().unwrap().as_ref().is_some_and(|b| b.revision == revision && b.request.is_some());
            if close_editor_revision(false, Some(revision)) {
                if recording {
                    RECORDING_TIMED_OUT.store(true, Ordering::Release);
                    notify_recording(CPU_NOT_SETTLED.into(), screen);
                } else {
                    notify(CPU_NOT_SETTLED.into());
                }
            }
        }
        BrowserEffect::Notify(error) => {
            let recording = BROWSER.lock().unwrap().as_ref().is_some_and(|b| b.revision == revision && b.request.is_some());
            if recording { notify_recording(error, screen); } else { notify(error); }
        }
        _ => {}
    }
}

pub(crate) fn capture_ready() -> bool {
    crate::runtime::ui::facts::fact_practice_enabled() && !crate::runtime::macros::named_macros::suspended()
        && crate::runtime::ui::facts::fact_ready_go() && !crate::runtime::macros::save_states::is_loading()
        && !crate::runtime::lobby::training::recording_or_playback() && !crate::engine::rr_host::previewing()
        && !target_trace::busy()
}

/// The existing browser owns this short neutral-input interval. Native controller
/// writes still require practice::owns_cpu_controls at the actual CPU hook.
pub fn quiescing_capture() -> bool {
    // Most command-flag calls have no browser request; avoid native mode reads
    // on that hot path. Release the browser lock before querying other owners.
    let pending = crate::runtime::macros::named_macros::hook_queries().browser_pending;
    pending && !crate::runtime::macros::named_macros::suspended()
        && crate::runtime::scene::current() == Some(crate::model::scene::Scene::Lobby)
}

pub(super) unsafe fn browser_needs_native_update(
    context: Option<crate::engine::lobby::practice_policy::Context>,
    module: &mut BattleObjectModuleAccessor,
    live: &dyn Fn() -> bool,
) -> bool {
    use crate::runtime::lobby::training::practice;
    if !quiescing_capture() || practice::role_in_while(context, module, live) != Some(1) || !live() {
        return false;
    }
    let clean = clean_statuses().contains(&StatusModule::status_kind(module));
    live() && super::named_macros::hook_queries().browser_release && !clean
}

fn service_browser(screen: Option<&mut RecordingScreens>) {
    if !BROWSER.lock().unwrap().as_ref().is_some_and(|b| b.ui.pending()) { return; }
    let eligible = crate::runtime::ui::facts::fact_waiting_scene() && capture_ready();
    let clean = eligible && crate::runtime::ui::facts::fact_cpu_status()
        .is_some_and(|status| clean_statuses().contains(&status));
    let (effect, revision) = {
        let mut browser = BROWSER.lock().unwrap();
        let Some(browser) = browser.as_mut() else { return };
        (browser.ui.tick(eligible, clean), browser.revision)
    };
    browser_effect(effect, revision, screen);
}

/// Worker-only logical draft presence; parking for a reload is not closing.
pub fn editor_open() -> bool {
    let present = EDITOR.lock().unwrap().is_some();
    present || RELOAD.lock().unwrap().is_some()
}

/// The layout thread shows the course HUD only when both clip states are idle.
pub(crate) fn editor_idle_for_hud() -> bool {
    EDITOR.try_lock().is_ok_and(|editor| editor.is_none())
        && RELOAD.try_lock().is_ok_and(|reload| reload.is_none())
}

pub fn panel_visible() -> bool {
    !crate::runtime::macros::named_macros::suspended()
        && (target_trace::visible() || EDITOR.lock().unwrap().is_some())
}

pub(crate) fn trace_session_changed(closing: bool) {
    SELECTION_REVISION.fetch_add(1, Ordering::AcqRel);
    *HOLD.lock().unwrap() = (0, 0, false);
    if closing {
        crate::runtime::features::recorder::swallow_p1(15);
        CLOSE_ARM.store(crate::runtime::compat::common::menu::MENU_CLOSE_WAIT_FRAMES, Ordering::Release);
    }
}

pub fn loading() -> bool { !crate::runtime::macros::named_macros::suspended() && RELOAD.lock().unwrap().is_some() }

/// The editor is parked for its opening selection's recorded Mii read (`gate_selection(None, ..)` from the open): it was
/// never on screen, so the menu that opened it still holds Player 1 (F18).
pub fn opening_parked() -> bool {
    !crate::runtime::macros::named_macros::suspended() && RELOAD.lock().unwrap().as_ref()
        .is_some_and(|reload| reload.resolving.is_some() && reload.selection.is_some_and(|selection| selection.action.is_none()))
}

/// The open editor has a fighter switch wanted, asked or loading: Player 1 stays neutral, but the editor must not hold
/// the gates that load waits on.
pub fn fighter_load() -> bool {
    !crate::runtime::macros::named_macros::suspended() && EDITOR.lock().unwrap().as_ref().is_some_and(|editor| editor.fighter_load())
}

pub fn suspend_waiting() {
    stop_preview();
    // An unfinished editor is value-only continuation. A pending browser open is
    // an operation instead: retire it so return cannot silently load the old ID.
    {
        let mut browser = BROWSER.lock().unwrap();
        if browser.as_ref().is_some_and(|b| b.ui.pending()) { browser.take(); }
    }
    let revision = SELECTION_REVISION.fetch_add(1, Ordering::AcqRel) + 1;
    // The open fighter question was about the old scene's CPU.
    PENDING.lock().unwrap().take();
    if let Some(editor) = EDITOR.lock().unwrap().as_mut() { editor.pause(); editor.then_player = false; }
    if let Some(reload) = RELOAD.lock().unwrap().as_mut() {
        reload.editor.pause();
        reload.editor.then_player = false;
        reload.requested = false;
        reload.ticks = 0;
        reload.revision = revision;
        reload.resolving = None;
        reload.resolve_error = None;
    }
    REVISION.fetch_add(1, Ordering::Relaxed);
    *HOLD.lock().unwrap() = (0, 0, false);
}

pub fn discard_waiting() {
    stop_preview();
    RELOAD.lock().unwrap().take();
    close_editor_inner(false);
}
pub fn loading_view() -> Option<View> {
    RELOAD.lock().unwrap().as_ref().map(|pending| View { title: "Clip Editor".into(), selected: 0,
        labels: vec![if pending.selection.is_some() { "Reading recorded Mii..." } else { "Loading preview fighter..." }.into()],
        footer: if pending.selection.is_some_and(|selection| selection.action.is_some()) {
            "B: cancel selection".into()
        } else { "B: close editor".into() } })
}
pub fn cancel_reload() {
    let pending = RELOAD.lock().unwrap().take();
    // B during a track's metadata read cancels that choice, preserving the crop.
    // Opening-time cancel and an actual fighter load still close the editor.
    if pending.as_ref().is_some_and(|p| p.selection.is_some_and(|s| s.action.is_some())) {
        *EDITOR.lock().unwrap() = pending.map(|p| p.editor);
        SELECTION_REVISION.fetch_add(1, Ordering::AcqRel);
        REVISION.fetch_add(1, Ordering::Relaxed);
        crate::runtime::macros::port::sync::assign(&crate::runtime::compat::common::menu::MENU_RECEIVED_INPUT, true);
        return;
    }
    let was_loading = pending.is_some();
    if was_loading { println!("[ClipPreview] reload_cancel"); }
    close_editor_inner(was_loading);
}

/// Only the value-only editor survives its requested CPU install. Native preview
/// cleanup must finish before handing control to the existing character loader.
static RELOAD_PENDING: AtomicBool = AtomicBool::new(false);
static RELOAD_REQUEST: hos_lock::Mailbox<(Target, u64), 1> = hos_lock::Mailbox::new();
static RELOAD_RESULT: hos_lock::Mailbox<(u64, bool), 1> = hos_lock::Mailbox::new();

fn queue_reload(target: Target, revision: u64) {
    if RELOAD_PENDING.swap(true, Ordering::AcqRel) { return; }
    let posted = RELOAD_REQUEST.post((target, revision));
    debug_assert!(posted, "one outstanding clip character request");
}

/// Game callback: the roster owns native admission and loading.
pub fn service_reload_request() {
    let Ok(context) = crate::runtime::roster::character_roster::try_cpu_request_context() else { return; };
    RELOAD_REQUEST.drain(|(target, revision)| {
        let eligible = revision == selection_revision()
            && crate::runtime::roster::character_roster::cpu_reload_ready_in(&context);
        let accepted = eligible && crate::runtime::roster::character_roster::mii_replay::request_in(&context, target, revision);
        let posted = RELOAD_RESULT.post((revision, accepted));
        debug_assert!(posted, "one outstanding clip character result");
        crate::runtime::ui::worker::wake();
    });
}

fn consume_reload_result() {
    RELOAD_RESULT.drain(|(revision, accepted)| {
        RELOAD_PENDING.store(false, Ordering::Release);
        if let Some(pending) = RELOAD.lock().unwrap().as_mut().filter(|p| p.revision == revision) {
            pending.requested = accepted;
        }
    });
}

pub fn service_reload(screen: Option<&mut RecordingScreens>) {
    consume_reload_result();
    if crate::runtime::macros::named_macros::suspended() { return; }
    if !crate::runtime::ui::facts::fact_scene_enabled() {
        let had_reload=RELOAD.lock().unwrap().take().is_some();
        if had_reload || panel_visible() || browser_visible() {close_editor_inner(had_reload);}
        return;
    }
    service_browser(screen);
    if crate::runtime::macros::lobby::native_ui_busy() { return; }
    let current=crate::runtime::ui::facts::fact_cpu_kind();
    let mut reload=RELOAD.lock().unwrap();
    if let Some(pending)=reload.as_mut() {
        pending.ticks=pending.ticks.saturating_add(1);
        if let Some(selection) = pending.selection {
            // A waiting-scene interruption retires the receiver. Keep the old
            // crop, never apply that old choice or mark its metadata invalid.
            if pending.resolving.is_none() {
                let pending = reload.take().unwrap();
                drop(reload);
                *EDITOR.lock().unwrap() = Some(pending.editor);
                REVISION.fetch_add(1, Ordering::Relaxed);
                notify("Selection changed; choose again".into());
                return;
            }
            let result = match pending.resolving.as_ref().map(|receive| receive.try_recv()) {
                Some(Ok(result)) => Some(result.map_err(|error| error.to_string())),
                Some(Err(std::sync::mpsc::TryRecvError::Empty)) if pending.ticks <= 600 => None,
                _ => Some(Err("Recorded Mii metadata could not be read; reopen this capture".into())),
            };
            if let Some(result) = result {
                let mut pending = reload.take().unwrap();
                drop(reload);
                let retired = result.as_ref().is_err_and(|error| error == "Replay selection retired");
                if let Ok(configuration) = result.as_ref() {
                    pending.editor.resolved[selection.entry] = Some(*configuration);
                } else if !retired {
                    pending.editor.resolve_failed |= 1 << selection.entry;
                }
                *EDITOR.lock().unwrap() = Some(pending.editor);
                REVISION.fetch_add(1, Ordering::Relaxed);
                crate::runtime::macros::port::sync::assign(&crate::runtime::compat::common::menu::MENU_RECEIVED_INPUT, true);
                match result {
                    Ok(_) => if !gate_selection(selection.action, current) {
                        if let Some(action) = selection.action { apply_action(action); }
                    },
                    Err(error) => {
                        if !retired {
                            // Metadata failure disables Switch/export, not the inputs.
                            if let Some(action) = selection.action { apply_action(action); }
                            notify(format!("{error}; inputs can still preview on the current CPU"));
                        } else { notify("Selection changed; choose again".into()); }
                    },
                }
            }
            return;
        }
        let mut failure=pending.resolve_error.take();
        if let Some(receive)=pending.resolving.as_ref() {
            match receive.try_recv() {
                Ok(Ok(configuration))=>{
                    let entry=pending.editor.view().entry as usize;
                    pending.editor.resolved[entry]=Some(configuration);
                    pending.resolving=None;
                }
                Ok(Err(error))=>failure=Some(error.to_string()),
                Err(std::sync::mpsc::TryRecvError::Disconnected)=>failure=Some("Mii resolver unavailable".into()),
                Err(std::sync::mpsc::TryRecvError::Empty)=>{},
            }
        }
        let target=match pending.editor.target() {Ok(target)=>target,Err(error)=>{failure=Some(error);None}};
        if let Some(reason)=target.and_then(|target|crate::runtime::macros::identity::clip_refusal(target,pending.revision)) {
            failure=Some(reason.into());
        }
        let grounded_idle=crate::runtime::ui::facts::fact_cpu_status()==Some(*FIGHTER_STATUS_KIND_WAIT)
            && crate::runtime::ui::facts::fact_cpu_situation()==Some(*SITUATION_KIND_GROUND);
        if failure.is_none() && target.is_some_and(|target|target_ready(target,current))
            && !crate::runtime::roster::character_roster::busy() && crate::runtime::ui::facts::fact_ready_go() && grounded_idle {
            // The requested switch has settled; the editor stops enforcing it.
            let mut pending=reload.take().unwrap();
            pending.editor.switch=false;
            *EDITOR.lock().unwrap()=Some(pending.editor);
            REVISION.fetch_add(1,Ordering::Relaxed);
            crate::runtime::macros::port::sync::assign(&crate::runtime::compat::common::menu::MENU_RECEIVED_INPUT,true);
        } else if failure.is_some() || pending.ticks>600 {
            let mut pending=reload.take().unwrap();
            pending.editor.switch=false;
            let cancelled=SELECTION_REVISION.fetch_add(1,Ordering::AcqRel)+1;
            FAILED_SELECTION.store(cancelled,Ordering::Release);
            *EDITOR.lock().unwrap()=Some(pending.editor);
            notify(failure.unwrap_or_else(||"Exact preview fighter did not load; selection kept".into()));
        } else if target.is_none() && pending.resolving.is_none() {
            {
                let raw=pending.editor.raw();
                let revision=pending.revision;
                drop(reload);
                let result=raw.and_then(|raw|crate::runtime::roster::character_roster::mii_replay::resolve(raw,revision).map_err(|error| error.message().to_owned()));
                if let Some(pending)=RELOAD.lock().unwrap().as_mut().filter(|p|p.revision==revision) {
                    match result {Ok(receive)=>pending.resolving=Some(receive),Err(error)=>{
                        pending.resolve_error=Some(error);
                    }}
                }
            }
        } else if let Some(target)=target.filter(|_|!pending.requested) {
            let revision=pending.revision;
            drop(reload);
            queue_reload(target, revision);
        }
        return;
    }
    drop(reload);
    if crate::engine::rr_host::previewing() || !crate::runtime::macros::named_macros::clip_foreground()
        || !crate::runtime::ui::facts::fact_ready_go() {return;}
    let mut editor=EDITOR.lock().unwrap();
    let Some(active)=editor.as_ref() else {return;};
    // The recorded fighter is requested only for an answered Switch. Keep, a
    // matching fighter, or a Switch that already settled never reload the CPU, so a
    // later manual CPU change is not undone.
    if !active.switch {return;}
    if FAILED_SELECTION.load(Ordering::Acquire)==SELECTION_REVISION.load(Ordering::Acquire) {return;}
    match active.target() {
        Err(error)=>{
            FAILED_SELECTION.store(SELECTION_REVISION.load(Ordering::Acquire),Ordering::Release);
            if let Some(active)=editor.as_mut() {active.switch=false;}
            drop(editor);notify(error);
        },
        Ok(target) if target.is_none_or(|target|!target_ready(target,current))=>{
            let mut pending=editor.take().unwrap();pending.pause();
            *RELOAD.lock().unwrap()=Some(Reload {editor:pending,requested:false,ticks:0,
                revision:SELECTION_REVISION.load(Ordering::Acquire),selection:None,resolving:None,resolve_error:None});
            crate::runtime::macros::port::sync::assign(&crate::runtime::compat::common::menu::QUICK_MENU_ACTIVE,false);
            crate::runtime::macros::port::sync::assign(&crate::runtime::compat::common::menu::MENU_RECEIVED_INPUT,true);
        }
        _=>{if let Some(active)=editor.as_mut() {active.switch=false;}},
    }
}

pub fn clip_view() -> Option<ClipView> {
    EDITOR.lock().unwrap().as_ref().map(|editor|editor.view())
}

/// The fighter a preview plays on: the editor's play target (a ZR tap swaps it; a recording's Plays on seeds it).
pub fn clip_play_role() -> Role {
    EDITOR.lock().unwrap().as_ref().map_or(Role::Cpu, |editor| editor.view().play_role())
}

pub fn clip_fighter_label(view: &ClipView) -> String {
    let fighter = kind_label(view.fighter_kind);
    match EDITOR.lock().unwrap().as_ref().and_then(|editor| editor.request) {
        Some(_) => crate::engine::macro_ui::recordings::editor_label(view.entry, &fighter),
        None => fighter,
    }
}

/// The worker: what the open editor's selected handle shows goes to the fighters (`scrub_track`), and what they did
/// with it comes back for the key line. With no editor nothing is asked, and the block is freed once no body is held.
#[inline(never)]
fn scrub_service() {
    use crate::engine::macro_ui::scrub_track::{Block, SLOT};
    let mut editor = EDITOR.lock().unwrap();
    let Some(editor) = editor.as_mut().filter(|e| scene::PRACTICE.owns(e.origin)) else {
        SLOT.close();
        SLOT.reap();
        return;
    };
    if !SLOT.empty() && SLOT.with(|block| !block.owned_by(editor.origin)) == Some(true) {
        SLOT.withdraw();
    }
    if SLOT.reap() && scene::PRACTICE.owns(editor.origin) {
        let _ = SLOT.publish(Block::new_for(editor.origin));
    }
    scrub_existing(editor);
}

// The synchronous held-play path needs only the block that already owns the hold.
#[inline(never)]
fn scrub_existing(editor: &mut Editor) {
    use crate::engine::macro_ui::scrub_track::SLOT;
    let origin = editor.origin;
    if !scene::PRACTICE.owns(origin) { return; }
    let (shown, ask) = (editor.shown_frame(), editor.scrub().0);
    let observed = SLOT.with(|block| {
        if !block.owned_by(origin) || !scene::PRACTICE.owns(origin) { return None; }
        super::scenario_scan::service(&mut editor.clip, block);
        let (marks, count) = editor.clip.shown_marks(); block.set_marks(&marks, count);
        block.ask_at(shown, ask);
        Some((block.pos(), [block.pose(0).0, block.pose(1).0]))
    }).flatten();
    target_trace::normal_hold();
    let mut changed = editor.note_fighters(
        // The kinds the game has: the roster's own record of Player 1 lags a Mii owner's completion.
        [Some(rr_host::live_pose(0).fighter_kind).filter(|kind| *kind >= 0), facts::fact_cpu_kind()],
        roster_requests::clip_can_settle() && !character_roster::busy() && facts::fact_ready_go(),
    );
    if let Some((pos, poses)) = observed {
        changed |= editor.note_scrub(pos);
        changed |= editor.note_poses(poses);
    }
    if changed {
        crate::runtime::macros::port::sync::assign(&crate::runtime::compat::common::menu::MENU_RECEIVED_INPUT, true);
    }
}

/// X while the fighters are held at a shown frame (tr-primary-2 2026-11-26 12:54:05Z): the hold lets them go first.
/// The editor keeps the play as wanted and shows no frame, so "nobody" is published at once; `service_wanted_play`
/// starts it on the pass that finds the bodies released. `false`: nothing is held and the play starts now.
fn hold_play(action: ClipAction, playback: bool) -> bool {
    use crate::engine::macro_ui::scrub_track::SLOT;
    {
        let mut editor = EDITOR.lock().unwrap();
        let Some(editor) = editor.as_mut() else { return false };
        if editor.view().playing || SLOT.released() { return false; }
        editor.want_play(action, playback);
    }
    crate::runtime::diag_log::diagnostic(format_args!("[Scrub] play wanted: the hold lets the fighters go first"));
    if !target_trace::scrub_priority() {
        if let Some(editor) = EDITOR.lock().unwrap().as_mut() {
            scrub_existing(editor);
        }
    }
    crate::runtime::macros::port::sync::assign(&crate::runtime::compat::common::menu::MENU_RECEIVED_INPUT, true);
    true
}

/// Every worker pass: a wanted play starts once the hold reports the bodies released. The start that follows waits
/// for the released CPU by its state on the game side (`states::preview::take_home`).
fn service_wanted_play() {
    use crate::engine::macro_ui::scrub_track::SLOT;
    let wanted = {
        let mut editor = EDITOR.lock().unwrap();
        let Some(editor) = editor.as_mut() else { return };
        if editor.wanted_play().is_none() || !SLOT.released() { return; }
        SLOT.with(|block| block.await_settle());
        editor.take_wanted_play()
    };
    if let Some((action, playback)) = wanted {
        crate::runtime::diag_log::diagnostic(format_args!("[Scrub] released: the play is asked"));
        apply_action_as(action, playback);
    }
}

/// The question's Player 1 answer waits for the editor and any CPU switch to settle.
fn service_prompt_player() {
    let wanted = {
        let mut editor = EDITOR.lock().unwrap();
        let Some(editor) = editor.as_mut() else { return };
        if !editor.then_player || editor.switch || editor.fighter_load() || character_roster::busy() || !facts::fact_ready_go() { return; }
        editor.then_player = false;
        editor.fighter_generation = roster_requests::clip_generation(true);
        editor.clip.want_recorded_fighter(0)
    };
    if wanted {
        crate::runtime::macros::port::sync::assign(&crate::runtime::compat::common::menu::MENU_RECEIVED_INPUT, true);
        crate::runtime::diag_log::diagnostic(format_args!("[Scrub] prompt: Player 1 is asked for the capture's fighter"));
    }
}

fn service_wanted_fighter() {
    use crate::engine::macro_ui::scrub_track::SLOT;
    // What the roster says of the switch that was asked. Nothing here counts passes.
    let outcome = roster_requests::clip_outcome();
    let (wanted, refused) = {
        let mut editor = EDITOR.lock().unwrap();
        let Some(editor) = editor.as_mut() else {
            if outcome.is_some() { roster_requests::clear_clip(); }
            return;
        };
        let mut refused = false;
        if editor.fighter_loading().is_none() {
            // The load ended on the fighter the game has, or the editor that asked is gone.
            if outcome.is_some() { roster_requests::clear_clip(); }
        } else {
            let told = match outcome {
                Some(roster_requests::ClipOutcome::Refused | roster_requests::ClipOutcome::Dropped) => FighterOutcome::Refused,
                Some(roster_requests::ClipOutcome::Withdrawn) => FighterOutcome::Withdrawn,
                Some(roster_requests::ClipOutcome::Committed) => FighterOutcome::Committed,
                _ => FighterOutcome::Loading,
            };
            if editor.note_fighter_outcome(told) {
                crate::runtime::macros::port::sync::assign(&crate::runtime::compat::common::menu::MENU_RECEIVED_INPUT, true);
            }
            if matches!(told, FighterOutcome::Refused | FighterOutcome::Withdrawn) { roster_requests::clear_clip(); }
            refused = told == FighterOutcome::Refused;
        }
        let wanted = if editor.wanted_fighter().is_some() && SLOT.released() && !roster_requests::copies_loading() {
            editor.take_wanted_fighter().map(|(player,kind)|(player,kind,editor.fighter_generation))
        } else { None };
        (wanted, refused)
    };
    if refused {
        // restriction: clip-fighter-loading
        if outcome == Some(roster_requests::ClipOutcome::Dropped) {
            notify(crate::engine::swap::cycle_members::FIGHTER_STILL_LOADING.into());
        } else {
            notify(FIGHTER_REFUSED.into());
        }
    }
    if let Some((player, kind, generation)) = wanted {
        // restriction: clip-fighter-by-kind
        roster_requests::request_clip_kind(player, kind as u32, generation);
        crate::runtime::diag_log::diagnostic(format_args!(
            "[Scrub] fighter role={} kind={kind}: the roster is asked", if player { "p1" } else { "cpu" }));
    }
}

pub fn worker_preview_notices() {
    if !target_trace::service() { scrub_service(); }
    service_wanted_play();
    service_prompt_player();
    service_wanted_fighter();
    if rr_host::take_generated() {
        let id = EDITOR.lock().unwrap().as_ref().and_then(|editor| editor.source.as_ref().map(|(id, _)| id.clone()));
        if let Some(id) = id {
            let dir = std::path::Path::new(crate::model::storage::ROOT).join(crate::engine::library::MACROS_DIR);
            if let Ok(loaded) = crate::engine::macros::Library::new(dir).load_edited(&id) {
                let mut editor = EDITOR.lock().unwrap();
                if let Some(editor) = editor.as_mut().filter(|editor| editor.source.as_ref().is_some_and(|(source, _)| source == &id)) {
                    if editor.clip.adopt_positions(loaded) {
                        crate::runtime::macros::port::sync::assign(&crate::runtime::compat::common::menu::MENU_RECEIVED_INPUT, true);
                    }
                }
            }
        }
    }
    service_file_name();
    if PENDING.lock().unwrap().is_none() && RELOAD.lock().unwrap().is_none() {
        let play = {
            let mut editor = EDITOR.lock().unwrap();
            editor.as_mut().is_some_and(|editor| {
                if editor.switch { return false; }
                if let Some(request) = editor.request.as_mut().filter(|request| request.play) {
                    request.play = false;
                    true
                } else { false }
            })
        };
        if play { apply_action_as(ClipAction::TogglePlay, true); }
    }
    if let Some(editor) = EDITOR.lock().unwrap().as_mut() {
        let before = editor.view();
        if before.playing {
            let role = before.play_role();
            editor.preview_cursor(rr_host::fed_frames(role));
            let mut spans = [Span::default(); WATCH_SPANS];
            let (run, count) = rr_host::watch_copy(&mut spans);
            if rr_host::fed_run(role).is_some_and(|(current, _)| current == run) {
                editor.watch(&spans[..count]);
            }
            let after = editor.view();
            if before.cursor != after.cursor || before.marks != after.marks
                || before.mark_count != after.mark_count || before.move_text != after.move_text {
                crate::runtime::macros::port::sync::assign(&crate::runtime::compat::common::menu::MENU_RECEIVED_INPUT, true);
            }
            if TAIL.lock().unwrap().over(rr_host::preview_running(), crate::runtime::ui::facts::fact_frame_number()) {
                if rr_host::preview_away() {
                    rr_host::stop_preview();
                } else {
                    editor.preview_progress(u32::MAX);
                    crate::runtime::macros::port::sync::assign(&crate::runtime::compat::common::menu::MENU_RECEIVED_INPUT, true);
                }
            }
        }
    }
}

pub fn preview_failed(message: &str) {
    if let Some(editor) = EDITOR.lock().unwrap().as_mut() { editor.pause(); }
    notify(message.into());
}

pub fn close_editor() {
    // The native character install calls session cleanup. Its parked editor
    // belongs to RELOAD and must survive that cleanup until explicit B cancel.
    close_editor_inner(false);
}

fn close_editor_inner(was_loading: bool) {
    close_editor_revision(was_loading, None);
}

fn stop_preview() {
    crate::engine::rr_host::stop_preview();
}

fn close_editor_revision(was_loading: bool, expected_revision: Option<u64>) -> bool {
    let (was_browsing, was_open) = {
        let mut browser = BROWSER.lock().unwrap();
        if expected_revision.is_some_and(|revision|
            browser.as_ref().is_none_or(|b| b.revision != revision)) { return false; }
        // Publication and close share BROWSER -> EDITOR order. The loader drops
        // BROWSER before touching named UI, whose visibility path reads BROWSER.
        (browser.take().is_some(), EDITOR.lock().unwrap().take().is_some())
    };
    stop_preview();
    PENDING.lock().unwrap().take();
    FILE_NAME.lock().unwrap().take();
    REVISION.fetch_add(1, Ordering::Relaxed);
    *HOLD.lock().unwrap() = (0, 0, false);
    if was_open || was_browsing || was_loading {
        SELECTION_REVISION.fetch_add(1,Ordering::AcqRel);
        crate::runtime::features::recorder::swallow_p1(15);
        CLOSE_ARM.store(crate::runtime::compat::common::menu::MENU_CLOSE_WAIT_FRAMES, Ordering::Release);
        #[cfg(feature = "named-input-trace")]
        {
            CLOSE_TRACE_LEFT.store(CLOSE_TRACE_LIMIT, Ordering::Relaxed);
            let id = CLOSE_TRACE_ID.fetch_add(1, Ordering::Relaxed) + 1;
            println!("[ClipClose] arm id={}", id);
        }
        crate::runtime::macros::port::sync::assign(&crate::runtime::compat::common::menu::MENU_RECEIVED_INPUT, true);
    }
    true
}

/// Poll once per P1 mapping, including outside Training to discard stale ownership.
pub fn owns_close_input(in_training: bool, close_held: bool) -> bool {
    let mut guard = CLOSE_INPUT.lock();
    let frames = CLOSE_ARM.swap(0, Ordering::AcqRel);
    if frames != 0 { guard.arm(frames); }
    guard.poll(in_training, close_held)
}

/// Bounded console evidence of the actual mapper boundary; no persistent writes.
#[cfg(feature = "named-input-trace")]
pub fn trace_close_input(controller: usize, draw: u32, raw_before: bool, raw_after: bool, mapped: u32, owned: bool) {
    if let Ok(left) = CLOSE_TRACE_LEFT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1)) {
        println!("[ClipClose] poll id={} n={} controller={:#x} draw={} raw_before={} raw_after={} mapped={:#x} owned={}",
            CLOSE_TRACE_ID.load(Ordering::Relaxed), CLOSE_TRACE_LIMIT + 1 - left,
            controller, draw, raw_before, raw_after, mapped, owned);
    }
}

pub fn on_pad(pad: Pad) {
    let action = EDITOR.lock().unwrap().as_ref().and_then(|editor| editor.action_for_pad(pad));
    if let Some(action) = action { on_action(action); }
}

pub fn on_action(action: ClipAction) {
    // A track or capture change is an explicit selection: a recorded fighter that is
    // not the settled CPU asks once, and nothing changes until it is answered.
    if matches!(action, ClipAction::PreviousFighter | ClipAction::NextFighter | ClipAction::ToggleCapture) {
        let current = crate::runtime::ui::facts::fact_cpu_kind();
        if gate_selection(Some(action), current) {
            crate::runtime::macros::port::sync::assign(&crate::runtime::compat::common::menu::MENU_RECEIVED_INPUT, true);
            return;
        }
    }
    apply_action(action);
}

fn apply_action(action: ClipAction) { apply_action_as(action, false); }

fn apply_action_as(action: ClipAction, playback: bool) {
    if matches!(action, ClipAction::TogglePlay | ClipAction::Restart)
        && EDITOR.lock().unwrap().as_ref().is_some_and(|editor| editor.switch) {
        notify("Wait for the requested fighter to load".into());
        return;
    }
    if matches!(action, ClipAction::TogglePlay | ClipAction::Restart) && hold_play(action, playback) { return; }
    if matches!(action, ClipAction::PreviousFighter | ClipAction::NextFighter | ClipAction::ToggleCapture) {
        // A previous track's Switch is not authority to swap for a later Keep.
        if let Some(editor) = EDITOR.lock().unwrap().as_mut() { editor.switch = false; }
        FAILED_SELECTION.store(0, Ordering::Relaxed);
        SELECTION_REVISION.fetch_add(1,Ordering::AcqRel);
    }
    // Drop the editor lock before opening the naming panel or notifying the game.
    let (effect, file, source, requested) = {
        let mut editor = EDITOR.lock().unwrap();
        REVISION.fetch_add(1, Ordering::Relaxed);
        let file = editor.as_ref().is_some_and(|editor| !matches!(editor.context(), crate::engine::macro_ui::clip_panel::ClipContext::Replay { .. }));
        let source = editor.as_ref().and_then(|editor| editor.source.clone());
        let requested = editor.as_ref().is_some_and(|editor| editor.request.is_some());
        let effect = editor.as_mut().map(|editor| {
            if let ClipAction::ToggleFighter { player } = action {
                if !editor.fighter_load() { editor.fighter_generation = roster_requests::clip_generation(player); }
            }
            if file || !matches!(action, ClipAction::Confirm) { return editor.on_action(action); }
            let view = editor.view();
            let configuration = editor.target_for(view.entry, editor.crop_kind(), view.previous_selected).ok().flatten().and_then(Target::configuration);
            editor.confirm_macro(|recording| {
                if let Some(configuration) = configuration { recording.set_mii(configuration).map_err(|e| e.to_string())?; }
                else if MiiClass::from_kind(recording.start.fighter_kind as u32).is_some() {
                    // restriction: replay-mii-metadata
                    return Err("Recorded Mii metadata is unavailable; reopen this capture before saving".into());
                }
                recording.playback_target().map(|_| ()).map_err(|e| e.to_string())
            })
        });
        (effect, file, source, requested)
    };
    match effect {
        Some(ClipEffect::Preview(recording)) => match recording.validate() {
            Err(error) => preview_failed(&error.to_string()),
            Ok(()) => {
                TAIL.lock().unwrap().restart();
                if playback {
                    crate::engine::rr_host::request_clip_playback(*recording, clip_play_role());
                } else {
                    crate::engine::rr_host::request_clip_preview(*recording, clip_play_role());
                }
            }
        },
        Some(ClipEffect::PreviewFile { start, end, player }) => {
            if let Some((id, _)) = source {
                TAIL.lock().unwrap().restart();
                let role = if player { crate::engine::library::Role::Player } else { crate::engine::library::Role::Cpu };
                crate::engine::rr_host::request_preview(&id, role, start, end);
            }
        }
        Some(ClipEffect::StopPreview) => stop_preview(),
        Some(ClipEffect::Close) => close_editor(),
        Some(ClipEffect::Export(recording)) => {
            stop_preview();
            *HOLD.lock().unwrap() = (0, 0, false);
            if file || requested {
                name_file(crate::engine::rr_runtime::ClipFile::Macro(recording));
            } else { crate::runtime::macros::named_macros::offer_replay_recording(*recording); }
        }
        Some(ClipEffect::ExportCombo(recording)) => {
            *HOLD.lock().unwrap() = (0, 0, false);
            name_file(crate::engine::rr_runtime::ClipFile::Combo(recording));
        }
        Some(ClipEffect::Error(error)) => {
            stop_preview();
            notify(error);
        }
        _ => {}
    }
    crate::runtime::macros::port::sync::assign(&crate::runtime::compat::common::menu::MENU_RECEIVED_INPUT, true);
}

/// Native physical controls, independent of gameplay remapping. Clock held-repeat
/// from drawing, independently of native playback's input-consumption clock.
///
/// A Pro Controller D-pad rocks into the neighboring direction when held to one
/// side. Left/Right must win that diagonal, or holding Left to move the end
/// reloads the other fighter and the crop never moves.
pub fn on_input(controller: &crate::runtime::macros::port::input::Controller) {
    use crate::runtime::macros::port::input::ControllerStyle;
    // While the menu is open its Pad route owns this same physical press.
    // Otherwise a copied B cancels loading before Pad::Back closes the restored crop.
    if crate::runtime::ui::state::OPEN.load(Ordering::Acquire) { return; }
    // The editor's Fighter Mismatch question owns Player 1's presses (the menu's pop-up route) until it is answered.
    if crate::runtime::macros::named_macros::fighter_prompt_up() { return; }
    if loading() {
        if controller.just_down.b() { cancel_reload(); }
        return;
    }
    {
        let mut editor = EDITOR.lock().unwrap();
        if let Some(editor) = editor.as_mut().filter(|editor| editor.wanted_fighter().is_some() || editor.fighter_loading().is_some()) {
            if controller.just_down.b() {
                if editor.cancel_fighter() { roster_requests::withdraw_clip(); }
                crate::runtime::macros::port::sync::assign(&crate::runtime::compat::common::menu::MENU_RECEIVED_INPUT, true);
            }
            return;
        }
    }
    let p = controller.just_down;
    let b = controller.current_buttons;
    let gcc = controller.style == ControllerStyle::GCController;
    let modifier = if gcc { b.zr() } else { b.zl() || b.zr() };
    if target_trace::visible() {
        let horizontal = track_directions(controller, modifier);
        let direction = direction_action(
            p.dpad_left() || p.l_left() || p.r_left(),
            p.dpad_right() || p.l_right() || p.r_right(),
            p.dpad_up(), p.dpad_down(), horizontal, modifier,
        );
        let (delta, browse) = match direction {
            Some(ClipAction::Nudge(delta)) => (delta, 0),
            Some(ClipAction::PreviousFighter) => (0, -1),
            Some(ClipAction::NextFighter) => (0, 1),
            _ => (0, 0),
        };
        let previous = p.l() || (gcc && p.real_digital_l());
        let next = p.r() || (gcc && p.real_digital_r());
        target_trace::input(target_trace::ReviewInput {
            delta, browse, selected: i32::from(next) - i32::from(previous),
            back: p.b(), play: p.x(), confirm: p.a(), held_a: b.a(), clear: p.y(),
        });
        return;
    }
    let held = controller.current_buttons;
    if TARGET_TAP.lock().unwrap().zr_tap(held)
        && clip_view().is_some_and(|v| v.target.is_some()) {
        on_action(ClipAction::SwapTarget);
        return;
    }
    if modifier && clip_view().is_some_and(|v| v.playing) {
        if let Some(action) = shoulder_action(p.l() || (gcc && p.real_digital_l()), p.r() || (gcc && p.real_digital_r()), modifier) {
            on_action(action);
            *HOLD.lock().unwrap() = (0, 0, false);
            return;
        }
    }
    if clip_view().is_some_and(|v| v.playing) {
        if controller.just_down.x() || controller.just_down.b() { on_action(ClipAction::TogglePlay); }
        *HOLD.lock().unwrap() = (0, 0, false);
        return;
    }
    let horizontal = track_directions(controller, modifier);
    // The opening A belongs to the browser: a fresh Confirm needs a release this
    // owned gate observed. B (above all) and the other controls are unaffected.
    let confirm = EDITOR.lock().unwrap().as_mut()
        .is_some_and(|editor| editor.allows_confirm(b.a(), controller.just_release.a(), p.a()));
    if modifier && p.a() {
        let mut editor = EDITOR.lock().unwrap();
        if let Some(editor) = editor.as_mut().filter(|e| matches!(e.context(), crate::engine::macro_ui::clip_panel::ClipContext::Replay { .. })) {
            if confirm && !editor.frame_stage_blocked() {
                if let Some(([you, other], frame)) = editor.frame_pair() {
                    let capture = if editor.previous_selected() { "previous" } else { editor.capture_id.as_deref().unwrap_or("") };
                    crate::runtime::features::edge_juggle::saved::make_from_frame(
                        crate::runtime::features::edge_juggle::saved::FrameStart {
                            capture, frame, you: [you.x, you.y], you_facing: you.start.facing,
                            other: [other.x, other.y], other_facing: other.start.facing, game: editor.frame_game(),
                        });
                } else {
                    FRAME_NO_SECOND.store(true, Ordering::Release);
                    crate::runtime::ui::worker::wake();
                }
            }
            crate::runtime::macros::port::sync::assign(&crate::runtime::compat::common::menu::MENU_RECEIVED_INPUT, true);
            return;
        }
    }
    let action = if p.b() { Some(ClipAction::Cancel) }
        else if confirm { Some(ClipAction::Confirm) }
        else if p.x() { Some(if modifier { ClipAction::ToggleCapture } else { ClipAction::TogglePlay }) }
        else if p.y() { Some(if modifier { ClipAction::UseLeadIn } else { ClipAction::Snap }) }
        else if p.plus() { Some(ClipAction::StepMark { forward: true }) }
        else if p.minus() { Some(ClipAction::StepMark { forward: false }) }
        else if let Some(action) = shoulder_action(p.l() || (gcc && p.real_digital_l()), p.r() || (gcc && p.real_digital_r()), modifier) { Some(action) }
        else {
            direction_action(
                p.dpad_left() || p.l_left() || p.r_left(),
                p.dpad_right() || p.l_right() || p.r_right(),
                p.dpad_up(),
                p.dpad_down(),
                horizontal,
                modifier,
            )
        };
    if let Some(action) = action { on_action(action); }
}

fn track_directions(controller: &crate::runtime::macros::port::input::Controller, modifier: bool) -> bool {
    let b = controller.current_buttons;
    let left = b.dpad_left() || b.l_left() || b.r_left();
    let right = b.dpad_right() || b.l_right() || b.r_right();
    let direction = i32::from(right) - i32::from(left);
    let mut hold = HOLD.lock().unwrap();
    if hold.0 != direction { hold.1 = 0; }
    hold.0 = direction;
    hold.2 = modifier;
    left || right
}

/// Frames per tick of the current held scrub, or 0 when the end is not being edited.
pub fn scrub_pace() -> i32 {
    let hold = *HOLD.lock().unwrap();
    if hold.0 == 0 { return 0; }
    let editing = clip_view().is_some_and(|view| view.scrubs());
    if !editing { return 0; }
    scrub_repeat_step(hold.1, hold.2)
}

/// Called AFTER info_training draws, solely for held range-edit repeat.
pub fn after_draw() {
    if !crate::runtime::macros::named_macros::clip_foreground()
        || crate::runtime::published::input_owners().contains(crate::model::input_delay::Owners::VANILLA_PAUSE) {
        *HOLD.lock().unwrap() = (0, 0, false);
        return;
    }
    if target_trace::playback_tick() {
        *HOLD.lock().unwrap() = (0, 0, false);
        return;
    }
    let delta = {
        let mut hold = HOLD.lock().unwrap();
        if hold.0 == 0 { None } else {
            hold.1 = hold.1.saturating_add(1);
            let step = scrub_repeat_step(hold.1, hold.2);
            (step != 0).then_some(hold.0 * step)
        }
    };
    if let Some(delta) = delta {
        if target_trace::visible() {
            target_trace::step(delta);
        } else if clip_view().is_some_and(|view| view.scrubs()) {
            on_action(ClipAction::Nudge(delta));
        }
    }
}

/// Both animation reads are granted. A refused read returns 0, which is also a real frame, so one alone is no pose.
fn pose_reads_granted() -> bool {
    game::granted(MOTION_KIND_OFFSET) && game::granted(MOTION_FRAME_OFFSET)
}

/// The fighter's animation and its frame now, or no pose when either read is refused (scrub-moves SM5 B).
unsafe fn sampled_pose(accessor: usize, live: &dyn Fn() -> bool) -> Option<PackedPose> {
    use crate::model::state::read_while_current;
    if !pose_reads_granted() { return Some(PackedPose::NONE); }
    let motion = read_while_current(live, || natives::motion_kind(accessor))?;
    let frame = read_while_current(live, || natives::motion_frame(accessor))?;
    Some(PackedPose::pack(Pose { motion, frame }))
}

/// Native replay observation is allowed in the stock replay scene.
pub(crate) unsafe fn state(module: &mut BattleObjectModuleAccessor) -> ReplayFrame {
    state_if_current(module, &|| true).expect("unconditional replay observation")
}

/// A practice sample ends as soon as its issuing owner or body is retired.
#[inline(never)]
pub(crate) unsafe fn state_if_current(module: &mut BattleObjectModuleAccessor, live: &dyn Fn() -> bool) -> Option<ReplayFrame> {
    use crate::model::state::read_while_current;
    let accessor = module as *mut BattleObjectModuleAccessor as usize;
    Some(ReplayFrame { pose: sampled_pose(accessor, live)?,
        input: InputFrame::default(), start: StartState {
        fighter_kind: read_while_current(live, || app::utility::get_kind(module))?,
        costume: read_while_current(live, || WorkModule::get_int(module, *FIGHTER_INSTANCE_WORK_ID_INT_COLOR))? as u32,
        facing: read_while_current(live, || PostureModule::lr(module))?,
        situation: read_while_current(live, || StatusModule::situation_kind(module))?,
        status: read_while_current(live, || StatusModule::status_kind(module))?,
        speed_x: read_while_current(live, || KineticModule::get_sum_speed_x(module, *KINETIC_ENERGY_RESERVE_ATTRIBUTE_MAIN))?,
        speed_y: read_while_current(live, || KineticModule::get_sum_speed_y(module, *KINETIC_ENERGY_RESERVE_ATTRIBUTE_MAIN))?,
    }, x: read_while_current(live, || PostureModule::pos_x(module))?,
       y: read_while_current(live, || PostureModule::pos_y(module))? })
}

unsafe fn live_sum_speed3f(module: &mut BattleObjectModuleAccessor, reserve: i32) -> [f32; 3] {
    use core::arch::aarch64::{float32x4_t, vgetq_lane_f32};
    // 13.0.5: the exported thunk at0x2043a30 tail-calls KineticModule vtable+0xe0.
    // Native callers0x583c54/0x5c2e24 consume packed v0 lanes (including z), not
    // the s0/s1/s2 homogeneous aggregate declared by skyline-smash's Vector3f.
    // Borrow only its symbol address, then capture the actual packed return.
    // Declare the complete C clobber set and permit the callee's stack/memory use.
    // This avoids an unsupported Rust SIMD-FFI declaration or a dependency edit.
    let packed: float32x4_t;
    core::arch::asm!(
        "blr {getter}",
        getter = in(reg) KineticModule::get_sum_speed3f as *const (),
        inlateout("x0") module as *mut BattleObjectModuleAccessor => _,
        inlateout("w1") reserve => _,
        lateout("v0") packed,
        clobber_abi("C"),
    );
    [vgetq_lane_f32::<0>(packed), vgetq_lane_f32::<1>(packed), vgetq_lane_f32::<2>(packed)]
}

pub(crate) unsafe fn live_state(module: &mut BattleObjectModuleAccessor) -> Option<LiveFrame> {
    let before = state(module);
    let velocity = live_sum_speed3f(module, *KINETIC_ENERGY_RESERVE_ATTRIBUTE_MAIN);
    // Keep the independent scalar agreement check after correcting the return ABI.
    if velocity[0].to_bits() != before.start.speed_x.to_bits()
        || velocity[1].to_bits() != before.start.speed_y.to_bits() {
        #[cfg(feature = "named-input-trace")]
        println!("[LiveCapture] velocity mismatch body={} scalar_bits={:x?} vector_bits={:x?}",
            module.battle_object_id,
            [before.start.speed_x.to_bits(), before.start.speed_y.to_bits()],
            velocity.map(f32::to_bits));
        return None;
    }
    let sample = LiveFrame { pose: before.pose, input: LiveInput::default(), start: before.start,
        x: before.x, y: before.y, position_z: PostureModule::pos_z(module),
        speed_z: velocity[2], body: module.battle_object_id };
    #[cfg(feature = "named-input-trace")]
    if !sample.is_valid() {
        println!("[LiveCapture] invalid state body={} kind={} facing={} position={:?} velocity={:?}",
            sample.body, sample.start.fighter_kind, sample.start.facing,
            [sample.x, sample.y, sample.position_z],
            [sample.start.speed_x, sample.start.speed_y, sample.speed_z]);
    }
    sample.is_valid().then_some(sample)
}

pub unsafe fn before_frame(fighter: &mut Fighter) {
    crate::runtime::macros::live_replay::before_frame(fighter);
    if !in_replay() || !crate::runtime::game::is_ready_go() {
        let mut hook = VAULT_HOOK.lock();
        if hook.recording {
            post_vault(hook.epoch, VaultEvent::End { epoch: hook.epoch, truncated: hook.truncated });
            hook.recording = false;
            hook.pending = [None; 8];
        }
        return;
    }
    let Some(module) = fighter.battle_object.module_accessor.as_mut() else { return };
    if app::utility::get_kind(module) == *FIGHTER_KIND_NANA { return; }
    let entry = WorkModule::get_int(module, *FIGHTER_INSTANCE_WORK_ID_INT_ENTRY_ID);
    if !(0..8).contains(&entry) { return; }
    let mut hook = VAULT_HOOK.lock();
    if !hook.recording {
        hook.epoch += 1;
        hook.recording = true;
        hook.truncated = false;
        hook.counts = [0; 8];
        hook.named = [false; 8];
        hook.pending = [None; 8];
        if !post_vault(hook.epoch, VaultEvent::Begin { epoch: hook.epoch }) { hook.truncated = true; }
    }
    if !hook.truncated { hook.pending[entry as usize] = Some(state(module)); }
}

pub unsafe fn after_frame(fighter: &mut Fighter) {
    crate::runtime::macros::live_replay::after_frame(fighter);
    if !in_replay() || !crate::runtime::game::is_ready_go() { return; }
    let Some(module) = fighter.battle_object.module_accessor.as_mut() else { return };
    if app::utility::get_kind(module) == *FIGHTER_KIND_NANA { return; }
    let entry = WorkModule::get_int(module, *FIGHTER_INSTANCE_WORK_ID_INT_ENTRY_ID);
    if !(0..8).contains(&entry) { return; }
    let mut hook = VAULT_HOOK.lock();
    if !hook.recording || hook.truncated { return; }
    let Some(mut sample) = hook.pending[entry as usize].take() else { return };
    let observed = observed_input(module);
    if hook.counts[entry as usize] >= MAX_FRAMES || observed.is_none() {
        hook.truncated = true;
        post_vault(hook.epoch, VaultEvent::End { epoch: hook.epoch, truncated: true });
        return;
    }
    let (input, quantized) = observed.unwrap().project();
    sample.input = input;
    hook.counts[entry as usize] += 1;
    if !post_vault(hook.epoch, VaultEvent::Sample { epoch: hook.epoch, entry, sample, quantized }) { hook.truncated = true; return; }
    // Once per entry and capture: the identity its specials are named by (`recorded_fighter`).
    if !core::mem::replace(&mut hook.named[entry as usize], true) {
        // SAFETY: `module` is this fighter's live accessor, in the fighter's own frame.
        let fighter = unsafe { crate::runtime::features::move_names::fighter_id(module as *mut smash::app::BattleObjectModuleAccessor as usize, sample.start.fighter_kind) };
        if let Some(fighter) = fighter {
            if !post_vault(hook.epoch, VaultEvent::Fighter { epoch: hook.epoch, entry, fighter }) { hook.truncated = true; }
        }
    }
}

pub(crate) unsafe fn observed_input(module: &mut BattleObjectModuleAccessor) -> Option<LiveInput> {
    let axes = [ControlModule::get_stick_x_no_clamp(module), ControlModule::get_stick_y_no_clamp(module),
        ControlModule::get_sub_stick_x(module), ControlModule::get_sub_stick_y(module)];
    if !axes.iter().all(|x| x.is_finite()) {
        // End at the last valid frame rather than silently compressing the timeline.
        return None;
    }
    Some(LiveInput { buttons: ControlModule::get_button(module) as u32, axes })
}

pub fn clean_statuses() -> [i32; 3] {
    [*FIGHTER_STATUS_KIND_WAIT, *FIGHTER_STATUS_KIND_FALL, *FIGHTER_STATUS_KIND_FALL_AERIAL]
}
