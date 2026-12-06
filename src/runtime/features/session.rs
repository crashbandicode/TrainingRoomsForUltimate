//! Practice lifecycle dispatch on the existing native poll, entry and reset seams.
use crate::model::{input_delay::Clear, scene::session::Activity};
use super::{btt, btt_camera, chords, cpu, cpu_level, edge_juggle, egg_zone, game_speed, hitbox,
    input_display, mashout, parry, practice, recorder, states, target_trace, tech};

#[derive(Clone, Copy)]
pub(crate) enum Reset { Passed, Destroyed, Waiting }

pub(crate) fn end(owner: crate::runtime::scene::Session) {
    btt_camera::end_practice(owner);
    for activity in Activity::ALL {
        match activity {
            Activity::Recording => recorder::end_practice(),
            Activity::Editors => {
                super::scrub_hold::end_practice(owner);
                target_trace::session_clear();
                super::record_place::end_placement_sleep(owner);
                super::record_place::session_clear();
                crate::runtime::macros::named_macros::end_practice(owner);
            }
            Activity::Drills => { input_display::end_practice(); super::notices::reset_combo_display(); }
            Activity::Cpu => cpu::end_practice(owner),
            Activity::States => states::end_practice(owner),
            Activity::Games => {
                practice::end_practice();
                egg_zone::reset();
                hitbox::end_eggs();
                super::lockon::end_practice();
                mashout::end_practice();
                parry::stopped();
                super::tech_adapter::end_practice(owner);
                tech::end_practice();
                edge_juggle::end_placement_sleep(owner);
                edge_juggle::end_practice(owner);
            }
            Activity::GameSpeed => { game_speed::practice_changed(owner); cpu_level::end_practice(); }
            Activity::Input => { chords::end_practice(); super::input_delay::end_practice(); super::lra_reset::end_practice(); }
            Activity::Requests => {
                crate::runtime::roster::roster_requests::clear_clip();
                crate::runtime::roster::character_items::scene_changed();
                crate::runtime::lobby::training::practice::forget();
                crate::runtime::ui::facts::forget_frame_facts();
                crate::runtime::ui::worker::push_reset();
            }
            Activity::Pilot => crate::runtime::p1::end_practice(owner),
            Activity::StageLoad => {
                super::stage_hazards::observe_mode(None);
                crate::runtime::lobby::custom_stages::end_practice(owner);
            }
            Activity::MatchReplayAndVault => {}
        }
    }
}

pub(crate) fn reset(origin: crate::runtime::scene::Session, reason: Reset) {
    use crate::runtime::scene;
    let Some(_reset) = scene::PRACTICE.reset_dispatch(origin) else { return };
    let live = || scene::receipt() == Some(origin);
    if !live() { return; }
    let passed = !matches!(reason, Reset::Destroyed);
    btt_camera::interrupt_placement();
    if matches!(reason, Reset::Waiting) {
        // The temporary load dispatches the position and CPU hub when it lands.
        recorder::on_reset(origin, Clear::TrainingReset);
    } else {
        crate::runtime::hub::run(origin, Clear::TrainingReset);
    }
    if !live() { return; }
    hitbox::eggs_reset();
    if !live() { return; }
    mashout::reset(origin, passed);
    if !live() { return; }
    btt::reset();
    if !live() { return; }
    tech::reset(origin);
    parry::reset();
    if !live() { return; }
    edge_juggle::restart(origin, match reason {
        Reset::Passed => edge_juggle::Restart::Passed,
        Reset::Destroyed => edge_juggle::Restart::Destroyed,
        Reset::Waiting => edge_juggle::Restart::Loaded,
    });
    if live() { egg_zone::reset(); }
}
