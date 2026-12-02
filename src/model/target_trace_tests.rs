lib_unit_tests! {
use super::*;

#[test]
fn the_selected_hit_label_clears_the_timeline_on_a_grounded_jab() {
    // Pikachu's jab in the 86352d2ed Training take sat just above the panel.
    assert_eq!(callout_direction(-200.0), 1.0);
    assert_eq!(callout_direction(400.0), -1.0);
}

fn pose(x: f32, frame: u32) -> TracePose {
    TracePose { at: [x, 2.0], kind: 8, facing: 1.0, motion: [33, frame] }
}

fn pill(object: u32, slot: u8, line: u64) -> TraceHit {
    TraceHit {
        key: TraceKey { kind: 8, motion: 33, slot, part: 0, line: (1 << 48) | line },
        object,
        execution: 1,
        pill: Hit([5.0, 8.0, 9.0], [7.0, 10.0, 11.0], 3.0, 12.0),
        rehit: 0,
        motion_frame: 0.0,
        stopped: false,
    }
}

fn with_write_frame(mut hit: TraceHit, stamp: u16) -> TraceHit {
    hit.key.line = hit.key.without_write_frame().line | (u64::from(stamp) << 48);
    hit
}

#[test]
fn no_attack_and_unavailable_tick_have_distinct_frames() {
    let mut take = TraceTake::new(8, 8).unwrap();
    assert!(take.push(None, 0, 0.0, &[]));
    assert!(take.push(Some(pose(2.0, 3)), 1, 4.0, &[]));
    let hit = pill(1, 0, 99);
    assert!(take.push(Some(pose(2.0, 4)), 1, 4.0, &[hit]));
    assert!(take.finish());
    assert_eq!(take.activity(0), None);
    assert_eq!(take.activity(1), Some(false));
    assert_eq!(take.activity(2), Some(true));
    assert_eq!(take.activity(3), None);
    assert_eq!(take.hitboxes(0).count(), 0);
    assert_eq!(take.hitboxes(2).next().unwrap().1, hit.key);
    assert_eq!(take.anchor(), take.pose(1));
    assert_eq!(take.pose(2), Some(pose(2.0, 4)));
}

#[test]
fn geometry_tracks_the_held_root_in_three_dimensions() {
    let mut take = TraceTake::new(1, 8).unwrap();
    assert!(take.push(Some(pose(2.0, 3)), 1, 4.0, &[pill(1, 2, 99)]));
    assert!(take.finish());
    let (id, _, relative) = take.hitboxes(0).next().unwrap();
    assert_eq!(id, 2);
    assert_eq!(translate(relative, [10.0, 20.0, 30.0]),
        Hit([13.0, 26.0, 35.0], [15.0, 28.0, 37.0], 3.0, 12.0));
}

#[test]
fn display_numbers_keep_native_slots_and_split_rewrites() {
    let mut take = TraceTake::new(2, 8).unwrap();
    let early = pill(1, 0, 99);
    let late = pill(1, 0, 100);
    let article = pill(2, 1, 104);
    let another = TraceHit { object: 3, ..article };
    assert!(take.push(Some(pose(0.0, 1)), 1, 0.0, &[early, article, another]));
    assert!(take.push(Some(pose(0.0, 2)), 1, 0.0, &[late, pill(1, 1, 101)]));
    assert!(take.finish());
    let ids = |at| take.hitboxes(at).map(|(id, _, _)| id).collect::<Vec<_>>();
    assert_eq!(ids(0)[0], 0);
    assert_eq!(ids(0)[1], ids(0)[2]);
    assert_ne!(ids(0)[1], 1);
    assert_ne!(ids(1)[0], 0);
    assert_eq!(ids(1)[1], 1);
    assert_ne!(ids(1)[0], ids(0)[1]);
}

#[test]
fn identical_literals_use_the_write_frame_only_when_repeated_in_one_motion_run() {
    let early = pill(1, 0, 99);
    let mut late = with_write_frame(early, 2);
    late.execution = 2;
    let mut take = TraceTake::new(3, 8).unwrap();
    assert!(take.push(Some(pose(0.0, 1)), 1, 0.0, &[early]));
    assert!(take.push(Some(pose(0.0, 2)), 1, 0.0, &[late]));
    assert!(take.finish());
    assert_eq!(take.frame_hits(0)[0].selection(), early.key.without_write_frame());
    assert_eq!(take.frame_hits(1)[0].selection(), late.key.without_write_frame());
    assert_eq!(take.hitboxes(0).next().unwrap().0, take.hitboxes(1).next().unwrap().0);

    late.execution = 1;
    let mut take = TraceTake::new(3, 8).unwrap();
    assert!(take.push(Some(pose(0.0, 1)), 1, 0.0, &[early]));
    assert!(take.push(Some(pose(0.0, 2)), 1, 0.0, &[late]));
    assert!(take.finish());
    assert_eq!(take.frame_hits(0)[0].selection(), early.key);
    assert_eq!(take.frame_hits(1)[0].selection(), late.key);
    assert_ne!(take.hitboxes(0).next().unwrap().0, take.hitboxes(1).next().unwrap().0);
}

#[test]
fn capacity_retains_complete_prefix() {
    let mut take = TraceTake::new(3, 1).unwrap();
    let hit = pill(1, 2, 99);
    assert!(take.push(Some(pose(0.0, 1)), 1, 0.0, &[hit]));
    assert!(!take.push(Some(pose(0.0, 2)), 1, 0.0, &[hit]));
    assert!(take.finish());
    assert_eq!(take.len(), 1);
    assert_eq!(take.hitboxes(0).next().unwrap().1, hit.key);
}

#[test]
fn seeking_skips_no_frames_and_focus_changes_only_between_present_ids() {
    let mut take = TraceTake::new(3, 8).unwrap();
    let hits = [pill(1, 0, 98), pill(1, 1, 99)];
    assert!(take.push(Some(pose(0.0, 1)), 1, 0.0, &hits));
    assert!(take.push(None, 0, 0.0, &[]));
    assert!(take.push(Some(pose(0.0, 3)), 1, 0.0, &hits[1..]));
    assert!(take.finish());
    let mut editor = TraceCursor::default();
    editor.seek(&take, 0);
    assert_eq!(editor.focus, Some(0));
    editor.browse(&take, 1);
    assert_eq!(editor.focus, Some(1));
    assert_eq!(editor.focused_keys(&take), Some((hits[1].key, hits[1].key.without_write_frame())));
    editor.browse(&take, 1);
    assert_eq!(editor.focus, Some(0));
    editor.seek(&take, 1);
    assert_eq!((editor.frame, editor.focus), (1, None));
    editor.seek(&take, 100);
    assert_eq!((editor.frame, editor.focus), (2, Some(1)));
    editor.seek(&take, -100);
    assert_eq!((editor.frame, editor.focus), (0, Some(1)));
}

#[test]
fn qualification_uses_each_source_run_and_preserves_same_write_across_objects() {
    let early = pill(2, 0, 99);
    let late = with_write_frame(early, 2);
    let another = TraceHit { object: 3, ..early };
    let another_late = TraceHit { object: 3, execution: 2, ..late };
    let mut take = TraceTake::new(1, 8).unwrap();
    assert!(take.push(Some(pose(0.0, 1)), 1, 0.0, &[another_late, early, another, late]));
    assert!(take.finish());
    let hits = take.frame_hits(0);
    assert_eq!(hits[0].id, hits[3].id);
    assert_eq!(hits[1].id, hits[2].id);
    assert_ne!(hits[0].id, hits[1].id);
    assert_eq!((hits[0].selection(), hits[1].selection()), (late.key, early.key));
}

#[test]
fn resolves_a_full_hit_budget_and_reserves_original_body_slots() {
    let mut take = TraceTake::new(8192, 8192).unwrap();
    for line in (0..8192).rev() {
        assert!(take.push(Some(pose(0.0, 1)), 1, 0.0, &[pill(if line == 0 { 1 } else { 2 }, 3, line)]));
    }
    assert!(take.finish());
    for frame in 0..8191 {
        let (id, key, _) = take.hitboxes(frame).next().unwrap();
        assert_eq!(usize::from(id), frame + 8);
        assert_eq!(key.without_write_frame().line, 8191 - frame as u64);
    }
    assert_eq!(take.hitboxes(8191).next().unwrap().0, 3);
}
}
