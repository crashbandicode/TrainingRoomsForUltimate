use super::{chord, fixture, host, poll, tick, HostGuard, InputFrame, LoopCount, Role};
use crate::model::state::costume_restore::recording_blocks_swap;

#[test]
fn session_swap_admission_blocks_ordinary_requests_during_either_infinite_library_run() {
    for role in [Role::Player, Role::Cpu] {
        let _guard = HostGuard::new();
        let f = fixture(false, LoopCount::Infinite, &[8]);
        tick(&f.root);
        assert!(!host::roster_occupied());
        chord(role);
        assert!(
            host::roster_occupied(),
            "{role:?} Play waits for the worker"
        );
        tick(&f.root);

        // Use input from the real host run through more than one pass. An
        // ordinary refusal must leave it active, and an owned reload may proceed.
        for frame in 0..18 {
            assert_eq!(
                host::playback_roles(),
                [role == Role::Player, role == Role::Cpu]
            );
            assert!(
                recording_blocks_swap(false, host::roster_occupied()),
                "{role:?} frame {frame}"
            );
            assert!(!recording_blocks_swap(true, host::roster_occupied()));
            assert!(
                poll(role).is_some(),
                "{role:?} lost playback at frame {frame}"
            );
            tick(&f.root);
        }

        chord(role);
        tick(&f.root);
        assert!(
            !host::roster_occupied(),
            "{role:?} released admission after Stop"
        );
    }
}

#[test]
fn session_swap_admission_blocks_active_takes_until_they_are_discarded() {
    for role in [Role::Player, Role::Cpu] {
        let _guard = HostGuard::new();
        let f = fixture(false, LoopCount::Finite(1), &[8]);
        tick(&f.root);
        host::set_record_role(role);
        host::on_chords(true, false, false);
        let active = host::capture_role();
        assert_ne!(active, 0);
        host::push_capture(
            active,
            InputFrame {
                buttons: 1,
                ..InputFrame::default()
            },
        );
        assert_eq!(host::captured_frames(), 1);
        assert!(recording_blocks_swap(false, host::roster_occupied()));
        assert!(!recording_blocks_swap(true, host::roster_occupied()));
        assert_eq!(host::captured_frames(), 1);

        host::note_load();
        tick(&f.root);
        assert!(!host::roster_occupied());
        assert_eq!(host::captured_frames(), 0);
    }
}

#[test]
fn session_swap_admission_keeps_owned_clip_reloads_available_but_blocks_ordinary_swaps() {
    let _guard = HostGuard::new();
    let f = fixture(false, LoopCount::Finite(1), &[24]);
    tick(&f.root);
    host::request_clip_preview(super::recording("Editor clip", 4), Role::Cpu);
    assert!(matches!(
        tick(&f.root).home,
        Some(host::HomeWarp::Start { .. })
    ));
    assert!(host::previewing());
    assert!(recording_blocks_swap(false, host::roster_occupied()));
    assert!(!recording_blocks_swap(true, host::roster_occupied()));

    host::warp_landed();
    tick(&f.root);
    assert_eq!(poll(Role::Cpu).map(|frame| frame.buttons), Some(1));
    host::stop_preview();
    tick(&f.root);
    host::warp_landed();
    tick(&f.root);
    assert!(!host::roster_occupied());

    host::set_slot(0, Some(&super::recording("Slot", 4))).unwrap();
    assert!(host::slot_start_mash(0, host::slot_take(0).unwrap(), 1)
        .unwrap()
        .is_some());
    assert!(recording_blocks_swap(false, host::roster_occupied()));
    assert_eq!(host::slot_control(false).unwrap().buttons, 1);
    assert!(host::slot_stop());
    assert!(!host::roster_occupied());
}
