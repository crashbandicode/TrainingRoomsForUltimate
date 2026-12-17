//! The pure half of the plugin (playbook layout: pure logic with host tests here, hooks in
//! `runtime`, which exists only for the Switch). Nothing in this tree reads or writes the game or
//! depends on the Switch target. Tests include these files by path (see `tests/`), because the crate
//! is a `cdylib` only and so cannot be linked by integration tests. The `#[path]` attributes name each
//! submodule file relative to `src/`, which resolves the same whether this file is the crate's own
//! module or is included by path from a test.

#[path = "model/ui/adapter.rs"]
pub mod adapter;
#[path = "model/ui/events.rs"]
pub mod ui_events;
#[path = "model/wizard.rs"]
pub mod wizard;
#[path = "model/ui/readiness.rs"]
pub mod readiness;
#[path = "model/ui/catalog.rs"]
pub mod catalog;
#[path = "model/archive_name.rs"]
pub mod archive_name;
#[path = "model/archive_recipe.rs"]
pub mod archive_recipe;
#[path = "model/archive_slots.rs"]
pub mod archive_slots;
#[path = "model/build_split.rs"]
pub mod build_split;
#[path = "model/cpu/mod.rs"]
pub mod cpu;
#[path = "model/capture_settings.rs"]
pub mod capture_settings;
#[path = "model/capture_id.rs"]
pub mod capture_id;
#[path = "model/capabilities.rs"]
pub mod capabilities;
#[path = "model/chords.rs"]
pub mod chords;
#[path = "model/damage_display.rs"]
pub mod damage_display;
#[path = "model/developer_ini.rs"]
pub mod developer_ini;
#[path = "model/developer_debug.rs"]
pub mod developer_debug;
#[path = "model/developer_reload.rs"]
pub mod developer_reload;
#[path = "model/deluxe_overlay.rs"]
pub mod deluxe_overlay;
#[path = "model/late_hud.rs"]
pub mod late_hud;
#[path = "model/cut_file.rs"]
pub mod cut_file;
#[cfg(any(test, target_os = "switch"))]
#[path = "model/hw_evidence.rs"]
pub(crate) mod hw_evidence;
#[path = "model/diag_ring.rs"]
pub mod diag_ring;
#[path = "model/factory.rs"]
pub mod factory;
#[path = "model/guard.rs"]
pub mod guard;
#[path = "model/own_patches.rs"]
pub mod own_patches;
#[path = "model/hook_stats.rs"]
pub mod hook_stats;
#[path = "model/kirby_copy_pair.rs"]
pub mod kirby_copy_pair;
#[path = "model/input_adapter.rs"]
pub mod input_adapter;
#[path = "model/input_pending.rs"]
pub mod input_pending;
#[path = "model/ini_files.rs"]
pub mod ini_files;
#[path = "model/pending_write.rs"]
pub mod pending_write;
#[path = "model/input_delay.rs"]
pub mod input_delay;
#[path = "model/frame_strip.rs"]
pub mod frame_strip;
#[path = "model/move_names.rs"]
pub mod move_names;
#[path = "model/aim.rs"]
pub mod aim;
#[path = "model/action.rs"]
pub mod action;
#[path = "model/frame_strip_plan.rs"]
pub mod frame_strip_plan;
#[path = "model/game_speed.rs"]
pub mod game_speed;
#[path = "model/strip_scroll.rs"]
pub mod strip_scroll;
/// rc.8 R2: the waiting-room practice's 2/3 pace and x1.5 extra pass.
#[path = "model/lobby_speed.rs"]
pub mod lobby_speed;
#[path = "model/combo.rs"]
pub mod combo;
/// One drill, and a sequence's streak. Make combo does not change the drill.
#[path = "model/drill.rs"]
pub mod drill;
#[path = "model/combo_plan.rs"]
pub mod combo_plan;
#[path = "model/combo_record.rs"]
pub mod combo_record;
#[path = "model/install_line.rs"]
pub mod install_line;
#[path = "model/main_image.rs"]
pub mod main_image;
#[path = "model/lra_reset.rs"]
pub mod lra_reset;
#[path = "model/macro_handoff.rs"]
pub mod macro_handoff;
#[path = "model/menu/mod.rs"]
pub mod menu;
#[path = "model/menu_shortcuts.rs"]
pub mod menu_shortcuts;
#[path = "model/menu_read.rs"]
pub mod menu_read;
#[path = "model/migration.rs"]
pub mod migration;
#[path = "model/scene.rs"]
pub mod scene;
#[path = "model/lobby_flag.rs"]
pub mod lobby_flag;
#[path = "model/migration_run.rs"]
pub mod migration_run;
#[path = "model/notify.rs"]
pub mod notify;
#[path = "model/nro_load.rs"]
pub mod nro_load;
#[path = "model/recording.rs"]
pub mod recording;
#[path = "model/trim.rs"]
pub mod trim;
#[path = "model/record_place.rs"]
pub mod record_place;
#[path = "model/numbered_picker.rs"]
pub mod numbered_picker;
/// The recording pop-up, the Recording page's library, and the file screens.
#[path = "model/recording_menu.rs"]
pub mod recording_menu;
/// Ordered ids for chains and sequences. No engine import: a by-path test of this file has none.
#[path = "model/ordered_ids.rs"]
pub mod ordered_ids;
#[path = "model/pause_helper.rs"]
pub mod pause_helper;
#[path = "model/swap/choices.rs"]
pub(crate) mod fighter_choices;
#[path = "model/swap/stock_costume_names.rs"]
pub(crate) mod stock_costume_names;
#[path = "model/swap/trio.rs"]
pub mod trio;
#[path = "model/swap/ordered_roster.rs"]
pub mod ordered_roster;
#[path = "model/mashout.rs"]
pub mod mashout;
#[path = "model/edge_juggle.rs"]
pub mod edge_juggle;
#[path = "model/practice_games.rs"]
pub mod practice_games;
#[path = "model/settings.rs"]
pub mod settings;
#[path = "model/tech_settings.rs"]
pub mod tech_settings;
#[path = "model/settings_file.rs"]
pub mod settings_file;
#[path = "model/sha256.rs"]
pub mod sha256;
#[path = "model/hit_streak.rs"]
pub mod hit_streak;
#[path = "model/hitbox.rs"]
pub mod hitbox;
#[path = "model/trace_hit.rs"]
pub mod trace_hit;
#[path = "model/hitbox_orbs.rs"]
pub mod hitbox_orbs;
#[cfg(any(test, target_os = "switch"))]
#[path = "model/target_trace.rs"]
pub(crate) mod target_trace;
/// rc.14 SP1 to SP5: sweet, sour and late spots by hitbox damage.
#[path = "model/spots.rs"]
pub mod spots;
/// rc.14 hb-legend: the rest of the frame data legend and the launch-angle marks.
#[path = "model/legend.rs"]
pub mod legend;
#[path = "model/eggs.rs"]
pub mod eggs;
#[path = "model/egg_progress/mod.rs"]
pub mod egg_progress;
#[path = "model/egg_paths.rs"]
pub mod egg_paths;
#[path = "model/spacing.rs"]
pub mod spacing;
#[path = "model/btt.rs"]
pub mod btt;
#[path = "model/hitbox_choice.rs"]
pub mod hitbox_choice;
#[path = "model/egg_names.rs"]
pub mod egg_names;
#[cfg(any(test, target_os = "switch"))]
#[path = "model/btt_terrain.rs"]
pub(crate) mod btt_terrain;
#[path = "model/btt_precision.rs"]
pub mod btt_precision;
#[path = "model/crosshair.rs"]
pub mod crosshair;
#[path = "model/floor_hop.rs"]
pub mod floor_hop;
#[path = "model/lockon.rs"]
pub mod lockon;
#[path = "model/sites_lockon.rs"]
pub mod sites_lockon;
#[path = "model/tech/mod.rs"]
pub mod tech;
#[path = "model/stage_geometry.rs"]
pub mod stage_geometry;
/// rc.15 Parry practice: the attempt detector (artifacts/rc15-parry/DESIGN.md).
#[path = "model/parry.rs"]
pub mod parry;
#[path = "model/sites_hitbox.rs"]
pub mod sites_hitbox;
#[path = "model/sites_mashout.rs"]
pub mod sites_mashout;
#[path = "model/sites_u4.rs"]
pub mod sites_u4;
#[path = "model/sites_u4b.rs"]
pub mod sites_u4b;
#[path = "model/effect_texture.rs"]
pub mod effect_texture;
#[path = "model/effect_chips.rs"]
pub mod effect_chips;
#[path = "model/ui_texture.rs"]
pub mod ui_texture;
#[path = "model/ui/stage_textures.rs"]
pub mod stage_textures;
#[path = "model/sites_ui.rs"]
pub mod sites_ui;
#[path = "model/sites.rs"]
pub mod sites;
#[path = "model/sites_pkg3.rs"]
pub mod sites_pkg3;
#[path = "model/sites_pkg4.rs"]
pub mod sites_pkg4;
#[path = "model/sites_pkg6.rs"]
pub mod sites_pkg6;
#[path = "model/sites_pkg2.rs"]
pub mod sites_pkg2;
#[path = "model/stage_hazards.rs"]
pub mod stage_hazards;
#[path = "model/lobby_items.rs"]
pub mod lobby_items;
#[path = "model/taunts.rs"]
pub mod taunts;
#[path = "model/lobby_persist.rs"]
pub mod lobby_persist;
#[path = "model/store.rs"]
pub mod store;
#[path = "model/state/mod.rs"]
pub mod state;
#[path = "model/storage.rs"]
pub mod storage;
#[path = "model/ui/hash40.rs"]
pub mod hash40;
#[path = "model/ui/flow.rs"]
pub mod flow;
#[path = "model/ui/maturity_atlas.rs"]
pub mod maturity_atlas;
#[path = "model/ui/buff_card.rs"]
pub mod buff_card;
#[path = "model/ui/frame.rs"]
pub mod frame;
#[path = "model/ui/screens.rs"]
pub mod screens;
#[path = "model/ui/panes.rs"]
pub mod panes;
#[path = "model/ui/hud_row.rs"]
pub mod hud_row;
#[cfg(test)]
#[path = "model/ui/hud_row_tests.rs"]
mod hud_row_tests;
#[path = "model/version.rs"]
pub mod version;
#[path = "model/thread_stacks.rs"]
pub mod thread_stacks;
/// F9: Training's parked CPU entries. A count change publishes a ready body and queues a later Reload.
#[path = "model/parked_entries.rs"]
pub mod parked_entries;
/// Diag: when the hooks' entry count's silence is a stalled game thread (the stall watchdog).
#[path = "model/stall_watch.rs"]
pub mod stall_watch;
/// F11: the running cell of a fighter entry's window (the game's active-cell index).
#[path = "model/entry_cells.rs"]
pub mod entry_cells;

/// Bounded channels with std `sync_channel`'s surface whose non-blocking calls never wait on the other side (rc.8 "Add
/// New…" hang): every hand-off a game thread sends on or polls.
#[path = "model/nowait_channel.rs"]
pub mod nowait_channel;

/// Startup-allocated catalog reply transport; native callers never allocate channels.
#[path = "model/catalog_reply.rs"]
pub mod catalog_reply;

/// Boot-allocated storage for immutable native transaction snapshots.
#[path = "model/reusable_snapshot.rs"]
pub mod reusable_snapshot;

#[path = "model/body_activation.rs"]
pub mod body_activation;

/// Boot-reserved replay request identities and completion lifecycle.
#[path = "model/replay_jobs.rs"]
pub mod replay_jobs;

/// Native publication ownership transferred to the UI worker.
#[path = "model/catalog_mailbox.rs"]
pub mod catalog_mailbox;

/// Reply endpoints returned only after both request owners retire.
#[path = "model/pooled_reply.rs"]
pub mod pooled_reply;

/// Owned menu close intents retained until their matching native transition.
#[path = "model/close_handoff.rs"]
pub mod close_handoff;

#[path = "model/scalar_tls.rs"]
pub mod scalar_tls;
#[path = "model/seq_cell.rs"]
pub mod seq_cell;
#[path = "model/menu_writeback.rs"]
pub mod menu_writeback;
#[path = "model/drop_ring.rs"]
pub mod drop_ring;
#[path = "model/box_handoff.rs"]
pub mod box_handoff;
#[path = "model/handoff.rs"]
pub mod handoff;
#[path = "model/owned_ring.rs"]
pub mod owned_ring;
/// The test-only reader's export table and line ring (ssbu-hw-bridge).
#[path = "model/state_export.rs"]
pub mod state_export;
#[path = "model/bridge_state.rs"]
pub mod bridge_state;
#[path = "model/bridge_events.rs"]
pub mod bridge_events;
#[path = "model/settings_request.rs"]
pub mod settings_request;

#[path = "model/boot_notices.rs"]
pub mod boot_notices;
#[path = "model/notice_box.rs"]
pub mod notice_box;

/// S0 direct-launch reference; native fidelity is still an explicit DIAG acceptance gate.
#[path = "model/tech_launch.rs"]
pub mod tech_launch;

#[path = "model/sites_tech_launch.rs"]
pub mod sites_tech_launch;
#[path = "model/sites_tech_surfaces.rs"]
pub mod sites_tech_surfaces;

#[path = "model/tech_hitlag.rs"]
pub mod tech_hitlag;

#[path = "model/sites_tech_hitlag.rs"]
pub mod sites_tech_hitlag;

#[cfg(test)]
lib_unit_tests! {
    #[path = "model/egg_zone_tests.rs"]
    mod egg_zone_tests;
}

#[path = "model/egg_zone.rs"]
pub mod egg_zone;

#[path = "model/practice_state.rs"]
pub mod practice_state;
