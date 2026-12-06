//! The optional test bridge's state provider (`model::bridge_state`, ssbu-hw-bridge docs/PLUGIN-STATE.md v2.1).
//! TrainingRooms has no link-time dependency on the bridge: the UI worker looks its table up by name at most once a second
//! for the first 30 s (`nn::ro::LookupSymbol`), validates it before any call, registers once and keeps that handle for the
//! boot. Without the bridge the lookups stop at 30 s and every entry point is one relaxed load. Snapshot publishing happens on the
//! worker only. Game-side notice, zone and practice producers use bounded, nonblocking handoffs.

use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, AtomicUsize, Ordering};

use crate::engine::{library::Role, rr_host::fed_run};
use crate::model::bridge_state as m;
use crate::runtime::scene::{self, Session};
use crate::model::bridge_events::{Clip, ClipSeen, Event, Fed, FedSeen, Outbox};
use crate::model::menu::table::{Control, Row};
use crate::model::practice_games::Game;
use crate::model::practice_state::{self as practice, Fields};

/// Game writers and the single bridge worker skip a busy slot. Owner and value
/// change together, including when practice changes during sample construction.
struct Observation<T>(hos_lock::Mutex<m::SessionSample<T>>);

impl<T: Copy> Observation<T> {
    const fn new() -> Self { Self(hos_lock::Mutex::new(m::SessionSample::empty())) }

    fn write(&self, origin: Option<Session>, value: T) {
        if let (Some(origin), Some(mut sample)) = (origin, self.0.try_lock()) {
            sample.write(origin.serial(), scene::PRACTICE.current().map(Session::serial), value);
        }
    }

    fn try_read(&self) -> Option<Option<T>> {
        Some(self.0.try_lock()?.read(scene::PRACTICE.current().map(Session::serial)))
    }

    fn read(&self) -> Option<T> { self.try_read().flatten() }
}

/// The table's fixed header, read and checked before the whole table is.
#[repr(C)]
struct Header {
    magic: u32,
    abi: u32,
    struct_size: u32,
    readers: u32,
    max_payload: u32,
    max_providers: u32,
}

/// The bridge's table (ssbu-hw-bridge `state::StateApiV1`, C ABI). Pointers are `Option`, so a null one is seen.
#[repr(C)]
struct Api {
    /// Read through `Header` before the table is formed.
    _header: Header,
    register_provider: Option<extern "C" fn(*const u8, u32, u32, u32) -> i32>,
    publish: Option<extern "C" fn(i32, *const u8, u32) -> i32>,
    event: Option<extern "C" fn(i32, *const u8, u32) -> i32>,
}

const SYMBOL: &[u8] = b"ssbu_hw_bridge_state_api_v1\0";
const ADMISSION_SYMBOL: &[u8] = b"ssbu_hw_bridge_state_admission_gen_v1\0";

/// Optional, boot-lifetime bridge export. Zero when no compatible practice provider was registered.
static ADMISSION: AtomicUsize = AtomicUsize::new(0);
static THINKS: [AtomicU64; practice::CPU_ENTRIES] = [const { AtomicU64::new(0) }; practice::CPU_ENTRIES];

#[derive(Clone, Copy)]
struct PracticeSample {
    origin: Session,
    admission: u64,
    activation: u64,
    fields: Fields,
    result: bool,
}

static PRACTICE: hos_lock::Mailbox<PracticeSample, { practice::SAMPLE_SLOTS }> = hos_lock::Mailbox::new();

fn practice_admission() -> u64 {
    toggle_generation(ADMISSION.load(Ordering::Acquire))
}

/// The bridge's toggle generation through its export at `address`: 0 while the bridge is Off, or without the export.
fn toggle_generation(address: usize) -> u64 {
    if address == 0 {
        return 0;
    }
    // SAFETY: lookup accepts the boot-lifetime C-ABI export with this signature only.
    let admitted: extern "C" fn() -> u64 = unsafe { core::mem::transmute(address) };
    admitted()
}

/// A sample's owner before the engine moves. Disabled captures never evaluate their projection.
#[derive(Clone, Copy, Default)]
pub struct PracticeCapture {
    origin: Option<Session>,
    admission: u64,
    activation: u64,
}

impl PracticeCapture {
    pub fn of(game: Game) -> Self {
        Self::in_session(game, scene::PRACTICE.current())
    }

    pub fn in_session(game: Game, origin: Option<Session>) -> Self {
        let admission = practice_admission();
        if origin.is_some() && admission != 0 {
            use crate::runtime::features::practice::{activation, STARTING};
            let (activation, active) = activation();
            if active == Some(game) && activation & STARTING == 0 {
                return Self { origin, admission, activation };
            }
        }
        Self::default()
    }

    pub fn only(self, activation: u64) -> Self {
        if self.activation == activation { self } else { Self::default() }
    }

    pub fn submit(self, sample: impl FnOnce() -> Fields) {
        if self.admission != 0 && self.origin.is_some_and(|s| scene::PRACTICE.owns(s)) {
            self.post(false, &sample());
        }
    }

    /// Mash out's grading worker owns the asynchronous result, while the game thread owns phase and elapsed.
    pub fn result(self, sample: impl FnOnce() -> Option<Fields>) {
        if self.admission != 0 && self.origin.is_some_and(|s| scene::PRACTICE.owns(s)) {
            if let Some(fields) = sample() {
                self.post(true, &fields);
            }
        }
    }

    /// One copy of the hand-off: a sample of an activation that has ended is dropped.
    #[inline(never)]
    fn post(self, result: bool, fields: &Fields) {
        let Some(origin) = self.origin.filter(|owner| scene::PRACTICE.owns(*owner)) else { return };
        if crate::runtime::features::practice::activation().0 == self.activation {
            PRACTICE.post(PracticeSample { origin, admission: self.admission, activation: self.activation, fields: *fields, result });
        }
    }
}

/// Existing AI epilogue. Use the primary match first and inspect other live entries only while admitted.
pub fn note_ai_think(primary_match: Option<i32>, matches: impl FnMut(i32) -> bool) {
    if let Some(entry) = practice::think_entry(practice_admission(), primary_match, matches) {
        THINKS[entry].fetch_add(1, Ordering::Relaxed);
    }
}

struct PracticeProvider {
    origin: Option<Session>,
    admission_export: usize,
    registration: m::Discovery,
    handle: Option<i32>,
    admission: u64,
    activation: u64,
    fields: Fields,
    result: Fields,
    publisher: m::Publisher,
    snapshot: String,
}

impl PracticeProvider {
    fn discover() -> Option<Self> {
        let mut address = 0usize;
        // SAFETY: the loader is given a NUL-terminated symbol and one output address.
        let result = unsafe { skyline::nn::ro::LookupSymbol(&mut address, ADMISSION_SYMBOL.as_ptr()) };
        if result != 0 || address == 0 {
            return None;
        }
        Some(Self {
            origin: None,
            admission_export: address,
            registration: m::Discovery::default(),
            handle: None,
            admission: 0,
            activation: 0,
            fields: Fields::default(),
            result: Fields::default(),
            publisher: m::Publisher::default(),
            snapshot: String::new(),
        })
    }

    fn practice_handle(&mut self, now_ms: u64, register: extern "C" fn(*const u8, u32, u32, u32) -> i32) -> Option<i32> {
        if self.registration.due(now_ms) {
            let result = register(practice::NAME.as_ptr(), practice::NAME.len() as u32, practice::SCHEMA_ID, practice::SCHEMA_VERSION);
            self.handle = self.registration.registration(result);
            if self.handle.is_some() {
                ADMISSION.store(self.admission_export, Ordering::Release);
            }
        }
        self.handle
    }

    fn poll_practice(
        &mut self,
        now_ms: u64,
        register: extern "C" fn(*const u8, u32, u32, u32) -> i32,
        publish: extern "C" fn(i32, *const u8, u32) -> i32,
    ) {
        let Some(handle) = self.practice_handle(now_ms, register) else { return };
        let admission = practice_admission();
        if admission == 0 {
            return;
        }
        let origin = scene::PRACTICE.current();
        let (activation, game) = practice::published_activation(scene(now_ms), crate::runtime::features::practice::activation);
        if origin != self.origin || admission != self.admission || activation != self.activation {
            self.origin = origin;
            self.admission = admission;
            self.activation = activation;
            self.fields = Fields::default();
            self.result = Fields::default();
            self.publisher = m::Publisher::default();
        }
        PRACTICE.drain(|sample| {
            if Some(sample.origin) == origin && sample.admission == admission && sample.activation == activation {
                if sample.result {
                    self.result = sample.fields;
                } else {
                    practice::adopt_sample(&mut self.fields, sample.fields);
                }
            }
        });
        let counts = core::array::from_fn(|entry| THINKS[entry].load(Ordering::Relaxed));
        let mut fields = self.fields;
        if game == Some(Game::Mashout) && !self.result.last_outcome.is_empty() {
            fields.last_outcome = self.result.last_outcome;
            fields.last_frames = self.result.last_frames;
            fields.baseline_frames = self.result.baseline_frames;
            fields.fastest_frames = self.result.fastest_frames;
            fields.best = self.result.best;
        }
        practice::snapshot(game, fields, counts, &mut self.snapshot);
        if self.publisher.wants(self.snapshot.as_bytes()) && practice_admission() == admission && scene::PRACTICE.current() == origin {
            let result = publish(handle, self.snapshot.as_ptr(), self.snapshot.len() as u32);
            self.publisher.published(self.snapshot.as_bytes(), result);
        }
    }
}

/// Off once the lookup window ended without a bridge (or its table was unusable): every entry point returns at once.
static ENABLED: AtomicBool = AtomicBool::new(true);
static FOUND: AtomicBool = AtomicBool::new(false);
static EVENTS: hos_lock::Mailbox<(Session, Event), 8> = hos_lock::Mailbox::new();
static GAME_EVENT: AtomicUsize = AtomicUsize::new(0);
static GAME_HANDLE: AtomicI32 = AtomicI32::new(0);
static FED: hos_lock::Mutex<m::SessionSample<FedSeen>> = hos_lock::Mutex::new(m::SessionSample::empty());

pub fn note_fed(origin: Session) {
    if !FOUND.load(Ordering::Relaxed) { return; }
    let address = GAME_EVENT.load(Ordering::Acquire);
    if address == 0 || scene::receipt() != Some(origin) { return; }
    let handle = GAME_HANDLE.load(Ordering::Relaxed);
    // SAFETY: the bridge keeps this validated C-ABI export for the boot.
    let event: extern "C" fn(i32, *const u8, u32) -> i32 = unsafe { core::mem::transmute(address) };
    let Some(mut fed) = FED.try_lock() else { return; };
    let mut seen = fed.read(Some(origin.serial())).unwrap_or_default();
    match (fed_run(Role::Player), fed_run(Role::Cpu)) {
        (Some((run_p1, p1)), Some((run_cpu, cpu))) => seen.sample(Fed {
            p1, cpu, run: [run_p1, run_cpu],
            preview: crate::engine::rr_host::preview_running(),
            hides: crate::runtime::ui::state::PREVIEW_HIDES.load(Ordering::Acquire),
        }, |text| if scene::receipt() == Some(origin) { event(handle, text.as_ptr(), text.len() as u32) } else { -1 }),
        _ => seen.skip(),
    }
    fed.write(origin.serial(), scene::PRACTICE.current().map(Session::serial), seen);
}

pub fn note_event(origin: Option<Session>, event: Event) {
    if FOUND.load(Ordering::Relaxed) {
        if let Some(owner) = origin.filter(|s| scene::PRACTICE.owns(*s)) { EVENTS.post((owner, event)); }
    }
}
/// The zone editor's state: written by the game thread under the editor's own lock, read by the worker.
static ZONE: Observation<[u64; 4]> = Observation::new();

/// The editor's state after an input (game thread). One relaxed load without a bridge; `state` is not called then.
pub fn note_zone(origin: Option<Session>, state: impl FnOnce() -> m::ZoneEditor) {
    if FOUND.load(Ordering::Relaxed) { ZONE.write(origin, state().pack()); }
}

/// The last complete state; `None` while one is being written.
pub fn zone() -> Option<[u64; 4]> { ZONE.try_read().map(Option::unwrap_or_default) }

/// The practice layout's last regular pass (the snapshot's `scene`): `uptime_ms << 2 | kind` (1 Training, 2 lobby
/// practice), one atomic store from the UI tick (never a lock), read by the worker; older than `SCENE_FRESH_MS` is gone.
static SCENE_AT: Observation<u64> = Observation::new();
const SCENE_FRESH_MS: u64 = 500;

/// The UI tick passed its practice-layout check (`lobby` for the waiting room's practice).
pub fn note_scene(origin: Option<Session>, lobby: bool) {
    if FOUND.load(Ordering::Relaxed) {
        SCENE_AT.write(origin, crate::runtime::clock::uptime_ms() << 2 | if lobby { 2 } else { 1 });
    }
}

pub fn scene(now_ms: u64) -> &'static str {
    m::scene_name(SCENE_AT.read().unwrap_or(0), now_ms, SCENE_FRESH_MS)
}

/// Inputs the menu dispatched this boot (the snapshot's `ack`), and whether the last one acted (`ack.result`).
static ACK: AtomicU64 = AtomicU64::new(0);
static ACK_HANDLED: AtomicBool = AtomicBool::new(true);
/// Whether the HUD shows the notice slot now (hidden with the menu open, gone once the notice expires).
static NOTICE_VISIBLE: Observation<bool> = Observation::new();
/// The HUD row's last pass (the snapshot's `recording.indicator`): `m::indicator_stamp`, one atomic store from the UI
/// tick (never a lock), read by the worker; older than `SCENE_FRESH_MS` is gone.
static RECORDING_INDICATOR: Observation<u64> = Observation::new();
static PLAYBACK_INDICATOR: Observation<u64> = Observation::new();
/// The direction marks drawn by the strip's last pass (`m::aims_stamp`).
static STRIP_AIMS: Observation<u64> = Observation::new();
/// The serialized HUD tick publishes; only the menu worker reads. Neither waits.
static STRIP_SCROLL: Observation<m::ScrollStamp> = Observation::new();

/// The current notice, written by the game thread, read by the worker; whoever finds it busy skips (never waits).
struct Notice {
    owner: Option<Session>,
    header: [u8; 64],
    header_len: usize,
    body: [u8; 192],
    body_len: usize,
}
struct NoticeCell(UnsafeCell<Notice>);
// SAFETY: the cell is touched only by whoever holds `NOTICE_BUSY`.
unsafe impl Sync for NoticeCell {}
static NOTICE_BUSY: AtomicBool = AtomicBool::new(false);
static NOTICE: NoticeCell = NoticeCell(UnsafeCell::new(Notice { owner: None, header: [0; 64], header_len: 0, body: [0; 192], body_len: 0 }));

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// The worker should look again soon: the lookup is still running (once a second) or the bridge is there (each poll).
pub fn poll_interval() -> Option<std::time::Duration> {
    if !enabled() {
        return None;
    }
    Some(std::time::Duration::from_millis(if FOUND.load(Ordering::Relaxed) { 33 } else { 1_000 }))
}

/// One input the menu dispatched, after its handler ran: `ack` advances and `ack.result` is the handler's own outcome.
pub fn note_ack(handled: bool) {
    if FOUND.load(Ordering::Relaxed) {
        ACK_HANDLED.store(handled, Ordering::Relaxed);
        ACK.fetch_add(1, Ordering::Release);
    }
}

pub fn ack_result() -> &'static str {
    m::ack_result(ACK_HANDLED.load(Ordering::Relaxed))
}

/// The HUD's notice slot visibility each tick (game thread): one atomic store, after one relaxed load without a bridge.
pub fn note_notice_visible(origin: Option<Session>, visible: bool) {
    if FOUND.load(Ordering::Relaxed) {
        NOTICE_VISIBLE.write(origin, visible);
    }
}

/// The take the HUD's row drew on this pass (`None`: it drew none): one atomic store, after one relaxed load without a
/// bridge.
pub fn note_recording_indicator(origin: Option<Session>, drawn: Option<crate::model::hud_row::Take>) {
    if FOUND.load(Ordering::Relaxed) {
        RECORDING_INDICATOR.write(origin, m::indicator_stamp(crate::runtime::clock::uptime_ms(), drawn));
    }
}

/// The role of the take the HUD's row drew on its last pass, empty once that pass is stale.
pub fn recording_indicator(now_ms: u64) -> &'static str {
    m::recording_indicator(RECORDING_INDICATOR.read().unwrap_or(0), now_ms, SCENE_FRESH_MS)
}

pub fn note_playback_indicator(origin: Option<Session>, drawn: [bool; 2]) {
    if FOUND.load(Ordering::Relaxed) {
        PLAYBACK_INDICATOR.write(origin, m::playback_indicator_stamp(crate::runtime::clock::uptime_ms(), drawn));
    }
}

pub fn playback_indicator(now_ms: u64) -> &'static str {
    m::playback_indicator(PLAYBACK_INDICATOR.read().unwrap_or(0), now_ms, SCENE_FRESH_MS)
}

/// The strip's direction marks on this pass, oldest first.
pub fn note_strip_aims(origin: Option<Session>, drawn: [Option<u8>; 2]) {
    if FOUND.load(Ordering::Relaxed) {
        STRIP_AIMS.write(origin, m::aims_stamp(crate::runtime::clock::uptime_ms(), drawn));
    }
}

/// The strip's direction marks on its last fresh pass, oldest first.
pub fn strip_aims(now_ms: u64) -> [Option<u8>; 2] {
    m::strip_aims(STRIP_AIMS.read().unwrap_or(0), now_ms, SCENE_FRESH_MS)
}

/// The scroll distance drawn by the strip on this pass.
pub fn note_strip_scroll(origin: Option<Session>, drawn: (u32, u32)) {
    if FOUND.load(Ordering::Relaxed) {
        STRIP_SCROLL.write(origin, m::scroll_stamp(crate::runtime::clock::uptime_ms(), drawn.0, drawn.1));
    }
}

/// The strip's scroll distance on its last fresh pass.
pub fn strip_scroll(now_ms: u64) -> (u32, u64) {
    m::strip_scroll(STRIP_SCROLL.read().unwrap_or(m::scroll_stamp(0, 0, 0)), now_ms, SCENE_FRESH_MS)
}

/// The notice the HUD draws (game thread). Skipped when the worker is reading it or no bridge was found.
pub fn note_notice(origin: Option<Session>, header: &str, body: &str) {
    if !FOUND.load(Ordering::Relaxed) || NOTICE_BUSY.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
        return;
    }
    // SAFETY: we hold `NOTICE_BUSY`.
    let n = unsafe { &mut *NOTICE.0.get() };
    let Some(owner) = origin.filter(|s| scene::PRACTICE.owns(*s)) else {
        NOTICE_BUSY.store(false, Ordering::Release);
        return;
    };
    n.owner = Some(owner);
    n.header_len = copy_cut(&mut n.header, header);
    n.body_len = copy_cut(&mut n.body, body);
    NOTICE_BUSY.store(false, Ordering::Release);
}

/// `text` into `out`, cut at a char boundary.
fn copy_cut(out: &mut [u8], text: &str) -> usize {
    let mut len = text.len().min(out.len());
    while !text.is_char_boundary(len) {
        len -= 1;
    }
    out[..len].copy_from_slice(&text.as_bytes()[..len]);
    len
}

fn read_notice(origin: Option<Session>, header: &mut String, body: &mut String) -> bool {
    if NOTICE_BUSY.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
        return false;
    }
    // SAFETY: we hold `NOTICE_BUSY`.
    let n = unsafe { &*NOTICE.0.get() };
    header.clear();
    body.clear();
    if n.owner != origin || origin.is_none() { NOTICE_BUSY.store(false, Ordering::Release); return true; }
    header.push_str(core::str::from_utf8(&n.header[..n.header_len]).unwrap_or(""));
    body.push_str(core::str::from_utf8(&n.body[..n.body_len]).unwrap_or(""));
    NOTICE_BUSY.store(false, Ordering::Release);
    true
}

/// The row's stable action id: `start.<game>` / `game.<game>` for the keyless practice-game rows, else its setting id.
pub fn action(row: Option<&Row>) -> String {
    match row.map(|r| (r.control, r.id)) {
        Some((Control::Start(game), _)) => format!("start.{}", game.code()),
        Some((Control::Game(game), _)) => format!("game.{}", game.code()),
        Some((_, id)) if !id.is_empty() => id.to_string(),
        _ => "row".to_string(),
    }
}

/// The worker's provider: the lookup schedule, the table and handle (kept for the boot), the publish rule.
#[derive(Default)]
pub struct Provider {
    origin: Option<Session>,
    discovery: m::Discovery,
    practice: Option<PracticeProvider>,
    api: Option<&'static Api>,
    handle: i32,
    publisher: m::Publisher,
    snapshot: String,
    notice: (String, String),
    events: Outbox,
    clip: ClipSeen,
    /// The drill take preview's strip, while it is up (the worker sets it).
    drill: Option<(Session, Clip)>,
}

impl Provider {
    /// One worker pass. `view` builds the snapshot; it is called only once the bridge was found.
    pub fn set_drill(&mut self, origin: Option<Session>, strip: Option<Clip>) {
        self.drill = origin.filter(|s| scene::PRACTICE.owns(*s)).zip(strip);
    }

    pub fn tick(&mut self, now_ms: u64, view: impl FnOnce(&(String, String), u64, &mut String)) {
        if !enabled() {
            return;
        }
        let Some(api) = self.api else {
            if self.discovery.due(now_ms) {
                self.lookup();
            }
            if !self.discovery.enabled() {
                ENABLED.store(false, Ordering::Relaxed);
            }
            return;
        };
        let Some(publish) = api.publish else { return };
        if let (Some(practice), Some(register)) = (&mut self.practice, api.register_provider) {
            practice.poll_practice(now_ms, register, publish);
        }
        let origin = scene::PRACTICE.current();
        if self.origin != origin {
            self.origin = origin;
            self.publisher = m::Publisher::default();
            self.events = Outbox::default();
            self.clip = ClipSeen::default();
            self.notice.0.clear();
            self.notice.1.clear();
        }
        self.events(origin, api, self.handle, now_ms);
        read_notice(origin, &mut self.notice.0, &mut self.notice.1);
        let shown = m::shown_notice(NOTICE_VISIBLE.read().unwrap_or(false), (self.notice.0.as_str(), self.notice.1.as_str()));
        let notice = shown.map_or((String::new(), String::new()), |(h, b)| (h.to_string(), b.to_string()));
        let ack = ACK.load(Ordering::Acquire);
        self.snapshot.clear();
        if origin.is_some() {
            view(&notice, ack, &mut self.snapshot);
        } else {
            m::snapshot(&m::View { ack, ack_result: ack_result(), ..Default::default() }, &mut self.snapshot);
        }
        if self.snapshot.is_empty() { return; }
        self.publisher.session(toggle_generation(self.practice.as_ref().map_or(0, |practice| practice.admission_export)));
        if !self.publisher.wants(self.snapshot.as_bytes()) {
            return;
        }
        if scene::PRACTICE.current() != origin { return; }
        let result = publish(self.handle, self.snapshot.as_ptr(), self.snapshot.len() as u32);
        self.publisher.published(self.snapshot.as_bytes(), result);
    }

    fn events(&mut self, origin: Option<Session>, api: &Api, handle: i32, now_ms: u64) {
        let Some(event) = api.event else { return };
        GAME_HANDLE.store(handle, Ordering::Relaxed);
        GAME_EVENT.store(event as usize, Ordering::Release);
        EVENTS.drain(|(session, value)| { if Some(session) == origin { self.events.accept(value, now_ms); } });
        self.events.lost(EVENTS.take_dropped());
        let send = |text: &str| if scene::PRACTICE.current() == origin { event(handle, text.as_ptr(), text.len() as u32) } else { -1 };
        self.events.flush(now_ms, send);
        let running = crate::engine::rr_host::preview_running();
        let clip = self.drill.filter(|(s, _)| Some(*s) == origin).map(|(_, clip)| clip).or_else(|| crate::runtime::macros::replay_capture::clip_view().map(|shown| crate::engine::macro_ui::clip_marks::bridge_clip(&shown, None, running)));
        self.clip.send(clip, send);
    }

    fn lookup(&mut self) {
        let mut address = 0usize;
        // SAFETY: a NUL-terminated literal; the loader writes one address (0 when no image exports it).
        let result = unsafe { skyline::nn::ro::LookupSymbol(&mut address, SYMBOL.as_ptr()) };
        if result != 0 || address == 0 {
            return; // not loaded (yet): the schedule tries again
        }
        // SAFETY: the bridge's exported getter, `extern "C" fn() -> *const Api`.
        let getter: extern "C" fn() -> *const Api = unsafe { core::mem::transmute(address) };
        let table = getter();
        // SAFETY: checked non-null; only the fixed header is read until it says the whole table is this ABI and size.
        let Some(header) = (unsafe { table.cast::<Header>().as_ref() }) else { return self.discovery.disable() };
        if !m::header_usable(header.magic, header.abi, header.struct_size, header.readers, header.max_payload, header.max_providers,
            core::mem::size_of::<Api>())
        {
            return self.discovery.disable();
        }
        // SAFETY: the header declared exactly this table; the bridge keeps it for the boot.
        let api = unsafe { &*table };
        let usable = api.register_provider.is_some() && api.publish.is_some() && api.event.is_some();
        let Some(register) = api.register_provider.filter(|_| usable) else { return self.discovery.disable() };
        let result = register(m::NAME.as_ptr(), m::NAME.len() as u32, m::SCHEMA_ID, m::SCHEMA_VERSION);
        let Some(handle) = self.discovery.registration(result) else { return };
        self.api = Some(api);
        self.practice = PracticeProvider::discover();
        self.handle = handle;
        FOUND.store(true, Ordering::Relaxed);
        crate::runtime::diag_log::diagnostic(format_args!("[TrainingRooms] bridge_state registered handle={handle}"));
    }
}
