fn visible(m: &Menu) -> Vec<String> {
    let f = frame(m);
    f.rows.iter().take(f.row_count as usize).map(|r| r.label.string_lossy()).collect()
}

fn presses(m: &mut Menu, keys: &[Button]) { for &key in keys { m.press(key); } }

#[test]
fn pictured_roots_and_two_press_start() {
    for waiting_room in [false, true] {
        for (game, labels) in [
            (Game::Eggs, &["Start", "Session", "Breaks on", "Hitboxes", "Hit rule", "Target flight", "Run settings"][..]),
            (Game::LedgeTrap, &["Start", "CPU level", "Set up…", "Saved set-ups", "Save this set-up…", "Ledge options", "Session", "CPU fighter", "Round rules"]),
            (Game::Tech, &["Start", "Session", "Set up…", "Surface", "Tech point", "Launch settings", "Attempt settings"]),
            (Game::GuardEdge, &["Start", "CPU fighter and mode", "Set up…", "Saved set-ups", "Save this set-up…", "Session", "Start conditions"]),
        ] {
            let mut m = Menu::new(Settings::factory(), Env { waiting_room, ..Env::default() });
            on_list(&mut m, game);
            m.press(Button::A);
            assert_eq!(visible(&m), labels);
            assert_eq!(crate::model::bridge_state::list_view(&m).count, labels.len());
            m.press(Button::A);
            assert!(m.is_closed());
            assert_eq!(m.take_outbox().start, Some(game));
        }
    }
}

#[test]
fn forward_routes_change_the_pictured_settings() {
    use Button::{A, Down as D, Right as R, B, Y};
    let mut m = opened(Game::Eggs);
    presses(&mut m, &[D,D,D,D,R]); // six including open
    assert!(m.settings().menu.egg_precision().options.random);
    m.press(Y);
    assert!(!m.settings().menu.egg_precision().options.random);
    presses(&mut m, &[D,A,R]); // Disc to CPU: open, five Down, A, Right
    assert_eq!(m.get("eggsercise_target"), &[0,1]);
    assert_eq!(visible(&m), ["Target", "Target speed", "Spawn area", "Moving paths", "Target expiry"]);
    m.press(B);
    assert_eq!(m.help_row().unwrap().title, "Target flight");
    let mut m = opened(Game::LedgeTrap);
    presses(&mut m, &[D,R]);
    assert_eq!(m.practice_cpu_pick(Drill::LedgeTrap).level, 1);
    let mut m = opened(Game::Tech);
    presses(&mut m, &[D,D,D,D,D,D,A,D,D,R]);
    assert_eq!(m.get("tech_camera"), &[0,1]);
    m.press(B);
    assert_eq!(m.help_row().unwrap().title, "Attempt settings");
    for (down, wizard) in [(2,true),(4,false)] {
        let mut m = opened(Game::Tech);
        for _ in 0..down { m.press(D); }
        m.press(A);
        let out = m.take_outbox();
        assert_eq!((out.tech_wizard,out.tech_point), (wizard,!wizard));
    }
    let mut m = opened(Game::GuardEdge);
    presses(&mut m, &[D,D,D,A]);
    assert!(matches!(m.screen(), Some(Screen::External(Editor::DrillSaved(Drill::GuardEdge)))));
    let mut m = opened(Game::GuardEdge);
    presses(&mut m, &[D,D,D,D,D,D,A,D,D,A]);
    assert_eq!(m.get("edge_under"), &[1,0]);
}

#[test]
fn conditional_row_returns_to_controller() {
    let mut m = opened(Game::GuardEdge);
    m.put_one_hot("edge_difficulty", 1);
    presses(&mut m, &[Button::Down,Button::Down]);
    assert_eq!(m.help_row().unwrap().id, "edge_reaction");
    m.put_one_hot("edge_reaction", 2);
    m.put_one_hot("edge_difficulty", 0);
    assert_eq!(m.help_row().unwrap().title, "CPU fighter and mode");
    assert!(!visible(&m).contains(&"Reaction".to_owned()));
    m.put_one_hot("edge_difficulty", 1);
    assert_eq!(m.get("edge_reaction"), &[0,0,1]);
}

#[test]
fn launch_editor_retains_both_ends() {
    use Button::{A, B, Down as D, Right as R, Up, Y};
    let mut m = opened(Game::Tech);
    presses(&mut m, &[D,D,D,D,D,A]);
    assert_eq!(visible(&m), ["Starting percent", "Knockback", "Hit damage", "Angle", "Start position", "Time to contact", "Delay before launch"]);
    presses(&mut m, &[D,D,D,D,A]);
    assert_eq!(visible(&m), ["Mode"]);
    m.put("tech_start_range", &[79,80]);
    m.press(R);
    assert_eq!(visible(&m), ["Mode", "Value"]);
    presses(&mut m, &[D,A]);
    assert_eq!(visible(&m), ["Value"]);
    let f = frame(&m);
    assert!(f.crumb.string_lossy().ends_with("Start position  >  Value"), "{:?}", f.crumb);
    assert_eq!(f.hint.string_lossy(), "A edit   B back");
    presses(&mut m, &[A,Up,Up]);
    assert_eq!(m.get("tech_start_range"), &[81,81]);
    presses(&mut m, &[D,B,B,Up,R]);
    assert_eq!(visible(&m), ["Mode", "Range"]);
    assert_eq!(m.get("tech_start_range"), &[80,81]);
    m.press(R);
    assert_eq!(visible(&m), ["Mode"]);
    m.press(R);
    assert_eq!(m.get("tech_start_range"), &[80,81]);
    m.press(B);
    m.press(Y);
    assert_eq!(m.get("tech_start_range"), Settings::factory().menu.get("tech_start_range").unwrap());
}
