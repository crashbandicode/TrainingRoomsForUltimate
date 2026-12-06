use crate::callgraph::{self, Func, Graph};
use std::collections::BTreeSet;
use std::path::Path;

fn runtime() -> Graph {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/runtime");
    let mut graph = Graph::scan(&root, &[]);
    graph.precise_imports = true;
    graph
}

fn function(graph: &Graph, key: &str) -> usize {
    let matches = graph.find(key);
    assert_eq!(matches.len(), 1, "{key}");
    matches[0]
}

fn references(source: &Func, expression: &str) -> bool {
    let tokens = callgraph::lex(expression);
    source.body.windows(tokens.len()).any(|part| part == tokens)
}

fn reach(graph: &Graph, start: &str) -> BTreeSet<usize> {
    let mut visited = BTreeSet::new();
    let mut pending = vec![function(graph, start)];
    while let Some(next) = pending.pop() {
        if visited.insert(next) {
            pending.extend(graph.callees(next));
        }
    }
    visited
}

fn checks_recording_page_occupancy(graph: &Graph, entry: &str) {
    let reachable = reach(graph, entry);
    assert!(
        reachable.iter().any(|&i| {
            Graph::references(&graph.funcs[i])
                .into_iter()
                .any(|(path, _)| path.last().is_some_and(|name| name == "roster_occupied"))
        }),
        "{entry} can still admit a swap without checking Recording-page playback"
    );
    assert!(
        reachable.iter().any(|&i| {
            Graph::references(&graph.funcs[i])
                .into_iter()
                .any(|(path, _)| {
                    path.last()
                        .is_some_and(|name| name == "recording_blocks_swap")
                })
        }),
        "{entry} must apply the shared owned-reload exception"
    );
}

fn reaches_user_admission(graph: &Graph, entry: &str) {
    assert!(
        reach(graph, entry).contains(&function(graph, "character_roster::queue_admitted_with")),
        "{entry} bypasses menu-pick admission"
    );
}

#[test]
fn session_swap_admission_p1_cycle_checks_library_playback() {
    let graph = runtime();
    let mapped = &graph.funcs[function(&graph, "character_roster::handle_input")];
    assert!(references(mapped, "consume_player_cycle_request()"));
    assert!(references(mapped, "if player { Role::Player }"));
    reaches_user_admission(&graph, "roster::handle_p1_input");
    checks_recording_page_occupancy(&graph, "character_roster::queue_admitted_with");
}

#[test]
fn session_swap_admission_cpu_cycle_checks_library_playback_from_both_controllers() {
    let graph = runtime();
    let mapped = &graph.funcs[function(&graph, "character_roster::handle_input")];
    assert!(references(mapped, "consume_cpu_cycle_request()"));
    assert!(references(mapped, "else { Role::Cpu }"));
    let operator = &graph.funcs[function(&graph, "character_roster::handle_cpu_operator_input")];
    assert!(references(operator, "Role::Cpu, Selection::Cycle"));
    reaches_user_admission(&graph, "roster::handle_p1_input");
    reaches_user_admission(&graph, "roster::handle_operator_input");
    checks_recording_page_occupancy(&graph, "character_roster::queue_admitted_with");
}

#[test]
fn session_swap_admission_menu_and_live_cycle_lists_recheck_playback() {
    let graph = runtime();
    reaches_user_admission(&graph, "character_roster::menu_dispatch");
    checks_recording_page_occupancy(&graph, "character_roster::queue_admitted_with");
    let native = &graph.funcs[function(&graph, "character_roster::service_body")];
    assert!(references(native, "cycle_step("));
    // Both the numbered subset and All go through the same live resolver.
    let fixed = &graph.funcs[function(&graph, "character_roster::roster_fixed")];
    assert!(references(fixed, "cycle_members_excluding("));
    checks_recording_page_occupancy(&graph, "character_roster::service_body");
    for entry in [
        "mii_ordinary_player::service",
        "mii_ordinary_cpu::service",
        "mii_saved_alpha::service",
    ] {
        checks_recording_page_occupancy(&graph, entry);
    }
}
