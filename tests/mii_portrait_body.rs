#[path = "../src/model/mii_root/mii_hud_portrait_policy.rs"]
#[allow(dead_code)]
mod policy;

use policy::{portrait_body_offstage, PORTRAIT_BODY_Z};

fn portrait_body_armed_helper_body_is_held_offstage() {
    assert!(portrait_body_offstage(0x1000, 0x1000));
}

fn portrait_body_other_bodies_stay() {
    assert!(!portrait_body_offstage(0x1000, 0x2000));
}

fn portrait_body_nothing_armed_holds_nothing() {
    assert!(!portrait_body_offstage(0, 0));
    assert!(!portrait_body_offstage(0, 0x1000));
}

fn portrait_body_z_is_far_outside_the_stage() {
    assert!(PORTRAIT_BODY_Z.abs() >= 10_000.0);
}

#[test]
fn case_table() {
    crate::test_table::run(&[
        ("portrait_body_armed_helper_body_is_held_offstage", portrait_body_armed_helper_body_is_held_offstage as fn()),
        ("portrait_body_other_bodies_stay", portrait_body_other_bodies_stay as fn()),
        ("portrait_body_nothing_armed_holds_nothing", portrait_body_nothing_armed_holds_nothing as fn()),
        ("portrait_body_z_is_far_outside_the_stage", portrait_body_z_is_far_outside_the_stage as fn()),
    ]);
}
