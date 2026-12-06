//! The state export v1 (`model::state_export`) for the test-only hardware bridge. Unsubscribed, an exported diag site,
//! the diag line offer, the frame callback and the item mailbox each cost one relaxed load and nothing else; no snapshot
//! is kept for the bridge. Subscribed, the lines of the oracle families go into the reader's ring as TR formats them.
//! Requests run on the reader's thread, never in a hook, and are refused outside Training and waiting-room practice.

use std::sync::atomic::{AtomicPtr, AtomicU64, AtomicUsize, Ordering};

use crate::model::settings::{Loaded, Snapshot};
use crate::model::state_export::{self as abi, Ring, Table};
use crate::runtime::diag_log::diagnostic;

static RING: AtomicPtr<Ring> = AtomicPtr::new(std::ptr::null_mut());
static ON_FRAME: AtomicUsize = AtomicUsize::new(0);
static LAST_NOTICE: AtomicU64 = AtomicU64::new(0);
use crate::model::scene::session::{Request, PRACTICE};
static ITEM_REQUEST: Request = Request::new();

const VERSION: &str = env!("CARGO_PKG_VERSION");
static TABLE: Table = Table {
    abi: abi::ABI,
    size: std::mem::size_of::<Table>() as u32,
    version: VERSION.as_ptr(),
    version_len: VERSION.len(),
    subscribe,
    request,
};

#[no_mangle]
pub extern "C" fn training_rooms_state_export_v1() -> *const Table {
    &TABLE
}

/// Whether an exported diag line is formatted at all: the diag build always, the shipped build only for a reader.
#[inline(always)]
pub fn wanted() -> bool {
    cfg!(feature = "diag") || !RING.load(Ordering::Relaxed).is_null()
}

/// `diag_log::enqueue` offers every formatted line here.
pub fn offer(text: &[u8], whole: bool) {
    if RING.load(Ordering::Relaxed).is_null() {
        return;
    }
    let ring = RING.load(Ordering::Acquire);
    if !abi::exported(text) || !abi::notice_changed(text, &LAST_NOTICE) {
        return;
    }
    // SAFETY: a subscribed ring lives as long as the process (the subscribe contract).
    unsafe { (*ring).push(crate::runtime::clock::uptime_ms(), text, !whole) };
}

/// The per-fighter frame (`states::on_fighter_frame`, practice scenes only) for the reader's callback.
pub fn fighter_frame(origin: crate::runtime::scene::Session, frame: impl FnOnce() -> abi::FighterFrame) {
    if ON_FRAME.load(Ordering::Relaxed) == 0 {
        return;
    }
    let callback = ON_FRAME.load(Ordering::Acquire);
    if callback != 0 && crate::runtime::scene::receipt() == Some(origin) {
        // SAFETY: the reader registered this `extern "C"` function and never unloads.
        let callback: abi::OnFrame = unsafe { std::mem::transmute(callback) };
        callback(&frame());
    }
}

extern "C" fn subscribe(ring: *mut Ring, on_frame: Option<abi::OnFrame>) -> i32 {
    // SAFETY: the reader passes its own ring or null.
    if ring.is_null() || unsafe { (*ring).abi } != abi::ABI {
        return abi::BAD_REQUEST;
    }
    ON_FRAME.store(on_frame.map_or(0, |f| f as usize), Ordering::Release);
    RING.store(ring, Ordering::Release);
    diagnostic(format_args!("[TrainingRooms] state_export subscribed abi={} frame_callback={}", abi::ABI, on_frame.is_some()));
    abi::OK
}

extern "C" fn request(kind: u32, data: *const u8, len: usize) -> i32 {
    match kind {
        abi::REQ_SETTLED => return if settled() { abi::OK } else { abi::BUSY },
        abi::REQ_RELOAD_SAVES => {
            crate::runtime::features::states::reload_from_disk();
            return abi::OK;
        }
        abi::REQ_SETTINGS_MATCH if !data.is_null() => {
            // SAFETY: the reader's buffer, live for this call.
            let bytes = unsafe { std::slice::from_raw_parts(data, len) };
            let committed = crate::runtime::ui::worker::committed_menu();
            return if crate::model::settings_request::matches(bytes, committed.as_ref()) { abi::OK } else { abi::MISMATCH };
        }
        _ => {}
    }
    let Some(origin) = crate::runtime::scene::receipt() else { return abi::REFUSED_SCENE };
    match kind {
        abi::REQ_SET_APPLY if !data.is_null() => {
            // SAFETY: the reader's buffer, live for this call.
            match crate::model::settings_request::accept(unsafe { std::slice::from_raw_parts(data, len) }) {
                Ok(loaded) => if !apply_loaded(loaded, || PRACTICE.owns(origin)) { return abi::REFUSED_SCENE },
                Err(issues) => {
                    diagnostic(format_args!("[TrainingRooms] state_export set refused issues={issues}")); // restriction: state-export-invalid-settings
                    return abi::REFUSED_SETTINGS;
                }
            }
        }
        abi::REQ_SAVE => crate::runtime::features::states::request_save(origin),
        abi::REQ_LOAD => crate::runtime::features::states::request_load(origin),
        abi::REQ_ITEM if len <= i32::MAX as usize => queue_item(origin, len as i32),
        _ => return abi::BAD_REQUEST,
    }
    abi::OK
}

/// Every TR writer the bridge's fixture requests can reach is idle with nothing due (states, settings, bound save).
fn settled() -> bool {
    crate::runtime::features::states::settled()
        && crate::runtime::features::writer::settled()
        && crate::engine::rr_host::bound_settled()
}

/// The diag reload's file, as boot reads one (recovered when it has issues).
#[cfg(feature = "diag")]
pub fn apply_settings(bytes: &[u8]) {
    apply_loaded(crate::model::settings::parse_bytes(bytes), || true);
}

/// Settings made live as the diag reload does it: the re-roll bits the menu would have set row by row, against the
/// committed settings the menu opens on (`worker::committed_menu`).
fn apply_loaded(loaded: Loaded, admitted: impl FnOnce() -> bool) -> bool {
    let next = loaded.settings.menu.clone();
    let old = crate::runtime::ui::worker::committed_menu().unwrap_or_else(Snapshot::factory);
    let rerolls = crate::model::menu::rerolls_between(&old, &next);
    if !crate::runtime::published::publish_if(&next, rerolls, [None; 2], admitted) { return false; }
    diagnostic(format_args!("[TrainingRooms] diag_settings_reload rerolls={rerolls:#x} issues={}", loaded.issues.len()));
    crate::runtime::compat::menu::apply_kept(&loaded.settings);
    // The published settings are what a menu close keeps now (decision MENU-CLOSE).
    crate::runtime::ui::worker::adopt_published(&loaded.settings);
    true
}

/// An item grant (a choice of the item table) for the game thread (`lobby::frame`), as the Give item screen's A press.
pub fn queue_item(origin: crate::runtime::scene::Session, choice: i32) {
    diagnostic(format_args!("[TrainingRooms] diag_item_request choice={choice}"));
    if let Ok(item) = u8::try_from(choice) { ITEM_REQUEST.post(&PRACTICE, origin, item); }
}

pub fn take_item_request(owner: crate::runtime::scene::Session) -> Option<usize> {
    ITEM_REQUEST.take_for(&PRACTICE, owner).map(usize::from)
}
