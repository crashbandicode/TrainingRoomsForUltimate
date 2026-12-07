//! Shared rules interface for the trace editor. The menu worker owns writes; hook readers never wait.
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use hos_lock::Mutex;
use crate::model::{
    btt_precision::{QuizDeal, QuizDraw},
    hitbox_choice::{CourseOptions, CoursePrecision, CourseSelection},
    practice_games::Game,
    settings::Snapshot,
    trace_hit::TraceKey,
};
use super::btt;

pub(super) struct EggRules {
    pub(super) definition: CoursePrecision,
    pub(super) draw: QuizDeal,
    projectiles: bool,
}

impl EggRules {
    const DEFAULT: Self = Self { definition: CoursePrecision {
        selections: Vec::new(),
        options: CourseOptions { flash: false, counters: false, random: false, any_hit: false },
    }, projectiles: true, draw: QuizDeal { policy: QuizDraw::Any } };
}

static EDITING: Mutex<EggRules> = Mutex::new(EggRules::DEFAULT);
static PLAYING: Mutex<EggRules> = Mutex::new(EggRules::DEFAULT);
static RESTRICTED: AtomicBool = AtomicBool::new(false);
static PROJECTILES: AtomicBool = AtomicBool::new(true);
static BEST_GROUP: AtomicU64 = AtomicU64::new(0);

pub(crate) fn publish(snapshot: &Snapshot) {
    let mut rules = EDITING.lock();
    rules.definition = snapshot.egg_precision();
    rules.draw.policy = match snapshot.get("eggsercise_quiz_draw").and_then(|r| r.iter().position(|&v| v == 1)) {
        Some(1) => QuizDraw::Bag, Some(2) => QuizDraw::Keep, _ => QuizDraw::Any,
    };
    rules.projectiles = snapshot.get("eggsercise_projectiles").is_none_or(|row| row.get(1) == Some(&1));
}

pub(crate) fn latch_eggs() {
    let editing = EDITING.lock();
    let mut live = PLAYING.lock();
    live.definition.clone_from(&editing.definition);
    live.draw = QuizDeal::prepare(editing.draw.policy, live.definition.required_hits().len());
    live.projectiles = editing.projectiles;
    BEST_GROUP.store(live.definition.egg_best_group(live.projectiles), Ordering::Release);
    PROJECTILES.store(live.projectiles, Ordering::Release);
    RESTRICTED.store(!live.definition.required_hits().is_empty(), Ordering::Release);
}

pub(crate) fn egg_rules_needed() -> bool { RESTRICTED.load(Ordering::Acquire) }
pub(crate) fn eggs_projectiles() -> bool { PROJECTILES.load(Ordering::Acquire) }
pub(crate) fn egg_best_group() -> u64 { BEST_GROUP.load(Ordering::Acquire) }

pub(super) fn with_egg_run<R>(read: impl FnOnce(Option<&mut EggRules>) -> R) -> R {
    read(PLAYING.try_lock().as_deref_mut())
}

pub(crate) fn with_rules<R>(owner: Game, read: impl FnOnce(Option<(&[CourseSelection], CourseOptions)>) -> R) -> R {
    match owner {
        Game::Btt => btt::with_course_rules(read),
        Game::Eggs => {
            let rules = EDITING.try_lock();
            read(rules.as_ref().map(|r| (r.definition.selections.as_slice(), r.definition.options)))
        }
        _ => read(None),
    }
}

pub(crate) fn selected_number(owner: Game, key: TraceKey) -> Option<u32> {
    if owner == Game::Btt { return btt::selected_number(key); }
    with_rules(owner, |rules| crate::model::hitbox_choice::selected_number(rules?.0, key))
}
