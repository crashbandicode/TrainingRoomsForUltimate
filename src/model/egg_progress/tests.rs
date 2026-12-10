use super::*;
use super::adaptive::*;
use super::history::*;
use crate::model::hitbox_choice::CourseSelection;

fn key(ordinal: u32, stamp: u64) -> TraceKey {
    TraceKey { kind: -7, motion: 0x1234, part: 0, slot: 2, line: stamp << 48 | 71, ordinal }
}

#[test]
fn trace_identity_survives_recapture_and_rename() {
    let named = |number, key| CourseSelection { key, number };
    let choices = [named(2, key(0, 0)), named(12, key(2, 0)), named(9, key(0, 4))];
    let matched = |list: &[CourseSelection], live| list[matched_choice(list, live).unwrap()].key;
    assert_eq!(matched(&choices, key(2, 4)), key(2, 0));
    assert_eq!(matched(&[choices[2], choices[0], named(99, key(2, 0))], key(2, 5)), key(2, 0));
    assert_eq!(matched(&choices, key(3, 4)), key(0, 4));
    assert_eq!(matched(&choices, key(3, 7)), key(0, 0));
    assert_ne!(Hitbox::trace(key(3, 5)), Hitbox::trace(key(2, 5)));
    assert_eq!(attribution(Rule::Selected, 2, None, None), HitIndex::Unassigned);
    assert_eq!(attribution(Rule::Selected, 1, None, None), HitIndex::Choice(0));
    assert_eq!(attribution(Rule::Quiz, 2, Some(1), None), HitIndex::Choice(1));
}

#[test]
fn latency_ends_at_contact_or_expiry() {
    let broken = Sample { frames: 37, wrong: 3, expired: false };
    assert_eq!(broken.value(View::Speed, false), Some(37.0));
    assert_eq!(broken.value(View::Accuracy, true), Some(0.25));
    let expired = Sample { frames: 120, expired: true, wrong: 0 };
    assert_eq!(expired.value(View::Speed, true), Some(120.0));
    assert_eq!(expired.value(View::Accuracy, true), None);
    assert_eq!(Sample { wrong: 1, ..expired }.value(View::Accuracy, true), Some(0.0));
    assert_eq!(broken.value(View::Accuracy, false), None);
}

#[test]
fn completion_survives_same_pass_respawn_and_reset_starts_fresh() {
    use crate::model::eggs as e;
    let mut run = e::Run::IDLE;
    run.start([e::FREE, e::ANY, e::NORMAL, e::DISC, e::WHOLE], 19);
    run.track_progress(true);
    run.configure(0, 1);
    let view = e::View([14.0; 2], [0.0; 2], [-70., 70.], Some([-50., 70.]));
    run.see(true, || Some(view));
    run.step(true, 0.0, &[], false, 6);
    let first = run.target_id();
    let [x, y] = run.egg_at().unwrap();
    let contact = e::Hit([x,y,0.], [x,y,0.], 4.0, 5.0);
    run.step(true, 0., &[contact], false, 6);
    assert_ne!(run.target_id(), first);
    run.observation_gap(first);
    let row = run.take_completed().unwrap();
    assert!(row.incomplete);
    assert_eq!((row.serial, row.frames, row.expired), (first, 1, false));
    assert!(run.take_completed().is_none());
    for _ in 1..60 { run.step(true, 0., &[], false, 6); }
    let row = run.take_completed().unwrap();
    assert_eq!((row.serial, row.frames, row.expired), (first + 1, 60, true));
    assert!(!row.incomplete);
    run.reset(8);
    run.see(true, || Some(view));
    for _ in 0..60 { run.step(true, 0., &[], false, 6); }
    let restarted = run.take_completed().unwrap();
    assert_eq!((restarted.serial, restarted.frames, restarted.expired), (1, 60, true));
}

#[test]
fn selected_attribution_follows_the_deepest_valid_contact() {
    use crate::model::{btt_precision::{Attempt, ContactTarget, ScoringFrame, Verdict}, eggs, trace_hit::TraceHit};
    let mut attempt = Attempt::new(4);
    attempt.start(0, false, 1, 0, |_| unreachable!());
    attempt.ensure_target(0, 7, || None);
    let choices: Vec<_> = [2, 1].map(|n| CourseSelection { number: n, key: key(n, 0) }).into();
    let course = CoursePrecision { selections: choices, options: Default::default() };
    let mut frame = ScoringFrame::new(4);
    for (tick, contacts) in [(1, &[(3, 0.0)][..]), (2, &[(1, 3.9), (2, 0.0), (1, 2.0)][..])] {
        frame.begin();
        for &(ordinal, x) in contacts {
            let hit = TraceHit { key: key(ordinal, 5), object: 10 + ordinal, execution: 1, motion_frame: tick as f32,
                pill: eggs::Hit([x, 0., 0.], [x, 0., 0.], 1.0, 5.0), rehit: 0, stopped: false };
            frame.candidate(&attempt, &course, hit, (eggs::ANY, false), [(0, ContactTarget::Disc([0., 0.]))], |_, _, _| {});
        }
        frame.observe(&mut attempt, tick, tick, true);
        let (winner, verdict) = frame.resolve(&mut attempt, 0);
        if tick == 1 { assert_eq!((verdict, frame.egg_choice()), (Verdict::Wrong, None)); }
        else { assert_eq!((winner.map(|w| w.0), frame.egg_choice()), (Some(12), Some(0))); }
    }
    assert_eq!(attempt.egg_wrong(7), Some(1));
    attempt.ensure_target(0, 8, || None);
    assert_eq!((attempt.egg_wrong(7), attempt.egg_wrong(8)), (None, Some(0)));
}

#[test]
fn row_limit_saves_the_prefix_and_reports_truncation_once() {
    let mut rows = Batch::prepare().unwrap();
    let entry = TargetRow::new(4, HitIndex::Any, Sample { frames: 123, wrong: 1, expired: false });
    let storage = rows.rows.as_ptr();
    for _ in 0..MAX_TARGETS { assert!(!rows.record(entry)); }
    assert!(!rows.truncated);
    assert!(rows.record(entry));
    assert!(!rows.record(entry));
    assert_eq!((rows.rows.len(), rows.rows.as_ptr()), (MAX_TARGETS, storage));
    assert!(rows.truncated);
    assert_eq!(std::mem::size_of::<TargetRow>(), 16);
}

#[test]
fn cell_is_the_fitted_start_of_the_flight() {
    use crate::model::egg_zone::Side;
    let bounds = [[-30., 5.], [30., 35.]];
    for (i, y) in [5., 16., 35.].into_iter().enumerate() {
        for (j, x) in [-30., -10., 30.].into_iter().enumerate() {
            assert_eq!(cell_of(bounds, [x, y], None), Some((i * 3 + j) as u8));
        }
    }
    assert_eq!(cell_of(bounds, [-50., -20.], Some(Side::Left)), Some(9));
    assert_eq!(cell_of(bounds, [50., -20.], Some(Side::Right)), Some(10));
}

#[test]
fn csv_round_trips_labels_and_empty_accuracy() {
    use std::io::BufReader;
    let series = Series { fighter: 6, rule: Rule::Quiz, hitbox: Hitbox::trace(key(0, 0xffff)) };
    let row = CsvRow { session: 1, target: 1, date: Some(1796835600), series, number: Some(23), cell: 10,
        sample: Sample { frames: 52, expired: false, wrong: 3 }, accuracy: true, incomplete: false, truncated: true, omitted: 2, name: "跳, \"late\"\r\nnext" };
    let off = CsvRow { session: 2, date: None, accuracy: false, sample: Sample { wrong: 0, ..row.sample }, ..row };
    let mut bytes = Vec::new();
    header(&mut bytes).unwrap();
    row.write(&mut bytes).unwrap();
    off.write(&mut bytes).unwrap();
    empty_session(&mut bytes, 3, None, 6, Rule::Any, 2).unwrap();
    assert!(bytes.windows(7).any(|b| b == b"2,1,,6,") && bytes.windows(7).any(|b| b == b"3,0,,6,"));
    let mut expected = [row, off].into_iter();
    let last = scan(BufReader::with_capacity(1, bytes.as_slice()), |read| { assert_eq!(expected.next(), Some(read)); Ok(()) }).unwrap();
    assert_eq!(last, 3);
    assert!(expected.next().is_none());
    bytes.pop();
    assert!(scan(bytes.as_slice(), |_| Ok(())).is_err());
}

#[test]
fn an_empty_start_date_keeps_the_sample_and_session_order() {
    let mut csv = Vec::new();
    header(&mut csv).unwrap();
    csv.extend_from_slice(b"1,1,,6,any,any,,low_left,17,0,0,,,0,0,0,\"\"\r\n2,0,,6,any,,,,,,,,,0,2,,\"\"\r\n");
    let mut frames = Vec::new();
    assert_eq!(scan(csv.as_slice(), |r| { frames.push((r.session,r.sample.frames)); Ok(()) }).unwrap(), 2);
    assert_eq!(frames, [(1,17)]);
}

fn any_end() -> sessions::Ended {
    use crate::model::scene::{session::PracticeClock, Scene};
    let clock = PracticeClock::new(); clock.sample(clock.observe(), Some(Scene::Training), true, true);
    sessions::Ended { start: sessions::Start { owner: clock.current().unwrap(), fighter: 6, date: None, rule: Rule::Any, accuracy: true },
        batch: Batch::prepare().unwrap(), labels: Some(Default::default()) }
}

#[test]
fn repair_csv_preserves_torn_tail_and_never_reuses_backup() {
    use std::fs;
    let root = crate::test_scratch::Scratch::new("eggs-repair-csv");
    let path = root.join("6.csv");
    let mut old = Vec::new(); header(&mut old).unwrap(); empty_session(&mut old, 40, None, 6, Rule::Any, 0).unwrap();
    old.extend_from_slice(b"41,1,,6,any,any,,low_left,60,1,0,,,0,0,\"tor"); old.extend_from_slice(&[b'x'; 8500]);
    fs::write(&path, &old).unwrap(); fs::write(root.join("6.csv.unreadable-1"), b"older").unwrap();
    let end = any_end();
    let tmp = root.join("6.csv.recovery.tmp");
    assert_eq!(files::Transaction::default().write(&root, &end, || tmp.metadata().map_or(true, |m| m.len()==0)), Err(save::SaveIssue::Hold));
    assert_eq!(fs::read(&path).unwrap(), old); assert!(!root.join("6.csv.unreadable-2").exists());
    files::Transaction::default().write(&root, &end, || true).unwrap();
    assert_eq!(fs::read(root.join("6.csv.unreadable-1")).unwrap(), b"older");
    assert_eq!(fs::read(root.join("6.csv.unreadable-2")).unwrap(), old);
    assert_eq!(scan(fs::read(&path).unwrap().as_slice(), |_| panic!()).unwrap(), 42);
}

#[test]
fn repair_export_skips_bad_rows_without_losing_good_rows_or_inventing_accuracy() {
    let mut end = any_end();
    for c in [11, 4] { end.batch.record(TargetRow::new(c, HitIndex::Any, Sample { frames: 10, expired: false, wrong: 0 })); }
    let export = export::Export { session: 1, end: &end, choices: &[], captions: &[] };
    let mut out = Vec::new(); header(&mut out).unwrap(); assert_eq!(export.append(&mut out).unwrap(), 1);
    let mut count = 0; scan(out.as_slice(), |r| { count += 1; assert_eq!((r.target,r.cell,r.accuracy), (2,4,false)); Ok(()) }).unwrap();
    assert_eq!(count, 1);
}

#[test]
fn repair_sealed_end_survives_a_closed_write_window() {
    let s = any_end().start;
    let (mut play, mut writer) = sessions::reserve().unwrap();
    play.begin(s, Some(s.owner), true); play.end(Some(s.owner)); play.discard();
    assert!(!writer.service(false, |_| panic!("online write")));
    assert!(play.has_ends() && !writer.idle());
    assert!(writer.service(true, |e| e.start == s));
    assert!(!play.has_ends() && writer.idle());
}

#[test]
fn sealed_write_window_requires_consistent_practice_or_a_confirmed_local_departure() {
    use crate::model::{lobby_flag::Scene as Words, scene::{session::PracticeClock, Scene}};
    let training = Words { initialized: true, melee: 0x20, mode: 0x0404_0000 };
    let lobby = Words { melee: 0x0d, mode: 0x0201_0000, ..training };
    let local = Words { melee: 1, mode: 0x0101_0000, ..training };
    for (owner, native, other) in [(Scene::Training,training,lobby),(Scene::Lobby,lobby,training)] {
        let clock = PracticeClock::new(); let allowed = |w| sessions::write_admitted(clock.observe(), w, true);
        clock.sample(clock.observe(), Some(owner), true, true);
        assert!(allowed(native)); assert!(!allowed(other) && !allowed(local));
        if owner == Scene::Lobby { assert!(!sessions::write_admitted(clock.observe(), native, false)); }
        assert!(clock.observe_controller_panel(true)); assert!(!allowed(native));
        let departure = clock.sample(clock.observe(), None, false, false).unwrap();
        assert!(!allowed(local)); clock.finish(departure); clock.observe_controller_panel(false);
        assert!(allowed(local)); assert!(!allowed(native));
        for w in [Words { initialized: false, ..local }, Words { mode: 0, ..local }, Words { melee: 1, ..lobby }, Words { melee: 0x0e, mode: 0x0701_0101, ..local }] { assert!(!allowed(w)); }
    }
}

#[test]
fn incomplete_rows_keep_their_index_without_changing_either_grade_or_the_book() {
    let mut end = any_end(); end.start.rule = Rule::Quiz;
    let choices = [CourseSelection { number: 8, key: key(7, 0) }]; let captions = ["jab".into()];
    for (hit, frames, wrong, incomplete) in [(HitIndex::Choice(0), 9, 1, false), (HitIndex::Choice(0), 57, 3, true), (HitIndex::Unassigned, 60, 0, true)] {
        let mut row = TargetRow::new(2, hit, Sample { frames, wrong, expired: frames == 60 });
        row.incomplete = incomplete; end.batch.record(row);
    }
    let ex = export::Export { session: 4, end: &end, choices: &choices, captions: &captions };
    let mut csv = Vec::new(); header(&mut csv).unwrap(); assert_eq!(ex.append(&mut csv).unwrap(), 0);
    let mut flags = Vec::new(); scan(csv.as_slice(), |r| { flags.push((r.target,r.incomplete,r.accuracy)); Ok(()) }).unwrap();
    assert_eq!(flags, [(1,false,true),(2,true,false),(3,true,false)]);
    let key = Series { fighter: 6, rule: Rule::Quiz, hitbox: Hitbox::trace(choices[0].key) };
    let mut book = Book::default(); ex.observe(&mut book).unwrap();
    assert_eq!(book.map(key)[2].speed.unwrap().samples, 1);
    for (view, expected) in [(View::Speed, 9.), (View::Accuracy, 0.5)] {
        let f = Filter { fighter: 6, rule: Rule::Quiz, hitbox: Some(key.hitbox), view };
        assert_eq!(browse::Page::read(csv.as_slice(), Some(&book), f).unwrap().chart.recent[0], (4, expected));
    }
}

#[test]
fn save_retries_only_busy_operations_three_times_and_holds_are_free() {
    use std::io::ErrorKind::{Interrupted, PermissionDenied, ResourceBusy, WouldBlock};
    use super::save::{Retry, SaveIssue};
    for transient in [Interrupted, WouldBlock, ResourceBusy] {
        let mut budget = Retry::default();
        for failure in [SaveIssue::Csv(transient), SaveIssue::Json(transient)] {
            for _ in 0..3 { budget.failed(SaveIssue::Hold); budget.failed(failure); assert!(!budget.parked); }
        }
        budget.failed(SaveIssue::Hold); assert!(!budget.parked);
        budget.failed(SaveIssue::Json(transient)); assert!(budget.parked);
        budget.rearm(); assert!(!budget.parked);
        budget.failed(SaveIssue::Csv(PermissionDenied)); assert!(budget.parked);
    }
}

#[test]
fn numbering_tolerates_an_edited_schema_and_quoted_newlines() {
    use std::io::BufReader;
    let raw = b"changed header\n9,1,\"caption\n999,1,not a session\"\n13,1,torn";
    assert_eq!(super::history::tail_session(BufReader::with_capacity(1, &raw[..])).unwrap(), 13);
    assert_eq!(super::history::tail_session(&b"no recognizable prefix"[..]).unwrap(), 0);
}

#[test]
fn deleted_book_starts_fresh_but_interrupted_swap_recovers_on_save() {
    use std::fs;
    let dir = crate::test_scratch::Scratch::new("eggs-book-reset"); let json = dir.join(files::JSON);
    let s = Series { fighter: 6, rule: Rule::Any, hitbox: Hitbox::Any };
    let mut b = Book::default(); b.record(s, 0, Sample { frames: 42, wrong: 0, expired: false }, false);
    for interrupted in [false,true] {
        if json.exists() { fs::remove_file(&json).unwrap(); }
        fs::write(dir.join("adaptive.json.bak"), b.encode().unwrap()).unwrap();
        if interrupted { fs::write(dir.join("adaptive.json.tmp"), b"staged").unwrap(); }
        assert!(files::load_book(&dir).unwrap().map(s)[0].speed.is_none()); assert!(!json.exists());
        files::Transaction::default().write(&dir, &any_end(), || true).unwrap();
        assert_eq!(files::load_book(&dir).unwrap().map(s)[0].speed.is_some(), interrupted);
    }
}

#[test]
fn strength_changes_only_the_run_ceiling() {
    let legal = core::array::from_fn(|i| i < 9);
    let mut map = core::array::from_fn(|i| CellStats { speed: Some(Metric { samples: 3, score: if i == 0 { 90.0 } else { 0.0 } }), ..Default::default() });
    let limits = Limits::default();
    let shares = |limits: Limits, map: &_| distribution(map, &limits, View::Speed, legal).shares;
    let old = shares(limits, &map).map(f64::to_bits);
    assert_eq!(shares(limits.for_run(Some(1)), &map).map(f64::to_bits), old);
    for (s, upper, rest) in [(0, 2.0, 0.875), (1, 3.0, 0.75), (2, 5.0, 0.5)] {
        assert_eq!(shares(limits.for_run(Some(s)), &map), core::array::from_fn(|i| match i { 0 => upper, 1..=8 => rest, _ => 0.0 } * (1.0/9.0)));
    }
    let edited = Limits { min_even_share: 0.75, max_even_share: 1.5, ..limits };
    for (s, upper) in [(None, 1.5), (Some(0), 2.0), (Some(1), 1.5), (Some(2), 5.0)] {
        let run = edited.for_run(s);
        assert_eq!((run.min_even_share, run.max_even_share), (0.75, upper));
    }
    // Deliberate overrides normalize AFTER the automatic bounds.
    for (i, cell) in map.iter_mut().enumerate() { cell.weight = Some(if i == 8 || i == 9 { 2.0 } else { 0.0 }); }
    for s in 0..3 { assert_eq!(shares(edited.for_run(Some(s)), &map), core::array::from_fn(|i| f64::from(i == 8))); }
}

#[test]
fn adaptive_edits_round_trip_and_bad_input_preserves_bytes() {
    let mut b = Book::default();
    let series = Series { fighter: 6, rule: Rule::Any, hitbox: Hitbox::Any };
    b.record(series, 2, Sample { frames: 4, wrong: 2, expired: false }, true);
    b.record(series, 2, Sample { frames: 100, wrong: 0, expired: false }, false);
    let mut raw: serde_json::Value = serde_json::from_slice(&b.encode().unwrap()).unwrap();
    let stored = &mut raw["groups"][series.to_string()]["low_right"];
    assert_eq!(stored["speed"]["score"], 28.0);
    assert_eq!(stored["accuracy"]["samples"], 1);
    stored["weight"] = serde_json::json!(0);
    let edited = Book::decode(&serde_json::to_vec(&raw).unwrap()).unwrap();
    assert_eq!(edited.map(series)[2].weight, Some(0.0));
    raw["limits"]["min_even_share"] = 3.into();
    assert_eq!(Book::decode(&serde_json::to_vec(&raw).unwrap()).unwrap_err(), FileIssue::Invalid);
    assert_eq!(Book::decode(&vec![b' '; MAX_JSON_BYTES + 1]).unwrap_err(), FileIssue::TooLarge);
    assert_eq!(Book::decode(b"{broken").unwrap_err(), FileIssue::Invalid);
    struct Never;
    impl std::io::Read for Never {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> { panic!("oversized file read") }
    }
    assert_eq!(Book::read(Never, MAX_JSON_BYTES as u64 + 1).unwrap_err(), FileIssue::TooLarge);
    assert_eq!(Book::read(std::io::repeat(b' '), 0).unwrap_err(), FileIssue::TooLarge);
}

#[test]
fn adaptive_size_boundary_keeps_the_last_legal_byte_and_names_oversize_distinctly() {
    let mut editable = Book::default().encode().unwrap();
    editable.resize(MAX_JSON_BYTES, b' ');
    assert!(Book::read(editable.as_slice(), editable.len() as u64).is_ok());
    editable.push(b' ');
    for declared in [MAX_JSON_BYTES, MAX_JSON_BYTES + 1] {
        let issue = Book::read(editable.as_slice(), declared as u64).unwrap_err();
        assert_eq!(issue.start_notice(), "Adaptive file too large; using even shares");
    }
    assert_ne!(Book::decode(b"{broken").unwrap_err().start_notice(), FileIssue::TooLarge.start_notice());
}

#[test]
fn csv_and_adaptive_use_the_same_latched_winners_and_expiries() {
    use crate::model::scene::{session::PracticeClock, Scene};
    let clock = PracticeClock::new();
    clock.sample(clock.observe(), Some(Scene::Lobby), true, true);
    let owner = clock.current().unwrap();
    let start = sessions::Start { owner, fighter: 6, rule: Rule::Selected, accuracy: true, date: Some(100) };
    let mut batch = Batch::prepare().unwrap();
    let choices = [CourseSelection { key: key(1, 0), number: 12 }, CourseSelection { key: key(2, 0), number: 34 }];
    let captions = ["fair".to_owned(), "late, bair".to_owned()];
    for (which, cell, frames, wrong, expired) in [(HitIndex::Choice(1), 6, 10, 1, false), (HitIndex::Unassigned, 2, 60, 0, true)] {
        batch.record(TargetRow::new(cell, which, Sample { frames, wrong, expired }));
    }
    batch.omit_unverified_break();
    let ended = sessions::Ended { start, batch, labels: None };
    let export = export::Export { session: 77, end: &ended, choices: &choices, captions: &captions };
    let mut bytes = Vec::new(); header(&mut bytes).unwrap(); export.append(&mut bytes).unwrap();
    let mut b = Book::default(); export.observe(&mut b).unwrap();
    assert_eq!(scan(bytes.as_slice(), |row| {
        assert_eq!((row.session, row.omitted), (77, 1));
        let c = b.map(row.series)[row.cell as usize];
        assert_eq!(c.speed.unwrap().score, f64::from(row.sample.frames));
        if row.target == 1 { assert_eq!((row.number, row.name, c.accuracy.unwrap().score), (Some(34), "late, bair", 0.5)); }
        else { assert_eq!(row.series.hitbox, Hitbox::Unassigned); assert!(c.accuracy.is_none()); }
        Ok(())
    }).unwrap(), 77);
    let mut r = CoursePrecision { selections: choices.to_vec(), options: Default::default() };
    let mut legal = [false; CELLS]; legal[2] = true; legal[6] = true;
    let mut raw: serde_json::Value = serde_json::from_slice(&b.encode().unwrap()).unwrap();
    // Give each selected identity the opposite forced cell; an expiry group is not a choice.
    let series = |i: usize, rule| Series { fighter: 6, rule, hitbox: Hitbox::trace(choices[i].key) };
    raw["groups"][series(1, Rule::Selected).to_string()] = serde_json::json!({"low_right":{"weight":0}, "high_left":{"weight":1}});
    for rule in [Rule::Selected, Rule::Quiz] {
        raw["groups"][series(0, rule).to_string()] = serde_json::json!({"low_right":{"weight":1}, "high_left":{"weight":0}});
    }
    let b = Book::decode(&serde_json::to_vec(&raw).unwrap()).unwrap();
    let d = b.lottery(6, &r, None, View::Speed, legal).unwrap(); assert_eq!((d.shares[2], d.shares[6]), (0.5, 0.5));
    r.options.random = true;
    assert!(b.lottery(6, &r, None, View::Speed, legal).is_none());
    assert_eq!(b.lottery(6, &r, Some(0), View::Speed, legal).unwrap().shares[2], 1.0);
}

#[test]
fn end_write_does_not_duplicate_targets() {
    use std::io::{self, Write};
    use super::save::{Append, Save, SaveIssue};
    struct Disk { bytes: Vec<u8>, room: usize, fail_sync: bool }
    impl Write for Disk {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let len = self.room.min(bytes.len());
            self.bytes.extend_from_slice(&bytes[..len]); self.room -= len; Ok(len)
        }
        fn flush(&mut self) -> io::Result<()> { Ok(()) }
    }
    impl Append for Disk {
        fn begin(&mut self) -> io::Result<u64> { Ok(self.bytes.len() as u64) }
        fn sync(&mut self) -> io::Result<()> { if self.fail_sync { Err(io::ErrorKind::Other.into()) } else { Ok(()) } }
        fn rollback(&mut self, original: u64) -> io::Result<()> { self.bytes.truncate(original as usize); Ok(()) }
    }
    for (room, fail_sync) in [(0, false), (3, false), (100, true)] {
        let mut disk = Disk { bytes: b"original\n".to_vec(), room, fail_sync };
        let mut save = Save::default();
        let append = |w: &mut std::io::BufWriter<&mut Disk>| w.write_all(b"new row\n");
        assert_eq!(save.commit(&mut disk, append, Some(|| panic!("CSV not committed"))), Err(SaveIssue::Csv(if fail_sync { io::ErrorKind::Other } else { io::ErrorKind::WriteZero })));
        assert_eq!(disk.bytes, b"original\n");
        (disk.room, disk.fail_sync) = (100, false);
        assert_eq!(save.commit(&mut disk, append, Some(|| Err(io::ErrorKind::Other.into()))), Err(SaveIssue::Json(io::ErrorKind::Other)));
        let committed = disk.bytes.clone();
        assert_eq!(committed, b"original\nnew row\n");
        assert_eq!(save.commit(&mut disk, |_| panic!("duplicate append"), Some(|| Ok(()))), Ok(()));
        assert_eq!(disk.bytes, committed);
    }
}

#[test]
fn tracking_is_local_and_latched_in_both_practice_scenes() {
    use crate::model::scene::{session::PracticeClock, Scene};
    use super::sessions::{reserve, Begin, Start};
    for scene in [Scene::Lobby, Scene::Training] {
        let clock = PracticeClock::new();
        clock.sample(clock.observe(), Some(scene), true, true);
        let owner = clock.current().unwrap();
        let start = Start { owner, fighter: 6, rule: Rule::Any, accuracy: true, date: None };
        let (mut play, mut writer) = reserve().unwrap();
        assert_eq!(play.begin(start, None, true), Begin::Off);
        assert_eq!(play.begin(start, Some(owner), false), Begin::Off);
        assert_eq!(play.begin(start, Some(owner), true), Begin::Tracked);
        let row = TargetRow::new(4, HitIndex::Any, Sample { frames: 2, wrong: 0, expired: false });
        play.target(Some(owner), 6, Some(row));
        assert!(!writer.service(true, |_| panic!("written before finish")));
        // Reset BEFORE the first finish discards the old prefix. Two quick finishes can then
        // race a slow writer, but both survive and the third reset cannot borrow either batch.
        assert_eq!(play.reset(Some(owner)), Begin::Tracked);
        play.target(None, 6, Some(row)); play.target(Some(owner), 7, Some(row));
        play.target(Some(owner), 6, None); play.end(Some(owner)); play.end(Some(owner));
        assert_eq!(play.reset(Some(owner)), Begin::Tracked);
        play.target(Some(owner), 6, Some(row)); play.end(Some(owner));
        assert_eq!(play.reset(Some(owner)), Begin::Busy);
        assert!(!writer.service(true, |e| { assert_eq!(e.batch.omitted(), 1); false }));
        assert!(writer.service(true, |e| { assert!(e.batch.rows().is_empty()); assert_eq!(e.start, start); true }));
        // This untracked run stays untracked after the writer returned a batch.
        play.target(Some(owner), 6, Some(row)); play.end(Some(owner));
        assert!(writer.service(true, |e| { assert_eq!(e.batch.rows().len(), 1); true }));
        assert!(!writer.service(true, |_| panic!("duplicate or busy run")));
        assert_eq!(play.reset(Some(owner)), Begin::Tracked);
        play.end(Some(owner));
        assert!(!writer.service(false, |_| panic!("write in a match")));
        assert!(writer.service(true, |e| e.start == start));
        play.discard();
        assert_eq!(play.reset(Some(owner)), Begin::Off);
    }
}

#[test]
fn ranking_drives_draw_and_map() {
    let mut map = [CellStats::default(); CELLS];
    for (i, c) in map.iter_mut().enumerate() {
        for _ in 0..3 { c.observe(Sample { frames: if i == 6 { 900 } else { 30 }, wrong: u32::from(i == 4), expired: false }, true, 0.25); }
    }
    let legal = [true; CELLS];
    let speed = distribution(&map, &Limits::default(), View::Speed, legal);
    let accuracy = distribution(&map, &Limits::default(), View::Accuracy, legal);
    assert!(speed.shares[6] > speed.shares[4]);
    assert!(accuracy.shares[4] > accuracy.shares[6]);
    for p in speed.shares { assert!((0.5 / 11.0..=3.0 / 11.0).contains(&p)); }
    let mut seen = [0; CELLS];
    for i in 0..1100 { seen[speed.draw((i as f64 + 0.5) / 1100.).unwrap()] += 1; }
    assert!(seen[6] > seen[4]);
    for c in &mut map { c.weight = Some(0.0); }
    assert!(distribution(&map, &Limits::default(), View::Speed, legal).all_muted);
    map[2].weight = Some(1.0);
    let forced = distribution(&map, &Limits::default(), View::Speed, legal);
    assert_eq!(forced.draw(0.0), Some(2));
    assert_eq!(forced.draw(0.999999), Some(2));
}

#[test]
fn writer_uses_start_labels_in_order_preserves_broken_json_and_reads_do_not_create_files() {
    use crate::model::scene::{session::PracticeClock, Scene};
    use std::{fs, sync::Arc};
    let root = crate::test_scratch::Scratch::new("egg-progress-writer");
    let dir = root.join(files::FOLDER);
    assert_eq!(files::fighters(&dir, 6).unwrap(), [6]);
    assert!(files::page(&dir, Some(&files::load_book(&dir).unwrap()), Filter::enter(6, Rule::Quiz)).unwrap().chart.recent.is_empty());
    assert!(!dir.exists());
    let clock = PracticeClock::new(); clock.sample(clock.observe(), Some(Scene::Training), true, true);
    let owner = clock.current().unwrap();
    let (mut play, mut writer) = sessions::reserve().unwrap();
    let c = CourseSelection { key: key(1, 0), number: 3 };
    for name in ["original", "renamed"] {
        let rules = CoursePrecision { selections: vec![c], ..Default::default() };
        play.install_labels(Arc::new(sessions::Labels { rules, captions: vec![name.into()], preserve_json: false }));
        play.begin(sessions::Start { owner, fighter: 6, date: Some(10), rule: Rule::Quiz, accuracy: false }, Some(owner), true);
        play.target(Some(owner), 6, Some(TargetRow::new(4, HitIndex::Choice(0), Sample { frames: 30, wrong: 0, expired: false })));
        play.end(Some(owner));
    }
    let json = dir.join(files::JSON);
    assert!(writer.service(true, |e| files::Transaction::default().write(&dir, e, || true) == Ok(files::Outcome::Saved)));
    let b = files::load_book(&dir).unwrap();
    assert_eq!(b.map(Series { fighter: 6, rule: Rule::Quiz, hitbox: Hitbox::trace(c.key) })[4].speed.unwrap().samples, 1);
    fs::write(&json, b"{broken").unwrap();
    assert!(writer.service(true, |e| files::Transaction::default().write(&dir, e, || true) == Ok(files::Outcome::Preserved(FileIssue::Invalid))));
    assert_eq!(fs::read(json).unwrap(), b"{broken");
    assert_eq!(files::fighters(&dir, 0).unwrap(), [0, 6]);
    let mut names = Vec::new();
    assert_eq!(scan(fs::read(dir.join(files::csv_name(6))).unwrap().as_slice(), |r| { names.push((r.session, r.name.to_owned())); Ok(()) }).unwrap(), 2);
    assert_eq!(names, [(1, "original".into()), (2, "renamed".into())]);
}

#[test]
fn trend_separates_rules_views_and_sessions() {
    let series = Series { fighter: 6, rule: Rule::Selected, hitbox: Hitbox::trace(key(2, 0)) };
    let query = Filter { fighter: 6, rule: Rule::Selected, hitbox: Some(series.hitbox), view: View::Speed };
    let mut speed = Trend::new(query);
    let mut accuracy = Trend::new(Filter { view: View::Accuracy, ..query });
    for id in 1..=26 {
        for (frames, rule) in [(id, Rule::Selected), (1000, Rule::Quiz), (id + 2, Rule::Selected)] {
            let sample = Sample { frames: frames as u32, wrong: 0, expired: false };
            for trend in [&mut speed, &mut accuracy] {
                trend.target(id, Series { rule, ..series }, sample, id % 2 == 0).unwrap();
            }
        }
    }
    let speed = speed.finish();
    assert_eq!((speed.recent.len(), speed.recent[0], speed.recent[19]), (20, (7, 8.0), (26, 27.0)));
    assert_eq!((speed.baseline(), speed.best), (Some(4.0), Some(2.0)));
    let accuracy = accuracy.finish();
    assert_eq!((accuracy.recent.len(), accuracy.recent[0], accuracy.best), (13, (2, 1.0), Some(1.0)));
}

#[test]
fn progress_browses_archived_keys_renames_and_only_tracked_accuracy() {
    use super::browse::{Action, Page};
    use crate::model::menu::input::Button;
    let f = Filter::enter(6, Rule::Selected);
    let a = Hitbox::trace(key(1, 0));
    let b = Hitbox::trace(key(2, 0));
    let mut bytes = Vec::new();
    let mut book = Book::default();
    header(&mut bytes).unwrap();
    for (i, (hitbox, name, frames, accuracy)) in [(a, "up air", 18, false), (b, "old bair", 22, true), (b, "late bair", 10, true)].into_iter().enumerate() {
        let series = Series { fighter: 6, rule: f.rule, hitbox };
        let sample = Sample { frames, wrong: 1, expired: false };
        book.record(series, 4, sample, accuracy);
        CsvRow { series, sample, accuracy, session: i as u64 + 1, target: 1, date: Some(100), number: Some(12), cell: 4, name,
            incomplete: false, truncated: false, omitted: 0 }.write(&mut bytes).unwrap();
    }
    let page = |query| Page::read(bytes.as_slice(), Some(&book), query).unwrap();
    let all = page(f);
    let go = |page: &Page, input| page.press(input, &[6,8]);
    assert_eq!(go(&all, Button::Down), Action::Read(Filter::enter(8, Rule::Selected)));
    assert_eq!(go(&all, Button::Y), Action::Read(Filter::enter(6, Rule::Quiz)));
    assert_eq!(go(&all, Button::B), Action::Back);
    let one = Filter { hitbox: Some(a), ..f };
    let two = Filter { hitbox: Some(b), ..f };
    assert_eq!(go(&all, Button::L), Action::Read(two));
    assert_eq!(all.filter, one);
    assert_eq!(go(&all, Button::R), Action::Read(two));
    assert_eq!(go(&page(one), Button::X), Action::Stay);
    assert_eq!(go(&page(one), Button::R), Action::Read(two));
    let renamed = page(two);
    assert_eq!(renamed.caption, "late bair");
    assert_eq!(renamed.chart.recent.len(), 2);
    assert_eq!(renamed.map.unwrap()[4].unwrap().score, 19.0);
    use super::plot::{Plot, BARS};
    let drawing = Plot::menu(&renamed, "P1", false);
    let mut frame = crate::model::frame::Frame::new();
    drawing.frame(&mut frame);
    assert_eq!(drawing.summary.string_lossy(), "Best 10.0f   Latest 10.0f   Median 16.0f (first 2)");
    assert_eq!(frame.tiles[4].string_lossy(), "19.0f");
    let only_book = Page::read(&[][..], Some(&book), two).unwrap();
    for tracking in [false, true] {
        let plot = Plot::menu(&only_book, "P1", tracking);
        plot.frame(&mut frame);
        assert_eq!(frame.help[1].string_lossy(), "No matching Speed samples");
        assert_eq!(frame.tiles[4].string_lossy(), "19.0f");
        assert!((0..BARS).all(|i| Plot::bar_area(&frame, i).is_none()));
    }
    drawing.frame(&mut frame);
    let [left,right] = [0,1].map(|i| Plot::bar_area(&frame,i).unwrap());
    assert!(left.h > right.h && left.x < right.x);
    assert!((2..BARS).all(|i| Plot::bar_area(&frame,i).is_none()));
    Plot::menu(&page(Filter::enter(8, Rule::Quiz)), "Other fighter", false).frame(&mut frame);
    assert!((0..BARS).all(|i| Plot::bar_area(&frame,i).is_none()) && frame.tiles[..CELLS].iter().all(|c| c.is_empty()));
    assert_eq!(go(&renamed, Button::R), Action::Read(one));
    assert_eq!(go(&renamed, Button::X), Action::Read(Filter { view: View::Accuracy, ..two }));
}

#[test]
fn trend_text_counts_visible_sessions_and_names_the_baseline() {
    use super::{browse::Page, plot::Plot};
    let series = Series { fighter: 8, rule: Rule::Selected, hitbox: Hitbox::trace(key(1, 0)) };
    let filter = Filter { fighter: 8, rule: Rule::Selected, hitbox: Some(series.hitbox), view: View::Accuracy };
    let mut page = Page::read(&[][..], None, filter).unwrap();
    for (count, expected_axes, expected_summary) in [
        (0, "No tracked sessions yet. Finish or Stop a run to save one.", ""),
        (1, "Sessions shown: 1 · higher is better", "Best 33.3%   Latest 33.3%   Median 33.3% (first 1)"),
        (4, "Sessions shown: 4 · higher is better", "Best 33.3%   Latest 16.7%   Median 22.5% (first 4)"),
        (5, "Sessions shown: 5 · higher is better", "Best 33.3%   Latest 14.3%   Median 20.0% (first 5)"),
        (20, "Sessions shown: 20 · higher is better", "Best 33.3%   Latest 4.5%   Median 20.0% (first 5)"),
        (21, "Sessions shown: 20 · higher is better", "Best 33.3%   Latest 4.3%   Median 20.0% (first 5)"),
    ] {
        let mut history = Trend::new(filter);
        for n in 1..=count {
            history.target(u64::from(n) * 4, series, Sample { frames: 20, expired: false, wrong: n + 1 }, true).unwrap();
        }
        page.chart = history.finish();
        let p = Plot::menu(&page, "Pikachu", true);
        assert_eq!(p.axes.string_lossy(), expected_axes);
        assert_eq!(p.summary.string_lossy(), expected_summary);
        let off = Plot::menu(&page, "Pikachu", false);
        assert_eq!(off.axes.string_lossy(), if count == 0 { "Track progress is off. Turn it on under Session." } else { expected_axes });
    }
}

#[test]
fn trend_hint_names_both_fighter_directions() {
    assert_eq!(super::plot::Plot::HINT, "Up/Down Fighter    L/R Hitbox    X Speed/Accuracy    Y Hit rule    B Back");
}
