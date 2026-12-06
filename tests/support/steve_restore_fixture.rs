use model::state::{ids::{C, Table}, record::Steve, steve as steve_layout};
use std::cell::{Cell, RefCell};

mod runtime {
    pub mod scene {
        #[derive(Clone, Copy, PartialEq, Eq)]
        pub struct Session(pub u32);
    }
}

mod states {
    pub fn origin_live(origin: super::Session) -> bool {
        super::OWNER.with(|owner| owner.get() == origin)
    }
}
use runtime::scene::Session;

#[derive(Clone, Copy)]
enum Step { Steve([u8; 11]) }
struct Plan(Step);
impl Plan {
    fn iter(&self) -> impl Iterator<Item = Step> { std::iter::once(self.0) }
}

mod model {
    pub mod state {
        // READ_WHILE_CURRENT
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
    static OWNER: Cell<Session> = const { Cell::new(Session(1)) };
    static RETIRE_ON_WRITE: Cell<bool> = const { Cell::new(false) };
    static RETIRE_IN_TOOL_GETTER: Cell<bool> = const { Cell::new(false) };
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
        if id == super::C::SteveHeldTool as i32 && super::RETIRE_IN_TOOL_GETTER.with(|armed| armed.replace(false)) {
            super::OWNER.with(|owner| owner.set(super::Session(owner.get().0 + 1)));
        }
        super::COUNTS.with(|counts| counts.borrow().get(id as usize).copied().unwrap_or(-1))
    }
    pub unsafe fn set_int(_: usize, value: i32, id: i32) {
        super::COUNTS.with(|counts| counts.borrow_mut()[id as usize] = value);
        super::EVENTS.with(|events| events.borrow_mut().push("count"));
        if super::RETIRE_ON_WRITE.with(|armed| armed.replace(false)) {
            super::OWNER.with(|owner| owner.set(super::Session(owner.get().0 + 1)));
        }
    }
}

fn id(ids: &Table, c: C) -> Option<i32> {
    ids.resolved(c).then(|| ids.get(c))
}

mod state_restore {
    use super::*;
    // RESTORE
}

mod state_effects {
    use super::*;
    // CHARGE
}

fn charge(origin: Session, cells: [u8; 11]) {
    unsafe { state_effects::run_charge(origin, 1, 1, 0, &Table, &Plan(Step::Steve(cells))) };
}

fn main() {
    // SAVED
    let origin = OWNER.with(Cell::get);
    unsafe { state_restore::steve_write(origin, 1, &Table, &saved) };
    COUNTS.with(|counts| assert_eq!(*counts.borrow(), [66, 34, 0, 0, 12, 15, 5]));
    EVENTS.with(|events| assert_eq!(*events.borrow(), ["count"; 7].into_iter().chain(["hud"; 7]).collect::<Vec<_>>()));

    // Keep the native flag independent of durability: a whole-record rewrite would clear it.
    TOOLS.with(|tools| tools.borrow_mut()[11] = 0x1234);
    let before = TOOLS.with(|tools| *tools.borrow());
    let mut cells = [0; 11];
    cells[4] = 3; // Gold count only.
    charge(origin, cells);
    TOOLS.with(|tools| assert_eq!(*tools.borrow(), before));
    cells[4] = 0;
    cells[7] = 6; // Sword material only.
    charge(origin, cells);
    let mut expected = before;
    expected[0] = (before[0] & !0xff) | 6;
    TOOLS.with(|tools| assert_eq!(*tools.borrow(), expected));

    // A native count write reenters into the next practice, at the same accessor.
    COUNTS.with(|counts| *counts.borrow_mut() = [0; 7]);
    EVENTS.with(|events| events.borrow_mut().clear());
    RETIRE_ON_WRITE.with(|armed| armed.set(true));
    unsafe { state_restore::steve_write(origin, 1, &Table, &saved) };
    COUNTS.with(|counts| assert_eq!(*counts.borrow(), [66, 0, 0, 0, 0, 0, 0]));
    EVENTS.with(|events| assert_eq!(*events.borrow(), ["count"]));

    // An already stale charge does not even reach the nested Steve writer.
    charge(origin, cells);
    EVENTS.with(|events| assert_eq!(*events.borrow(), ["count"]));

    // The new owner can run the same charge. If another retirement happens in
    // its native held-tool query, skip both the raw tool fields and the HUD.
    let next = OWNER.with(Cell::get);
    cells[7] = 2;
    RETIRE_IN_TOOL_GETTER.with(|armed| armed.set(true));
    charge(next, cells);
    TOOLS.with(|tools| assert_eq!(*tools.borrow(), expected));
    EVENTS.with(|events| assert_eq!(*events.borrow(), ["count"]));
    charge(OWNER.with(Cell::get), cells);
    expected[0] = (expected[0] & !0xff) | 2;
    TOOLS.with(|tools| assert_eq!(*tools.borrow(), expected));
}
