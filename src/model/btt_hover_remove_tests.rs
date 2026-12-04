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
        targets: POINTS.to_vec(), purple: vec![2], precision: CoursePrecision {
            options: CourseOptions { random: true, counters: true, ..CourseOptions::default() },
            ..CoursePrecision::default()
        },
        paths: Some(vec![removed, survivor.clone()]), start_save: None };
    let mut bank = CourseRuleBank::new();
    let original = bank.intern_layout(&layout).unwrap();
    let mut mode = placing(&[]);
    mode.apply(hot_layout("hover", &layout, original));
    let (compiled, signature, _) = bank.geometry(original).unwrap();
    mode.adopt_paths(original, compiled, signature);
    mode.close_menu(true, true);
    poll(&mut mode, Pad::default());
    poll(&mut mode, Pad { save: true, ..Pad::default() });
    let before = mode.take_ask().expect("save before removing the target");
    mode.cursor = POINTS[1];
    tap(&mut mode, B);
    assert_eq!(mode.best_key(), {
        let mut compact = layout.clone();
        compact.targets.remove(1);
        compact.purple = vec![1];
        compact.paths = Some(vec![SavedPath { slot: 1, ..survivor.clone() }]);
        let handle = bank.intern_layout(&compact).unwrap();
        let (compiled, signature, _) = bank.geometry(handle).unwrap();
        let mut reopened = placing(&[]);
        reopened.apply(hot_layout("reopened", &compact, handle));
        reopened.adopt_paths(handle, compiled, signature);
        reopened.best_key()
    }, "renumbered paths have the same best-time identity after a save/load");
    let Ask::Save(_, before_n, before_at, before_purple, before_handle, before_mask, 0) = before else {
        panic!("original save snapshot must be independent of the edit");
    };
    assert_eq!(&before_at[..usize::from(before_n)], &POINTS);
    assert_eq!(before_purple, 0b100);
    let (before_precision, before_paths) = bank.saved_course(before_handle, before_mask, before_n).unwrap();
    assert_eq!(before_precision, layout.precision);
    assert_eq!(&before_paths, layout.paths.as_ref().unwrap());

    poll(&mut mode, Pad { save: true, ..Pad::default() });
    let Some(Ask::Save(stage, n, at, purple, handle, allowed, 0)) = mode.take_ask() else {
        panic!("the placement save chord must snapshot the edited course");
    };
    let course = bank.saved_course(handle, allowed, n).unwrap();
    let id = save_new_with_paths(&root, stage, "Battlefield", &at[..usize::from(n)], u64::from(purple), None,
        course).unwrap();
    let restored = library(&root).load(&id).unwrap();
    assert_eq!(restored.targets, [POINTS[0], POINTS[2]]);
    assert_eq!(restored.purple, [1]);
    assert_eq!(restored.precision, layout.precision);
    assert_eq!(restored.paths, Some(vec![SavedPath { slot: 1, ..survivor }]));
    assert!(mode.path_edit(0).is_none());
    let path = mode.path_edit(1).expect("the surviving path moved with its target");
    assert_eq!((path.anchor, path.speed, path.back_and_forth), (POINTS[2], 2048, true));
    let changed = motion::PathEdit { speed: 512, ..path };
    let revised = bank.revise_path(handle, allowed, &changed).unwrap();
    let (compiled, signature, _) = bank.geometry(revised).unwrap();
    mode.apply_path_edit(revised);
    mode.adopt_paths(revised, compiled, signature);
    assert_eq!(mode.path_edit(1), Some(changed));
    assert!(mode.path_edit(0).is_none());
    assert_eq!(bank.get(revised), Some(&layout.precision));
}

#[test]
fn btt_hover_remove_one_frame_cue_and_release_without_fighter_step() {
    let mut mode = placing(&POINTS);
    mode.cursor = POINTS[1];
    let poll = |mode: &mut Btt, pad| {
        let pad = mode.placement_buttons(pad, 0);
        let pad = mode.path_input(pad, &mut |_, _| panic!("unexpected path edit"));
        mode.feed_snap_cursor_with_faces(pad, [0.0; 2], true, |_, _, to| Some((to, None)), |_, _| None);
    };
    poll(&mut mode, Pad::default());
    let mut hud = String::new();
    mode.write_notice(&mut hud).unwrap();
    assert!(hud.contains("B remove"));
    let pictures = mode.editor_pictures().unwrap();
    assert!(pictures[1].unwrap().1.scale > pictures[0].unwrap().1.scale);
    poll(&mut mode, Pad { held: bit(B), pressed: bit(B), ..Pad::default() });
    poll(&mut mode, Pad { held: bit(B), ..Pad::default() });
    assert_eq!(mode.layout(), &POINTS, "held B has no effect");
    poll(&mut mode, Pad::default());
    assert_eq!(mode.layout(), [POINTS[0], POINTS[2]]);
    hud.clear();
    mode.write_notice(&mut hud).unwrap();
    assert!(hud.contains("B undo"));
    assert_eq!(mode.editor_pictures().unwrap()[1].unwrap().1.scale, EGG_WHOLE.scale);
}

#[test]
fn btt_paused_hud_renders_first_and_held_input_transitions() {
    use crate::model::chords::logical::{R, ZR};

    fn input(mode: &mut Btt, held: u16, pressed: u16, stick: [f32; 2]) {
        let pad = mode.placement_buttons(Pad { held, pressed, stick, ..Pad::default() }, 0);
        let reject = &mut |_, _| panic!("a paused render cannot submit this draft");
        let pad = mode.path_input(pad, reject);
        let pad = mode.ready_buttons(pad, 0);
        mode.feed_snap_cursor_with_faces(pad, [0.0; 2], true, |_, _, to| Some((to, None)), |_, _| None);
        mode.sample_path_cursor(false, |_, _| motion::SegmentCheck::Clear, reject);
    }

    fn render(mode: &Btt, expected: &str, transition: &str) {
        let mut strip = FixedPath::<96>::new();
        mode.write_notice(&mut strip).unwrap();
        assert_eq!(strip.as_str(), expected, "{transition}");
        assert_eq!(mode.frames, 0, "{transition} must not advance a fighter frame");
    }

    for gamecube in [false, true] {
        let mut mode = placing(&POINTS);
        mode.set_path_pad_style(gamecube);
        let snap = if gamecube { "R + stick snap" } else { "L + stick snap" };
        let path = if gamecube { "Z trace  R trigger options" } else { "R trace  ZR options" };
        let remove = format!("3/30   A place  B remove  + start  ·  {snap}  ·  {path}");
        let undo = format!("3/30   A place  B undo  + start  ·  {snap}");
        let back = |mode: &mut Btt, additionally_held, transition| {
            let held = bit(B) | additionally_held;
            input(mode, held, bit(B), [0.0; 2]);
            render(mode, &remove, transition);
            input(mode, held, 0, [0.0; 2]);
            render(mode, &remove, transition);
            input(mode, 0, 0, [0.0; 2]);
            assert_eq!(mode.layout(), &POINTS, "{transition} owns its B release");
        };

        render(&mode, &remove, "hovering a target");
        for _ in 0..3 { input(&mut mode, 0, 0, [0.0, 1.0]); }
        render(&mode, &undo, "first render after moving off the target");
        input(&mut mode, 0, 0, [0.0; 2]);
        render(&mode, &undo, "held render in open air");
        for _ in 0..3 { input(&mut mode, 0, 0, [0.0, -1.0]); }
        render(&mode, &remove, "first render after moving back over the target");
        input(&mut mode, 0, 0, [0.0; 2]);
        render(&mode, &remove, "held render over the target");

        mode.choose_path_entry(PathEntry::Preview);
        render(&mode, "Preview course · B back", "Preview");
        back(&mut mode, 0, "Preview to placing");
        assert!(mode.preview_tick().is_none());

        input(&mut mode, bit(ZR), bit(ZR), [0.0; 2]);
        input(&mut mode, 0, 0, [0.0; 2]);
        assert_eq!(mode.path_panel().map(|panel| panel.slot), Some(2));
        render(&mode, &undo, "Target 3 options");
        back(&mut mode, 0, "Target 3 to placing");
        assert!(mode.path_panel().is_none());

        mode.choose_path_entry(PathEntry::Trace);
        render(&mode, "Point at a target · A choose · B back", "target chooser");
        back(&mut mode, 0, "target chooser to placing");

        let finish = if gamecube { "release Z" } else { "release R" };
        let trace = format!("T3 · 23 points left · {finish} to keep");
        input(&mut mode, bit(R), bit(R), [0.0; 2]);
        render(&mode, &trace, "first held trace render");
        input(&mut mode, bit(R), 0, [0.0; 2]);
        render(&mode, &trace, "continued trace render");
        back(&mut mode, bit(R), "trace cancellation to placing");
        assert!(mode.path_draft().is_none());

        input(&mut mode, bit(PLUS), bit(PLUS), [0.0; 2]);
        assert_eq!(mode.phase(), Phase::Ready);
        render(&mode, "0/3 0:00.00", "first Ready render");
        input(&mut mode, bit(PLUS), 0, [0.0; 2]);
        render(&mode, "0/3 0:00.00", "held Ready render");
    }

    // The native layout draws this same model formatter on each render.
    let draw = include_str!("../runtime/features/hud_draw.rs");
    assert!(draw.contains("let btt = crate::runtime::features::btt::hud();"));
    let runtime = include_str!("../runtime/features/btt.rs");
    let (_, hud) = runtime.split_once("pub fn hud()").unwrap();
    let (hud, _) = hud.split_once("\n}").unwrap();
    assert!(hud.contains("BTT.try_lock()") && hud.contains(".write_notice("),
        "paused layout must read the current mode, not a fighter-pass HUD snapshot");
}
}
