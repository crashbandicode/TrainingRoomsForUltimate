//! SPEC-state-02: which fields each fighter's charge lives in, what a Save reads and what a Load writes
//! and shows (host tests; the planned names are the spec's §9 rows).

// rc.9 coverage: this file's cases run as one table (`case_table`, docs/COVERAGE-rc9.md).
use crate::model;

use std::collections::HashMap;

use model::state::charge::{self, Joint, Op, Step, Work};
use model::state::ids::{Table, C};
use model::state::record::{Charge, Robin};

/// Every constant is `1000 + index`, so a work id is its own key in the mock.
fn ids() -> Table {
    Table::sequential(1000)
}

#[derive(Default)]
struct Mock {
    ints: HashMap<i32, i32>,
    floats: HashMap<i32, f32>,
    flags: HashMap<i32, bool>,
}

impl Work for Mock {
    fn get_int(&self, id: i32) -> i32 {
        self.ints.get(&id).copied().unwrap_or(-12345)
    }
    fn get_float(&self, id: i32) -> f32 {
        self.floats.get(&id).copied().unwrap_or(-1.5)
    }
    fn get_flag(&self, id: i32) -> bool {
        self.flags.get(&id).copied().unwrap_or(false)
    }
}

fn kind(c: C) -> i32 {
    ids().get(c)
}

fn id(c: C) -> i32 {
    ids().get(c)
}

fn steps(kind_c: C, charge: &Charge) -> Vec<Step> {
    charge::plan_write(&ids(), kind(kind_c), charge).iter().collect()
}

fn state02_read_table_per_kind() {
    let ids = ids();
    let mut work = Mock::default();
    work.ints.insert(id(C::SamusShotCount), 112);
    work.ints.insert(id(C::MewtwoCharge), 40);
    work.ints.insert(id(C::MewtwoPrevCharge), 120);
    work.flags.insert(id(C::MewtwoHad), true);
    work.floats.insert(id(C::RobGyro), 90.0);
    work.floats.insert(id(C::RobBeam), 1.0);
    work.floats.insert(id(C::RobBurner), 2.0);
    let samus = charge::read(&ids, kind(C::KindSamus), &work);
    assert_eq!(samus, Charge { int_x: Some(112), ..Charge::default() });
    let mewtwo = charge::read(&ids, kind(C::KindMewtwo), &work);
    assert_eq!((mewtwo.int_x, mewtwo.int_y, mewtwo.has_charge), (Some(40), Some(120), Some(true)));
    let rob = charge::read(&ids, kind(C::KindRob), &work);
    assert_eq!((rob.float_x, rob.float_y, rob.float_z), (Some(1.0), Some(90.0), Some(2.0)));
    // Every other kind reads nothing.
    assert_eq!(charge::read(&ids, kind(C::KindMario) + 5000, &work), Charge::default());
    assert!(!charge::has_entry(&ids, 7));
    // Dark Samus shares Samus's field; Robin reads eight values.
    assert_eq!(charge::read(&ids, kind(C::KindSamusD), &work).int_x, Some(112));
    work.ints.insert(id(C::RobinThunderKind), 3);
    work.floats.insert(id(C::RobinRed), 0.5);
    work.flags.insert(id(C::RobinLevinOn), true);
    let robin = charge::read(&ids, kind(C::KindRobin), &work).robin.unwrap();
    assert_eq!((robin.thunder_kind, robin.red_book, robin.has_levin), (3, 0.5, true));
}

fn state02_sheik_needle_groups() {
    assert_eq!(charge::sheik_group(6), "group_main_default");
    assert_eq!(charge::sheik_group(5), "group_main_5");
    assert_eq!(charge::sheik_group(1), "group_main_1");
    assert_eq!(charge::sheik_group(0), "group_main_0");
    assert_eq!(charge::sheik_group(9), "group_main_0");
    let plan = steps(C::KindSheik, &Charge { int_x: Some(6), ..Charge::default() });
    assert!(plan.contains(&Step::SheikNeedles(6)));
    assert!(plan.contains(&Step::Visual(Op::ChargeMax)), "6 needles show the flash");
    assert!(!steps(C::KindSheik, &Charge { int_x: Some(5), ..Charge::default() }).contains(&Step::Visual(Op::ChargeMax)));
}

fn state02_robin_tomes() {
    let robin = Robin { thunder_kind: 3, yellow_book: 7, red_book: 2.5, green_book: 6, purple_book: 5, levin_charge: 4, levin_recharge: 9, has_levin: true };
    let plan = steps(C::KindRobin, &Charge { robin: Some(robin), ..Charge::default() });
    assert_eq!(plan.iter().filter(|s| matches!(s, Step::SetInt(..) | Step::SetFloat(..) | Step::SetFlag(..))).count(), 8);
    assert!(plan.contains(&Step::SetFloat(C::RobinRed, 2.5)));
    // Thoron: the flash and the unlimited follow effect on handl.
    assert!(plan.contains(&Step::Visual(Op::ChargeMax)));
    assert!(plan.iter().any(|s| matches!(s, Step::Visual(Op::Follow { effect: "reflet_thunder_max", joint: Joint::Name("handl"), lifetime: -1, .. }))));
    let other = steps(C::KindRobin, &Charge { robin: Some(Robin { thunder_kind: 2, ..robin }), ..Charge::default() });
    assert!(!other.contains(&Step::Visual(Op::ChargeMax)));
}

fn state02_incineroar_revenge() {
    let plan = steps(C::KindIncineroar, &Charge { has_charge: Some(true), float_x: Some(50.0), ..Charge::default() });
    assert!(plan.contains(&Step::SetFlag(C::IncineroarIsRevenge, true)));
    assert!(plan.contains(&Step::SetInt(C::IncineroarRevengeTimer, 3500)), "a fresh full timer");
    assert_eq!(plan.iter().filter(|s| matches!(s, Step::RevengeAura(_))).count(), 5);
    let off = steps(C::KindIncineroar, &Charge { has_charge: Some(false), ..Charge::default() });
    assert!(!off.iter().any(|s| matches!(s, Step::RevengeAura(_) | Step::SetInt(C::IncineroarRevengeTimer, _))));
}

/// Piranha Plant (buffs-f3): a restored count below 75 removes a full charge's flash and smoke (as the game's own reset
/// does: remove_common, then the stored handle's effect); at 75 an older smoke is killed before the new one is made.
fn state02_piranha_visuals() {
    let kill = Step::Visual(Op::Kill(C::PiranhaEffectHandle));
    let below = steps(C::KindPiranha, &Charge { int_x: Some(40), ..Charge::default() });
    assert_eq!(below, [Step::SetInt(C::PiranhaCount, 40), Step::Visual(Op::RemoveChargeMax), kill]);
    let full = steps(C::KindPiranha, &Charge { int_x: Some(75), ..Charge::default() });
    assert_eq!(full[..3], [Step::SetInt(C::PiranhaCount, 75), kill, Step::Visual(Op::ChargeMax)]);
    assert!(!full.contains(&Step::Visual(Op::RemoveChargeMax)));
    assert!(steps(C::KindPiranha, &Charge::default()).is_empty(), "no saved count: nothing");
}

/// Olimar's restore keeps each Pikmin's bloom count and his last pluck (buffs-f2): a Save reads them into the charge, the
/// record's JSON keeps them (the last pluck only when present: another fighter's charge stays the fork's), a Load respawns
/// the line with them. An older record restores the colours alone, as before.
fn state02_olimar_line_keeps_bloom_and_pluck() {
    struct Olimar(charge::Line);
    impl Work for Olimar {
        fn olimar_line(&self) -> charge::Line {
            self.0
        }
        fn get_int(&self, _: i32) -> i32 {
            0
        }
        fn get_float(&self, _: i32) -> f32 {
            0.0
        }
        fn get_flag(&self, _: i32) -> bool {
            false
        }
    }
    let empty = charge::Line { pre: Some(2), ..charge::Line::default() };
    let saved_empty = charge::read(&ids(), kind(C::KindOlimar), &Olimar(empty));
    assert!(charge::plan_write(&ids(), kind(C::KindOlimar), &saved_empty).iter().any(|step| step == Step::OlimarLine(empty)),
            "an empty troop still restores the saved pluck rotation");
    let line = charge::Line { colour: [Some(4), Some(0), None], bloom: [Some(2400), Some(700), None], pre: Some(3) };
    let saved = charge::read(&ids(), kind(C::KindOlimar), &Olimar(line));
    assert_eq!((saved.int_x, saved.int_y, saved.int_z, saved.int_w), (Some(4), Some(0), None, Some(3)));
    assert_eq!((saved.float_x, saved.float_y, saved.float_z), (Some(2400.0), Some(700.0), None));
    let json = |charge: &Charge| {
        let mut out = model::state::json::Writer::new();
        model::state::record::write_charge(charge, &mut out);
        out.finish()
    };
    let text = json(&saved);
    assert_eq!(model::state::record::charge_from_json(&serde_json::from_str(&text).unwrap()), saved, "{text}");
    assert!(!json(&Charge { int_x: Some(1), ..Charge::default() }).contains("int_w"), "no last pluck: the fork's charge");
    assert_eq!(steps(C::KindOlimar, &saved), vec![Step::OlimarLine(line)]);
    let older = Charge { int_x: Some(1), int_y: Some(2), ..Charge::default() };
    let colours_only = charge::Line { colour: [Some(1), Some(2), None], ..charge::Line::default() };
    assert_eq!(steps(C::KindOlimar, &older), vec![Step::OlimarLine(colours_only)]);
}

/// Olimar's live troops: the Pikmin article's ordinals are its matching-kind ring, read until the first null (docs/TECHNICAL.md
/// "Indexed article seam"; the active count has another predicate, so a removed or dead Pikmin at a low ordinal must not
/// hide a live one past it). A line whose troops cannot be read still reports the last pluck.
fn state02_olimar_troops_walk_the_ring_to_null() {
    let restore = include_str!("../src/runtime/features/state_restore.rs");
    let body = |name: &str| restore.split_once(&format!("unsafe fn {name}(")).unwrap().1.split_once("\n}").unwrap().0;
    let troops = body("olimar_troops");
    assert!(!troops.contains("article_active_num"), "the active count is not the ring's length");
    assert!(troops.find("if child == 0 { return None; }").zip(troops.find("n::article_object_id(child)")).is_some_and(|(end, id)| end < id), "the ring ends at its first null");
    // Table::resolve permits individual constants to be missing. A diagnostic dump runs with that same table.
    let runtime = include_str!("../src/runtime/features/states.rs");
    let dump = runtime.split_once("let article = ids.get(C::ArticleOlimarPikmin);").unwrap().1;
    let at = |needle| dump.find(needle).unwrap_or_else(|| panic!("Pikmin dump missing guard: {needle}"));
    assert!(at("ids.resolved(C::ArticleOlimarPikmin)") < at("n::article_is_exist("));
    assert!(at("ids.resolved(c)") < at("natives::get_int(p.accessor, ids.get(c))"));
    let line = body("olimar_line");
    assert!(line.contains("C::OlimarPreVariation") && !line.contains("return"), "every path reads the last pluck");
}

/// rc.9: this module's cases in one table. Each case runs on its own thread, as the test harness ran it.
#[test]
fn case_table() {
    crate::test_table::run(&[
        ("state02_piranha_visuals", state02_piranha_visuals as fn()),
        ("state02_read_table_per_kind", state02_read_table_per_kind as fn()),
        ("state02_sheik_needle_groups", state02_sheik_needle_groups as fn()),
        ("state02_robin_tomes", state02_robin_tomes as fn()),
        ("state02_incineroar_revenge", state02_incineroar_revenge as fn()),
        ("state02_olimar_line_keeps_bloom_and_pluck", state02_olimar_line_keeps_bloom_and_pluck as fn()),
        ("state02_olimar_troops_walk_the_ring_to_null", state02_olimar_troops_walk_the_ring_to_null as fn()),
    ]);
}
