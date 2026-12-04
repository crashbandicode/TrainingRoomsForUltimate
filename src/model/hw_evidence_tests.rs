lib_unit_tests! {
use super::{native, Slots};

fn lines(slots: &Slots, time: u64, offline: impl Fn() -> bool) -> Vec<String> {
    let mut lines = Vec::new();
    slots.drain(offline, |receipt| lines.push(receipt.at(time, "28a9025a").to_string()));
    lines
}

#[test]
fn moving_path_literal_lines_and_session_deduplication() {
    use super::BttPath::*;
    let slots = Slots::new();
    let epoch = slots.scene_epoch();
    slots.btt(false, epoch, Preview);
    assert!(lines(&slots, 38420, || true).is_empty());
    for path in [Preview, AnyBreak, AnyBreak, SelectedBreak] { slots.btt(true, epoch, path); }
    let actual = lines(&slots, 38420, || true);
    assert_eq!(actual, [
        "38420 hw=1 path=btt.path_preview build=28a9025a",
        "38420 hw=1 path=btt.path_break build=28a9025a rule=any",
        "38420 hw=1 path=btt.path_break build=28a9025a rule=selected",
    ]);
    for line in actual { println!("{line}"); }
    slots.btt(true, epoch, SelectedBreak);
    assert!(lines(&slots, 38421, || true).is_empty());
}

#[test]
fn moving_path_discards_delayed_and_unwritten_edges_across_native_exit() {
    use super::BttPath::*;
    let slots = Slots::new();
    let old = slots.scene_epoch();
    slots.btt(true, old, AnyBreak);
    slots.exit();
    slots.btt(true, old, Preview);
    assert!(lines(&slots, 1, || true).is_empty());
    slots.btt(true, slots.scene_epoch(), Preview);
    let mut emitted = false;
    slots.drain(|| { slots.exit(); true }, |_| emitted = true);
    assert!(!emitted);
}

#[test]
fn literal_event_lines() {
    const GOLDENS: [&str; 4] = [
        "38420 hw=1 path=form.palette build=28a9025a role=p1 kind=4b costume=06 from=02",
        "38420 hw=1 path=form.palette build=28a9025a role=cpu kind=08 costume=06 from=03",
        "38420 hw=1 path=ic.refresh build=28a9025a role=p1 costume=06 target=solo",
        "38420 hw=1 path=ic.refresh build=28a9025a role=cpu costume=07 target=pair",
    ];
    let slots = Slots::new();
    slots.form(true, false, 0x4b, 1, 2, 6);
    slots.form(true, true, 0x08, 1, 3, 6);
    slots.refresh(true, false, 6, true);
    slots.refresh(true, true, 7, false);
    let mut actual = lines(&slots, 38420, || true);
    let mut expected = GOLDENS;
    actual.sort_unstable();
    expected.sort_unstable();
    assert_eq!(actual, expected);
    for line in &actual { println!("{line}"); }
}

#[test]
fn first_seen_is_once_per_role_group_and_refresh_target() {
    let slots = Slots::new();
    slots.form(true, false, 0x08, 1, 3, 6);
    slots.form(true, false, 0x08, 1, 5, 6);
    slots.form(true, true, 0x08, 1, 5, 6);
    slots.form(true, false, 0x08, 0, 7, 0);
    slots.refresh(true, false, 6, true);
    slots.refresh(true, false, 7, true);
    slots.refresh(true, false, 7, false);
    let actual = lines(&slots, 41, || true);
    assert_eq!(actual.len(), 5);
    assert!(actual.iter().any(|line| line.ends_with("role=p1 kind=08 costume=06 from=03")));
    assert!(!actual.iter().any(|line| line.ends_with("role=p1 kind=08 costume=06 from=05")));
    assert!(actual.iter().any(|line| line.ends_with("role=cpu kind=08 costume=06 from=05")));
    assert!(actual.iter().any(|line| line.ends_with("role=p1 costume=06 target=solo")));
    slots.form(true, false, 0x08, 1, 5, 6);
    slots.refresh(true, false, 7, true);
    assert!(lines(&slots, 42, || true).is_empty());
}

#[test]
fn online_unknown_and_invalid_values_never_publish() {
    assert!(native(true, 0x20, 0x04040000));
    assert!(!native(false, 0x20, 0x04040000));
    assert!(!native(true, 0x21, 0x04040000));
    assert!(!native(true, 0x20, 0x04080000));

    let slots = Slots::new();
    slots.form(false, false, 0x4b, 1, 2, 6);
    slots.refresh(false, true, 6, true);
    slots.form(true, false, 0x00, 0, 0, 0);
    slots.form(true, false, 0x4b, 2, 2, 6);
    slots.form(true, false, 0x4b, 1, 2, 8);
    slots.refresh(true, false, 2, true);
    assert!(lines(&slots, 1, || true).is_empty());
    slots.form(true, false, 0x4b, 1, 2, 6);
    assert!(lines(&slots, 2, || false).is_empty());
    assert!(lines(&slots, 3, || true).is_empty());
}

#[test]
fn exit_between_polls_discards_pending_and_preserves_unvisited_slots() {
    let slots = Slots::new();
    slots.form(true, false, 0x4b, 1, 2, 6);
    slots.refresh(true, false, 6, false);
    slots.exit();
    assert!(lines(&slots, 20, || true).is_empty());
    slots.refresh(true, false, 7, false);
    slots.form(true, false, 0x4b, 1, 3, 7);
    assert!(lines(&slots, 21, || true).is_empty());
    slots.form(true, true, 0x4b, 1, 3, 7);
    assert_eq!(lines(&slots, 22, || true).len(), 1);
}

#[test]
fn exit_during_writer_scope_check_discards_the_in_flight_receipt() {
    let slots = Slots::new();
    slots.refresh(true, false, 6, true);
    let mut emitted = false;
    slots.drain(
        || { slots.exit(); true }, // Training returned before this fresh scope read.
        |_| emitted = true,
    );
    assert!(!emitted);
    assert!(lines(&slots, 2, || true).is_empty());
}

#[test]
fn largest_footer_and_time_fit_the_line_and_slot_budget() {
    let slots = Slots::new();
    assert_eq!(core::mem::size_of::<Slots>(), 88);
    slots.form(true, true, 0x4b, 1, 3, 7);
    let mut emitted = false;
    slots.drain(|| true, |receipt| {
        // A Switch system tick is 19.2 MHz and the writer converts it to milliseconds.
        let line = receipt.at(u64::MAX / 19_200, "abcdef0123456789abcdef0123456789abcdef01-dirty").to_string();
        assert!(line.is_ascii());
        assert!(line.len() < 128); // The append supplies one LF.
        emitted = true;
    });
    assert!(emitted);
}
}
