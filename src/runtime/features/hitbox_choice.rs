//! Shared rules interface for the trace editor. The menu worker owns writes; hook readers never wait.
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use hos_lock::{Mailbox, Mutex};
use crate::model::{
    btt::CourseFence,
    hitbox_choice::{CourseEdit, CourseOptions, CoursePrecision, CourseSelection},
    practice_games::Game,
    settings::Snapshot,
    trace_hit::TraceKey,
};
use super::{btt, practice};

struct EggRules {
    definition: CoursePrecision,
    projectiles: bool,
}

impl EggRules {
    const DEFAULT: Self = Self { definition: CoursePrecision {
        selections: Vec::new(),
        options: CourseOptions { flash: false, counters: false, random: false, any_hit: false },
    }, projectiles: true };
}

static EDITING: Mutex<EggRules> = Mutex::new(EggRules::DEFAULT);
static PLAYING: Mutex<EggRules> = Mutex::new(EggRules::DEFAULT);
static RESTRICTED: AtomicBool = AtomicBool::new(false);
static PROJECTILES: AtomicBool = AtomicBool::new(true);
static BEST_GROUP: AtomicU64 = AtomicU64::new(0);
static EDITS: Mailbox<(u32, CourseEdit), { CourseFence::CAPACITY }> = Mailbox::new();

pub(crate) fn publish(snapshot: &Snapshot) {
    let mut rules = EDITING.lock();
    rules.definition = snapshot.egg_precision();
    rules.projectiles = snapshot.get("eggsercise_projectiles").is_none_or(|row| row.get(1) == Some(&1));
}

pub(crate) fn latch_eggs() {
    let editing = EDITING.lock();
    let mut live = PLAYING.lock();
    live.definition.clone_from(&editing.definition);
    live.projectiles = editing.projectiles;
    BEST_GROUP.store(live.definition.egg_best_group(live.projectiles), Ordering::Release);
    PROJECTILES.store(live.projectiles, Ordering::Release);
    RESTRICTED.store(!live.definition.required_hits().is_empty(), Ordering::Release);
}

pub(crate) fn egg_rules_needed() -> bool { RESTRICTED.load(Ordering::Acquire) }
pub(crate) fn eggs_projectiles() -> bool { PROJECTILES.load(Ordering::Acquire) }
pub(crate) fn egg_best_group() -> u64 { BEST_GROUP.load(Ordering::Acquire) }

pub(crate) fn with_egg_run<R>(read: impl FnOnce(Option<&CoursePrecision>) -> R) -> R {
    let rules = PLAYING.try_lock();
    read(rules.as_ref().map(|r| &r.definition))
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

pub(crate) fn edit(owner: Game, edit: CourseEdit) -> bool {
    match owner {
        Game::Btt => match edit {
            CourseEdit::Toggle(choice) => btt::toggle_trace(choice.key, choice.number),
            CourseEdit::Remove(key) => btt::remove_trace(key),
            CourseEdit::Clear => btt::clear_trace(),
            CourseEdit::Options(options) => btt::set_course_options(options),
        },
        Game::Eggs => {
            let posted = EDITS.post((practice::btt_scene_generation(), edit));
            if posted { crate::runtime::ui::worker::wake(); }
            posted
        }
        _ => false,
    }
}

pub(crate) fn service(mut apply: impl FnMut(CourseEdit)) {
    EDITS.drain(|(generation, edit)| {
        if generation == practice::btt_scene_generation() && crate::runtime::ui::facts::fact_practice_enabled() {
            apply(edit);
        }
    });
}
