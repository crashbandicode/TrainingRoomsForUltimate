//! The model halves of the named-macro panel, the replay window's clip editor and the capture browser (package 4, S4-4): carried from the fork's
//! `training_mod_tui` crate by `tools/carry_pkg4.py` (no terminal, no rendering: package 5 draws the `View` values these produce).

pub mod clip_browser;
pub mod clip_marks;
pub mod clip_panel;
pub mod drill_preview;
pub mod macro_panel;
pub mod play_track;
pub mod recordings;
#[cfg(test)]
pub mod replay_panel;
pub mod replay_target;
pub mod scenario;
pub mod scrub_pose;
pub mod scrub_track;
