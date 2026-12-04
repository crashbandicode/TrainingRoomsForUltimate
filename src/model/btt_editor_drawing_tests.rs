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
    fn simplification_certifies_the_settled_anchor_after_one_frame_placement() {
        let mut editor = Editor::new();
        let (one, two) = (editor.x(1.0), editor.x(2.0));
        editor.poll(bit(R), bit(R), 0.5);
        editor.mode.check_placements(|[_, y]| Some(y + 0.9));
        let settled = editor.mode.layout()[0];
        assert_ne!(settled, editor.at);
        editor.step(clear);
        editor.poll(0, 0, 0.5);
        let mut checked_shortcut = false;
        editor.step(|from, to| {
            if [from, to] == [settled, two] {
                checked_shortcut = true;
                SegmentCheck::Clipped(from)
            } else {
                SegmentCheck::Clear
            }
        });
        assert!(checked_shortcut, "simplification must test the actual settled first segment");
        assert_eq!(editor.saved(), [one, two].map(|point| point.map(|v| (v * 10.0).round() as i32)));
        assert_eq!(editor.edits[0].anchor, settled);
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
