//! rc.14 Break the Targets, the saved layouts' files (btt-5, `artifacts/rc14-btt-layouts/DESIGN.md`): one file each in
//! `layouts/`, this stage's in Recording's order (the hot five, then by name), Save always a new file, the use stamps, the
//! Saved layouts list's frame and footer.

lib_unit_tests! {
use super::*;
use crate::model::frame::Frame;
use crate::engine::library::{Kind, RecordingIndex, Use};
use crate::model::menu::{Env, Menu};
use crate::model::recording_menu::SaveFile;
use crate::model::screens::hot_list_frame;
use crate::model::settings::Settings;

/// A fresh data folder for one case.
fn dir(case: &str) -> crate::test_scratch::Scratch {
    crate::test_scratch::Scratch::new(&format!("tr-btt5-{case}"))
}

/// This stage's listed names, in order, and how many are hot.
fn names(root: &Path, stage: i32) -> (Vec<String>, usize) {
    let (rows, hot) = listed(&all(root).0, stage);
    (rows.into_iter().map(|r| r.1.name).collect(), hot)
}

/// Save writes a new file every time, named `Layout N · <stage>` with the lowest free N on that stage; the file holds the
/// stage, the targets and its use; nothing already there is replaced.
fn layout_save_makes_a_new_file_never_overwrites() {
    let scratch = dir("save");
    let root = scratch.join("root");
    assert_eq!(all(&root), (vec![], 0), "no folder: no layouts, nothing wrong");
    let first = save_new(&root, 0, "Battlefield", &[[-20.0, 15.0], [0.0, 15.0]], 0, None).unwrap();
    let bytes = std::fs::read(root.join(DIR).join(format!("{first}.json"))).unwrap();
    let second = save_new(&root, 0, "Battlefield", &[[-20.0, 15.0], [0.0, 15.0]], 0, None).unwrap();
    assert_ne!(first, second, "the same targets again: a second file");
    assert_eq!(std::fs::read(root.join(DIR).join(format!("{first}.json"))).unwrap(), bytes, "the first file is untouched");
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!((json["schema_version"].as_u64(), json["name"].as_str(), json["stage"].as_i64()), (Some(1), Some("Layout 1 · Battlefield"), Some(0)));
    assert_eq!((json["used"].as_u64(), json["targets"].to_string()), (Some(1), "[[-20.0,15.0],[0.0,15.0]]".to_owned()));
    assert_eq!(names(&root, 0), (vec!["Layout 2 · Battlefield".to_owned(), "Layout 1 · Battlefield".to_owned()], 2), "the newest at the top");
    let _ = std::fs::remove_dir_all(root);
}

/// The default name takes the lowest number no layout of that stage uses (as "Combo N"); other stages' names don't count.
fn layout_default_name_takes_the_lowest_free_number() {
    let scratch = dir("name");
    let root = scratch.join("root");
    for _ in 0..3 {
        save_new(&root, 0, "Battlefield", &[[0.0, 15.0]], 0, None).unwrap();
    }
    let two = all(&root).0.into_iter().find(|r| r.1.name == "Layout 2 · Battlefield").unwrap().0;
    library(&root).delete(&two).unwrap();
    save_new(&root, 2, "Big Battlefield", &[[0.0, 15.0]], 0, None).unwrap();
    save_new(&root, 0, "Battlefield", &[[0.0, 15.0]], 0, None).unwrap();
    assert_eq!(names(&root, 0).0[0], "Layout 2 · Battlefield", "2 was free again");
    assert_eq!(names(&root, 2).0, ["Layout 1 · Big Battlefield"], "Big Battlefield counts its own");
    let _ = std::fs::remove_dir_all(root);
}

/// The list: the five used last, newest first (save, load, rename, duplicate are each a use), then the rest by name.
fn layouts_hot_five_newest_first_then_by_name() {
    let scratch = dir("hot");
    let root = scratch.join("root");
    for _ in 0..7 {
        save_new(&root, 0, "Battlefield", &[[0.0, 15.0]], 0, None).unwrap();
    }
    let id = |name: &str| all(&root).0.into_iter().find(|r| r.1.name == name).unwrap().0;
    let n = |k: u32| format!("Layout {k} · Battlefield");
    assert_eq!(names(&root, 0), ([7, 6, 5, 4, 3, 1, 2].map(n).to_vec(), 5));
    use_file(&root, &id(&n(1)), None).unwrap();
    use_file(&root, &id(&n(2)), Some("Wide line")).unwrap();
    duplicate(&root, &id(&n(7)), "Battlefield").unwrap();
    assert_eq!(names(&root, 0).0, [n(2), "Wide line".into(), n(1), n(7), n(6), n(3), n(4), n(5)], "the copy took the free Layout 2");
    let _ = std::fs::remove_dir_all(root);
}

/// A sixth use pushes the oldest out of the five; its file stays, below the line, by name.
fn layouts_sixth_use_pushes_the_oldest_out_the_file_stays() {
    let scratch = dir("sixth");
    let root = scratch.join("root");
    for _ in 0..6 {
        save_new(&root, 0, "Battlefield", &[[0.0, 15.0]], 0, None).unwrap();
    }
    let (rows, hot) = names(&root, 0);
    assert_eq!((hot, rows.len(), rows[5].as_str()), (5, 6, "Layout 1 · Battlefield"), "Layout 1, the oldest, left the five");
    assert_eq!(all(&root).0.len(), 6, "and its file stays");
    let _ = std::fs::remove_dir_all(root);
}

/// Only this stage's layouts are listed (and reach the chords' five); a file that can't be read is skipped and counted, and
/// the old per-stage slot files (`targets/<stage>.json`, never shipped) are neither read nor written.
fn layouts_list_only_this_stage() {
    let scratch = dir("stage");
    let root = scratch.join("root");
    save_new(&root, 0, "Battlefield", &[[0.0, 15.0]], 0, None).unwrap();
    save_new(&root, 2, "Big Battlefield", &[[1.0, 15.0], [9.0, 15.0]], 0, None).unwrap();
    std::fs::create_dir_all(root.join("targets")).unwrap();
    std::fs::write(root.join("targets/0.json"), "{\"version\":1,\"stage\":0,\"slots\":[null,null,null,null,null]}").unwrap();
    std::fs::write(root.join(DIR).join("broken.json"), "{ not json").unwrap();
    let (every, skipped) = all(&root);
    assert_eq!((every.len(), skipped), (2, 1));
    assert_eq!(names(&root, 0).0, ["Layout 1 · Battlefield"]);
    let (rows, hot) = listed(&every, 2);
    let f = five(&rows, hot);
    assert_eq!((f[0].map(|h| (h.name.as_str().to_owned(), h.n)), f[1].is_none()), (Some(("Layout 1 · Big Battlefield".to_owned(), 2)), true));
    assert_eq!(f[0].unwrap().at[..2], [[1.0, 15.0], [9.0, 15.0]]);
    assert_eq!(std::fs::read_to_string(root.join("targets/0.json")).unwrap().len(), 58, "the old file is left alone");
    let _ = std::fs::remove_dir_all(root);
}

/// Rename keeps the file (its id) and moves it to the top; Duplicate makes a new file with the same targets; Delete removes the
/// file and the list closes up. A bad name or too many targets is refused before anything is written.
fn layout_rename_keeps_the_file_duplicate_makes_a_copy_delete_removes() {
    let scratch = dir("files");
    let root = scratch.join("root");
    let id = save_new(&root, 0, "Battlefield", &[[3.0, 4.0]], 0, None).unwrap();
    save_new(&root, 0, "Battlefield", &[[5.0, 6.0]], 0, None).unwrap();
    use_file(&root, &id, Some("  Ledge trap ")).unwrap();
    let after = all(&root).0;
    assert!(after.iter().any(|r| r.0 == id && r.1.name == "Ledge trap"), "renamed in its own file");
    assert_eq!((after.len(), names(&root, 0).0[0].as_str()), (2, "Ledge trap"));
    let copy = duplicate(&root, &id, "Battlefield").unwrap();
    let copied = library(&root).load(&copy).unwrap();
    assert_eq!((copied.name.as_str(), copied.targets.clone(), copy != id), ("Layout 1 · Battlefield", vec![[3.0, 4.0]], true));
    library(&root).delete(&id).unwrap();
    assert_eq!(names(&root, 0).0, ["Layout 1 · Battlefield", "Layout 2 · Battlefield"]);
    assert!(use_file(&root, &copy, Some("")).is_err() && use_file(&root, &copy, Some(&"x".repeat(49))).is_err());
    assert!(library(&root).save_new(&Layout { schema_version: 1, name: "Many".into(), stage: 0, used: 1,
        targets: vec![[0.0, 0.0]; 31], purple: vec![], start_save: None, precision: CoursePrecision::default(), paths: None }).is_err());
    assert_eq!(library(&root).load(&copy).unwrap().name, "Layout 1 · Battlefield", "a refused rename wrote nothing");
    let _ = std::fs::remove_dir_all(root);
}

/// "The same convention as before": the saved layouts and Recording's save states order through one table of use sequences
/// the same way (Recording's index and `ordered` against the layouts' use stamps and `listed`).
fn layouts_hot_order_is_recordings() {
    let ids = ["a-one", "b-two", "c-three", "d-four", "e-five", "f-six", "g-seven"];
    let cases: [&[usize]; 4] = [&[0, 1, 2], &[0, 1, 2, 3, 4, 5, 6], &[6, 5, 4, 3, 2, 1, 0, 3, 0], &[2, 2, 2, 4, 1, 6, 5, 0]];
    for uses in cases {
        let mut index = RecordingIndex::fresh();
        let mut layouts: Vec<(String, Layout)> = vec![];
        for (at, i) in uses.iter().enumerate() {
            index.note_use(Kind::Save, ids[*i], Use::Bound, at as u64 + 1).unwrap();
            let used = at as u64 + 1;
            match layouts.iter_mut().find(|l| l.0 == ids[*i]) {
                Some(l) => l.1.used = used,
                None => layouts.push((ids[*i].into(), Layout { schema_version: 1, name: ids[*i].into(), stage: 0, used,
                    targets: vec![[0.0, 0.0]], purple: vec![], start_save: None, precision: CoursePrecision::default(), paths: None })),
            }
        }
        let saves: Vec<SaveFile> = layouts.iter().map(|l| SaveFile { id: l.0.clone(), name: l.0.clone(), fighters: String::new() }).collect();
        let recording: Vec<String> = ordered(&saves, index.hot(Kind::Save), |f| &f.id, |f| &f.name).into_iter().map(|f| f.id.clone()).collect();
        let (rows, hot) = listed(&layouts, 0);
        assert_eq!(rows.into_iter().map(|r| r.0).collect::<Vec<_>>(), recording, "{uses:?}");
        assert_eq!(hot, index.hot(Kind::Save).len(), "{uses:?}");
    }
}

/// The list is drawn like the Recording lists: the hot five in the green outline, the hairline under the fifth when more
/// follow, the white cursor; scrolled past the five, neither shows. The footer names the layout under the cursor.
fn layouts_list_paints_the_outline_and_hairline() {
    let menu = Menu::new(Settings::factory(), Env::default());
    let rows = |n: usize| (0..n).map(|i| (format!("Layout {i}"), targets_label(i % 3 + 1))).collect::<Vec<_>>();
    let mut frame = Frame::new();
    hot_list_frame(&menu, "Saved layouts · Battlefield", "Layout 0 · 1 target\nA open   B back", &rows(7), 0, 5, &mut frame);
    assert_eq!((frame.outline[0], frame.hairline, frame.white_cursor, frame.focus, frame.row_count), (Some((0, 5)), Some(4), true, Some(0), 7));
    assert_eq!((frame.rows[1].label.string_lossy(), frame.rows[1].value.string_lossy()), ("Layout 1".to_owned(), "2 targets".to_owned()));
    assert_eq!((frame.help[0].string_lossy(), frame.help[1].string_lossy()), ("Layout 0 · 1 target".to_owned(), "A open   B back".to_owned()));
    assert!(frame.crumb.string_lossy().ends_with("Saved layouts · Battlefield"), "{}", frame.crumb.string_lossy());
    frame.reset();
    hot_list_frame(&menu, "Saved layouts", "", &rows(2), 1, 2, &mut frame);
    assert_eq!((frame.outline[0], frame.hairline, frame.focus), (Some((0, 2)), None, Some(1)), "two files: both hot, no line");
    frame.reset();
    hot_list_frame(&menu, "Saved layouts", "", &rows(30), 25, 5, &mut frame);
    assert_eq!((frame.outline[0], frame.hairline), (None, None), "scrolled past the five");
    frame.reset();
    hot_list_frame(&menu, "Saved layouts", "", &[], 0, 0, &mut frame);
    assert_eq!((frame.outline[0], frame.row_count, frame.focus), (None, 0, None));
}

/// The list's footer: the layout under the cursor and the keys; the files skipped, if any; with none saved, how to save one.
fn layouts_list_footer() {
    let layout = |name: &str, n: usize| (name.to_owned(), Layout { schema_version: 1, name: name.into(), stage: 0, used: 1,
        targets: vec![[0.0, 0.0]; n], purple: vec![], start_save: None, precision: CoursePrecision::default(), paths: None });
    let rows = [layout("Ledge trap", 1), layout("Layout 1 · Battlefield", 6)];
    assert_eq!(list_footer(&rows, 1, 0), "Layout 1 · Battlefield · 6 targets\nA open   B back");
    assert_eq!(list_footer(&rows, 0, 2), "Ledge trap · 1 target\nA open   B back   2 files skipped");
    assert_eq!(list_footer(&rows, 0, 1), "Ledge trap · 1 target\nA open   B back   1 file skipped", "one file, one noun");
    assert_eq!(list_footer(&[], 0, 0), "No saved layouts on this stage yet. ZL + Down saves one while placing\nA open   B back");
}

#[test]
fn purple_layout_schema_legacy_duplicate_and_bounds() {
    let scratch = dir("purple-reuse");
    let root = scratch.join("root");
    let red = save_new(&root, 10, "Battlefield", &[[0.0, 15.0]], 0, None).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join(DIR).join(format!("{red}.json"))).unwrap()).unwrap();
    assert_eq!(json["schema_version"], 1);
    assert!(json.get("purple").is_none());
    let legacy = r#"{"schema_version":1,"name":"Legacy","stage":10,"used":7,"targets":[[0.0,15.0]]}"#;
    let old: Layout = serde_json::from_str(legacy).unwrap();
    assert!(old.purple.is_empty());
    old.validate().unwrap();
    let mixed = save_new(&root, 10, "Battlefield", &[[0.0, 15.0], [20.0, 15.0]], 2, None).unwrap();
    let layout = library(&root).load(&mixed).unwrap();
    assert_eq!((layout.schema_version, layout.purple.as_slice()), (2, &[1][..]));
    assert_eq!(five(&[(mixed.clone(), layout)], 1)[0].unwrap().purple, 2);
    let copy = duplicate(&root, &mixed, "Battlefield").unwrap();
    assert_eq!(library(&root).load(&copy).unwrap().purple, [1]);
    let mut invalid = library(&root).load(&mixed).unwrap();
    invalid.purple = vec![2];
    assert!(invalid.validate().is_err());
    assert!(save_new(&root, 10, "Battlefield", &[[0.0, 0.0]; 31], 0, None).is_err());
}

#[test]
fn course_save_link_schema_and_duplicate() {
    let scratch = dir("course-save");
    let root = scratch.join("root");
    let save_id = "0000000000000001";
    assert!(crate::engine::library::id_ok(Kind::Save, save_id));
    let linked = save_new(&root, 10, "Battlefield", &[[0.0, 15.0]], 0, Some(save_id.into())).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join(DIR).join(format!("{linked}.json"))).unwrap()).unwrap();
    assert_eq!(json["schema_version"], 2);
    assert_eq!(json["start_save"], save_id);
    assert!(json.get("purple").is_none());
    let layout = library(&root).load(&linked).unwrap();
    assert_eq!(layout.start_save.as_deref(), Some(save_id));
    let copy = duplicate(&root, &linked, "Battlefield").unwrap();
    assert_eq!(library(&root).load(&copy).unwrap().start_save, layout.start_save);

    let plain = save_new(&root, 10, "Battlefield", &[[0.0, 15.0]], 0, None).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join(DIR).join(format!("{plain}.json"))).unwrap()).unwrap();
    assert_eq!(json["schema_version"], 1);
    assert!(json.get("start_save").is_none());
    let legacy = r#"{"schema_version":1,"name":"Legacy","stage":10,"used":7,"targets":[[0.0,15.0]]}"#;
    let old: Layout = serde_json::from_str(legacy).unwrap();
    assert_eq!(old.start_save, None);
    old.validate().unwrap();
}

fn numbered(number: u32, line: u64) -> CourseSelection {
    CourseSelection {
        key: crate::model::trace_hit::TraceKey { kind: -42, motion: 0x123456789a, slot: 0, part: 1, line, ordinal: 0 },
        number,
    }
}

fn numbered_phase(number: u32, line: u64, ordinal: u32) -> CourseSelection {
    let mut value = serde_json::to_value(numbered(number, line).key).unwrap();
    value["ordinal"] = ordinal.into();
    CourseSelection { number, key: serde_json::from_value(value).unwrap() }
}

#[test]
fn precision_course_keeps_distinct_phases_and_toggles_the_same_phase_after_frame_drift() {
    let line = 0x1234_5678;
    let first = numbered_phase(7, (3 << 48) | line, 1);
    let second = numbered_phase(9, (3 << 48) | line, 2);
    let drifted = numbered_phase(40, (9 << 48) | line, 1);
    let mut course = CoursePrecision::default();
    course.toggle(first);
    let first_signature = course.signature();
    let mut drifted_course = CoursePrecision::default();
    drifted_course.toggle(CourseSelection { number: first.number, ..drifted });
    assert_eq!(drifted_course.signature(), first_signature);
    course.toggle(second);
    assert_eq!(course.selections.len(), 2, "identical arguments can identify different phases");
    assert!(course.selections.iter().all(|entry| entry.key.line == line));
    course.toggle(drifted);
    assert_eq!(course.selections, [numbered_phase(9, line, 2)]);
}

#[test]
fn precision_file_keeps_legacy_signature_and_round_trips_phase_ordinals() {
    let old: CoursePrecision = serde_json::from_str(r#"{
        "selections":[{"key":{"kind":-42,"motion":78187493530,"slot":0,"part":1,"line":281475282130552},"number":7}],
        "options":{"flash":true,"counters":true,"random":true}
    }"#).unwrap();
    let legacy = old.selections[0].key;
    let mut options = DefaultHasher::new();
    (true, true, true).hash(&mut options); // The three fields hashed by the published build.
    let mut entry = DefaultHasher::new();
    (legacy.kind, legacy.motion, legacy.slot, legacy.part, legacy.line, 7_u32).hash(&mut entry);
    assert_eq!(old.signature(), options.finish().wrapping_add(entry.finish()));
    assert!(serde_json::to_value(&old).unwrap()["selections"][0]["key"].get("ordinal").is_none());

    let line = 0x1234_5678;
    let first = numbered_phase(7, line, 1);
    let second = numbered_phase(9, line, 2);
    let make_course = |selections| CoursePrecision { selections, options: old.options };
    assert_ne!(make_course(vec![first]).signature(),
        make_course(vec![CourseSelection { number: 7, ..second }]).signature());
    let course = make_course(vec![first, second]);
    let scratch = dir("precision-phase-ordinals");
    let id = save_new_with_precision(&scratch, 10, "Battlefield", &[[0.0, 15.0]], 0, None, &course).unwrap();
    let saved = library(&scratch).load(&id).unwrap();
    assert_eq!(saved.precision, course);
    let json = serde_json::to_value(&saved).unwrap();
    assert_eq!(json["precision"]["selections"][0]["key"]["ordinal"], 1);
    assert_eq!(json["precision"]["selections"][1]["key"]["ordinal"], 2);

    let mut drifted = json;
    drifted["precision"]["selections"][1]["key"]["line"] = ((5_u64 << 48) | line).into();
    let decoded: Layout = serde_json::from_value(drifted.clone()).unwrap();
    decoded.validate().unwrap();
    assert_eq!(decoded.precision, course);
    drifted["precision"]["selections"][1]["key"]["ordinal"] = 1.into();
    let duplicate: Layout = serde_json::from_value(drifted).unwrap();
    assert!(duplicate.validate().is_err(), "a saved phase cannot be selected twice under different write frames");
}

#[test]
fn selected_list_removes_only_the_named_entry_even_when_a_legacy_wildcard_matches() {
    let wildcard = numbered(7, 1);
    let first = numbered_phase(8, 1, 1);
    let second = numbered_phase(9, 1, 2);
    let mut course = CoursePrecision { selections: vec![wildcard, first, second], ..Default::default() };
    assert!(course.valid());
    course.remove_selected(first.key);
    course.remove_selected(first.key);
    assert_eq!(course.selections, [wildcard, second]);
}

#[test]
fn precision_course_toggle_can_remove_legacy_wildcard_and_stamped_selections() {
    let line = 0x1234_5678;
    let stamp = (3 << 48) | line;
    for old in [line, stamp] {
        let mut course = CoursePrecision { selections: vec![numbered(7, old)], ..Default::default() };
        course.toggle(numbered_phase(9, stamp, 2));
        assert!(course.selections.is_empty());
    }
    let mut course = CoursePrecision { selections: vec![numbered(7, stamp)], ..Default::default() };
    course.toggle(numbered_phase(9, (8 << 48) | line, 2));
    assert_eq!(course.selections, [numbered(7, stamp), numbered_phase(9, line, 2)]);
}

#[test]
fn precision_course_round_trips_through_save_use_rename_duplicate_and_hot_five() {
    let scratch = dir("precision-course");
    let root = scratch.join("root");
    let precision = CoursePrecision {
        selections: vec![numbered(0, 0x1234567890), numbered(7, 0x1001234567890)],
        options: CourseOptions { flash: true, counters: true, random: true, any_hit: false },
    };
    let id = save_new_with_precision(&root, 10, "Battlefield", &[[0.0, 15.0], [20.0, 15.0]], 2,
        Some("0000000000000001".into()), &precision).unwrap();
    let path = root.join(DIR).join(format!("{id}.json"));
    let bytes = std::fs::read(path).unwrap();
    assert!(bytes.len() <= Layout::LEGACY_FILE_BYTES as usize);
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(json["schema_version"], 3);
    assert_eq!(json["precision"]["selections"][1]["number"], 7);
    assert_eq!(json["precision"]["selections"][1]["key"]["line"], 0x1001234567890_u64);
    assert_eq!(json["precision"]["options"]["random"], true);
    assert!(json.get("trace").is_none());

    use_file(&root, &id, None).unwrap();
    use_file(&root, &id, Some("Thunder test")).unwrap();
    let copy = duplicate(&root, &id, "Battlefield").unwrap();
    let (rows, hot) = listed(&all(&root).0, 10);
    assert_eq!(rows[0].0, copy);
    assert_eq!(rows[1].1.name, "Thunder test");
    let mut bank = CourseRuleBank::new();
    let five = five_with_rules(&rows, hot, |layout| bank.intern_layout(layout));
    let first = five[0].unwrap();
    let second = five[1].unwrap();
    assert_eq!(first.rules, second.rules, "equal rules share one handle across files");
    assert_eq!(first.purple, 2);
    assert_eq!(bank.get(first.rules), Some(&precision));
    assert_eq!(rows[0].1.start_save.as_deref(), Some("0000000000000001"));
}

#[test]
fn precision_course_validation_preserves_legacy_any_and_file_byte_limit() {
    for version in [1, 2] {
        let old: Layout = serde_json::from_value(serde_json::json!({
            "schema_version": version, "name": "Legacy", "stage": 10, "targets": [[0.0, 15.0]]
        })).unwrap();
        old.validate().unwrap();
        assert_eq!(old.precision, CoursePrecision::default());
        let rules = five_with_rules(&[("legacy".into(), old)], 1, |layout| CourseRuleBank::new().intern_layout(layout));
        assert_eq!(rules[0].unwrap().rules, RuleHandle::ANY);
    }
    let scratch = dir("precision-invalid");
    let root = scratch.join("root");
    let id = save_new(&root, 10, "Battlefield", &[[0.0, 15.0]], 0, None).unwrap();
    let store = library(&root);
    let mut layout = store.load(&id).unwrap();
    layout.schema_version = 3;
    let first = numbered(0, 1);
    layout.precision.selections = vec![first, CourseSelection { number: 1, ..first }];
    assert!(store.overwrite(&id, &layout).is_err(), "a stable key can be selected just once");
    layout.precision.selections[1] = numbered(0, 2);
    assert!(store.overwrite(&id, &layout).is_err(), "numbers must distinguish every saved selection");
    layout.precision.selections = (0..100).map(|i| numbered(i, u64::from(i) + 1)).collect();
    assert!(serde_json::to_vec(&layout).unwrap().len() as u64 > Layout::LEGACY_FILE_BYTES);
    assert!(matches!(store.overwrite(&id, &layout), Err(StoreError::FileTooLarge { .. })));
    assert_eq!(store.load(&id).unwrap().precision, CoursePrecision::default());
}

#[test]
fn precision_course_toggle_keeps_saved_numbers_and_interned_rules_immutable() {
    let mut rules = CoursePrecision::default();
    let first = numbered(1, 10);
    let second = numbered(1, 20);
    let third = numbered(6, 30);
    rules.toggle(first);
    assert_eq!(rules.options, CourseOptions { flash: true, counters: true, random: false, any_hit: false });
    let mut bank = CourseRuleBank::new();
    let original = bank.intern(&rules);
    rules.toggle(second);
    rules.toggle(third);
    assert_eq!(rules.selections, [first, CourseSelection { number: 0, ..second }, third]);
    rules.toggle(numbered(99, 10));
    assert_eq!(rules.selections, [CourseSelection { number: 0, ..second }, third]);
    assert_eq!(bank.get(original).unwrap().selections, [first]);
    let before_reorder = rules.signature();
    rules.selections.reverse();
    assert_eq!(rules.signature(), before_reorder);
}

const STATIC_V1: &[u8] = include_bytes!("../../tests/fixtures/btt-path-layouts/v1-static.json");
const LINKED_V2: &[u8] = include_bytes!("../../tests/fixtures/btt-path-layouts/v2-linked.json");
const PRECISION_V3: &[u8] = include_bytes!("../../tests/fixtures/btt-path-layouts/v3-precision.json");
const MOVING_V4: &[u8] = include_bytes!("../../tests/fixtures/btt-path-layouts/v4-moving.json");

const PATH_ANCHORS: [[f32; 2]; 3] = [[0.0, 15.0], [20.0, 15.0], [-1.25, 6.5]];
const START_SAVE: &str = "0000000000000001";

fn fixture_precision() -> CoursePrecision {
    CoursePrecision {
        selections: vec![numbered(7, 0x1234_5678)],
        options: CourseOptions { flash: true, counters: true, random: true, any_hit: false },
    }
}

fn fixture_paths() -> Vec<SavedPath> {
    vec![
        SavedPath { slot: 0, via: vec![[0, 150], [-52, 150], [-90, 125]], speed: 512, back_and_forth: true },
        SavedPath { slot: 1, via: vec![[190, 150], [160, 180]], speed: 1024, back_and_forth: false },
        SavedPath { slot: 2, via: vec![[19, 65]], speed: 2048, back_and_forth: true },
    ]
}

#[test]
fn any_hit_layout_keeps_inactive_rules_through_save_and_load() {
    let mut value: serde_json::Value = serde_json::from_slice(MOVING_V4).unwrap();
    value["precision"]["options"].as_object_mut().unwrap().remove("random");
    value["precision"]["options"]["any"] = true.into();
    let mut layout: Layout = serde_json::from_value(value).unwrap();
    let root = dir("any-hit-with-choices");
    let store = library(&root);
    let id = store.save_new(&layout).unwrap();
    let saved = store.load(&id).unwrap();
    assert_eq!(saved.schema_version, 4);
    assert_eq!(saved.precision.selections, fixture_precision().selections);
    assert_eq!(serde_json::to_value(saved.precision.options).unwrap()["any"], true);
    let mut bank = CourseRuleBank::new();
    let off = bank.intern_layout(&saved).unwrap();
    assert!(!bank.geometry(off).unwrap().2, "ordinary scoring must not request trace hit identity");
    layout.precision.options = fixture_precision().options;
    let on = bank.intern_layout(&layout).unwrap();
    assert!(bank.geometry(on).unwrap().2);
    assert_eq!(bank.get(off).unwrap().selections, bank.get(on).unwrap().selections);
}

#[test]
fn layout_rejects_conflicting_hit_requirements() {
    let mut value: serde_json::Value = serde_json::from_slice(MOVING_V4).unwrap();
    value["precision"]["options"]["any"] = true.into();
    let layout: Layout = serde_json::from_value(value).unwrap();
    assert!(layout.precision.options.any_hit && layout.precision.options.random);
    assert!(matches!(layout.validated_bytes(), Err(StoreError::Parse(_))));
}

#[test]
fn any_hit_fits_a_previously_full_precision_record() {
    let mut layout: Layout = serde_json::from_slice(MOVING_V4).unwrap();
    let template = layout.precision.selections[0];
    layout.precision.selections = (0..45).map(|i| CourseSelection {
        key: TraceKey { line: if i < 42 { 1_000_000_000 + u64::from(i) } else { 10 + u64::from(i) }, ..template.key },
        number: i,
    }).collect();
    layout.validate().unwrap();
    let bytes = serde_json::to_vec(&layout.precision).unwrap().len();
    assert_eq!(bytes, 4087);
    layout.precision.options.random = false;
    layout.precision.options.any_hit = true;
    let encoded = layout.validated_bytes().unwrap();
    let loaded: Layout = serde_json::from_slice(&encoded).unwrap();
    assert_eq!(loaded, layout);
    assert!(serde_json::to_vec(&loaded.precision).unwrap().len() <= bytes);
}

#[test]
fn layout_static_writer_keeps_v1_to_v3_bytes() {
    let precision = fixture_precision();
    for (version, bytes, purple, binding, rules) in [
        (1, STATIC_V1, 0, None, &ANY_PRECISION),
        (2, LINKED_V2, 2, Some(START_SAVE), &ANY_PRECISION),
        (3, PRECISION_V3, 2, Some(START_SAVE), &precision),
    ] {
        let root = dir("static-legacy-bytes");
        let id = save_new_with_precision(&root, 10, "Battlefield", &PATH_ANCHORS, purple,
            binding.map(str::to_owned), rules).unwrap();
        let file = root.join(DIR).join(format!("{id}.json"));
        let layout = library(&root).load(&id).unwrap();
        assert_eq!(layout.schema_version, version);
        assert_eq!(layout.paths, None);
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
        assert_eq!(all(&root).1, 0);
        assert_eq!(std::fs::read(file).unwrap(), bytes, "a list refresh leaves the fixture bytes alone");
    }
}

#[test]
fn layout_v4_round_trips_rename_duplicate_and_recency_in_slot_order() {
    let root = dir("ordered-moving-layout");
    let mut paths = fixture_paths();
    paths.reverse();
    let rules = fixture_precision();
    let id = save_new_with_paths(&root, 10, "Battlefield", &PATH_ANCHORS, 2, Some(START_SAVE.into()), (rules.clone(), paths)).unwrap();
    let store = library(&root);
    let file = root.join(DIR).join(format!("{id}.json"));
    assert_eq!(std::fs::read(&file).unwrap(), MOVING_V4);
    let mut input: serde_json::Value = serde_json::from_slice(MOVING_V4).unwrap();
    input["paths"].as_array_mut().unwrap().reverse();
    std::fs::write(&file, serde_json::to_vec(&input).unwrap()).unwrap();
    let layout = store.load(&id).unwrap();
    assert_eq!(layout.paths.as_deref(), Some(fixture_paths().as_slice()));
    assert_eq!(layout.targets, PATH_ANCHORS);
    assert_eq!(layout.purple, [1]);
    assert_eq!(layout.start_save.as_deref(), Some(START_SAVE));
    assert_eq!(layout.precision, rules);
    assert_eq!(load_for_use(&root, &id, Some(10)).unwrap().1, LayoutUse::Updated);
    use_file(&root, &id, Some("Moving paths")).unwrap();
    let copy = duplicate(&root, &id, "Battlefield").unwrap();
    let copied = store.load(&copy).unwrap();
    assert_ne!(copy, id);
    assert_eq!(copied, Layout {
        name: "Layout 1 · Battlefield".into(),
        used: 4,
        ..layout
    });
    let (rows, hot) = listed(&all(&root).0, 10);
    assert_eq!(hot, 2);
    assert_eq!((rows[0].0.as_str(), rows[1].1.name.as_str()), (copy.as_str(), "Moving paths"));

    let mut noncanonical = store.load(&copy).unwrap();
    noncanonical.purple = vec![1, 0, 1];
    store.overwrite(&copy, &noncanonical).unwrap();
    let next = duplicate(&root, &copy, "Battlefield").unwrap();
    let canonical = store.load(&next).unwrap();
    assert_eq!(canonical.purple, [0, 1]);
    assert_eq!(canonical.paths, noncanonical.paths);
    assert_eq!(store.load(&copy).unwrap().purple, [1, 0, 1]);
}

#[test]
fn layout_v4_validates_paths_through_the_store() {
    use serde_json::{json, Value};

    let root = dir("reject-unsafe-paths");
    let store = library(&root);
    let folder = root.join(DIR);
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("course.json");
    let accepts = |input: &Value| {
        std::fs::write(&file, serde_json::to_vec(input).unwrap()).unwrap();
        store.load("course").is_ok()
    };
    let seed: Value = serde_json::from_slice(MOVING_V4).unwrap();
    for bytes in [STATIC_V1, LINKED_V2, PRECISION_V3] {
        let original: Value = serde_json::from_slice(bytes).unwrap();
        assert!(accepts(&original));
        for field in [Value::Null, json!([]), seed["paths"].clone()] {
            let mut legacy = original.clone();
            legacy["paths"] = field;
            assert!(!accepts(&legacy), "legacy schema must reject a present paths field");
        }
    }
    assert!(accepts(&seed));
    let mut missing = seed.clone();
    missing.as_object_mut().unwrap().remove("paths");
    assert!(!accepts(&missing));
    let mut wrong = seed.clone();
    for paths in [Value::Null, json!([])] {
        wrong["paths"] = paths;
        assert!(!accepts(&wrong));
    }
    for (field, value) in [
        ("slot", json!(1)),
        ("slot", json!(3)),
        ("slot", json!(256)),
        ("via", json!([])),
        ("via", json!([[0, 150], [0, 150]])),
        ("via", json!([[i32::MAX, 0]])),
        ("via", json!([[2_000_000_000_i64 + i64::from(i32::MAX), 0]])),
        ("via", json!(vec![[0, 151]; 24])),
        ("speed", json!(0)),
        ("speed", json!(1025)),
        ("speed", json!("1x")),
        ("speed", json!(1024.0)),
        ("back_and_forth", json!(1)),
    ] {
        let mut input = seed.clone();
        input["paths"][0][field] = value;
        assert!(!accepts(&input), "{field} accepted: {input}");
    }
    let mut wide = seed.clone();
    wide["targets"][0] = json!([1.0e30, 15.0]);
    assert!(!accepts(&wide));
    let mut static_wide: Value = serde_json::from_slice(STATIC_V1).unwrap();
    static_wide["targets"][0] = wide["targets"][0].clone();
    assert!(accepts(&static_wide), "legacy finite coordinates use their original domain");
    let mut many = seed;
    many["targets"] = json!(vec![[0.0, 15.0]; 7]);
    many["paths"] = json!((0..6).map(|slot| json!({
        "slot": slot, "via": vec![[0, 150]; 22].into_iter().chain([[1, 150]]).collect::<Vec<_>>(),
        "speed": 1024, "back_and_forth": true,
    })).collect::<Vec<_>>());
    assert!(accepts(&many), "six paths of 23 via points can include duplicate spans");
    let mut seventh = many["paths"][0].clone();
    seventh["slot"] = json!(6);
    many["paths"].as_array_mut().unwrap().push(seventh);
    assert!(!accepts(&many));
    let targets: Vec<[f32; 2]> = serde_json::from_value(many["targets"].take()).unwrap();
    let paths = serde_json::from_value(many["paths"].take()).unwrap();
    assert!(matches!(save_new_with_paths(&root, 10, "Battlefield", &targets, 0, None,
        (ANY_PRECISION.clone(), paths)), Err(StoreError::Parse(_))));

    let mut invalid_paths = fixture_paths();
    invalid_paths[0].speed = 1025;
    assert!(save_new_with_paths(&root, 10, "Battlefield", &PATH_ANCHORS, 0, None,
        (ANY_PRECISION.clone(), invalid_paths)).is_err());
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
}

#[test]
fn static_save_respects_an_occupied_layout_id_even_when_its_file_is_skipped() {
    let root = dir("occupied-moving-layout-id");
    let id = save_new(&root, 10, "Battlefield", &PATH_ANCHORS, 0, None).unwrap();
    let file = root.join(DIR).join(format!("{id}.json"));
    let mut future: serde_json::Value = serde_json::from_slice(MOVING_V4).unwrap();
    future["schema_version"] = 5.into();
    let original = serde_json::to_vec(&future).unwrap();
    std::fs::write(&file, &original).unwrap();
    assert_eq!(all(&root), (vec![], 1));

    let next = save_new(&root, 10, "Battlefield", &PATH_ANCHORS, 0, None).unwrap();
    assert_eq!(next, format!("{id}-2"));
    assert_eq!(std::fs::read(&file).unwrap(), original);
    let (listed, skipped) = all(&root);
    assert_eq!(skipped, 1);
    assert_eq!(listed[0].0, next);
    assert_eq!(listed[0].1.schema_version, 1);
}

#[test]
fn layout_checks_each_raw_limit_and_the_complete_v4_write() {
    let root = dir("moving-layout-sizes");
    let store = library(&root);
    let folder = root.join(DIR);
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("sized.json");
    for (original, max) in [(STATIC_V1, 4096), (LINKED_V2, 4096), (PRECISION_V3, 4096), (MOVING_V4, 12288)] {
        let mut padded = original.to_vec();
        padded.resize(max, b' ');
        std::fs::write(&file, &padded).unwrap();
        assert!(store.load("sized").is_ok());
        padded.push(b' ');
        std::fs::write(&file, &padded).unwrap();
        assert!(matches!(store.load("sized"), Err(StoreError::FileTooLarge { bytes, max: limit })
            if bytes == (max + 1) as u64 && limit == max as u64));
        assert_eq!(all(&root), (vec![], 1));
        assert_eq!(std::fs::read(&file).unwrap(), padded);
    }
    std::fs::write(&file, MOVING_V4).unwrap();
    let mut record = store.load("sized").unwrap();
    record.used = 9;
    let len = serde_json::to_vec(&record).unwrap().len();
    record.start_save.as_mut().unwrap().push_str(&"a".repeat(12288 - len));
    store.overwrite("sized", &record).unwrap();
    let original = std::fs::read(&file).unwrap();
    assert_eq!(original.len(), 12288);
    let longer_name = format!("{}!", record.name);
    assert_eq!(load_for_use(&root, "sized", Some(10)).unwrap(), (record, LayoutUse::OrderUnchanged));
    assert!(matches!(use_file(&root, "sized", Some(&longer_name)),
        Err(StoreError::FileTooLarge { bytes: 12290, max: 12288 })));
    assert_eq!(std::fs::read(&file).unwrap(), original);

    let mut precision = fixture_precision();
    precision.selections = (0..70).map(|i| numbered(i, u64::from(i) + 1)).collect();
    assert!(matches!(save_new_with_paths(&root, 10, "Battlefield", &PATH_ANCHORS, 0, None,
        (precision, fixture_paths())), Err(StoreError::FileTooLarge { max: 4096, .. })));
    assert_eq!(all(&root).0.len(), 1);
}

/// The cases of this module in one table.
#[test]
fn case_table() {
    crate::test_table::run(&[
        ("layout_save_makes_a_new_file_never_overwrites", layout_save_makes_a_new_file_never_overwrites as fn()),
        ("layout_default_name_takes_the_lowest_free_number", layout_default_name_takes_the_lowest_free_number as fn()),
        ("layouts_hot_five_newest_first_then_by_name", layouts_hot_five_newest_first_then_by_name as fn()),
        ("layouts_sixth_use_pushes_the_oldest_out_the_file_stays", layouts_sixth_use_pushes_the_oldest_out_the_file_stays as fn()),
        ("layouts_list_only_this_stage", layouts_list_only_this_stage as fn()),
        ("layout_rename_keeps_the_file_duplicate_makes_a_copy_delete_removes", layout_rename_keeps_the_file_duplicate_makes_a_copy_delete_removes as fn()),
        ("layouts_hot_order_is_recordings", layouts_hot_order_is_recordings as fn()),
        ("layouts_list_paints_the_outline_and_hairline", layouts_list_paints_the_outline_and_hairline as fn()),
        ("layouts_list_footer", layouts_list_footer as fn()),
    ]);
}
}
