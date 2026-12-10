fn visible(m: &Menu) -> Vec<String> {
    let f = frame(m);
    f.rows.iter().take(f.row_count as usize).map(|r| r.label.string_lossy()).collect()
}

fn presses(m: &mut Menu, keys: &[Button]) { for &key in keys { m.press(key); } }

#[test]
fn eggs_progress_switches_do_not_change_the_goal_or_geographic_areas() {
    use crate::model::egg_progress::{TRACK, ADAPTIVE, ADAPT_TO};
    use Button::{A, B, Up, Down, Right};
    for waiting_room in [false, true] {
        let mut m = Menu::new(Settings::factory(), Env { waiting_room, ..Env::default() });
        on_list(&mut m, Game::Eggs); m.press(A);
        let goal = m.get("eggsercise").to_vec();
        let areas = m.get("eggsercise_area").to_vec();
        let area = row("Spawn area", table::EGG_FLIGHT);
        assert_eq!(m.popup_count(area), 3);
        focus_btt_subrow(&mut m, "eggsercise"); presses(&mut m, &[A, Up]);
        let shown = frame(&m);
        assert_eq!((shown.rows[4].label.string_lossy(), shown.rows[4].value.string_lossy()), ("Track progress".into(), "Off".into()));
        presses(&mut m, &[A, B]);
        assert_eq!(m.get(TRACK), [0, 1]); assert_eq!(m.get("eggsercise"), goal);
        focus_btt_subrow(&mut m, "egg_flight"); m.press(A);
        focus_btt_subrow(&mut m, "eggsercise_area"); presses(&mut m, &[A, Up, A, B]);
        assert_eq!(m.get(ADAPTIVE), [0, 1]); assert_eq!(m.get("eggsercise_area"), areas);
        m.press(Down); assert_eq!(m.help_row().unwrap().title, "Adapt to");
        m.press(A); assert_eq!(visible(&m), ["Speed"]); m.press(B);
        m.egg_rules.options.counters = true; m.egg_rules.options.any_hit = true;
        m.press(A); assert_eq!(visible(&m), ["Speed"]); m.press(B);
        m.egg_rules.options.any_hit = false;
        m.egg_rules.selections.push(crate::model::hitbox_choice::CourseSelection { key: crate::model::trace_hit::TraceKey { kind: 0, motion: 1, slot: 0, part: 0, line: 1, ordinal: 1 }, number: 0 });
        m.press(Right);
        assert_eq!(m.get(ADAPT_TO), [0, 1]);
        m.egg_rules.options.counters = false;
        assert_eq!(m.value(row("Adapt to", table::EGG_FLIGHT)), RowValue::Choice(Some(0)));
        m.press(Down); assert_eq!(m.help_row().unwrap().title, "Adaptive strength");
        assert_eq!(m.value(row("Adaptive strength", table::EGG_FLIGHT)), RowValue::Choice(Some(1)));
        m.press(A); assert_eq!(visible(&m), ["Low", "Medium", "High"]); m.press(B);
        m.press(Right); assert_eq!(m.get("eggsercise_strength"), [0, 0, 1]);
        m.put_one_hot(TRACK, 0); assert_eq!(m.help_row().unwrap().title, "Spawn area");
        assert!(!m.sub_rows(table::EGG_FLIGHT).any(|r| ROWS[r].id == "eggsercise_strength"));
        assert_eq!(m.popup_count(area), 3);
        m.press(B); focus_btt_subrow(&mut m, "egg_progress_chart"); m.press(A);
        assert_eq!(m.screen(), Some(&Screen::External(Editor::EggProgress)));
        m.press(B); assert_eq!(m.help_row().unwrap().title, "Progress");
    }
}

#[test]
fn quiz_trial_root_visibility_focus_and_retention() {
    use Button::{A, Down, Right};
    for waiting_room in [false, true] {
        let mut m = Menu::new(Settings::factory(), Env { waiting_room, ..Env::default() });
        on_list(&mut m, Game::Eggs);
        m.press(A);
        let basic = ["Start", "Session", "Breaks on", "Hitboxes", "Hit rule", "Target flight", "Run settings", "Progress"];
        let labels = |m: &Menu| m.sub_rows(table::game_group(Game::Eggs)).map(|r| ROWS[r].title).collect::<Vec<_>>();
        assert_eq!(labels(&m), basic);
        focus_btt_subrow(&mut m, "egg_requirement");
        m.press(Right);
        assert_eq!(labels(&m), ["Start", "Session", "Breaks on", "Hitboxes", "Hit rule", "Pin name above P1", "Quiz draw", "Target flight", "Run settings", "Progress"]);
        presses(&mut m, &[Down, Right, Down, Right]);
        assert_eq!(m.help_row().unwrap().title, "Quiz draw");
        m.put_one_hot("egg_requirement", 2);
        assert_eq!(m.help_row().unwrap().title, "Hit rule");
        assert_eq!(labels(&m), basic);
        m.press(Down);
        m.put_one_hot("egg_requirement", 1);
        assert_eq!(m.help_row().unwrap().title, "Target flight");
        assert_eq!(m.get("eggsercise_quiz_pin"), [0, 1]);
        assert_eq!(m.get("eggsercise_quiz_draw"), [0, 1, 0]);
        focus_btt_subrow(&mut m, "eggsercise_quiz_pin");
        m.press(A);
        m.put_one_hot("egg_requirement", 0);
        assert!(matches!(m.screen(), Some(Screen::Rows { .. })));
        assert_eq!(m.help_row().unwrap().title, "Hit rule");
    }
}

#[test]
fn quiz_trial_names_follow_review_without_requiring_a_trace() {
    for waiting_room in [false, true] {
        for trace in [false, true] {
            let settings = settings::parse(r#"{"menu":{"eggsercise_precision":{"selections":[{"key":{"kind":8,"motion":12345,"slot":2,"part":1,"line":26,"ordinal":1},"number":7}]}}}"#).settings;
            let mut m = Menu::new(settings, Env { waiting_room, btt_trace_available: trace, ..Env::default() });
            on_list(&mut m, Game::Eggs); m.press(Button::A);
            focus_btt_subrow(&mut m, "eggsercise_hitboxes"); m.press(Button::A);
            let mut expected = vec!["Record Trace"];
            if trace { expected.push("Review Trace"); }
            expected.extend(["Selected names", "Projectiles break targets", "Wrong hit flash", "Accuracy tracking"]);
            assert_eq!(visible(&m), expected);
        }
    }
}

#[test]
fn review_reset_eggs_hitboxes_and_hit_rule_independently() {
    use Button::{A, B, Down, Right, Up, Y};
    let settings = settings::parse(r#"{"menu":{"eggsercise_precision":{"selections":[{"key":{"kind":8,"motion":12345,"slot":2,"part":1,"line":26,"ordinal":1},"number":7}],"options":{"flash":true}}},"defaults_menu":{"eggsercise_precision":{"options":{"random":true}}}}"#).settings;
    let mut m = Menu::new(settings, Env::default());
    on_list(&mut m, Game::Eggs);
    m.press(A);
    let choice = m.egg_name_rows()[0].0;
    m.rename_egg(choice, "tip");
    focus_btt_subrow(&mut m, "egg_requirement");
    m.press(Y);
    assert_eq!(m.egg_choice_count(), 1);
    assert_eq!(m.egg_name_rows()[0].1, "tip");
    assert!(m.egg_rules.options.random && m.egg_rules.options.flash);
    presses(&mut m, &[Right, Up, Y]); // Any hit, then reset only Hitboxes
    let saved = m.settings().menu.egg_precision();
    assert!(saved.selections.is_empty() && !saved.options.flash);
    assert!(m.kept(crate::model::egg_names::KEY).is_none_or(|book| book.get("7").is_none()));
    assert!(saved.options.any_hit && !saved.options.random, "Hitboxes must not reset its sibling Hit rule");
    presses(&mut m, &[Down, B]);
    m.reset_page();
    assert_eq!(m.settings().menu.egg_precision(), m.settings().defaults.egg_precision());
    assert!(m.outbox().course_options.is_none(), "Eggs reset must not edit the loaded BTT course");
}

#[test]
fn review_portrait_names_the_controls_it_offers() {
    for (game, id, title) in [(Game::GuardEdge, "edge_difficulty", "CPU fighter and mode"), (Game::LedgeTrap, "trap_cpu_fighter", "CPU fighter")] {
        let mut m = opened(game);
        focus_btt_subrow(&mut m, id);
        m.press(Button::A);
        let crumb = frame(&m).crumb.string_lossy();
        assert!(crumb.contains(&format!("{title}   page ")), "{crumb}");
    }
}

#[test]
fn pictured_roots_and_two_press_start() {
    for waiting_room in [false, true] {
        for (game, labels) in [
            (Game::Eggs, &["Start", "Session", "Breaks on", "Hitboxes", "Hit rule", "Target flight", "Run settings", "Progress"][..]),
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
