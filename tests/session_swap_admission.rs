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
    // The Mii owners are declared with #[path] from character_roster. The
    // call graph locates their functions but does not resolve that super:: edge.
    assert!(
        reachable
            .iter()
            .any(|&i| references(&graph.funcs[i], "recording_blocks(")),
        "{entry} can still admit a swap without checking Recording-page playback"
    );
    let rule = &graph.funcs[function(graph, "character_roster::recording_blocks")];
    assert!(references(rule, "rr_host::roster_occupied()"));
    assert!(references(rule, "rr_host::taking()"));
    assert!(references(rule, "recording_blocks_swap(owner.owns_reload(taking), occupied || taking)"));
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

#[test]
fn session_swap_admission_saved_mii_picks_check_library_playback() {
    let graph = runtime();
    let menu_close = reach(&graph, "mii_saved_alpha::menu_close");
    for owner in [
        "mii_ordinary_player::menu_close",
        "mii_ordinary_cpu::menu_close",
    ] {
        assert!(menu_close.contains(&function(&graph, owner)));
    }
    checks_recording_page_occupancy(&graph, "mii_saved_alpha::menu_close");
}

#[test]
fn session_swap_admission_preserves_owned_request_provenance() {
    let graph = runtime();
    for (function_key, owned_call) in [
        (
            "roster_requests::service",
            "request_recording_kind(false, kind, Requester::RecordingSwitch)",
        ),
        (
            "roster_requests::service",
            "request_recording_kind(true, kind, Requester::RecordingSwitch)",
        ),
        (
            "roster_requests::service",
            "request_recording_kind(ticket & ROLE_CPU == 0, kind, Requester::Clip)",
        ),
        (
            "character_roster::request_saved_costume",
            "queue_admitted_with(role, Selection::Direct(pick), false, true, Requester::SavedCostume, || setting(&MENU), || scope(role).filter(|scope| scope.session == origin))",
        ),
        (
            "mii_ordinary_cpu::request_replay_intent",
            "r.owned(Requester::RecordingSwitch)",
        ),
    ] {
        assert!(
            references(&graph.funcs[function(&graph, function_key)], owned_call),
            "{function_key} loses {owned_call}"
        );
    }
}

#[test]
fn session_swap_admission_combo_switch_is_a_user_request_from_the_asking_session() {
    let graph = runtime();
    let service = &graph.funcs[function(&graph, "roster_requests::service")];
    assert!(references(service,
        "PLAYER_REPLIED => { let queued = super::character_roster::request_player_kind(kind); REPLIES.push([stamp, u64::from(kind), u64::from(queued)]);"),
        "Combo Switch must use ordinary player roster admission and retain its reply");
    reaches_user_admission(&graph, "character_roster::request_player_kind");
    checks_recording_page_occupancy(&graph, "character_roster::queue_admitted_with");
    let after_close = &graph.funcs[function(&graph, "combos::after_close")];
    assert!(references(after_close, "Some(origin) != super::worker::menu_session()"));
    assert!(references(after_close, "generation != super::worker::input_generation()"));
    assert!(references(after_close, "request_player_kind_replied(origin, wanted.kind())"));
    let answered = &graph.funcs[function(&graph, "combos::answered")];
    assert!(references(answered, "Some(asking.origin) != super::worker::menu_session()"));
    assert!(references(answered, "self.switch_at_close = Some((asking.origin, asking.generation, asking.fighter))"));
}
