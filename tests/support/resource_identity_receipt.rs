use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

mod scene {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};

    #[derive(Clone, Copy, PartialEq, Eq)]
    pub(crate) struct Session(pub u64);
    impl Session {
        pub fn serial(self) -> u64 { self.0 }
    }

    static NATIVE_PRACTICE: AtomicBool = AtomicBool::new(false);
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    pub(crate) static PRACTICE: Practice = Practice;
    pub(crate) struct Practice;
    impl Practice {
        pub fn owns(&self, origin: Session) -> bool { SERIAL.load(SeqCst) == origin.0 }
    }
    pub fn sample(session: Session, practice_mode: bool) {
        SERIAL.store(session.0, SeqCst);
        NATIVE_PRACTICE.store(practice_mode, SeqCst);
    }
    pub(crate) fn receipt() -> Option<Session> {
        NATIVE_PRACTICE.load(SeqCst).then(|| Session(SERIAL.load(SeqCst)))
    }
}

const MAIN: usize = 0x1000;
const SLOT: u32 = 0;
const KIRBY: u32 = 0x06;
static LIVE_R: AtomicUsize = AtomicUsize::new(0);
static REGION: AtomicU32 = AtomicU32::new(1);

mod fields {
    use super::*;
    pub fn object(address: usize) -> bool { address != 0 && address.is_multiple_of(8) }
    pub unsafe fn chain(base: usize, offsets: &[usize]) -> Option<usize> {
        assert_eq!(base, MAIN);
        assert_eq!(offsets, &[OWNER_TABLE, 0xe8 + SLOT as usize * 8]);
        let r = LIVE_R.load(Ordering::SeqCst);
        object(r).then_some(r)
    }
    pub unsafe fn read_unchecked<T: Copy>(base: usize, offset: usize) -> T {
        if base == MAIN {
            assert_eq!(offset, REGION_OFFSET);
            assert_eq!(std::mem::size_of::<T>(), 4);
            return std::ptr::read_volatile(&REGION.load(Ordering::SeqCst) as *const u32 as *const T);
        }
        std::ptr::read_volatile((base + offset) as *const T)
    }
}

#[derive(Clone, Copy, Default)]
struct Register(u64);
impl Register {
    fn x(self) -> u64 { self.0 }
    fn w(self) -> u32 { self.0 as u32 }
    fn set_x(&mut self, value: u64) { self.0 = value; }
}
#[derive(Default)]
struct InlineCtx { registers: [Register; 31] }

mod view {
// IDENTITY_MODEL
}
use view::{Header, Published, Scope, MII_FIRST, NO_KIND, REGION_OFFSET, ROB};
// IDENTITY_PRODUCTION
// PUBLISH_ADAPTER

#[repr(align(8))]
struct Resource([u32; 26]);
impl Resource {
    fn new(costume: u32) -> Self {
        let mut resource = Self([0; 26]);
        resource.word(0x54, SLOT);
        resource.word(0x58, KIRBY);
        resource.word(0x5c, NO_KIND);
        resource.word(0x60, NO_KIND);
        resource.word(0x64, costume);
        resource
    }
    fn address(&self) -> usize { self.0.as_ptr() as usize }
    fn word(&mut self, offset: usize, word: u32) { self.0[offset / 4] = word; }
}

unsafe fn request_acquire(r: usize, kind: u32, stock: u32) -> u32 {
    let mut ctx = InlineCtx::default();
    ctx.registers[19].set_x(kind as u64);
    ctx.registers[20].set_x(r as u64);
    ctx.registers[27].set_x(stock as u64);
    acquire(&mut ctx);
    ctx.registers[27].w()
}

unsafe fn request_release(r: usize, kind: u32, stock: u32) -> u32 {
    let mut ctx = InlineCtx::default();
    ctx.registers[19].set_x(r as u64);
    ctx.registers[20].set_x(kind as u64);
    ctx.registers[3].set_x(stock as u64);
    release(&mut ctx);
    ctx.registers[3].w()
}

unsafe fn assert_keys(r: usize, kind: u32, stock: u32, expected: u32, phase: &str) {
    assert_eq!(request_acquire(r, kind, stock), expected, "{phase}: acquire");
    assert_eq!(request_release(r, kind, stock), expected, "{phase}: release");
}

#[test]
fn same_address_kirby_rob_keeps_its_real_match_key() { probe(false); }

#[test]
fn same_address_successor_has_to_publish_its_own_kind() { probe(true); }

fn probe(successor_only: bool) {
    let a = scene::Session(0x801);
    let b = scene::Session(0x1001);
    let mut resource = Resource::new(0);
    let r = resource.address();
    BASE.store(MAIN, Ordering::SeqCst);
    LIVE_R.store(r, Ordering::SeqCst);
    scene::sample(a, true);
    unsafe {
        if !successor_only { assert_keys(r, ROB, 0, 0, "stock before publication"); }
        publish_body(a, r, ROB);
        if !successor_only { assert_keys(r, ROB, 0, 1, "publisher owns this practice and native R"); }
        resource.word(0x64, 1);
        if !successor_only { assert_keys(r, ROB, 1, 0, "selector applies the inverse for C1"); }
        REGION.store(0, Ordering::SeqCst);
        if !successor_only { assert_keys(r, ROB, 1, 1, "unaffected region"); }
        REGION.store(1, Ordering::SeqCst);
        resource.word(0x64, 0);
        scene::sample(a, false); // Native real match begins before the plugin clock polls.
        assert!(scene::PRACTICE.owns(a));
        if !successor_only { assert_keys(r, ROB, 0, 0, "unpolled real match, same owner and R"); }

        resource.word(0x5c, ROB);
        if !successor_only { assert_keys(r, ROB, 0, 1, "actual native header is independent of practice"); }
        let mut ctx = InlineCtx::default();
        rekey(&mut ctx, 8, r, 2, Scope::Body(ROB));
        assert_eq!(ctx.registers[2].w(), 1, "native body scope remains independent");
        resource.word(0x5c, NO_KIND);

        scene::sample(b, true);
        assert_keys(r, ROB, 0, 0, "new practice at same owner and R before its own publication");
        publish_body(b, r, MII_FIRST); // New epoch starts empty; add kind in the high half first.
        resource.word(0x64, 1);
        assert_keys(r, MII_FIRST, 1, 0, "successor's exact publication");
        assert_keys(r, ROB, 1, 1, "successor did not inherit old kinds");
        publish_body(a, r, ROB); // A delayed old callback must not replace B.
        assert_keys(r, MII_FIRST, 1, 0, "late old publication did not replace successor");
        assert_keys(r, ROB, 1, 1, "late old publication did not introduce the old kind");
        publish_body(b, r, ROB);
        assert_keys(r, MII_FIRST, 1, 0, "same-epoch growth keeps the first kind");
        assert_keys(r, ROB, 1, 0, "successor can publish the same kind for itself");

        let replacement = Resource::new(1);
        LIVE_R.store(replacement.address(), Ordering::SeqCst);
        assert_keys(r, ROB, 1, 1, "old R no longer belongs to the native owner");
        assert_keys(replacement.address(), ROB, 1, 1, "same practice but new R stays stock");
        publish_body(b, r, MII_FIRST + 1); // Not already contained in this epoch.
        LIVE_R.store(r, Ordering::SeqCst);
        assert_keys(r, MII_FIRST + 1, 1, 1, "a publisher cannot add a kind to an unowned R");
        LIVE_R.store(replacement.address(), Ordering::SeqCst);
        publish_body(b, replacement.address(), ROB);
        assert_keys(replacement.address(), ROB, 1, 0, "current native R accepts fresh publication");
    }
}
