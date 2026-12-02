//! SPEC-state-03: the per-fighter `ApplyBuff` step, and the Buffs cell schema it reads (host tests; the planned names are
//! the spec's §9 rows, then the Buffs refactor's table, storage and migration rows).

// rc.9 coverage: this file's cases run as one table (`case_table`, docs/COVERAGE-rc9.md).
use crate::model;

use model::cpu::rng::Rng;
use model::state::buff::{self, Art, BuffFacts, BuffKind, BuffOut, BuffState, Cells, Def, Domain, Pop, Spell, Waft, CELLS, DEFS, NONE};
use model::state::charge::{Op, Step};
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
    vec![BuffFacts::default(); n]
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
    for kind in [BuffKind::Cloud, BuffKind::Joker, BuffKind::LittleMac, BuffKind::Sephiroth, BuffKind::WiiFit, BuffKind::MinMin, BuffKind::Shulk, BuffKind::Wario,
        BuffKind::Steve, BuffKind::Robin, BuffKind::Rob, BuffKind::Inkling, BuffKind::Krool, BuffKind::Piranha] {
        let outs = run(kind, NATURAL, &idle(1));
        assert!(outs[0].done && !outs[0].buffing, "{kind:?}");
        assert!(outs[0].plan.is_empty(), "{kind:?}: Natural writes nothing");
    }
}

/// Joker, Cloud and Little Mac: one write on the first frame, then a two-frame tail.
fn state03_single_writes_fire_once() {
    for (kind, value) in [(BuffKind::Joker, 1), (BuffKind::Cloud, 101), (BuffKind::LittleMac, 101)] {
        let outs = run(kind, cells(kind, &[value]), &idle(3));
        assert_eq!((outs[0].add_rebel, outs[0].add_limit, outs[0].ko_gauge),
            (kind == BuffKind::Joker, kind == BuffKind::Cloud, kind == BuffKind::LittleMac), "{kind:?}");
        assert!(!outs[1].add_rebel && !outs[1].add_limit && !outs[1].ko_gauge, "{kind:?} once");
        assert!(outs[0].buffing && !outs[0].done, "{kind:?}");
        assert_eq!(outs.iter().position(|o| o.done), Some(2), "{kind:?} tail");
    }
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
    // The Waft cell names its level: Mini 1, Half 2, Full 3; no draw.
    for (code, level) in [(1, Waft::Mini), (2, Waft::Half), (3, Waft::Full)] {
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
    assert!(outs[0].minmin && outs[0].done);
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

/// The storage indices of the existing nine fighters are frozen: 0-14 are the legacy `buff_state` bits, 15 is Waft.
fn buffs_table_indices_are_frozen_and_grouped() {
    let frozen: [(BuffKind, &[u8]); 15] = [
        (BuffKind::Hero, &[0, 1, 2, 3]),
        (BuffKind::Joker, &[4]),
        (BuffKind::WiiFit, &[5]),
        (BuffKind::Cloud, &[6]),
        (BuffKind::LittleMac, &[7]),
        (BuffKind::Sephiroth, &[8]),
        (BuffKind::Shulk, &[9, 10, 11, 12, 13]),
        (BuffKind::MinMin, &[14, 70]),
        (BuffKind::Wario, &[15]),
        // Lane buffs-f3 (slots 48-79).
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
    // Unused: only the other fighter lanes' reserved slots (16-47, until integration).
    let reserved = |i: usize| (16..48).contains(&i);
    assert!(seen.iter().enumerate().all(|(i, s)| *s != reserved(i)), "no storage index is unused, none reserved is taken");
    assert_eq!(BuffKind::of(0x06), None, "Kirby has no buffs");
    assert_eq!(BuffKind::of(-1), None);
}

/// Every fighter's pop-up fits the anchored box: at most six lines, each at most 48 UTF-16 units and inside the grid's
/// width, for every focus position, edit state and value (each cell at its longest text).
fn buffs_table_fits_the_popup_for_every_focus() {
    use model::frame::{PopView, Text};
    let max_lines = model::mashout::picker::MAX;
    let mut kinds: Vec<BuffKind> = DEFS.iter().map(|d| d.fighter).collect();
    kinds.dedup();
    for kind in kinds {
        let defs = buff::defs(kind);
        let lines = buff::lines(defs);
        assert!(usize::from(lines) <= max_lines && lines > 0, "{kind:?}");
        for line in 0..lines {
            assert!(defs.iter().any(|d| d.line == line), "{kind:?} line {line} is empty");
        }
        assert!(defs.windows(2).all(|w| w[0].line <= w[1].line), "{kind:?} lines in order");
        // Each stored cell at its longest value (of the values the decoder keeps).
        let mut longest = [0; CELLS];
        for def in defs.iter().filter(|d| d.index != NONE) {
            let at = usize::from(def.index);
            let text = |code: u8| { let mut s = String::new(); def.write(code, false, &mut s).unwrap(); s.encode_utf16().count() };
            let valid = |code: u8| {
                let mut row = [0u16; CELLS];
                row[at] = u16::from(code);
                Buffs::decode(Some(&serde_json::json!(row.to_vec())))[at] == code
            };
            longest[at] = (0..=255u8).filter(|c| valid(*c)).max_by_key(|c| text(*c)).unwrap_or(0);
        }
        for focus in 0..defs.len() {
            for edit in [false, true] {
                let mut view = PopView::EMPTY;
                view.count = lines;
                for line in 0..lines {
                    let mut s = String::new();
                    pop(kind, focus, edit).line(defs, &longest, line, &mut s).unwrap();
                    assert!(s.encode_utf16().count() <= 48, "{kind:?} focus {focus}: {s:?}");
                    let mut t = Text::<48>::new();
                    core::fmt::Write::write_str(&mut t, &s).unwrap();
                    view.lines[usize::from(line)] = t;
                }
                assert!(view.width() <= model::panes::ROW_RIGHT - model::panes::ROW_LEFT, "{kind:?} focus {focus} box");
            }
        }
        // The help line spells Natural out.
        let mut help = String::new();
        defs[0].write(0, true, &mut help).unwrap();
        assert!(help.contains("Natural") || matches!(defs[0].domain, Domain::Swap(_)), "{help}");
    }
}

/// The existing behaviours as values: Hero's and Shulk's ticks, Natural/Active, Cloud and Little Mac 100%, Wario's levels.
fn buffs_table_values_are_todays_behaviours() {
    let text = |kind: BuffKind, values: &[u8]| {
        let mut s = String::new();
        pop(kind, usize::MAX, false).line(buff::defs(kind), &cells(kind, values), 0, &mut s).unwrap();
        s
    };
    assert_eq!(text(BuffKind::Hero, &[1, 0]), "x Acceleratle  - Oomph");
    assert_eq!(text(BuffKind::Joker, &[0]), "Arsene Nat");
    assert_eq!(text(BuffKind::Joker, &[1]), "Arsene Active");
    assert_eq!(text(BuffKind::Cloud, &[101]), "Limit ##### 100%");
    assert_eq!(text(BuffKind::LittleMac, &[101]), "KO Meter ##### 100%");
    assert_eq!(text(BuffKind::Wario, &[2]), "Waft Half");
    for kind in [BuffKind::Joker, BuffKind::WiiFit, BuffKind::Sephiroth, BuffKind::MinMin] {
        let def = buff::defs(kind)[0];
        assert_eq!((def.domain.next(0, true), def.domain.next(1, true)), (1, 0), "{kind:?}: Natural / Active");
    }
    for kind in [BuffKind::Cloud, BuffKind::LittleMac] {
        let def = buff::defs(kind)[0];
        assert_eq!((def.domain.next(0, true), def.domain.next(101, true), def.domain.next(101, false)), (101, 101, 0), "{kind:?}: Natural / 100%");
    }
    let waft = buff::defs(BuffKind::Wario)[0].domain;
    assert_eq!([0, 1, 2, 3].map(|c| waft.next(c, true)), [1, 2, 3, 0], "Natural, Mini, Half, Full, wrapping");
    assert_eq!([0, 1, 2, 3].map(|c| waft.next(c, false)), [3, 0, 1, 2]);
    assert!(buff::defs(BuffKind::Shulk).iter().chain(buff::defs(BuffKind::Hero)).all(|d| d.domain == Domain::Tick));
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
    let mut line = String::new();
    p.line(&defs, &cells, 2, &mut line).unwrap();
    assert_eq!(line, "[Swap 1-2]");
    assert!(p.press(&defs, &mut cells, Button::A));
    assert_eq!(&cells[..4], &[0, 1, 2, 0], "colour and maturity move together, Natural included");
    assert!(!p.press(&defs, &mut cells, Button::X), "an action has no previous choice");
    assert!(p.press(&defs, &mut cells, Button::Y));
    assert_eq!(cells, [0; CELLS], "Y: every cell Natural; the action stores nothing");
}

fn pop(kind: BuffKind, focus: usize, edit: bool) -> Pop {
    Pop { cell: 0, kind, focus, edit }
}

/// The key model on one role's cells: moves by column and line (clamped to a shorter line), A/X cycle, numeric edit.
fn buffs_key_model() {
    use model::menu::input::Button;
    // Shulk: Jump Speed / Shield Buster / Smash.
    let shulk = buff::defs(BuffKind::Shulk);
    let (mut row, mut p) = ([0; CELLS], pop(BuffKind::Shulk, 0, false));
    for (button, want) in [(Button::Right, 1), (Button::Right, 1), (Button::Down, 3), (Button::Down, 4), (Button::Down, 4),
        (Button::Up, 2), (Button::Left, 2), (Button::Up, 0)] {
        assert!(p.press(shulk, &mut row, button));
        assert_eq!(p.focus, want, "{button:?}");
    }
    p.press(shulk, &mut row, Button::A);
    assert_eq!(row[9], 1, "A ticks Jump");
    p.press(shulk, &mut row, Button::X);
    assert_eq!(row[9], 0, "X unticks");
    // Cloud: A enters the numeric edit, Up / Down step it, A or Up past the top stays, X steps one down.
    let cloud = buff::defs(BuffKind::Cloud);
    let (mut row, mut p) = ([0; CELLS], pop(BuffKind::Cloud, 0, false));
    p.press(cloud, &mut row, Button::A);
    assert!(p.edit);
    p.press(cloud, &mut row, Button::Up);
    assert_eq!(row[6], 101);
    p.press(cloud, &mut row, Button::Up);
    assert_eq!(row[6], 101, "a number stops at its top");
    assert!(!p.press(cloud, &mut row, Button::Left), "no column move while editing");
    p.press(cloud, &mut row, Button::Down);
    assert_eq!(row[6], 0, "below the bottom is Natural");
    p.press(cloud, &mut row, Button::Up);
    p.press(cloud, &mut row, Button::A);
    assert!(!p.edit, "A finishes the edit");
    p.press(cloud, &mut row, Button::X);
    assert_eq!(row[6], 0, "X takes a number down by one");
    let mut line = String::new();
    p.edit = true;
    p.line(cloud, &row, 0, &mut line).unwrap();
    assert_eq!(line, "<Limit Nat>", "the edited cell is marked");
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
    // Oomph 5 (a tick), Cloud 50 (below its 100%), Wario 4 and 300: Natural.
    let mut text = vec![0u16; CELLS + 3];
    (text[1], text[6], text[7], text[15]) = (5, 50, 101, 4);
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

/// The seam the drill initialization asks: does this role's fighter have a non-Natural cell.
fn buffs_selected_by_role_and_fighter() {
    let buffs = Buffs { cells: [cells(BuffKind::Cloud, &[101]), cells(BuffKind::Joker, &[1])] };
    assert!(buffs.selected(0, BuffKind::Cloud as i32) && !buffs.selected(1, BuffKind::Cloud as i32));
    assert!(buffs.selected(1, BuffKind::Joker as i32) && !buffs.selected(0, BuffKind::Joker as i32));
    assert!(!buffs.selected(0, BuffKind::Hero as i32), "all Natural: no wait");
    assert!(!buffs.selected(1, 0x06), "Kirby, also wearing a hat");
    assert_eq!(StateSettings::default().buffs, Buffs::default());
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
        assert_eq!((outs[0].minmin, outs[0].plan.iter().collect::<Vec<_>>()), (false, vec![Step::PunchKind(kind)]), "{name}");
        let mut line = String::new();
        pop(BuffKind::MinMin, usize::MAX, false).line(buff::defs(BuffKind::MinMin), &cells(BuffKind::MinMin, &[0, code]), 1, &mut line).unwrap();
        assert_eq!(line, format!("Right ARM {name}"));
    }
    let extended = BuffFacts { weapon_in_use: true, ..BuffFacts::default() };
    let delayed = run(BuffKind::MinMin, cells(BuffKind::MinMin, &[1, 3]), &[extended, BuffFacts::default()]);
    assert!(!delayed[0].done && !delayed[0].minmin && delayed[0].plan.is_empty());
    assert!(delayed[1].done && delayed[1].minmin && delayed[1].plan.iter().eq([Step::PunchKind(2)]));
    let left_only = run(BuffKind::MinMin, cells(BuffKind::MinMin, &[1, 0]), &[extended]);
    assert!(left_only[0].done && left_only[0].minmin);
    let both = run(BuffKind::MinMin, cells(BuffKind::MinMin, &[1, 3]), &idle(1));
    assert!(both[0].minmin && both[0].plan.iter().eq([Step::PunchKind(2)]));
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
    let line = |values: &[u8]| {
        let mut s = String::new();
        pop(BuffKind::Robin, usize::MAX, false).line(robin, &cells(BuffKind::Robin, values), 0, &mut s).unwrap();
        s
    };
    assert_eq!((line(&[9]), line(&[5]), line(&[1])), ("Levin Sword ##### 8/8".into(), "Levin Sword ##... 4/8".into(), "Levin Sword ..... 0/8".into()));
}

/// Steve: one step that patches the live parts (read in the game, written back with the HUD refresh).
fn buffs_f3_steve_cells() {
    let codes = [21, 13, 16, 9, 5, 3, 6, 6, 6, 3, 1];
    assert_eq!(plan(BuffKind::Steve, &codes), [Step::Steve(codes)]);
    let steve = buff::defs(BuffKind::Steve);
    let mut line = String::new();
    pop(BuffKind::Steve, 0, false).line(steve, &cells(BuffKind::Steve, &codes), 0, &mut line).unwrap();
    assert_eq!(line, "[Dirt 20]  Wood 12  Stone 15  Iron 8", "counters show no bar");
    let tops: Vec<_> = steve[..7].iter().map(|d| match d.domain { Domain::Number(0, hi, "") => hi, _ => 0 }).collect();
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
    let source = include_str!("support/steve_restore_fixture.rs")
        .replace("// RECORD", &format!("pub struct Steve {{{fields}\n}}"))
        .replace("// MODEL", include_str!("../src/model/state/steve.rs"))
        .replace("// RESTORE", restore)
        .replace("// SAVED", &format!("let saved = {saved:?};"));
    let dir = std::env::temp_dir().join(format!("training-rooms-steve-restore-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let input = dir.join("steve.rs");
    let binary = dir.join("steve");
    std::fs::write(&input, source).unwrap();
    let compile = std::process::Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
        .args(["--edition=2021", "-Awarnings"]).arg(&input).arg("-o").arg(&binary).output().unwrap();
    assert!(compile.status.success(), "{}", String::from_utf8_lossy(&compile.stderr));
    let run = std::process::Command::new(binary).output().unwrap();
    std::fs::remove_dir_all(dir).unwrap();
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
    let out = run(BuffKind::Steve, cells(BuffKind::Steve, &materials), &[held])[0];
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
    assert!(at("ACTIVE_CELL_GUARDED") < at("module_accessor("));
    assert!(at("module_accessor(") < at("battle_object_id(foe)"));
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
        ("buffs_table_indices_are_frozen_and_grouped", buffs_table_indices_are_frozen_and_grouped as fn()),
        ("buffs_table_fits_the_popup_for_every_focus", buffs_table_fits_the_popup_for_every_focus as fn()),
        ("buffs_table_values_are_todays_behaviours", buffs_table_values_are_todays_behaviours as fn()),
        ("buffs_swap_action_exchanges_whole_slots", buffs_swap_action_exchanges_whole_slots as fn()),
        ("buffs_key_model", buffs_key_model as fn()),
        ("buffs_migrate_both_snapshots_and_roles", buffs_migrate_both_snapshots_and_roles as fn()),
        ("buffs_migrate_all_eight_waft_masks", buffs_migrate_all_eight_waft_masks as fn()),
        ("buffs_present_key_is_authoritative", buffs_present_key_is_authoritative as fn()),
        ("buffs_decoder_pads_and_drops_invalid", buffs_decoder_pads_and_drops_invalid as fn()),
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
