//! Placement B uses the path tools' hover selection and the normal pad handback.

lib_unit_tests! {
use super::*;

const POINTS: [[f32; 2]; 3] = [[-24.0, 15.0], [0.0, 15.0], [24.0, 15.0]];

fn poll(mode: &mut Btt, pad: Pad) {
    let pad = mode.placement_buttons(pad, 0);
    let pad = mode.path_input(pad, &mut |_, _| panic!("unexpected path edit"));
    mode.feed_cursor(pad, [0.0; 2], |_, _, to| to);
}

fn press(mode: &mut Btt, button: u8) {
    poll(mode, Pad { held: bit(button), pressed: bit(button), ..Pad::default() });
}

fn tap(mode: &mut Btt, button: u8) {
    press(mode, button);
    poll(mode, Pad::default());
}

fn placing(points: &[[f32; 2]]) -> Btt {
    let mut mode = Btt::IDLE;
    mode.enter(10);
    mode.close_menu(true, true);
    poll(&mut mode, Pad::default());
    for &point in points {
        mode.cursor = point;
        tap(&mut mode, A);
        mode.check_placements(|_| PointCheck::Legal);
    }
    assert_eq!(mode.layout(), points);
    mode
}

#[test]
fn btt_hover_remove_middle_blank_and_inclusive_tie() {
    let cases = [
        (POINTS, POINTS[1], 1),
        (POINTS, [55.0, 15.0], 2),
        ([[-RADIUS, 15.0], [RADIUS, 15.0], POINTS[2]], [0.0, 15.0], 0),
    ];
    for (points, cursor, remove) in cases {
        let mut mode = placing(&points);
        mode.cursor = cursor;
        let revision = mode.placement_revision();
        press(&mut mode, B);
        assert_eq!(mode.layout(), &points);
        poll(&mut mode, Pad::default());
        let mut kept = points.to_vec();
        kept.remove(remove);
        assert_eq!(mode.layout(), kept.as_slice(), "cursor={cursor:?}");
        assert_eq!(mode.placement_revision(), revision.wrapping_add(1));
    }
}

#[test]
fn btt_hover_remove_preview_handback_requires_a_fresh_b_and_y_twice_clears() {
    let mut mode = placing(&POINTS);
    mode.cursor = POINTS[1];
    mode.choose_path_entry(PathEntry::Preview);
    assert!(mode.preview_tick().is_some());
    press(&mut mode, B);
    assert!(mode.preview_tick().is_none());
    poll(&mut mode, Pad { held: bit(B), ..Pad::default() });
    poll(&mut mode, Pad::default());
    assert_eq!(mode.layout(), &POINTS, "closing Preview with B cannot also remove a target");
    tap(&mut mode, B);
    assert_eq!(mode.layout(), [POINTS[0], POINTS[2]]);
    tap(&mut mode, Y);
    assert_eq!(mode.layout().len(), 2);
    tap(&mut mode, Y);
    assert!(mode.layout().is_empty());
}

#[test]
fn btt_hover_remove_keeps_pending_points_and_their_purple_mark() {
    let mut mode = placing(&POINTS[..2]);
    tap(&mut mode, X);
    mode.cursor = POINTS[2];
    tap(&mut mode, A);
    assert_eq!(mode.layout(), &POINTS[..2], "queued purple target awaits its fighter pass");
    mode.cursor = POINTS[0];
    tap(&mut mode, B);
    mode.check_placements(|_| PointCheck::Legal);
    assert_eq!(mode.layout(), &POINTS[1..]);
    assert_eq!(mode.purple, 0b10, "the queued point kept its colour after certification");
}

#[test]
fn btt_hover_remove_queued_middle_keeps_last_queue_entry() {
    let mut mode = placing(&POINTS[..1]);
    for &point in &POINTS[1..] {
        mode.cursor = point;
        tap(&mut mode, A);
    }
    mode.cursor = POINTS[1];
    tap(&mut mode, B);
    mode.check_placements(|_| PointCheck::Legal);
    assert_eq!(mode.layout(), [POINTS[0], POINTS[2]]);
}

#[test]
fn btt_hover_remove_save_preserves_renumbered_path_options_and_purple() {
    let scratch = crate::test_scratch::Scratch::new("btt-hover-remove-path-save");
    let root = scratch.join("root");
    let removed = SavedPath { slot: 1, via: vec![[80, 180]], speed: 512, back_and_forth: false };
    let survivor = SavedPath { slot: 2, via: vec![[240, 195], [260, 210]], speed: 2048, back_and_forth: true };
    let layout = Layout { schema_version: 4, stage: 10, used: 1, name: "Three targets".into(),
        targets: POINTS.to_vec(), purple: vec![2], precision: CoursePrecision::default(),
        paths: Some(vec![removed, survivor.clone()]), start_save: None };
    let mut bank = CourseRuleBank::new();
    let original = bank.intern_layout(&layout).unwrap();
    let mut mode = placing(&[]);
    mode.apply(hot_layout("hover", &layout, original));
    let (compiled, signature, _) = bank.geometry(original).unwrap();
    mode.adopt_paths(original, compiled, signature);
    mode.close_menu(true, true);
    poll(&mut mode, Pad::default());
    mode.cursor = POINTS[1];
    tap(&mut mode, B);

    poll(&mut mode, Pad { save: true, ..Pad::default() });
    let Some(Ask::Save(stage, n, at, purple, handle, allowed, 0)) = mode.take_ask() else {
        panic!("the placement save chord must snapshot the edited course");
    };
    // These are the inputs taken by the v0.5.0 file worker from the save request.
    let paths = bank.authored_paths(handle).unwrap().iter()
        .filter(|path| path.slot < n && allowed & (1 << path.slot) != 0).cloned().collect();
    let id = save_new_with_paths(&root, stage, "Battlefield", &at[..usize::from(n)], u64::from(purple), None,
        (bank.get(handle).unwrap().clone(), paths)).unwrap();
    let restored = library(&root).load(&id).unwrap();
    assert_eq!(restored.targets, [POINTS[0], POINTS[2]]);
    assert_eq!(restored.purple, [1]);
    assert_eq!(restored.paths, Some(vec![SavedPath { slot: 1, ..survivor }]));
    assert!(mode.path_edit(0).is_none());
    let path = mode.path_edit(1).expect("the surviving path moved with its target");
    assert_eq!((path.anchor, path.speed, path.back_and_forth), (POINTS[2], 2048, true));
}
}
