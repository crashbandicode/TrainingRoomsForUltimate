lib_unit_tests! {
    use super::*;

    fn placed() -> Btt {
        let mut mode = Btt::IDLE;
        mode.enter(10);
        mode.close_menu(true, true);
        mode.feed(Pad { pressed: bit(A), held: bit(A), ..Default::default() });
        mode
    }

    fn tap(mode: &mut Btt, button: u8) -> Option<PathEdit> {
        let mut edit = None;
        for edge in [bit(button), 0] {
            let pad = mode.path_input(Pad { held: edge, pressed: edge, ..Default::default() }, &mut |_, sent| {
                assert!(edit.replace(sent).is_none());
                Some(42)
            });
            mode.feed_cursor(pad, [0.0; 2], |_, _, to| to);
        }
        edit
    }

    fn install(mode: &mut Btt, speed: u32) -> SavedPath {
        let anchor = mode.layout()[0];
        let route = SavedPath { slot: 0, via: vec![[(anchor[0] * 10.0) as i32 + 40, (anchor[1] * 10.0) as i32]],
            speed, back_and_forth: true };
        let compiled = motion::CompiledPaths::compile(mode.layout(), core::slice::from_ref(&route)).unwrap();
        let handle = RuleHandle(12);
        mode.replace_course_rules(handle);
        mode.adopt_paths(handle, &compiled, compiled.signature(u32::MAX));
        route
    }

    #[test]
    fn options_belong_to_the_selected_target_and_never_place_or_remove_it() {
        let mut mode = placed();
        let anchor = mode.layout()[0];
        assert!(tap(&mut mode, ZR).is_none());
        assert_eq!(mode.path_panel().map(|p| (p.slot, p.speed, p.back_and_forth)), Some((0, 1024, true)));
        tap(&mut mode, DPAD_LEFT);
        tap(&mut mode, DPAD_DOWN);
        tap(&mut mode, A);
        assert_eq!(mode.path_settings(0), (512, false));
        tap(&mut mode, B);
        assert!(mode.path_panel().is_none());
        assert_eq!(mode.layout(), [anchor]);
        install(&mut mode, 1024);
        tap(&mut mode, ZR);
        let sent = tap(&mut mode, DPAD_RIGHT).unwrap();
        assert_eq!((sent.slot, sent.speed, sent.len, sent.anchor), (0, 2048, 1, anchor));
        assert!(tap(&mut mode, A).is_none());
        mode.settle_path_edit(|ticket| { assert_eq!(ticket, 42); Some(false) });
        assert_eq!(mode.path_panel().unwrap().speed, 1024);
    }

    #[test]
    fn preview_back_does_not_undo_a_target_on_the_following_release() {
        let mut mode = placed();
        tap(&mut mode, B);
        let place = Pad { held: bit(A), pressed: bit(A), ..Pad::default() };
        mode.feed(place);
        for _ in 0..6 {
            mode.feed(Pad { stick: [1.0, 0.0], ..Pad::default() });
        }
        mode.feed(place);
        let original = mode.layout().to_vec();
        assert_eq!(original.len(), 2);
        mode.choose_path_entry(PathEntry::Preview);
        for (held, pressed) in [(bit(B), bit(B)), (bit(B), 0), (bit(B), 0), (bit(B), 0), (0, 0)] {
            let pad = mode.path_input(Pad { held, pressed, ..Pad::default() }, &mut |_, _| unreachable!());
            mode.feed_cursor(pad, [0.0; 2], |_, _, to| to);
        }
        assert!(mode.preview_tick().is_none());
        assert_eq!(mode.layout(), original, "the B press for Preview must own its release");
        tap(&mut mode, B);
        assert_eq!(mode.layout(), &original[..1], "a new placement B still undoes once");
    }

    fn held_polls(mode: &mut Btt, button: u8, advance: bool) {
        for (held, pressed) in [(bit(button), bit(button)), (bit(button), 0), (bit(button), 0), (0, 0)] {
            let pad = mode.path_input(Pad { held, pressed, ..Pad::default() }, &mut |_, _| unreachable!());
            mode.feed_cursor(pad, [0.0; 2], |_, _, to| to);
            if advance {
                mode.advance_path_preview();
                mode.check_placements(|_| PointCheck::Legal);
            }
        }
    }

    #[test]
    fn modal_buttons_own_their_held_polls_at_full_speed_and_one_frame() {
        for advance in [true, false] {
            for entry in [PathEntry::Preview, PathEntry::Options, PathEntry::Trace] {
                let mut mode = placed();
                let anchor = mode.layout()[0];
                let b_down = Pad { held: bit(B), pressed: bit(B), ..Pad::default() };
                mode.feed_cursor(b_down, [0.0; 2], |_, _, to| to);
                mode.choose_path_entry(entry);
                for held in [bit(B), 0] {
                    let pad = mode.path_input(Pad { held, ..Pad::default() }, &mut |_, _| unreachable!());
                    mode.feed_cursor(pad, [0.0; 2], |_, _, to| to);
                }
                if entry == PathEntry::Options {
                    held_polls(&mut mode, A, advance);
                    assert!(mode.path_panel().is_some());
                }
                held_polls(&mut mode, B, advance);
                assert!(mode.path_panel().is_none() && mode.preview_tick().is_none());
                assert!(mode.editor.choose.is_none());
                mode.check_placements(|_| PointCheck::Legal);
                assert_eq!(mode.layout(), [anchor], "{entry:?}, fighter passes {advance}");
                held_polls(&mut mode, B, advance);
                assert!(mode.layout().is_empty());
            }
        }
    }

    #[test]
    fn covered_input_and_layout_load_cancel_an_armed_placement_undo() {
        for load in [false, true] {
            let mut mode = placed();
            let mut anchor = mode.layout()[0];
            let b_down = Pad { held: bit(B), pressed: bit(B), ..Pad::default() };
            mode.feed_cursor(b_down, [0.0; 2], |_, _, to| to);
            if load {
                anchor[0] += 20.0;
                let mut at = [[0.0; 2]; MAX];
                at[0] = anchor;
                mode.apply(Hot { id: FixedPath::new(), name: FixedPath::new(), n: 1,
                    stamp: 0, at, purple: 0, rules: RuleHandle::ANY });
            } else {
                mode.interrupt_input();
            }
            for held in [bit(B), bit(B), 0] {
                mode.feed_cursor(Pad { held, ..Pad::default() }, [0.0; 2], |_, _, to| to);
            }
            assert_eq!(mode.layout(), [anchor]);
            tap(&mut mode, B);
            assert!(mode.layout().is_empty());
        }
    }

    #[test]
    fn preview_entry_matches_target_options() {
        for with_path in [false, true] {
            let mut menu = placed();
            let mut panel = placed();
            if with_path {
                install(&mut menu, 2048);
                install(&mut panel, 2048);
            }
            let count = menu.layout().len();
            let cursor = menu.cursor();
            menu.choose_path_entry(PathEntry::Preview);
            tap(&mut panel, ZR);
            tap(&mut panel, DPAD_UP);
            tap(&mut panel, A);
            for tick in 0..5 {
                assert_eq!(menu.advance_path_preview(), panel.advance_path_preview());
                assert_eq!(menu.preview_tick(), Some(tick));
                assert_eq!(menu.target_position(0), panel.target_position(0));
                assert_eq!(menu.frames, 0);
                assert_eq!(menu.phase(), Phase::Placing);
            }
            for key in [A, PLUS, X, R, ZR] {
                assert!(tap(&mut menu, key).is_none());
                assert_eq!(menu.layout().len(), count);
                assert_eq!(menu.preview_tick(), Some(4));
            }
            tap(&mut menu, B);
            tap(&mut panel, B);
            assert!(menu.preview_tick().is_none() && menu.path_panel().is_none());
            assert_eq!(menu.cursor(), cursor);
            assert_eq!(panel.path_panel().map(|p| (p.row, p.preview)), Some((4, false)));
            assert_eq!(menu.target_position(0), panel.target_position(0));
        }
        let mut empty = Btt::IDLE;
        empty.enter(10);
        empty.close_menu(true, true);
        empty.choose_path_entry(PathEntry::Preview);
        assert_eq!(empty.preview_tick(), Some(0), "the menu preview opens without selecting a target");
        tap(&mut empty, B);
        assert!(empty.preview_tick().is_none());
    }

    #[test]
    fn preview_returns_to_its_row_without_advancing_the_race_or_making_a_helper() {
        let mut mode = placed();
        install(&mut mode, 2048);
        let anchor = mode.layout()[0];
        let cursor = mode.cursor();
        let best = mode.best_key();
        tap(&mut mode, ZR);
        tap(&mut mode, DPAD_UP);
        tap(&mut mode, A);
        for (tick, dx) in [(0, 0.0), (1, 2.0), (2, 4.0), (3, 2.0)] {
            mode.advance_path_preview();
            assert_eq!(mode.preview_tick(), Some(tick));
            assert_eq!(mode.target_position(0), [anchor[0] + dx, anchor[1]]);
            assert_eq!(mode.frames, 0);
            assert!(mode.lockon_targets(false).iter().all(Option::is_none));
            assert_eq!(mode.look().iter().flatten().count(), 1);
        }
        tap(&mut mode, B);
        assert_eq!(mode.path_panel().map(|p| (p.row, p.preview)), Some((4, false)));
        assert_eq!(mode.target_position(0), anchor);
        tap(&mut mode, A);
        mode.advance_path_preview();
        assert_eq!(mode.target_position(0), anchor);
        tap(&mut mode, B);
        tap(&mut mode, B);
        assert_eq!((mode.cursor(), mode.best_key(), mode.frames, mode.broken), (cursor, best, 0, 0));
    }

    #[test]
    fn remove_stores_undo_only_after_acceptance_and_slot_reuse_forgets_it() {
        let mut mode = placed();
        install(&mut mode, 512);
        let old = mode.original_path(0);
        tap(&mut mode, ZR);
        for _ in 0..3 { tap(&mut mode, DPAD_DOWN); }
        let remove = tap(&mut mode, A).unwrap();
        assert_eq!(remove.len, 0);
        assert!(!mode.path_panel().unwrap().can_undo);
        mode.apply_path_edit(&remove, RuleHandle::ANY);
        mode.adopt_paths(RuleHandle::ANY, &motion::CompiledPaths::EMPTY, 0);
        mode.settle_path_edit(|_| Some(true));
        assert_eq!(mode.path_panel().map(|p| (p.can_undo, p.has_path)), Some((true, false)));
        tap(&mut mode, DPAD_UP);
        assert_eq!(tap(&mut mode, A), Some(old));
        mode.settle_path_edit(|_| Some(false));
        tap(&mut mode, B);
        tap(&mut mode, B);
        assert!(mode.layout().is_empty());
        tap(&mut mode, A);
        assert!(mode.layout().is_empty(), "a newly queued target cannot enter Options before validation");
        mode.check_placements(|_| PointCheck::Legal);
        tap(&mut mode, ZR);
        assert!(!mode.path_panel().unwrap().can_undo);
    }

    #[test]
    fn remapped_save_wins_in_menu_target_choice_on_pro_and_gamecube() {
        use crate::model::chords::{physical_mask, ChordSet, Detector, Sample, STYLE_GAMECUBE};

        for style in [1, STYLE_GAMECUBE] {
            let mut mode = placed();
            mode.choose_path_entry(PathEntry::Trace);
            let mut set = ChordSet::factory();
            set.save_state.0 = bit(R) | bit(A);
            let physical = physical_mask(style, set.save_state.0);
            let sample = Sample::of(style, physical, physical);
            let mut detector = Detector::new();
            detector.poll(&set, sample, false);
            let (save, load) = detector.take_placing();
            assert!(save);

            let pad = Pad { held: sample.held, pressed: sample.pressed, save, load, ..Pad::default() };
            let pass = mode.path_input(pad, &mut |_, _| panic!("Save posted a path edit"));
            mode.feed_cursor(pass, [0.0; 2], |_, _, to| to);
            assert!(matches!(mode.take_ask(), Some(Ask::Save(..))));
            assert!(mode.path_draft().is_none());
        }
    }

    #[test]
    fn menu_target_choice_supersedes_an_armed_options_shoulder() {
        let mut mode = placed();
        let shoulder = Pad { held: bit(ZR), pressed: bit(ZR), ..Pad::default() };
        mode.path_input(shoulder, &mut |_, _| panic!("holding shoulder posted an edit"));
        mode.choose_path_entry(PathEntry::Trace);
        let pass = mode.path_input(Pad::default(), &mut |_, _| panic!("releasing shoulder posted an edit"));
        mode.feed_cursor(pass, [0.0; 2], |_, _, to| to);
        assert!(mode.path_panel().is_none());
        tap(&mut mode, A);
        assert!(mode.path_draft().is_some());
    }

    #[test]
    fn a_layout_chord_wins_over_options_but_preview_owns_its_inputs() {
        let mut mode = placed();
        tap(&mut mode, ZR);
        assert!(mode.path_panel().is_some());
        let pick = Pad { held: bit(ZL) | bit(DPAD_RIGHT), pressed: bit(DPAD_RIGHT), ..Pad::default() };
        let pass = mode.path_input(pick, &mut |_, _| panic!("layout chord posted a path edit"));
        assert_eq!(pass.pressed, bit(DPAD_RIGHT));
        assert!(mode.path_panel().is_none());

        tap(&mut mode, ZR);
        tap(&mut mode, DPAD_UP);
        tap(&mut mode, A);
        let pass = mode.path_input(Pad { save: true, ..Pad::default() },
            &mut |_, _| panic!("Preview posted a path edit"));
        mode.feed_cursor(pass, [0.0; 2], |_, _, to| to);
        assert!(mode.take_ask().is_none());
        assert_eq!(mode.preview_tick(), Some(0));
    }

    #[test]
    fn save_chord_owns_the_shoulder_and_gamecube_prompts_name_its_buttons() {
        let mut mode = placed();
        mode.set_path_pad_style(true);
        let mut text = String::new();
        mode.write_notice(&mut text).unwrap();
        assert!(text.contains("Z trace") && text.contains("R trigger options"));
        let busy = Pad { held: bit(R), pressed: bit(R), save: true, ..Default::default() };
        let passing = mode.path_input(busy, &mut |_, _| panic!("chord posted an edit"));
        assert!(passing.save && mode.path_draft().is_none());
        mode.feed_cursor(passing, [0.0; 2], |_, _, to| to);
        assert!(matches!(mode.take_ask(), Some(Ask::Save(..))));
    }
}
