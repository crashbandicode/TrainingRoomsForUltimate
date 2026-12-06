//! Synchronous loans for the fallback pilot. The controller and service slot belong to a
//! fighter; the random stream belongs to the process and has its own lifetime.
use super::field::{read_unchecked, write_unchecked};

pub(super) type Stream = [u8; 20];

pub(super) unsafe fn with_stream<T>(
    random: usize, initial: Option<Stream>, same_stream: impl FnOnce() -> bool,
    action: impl FnOnce() -> Option<T>,
) -> Option<(T, Stream)> {
    let shared: Stream = read_unchecked(random, 0);
    if let Some(initial) = initial { write_unchecked(random, 0, initial); }
    let result = action();
    if !same_stream() { return None; }
    let private = read_unchecked(random, 0);
    write_unchecked(random, 0, shared);
    result.map(|value| (value, private))
}

pub(super) unsafe fn initialize(
    flag: usize, current: impl Fn() -> bool, return_slot: impl FnOnce() -> bool,
    set_rank: impl FnOnce(), reset: impl FnOnce(),
) -> Option<()> {
    set_rank();
    if !current() { return None; }
    let previous: u8 = read_unchecked(flag, 0);
    write_unchecked(flag, 0, 1u8);
    reset();
    if return_slot() && read_unchecked::<u8>(flag, 0) == 1 { write_unchecked(flag, 0, previous); }
    current().then_some(())
}

pub(super) unsafe fn one_decision(
    ctrl: usize, current: impl Fn() -> bool, return_controller: impl FnOnce() -> bool,
    think: impl FnOnce(),
) -> Option<(u32, f32, f32)> {
    let before: [u8; 0x4c] = read_unchecked(ctrl, 0xc);
    think();
    let decision = current().then(|| (
        read_unchecked(ctrl, 0xc), read_unchecked(ctrl, 0x10), read_unchecked(ctrl, 0x14),
    ));
    if !return_controller() { return None; }
    write_unchecked(ctrl, 0xc, before);
    decision
}
