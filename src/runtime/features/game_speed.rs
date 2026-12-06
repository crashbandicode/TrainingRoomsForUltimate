//! The game speed bind (rc.8, `docs/design/rc8-binds.md`), the Switch half. The rules are `model::game_speed`; every
//! address used here has a seam row (`native_seams::rows_game_speed`, group `game_speed`), compared once at boot. No hook
//! of its own:
//! - P1's poll (`chords::on_poll`, a game thread) runs the hold: it opens the pop-up at the current speed, steps it and
//!   closes it. A Training step is handed to the UI tick; a lobby step sets the lobby's wanted speed. Atomics only.
//! - Training: `hud_draw`'s `info_training` tick (the UI job thread) stores `PauseMenu+0xb54` and calls
//!   `0x1bbbd30(menu, value, menu+0x538)`, the menu setter's own path for an unchanged value. The game applies the menu's
//!   speed only on the pause/resume side, so P1's next poll (a game thread) then does the apply's own writes to the
//!   Training mode object, the slow table and the rate words (`training_apply`, QCF's Q4).
//! - The waiting-room practice: Player 1's frame step (`lobby::frame`) keeps one slot of the game's slow table (1/2,
//!   1/4, and 2/3's paced slot). The practice's teardown (the session clear on its P1's destroy, its exit, a scene
//!   change) frees it with a write, only in the table it was taken from and only while the slot is still ours; a match
//!   found shows no busy edge first.
//! - rc.8 R2 (`model::lobby_speed`): the waiting area's update (`lobby::lobby_speed`'s hook, after the update's slow step
//!   and scheduler pass) paces 2/3's slot and runs x1.5's extra world step. Both run only while the practice is live
//!   (Player 1's frame arms it, the same teardown disarms it before the native teardown), and neither writes the update
//!   rate words: those are Training's alone.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use crate::engine::seams::native_fields as field;
use crate::model::game_speed::{self as rules, hud, mode, native, table, Bytes, HoldEvent, LobbyNow, LobbySlot, ModeApply, Place, Speed};
use crate::model::lobby_speed::{self as lobby_rules, Cadence, LobbyPlan, PassNow};
use crate::model::input_delay::Owners;
use crate::model::notify::DEFAULT_COLOR;
use crate::runtime::features::{native_loan::{BorrowAccess, Word}, notices};
use crate::runtime::{game, published, scene};

/// `main`'s base once every row passed the authoritative gate at boot, else 0: the only base this module forms an
/// address with.
static BASE: AtomicUsize = AtomicUsize::new(0);

fn base() -> Option<usize> {
    Some(BASE.load(Ordering::Acquire)).filter(|base| *base != 0)
}

// Native slots are tracked individually; a slot changed by another owner is never restored.
static TRAINING_SLOTS: [Word; table::SLOTS] = [const { Word::new() }; table::SLOTS];
static RATE: Word = Word::new();
static UPDATES: Word = Word::new();
static STEP: Word = Word::new();
static PAUSE: Word = Word::new();
static FLAG: Word = Word::new();
static APPLIED: Word = Word::new();
static SLOT: Word = Word::new();
static MENU_SPEED: Word = Word::new();
static MENU_ACCESS: BorrowAccess = BorrowAccess::new();
static SIM_ACCESS: BorrowAccess = BorrowAccess::new();

/// Record only the slots the speed rules actually write.
struct TrackedTable<'a> { native: NativeTable, loans: &'a [Word; table::SLOTS] }

impl Bytes for TrackedTable<'_> {
    fn get(&self, at: usize) -> u8 { self.native.get(at) }
    fn set(&mut self, at: usize, value: u8) {
        let slot = (table::SLOTS_AT..table::SLOTS_AT + table::SLOTS * 2).contains(&at)
            .then(|| (at - table::SLOTS_AT) / 2);
        if let Some(slot) = slot {
            let address = self.native.0 + table::SLOTS_AT + 2 * slot;
            let word = address as *const u16;
            let before = unsafe { word.read_volatile() };
            self.native.set(at, value);
            self.loans[slot].remember(address, u32::from(before), u32::from(unsafe { word.read_volatile() }));
        } else { self.native.set(at, value); }
    }
}

unsafe fn release_slots(loans: &[Word; table::SLOTS], table: usize) {
    let mut changed = false;
    for (slot, loan) in loans.iter().enumerate() {
        let at = if table == 0 { 0 } else { table + table::SLOTS_AT + 2 * slot };
        let restored = loan.restore(at, || u32::from((at as *const u16).read_volatile()), |original| {
            (at as *mut u16).write_volatile(original as u16);
        });
        changed |= restored;
    }
    if changed { NativeTable(table).set(table::DIRTY_AT, 1); }
}

unsafe fn step_flag(base: usize) -> usize {
    field::child(base, native::STEP_FLAG).and_then(|holder| field::read::<usize>(holder, 8))
        .filter(|at| *at != 0 && *at < field::USER_ADDRESS_END).unwrap_or(0)
}

unsafe fn release_menu(base: usize, origin: scene::Session) {
    let at = if MENU_SPEED.held() && scene::is_native_training()
        && scene::can_return_to(origin) {
        pause_menu(base).map_or(0, |menu| menu + rules::SPEED_FIELD)
    } else { 0 };
    MENU_SPEED.restore(at, || (at as *const u32).read_volatile(), |original| (at as *mut u32).write_volatile(original));
}

unsafe fn release_training(base: usize, origin: scene::Session) {
    let training = scene::is_native_training() && scene::can_return_to(origin);
    let mode = if training && (SLOT.held() || APPLIED.held()) { mode_object(base).unwrap_or(0) } else { 0 };
    let addr = |owner: usize, offset| if owner == 0 { 0 } else { owner + offset };
    for (loan, at) in [(&RATE, base + native::RATE_CODE), (&UPDATES, base + native::UPDATE_RATE),
        (&APPLIED, addr(mode, mode::APPLIED))] {
        loan.restore(at, || (at as *const u32).read_volatile(), |original| (at as *mut u32).write_volatile(original));
    }
    for (loan, at) in [(&SLOT, addr(mode, mode::SLOT)), (&FLAG, if FLAG.held() && training { step_flag(base) } else { 0 })] {
        loan.restore(at, || u32::from((at as *const u8).read_volatile()), |original| (at as *mut u8).write_volatile(original as u8));
    }
    for (loan, offset) in [(&STEP, native::STEP_BITS), (&PAUSE, native::PAUSED)] {
        let at = (base + offset) as *mut u32;
        loan.restore(at as usize, || at.read_volatile() & mode::STEP_BIT,
            |original| at.write_volatile((at.read_volatile() & !mode::STEP_BIT) | original));
    }
    let table = if training && TRAINING_SLOTS.iter().any(Word::held) { slow_table(base) } else { 0 };
    release_slots(&TRAINING_SLOTS, table);
}

/// The Training value the bind asked for, 0 when none is pending (the UI tick takes it).
static TRAINING_WANTED: scene::Request = scene::Request::new();
/// The Training value the UI tick wrote into the menu, 0 when none: P1's poll applies it (`training_apply`).
static MODE_PENDING: scene::Request = scene::Request::new();
/// The speed the open pop-up shows, 0 while closed: the next step goes from it.
static SHOWN: AtomicU32 = AtomicU32::new(0);
/// Player 1's controller style at its last poll (`on_hold`), 0 before the first: the label's glyph style comes from it.
static STYLE: AtomicU32 = AtomicU32::new(0);
/// The label's rows (`rules::LABEL_ROWS`) passed at boot: 1 Frame's text call is lent Player 1's glyph style only then.
static LABEL: AtomicBool = AtomicBool::new(false);
/// The waiting-room practice's speed; x1 at each new practice session.
static LOBBY_WANTED: scene::Request = scene::Request::new();

fn lobby_wanted() -> Speed {
    LOBBY_WANTED.peek(&scene::PRACTICE).and_then(|v| Speed::from_value(u32::from(v))).unwrap_or(Speed::X1)
}
/// The lobby's slot: Player 1's frame and the waiting area's update (game threads), `try_lock`.
static LOBBY: hos_lock::Mutex<LobbySlot> = hos_lock::Mutex::new(LobbySlot::new());
/// The practice is live: Player 1's frame in the practice arms it, `session_clear` (the practice's teardown) disarms it.
/// The waiting area's update paces and steps only while it is set.
static LOBBY_LIVE: AtomicU64 = AtomicU64::new(0);
/// x1.5's every-other-update cadence: the waiting area's update only (one game thread), `try_lock`.
static CADENCE: hos_lock::Mutex<Cadence> = hos_lock::Mutex::new(Cadence::new());

/// rc.15: 1 Frame's rows (`lobby_speed::FRAME_ROWS`) all passed at boot: the bind offers 1 Frame and the lobby's entry
/// hold is installed only then.
static ONE_FRAME: AtomicBool = AtomicBool::new(false);
/// rc.15: 1 Frame's step input in the lobby (`lobby_rules::FrameStep` as bits): Player 1's poll counts, the entry hold
/// uses a due step up.
static FRAME_STEP: scene::Request = scene::Request::new();

/// The speed bind's rows all passed at boot (`lobby_speed` hooks only then).
pub(crate) fn installed() -> bool {
    base().is_some()
}

/// rc.15: 1 Frame is offered (its rows and the bind's passed at boot).
pub(crate) fn one_frame() -> bool {
    installed() && ONE_FRAME.load(Ordering::Acquire)
}

/// Once from `lobby::init`: compare every row; the bind does nothing unless all passed, and offers 1 Frame only when
/// its own rows passed too.
pub(crate) fn init() {
    let rows = crate::runtime::seams::seam_install::gate("game_speed", &rules::SEAM_ROWS, false);
    if rows {
        BASE.store(game::text_base(), Ordering::Release);
    }
    let frame = crate::runtime::seams::seam_install::gate("speed_frame", &lobby_rules::FRAME_ROWS, false);
    ONE_FRAME.store(frame, Ordering::Release);
    let label = crate::runtime::seams::seam_install::gate("speed_label", &rules::LABEL_ROWS, false);
    LABEL.store(label, Ordering::Release);
    crate::engine::compat::logging::diagnostic(format_args!("[TrainingRooms] game_speed installed={rows} one_frame={frame} label={label}"));
}

/// Training's pause menu, or `None` while its chain is not readable.
///
/// # Safety
/// Native Training on a game thread: the chain is the one the game's own apply and HUD read there.
unsafe fn pause_menu(base: usize) -> Option<usize> {
    let root = field::read::<usize>(base, native::TRAINING_ROOT)?;
    field::chain(root, &native::PANEL_CHAIN)
}

fn place_of(scene: crate::model::scene::Scene) -> Place {
    match scene {
        crate::model::scene::Scene::Training => Place::Training,
        crate::model::scene::Scene::Lobby => Place::Lobby,
    }
}

fn place() -> Option<Place> { scene::receipt().map(|s| place_of(s.scene())) }

/// The game's speed now (Input Delay counts game frames): Training's menu value, the waiting room's practice speed,
/// else x1. P1's poll, the game's input thread.
pub(crate) fn current() -> Speed {
    match (base(), place()) {
        // SAFETY: native Training on the game's input thread (`place`), as `on_hold` reads it.
        (Some(base), Some(Place::Training)) => unsafe { pause_menu(base) }
            .and_then(|menu| unsafe { field::read::<u32>(menu, rules::SPEED_FIELD) })
            .and_then(Speed::from_value),
        (Some(_), Some(Place::Lobby)) => Some(lobby_wanted()),
        _ => None,
    }
    .unwrap_or(Speed::X1)
}

fn show(speed: Speed, style: u32) {
    notices::show_now(rules::POPUP_ID, rules::POPUP_HEADER, rules::popup_body(speed, style).as_str(), rules::POPUP_FRAMES, DEFAULT_COLOR);
}

/// What P1's poll did to the hold (`chords::on_poll`, after the detector let go of its lock). `style` is P1's controller
/// style (the pop-up's glyphs). Atomics and the notice mailbox only.
pub(crate) fn on_hold(event: HoldEvent, style: u32) {
    STYLE.store(style, Ordering::Relaxed);
    if event == HoldEvent::Idle || event == HoldEvent::Held {
        return;
    }
    if event == HoldEvent::Closed {
        let shown = SHOWN.swap(0, Ordering::AcqRel);
        if shown != 0 {
            notices::clear(rules::POPUP_ID);
        }
        #[cfg(feature = "diag")]
        if let Some(speed) = Speed::from_value(shown) {
            crate::runtime::diag_log::diagnostic(format_args!("[GameSpeed] popup close speed={}", speed.label()));
        }
        return;
    }
    let (Some(base), Some(origin)) = (base(), scene::receipt()) else { return };
    let place = place_of(origin.scene());
    match event {
        HoldEvent::Opened => {
            let current = match place {
                // SAFETY: native Training on the game's input thread (`place`).
                Place::Training => unsafe { pause_menu(base) }
                    .and_then(|menu| unsafe { field::read::<u32>(menu, rules::SPEED_FIELD) })
                    .and_then(Speed::from_value),
                Place::Lobby => Some(lobby_wanted()),
            }
            .unwrap_or(Speed::X1);
            SHOWN.store(current.value(), Ordering::Release);
            show(current, style);
            #[cfg(feature = "diag")]
            crate::runtime::diag_log::diagnostic(format_args!("[GameSpeed] popup open place={place:?} speed={}", current.label()));
        }
        HoldEvent::Step(dir) => {
            let Some(current) = Speed::from_value(SHOWN.load(Ordering::Acquire)) else { return };
            let next = rules::step(place.offered(one_frame()), current, dir);
            SHOWN.store(next.value(), Ordering::Release);
            match place {
                Place::Training => TRAINING_WANTED.post(&scene::PRACTICE, origin, next.value() as u8),
                Place::Lobby => {
                    LOBBY_WANTED.post(&scene::PRACTICE, origin, next.value() as u8);
                    if LobbyPlan::of(next) == LobbyPlan::Hold {
                        // rc.15: the slot of the speed before goes now (Player 1's frame, which would free it, doesn't
                        // run while the world is held); the hold starts once its slow period has ended.
                        FRAME_STEP.clear();
                        release_lobby_slot(origin);
                    }
                }
            }
            show(next, style);
            #[cfg(feature = "diag")]
            crate::runtime::diag_log::diagnostic(format_args!("[GameSpeed] step place={place:?} dir={dir:?} speed={}", next.label()));
        }
        HoldEvent::Idle | HoldEvent::Held | HoldEvent::Closed => {}
    }
}

/// `info_training`'s tick (`hud_draw::draw`, the UI job thread): the wanted Training speed is written the native way.
///
/// # Safety
/// The UI job thread inside the `info_training` tick.
pub(crate) unsafe fn training_tick(origin: scene::Session) {
    if scene::receipt() != Some(origin) { return; }
    let Some(code) = TRAINING_WANTED.peek(&scene::PRACTICE) else { return };
    let wanted = u32::from(code);
    let Some(base) = base() else { return };
    let Some(_borrow) = MENU_ACCESS.enter(|| release_menu(base, origin)) else { return };
    if place() != Some(Place::Training) {
        TRAINING_WANTED.take_if(&scene::PRACTICE, |v| v == code && scene::PRACTICE.owns(origin));
        return;
    }
    let Some(menu) = pause_menu(base) else { return };
    let current = field::read_unchecked::<u32>(menu, rules::SPEED_FIELD);
    let pause_open = published::input_owners().contains(Owners::VANILLA_PAUSE);
    let Some(write) = rules::training_write(wanted, current, pause_open) else {
        // The game's menu is open (it owns the pane: the next tick after it closes), or there is nothing to write.
        if !pause_open {
            TRAINING_WANTED.take_if(&scene::PRACTICE, |v| v == code && scene::PRACTICE.owns(origin));
        }
        return;
    };
    // A newer step since the load: the next tick writes that one.
    if TRAINING_WANTED.take_if(&scene::PRACTICE, |v| v == code && scene::PRACTICE.owns(origin)).is_none() {
        return;
    }
    if scene::receipt() != Some(origin) { return; }
    MENU_SPEED.remember(menu + write.field, current, write.value);
    field::write_unchecked::<u32>(menu, write.field, write.value);
    // SAFETY: `game_speed.speed_text` passed its guard: `0x1bbbd30(menu, value, pane)`, as the setter calls it.
    let text: unsafe extern "C" fn(usize, u32, usize) = std::mem::transmute(base + native::SPEED_TEXT_FN);
    // 1 Frame's label names the step button from the menu's glyph style, which the game sets only when its own menu opens
    // (`speed_label.*`): lend it Player 1's for this call and put back what the game had.
    let menu_live = || scene::receipt() == Some(origin) && pause_menu(base) == Some(menu);
    if !menu_live() { return; }
    let lend = rules::label_lend(write.value, STYLE.load(Ordering::Relaxed), LABEL.load(Ordering::Acquire));
    let kept = lend.map(|glyph| {
        let kept = field::read_unchecked::<u32>(menu, rules::GLYPH_STYLE);
        field::write_unchecked::<u32>(menu, rules::GLYPH_STYLE, glyph);
        (kept, glyph)
    });
    if menu_live() { text(menu, write.value, menu + write.text_pane); }
    if let Some((kept, lent)) = kept {
        if scene::is_native_training() && scene::can_return_to(origin) && pause_menu(base) == Some(menu)
            && field::read::<u32>(menu, rules::GLYPH_STYLE) == Some(lent) {
            field::write_unchecked::<u32>(menu, rules::GLYPH_STYLE, kept);
        }
    }
    if !menu_live() { return; }
    hud_icon(base, menu, write.value, origin);
    MODE_PENDING.post(&scene::PRACTICE, origin, write.value as u8);
    #[cfg(feature = "diag")]
    crate::runtime::diag_log::diagnostic(format_args!("[GameSpeed] training write value={} was={current}", write.value));
}

/// The HUD's speed indicator after a closed-menu step: the game shows and hides it only in its menu state
/// (`game_speed.hud_state`), so the step runs that refresh itself (`rules::hud_icon`): `in_speed` or `out_speed` on the
/// pause menu and the HUD's shown flag to match.
///
/// # Safety
/// The UI job thread inside the `info_training` tick (after the holder's animation update), `menu` the pause menu the
/// write went to.
unsafe fn hud_icon(base: usize, menu: usize, value: u32, origin: scene::Session) {
    let current_hud = || {
        if scene::receipt() != Some(origin) { return None; }
        let hud = field::read::<usize>(base, native::TRAINING_ROOT).and_then(|root| field::chain(root, &native::HUD_CHAIN))?;
        (field::chain(hud, &native::PANEL_CHAIN[native::HUD_CHAIN.len()..]) == Some(menu)).then_some(hud)
    };
    let Some(hud) = current_hud() else { return };
    let Some(shown) = field::read::<u8>(hud, hud::SHOWN) else { return };
    let Some(icon) = rules::hud_icon(value, shown != 0) else { return };
    // SAFETY: `game_speed.anim_play` passed its guard: `0x377aee0(anim, rate)`, as the refresh calls it.
    let play: unsafe extern "C" fn(usize, f32) = std::mem::transmute(base + native::ANIM_PLAY_FN);
    if current_hud() != Some(hud) { return; }
    play(menu + icon.anim, 1.0);
    if current_hud() != Some(hud) || field::read::<u8>(hud, hud::SHOWN) != Some(shown) { return; }
    field::write_unchecked::<u8>(hud, hud::SHOWN, u8::from(icon.shown));
    #[cfg(feature = "diag")]
    crate::runtime::diag_log::diagnostic(format_args!("[GameSpeed] hud icon value={value} shown={shown}->{}", u8::from(icon.shown)));
}

/// P1's poll (`chords::on_poll`, a game thread: the one the game recomputes the slow table on), after the UI tick wrote
/// a value into the menu: the game's speed code for that change, done here because the game runs it only on the
/// pause/resume side. With the game's pause menu open the menu's own apply runs instead; the value waits.
pub(crate) fn training_apply() {
    let Some(origin) = scene::receipt() else { return };
    let Some(code) = MODE_PENDING.peek(&scene::PRACTICE) else { return };
    let wanted = u32::from(code);
    let Some(base) = base() else { return };
    let Some(_borrow) = SIM_ACCESS.enter(|| unsafe { release_training(base, origin) }) else { return };
    if place() != Some(Place::Training) {
        MODE_PENDING.take_if(&scene::PRACTICE, |v| v == code && scene::PRACTICE.owns(origin));
        return;
    }
    if published::input_owners().contains(Owners::VANILLA_PAUSE) {
        return;
    }
    if MODE_PENDING.take_if(&scene::PRACTICE, |v| v == code && scene::PRACTICE.owns(origin)).is_none() {
        return;
    }
    // SAFETY: native Training on P1's poll, a game thread; every address is formed from a row that passed at boot.
    let outcome = unsafe { apply_now(origin, base, wanted) };
    // A skip that may clear by itself (the battle's objects not yet there, state 11) keeps the value for the next poll,
    // unless a newer one came meanwhile (worker B's R8 finding: a skipped apply waited for the next pause). The log says
    // each skip once.
    let repeat = match outcome {
        Ok(_) => {
            LAST_SKIP.store(0, Ordering::Relaxed);
            false
        }
        Err(why) => {
            if RETRIED.contains(&why) {
                MODE_PENDING.post_if_empty(&scene::PRACTICE, origin, code);
            }
            let key = wanted << 8 | RETRIED.iter().position(|r| *r == why).map_or(0xff, |i| i as u32);
            LAST_SKIP.swap(key, Ordering::Relaxed) == key
        }
    };
    #[cfg(feature = "diag")]
    match outcome {
        Err(_) if repeat => {}
        Ok((applied, slot, done)) => crate::runtime::diag_log::diagnostic(format_args!(
            "[GameSpeed] training apply value={} was={applied} slot={slot:#x}->{:#x} freed={:?} code={} updates={} thread={:#x}",
            done.value,
            done.slot,
            done.freed,
            done.code,
            done.updates,
            // SAFETY: reads the calling thread's own object pointer; nothing is written.
            unsafe { skyline::nn::os::GetCurrentThread() } as usize
        )),
        Err(why) => crate::runtime::diag_log::diagnostic(format_args!(
            "[GameSpeed] training apply skipped value={wanted} why={why} retry={}",
            RETRIED.contains(&why)
        )),
    }
    #[cfg(not(feature = "diag"))]
    let _ = (outcome, repeat);
}

/// The skips `training_apply` retries on the next poll: the battle's objects or the slow table not there yet, the state
/// the game itself applies 0 in. The others end the value: it is no longer the menu's, or it is applied already.
const RETRIED: [&str; 4] = ["no menu", "state 11", "no mode object", "no slow table"];
/// The last skip logged, `value << 8 | reason`, 0 after an apply: each skip is logged once.
static LAST_SKIP: AtomicU32 = AtomicU32::new(0);

/// The Training mode object (`FUN_0155a000`'s x25), found the way the game finds it on every update
/// (`rules::registry_find` over `[[main+0x52c3910]]`, key `0x1022590708`), and only when its vtable is Training's.
///
/// # Safety
/// Native Training on a game thread: the registry is the battle's own.
unsafe fn mode_object(base: usize) -> Option<usize> {
    let map = field::child(base, native::REGISTRY).and_then(|holder| field::child(holder, 0))?;
    // SAFETY: a word of the battle's registry, bucket array or one of its nodes, as `FUN_015435c0` reads it.
    let read = |at: usize| if field::object(at) { unsafe { field::read::<u64>(at, 0) } } else { None };
    let object = rules::registry_find(map, mode::KEY, &read)? as usize;
    (field::object(object) && field::read::<usize>(object, 0) == Some(base + native::MODE_VTABLE)).then_some(object)
}

/// The state in which the game's speed code reads 0 instead of the menu (`[[main+0x532f8b0]+8]`: `+0x138` set and byte
/// `+0x2b8 == 11`).
///
/// # Safety
/// Native Training on a game thread.
unsafe fn state_off(base: usize) -> bool {
    let Some(inner) = field::child(base, native::STATE).and_then(|state| field::child(state, 8)) else { return false };
    field::read::<u32>(inner, mode::STATE_SET).is_some_and(|set| set != 0)
        && field::read::<u8>(inner, mode::STATE_KIND) == Some(mode::STATE_OFF)
}

/// The apply's step clears (`.155b5f0`–`.155b62c`): bit 2 of `main+0x52b92ec` once its static guard is set, and for a
/// value other than 1 Frame the byte at `[[main+0x53398d8]+8]`.
///
/// # Safety
/// Native Training on a game thread.
unsafe fn step_clear(base: usize, value: u32) {
    if field::read::<u8>(base, native::STEP_GUARD).is_some_and(|guard| guard & 1 != 0) {
        let bits = field::read_unchecked::<u32>(base, native::STEP_BITS);
        STEP.remember(base + native::STEP_BITS, bits & mode::STEP_BIT, 0);
        field::write_unchecked::<u32>(base, native::STEP_BITS, bits & !mode::STEP_BIT);
    }
    if value != Speed::OneFrame.value() {
        // A byte pointer: any alignment.
        let flag = field::child(base, native::STEP_FLAG).and_then(|holder| field::read::<usize>(holder, 8));
        if let Some(flag) = flag.filter(|at| *at != 0 && *at < field::USER_ADDRESS_END) {
            FLAG.remember(flag, u32::from(field::read_unchecked::<u8>(flag, 0)), 0);
            field::write_unchecked::<u8>(flag, 0, 0);
        }
    }
}

/// The writes of the game's speed code for `wanted` (`rules::mode_apply`), in its order: the slot bytes, the applied
/// value and the slot index, the step clears, the rate code and update rate; the table's dirty byte last. Returns the
/// value applied before and the slot it held.
///
/// # Safety
/// Native Training on a game thread (P1's poll), the game's pause menu closed.
unsafe fn apply_now(origin: scene::Session, base: usize, wanted: u32) -> Result<(u32, u8, ModeApply), &'static str> {
    let speed = Speed::from_value(wanted).ok_or("value")?;
    let menu = pause_menu(base).ok_or("no menu")?;
    if field::read::<u32>(menu, rules::SPEED_FIELD) != Some(wanted) {
        return Err("menu changed");
    }
    if state_off(base) {
        return Err("state 11");
    }
    let object = mode_object(base).ok_or("no mode object")?;
    let slow_at = slow_table(base);
    if !field::object(slow_at) {
        return Err("no slow table");
    }
    let applied = field::read_unchecked::<u32>(object, mode::APPLIED);
    let slot = field::read_unchecked::<u8>(object, mode::SLOT);
    let mut slow = TrackedTable { native: NativeTable(slow_at), loans: &TRAINING_SLOTS };
    if scene::receipt() != Some(origin) { return Err("session ended"); }
    let done = rules::mode_apply(speed, applied, slot, &mut slow).ok_or("applied already")?;
    APPLIED.remember(object + mode::APPLIED, applied, done.value);
    SLOT.remember(object + mode::SLOT, u32::from(slot), u32::from(done.slot));
    RATE.remember(base + native::RATE_CODE, field::read_unchecked(base, native::RATE_CODE), done.code);
    UPDATES.remember(base + native::UPDATE_RATE, field::read_unchecked(base, native::UPDATE_RATE), done.updates);
    field::write_unchecked::<u32>(object, mode::APPLIED, done.value);
    field::write_unchecked::<u8>(object, mode::SLOT, done.slot);
    step_clear(base, done.value);
    field::write_unchecked::<u32>(base, native::RATE_CODE, done.code);
    field::write_unchecked::<u32>(base, native::UPDATE_RATE, done.updates);
    if done.dirty {
        slow.set(table::DIRTY_AT, 1);
    }
    // rc.15: away from 1 Frame while Training's step pause holds the game, resume it as the mode object's own step does
    // (`speed_frame.step_run`): request bit 2 is clear (the step clear above), and the pause sync copies it in.
    if ONE_FRAME.load(Ordering::Acquire) && rules::resumes_the_step_pause(speed, field::read_unchecked::<u32>(base, native::PAUSED)) {
        // SAFETY: `speed_frame.pause_sync` passed its guard: `FUN_00555da0()`, as `.1556b84` calls it on a game thread.
        let sync: unsafe extern "C" fn() = std::mem::transmute(base + native::PAUSE_SYNC_FN);
        let before = field::read_unchecked::<u32>(base, native::PAUSED) & mode::STEP_BIT;
        sync();
        PAUSE.remember(base + native::PAUSED, before, field::read_unchecked::<u32>(base, native::PAUSED) & mode::STEP_BIT);
    }
    Ok((applied, slot, done))
}

/// The slow table in game memory (`*(main+0x52c3610)`), byte by byte.
struct NativeTable(usize);

impl Bytes for NativeTable {
    fn get(&self, at: usize) -> u8 {
        // SAFETY: `at` < `table::SIZE` inside the live table the global holds (read on this frame).
        unsafe { ((self.0 + at) as *const u8).read_volatile() }
    }
    fn set(&mut self, at: usize, value: u8) {
        // SAFETY: as `get`; the game's own apply writes these bytes on the same table.
        unsafe { ((self.0 + at) as *mut u8).write_volatile(value) }
    }
}

/// The slow table's global now, 0 without one.
fn slow_table(base: usize) -> usize {
    // SAFETY: a `.bss` word of main (`game_speed.rate_request` reads it there).
    unsafe { field::read::<usize>(base, native::SLOW_TABLE) }.unwrap_or(0)
}

/// A teardown release that found `LOBBY` taken (`release_lobby_slot`): the next `lobby_frame` makes it.
static LOBBY_ACCESS: BorrowAccess = BorrowAccess::new();
static RELEASE_PENDING: scene::Request = scene::Request::new();

/// Player 1's frame, in every scene (`lobby::frame`): the waiting-room practice's slot. Outside the practice it writes
/// nothing: a slot record left there is dropped (design §3.8; worker B's R8 finding: a match's table can reuse the
/// practice table's block and hold the game's own `{1, N}` at the same slot).
pub(crate) fn lobby_frame(session: scene::Session) {
    let Some(base) = base() else { return };
    if session.scene() != crate::model::scene::Scene::Lobby || scene::receipt() != Some(session) { return; }
    let Some(_borrow) = LOBBY_ACCESS.enter(|| return_lobby_slot(session)) else { return };
    let Some(mut keeper) = LOBBY.try_lock() else { return };
    if scene::receipt() != Some(session) { return; }
    let pending = keeper.owner() == Some(session) && RELEASE_PENDING.take_for(&scene::PRACTICE, session).is_some();
    keeper.bind(Some(session));
    LOBBY_LIVE.store(session.serial(), Ordering::Release);
    if scene::receipt() != Some(session) { return; }
    let table = slow_table(base);
    let mut native = NativeTable(table);
    let bytes: Option<&mut dyn Bytes> = if field::object(table) { Some(&mut native) } else { None };
    let wanted = lobby_wanted();
    let step = if pending {
        if scene::receipt() != Some(session) || slow_table(base) != table { return; }
        keeper.release(table, bytes)
    } else {
        let now = LobbyNow { in_practice: true, ui_busy: crate::runtime::lobby::training::lobby::native_ui_busy(), table };
        if scene::receipt() != Some(session) || slow_table(base) != table { return; }
        keeper.step(wanted, now, bytes)
    };
    drop(keeper);
    #[cfg(feature = "diag")]
    if step != rules::LobbyStep::Nothing {
        crate::runtime::diag_log::diagnostic(format_args!(
            "[GameSpeed] lobby {step:?} wanted={} pending={pending}",
            wanted.label()
        ));
    }
    #[cfg(not(feature = "diag"))]
    let _ = step;
}

/// The slow state's byte at `at` (`model::lobby_speed::native`).
///
/// # Safety
/// `base` is main's base with `lobby_speed.slow_step` guarded: `.bss` bytes of main the slow step reads every update.
unsafe fn slow_byte(base: usize, at: usize) -> u8 {
    field::read_unchecked::<u8>(base + lobby_rules::native::SLOW_STATE, at)
}

/// The waiting area's update (`lobby::lobby_speed`'s hook: the main thread, after this update's slow step and
/// scheduler pass): 2/3's pace and x1.5's extra world step, only while the practice is live.
///
/// # Safety
/// The hook's thread and moment; every `lobby_speed` row passed (the hook is installed only then).
pub(crate) unsafe fn lobby_update() {
    let Some(base) = base() else { return };
    // Only in the practice, as every lobby write (`lobby_frame`; worker B's R8 finding).
    let Some(origin) = scene::receipt() else { return };
    if origin.scene() != crate::model::scene::Scene::Lobby || LOBBY_LIVE.load(Ordering::Acquire) != origin.serial() {
        return;
    }
    let wanted = lobby_wanted();
    match LobbyPlan::of(wanted) {
        LobbyPlan::TwoThirds => lobby_pace(base, origin),
        LobbyPlan::ExtraPass => lobby_extra_step(base, origin),
        LobbyPlan::X1 | LobbyPlan::Slot(_) | LobbyPlan::Hold => {}
    }
}

/// 2/3: at a slow period's end, the paced slot's next divisor (`LobbySlot::pace`).
///
/// # Safety
/// As `lobby_update`.
unsafe fn lobby_pace(base: usize, origin: scene::Session) {
    let Some(_borrow) = LOBBY_ACCESS.enter(|| return_lobby_slot(origin)) else { return };
    let Some(mut keeper) = LOBBY.try_lock() else { return };
    if keeper.owner() != Some(origin) || scene::receipt() != Some(origin) { return; }
    let table = slow_table(base);
    let (current_n, sub) = (slow_byte(base, lobby_rules::native::CURRENT_N_AT), slow_byte(base, lobby_rules::native::SUB_AT));
    let mut native = NativeTable(table);
    let bytes: Option<&mut dyn Bytes> = if field::object(table) { Some(&mut native) } else { None };
    let step = keeper.pace(current_n, sub, table, bytes);
    drop(keeper);
    #[cfg(feature = "diag")]
    {
        static PACED: AtomicU32 = AtomicU32::new(0);
        if let rules::LobbyStep::Paced(held) = step {
            let n = PACED.fetch_add(1, Ordering::Relaxed);
            if n < 4 || n.is_multiple_of(600) {
                crate::runtime::diag_log::diagnostic(format_args!(
                    "[GameSpeed] lobby paced n={n} divisor={} slot={} current_n={current_n}",
                    held.divisor, held.slot
                ));
            }
        }
    }
    #[cfg(not(feature = "diag"))]
    let _ = step;
}

/// x1.5: on every other allowed update, one extra world step (`lobby::lobby_speed::extra_pass`). No `game_speed` lock is
/// held while the world's tasks run (Player 1's frame inside them takes `LOBBY`), and the pass stops between ticks once
/// `LOBBY_LIVE` drops.
///
/// # Safety
/// As `lobby_update`.
unsafe fn lobby_extra_step(base: usize, origin: scene::Session) {
    use crate::runtime::lobby::lobby_speed as pass;
    let s = pass::scheduler(base);
    let now = PassNow {
        live: LOBBY_LIVE.load(Ordering::Acquire) == origin.serial(),
        in_practice: scene::receipt() == Some(origin),
        ui_busy: crate::runtime::lobby::training::lobby::native_ui_busy(),
        paused: field::read_unchecked::<u32>(base, lobby_rules::native::PAUSED),
        current_n: slow_byte(base, lobby_rules::native::CURRENT_N_AT),
        target_n: slow_byte(base, lobby_rules::native::TARGET_N_AT),
        phase_word: pass::phase_word(s),
    };
    let Some(mut cadence) = CADENCE.try_lock() else { return };
    if s == 0 || !lobby_rules::pass_allowed(now) {
        cadence.reset();
        return;
    }
    let due = cadence.due();
    drop(cadence);
    if !due {
        return;
    }
    let Some(done) = pass::extra_pass(base, s, origin, &LOBBY_LIVE) else { return };
    #[cfg(feature = "diag")]
    {
        let n = pass::passes();
        static SKIPPED: AtomicU32 = AtomicU32::new(0);
        let plan = done.survey;
        if !done.whole {
            if SKIPPED.fetch_add(1, Ordering::Relaxed) < 4 {
                crate::runtime::diag_log::diagnostic(format_args!(
                    "[GameSpeed] lobby pass skipped ticked={} {plan:?}",
                    done.ticked
                ));
            }
        } else if n <= 2 || n.is_multiple_of(600) {
            crate::runtime::diag_log::diagnostic(format_args!(
                "[GameSpeed] lobby pass n={n} tasks={} skipped={} masked={} widest={}",
                plan.tasks, plan.skipped, plan.masked, plan.widest
            ));
        }
    }
    #[cfg(not(feature = "diag"))]
    let _ = done;
}

/// The practice's teardown (`session_clear`: the practice P1's destroy, the scene's exit, a scene change, the
/// waiting-room UI turning busy): the lobby slot is freed with a write while the table it was taken from is still the
/// game's, before the native teardown can hand that table to the next battle. Wait-free: with `LOBBY` taken, the next
/// `lobby_frame` releases it (worker B's R8 finding on the blocking lock).
fn release_lobby_slot(origin: scene::Session) {
    let Some(_borrow) = LOBBY_ACCESS.enter(|| return_lobby_slot(origin)) else {
        RELEASE_PENDING.post(&scene::PRACTICE, origin, 1);
        return;
    };
    return_lobby_slot(origin);
}

fn return_lobby_slot(origin: scene::Session) {
    let Some(base) = base() else { return };
    let Some(mut keeper) = LOBBY.try_lock() else { return };
    if keeper.owner() != Some(origin) || keeper.held().is_none() {
        return;
    }
    // Admission has closed at departure. Only the same native waiting room and the
    // keeper's exact table and slot contents allow release of its borrowed slot.
    RELEASE_PENDING.clear_for(origin);
    let in_practice = scene::waiting_room_now() &&
        scene::can_return_to(origin);
    let table = if in_practice { slow_table(base) } else { 0 };
    let mut native = NativeTable(table);
    let bytes: Option<&mut dyn Bytes> = if in_practice && field::object(table) { Some(&mut native) } else { None };
    let step = keeper.release(table, bytes);
    drop(keeper);
    #[cfg(feature = "diag")]
    crate::runtime::diag_log::diagnostic(format_args!(
        "[GameSpeed] lobby release {step:?} table={table:#x} in_practice={in_practice} thread={:#x}",
        // SAFETY: reads the calling thread's own object pointer; nothing is written.
        unsafe { skyline::nn::os::GetCurrentThread() } as usize
    ));
    #[cfg(not(feature = "diag"))]
    let _ = step;
}

/// The lobby practice started or ended (`lobby::update`): a new session starts at x1, and the pop-up goes.
pub(crate) fn practice_changed(origin: scene::Session) {
    LOBBY_WANTED.clear();
    if let Some(base) = base() { unsafe {
        MENU_ACCESS.return_loan(|| release_menu(base, origin));
        SIM_ACCESS.return_loan(|| release_training(base, origin));
    } }
    LOBBY_ACCESS.return_loan(|| return_lobby_slot(origin));
    session_clear();
}

/// Session clear (`chords::session_clear`): the pop-up goes; a Training write not yet made is dropped; the practice is
/// no longer live (the waiting area's update stops pacing and stepping before the native teardown), and the lobby slot
/// is released (`release_lobby_slot`).
pub(crate) fn session_clear() {
    if SHOWN.swap(0, Ordering::AcqRel) != 0 {
        notices::clear(rules::POPUP_ID);
    }
    TRAINING_WANTED.clear();
    MODE_PENDING.clear();
    LOBBY_LIVE.store(0, Ordering::Release);
    // rc.15: the hold ends here, before the native teardown, and a lobby 1 Frame goes back to x1 (tr-primary-2 14:12Z).
    FRAME_STEP.clear();
    LOBBY_WANTED.take_if(&scene::PRACTICE, |v| u32::from(v) == Speed::OneFrame.value());
    if let Some(mut cadence) = CADENCE.try_lock() {
        cadence.reset();
    }
    if let Some(origin) = scene::receipt() { release_lobby_slot(origin); }
}

/// The step mailbox and practice receipt are one atomic word. Other scenes usually take the empty path.
fn hold_session() -> Option<scene::Session> {
    FRAME_STEP.live_owner(&scene::PRACTICE, scene::receipt)
}

pub(crate) fn refresh_hold() {
    let Some(origin) = scene::receipt() else { return };
    if ONE_FRAME.load(Ordering::Acquire) && origin.scene() == crate::model::scene::Scene::Lobby
        && lobby_rules::armed(LOBBY_LIVE.load(Ordering::Acquire) == origin.serial(), lobby_wanted()) {
        FRAME_STEP.post_if_empty(&scene::PRACTICE, origin, 0);
    } else {
        FRAME_STEP.clear_for(origin);
    }
}

/// rc.15, P1's poll (`chords::on_poll`): 1 Frame's step input in the lobby, the native button by controller style
/// without the buttons a chord keeps (`lobby_rules::step_input`). `blocked`: the speed hold is open (it owns P1's
/// buttons) or an input owner. Only while the hold is armed; a step press outside it is nobody's.
pub(crate) fn frame_step_poll(pressed: bool, held: bool, blocked: bool) {
    let Some(origin) = hold_session() else { return };
    let blocked = blocked || crate::runtime::lobby::training::lobby::native_ui_busy();
    FRAME_STEP.update(&scene::PRACTICE, origin, |bits| {
        let mut step = lobby_rules::FrameStep::from_bits(bits);
        step.poll(pressed, held, blocked);
        step.bits()
    });
}

/// rc.15, the battle task entry (`lobby::lobby_speed`'s entry hold, `main+0x135ca38`): whether this entry runs paused.
/// `this` is the live battle task (x20) and `paused` is w22. Only the originating practice owns the override.
///
/// # Safety
/// The hook's moment: `this` is the live battle task object the entry runs.
pub(crate) unsafe fn entry_hold(this: usize, paused: u32) -> bool {
    let Some(origin) = hold_session() else { return false };
    let Some(base) = base() else { return false };
    let class = base + lobby_rules::native::WAITING_AREA_VTABLE;
    if paused != 0 || !field::object(this) || (this as *const usize).read_volatile() != class {
        return false;
    }
    let now = lobby_rules::EntryNow {
        armed: true,
        in_practice: scene::receipt() == Some(origin),
        waiting_area: true,
        paused,
        current_n: slow_byte(base, lobby_rules::native::CURRENT_N_AT),
        target_n: slow_byte(base, lobby_rules::native::TARGET_N_AT),
    };
    if !lobby_rules::entry_takes_step(now) {
        return false;
    }
    let Some(bits) = FRAME_STEP.update(&scene::PRACTICE, origin, |bits| bits & !lobby_rules::FrameStep::DUE) else { return false };
    lobby_rules::entry_holds(now, bits & lobby_rules::FrameStep::DUE != 0) && scene::receipt() == Some(origin)
}
