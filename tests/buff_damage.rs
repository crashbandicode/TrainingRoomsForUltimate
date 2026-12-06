use crate::model::notify::{Queue, BODY_MAX, DEFAULT_COLOR};
use crate::model::state::buff_damage::{adjust, notice, Outcome, Preset, NOTICE_HEADER};
use crate::model::{boot_notices::notice_units, notice_box};

use Outcome::{Changed, Unavailable, Unchanged};
use Preset::{AuraMaximum, AuraMinimum, AuraNormal, TerryActive, TerryOff};

/// The lines the HUD shows for a notice body, after the compact box's own wrap.
fn shown_lines(body: &str) -> Vec<String> {
    let mut units = [0; BODY_MAX];
    let len = notice_units(body, &mut units);
    let (_, _, len) = notice_box::layout(NOTICE_HEADER, &mut [0; notice_box::HEADER_UNITS], &mut units, len);
    String::from_utf16_lossy(&units[..len]).lines().map(str::to_owned).collect()
}

#[test]
fn terry_uses_the_live_threshold_and_keeps_damage_on_the_correct_side() {
    assert_eq!(adjust(Some(TerryOff), 99.5, Some(100.0)), Unchanged);
    assert_eq!(adjust(Some(TerryOff), 100.0, Some(100.0)), Changed { from: 100.0, to: 99.0 });
    assert_eq!(adjust(Some(TerryOff), 160.0, Some(107.5)), Changed { from: 160.0, to: 106.5 });
    assert_eq!(adjust(Some(TerryActive), 102.0, Some(107.5)), Changed { from: 102.0, to: 107.5 });
    assert_eq!(adjust(Some(TerryActive), 107.5, Some(107.5)), Unchanged);
    assert_eq!(adjust(Some(TerryActive), 160.0, Some(107.5)), Unchanged);
}

#[test]
fn lucario_uses_the_exact_three_native_aura_points() {
    for (preset, point) in [(AuraMinimum, 65.0), (AuraNormal, 75.5), (AuraMaximum, 191.0)] {
        for before in [0.0, 222.0] {
            assert_eq!(adjust(Some(preset), before, Some(point)), Changed { from: before, to: point });
        }
        assert_eq!(adjust(Some(preset), point, Some(point)), Unchanged);
    }
}

#[test]
fn natural_and_missing_or_invalid_inputs_return_no_damage_override() {
    assert_eq!(adjust(None, 82.5, None), Unchanged);
    assert_eq!(adjust(None, 82.5, Some(100.0)), Unchanged);
    for preset in [TerryOff, TerryActive, AuraMinimum, AuraNormal, AuraMaximum] {
        for boundary in [None, Some(-1.0), Some(f32::INFINITY), Some(f32::NAN)] {
            assert_eq!(adjust(Some(preset), 82.5, boundary), Unavailable);
        }
        for before in [-1.0, f32::INFINITY, f32::NAN] {
            assert_eq!(adjust(Some(preset), before, Some(100.0)), Unavailable);
        }
    }
    assert_eq!(adjust(Some(TerryOff), 82.5, Some(0.0)), Unavailable);
    assert_eq!(adjust(Some(TerryActive), 82.5, Some(0.0)), Unavailable);
    assert_eq!(notice(false, TerryOff, Unchanged), None);
}

#[test]
fn two_roles_get_independent_notices_with_their_own_damage() {
    let mut queue = Queue::new();
    let player = notice(false, TerryOff, adjust(Some(TerryOff), 135.0, Some(100.0))).unwrap();
    let cpu = notice(true, AuraMaximum, adjust(Some(AuraMaximum), 48.5, Some(191.0))).unwrap();
    queue.post_required(NOTICE_HEADER, player, 2, DEFAULT_COLOR);
    queue.post_required(NOTICE_HEADER, cpu, 2, DEFAULT_COLOR);

    assert!(!queue.tick(false, true).visible);
    let first = queue.tick(false, false).draw.unwrap();
    assert_eq!(first.header, NOTICE_HEADER);
    assert_eq!(shown_lines(first.body.as_str()), ["Player Terry GO Off", "135% → 99%"]);
    assert!(queue.tick(false, false).draw.is_none());
    let second = queue.tick(false, false).draw.unwrap();
    assert_eq!(second.header, NOTICE_HEADER);
    assert_eq!(shown_lines(second.body.as_str()), ["CPU Lucario Aura Maximum", "48.5% → 191%"]);
    assert!(queue.tick(false, false).draw.is_none());
    assert!(!queue.tick(false, false).visible);
}

#[test]
fn unavailable_outcome_shows_one_notice_for_the_affected_role() {
    let mut queue = Queue::new();
    let cpu = notice(true, AuraNormal, adjust(Some(AuraNormal), 48.5, None)).unwrap();
    queue.post_required(NOTICE_HEADER, cpu, 2, DEFAULT_COLOR);

    let draw = queue.tick(false, false).draw.unwrap();
    assert_eq!(shown_lines(draw.body.as_str()), ["CPU Lucario Aura Normal", "no live damage preset"]);
    let longest = notice(false, AuraMaximum, Unavailable).unwrap();
    assert_eq!(shown_lines(longest.as_str()), ["Player Lucario Aura Maximum", "no live damage preset"]);
    assert!(queue.tick(false, false).draw.is_none());
    assert!(!queue.tick(false, false).visible);
}

#[test]
fn preset_adjustment_respects_each_roles_established_save_damage_mode() {
    use crate::model::cpu::rng::Rng;
    use crate::model::state::{buff_damage::DamageWrite, place, settings::DamageMode};

    for (cpu, preset, live, saved, limits, point, random) in [
        (false, TerryActive, 18.5, 58.5, (20, 140), 100.0, 62.998_65),
        (true, AuraMaximum, 132.5, 148.5, (360, 200), 191.0, 170.664_86),
    ] {
        for (mode, expected) in [
            (DamageMode::Default, None),
            (DamageMode::SaveState, Some(saved)),
            (DamageMode::Random, Some(random)),
        ] {
            let mut rng = Rng::new(0);
            let ordinary = place::load_damage(mode, saved, limits, &mut rng);
            assert_eq!(ordinary, expected, "{cpu:?} {mode:?}");
            let before = ordinary.unwrap_or(live);

            let changed = adjust(Some(preset), before, Some(point));
            assert_eq!(changed, Changed { from: before, to: point }, "{cpu:?} {mode:?}");
            let expected_write = if mode == DamageMode::Default {
                DamageWrite::Adjust(point)
            } else {
                DamageWrite::Restore(point)
            };
            assert_eq!(changed.damage_write(ordinary), Some(expected_write));
            let unchanged_write = ordinary.map(DamageWrite::Restore);

            let natural = adjust(None, before, None);
            assert_eq!(natural, Unchanged);
            assert_eq!(natural.damage_write(ordinary), unchanged_write);
            assert_eq!(notice(cpu, preset, natural), None);

            let equal = adjust(Some(preset), before, Some(before));
            assert_eq!(equal, Unchanged);
            assert_eq!(equal.damage_write(ordinary), unchanged_write);
            assert_eq!(notice(cpu, preset, equal), None);

            let unavailable = adjust(Some(preset), before, None);
            assert_eq!(unavailable, Unavailable);
            assert_eq!(unavailable.damage_write(ordinary), unchanged_write);
            assert!(notice(cpu, preset, unavailable).is_some());

            let mut expected_rng = Rng::new(0);
            if mode == DamageMode::Random {
                expected_rng.next_u32();
            }
            assert_eq!(rng, expected_rng, "{cpu:?} {mode:?}");
        }
    }
}


#[test]
fn an_ungranted_load_or_a_preset_retains_the_existing_writer() {
    use crate::model::state::buff_damage::DamageWrite;
    for write in [DamageWrite::Restore(20.0), DamageWrite::Adjust(20.0)] {
        let mut queued = None;
        write.apply(
            || -> Option<(fn() -> bool, fn(bool))> {
                assert!(matches!(write, DamageWrite::Restore(_)), "standalone preset must not ask for lock controls");
                None
            },
            |value| queued = Some(value),
        );
        assert_eq!(queued, Some(20.0));
    }
}
