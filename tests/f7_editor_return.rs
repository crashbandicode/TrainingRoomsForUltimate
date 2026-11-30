#[path = "../src/model/mii/editor_return.rs"]
mod editor_return;

use editor_return::EditorReturn;

#[test]
fn exit_restores_cpu_link_from_duck_hunt() {
    let mut policy = EditorReturn::new();
    policy.arm([Some(0), Some(2)]);
    policy.scene_changed();
    assert_eq!(policy.observe(1, 59), Some(2));
}

#[test]
fn save_restores_player_link_from_duck_hunt() {
    // Save differs from exit only inside the editor; both use this return.
    let mut policy = EditorReturn::new();
    policy.arm([Some(2), Some(0)]);
    policy.scene_changed();
    assert_eq!(policy.observe(0, 59), Some(2));
}

#[test]
fn same_fighter_needs_no_request() {
    let mut policy = EditorReturn::new();
    policy.arm([Some(2), Some(2)]);
    assert_eq!(policy.observe(0, 2), None);
    assert_eq!(policy.observe(1, 2), None);
    assert_eq!(policy.observe(0, 59), None);
    assert_eq!(policy.observe(1, 59), None);
}

#[test]
fn busy_retries_and_acceptance_consumes() {
    let mut policy = EditorReturn::new();
    policy.arm([Some(2), Some(2)]);
    for role in 0..2 {
        assert_eq!(policy.observe(role, 59), Some(2));
        assert_eq!(policy.observe(role, 59), Some(2));
        policy.accepted(role, 2);
        assert_eq!(policy.observe(role, 59), None);
    }
}

#[test]
fn scene_changes_keep_unobserved_and_drop_observed() {
    let mut policy = EditorReturn::new();
    policy.arm([Some(2), Some(2)]);
    policy.scene_changed();
    policy.scene_changed();
    assert_eq!(policy.observe(0, 59), Some(2));
    policy.scene_changed();
    assert_eq!(policy.observe(0, 59), None);
    assert_eq!(policy.observe(1, 59), Some(2));
    policy.scene_changed();
    assert_eq!(policy.observe(1, 59), None);
}

#[test]
fn unarmed_or_uncaptured_role_needs_no_request() {
    let mut policy = EditorReturn::new();
    assert_eq!(policy.observe(0, 59), None);
    assert_eq!(policy.observe(1, 59), None);
    policy.arm([None, Some(2)]);
    assert_eq!(policy.observe(0, 59), None);
    assert_eq!(policy.observe(1, 59), Some(2));
}

#[test]
fn stale_acceptance_does_not_clear_a_new_target() {
    let mut policy = EditorReturn::new();
    policy.arm([Some(2), None]);
    assert_eq!(policy.observe(0, 59), Some(2));
    policy.arm([Some(3), None]);
    policy.accepted(0, 2);
    assert_eq!(policy.observe(0, 59), Some(3));
}
