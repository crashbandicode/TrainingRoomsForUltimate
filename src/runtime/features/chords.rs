//! Button chords, the runtime half (SPEC-input-04): the P1 poll's detection stage, the shortcuts file,
//! the request flags the consumers pull. The rules are `model::chords`; the file transaction is
//! `model::ini_files`.
//!
//! Detection runs once per P1 poll, before the input delay (so a chord is never delayed), on the
//! controller the game maps, read through the pointer the poll hook passes. Consumed Plus edges
//! stay cleared for the native pause query after mapping (SPEC-input-04 §4).
//!
//! NOT YET SWITCH-RUN.

use std::path::Path;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use hos_lock::Mutex;

use crate::model::chords::{self, field, ChordSet, Detector, Request, Sample};
use crate::model::game_speed::HoldEvent;
use crate::model::ini_files;
use crate::model::input_delay::Owners;
use crate::model::lobby_speed;
use crate::model::menu::chord::Chord;
use crate::model::menu_shortcuts::{self, MenuShortcuts};
use crate::model::storage::FixedPath;
use crate::runtime::diag_log::diagnostic;
use crate::runtime::features::{btt, recorder};
use crate::runtime::published;

struct State {
    chords: ChordSet,
    detector: Detector,
    record_owner: Option<(u32, u32)>,
    /// The sample of the last poll (the cycle chord of an operator controller reads its own).
    style: u32,
}

static DEPARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(super) fn end_practice() {
    DEPARTED.store(true, Ordering::Release);
    PENDING.store(false, Ordering::Release);
    POLLED.store(0, Ordering::Release);
    PLUS_KEPT.store(0, Ordering::Release);
}

fn retire_detector(state: &mut State) {
    if DEPARTED.swap(false, Ordering::AcqRel) { state.detector.clear_session(); }
}

static STATE: Mutex<State> = Mutex::new(State { chords: ChordSet::factory(), detector: Detector::new(), record_owner: None, style: 5 });

// A pending Record belongs to the recorder that received the physical press. Stage activation
// changes a raw take without changing the practice or the fighter that consumes the detector.
fn bind_record(state: &mut State, owner: Option<(u32, u32)>) {
    if state.record_owner != owner {
        state.detector.consume(Request::InputRecord);
        state.record_owner = owner;
    }
}

/// The two menu shortcuts as the INI and the menu's edits have them (chord masks, slot 0 low, slot 1 high), for the
/// menu's input adapter and the menu's display: read without a lock on the game's input thread.
static SHORTCUT_MASKS: AtomicU32 = AtomicU32::new(menu_shortcuts::DEFAULT_SHORTCUTS.slots()[0].0 as u32);

fn publish_shortcuts(shortcuts: MenuShortcuts) {
    let [a, b] = shortcuts.slots();
    SHORTCUT_MASKS.store(u32::from(a.0) | u32::from(b.0) << 16, Ordering::Release);
}

/// The two menu shortcuts now.
pub fn shortcuts() -> [Chord; 2] {
    let masks = SHORTCUT_MASKS.load(Ordering::Acquire);
    [Chord(masks as u16), Chord((masks >> 16) as u16)]
}

/// Owners that block the chords: everything but this stage's own stop-chord bit.
fn blocking_owners() -> Owners {
    Owners::from_bits(published::input_owners().bits() & !Owners::STOP_CHORD.bits())
}

/// Read the controller's raw button sets and run the detector (one P1 poll). `controller` is the
/// game's `Controller` for player 0 (SPEC-input-04 §3.1).
///
/// # Safety
/// `controller` is the live `Controller` pointer the mapping call passed, or 0.
pub unsafe fn on_poll(controller: usize, mapped: usize, origin: Option<crate::runtime::scene::Session>) {
    let reentry = POLLED.swap(controller, Ordering::Relaxed) != controller;
    // P1's poll with no Training controller to read (`input_delay::note`) only records the gap.
    if controller == 0 {
        PLUS_KEPT.store(0, Ordering::Relaxed);
        return;
    }
    let Some(origin) = origin else { return };
    let live = || crate::runtime::scene::receipt() == Some(origin);
    if !live() { return; }
    let record_owner = super::target_trace::record_owner();
    let read = |offset: usize| ((controller + offset) as *const u32).read_volatile();
    let style = read(field::STYLE);
    // rc.15: a step button this stage keeps out of the current set is still held, and no new press (`StepKeep`).
    let step_keep = lobby_speed::StepKeep(if reentry { 0 } else { STEP_KEPT.load(Ordering::Relaxed) });
    let modal_plus_keep = if reentry { 0 } else { PLUS_KEPT.load(Ordering::Relaxed) };
    // PLUS_KEPT records the physical hold when native current was cleared.
    // BTT's ButtonHandback decides whether that hold is still withheld.
    let recover_plus = if btt::running() { modal_plus_keep } else { 0 };
    let took = if reentry { 0 } else { WIZARD_TOOK.load(Ordering::Relaxed) as u16 };
    let buttons = field::BUTTONS.map(read);
    let (current, just_down) = lobby_speed::StepKeep(step_keep.0 | recover_plus).seen(buttons);
    // rc.9 C4: an Online Deluxe page with rows takes D-pad Up/Down and ZR + Left/Right; the D-pad rows stand down.
    let sample = Sample::of(style, current, just_down)
        .with_overlay(crate::runtime::deluxe_overlay::rows_page_visible())
        .with_strip(crate::runtime::features::input_display::sampling());
    let modal = published::input_owners().contains(Owners::MENU) || recorder::replay_editor_occupied();
    let wizard = super::tech::wizard_active() || super::edge_juggle::wizard_active() || super::egg_zone::wizard_active() || super::record_place::wizard_active();
    let drill_running = super::edge_juggle::running();
    let owners = blocking_owners();
    let block = owners.any();
    let (sample, placement_stick) = if !block && !wizard {
        // SAFETY: same live P1 Controller whose raw buttons we just sampled.
        unsafe { btt::with_placement_gesture(controller, sample) }
    } else {
        (sample, None)
    };
    let accepted = {
        let mut state = STATE.lock();
        retire_detector(&mut state);
        // A re-entry (STEP-PATH-CONTRACT.md section 5), under this poll's one lock: nothing the last poll kept is
        // carried over and an open speed hold is closed before the detector reads this poll.
        let closed = reentry && state.detector.reenter();
        // A newly published value and the INI shortcuts (atomics) are adopted here, on the game's poll (stream/sync: no other
        // thread takes `STATE` while it works).
        if let Some(live) = crate::runtime::published::live_if_newer(&ADOPTED) {
            state.chords = ChordSet { shortcuts: state.chords.shortcuts, ..live.chords };
        }
        let [first, second] = shortcuts();
        state.chords.shortcuts = MenuShortcuts::new(first, second);
        state.style = style;
        bind_record(&mut state, record_owner);
        let State { chords: set, detector, .. } = &mut *state;
        detector.own(took);
        let passed = detector.poll_owned(set, sample, block, wizard);
        let recorder_refused = drill_running
            && detector.take_drill_recording_conflicts(super::recording_host::capturing());
        // Break the Targets: while Placing the Save and Load chords are the layout's and the other chords stand down.
        let keys = (!block && btt::placing()).then(|| {
            let (save, load) = detector.take_placing();
            (if save { set.save_state.0 } else { 0 }, if load { set.load_state.0 } else { 0 })
        });
        // rc.8: the game speed hold's event and the input display toggle are acted on once `STATE` is released.
        let hold = detector.hold_event();
        let scroll = (detector.scroll_event(), detector.scroll_open());
        let display = detector.consume(Request::InputDisplay);
        let refused = detector.take_refused();
        PENDING.store(detector.has_pending_request(), Ordering::Release);
        #[cfg(feature = "diag")]
        {
            if passed != 0 {
                diagnostic(format_args!("[TrainingRooms] chords_passed bits={passed:#x}"));
            }
        }
        (!block && !wizard && chords::plus_shortcut_accepted(set, sample), chords::physical_mask(style, detector.hidden()), hold, scroll, display, refused, keys, block, recorder_refused, closed, passed & Request::OpenMenu.bit() != 0)
    };
    let (accepted, chord_bits, hold, scroll, display, refused, keys, block, recorder_refused, closed, opening_menu) = accepted;
    let btt_placing = keys.is_some();
    // The re-entry's close is the first thing after the lock is let go: the old pop-up goes before any notice this poll posts.
    if closed {
        crate::runtime::features::game_speed::on_hold(HoldEvent::Closed, style);
    }
    // rc.15: the step button never steps while the speed hold is open or while a chord that passed keeps it (Save
    // State's ZL saved and stepped in 985c79c6; held on, Training ran from its 18th update).
    let hold_open = matches!(hold, HoldEvent::Opened | HoldEvent::Held | HoldEvent::Step(_)) || scroll.1;
    let step_take = lobby_speed::step_take(style, hold_open || btt::path_modal(), chord_bits);
    // Placing keeps all of P1's controller from the game (the cursor has it); Ready waits for its first input.
    // SAFETY: controller is the live Controller of this poll.
    let placing = unsafe { super::record_place::poll(origin, controller, sample, block) };
    let other_placing = placing || !block && unsafe {
        super::egg_zone::poll(controller, sample) || super::tech::poll(controller, sample)
            || super::edge_juggle::poll(origin, controller, sample)
    };
    // The opening edge belongs to the menu before its ownership bit is published.
    // Report lost ownership to Ready even on polls that never feed the race.
    let owner = if other_placing || opening_menu {
        btt::PollOwner::Other
    } else if owners == Owners::VANILLA_PAUSE {
        btt::PollOwner::StockPause
    } else if block {
        btt::PollOwner::Other
    } else {
        btt::PollOwner::Btt
    };
    let placement_taken = if reentry || hold != HoldEvent::Idle || scroll.0 != crate::model::strip_scroll::ScrollEvent::Idle
        || crate::model::state::quick_reset::QuickReset::chord_held(current)
    { u16::MAX } else { 0 };
    let native_step_pressed = lobby_speed::step_input(style, current, just_down, step_take).0;
    let (btt_hidden, handback, pending_step) = unsafe {
        btt::poll(origin, controller, sample, keys, owner, placement_taken, native_step_pressed, placement_stick)
    };
    let handback = chords::physical_mask(style, handback);
    let hide = other_placing || !block && opening_menu && btt_placing || btt_hidden;
    WIZARD_TOOK.store(if hide && wizard { u32::from(sample.held) } else { 0 }, Ordering::Relaxed);
    let chord_bits = chord_bits | if hide && wizard { u32::MAX } else if hide { !chords::bit::PLUS_MASK } else { 0 } | handback;
    // rc.12: a Save or Load press the chords stood down says why (an owner or the speed hold: logged only).
    if let Some((action, why)) = refused {
        crate::runtime::features::notices::save_state_refused(action, why);
    }
    if recorder_refused {
        crate::runtime::features::notices::refuse("Stop the drill to start recording or play inputs");
    }
    crate::runtime::features::game_speed::on_hold(hold, style);
    crate::runtime::features::input_display::on_scroll(scroll.0, scroll.1);
    crate::runtime::features::game_speed::training_apply();
    // rc.15: the lobby's 1 Frame step, the native button without what this poll keeps from the game.
    // Only the actual fresh certification press bypasses placement's mapper mask.
    let (step_hidden, step_take) = lobby_speed::step_routing(style, step_take, chord_bits, handback, pending_step);
    let (pressed, held) = lobby_speed::step_input(style, current, just_down, step_hidden);
    crate::runtime::features::game_speed::frame_step_poll(pressed, held, hold_open || block);
    if display {
        crate::runtime::ui::worker::request_input_display_toggle();
    }
    // The game reads the step button from the controller itself after the mapping call (Training's 1 Frame), so what
    // `step_take` takes is not put back (`StepKeep::keep`).
    if !live() { return; }
    let found = field::BUTTONS.map(read);
    let (step_keep, left) = step_keep.keep(found, step_take);
    STEP_KEPT.store(step_keep.0, Ordering::Relaxed);
    for (offset, (was, now)) in field::BUTTONS.into_iter().zip(found.into_iter().zip(left)) {
        if was != now {
            ((controller + offset) as *mut u32).write_volatile(now);
        }
    }
    // Stock pause reads after mapping is restored. Persist the same
    // handback decision for its raw Plus, through the physical up poll.
    if modal || accepted || btt_placing || handback & chords::bit::PLUS_MASK != 0 {
        let found = field::BUTTONS.map(read);
        let (kept, left) = chords::modal_plus(modal_plus_keep, found);
        for (offset, (was, now)) in field::BUTTONS.into_iter().zip(found.into_iter().zip(left)) {
            if was != now {
                ((controller + offset) as *mut u32).write_volatile(now);
            }
        }
        PLUS_KEPT.store(kept, Ordering::Relaxed);
    } else {
        if chord_bits & chords::bit::PLUS_MASK != 0 {
            for &offset in &field::BUTTONS[2..] {
                let at = (controller + offset) as *mut u32;
                at.write_volatile(at.read_volatile() & !chords::bit::PLUS_MASK);
            }
        }
        PLUS_KEPT.store(0, Ordering::Relaxed);
    }
    // A chord's buttons do not reach the game while they are held (the Play chord's ZR was a 10-frame shield): they are
    // cleared for this mapping call only and put back when it returns (`after_mapping`), so the controller's own
    // held-state bookkeeping, which the menu and the next poll read, stays intact for retained chords.
    // The step button taken above goes the same way: the mapping call sees none of its bits.
    let chord_bits = chord_bits | step_take;
    if chord_bits != 0 && live() {
        let kept = HIDDEN_FIELDS.map(|offset| ((controller + offset) as *const u32).read_volatile());
        for (i, (offset, value)) in HIDDEN_FIELDS.into_iter().zip(kept).enumerate() {
            // The four button sets lose the hidden buttons; the sticks go to 0.0 (centred) only when all of it is hidden.
            let hidden = if i < field::BUTTONS.len() { value & !chord_bits } else if hide { 0 } else { value };
            ((controller + offset) as *mut u32).write_volatile(hidden);
        }
        *HIDDEN.lock() = Some((origin, mapped, controller, kept));
    }
    // Start/Stop uses the game's pause apply for Control or a non-CPU operator. Only that native
    // transaction writes operation flags. This pulse is a real Plus edge, after the TR chord stage.
    let quiet = sample.held == 0 && sample.pressed == 0 && handback & chords::bit::PLUS_MASK == 0;
    if live() && super::cpu_level::poll_drill(origin, quiet) && live() {
        for offset in [field::CURRENT_BUTTONS, field::JUST_DOWN] {
            let at = (controller + offset) as *mut u32;
            at.write_volatile(at.read_volatile() | chords::bit::PLUS);
        }
    }
}

/// rc.15: the step bits the last poll kept out of the current set (`lobby_speed::StepKeep`; P1's poll only).
static STEP_KEPT: AtomicU32 = AtomicU32::new(0);

/// The Plus bits the modal clear kept on the last poll (P1's poll only).
static PLUS_KEPT: AtomicU32 = AtomicU32::new(0);

pub(crate) fn plus_kept() -> u32 {
    PLUS_KEPT.load(Ordering::Relaxed)
}

/// The logical buttons held on the last poll a wizard took (P1's poll only).
static WIZARD_TOOK: AtomicU32 = AtomicU32::new(0);

/// The Controller of P1's last poll through this stage (0 after a poll with no Training controller). A poll on another
/// one follows a gap or a handoff: nothing the last poll kept, step bit or chord button, is carried over.
static POLLED: AtomicUsize = AtomicUsize::new(0);

/// The controller fields `on_poll` changed for the mapping call, to put back when it returns.
static HIDDEN: Mutex<Option<(crate::runtime::scene::Session, usize, usize, [u32; 8])>> = Mutex::new(None);

/// The button sets and the four stick axes on_poll may change for the mapping call.
const HIDDEN_FIELDS: [usize; 8] = {
    let [b, s] = [field::BUTTONS, field::STICKS];
    [b[0], b[1], b[2], b[3], s[0], s[1], s[2], s[3]]
};

/// The mapping call returned (the apply hook): the chord's buttons go back into the controller.
///
/// # Safety
/// Runs right after the mapping call whose note ran `on_poll`, while that `Controller` is live.
pub unsafe fn after_mapping(origin: crate::runtime::scene::Session, mapped: usize, controller: usize) {
    let Some((_, _, _, kept)) = HIDDEN.lock().take_if(|(owner, out, pad, _)| (*owner, *out, *pad) == (origin, mapped, controller)) else { return };
    if crate::runtime::scene::receipt() != Some(origin) { return; }
    for (offset, value) in HIDDEN_FIELDS.into_iter().zip(kept) {
        ((controller + offset) as *mut u32).write_volatile(value);
    }
}

/// `combo_passes`: the request is pending; clears it.
pub fn consume(request: Request) -> bool {
    consume_owned(request, None)
}

pub(super) fn consume_for(origin: crate::runtime::scene::Session, request: Request) -> bool {
    consume_owned(request, Some(origin))
}

pub(super) fn consume_record(origin: crate::runtime::scene::Session, owner: Option<(u32, u32)>) -> bool {
    let mut state = STATE.lock();
    if !crate::runtime::scene::PRACTICE.owns(origin) || super::target_trace::record_owner() != owner { return false; }
    retire_detector(&mut state);
    bind_record(&mut state, owner);
    let consumed = state.detector.consume(Request::InputRecord);
    note_pending(&state);
    consumed
}

fn consume_owned(request: Request, origin: Option<crate::runtime::scene::Session>) -> bool {
    let mut state = STATE.lock();
    if origin.is_some_and(|owner| !crate::runtime::scene::PRACTICE.owns(owner)) { return false; }
    retire_detector(&mut state);
    let consumed = state.detector.consume(request);
    note_pending(&state);
    consumed
}

/// The CPU cycle chord passes on the controller that operates the CPU (package 6: native Behavior = Control): its own raw sample,
/// no pending flag.
///
/// # Safety
/// `controller` is the live `Controller` pointer of the operator's poll, or 0.
pub unsafe fn operator_cycle(controller: usize) -> bool {
    if controller == 0 {
        return false;
    }
    let read = |offset: usize| ((controller + offset) as *const u32).read_volatile();
    let sample = Sample::of(read(field::STYLE), read(field::CURRENT_BUTTONS), read(field::JUST_DOWN));
    let state = STATE.lock();
    !blocking_owners().any() && Detector::operator_cycle(&state.chords, sample)
}

/// Some shortcut request is pending (package 6's roster cycle waits for it to be handled).
pub fn any_pending() -> bool {
    // Published (stream/sync slice 3): package 6's roster asks from the menu worker too, which must not take `STATE`.
    PENDING.load(Ordering::Acquire)
}

/// Whether any shortcut request is pending, kept by every taker of `STATE` before it lets go (a game thread).
static PENDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn note_pending(state: &State) {
    PENDING.store(state.detector.has_pending_request(), Ordering::Release);
}

/// The menu shortcut chord passed since the last call (the INI shortcuts, detected from the raw controller before
/// the Plus bits are cleared for an accepted Plus shortcut): package 5's input adapter opens the menu from it.
pub fn take_open_menu() -> bool {
    let mut state = STATE.lock();
    retire_detector(&mut state);
    let consumed = state.detector.consume(Request::OpenMenu);
    note_pending(&state);
    consumed
}

/// Session clear: all pending requests go, and the game speed pop-up with them.
pub fn session_clear() {
    let mut state = STATE.lock();
    retire_detector(&mut state);
    state.detector.clear_session();
    note_pending(&state);
    drop(state);
    crate::runtime::features::game_speed::session_clear();
}

/// The last published settings generation the detector adopted (only read and written under `STATE`). A publish replaces the six
/// chord rows as a whole (`published::Live`); the shortcuts live in the INI and reach the detector through `SHORTCUT_MASKS`.
static ADOPTED: AtomicU32 = AtomicU32::new(0);

fn ini_path() -> Option<FixedPath<128>> {
    FixedPath::<128>::in_root(menu_shortcuts::FILE_NAME)
}

/// Boot: read `button_config.ini` (fail-closed), creating it with the default text when absent.
pub fn load_ini() {
    let Some(path) = ini_path() else { return };
    let path = Path::new(path.as_str());
    ini_files::restore_orphaned_backup(path);
    let (shortcuts, error) = ini_files::load_shortcuts(path);
    if let Some(error) = error {
        diagnostic(format_args!("[TrainingRooms] button_config.ini could not be created: {error}"));
    }
    publish_shortcuts(shortcuts);
}

/// The menu's confirmed shortcut change (draft 9, N7), called by package 5's worker as the chord editor confirms: the new
/// chords are live at once and the file is rewritten by the writer thread as a transaction (this call only stores
/// the request: no file I/O here). A refused edit changes nothing; a failed write keeps the change in memory for
/// the session and says so (SPEC-input-04 question 6 (b), (c)).
pub fn commit_shortcut(slot: usize, chord: Chord) -> Result<(), ini_files::EditRefusal> {
    let [first, second] = shortcuts();
    let next = ini_files::check_edit(MenuShortcuts::new(first, second), slot, chord)?;
    publish_shortcuts(next);
    crate::runtime::features::writer::request_shortcuts(next);
    Ok(())
}
