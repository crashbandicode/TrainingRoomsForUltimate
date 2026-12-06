use crate::model::lockon;

use lockon::{ItemHost, Target, Tracker};

#[derive(Debug, PartialEq)]
enum Call {
    Create([f32; 2]),
    Move(u32, [f32; 2]),
    Remove(u32),
}

#[derive(Default)]
struct Field {
    calls: Vec<Call>,
    live: Vec<u32>,
    next: u32,
    full: bool,
}

impl ItemHost for Field {
    type Handle = u32;

    fn owns_live_item(&mut self, item: u32) -> bool {
        self.live.contains(&item)
    }

    fn create_target_item(&mut self, at: [f32; 2]) -> Option<u32> {
        self.calls.push(Call::Create(at));
        if self.full {
            return None;
        }
        self.next += 1;
        self.live.push(self.next);
        Some(self.next)
    }

    fn place_target_item(&mut self, item: u32, at: [f32; 2]) {
        assert!(self.live.contains(&item));
        self.calls.push(Call::Move(item, at));
    }

    fn retire_target_item(&mut self, item: u32) {
        assert!(self.live.contains(&item));
        self.live.retain(|&id| id != item);
        self.calls.push(Call::Remove(item));
    }
}

fn target(key: u64, at: [f32; 2]) -> Option<Target> {
    Some(Target { key, at })
}

#[test]
fn moving_egg_reuses_its_item_and_a_break_replaces_it_once() {
    let mut field = Field::default();
    let mut tracker = Tracker::new();
    tracker.update(1, [target(0, [24., 8.])], |_, _| false, &mut field);
    tracker.update(1, [target(0, [25., 9.])], |_, _| false, &mut field);
    tracker.update(1, [target(1, [30., 9.])], |_, _| false, &mut field);
    tracker.update(1, [target(1, [30., 9.])], |_, _| false, &mut field);
    assert_eq!(
        field.calls,
        [
            Call::Create([24., 8.]),
            Call::Move(1, [24., 8.]),
            Call::Move(1, [25., 9.]),
            Call::Remove(1),
            Call::Create([30., 9.]),
            Call::Move(2, [30., 9.]),
            Call::Move(2, [30., 9.]),
        ],
    );
    assert_eq!(field.live, [2]);
}

#[test]
fn clearing_a_btt_slot_leaves_other_targets_and_stock_items() {
    let mut field = Field {
        live: vec![80],
        ..Field::default()
    };
    let mut tracker = Tracker::new();
    let first = target(0, [22., 5.]);
    let second = target(0, [22., 16.]);
    tracker.update(3, [first, second], |_, _| false, &mut field);
    field.calls.clear();
    tracker.update(3, [None, second], |_, _| false, &mut field);
    assert_eq!(field.calls, [Call::Remove(1), Call::Move(2, [22., 16.])]);
    tracker.update(3, [None, None], |_, _| false, &mut field); // Off or save-state load
    tracker.update(3, [None, None], |_, _| false, &mut field);
    assert_eq!(
        field
            .calls
            .iter()
            .filter(|c| **c == Call::Remove(2))
            .count(),
        1
    );
    assert_eq!(field.live, [80]);
    assert!(tracker.is_empty());
}

#[test]
fn scene_change_never_dereferences_a_handle_from_the_departed_scene() {
    let mut field = Field::default();
    let mut tracker = Tracker::new();
    let spot = target(0, [0., 4.]);
    tracker.update(4, [spot], |_, _| false, &mut field);
    field.calls.clear();
    // The same native ID may now belong to an unrelated object in the new match.
    tracker.update(5, [spot], |_, _| false, &mut field);
    assert_eq!(
        field.calls,
        [Call::Create([0., 4.]), Call::Move(2, [0., 4.])]
    );
}

/// rc.15 target-hurtbox-display review: the helper ids the visualizer leaves out are the tracker's own slots. Training →
/// CSS → Training with ten targets live leaves none stale; a dropped or retired id that an ordinary item reuses is drawn.
#[test]
fn published_helper_ids_follow_the_tracker_slots() {
    let mut field = Field::default();
    let mut tracker: Tracker<u32, 10> = Tracker::new();
    let ten: [Option<Target>; 10] = core::array::from_fn(|i| target(i as u64, [i as f32 * 10., 4.]));
    tracker.update(7, ten, |_, _| false, &mut field);
    let ids = tracker.ids(|&h| h);
    assert_eq!(ids, core::array::from_fn(|i| i as u32 + 1), "ten helpers");
    assert!(lockon::names_helper(&ids, tracker.scene(), 7, 3));
    // Leaving Training: the published set is for scene 7 and names nothing in scene 8, before any update there.
    assert!(!lockon::names_helper(&ids, tracker.scene(), 8, 3), "no stale id across the scene change");
    tracker.update(8, [None; 10], |_, _| false, &mut field);
    assert_eq!(tracker.ids(|&h| h), [0; 10], "the departed scene's slots are gone, none retired natively");
    // An invalid handle is dropped from the set; a retired id reused by an ordinary item isn't a helper.
    tracker.update(8, ten, |_, _| false, &mut field);
    field.live.retain(|&id| id != 11);
    tracker.update(8, ten, |_, _| false, &mut field);
    let ids = tracker.ids(|&h| h);
    assert!(!ids.contains(&11) && ids.contains(&21), "the dead handle 11 left, its slot recreated as 21: {ids:?}");
    let mut retire = ten;
    retire[1] = None;
    tracker.update(8, retire, |_, _| false, &mut field);
    let ids = tracker.ids(|&h| h);
    assert!(!lockon::names_helper(&ids, tracker.scene(), 8, 12) && !lockon::names_helper(&ids, tracker.scene(), 8, 0));
}

#[test]
fn invalid_handle_is_skipped_and_full_manager_retries_without_a_phantom_item() {
    let mut field = Field::default();
    let mut tracker = Tracker::new();
    let spot = target(7, [20., 6.]);
    tracker.update(1, [spot], |_, _| false, &mut field);
    field.live.clear();
    field.calls.clear();
    field.full = true;
    tracker.update(1, [spot], |_, _| false, &mut field);
    assert_eq!(field.calls, [Call::Create([20., 6.])]);
    field.full = false;
    tracker.update(1, [spot], |_, _| false, &mut field);
    assert_eq!(
        field.calls,
        [
            Call::Create([20., 6.]),
            Call::Create([20., 6.]),
            Call::Move(2, [20., 6.]),
        ]
    );
}

#[test]
fn forced_admission_requires_a_bounded_nonempty_slot_stack() {
    assert_eq!(lockon::free_slot_top([0x100, 0x108, 0x120]), Some(0x104));
    for invalid in [
        [0, 0x108, 0x120],
        [0x100, 0x100, 0x120],
        [0x110, 0x108, 0x120],
        [0x100, 0x108, 0x104],
        [0x100, 0x107, 0x120],
    ] {
        assert_eq!(lockon::free_slot_top(invalid), None);
    }
}

#[test]
fn native_damage_is_consumed_only_for_the_matching_live_target() {
    let mut field = Field::default();
    let mut tracker = Tracker::new();
    tracker.update(3, [target(7, [24., 8.]), target(8, [24., 8.])], |_, _| false, &mut field);
    assert!(tracker.item_mut(4, 0, 7).is_none());
    assert!(tracker.item_mut(3, 1, 7).is_none());
    assert_eq!(tracker.item_mut(3, 1, 8).map(|(item, at)| (*item, at)), Some((2, None)));
    tracker.update(3, [target(9, [24., 8.]), target(8, [24., 8.])], |_, _| false, &mut field);
    assert!(tracker.item_mut(3, 0, 7).is_none());
    assert_eq!(tracker.item_mut(3, 0, 9).map(|(item, at)| (*item, at)), Some((3, None)));

    let mut damage = 0.;
    assert!(lockon::take_damage(&mut damage, 20.));
    assert!(!lockon::take_damage(&mut damage, 20.));
    assert!(!lockon::take_damage(&mut damage, f32::NAN));
    assert!(!lockon::take_damage(&mut damage, 0.));
    assert!(lockon::take_damage(&mut damage, 5.));
}

#[test]
fn moving_helper_damage_reads_only_the_latest_assigned_pose_of_the_owned_item() {
    let mut field = Field::default();
    let mut tracker = Tracker::new();
    let scene = 3;
    let key = 7;
    let retry = 8;
    let prior = [3.5, 6.0];
    let end = [4.0, 6.0];
    tracker.update(scene, [target(key, prior), target(key, end)], |_, _| true, &mut field);
    let sample = |tracker: &mut Tracker<u32, 2>, slot, key| {
        tracker.item_mut(scene, slot, key).map(|(item, at)| (*item, at))
    };
    assert_eq!(sample(&mut tracker, 0, key), Some((1, Some(prior))));
    tracker.update(scene, [target(key, end), target(key, end)], |_, _| true, &mut field);
    assert_eq!(sample(&mut tracker, 0, key), Some((1, Some(end))));
    assert_eq!(sample(&mut tracker, 1, key), Some((2, Some(end))));

    // A Retry changes the requested key before the next native item update.
    assert_eq!(sample(&mut tracker, 0, retry), None);
    tracker.update(scene, [target(retry, prior), None], |_, _| true, &mut field);
    assert_eq!(sample(&mut tracker, 0, key), None);
    assert_eq!(sample(&mut tracker, 1, key), None);
    assert_eq!(sample(&mut tracker, 0, retry), Some((3, Some(prior))));
}

#[test]
fn six_sparse_moving_helpers_keep_packed_poses_with_the_owned_native_slots() {
    let mut field = Field::default();
    let mut tracker = Tracker::new();
    let moving = [1, 4, 8, 15, 23, 30];
    let targets: [Option<Target>; 31] = core::array::from_fn(|slot| target(100 + slot as u64, [slot as f32, 4.]));
    let selected = |slot, _| moving.contains(&slot);
    tracker.update(3, targets, selected, &mut field);
    let ids = tracker.ids(|item| *item);
    for (slot, target) in targets.iter().copied().enumerate() {
        let Target { key, at } = target.unwrap();
        assert_eq!(tracker.item_mut(3, slot, key).map(|(item, at)| (*item, at)),
            Some((ids[slot], moving.contains(&slot).then_some(at))));
    }

    // Dropping a low moving slot changes the packed index of every later pose.
    // BTT slot 29 is native helper slot 30 because Eggs owns slot zero.
    let mut next = targets;
    next[1] = None;
    next[30] = target(130, [120., 8.]);
    tracker.update(3, next, selected, &mut field);
    assert!(tracker.item_mut(3, 1, 101).is_none());
    assert_eq!(tracker.item_mut(3, 30, 130).map(|(item, at)| (*item, at)), Some((ids[30], Some([120., 8.]))));

    // Reusing that sparse slot under a new generation retires the prior helper.
    next[30] = target(230, [220., 8.]);
    tracker.update(3, next, selected, &mut field);
    assert!(tracker.item_mut(3, 30, 130).is_none());
    let new_id = tracker.ids(|item| *item)[30];
    assert_ne!(new_id, ids[30]);
    assert_eq!(tracker.item_mut(3, 30, 230).map(|(item, at)| (*item, at)), Some((new_id, Some([220., 8.]))));

    tracker.update(4, next, |_, _| false, &mut field);
    assert!(tracker.item_mut(3, 30, 230).is_none());
    assert_eq!(tracker.item_mut(4, 30, 230).unwrap().1, None);
}

/// rc.15 target-break-area: the lock-on helper's whole native hurt volume lies inside the target picture, so a native hit on
/// it is always a hit that reaches the picture. Measured on exact d6393cb0 (Eden target-hurtbox-d6393cb0-yoga-4): the
/// Sandbag's three parts sit 4.02, 9.88 and 15.68 above its posture per unit of scale and touch at 5.75 per unit of scale.
#[test]
fn the_helpers_hurt_volume_fits_inside_the_picture() {
    let reach = lockon::helper_reach(lockon::HELPER_SCALE, lockon::HELPER_CENTER_HEIGHT);
    assert!(reach <= lockon::PICTURE_RADIUS, "helper reaches {reach} from the target centre, picture {}", lockon::PICTURE_RADIUS);
    // The shipped d6393cb0 helper (scale 0.6, 4 under the centre) reached 8.86: the projectile break outside the picture.
    assert!((lockon::helper_reach(0.6, 4.0) - 8.86).abs() < 0.02);
}

/// Stock Battlefield f49902: native ground correction lifted the Sandbag after a repeated position write.
#[test]
fn a_live_helpers_ground_correction_is_disabled_before_each_target_position_write() {
    let disc_y = 24.024326;
    let commanded_y = disc_y - lockon::HELPER_CENTER_HEIGHT;
    let platform_y = 24.129;
    assert!(lockon::helper_reach(lockon::HELPER_SCALE, disc_y - platform_y) > lockon::PICTURE_RADIUS);
    assert!(lockon::helper_reach(lockon::HELPER_SCALE, disc_y - commanded_y) <= lockon::PICTURE_RADIUS);

    // The host cannot run the game's ground solver. Check the native command contract at the
    // boundary that moves an owned helper; Eden samples the actual posture between writes.
    let runtime = include_str!("../src/runtime/features/lockon.rs");
    let place = runtime.split_once("fn place_target_item").unwrap().1.split_once("fn retire_target_item").unwrap().0;
    let before_move = place.split_once("PostureModule::set_pos").unwrap().0;
    assert!(before_move.contains("GroundModule::set_correct(at,") && before_move.contains("GROUND_CORRECT_KIND_NONE"),
            "a retained helper is still subject to native platform correction");
}

/// Stock 13.0.5 Sandbag damage checks VANISH before its item lottery and born-item effect.
/// The release witness scored zero while the intact target shed an item and streamers.
#[test]
fn btt_target_helpers_disable_the_native_sandbag_lottery_on_the_owned_item() {
    let runtime = include_str!("../src/runtime/features/lockon.rs");
    let create = runtime.split_once("fn create_target_item").unwrap().1.split_once("fn place_target_item").unwrap().0;
    let configure = create.split_once("let accessor = Item::item_module_accessor(item)").unwrap().1
        .split_once("self.owns_live_item(handle)").unwrap().0;
    assert!(configure.contains("native::work_off_flag(at as usize, *ITEM_INSTANCE_WORK_FLAG_VANISH)"),
        "the hidden target can run the stock item lottery and its confetti");
}

#[test]
fn a_native_item_action_rechecks_the_tracker_owner_and_handle() {
    let source = include_str!("../src/runtime/features/lockon.rs");
    let guard = source.split_once("unsafe fn on_target").unwrap().1.split_once("impl ItemHost").unwrap().0;
    assert!(guard.contains("self.current_item_host() && item.live() && self.current_item_host()"));
    let writes = source.split_once("fn place_target_item(").unwrap().1.split_once("fn wanted(").unwrap().0;
    for action in ["TeamModule::set_team(", "TeamModule::set_hit_team(", "JostleModule::set_status(",
        "GroundModule::set_correct(", "PostureModule::set_pos(", "KineticModule::clear_speed_all(",
        "VisibilityModule::set_whole(", "EffectModule::set_whole(", "ShadowModule::set_draw_status(", "native::item_remove("] {
        let line = writes.lines().find(|line| line.contains(action)).unwrap();
        assert!(line.contains("self.on_target(item,"), "{action} bypasses owner and handle");
    }
    assert!(source.contains("if HELPER_OWNER.load(Ordering::Acquire) != origin.serial()"));
}
