use std::cell::Cell;

thread_local! {
    static RETURNING: Cell<Option<runtime::scene::Session>> = const { Cell::new(None) };
}

mod runtime {
    pub mod scene {
        #[derive(Clone, Copy, PartialEq, Eq)]
        pub struct Session(pub usize);
        pub fn can_return_in_mode(owner: Session) -> bool {
            crate::RETURNING.with(std::cell::Cell::get) == Some(owner)
        }
    }
}
mod engine {
    pub mod seams {
        pub mod native_fields {
            pub unsafe fn write_unchecked<T>(base: usize, offset: usize, value: T) {
                ((base + offset) as *mut T).write(value);
            }
        }
    }
}

fn aligned(at: *const u8) -> bool { !at.is_null() && (at as usize).is_multiple_of(8) }
unsafe fn read<T: Copy>(address: *const u8, offset: usize) -> T { address.add(offset).cast::<T>().read() }

// HUD_DEPTH

#[test]
fn late_returns_leave_another_visit_manager_or_native_depth_untouched() {
    use runtime::scene::Session;
    let mut manager = [0u64, 0, 0, 4];
    let mut next = [0u64, 0, 0, 4];
    let old_manager = manager.as_mut_ptr().cast::<u8>();
    let mut fighter_manager = [old_manager];
    let manager_root = fighter_manager.as_mut_ptr().cast::<u8>();
    let root = &manager_root as *const *mut u8 as usize;

    RETURNING.with(|owner| owner.set(Some(Session(2))));
    assert!(!unsafe { return_hud_dispatch_depth(Session(1), root, old_manager, 3) });
    assert_eq!(manager[3], 4);

    RETURNING.with(|owner| owner.set(Some(Session(1))));
    fighter_manager[0] = next.as_mut_ptr().cast();
    assert!(!unsafe { return_hud_dispatch_depth(Session(1), root, old_manager, 3) });
    assert_eq!((manager[3], next[3]), (4, 4));

    fighter_manager[0] = old_manager;
    unsafe { (old_manager.add(0x18) as *mut u32).write(5); }
    assert!(!unsafe { return_hud_dispatch_depth(Session(1), root, old_manager, 3) });
    assert_eq!(manager[3], 5);

    assert!(unsafe { return_hud_dispatch_depth(Session(1), root, old_manager, 4) });
    assert_eq!(manager[3], 4);
}
