//! L+R+A Reset gate (SPEC-state-06 §4): inside the game's Training reset check, clear register x8
//! when the setting is Off so the check fails. CRASH-0900 (operator 2026-11-17 11:40Z): a reset asked for while a
//! practice fighter loads is deferred and fired here once the load settles (`lra_reset::defer_step`).

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use skyline::hooks::InlineCtx;

use crate::model::{lra_reset, sites};
use crate::runtime::alloc::{HookId, HookScope};
use crate::runtime::{published, scene};

/// Only this game-thread hook edits the payload. The stamped mailbox publishes it for its original practice.
static PENDING_IN: scene::Request = scene::Request::new();
static PENDING_SINCE: AtomicU64 = AtomicU64::new(0);
static PENDING_ABORTS: AtomicU32 = AtomicU32::new(0);
static PENDING_GENERATION: AtomicU32 = AtomicU32::new(0);
static PENDING_NOTIFIED: AtomicBool = AtomicBool::new(false);

#[skyline::hook(offset = sites::RESET_CHECK_OFFSET, inline)]
pub unsafe fn reset_check(ctx: &mut InlineCtx) {
    let _scope = HookScope::enter_hook(HookId::ResetCheck);
    // No fighter-entry lookup (review R1): the roster's suspending INSTALL token, its abort count, the lifecycle
    // generation (review R3), the menu owner bit and the save-state load flag are atomics.
    let Some(origin) = scene::receipt().filter(|s| s.scene() == crate::model::scene::Scene::Training) else { return };
    let menu_open = published::input_owners().contains(crate::model::input_delay::Owners::MENU);
    let loading = crate::runtime::roster::character_roster::busy();
    // A parked editor waits like a load; only the foreground editor receives B. A long wait times out.
    let editor = super::recorder::replay_editor_occupied() && !menu_open && !loading;
    let facts = lra_reset::Facts {
        x8: ctx.registers[8].x(),
        lra_reset_on: published::lra_reset(),
        native_training: true,
        loading: loading || editor,
        menu_open,
        save_state_loading: super::states::is_loading(),
        install_aborts: crate::runtime::roster::character_roster::install_aborts(),
        generation: lra_reset::GENERATION.load(Ordering::Acquire),
        now_ms: crate::runtime::clock::uptime_ms(),
    };
    let mut pending = PENDING_IN.peek(&scene::PRACTICE).map(|_| lra_reset::Pending {
        since_ms: PENDING_SINCE.load(Ordering::Acquire),
        aborts: PENDING_ABORTS.load(Ordering::Acquire),
        generation: PENDING_GENERATION.load(Ordering::Acquire),
        notified: PENDING_NOTIFIED.load(Ordering::Acquire),
    });
    let step = lra_reset::defer_step(&mut pending, facts);
    if scene::receipt() != Some(origin) { return; }
    if let Some(value) = step.write {
        ctx.registers[8].set_x(value);
    }
    // A reset that passed still discards a take when Training has no CPU to initialize.
    let after = step.write.unwrap_or(facts.x8);
    if lra_reset::reset_passes(after, facts.native_training) && scene::receipt() == Some(origin) {
        lra_reset::RESET_OWED.scope(&scene::PRACTICE, origin).owe();
        super::recorder::clear_playback(crate::model::input_delay::Clear::TrainingReset);
    }
    if step.post_notice && !editor {
        // A required notice (review R2): Combo Display Off does not clear it. Marked sent only once the mailbox took
        // it, so a full mailbox is retried on the next check.
        let sent = super::notices::post_required_for(origin, lra_reset::DEFERRED_HEADER, lra_reset::DEFERRED_BODY, 120, crate::model::notify::DEFAULT_COLOR);
        pending.iter_mut().for_each(|p| p.notified = sent);
    }
    match pending {
        Some(p) => {
            // Ask the foreground editor to close; the helper ignores plain Training and parked reloads.
            crate::runtime::macros::post_editor_press(origin, 0, false, crate::model::chords::bit::B);
            PENDING_ABORTS.store(p.aborts, Ordering::Release);
            PENDING_GENERATION.store(p.generation, Ordering::Release);
            PENDING_NOTIFIED.store(p.notified, Ordering::Release);
            PENDING_SINCE.store(p.since_ms, Ordering::Release);
            PENDING_IN.post(&scene::PRACTICE, origin, 1);
        }
        None => PENDING_IN.clear_for(origin),
    }
}

pub(super) fn end_practice() {
    lra_reset::RESET_OWED.clear();
    PENDING_IN.clear();
}
