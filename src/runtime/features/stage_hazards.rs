//! Stage Hazards (SPEC-state-07): inline hook at the `cbz` of the stage-loading routine; writes the
//! game's hazard rule byte just before the game reads it.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use crate::model::scene::Scene;

use skyline::hooks::InlineCtx;

use crate::model::stage_hazards::{self, HOOK_SITE_OFFSET};
use crate::runtime::alloc::{HookId, HookScope};
use crate::runtime::{published, scene};

/// Absolute address of the rule byte, set at boot from the guarded instruction pair.
static FLAG: AtomicUsize = AtomicUsize::new(0);

// The two low bytes are the game's original and the value this loader wrote.
static RULE_ACCESS: super::native_loan::BorrowAccess = super::native_loan::BorrowAccess::new();
static RULE_LOAN: AtomicU32 = AtomicU32::new(0);

fn owner(scene: Option<Scene>) -> u32 {
    match scene { Some(Scene::Training) => 1, Some(Scene::Lobby) => 2, None => 0 }
}

pub(crate) fn poll(scene: Option<Scene>) {
    if RULE_LOAN.load(Ordering::Acquire) != 0 { observe_mode(scene.or_else(scene::stage_eligible)); }
}

/// Also called on mode loss before P1 admission, when a stage load was abandoned.
pub(crate) fn observe_mode(scene: Option<Scene>) {
    let expected = RULE_LOAN.load(Ordering::Acquire);
    if scene.is_none() || (expected != 0 && expected >> 16 != owner(scene)) {
        RULE_ACCESS.return_loan(release_rule);
    }
}

fn release_rule() {
    let expected = RULE_LOAN.swap(0, Ordering::AcqRel);
    if expected == 0 { return; }
    let flag = FLAG.load(Ordering::Acquire) as *mut u8;
    // The byte resides in main's guarded static rule storage for the lifetime of the title.
    unsafe {
        let (current, original, byte) = (flag.read_volatile(), expected as u8, (expected >> 8) as u8);
        if current == byte { flag.write_volatile(original); }
    }
}

pub fn set_flag_address(address: usize) {
    FLAG.store(address, Ordering::Release);
}

#[skyline::hook(offset = HOOK_SITE_OFFSET, inline)]
pub unsafe fn hazard_rule(_ctx: &mut InlineCtx) {
    let _scope = HookScope::enter_hook(HookId::HazardRule);
    let flag = FLAG.load(Ordering::Acquire);
    if flag == 0 {
        return;
    }
    let scene = scene::stage_eligible();
    observe_mode(scene);
    if let Some(byte) = stage_hazards::rule_byte(published::stage_hazards(), scene.is_some()) {
        // SAFETY: `flag` was derived from the 64-byte-guarded `adrp`/`add` pair and equals the
        // pinned 13.0.5 address (`boot` checks both) inside the game's `.bss`.
        let Some(_borrow) = RULE_ACCESS.enter(release_rule) else { return };
        let current = (flag as *const u8).read_volatile();
        let previous = RULE_LOAN.load(Ordering::Acquire);
        let original = if previous != 0 && current == (previous >> 8) as u8 { previous as u8 } else { current };
        RULE_LOAN.store((owner(scene) << 16) | (u32::from(byte) << 8) | u32::from(original), Ordering::Release);
        if scene::stage_eligible() != scene { release_rule(); return; }
        (flag as *mut u8).write_volatile(byte);
    }
}
