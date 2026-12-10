//! The menu worker: the one thread that owns the menu model. The input hook (game thread) pushes events
//! into a lock-free ring and wakes it; the worker presses the model's buttons, commits on close and
//! publishes each new frame for the layout tick to draw. The model allocates on input events, so that
//! work lives here and never in a hook (R5: hooks allocate nothing).

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use hos_lock::Mutex;

use crate::model::frame::Frame;
use crate::model::menu::grid::ConsoleMode;
use crate::model::notify::DEFAULT_COLOR;
use crate::editors::clip::{clip_frame, stop_hint};
use crate::model::flow::{self, Phase, Seen};
use crate::engine::macro_ui::drill_preview::{DrillPreview, Step};
use crate::model::menu::input::Button;
use crate::model::menu::table::Editor;
use crate::model::menu::{Env, Menu, Screen};
use crate::model::settings::{EggZones, Settings};
use crate::model::trim::Trim;
use crate::model::ui_events::{Event, Packet, Ring};
use crate::model::screens::{fighter_question_frame, frame_of, panel_frame};
use crate::runtime::diag_log::diagnostic;
use crate::runtime::features::{chords, notices, writer};
use crate::runtime::published;
use crate::runtime::macros::{named_macros, replay_capture};
use crate::runtime::ui::{combos, external, layouts, requests};
use crate::model::input_delay::Owners;
use crate::runtime::ui::state::{CLOSE_COUNT, CLOSE_FADES, CLOSE_HELD, CLOSING, EXT_SHOWN, FRAME, FRAME_SEQ, JUMPS, LAYOUT_READY, OPEN, POPUP, PREVIEW_HIDES, PROMPT};
use crate::model::storage::ROOT;
use crate::engine::rr_runtime::{apply_catalog, apply_index, CatalogCache, MenuIndex};
use crate::engine::stages::stage_forms::Selection;

static INPUT: Ring<64> = Ring::new();
/// Whether the menu worker has input waiting.
pub fn input_pending() -> bool { !INPUT.is_empty() }
/// What wakes the menu worker (`wake`, any thread, game hooks included). A `hos_lock::Event`, not `std::thread::park`/`unpark`:
/// std's parker on this target is pthread's, whose `unpark` takes a mutex the parked worker holds around its wait, so a game hook
/// waking the worker could wait for it (the lock-free runtime). Setting the event never waits.
static WAKE: hos_lock::Event = hos_lock::Event::new();
/// Complete polls/openings refused by the bounded ring; never half a physical poll.
pub static DROPPED: AtomicU32 = AtomicU32::new(0);

/// Called by the input hook: no allocation, no lock.
fn push(generation: u32, event: Event) -> bool {
    if !INPUT.push(generation, event) {
        DROPPED.fetch_add(1, Ordering::Relaxed);
        return false;
    }
    true
}

pub fn input_generation() -> u32 { INPUT.generation() }

pub fn push_open(generation: u32) -> bool {
    let Some(origin) = crate::runtime::scene::PRACTICE.current() else { return false; };
    OPEN_REQUEST.store(origin.serial(), Ordering::Release);
    push(generation, Event::Open)
}

/// The menu session ends: the worker drops its model (uncommitted edits go with it).
pub fn push_reset() {
    INPUT.reset();
    wake();
}

// The Recording popup has its own opening chord. The input adapter serializes
// writes, and the menu worker reads the latest pending toggle.
static POPUP_REQUEST: hos_lock::TripleBuffer<Option<(crate::runtime::scene::Session, u32)>> =
    hos_lock::TripleBuffer::new(None);

pub fn push_popup(origin: crate::runtime::scene::Session, generation: u32) {
    if crate::runtime::scene::receipt() == Some(origin) {
        POPUP_REQUEST.write(Some((origin, generation)));
        wake();
    }
}

pub fn push_poll(generation: u32, packet: Packet) -> bool {
    push(generation, Event::Poll(packet))
}

/// A typed view of the menu changed outside the menu (`compat::menu`): the worker writes it back into the settings.
static WRITEBACK: AtomicBool = AtomicBool::new(false);

/// Ask the worker to write the changed typed views back (any thread; no allocation).
pub fn request_writeback() {
    WRITEBACK.store(true, Ordering::Release);
    wake();
}

/// rc.8: the input display bind's presses since the worker last looked (`docs/design/rc8-binds.md`).
static DISPLAY_TOGGLES: AtomicU32 = AtomicU32::new(0);

/// The input display bind passed (P1's poll, a game thread): the worker flips the row. No allocation, no lock.
pub fn request_input_display_toggle() {
    DISPLAY_TOGGLES.fetch_add(1, Ordering::AcqRel);
    wake();
}

/// rc.8: the input display row flips as a menu change would: the live settings take it, it is published and the writer
/// saves it, and a notice says the new state. An even number of presses since the last look leaves the row as it is.
fn toggle_input_display(presses: u32) {
    use crate::model::frame_strip;
    let Some(mut settings) = SETTINGS.lock().clone() else { return };
    let mut on = frame_strip::Settings::from_snapshot(&settings.menu).on;
    if presses % 2 == 1 {
        let (next, now_on) = frame_strip::toggled(settings.menu.get(frame_strip::ROW));
        if settings.menu.set(frame_strip::ROW, &next).is_err() {
            return;
        }
        on = now_on;
        published::publish(&settings.menu, 0, [None; 2]);
        replace_menu_settings(settings);
        writer::request_settings();
    }
    notices::post("Input display", if on { "On" } else { "Off" }, 120, DEFAULT_COLOR);
    #[cfg(feature = "diag")]
    diagnostic(format_args!("[TrainingRooms] input_display bind on={on} presses={presses}"));
}

fn commit_place_first(on: bool) {
    let Some(mut settings) = SETTINGS.lock().clone() else { return };
    if settings.menu.set("recording_place", if on { &[1, 0] } else { &[0, 1] }).is_err() {
        return;
    }
    published::publish(&settings.menu, 0, [None; 2]);
    replace_menu_settings(settings);
    writer::request_settings();
}

/// Wake the menu worker (any thread; never waits, no allocation).
pub fn wake() {
    WAKE.set();
}

/// The settings the menu opens on and commits to: what was loaded at boot, then each commit.
static SETTINGS: Mutex<Option<Settings>> = Mutex::new(None);

/// Keep the boot settings for the writer even when the menu thread does not start.
pub fn remember(settings: Settings) {
    let mut guard = SETTINGS.lock();
    publish_egg_zones(&settings.egg_zones);
    crate::engine::rr_host::adopt_saved_role(&settings);
    *guard = Some(settings);
}

/// The menu commit and bind toggles preserve a zone queued while they were merging settings.
fn replace_menu_settings(mut settings: Settings) {
    let mut guard = SETTINGS.lock();
    if let Some(current) = guard.as_mut() {
        settings.egg_zones = core::mem::take(&mut current.egg_zones);
    }
    *guard = Some(settings);
}

const STAGE_ZONES: usize = crate::model::cpu::tech::stage::STAGE_COUNT as usize;
// Each native stage id resolves one form. Four bytes per id, with a separate presence bit.
static EGG_ZONES: [AtomicU32; STAGE_ZONES] = [const { AtomicU32::new(0) }; STAGE_ZONES];
static EGG_ZONE_PRESENT: [AtomicU64; STAGE_ZONES.div_ceil(64)] =
    [const { AtomicU64::new(0) }; STAGE_ZONES.div_ceil(64)];
// The high word is stage id plus 1, the low word is the four fractions.
static EGG_ZONE_WRITE: AtomicU64 = AtomicU64::new(0);

fn egg_zone_index(stage: i32) -> Option<usize> {
    usize::try_from(stage).ok().filter(|&index| index < STAGE_ZONES)
}

fn publish_egg_zone(stage: usize, zone: Option<[u8; 4]>) {
    let flags = &EGG_ZONE_PRESENT[stage / 64];
    let bit = 1 << (stage % 64);
    if let Some(zone) = zone {
        EGG_ZONES[stage].store(u32::from_le_bytes(zone), Ordering::Release);
        flags.fetch_or(bit, Ordering::Release);
    } else {
        flags.fetch_and(!bit, Ordering::Release);
    }
}

fn publish_egg_zones(zones: &EggZones) {
    for stage in 0..STAGE_ZONES {
        publish_egg_zone(stage, zones.get(stage as u16));
    }
}

/// Read the active stage's override without locks, allocation, or file access.
pub fn egg_zone(stage: i32) -> Option<[u8; 4]> {
    let index = egg_zone_index(stage)?;
    let pending = EGG_ZONE_WRITE.load(Ordering::Acquire);
    if pending >> 32 == index as u64 + 1 {
        return Some((pending as u32).to_le_bytes());
    }
    committed_egg_zone(stage)
}

/// The override the settings hold, without an Apply the worker has not committed yet: the test bridge's `zone.saved`.
fn committed_egg_zone(stage: i32) -> Option<[u8; 4]> {
    let stage = egg_zone_index(stage)?;
    let present = EGG_ZONE_PRESENT[stage / 64].load(Ordering::Acquire) & (1 << (stage % 64)) != 0;
    present.then(|| EGG_ZONES[stage].load(Ordering::Acquire).to_le_bytes())
}

/// Keep the preview open if the worker has not accepted the last apply yet.
/// The game hook hands over only the stage id and the four normalized bytes.
pub fn request_egg_zone(stage: i32, bins: [u8; 4]) -> bool {
    let Some(stage) = egg_zone_index(stage) else { return false };
    let pending = ((stage as u64 + 1) << 32) | u64::from(u32::from_le_bytes(bins));
    if EGG_ZONE_WRITE.compare_exchange(0, pending, Ordering::AcqRel, Ordering::Acquire).is_err() {
        return false;
    }
    wake();
    true
}

fn commit_egg_choice(edit: crate::model::hitbox_choice::CourseEdit, special: Option<crate::model::egg_names::Special>) {
    use crate::model::settings::Snapshot;
    let mut stored = SETTINGS.lock();
    let Some(settings) = stored.as_mut() else { return };
    let mut rules = settings.menu.egg_precision();
    edit.apply(&mut rules);
    let Ok(value) = serde_json::to_value(&rules) else { return };
    if settings.menu.set_kept(Snapshot::EGG_PRECISION_KEY, value).is_ok() {
        let capture = match edit { crate::model::hitbox_choice::CourseEdit::Toggle(c) => special.map(|s| (c.key, s)), _ => None };
        settings.menu.sync_egg_names(&rules, capture);
        crate::runtime::features::hitbox_choice::publish(&settings.menu);
        writer::request_settings();
    }
}

fn flush_egg_zone() {
    let pending = EGG_ZONE_WRITE.load(Ordering::Acquire);
    if pending == 0 {
        return;
    }
    let stage = ((pending >> 32) - 1) as u16;
    let zone = (pending as u32).to_le_bytes();
    let mut guard = SETTINGS.lock();
    let Some(settings) = guard.as_mut() else { return };
    if settings.egg_zones.get(stage) != Some(zone) {
        settings.egg_zones.set(stage, zone);
        publish_egg_zone(usize::from(stage), Some(zone));
        writer::request_settings();
    }
    EGG_ZONE_WRITE.store(0, Ordering::Release);
}

/// The text the writer thread stores. When `mark_intro` is set, the intro flag is recorded first; a `pair` is the waiting
/// room's saved Training partners and behavior (`lobby_persist`), recorded the same way.
pub fn settings_json_for_write(mark_intro: bool, pair: Option<crate::model::lobby_persist::Saved>) -> Option<String> {
    let mut guard = SETTINGS.lock();
    let settings = guard.as_mut()?;
    if mark_intro {
        settings.mark_intro_seen();
    }
    if let Some(saved) = pair {
        settings.set_lobby_practice_panel(saved);
    }
    Some(settings.to_json())
}

pub fn start(settings: Settings) {
    remember(settings);
    let spawned = crate::runtime::threads::spawn(crate::model::thread_stacks::ThreadId::Menu, run);
    if let Err(error) = spawned {
        diagnostic(format_args!("[TrainingRooms] menu worker did not start: {error}"));
    }
}

/// The console's operation mode now (`nn::oe::GetOperationMode`: 0 handheld, 1 console/docked). SPEC-core-03 §2.5:
/// read each time a grid opens; a mode change while a grid is open applies at its next opening.
fn console_mode() -> ConsoleMode {
    // SAFETY: a plain query with no arguments.
    if unsafe { skyline::nn::oe::GetOperationMode() } == 0 {
        ConsoleMode::Handheld
    } else {
        ConsoleMode::Docked
    }
}

/// What the menu needs to know about the install now (SPEC-core-02 `Env`).
fn course_info() -> Option<(crate::model::btt::CourseOptions, crate::model::storage::FixedPath<72>, bool)> {
    crate::runtime::features::hitbox_choice::with_rules(crate::model::practice_games::Game::Btt, |course| {
        let (rules, options) = course?;
        Some((options, crate::model::menu::choice_label(rules), !rules.is_empty()))
    })
}

fn env() -> Env {
    let running = crate::runtime::features::practice::running();
    let revision = crate::runtime::features::btt::course_revision();
    let course = course_info();
    let course_revision = course.map(|_| revision);
    let (course_options, course_label, course_has_choices) = course.unwrap_or_else(|| (Default::default(), crate::model::storage::FixedPath::new(), false));
    Env {
        developer_page: published::developer_page(),
        pilot_present: crate::runtime::ui::state::PILOT_PRESENT.load(Ordering::Acquire),
        fighter_kinds: [
            crate::runtime::roster::roster_requests::player_kind(),
            crate::runtime::ui::facts::fact_cpu_kind().and_then(|kind| u32::try_from(kind).ok()),
        ],
        console: console_mode(),
        shortcuts: chords::shortcuts(),
        replay_capture: writer::replay_capture(),
        combo_target: crate::runtime::features::combo::labels().0,
        combo_draft: crate::runtime::features::combo::labels().1,
        build_tag: crate::model::frame::BUILD_TAG,
        waiting_room: crate::runtime::scene::lobby_active(),
        course_options,
        course_has_choices,
        btt_trace_available: crate::runtime::features::target_trace::available(),
        course_label,
        course_revision,
        btt_projectiles_ready: crate::runtime::features::btt_projectiles::ready(),
        // rc.14: the save's Stage Builder stages are tiles after the catalog on both stage grids.
        custom_stages: crate::runtime::lobby::custom_stages::published()
            .map_or(0, |p| u16::try_from(p.customs.len()).unwrap_or(u16::MAX)),
        running,
        session_status: running.map_or(crate::model::practice_games::SessionStatus::Running, crate::runtime::features::practice::session_status),
        ..Env::default()
    }
}

/// rc.14: the save's Stage Builder stages (`runtime::lobby::custom_stages`). With `reread` (MainThread copied the game's
/// own list anew) the stages deleted in Stage Builder leave the kept orders (current and saved defaults); otherwise (a
/// menu commit) the list taken last is kept. Then the list and the order are published for the hooks. Before the first
/// copy nothing changes.
fn refresh_custom_stages(reread: bool) {
    use crate::editors::stages::{ORDER_KEY, STAGE_ORDER_KEY};
    use crate::engine::stages::custom_stages::{Published, StageOrder};
    use crate::runtime::lobby::custom_stages;
    let customs = if reread {
        let Some(list) = custom_stages::read_list() else { return };
        list
    } else {
        let Some(published) = custom_stages::published() else { return };
        published.customs.clone()
    };
    let Some(settings) = SETTINGS.lock().clone() else { return };
    let mut current = StageOrder::default();
    for defaults in [false, true] {
        let snapshot = if defaults { &settings.defaults } else { &settings.menu };
        let legacy = snapshot.extra().get(ORDER_KEY).and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default();
        let mut order = StageOrder::read(snapshot.extra().get(STAGE_ORDER_KEY), legacy);
        let changed = order.prune(&customs) | order.remember(&customs);
        if changed && snapshot.extra().contains_key(STAGE_ORDER_KEY) {
            // The catalog projection is unchanged by a pruned custom stage; only the order with custom stages is written.
            if let Ok(value) = serde_json::to_value(&order) {
                adopt_typed(defaults, &[], &[(STAGE_ORDER_KEY, value)]);
            }
        }
        if !defaults {
            current = order;
        }
    }
    custom_stages::publish(Published { order: current, customs });
}

/// A Combos row's result (SPEC-input-07 §6): a notice, and the names the open menu shows.
fn combo_note(s: &mut Session, note: &str) {
    // The action note replaces the skipped-file notice (`model::combo_record::apply_combo_action`).
    notices::clear(crate::model::combo_record::ComboNotices::SKIPPED_ID);
    notices::upsert(crate::model::combo_record::ComboNotices::ACTION_ID, "Combos", note, 180, DEFAULT_COLOR);
    let (target, draft) = crate::runtime::features::combo::labels();
    if let Some(m) = s.menu.as_mut() {
        m.set_combo_labels(target, draft);
    }
}

/// What the worker owns: the menu model and which screen has the buttons (`model::flow`).
#[derive(Default)]
struct Session {
    input_generation: u32,
    layer_owner: Option<crate::runtime::scene::Session>,
    menu: Option<Menu>,
    /// Where the menu was when its model was last dropped (every close resets the input generation, which drops the
    /// model): the next opening comes back here. Kept for the rest of the boot, across scenes and Training resets.
    keeper: crate::model::menu::PlaceKeeper,
    /// The open menu already has this catalog generation. A close drops the menu,
    /// so the watch reloads on the next open even when no file was written.
    catalog_watch: crate::model::recording_menu::CatalogWatch,
    index_watch: crate::model::recording_menu::CatalogWatch,
    recording_index: MenuIndex,
    follow_drill: bool,
    /// The preview's button routing and post-play tail while the menu stays hidden.
    drill_preview: DrillPreview,
    /// The previewed take as the strip draws it: timeline, move marks and playhead. `None` when the take could not be read.
    drill_clip: Option<crate::engine::macro_ui::clip_panel::ClipEditor>,
    /// The card's recording catalog, kept across menu opens (menu-speed fix, Switch 2026-11-19): built after boot and
    /// after each TR file change a file per worker pass, so a menu open takes it without reading the card.
    catalog: CatalogCache,
    setups: super::setups::Ui,
    setup_note: Option<String>,
    combos: combos::Ui,
    layouts: layouts::Ui,
    progress: super::progress_chart::Ui,
    frame_question: Option<super::drill_saved::FrameQuestion>,
    stage_context: Option<crate::runtime::lobby::practice_stage_request::MenuContext>,
    /// The stage picked to go to: requested when the menu has closed (`close_session`).
    stage_close: Option<Selection>,
    phase: Phase,
    /// The panel row the menu is on while `phase` is `Panel`.
    panel: Option<Editor>,
    /// Why the last panel refused to open, shown on the row's help line until the next press.
    refusal: Option<&'static str>,
    /// The open roster grid's editor (role, previewed forms), kept across presses.
    roster: Option<crate::editors::roster::RosterEditor>,
    mii: Option<crate::editors::mii::MiiList>,
    opening: u32,
    pending_close: Option<crate::runtime::mii::menu_handoff::CloseIntent>,
    /// The optional test bridge's state provider (off without the bridge).
    bridge: crate::runtime::bridge_state::Provider,
}

impl Session {
    /// The worker has something to poll (the layer changes its panels on the game thread, the keyboard returns there).
    fn recording_version(&self) -> Option<(u64, u64)> {
        self.catalog_watch.generation().zip(self.index_watch.generation())
    }

    fn watching(&self) -> bool {
        if PREVIEW_HIDES.load(Ordering::Acquire) { return true; }
        if self.setups.watching() { return true; }
        if self.menu.as_ref().is_some_and(|menu| menu.env().course_revision != Some(crate::runtime::features::btt::course_revision())) { return true; }
        if self.pending_close.is_some() { return true; }
        if self.progress.pending() { return true; }
        self.phase != Phase::Menu || self.menu.as_ref().is_some_and(|m| matches!(m.screen(), Some(Screen::External(Editor::MiiList(_)))))
    }
}

/// How often the worker looks at a panel the layer may change on its own (a keyboard that returned, a clip's preview).
const POLL: std::time::Duration = std::time::Duration::from_millis(33);
#[cfg(feature = "diag")]
static LAST_DIAG: Mutex<String> = Mutex::new(String::new());

fn run() {
    let mut session = Session::default();
    let mut developer_reload = crate::runtime::developer_reload::Worker::default();
    loop {
        let names_pending = crate::runtime::features::move_names::service();
        // Retire departing layer state before accepting a new scene's panel input.
        session.layer_owner = crate::runtime::scene::PRACTICE.current();
        crate::runtime::macros::port::worker_events();
        // An accepted wizard Apply precedes inputs for the next menu opening.
        flush_egg_zone();
        crate::runtime::features::target_trace::service_egg_edits(commit_egg_choice);
        // Drain the work behind a wake that came before this pass.
        sync_input_generation(&mut session);
        if let Some(menu) = session.menu.as_mut() {
            let revision = crate::runtime::features::btt::course_revision();
            if menu.env().course_revision != Some(revision) {
                if let Some((options, label, has_choices)) = course_info() {
                    menu.bind_course(revision, options, label, has_choices);
                    publish_frame(&session);
                }
            }
        }
        while let Some((generation, event)) = INPUT.pop() {
            sync_input_generation(&mut session);
            if generation == session.input_generation && !crate::runtime::scene::PRACTICE.controller_panel_blocks() {
                handle(event, &mut session);
            }
        }
        if WRITEBACK.swap(false, Ordering::AcqRel) {
            crate::runtime::compat::menu::flush_writeback();
        }
        // rc.14: boot and every scene change read the save's Stage Builder stages again (until a read succeeds).
        if crate::runtime::lobby::custom_stages::refresh_wanted() {
            refresh_custom_stages(true);
        }
        if let (Some((origin, generation)), true) = POPUP_REQUEST.read() {
            sync_input_generation(&mut session);
            if generation == session.input_generation {
                toggle_popup(&mut session, origin, generation);
            }
        }
        let presses = DISPLAY_TOGGLES.swap(0, Ordering::AcqRel);
        if presses != 0 {
            toggle_input_display(presses);
        }
        // The named-macro layer's model is this thread's (design C): its worker tick runs before the panels are looked at.
        crate::runtime::macros::port::worker_tick(session.menu.as_mut().map(|menu| menu.recording_mut()));
        // A recording's opening waits for the CPU to be idle (the waiting room): its screen says so, and why it ended.
        let waiting = replay_capture::recording_waiting();
        let ended = replay_capture::take_recording_timeout();
        if ended && session.menu.as_ref().and_then(|menu| menu.recording().refusal()).is_none() {
            session.refusal = Some(replay_capture::CPU_NOT_SETTLED);
        }
        if session.menu.as_mut().is_some_and(|menu| menu.recording_mut().set_opening(waiting)) || ended {
            publish_frame(&session);
        }
        let shown = OPEN.load(Ordering::Acquire) || POPUP.load(Ordering::Acquire);
        let naming = session.menu.as_ref().is_some_and(|m| m.recording().naming());
        if crate::runtime::features::recording_host::settle_name(shown && naming) || (naming && !shown) {
            if let Some(menu) = session.menu.as_mut() { menu.recording_mut().cancel_name(); }
            if shown { publish_frame(&session); }
        }
        if let Some(id) = crate::engine::rr_host::take_saved_drill() { apply_grade_target(Some(&id), Some(crate::engine::library::DrillKind::Combo)); }
        sync_sequence_drill();
        // The roster's answers to the combo panel's switch at menu close (the game frame ran the request: the lock-free runtime).
        super::combos::service_switch_replies();
        // Menu speed: the card's catalog is built a file per pass, the input drained between files (a menu open never
        // reads the card).
        let version = crate::engine::rr_host::recording_version();
        session.catalog.want(version.0);
        let building = session.catalog.step();
        if session.catalog.take_external_change() {
            crate::engine::rr_host::bump_catalog();
        }
        let read_index = !building && session.catalog.ready(version.0).is_some()
            && session.recording_index.step(std::path::Path::new(ROOT), version);
        if refresh_recording(&mut session) {
            publish_frame(&session);
        }
        if session.follow_drill && session.recording_version() == Some(crate::engine::rr_host::recording_version()) {
            if let Some(menu) = session.menu.as_ref().filter(|menu| !menu.recording().loading()) {
                session.follow_drill = false;
                follow_recording_drill(menu);
            }
        }
        sync_panels(&mut session);
        if session.progress.sync(session.menu.as_ref(), menu_session()) { publish_frame(&session); }
        sync_drill_preview(&mut session);
        let developer_pending = developer_reload.step();
        #[cfg(feature = "diag")]
        crate::runtime::stall_watch::worker_step(0);
        publish_bridge_state(&mut session);
        if building || (read_index && session.recording_index.ready(version).is_some()) {
            WAKE.wait(Some(std::time::Duration::ZERO));
        } else if read_index || session.watching() || developer_pending || names_pending {
            WAKE.wait(Some(POLL));
        } else if let Some(every) = crate::runtime::bridge_state::poll_interval() {
            // The optional test bridge: its lookup (once a second for 30 s) or its snapshots; nothing once it is off.
            WAKE.wait(Some(every));
        } else {
            WAKE.wait(None);
        }
    }
}

/// The `tr.menu/1` snapshot for the optional test bridge (`model::bridge_state`); one relaxed load when it is off.
fn publish_bridge_state(s: &mut Session) {
    use crate::model::menu::grid::{GridKind, RosterUse};
    if !crate::runtime::bridge_state::enabled() {
        return;
    }
    let now = crate::runtime::clock::uptime_ms();
    let Session { bridge, menu, panel, phase, pending_close, frame_question, .. } = s;
    bridge.tick(now, |notice, ack, out| {
        let open = OPEN.load(Ordering::Acquire);
        if open && menu_session().is_none() {
            crate::model::bridge_state::snapshot(&crate::model::bridge_state::View {
                ack, ack_result: crate::runtime::bridge_state::ack_result(), scene: crate::runtime::bridge_state::scene(now),
                ..Default::default()
            }, out);
            return;
        }
        let m = menu.as_ref();
        let recording = m.map(Menu::recording);
        let [recording_popup_role, recording_page_role] =
            recording.map_or(["", ""], |screens| screens.roles().map(|role| role.diag()));
        let row = m.and_then(|m| m.help_row());
        let group = m.and_then(|m| match m.screen() { Some(Screen::Rows { group, .. }) => Some(*group), _ => None });
        let practice_picker = m.and_then(|m| {
            let Some(Screen::Grid { layout, .. }) = m.screen() else { return None };
            let GridKind::Roster(RosterUse::PracticeCpu(game)) = layout.kind else { return None };
            Some((game, m.practice_cpu_popup().map(|_| m.practice_cpu_pick(game))))
        });
        let editor = practice_picker.map(|(game, _)| format!("PracticeCpu({game:?})"))
            .or_else(|| panel.map(|e| format!("{e:?}")));
        let practice_pick = practice_picker.and_then(|(_, pick)| pick);
        let mut editor_sel_key = String::new();
        if let Some(pick) = practice_pick {
            let _ = pick.mode().write(&mut editor_sel_key);
        }
        // The selection inside the screen showing: the Mash out popup's line first, else the screen's own cursor/cell.
        let editor_sel = practice_pick.map(|pick| pick.choice).or_else(|| m.and_then(|m| m.mashout_popup().or(match m.screen() {
            Some(Screen::List { cursor, .. } | Screen::Checklist { cursor, .. } | Screen::Delay { cursor, .. }
                | Screen::SwapGroups { cursor } | Screen::Overrides { cursor, .. } | Screen::Chords { cursor }) => Some(*cursor),
            Some(Screen::Grid { cell, .. }) => Some(*cell),
            _ => None,
        }))).map(|i| i as i64);
        // The zone editor: whether it is up is read before its state (the game thread writes the state first). A state
        // that is being written leaves the snapshot as it was until the next pass.
        let zone_up = crate::runtime::features::egg_zone::wizard_active();
        let Some(zone) = crate::runtime::bridge_state::zone() else { return };
        let zone = crate::model::bridge_state::ZoneEditor::unpack(zone);
        let question = if matches!(*phase, Phase::Panel | Phase::Prompt) && LAYOUT_READY.load(Ordering::Acquire)
            && !PREVIEW_HIDES.load(Ordering::Acquire) {
            frame_question.as_ref().filter(|_| *phase == Phase::Prompt)
                .and_then(super::drill_saved::FrameQuestion::bridge_question).or_else(named_macros::bridge_question)
        } else { None };
        let keyboard = crate::runtime::macros::named_macros::naming_pending();
        let action = crate::runtime::bridge_state::action(row);
        let active = crate::runtime::features::practice::active();
        let list = crate::model::bridge_state::published_list(m, flow::model_takes_presses(open, POPUP.load(Ordering::Acquire), *phase, pending_close.is_some()));
        let first = crate::runtime::published::live().is_some_and(|live| live.recorder.place);
        let popup = m.is_some_and(|m| m.recording().popup_open());
        let role = if crate::engine::rr_host::record_role() == crate::engine::library::Role::Cpu {
            crate::model::record_place::Who::Cpu
        } else {
            crate::model::record_place::Who::P1
        };
        let mut extra = String::new();
        crate::model::record_place::write_shown(&crate::runtime::features::record_place::shown(), first, popup, role, &mut extra);
        crate::runtime::late_hud::write_bridge(&mut extra);
        let (strip_scroll, strip_back_ms) = crate::runtime::bridge_state::strip_scroll(now);
        let view = crate::model::bridge_state::View {
            open: open && m.is_some(),
            page: m.map_or("", |m| m.page().id()),
            depth: m.map_or(0, |m| m.depth()),
            group,
            cursor: m.map_or(0, |m| m.cursor()),
            row: row.map(|r| r.title),
            row_id: row.map_or("", |r| r.id),
            action: &action,
            editor: editor.as_deref(),
            editor_sel,
            editor_sel_key: &editor_sel_key,
            question,
            keyboard,
            game: active.map(|g| g.title()),
            game_running: crate::runtime::features::practice::running().is_some_and(|game| {
                game != crate::model::practice_games::Game::Eggs || !crate::runtime::features::hitbox::eggs_finished()
            }),
            notice: (!notice.0.is_empty()).then_some((notice.0.as_str(), notice.1.as_str())),
            zone, zone_up, zone_saved: zone.and_then(|z| committed_egg_zone(z.stage)),
            ack,
            ack_result: crate::runtime::bridge_state::ack_result(),
            scene: crate::runtime::bridge_state::scene(now),
            recording_popup_open: recording.is_some_and(|screens| screens.popup_open()),
            recording_popup_role,
            recording_page_role,
            recording_capture_role: crate::engine::rr_host::capture_role_key(),
            recording_indicator: crate::runtime::bridge_state::recording_indicator(now),
            playback_indicator: crate::runtime::bridge_state::playback_indicator(now),
            strip_aims: crate::runtime::bridge_state::strip_aims(now),
            strip_scroll,
            strip_back_ms,
            list: &list.id,
            list_count: list.count,
            list_index: list.index,
            list_value: &list.value,
            recording_preview: if PREVIEW_HIDES.load(Ordering::Acquire) { "drill" } else { "" },
            extra: &extra,
            rows_omitted: true,
            ..Default::default()
        };
        crate::model::bridge_state::snapshot(&view, out);
    });
}

fn sync_input_generation(s: &mut Session) {
    let generation = INPUT.generation();
    if generation != s.input_generation {
        s.input_generation = generation;
        end_drill_preview(s, true);
        s.keeper.drop_model(&mut s.menu);
        s.catalog_watch = s.catalog_watch.on_menu_dropped();
        s.index_watch = s.index_watch.on_menu_dropped();
        s.follow_drill = false;
        s.stage_context = None;
        s.stage_close = None;
        // Practice cleanup can suspend a same-lobby draft. The provider and
        // external-name owner distinguish actual retirement on the worker.
        s.setup_note = None;
        s.panel = None;
        s.refusal = None;
        s.roster = None;
        s.mii = None;
        { s.pending_close = None; }
        if s.phase == Phase::Prompt {
            // The next `sync_panels` draws a question that is still up again, on a new model.
            hide_prompt();
        }
        POPUP.store(false, Ordering::Release);
        // The clip editor outlives the menu (the hand-over's own close lands here) and keeps drawing; `sync_panels`
        // hides it when the layer closes it.
        s.phase = flow::after_session_reset(s.phase);
        publish_jumps(s);
        diagnostic(format_args!("[Ui] menu session cleared"));
    }
}

// Only the game may issue a session. Worker events retain the receipt of the
// opening that produced them, including delayed closes and roster replies.
static OPEN_REQUEST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static OPENED_IN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub(crate) fn menu_session() -> Option<crate::runtime::scene::Session> {
    let stamp = OPENED_IN.load(Ordering::Acquire);
    crate::runtime::scene::PRACTICE.current().filter(|s| s.serial() == stamp)
}

/// Resolve the Recording question before publishing the first frame or draining the next poll.
fn restore_open_question(s: &mut Session) {
    if s.phase != Phase::Clip && LAYOUT_READY.load(Ordering::Acquire) {
        let recording = named_macros::recording_fighter_question_up();
        if recording || (s.phase == Phase::Prompt && !named_macros::fighter_prompt_up()) {
            // OPEN already holds the pad, including when a standalone question raced the chord.
            PROMPT.store(false, Ordering::Release);
            s.phase = if recording { Phase::Panel } else { Phase::Menu };
        }
    }
}

fn handle(event: Event, s: &mut Session) {
    if event == Event::Open {
        OPENED_IN.store(OPEN_REQUEST.load(Ordering::Acquire), Ordering::Release);
        end_drill_preview(s, true);
        crate::engine::rr_host::arm_drill_record(false);
        s.stage_context = crate::runtime::lobby::practice_stage_request::menu_context();
        s.stage_close = None;
        let settings = SETTINGS.lock().clone().unwrap_or_else(Settings::factory);
        s.keeper.open(&mut s.menu, settings, env());
        s.panel = None;
        s.refusal = None;
        s.roster = None;
        s.mii = None;
        { s.pending_close = None; }
        if s.phase == Phase::Panel {
            s.phase = Phase::Menu;
        }
        CLOSING.store(false, Ordering::Release);
        crate::runtime::features::btt_camera::interrupt_placement();
        crate::runtime::features::btt::menu_opened();
        crate::runtime::features::tech::menu_opened();
        crate::runtime::features::edge_juggle::menu_opened();
        crate::runtime::features::egg_zone::menu_opened();
        crate::runtime::ui::menu_app::note_open();
        { s.opening = crate::runtime::ui::menu_app::sequence(); }
        // The kept catalog before the first frame (menu speed): no card read, so the opening is drawn at once.
        refresh_recording(s);
        // Then the folders are listed in the worker's passes, to see files copied onto the card outside TR.
        s.catalog.check();
        restore_open_question(s);
        publish_frame(s);
        publish_jumps(s);
        if crate::runtime::export::wanted() {
            if let Some(m) = s.menu.as_ref() {
                diagnostic(format_args!("[Ui] menu opened page={} cursor={} depth={} screen={:?}", m.page().id(), m.cursor(), m.depth(), m.screen()));
            }
        } else {
            diagnostic(format_args!("[Ui] menu opened"));
        }
        return;
    }
    let Event::Poll(packet) = event else { return };
    let Some(menu) = s.menu.as_mut() else { return };
    let buttons = packet.presses(menu);
    for button in buttons {
        if INPUT.generation() != s.input_generation { break; }
        let answering = matches!(s.phase, Phase::Panel | Phase::Prompt)
            && matches!(button, Button::A | Button::B) && named_macros::fighter_prompt_up();
        press(button, s);
        // An answer hands the pad back on the next physical poll.
        if answering && !named_macros::fighter_prompt_up() { break; }
    }
    if let Some(menu) = s.menu.as_ref() {
        save_roles(menu);
        publish_popup(menu.recording().popup_open());
    }
    // Release-only packets also advance capture and update its hint/preview.
    if OPEN.load(Ordering::Acquire) {
        sync_panels(s);
    } else if POPUP.load(Ordering::Acquire) {
        publish_frame(s);
    }
    publish_jumps(s);
}

/// RecordingPopup toggles the pop-up without setting `OPEN`. A closed menu stays closed.
fn toggle_popup(s: &mut Session, origin: crate::runtime::scene::Session, generation: u32) {
    if !crate::runtime::scene::PRACTICE.owns(origin) { return; }
    if s.menu.is_none() {
        let settings = SETTINGS.lock().clone().unwrap_or_else(Settings::factory);
        s.keeper.open(&mut s.menu, settings, env());
    }
    refresh_recording(s);
    let version = s.recording_version();
    if !crate::runtime::scene::PRACTICE.owns(origin) || INPUT.generation() != generation { return; }
    OPENED_IN.store(origin.serial(), Ordering::Release);
    if let Some(menu) = s.menu.as_mut() {
        if !menu.recording().popup_open() { crate::engine::rr_host::arm_drill_record(false); }
        menu.on_request(crate::model::chords::Request::RecordingPopup);
        publish_popup(menu.recording().popup_open());
        post_recording_effect(menu, version);
    }
    publish_frame(s);
    publish_jumps(s);
}

fn save_roles(menu: &Menu) {
    if SETTINGS.lock().as_mut().is_some_and(|live| menu.save_roles(live)) {
        writer::request_settings();
    }
}

/// Publish the pop-up's state. A close starts the close window before `POPUP` falls (`flow::popup_closed`), so
/// `sync_popup_owner` keeps the owner bit through it (CODE-FINDINGS #23).
fn publish_popup(now: bool) {
    publish_surface(menu_session(), || {
        if flow::popup_closed(OPEN.load(Ordering::Acquire), POPUP.load(Ordering::Acquire), now) {
            start_close_window(false);
        }
        POPUP.store(now, Ordering::Release);
        sync_popup_owner();
    });
}

/// OPENED_IN belongs to the single worker, not the next Open still waiting in the ring.
/// Layer frames instead use the receipt captured before draining the layer's end events.
fn publish_surface(origin: Option<crate::runtime::scene::Session>, write: impl FnOnce()) -> bool {
    origin.is_some_and(|owner| crate::runtime::scene::PRACTICE.publish_for(owner, write, || {
        POPUP.store(false, Ordering::Release);
        EXT_SHOWN.store(false, Ordering::Release);
        PROMPT.store(false, Ordering::Release);
        CLOSING.store(false, Ordering::Release);
        crate::runtime::published::INPUT_OWNERS.fetch_and(!Owners::MENU.bits(), Ordering::AcqRel);
    }))
}

fn sync_popup_owner() {
    let popup = POPUP.load(Ordering::Acquire);
    let open = OPEN.load(Ordering::Acquire);
    if popup && !open {
        crate::runtime::published::INPUT_OWNERS.fetch_or(Owners::MENU.bits(), Ordering::AcqRel);
    } else if !flow::menu_owns_input(open, popup, CLOSING.load(Ordering::Acquire), PROMPT.load(Ordering::Acquire)) {
        crate::runtime::published::INPUT_OWNERS.fetch_and(!Owners::MENU.bits(), Ordering::AcqRel);
    }
}

/// The close window of the menu (`fades`) or the pop-up (SPEC-core-03 §2.3): the owner bit stays until the layout tick ends
/// it (`flow::close_done`). The input hook drops from `CLOSE_HELD` every button a poll shows released.
fn start_close_window(fades: bool) {
    CLOSE_HELD.store(flow::CLOSE_HELD_START, Ordering::Release);
    CLOSE_COUNT.store(0, Ordering::Release);
    CLOSE_FADES.store(fades, Ordering::Release);
    CLOSING.store(true, Ordering::Release);
}

/// Tell the input hook whether ZL + Up / Down are jumps on what shows now (`Menu::takes_jumps`): only the menu's own
/// pages and popup lists take them, never a layer panel or the clip editor (review MN-1).
fn publish_jumps(s: &Session) {
    let jumps = POPUP.load(Ordering::Acquire) || (s.phase == Phase::Menu && s.menu.as_ref().is_none_or(Menu::takes_jumps));
    JUMPS.store(jumps, Ordering::Release);
}

fn press(button: Button, s: &mut Session) {
    #[cfg(feature = "diag")]
    crate::runtime::stall_watch::worker_step(1);
    let popup = POPUP.load(Ordering::Acquire);
    let open = OPEN.load(Ordering::Acquire);
    if s.phase == Phase::Prompt && !open {
        if s.frame_question.as_ref().is_some_and(|question| question.asked()) {
            if s.frame_question.as_mut().is_some_and(|question| !question.press(button)) {
                if let Some(question) = s.frame_question.take() { question.close(); }
            }
            sync_panels(s);
            return;
        }
        // The fighter question owns Player 1 until it is answered (A), cancelled (B) or retired.
        external::press_panel(button);
        sync_panels(s);
        return;
    }
    if PREVIEW_HIDES.load(Ordering::Acquire) {
        // F10: the hidden menu takes nothing but the preview's stop (X or B), as the Crop editor does. The page comes
        // back from `sync_drill_preview` once the player has dropped the rest of the take, not here.
        if s.drill_preview.press(button) == Step::Stop {
            crate::engine::rr_host::stop_preview();
        }
        return;
    }
    if s.menu.is_none() || s.phase == Phase::Clip || (!open && !popup) {
        return;
    }
    refresh_recording(s);
    let version = s.recording_version();
    if popup && !open {
        let mut place_first = None;
        if let Some(menu) = s.menu.as_mut() {
            menu.set_console(console_mode());
            let handled = menu.press_outcome(button);
            place_first = menu.take_place_first();
            crate::runtime::bridge_state::note_ack(handled);
            post_recording_effect(menu, version);
        }
        if let Some(on) = place_first {
            commit_place_first(on);
        }
        return;
    }
    if s.pending_close.is_some() { return; }
    let mut handled = true;
    s.refusal = None;
    s.setup_note = None;
    let mut editor_request = None;
    let panel = s.phase == Phase::Panel;
    let closed = {
        let Some(m) = s.menu.as_mut() else { return };
        m.set_console(console_mode());
        if panel {
            // The layer's panel owns the buttons; the menu stays on its row until the panel closes.
            if s.panel.is_some_and(is_setup) {
                s.setups.press(button);
            } else if s.panel.is_some_and(combos::is_combo) {
                s.combos.press(button);
            } else if s.panel.is_some_and(layouts::is_layouts) {
                s.layouts.press(button);
            } else {
                external::press_panel(button);
            }
        } else if matches!(m.screen(), Some(Screen::External(Editor::EggProgress))) && button != Button::B {
            s.progress.history_button(button);
        } else if matches!(m.screen(), Some(Screen::External(Editor::MiiList(_)))) && button != Button::B {
            if let Some(list) = s.mii.as_mut() {
                if button == Button::A {
                    editor_request = list.editor_request();
                }
                if editor_request.is_some() {
                    // Add New leaves the list and closes the menu; its native
                    // request is posted with the captured epoch before OPEN falls.
                    m.press(Button::B);
                    m.press(Button::B);
                } else {
                    list.press(button, m);
                }
            }
        } else {
            handled = m.press_outcome(button);
            let _ = m.take_place_first();
            if let Some((tile, button)) = m.take_roster_press() {
                roster_press(m, &mut s.roster, tile, button, mii_tiles(&s.mii));
            }
            // Eden reads where each press left the cursor (the section jump, the remembered place).
            if crate::runtime::export::wanted() {
                diagnostic(format_args!("[Ui] press {button:?} page={} cursor={} depth={} screen={:?} row={:?} recording={}",
                    m.page().id(),
                    m.cursor(),
                    m.depth(),
                    m.screen(),
                    m.help_row().map(|r| r.title),
                    m.recording().focused_file_title().unwrap_or_default()
                ));
            }
            // Shipped builds write it too: a page reset is the player's explicit, confirmed choice.
            if let Some((page, changed)) = m.take_page_reset() {
                diagnostic(format_args!("[TrainingRooms] page reset page={} rows={} changed={}", page.id(), changed.len(), changed.join(",")));
            }
            if let Some(item) = m.take_give_item() {
                requests::give_item(item);
            }
            // rc.15 practice menu: Stop ends the running game now; the menu stays open.
            if m.take_stop() {
                requests::practice::post_stop();
            }
            if let Some((tile, button)) = m.take_stage_press() {
                s.stage_close = stage_press(m, tile, button);
                // A stage to go to closes the menu; the request is made when it has closed (`close_session`).
                for _ in 0..8 {
                    if s.stage_close.is_none() || m.is_closed() { break; }
                    m.press(Button::B);
                }
            }
            crate::editors::roster::retain(&mut s.roster, m);
        }
        m.is_closed()
    };
    crate::runtime::bridge_state::note_ack(handled);
    // Cancellation/close invalidates every remaining poll (and the rest of this
    // poll), before it can publish an old editor's effect into a later opening.
    if INPUT.generation() != s.input_generation { return; }
    if let Some(menu) = s.menu.as_mut() {
        #[cfg(feature = "diag")]
        crate::runtime::stall_watch::worker_step(2);
        post_recording_effect(menu, version);
        #[cfg(feature = "diag")]
        crate::runtime::stall_watch::worker_step(3);
        apply_shortcuts(menu);
    }
    if closed {
        begin_close(s,
            editor_request,
        );
    } else {
        sync_panels(s);
    }
}

/// Only a press made against the current catalog and index can post work.
fn post_recording_effect(menu: &mut Menu, observed: Option<(u64, u64)>) {
    use crate::model::recording_menu::Effect;
    use crate::engine::rr_host;

    let Some(origin) = rr_host::Work::current().filter(|w| Some(w.session) == menu_session()) else { return };
    let screens = menu.recording_mut();
    let selection = screens.selection();
    rr_host::publish_menu_role(selection.record_role);
    let Some((effect, changed, version)) = rr_host::take_menu_effect(std::path::Path::new(ROOT), screens, observed) else { return };
    if changed && !matches!(effect, Effect::DeleteSave { .. } | Effect::DeleteFile { .. }) {
        let kind = recording_drill_kind(menu, selection.drill.as_deref());
        if !rr_host::publish_selection_at(std::path::Path::new(ROOT), &selection, kind, Some(version)) {
            menu.recording_mut().set_loading();
            return;
        }
        follow_recording_drill(menu);
    }
    if !origin.live() || version != rr_host::recording_version() {
        return;
    }
    if effect == Effect::RecordDrill {
        let chord = crate::model::menu::chord::Chord::from_row(menu.settings().menu.get("input_record").unwrap_or(&[]));
        notices::post_body("Record drill", crate::model::notify::Body::copied(&format!("{chord}: start; again: stop and save")), 240, DEFAULT_COLOR);
    }
    match effect {
        Effect::ListRecordings => menu.recording_mut().set_recordings(crate::runtime::macros::replay_capture::recordings()),
        Effect::CancelRecording => crate::runtime::macros::replay_capture::cancel_recording(),
        Effect::OpenRecording { id, entry, player, make, play } => {
            crate::runtime::macros::replay_capture::open_recording(&id, crate::engine::macro_ui::recordings::OpenRequest { entry, player, make, play }, Some(menu.recording_mut()));
        }
        Effect::OpenCrop { source, combo, player } => {
            crate::runtime::macros::replay_capture::open_file_editor(&source, combo, player);
        }
        Effect::PreviewDrill { source, frames, trim } => start_drill_preview(&source, frames, trim),
        // A capture: deleted here, then listed again from storage, so the page shows what is really left.
        Effect::DeleteFile { kind: crate::model::recording_menu::FileKind::Capture, id } => {
            crate::runtime::macros::replay_capture::delete_recording(&id);
            menu.recording_mut().set_recordings(crate::runtime::macros::replay_capture::recordings());
        }
        effect => rr_host::post_work_effect(origin, effect, version),
    }
}

/// F10: X on a drill row. The take plays once on Player 1 through the Recording player, behind the gate the Crop
/// preview uses. The menu stays open and keeps Player 1's pad; it is not drawn until the preview ends.
fn start_drill_preview(source: &str, frames: u32, trim: Trim) {
    if !crate::runtime::macros::replay_capture::capture_ready()
        || !crate::engine::rr_host::request_drill_preview(source, frames, trim) {
        return;
    }
    *DRILL_TAKE.lock() = Some(source.to_owned());
    PREVIEW_HIDES.store(true, Ordering::Release);
}

/// The take a drill preview just started on, until the next pass builds its strip.
static DRILL_TAKE: Mutex<Option<String>> = Mutex::new(None);

/// The strip of a drill's take: the whole take, playing, with its move marks. Read-only: nothing here crops or saves.
fn drill_clip(source: &str) -> Option<crate::engine::macro_ui::clip_panel::ClipEditor> {
    use crate::engine::macro_ui::clip_panel::{ClipAction, ClipEditor};
    let library = crate::engine::macros::Library::new(std::path::Path::new(ROOT).join(crate::engine::library::MACROS_DIR));
    let mut clip = ClipEditor::macro_file(library.load_edited(source).ok()?, true).ok()?;
    clip.on_action(ClipAction::TogglePlay);
    Some(clip)
}

/// One pass of the strip: the playhead follows the frames Player 1 took, and the watch adds the moves it saw.
fn step_drill_clip(s: &mut Session) {
    use crate::engine::library::Role;
    use crate::engine::macro_ui::clip_marks::{Span, WATCH_SPANS};
    use crate::engine::rr_host;
    if let Some(source) = DRILL_TAKE.lock().take() {
        s.drill_clip = drill_clip(&source);
    }
    let Some(editor) = s.drill_clip.as_mut() else { return };
    editor.preview_cursor(rr_host::fed_frames(Role::Player));
    let mut spans = [Span::default(); WATCH_SPANS];
    let (run, count) = rr_host::watch_copy(&mut spans);
    if rr_host::fed_run(Role::Player).is_some_and(|(current, _)| current == run) {
        editor.watch(&spans[..count]);
    }
    s.bridge.set_drill(menu_session(), Some(crate::engine::macro_ui::clip_marks::bridge_clip(&editor.view(), Some("drill"), rr_host::preview_running())));
    publish_frame(s);
}

/// Every worker pass while a drill preview hides the menu: the page returns once the take and its tail are over, on
/// the pass after an X or B stop has taken effect, or at once (and the player stops) when neither menu nor pop-up is open.
fn sync_drill_preview(s: &mut Session) {
    if !PREVIEW_HIDES.load(Ordering::Acquire) {
        return;
    }
    let gone = !(OPEN.load(Ordering::Acquire) || POPUP.load(Ordering::Acquire));
    step_drill_clip(s);
    let frame = crate::runtime::ui::facts::fact_frame_number();
    if gone || s.drill_preview.pass(crate::engine::rr_host::preview_running(), frame) == Step::Done {
        end_drill_preview(s, gone);
    }
}

/// Show the page again; `stop` also drops the rest of the take (a closed menu or a session reset, where no page is shown behind it).
fn end_drill_preview(s: &mut Session, stop: bool) {
    if !PREVIEW_HIDES.swap(false, Ordering::AcqRel) {
        return;
    }
    s.drill_preview = DrillPreview::new();
    s.drill_clip = None;
    s.bridge.set_drill(None, None);
    DRILL_TAKE.lock().take();
    crate::runtime::ui::state::PREVIEW_STRIP.store(false, Ordering::Release);
    if stop {
        crate::engine::rr_host::stop_preview();
    }
    publish_frame(s);
}

fn recording_drill_kind(menu: &Menu, drill: Option<&str>) -> Option<crate::engine::library::DrillKind> {
    use crate::engine::library::DrillKind;
    let id = drill?;
    let catalog = menu.recording().catalog();
    if catalog.combos.iter().any(|file| file.id == id) {
        Some(DrillKind::Combo)
    } else if catalog.sequences.iter().any(|file| file.id == id) {
        Some(DrillKind::Sequence)
    } else {
        None
    }
}

fn follow_recording_drill(menu: &Menu) {
    let drill = menu.recording().selection().drill;
    crate::engine::rr_host::note_drill(drill.clone());
    apply_grade_target(drill.as_deref(), recording_drill_kind(menu, drill.as_deref()));
}

/// What the frame hook drills: the kind and id, and for a sequence the plan it was given (to see a change on the card).
struct Applied {
    kind: crate::engine::library::DrillKind,
    id: String,
    plan: Option<crate::engine::rr_host::SequencePlan>,
    /// The catalog generation the plan was read at, and the plan's generation on the frame hook.
    catalog: u64,
    generation: u32,
}

static APPLIED: Mutex<Option<Applied>> = Mutex::new(None);

/// The one drill becomes what the frame hook grades: a combo drill its combo, a sequence drill its plan. Either
/// replaces the other. The same drill is not applied twice, and a file that is not readable yet is retried on the next
/// post.
fn apply_grade_target(drill: Option<&str>, kind: Option<crate::engine::library::DrillKind>) {
    use crate::engine::rr_host::{follow_drill, DrillFollow};
    use crate::runtime::features::combo;

    let root = std::path::Path::new(ROOT);
    let mut applied = APPLIED.lock();
    let now = applied.as_ref().map(|a| (a.kind, a.id.as_str()));
    match follow_drill(now, kind, drill) {
        DrillFollow::Same => {}
        DrillFollow::Clear => {
            *applied = None;
            combo::stage_sequence(None);
            combo::stage_target(None);
        }
        DrillFollow::Combo(id) => {
            let Ok(record) = crate::model::combo_record::ComboLibrary::new(root.join("combos")).load(id) else {
                return;
            };
            combo::stage_sequence(None);
            combo::stage_target(Some((record.combo, record.name.as_str(), record.fighter)));
            *applied = Some(Applied {
                kind: crate::engine::library::DrillKind::Combo,
                id: id.to_owned(),
                plan: None,
                catalog: 0,
                generation: 0,
            });
        }
        DrillFollow::Sequence(id) => {
            let catalog = crate::engine::rr_host::catalog_generation();
            let Some(plan) = crate::engine::rr_host::sequence_plan(root, id) else {
                return;
            };
            let generation = combo::stage_sequence(Some((&plan, false)));
            *applied = Some(Applied {
                kind: crate::engine::library::DrillKind::Sequence,
                id: id.to_owned(),
                plan: Some(plan),
                catalog,
                generation,
            });
        }
    }
}

/// Every worker pass: a drilled sequence's streak and best go to its file, and a change on the card (a renamed,
/// deleted or reordered combo, Edit combos) reaches the frame hook. A rename or the saved streak keeps the run going.
fn sync_sequence_drill() {
    use crate::runtime::features::combo;

    let root = std::path::Path::new(ROOT);
    // The plans the game replaced come back here to be dropped (the game never frees one).
    combo::reap_plans();
    let mut applied = APPLIED.lock();
    let Some(drill) = applied.as_mut().filter(|a| a.plan.is_some()) else {
        let _ = combo::take_progress();
        return;
    };
    if let Some(progress) = combo::take_progress().filter(|p| p.generation == drill.generation) {
        let saved = crate::engine::rr_host::save_sequence_progress(root, &drill.id, progress.streak, progress.best);
        combo::tr_seq_saved_v1(u32::from(saved), progress.streak, progress.best, 0);
    }
    let catalog = crate::engine::rr_host::catalog_generation();
    if catalog == drill.catalog {
        return;
    }
    drill.catalog = catalog;
    let Some(plan) = crate::engine::rr_host::sequence_plan(root, &drill.id) else {
        return;
    };
    let same = drill.plan.as_ref().is_some_and(|old| old.same_steps(&plan));
    if drill.plan.as_ref() != Some(&plan) {
        drill.generation = combo::stage_sequence(Some((&plan, same)));
        drill.plan = Some(plan);
    }
}

/// Adopt the current file catalog and current index independently, without card I/O.
fn refresh_recording(s: &mut Session) -> bool {
    let version = crate::engine::rr_host::recording_version();
    let Some(menu) = s.menu.as_mut() else { return false };
    let mut changed = false;
    if let (Some(catalog), Some(index)) = (s.catalog.ready(version.0), s.recording_index.ready(version)) {
        let previous = s.catalog_watch.generation().zip(s.index_watch.generation());
        let (catalog_watch, files_due) = s.catalog_watch.take_load(version.0);
        let (index_watch, index_due) = s.index_watch.take_load(version.1);
        s.catalog_watch = catalog_watch;
        s.index_watch = index_watch;
        let screens = menu.recording_mut();
        if previous.is_some_and(|previous| previous != version) {
            screens.set_loading(); // Retire name/picker targets from the old revision.
        }
        let was_loading = screens.loading();
        if files_due || index_due || was_loading {
            apply_catalog(catalog, index, screens);
            changed = true;
        }
        if index_due || was_loading {
            apply_index(index, screens);
        }
        s.follow_drill |= changed;
    } else if !menu.recording().loading() {
        menu.recording_mut().set_loading();
        changed = true;
    }
    if let Some(name) = crate::runtime::features::recording_host::take_typed_name() {
        menu.recording_mut().submit_name(&name);
        post_recording_effect(menu, s.catalog_watch.generation().zip(s.index_watch.generation()));
        changed = true;
    }
    emit_recording_diag(menu);
    changed
}

#[cfg(feature = "diag")]
fn emit_recording_diag(menu: &Menu) {
    use crate::model::menu::table::Page;
    use crate::model::recording_menu::Face;
    let rec = menu.recording();
    let popup = rec.popup_open();
    let on_page = menu.page() == Page::Recording;
    if !popup && !on_page {
        // A closed pop-up forgets the last line, so the next open emits it again. The same line
        // while it stays open is still one write.
        LAST_DIAG.lock().clear();
        return;
    }
    let face = if popup { Face::Popup } else { Face::Page };
    let line = rec.diag_line(face, menu.recording_page_group());
    let mut last = LAST_DIAG.lock();
    if *last == line {
        return;
    }
    *last = line.clone();
    diagnostic(format_args!("[PracticeRecording] {line}"));
}

#[cfg(not(feature = "diag"))]
fn emit_recording_diag(_menu: &Menu) {}

/// Editor confirmation, not whole-menu close, owns this immediate INI effect.
fn apply_shortcuts(menu: &mut Menu) {
    if let Some(wanted) = menu.take_button_config() {
        for (slot, chord) in wanted.into_iter().enumerate() {
            if chords::shortcuts()[slot] == chord { continue; }
            if let Err(refusal) = chords::commit_shortcut(slot, chord) {
                notices::post("Menu shortcuts", refusal.text(), 120, DEFAULT_COLOR);
                diagnostic(format_args!("[Ui] shortcut {} refused: {}", slot + 1, refusal.text()));
            }
        }
        menu.shortcuts_applied(chords::shortcuts());
    }
}

/// Follow the layer's panels (`model::flow`): open the one the menu just entered, hand the menu over to the clip editor, step back out
/// of a panel that closed, and publish the frame when it changed.
fn sync_panels(s: &mut Session) {
    if crate::runtime::scene::PRACTICE.controller_panel_blocks() { return; }
    #[cfg(feature = "diag")]
    crate::runtime::stall_watch::worker_step(9);
    replay_capture::report_frame_error();
    // Consume synchronous list/name effects before flow sees their closed panel,
    // and retire accepted jobs even after the disposable menu was reset.
    if let Some(note) = s.setups.tick() {
        notices::upsert(0x29, "Setup library", &note, 180, DEFAULT_COLOR);
        s.setup_note = Some(note);
    }
    if let Some(note) = s.combos.tick() {
        combo_note(s, &note);
    }
    // rc.14 Break the Targets: the Saved layouts list's A and Y.
    if let Some(note) = s.layouts.tick(s.menu.as_mut()) {
        s.layouts.note(&note);
    }
    if let Some(fit) = crate::runtime::features::edge_juggle::saved::frame_fit() {
        if s.frame_question.is_none() && replay_capture::editor_open() && LAYOUT_READY.load(Ordering::Acquire) {
            let settings = SETTINGS.lock().clone().unwrap_or_else(Settings::factory);
            s.frame_question = super::drill_saved::FrameQuestion::open(fit, &settings.menu);
        }
    }
    if s.frame_question.is_some() {
        let keep = replay_capture::editor_open() && !named_macros::suspended()
            && s.frame_question.as_mut().is_some_and(|question| question.tick());
        if !keep {
            if let Some(question) = s.frame_question.take() { question.close(); }
        }
    }
    // A keyboard name the frame wrapper confirmed: its library write is file I/O, done here.
    // Drawn only where a renderer exists, so Player 1 is never held by a question nobody can see (R2-2).
    let prompt_visible = named_macros::fighter_prompt_up() && LAYOUT_READY.load(Ordering::Acquire);
    // A closed menu has dropped its model; a fighter question opened since then still needs the flow below (ShowPrompt
    // builds the model it is drawn on). The clip editor's own question too: the hand-over closed the menu (#68).
    // The editor that came back from its own fighter load passes too (rc.16: it was never drawn again).
    if !flow::panels_can_sync(s.menu.is_some(), s.phase, prompt_visible, OPEN.load(Ordering::Acquire), external::clip_up()) {
        return;
    }
    if s.pending_close.is_some() {
        retry_close(s);
        if s.pending_close.is_some() { return; }
    }
    let open = OPEN.load(Ordering::Acquire);
    if open {
        sync_mii(s);
    }
    if open && s.phase == Phase::Menu && s.setups.panel_up() {
        s.phase = Phase::Panel;
        s.panel = s.setups.active_editor();
    }
    if open && s.phase == Phase::Menu {
        let entered = s.menu.as_ref().and_then(|m| match m.screen() {
            Some(Screen::External(editor))
                if external::is_layer_panel(*editor) || is_setup(*editor) || combos::is_combo(*editor) || layouts::is_layouts(*editor) => Some(*editor),
            _ => None,
        });
        if let Some(editor) = entered.filter(|e| combos::is_combo(*e)) {
            // The Combos group (SPEC-input-07 §6): a list or name page opens as a panel; Save runs and the row closes.
            match s.combos.open(editor) {
                Ok(combos::Opened::Panel) => {
                    s.phase = Phase::Panel;
                    s.panel = Some(editor);
                }
                Ok(combos::Opened::Done(note)) | Err(note) => {
                    combo_note(s, &note);
                    if let Some(m) = s.menu.as_mut() {
                        m.press(Button::B);
                    }
                }
            }
        } else if let Some(editor) = entered.filter(|e| layouts::is_layouts(*e)) {
            // Break the Targets' Saved layouts (SPEC V2.5): a list panel, like the saved combos.
            if s.menu.as_ref().is_some_and(|menu| s.layouts.open(editor, menu)) {
                (s.phase, s.panel) = (Phase::Panel, Some(editor));
            } else if let Some(m) = s.menu.as_mut() {
                m.press(Button::B);
            }
        } else if let Some(editor) = entered {
            let slot = s.menu.as_ref().and_then(record_slot);
            let opened = if is_setup(editor) {
                match s.menu.as_ref().map(|m| s.setups.open(editor, m)) {
                    Some(Ok(())) => true,
                    Some(Err(why)) => { s.setup_note = Some(why); false }
                    None => false,
                }
            } else { external::open_panel(editor, slot) };
            if opened {
                s.phase = Phase::Panel;
                s.panel = Some(editor);
            } else {
                if !is_setup(editor) { s.refusal = Some(external::refusal_of(editor, slot)); }
                if let Some(m) = s.menu.as_mut() {
                    m.press(Button::B);
                }
            }
        }
    }
    let seen = Seen {
        menu_open: open,
        panel_visible: external::panel_up() || s.setups.panel_up(),
        clip_visible: external::clip_up(),
        clip_foreground: named_macros::clip_foreground(),
        clip_parked: named_macros::clip_parked(),
        prompt_visible,
    };
    let (phase, step) = flow::next(s.phase, seen);
    s.phase = phase;
    match step {
        flow::Step::Nothing => {}
        flow::Step::CloseLayer => {
            // The menu lost its renderer or the session ended: the layer's panel goes with it.
            external::close_panel();
            s.setups.leave_panel();
            s.combos.leave_panel();
            s.layouts.leave_panel();
            s.panel = None;
        }
        flow::Step::PopRow => {
            s.setups.leave_panel();
            s.combos.leave_panel();
            s.layouts.leave_panel();
            s.panel = None;
            if let Some(m) = s.menu.as_mut() {
                // A resumed external name can overlay the reopened page.
                if matches!(m.screen(), Some(Screen::External(_))) { m.press(Button::B); }
            }
        }
        flow::Step::HandOverToClip => {
            // The capture browser opened a clip: the editor reads Player 1 itself, so the menu closes and the editor draws alone.
            s.panel = None;
            if let Some(m) = s.menu.as_mut() {
                m.press(Button::B);
            }
            begin_close(s,
                None,
            );
            if s.pending_close.is_some() { return; }
        }
        flow::Step::HideClip => {
            EXT_SHOWN.store(false, Ordering::Release);
            let seq = FRAME_SEQ.fetch_add(1, Ordering::Release) + 1;
            diagnostic(format_args!("[UiClipFrame] hidden seq={seq}"));
        }
        flow::Step::ShowClip => {
            // The editor came back from its own fighter load: `EXT_SHOWN` and the frame follow below, as for any clip phase.
            diagnostic(format_args!("[UiClipFrame] shown again"));
        }
        flow::Step::ShowPrompt => {
            // The frame is built from a menu model (its panel frame); a closed menu has none, so open one as the pop-up does.
            if s.menu.is_none() {
                let settings = SETTINGS.lock().clone().unwrap_or_else(Settings::factory);
                s.keeper.open(&mut s.menu, settings, env());
            }
            if !publish_surface(s.layer_owner, || {
                crate::runtime::published::INPUT_OWNERS.fetch_or(Owners::MENU.bits(), Ordering::AcqRel);
                PROMPT.store(true, Ordering::Release);
            }) { s.phase = Phase::Menu; return; }
            diagnostic(format_args!("[Ui] fighter prompt shown"));
        }
        flow::Step::HidePrompt => {
            hide_prompt();
            diagnostic(format_args!("[Ui] fighter prompt closed"));
        }
    }
    if s.phase == Phase::Clip {
        publish_surface(s.layer_owner, || EXT_SHOWN.store(true, Ordering::Release));
    }
    if open || s.phase == Phase::Clip || s.phase == Phase::Prompt {
        publish_frame(s);
    }
}

/// Stop drawing the closed-menu fighter question and give Player 1 back, unless the menu or the pop-up holds it.
fn hide_prompt() {
    if !PROMPT.swap(false, Ordering::AcqRel) {
        return;
    }
    if !flow::menu_owns_input(OPEN.load(Ordering::Acquire), POPUP.load(Ordering::Acquire), CLOSING.load(Ordering::Acquire), false) {
        crate::runtime::published::INPUT_OWNERS.fetch_and(!Owners::MENU.bits(), Ordering::AcqRel);
    }
    // The A or B that answered is still held: it must not become a jab or a special in the match.
    crate::runtime::features::recorder::swallow_p1(15);
    FRAME_SEQ.fetch_add(1, Ordering::Release);
}

/// Take the owned catalog published by package 6; never inspect a native owner from the worker.
// Catalog construction scratch is dead before the subsequent capture-browser I/O.
#[inline(never)]
fn sync_mii(s: &mut Session) {
    let Some(menu) = s.menu.as_ref() else { return };
    let class = match menu.screen() {
        Some(Screen::External(Editor::MiiList(class))) => Some(*class),
        _ => None,
    };
    if s.mii.is_none() {
        if let Some(publication) = crate::runtime::ui::menu_app::take_catalog() {
            // Provider rejects stale epoch/opening sequence without the native App guard.
            // Deep catalog copies belong only to this worker.
            s.mii = crate::editors::mii::MiiList::new(
                (*publication.catalog).clone(), publication.context, publication.epoch, menu,
            );
            if let Some(list) = s.mii.as_mut() { list.qualify_cpu(publication.ordinary_cpu); }
        }
    }
    if let Some(list) = s.mii.as_mut() {
        if let Some(class) = class { list.open(class); } else { list.leave(); }
    }
}
/// A, X or Y on the Lobby Stages or Change Stage grid: the stage editor applies it to the menu's kept values. A stage to go to (A on
/// Change Stage, or A in Direct on Lobby Stages) is returned: the menu closes and `close_session` requests it then.
fn stage_press(m: &mut Menu, tile: u16, button: Button) -> Option<Selection> {
    use crate::editors::stages::{Effect, ORDER_KEY, PREFERENCES_KEY, STAGE_ORDER_KEY};
    let change = matches!(m.screen(), Some(Screen::Grid { layout, .. })
        if layout.kind == crate::model::menu::grid::GridKind::StageChange);
    let mut editor = stage_editor(m);
    let effect = if change { editor.change(usize::from(tile), button) } else { editor.press(usize::from(tile), button) };
    if effect == Effect::Nothing {
        return None;
    }
    m.set_kept(ORDER_KEY, editor.order_value());
    m.set_kept(STAGE_ORDER_KEY, editor.stage_order_value());
    m.set_top_extra(PREFERENCES_KEY, editor.preferences_value());
    match effect {
        Effect::Request(selection) => Some(selection),
        // The request waits, queued, for the game's read of the stage (`practice_stage_request::update`).
        Effect::RequestCustom(id) => Some(Selection::normal(crate::engine::stages::custom_stages::encode(id))),
        _ => None,
    }
}

/// rc.14: the stage grids' editor over the menu's kept values and the save's Stage Builder stages as last read.
fn stage_editor(m: &Menu) -> crate::editors::stages::StageEditor {
    use crate::editors::stages::{StageEditor, ORDER_KEY, PREFERENCES_KEY, STAGE_ORDER_KEY};
    let published = crate::runtime::lobby::custom_stages::published();
    StageEditor::read_with(m.kept(STAGE_ORDER_KEY), m.kept(ORDER_KEY), m.top_extra(PREFERENCES_KEY),
        published.as_ref().map(|p| p.customs.as_slice()))
}

/// Close the menu, then request the stage picked in it, as the fork does (`src/common/menu.rs`, `stage_close`): with the
/// practice stage the menu opened on (`menu_context`), so the native update serves it once the menu is gone. A refusal is
/// a notice; nothing is half-applied (the request is all or nothing, `practice_stage_request::queue`).
fn close_session(s: &mut Session) {
    if let Some(menu) = s.menu.as_mut() { close(menu, &mut s.setups); }
    // rc.14: the committed stage order (with its custom stages) is what the stage cycles move through from now on.
    refresh_custom_stages(false);
    // A combo's Switch (SPEC-input-07 §4a) goes to the roster loader once the menu has closed.
    s.combos.after_close();
    let Some(selection) = s.stage_close.take() else { return };
    let result = s.stage_context.ok_or("no practice stage when this menu opened")
        .and_then(|context| crate::runtime::lobby::practice_stage_request::request_in(context, selection));
    diagnostic(format_args!("[PracticeStageRequest] menu_close selection={selection:?} result={result:?}"));
    if let Err(why) = result {
        notices::post("Practice Stage", why, 180, DEFAULT_COLOR);
    }
}

/// A press on the portrait roster grid: package 6's roster rules on the active kept key (`editors::roster`).
/// This opening's Mii tiles for the roster grids: what the mounted catalog admits (none before it arrives).
fn mii_tiles(list: &Option<crate::editors::mii::MiiList>) -> crate::editors::roster::MiiTiles {
    let mut tiles = list.as_ref().map(crate::editors::mii::MiiList::tiles).unwrap_or_default();
    // P-CYCLE: the CPU cycle's Mii admission and both slot 0s are the runtime's, so the grid numbers what cycles.
    (tiles.player_cycle, tiles.cpu_cycle, tiles.slot_zero) = crate::runtime::roster::character_roster::cycle_facts();
    tiles
}

fn roster_press(m: &mut Menu, editor: &mut Option<crate::editors::roster::RosterEditor>, tile: u16, button: Button,
    mii: crate::editors::roster::MiiTiles) {
    use crate::editors::roster::RosterEditor;
    let Some(Screen::Grid { layout, .. }) = m.screen().copied() else { return };
    let crate::model::menu::grid::GridKind::Roster(use_) = layout.kind else { return };
    if editor.is_none_or(|e| e.use_() != use_) {
        *editor = Some(RosterEditor::from_menu(use_, m));
    }
    let Some(e) = editor.as_mut() else { return };
    e.set_mii(mii);
    e.apply(m, usize::from(tile), button);
}

/// The page's Record Slot (the row `recording_slot`, one-hot over the five slots).
fn record_slot(menu: &Menu) -> Option<usize> {
    menu.settings().menu.get("recording_slot")?.iter().position(|v| *v != 0)
}

/// Package 6's stage list (the lobby's 117 stages), by grid display index.
fn stage_label(i: usize) -> &'static str {
    crate::engine::stages::catalog::grid_stage_index(i)
        .and_then(|index| crate::engine::stages::catalog::STAGES.get(index))
        .map_or("-", |(_, label)| *label)
}

/// Build the frame of what is on screen (the clip editor, a layer panel, or the menu's own page and sub-screen) and hand it to the tick
/// when it differs from the last one.
fn publish_frame(s: &Session) {
    if PREVIEW_HIDES.load(Ordering::Acquire) {
        // A drill's take previews: the strip stands in for the hidden menu.
        if let Some(view) = s.drill_clip.as_ref().map(|editor| editor.view()) {
            use core::fmt::Write;
            let mut next = NEXT_FRAME.lock();
            next.reset();
            clip_frame(&view, "", 0, &mut next);
            next.rows[0].label.clear();
            let _ = next.rows[0].label.write_str("Drill preview");
            next.help[0].clear();
            let _ = next.help[0].write_str("Previewing the drill's take.");
            next.help[1].clear();
            stop_hint(&mut next, true, crate::engine::rr_host::preview_running());
            hand_over(&next);
            crate::runtime::ui::state::PREVIEW_STRIP.store(true, Ordering::Release);
            return;
        }
    }
    if !flow::frame_needs_menu(s.phase) {
        // The clip editor: the hand-over closed the menu and the close dropped its model, so it draws from its own view.
        let Some(view) = replay_capture::clip_view() else { return };
        let mut next = NEXT_FRAME.lock();
        next.reset();
        clip_frame(&view, &replay_capture::clip_fighter_label(&view), replay_capture::scrub_pace(), &mut next);
        stop_hint(&mut next, view.playing, crate::engine::rr_host::preview_running());
        hand_over(&next);
        return;
    }
    let Some(menu) = s.menu.as_ref() else { return };
    let mut next = NEXT_FRAME.lock();
    next.reset();
    if s.phase == Phase::Prompt && s.frame_question.as_ref().is_some_and(|question| question.asked()) {
        if let Some(question) = &s.frame_question { question.paint(menu, &mut next); }
    } else if (s.phase == Phase::Panel || s.phase == Phase::Prompt) && s.panel.is_some_and(layouts::is_layouts) && s.layouts.paint(menu, &mut next) {
        // Break the Targets' Saved layouts list: drawn like the Recording lists (btt-5).
    } else if s.phase == Phase::Panel || s.phase == Phase::Prompt {
        // The layer's page may be between two views (a capture loading, a keyboard open): keep what is on screen.
        let Some(view) = (if s.panel.is_some_and(is_setup) {
            s.setups.view()
        } else if s.panel.is_some_and(combos::is_combo) {
            s.combos.view()
        } else if s.panel.is_some_and(layouts::is_layouts) {
            s.layouts.view()
        } else { external::panel_view_now() }) else { return };
        if named_macros::fighter_prompt_up() {
            fighter_question_frame(menu, &view.title, &view.footer, &view.labels, view.selected, &mut next);
        } else {
            panel_frame(menu, &view.title, &view.footer, &view.labels, view.selected, &mut next);
        }
    } else if matches!(menu.screen(), Some(Screen::External(Editor::EggProgress))) {
        s.progress.paint(&mut next);
    } else if matches!(menu.screen(), Some(Screen::External(Editor::MiiList(_)))) {
        if let Some(list) = s.mii.as_ref() {
            list.frame(menu, &mut next);
        } else {
            frame_of(menu, &mut next, stage_label);
            next.help = [crate::model::frame::Text::new(); 2];
            let none = crate::runtime::ui::menu_app::no_catalog(s.opening);
            let _ = core::fmt::Write::write_str(&mut next.help[0], if none {
                "Mii lists open in Training and in waiting practice."
            } else {
                "Reading saved and replay Miis…"
            });
        }
    } else {
        frame_of(menu, &mut next, stage_label);
        if let Some(Screen::Grid { layout, page, cell }) = menu.screen().copied() {
            use crate::model::menu::grid::GridKind;
            if matches!(layout.kind, GridKind::Stages | GridKind::StageChange) {
                let editor = stage_editor(menu);
                let focused = layout.tile(page, cell).unwrap_or(0);
                if layout.kind == GridKind::StageChange {
                    editor.decorate_change(&mut next, focused);
                } else {
                    editor.decorate(&mut next, focused);
                }
            }
            if let GridKind::Roster(use_) = layout.kind {
                use crate::model::menu::grid::RosterUse;
                let mut editor = s.roster.filter(|e| e.use_() == use_).unwrap_or_else(|| crate::editors::roster::RosterEditor::from_menu(use_, menu));
                if use_ != RosterUse::Mashout {
                    editor.set_mii(mii_tiles(&s.mii));
                }
                if matches!(use_, RosterUse::Mashout | RosterUse::PracticeCpu(_) | RosterUse::Buffs) {
                    editor.decorate_mashout(&mut next, menu);
                } else {
                    let values = editor.values(menu.kept(editor.key()));
                    editor.decorate(&mut next, &values);
                    let numbers = editor.decorate_badges(&mut next, menu);
                    if use_ == RosterUse::Cycles {
                        for (role, n) in numbers.iter().enumerate() {
                            let slot_zero = n.slot_zero.map_or(0, |kind| (kind & 0xff) + 1);
                            tr_cycle_badges_v1(n.mask[0], n.mask[1], n.mask[2], role as u32 | u32::from(n.count) << 8 | slot_zero << 16);
                        }
                    }
                }
            }
        }
        if let Some(reason) = s.refusal {
            next.help[1].clear();
            let _ = core::fmt::Write::write_str(&mut next.help[1], reason);
        }
    }
    if let Some(note) = &s.setup_note {
        next.help[1].clear();
        let _ = core::fmt::Write::write_str(&mut next.help[1], note);
    }
    hand_over(&next);
}

/// Hand a built frame to the tick. The last frame handed over (only this thread takes it): an unchanged frame is not
/// handed over again.
fn hand_over(next: &Frame) {
    let mut last = LAST_FRAME.lock();
    if *last != *next {
        *last = *next;
        FRAME.write(*next);
        let seq = FRAME_SEQ.fetch_add(1, Ordering::Release) + 1;
        if next.view == crate::model::frame::View::Clip {
            diagnostic(format_args!("[UiClipFrame] published seq={seq} start={} end={} cursor={} playing={}", next.clip.start, next.clip.end, next.clip.cursor, next.clip.playing));
        }
    }
}

/// The frame last handed to the tick (the worker's own copy; the tick reads `FRAME`).
static LAST_FRAME: Mutex<Frame> = Mutex::new(Frame::new());

/// Scratch owned only by the menu worker. Keeping it here removes a full Frame
/// temporary from every nested screen builder without allocating in a hook.
static NEXT_FRAME: Mutex<Frame> = Mutex::new(Frame::new());

/// The write-back of decision D1: the carried engines changed their typed view of the menu (`compat::menu`, a roster pick the
/// cycle made, the preload rows after the INI overlay). The rows and kept keys that differ from the stored settings replace them, and
/// the settings file is rewritten by the writer thread. `defaults` addresses the saved-defaults snapshot instead of the current one.
/// Nothing is published to the other packages: they read none of these rows.
pub fn adopt_typed(defaults: bool, rows: &[(&'static str, Vec<u8>)], kept: &[(&'static str, serde_json::Value)]) {
    let changed = {
        let mut guard = SETTINGS.lock();
        let Some(settings) = guard.as_mut() else { return };
        let target = if defaults { &mut settings.defaults } else { &mut settings.menu };
        let mut changed = false;
        for (id, elements) in rows {
            // A row this build has no definition for stays a kept key of the file (the Solo Popo cycle rows).
            if target.get(id).is_some_and(|current| current != elements.as_slice()) && target.set(id, elements).is_ok() {
                changed = true;
            }
        }
        for (key, value) in kept {
            if target.extra().get(*key) != Some(value) && target.set_kept(key, value.clone()).is_ok() {
                changed = true;
            }
        }
        changed
    };
    if changed {
        writer::request_settings();
    }
}

/// A publish made outside the menu (the diag reload, diag builds; the hardware bridge's settings apply): the committed settings the
/// menu opens on take the published rows and top-level keys, so a close keeps them (decision MENU-CLOSE).
/// The saved defaults are the player's and stay.
/// The committed menu rows (what a settings apply's re-rolls are computed against). Plugin threads only.
pub fn committed_menu() -> Option<crate::model::settings::Snapshot> {
    SETTINGS.lock().as_ref().map(|current| current.menu.clone())
}

pub fn adopt_published(settings: &Settings) {
    let mut guard = SETTINGS.lock();
    publish_egg_zones(&settings.egg_zones);
    if let Some(current) = guard.as_mut() {
        current.menu = settings.menu.clone();
        current.extra = settings.extra.clone();
        current.egg_zones = settings.egg_zones.clone();
    } else {
        *guard = Some(settings.clone());
    }
}


/// The portrait grid drew a cycle's numbers (P-CYCLE; the rc.5 rows read it with an Eden trace point, no diag print):
/// which catalog kinds carry a number, as a mask over `trio::CHOICES` indices (x0 bits 0..64, x1 64..128, x2 128..), and
/// x3 = role (0 Player, 1 CPU) | the highest number << 8 | (slot-0 kind + 1) << 16 (0: none).
#[no_mangle]
#[inline(never)]
pub extern "C" fn tr_cycle_badges_v1(lo: u64, mid: u64, hi: u64, role_count: u32) {
    core::hint::black_box((0x4359_434c_u32, lo, mid, hi, role_count));
}

/// Construct once on the worker. No settings/outbox side effects occur until
/// the native handoff owns the intent; a full queue keeps this exact value.
fn begin_close(
    s: &mut Session,
    editor: Option<crate::engine::mii_root::mii_menu::EditorRequest>,
) {
    #[cfg(feature = "diag")]
    crate::runtime::stall_watch::worker_step(4);
    if let Some(list) = s.mii.as_ref() {
        // A portrait pick this opening (its kept value differs from the live settings) resolves that role's choice itself.
        let picked = s.menu.as_ref().map_or([false; 2], |menu| {
            let live = SETTINGS.lock();
            let changed = |key: &str| live.as_ref().is_some_and(|live| live.menu.extra().get(key) != menu.kept(key));
            // LEAD-1 (review F2): a repick of the stored fighter is a pick too, so its role's reload is dropped here.
            crate::engine::swap::cycle_members::close_picked(
                [changed("player_character"), changed("cpu_character")], menu.picks())
        });
        s.pending_close = Some(crate::runtime::mii::menu_handoff::CloseIntent {
            opening: s.opening,
            epoch: list.epoch(),
            selection: list.close_for(editor.is_some(), picked),
            editor,
        });
        retry_close(s);
        return;
    }
    close_session(s);
}

fn retry_close(s: &mut Session) {
    let Some(intent) = s.pending_close.take() else { return };
    // Renderer loss/reset/reopen invalidates the captured opening. Never let a
    // retained old close commit settings or close a newly opened menu.
    if !crate::runtime::ui::menu_app::active()
        || crate::runtime::ui::menu_app::sequence() != s.opening
    { return; }
    if intent.epoch != crate::runtime::roster::character_roster::mii_saved_alpha::menu_epoch() {
        // This opening's native context retired without a queued UI reset.
        // Abort its closed model without committing; the next open rebuilds it.
        s.mii = None;
        crate::runtime::ui::state::release_menu();
        return;
    }
    #[cfg(feature = "diag")]
    crate::runtime::stall_watch::worker_step(5);
    match crate::runtime::mii::menu_handoff::post_close(intent) {
        Ok(()) => close_session(s),
        Err(intent) => s.pending_close = Some(intent),
    }
}

/// B on the page: commit (SPEC-core-03 §2.3), then the close window runs: discarded input and the fade.
fn close(menu: &mut Menu, setups: &mut super::setups::Ui) {
    #[cfg(feature = "diag")]
    crate::runtime::stall_watch::worker_step(6);
    let outbox = menu.take_outbox();
    // Decision MENU-CLOSE (`review/menu-proposal` `9a9cc47`): the close commits only the rows the
    // player changed this session; every other row keeps its live value in `SETTINGS` — the D1
    // write-backs and publishes adopted while the menu was open. The player's edit wins.
    let settings = match SETTINGS.lock().clone() {
        Some(live) => menu.commit_onto(&live),
        None => menu.commit().clone(),
    };
    #[cfg(feature = "diag")]
    crate::runtime::stall_watch::worker_step(7);
    // LEAD-1: the visit's last pick per role rides in the publish; the game frame decides each role's one load.
    published::publish(&settings.menu, outbox.rerolls, outbox.picks);
    // rc.15 practice menu (Q1): a close starts, restarts and stops no game. Start, Place targets, Tech point and Tech wizard
    // start theirs (after the publish above), which stops any other.
    crate::runtime::features::btt::menu_closed();
    crate::runtime::features::tech::menu_closed();
    crate::runtime::features::edge_juggle::menu_closed();
    let options_applied = outbox.course_options.is_none_or(crate::runtime::features::btt::set_course_options);
    if !options_applied {
        notices::post("Break the Targets", "Course change pending. Try again.", 120, DEFAULT_COLOR);
    }
    if let Some(game) = outbox.start.filter(|game| *game != crate::model::practice_games::Game::Btt || options_applied) {
        use super::requests::practice;
        let btt_menu_scene = Some(crate::runtime::features::btt::menu_generation());
        practice::post_start(game, practice::How { place_targets: outbox.place_targets, btt_path_entry: outbox.btt_path_entry, tech_point: outbox.tech_point,
            tech_wizard: outbox.tech_wizard, resume_parry: outbox.resume_parry, edge_juggle_setup: outbox.edge_juggle_setup, btt_menu_scene });
    }
    #[cfg(feature = "diag")]
    crate::runtime::stall_watch::worker_step(10);
    // The carried engines read the typed view of the committed settings (decision D1).
    crate::runtime::compat::menu::apply_kept(&settings);
    replace_menu_settings(settings);
    // Every file write goes through the writer thread (`features::writer`): this only hands over the requests.
    // The writer serializes the live settings, including an intro flag stored on that object.
    if outbox.changed {
        writer::request_settings();
    }
    // Q7: the Replay capture toggle is live at once; the writer rewrites `replay_capture.ini`.
    if let Some(on) = outbox.replay_capture {
        writer::request_replay_capture(on);
    }
    // This path is reached only after the Mii close intent was accepted.
    // A refusal changes no setup and does not trap the player in the menu.
    #[cfg(feature = "diag")]
    crate::runtime::stall_watch::worker_step(11);
    if let Err(why) = setups.close_menu() {
        notices::post("Setup library", why, 180, DEFAULT_COLOR);
    }
    #[cfg(feature = "diag")]
    crate::runtime::stall_watch::worker_step(12);
    publish_surface(menu_session(), || {
        start_close_window(true);
        INPUT.reset();
        OPEN.store(false, Ordering::Release);
        crate::runtime::ui::menu_app::note_open();
        FRAME_SEQ.fetch_add(1, Ordering::Release);
    });
    if let Some(action) = outbox.target_trace {
        use crate::runtime::features::target_trace;
        if super::facts::fact_practice_enabled() {
            let owner = menu.hitbox_game();
            if action == Editor::RecordTrace && target_trace::arm(owner) {
                let chord = crate::model::menu::chord::Chord::from_row(menu.settings().menu.get("input_record").unwrap_or(&[]));
                notices::post_body("Trace armed", crate::model::notify::Body::copied(&format!("{chord} starts and stops recording")), 240, DEFAULT_COLOR);
            } else if action == Editor::RecordTrace {
                // restriction: trace-arm
                notices::post(owner.title(), "Trace recorder unavailable", 120, DEFAULT_COLOR);
            } else if !target_trace::available() || !target_trace::review(owner) {
                notices::post(owner.title(), "Record a trace first", 120, DEFAULT_COLOR);
            }
        }
    }
    if outbox.egg_zone {
        crate::runtime::features::egg_zone::request();
    }
    diagnostic(format_args!("[Ui] menu closed changed={} rerolls={:#x}", outbox.changed, outbox.rerolls));
    #[cfg(feature = "diag")]
    crate::runtime::stall_watch::worker_step(8);
}


fn is_setup(editor: Editor) -> bool {
    matches!(editor, Editor::SetupSave | Editor::SetupSaveHere | Editor::SetupLibrary)
}
