lib_unit_tests! {
use super::*;

#[test]
fn a_partial_trace_preserves_the_selected_stock_attack_write() {
    // Samus up smash clears slot 2 between writes. Palutena neutral air rewrites it in place.
    for (kind, motion, literal, early, late) in [
        (3, 0xa5598d745, 0xda9f7f6cd78b, 15, 19),
        (0x36, 0xc3a4e2597, 0x868cf2f765f4, 5, 24),
    ] {
        let source = crate::model::trace_hit::Source { object: 1, accessor: 8, epoch: 1 };
        let writes_at = |frames: [f32; 2]| {
            let mut writes = crate::model::trace_hit::Writes::new();
            frames.map(|frame| {
                let mut hit = pill(1, 2, literal);
                hit.key = TraceKey { kind, motion, slot: 2, part: 0,
                    line: literal | (u64::from((frame * 16.0).round() as u16 + 1) << 48), ..hit.key };
                hit.execution = writes.observe(source, motion, frame);
                writes.put(source, hit.key, hit.execution);
                hit.key = writes.get(source, 2, 0, motion, hit.execution).unwrap();
                hit
            })
        };
        let recorded = writes_at([early as f32, late as f32]);
        let live = writes_at([early as f32 + 0.3125, late as f32 + 0.6875]);
        for selected in 0..2 {
            let mut take = TraceTake::new(1, 1).unwrap();
            assert!(take.push(Some(pose(0.0, 1)), 1, 0.0, &[recorded[selected]]));
            assert!(take.finish());
            let mut cursor = TraceCursor::default();
            cursor.seek(&take, 0);
            let (_, rule) = cursor.focused_keys(&take).unwrap();
            assert!(rule.matches(live[selected].key));
            assert!(!rule.matches(live[1 - selected].key), "kind {kind}, selected write {selected}");
        }
    }
}

#[test]
fn selected_hit_callout_clearance_uses_the_whole_orb_and_label() {
    let low = callout([-205.0, -193.0], 84.0);
    assert!(low.label[1] > low.leader[3][1]);
    assert!(low.leader[0][1] > -193.0 + 84.0);

    let high = callout([820.0, 320.0], 78.0);
    assert!(high.label[1] < high.leader[3][1]);
    assert!(high.leader[0][1] < 320.0 - 78.0);
    assert!(high.label[0] + TRACE_CALLOUT_WIDTH / 2.0 <= 960.0);

    for y in [-280.0, -240.0, -200.0, 0.0, 440.0] {
        let place = callout([-930.0, y], 75.0);
        assert!(place.label[1] - TRACE_CALLOUT_HEIGHT / 2.0 >= PANEL_TOP);
        assert!(place.label[1] + TRACE_CALLOUT_HEIGHT / 2.0 <= 540.0);
        assert!(place.label[0] - TRACE_CALLOUT_WIDTH / 2.0 >= -960.0);
        assert!(place.leader.iter().all(|point| point[1] - 4.0 > PANEL_TOP));
    }
}

#[test]
fn repeated_visible_samples_only_flag_a_slot_when_distinct_hits_share_it() {
    let mut take = TraceTake::new(6, 6).unwrap();
    let body = pill(1, 0, 99);
    let other_slot = pill(1, 1, 100);
    assert!(take.push(Some(pose(2.0, 4)), 1, 4.0, &[body, other_slot]));
    assert!(take.push(Some(pose(2.0, 5)), 1, 4.0, &[body, other_slot]));
    assert!(take.finish());
    assert!(!take.slot_collision(0));
    assert!(!take.slot_collision(1));

    let mut another = TraceTake::new(6, 6).unwrap();
    let projectile = TraceHit { key: TraceKey { kind: -79, ..body.key }, ..pill(2, 0, 17) };
    assert!(another.push(Some(pose(2.0, 4)), 1, 4.0, &[body, other_slot]));
    assert!(another.push(Some(pose(2.0, 5)), 1, 4.0, &[projectile]));
    assert!(another.finish());
    assert!(another.slot_collision(0));
    assert!(!another.slot_collision(1));
}

#[test]
fn framing_accounts_for_pose_feet_and_both_ends_of_a_capsule() {
    let mut bounds = PreviewBounds::new([0.0, -12.0, 0.0]);
    bounds.include_capsule([-8.0, -13.0, 0.0], [8.0, 20.0, 0.0], 2.0);
    bounds.include_capsule([0.0, 12.0, 0.0], [12.0, 28.0, 0.0], 3.0);
    let project = |[x, y, _]: [f32; 3]| Some([x * 10.0, y * 10.0 - 240.0]);
    let (shift, fits) = bounds.camera_shift([40.0, 40.0], project).unwrap();
    assert!(fits && shift[1] < 0.0 && shift[2] == 0.0, "{shift:?}");
    let [low, high] = bounds.projected(shift, &project).unwrap();
    assert!(low[1] >= PREVIEW_BOTTOM && high[1] <= PREVIEW_TOP);
}

#[test]
fn framing_fits_a_remote_tall_capsule_with_depth_when_projection_supports_it() {
    let mut bounds = PreviewBounds::new([-25.0, 0.0, 0.0]);
    bounds.include_capsule([-24.0, 0.0, 0.0], [-22.0, 18.0, 0.0], 3.0);
    bounds.include_capsule([68.0, 55.0, 6.0], [72.0, 167.0, 6.0], 7.0);
    let project = |[x, y, z]: [f32; 3]| {
        let depth = 40.0 - z;
        (depth > 1.0).then(|| [x * 720.0 / depth, y * 720.0 / depth])
    };
    let (shift, fits) = bounds.camera_shift([40.0, 40.0], project).unwrap();
    assert!(fits && shift[2] > 0.0, "{shift:?}");
    let [low, high] = bounds.projected(shift, &project).unwrap();
    assert!(low[0] >= -PREVIEW_SIDE && high[0] <= PREVIEW_SIDE);
    assert!(low[1] >= PREVIEW_BOTTOM && high[1] <= PREVIEW_TOP);
}

#[test]
fn framing_magnifies_a_compact_pose_at_training_fixed_depth() {
    let mut bounds = PreviewBounds::new([-35.0, 0.0, 0.0]);
    bounds.include_capsule([-36.0, 0.0, 0.0], [-26.0, 13.0, 0.0], 2.0);
    bounds.include_capsule([-27.0, 7.0, 0.0], [-18.0, 7.0, 0.0], 2.0);
    let project = |[x, y, z]: [f32; 3]| {
        let depth = 6000.0 - z;
        (depth > 1.0).then(|| [x * 12_400.0 / depth, (y - 130.0) * 12_400.0 / depth])
    };
    let (shift, fits) = bounds.camera_shift([6000.0, 6000.0], project).unwrap();
    assert!(fits && shift[2] < -4500.0, "{shift:?}");
    let [low, high] = bounds.projected(shift, &project).unwrap();
    assert!(high[1] - low[1] >= 300.0 && low[1] >= PREVIEW_BOTTOM && high[1] <= PREVIEW_TOP);
}

#[test]
fn framing_unzooms_from_a_nearby_pose_to_keep_a_remote_thunder_capsule() {
    let mut bounds = PreviewBounds::new([-24.0, 0.0, 0.0]);
    bounds.include_capsule([-24.0, 0.0, 0.0], [-22.0, 18.0, 0.0], 3.0);
    bounds.include_capsule([68.0, 55.0, 6.0], [72.0, 167.0, 6.0], 7.0);
    let project = |[x, y, z]: [f32; 3]| {
        let depth = 600.0 - z;
        (depth > 1.0).then(|| [x * 12_400.0 / depth, y * 12_400.0 / depth])
    };
    let (shift, fits) = bounds.camera_shift([600.0, 6000.0], project).unwrap();
    assert!(fits && shift[2] > 1000.0, "{shift:?}");
    let [low, high] = bounds.projected(shift, &project).unwrap();
    assert!(low[0] >= -PREVIEW_SIDE && high[0] <= PREVIEW_SIDE);
    assert!(low[1] >= PREVIEW_BOTTOM && high[1] <= PREVIEW_TOP);
}

#[test]
fn framing_preserves_an_already_useful_review_pose() {
    let mut bounds = PreviewBounds::new([0.0, 0.0, 0.0]);
    bounds.include_capsule([-6.0, 0.0, 0.0], [6.0, 14.0, 0.0], 1.5);
    let project = |[x, y, z]: [f32; 3]| {
        let depth = 600.0 - z;
        (depth > 1.0).then(|| [x * 12_400.0 / depth + 8.0, (y - 7.0) * 12_400.0 / depth + 153.0])
    };
    assert_eq!(bounds.camera_shift([600.0, 6000.0], project), Some(([0.0; 3], true)));
}

#[test]
fn fixed_camera_uses_rendered_extent_when_world_z_does_not_predict_zoom() {
    let mut bounds = PreviewBounds::new([0.0, 0.0, 0.0]);
    bounds.include_capsule([0.0, 0.0, 0.0], [18.0, 13.0, 0.0], 2.0);
    let project = |[x, y, _]: [f32; 3]| Some([2.0 * x, 2.0 * y + 140.0]);
    let (shift, _) = bounds.camera_shift([6000.0, 6000.0], project).unwrap();
    assert!((300.0..800.0).contains(&(6000.0 + shift[2])), "{shift:?}");
}

#[test]
fn framing_does_not_invent_zoom_from_a_depth_invariant_projection() {
    let mut bounds = PreviewBounds::new([0.0, 0.0, 0.0]);
    bounds.include_capsule([0.0, 0.0, 0.0], [0.0, 100.0, 0.0], 2.0);
    let (shift, fits) = bounds.camera_shift([40.0, 40.0], |[x, y, _]| Some([x * 10.0, y * 10.0])).unwrap();
    assert!(!fits && shift[2] == 0.0, "{shift:?}");
    assert!(bounds.camera_shift([40.0, 40.0], |_| None).is_none());
}

fn pose(x: f32, frame: u32) -> TracePose {
    TracePose { at: [x, 2.0], kind: 8, facing: 1.0, motion: [33, frame] }
}

fn pill(object: u32, slot: u8, line: u64) -> TraceHit {
    TraceHit {
        key: TraceKey { kind: 8, motion: 33, slot, part: 0, ordinal: 1, line: (1 << 48) | line },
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
fn numbering_uses_the_occurrence_and_ignores_fractional_frame_and_execution() {
    let early = pill(1, 0, 99);
    let mut late = with_write_frame(early, 2);
    late.execution = 2;
    let mut take = TraceTake::new(3, 8).unwrap();
    assert!(take.push(Some(pose(0.0, 1)), 1, 0.0, &[early]));
    assert!(take.push(Some(pose(0.0, 2)), 1, 0.0, &[late]));
    assert!(take.finish());
    assert_eq!(take.frame_hits(0)[0].raw.selection(), early.key.without_write_frame());
    assert_eq!(take.frame_hits(1)[0].raw.selection(), late.key.without_write_frame());
    assert_eq!(take.hitboxes(0).next().unwrap().0, take.hitboxes(1).next().unwrap().0);

    late.execution = 1;
    late.key.ordinal = 2;
    let mut take = TraceTake::new(3, 8).unwrap();
    assert!(take.push(Some(pose(0.0, 1)), 1, 0.0, &[early]));
    assert!(take.push(Some(pose(0.0, 2)), 1, 0.0, &[late]));
    assert!(take.finish());
    assert_eq!(take.frame_hits(0)[0].raw.selection(), early.key.selection());
    assert_eq!(take.frame_hits(1)[0].raw.selection(), late.key.selection());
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
    let mut late = with_write_frame(early, 2);
    late.key.ordinal = 2;
    let another = TraceHit { object: 3, ..early };
    let another_late = TraceHit { object: 3, execution: 2, ..late };
    let mut take = TraceTake::new(1, 8).unwrap();
    assert!(take.push(Some(pose(0.0, 1)), 1, 0.0, &[another_late, early, another, late]));
    assert!(take.finish());
    let hits = take.frame_hits(0);
    assert_eq!(hits[0].id, hits[3].id);
    assert_eq!(hits[1].id, hits[2].id);
    assert_ne!(hits[0].id, hits[1].id);
    assert_eq!((hits[0].raw.selection(), hits[1].raw.selection()), (late.key.selection(), early.key.selection()));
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

fn review_entries() -> [crate::model::btt::CourseSelection; 2] {
    use crate::model::btt::CourseSelection;
    [
        CourseSelection { key: pill(1, 0, 98).key.selection(), number: 0 },
        CourseSelection { key: pill(2, 3, 99).key.selection(), number: 14 },
    ]
}

#[test]
fn review_selected_browsing_and_removal_work_on_an_empty_frame() {
    let mut take = TraceTake::new(2, 1).unwrap();
    assert!(take.push(Some(pose(0.0, 1)), 1, 0.0, &[pill(1, 0, 98)]));
    assert!(take.push(None, 0, 0.0, &[]));
    assert!(take.finish());
    let mut frame = TraceCursor::default();
    frame.seek(&take, 1);
    assert!(frame.focused_keys(&take).is_none());

    let entries = review_entries();
    let mut review = ReviewSelection::default();
    assert!(!review.editing());
    review.browse(&entries, 1);
    assert!(review.editing());
    assert_eq!(review.focused(&entries), Some(entries[0]));
    review.browse(&entries, 1);
    assert_eq!(review.focused(&entries), Some(entries[1]));
    assert_eq!(review.remove(&entries), Some(entries[1].key));
    assert_eq!(review.focused(&entries[..1]), Some(entries[0]));
    review.browse(&entries, 1);
    assert_eq!(review.focused(&entries), Some(entries[0]));
    review.browse(&entries, -1);
    assert_eq!(review.focused(&entries), Some(entries[1]));
    review.frame_focus();
    assert_eq!(review.focused(&entries), None);
    assert_eq!((frame.frame, frame.focus), (1, None));
}

#[test]
fn review_clear_all_needs_two_presses_and_cancels_on_other_actions() {
    let entries = review_entries();
    let mut review = ReviewSelection::default();

    assert!(!review.clear(&[]));
    assert!(!review.clear_armed());
    assert!(!review.clear(&entries));
    assert!(review.clear_armed());
    review.interrupt_clear();
    assert!(!review.clear_armed());
    assert!(!review.clear(&entries));
    review.browse(&entries, -1);
    assert!(!review.clear_armed());
    assert_eq!(review.focused(&entries), Some(entries[1]));

    assert!(!review.clear(&entries));
    assert!(review.clear(&entries));
    assert!(!review.clear_armed());
    assert!(!review.clear(&[]));
}
}
