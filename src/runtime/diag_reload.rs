//! Diag build only (Eden tests): replace the live settings while the game runs. The menu is package 5; until
//! it exists a test changes a setting by writing `sd:/ultimate/TrainingRooms/diag-settings-next.json` (a whole
//! settings file; write it to another name and rename it). A one-second poll thread reads it, deletes it,
//! publishes the new snapshot with the re-roll bits the menu would have set row by row
//! (`menu::rerolls_between`) and logs one `diag_settings_reload` line. Never part of the shipped NRO.

use std::fs;
use std::time::Duration;

use crate::model::storage::FixedPath;
use crate::runtime::diag_log::diagnostic;

const NAME: &str = "diag-settings-next.json";

/// Start the poll thread (boot, after the first publish).
pub fn start() {
    let spawned = crate::runtime::threads::spawn(crate::model::thread_stacks::ThreadId::DiagReload, || loop {
        std::thread::sleep(Duration::from_secs(1));
        poll();
    });
    if spawned.is_err() {
        diagnostic(format_args!("[TrainingRooms] diag_settings_reload thread unavailable"));
    }
}

/// `diag-item.req`: one line, a choice of the item table (`ITEM_NAMES`). The Give item screen is not built yet, so Eden asks the item
/// engine for a grant through this file; the game thread takes the request (`lobby::frame`, `take_item_request`) and calls
/// `character_items::request` exactly as the screen's A press will.
const ITEM_NAME: &str = "diag-item.req";

/// A request file's text, once: read, then removed.
fn request(name: &str) -> Option<String> {
    let path = FixedPath::<128>::in_root(name)?;
    let bytes = fs::read(path.as_str()).ok()?;
    let _ = fs::remove_file(path.as_str());
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn poll_item_request() {
    let origin = crate::runtime::scene::PRACTICE.current();
    let Some(text) = request(ITEM_NAME) else { return };
    let Some(origin) = origin else { return };
    crate::runtime::export::queue_item(origin, text.trim().parse::<i32>().unwrap_or(-1));
}

/// `diag-egg.req`: two numbers, `dx dy`. The game thread moves the current Eggs-ercise egg to Player 1's position plus
/// that offset, floating (`hitbox::eggs_pass`), so an Eden row can put it where a move's hitbox will be.
static EGG_REQUEST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(u64::MAX);

/// The egg offset Eden asked for, once.
pub fn take_egg_request() -> Option<[f32; 2]> {
    let bits = EGG_REQUEST.swap(u64::MAX, std::sync::atomic::Ordering::AcqRel);
    (bits != u64::MAX).then(|| [bits as u32, (bits >> 32) as u32].map(f32::from_bits))
}

fn poll_egg_request() -> Option<()> {
    let text = request("diag-egg.req")?;
    let mut words = text.split_whitespace().map(|w| w.parse().unwrap_or(0.0));
    let [dx, dy]: [f32; 2] = [words.next(), words.next()].map(Option::unwrap_or_default);
    diagnostic(format_args!("[TrainingRooms] diag_egg_request dx={dx} dy={dy}"));
    let bits = u64::from(dx.to_bits()) | u64::from(dy.to_bits()) << 32;
    EGG_REQUEST.store(bits, std::sync::atomic::Ordering::Release);
    Some(())
}

/// F9 research (package 6): the native pause menu object (`x22` of package 4's stale-moves site), and `diag-pausedump.req` (one
/// word, a tag) which writes its first `PAUSE_DUMP` bytes to `pausemenu-<tag>.bin`, so Eden can diff the object around a change of
/// No. of CPUs and find the field and the moment the count changes. Diag only; a read of a live game object from this thread.
static PAUSE_MENU: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
const PAUSE_DUMP: usize = 0x1000;

pub fn note_pause_menu(menu: usize) {
    if menu != 0 && menu % 8 == 0 && PAUSE_MENU.swap(menu, std::sync::atomic::Ordering::Relaxed) != menu {
        diagnostic(format_args!("[TrainingRooms] diag_pause_menu object=0x{menu:x}"));
    }
}

fn poll_pause_dump() {
    let Some(text) = request("diag-pausedump.req") else { return };
    let tag: String = text.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(24).collect();
    let menu = PAUSE_MENU.load(std::sync::atomic::Ordering::Relaxed);
    if menu == 0 {
        diagnostic(format_args!("[TrainingRooms] diag_pause_dump tag={tag} object=none"));
        return;
    }
    // SAFETY: diag only; the pause menu object of the current Training scene, read as bytes.
    let dump = unsafe { std::slice::from_raw_parts(menu as *const u8, PAUSE_DUMP) }.to_vec();
    let name = format!("pausemenu-{tag}.bin");
    let written = FixedPath::<128>::in_root(&name).map(|p| fs::write(p.as_str(), &dump).is_ok()).unwrap_or(false);
    diagnostic(format_args!("[TrainingRooms] diag_pause_dump tag={tag} object=0x{menu:x} written={written}"));
}

/// rc.14 cycle fix, phase 2 rows: `diag-cycle.req` is `reload` (a cold press takes today's Reload), `reload mii` (that
/// Reload keeps a Built Mii group too: the rc.12 crash's fail-first row) or `off`. rc.14 2e (a-full) rows: `window`
/// (with `reload`) keeps the attached window across that Reload (`KEEP_WINDOW_ACROSS_RELOAD`'s rows). rc.14 a-full-2 rows:
/// `strip` (a live Kirby's copy goes before he parks, `KIRBY_STRIP_BEFORE_PARK`) and `pt` (with `window`, a Pokémon
/// Trainer window is kept too, `KEEP_PT_WINDOW_ACROSS_RELOAD`) and `aegis` (with `window`, a Pyra/Mythra window,
/// `KEEP_AEGIS_WINDOW_ACROSS_RELOAD`).
fn poll_cycle() {
    let Some(text) = request("diag-cycle.req") else { return };
    let words: Vec<&str> = text.split_whitespace().collect();
    let bits = u8::from(words.contains(&"reload")) | (u8::from(words.contains(&"mii")) << 1)
        | (u8::from(words.contains(&"window")) << 2) | (u8::from(words.contains(&"strip")) << 3)
        | (u8::from(words.contains(&"pt")) << 4) | (u8::from(words.contains(&"aegis")) << 5);
    crate::runtime::roster::character_roster::body_bank::set_diag_cycle(bits);
}

/// An opt-in profile only seeds the course when Start opens an empty layout.
static PATH_REQUESTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

static PATH_OBSERVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// Separate timing takes leave the per-target observation point disarmed.
static PATH_TIMING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn path_timer() -> Option<u64> {
    PATH_TIMING.load(std::sync::atomic::Ordering::Acquire).then(|| unsafe { skyline::nn::os::GetSystemTick() as u64 })
}

pub fn path_elapsed(start_tick: u64, event: u64, stage: u64, detail: u64) {
    // Sample before emitting the breakpoint so its trace overhead is outside this interval.
    let elapsed = (unsafe { skyline::nn::os::GetSystemTick() } as u64).wrapping_sub(start_tick);
    btt_path_sample(event, u64::from(crate::runtime::features::hitbox::trace_tick()), stage, 0, elapsed, detail);
}

pub fn path_observing() -> bool {
    PATH_OBSERVE.load(std::sync::atomic::Ordering::Acquire) || path_requested()
}

pub fn path_requested() -> bool {
    PATH_REQUESTED.load(std::sync::atomic::Ordering::Acquire)
}

/// Breakpoint for an Eden records point. Hooks pass only integers, no log writer.
#[inline(never)]
#[no_mangle]
pub extern "C" fn btt_path_sample(event: u64, epoch: u64, object: u64, xy: u64, a: u64, b: u64) {
    std::hint::black_box((event, epoch, object, xy, a, b));
}

pub fn pack_floats([x, y]: [f32; 2]) -> u64 {
    (u64::from(x.to_bits()) << 32) | u64::from(y.to_bits())
}

pub fn path_event(event: u64, object: u64, [x, y]: [f32; 2], a: u64, b: u64) {
    if path_observing() {
        let xy = pack_floats([x, y]);
        btt_path_sample(event, u64::from(crate::runtime::features::hitbox::trace_tick()), object, xy, a, b);
    }
}

fn poll() {
    if !path_requested() && request("diag-btt-path.req").is_some() {
        PATH_REQUESTED.store(true, std::sync::atomic::Ordering::Release);
    }
    if !path_observing() && !PATH_TIMING.load(std::sync::atomic::Ordering::Acquire) {
        if let Some(setting) = request("diag-btt-observe.req") {
            let mode = if setting.trim() == "timing" { &PATH_TIMING } else { &PATH_OBSERVE };
            mode.store(true, std::sync::atomic::Ordering::Release);
        }
    }
    poll_item_request();
    poll_egg_request();
    poll_pause_dump();
    poll_cycle();
    if let Some(text) = request("diag-tech-s0.req") {
        crate::runtime::features::tech_spike::request(text.trim());
    }
    let Some(path) = FixedPath::<128>::in_root(NAME) else { return };
    let Ok(bytes) = fs::read(path.as_str()) else { return };
    let _ = fs::remove_file(path.as_str());
    // The same path as the hardware bridge's settings apply (`export::apply_settings`).
    crate::runtime::export::apply_settings(&bytes);
}
