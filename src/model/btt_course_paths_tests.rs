lib_unit_tests! {
use super::*;

fn path(slot: u8, end: [i32; 2]) -> SavedPath {
    SavedPath { slot, via: vec![end], speed: 1024, back_and_forth: false }
}

fn course(stage: i32, first: [f32; 2], paths: Vec<SavedPath>) -> Layout {
    Layout {
        schema_version: 4, name: format!("Course {stage}"), stage, used: 1,
        targets: vec![first, [40.0, 12.0]], purple: vec![1], start_save: None,
        precision: CoursePrecision::default(), paths: Some(paths),
    }
}

#[test]
fn combined_rule_bank_keys_geometry_by_exact_moving_anchor_and_shared_revision() {
    let mut bank = CourseRuleBank::new();
    let mut layout = course(10, [0.0001, 0.0], vec![path(0, [100, 0])]);
    let first = bank.intern_layout(&layout).unwrap();
    assert_ne!(first, RuleHandle::ANY);
    let signature = bank.geometry(first).unwrap().1;

    layout.stage = 11;
    layout.targets[1] = [-50.0, 15.0];
    assert_eq!(bank.intern_layout(&layout), Some(first), "static anchors do not affect cached moving lengths");
    layout.targets[0][0] = 0.0002;
    let second = bank.intern_layout(&layout).unwrap();
    assert_ne!(second, first, "anchors with the same fixed rounding can still have different positions");
    assert_ne!(bank.geometry(second).unwrap().1, signature);

    let options = CoursePrecision { options: CourseOptions { counters: true, ..CourseOptions::default() }, ..CoursePrecision::default() };
    let revised = bank.revise_precision(first, u32::MAX, &options).unwrap();
    assert_ne!(revised, first);
    let retained = bank.geometry(first).unwrap().0 as *const motion::CompiledPaths;
    assert!(core::ptr::eq(bank.geometry(revised).unwrap().0, retained));
    bank.retain_live(|handle| handle == revised);
    assert!(bank.geometry(first).is_none());
    assert!(bank.geometry(second).is_none());
    assert_eq!(bank.get(revised), Some(&options));
    assert!(core::ptr::eq(bank.geometry(revised).unwrap().0, retained));
}

#[test]
fn precision_edit_uses_only_retained_moving_slots_and_reuses_its_cached_save_geometry() {
    let mut bank = CourseRuleBank::new();
    let mut layout = course(10, [0.0401, 0.0], vec![path(0, [100, 0]), path(1, [500, 120])]);
    let old = bank.intern_layout(&layout).unwrap();
    let signature = bank.geometry(old).unwrap().0.signature(1);
    layout.precision.options.random = true;
    let masked = bank.revise_precision(old, 1, &layout.precision).unwrap();
    let (compiled, actual_signature, _) = bank.geometry(masked).unwrap();
    assert_eq!(actual_signature, signature);
    assert!(compiled.contains(0));
    assert!(!compiled.contains(1));
    assert_eq!(compiled.position(0, layout.targets[0], 6), bank.geometry(old).unwrap().0.position(0, layout.targets[0], 6));
    assert_eq!(bank.authored_paths(masked).unwrap(), &layout.paths.as_ref().unwrap()[..1]);
    layout.paths.as_mut().unwrap().truncate(1);
    assert_eq!(bank.intern_layout(&layout), Some(masked));

    assert_eq!(bank.revise_precision(masked, 0, &CoursePrecision::default()), Some(RuleHandle::ANY));
    assert_eq!(bank.geometry(RuleHandle::ANY).unwrap().1, 0);
    assert!(bank.authored_paths(RuleHandle::ANY).unwrap().is_empty());
}

#[test]
fn delayed_hot_chord_retains_current_course_and_roots_exact_selection_until_adoption() {
    let mut bank = CourseRuleBank::new();
    let old = course(10, [0.0401, 0.0], vec![path(0, [100, 0])]);
    let selected = course(10, [2.0, 0.0], vec![path(0, [120, 0])]);
    let old_rule = bank.intern_layout(&old).unwrap();
    let selected_rule = bank.intern_layout(&selected).unwrap();
    let mut mode = Btt::IDLE;
    mode.enter(10);
    mode.apply(hot_layout("old", &old, old_rule));
    let (compiled, signature, _) = bank.geometry(old_rule).unwrap();
    mode.adopt_paths(old_rule, compiled, signature);
    mode.close_menu(true, true);
    mode.adopt(five_with_rules(&[("chosen".to_owned(), selected)], 1, |lay| bank.intern_layout(lay)), SaveReceipt::Listed);

    mode.feed_cursor(Pad { load: true, ..Pad::default() }, [0.0; 2], |_, _, to| to);
    assert_eq!(mode.pending_hot().unwrap().id.as_str(), "chosen");
    assert_eq!(mode.layout(), old.targets.as_slice());
    assert_eq!(mode.course_rules(), old_rule);
    assert!(mode.take_ask().is_none());
    mode.adopt([None; HOT], SaveReceipt::Listed);
    let roots = mode.course_rule_roots();
    assert!(roots.contains(&old_rule));
    assert!(roots.contains(&selected_rule));
    bank.retain_live(|id| roots.contains(&id));

    let (compiled, signature, _) = bank.geometry(selected_rule).unwrap();
    mode.commit_hot_load();
    assert!(!mode.paths_current());
    assert!(matches!(mode.take_ask(), Some(Ask::Use(10, id, _)) if id.as_str() == "chosen"));
    mode.adopt_paths(selected_rule, compiled, signature);
    assert!(mode.paths_current());
    assert_eq!(mode.target_position(0), [2.0, 0.0]);

    mode.enter(11);
    mode.enter(10);
    assert_eq!(mode.course_rules(), selected_rule);
    mode.adopt_paths(selected_rule, compiled, signature);
    assert!(mode.paths_current());
    assert_eq!(mode.target_position(0), [2.0, 0.0]);
}

#[test]
fn single_path_edit_keeps_other_geometry_precision_and_placement() {
    let mut bank = CourseRuleBank::new();
    let mut layout = course(10, [0.0401, 0.0], vec![path(0, [100, 0]), path(1, [500, 120])]);
    layout.precision.options = CourseOptions { counters: true, random: true, ..CourseOptions::default() };
    let initial = bank.intern_layout(&layout).unwrap();
    let mut mode = Btt::IDLE;
    mode.enter(10);
    mode.apply(hot_layout("edit", &layout, initial));
    let (compiled, signature, _) = bank.geometry(initial).unwrap();
    mode.adopt_paths(initial, compiled, signature);
    mode.close_menu(true, true);

    let original = mode.path_edit(0).unwrap();
    let other = mode.path_edit(1).unwrap();
    let mut changed = original;
    changed.via[0] = [200, 20];
    changed.speed = 2048;
    changed.back_and_forth = true;
    let mask = mode.allowed_path_slots();
    assert!(mode.path_edit_matches(&changed, initial, mask));
    assert!(mode.path_edit_anchor_settled(changed.slot));
    assert!(bank.revise_path(initial, mask, &original).is_none());

    let different_anchor = motion::PathEdit { anchor: [0.04, 0.0], ..changed };
    assert!(!mode.path_edit_matches(&different_anchor, initial, mask));
    assert!(bank.revise_path(initial, mask, &different_anchor).is_none());
    assert!(bank.revise_path(initial, mask, &motion::PathEdit { len: 24, ..changed }).is_none());

    let edited = bank.revise_path(initial, mask, &changed).unwrap();
    assert_ne!(edited, initial);
    assert_eq!(mode.path_edit(0), Some(original), "the writer cannot apply game geometry");
    let (compiled, signature, _) = bank.geometry(edited).unwrap();
    mode.apply_path_edit(edited);
    mode.adopt_paths(edited, compiled, signature);
    assert_eq!(mode.layout(), layout.targets.as_slice());
    assert_eq!(mode.phase(), Phase::Placing);
    assert_eq!(mode.path_edit(0), Some(changed));
    assert_eq!(mode.path_edit(1), Some(other));
    assert_eq!(bank.get(edited), Some(&layout.precision));
    assert!(!mode.path_edit_matches(&original, initial, mask));
    assert_eq!(bank.revise_path(edited, mask, &original), Some(initial), "undo restores the exact prior route");

    let remove = motion::PathEdit { len: 0, ..changed };
    let removed = bank.revise_path(edited, mask, &remove).unwrap();
    let (compiled, signature, _) = bank.geometry(removed).unwrap();
    mode.apply_path_edit(removed);
    mode.adopt_paths(removed, compiled, signature);
    assert!(mode.path_edit(0).is_none());
    assert_eq!(mode.path_edit(1), Some(other));
    assert_eq!(bank.get(removed), Some(&layout.precision));
}

#[test]
fn retracing_the_same_slot_after_remove_and_readd_restores_its_eligibility() {
    let mut bank = CourseRuleBank::new();
    let layout = course(10, [0.0, 0.0], vec![path(0, [100, 0]), path(1, [500, 120])]);
    let rules = bank.intern_layout(&layout).unwrap();
    let mut mode = Btt::IDLE;
    mode.enter(10);
    mode.apply(hot_layout("reused", &layout, rules));
    let (compiled, signature, _) = bank.geometry(rules).unwrap();
    mode.adopt_paths(rules, compiled, signature);
    mode.close_menu(true, true);
    let original = mode.path_edit(1).unwrap();
    let generation = mode.path_generation;
    let revision = mode.placement_revision();

    mode.cursor = original.anchor;
    mode.feed(Pad { held: bit(B), pressed: bit(B), ..Pad::default() });
    mode.feed_cursor(Pad { held: bit(A), pressed: bit(A), ..Pad::default() }, [0.0; 2], |_, _, to| to);
    assert_eq!(mode.layout(), &layout.targets[..1], "the replacement A waits for a real frame");
    assert_eq!(mode.placement_revision(), revision.wrapping_add(2));
    assert!(mode.path_edit(1).is_none(), "the previous target's path stays detached");
    assert!(!mode.path_edit_anchor_settled(original.slot));
    mode.check_placements(|_| PointCheck::Legal);
    assert!(mode.path_edit_anchor_settled(original.slot));
    assert_eq!(mode.layout(), layout.targets.as_slice(), "released B and new A can share a poll");

    let mask = mode.allowed_path_slots();
    assert_eq!(bank.revise_path(rules, mask, &original), Some(rules), "identical authored geometry reuses the bank entry");
    mode.apply_path_edit(rules);
    let (compiled, signature, _) = bank.geometry(rules).unwrap();
    mode.adopt_paths(rules, compiled, signature);
    assert_eq!(mode.path_edit(1), Some(original));
    assert_eq!(mode.path_signature, signature);
    assert_ne!(mode.path_generation, generation);
}

#[test]
fn editor_fence_does_not_expose_a_speculative_path_to_other_commands() {
    let fence = CourseFence::new();
    assert!(fence.begin());
    assert!(!fence.begin_edit());
    fence.complete();
    assert!(fence.begin_edit());
    assert!(fence.pending());
    assert!(!fence.begin());
    assert!(!fence.begin_edit());
    fence.complete_edit();
    assert!(!fence.pending());
    assert!(fence.begin());
    fence.complete();
}

#[test]
fn candidate_load_does_not_stamp_a_file_and_use_requires_the_accepted_binding() {
    let scratch = crate::test_scratch::Scratch::new("btt-pending-path-use");
    let root = scratch.join("root");
    let layout = course(10, [0.0, 0.0], vec![path(0, [100, 0])]);
    let id = save_new_with_paths(&root, layout.stage, "Battlefield", &layout.targets, 2,
        Some("old-save".to_owned()), (layout.precision, layout.paths.unwrap())).unwrap();
    let staged = load_candidate(&root, &id, 10).unwrap();
    let stamp = staged.play_stamp();
    assert_eq!(library(&root).load(&id).unwrap().used, staged.used);
    assert!(load_candidate(&root, &id, 11).is_err());

    use_file(&root, &id, Some("new name")).unwrap();
    let (used, _) = finish_layout_use(&root, &id, 10, stamp).unwrap();
    assert_eq!(used.name, "new name");
    assert_eq!(used.start_save.as_deref(), Some("old-save"));

    let mut changed = used;
    changed.start_save = Some("unrelated-save".to_owned());
    library(&root).overwrite(&id, &changed).unwrap();
    assert!(finish_layout_use(&root, &id, 10, stamp).is_err());
    assert_eq!(library(&root).load(&id).unwrap(), changed);
}

#[test]
fn a_partner_does_not_sweep_against_a_frozen_moving_target() {
    let mut mode = Btt::IDLE;
    let layout = course(10, [0.; 2], vec![path(0, [100, 0])]);
    let mut bank = CourseRuleBank::new();
    let rule = bank.intern_layout(&layout).unwrap();
    mode.enter(10);
    mode.apply(hot_layout("moving", &layout, rule));
    let (paths, sig, _) = bank.geometry(rule).unwrap();
    mode.adopt_paths(rule, paths, sig);
    mode.phase = Phase::Running;
    mode.pass_indexed(true, |_, _| false); // initial anchor
    let co_moving = eggs::Hit([7.5,0.,0.], [6.5,0.,0.], 2., 5.);
    for (fighter, keeper) in [(10, true), (11, false)] {
        assert_eq!(mode.keeper(fighter), keeper);
        let previous = mode.previous_disc(0, keeper);
        assert!(mode.previous_disc(1, keeper).is_some()); // stationary spare retains its partner sweep
        assert_eq!(mode.pass_indexed(keeper, |slot, spot| {
            if slot != 0 { return false; }
            assert_eq!(spot, [1.,0.]);
            eggs::Disc(spot, previous).depth(&co_moving, true).is_some()
        }), 0);
    }
}

#[test]
fn busy_moving_course_fences_projectile_sampling_and_all_contacts() {
    let runtime = include_str!("../runtime/features/btt.rs");
    let (_, after) = runtime.split_once("unsafe fn score_attempt(").unwrap();
    let (score, pass) = after.split_once("unsafe fn pass(").unwrap();
    let definition = score.find("let restricted = with_course_definition(").unwrap();
    let gather = score.find(".gather_precision(").unwrap();
    let read_again = score.find("}).filter(|_| course_snapshot_ready());").unwrap();
    let moving_fence = score.find("if restricted.is_none() && mode.has_moving_paths() { return 0; }").unwrap();
    let score_contacts = score.find("let broken = mode.pass_indexed_with_key(").unwrap();
    assert!(definition < gather && gather < read_again && read_again < moving_fence && moving_fence < score_contacts);

    let (_, contact_ready) = runtime.split_once("fn course_contact_ready()").unwrap();
    let (contact_ready, _) = contact_ready.split_once("\n}").unwrap();
    assert!(contact_ready.contains("GEOMETRY_MOVING => !COURSE_FENCE.pending()"));
    assert!(pass.find("&& paths_current && course_contact_ready()").unwrap()
        < pass.find("take_btt_projectiles(").unwrap());
}

#[test]
fn motion_admission_reflects_retained_slots_and_the_diagnostic_spike() {
    let mut mode = Btt::IDLE;
    let moving = course(10, [0.0; 2], vec![path(1, [500, 120])]);
    let mut bank = CourseRuleBank::new();
    let rule = bank.intern_layout(&moving).unwrap();
    let (compiled, signature, _) = bank.geometry(rule).unwrap();

    mode.enter(10);
    mode.apply(hot_layout("moving", &moving, rule));
    mode.adopt_paths(rule, compiled, signature);
    assert!(mode.has_moving_paths());
    mode.cursor = mode.at[1];
    mode.remove_placement();
    assert_eq!(mode.n, 1);
    assert!(!mode.has_moving_paths());

    let mut spike = Btt::IDLE;
    spike.enter(10);
    spike.close_menu(true, true);
    assert!(spike.start_path_spike([0.0; 2]));
    assert!(spike.has_moving_paths());
}

#[test]
fn concurrent_layout_mutations_preserve_paths_and_allocate_unique_names_and_use_stamps() {
    use std::collections::BTreeSet;
    use std::sync::Barrier;
    use std::thread;

    let scratch = crate::test_scratch::Scratch::new("btt-worker-transaction");
    let root = scratch.join("root");
    let layout = course(10, [0.0401, 0.0], vec![path(0, [100, 0]), path(1, [500, 120])]);
    let create = || save_new_with_paths(&root, layout.stage, "Battlefield", &layout.targets, 2,
        None, (layout.precision.clone(), layout.paths.clone().unwrap()));
    let original = create().unwrap();

    let started = Barrier::new(10);
    thread::scope(|workers| {
        for index in 0..10 {
            let (root, id, started, create) = (&root, original.as_str(), &started, &create);
            workers.spawn(move || {
                started.wait();
                match index {
                    0 => { use_file(root, id, Some("Renamed course")).unwrap(); }
                    1 => { load_for_use(root, id, Some(10)).unwrap(); }
                    2..=5 => { duplicate(root, id, "Battlefield").unwrap(); }
                    _ => { create().unwrap(); }
                }
            });
        }
    });

    let (rows, skipped) = all(&root);
    assert_eq!((rows.len(), skipped), (9, 0));
    let names: BTreeSet<_> = rows.iter().map(|(_, layout)| layout.name.as_str()).collect();
    let uses: BTreeSet<_> = rows.iter().map(|(_, layout)| layout.used).collect();
    assert_eq!((names.len(), uses.len()), (9, 9));
    assert_eq!(library(&root).load(&original).unwrap().name, "Renamed course");
    assert!(rows.iter().all(|(_, entry)| entry.paths == layout.paths && entry.targets == layout.targets));

    let started = Barrier::new(2);
    thread::scope(|workers| {
        workers.spawn(|| {
            started.wait();
            let use_result = load_for_use(&root, &original, Some(10));
            assert!(use_result.is_ok() || matches!(use_result, Err(StoreError::NotFound(_))));
        });
        started.wait();
        delete(&root, &original).unwrap();
    });
    assert!(matches!(library(&root).load(&original), Err(StoreError::NotFound(_))));
}
}
