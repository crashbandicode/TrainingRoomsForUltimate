//! The native Match and Vault observers use the shared fighter wrapper. Their sample paths
//! must remain installed while the practice-only writer paths require current admission.

use crate::callgraph::{self, Func, Graph, Tok};
use std::collections::BTreeSet;
use std::path::Path;

fn runtime_graph() -> Graph {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/runtime");
    let mut graph = Graph::scan(&root, &[]);
    graph.precise_imports = true;
    graph
}

fn function(graph: &Graph, key: &str) -> usize {
    let found = graph.find(key);
    assert_eq!(found.len(), 1, "{key} must name one production function");
    found[0]
}

fn direct_call_reach(graph: &Graph, start: usize) -> BTreeSet<usize> {
    // The scanner aliases unresolved receiver methods to every implementation of the same name.
    // Keep its real qualified and bare function edges. Check observer receiver endpoints below.
    let without_methods = |source: &Func| {
        source
            .body
            .iter()
            .enumerate()
            .map(|(i, token)| {
                if i > 0 && source.body[i - 1] == Tok::Punct('.') && matches!(token, Tok::Ident(_))
                {
                    Tok::Ident("__observer_receiver_method".to_owned())
                } else {
                    token.clone()
                }
            })
            .collect()
    };
    let mut graph = graph.clone();
    for source in &mut graph.funcs {
        source.body = without_methods(source);
    }
    let mut todo = vec![start];
    let mut visited = BTreeSet::new();
    while let Some(index) = todo.pop() {
        if visited.insert(index) {
            todo.extend(graph.callees(index));
        }
    }
    visited
}

fn occurrence(source: &Func, expression: &str) -> usize {
    let tokens = callgraph::lex(expression);
    source
        .body
        .windows(tokens.len())
        .position(|window| window == tokens)
        .unwrap_or_else(|| panic!("{} lost {expression}", source.key()))
}

fn lookup<'a>(graph: &'a Graph, key: &str) -> &'a Func {
    &graph.funcs[function(graph, key)]
}

fn enclosing_blocks(source: &Func, position: usize) -> Vec<usize> {
    let mut blocks = Vec::new();
    for (at, token) in source.body[..position].iter().enumerate() {
        match token {
            Tok::Punct('{') => blocks.push(at),
            Tok::Punct('}') => {
                blocks.pop();
            }
            _ => {}
        }
    }
    blocks
}

fn unconditional(source: &Func, call: usize) {
    let unsafe_block = Tok::Ident("unsafe".to_owned());
    assert!(
        enclosing_blocks(source, call)
            .iter()
            .all(|&at| at > 0 && source.body[at - 1] == unsafe_block),
        "{} moved an observer under a conditional block",
        source.key()
    );
}

fn forbids_a_gameplay_write(path: &[String]) -> bool {
    let Some((method, module)) = path.split_last() else {
        return false;
    };
    let Some(module) = module.last() else {
        return false;
    };
    match module.as_str() {
        "StatusModule" => method.starts_with("change_status"),
        "PostureModule" => method.starts_with("set_") || method == "reverse_lr",
        "DamageModule" => matches!(method.as_str(), "add_damage" | "set_damage"),
        "ControlModule" => method.starts_with("set_") || method.starts_with("reset_"),
        "KineticModule" | "MotionModule" => ["set_", "add_", "clear_", "change_"]
            .into_iter()
            .any(|prefix| method.starts_with(prefix)),
        _ => false,
    }
}

#[test]
fn native_match_and_vault_sampling_stay_reachable_without_practice_writes() {
    let graph = runtime_graph();
    let fighter = lookup(&graph, "cpu::on_frame");
    let before = occurrence(fighter, "macros::frame_before(a0)");
    let native = occurrence(fighter, "original(a0, a1");
    let after = occurrence(fighter, "macros::frame_after(a0)");
    unconditional(fighter, before);
    unconditional(fighter, after);

    let start = direct_call_reach(&graph, function(&graph, "macros::frame_before"));
    let end = direct_call_reach(&graph, function(&graph, "macros::frame_after"));
    for key in [
        "replay_capture::before_frame",
        "live_replay::before_frame",
        "replay_capture::state",
    ] {
        assert!(
            start.contains(&function(&graph, key)),
            "native pre-frame no longer reaches {key}"
        );
    }
    for key in [
        "replay_capture::after_frame",
        "live_replay::after_frame",
        "replay_capture::observed_input",
        "replay_capture::post_vault",
    ] {
        assert!(
            end.contains(&function(&graph, key)),
            "native post-frame no longer reaches {key}"
        );
    }
    let vault = lookup(&graph, "replay_capture::after_frame");
    occurrence(vault, "VaultEvent::Sample");
    let live = lookup(&graph, "live_replay::after_frame");
    occurrence(
        live,
        "capture.pool.push(pending.key, entry, pending.tick, pending.sample)",
    );

    for key in [
        "scene::receipt",
        "states::on_fighter_frame",
        "states::apply",
        "state_natives::set_pos",
        "state_effects::set_damage",
        "natives::change_status_force",
        "named_macros::hold_panel_fighter",
        "named_macros::service_character_request",
        "recording_host::service_switch_request",
        "replay_capture::service_reload_request",
        "macros::practice_frame_after",
    ] {
        let endpoint = function(&graph, key);
        assert!(
            !start.contains(&endpoint) && !end.contains(&endpoint),
            "read-only native observer reaches {key}"
        );
    }
    for &member in start.union(&end) {
        let source = &graph.funcs[member];
        for (path, _) in Graph::references(source) {
            assert!(
                !forbids_a_gameplay_write(&path),
                "read-only native observer reaches {} in {}",
                path.join("::"),
                source.key()
            );
        }
    }
    let practice_after = occurrence(fighter, "macros::practice_frame_after(");
    assert!(before < native && native < after && after < practice_after);
}

#[test]
fn native_state_writes_are_reachable_only_after_the_state_frame_practice_guard() {
    let graph = runtime_graph();
    let fighter = direct_call_reach(&graph, function(&graph, "cpu::on_frame"));
    let state_entry = function(&graph, "states::on_fighter_frame");
    assert!(fighter.contains(&state_entry));
    occurrence(
        lookup(&graph, "scene::receipt"),
        "PRACTICE.current().filter(|s| eligible() == Some(s.scene()) && PRACTICE.owns(*s))",
    );
    occurrence(lookup(&graph, "scene::facts"), "receipt()");
    let state = &graph.funcs[state_entry];
    let facts = occurrence(state, "scene::facts()");
    let admission = "if !crate::model::scene::is_training(scene_facts)";
    let guard = occurrence(state, admission);
    let rejected_block = guard + callgraph::lex(admission).len();
    assert_eq!(state.body[rejected_block], Tok::Punct('{'));
    let capture = occurrence(state, "SAVE_REQUEST.take_if(&PRACTICE, |_| PRACTICE.owns(origin))");
    let restore = occurrence(state, "LOAD_REQUEST.take_if(&PRACTICE, |_| PRACTICE.owns(origin))");
    let named = occurrence(state, "take_named_load(origin)");
    let machine = occurrence(state, "state.machine.frame");
    let apply = occurrence(state, "apply(origin, &raw, nana, out, capture)");
    assert!(facts < guard && guard < named && guard < capture && guard < restore);
    assert!(capture < machine && restore < machine && named < machine && machine < apply);
    assert!(
        (rejected_block + 1..named).any(|at| {
            matches!(&state.body[at], Tok::Ident(word) if word == "return")
                && enclosing_blocks(state, at) == [rejected_block]
        }),
        "state frame must return directly from the rejected admission branch"
    );

    for (key, request) in [
        (
            "states::request_save",
            "SAVE_REQUEST.post(&PRACTICE, origin, 1)",
        ),
        (
            "states::request_load",
            "LOAD_REQUEST.post(&PRACTICE, origin, 1)",
        ),
    ] {
        let producer = lookup(&graph, key);
        occurrence(producer, request);
        let export = lookup(&graph, "export::request");
        let call = format!("{}(origin)", key);
        assert!(occurrence(export, "crate::runtime::scene::receipt()") < occurrence(export, &call));
    }
    let named_producer = lookup(&graph, "states::request_named_load");
    assert!(
        occurrence(named_producer, "if origin.live()")
            < occurrence(named_producer, "NAMED_LOAD.post")
    );
    let named_consumer = lookup(&graph, "states::take_named_load");
    assert!(
        occurrence(named_consumer, "origin.live()")
            < occurrence(named_consumer, "begin_temporary(origin.session, pair)")
    );

    for (key, gate) in [
        ("states::state_get_param_int_hook", "scene::receipt()"),
        ("states::state_no_star_ko_hook", "scene::is_training()"),
    ] {
        let hook = lookup(&graph, key);
        assert!(occurrence(hook, gate) < occurrence(hook, "call_original!"));
    }

    let write = direct_call_reach(&graph, state_entry);
    for key in [
        "states::apply",
        "natives::change_status_force",
        "state_natives::set_pos",
        "state_effects::set_damage",
    ] {
        assert!(
            write.contains(&function(&graph, key)),
            "state frame no longer reaches {key}"
        );
    }
}
