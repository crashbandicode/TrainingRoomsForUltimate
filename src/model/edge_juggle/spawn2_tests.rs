use super::*;
use crate::model::cpu::ids::{NAMES, UNRESOLVED};
use crate::model::recording::cliff_rest_refresh;

#[test]
fn spawn2_09_cliff_timer_boundaries() {
    assert_eq!(cliff_rest_refresh(true, 49), Some(200));
    assert_eq!(cliff_rest_refresh(true, 50), None);
    assert_eq!(cliff_rest_refresh(true, 200), None);
    assert_eq!(cliff_rest_refresh(false, 0), None);
    assert_eq!(cliff_rest_refresh(false, 49), None);
}

#[test]
fn spawn2_09_hang_survives_360_frames() {
    let mut rest = 360;
    for _ in 0..360 {
        rest -= 1;
        if let Some(value) = cliff_rest_refresh(true, rest) {
            rest = value;
        }
        assert!(rest > 0);
    }
}

#[test]
fn spawn2_09_recorder_and_trap_share_native_timer_helper() {
    let recorder = include_str!("../../runtime/features/recorder.rs");
    let runtime = include_str!("../../runtime/features/edge_juggle.rs");
    let helper = recorder.split_once("pub(super) unsafe fn maintain_cliff_rest(")
        .and_then(|(_, rest)| rest.split_once("\n}")).map_or("", |(body, _)| body);
    for name in ["status_kind(", "natives::get_int(", "cliff_rest_refresh(", "natives::set_int("] {
        assert!(helper.contains(name), "{name}");
    }
    assert!(recorder.contains("maintain_cliff_rest(body.accessor, &|| actor.live())"));
    assert!(runtime.contains("recorder::maintain_cliff_rest(cpu,"));
}

#[test]
fn spawn2_10_cliff_no_catch_is_named() {
    assert!(NAMES.contains(&"FIGHTER_INSTANCE_WORK_ID_INT_CLIFF_NO_CATCH_FRAME"));
}

#[test]
fn spawn2_10_only_resolved_trap_lift_clears_no_catch() {
    let id = 0x1000_0004;
    assert_eq!(trap::cliff_no_catch_write(Drill::LedgeTrap, id), Some((id, 0)));
    assert_eq!(trap::cliff_no_catch_write(Drill::LedgeTrap, UNRESOLVED), None);
    for drill in [Drill::GuardEdge, Drill::Juggler] {
        assert_eq!(trap::cliff_no_catch_write(drill, id), None);
        assert_eq!(trap::cliff_no_catch_write(drill, UNRESOLVED), None);
    }
}

#[test]
fn spawn2_10_lift_uses_the_trap_only_write() {
    let runtime = include_str!("../../runtime/features/edge_juggle.rs");
    let clear = runtime.split_once("unsafe fn clear_trap_no_catch(")
        .and_then(|(_, rest)| rest.split_once("\n}")).map_or("", |(body, _)| body);
    let lift = runtime.split_once("unsafe fn try_place(")
        .and_then(|(_, rest)| rest.split_once("\n}")).map_or("", |(body, _)| body);
    let executor = runtime.split_once("unsafe fn execute_placement_step(")
        .and_then(|(_, rest)| rest.split_once("\n    }\n")).map_or("", |(body, _)| body);
    let placement = lift.find("placement::lift_for(").expect("lift");
    let decision = lift.find("clear_trap_no_catch(").expect("trap-only clear");
    let fall = lift.find("placement::fall_for(").expect("fall");
    assert!(placement < decision && decision < fall);
    assert_eq!(lift.matches("placement::lift_for(").count(), 1);
    assert!(clear.contains("trap::cliff_no_catch_write("));
    assert!(clear.contains("natives::set_int("));
    assert!(clear.contains("WORK_SET_INT_OFFSET"));
    assert_eq!(executor.matches("try_place(").count(), 1);
    assert!(executor.contains("PlacementOptions { start: run.options, wizard, facing: run.facing }"));
}

#[test]
fn spawn2_12_wizard_and_round_use_one_step_executor() {
    let runtime = include_str!("../../runtime/features/edge_juggle.rs");
    let frame = runtime.split_once("pub unsafe fn frame(")
        .and_then(|(_, rest)| rest.split_once("\n}\n")).map_or("", |(body, _)| body);
    let executor = runtime.split_once("unsafe fn execute_placement_step(")
        .and_then(|(_, rest)| rest.split_once("\n    }\n")).map_or("", |(body, _)| body);
    let wizard = frame.split_once("if let Some(wizard) = &mut run.wizard {")
        .and_then(|(_, rest)| rest.split_once("\n    if pair_live() && preview.take()"))
        .map_or("", |(body, _)| body);
    let round = frame.split_once("if run.rounds.phase == Phase::Place {")
        .and_then(|(_, rest)| rest.split_once("\n    } else {"))
        .map_or("", |(body, _)| body);
    assert_eq!(frame.matches("execute_placement_step(").count(), 3);
    assert_eq!(wizard.matches("execute_placement_step(").count(), 1);
    assert!(wizard.contains("point, true, &pair_live, &sleep);"));
    assert_eq!(round.matches("execute_placement_step(").count(), 1);
    assert!(round.contains("point, false, &pair_live, &sleep);"));
    assert_eq!(frame.matches("run.placement.action(").count(), 1);
    assert!(!wizard.contains("run.placement.action("));
    assert!(!round.contains("run.placement.action("));
    assert!(executor.contains("run.placement.action("));
    for action in ["RestartPlacement", "ResetResources", "PlaceStart", "Reach",
                   "AwaitNativeWait", "RequestFall", "HoldStart"] {
        assert!(executor.contains(&format!("PlacementAction::{action}")), "{action}");
    }
}
