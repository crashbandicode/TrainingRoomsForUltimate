//! Temporary practice CPU selection, serviced by the game frame's roster owner.
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};

use crate::engine::swap::trio::{FighterLook, TrioFighter};
use crate::model::edge_juggle::picker;
use crate::runtime::{roster::character_roster as roster, scene};

const NONE: u32 = u32::MAX;
static ORIGINAL: AtomicU32 = AtomicU32::new(NONE);
// Only the game frame writes or reads this palette. Other callers only check ORIGINAL.
static ORIGINAL_COSTUME: AtomicU8 = AtomicU8::new(u8::MAX);
static TEMPORARY: AtomicU32 = AtomicU32::new(NONE);
static SWITCHING: AtomicBool = AtomicBool::new(false);
/// The selection that has been live in the slot since it became the selection (model picker::Settled); NONE: none.
static SETTLED: AtomicU32 = AtomicU32::new(NONE);

fn settled() -> picker::Settled {
    let kind = SETTLED.load(Ordering::Acquire);
    picker::Settled::new((kind != NONE).then_some(kind))
}

fn see(target: Option<u32>, live: Option<FighterLook>) -> picker::Settled {
    let next = settled().see(target, live);
    SETTLED.store(next.kind().unwrap_or(NONE), Ordering::Release);
    next
}

/// The CPU's fighter entry was destroyed (leaving practice, or changing fighters): the
/// settlement ends with it. Generic session clears and Player 1 reloads do not come here.
pub(in crate::runtime) fn cpu_entry_departed() {
    SETTLED.store(NONE, Ordering::Release);
}

/// The picker gate's question for the live CPU kind; also notes the selection as settled when it is live.
pub(super) fn answers(wanted: u32, live: FighterLook) -> bool {
    TrioFighter::from_encoded(wanted).is_some_and(|fighter| {
        let settled = see(Some(wanted), Some(live)).is(wanted);
        picker::answers(FighterLook::relative(fighter), live, settled)
    })
}

pub(in crate::runtime) fn temporary(kind: u32) -> bool {
    TEMPORARY.load(Ordering::Acquire) == kind
}

pub(super) fn switching() -> bool {
    SWITCHING.load(Ordering::Acquire)
}

pub(in crate::runtime) fn restoring() -> bool {
    ORIGINAL.load(Ordering::Acquire) != NONE
}

/// Only the game frame calls the roster. The picker publishes its selection through the active drill.
pub(in crate::runtime) fn service_practice_cpu_selection() {
    let original = TrioFighter::from_encoded(ORIGINAL.load(Ordering::Relaxed)).map(|fighter| {
        FighterLook::exact(fighter.kind(), ORIGINAL_COSTUME.load(Ordering::Relaxed))
            .unwrap_or(FighterLook::relative(fighter))
    });
    let selected = super::cpu_selection();
    let (next, tick) = picker::tick(settled(), selected, original, scene::practice_scene().is_some(),
        || super::super::practice::active().is_some() && !super::running(),
        || picker::observable(selected, super::leaving_picker, || {
            (!roster::busy() && roster::cpu_reload_ready()).then(super::observed_cpu).flatten()
        }),
    );
    SETTLED.store(next.kind().unwrap_or(NONE), Ordering::Release);
    match tick {
        picker::Tick::Idle => return,
        picker::Tick::Left => {
            ORIGINAL.store(NONE, Ordering::Release);
            TEMPORARY.store(NONE, Ordering::Release);
            SWITCHING.store(false, Ordering::Release);
        }
        picker::Tick::OtherGame => SWITCHING.store(false, Ordering::Release),
        picker::Tick::Serve { target, observed, step } => {
            SWITCHING.store(step.switching, Ordering::Release);
            if step.request {
                if let Some(observed) = observed {
                    let previous = TEMPORARY.swap(target.kind(), Ordering::AcqRel);
                    if roster::request_practice_cpu(target) {
                        if selected.is_some() && original.is_none() {
                            ORIGINAL_COSTUME.store(observed.costume().unwrap_or(u8::MAX), Ordering::Relaxed);
                            ORIGINAL.store(observed.fighter.encoded(), Ordering::Release);
                        }
                    } else {
                        TEMPORARY.store(previous, Ordering::Release);
                    }
                }
            } else if observed.is_some() && selected.is_none() {
                ORIGINAL.store(NONE, Ordering::Release);
                TEMPORARY.store(NONE, Ordering::Release);
            }
        }
    }
}

pub(super) fn end_practice() {
    ORIGINAL.store(NONE, Ordering::Release);
    TEMPORARY.store(NONE, Ordering::Release);
    SETTLED.store(NONE, Ordering::Release);
    SWITCHING.store(false, Ordering::Release);
}
