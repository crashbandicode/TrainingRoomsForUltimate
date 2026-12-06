use std::cell::Cell;
use std::sync::{atomic::{AtomicU64, AtomicUsize, Ordering}, Mutex, MutexGuard};

type Session = u8;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Probe { None, StockMode, NestedStock, HashLoader, RequestLoader, FirstUv, SecondUv, UvSetter }
thread_local! {
    static MODE: Cell<u8> = const { Cell::new(1) };
    static GENERATION: Cell<u64> = const { Cell::new(0) };
    static SESSION: Cell<Option<Session>> = const { Cell::new(None) };
    static PROBE: Cell<Probe> = const { Cell::new(Probe::None) };
    static STOCK_CALLS: Cell<u8> = const { Cell::new(0) };
    static HASH_CALLS: Cell<u8> = const { Cell::new(0) };
    static REQUESTS: Cell<u8> = const { Cell::new(0) };
    static LOADER: Cell<*const u8> = const { Cell::new(std::ptr::null()) };
    static CARD: Cell<*const u8> = const { Cell::new(std::ptr::null()) };
    static PANE: Cell<*const u8> = const { Cell::new(std::ptr::null()) };
    static QUAD: Cell<*const u8> = const { Cell::new(std::ptr::null()) };
    static RESOLVES: Cell<u8> = const { Cell::new(0) };
    static OVERLAYS: Cell<u8> = const { Cell::new(0) };
    static UV_WRITES: Cell<u8> = const { Cell::new(0) };
}

mod runtime {
    pub(crate) mod lobby {
        pub(crate) mod game_mode {
            pub(crate) type Mode = u8;
            pub(crate) fn current() -> Option<Mode> { Some(crate::MODE.with(std::cell::Cell::get)) }
        }
    }
}
mod scene {
    use super::*;
    pub struct Practice;
    pub static PRACTICE: Practice = Practice;
    impl Practice {
        pub fn observe(&self) -> Observed { Observed(GENERATION.with(Cell::get)) }
        pub fn owns(&self, owner: Session) -> bool { receipt() == Some(owner) }
    }
    pub struct Observed(u64);
    impl Observed { pub fn generation(self) -> u64 { self.0 } }
    pub fn receipt() -> Option<Session> { SESSION.with(Cell::get) }
}

fn probe() -> Probe { PROBE.with(Cell::get) }
fn count(counter: &'static std::thread::LocalKey<Cell<u8>>) -> u8 {
    counter.with(|count| { count.set(count.get() + 1); count.get() })
}
unsafe fn read<T: Copy>(address: *const u8, offset: usize) -> T {
    address.add(offset).cast::<T>().read_unaligned()
}
unsafe fn pointer_chain(address: *const u8, offsets: &[usize]) -> Option<*const u8> {
    if address == CONTEXT.as_ptr() {
        assert_eq!(offsets, &[0x50, 0, 8, 0, 0xcd0, 0x28]);
        let loader = LOADER.with(Cell::get);
        return (!loader.is_null()).then_some(loader);
    }
    if address == CARD.with(Cell::get) && offsets == [8] {
        return Some(PANE.with(Cell::get));
    }
    assert_eq!((address, offsets), (PANE.with(Cell::get), &[0xf8][..]));
    Some(QUAD.with(Cell::get))
}

mod engine {
    pub(crate) mod swap {
        pub(crate) mod swap_model {
            pub(crate) mod presentation {
                pub(crate) const WAITING_CPU_OWNER: u32 = 4;
                pub(crate) fn waiting_icon_costume(_: u32, colour: u32) -> u32 { colour }
            }
        }
    }
}
struct OnOff;
impl OnOff { const ON: bool = true; }
struct Menu { lobby_practice: bool }
static MENU: Menu = Menu { lobby_practice: true };
fn setting(menu: &Menu) -> &Menu { menu }
macro_rules! trace { ($($part:tt)*) => {{ let _ = format_args!($($part)*); }} }
macro_rules! original { () => { stock }; }

static BASE: AtomicUsize = AtomicUsize::new(0);
static WAITING_ICON_CONSTRUCTOR: AtomicU64 = AtomicU64::new(0);
static CONTEXT: [u8; 1] = [0];
static ORIGINAL_LOADER: [u64; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 68, 70, 0];
static REPLACEMENT_LOADER: [u64; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 69, 71, 0];

struct TrioFighter(u32);
impl TrioFighter {
    fn available() -> [Self; 2] { [Self(1), Self(2)] }
    fn kind(&self) -> u32 { self.0 }
    fn supports_form(_: u32) -> bool { false }
}
fn row_colour(_: usize, owner: u32) -> u32 { assert_eq!(owner, 4); 3 }
unsafe fn stock(context: *const u8) {
    assert_eq!(context, CONTEXT.as_ptr());
    count(&STOCK_CALLS);
    match probe() {
        Probe::StockMode => MODE.with(|mode| mode.set(2)),
        Probe::NestedStock => {
            PROBE.with(|probe| probe.set(Probe::None));
            load_online_waiting_icons(context);
        }
        _ => {}
    }
}
unsafe fn fighter_picture_hash(_: usize, kind: u32, palette: u32, picture: u32) -> u64 {
    count(&HASH_CALLS);
    assert_eq!((palette, picture), (3, 0));
    if probe() == Probe::HashLoader {
        LOADER.with(|loader| loader.set(REPLACEMENT_LOADER.as_ptr().cast()));
    }
    u64::from(kind)
}
unsafe extern "C" fn record_request(loader: *const u8, hash: *const u64, group: i64, flags: u32) {
    assert_eq!(loader, ORIGINAL_LOADER.as_ptr().cast());
    assert_eq!((group, flags), (70, 68));
    assert!((1..=2).contains(&*hash));
    count(&REQUESTS);
    if probe() == Probe::RequestLoader {
        LOADER.with(|loader| loader.set(REPLACEMENT_LOADER.as_ptr().cast()));
    }
}

// ICON_LOADER

#[test]
fn two_waiting_constructors_keep_pre_p1_stock_order_and_reject_stale_loader() {
    BASE.store(record_request as *const () as usize - 0x323c4e0, Ordering::Release);
    for (fault, stock, hashes, requests) in [
        (Probe::None, 1, 2, 2), (Probe::StockMode, 1, 0, 0), (Probe::NestedStock, 2, 2, 2),
        (Probe::HashLoader, 1, 1, 0), (Probe::RequestLoader, 1, 1, 1),
    ] {
        for load in [load_local_waiting_icons as unsafe fn(*const u8), load_online_waiting_icons] {
            MODE.with(|mode| mode.set(1));
            SESSION.with(|session| session.set(None));
            for counter in [&STOCK_CALLS, &HASH_CALLS, &REQUESTS] { counter.with(|count| count.set(0)); }
            PROBE.with(|probe| probe.set(fault));
            LOADER.with(|loader| loader.set(ORIGINAL_LOADER.as_ptr().cast()));
            unsafe { load(CONTEXT.as_ptr()); }
            assert_eq!((STOCK_CALLS.with(Cell::get), HASH_CALLS.with(Cell::get), REQUESTS.with(Cell::get)),
                (stock, hashes, requests), "{fault:?}");
            assert_eq!(SESSION.with(Cell::get), None);
        }
    }
}

unsafe fn waiting_icon_pane(_: usize, physical: u32) -> Option<*const u8> {
    assert_eq!(physical, 4);
    let index = count(&RESOLVES);
    if (index == 1 && probe() == Probe::FirstUv) || (index == 2 && probe() == Probe::SecondUv) {
        SESSION.with(|session| session.set(Some(2)));
    }
    Some(CARD.with(Cell::get))
}

mod portrait {
    use super::*;
    #[derive(Clone, Copy)]
    pub(super) enum Layout { Training, Ldn, Quickplay }
    pub(super) struct Job { pub origin: Session, pub physical: u32, pub logical: u32, pub kind: u32, pub layout: Layout }
    #[derive(Clone, Copy)]
    struct WaitingCrop { origin: Session, pane: usize, coordinates: usize, original: [f32; 8], applied: [f32; 8] }
    struct Bootstrap { origin: Session, kind: u32 }
    struct State { waiting_crop: Option<WaitingCrop>, bootstrap: Option<Bootstrap> }
    struct StateCell(Mutex<State>);
    impl StateCell { fn lock(&self) -> MutexGuard<'_, State> { self.0.lock().unwrap() } }
    static STATE: StateCell = StateCell(Mutex::new(State { waiting_crop: None, bootstrap: None }));
    const PANE_OVERRIDE: usize = 1;

    fn scene_writable() -> bool { true }
    fn require(condition: bool, err: &'static str) -> Result<(), &'static str> { condition.then_some(()).ok_or(err) }
    fn owned(origin: Session) -> Result<(), &'static str> { require(scene::receipt() == Some(origin), "portrait practice ended") }
    fn bind_training_slot(_: Session, _: usize, _: u32, _: usize, _: u32) -> Result<i32, &'static str> { unreachable!() }
    mod policy { pub fn waiting_portrait_uv(mut original: [f32; 8]) -> Option<[f32; 8]> { original[0] = 2.0; Some(original) } }
    unsafe extern "C" fn overlay(pane: *const u8, descriptor: usize, zero: i32) {
        assert_eq!((pane, descriptor, zero), (PANE.with(Cell::get), 99, 0));
        count(&OVERLAYS);
    }
    unsafe fn set_waiting_uv(_: usize, pane: *const u8, quad: &[f32; 8]) {
        assert_eq!(pane, PANE.with(Cell::get));
        assert_eq!(quad[0], 2.0);
        count(&UV_WRITES);
        if probe() == Probe::UvSetter { SESSION.with(|session| session.set(Some(2))); }
    }

    // WAITING_PORTRAIT

    #[test]
    fn waiting_uv_rejects_both_reentrant_resolves_and_a_retired_model_commit() {
        let _ = Layout::Training;
        let base = overlay as *const () as usize - PANE_OVERRIDE;
        let mut pane = [0u8; 0x100];
        pane[..size_of::<usize>()].copy_from_slice(&(base + 0x5240748).to_ne_bytes());
        pane[0xf0] = 1;
        pane[0xf1] = 1;
        let card = [0u8; 16];
        let quad = [1.0f32; 8];
        CARD.with(|slot| slot.set(card.as_ptr()));
        PANE.with(|slot| slot.set(pane.as_ptr()));
        QUAD.with(|slot| slot.set(quad.as_ptr().cast()));
        for layout in [Layout::Ldn, Layout::Quickplay] {
            for (fault, overlays, writes) in [
                (Probe::FirstUv, 0, 0), (Probe::SecondUv, 1, 0), (Probe::UvSetter, 1, 1), (Probe::None, 1, 1),
            ] {
                SESSION.with(|session| session.set(Some(1)));
                PROBE.with(|probe| probe.set(fault));
                for counter in [&RESOLVES, &OVERLAYS, &UV_WRITES] { counter.with(|count| count.set(0)); }
                *STATE.lock() = State { waiting_crop: None, bootstrap: Some(Bootstrap { origin: 1, kind: 0 }) };
                let job = Job { origin: 1, physical: 4, logical: 1, kind: 5, layout };
                let result = unsafe { bind_target(base, &job, 0, 99) };
                assert_eq!(result.is_ok(), fault == Probe::None, "{fault:?}");
                assert_eq!((OVERLAYS.with(Cell::get), UV_WRITES.with(Cell::get)), (overlays, writes), "{fault:?}");
                let state = STATE.lock();
                assert_eq!(state.waiting_crop.is_some(), fault == Probe::None);
                assert_eq!(state.bootstrap.as_ref().unwrap().kind, if fault == Probe::None { 5 } else { 0 });
            }
        }
    }
}
