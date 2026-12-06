//! The lock-free runtime (operator order 2026-11-10 00:44Z, `artifacts/phase23/TASK-OPUS-rc6-lockfree.md`): no plugin thread takes
//! a lock that a game entry point waits on. `tests/lock_order.rs` (`the_lockfree_inventory_only_shrinks`) counts what is left; this
//! pins each hand-off the steps made: what a plugin thread now posts, where the game frame takes it, and that what now lands a frame
//! later has no plugin-side reader of its outcome. The runtime is Switch-only, so the call-graph scanner reads it.

use crate::callgraph;

use std::collections::BTreeSet;
use std::path::Path;

use callgraph::Graph;

fn graph() -> Graph {
    Graph::scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src/runtime"), &[])
}

fn one(g: &Graph, key: &str) -> usize {
    let found = g.find(key);
    assert_eq!(found.len(), 1, "{key}: {found:?}");
    found[0]
}

fn reachable(g: &Graph, key: &str) -> BTreeSet<String> {
    let mut pending = vec![one(g, key)];
    let mut seen = BTreeSet::new();
    let mut keys = BTreeSet::new();
    while let Some(index) = pending.pop() {
        if seen.insert(index) {
            keys.insert(g.funcs[index].key());
            pending.extend(g.callees(index));
        }
    }
    keys
}

/// The body of `name` in `src`, from its `fn` line to the next line that is a lone `}` at column 0.
fn body<'a>(src: &'a str, name: &str) -> &'a str {
    let at = src.find(&format!("fn {name}(")).unwrap_or_else(|| panic!("fn {name}"));
    &src[at..at + src[at..].find("\n}\n").expect("end of the function")]
}

fn ordered(src: &str, steps: &[&str]) {
    let mut from = 0;
    for step in steps {
        let at = src[from..].find(step).unwrap_or_else(|| panic!("missing or out of order: {step}\n{src}"));
        from += at + step.len();
    }
}

#[test]
fn saved_drill_publication_has_one_frame_writer_and_never_publishes_from_a_hook() {
    let frame = include_str!("../src/runtime/features/edge_juggle.rs");
    let saved = include_str!("../src/runtime/features/edge_juggle/saved.rs");
    let poll = body(frame, "poll");
    assert!(poll.contains("own_floor[run.drill as usize] = false"));
    assert!(poll.contains("*kept_dirty = true"));
    assert!(!poll.contains("KEPT.write") && !poll.contains("wizard_kept"));
    ordered(body(frame, "frame"), &["OPEN.load", "saved::menu_pass(fighter)", "ENGINE.try_lock()", "saved::apply(&mut engine)"]);
    let menu = body(saved, "menu_pass");
    assert!(menu.contains("ENGINE.try_lock()") && !menu.contains(".publish("));
    let apply = body(saved, "apply");
    ordered(apply, &["LOAD.read_if_newer", "engine.kept_dirty = true", "KEPT.write(engine.kept)", "engine.kept_dirty = false"]);
    assert_eq!(saved.matches("KEPT.write(").count(), 1);
    assert!(!apply.contains(".publish(") && !apply.contains(".lock()"));
}

#[test]
fn saved_drill_frame_seam_posts_without_a_lock_or_heap() {
    let src = include_str!("../src/runtime/features/edge_juggle/saved.rs");
    let seam = body(src, "make_from_frame");
    for forbidden in [".lock()", ".publish(", "format!", "to_owned", "String", "Vec"] {
        assert!(!seam.contains(forbidden), "{forbidden}");
    }
    assert!(seam.contains("capture.prepend_fitting(start.capture)"));
    assert!(seam.contains("FRAMES.post("));
    assert!(seam.contains("FRAME_ASKED.store("));
    assert!(src.contains("static FRAMES: hos_lock::Mailbox<FrameAsk, 1>"));
}

#[test]
fn frame_requests_have_one_game_side_consumer_and_writer() {
    let src = include_str!("../src/runtime/features/edge_juggle/saved.rs");
    let menu = body(src, "menu_pass");
    assert_eq!(src.matches("FRAMES.drain(").count(), 1);
    assert_eq!(src.matches("FRAME_FIT.write(").count(), 1);
    ordered(menu, &["saved::read_stage(", "FRAME_ASKED.load(", "FRAMES.drain(", "FRAME_FIT.write(",
        "FRAME_DONE.fetch_add(", "FRAME_ASKED.store(false"]);
    let frame = include_str!("../src/runtime/features/edge_juggle.rs");
    assert!(body(frame, "frame").contains("saved::frame_asked()"));
}

#[test]
fn the_clip_editor_posts_a_frame_only_on_modifier_confirm() {
    let src = include_str!("../src/runtime/macros/replay_capture.rs");
    let input = body(src, "on_input");
    let modifier = input.find("if modifier && p.a()").expect("modifier plus A");
    let post = input.find("make_from_frame(").expect("frame request");
    assert!(modifier < post);
    let branch = &input[modifier..post];
    assert!(branch.contains("frame_pair()"));
    assert!(!branch.contains("ClipAction::Confirm"));
    assert_eq!(input.matches("make_from_frame(").count(), 1);
    assert!(input[post..].contains("return;"));
}

#[test]
fn the_frame_seam_checks_the_scenario_stage_and_uses_the_mark() {
    let src = include_str!("../src/runtime/macros/replay_capture.rs");
    let input = body(src, "on_input");
    let branch = input.split_once("if modifier && p.a()").unwrap().1
        .split_once("let action =").unwrap().0;
    ordered(branch, &["if confirm && !editor.frame_stage_blocked()", "editor.frame_pair()",
        "make_from_frame(", "game: editor.frame_game()"]);
}

#[test]
fn frame_question_uses_the_existing_prompt_owner_and_editor_notice() {
    let named = include_str!("../src/runtime/macros/named_macros.rs");
    let worker = include_str!("../src/runtime/ui/worker.rs");
    let question = include_str!("../src/runtime/ui/drill_saved.rs");
    let editor = include_str!("../src/runtime/macros/replay_capture.rs");
    assert!(body(named, "fighter_prompt_up").contains("FRAME_QUESTION.load("));
    assert!(body(named, "on_pad").contains("FRAME_QUESTION.load("));
    assert!(body(worker, "press").contains("s.phase == Phase::Prompt"));
    assert!(body(worker, "sync_panels").contains("edge_juggle::saved::frame_fit()"));
    assert!(question.contains("named_macros::offer_external_name_titled("));
    assert!(question.contains("saved::save_new(") && question.contains("replay_capture::notify(note)"));
    assert!(body(editor, "on_input").contains("named_macros::fighter_prompt_up()"));
}

#[test]
fn frame_question_has_one_pad_owner_and_retires_library_results() {
    let named = include_str!("../src/runtime/macros/named_macros.rs");
    let worker = include_str!("../src/runtime/ui/worker.rs");
    let question = include_str!("../src/runtime/ui/drill_saved.rs");
    let pad = body(named, "on_pad");
    let frame_gate = pad.split_once("if FRAME_QUESTION.load(Ordering::Acquire) {").unwrap().1
        .split_once("\n    }").unwrap().0;
    assert!(frame_gate.contains("return;"));
    assert!(!frame_gate.contains(".on_pad(") && !frame_gate.contains("apply_effect("));
    let press = body(worker, "press");
    ordered(press, &["s.phase == Phase::Prompt", "question.asked()", "question.press(button)",
        "question.close()", "return;", "external::press_panel(button)"]);
    let end = body(named, "end_frame_question");
    for slot in ["LIST_CHOICE", "LIST_ACTION", "LIST_RENAME"] {
        assert!(end.contains(slot), "question close must retire {slot}");
    }
    assert!(question.contains("named_macros::close_frame_question_list()"));
    assert!(question.contains("named_macros::end_frame_question()"));
    assert!(question.contains("named_macros::discard_external_name(token)"));
    let press = question.split_once("pub fn press(&mut self, button: Button)").unwrap().1
        .split_once("\n    }\n").unwrap().0;
    assert!(press.contains("Button::Up") && press.contains("stepped(self.cursor, DRILLS.len(), false)"));
    assert!(press.contains("Button::Down") && press.contains("stepped(self.cursor, DRILLS.len(), true)"));
    assert!(press.contains("Button::B => return false"));
    assert!(press.contains("Button::A => match self.fit.fits[self.cursor]"));
    assert!(!press.contains("named_macros::on_pad("));
    let sync = body(worker, "sync_panels");
    assert!(sync.contains("replay_capture::editor_open()"));
    assert!(sync.contains("if let Some(question) = s.frame_question.take() { question.close(); }"));
    let tick = question.split_once("pub fn tick(&mut self)").unwrap().1.split_once("\n    }\n").unwrap().0;
    assert!(tick.contains("saved::save_new(") && tick.contains("return false;"));
}

#[test]
fn the_frame_question_shows_a_refusal_once() {
    let question = include_str!("../src/runtime/ui/drill_saved.rs");
    let fields = question.split_once("pub struct FrameQuestion {").unwrap().1.split_once("\n}").unwrap().0;
    assert!(!fields.contains("note:"), "the footer already presents the refusal");
    let paint = question.split_once("    pub fn paint(&self, menu: &Menu, frame:").unwrap().1
        .split_once("\n    }\n").unwrap().0;
    assert!(!paint.contains("frame.help[1]"), "the footer must not be duplicated");
    let press = question.split_once("pub fn press(&mut self, button: Button)").unwrap().1
        .split_once("\n    }\n").unwrap().0;
    let refusal = press.split_once("Err(why) => {").unwrap().1.split_once("Ok(_) => {").unwrap().0;
    assert!(refusal.contains("replay_capture::notify("), "the editor must still receive the refusal");
}

#[test]
fn frame_question_uses_one_rows_snapshot_for_display_and_save() {
    let worker = include_str!("../src/runtime/ui/worker.rs");
    let question = include_str!("../src/runtime/ui/drill_saved.rs");
    let sync = body(worker, "sync_panels");
    let frame = sync.split_once("if let Some(fit) =").unwrap().1
        .split_once("// A keyboard name").unwrap().0;
    assert!(frame.contains("FrameQuestion::open(fit, &settings.menu)"));
    assert!(frame.contains("question.tick()"));
    assert_eq!(frame.matches("SETTINGS.lock().clone()").count(), 1);
    let paint = body(worker, "publish_frame");
    assert!(paint.contains("question.paint(menu, &mut next)"));
    assert!(!paint.contains("SETTINGS.lock().clone()"));
    assert!(question.contains("rows: [saved::Rows; 3]"));
    assert!(question.contains("self.rows[drill as usize]"));
}

#[test]
fn a_settled_load_writes_the_card_before_publishing_the_kept_start() {
    let ui = include_str!("../src/runtime/ui/drill_saved.rs");
    let settled = ui.split_once("    fn settled(").unwrap().1.split_once("\n    }").unwrap().0;
    ordered(settled, &["saved::load_into(", "game::load("]);
    assert!(!settled.contains("menu.load_drill("));
    assert!(!settled.contains("saved::use_file("));
}

#[test]
fn an_unreadable_stage_is_published_before_any_early_exit() {
    let src = include_str!("../src/runtime/features/edge_juggle/saved.rs");
    let menu = body(src, "menu_pass");
    let before = menu.split_once("saved::read_stage(").expect("stage publication").0;
    assert!(!before.contains("return"));
}

#[test]
fn the_command_hooks_hand_over_and_phase_8_applies_before_it_samples() {
    let src = include_str!("../src/runtime/features/hitbox.rs");
    for name in ["animation_command", "wind_command", "hitbox_rebound_hook"] {
        let hook = body(src, name);
        assert!(hook.contains("COMMANDS.get()"));
        for forbidden in ["STORE", "ARTICLES", ".lock()", "try_lock"] {
            assert!(!hook.contains(forbidden), "{name}: {forbidden}");
        }
    }
    ordered(body(src, "animation_command"), &["FIGHTER_GENERATIONS.is_current(life)", "catch_command("]);
    ordered(body(src, "hitbox_rebound_hook"), &["call_original!", "kill_on_rebound", "SAMPLE.load",
        "FIGHTER_GENERATIONS.is_current(life)", "rebound_command(", "clear_board(accessor, life, frame)"]);
    for lock in ["STORE", "ARTICLES"] {
        assert_eq!(src.matches(&format!("{lock}.try_lock()")).count(), 3, "{lock}");
        assert!(!src.contains(&format!("{lock}.lock()")), "{lock}");
    }
    assert!(!src.contains("HandOff") && !src.contains("hand_off("));
    ordered(body(src, "apply_commands"), &["STORE.try_lock()", "ARTICLES.try_lock()", "drain_commands("]);
    ordered(body(src, "drain_commands"), &["apply_fighters(", "apply_grabs("]);
    ordered(body(src, "sample_overlay"), &["INSTALLED.load", "apply_commands()", "FIGHTERS.try_lock()",
        "SAMPLE.fetch_add", "BOARD.try_lock()", "STORE.try_lock()", "ARTICLES.try_lock()",
        "drain_commands(&mut store, &mut articles, None)", "forget_retired", "drop(sample)",
        "drain_commands(&mut store, &mut articles, Some(sample_id))"]);
    ordered(body(src, "install"), &["Handoff::new()", "store.table.link(link)", "articles.link(link)",
        "install_hook!(hitbox_attack_hook)"]);
    ordered(body(src, "draw_articles"), &["articles.settle()", "finish_articles"]);
    let (handoff, _) = include_str!("../src/model/handoff.rs").split_once("#[cfg(test)]\nmod tests {").unwrap();
    assert!(!handoff.contains("#[cfg(test)]"));
    for forbidden in ["unsafe", "Mutex", ".lock()", "Box::new", "vec!", "format!"] {
        assert!(!handoff.contains(forbidden), "{forbidden}");
    }
    let clear = body(src, "clear_board");
    assert!(clear.contains("BOARD.try_lock()") && clear.contains("clear_publication(accessor, life, frame)"));
    assert!(!body(src, "applied").contains("diagnostic("));
    let stats = src.split_once("mod stats {").unwrap().1;
    for name in ["command", "rebound_cleared"] {
        let stat = stats.split_once(&format!("fn {name}(")).unwrap().1.split_once("\n    }").unwrap().0;
        assert!(stat.contains("enqueue_diagnostic("));
        assert!(!stat.replace("enqueue_diagnostic(", "").contains("diagnostic("));
    }
}

#[test]
fn slot_capture_and_library_pad_priority_is_preserved() {
    let recorder = include_str!("../src/runtime/features/recorder.rs");
    ordered(body(recorder, "apply_cpu_frame"),
        &["slot_control_for(session, shulk)", "take_slot_refusal_for(session)", "cpu_role_control_for(session)", "host_cpu(session, controller)"]);
    let interrupt = body(recorder, "interrupt_playback");
    ordered(interrupt, &["settings().mash_interrupt && rr_host::slot_stop_for(session)", "cpu_playback(false)"]);
    let start = body(recorder, "mash_start");
    ordered(start, &["rr_host::cpu_idle()", "rr_host::slot_take(head)", "term_for_status(&table, take.status())",
        "is_enable_transition_term", "None => cpu::actionable(body.accessor)", "rr_host::slot_start_mash_for(session, slot, take, facing)",
        "Ok(Some(started))", "Ok(None) => {}", "Err(refusal)", "cpu::mash_pop(key)"]);
    assert!(!start.contains("SLOT_RUN.lock()"));
}

#[test]
fn trap_review_climb_query_cannot_wait_on_the_cpu_or_read_the_menu_under_it() {
    let src = include_str!("../src/runtime/features/cpu.rs");
    let hook = body(src, "cpu_transition_term_hook");
    let from = hook.find("super::edge_juggle::trap_options(owner.session, accessor)").unwrap();
    let trap_branch = &hook[from..hook[from..].find("owner.role()").unwrap() + from];
    assert!(!trap_branch.contains("with(|cpu|"), "trap ownership in the climb hook goes through blocking CPU.lock()");
    assert!(trap_branch.contains("return"), "a trap query must not fall through to ordinary blocking role lookup");
    let g = graph();
    let call = callgraph::lex("cpu.trap_transition_term");
    let helper = g.funcs.iter().find(|f| f.body.windows(call.len()).any(|w| w == call)).unwrap();
    let key = helper.key();
    let blocking = callgraph::lex("CPU.lock(");
    assert!(!helper.body.windows(blocking.len()).any(|w| w == blocking), "blocking CPU acquisition in {key}");
    ordered(body(src, &helper.name), &["try_role_scene()", "owner.accessor()?", "natives::status_kind(accessor)", "owner.accessor()?", "owner.decide", "role_adapter::role", "cpu.trap_transition_term"]);
    let decision = &g.funcs[one(&g, "cpu::decide")].body;
    let try_lock = callgraph::lex("CPU.try_lock()?");
    assert!(decision.windows(try_lock.len()).any(|w| w == try_lock));
    let reach = reachable(&g, &key);
    assert!(!reach.contains("cpu::with") && !reach.contains("cpu::role_scene"), "trap answer reaches a blocking acquisition: {key}");
}

#[test]
fn the_ledge_query_reads_live_owed_before_locking_the_cpu() {
    let cpu = include_str!("../src/runtime/features/cpu.rs");
    ordered(body(cpu, "cpu_transition_term_hook"),
        &["let owed = crate::engine::rr_host::slot_owed();",
            "owner.decide(|cpu|", "cpu.ledge_transition_term(key, status, term, original, owed)"]);
}

/// Step 2a: a settings publish (the menu worker's commit, the diag reload) only notes the roster's re-plan and the preload
/// planner's reset; the game frame (`lobby::update`, the input poll and the fighter frame on MainThread) runs both, in the order the
/// publish made them, after the scene clock has retired any departing practice. No plugin thread reaches either, so the roster's,
/// the planner's and the sources' locks
/// stay game-side. They land at the game's next poll instead of right after the publish: the worker never reads their outcome (the
/// roster's request and the planner's state are read by game hooks only; their notices go through the notice queue either way).
#[test]
fn a_settings_publish_hands_the_re_plans_to_the_game_frame() {
    let g = graph();
    for plugin in ["worker::run", "published::publish", "diag_reload::poll"] {
        if g.find(plugin).is_empty() {
            continue;
        }
        let reach = reachable(&g, plugin);
        for game_side in ["character_roster::settings_changed", "cycle_preload::settings_changed"] {
            assert!(!reach.contains(game_side), "{plugin} reaches {game_side}: a plugin thread takes the roster's locks again");
        }
    }
    let lobby = include_str!("../src/runtime/lobby/mod.rs");
    ordered(body(lobby, "update"), &[
        "training::lobby::update();",
        "scene::poll(false);",
        "cycle_preload_config::service();",
        "compat::menu::service_roster_change();",
    ]);
    let menu = include_str!("../src/runtime/compat/menu.rs");
    let note = body(menu, "note_roster_change");
    assert!(!note.contains(".lock()"), "the publish takes a lock to note the re-plan: {note}");
    // LEAD-1 (review R1/R2/R4): fighter loads are one versioned transaction. The publisher folds each publication's causes into the
    // dispatch record (`cycle_members::DispatchChannel::publish`) under PUBLISHING; the frame takes it (`take`) and queues each due
    // load with the record's target (`menu_dispatch`). The roster lists' re-plan stays on ROSTER_CHANGE.
    ordered(body(menu, "service_roster_change"), &["DISPATCH.take()", "ROSTER_CHANGE.read()", "compare_exchange",
        "settings_changed(&previous)", "menu_dispatch(due)"]);
    ordered(body(menu, "after_publish"), &["note_roster_change(previous)", "DISPATCH.publish(previous.as_ref().map(role_views), role_views(&next), picks)"]);
    assert!(menu.contains("static DISPATCH: crate::engine::swap::cycle_members::DispatchChannel"), "one dispatch transaction");
    assert!(!menu.contains("PICKS"), "the split pick slots are gone");
    let config = include_str!("../src/runtime/roster/cycle_preload_config.rs");
    assert!(!body(config, "store").contains("cycle_preload::settings_changed"), "the publish resets the planner itself again");
    let worker = include_str!("../src/runtime/ui/worker.rs");
    assert!(!worker.contains("run_roster_change"), "the menu worker runs the roster's re-plan again");
}

/// The re-plan now runs in a game hook, so it allocates nothing (the playbook's hook rule): `settings_changed` and `locate` use the
/// fixed rosters (`roster_fixed`, `KindList`, `DebugIter`), never the `Vec` form.
#[test]
fn the_roster_re_plan_allocates_nothing() {
    let roster = include_str!("../src/runtime/roster/character_roster.rs");
    for name in ["settings_changed", "roster_settings_changed", "menu_dispatch", "locate"] {
        let f = body(roster, name);
        for heap in ["roster(", "collect", "Vec", "format!", "to_string", "to_owned"] {
            let hits: Vec<&str> = f.match_indices(heap).filter(|(at, _)| heap != "roster(" || !f[..*at].ends_with('_')).map(|(_, s)| s).collect();
            assert!(hits.is_empty(), "{name} uses {heap} (a heap allocation in a game hook):\n{f}");
        }
    }
}

/// Step 2b: the menu worker's roster requests (the recording host's switch, the combo panel's switch at menu close) and its read of
/// Player 1's fighter go through `roster::roster_requests`: the worker posts to a `DropRing` and reads a copy; the game frame
/// (`lobby::update`, after the settings re-plan, as the worker's loop ordered them) runs `character_roster::request_*_kind` and keeps
/// the copy current. No plugin thread reaches the roster's admission, so its locks (the role states, the Mii owners', the sources',
/// the planner's request stamps) stay game-side. The combo panel's answer now comes a game frame after the close: its only
/// consumers are the trace point and the refusal notice, made in `combos::service_switch_replies` each worker pass.
#[test]
fn the_menu_workers_roster_requests_run_on_the_game_frame() {
    let g = graph();
    let reach = reachable(&g, "worker::run");
    for game_side in [
        "character_roster::request_player_kind",
        "character_roster::request_cpu_kind",
        "character_roster::player_kind",
        "character_roster::queue_admitted",
    ] {
        assert!(!reach.contains(game_side), "the menu worker reaches {game_side} again");
    }
    for posted in ["roster_requests::request_player_kind", "roster_requests::request_player_kind_replied", "roster_requests::take_reply"] {
        assert!(reach.contains(posted), "the menu worker no longer posts through {posted}");
    }
    let lobby = include_str!("../src/runtime/lobby/mod.rs");
    ordered(body(lobby, "update"), &[
        "training::lobby::update();",
        "scene::poll(false);",
        "compat::menu::service_roster_change();",
        "roster::roster_requests::service();",
    ]);
    let combos = include_str!("../src/runtime/ui/combos.rs");
    let close = &combos[combos.find("pub fn after_close").unwrap()..];
    let close = &close[..close.find("\n    }\n").unwrap()];
    assert!(!close.contains("fighter_event") && !close.contains("notices::"), "after_close reads the roster's answer itself again");
    ordered(body(combos, "service_switch_replies"), &["roster::take_reply()", "live::fighter_event(event::REQUESTED", "notices::upsert(0x2A"]);
    let worker = include_str!("../src/runtime/ui/worker.rs");
    assert!(worker.contains("combos::service_switch_replies();"), "the worker no longer takes the roster's answers");
}

/// Step 2c: the combo helper's locks (`HELPER`, `RUN`, `PLAN`, `NAME`, `RENDERER`) are taken by game threads only, and the menu's
/// labels (`LABELS`) by the menu worker only. The worker posts what it changes (`STAGED`, `NAME_POSTED`, `PLAN_POST`) and reads
/// copies (`SAMPLE`, `PROGRESS`); each game thread that takes `PLAN` installs a posted plan first, and each that takes `NAME`
/// takes a posted name first, so it sees what the worker staged last, as when the worker wrote it under the lock: nothing lands
/// later. A staged target's label shows once the frame installed it (`STAGED_SEEN`), as when the frame wrote it. The game never
/// frees a plan: the replaced ones go back to the worker (`model::box_handoff`), which drops them each pass.
#[test]
fn the_combo_helpers_locks_are_game_side_and_the_worker_posts() {
    let g = graph();
    let worker_reach = reachable(&g, "worker::run");
    for game_side in ["combo::after_strip", "combo::session_clear", "combo::hud_tick", "combo::seq_view", "combo::note_step", "combo::publish_bar"] {
        assert!(!worker_reach.contains(game_side), "the menu worker reaches {game_side}");
    }
    let combo = include_str!("../src/runtime/features/combo.rs");
    let game_locks = ["HELPER.", "RUN.", "PLAN.", "NAME.", "RENDERER."];
    for worker_side in ["set_target", "stage_target", "stage_sequence", "set_draft", "labels", "take_progress", "reap_plans", "last_combo", "strip_sample"] {
        let f = body(combo, worker_side);
        for lock in game_locks {
            assert!(!f.contains(lock), "the worker's {worker_side} takes {lock}:\n{f}");
        }
    }
    for game_side in ["after_strip", "session_clear", "hud_tick", "seq_view", "note_step"] {
        assert!(!body(combo, game_side).contains("LABELS"), "the game's {game_side} takes the menu's labels");
    }
    for game_side in ["after_strip", "session_clear"] {
        ordered(body(combo, game_side), &["PLAN.", "PLAN_POST.install("]);
    }
    ordered(body(combo, "publish_bar"), &["NAME.lock()", "NAME_POSTED.generation()", "BAR.write(Bar", "helper: helper.hud"]);
    ordered(body(combo, "hud_tick"), &["RENDERER.try_lock()", "BAR.with_latest(", "NAME_POSTED.generation()", "seq_view(bar.run)"]);
    ordered(body(combo, "seq_view"), &["BAR_PLAN.try_lock()", "BAR_PLAN_POST.install("]);
    ordered(body(combo, "labels"), &["settle()"]);
    ordered(body(combo, "stage_target"), &["settle()", "STAGED.publish(", "pending = Some((STAGED.generation()"]);
    ordered(body(combo, "note_step"), &["PROGRESS.write("]);
    let worker = include_str!("../src/runtime/ui/worker.rs");
    ordered(body(worker, "sync_sequence_drill"), &["combo::reap_plans();", "APPLIED.lock()"]);
}

/// Step 2d: the recording worker's named load and bound save reach the save states through `model::box_handoff`: the worker posts
/// a box (and drops the boxes the game emptied, each pass and at each post); game threads take the value out under a lock no
/// plugin thread takes (`NAMED_TAKE`, `STATE`) and give the box back, never freeing it. A take happens in an eligible
/// fighter's frame before the Save States Off return; the session clear discards.
#[test]
fn the_save_states_take_the_workers_posts_without_its_locks() {
    let g = graph();
    let worker_reach = reachable(&g, "worker::run");
    for game_side in ["states::on_fighter_frame", "states::take_named_load", "states::apply_bound_post", "states::clear_session", "states::take_pair"] {
        assert!(!worker_reach.contains(game_side), "the menu worker reaches {game_side}");
    }
    assert!(worker_reach.contains("states::reap_posts"), "the worker no longer drops the emptied boxes");
    let states = include_str!("../src/runtime/features/states.rs");
    for worker_side in ["request_named_load", "post_bound", "reap_posts"] {
        let f = body(states, worker_side);
        assert!(!f.contains(".lock()"), "the worker's {worker_side} takes a lock:\n{f}");
    }
    ordered(body(states, "request_named_load"), &["if origin.live()", "NAMED_LOAD.post(Some(Box::new((origin, make_pass, pair)))"]);
    ordered(body(states, "post_bound"), &["BOUND_POST.post(Some(Box::new("]);
    ordered(body(states, "on_fighter_frame"), &["take_named_load(origin)", "preview::take_home(origin)", "refuse_pending(origin, !nana", "apply_bound_post(origin)"]);
    ordered(body(states, "take_named_load"), &["NAMED_TAKE.lock()", "NAMED_LOAD.take(|(origin, make_pass, pair)|", "origin.live()", "take_pair(pair)", "begin_temporary(origin.session, pair)"]);
    ordered(body(states, "apply_bound_post"), &["BOUND_POST.pending()", "with_origin(origin, |state|", "setup_busy()", "BOUND_POST.take(", "post.origin.session == origin", "post.origin.live()"]);
    ordered(body(states, "clear_session"), &["NAMED_TAKE.lock()", "NAMED_LOAD.discard()"]);
    ordered(body(states, "take_pair"), &["core::mem::replace(pair, [SavedState::never_saved(), SavedState::never_saved()])"]);
    let host = include_str!("../src/runtime/features/recording_host.rs");
    ordered(body(host, "service"), &["states::reap_posts();", "let root"]);
}

/// Step 2e: the facts the setups transactions check (`setups::FACTS`) are a triple buffer the game writes (its writers take
/// turns on `FACTS_WRITER`, which no plugin thread takes) and the menu worker reads: the worker never takes a lock the P1 callback
/// waits on, and reads the facts the game wrote last, as under the lock. The worker is the buffer's one reader: `facts` is called
/// only by the transactions' entry points, and those only by the worker's Setups panel (`ui/setups.rs`, `native::`); the game's
/// functions (`service`, the clears) only write. (The coarse call graph here would follow `prepared.validate(..)` in `service` to the
/// panel's `impl Provider` method of that name: `lock_order`'s `PROVIDER`, not a call.)
#[test]
fn the_setups_facts_are_a_buffer_the_worker_reads() {
    let setups = include_str!("../src/runtime/features/states/setups.rs");
    let reads = |f: &str| f.match_indices("facts()").any(|(at, _)| !f[..at].ends_with(|c: char| c == '_' || c == '.' || c.is_alphanumeric()));
    let readers: Vec<&str> = ["open", "validate_selection", "request_snapshot", "request_bind", "service", "clear_facts", "retire_session", "write_facts", "poll"]
        .into_iter()
        .filter(|name| reads(body(setups, name)))
        .collect();
    assert_eq!(readers, ["open", "validate_selection", "request_snapshot", "request_bind"], "the facts buffer's readers");
    let runtime = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/runtime");
    let g = graph();
    let callers: BTreeSet<String> = g
        .funcs
        .iter()
        .filter(|f| {
            let body = std::fs::read_to_string(runtime.join(&f.file)).unwrap_or_default();
            ["open(", "validate_selection(", "request_snapshot(", "request_bind("].iter().any(|n| body.contains(&format!("native::{n}")))
                && f.file != "features/states/setups.rs"
        })
        .map(|f| f.file.clone())
        .collect();
    assert_eq!(callers, BTreeSet::from(["ui/setups.rs".to_owned()]), "who calls the transactions' entry points");
    for game in ["states::on_fighter_frame", "states::clear_session", "states::retire_setup_session"] {
        assert!(reachable(&g, game).contains("setups::write_facts"), "{game} no longer writes the facts through write_facts");
    }
    ordered(body(setups, "write_facts"), &["FACTS_WRITER.lock()", "FACTS.write(facts)"]);
    ordered(body(setups, "facts"), &["FACTS.read().0"]);
    ordered(body(setups, "clear_facts"), &["write_facts(None, None)"]);
    ordered(body(setups, "service"), &["write_facts(Some(origin), current)", "JOBS.take_game()"]);
    assert!(!setups.contains("FACTS.lock()"), "a lock on the facts again");
}
/// Step 3: the heartbeat (`tr-heartbeat`: the drain, and the steps registered in `diag_log::TICKS`) takes no lock a game entry
/// waits on. The CPU-as-P1 fallback's receipts come through `model::owned_ring::OwnedRing`: the hook's posts take turns on
/// `OUTBOX_TURN` (which the heartbeat never takes) and the heartbeat is the ring's one consumer, moving each receipt out and freeing
/// it off the hook, as before. A full ring refuses the newest and counts it, as the fixed queue did.
#[test]
fn the_heartbeat_takes_the_hooks_receipts_without_a_lock() {
    let pilot = include_str!("../src/runtime/p1/cpu_pilot.rs");
    for heartbeat in ["service", "next_receipt", "write_next"] {
        let f = body(pilot, heartbeat);
        assert!(!f.contains("OUTBOX_TURN") && !f.contains("OUTBOX.lock()"), "the heartbeat's {heartbeat} takes the outbox's lock:\n{f}");
    }
    ordered(body(pilot, "post"), &["OUTBOX_TURN.lock()", "OUTBOX.push(outgoing)"]);
    ordered(body(pilot, "service"), &["while write_next() {}", "OUTBOX.take_refused()"]);
    ordered(body(pilot, "next_receipt"), &["OUTBOX.pop()"]);
    let g = graph();
    let heartbeat = reachable(&g, "cpu_pilot::service");
    assert!(!heartbeat.contains("cpu_pilot::post"), "the heartbeat posts to its own outbox");
}

/// Step 5a: the inline keyboard's callback signals (`inline_keyboard::SIGNALS`) are taken only with `try_lock`, by the menu worker's
/// keyboard and by the Mii editor's (game hooks) alike: no thread ever waits on them. The keyboard lease already made the takes
/// exclusive (every take is on the lease owner's thread, inside its calls), so a `try_lock` always succeeds there; if one ever
/// failed, a callback counts a missed signal, a poll returns no new signals this pass (they wait for the next), and an open fails
/// (the lease is released).
#[test]
fn the_keyboard_signals_are_only_ever_tried() {
    let keyboard = include_str!("../src/runtime/mii/native_keyboard/inline_keyboard.rs");
    assert!(!keyboard.contains("SIGNALS.lock()"), "a blocking take of the keyboard's signals again");
    for callback in ["changed", "moved", "entered", "cancelled", "initialized", "finished"] {
        let f = body(keyboard, callback);
        assert!(f.contains("signals(") || f.contains("SIGNALS.try_lock()"), "the {callback} callback no longer tries the signals:\n{f}");
    }
    ordered(body(keyboard, "signals"), &["SIGNALS.try_lock()", "MISSED.fetch_add("]);
    ordered(&keyboard[keyboard.find("pub(crate) unsafe fn open(").unwrap()..], &["Lease::acquire()?", "SIGNALS.try_lock()", "return None"]);
    ordered(&keyboard[keyboard.find("pub(crate) unsafe fn poll(").unwrap()..], &["sdk_calc(", "SIGNALS.try_lock()"]);
}

/// Step 5c: the menu worker sleeps on a `hos_lock::Event`, not std's parker. Game hooks wake it (`worker::wake`, 21 call paths from
/// `cpu::on_frame`, the input poll, the AI epilogue): std's parker on the Skyline target is pthread's, whose `unpark` takes the
/// parker's mutex, which the parked worker holds around its condition-variable wait and after every wake, a plugin-held lock no
/// scan of this crate sees. Setting the event is an atomic swap and the arbiter's signal: it never waits. No runtime code parks.
#[test]
fn the_worker_sleeps_on_an_event_that_never_makes_a_waker_wait() {
    let runtime = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/runtime");
    let g = graph();
    let files: BTreeSet<String> = g.funcs.iter().map(|f| f.file.clone()).collect();
    for file in files {
        // The code only: a comment may name the parker it replaced.
        let text: String = std::fs::read_to_string(runtime.join(&file))
            .unwrap_or_default()
            .lines()
            .map(|line| line.split("//").next().unwrap_or(""))
            .collect::<Vec<_>>()
            .join("\n");
        for parker in ["thread::park", ".unpark()", "park_timeout("] {
            assert!(!text.contains(parker), "{file} uses std's parker ({parker})");
        }
    }
    let worker = include_str!("../src/runtime/ui/worker.rs");
    ordered(body(worker, "wake"), &["WAKE.set()"]);
    ordered(body(worker, "run"), &["WAKE.wait(Some(POLL))", "WAKE.wait(None)"]);
    assert!(worker.contains("static WAKE: hos_lock::Event"), "the worker's wake is not the event");
}

#[test]
fn held_messages_fill_existing_slots_and_fence_ready_successors() {
    let mailbox: hos_lock::Mailbox<u32, 4> = hos_lock::Mailbox::new();
    assert!(mailbox.post(10));
    assert!(mailbox.post_held(2));
    assert!(mailbox.post_held(3));
    assert!(mailbox.post(40));
    assert!(!mailbox.post(50));
    assert!(mailbox.has_held());
    let mut got = Vec::new();
    assert_eq!(mailbox.drain(|m| got.push(m)), 1);
    assert_eq!(got, [10]);
    mailbox.resolve_held(|m| {
        if *m == 2 { assert_eq!(mailbox.drain(|_| panic!("held gap was consumed")), 0); }
        *m *= 10;
    });
    assert!(!mailbox.has_held());
    assert_eq!(mailbox.drain(|m| got.push(m)), 3);
    assert_eq!(got, [10, 20, 30, 40]);
    assert!(!mailbox.has_pending());
    assert_eq!(mailbox.take_dropped(), 1);
}
