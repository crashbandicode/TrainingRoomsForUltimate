//! Exercise the production Parry state machine through the practice Start/Stop entry points.
macro_rules! lib_unit_tests {
    ($($body:tt)*) => {};
}

#[path = "support/scratch.rs"]
mod test_scratch;

#[path = "../src/model.rs"]
#[allow(dead_code)]
mod model;
#[path = "../src/runtime/features/parry.rs"]
#[allow(dead_code)]
mod parry;
#[path = "../src/runtime/features/practice.rs"]
#[allow(dead_code)]
mod practice;

fn start(game: model::practice_games::Game, how: practice::How) {
    if let Some(owner) = model::scene::session::PRACTICE.current() {
        practice::start(game, how, owner);
    }
}

fn stop() {
    if let Some(owner) = model::scene::session::PRACTICE.current() {
        practice::stop(owner);
    }
}

mod engine {
    pub mod rr_host {
        pub fn set_parry(_on: bool) {}
        pub fn set_parry_open(_open: bool) {}
        pub fn cpu_run_active() -> bool { true }
    }
}

mod runtime {
    pub mod scene { pub use crate::model::scene::session::{Session, PRACTICE}; }
    pub mod bridge_state {
        pub struct PracticeCapture;
        impl PracticeCapture {
            pub fn of(_game: crate::model::practice_games::Game) -> Self { Self }
            pub fn submit(self, _sample: impl FnOnce() -> crate::model::practice_state::Fields) {}
        }
    }

    pub mod diag_log {
        pub fn diagnostic(_message: core::fmt::Arguments<'_>) {}
    }
}

mod hitbox {
    use crate::model::{eggs, practice_games::Game};
    use crate::states::{BOTH, PLAYER};
    use std::sync::atomic::{AtomicBool, Ordering};

    static HIDE: AtomicBool = AtomicBool::new(true);
    static CPU_TARGET: AtomicBool = AtomicBool::new(false);
    static GLOBAL_HIDE: AtomicBool = AtomicBool::new(false);

    pub fn practice_started() {}
    pub fn eggs_start() {}
    pub fn stop_progress(owner: crate::runtime::scene::Session) { assert!(crate::runtime::scene::PRACTICE.owns(owner)); }
    pub fn eggs_running() -> bool { false }
    pub fn eggs_finished() -> bool { false }
    pub fn egg_cpu_target() -> bool { CPU_TARGET.load(Ordering::Relaxed) }

    pub fn set_visibility(hide: bool, cpu_target: bool, global_hide: bool) {
        HIDE.store(hide, Ordering::Relaxed);
        CPU_TARGET.store(cpu_target, Ordering::Relaxed);
        GLOBAL_HIDE.store(global_hide, Ordering::Relaxed);
    }

    pub fn target_buff_roles(game: Game) -> u8 {
        let hide = HIDE.load(Ordering::Relaxed);
        let cpu_target = egg_cpu_target();
        let global_hide = GLOBAL_HIDE.load(Ordering::Relaxed);
        if global_hide || eggs::hides_cpu(hide, game == Game::Eggs, cpu_target, game == Game::Btt) { PLAYER } else { BOTH }
    }
}

mod btt {
    pub static COURSE: crate::model::btt::CourseStart = crate::model::btt::CourseStart::new();
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    static REQUEST: AtomicU64 = AtomicU64::new(0);
    static INTERRUPT: AtomicBool = AtomicBool::new(false);

    pub fn session_status() -> crate::model::practice_games::SessionStatus { crate::model::practice_games::SessionStatus::Preparing }
    pub fn menu_start() -> crate::practice::How {
        crate::practice::How { btt_menu_scene: Some(crate::practice::btt_scene_generation()), ..Default::default() }
    }
    pub fn depart_during_start() { INTERRUPT.store(true, Ordering::Release); }
    pub fn retire_scene() {}
    pub fn open_placing_entry(_scene: u32, _entry: crate::model::btt::PathEntry) -> bool { false }
    pub fn start(_place: bool, activation: u64, _entry: Option<crate::model::btt::PathEntry>) {
        if INTERRUPT.swap(false, Ordering::AcqRel) { crate::practice::end_practice(); }
        REQUEST.store(activation, Ordering::Release);
    }
    pub fn running() -> bool { false }
    pub fn starting() -> bool {
        crate::practice::is_btt_start(REQUEST.load(Ordering::Acquire))
    }
}

mod mashout {
    pub fn start(_: crate::model::scene::session::Session) {}
}

mod states {
    use std::sync::atomic::{AtomicU8, Ordering};

    pub const PLAYER: u8 = 1;
    pub const BOTH: u8 = 3;
    static BUFFS: AtomicU8 = AtomicU8::new(0);

    pub fn request_buffs_for(_owner: crate::model::scene::session::Session, roles: u8) {
        BUFFS.fetch_or(roles, Ordering::Relaxed);
    }
    pub fn cancel_buffs(_owner: crate::model::scene::session::Session) { BUFFS.store(0, Ordering::Relaxed); }
    pub fn take_buffs() -> u8 { BUFFS.swap(0, Ordering::Relaxed) }
}

mod tech {
    use std::sync::atomic::{AtomicBool, Ordering};

    static CUSTOM: AtomicBool = AtomicBool::new(false);

    pub fn placing() -> bool { false }
    pub fn wizard_active() -> bool { false }
    pub fn set_custom_surface(custom: bool) { CUSTOM.store(custom, Ordering::Relaxed); }
    pub fn custom_surface() -> bool { CUSTOM.load(Ordering::Relaxed) }
    pub fn start(_: crate::model::scene::session::Session, _point: bool, _wizard: bool, _confirm_point: bool) {}
    pub fn running() -> bool { false }
    pub fn starting() -> bool { false }
}

mod edge_juggle {
    pub fn wizard_active() -> bool { false }
    pub fn allowed(_: crate::model::edge_juggle::Drill) -> bool { true }
    pub fn start(_: crate::model::scene::session::Session, _: crate::model::practice_games::Game, _: bool) {}
    pub fn stopped(_: crate::model::scene::session::Session) {}
}

mod notices {
    use std::sync::Mutex;

    pub static DONE: Mutex<Option<String>> = Mutex::new(None);

    pub fn clear(id: u8) {
        assert_eq!(id, 0x33);
        *DONE.lock().unwrap() = None;
    }

    pub fn upsert(_id: u8, _header: &'static str, body: &str, _length: u16, _color: [u8; 4]) {
        *DONE.lock().unwrap() = Some(body.to_owned());
    }
}

use model::{parry::Frame, practice_games::Game};

fn departed_btt_menu_actions_cannot_start_in_the_next_scene() {
    stop();
    let old_room = btt::menu_start();
    start(Game::Btt, old_room);
    assert_eq!(practice::running(), Some(Game::Btt));

    practice::end_practice();
    assert_eq!(practice::active(), None);
    assert_eq!(practice::running(), None);
    start(Game::Btt, old_room);
    assert_eq!(practice::active(), None, "an old menu close cannot restart BTT");

    let next_room = btt::menu_start();
    start(Game::Eggs, practice::How::default());
    btt::depart_during_start();
    start(Game::Btt, practice::How { place_targets: true, ..next_room });
    assert_eq!(practice::running(), None, "a request published after departure is stale");

    let current_menu = btt::menu_start();
    start(Game::Tech, practice::How::default());
    start(Game::Btt, current_menu);
    assert_eq!(practice::running(), Some(Game::Btt), "a different game starting does not change the scene");

    start(Game::Tech, practice::How::default());
    assert_eq!(practice::active(), Some(Game::Tech));
    practice::end_practice();
    assert_eq!(practice::active(), None, "session exit also retires Tech");
    start(Game::Btt, practice::How::default());
    assert_eq!(practice::running(), Some(Game::Btt), "an immediate Start belongs to the current scene");
    stop();
}

fn step(frame: Frame, clock: &mut u32) {
    *clock += 1;
    parry::step(frame, Some(0), *clock, runtime::bridge_state::PracticeCapture::of(model::practice_games::Game::Parry));
}

fn attempts(count: usize, perfect: bool, clock: &mut u32) {
    for _ in 0..count {
        step(Frame {
            stop: true,
            guard_damage: perfect,
            gained: !perfect,
            just_shield: perfect.then_some(true),
            ..Frame::default()
        }, clock);
        step(Frame::default(), clock);
    }
}

fn assert_readout(set: &str, summary: &str) {
    let view = parry::view().expect("Parry must be active");
    assert_eq!(String::from_utf16_lossy(view.set.units()), set);
    assert_eq!(String::from_utf16_lossy(view.set_line.units()), summary);
}

#[test]
fn explicit_start_clears_the_set_and_preserves_lifetime_results() {
    use model::scene::{session::PRACTICE, Scene};
    for scene in [Scene::Training, Scene::Lobby] {
        PRACTICE.sample(PRACTICE.observe(), Some(scene), true, true);
        departed_btt_menu_actions_cannot_start_in_the_next_scene();
        for game in [Game::Eggs, Game::Btt, Game::Tech, Game::Mashout, Game::Parry,
            Game::GuardEdge, Game::Juggler, Game::LedgeTrap] {
            let old = btt::menu_start();
            start(game, old);
            assert_eq!(practice::active(), Some(game));
            let end = PRACTICE.sample(PRACTICE.observe(), None, false, false).unwrap();
            practice::end_practice();
            PRACTICE.finish(end);
            assert_eq!(practice::active(), None);
            start(game, old);
            assert_eq!(practice::active(), None);
            PRACTICE.sample(PRACTICE.observe(), Some(scene), true, true);
            start(game, old);
            assert_eq!(practice::active(), None);
        }
        let end = PRACTICE.sample(PRACTICE.observe(), None, false, false).unwrap();
        practice::end_practice();
        PRACTICE.finish(end);
    }
    PRACTICE.sample(PRACTICE.observe(), Some(Scene::Training), true, true);
    let starts = [
        (Game::Tech, practice::How::default()),
        (Game::Tech, practice::How { tech_point: true, ..Default::default() }),
        (Game::Tech, practice::How { tech_wizard: true, ..Default::default() }),
        (Game::Eggs, practice::How::default()),
        (Game::Btt, practice::How { place_targets: true, ..Default::default() }),
    ];
    let asks = [false, true].map(|replace| starts.map(|(game, how)| {
        if replace {
            start(Game::Eggs, practice::How::default());
            states::request_buffs_for(PRACTICE.current().unwrap(), 2);
        }
        start(game, how);
        let roles = states::take_buffs();
        stop();
        roles
    }));
    let egg_asks = [false, true].map(|global_hide| {
        [(true, false), (true, true), (false, false), (false, true)].map(|(hide, cpu_target)| {
            hitbox::set_visibility(hide, cpu_target, global_hide);
            start(Game::Eggs, practice::How::default());
            let roles = states::take_buffs();
            stop();
            roles
        })
    });
    hitbox::set_visibility(true, false, false);
    tech::set_custom_surface(true);
    start(Game::Tech, practice::How::default());
    let custom_ask = states::take_buffs();
    stop();
    tech::set_custom_surface(false);
    assert_eq!(
        (asks, egg_asks, custom_ask),
        (
            [[states::PLAYER, 0, 0, states::PLAYER, 0]; 2],
            [[states::PLAYER, states::BOTH, states::BOTH, states::BOTH], [states::PLAYER; 4]],
            0,
        ),
        "direct starts use eligible roles, replacements drop old requests, and custom Tech points wait for the fighter frame"
    );

    let mut clock = 0;
    start(Game::Parry, practice::How::default());
    step(Frame::default(), &mut clock);
    assert_readout("0/10", "streak 0, perfect 0/0");

    attempts(3, true, &mut clock);
    assert_readout("3/10", "streak 3, perfect 3/3");
    let earlier_grades = parry::view().unwrap().last;
    assert_eq!(earlier_grades.iter().flatten().count(), 3);

    // L+R+A and state Load both use reset. An open attempt is dropped without counting it.
    step(Frame {
        stop: true,
        guard_damage: true,
        just_shield: Some(false),
        shield_held: true,
        ..Frame::default()
    }, &mut clock);
    parry::reset();
    step(Frame::default(), &mut clock);
    assert_readout("3/10", "streak 3, perfect 3/3");

    assert_eq!(parry::view().unwrap().last, earlier_grades);
    start(Game::Parry, practice::How { resume_parry: true, ..Default::default() });
    step(Frame::default(), &mut clock);
    assert_readout("3/10", "streak 3, perfect 3/3");
    assert_eq!(parry::view().unwrap().last, earlier_grades);

    stop();
    assert!(parry::view().is_none());
    start(Game::Parry, practice::How::default());
    let before_first_sample = parry::view().map(|view| String::from_utf16_lossy(view.set.units()));
    // The first resumed frame can still show the previous run's guard hitstop.
    step(Frame {
        stop: true,
        guard_damage: true,
        just_shield: Some(true),
        ..Frame::default()
    }, &mut clock);
    assert_readout("0/10", "streak 0, perfect 3/3");
    assert_eq!((before_first_sample, parry::view().unwrap().last), (None, [None; 4]));
    step(Frame::default(), &mut clock);

    attempts(9, false, &mut clock);
    assert_readout("9/10", "streak 0, perfect 3/12");
    assert!(notices::DONE.lock().unwrap().is_none());
    attempts(1, false, &mut clock);
    assert_readout("0/10", "streak 0, perfect 3/13");
    let done = notices::DONE.lock().unwrap().clone().expect("set completion");
    assert!(done.starts_with("Done! 10: 0 Perfect"), "{done}");
    assert!(done.ends_with("total 13 · fighter best 3"), "{done}");

    stop();
    start(Game::Parry, practice::How::default());
    step(Frame::default(), &mut clock);
    assert_readout("0/10", "streak 0, perfect 3/13");
    assert!(notices::DONE.lock().unwrap().is_none());
}
