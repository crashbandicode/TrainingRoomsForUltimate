lib_unit_tests! {
use super::*;
use crate::editors::roster::RosterEditor;
use crate::engine::swap::roster_grid::{Role, RosterGrid, CELLS};
use crate::model::frame::Frame;
use crate::model::screens::TILE_GREYED;
use crate::model::state::buff::{BuffKind, Cells};
use crate::model::state::settings::{Buffs, StateSettings, BUFF_KEYS};

const JOKER: u32 = 0x52;
const CLOUD: u32 = 0x3e;
const HERO: u32 = 0x53;

fn cell_of(kind: u32) -> usize {
    let grid = RosterGrid::new(Role::Player);
    (0..CELLS).find(|&i| grid.info(i).and_then(|c| c.kind()) == Some(kind)).expect("kind on the grid")
}

fn all_cell() -> usize {
    let grid = RosterGrid::new(Role::Player);
    (0..CELLS).find(|&i| grid.info(i).is_some_and(|c| c.kind().is_none())).expect("the All cell")
}

fn frame(m: &Menu) -> Frame {
    let mut f = Frame::new();
    crate::model::screens::frame_of(m, &mut f, |_| "");
    f
}

/// The Buffs grid as the Saves row opens it, and the worker's roster editor for it.
fn open() -> (Menu, RosterEditor) {
    open_with(Env::default())
}

fn open_with(env: Env) -> (Menu, RosterEditor) {
    let mut m = Menu::new(Settings::factory(), env);
    let mut editor = RosterEditor::new(RosterUse::Buffs);
    m.open_editor(Editor::Buffs);
    apply_roster_press(&mut m, &mut editor);
    (m, editor)
}

fn roster_focus(m: &Menu) -> usize {
    let Some(Screen::Grid { cell, .. }) = m.screen() else { panic!("a roster grid") };
    *cell
}

fn apply_roster_press(m: &mut Menu, editor: &mut RosterEditor) {
    if let Some((tile, button)) = m.take_roster_press() {
        editor.apply(m, usize::from(tile), button);
    }
}

#[test]
fn buffs_open_on_the_first_selectable_fighter_without_a_live_kind() {
    let mut m = Menu::new(Settings::factory(), Env::default());
    let mut editor = RosterEditor::new(RosterUse::Buffs);
    m.open_editor(Editor::Buffs);
    apply_roster_press(&mut m, &mut editor);
    assert_eq!(roster_focus(&m), cell_of(0x4b), "Ice Climbers are first in reading order");
}

#[test]
fn buffs_open_on_the_editing_roles_live_fighter() {
    let (mut m, mut editor) = open_with(Env { fighter_kinds: [Some(HERO), Some(JOKER)], ..Env::default() });
    assert_eq!(roster_focus(&m), cell_of(HERO));
    m.press(Button::ZR);
    assert!(m.buffs_cpu());
    assert_eq!(roster_focus(&m), cell_of(HERO), "Hero can be edited for either role");
    m.press(Button::B);
    m.open_editor(Editor::Buffs);
    apply_roster_press(&mut m, &mut editor);
    assert!(m.buffs_cpu());
    assert_eq!(roster_focus(&m), cell_of(JOKER));

    let (m, _) = open_with(Env { fighter_kinds: [Some(0), Some(JOKER)], ..Env::default() });
    assert_eq!(roster_focus(&m), cell_of(0x4b), "Mario has no Buffs, so use the first selectable fighter");
}

#[test]
fn buffs_left_and_right_reach_every_selectable_fighter_and_wrap_for_both_roles() {
    let (mut m, mut editor) = open();
    let mut f = frame(&m);
    editor.decorate_mashout(&mut f, &m);
    let selectable: Vec<_> = (0..CELLS).filter(|&cell| f.tile_state[cell] != TILE_GREYED).collect();
    for cpu in [false, true] {
        if cpu {
            m.press(Button::ZR);
            apply_roster_press(&mut m, &mut editor);
        }
        assert_eq!(m.buffs_cpu(), cpu);
        for (dir, start, rest) in [
            (Button::Right, selectable[0], selectable[1..].iter().copied().chain([selectable[0]]).collect::<Vec<_>>()),
            (Button::Left, selectable[0], selectable[1..].iter().rev().copied().chain([selectable[0]]).collect()),
        ] {
            m.picker_focus(start);
            for want in rest {
                m.press(dir);
                apply_roster_press(&mut m, &mut editor);
                assert_eq!(roster_focus(&m), want, "{dir:?} as CPU={cpu}");
            }
        }
    }
}

#[test]
fn buffs_up_and_down_use_nearest_selectable_row_and_physical_column() {
    let (mut m, mut editor) = open();
    for (kind, dir, want) in [
        (0x4b, Button::Down, 0x1c), // Ice Climbers to Game & Watch, same column
        (0x21, Button::Up, 0x4b),   // Wario to Ice Climbers, the only fighter in that row
        (0x2d, Button::Up, 0x1c),   // R.O.B. to Game & Watch, the closer of two fighters
        (0x39, Button::Down, 0x45), // Shulk to K. Rool, tied with Incineroar
        (0x5c, Button::Up, 0x47),   // Kazuya to Incineroar across the centred last row
        (0x4b, Button::Up, 0x59),   // Ice Climbers wraps past the empty top row to Sephiroth
        (0x5d, Button::Down, 0x4b), // Sora wraps past the empty top row to Ice Climbers
    ] {
        m.picker_focus(cell_of(kind));
        m.press(dir);
        apply_roster_press(&mut m, &mut editor);
        assert_eq!(roster_focus(&m), cell_of(want), "{dir:?} from kind {kind:#x}");
    }
}

#[test]
fn character_cycles_move_focus_when_the_new_role_cannot_choose_the_mii() {
    use crate::editors::roster::MiiTiles;
    let mut m = Menu::new(Settings::factory(), Env::default());
    let mut editor = RosterEditor::new(RosterUse::Cycles);
    editor.set_mii(MiiTiles { player_cycle: [true, false, false], ..MiiTiles::default() });
    m.open_editor(Editor::CharacterCycles);
    apply_roster_press(&mut m, &mut editor);
    m.picker_focus(cell_of(0x5d)); // Sora, immediately before the Mii classes.
    m.press(Button::Right);
    apply_roster_press(&mut m, &mut editor);
    let brawler = cell_of(0x48);
    assert_eq!(roster_focus(&m), brawler, "Player can focus Mii Brawler");
    m.press(Button::ZR);
    apply_roster_press(&mut m, &mut editor);
    let mut f = frame(&m);
    editor.decorate(&mut f, &editor.values(m.kept(editor.key())));
    assert!(f.tile_cpu);
    assert_eq!(f.tile_state[brawler], TILE_GREYED);
    assert_ne!(f.tile_state[roster_focus(&m)], TILE_GREYED, "CPU focus moved to a selectable tile");
}

fn stored(m: &Menu, cpu: bool) -> Cells {
    Buffs::decode(m.kept(BUFF_KEYS[usize::from(cpu)]))
}

/// The Saves row is called Buffs (the Player key, the CPU key its sibling, as Character Cycles), the legacy `buff_state`
/// keeps its factory slot for the migration, and the row opens the shared portrait grid.
#[test]
fn the_saves_row_is_buffs_on_the_portrait_grid() {
    let row = ROWS.iter().position(|r| matches!(r.control, Control::Editor(Editor::Buffs))).expect("the Buffs row");
    assert_eq!((ROWS[row].title, ROWS[row].id, ROWS[row].page()), ("Buffs", BUFF_KEYS[0], Page::Saves));
    assert!(ROWS.iter().all(|r| r.title != "Buffs on load" && r.id != "buff_state"));
    assert!(crate::model::settings::def("buff_state").is_some());
    let (m, _) = open();
    let Some(Screen::Grid { layout, .. }) = m.screen() else { panic!("a grid") };
    assert_eq!(layout.kind, GridKind::Roster(RosterUse::Buffs));
    assert_eq!((layout.cols, layout.rows), (13, 7), "the Edge Guarding selector's grid");
    let f = frame(&m);
    assert!(f.crumb.string_lossy().contains("Buffs"));
    assert_eq!(f.help[1].string_lossy(), "Editing the Player buffs.");
}

/// Fighters without definitions and the All cell are grey and open nothing; the nine fighters open their pop-up.
#[test]
fn only_fighters_with_buffs_open() {
    let (mut m, mut editor) = open();
    assert!(!m.press_outcome(Button::Y), "Y is unused on the Buffs grid");
    assert!(m.take_roster_press().is_none());
    let mut f = frame(&m);
    editor.decorate_mashout(&mut f, &m);
    for kind in [0x1c, 0x21, 0x32, 0x34, 0x39, CLOUD, 0x47, JOKER, HERO, 0x57, 0x59, 0x5c, 0x5d] {
        assert_eq!(f.tile_state[cell_of(kind)], 0, "{kind:#x} selectable");
    }
    assert_eq!(f.tile_state[cell_of(0x00)], TILE_GREYED, "Mario has no buffs");
    assert_eq!(f.tile_state[all_cell()], TILE_GREYED, "All is disabled");
    assert_eq!(f.tiles[all_cell()].string_lossy(), "All");
    for cell in [cell_of(0x00), all_cell()] {
        editor.apply(&mut m, cell, Button::A);
        assert_eq!(m.buffs_pop(), None);
    }
    editor.apply(&mut m, cell_of(JOKER), Button::A);
    let pop = m.buffs_pop().expect("Joker's pop-up");
    assert_eq!((pop.kind, pop.focus, pop.edit), (BuffKind::Joker, 0, false));
    assert!(m.take_roster_press().is_none());
}

/// ZR on the grid switches the role (the cursor tint and the help line follow); each role's configured fighters carry a
/// mark in that role's badge.
#[test]
fn zr_switches_role_and_badges_mark_both_roles() {
    let (mut m, editor) = open();
    m.set_kept(BUFF_KEYS[0], Buffs::encode(&{ let mut c = [0; crate::model::state::buff::CELLS]; c[6] = 101; c }));
    m.set_kept(BUFF_KEYS[1], Buffs::encode(&{ let mut c = [0; crate::model::state::buff::CELLS]; c[4] = 1; c }));
    let mut f = frame(&m);
    editor.decorate_mashout(&mut f, &m);
    assert!(!f.tile_cpu);
    assert_eq!(f.tile_badges[0][cell_of(CLOUD)].string_lossy(), "+");
    assert_eq!(f.tile_badges[1][cell_of(JOKER)].string_lossy(), "+");
    assert!(f.tile_badges[1][cell_of(CLOUD)].is_empty() && f.tile_badges[0][cell_of(JOKER)].is_empty());
    assert!(f.tile_badges[0][cell_of(HERO)].is_empty());
    m.press(Button::ZR);
    assert_eq!(m.take_roster_press(), None, "the role is the menu's");
    assert!(m.buffs_cpu());
    let mut f = frame(&m);
    editor.decorate_mashout(&mut f, &m);
    assert!(f.tile_cpu);
    assert_eq!(f.help[1].string_lossy(), "Editing the CPU buffs.");
}

/// The pop-up's keys write the editing role's kept key only; ZR switches the role on the same fighter; Y restores this
/// fighter's cells; L / R stay; B closes the pop-up, then the grid.
#[test]
fn the_popup_writes_the_editing_role() {
    let (mut m, mut editor) = open();
    m.press(Button::ZR);
    editor.apply(&mut m, cell_of(JOKER), Button::A);
    m.press(Button::A);
    assert_eq!(stored(&m, true)[4], 1, "CPU Joker Active");
    assert_eq!(m.kept(BUFF_KEYS[0]), None, "the Player key is untouched");
    m.press(Button::ZR);
    assert!(!m.buffs_cpu() && m.buffs_pop().is_some(), "the same fighter, the other role");
    m.press(Button::X);
    assert_eq!(stored(&m, false)[4], 1, "X: the previous choice, wrapping to Active");
    m.press(Button::Y);
    assert_eq!(stored(&m, false), [0; crate::model::state::buff::CELLS]);
    assert_eq!(stored(&m, true)[4], 1, "Y: this role only");
    let page = m.page();
    for button in [Button::L, Button::R] {
        m.press(button);
        assert_eq!(m.page(), page);
        assert!(m.buffs_pop().is_some(), "{button:?} stays in the pop-up");
    }
    m.press(Button::B);
    assert_eq!(m.buffs_pop(), None);
    assert!(matches!(m.screen(), Some(Screen::Grid { .. })));
    m.press(Button::B);
    assert!(m.screen().is_none());
    // The close commits both edited keys.
    let committed = m.commit_onto(&Settings::factory());
    assert_eq!(StateSettings::from_snapshot(&committed.menu).buffs.cells[1][4], 1);
}

/// A number: A starts the edit, Up / Down step it, B ends the edit before it closes the pop-up.
#[test]
fn numeric_edit_in_the_popup() {
    let (mut m, mut editor) = open();
    editor.apply(&mut m, cell_of(CLOUD), Button::A);
    m.press(Button::A);
    assert!(m.buffs_pop().is_some_and(|p| p.edit));
    assert!(frame(&m).hint.string_lossy().starts_with("Up/Down change"));
    m.press(Button::Up);
    assert_eq!(stored(&m, false)[6], 1, "Limit 0%");
    m.press(Button::B);
    assert!(m.buffs_pop().is_some_and(|p| !p.edit), "B ends the edit first");
    m.press(Button::A);
    m.press(Button::ZR);
    assert!(m.buffs_pop().is_some_and(|p| !p.edit), "ZR ends the edit");
    m.press(Button::B);
    assert_eq!(m.buffs_pop(), None);
}

/// The worker publishes values for the open fighter and role beside the live roster.
#[test]
fn the_popup_draws_the_table_over_its_chip() {
    let (mut m, mut editor) = open();
    editor.apply(&mut m, cell_of(HERO), Button::A);
    m.press(Button::Right);
    m.press(Button::A);
    for cpu in [false, true] {
        if cpu { m.press(Button::ZR); }
        let mut f = frame(&m);
        editor.decorate_mashout(&mut f, &m);
        assert_eq!(f.conn[1].string_lossy(), if cpu { "Natural" } else { "ticked" });
        assert_eq!(f.conn_head.string_lossy(), "Hero — Buffs");
        assert_eq!(f.role_tab, Some(u8::from(cpu)));
        assert_eq!(f.pop.anchor, None);
        assert_eq!(f.view, crate::model::frame::View::Tiles);
        assert!(f.tile_roster_grid);
        let (kind, codes, focus) = f.buff_card().expect("Hero card");
        assert_eq!((kind, codes.len(), focus), (BuffKind::Hero, 5, 1));
        assert_eq!(codes[1], u8::from(!cpu));
        assert_eq!(f.help[0].string_lossy(), if cpu { "Oomph: Natural" } else { "Oomph: ticked" });
        assert!(f.hint.string_lossy().contains("Y Reset"));
    }
    m.press(Button::B);
    let mut f = frame(&m);
    editor.decorate_mashout(&mut f, &m);
    assert_eq!(f.view, crate::model::frame::View::Tiles);
    assert!(f.tile_roster_grid && f.tile_cpu);
    assert_eq!(f.tile_badges[0][cell_of(HERO)].string_lossy(), "+");
    assert!(f.buff_card().is_none() && f.conn_head.is_empty());
}

#[test]
fn damage_preset_portraits_open_for_both_roles_with_a_and_x_choices() {
    let cases: [(u32, usize, &str, &[&str]); 2] = [
        (0x55, 21, "GO", &["Off", "Active"]),
        (0x2c, 22, "Aura", &["Minimum", "Normal", "Maximum"]),
    ];
    for (native, index, label, choices) in cases {
        let (mut menu, mut editor) = open();
        let cell = cell_of(native);
        let mut grid = frame(&menu);
        editor.decorate_mashout(&mut grid, &menu);
        assert_eq!(grid.tile_n[cell], native as u16);
        assert_eq!(grid.tile_state[cell], 0, "{label}: selectable portrait");
        editor.apply(&mut menu, cell, Button::A);
        let card = frame(&menu);
        let (kind, codes, focus) = card.buff_card().expect("damage preset card");
        assert_eq!((kind as u32, codes, focus), (native, &[0][..], 0));
        assert_eq!(card.help[0].string_lossy(), format!("{label}: Natural"));
        for (i, value) in choices.iter().enumerate() {
            menu.press(Button::A);
            assert_eq!(frame(&menu).conn[0].string_lossy(), *value);
            assert_eq!(stored(&menu, false)[index], i as u8 + 1);
        }
        menu.press(Button::ZR);
        assert_eq!(frame(&menu).conn[0].string_lossy(), "Natural");
        menu.press(Button::X);
        assert_eq!(frame(&menu).conn[0].string_lossy(), choices[choices.len() - 1]);
        assert_eq!(stored(&menu, true)[index], choices.len() as u8);
        let mut card = frame(&menu);
        editor.decorate_mashout(&mut card, &menu);
        assert_eq!(card.tile_badges[0][cell].string_lossy(), "+");
        assert_eq!(card.tile_badges[1][cell].string_lossy(), "+");
        menu.press(Button::Y);
        assert_eq!(stored(&menu, true)[index], 0);
        assert_eq!(stored(&menu, false)[index], choices.len() as u8);
    }
}

/// The row's Y and the page reset restore both kept keys from the saved defaults, else Natural; reopening the menu
/// drops a pop-up.
#[test]
fn reset_restores_both_roles_and_reopen_drops_the_popup() {
    let (mut m, mut editor) = open();
    editor.apply(&mut m, cell_of(JOKER), Button::A);
    m.press(Button::A);
    m.press(Button::ZR);
    m.press(Button::A);
    assert!(stored(&m, false)[4] == 1 && stored(&m, true)[4] == 1, "A: Active on both roles");
    let row = ROWS.iter().position(|r| matches!(r.control, Control::Editor(Editor::Buffs))).unwrap();
    assert!(m.reset_setting(&ROWS[row]));
    assert_eq!((stored(&m, false), stored(&m, true)), ([0; crate::model::state::buff::CELLS], [0; crate::model::state::buff::CELLS]));
    // Saved defaults win over Natural.
    let mut saved = Settings::factory();
    let mut joker = [0; crate::model::state::buff::CELLS];
    joker[4] = 1;
    saved.defaults.set_kept(BUFF_KEYS[1], Buffs::encode(&joker)).unwrap();
    let mut m = Menu::new(saved, Env::default());
    while m.page() != Page::Saves {
        m.change_page(true);
    }
    m.reset_page();
    assert_eq!(stored(&m, true), joker);
    m.open_editor(Editor::Buffs);
    RosterEditor::new(RosterUse::Buffs).apply(&mut m, cell_of(JOKER), Button::A);
    assert!(m.buffs_pop().is_some());
    let settings = m.settings().clone();
    m.reopen(settings, Env::default());
    assert_eq!(m.buffs_pop(), None);
}
}
