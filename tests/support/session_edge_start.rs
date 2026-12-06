use std::cell::Cell;
use runtime::scene::{PRACTICE, Request, Session};
use model::scene::Scene;

mod model {
    pub mod lobby_flag {
        pub struct Scene { pub initialized: bool, pub mode: u32, pub melee: u8 }
        pub fn is_waiting_room(_: Scene) -> bool { false }
    }
    pub mod scene {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Scene { Training, Lobby }
        pub mod session {
            // PRACTICE_CLOCK
        }
    }
}
mod runtime {
    pub mod scene { pub use crate::model::scene::session::{PRACTICE, Request, Session}; }
}
fn initialize() {
    assert!(PRACTICE.sample(PRACTICE.observe(), Some(Scene::Training), true, true).is_none());
}
fn replace() {
    PRACTICE.finish(PRACTICE.player_destroyed().unwrap());
    initialize();
}

#[derive(Clone, Copy)]
enum Game { GuardEdge, Juggler }
#[derive(Clone, Copy)]
enum Drill { GuardEdge, Juggler }
impl Drill {
    fn from_game(game: Game) -> Option<Self> {
        Some(match game { Game::GuardEdge => Self::GuardEdge, Game::Juggler => Self::Juggler })
    }
}

thread_local! {
    static REPLACE_ON_OPPONENT: Cell<bool> = const { Cell::new(false) };
    static OPPONENT_KIND: Cell<u8> = const { Cell::new(0) };
}

mod cpu_level {
    pub fn drill_started() {}
}
mod edge {
    use super::*;
    use std::sync::atomic::{AtomicU8, Ordering};
    use runtime::scene;

    // START_REQUEST
    static RESTART: Request = Request::new();
    static P1_BUTTONS: AtomicU8 = AtomicU8::new(0);
    struct Config { opponent: [u8; 2] }
    struct ReadConfig;
    impl ReadConfig { fn read(&self) -> Config { Config { opponent: [41, 53] } } }
    static CONFIG: ReadConfig = ReadConfig;
    struct PublishOpponent;
    impl PublishOpponent {
        fn publish(&self, fighter: u8) {
            if REPLACE_ON_OPPONENT.with(|queued| queued.replace(false)) {
                replace();
            }
            OPPONENT_KIND.with(|opponent| opponent.set(fighter));
        }
    }
    static OPPONENT: PublishOpponent = PublishOpponent;
    fn clear_trap_publication(_: Session) {}

    // EDGE_START

    pub(super) fn pending(owner: Session) -> Option<u8> { pending_start(owner) }
    pub(super) fn take(owner: Session, value: u8) -> bool { take_start(owner, value) }
}

#[test]
fn successor_does_not_adopt_an_interrupted_worker_start() {
    initialize();
    let a = PRACTICE.current().unwrap();
    REPLACE_ON_OPPONENT.with(|queued| queued.set(true));
    edge::start(a, Game::GuardEdge, true);
    let b = PRACTICE.current().unwrap();
    assert_ne!(a, b);
    assert_eq!(edge::pending(b), None);
    assert!(!edge::take(a, 2));

    edge::start(b, Game::Juggler, false);
    assert_eq!(OPPONENT_KIND.with(Cell::get), 53);
    assert_eq!(edge::pending(b), Some(1));
    assert!(edge::take(b, 1));
    assert_eq!(edge::pending(b), None);
}

#[test]
fn old_worker_and_frame_cannot_replace_or_acknowledge_the_successors_start() {
    initialize();
    let a = PRACTICE.current().unwrap();
    edge::start(a, Game::GuardEdge, true);
    assert_eq!(edge::pending(a), Some(2));
    replace();
    let b = PRACTICE.current().unwrap();
    assert_eq!(edge::pending(b), None);
    edge::start(b, Game::Juggler, true);
    edge::start(a, Game::GuardEdge, false);
    assert_eq!(OPPONENT_KIND.with(Cell::get), 53);
    assert!(!edge::take(a, 2));
    assert_eq!(edge::pending(b), Some(2));

    // A newer value in the same practice also wins over a frame's older observation.
    edge::start(b, Game::Juggler, false);
    assert!(!edge::take(b, 2));
    assert!(edge::take(b, 1));
    assert_eq!(edge::pending(b), None);
}

