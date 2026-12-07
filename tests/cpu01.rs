//! SPEC-cpu-01 (mash, follow-up, triggers, overrides: the per-frame run) and the decisions it carries:
//! B4, B6, B8 (one roll per situation entry; a disabled mash empties the queue once), N4. Test names
//! are the spec's §9 rows. The shared pieces (queue, weighted pick, role) are in `tests/cpu_core.rs`.

// rc.9 coverage: this file's cases run as one table (`case_table`, docs/COVERAGE-rc9.md).
use crate::model;

use model::cpu::command::{pick_situation, CmdFacts, Situ};
use model::cpu::ids::{self, Table, C};
use model::cpu::mash::Action;
use model::cpu::role::FighterKey;
use model::cpu::settings::CpuSettings;
use model::cpu::state::Cpu;
use model::cpu::status::Situation;
use model::recording::Inject;
use model::settings::Snapshot;

fn c(i: usize) -> C {
    assert!(i < ids::COUNT);
    // SAFETY: `C` is a fieldless `repr(u16)` enum numbered from 0; every value below COUNT is one.
    unsafe { std::mem::transmute::<u16, C>(i as u16) }
}

/// Every constant distinct (1000 + index), then the explicit values (later entries win).
fn table(extra: &[(C, i32)]) -> Table {
    let mut all: Vec<(C, i32)> = (0..ids::COUNT).map(|i| (c(i), 1000 + i as i32)).collect();
    all.extend_from_slice(extra);
    Table::with(&all)
}

const DAMAGE: i32 = 10;
const DAMAGE_FLY: i32 = 12;
const DAMAGE_FALL: i32 = 14;
const TECH: i32 = 40;
const CLATTER: i32 = 80;
const LANDING: i32 = 70;
const WAIT: i32 = 1;

fn base() -> Table {
    table(&[
        (C::StatusDamage, DAMAGE),
        (C::StatusDamageFly, DAMAGE_FLY),
        (C::StatusDamageFall, DAMAGE_FALL),
        (C::StatusDownStand, TECH),
        (C::StatusDownStandAttack, TECH + 3),
        (C::StatusPassive, 50),
        (C::StatusPassiveCeil, 53),
        (C::ClatterBury, CLATTER),
        (C::StatusLanding, LANDING),
        (C::StatusLandingDamageLight, LANDING + 3),
        (C::StatusWait, WAIT),
    ])
}

fn settings(rows: &[(&str, Vec<u8>)]) -> CpuSettings {
    let mut snap = Snapshot::factory();
    for (id, row) in rows {
        snap.set(id, row).unwrap();
    }
    CpuSettings::from_snapshot(&snap)
}

fn actions(at: &[usize]) -> Vec<u8> {
    let mut row = vec![0u8; 30];
    for i in at {
        row[*i] = 1;
    }
    row
}

fn triggers(at: &[usize]) -> Vec<u8> {
    let mut row = vec![0u8; 17];
    for i in at {
        row[*i] = 1;
    }
    row
}

fn cpu_with(t: Table, rows: &[(&str, Vec<u8>)]) -> (Cpu, FighterKey) {
    let mut cpu = Cpu::new(settings(rows), 55);
    cpu.ids = t;
    let key = FighterKey::new(1, false).unwrap();
    cpu.fighters[key.index()].pending = 0;
    (cpu, key)
}

fn facts(status: i32) -> CmdFacts {
    CmdFacts { status, situation: Situation::Ground, actionable: status == WAIT, ..CmdFacts::default() }
}

// Mapped pad buttons, independent of the game's category-1 commands.
const ATTACK: u32 = 0x1;
const SPECIAL: u32 = 0x2;
const JUMP: u32 = 0x4;
const GUARD: u32 = 0x8;
const GRAB: u32 = 0x10;

fn frame(cpu: &mut Cpu, key: FighterKey, facts: &CmdFacts) -> (Option<Inject>, bool) {
    cpu.reaction_frame(key, facts, 1, Inject::NEUTRAL)
}

fn pads(cpu: &mut Cpu, key: FighterKey, facts: &CmdFacts) -> Inject {
    frame(cpu, key, facts).0.unwrap_or(Inject::NEUTRAL)
}

#[test]
fn interrupted_press_reaches_the_next_legal_window_with_its_followup() {
    // A ground hit beats the jab, or an attempted midair jump with no jumps left lands.
    for (action, first, interruption, button, result) in [
        (Action::JAB, facts(WAIT), DAMAGE, ATTACK, C::StatusAttack),
        (Action::JUMP, CmdFacts { status: base().get(C::StatusFallAerial), situation: Situation::Air,
            actionable: true, ..facts(WAIT) }, LANDING, JUMP, C::StatusJumpSquat),
    ] {
        let (mut cpu, key) = queued(action);
        cpu.fighters[key.index()].mash.queue.push(Action::SHIELD);
        assert_eq!(pads(&mut cpu, key, &first).buttons, button);
        for _ in 0..30 {
            assert_eq!(pads(&mut cpu, key, &facts(interruption)).buttons, 0);
            assert_eq!(cpu.fighters[key.index()].mash.queue.current(), Some(action));
        }
        assert_eq!(pads(&mut cpu, key, &facts(WAIT)).buttons, button, "lost {action:?} at recovery");
        let resolved = facts(cpu.ids.get(result));
        frame(&mut cpu, key, &resolved);
        assert_eq!(cpu.fighters[key.index()].mash.queue.current(), Some(Action::SHIELD));
    }

    // A late native acceptance is not a second input opportunity, on either side of a hit.
    let (mut cpu, key) = queued(Action::JAB);
    assert_eq!(pads(&mut cpu, key, &facts(WAIT)).buttons, ATTACK);
    assert_eq!(pads(&mut cpu, key, &facts(WAIT)).buttons, 0);
    assert_eq!(pads(&mut cpu, key, &facts(DAMAGE)).buttons, 0);
    let attack = facts(cpu.ids.get(C::StatusAttack));
    assert_eq!(pads(&mut cpu, key, &attack).buttons, 0);
    assert!(cpu.fighters[key.index()].mash.queue.is_empty());
}

#[test]
fn a_new_session_rejects_the_old_controller_sample_before_it_rolls() {
    use model::cpu::role::Scene;
    use model::cpu::settings::trigger;
    use model::scene::session::PracticeClock;

    let clock = PracticeClock::new();
    clock.sample(clock.observe(), Some(Scene::Training), true, true);
    let first = clock.current().unwrap();
    clock.finish(clock.player_destroyed().unwrap());
    clock.sample(clock.observe(), Some(Scene::Training), true, true);
    let second = clock.current().unwrap();
    assert_ne!(first, second);

    let (mut cpu, key) = cpu_with(base(), &[("mash_triggers", triggers(&[trigger::ALWAYS as usize])),
        ("mash_state", actions(&[Action::JAB.0 as usize, Action::GRAB.0 as usize]))]);
    let before_rng = cpu.rng.clone();
    let before_queue = cpu.fighters[key.index()].mash;
    let sample = |cpu: &mut Cpu| frame(cpu, key, &facts(WAIT));
    assert_eq!(cpu.in_reaction_session(&clock, first, sample), None);
    assert_eq!(cpu.rng, before_rng);
    assert_eq!(cpu.fighters[key.index()].mash, before_queue);
    assert!(cpu.in_reaction_session(&clock, second, sample).unwrap().0.is_some());
    assert_ne!(cpu.rng, before_rng);
}

fn cpu01_native_attack_result_releases_input_and_advances_followup() {
    // The test game's resolver sees the exact same reaction input in all three states.
    // These synthetic item statuses belong to the resolver, not the CPU's constants.
    const ITEM_THROW: i32 = 9000;
    const ITEM_SWING: i32 = 9001;
    #[derive(Clone, Copy)]
    enum Held {
        Throwable,
        Swingable,
        Empty,
    }
    let resolve = |pad: Inject, held| {
        assert_eq!(pad, Inject { buttons: ATTACK, ..Inject::NEUTRAL });
        match held {
            Held::Throwable => ITEM_THROW,
            Held::Swingable => ITEM_SWING,
            Held::Empty => base().get(C::StatusAttack),
        }
    };
    for held in [Held::Throwable, Held::Swingable, Held::Empty] {
        let (mut cpu, key) = queued(Action::JAB);
        cpu.fighters[key.index()].mash.queue.push(Action::SHIELD);
        let idle = facts(WAIT);
        let attack = frame(&mut cpu, key, &idle).0.unwrap();
        let native = facts(resolve(attack, held));
        assert_eq!(cpu.command_flags(key, false, &native), Default::default());
        assert_eq!(pads(&mut cpu, key, &native), Inject::NEUTRAL);
        assert_eq!(cpu.fighters[key.index()].mash.queue.current(), Some(Action::SHIELD));
        assert_eq!(frame(&mut cpu, key, &native), (None, false));
        assert_eq!(pads(&mut cpu, key, &idle).buttons, GUARD);
    }
}

#[test]
fn down_air_submits_the_same_downward_attack_in_both_facings() {
    for kind in [0x43, 0x44] { // Simon and Richter (13.0.5)
        for facing in [-1, 1] {
            let (mut cpu, key) = queued(Action::DAIR);
            let f = CmdFacts { status: cpu.ids.get(C::StatusFall), situation: Situation::Air,
                kind, actionable: true, ..CmdFacts::default() };
            let down = Inject { buttons: ATTACK, stick_y: -1.0, clamped_y: -1.0, ..Inject::NEUTRAL };
            assert_eq!(cpu.reaction_frame(key, &f, facing, Inject::NEUTRAL), (Some(down), false));
            let native = CmdFacts { status: cpu.ids.get(C::StatusAttackAir), ..f };
            assert_eq!(cpu.reaction_frame(key, &native, facing, Inject::NEUTRAL).0,
                Some(Inject { buttons: 0, ..down }));
            assert!(cpu.fighters[key.index()].mash.queue.is_empty());
        }
    }
}

/// The native mapper has already resolved this press to an item action.
/// The CPU must leave its category-1 result intact for every Mash selection.
#[test]
fn reaction_keeps_the_games_resolved_command() {
    let t = Table::with(&[(C::StatusWait, WAIT), (C::FlagAttackN, 1), (C::FlagAttackLw3, 2),
        (C::FlagAttackHi4, 4), (C::FlagJumpButton, 8), (C::AirKindLw, 3)]);
    let item_command = 1 << 20;
    for action in [Action::JAB, Action::D_TILT, Action::U_SMASH, Action::DAIR] {
        let (mut cpu, key) = cpu_with(t.clone(), &[("mash_state", actions(&[action.0 as usize])),
            ("mash_triggers", triggers(&[16]))]);
        let mut f = facts(WAIT);
        if action.is_aerial() { f.situation = Situation::Air; }
        let extra = if cpu.wants_commands(key, false) { cpu.command_flags(key, false, &f).bits } else { 0 };
        assert_eq!(item_command | extra, item_command, "{action:?} overwrote the native input decision");
    }
}

fn cpu01_trigger_priority() {
    // tech > clatter > tumble > hitstun > parry > footstool > trump > landing > generic.
    let t = base();
    let s = settings(&[
        ("mash_state", actions(&[18])),
        // Hitstun, Tumble, Clatter, Landing, Tech Option, Always.
        ("mash_triggers", triggers(&[0, 3, 7, 4, 9, 16])),
        ("tumble_override", actions(&[3])),
    ]);
    let pick = |status: i32| pick_situation(&t, &s, &facts(status)).map(|(situ, _)| situ);
    assert_eq!(pick(TECH + 1), Some(Situ::Tech));
    assert_eq!(pick(CLATTER), Some(Situ::Clatter));
    // Tumble (12..=14) is checked before hitstun (10..14), which contains it.
    assert_eq!(pick(DAMAGE_FLY), Some(Situ::Tumble));
    assert_eq!(pick(DAMAGE), Some(Situ::Hitstun));
    assert_eq!(pick(LANDING + 1), Some(Situ::Landing));
    assert_eq!(pick(WAIT), Some(Situ::Generic), "Always");
    // The parry comes from the motion kind.
    let parry = CmdFacts { in_parry: true, ..facts(WAIT) };
    let s2 = settings(&[("mash_state", actions(&[18])), ("mash_triggers", triggers(&[2]))]);
    assert_eq!(pick_situation(&t, &s2, &parry).map(|(x, _)| x), Some(Situ::Parry));
    assert!(pick_situation(&t, &s2, &facts(WAIT)).is_none());
}

fn cpu01_override_precedence() {
    let t = base();
    // An override with options replaces mash_state even when its trigger is not ticked; an empty
    // override falls back to the trigger rule.
    let only_override = settings(&[("hitstun_override", actions(&[6])), ("mash_state", actions(&[18])), ("mash_triggers", triggers(&[]))]);
    let (_, row) = pick_situation(&t, &only_override, &facts(DAMAGE)).unwrap();
    assert_eq!((row.weight(6), row.weight(18)), (1, 0));
    let fallback = settings(&[("mash_state", actions(&[18])), ("mash_triggers", triggers(&[0]))]);
    let (_, row) = pick_situation(&t, &fallback, &facts(DAMAGE)).unwrap();
    assert_eq!(row.weight(18), 1);
    let neither = settings(&[("mash_state", actions(&[18])), ("mash_triggers", triggers(&[]))]);
    assert!(pick_situation(&t, &neither, &facts(DAMAGE)).is_none());
}

fn cpu01_distance_thresholds() {
    let t = base();
    let near = |d: f32, trig: usize| {
        let s = settings(&[("mash_state", actions(&[18])), ("mash_triggers", triggers(&[trig]))]);
        pick_situation(&t, &s, &CmdFacts { distance: d, ..facts(WAIT) }).is_some()
    };
    // Close 16, Mid 37, Far 64 (strictly below).
    assert!(near(15.9, 13) && !near(16.0, 13));
    assert!(near(36.9, 14) && !near(37.0, 14));
    assert!(near(63.9, 15) && !near(64.0, 15));
    // No player: infinite distance.
    assert!(!near(f32::INFINITY, 15));
}

fn cpu01_one_roll_per_situation() {
    // B8: the pick is made when the situation is entered and kept while it lasts; it is made again
    // the next time the situation starts.
    let (mut cpu, key) = cpu_with(base(), &[("mash_state", actions(&[18, 19, 20, 21])), ("mash_triggers", triggers(&[0]))]);
    let f = facts(DAMAGE);
    frame(&mut cpu, key, &f);
    let first = cpu.fighters[key.index()].mash.queue.current();
    assert!(first.is_some());
    // It retains the same queued action and leaves the pad alone while the body is in hitstun.
    for _ in 0..30 {
        assert_eq!(frame(&mut cpu, key, &f), (None, false));
        assert_eq!(cpu.fighters[key.index()].mash.queue.current(), first);
    }
    // The situation ends and starts again: a new roll (over many entries every option shows up).
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..100 {
        frame(&mut cpu, key, &facts(WAIT));
        cpu.fighters[key.index()].mash.queue.clear();
        frame(&mut cpu, key, &f);
        seen.insert(cpu.fighters[key.index()].mash.queue.current().unwrap().0);
    }
    assert_eq!(seen.len(), 4);
    // A trigger that lasts as long as it is ticked (Always, Grounded, Airborne, Distance) is the CPU's whole time
    // standing there: it mashes again each time the last action is done and the body is actionable.
    let (mut cpu, key) = cpu_with(base(), &[("mash_state", actions(&[22])), ("mash_triggers", triggers(&[16]))]);
    let catching = cpu.ids.get(C::StatusCatch);
    for grab in 1..=3 {
        assert_eq!(pads(&mut cpu, key, &facts(WAIT)).buttons, GRAB, "grab {grab}");
        assert_eq!(pads(&mut cpu, key, &facts(catching)), Inject::NEUTRAL);
        assert!(cpu.fighters[key.index()].mash.queue.is_empty(), "grab {grab} done");
        assert_eq!(frame(&mut cpu, key, &facts(catching)), (None, false));
    }
    // A situation that ends on its own (hitstun) still rolls once, however soon its action is done.
    let (mut cpu, key) = cpu_with(base(), &[("mash_state", actions(&[18])), ("mash_triggers", triggers(&[0]))]);
    frame(&mut cpu, key, &facts(DAMAGE));
    cpu.fighters[key.index()].mash.queue.clear();
    frame(&mut cpu, key, &facts(DAMAGE));
    assert!(cpu.fighters[key.index()].mash.queue.is_empty(), "one roll per hitstun");
}

/// A completed dodge releases Guard and does not repeat until the body becomes actionable again.
fn cpu01_a_started_dodge_is_not_pressed_again() {
    for (action, status, x, y) in [
        (Action::SPOT_DODGE, C::StatusEscape, 0.0, -1.0),
        (Action::ROLL_F, C::StatusEscapeF, 1.0, 0.0),
        (Action::ROLL_B, C::StatusEscapeB, -1.0, 0.0),
    ] {
        let (mut cpu, key) = cpu_with(base(), &[("mash_state", actions(&[usize::from(action.0)])), ("mash_triggers", triggers(&[16]))]);
        let dodging = facts(cpu.ids.get(status));
        for dodge in 1..=3 {
            assert_eq!(pads(&mut cpu, key, &facts(WAIT)), Inject { buttons: GUARD, ..Inject::NEUTRAL }, "raise the shield first");
            let guard = CmdFacts { status: cpu.ids.get(C::StatusGuard), actionable: true, ..facts(WAIT) };
            let pad = pads(&mut cpu, key, &guard);
            assert_eq!((pad.buttons, pad.stick_x, pad.stick_y), (GUARD, x, y), "{status:?} {dodge} from Guard");
            assert_eq!(pads(&mut cpu, key, &dodging), Inject::NEUTRAL);
            for n in 1..30 {
                assert_eq!(frame(&mut cpu, key, &dodging), (None, false), "{status:?} {dodge}: pressed on frame {n}");
            }
        }
    }
}

fn queued(action: Action) -> (Cpu, FighterKey) {
    let (mut cpu, key) = cpu_with(base(), &[]);
    cpu.fighters[key.index()].mash.queue.push(action);
    (cpu, key)
}

// Retain the historical case identifier used by the test provenance table.
fn cpu01_action_flags_table() {
    let t = base();
    for (action, buttons, x, y, resolved) in [
        (Action::JAB, ATTACK, 0.0, 0.0, C::StatusAttack),
        (Action::F_TILT, ATTACK, 0.6, 0.0, C::StatusAttackS3),
        (Action::U_TILT, ATTACK, 0.0, 0.6, C::StatusAttackHi3),
        (Action::D_TILT, ATTACK, 0.0, -0.6, C::StatusAttackLw3),
        (Action::F_SMASH, ATTACK, 1.0, 0.0, C::StatusAttackS4Start),
        (Action::U_SMASH, ATTACK, 0.0, 1.0, C::StatusAttackHi4Start),
        (Action::D_SMASH, ATTACK, 0.0, -1.0, C::StatusAttackLw4Start),
        (Action::NEUTRAL_B, SPECIAL, 0.0, 0.0, C::StatusSpecialN),
        (Action::SIDE_B, SPECIAL, 1.0, 0.0, C::StatusSpecialS),
        (Action::UP_B, SPECIAL, 0.0, 1.0, C::StatusSpecialHi),
        (Action::DOWN_B, SPECIAL, 0.0, -1.0, C::StatusSpecialLw),
        (Action::GRAB, GRAB, 0.0, 0.0, C::StatusCatch),
        (Action::SHIELD, GUARD, 0.0, 0.0, C::StatusGuardOn),
        (Action::JUMP, JUMP, 0.0, 0.0, C::StatusJumpSquat),
    ] {
        let (mut cpu, key) = queued(action);
        let ready = facts(WAIT);
        assert_eq!(cpu.command_flags(key, false, &ready), Default::default());
        assert_eq!(cpu.fighters[key.index()].mash.queue.current(), Some(action));
        assert_eq!(frame(&mut cpu, key, &ready), (Some(Inject { buttons, stick_x: x, stick_y: y, clamped_x: x, clamped_y: y }), false), "{action:?}");
        assert_eq!(cpu.fighters[key.index()].mash.queue.current(), Some(action), "await the native result");
        frame(&mut cpu, key, &facts(t.get(resolved)));
        assert!(cpu.fighters[key.index()].mash.queue.is_empty(), "{action:?} completes when the game acts");
    }
    let air = CmdFacts { status: t.get(C::StatusFall), situation: Situation::Air, ..facts(WAIT) };
    for action in [Action::JAB, Action::SHIELD] {
        let (mut cpu, key) = queued(action);
        assert_eq!(frame(&mut cpu, key, &air), (None, false));
        assert_eq!(cpu.fighters[key.index()].mash.queue.current(), Some(action));
    }
    let (mut cpu, key) = queued(Action::GRAB);
    assert_eq!(frame(&mut cpu, key, &CmdFacts { invalid_catch_frame: 3, ..facts(WAIT) }), (None, false));
    let (mut cpu, key) = queued(Action::AIR_DODGE);
    assert_eq!(pads(&mut cpu, key, &air).buttons, GUARD);
    frame(&mut cpu, key, &CmdFacts { status: t.get(C::StatusEscapeAir), actionable: false, ..air });
    assert!(cpu.fighters[key.index()].mash.queue.is_empty());
    let (mut cpu, key) = queued(Action(25));
    assert_eq!(frame(&mut cpu, key, &facts(WAIT)), (None, false), "playback owns its own input");
}

fn cpu01_dash_attack_sequence() {
    let t = base();
    let dash = t.get(C::StatusDash);
    let (mut cpu, key) = queued(Action::DASH_ATTACK);
    let ready = CmdFacts { cont_dash: true, ..facts(WAIT) };
    let run = pads(&mut cpu, key, &ready);
    assert_eq!((run.buttons, run.stick_x), (0, 1.0), "native dash starts with a forward flick");
    assert_eq!(cpu.command_flags(key, false, &ready), Default::default());
    let in_dash = CmdFacts { actionable: true, ..facts(dash) };
    assert_eq!(cpu.fighters[key.index()].mash.queue.current(), Some(Action::DASH_ATTACK));
    let attack = pads(&mut cpu, key, &in_dash);
    assert_eq!(attack.buttons, ATTACK);
    assert_eq!(cpu.command_flags(key, false, &in_dash), Default::default());
    frame(&mut cpu, key, &facts(t.get(C::StatusAttackDash)));
    assert!(cpu.fighters[key.index()].mash.queue.is_empty());

    let (mut cpu, key) = cpu_with(base(), &[("mash_state", actions(&[4])), ("mash_triggers", triggers(&[16]))]);
    cpu.fighters[key.index()].mash.queue.push(Action::DASH_ATTACK);
    assert_eq!(pads(&mut cpu, key, &in_dash).buttons, ATTACK);
    assert_eq!(cpu.fighters[key.index()].mash.queue.current(), Some(Action::DASH_ATTACK), "Roll did not replace the dash attack");
}

fn cpu01_character_specific_completion() {
    let t = table(&[
        (C::StatusWait, WAIT),
        (C::KindKoopa, 7),
        (C::KindKirby, 8),
        (C::KoopaSpecialHiG, 500),
        (C::KoopaSpecialHiA, 501),
        (C::KirbyMiiSpecialN, 600),
        (C::KirbyNum, 640),
    ]);
    for (action, kind, status, situation, y) in [
        (Action::UP_B, 7, 500, Situation::Ground, 1.0),
        (Action::UP_B, 7, 501, Situation::Air, 1.0),
        (Action::NEUTRAL_B, 8, 600, Situation::Ground, 0.0),
        (Action::NEUTRAL_B, 8, 639, Situation::Ground, 0.0),
    ] {
        let (mut cpu, key) = cpu_with(t.clone(), &[]);
        cpu.fighters[key.index()].mash.queue.push(action);
        let ready = CmdFacts { kind, situation, ..facts(WAIT) };
        let pad = pads(&mut cpu, key, &ready);
        assert_eq!((pad.buttons, pad.stick_y), (SPECIAL, y));
        assert!(!cpu.fighters[key.index()].mash.queue.is_empty());
        frame(&mut cpu, key, &CmdFacts { kind, situation, ..facts(status) });
        assert!(cpu.fighters[key.index()].mash.queue.is_empty(), "native result {status}");
    }
}

fn cpu01_menu_disable_clears_queue() {
    let (mut cpu, key) = cpu_with(base(), &[("mash_state", actions(&[18])), ("mash_triggers", triggers(&[0]))]);
    cpu.fighters[key.index()].mash.queue.push(Action::JAB);
    // Other menu edits leave the queue alone.
    cpu.publish(settings(&[("mash_state", actions(&[18])), ("mash_triggers", triggers(&[0, 1]))]), 0);
    assert!(!cpu.fighters[key.index()].mash.queue.is_empty());
    // Both rows emptied, at least one changed: the queue is emptied once.
    cpu.publish(settings(&[("mash_state", actions(&[])), ("mash_triggers", triggers(&[]))]), 0);
    assert!(cpu.fighters[key.index()].mash.queue.is_empty());
    // Pushing again and publishing the same empty rows does not empty it again.
    cpu.fighters[key.index()].mash.queue.push(Action::JAB);
    cpu.publish(settings(&[("mash_state", actions(&[])), ("mash_triggers", triggers(&[]))]), 0);
    assert!(!cpu.fighters[key.index()].mash.queue.is_empty());
}

fn cpu01_reset_clears_queue() {
    // No choice while a save state loads; the reset bundle empties the queue and the situation latch.
    let (mut cpu, key) = cpu_with(base(), &[("mash_state", actions(&[18])), ("mash_triggers", triggers(&[0]))]);
    cpu.save_loading = true;
    frame(&mut cpu, key, &facts(DAMAGE));
    assert!(cpu.fighters[key.index()].mash.queue.is_empty());
    cpu.save_loading = false;
    frame(&mut cpu, key, &facts(DAMAGE));
    assert!(!cpu.fighters[key.index()].mash.queue.is_empty());
    cpu.hub_step(model::lra_reset::HubStep::Mash);
    assert!(cpu.fighters[key.index()].mash.queue.is_empty());
    assert_eq!(cpu.fighters[key.index()].mash.latch, None);
}

fn cpu01_nana_and_missing_accessor() {
    // Both bodies drive independent pad samples and acknowledgement.
    let (mut cpu, popo) = cpu_with(base(), &[]);
    let nana = FighterKey::new(1, true).unwrap();
    for key in [popo, nana] {
        cpu.fighters[key.index()].mash.queue.push(Action::JAB);
        assert_eq!(pads(&mut cpu, key, &facts(WAIT)).buttons, ATTACK);
    }
    let attack = facts(cpu.ids.get(C::StatusAttack));
    assert_eq!(pads(&mut cpu, popo, &attack), Inject::NEUTRAL);
    assert!(cpu.fighters[popo.index()].mash.queue.is_empty());
    assert_eq!(cpu.fighters[nana.index()].mash.queue.current(), Some(Action::JAB));
    assert_eq!(pads(&mut cpu, nana, &attack), Inject::NEUTRAL);
    assert!(cpu.fighters[nana.index()].mash.queue.is_empty());

    let mut empty = Cpu::new(settings(&[]), 2);
    assert_eq!(frame(&mut empty, popo, &facts(WAIT)), (None, false), "idle without resolved constants");
}

fn cpu01_playback_stops_on_a_triggered_mash() {
    use model::cpu::playback::PlaybackState;
    let (mut cpu, key) = cpu_with(base(), &[("mash_state", actions(&[18])), ("mash_triggers", triggers(&[0]))]);
    cpu.playback = PlaybackState { running: true, ..PlaybackState::default() };
    let before = cpu.clone();
    assert!(cpu.reaction_interrupt(key, &facts(DAMAGE)));
    assert_eq!(cpu, before, "observation cannot advance the queue, press or weighted roll");
    cpu.settings.playback_mash = false;
    assert!(!cpu.reaction_interrupt(key, &facts(DAMAGE)));
    cpu.settings.playback_mash = true;
    assert_eq!(frame(&mut cpu, key, &facts(DAMAGE)), (None, true));
    assert!(cpu.fighters[key.index()].mash.queue.is_empty());
    // After the playback stopped the mash triggers again.
    cpu.playback = PlaybackState::default();
    frame(&mut cpu, key, &facts(DAMAGE));
    assert!(!cpu.fighters[key.index()].mash.queue.is_empty());
}

/// R2-4 (review R2): the CPU's mash waits for the save-state loading fact for as long as it is true and resumes
/// when it clears (the runtime copies `states::is_loading()` into `Cpu::save_loading` every frame).
fn r2_4_cpu_mash_waits_for_the_loading_fact_throughout_the_load() {
    let (mut cpu, key) = cpu_with(base(), &[("mash_state", actions(&[18])), ("mash_triggers", triggers(&[0]))]);
    for _ in 0..30 {
        cpu.save_loading = true;
        frame(&mut cpu, key, &facts(DAMAGE));
        assert!(cpu.fighters[key.index()].mash.queue.is_empty(), "no mash choice while a state loads");
    }
    cpu.save_loading = false;
    frame(&mut cpu, key, &facts(DAMAGE));
    assert!(!cpu.fighters[key.index()].mash.queue.is_empty());
}

/// rc.9: this module's cases in one table. Each case runs on its own thread, as the test harness ran it.
#[test]
fn case_table() {
    crate::test_table::run(&[
        ("cpu01_trigger_priority", cpu01_trigger_priority as fn()),
        ("cpu01_override_precedence", cpu01_override_precedence as fn()),
        ("cpu01_distance_thresholds", cpu01_distance_thresholds as fn()),
        ("cpu01_one_roll_per_situation", cpu01_one_roll_per_situation as fn()),
        ("cpu01_a_started_dodge_is_not_pressed_again", cpu01_a_started_dodge_is_not_pressed_again as fn()),
        ("cpu01_action_flags_table", cpu01_action_flags_table as fn()),
        ("cpu01_native_attack_result_releases_input_and_advances_followup", cpu01_native_attack_result_releases_input_and_advances_followup as fn()),
        ("cpu01_dash_attack_sequence", cpu01_dash_attack_sequence as fn()),
        ("cpu01_character_specific_completion", cpu01_character_specific_completion as fn()),
        ("cpu01_menu_disable_clears_queue", cpu01_menu_disable_clears_queue as fn()),
        ("cpu01_reset_clears_queue", cpu01_reset_clears_queue as fn()),
        ("cpu01_nana_and_missing_accessor", cpu01_nana_and_missing_accessor as fn()),
        ("cpu01_playback_stops_on_a_triggered_mash", cpu01_playback_stops_on_a_triggered_mash as fn()),
        ("r2_4_cpu_mash_waits_for_the_loading_fact_throughout_the_load", r2_4_cpu_mash_waits_for_the_loading_fact_throughout_the_load as fn()),
    ]);
}
