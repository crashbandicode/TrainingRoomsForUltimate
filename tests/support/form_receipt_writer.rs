use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

const PRESENTATION_ROWS_OFFSET: usize = 0x200;
const PRESENTATION_ROW_COLOUR: usize = 0x19;
const PRESENTATION_ROW_STRIDE: usize = 0x240;
static WRITES: Mutex<Vec<(usize, usize, u8)>> = Mutex::new(Vec::new());
static EVENTS: Mutex<Vec<&str>> = Mutex::new(Vec::new());
static DRIFT: AtomicBool = AtomicBool::new(false);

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
    use super::{DRIFT, EVENTS, Ordering};
    pub unsafe fn costume_reload(_: u32, incoming: &[u8; 0x70], outgoing: &[u8; 0x70]) -> bool {
        incoming[0x41] != outgoing[0x41] || DRIFT.load(Ordering::Relaxed)
    }
    pub unsafe fn before_costume_reload(_: *mut u8) { EVENTS.lock().unwrap().push("costume"); }
    pub unsafe fn before_reload(_: *mut u8) { EVENTS.lock().unwrap().push("ordinary"); }
    pub unsafe fn retire_for_canonical(_: *mut u8, _: &[u8; 0x70]) {}
}

unsafe fn read(entry: *const u8, offset: usize) -> u32 {
    entry.add(offset).cast::<u32>().read_unaligned()
}

// RELOAD_WRITER

fn reload(owner: u32, before: u8, staged: u8, resource_drift: bool) -> Result<[u8; 7], &'static str> {
    let mut entry = [0u8; 0xe4];
    entry[0xe0..].copy_from_slice(&owner.to_ne_bytes());
    entry[0x41] = before;
    let outgoing = unsafe { native_fighter_install::Descriptor::copy_from(entry.as_ptr()) };
    let mut descriptor = native_fighter_install::Descriptor(outgoing.0);
    descriptor.0[0x41] = staged;
    let write = reload_costume(owner, outgoing.bytes(), descriptor.bytes())?;
    DRIFT.store(resource_drift, Ordering::Relaxed);
    unsafe { reload_at_pose(0, entry.as_mut_ptr(), &descriptor, native_reload_pose::ReloadPose, write); }
    expected_control([10, 20, 30, 40, 3, 50, 60], owner, outgoing.bytes(), descriptor.bytes())
}

fn take_events() -> Vec<&'static str> { std::mem::take(&mut *EVENTS.lock().unwrap()) }
fn take_writes() -> Vec<(usize, usize, u8)> { std::mem::take(&mut *WRITES.lock().unwrap()) }

#[test]
fn an_unchanged_descriptor_keeps_its_row_during_live_resource_repair() {
    assert_eq!(reload(0, 4, 4, true), Ok([10, 20, 30, 40, 3, 50, 60]));
    let events = take_events();
    let writes = take_writes();
    assert_eq!(events, ["costume", "pose", "install"]);
    assert!(writes.is_empty());
}

#[test]
fn cold_reload_only_publishes_a_changed_palette_into_its_own_row() {
    for owner in [0, 1, 4] {
        assert_eq!(reload(owner, 0, 7, false), Ok([10, 20, 30, 40, 7, 50, 60]));
        assert_eq!(take_writes(), [(0x200, owner as usize * 0x240 + 0x19, 7)]);
        assert_eq!(take_events(), ["costume", "row", "pose", "install"]);
        assert_eq!(reload(owner, 7, 7, false), Ok([10, 20, 30, 40, 3, 50, 60]));
        assert!(take_writes().is_empty());
        assert_eq!(take_events(), ["ordinary", "pose", "install"]);
    }
}

#[test]
fn unsupported_owners_and_palettes_cannot_write_a_row() {
    assert!(reload(2, 0, 4, false).is_err());
    assert!(reload(1, 0, 8, false).is_err());
    unsafe {
        runtime::roster::write_row(0, 2, 4);
        runtime::roster::write_row(0, 1, 8);
    }
    assert!(take_writes().is_empty());
    assert!(take_events().is_empty());
}
