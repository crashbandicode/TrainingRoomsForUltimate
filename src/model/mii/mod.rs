//! Owned saved-Mii identity, discovery and selection. No native pointers or game writes.
#![forbid(unsafe_code)]
pub mod inventory;
pub mod backend;
pub mod capacity;
pub mod remembered;
pub mod editor_return;
pub mod lifetime;
pub mod native_values;
pub mod ordinary_player;
pub mod role_adapter;
pub mod saved;
pub mod selection;

pub mod ordinary_cpu;
pub mod draft;
pub mod inline_keyboard;
// C116.1 refactor WP5: exact identity receipts (5a) and the transition coordinator (5b/5c).
pub mod identity;
pub mod transition;

pub mod draft_store;
pub mod role_owner;
pub mod auto_init;
pub mod catalog_request;
pub mod replay;
pub mod editor_row;
pub mod ldn_handshake;
pub mod mii_setup;
