//! SPEC-state-03: the per-fighter `ApplyBuff` step, and the Buffs cell schema it reads (host tests; the planned names are
//! the spec's §9 rows, then the Buffs refactor's table, storage and migration rows).

// rc.9 coverage: this file's cases run as one table (`case_table`, docs/COVERAGE-rc9.md).
use crate::model;

use model::cpu::rng::Rng;
use model::state::buff::{self, Art, BuffFacts, BuffKind, BuffOut, BuffState, Cells, Def, Domain, Luma, Pop, Spell, Waft, CELLS, DEFS, NONE};
use model::state::charge::{Line, Op, Plan, Step};
use model::state::hooks::{summon_reply, SUMMON_UNCHECKED_STATUSES};
use model::state::ids::{C, UNRESOLVED};
use model::state::record::Steve;
use model::state::steve;
use model::state::settings::{Buffs, StateSettings, BUFF_KEYS};

/// One role's cells with `kind`'s stored cells, in table order, set to `values`.
fn cells(kind: BuffKind, values: &[u8]) -> Cells {
    let mut cells = [0; CELLS];
    for (def, value) in buff::defs(kind).iter().filter(|d| d.index != NONE).zip(values) {
        cells[usize::from(def.index)] = *value;
    }
    cells
}

const NATURAL: Cells = [0; CELLS];

fn run(kind: BuffKind, cells: Cells, frames: &[BuffFacts]) -> Vec<BuffOut> {
    let mut state = BuffState::new();
    let mut rng = Rng::new(3);
    frames.iter().map(|facts| state.step(kind, &cells, facts, &mut rng)).collect()
}

fn idle(n: usize) -> Vec<BuffFacts> {
    vec![BuffFacts { mac_meter_max: 100.0, ..BuffFacts::default() }; n]
}

fn state03_hero_spell_sequence() {
    // Four spells are cast last to first, each time the status leaves SPECIAL_LW_START.
    let all = cells(BuffKind::Hero, &[1, 1, 1, 1]);
    let mut state = BuffState::new();
    let mut rng = Rng::new(1);
    let mut cast = Vec::new();
    let casting = BuffFacts { hero_cast_now: true, ..BuffFacts::default() };
    let after = BuffFacts { hero_cast_before: true, ..BuffFacts::default() };
    for _ in 0..4 {
        let out = state.step(BuffKind::Hero, &all, &BuffFacts::default(), &mut rng);
        cast.push(out.hero_cast.expect("a spell is cast"));
        assert_eq!(out.motion_rate, None);
        // In the status: played at 50x.
        assert_eq!(state.step(BuffKind::Hero, &all, &casting, &mut rng).motion_rate, Some(50.0));
        // The status ended: one fewer to cast.
        let _ = state.step(BuffKind::Hero, &all, &after, &mut rng);
    }
    // The order is Bounce, Psyche, Oomph, Accelerate (last to first).
    assert_eq!(cast, vec![Spell::Bounce, Spell::Psyche, Spell::Oomph, Spell::Accelerate]);
    // Only the ticked spells: Oomph and Bounce.
    let two = cells(BuffKind::Hero, &[0, 1, 0, 1]);
    let first = BuffState::new().step(BuffKind::Hero, &two, &BuffFacts::default(), &mut rng).hero_cast;
    assert_eq!(first, Some(Spell::Bounce));
}

fn state03_unselected_done_immediately() {
    let facts = BuffFacts { luma: Luma::Busy, weapon_in_use: true, ..BuffFacts::default() };
    for defs in DEFS.chunk_by(|a, b| a.fighter == b.fighter) {
        let kind = defs[0].fighter;
        assert!(!Buffs::default().selected(0, kind as i32));
        let frames = if kind == BuffKind::Hero { 4 } else { 1 };
        let outs = run(kind, NATURAL, &vec![facts; frames]);
        for (frame, out) in outs.iter().enumerate() {
            let done = frame + 1 == frames;
            assert_eq!(out, &BuffOut { done, buffing: !done, ..BuffOut::default() }, "{kind:?}: Natural writes nothing");
        }
    }
}

fn steps(out: &BuffOut) -> Vec<Step> {
    out.plan.iter().collect()
}

/// Olimar's cells over his live line: a Natural colour or maturity keeps that slot's, a None empties it (and the slots
/// after it), a maturity is its bloom count, the next pluck is written as the last one before it. One frame.
fn state03_olimar_line_from_cells() {
    let live = Line { colour: [Some(0), Some(1), Some(2)], bloom: [Some(30), Some(1500), Some(2400)], pre: Some(2) };
    // The plan steps and the in-place maturities of one set of cells.
    let change = |set: &Cells| {
        let mut plan = Plan::default();
        let bloom = buff::olimar_change(set, &live, &mut plan);
        (plan.iter().collect::<Vec<_>>(), bloom)
    };
    assert_eq!(change(&NATURAL), (vec![], None), "all Natural: the line is left alone");
    // Slot 2 Purple, slot 3 None, slot 1 Flower, the next pluck Red.
    let set = cells(BuffKind::Olimar, &[0, 5, 6, 3, 0, 0, 1]);
    let want = Line { colour: [Some(0), Some(4), None], bloom: [Some(2400), Some(1500), Some(2400)], pre: Some(4) };
    let outs = run(BuffKind::Olimar, set, &[BuffFacts { pikmin: live, ..BuffFacts::default() }]);
    assert_eq!((steps(&outs[0]), outs[0].pikmin, outs[0].done, outs[0].buffing), (vec![Step::OlimarLine(want)], None, true, false));
    let colour_only = cells(BuffKind::Olimar, &[0, 5]);
    assert_eq!(change(&colour_only), (vec![Step::OlimarLine(Line { colour: [Some(0), Some(4), Some(2)], ..live })], None),
               "a rebuild keeps all Natural maturity and rotation values");
    // Every colour plucks next as named; Leaf, Bud and Flower are the bloom counts the game turns a leaf into each at.
    for code in 1..=5u8 {
        let pre = (i32::from(code) + 3) % 5;
        let want = (vec![Step::SetInt(C::OlimarPreVariation, pre)], None);
        assert_eq!(change(&cells(BuffKind::Olimar, &[0, 0, 0, 0, 0, 0, code])), want, "next pluck {code}");
    }
    for (code, count) in [(1, 0), (2, 1200), (3, 2400)] {
        let want = (vec![], Some([Some(count), None, None]));
        assert_eq!(change(&cells(BuffKind::Olimar, &[0, 0, 0, code])), want, "maturity {code}");
    }
    // The pop-up: the fit witness's four lines; a swap moves a whole slot, Natural included.
    let olimar = buff::defs(BuffKind::Olimar);
    let mut set = cells(BuffKind::Olimar, &[5, 2, 6, 3, 0, 1, 4]);
    assert_eq!(pill(BuffKind::Olimar, 0, 5), "Purple");
    let mut p = pop(BuffKind::Olimar, 7, false);
    assert!(p.press(olimar, &mut set, model::menu::input::Button::A));
    assert_eq!(&set[32..39], &[5, 6, 2, 3, 1, 0, 4], "Swap 2-3: colour and maturity of slots 2 and 3");
}

fn state03_olimar_non_colour_edits_leave_the_line_in_place() {
    let facts = BuffFacts {
        pikmin: Line { colour: [Some(0), Some(1), None], bloom: [Some(400), Some(1500), None], pre: Some(1) },
        ..BuffFacts::default()
    };
    for (values, bloom, plan) in [
        ([0, 0, 0, 0, 0, 0, 5], None, vec![Step::SetInt(C::OlimarPreVariation, 3)]),
        ([0, 0, 0, 0, 1, 0, 0], Some([None, Some(0), None]), vec![]),
    ] {
        let out = &run(BuffKind::Olimar, cells(BuffKind::Olimar, &values), &[facts])[0];
        assert_eq!((out.pikmin, steps(out)), (bloom, plan), "no respawn: the next pluck alone, or the maturities in place");
        assert!(out.done && !out.buffing, "an in-place edit completes on its first frame");
    }
}

fn state03_nana_requires_a_live_same_entry_accessor() {
    let runtime = include_str!("../src/runtime/features/state_effects.rs");
    let signature = "unsafe fn nana(";
    let (_, tail) = runtime.split_once(signature).expect("Nana lookup");
    let (lookup, _) = tail.split_once("\n}").expect("Nana lookup end");
    let fixture = include_str!("support/state03_nana_fixture.rs");
    let source = fixture.replace("// NANA_LOOKUP", &format!("{signature}{lookup}\n}}")).replace("// READ_WHILE_CURRENT", super::roster_request_handoff::native_read_guard());
    let dir = crate::test_scratch::Scratch::new("tr-state03-nana");
    let input = dir.join("nana.rs");
    let binary = dir.join("nana");
    std::fs::write(&input, source).unwrap();
    let compiled = std::process::Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
        .args(["--edition=2021", "--test"]).arg(&input).arg("-o").arg(&binary).output().unwrap();
    assert!(compiled.status.success(), "{}", String::from_utf8_lossy(&compiled.stderr));
    let run = std::process::Command::new(binary).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stdout));
}

/// Rosalina: the step waits while Luma is on its way (after a load it reappears with her), then writes its health, or
/// sends it away (its KO status) and sets its respawn timer once it is away. It never waits on a request that did not take.
fn state03_luma_steps() {
    let at = |luma| BuffFacts { luma, ..BuffFacts::default() };
    // 25 HP: damage 15, once Luma is live.
    let health = cells(BuffKind::Rosalina, &[0, 26]);
    let outs = run(BuffKind::Rosalina, health, &[at(Luma::Busy), at(Luma::Busy), at(Luma::Live)]);
    assert!(!outs[0].done && !outs[1].done && outs[0].body_damage.is_none());
    assert_eq!((outs[2].body_damage, outs[2].done), (Some(15.0), true));
    // Absent with a 3 s respawn: sent away once live (its health moot), the timer once it is away.
    let absent = cells(BuffKind::Rosalina, &[2, 26, 4]);
    let outs = run(BuffKind::Rosalina, absent, &[at(Luma::Live), at(Luma::Busy), at(Luma::Away)]);
    assert!(outs[0].luma_away && outs[0].body_damage.is_none() && !outs[0].done);
    assert!(!outs[1].luma_away && !outs[1].done);
    assert_eq!((outs[2].luma_wait, outs[2].done), (Some(180), true));
    let outs = run(BuffKind::Rosalina, absent, &[at(Luma::Live), at(Luma::Live)]);
    assert!(outs[1].done && !outs[1].luma_away, "a KO that did not take ends the step");
    let out = &run(BuffKind::Rosalina, absent, &[at(Luma::Away)])[0];
    assert_eq!((out.luma_wait, out.done, out.luma_away), (Some(180), true, false), "already away: the timer only");
    // Present: an away Luma comes back now, then 40 HP is no damage.
    let present = cells(BuffKind::Rosalina, &[1, 41]);
    let outs = run(BuffKind::Rosalina, present, &[at(Luma::Away), at(Luma::Away), at(Luma::Busy), at(Luma::Live)]);
    assert_eq!((outs[0].luma_wait, outs[0].done), (Some(0), false));
    assert_eq!((outs[1].luma_wait, outs[1].done), (None, false), "let the native timer go negative");
    assert!(!outs[2].done && outs[2].body_damage.is_none(), "wait for live health work through Rebirth");
    assert_eq!((outs[3].body_damage, outs[3].done), (Some(0.0), true));
    // Natural leaves an away Luma alone; no Luma ends the step; the timer alone (without Absent) writes nothing.
    for (set, luma) in [(health, Luma::Away), (absent, Luma::Gone), (cells(BuffKind::Rosalina, &[0, 0, 4]), Luma::Live)] {
        let out = run(BuffKind::Rosalina, set, &[at(luma)]).remove(0);
        assert_eq!(out, BuffOut { done: true, ..BuffOut::default() }, "{luma:?}");
    }
}

fn state03_luma_native_guard_chain() {
    let effects = include_str!("../src/runtime/features/state_effects.rs");
    let luma = effects.split_once("unsafe fn luma(").unwrap().1.split_once("\n}").unwrap().0;
    let at = |text| luma.find(text).unwrap_or_else(|| panic!("Luma lookup must qualify {text}"));
    let read_status = at("natives::status_kind(");
    let lookup = effects.split_once("unsafe fn live_article(").unwrap().1.split_once("\n}").unwrap().0;
    let guard = |text| lookup.find(text).unwrap();
    let resolve = include_str!("../src/runtime/features/placement.rs").split_once("unsafe fn related(").unwrap().1.split_once("\n    }").unwrap().0;
    assert!(guard("object >> 28 != 1") < guard("owner.related(object)"));
    assert!(guard("owner.related(object)") < guard("n::object_kind("));
    assert!(resolve.find("state::object_is_active(object)").unwrap() < resolve.find("state::object_accessor(object)").unwrap());
    assert!(at("live_article(rosalina, ids, C::ArticleRosalinaTico, C::KindRosalinaTico)") < read_status, "an active weapon can still be the wrong kind");
    for id in ["C::TicoStandby", "C::TicoDead", "C::TicoStandbyFrame", "C::TicoDeadParent"] {
        assert!(at(id) < read_status, "the status/work table must be complete before classifying Luma");
    }
    assert!(at("status < 0") < at("Luma::Live"), "an unset status cannot qualify for a live write");
}

fn state03_luma_diag_reads_only_standby_work() {
    let states = include_str!("../src/runtime/features/states.rs");
    let (_, report) = states.split_once("if let Some(luma) = luma {").unwrap();
    let report = report.split_once("\n            }").unwrap().0;
    assert!(
        report.find("at == Luma::Away").zip(report.find("natives::get_int(luma.accessor,")).is_some_and(|(standby, read)| standby < read),
        "the standby frame lives in Luma's current status work and must not be read in live, rebirth or dead status"
    );
}

/// Nana's damage (from Popo's step, one frame) and Banjo's Wonderwings (buffing through a 2-frame tail, so his counter is
/// drawn at full size).
fn state03_nana_damage_and_wonderwings() {
    let out = &run(BuffKind::IceClimbers, cells(BuffKind::IceClimbers, &[151]), &idle(1))[0];
    assert_eq!((out.body_damage, out.done, out.buffing), (Some(150.0), true, false));
    assert_eq!(run(BuffKind::IceClimbers, cells(BuffKind::IceClimbers, &[1]), &idle(1))[0].body_damage, Some(0.0), "0% is a value");
    for (code, feathers) in [(1, 0), (4, 3), (6, 5)] {
        let outs = run(BuffKind::Banjo, cells(BuffKind::Banjo, &[code]), &idle(3));
        assert_eq!(outs.iter().map(|o| o.feathers).collect::<Vec<_>>(), [Some(feathers), None, None]);
        assert!(outs[0].buffing && outs[1].buffing && !outs[0].done);
        assert_eq!(outs.iter().position(|o| o.done), Some(2));
    }
    assert_eq!(pill(BuffKind::IceClimbers, 0, 151), "150%");
    assert_eq!(pill(BuffKind::Banjo, 0, 4), "3 / 5");
    assert_eq!(pill(BuffKind::Rosalina, 0, 2), "Absent");
}

/// Cloud, Little Mac and Kazuya: one write on the first frame, then a two-frame tail (the voice, KO or Rage sound).
fn state03_single_writes_fire_once() {
    for (kind, value) in [(BuffKind::Cloud, 101), (BuffKind::LittleMac, 101), (BuffKind::Kazuya, 1)] {
        let outs = run(kind, cells(kind, &[value]), &idle(3));
        assert_eq!((outs[0].add_rebel, outs[0].limit, outs[0].rage), (false, (kind == BuffKind::Cloud).then_some(100.0),
            (kind == BuffKind::Kazuya).then_some(true)), "{kind:?}");
        let mac = [Step::SetFloat(C::LittleMacKoGauge, 100.0), Step::SetInt(C::LittleMacKeepFrame, 0), Step::SetFlag(C::LittleMacMaxEffect, true)];
        assert_eq!(steps(&outs[0]), if kind == BuffKind::LittleMac { mac.to_vec() } else { vec![] }, "{kind:?}");
        assert!(!outs[1].add_rebel && outs[1].limit.is_none() && outs[1].rage.is_none() && outs[1].plan.is_empty(), "{kind:?} once");
        assert!(outs[0].buffing && !outs[0].done, "{kind:?}");
        assert_eq!(outs.iter().position(|o| o.done), Some(2), "{kind:?} tail");
    }
}

/// Cloud's Limit and Little Mac's KO meter take any whole percentage: the cell stores it plus one.
fn buffs_percent_cells_write_the_value() {
    for (code, percent) in [(1, 0.0), (51, 50.0), (100, 99.0), (101, 100.0)] {
        assert_eq!(run(BuffKind::Cloud, cells(BuffKind::Cloud, &[code]), &idle(1))[0].limit, Some(percent), "Limit {code}");
        let mac = run(BuffKind::LittleMac, cells(BuffKind::LittleMac, &[code]), &[BuffFacts { mac_meter_max: 200.0, ..BuffFacts::default() }]);
        assert_eq!(steps(&mac[0]), [Step::SetFloat(C::LittleMacKoGauge, percent * 2.0), Step::SetInt(C::LittleMacKeepFrame, 0), Step::SetFlag(C::LittleMacMaxEffect, percent == 100.0)]);
    }
}

/// Off removes Kazuya's Rage (used for this stock), a raised wing, or Min Min's dragon arm.
fn buffs_off_values_remove_the_state() {
    let kazuya = run(BuffKind::Kazuya, cells(BuffKind::Kazuya, &[2]), &idle(1));
    assert_eq!((kazuya[0].rage, steps(&kazuya[0])), (Some(false), vec![Step::SetFlag(C::KazuyaRageDone, true)]));
    let settled = BuffFacts::default();
    let winged = BuffFacts { wing_activated: true, ..BuffFacts::default() };
    let off = cells(BuffKind::Sephiroth, &[2]);
    let natural = run(BuffKind::Sephiroth, off, &[settled]);
    assert!(natural[0].done && natural[0].plan.is_empty(), "an absent wing needs no write");
    let wing = run(BuffKind::Sephiroth, off, &[winged, winged, settled]);
    assert_eq!(steps(&wing[0]), [Step::SetFloat(C::SephirothDeactivatePoint, buff::WING_OFF)]);
    assert!(!wing[0].done && !wing[1].done, "the game still reports an active wing");
    assert!(wing[1].plan.is_empty() && wing[2].done && wing[2].plan.is_empty());
    assert!(wing.iter().all(|out| !out.wing_flags_on && !out.wing_flags_off && !out.buffing));
    let minmin = run(BuffKind::MinMin, cells(BuffKind::MinMin, &[2]), &idle(1));
    assert_eq!((minmin[0].minmin, minmin[0].done), (Some(false), true));
    assert_eq!(run(BuffKind::MinMin, cells(BuffKind::MinMin, &[1]), &idle(1))[0].minmin, Some(true));
}

/// Hero's MP is set once, on the frame the ticked spells are done (they spend MP); Natural leaves it.
fn buffs_hero_mp_after_the_spells() {
    let oomph_mp = cells(BuffKind::Hero, &[0, 1, 0, 0, 31]);
    let casting = BuffFacts { hero_cast_now: true, ..BuffFacts::default() };
    let after = BuffFacts { hero_cast_before: true, ..BuffFacts::default() };
    let frames = [BuffFacts::default(), casting, after, BuffFacts::default(), BuffFacts::default(), BuffFacts::default()];
    let outs = run(BuffKind::Hero, oomph_mp, &frames);
    let done = outs.iter().position(|o| o.done).expect("done");
    assert_eq!(outs[0].hero_cast, Some(Spell::Oomph));
    assert!(outs[..done].iter().all(|o| o.hero_mp.is_none()), "not before the cast's tail ends");
    assert_eq!(outs[done].hero_mp, Some(30.0));
    let only_mp = run(BuffKind::Hero, cells(BuffKind::Hero, &[0, 0, 0, 0, 101]), &idle(4));
    assert_eq!(only_mp.iter().find(|o| o.done).and_then(|o| o.hero_mp), Some(100.0));
    let natural = run(BuffKind::Hero, cells(BuffKind::Hero, &[1]), &[BuffFacts::default(), after, BuffFacts::default(), BuffFacts::default(),
        BuffFacts::default()]);
    assert!(natural.iter().all(|o| o.hero_mp.is_none()));
}

/// Incineroar's Revenge and Sora's spell use charge restoration steps.
fn buffs_charge_plans_for_revenge_and_magic() {
    let one = run(BuffKind::Incineroar, cells(BuffKind::Incineroar, &[1]), &idle(1));
    assert!(one[0].revenge_off && one[0].plan.is_empty() && one[0].done, "1x: the game's own Revenge off");
    for (code, rate) in [(2, 1.5), (5, 3.0)] {
        let out = &run(BuffKind::Incineroar, cells(BuffKind::Incineroar, &[code]), &idle(1))[0];
        let plan = steps(out);
        assert!(!out.revenge_off && out.done);
        for step in [Step::SetFloat(C::IncineroarRevengeRate, rate), Step::SetFlag(C::IncineroarIsRevenge, true),
            Step::SetFloat(C::IncineroarRevengeTotal, 0.0), Step::SetInt(C::IncineroarRevengeNo, -1)] {
            assert!(plan.contains(&step), "{code}: {step:?} in {plan:?}");
        }
        assert_eq!(plan.iter().filter(|s| matches!(s, Step::RevengeAura(_))).count(), 5);
    }
    // Sora's codes are the game's MAGIC_KIND plus one: Fire 0, Blizzard 1, Thunder 2 (the restore's step writes the kind).
    for (code, kind) in [(1, 0), (2, 1), (3, 2)] {
        let out = &run(BuffKind::Sora, cells(BuffKind::Sora, &[code]), &idle(1))[0];
        assert_eq!(steps(out), [Step::SoraSpell(kind)]);
    }
}

fn buffs_revenge_uses_the_game_duration() {
    let natural = &run(BuffKind::Incineroar, NATURAL, &idle(1))[0];
    assert!(!natural.revenge_off && natural.plan.is_empty());
    let active = &run(BuffKind::Incineroar, cells(BuffKind::Incineroar, &[2]), &idle(1))[0];
    assert!(active.plan.iter().any(|step| step == Step::RevengeTimerFromParam));
    assert!(!active.plan.iter().any(|step| matches!(step, Step::SetInt(C::IncineroarRevengeTimer, _))));
    let ids = model::state::ids::Table::with(&[(C::KindIncineroar, 1)]);
    let saved = model::state::record::Charge { has_charge: Some(true), ..Default::default() };
    assert!(model::state::charge::plan_write(&ids, 1, &saved).iter().any(
        |step| step == Step::SetInt(C::IncineroarRevengeTimer, 3500),
    ));
}

fn buffs_oil_panic_tracks_the_native_full_flag() {
    let natural = &run(BuffKind::GameWatch, NATURAL, &idle(1))[0];
    assert!(natural.plan.is_empty());
    for (code, gauge, full, flash) in [
        (1, 0.0, false, Op::RemoveChargeMax), (2, 1.0, false, Op::RemoveChargeMax),
        (3, 2.0, false, Op::RemoveChargeMax), (4, 3.0, true, Op::ChargeMax),
    ] {
        let out = &run(BuffKind::GameWatch, cells(BuffKind::GameWatch, &[code]), &idle(1))[0];
        assert_eq!(steps(out), [
            Step::SetFloat(C::GameWatchGauge, gauge), Step::SetFloat(C::GameWatchAttack, 0.0),
            Step::SetFlag(C::GameWatchChargeMax, full), Step::Visual(flash),
        ]);
        assert!(out.done);
    }
}

fn joker_gauge_start() {
    for role in 0..2 {
        for gauge in [0u8, 1, 11, 51, 100, 101] {
            for mode in [0, 1, 2] {
                let mut buffs = Buffs::default();
                buffs.cells[role][4] = mode;
                buffs.cells[role][42] = gauge;
                let outs = run(BuffKind::Joker, buffs.cells[role], &idle(5));
                let live = BuffFacts { doyle_exists: true, doyle_life: Some((900.0, buff::doyle_max_life(2000, 25.0))), ..BuffFacts::default() };
                let arriving = BuffFacts { doyle_life: None, ..live };
                let set = buffs.cells[role];
                let ready = &run(BuffKind::Joker, set, &[live])[0];
                match mode {
                    0 => {
                        let untouched = BuffOut { done: true, ..BuffOut::default() };
                        assert_eq!(outs[0], untouched);
                        assert_eq!(*ready, untouched);
                    }
                    1 => {
                        assert!(outs[0].add_rebel && outs[1..].iter().all(|out| !out.add_rebel));
                        assert!(outs.iter().all(|out| !out.done), "wait for the live article");
                        let transition = run(BuffKind::Joker, set, &[BuffFacts::default(), arriving, live]);
                        assert!(!transition[1].done && !transition[1].add_rebel && transition[1].doyle_life.is_none());
                        let life = (15.0 * f32::from(gauge.checked_sub(1).unwrap_or(100))).max(1.0);
                        for out in [ready, &transition[2]] {
                            assert_eq!((out.doyle_life, out.add_rebel, out.done), (Some(life), false, true));
                            assert_eq!(steps(out), [Step::SetFloat(C::JokerRebelGauge, f32::from(gauge.checked_sub(1).unwrap_or(100)))]);
                        }
                    }
                    _ => {
                        assert!(outs[0].done && !outs[0].add_rebel);
                        assert_eq!(steps(&outs[0]), [
                            Step::SetFlag(C::JokerSummon, false), Step::SetFlag(C::JokerReserve, false),
                            Step::SetInt(C::JokerDispatchWait, 0),
                            Step::SetFloat(C::JokerRebelGauge, f32::from(gauge.saturating_sub(1).min(99))),
                        ]);
                        let expired = BuffFacts { doyle_life: Some((0.0, 1500.0)), ..live };
                        let pending = &run(BuffKind::Joker, set, &[expired])[0];
                        assert_eq!(*pending, BuffOut::default(), "never rearm a zero-life departure");
                        let leaving = run(BuffKind::Joker, set, &[arriving, live, live, arriving, BuffFacts::default()]);
                        assert!(!leaving[0].done && leaving[0].doyle_life.is_none());
                        assert_eq!(leaving[1].doyle_life, Some(1.0), "start the native departure once");
                        assert!(leaving[2..4].iter().all(|out| out.doyle_life.is_none()));
                        assert_eq!(steps(&leaving[1]), [Step::SetFloat(C::JokerRebelGauge, f32::from(gauge.saturating_sub(1).min(99)))]);
                        assert!(leaving[..4].iter().all(|out| !out.done && !out.add_rebel));
                        assert!([0, 2, 3].iter().all(|&i| leaving[i].plan.is_empty()));
                        assert_eq!(leaving[4], outs[0], "only the absent fighter gets the gauge");
                    }
                }
            }
        }
    }
}

fn joker_on_zero_writes_life_and_gauge_together() {
    let live = BuffFacts { doyle_exists: true, doyle_life: Some((1620.0, 1620.0)), ..BuffFacts::default() };
    let out = &run(BuffKind::Joker, cells(BuffKind::Joker, &[1, 1]), &[live])[0];
    assert_eq!((out.doyle_life, steps(out)), (Some(1.0), vec![Step::SetFloat(C::JokerRebelGauge, 0.0)]));
}

fn joker_live_off_caps_gauge_with_life_then_restores_after_departure() {
    let live = BuffFacts { doyle_exists: true, doyle_life: Some((1620.0, 1620.0)), ..BuffFacts::default() };
    let outs = run(BuffKind::Joker, cells(BuffKind::Joker, &[2, 101]), &[live, live, BuffFacts::default()]);
    assert_eq!((outs[0].doyle_life, steps(&outs[0])), (Some(1.0), vec![Step::SetFloat(C::JokerRebelGauge, 99.0)]));
    assert!(!outs[0].done && !outs[1].done && outs[1].doyle_life.is_none() && outs[1].plan.is_empty());
    assert!(outs[2].done && outs[2].doyle_life.is_none());
    assert_eq!(steps(&outs[2]), [
        Step::SetFlag(C::JokerSummon, false), Step::SetFlag(C::JokerReserve, false),
        Step::SetInt(C::JokerDispatchWait, 0), Step::SetFloat(C::JokerRebelGauge, 99.0),
    ]);
}

fn buffs_wiifit_off_leaves_inactive_breathing_alone() {
    let off = cells(BuffKind::WiiFit, &[2]);
    let settled = &run(BuffKind::WiiFit, off, &idle(1))[0];
    assert!(settled.done && settled.plan.is_empty(), "zero remaining frames needs no write");
}

fn buffs_wiifit_off_waits_for_native_expiry() {
    let off = cells(BuffKind::WiiFit, &[2]);
    let live = BuffFacts { wii_effective_frames: 180, ..BuffFacts::default() };
    let final_frame = BuffFacts { wii_effective_frames: 1, ..BuffFacts::default() };
    let settled = BuffFacts::default();
    let shortened = run(BuffKind::WiiFit, off, &[live, live, final_frame, settled]);
    assert_eq!(steps(&shortened[0]), [Step::SetInt(C::WiiFitEffectiveFrame, 1)]);
    assert!(shortened[..3].iter().all(|out| !out.done && !out.buffing && !out.wii_force));
    assert!(shortened[1..].iter().all(|out| out.plan.is_empty()), "request expiry once");
    assert!(shortened[3].done, "native expiry cleared the timer");
    let finishing = run(BuffKind::WiiFit, off, &[final_frame, settled]);
    assert!(!finishing[0].done && finishing[0].plan.is_empty(), "the last effective frame is already expiring");
    assert!(finishing[1].done && finishing[1].plan.is_empty());
}

fn state03_sephiroth_flag_lifecycle() {
    let wing = cells(BuffKind::Sephiroth, &[1]);
    let outs = run(BuffKind::Sephiroth, wing, &[BuffFacts::default(), BuffFacts::default(), BuffFacts { wing_activated: true, ..BuffFacts::default() }]);
    assert!(outs[0].wing_flags_on && !outs[1].wing_flags_on, "raised once");
    assert!(outs[0].buffing && outs[1].buffing && !outs[0].done);
    assert!(outs[2].wing_flags_off && outs[2].done, "cleared once the wing activates");
    // Deselecting mid-buff clears the flags (OQ 4).
    let mut state = BuffState::new();
    let mut rng = Rng::new(1);
    state.step(BuffKind::Sephiroth, &wing, &BuffFacts::default(), &mut rng);
    let off = state.step(BuffKind::Sephiroth, &NATURAL, &BuffFacts::default(), &mut rng);
    assert!(off.wing_flags_off && off.done);
}

fn state03_wario_waft_level() {
    // The Waft cell names its level: Mini 1, Half 2, Full 3, Empty 4 (the game's own reset); no draw.
    for (code, level) in [(1, Waft::Mini), (2, Waft::Half), (3, Waft::Full), (4, Waft::Empty)] {
        for seed in 0..5 {
            let mut state = BuffState::new();
            let out = state.step(BuffKind::Wario, &cells(BuffKind::Wario, &[code]), &BuffFacts::default(), &mut Rng::new(seed));
            assert_eq!(out.waft, Some(level));
            assert!(out.done);
        }
    }
}

fn state03_shulk_art_sequence() {
    let one = cells(BuffKind::Shulk, &[0, 1]);
    let in_action = BuffFacts { shulk_action_now: true, ..BuffFacts::default() };
    let after = BuffFacts { shulk_action_before: true, ..BuffFacts::default() };
    let outs = run(BuffKind::Shulk, one, &[BuffFacts::default(), in_action, in_action, after, after, after, after]);
    assert_eq!(outs[0].shulk_write, Some(Art::Speed));
    assert_eq!(outs[1].motion_rate, Some(40.0));
    // The art ended: a 3-frame tail for the voice line.
    assert_eq!(outs.iter().position(|o| o.done), Some(6));
    // One art is drawn among the ticked, once per load.
    let many = cells(BuffKind::Shulk, &[1, 0, 0, 0, 1]);
    let mut seen = Vec::new();
    for seed in 0..20 {
        let mut state = BuffState::new();
        let mut rng = Rng::new(seed);
        let first = state.step(BuffKind::Shulk, &many, &BuffFacts::default(), &mut rng).shulk_write;
        let second = state.step(BuffKind::Shulk, &many, &BuffFacts::default(), &mut rng).shulk_write;
        assert!(first.is_some() && first == second, "the draw is made once");
        assert!(matches!(first, Some(Art::Jump | Art::Smash)));
        seen.push(first);
    }
    assert!(seen.contains(&Some(Art::Jump)) && seen.contains(&Some(Art::Smash)), "either ticked art can be drawn");
}

fn state03_wiifit_breathing_no_heal() {
    let b = cells(BuffKind::WiiFit, &[1]);
    let success = BuffFacts { wii_success_now: true, ..BuffFacts::default() };
    let after = BuffFacts { wii_success_before: true, ..BuffFacts::default() };
    let outs = run(BuffKind::WiiFit, b, &[BuffFacts::default(), success, after]);
    assert!(outs[0].wii_force && outs[0].buffing, "the flag is what the heal hook reads");
    assert_eq!(outs[1].motion_rate, Some(40.0));
    assert!(outs[2].done && !outs[2].buffing);
}

fn state03_minmin_sequence() {
    let outs = run(BuffKind::MinMin, cells(BuffKind::MinMin, &[1]), &idle(2));
    assert!(outs[0].minmin == Some(true) && outs[0].done);
    assert!(!outs[0].buffing, "upstream never sets the flag for Min Min");
}

fn state03_bookkeeping_by_record_and_clear() {
    // Two records buff independently (Hero vs Cloud), each with its own counters.
    let mut player = BuffState::new();
    let mut cpu = BuffState::new();
    let mut rng = Rng::new(2);
    let limit = cells(BuffKind::Cloud, &[101]);
    player.step(BuffKind::Hero, &cells(BuffKind::Hero, &[0, 1]), &BuffFacts::default(), &mut rng);
    cpu.step(BuffKind::Cloud, &limit, &BuffFacts::default(), &mut rng);
    assert!(player.buffing() && cpu.buffing());
    // The delay is not shared: the CPU finishes its tail while the player has not started one.
    cpu.step(BuffKind::Cloud, &limit, &BuffFacts::default(), &mut rng);
    let done = cpu.step(BuffKind::Cloud, &limit, &BuffFacts::default(), &mut rng).done;
    assert!(done && player.buffing());
    // Session end clears the flag and the counters.
    player.clear();
    assert!(!player.buffing());
    assert_eq!(player, BuffState::new());
}

// ---- the Buffs cell schema -----------------------------------------------------------------------------------------

/// The storage indices are frozen: 0-14 are the legacy `buff_state` bits, 15 is Waft, 16-20 are lane f1's (Hero's MP,
/// Kazuya, Incineroar, Game & Watch, Sora), 21–22 damage presets, 32–44 companions and Joker gauge (42), 48–70 resources.
fn buffs_table_indices_are_frozen_and_grouped() {
    let frozen: [(BuffKind, &[u8]); 23] = [
        (BuffKind::Hero, &[0, 1, 2, 3, 16]),
        (BuffKind::Joker, &[4, 42]),
        (BuffKind::WiiFit, &[5]),
        (BuffKind::Cloud, &[6]),
        (BuffKind::LittleMac, &[7]),
        (BuffKind::Sephiroth, &[8]),
        (BuffKind::Shulk, &[9, 10, 11, 12, 13]),
        (BuffKind::MinMin, &[14, 70]),
        (BuffKind::Wario, &[15]),
        (BuffKind::Kazuya, &[17]),
        (BuffKind::Incineroar, &[18]),
        (BuffKind::GameWatch, &[19]),
        (BuffKind::Sora, &[20]),
        (BuffKind::Olimar, &[32, 33, 34, 35, 36, 37, 38]),
        (BuffKind::Rosalina, &[39, 40, 41]),
        (BuffKind::IceClimbers, &[43]),
        (BuffKind::Banjo, &[44]),
        (BuffKind::Steve, &[48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58]),
        (BuffKind::Robin, &[59, 60, 61, 62, 63]),
        (BuffKind::Rob, &[64, 65]),
        (BuffKind::Inkling, &[66, 67]),
        (BuffKind::Krool, &[68]),
        (BuffKind::Piranha, &[69]),
    ];
    for (kind, indices) in frozen {
        let stored: Vec<u8> = buff::defs(kind).iter().map(|d| d.index).filter(|i| *i != NONE).collect();
        assert_eq!(stored, indices, "{kind:?}");
        assert_eq!(BuffKind::of(kind as i32), Some(kind), "{kind:?} is its native kind");
    }
    for (native, label, index) in [(0x55, "GO", 21), (0x2c, "Aura", 22)] {
        let kind = BuffKind::of(native).expect(label);
        assert_eq!(kind as i32, native, "{label}: original roster kind");
        let [def] = buff::defs(kind) else { panic!("{label}: expected one cell") };
        assert_eq!((def.label, def.index, def.line), (label, index, 0));
    }
    // Native kinds of the roster catalog (`fighter_choices::CHOICES`), which the grid and the game use.
    for def in DEFS.iter() {
        assert!(model::fighter_choices::CHOICES.iter().any(|(k, _)| *k == def.fighter as u32), "{:?} is a catalog kind", def.fighter);
    }
    // One run of the table per fighter, each storage index once, every index inside a role's cells.
    let mut runs: Vec<BuffKind> = DEFS.iter().map(|d| d.fighter).collect();
    runs.dedup();
    let mut unique = runs.clone();
    unique.sort_by_key(|k| *k as u32);
    unique.dedup();
    assert_eq!(runs.len(), unique.len(), "a fighter's cells are one run of DEFS");
    let mut seen = [false; CELLS];
    for def in DEFS.iter().filter(|d| d.index != NONE) {
        assert!(!std::mem::replace(&mut seen[usize::from(def.index)], true), "{} reuses {}", def.label, def.index);
    }
    let unused: Vec<usize> = (0..CELLS).filter(|i| !seen[*i]).collect();
    assert_eq!(unused, (23..32).chain(45..48).collect::<Vec<_>>());
    assert_eq!(BuffKind::of(0x06), None, "Kirby has no buffs");
    assert_eq!(BuffKind::of(-1), None);
    assert_eq!(BuffKind::of(0x4c), Some(BuffKind::IceClimbers), "Nana's body shares the Ice Climbers' cells");
}

fn pill(kind: BuffKind, at: usize, code: u8) -> String {
    let mut value = String::new();
    buff::defs(kind)[at].write_value(code, &mut value).unwrap();
    value
}

/// Published card labels fit the tile text pane, including every retained choice.
fn buffs_table_fits_the_popup_for_every_focus() {
    for def in DEFS {
        for code in (0..=u8::MAX).filter(|code| def.domain.normal(*code) == *code) {
            let mut value = String::new();
            def.write_value(code, &mut value).unwrap();
            assert!(value.encode_utf16().count() <= 28, "{value}");
        }
    }
}

/// The values each cell offers, in the spec's order: Natural first, Off before Active, 0-100%, Waft Empty to Full, Revenge
/// 1x to 3x, Oil Panic Empty to Full, the spells in the game's own cycle; the legacy codes keep their meaning.
fn buffs_table_values_and_cycles() {
    assert_eq!(pill(BuffKind::Hero, 0, 1), "ticked");
    assert_eq!(pill(BuffKind::Hero, 4, 101), "100 / 100");
    assert_eq!(pill(BuffKind::Joker, 0, 0), "Natural");
    assert_eq!(pill(BuffKind::Joker, 0, 1), "On");
    assert_eq!(pill(BuffKind::Joker, 0, 2), "Off");
    assert_eq!(pill(BuffKind::Joker, 1, 101), "100%");
    assert_eq!(pill(BuffKind::Cloud, 0, 101), "100%");
    assert_eq!(pill(BuffKind::LittleMac, 0, 51), "50%");
    assert_eq!(pill(BuffKind::Wario, 0, 2), "Half");
    assert_eq!(pill(BuffKind::Incineroar, 0, 5), "3x");
    assert_eq!(pill(BuffKind::GameWatch, 0, 4), "Full");
    assert_eq!(pill(BuffKind::Sora, 0, 3), "Thunder");
    let cycle = |kind: BuffKind, at: usize| {
        let domain = buff::defs(kind)[at].domain;
        let mut seen = vec![0];
        while let Some(code) = Some(domain.next(*seen.last().unwrap(), true)).filter(|c| *c != 0 && seen.len() < 200) {
            seen.push(code);
        }
        seen
    };
    assert_eq!(cycle(BuffKind::Joker, 0), [0, 2, 1], "Natural, Off, On");
    assert_eq!(pill(BuffKind::WiiFit, 0, 2), "Off");
    for kind in [BuffKind::WiiFit, BuffKind::Sephiroth, BuffKind::MinMin, BuffKind::Kazuya] {
        assert_eq!(cycle(kind, 0), [0, 2, 1], "{kind:?}: Natural, Off, Active");
    }
    assert_eq!(cycle(BuffKind::Wario, 0), [0, 4, 1, 2, 3], "Natural, Empty, Mini, Half, Full");
    assert_eq!(cycle(BuffKind::Incineroar, 0), [0, 1, 2, 3, 4, 5], "Natural, 1x, 1.5x, 2x, 2.5x, 3x");
    assert_eq!(cycle(BuffKind::GameWatch, 0), [0, 1, 2, 3, 4], "Natural, Empty, 1, 2, Full");
    assert_eq!(cycle(BuffKind::Sora, 0), [0, 1, 3, 2], "Natural, Fire, Thunder, Blizzard");
    for (kind, at) in [(BuffKind::Cloud, 0), (BuffKind::LittleMac, 0), (BuffKind::Hero, 4), (BuffKind::Joker, 1)] {
        let domain = buff::defs(kind)[at].domain;
        assert_eq!((domain.next(0, true), domain.next(101, true), domain.next(1, false)), (1, 101, 0), "{kind:?}: Natural, 0..=100");
    }
    let waft = buff::defs(BuffKind::Wario)[0].domain;
    assert_eq!([0, 4, 1, 2, 3].map(|c| waft.next(c, false)), [3, 0, 4, 1, 2], "X goes back, wrapping");
    assert!(buff::defs(BuffKind::Shulk).iter().chain(&buff::defs(BuffKind::Hero)[..4]).all(|d| d.domain == Domain::Tick));
}

/// An ordered-slot fighter (Olimar, later): two colour cells, two maturity cells and a swap that exchanges both, Natural
/// included. A test-only definition, driven through the same key model as the real pop-up.
fn buffs_swap_action_exchanges_whole_slots() {
    use model::menu::input::Button;
    const COLOUR: Domain = Domain::Pick(&[(1, "Red"), (2, "Blue")]);
    const LEAF: Domain = Domain::Pick(&[(1, "Leaf"), (2, "Flower")]);
    let defs: [Def; 5] = [
        Def { fighter: BuffKind::Hero, label: "1", domain: COLOUR, line: 0, index: 0 },
        Def { fighter: BuffKind::Hero, label: "2", domain: COLOUR, line: 0, index: 1 },
        Def { fighter: BuffKind::Hero, label: "1", domain: LEAF, line: 1, index: 2 },
        Def { fighter: BuffKind::Hero, label: "2", domain: LEAF, line: 1, index: 3 },
        Def { fighter: BuffKind::Hero, label: "Swap 1-2", domain: Domain::Swap(&[(0, 1), (2, 3)]), line: 2, index: NONE },
    ];
    let mut cells = [0; CELLS];
    cells[0] = 1; // slot 1 Red, Natural maturity
    cells[3] = 2; // slot 2 Natural colour, Flower
    let mut p = pop(BuffKind::Hero, 0, false);
    for button in [Button::Down, Button::Down] {
        assert!(p.press(&defs, &mut cells, button));
    }
    assert_eq!(p.focus, 4, "the swap is its own focus target");
    assert_eq!(defs[p.focus].label, "Swap 1-2");
    assert!(p.press(&defs, &mut cells, Button::A));
    assert_eq!(&cells[..4], &[0, 1, 2, 0], "colour and maturity move together, Natural included");
    assert!(!p.press(&defs, &mut cells, Button::X), "an action has no previous choice");
    assert!(p.press(&defs, &mut cells, Button::Y));
    assert_eq!(cells, [0; CELLS], "Y: every cell Natural; the action stores nothing");
}

fn pop(kind: BuffKind, focus: usize, edit: bool) -> Pop {
    Pop { kind, focus, edit }
}

/// The key model on one role's cells: moves by column and line (clamped to a shorter line), A/X cycle, numeric edit.
fn buffs_key_model() {
    use model::menu::input::Button;
    // Shulk: Jump, Speed, Shield, Buster, Smash in one column.
    let shulk = buff::defs(BuffKind::Shulk);
    let (mut row, mut p) = ([0; CELLS], pop(BuffKind::Shulk, 0, false));
    for (button, want) in [(Button::Right, 0), (Button::Down, 1), (Button::Down, 2), (Button::Down, 3), (Button::Down, 4),
        (Button::Down, 4), (Button::Up, 3), (Button::Up, 2), (Button::Left, 2), (Button::Up, 1), (Button::Up, 0)] {
        assert!(p.press(shulk, &mut row, button));
        assert_eq!(p.focus, want, "{button:?}");
    }
    p.press(shulk, &mut row, Button::A);
    assert_eq!(row[9], 1, "A ticks Jump");
    p.press(shulk, &mut row, Button::X);
    assert_eq!(row[9], 0, "X unticks");
    // Cloud: A enters the numeric edit, Up / Down step it one percent, Up past the top stays, X steps one down.
    let cloud = buff::defs(BuffKind::Cloud);
    let (mut row, mut p) = ([0; CELLS], pop(BuffKind::Cloud, 0, false));
    p.press(cloud, &mut row, Button::A);
    assert!(p.edit);
    p.press(cloud, &mut row, Button::Up);
    assert_eq!(row[6], 1, "0%");
    p.press(cloud, &mut row, Button::Up);
    assert_eq!(row[6], 2, "1%");
    row[6] = 101;
    p.press(cloud, &mut row, Button::Up);
    assert_eq!(row[6], 101, "a number stops at its top");
    assert!(!p.press(cloud, &mut row, Button::Left), "no column move while editing");
    row[6] = 1;
    p.press(cloud, &mut row, Button::Down);
    assert_eq!(row[6], 0, "below the bottom is Natural");
    p.press(cloud, &mut row, Button::Up);
    p.press(cloud, &mut row, Button::A);
    assert!(!p.edit, "A finishes the edit");
    p.press(cloud, &mut row, Button::X);
    assert_eq!(row[6], 0, "X takes a number down by one");
    // Y restores this fighter's cells only.
    let mut both = cells_with(&[(BuffKind::Hero, &[1, 1, 1, 1]), (BuffKind::Joker, &[1])]);
    let mut p = pop(BuffKind::Hero, 0, false);
    p.press(buff::defs(BuffKind::Hero), &mut both, Button::Y);
    assert_eq!(both, cells(BuffKind::Joker, &[1]));
    assert!(!p.press(buff::defs(BuffKind::Hero), &mut both, Button::ZR), "ZR belongs to the menu");
}

fn cells_with(sets: &[(BuffKind, &[u8])]) -> Cells {
    let mut all = [0; CELLS];
    for (kind, values) in sets {
        let one = cells(*kind, values);
        for (a, b) in all.iter_mut().zip(one) {
            *a = (*a).max(b);
        }
    }
    all
}

// ---- storage and migration -----------------------------------------------------------------------------------------

fn file(menu_bits: &[usize], defaults_bits: &[usize], extra: &str) -> String {
    let row = |bits: &[usize]| {
        let mut row = [0u8; 18];
        for b in bits {
            row[*b] = 1;
        }
        format!("{row:?}")
    };
    format!(r#"{{"menu": {{"buff_state": {}{extra}}}, "defaults_menu": {{"buff_state": {}}}}}"#, row(menu_bits), row(defaults_bits))
}

/// Each absent role key in both snapshots takes the legacy bits: ticks and Active for bits 0-14, Cloud and Little Mac
/// 100%, Waft the highest ticked level; both roles alike.
fn buffs_migrate_both_snapshots_and_roles() {
    let loaded = model::settings::parse(&file(&[0, 4, 6, 7, 8, 13, 14, 16], &[1, 5, 9, 15], ""));
    assert!(!loaded.corrupt(), "{:?}", loaded.issues);
    let menu = cells_with(&[
        (BuffKind::Hero, &[1, 0, 0, 0]),
        (BuffKind::Joker, &[1]),
        (BuffKind::Cloud, &[101]),
        (BuffKind::LittleMac, &[101]),
        (BuffKind::Sephiroth, &[1]),
        (BuffKind::Shulk, &[0, 0, 0, 0, 1]),
        (BuffKind::MinMin, &[1]),
        (BuffKind::Wario, &[2]),
    ]);
    let defaults = cells_with(&[(BuffKind::Hero, &[0, 1]), (BuffKind::WiiFit, &[1]), (BuffKind::Shulk, &[1]), (BuffKind::Wario, &[1])]);
    for (snapshot, want) in [(&loaded.settings.menu, menu), (&loaded.settings.defaults, defaults)] {
        for key in BUFF_KEYS {
            assert_eq!(snapshot.extra().get(key), Some(&Buffs::encode(&want)), "{key}");
        }
        assert_eq!(StateSettings::from_snapshot(snapshot).buffs.cells, [want; 2]);
    }
    // Saved through the normal writer: the migrated keys are in the file, and reading it again changes nothing.
    let again = model::settings::parse(&loaded.settings.to_json());
    assert_eq!(again.settings, loaded.settings);
}

/// All eight combinations of the three Waft bits: no tick Natural, otherwise the highest level ticked.
fn buffs_migrate_all_eight_waft_masks() {
    for mask in 0..8usize {
        let bits: Vec<usize> = (0..3).filter(|b| mask & 1 << b != 0).map(|b| 15 + b).collect();
        let want = [0, 1, 2, 2, 3, 3, 3, 3][mask];
        let loaded = model::settings::parse(&file(&bits, &bits, ""));
        for snapshot in [&loaded.settings.menu, &loaded.settings.defaults] {
            let buffs = StateSettings::from_snapshot(snapshot).buffs;
            assert_eq!(buffs.cells, [cells(BuffKind::Wario, &[want]); 2], "mask {mask:03b}");
            assert_eq!(snapshot.extra().get(BUFF_KEYS[1]).is_some(), mask != 0, "an all-Natural legacy row writes nothing");
        }
    }
}

/// A present key wins over the legacy bits, an all-Natural one too; the other role still migrates.
fn buffs_present_key_is_authoritative() {
    let zeros = format!(", \"player_buffs\": {:?}", [0u8; CELLS]);
    let loaded = model::settings::parse(&file(&[4], &[], &zeros));
    let buffs = StateSettings::from_snapshot(&loaded.settings.menu).buffs;
    assert_eq!(buffs.cells, [NATURAL, cells(BuffKind::Joker, &[1])]);
}

/// One decoder: a short array pads Natural, a longer one is cut, a value its cell does not take reads Natural.
fn buffs_decoder_pads_and_drops_invalid() {
    let decode = |text: &str| Buffs::decode(serde_json::from_str::<serde_json::Value>(text).ok().as_ref());
    assert_eq!(decode("[1]"), cells(BuffKind::Hero, &[1]));
    // Oomph 5 (a tick), Cloud 102 (above its 100%), Wario 5 and 300: Natural.
    let mut text = vec![0u16; CELLS + 3];
    (text[1], text[6], text[7], text[15]) = (5, 102, 101, 5);
    text[CELLS + 1] = 1;
    let got = decode(&format!("{text:?}"));
    assert_eq!(got, cells(BuffKind::LittleMac, &[101]));
    text[15] = 300;
    assert_eq!(decode(&format!("{text:?}"))[15], 0);
    assert_eq!(decode("{\"a\": 1}"), NATURAL);
    assert_eq!(Buffs::decode(None), NATURAL);
    let all = cells_with(&[(BuffKind::Hero, &[1, 0, 1]), (BuffKind::Wario, &[3]), (BuffKind::Cloud, &[101])]);
    assert_eq!(Buffs::decode(Some(&Buffs::encode(&all))), all, "encode and decode round-trip");
}

fn damage_preset_cells_round_trip_both_roles_and_defaults_while_legacy_stays_natural() {
    let legacy = model::settings::parse(&file(&[4], &[5], ""));
    for snapshot in [&legacy.settings.menu, &legacy.settings.defaults] {
        for cells in Buffs::from_snapshot(snapshot).cells {
            assert_eq!(&cells[21..23], &[0, 0]);
        }
    }
    let short = serde_json::json!([1]);
    assert_eq!(&Buffs::decode(Some(&short))[21..23], &[0, 0]);

    let cells = |terry, aura, nana| {
        let mut cells = NATURAL;
        cells[4] = 1;
        cells[21] = terry;
        cells[22] = aura;
        cells[42] = 1; // Joker gauge.
        cells[43] = nana;
        cells[70] = 3;
        cells
    };
    let menu = [cells(2, 3, 151), cells(0, 1, 0)];
    let defaults = [cells(1, 0, 1), cells(3, 4, 0)]; // The last pair is invalid.
    let mut settings = model::settings::Settings::factory();
    for (snapshot, values) in [(&mut settings.menu, menu), (&mut settings.defaults, defaults)] {
        for (key, cells) in BUFF_KEYS.into_iter().zip(values) {
            snapshot.set_kept(key, Buffs::encode(&cells)).unwrap();
        }
    }
    let loaded = model::settings::parse(&settings.to_json());
    assert!(!loaded.corrupt(), "{:?}", loaded.issues);
    let from_menu = Buffs::from_snapshot(&loaded.settings.menu);
    let from_defaults = Buffs::from_snapshot(&loaded.settings.defaults);
    for (buffs, want) in [(from_menu, menu), (from_defaults, defaults)] {
        for (got, mut want) in buffs.cells.into_iter().zip(want) {
            if want[21] > 2 { want[21] = 0; }
            if want[22] > 3 { want[22] = 0; }
            assert_eq!(got, want);
        }
    }
    assert!(from_menu.selected(0, 0x55) && !from_menu.selected(1, 0x55));
    assert!(from_menu.selected(0, 0x2c) && from_menu.selected(1, 0x2c));
    assert!(from_defaults.selected(0, 0x55) && !from_defaults.selected(0, 0x2c));
    assert!(!from_defaults.selected(1, 0x55) && !from_defaults.selected(1, 0x2c));
}

fn joker_gauge_storage_keeps_frozen_codes_and_requires_a_mode() {
    let mut saved = NATURAL;
    for (mode, gauge, decoded, selected) in [(1, 0, 0, true), (0, 51, 51, false),
        (2, 1, 1, true), (2, 101, 101, true), (1, 102, 0, true)] {
        (saved[4], saved[42]) = (mode, gauge);
        let read = Buffs::decode(Some(&Buffs::encode(&saved)));
        assert_eq!((read[4], read[42]), (mode, decoded));
        for role in 0..2 {
            let mut buffs = Buffs { cells: [NATURAL; 2] };
            buffs.cells[role] = read;
            assert_eq!(buffs.selected(role, BuffKind::Joker as i32), selected);
            assert!(!buffs.selected(1 - role, BuffKind::Joker as i32));
        }
    }
    assert_eq!(Buffs::decode(Some(&serde_json::json!([0, 0, 0, 0, 1]))), cells(BuffKind::Joker, &[1]));
}

/// The seam the drill initialization asks: does this role's fighter have a non-Natural cell.
fn buffs_selected_by_role_and_fighter() {
    let buffs = Buffs { cells: [cells(BuffKind::Cloud, &[101]), cells(BuffKind::Joker, &[1])] };
    assert!(buffs.selected(0, BuffKind::Cloud as i32) && !buffs.selected(1, BuffKind::Cloud as i32));
    assert!(buffs.selected(1, BuffKind::Joker as i32) && !buffs.selected(0, BuffKind::Joker as i32));
    assert!(!buffs.selected(0, BuffKind::Hero as i32), "all Natural: no wait");
    assert!(!buffs.selected(1, 0x06), "Kirby, also wearing a hat");
    assert_eq!(StateSettings::default().buffs, Buffs { cells: [NATURAL; 2] });
    // Nana's placement starts the Ice Climbers' wait (Popo hands the record to her).
    let climbers = Buffs { cells: [NATURAL, cells(BuffKind::IceClimbers, &[1])] };
    assert!(climbers.selected(1, 0x4b) && climbers.selected(1, 0x4c) && !climbers.selected(0, 0x4c));
}

// ---- lane buffs-f3: resources (Steve, Robin, R.O.B., Inkling, King K. Rool, Piranha Plant, Min Min's right ARM) --------

/// The one frame a resource fighter's step takes, and its plan of writes.
fn plan(kind: BuffKind, values: &[u8]) -> Vec<Step> {
    let outs = run(kind, cells(kind, values), &idle(1));
    assert!(outs[0].done && !outs[0].buffing, "{kind:?}: done on its first frame, no buffing flag");
    outs[0].plan.iter().collect()
}

/// The float a plan writes to `c`.
fn float_to(plan: &[Step], c: C) -> f32 {
    plan.iter().find_map(|s| match s { Step::SetFloat(at, v) if *at == c => Some(*v), _ => None }).unwrap_or(f32::NAN)
}

/// R.O.B., King K. Rool and Inkling: a share of the meter's full value; Natural leaves a meter alone.
fn buffs_f3_meters() {
    // R.O.B.: Fuel of 160 frames, Laser of 860 (the full-charge sound); the gyro is never touched.
    assert_eq!(plan(BuffKind::Rob, &[51]), [Step::SetFloat(C::RobBurner, 80.0)]);
    assert_eq!(plan(BuffKind::Rob, &[1, 101]), [Step::SetFloat(C::RobBeam, 860.0), Step::SetFloat(C::RobBurner, 0.0)]);
    assert_eq!(plan(BuffKind::Rob, &[0, 1]), [Step::SetFloat(C::RobBeam, 0.0)]);
    // King K. Rool: 1-100% of the belly's 18.01; 0 is never offered (it is not a resting state).
    assert!((float_to(&plan(BuffKind::Krool, &[101]), C::KroolWaistLife) - 18.01).abs() < 1e-4);
    assert!((float_to(&plan(BuffKind::Krool, &[51]), C::KroolWaistLife) - 9.005).abs() < 1e-4);
    let belly = buff::defs(BuffKind::Krool)[0].domain;
    assert_eq!((belly.next(0, true), belly.normal(1), belly.normal(2)), (2, 0, 2), "1% is the lowest value, 0% reads Natural");
    // Inkling: the tank through the game's own setter (it refreshes the HUD tank), of 150.
    assert_eq!(plan(BuffKind::Inkling, &[101]), [Step::Ink(150.0)]);
    assert_eq!(plan(BuffKind::Inkling, &[1]), [Step::Ink(0.0)]);
    assert_eq!(plan(BuffKind::Inkling, &[51]), [Step::Ink(75.0)]);
    // Ink on the opponent: a share of the opponent's ink maximum, 0% washes it off; with the tank, both.
    assert_eq!(plan(BuffKind::Inkling, &[0, 31]), [Step::FoeInk(0.3)]);
    assert_eq!(plan(BuffKind::Inkling, &[0, 1]), [Step::FoeInk(0.0)]);
    assert_eq!(plan(BuffKind::Inkling, &[101, 101]), [Step::Ink(150.0), Step::FoeInk(1.0)]);
    let foe = buff::defs(BuffKind::Inkling)[1];
    assert_eq!((foe.label, foe.domain, foe.line), ("Opponent ink", Domain::Number(0, 100, "%"), 1));
}

/// Piranha Plant: the count of 75 frames; at 75 the full-charge flash and a fresh smoke (an older smoke's handle killed
/// first), below it both removed.
fn buffs_f3_poison_breath() {
    let kill = Step::Visual(Op::Kill(C::PiranhaEffectHandle));
    let full = plan(BuffKind::Piranha, &[101]);
    assert_eq!(full[..3], [Step::SetInt(C::PiranhaCount, 75), kill, Step::Visual(Op::ChargeMax)]);
    assert!(matches!(full[3], Step::Visual(Op::Follow { effect: "packun_poison_max_smoke", handle: Some(C::PiranhaEffectHandle), .. })));
    assert!(!full.contains(&Step::Visual(Op::RemoveChargeMax)));
    let cleared = [Step::Visual(Op::RemoveChargeMax), kill];
    for (code, count) in [(51, 38), (1, 0), (100, 74)] {
        let mut want = vec![Step::SetInt(C::PiranhaCount, count)];
        want.extend(cleared);
        assert_eq!(plan(BuffKind::Piranha, &[code]), want, "{code}");
    }
}

/// Min Min's right ARM: the game's punch kind through its own setter (the arm's meshes follow); Power Dragon apart.
fn buffs_f3_right_arm() {
    for (code, kind, name) in [(3, 2, "Ramram"), (2, 1, "Megawatt"), (1, 0, "Dragon")] {
        let outs = run(BuffKind::MinMin, cells(BuffKind::MinMin, &[0, code]), &idle(1));
        assert_eq!((outs[0].minmin, outs[0].plan.iter().collect::<Vec<_>>()), (None, vec![Step::PunchKind(kind)]), "{name}");
        assert_eq!(pill(BuffKind::MinMin, 1, code), name);
    }
    let extended = BuffFacts { weapon_in_use: true, ..BuffFacts::default() };
    let delayed = run(BuffKind::MinMin, cells(BuffKind::MinMin, &[1, 3]), &[extended, BuffFacts::default()]);
    assert!(!delayed[0].done && delayed[0].minmin.is_none() && delayed[0].plan.is_empty());
    assert!(delayed[1].done && delayed[1].minmin == Some(true) && delayed[1].plan.iter().eq([Step::PunchKind(2)]));
    let left_only = run(BuffKind::MinMin, cells(BuffKind::MinMin, &[1, 0]), &[extended]);
    assert!(left_only[0].done && left_only[0].minmin == Some(true));
    let both = run(BuffKind::MinMin, cells(BuffKind::MinMin, &[1, 3]), &idle(1));
    assert!(both[0].minmin == Some(true) && both[0].plan.iter().eq([Step::PunchKind(2)]));
    assert_eq!(buff::defs(BuffKind::MinMin)[1].domain.next(0, true), 3, "Ramram, the default arm, comes first");
}

/// Robin: each weapon's uses, with the revival count at its full recharge time (a weapon set empty stays empty for
/// it, the game refills it at 0), then the HUD for the weapon it shows.
fn buffs_f3_robin_durability() {
    assert_eq!(plan(BuffKind::Robin, &[1, 0, 7]), [
        Step::SetInt(C::RobinLevinCharge, 0),
        Step::SetInt(C::RobinLevinRecharge, 600),
        Step::SetFloat(C::RobinRed, 6.0),
        Step::SetInt(C::RobinRedRevival, 720),
        Step::RobinHud,
    ]);
    assert_eq!(plan(BuffKind::Robin, &[0, 21, 0, 11, 4]), [
        Step::SetInt(C::RobinYellow, 20),
        Step::SetInt(C::RobinYellowRevival, 720),
        Step::SetInt(C::RobinGreen, 10),
        Step::SetInt(C::RobinGreenRevival, 360),
        Step::SetInt(C::RobinPurple, 3),
        Step::SetInt(C::RobinPurpleRevival, 1800),
        Step::RobinHud,
    ]);
    let robin = buff::defs(BuffKind::Robin);
    let tops: Vec<_> = robin.iter().map(|d| match d.domain { Domain::Number(0, hi, _) => hi, _ => 0 }).collect();
    assert_eq!(tops, [8, 20, 6, 10, 3], "Levin Sword, Thunder, Arcfire, Elwind, Nosferatu uses");
    for (code, want) in [(9, "8/8"), (5, "4/8"), (1, "0/8")] {
        assert_eq!(pill(BuffKind::Robin, 0, code), want);
    }
}

/// Steve: one step that patches the live parts (read in the game, written back with the HUD refresh).
fn buffs_f3_steve_cells() {
    let codes = [21, 13, 16, 9, 5, 3, 6, 6, 6, 3, 1];
    assert_eq!(plan(BuffKind::Steve, &codes), [Step::Steve(codes)]);
    let steve = buff::defs(BuffKind::Steve);
    assert_eq!(pill(BuffKind::Steve, 0, 21), "20");
    let tops: Vec<_> = steve[..7].iter().map(|d| match d.domain { Domain::Count(hi) => hi, _ => 0 }).collect();
    assert_eq!(tops, [100, 100, 100, 100, 12, 5, 15], "Dirt, Wood, Stone, Iron (the shared 100), Gold, Diamond, Redstone");
    let materials: Vec<_> = (1..=6).map(|c| steve[7].domain.normal(c)).collect();
    assert_eq!(materials, [1, 2, 3, 4, 0, 6], "the craftable tiers only: no dirt (0) or redstone (5) tool");
    assert!(steve[7..10].iter().all(|d| d.domain == steve[7].domain));
    assert_eq!(steve.iter().map(|d| d.line).collect::<Vec<_>>(), [0, 0, 0, 0, 1, 1, 1, 2, 3, 4, 5]);
}

/// The Steve patch over the live parts (record order: dirt, wood, stone, iron, gold, redstone, diamond; sword, axe, pick,
/// shovel): Natural keeps the live value; dirt + wood + stone + iron stays within the shared 100, set cells filling what
/// the Natural ones leave, in record order; tools take the material and the durability; the shovel is kept.
fn buffs_f3_steve_patch() {
    let start = steve::parts(&Steve::START);
    let patched = |codes: [u8; 11]| {
        let mut parts = start;
        steve::patch(&mut parts, &codes);
        parts
    };
    let mut only = [0; 11];
    only[1] = 101; // Wood 100 over the starting 36 dirt and 3 iron
    assert_eq!(patched(only).counts, [36, 61, 0, 3, 0, 2, 0]);
    assert_eq!(patched([21, 13, 16, 9, 5, 3, 6, 0, 0, 0, 0]).counts, [20, 12, 15, 8, 4, 5, 2]);
    assert_eq!(patched([101, 101, 0, 2, 13, 0, 0, 0, 0, 0, 0]).counts, [100, 0, 0, 0, 12, 2, 0], "the room runs out in record order");
    assert_eq!(patched([0; 11]), start, "all Natural changes nothing");
    let tools = patched([0, 0, 0, 0, 0, 0, 0, 6, 6, 3, 1]).tools;
    assert_eq!(tools, [(6, 50.0), (3, 95.0), (6, 95.0), start.tools[3]], "sword, axe, pick at full; the shovel kept");
    let half = patched([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2]).tools;
    assert_eq!(half, [(1, 12.5), (1, 35.0), (1, 35.0), start.tools[3]], "Natural materials keep theirs, durability halved");
    let broken = patched([0, 0, 0, 0, 0, 0, 0, 4, 0, 0, 3]).tools;
    assert_eq!(broken, [(4, 0.0), (1, 0.0), (1, 0.0), start.tools[3]]);
    assert_eq!(patched([0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0]).tools[0], (2, 25.0), "a material alone keeps the live durability");
    // The game's full durability by tool and material (get_init_weapon_durability_param): the sword, then the others.
    let full = |tool: usize| [1, 2, 3, 4, 6, 0, 5].map(|m| steve::full(tool, m));
    assert_eq!(full(0), [25.0, 40.0, 50.0, 25.0, 50.0, 50.0, 50.0]);
    assert_eq!(full(1), [70.0, 85.0, 95.0, 70.0, 95.0, 95.0, 95.0]);
    assert_eq!(full(3), full(2));
    // The broken flag: the byte after the durability (written as the game's setter does, 1 at durability 0).
    assert_eq!(steve::TOOL_BROKEN_OFFSET, 8);
}

fn buffs_f3_steve_legacy_counts_leave_no_overflow_room() {
    use model::state::file::SaveFile;

    let mut file = SaveFile::default();
    file.player[0].steve = Some(Steve { mat_g1: i32::MAX, mat_wood: i32::MAX, ..Steve::START });
    let reloaded = SaveFile::parse(file.to_pretty().as_bytes()).unwrap();
    let mut live = steve::parts(&reloaded.player[0].steve.unwrap());
    assert_eq!(live.counts[..2], [i32::MAX, i32::MAX], "the file accepts both individually nonnegative counts");
    steve::patch(&mut live, &[0, 0, 101, 0, 13, 6, 16, 0, 0, 0, 0]);
    assert_eq!(live.counts, [i32::MAX, i32::MAX, 0, 3, 12, 15, 5], "overflowed Natural stock leaves no room for a new common count");
}

fn buffs_f3_steve_runtime_preserves_natural_fields() {
    let source = include_str!("../src/runtime/features/state_restore.rs");
    let buff = source.split_once("pub unsafe fn steve_patch(").unwrap().1.split_once("\n}").unwrap().0;
    assert!(!buff.contains("steve_write("), "the full saved-state writer also writes all Natural resources and the shovel's broken byte");
}

fn buffs_f3_steve_restore_caps_before_native_writes() {
    use model::state::file::SaveFile;

    let mut file = SaveFile::default();
    file.player[0].steve = Some(Steve {
        mat_g1: 66, mat_wood: i32::MAX, mat_stone: i32::MAX, mat_gold: 100, mat_redstone: 100, mat_diamond: 100,
        ..Steve::START
    });
    let saved = SaveFile::parse(file.to_pretty().as_bytes()).unwrap().player[0].steve.unwrap();
    let (_, record) = include_str!("../src/model/state/record.rs").split_once("pub struct Steve {").unwrap();
    let (fields, _) = record.split_once("\n}").unwrap();
    let restore = include_str!("../src/runtime/features/state_restore.rs");
    let (_, restore) = restore.split_once("// ---- Steve").unwrap().1.split_once('\n').unwrap();
    let (restore, _) = restore.split_once("// ---- Olimar").unwrap();
    let effects = include_str!("../src/runtime/features/state_effects.rs");
    let charge = effects.split_once("pub unsafe fn run_charge(").unwrap().1.split_once("\n}").unwrap().0;
    let (guard, _) = charge.split_once("match step {").unwrap();
    let steve = charge.lines().find(|line| line.trim_start().starts_with("Step::Steve(")).unwrap();
    // Keep the issuing guard and the only charge arm this native fixture exercises.
    let charge = format!("pub unsafe fn run_charge({guard}match step {{\n{steve}\n        }}\n    }}\n}}");
    let source = include_str!("support/steve_restore_fixture.rs")
        .replace("// READ_WHILE_CURRENT", super::roster_request_handoff::native_read_guard())
        .replace("// RECORD", &format!("pub struct Steve {{{fields}\n}}"))
        .replace("// MODEL", include_str!("../src/model/state/steve.rs"))
        .replace("// RESTORE", restore)
        .replace("// CHARGE", &charge)
        .replace("// SAVED", &format!("let saved = {saved:?};"));
    let dir = crate::test_scratch::Scratch::new("training-rooms-steve-restore");
    let input = dir.join("steve.rs");
    let binary = dir.join(format!("steve{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&input, source).unwrap();
    let compile = std::process::Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
        .args(["--edition=2021", "-Awarnings"]).arg(&input).arg("-o").arg(&binary).output().unwrap();
    assert!(compile.status.success(), "{}", String::from_utf8_lossy(&compile.stderr));
    let run = std::process::Command::new(binary).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
}

fn buffs_f3_steve_held_tool_defers_configured_tool_writes() {
    let held = BuffFacts { weapon_in_use: true, ..BuffFacts::default() };
    let settings = [3, 0, 0, 0, 0, 0, 0, 2, 0, 0, 3];
    let outs = run(BuffKind::Steve, cells(BuffKind::Steve, &settings), &[held, held, BuffFacts::default()]);
    assert!(outs[..2].iter().all(|out| !out.done && !out.buffing && out.plan.is_empty()));
    assert!(outs[2].done);
    assert_eq!(outs[2].plan.iter().collect::<Vec<_>>(), [Step::Steve(settings)]);

    let materials = [3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    let out = &run(BuffKind::Steve, cells(BuffKind::Steve, &materials), &[held])[0];
    assert!(out.done, "a held tool does not defer material-count changes");
    assert_eq!(out.plan.iter().collect::<Vec<_>>(), [Step::Steve(materials)]);
}

fn state03_summon_reply_standing_joker_rerequests_wait() {
    assert_eq!(summon_reply(481, 481, true, 0), 0);
}

fn state03_summon_reply_falling_joker_rerequests_fall() {
    for status in [14, 15] {
        assert_eq!(summon_reply(481, 481, true, status), status as u32);
    }
}

fn state03_summon_reply_never_hands_back_minus_one_in_unchecked_statuses() {
    for status in [0, 14, 15] {
        assert_ne!(summon_reply(481, 481, true, status), 0xFFFF_FFFF);
    }
}

fn state03_summon_reply_other_statuses_get_no_dispatch() {
    for status in (1..=13).chain([16, 481, 500, -1]) {
        assert_eq!(summon_reply(481, 481, true, status), 0xFFFF_FFFF);
    }
}

fn state03_summon_reply_not_buffing_passes_summon_through() {
    assert_eq!(summon_reply(481, 481, false, 0), 481);
}

fn state03_summon_reply_dismiss_and_nothing_pass_through() {
    for original in [482, 0xFFFF_FFFF] {
        assert_eq!(summon_reply(original, 481, true, 0), original);
    }
}

fn state03_summon_reply_unresolved_constant_passes_through() {
    for original in [481, 0xFFFF_FFFF] {
        assert_eq!(summon_reply(original, UNRESOLVED, true, 0), original);
    }
}

fn state03_summon_reply_mask_matches_the_game() {
    assert_eq!(SUMMON_UNCHECKED_STATUSES, 0xC001);
    let set: Vec<_> = (0..32).filter(|status| SUMMON_UNCHECKED_STATUSES & (1u32 << status) != 0).collect();
    assert_eq!(set, [0, 14, 15]);
}

/// The native ink module belongs to the currently running fighter in the opposite entry.
fn buffs_foe_ink_uses_a_live_opponent() {
    let src = include_str!("../src/runtime/features/state_effects.rs");
    let arm = src.split_once("Step::FoeInk(share) =>").unwrap().1.split_once("Step::PunchKind").unwrap().0;
    assert!(!arm.contains("fighter_accessor("), "last-frame accessors can outlive their fighter");
    let live = src.split_once("unsafe fn ink_opponent(").expect("live lookup").1.split_once("\n}").unwrap().0;
    let at = |s: &str| live.find(s).unwrap_or_else(|| panic!("missing guard: {s}"));
    assert!(at("ACTIVE_CELL_GUARDED") < at("fighter_entry("));
    assert!(at("fighter_entry(") < at("battle_object_id(foe)"));
    assert!(at("battle_object_id(foe)") < at("object_is_active("));
    assert!(arm.find("ink_opponent(").unwrap() < arm.find("ink_share(").unwrap());
}

/// rc.9: this module's cases in one table. Each case runs on its own thread, as the test harness ran it.
#[test]
fn case_table() {
    crate::test_table::run(&[
        ("state03_hero_spell_sequence", state03_hero_spell_sequence as fn()),
        ("state03_unselected_done_immediately", state03_unselected_done_immediately as fn()),
        ("state03_single_writes_fire_once", state03_single_writes_fire_once as fn()),
        ("state03_sephiroth_flag_lifecycle", state03_sephiroth_flag_lifecycle as fn()),
        ("state03_wario_waft_level", state03_wario_waft_level as fn()),
        ("state03_shulk_art_sequence", state03_shulk_art_sequence as fn()),
        ("state03_wiifit_breathing_no_heal", state03_wiifit_breathing_no_heal as fn()),
        ("state03_minmin_sequence", state03_minmin_sequence as fn()),
        ("state03_bookkeeping_by_record_and_clear", state03_bookkeeping_by_record_and_clear as fn()),
        ("state03_olimar_line_from_cells", state03_olimar_line_from_cells as fn()),
        ("state03_olimar_non_colour_edits_leave_the_line_in_place", state03_olimar_non_colour_edits_leave_the_line_in_place as fn()),
        ("state03_nana_requires_a_live_same_entry_accessor", state03_nana_requires_a_live_same_entry_accessor as fn()),
        ("state03_luma_steps", state03_luma_steps as fn()),
        ("state03_luma_native_guard_chain", state03_luma_native_guard_chain as fn()),
        ("state03_luma_diag_reads_only_standby_work", state03_luma_diag_reads_only_standby_work as fn()),
        ("state03_nana_damage_and_wonderwings", state03_nana_damage_and_wonderwings as fn()),
        ("buffs_table_indices_are_frozen_and_grouped", buffs_table_indices_are_frozen_and_grouped as fn()),
        ("buffs_table_fits_the_popup_for_every_focus", buffs_table_fits_the_popup_for_every_focus as fn()),
        ("buffs_table_values_and_cycles", buffs_table_values_and_cycles as fn()),
        ("buffs_percent_cells_write_the_value", buffs_percent_cells_write_the_value as fn()),
        ("buffs_off_values_remove_the_state", buffs_off_values_remove_the_state as fn()),
        ("joker_gauge_start", joker_gauge_start as fn()),
        ("joker_on_zero_writes_life_and_gauge_together", joker_on_zero_writes_life_and_gauge_together as fn()),
        ("joker_live_off_caps_gauge_with_life_then_restores_after_departure", joker_live_off_caps_gauge_with_life_then_restores_after_departure as fn()),
        ("buffs_wiifit_off_leaves_inactive_breathing_alone", buffs_wiifit_off_leaves_inactive_breathing_alone as fn()),
        ("buffs_wiifit_off_waits_for_native_expiry", buffs_wiifit_off_waits_for_native_expiry as fn()),
        ("buffs_hero_mp_after_the_spells", buffs_hero_mp_after_the_spells as fn()),
        ("buffs_charge_plans_for_revenge_and_magic", buffs_charge_plans_for_revenge_and_magic as fn()),
        ("buffs_revenge_uses_the_game_duration", buffs_revenge_uses_the_game_duration as fn()),
        ("buffs_oil_panic_tracks_the_native_full_flag", buffs_oil_panic_tracks_the_native_full_flag as fn()),
        ("buffs_swap_action_exchanges_whole_slots", buffs_swap_action_exchanges_whole_slots as fn()),
        ("buffs_key_model", buffs_key_model as fn()),
        ("buffs_migrate_both_snapshots_and_roles", buffs_migrate_both_snapshots_and_roles as fn()),
        ("buffs_migrate_all_eight_waft_masks", buffs_migrate_all_eight_waft_masks as fn()),
        ("buffs_present_key_is_authoritative", buffs_present_key_is_authoritative as fn()),
        ("buffs_decoder_pads_and_drops_invalid", buffs_decoder_pads_and_drops_invalid as fn()),
        ("damage_preset_cells_round_trip_both_roles_and_defaults_while_legacy_stays_natural", damage_preset_cells_round_trip_both_roles_and_defaults_while_legacy_stays_natural as fn()),
        ("joker_gauge_storage_keeps_frozen_codes_and_requires_a_mode", joker_gauge_storage_keeps_frozen_codes_and_requires_a_mode as fn()),
        ("buffs_selected_by_role_and_fighter", buffs_selected_by_role_and_fighter as fn()),
        ("buffs_foe_ink_uses_a_live_opponent", buffs_foe_ink_uses_a_live_opponent as fn()),
        ("buffs_f3_meters", buffs_f3_meters as fn()),
        ("buffs_f3_poison_breath", buffs_f3_poison_breath as fn()),
        ("buffs_f3_right_arm", buffs_f3_right_arm as fn()),
        ("buffs_f3_robin_durability", buffs_f3_robin_durability as fn()),
        ("buffs_f3_steve_cells", buffs_f3_steve_cells as fn()),
        ("buffs_f3_steve_patch", buffs_f3_steve_patch as fn()),
        ("buffs_f3_steve_legacy_counts_leave_no_overflow_room", buffs_f3_steve_legacy_counts_leave_no_overflow_room as fn()),
        ("buffs_f3_steve_runtime_preserves_natural_fields", buffs_f3_steve_runtime_preserves_natural_fields as fn()),
        ("buffs_f3_steve_restore_caps_before_native_writes", buffs_f3_steve_restore_caps_before_native_writes as fn()),
        ("buffs_f3_steve_held_tool_defers_configured_tool_writes", buffs_f3_steve_held_tool_defers_configured_tool_writes as fn()),
        ("state03_summon_reply_standing_joker_rerequests_wait", state03_summon_reply_standing_joker_rerequests_wait as fn()),
        ("state03_summon_reply_falling_joker_rerequests_fall", state03_summon_reply_falling_joker_rerequests_fall as fn()),
        ("state03_summon_reply_never_hands_back_minus_one_in_unchecked_statuses", state03_summon_reply_never_hands_back_minus_one_in_unchecked_statuses as fn()),
        ("state03_summon_reply_other_statuses_get_no_dispatch", state03_summon_reply_other_statuses_get_no_dispatch as fn()),
        ("state03_summon_reply_not_buffing_passes_summon_through", state03_summon_reply_not_buffing_passes_summon_through as fn()),
        ("state03_summon_reply_dismiss_and_nothing_pass_through", state03_summon_reply_dismiss_and_nothing_pass_through as fn()),
        ("state03_summon_reply_unresolved_constant_passes_through", state03_summon_reply_unresolved_constant_passes_through as fn()),
        ("state03_summon_reply_mask_matches_the_game", state03_summon_reply_mask_matches_the_game as fn()),
    ]);
}
