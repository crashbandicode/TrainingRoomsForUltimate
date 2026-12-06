use std::cell::Cell;

mod field {
    pub unsafe fn read_unchecked<T: Copy>(address: usize, offset: usize) -> T {
        ((address + offset) as *const T).read_volatile()
    }
    pub unsafe fn write_unchecked<T: Copy>(address: usize, offset: usize, value: T) {
        ((address + offset) as *mut T).write_volatile(value);
    }
}
#[path = "../../src/runtime/p1/transaction.rs"]
mod transaction;

#[test]
fn retirement_during_rank_selection_skips_reset_and_returns_only_the_process_stream() {
    let current = Cell::new(true);
    let reset = Cell::new(false);
    let mut flag = 0u8;
    let mut rng = [21u8; 20];
    let random = rng.as_mut_ptr() as usize;
    let applied = unsafe { transaction::with_stream(random, None, || true, || {
        transaction::initialize(&mut flag as *mut u8 as usize, || current.get(), || false, || {
            field::write_unchecked(random, 0, [42u8; 20]);
            current.set(false);
        }, || reset.set(true))
    }) };
    assert!(applied.is_none());
    assert_eq!((flag, reset.get(), rng), (0, false, [21; 20]));
}

#[test]
fn an_operation_slot_reassigned_during_stock_reset_keeps_its_native_value() {
    let current = Cell::new(true);
    let mut flag = 0u8;
    let address = &mut flag as *mut u8 as usize;
    assert!(unsafe { transaction::initialize(address, || current.get(), || current.get(), || (), || {
        assert_eq!(field::read_unchecked::<u8>(address, 0), 1);
        current.set(false);
        field::write_unchecked(address, 0, 9u8);
    }) }.is_none());
    assert_eq!(flag, 9);
    current.set(true);
    assert!(unsafe { transaction::initialize(address, || current.get(), || current.get(), || (), || {
        assert_eq!(field::read_unchecked::<u8>(address, 0), 1);
    }) }.is_some());
    assert_eq!(flag, 9);
}

#[test]
fn the_full_controller_image_and_private_stream_have_independent_owners() {
    let current = Cell::new(true);
    let old_actor = Cell::new(true);
    let mut storage = [0x1111_1111u32; 24];
    let ctrl = storage.as_mut_ptr() as usize;
    let mut rng = [2u8; 20];
    let random = rng.as_mut_ptr() as usize;
    let run = |lose_owner: bool, retain_actor: bool| unsafe {
        current.set(true);
        old_actor.set(true);
        transaction::with_stream(random, Some([3u8; 20]), || true, || {
            transaction::one_decision(ctrl, || current.get(), || old_actor.get(), || {
                assert_eq!(field::read_unchecked::<[u8; 20]>(random, 0), [3; 20]);
                field::write_unchecked(random, 0, [4u8; 20]);
                field::write_unchecked(ctrl, 0xc, [0x55u8; 0x4c]);
                field::write_unchecked(ctrl, 0xc, 7u32);
                field::write_unchecked(ctrl, 0x10, 1.0f32);
                field::write_unchecked(ctrl, 0x14, -0.5f32);
                current.set(!lose_owner);
                old_actor.set(retain_actor);
            })
        })
    };
    assert_eq!(run(false, true), Some(((7, 1.0, -0.5), [4; 20])));
    assert_eq!(storage, [0x1111_1111; 24]);
    assert_eq!(rng, [2; 20]);
    // A's mode-only departure still owes its input/rumble image, but no decision may escape.
    assert_eq!(run(true, true), None);
    assert_eq!(storage, [0x1111_1111; 24]);
    assert_eq!(rng, [2; 20]);
    // Address reused for B or a match: B's controller and clamped rumble stay as stock left them.
    assert_eq!(run(true, false), None);
    assert_eq!(storage[3], 7);
    assert_eq!(storage[21], 0x5555_5555);
    assert_eq!(rng, [2; 20]);
    let result = unsafe { transaction::with_stream(random, Some([3; 20]), || false, || {
        field::write_unchecked(random, 0, [8u8; 20]);
        Some(())
    }) };
    assert_eq!(result, None);
    assert_eq!(rng, [8; 20], "a replaced singleton receives no old stream hand-back");
}
