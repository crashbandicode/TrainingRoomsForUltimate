//! SPEC-cpu-07 (frame advantage, the frame-counter service and the reset bundle). The counters and the
//! hub are tested in `tests/cpu_core.rs` (`cpu07_should_delay`, `cpu07_tick_types_and_reset`,
//! `cpu07_single_tick_per_frame`, `state06_hub_order_clears_cpu_state`); this file has the measurement.

// rc.9 coverage: this file's cases run as one table (`case_table`, docs/COVERAGE-rc9.md).
use crate::model;

use model::cpu::advantage::{format_advantage, Tint, NOTIFICATION_FRAMES};
use model::cpu::state::Cpu;
use model::lra_reset::HubStep;
use model::settings::Snapshot;

fn cpu_on() -> Cpu {
    let mut snap = Snapshot::factory();
    snap.set("frame_advantage", &[1, 0]).unwrap();
    Cpu::new(model::cpu::settings::CpuSettings::from_snapshot(&snap), 3)
}

/// Run an exchange: the player is actionable from frame `p`, the CPU from frame `c`; returns what was
/// shown and on which frame.
fn exchange(cpu: &mut Cpu, p: u32, c: u32) -> Vec<(u32, i32)> {
    let mut shown = Vec::new();
    for frame in 0..(p.max(c) + 5) {
        cpu.tick_clock();
        if let Some(a) = cpu.frame_advantage(frame >= p, frame >= c, frame == 0, 0) {
            shown.push((frame, a));
        }
    }
    shown
}

fn cpu07_frame_advantage_math() {
    // The player recovers first: positive; the CPU first: negative; together: +0.
    let mut cpu = cpu_on();
    // Both start unactionable (frame 0 is not actionable for either when p, c > 0).
    assert_eq!(exchange(&mut cpu, 10, 15), vec![(15, 5)]);
    let mut cpu = cpu_on();
    assert_eq!(exchange(&mut cpu, 20, 12), vec![(20, -8)]);
    let mut cpu = cpu_on();
    assert_eq!(exchange(&mut cpu, 8, 8), vec![(8, 0)]);
    // One measurement per exchange: nothing is shown again while both stay actionable.
    let mut cpu = cpu_on();
    let first = exchange(&mut cpu, 4, 6);
    assert_eq!(first.len(), 1);
    for _ in 0..30 {
        cpu.tick_clock();
        assert_eq!(cpu.frame_advantage(true, true, false, 0), None);
    }
    // Colours and text.
    assert_eq!((Tint::of(-1).rgba(), Tint::of(0).rgba(), Tint::of(3).rgba()), ((200, 8, 8, 255), (0, 0, 0, 255), (31, 198, 0, 255)));
    let mut buf = [0u8; 12];
    for (value, text) in [(5, "+5"), (-12, "-12"), (0, "+0"), (123, "+123")] {
        let n = format_advantage(value, &mut buf);
        assert_eq!(std::str::from_utf8(&buf[..n]).unwrap(), text);
    }
    assert_eq!(NOTIFICATION_FRAMES, 60);
}

/// F14 (gamepad-crisp 2026-12-01: one forward smash that sent the CPU to the ledge posted 0, then 33, then 5, while the
/// frame strip measured the hit once): one hit gives one advantage, the frame strip's. The CPU's hang on the ledge, its
/// drop and its landing, with no new hit, give none.
fn cpu07_one_hit_gives_one_advantage_the_frame_strips() {
    use model::cpu::ids::{Table, C};
    use model::frame_strip::{Move, Sample, Tracker};
    use model::input_delay::MappedInputs;
    const DAMAGE: i32 = 71;
    const THROWN: i32 = 50;
    const GUARD: i32 = 29;
    const GUARD_DAMAGE: i32 = 30;
    /// Rows of (frames, P1 actionable, P1 throwing, the CPU actionable, in hitstop, its status), played into the
    /// notice's measurement and the frame strip alike: the events posted and the strip's advantage at the end.
    fn exchange(rows: &[(u32, bool, bool, bool, bool, i32)]) -> (Vec<i32>, Option<i32>) {
        let mut cpu = cpu_on();
        cpu.ids = Table::with(&[(C::StatusDamage, 70), (C::StatusDamageFall, 80), (C::StatusGuardDamage, 30)]);
        let mut strip = Tracker::new();
        let mut shown = Vec::new();
        for &(frames, p1_free, throwing, cpu_free, stop, status) in rows {
            for _ in 0..frames {
                cpu.tick_clock();
                shown.extend(cpu.frame_advantage(p1_free, cpu_free, stop, status));
                let p1 = Sample { actionable: p1_free, stop, named: throwing.then_some(Move::Throw), ..Sample::default() };
                let (shieldstun, shielding) = (status == GUARD_DAMAGE, status == GUARD || status == GUARD_DAMAGE);
                let body = Sample { actionable: cpu_free, stop, hitstun: status == DAMAGE, shieldstun, shielding, ..Sample::default() };
                strip.step(p1, body, MappedInputs::NEUTRAL);
            }
        }
        (shown, strip.advantage().map(|a| a.value))
    }
    // A forward smash sends the CPU to the ledge: it hangs, drops and lands.
    let ledge = exchange(&[
        (5, true, false, true, false, 0),
        (16, false, false, true, false, 0),
        (10, false, false, false, true, DAMAGE),
        (22, false, false, false, false, DAMAGE),
        (5, true, false, false, false, DAMAGE),
        (7, true, false, true, false, 0),
        (33, true, false, false, false, 0),
        (17, true, false, true, false, 0),
        (5, true, false, false, false, 0),
        (10, true, false, true, false, 0),
    ]);
    assert_eq!(ledge, (vec![5], Some(5)), "the hit, then the ledge hang, the drop and the landing");
    // Two hits of a combo, the player free between them: the last hit's advantage, once.
    let combo = exchange(&[
        (5, true, false, true, false, 0),
        (8, false, false, true, false, 0),
        (4, false, false, false, true, DAMAGE),
        (6, false, false, false, false, DAMAGE),
        (2, true, false, false, false, DAMAGE),
        (5, false, false, false, false, DAMAGE),
        (4, false, false, false, true, DAMAGE),
        (9, false, false, false, false, DAMAGE),
        (3, true, false, false, false, DAMAGE),
        (10, true, false, true, false, 0),
    ]);
    assert_eq!(combo, (vec![3], Some(3)), "a combo");
    // A throw: the release is hitstun without hitstop.
    let throw = exchange(&[
        (5, true, false, true, false, 0),
        (20, false, true, false, false, THROWN),
        (15, false, true, false, false, DAMAGE),
        (6, true, false, false, false, DAMAGE),
        (10, true, false, true, false, 0),
    ]);
    assert_eq!(throw, (vec![6], Some(6)), "a throw");
    // A jab on the CPU's shield: hitstop and shieldstun; the CPU is free first.
    let shield = exchange(&[
        (5, true, false, true, false, GUARD),
        (6, false, false, true, false, GUARD),
        (3, false, false, false, true, GUARD_DAMAGE),
        (4, false, false, false, false, GUARD_DAMAGE),
        (9, false, false, true, false, GUARD),
        (10, true, false, true, false, GUARD),
    ]);
    assert_eq!(shield, (vec![-9], Some(-9)), "a hit on shield");
}

fn cpu07_frame_advantage_gates() {
    // Off: no work, nothing shown; a mash set aborts a measurement in progress; no state kept.
    let mut off = Cpu::factory(1);
    for frame in 0..40 {
        off.tick_clock();
        assert_eq!(off.frame_advantage(frame > 10, frame > 20, false, 0), None);
    }
    assert!(!off.advantage.counting);
    let mut cpu = cpu_on();
    cpu.tick_clock();
    cpu.frame_advantage(false, false, true, 0);
    assert!(cpu.advantage.counting);
    let mut snap = Snapshot::factory();
    snap.set("frame_advantage", &[1, 0]).unwrap();
    let mut mash = vec![0u8; 30];
    mash[18] = 1;
    snap.set("mash_state", &mash).unwrap();
    cpu.publish(model::cpu::settings::CpuSettings::from_snapshot(&snap), 0);
    assert_eq!(cpu.frame_advantage(true, true, false, 0), None);
    assert!(!cpu.advantage.counting, "a non-empty Mash Toggles row aborts the measurement");
}

fn cpu07_reset_bundle_clears_the_measurement() {
    let mut cpu = cpu_on();
    cpu.tick_clock();
    cpu.frame_advantage(false, false, true, 0);
    assert!(cpu.advantage.counting);
    model::lra_reset::run_hub(|step| cpu.hub_step(step));
    assert!(!cpu.advantage.counting);
    // And a session clear.
    cpu.tick_clock();
    cpu.frame_advantage(false, false, true, 0);
    assert!(cpu.advantage.counting);
    cpu.clear_session();
    assert!(!cpu.advantage.counting);
    let _ = HubStep::Combo;
}

/// rc.9: this module's cases in one table. Each case runs on its own thread, as the test harness ran it.
#[test]
fn case_table() {
    crate::test_table::run(&[
        ("cpu07_frame_advantage_math", cpu07_frame_advantage_math as fn()),
        ("cpu07_one_hit_gives_one_advantage_the_frame_strips", cpu07_one_hit_gives_one_advantage_the_frame_strips as fn()),
        ("cpu07_frame_advantage_gates", cpu07_frame_advantage_gates as fn()),
        ("cpu07_reset_bundle_clears_the_measurement", cpu07_reset_bundle_clears_the_measurement as fn()),
    ]);
}
