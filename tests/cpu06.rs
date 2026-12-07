//! SPEC-cpu-06 (aerial timing, throws and pummels, attack angle, fast fall, full hop, crouch) and the
//! decisions it carries: B5 / N4 (throws yield to a recording), B6, B8 (the angle only applies to
//! mash-driven attacks), B11 (a changed Throw Options row re-rolls the held case), N3 (delay ranges).
//! Test names are the spec's §9 rows; `cpu06_roll_points` is in `tests/cpu_core.rs`.

// rc.9 coverage: this file's cases run as one table (`case_table`, docs/COVERAGE-rc9.md).
use crate::model;

use model::cpu::command::CmdFacts;
use model::cpu::facts::FrameFacts;
use model::cpu::ids::{self, Table, C};
use model::cpu::mash::Action;
use model::cpu::playback::PlaybackState;
use model::cpu::role::FighterKey;
use model::cpu::settings::{CpuSettings, DelayRow};
use model::cpu::state::Cpu;
use model::cpu::status::Situation;
use model::menu::reroll;
use model::recording::Inject;
use model::settings::Snapshot;

fn c(i: usize) -> C {
    assert!(i < ids::COUNT);
    // SAFETY: `C` is a fieldless `repr(u16)` enum numbered from 0; every value below COUNT is one.
    unsafe { std::mem::transmute::<u16, C>(i as u16) }
}

fn table() -> Table {
    let all: Vec<(C, i32)> = (0..ids::COUNT).map(|i| (c(i), 1000 + i as i32)).collect();
    Table::with(&all)
}

fn settings(rows: &[(&str, Vec<u8>)]) -> CpuSettings {
    let mut snap = Snapshot::factory();
    for (id, row) in rows {
        snap.set(id, row).unwrap();
    }
    CpuSettings::from_snapshot(&snap)
}

fn delay(at: &[usize]) -> Vec<u8> {
    let mut row = vec![0u8; 31];
    for i in at {
        row[*i] = 1;
    }
    row
}

fn cpu_with(rows: &[(&str, Vec<u8>)]) -> (Cpu, FighterKey) {
    let mut cpu = Cpu::new(settings(rows), 66);
    cpu.ids = table();
    let key = FighterKey::new(1, false).unwrap();
    cpu.fighters[key.index()].pending = 0;
    (cpu, key)
}

fn st(c: C) -> i32 {
    table().get(c)
}

const ATTACK: u32 = 0x1;
const JUMP: u32 = 0x4;

fn air(status: C) -> CmdFacts {
    CmdFacts {
        status: st(status),
        situation: Situation::Air,
        actionable: status != C::StatusAttackAir,
        cont_attack_air: true,
        ..CmdFacts::default()
    }
}

fn ground(status: C) -> CmdFacts {
    CmdFacts { status: st(status), situation: Situation::Ground, actionable: status == C::StatusWait, ..CmdFacts::default() }
}

fn reaction(cpu: &mut Cpu, key: FighterKey, facts: &CmdFacts) -> Option<Inject> {
    let (write, interrupt) = cpu.reaction_frame(key, facts, 1, Inject::NEUTRAL);
    assert!(!interrupt);
    write
}

fn buttons(pad: Option<Inject>) -> u32 {
    pad.map_or(0, |p| p.buttons)
}

fn cpu06_aerial_delay_rules() {
    let (mut cpu, key) = cpu_with(&[("aerial_delay", delay(&[10]))]);
    cpu.fighters[key.index()].mash.queue.push(Action::NAIR);
    cpu.fighters[key.index()].mash.rolled.aerial_delay = 10;
    let enabled = air(C::StatusFall);
    let disabled = CmdFacts { cont_attack_air: false, ..enabled };
    for _ in 0..20 {
        cpu.tick_clock();
        assert_eq!(buttons(reaction(&mut cpu, key, &disabled)), 0);
    }
    assert_eq!(cpu.fighters[key.index()].counters.count(model::cpu::counter::CounterId::Aerial), 0);
    let at = (0..30).find(|_| {
        cpu.tick_clock();
        buttons(reaction(&mut cpu, key, &enabled)) & ATTACK != 0
    });
    assert_eq!(at, Some(10));
    assert_eq!(cpu.fighters[key.index()].mash.queue.current(), Some(Action::NAIR));
    assert_eq!(reaction(&mut cpu, key, &air(C::StatusAttackAir)), Some(Inject::NEUTRAL));
    assert!(cpu.fighters[key.index()].mash.queue.is_empty());

    let (mut cpu, key) = cpu_with(&[]);
    cpu.fighters[key.index()].mash.queue.push(Action::FAIR);
    let pad = reaction(&mut cpu, key, &enabled).unwrap();
    assert_eq!((pad.buttons, pad.stick_x, pad.stick_y), (ATTACK, 1.0, 0.0));
    let native = air(C::StatusAttackAir);
    cpu.fighters[key.index()].mash.rolled.aerial_delay = 30;
    assert_eq!(buttons(reaction(&mut cpu, key, &native)), 0);
    assert!(cpu.fighters[key.index()].mash.queue.is_empty(), "the observed attack completes before the delay check");
    assert_eq!(reaction(&mut cpu, key, &native), None, "a started aerial is not pressed again");
}

fn cpu06_falling_aerial() {
    let (mut cpu, key) = cpu_with(&[]);
    cpu.fighters[key.index()].mash.queue.push(Action::NAIR);
    cpu.fighters[key.index()].mash.rolled.falling_aerial = true;
    let rising = air(C::StatusJumpAerial);
    assert_eq!(buttons(reaction(&mut cpu, key, &rising)), 0, "withheld while rising");
    let falling = CmdFacts { falling: true, ..rising };
    assert_eq!(buttons(reaction(&mut cpu, key, &falling)), ATTACK, "pressed once the gravity speed is negative");
}

fn cpu06_full_hop_hold() {
    // Every grounded aerial starts with a real Jump. The game sees its directional Attack in
    // the air, or the short-hop shortcut when no aerial delay or falling gate requires waiting.
    for action in [Action::NAIR, Action::FAIR, Action::BAIR, Action::UAIR, Action::DAIR] {
        let (mut cpu, key) = cpu_with(&[]);
        cpu.fighters[key.index()].mash.queue.push(action);
        let start = buttons(reaction(&mut cpu, key, &ground(C::StatusWait)));
        assert!(start == JUMP || start == (JUMP | ATTACK), "{action:?}: grounded pad {start:#x}");
    }

    let (mut cpu, key) = cpu_with(&[]);
    cpu.fighters[key.index()].mash.queue.push(Action::UAIR);
    cpu.fighters[key.index()].mash.rolled.full_hop = true;
    assert_eq!(buttons(reaction(&mut cpu, key, &ground(C::StatusWait))), JUMP);
    let squat = ground(C::StatusJumpSquat);
    for _ in 0..3 {
        cpu.tick_clock();
        assert_eq!(buttons(reaction(&mut cpu, key, &squat)), JUMP, "hold throughout the full-hop squat");
    }
    let airborne = air(C::StatusJump);
    let pad = reaction(&mut cpu, key, &airborne).unwrap();
    assert_eq!((pad.buttons, pad.stick_x, pad.stick_y), (ATTACK, 0.0, 1.0));
    assert_eq!(buttons(reaction(&mut cpu, key, &air(C::StatusAttackAir))), 0);

    let (mut cpu, key) = cpu_with(&[]);
    cpu.fighters[key.index()].mash.queue.push(Action::UAIR);
    cpu.fighters[key.index()].mash.rolled.aerial_delay = 2;
    assert_eq!(buttons(reaction(&mut cpu, key, &ground(C::StatusWait))), JUMP);
    assert_eq!(buttons(reaction(&mut cpu, key, &squat)), 0, "release Jump to preserve short hop");
    cpu.playback = PlaybackState { running: true, ..PlaybackState::default() };
    assert_eq!(reaction(&mut cpu, key, &airborne), None, "the playback owns the pad");
}

fn cpu06_fast_fall_rules() {
    let (mut cpu, key) = cpu_with(&[("fast_fall_delay", delay(&[5]))]);
    cpu.fighters[key.index()].mash.rolled.fast_fall = true;
    let fall = st(C::StatusFall);
    let frame = |cpu: &mut Cpu, falling: bool, status: i32, dive: bool| {
        cpu.tick_clock();
        cpu.frame(key, &FrameFacts { status, situation: Situation::Air, falling, reserve_dive: dive, ..FrameFacts::default() }).fast_fall
    };
    // The delay is rolled at the apex, every frame until the fall begins; nothing yet.
    assert!(!frame(&mut cpu, false, fall, false));
    assert_eq!(cpu.fighters[key.index()].mash.rolled.fast_fall_delay, 5);
    // Falling: waits 5 frames, then the flag and the flash once.
    let mut at = None;
    for n in 0..12 {
        if frame(&mut cpu, true, fall, false) {
            at = Some(n);
            break;
        }
    }
    assert_eq!(at, Some(5));
    // Already reserved: nothing. Wrong status: nothing. Playback: nothing.
    assert!(!frame(&mut cpu, true, fall, true));
    assert!(!frame(&mut cpu, true, st(C::StatusEscapeAir), false));
    cpu.playback = PlaybackState { running: true, ..PlaybackState::default() };
    assert!(!frame(&mut cpu, true, fall, false));
    // N3: a set range is picked uniformly (fast fall delay range).
    let s = settings(&[("fast_fall_delay_range", vec![2, 4])]);
    assert_eq!(s.fast_fall_delay, DelayRow::Range { min: 2, max: 4, step: 1 });
}

/// rc.12 (the operator 2026-11-13: "it's supposed to do so at the peak of the hop not later"; terra-gif-1
/// fast-fall-boot2: the spark one frame before the landing): a hop stays in Jump or Jump Aerial past its apex, so the
/// fast fall comes on the first falling frame (plus the delay) in every airborne status that takes a dive.
fn cpu06_fast_fall_at_the_apex_of_a_hop() {
    for (status, delay_at) in [(C::StatusJump, 0usize), (C::StatusJumpAerial, 0), (C::StatusJump, 3), (C::StatusFallAerial, 2)] {
        let (mut cpu, key) = cpu_with(&[("fast_fall_delay", delay(&[delay_at]))]);
        cpu.fighters[key.index()].mash.rolled.fast_fall = true;
        let frame = |cpu: &mut Cpu, falling: bool| {
            cpu.tick_clock();
            cpu.frame(key, &FrameFacts { status: st(status), situation: Situation::Air, falling, ..FrameFacts::default() }).fast_fall
        };
        // Rising: nothing.
        for _ in 0..4 {
            assert!(!frame(&mut cpu, false), "{status:?} rising");
        }
        // The apex: the first falling frame, plus the delay.
        let at = (0..12).find(|_| frame(&mut cpu, true));
        assert_eq!(at, Some(delay_at), "{status:?} delay {delay_at}");
    }
}

/// F13 (rv-film 2026-11-30, ledger row 94: at Game speed 1/4, Fast Fall Delay 20 fired 77 updates after the apex, 19 1/4
/// game frames): a delay lasts exactly its frames of game time from the frame step that starts it, whatever part of a
/// game frame the updates before it had run.
fn cpu06_a_delay_is_exact_game_frames_at_a_slowed_speed() {
    use model::cpu::counter::CounterId;
    use model::game_speed::Speed;
    // The runtime's order on the primary CPU body (`features::cpu::fighter_frame`): the clock's update, then the frame.
    let hop = |speed: Speed, rising: usize| {
        let (mut cpu, key) = cpu_with(&[("fast_fall_delay", delay(&[20]))]);
        cpu.fighters[key.index()].mash.rolled.fast_fall = true;
        let update = |cpu: &mut Cpu, falling: bool| {
            cpu.tick_update(speed);
            cpu.frame(key, &FrameFacts { status: st(C::StatusJump), situation: Situation::Air, falling, ..FrameFacts::default() }).fast_fall
        };
        for _ in 0..rising {
            assert!(!update(&mut cpu, false), "rising");
        }
        // Updates from the apex (the first falling update) to the fast fall.
        (0..400).find(|_| update(&mut cpu, true))
    };
    // 1/4: four updates a game frame. One to four rising updates put the apex on each part of the old shared clock.
    assert_eq!([1, 2, 3, 4].map(|rising| hop(Speed::Quarter, rising)), [Some(80); 4]);
    assert_eq!([1, 2].map(|rising| hop(Speed::Half, rising)), [Some(40); 2]);
    assert_eq!(hop(Speed::X1, 3), Some(20));
    // The rows the game asks about on its own frame steps, before that update's clock (Aerial, Throw and Pummel Delay, from
    // the command hook) were exact before F13 and stay exact.
    let asked_on_steps = |before: usize| {
        let (mut cpu, key) = cpu_with(&[]);
        for _ in 0..before {
            cpu.tick_update(Speed::Quarter);
        }
        let mut steps = 0;
        while cpu.fighters[key.index()].counters.get(CounterId::Throw).should_delay(20) {
            for _ in 0..4 {
                cpu.tick_update(Speed::Quarter);
            }
            steps += 1;
        }
        steps
    };
    assert_eq!([0, 1, 2, 3].map(asked_on_steps), [20; 4]);
}

fn cpu06_attack_angle() {
    for (angle, y) in [(Some(1), 0.35), (Some(2), -0.35), (Some(0), 0.0), (None, 0.0)] {
        let (mut cpu, key) = cpu_with(&[]);
        cpu.fighters[key.index()].mash.queue.push(Action::F_TILT);
        cpu.fighters[key.index()].mash.rolled.attack_angle = angle;
        let wait = ground(C::StatusWait);
        let pad = reaction(&mut cpu, key, &wait).unwrap();
        assert_eq!((pad.buttons, pad.stick_x, pad.stick_y), (ATTACK, 0.6, y));

        let tilt = ground(C::StatusAttackS3);
        cpu.tick_clock();
        if let Some(tail) = reaction(&mut cpu, key, &tilt) {
            assert_eq!((tail.buttons, tail.stick_x, tail.stick_y), (0, 0.6, y));
        }
        assert!(cpu.fighters[key.index()].mash.queue.is_empty(), "the observed tilt completes the reaction");
        assert_eq!(cpu.command_flags(key, false, &tilt), Default::default());
        for _ in 0..10 {
            cpu.tick_clock();
            assert_eq!(reaction(&mut cpu, key, &tilt), None, "the game owns the move once it starts");
        }
        assert_eq!(reaction(&mut cpu, key, &wait), None);
        assert_eq!(reaction(&mut cpu, key, &tilt), None, "an unrelated native tilt has no angle input");
    }

    let (mut cpu, key) = cpu_with(&[]);
    cpu.fighters[key.index()].mash.queue.push(Action::F_TILT);
    cpu.fighters[key.index()].mash.rolled.attack_angle = Some(1);
    cpu.playback = PlaybackState { running: true, ..PlaybackState::default() };
    assert_eq!(reaction(&mut cpu, key, &ground(C::StatusWait)), None, "the playback owns the pad");
    cpu.playback = PlaybackState::default();
    let cliff = CmdFacts { situation: Situation::Cliff, actionable: false, ..ground(C::StatusWait) };
    assert_eq!(reaction(&mut cpu, key, &cliff), None, "no angled attack while on the ledge");
}

/// rc.13 (the operator 2026-11-14: "drifting options for aerial mashed"): the rolled drift holds the stick only on the
/// mashed aerial's airborne frames; In and Out follow you, Forward and Back the CPU's facing.
fn cpu06_aerial_drift() {
    let (mut cpu, key) = cpu_with(&[]);
    let seen = |cpu: &mut Cpu, status: C, situation: Situation| {
        cpu.frame(key, &FrameFacts { status: st(status), situation, ..FrameFacts::default() });
        let facts = if situation == Situation::Air { air(status) } else { ground(status) };
        reaction(cpu, key, &facts);
    };
    cpu.fighters[key.index()].mash.queue.push(Action::FAIR);
    cpu.fighters[key.index()].mash.rolled.drift = Some(1);
    seen(&mut cpu, C::StatusJumpAerial, Situation::Air);
    assert_eq!(cpu.aerial_drift(key, 10.0, 1.0), None, "not on the jump before the aerial");
    seen(&mut cpu, C::StatusAttackAir, Situation::Air);
    assert!(cpu.fighters[key.index()].mash.queue.is_empty());
    seen(&mut cpu, C::StatusAttackAir, Situation::Air);
    assert_eq!(cpu.aerial_drift(key, 10.0, -1.0), Some(Some(1.0)), "In: toward you, on your right");
    assert_eq!(cpu.aerial_drift(key, -10.0, -1.0), Some(Some(-1.0)), "In: toward you, on your left");
    for (drift, x) in [(2, -1.0), (3, -1.0), (4, 1.0)] {
        cpu.fighters[key.index()].mash.rolled.drift = Some(drift);
        assert_eq!(cpu.aerial_drift(key, 10.0, -1.0), Some(Some(x)), "Out, Forward, Back ({drift})");
    }
    cpu.fighters[key.index()].mash.rolled.drift = None;
    assert_eq!(cpu.aerial_drift(key, 10.0, 1.0), Some(None), "no drift rolled: the aerial is still reported");
    cpu.fighters[key.index()].mash.rolled.drift = Some(1);
    cpu.playback = PlaybackState { running: true, ..PlaybackState::default() };
    assert_eq!(cpu.aerial_drift(key, 10.0, 1.0), None, "a playback has the stick");
    cpu.playback = PlaybackState::default();
    seen(&mut cpu, C::StatusLanding, Situation::Ground);
    assert_eq!(cpu.aerial_drift(key, 10.0, 1.0), None, "not in the landing");
    seen(&mut cpu, C::StatusAttackAir, Situation::Air);
    assert_eq!(cpu.aerial_drift(key, 10.0, 1.0), None, "a native aerial after the mash's");
    // Fast Fall and its delay keep their frame: the same hop with and without a drift.
    let dive_at = |drift: Option<usize>| {
        let (mut cpu, key) = cpu_with(&[("fast_fall_delay", delay(&[3]))]);
        let rolled = &mut cpu.fighters[key.index()].mash.rolled;
        (rolled.fast_fall, rolled.drift) = (true, drift);
        cpu.fighters[key.index()].mash.queue.push(Action::FAIR);
        assert_eq!(buttons(reaction(&mut cpu, key, &air(C::StatusFall))), ATTACK);
        reaction(&mut cpu, key, &air(C::StatusAttackAir));
        (0..16).find(|n| {
            cpu.tick_clock();
            let f = FrameFacts { status: st(C::StatusAttackAir), situation: Situation::Air, falling: *n >= 4, ..FrameFacts::default() };
            cpu.frame(key, &f).fast_fall
        })
    };
    assert_eq!(dive_at(Some(1)), Some(7));
    assert_eq!(dive_at(Some(1)), dive_at(None));
}

fn cpu06_crouch_statuses() {
    let (mut cpu, key) = cpu_with(&[("crouch", vec![1, 0])]);
    for status in [C::StatusWait, C::StatusSquat, C::StatusSquatB, C::StatusSquatF, C::StatusSquatRv, C::StatusSquatWait] {
        cpu.frame(key, &FrameFacts { status: st(status), ..FrameFacts::default() });
        assert_eq!(cpu.crouch_stick(key), Some(-1.0), "{status:?}");
    }
    cpu.frame(key, &FrameFacts { status: st(C::StatusFall), ..FrameFacts::default() });
    assert_eq!(cpu.crouch_stick(key), None);
    let (mut cpu, key) = cpu_with(&[]);
    cpu.frame(key, &FrameFacts { status: st(C::StatusWait), ..FrameFacts::default() });
    assert_eq!(cpu.crouch_stick(key), None, "Crouch Off");
}

fn holding() -> CmdFacts {
    CmdFacts { cont_throw_hi: true, ..ground(C::StatusCatchWait) }
}

fn cpu06_throw_state_machine() {
    // Up throw after 30 frames, pummelling from frame 10 while it waits; the throw bits come on the
    // category-2 query; the mash after the throw ignores the triggers.
    let mut mash = vec![0u8; 30];
    mash[18] = 1;
    let mut throw = vec![0u8; 5];
    throw[3] = 1;
    let (mut cpu, key) = cpu_with(&[
        ("throw_state", throw),
        ("throw_delay", delay(&[6])),   // 30 frames at step 5
        ("pummel_delay", delay(&[2])),  // 10 frames
        ("mash_state", mash),
        ("mash_triggers", vec![0; 17]),
    ]);
    let hold = holding();
    let catch_attack = st(C::StatusCatchAttack);
    let mut pummels = 0;
    let mut thrown_at = None;
    for n in 0..60 {
        cpu.tick_clock();
        let out = cpu.command_flags(key, true, &hold);
        if out.request_status == Some(catch_attack) {
            pummels += 1;
            assert!(n >= 10, "no pummel before its delay");
        }
        if out.bits == st(C::FlagThrowHi) as u32 {
            thrown_at = Some(n);
            break;
        }
    }
    assert_eq!(thrown_at, Some(30));
    assert!(pummels > 0);
    assert_eq!(cpu.fighters[key.index()].mash.queue.current().map(|a| a.0), Some(18), "the mash after the throw ignores triggers");
    // Not holding anyone: everything is forgotten.
    cpu.command_flags(key, true, &ground(C::StatusWait));
    assert_eq!(cpu.fighters[key.index()].throw, model::cpu::throw::Throw::new());
    // Case None with no Pummel Delay: the CPU just holds; a missing CONT_THROW_HI: nothing.
    let (mut cpu, key) = cpu_with(&[]);
    let hold = holding();
    for _ in 0..40 {
        cpu.tick_clock();
        let out = cpu.command_flags(key, true, &hold);
        assert_eq!((out.bits, out.request_status), (0, None));
    }
    let (mut cpu, key) = cpu_with(&[("throw_state", vec![0, 1, 0, 0, 0])]);
    let no_term = CmdFacts { cont_throw_hi: false, ..holding() };
    assert_eq!(cpu.command_flags(key, true, &no_term).bits, 0);
    // Pummelling is off by default (an empty Pummel Delay row): a long delay never pummels.
    let (mut cpu, key) = cpu_with(&[("throw_state", vec![0, 1, 0, 0, 0]), ("throw_delay", delay(&[20]))]);
    let hold = holding();
    for _ in 0..40 {
        cpu.tick_clock();
        assert_eq!(cpu.command_flags(key, true, &hold).request_status, None);
    }
}

fn cpu06_throw_none_pummels_until_the_grab_ends() {
    // Operator 2026-11-13 (TR4): with Throw None (the default) a Pummel Delay still pummels. The CPU never throws, so
    // it pummels every Pummel Delay frames, as it does while waiting out a Throw Delay, until the game ends the grab
    // (the held fighter breaks free).
    let (mut cpu, key) = cpu_with(&[("pummel_delay", delay(&[2]))]); // 10 frames
    let hold = holding();
    let catch_attack = st(C::StatusCatchAttack);
    let (mut first, mut last, mut pummels) = (None, 0, 0);
    for n in 0..200 {
        cpu.tick_clock();
        let out = cpu.command_flags(key, true, &hold);
        assert_eq!(out.bits, 0, "Throw None never throws");
        if out.request_status == Some(catch_attack) {
            assert!(n >= 10, "no pummel before its delay");
            first.get_or_insert(n);
            (last, pummels) = (n, pummels + 1);
        }
    }
    assert!(first.is_some(), "Throw None with a Pummel Delay pummels");
    assert!(pummels >= 15 && last >= 180, "it keeps pummelling while it holds: {pummels}, the last at {last}");
    // The grab ended: the next one starts over.
    cpu.command_flags(key, true, &ground(C::StatusWait));
    assert_eq!(cpu.fighters[key.index()].throw, model::cpu::throw::Throw::new());
}

fn cpu06_throw_options_change_rerolls_held_case() {
    // B11: the CPU holds someone with Back Throw held; the menu changes the row to Forward Throw; the
    // case is cleared at once and rolled again in the same hold; the held delays are unchanged.
    let (mut cpu, key) = cpu_with(&[("throw_state", vec![0, 0, 1, 0, 0]), ("throw_delay", delay(&[4]))]);
    let hold = holding();
    for _ in 0..5 {
        cpu.tick_clock();
        cpu.command_flags(key, true, &hold);
    }
    assert_eq!(cpu.fighters[key.index()].throw.case, Some(2));
    let delay_before = cpu.fighters[key.index()].throw.delay;
    cpu.publish(settings(&[("throw_state", vec![0, 1, 0, 0, 0]), ("throw_delay", delay(&[4]))]), reroll::THROW_OPTIONS);
    assert_eq!(cpu.fighters[key.index()].throw.case, None);
    assert_eq!(cpu.fighters[key.index()].throw.delay, delay_before);
    let mut bits = 0;
    for _ in 0..40 {
        cpu.tick_clock();
        bits = cpu.command_flags(key, true, &hold).bits;
        if bits != 0 {
            break;
        }
    }
    assert_eq!(bits, st(C::FlagThrowF) as u32, "the new option comes out in the same hold");
}

fn cpu06_throw_yields_to_playback() {
    let mut throw = vec![0u8; 5];
    throw[1] = 1;
    let (mut cpu, key) = cpu_with(&[("throw_state", throw.clone())]);
    let hold = holding();
    cpu.playback = PlaybackState { running: true, ..PlaybackState::default() };
    assert_eq!(cpu.command_flags(key, true, &hold).bits, 0, "the recording wins by default");
    cpu.playback = PlaybackState::default();
    assert_ne!(cpu.command_flags(key, true, &hold).bits, 0);
    let (mut cpu, key) = cpu_with(&[("throw_state", throw), ("settings_override_playback", vec![1, 0])]);
    let hold = holding();
    cpu.playback = PlaybackState { running: true, ..PlaybackState::default() };
    assert_ne!(cpu.command_flags(key, true, &hold).bits, 0, "Settings override playback On: the throw settings win");
}

fn cpu06_range_picks_and_exclusive_rows() {
    // N3: ranges for the four delay rows of this spec; a set Pummel Delay range turns pummelling on.
    let s = settings(&[
        ("aerial_delay_range", vec![5, 15]),
        ("throw_delay_range", vec![4, 8]),
        ("pummel_delay_range", vec![0, 2]),
    ]);
    assert_eq!(s.aerial_delay, DelayRow::Range { min: 5, max: 15, step: 1 });
    assert_eq!(s.throw_delay, DelayRow::Range { min: 20, max: 40, step: 5 });
    assert_eq!(s.pummel_delay, DelayRow::Range { min: 0, max: 10, step: 5 });
    assert!(s.pummel_delay.is_set());
    assert!(!settings(&[]).pummel_delay.is_set());
}

fn cpu06_per_fighter_state() {
    // B6: Popo's held throw does not leak into Nana's.
    let (mut cpu, popo) = cpu_with(&[("throw_state", vec![0, 1, 0, 0, 0])]);
    let nana = FighterKey::new(1, true).unwrap();
    cpu.command_flags(popo, true, &holding());
    assert!(cpu.fighters[popo.index()].throw.case.is_some());
    assert!(cpu.fighters[nana.index()].throw.case.is_none());
}

/// rc.9: this module's cases in one table. Each case runs on its own thread, as the test harness ran it.
#[test]
fn case_table() {
    crate::test_table::run(&[
        ("cpu06_aerial_delay_rules", cpu06_aerial_delay_rules as fn()),
        ("cpu06_falling_aerial", cpu06_falling_aerial as fn()),
        ("cpu06_full_hop_hold", cpu06_full_hop_hold as fn()),
        ("cpu06_fast_fall_rules", cpu06_fast_fall_rules as fn()),
        ("cpu06_fast_fall_at_the_apex_of_a_hop", cpu06_fast_fall_at_the_apex_of_a_hop as fn()),
        ("cpu06_a_delay_is_exact_game_frames_at_a_slowed_speed", cpu06_a_delay_is_exact_game_frames_at_a_slowed_speed as fn()),
        ("cpu06_attack_angle", cpu06_attack_angle as fn()),
        ("cpu06_aerial_drift", cpu06_aerial_drift as fn()),
        ("cpu06_crouch_statuses", cpu06_crouch_statuses as fn()),
        ("cpu06_throw_state_machine", cpu06_throw_state_machine as fn()),
        ("cpu06_throw_none_pummels_until_the_grab_ends", cpu06_throw_none_pummels_until_the_grab_ends as fn()),
        ("cpu06_throw_options_change_rerolls_held_case", cpu06_throw_options_change_rerolls_held_case as fn()),
        ("cpu06_throw_yields_to_playback", cpu06_throw_yields_to_playback as fn()),
        ("cpu06_range_picks_and_exclusive_rows", cpu06_range_picks_and_exclusive_rows as fn()),
        ("cpu06_per_fighter_state", cpu06_per_fighter_state as fn()),
    ]);
}
