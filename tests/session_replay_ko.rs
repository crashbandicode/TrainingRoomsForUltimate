//! Practice queue isolation when a fighter slot is reused in a match.

use super::{input, loaded, rng};
use crate::model::state::{machine::Role, record::Marker, settings::StateSettings};
use crate::model::{lobby_flag, scene};
use scene::session::{self, PracticeClock, Request, TRAINING_MELEE, TRAINING_MODE};

fn words(melee: u8, mode: u32) -> lobby_flag::Scene {
    lobby_flag::Scene {
        initialized: true,
        melee,
        mode,
    }
}

#[test]
fn real_match_ko_cannot_consume_old_save_or_load_with_autoload_on() {
    let settings = StateSettings {
        enable: true,
        autoload: true,
        ..StateSettings::default()
    };
    let ko = crate::model::state::machine::FrameIn {
        dead: true,
        ..input(0)
    };
    let battle = words(0x01, 0x0201_0000);

    // The same bound save and natural KO would start a real placement in admitted
    // practice. This control would be lost if the fixture were empty or Auto-load Off.
    let mut control = loaded();
    let mut control_rng = rng();
    let accepted = control.frame(&ko, &settings, &mut control_rng);
    assert!(accepted.stop_playback || accepted.costume_slot.is_some());
    assert!(control.is_loading());

    for (practice, native_training, mode) in [
        (
            scene::Scene::Training,
            true,
            words(TRAINING_MELEE, TRAINING_MODE),
        ),
        (scene::Scene::Lobby, false, words(0x0d, 0x0201_0000)),
    ] {
        let clock = PracticeClock::new();
        let save = Request::new();
        let load = Request::new();
        let mut machine = loaded();
        let baseline = machine.file.to_pretty();
        let mut match_rng = rng();
        let admitted = session::eligible(native_training, Some(mode), true);
        assert_eq!(admitted, Some(practice));
        assert!(clock
            .sample(clock.observe(), admitted, true, true)
            .is_none());
        let old = clock.current().unwrap();

        save.post(&clock, old, 1);
        load.post(&clock, old, 1);
        assert_eq!(save.peek(&clock), Some(1));
        assert_eq!(load.peek(&clock), Some(1));
        // A live placement started independently before the visible exit.
        let in_flight = machine.frame(&ko, &settings, &mut match_rng);
        assert!(in_flight.stop_playback || in_flight.costume_slot.is_some());

        // This native observation has the same entries and a still-set waiting flag.
        // Also exercise a stale native Training predicate against the fresh tuple.
        let observed = session::eligible(native_training, Some(battle), true);
        assert_eq!(observed, None);
        assert!(
            clock.owns(old),
            "the polling thread has not retired the old receipt yet"
        );
        assert_ne!(Some(old.scene()), observed);

        let end = clock
            .sample(clock.observe(), observed, true, false)
            .unwrap();
        assert!(!clock.owns(old));
        assert_eq!(clock.current(), None);
        // The old producers may resume during synchronous cleanup.
        save.post(&clock, old, 2);
        load.post(&clock, old, 2);
        assert_eq!(save.take(&clock), None);
        assert_eq!(load.take(&clock), None);
        machine.cancel_all();
        clock.finish(end);

        // The native callbacks keep running in the match. A late save and a late load
        // carry the old practice receipt. Neither can reach the state machine.
        assert!(clock
            .sample(clock.observe(), observed, true, false)
            .is_none());
        save.post(&clock, old, 3);
        load.post(&clock, old, 3);
        assert_eq!(save.take(&clock), None);
        assert_eq!(load.take(&clock), None);
        assert_eq!(clock.current(), None);
        // Mirror the native frame adapter with the real KO input. The
        // call-graph test binds this policy to the Switch-only entrypoint.
        let match_output = observed.and_then(|wanted| {
            clock
                .current()
                .filter(|receipt| receipt.scene() == wanted)
                .map(|_| machine.frame(&ko, &settings, &mut match_rng))
        });
        assert!(match_output.is_none());
        assert!(!machine.is_loading());
        assert_eq!(machine.marker(Role::Player, 0), Marker::NoAction);
        assert_eq!(machine.marker(Role::Cpu, 0), Marker::NoAction);
        assert_eq!(machine.file.to_pretty(), baseline);

        assert!(clock
            .sample(clock.observe(), admitted, true, true)
            .is_none());
        let next = clock.current().unwrap();
        assert_ne!(old, next);
        assert_eq!(save.take(&clock), None);
        assert_eq!(load.take(&clock), None);
        save.post(&clock, next, 4);
        load.post(&clock, next, 4);
        save.post(&clock, old, 5);
        load.post(&clock, old, 5);
        assert_eq!(save.take(&clock), Some(4));
        assert_eq!(load.take(&clock), Some(4));
    }
}
#[test]
fn native_match_and_vault_archives_keep_samples_while_practice_is_closed() {
    use crate::engine::macros::handoff::{
        FixedReplayId, FixedReplayTitle, LiveArchive, LiveEvent, LiveTokens, VaultArchive,
        VaultEvent,
    };
    use crate::engine::macros::{
        InputFrame, LiveFrame, LiveInput, PackedPose, ReplayFrame, StartState,
    };

    let clock = PracticeClock::new();
    assert!(clock
        .sample(clock.observe(), Some(scene::Scene::Training), true, true)
        .is_none());
    let old = clock.current().unwrap();
    let end = clock.sample(clock.observe(), None, true, false).unwrap();
    clock.finish(end);
    assert_eq!(clock.current(), None);

    // Both archives accept copied native observations while old practice work is rejected.
    let blocked = Request::new();
    blocked.post(&clock, old, 1);
    assert_eq!(blocked.take(&clock), None);
    let start = StartState::neutral(8, 0, 1.0);
    let pose = PackedPose([0x3456_789a, 0x000c_8012]);
    let mut live = LiveArchive::new();
    let key = LiveTokens::new().start_record(0);
    live.apply(1, LiveEvent::Start { key }, 0);
    live.apply(
        2,
        LiveEvent::Sample {
            key,
            entry: 1,
            tick: 20,
            stage_word: 0,
            sample: LiveFrame {
                input: LiveInput {
                    buttons: 7,
                    ..LiveInput::default()
                },
                pose,
                start,
                x: 1.0,
                y: 2.0,
                position_z: 3.0,
                speed_z: 0.0,
                body: 99,
            },
        },
        0,
    );
    live.apply(3, LiveEvent::Finish { partial: false }, 0);
    live.apply(4, LiveEvent::Bind { save: 1, key }, 0);
    let commit = live
        .apply(
            5,
            LiveEvent::Commit {
                save: 1,
                miis: false,
                id: FixedReplayId::new("Replay-1").unwrap(),
                title: FixedReplayTitle::new(&[b'V' as u16]).unwrap(),
            },
            0,
        )
        .unwrap();
    assert_eq!(commit.session.tracks[0].frames[0].input.buttons, 7);
    assert_eq!(commit.session.tracks[0].frames[0].pose, pose);
    assert!(!commit.session.truncated);

    let vault_mode = words(0, 0x0501_0100);
    assert_eq!(session::eligible(false, Some(vault_mode), true), None);
    let mut vault = VaultArchive::new();
    vault.apply(VaultEvent::Begin { epoch: 1 }, 0);
    vault.apply(
        VaultEvent::Sample {
            epoch: 1,
            entry: 1,
            quantized: false,
            sample: ReplayFrame {
                input: InputFrame::default(),
                pose,
                start,
                x: 1.0,
                y: 2.0,
            },
        },
        0,
    );
    vault.apply(
        VaultEvent::End {
            epoch: 1,
            truncated: false,
        },
        0,
    );
    assert_eq!(vault.session.tracks[0].frames[0].pose, pose);
    assert!(!vault.session.truncated);
    assert_eq!(clock.current(), None);
}


#[test]
fn waiting_task_keeps_its_step_only_within_the_session_that_armed_it() {
    let clock = PracticeClock::new();
    let hold = Request::new();
    let lobby = Some(crate::model::scene::Scene::Lobby);
    clock.sample(clock.observe(), lobby, true, true);
    let first = clock.current().unwrap();
    hold.post(&clock, first, 0);
    assert_eq!(hold.update(&clock, first, |_| 1), Some(0));
    let end = clock.sample(clock.observe(), None, false, false).unwrap();
    assert_eq!(hold.update(&clock, first, |_| 0), None);
    clock.finish(end);
    clock.sample(clock.observe(), lobby, true, true);
    let second = clock.current().unwrap();
    assert_ne!(first, second);
    hold.post(&clock, second, 0);
    assert_eq!(hold.update(&clock, first, |_| 1), None);
    assert_eq!(hold.update(&clock, second, |b| b), Some(0));
}

#[test]
fn an_old_item_poll_cannot_consume_a_reused_players_new_item_choice() {
    let clock = PracticeClock::new();
    let queued = Request::new();
    clock.sample(clock.observe(), Some(scene::Scene::Training), true, true);
    let old = clock.current().unwrap();
    queued.post(&clock, old, 8);
    let departed = clock.sample(clock.observe(), None, false, false).unwrap();
    clock.finish(departed);
    clock.sample(clock.observe(), Some(scene::Scene::Training), true, true);
    let new = clock.current().unwrap();
    queued.post(&clock, new, 22);
    assert_eq!(queued.take_for(&clock, old), None);
    assert_eq!(queued.take_for(&clock, new), Some(22));
}
