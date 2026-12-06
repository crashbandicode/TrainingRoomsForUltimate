const BRIDGE: &str = include_str!("../src/runtime/mii/mii_editor_bridge/mod.rs");
const ROSTER: &str = include_str!("../src/runtime/roster/character_roster.rs");

fn between<'a>(source: &'a str, start: &str, end: &str) -> &'a str {
    source.split_once(start).expect("start marker").1.split_once(end).expect("end marker").0
}

#[test]
fn capture_precedes_quit_and_requires_acceptance() {
    let ui = between(BRIDGE, "unsafe fn training_ui(", "unsafe fn training_state(");
    let quit = ui.find("native::request_quit(base, object)").expect("native quit");
    assert!(ui.find("character_roster::player_kind()").expect("capture player") < quit);
    assert!(ui.find("character_roster::cpu_kind()").expect("capture CPU") < quit);
    assert!(ui.contains("s.origin == Origin::Training"));
    let accepted = between(&ui[quit..], "if accepted {", "s.event(\"native_quit_requested\"");
    assert!(accepted.contains("s.return_fighters = fighters"));
}

#[test]
fn successful_reentry_alone_arms_the_roster() {
    let exiting = between(BRIDGE, "Phase::Exiting => {", "\n        _ => original!");
    let success = between(exiting, "if queued {", "\n            }");
    assert!(success.contains("character_roster::arm_editor_return(fighters)"));
    assert!(success.contains("training_stage_rotation::reenter_requested(context)"));
    assert_eq!(BRIDGE.matches("character_roster::arm_editor_return(").count(), 1);
    assert!(!between(exiting, "if !queued {", "\n            }").contains("arm_editor_return"));
}

#[test]
fn service_retries_explicit_loads_and_not_waiting_restores() {
    let service = between(ROSTER, "unsafe fn service_body(", "pub unsafe fn on_destroy(");
    let sync = service.find("role.sync_selection(fighter, live_owner(role, fighter.kind()))").expect("sync");
    let retry = service.find("retry_editor_return(role, kind)").expect("retry");
    assert!(sync < retry);
    assert!(service.contains("if !current_scope.waiting() && retry_editor_return(role, kind)"));
    let helper = between(ROSTER, "fn retry_editor_return(", "\nfn ");
    assert!(helper.contains("EDITOR_RETURN.lock().observe("));
    assert!(helper.contains("request_cpu_kind(target)"));
    assert!(helper.contains("request_player_kind(target)"));
    assert!(helper.contains("EDITOR_RETURN.lock().accepted("));
    assert!(!helper.contains("queue_request("));
    let cpu = between(ROSTER, "fn request_cpu_kind_with(", "pub fn request_practice_cpu(");
    let player = between(ROSTER, "pub fn request_player_kind(", "pub(crate) fn withdraw_direct(");
    assert!(cpu.contains("state_for(Role::Cpu).lock().pending.is_some()"));
    assert!(player.contains("request_owned_kind(Role::Player, kind, Requester::User)"));
    let owned = between(ROSTER, "fn request_owned_kind(", "pub(crate) fn withdraw_direct(");
    assert!(owned.find("state_for(role).lock().pending.is_some()").unwrap() < owned.find("queue_owned(role").unwrap());
    let scene = between(ROSTER, "pub fn scene_changed(", "\n#[inline]");
    assert!(scene.contains("EDITOR_RETURN.lock().scene_changed()"));
    assert!(service.contains("WAITING_MEMORY.lock().restore_target(role as usize)\n            .filter(|value| !value.owned && value.fighter == target) else { return; }"));
}
