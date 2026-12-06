//! Buffs refactor (DESIGN "Initialization and application"): a drill start's direct buffs. The machine's role mask, the
//! drills' hold, real-load priority and cancellation (REVIEW-astra-r2 §2), the selection seam, the passed L+R+A cause, the
//! Mac meter's entry identity, and one producer and one hold per drill start.

use crate::model;

use model::cpu::rng::Rng;
use model::lra_reset::ResetOwed;
use model::fighter_choices::CHOICES;
use model::state::machine::{FrameIn, Machine, Out, Role, SituationIds, StatusNow};
use model::state::record::{Marker, SavedState};
use model::state::refused::{Action, Refused};
use model::state::settings::{Buffs, StateSettings};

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
        situation: SituationIds { ground: 0, air: 2, cliff: 1 },
        save_chord: false,
        load_chord: false,
        suspend_autoload: false,
        kirby: false,
        pokemon: false,
        buffable: false,
    }
}

fn saved() -> SavedState {
    SavedState { fighter_kind: 7, situation_kind: 0, lr: 1.0, ..SavedState::never_saved() }
}

/// Slot 0 holds a save (a never-saved slot loads nothing).
fn loaded() -> Machine {
    let mut machine = Machine::default();
    machine.file.player[0] = saved();
    machine.file.cpu[0] = saved();
    machine
}

fn wait(machine: &mut Machine, entry: i32, s: &StateSettings, rng: &mut Rng) -> Option<Marker> {
    machine.frame(&input(entry), s, rng).wait
}

/// A real load from its acceptance to its landing on the ground; every frame's answer, in order.
fn land(machine: &mut Machine, s: &StateSettings, rng: &mut Rng) -> Vec<Out> {
    let mut outs = Vec::new();
    for _ in 0..2 {
        for entry in [0, 1] {
            outs.push(machine.frame(&input(entry), s, rng));
        }
    }
    for entry in [0, 1] {
        outs.push(machine.frame(&FrameIn { status: StatusNow::Wait, ..input(entry) }, s, rng));
    }
    outs
}

fn direct_buffs_take_no_slot_and_finish_per_role() {
    let (mut machine, s, mut rng) = (Machine::default(), StateSettings::default(), Rng::new(7));
    assert!(!machine.buff_hold());
    machine.begin_buffs(0b11);
    // The same start asked twice is one application.
    machine.begin_buffs(0b01);
    assert!(machine.buff_hold());
    assert!(!machine.is_loading() && !machine.temporary_active());
    assert_eq!(machine.frame(&input(0), &s, &mut rng), Out { wait: Some(Marker::ApplyBuff), ..Out::default() });
    // Nana takes no part; each role is serviced on its own frame.
    assert_eq!(machine.frame(&FrameIn { nana: true, ..input(0) }, &s, &mut rng), Out::default());
    assert_eq!(wait(&mut machine, 1, &s, &mut rng), Some(Marker::ApplyBuff));
    machine.finish_wait(Role::Player);
    assert!(machine.buff_hold(), "the hold lasts until the last selected role finishes");
    assert_eq!(machine.frame(&input(0), &s, &mut rng), Out::default());
    assert_eq!(wait(&mut machine, 1, &s, &mut rng), Some(Marker::ApplyBuff));
    machine.finish_wait(Role::Cpu);
    assert!(!machine.buff_hold());
    for entry in [0, 1] {
        assert_eq!(machine.frame(&input(entry), &s, &mut rng), Out::default(), "no restored hand-off for a direct start");
    }
    assert_eq!((machine.marker(Role::Player, 0), machine.marker(Role::Cpu, 0)), (Marker::NoAction, Marker::NoAction));
}

fn direct_buffs_apply_with_save_states_off() {
    let (mut machine, mut rng) = (loaded(), Rng::new(7));
    let off = StateSettings { enable: false, ..StateSettings::default() };
    machine.begin_buffs(0b01);
    // Save and Load stay off (the runtime refuses them); the direct step is serviced.
    let out = machine.frame(&FrameIn { save_chord: true, load_chord: true, ..input(0) }, &off, &mut rng);
    assert_eq!(out, Out { wait: Some(Marker::ApplyBuff), ..Out::default() });
    assert_eq!(machine.frame(&input(1), &off, &mut rng), Out::default(), "the CPU was not asked for");
    machine.finish_wait(Role::Player);
    assert!(!machine.buff_hold());
    assert!(!machine.is_loading() && !machine.save_marked());
}

fn switching_save_states_off_keeps_the_active_direct_buff() {
    let (mut machine, s, mut rng) = (loaded(), StateSettings::default(), Rng::new(7));
    machine.begin_buffs(0b01);
    let player = FrameIn { save_chord: true, ..input(0) };
    let out = machine.frame(&player, &s, &mut rng);
    assert_eq!((out.capture, out.wait), (Some(0), Some(Marker::ApplyBuff)));
    assert!(machine.save_marked());
    machine.cancel_save_states();
    assert!(!machine.save_marked() && machine.buff_hold());
    let off = StateSettings { enable: false, ..s };
    assert_eq!(wait(&mut machine, 0, &off, &mut rng), Some(Marker::ApplyBuff));
    machine.finish_wait(Role::Player);
    assert!(!machine.buff_hold());
}

fn disabled_save_states_do_not_run_numbered_admission_for_a_direct_buff() {
    let frame = body(STATES, "pub unsafe fn on_fighter_frame(", "\nfn refuse_pending(");
    let requests = body(frame, "let (save_chord, load_chord, ticket, course_load, bound_ready) = if save_state_step && !costume_pending {", "\n    } else {");
    for admission in ["SAVE_IN_FLIGHT.store(", "LOAD_REQUEST.take_if(&PRACTICE, |_| PRACTICE.owns(origin))", "apply_bound_post(origin)", "COURSE.advance(ticket)"] {
        assert!(requests.contains(admission), "{admission} belongs to the save-state gate");
    }
    assert!(at(frame, "settings.enable &= save_state_step") < at(frame, "state.machine.frame("));
    let refusal = body(STATES, "fn refuse_pending(", "\n}\n");
    assert!(refusal.contains("SAVE_REQUEST.take_if(&PRACTICE, |_| PRACTICE.owns(origin))"));
    assert!(refusal.contains("LOAD_REQUEST.take_if(&PRACTICE, |_| PRACTICE.owns(origin))"));
}

fn a_temporary_restore_takes_over_direct_buffs_with_save_states_off() {
    let (mut machine, mut rng) = (loaded(), Rng::new(7));
    let off = StateSettings { enable: false, ..StateSettings::default() };
    machine.begin_buffs(0b11);
    assert_eq!(wait(&mut machine, 0, &off, &mut rng), Some(Marker::ApplyBuff));
    assert!(machine.begin_temporary([saved(), saved()]));
    assert!(machine.is_loading() && machine.buff_hold());
    let outs = land(&mut machine, &off, &mut rng);
    assert!(outs.iter().all(|out| out.wait.is_none()));
    assert_eq!(outs.iter().filter(|out| out.restored.is_some()).count(), 1);
    assert!(!machine.is_loading() && !machine.buff_hold());
}

fn a_pending_save_defers_a_fresh_direct_step_and_keeps_both_captures() {
    let (mut machine, s, mut rng) = (Machine::default(), StateSettings::default(), Rng::new(7));
    let save = machine.frame(&FrameIn { save_chord: true, ..input(0) }, &s, &mut rng);
    assert_eq!((save.saved_notice, save.capture), (Some(0), Some(0)));
    assert!(machine.save_marked());
    assert_eq!(machine.buff_request_mask(Role::Cpu, false), 0, "a fresh step waits for the Save");
    assert!(!machine.buff_hold());
    let cpu = machine.frame(&input(1), &s, &mut rng);
    assert_eq!((cpu.capture, cpu.wait), (Some(0), None));
    machine.begin_buffs(0b11);
    assert_eq!(wait(&mut machine, 0, &s, &mut rng), Some(Marker::ApplyBuff));
}

fn a_same_frame_save_captures_both_roles_before_a_fresh_buff_steps() {
    let (mut machine, s, mut rng) = (Machine::default(), StateSettings::default(), Rng::new(7));
    let pending = 0b11;
    assert_eq!(pending & machine.buff_request_mask(Role::Player, true), 0);
    let player = machine.frame(&FrameIn { save_chord: true, ..input(0) }, &s, &mut rng);
    assert_eq!((player.capture, player.wait), (Some(0), None));
    assert_eq!(pending & machine.buff_request_mask(Role::Cpu, false), 0);
    let cpu = machine.frame(&input(1), &s, &mut rng);
    assert_eq!((cpu.capture, cpu.wait), (Some(0), None));
    let player = pending & machine.buff_request_mask(Role::Player, false);
    machine.begin_buffs(player);
    assert_eq!(wait(&mut machine, 0, &s, &mut rng), Some(Marker::ApplyBuff));
    let cpu = pending & machine.buff_request_mask(Role::Cpu, false);
    machine.begin_buffs(cpu);
    assert_eq!(wait(&mut machine, 1, &s, &mut rng), Some(Marker::ApplyBuff));
}

fn the_course_binding_preserves_direct_work_until_course_load_acceptance() {
    use model::btt::CourseStart;

    let mut machine = Machine::default();
    let (settings, mut rng) = (StateSettings::default(), Rng::new(7));
    let course = CourseStart::new();
    let queued = course.queue();
    assert!(course.advance(queued) && course.advance(queued + 1));
    machine.begin_buffs(0b11);

    assert!(!machine.setup_busy(), "standalone buffs never make the bound post busy");
    let mut bound_cpu = saved();
    bound_cpu.x = 42.0;
    assert!(machine.bind_setup(0, [saved(), bound_cpu], false, &settings, &mut rng));
    assert_eq!(wait(&mut machine, 1, &settings, &mut rng), Some(Marker::ApplyBuff));

    let synced = course.state();
    assert_eq!(synced & CourseStart::MASK, CourseStart::SYNCED);
    assert!(course.advance(synced));
    let load = machine.frame(&FrameIn { load_chord: true, ..input(0) }, &settings, &mut rng);
    assert!(load.stop_playback && machine.buff_hold() && machine.is_loading());
    let outs = land(&mut machine, &settings, &mut rng);
    assert!(outs.iter().any(|out| out.placing.is_some_and(|place| place.x == 42.0)));
    assert_eq!(outs.iter().filter_map(|out| out.restored).collect::<Vec<_>>(), [false], "the course restored its bound record exactly once");
    course.finish(synced + 1);
    assert_eq!(course.state() & CourseStart::MASK, 0);
    assert!(!machine.buff_hold());

    let frame = body(STATES, "pub unsafe fn on_fighter_frame(", "\nfn refuse_pending(");
    assert!(at(frame, "apply_bound_post(origin)") < at(frame, "!BOUND_POST.pending()"));
    assert!(at(frame, "!BOUND_POST.pending()") < at(frame, "COURSE.advance(ticket)"));
}

fn an_accepted_real_load_retires_direct_buffs_and_carries_the_hold_to_its_landing() {
    for death in [false, true] {
        let (mut machine, mut rng) = (loaded(), Rng::new(7));
        let s = StateSettings { autoload: death, ..StateSettings::default() };
        machine.begin_buffs(0b11);
        assert_eq!(wait(&mut machine, 0, &s, &mut rng), Some(Marker::ApplyBuff));
        let request = if death { FrameIn { dead: true, ..input(1) } } else { FrameIn { load_chord: true, ..input(0) } };
        assert_eq!(machine.frame(&request, &s, &mut rng), Out { stop_playback: true, ..Out::default() });
        assert!(machine.buff_hold() && machine.is_loading());
        // A request while the real load runs is covered by it.
        machine.begin_buffs(0b11);
        let outs = land(&mut machine, &s, &mut rng);
        assert!(outs.iter().all(|out| out.wait.is_none()), "no direct step during the real load");
        assert_eq!(outs.iter().filter(|out| out.restored.is_some()).count(), 1, "one restored event, the real load's");
        assert!(!machine.is_loading());
        assert!(!machine.buff_hold());
        assert_eq!(wait(&mut machine, 0, &s, &mut rng), None);
    }
}

fn an_accepted_load_releases_the_hold_when_its_final_buff_lands() {
    let (mut machine, s, mut rng) = (loaded(), StateSettings::default(), Rng::new(7));
    machine.begin_buffs(0b01);
    assert!(machine.frame(&FrameIn { load_chord: true, ..input(0) }, &s, &mut rng).stop_playback);
    for _ in 0..2 {
        for entry in [0, 1] {
            machine.frame(&input(entry), &s, &mut rng);
        }
    }
    let player = FrameIn { status: StatusNow::Wait, buffable: true, ..input(0) };
    let cpu = FrameIn { status: StatusNow::Wait, ..input(1) };
    assert_eq!(machine.frame(&player, &s, &mut rng).done.unwrap().next, Marker::ApplyBuff);
    assert!(machine.frame(&cpu, &s, &mut rng).restored.is_none());
    machine.finish_wait(Role::Player);
    assert!(!machine.is_loading() && machine.buff_hold());
    let late = machine.buff_request_mask(Role::Player, false);
    assert_eq!(late, 0b11, "the last callback can still cover a drill request");
    machine.begin_buffs(late);
    assert_eq!(machine.frame(&cpu, &s, &mut rng).restored, Some(false));
    assert!(!machine.buff_hold());
    assert_eq!(wait(&mut machine, 0, &s, &mut rng), None);
}

fn a_refused_load_keeps_the_direct_buffs() {
    let (mut machine, s, mut rng) = (Machine::default(), StateSettings::default(), Rng::new(7));
    machine.begin_buffs(0b01);
    let out = machine.frame(&FrameIn { load_chord: true, ..input(0) }, &s, &mut rng);
    assert_eq!(out.refused, Some((Action::Load, Refused::Empty)));
    assert_eq!(out.wait, Some(Marker::ApplyBuff));
    assert!(machine.buff_hold());
}

fn temporary_and_setup_restores_retire_direct_buffs_and_a_bind_does_not() {
    let (s, mut rng) = (StateSettings::default(), Rng::new(7));
    let mut machine = Machine::default();
    machine.begin_buffs(0b11);
    assert!(machine.begin_temporary([saved(), saved()]));
    assert!(machine.buff_hold());
    let outs = land(&mut machine, &s, &mut rng);
    assert!(outs.iter().all(|out| out.wait.is_none()));
    assert_eq!(outs.iter().filter(|out| out.restored.is_some()).count(), 1);
    assert!(!machine.buff_hold() && !machine.temporary_active());

    let mut machine = Machine::default();
    machine.begin_buffs(0b01);
    assert!(machine.bind_setup(1, [saved(), saved()], false, &s, &mut rng));
    assert_eq!(wait(&mut machine, 0, &s, &mut rng), Some(Marker::ApplyBuff), "bind-only keeps them");
    assert!(machine.bind_setup(2, [saved(), saved()], true, &s, &mut rng));
    let outs = land(&mut machine, &s, &mut rng);
    assert!(outs.iter().all(|out| out.wait.is_none()));
    assert_eq!(outs.iter().filter(|out| out.restored.is_some()).count(), 1);
    assert!(!machine.buff_hold());
}

fn cancellation_releases_the_hold() {
    let (s, mut rng) = (StateSettings::default(), Rng::new(7));
    let mut machine = Machine::default();
    machine.begin_buffs(0b11);
    assert!(machine.cancel_buffs());
    assert!(!machine.buff_hold() && !machine.cancel_buffs());
    assert_eq!(wait(&mut machine, 0, &s, &mut rng), None);
    machine.begin_buffs(0b10);
    machine.cancel_all();
    assert!(!machine.buff_hold());
    // A Stop while the real load that took them over runs releases the drill; the load goes on.
    let mut machine = loaded();
    machine.begin_buffs(0b11);
    machine.frame(&FrameIn { load_chord: true, ..input(0) }, &s, &mut rng);
    assert!(machine.buff_hold());
    machine.cancel_buffs();
    assert!(!machine.buff_hold() && machine.is_loading());
}

/// The seam, `Buffs::selected(role, native kind)`, on the cell table: every cell asks for its own role and its own fighter
/// only, and each fighter's kind is the roster catalog's.
fn the_selection_seam_reads_each_cell_for_its_role_and_fighter() {
    use model::state::buff::{DEFS, NONE};
    let kirby = CHOICES.iter().find(|c| c.1 == "Kirby").map(|c| c.0 as i32).unwrap();
    for d in DEFS.iter().filter(|d| d.index != NONE) {
        let kind = d.fighter as i32;
        assert!(CHOICES.iter().any(|c| c.0 as i32 == kind), "{:?} is a roster fighter", d.fighter);
        for role in 0..2 {
            let mut buffs = Buffs::default();
            assert!(!buffs.selected(role, kind), "{} Natural", d.label);
            // The first option after Natural.
            buffs.cells[role][usize::from(d.index)] = d.domain.next(0, true);
            if d.index == 42 {
                assert!(!buffs.selected(role, kind), "a gauge alone leaves Arsène Natural");
                buffs.cells[role][4] = 1;
            }
            assert!(buffs.selected(role, kind) && !buffs.selected(1 - role, kind), "{} asks for its own role", d.label);
            let others = DEFS.iter().filter(|o| o.fighter != d.fighter).all(|o| !buffs.selected(role, o.fighter as i32));
            assert!(others && !buffs.selected(role, kirby) && !buffs.selected(role, -1), "{} asks for its own fighter", d.label);
        }
    }
}

fn only_a_passed_reset_asks_for_buffs() {
    let owed = ResetOwed::new();
    assert_eq!(owed.take_cause(true, true, false, 1), Some(false), "a new scene's first CPU init: no passed reset");
    assert_eq!(owed.take_cause(true, true, false, 1), None);
    owed.owe();
    assert_eq!(owed.take_cause(false, true, false, 0), None);
    assert_eq!(owed.take_cause(true, true, false, 1), Some(true));
    owed.entry_destroyed(1);
    assert_eq!(owed.take_cause(true, true, false, 1), Some(false));
    owed.entry_destroyed(1);
    owed.owe();
    assert_eq!(owed.take_cause(true, true, false, 1), Some(true), "consumed once, with every cause");
    assert_eq!(owed.take_cause(true, true, false, 1), None);
}

fn the_mac_meter_reads_its_entry_from_the_routines_own_first_load() {
    let site = model::sites_pkg3::STATE_SITES.iter().find(|s| s.name == "state_mac_meter").unwrap();
    assert_eq!(site.offset, 0x68cda0);
    // `ldr w8, [x0]; cmp w8, #8; b.hs`: the guarded routine reads the fighter entry id at +0 and bounds it below 8.
    assert_eq!(&site.guard[20..32], &[0x08, 0x00, 0x40, 0xb9, 0x1f, 0x21, 0x00, 0x71, 0x62, 0x06, 0x00, 0x54]);
    let hook = body(STATES, "fn state_mac_meter_hook(", "\n}\n");
    assert!(hook.contains("role_of_entry((entry as *const i32).read())"));
    assert!(hook.contains("MAC_KO[") && !hook.contains("MAC_PRESENT") && !STATES.contains("KO_SELECTED"));
}

/// Online audit F1 (2026-12-02): every Buffs write to the game runs from the fighter step, behind its scene gate, which is
/// false in an online match. Work above the gate, or a new caller of a writer outside the step, would let a buff run in a
/// match; either fails here.
fn every_buff_write_runs_behind_the_fighter_steps_scene_gate() {
    let frame = body(STATES, "pub unsafe fn on_fighter_frame(", "\n}\n");
    let gate = at(frame, "if !crate::model::scene::is_training(scene_facts)");
    for work in ["unwind_buff_actor(", "retire_replaced_buff_actor(", "admit_buff_requests(", "apply(origin, &raw"] {
        assert!(gate < at(frame, work), "{work} runs above the scene gate");
    }
    // Each writer is named only by its definition and by the callers the gated step reaches.
    let count = |needle: &str| STATES.matches(needle).count();
    assert_eq!(count("apply(origin, &raw"), 1, "apply: the gated step alone");
    assert_eq!(count("apply_buff("), 2, "apply_buff: its definition and run_wait");
    assert!(body(STATES, "unsafe fn run_wait(", "\n}\n").contains("apply_buff(origin, raw, role)"));
    assert_eq!(count("run_buff("), 1, "run_buff: apply_buff alone");
    assert!(body(STATES, "unsafe fn apply_buff(", "\n}\n").contains("state_effects::run_buff("));
    assert_eq!(count("apply_damage_preset("), 3, "apply_damage_preset: its definition, finish and apply_buff");
    assert!(body(STATES, "unsafe fn finish(", "\n}\n").contains("apply_damage_preset("));
    assert!(body(STATES, "unsafe fn apply_buff(", "\n}\n").contains("apply_damage_preset("));
    assert_eq!(count("run_charge("), 2, "run_charge: finish and Kirby's copy step");
    assert!(body(STATES, "unsafe fn finish(", "\n}\n").contains("state_effects::run_charge("));
    assert!(body(STATES, "unsafe fn kirby_copy_started(", "\n}\n").contains("state_effects::run_charge("));
}
const STATES: &str = include_str!("../src/runtime/features/states.rs");

fn body<'a>(source: &'a str, start: &str, end: &str) -> &'a str {
    let after = source.split_once(start).unwrap_or_else(|| panic!("{start}")).1;
    after.split_once(end).unwrap_or_else(|| panic!("{start} .. {end}")).0
}

fn at(source: &str, needle: &str) -> usize {
    source.find(needle).unwrap_or_else(|| panic!("{needle}"))
}

fn one_producer_per_start_and_a_hold_before_each_drill_acts() {
    // Eggs-ercise and direct Tech starts arm eligible roles before publication.
    let practice = include_str!("../src/runtime/features/practice.rs");
    let start = body(practice, "pub fn start(", "\n}\n");
    assert_eq!(practice.matches("request_buffs_for(").count(), 1);
    assert!(at(start, "request_buffs_for(") < at(start, "ACTIVE.fetch_update("));
    assert!(body(practice, "pub fn stop(", "\n}\n").contains("cancel_buffs(origin)"));
    // Training's reset hub: only the passed L+R+A cause asks, once, before the drills' resets.
    let hub = include_str!("../src/runtime/features/reset_hub.rs");
    let owed = body(hub, "RESET_OWED.scope(&scene::PRACTICE, origin).take_cause(", "\n    result");
    assert_eq!(hub.matches("request_buffs_for(").count(), 1);
    assert!(owed.contains("if passed") && at(owed, "request_buffs_for(") < at(owed, "session::reset("));
    let dispatch = body(include_str!("../src/runtime/features/session.rs"), "pub(crate) fn reset(", "\n}");
    assert!(dispatch.contains("hitbox::eggs_reset()"));
    assert!(owed.contains("Some(Game::Btt) if super::btt::running() && !super::btt::placing() && !super::btt::starting()"),
        "a passed native reset only buffs an already-running BTT attempt outside Placing");
    assert!(owed.contains("Some(Game::Tech) if !super::tech::placing() && !super::tech::wizard_active() && !super::tech::editor_pending()"),
        "a passed native reset skips Tech editors throughout discovery and placement");
    // The edge drills: at binding, at a passed native restart outside the wizard, or for a genuine new CPU body.
    // A destroyed entry does not cancel an owed fresh binding. An accepted lobby quick restore covers the replacement too.
    let edge = include_str!("../src/runtime/features/edge_juggle.rs");
    let frame = body(edge, "pub unsafe fn frame(", "\npub fn look(");
    assert_eq!(edge.matches("request_pair_buffs_for(").count(), 1);
    assert_eq!(frame.matches("buffs: states::BOTH").count(), 1);
    let restart = body(frame, "let restart = RESTART.take_for(", "let Engine");
    assert!(restart.contains("Restart::Loaded") && restart.contains("run.buffs = 0"));
    assert!(restart.contains("Restart::Passed") && restart.contains("run.wizard.is_none()")
        && restart.contains("run.buffs |= states::BOTH"));
    assert!(!restart.contains("Restart::Destroyed"), "an entry-destroyed cause preserves already owed work");
    assert!(body(frame, "else if run.body != body", "let bucket")
        .contains("restart != Restart::Loaded as u8"), "a quick restore also covers a replacement at the restart");
    assert!(owed.contains("Game::GuardEdge | Game::Juggler | Game::LedgeTrap")
        && dispatch.contains("Reset::Passed => edge_juggle::Restart::Passed")
        && dispatch.contains("Reset::Destroyed => edge_juggle::Restart::Destroyed"),
        "a passed native reset goes through the confirmed edge binding");
    assert_eq!(frame.matches("run.buffs |= states::CPU").count(), 1);
    assert!(frame.contains("request_pair_buffs_for(origin, std::mem::take(&mut run.buffs), p1, cpu)"), "sample the current confirmed pair");
    assert!(at(frame, "request_pair_buffs_for(") < at(frame, "states::buff_hold()"));
    assert!(at(frame, "states::buff_hold()") < at(frame, "if let Some(wizard) = &mut run.wizard"));
    assert!(body(edge, "fn ai_correction(", "\n}\n").contains("states::buff_hold()"));
    assert!(body(edge, "fn player_height_request(", "\n}\n").contains("states::buff_hold()"));
    // Mash out: at Reload's confirmed attacker, once per start and once per replacement attacker; Place waits.
    let mash = include_str!("../src/runtime/features/mashout.rs");
    assert_eq!(mash.matches("request_pair_buffs_for(").count(), 1);
    assert!(body(mash, "Step::Reload => {", "Step::Place").contains("request_pair_buffs_for(session, roles, p1, cpu)"));
    assert!(at(mash, "Step::Place if states::buff_hold() => ()") < at(mash, "Step::Place if !linked"));
    assert!(body(mash, "if restart {", "\n    }\n").contains("game.buffed = None"));
    // Tech: placement, launch and ticking wait; the stop of an attempt in flight comes first.
    let tech = include_str!("../src/runtime/features/tech.rs");
    assert_eq!(tech.matches("buff_hold()").count(), 2);
    assert!(at(tech, "run.controller.stop(&mut run.adapter);\n            run.epoch") < at(tech, "buff_hold()"));
    assert!(at(tech, "buff_hold()") < at(tech, "run.controller.start("));
    let editor_start = body(tech, "if placing() {\n            if !view.start", "let Ok(attempt)");
    assert!(at(editor_start, "request_confirmed_buffs(origin, at)") < at(editor_start, "if held {"),
        "accepting Start in a Tech editor requests buffs before the attempt advances");
    // Eggs-ercise: the clock, hit scoring and the CPU target's writes.
    let eggs = include_str!("../src/runtime/features/hitbox.rs");
    assert!(body(eggs, "fn egg_input_held(", "\n}\n").contains("buff_hold()"));
    for route in ["fn eggs_pass(", "fn eggs_cpu(", "fn egg_post_sim_attempt(", "fn egg_native_hit("] {
        assert!(body(eggs, route, "\n}\n").contains("egg_input_held()"), "{route}");
    }
    // Break the Targets: a direct entry to Ready (a Start, Plus from Placing, a loaded layout) asks unless a course restore
    // loads; a purple break or Done does not; Ready input and scoring wait.
    let btt = include_str!("../src/runtime/features/btt.rs");
    assert_eq!(btt.matches("request_buffs(").count(), 1);
    assert!(body(btt, "fn dispatch(", "\n}\n").contains("} else if reload && init {"));
    let pass = body(btt, "unsafe fn pass(", "\n}\n");
    assert!(pass.contains("dispatch(&mut mode, true, save_at);\n        if on && !super::states::buff_hold()")
        && pass.contains("dispatch(&mut mode, false, save_at)"));
    assert!(body(btt, "pub unsafe fn poll(", "\n}\n").contains("buff_hold()"));
    assert!(pass.contains("if on && !super::states::buff_hold()"));
    // The lobby's quick reset is a load: it asks for nothing.
    let quick = include_str!("../src/runtime/features/states/quick_reset.rs");
    assert!(!quick.contains("request_buffs(") && quick.contains("session::Reset::Waiting"));
    assert!(dispatch.contains("Reset::Waiting => edge_juggle::Restart::Loaded"));
}

fn tech_custom_surface_waits_for_a_confirmed_point() {
    let tech = include_str!("../src/runtime/features/tech.rs");
    let prepare = body(tech, "if run.restart_pending || run.controller.session.phase == Phase::Off {", "if placing() {");
    assert!(prepare.contains("config.surface == 4 && view.picker.selected.is_none()"));
    assert!(at(prepare, "if !placing && request_confirmed_buffs(origin, at)") < at(prepare, "run.controller.start("),
        "an already-valid point arms the request before the Tech session starts");
    let confirm = body(tech, "        if placing() {", "let Ok(attempt)");
    assert!(at(confirm, "if !view.start") < at(confirm, "request_confirmed_buffs(origin, at)"),
        "an unresolved point only arms the request after the picker accepts Start");
    let request = body(tech, "fn request_confirmed_buffs(", "\n}\n");
    assert!(at(request, "EDITOR_PENDING.take_for(&scene::PRACTICE, origin)") < at(request, "request_pair_buffs_for(origin,"),
        "both paths consume the same owed startup request exactly once");
}

fn targets_ask_for_cpu_buffs_when_the_drill_leaves_the_cpu_visible() {
    let hitbox = include_str!("../src/runtime/features/hitbox.rs");
    let roles = body(hitbox, "fn target_buff_roles(", "\n}\n");
    assert!(roles.contains("PRACTICE_HIDE_RUN") && roles.contains("egg_cpu_target()"));
    assert!(body(hitbox, "fn egg_cpu_target(", "\n}\n").contains("EGG_LIVE.load(Ordering::Acquire).to_le_bytes()[3] == eggs::CPU"));
    assert!(roles.contains("cpu.hide_cpu"), "the global Hide CPU row still hides the fighter in both target games");
    assert!(roles.contains("eggs::hides_cpu(") && roles.contains("Game::Eggs") && roles.contains("Game::Btt"),
        "Buffs and the on-screen fighter use the same latched hide and target settings");
    assert!(roles.contains("states::PLAYER") && roles.contains("states::BOTH"));

    let btt = include_str!("../src/runtime/features/btt.rs");
    let ready = body(btt, "} else if reload && init {", "\n    }\n");
    assert!(ready.contains("request_buffs(") && ready.contains("hitbox::target_buff_roles(Game::Btt)"),
        "a direct entry to Ready asks for the CPU when it is kept visible");

    let hub = include_str!("../src/runtime/features/reset_hub.rs");
    let reset = body(hub, "RESET_OWED.scope(&scene::PRACTICE, origin).take_cause(", "\n    result");
    assert!(reset.contains("hitbox::target_buff_roles(Game::Btt)")
        && reset.contains("hitbox::target_buff_roles(Game::Eggs)"),
        "passed native resets use the same role policy as a fresh Start");
}

fn real_load_acceptance_and_cancellation_clear_the_step_and_its_publications() {
    assert!(body(STATES, "fn begin_temporary(", "\n}\n").contains("cover_buff_requests(origin, state)"));
    assert!(body(STATES, "pub fn cancel_pending()", "\n}\n").contains("drop_buffs(state)"));
    let adopt = body(STATES, "fn adopt(", "\n}\n");
    assert!(at(adopt, "if state.machine.is_loading()") < at(adopt, "drop_buffs(state);"));
    assert!(at(adopt, "drop_buffs(state);") < at(adopt, "state.machine.cancel_save_states();"));
    let reload = body(STATES, "fn adopt_reload(", "\n}\n");
    assert!(at(reload, "drop_buffs(s)") < at(reload, "core::mem::swap(&mut s.machine"));
    let setups = include_str!("../src/runtime/features/states/setups.rs");
    assert!(body(setups, "loading = *restore;", "\n                }\n").contains("super::cover_buff_requests(origin, state)"));
    let frame = body(STATES, "let out = with_origin(origin, |state| {", "\n    });\n");
    assert!(at(frame, "if out.stop_playback {") < at(frame, "cover_buff_requests(origin, state);\n        }\n        LOADING.store("));
    let cover = body(STATES, "fn cover_buff_requests(", "\n}\n");
    assert!(at(cover, "drop_buffs(state);") < at(cover, "admit_buff_requests(origin, state, BOTH);"));
    assert!(at(cover, "admit_buff_requests(origin, state, BOTH);") < at(cover, "publish_buff_hold("));
    assert!(body(STATES, "refuse_pending(origin, !nana && !reset_hub::cpu_operated(fighter), Refused::Off);", "\n    }\n").contains("buff_hold()"));
}

fn the_request_claim_cannot_clear_a_later_drill_start() {
    let frame = body(STATES, "let out = with_origin(origin, |state| {", "\n    });\n");
    assert!(at(frame, "admit_buff_requests(origin, state, roles)") < at(frame, "state.machine.frame("));
    let admission = body(STATES, "fn admit_buff_requests(", "\n}\n");
    assert!(at(admission, "BUFF_REQUEST") < at(admission, "state.machine.begin_buffs("));
    assert!(!frame.contains("fetch_and(!asked,"));
    assert!(admission.contains(".update(&PRACTICE, origin,") && admission.contains("(word & !mask) | held(word & mask)"),
        "claim carries outstanding roles into the held bit in the same atomic update");
    let publish = body(STATES, "fn publish_buff_hold(", "\n}\n");
    assert!(publish.contains("update_buff_request(origin, |word| (word & !BUFF_HELD) | flag)"), "finishing cannot erase a later same-role request");
    assert!(body(STATES, "pub fn buff_hold(", "\n}\n").contains("BOTH | BUFF_HELD"));
}

fn a_peer_frame_cannot_claim_a_replacement_actors_request() {
    let (mut machine, s, mut rng) = (Machine::default(), StateSettings::default(), Rng::new(7));
    machine.begin_buffs(0b10);
    assert_eq!(wait(&mut machine, 1, &s, &mut rng), Some(Marker::ApplyBuff));

    let mut pending = 0b11;
    let player = pending & machine.buff_request_mask(Role::Player, false);
    assert_eq!(player, 0b01);
    pending &= !player;
    machine.begin_buffs(player);
    assert_eq!(wait(&mut machine, 0, &s, &mut rng), Some(Marker::ApplyBuff));

    machine.cancel_direct_role(Role::Cpu);
    let replacement = pending & machine.buff_request_mask(Role::Cpu, false);
    assert_eq!(replacement, 0b10);
    machine.begin_buffs(replacement);
    assert_eq!(wait(&mut machine, 1, &s, &mut rng), Some(Marker::ApplyBuff));
}

fn interrupted_buff_state_is_bound_to_its_actor() {
    let apply = body(STATES, "unsafe fn apply_buff(", "\n}\n");
    let frame = body(STATES, "let out = with_origin(origin, |state| {", "\n    });\n");
    assert!(at(frame, "retire_replaced_buff_actor(") < at(frame, "admit_buff_requests(origin, state, roles)"),
        "retire the outgoing actor before claiming the incoming actor's request");
    let unwind = body(STATES, "unsafe fn unwind_buff_actor(", "\n}\n");
    assert!(at(unwind, "pending.swap(0") < at(unwind, "wing::unwind(origin, raw.role.index(), (marker - 1) as u32)"));
    let wing = include_str!("../src/runtime/features/states/wing.rs");
    assert!(wing.contains("n::object_accessor(object) == accessor"));
    assert!(wing.contains("natives::fighter_kind(accessor) == Some(BuffKind::Sephiroth as i32)"));
    let drop = body(STATES, "fn drop_buff_actor(", "\n}\n");
    assert!(at(drop, "BUFF_ACC[slot].swap(0, Ordering::AcqRel) != 0") < at(drop, ".take().filter(|_| buffing)"),
        "only the actor still buffing, by its own object ID, owes the unwind");
    assert!(body(STATES, "fn retire_replaced_buff_actor(", "\n}\n").contains("actor != raw.object_id"));
    assert!(at(apply, "state.buff_actor[slot].replace(raw.object_id)") < at(apply, ".step(kind,"));
}

fn a_damage_preset_substitutes_at_the_load_write_without_a_second_buff_step() {
    let frame = body(STATES, "let out = with_origin(origin, |state| {", "\n    });\n");
    assert!(frame.contains("damage_preset_cells(raw.kind).is_none()"),
        "the load's final damage writer owns Terry or Lucario, even if both roles have a preset");
    let origin = body(STATES, "fn origin_live(", "\n}\n");
    assert!(origin.contains("scene::receipt() == Some(origin)"),
        "the owner still has to be the site's live practice receipt");
    let frame = body(STATES, "pub unsafe fn on_fighter_frame(", "\n}\n");
    assert!(frame.starts_with("fighter: usize, origin: scene::Session)"));
    let gate = "if fighter == 0 || !origin_live(origin) {";
    assert!(at(frame, gate) < at(frame, "let scene_facts = scene::facts()"));
    assert!(at(frame, gate) < at(frame, "apply(origin, &raw, nana, out, capture)"));
    let apply = body(STATES, "unsafe fn apply(", "\n}\n");
    let finish_call = at(apply, "finish(origin, raw, &done);");
    assert!(at(apply, "if !origin_live(origin) { return; }") < finish_call);
    assert!(at(apply, "if let Some(done) = out.done {") < finish_call);
    let finish = body(STATES, "unsafe fn finish(", "\n}\n");
    assert!(at(finish, "if !origin_live(origin) { return; }") < at(finish, "apply_damage_preset("));
    assert!(finish.contains("apply_damage_preset(origin, raw.accessor, raw.kind, raw.role, done.damage)"),
        "Default, saved percent and randomized percent all use the same adjustment");
    assert!(!finish.contains("state_effects::set_damage("), "saved/random damage must not be written twice");
    let placement = include_str!("../src/runtime/features/record_place.rs");
    assert!(body(placement, "pub(super) fn load_target(", "\n}\n").contains("percent: None"),
        "the recording start hand-off must preserve the already-restored damage");
}

fn damage_presets_have_one_writer_and_one_notice_producer() {
    assert_eq!(STATES.matches("notices::damage_preset(").count(), 1);
    let write = body(STATES, "unsafe fn apply_damage_preset(", "\n}\n");
    assert!(at(write, "state_effects::set_damage(") < at(write, "notices::damage_preset("));
    let restore = body(write, "if let Some(write) = outcome.damage_write(base) {", "\n    }");
    assert!(at(restore, "if !origin_live(origin) { return; }") <
        at(restore, "write.apply(|| n::second_damage_lock(accessor), |target| state_effects::set_damage(origin, accessor, target))"));
    let natives = include_str!("../src/runtime/state_natives.rs");
    let lock = body(natives, "pub unsafe fn second_damage_lock(", "\n}\n");
    let module = at(lock, "accessor + 0xa8");
    assert!(at(lock, "STATE_READ_DAMAGE_LOCK_2ND_OFFSET)?") < module);
    assert!(at(lock, "STATE_SET_DAMAGE_LOCK_2ND_OFFSET)?") < module);
    assert!(write.contains("outcome.damage_write(base)") && write.contains("role == Role::Cpu"));
    // Boot 7 on the union: in Guard the Edge the notice was drawn only after Stop, 20 to 30 s late, once per start.
    assert!(write.contains("adjustment.filter(|_| super::practice::active().is_none())"), "no preset notice while a drill owns the notice box");
    let direct = body(STATES, "unsafe fn apply_buff(", "\n}\n");
    assert!(direct.contains("apply_damage_preset(origin, raw.accessor, raw.kind, role, None)"),
        "direct paths without a later percent writer compare live damage");
}

fn a_role_the_running_drill_places_takes_no_damage_preset() {
    let preset = body(STATES, "fn selected_damage_preset(", "\n}\n");
    assert!(at(preset, "damage_preset_cells(kind)") < at(preset, "super::practice::sets_damage(role == Role::Cpu)"),
        "the one common decision leaves a role whose damage the running drill sets");
    assert_eq!(STATES.matches("sets_damage(").count(), 1, "nothing else decides it");
    let practice = include_str!("../src/runtime/features/practice.rs");
    let rule = body(practice, "pub(super) fn sets_damage(", "\n}\n");
    assert!(rule.contains("active()") && rule.contains("hitbox::egg_cpu_target()") && rule.contains(".sets_damage("),
        "the model rule reads the running game and the Eggs target");
}

fn the_drills_own_damage_writers_make_no_preset_call() {
    let edge = include_str!("../src/runtime/features/edge_juggle.rs");
    let tech = include_str!("../src/runtime/features/tech_launch_native.rs");
    let eggs = include_str!("../src/runtime/features/hitbox.rs");
    let writers = [
        ("Edge placement", body(edge, "unsafe fn try_place(", "\n}\n")),
        ("Tech launch", body(tech, "pub(super) unsafe fn launch(", "\n}\n")),
        ("Eggs CPU target", body(eggs, "unsafe fn eggs_cpu(", "\n}\n")),
    ];
    let mut named = Vec::new();
    for (writer, code) in writers {
        for name in ["preset", "drill_damage", "damage_baseline"] {
            if code.contains(name) {
                named.push(format!("{writer} names {name}"));
            }
        }
    }
    assert!(named.is_empty(), "the drill's own percent wins on every attempt: {named:?}");
}

#[test]
fn case_table() {
    crate::test_table::run(&[
        ("direct_buffs_take_no_slot_and_finish_per_role", direct_buffs_take_no_slot_and_finish_per_role as fn()),
        ("direct_buffs_apply_with_save_states_off", direct_buffs_apply_with_save_states_off as fn()),
        ("switching_save_states_off_keeps_the_active_direct_buff", switching_save_states_off_keeps_the_active_direct_buff as fn()),
        ("disabled_save_states_do_not_run_numbered_admission_for_a_direct_buff", disabled_save_states_do_not_run_numbered_admission_for_a_direct_buff as fn()),
        ("a_temporary_restore_takes_over_direct_buffs_with_save_states_off", a_temporary_restore_takes_over_direct_buffs_with_save_states_off as fn()),
        ("a_pending_save_defers_a_fresh_direct_step_and_keeps_both_captures", a_pending_save_defers_a_fresh_direct_step_and_keeps_both_captures as fn()),
        ("a_same_frame_save_captures_both_roles_before_a_fresh_buff_steps", a_same_frame_save_captures_both_roles_before_a_fresh_buff_steps as fn()),
        ("the_course_binding_preserves_direct_work_until_course_load_acceptance", the_course_binding_preserves_direct_work_until_course_load_acceptance as fn()),
        ("the_request_claim_cannot_clear_a_later_drill_start", the_request_claim_cannot_clear_a_later_drill_start as fn()),
        ("interrupted_buff_state_is_bound_to_its_actor", interrupted_buff_state_is_bound_to_its_actor as fn()),
        ("a_peer_frame_cannot_claim_a_replacement_actors_request", a_peer_frame_cannot_claim_a_replacement_actors_request as fn()),
        ("an_accepted_real_load_retires_direct_buffs_and_carries_the_hold_to_its_landing", an_accepted_real_load_retires_direct_buffs_and_carries_the_hold_to_its_landing as fn()),
        ("an_accepted_load_releases_the_hold_when_its_final_buff_lands", an_accepted_load_releases_the_hold_when_its_final_buff_lands as fn()),
        ("a_refused_load_keeps_the_direct_buffs", a_refused_load_keeps_the_direct_buffs as fn()),
        ("temporary_and_setup_restores_retire_direct_buffs_and_a_bind_does_not", temporary_and_setup_restores_retire_direct_buffs_and_a_bind_does_not as fn()),
        ("cancellation_releases_the_hold", cancellation_releases_the_hold as fn()),
        ("the_selection_seam_reads_each_cell_for_its_role_and_fighter", the_selection_seam_reads_each_cell_for_its_role_and_fighter as fn()),
        ("only_a_passed_reset_asks_for_buffs", only_a_passed_reset_asks_for_buffs as fn()),
        ("the_mac_meter_reads_its_entry_from_the_routines_own_first_load", the_mac_meter_reads_its_entry_from_the_routines_own_first_load as fn()),
        ("one_producer_per_start_and_a_hold_before_each_drill_acts", one_producer_per_start_and_a_hold_before_each_drill_acts as fn()),
        ("tech_custom_surface_waits_for_a_confirmed_point", tech_custom_surface_waits_for_a_confirmed_point as fn()),
        ("targets_ask_for_cpu_buffs_when_the_drill_leaves_the_cpu_visible", targets_ask_for_cpu_buffs_when_the_drill_leaves_the_cpu_visible as fn()),
        ("real_load_acceptance_and_cancellation_clear_the_step_and_its_publications", real_load_acceptance_and_cancellation_clear_the_step_and_its_publications as fn()),
        ("a_damage_preset_substitutes_at_the_load_write_without_a_second_buff_step", a_damage_preset_substitutes_at_the_load_write_without_a_second_buff_step as fn()),
        ("damage_presets_have_one_writer_and_one_notice_producer", damage_presets_have_one_writer_and_one_notice_producer as fn()),
        ("a_role_the_running_drill_places_takes_no_damage_preset", a_role_the_running_drill_places_takes_no_damage_preset as fn()),
        ("the_drills_own_damage_writers_make_no_preset_call", the_drills_own_damage_writers_make_no_preset_call as fn()),
        ("every_buff_write_runs_behind_the_fighter_steps_scene_gate", every_buff_write_runs_behind_the_fighter_steps_scene_gate as fn()),
    ]);
}
