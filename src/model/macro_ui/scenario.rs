#[cfg(test)]
mod tests {
    lib_unit_tests! {
    use super::*;
    use crate::model::stage_geometry::{classify, floor_run, Copied, Met, Place, Point, Probe, Unread};

    const IDS: Ids = Ids {
        ground: 1, air: 2, cliff: 3, damage: 10, damage_fall: 15,
        falls: [16, 17, 18], kos: [20, 21, 22],
    };
    const BLAST: [f32; 4] = [-240.0, 240.0, 190.0, -140.0];

    fn met(a: Point, b: Point, stand: bool, through: bool) -> Met {
        Met { ends: [a, b], stand, through }
    }

    fn lines() -> Vec<Met> {
        vec![
            met([-80.0, 0.0], [80.0, 0.0], true, false),
            met([-80.0, 0.0], [-60.0, -30.0], false, false),
            met([-60.0, -30.0], [60.0, -30.0], false, false),
            met([60.0, -30.0], [80.0, 0.0], false, false),
            met([-20.0, 30.0], [20.0, 30.0], true, true),
        ]
    }

    fn stage(lines: &[Met]) -> Stage<'_> {
        Stage { lines, blast: BLAST, camera_top: 150.0 }
    }

    fn body(at: Point, situation: i32, status: i32) -> Body {
        Body { at, situation, status }
    }

    fn mark(kind: Kind, start: u32, len: u32) -> Mark { Mark { kind, start, len } }

    fn off_stage_clauses_and_under_stage() {
        let lines = lines();
        let view = stage(&lines);
        let p = body([40.0, 0.0], IDS.ground, 0);
        let o = body([100.0, 10.0], IDS.air, 0);
        assert_eq!(qualifies(&IDS, &view, p, o), Ok(Some(Kind::OffStage)));
        assert_eq!(qualifies(&IDS, &view, body([0.0, 0.0], IDS.ground, 0),
            body([10.0, -60.0], IDS.air, 0)), Ok(Some(Kind::OffStage)));
        for (p, o) in [
            (p, body(o.at, IDS.ground, 0)),
            (p, body(o.at, IDS.air, IDS.kos[0])),
            (body(p.at, IDS.air, 0), o),
            (p, body([40.0, -10.0], IDS.air, 0)),
            (body([100.0, 0.0], IDS.ground, 0), o),
            (body([-40.0, 0.0], IDS.ground, 0), o),
        ] {
            assert_eq!(qualifies(&IDS, &view, p, o), Ok(None), "{p:?} {o:?}");
        }
        let no_ledge = [met([-80.0, 0.0], [240.0, 0.0], true, false)];
        assert_eq!(qualifies(&IDS, &stage(&no_ledge), body([100.0, 0.0], IDS.ground, 0),
            body([241.0, 10.0], IDS.air, 0)), Ok(None));
    }

    fn ledge_trap_clauses_and_distance_boundary() {
        let lines = lines();
        let stage = stage(&lines);
        let p = body([30.0, 0.0], IDS.ground, 0);
        let o = body([80.0, -5.0], IDS.cliff, 0);
        assert_eq!(qualifies(&IDS, &stage, p, o), Ok(Some(Kind::LedgeTrap)));
        assert_eq!(qualifies(&IDS, &stage, p, body([80.0, -16.0], IDS.cliff, 0)), Ok(Some(Kind::LedgeTrap)));
        for (p, o) in [
            (p, body(o.at, IDS.ground, 0)),
            (body(p.at, IDS.air, 0), o),
            (body([100.0, 0.0], IDS.ground, 0), o),
            (p, body([80.0, -16.1], IDS.cliff, 0)),
            (body([-30.0, 0.0], IDS.ground, 0), o),
        ] {
            assert_eq!(qualifies(&IDS, &stage, p, o), Ok(None), "{p:?} {o:?}");
        }
    }

    fn juggle_clauses_and_platform_height() {
        let lines = lines();
        let stage = stage(&lines);
        let p = body([0.0, 0.0], IDS.ground, 0);
        let o = body([10.0, 50.0], IDS.air, IDS.damage);
        for status in [10, 14, 15, 16, 17, 18] {
            assert_eq!(qualifies(&IDS, &stage, p, body(o.at, IDS.air, status)), Ok(Some(Kind::Juggle)));
        }
        for (p, o) in [
            (p, body(o.at, IDS.ground, IDS.damage)),
            (p, body(o.at, IDS.air, 9)),
            (body(p.at, IDS.ground, IDS.kos[0]), o),
            (body([0.0, 50.0], IDS.ground, 0), o),
            (body([-31.0, 0.0], IDS.ground, 0), o),
            (p, body([10.0, 150.0], IDS.air, IDS.damage)),
            (p, body([10.0, 49.9], IDS.air, IDS.damage)),
        ] {
            assert_eq!(qualifies(&IDS, &stage, p, o), Ok(None), "{p:?} {o:?}");
        }
        assert_eq!(qualifies(&IDS, &stage, body([60.0, 0.0], IDS.air, 0),
            body([100.0, 50.0], IDS.air, IDS.damage)), Ok(None));
    }

    fn unresolved_and_nonfinite_inputs_never_match() {
        let lines = lines();
        let stage = stage(&lines);
        let p = body([0.0, 0.0], IDS.ground, 0);
        let o = body([10.0, 50.0], IDS.air, IDS.damage);
        let mut ids = IDS;
        ids.air = crate::model::cpu::ids::UNRESOLVED;
        assert_eq!(qualifies(&ids, &stage, p, body(o.at, ids.air, o.status)), Ok(None));
        ids = IDS;
        ids.kos[0] = crate::model::cpu::ids::UNRESOLVED;
        assert_eq!(qualifies(&ids, &stage, p, o), Ok(None));
        assert_eq!(qualifies(&ids, &stage, body([40.0, 0.0], IDS.ground, 0),
            body([100.0, 10.0], IDS.air, 0)), Ok(None));
        for at in [[f32::NAN, 0.0], [0.0, f32::INFINITY]] {
            assert_eq!(qualifies(&IDS, &stage, Body { at, ..p }, o), Ok(None));
            assert_eq!(qualifies(&IDS, &stage, p, Body { at, ..o }), Ok(None));
        }
    }

    struct NoReads;
    impl Probe for NoReads {
        fn first(&mut self, _: Point, _: f32, _: bool) -> Result<Option<Met>, Unread> {
            panic!("unexpected stage read")
        }
    }

    fn cheap_filters_precede_stage_reads() {
        let p = body([0.0, 0.0], IDS.air, 0);
        let o = body([10.0, 0.0], IDS.ground, 0);
        assert_eq!(qualifies_in(&IDS, &mut NoReads, BLAST, 150.0, p, o), Ok(None));
    }

    fn runs_bridge_gaps_split_breaks_and_drop_short_runs() {
        let k = Kind::OffStage;
        let mut runs = Runs::new();
        for n in 0..11 { runs.push(n, Some(k), false); }
        runs.push(11, None, true);
        for n in 20..26 { runs.push(n, Some(k), false); }
        for n in 26..32 { runs.push(n, None, false); }
        for n in 32..38 { runs.push(n, Some(k), false); }
        for n in 38..45 { runs.push(n, None, false); }
        for n in 45..57 { runs.push(n, Some(Kind::Juggle), false); }
        for n in 57..69 { runs.push(n, Some(k), n == 57); }
        for n in 69..72 { runs.push(n, None, false); }
        assert_eq!(runs.finish(), [
            mark(k, 20, 18), mark(Kind::Juggle, 45, 12), mark(k, 57, 12),
        ]);
        let mut runs = Runs::new();
        for n in 0..24 { runs.push(n, Some(k), n == 12); }
        assert_eq!(runs.finish(), [mark(k, 0, 12), mark(k, 12, 12)]);
        let mut runs = Runs::new();
        for n in 0..24 {
            runs.push(n, Some(if n < 12 { k } else { Kind::Juggle }), false);
        }
        assert_eq!(runs.finish(), [mark(k, 0, 12), mark(Kind::Juggle, 12, 12)]);
    }

    fn only_256_marks_are_kept() {
        let mut runs = Runs::new();
        for n in 0..257 * 12 {
            runs.push(n, Some(Kind::Juggle), n % 12 == 0);
        }
        let marks = runs.finish();
        assert_eq!(marks.len(), 256);
        assert_eq!(marks.last(), Some(&mark(Kind::Juggle, 255 * 12, 12)));
    }

    fn sliced_scan_equals_one_scan() {
        let lines = lines();
        let stage = stage(&lines);
        let bodies = |i| {
            let p = body([0.0, 0.0], IDS.ground, 0);
            let o = match i {
                10..=39 => body([100.0, 10.0], IDS.air, 0),
                70..=99 => body([10.0, 50.0], IDS.air, IDS.damage),
                140..=169 => body([80.0, -5.0], IDS.cliff, 0),
                _ => body([10.0, 0.0], IDS.ground, 0),
            };
            Some((p, o))
        };
        let mut once = Runs::new();
        scan(&IDS, &stage, &[120], 0, 200, bodies, &mut once).unwrap();
        let mut sliced = Runs::new();
        for (from, to) in [(0, 33), (33, 115), (115, 200)] {
            scan(&IDS, &stage, &[120], from, to, bodies, &mut sliced).unwrap();
        }
        let expected = [mark(Kind::OffStage, 10, 30), mark(Kind::Juggle, 70, 30), mark(Kind::LedgeTrap, 140, 30)];
        assert_eq!(once.finish(), expected);
        assert_eq!(sliced.finish(), expected);
    }

    fn fit_uses_key_or_nine_tenths_of_ground_samples() {
        let lines = lines();
        let stage = stage(&lines);
        let body_pair = |good: u32| move |i: u32| {
            let at = if i / FIT_STEP < good { [0.0, 0.0] } else { [100.0, 0.0] };
            Some((body(at, IDS.ground, 0), body([0.0, 50.0], IDS.air, 0)))
        };
        assert_eq!(fits(Some((3, 1)), (3, 1), &IDS, &stage, 0, |_| None), Ok(true));
        assert_eq!(fits(Some((3, 1)), (3, 0), &IDS, &stage, 0, |_| None), Ok(false));
        assert_eq!(fits(None, (3, 0), &IDS, &stage, 300, body_pair(9)), Ok(true));
        assert_eq!(fits(None, (3, 0), &IDS, &stage, 300, body_pair(8)), Ok(false));
        assert_eq!(fits(None, (3, 0), &IDS, &stage, 300, |_| None), Ok(false));
    }

    fn cache_round_trips_and_rejects_incompatible_records() {
        let cache = Cache { frames: 100, key: (3, 0),
            sets: [vec![mark(Kind::OffStage, 1, 12), mark(Kind::Juggle, 20, 13)], vec![]] };
        let json = cache.to_json();
        assert_eq!(Cache::from_json(&json, 100, (3, 0)), Some(cache));
        assert_eq!(cache_name("ab", (3, 0)), "ab.3-0.json");
        assert!(cache_of("ab.3-0.json", "ab"));
        assert!(!cache_of("abc.3-0.json", "ab"));
        assert!(!cache_of("ab.3-0.json.tmp", "ab"));
        let file = |sets: &str| format!(r#"{{"schema_version":1,"detector":1,"frames":100,"stage":3,"form":0,"sets":{sets}}}"#);
        for bad in [
            "not json".into(),
            json.replace(r#""schema_version":1"#, r#""schema_version":2"#),
            json.replace(r#""detector":1"#, r#""detector":2"#),
            file("[[[3,0,12]],[]]"), file("[[[0,95,12]],[]]"),
            file("[[[0,20,12],[1,10,12]],[]]"),
            file("[[[0,10,12],[1,21,12]],[]]"),
            file(&format!("[[{}],[]]", (0..257).map(|_| "[0,0,0]").collect::<Vec<_>>().join(","))),
            " ".repeat(Cache::MAX_BYTES + 1),
        ] {
            assert_eq!(Cache::from_json(&bad, 100, (3, 0)), None, "{bad}");
        }
        assert_eq!(Cache::from_json(&json, 101, (3, 0)), None);
        assert_eq!(Cache::from_json(&json, 100, (3, 1)), None);
    }

    fn shown_under_step_and_text() {
        let marks: Vec<_> = (0..20).map(|i| mark(Kind::OffStage, i * 20, 12)).collect();
        let (shown_marks, count) = shown(&marks, 190, 400, 100);
        assert_eq!(count, 16);
        assert_eq!(shown_marks[0], (10, 13, 0));
        assert_eq!(shown_marks[15], (85, 88, 0));
        assert_eq!(under(&marks, 190), Some((9, marks[9])));
        assert_eq!(under(&marks, 199), None);
        assert_eq!(step(&marks, 190, false), Some(160));
        assert_eq!(step(&marks, 190, true), Some(200));
        assert_eq!(step(&marks, 0, false), Some(380));
        assert_eq!(step(&marks, 399, true), Some(0));
        assert_eq!(step(&[], 0, true), None);
        let (units, _) = shown(&[mark(Kind::Juggle, 390, 100)], 390, 400, 100);
        assert_eq!(units[0].1, 100);
        for (kind, name) in [(Kind::OffStage, "Off stage"), (Kind::Juggle, "Juggle"), (Kind::LedgeTrap, "Ledge trap")] {
            assert_eq!(line(4, 14, mark(kind, 0, 58)), format!("{name} · mark 5 of 14 · 58 frames"));
        }
    }

    fn swept(stage: &[Met], batch: usize, capacity: usize) -> Result<Vec<Met>, Swept> {
        let mut probe = Copied(stage);
        let mut sweep = Sweep::new(BLAST);
        let mut result = vec![met([0.0, 0.0], [0.0, 0.0], false, false); capacity];
        let mut len = 0;
        loop {
            match sweep.step(&mut probe, batch, &mut result, &mut len) {
                Swept::More => continue,
                Swept::Done => { result.truncate(len); return Ok(result); }
                other => return Err(other),
            }
        }
    }

    fn sweep_finds_lines_in_slices_and_matches_geometry() {
        let original = lines();
        let small = swept(&original, 1, 256).unwrap();
        let large = swept(&original, 1000, 256).unwrap();
        assert_eq!(small, large);
        assert_eq!(small.len(), original.len());
        for line in &original { assert_eq!(small.iter().filter(|found| *found == line).count(), 1); }
        assert!(matches!(swept(&original, 1000, original.len() - 1), Err(Swept::Full)));
        for x in (-210..=210).step_by(7) {
            for y in (-100..=150).step_by(7) {
                let point = [x as f32, y as f32];
                assert_eq!(classify(&mut Copied(&small), BLAST, point), classify(&mut Copied(&original), BLAST, point), "{point:?}");
                assert_eq!(floor_run(&mut Copied(&small), BLAST, point), floor_run(&mut Copied(&original), BLAST, point), "{point:?}");
            }
        }
    }

    fn sweep_discovers_joined_narrow_lines_and_reports_unread() {
        let lines = [
            met([-10.0, 0.0], [0.5, 0.0], true, false),
            met([0.5, 0.0], [1.5, 0.0], true, false),
            met([1.5, 0.0], [10.0, 0.0], true, false),
        ];
        let result = swept(&lines, 1, 256).unwrap();
        assert_eq!(result.len(), 3);
        for line in lines { assert!(result.contains(&line)); }
        struct Gone;
        impl Probe for Gone {
            fn first(&mut self, _: Point, _: f32, _: bool) -> Result<Option<Met>, Unread> { Err(Unread) }
        }
        let mut sweep = Sweep::new(BLAST);
        let mut result = [met([0.0, 0.0], [0.0, 0.0], false, false); 4];
        assert!(matches!(sweep.step(&mut Gone, 1, &mut result, &mut 0), Swept::Unread));
    }

    #[test]
    fn case_table() {
        crate::test_table::run(&[
            ("off_stage_clauses_and_under_stage", off_stage_clauses_and_under_stage as fn()),
            ("ledge_trap_clauses_and_distance_boundary", ledge_trap_clauses_and_distance_boundary as fn()),
            ("juggle_clauses_and_platform_height", juggle_clauses_and_platform_height as fn()),
            ("unresolved_and_nonfinite_inputs_never_match", unresolved_and_nonfinite_inputs_never_match as fn()),
            ("cheap_filters_precede_stage_reads", cheap_filters_precede_stage_reads as fn()),
            ("runs_bridge_gaps_split_breaks_and_drop_short_runs", runs_bridge_gaps_split_breaks_and_drop_short_runs as fn()),
            ("only_256_marks_are_kept", only_256_marks_are_kept as fn()),
            ("sliced_scan_equals_one_scan", sliced_scan_equals_one_scan as fn()),
            ("fit_uses_key_or_nine_tenths_of_ground_samples", fit_uses_key_or_nine_tenths_of_ground_samples as fn()),
            ("cache_round_trips_and_rejects_incompatible_records", cache_round_trips_and_rejects_incompatible_records as fn()),
            ("shown_under_step_and_text", shown_under_step_and_text as fn()),
            ("sweep_finds_lines_in_slices_and_matches_geometry", sweep_finds_lines_in_slices_and_matches_geometry as fn()),
            ("sweep_discovers_joined_narrow_lines_and_reports_unread", sweep_discovers_joined_narrow_lines_and_reports_unread as fn()),
        ]);
    }
    }
}
