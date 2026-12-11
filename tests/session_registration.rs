//! Source wiring paired with the production runtime probes in parry_start_fresh_set, playback_immediate
//! and state01_machine::session_replay_{ko,observers}. This suite covers the static dispatcher and
//! the native word algorithm without needing a Switch callback.

use crate::callgraph::{lex, Func, Graph, Tok};
use crate::model::scene::session::Activity;
use std::cell::Cell;
use std::path::Path;

#[path = "../src/runtime/features/native_loan.rs"]
mod native_loan;
use native_loan::Word;

fn fun<'a>(graph: &'a Graph, key: &str) -> &'a Func {
    let (path, key) = key.split_once('#').map_or((None, key), |(path, key)| (Some(path), key));
    let indexes: Vec<_> = graph.find(key).into_iter().filter(|&at| {
        let function = &graph.funcs[at];
        !function.has_receiver && path.is_none_or(|path| function.file == path)
    }).collect();
    assert_eq!(indexes.len(), 1, "{key} must identify one production function");
    &graph.funcs[indexes[0]]
}

fn find(tokens: &[Tok], expression: &str) -> Option<usize> {
    let wanted = lex(expression);
    tokens.windows(wanted.len()).position(|window| window == wanted)
}

fn ordered(source: &Func, expressions: &[&str]) {
    let mut from = 0;
    for &expression in expressions {
        let offset = find(&source.body[from..], expression)
            .unwrap_or_else(|| panic!("{} lost {expression} in its admission or revocation path", source.key()));
        from += offset + lex(expression).len();
    }
}

// Keep this in the same source-fragment harness as the native roster requests.
#[test]
fn native_taunt_publications_do_not_cross_practice_lifetimes() {
    fn top_level<'a>(source: &'a str, header: &str) -> &'a str {
        let start = source.find(header).expect(header);
        let end = source[start..].find("
}").expect("unindented item close") + 2;
        &source[start..start + end]
    }

    fn model(source: &str) -> &str {
        source.split("
#[cfg(test)]").next().unwrap()
    }

    let cpu = include_str!("../src/runtime/features/cpu.rs");
    let entries = cpu.lines().find(|line| line.starts_with("static TAUNTS:")).unwrap();
    let publish = top_level(cpu, "unsafe fn taunt_frame(");
    let publisher = top_level(cpu, "fn taunt_publisher(");
    let decision = top_level(cpu, "fn taunt_denied(");
    let cpu = format!("{}
{publisher}
{decision}
{publish}", entries);
    let receipt = top_level(include_str!("../src/runtime/scene.rs"), "pub(crate) fn receipt(");
    let fixture = include_str!("support/session_taunt_runtime.rs")
        .replace("// TAUNT_POLICY", model(include_str!("../src/model/taunts.rs")))
        .replace("// PRACTICE_SESSION", model(include_str!("../src/model/practice_session.rs")))
        .replace("// RUNTIME_RECEIPT", receipt)
        .replace("// CPU_SNIPPETS", &cpu);
    super::roster_request_handoff::run_fixture("session-taunt-runtime", &fixture);
}

#[test]
fn native_panel_stop_returns_only_to_its_issuing_actor() {
    fn top_level<'a>(source: &'a str, header: &str) -> &'a str {
        let start = source.find(header).expect(header);
        let end = source[start..].find("\n}").expect("unindented item close") + 2;
        &source[start..start + end]
    }

    let source = include_str!("../src/runtime/macros/named_macros.rs");
    let snippets = [
        "#[derive(Clone, Copy, PartialEq, Eq)]\nstruct PanelStop",
        "unsafe fn panel_actor_live(", "unsafe fn panel_stop_live(", "unsafe fn acquire_panel_stop(", "unsafe fn return_panel_stop(",
    ].map(|header| top_level(source, header)).join("\n");
    let model = include_str!("../src/model/practice_session.rs").split("\n#[cfg(test)]").next().unwrap();
    let fixture = include_str!("support/session_panel_stop_runtime.rs")
        .replace("// PRACTICE_SESSION", model)
        .replace("// PANEL_SNIPPETS", &snippets);
    super::roster_request_handoff::run_fixture("session-panel-stop-runtime", &fixture);
}

#[test]
fn native_scrub_pose_fanout_stops_after_a_native_reentry() {
    fn top_level<'a>(source: &'a str, header: &str) -> &'a str {
        let start = source.find(header).expect(header);
        let end = source[start..].find("\n}").expect("unindented item close") + 2;
        &source[start..start + end]
    }

    let placement = include_str!("../src/runtime/features/placement.rs");
    let excerpts = [
        "unsafe fn ground_for(", "unsafe fn stand_for(", "unsafe fn lift_for(",
        "unsafe fn fall_for(", "pub(super) unsafe fn restore_posed(", "pub(super) unsafe fn restore_for(",
    ].map(|header| top_level(placement, header)).join("\n");
    let scrub = include_str!("../src/runtime/features/scrub_hold.rs");
    let actor = [
        "#[derive(Clone, Copy)]\nstruct Actor", "impl Actor {",
        "fn retiring_in_place(", "unsafe fn restore_hold(",
    ].map(|header| top_level(scrub, header)).join("\n");
    let fixture = include_str!("support/session_scrub_runtime.rs")
        .replace("// ACTOR", &actor)
        .replace("// PLACEMENT", &excerpts);
    super::roster_request_handoff::run_fixture("session-scrub-runtime", &fixture);
}

#[test]
fn every_registered_participant_retires_inside_the_native_departure_barrier() {
    use Activity::*;
    let graph = Graph::scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src/runtime"), &[]);
    let owners: &[(Activity, &str, &[&str])] = &[
        (Recording, "Recording", &["recorder::end_practice()"]),
        (Editors, "Editors", &["scrub_hold::end_practice(owner)", "target_trace::session_clear()", "record_place::session_clear()", "named_macros::end_practice(owner)"]),
        (Drills, "Drills", &["input_display::end_practice()"]),
        (Cpu, "Cpu", &["cpu::end_practice(owner)"]),
        (States, "States", &["states::end_practice(owner)"]),
        (Games, "Games", &["practice::end_practice()", "egg_zone::reset()", "hitbox::end_eggs()",
            "mashout::end_practice()", "parry::stopped()", "tech::end_practice()", "edge_juggle::end_practice(owner)"]),
        (GameSpeed, "GameSpeed", &["game_speed::practice_changed(owner)", "cpu_level::end_practice()"]),
        (Input, "Input", &["chords::end_practice()", "input_delay::end_practice()", "lra_reset::end_practice()"]),
        (Requests, "Requests", &["roster_requests::clear_clip()", "character_items::scene_changed()",
            "lobby::training::practice::forget()", "facts::forget_frame_facts()", "worker::push_reset()"]),
        (Pilot, "Pilot", &["p1::end_practice(owner)"]),
        (StageLoad, "StageLoad", &["stage_hazards::observe_mode(None)"]),
        (MatchReplayAndVault, "MatchReplayAndVault", &[]),
    ];
    let registered: Vec<_> = owners.iter().map(|row| row.0).collect();
    assert_eq!(Activity::ALL.as_slice(), registered.as_slice());
    ordered(fun(&graph, "scene::poll"), &["PRACTICE.observe()", "PRACTICE.sample", "depart(end)"]);
    ordered(fun(&graph, "scene::player_destroyed"), &["PRACTICE.player_destroyed()", "depart(end)"]);
    ordered(fun(&graph, "scene::depart"), &["session::end(end.owner)", "PRACTICE.finish(end)"]);

    let dispatch = fun(&graph, "session::end");
    ordered(dispatch, &["btt_camera::end_practice(owner)", "for activity in Activity::ALL { match activity {"]);
    for (index, &(_, name, revocations)) in owners.iter().enumerate() {
        let arm = format!("Activity::{name} =>");
        let first = find(&dispatch.body, &arm).unwrap_or_else(|| panic!("unhandled activity {name}")) + lex(&arm).len();
        let next = find(&dispatch.body[first..], "Activity::").map_or(dispatch.body.len(), |offset| first + offset);
        for expression in revocations {
            assert!(find(&dispatch.body[first..next], expression).is_some(), "{name} lost {expression}");
        }
        if index == owners.len() - 1 {
            assert_eq!(lex("{}"), dispatch.body[first..first + 2], "native replay observers have no practice cleanup");
        }
    }

    for (name, expressions) in [
        ("recorder::end_practice", &["clear_playback(crate::model::input_delay::Clear::Session)", "SWALLOW.store(0"][..]),
        ("target_trace::session_clear", &["STATUS.fetch_update", "btt::retire_course_requests()"][..]),
        ("record_place::session_clear", &["WATCHING.store(false", "ACTIVE.store(false", "rr_host::abort_warp()", "CLEAR.store(true"][..]),
        ("named_macros::end_practice", &["END_DUE.store(true", "SESSION_GENERATION.fetch_add"][..]),
        ("input_display::end_practice", &["DEPARTED.store(true", "GRADER_LIVE.store(false", "skip_frame(true)"][..]),
        ("cpu::end_practice", &["release_shield_multiplier()", "DEPARTED.store(true", "hide_cpu::end_practice(owner)"][..]),
        ("hide_cpu::end_practice", &["tags::end(owner)", "restore()", "HIDDEN.clear()", "PANELS.clear_for(owner)"][..]),
        ("states::end_practice", &["SAVE_REQUEST.clear()", "LOAD_REQUEST.clear()", "quick_reset::clear()", "preview::clear()", "setups::retire_session()"][..]),
        ("features/practice.rs#practice::end_practice", &["ACTIVE.fetch_update", "word & !(GAME_MASK | STARTING)", "btt::retire_scene()"][..]),
        ("egg_zone::reset", &["EPOCH.fetch_add", "BACK.store(0"][..]),
        ("hitbox::end_eggs", &["EGG_START.store(false", "EGG_GENERATION.fetch_add"][..]),
        ("mashout::end_practice", &["revoke()", "START.clear()", "worker::Event::Cancel(ended)"][..]),
        ("parry::stopped", &["rr_host::set_parry(false)"][..]),
        ("tech::end_practice", &["START.clear()", "EDITOR_PENDING.clear()", "RUNNING.store(false", "release_camera_requests()"][..]),
        ("edge_juggle::end_practice", &["stopped(origin)", "START.clear_for(origin)", "RESTART.clear_for(origin)", "practice_cpu::end_practice()"][..]),
        ("game_speed::practice_changed", &["release_training(base, origin)", "session_clear()"][..]),
        ("game_speed::release_training", &["scene::is_native_training()", "mode_object(base)",
            "loan.restore(at", "TRAINING_SLOTS.iter().any(Word::held)", "release_slots(&TRAINING_SLOTS, table)"][..]),
        ("game_speed::release_menu", &["MENU_SPEED.held()", "scene::is_native_training()", "pause_menu(base)", "MENU_SPEED.restore(at"][..]),
        ("game_speed::release_slots", &["if table == 0 { 0 }", "loan.restore(at", ".write_volatile(original as u16)"][..]),
        ("cpu_level::end_practice", &["DRILL_PARTNER_HELD.store(false", "DRILL_APPLIED.store(false"][..]),
        ("chords::end_practice", &["DEPARTED.store(true", "PENDING.store(false"][..]),
        ("input_delay::end_practice", &["DEPARTED.store(true", "INPUT_OWNERS.store(0"][..]),
        ("lra_reset::end_practice", &["RESET_OWED.clear()"][..]),
        ("roster_requests::clear_clip", &["CLIP_REPLY.fetch_update", "word & !(STATE | WITHDRAW | BUSY)"][..]),
        ("facts::forget_frame_facts", &["STAMP_MS.store(0", "SCENE_OWNER.store(0"][..]),
        ("worker::push_reset", &["INPUT.reset()"][..]),
        ("character_items::scene_changed", &["requests::clear_give_item()", "cancel_pending()"][..]),
        ("lobby/training/practice.rs#practice::forget", &["clear_scenario_lease()", "OWNED.lock().retire()"][..]),
        ("p1::end_practice", &["cpu_pilot::end_practice(owner)"][..]),
        ("cpu_pilot::end_practice", &["READ_WANTED.store(0", "clear_output()"][..]),
        ("btt_camera::end_practice", &["RETIRED.store(true", "HOLD.store(false", "OWNERS.clear()", "MODE_ACCESS.return_loan(|| restore_native(owner))"][..]),
        ("btt_camera::restore_native", &["if !USABLE.load", "retiring_camera(owner)", "MODE_LOAN.restore", "CENTRE_ACCESS.return_loan(|| restore_centre(owner))"][..]),
        ("btt_camera::restore_centre", &["CENTRE_OWNER.compare_exchange(owner.serial()", "CENTRE_LOANS.iter().enumerate()", "retiring_camera(owner)", "loan.restore"][..]),
        ("stage_hazards::observe_mode", &["RULE_LOAN.load", "RULE_ACCESS.return_loan(release_rule)"][..]),
        ("stage_hazards::release_rule", &["RULE_LOAN.swap(0", "flag.read_volatile()", "flag.write_volatile(original)"][..]),
    ] {
        ordered(fun(&graph, name), expressions);
    }
}

#[test]
fn save_restore_native_work_keeps_the_pre_original_practice_receipt() {
    let graph = Graph::scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src/runtime"), &[]);
    for (name, expressions) in [
        ("cpu::on_frame", &["let origin = crate::runtime::scene::receipt()", "original(a0", "states::frame(a0, origin)"][..]),
        ("states::frame", &["origin.filter(|&owner| origin_live(owner))", "on_fighter_frame(fighter, origin)"][..]),
        ("states::with_owner", &["STATE.lock()", "!PRACTICE.owns(owner)", "Some(f(state))"][..]),
        ("states::on_fighter_frame", &["!origin_live(origin)", "let out = with_origin(origin", "state.machine.frame(", "apply(origin, &raw"][..]),
        ("states::apply", &["!origin_live(origin)", "origin_live(origin) { natives::change_status_force", "respawn_cleanup(origin", "place(origin", "finish(origin", "run_wait(origin", "capture(origin"][..]),
        ("states::respawn_cleanup", &["n::article_object_id(object)", "n::article_remove_object(accessor, id)", "n::item_active_count(manager)", "n::item_object_id(item)", "!items_live()", "n::item_remove", "!live()", "n::camera_stop_quake"][..]),
        ("states::place", &["!origin_live(origin)", "n::init_pos", "!origin_live(origin)", "n::status_request"][..]),
        ("states::state_kirby_opff_hook", &["let origin = scene::receipt()", "call_original!", "origin.filter(|&owner| origin_live(owner))", "kirby_copy_started(origin, fighter)"][..]),
        ("states::state_pokemon_decide_hook", &["let Some(origin) = scene::receipt()", "with_origin(origin", "origin_live(origin) { ctx.registers[8].set_x"][..]),
        ("state_effects::run_charge", &["for step in plan.iter()", "!super::states::origin_live(origin)", "match step", "state_restore::olimar_respawn(origin"][..]),
        ("state_effects::run_buff", &["!super::states::origin_live(origin)", "silence(origin", "n::cloud_limit_clear(fighter)", "!super::states::origin_live(origin)", "n::cloud_add_limit", "run_charge(origin"][..]),
        ("state_effects::set_damage", &["set_damage_current(accessor, target, &|| super::states::origin_live(origin))"][..]),
        ("state_effects::set_damage_current", &["!live()", "natives::damage", "!live()", "n::heal", "!live()", "n::add_damage"][..]),
        ("states::state_get_param_int_hook", &["scene::receipt()", "natives::get_int(accessor, jostle)", "origin_live(origin)", "natives::set_int(accessor, 1", "natives::set_int(accessor, 0", "origin_live(origin)", "n::effect_remove_common", "origin_live(origin) { return value;", "call_original!"][..]),
        ("states::switch_effect_hidden", &["scene::receipt()", "n::object_kind(accessor)", "hidden && origin_live(origin)"][..]),
        ("states::state_fighter_play_se_hook", &["scene::receipt()", "fighter_sound_silenced", "&& origin_live(origin)", "call_original!"][..]),
        ("states::state_joker_summon_hook", &["let origin = scene::receipt()", "call_original!", "origin.filter", "natives::status_kind", "origin_live(origin)", "hooks::summon_reply"][..]),
        ("state_restore::olimar_respawn", &["!super::states::origin_live(origin)", "n::article_remove_exist", "!super::states::origin_live(origin)", "n::article_generate"][..]),
        ("state_restore::pt_apply", &["!actor.live()", "n::set_situation_kind", "!actor.live()", "natives::change_status_force"][..]),
        ("states::take_named_load", &["NAMED_TAKE.lock()", "PRACTICE.owns(frame_origin)", "origin.session == frame_origin", "origin.live()", "begin_temporary(origin.session, pair)"][..]),
        ("states::begin_temporary", &["with_origin(origin", "state.machine.begin_temporary"][..]),
        ("preview::request", &["origin.live()", "CHECKPOINT.lock()", "origin.live()", "checkpoint.capture", "begin_temporary(origin.session, pair)"][..]),
        ("quick_reset::on_input", &["scene::receipt()", "QUICK.lock()", "PRACTICE.owns(origin)", "!super::origin_live(origin)", "MappedInputs::NEUTRAL", "request_for(origin)"][..]),
        ("setups::service", &["super::origin_live(origin)", "PRACTICE.owns(origin)", "costume_restore::begin(origin", "super::with_origin(origin", "state.machine.bind_setup"][..]),
        ("costume_restore::advance", &["origin_live(pending.origin)", "PENDING.lock()", "PRACTICE.owns(pending.origin)", "origin_live(pending.origin)", "roster::request_saved_costume"][..]),
        ("states::request_roles", &["PRACTICE.owns(origin)", "live.states.buffs.selected", "update_buff_request(origin"][..]),
        ("states::update_buff_request", &["BUFF_REQUEST.post_if_empty(&PRACTICE, origin", "BUFF_REQUEST.update(&PRACTICE, origin"][..]),
        ("states::admit_buff_requests", &[".update(&PRACTICE, origin", "state.machine.begin_buffs"][..]),
        ("recording_host::sync_bound", &["if !origin.live()", "rr_host::bound_sync_target(root)", "states::post_bound(origin, target, pair)"][..]),
        ("states::apply_bound_post", &["with_origin(origin", "BOUND_POST.take", "post.origin.session == origin", "post.origin.live()", "request_bound_copy()", "state.machine.bind_setup"][..]),
        ("states::on_fighter_frame", &["state.captures[slot].begin()", "state.capture_targets[slot] = state.bound_target"][..]),
        ("states::capture", &["PRACTICE.owns(origin)", "s.captures[slot].give", "hand_to_writer(slot, s.capture_targets[slot]"][..]),
        ("states::take_captured", &["for CapturedPair { sequence, slot, target, pair }", "saved = Some((slot, target))", "rr_host::save_captured(target, pair)"][..]),
        ("states::adopt", &["state.machine.cancel_save_states()", "capture.begin()"][..]),
        ("states::adopt_reload", &["with_origin(origin", "capture.begin()", "core::mem::swap(&mut s.machine"][..]),
    ] {
        ordered(fun(&graph, name), expressions);
    }
}

#[test]
fn asynchronous_start_and_game_consumers_check_the_current_practice_receipt() {
    let graph = Graph::scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src/runtime"), &[]);
    for (name, expressions) in [
        ("scene::receipt", &["PRACTICE.current().filter", "eligible() == Some(s.scene())", "PRACTICE.owns(*s)"][..]),
        ("worker::menu_session", &["OPENED_IN.load", "PRACTICE.current().filter(|s| s.serial() == stamp)"][..]),
        ("recorder::on_ai_frame", &["let Some(session) = scene::receipt()", "reaction_pad(session"][..]),
        ("recorder::reaction_pad", &["scene::receipt() != Some(session)", "cpu::controller_role(session, body.accessor)", "cpu::reaction::contribution(session", "scene::receipt() == Some(session)", "write_controller(session, controller, pad)"][..]),
        ("recorder::host_cpu", &["rr_host::cpu_controller(|| recording_host::take_cpu_frame(session))", "write_controller(session, controller, write)"][..]),
        ("recorder::write_controller", &["if scene::receipt() != Some(session) { return; }", "controller.replace(write)"][..]),
        ("recording_host::service", &["let Some(origin) = rr_host::Work::current()", "worker_tick", "if origin.live() { apply(&tick, origin); }"][..]),
        ("export::request", &["crate::runtime::scene::receipt()", "states::request_save(origin)", "states::request_load(origin)"][..]),
        ("states::request_save", &["SAVE_REQUEST.post(&PRACTICE, origin, 1)"][..]),
        ("states::request_load", &["LOAD_REQUEST.post(&PRACTICE, origin, 1)"][..]),
        ("states::take_named_load", &["origin.live()", "begin_temporary(origin.session, pair)"][..]),
        ("states::on_fighter_frame", &["if !crate::model::scene::is_training(scene_facts)", "SAVE_REQUEST.take_if(&PRACTICE, |_| PRACTICE.owns(origin))", "LOAD_REQUEST.take_if(&PRACTICE, |_| PRACTICE.owns(origin))", "state.machine.frame"][..]),
        ("preview::request_home", &["origin.live().then_some(origin.stamp(ask))"][..]),
        ("preview::take_home", &["Work::current()", "origin.stamp(ask) != pending", "ASK.compare_exchange", "!origin.live()", "request(origin, false, false, false)"][..]),
        ("worker::close", &["use super::requests::practice", "practice::post_start(game, practice::How"][..]),
        ("worker::press", &["m.take_stop()", "requests::practice::post_stop()"][..]),
        ("ui/requests.rs#practice::post_start", &["worker::menu_session()", "hitbox::prepare_eggs()", "btt::prepare_start()",
            "PENDING.write(Some((owner, Some((game, how)))))"][..]),
        ("ui/requests.rs#practice::post_stop", &["worker::menu_session()", "PENDING.write(Some((owner, None)))"][..]),
        ("input_delay::note", &["lobby::update()", "if slot == 0 { crate::runtime::ui::requests::practice::service(); }"][..]),
        ("ui/requests.rs#practice::service", &["PENDING.read()", "if scene::receipt() != Some(owner) { return; }",
            "features::practice::start(game, how, owner)", "features::practice::stop(owner)"][..]),
        ("features/practice.rs#practice::start", &["PRACTICE.owns(origin)", "btt::open_placing_entry(", "btt::COURSE.cancel()", "next_activation(word, game)", "btt::start("][..]),
        ("hitbox::prepare_eggs", &["hitbox_choice::latch_eggs()", "target_precision::prepare()"][..]),
        ("btt::prepare_start", &["target_precision::prepare()"][..]),
        ("features/practice.rs#practice::activation", &["Game::from_code", "PRACTICE.current().is_some()"][..]),
        ("game_speed::on_hold", &["scene::receipt()", "TRAINING_WANTED.post(&scene::PRACTICE, origin"][..]),
        ("game_speed::training_apply", &["scene::receipt()", "MODE_PENDING.take_if", "scene::PRACTICE.owns(origin)"][..]),
        ("requests::give_item", &["worker::menu_session()", "GIVE_ITEM.post(&PRACTICE, origin, item)"][..]),
        ("requests::take_give_item", &["GIVE_ITEM.take_for(&PRACTICE, owner)"][..]),
        ("roster_requests::request_clip_kind", &["worker::menu_session()", "post(origin, ticket, generation)"][..]),
        ("roster_requests::service", &["REQUESTS.pop()", "scene::receipt().is_some_and(|s| s.serial() == stamp)",
            "continue", "character_roster::request_recording_kind"][..]),
        ("input_delay::apply", &["if !input_delay::applies(slot as i32, scene::is_training())", "return",
            "retire_queue(&mut adapter)", "adapter.poll_with", "p1::input(slot as i32, out, session)"][..]),
        ("p1::incoming", &["!cpu_pilot::installed()", "let (session, frame) = issuing?", "player_body(session, frame, fighter)?", "Some(PilotOwner { session, frame, fighter, accessor, object })"][..]),
        ("p1::frame", &["let Some(owner) = incoming", "owner.pilot_accessor()", "cpu_pilot::on_frame(owner"][..]),
        ("cpu_pilot::poll_request", &["Posted { origin, request, planned }", "!PRACTICE.owns(origin)", "origin.serial() != binding.scene.key()"][..]),
        ("cpu::on_frame", &["let origin = crate::runtime::scene::receipt()", "p1::incoming(a0, origin.zip(receipt))", "macros::frame_before(a0)", "original(a0",
            "macros::frame_after(a0)", "if origin.is_none() || crate::runtime::scene::receipt() != origin { return result; }",
            "macros::practice_frame_after(a0, origin)", "fighter_frame(a0, receipt, origin)", "p1::frame(pilot)"][..]),
        ("cpu::damage_multiplier_frame", &["SHIELD_ACCESS.enter", "scene::receipt() != Some(origin)", "COMMON_FILL.load",
            "field.read_volatile()", "COMMON_PARAMS.load(Ordering::Acquire) != params", "scene::receipt() != Some(origin)",
            "SHIELD_ORIGINAL.remember", "field.write_volatile(0.0)"][..]),
        ("cpu::fighter_frame", &["role_adapter::current_frame", "if training && current_frame", "input_display::sample_frame(accessor, origin)"][..]),
    ] {
        ordered(fun(&graph, name), expressions);
    }

    for key in ["worker::close", "worker::press", "ui/requests.rs#practice::post_start", "ui/requests.rs#practice::post_stop"] {
        for actuator in ["features::practice::start(", "features::practice::stop(", "ACTIVE.fetch_update("] {
            assert!(find(&fun(&graph, key).body, actuator).is_none(), "{key} must only queue the practice command");
        }
    }
    for key in ["features/practice.rs#practice::start", "features/practice.rs#practice::stop",
        "ui/requests.rs#practice::service", "hitbox::eggs_start", "btt::start"] {
        let body = &fun(&graph, key).body;
        assert!(find(body, "target_precision::prepare()").is_none(), "{key} moved worker-only preparation to P1");
        assert!(find(body, "worker::menu_session()").is_none(), "{key} still depends on the closed menu's mutable state");
    }

    let ai = fun(&graph, "recorder::on_ai_frame");
    ordered(ai, &[
        "let Some(session) = scene::receipt()", "HOT_SWAP_IN_PROGRESS.load", "return;",
        "apply_cpu_frame(session", "reaction_pad(session", "output.finish(",
        "partner_history_verified()", "scene::receipt() == Some(session)", "owns_controller(natives::fighter_entry(body.entry_id))",
    ]);
    ordered(fun(&graph, "recorder::apply_cpu_frame"), &[
        "btt_camera::placement_pad(buttons)", "return;",
        "drill_owns_pad(", "return;",
        "mashout::owns_cpu(body.accessor)", "return;",
        "let cpu_playing = rr_host::playback_roles()[1]",
        "if cpu_playing && settings.mash_interrupt && !published::input_owners().any()",
        "&& !states::is_loading() && !rr_host::taking() && !rr_host::previewing() && !super::parry::on()",
        "cpu::reaction::interrupt(session, key, body.accessor)",
        "&& scene::receipt() == Some(session) { interrupt_playback(session); }",
    ]);
    let interrupt = fun(&graph, "cpu_reaction::interrupt");
    ordered(interrupt, &["reaction_owner(session, key, accessor",
        "trigger_facts(owner)", "cpu.roles.current(owner.frame)",
        "cpu.reaction_interrupt(key, &facts)"]);
    assert!(find(&interrupt.body, "write_controller").is_none());
    assert!(find(&interrupt.body, "interrupt_playback").is_none());

    let early = fun(&graph, "stage_hazards::hazard_rule");
    ordered(fun(&graph, "scene::poll"), &["eligible()", "stage_hazards::poll(scene)", "PRACTICE.sample"]);
    ordered(fun(&graph, "stage_hazards::poll"), &["RULE_LOAN.load", "observe_mode(scene.or_else(scene::stage_eligible))"]);
    ordered(fun(&graph, "scene::stage_eligible"), &["eligible_with", "lobby_active()", "live.menu.lobby_practice"]);
    ordered(early, &["scene::stage_eligible()", "observe_mode(scene)", "rule_byte(published::stage_hazards(), scene.is_some())",
        "RULE_ACCESS.enter(release_rule)", "RULE_LOAN.store", "scene::stage_eligible() != scene", ".write_volatile(byte)"]);
    assert!(find(&early.body, "scene::receipt()").is_none(), "StageLoad is admitted before P1");
}

#[test]
fn recorder_pad_tint_and_kinetic_writes_recheck_the_issuing_receipt() {
    let graph = Graph::scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src/runtime"), &[]);
    for (function, expressions) in [
        ("recorder::on_p1_poll", &["let mut next = before", "recording_host::on_player_poll(session, &mut next, poll)",
            "next != before && scene::receipt() == Some(session)", "*out = next"][..]),
        ("recording_host::on_player_poll", &["on_player_poll_seeded", "apply_start_speed(session,"][..]),
        ("recording_host::take_cpu_frame", &["take_cpu_frame_seeded", "apply_start_speed(session,"][..]),
        ("recording_host::apply_start_speed", &["playback_actor(session, slot)", "read_while_current(&live, || PostureModule::lr", "read_while_current(&live, || StatusModule::situation_kind", "set_normal_speed(actor, module, *FIGHTER_KINETIC_ENERGY_ID_CONTROL",
            "let gravity = KineticModule::get_energy", "!gravity.is_null() && live()",
            "FighterKineticEnergyGravity::set_speed", "set_normal_speed(actor, module, *FIGHTER_KINETIC_ENERGY_ID_MOTION"][..]),
        ("recording_host::set_normal_speed", &["KineticModule::get_energy", "!energy.is_null() && actor.live()",
            "KineticEnergyNormal::set_speed"][..]),
        ("recorder::tint_player", &["natives::module_accessor(0) == Some(accessor)", "tint(session, accessor, rgb)"][..]),
        ("recorder::tint", &["MODEL_COLOR_BLEND.load", "scene::receipt() == Some(session)", "natives::set_color_rgb"][..]),
    ] {
        ordered(fun(&graph, function), expressions);
    }
}

#[test]
fn idle_pikmin_passthrough_needs_a_live_native_training_session() {
    let graph = Graph::scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src/runtime"), &[]);
    ordered(fun(&graph, "state_restore::state_pikmin_autonomy_hook"), &[
        "scene::receipt().filter", "Scene::Training", "natives::status_kind",
        "scene::receipt() == Some(origin)", "return 0", "call_original!",
    ]);
}

#[test]
fn interrupted_numbered_save_preserves_the_previous_pair_for_the_writer() {
    use crate::model::state::machine::{PairCapture, Role};
    let mut capture = PairCapture::new();
    for first in [Role::Player, Role::Cpu] {
        let mut committed = [11, 12];
        capture.begin();
        let old = capture.serial();
        assert!(capture.give(old, first, 99).is_none());
        capture.begin();
        assert!(capture.give(old, Role::Cpu, 100).is_none());
        assert_eq!(committed, [11, 12]);
        let next = capture.serial();
        assert!(capture.give(next, Role::Cpu, 22).is_none());
        if let Some(pair) = capture.give(next, Role::Player, 21) { committed = pair; }
        assert_eq!(committed, [21, 22]);
    }
    let graph = Graph::scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src/runtime"), &[]);
    ordered(fun(&graph, "states::capture"), &["PRACTICE.owns(origin)", "s.captures[slot].give",
        "hand_to_writer(slot, s.capture_targets[slot], &pair)", "s.machine.capture(role, slot, record)"]);
}

#[test]
fn eggs_and_targets_keep_the_callback_origin_through_native_effects() {
    let graph = Graph::scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src/runtime"), &[]);
    ordered(fun(&graph, "cpu::on_frame"), &["let origin =", "original(a0", "btt::frame(a0, origin)", "hitbox::frame(a0, origin, &mut kept_cursor)"]);
    ordered(fun(&graph, "hitbox::eggs_cpu"), &["scene::receipt() != Some(origin)", "*kept_cursor = eggs::keeps_cursor", "state_natives::set_pos",
        "scene::receipt() != Some(origin)", "clear_speed_all", "scene::receipt() != Some(origin)", "state_natives::heal",
        "scene::receipt() != Some(origin)", "state_natives::status_request"]);
    for name in ["hitbox::eggs_pass", "btt::frame"] {
        ordered(fun(&graph, name), &["then(scene::facts)", "scene::receipt() != Some(origin)", "set_hit_stop_frame"]);
    }
}

#[test]
fn native_word_restores_the_original_after_a_series_of_changes_and_can_reborrow() {
    let loan = Word::new();
    let native = Cell::new(7);
    let at = 0x1000;
    for value in [2, 3, 4] {
        loan.remember(at, native.replace(value), value);
        assert!(loan.held());
    }
    assert!(loan.restore(at, || native.get(), |original| native.set(original)));
    assert_eq!(native.get(), 7);
    assert!(!loan.held());
    assert!(!loan.restore(at, || panic!("released owner read"), |_| panic!("released owner wrote")));

    native.set(11);
    loan.remember(at, native.replace(0), 0);
    assert!(loan.restore(at, || native.get(), |original| native.set(original)));
    assert_eq!(native.get(), 11);
    loan.remember(at, 11, 11);
    assert!(!loan.held(), "an unchanged value creates no loan");

    native.set(0);
    loan.remember(at, native.replace(2), 2);
    assert!(loan.restore(at, || native.get(), |original| native.set(original)));
    assert_eq!(native.get(), 0, "zero is still an original value");
    loan.remember(at, native.replace(2), 2);
    loan.remember(at, native.replace(0), 0);
    assert!(!loan.restore(at, || panic!("already original"), |_| panic!("already original")));
    assert!(!loan.held());
}

#[test]
fn native_word_does_not_read_replaced_owners_or_overwrite_a_new_native_value() {
    let loan = Word::new();
    let prior = Cell::new(1);
    let replacement = Cell::new(8);
    loan.remember(0x1000, prior.replace(9), 9);
    assert!(!loan.restore(0x2000, || panic!("read a replacement"), |_| panic!("wrote a replacement")));
    assert_eq!(replacement.get(), 8);
    assert!(!loan.held());

    loan.remember(0x2000, replacement.replace(5), 5);
    replacement.set(6);
    assert!(!loan.restore(0x2000, || replacement.get(), |_| panic!("overwrote the native edit")));
    assert_eq!(replacement.get(), 6);

    loan.remember(0x2000, replacement.replace(5), 5);
    replacement.set(10);
    loan.remember(0x2000, replacement.replace(5), 5);
    assert!(loan.restore(0x2000, || replacement.get(), |original| replacement.set(original)));
    assert_eq!(replacement.get(), 10, "a new native writer resets the baseline, even at the same address");
}

#[test]
fn queued_p1_init_keeps_original_global_loan_and_revokes_scene_object_returns() {
    use crate::model::scene::{Scene, session::PracticeClock};
    for destroyed in [false, true] {
        for next_scene in [Some(Scene::Lobby), None] {
            let clock = PracticeClock::new();
            let loan = Word::new();
            let scalar = Cell::new(7);
            let address = scalar.as_ptr() as usize;
            clock.sample(clock.observe(), Some(Scene::Training), true, true);
            let a = clock.current().unwrap();
            loan.remember(address, scalar.replace(2), 2);
            let reset = clock.reset_dispatch(a).unwrap();
            let end = if destroyed { clock.player_destroyed() } else {
                clock.sample(clock.observe(), None, false, false)
            }.unwrap();
            assert!(clock.retiring_before_replacement(a));
            assert_eq!(clock.retiring_without_destruction(a), !destroyed);
            clock.sample(clock.observe(), next_scene, next_scene.is_some(), true);
            assert!(clock.current().is_none());
            assert!(clock.retiring(a), "the synchronous end still owns its global scalar");
            assert!(!clock.retiring_before_replacement(a));
            assert!(!clock.retiring_without_destruction(a));
            assert!(loan.restore(address, || scalar.get(), |stock| scalar.set(stock)));
            assert_eq!(scalar.get(), 7);
            clock.sample(clock.observe(), None, false, false);
            assert!(clock.retiring(a));
            assert!(!clock.retiring_before_replacement(a), "canceling the pending admission cannot revive an old object");
            clock.finish(end);
            drop(reset);
            assert!(clock.current().is_none());
            assert!(!clock.closed_without_destruction(a));
        }
    }
}

#[test]
fn native_loan_departure_between_remember_and_store_is_returned_by_the_writer() {
    let access = native_loan::BorrowAccess::new();
    let loan = Word::new();
    let native = std::cell::Cell::new(7);
    let restore = || { loan.restore(16, || native.get(), |old| native.set(old)); };
    let held = access.enter(restore).unwrap();
    loan.remember(16, native.get(), 2);
    access.return_loan(restore);
    assert!(access.enter(restore).is_none());
    native.set(2);
    drop(held);
    assert_eq!(native.get(), 7);
    let next = access.enter(restore).unwrap();
    loan.remember(16, native.replace(4), 4);
    drop(next);
    access.return_loan(restore);
    assert_eq!(native.get(), 7);
}

#[test]
fn taunt_denials_require_live_practice_and_departure_retires_the_mask() {
    let graph = Graph::scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src/runtime"), &[]);
    let denied = fun(&graph, "cpu::taunt_denied");
    ordered(fun(&graph, "cpu::cpu_transition_term_hook"), &["taunt_publisher(accessor, term)", "call_original!", "taunt_denied(accessor, term, origin, slot)"]);
    ordered(fun(&graph, "cpu::taunt_publisher"), &["crate::runtime::scene::receipt()", "TAUNTS.iter()", "body.origin == origin.serial()", "body.accessor == accessor"]);
    ordered(denied, &["TAUNTS[slot].read()", "body.origin == origin.serial()", "body.accessor == accessor", "crate::runtime::scene::receipt() == Some(origin)"]);
    ordered(fun(&graph, "cpu::end_practice"), &["clear_taunts(owner)"]);
}


#[test]
fn training_speed_rechecks_objects_after_native_ui_calls() {
    let graph = Graph::scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src/runtime"), &[]);
    ordered(fun(&graph, "game_speed::training_tick"), &["let menu_live", "scene::receipt() == Some(origin)",
        "pause_menu(base) == Some(menu)", "if !menu_live()", "field::write_unchecked::<u32>(menu, rules::GLYPH_STYLE, glyph)",
        "if menu_live() { text(", "scene::can_return_to(origin)", "pause_menu(base) == Some(menu)", "Some(lent)",
        "field::write_unchecked::<u32>(menu, rules::GLYPH_STYLE, kept)"]);
    ordered(fun(&graph, "game_speed::hud_icon"), &["scene::receipt() != Some(origin)", "native::HUD_CHAIN",
        "current_hud() != Some(hud)", "play(menu + icon.anim", "current_hud() != Some(hud)",
        "field::write_unchecked::<u8>(hud, hud::SHOWN"]);
}

#[test]
fn character_resource_requests_check_the_producer_receipt_at_ordinary_exact_and_capacity_submission() {
    fn in_order(source: &str, begin: &str, expected: &[&str]) {
        let (_, body) = source.split_once(begin).unwrap();
        let (mut tail, _) = body.split_once("\n}").unwrap();
        for expression in expected {
            tail = tail.split_once(expression).unwrap_or_else(|| panic!("{begin} lost {expression}")).1;
        }
    }
    let sources = include_str!("../src/runtime/roster/character_sources.rs");
    in_order(sources, "fn adopt(&mut self, origin: Session)", &["scene::PRACTICE.owns(origin)", "self.intent_owner != Some(origin)",
        "self.wants.fill(None)", "self.preload_failed = 0", "self.failed = 0", "self.creation_hold = None", "capacity.attempted = None"]);
    in_order(sources, "unsafe fn prepare_with(", &["scene::receipt() != Some(origin)", "state.adopt(origin)",
        "state.wants[channel] = Some(wanted)", "scene::PRACTICE.owns(origin)", "state.book.acquire"]);
    in_order(sources, "unsafe fn service_load(", &["wanted.origin != origin", "scene::receipt() != Some(origin)",
        "scene::PRACTICE.owns(origin)", "state.book.begin_install", "mii_managed_helper::install(origin, load.source())",
        "native_source::install(origin, entry, wanted.kind)", "if !submitted", "state.book.fail(load)", "finish_install"]);
    in_order(include_str!("../src/runtime/roster/native_source.rs"), "unsafe fn install_with(", &[
        "scene::receipt() != Some(origin)", "Descriptor::copy_from", "scene::receipt() != Some(origin)", "native_fighter_install::install("]);
    in_order(include_str!("../src/runtime/mii/mii_managed_helper.rs"), "unsafe fn install(", &[
        "t.source == source && current(t)", "scene::receipt() != Some(origin)", "native_fighter_install::install("]);
    in_order(include_str!("../src/runtime/mii/mii_managed_helper.rs"), "unsafe fn prequeue(", &[
        "scene::receipt() != Some(track.origin)", "native::publication(", "final_registry_for(", "scene::receipt() == Some(t.origin)", "publication.write()"]);
    let portrait = include_str!("../src/runtime/mii/mii_hud_portrait.rs");
    in_order(portrait, "unsafe fn ensure_pipeline(", &["owned(origin)?", "state.bootstrap = Some(Bootstrap { origin", "scene::receipt() != Some(origin)", "store(source, 0x2d1"]);
    in_order(portrait, "unsafe fn try_issue(", &["owned(job.origin)?", "s.own.issue", "if !issue(job.origin,", "s.own.abandon_in_flight()", "current.stage = Stage::Issued", "arm(job.origin,"]);
    in_order(portrait, "unsafe fn issue(", &["scene::receipt() != Some(origin)", "store(source, 0x2e4", "store(source, 0x2e0", "store(source, 0xe8"]);
    in_order(portrait, "unsafe fn move_body_offstage(", &["PostureModule::pos(body)", "scene::receipt() == Some(origin)", "PostureModule::set_pos("]);
    in_order(portrait, "unsafe fn rebind_slot(", &["owned(origin)?", "rebind(slots, slot", "owned(origin)?", "read::<u32>(slot_ptr"]);
    let capacity = include_str!("../src/runtime/roster/native_source_capacity.rs");
    in_order(capacity, "unsafe fn create_at(", &["compare_exchange(0", "scene::receipt() != Some(origin)", "summon(slot)"]);
    in_order(capacity, "unsafe fn create_reusing(", &["claim_state(index)", "scene::receipt() == Some(origin)", "summon(slot)"]);
    in_order(capacity, "unsafe fn retire_at(", &["entry_at(slot) != entry", "scene::receipt() != Some(origin)", "unload(entry, 1)"]);
    in_order(sources, "unsafe fn f9_cutover(", &["clear_hat_in(origin, body)", "scene::receipt() != Some(origin)",
        "kirby_copy_setup", "item_manager()", "scene::receipt() == Some(origin)", "item_remove"]);
}

#[test]
fn camera_mode_and_centre_keep_their_issuing_manager_across_native_reentry() {
    let graph = Graph::scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src/runtime"), &[]);
    ordered(fun(&graph, "btt_camera::frame"), &["MODE_ACCESS.enter", "scene::receipt() != Some(owner)",
        "if !current_camera(owner, manager)", "natives::change_active_camera(manager, to)", "current_camera(owner, manager)",
        "retiring_camera(owner) != manager", "MODE_LOAN.remember", "if !current_camera(owner, manager)"]);
    ordered(fun(&graph, "btt_camera::write_centre"), &["CENTRE_ACCESS.enter", "if !current_camera(owner, camera)",
        "field.read_volatile()", "loan.remember", "if current_camera(owner, camera)", "field.write_volatile(value)"]);
    ordered(fun(&graph, "cpu::cpu_camera_setup_hook"), &["let origin = crate::runtime::scene::receipt()",
        "btt_camera::manager()", "call_original!", "scene::receipt() != Some(owner)", "btt_camera::manager()", "values.read()",
        "write_camera_centre(owner, manager, centre)"]);
}

#[test]
fn an_interrupted_wing_returns_only_flags_raised_on_its_own_body() {
    let graph = Graph::scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src/runtime"), &[]);
    ordered(fun(&graph, "states::end_practice"), &["wing::end(owner)", "for cell in &BUFF_ACC", "for cell in &UNWIND"]);
    ordered(fun(&graph, "wing::update"), &["wing.access.enter(", "!same_actor(owner, raw.object_id, raw.accessor, false)",
        "!natives::is_flag(raw.accessor, flag)", "same_actor(owner, raw.object_id, raw.accessor, false)",
        "wing.raised.fetch_or", "natives::set_flag(raw.accessor, true, flag)", "if release { wing.return_raised_wing_flags(owner)"]);
    ordered(fun(&graph, "wing::same_actor"), &["permission(owner, returning)", "n::object_is_active(object)",
        "n::object_accessor(object) == accessor", "natives::battle_object_id(accessor) == object",
        "natives::fighter_kind(accessor)", "permission(owner, returning)"]);
    ordered(fun(&graph, "wing::end"), &["wing.access.return_loan", "wing.return_raised_wing_flags(owner)"]);
}

#[test]
fn buff_native_reads_cannot_carry_an_old_body_to_the_next_actuator() {
    let graph = Graph::scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src/runtime"), &[]);
    let buff = fun(&graph, "state_effects::run_buff");
    ordered(buff, &["let duration = n::get_param_int", "if !super::states::origin_live(origin)",
        "n::min_min_dragon_on(accessor, duration)"]);
    ordered(buff, &["natives::set_int(accessor, count, remain)", "if !super::states::origin_live(origin)",
        "let old = natives::get_int(accessor, handle)", "natives::set_int(accessor, 0, handle)",
        "if !super::states::origin_live(origin)", "let shown = n::get_param_int", "if !super::states::origin_live(origin)",
        "natives::set_int(accessor, shown, frame)"]);
}

#[test]
fn held_item_native_effects_keep_the_issuing_practice_after_native_calls() {
    let graph = Graph::scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src/runtime"), &[]);
    for (name, expressions) in [
        ("character_items::grant", &["ItemModule::is_have_item(body, 0) && current_player(origin, body)", "ItemModule::remove_item",
            "if current_player(origin, body)", "ItemModule::have_item", "&& current_player(origin, body)", "ItemModule::set_have_item_action"][..]),
        ("character_items::restore_timers", &["held(body) == Some((id, item))", "if !current()", "WorkModule::set_int(item, lifetime", "if !current()", "WorkModule::set_int(item, fuse"][..]),
        ("character_items::requeue", &["PENDING.lock()", "PRACTICE.owns(request.origin)", "*pending = Some(request)"][..]),
    ] { ordered(fun(&graph, name), expressions); }
}

#[test]
fn cpu_native_writes_revalidate_the_pre_original_frame_and_practice() {
    let graph = Graph::scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src/runtime"), &[]);
    ordered(fun(&graph, "cpu::on_frame"), &["let origin =", "original(a0", "let mut kept_cursor = None",
        "hitbox::frame(a0, origin, &mut kept_cursor)", "(kept_cursor, receipt, origin)", "write_kept_cursor(FrameOwner { session, frame, accessor }"]);
    ordered(fun(&graph, "hitbox::eggs_cpu"), &["scene::receipt() != Some(origin)", "*kept_cursor = eggs::keeps_cursor"]);
    ordered(fun(&graph, "hide_cpu::write_kept_cursor"), &["tags::set(owner, 0, flag, true)"]);
    ordered(fun(&graph, "hide_cpu::apply"), &["step.is_none()", "tags::retry_show(owner, base, tag)", "tags::body_step(owner, base, step, tag)"]);
    let body = include_str!("../src/runtime/features/hide_cpu_tags.rs");
    assert!(body.contains("call(owner.accessor()?, a, b);"));
    assert!(body.contains("set_flag(record, owner, index, flag, !hidden)?;"));
    for (name, sites) in [
        ("cpu::apply", &["set_flag", "change_status_request"][..]),
        ("cpu::apply_defence", &["add_clatter_time", "req_on_joint"]),
        ("cpu::apply_mash", &["set_flag", "pos_x", "pos_y", "effect_req"]),
        ("cpu::apply_tech", &["change_status_force", "set_float", "set_whole", "set_visible_kind"]),
    ] {
        for site in sites {
            assert!(find(&fun(&graph, name).body, &format!("natives::{site}(owner.accessor()?" )).is_some(), "{name}: {site}");
        }
    }
    ordered(fun(&graph, "recorder::begin_playback"), &["owner.accessor().is_none()", "rr_host::slot_start_ledge_for(owner.session"]);
}

#[test]
fn independent_cpu_input_and_script_effects_recheck_the_incoming_owner() {
    let graph = Graph::scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src/runtime"), &[]);
    for name in ["cpu::cpu_stick_x_hook", "cpu::cpu_stick_y_hook", "cpu::cpu_check_button_on_hook",
        "cpu::cpu_check_button_off_hook", "cpu::cpu_stick_x_no_clamp_hook", "cpu::cpu_stick_y_no_clamp_hook",
        "cpu::cpu_shield_param_hook", "cpu::cpu_command_flag_hook"] {
        ordered(fun(&graph, name), &["FrameOwner::capture(accessor)", "call_original!", "let Some(owner) = incoming"]);
    }
    for removed in ["cpu::cpu_attack_air_kind_hook", "cpu::cpu_stick_dir_hook"] {
        assert!(graph.find(removed).is_empty(), "obsolete native reaction override: {removed}");
    }
    ordered(fun(&graph, "cpu::cpu_sdi_hook"), &["FrameOwner::capture(accessor)", "natives::pos_x", "owner.decide",
        "owner.accessor().is_some()", "*out = [x, y]"]);
    ordered(fun(&graph, "cpu::di_before"), &["let incoming = FrameOwner::capture", "owner.decide", "owner.accessor()",
        "natives::set_float(accessor, vx, x)", "owner.accessor()", "natives::set_float(accessor, vy, y)"]);
    ordered(fun(&graph, "cpu::cpu_command_flag_hook"), &[
        "if category == UNRESOLVED || category != konst(C::CatCommand2)", "return original;",
        "let Some(owner) = incoming", "let Some(key) = owner.role()", "owner.decide", "cpu.wants_commands(key, true)",
        "let Some(accessor) = owner.accessor()", "natives::situation_kind(accessor)",
        "let Some(accessor) = owner.accessor()", "natives::status_kind(accessor)",
        "let Some(accessor) = owner.accessor()", "term_on(accessor, C::TermContThrowHi)",
        "owner.decide", "cpu.command_flags(key, true, &facts)",
        "if let Some(status) = out.request_status", "let Some(accessor) = owner.accessor()",
        "natives::change_status_request(accessor, status)", "owner.accessor().is_some()", "original | out.bits",
    ]);
    ordered(fun(&graph, "tech_adapter::di_before"), &["scene::receipt()", "natives::set_float(accessor, di.x",
        "current(owned)", "now.attempt.id == owned.attempt.id", "scene::receipt()", "natives::set_float(accessor, di.y"]);
    let guard = fun(&graph, "cpu_common::sub_guard_cont_hook");
    ordered(guard, &[
        "let incoming = cpu::FrameOwner::capture", "let result = original(fighter)",
        "if let Some(owner) = incoming", "cpu::oos_after(owner)", "result",
    ]);
    let oos = fun(&graph, "cpu::oos_after");
    ordered(oos, &[
        "owner.role()?", "natives::prev_status_kind(owner.accessor()?, 0)",
        "natives::status_kind(owner.accessor()?)", "natives::motion_kind(owner.accessor()?)", "owner.decide",
        "cpu.ids.is(C::StatusGuardDamage, prev) && !cpu.ids.is(C::StatusGuardDamage, status_now)",
        "cpu.out_of_shield(key, &facts)",
    ]);
    for actuator in ["change(fighter", "change_status_request", "change_status_force"] {
        assert!(find(&guard.body, actuator).is_none(), "guard continuation actuates {actuator}");
        assert!(find(&oos.body, actuator).is_none(), "guard observation actuates {actuator}");
    }
}

#[test]
fn hide_cursor_returns_to_the_original_native_object_and_preserves_its_unrelated_bits() {
    let tags = include_str!("../src/runtime/features/hide_cpu_tags.rs");
    let retire = tags.split_once("unsafe fn return_body_fields(").unwrap().1.split("impl Body").next().unwrap();
    assert!(retire.contains("if self.hidden & 0x80 != 0 && self.same_body(slot) { self.shield(false); }"));
    assert!(retire.contains("change.return_value(natives::is_flag(self.accessor, flag))"));
    assert!(retire.contains("if self.same_body(slot) { natives::set_flag(self.accessor, before, flag); }"));
    for condition in ["epoch.load(Ordering::Acquire) == self.entry_epoch", "returning(self.session)",
        "native::object_is_active(self.object)", "native::object_accessor(self.object) == self.accessor",
        "natives::battle_object_id(self.accessor) == self.object"] { assert!(tags.contains(condition)); }
    let graph = Graph::scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src/runtime"), &[]);
    ordered(fun(&graph, "cpu::entry_departed"), &["hide_cpu::entry_departed(owner)", "role_adapter::entry_departed"]);
    ordered(fun(&graph, "hide_cpu::end_practice"), &["tags::end(owner)", "restore()"]);
}

#[test]
fn tech_hold_restore_and_shared_launch_revalidate_after_each_native_mutation() {
    let graph = Graph::scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src/runtime"), &[]);
    ordered(fun(&graph, "cpu::on_frame"), &["let origin =", "original(a0", "tech_adapter::frame(a0, receipt, origin)", "tech::frame(a0, origin)"]);
    ordered(fun(&graph, "tech_adapter::current"), &["scene::receipt()", "player()?", "receipt == owned.receipt", "scene::receipt()"]);
    ordered(fun(&graph, "tech_adapter::change_sleep"), &["body()?", "natives::battle_object_id", "scene::receipt() != Some(owned.session)", "slot.replace(SleepLoan {", "drop(slot)", "if body().ok() != Some(p1) || scene::receipt() != Some(owned.session)", "*slot = previous", "state_natives::set_sleep"]);
    ordered(fun(&graph, "tech_adapter::hold"), &["active(owned)?", "change_sleep(owned, true, || active(owned))?", "clear_speed_all(active(owned)?", "set_pos(active(owned)?", "set_lr(active(owned)?"]);
    ordered(fun(&graph, "tech_adapter::restore_pending"), &["let body =", "current(owned)", "slot.is_none()", "position(body", "let damage =", "body()",
        "state_natives::heal", "body()", "state_natives::add_damage", "body()", "set_situation_kind", "body()", "change_status_force"]);
    let native = fun(&graph, "tech_launch_native::launch");
    for act in ["state_natives::clear_speed_all", "state_natives::init_pos", "state_natives::set_lr", "state_natives::heal",
        "state_natives::add_damage", "state_natives::set_situation_kind", "natives::tech_overwrite_reaction", "natives::set_float",
        "let module =", "natives::set_hit_stop_frame", "natives::change_status_force"] {
        assert!(find(&native.body, &format!("guard()?; {act}")).is_some(), "{act}");
    }
}

#[test]
fn body_teardown_calls_the_measured_show_vector_only_with_current_identity() {
    let native = include_str!("../src/runtime/features/hide_cpu_tags.rs");
    assert!(native.contains("return_body(self.hidden, &super::NATIVES, || self.same_body(slot)"));
    assert!(native.contains("call(self.accessor, a, b)"));
    let step = native.split("unsafe fn body_step(").nth(1).unwrap();
    assert!(step.find("call(owner.accessor()?, a, b)").unwrap() < step.find("record.hidden |= 1 << i").unwrap());
    let wake = step.find("record.shield(false)").unwrap();
    for before in ["call(owner.accessor()?, a, b)", "set_flag(record, owner", "owner.hide_frame_current()", "natives::battle_object_id(record.accessor)"] { assert!(step.find(before).unwrap() < wake); }
    assert!(native.contains("let current = owner.hide_frame_current();\n    let result = if super::hide::current_body(&mut record.hidden, epoch.load(Ordering::Acquire) == entry_epoch, current) {\n        action(&mut record)\n    } else { None };"));
}

#[test]
fn mashout_delayed_gameplay_uses_the_incoming_practice_and_both_registered_bodies() {
    let graph = Graph::scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src/runtime"), &[]);
    ordered(fun(&graph, "cpu::on_frame"), &["let origin =", "original(a0", "mashout::frame(a0, origin, receipt)"]);
    let frame = fun(&graph, "mashout::frame_game");
    ordered(frame, &["FrameOwner::capture(cpu)", "let frame_owned =", "scene::receipt() == Some(session)",
        "cached_tech_player_matches(player_frame)", "cpu_frame.accessor() == Some(cpu)", "natives::battle_object_id(cpu) == cpu_id"]);
    for site in ["clear_speed_all", "status_request", "init_pos", "set_lr"] {
        assert!(find(&frame.body, &format!("if !frame_owned() {{ return; }} state_natives::{site}")).is_some(), "{site}");
    }
    ordered(fun(&graph, "mashout::control"), &["DRIVE_SESSION.load", "DRIVE_GENERATION.load", "DRIVE.load", "if owned()"]);
    ordered(fun(&graph, "mashout::owns_cpu"), &["OWN_SESSION.load", "module_accessor(entry)", "scene::receipt()", "battle_object_id(accessor)"]);
}

#[test]
fn a_frame_hold_cannot_follow_a_reused_waiting_task_into_another_practice() {
    use crate::model::scene::{session::{PracticeClock, Request}, Scene};
    let clock = PracticeClock::new();
    let request = Request::new();
    clock.sample(clock.observe(), Some(Scene::Lobby), true, true);
    let first = clock.current().unwrap();
    request.post(&clock, first, 1);
    assert_eq!(request.live_owner(&clock, || {
        clock.finish(clock.player_destroyed().unwrap());
        clock.sample(clock.observe(), Some(Scene::Lobby), true, true);
        let next = clock.current().unwrap();
        request.post(&clock, next, 1);
        Some(next)
    }), None);
    assert_eq!(request.live_owner(&clock, || clock.current()), clock.current());
    assert_eq!(request.peek(&clock), Some(1));
}

#[test]
fn an_external_settings_apply_must_still_own_practice_after_the_publisher_wait() {
    use crate::model::{scene::{session::PracticeClock, Scene}, settings_request::admitted_turn};
    let clock = PracticeClock::new();
    clock.sample(clock.observe(), Some(Scene::Training), true, true);
    let a = clock.current().unwrap();
    let published = std::cell::Cell::new(false);
    let request = admitted_turn(|| {
        clock.finish(clock.player_destroyed().unwrap());
        clock.sample(clock.observe(), Some(Scene::Training), true, true);
    }, || clock.owns(a));
    if request.is_some() { published.set(true); }
    assert!(!published.get());
    let b = clock.current().unwrap();
    assert!(admitted_turn(|| (), || clock.owns(b)).is_some());
}

#[test]
fn waiting_registration_can_admit_p1_without_drawing_early() {
    use crate::model::scene::{prepare_before_player, session::PracticeClock, Scene};
    let clock = PracticeClock::new();
    let ready = std::cell::Cell::new(false);
    let draws = std::cell::Cell::new(0);
    let tick = || {
        if prepare_before_player(true, clock.current(), || true, || ready.set(true)) { return; }
        if clock.current().is_some() { draws.set(draws.get() + 1); }
    };
    tick();
    assert!(ready.get());
    assert_eq!(draws.get(), 0);
    clock.sample(clock.observe(), Some(Scene::Lobby), ready.get(), true);
    tick();
    assert_eq!(draws.get(), 1);
    clock.finish(clock.player_destroyed().unwrap());
    tick();
    assert_eq!(draws.get(), 1);
    let source = include_str!("../src/runtime/ui/tick.rs");
    assert!(source.find("hud::registered(layout, name)").unwrap() < source.find("prepare_before_player(").unwrap());
    assert!(source.find("prepare_before_player(").unwrap() < source.find("hud::run(").unwrap());
}

#[test]
fn an_old_recorder_tint_or_idle_cannot_replace_the_new_practices_latest_phase() {
    use crate::model::recording::Phase;
    use crate::model::scene::{session::{PhaseNotice, PracticeClock}, Scene};
    for bits in 0..32 {
        assert_eq!(crate::model::cpu::playback::PlaybackState::from_bits(bits).bits(), bits);
    }
    let clock = PracticeClock::new();
    let handoff = PhaseNotice::new();
    assert!(clock.sample(clock.observe(), Some(Scene::Training), true, true).is_none());
    let a = clock.current().unwrap();
    handoff.post(&clock, a, Phase::Recording as u8, 0, false);
    let end = clock.player_destroyed().unwrap();
    clock.finish(end);
    assert!(clock.sample(clock.observe(), Some(Scene::Training), true, true).is_none());
    let b = clock.current().unwrap();
    assert_ne!(a, b);

    // The HUD hasn't read any transition since A. The B playback replaces it.
    handoff.post(&clock, b, Phase::Playback as u8, 24, false);
    let first = handoff.latest(&clock, b).unwrap();
    handoff.post(&clock, b, Phase::Playback as u8, u16::MAX, false);
    let latest = handoff.latest(&clock, b).unwrap();
    assert_ne!(first.0, latest.0);
    assert_eq!((latest.1, latest.2, latest.3), (Phase::Playback as u8, u16::MAX, true));
    handoff.post(&clock, b, Phase::Playback as u8, u16::MAX, false);
    assert_eq!(handoff.latest(&clock, b), Some(latest), "one announcement for an unchanged playback");
    handoff.post(&clock, a, Phase::Standby as u8, 0, false);
    handoff.post(&clock, a, Phase::Idle as u8, 0, true);
    assert_eq!(handoff.latest(&clock, b), Some(latest));
    assert_eq!(handoff.latest(&clock, a), None);
    handoff.post(&clock, b, Phase::Idle as u8, 0, true);
    let idle = handoff.latest(&clock, b).unwrap();
    assert_eq!((idle.1, idle.2, idle.3), (Phase::Idle as u8, 0, true));
    handoff.post(&clock, b, Phase::Idle as u8, 0, true);
    assert_ne!(handoff.latest(&clock, b).unwrap().0, idle.0, "an explicit Stop clears the header again");
}

#[test]
fn recorder_hud_replaces_the_playback_countdown_and_idle_clears_its_own_header() {
    use crate::model::notify::{Queue, DEFAULT_COLOR};
    use crate::model::recording::{Phase, NOTICE_HEADER};
    let mut queue = Queue::new();
    Phase::Playback.replace_notice(&mut queue, 2);
    assert_eq!(queue.tick(true, false).draw.unwrap().header, NOTICE_HEADER);
    Phase::Playback.replace_notice(&mut queue, 4);
    for _ in 0..4 {
        assert!(queue.tick(true, false).visible);
    }
    assert!(!queue.tick(true, false).visible);

    Phase::Playback.replace_notice(&mut queue, 24);
    queue.post_static("Other", "Keep this notice", 2, DEFAULT_COLOR);
    Phase::Idle.replace_notice(&mut queue, 0);
    assert_eq!(queue.len(), 1);
    assert_eq!(queue.tick(true, false).draw.unwrap().header, "Other");
}

#[test]
fn recorder_phase_rechecks_after_the_native_tint_and_only_the_hud_applies_its_queue() {
    let graph = Graph::scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src/runtime"), &[]);
    ordered(fun(&graph, "recorder::apply_cpu_frame"), &["tint(session, body.accessor, rgb)", "scene::receipt() != Some(session)", "notices::post_phase(session, phase, length, false)", "cpu::set_playback(session, state)"]);
    ordered(fun(&graph, "notices::post_phase"), &["PHASE.post("]);
    assert!(find(&fun(&graph, "notices::post_phase").body, "queue()").is_none());
    ordered(fun(&graph, "notices::hud_tick"), &["take_phase(&mut queue, owner)", "take_mail(&mut queue)"]);
    ordered(fun(&graph, "notices::take_phase"), &["PHASE.latest(", "published_phase(value).replace_notice(queue, frames)"]);
    ordered(fun(&graph, "cpu::set_playback"), &["RECORDER_PLAYBACK.post("]);
    ordered(fun(&graph, "cpu::with"), &["CPU.lock()", "Some(f(adopt_live(guard.as_mut()?)))"]);
    ordered(fun(&graph, "cpu::adopt_live"), &["adopt_playback(cpu); cpu"]);
}

#[test]
fn a_native_object_id_read_that_retires_its_visit_cannot_authorize_the_removal() {
    use crate::model::state::read_while_current;
    let manager = Cell::new(10usize);
    let current = || manager.get() == 10;
    let removed = Cell::new(None);
    if let Some(id) = read_while_current(&current, || { manager.set(20); 17u32 }) {
        removed.set(Some(id));
    }
    assert_eq!(removed.get(), None);
    assert!(read_while_current(&current, || panic!("retired manager dereferenced")).is_none());
    manager.set(10);
    assert_eq!(read_while_current(&current, || 19), Some(19));
}

#[test]
fn snapshot_inputs_revalidate_the_actor_before_using_native_results() {
    let graph = Graph::scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src/runtime"), &[]);
    ordered(fun(&graph, "states::on_fighter_frame"), &["Actor::from_live_accessor(origin, accessor)", "read_while_current(&current, || natives::status_kind", "read_while_current(&current, || natives::prev_status_kind", "read_while_current(&current, || natives::situation_kind", "pose_fields(accessor, &current)", "replay_capture::state_if_current"]);
    ordered(fun(&graph, "recording_host::fighter_speed_while"), &["read_while_current(live, || KineticModule::get_sum_speed_x", "read_while_current(live, || KineticModule::get_sum_speed_y"]);
    ordered(fun(&graph, "state_effects::nana"), &["read_while_current(&live, || natives::get_int", "popo.related(object)", "read_while_current(&pair, || n::object_kind", "read_while_current(&pair, || natives::get_int(nana.accessor", "read_while_current(&pair, || natives::get_int(popo.accessor"]);
    ordered(fun(&graph, "state_effects::live_article"), &["read_while_current(&live, || n::article_is_exist", "read_while_current(&live, || n::article_get", "read_while_current(&live, || n::article_object_id", "owner.related(object)"]);
    ordered(fun(&graph, "state_restore::trainer_of"), &["read_while_current(&|| actor.live()", "actor.related"]);
    ordered(fun(&graph, "states::read_record"), &["actor.live()", "read_while_current(&live, || natives::pos_x", "read_while_current(&live, || natives::pos_y", "item_bridge::snapshot(accessor, &live)", "live().then_some(state)"]);
    ordered(fun(&graph, "state_restore::steve_read"), &["read_while_current(live, || natives::get_int", "read_while_current(live, || steve_buffer", "TOOL_MATERIAL_OFFSET"]);
    ordered(fun(&graph, "state_effects::ink_opponent"), &["read_while_current(&live, || natives::fighter_entry", "battle_object_id(foe)", "object_accessor(object) == foe && live()"]);
}

#[test]
fn waiting_panel_reentry_does_not_write_the_next_row_or_read_the_retired_panel() {
    use crate::model::lobby_persist::{apply_current, restore, Saved};
    let saved = Saved { partners: Some(1), behavior: Some(1) };
    // Holder, controller, panel, native mode tuple, practice generation, entry-visit serial.
    let visit = [10, 11, 12, 1, 6, 0x58, 0, 1];
    for change in 0..=visit.len() {
        let current = Cell::new(visit);
        let mut applied = Vec::new();
        let may_read_panel = apply_current(restore(saved, &[0, 1]), || current.get() == visit, |step| {
            applied.push(step.row);
            if let Some(field) = current.get().get(change) {
                let mut replacement = current.get();
                replacement[change] = field + 1;
                current.set(replacement);
            }
        });
        assert_eq!(may_read_panel, change == visit.len());
        assert_eq!(applied.as_slice(), if may_read_panel { &[0, 1][..] } else { &[0][..] });
    }
}

#[test]
fn the_pilot_reaches_the_first_decision_from_an_ordinary_p1_and_returns_rank_only_to_its_owner() {
    fn item<'a>(text: &'a str, header: &str) -> &'a str {
        let at = text.find(header).unwrap();
        let end = text[at..].find("\n}").unwrap() + at + 2;
        &text[at..end]
    }
    let entry = include_str!("../src/runtime/p1/mod.rs");
    let first = entry.find("#[derive(Clone, Copy)]\npub(crate) struct PilotOwner").unwrap();
    let last = entry[first..].find("/// The pilot's file work").unwrap() + first;
    let cpu = include_str!("../src/runtime/features/cpu.rs");
    let pilot = include_str!("../src/runtime/p1/cpu_pilot.rs");
    let start = pilot.find("#[derive(Clone, Copy)]\nstruct PilotVisit").unwrap();
    let end = pilot[start..].find("unsafe fn finish(").unwrap() + start;
    let depart = pilot.split_once("pub(super) fn end_practice(").unwrap().1.split_once("\n}").unwrap().0;
    let depart = format!("fn end_practice({depart}\n}}");
    let fixture = include_str!("support/pilot_rank_lifetime.rs")
        .replace("// ACTUAL_P1", &entry[first..last])
        .replace("// ACTUAL_ROLE", include_str!("../src/model/cpu/role.rs"))
        .replace("// ACTUAL_PLAYER_FRAME", item(cpu, "pub(crate) fn pilot_player_frame("))
        .replace("// ACTUAL_ARM", item(pilot, "unsafe fn arm_native("))
        .replace("// ACTUAL_THINK", item(pilot, "unsafe fn think("))
        .replace("// ACTUAL_VISIT_AND_RANK", &pilot[start..end])
        .replace("// ACTUAL_DEPARTURE", &depart)
        .replace("// ACTUAL_TRANSACTION", include_str!("../src/runtime/p1/transaction.rs"))
        .replace("// ACTUAL_LOAN", include_str!("../src/runtime/features/native_loan.rs"));
    super::roster_request_handoff::run_fixture("session-pilot-rank-runtime", &fixture);
}

#[test]
fn controller_panel_handoff_uses_the_live_ui_pass_and_existing_departure() {
    let graph = Graph::scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src/runtime"), &[]);
    ordered(fun(&graph, "tick::tick"), &[
        "if !registration", "registry::holders()", "observe_controller_panel(visible)",
        "let native_panel = PRACTICE.controller_panel_blocks()", "let origin = crate::runtime::scene::receipt()",
        "DrawScope::enter(stamp)", "prepare_before_player", "prepare_waiting_for_player(layout, waiting)",
        "let paused = PAUSE_ACTIVE.load(Ordering::Acquire) || native_panel", "pane::set_visible(panes.container,",
    ]);
    ordered(fun(&graph, "tick::prepare_waiting_for_player"), &[
        "let root = (*layout).root_pane", "p::IDX_MENU", "pane::set_visible(container, false)",
        "MENU_SHOWN.store(false",
    ]);
    ordered(fun(&graph, "tick::controller_panel"), &[
        "controller_panel_visible(name, true)", "pane::find_child(root, b\"input\")",
        "(*input).flags & visible != 0", "(*input).alpha != 0",
    ]);
    let report = fun(&graph, "tick::observe_controller_panel");
    ordered(report, &["PRACTICE.observe_controller_panel(visible)", "state::release_menu()"]);
    assert!(find(&report.body, "depart").is_none(), "retire on the game thread through scene::poll");
    ordered(fun(&graph, "scene::poll"), &["PRACTICE.sample", "depart(end)"]);
    ordered(fun(&graph, "scene::depart"), &["session::end(end.owner)", "PRACTICE.finish(end)"]);
}


#[test]
fn idle_plugin_surfaces_do_not_return_after_the_stock_controller_panel() {
    fn item<'a>(source: &'a str, header: &str) -> &'a str {
        let start = source.find(header).expect(header);
        let length = source[start..].find("\n}").expect("unindented end of item") + 2;
        &source[start..start + length]
    }
    fn section<'a>(source: &'a str, first: &str, end: &str) -> &'a str {
        source.split_once(first).expect(first).1.split_once(end).expect(end).0
    }
    fn without_tests(source: &str) -> &str {
        source.split("\n#[cfg(test)]\nmod ").next().unwrap()
    }
    let state = include_str!("../src/runtime/ui/state.rs");
    let ui = include_str!("../src/runtime/ui/mod.rs");
    let tick = include_str!("../src/runtime/ui/tick.rs");
    let input = include_str!("../src/runtime/ui/input.rs");
    let worker = include_str!("../src/runtime/ui/worker.rs");
    let chords = include_str!("../src/model/chords.rs");
    let flow = include_str!("../src/model/ui/flow.rs");
    let fixture = include_str!("support/controller_panel_popup_fixture.rs")
        .replace("// LOBBY", include_str!("../src/model/lobby_flag.rs"))
        .replace("// CLOCK", without_tests(include_str!("../src/model/practice_session.rs")))
        .replace("// CHORD_BITS", &format!("{}\n{}\n{}\n{}",
            item(chords, "pub mod logical {"), item(chords, "pub mod bit {"),
            "pub const STYLE_GAMECUBE: u32 = 7;", item(chords, "pub fn logical_set(")))
        .replace("// CHORD", include_str!("../src/model/menu/chord.rs"))
        .replace("// BUTTONS", include_str!("../src/model/menu/input.rs"))
        .replace("// ADAPTER", without_tests(include_str!("../src/model/ui/adapter.rs")))
        .replace("// FLOW", &format!("{}\n{}\n{}",
            flow.lines().find(|line| line.starts_with("pub const CLOSE_HELD_START:")).unwrap(),
            item(flow, "pub fn popup_closed("), item(flow, "pub fn menu_owns_input(")))
        .replace("// RING", include_str!("../src/model/ui/events.rs"))
        .replace("// CLIP_OWNER", item(include_str!("../src/runtime/macros/mod.rs"), "pub(crate) fn sync_owner("))
        .replace("// SYNC_OWNER", "macros::sync_owner(origin);")
        .replace("// RELEASE", item(state, "pub fn release_menu()"))
        .replace("// CLEAR", item(ui, "pub fn clear_session_state()"))
        .replace("// OBSERVE", item(tick, "fn observe_controller_panel("))
        .replace("// PUBLISH", &["pub(crate) fn menu_session(", "fn publish_surface(", "fn publish_popup(", "fn sync_popup_owner(", "fn start_close_window(",
            "fn push(", "pub fn input_generation(", "pub fn push_open(", "pub fn push_reset(", "pub fn push_poll("]
            .into_iter().map(|h| {
                if h == "pub fn input_generation(" {
                    worker.lines().find(|line| line.starts_with(h)).unwrap()
                } else { item(worker, h) }
            }).collect::<Vec<_>>().join("\n"))
        .replace("// CLIP_PUBLISHED", &section(worker, "    if s.phase == Phase::Clip {\n", "\n    }").replace("s.layer_owner", "layer_owner"))
        .replace("// DRAW", &["let open = OPEN.load(", "let ext = EXT_SHOWN.load(",
            "let popup = state::POPUP.load(", "let mut showing = ",
            "let paused = PAUSE_ACTIVE.load(", "let visible = showing "].into_iter()
            .map(|h| tick.lines().find(|line| line.trim_start().starts_with(h)).unwrap())
            .collect::<Vec<_>>().join("\n"))
        .replace("// GENERATION", &format!("let generation = {}", section(input, "let generation = ", "    let facts =")))
        .replace("// POPUP_FOR_INPUT", &["let open = OPEN.load(", "let prompt = state::PROMPT.load(", "let popup = state::POPUP.load("]
            .into_iter().map(|h| input.lines().find(|line| line.trim_start().starts_with(h)).unwrap())
            .collect::<Vec<_>>().join("\n"))
        .replace("// POLL_FOR_INPUT", input.lines().find(|line| line.trim_start().starts_with("let step = adapter.poll(")).unwrap())
        .replace("// QUEUE_INPUT", &format!("if !prompt && (({0}",
            section(input, "if !prompt && ((", "\n}")));
    super::roster_request_handoff::run_fixture("controller-panel-idle-surfaces", &fixture);
}
