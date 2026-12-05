lib_unit_tests! {
use super::*;

fn path(slot: u8, speed: u32, back_and_forth: bool) -> SavedPath {
    SavedPath { slot, via: vec![[320, 150], [320, 310]], speed, back_and_forth }
}

fn course(paths: &[SavedPath]) -> (Btt, motion::CompiledPaths) {
    let mut mode = Btt::IDLE;
    mode.enter(10);
    mode.close_menu(true, true);
    mode.n = 3;
    mode.at[..3].copy_from_slice(&[[-24.0, 15.0], [0.0, 15.0], [8.0, 9.0]]);
    let compiled = motion::CompiledPaths::compile(mode.layout(), paths).unwrap();
    let handle = RuleHandle(7);
    mode.replace_course_rules(handle);
    mode.adopt_paths(handle, &compiled, compiled.signature(u32::MAX));
    (mode, compiled)
}

#[test]
fn saved_paths_share_a_keeper_sample_and_keep_static_helpers_on_xy_keys() {
    let (mut mode, _) = course(&[path(1, 2048, false), path(2, 512, true)]);
    mode.close_menu(true, false);
    mode.feed(Pad { pressed: bit(A), ..Pad::default() });
    let first = mode.lockon_targets(false);
    let moving = [first[1].unwrap().key, first[2].unwrap().key];
    assert_ne!(moving[0], moving[1]);
    assert!(moving.iter().all(|key| Btt::is_moving_target_key(*key)));
    let fixed = first[0].unwrap();
    assert_eq!(fixed.key, u64::from(fixed.at[0].to_bits()) << 32 | u64::from(fixed.at[1].to_bits()));
    for tick in 0..33 {
        let sample = mode.lockon_targets(true);
        mode.pass_indexed_with_key(true, |slot, xy, key| {
            let target = sample[slot].unwrap();
            assert_eq!((xy, key), (target.at, target.key));
            None
        });
        let shown = mode.sample_simulation_pictures();
        assert_eq!(shown[1].unwrap().0, sample[1].unwrap().at);
        assert_eq!(shown[2].unwrap().0, sample[2].unwrap().at);
        assert_eq!([sample[1].unwrap().key, sample[2].unwrap().key], moving);
        if tick >= 24 { assert_eq!(shown[1].unwrap().0, [32.0, 31.0]); }
    }
    mode.reset();
    assert_eq!(mode.target_position(1), [0.0, 15.0]);
    assert_eq!(mode.target_position(2), [8.0, 9.0]);
    mode.feed(Pad { pressed: bit(A), ..Pad::default() });
    assert_ne!(mode.lockon_targets(false)[1].unwrap().key, moving[0]);
    assert_eq!(mode.lockon_targets(false)[0].unwrap().key, fixed.key);
}

#[test]
fn saved_paths_best_tracks_slot_points_speed_and_direction_without_changing_static_bests() {
    let first = path(1, 1024, true);
    let (mut mode, _) = course(core::slice::from_ref(&first));
    let moving_key = mode.best_key();
    for other in [path(2, 1024, true), path(1, 512, true), path(1, 1024, false),
        SavedPath { via: vec![[320, 310], [320, 150]], ..first.clone() }] {
        assert_ne!(course(&[other]).0.best_key(), moving_key);
    }
    let static_key = key(mode.layout(), mode.purple);
    assert_eq!(course(&[]).0.best_key(), static_key);
    assert_ne!(moving_key, static_key);
    mode.set_attempt_signatures(8, 9);
    assert_eq!(mode.best_key(), moving_key ^ 8u64.rotate_left(17) ^ 9u64.rotate_left(39));
}

#[test]
fn removed_slot_stays_static_on_reuse_and_stays_removed_in_kept_layout_and_save() {
    let (mut mode, compiled) = course(&[path(1, 1024, true), path(2, 1024, true)]);
    mode.cursor = [48.0, 24.0];
    mode.feed(Pad { held: bit(B), pressed: bit(B), ..Pad::default() });
    mode.feed(Pad::default());
    assert_eq!(mode.n, 2);
    mode.cursor = [48.0, 24.0];
    mode.put(mode.cursor, false);
    assert_eq!(mode.n, 2, "the replacement remains outside the active layout until confirmed");
    mode.check_placements(|_| PointCheck::Legal);
    assert_eq!(mode.n, 3);
    assert!(mode.moving_slot(1));
    assert!(!mode.moving_slot(2));
    assert_eq!(mode.target_position(2), mode.at[2]);
    mode.save();
    let Some(Ask::Save(_, _, _, _, handle, mask, 0)) = mode.take_ask() else { panic!("missing save") };
    assert_eq!(handle, RuleHandle(7));
    assert_eq!(mask & 0b110, 0b010);
    let best = mode.best_key();
    mode.enter(11);
    mode.adopt_paths(RuleHandle::ANY, &motion::CompiledPaths::EMPTY, 0);
    mode.enter(10);
    assert!(!mode.paths_current());
    mode.adopt_paths(handle, &compiled, compiled.signature(u32::MAX));
    assert!(mode.paths_current());
    assert_eq!(mode.allowed_path_slots(), mask);
    assert_eq!(mode.best_key(), best);
    assert!(!mode.moving_slot(2));
}

#[test]
fn saving_retains_exact_moving_and_static_coordinates() {
    let mut mode = Btt::IDLE;
    mode.enter(17);
    mode.n = 2;
    let non_tenth = [-27.999996, 6.0102596];
    mode.at[0] = non_tenth;
    let static_point = [12.179, 20.092];
    mode.at[1] = static_point;
    let compiled = motion::CompiledPaths::compile(mode.layout(), &[path(0, 512, false)]).unwrap();
    mode.replace_course_rules(RuleHandle(2));
    mode.adopt_paths(RuleHandle(2), &compiled, compiled.signature(u32::MAX));
    mode.save();
    let Some(Ask::Save(_, 2, at, _, _, _, 0)) = mode.take_ask() else { panic!("missing save") };
    assert_eq!(at[0].map(f32::to_bits), non_tenth.map(f32::to_bits));
    // Rounding across a solid edge can undo the live certificate.
    assert_eq!(at[1].map(f32::to_bits), static_point.map(f32::to_bits));
}

#[test]
fn delayed_geometry_cannot_replace_a_new_course_handle() {
    let (mut mode, compiled) = course(&[path(1, 1024, true)]);
    mode.replace_course_rules(RuleHandle(9));
    assert!(!mode.paths_current());
    mode.adopt_paths(RuleHandle(7), &compiled, compiled.signature(u32::MAX));
    assert!(!mode.paths_current());
    mode.adopt_paths(RuleHandle(9), &motion::CompiledPaths::EMPTY, 0);
    assert!(mode.paths_current());
    assert!(!mode.moving_slot(1));
}

#[test]
fn moving_wrong_contact_stays_at_impact_alongside_static_tint_and_a_burst() {
    let (mut mode, _) = course(&[path(1, 2048, false)]);
    mode.close_menu(true, false);
    mode.feed(Pad { pressed: bit(A), ..Pad::default() });
    mode.pass_indexed_with_key(true, |_, _, _| None);
    let impact = mode.target_position(1);
    mode.wrong_feedback(0b011, 0b011);
    assert!(mode.look()[0].unwrap().1.wrong);
    assert!(!mode.look()[1].unwrap().1.wrong);

    let burst = [12.0, 9.0];
    mode.pass_indexed_with_key(true, |slot, _, _| (slot == 2).then_some(burst));
    let shown = mode.sample_simulation_pictures();
    assert_ne!(shown[1].unwrap().0, impact);
    assert_eq!(mode.wrong_markers().collect::<Vec<_>>(), [(0, impact)]);
    assert_eq!(shown[2].unwrap().0, burst);
    assert_eq!(shown[2].unwrap().1.picture, EggPicture::Cracked);
    assert!(!mode.target_visible(2));

    mode.wrong_feedback(0, 0);
    assert!(mode.wrong_markers().next().is_none());
    assert!(!mode.look()[0].unwrap().1.wrong);
    assert_eq!(mode.look()[2].unwrap().0, burst);
}

#[test]
fn placement_dots_share_the_budget_and_keep_both_ends_off_the_race() {
    let mut mode = Btt::IDLE;
    mode.enter(10);
    mode.close_menu(true, true);
    mode.n = motion::MAX_MOVING_PATHS;
    let paths: Vec<_> = (0..mode.n).map(|slot| SavedPath {
        slot: slot as u8, via: vec![[1200, 0], [1200, 1200]], speed: 1024, back_and_forth: true,
    }).collect();
    let compiled = motion::CompiledPaths::compile(mode.layout(), &paths).unwrap();
    let handle = RuleHandle(7);
    mode.replace_course_rules(handle);
    mode.adopt_paths(handle, &compiled, compiled.signature(u32::MAX));
    let mut dots = Vec::new();
    mode.visit_path_dots(|point, _| dots.push(point));
    assert_eq!(dots.len(), PATH_DOTS);
    let (routes, remainder) = dots.as_chunks::<{ PATH_DOTS / motion::MAX_MOVING_PATHS }>();
    assert!(remainder.is_empty());
    for route in routes {
        assert_eq!((route[0], route[15]), ([0.0; 2], [120.0; 2]));
        assert_eq!(route[1], [16.0, 0.0]);
        assert_eq!(route[14], [120.0, 104.0]);
    }
    mode.close_menu(true, false);
    mode.feed(Pad { pressed: bit(A), ..Pad::default() });
    mode.visit_path_dots(|_, _| panic!("race published placement dots"));
}
}
