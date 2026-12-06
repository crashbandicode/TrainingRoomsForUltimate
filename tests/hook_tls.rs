//! Exercises the exact Switch counter storage adapter with a checked native
//! boundary stub. Counter attribution itself is exercised by hook_alloc.
use crate::model;
#[path = "../src/runtime/ui/draw_scope.rs"]
mod draw_scope;
#[path = "../src/runtime/hook_tls.rs"]
mod adapter;
use adapter::DRAW_STAMP;
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use model::scalar_tls::{Bank, Tls};
thread_local! {
    static WORDS: Cell<[usize; 16]> = const { Cell::new([0; 16]) };
    static METER: Cell<bool> = const { Cell::new(false) };
}
static ALLOCS: AtomicUsize = AtomicUsize::new(0);
pub(super) fn count_allocation() {
    if METER.try_with(Cell::get).unwrap_or(false) {
        ALLOCS.fetch_add(1, Relaxed);
    }
}
const KEYS: [u32; 4] = [9, 0, 15, 2];
static RESERVED: AtomicUsize = AtomicUsize::new(0);
mod native_tls {
    use super::*;
    pub(crate) struct NativeTls;
    impl Tls for NativeTls {
        type Error = u32;
        fn allocate(&self) -> Result<u32, u32> {
            // Simulate allocator reentry during native reservation. It must
            // see no published cell, so cannot recurse into get/set.
            assert!(adapter::HOOK_DEPTH.try_with(|v| v.get()).is_err());
            let index = RESERVED.fetch_add(1, Relaxed);
            Ok(KEYS[index])
        }
        fn free(&self, _: u32) { panic!("successful published keys must stay reserved"); }
        fn get(&self, key: u32) -> usize {
            assert_eq!(RESERVED.load(Relaxed), 4);
            assert!(KEYS.contains(&key));
            WORDS.get()[key as usize]
        }
        fn set(&self, key: u32, value: usize) {
            assert_eq!(RESERVED.load(Relaxed), 4);
            assert!(KEYS.contains(&key));
            let mut words = WORDS.get(); words[key as usize] = value; WORDS.set(words);
        }
    }
}

#[test]
fn actual_counter_adapter_bootstrap_first_use_nested_values_and_threads() {
    use adapter::{CURRENT, HOOK_DEPTH, LOAD_DEPTH, UNCOUNTED_DEPTH};
    let other = model::hook_stats::HookId::Other as u8;
    assert!(HOOK_DEPTH.try_with(|v| v.get()).is_err());
    METER.set(true);
    adapter::init().unwrap();
    adapter::init().unwrap(); // idempotent, no second reservation
    for _ in 0..100 {
        assert_eq!(HOOK_DEPTH.try_with(|v| v.get()), Ok(0));
        assert_eq!(CURRENT.try_with(|v| v.get()), Ok(other));
        let first = 0x00ff_ffff_ffff_fff9;
        let layout = draw_scope::DrawScope::enter(first).expect("boot-reserved scope");
        let outer = CURRENT.try_with(|v| v.replace(3)).unwrap();
        assert!(draw_scope::admitted(|| first));
        let nested = draw_scope::DrawScope::enter(17).unwrap();
        assert!(draw_scope::admitted(|| 17));
        assert!(!draw_scope::admitted(|| first));
        drop(nested);
        assert!(!draw_scope::admitted(|| 17), "a reentrant transition retires the old draw");
        assert!(draw_scope::admitted(|| first));
        drop(layout);
        assert!(draw_scope::admitted(|| panic!("unscoped caller has its own contract")));
        HOOK_DEPTH.try_with(|v| v.set(v.get() + 1)).unwrap();
        let inner = CURRENT.try_with(|v| v.replace(17)).unwrap();
        HOOK_DEPTH.try_with(|v| v.set(v.get() + 1)).unwrap();
        LOAD_DEPTH.try_with(|v| v.set(2)).unwrap();
        UNCOUNTED_DEPTH.try_with(|v| v.set(1)).unwrap();
        assert_eq!(CURRENT.try_with(|v| v.get()), Ok(17));
        assert_eq!(HOOK_DEPTH.try_with(|v| v.get()), Ok(2));
        CURRENT.try_with(|v| v.set(inner)).unwrap();
        HOOK_DEPTH.try_with(|v| v.set(v.get().saturating_sub(1))).unwrap();
        assert_eq!(CURRENT.try_with(|v| v.get()), Ok(3));
        assert_eq!(LOAD_DEPTH.try_with(|v| v.replace(0)), Ok(2));
        assert_eq!(UNCOUNTED_DEPTH.try_with(|v| v.replace(0)), Ok(1));
        CURRENT.try_with(|v| v.set(outer)).unwrap();
        HOOK_DEPTH.try_with(|v| v.set(v.get().saturating_sub(1))).unwrap();
    }
    METER.set(false);
    assert_eq!(ALLOCS.load(Relaxed), 0, "boot and first/repeated adapter access");
    let barrier = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        for value in [6, 23] {
            let barrier = &barrier;
            scope.spawn(move || {
                METER.set(true);
                assert_eq!(CURRENT.try_with(|v| v.get()), Ok(other));
                assert_eq!(HOOK_DEPTH.try_with(|v| v.get()), Ok(0));
                CURRENT.try_with(|v| v.set(value)).unwrap();
                METER.set(false);
                barrier.wait();
                METER.set(true);
                assert_eq!(CURRENT.try_with(|v| v.get()), Ok(value));
                METER.set(false);
            });
        }
    });
    assert_eq!(CURRENT.try_with(|v| v.get()), Ok(other));
    assert_eq!(ALLOCS.load(Relaxed), 0, "first access on fresh threads");
}

#[test]
fn every_bank_failure_leaves_bootstrap_unavailable_and_rolls_back() {
    struct Api<'a> { bank: &'a Bank<4>, fail: usize, calls: Cell<usize>, frees: Cell<usize> }
    impl Tls for Api<'_> {
        type Error = u32;
        fn allocate(&self) -> Result<u32, u32> {
            assert!(self.bank.cell(self, 0, 0).is_none());
            let n = self.calls.replace(self.calls.get() + 1);
            if n == self.fail { Err(0x1203) } else { Ok(KEYS[n]) }
        }
        fn free(&self, key: u32) {
            assert!(self.bank.cell(self, 0, 0).is_none());
            let n = self.frees.replace(self.frees.get() + 1);
            assert_eq!(key, KEYS[self.fail - n - 1]);
        }
        fn get(&self, _: u32) -> usize { panic!("unpublished key read"); }
        fn set(&self, _: u32, _: usize) { panic!("unpublished key write"); }
    }
    for fail in 0..4 {
        let bank = Bank::new();
        let api = Api { bank: &bank, fail, calls: Cell::new(0), frees: Cell::new(0) };
        assert_eq!(bank.init(&api), Err(0x1203));
        assert!(bank.cell(&api, 3, 39).is_none());
        assert_eq!(api.frees.get(), fail);
    }
}

#[test]
fn retiring_a_draw_between_texture_natives_keeps_ownership_balanced() {
    let source = include_str!("../src/runtime/ui/texture.rs");
    let file = source.split_once("pub unsafe fn load(hash").unwrap().1.split_once("pub unsafe fn load_resident").unwrap().0;
    let ordered = |body: &str, sequence: &[&str]| {
        let mut rest = body;
        for token in sequence { rest = rest.split_once(token).unwrap_or_else(|| panic!("missing {token}")).1; }
    };
    ordered(file, &["if !scene::layout_write_admitted()", "find(&mut handle, hash)",
        "if scene::layout_write_admitted() { make(pair.as_mut_ptr(), &handle); }", "release_handle(service, handle)", "texture.for_layout()"]);
    let resident = source.split_once("pub unsafe fn load_resident").unwrap().1.split_once("unsafe fn service").unwrap().0;
    ordered(resident, &["if !scene::layout_write_admitted()", "make(pair.as_mut_ptr(), &none)",
        "scene::layout_write_admitted() && register(", "if !registered", "release(texture)", "TEXTURE_SLOT", "TEXTURE_REGISTERED", "texture.for_layout()"]);
    assert!(source.contains("if scene::layout_write_admitted() { Some(self) } else { release(self); None }"));
    ordered(source.split_once("pub unsafe fn poll(").unwrap().1, &["if !scene::layout_write_admitted()", "poll(self.object())"]);
}

#[test]
fn unrelated_layouts_cannot_retire_cached_practice_children_at_a_reused_address() {
    let tick = include_str!("../src/runtime/ui/tick.rs");
    let layout = tick.find("let practice_layout = name == INFO_TRAINING || waiting;").unwrap();
    let generation = tick.find("if practice_layout && registration {").unwrap();
    let scope = tick.find("let _draw_scope = if practice_layout {").unwrap();
    let draw = tick.find("origin.filter(|_| practice_layout).and_then(|_| hud::run(").unwrap();
    let retire = tick.find("if origin.is_none() && practice_layout { hitbox::retire_layout_orbs(layout); }").unwrap();
    assert!(layout < generation && generation < scope && scope < draw && draw < retire);
}
