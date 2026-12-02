use model::state::{ids::{C, Table}, record::Steve, steve as steve_layout};
use std::cell::RefCell;

mod model {
    pub mod state {
        pub mod ids {
            #[derive(Clone, Copy)]
            pub enum C {
                SteveMatG1, SteveMatWood, SteveMatStone, SteveMatIron,
                SteveMatGold, SteveMatRedstone, SteveMatDiamond, SteveExtendBuffer, SteveHeldTool,
            }

            pub struct Table;

            impl Table {
                pub fn resolved(&self, _: C) -> bool { true }
                pub fn get(&self, c: C) -> i32 { c as i32 }
            }
        }

        pub mod record {
            // RECORD
        }

        pub mod steve {
            // MODEL
        }
    }
}

thread_local! {
    static COUNTS: RefCell<[i32; 7]> = RefCell::new([0; 7]);
    static EVENTS: RefCell<Vec<&'static str>> = RefCell::new(Vec::new());
    static TOOLS: RefCell<[u32; 12]> = RefCell::new([0; 12]);
}

mod n {
    pub unsafe fn work_get_int64(_: usize, _: i32) -> i64 {
        super::TOOLS.with(|tools| tools.as_ptr() as i64)
    }
    pub unsafe fn sub_material_num(_: usize, _: i32) {
        super::EVENTS.with(|events| events.borrow_mut().push("hud"));
    }
}

mod natives {
    pub unsafe fn get_int(_: usize, id: i32) -> i32 {
        super::COUNTS.with(|counts| counts.borrow().get(id as usize).copied().unwrap_or(-1))
    }
    pub unsafe fn set_int(_: usize, value: i32, id: i32) {
        super::COUNTS.with(|counts| counts.borrow_mut()[id as usize] = value);
        super::EVENTS.with(|events| events.borrow_mut().push("count"));
    }
}

fn id(ids: &Table, c: C) -> Option<i32> {
    ids.resolved(c).then(|| ids.get(c))
}

// RESTORE

fn main() {
    // SAVED
    unsafe { steve_write(1, &Table, &saved) };
    COUNTS.with(|counts| assert_eq!(*counts.borrow(), [66, 34, 0, 0, 12, 15, 5]));
    EVENTS.with(|events| assert_eq!(*events.borrow(), ["count"; 7].into_iter().chain(["hud"; 7]).collect::<Vec<_>>()));

    // Keep the native flag independent of durability: a whole-record rewrite would clear it.
    TOOLS.with(|tools| tools.borrow_mut()[11] = 0x1234);
    let before = TOOLS.with(|tools| *tools.borrow());
    let mut cells = [0; 11];
    cells[4] = 3; // Gold count only.
    unsafe { steve_patch(1, &Table, &cells) };
    TOOLS.with(|tools| assert_eq!(*tools.borrow(), before));
    cells[4] = 0;
    cells[7] = 6; // Sword material only.
    unsafe { steve_patch(1, &Table, &cells) };
    let mut expected = before;
    expected[0] = (before[0] & !0xff) | 6;
    TOOLS.with(|tools| assert_eq!(*tools.borrow(), expected));
}
