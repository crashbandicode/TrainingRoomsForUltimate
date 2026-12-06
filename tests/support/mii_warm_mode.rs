use std::{cell::Cell, sync::atomic::AtomicUsize};

mod game_mode {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Mode { pub initialized: bool, pub melee: u8, pub mode: u32 }
    pub fn current() -> Option<Mode> { super::MODE.with(std::cell::Cell::get) }
}
use game_mode::Mode;

const TRAINING: Mode = Mode { initialized: true, melee: 1, mode: 2 };
const RECORD: usize = 0x10;
const E: usize = 0x20;
const D: usize = 0x30;
const CHARINFO_LEN: usize = 88;
static BASE: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fault { None, Acquire, Final }

thread_local! {
    static MODE: Cell<Option<Mode>> = const { Cell::new(Some(TRAINING)) };
    static CHANGE: Cell<Mode> = const { Cell::new(TRAINING) };
    static FAULT: Cell<Fault> = const { Cell::new(Fault::None) };
    static LOCKED: Cell<bool> = const { Cell::new(false) };
    static WRITES: Cell<u8> = const { Cell::new(0) };
}

#[derive(Clone, Copy)]
struct InstallToken;
struct Install;
static INSTALL: Install = Install;
impl Install { fn owns(&self, _: InstallToken) -> bool { true } }

#[derive(Clone, Copy)]
struct ReloadOwner { mode: Option<Mode> }

impl ReloadOwner {
    // The original receipt, entry and actor remain unchanged throughout this probe.
    unsafe fn permits(self, _: InstallToken) -> bool { self.bound() }
    unsafe fn bound(self) -> bool { true }
    // BOUND_IN_MODE
}

struct PoolLock;
impl PoolLock {
    unsafe fn acquire(base: usize, manager: usize) -> Self {
        assert_eq!((base, manager), (0, 7));
        LOCKED.with(|slot| assert!(!slot.replace(true)));
        switch(Fault::Acquire);
        Self
    }
}
impl Drop for PoolLock {
    fn drop(&mut self) { LOCKED.with(|slot| assert!(slot.replace(false))); }
}
fn switch(point: Fault) {
    if FAULT.with(Cell::get) == point { MODE.with(|slot| slot.set(Some(CHANGE.with(Cell::get)))); }
}
fn check(ok: bool, message: &'static str) -> Result<(), &'static str> {
    if ok { Ok(()) } else { Err(message) }
}
fn wr<T>(address: usize, _: usize, _: T) {
    assert!(LOCKED.with(Cell::get), "stock G held through writer");
    let bit = match address { RECORD => 1, E => 2, D => 4, _ => panic!("foreign target") };
    WRITES.with(|marks| marks.set(marks.get() | bit));
}
#[derive(Clone, Copy)]
struct Scalars;
impl Scalars {
    unsafe fn write(self, row: usize, information: usize) {
        wr(row, 0x1aa, 1u16);
        wr(information, 0x3a, 1u16);
    }
}
#[derive(Clone, Copy)]
struct Configuration([u8; CHARINFO_LEN]);
impl Configuration {
    fn charinfo(&self) -> &[u8; CHARINFO_LEN] { &self.0 }
}
#[derive(Clone, Copy)]
struct Binding { manager: usize, row: usize, owner: u32 }
const BINDING: Binding = Binding { manager: 7, row: E, owner: 0 };
#[derive(Clone, Copy)]
struct Body { information: usize }
#[derive(Clone, Copy)]
struct Snapshot {
    binding: Binding,
    owners: [Option<Body>; 1],
    record: [u8; CHARINFO_LEN],
    scalars: Scalars,
    index: u16,
}
const SNAPSHOT: Snapshot = Snapshot {
    binding: BINDING, owners: [Some(Body { information: D })],
    record: [0; CHARINFO_LEN], scalars: Scalars, index: 0,
};
struct Bank { token: InstallToken }
struct Track<P> { published: Option<(Configuration, P)> }
mod engine {
    pub mod mii {
        pub mod ordinary_player {
            use crate::{Configuration, CHARINFO_LEN};
            pub(crate) fn retained_record(before: [u8; CHARINFO_LEN], new: Option<Configuration>) -> [u8; CHARINFO_LEN] {
                new.map_or(before, |payload| *payload.charinfo())
            }
        }
    }
}

mod player {
    use super::*;
    #[derive(Clone, Copy)]
    struct BankPublished { record: [u8; CHARINFO_LEN], scalars: Scalars }

    pub(super) unsafe fn publish(owned: ReloadOwner, bank: &Bank, c: Configuration) -> Result<(), &'static str> {
        let base = 0;
        let b = BINDING;
        // PLAYER_LOCK
        let now = SNAPSHOT;
        let o = now.owners[0].unwrap();
        let scalars = now.scalars;
        let record = RECORD;
        let mut track = Track::<BankPublished> { published: None };
        switch(Fault::Final);
        // PLAYER_WRITE
        drop(g);
        Ok(())
    }
}

mod cpu {
    use super::*;
    #[derive(Clone, Copy)]
    struct BankPublished { record: [u8; CHARINFO_LEN], scalars: Scalars, index: u16 }
    struct Observation { before: Snapshot }
    struct PublicationGuard {
        observed: Observation,
        _pool: PoolLock,
        address: usize,
        scalars: Scalars,
        target_index: u16,
        payload: Option<Configuration>,
    }
    // CPU_WRITER_IMPL

    unsafe fn publication_in(owned: ReloadOwner, install: InstallToken, c: Configuration) -> Result<PublicationGuard, &'static str> {
        let warm_owner = Some((owned, install));
        let b = BINDING;
        // CPU_SELECTOR_LOCK
        Ok(PublicationGuard { observed: Observation { before: SNAPSHOT }, _pool: g, address: RECORD,
            scalars: Scalars, target_index: 1, payload: Some(c) })
    }

    pub(super) unsafe fn publish(owned: ReloadOwner, bank: &Bank, c: Configuration) -> Result<(), &'static str> {
        let publication = publication_in(owned, bank.token, c)?;
        let mut track = Track::<BankPublished> { published: None };
        switch(Fault::Final);
        // CPU_NATIVE_WRITE
        drop(publication);
        Ok(())
    }
}

fn exercise(publish: unsafe fn(ReloadOwner, &Bank, Configuration) -> Result<(), &'static str>) {
    for change in [
        Mode { initialized: false, ..TRAINING }, Mode { melee: 4, ..TRAINING },
        Mode { mode: 9, ..TRAINING },
    ] {
        CHANGE.with(|slot| slot.set(change));
        for (fault, which) in [(Fault::Acquire, "stock G acquire"), (Fault::Final, "final commit")] {
            MODE.with(|slot| slot.set(Some(TRAINING)));
            WRITES.with(|slot| slot.set(0));
            FAULT.with(|slot| slot.set(fault));
            let owner = ReloadOwner { mode: game_mode::current() };
            let result = unsafe { publish(owner, &Bank { token: InstallToken }, Configuration([0xaa; CHARINFO_LEN])) };
            assert_eq!(game_mode::current(), Some(change));
            assert!(unsafe { owner.bound() } && INSTALL.owns(InstallToken));
            assert_eq!(WRITES.with(Cell::get), 0, "{which}: raw mode alone changed to {change:?}");
            assert!(result.is_err(), "{which} must refuse the publisher");
            assert!(!LOCKED.with(Cell::get), "{which} must release G");
        }
    }
    MODE.with(|slot| slot.set(Some(TRAINING)));
    WRITES.with(|slot| slot.set(0));
    FAULT.with(|slot| slot.set(Fault::None));
    let owner = ReloadOwner { mode: game_mode::current() };
    let result = unsafe { publish(owner, &Bank { token: InstallToken }, Configuration([0xaa; CHARINFO_LEN])) };
    assert!(result.is_ok());
    assert_eq!(WRITES.with(Cell::get), 7, "CharInfo and both E/D mirrors published");
    assert!(!LOCKED.with(Cell::get));
}

#[test]
fn player_warm_cash_in_refuses_mode_only_change() { exercise(player::publish); }

#[test]
fn cpu_warm_cash_in_refuses_mode_only_change() { exercise(cpu::publish); }
