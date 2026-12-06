// Host tests for the waiting-room clock. Declared from lib.rs under cfg(test).
// The by-path test crates include model.rs and cannot see crate::engine, so these tests do not live in lobby_flag.rs.
#[cfg(test)]
mod tests {
    use crate::model::lobby_flag::{is_waiting_room, scene_key, step, FlagClock, Scene, Step};
    use crate::engine::macro_ui::clip_panel::CloseInputGuard;
    use crate::engine::stages::training_stage_rotation_policy::{TRAINING_MELEE, TRAINING_MODE};
    use crate::model::developer_reload::qualifies;
    use crate::model::input_delay::applies;
    use crate::model::lra_reset::x8_write;
    use crate::model::scene::{self, Facts};
    use crate::model::stage_hazards::rule_byte;
    use crate::model::state::hooks::{self, DeathParam};
    use crate::model::state::pokemon::{self, SwitchEffect};
    use crate::model::state::settings::StateSettings;

    const WAITING: Scene = Scene {
        initialized: true,
        melee: 0x0d,
        mode: 0x0701_0100,
    };
    const LOCAL_WAITING: Scene = Scene {
        initialized: true,
        melee: 0x0d,
        mode: 0x0201_0000,
    };
    const BATTLE: Scene = Scene {
        initialized: true,
        melee: 0x0e,
        mode: 0x0701_0101,
    };
    /// The mapped slot is not an input of `step`. Each label calls the same function.
    const STATIONS: &[&str] = &[
        "slot 0",
        "slot 1",
        "slot 2",
        "slot 3",
        "no input-mapping call",
    ];
    const DEATH: [DeathParam; 5] = [
        DeathParam::DeadRebirthWaitFrame,
        DeathParam::RebirthMoveFrame,
        DeathParam::RebirthWaitFrame,
        DeathParam::RebirthInvincibleFrame,
        DeathParam::RebirthInvincibleAddFrame,
    ];

    fn live(native: bool, active: bool) -> bool {
        // After a tick the flag is on only in a live waiting room, so the room fact matches it.
        scene::is_training(Facts {
            native_training: native,
            lobby_active: active,
            waiting_room: true,
            busy: false,
        })
    }

    /// The predicate as a query sees it: the cached flag, the live scene, no clock tick.
    fn asked(flag: bool, scene: Option<Scene>, native: bool) -> bool {
        scene::is_training(Facts {
            native_training: native,
            lobby_active: flag,
            waiting_room: scene.is_some_and(is_waiting_room),
            busy: false,
        })
    }

    fn native_of(scene: Scene) -> bool {
        scene.initialized && scene.melee == TRAINING_MELEE && scene.mode == TRAINING_MODE
    }

    /// Menu On, then the UI becomes ready, then one more tick of the same scene. That is a live
    /// waiting room. The first tick is not live: the layout is not ready yet.
    fn ready(scene: Scene) -> FlagClock {
        let (mut clock, first) = step(FlagClock::new(), Some(scene), true);
        assert!(
            !first.active,
            "a waiting room is not practice until its UI is ready"
        );
        clock.ui_ready = true;
        let (clock, decision) = step(clock, Some(scene), true);
        assert_eq!(
            decision,
            Step {
                scene_changed: false,
                suspend_waiting: false,
                active: true,
                active_changed: true
            }
        );
        assert!(live(false, true));
        clock
    }

    /// `lobby::update`'s three calls, in its order (`tests/practice_menu_runtime.rs` pins them in the source).
    fn pass(clock: FlagClock, scene: Scene, setting_on: bool, holds: bool, releasing: bool) -> (FlagClock, Step, bool, bool) {
        use crate::model::lobby_flag::{release, released_clock};
        let (practice_on, releasing, stop) = if !setting_on && clock.was_active {
            release(setting_on, clock.was_active, holds, releasing)
        } else {
            (setting_on, false, false)
        };
        let (next, decision) = step(released_clock(clock, releasing), Some(scene), practice_on);
        (next, decision, releasing, stop)
    }

    /// F15-4: the draw pass can read the Off before the game thread and drop the room's readiness first. `holds` is
    /// whatever still owes the partner: a running drill, or only its borrowed fighter after Stop or after B in a picker.
    fn off_keeps_practice_until_the_partner_is_back_whichever_thread_saw_the_off_first() {
        for draw_first in [true, false] {
            let mut clock = ready(WAITING);
            clock.ui_ready = !draw_first;
            let (next, decision, mut releasing, stop) = pass(clock, WAITING, false, true, false);
            assert!(decision.active && !decision.active_changed, "draw_first={draw_first}");
            assert!(releasing && stop);
            clock = next;
            for n in 0..600 {
                clock.ui_ready = n % 2 == 0;
                let (next, decision, still, stop) = pass(clock, WAITING, false, true, releasing);
                assert!(decision.active && still && !stop, "pass {n}");
                (clock, releasing) = (next, still);
            }
            let (next, decision, still, stop) = pass(clock, WAITING, false, false, releasing);
            assert!(!decision.active && decision.active_changed && !still && !stop);
            let (_, decision, still, _) = pass(next, WAITING, false, true, still);
            assert!(!decision.active && !still, "an ended practice starts no release");
        }
    }

    fn off_with_nothing_owed_ends_practice_at_once() {
        for ui_ready in [true, false] {
            let mut clock = ready(WAITING);
            clock.ui_ready = ui_ready;
            let (_, decision, releasing, stop) = pass(clock, WAITING, false, false, false);
            assert!(!decision.active && decision.active_changed && !releasing && !stop);
        }
    }

    fn leaving_the_room_ends_a_release() {
        let mut clock = ready(WAITING);
        clock.ui_ready = false;
        let (clock, _, releasing, _) = pass(clock, WAITING, false, true, false);
        let (_, decision, _, _) = pass(clock, BATTLE, false, true, releasing);
        assert!(!decision.active && decision.scene_changed && decision.suspend_waiting);
    }

    fn a_room_whose_layout_is_not_ready_is_not_practice_without_a_release() {
        let mut clock = ready(WAITING);
        clock.ui_ready = false;
        let (_, decision, releasing, _) = pass(clock, WAITING, true, true, false);
        assert!(!decision.active && !releasing);
        assert_eq!(crate::model::lobby_flag::released_clock(clock, false), clock);
    }

    fn release_holds_the_room_until_restored() {
        use crate::model::lobby_flag::release;
        for was_active in [false, true] {
            for holds in [false, true] {
                for releasing in [false, true] {
                    assert_eq!(release(true, was_active, holds, releasing), (true, false, false));
                }
            }
        }
        for holds in [false, true] {
            for releasing in [false, true] {
                assert_eq!(release(false, false, holds, releasing), (false, false, false));
            }
        }
        for releasing in [false, true] {
            assert_eq!(release(false, true, false, releasing), (false, false, false));
        }
        assert_eq!(release(false, true, true, false), (true, true, true));
        assert_eq!(release(false, true, true, true), (true, true, false));
    }

    fn release_remains_requested_while_the_partner_is_held() {
        let mut releasing = false;
        for step in 0..100_000 {
            let (on, next, stop) = crate::model::lobby_flag::release(false, true, true, releasing);
            assert!(on, "held partner must keep practice requested at step {step}");
            assert!(next);
            assert_eq!(stop, step == 0);
            releasing = next;
        }
    }

    fn battle_from(station: &str, clock: FlagClock) -> Step {
        let (_, decision) = step(clock, Some(BATTLE), true);
        assert_eq!(
            decision,
            Step {
                scene_changed: true,
                suspend_waiting: true,
                active: false,
                active_changed: true
            },
            "{station}: leaving a live waiting room"
        );
        assert!(
            !live(false, decision.active),
            "{station}: the battle's first frame is not Training"
        );
        decision
    }

    fn training_behaviour_follows_the_live_scene_at_every_station() {
        let modes = [
            0x0201_0000,
            0x0701_0100,
            0x0701_0101,
            0x0404_0000,
            0,
            0x0601_0000,
            0x8701_0100,
        ];
        for station in STATIONS {
            let clock = ready(WAITING);
            assert!(clock.was_active, "{station}: the waiting room's flag is on");
            assert!(live(false, true), "{station}: the live waiting room stays practice");
            battle_from(station, clock);
            let training = Scene {
                initialized: true,
                melee: TRAINING_MELEE,
                mode: TRAINING_MODE,
            };
            let (clock, entered) = step(clock, Some(training), true);
            assert!(!entered.active, "{station}");
            assert!(
                live(true, entered.active),
                "{station}: native Training stays Training"
            );
            let (_, left) = step(clock, Some(BATTLE), true);
            assert!(left.scene_changed, "{station}");
            assert!(
                !live(false, left.active),
                "{station}: Training then a battle is not Training"
            );
            let clock = ready(WAITING);
            let (_, off) = step(clock, Some(WAITING), false);
            assert!(
                !off.active && !live(false, off.active),
                "{station}: the menu off leaves the room"
            );
            assert!(!scene::is_training(Facts {
                native_training: true,
                lobby_active: true,
                waiting_room: true,
                busy: true
            }));
            for melee in 0u8..=0x21 {
                for mode in modes {
                    for initialized in [false, true] {
                        let dest = Scene {
                            initialized,
                            melee,
                            mode,
                        };
                        let (next, decision) = step(clock, Some(dest), true);
                        let native = native_of(dest);
                        let on = live(native, decision.active);
                        if scene_key(dest) == scene_key(WAITING) {
                            assert!(
                                decision.active && on && !decision.scene_changed,
                                "{station}: {dest:?}"
                            );
                        } else if native {
                            assert!(
                                on && !decision.active && decision.suspend_waiting,
                                "{station}: {dest:?}"
                            );
                        } else {
                            assert!(
                                !on && !decision.active && decision.suspend_waiting,
                                "{station}: {dest:?}"
                            );
                            if is_waiting_room(dest) {
                                let mut again = next;
                                again.ui_ready = true;
                                let (_, resumed) = step(again, Some(dest), true);
                                assert!(
                                    resumed.active && live(false, true),
                                    "{station}: {dest:?} resumes"
                                );
                            }
                        }
                    }
                }
            }
            let local = ready(LOCAL_WAITING);
            battle_from(station, local);
        }
    }

    fn slot_one_still_tears_the_waiting_room_down() {
        let clock = ready(WAITING);
        let decision = battle_from("slot 1", clock);
        assert!(decision.scene_changed && decision.suspend_waiting);
        let again = step(clock, Some(BATTLE), true);
        let (_, second) = step(again.0, Some(BATTLE), true);
        assert!(
            !second.scene_changed && !second.suspend_waiting,
            "the teardown runs once per change"
        );
    }

    fn a_battle_at_station_1_keeps_the_games_death_parameters() {
        let settings = StateSettings::default();
        assert!(settings.enable && !settings.autoload && !settings.respawn_invincibility);
        let clock = ready(WAITING);
        for param in DEATH {
            let stuck =
                hooks::param_override(param, &settings, false, live(false, clock.was_active));
            assert!(
                stuck.is_some(),
                "the live waiting room substitutes {param:?} = {stuck:?}"
            );
        }
        assert_eq!(
            hooks::param_override(DeathParam::DeadRebirthWaitFrame, &settings, false, true),
            Some(1)
        );
        for param in DEATH.into_iter().skip(1) {
            assert_eq!(
                hooks::param_override(param, &settings, false, true),
                Some(0)
            );
        }
        let decision = battle_from("slot 1", clock);
        let training = live(false, decision.active);
        assert!(!training);
        for param in DEATH {
            assert_eq!(
                hooks::param_override(param, &settings, false, training),
                None,
                "{param:?} stays the game's own value"
            );
        }
    }

    /// The scene is already the battle and the clock has not run. The cached flag is still true.
    /// Queries, the five death parameters and every widened gate answer like vanilla. Unreadable
    /// mode words are not a waiting room, so the lobby term is false then too.
    fn a_battle_with_no_clock_tick_is_not_training() {
        let settings = StateSettings::default();
        assert!(asked(true, Some(WAITING), false), "the same flag in the waiting room is practice");
        assert!(!asked(true, Some(BATTLE), false), "no tick, and the battle is not Training");
        assert!(!asked(true, None, false), "unreadable mode words are not a waiting room");
        assert!(asked(true, Some(BATTLE), true), "native Training does not depend on the lobby flag");
        let training = asked(true, Some(BATTLE), false);
        for param in DEATH {
            assert_eq!(
                hooks::param_override(param, &settings, false, training),
                None,
                "{param:?} stays the game's own value before the first tick"
            );
        }
        let found = runtime_gates();
        assert!(found.len() > 20);
        for (file, line, text, site) in &found {
            assert!(
                !replaces(site, training) && !replaces(site, asked(true, None, false)),
                "{file}:{line} {site} answers Training before the first tick: {text}"
            );
        }
    }

    fn a_waiting_room_after_a_station_1_battle_practices_again() {
        let clock = ready(WAITING);
        let (clock, _) = step(clock, Some(BATTLE), true);
        assert!(!clock.was_active);
        let (mut clock, arrived) = step(clock, Some(WAITING), true);
        assert!(
            arrived.scene_changed && !arrived.active,
            "the room is back, the layout is not ready"
        );
        assert!(!live(false, arrived.active));
        clock.ui_ready = true;
        let (_, practicing) = step(clock, Some(WAITING), true);
        assert!(practicing.active && !practicing.scene_changed);
        assert!(live(false, practicing.active));
    }

    fn every_is_training_answer_is_vanilla_outside_training() {
        let found = runtime_gates();
        assert!(found.len() > 20, "the scan missed the runtime gates");
        let mut hooks = 0;
        for (file, line, text, site) in &found {
            match *site {
                "comment" | "definition" | "forwarder" | "native_predicate" => {
                    assert!(!replaces(site, false), "{file}:{line} {text}");
                    assert!(
                        !replaces(site, true),
                        "{file}:{line} is not a lobby-flag answer"
                    );
                }
                _ => {
                    hooks += 1;
                    assert!(
                        !replaces(site, false),
                        "{file}:{line} {site} replaces the game outside Training: {text}"
                    );
                    assert!(
                        replaces(site, true),
                        "{file}:{line} {site} is not actually gated: {text}"
                    );
                }
            }
        }
        assert!(hooks > 15, "the widened gates were classified as comments");
        // Online audit F2 (2026-12-02): a gate that is deleted leaves the scan unnoticed, so each class is required by name.
        for class in ["mac_meter", "kirby_copy", "save_state_frame", "joker", "wiifit", "wing", "fighter_se", "effect", "forced_off"] {
            assert!(found.iter().any(|(_, _, _, site)| *site == class), "the {class} gate is gone");
        }
    }

    fn replaces(site: &str, training: bool) -> bool {
        let settings = StateSettings::default();
        match site {
            "comment" | "definition" | "forwarder" | "native_predicate" => false,
            "death_params" => DEATH
                .iter()
                .any(|param| hooks::param_override(*param, &settings, false, training).is_some()),
            "quake" => training && hooks::quake_suppressed(true),
            "sound" => training && hooks::sound_silenced(true),
            "effect" => training && hooks::effect_hidden(true, false),
            "pokemon_switch" => {
                training && pokemon::switch_effect_hidden(SwitchEffect::FlyingPlate, true)
            }
            "score_aura" => training && hooks::score_aura_hidden(true),
            "hazards" => rule_byte(true, training).is_some(),
            "input_delay" => applies(0, training),
            "lra_reset" => x8_write(false, training, false).is_some(),
            "developer_reload" => qualifies(0, training, u32::MAX),
            "close_input" => {
                let mut guard = CloseInputGuard::new();
                guard.arm(4);
                guard.poll(training, true)
            }
            "forced_off" | "joker" | "mac_meter" | "wiifit" | "wing" | "fighter_se"
            | "pokemon_decide" | "kirby_copy" | "save_state_frame" | "p1_chords"
            | "operator_input" | "developer_float" | "hitbox_draw" | "hud_draw" | "egg_zone"
            | "character_items" | "kirby_hats" => training,
            other => panic!("no vanilla answer for {other}"),
        }
    }

    fn runtime_gates() -> Vec<(String, usize, String, &'static str)> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut files = Vec::new();
        rust_files(&root.join("src/runtime"), &mut files);
        files.sort();
        let mut found = Vec::new();
        for path in files {
            let file = path.strip_prefix(root).unwrap().components()
                .map(|part| part.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|err| panic!("{}: {err}", path.display()));
            if file.ends_with("features/states.rs") {
                // These hooks now prove the same vanilla fallback with the issuing receipt after native calls.
                for (function, class, check) in [
                    ("state_joker_summon_hook", "joker", "if origin_live(origin)"),
                    ("state_kirby_opff_hook", "kirby_copy", "if origin_live(origin) && KIRBY_HATS"),
                    ("state_fighter_play_se_hook", "fighter_se", "&& origin_live(origin)"),
                    ("state_pokemon_decide_hook", "pokemon_decide", "if origin_live(origin)"),
                    ("state_get_param_int_hook", "death_params", "if origin_live(origin) { return value; }"),
                ] {
                    let anchor = format!("fn {function}(");
                    let start = text.find(&anchor).expect("required stock hook");
                    let body = text[start..].split("\n}").next().unwrap();
                    assert!(body.contains("scene::receipt()") && body.contains(check), "{function} lost its live authority");
                    found.push((file.clone(), text[..start].lines().count() + 1, function.to_owned(), class));
                }
            }
            for (index, line) in text.lines().enumerate() {
                if !line.contains("is_training(") && !line.contains("is_training_mode(") {
                    continue;
                }
                let site = class(&file, line).unwrap_or_else(|| {
                    panic!("unclassified {file}:{}: {line}", index + 1)
                });
                found.push((
                    file.clone(),
                    index + 1,
                    line.trim().to_string(),
                    site,
                ));
            }
        }
        found
    }

    fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap_or_else(|err| panic!("{}: {err}", dir.display()))
        {
            let path = entry.unwrap_or_else(|err| panic!("{err}")).path();
            if path.is_dir() {
                rust_files(&path, out);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                out.push(path);
            }
        }
    }

    fn class(file: &str, line: &str) -> Option<&'static str> {
        let text = line.trim();
        if text.starts_with("//") || text.starts_with('*') {
            return Some("comment");
        }
        if line.contains("game::is_training_mode(")
            || (file.ends_with("game.rs") && text.contains("fn is_training_mode("))
        {
            return Some("native_predicate");
        }
        if text.contains("fn is_training(") || text.contains("is_training(facts())") {
            return Some("definition");
        }
        if text.contains("fn is_training_mode(") || text == "scene::is_training()" {
            return Some("forwarder");
        }
        if file.ends_with("egg_zone.rs") && text.contains("!scene::is_training()") {
            return Some("egg_zone");
        }
        if file.ends_with("character_items.rs") {
            return Some("character_items");
        }
        if file.ends_with("kirby_hats.rs") {
            return Some("kirby_hats");
        }
        if text.contains("param_override") {
            return Some("death_params");
        }
        if text.contains("switch_effect_hidden") {
            return Some("pokemon_switch");
        }
        if text.contains("effect_hidden") {
            return Some("effect");
        }
        if text.contains("quake_suppressed") {
            return Some("quake");
        }
        if text.contains("fighter_sound_silenced") {
            return Some("fighter_se");
        }
        if text.contains("sound_silenced") {
            return Some("sound");
        }
        if text.contains("score_aura_hidden") {
            return Some("score_aura");
        }
        if text.contains("MAC_KO") {
            return Some("mac_meter");
        }
        if text.contains("wii_buffing") {
            return Some("wiifit");
        }
        if text.contains("WING_BACKGROUND") {
            return Some("wing");
        }
        if text.contains("summon") {
            return Some("joker");
        }
        if text.contains("!LOADING.load") && text.contains("!scene::is_training()") {
            return Some("pokemon_decide");
        }
        if text.contains("scene::is_training() &&") {
            return Some("kirby_copy");
        }
        if text.contains("ENABLE.load") && text.contains("TEMPORARY.load") {
            return Some("forced_off");
        }
        if text.contains("model::scene::is_training") {
            return Some("save_state_frame");
        }
        if text.contains("owns_close_input") {
            return Some("close_input");
        }
        if text.contains("rule_byte") {
            return Some("hazards");
        }
        if text.contains("controller != 0") {
            return Some("p1_chords");
        }
        if text.contains("slot == 1") {
            return Some("operator_input");
        }
        if text.contains("input_delay::applies") {
            return Some("input_delay");
        }
        if text.contains("x8_write") || (file.ends_with("features/lra_reset.rs") && text.starts_with("native_training: scene::is_training()")) {
            return Some("lra_reset");
        }
        if text.contains("is_fighter") {
            return Some("developer_float");
        }
        if text.contains("developer_reload::qualifies") {
            return Some("developer_reload");
        }
        if text.contains("info_training") || text.contains("INFO_TRAINING") {
            return Some(if file.contains("hitbox") {
                "hitbox_draw"
            } else {
                "hud_draw"
            });
        }
        None
    }

    /// Operator 2026-11-15: a Quickplay match may interrupt the name keyboard. Its start is the same clock decision as a
    /// local-wireless match's (`suspend_waiting`, which closes the inline keyboard and applies nothing:
    /// `named_macros::suspend_waiting`), and the return is the same room, so the draft is parked as in local wireless.
    fn a_quickplay_match_suspends_naming_as_a_local_match_does() {
        use crate::engine::mii::backend::Layout;
        let scene = |melee, mode| Scene { initialized: true, melee, mode };
        let rooms = [
            ("local wireless", scene(0x0d, 0x0201_0000), scene(0x01, 0x0201_0000)),
            ("quickplay route 1", WAITING, BATTLE),
            ("quickplay route 2", scene(0x0d, 0x0701_0400), scene(0x10, 0x0701_0400)),
        ];
        for (name, room, battle) in rooms {
            let (_, start) = step(ready(room), Some(battle), true);
            let expected = Step { scene_changed: true, suspend_waiting: true, active: false, active_changed: true };
            assert_eq!(start, expected, "{name}: the match start");
            let continuation = |s: Scene| Layout::continuation(s.initialized, s.melee, s.mode);
            assert!(continuation(room).is_some() && continuation(room) == continuation(battle), "{name}: same room after the match");
        }
    }

    /// Operator 2026-11-15: no name keyboard is refused in an online room (it replaced `combo-name-online-default`).
    fn no_name_keyboard_reads_the_online_mode() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        rust_files(&root, &mut files);
        for path in files.iter().filter(|path| !path.ends_with("lobby_flag_tests.rs")) {
            let text = std::fs::read_to_string(path).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
            for needle in ["combo_name_keyboard", "keyboard_blocked", "fn keyboard_closed", "fn name_keyboard_opens"] {
                assert!(!text.contains(needle), "{} gates a name keyboard on the room: {needle}", path.display());
            }
        }
    }

    /// rc.9: this module's cases in one table. Each case runs on its own thread, as the test harness ran it.
    #[test]
    fn case_table() {
        crate::test_table::run(&[
            ("off_keeps_practice_until_the_partner_is_back_whichever_thread_saw_the_off_first", off_keeps_practice_until_the_partner_is_back_whichever_thread_saw_the_off_first as fn()),
            ("off_with_nothing_owed_ends_practice_at_once", off_with_nothing_owed_ends_practice_at_once as fn()),
            ("leaving_the_room_ends_a_release", leaving_the_room_ends_a_release as fn()),
            ("a_room_whose_layout_is_not_ready_is_not_practice_without_a_release", a_room_whose_layout_is_not_ready_is_not_practice_without_a_release as fn()),
            ("release_holds_the_room_until_restored", release_holds_the_room_until_restored as fn()),
            ("release_remains_requested_while_the_partner_is_held", release_remains_requested_while_the_partner_is_held as fn()),
            ("a_quickplay_match_suspends_naming_as_a_local_match_does", a_quickplay_match_suspends_naming_as_a_local_match_does as fn()),
            ("no_name_keyboard_reads_the_online_mode", no_name_keyboard_reads_the_online_mode as fn()),
            ("training_behaviour_follows_the_live_scene_at_every_station", training_behaviour_follows_the_live_scene_at_every_station as fn()),
            ("slot_one_still_tears_the_waiting_room_down", slot_one_still_tears_the_waiting_room_down as fn()),
            ("a_battle_at_station_1_keeps_the_games_death_parameters", a_battle_at_station_1_keeps_the_games_death_parameters as fn()),
            ("a_battle_with_no_clock_tick_is_not_training", a_battle_with_no_clock_tick_is_not_training as fn()),
            ("a_waiting_room_after_a_station_1_battle_practices_again", a_waiting_room_after_a_station_1_battle_practices_again as fn()),
            ("every_is_training_answer_is_vanilla_outside_training", every_is_training_answer_is_vanilla_outside_training as fn()),
        ]);
    }
}
