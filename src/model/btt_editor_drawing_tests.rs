lib_unit_tests! {
    use super::*;

    struct Editor {
        mode: Btt,
        at: [f32; 2],
        edits: Vec<PathEdit>,
    }

    impl Editor {
        fn new() -> Self {
            let mut mode = Btt::IDLE;
            mode.enter(10);
            mode.close_menu(true, true);
            mode.feed(Pad { pressed: bit(A), held: bit(A), ..Pad::default() });
            let at = mode.layout()[0];
            Self { mode, at, edits: Vec::new() }
        }

        fn poll(&mut self, held: u16, pressed: u16, x: f32) {
            let pad = Pad { held, pressed, stick: [x, 0.], ..Pad::default() };
            let pad = self.mode.path_input(pad, &mut |_, _| panic!("poll posted a trace"));
            assert!(self.mode.feed_cursor(pad, [0.0; 2], |_, _, to| to));
            self.mode.sample_path_cursor(false, |_, _| panic!("poll verified terrain"), &mut |_, _| {
                panic!("poll posted a trace")
            });
        }

        fn step(&mut self, certifies: impl FnMut([f32; 2], [f32; 2]) -> SegmentCheck) {
            let edits = &mut self.edits;
            self.mode.sample_path_cursor(true, certifies, &mut |stage, edit| {
                assert_eq!(stage, 10);
                edits.push(edit);
                Some(edits.len() as u32)
            });
        }

        fn x(&self, n: f32) -> [f32; 2] {
            [self.at[0] + n, self.at[1]]
        }

        fn via(&self, x: f32) -> [i32; 2] {
            self.x(x).map(|v| (f64::from(v) * 10.0).round() as i32)
        }

        fn points(&self) -> &[[i32; 2]] {
            self.mode.path_draft().unwrap().1.via()
        }

        fn saved(&self) -> &[[i32; 2]] {
            let edit = &self.edits[0];
            &edit.via[..usize::from(edit.len)]
        }
    }

    const fn clear(_: [f32; 2], _: [f32; 2]) -> SegmentCheck { SegmentCheck::Clear }

    #[test]
    fn release_moves_stick_and_dpad_once_after_an_earlier_pending_point() {
        let mut editor = Editor::new();
        editor.poll(bit(R), bit(R), 0.5);
        assert!(editor.mode.path_waits_for_frame());
        assert!(editor.points().is_empty());
        editor.step(|_, _| SegmentCheck::Pending);
        editor.poll(bit(DPAD_RIGHT), bit(DPAD_RIGHT), 0.5);
        assert_eq!(editor.mode.cursor(), Some(editor.x(3.0)));
        editor.poll(bit(DPAD_RIGHT), 0, 1.0);
        assert_eq!(editor.mode.cursor(), Some(editor.x(3.0)));
        assert!(editor.edits.is_empty());
        let mut seen = Vec::new();
        editor.step(|a, b| { seen.push([a, b]); SegmentCheck::Clear });
        assert_eq!(seen, [[editor.at, editor.x(1.0)]]);
        assert!(editor.mode.path_waits_for_frame());
        editor.step(|a, b| { seen.push([a, b]); SegmentCheck::Clear });
        assert_eq!(seen, [[editor.at, editor.x(1.0)], [editor.x(1.0), editor.x(3.0)], [editor.at, editor.x(3.0)]]);
        assert_eq!(editor.saved(), [editor.via(3.0)]);
        assert!(!editor.mode.path_waits_for_frame());
        editor.step(|_, _| panic!("release sampled twice"));
        assert_eq!(editor.edits.len(), 1);
    }

    #[test]
    fn unreadable_simplification_keeps_both_native_certified_original_legs() {
        let mut editor = Editor::new();
        editor.poll(bit(R), bit(R), 0.5);
        editor.step(clear);
        editor.poll(0, 0, 0.5);
        let (anchor, one, two) = (editor.at, editor.x(1.0), editor.x(2.0));
        let mut seen = Vec::new();
        editor.step(|from, to| {
            seen.push([from, to]);
            if from == anchor { SegmentCheck::Unread } else { SegmentCheck::Clear }
        });
        assert_eq!(seen, [[one, two], [anchor, two]]);
        assert_eq!(editor.saved(), [editor.via(1.0), editor.via(2.0)]);
    }

    #[test]
    fn a_rounded_solid_contact_keeps_the_previous_point_and_allows_retreat() {
        let mut editor = Editor::new();
        editor.poll(bit(R), bit(R), 0.5);
        editor.step(clear);
        editor.poll(bit(R), 0, 0.5);
        let wall = editor.x(1.36);
        editor.step(|_, _| SegmentCheck::Clipped(wall));
        assert_eq!(editor.points(), [editor.via(1.0)]);
        assert!(editor.edits.is_empty());
        editor.poll(0, 0, -0.75);
        editor.step(clear);
        assert_eq!(editor.saved(), [editor.via(1.0), editor.via(0.5)]);
    }

    #[test]
    fn a_pending_trace_follows_its_exact_anchor_when_an_earlier_target_is_refused() {
        let mut mode = Btt::IDLE;
        mode.enter(10);
        mode.close_menu(true, true);
        let at = mode.cursor().unwrap();
        let refused = [at[0] - 30.0, at[1]];
        for point in [refused, at] {
            mode.cursor = point;
            mode.feed_cursor(Pad { pressed: bit(A), held: bit(A), ..Pad::default() }, [0.0; 2], |_, _, to| to);
            mode.feed_cursor(Pad::default(), [0.0; 2], |_, _, to| to);
        }
        let mut editor = Editor { mode, at, edits: Vec::new() };
        let (one, two) = (editor.x(1.0), editor.x(2.0));
        editor.poll(bit(R), bit(R), 0.5);
        editor.step(|_, _| panic!("the unverified anchor cannot draw a path"));
        editor.mode.check_placements(|point| {
            if point == refused { PointCheck::InsideSolid } else { PointCheck::Legal }
        });
        assert_eq!(editor.mode.layout(), [at]);
        editor.step(clear);
        editor.poll(0, 0, 0.5);
        let mut checked_shortcut = false;
        editor.step(|from, to| {
            if [from, to] == [at, two] {
                checked_shortcut = true;
                SegmentCheck::Clipped(from)
            } else {
                SegmentCheck::Clear
            }
        });
        assert!(checked_shortcut, "simplification checks the settled target's actual first span");
        assert_eq!(editor.saved(), [one, two].map(|point| point.map(|v| (v * 10.0).round() as i32)));
        assert_eq!(editor.edits[0].slot, 0);
        assert_eq!(editor.edits[0].anchor, at);
    }

    #[test]
    fn snap_pending_holds_and_unreadable_original_discards_the_draft() {
        let mut editor = Editor::new();
        editor.poll(0, 0, 0.5);
        editor.poll(bit(R), bit(R), 0.5);
        let mut seen = Vec::new();
        editor.step(|a, b| { seen.push([a, b]); SegmentCheck::Pending });
        assert_eq!(seen, [[editor.at, editor.x(1.0)]]);
        assert!(editor.points().is_empty());
        assert!(editor.mode.path_waits_for_frame());
        let press = editor.x(1.0);
        editor.step(|a, b| {
            seen.push([a, b]);
            if b == press { SegmentCheck::Clear } else { SegmentCheck::Unread }
        });
        assert_eq!(seen, [[editor.at, press], [editor.at, press], [editor.at, editor.x(2.0)]]);
        assert!(editor.mode.path_draft().is_none());
        assert!(editor.edits.is_empty());
        assert_eq!(editor.mode.layout(), [editor.at]);
    }


    #[test]
    fn unread_required_leg_keeps_the_prefix_for_release_and_undo() {
        let mut editor = Editor::new();
        let anchor = editor.at;
        let original = SavedPath { slot: 0, via: vec![editor.via(4.0)], speed: 512, back_and_forth: false };
        let mode = &mut editor.mode;
        let compiled = motion::CompiledPaths::compile(mode.layout(), core::slice::from_ref(&original)).unwrap();
        let old_handle = RuleHandle(12);
        mode.replace_course_rules(old_handle);
        mode.adopt_paths(old_handle, &compiled, compiled.signature(u32::MAX));
        let previous = mode.original_path(0);

        editor.poll(bit(R), bit(R), 0.5);
        editor.step(clear);
        editor.poll(bit(R), 0, 0.5);
        editor.step(|a, b| {
            assert_eq!([a, b], [[anchor[0] + 1.0, anchor[1]], [anchor[0] + 2.0, anchor[1]]]);
            SegmentCheck::Unread
        });
        assert_eq!(editor.points(), [editor.via(1.0)]);
        assert!(!editor.mode.path_waits_for_frame());
        let mut notice = String::new();
        editor.mode.write_notice(&mut notice).unwrap();
        assert_eq!(notice, "Cannot verify past here · 22 points left · release R to keep");
        assert!(editor.edits.is_empty());
        editor.step(|_, _| panic!("a stationary rejected point was retried"));

        editor.poll(0, 0, 0.0);
        assert!(editor.edits.is_empty(), "only a real frame may post the edit");
        editor.step(|_, _| panic!("release in place must not accept or retry the rejected span"));
        assert_eq!(editor.saved(), [editor.via(1.0)]);
        assert_eq!(editor.mode.original_path(0), previous, "writer has yet to accept the edit");
        let edit = editor.edits[0];
        let route = SavedPath { slot: 0, via: editor.saved().to_vec(), speed: edit.speed, back_and_forth: edit.back_and_forth };
        let new_handle = RuleHandle(13);
        let compiled = motion::CompiledPaths::compile(editor.mode.layout(), &[route]).unwrap();
        editor.mode.apply_path_edit(&edit, new_handle);
        editor.mode.adopt_paths(new_handle, &compiled, compiled.signature(u32::MAX));
        editor.mode.settle_path_edit(|ticket| { assert_eq!(ticket, 1); Some(true) });
        assert_eq!(editor.mode.original_path(0).via[0], editor.via(1.0));

        editor.mode.choose_path_entry(PathEntry::Options);
        editor.poll(bit(R), 0, -0.5);
        editor.poll(bit(A), bit(A), 0.0);
        editor.poll(bit(DPAD_DOWN), bit(DPAD_DOWN), 0.0);
        editor.poll(bit(DPAD_DOWN), bit(DPAD_DOWN), 0.0);
        let mut undo = None;
        editor.mode.path_input(Pad { pressed: bit(A), held: bit(A), ..Pad::default() },
            &mut |stage, edit| { assert_eq!(stage, 10); undo = Some(edit); Some(2) });
        assert_eq!(undo, Some(previous));
    }

    #[test]
    fn can_retreat_from_unread_quantized_leg_on_the_next_real_frame() {
        let mut editor = Editor::new();
        editor.poll(bit(R), bit(R), 0.5);
        editor.step(clear);
        editor.poll(bit(R), 0, 0.5);
        let (last, raw, wall, rounded) = (editor.x(1.0), editor.x(2.0), editor.x(1.36), editor.x(1.4));
        editor.step(|from, to| {
            assert_eq!(from, last);
            if to == raw { SegmentCheck::Clipped(wall) }
            else { assert!((to[0] - rounded[0]).abs() < 0.001); SegmentCheck::Unread }
        });
        assert_eq!(editor.points(), [editor.via(1.0)]);
        editor.poll(bit(R), 0, -0.75);
        assert_eq!(editor.points(), [editor.via(1.0)], "polling cannot certify the retreat");
        assert!(editor.mode.path_waits_for_frame());
        let retreat = editor.x(0.5);
        editor.step(|from, to| { assert_eq!([from, to], [last, retreat]); SegmentCheck::Clear });
        let mut notice = String::new();
        editor.mode.write_notice(&mut notice).unwrap();
        assert!(notice.contains("21 points left") && !notice.contains("Cannot verify past here"), "{notice}");
        editor.poll(0, 0, 0.0);
        editor.step(|_, _| panic!("release in place rechecked the verified retreat"));
        assert_eq!(editor.saved(), [editor.via(1.0), editor.via(0.5)]);
    }


    #[test]
    fn unread_release_with_no_distinct_followup_keeps_the_old_route() {
        let mut editor = Editor::new();
        let original = SavedPath { slot: 0, via: vec![editor.via(4.0)], speed: 512, back_and_forth: false };
        let mode = &mut editor.mode;
        let compiled = motion::CompiledPaths::compile(mode.layout(), &[original]).unwrap();
        let handle = RuleHandle(12);
        mode.replace_course_rules(handle);
        mode.adopt_paths(handle, &compiled, compiled.signature(u32::MAX));
        let old = mode.original_path(0);

        editor.poll(bit(R), bit(R), 0.0);
        editor.poll(0, 0, 0.5);
        assert!(editor.mode.path_waits_for_frame());
        editor.step(|_, _| SegmentCheck::Unread);
        assert!(editor.mode.path_draft().is_none());
        assert!(editor.edits.is_empty());
        assert_eq!(editor.mode.original_path(0), old);
        let mut notice = String::new();
        editor.mode.write_notice(&mut notice).unwrap();
        assert_eq!(notice, "Cannot verify this segment · previous path kept");
    }

    #[test]
    fn keeping_a_prefix_does_not_reset_the_twenty_four_vertex_limit() {
        let mut editor = Editor::new();
        editor.poll(bit(R), bit(R), 0.5);
        editor.step(clear);
        editor.poll(bit(R), 0, 0.5);
        editor.step(|_, _| SegmentCheck::Unread);
        assert_eq!(editor.points(), [editor.via(1.0)]);
        for dx in [-0.75, 0.5, -0.5].into_iter().chain([0.5, -0.5].into_iter().cycle().take(24)) {
            editor.poll(bit(R), 0, dx);
            editor.step(clear);
        }
        assert_eq!(editor.points().len(), motion::MAX_PATH_VERTICES - 1);
        let mut notice = String::new();
        editor.mode.write_notice(&mut notice).unwrap();
        assert!(notice.contains("Path full"), "{notice}");
        editor.poll(0, 0, 0.0);
        editor.step(clear);
        assert_eq!(editor.saved().len(), motion::MAX_PATH_VERTICES - 1);
    }


    #[test]
    fn keeping_a_prefix_on_the_sixth_moving_target_still_allows_the_normal_load() {
        let mut editor = Editor::new();
        editor.mode.n = 7;
        for slot in 0..7 {
            editor.mode.at[slot] = editor.x(slot as f32 * 10.0);
        }
        let paths: Vec<_> = (0..motion::MAX_MOVING_PATHS).map(|slot| {
            SavedPath { slot: slot as u8, via: vec![editor.via(slot as f32 * 10.0 + 4.0)],
                speed: 1024, back_and_forth: true }
        }).collect();
        let current = Layout { schema_version: 3, name: "Six moving targets".into(), stage: 10, used: 1,
            targets: editor.mode.layout().to_vec(), purple: vec![], start_save: None,
            precision: CoursePrecision::default(), paths: Some(paths.clone()) };
        let old_handle = RuleHandle(12);
        let compiled = motion::CompiledPaths::compile(editor.mode.layout(), &paths).unwrap();
        editor.mode.replace_course_rules(old_handle);
        editor.mode.adopt_paths(old_handle, &compiled, compiled.signature(u32::MAX));
        editor.mode.adopt([Some(hot_layout("moving", &current, old_handle)), None, None, None, None], SaveReceipt::Listed);
        editor.mode.begin_path(PathEntry::Trace, 6, false);
        assert!(editor.mode.path_draft().is_none(), "a seventh moving target remains unavailable");
        let slot = 5;
        editor.mode.cursor = editor.mode.at[slot];
        editor.mode.begin_path(PathEntry::Trace, slot as u8, false);
        editor.poll(bit(R), 0, 0.5);
        editor.step(clear);
        editor.poll(bit(R), 0, 0.5);
        editor.step(|_, _| SegmentCheck::Unread);
        assert_eq!(editor.points(), [editor.via(51.0)]);

        let load = Pad { load: true, ..Pad::default() };
        let pass = editor.mode.path_input(load, &mut |_, _| panic!("Load posted a partial path edit"));
        assert!(pass.load);
        editor.mode.feed_cursor(pass, [0.0; 2], |_, _, to| to);
        assert!(editor.mode.path_draft().is_none());
        assert_eq!(editor.mode.pending_hot().unwrap().id.as_str(), "moving");
        assert_eq!(editor.mode.course_rules(), old_handle);
        assert_eq!(editor.mode.path_edit(slot).unwrap().via[0], paths[slot].via[0]);
    }

    fn finish_menu_gesture(key: u8, one_frame: bool) {
        let mut editor = Editor::new();
        for _ in 0..6 { editor.poll(0, 0, 1.0); }
        editor.poll(bit(A), bit(A), 0.0);
        editor.mode.check_placements(|_| PointCheck::Legal);
        editor.poll(0, 0, 0.0);
        let original = editor.mode.layout().to_vec();
        assert_eq!(original.len(), 2);
        editor.mode.choose_path_entry(PathEntry::Trace);
        editor.poll(bit(A), bit(A), 0.0);
        for _ in 0..6 {
            editor.poll(0, 0, 1.0);
            editor.step(clear);
        }
        let tip = editor.mode.cursor().unwrap();
        assert!(tip[0] - original[1][0] > 8.0, "a leaked A would place a third target here");
        assert!(!editor.points().is_empty());
        for (held, pressed) in [(bit(key), bit(key)), (bit(key), 0), (bit(key), 0), (0, 0)] {
            editor.poll(held, pressed, 0.0);
            if !one_frame {
                editor.step(clear);
                editor.mode.check_placements(|_| PointCheck::Legal);
            }
        }
        if one_frame && key == A {
            assert!(editor.edits.is_empty() && editor.mode.path_waits_for_frame());
        }
        editor.step(clear);
        editor.mode.check_placements(|_| PointCheck::Legal);
        assert!(editor.mode.path_draft().is_none());
        assert_eq!(editor.mode.layout(), original, "a menu trace owns its ending button");
        if key == B {
            assert!(editor.edits.is_empty(), "B discards the draft");
            editor.poll(bit(B), bit(B), 0.0);
            editor.poll(0, 0, 0.0);
            assert_eq!(editor.mode.layout(), &original[..1]);
        } else {
            assert_eq!(editor.edits.len(), 1);
            assert_eq!(editor.edits[0].slot, 1);
            assert_eq!(editor.saved().last(), Some(&tip.map(|v| (v * 10.).round() as i32)));
        }
    }

    #[test]
    fn menu_trace_ending_b_retains_both_targets_in_play() { finish_menu_gesture(B, false); }

    #[test]
    fn menu_trace_ending_b_retains_both_targets_in_one_frame() { finish_menu_gesture(B, true); }

    #[test]
    fn menu_trace_ending_a_keeps_the_route_without_placing() {
        for one_frame in [false, true] { finish_menu_gesture(A, one_frame); }
    }

    #[test]
    fn latched_trace_saves_the_prefix_when_a_release_point_is_unread() {
        let mut editor = Editor::new();
        editor.mode.choose_path_entry(PathEntry::Trace);
        editor.poll(bit(A), bit(A), 0.0);
        editor.poll(0, 0, 0.5);
        editor.step(clear);
        editor.poll(0, 0, 0.5);
        editor.step(|_, _| SegmentCheck::Unread);
        let mut notice = String::new();
        editor.mode.write_notice(&mut notice).unwrap();
        assert_eq!(notice, "Cannot verify past here · 22 points left · press A to keep");
        editor.poll(bit(A), bit(A), 0.5);
        assert!(editor.mode.path_waits_for_frame());
        assert!(editor.edits.is_empty(), "One Frame held the final sample");
        let (last, wanted) = (editor.x(1.0), editor.x(3.0));
        editor.step(|from, to| {
            assert_eq!([from, to], [last, wanted]);
            SegmentCheck::Unread
        });
        assert_eq!(editor.saved(), [editor.via(1.0)]);
    }

    #[test]
    fn latched_release_consumes_a_and_applies_its_new_dpad_direction() {
        let mut editor = Editor::new();
        editor.mode.choose_path_entry(PathEntry::Trace);
        editor.poll(bit(A), bit(A), 0.0);
        editor.poll(0, 0, 0.0);
        editor.poll(bit(A) | bit(DPAD_RIGHT), bit(A) | bit(DPAD_RIGHT), 0.0);
        assert_eq!(editor.mode.layout(), [editor.at]);
        editor.step(clear);
        assert_eq!(editor.saved(), [editor.via(1.0)]);
    }
}
