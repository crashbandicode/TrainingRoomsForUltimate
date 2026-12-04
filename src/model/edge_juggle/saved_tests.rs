lib_unit_tests! {
use super::{saved::*, Drill, Kept, Setup, StartRefusal};
use crate::model::btt;
use crate::model::store::Record;
use crate::model::menu::{Env, Menu};
use crate::model::settings::Settings;
use std::sync::atomic::{AtomicU64, Ordering};

fn sample(game: Drill, name: &str, stage: i32, form: u32, used: u64) -> Saved {
    Saved {
        schema_version: 1, name: name.into(), game, stage, form,
        run: [[-80.0, 0.0], [80.0, 0.0]], used, cpu: [-100.0, 12.0], p1: [-60.0, 0.0],
        percent: 80, cpu_default: false, under: false, under_stage: false, jumps_used: false, ledge: [0; 4],
        facing: None, capture: None, frame: None,
    }
}

fn kept() -> Kept {
    Kept {
        run: [[-80.0, 0.0], [80.0, 0.0]],
        setup: Setup { cpu: [-100.0, 12.0], p1: [-60.0, 0.0], percent: 60 },
        unmoved: true, under: true,
    }
}

#[test]
fn a_saved_setup_round_trips_through_the_store() {
    let root = crate::test_scratch::Scratch::new("drill-save");
    let file = sample(Drill::GuardEdge, "Ledge", 3, 0, 0);
    let id = save_new(&root, file.clone()).unwrap();
    let loaded = library(&root).load(&id).unwrap();
    assert_eq!(loaded, Saved { used: 1, ..file });
    assert_eq!(all(&root).0.len(), 1);
    for bad in [
        Saved { schema_version: 2, ..loaded.clone() },
        Saved { name: "".into(), ..loaded.clone() },
        Saved { name: "x".repeat(49), ..loaded.clone() },
        Saved { name: "bad\nname".into(), ..loaded.clone() },
        Saved { stage: -1, ..loaded.clone() },
        Saved { form: 3, ..loaded.clone() },
        Saved { run: [[1.0, 0.0], [1.0, 0.0]], ..loaded.clone() },
        Saved { cpu: [f32::NAN, 0.0], ..loaded.clone() },
        Saved { percent: 301, ..loaded.clone() },
    ] {
        assert!(bad.validate().is_err(), "{bad:?}");
    }
    assert_eq!(loaded.detail(), "left ledge · CPU 80%");
    let right = Saved { cpu: [100.0, 0.0], under: true, ..loaded.clone() };
    assert_eq!(right.detail(), "right ledge · CPU 80% · under the stage");
    let juggle = Saved { game: Drill::Juggler, cpu: [0.0, 34.2], p1: [0.0, 0.0], ..loaded.clone() };
    assert_eq!(juggle.detail(), "height 34 · CPU 80%");
    assert_eq!(list_footer(&[(id, loaded)], 0, 2), "Ledge · left ledge · CPU 80%\nA open   B back   2 skipped");
    assert_eq!(list_footer(&[], 0, 0), "No saved set-ups on this stage yet: Save this set-up… saves one\nA open   B back");
}

#[test]
fn a_file_with_another_schema_version_is_skipped_not_rewritten() {
    let root = crate::test_scratch::Scratch::new("drill-future");
    let dir = root.join(DIR);
    std::fs::create_dir_all(&dir).unwrap();
    let mut future = sample(Drill::GuardEdge, "Future", 3, 0, 0);
    future.schema_version = 2;
    let bytes = serde_json::to_vec(&future).unwrap();
    std::fs::write(dir.join("future.json"), &bytes).unwrap();
    assert_eq!(all(&root), (vec![], 1));
    assert_eq!(std::fs::read(dir.join("future.json")).unwrap(), bytes);
}

#[test]
fn a_failed_card_write_leaves_the_rows_the_start_and_the_file_unchanged() {
    let root = crate::test_scratch::Scratch::new("drill-failed-load");
    let id = save_new(&root, sample(Drill::GuardEdge, "Checked", 3, 0, 0)).unwrap();
    let checked = library(&root).load(&id).unwrap();
    let path = root.join(DIR).join(format!("{id}.json"));
    let original = std::fs::read(&path).unwrap();
    let tmp = root.join(DIR).join(format!("{id}.json.tmp"));
    std::fs::create_dir(&tmp).unwrap();
    let game = Drill::GuardEdge.game();
    let mut menu = Menu::new(Settings::factory(), Env { running: Some(game), ..Env::default() });
    let initial = Rows { percent: 42, under_stage: true, jumps_used: true, ..Rows::default() };
    assert!(menu.load_drill(Drill::GuardEdge, &initial));
    assert_eq!(menu.take_outbox().start, Some(game));
    assert!(load_into(&root, &id, &checked, &mut menu).is_err());
    assert_eq!(menu.drill_rows(Drill::GuardEdge), initial);
    assert_eq!(menu.take_outbox().start, None);
    assert_eq!(std::fs::read(&path).unwrap(), original);
    std::fs::remove_dir(&tmp).unwrap();
    let (stamped, running) = load_into(&root, &id, &checked, &mut menu).unwrap();
    assert!(running);
    assert_eq!(stamped.used, 2);
    assert_eq!(library(&root).load(&id).unwrap(), stamped);
    assert_eq!(menu.drill_rows(Drill::GuardEdge), checked.rows());
    assert_eq!(menu.take_outbox().start, Some(game));
}

#[test]
fn an_unreadable_stage_clears_the_key_and_answers_a_pending_ask() {
    let word = AtomicU64::new(u64::MAX);
    let a = (3, 0);
    let b = (4, 1);
    let run = kept().run;
    assert_eq!(read_stage(&word, Some(a), None, || panic!("no ask")), None);
    assert_eq!(stage_of(word.load(Ordering::Acquire)), Some(a));
    assert_eq!(read_stage(&word, None, Some((a, run)), || panic!("no stage")), Some(Fit::Unread));
    assert_eq!(word.load(Ordering::Acquire), u64::MAX);
    assert_eq!(read_stage(&word, None, None, || panic!("no ask")), None);
    assert_eq!(stage_of(word.load(Ordering::Acquire)), None);
    assert_eq!(read_stage(&word, Some(b), None, || panic!("no ask")), None);
    assert_eq!(stage_of(word.load(Ordering::Acquire)), Some(b));
    assert_eq!(read_stage(&word, Some(a), Some((a, run)), || Ok(run)), Some(Fit::Loads));
    assert_eq!(read_stage(&word, Some(b), Some((a, run)), || Ok(run)), Some(Fit::OtherFloor));
}

#[test]
fn a_file_the_menu_rows_cannot_hold_is_skipped() {
    let root = crate::test_scratch::Scratch::new("drill-invalid-options");
    let dir = root.join(DIR);
    std::fs::create_dir_all(&dir).unwrap();
    let trap = Saved { ledge: [6, 0, 0, 0], ..sample(Drill::LedgeTrap, "Trap", 3, 0, 1) };
    let edge = Saved { under: true, under_stage: false, ..sample(Drill::GuardEdge, "Edge", 3, 0, 2) };
    let trap_bytes = serde_json::to_vec(&trap).unwrap();
    let edge_bytes = serde_json::to_vec(&edge).unwrap();
    std::fs::write(dir.join("trap.json"), &trap_bytes).unwrap();
    std::fs::write(dir.join("edge.json"), &edge_bytes).unwrap();
    assert_eq!(all(&root), (vec![], 2));
    assert!(library(&root).load("trap").is_err());
    assert!(library(&root).load("edge").is_err());
    assert_eq!(std::fs::read(dir.join("trap.json")).unwrap(), trap_bytes);
    assert_eq!(std::fs::read(dir.join("edge.json")).unwrap(), edge_bytes);
    std::fs::write(dir.join("trap.json"), serde_json::to_vec(&Saved { ledge: [5, 0, 0, 0], ..trap }).unwrap()).unwrap();
    std::fs::write(dir.join("edge.json"), serde_json::to_vec(&Saved { under_stage: true, ..edge }).unwrap()).unwrap();
    let (listed, skipped) = all(&root);
    assert_eq!(skipped, 0);
    assert_eq!(listed.len(), 2);
}

#[test]
fn a_setup_loads_only_on_its_own_stage_and_floor_run() {
    let key = (3, 0);
    let run = kept().run;
    let mut next = run;
    next[0][0] = f32::from_bits(next[0][0].to_bits() + 1);
    for (now, found, expected) in [
        (key, Ok(run), Fit::Loads),
        ((4, 0), Ok(run), Fit::OtherFloor),
        ((3, 1), Ok(run), Fit::OtherFloor),
        (key, Ok(next), Fit::OtherFloor),
        (key, Err(StartRefusal::Unread), Fit::Unread),
        (key, Err(StartRefusal::NoFloor), Fit::OtherFloor),
    ] {
        assert_eq!(fit(now, key, run, found), expected);
    }
}

#[test]
fn a_loaded_setup_names_its_own_floor_and_a_wizard_one_does_not() {
    let old = kept();
    assert_eq!(own_start(Some(((3, 0), old)), true, (3, 0)), Some(old));
    assert_eq!(own_start(Some(((3, 0), old)), false, (3, 0)), None);
    assert_eq!(own_start(Some(((3, 0), old)), true, (3, 1)), None);
    assert_eq!(own_start(None, true, (3, 0)), None);
}

#[test]
fn the_list_is_this_games_files_on_this_stage_hot_five_first() {
    let mut files: Vec<_> = (1..=7).map(|n| {
        let id = format!("{n}");
        (id.clone(), sample(Drill::GuardEdge, &id, 3, 0, n))
    }).collect();
    files.push(("other-game".into(), sample(Drill::Juggler, "other", 3, 0, 99)));
    files.push(("other-stage".into(), sample(Drill::GuardEdge, "other", 4, 0, 99)));
    files.push(("other-form".into(), sample(Drill::GuardEdge, "other", 3, 1, 99)));
    let (list, hot) = listed(&files, Drill::GuardEdge, (3, 0));
    assert_eq!(hot, 5);
    assert_eq!(list.iter().map(|r| r.0.as_str()).collect::<Vec<_>>(), ["7", "6", "5", "4", "3", "1", "2"]);
}

#[test]
fn saved_setups_order_as_saved_layouts_do() {
    for case in [
        vec![("z", 1), ("a", 2), ("m", 3)],
        vec![("z", 1), ("a", 2), ("m", 3), ("b", 4), ("r", 5), ("c", 6), ("d", 7)],
        vec![("z", 5), ("a", 5), ("m", 1), ("b", 8), ("r", 3), ("c", 6), ("d", 2)],
    ] {
        let drills: Vec<_> = case.iter().map(|&(name, used)| (name.into(), sample(Drill::Juggler, name, 0, 0, used))).collect();
        let layouts: Vec<_> = case.iter().map(|&(name, used)| (name.into(), btt::Layout {
            schema_version: 1, name: name.into(), stage: 0, used, targets: vec![[0.0, 0.0]], purple: vec![], start_save: None,
            precision: btt::CoursePrecision::default(), paths: None,
        })).collect();
        let (drills, n) = listed(&drills, Drill::Juggler, (0, 0));
        let (layouts, m) = btt::listed(&layouts, 0);
        assert_eq!(n, m);
        assert_eq!(drills.into_iter().map(|r| r.0).collect::<Vec<_>>(), layouts.into_iter().map(|r| r.0).collect::<Vec<_>>());
    }
}

#[test]
fn a_setup_carries_the_starts_percent_and_start_options() {
    let rows = Rows { percent: 80, under_stage: false, jumps_used: true, ledge: [1, 0, 1, 0] };
    for game in [Drill::GuardEdge, Drill::Juggler, Drill::LedgeTrap] {
        let saved = Saved::of("Named".into(), game, (3, 0), kept(), rows);
        let percent = if game == Drill::Juggler { 60 } else { 80 };
        assert_eq!(saved.kept(), Kept { setup: Setup { percent, ..kept().setup }, ..kept() });
        let expected = match game {
            Drill::GuardEdge => Rows { percent, under_stage: true, jumps_used: true, ledge: [0; 4] },
            Drill::Juggler => Rows { percent, ..Rows::default() },
            Drill::LedgeTrap => Rows { percent, ledge: rows.ledge, ..Rows::default() },
        };
        assert_eq!(saved.rows(), expected);
    }
    let file = sample(Drill::GuardEdge, "Extra", 3, 0, 0);
    let mut json = serde_json::to_value(&file).unwrap();
    assert_eq!(json["game"], "guard_edge");
    let mut keys: Vec<_> = json.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["cpu", "cpu_default", "form", "game", "jumps_used", "ledge", "name", "p1", "percent",
        "run", "schema_version", "stage", "under", "under_stage", "used"]);
    json["future_facing"] = serde_json::json!([1.0, -1.0]);
    json["source"] = serde_json::json!({"capture": "take", "frame": 123});
    assert_eq!(serde_json::from_value::<Saved>(json.clone()).unwrap(), file);
    let object = json.as_object_mut().unwrap();
    object.remove("under_stage");
    object.remove("jumps_used");
    object.remove("ledge");
    assert_eq!(serde_json::from_value::<Saved>(json).unwrap(), file);
}

#[test]
fn a_use_a_rename_and_a_copy_each_become_the_newest() {
    let root = crate::test_scratch::Scratch::new("drill-use");
    let a = save_new(&root, sample(Drill::GuardEdge, "Set-up 1 · Stage", 3, 0, 0)).unwrap();
    let b = save_new(&root, sample(Drill::GuardEdge, "Set-up 2 · Stage", 3, 0, 0)).unwrap();
    let first = |root: &std::path::Path| listed(&all(root).0, Drill::GuardEdge, (3, 0)).0[0].0.clone();
    assert_eq!(first(&root), b);
    use_file(&root, &a, None).unwrap();
    assert_eq!(first(&root), a);
    use_file(&root, &b, Some("Renamed")).unwrap();
    assert_eq!(first(&root), b);
    let copy = duplicate(&root, &a, "Stage").unwrap();
    assert_eq!(first(&root), copy);
    assert_ne!(a, copy);
    assert_eq!(library(&root).load(&copy).unwrap().name, "Set-up 2 · Stage");
}

#[test]
fn default_names_take_the_lowest_free_number_per_game_and_stage() {
    let files = vec![
        ("1".into(), sample(Drill::GuardEdge, "Set-up 1 · Stage", 3, 0, 0)),
        ("3".into(), sample(Drill::GuardEdge, "Set-up 3 · Stage", 3, 0, 0)),
        ("other-game".into(), sample(Drill::Juggler, "Set-up 2 · Stage", 3, 0, 0)),
        ("other-stage".into(), sample(Drill::GuardEdge, "Set-up 2 · Stage", 4, 0, 0)),
        ("other-form".into(), sample(Drill::GuardEdge, "Set-up 2 · Stage", 3, 1, 0)),
    ];
    assert_eq!(default_name(&files, Drill::GuardEdge, (3, 0), "Stage"), "Set-up 2 · Stage");
}

#[test]
fn a_frame_makes_a_setup_only_for_the_games_it_fits() {
    use super::offstage_tests::{training, Gone, TRAINING_BLAST, TRAINING_CAMERA};
    use crate::model::edge_juggle::trap::HANG_OUT;
    use crate::model::stage_geometry::Copied;
    let lines = training();
    let you = [-250.0, 0.024];
    let run = [[-330.0, 0.014], [-170.0, 0.014]];
    let expected = |cpu, under| Ok(Kept {
        run, setup: Setup { p1: [-250.0, 0.014], cpu, percent: 0 }, unmoved: false, under,
    });
    let near_ledge = [-330.0 - 2.0 * HANG_OUT + 0.01, 0.014];
    let far_ledge = [-330.0 - 2.0 * HANG_OUT - 0.01, 0.014];
    for (drill, other, answer) in [
        (Drill::GuardEdge, [-375.0, -50.0], expected([-375.0, -50.0], false)),
        (Drill::GuardEdge, [-250.0, -80.0], expected([-250.0, -80.0], true)),
        (Drill::GuardEdge, [-250.0, 60.0], Err(FrameRefusal::NotOffStage)),
        (Drill::Juggler, [-250.0, 60.0], expected([-250.0, 60.0], false)),
        (Drill::Juggler, [-375.0, -50.0], Err(FrameRefusal::NotAboveStage)),
        (Drill::Juggler, [-250.0, -80.0], Err(FrameRefusal::NotAboveStage)),
        (Drill::LedgeTrap, near_ledge, expected([-330.0 - HANG_OUT, 0.014], false)),
        (Drill::LedgeTrap, far_ledge, Err(FrameRefusal::NotAtLedge)),
    ] {
        assert_eq!(frame_fit(&mut Copied(&lines), drill, TRAINING_BLAST, TRAINING_CAMERA, you, other), answer, "{drill:?} {other:?}");
    }
    for drill in [Drill::GuardEdge, Drill::Juggler, Drill::LedgeTrap] {
        assert_eq!(frame_fit(&mut Copied(&lines), drill, TRAINING_BLAST, TRAINING_CAMERA,
            [-375.0, 20.0], [-250.0, 60.0]), Err(FrameRefusal::NoFloor), "{drill:?}");
        assert_eq!(frame_fit(&mut Gone, drill, TRAINING_BLAST, TRAINING_CAMERA, you, you),
            Err(FrameRefusal::Unread), "{drill:?}");
    }
    for drill in [Drill::GuardEdge, Drill::LedgeTrap] {
        assert_eq!(frame_fit(&mut Copied(&lines), drill, TRAINING_BLAST, TRAINING_CAMERA,
            [-520.0, 47.4], [-510.0, 90.0]), Err(FrameRefusal::NoLedge), "{drill:?}");
    }
}

#[test]
fn a_ledge_trap_replay_keeps_the_platform_under_the_player() {
    use super::offstage_tests::{training, TRAINING_BLAST, TRAINING_CAMERA};
    use crate::model::stage_geometry::Copied;
    let lines = training();
    let ledge = [-330.0, 0.014];
    for (player_y, floor_y) in [(47.189, 47.189), (20.0, 0.014)] {
        let kept = frame_fit(&mut Copied(&lines), Drill::LedgeTrap, TRAINING_BLAST, TRAINING_CAMERA,
            [-250.0, player_y], ledge).unwrap();
        assert_eq!(kept.setup.p1, [-250.0, floor_y]);
        assert_eq!(kept.run[0], ledge, "the platform does not replace the island's ledge");
    }
}

#[test]
fn a_frame_setup_is_one_the_wizard_would_accept() {
    use super::{start_stage, StartOptions, Wizard};
    use super::offstage_tests::{training, TRAINING_BLAST, TRAINING_CAMERA};
    use crate::model::stage_geometry::{classify, Copied};
    let lines = training();
    let you = [-250.0, 0.024];
    for drill in [Drill::GuardEdge, Drill::Juggler] {
        let (stage, player) = start_stage(&mut Copied(&lines), drill, TRAINING_BLAST, TRAINING_CAMERA, you).unwrap();
        let wizard = Wizard::new(drill, stage, player, 0, (308, 0), None).unwrap();
        for other in [[-375.0, -50.0], [-250.0, -80.0], [-250.0, 60.0], [-250.0, -10.0]] {
            let place = classify(&mut Copied(&lines), TRAINING_BLAST, other).unwrap();
            let in_cursor = match drill {
                Drill::GuardEdge => stage.edge_cursor(other) == Some(other),
                Drill::Juggler => stage.camera_point(other) == Some(other),
                Drill::LedgeTrap => unreachable!(),
            };
            let accepts = in_cursor && wizard.takes(place, StartOptions { under: true, jumps_used: false });
            assert_eq!(frame_fit(&mut Copied(&lines), drill, TRAINING_BLAST, TRAINING_CAMERA, you, other).is_ok(),
                accepts, "{drill:?} {other:?} {place:?}");
        }
    }
}

#[test]
fn a_frame_setup_takes_its_percent_from_the_games_row_and_juggler_sixty() {
    use crate::model::settings::Snapshot;
    let mut snapshot = Snapshot::factory();
    let mut edge = vec![0; 301];
    edge[80] = 1;
    let mut trap = vec![0; 301];
    trap[120] = 1;
    snapshot.set("edge_cpu_percent", &edge).unwrap();
    snapshot.set("trap_cpu_percent", &trap).unwrap();
    snapshot.set("trap_options", &[1, 2, 3, 4]).unwrap();
    let guard_rows = Rows::read(&snapshot, Drill::GuardEdge);
    let trap_rows = Rows::read(&snapshot, Drill::LedgeTrap);
    assert_eq!(guard_rows.percent, 80);
    assert_eq!((trap_rows.percent, trap_rows.ledge), (120, [1, 2, 3, 4]));
    for (drill, rows, percent) in [
        (Drill::GuardEdge, guard_rows, 80), (Drill::Juggler, Rows::read(&snapshot, Drill::Juggler), 60),
        (Drill::LedgeTrap, trap_rows, 120),
    ] {
        let file = Saved::from_frame("Frame".into(), drill, (3, 0), kept(), rows,
            FrameSource { facing: [1.0, -1.0], capture: "capture", frame: 7 });
        assert_eq!(file.percent, percent, "{drill:?}");
        assert_eq!(file.kept().setup.percent, percent);
    }
}

#[test]
fn a_frame_setup_keeps_both_facings_the_capture_and_the_frame() {
    let root = crate::test_scratch::Scratch::new("frame-setup");
    let mut start = kept();
    start.under = false;
    let saved = Saved::from_frame("Frame".into(), Drill::GuardEdge, (3, 0), start,
        Rows { percent: 80, ..Rows::default() }, FrameSource { facing: [-1.0, 1.0], capture: "clip-42", frame: 17 });
    let json = serde_json::to_value(&saved).unwrap();
    assert_eq!(json["facing"], serde_json::json!([-1.0, 1.0]));
    assert_eq!(json["capture"], "clip-42");
    assert_eq!(json["frame"], 17);
    assert!(saved.detail().ends_with(" · from a replay"));
    let id = save_new(&root, saved).unwrap();
    use_file(&root, &id, None).unwrap();
    let checked = library(&root).load(&id).unwrap();
    let mut menu = Menu::new(Settings::factory(), Env::default());
    let (loaded, _) = load_into(&root, &id, &checked, &mut menu).unwrap();
    assert_eq!((loaded.facing, loaded.capture.as_deref(), loaded.frame), (Some([-1.0, 1.0]), Some("clip-42"), Some(17)));
    let old = sample(Drill::GuardEdge, "Old", 3, 0, 0);
    let old_json = serde_json::to_value(&old).unwrap();
    assert!(old_json.get("facing").is_none() && old_json.get("capture").is_none() && old_json.get("frame").is_none());
    assert_eq!(serde_json::from_value::<Saved>(old_json).unwrap(), old);
    for bad in [[0.0, 1.0], [1.0, f32::NAN], [f32::INFINITY, -1.0]] {
        assert!(Saved { facing: Some(bad), ..loaded.clone() }.validate().is_err(), "{bad:?}");
    }
    for capture in ["a".repeat(201), "line\nbreak".into()] {
        assert!(Saved { capture: Some(capture), ..loaded.clone() }.validate().is_err());
    }
    let longest = format!("saved:{}", "61".repeat(96));
    let mut path = crate::model::storage::FixedPath::<{ crate::model::capture_id::MAX_CAPTURE_BROWSER_ID_BYTES }>::new();
    path.prepend_fitting(&longest);
    assert_eq!(longest.len(), crate::model::capture_id::MAX_CAPTURE_BROWSER_ID_BYTES);
    assert_eq!(path.as_str(), longest);
    assert!(Saved { capture: Some(longest.clone()), ..loaded.clone() }.validate().is_ok());
    assert!(Saved { capture: Some(format!("{longest}61")), ..loaded.clone() }.validate().is_err());
    let dir = root.join(DIR);
    let invalid = Saved { facing: Some([0.0, 1.0]), ..loaded };
    std::fs::write(dir.join("invalid.json"), serde_json::to_vec(&invalid).unwrap()).unwrap();
    assert_eq!(all(&root).1, 1);
}

#[test]
fn frame_names_take_the_lowest_free_replay_number() {
    let files = vec![
        ("one".into(), sample(Drill::GuardEdge, "Replay 42 · Stage", 3, 0, 0)),
        ("three".into(), sample(Drill::GuardEdge, "Replay 42 (3) · Stage", 3, 0, 0)),
        ("other-game".into(), sample(Drill::Juggler, "Replay 42 (2) · Stage", 3, 0, 0)),
        ("other-stage".into(), sample(Drill::GuardEdge, "Replay 42 (2) · Stage", 4, 0, 0)),
    ];
    assert_eq!(frame_name(&[], Drill::GuardEdge, (3, 0), 42, "Stage"), "Replay 42 · Stage");
    assert_eq!(frame_name(&files, Drill::GuardEdge, (3, 0), 42, "Stage"), "Replay 42 (2) · Stage");
    assert_eq!(frame_name(&files, Drill::GuardEdge, (3, 0), 43, "Stage"), "Replay 43 · Stage");
}

#[test]
fn each_refusal_has_its_approved_text() {
    for (reason, expected) in [
        (FrameRefusal::NotOffStage, "The other fighter isn't off stage here"),
        (FrameRefusal::NotAboveStage, "The other fighter isn't above the stage here"),
        (FrameRefusal::NotAtLedge, "The other fighter isn't at a ledge here"),
        (FrameRefusal::NoFloor, "You aren't above a floor here"),
        (FrameRefusal::NoLedge, "This floor has no ledge to guard"),
        (FrameRefusal::Unread, "The stage could not be read"),
    ] {
        assert_eq!(reason.text(), expected);
        assert_eq!(frame_footer(&Err(reason), Drill::GuardEdge, 80), expected);
    }
    let mut start = kept();
    start.under = false;
    assert_eq!(frame_footer(&Ok(start), Drill::GuardEdge, 80), "CPU at the other fighter's point · CPU 80%");
    assert_eq!(frame_footer(&Ok(start), Drill::Juggler, 60), "CPU at the other fighter's point · CPU 60%");
    assert_eq!(frame_footer(&Ok(start), Drill::LedgeTrap, 120), "CPU on the left ledge · CPU 120%");
}

#[test]
fn a_loaded_facing_overrides_the_default_and_ledge_trap_cpu_still_faces_the_stage() {
    use super::placed_facing;
    for drill in [Drill::GuardEdge, Drill::Juggler] {
        assert_eq!(placed_facing(drill, None, 1.0, -1.0, 1.0), [1.0, -1.0]);
        assert_eq!(placed_facing(drill, Some([-1.0, 1.0]), 1.0, -1.0, -1.0), [-1.0, 1.0]);
    }
    assert_eq!(placed_facing(Drill::LedgeTrap, None, 1.0, -1.0, 1.0), [1.0, 1.0]);
    assert_eq!(placed_facing(Drill::LedgeTrap, Some([-1.0, -1.0]), 1.0, 1.0, 1.0), [-1.0, 1.0]);
}

#[test]
fn the_saved_setups_runtime_reads_no_scene_of_its_own() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/runtime");
    let game = std::fs::read_to_string(root.join("features/edge_juggle/saved.rs")).unwrap_or_default();
    let ui = std::fs::read_to_string(root.join("ui/drill_saved.rs")).unwrap_or_default();
    for text in [&game, &ui] {
        for needle in ["Scene::", "is_training", "Lobby"] {
            assert!(!text.contains(needle), "scene-specific read: {needle}");
        }
    }
    assert!(game.contains("practice_scene()"));
    assert!(ui.contains("DrillSetups"));
}
}
