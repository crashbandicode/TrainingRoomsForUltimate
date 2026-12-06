//! HUD notifications, the runtime half (SPEC-input-05): the queue every feature posts to, the Combo
//! Display copy, and the stale-moves toggle. The queue itself is `model::notify`.
//!
//! Where the panes are written: the notice slot `TrModDisp0` lives in the plugin's own layout (package 5,
//! SPEC-core-05). `hud_tick` runs once per tick of that layout (`features::hud_draw`, a draw package 5's tick
//! calls), which writes the answer into the panes.
//!
//! * `Combo Display` is copied at the game's own two load sites (`combo_display_a`, `combo_display_b`):
//!   the value only, no pointer is kept (SPEC-input-05 §6.1). It resets to "enabled" on session clear.
//! * The stale-moves toggle is set to 1 at the game's menu construction in Training.
//!
//! NOT YET SWITCH-RUN.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use hos_lock::Mutex;
use skyline::hooks::InlineCtx;

use crate::model::cpu::advantage::{format_advantage, Tint, NOTIFICATION_FRAMES};
use crate::model::notify::{Body, Queue, TickOut, DEFAULT_COLOR};
use crate::model::recording::{Phase, NOTICE_HEADER};
use crate::model::sites_pkg4;
use crate::model::state::buff_damage::{self, Outcome, Preset};
use crate::runtime::alloc::HookScope;
use crate::runtime::{published, scene};

static QUEUE: Mutex<Queue> = Mutex::new(Queue::new());
static QUEUE_OWNER: AtomicU64 = AtomicU64::new(0);
static CLEAR_REQUEST: AtomicU64 = AtomicU64::new(0);
static CLEAR_SEEN: AtomicU64 = AtomicU64::new(0);
static PHASE: crate::model::scene::session::PhaseNotice = crate::model::scene::session::PhaseNotice::new();
static PHASE_SEEN: AtomicU64 = AtomicU64::new(0);
static PHASE_DRAW_OWNER: AtomicU64 = AtomicU64::new(0);

/// Only HUD/game threads take QUEUE. Adopt the session under that same lock so
/// an interrupted HUD callback cannot leave notices in a later practice.
fn queue() -> hos_lock::MutexGuard<'static, Queue> {
    let mut queue = QUEUE.lock();
    let owner = scene::PRACTICE.current().map_or(0, scene::Session::serial);
    let clear = CLEAR_REQUEST.load(Ordering::Acquire);
    let reset = CLEAR_SEEN.swap(clear, Ordering::AcqRel) != clear;
    if QUEUE_OWNER.swap(owner, Ordering::AcqRel) != owner || reset {
        queue.clear();
    }
    queue
}

static BOOT_NOTICES: Mutex<crate::model::boot_notices::BootNotices> =
    Mutex::new(crate::model::boot_notices::BootNotices::new());
static STARTUP_PENDING: AtomicBool = AtomicBool::new(true);
/// The writer thread stores `intro_seen` after this process posted the six intro notices.
static INTRO_STORE_DUE: AtomicBool = AtomicBool::new(false);

/// A new process. An install that has already had its first time does not post again.
pub fn arm_intro(file_existed: bool, settings: &crate::model::settings::Settings) {
    *BOOT_NOTICES.lock() = crate::model::boot_notices::BootNotices::for_install(file_existed, settings);
    if crate::model::boot_notices::intro_already_seen(file_existed, settings) {
        STARTUP_PENDING.store(false, Ordering::Release);
    }
}

/// The HUD tick asked for the intro flag to be written. The writer thread reads this.
pub fn intro_store_due() -> bool {
    INTRO_STORE_DUE.load(Ordering::Acquire)
}

pub fn clear_intro_store() {
    INTRO_STORE_DUE.store(false, Ordering::Release);
}

/// Grouped-session trace point. It runs once, when this process posts the six intro notices.
#[no_mangle]
#[inline(never)]
pub extern "C" fn tr_intro_posted_v1() {
    core::hint::black_box(0x494E_5452_u32);
}

/// The frame-advantage notification's title.
const FRAME_ADVANTAGE_HEADER: &str = "Frame Advantage";

/// 0 / 1 as copied from the game, 2 = not seen (enabled).
static COMBO_DISPLAY: scene::Request = scene::Request::new();

/// The game's Combo Display option; enabled unless the game said 0.
pub fn combo_display() -> bool {
    COMBO_DISPLAY.peek(&scene::PRACTICE) != Some(0)
}

fn observe_combo(value: u64) {
    // Values other than 0 and 1 are ignored (SPEC-input-05 §4).
    if value <= 1 {
        if let Some(owner) = scene::receipt().filter(|owner| owner.scene() == crate::model::scene::Scene::Training) {
            COMBO_DISPLAY.post(&scene::PRACTICE, owner, value as u8);
        }
    }
}

/// `combo_display_a`: w20 holds the byte the game just loaded.
#[skyline::hook(offset = sites_pkg4::COMBO_DISPLAY_A_OFFSET, inline)]
pub unsafe fn combo_display_a(ctx: &mut InlineCtx) {
    let _scope = HookScope::enter();
    observe_combo(u64::from(ctx.registers[20].w() & 0xff));
}

/// `combo_display_b`: w8 holds the byte the game is about to store.
#[skyline::hook(offset = sites_pkg4::COMBO_DISPLAY_B_OFFSET, inline)]
pub unsafe fn combo_display_b(ctx: &mut InlineCtx) {
    let _scope = HookScope::enter();
    observe_combo(u64::from(ctx.registers[8].w() & 0xff));
}

/// The stale-moves toggle: `PauseMenu+0xb60` ← 1 right after the game clears it (x22 is the menu).
#[skyline::hook(offset = sites_pkg4::STALE_MOVES_TOGGLE_OFFSET, inline)]
pub unsafe fn stale_moves_toggle(ctx: &mut InlineCtx) {
    let _scope = HookScope::enter();
    let owner = scene::receipt();
    let menu = ctx.registers[22].x() as usize;
    // Diag (package 6, F9 research): remember the pause menu object so Eden can dump it around a No. of CPUs change.
    #[cfg(feature = "diag")]
    crate::runtime::diag_reload::note_pause_menu(menu);
    if menu != 0 && owner.is_some_and(|session| session.scene() == crate::model::scene::Scene::Training && scene::receipt() == Some(session)) {
        ((menu + 0xb60) as *mut u8).write(1);
    }
}

/// Post a notice with a static body.
pub fn post(header: &'static str, body: &'static str, length: u16, color: [u8; 4]) {
    send(Mail::Post(header, body, length, color));
}

/// Post a required notice with a static body: a refusal the player must see, which Combo Display Off does not clear
/// (`Queue::post_required`; CRASH-0900 review R2). False when the mailbox was full and the post was dropped (the
/// caller tries again). Allocation-free; any thread, including a game hook.
pub fn post_required(header: &'static str, body: &'static str, length: u16, color: [u8; 4]) -> bool {
    post_in_session(Mail::PostRequired(header, Body::copied(body), length, color))
}

pub fn post_required_for(origin: scene::Session, header: &'static str, body: &'static str, length: u16, color: [u8; 4]) -> bool {
    scene::PRACTICE.owns(origin) && MAILBOX.post((origin, Mail::PostRequired(header, Body::copied(body), length, color)))
}

/// Publish one role's completed damage preset decision through the notice FIFO.
pub fn damage_preset(cpu: bool, preset: Preset, outcome: Outcome) {
    if let Some(body) = buff_damage::notice(cpu, preset, outcome) {
        send(Mail::PostRequired(buff_damage::NOTICE_HEADER, body, 150, DEFAULT_COLOR));
    }
}

/// Post a plain notice whose body was copied into its fixed buffer (`Body`). Allocation-free; any thread.
pub fn post_body(header: &'static str, body: Body, length: u16, color: [u8; 4]) {
    send(Mail::PostBody(header, body, length, color));
}

/// The standing notice `id` (package 6's Ready and hot-swap notices): created behind the plain notices or
/// updated in place with this text, colour and a full `length`. `body` is copied (at most `BODY_MAX` bytes).
/// Allocation-free; any thread (it goes through the mailbox, see `post`).
pub fn upsert(id: u8, header: &'static str, body: &str, length: u16, color: [u8; 4]) {
    send(Mail::Upsert(id, header, Body::copied(body), length, color));
}

/// The standing notice `id` on screen now, ahead of every other notice (rc.8's speed pop-up while its combo is held). `body`
/// is copied. Allocation-free; any thread (through the mailbox).
pub fn show_now(id: u8, header: &'static str, body: &str, length: u16, color: [u8; 4]) {
    send(Mail::ShowNow(id, header, Body::copied(body), length, color));
}

/// Remove the standing notice `id` (queued or on screen) and its delivery record. Any thread (through the mailbox).
pub fn clear(id: u8) {
    send(Mail::Clear(id));
}

/// The state hook sends only the slot; queue mutation stays on the UI thread.
pub fn saved(slot: usize) {
    send(Mail::Saved(slot));
}

/// What a thread asks of the notification queue. Any thread posts it (the menu worker, the writer thread, package 4's and 6's
/// notifications, a hook); the HUD tick, on the game's UI thread, applies it under `QUEUE` (stream/sync: no thread but the game's
/// takes `QUEUE`).
#[derive(Clone, Copy)]
enum Mail {
    Post(&'static str, &'static str, u16, [u8; 4]),
    PostRequired(&'static str, Body, u16, [u8; 4]),
    Refuse(&'static str, &'static str, u16),
    PostBody(&'static str, Body, u16, [u8; 4]),
    Upsert(u8, &'static str, Body, u16, [u8; 4]),
    ShowNow(u8, &'static str, Body, u16, [u8; 4]),
    Clear(u8),
    Saved(usize),
}

static MAILBOX: hos_lock::Mailbox<(scene::Session, Mail), 16> = hos_lock::Mailbox::new();

fn post_in_session(mail: Mail) -> bool {
    scene::PRACTICE.current().is_some_and(|owner| MAILBOX.post((owner, mail)))
}

fn send(mail: Mail) {
    // A full mailbox drops the request and counts it (`take_dropped`, reported by the HUD tick).
    let _ = post_in_session(mail);
}

/// Apply the posted requests to the queue, in posting order (the HUD tick, under `QUEUE`).
fn take_mail(queue: &mut Queue) {
    MAILBOX.drain(|(owner, mail)| {
        if !scene::PRACTICE.owns(owner) { return; }
        match mail {
        Mail::Post(header, body, length, color) => queue.post_static(header, body, length, color),
        Mail::PostRequired(header, body, length, color) => queue.post_required(header, body, length, color),
        Mail::Refuse(header, text, length) => queue.post_refusal(header, Body::copied(text), length, DEFAULT_COLOR),
        Mail::PostBody(header, body, length, color) => queue.post(header, body, length, color),
        Mail::Upsert(id, header, body, length, color) => queue.upsert(id, header, body, length, color),
        Mail::ShowNow(id, header, body, length, color) => queue.show_now(id, header, body, length, color),
        Mail::Clear(id) => queue.clear_id(id),
        Mail::Saved(slot) => crate::model::boot_notices::saved(queue, slot),
        }
    });
}
/// The standing notice `id` is queued (not yet shown for its whole time, not cleared).
pub fn is_queued(id: u8) -> bool {
    queue().is_queued(id)
}

/// The id of a standing notice that was visible for its whole time, once per delivery.
pub fn take_delivered() -> Option<u8> {
    queue().take_delivered()
}

/// rc.12 (the console's Save and Load of 2026-11-13; "no silent no-ops"): a Save or Load that was asked for and not
/// done logs one release line, and shows its notice unless the press visibly acted elsewhere. Any thread.
pub fn save_state_refused(action: crate::model::state::refused::Action, why: crate::model::state::refused::Refused) {
    crate::runtime::diag_log::diagnostic(format_args!(
        "[TrainingRooms] save_state refused action={} reason={} owners={:#x}",
        action.key(),
        why.key(),
        published::input_owners().bits()
    ));
    if let Some(text) = why.notice(action) {
        send(Mail::Refuse("Save State", text, 150));
    }
}

/// A refusal shown for two seconds in the default colour, in front of a standing notice on screen
/// (`Queue::post_refusal`), which returns afterward.
pub fn refuse(text: &'static str) {
    send(Mail::Refuse("Input Recording", text, 120));
}

/// The recorder changed phase: replace its message (once per phase change, SPEC-input-05 §6.2).
/// Playback's notice lasts `playback_frames`; the other phases one second each, re-posted by the
/// recorder only when the phase changes (the queue shows the last one drawn until the next).
pub fn post_phase(origin: scene::Session, phase: Phase, playback_frames: u16, force: bool) {
    PHASE.post(&scene::PRACTICE, origin, phase as u8, playback_frames, force);
}

fn published_phase(value: u8) -> Phase {
    [Phase::Lockout, Phase::Standby, Phase::Recording, Phase::Playback]
        .into_iter().find(|phase| *phase as u8 == value).unwrap_or(Phase::Idle)
}

#[cfg(feature = "diag")]
pub(super) fn recorder_phase() -> Phase {
    scene::PRACTICE.current().and_then(|origin| PHASE.latest(&scene::PRACTICE, origin))
        .map_or(Phase::Idle, |(_, value, _, _)| published_phase(value))
}

fn take_phase(queue: &mut Queue, origin: scene::Session) {
    let Some((event, value, frames, notify)) = PHASE.latest(&scene::PRACTICE, origin) else { return };
    if PHASE_SEEN.swap(event, Ordering::AcqRel) == event { return; }
    if PHASE_DRAW_OWNER.swap(origin.serial(), Ordering::AcqRel) != origin.serial() && !notify { return; }
    let phase = published_phase(value);
    queue.clear_header(NOTICE_HEADER);
    if let Some((body, color)) = phase.notice() {
        let length = if phase == Phase::Playback { frames } else { 60 };
        queue.post_static(NOTICE_HEADER, body, length, color);
    }
}

/// A same-practice roster clear precedes the next read or write of the HUD queue.
pub fn session_clear(origin: scene::Session) {
    let Some(_dispatch) = scene::PRACTICE.reset_dispatch(origin) else { return };
    PHASE.post(&scene::PRACTICE, origin, Phase::Idle as u8, 0, true);
    CLEAR_REQUEST.fetch_add(1, Ordering::AcqRel);
    COMBO_DISPLAY.clear_for(origin);
}

/// The Combo Display copy is forgotten (reads as enabled again) without touching the queue: a scene boundary of the lobby practice
/// (package 6; the waiting room has no Combo Display option, so a value copied in Training must not hide its notices).
pub fn reset_combo_display() {
    COMBO_DISPLAY.clear();
}

/// One HUD tick. `menu_open` is the plugin menu's flag (package 5; the owner bit meanwhile).
pub fn hud_tick(hud_ready: bool) -> TickOut {
    let menu_open = published::input_owners().contains(crate::model::input_delay::Owners::MENU);
    // Read published values before taking either UI-owned queue lock. The INI's
    // two menu shortcuts are independently published atomics.
    let origin = scene::PRACTICE.current();
    let needs_startup = hud_ready && origin.is_some() && STARTUP_PENDING.load(Ordering::Acquire);
    let startup_chords = if needs_startup {
        published::live().map(|live| {
            let [first, second] = super::chords::shortcuts();
            crate::model::chords::ChordSet {
                shortcuts: crate::model::menu_shortcuts::MenuShortcuts::new(first, second),
                ..live.chords
            }
        })
    } else { None };
    let out = {
        let mut queue = queue();
        if needs_startup && origin.is_some_and(|owner| scene::PRACTICE.owns(owner))
            && BOOT_NOTICES.lock().post_once(hud_ready, startup_chords, &mut queue) {
            STARTUP_PENDING.store(false, Ordering::Release);
            INTRO_STORE_DUE.store(true, Ordering::Release);
            tr_intro_posted_v1();
        }
        if let Some(owner) = origin.filter(|owner| QUEUE_OWNER.load(Ordering::Acquire) == owner.serial()) {
            take_phase(&mut queue, owner);
        }
        take_mail(&mut queue);
        // Waiting practice has no Combo Display option. A value observed in a
        // previous native Training scene must not clear its notifications.
        queue.tick(!scene::is_native_training() || combo_display(), menu_open)
    };
    #[cfg(feature = "diag")]
    {
        static LAST_VISIBLE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(2);
        if LAST_VISIBLE.swap(u8::from(out.visible), Ordering::AcqRel) != u8::from(out.visible) {
            crate::runtime::diag_log::diagnostic(format_args!("[TrainingRooms] notice_visible={} menu_open={menu_open}", out.visible));
        }
    }
    out
}

/// The plugin's layout was registered again: the notice showing is written to the panes again.
pub fn on_layout_registered() {
    queue().on_layout_registered();
}

/// The frame-advantage notification (SPEC-cpu-07 §2): it clears every other notification, then shows the signed
/// number for 60 frames in its colour class.
pub fn post_frame_advantage(advantage: i32) {
    let Some(owner) = scene::PRACTICE.current() else { return };
    let mut text = [0u8; 12];
    let len = format_advantage(advantage, &mut text);
    let (r, g, b, a) = Tint::of(advantage).rgba();
    let mut queue = queue();
    if !scene::PRACTICE.owns(owner) { return; }
    queue.clear();
    queue.post(FRAME_ADVANTAGE_HEADER, Body::copied(std::str::from_utf8(&text[..len]).unwrap_or("")), NOTIFICATION_FRAMES as u16, [r, g, b, a]);
}
