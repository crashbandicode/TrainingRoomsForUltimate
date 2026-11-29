lib_unit_tests! {
use super::*;
use crate::model::edge_juggle::saved::Rows;

#[test]
fn each_game_lists_saved_setups_and_save_this_setup_under_set_up() {
    for (game, drill) in [
        (Game::GuardEdge, Drill::GuardEdge),
        (Game::Juggler, Drill::Juggler),
        (Game::LedgeTrap, Drill::LedgeTrap),
    ] {
        let rows: Vec<_> = ROWS.iter().filter(|row| row.group == game_group(game)).collect();
        let setup = rows.iter().position(|row| row.title == "Set up…").unwrap();
        assert_eq!(rows[setup + 1].title, "Saved set-ups");
        assert!(matches!(rows[setup + 1].control, Control::Editor(Editor::DrillSaved(d)) if d == drill));
        assert_eq!(rows[setup + 2].title, "Save this set-up…");
        assert!(matches!(rows[setup + 2].control, Control::Editor(Editor::DrillSave(d)) if d == drill));
    }
}

#[test]
fn loading_a_setup_writes_its_percent_and_options_into_the_rows() {
    let mut menu = Menu::new(Settings::factory(), Env::default());
    let edge = Rows { percent: 80, under_stage: true, jumps_used: true, ledge: [0; 4] };
    assert!(!menu.load_drill(Drill::GuardEdge, &edge));
    assert_eq!(menu.drill_rows(Drill::GuardEdge), edge);
    assert_eq!(menu.get("edge_under"), &[1, 0]);
    assert_eq!(menu.get("edge_jumps"), &[0, 1]);
    let trap = Rows { percent: 42, ledge: [1, 0, 1, 0], ..Rows::default() };
    assert!(!menu.load_drill(Drill::LedgeTrap, &trap));
    assert_eq!(menu.drill_rows(Drill::LedgeTrap), trap);
    assert_eq!(menu.get("trap_options"), &[1, 0, 1, 0]);
    let max_trap = Rows { percent: 300, ledge: [5, 0, 5, 5], ..Rows::default() };
    assert!(!menu.load_drill(Drill::LedgeTrap, &max_trap));
    assert_eq!(menu.drill_rows(Drill::LedgeTrap), max_trap);
    let before = menu.settings().clone();
    assert!(!menu.load_drill(Drill::Juggler, &Rows { percent: 99, ..Rows::default() }));
    assert_eq!(menu.drill_rows(Drill::Juggler), Rows::default());
    assert_eq!(menu.settings(), &before);
}

#[test]
fn loading_while_the_drill_runs_restarts_it_at_the_close_and_stop_cancels_that() {
    for drill in [Drill::GuardEdge, Drill::Juggler, Drill::LedgeTrap] {
        let game = drill.game();
        let mut menu = Menu::new(Settings::factory(), Env { running: Some(game), ..Env::default() });
        assert!(menu.load_drill(drill, &Rows::default()));
        assert_eq!(menu.outbox().start, Some(game));
        assert!(!menu.outbox().resume_parry);
        let start = ROWS.iter().position(|r| matches!(r.control, Control::Start(g) if g == game)).unwrap();
        menu.activate(start);
        assert!(menu.outbox().stop);
        assert_eq!(menu.outbox().start, None);
    }
}
}
