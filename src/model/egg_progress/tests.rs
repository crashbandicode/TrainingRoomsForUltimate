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
    let row = CsvRow { session: 1, target: 1, date: 1796835600, series, number: Some(23), cell: 10,
        sample: Sample { frames: 52, expired: false, wrong: 3 }, accuracy: true, truncated: true, name: "跳, \"late\"\r\nnext" };
    let off = CsvRow { session: 2, accuracy: false, sample: Sample { wrong: 0, ..row.sample }, ..row };
    let mut bytes = Vec::new();
    header(&mut bytes).unwrap();
    row.write(&mut bytes).unwrap();
    off.write(&mut bytes).unwrap();
    let mut expected = [row, off].into_iter();
    let last = scan(BufReader::with_capacity(1, bytes.as_slice()), |read| { assert_eq!(expected.next(), Some(read)); Ok(()) }).unwrap();
    assert_eq!(last, 2);
    assert!(expected.next().is_none());
    bytes.pop();
    assert!(scan(bytes.as_slice(), |_| Ok(())).is_err());
}

#[test]
fn adaptive_edits_round_trip_and_bad_input_preserves_bytes() {
    let mut b = Book::default();
    let series = Series { fighter: 6, rule: Rule::Any, hitbox: Hitbox::Any };
    b.record(series, 2, Sample { frames: 4, wrong: 2, expired: false }, true);
    b.record(series, 2, Sample { frames: 100, wrong: 0, expired: false }, false);
    let mut raw: serde_json::Value = serde_json::from_slice(&b.encode().unwrap()).unwrap();
    let stored = &mut raw["groups"][0]["cells"]["low_right"];
    assert_eq!(stored["speed"]["score"], 28.0);
    assert_eq!(stored["accuracy"]["samples"], 1);
    stored["weight"] = serde_json::json!(0);
    let edited = Book::decode(&serde_json::to_vec(&raw).unwrap()).unwrap();
    assert_eq!(edited.map(series)[2].weight, Some(0.0));
    raw["limits"]["min_even_share"] = 3.into();
    assert_eq!(Book::decode(&serde_json::to_vec(&raw).unwrap()).unwrap_err(), FileIssue::Invalid);
    assert_eq!(Book::decode(&vec![b' '; MAX_JSON_BYTES + 1]).unwrap_err(), FileIssue::TooLarge);
    assert_eq!(Book::decode(b"{broken").unwrap_err(), FileIssue::Invalid);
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
