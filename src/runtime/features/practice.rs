//! rc.15 practice menu (`model::practice_games`): which practice game runs. Start and Stop are menu actions; the menu worker
//! sets the one value here, and the games read it on their own threads (an atomic only, never a lock). A game that is not
//! the running one reads its mode as Off and stops through its own Off path, so one game runs at a time.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::model::practice_games::Game;
use crate::runtime::diag_log::diagnostic;

/// The running game and activation number in the low 32 bits, and BTT's
/// native scene generation in the high 32 bits. Stop preserves both numbers.
static ACTIVE: AtomicU64 = AtomicU64::new(0);
pub const STARTING: u64 = 0x100;
const GAME_MASK: u64 = 0xff;
const ACTIVATION_STEP: u32 = 0x200;
const SCENE_SHIFT: u32 = 32;
const SCENE_STEP: u64 = 1 << SCENE_SHIFT;
const SCENE_MASK: u64 = !(SCENE_STEP - 1);

fn btt_scene_of(word: u64) -> u32 {
    (word >> SCENE_SHIFT) as u32
}

pub(super) fn btt_scene_generation() -> u32 {
    btt_scene_of(ACTIVE.load(Ordering::Acquire))
}

fn next_activation(word: u64, game: Game) -> u64 {
    let count = (word as u32 & !(GAME_MASK as u32 | STARTING as u32)).wrapping_add(ACTIVATION_STEP);
    (word & SCENE_MASK) | u64::from(count) | STARTING | u64::from(game.code())
}

/// The native mode tuple changed. BTT's course and Start belong to the old scene,
/// even when neither of its fighters receives another frame there.
pub(super) fn end_practice() {
    let _ = ACTIVE.fetch_update(Ordering::AcqRel, Ordering::Acquire, |word| {
        let retired = word & !(GAME_MASK | STARTING);
        Some(retired.wrapping_add(SCENE_STEP))
    });
    super::btt::retire_scene();
}

pub fn activation() -> (u64, Option<Game>) {
    let word = ACTIVE.load(Ordering::Acquire);
    let game = Game::from_code(word as u8);
    (word, game.filter(|_| crate::runtime::scene::PRACTICE.current().is_some()))
}

/// Place is carried in the request's low flags. The rest must identify the
/// completed BTT activation in the scene that still owns it.
pub(super) fn is_btt_start(request: u64) -> bool {
    let (activation, game) = activation();
    game == Some(Game::Btt) && request & !STARTING == activation
}

/// The game Start started last and Stop has not ended.
pub fn active() -> Option<Game> {
    activation().1
}

pub fn is(game: Game) -> bool {
    active() == Some(game)
}

/// How a game starts: Break the Targets in its placing view, Tech practice in its point picker or its wizard.
#[derive(Clone, Copy, Debug, Default)]
pub struct How {
    pub place_targets: bool,
    pub btt_path_entry: Option<crate::model::btt::PathEntry>,
    pub tech_point: bool,
    pub tech_wizard: bool,
    pub resume_parry: bool,
    pub edge_juggle_setup: bool,
    /// An asynchronous menu close is bound to the scene in which the menu opened.
    pub btt_menu_scene: Option<u32>,
}

/// Start `game` (the menu worker, at the close): it becomes the running game before its start trigger, so the game thread
/// that takes the trigger reads it on. Any other game stops on its next frame.
pub fn start(game: Game, how: How, origin: crate::model::scene::session::Session) {
    if !crate::runtime::scene::PRACTICE.owns(origin) { return; }
    if crate::model::edge_juggle::Drill::from_game(game).is_some_and(|drill| !super::edge_juggle::allowed(drill)) {
        return;
    }
    let scene = btt_scene_generation();
    let start_scene = how.btt_menu_scene.unwrap_or(scene);
    if scene != start_scene {
        return;
    }
    if game == Game::Btt && how.btt_path_entry.is_some_and(|entry| super::btt::open_placing_entry(start_scene, entry)) {
        return;
    }
    // A running game's settings apply at its next Start: each game latches its own here or when the Start reaches it.
    super::btt::COURSE.cancel();
    super::states::cancel_buffs(origin);
    super::hitbox::practice_started();
    if game != Game::Parry {
        super::parry::stopped();
    }
    // Eggs-ercise and direct Tech arm before Start. A custom Tech point is confirmed on the fighter's frame.
    let direct_tech = game == Game::Tech && !how.tech_point && !how.tech_wizard && !super::tech::custom_surface();
    let roles = match game {
        Game::Eggs => super::hitbox::target_buff_roles(Game::Eggs),
        Game::Tech if direct_tech => super::states::PLAYER,
        _ => 0,
    };
    super::states::request_buffs_for(origin, roles);
    let Ok(before) = ACTIVE.fetch_update(Ordering::AcqRel, Ordering::Acquire, |word| {
        (crate::runtime::scene::PRACTICE.owns(origin) && btt_scene_of(word) == start_scene).then(|| next_activation(word, game))
    }) else { return; };
    let next = next_activation(before, game);
    if game != Game::Eggs && Game::from_code(before as u8) == Some(Game::Eggs) { super::hitbox::stop_progress(origin); }
    match game {
        Game::Eggs => super::hitbox::eggs_start(),
        Game::Btt => super::btt::start(how.place_targets, next & !STARTING, how.btt_path_entry),
        Game::Mashout => super::mashout::start(origin),
        Game::Parry => super::parry::start(how.resume_parry),
        Game::GuardEdge | Game::Juggler | Game::LedgeTrap => super::edge_juggle::start(origin, game, how.edge_juggle_setup),
        Game::Tech => super::tech::start(origin, how.tech_point, how.tech_wizard, !direct_tech),
    }
    if ACTIVE.compare_exchange(next, next & !STARTING, Ordering::AcqRel, Ordering::Acquire).is_err() {
        return;
    }
    diagnostic(format_args!("[Practice] start game={game:?} how={how:?}"));
}

/// The running drill writes this role's damage itself (`model::practice_games::Game::sets_damage`).
pub(super) fn sets_damage(cpu: bool) -> bool {
    active().is_some_and(|game| game.sets_damage(cpu, super::hitbox::egg_cpu_target()))
}

/// Stop the running game (the menu worker, Stop with the menu open).
pub fn stop(origin: crate::model::scene::session::Session) {
    if !crate::runtime::scene::PRACTICE.owns(origin) { return; }
    super::btt::COURSE.cancel();
    let was = Game::from_code(ACTIVE.fetch_and(!GAME_MASK, Ordering::AcqRel) as u8);
    if was == Some(Game::Eggs) { super::hitbox::stop_progress(origin); }
    super::states::cancel_buffs(origin);
    super::edge_juggle::stopped(origin);
    super::parry::stopped();
    diagnostic(format_args!("[Practice] stop game={was:?}"));
}

/// End the named game from its frame or input path, if the menu still owns that game.
pub fn finish(game: Game) {
    let word = ACTIVE.load(Ordering::Acquire);
    if word as u8 == game.code() {
        let _ = ACTIVE.compare_exchange(word, word & !GAME_MASK, Ordering::AcqRel, Ordering::Acquire);
    }
}

/// Refuse only the activation that entered its native setup.
pub(super) fn finish_activation(origin: crate::runtime::scene::Session, activation: u64) {
    if crate::runtime::scene::PRACTICE.owns(origin) {
        let _ = ACTIVE.compare_exchange(activation, activation & !GAME_MASK, Ordering::AcqRel, Ordering::Acquire);
    }
}

/// A session stays stoppable while the player is setting it up or viewing its result.
pub fn session_status(game: Game) -> crate::model::practice_games::SessionStatus {
    use crate::model::practice_games::SessionStatus;
    match game {
        Game::Btt => super::btt::session_status(),
        Game::Eggs if super::hitbox::eggs_finished() => SessionStatus::Finished,
        Game::Tech if super::tech::starting() || super::tech::placing() || super::tech::wizard_active() => SessionStatus::Preparing,
        Game::GuardEdge | Game::Juggler | Game::LedgeTrap if super::edge_juggle::wizard_active() => SessionStatus::Preparing,
        _ => SessionStatus::Running,
    }
}

/// The game the menu can stop, including an Eggs-ercise result that can still be restarted.
pub fn running() -> Option<Game> {
    let game = active()?;
    let live = match game {
        Game::Eggs => super::hitbox::eggs_running(),
        Game::Btt => super::btt::running() || super::btt::starting(),
        Game::Tech => super::tech::running() || super::tech::starting(),
        // Mash out has no end of its own: each result re-arms the next attempt until Stop.
        Game::Mashout => true,
        Game::Parry => super::parry::on(),
        Game::GuardEdge | Game::Juggler | Game::LedgeTrap => true,
    };
    live.then_some(game)
}
