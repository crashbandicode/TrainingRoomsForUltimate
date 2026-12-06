use std::cell::{Cell, RefCell};
thread_local! {
    static OWNER: Cell<u32> = const { Cell::new(1) };
    static DEPARTURE: Cell<Option<(u32, bool)>> = const { Cell::new(None) };
    static WAITING_MODE: Cell<bool> = const { Cell::new(true) };
    static EVENTS: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    static RETIRE: Cell<Option<&'static str>> = const { Cell::new(None) };
}
const BODY: usize = 0x8800;
const OBJECT: u32 = 24;
fn observe(event: &'static str) {
    EVENTS.with(|events| events.borrow_mut().push(event));
    if RETIRE.with(|retire| retire.get() == Some(event)) {
        RETIRE.with(|retire| retire.set(None));
        OWNER.with(|owner| owner.set(owner.get() + 1));
    }
}

mod scene {
    #[derive(Clone, Copy)]
    pub struct Session(pub u32);
    impl Session {
        pub fn scene(self) -> super::model::scene::Scene { super::model::scene::Scene::Lobby }
    }
    pub static PRACTICE: Clock = Clock;
    pub struct Clock;
    impl Clock {
        pub fn retiring_without_destruction(&self, owner: Session) -> bool {
            super::DEPARTURE.with(|depart| depart.get() == Some((owner.0, false)))
        }
        pub fn closed_without_destruction(&self, _: Session) -> bool { false }
    }
    pub fn waiting_room_now() -> bool { super::WAITING_MODE.with(std::cell::Cell::get) }
    pub fn is_native_training() -> bool { false }
}

mod states {
    pub fn origin_live(origin: super::scene::Session) -> bool {
        super::OWNER.with(|owner| owner.get() == origin.0)
    }
}

mod model {
    pub mod sites_pkg2 { pub const MOTION_CHANGE_HOOK_OFFSET: usize = 1; }
    pub mod scene { pub enum Scene { Training, Lobby } }
}
mod game { pub fn granted(_: usize) -> bool { true } }

#[derive(Clone, Copy)]
enum C { SituationGround, SituationAir, StatusWait, StatusFall }
fn konst(_: C) -> i32 { 1 }
#[derive(Clone, Copy)]
struct Origin { grounded: bool, facing: f32, at: [f32; 2] }
const POSE_SHOWN: u8 = 1;
const WAIT: u64 = 1;
const FALL: u64 = 2;
struct Block;
impl Block {
    fn pose(&self, _: usize) -> (u8, ()) { (POSE_SHOWN, ()) }
}
struct CpuPreview { at: Origin, asleep: bool }
impl CpuPreview {
    fn origin(&self) -> Origin { self.at }
}

mod state {
    use super::*;
    pub struct Vector3f { pub x: f32, pub y: f32, pub z: f32 }
    pub fn object_is_active(object: u32) -> bool { object == OBJECT }
    pub fn object_accessor(_: u32) -> usize { BODY }
    pub fn clear_speed_all(_: usize) { observe("clear_speed"); }
    pub fn init_pos(_: usize, _: &Vector3f) { observe("init_pos"); }
    pub fn set_lr(_: usize, _: f32) { observe("facing"); }
    pub fn set_situation_kind(_: usize, _: i32) { observe("situation"); }
    pub fn status_request(_: usize, _: i32) { observe("status"); }
    pub fn set_sleep(_: usize, _: bool) { observe("wake"); }
}
mod natives {
    use super::*;
    pub fn battle_object_id(_: usize) -> u32 { OBJECT }
    pub fn is_anim_resource(_: usize, _: u64) -> bool { observe("anim_read"); true }
    pub fn set_next_no_comp(_: usize) { observe("no_comp"); }
    pub fn change_motion(_: usize, _: u64, _: f32, _: f32, _: bool) { observe("change_motion"); }
    pub fn ground_update_shape(_: usize, _: bool) { observe("shape"); }
}
mod scrub {
    use super::*;
    use super::placement;
    // ACTOR
    pub(super) unsafe fn restore(origin: scene::Session, at: Origin) {
        if let Some(actor) = Actor::from_live_accessor(origin, BODY) {
            super::placement::restore_posed(BODY, at, 1, &|| actor.live());
        }
    }
    pub(super) unsafe fn handback(origin: scene::Session, at: Origin) {
        use super::placement;
        let actor = Actor { origin, accessor: BODY, object: OBJECT };
        let returning = || actor.same(|| retiring_in_place(origin));
        restore_hold(&Block, 0, &CpuPreview { at, asleep: true }, BODY, &returning);
    }
}
mod placement {
    use super::*;
    // PLACEMENT
}

#[test]
fn session_scrub_runtime_interposition() {
    let destination = Origin { grounded: true, at: [1.0, 2.0], facing: -1.0 };
    RETIRE.with(|retire| retire.set(Some("anim_read")));
    unsafe { scrub::restore(scene::Session(1), destination); }
    EVENTS.with(|events| assert_eq!(*events.borrow(), ["facing", "situation", "anim_read"]));

    // A callback on the same exact accessor and object ID cannot adopt B.
    unsafe { scrub::restore(scene::Session(1), destination); }
    EVENTS.with(|events| {
        assert_eq!(*events.borrow(), ["facing", "situation", "anim_read"]);
        events.borrow_mut().clear();
    });
    RETIRE.with(|retire| retire.set(Some("clear_speed")));
    unsafe { scrub::restore(scene::Session(2), destination); }
    EVENTS.with(|events| {
        assert_eq!(*events.borrow(), ["facing", "situation", "anim_read", "no_comp", "change_motion", "shape", "clear_speed"]);
        events.borrow_mut().clear();
    });
    unsafe { scrub::restore(scene::Session(3), destination); }
    EVENTS.with(|events| {
        assert_eq!(*events.borrow(),
            ["facing", "situation", "anim_read", "no_comp", "change_motion", "shape", "clear_speed", "init_pos", "facing", "situation", "status"]);
        events.borrow_mut().clear();
    });

    OWNER.with(|owner| owner.set(0));
    DEPARTURE.with(|depart| depart.set(Some((3, false))));
    unsafe { scrub::handback(scene::Session(3), destination); }
    EVENTS.with(|events| {
        assert_eq!(events.borrow().last(), Some(&"wake"));
        events.borrow_mut().clear();
    });
    DEPARTURE.with(|depart| depart.set(Some((3, true))));
    unsafe { scrub::handback(scene::Session(3), destination); }
    DEPARTURE.with(|depart| depart.set(Some((3, false))));
    WAITING_MODE.with(|mode| mode.set(false));
    unsafe { scrub::handback(scene::Session(3), destination); }
    EVENTS.with(|events| assert!(events.borrow().is_empty(), "destroyed actors and new mode receive no handback"));
}
