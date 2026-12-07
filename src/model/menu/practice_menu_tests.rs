//! rc.15 practice menu (`docs/DECISIONS.md`, "rc.15 practice menu", 2026-11-18; the approved mockup, Q1–Q4 A): one row per
//! game on Practice games, a sub-screen each with Start first, Start / Stop as menu actions, no Off choices, CPU during a
//! game in two screens, and old settings files that load as they are.
lib_unit_tests! {
use super::*;
use crate::model::frame::{Frame, Tone};

fn menu() -> Menu {
    Menu::new(Settings::factory(), Env::default())
}

fn running(game: Game) -> Menu {
    Menu::new(Settings::factory(), Env { running: Some(game), ..Env::default() })
}

fn frame(m: &Menu) -> Frame {
    let mut f = Frame::new();
    crate::model::screens::frame_of(m, &mut f, |_| "Stage");
    f
}

fn row(title: &str, group: u8) -> usize {
    ROWS.iter().position(|r| r.title == title && r.group == group).unwrap_or_else(|| panic!("row {title} in {group}"))
}

/// The Practice games list on Fighters & Stages, with the cursor on `game`'s row.
fn on_list(m: &mut Menu, game: Game) {
    for _ in 0..6 {
        if m.page() == Page::FightersStages {
            break;
        }
        m.press(Button::R);
    }
    let target = row(game.title(), table::GAMES);
    for _ in 0..=m.entry_count(Page::FightersStages) {
        if m.focus() == Some(Entry::Row(target)) {
            return;
        }
        m.press(Button::Down);
    }
    panic!("{} is not on the page", game.title());
}

/// `game`'s sub-screen, opened from the list.
fn opened(game: Game) -> Menu {
    let mut m = menu();
    on_list(&mut m, game);
    m.press(Button::A);
    m
}

fn titles(group: u8) -> Vec<&'static str> {
    ROWS.iter().filter(|r| r.group == group).map(|r| r.title).collect()
}

fn focus_row(m: &mut Menu, id: &str) -> usize {
    for _ in 0..=m.entry_count(m.page()) {
        if let Some(row) = m.focused_row().filter(|&row| ROWS[row].id == id) {
            return row;
        }
        m.press(Button::Down);
    }
    panic!("row {id} is not focusable on {:?}", m.page());
}

#[test]
fn bridge_page_list_counts_only_cursor_stops_and_writes_drawn_values() {
    use crate::model::bridge_state::list_view;
    let mut m = menu();
    let first = m.cursor();
    let view = list_view(&m);
    assert_eq!((view.id.as_str(), view.index), ("page", Some(0)));
    assert_ne!(m.cursor(), view.index.unwrap(), "the first group header is skipped");
    let mut stops = vec![first];
    loop {
        m.press(Button::Down);
        if m.cursor() == first { break; }
        assert!(!stops.contains(&m.cursor()));
        stops.push(m.cursor());
        assert_eq!(list_view(&m).index, Some(stops.len() - 1));
    }
    assert_eq!(view.count, stops.len());
    m.press(Button::Down);
    assert_eq!(list_view(&m).index, Some(1));
    m.press(Button::Up);
    m.press(Button::Up);
    assert_eq!(list_view(&m).index, Some(view.count - 1));
    assert!(matches!(m.focus(), Some(Entry::ResetPage(_))));
    assert_eq!(list_view(&m).value, "");

    let row = focus_row(&mut m, "stale_dodges");
    assert!(matches!(ROWS[row].control, Control::Toggle));
    let before = list_view(&m).value;
    m.press(Button::Right);
    let after = list_view(&m).value;
    assert!(matches!((before.as_str(), after.as_str()), ("[OFF]", "[ON]") | ("[ON]", "[OFF]")));

    let mut m = menu();
    m.press(Button::R);
    m.press(Button::R);
    assert_eq!(m.page(), Page::Recording);
    assert!(matches!(m.focus(), Some(Entry::Group(_))));
    assert_eq!(list_view(&m).value, "");
}

#[test]
fn bridge_game_lists_match_in_training_and_waiting_rooms() {
    use crate::model::bridge_state::list_view;
    for (game, group, count, want) in [
        (Game::GuardEdge, table::EDGE, 11, &["Start", "CPU fighter and mode", "Reaction", "Set up…", "Saved set-ups", "Save this set-up…", "Under the stage", "CPU percent", "CPU midair jumps", "Attempts", "Zoom landing window"][..]),
        (Game::Juggler, table::JUGGLE, 8, &["Start", "CPU fighter and mode", "Reaction", "Set up…", "Saved set-ups", "Save this set-up…", "Attempts", "Zoom landing window"][..]),
    ] {
        for waiting_room in [false, true] {
            let mut m = Menu::new(Settings::factory(), Env { waiting_room, ..Env::default() });
            on_list(&mut m, game);
            m.press(Button::A);
            let view = list_view(&m);
            assert_eq!(view.id, format!("rows/{group}"));
            assert_eq!((view.count, view.index, view.value.as_str()), (count, Some(0), ">"));
            assert_eq!(m.sub_rows(group).map(|r| ROWS[r].title).collect::<Vec<_>>(), want);
            for index in 1..want.len() {
                m.press(Button::Down);
                assert_eq!(list_view(&m).index, Some(index));
            }
            m.press(Button::Down);
            assert_eq!(list_view(&m).index, Some(0));
        }
    }
}

#[test]
fn guard_the_edge_lists_its_two_start_options() {
    assert_eq!(titles(table::EDGE), ["Start", "CPU fighter and mode", "Reaction", "Set up…", "Saved set-ups", "Save this set-up…", "Under the stage", "CPU percent",
        "CPU midair jumps", "Attempts", "Zoom landing window"]);
    let under = &ROWS[row("Under the stage", table::EDGE)];
    assert_eq!(under.id, "edge_under");
    assert!(matches!(under.control, Control::Toggle));
    assert_eq!(under.help, "Off (default): the CPU start must be beside the stage.\nOn: A also takes a point under the stage.");
    let jumps = &ROWS[row("CPU midair jumps", table::EDGE)];
    assert_eq!(jumps.id, "edge_jumps");
    assert!(matches!(jumps.control, Control::Dropdown(["Kept", "Used"])));
    assert_eq!(jumps.help, "Kept (default): the CPU starts with its midair jumps.\nUsed: it starts with every midair jump already spent.");
    for r in [under, jumps] {
        let (a, b) = r.help_lines();
        assert!(!b.is_empty() && a.chars().count() <= 67 && b.chars().count() <= 67, "{}", r.title);
    }
    // Both are Guard the Edge's: Juggler has neither.
    assert!(ROWS.iter().all(|r| r.group != table::JUGGLE || !matches!(r.id, "edge_under" | "edge_jumps")));
    assert_eq!(ROWS.iter().filter(|r| matches!(r.id, "edge_under" | "edge_jumps")).count(), 2);
}

#[test]
fn bridge_dropdown_and_slider_follow_the_active_screen() {
    use crate::model::bridge_state::{list_view, ListView};
    let mut m = opened(Game::GuardEdge);
    let index = m.sub_rows(table::EDGE).position(|r| ROWS[r].title == "Attempts").unwrap();
    for _ in 0..index { m.press(Button::Down); }
    let row = m.sub_rows(table::EDGE).nth(index).unwrap();
    let before = list_view(&m).value;
    m.press(Button::Right);
    let after = list_view(&m).value;
    assert_eq!((before.as_str(), after.as_str()), ("<  10  >", "<  20  >"));
    let chosen = match m.value(row) { RowValue::Choice(Some(index)) => index, other => panic!("{other:?}") };
    m.press(Button::A);
    let popup = list_view(&m);
    assert_eq!(popup.id, format!("popup/{}", ROWS[row].id));
    assert_eq!((popup.count, popup.index, popup.value.as_str()), (m.option_count(row), Some(chosen), ""));

    let mut m = opened(Game::Tech);
    let slider = m.sub_rows(table::game_group(Game::Tech)).position(|r| ROWS[r].title == "Damage range").unwrap();
    for _ in 0..slider { m.press(Button::Down); }
    m.press(Button::A);
    assert!(matches!(m.screen(), Some(Screen::Slider { .. })));
    assert_eq!(m.focus_list(), None);
    assert_eq!(list_view(&m), ListView::default());
}

#[test]
fn games_list_is_one_row_per_game() {
    let list: Vec<_> = ROWS.iter().filter(|r| r.group == table::GAMES).map(|r| r.control).collect();
    assert_eq!(list.len(), Game::ALL.len());
    for (control, game) in list.iter().zip(Game::ALL) {
        assert!(matches!(control, Control::Game(g) if *g == game), "{control:?}");
    }
    assert_eq!(titles(table::GAMES), ["Eggs-ercise", "Break the Targets", "Tech practice", "Mash out", "Parry practice", "Guard the Edge", "Juggler", "Ledge Trap"]);
    // The games' sub groups are not sections of the page: the left column ends with Practice games.
    let m = menu();
    let groups: Vec<&str> = (0..m.entry_count(Page::FightersStages))
        .filter_map(|i| match m.entry(Page::FightersStages, i) {
            Some(Entry::Group(g)) => Some(GROUPS[g].title),
            _ => None,
        })
        .collect();
    // Parry practice (slot 6) left its temporary section for its own sub-screen.
    assert_eq!(groups, ["Player 1 and CPU", "Extras", "Stages", "Loading", "Practice games"]);
    for game in Game::ALL {
        let g = usize::from(table::game_group(game));
        assert!(GROUPS[g].sub && GROUPS[g].page == Page::FightersStages && GROUPS[g].title == game.title());
    }
}

#[test]
fn guard_the_edge_and_juggler_show_in_a_waiting_room() {
    let mut screens = Vec::new();
    for env in [Env::default(), Env { waiting_room: true, ..Env::default() }] {
        let m = Menu::new(Settings::factory(), env);
        let games: Vec<_> = (0..m.entry_count(Page::FightersStages))
            .filter_map(|index| match m.entry(Page::FightersStages, index) {
                Some(Entry::Row(row)) if ROWS[row].group == table::GAMES => Some(ROWS[row].title),
                _ => None,
            })
            .collect();
        assert_eq!(games, ["Eggs-ercise", "Break the Targets", "Tech practice", "Mash out", "Parry practice", "Guard the Edge", "Juggler", "Ledge Trap"]);
        let mut visible = Vec::new();
        for game in [Game::GuardEdge, Game::Juggler] {
            let mut m = Menu::new(Settings::factory(), env);
            on_list(&mut m, game);
            m.press(Button::A);
            let group = table::game_group(game);
            assert_eq!(m.screen(), Some(&Screen::Rows { group, cursor: 0 }));
            let titles: Vec<_> = m.sub_rows(group).map(|row| ROWS[row].title).collect();
            assert!(!titles.is_empty());
            assert!(titles.contains(&"CPU fighter and mode"));
            visible.push(titles);
        }
        screens.push(visible);
    }
    assert_eq!(screens[0], screens[1]);
}

#[test]
fn trap_options_list_normal_first() {
    assert_eq!(titles(table::TRAP), [
        "Start", "CPU fighter and level", "Set up…", "Saved set-ups", "Save this set-up…", "Ledge options", "Ledge Delay",
        "Fail after", "Round time", "CPU percent", "Attempts",
    ]);
    let mut m = opened(Game::LedgeTrap);
    let options = row("Ledge options", table::TRAP);
    let Control::MultiSelect(labels) = ROWS[options].control else { panic!("not a checklist") };
    assert_eq!(labels, ["Neutral Getup", "Roll", "Jump", "Getup Attack"]);
    assert_eq!(m.get("trap_options"), &[1, 1, 1, 1]);
    let delay = row("Ledge Delay", table::TRAP);
    assert_eq!(ROWS[delay].id, "ledge_delay");
    m.activate(delay);
    assert!(matches!(m.screen(), Some(Screen::Delay { .. })));
    m.press(Button::A);
    assert_eq!(m.get("ledge_delay")[0], 1);
    assert_eq!(m.settings().menu.get("ledge_delay").unwrap()[0], 1);
}

#[test]
fn trap_runs_the_same_in_training_and_waiting() {
    use crate::model::bridge_state::list_view;
    use crate::model::cpu::{facts::FrameFacts, ids::{C, Table}, role::{FighterKey, Scene}, settings::Weights, state::Cpu, status::Situation};
    let mut views = Vec::new();
    for env in [Env::default(), Env { waiting_room: true, ..Env::default() }] {
        let mut m = Menu::new(Settings::factory(), env);
        let games: Vec<_> = (0..m.entry_count(Page::FightersStages)).filter_map(|index| match m.entry(Page::FightersStages, index) {
            Some(Entry::Row(row)) if ROWS[row].group == table::GAMES => Some(ROWS[row].title),
            _ => None,
        }).collect();
        assert_eq!(games.last(), Some(&"Ledge Trap"));
        on_list(&mut m, Game::LedgeTrap);
        m.press(Button::A);
        let mut rows = Vec::new();
        for _ in 0..m.sub_rows(table::TRAP).count() {
            rows.push(list_view(&m));
            m.press(Button::Down);
        }
        views.push(rows);
    }
    assert_eq!(views[0], views[1]);
    let mut training = Cpu::factory(77);
    let mut waiting = Cpu::factory(77);
    waiting.scene = Scene::Lobby;
    let ids = Table::with(&[
        (C::StatusCliffCatch, 40), (C::StatusCliffWait, 41), (C::StatusCliffEscape, 43),
        (C::TermContCliffClimb, 7), (C::TermContCliffAttack, 8),
    ]);
    training.ids = ids.clone();
    waiting.ids = ids;
    let keys = [FighterKey::new(1, false).unwrap(), FighterKey::new(4, false).unwrap()];
    let options = Weights([0, 1, 0, 0, 0, 0, 0, 0, 0, 0]);
    for frame in 0..25 {
        let facts = FrameFacts {
            status: 41, prev_status: 40, situation: Situation::Cliff, motion_frame: frame,
            cont_cliff_attack: true, ..FrameFacts::default()
        };
        assert_eq!(training.trap_frame(keys[0], &facts, options), waiting.trap_frame(keys[1], &facts, options));
        training.tick_clock();
        waiting.tick_clock();
    }
}

#[test]
fn a_game_row_opens_its_sub_screen_on_start() {
    for game in Game::ALL {
        let mut m = opened(game);
        assert_eq!(m.screen(), Some(&Screen::Rows { group: table::game_group(game), cursor: 0 }), "Q4: the cursor opens on Start");
        assert!(matches!(m.help_row().map(|r| r.control), Some(Control::Start(g)) if g == game));
        let f = frame(&m);
        assert_eq!(f.rows[0].label.string_lossy(), "Start");
        assert_eq!(f.crumb.string_lossy(), format!("Fighters & Stages  >  Practice games  >  {}", game.title()));
        assert_eq!(f.hint.string_lossy(), "L/R page   Up/Down move   ZL+Up/Down jump   Left/Right change   A open   Y reset row   B back");
        assert_eq!(f.group_count, 0, "no left column");
        m.press(Button::B);
        assert_eq!((m.screen(), m.is_closed()), (None, false), "B goes back to the list");
    }
}

/// Today's rows of each game, labels, controls and order, from `c212bc50`'s table: Start, then these.
#[test]
fn each_sub_screen_has_start_first_then_todays_rows() {
    let eggs = ["Start", "Eggs-ercise", "Breaks on", "Hitboxes", "Target", "Target speed", "Spawn area", "Off-stage zone…", "Moving paths", "Target expiry", "Hit streak", "CPU during a game"];
    let btt = ["Start", "Place targets", "Paths", "Hitboxes", "Saved layouts", "Run settings"];
    let tech = [
        "Start", "Tech practice", "Tech wizard", "Surface", "Tech point", "Damage", "Damage range", "Launch speed",
        "Launch speed range", "Hit damage", "Hit damage range", "Angle", "Angle range", "Start position", "Start range",
        "Time to contact", "Time range", "DI", "DI direction", "Facing", "Delay before launch", "Delay range", "Camera",
        "Skip wizard preview",
    ];
    for (game, want) in [(Game::Eggs, &eggs[..]), (Game::Btt, &btt[..]), (Game::Tech, &tech[..])] {
        let group = table::game_group(game);
        assert_eq!(titles(group), want, "{game:?}");
        let first = ROWS.iter().find(|r| r.group == group).unwrap();
        assert!(matches!(first.control, Control::Start(g) if g == game));
        assert_eq!(menu().sub_rows(group).count(), want.len());
        for r in ROWS.iter().filter(|r| r.group == group) {
            let (a, b) = r.help_lines();
            assert!(!b.is_empty() && a.chars().count() <= 67 && b.chars().count() <= 67, "{}", r.title);
        }
    }
    // The same keys and controls as before the move (the Off/On `btt` row is Start / Stop now).
    assert!(ROWS.iter().all(|r| r.id != "btt"), "the btt row is gone; its key stays in the file");
    let control = |id: &str, group: u8| ROWS.iter().find(|r| r.id == id && r.group == group).map(|r| r.control);
    assert!(matches!(control("eggsercise_break", table::game_group(Game::Eggs)), Some(Control::Dropdown(["Any attack", "Aerials", "Hits of 12%+"]))));
    assert!(matches!(control("btt_place", table::game_group(Game::Btt)), Some(Control::Editor(Editor::PlaceTargets))));
    assert!(matches!(control("tech_wizard", table::game_group(Game::Tech)), Some(Control::Editor(Editor::TechWizard))));
}


#[test]
fn practice_games_share_hitbox_menu_and_route_choices_to_the_owner() {
    for waiting_room in [false, true] {
        let settings = settings::parse(r#"{"menu":{"eggsercise_precision":{"selections":[
            {"key":{"kind":8,"motion":12345,"slot":2,"part":1,"line":26,"ordinal":1},"number":7}],
            "options":{"flash":true,"counters":true,"random":true}}}}"#).settings;
        let mut menu = Menu::new(settings, Env { waiting_room, btt_trace_available: true, ..Env::default() });
        let mut group_seen = None;
        for (game, entry) in [(Game::Eggs, "eggsercise_hitboxes"), (Game::Btt, "btt_hitboxes")] {
            on_list(&mut menu, game);
            menu.press(Button::A);
            focus_btt_subrow(&mut menu, entry);
            menu.press(Button::A);
            let Some(Screen::Rows { group, cursor: 0 }) = menu.screen().copied() else { panic!("Hitboxes did not open") };
            assert_eq!(*group_seen.get_or_insert(group), group, "one shared page");
            assert!(frame(&menu).crumb.string_lossy().ends_with(&format!("{}  >  Hitboxes", game.title())));
            let rows: Vec<_> = menu.sub_rows(group).map(|row| ROWS[row].title).collect();
            let mut expected = vec!["Record Trace", "Review Trace"];
            if game == Game::Eggs { expected.push("Selected names"); }
            expected.push("Target requirements");
            if game == Game::Eggs { expected.extend(["Quiz draw", "Pin name above P1"]); }
            expected.extend(["Projectiles break targets", "Wrong hit flash", "Accuracy tracking"]);
            assert_eq!(rows, expected);
            focus_btt_subrow(&mut menu, "btt_requirement");
            let requirement = menu.sub_rows(group).find(|&r| ROWS[r].id == "btt_requirement").unwrap();
            if game == Game::Eggs {
                assert!(menu.hitbox_label().starts_with("#7"));
                assert_eq!(menu.value(requirement), RowValue::Choice(Some(1)));
                menu.press(Button::Right);
                assert_eq!(menu.hitbox_label(), "Any hit");
                assert!(menu.settings().menu.egg_precision().options.any_hit);
                assert_eq!(menu.settings().menu.egg_precision().selections[0].number, 7);
                assert!(menu.outbox().course_options.is_none());
            } else {
                assert_eq!(menu.value(requirement), RowValue::Choice(Some(0)));
                assert!(!menu.hitbox_label().contains("#7"));
            }
            focus_btt_subrow(&mut menu, "btt_projectiles");
            let row = menu.sub_rows(group).find(|&row| ROWS[row].id == "btt_projectiles").unwrap();
            assert_eq!(menu.value(row), RowValue::Choice(Some(1)), "{game:?} has its own default");
            if game == Game::Eggs {
                menu.press(Button::Left);
                assert_eq!(menu.value(row), RowValue::Choice(Some(0)));
                assert_eq!(menu.settings().menu.get("btt_projectiles"), Some(&[0, 1][..]));
                assert_eq!(menu.settings().menu.get("eggsercise_projectiles"), Some(&[1, 0][..]));
            }
            menu.press(Button::B);
            assert_eq!(menu.help_row().unwrap().id, entry);
            menu.press(Button::B);
            assert_eq!(menu.help_row().unwrap().title, game.title());
        }
        for (id, action) in [("btt_record_trace", Editor::RecordTrace), ("btt_review_trace", Editor::ReviewTrace)] {
            let mut menu = Menu::new(Settings::factory(), Env { waiting_room, btt_trace_available: true, ..Env::default() });
            on_list(&mut menu, Game::Eggs);
            menu.press(Button::A);
            focus_btt_subrow(&mut menu, "eggsercise_hitboxes");
            menu.press(Button::A);
            focus_btt_subrow(&mut menu, id);
            menu.press(Button::A);
            let out = menu.take_outbox();
            assert!(menu.is_closed());
            assert_eq!((menu.hitbox_game(), out.target_trace, out.start), (Game::Eggs, Some(action), None));
        }
    }
}

#[test]
fn selected_name_keyboard_edits_caption_only() {
    let settings = settings::parse(r#"{"menu":{"eggsercise_precision":{"selections":[{"key":{"kind":1,"motion":123,"slot":1,"part":0,"line":17},"number":4}]}}}"#).settings;
    let mut menu = Menu::new(settings.clone(), Env { btt_trace_available: false, ..Env::default() });
    on_list(&mut menu, Game::Eggs);
    menu.press(Button::A);
    focus_btt_subrow(&mut menu, "eggsercise_hitboxes"); menu.press(Button::A);
    focus_btt_subrow(&mut menu, "eggsercise_names"); menu.press(Button::A);
    assert_eq!(menu.screen(), Some(&Screen::External(Editor::EggNames)));
    let (choice, default) = menu.egg_name_rows().remove(0);
    menu.rename_egg(choice, "tip");
    assert_eq!(menu.egg_name_rows(), [(choice, "tip".into())]);
    let saved = menu.commit_onto(&settings);
    assert_eq!(saved.menu.egg_precision(), settings.menu.egg_precision());
    assert_eq!(saved.defaults, settings.defaults);
    for stale in [super::super::hitbox_choice::CourseSelection { number: 14, ..choice },
        super::super::hitbox_choice::CourseSelection { key: super::super::trace_hit::TraceKey { line: 18, ..choice.key }, ..choice }] {
        menu.rename_egg(stale, "other");
        assert_eq!(menu.egg_name_rows(), [(choice, "tip".into())]);
    }
    menu.rename_egg(choice, "");
    assert_eq!(menu.egg_name_rows(), [(choice, default)]);
}

#[test]
fn quiz_review_reset_names_retains_surviving_suffix() {
    let settings = settings::parse(r#"{"menu":{"eggsercise_precision":{"selections":[{"number":7,"key":{"kind":1,"motion":123,"slot":0,"part":0,"line":17}}]},"eggsercise_names":{"7":{"key":{"kind":1,"motion":123,"slot":0,"part":0,"line":17},"suffix":2,"alias":"tip"}}}}"#).settings;
    let mut menu = Menu::new(settings.clone(), Env::default());
    on_list(&mut menu, Game::Eggs); menu.press(Button::A);
    focus_btt_subrow(&mut menu,"eggsercise_hitboxes"); menu.press(Button::A);
    focus_btt_subrow(&mut menu,"eggsercise_names"); menu.press(Button::Y);
    assert_eq!(menu.egg_name_rows()[0].1,"move 2");
    assert_eq!(menu.commit_onto(&settings).menu.egg_precision(),settings.menu.egg_precision());
}

#[test]
fn quiz_menu_in_both_rooms() {
    for waiting_room in [false, true] {
        let settings = settings::parse(r#"{"menu":{"eggsercise_precision":{"options":{"random":true}}}}"#).settings;
        let mut menu = Menu::new(settings, Env { waiting_room, ..Env::default() });
        on_list(&mut menu, Game::Eggs); menu.press(Button::A);
        focus_btt_subrow(&mut menu, "eggsercise_hitboxes"); menu.press(Button::A);
        let Some(Screen::Rows { group, .. }) = menu.screen().copied() else { panic!("Hitboxes") };
        let rows: Vec<_> = menu.sub_rows(group).map(|r| ROWS[r].title).collect();
        assert!(rows.contains(&"Quiz draw"), "empty Quiz retains its visible draw setting: {rows:?}");
        assert!(rows.contains(&"Pin name above P1"));
        assert!(!rows.contains(&"Selected names"));
        focus_btt_subrow(&mut menu, "btt_requirement");
        assert!(frame(&menu).rows.iter().any(|r| r.value.string_lossy().contains("No choices · plays Any hit")));
    }
}

#[test]
fn quiz_projectile_conflict_in_both_rooms() {
    for waiting_room in [false, true] {
        let settings = settings::parse(r#"{"menu":{"eggsercise_precision":{"selections":[{"number":9,"key":{"kind":-3,"motion":9,"line":5,"part":0,"slot":1}}],"options":{"random":true}},"eggsercise_projectiles":[1,0]}}"#).settings;
        let mut menu = Menu::new(settings.clone(), Env { waiting_room, ..Env::default() });
        on_list(&mut menu, Game::Eggs); menu.press(Button::A);
        focus_btt_subrow(&mut menu, "eggsercise_hitboxes"); menu.press(Button::A);
        focus_btt_subrow(&mut menu, "btt_requirement");
        let f = frame(&menu);
        assert!(f.help[0].string_lossy().contains("Projectiles: Off"));
        assert!(f.help[1].string_lossy().contains("cannot break eggs"));
        assert_eq!(menu.commit_onto(&settings).menu.egg_precision(), settings.menu.egg_precision());
    }
}

#[test]
fn btt_groups_are_reachable_from_practice_games() {
    use crate::model::bridge_state::list_view;
    for waiting_room in [false, true] {
        let mut m = Menu::new(Settings::factory(), Env { waiting_room, ..Env::default() });
        on_list(&mut m, Game::Btt);
        m.press(Button::A);
        let group = table::game_group(Game::Btt);
        assert_eq!(titles(group), ["Start", "Place targets", "Paths", "Hitboxes", "Saved layouts", "Run settings"]);
        assert_eq!(list_view(&m).count, 6);
        for (id, visible) in [
            ("btt_paths", &["btt_trace_path", "btt_path_options", "btt_preview_course"][..]),
            ("btt_hitboxes", &["btt_record_trace", "btt_projectiles"][..]),
            ("btt_run_settings", &["btt_start_save", "btt_hit_streak", "practice_cpu"][..]),
        ] {
            focus_btt_subrow(&mut m, id);
            assert_eq!(list_view(&m).value, ">");
            m.press(Button::A);
            let Some(Screen::Rows { group, cursor: 0 }) = m.screen().copied() else { panic!("open {id}") };
            assert_eq!(m.sub_rows(group).map(|r| ROWS[r].id).collect::<Vec<_>>(), visible);
            assert_eq!(list_view(&m).count, visible.len());
            m.press(Button::B);
            assert_eq!(m.help_row().unwrap().id, id);
        }
    }
}

fn focus_btt_subrow(m: &mut Menu, id: &str) {
    let Some(Screen::Rows { group, .. }) = m.screen().copied() else { panic!("no rows") };
    for _ in 0..m.sub_rows(group).count() {
        if m.help_row().is_some_and(|r| r.id == id) {
            return;
        }
        m.press(Button::Down);
    }
    panic!("{id} is not in the current list");
}

#[test]
fn btt_groups_keep_back_cursor_help_and_page_keys() {
    let mut m = opened(Game::Btt);
    focus_btt_subrow(&mut m, "btt_run_settings");
    m.press(Button::A);
    let f = frame(&m);
    assert_eq!(f.crumb.string_lossy(), "Fighters & Stages  >  Practice games  >  Break the Targets  >  Run settings");
    assert_eq!(f.help[0].string_lossy(), m.help_row().unwrap().help_lines().0);
    assert!(f.hint.string_lossy().contains("B"));
    m.press(Button::A);
    assert!(matches!(m.screen(), Some(Screen::List { .. })));
    m.press(Button::B);
    assert_eq!(m.help_row().unwrap().id, "btt_start_save");
    m.press(Button::B);
    assert_eq!(m.help_row().unwrap().id, "btt_run_settings");
    m.press(Button::B);
    assert_eq!(m.help_row().unwrap().title, "Break the Targets");
    for button in [Button::L, Button::R] {
        let mut control = opened(Game::Btt);
        control.press(button);
        let mut m = opened(Game::Btt);
        focus_btt_subrow(&mut m, "btt_paths");
        m.press(Button::A);
        m.press(button);
        assert_eq!((m.page(), m.screen()), (control.page(), None));
    }
}

#[test]
fn btt_actions_preserve_practice_routes() {
    for waiting_room in [false, true] {
        for (parent, id) in [
            ("", "btt_place"), ("", "btt_layouts"), ("btt_paths", "btt_trace_path"),
            ("btt_paths", "btt_path_options"), ("btt_hitboxes", "btt_record_trace"),
            ("btt_paths", "btt_preview_course"),
        ] {
            let mut m = Menu::new(Settings::factory(), Env { waiting_room, ..Env::default() });
            on_list(&mut m, Game::Btt);
            m.press(Button::A);
            let mut direct = Menu::new(Settings::factory(), *m.env());
            let row = ROWS.iter().position(|r| r.id == id).unwrap_or_else(|| panic!("missing {id}"));
            if !parent.is_empty() {
                focus_btt_subrow(&mut m, parent);
                m.press(Button::A);
            }
            focus_btt_subrow(&mut m, id);
            m.press(Button::A);
            direct.activate(row);
            assert_eq!(m.take_outbox(), direct.take_outbox(), "{id}");
            assert_eq!(m.is_closed(), direct.is_closed(), "{id}");
            if id == "btt_layouts" {
                assert_eq!(m.screen(), Some(&Screen::External(Editor::Layouts)));
                m.press(Button::B);
                assert_eq!(m.help_row().unwrap().id, "btt_layouts");
            }
        }
    }
}

#[test]
fn hitbox_rows_follow_the_take_and_retained_choices() {
    use crate::model::btt::CourseOptions;
    let all = ["btt_record_trace", "btt_review_trace", "btt_requirement", "btt_projectiles", "btt_wrong_flash", "btt_accuracy"];
    let retained = ["btt_record_trace", "btt_requirement", "btt_projectiles", "btt_wrong_flash", "btt_accuracy"];
    let fresh = ["btt_record_trace", "btt_projectiles"];
    let mut m = menu();
    for (take, choices, any_hit, expected) in [
        (false, false, false, &fresh[..]),
        (true, false, false, &all[..]),
        (true, true, false, &all[..]),
        (false, true, false, &retained[..]),
        (false, true, true, &retained[..]),
        (false, false, true, &fresh[..]),
    ] {
        m.reopen(Settings::factory(), Env { btt_trace_available: take, course_has_choices: choices,
            course_options: CourseOptions { any_hit, ..CourseOptions::default() }, ..Env::default() });
        on_list(&mut m, Game::Btt);
        m.press(Button::A);
        focus_btt_subrow(&mut m, "btt_hitboxes");
        m.press(Button::A);
        let Some(Screen::Rows { group, .. }) = m.screen().copied() else { panic!("Hitboxes did not open") };
        assert_eq!(m.sub_rows(group).map(|r| ROWS[r].id).collect::<Vec<_>>(), expected);
    }
    focus_btt_subrow(&mut m, "btt_projectiles");
    m.bind_course(1, CourseOptions::default(), crate::model::storage::FixedPath::new(), true);
    assert_eq!(m.help_row().unwrap().id, "btt_projectiles", "loading choices preserves the focused row");
    focus_btt_subrow(&mut m, "btt_requirement");
    m.press(Button::A);
    assert!(matches!(m.screen(), Some(Screen::List { .. })));
    m.bind_course(2, CourseOptions::default(), crate::model::storage::FixedPath::new(), false);
    assert_eq!(m.help_row().unwrap().id, "btt_record_trace", "the retired popup returns to Hitboxes");
    assert!(matches!(m.screen(), Some(Screen::Rows { .. })));
}

#[test]
fn grouped_settings_use_the_existing_keys() {
    let saved = settings::parse(r#"{"menu":{"btt_projectiles":[1,0],"btt_start_save":[0,1],"btt_hit_streak":[0,1],"practice_cpu":[0,1]}}"#).settings;
    let mut m = Menu::new(saved.clone(), Env::default());
    on_list(&mut m, Game::Btt);
    m.press(Button::A);
    for (parent, keys) in [
        ("btt_hitboxes", &["btt_projectiles"][..]),
        ("btt_run_settings", &["btt_start_save", "btt_hit_streak", "practice_cpu"][..]),
    ] {
        focus_btt_subrow(&mut m, parent);
        m.press(Button::A);
        for key in keys {
            focus_btt_subrow(&mut m, key);
            assert_eq!(Some(m.get(key)), saved.menu.get(key));
            m.press(Button::Right);
            assert_ne!(Some(m.get(key)), saved.menu.get(key));
        }
        m.press(Button::B);
    }
    let committed = m.commit_onto(&saved);
    for (id, fields) in [
        ("btt_projectiles", &[0, 1][..]),
        ("btt_start_save", &[1, 0][..]),
        ("btt_hit_streak", &[1, 0][..]),
        ("practice_cpu", &[1, 0][..]),
    ] {
        assert_eq!(committed.menu.get(id), Some(fields));
    }
}

#[test]
fn start_closes_the_menu_and_asks_for_that_game() {
    for game in Game::ALL {
        let mut m = opened(game);
        m.press(Button::A);
        assert!(m.is_closed(), "{game:?}");
        let out = m.take_outbox();
        assert_eq!((out.start, out.stop, out.changed), (Some(game), false, false), "Start changes no setting");
    }
}

#[test]
fn closing_the_menu_starts_nothing() {
    let mut m = opened(Game::Eggs);
    // Change the mode and close: the change is committed, nothing starts (Q1).
    m.press(Button::Down);
    m.press(Button::Right);
    m.press(Button::B);
    m.press(Button::B);
    assert!(m.is_closed());
    let out = m.take_outbox();
    assert_eq!((out.start, out.stop, out.changed), (None, false, true));
}

#[test]
fn b_leaves_a_running_game_running() {
    for game in Game::ALL {
        let mut m = running(game);
        on_list(&mut m, game);
        m.press(Button::A);
        m.press(Button::Down);
        m.press(Button::B);
        m.press(Button::B);
        assert!(m.is_closed());
        let out = m.take_outbox();
        assert_eq!((out.start, out.stop), (None, false), "{game:?}");
    }
}

#[test]
fn stop_ends_the_game_and_the_menu_stays_open() {
    let mut m = running(Game::Btt);
    on_list(&mut m, Game::Btt);
    m.press(Button::A);
    assert_eq!(frame(&m).rows[0].label.string_lossy(), "Stop");
    m.press(Button::A);
    assert!(!m.is_closed(), "Stop keeps the menu open");
    assert!(m.take_stop());
    assert!(!m.take_stop(), "taken once");
    assert_eq!((m.running(), frame(&m).rows[0].label.string_lossy()), (None, "Start".to_owned()));
    // Start again from the same row: it closes and starts.
    m.press(Button::A);
    assert_eq!((m.is_closed(), m.take_outbox().start), (true, Some(Game::Btt)));
    // Stopping one game never starts another.
    let mut m = running(Game::Eggs);
    on_list(&mut m, Game::Eggs);
    m.press(Button::A);
    m.press(Button::A);
    assert_eq!(m.take_outbox().start, None);
}

#[test]
fn finished_eggs_can_be_stopped_from_the_menu() {
    let mut m = Menu::new(
        Settings::factory(),
        Env { running: Some(Game::Eggs), session_status: crate::model::practice_games::SessionStatus::Finished, ..Env::default() },
    );
    on_list(&mut m, Game::Eggs);
    let list = frame(&m);
    assert_eq!(list.rows[usize::from(list.focus.unwrap())].value.string_lossy(), "Finished  >");
    m.press(Button::A);
    let closed_round = frame(&m);
    assert_eq!(closed_round.rows[0].label.string_lossy(), "Stop");
    assert_eq!(closed_round.rows[0].value.string_lossy(), "Finished  >");
    assert_eq!(closed_round.help[0].string_lossy(), "Eggs-ercise finished. A stops it.");
    m.press(Button::A);
    assert!(m.take_stop());
    assert_eq!(frame(&m).rows[0].label.string_lossy(), "Start");
}

#[test]
fn btt_menu_keeps_stop_but_reports_the_course_phase() {
    use crate::model::practice_games::SessionStatus;
    for (status, value) in [(SessionStatus::PlacingTargets, "Placing targets  >"), (SessionStatus::Ready, "Ready  >"),
                            (SessionStatus::Running, "Running  >"), (SessionStatus::Finished, "Finished  >")] {
        let mut m = Menu::new(Settings::factory(), Env { running: Some(Game::Btt), session_status: status, ..Env::default() });
        on_list(&mut m, Game::Btt);
        let f = frame(&m);
        assert_eq!(f.rows[usize::from(f.focus.unwrap())].value.string_lossy(), value);
        m.press(Button::A);
        let f = frame(&m);
        assert_eq!(f.rows[0].label.string_lossy(), "Stop");
        assert_eq!(f.rows[0].value.string_lossy(), value);
        assert_eq!(f.help[0].string_lossy().contains("is running"), status == SessionStatus::Running);
        m.press(Button::A);
        assert!(m.take_stop());
    }
}

#[test]
fn running_shows_in_green_on_the_list_and_stop_on_the_sub_screen() {
    let mut m = running(Game::Eggs);
    on_list(&mut m, Game::Eggs);
    let f = frame(&m);
    let line = f.focus.map(|i| f.rows[usize::from(i)]).expect("the list row is focused");
    assert_eq!((line.label.string_lossy(), line.value.string_lossy(), line.value_tone), ("Eggs-ercise".into(), "Running  >".into(), Tone::On));
    assert_eq!(f.help[0].string_lossy(), "Eggs-ercise is running. A opens it to stop it or change it.");
    assert_eq!(f.help[1].string_lossy(), "Closing the menu (B) leaves it running.");
    let others: Vec<_> = f.rows.iter().filter(|r| r.label.string_lossy() == "Break the Targets" || r.label.string_lossy() == "Tech practice").map(|r| (r.value.string_lossy(), r.value_tone)).collect();
    assert_eq!(others, [(">".to_owned(), Tone::Normal), (">".to_owned(), Tone::Normal)]);
    m.press(Button::A);
    let f = frame(&m);
    assert_eq!((f.rows[0].label.string_lossy(), f.rows[0].value.string_lossy(), f.rows[0].value_tone), ("Stop".into(), "Running  >".into(), Tone::On));
    assert_eq!(f.help[0].string_lossy(), "Eggs-ercise is running. A stops it, and the row reads Start.");
    assert_eq!(f.help[1].string_lossy(), "Changed settings apply at the next Start. B leaves it running.");
    for game in Game::ALL {
        for line in [format!("{} is running. A opens it to stop it or change it.", game.title()), format!("{} is running. A stops it, and the row reads Start.", game.title())] {
            assert!(line.chars().count() <= 67, "{line}");
        }
    }
    // Not running: Start, ">".
    let f = frame(&opened(Game::Eggs));
    assert_eq!((f.rows[0].label.string_lossy(), f.rows[0].value.string_lossy(), f.rows[0].value_tone), ("Start".into(), ">".into(), Tone::Normal));
}

/// The Ally rows of 2026-11-25 (run `tso-3fd708bc-ally-1`): on the Training stage Start did nothing, and the menu then
/// read "Running" for a drill that never started.
#[test]
fn a_refused_start_ends_the_game_so_the_menu_reads_start() {
    // The row follows the running game: Stop and Running while it runs, Start once it has ended.
    for game in [Game::GuardEdge, Game::Juggler] {
        let mut m = running(game);
        on_list(&mut m, game);
        m.press(Button::A);
        let f = frame(&m);
        assert_eq!((f.rows[0].label.string_lossy(), f.rows[0].value.string_lossy()), ("Stop".into(), "Running  >".into()));
        assert_eq!(f.help[0].string_lossy(), format!("{} is running. A stops it, and the row reads Start.", game.title()));
        let f = frame(&opened(game));
        assert_eq!((f.rows[0].label.string_lossy(), f.rows[0].value.string_lossy(), f.rows[0].value_tone), ("Start".into(), ">".into(), Tone::Normal));
    }
    // A start the drill's frame refuses ends the game before the frame returns, so nothing is left running.
    let runtime = include_str!("../../runtime/features/edge_juggle.rs");
    let drill_frame = runtime.split_once("pub unsafe fn frame(").unwrap().1;
    let refused = drill_frame.split_once("Err(refusal) => {").expect("the refused start").1.split_once("\n            }").unwrap().0;
    assert!(refused.contains("!still_starting() || !take_start(origin, start)"));
    assert!(refused.contains("practice::finish_activation(origin, activation);"));
    assert!(refused.contains("published::WIZARDS.set_up(Kind::DrillStart, false);"));
    assert!(!runtime.contains("let Some((stage, p1_start)) = setup_stage(p1) else"), "a failed start is no longer silent");
    // The menu's "running" is the game the worker reports, and an ended game reports none.
    let practice = include_str!("../../runtime/features/practice.rs");
    let finish = practice.split_once("fn finish_activation(").unwrap().1.split_once("\n}").unwrap().0;
    assert!(finish.contains("ACTIVE.compare_exchange(activation, activation & !GAME_MASK"));
    let worker = include_str!("../../runtime/ui/worker.rs");
    let env = worker.split_once("fn env() -> Env {").unwrap().1.split_once("\n}").unwrap().0;
    assert!(env.contains("let running = crate::runtime::features::practice::running();"));
    assert!(env.lines().any(|line| line.trim() == "running,"));
    assert!(env.contains("session_status: running.map_or("));
}

#[test]
fn mode_rows_have_no_off_and_a_stored_off_reads_as_the_first_mode() {
    let eggs = row("Eggs-ercise", table::game_group(Game::Eggs));
    let tech = row("Tech practice", table::game_group(Game::Tech));
    assert!(matches!(ROWS[eggs].control, Control::Dropdown(["1 minute", "10 targets", "20 targets", "Free practice"])));
    assert!(matches!(ROWS[tech].control, Control::Dropdown(["20 attempts", "10 attempts", "1 minute", "3 minutes", "Free practice"])));
    let mut m = menu();
    // The factory value (and every older file's Off) is index 0: it reads as the first mode.
    assert_eq!((m.get("eggsercise"), m.value(eggs)), (&[1, 0, 0, 0, 0][..], RowValue::Choice(Some(0))));
    assert_eq!((m.get("tech_practice"), m.value(tech)), (&[1, 0, 0, 0, 0, 0][..], RowValue::Choice(Some(0))));
    let mut label = crate::model::frame::Text::<72>::new();
    crate::model::frame::write_value(&m, eggs, &mut label);
    assert_eq!(label.string_lossy(), "<  1 minute  >");
    // Right steps to the second mode, stored one place on; Left from the first wraps to the last, never to Off.
    m.cycle(eggs, true);
    assert_eq!(m.get("eggsercise"), &[0, 0, 1, 0, 0]);
    m.cycle(eggs, false);
    m.cycle(eggs, false);
    assert_eq!(m.get("eggsercise"), &[0, 0, 0, 0, 1]);
    // The list: the current mode is marked, and A on the first stores index 1.
    m.put("eggsercise", &[1, 0, 0, 0, 0]);
    m.activate(eggs);
    assert_eq!(m.screen(), Some(&Screen::List { row: eggs, cursor: 0 }));
    let f = frame(&m);
    assert_eq!((f.row_count, f.rows[0].label.string_lossy(), f.rows[0].value.string_lossy()), (4, "1 minute".into(), "(current)".into()));
    m.press(Button::A);
    assert_eq!(m.get("eggsercise"), &[0, 1, 0, 0, 0]);
    m.activate(tech);
    m.press(Button::Down);
    m.press(Button::A);
    assert_eq!(m.get("tech_practice"), &[0, 0, 1, 0, 0, 0], "10 attempts");
    // One game's mode no longer touches another's (one at a time is the running game, not the rows).
    m.cycle(eggs, true);
    assert_eq!(m.get("tech_practice"), &[0, 0, 1, 0, 0, 0]);
}

#[test]
fn cpu_during_a_game_is_one_setting_in_two_screens() {
    let (in_eggs, in_btt) = (row("CPU during a game", table::game_group(Game::Eggs)), row("CPU during a game", table::BTT_RUN));
    assert_eq!((ROWS[in_eggs].id, ROWS[in_btt].id), ("practice_cpu", "practice_cpu"));
    let mut m = menu();
    m.cycle(in_eggs, true);
    assert_eq!((m.value(in_eggs), m.value(in_btt)), (RowValue::Choice(Some(1)), RowValue::Choice(Some(1))), "Show in both");
    m.cycle(in_btt, true);
    assert_eq!(m.get("practice_cpu"), &[1, 0]);
    assert_eq!(m.value(in_eggs), RowValue::Choice(Some(0)));
}

/// A settings.json written by `c212bc50` (before this change), every practice key set, including a hand-edited file with
/// all three games on: it loads with every stored value as it was (no migration, nothing normalised away), saves back the
/// same values, and the menu reads the modes from it.
#[test]
fn an_old_settings_file_loads_without_loss() {
    let old = r#"{"menu": {"eggsercise": [0,0,1,0,0], "eggsercise_break": [0,1,0], "eggsercise_target": [0,1], "eggsercise_speed": [0,0,1],
        "practice_cpu": [0,1], "btt": [0,1], "btt_projectiles": [1,0], "tech_practice": [0,0,0,0,1,0], "tech_surface": [0,0,1,0,0],
        "tech_wizard_skip": [1,0], "hide_cpu": [0,1]},
        "defaults_menu": {"eggsercise": [1,0,0,0,0], "btt": [0,1], "tech_practice": [0,1,0,0,0,0]}, "last_page": "fighters_stages"}"#;
    let loaded = settings::parse(old);
    assert!(loaded.issues.is_empty(), "{:?}", loaded.issues);
    let s = &loaded.settings;
    let want: [(&str, &[u8]); 9] = [
        ("eggsercise", &[0, 0, 1, 0, 0]), ("eggsercise_break", &[0, 1, 0]), ("eggsercise_target", &[0, 1]), ("eggsercise_speed", &[0, 0, 1]),
        ("practice_cpu", &[0, 1]), ("btt", &[0, 1]), ("btt_projectiles", &[1, 0]), ("tech_practice", &[0, 0, 0, 0, 1, 0]), ("tech_surface", &[0, 0, 1, 0, 0]),
    ];
    for (id, value) in want {
        assert_eq!(s.menu.get(id), Some(value), "{id}");
    }
    assert_eq!((s.defaults.get("btt"), s.defaults.get("tech_practice")), (Some(&[0, 1][..]), Some(&[0, 1, 0, 0, 0, 0][..])));
    // Saved back unchanged.
    let again = settings::parse(&s.to_json()).settings;
    for (id, value) in want {
        assert_eq!(again.menu.get(id), Some(value), "{id} after a save");
    }
    // The menu shows the stored modes: 10 targets and 3 minutes; nothing is running.
    let m = Menu::new(s.clone(), Env::default());
    assert_eq!(m.page(), Page::FightersStages);
    assert_eq!(m.value(row("Eggs-ercise", table::game_group(Game::Eggs))), RowValue::Choice(Some(1)));
    assert_eq!(m.value(row("Tech practice", table::game_group(Game::Tech))), RowValue::Choice(Some(3)));
    assert_eq!(m.running(), None);
    // A file's Off reads as the first mode, and the runtime runs it as that mode.
    let off = settings::parse(r#"{"menu": {"eggsercise": [1,0,0,0,0], "tech_practice": [1,0,0,0,0,0]}}"#).settings;
    let m = Menu::new(off, Env::default());
    assert_eq!(m.value(row("Eggs-ercise", table::game_group(Game::Eggs))), RowValue::Choice(Some(0)));
    assert_eq!(crate::model::practice_games::effective(Game::Eggs, 0, Some(Game::Eggs)), 1);
}

#[test]
fn legacy_spawn_area_preserves_menu_and_defaults() {
    let old = settings::parse(r#"{"menu":{"eggsercise_area":[0,1]},"defaults_menu":{"eggsercise_area":[1,0]}}"#);
    assert!(old.issues.is_empty(), "{:?}", old.issues);
    let saved = settings::parse(&old.settings.to_json());
    assert!(saved.issues.is_empty(), "{:?}", saved.issues);
    assert_eq!(saved.settings.menu.get("eggsercise_area"), Some(&[0, 1, 0][..]));
    assert_eq!(saved.settings.defaults.get("eggsercise_area"), Some(&[1, 0, 0][..]));
    let absent = settings::parse(r#"{"menu":{"eggsercise":[1,0,0,0,0]}}"#);
    assert!(absent.issues.is_empty(), "{:?}", absent.issues);
    assert_eq!(absent.settings.menu.get("eggsercise_area"), Some(&[1, 0, 0][..]));
}

#[test]
fn spawn_area_checklist_preserves_independent_bits() {
    let mut m = opened(Game::Eggs);
    let area = row("Spawn area", table::game_group(Game::Eggs));
    m.activate(area);
    assert_eq!(m.screen(), Some(&Screen::Checklist { row: area, cursor: 0 }));
    assert_eq!(m.get("eggsercise_area"), &[1, 0, 0]);
    for choice in 1..=2 {
        m.press(Button::Down);
        m.press(Button::A);
        assert_eq!(m.get("eggsercise_area")[choice], 1);
    }
    assert_eq!(m.get("eggsercise_area"), &[1, 1, 1]);
    m.press(Button::B);
    let committed = m.commit();
    let restored = settings::parse(&committed.to_json());
    assert!(restored.issues.is_empty(), "{:?}", restored.issues);
    assert_eq!(restored.settings.menu.get("eggsercise_area"), Some(&[1, 1, 1][..]));
}

#[test]
fn offstage_zone_is_a_menu_action_and_does_not_start_eggs() {
    let mut m = opened(Game::Eggs);
    let zone = row("Off-stage zone…", table::game_group(Game::Eggs));
    m.activate(zone);
    assert!(m.is_closed());
    let outbox = m.take_outbox();
    assert_eq!((outbox.egg_zone, outbox.start, outbox.stop, outbox.changed), (true, None, false, false));
    assert!(!m.take_outbox().egg_zone, "the action is taken once");
}

#[test]
fn moving_paths_checklist_and_expiry_options_save_independently() {
    let mut m = opened(Game::Eggs);
    let paths = row("Moving paths", table::game_group(Game::Eggs));
    let expiry = row("Target expiry", table::game_group(Game::Eggs));
    let Control::MultiSelect(labels) = table::ROWS[paths].control else {
        panic!("the paths row should be a checklist");
    };
    assert_eq!(labels, ["Richter's Axe", "Pac-Man's Galaxian", "Link's Boomerang", "Samus's Homing Missile", "Pop up"]);
    assert_eq!(m.get("eggsercise_paths"), &[0, 0, 0, 0, 1]);
    assert_eq!(m.value(expiry), RowValue::Choice(Some(0)));
    assert_eq!(m.option_count(expiry), 11);
    m.activate(paths);
    assert_eq!(m.screen(), Some(&Screen::Checklist { row: paths, cursor: 0 }));
    m.press(Button::A);
    m.press(Button::Down);
    m.press(Button::A);
    for _ in 0..3 {
        m.press(Button::Down);
    }
    m.press(Button::A);
    assert_eq!(m.get("eggsercise_paths"), &[1, 1, 0, 0, 0]);
    m.press(Button::A);
    m.press(Button::B);
    m.cycle(expiry, false);
    assert_eq!(m.value(expiry), RowValue::Choice(Some(10)));
    let restored = settings::parse(&m.commit().to_json());
    assert!(restored.issues.is_empty(), "{:?}", restored.issues);
    assert_eq!(restored.settings.menu.get("eggsercise_paths"), Some(&[1, 1, 0, 0, 1][..]));
    assert_eq!(restored.settings.menu.get("eggsercise_expiry").and_then(|options| options.iter().position(|&v| v == 1)), Some(10));
}

#[test]
fn legacy_egg_paths_migrate_without_changing_selected_projectiles() {
    for (paths, want) in [
        ([0, 0, 0, 0], [0, 0, 0, 0, 1]),
        ([1, 0, 1, 0], [1, 0, 1, 0, 0]),
        ([0, 1, 0, 1], [0, 1, 0, 1, 0]),
    ] {
        let json = serde_json::json!({
            "menu": {"eggsercise_paths": paths},
            "defaults_menu": {"eggsercise_paths": paths},
        });
        let loaded = settings::parse(&json.to_string());
        assert!(loaded.issues.is_empty(), "{:?}", loaded.issues);
        let restored = settings::parse(&loaded.settings.to_json());
        assert!(restored.issues.is_empty(), "{:?}", restored.issues);
        for settings in [loaded.settings, restored.settings] {
            assert_eq!(settings.menu.get("eggsercise_paths"), Some(want.as_slice()));
            assert_eq!(settings.defaults.get("eggsercise_paths"), Some(want.as_slice()));
        }
    }
}

#[test]
fn current_egg_paths_preserve_a_five_slot_empty_checklist() {
    let json = r#"{"menu":{"eggsercise_paths":[0,0,0,0,0]},"defaults_menu":{"eggsercise_paths":[0,0,0,0,0]}}"#;
    let loaded = settings::parse(json);
    assert!(loaded.issues.is_empty(), "{:?}", loaded.issues);
    let restored = settings::parse(&loaded.settings.to_json());
    assert!(restored.issues.is_empty(), "{:?}", restored.issues);
    for settings in [loaded.settings, restored.settings] {
        assert_eq!(settings.menu.get("eggsercise_paths"), Some(&[0, 0, 0, 0, 0][..]));
        assert_eq!(settings.defaults.get("eggsercise_paths"), Some(&[0, 0, 0, 0, 0][..]));
    }
}

#[test]
fn egg_zone_overrides_keep_each_native_stage_form() {
    use crate::engine::stages::lobby_stages::native_forms;

    let [normal, omega, battlefield] = native_forms(95).map(|id| u16::try_from(id.unwrap()).unwrap());
    let mut current = Settings::factory();
    current.egg_zones.set(battlefield, [255, 10, 11, 12]);
    current.egg_zones.set(omega, [13, 14, 15, 16]);
    current.egg_zones.set(normal, [0; 4]);
    current.egg_zones.set(omega, [u8::MAX; 4]);

    let saved = settings::parse(&current.to_json());
    assert!(saved.issues.is_empty(), "{:?}", saved.issues);
    assert_eq!(saved.settings.egg_zones, current.egg_zones);
    assert_eq!(saved.settings.egg_zones.get(normal), Some([0; 4]));
    assert_eq!(saved.settings.egg_zones.get(omega), Some([u8::MAX; 4]));
    assert_eq!(saved.settings.egg_zones.get(battlefield), Some([255, 10, 11, 12]));
    assert_eq!(saved.settings.egg_zones.get(347), None);
    assert_eq!(Menu::new(Settings::factory(), Env::default()).commit_onto(&current).egg_zones, current.egg_zones);
}

#[test]
fn bad_egg_zone_entries_leave_other_stage_forms_intact() {
    let loaded = settings::parse(r#"{"egg_zones":{"0":[1,2,3,4],"1":[5,6,7,256],"2":[1,2,3],"400":[1,2,3,4]}}"#);
    assert_eq!(loaded.issues.len(), 3);
    assert_eq!(loaded.settings.egg_zones.get(0), Some([1, 2, 3, 4]));
    for stage in [1, 2, 400] {
        assert_eq!(loaded.settings.egg_zones.get(stage), None);
    }
    let clean = settings::parse(&loaded.settings.to_json());
    assert!(clean.issues.is_empty(), "{:?}", clean.issues);
    assert_eq!(clean.settings.egg_zones, loaded.settings.egg_zones);
}

/// The Parry entry (slot 6): a used saved parry practice sets Parry's mode and asks for Parry's Start at the close (its
/// "close the menu and press ZR+Up"); any game's Start replaces that request, and Parry's mode stays as chosen.
#[test]
fn a_used_parry_practice_starts_parry_at_the_close() {
    let mut m = menu();
    m.parry_on(2);
    assert_eq!(m.get("parry_practice"), &[0, 0, 1]);
    assert!(!m.is_closed(), "the player closes the menu");
    let loaded = m.take_outbox();
    assert_eq!(loaded.start, Some(Game::Parry));
    assert!(loaded.resume_parry);
    for game in Game::ALL {
        let mut m = opened(game);
        m.parry_on(2);
        m.press(Button::A);
        let start = m.take_outbox();
        assert_eq!(start.start, Some(game));
        assert!(!start.resume_parry);
        assert_eq!(m.get("parry_practice"), &[0, 0, 1], "Parry's mode stays");
    }
    // The Parry sub-screen: Start, its mode (no Off), its saved practices.
    assert_eq!(titles(table::game_group(Game::Parry)), ["Start", "Parry practice", "Saved parry practices", "Save this parry practice"]);
    let off = settings::parse(r#"{"menu": {"parry_practice": [1,0,0]}}"#).settings;
    let m = Menu::new(off, Env::default());
    assert_eq!(m.value(row("Parry practice", table::game_group(Game::Parry))), RowValue::Choice(Some(0)), "a file's Off reads as 10 attempts");
}

#[test]
fn sub_screen_keys_match_the_page() {
    let mut m = opened(Game::Eggs);
    // Up from Start wraps to the last row; Down comes back.
    m.press(Button::Up);
    assert_eq!(m.help_row().map(|r| r.title), Some("CPU during a game"));
    m.press(Button::Down);
    m.press(Button::Down);
    m.press(Button::Down);
    // Breaks on: Left / Right change it in place, Y resets it, the help panel is its own.
    assert_eq!(m.help_row().map(|r| r.id), Some("eggsercise_break"));
    m.press(Button::Right);
    assert_eq!(m.get("eggsercise_break"), &[0, 1, 0]);
    let f = frame(&m);
    assert_eq!(f.help[0].string_lossy(), "Which attacks can break an egg. Hitboxes sets projectile use.");
    assert_eq!(f.rows[2].value.string_lossy(), "<  Aerials  >");
    m.press(Button::Y);
    assert_eq!(m.get("eggsercise_break"), &[1, 0, 0]);
    // A opens the row's list on top of the sub-screen; its crumb names the game; B returns to the sub-screen.
    m.press(Button::A);
    assert!(matches!(m.screen(), Some(Screen::List { .. })));
    assert!(frame(&m).crumb.string_lossy().ends_with("Eggs-ercise  >  Breaks on"), "{:?}", frame(&m).crumb);
    m.press(Button::B);
    assert!(matches!(m.screen(), Some(Screen::Rows { cursor: 2, .. })));
    // ZL + Up / Down jump a window in the long Tech screen.
    let mut m = opened(Game::Tech);
    assert!(m.takes_jumps());
    m.press(Button::JumpDown);
    assert!(matches!(m.screen(), Some(Screen::Rows { cursor: 12, .. })));
    assert_eq!(frame(&m).row_count as usize, crate::model::panes::ROWS, "the long screen scrolls in one window");
    m.press(Button::JumpDown);
    assert!(matches!(m.screen(), Some(Screen::Rows { cursor: 23, .. })), "the window stops on the last row");
    m.press(Button::JumpDown);
    assert!(matches!(m.screen(), Some(Screen::Rows { cursor: 0, .. })), "then wraps to the first");
    // A greyed row says why.
    let mut m = running(Game::Btt);
    on_list(&mut m, Game::Eggs);
    m.press(Button::A);
    focus_btt_subrow(&mut m, "eggsercise_speed");
    assert_eq!(frame(&m).help[1].string_lossy(), "Targets stay still");
}

#[test]
fn sub_screen_is_remembered_across_a_close() {
    let mut keeper = PlaceKeeper::new();
    let mut held = None;
    let m = keeper.open(&mut held, Settings::factory(), Env::default());
    on_list(m, Game::Tech);
    m.press(Button::A);
    for _ in 0..5 {
        m.press(Button::Down);
    }
    // A list open on top is put down; the sub-screen and its row come back.
    m.press(Button::A);
    keeper.drop_model(&mut held);
    let m = keeper.open(&mut held, Settings::factory(), Env::default());
    assert_eq!(m.screen(), Some(&Screen::Rows { group: table::game_group(Game::Tech), cursor: 5 }));
    // A sub-screen whose list row is not the focused one is not resumed.
    let place = m.place();
    let mut other = menu();
    other.restore_place(Place { screen: Some((Page::FightersStages, Screen::Rows { group: table::game_group(Game::Eggs), cursor: 0 })), ..place });
    assert_eq!(other.screen(), None);
}

fn popup_plain(keeper: &PlaceKeeper, settings: Settings, env: Env) -> Menu {
    let mut plain = Menu::new(settings, env);
    plain.restore_place(Place { screen: None, ..keeper.place().unwrap() });
    plain.on_request(crate::model::chords::Request::RecordingPopup);
    plain
}

fn visit_row(m: &mut Menu, id: &str) {
    let row = ROWS.iter().position(|row| row.id == id).unwrap();
    for _ in 0..6 {
        if m.page() == ROWS[row].page() { break; }
        m.press(Button::R);
    }
    for _ in 0..=m.entry_count(m.page()) {
        if m.focus() == Some(Entry::Row(row)) { return; }
        m.press(Button::Down);
    }
    panic!("row {id} is not reachable");
}

fn slider_settings() -> Settings {
    let mut settings = Settings::factory();
    settings.menu.set("save_damage_player", &[0, 0, 1]).unwrap();
    settings
}

fn recording_popup_over_a_kept_game_screen_is_the_popup_alone() {
    use crate::model::recording_menu::{Face, ViewRole};
    let settings = Settings::factory();
    let mut keeper = PlaceKeeper::new();
    let mut held = None;
    let m = keeper.open(&mut held, settings.clone(), Env::default());
    on_list(m, Game::Eggs);
    m.press(Button::A);
    m.press(Button::A);
    assert!(m.is_closed());
    keeper.drop_model(&mut held);
    let env = Env { running: Some(Game::Eggs), ..Env::default() };
    let mut plain = popup_plain(&keeper, settings.clone(), env);
    let m = keeper.open(&mut held, settings, env);
    assert!(matches!(m.screen(), Some(Screen::Rows { group, .. }) if *group == game_group(Game::Eggs)));
    m.on_request(crate::model::chords::Request::RecordingPopup);
    let actual = frame(m);
    let expected = frame(&plain);
    assert_eq!(actual.crumb.string_lossy(), "Recording", "actual crumb: {}", actual.crumb.string_lossy());
    assert!(actual.popup);
    assert_eq!(actual.tabs[0].string_lossy(), "Save states & Macros");
    assert_eq!(actual.tabs[1].string_lossy(), "Combos & Sequences");
    assert_eq!(actual.hint, expected.hint);
    assert_eq!(actual.help, expected.help);
    assert_eq!(actual.rows, expected.rows);
    assert!(actual.rows.iter().all(|r| !matches!(r.label.string_lossy().as_str(), "Start" | "Stop")));
    assert_eq!(actual, expected);
    for button in [Button::Down, Button::ZR] {
        m.press(button);
        plain.press(button);
    }
    assert_eq!(frame(m), frame(&plain));
    assert_eq!(m.recording().role(Face::Popup), ViewRole::Cpu);
}

fn recording_popup_is_the_popup_alone_over_every_kept_screen() {
    for kind in ["List", "Slider", "Rows"] {
        let settings = slider_settings();
        let mut keeper = PlaceKeeper::new();
        let mut held = None;
        let m = keeper.open(&mut held, settings.clone(), Env::default());
        match kind {
            "List" => { visit_row(m, "sdi_strength"); m.press(Button::A); }
            "Slider" => { visit_row(m, "save_damage_limits_player"); m.press(Button::A); }
            _ => { on_list(m, Game::Tech); m.press(Button::A); }
        }
        assert!(matches!((kind, m.screen()), ("List", Some(Screen::List { .. })) | ("Slider", Some(Screen::Slider { .. }))
            | ("Rows", Some(Screen::Rows { .. }))), "fixture {kind}: {:?}", m.screen());
        keeper.drop_model(&mut held);
        let plain = popup_plain(&keeper, settings.clone(), Env::default());
        let m = keeper.open(&mut held, settings, Env::default());
        assert!(matches!((kind, m.screen()), ("List", Some(Screen::List { .. })) | ("Slider", Some(Screen::Slider { .. }))
            | ("Rows", Some(Screen::Rows { .. }))), "restored {kind}: {:?}", m.screen());
        m.on_request(crate::model::chords::Request::RecordingPopup);
        assert_eq!(frame(m), frame(&plain), "{kind}");
    }
}

fn recording_popup_takes_jumps_over_a_kept_screen() {
    use crate::model::recording_menu::{Catalog, Face, SaveFile};
    let settings = slider_settings();
    let mut keeper = PlaceKeeper::new();
    let mut held = None;
    let m = keeper.open(&mut held, settings.clone(), Env::default());
    visit_row(m, "save_damage_limits_player");
    m.press(Button::A);
    assert!(matches!(m.screen(), Some(Screen::Slider { .. })) && !m.takes_jumps());
    keeper.drop_model(&mut held);
    let mut plain = popup_plain(&keeper, settings.clone(), Env::default());
    let m = keeper.open(&mut held, settings, Env::default());
    assert!(matches!(m.screen(), Some(Screen::Slider { .. })));
    m.on_request(crate::model::chords::Request::RecordingPopup);
    let catalog = Catalog { saves: (0..20).map(|i| SaveFile {
        id: format!("s{i}"), name: format!("Save {i}"), fighters: String::new(),
    }).collect(), ..Catalog::default() };
    m.recording_mut().set_catalog(catalog.clone());
    plain.recording_mut().set_catalog(catalog);
    m.press(Button::JumpDown);
    plain.press(Button::JumpDown);
    assert_eq!(plain.recording().section_cursor(Face::Popup, table::SAVES_MACROS, 0), 12);
    assert_eq!(m.recording().section_cursor(Face::Popup, table::SAVES_MACROS, 0),
        plain.recording().section_cursor(Face::Popup, table::SAVES_MACROS, 0), "jump must not become one Down");
    assert!(m.takes_jumps());
    assert_eq!(frame(m), frame(&plain));
}

fn kept_game_screen_survives_a_popup_between_two_menu_openings() {
    let settings = Settings::factory();
    let mut keeper = PlaceKeeper::new();
    let mut held = None;
    let m = keeper.open(&mut held, settings.clone(), Env::default());
    on_list(m, Game::Eggs);
    m.press(Button::A);
    m.press(Button::A);
    assert!(m.is_closed());
    keeper.drop_model(&mut held);
    let env = Env { running: Some(Game::Eggs), ..Env::default() };
    let m = keeper.open(&mut held, settings.clone(), env);
    m.on_request(crate::model::chords::Request::RecordingPopup);
    m.press(Button::B);
    assert!(!m.recording().popup_open());
    let m = keeper.open(&mut held, settings.clone(), env);
    assert_eq!(m.screen(), Some(&Screen::Rows { group: game_group(Game::Eggs), cursor: 0 }));
    keeper.drop_model(&mut held);
    let m = keeper.open(&mut held, settings, env);
    assert_eq!(m.screen(), Some(&Screen::Rows { group: game_group(Game::Eggs), cursor: 0 }));
}

fn recording_popup_reopens_on_the_role_picked_last() {
    use crate::model::recording_menu::{Face, ViewRole};
    let mut live = Settings::factory();
    let mut keeper = PlaceKeeper::new();
    let mut held = None;
    let m = keeper.open(&mut held, live.clone(), Env::default());
    m.on_request(crate::model::chords::Request::RecordingPopup);
    m.press(Button::ZR);
    assert!(m.save_roles(&mut live));
    assert!(!m.save_roles(&mut live));
    m.press(Button::B);
    keeper.drop_model(&mut held);
    let m = keeper.open(&mut held, live.clone(), Env::default());
    m.on_request(crate::model::chords::Request::RecordingPopup);
    assert_eq!(m.recording().role(Face::Popup), ViewRole::Cpu);
    assert_eq!(m.recording().selection().record_role, ViewRole::Cpu);
    assert_eq!(frame(m).role_tab, Some(1));
    assert_eq!(m.recording().tab_names().len(), 1);
    drop(held);
    let mut live = crate::model::settings::parse(&live.to_json()).settings;
    let keeper = PlaceKeeper::new();
    let mut held = None;
    let m = keeper.open(&mut held, live.clone(), Env::default());
    m.on_request(crate::model::chords::Request::RecordingPopup);
    assert_eq!(m.recording().role(Face::Popup), ViewRole::Cpu);
    assert_eq!(m.recording().selection().record_role, ViewRole::Cpu);
    assert_eq!(frame(m).role_tab, Some(1));
    assert_eq!(m.recording().tab_names().len(), 1);
    m.press(Button::ZR);
    assert!(m.save_roles(&mut live));
    drop(held);
    let live = crate::model::settings::parse(&live.to_json()).settings;
    let keeper = PlaceKeeper::new();
    let mut held = None;
    let m = keeper.open(&mut held, live, Env::default());
    m.on_request(crate::model::chords::Request::RecordingPopup);
    assert_eq!(m.recording().role(Face::Popup), ViewRole::Player);
}

fn a_role_change_is_saved_without_a_menu_close() {
    use crate::model::recording_menu::{Face, ViewRole};
    let mut live = Settings::factory();
    let mut keeper = PlaceKeeper::new();
    let mut held = None;
    let m = keeper.open(&mut held, live.clone(), Env::default());
    m.on_request(crate::model::chords::Request::RecordingPopup);
    m.press(Button::ZR);
    assert!(m.save_roles(&mut live));
    keeper.drop_model(&mut held);
    let m = keeper.open(&mut held, live, Env::default());
    assert!(!m.recording().popup_open());
    m.on_request(crate::model::chords::Request::RecordingPopup);
    assert_eq!(m.recording().role(Face::Popup), ViewRole::Cpu);
}

fn a_held_model_keeps_its_roles_at_a_menu_opening() {
    use crate::model::recording_menu::{Face, ViewRole};
    let mut live = Settings::factory();
    let keeper = PlaceKeeper::new();
    let mut held = None;
    let m = keeper.open(&mut held, live.clone(), Env::default());
    m.on_request(crate::model::chords::Request::RecordingPopup);
    m.press(Button::ZR);
    assert!(m.save_roles(&mut live));
    m.press(Button::B);
    let m = keeper.open(&mut held, live, Env::default());
    assert_eq!(m.recording().role(Face::Popup), ViewRole::Cpu);
    let m = keeper.open(&mut held, Settings::factory(), Env::default());
    assert_eq!(m.recording().role(Face::Popup), ViewRole::Cpu);
}

fn recording_page_role_is_saved_and_restores_its_view() {
    use crate::model::recording_menu::ViewRole;
    let mut live = Settings::factory();
    let keeper = PlaceKeeper::new();
    let mut held = None;
    let m = keeper.open(&mut held, live.clone(), Env::default());
    while m.page() != Page::Recording { m.press(Button::R); }
    m.press(Button::ZR);
    assert_eq!(m.recording().page_role(), ViewRole::Cpu);
    let focus = m.focus();
    assert!(m.save_roles(&mut live));
    m.press(Button::B);
    live = m.commit_onto(&live);
    drop(held);
    let live = crate::model::settings::parse(&live.to_json()).settings;
    let mut keeper = PlaceKeeper::new();
    let mut held = None;
    let m = keeper.open(&mut held, live.clone(), Env::default());
    assert_eq!(m.page(), Page::Recording);
    assert_eq!(m.recording().page_role(), ViewRole::Cpu);
    assert_eq!(m.focus(), focus);
    assert!((0..m.entry_count(Page::Recording)).all(|i| m.entry(Page::Recording, i) != Some(Entry::Group(usize::from(table::COMBOS_SEQ)))));
    assert_eq!(frame(m).role_tab, Some(1));
    m.press(Button::JumpUp);
    let later_focus = m.focus();
    assert_ne!(later_focus, focus);
    keeper.drop_model(&mut held);
    let m = keeper.open(&mut held, live, Env::default());
    assert_eq!(m.focus(), later_focus);
}

fn popup_and_page_roles_are_saved_separately() {
    use crate::model::recording_menu::{Face, ViewRole};
    for (popup, page) in [(ViewRole::Cpu, ViewRole::Player), (ViewRole::Player, ViewRole::Cpu)] {
        let mut live = Settings::factory();
        let keeper = PlaceKeeper::new();
        let mut held = None;
        let m = keeper.open(&mut held, live.clone(), Env::default());
        m.on_request(crate::model::chords::Request::RecordingPopup);
        if popup == ViewRole::Cpu { m.press(Button::ZR); }
        assert_eq!(m.recording().page_role(), ViewRole::Player);
        m.save_roles(&mut live);
        m.press(Button::B);
        while m.page() != Page::Recording { m.press(Button::R); }
        if page == ViewRole::Cpu { m.press(Button::ZR); }
        assert_eq!(m.recording().role(Face::Popup), popup);
        m.save_roles(&mut live);
        drop(held);
        let live = crate::model::settings::parse(&live.to_json()).settings;
        let keeper = PlaceKeeper::new();
        let mut held = None;
        let m = keeper.open(&mut held, live, Env::default());
        assert_eq!((m.recording().role(Face::Popup), m.recording().page_role()), (popup, page));
    }
}

#[test]
fn case_table() {
    crate::test_table::run(&[
        ("recording_popup_reopens_on_the_role_picked_last", recording_popup_reopens_on_the_role_picked_last as fn()),
        ("a_role_change_is_saved_without_a_menu_close", a_role_change_is_saved_without_a_menu_close as fn()),
        ("a_held_model_keeps_its_roles_at_a_menu_opening", a_held_model_keeps_its_roles_at_a_menu_opening as fn()),
        ("recording_page_role_is_saved_and_restores_its_view", recording_page_role_is_saved_and_restores_its_view as fn()),
        ("popup_and_page_roles_are_saved_separately", popup_and_page_roles_are_saved_separately as fn()),
        ("recording_popup_over_a_kept_game_screen_is_the_popup_alone", recording_popup_over_a_kept_game_screen_is_the_popup_alone as fn()),
        ("recording_popup_is_the_popup_alone_over_every_kept_screen", recording_popup_is_the_popup_alone_over_every_kept_screen as fn()),
        ("recording_popup_takes_jumps_over_a_kept_screen", recording_popup_takes_jumps_over_a_kept_screen as fn()),
        ("kept_game_screen_survives_a_popup_between_two_menu_openings", kept_game_screen_survives_a_popup_between_two_menu_openings as fn()),
    ]);
}

#[test]
fn grey_rules_read_the_running_game() {
    let speed = row("Target speed", table::game_group(Game::Eggs));
    let cpu = [row("CPU during a game", table::game_group(Game::Eggs)), row("CPU during a game", table::BTT_RUN)];
    let mut m = menu();
    // The rows of other games no longer grey anything.
    m.put("btt", &[0, 1]);
    m.put("tech_practice", &[0, 1, 0, 0, 0, 0]);
    assert_eq!((m.grey(speed), m.grey(cpu[0]), m.grey(cpu[1])), (None, None, None));
    let m = running(Game::Btt);
    assert_eq!((m.grey(speed), m.grey(cpu[0])), (Some(Grey::TargetsStill), None));
    let m = running(Game::Tech);
    assert_eq!((m.grey(speed), m.grey(cpu[0]), m.grey(cpu[1])), (None, Some(Grey::TechCpu), Some(Grey::TechCpu)));
    let m = running(Game::Eggs);
    assert_eq!((m.grey(speed), m.grey(cpu[0])), (None, None));
}

#[test]
fn place_targets_and_tech_views_start_their_game() {
    for (title, game, flags) in [
        ("Place targets", Game::Btt, (true, false, false)),
        ("Tech point", Game::Tech, (false, true, false)),
        ("Tech wizard", Game::Tech, (false, false, true)),
    ] {
        // From a stored Off the mode is untouched: the row shows the mode that runs.
        let mut m = running(Game::Eggs);
        m.activate(row(title, table::game_group(game)));
        assert!(m.is_closed(), "{title}");
        let out = m.take_outbox();
        assert_eq!(out.start, Some(game), "{title} starts its game (and so stops Eggs-ercise)");
        assert_eq!((out.place_targets, out.tech_point, out.tech_wizard), flags, "{title}");
        assert_eq!(m.get("tech_practice"), &[1, 0, 0, 0, 0, 0], "{title}");
    }
}

#[test]
fn reset_page_covers_the_sub_screen_rows() {
    let mut m = menu();
    m.put("eggsercise", &[0, 0, 0, 1, 0]);
    m.put("practice_cpu", &[0, 1]);
    m.put("tech_camera", &[0, 1]);
    m.page = Page::FightersStages;
    m.reset_page();
    let (_, changed) = m.take_page_reset().unwrap();
    assert_eq!((m.get("eggsercise"), m.get("practice_cpu"), m.get("tech_camera")), (&[1, 0, 0, 0, 0][..], &[1, 0][..], &[1, 0][..]));
    assert_eq!(changed.iter().filter(|id| **id == "practice_cpu").count(), 1, "one key, reset once");
    assert!(changed.contains(&"eggsercise") && changed.contains(&"tech_camera"));
}

/// parry-label-fix (2026-11-19): every practice game's mode row lists exactly the stored options after its retired Off,
/// each under its own name. A display index shows the label of the stored option it maps to, the counts match, the
/// list never offers "Off", and an older file's stored Off shows the first mode. The stored format does not change.
#[test]
fn every_mode_row_labels_the_stored_option_it_writes() {
    use crate::model::frame::{write_value, Text};
    // Each mode row's stored options by stored index, as the engines read them (index 0 is the retired Off).
    let named: [(&str, &[&str]); 3] = [
        ("eggsercise", &["Off", "1 minute", "10 targets", "20 targets", "Free practice"]),
        ("tech_practice", &["Off", "20 attempts", "10 attempts", "1 minute", "3 minutes", "Free practice"]),
        ("parry_practice", &["Off", "10 attempts", "Free practice"]),
    ];
    let rows: Vec<&str> = Game::ALL.iter().filter_map(|g| g.mode_row()).collect();
    assert_eq!(rows, named.map(|(id, _)| id), "every mode row is covered");
    for (id, names) in named {
        let r = ROWS.iter().position(|row| row.id == id).unwrap();
        let skip = crate::model::practice_games::retired(id);
        let stored = Settings::factory().menu.get(id).unwrap().len();
        assert_eq!((skip, stored), (1, names.len()), "{id}: one retired Off, then the modes");
        let m = menu();
        assert_eq!(m.option_count(r), stored - skip, "{id}: one display option per stored mode");
        for shown in 0..m.option_count(r) {
            let value = m.option_value(r, shown).unwrap();
            assert_eq!(value, shown + skip, "{id}");
            assert_eq!(m.dropdown_label(r, shown).map(|(label, _)| label), Some(names[value]), "{id}: display {shown} is stored {value}");
            let mut file = vec![0u8; stored];
            file[value] = 1;
            let mut settings = Settings::factory();
            settings.menu.set(id, &file).unwrap();
            let m = Menu::new(settings, Env::default());
            assert_eq!(m.value(r), RowValue::Choice(Some(shown)), "{id}: stored {value} reads back");
            let mut text = Text::<72>::new();
            write_value(&m, r, &mut text);
            assert_eq!(String::from_utf16(text.units()).unwrap(), format!("<  {}  >", names[value]), "{id}: stored {value}");
        }
        assert!((0..m.option_count(r)).all(|i| m.dropdown_label(r, i).is_some_and(|(label, _)| label != "Off")), "{id}");
        let mut off = vec![0u8; stored];
        off[0] = 1;
        let mut settings = Settings::factory();
        settings.menu.set(id, &off).unwrap();
        let m = Menu::new(settings, Env::default());
        let mut text = Text::<72>::new();
        write_value(&m, r, &mut text);
        assert_eq!(String::from_utf16(text.units()).unwrap(), format!("<  {}  >", names[1]), "{id}: a stored Off shows the first mode");
    }
}
}
