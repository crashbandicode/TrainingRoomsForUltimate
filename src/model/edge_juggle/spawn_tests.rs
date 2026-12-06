use super::*;
use crate::model::cpu::counter::CounterId;
use crate::model::cpu::facts::FrameFacts;
use crate::model::cpu::ids::{C, Table};
use crate::model::cpu::role::FighterKey;
use crate::model::cpu::settings::{CpuSettings, Weights};
use crate::model::cpu::state::Cpu;
use crate::model::cpu::status::Situation;
use crate::model::crosshair::{self, Origin, PreviewAct, PREVIEW_SETTLE};
use crate::model::settings::Snapshot;

fn trap_frame() -> PlacementFrame {
    PlacementFrame { trap: true, airborne: true, fall: true, ..PlacementFrame::default() }
}

#[test]
fn spawn_01_airborne_fall_reaches_until_cliff_wait() {
    let captured_cpu = [-87.9856, -0.0867];
    assert!(captured_cpu[0] < -80.0 && captured_cpu[1] < 0.0);
    let falling = trap_frame();
    assert_eq!(Placement::Airborne.action(falling), PlacementAction::Reach);
    assert_ne!(Placement::Airborne.action(falling), PlacementAction::HoldStart);
    let catching = PlacementFrame { airborne: false, hanging: true, ..falling };
    assert_eq!(Placement::Airborne.action(catching), PlacementAction::AwaitNativeWait);
    let waiting = PlacementFrame { cliff_wait: true, ..catching };
    assert_eq!(Placement::Airborne.action(waiting), PlacementAction::HoldStart);
}

#[test]
fn spawn_02_wizard_y_restarts_from_scratch() {
    let left = [-87.9856, 0.0003];
    let right = [87.9893, 0.0003];
    assert!(!Placement::wizard_retarget(Some(left), left, true, true));
    assert!(Placement::wizard_retarget(Some(left), right, true, true));
    let placement = Placement::ResetResources;
    assert_eq!(placement.action(trap_frame()), PlacementAction::ResetResources);
    let ground = PlacementFrame { grounded: true, wait: true, ..trap_frame() };
    assert_eq!(Placement::Grounded.action(ground), PlacementAction::PlaceStart);
    assert_ne!(placement.action(trap_frame()), PlacementAction::HoldStart);
    assert!(Placement::wizard_retarget(Some(right), right, true, false));
}

#[test]
fn spawn_03_reach_exhaustion_ground_and_catch() {
    for reach_frames in 0..trap::REACH_FRAMES {
        let frame = PlacementFrame { reach_frames, ..trap_frame() };
        assert_eq!(Placement::Airborne.action(frame), PlacementAction::Reach);
    }
    let spent = PlacementFrame { reach_frames: trap::REACH_FRAMES, ..trap_frame() };
    assert_eq!(Placement::Airborne.action(spent), PlacementAction::RestartPlacement);
    let landed = PlacementFrame { airborne: false, grounded: true, ..trap_frame() };
    assert_eq!(Placement::Airborne.action(landed), PlacementAction::RestartPlacement);
    let catching = PlacementFrame { airborne: false, hanging: true, ..trap_frame() };
    assert_eq!(Placement::Airborne.action(catching), PlacementAction::AwaitNativeWait);
}

#[test]
fn spawn_04_ready_requires_hang() {
    let mut session = Session::new(Drill::LedgeTrap, None);
    session.placed();
    assert!(session.guard_trap_ready(true));
    session.advance_attempt(Observation { hanging: true, ..Observation::default() });
    assert_eq!(session.phase, Phase::Ready(59));
    assert!(!session.guard_trap_ready(false));
    assert_eq!(session.phase, Phase::Place);
    for drill in [Drill::GuardEdge, Drill::Juggler] {
        let mut other = Session::new(drill, None);
        other.placed();
        assert!(other.guard_trap_ready(false));
        assert_eq!(other.phase, Phase::Ready(drill.ready_frames()));
    }
}

#[test]
fn spawn_05_live_gate_excludes_wizard_place_ready_and_result() {
    for phase in [Phase::Place, Phase::Ready(60), Phase::Result(Outcome::Unresolved, 90), Phase::Done] {
        assert!(!phase.trap_live(Drill::LedgeTrap), "{phase:?}");
    }
    assert!(Phase::Live.trap_live(Drill::LedgeTrap));
    assert!(!Phase::Live.trap_live(Drill::GuardEdge));
    assert!(!Phase::Live.trap_live(Drill::Juggler));
}

#[test]
fn spawn_05_live_ledge_starts_with_no_old_case_delay_or_counter() {
    let mut cpu = Cpu::new(CpuSettings::from_snapshot(&Snapshot::factory()), 7);
    cpu.ids = Table::with(&[(C::StatusCliffWait, 41), (C::StatusCliffCatch, 40)]);
    let key = FighterKey::new(1, false).unwrap();
    let fighter = &mut cpu.fighters[key.index()];
    fighter.ledge.case = Some(1);
    fighter.ledge.delay = Some(99);
    let counter = fighter.counters.get(CounterId::Ledge);
    counter.frames = 47;
    counter.counting = true;
    cpu.practice_frame(key);
    let facts = FrameFacts { status: 41, situation: Situation::Cliff, ..FrameFacts::default() };
    cpu.trap_frame(key, &facts, Weights([0, 0, 1, 0, 0, 0, 0, 0, 0, 0]));
    let fighter = &cpu.fighters[key.index()];
    assert_eq!(fighter.ledge.case, Some(2));
    assert_ne!(fighter.ledge.delay, Some(99));
    assert_eq!(fighter.counters.count(CounterId::Ledge), 0);
}

#[test]
fn spawn_05_non_live_trap_term_yields_original() {
    let runtime = include_str!("../../runtime/features/cpu.rs");
    let hook = runtime.split_once("pub unsafe fn cpu_transition_term_hook(").unwrap().1;
    let hook = hook.split_once("\n}\n").unwrap().0;
    let inactive = hook.find("super::edge_juggle::trap_inactive(accessor)").expect("non-Live trap gate");
    let normal = hook.find("owner.role()").unwrap();
    assert!(inactive < normal);
    assert!(hook[inactive..normal].contains("return original;"));
}

#[test]
fn spawn_06_other_drills_keep_original_placement_table() {
    use PlacementAction::{AwaitNativeWait as W, HoldStart as H, PlaceStart as P, RequestFall as F};
    use PlacementAction::{ResetResources as S, RestartPlacement as R};
    const TABLE: [[PlacementAction; 16]; 3] = [
        [S, S, S, S, S, S, S, S, S, S, S, S, S, S, S, S],
        [R, W, R, P, R, W, R, P, R, W, R, P, R, W, R, P],
        [R, R, R, R, F, F, F, F, R, R, R, R, H, H, H, H],
    ];
    for drill in [Drill::GuardEdge, Drill::Juggler] {
        for flags in 0u16..256 {
            let frame = PlacementFrame {
                grounded: flags & 1 != 0,
                wait: flags & 2 != 0,
                airborne: flags & 4 != 0,
                fall: flags & 8 != 0,
                hanging: flags & 16 != 0,
                cliff_wait: flags & 32 != 0,
                dead_or_rebirthing: flags & 64 != 0,
                player_ko: flags & 128 != 0,
                trap: drill == Drill::LedgeTrap,
                reach_frames: trap::REACH_FRAMES,
            };
            for (i, placement) in [Placement::ResetResources, Placement::Grounded, Placement::Airborne].into_iter().enumerate() {
                let expected = if flags & 192 != 0 { R } else { TABLE[i][usize::from(flags & 15)] };
                assert_eq!(placement.action(frame), expected, "{drill:?} flags={flags:#x} state={placement:?}");
            }
        }
    }
}

#[test]
fn spawn_07_reach_pad_steers_toward_stage_and_releases_buttons() {
    let buttons = perfect::FLICK_JUMP | perfect::ATTACK | perfect::SPECIAL;
    for (toward, expected) in [(1, 1.0), (-1, -1.0)] {
        let pad = trap::reach_pad(toward, buttons).expect("reaching");
        assert_eq!(pad.stick, Some([expected, 0.0]));
        assert_eq!(pad.release, buttons & !perfect::FLICK_JUMP);
        assert_eq!(pad.press, 0);
    }
    assert_eq!(trap::reach_pad(0, buttons), None);
}

#[test]
fn spawn_08_side_jump_relifts_but_stick_steering_keeps_hold() {
    let stage = Stage::new(
        [-230.0, 230.0, 185.0, -140.0], [-160.0, 160.0, 100.0, -110.0],
        [[-80.0, 0.0], [80.0, 0.0]],
    ).unwrap();
    let mut wizard = Wizard::new(Drill::GuardEdge, stage, [0.0; 2], 100, (3, 0), None).unwrap();
    let left = wizard.setup.cpu;
    let origin = Origin { at: [0.0, 0.0], grounded: true, facing: 1.0 };
    let mut preview = None;
    for _ in 0..PREVIEW_SETTLE {
        assert_eq!(crosshair::hold_step(&mut preview, 7, false, || origin), PreviewAct::Lift);
    }
    assert_eq!(crosshair::hold_step(&mut preview, 7, false, || origin), PreviewAct::Hold);
    if wizard.set_side_default(stage, true) {
        preview.as_mut().unwrap().lift_again();
    }
    assert_ne!(wizard.setup.cpu, left);
    for _ in 0..PREVIEW_SETTLE {
        assert_eq!(crosshair::hold_step(&mut preview, 7, false, || origin), PreviewAct::Lift);
    }
    assert_eq!(crosshair::hold_step(&mut preview, 7, false, || origin), PreviewAct::Hold);
    let right = wizard.setup.cpu;
    wizard.steer(stage, &btt::Pad { stick: [1.0, 0.0], ..btt::Pad::default() });
    assert_eq!(wizard.setup.cpu[0] - right[0], 2.0);
    assert_eq!(crosshair::hold_step(&mut preview, 7, false, || origin), PreviewAct::Hold);
    let runtime = include_str!("../../runtime/features/edge_juggle.rs");
    let poll = runtime.split_once("pub unsafe fn poll(").unwrap().1.split_once("\n}\n").unwrap().0;
    assert!(poll.contains(".lift_again()"));
}

#[test]
fn spawn_09_reach_is_cleared_before_primary_frame_lock() {
    let runtime = include_str!("../../runtime/features/edge_juggle.rs");
    let frame = runtime.split_once("pub unsafe fn frame(").unwrap().1.split_once("\n}\n").unwrap().0;
    let primary = frame.find("natives::module_accessor(0).filter(").unwrap();
    let clear = frame.find("TRAP_REACH.clear_for(origin);").unwrap();
    let lock = frame.find("ENGINE.try_lock()").unwrap();
    assert!(primary < clear && clear < lock);
    let nonzero: Vec<_> = runtime.lines().filter(|line| line.contains("TRAP_REACH.post(")).collect();
    assert_eq!(nonzero.len(), 1);
    let executor = runtime.split_once("unsafe fn execute_placement_step(").unwrap().1.split_once("\n    }\n").unwrap().0;
    let reach = executor.split_once("PlacementAction::Reach => {").unwrap().1.split_once("\n            }").unwrap().0;
    assert!(reach.contains(nonzero[0].trim()));
    assert!(reach.contains("TRAP_REACH.post(&scene::PRACTICE, origin, toward as u8);"));
    assert!(runtime.contains("TRAP_REACH.peek_for(&scene::PRACTICE, origin)? as i8"));
    assert!(runtime.contains("TRAP_LIVE.post(&scene::PRACTICE, origin, u8::from("));
    assert!(runtime.contains("TRAP_LIVE.peek_for(&scene::PRACTICE, origin) == Some(1)"));
    assert!(include_str!("../../runtime/features/recorder.rs").contains("edge_juggle::reach_pad(session, buttons)"));
    let wizard = frame.split_once("if let Some(wizard) = &mut run.wizard {").unwrap().1
        .split_once("\n    if pair_live() && preview.take()").unwrap().0;
    let round = frame.split_once("if run.rounds.phase == Phase::Place {").unwrap().1
        .split_once("\n    } else {").unwrap().0;
    assert_eq!(wizard.matches("execute_placement_step(").count(), 1);
    assert!(wizard.contains("point, true, &pair_live, &sleep);"));
    assert_eq!(round.matches("execute_placement_step(").count(), 1);
    assert!(round.contains("point, false, &pair_live, &sleep);"));
}

#[test]
fn an_old_edge_pair_cannot_set_or_clear_the_next_practices_reach_or_live_phase() {
    use crate::model::scene::{Scene, session::{PracticeClock, Request}};
    let clock = PracticeClock::new();
    let reach = Request::new();
    let live = Request::new();
    let open = || {
        clock.sample(clock.observe(), Some(Scene::Training), true, true);
        clock.current().unwrap()
    };
    let first = open();
    let pair_was_live = clock.owns(first);
    let end = clock.player_destroyed().unwrap();
    reach.clear_for(first);
    live.clear_for(first);
    clock.finish(end);
    let next = open();
    assert!(pair_was_live);
    reach.post(&clock, first, (-1_i8) as u8);
    live.post(&clock, first, 1);
    assert_eq!((reach.peek_for(&clock, next), live.peek_for(&clock, next)), (None, None));
    reach.post(&clock, next, 1);
    live.post(&clock, next, 1);
    reach.post(&clock, first, (-1_i8) as u8);
    live.post(&clock, first, 0);
    reach.clear_for(first);
    live.clear_for(first);
    assert_eq!((reach.peek_for(&clock, first), live.peek_for(&clock, first)), (None, None));
    assert_eq!((reach.peek_for(&clock, next), live.peek_for(&clock, next)), (Some(1), Some(1)));
    reach.clear_for(next);
    assert_eq!((reach.peek_for(&clock, next), live.peek_for(&clock, next)), (None, Some(1)));
}
