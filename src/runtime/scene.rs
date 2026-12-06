//! The scene wrapper (decision D4): the widened `is_training_mode()` every package calls instead of the raw game predicate.
//! Pure rule in `model::scene`; the facts are read here. Owned by package 6 (the lobby engine sets `lobby_active`, the
//! hot-swap engine sets `HOT_SWAP_IN_PROGRESS` and holds the install gate).
//!
//! Part of the Switch build.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::model::scene::{self, Facts, Scene};
use crate::runtime::{game, published};
use scene::session::{self, Departure};
pub(crate) use scene::session::{Request, Session, PRACTICE};

fn eligible_with(waiting: impl FnOnce() -> bool) -> Option<Scene> {
    let words = crate::runtime::lobby::game_mode::current().map(|m| crate::model::lobby_flag::Scene {
        initialized: m.initialized, mode: m.mode, melee: m.melee,
    });
    let in_room = words.is_some_and(crate::model::lobby_flag::is_waiting_room);
    session::eligible(game::is_training_mode(), words, in_room && waiting())
}

fn eligible() -> Option<Scene> { eligible_with(lobby_active) }

/// The stage loader can precede both the waiting HUD and fighter initialization.
pub(super) fn stage_eligible() -> Option<Scene> {
    eligible_with(|| lobby_active() || published::live().is_some_and(|live|
        live.menu.lobby_practice == crate::engine::compat::menu::OnOff::ON))
}

/// The game callback takes its observation before reading the native entry. Destruction
/// invalidates an interrupted observation even if the allocator reuses the address.
pub(crate) fn poll(initialized_player: bool) {
    let before = PRACTICE.observe();
    let scene = eligible();
    crate::runtime::features::stage_hazards::poll(scene);
    let same_swap = before.session().is_some_and(|s| Some(s.scene()) == scene)
        && published::HOT_SWAP_IN_PROGRESS.load(Ordering::Acquire);
    let present = scene.is_some() && (same_swap || unsafe { game::natives::fighter_entry(0) != 0 });
    if let Some(end) = PRACTICE.sample(before, scene, present, initialized_player) {
        depart(end);
    }
}

pub(crate) fn player_destroyed() {
    if let Some(end) = PRACTICE.player_destroyed() {
        depart(end);
    }
}

fn depart(end: Departure) {
    crate::runtime::features::session::end(end.owner);
    PRACTICE.finish(end);
}

/// The receipt and a fresh mode check are both needed at native consumers. A suspended
/// in-place swap still belongs to its original session.
#[inline(never)]
pub(crate) fn receipt() -> Option<Session> {
    PRACTICE.current().filter(|s| eligible() == Some(s.scene()) && PRACTICE.owns(*s))
}

/// An admitted draw keeps its exact practice. Before P1 is present a layout can still register
/// and draw under its existing mode rules, but that draw cannot cross a mode or generation change.
/// The compact form uses the low three phase bits and all 53 generation bits, with no truncation.
pub(crate) fn layout_stamp(origin: Option<Session>) -> usize {
    let (generation, phase) = match origin {
        Some(s) => (s.generation(), if s.scene() == Scene::Training { 1 } else { 2 }),
        None => (PRACTICE.observe().generation(), match eligible_with(|| true) {
            Some(Scene::Training) => 3, Some(Scene::Lobby) => 4, None => 5,
        }),
    };
    ((generation << 3) | phase) as usize
}

#[inline(never)]
pub(crate) fn layout_write_admitted() -> bool {
    crate::runtime::ui::draw_scope::admitted(|| layout_stamp(receipt()))
}

/// Cleanup can return a native field to this generation until the player is destroyed or a new practice starts.
#[inline(never)]
pub(crate) fn can_return_to(origin: Session) -> bool {
    receipt() == Some(origin) || PRACTICE.retiring_before_replacement(origin) || PRACTICE.closed_without_destruction(origin)
}

/// A return to a retained native UI or camera owner also requires the original native mode.
#[inline(never)]
pub(crate) fn can_return_in_mode(owner: Session) -> bool {
    can_return_to(owner) && eligible_with(|| true) == Some(owner.scene()) && can_return_to(owner)
}

static LOBBY_ACTIVE: AtomicBool = AtomicBool::new(false);

/// The lobby engine's activation (lobby practice owns the waiting-room session). Package 2's CPU role scene follows it
/// through `cpu::set_lobby`, which the lobby engine also calls.
pub fn set_lobby_active(on: bool) {
    LOBBY_ACTIVE.store(on, Ordering::Release);
    if !on && PRACTICE.current().is_some_and(|s| s.scene() == Scene::Lobby) { poll(false); }
}

pub fn lobby_active() -> bool {
    LOBBY_ACTIVE.load(Ordering::Acquire)
}

/// The live mode words are the waiting room. Unreadable words are not: a stale practice flag then cannot answer.
pub fn waiting_room_now() -> bool {
    crate::runtime::lobby::game_mode::current().is_some_and(|mode| {
        crate::model::lobby_flag::is_waiting_room(crate::model::lobby_flag::Scene {
            initialized: mode.initialized,
            melee: mode.melee,
            mode: mode.mode,
        })
    })
}

/// The lobby term of the widened predicate: the cached flag and the live waiting room, both.
pub fn lobby_term() -> bool {
    receipt().is_some_and(|s| s.scene() == Scene::Lobby)
}

/// What the runtime knows now (the game's native predicate is read through its guarded Called site).
pub fn facts() -> Facts {
    let scene = receipt().map(Session::scene);
    Facts {
        native_training: scene == Some(Scene::Training),
        lobby_active: scene == Some(Scene::Lobby),
        waiting_room: scene == Some(Scene::Lobby),
        busy: published::HOT_SWAP_IN_PROGRESS.load(Ordering::Acquire),
    }
}

/// The widened predicate: false while a hot swap runs, otherwise native Training or an active lobby practice.
pub fn is_training() -> bool {
    scene::is_training(facts())
}

/// Where the practice behaviours are live right now.
pub fn current() -> Option<Scene> {
    scene::scene(facts())
}

/// Where practice is live now, including during a fighter swap.
pub fn practice_scene() -> Option<Scene> {
    scene::practice(facts())
}

/// The game's own predicate alone (native Training, not widened): for the few rules the specs bind to native Training only
/// (the reset check, hazards).
pub fn is_native_training() -> bool {
    game::is_training_mode()
}