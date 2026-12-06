//! SPEC-state-01 §5: the save / load machine, the placement rules and the hook predicates (host tests;
//! the planned names are the spec's §9 rows).

use crate::model;

use model::cpu::rng::Rng;
use model::cpu::settings::Weights;
use model::state::file::SLOTS;
use model::state::hooks::{self, DeathParam};
use model::state::machine::{Cut, Done, FrameIn, Machine, Out, Placing, Request, Role, SituationIds, StatusNow, PLACE_LIMIT};
use model::state::place;
use model::state::record::{Marker, SavedState};
use model::state::refused::{Action, Refused};
use model::state::settings::{DamageMode, Mirroring, StateSettings};

const SITUATIONS: SituationIds = SituationIds { ground: 0, air: 2, cliff: 1 };
const GROUND: i32 = 0;
const AIR: i32 = 2;
const CLIFF: i32 = 1;

fn cut(out: &Out) -> Option<Cut> { out.cut }

fn input(entry: i32) -> FrameIn {
    FrameIn {
        entry,
        nana: false,
        popo: false,
        kind: 7,
        dead: false,
        status: StatusNow::Other,
        prev_rebirth: false,
        standby: false,
        stage_id: 0x40,
        situation: SITUATIONS,
        save_chord: false,
        load_chord: false,
        suspend_autoload: false,
        kirby: false,
        pokemon: false,
        buffable: false,
    }
}

fn rng() -> Rng {
    Rng::new(7)
}

fn machine_with(player: SavedState, cpu: SavedState, slot: usize) -> Machine {
    let mut machine = Machine::default();
    machine.file.player[slot] = player;
    machine.file.cpu[slot] = cpu;
    machine
}

fn saved(x: f32, y: f32, lr: f32, situation: i32, kind: i32) -> SavedState {
    SavedState { x, y, lr, situation_kind: situation, fighter_kind: kind, percent: 42.0, ..SavedState::never_saved() }
}

/// A machine whose slot 0 holds a save. A never-saved slot is "nothing bound" and loads nothing (RECORDING.md, "Save
/// states only warp"; `an_empty_slot_loads_nothing_on_the_chord_or_a_death`), so the load mechanics are tested on this.
fn loaded() -> Machine {
    machine_with(saved(0.0, 0.0, 1.0, GROUND, 7), saved(0.0, 0.0, 1.0, GROUND, 7), 0)
}

fn settings() -> StateSettings {
    StateSettings::default()
}

/// Request a load from the player's callback.
fn request(machine: &mut Machine, settings: &StateSettings, rng: &mut Rng) -> Out {
    machine.frame(&FrameIn { load_chord: true, ..input(0) }, settings, rng)
}

/// Drive both fighters through a full load on the ground and return the outputs of the final frames.
fn run_ground_load(machine: &mut Machine, settings: &StateSettings, rng: &mut Rng) -> (Out, Out) {
    request(machine, settings, rng);
    for entry in [0, 1] {
        let kill = machine.frame(&input(entry), settings, rng);
        assert!(kill.force_dead);
    }
    // Both respawn (not dead any more): cleanup, PosMove, the handshake asks for WAIT.
    for entry in [0, 1] {
        let out = machine.frame(&input(entry), settings, rng);
        assert!(out.cleanup);
        assert_eq!(out.placing.unwrap().request, Some(Request::Wait));
        assert!(out.done.is_none());
    }
    let player = machine.frame(&FrameIn { status: StatusNow::Wait, ..input(0) }, settings, rng);
    let cpu = machine.frame(&FrameIn { status: StatusNow::Wait, ..input(1) }, settings, rng);
    (player, cpu)
}

#[test]
fn load_holds_a_placed_pair_in_wait_start() {
    use model::state::machine::StartWait;
    use model::state::record::StartState;
    let mut player = saved(10.0, 2.0, -1.0, GROUND, 7);
    player.start_state = StartState::Trip;
    let cpu = saved(-4.0, 10.0, 1.0, CLIFF, 1);
    let mut machine = machine_with(player, cpu, 0);
    let settings = StateSettings { mirroring: Mirroring::Alternate, ..settings() };
    let mut rng = rng();
    request(&mut machine, &settings, &mut rng);
    for entry in [0, 1] {
        machine.frame(&input(entry), &settings, &mut rng);
        machine.frame(&FrameIn { kind: if entry == 1 { 1 } else { 7 }, ..input(entry) }, &settings, &mut rng);
    }
    let p1 = machine.frame(&FrameIn { status: StatusNow::Wait, ..input(0) }, &settings, &mut rng);
    let cpu = machine.frame(&FrameIn { kind: 1, status: StatusNow::CliffCatch, ..input(1) }, &settings, &mut rng);
    assert_eq!(p1.placing.unwrap(), Placing { x: -10.0, y: 2.0, lr: 1.0, grounded: true, request: None });
    assert_eq!(cpu.placing.unwrap(), Placing { x: 4.0, y: 16.0, lr: -1.0, grounded: false, request: None });
    assert_eq!((machine.marker(Role::Player, 0), machine.marker(Role::Cpu, 0)), (Marker::WaitStart, Marker::WaitStart));
    assert!(machine.is_loading());
    assert!(p1.restored.is_none() && cpu.restored.is_none());
    let mut file = model::state::file::SaveFile::default();
    file.player[0].marker = Marker::WaitStart;
    let json = file.to_pretty();
    assert!(json.contains("\"state\": \"WaitStart\""));
    assert_eq!(model::state::file::SaveFile::parse(json.as_bytes()).unwrap().player[0].marker, Marker::NoAction);
    let expected = [
        StartWait { x: -10.0, y: 2.0, lr: 1.0, grounded: true, state: StartState::Trip },
        StartWait { x: 4.0, y: 16.0, lr: -1.0, grounded: false, state: StartState::Standard },
    ];
    for _ in 0..3 {
        for entry in [0, 1] {
            let out = machine.frame(&FrameIn { stage_id: 0x5f, kind: 7, ..input(entry) }, &settings, &mut rng);
            assert_eq!(out.start, Some(expected[entry as usize]));
            assert!(out.restored.is_none());
        }
    }
    machine.cancel_all();
    assert!(!machine.is_loading());
    assert_eq!((machine.marker(Role::Player, 0), machine.marker(Role::Cpu, 0)), (Marker::NoAction, Marker::NoAction));

    let mut player = saved(10.0, 2.0, -1.0, GROUND, 7);
    player.start_state = StartState::Trip;
    let mut temporary = Machine::default();
    temporary.mirror_sign = -1.0;
    assert!(temporary.begin_temporary([player, saved(3.0, 0.0, 1.0, GROUND, 7)]));
    for entry in [0, 1] {
        temporary.frame(&input(entry), &settings, &mut rng);
        temporary.frame(&input(entry), &settings, &mut rng);
        temporary.frame(&FrameIn { status: StatusNow::Wait, ..input(entry) }, &settings, &mut rng);
    }
    let out = temporary.frame(&FrameIn { status: StatusNow::Wait, ..input(0) }, &settings, &mut rng);
    assert_eq!(out.start.unwrap().x, 10.0);
    assert_eq!(temporary.restoring_record(Role::Cpu, &settings).marker, Marker::WaitStart);

    let mut popo = saved(5.0, 0.0, 1.0, GROUND, 0x4b);
    popo.start_state = StartState::Trip;
    let mut pair = machine_with(popo, saved(1.0, 0.0, 1.0, GROUND, 7), 0);
    let normal = StateSettings::default();
    request(&mut pair, &normal, &mut rng);
    pair.frame(&FrameIn { kind: 0x4b, popo: true, ..input(0) }, &normal, &mut rng);
    pair.frame(&FrameIn { kind: 0x4b, popo: true, prev_rebirth: true, ..input(0) }, &normal, &mut rng);
    let popo_frame = FrameIn { kind: 0x4b, popo: true, prev_rebirth: true, status: StatusNow::Wait, ..input(0) };
    assert!(pair.frame(&popo_frame, &normal, &mut rng).nana_next);
    assert_eq!(pair.marker(Role::Player, 0), Marker::NanaPosMove);
    let nana = FrameIn { nana: true, kind: 0x4c, status: StatusNow::Wait, ..input(0) };
    assert!(pair.frame(&nana, &normal, &mut rng).start.is_none());
    assert_eq!(pair.marker(Role::Player, 0), Marker::WaitStart);
    assert!(pair.frame(&nana, &normal, &mut rng).start.is_none());
    assert_eq!(pair.frame(&popo_frame, &normal, &mut rng).start.unwrap().x, 5.0);
}

#[test]
fn a_load_with_start_states_off_never_waits_for_a_start() {
    use model::state::record::StartState;
    for enabled in [false, true] {
        let mut cpu = saved(2.0, 0.0, -1.0, GROUND, 7);
        cpu.start_state = StartState::Trip;
        let mut machine = machine_with(saved(1.0, 0.0, 1.0, GROUND, 7), cpu, 0);
        machine.set_start_states(enabled);
        let settings = settings();
        let mut rng = rng();
        assert!(request(&mut machine, &settings, &mut rng).start.is_none());
        for entry in [0, 1] {
            assert!(machine.frame(&input(entry), &settings, &mut rng).start.is_none());
        }
        for entry in [0, 1] {
            assert!(machine.frame(&input(entry), &settings, &mut rng).start.is_none());
        }
        for entry in [0, 1] {
            let out = machine.frame(&FrameIn { status: StatusNow::Wait, ..input(entry) }, &settings, &mut rng);
            assert_eq!(out.start.map(|start| start.state),
                enabled.then_some(if entry == 0 { StartState::Standard } else { StartState::Trip }));
            assert_eq!(out.done.unwrap().next, if enabled { Marker::WaitStart } else { Marker::NoAction });
        }
        for entry in [0, 1] {
            let role = if entry == 0 { Role::Player } else { Role::Cpu };
            assert_eq!(machine.marker(role, 0), if enabled { Marker::WaitStart } else { Marker::NoAction });
            let out = machine.frame(&input(entry), &settings, &mut rng);
            if enabled {
                assert_eq!(out.start.unwrap().state, if entry == 0 { StartState::Standard } else { StartState::Trip });
            } else {
                assert!(out.start.is_none());
            }
        }
        assert_eq!(machine.is_loading(), enabled);
    }
}

#[test]
fn reloading_state_records_keeps_the_installed_start_state_capability() {
    let states = include_str!("../src/runtime/features/states.rs");
    let adopt = states.split("fn adopt_reload(").nth(1).unwrap().split("\nconst HANDOFF_SLOTS").next().unwrap();
    assert!(adopt.find("reload.machine.set_start_states(super::record_place::installed())").unwrap()
        < adopt.find("core::mem::swap(&mut s.machine, &mut reload.machine)").unwrap());
}

#[test]
fn load_waits_for_a_feature_before_wait_start() {
    use model::state::record::StartState;
    let mut player = saved(1.0, 2.0, 1.0, GROUND, 6);
    player.start_state = StartState::Trip;
    let mut machine = machine_with(player, saved(2.0, 0.0, -1.0, GROUND, 7), 0);
    let s = settings();
    let mut rng = rng();
    request(&mut machine, &s, &mut rng);
    let kirby = FrameIn { kind: 6, kirby: true, ..input(0) };
    machine.frame(&kirby, &s, &mut rng);
    machine.frame(&kirby, &s, &mut rng);
    let done = machine.frame(&FrameIn { status: StatusNow::Wait, ..kirby }, &s, &mut rng);
    assert_eq!(done.done.unwrap().next, Marker::WaitForCopyAbility);
    assert!(done.start.is_none());
    assert_eq!(machine.marker(Role::Player, 0), Marker::WaitForCopyAbility);
    assert_eq!(machine.frame(&kirby, &s, &mut rng).wait, Some(Marker::WaitForCopyAbility));
    machine.finish_wait(Role::Player);
    assert_eq!(machine.marker(Role::Player, 0), Marker::WaitStart);
    assert_eq!(machine.frame(&kirby, &s, &mut rng).start.unwrap().state, StartState::Trip);
    assert!(machine.is_loading());
}

#[test]
fn finish_start_ends_the_load_through_restored() {
    use model::state::record::StartState;
    let mut player = saved(10.0, 0.0, 1.0, GROUND, 7);
    player.start_state = StartState::Trip;
    let mut machine = machine_with(player, saved(-10.0, 0.0, -1.0, GROUND, 7), 0);
    let s = settings();
    let mut rng = rng();
    let (p1, cpu) = run_ground_load(&mut machine, &s, &mut rng);
    assert!(p1.restored.is_none() && cpu.restored.is_none());
    assert!(machine.is_loading());
    machine.finish_start();
    assert_eq!((machine.marker(Role::Player, 0), machine.marker(Role::Cpu, 0)), (Marker::NoAction, Marker::NoAction));
    assert!(!machine.is_loading());
    assert_eq!(machine.frame(&input(0), &s, &mut rng).restored, Some(false));
    assert_eq!(machine.frame(&input(1), &s, &mut rng).restored, None);
}

#[test]
fn a_load_without_a_start_state_is_unchanged() {
    let mut machine = loaded();
    let s = settings();
    let mut rng = rng();
    let request = request(&mut machine, &s, &mut rng);
    assert!(request.stop_playback && request.start.is_none());
    for entry in [0, 1] {
        let role = if entry == 0 { Role::Player } else { Role::Cpu };
        assert_eq!(machine.marker(role, 0), Marker::KillPlayer);
        let kill = machine.frame(&input(entry), &s, &mut rng);
        assert!(kill.force_dead && kill.start.is_none());
        assert_eq!(machine.marker(role, 0), Marker::WaitForAlive);
        let alive = machine.frame(&input(entry), &s, &mut rng);
        assert!(alive.cleanup && alive.start.is_none());
        assert_eq!(alive.placing.unwrap().request, Some(Request::Wait));
        assert_eq!(machine.marker(role, 0), Marker::PosMove);
        let done = machine.frame(&FrameIn { status: StatusNow::Wait, ..input(entry) }, &s, &mut rng);
        assert!(done.start.is_none());
        assert_eq!(done.done.unwrap().next, Marker::NoAction);
        assert_eq!(machine.marker(role, 0), Marker::NoAction);
        assert_eq!(done.restored, (entry == 1).then_some(false));
    }
    assert!(!machine.is_loading());
    assert!(machine.frame(&input(0), &s, &mut rng).restored.is_none());
}

#[test]
fn temporary_pair_uses_death_restore_without_mutating_any_numbered_record() {
    let mut machine = Machine::default();
    for (i, record) in machine
        .file
        .player
        .iter_mut()
        .chain(machine.file.cpu.iter_mut())
        .enumerate()
    {
        record.x = 100.0 + i as f32;
        record.mii = Some(serde_json::json!({"saved_identity": i}));
    }
    let persisted = machine.file.clone();
    machine.mirror_sign = -1.0;
    machine.random_slot = 4;
    let settings = StateSettings {
        enable: false,
        slot: 3,
        mirroring: Mirroring::Random,
        damage_player: DamageMode::Random,
        damage_cpu: DamageMode::Default,
        ..StateSettings::default()
    };
    let mut random = rng();
    assert!(machine.begin_temporary([
        saved(10.0, 2.0, 1.0, GROUND, 7),
        saved(-8.0, 3.0, -1.0, GROUND, 7)
    ]));
    assert_eq!(machine.record(Role::Player, 0), &persisted.player[0]);
    assert_eq!(machine.restoring_record(Role::Player, &settings).x, 10.0);
    assert_eq!(machine.begin_load(&settings, &mut random), Err(Refused::Temporary));
    for entry in [1, 0] {
        let out = machine.frame(
            &FrameIn {
                save_chord: true,
                load_chord: true,
                ..input(entry)
            },
            &settings,
            &mut random,
        );
        assert!(out.force_dead);
        assert!(out.capture.is_none() && out.saved_notice.is_none());
        // rc.12: neither press is silent while the setup is placed.
        assert!(matches!(out.refused, Some((_, Refused::Temporary))), "{:?}", out.refused);
        assert_eq!(machine.file, persisted);
    }
    for entry in [1, 0] {
        let out = machine.frame(
            &FrameIn {
                status: StatusNow::Wait,
                ..input(entry)
            },
            &settings,
            &mut random,
        );
        assert!(out.cleanup);
        assert_eq!(out.done.unwrap().damage, Some(42.0));
        assert_eq!(out.placing.unwrap().x, if entry == 0 { 10.0 } else { -8.0 });
        assert_eq!(out.restored, (entry == 0).then_some(false));
        assert_eq!(machine.file, persisted);
    }
    assert!(!machine.temporary_active() && !machine.is_loading());
    assert_eq!((machine.mirror_sign, machine.random_slot), (-1.0, 4));
}

#[test]
fn temporary_pair_cancellation_and_pending_save_do_not_repurpose_a_slot() {
    let mut machine = Machine::default();
    machine.file.cpu[4].marker = Marker::Save;
    let pair = || {
        [
            saved(1.0, 0.0, 1.0, GROUND, 7),
            saved(2.0, 0.0, 1.0, GROUND, 7),
        ]
    };
    assert!(!machine.begin_temporary(pair()));
    machine.file.cpu[4].marker = Marker::NoAction;
    let file = machine.file.clone();
    assert!(machine.begin_temporary(pair()));
    assert!(!machine.begin_temporary(pair()));
    machine.cancel_all();
    assert!(!machine.temporary_active() && !machine.is_loading());
    assert_eq!(machine.file, file);
    assert!(machine.begin_temporary(pair()));
}

#[test]
fn waiting_state_role_is_entry_four_and_never_a_parked_native_cpu() {
    use model::cpu::role::Scene;
    assert_eq!(Role::for_scene(Scene::Lobby, 0), Some(Role::Player));
    assert_eq!(Role::for_scene(Scene::Lobby, 4), Some(Role::Cpu));
    for entry in [1, 2, 3, 5, 6, 7, -1, 8] {
        assert_eq!(Role::for_scene(Scene::Lobby, entry), None);
    }
    assert_eq!(Role::for_scene(Scene::Training, 1), Some(Role::Cpu));
    assert_eq!(Role::for_scene(Scene::Training, 4), None);
}

/// SPEC-state-05 §5.1 step 1: the Pokemon Trainer pre-death rule is asked on KillPlayer and on every
/// WaitForAlive frame for a Pokemon only, and the trainer's switch flag is raised once it is placed.
#[test]
fn state05_pt_predeath() {
    let mut machine = loaded();
    let mut rng = rng();
    let pokemon = |entry: i32| FrameIn { pokemon: true, ..input(entry) };
    request(&mut machine, &settings(), &mut rng);
    let kill = machine.frame(&pokemon(0), &settings(), &mut rng);
    assert!(kill.pokemon_predeath && kill.force_dead);
    // Still dead: WaitForAlive repeats the rule.
    let waiting = machine.frame(&FrameIn { dead: true, ..pokemon(0) }, &settings(), &mut rng);
    assert!(waiting.pokemon_predeath && !waiting.cleanup);
    // A non-Pokemon never gets it.
    let other = machine.frame(&input(1), &settings(), &mut rng);
    assert!(!other.pokemon_predeath);
    // Respawned and in WAIT: placed, the trainer may switch, and the record waits for the switch.
    let respawned = machine.frame(&pokemon(0), &settings(), &mut rng);
    assert!(respawned.cleanup);
    let placed = machine.frame(&FrameIn { status: StatusNow::Wait, ..pokemon(0) }, &settings(), &mut rng);
    let done = placed.done.expect("placed");
    assert!(done.pokemon_switch);
    assert_eq!(done.next, Marker::WaitForPokemonSwitch);
    let wait = machine.frame(&FrameIn { status: StatusNow::Wait, ..pokemon(0) }, &settings(), &mut rng);
    assert_eq!(wait.wait, Some(Marker::WaitForPokemonSwitch));
}

#[test]
fn state01_load_request_marks_both() {
    let mut machine = loaded();
    let mut rng = rng();
    let out = request(&mut machine, &settings(), &mut rng);
    assert!(out.stop_playback);
    assert_eq!((machine.marker(Role::Player, 0), machine.marker(Role::Cpu, 0)), (Marker::KillPlayer, Marker::KillPlayer));
    assert!(machine.is_loading() && machine.is_killing());
    // Nothing else happens on the request frame, and the request is read only by a non-Nana fighter.
    assert_eq!(out.placing, None);
    let mut other = loaded();
    let nana = other.frame(&FrameIn { load_chord: true, nana: true, ..input(0) }, &settings(), &mut rng);
    assert!(!nana.stop_playback && !other.is_loading());
}

#[test]
fn state01_sequence_ground() {
    let mut machine = machine_with(saved(10.0, 0.5, -1.0, GROUND, 7), saved(-20.0, 0.0, 1.0, GROUND, 8), 0);
    let mut rng = rng();
    let (player, cpu) = run_ground_load(&mut machine, &settings(), &mut rng);
    assert_eq!(player.placing, Some(Placing { x: 10.0, y: 0.5, lr: -1.0, grounded: true, request: None }));
    assert!(player.run_hub && player.done.is_some());
    assert!(!player.done.as_ref().unwrap().reset_sound, "only the CPU plays the reset sound");
    assert!(cpu.done.as_ref().unwrap().reset_sound);
    assert_eq!(cpu.placing.unwrap().x, -20.0);
    assert!(!machine.is_loading());
    assert_eq!(machine.marker(Role::Player, 0), Marker::NoAction);
    // The recorder is told once, on the frame the second record finishes.
}

#[test]
fn state01_sequence_air() {
    let mut machine = machine_with(saved(0.0, 30.0, 1.0, AIR, 7), saved(5.0, 40.0, 1.0, AIR, 7), 0);
    let mut rng = rng();
    let s = settings();
    request(&mut machine, &s, &mut rng);
    machine.frame(&input(0), &s, &mut rng);
    let placing = machine.frame(&input(0), &s, &mut rng).placing.unwrap();
    assert_eq!((placing.grounded, placing.request), (false, Some(Request::Fall)));
    let placed = machine.frame(&FrameIn { status: StatusNow::Fall, ..input(0) }, &s, &mut rng);
    assert!(placed.done.is_some() && placed.placing.unwrap().request.is_none());
}

#[test]
fn state01_a_cliff_state_ends_in_fall_or_a_ledge_status_and_raises_by_kind() {
    let mut machine = machine_with(saved(0.0, 10.0, 1.0, CLIFF, 1), saved(0.0, 10.0, 1.0, CLIFF, 1), 0);
    let mut rng = rng();
    let s = settings();
    request(&mut machine, &s, &mut rng);
    machine.frame(&FrameIn { kind: 1, ..input(0) }, &s, &mut rng);
    let first = machine.frame(&FrameIn { kind: 1, ..input(0) }, &s, &mut rng).placing.unwrap();
    assert_eq!((first.y, first.request), (16.0, Some(Request::Fall)), "Donkey Kong is raised by 6");
    let caught = machine.frame(&FrameIn { kind: 1, status: StatusNow::CliffCatch, ..input(0) }, &s, &mut rng);
    assert!(caught.done.is_some(), "a ledge status already counts as placed");
    for (kind, raise) in [(1, 6.0), (0x2a, 6.0), (0x45, 6.0), (3, 4.0), (4, 4.0), (0x19, 4.0), (0x55, 4.0), (0xf, 2.0), (0x5b, 2.0), (0x22, 2.0), (7, 0.0)] {
        assert_eq!(place::ledge_raise(kind), raise, "kind {kind:#x}");
    }
}

#[test]
fn state01_mirror_sign_rules() {
    let mut rng = rng();
    assert_eq!(place::next_mirror_sign(Mirroring::None, -1.0, &mut rng), 1.0);
    assert_eq!(place::next_mirror_sign(Mirroring::Alternate, 1.0, &mut rng), -1.0);
    assert_eq!(place::next_mirror_sign(Mirroring::Alternate, -1.0, &mut rng), 1.0);
    let random: Vec<f32> = (0..200).map(|_| place::next_mirror_sign(Mirroring::Random, 1.0, &mut rng)).collect();
    let minus = random.iter().filter(|s| **s < 0.0).count();
    assert!((60..140).contains(&minus), "about half: {minus}");
    // Alternate flips each load; a Save resets it to +1; the placement mirrors x and lr.
    let s = StateSettings { mirroring: Mirroring::Alternate, ..settings() };
    let mut machine = machine_with(saved(10.0, 0.0, 1.0, GROUND, 7), saved(-4.0, 0.0, -1.0, GROUND, 7), 0);
    let (first, _) = run_ground_load(&mut machine, &s, &mut rng);
    assert_eq!((first.placing.unwrap().x, first.placing.unwrap().lr), (-10.0, -1.0));
    let (second, _) = run_ground_load(&mut machine, &s, &mut rng);
    assert_eq!((second.placing.unwrap().x, second.placing.unwrap().lr), (10.0, 1.0));
    machine.frame(&FrameIn { save_chord: true, ..input(0) }, &s, &mut rng);
    assert_eq!(machine.mirror_sign, 1.0);
}

#[test]
fn state01_stage_offset_table() {
    assert_eq!(place::stage_offset(0x5f), 1.195);
    assert_eq!(place::stage_offset(0x101), 1.448);
    assert_eq!(place::stage_offset(0x56), -1.053);
    assert_eq!(place::stage_offset(0x40), 0.0);
    assert_eq!(place::target_x(10.0, 1.0, 0x5f), 10.0);
    assert!((place::target_x(10.0, -1.0, 0x5f) - (-(10.0 - 1.195))).abs() < 1e-6);
    assert_eq!(place::target_x(10.0, -1.0, 0x40), -10.0);
}

#[test]
fn state01_damage_modes() {
    let mut rng = rng();
    assert_eq!(place::load_damage(DamageMode::Default, 42.0, (0, 150), &mut rng), None);
    assert_eq!(place::load_damage(DamageMode::SaveState, 42.0, (0, 150), &mut rng), Some(42.0));
    for _ in 0..200 {
        let value = place::load_damage(DamageMode::Random, 42.0, (60, 120), &mut rng).unwrap();
        assert!((30.0..=60.0).contains(&value), "{value}");
        // Either order of the stored ends gives the same range (OQ 6).
        let swapped = place::load_damage(DamageMode::Random, 42.0, (120, 60), &mut rng).unwrap();
        assert!((30.0..=60.0).contains(&swapped));
    }
    // Per role: the player's mode and range for entry 0, the CPU's for entry 1.
    let s = StateSettings {
        damage_player: DamageMode::SaveState,
        damage_cpu: DamageMode::Random,
        limits_cpu: (200, 200),
        ..settings()
    };
    let mut machine = machine_with(saved(0.0, 0.0, 1.0, GROUND, 7), saved(0.0, 0.0, 1.0, GROUND, 7), 0);
    let (player, cpu) = run_ground_load(&mut machine, &s, &mut rng);
    assert_eq!(player.done.unwrap().damage, Some(42.0));
    assert_eq!(cpu.done.unwrap().damage, Some(100.0));
}

/// The native writer queues damage, then the game publishes the accepted change.
fn fixed_damage_load(role: Role, mode: DamageMode) {
    use model::state::buff_damage::Outcome;
    use std::cell::Cell;

    let settings = StateSettings {
        damage_player: mode,
        damage_cpu: mode,
        limits_player: (40, 50),
        limits_cpu: (60, 70),
        ..settings()
    };
    let mut machine = loaded();
    machine.file.player[0].percent = 20.0;
    machine.file.cpu[0].percent = 30.0;
    let (player, cpu) = run_ground_load(&mut machine, &settings, &mut rng());
    let (placement, range) = match role {
        Role::Player => (player, 20.0..=25.0),
        Role::Cpu => (cpu, 30.0..=35.0),
    };
    let target = placement.done.unwrap().damage.unwrap();
    if mode == DamageMode::SaveState {
        assert_eq!(target, *range.start());
    } else {
        assert!(range.contains(&target), "{role:?}: {target}");
    }
    for fixed in [false, true] {
        let second_lock = Cell::new(fixed);
        let pending = Cell::new(None);
        Outcome::Unchanged.damage_write(Some(target)).unwrap().apply(
            || Some((|| second_lock.get(), |locked| second_lock.set(locked))),
            |value| pending.set((!second_lock.get()).then_some(value)),
        );
        // Only an accepted queued change reaches the game-frame publisher (and therefore its HUD).
        assert_eq!(pending.get(), Some(target), "{role:?}, Fixed Damage {fixed}");
        assert_eq!(second_lock.get(), fixed, "{role:?}: lock after load");
    }
}

#[test]
fn fixed_damage_load_saved_player() {
    fixed_damage_load(Role::Player, DamageMode::SaveState);
}

#[test]
fn fixed_damage_load_saved_cpu() {
    fixed_damage_load(Role::Cpu, DamageMode::SaveState);
}

#[test]
fn fixed_damage_load_random_player() {
    fixed_damage_load(Role::Player, DamageMode::Random);
}

#[test]
fn fixed_damage_load_random_cpu() {
    fixed_damage_load(Role::Cpu, DamageMode::Random);
}

#[test]
fn state01_random_slot_latch() {
    let mut rng = rng();
    let s = StateSettings { randomize: Weights([0, 0, 0, 1, 0]), slot: 1, ..settings() };
    let mut machine = Machine::default();
    machine.file.player[3] = saved(1.0, 0.0, 1.0, GROUND, 7);
    machine.file.cpu[3] = saved(2.0, 0.0, 1.0, GROUND, 7);
    request(&mut machine, &s, &mut rng);
    assert_eq!(machine.random_slot, 3);
    assert_eq!(machine.marker(Role::Player, 3), Marker::KillPlayer);
    assert_eq!(machine.marker(Role::Player, 1), Marker::NoAction, "Save State Slot is not used");
    // The slot is latched: changing the menu mid-load does not move the load.
    let moved = StateSettings { slot: 4, randomize: Weights([1, 0, 0, 0, 0]), ..s };
    assert_eq!(machine.current_slot(&moved), 3);
    let out = machine.frame(&input(0), &moved, &mut rng);
    assert!(out.force_dead);
    // Idle frames draw nothing: the generator is not advanced by a frame with no request.
    let mut idle = Machine::default();
    let mut idle_rng = Rng::new(5);
    let before = idle_rng.clone();
    for _ in 0..10 {
        idle.frame(&input(0), &s, &mut idle_rng);
    }
    assert_eq!(idle_rng, before);
    // The Save chord always saves into Save State Slot, never into the random slot.
    let out = idle.frame(&FrameIn { save_chord: true, ..input(0) }, &s, &mut idle_rng);
    assert_eq!(out.saved_notice, Some(1));
}

#[test]
fn state01_autoload_on_death() {
    let mut rng = rng();
    let on = StateSettings { autoload: true, ..settings() };
    let mut machine = loaded();
    machine.frame(&input(1), &on, &mut rng);
    assert!(!machine.is_loading(), "alive: nothing");
    let out = machine.frame(&FrameIn { dead: true, ..input(1) }, &on, &mut rng);
    assert!(out.stop_playback && machine.is_loading(), "a dead CPU loads");
    assert_eq!(out.refused, None);
    let mut off = loaded();
    off.frame(&FrameIn { dead: true, ..input(0) }, &settings(), &mut rng);
    assert!(!off.is_loading(), "Auto Save States Off never loads on death");
    // A dead Nana never requests a load.
    let mut nana = loaded();
    nana.frame(&FrameIn { dead: true, nana: true, ..input(0) }, &on, &mut rng);
    assert!(!nana.is_loading());
}

#[test]
fn drill_suspends_autoload_until_stop_for_both_fighters() {
    let mut rng = rng();
    let on = StateSettings { autoload: true, ..settings() };
    let mut machine = loaded();
    for entry in [0, 1] {
        let down = FrameIn { dead: true, suspend_autoload: true, ..input(entry) };
        let out = machine.frame(&down, &on, &mut rng);
        assert!(!out.stop_playback && !machine.is_loading(), "a drill owns both placements");
    }
    let after_stop = FrameIn { dead: true, ..input(1) };
    let out = machine.frame(&after_stop, &on, &mut rng);
    assert!(out.stop_playback && machine.is_loading(), "Stop restores the saved autoload behavior");

    let mut manual = loaded();
    let load = FrameIn { load_chord: true, suspend_autoload: true, ..input(0) };
    assert!(manual.frame(&load, &on, &mut rng).stop_playback, "explicit Load stays available");
}

#[test]
fn state01_ignore_request_mid_load() {
    let mut rng = rng();
    let s = StateSettings { mirroring: Mirroring::Alternate, ..settings() };
    let mut machine = loaded();
    assert!(request(&mut machine, &s, &mut rng).stop_playback);
    let sign = machine.mirror_sign;
    let again = request(&mut machine, &s, &mut rng);
    assert!(!again.stop_playback, "ignored");
    assert_eq!(again.refused, Some((Action::Load, Refused::Loading)), "and it says so (rc.12)");
    assert_eq!(machine.mirror_sign, sign, "the sign is fixed at the request");
}

#[test]
fn state01_disable_cancels() {
    let mut rng = rng();
    let mut machine = loaded();
    request(&mut machine, &settings(), &mut rng);
    machine.frame(&input(0), &settings(), &mut rng);
    assert!(machine.is_loading());
    machine.cancel_all();
    assert!(!machine.is_loading());
    assert_eq!(machine.marker(Role::Player, 0), Marker::NoAction);
    // With Enable Off the machine does nothing at all.
    let off = StateSettings { enable: false, ..settings() };
    let out = machine.frame(&FrameIn { load_chord: true, ..input(0) }, &off, &mut rng);
    assert_eq!(out, Out::default());
}

#[test]
fn state01_nana_handoff() {
    let mut rng = rng();
    let s = settings();
    let mut machine = machine_with(saved(10.0, 0.0, 1.0, GROUND, 0x4b), saved(1.0, 0.0, 1.0, GROUND, 7), 0);
    request(&mut machine, &s, &mut rng);
    machine.frame(&FrameIn { popo: true, kind: 0x4b, ..input(0) }, &s, &mut rng);
    machine.frame(&input(1), &s, &mut rng);
    // Popo out of REBIRTH: placed, then the record is handed to Nana.
    let popo = FrameIn { popo: true, kind: 0x4b, prev_rebirth: true, ..input(0) };
    machine.frame(&popo, &s, &mut rng);
    let placed = machine.frame(&FrameIn { status: StatusNow::Wait, ..popo }, &s, &mut rng);
    assert!(placed.nana_next);
    assert_eq!(machine.marker(Role::Player, 0), Marker::NanaPosMove);
    // Popo's callbacks do nothing while the marker is NanaPosMove; Nana in STANDBY waits.
    assert_eq!(machine.frame(&popo, &s, &mut rng).placing, None);
    let standby = FrameIn { nana: true, standby: true, kind: 0x4c, ..input(0) };
    assert_eq!(machine.frame(&standby, &s, &mut rng).placing, None);
    // Nana placed with the same record: no item, her kind never matches the saved Popo kind.
    let nana = FrameIn { nana: true, kind: 0x4c, status: StatusNow::Wait, ..input(0) };
    let out = machine.frame(&nana, &s, &mut rng);
    assert_eq!(out.placing.unwrap().x, 10.0);
    let done = out.done.unwrap();
    assert!(done.item.is_none() && done.charge.is_none());
    assert_eq!(machine.marker(Role::Player, 0), Marker::NoAction);
    // Nana never saves.
    let mut other = Machine::default();
    other.frame(&FrameIn { save_chord: true, ..input(0) }, &s, &mut rng);
    let nana_save = other.frame(&FrameIn { nana: true, ..input(0) }, &s, &mut rng);
    assert_eq!(nana_save.capture, None);
}

/// Solo Popo removed Nana (the runtime then reports `popo: false` for Popo, `states::nana_removed`): out of REBIRTH the load ends at
/// Popo, no `NanaPosMove` marker waits for a second body that does not exist (SPEC-state-01 §5.3 step 9).
#[test]
fn state01_solo_popo_has_no_handoff() {
    let mut rng = rng();
    let s = settings();
    let mut machine = machine_with(saved(10.0, 0.0, 1.0, GROUND, 0x4b), saved(1.0, 0.0, 1.0, GROUND, 7), 0);
    request(&mut machine, &s, &mut rng);
    machine.frame(&FrameIn { kind: 0x4b, ..input(0) }, &s, &mut rng);
    machine.frame(&input(1), &s, &mut rng);
    let solo = FrameIn { popo: false, kind: 0x4b, prev_rebirth: true, ..input(0) };
    machine.frame(&solo, &s, &mut rng);
    let placed = machine.frame(&FrameIn { status: StatusNow::Wait, ..solo }, &s, &mut rng);
    assert!(!placed.nana_next, "no second body to hand the record to");
    assert_eq!(machine.marker(Role::Player, 0), Marker::NoAction);
}

#[test]
fn state01_save_captures_into_the_save_slot_only() {
    let mut rng = rng();
    let s = StateSettings { slot: 2, ..settings() };
    let mut machine = Machine::default();
    let first = machine.frame(&FrameIn { save_chord: true, ..input(0) }, &s, &mut rng);
    assert_eq!((first.saved_notice, first.capture), (Some(2), Some(2)));
    // The CPU's own callback picks the step up from its record marker.
    let second = machine.frame(&input(1), &s, &mut rng);
    assert_eq!(second.capture, Some(2));
    let state = SavedState { x: 3.0, fighter_kind: 7, ..SavedState::never_saved() };
    assert!(!machine.capture(Role::Player, 2, state.clone()) || machine.marker(Role::Cpu, 2) != Marker::Save);
    assert!(machine.capture(Role::Cpu, 2, state), "the file is written once neither record is still Save");
    assert_eq!(machine.record(Role::Player, 2).x, 3.0);
    for slot in [0, 1, 3, 4] {
        assert_eq!(*machine.record(Role::Player, slot), SavedState::never_saved());
    }
    assert_eq!(SLOTS, 5);
}

#[test]
fn state01_playback_once() {
    let mut rng = rng();
    // The machine reports completion once, when both records are done.
    let s = settings();
    let mut machine = machine_with(saved(0.0, 0.0, 1.0, GROUND, 7), saved(0.0, 0.0, 1.0, GROUND, 7), 0);
    let (player, cpu) = run_ground_load(&mut machine, &s, &mut rng);
    // The completion reports whether the CPU was saved on the ledge.
    assert_eq!((player.restored, cpu.restored), (None, Some(false)));
    let mut ledge = machine_with(saved(0.0, 0.0, 1.0, GROUND, 7), saved(0.0, 0.0, 1.0, CLIFF, 7), 0);
    request(&mut ledge, &s, &mut rng);
    ledge.frame(&input(0), &s, &mut rng);
    ledge.frame(&input(1), &s, &mut rng);
    ledge.frame(&input(0), &s, &mut rng);
    ledge.frame(&input(1), &s, &mut rng);
    ledge.frame(&FrameIn { status: StatusNow::Wait, ..input(0) }, &s, &mut rng);
    let done = ledge.frame(&FrameIn { status: StatusNow::CliffCatch, ..input(1) }, &s, &mut rng);
    assert_eq!(done.restored, Some(true));
    let idle = machine.frame(&input(1), &s, &mut rng);
    assert_eq!(idle.restored, None, "not again");
}

#[test]
fn state01_param_overrides() {
    let off = settings();
    for (param, expected) in [
        (DeathParam::DeadRebirthWaitFrame, Some(1)),
        (DeathParam::RebirthMoveFrame, Some(0)),
        (DeathParam::RebirthWaitFrame, Some(0)),
        (DeathParam::RebirthInvincibleFrame, Some(0)),
        (DeathParam::RebirthInvincibleAddFrame, Some(0)),
        (DeathParam::RebirthMoveFrameTrainer, None),
        (DeathParam::ChangeFlyFrame, None),
    ] {
        assert_eq!(hooks::param_override(param, &off, false, true), expected, "{param:?} on a natural death, toggle Off");
    }
    assert_eq!(hooks::param_override(DeathParam::RebirthMoveFrameTrainer, &off, true, true), Some(0));
    assert_eq!(hooks::param_override(DeathParam::ChangeFlyFrame, &off, true, true), Some(0));
    assert_eq!(hooks::param_override(DeathParam::DeadRebirthWaitFrame, &off, false, false), None, "inert outside Training");
}

#[test]
fn respawn_on_platform_works_with_save_states_off() {
    // Operator 2026-11-13 (TR5): Respawn on platform works with Save States Off. Off is an instant respawn, On the game's
    // platform. Auto-load on death makes a death instant only while Save States is On: Off loads nothing.
    let off = StateSettings { enable: false, ..settings() };
    assert_eq!(hooks::param_override(DeathParam::DeadRebirthWaitFrame, &off, false, true), Some(1), "Respawn Off");
    assert_eq!(hooks::param_override(DeathParam::RebirthMoveFrame, &off, false, true), Some(0), "Respawn Off");
    let on = StateSettings { enable: false, respawn_invincibility: true, ..settings() };
    assert_eq!(hooks::param_override(DeathParam::DeadRebirthWaitFrame, &on, false, true), None, "Respawn On");
    let auto = StateSettings { enable: false, autoload: true, respawn_invincibility: true, ..settings() };
    assert_eq!(hooks::param_override(DeathParam::DeadRebirthWaitFrame, &auto, false, true), None, "nothing loads");
    assert_eq!(hooks::param_override(DeathParam::DeadRebirthWaitFrame, &off, false, false), None, "inert outside Training");
}

#[test]
fn respawn_on_reaches_state_get_param_int() {
    // Site: WorkModule::get_param_int at STATE_GET_PARAM_INT_OFFSET, hooked as
    // state_get_param_int_hook in src/runtime/features/states.rs. That hook calls
    // hooks::param_override. On leaves the game's rebirth frames (the platform path and
    // invincibility). Off forces the instant values.
    let src = include_str!("../src/runtime/features/states.rs");
    let start = src.find("fn state_get_param_int_hook").expect("state_get_param_int_hook");
    let window = &src[start.saturating_sub(120)..start + 700];
    assert!(window.contains("STATE_GET_PARAM_INT_OFFSET"), "{window}");
    assert!(window.contains("hooks::param_override"), "{window}");
    let off = settings();
    let on = StateSettings { respawn_invincibility: true, ..settings() };
    assert_eq!(hooks::param_override(DeathParam::RebirthMoveFrame, &off, false, true), Some(0));
    assert_eq!(hooks::param_override(DeathParam::RebirthInvincibleFrame, &off, false, true), Some(0));
    assert_eq!(hooks::param_override(DeathParam::RebirthMoveFrame, &on, false, true), None, "On keeps the game's platform path");
    assert_eq!(hooks::param_override(DeathParam::RebirthInvincibleFrame, &on, false, true), None, "On keeps the game's invincibility");
}

#[test]
fn state01_respawn_on_overrides_only_while_loading() {
    let on = StateSettings { respawn_invincibility: true, ..settings() };
    for param in [
        DeathParam::DeadRebirthWaitFrame,
        DeathParam::RebirthMoveFrame,
        DeathParam::RebirthWaitFrame,
        DeathParam::RebirthInvincibleFrame,
        DeathParam::RebirthInvincibleAddFrame,
    ] {
        assert_eq!(hooks::param_override(param, &on, false, true), None, "{param:?}: a natural death uses the game's own respawn");
        assert!(hooks::param_override(param, &on, true, true).is_some(), "{param:?}: a load still respawns instantly");
    }
}

#[test]
fn state01_respawn_row_greyed_with_autoload_and_load_unaffected_by_the_toggle() {
    // Auto Save States On: the stored toggle is kept but a death loads, so the respawn stays instant.
    let both = StateSettings { respawn_invincibility: true, autoload: true, ..settings() };
    assert!(hooks::instant_respawn(&both, false));
    assert_eq!(hooks::param_override(DeathParam::RebirthInvincibleFrame, &both, false, true), Some(0));
    // The toggle Off is the fork: instant, no invincibility.
    assert!(hooks::instant_respawn(&settings(), false));
}

#[test]
fn state01_suppression_predicates() {
    assert!(hooks::quake_suppressed(true) && !hooks::quake_suppressed(false));
    assert!(hooks::sound_silenced(true) && !hooks::sound_silenced(false));
    assert!(hooks::effect_hidden(true, false));
    assert!(!hooks::effect_hidden(true, true), "a buffing fighter's visuals show");
    assert!(!hooks::effect_hidden(false, false));
    assert!(hooks::score_aura_hidden(true) && !hooks::score_aura_hidden(false));
}

#[test]
fn damage_range_half_percent_is_applied_on_load() {
    use model::settings::parse;
    use serde_json::json;

    let loaded_settings = parse(&json!({
        "menu": {
            "save_damage_player": [0, 0, 1],
            "save_damage_limits_player": [12, 12, 1, 1],
            "save_damage_cpu": [0, 0, 1],
            "save_damage_limits_cpu": [12, 12, 1, 1],
        },
    }).to_string());
    assert!(loaded_settings.issues.is_empty(), "{:?}", loaded_settings.issues);
    let settings = StateSettings::from_snapshot(&loaded_settings.settings.menu);
    let (player, cpu) = run_ground_load(&mut loaded(), &settings, &mut rng());
    assert_eq!(player.done.unwrap().damage, Some(12.5));
    assert_eq!(cpu.done.unwrap().damage, Some(12.5));
}

#[test]
fn ice114_damage_cap_state_load() {
    use model::settings::parse;
    use serde_json::json;

    for percent in [151u8, 254, 255] {
        let loaded_settings = parse(&json!({
            "menu": {
                "save_damage_player": [0, 0, 1],
                "save_damage_limits_player": [percent, percent],
                "save_damage_cpu": [0, 0, 1],
                "save_damage_limits_cpu": [150, 150],
            },
        }).to_string());
        let settings = StateSettings::from_snapshot(&loaded_settings.settings.menu);
        let (player, cpu) = run_ground_load(&mut loaded(), &settings, &mut rng());
        assert_eq!(player.done.unwrap().damage, Some(f32::from(percent)), "{:?}", loaded_settings.issues);
        assert_eq!(cpu.done.unwrap().damage, Some(150.0));
    }
}

#[test]
fn state01_settings_default_and_from_the_factory_snapshot() {
    use model::settings::Snapshot;
    let factory = StateSettings::from_snapshot(&Snapshot::factory());
    assert_eq!(factory, StateSettings::default());
    assert_eq!((u32::from(factory.limits_player.1), u32::from(factory.limits_cpu.1)), (300, 300));
    assert!(!factory.respawn_invincibility, "a missing key loads Off");
    let mut snapshot = Snapshot::factory();
    snapshot.set("save_state_enable", &[0, 1]).unwrap();
    snapshot.set("save_state_autoload", &[1, 0]).unwrap();
    snapshot.set("respawn_invincibility", &[1, 0]).unwrap();
    snapshot.set("save_state_slot", &[0, 0, 1, 0, 0]).unwrap();
    snapshot.set("save_state_mirroring", &[0, 1, 0]).unwrap();
    snapshot.set("save_damage_cpu", &[0, 0, 1]).unwrap();
    snapshot.set("save_damage_limits_cpu", &[10, 20]).unwrap();
    snapshot.set("randomize_slots", &[1, 0, 0, 0, 3]).unwrap();
    let read = StateSettings::from_snapshot(&snapshot);
    assert!(!read.enable && read.autoload && read.respawn_invincibility);
    assert_eq!((read.slot, read.mirroring, read.damage_cpu), (2, Mirroring::Alternate, DamageMode::Random));
    assert_eq!((u32::from(read.limits_cpu.0), u32::from(read.limits_cpu.1)), (20, 40));
    assert_eq!(read.randomize, Weights([1, 0, 0, 0, 3]));
}

/// R2-4 (review R2): the loading fact is true from the acceptance of the load (before the first destructive
/// step) to its completion, the restore is reported to the recorder exactly once, and a cancellation clears it.
#[test]
fn r2_4_loading_is_true_from_acceptance_to_completion_and_the_restore_is_reported_once() {
    let mut rng = rng();
    let mut machine = machine_with(saved(0.0, 0.0, 1.0, GROUND, 7), saved(0.0, 0.0, 1.0, GROUND, 7), 0);
    assert!(!machine.is_loading());
    let accepted = request(&mut machine, &settings(), &mut rng);
    assert!(accepted.stop_playback, "the recorder is told to stop at acceptance");
    assert!(machine.is_loading(), "the fact is true as soon as the load is accepted");
    machine.cancel_all();
    assert!(!machine.is_loading(), "a cancellation clears it");

    let mut machine = machine_with(saved(0.0, 0.0, 1.0, GROUND, 7), saved(0.0, 0.0, 1.0, GROUND, 7), 0);
    let (player, cpu) = run_ground_load(&mut machine, &settings(), &mut rng);
    assert!(!machine.is_loading(), "complete");
    let reported = [player.restored, cpu.restored].into_iter().flatten().count();
    assert_eq!(reported, 1, "once per restore");
    for entry in [0, 1] {
        assert_eq!(machine.frame(&input(entry), &settings(), &mut rng).restored, None, "never again");
    }
}

/// RECORDING.md, "Save states only warp": "Auto-load on death only warps to the bound save. If none is bound, it does
/// nothing." The bound save is the active slot's pair (rc.6 coverage fix); with no save there, neither the Load chord
/// nor a death starts a load (Eden rc6-covrec-diag1 cov-autoload: a death still loaded with nothing bound).
#[test]
fn an_empty_slot_loads_nothing_on_the_chord_or_a_death() {
    let mut machine = Machine::default();
    let settings = StateSettings { autoload: true, ..settings() };
    let mut random = rng();
    let chord = request(&mut machine, &settings, &mut random);
    assert!(!chord.stop_playback, "the Load chord started a load of an empty slot");
    // rc.12 (no silent Load): the chord says the slot is empty; a death is not a press and says nothing.
    assert_eq!(chord.refused, Some((Action::Load, Refused::Empty)));
    assert!(!machine.is_loading());
    let death = machine.frame(&FrameIn { dead: true, ..input(0) }, &settings, &mut random);
    assert!(!death.stop_playback && !death.force_dead, "a death started a load of an empty slot");
    assert_eq!(death.refused, None, "Auto Save States on a death is not a press");
    assert!(!machine.is_loading());
    // One saved record is a save: the chord loads it.
    let mut machine = machine_with(saved(4.0, 0.0, 1.0, GROUND, 7), SavedState::never_saved(), 0);
    assert!(request(&mut machine, &settings, &mut random).stop_playback);
    assert!(machine.is_loading());
}

fn bare_done(out: &Out) {
    let done = out.done.as_ref().expect("a completed role");
    assert_eq!((done.damage, done.item, done.charge, done.steve), (None, None, None, None));
    assert!(!done.reset_sound && !done.pokemon_switch);
    assert_eq!(done.next, Marker::NoAction);
    assert!(out.placing.is_none() && !out.force_dead && !out.run_hub && !out.nana_next);
}

fn placement_death(autoload: bool) -> (Machine, Rng, StateSettings) {
    let mut machine = machine_with(saved(-337.93515, -97.01208, 1.0, AIR, 7), saved(5.0, 0.0, 1.0, GROUND, 7), 0);
    let settings = StateSettings { autoload, ..settings() };
    let mut random = rng();
    let mut outputs = vec![request(&mut machine, &settings, &mut random)];
    assert!(outputs[0].stop_playback);
    for entry in [0, 1] {
        let out = machine.frame(&input(entry), &settings, &mut random);
        assert!(out.force_dead);
        outputs.push(out);
    }
    let player = machine.frame(&input(0), &settings, &mut random);
    let placing = player.placing.expect("first alive placement");
    assert_eq!((placing.x, placing.y, placing.request), (-337.93515, -97.01208, Some(Request::Fall)));
    assert_eq!(machine.marker(Role::Player, 0), Marker::PosMove);
    outputs.push(player);
    let cpu = machine.frame(&input(1), &settings, &mut random);
    assert!(cpu.placing.is_some() && cpu.done.is_none());
    outputs.push(cpu);
    let dead = machine.frame(&FrameIn { dead: true, ..input(0) }, &settings, &mut random);
    bare_done(&dead);
    assert_eq!(cut(&dead), Some(Cut::Death));
    assert_eq!(machine.marker(Role::Player, 0), Marker::NoAction);
    outputs.push(dead);
    let cpu = machine.frame(&FrameIn { status: StatusNow::Wait, ..input(1) }, &settings, &mut random);
    assert!(cpu.done.is_some());
    outputs.push(cpu);
    assert!(!machine.is_loading());
    assert_eq!(outputs.iter().filter(|out| out.restored.is_some()).count(), 1);
    (machine, random, settings)
}

fn a_fighter_killed_while_being_placed_ends_his_load() {
    let (mut machine, mut random, settings) = placement_death(false);
    for _ in 0..8 {
        let out = machine.frame(&FrameIn { dead: true, ..input(0) }, &settings, &mut random);
        assert!(out.placing.is_none() && !out.stop_playback && out.restored.is_none());
        assert!(!machine.is_loading());
    }
}

fn a_death_that_ended_a_placement_does_not_auto_load() {
    let (mut machine, mut random, settings) = placement_death(true);
    for _ in 0..8 {
        let out = machine.frame(&FrameIn { dead: true, ..input(0) }, &settings, &mut random);
        assert!(!out.stop_playback && out.placing.is_none());
        assert!(!machine.is_loading());
    }
    let alive = machine.frame(&input(0), &settings, &mut random);
    assert!(!alive.stop_playback && !machine.is_loading());
    let later = machine.frame(&FrameIn { dead: true, ..input(0) }, &settings, &mut random);
    assert!(later.stop_playback && machine.is_loading());
}

fn a_load_into_the_blast_zone_is_one_ko_and_then_stops() {
    for autoload in [false, true] {
        let mut machine = machine_with(saved(-337.93515, -97.01208, 1.0, AIR, 7), saved(5.0, 0.0, 1.0, GROUND, 7), 0);
        let settings = StateSettings { autoload, ..settings() };
        let mut random = rng();
        assert!(request(&mut machine, &settings, &mut random).stop_playback);
        let mut dead_left = [0u8; 2];
        let mut pending_ko = [false; 2];
        let mut deaths = 0;
        let mut placements_after_ko = 0;
        for _ in 0..600 {
            for entry in [0usize, 1] {
                if dead_left[entry] == 0 && pending_ko[entry] {
                    pending_ko[entry] = false;
                    dead_left[entry] = 2;
                    if entry == 0 { deaths += 1; }
                }
                let dead = dead_left[entry] > 0;
                let out = machine.frame(&FrameIn {
                    dead, status: StatusNow::Wait, stage_id: 3, ..input(entry as i32)
                }, &settings, &mut random);
                if dead_left[entry] > 0 { dead_left[entry] -= 1; }
                if out.force_dead { dead_left[entry] = 2; }
                if let Some(placing) = out.placing {
                    if entry == 0 && deaths > 0 { placements_after_ko += 1; }
                    if placing.x.abs() > 240.0 { pending_ko[entry] = true; }
                }
            }
        }
        assert_eq!(deaths, 1, "autoload={autoload}");
        assert_eq!(placements_after_ko, 0, "autoload={autoload}");
        assert!(!machine.is_loading(), "autoload={autoload}");
    }
}

fn a_temporary_load_killed_while_placing_ends_too() {
    let mut machine = Machine::default();
    let settings = settings();
    let mut random = rng();
    assert!(machine.begin_temporary([saved(-300.0, 1.0, 1.0, AIR, 7), saved(5.0, 0.0, 1.0, GROUND, 7)]));
    for entry in [0, 1] {
        assert!(machine.frame(&input(entry), &settings, &mut random).force_dead);
    }
    assert_eq!(machine.frame(&input(0), &settings, &mut random).placing.unwrap().request, Some(Request::Fall));
    machine.frame(&input(1), &settings, &mut random);
    let dead = machine.frame(&FrameIn { dead: true, ..input(0) }, &settings, &mut random);
    bare_done(&dead);
    let cpu = machine.frame(&FrameIn { status: StatusNow::Wait, ..input(1) }, &settings, &mut random);
    assert_eq!(cpu.restored, Some(false));
    assert!(!machine.temporary_active() && !machine.is_loading());
    assert!(machine.frame(&FrameIn { dead: true, ..input(0) }, &settings, &mut random).placing.is_none());
}

#[test]
fn f8_placement_death_case_table() {
    crate::test_table::run(&[
        ("a_fighter_killed_while_being_placed_ends_his_load", a_fighter_killed_while_being_placed_ends_his_load as fn()),
        ("a_death_that_ended_a_placement_does_not_auto_load", a_death_that_ended_a_placement_does_not_auto_load as fn()),
        ("a_load_into_the_blast_zone_is_one_ko_and_then_stops", a_load_into_the_blast_zone_is_one_ko_and_then_stops as fn()),
        ("a_temporary_load_killed_while_placing_ends_too", a_temporary_load_killed_while_placing_ends_too as fn()),
    ]);
}

#[test]
fn f8_placement_cut_does_not_strand_a_paired_start() {
    use model::state::record::StartState;
    for cpu_first in [true, false] {
        let mut cpu = saved(5.0, 0.0, 1.0, GROUND, 7);
        cpu.start_state = StartState::Trip;
        let mut machine = machine_with(saved(-337.93515, -97.01208, 1.0, AIR, 7), cpu, 0);
        let s = StateSettings { autoload: true, ..settings() };
        let mut random = rng();
        assert!(request(&mut machine, &s, &mut random).stop_playback);
        for entry in [0, 1] {
            machine.frame(&input(entry), &s, &mut random);
            assert!(machine.frame(&input(entry), &s, &mut random).placing.is_some());
        }
        let cpu_ready = FrameIn { status: StatusNow::Wait, ..input(1) };
        if cpu_first {
            machine.frame(&cpu_ready, &s, &mut random);
            assert_eq!(machine.marker(Role::Cpu, 0), Marker::WaitStart);
        }
        let dead = machine.frame(&FrameIn { dead: true, ..input(0) }, &s, &mut random);
        assert_eq!(dead.cut, Some(Cut::Death));
        let next = machine.frame(&cpu_ready, &s, &mut random);
        assert!(!machine.is_loading(), "unpaired CPU left at {:?} (cpu_first={cpu_first})",
            machine.marker(Role::Cpu, 0));
        assert_eq!(u8::from(dead.restored.is_some()) + u8::from(next.restored.is_some()), 1);
        assert!(next.start.is_none());
        assert!(request(&mut machine, &s, &mut random).stop_playback);
    }
}

fn complete_cpu(machine: &mut Machine, s: &StateSettings, random: &mut Rng) {
    let kill = machine.frame(&input(1), s, random);
    assert!(kill.force_dead && kill.restored.is_none());
    let placed = machine.frame(&input(1), s, random);
    assert_eq!(placed.placing.unwrap().request, Some(Request::Wait));
    assert!(placed.restored.is_none());
    let done = machine.frame(&FrameIn { status: StatusNow::Wait, ..input(1) }, s, random);
    assert!(done.done.is_some() && done.restored.is_none());
}

fn start_stalled(machine: &mut Machine, s: &StateSettings, random: &mut Rng, temporary: bool) {
    if temporary {
        assert!(machine.begin_temporary([saved(0.0, 0.0, 1.0, GROUND, 7), saved(0.0, 0.0, 1.0, GROUND, 7)]));
    } else {
        let out = request(machine, s, random);
        assert!(out.stop_playback && out.restored.is_none());
    }
    complete_cpu(machine, s, random);
    let kill = machine.frame(&input(0), s, random);
    assert!(kill.force_dead && kill.restored.is_none());
    assert_eq!(cut(&kill), None);
}

fn finish_stalled(machine: &mut Machine, s: &StateSettings, random: &mut Rng) {
    for frame in 2..PLACE_LIMIT {
        let out = machine.frame(&input(0), s, random);
        assert_eq!(out.placing.unwrap().request, Some(Request::Wait), "placement frame {frame}");
        assert!(out.done.is_none() && out.restored.is_none());
        assert_eq!(cut(&out), None);
    }
    let out = machine.frame(&input(0), s, random);
    bare_done(&out);
    assert_eq!(cut(&out), Some(Cut::Timeout));
    assert_eq!(machine.marker(Role::Player, 0), Marker::NoAction);
    assert_eq!(out.restored, Some(false));
    assert!(!machine.is_loading());
}

fn a_placement_that_never_completes_ends_at_the_limit() {
    for autoload in [false, true] {
        let mut machine = loaded();
        let s = StateSettings { autoload, ..settings() };
        let mut random = rng();
        start_stalled(&mut machine, &s, &mut random, false);
        finish_stalled(&mut machine, &s, &mut random);
        for _ in 0..8 {
            let out = machine.frame(&input(0), &s, &mut random);
            assert!(out.placing.is_none() && !out.stop_playback && out.restored.is_none());
            assert_eq!(cut(&out), None);
            assert!(!machine.is_loading());
        }
    }
}

fn a_fighter_who_never_comes_back_ends_at_the_limit() {
    let mut machine = loaded();
    let s = StateSettings { autoload: true, ..settings() };
    let mut random = rng();
    assert!(request(&mut machine, &s, &mut random).stop_playback);
    complete_cpu(&mut machine, &s, &mut random);
    assert!(machine.frame(&input(0), &s, &mut random).force_dead);
    let dead = FrameIn { dead: true, ..input(0) };
    for _ in 2..PLACE_LIMIT {
        let out = machine.frame(&dead, &s, &mut random);
        assert!(out.placing.is_none() && out.done.is_none() && out.restored.is_none());
        assert_eq!(cut(&out), None);
        assert_eq!(machine.marker(Role::Player, 0), Marker::WaitForAlive);
    }
    let out = machine.frame(&dead, &s, &mut random);
    bare_done(&out);
    assert_eq!(cut(&out), Some(Cut::Timeout));
    assert_eq!(out.restored, Some(false));
    assert!(!machine.is_loading());
    for _ in 0..8 {
        let out = machine.frame(&dead, &s, &mut random);
        assert!(!out.stop_playback && out.placing.is_none() && out.restored.is_none());
        assert!(!machine.is_loading());
    }
    assert!(!machine.frame(&input(0), &s, &mut random).stop_playback);
    assert!(machine.frame(&dead, &s, &mut random).stop_playback);
    assert!(machine.is_loading());
}

fn nana_who_is_never_placed_ends_at_the_limit() {
    let mut machine = machine_with(saved(0.0, 0.0, 1.0, GROUND, 0x4b), saved(0.0, 0.0, 1.0, GROUND, 7), 0);
    let s = settings();
    let mut random = rng();
    assert!(request(&mut machine, &s, &mut random).stop_playback);
    complete_cpu(&mut machine, &s, &mut random);
    let popo = FrameIn { popo: true, kind: 0x4b, prev_rebirth: true, ..input(0) };
    assert!(machine.frame(&popo, &s, &mut random).force_dead);
    assert_eq!(machine.frame(&popo, &s, &mut random).placing.unwrap().request, Some(Request::Wait));
    let placed = machine.frame(&FrameIn { status: StatusNow::Wait, ..popo }, &s, &mut random);
    assert!(placed.nana_next);
    assert_eq!(cut(&placed), None);
    assert_eq!(machine.marker(Role::Player, 0), Marker::NanaPosMove);
    let nana = FrameIn { nana: true, standby: true, kind: 0x4c, ..input(0) };
    for _ in 4..PLACE_LIMIT {
        for _ in 0..3 {
            let out = machine.frame(&nana, &s, &mut random);
            assert!(out.placing.is_none() && out.done.is_none());
            assert_eq!(cut(&out), None);
        }
        let out = machine.frame(&popo, &s, &mut random);
        assert!(out.placing.is_none() && out.done.is_none());
        assert_eq!(cut(&out), None);
    }
    let out = machine.frame(&popo, &s, &mut random);
    bare_done(&out);
    assert_eq!(cut(&out), Some(Cut::Timeout));
    assert_eq!(out.restored, Some(false));
    assert!(!machine.is_loading());
    let out = machine.frame(&FrameIn { standby: false, ..nana }, &s, &mut random);
    assert!(out.placing.is_none() && out.restored.is_none());
}

fn expected_placing(request: Option<Request>) -> Placing {
    Placing { x: 0.0, y: 0.0, lr: 1.0, grounded: true, request }
}

fn expected_done(cpu: bool, nana: bool, pokemon: bool) -> Done {
    Done {
        damage: None,
        item: None,
        charge: (!nana).then_some(model::state::record::Charge::default()),
        steve: Some(model::state::record::Steve::START),
        reset_sound: cpu,
        next: if pokemon { Marker::WaitForPokemonSwitch } else { Marker::NoAction },
        pokemon_switch: pokemon,
    }
}

fn unchanged(out: Out, expected: Out) {
    assert_eq!(cut(&out), None);
    assert_eq!(out, expected);
}

fn a_normal_load_is_untouched_by_the_limit() {
    for mode in 0..3 {
        let ice = mode == 1;
        let pokemon = mode == 2;
        let kind = if ice { 0x4b } else { 7 };
        let mut machine = machine_with(saved(0.0, 0.0, 1.0, GROUND, kind), saved(0.0, 0.0, 1.0, GROUND, 7), 0);
        let s = settings();
        let mut random = rng();
        let p1 = FrameIn { kind, popo: ice, prev_rebirth: ice, pokemon, ..input(0) };
        unchanged(request(&mut machine, &s, &mut random), Out { stop_playback: true, ..Out::default() });
        unchanged(machine.frame(&p1, &s, &mut random),
                  Out { force_dead: true, pokemon_predeath: pokemon, ..Out::default() });
        unchanged(machine.frame(&input(1), &s, &mut random), Out { force_dead: true, ..Out::default() });
        unchanged(machine.frame(&p1, &s, &mut random),
                  Out { cleanup: true, pokemon_predeath: pokemon, placing: Some(expected_placing(Some(Request::Wait))),
                        run_hub: true, ..Out::default() });
        unchanged(machine.frame(&input(1), &s, &mut random),
                  Out { cleanup: true, placing: Some(expected_placing(Some(Request::Wait))), run_hub: true, ..Out::default() });
        unchanged(machine.frame(&FrameIn { status: StatusNow::Wait, ..p1 }, &s, &mut random),
                  Out { placing: Some(expected_placing(None)), run_hub: true, done: Some(expected_done(false, false, pokemon)),
                        nana_next: ice, ..Out::default() });
        unchanged(machine.frame(&FrameIn { status: StatusNow::Wait, ..input(1) }, &s, &mut random),
                  Out { placing: Some(expected_placing(None)), run_hub: true, done: Some(expected_done(true, false, false)),
                        restored: if mode == 0 { Some(false) } else { None }, ..Out::default() });
        if ice {
            let nana = FrameIn { nana: true, kind: 0x4c, status: StatusNow::Wait, ..input(0) };
            unchanged(machine.frame(&nana, &s, &mut random),
                      Out { placing: Some(expected_placing(None)), run_hub: true, done: Some(expected_done(false, true, false)),
                            restored: Some(false), ..Out::default() });
        } else if pokemon {
            unchanged(machine.frame(&p1, &s, &mut random), Out { wait: Some(Marker::WaitForPokemonSwitch), ..Out::default() });
            machine.finish_wait(Role::Player);
            unchanged(machine.frame(&p1, &s, &mut random), Out { restored: Some(false), ..Out::default() });
        }
        assert!(!machine.is_loading());
    }
    let mut machine = loaded();
    let s = settings();
    let mut random = rng();
    start_stalled(&mut machine, &s, &mut random, false);
    for _ in 2..PLACE_LIMIT - 1 {
        let out = machine.frame(&input(0), &s, &mut random);
        assert_eq!(out.placing.unwrap().request, Some(Request::Wait));
        assert_eq!(cut(&out), None);
    }
    let out = machine.frame(&FrameIn { status: StatusNow::Wait, ..input(0) }, &s, &mut random);
    assert!(out.done.is_some() && out.placing.is_some());
    assert_eq!(cut(&out), None);
    assert_eq!(out.restored, Some(false));
    assert!(!machine.is_loading());
}

fn the_waits_after_placement_are_not_limited() {
    for marker in [Marker::ApplyBuff, Marker::WaitForPokemonSwitch, Marker::WaitForCopyAbility, Marker::WaitStart] {
        let mut machine = loaded();
        let s = settings();
        let mut random = rng();
        assert!(request(&mut machine, &s, &mut random).stop_playback);
        complete_cpu(&mut machine, &s, &mut random);
        machine.set_marker(Role::Player, 0, marker);
        for _ in 0..600 {
            let out = machine.frame(&input(0), &s, &mut random);
            assert_eq!(cut(&out), None);
            assert!(out.done.is_none() && out.restored.is_none());
            assert_eq!(machine.marker(Role::Player, 0), marker);
            assert!(machine.is_loading());
            if marker != Marker::WaitStart { assert_eq!(out.wait, Some(marker)); }
        }
    }
}

fn a_new_load_after_a_timeout_gets_the_full_limit() {
    for temporary in [false, true] {
        let mut machine = loaded();
        let s = settings();
        let mut random = rng();
        for _ in 0..2 {
            start_stalled(&mut machine, &s, &mut random, temporary);
            finish_stalled(&mut machine, &s, &mut random);
        }
    }
}

fn a_temporary_load_that_never_completes_ends_at_the_limit() {
    let mut machine = Machine::default();
    let s = settings();
    let mut random = rng();
    start_stalled(&mut machine, &s, &mut random, true);
    finish_stalled(&mut machine, &s, &mut random);
    assert!(!machine.temporary_active());
}

#[test]
fn f8_placement_limit_case_table() {
    crate::test_table::run(&[
        ("a_placement_that_never_completes_ends_at_the_limit", a_placement_that_never_completes_ends_at_the_limit as fn()),
        ("a_fighter_who_never_comes_back_ends_at_the_limit", a_fighter_who_never_comes_back_ends_at_the_limit as fn()),
        ("nana_who_is_never_placed_ends_at_the_limit", nana_who_is_never_placed_ends_at_the_limit as fn()),
        ("a_normal_load_is_untouched_by_the_limit", a_normal_load_is_untouched_by_the_limit as fn()),
        ("the_waits_after_placement_are_not_limited", the_waits_after_placement_are_not_limited as fn()),
        ("a_new_load_after_a_timeout_gets_the_full_limit", a_new_load_after_a_timeout_gets_the_full_limit as fn()),
        ("a_temporary_load_that_never_completes_ends_at_the_limit", a_temporary_load_that_never_completes_ends_at_the_limit as fn()),
    ]);
}

#[test]
fn a_random_numbered_costume_load_waits_before_either_fighter_is_killed() {
    let player = SavedState::from_json(&serde_json::json!({"fighter_kind": 0x2b, "costume": 6}));
    let cpu = SavedState::from_json(&serde_json::json!({"fighter_kind": 0x56, "costume": 1}));
    let mut machine = machine_with(player, cpu, 3);
    machine.file.player[1] = saved(0.0, 0.0, 1.0, GROUND, 7);
    let settings = StateSettings { randomize: Weights([0, 0, 0, 1, 0]), slot: 1, ..settings() };
    let mut rng = rng();

    let asked = request(&mut machine, &settings, &mut rng);
    assert_eq!(asked.costume_slot, Some(3));
    assert_eq!(machine.random_slot, 3);
    assert!(!asked.stop_playback && !machine.is_loading());
    for role in [Role::Player, Role::Cpu] {
        assert_eq!(machine.marker(role, 3), Marker::NoAction);
    }

    let changed = StateSettings { randomize: Weights([0, 1, 0, 0, 0]), ..settings };
    assert!(machine.start_checked_load(asked.costume_slot.unwrap(), &changed, &mut rng));
    assert_eq!(machine.random_slot, 3);
    for role in [Role::Player, Role::Cpu] {
        assert_eq!(machine.marker(role, 3), Marker::KillPlayer);
        assert_eq!(machine.marker(role, 1), Marker::NoAction);
    }
}

#[test]
fn costume_restore_qualifies_both_replaced_bodies_before_placement() {
    use model::state::costume_restore::{Fighter, Restore, Step};

    let stock = [
        Fighter { entry: 17, body: 0x7001, kind: 0x2b, costume: Some(2) },
        Fighter { entry: 19, body: 0x7101, kind: 0x56, costume: Some(0) },
    ];
    let saved = [(0x2b, Some(6)), (0x56, Some(7))];
    let changed_player = Fighter { body: 0x7002, costume: Some(6), ..stock[0] };
    let changed_cpu = Fighter { body: 0x7102, costume: Some(7), ..stock[1] };

    let mut restore = Restore::new(stock, saved);
    assert_eq!(restore.step(stock), Step::Reload { role: 0, kind: 0x2b, costume: 6 });
    assert_eq!(restore.step([changed_player, stock[1]]), Step::Reload { role: 1, kind: 0x56, costume: 7 });
    let mut refused = restore;
    assert_eq!(refused.step([changed_player, stock[1]]), Step::Refused, "CPU never loaded the exact colour");
    let mut replaced = restore;
    let stale_player = Fighter { body: 0x7003, ..changed_player };
    assert_eq!(replaced.step([stale_player, changed_cpu]), Step::Refused, "P1 changed again while CPU loaded");
    assert_eq!(restore.step([changed_player, changed_cpu]), Step::Ready);
}

#[test]
fn costume_restore_preserves_kind_only_numbered_loads_and_does_not_guess_a_palette() {
    use model::state::costume_restore::{Fighter, Restore, Step};

    let live = [
        Fighter { entry: 17, body: 1, kind: 0x07, costume: None },
        Fighter { entry: 19, body: 2, kind: 0x56, costume: None },
    ];
    assert_eq!(Restore::new(live, [(0x2b, Some(6)), (0x56, None)]).step(live), Step::Ready);
    assert_eq!(Restore::new(live, [(0x07, None), (0x56, Some(0))]).step(live), Step::Refused);
}

#[test]
fn costume_restore_holds_other_loads_and_rejects_a_replaced_course_ticket() {
    use model::btt::CourseStart;

    let course = CourseStart::new();
    let old = course.queue();
    assert!(course.advance(old));
    assert!(course.advance(old + 1));
    assert!(course.advance(old + 2));
    let awaiting_costume = old + 3;
    assert_eq!(course.state(), awaiting_costume);

    let next = course.queue();
    assert_ne!(course.state(), awaiting_costume);
    course.finish(awaiting_costume);
    assert_eq!(course.state(), next);

    let states = include_str!("../src/runtime/features/states.rs");
    assert!(states.contains("if save_state_step && !costume_pending"));
    assert!(states.contains("|| !costume_pending() && !nana"));
    assert!(states.contains("course == 0 || super::btt::COURSE.state() == course"));
    assert!(states.contains("begin_numbered_costume_load(origin, slot, if course_load { ticket + 1 } else { 0 });"));
    let loading = states.split("pub fn is_loading()").nth(1).unwrap().split("\n}").next().unwrap();
    assert!(loading.contains("costume_pending() || is_placing()"));
}

#[path = "session_replay_ko.rs"]
mod session_replay_ko;
#[path = "session_replay_observers.rs"]
mod session_replay_observers;
