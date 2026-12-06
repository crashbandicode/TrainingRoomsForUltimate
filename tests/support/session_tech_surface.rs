use std::cell::Cell;
use runtime::scene::{PRACTICE, Session};
use model::scene::Scene;

const BODY: usize = 0x2200;
const RANGE: [f32; 4] = [-5.0, 5.0, 5.0, -5.0];
const OUTLINE: u8 = 2;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Interruption { Range, Collision }

thread_local! {
    static INTERRUPT: Cell<Option<Interruption>> = const { Cell::new(None) };
    static READS: Cell<u8> = const { Cell::new(0) };
}

fn open() -> Session {
    assert!(PRACTICE.sample(PRACTICE.observe(), Some(Scene::Training), true, true).is_none());
    PRACTICE.current().unwrap()
}
fn successor() -> Session {
    let old = PRACTICE.current().unwrap();
    PRACTICE.finish(PRACTICE.player_destroyed().unwrap());
    let new = open();
    assert_ne!(old, new);
    new
}
fn interrupt(at: Interruption) {
    if INTERRUPT.with(Cell::get) == Some(at) {
        INTERRUPT.with(|next| next.set(None));
        tech::reset(successor());
    }
}

mod model {
    pub mod lobby_flag {
        pub struct Scene { pub initialized: bool, pub mode: u32, pub melee: u8 }
        pub fn is_waiting_room(_: Scene) -> bool { false }
    }
    pub mod scene {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Scene { Training, Lobby }
        pub mod session {
            // PRACTICE_CLOCK
        }
    }
    pub mod btt_terrain {
        pub fn snap_surface(_: &crate::tech::Surfaces, free: [f32; 2], delta: [f32; 2], _: [f32; 4])
            -> ([f32; 2], Option<[f32; 2]>) {
            (free, Some(delta))
        }
    }
}
mod runtime {
    pub mod scene {
        pub use crate::model::scene::session::{PRACTICE, Request, Session};
        pub fn receipt() -> Option<Session> { PRACTICE.current() }
    }
}
type FrameReceipt = u8;

mod cpu {
    use super::FrameReceipt;
    // Keep the copied role and accessor the same across both practices.
    pub fn tech_player_receipt() -> Result<Option<FrameReceipt>, ()> { Ok(Some(1)) }
    pub fn cached_tech_player_matches(training: FrameReceipt) -> bool { training == 1 }
}
mod tech_adapter {
    pub fn tech_ready() -> bool { true }
}
mod tech_surfaces {
    use super::{FrameReceipt, runtime::scene};
    // TECH_SURFACE_LIVE
}
mod tech {
    use super::*;
    use runtime::scene;
    use tech_surfaces::surface_walk_live;

    const RESET_RUN: u8 = 1;
    const RESET_OUTLINE: u8 = OUTLINE;
    static RESET: scene::Request = scene::Request::new();
    const MAX_LINES: usize = 2;
    type Floor = [[f32; 2]; 2];

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct StageEpoch { stage: i32, form: u32, training: FrameReceipt }
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum SurfaceKind { Floor }
    #[derive(Clone, Copy)]
    struct Point { x: f32, y: f32 }
    struct Line { ends: [Point; 2] }
    const LINE: Line = Line { ends: [Point { x: -1.0, y: 0.0 }, Point { x: 1.0, y: 0.0 }] };
    impl Line { fn kind(&self) -> Option<SurfaceKind> { Some(SurfaceKind::Floor) } }
    pub(super) struct Surfaces { epoch: Option<StageEpoch>, complete: bool }
    impl Surfaces {
        fn bind(&mut self, epoch: StageEpoch) -> bool {
            if self.epoch == Some(epoch) { return false; }
            self.epoch = Some(epoch);
            self.discard();
            true
        }
        fn discard(&mut self) { self.complete = false; }
        fn lines(&self) -> impl Iterator<Item = Line> { self.complete.then_some(LINE).into_iter() }
        fn epoch(&self) -> Option<StageEpoch> { self.epoch }
    }
    struct NativeSource;
    impl NativeSource {
        unsafe fn for_surface_walk(origin: Session, training: FrameReceipt, accessor: usize) -> Option<Self> {
            assert_eq!(accessor, BODY);
            surface_walk_live(origin, training).then_some(Self)
        }
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(super) enum Found { More, Done, Failed }
    struct Discovery;
    impl Discovery {
        const NEW: Self = Self;
        fn walked(&self, surfaces: &Surfaces) -> bool { surfaces.complete }
        fn walk_step(&mut self, _: &mut NativeSource, _: [f32; 4], surfaces: &mut Surfaces) -> Found {
            READS.with(|reads| reads.set(reads.get() + 1));
            interrupt(Interruption::Collision);
            surfaces.complete = true;
            Found::Done
        }
    }
    struct ViewState {
        surfaces: Surfaces,
        discovery: Discovery,
        walk_origin: Option<Session>,
        snap_session: Option<(Session, u32)>,
        snap_status: Found,
        range: Option<[f32; 4]>,
    }
    struct ViewLock(std::sync::Mutex<ViewState>);
    impl ViewLock {
        fn try_lock(&self) -> Option<std::sync::MutexGuard<'_, ViewState>> { self.0.try_lock().ok() }
    }
    static VIEW: ViewLock = ViewLock(std::sync::Mutex::new(ViewState {
        surfaces: Surfaces { epoch: None, complete: false },
        discovery: Discovery::NEW,
        walk_origin: None,
        snap_session: None,
        snap_status: Found::More,
        range: None,
    }));
    mod natives {
        pub(super) fn stage_form(_: i32) -> Option<u32> { Some(0) }
        pub(super) fn camera_limit_range() -> Option<[f32; 4]> {
            super::interrupt(super::Interruption::Range);
            Some(super::RANGE)
        }
    }
    mod picker {
        pub(super) fn picker_range(_: [f32; 4]) -> bool { true }
    }

    // TECH_SURFACE_ENTRIES

    pub(super) fn clear_view() {
        let mut view = VIEW.try_lock().unwrap();
        view.surfaces.epoch = None;
        view.surfaces.complete = false;
        view.walk_origin = None;
        view.snap_session = None;
        view.snap_status = Found::More;
        view.range = None;
        READS.with(|reads| reads.set(0));
    }
    pub(super) fn reset_bits() -> u8 { RESET.peek(&PRACTICE).unwrap_or(0) }
    pub(super) fn bound_stage() -> Option<i32> { VIEW.try_lock().unwrap().surfaces.epoch().map(|epoch| epoch.stage) }
    pub(super) fn published() -> Option<(Session, u32)> { VIEW.try_lock().unwrap().snap_session }
}

#[test]
fn snap_issuer_cannot_clear_a_successors_outline_reset_or_publish_old_geometry() {
    tech::clear_view();
    let old = open();
    unsafe { tech::snap_scan(old, BODY, 3, 9); }
    assert!(tech::snap_hover(9, [0.0; 2], [1.0; 2]).is_some());
    READS.with(|reads| reads.set(0));
    INTERRUPT.with(|next| next.set(Some(Interruption::Range)));
    unsafe { tech::snap_scan(old, BODY, 4, 9); }
    assert_ne!(tech::reset_bits() & OUTLINE, 0);
    assert_eq!(tech::bound_stage(), Some(3));
    assert_eq!(READS.with(Cell::get), 0);
    assert_eq!(tech::published(), None);
    assert_eq!(tech::snap_hover(9, [0.0; 2], [1.0; 2]), None);

    let new = PRACTICE.current().unwrap();
    unsafe { tech::snap_scan(new, BODY, 5, 9); }
    assert_eq!(tech::reset_bits() & OUTLINE, 0);
    assert_eq!(tech::bound_stage(), Some(5));
    assert_eq!(tech::published(), Some((new, 9)));
    assert!(tech::snap_hover(9, [0.0; 2], [1.0; 2]).is_some());

    // Even before any Reset or new scan, a later practice cannot receive that copied snap.
    successor();
    assert_eq!(tech::snap_hover(9, [0.0; 2], [1.0; 2]), None);
}

#[test]
fn completed_floor_reply_is_discarded_if_collision_read_loses_its_issuer() {
    tech::clear_view();
    let old = open();
    let mut found = tech::Found::Failed;
    let mut out = [[[99.0; 2]; 2]; 2];
    INTERRUPT.with(|next| next.set(Some(Interruption::Collision)));
    assert_eq!(unsafe { tech::floors(old, BODY, (3, 0), RANGE, &mut found, &mut out) }, None);
    assert_eq!(found, tech::Found::Failed);
    assert_eq!(out, [[[99.0; 2]; 2]; 2]);
    assert_ne!(tech::reset_bits() & OUTLINE, 0);
    assert_eq!(READS.with(Cell::get), 1);

    let new = PRACTICE.current().unwrap();
    assert_eq!(unsafe { tech::floors(new, BODY, (4, 0), RANGE, &mut found, &mut out) }, Some(1));
    assert_eq!(found, tech::Found::Done);
    assert_eq!(out[0], [[-1.0, 0.0], [1.0, 0.0]]);
    assert_eq!(tech::reset_bits() & OUTLINE, 0);
}

