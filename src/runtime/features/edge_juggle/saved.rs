//! The menu worker's saved-set-up requests and the fighter frame's answers.
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use hos_lock::{Published, TripleBuffer};

use super::{setup_stage_at, Engine, ENGINE};
use crate::model::edge_juggle::{perfect::Segment, saved::{self, Fit, StageKey}, Drill, Kept};
use crate::runtime::{game::natives, scene};

#[derive(Clone, Copy)]
struct Ask {
    drill: Drill,
    key: StageKey,
    p1: [f32; 2],
    run: Segment,
}

static STAGE: AtomicU64 = AtomicU64::new(u64::MAX);
static ASK: Published<Option<Ask>> = Published::new(None);
static ASK_SEEN: AtomicU32 = AtomicU32::new(0);
static ANSWER: AtomicU32 = AtomicU32::new(0);
static LOAD: Published<Option<(Drill, StageKey, Kept)>> = Published::new(None);
static LOAD_SEEN: AtomicU32 = AtomicU32::new(0);
/// One writer: the fighter frame under the engine lock. One reader: the menu worker.
static KEPT: TripleBuffer<[Option<(StageKey, Kept)>; 3]> = TripleBuffer::new([None; 3]);

/// Answer the worker's floor check and adopt loads on Player 1's frame.
pub(super) unsafe fn menu_pass(fighter: usize) {
    if scene::practice_scene().is_none() { return; }
    let id = natives::stage_id();
    let Some(form) = natives::stage_form(id) else { return };
    let now = (id, form);
    STAGE.store(((id as u32 as u64) << 32) | u64::from(form), Ordering::Release);
    let generation = ASK.generation();
    if generation != ASK_SEEN.load(Ordering::Acquire) {
        match ASK.read() {
            None => ASK_SEEN.store(generation, Ordering::Release),
            Some(ask) => {
                let Some(p1) = natives::module_accessor(0).filter(|&p1| p1 == natives::fighter_accessor(fighter)) else { return };
                let found = setup_stage_at(p1, ask.drill, ask.p1).map(|(stage, _)| stage.ledges);
                let code = match saved::fit(now, ask.key, ask.run, found) {
                    Fit::Loads => 1,
                    Fit::OtherFloor => 2,
                    Fit::Unread => 3,
                };
                ANSWER.store((generation << 2) | code, Ordering::Release);
                ASK_SEEN.store(generation, Ordering::Release);
            }
        }
    }
    if LOAD.generation() != LOAD_SEEN.load(Ordering::Acquire) {
        if let Some(mut engine) = ENGINE.try_lock() { apply(&mut engine); }
    }
}

/// Apply pending loads and publish changed kept starts from the fighter frame.
pub(super) fn apply(engine: &mut Engine) {
    if let Some(Some((drill, key, kept))) = LOAD.read_if_newer(&LOAD_SEEN) {
        engine.kept[drill as usize] = Some((key, kept));
        engine.own_floor[drill as usize] = true;
        engine.kept_dirty = true;
    }
    if engine.kept_dirty {
        KEPT.write(engine.kept);
        engine.kept_dirty = false;
    }
}

/// The latest stage and form seen by the fighter frame.
pub fn stage() -> Option<StageKey> {
    let key = STAGE.load(Ordering::Acquire);
    (key != u64::MAX).then_some(((key >> 32) as u32 as i32, key as u32))
}

/// This drill's kept start, if it belongs to the current stage.
pub fn kept(drill: Drill) -> Option<Kept> {
    let now = stage()?;
    KEPT.read().0[drill as usize].filter(|(key, _)| *key == now).map(|(_, kept)| kept)
}

/// Ask the fighter frame to check the saved floor.
pub fn ask(drill: Drill, key: StageKey, p1: [f32; 2], run: Segment) -> u32 {
    ASK.publish(Some(Ask { drill, key, p1, run }));
    ASK.generation()
}

/// The answer to a floor check, once published.
pub fn answer(generation: u32) -> Option<Fit> {
    let answer = ANSWER.load(Ordering::Acquire);
    if answer >> 2 != generation { return None; }
    match answer & 3 {
        1 => Some(Fit::Loads),
        2 => Some(Fit::OtherFloor),
        3 => Some(Fit::Unread),
        _ => None,
    }
}

/// Post a kept start for adoption by the fighter frame.
pub fn load(drill: Drill, key: StageKey, kept: Kept) {
    LOAD.publish(Some((drill, key, kept)));
}
