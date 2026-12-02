lib_unit_tests! {
use super::*;
use crate::editors::roster::RosterEditor;
use crate::engine::swap::roster_grid::{Role, RosterGrid};
use crate::model::buff_card::{field_label, over_grid, pictures, visit, Fill, Item, Rect, Text, SHOW_ART_SYMBOLS};
use crate::model::frame::{Frame, View};
use crate::model::panes as p;
use crate::model::state::buff::{self, BuffKind, Cells, Domain};
use crate::model::state::settings::{Buffs, BUFF_KEYS};

fn open(kind: BuffKind) -> (Menu, RosterEditor) {
    let mut menu = Menu::new(Settings::factory(), Env::default());
    menu.open_editor(Editor::Buffs);
    let grid = RosterGrid::new(Role::Player);
    let cell = (0..crate::engine::swap::roster_grid::CELLS)
        .find(|&i| grid.info(i).and_then(|c| c.kind()) == Some(kind as u32))
        .expect("buff fighter on the portrait grid");
    let mut editor = RosterEditor::new(RosterUse::Buffs);
    editor.apply(&mut menu, cell, Button::A);
    (menu, editor)
}

fn card_frame(menu: &Menu, editor: &RosterEditor) -> Frame {
    let mut f = Frame::new();
    crate::model::screens::frame_of(menu, &mut f, |_| "");
    editor.decorate_mashout(&mut f, menu);
    f
}

fn layout(kind: BuffKind, codes: &[u8], focus: usize) -> Vec<Item> {
    let mut items = Vec::new();
    visit(kind, codes, focus, |item| items.push(item));
    items
}

fn tile_rects(items: &[Item]) -> impl Iterator<Item = (&Rect, &Fill, f32)> {
    items.iter().filter_map(|item| match item {
        Item::Rect { bounds, fill, rotation } => Some((bounds, fill, *rotation)),
        _ => None,
    })
}

fn with_fill(items: &[Item], filter: impl Fn(&Fill) -> bool) -> Vec<&Rect> {
    tile_rects(items).filter_map(|(bounds, fill, _)| filter(fill).then_some(bounds)).collect()
}

fn text_box(items: &[Item], filter: impl Fn(&Text) -> bool) -> &Rect {
    let mut matches = items.iter().filter_map(|item| match item {
        Item::Text { bounds, text } if filter(text) => Some(bounds),
        _ => None,
    });
    let first = matches.next().expect("missing text box");
    assert!(matches.next().is_none(), "duplicate text box");
    first
}

fn contains(outer: &Rect, inner: &Rect) -> bool {
    (outer.x - inner.x).abs() + inner.w / 2.0 <= outer.w / 2.0
        && (outer.y - inner.y).abs() + inner.h / 2.0 <= outer.h / 2.0
}

fn assert_text_fits(text: &str, pane: usize, width: f32) {
    let p::Kind::Text { chars, font, .. } = p::spec(pane).kind else { panic!("text pane {pane}") };
    let units = text.encode_utf16().count();
    assert!(units > 0 && units <= usize::from(chars), "{text:?}: {units} UTF-16 units, capacity {chars}");
    let estimated = p::text_width(text.encode_utf16()) * font.0 / p::FONT.0;
    assert!(estimated <= width, "{text:?}: does not fit {width} units");
}

fn check_layout(kind: BuffKind, codes: &[u8], focus: usize, items: &[Item]) {
    let backs: Vec<_> = items.iter().filter_map(|i| match i { Item::Backdrop(r) => Some(r), _ => None }).collect();
    let [back] = backs.as_slice() else { panic!("{kind:?}: expected one backdrop") };
    let focuses: Vec<_> = items.iter().filter_map(|i| match i { Item::Focus(r) => Some(r), _ => None }).collect();
    let [focused] = focuses.as_slice() else { panic!("{kind:?}: expected one focus box") };
    assert_eq!(back.x, 0.0, "{kind:?}: card must be centred");
    assert!((1000.0..=1040.0).contains(&back.w), "{kind:?}: card width {}", back.w);
    assert!(back.y - back.h / 2.0 >= -350.0 && back.y + back.h / 2.0 <= 500.0, "{kind:?}: card crosses menu chrome");
    let is_focus_text = |text: &Text| matches!(text, Text::Value(i) | Text::Field(i) | Text::CenteredField(i) if *i == focus);
    assert!(items.iter().any(|item| matches!(
        item, Item::Text { bounds, text } if is_focus_text(text) && contains(focused, bounds)
    )), "{kind:?} control {focus}: outline misses its text");

    let mut tile_labels = 0;
    let mut conn_lines = 0;
    for item in items {
        let bounds = match item {
            Item::Backdrop(bounds) | Item::Focus(bounds)
                | Item::Rect { bounds, .. } | Item::Text { bounds, .. } => bounds,
        };
        assert!(bounds.w > 0.0 && bounds.h > 0.0 && contains(back, bounds), "{kind:?} control {focus}: item exceeds backdrop");
        match item {
            Item::Text { text: Text::Caption(_) | Text::Reset | Text::Field(_), .. } => conn_lines += 1,
            Item::Text { text: Text::CenteredField(_) | Text::Value(_) | Text::Symbol(_), .. } => tile_labels += 1,
            _ => {}
        }
    }
    let mut pictures = 0;
    let mut maturity = 0;
    for (_, fill, _) in tile_rects(items) {
        match fill {
            Fill::Divider => {}
            Fill::Maturity { .. } => maturity += 1,
            _ => pictures += 1,
        }
    }
    assert!(pictures <= p::BUFF_OVERLAY_PICTURES - 3, "{kind:?}: {pictures} content pictures");
    assert!(maturity <= 3, "{kind:?}: {maturity} maturity pictures");
    assert!(tile_labels <= p::BUFF_OVERLAY_LABELS, "{kind:?}: {tile_labels} centred labels");
    assert!(conn_lines <= p::CONN_LINES, "{kind:?}: {conn_lines} left labels");

    let number_rows = buff::defs(kind).iter().filter(|d| matches!(d.domain, Domain::Number(..))).count();
    let configured_numbers = buff::defs(kind).iter().zip(codes)
        .filter(|(d, code)| matches!(d.domain, Domain::Number(..)) && **code != 0).count();
    assert_eq!(with_fill(items, |fill| matches!(fill, Fill::Track)).len(), number_rows);
    assert_eq!(with_fill(items, |fill| matches!(fill, Fill::Handle)).len(), configured_numbers);
}

fn check_focus(menu: &Menu, editor: &RosterEditor, kind: BuffKind, focus: usize, edit: bool) -> Frame {
    let f = card_frame(menu, editor);
    let defs = buff::defs(kind);
    assert_eq!(f.view, View::Tiles);
    let (shown, codes, focused) = f.buff_card().expect("open Buffs card");
    assert_eq!((shown, codes.len(), focused), (kind, defs.len(), focus));
    assert_eq!(f.range.editing, edit);
    assert_eq!(f.role_tab, Some(u8::from(menu.buffs_cpu())));
    assert_eq!(f.role_keys, p::RoleKeys::ZR);
    let code = codes[focus];
    let def = &defs[focus];
    let items = layout(kind, codes, focus);
    check_layout(kind, codes, focus, &items);
    let mut overlay = Vec::new();
    over_grid(&f, kind, codes, focus, |item| overlay.push(item));
    for item in &overlay {
        let Item::Text { text, bounds } = item else { continue };
        let (label, pane) = match *text {
            Text::Title => (f.conn_head.string_lossy(), p::IDX_CONN_HEAD),
            Text::Reset => ("Y Reset".into(), p::IDX_CONN),
            Text::Caption(s) => (s.into(), p::IDX_CONN),
            Text::Symbol(s) => (s.into(), p::IDX_BUFF_OVERLAY_LABEL),
            Text::Field(i) => (field_label(&defs[i]).into(), p::IDX_CONN),
            Text::CenteredField(i) => (field_label(&defs[i]).into(), p::IDX_BUFF_OVERLAY_LABEL),
            Text::Value(i) => (f.conn[i].string_lossy(), p::IDX_BUFF_OVERLAY_LABEL),
        };
        assert_text_fits(&label, pane, bounds.w);
    }

    let footer = f.help[0].string_lossy();
    assert_text_fits(&footer, p::IDX_HELP, p::HELP_W);
    assert!(footer.contains(field_label(def)) || footer.contains(def.label), "{kind:?} {focus}: {footer:?}");
    let value = f.conn[focus].string_lossy();
    if !value.is_empty() {
        assert!(footer.contains(&value), "{kind:?} {focus}: missing {value:?} in {footer:?}");
    }
    if let Domain::Count(hi) = def.domain {
        assert!(footer.contains(&format!("max {hi}")), "{kind:?} {focus}: {footer:?}");
    }
    let hint = f.hint.string_lossy();
    assert_text_fits(&hint, p::IDX_HINT, p::HELP_W);
    if matches!(def.domain, Domain::Swap(_)) {
        assert!(hint.contains("A ") && hint.contains("B "), "{hint}");
    } else if code == 0 {
        assert!(footer.contains("Natural"), "{kind:?} {focus}: {footer}");
    }
    if matches!(def.domain, Domain::Pick(_)) {
        assert!(!value.ends_with(" v"), "{kind:?} {focus}: a letter v is not a chevron");
        assert!(hint.contains("A next") && hint.contains("X previous"), "{hint}");
    }
    assert!(!footer.contains("###") && !footer.contains("....."), "{footer}");
    if edit {
        assert!(hint.contains("Up/Down"), "{hint}");
    }
    f
}

fn fixture_code(domain: Domain, profile: usize) -> u8 {
    match (domain, profile) {
        (_, 0) | (Domain::Swap(_), _) => 0,
        (Domain::Tick, _) => 1,
        (Domain::Pick(values), 1) => values[0].0,
        (Domain::Pick(values), _) => values.last().unwrap().0,
        (Domain::Number(lo, _, _), 1) => lo + 1,
        (Domain::Number(_, hi, _), _) | (Domain::Count(hi), 2) => hi + 1,
        (Domain::Count(_), _) => 1,
    }
}

#[test]
fn every_buff_card_control_is_reached_by_dpad_for_both_roles_and_all_value_states() {
    for first in buff::DEFS.chunk_by(|a, b| a.fighter == b.fighter) {
        let kind = first[0].fighter;
        let (mut menu, editor) = open(kind);
        for cpu in [false, true] {
            if cpu {
                menu.press(Button::ZR);
            }
            for profile in 0..3 {
                let mut cells: Cells = [0; buff::CELLS];
                let expected: Vec<_> = first.iter().map(|d| fixture_code(d.domain, profile)).collect();
                for (d, &code) in first.iter().zip(&expected) {
                    if let Some(cell) = cells.get_mut(usize::from(d.index)) {
                        *cell = code;
                    }
                }
                menu.set_kept(BUFF_KEYS[usize::from(cpu)], Buffs::encode(&cells));

                let mut at = 0;
                for row in first.chunk_by(|a, b| a.line == b.line) {
                    for (column, d) in row.iter().enumerate() {
                        if column > 0 {
                            menu.press(Button::Right);
                        }
                        let f = check_focus(&menu, &editor, kind, at, false);
                        assert_eq!(f.buff_card().unwrap().1, &expected, "{kind:?} role={cpu}");
                        if matches!(d.domain, Domain::Number(..) | Domain::Count(_)) {
                            menu.press(Button::A);
                            check_focus(&menu, &editor, kind, at, true);
                            menu.press(Button::B);
                            check_focus(&menu, &editor, kind, at, false);
                        }
                        at += 1;
                    }
                    for _ in 1..row.len() {
                        menu.press(Button::Left);
                    }
                    if at < first.len() {
                        menu.press(Button::Down);
                    }
                }
                for _ in 0..first.last().unwrap().line {
                    menu.press(Button::Up);
                }
            }
        }
    }
}

#[test]
fn joker_card_shows_and_enforces_the_off_limit_for_both_roles() {
    let kind = BuffKind::Joker;
    let (mut menu, editor) = open(kind);
    let mut cells = [0; buff::CELLS];
    cells[42] = 101;
    for cpu in [false, true] {
        if cpu { menu.press(Button::ZR); }
        let key = BUFF_KEYS[usize::from(cpu)];
        menu.set_kept(key, Buffs::encode(&cells));
        assert_eq!(check_focus(&menu, &editor, kind, 0, false).conn[0].string_lossy(), "Natural");
        menu.press(Button::A);
        assert_eq!(check_focus(&menu, &editor, kind, 0, false).conn[0].string_lossy(), "Off");
        menu.press(Button::Down);
        let f = check_focus(&menu, &editor, kind, 1, false);
        assert_eq!(f.conn[1].string_lossy(), "99%");
        assert!(f.help[0].string_lossy().contains("max 99%"));
        let items = layout(kind, f.buff_card().unwrap().1, 1);
        let track = with_fill(&items, |fill| *fill == Fill::Track)[0];
        let progress = with_fill(&items, |fill| *fill == Fill::Progress)[0];
        assert!((progress.w / track.w - 0.99).abs() < 0.0001);
        for button in [Button::A, Button::Up, Button::B] { menu.press(button); }
        assert_eq!(Buffs::decode(menu.kept(key))[42], 101, "capped view preserves a saved 100%");
        for button in [Button::Up, Button::A, Button::Down] { menu.press(button); }
        let f = check_focus(&menu, &editor, kind, 1, false);
        assert_eq!((f.conn[0].string_lossy().as_str(), f.conn[1].string_lossy().as_str()), ("On", "100%"));
        menu.press(Button::X);
        for button in [Button::Up, Button::X, Button::Down, Button::A, Button::Up] { menu.press(button); }
        assert_eq!(Buffs::decode(menu.kept(key))[42], 100, "Off stays at 99%");
        for button in [Button::Y, Button::B, Button::Up] { menu.press(button); }
        assert_eq!(Buffs::decode(menu.kept(key)), [0; buff::CELLS]);
    }
}

#[test]
fn olimar_columns_and_both_swap_controls_keep_their_positions_and_actions() {
    let kind = BuffKind::Olimar;
    let (mut menu, editor) = open(kind);
    let mut cells = [0; buff::CELLS];
    cells[32..39].copy_from_slice(&[1, 2, 5, 1, 2, 3, 4]);
    menu.set_kept(BUFF_KEYS[0], Buffs::encode(&cells));
    let f = check_focus(&menu, &editor, kind, 0, false);
    let items = layout(kind, f.buff_card().unwrap().1, 0);
    let values: Vec<_> = (0..6).map(|i| text_box(&items, |text| matches!(text, Text::Value(n) if *n == i))).collect();
    assert!(values[..3].windows(2).all(|pair| pair[0].x < pair[1].x));
    for (colour, maturity) in values[..3].iter().zip(&values[3..]) {
        assert_eq!(colour.x, maturity.x);
        assert!(colour.y > maturity.y);
    }
    let swatches = with_fill(&items, |fill| matches!(fill, Fill::Swatch(_)));
    assert_eq!(swatches.len(), 3);
    assert!(swatches.windows(2).all(|pair| pair[0].x < pair[1].x));
    text_box(&items, |text| matches!(text, Text::Caption(s) if s.contains("First to last")));

    for button in [Button::Right, Button::Right, Button::Down, Button::Down] {
        menu.press(button);
    }
    check_focus(&menu, &editor, kind, 7, false);
    menu.press(Button::A);
    let after = Buffs::decode(menu.kept(BUFF_KEYS[0]));
    assert_eq!(&after[32..39], &[1, 5, 2, 1, 3, 2, 4]);
    menu.press(Button::Left);
    check_focus(&menu, &editor, kind, 6, false);
    menu.press(Button::A);
    let after = Buffs::decode(menu.kept(BUFF_KEYS[0]));
    assert_eq!(&after[32..39], &[5, 1, 2, 3, 1, 2, 4]);
    menu.press(Button::Down);
    check_focus(&menu, &editor, kind, 8, false);
}

#[test]
fn shulk_arts_form_one_column_with_ordered_coloured_chips() {
    let (menu, editor) = open(BuffKind::Shulk);
    let frame = card_frame(&menu, &editor);
    let (kind, codes, focus) = frame.buff_card().unwrap();
    let mut items = Vec::new();
    over_grid(&frame, kind, codes, focus, |item| items.push(item));
    let rows: Vec<_> = buff::defs(kind).iter().enumerate().map(|(i, def)| {
        let label = text_box(&items, |text| matches!(text, Text::Field(n) if *n == i));
        (field_label(def), label)
    }).collect();
    let caption = text_box(&items, |text| matches!(text, Text::Caption("Monado Arts")));
    assert!(caption.y - caption.h / 2.0 > rows[0].1.y + rows[0].1.h / 2.0);
    assert_eq!(rows.iter().map(|(name, _)| *name).collect::<Vec<_>>(), ["Jump", "Speed", "Shield", "Buster", "Smash"]);
    assert!(rows.windows(2).all(|pair| pair[0].1.x == pair[1].1.x && pair[0].1.y > pair[1].1.y),
        "Arts must form one vertical column: {rows:?}");

    let chips: Vec<_> = tile_rects(&items).filter_map(|(bounds, fill, _)| match fill {
        Fill::Swatch(swatch) => Some((bounds, swatch)),
        _ => None,
    }).collect();
    let symbols: Vec<_> = items.iter().filter_map(|item| match item {
        Item::Text { bounds, text: Text::Symbol(symbol) } => Some((*symbol, bounds)),
        _ => None,
    }).collect();
    let expected = [
        ("翔", [66, 172, 88, 255]),
        ("疾", [66, 136, 223, 255]),
        ("盾", [213, 173, 49, 255]),
        ("斬", [159, 90, 199, 255]),
        ("撃", [223, 68, 72, 255]),
    ];
    assert_eq!(chips.len(), expected.len());
    assert_eq!(symbols.len(), expected.len() * usize::from(SHOW_ART_SYMBOLS));
    for (i, (((_, label), (chip, swatch)), (kanji, colour))) in rows.into_iter().zip(chips).zip(expected).enumerate() {
        if let Some(&(symbol, bounds)) = symbols.get(i) {
            assert_eq!(symbol, kanji);
            assert_eq!((bounds.x, bounds.y), (chip.x, chip.y));
            assert!(contains(chip, bounds));
            assert_text_fits(symbol, p::IDX_BUFF_OVERLAY_LABEL, bounds.w);
        }
        assert_eq!(p::text_width(kanji.encode_utf16()), p::FONT.0);
        assert_eq!(swatch.draw(*chip, false), (*chip, colour));
        assert_eq!(swatch.material, None);
        assert_eq!(chip.w, chip.h);
        assert_eq!(chip.y, label.y);
        assert!(tile_rects(&items).any(|(bounds, fill, _)| matches!(fill, Fill::Border)
            && (bounds.y - chip.y).abs() <= chip.h / 2.0
            && chip.x + chip.w / 2.0 < bounds.x - bounds.w / 2.0
            && bounds.x + bounds.w / 2.0 < label.x - label.w / 2.0),
            "the checkbox goes between the chip and name");
    }
}

#[test]
fn shulk_summary_tracks_the_selected_arts_for_each_role() {
    let (mut menu, editor) = open(BuffKind::Shulk);
    let natural = layout(BuffKind::Shulk, &[], 0);
    let natural_plate = natural.iter().find_map(|item| match item {
        Item::Backdrop(bounds) => Some(bounds),
        _ => None,
    }).unwrap();
    let check = |menu: &Menu, selected: &[u8], expected: &[&str]| {
        let frame = card_frame(menu, &editor);
        let (kind, codes, focus) = frame.buff_card().unwrap();
        assert_eq!(codes, selected);
        let local = layout(kind, codes, focus);
        check_layout(kind, codes, focus, &local);
        assert!(local.iter().any(|item| matches!(item, Item::Backdrop(bounds) if bounds == natural_plate)));
        let mut items = Vec::new();
        over_grid(&frame, kind, codes, focus, |item| items.push(item));
        let strokes = tile_rects(&items).filter(|(_, fill, _)| matches!(fill, Fill::Check)).count();
        assert_eq!(strokes, 2 * selected.iter().filter(|&&code| code == 1).count());
        let last_row = text_box(&items, |text| matches!(text, Text::Field(4)));
        let lines: Vec<_> = items.iter().filter_map(|item| match item {
            Item::Text { bounds, text: Text::Caption(s) } if *s != "Monado Arts" => {
                assert!(bounds.y + bounds.h / 2.0 < last_row.y - last_row.h / 2.0);
                Some(*s)
            }
            _ => None,
        }).collect();
        assert_eq!(lines.as_slice(), expected, "role {}", menu.buffs_cpu());
    };

    let natural = [0; 5];
    let all = [1; 5];
    check(&menu, &natural, &[]);
    menu.press(Button::A);
    check(&menu, &[1, 0, 0, 0, 0], &["Activates Jump"]);
    menu.press(Button::Down);
    menu.press(Button::A);
    check(&menu, &[1, 1, 0, 0, 0], &["Randomly activates one of 2 selected Arts"]);
    for _ in 0..3 {
        menu.press(Button::Down);
        menu.press(Button::A);
    }
    check(&menu, &all, &["Randomly activates one of 5 selected Arts"]);

    menu.press(Button::ZR);
    check(&menu, &natural, &[]);
    for _ in 0..4 {
        menu.press(Button::Down);
    }
    menu.press(Button::A);
    check(&menu, &[0, 0, 0, 0, 1], &["Activates Smash"]);
    menu.press(Button::Up);
    menu.press(Button::A);
    check(&menu, &[0, 0, 0, 1, 1], &["Randomly activates one of 2 selected Arts"]);
    for _ in 0..3 {
        menu.press(Button::Up);
        menu.press(Button::A);
    }
    check(&menu, &all, &["Randomly activates one of 5 selected Arts"]);
    menu.press(Button::Y);
    check(&menu, &natural, &[]);
    menu.press(Button::ZR);
    check(&menu, &all, &["Randomly activates one of 5 selected Arts"]);
}

#[test]
fn hero_ticks_are_a_two_by_two_checklist_above_the_mp_track() {
    let items = layout(BuffKind::Hero, &[1, 1, 0, 0, 101], 4);
    let labels: Vec<_> = (0..4).map(|i| text_box(&items, |text| matches!(text, Text::Field(n) if *n == i))).collect();
    assert!(labels[0].x < labels[1].x && labels[0].y == labels[1].y);
    assert_eq!(labels[0].x, labels[2].x);
    assert_eq!(labels[1].x, labels[3].x);
    assert!(labels[2].y == labels[3].y && labels[0].y > labels[2].y);
    let checks: Vec<_> = tile_rects(&items).filter(|(_, fill, _)| matches!(fill, Fill::Check)).collect();
    assert_eq!(checks.len(), 4);
    assert!(checks.as_chunks::<2>().0.iter().all(|[a, b]| a.2 * b.2 < 0.0));
    let track = with_fill(&items, |fill| matches!(fill, Fill::Track))[0];
    assert!(track.y < labels[2].y);
}

#[test]
fn steve_materials_use_seven_distinct_swatches_and_count_pills_without_bars() {
    let items = layout(BuffKind::Steve, &[21, 13, 16, 9, 5, 3, 6, 6, 6, 3, 1], 0);
    let mut colors: Vec<_> = tile_rects(&items).filter_map(|(_, fill, _)| match fill {
        Fill::Swatch(swatch) => Some(swatch.fallback),
        _ => None,
    }).collect();
    assert_eq!(colors.len(), 7);
    colors.sort_unstable();
    colors.dedup();
    assert_eq!(colors.len(), 7);
    for cap in ["Materials", "Tools"] {
        text_box(&items, |text| matches!(text, Text::Caption(name) if *name == cap));
    }
    let positions: Vec<_> = (0..11).map(|i| text_box(&items, |text| matches!(text, Text::Value(n) if *n == i))).collect();
    assert!(positions[..4].windows(2).all(|pair| pair[0].x < pair[1].x && pair[0].y == pair[1].y));
    for (top, bottom) in positions[..3].iter().zip(&positions[4..7]) {
        assert_eq!(top.x, bottom.x);
        assert!(top.y > bottom.y);
    }
    assert!(positions[7..].windows(2).all(|pair| pair[0].y > pair[1].y));
    assert!(tile_rects(&items).count() <= 44);
    assert!(with_fill(&items, |fill| matches!(fill, Fill::Track | Fill::Handle | Fill::Progress)).is_empty());
}

#[test]
fn steve_picture_tiles_follow_all_seven_materials_regardless_of_counts() {
    let (mut menu, editor) = open(BuffKind::Steve);
    let expected = [
        (2, 0), (7, 1), (12, 2),
        (17, 3), (22, 4), (27, 5),
        (32, 6),
    ];
    for codes in [[0; 7], [21, 13, 16, 9, 5, 3, 6]] {
        let mut cells = [0; buff::CELLS];
        cells[48..55].copy_from_slice(&codes);
        menu.set_kept(BUFF_KEYS[0], Buffs::encode(&cells));
        let frame = card_frame(&menu, &editor);
        let mut wanted = Vec::new();
        pictures(&frame, |slot, picture| wanted.push((slot, picture)));
        assert_eq!(wanted, expected);

        let items = layout(BuffKind::Steve, frame.buff_card().unwrap().1, 0);
        let tiles: Vec<_> = tile_rects(&items).collect();
        assert_eq!(tiles.len(), 44);
        for (i, (tile, picture)) in wanted.into_iter().enumerate() {
            let (&bounds, &Fill::Swatch(swatch), _) = tiles[tile] else {
                panic!("swatch missing on tile {tile}")
            };
            assert_eq!(swatch.material, Some(picture));
            let (fallback, color) = swatch.draw(bounds, false);
            let (bound, tint) = swatch.draw(bounds, true);
            assert_eq!(color, swatch.fallback);
            assert_eq!(tint, [255; 4]);
            assert_eq!((fallback.x, fallback.y), (bound.x, bound.y));
            assert_eq!(fallback.w, fallback.h);
            assert!(bound.h >= 48.0);
            assert_eq!(bound.w, bound.h * if picture == 1 { 2.0 } else { 1.0 });
            let label = text_box(&items, |text| matches!(text, Text::CenteredField(n) if *n == i));
            assert!(bound.y - bound.h / 2.0 > label.y + label.h / 2.0);
            assert!(contains(tiles[tile - 1].0, &bound), "picture exceeds its material cell");
        }
    }
    menu.press(Button::B);
    let grid = card_frame(&menu, &editor);
    assert!(grid.tile_roster_grid && grid.buff_card().is_none());
    pictures(&grid, |slot, picture| panic!("grid tile {slot} wanted {picture:?}"));
}

#[test]
fn every_olimar_slot_draws_its_original_colour_or_neutral_without_pictures() {
    const CODE_COLORS: [(u8, [u8; 4]); 8] = [
        (0, [110, 115, 128, 255]), // Natural
        (1, [236, 72, 76, 255]),   // Red
        (2, [249, 204, 71, 255]),  // Yellow
        (3, [88, 141, 243, 255]),  // Blue
        (4, [240, 238, 229, 255]), // White
        (5, [173, 101, 213, 255]), // Purple
        (6, [110, 115, 128, 255]), // None
        (255, [110, 115, 128, 255]),
    ];
    let (menu, editor) = open(BuffKind::Olimar);
    let mut frame = card_frame(&menu, &editor);
    for start in 0..CODE_COLORS.len() {
        let expected = core::array::from_fn::<_, 3, _>(|slot| CODE_COLORS[(start + slot) % CODE_COLORS.len()]);
        let mut codes = [0; 9];
        for (slot, &(code, _)) in expected.iter().enumerate() {
            codes[slot] = code;
        }
        codes[8] = 5; // The next-to-pluck code does not add a slot swatch.
        frame.set_buff_card(BuffKind::Olimar, &codes, 0);
        let mut requested = Vec::new();
        pictures(&frame, |slot, picture| requested.push((slot, picture)));
        assert!(requested.is_empty(), "Olimar colours {expected:?} requested pictures: {requested:?}");

        let items = layout(BuffKind::Olimar, frame.buff_card().unwrap().1, 0);
        let swatches: Vec<_> = tile_rects(&items).filter_map(|(bounds, fill, _)| match fill {
            Fill::Swatch(swatch) => Some((*bounds, *swatch)),
            _ => None,
        }).collect();
        assert_eq!(swatches.len(), 3);
        for (slot, ((bounds, swatch), (code, color))) in swatches.into_iter().zip(expected).enumerate() {
            assert_eq!(swatch.material, None, "slot {slot} code {code}");
            assert_eq!(swatch.draw(bounds, false), (bounds, color));
            assert_eq!(swatch.draw(bounds, true), (bounds, color));
            let label = text_box(&items, |text| matches!(text, Text::CenteredField(n) if *n == slot));
            let value = text_box(&items, |text| matches!(text, Text::Value(n) if *n == slot));
            assert_eq!(bounds.w, bounds.h);
            assert!((bounds.x - value.x).abs() + bounds.w / 2.0 <= value.w / 2.0);
            assert!(bounds.y + bounds.h / 2.0 < label.y - label.h / 2.0);
            assert!(bounds.y - bounds.h / 2.0 > value.y + value.h / 2.0);
        }
    }
}

#[test]
fn each_olimar_swatch_has_one_matching_plate_with_room_for_its_maturity_shape() {
    for (codes, expected) in [
        ([4, 5, 1, 0, 0, 0], [2, 2, 2]), // Natural maturity
        ([0, 6, 1, 1, 2, 255], [2, 2, 2]), // No explicit colour or invalid maturity
        ([4, 5, 1, 1, 2, 3], [3, 3, 3]),
    ] {
        let items = layout(BuffKind::Olimar, &codes, 0);
        let swatches = with_fill(&items, |fill| matches!(fill, Fill::Swatch(_)));
        assert_eq!(swatches.len(), 3);
        for (swatch, count) in swatches.into_iter().zip(expected) {
            let plates: Vec<_> = tile_rects(&items).filter_map(|(bounds, fill, _)| {
                (*fill == Fill::Border && bounds.x - bounds.w / 2.0 > swatch.x + swatch.w / 2.0
                    && bounds.y == swatch.y && bounds.w == swatch.w && bounds.h == swatch.h).then_some(bounds)
            }).collect();
            let plate = plates.first().expect("maturity plate beside the swatch");
            assert!(plate.x - swatch.x <= swatch.w + 16.0);
            assert_eq!(plates.iter().filter(|other| other.x - swatch.x <= swatch.w + 16.0).count(), 1);
            assert_eq!(tile_rects(&items).filter(|(bounds, _, _)| contains(plate, bounds)).count(), count,
                "each plate has a border and flat surface, plus one shape when colour and maturity are known");
        }
    }
}

#[test]
fn all_olimar_maturities_are_labelled_chips_below_their_colour() {
    let (mut menu, editor) = open(BuffKind::Olimar);
    let names = ["Natural", "Leaf", "Bud", "Flower"];
    for start in 0..names.len() {
        let mut cells = [0; buff::CELLS];
        cells[32..35].copy_from_slice(&[4, 5, 0]);
        for slot in 0..3 {
            cells[35 + slot] = ((start + slot) % names.len()) as u8;
        }
        menu.set_kept(BUFF_KEYS[0], Buffs::encode(&cells));
        let frame = card_frame(&menu, &editor);
        let items = layout(BuffKind::Olimar, frame.buff_card().unwrap().1, 0);
        for slot in 0..3 {
            let index = 3 + slot;
            assert_eq!(frame.conn[index].string_lossy(), names[(start + slot) % names.len()]);
            let colour = text_box(&items, |text| matches!(text, Text::Value(n) if *n == slot));
            let maturity = text_box(&items, |text| matches!(text, Text::Value(n) if *n == index));
            assert_eq!(colour.x, maturity.x);
            assert!(colour.y > maturity.y);
            assert!(tile_rects(&items).any(|(bounds, fill, _)| *fill == Fill::Surface
                && bounds.x == maturity.x && bounds.y == maturity.y && contains(bounds, maturity)));
        }
    }
}

#[test]
fn cloud_limit_distinguishes_natural_zero_partial_and_full_on_one_track() {
    for (code, ratio) in [(0, None), (1, Some(0.0)), (31, Some(0.3)), (101, Some(1.0))] {
        let items = layout(BuffKind::Cloud, &[code], 0);
        let tracks = with_fill(&items, |fill| matches!(fill, Fill::Track));
        let [track] = tracks.as_slice() else { panic!("one Limit track") };
        let handles = with_fill(&items, |fill| matches!(fill, Fill::Handle));
        if let Some(ratio) = ratio {
            let [handle] = handles.as_slice() else { panic!("one configured Limit handle") };
            let expected = track.x + (ratio - 0.5) * track.w;
            assert!((handle.x - expected).abs() <= handle.w / 2.0, "Limit {code}: {} vs {expected}", handle.x);
        } else {
            assert!(handles.is_empty(), "Natural has an empty track");
        }
    }
}

#[test]
fn robin_has_five_simultaneous_bars_and_min_min_has_two_arm_sections() {
    let robin = layout(BuffKind::Robin, &[9, 21, 7, 11, 4], 0);
    let tracks = with_fill(&robin, |fill| matches!(fill, Fill::Track));
    let handles = with_fill(&robin, |fill| matches!(fill, Fill::Handle));
    assert_eq!((tracks.len(), handles.len()), (5, 5));
    assert!(tracks.windows(2).all(|pair| pair[0].y > pair[1].y));
    for (track, handle) in tracks.iter().zip(&handles) {
        assert!((handle.x - (track.x + track.w / 2.0)).abs() <= handle.w / 2.0);
    }

    let arms = layout(BuffKind::MinMin, &[1, 3], 1);
    let left = text_box(&arms, |text| matches!(text, Text::Caption(caption) if caption.contains("Left")));
    let right = text_box(&arms, |text| matches!(text, Text::Caption(caption) if caption.contains("Right")));
    let first = text_box(&arms, |text| matches!(text, Text::Value(0)));
    let second = text_box(&arms, |text| matches!(text, Text::Value(1)));
    assert!(left.y > first.y && first.y > right.y && right.y > second.y);
}

/// The header (title, role plate, reset cue) ends at y = 414. The first content starts right under it on every card.
#[test]
fn content_starts_just_under_the_header() {
    for kind in buff::DEFS.iter().map(|d| d.fighter) {
        let items = layout(kind, &[], 0);
        let edges = items.iter().filter_map(|item| match item {
            Item::Rect { bounds, .. } => Some(bounds),
            Item::Text { bounds, text } if !matches!(text, Text::Title | Text::Reset) => Some(bounds),
            _ => None,
        });
        let top = edges.map(|r| r.y + r.h / 2.0).fold(f32::MIN, f32::max);
        assert!((384.0..=400.0).contains(&top), "{kind:?}: content starts at {top}");
    }
}

/// The opened card is layered over the same published roster in both console layouts and game modes.
#[test]
fn every_buff_card_keeps_the_focused_roster_grid_and_chrome() {
    let roster = RosterGrid::new(Role::Player);
    let mut player = [0; buff::CELLS];
    player[4] = 1; // Joker for Player
    let mut cpu = [0; buff::CELLS];
    cpu[6] = 31; // Cloud for CPU
    let cell_of = |kind| {
        (0..crate::engine::swap::roster_grid::CELLS)
            .find(|&i| roster.info(i).and_then(|c| c.kind()) == Some(kind as u32))
            .expect("buff fighter on the portrait grid")
    };

    for waiting_room in [false, true] {
        for console in [ConsoleMode::Docked, ConsoleMode::Handheld] {
            let mut menu = Menu::new(Settings::factory(), Env { console, waiting_room, ..Env::default() });
            while menu.page() != Page::Saves {
                menu.change_page(true);
            }
            menu.set_kept(BUFF_KEYS[0], Buffs::encode(&player));
            menu.set_kept(BUFF_KEYS[1], Buffs::encode(&cpu));
            menu.open_editor(Editor::Buffs);
            let Some(Screen::Grid { layout, page, .. }) = menu.screen().copied() else { panic!("Buffs roster") };
            let mut editor = RosterEditor::new(RosterUse::Buffs);
            for defs in buff::DEFS.chunk_by(|a, b| a.fighter == b.fighter) {
                let kind = defs[0].fighter;
                let cell = cell_of(kind);
                menu.top(Screen::Grid { layout, page, cell });
                let grid = card_frame(&menu, &editor);
                assert_eq!((grid.view, grid.crumb.string_lossy().as_str()), (View::Tiles, "Saves  >  Buffs   page 1 of 1"));
                assert_eq!(usize::from(grid.tile_focus), cell);
                assert_eq!(grid.tile_n[cell], kind as u16);
                assert!(!grid.tiles[cell].is_empty());
                assert_eq!(grid.tile_badges[0][cell_of(BuffKind::Joker)].string_lossy(), "+");
                assert_eq!(grid.tile_badges[1][cell_of(BuffKind::Cloud)].string_lossy(), "+");

                menu.press(Button::A);
                let (requested, button) = menu.take_roster_press().expect("opening roster press");
                editor.apply(&mut menu, usize::from(requested), button);
                for role in [false, true] {
                    if role { menu.press(Button::ZR); }
                    let card = card_frame(&menu, &editor);
                    assert_eq!(card.view, View::Tiles, "{kind:?}: keep the grid while the card is open");
                    assert!(card.tile_roster_grid);
                    let (shown, codes, focus) = card.buff_card().expect("open Buffs card");
                    assert_eq!((shown, codes.len(), focus), (kind, defs.len(), 0));
                    assert_eq!((card.tile_cols, card.tile_rows, card.tile_centre_last),
                        (grid.tile_cols, grid.tile_rows, grid.tile_centre_last));
                    assert_eq!((card.tile_count, card.tile_focus, card.tile_sig),
                        (grid.tile_count, grid.tile_focus, grid.tile_sig));
                    assert_eq!(card.tile_n, grid.tile_n);
                    assert_eq!(card.tiles, grid.tiles);
                    assert_eq!(card.tile_state, grid.tile_state);
                    assert_eq!(card.tile_badges, grid.tile_badges);
                    assert_eq!(card.tile_stripes, grid.tile_stripes);
                    assert_eq!(card.tile_solo, grid.tile_solo);
                    assert_eq!((card.crumb, card.title, card.tabs, card.tab_count, card.tab_active),
                        (grid.crumb, grid.title, grid.tabs, grid.tab_count, grid.tab_active));
                    assert_eq!(card.tile_cpu, role);
                    assert_eq!((card.role_tab, card.role_keys), (Some(u8::from(role)), p::RoleKeys::ZR));
                    assert_eq!(card.help[1].string_lossy(), if role { "Editing the CPU buffs." } else { "Editing the Player buffs." });
                }

                menu.press(Button::B);
                let closed = card_frame(&menu, &editor);
                assert!(closed.buff_card().is_none() && closed.conn_head.is_empty());
                assert_eq!((closed.tile_focus, closed.tile_sig, closed.crumb), (grid.tile_focus, grid.tile_sig, grid.crumb));
                assert!(closed.tile_cpu);
                menu.press(Button::ZR);
            }
            menu.press(Button::B);
            let saves = card_frame(&menu, &editor);
            assert_ne!(saves.view, View::Tiles);
            assert!(saves.conn_head.is_empty());
        }
    }
}

#[test]
fn the_buff_card_keeps_the_size_of_each_published_frame() {
    assert_eq!(core::mem::size_of::<Frame>(), 18_400);
    assert_eq!(p::specs().len(), 1731);
}
}

