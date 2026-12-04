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
    let (compiled, actual_signature) = bank.geometry(masked).unwrap();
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
    let (compiled, signature) = bank.geometry(old_rule).unwrap();
    mode.adopt_paths(old_rule, compiled, signature);
    mode.close_menu(true, true);
    mode.adopt(five_with_rules(&[("chosen".to_owned(), selected)], 1, |lay| bank.intern_layout(lay)), false);

    mode.feed_cursor(Pad { load: true, ..Pad::default() }, |_, _, to| to);
    assert_eq!(mode.pending_hot().unwrap().id.as_str(), "chosen");
    assert_eq!(mode.layout(), old.targets.as_slice());
    assert_eq!(mode.course_rules(), old_rule);
    assert!(mode.take_ask().is_none());
    mode.adopt([None; HOT], false);
    let roots = mode.course_rule_roots();
    assert!(roots.contains(&old_rule));
    assert!(roots.contains(&selected_rule));
    bank.retain_live(|id| roots.contains(&id));

    let (compiled, signature) = bank.geometry(selected_rule).unwrap();
    mode.commit_hot_load();
    assert!(!mode.paths_current());
    assert!(matches!(mode.take_ask(), Some(Ask::Use(10, id)) if id.as_str() == "chosen"));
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
fn busy_course_definition_fences_every_scorer_before_contact_admission() {
    let runtime = include_str!("../runtime/features/btt.rs");
    let (_, after) = runtime.split_once("unsafe fn score_attempt(").unwrap();
    let (score, pass) = after.split_once("unsafe fn pass(").unwrap();
    let admission = score.find("if !mode.paths_current() || !course_snapshot_ready() { return 0; }").unwrap();
    let gather = score.find(".gather_precision(").unwrap();
    let final_admission = score.find(".filter(|_| course_snapshot_ready()) else { return 0; };").unwrap();
    let unqualified_contact = score.find("if red >> i & 1 == 0").unwrap();
    assert!(admission < gather && gather < final_admission && final_admission < unqualified_contact);
    assert!(score.contains("let Some(restricted) = with_course_definition("));
    assert!(pass.find("if on && paths_current && course_snapshot_ready()").unwrap()
        < pass.find("take_btt_projectiles(").unwrap());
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
