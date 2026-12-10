//! Shared rules interface for the trace editor. The menu worker owns writes; hook readers never wait.
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use hos_lock::Mutex;
use crate::model::{
    btt_precision::{QuizDeal, QuizDraw},
    frame::Text,
    hitbox_choice::{CourseOptions, CoursePrecision, CourseSelection},
    practice_games::Game,
    settings::Snapshot,
    trace_hit::TraceKey,
};
use super::btt;

pub(super) struct EggRules {
    pub(super) definition: CoursePrecision,
    pub(super) draw: QuizDeal,
    pub(super) captions: Vec<Text<64>>,
    pin: bool,
    projectiles: bool,
    progress: [bool; 3],
    strength: Option<usize>,
}

impl EggRules {
    const DEFAULT: Self = Self { definition: CoursePrecision {
        selections: Vec::new(),
        options: CourseOptions { flash: false, counters: false, random: false, any_hit: false },
    }, projectiles: true, draw: QuizDeal::EMPTY, captions: Vec::new(), pin: false, progress: [false; 3], strength: None };
}

static EDITING: Mutex<EggRules> = Mutex::new(EggRules::DEFAULT);
static PLAYING: Mutex<EggRules> = Mutex::new(EggRules::DEFAULT);
static RESTRICTED: AtomicBool = AtomicBool::new(false);
static PROJECTILES: AtomicBool = AtomicBool::new(true);
static QUIZ_PIN: AtomicBool = AtomicBool::new(false);
static BEST_GROUP: AtomicU64 = AtomicU64::new(0);

pub(crate) fn publish(snapshot: &Snapshot) {
    let mut rules = EDITING.lock();
    rules.definition = snapshot.egg_precision();
    let book = snapshot.egg_names(&rules.definition);
    let table = crate::model::move_names::PUBLISHED.table();
    rules.captions = rules.definition.selections.iter().map(|c| {
        use core::fmt::Write;
        let mut text = Text::new();
        let _ = write!(text, "{} · #{}", book[&c.number].caption(table), c.number);
        text
    }).collect();
    // Names can change during a run. Its challenge (and any since-removed choices) still belongs to Start.
    let mut playing = PLAYING.lock();
    let EggRules { definition, captions, .. } = &mut *playing;
    for (c, label) in definition.required_hits().iter().zip(captions) {
        if let Some(i) = rules.definition.selections.iter().position(|e| e == c) { *label = rules.captions[i]; }
    }
    drop(playing);
    rules.pin = snapshot.get("eggsercise_quiz_pin").is_some_and(|row| row.get(1) == Some(&1));
    rules.draw.policy = match snapshot.get("eggsercise_quiz_draw").and_then(|r| r.iter().position(|&v| v == 1)) {
        Some(1) => QuizDraw::Bag, Some(2) => QuizDraw::Keep, _ => QuizDraw::Any,
    };
    rules.projectiles = snapshot.get("eggsercise_projectiles").is_none_or(|row| row.get(1) == Some(&1));
    use crate::model::egg_progress::{TRACK, ADAPTIVE, ADAPT_TO};
    rules.progress = [TRACK, ADAPTIVE, ADAPT_TO].map(|name| snapshot.get(name).is_some_and(|r| r.get(1) == Some(&1)));
    rules.strength = snapshot.get(crate::model::egg_progress::STRENGTH).and_then(|r| r.iter().position(|&v| v == 1));
}

pub(super) fn latch_eggs() -> Option<crate::model::egg_progress::Settings> {
    let editing = EDITING.lock();
    let mut live = PLAYING.lock();
    live.definition.clone_from(&editing.definition);
    if live.definition.options.random { live.captions.clone_from(&editing.captions); } else { live.captions.clear(); }
    QUIZ_PIN.store(editing.pin && !live.captions.is_empty(), Ordering::Release);
    live.draw = QuizDeal::prepare(editing.draw.policy, live.definition.required_hits().len());
    live.projectiles = editing.projectiles;
    BEST_GROUP.store(live.definition.egg_best_group(live.projectiles, live.draw.policy), Ordering::Release);
    PROJECTILES.store(live.projectiles, Ordering::Release);
    RESTRICTED.store(!live.definition.required_hits().is_empty(), Ordering::Release);
    editing.progress[0].then(|| crate::model::egg_progress::Settings {
        definition: editing.definition.clone(), captions: editing.captions.iter().map(Text::string_lossy).collect(),
        adaptive: editing.progress[1], accuracy_view: editing.progress[2] && editing.definition.counts_egg_accuracy(),
        strength: editing.strength,
    })
}

pub(crate) fn egg_rules_needed() -> bool { RESTRICTED.load(Ordering::Acquire) }
pub(super) fn quiz_pin() -> bool { QUIZ_PIN.load(Ordering::Acquire) }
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
