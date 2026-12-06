use std::{cell::Cell, sync::{atomic::AtomicUsize, Mutex}};

thread_local! {
    static VISIT: Cell<Option<scene::Session>> = const { Cell::new(Some(scene::Session(1))) };
    static ENTRY: Cell<*const u8> = const { Cell::new(std::ptr::null()) };
    static RETIRE: Cell<u8> = const { Cell::new(0) };
}

mod scene {
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub struct Session(pub u32);
    pub struct Practice;
    pub static PRACTICE: Practice = Practice;
    pub fn receipt() -> Option<Session> { super::VISIT.with(std::cell::Cell::get) }
    impl Practice { pub fn owns(&self, owner: Session) -> bool { receipt() == Some(owner) } }
}
mod game_mode {
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub struct Mode;
    pub fn current() -> Option<Mode> { Some(Mode) }
}
mod native_source {
    pub unsafe fn entry(_: u32) -> Option<*const u8> { Some(super::ENTRY.with(std::cell::Cell::get)) }
}

#[derive(Clone, Copy)]
struct InstallToken;
struct Install;
static INSTALL: Install = Install;
static BASE: AtomicUsize = AtomicUsize::new(0);
impl Install { fn owns(&self, _: InstallToken) -> bool { true } }

fn interrupt(when: u8) {
    if RETIRE.with(Cell::get) == when { VISIT.with(|slot| slot.set(Some(scene::Session(2)))); }
}

const PRESENTATION_ROWS_OFFSET: usize = 0x200;
const PRESENTATION_ROW_COLOUR: usize = 0x19;
const PRESENTATION_ROW_STRIDE: usize = 0x240;
static WRITES: Mutex<Vec<(usize, usize, u8)>> = Mutex::new(Vec::new());
static EVENTS: Mutex<Vec<&str>> = Mutex::new(Vec::new());

mod fields {
    pub unsafe fn write_unchecked(base: usize, offset: usize, value: u8) {
        super::WRITES.lock().unwrap().push((base, offset, value));
        super::EVENTS.lock().unwrap().push("row");
    }
}
mod engine {
    pub mod mii {
        pub mod role_owner {
            const COSTUME_FIELD: usize = 0x41;
            const CONTROL_COSTUME: usize = 4;
            // MODEL
        }
    }
}
use engine::mii::role_owner::{expected_control, reload_costume};

mod runtime {
    pub mod roster {
        pub mod presentation {
            use crate::{fields, PRESENTATION_ROWS_OFFSET, PRESENTATION_ROW_COLOUR, PRESENTATION_ROW_STRIDE};
            // ROW_WRITER
        }
        pub(crate) use presentation::publish_costume as write_row;
    }
}
mod native_fighter_install {
    pub struct Descriptor(pub [u8; 0x70]);
    impl Descriptor {
        pub unsafe fn copy_from(entry: *const u8) -> Self { Self(entry.cast::<[u8; 0x70]>().read()) }
        pub fn bytes(&self) -> &[u8; 0x70] { &self.0 }
    }
    pub enum Flags { Reload }
    pub unsafe fn install(_: usize, _: *mut u8, _: &Descriptor, _: Flags) {
        super::EVENTS.lock().unwrap().push("install");
    }
}
mod native_reload_pose {
    pub struct ReloadPose;
    impl ReloadPose {
        pub fn stage(self) { super::EVENTS.lock().unwrap().push("pose"); }
    }
}
mod body_bank {
    use super::EVENTS;
    pub unsafe fn before_costume_reload(_: *mut u8, _: &dyn Fn() -> bool) {
        EVENTS.lock().unwrap().push("costume"); super::interrupt(1);
    }
    pub unsafe fn before_reload(_: *mut u8, _: &dyn Fn() -> bool) {
        EVENTS.lock().unwrap().push("ordinary"); super::interrupt(1);
    }
    pub unsafe fn retire_for_canonical(_: *mut u8, _: &[u8; 0x70]) { super::interrupt(2); }
}

use std::sync::atomic::Ordering;
fn aligned(pointer: *const u8) -> bool { !pointer.is_null() && (pointer as usize).is_multiple_of(8) }
unsafe fn read<T: Copy>(entry: *const u8, offset: usize) -> T { entry.add(offset).cast::<T>().read_unaligned() }
unsafe fn store<T: Copy>(entry: *mut u8, offset: usize, value: T) { entry.add(offset).cast::<T>().write_unaligned(value); }

#[derive(Clone, Copy)]
// RELOAD_WRITER

fn reload(owner: u32, before: u8, staged: u8) -> Result<[u8; 7], &'static str> {
    // ReloadOwner reads the native form index byte at entry + 0x5918.
    let mut entry = [0u64; 0x5918 / size_of::<u64>() + 1];
    let mut actor = [0u64; 8];
    let accessor = [0u64; 8];
    let information = [0u64; 8];
    let entry = entry.as_mut_ptr().cast::<u8>();
    let actor = actor.as_mut_ptr().cast::<u8>();
    unsafe {
        store(entry, 0xe0, owner);
        store(entry, 0x41, before);
        store(entry, 0x14, 1u32);
        store(entry, 0x4160, actor.cast_const());
        store(entry, 0xf8, information.as_ptr() as usize);
        store(actor, 0, 0x4f80210usize);
        store(actor, 8, 0x1501u32);
        store(actor, 0x20, accessor.as_ptr() as usize);
    }
    ENTRY.with(|slot| slot.set(entry.cast_const()));
    let visit = scene::receipt().unwrap();
    let outgoing = unsafe { native_fighter_install::Descriptor::copy_from(entry) };
    let mut descriptor = native_fighter_install::Descriptor(outgoing.0);
    descriptor.0[0x41] = staged;
    let write = reload_costume(owner, outgoing.bytes(), descriptor.bytes())?;
    unsafe {
        let owned = ReloadOwner::capture(visit, entry, owner).unwrap();
        if RETIRE.with(Cell::get) == 3 { store(actor, 8, 0x1502u32); }
        let pose = OwnedReloadPose { owned, pose: native_reload_pose::ReloadPose };
        if !reload_at_pose(0, &descriptor, pose, write, InstallToken) { return Err("before native dispatch"); }
    }
    expected_control([10, 20, 30, 40, 3, 50, 60], owner, outgoing.bytes(), descriptor.bytes())
}

fn take_events() -> Vec<&'static str> { std::mem::take(&mut *EVENTS.lock().unwrap()) }
fn take_writes() -> Vec<(usize, usize, u8)> { std::mem::take(&mut *WRITES.lock().unwrap()) }

#[test]
fn cold_reload_only_publishes_a_changed_palette_into_its_own_row() {
    for owner in [0, 1, 4] {
        assert_eq!(reload(owner, 0, 7), Ok([10, 20, 30, 40, 7, 50, 60]));
        assert_eq!(take_writes(), [(0x200, owner as usize * 0x240 + 0x19, 7)]);
        assert_eq!(take_events(), ["costume", "row", "pose", "install"]);
        assert_eq!(reload(owner, 7, 7), Ok([10, 20, 30, 40, 3, 50, 60]));
        assert!(take_writes().is_empty());
        assert_eq!(take_events(), ["ordinary", "pose", "install"]);
    }
}

#[test]
fn unsupported_owners_and_palettes_cannot_write_a_row() {
    assert!(reload(2, 0, 4).is_err());
    assert!(reload(1, 0, 8).is_err());
    unsafe {
        runtime::roster::write_row(0, 2, 4);
        runtime::roster::write_row(0, 1, 8);
    }
    assert!(take_writes().is_empty());
    assert!(take_events().is_empty());
}

#[test]
fn retired_reload_does_not_write_the_palette_pose_or_native_install() {
    for case in [1, 2, 3] {
        VISIT.with(|slot| slot.set(Some(scene::Session(1))));
        RETIRE.with(|slot| slot.set(case));
        assert_eq!(reload(1, 0, 7), Err("before native dispatch"));
        assert!(take_writes().is_empty());
        assert_eq!(take_events(), if case == 3 { Vec::new() } else { vec!["costume"] });
    }
    VISIT.with(|slot| slot.set(Some(scene::Session(2))));
    RETIRE.with(|slot| slot.set(0));
    assert!(reload(1, 0, 7).is_ok());
    assert_eq!(take_writes(), [(0x200, 0x240 + 0x19, 7)]);
    assert_eq!(take_events(), ["costume", "row", "pose", "install"]);
}
