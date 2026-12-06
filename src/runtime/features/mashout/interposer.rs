//! Guarded FighterControl data slots. Only the existing worker installs/restores.
use super::*;
use crate::runtime::features::mashout;

const TABLE: usize = 0x4f85de0;
const START_SLOT: usize = 0x4f85e58;
const END_SLOT: usize = 0x4f85ea8;
static ORIGINAL_START: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_END: AtomicUsize = AtomicUsize::new(0);
static SESSION: AtomicU64 = AtomicU64::new(0);
static INSTALLED: AtomicBool = AtomicBool::new(false);
static LOST: AtomicBool = AtomicBool::new(false);

unsafe fn slot(offset: usize) -> &'static AtomicUsize {
    &*((game::text_base() + offset) as *const AtomicUsize)
}
fn targets() -> [usize; 2] {
    [start as *const () as usize, end as *const () as usize]
}
pub(super) unsafe fn reader_table(table: usize) -> bool {
    table == game::text_base() + TABLE
        && scene::receipt().is_some_and(owns_slots)
        && INSTALLED.load(Ordering::Acquire)
        && AtomicUsize::load(slot(START_SLOT), Ordering::Acquire) == targets()[0]
        && AtomicUsize::load(slot(END_SLOT), Ordering::Acquire) == targets()[1]
}

pub(super) fn owns_slots(owner: scene::Session) -> bool {
    SLOTS_READY.load(Ordering::Acquire) && SESSION.load(Ordering::Acquire) == owner.serial()
}

/// Only the worker writes these two static slots. Roll back exactly the words this install acquired.
fn return_slots(count: usize) {
    SLOTS_READY.store(false, Ordering::Release);
    SESSION.store(0, Ordering::Release);
    INSTALLED.store(false, Ordering::Release);
    ARMED.store(0, Ordering::Release);
    for (i, (offset, original)) in [(START_SLOT, 0x6b9150), (END_SLOT, 0x3f8230)].into_iter().take(count).enumerate() {
        let found = unsafe { slot(offset) };
        let original = game::text_base() + original;
        if found.compare_exchange(targets()[i], original, Ordering::AcqRel, Ordering::Acquire).is_err()
            || found.load(Ordering::Acquire) != original {
            LOST.store(true, Ordering::Release);
        }
    }
    if count != 0 {
        crate::runtime::diag_log::diagnostic(format_args!(
            "[Mashout] slots restored={} start={:#x} end={:#x}",
            !LOST.load(Ordering::Acquire),
            unsafe { slot(START_SLOT).load(Ordering::Acquire) },
            unsafe { slot(END_SLOT).load(Ordering::Acquire) }
        ));
    }
}

/// Called outside every hook, before the worker lock. Foreign values are never overwritten.
pub(super) fn service() {
    let owner = scene::receipt().filter(|_| wanted() && READY.load(Ordering::Acquire));
    let installed = INSTALLED.load(Ordering::Acquire);
    let Some(owner) = owner.filter(|_| !LOST.load(Ordering::Acquire)) else {
        if installed { return_slots(2); }
        return;
    };
    let live = || scene::receipt() == Some(owner) && READY.load(Ordering::Acquire) && wanted();
    if installed {
        if !owns_slots(owner) || !live() { return_slots(2); return; }
        if !unsafe { reader_table(game::text_base() + TABLE) } {
            if live() {
                LOST.store(true, Ordering::Release);
                crate::runtime::diag_log::diagnostic(format_args!("[Mashout] slots ownership_lost"));
            }
            return_slots(2);
        }
        return;
    }
    let originals = [game::text_base() + 0x6b9150, game::text_base() + 0x3f8230];
    let wrappers = targets();
    ORIGINAL_START.store(originals[0], Ordering::Release);
    ORIGINAL_END.store(originals[1], Ordering::Release);
    for (i, offset) in [START_SLOT, END_SLOT].into_iter().enumerate() {
        let found = unsafe { slot(offset) };
        if !live() { return_slots(i); return; }
        if found.compare_exchange(originals[i], wrappers[i], Ordering::AcqRel, Ordering::Acquire).is_err() {
            LOST.store(true, Ordering::Release);
            return_slots(i);
            return;
        }
        if found.load(Ordering::Acquire) != wrappers[i] {
            LOST.store(true, Ordering::Release);
            return_slots(i + 1);
            return;
        }
    }
    if !live() { return_slots(2); return; }
    SESSION.store(owner.serial(), Ordering::Release);
    INSTALLED.store(true, Ordering::Release);
    SLOTS_READY.store(true, Ordering::Release);
    if !live() { return_slots(2); return; }
    if !unsafe { reader_table(game::text_base() + TABLE) } {
        if live() { LOST.store(true, Ordering::Release); }
        return_slots(2);
    }
    crate::runtime::diag_log::diagnostic(format_args!(
        "[Mashout] slots installed={} start={:#x} end={:#x}",
        SLOTS_READY.load(Ordering::Acquire),
        unsafe { slot(START_SLOT).load(Ordering::Acquire) },
        unsafe { slot(END_SLOT).load(Ordering::Acquire) }
    ));
}

// Incoming LR is saved before any compiler prologue/call. All integer and FP
// arguments reach the original unchanged; its return registers survive the observer.
#[unsafe(naked)]
unsafe extern "C" fn start(
    _control: usize,
    _source: i32,
    _index: i32,
    _c: bool,
    _d: bool,
    _remaining: f32,
    _automatic: f32,
    _manual: f32,
) -> u64 {
    core::arch::naked_asm!(
        "stp x29, x30, [sp, #-128]!",
        "stp x19, x20, [sp, #16]",
        "mov x29, sp",
        "mov x19, x0",
        "mov x20, x30",
        "adrp x16, {original}",
        "add x16, x16, :lo12:{original}",
        "ldar x16, [x16]",
        "blr x16",
        "stp x0, x1, [sp, #32]",
        "stp q0, q1, [sp, #48]",
        "stp q2, q3, [sp, #80]",
        "mov x0, x19",
        "mov x1, x20",
        "bl {observe}",
        "ldp q2, q3, [sp, #80]",
        "ldp q0, q1, [sp, #48]",
        "ldp x0, x1, [sp, #32]",
        "ldp x19, x20, [sp, #16]",
        "ldp x29, x30, [sp], #128",
        "ret",
        original = sym ORIGINAL_START,
        observe = sym started,
    )
}
unsafe extern "C" fn started(control: usize, caller: usize) {
    if caller == game::text_base() + 0x639d44 {
        mashout::throw_seed_after(control);
    }
}

unsafe extern "C" fn end(control: usize, index: i32) -> u64 {
    let token = mashout::end_token(control, index);
    let original: unsafe extern "C" fn(usize, i32) -> u64 =
        core::mem::transmute(ORIGINAL_END.load(Ordering::Acquire));
    let result = original(control, index);
    if let Some(token) = token {
        mashout::end_after(control, token);
    }
    result
}
