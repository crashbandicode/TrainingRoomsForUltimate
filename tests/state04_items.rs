//! SPEC-state-04 (as the fork's item engine does it): the item of a snapshot's choice, the source fighter
//! it needs, the turnip face override and the timers rule.

// rc.9 coverage: this file's cases run as one table (`case_table`, docs/COVERAGE-rc9.md).
use crate::model;

#[path = "../src/runtime/features/state_restore/turnip.rs"]
mod turnip;

use model::state::held_item::HeldItem;
use model::state::ids::{Table, C};
use model::state::items::{self, Restore, Timers, Turnip};

fn state04_snapshot_precedence() {
    let item = HeldItem::Item { choice: 25, variation: 7, lifetime: 100, lifetime_max: 600, fuse: -1, fuse_max: -1 };
    match items::restore_for(&item) {
        Restore::Grant { spec, variation, timers } => {
            assert_eq!(spec.turnip, Some(Turnip::Peach));
            assert_eq!(variation, 7);
            assert_eq!(timers, Timers { lifetime: 100, lifetime_max: 600, fuse: -1, fuse_max: -1 });
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(items::restore_for(&HeldItem::Empty), Restore::Clear);
    assert_eq!(items::restore_for(&HeldItem::Unsupported), Restore::Nothing);
    // A snapshot that fails validation grants nothing.
    let bad = HeldItem::Item { choice: 11, variation: 3, lifetime: 0, lifetime_max: 0, fuse: -1, fuse_max: -1 };
    assert_eq!(items::restore_for(&bad), Restore::Nothing);
    // No snapshot at all (a save without one) means no item is applied: there is nothing to call.
}

fn state04_face_probability_hooks() {
    // 58.0 for the chosen face, 0.0 for every other, pass-through when nothing is set.
    for n in 1..=8u8 {
        assert_eq!(items::face_probability(n, None), None);
        for face in 1..=8u32 {
            let p = items::face_probability(n, Some(face)).unwrap();
            assert_eq!(p, if face == u32::from(n) { 58.0 } else { 0.0 });
        }
    }
    // The chosen face is the snapshot's variation plus one.
    assert_eq!(items::turnip_face(0), 1);
    assert_eq!(items::turnip_face(7), 8);
}

fn native_turnip_override_falls_through_when_its_grant_leaves_practice() {
    use model::scene::{session::PracticeClock, Scene};

    let clock = PracticeClock::new();
    let selected = turnip::Override::new();
    let open = || {
        clock.sample(clock.observe(), Some(Scene::Training), true, true);
        clock.current().unwrap()
    };
    let a = open();
    let outer = selected.enter(&clock, a, 4).unwrap();
    let stock_calls = std::cell::Cell::new(0);
    let poll = |origin, n| selected.probability(&clock, origin, n, || {
        stock_calls.set(stock_calls.get() + 1);
        12.5
    });
    assert_eq!(poll(Some(a), 4), 58.0);
    assert_eq!(poll(Some(a), 8), 0.0);

    let early_exit = || -> Result<(), ()> {
        let _inner = selected.enter(&clock, a, 8).unwrap();
        assert_eq!(poll(Some(a), 8), 58.0);
        assert_eq!(poll(Some(a), 4), 0.0);
        Err(())
    };
    assert_eq!(early_exit(), Err(()));
    assert_eq!(poll(Some(a), 4), 58.0);

    // Native eligibility can fail while the clock still remembers A.
    assert_eq!(poll(None, 4), 12.5);
    assert_eq!(stock_calls.get(), 1);
    let retirement = clock.player_destroyed().unwrap();
    assert_eq!(poll(None, 4), 12.5);
    clock.finish(retirement);

    let b = open();
    assert_ne!(a, b);
    assert_eq!(poll(Some(b), 4), 12.5);
    assert!(selected.enter(&clock, a, 6).is_none());
    let next = selected.enter(&clock, b, 2).unwrap();
    drop(outer);
    assert_eq!(poll(Some(b), 2), 58.0);
    assert_eq!(poll(Some(a), 2), 12.5);
    drop(next);
    assert_eq!(poll(Some(b), 2), 12.5);
    assert_eq!(stock_calls.get(), 5);

    let source = include_str!("../src/runtime/features/state_restore.rs");
    assert!(source.contains("scene::receipt().filter(|&owner| super::states::origin_live(owner))"));
    assert!(source.contains("TURNIP_CHOSEN.probability(&scene::PRACTICE, origin, $n, || call_original!())"));
}

fn state04_choice_of_a_held_item() {
    let ids = Table::sequential(5000);
    let kind_of = |c: C| ids.get(c);
    // Link's Remote Bomb with variation 0 is choice 11; a kind nobody lists is none.
    assert_eq!(items::choice_of(ids.get(C::ItemLinkBomb), 0, kind_of), Some(11));
    assert_eq!(items::choice_of(ids.get(C::ItemGyro), 5, kind_of), Some(29), "R.O.B.'s gyro keeps its colour");
    assert_eq!(items::choice_of(ids.get(C::ItemGyro), 9, kind_of), None);
    assert_eq!(items::choice_of(1, 0, kind_of), None);
    // A turnip with the winky face (5) is the Daisy winky choice (3).
    assert_eq!(items::choice_of(ids.get(C::ItemDaisyTurnip), 5, kind_of), Some(3));
}

/// rc.13 (the operator: "Wario's bike should be one of the character items we can spawn"): the bike is appended as choice 38,
/// so every saved choice keeps its index; it needs Wario's data; every list of the grid agrees on 39.
fn state04_wario_bike() {
    let ids = Table::sequential(5000);
    let spec = items::spec_for(38).expect("choice 38");
    assert_eq!((spec.kind, spec.source, spec.turnip), (C::ItemWarioBike, Some(C::KindWario), None));
    assert_eq!(items::choice_of(ids.get(C::ItemWarioBike), 0, |c: C| ids.get(c)), Some(38));
    assert_eq!(items::spec_for(37).map(|s| s.kind), Some(C::ItemYoungBomb), "Young Link keeps choice 37");
    assert_eq!(model::state::held_item::ITEM_NAMES[38], "Wario: Bike");
    assert_eq!(model::catalog::ITEMS, model::state::held_item::ITEM_NAMES);
    // The carried engine copy (`src/model/items/character_items.rs`, not in this crate) is the same list.
    let carried = include_str!("../src/model/items/character_items.rs");
    assert!(carried.contains("pub const ITEM_NAMES: [&str; 39]") && carried.contains("\"Wario: Bike\""));
    assert_eq!(model::menu::grid::ITEM_TILES, 39);
}

/// rc.9: this module's cases in one table. Each case runs on its own thread, as the test harness ran it.
#[test]
fn case_table() {
    crate::test_table::run(&[
        ("state04_snapshot_precedence", state04_snapshot_precedence as fn()),
        ("state04_face_probability_hooks", state04_face_probability_hooks as fn()),
        ("native_turnip_override_falls_through_when_its_grant_leaves_practice", native_turnip_override_falls_through_when_its_grant_leaves_practice as fn()),
        ("state04_choice_of_a_held_item", state04_choice_of_a_held_item as fn()),
        ("state04_wario_bike", state04_wario_bike as fn()),
    ]);
}
