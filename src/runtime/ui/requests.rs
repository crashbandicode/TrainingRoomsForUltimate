//! What the menu worker asks of the game, handed to the game (lead ruling 2026-11-02: the worker reads no game state, so an action that
//! reads or writes the game runs where the game is). One atomic per request, no allocation. The item request is taken on Player 1's frame
//! (`lobby::frame`), with the roster's other per-frame steps, not on the Training layout's tick: that tick runs on the game's task workers
//! (hot-slots hook-thread table 2026-11-09), and the item engine takes the source lock (`character_sources::STATE`) that the menu worker's
//! roster re-plan holds, the rc.6 freeze class (`tests/lock_order.rs`).

use crate::runtime::scene::{Request, PRACTICE};

static GIVE_ITEM: Request = Request::new();

/// The menu worker publishes its latest Start or Stop. The P1 input poll applies
/// it on the game thread, including while the menu still has the fighters paused.
pub(crate) mod practice {
    use crate::model::practice_games::Game;
    use crate::runtime::{features, scene};
    use hos_lock::TripleBuffer;

    pub(crate) use features::practice::How;
    type Command = (scene::Session, Option<(Game, How)>);
    static PENDING: TripleBuffer<Option<Command>> = TripleBuffer::new(None);

    pub(crate) fn post_start(game: Game, how: How) {
        if let Some(owner) = super::super::worker::menu_session() {
            match game {
                Game::Eggs => features::hitbox::prepare_eggs(),
                Game::Btt => features::btt::prepare_start(),
                _ => {}
            }
            PENDING.write(Some((owner, Some((game, how)))));
        }
    }

    pub(crate) fn post_stop() {
        if let Some(owner) = super::super::worker::menu_session() {
            PENDING.write(Some((owner, None)));
        }
    }

    pub(crate) fn service() {
        features::hitbox::service_progress_control();
        let (Some((owner, command)), true) = PENDING.read() else { return };
        if scene::receipt() != Some(owner) { return; }
        match command {
            Some((game, how)) => features::practice::start(game, how, owner),
            None => features::practice::stop(owner),
        }
    }
}

pub fn give_item(item: u8) {
    if let Some(origin) = super::worker::menu_session() {
        GIVE_ITEM.post(&PRACTICE, origin, item);
    }
}

pub fn clear_give_item() { GIVE_ITEM.clear(); }

pub fn take_give_item(owner: crate::runtime::scene::Session) -> Option<usize> {
    GIVE_ITEM.take_for(&PRACTICE, owner).map(usize::from)
}
