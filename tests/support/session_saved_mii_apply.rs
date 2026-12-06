use std::cell::Cell;

thread_local! {
    static VISIT: Cell<u8> = const { Cell::new(1) };
    static NATIVE_MODE: Cell<u8> = const { Cell::new(1) };
    static FAULT: Cell<Probe> = const { Cell::new(Probe::None) };
    static OLD_OBJECT: Cell<usize> = const { Cell::new(O) };
    static ROW_WRITES: Cell<u8> = const { Cell::new(0) };
    static TARGETS: Cell<u8> = const { Cell::new(0) };
}
const E: usize = 0x1000;
const FE: usize = 0x2000;
const D: usize = 0x3000;
const O: usize = 0x4000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Probe { None, Lookup, LookupMode, Lock, LockMode, Unlock, UnlockMode, ReplaceObject }

mod runtime {
    pub(crate) mod lobby {
        pub(crate) mod game_mode {
            pub(crate) fn current() -> Option<u8> { Some(crate::NATIVE_MODE.with(std::cell::Cell::get)) }
        }
    }
}

fn retire_at(phase: Probe) {
    if FAULT.with(Cell::get) == phase { VISIT.with(|visit| visit.set(2)); }
}

use runtime::lobby::game_mode;
#[derive(Clone, Copy)]
struct ReloadOwner { origin: u8, owner: u32, entry: *mut u8, mode: Option<u8> }
#[derive(Clone, Copy)]
struct InstallToken;
struct Install;
static INSTALL: Install = Install;
impl Install { fn owns(&self, _: InstallToken) -> bool { true } }
impl ReloadOwner {
    unsafe fn permits(self, token: InstallToken) -> bool { INSTALL.owns(token) && self.bound() }
    unsafe fn bound(self) -> bool { VISIT.with(Cell::get) == self.origin && self.entry == FE as *mut u8 }
    // CHECK_ORIGINAL_MODE
}
fn current_generation(_: u32) -> u64 { 1 }

mod writeback {
    use super::*;

    #[derive(Clone, Copy, PartialEq)]
    pub(super) enum Role { Player }
    pub(super) struct Commit;
    struct Transaction;
    #[derive(Clone, Copy)]
    struct Configuration;
    struct Canonical { class: u32 }
    struct Tokens {
        outfit: u16,
        colour: u16,
        voice: u16,
        specials: [u8; 4],
    }

    impl Commit {
        fn transaction(&self) -> Transaction { Transaction }
        fn prepare_write(&self, _: Current, _: ()) -> Result<(), ()> { Ok(()) }
    }
    impl Transaction {
        fn before(&self) -> Configuration { Configuration }
        fn after(&self) -> Configuration { Configuration }
    }
    impl Configuration {
        fn canonical(self) -> Canonical { Canonical { class: 0x48 } }
        fn tokens(self) -> Tokens { Tokens { outfit: 1, colour: 2, voice: 3, specials: [1; 4] } }
    }

    #[derive(Clone, Copy, PartialEq)]
    struct Binding { manager: usize, row: usize }
    #[derive(Clone, Copy, PartialEq)]
    struct Context { binding: Binding, thread: usize }
    #[derive(Clone, Copy)]
    struct Authority;
    struct Target { binding: Binding }
    struct Current { live: Target, information: usize, object: usize }

    const CONTEXT: Context = Context { binding: Binding { manager: 51, row: E }, thread: 52 };
    const BASE: usize = 50;
    const SAVED_RECORD: usize = 0x6000;

    pub struct Targets { pub e: usize, pub fe: usize, pub d: usize, pub o: usize }
    fn get_region_address(_: Region) -> usize { BASE }
    use self::get_region_address as getRegionAddress;
    enum Region { Text }

    unsafe fn rows(_: usize, _: Configuration) -> Result<(), &'static str> {
        retire_at(Probe::Lookup);
        if FAULT.with(Cell::get) == Probe::LookupMode { NATIVE_MODE.with(|mode| mode.set(2)); }
        Ok(())
    }
    unsafe fn prepare(_: *mut u8, _: Role, _: u64) -> Result<(usize, Context, Authority), &'static str> {
        Ok((BASE, CONTEXT, Authority))
    }
    unsafe fn locked_current(_: usize, _: *mut u8, _: Context, _: Authority, _: Configuration, _: ())
        -> Result<Current, &'static str> {
        Ok(Current { live: Target { binding: CONTEXT.binding }, information: D, object: O })
    }
    unsafe fn context_for_kind(_: usize, fe: usize, e: usize, _: Option<usize>, _: usize, _: (u32, u64), _: u32)
        -> Result<Context, &'static str> {
        assert_eq!((fe, e), (FE, E));
        Ok(CONTEXT)
    }
    unsafe fn scope(_: usize, _: Authority, _: Context) -> Result<(), &'static str> { Ok(()) }
    unsafe fn owner_object(_: usize, _: u32) -> Option<usize> { Some(OLD_OBJECT.with(Cell::get)) }
    unsafe fn rd<T: From<usize>>(address: usize, offset: usize) -> T {
        assert_eq!((address, offset), (FE, 0xf8));
        D.into()
    }
    unsafe fn copy_update(at: usize, _: &()) {
        assert_eq!(at, SAVED_RECORD);
        ROW_WRITES.with(|count| count.set(count.get() + 1));
    }
    mod values {
        use super::*;
        pub(super) fn record_address(_: Binding, _: Binding) -> Result<usize, ()> { Ok(SAVED_RECORD) }
    }
    struct PoolLock;
    impl PoolLock {
        unsafe fn acquire(_: usize, _: usize) -> Self {
            retire_at(Probe::Lock);
            if FAULT.with(Cell::get) == Probe::LockMode { NATIVE_MODE.with(|mode| mode.set(2)); }
            Self
        }
    }
    impl Drop for PoolLock {
        fn drop(&mut self) {
            retire_at(Probe::Unlock);
            if FAULT.with(Cell::get) == Probe::UnlockMode { NATIVE_MODE.with(|mode| mode.set(2)); }
            if FAULT.with(Cell::get) == Probe::ReplaceObject { OLD_OBJECT.with(|object| object.set(0x4400)); }
        }
    }
    unsafe fn wr<T>(address: usize, _: usize, _: T) {
        let target = match address { E => 1, FE => 2, D => 4, O => 8, _ => panic!("foreign token target") };
        TARGETS.with(|targets| targets.set(targets.get() | target));
    }

    // WRITE_TOKENS
    // SAVED_APPLY_ERROR
    // APPLY_SAVED_MII
}

#[test]
fn saved_mii_native_apply_needs_the_issuing_visit_and_all_four_original_token_targets() {
    use writeback::{apply, ApplyError, Commit, Role};
    let issue = |origin| unsafe {
        apply(ReloadOwner { origin, owner: 0, entry: FE as *mut u8, mode: game_mode::current() }, InstallToken, Role::Player, 1, Commit)
    };
    for (fault, row_writes) in [(Probe::Lookup, 0), (Probe::LookupMode, 0), (Probe::Lock, 0), (Probe::LockMode, 0), (Probe::Unlock, 1), (Probe::UnlockMode, 1), (Probe::ReplaceObject, 1)] {
        FAULT.with(|probe| probe.set(fault));
        VISIT.with(|visit| visit.set(1));
        NATIVE_MODE.with(|mode| mode.set(1));
        OLD_OBJECT.with(|object| object.set(O));
        ROW_WRITES.with(|count| count.set(0));
        TARGETS.with(|target| target.set(0));
        let output = issue(1);
        if matches!(fault, Probe::LookupMode | Probe::LockMode | Probe::UnlockMode) { assert_eq!(VISIT.with(Cell::get), 1, "native mode alone changed"); }
        if row_writes == 0 { assert!(matches!(output, Err(ApplyError::Unwritten(_)))); }
        else { assert!(matches!(output, Err(ApplyError::Written))); }
        assert_eq!(ROW_WRITES.with(Cell::get), row_writes);
        assert_eq!(TARGETS.with(Cell::get), 0);
    }
    FAULT.with(|probe| probe.set(Probe::None));
    VISIT.with(|visit| visit.set(2));
    OLD_OBJECT.with(|object| object.set(O));
    ROW_WRITES.with(|count| count.set(0));
    assert!(matches!(issue(1), Err(ApplyError::Unwritten(_))));
    assert_eq!(ROW_WRITES.with(Cell::get), 0);
    assert_eq!(TARGETS.with(Cell::get), 0);
    assert!(issue(2).is_ok());
    assert_eq!(ROW_WRITES.with(Cell::get), 1);
    assert_eq!(TARGETS.with(Cell::get), 15);
}
