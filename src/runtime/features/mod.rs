//! The features' hooks (the rules are in `model`): package 1's three, and package 2's CPU behaviours.

pub mod btt;
mod target_precision;
mod btt_terrain;
pub(crate) mod lockon;
pub mod btt_projectiles;
pub mod btt_camera;
pub mod chords;
pub mod combo;
pub mod cpu;
pub mod cpu_common;
pub mod cpu_level;
pub mod game_speed;
pub mod hide_cpu;
pub mod hitbox;
pub(crate) mod hitbox_choice;
pub mod hud_draw;
pub mod input_delay;
pub mod input_display;
pub mod move_names;
pub mod item_bridge;
pub mod lra_reset;
pub mod mashout;
pub mod notices;
pub mod practice;
pub mod edge_juggle;
mod placement;
#[cfg(feature = "diag")]
mod partner_probe;
#[cfg(feature = "diag")]
mod placement_probe;
mod scrub_hold;
pub(crate) mod target_trace;
mod scenario_copy;
#[cfg(feature = "diag")]
mod scrub_pose_probe;
mod stage_geometry;
#[cfg(feature = "diag")]
mod stage_probe;
pub(super) mod egg_zone;
pub mod recorder;
pub mod record_place;
pub mod recording_host;
pub mod reset_hub;
pub(crate) mod session;
pub mod state_effects;
pub mod state_restore;
pub mod states;
mod native_loan;
pub mod stage_hazards;
#[cfg(feature = "diag")]
pub mod tech_spike;
#[cfg(feature = "diag")]
mod tech_spike_guards;
mod tech_info_seed;
mod tech_native;
mod tech_launch_native;
pub mod tech_adapter;
mod tech_decision;
pub mod writer;

pub mod tech;
pub mod tech_surfaces;
/// rc.15 Parry practice (artifacts/rc15-parry/DESIGN.md).
pub mod parry;

pub mod tech_hitlag;
pub(crate) mod tech_hitlag_read;
