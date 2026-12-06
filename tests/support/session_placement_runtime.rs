use std::cell::{Cell, RefCell};

thread_local! {
    static EVENTS: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    static RETIRE_ON: Cell<Option<&'static str>> = const { Cell::new(None) };
    static DEPARTURE: Cell<Option<bool>> = const { Cell::new(None) };
    static NATIVE_MODE: Cell<Option<mode::Scene>> = const { Cell::new(Some(mode::Scene::Training)) };
    static CPU_ID: Cell<u32> = const { Cell::new(24) };
    static HERO: Cell<usize> = const { Cell::new(0) };
    static MIRROR: Cell<[i32; 4]> = const { Cell::new([4, 15, 10, 6]) };
}
const P1: usize = 0x7700;
const CPU: usize = 0x8800;
const FIRST_CPU_ID: u32 = 24;
const WORK: [i32; 4] = [100, 101, 102, 103];

fn checkpoint(event: &'static str) {
    EVENTS.with(|events| events.borrow_mut().push(event));
    if RETIRE_ON.with(|slot| slot.get() == Some(event)) {
        RETIRE_ON.with(|slot| slot.set(None));
        let clock = &scene::PRACTICE;
        let same_mode = DEPARTURE.with(Cell::get);
        let end = if same_mode.is_some() {
            if same_mode == Some(false) { NATIVE_MODE.with(|mode| mode.set(None)); }
            clock.sample(clock.observe(), None, false, false).unwrap()
        } else {
            clock.player_destroyed().unwrap()
        };
        record_runtime::end_placement_sleep(end.owner);
        clock.finish(end);
    }
}
fn events(want: &[&'static str]) {
    EVENTS.with(|events| {
        assert_eq!(&*events.borrow(), want);
        events.borrow_mut().clear();
    });
}

mod model {
    pub mod state { // READ_WHILE_CURRENT
    }
    pub mod scene { pub use crate::mode::Scene; }
    pub mod lobby_flag {
        pub struct Scene { pub initialized: bool, pub mode: u32, pub melee: u8 }
        pub fn is_waiting_room(_: Scene) -> bool { false }
    }
    pub mod sites_pkg3 {
        pub const STATE_CLEAR_SPEED_ALL_OFFSET: usize = 1;
        pub const STATE_INIT_POS_OFFSET: usize = 2;
        pub const STATE_SET_SITUATION_KIND_OFFSET: usize = 3;
        pub const STATE_STATUS_REQUEST_OFFSET: usize = 4;
    }
}
mod mode {
    #[derive(Clone, Copy)]
    pub enum Scene { Training, Lobby }
    pub mod practice {
        // PRACTICE_SESSION
    }
}
mod scene {
    pub use super::mode::practice::{Session, PRACTICE};
    pub fn is_native_training() -> bool {
        super::NATIVE_MODE.with(|mode| matches!(mode.get(), Some(super::mode::Scene::Training)))
    }
    pub fn waiting_room_now() -> bool {
        super::NATIVE_MODE.with(|mode| matches!(mode.get(), Some(super::mode::Scene::Lobby)))
    }
}
mod native_loan {
    use std::sync::atomic::Ordering;
    // BORROW_ACCESS
}
mod scrub_hold {
    use super::*;
    // RETIRING_IN_PLACE
}
mod states {
    pub fn origin_live(owner: super::scene::Session) -> bool { super::scene::PRACTICE.owns(owner) }
}
mod game { pub fn granted(_: usize) -> bool { true } }
mod state {
    use super::*;
    pub struct Vector3f { pub x: f32, pub y: f32, pub z: f32 }
    pub fn object_is_active(id: u32) -> bool { id == 1 || CPU_ID.with(Cell::get) == id }
    pub fn object_accessor(id: u32) -> usize { if id == 1 { P1 } else { CPU } }
    pub fn clear_speed_all(_: usize) { checkpoint("clear speed"); }
    pub fn init_pos(_: usize, _: &Vector3f) { checkpoint("position"); }
    pub fn set_lr(_: usize, _: f32) { checkpoint("facing"); }
    pub fn set_situation_kind(_: usize, _: i32) { checkpoint("situation"); }
    pub fn status_request(_: usize, _: i32) { checkpoint("status"); }
    pub fn set_sleep(_: usize, sleep: bool) { checkpoint(if sleep { "sleep" } else { "wake" }); }
    pub fn set_pos(_: usize, _: &Vector3f) { checkpoint("hold position"); }
    pub fn heal(_: usize, _: f32) { checkpoint("heal"); }
    pub fn add_damage(_: usize, _: f32) { checkpoint("damage"); }
}
mod natives {
    use super::*;
    pub fn module_accessor(_: i32) -> Option<usize> { Some(P1) }
    pub fn battle_object_id(accessor: usize) -> u32 { if accessor == P1 { 1 } else { CPU_ID.with(Cell::get) } }
    pub fn lr(_: usize) -> f32 { 1.0 }
    pub fn damage(_: usize, _: i32) -> f32 { 3.0 }
    pub fn status_kind(_: usize) -> i32 { konst(C::StatusDown) }
    pub fn is_flag(_: usize, _: i32) -> bool { false }
    pub fn motion_kind(_: usize) -> u64 { 0 }
    pub fn change_status_force(_: usize, _: i32, _: bool) { checkpoint("force status"); }
    pub fn set_flag(_: usize, _: bool, _: i32) { checkpoint("down flag"); }
    pub fn change_motion(_: usize, _: u64, _: f32, _: f32, _: bool) { checkpoint("down motion"); }
    pub fn fighter_entry(entry: i32) -> i32 { entry }
    pub fn entry_active_body(_: i32) -> usize { HERO.with(Cell::get) }
    pub fn fighter_accessor(_: usize) -> usize { CPU }
    pub fn get_int(_: usize, id: i32) -> i32 {
        if id == 99 { return 0; }
        checkpoint("read mirror");
        MIRROR.with(|mirror| mirror.get()[(id - 100) as usize])
    }
    pub fn set_int(_: usize, value: i32, id: i32) {
        if id < 100 {
            checkpoint("jumps");
        } else {
            MIRROR.with(|mirror| {
                let mut next = mirror.get();
                next[(id - 100) as usize] = value;
                mirror.set(next);
            });
            checkpoint("write mirror");
        }
    }
}
mod recorder {
    pub struct Body { pub accessor: usize }
    pub fn cpu_body() -> Option<Body> { Some(Body { accessor: super::CPU }) }
}

#[derive(Clone, Copy)]
enum C { SituationGround, SituationAir, StatusWait, StatusFall, StatusDown, FlagDownUp, WorkIntJumpCount }
fn konst(value: C) -> i32 { value as i32 }
const UNRESOLVED: i32 = -1;
#[derive(Clone, Copy, PartialEq, Eq)]
enum StartState { Standard, MissedTechUp, MissedTechDown, Trip }
#[derive(Clone, Copy)]
enum Place { OnStage, OffStage }
struct Plan { place: Place, at: [f32; 2], state: StartState, percent: Option<f32> }
enum Act { None, Write, Hold, Request }

mod record_place {
    use super::*;
    #[derive(Clone, Copy)]
    pub struct DownFace { up: bool, motion: u64 }
    pub fn down_face(_: StartState) -> Option<DownFace> { Some(DownFace { up: true, motion: 1 }) }
    pub fn first_status(_: StartState, _: Place) -> C { C::StatusWait }
    // DOWN_MODEL
}
mod placement {
    use super::*;
    use super::native_loan::BorrowAccess;
    #[derive(Clone, Copy, PartialEq, Eq)]
    // SHARED_PLACEMENT
}
mod record_runtime {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    static INSTALLED: AtomicBool = AtomicBool::new(true);
    // SLEEP_SLOTS
    struct DownAccess(placement::Actor, usize);
    // RECORD_PLACEMENT
    pub(super) unsafe fn demonstrate_wake(actor: placement::Actor) { wake([None, Some(actor)]); }
    pub(super) unsafe fn demonstrate_act(actor: placement::Actor, plan: Plan, action: Act) -> bool {
        act(actor, 1, plan, action, &mut None)
    }
}
mod edge {
    use super::*;
    #[derive(Clone, Copy)]
    pub(super) struct Stage;
    pub(super) enum Drill { GuardEdge }
    fn middle_cursor(_: Stage) -> [f32; 2] { [0.0, 0.0] }
    fn snap_player(_: usize, _: Drill, _: Stage, at: [f32; 2]) -> Option<[f32; 2]> {
        checkpoint("floor read");
        Some(at)
    }
    // EDGE_RESOURCES
    pub(super) unsafe fn reset(actor: placement::Actor) -> bool {
        reset_recovery_resources(P1, CPU, Stage, &|| actor.live())
    }
}
mod hero {
    use super::*;
    const COMMAND: u8 = 15;
    const ZOOM: u8 = COMMAND;
    const COMMAND_COUNT: usize = 4;
    // MODEL_ZOOM
    // HERO_COMMANDS
    extern "C" fn command_at(fighter: usize, index: i32) -> u8 {
        unsafe {
            let queue = ((fighter + QUEUE_STORAGE) as *const *const u8).read();
            *queue.add(index as usize)
        }
    }
    pub(super) unsafe fn force(actor: placement::Actor, queue: &mut [u8; 4]) -> bool {
        let mut fighter = [0usize; 32];
        let address = fighter.as_mut_ptr() as usize;
        let put = |offset, value| ((address + offset) as *mut usize).write(value);
        put(QUEUE_CAPACITY, 4);
        put(QUEUE_LEN, 4);
        put(QUEUE_HEAD, 0);
        put(QUEUE_STORAGE, queue.as_mut_ptr() as usize);
        HERO.with(|slot| slot.set(address));
        force_selected(command_at as *const () as usize - COMMAND_FROM_INDEX, CPU, 99, WORK, &|| actor.live())
    }
}
fn cpu_entry() -> i32 { 1 }

fn next_practice() -> scene::Session {
    next_practice_in(mode::Scene::Training)
}

fn next_practice_in(scene: mode::Scene) -> scene::Session {
    NATIVE_MODE.with(|native| native.set(Some(scene)));
    let clock = &scene::PRACTICE;
    assert!(clock.sample(clock.observe(), Some(scene), true, true).is_none());
    clock.current().unwrap()
}

#[test]
fn placement_aborts_after_reentry_and_a_real_next_registration_reuses_the_native_identity() {
    let a = next_practice();
    let old = unsafe { placement::Actor::from_live_accessor(a, CPU).unwrap() };

    RETIRE_ON.with(|slot| slot.set(Some("floor read")));
    assert!(!unsafe { edge::reset(old) });
    events(&["floor read"]);

    let b = next_practice();
    assert_ne!(a, b);
    let new = unsafe { placement::Actor::from_live_accessor(b, CPU).unwrap() };
    unsafe { record_runtime::demonstrate_wake(old) };
    events(&[]);
    unsafe { record_runtime::demonstrate_wake(new) };
    events(&["wake"]);

    // A new roster body on the same practice epoch and allocator address may not inherit a deferred wake.
    CPU_ID.with(|id| id.set(FIRST_CPU_ID + 1));
    unsafe { record_runtime::demonstrate_wake(new) };
    events(&[]);
    CPU_ID.with(|id| id.set(FIRST_CPU_ID));

    let down = || Plan { place: Place::OnStage, at: [1.0, 2.0], state: StartState::MissedTechUp, percent: None };
    RETIRE_ON.with(|slot| slot.set(Some("down flag")));
    assert!(!unsafe { record_runtime::demonstrate_act(new, down(), Act::Request) });
    events(&["clear speed", "position", "facing", "situation", "force status", "down flag"]);

    let c = next_practice();
    let current = unsafe { placement::Actor::from_live_accessor(c, CPU).unwrap() };
    assert!(unsafe { record_runtime::demonstrate_act(current, down(), Act::Request) });
    events(&["clear speed", "position", "facing", "situation", "force status", "down flag", "down motion"]);
    let trip = Plan { state: StartState::Trip, ..down() };
    assert!(unsafe { record_runtime::demonstrate_act(current, trip, Act::Request) });
    events(&["clear speed", "position", "facing", "situation", "force status"]);

    let mut queue = [4, 15, 10, 6];
    RETIRE_ON.with(|slot| slot.set(Some("read mirror")));
    assert!(!unsafe { hero::force(current, &mut queue) });
    events(&["read mirror"]);
    assert_eq!(queue, [4, 15, 10, 6], "the retired callback must not touch queue bytes");

    let d = next_practice();
    let next = unsafe { placement::Actor::from_live_accessor(d, CPU).unwrap() };
    assert!(unsafe { hero::force(next, &mut queue) });
    events(&["read mirror", "write mirror", "write mirror", "read mirror"]);
    assert_eq!(queue, [15, 4, 10, 6]);
}

#[test]
fn sleep_returns_to_the_same_fighter_only_on_a_native_mode_only_close() {
    let hold = || Plan { place: Place::OffStage, at: [1.0, 2.0], state: StartState::Standard, percent: None };
    let turn = |native_mode, same_mode| {
        let owner = next_practice_in(native_mode);
        let body = unsafe { placement::Actor::from_live_accessor(owner, CPU).unwrap() };
        DEPARTURE.with(|mode| mode.set(same_mode));
        RETIRE_ON.with(|on| on.set(Some("sleep")));
        assert!(!unsafe { record_runtime::demonstrate_act(body, hold(), Act::Hold) });
    };
    turn(mode::Scene::Training, Some(true));
    events(&["sleep", "wake"]);

    turn(mode::Scene::Lobby, Some(true));
    events(&["sleep", "wake"]);

    turn(mode::Scene::Lobby, Some(false));
    events(&["sleep"]);

    turn(mode::Scene::Training, None);
    events(&["sleep"]);

    let new_owner = next_practice();
    let new_body = unsafe { placement::Actor::from_live_accessor(new_owner, CPU).unwrap() };
    assert!(unsafe { record_runtime::demonstrate_act(new_body, hold(), Act::Hold) });
    events(&["sleep", "clear speed", "hold position"]);
    unsafe { record_runtime::demonstrate_wake(new_body) };
    events(&["wake"]);
}
