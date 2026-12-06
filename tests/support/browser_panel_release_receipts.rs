use std::cell::Cell;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Fault { None, CategoryScene, RoleScene, RoleReplaced, StatusScene, PanelReplaced }
thread_local! {
    static FAULT: Cell<Fault> = const { Cell::new(Fault::None) };
    static SESSION: Cell<u8> = const { Cell::new(1) };
    static OBJECT: Cell<u32> = const { Cell::new(7) };
    static ACCESSOR: Cell<usize> = const { Cell::new(0) };
    static CLEAN: Cell<bool> = const { Cell::new(false) };
    static CATEGORY: Cell<u8> = const { Cell::new(0) };
    static ROLE: Cell<u8> = const { Cell::new(0) };
    static STATUS: Cell<u8> = const { Cell::new(0) };
    static PANEL_LOOKUP: Cell<u8> = const { Cell::new(0) };
    static BODY_HOLDS: Cell<u8> = const { Cell::new(0) };
}

fn fault() -> Fault { FAULT.with(Cell::get) }
fn tick(counter: &'static std::thread::LocalKey<Cell<u8>>) { counter.with(|n| n.set(n.get() + 1)); }
struct BattleObjectModuleAccessor { battle_object_id: u32 }

mod engine {
    pub(crate) mod lobby {
        pub(crate) mod practice_policy {
            #[derive(Clone, Copy, PartialEq, Eq)]
            pub enum Context { Waiting }
            impl Context {
                pub fn role(self, entry: i32) -> Option<usize> { (entry == 4).then_some(1) }
            }
        }
    }
}

mod scene {
    pub type Session = u8;
    pub fn receipt() -> Option<Session> {
        let scene = super::SESSION.with(std::cell::Cell::get);
        (scene != 0).then_some(scene)
    }
    pub fn can_return_to(session: Session) -> bool { receipt() == Some(session) }
}
mod state_natives {
    use super::*;
    pub fn object_is_active(object: u32) -> bool { OBJECT.with(Cell::get) == object }
    pub fn object_accessor(object: u32) -> usize {
        assert!(object_is_active(object));
        ACCESSOR.with(Cell::get)
    }
}

mod runtime {
    use super::*;
    pub(crate) mod compat {
        pub(crate) mod sync { pub fn read(value: &usize) -> usize { *value } }
    }
    pub(crate) mod ui {
        pub(crate) mod state { pub fn holds_cpu(_: bool) -> bool { false } }
    }
    pub(crate) mod lobby {
        pub(crate) mod training {
            pub(crate) mod practice {
                use crate::*;
                use crate::engine::lobby::practice_policy::Context;
                pub fn try_context() -> Result<Option<Context>, ()> { Ok(Some(Context::Waiting)) }
                fn enabled_in(context: Option<Context>) -> bool { context.is_some() }
                mod common {
                    use crate::*;
                    pub static FIGHTER_MANAGER_ADDR: usize = 32;
                    pub fn is_fighter(_: &BattleObjectModuleAccessor) -> bool {
                        tick(&CATEGORY);
                        if fault() == Fault::CategoryScene { SESSION.with(|session| session.set(0)); }
                        true
                    }
                }
                mod native_fields {
                    pub fn child(_: usize, _: usize) -> Option<usize> { Some(32) }
                    pub fn object(_: usize) -> bool { true }
                    pub fn read<T: From<u32>>(_: usize, _: usize) -> Option<T> { Some(4u32.into()) }
                }
                mod app {
                    pub struct FighterEntryID(pub i32);
                    pub struct FighterManager;
                }
                use app::FighterManager;
                impl FighterManager {
                    fn get_fighter_entry(_: *mut Self, index: app::FighterEntryID) -> *const u8 {
                        assert_eq!(index.0, 4);
                        tick(&PANEL_LOOKUP);
                        128 as *const u8
                    }
                }

                // PANEL_LOOKUP
            }
        }
    }
    pub(crate) mod macros {
        pub fn ready() -> bool { true }
        pub(crate) mod named_macros {
            use super::super::*;
            use crate::runtime::lobby::training::practice;
            use std::sync::Mutex;
            #[derive(Clone, Copy)]
            struct PanelStop { origin: scene::Session, object: u32, accessor: usize, entry: usize }
            struct Access;
            impl Access { fn enter(&self, _: impl FnOnce()) -> Option<()> { Some(()) } }
            static PANEL_STOP_ACCESS: Access = Access;
            static PANEL_STOPS: Mutex<Vec<PanelStop>> = Mutex::new(Vec::new());
            fn lock_write<T>(lock: &Mutex<T>) -> std::sync::MutexGuard<'_, T> { lock.lock().unwrap() }
            fn return_panel_stops(_: scene::Session) {}
            fn return_panel_stop(_: PanelStop) { unreachable!() }
            fn acquire_panel_stop(stop: PanelStop) {
                assert_eq!(stop.entry, 128);
                assert_eq!(stop.object, OBJECT.with(Cell::get));
                assert_eq!(scene::receipt(), Some(stop.origin));
                tick(&BODY_HOLDS);
            }
            pub struct Queries { pub clip_previewing: bool, pub replay_loading: bool, pub panel_visible: bool, pub browser_release: bool }
            pub fn hook_queries() -> Queries {
                Queries { clip_previewing: false, replay_loading: false, panel_visible: true, browser_release: true }
            }

            // NAMED_PANEL
        }
        pub(crate) mod replay_capture {
            use super::super::*;
            fn quiescing_capture() -> bool { true }
            fn clean_statuses() -> [i32; 1] { [7] }
            struct StatusModule;
            impl StatusModule {
                fn status_kind(_: &mut BattleObjectModuleAccessor) -> i32 {
                    tick(&STATUS);
                    if fault() == Fault::StatusScene { SESSION.with(|session| session.set(0)); }
                    if CLEAN.with(Cell::get) { 7 } else { 9 }
                }
            }

            // CLIP_BROWSER
        }
    }
}

struct WorkModule;
enum FighterId { Player = 0 }
static FIGHTER_INSTANCE_WORK_ID_INT_ENTRY_ID: &i32 = &3;
impl WorkModule {
    fn get_int(_: *mut BattleObjectModuleAccessor, _: i32) -> i32 {
        if CATEGORY.with(Cell::get) == 1 {
            tick(&ROLE);
            if fault() == Fault::RoleScene { SESSION.with(|session| session.set(0)); }
            if fault() == Fault::RoleReplaced { OBJECT.with(|object| object.set(8)); }
        } else if fault() == Fault::PanelReplaced {
            OBJECT.with(|object| object.set(8));
        }
        4
    }
}

#[test]
fn stale_role_or_status_never_uses_a_later_actor() {
    for (scenario, clean, role, status, lookup, holds) in [
        (Fault::CategoryScene, false, 0, 0, 0, 0),
        (Fault::RoleScene, false, 1, 0, 0, 0), (Fault::RoleReplaced, false, 1, 0, 0, 0),
        (Fault::StatusScene, true, 1, 1, 0, 0), (Fault::PanelReplaced, true, 1, 1, 0, 0),
        (Fault::None, false, 1, 1, 0, 0), (Fault::None, true, 1, 1, 1, 1),
    ] {
        FAULT.with(|fault| fault.set(scenario));
        CLEAN.with(|saved| saved.set(clean));
        SESSION.with(|session| session.set(1));
        OBJECT.with(|object| object.set(7));
        for count in [&CATEGORY, &ROLE, &STATUS, &PANEL_LOOKUP, &BODY_HOLDS] { count.with(|n| n.set(0)); }
        let mut module = BattleObjectModuleAccessor { battle_object_id: 7 };
        ACCESSOR.with(|accessor| accessor.set(&mut module as *mut BattleObjectModuleAccessor as usize));
        unsafe { runtime::macros::named_macros::hold_panel_fighter(1, &mut module); }
        assert_eq!((ROLE.with(Cell::get), STATUS.with(Cell::get), PANEL_LOOKUP.with(Cell::get),
            BODY_HOLDS.with(Cell::get)), (role, status, lookup, holds), "{scenario:?}");
    }
}
