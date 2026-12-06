//! What the menu worker asks of the game, handed to the game (lead ruling 2026-11-02: the worker reads no game state, so an action that
//! reads or writes the game runs where the game is). One atomic per request, no allocation. The item request is taken on Player 1's frame
//! (`lobby::frame`), with the roster's other per-frame steps, not on the Training layout's tick: that tick runs on the game's task workers
//! (hot-slots hook-thread table 2026-11-09), and the item engine takes the source lock (`character_sources::STATE`) that the menu worker's
//! roster re-plan holds, the rc.6 freeze class (`tests/lock_order.rs`).

use crate::runtime::scene::{Request, PRACTICE};

static GIVE_ITEM: Request = Request::new();

pub fn give_item(item: u8) {
    if let Some(origin) = super::worker::menu_session() {
        GIVE_ITEM.post(&PRACTICE, origin, item);
    }
}

pub fn take_give_item() -> Option<usize> {
    GIVE_ITEM.take(&PRACTICE).map(usize::from)
}
