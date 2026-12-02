//! Break the Targets (rc.14, `model::btt`, SPEC V2.5), the runtime half. P1's poll keeps the controller from the game while
//! Placing and feeds the cursor; P1's pass runs the clock and breaks the targets with Eggs-ercise's hit test; while the mode
//! is on the camera is the game's fixed one (`btt_camera`); the layout tick draws the targets, their breaks and the cursor
//! (`look`). The menu worker reaches this module through atomics and mailboxes only. The saved layouts (`layouts/`, one file
//! each; btt-5) are the writer thread's on the game's behalf (`service`): game threads do no file I/O and allocate nothing here,
//! they leave a request in an atomic or a mailbox and take this stage's hot five from a published copy (`hos_lock::Published`,
//! read without waiting). The Saved layouts screen does its own file work on the menu worker and asks for the five again.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU8, Ordering};

use hos_lock::{Mailbox, Mutex, Published};

pub(super) use crate::model::btt::CourseStart;
pub use crate::model::btt::LOOKS;
use crate::model::btt::{self, Ask, Btt, Five, Hot, Pad, Phase, HEADER, HOT};
use crate::model::chords::{field, Sample};
use crate::model::eggs::{self, View};
use crate::model::notify::DEFAULT_COLOR;
use crate::model::practice_games::Game;
use crate::model::settings::Snapshot;
use crate::model::storage::ROOT;
use crate::model::trace_hit::{TraceHit, POST_SIM_HITS};
use crate::model::wizard::Kind;
use crate::runtime::diag_log::diagnostic;
use crate::runtime::features::{btt_camera, notices};
use crate::runtime::game::natives;
use crate::runtime::{published, scene};

/// The mode's state: taken by P1's poll (the game's input thread), P1's pass (the game thread) and the layout tick. No plugin
/// thread takes it; they use the atomics and the mailboxes below.
static BTT: Mutex<Btt> = Mutex::new(Btt::IDLE);
/// Projectiles break targets (every settings publish), a Start since the last pass, and whether it was Place targets. Whether
/// the mode is on is the running game (`practice::is`, rc.15 practice menu), no longer the `btt` row.
static CHOSEN: Published<Option<crate::model::trace_hit::TraceKey>> = Published::new(None);

pub fn choose_trace(key: crate::model::trace_hit::TraceKey) {
    if crate::runtime::ui::facts::fact_practice_enabled() {
        CHOSEN.publish(Some(key));
    }
}

pub fn trace_selected(key: crate::model::trace_hit::TraceKey) -> bool {
    CHOSEN.read().is_some_and(|chosen| chosen.matches(key))
}

pub fn trace_keys_needed() -> bool {
    reading() && CHOSEN.read().is_some()
}

static PROJECTILES: AtomicBool = AtomicBool::new(true);
static STREAK_SETTING: AtomicBool = AtomicBool::new(false);
static START_SAVE: AtomicBool = AtomicBool::new(false);
pub(super) static COURSE: CourseStart = CourseStart::new();
static STREAK_RUN: AtomicBool = AtomicBool::new(false);
/// The projectiles rule of the run: latched by Start (rc.15 practice menu: a running game's settings apply at its next
/// Start), read by the hit path.
static PROJECTILES_RUN: AtomicBool = AtomicBool::new(true);
static START: AtomicBool = AtomicBool::new(false);
static PLACE: AtomicBool = AtomicBool::new(false);
/// The menu is open: the pass keeps the layout's stage and file current for the Saved layouts screen even with the row Off.
static OPEN: AtomicBool = AtomicBool::new(false);
/// The mode's phase (`Phase as u8`, 0 Off), for the poll and the chords before they take the lock.
static PHASE: AtomicU8 = AtomicU8::new(0);
/// Odd generations are active attempts. Both phase publishers hold the mode lock.
static POST_SIM_ATTEMPT: AtomicU32 = AtomicU32::new(0);
/// A layout the Saved layouts screen loaded, for the game thread (the menu worker posts, the pass puts it in place).
pub static CMDS: Mailbox<Hot, 2> = Mailbox::new();
#[cfg(feature = "diag")]
static DIAG: AtomicU32 = AtomicU32::new(0);
/// No stage yet.
const NONE: i32 = i32::MIN;
/// The stage in play (the pass's), for the writer and the Saved layouts screen.
static STAGE: AtomicI32 = AtomicI32::new(NONE);
/// The writer is to list the stage's layouts again (a stage change, or the screen changed a file).
static READ: AtomicBool = AtomicBool::new(false);
/// The game thread's asks, in order; four is more than a player can ask for in one poll of the writer.
static ASKS: Mailbox<Ask, 4> = Mailbox::new();
/// What the writer last listed (stage, its hot five, whether it answers a Save), and the last generation the game thread took.
static RESULT: Published<(i32, Five, bool)> = Published::new((NONE, [None; HOT], false));
static SEEN: AtomicU32 = AtomicU32::new(0);
static HUD: Published<crate::model::storage::FixedPath<96>> = Published::new(crate::model::storage::FixedPath::new());

/// The game-thread's one-line HUD copy; the layout tick never waits on the mode.
pub fn hud() -> crate::model::storage::FixedPath<96> {
    HUD.read()
}

/// The stage in play, `i32::MIN` before the first.
pub fn stage() -> i32 {
    STAGE.load(Ordering::Acquire)
}

/// The Saved layouts screen changed a file: the writer lists the stage again for the game thread.
pub fn reread() {
    READ.store(true, Ordering::Release);
}

/// A stage's name for a layout's default name: the lobby catalog's, or `Stage <id>`.
pub fn stage_label(stage: i32) -> String {
    match crate::editors::setups::stage_name(Some(stage)) {
        "unknown stage" => format!("Stage {stage}"),
        name => name.to_owned(),
    }
}

/// Every settings publish: whether projectiles break targets.
pub fn publish(snapshot: &Snapshot) {
    STREAK_SETTING.store(eggs::choice(snapshot, "btt_hit_streak") == 1, Ordering::Release);
    START_SAVE.store(eggs::choice(snapshot, "btt_start_save") == 1, Ordering::Release);
    PROJECTILES.store(snapshot.get("btt_projectiles").is_none_or(|r| r.get(1) == Some(&1)), Ordering::Release);
}

/// Break the Targets is the running game.
fn on() -> bool {
    super::practice::is(Game::Btt)
}

pub fn projectiles() -> bool {
    PROJECTILES_RUN.load(Ordering::Acquire)
}

/// The ATTACK hook tracks otherwise undiscoverable projectiles for ordinary courses as well.
pub(super) fn projectile_receipts_needed() -> bool {
    on() && projectiles()
}

/// The menu opened (the menu worker; atomics only).
pub fn menu_opened() {
    OPEN.store(true, Ordering::Release);
}

/// The menu closed (the menu worker; atomics only). A close alone starts nothing (rc.15 practice menu, Q1).
pub fn menu_closed() {
    OPEN.store(false, Ordering::Release);
}

/// Start (the menu worker, `practice::start`; atomics only): `place`, it was Place targets. With no targets placed the
/// placing view opens, else Ready with every target back.
pub fn start(place: bool) {
    STREAK_RUN.store(STREAK_SETTING.load(Ordering::Acquire), Ordering::Release);
    PROJECTILES_RUN.store(PROJECTILES.load(Ordering::Acquire), Ordering::Release);
    PLACE.store(place, Ordering::Release);
    START.store(true, Ordering::Release);
}

/// A Start is on its way to the next pass.
pub fn starting() -> bool {
    START.load(Ordering::Acquire)
}

/// Snapshot on the game thread. A concurrent layout/menu write can defer one frame.
pub(crate) fn lockon_targets() -> Option<[Option<crate::model::lockon::Target>; btt::MAX]> {
    let spots = BTT.try_lock()?.lockon_spots();
    Some(spots.map(|spot| spot.map(|at| crate::model::lockon::Target { key: lockon_key(at), at })))
}

fn lockon_key([x, y]: [f32; 2]) -> u64 {
    (u64::from(x.to_bits()) << 32) | u64::from(y.to_bits())
}

/// Placing: the save-state chords are the layout's and P1's controller is the cursor's (the chords' poll asks).
pub fn placing() -> bool {
    PHASE.load(Ordering::Acquire) == Phase::Placing as u8
}

/// Publish the phase and placing bit while the BTT lock is held.
fn set_phase(phase: Phase) {
    let attempt = POST_SIM_ATTEMPT.load(Ordering::Relaxed);
    if (attempt & 1 != 0) != (phase == Phase::Running) {
        POST_SIM_ATTEMPT.store(attempt.wrapping_add(1), Ordering::Release);
    }
    PHASE.store(phase as u8, Ordering::Release);
    published::WIZARDS.set_up(Kind::BttPlacing, phase == Phase::Placing);
}

/// Eligible to hand a completed geometry sample to the current attempt.
pub(super) fn post_sim_attempt() -> Option<u32> {
    let attempt = POST_SIM_ATTEMPT.load(Ordering::Acquire);
    (attempt & 1 != 0 && on() && projectiles() && !starting()
        && !super::states::buff_hold() && !published::input_owners().covers_strip())
        .then_some(attempt)
}

/// A practice game is running (Placing, Ready, Running or Done): Hide CPU's rule reads it beside `eggs_running()` (V2.6).
pub fn running() -> bool {
    PHASE.load(Ordering::Acquire) != Phase::Off as u8
}

/// The mode needs P1's pills: it is the running game, its phase is not Off, or a Start is waiting.
pub fn reading() -> bool {
    on() || START.load(Ordering::Acquire) || running()
}

/// Nothing to do: it is not the running game, the mode is not running and no menu is open.
pub fn idle() -> bool {
    !reading() && !OPEN.load(Ordering::Acquire)
}

/// One P1 poll (`chords::on_poll`, the game's input thread, before the game maps the controller): while Placing the cursor
/// takes the stick and the buttons; in Ready the first input starts the clock. `keys` is the Save and Load chords' passing,
/// asked of the detector only while Placing. True while the game must not see the controller.
///
/// # Safety
/// `controller` is the live `Controller` the poll passed.
pub unsafe fn poll(controller: usize, sample: Sample, keys: Option<(bool, bool)>) -> bool {
    if !running() {
        return false;
    }
    let stick = [0, 1].map(|i| ((controller + field::STICKS[i]) as *const f32).read_volatile());
    let (save, load) = keys.unwrap_or_default();
    let capture = crate::runtime::bridge_state::PracticeCapture::of(Game::Btt);
    let mut mode = BTT.lock();
    // A course restore or the buffs of a run's start hold Ready: the first input cannot start the clock yet.
    let hide = if mode.phase() == Phase::Ready && (COURSE.state() & CourseStart::MASK != 0 || super::states::buff_hold()) { false }
        else { mode.feed(Pad { stick, held: sample.held, pressed: sample.pressed, save, load }) };
    set_phase(mode.phase());
    // Input-owned changes (cursor, count, phase) are published here: no fighter pass runs while the game is held.
    if !START.load(Ordering::Acquire) {
        capture.submit(|| mode.practice_fields());
    }
    dispatch(&mut mode, true);
    hide
}

/// Post in input order, under the game-owned mode lock; no worker takes it. A run's start (`init`: a Start, Plus from Placing,
/// a loaded layout; not a purple break or Done) enters Ready by its course restore when that is on, else asks for the buffs.
fn dispatch(mode: &mut Btt, init: bool) {
    if let Some(ask) = mode.take_ask().filter(|ask| !ASKS.post(*ask)) {
        diagnostic(format_args!("[Btt] layout ask dropped {ask:?}: the writer is behind"));
    }
    let reload = mode.take_reload() && on();
    if reload && START_SAVE.load(Ordering::Acquire) {
        let ticket = COURSE.queue();
        if !ASKS.post(Ask::Race(ticket)) {
            COURSE.finish(ticket);
            notices::post(HEADER, "Could not start the save-state load", 120, DEFAULT_COLOR);
        }
    } else if reload && init {
        super::states::request_buffs(super::hitbox::target_buff_roles(Game::Btt));
    }
}

/// The layout tick supplies the camera and reads the input-driven editor in one pass.
pub fn editor_pictures(active: bool, view: impl FnOnce() -> Option<View>) -> Option<[crate::model::eggs::Look; LOOKS]> {
    if !active || !running() {
        return None;
    }
    let seen = view();
    let mut mode = BTT.lock();
    mode.see(seen);
    mode.editor_pictures()
}

/// Read active targets and break animations after the stock simulation step.
pub fn overlay_pictures() -> [crate::model::eggs::Look; LOOKS] {
    if !running() {
        return [None; LOOKS];
    }
    BTT.try_lock().map_or([None; LOOKS], |mut mode| mode.sample_simulation_pictures())
}

/// The reset hub ran (an L+R+A reset or a new Training scene; the game thread): a run starts over. A changed stage
/// does not come through here: the pass sees the new stage id and calls the mode's `enter`.
pub fn reset() {
    let mut mode = BTT.lock();
    mode.reset();
    set_phase(mode.phase());
    super::hitbox::expire_trace_receipts();
}

/// P1's pass (`at`: the fighter's accessor, `top` its top joint; entry 0, Ice Climbers' Nana too; the game thread), after the fighter
/// pass's reads: the stage, the layout file, the menu close, the run, the notice and the camera. `hit(spot)` says whether a live hit
/// of P1's breaks a target there (the caller's pills and rule); the number of breaks is returned (the hitlag).
///
/// # Safety
/// `at` is a live fighter's accessor.
unsafe fn pass(at: usize, top: [f32; 3], hits: &[eggs::Hit], rule: u8, aerial: bool, mut hit: impl FnMut(usize, [f32; 2], Contact, &[TraceHit]) -> Option<u32>) -> u8 {
    let facts = scene::facts();
    if facts.busy {
        btt_camera::request(btt::BTT_PLACEMENT_OWNER, false);
        return 0;
    }
    let owners = published::input_owners();
    let live = crate::model::scene::scene(facts).is_some();
    // The mode's camera and the stage's range (the normal placing box) where `btt::own_camera` says; elsewhere the game's own
    // camera and the fallback box.
    let native = live && btt::own_camera(facts);
    let range = native.then(|| natives::camera_limit_range()).flatten();
    let stage = if live { natives::stage_id() } else { -1 };
    let on = on();
    let capture = crate::runtime::bridge_state::PracticeCapture::of(Game::Btt);
    let (mut broken, mut mode) = (0, BTT.lock());
    let start = START.swap(false, Ordering::AcqRel);
    let place = start && PLACE.swap(false, Ordering::AcqRel);
    mode.sense(range, top[1]);
    if start {
        mode.streak.restart(STREAK_RUN.load(Ordering::Acquire));
    }
    if !live {
        if mode.phase() != Phase::Off { super::hitbox::expire_trace_receipts(); }
        if mode.streak.enabled() {
            mode.streak.restart(false);
        }
        mode.close_menu(false, false);
    } else {
        let was_placing = mode.phase() == Phase::Placing;
        if stage >= 0 && mode.enter(stage) {
            super::hitbox::expire_trace_receipts();
            COURSE.cancel();
            if was_placing { btt_camera::interrupt_placement(); }
            STAGE.store(stage, Ordering::Release);
            READ.store(true, Ordering::Release);
        }
        if let Some((_, five, saved)) = RESULT.read_if_newer(&SEEN).filter(|r| r.0 == stage) {
            mode.adopt(five, saved);
        }
        if start || !on && mode.phase() != Phase::Off {
            mode.close_menu(on, place);
        }
        // A layout loaded on the Saved layouts screen replaces the course; a run on the old one goes back to Ready with
        // every new target up, so no broken mark of the old course carries over. Placing and Off stay. (`close_menu`, not
        // `Btt::reset`: tests/lock_order.rs resolves calls by name, and a `reset` here reads as `lua_vm::reset`.)
        CMDS.drain(|hot| {
            mode.apply(hot);
            if matches!(mode.phase(), Phase::Ready | Phase::Running | Phase::Done) {
                mode.close_menu(true, false);
            }
        });
        mode.check_placements(|point| {
            use crate::model::stage_geometry::{classify, Place};
            native && super::tech_surfaces::blast_bounds().zip(super::stage_geometry::RayProbe::new(at))
                .is_some_and(|(blast, mut ray)| classify(&mut ray, blast, point) == Ok(Place::Solid))
        });
        dispatch(&mut mode, true);
        if on && !super::states::buff_hold() {
            let tick = mode.keeper(at) && !owners.covers_strip();
            let owner = if mode.phase() == Phase::Running && !owners.covers_strip() {
                super::btt_projectiles::sample(&mut mode.streak, at, hits.iter().any(|h| h.3 > 0.0), true)
            } else {
                None
            };
            let mut post_sim = [TraceHit::EMPTY; POST_SIM_HITS];
            let (projectile_n, _projectile_complete) = if mode.phase() == Phase::Running {
                post_sim_attempt()
                    .and_then(|attempt| super::hitbox::take_btt_projectiles(at, attempt, &mut post_sim))
                    .unwrap_or((0, !projectiles() || !super::btt_projectiles::ready()))
            } else {
                (0, false)
            };
            let post_sim = &post_sim[..projectile_n];
            if let Some((_, body)) = owner {
                for hit in post_sim {
                    mode.streak.projectile(body, hit.object, || true);
                }
            }
            let mut contacts = [Contact::Ordinary; btt::MAX];
            if let Some(key) = CHOSEN.read().filter(|_| mode.phase() == Phase::Running) {
                for (i, contact) in contacts.iter_mut().enumerate().take(mode.layout().len()) {
                    if mode.precision_target(i) { *contact = Contact::Rejected; }
                }
                let mut observe = |candidate: TraceHit| {
                    for (_i, (&spot, contact)) in mode.layout().iter().zip(&mut contacts).enumerate() {
                        if matches!(contact, Contact::Ordinary) { continue; }
                        if let Some(depth) = btt::trace_contact(std::slice::from_ref(&key), &candidate, rule, aerial, spot) {
                            if !matches!(contact, Contact::Selected(_, previous) if *previous >= depth) {
                                *contact = Contact::Selected(candidate.object, depth);
                            }
                            #[cfg(feature = "diag")]
                            diagnostic(format_args!("[BttTrace] contact accepted target={_i} key={:?} depth={depth}", candidate.key));
                        } else {
                            #[cfg(feature = "diag")]
                            if let Some(depth) = eggs::depth(&candidate.pill, spot) {
                                diagnostic(format_args!("[BttTrace] contact rejected target={_i} key={:?} depth={depth}", candidate.key));
                            }
                        }
                    }
                };
                super::hitbox::visit_btt_body_hits(at, &mut observe);
                post_sim.iter().copied().for_each(observe);
            }
            let mut sources = [None; btt::MAX];
            broken = mode.pass_indexed(tick, |slot, spot| {
                let source = hit(slot, spot, contacts[slot], post_sim);
                if owner.is_some() {
                    sources[slot] = source;
                }
                source.is_some()
            });
            if let Some((owner, body)) = owner {
                for source in sources.into_iter().flatten() {
                    mode.streak.hit(owner, source);
                }
                mode.streak.end(body);
            }
        }
    }
    let phase = mode.phase();
    set_phase(phase);
    if on {
        capture.submit(|| mode.practice_fields());
    }
    if let Some(text) = mode.notice() {
        HUD.publish(text);
        // For the Eden rows: a line per change, and while Running (its clock changes every frame) every tenth, or on a break.
        #[cfg(feature = "diag")]
        if phase != Phase::Running || broken > 0 || DIAG.fetch_add(1, Ordering::Relaxed) % 10 == 0 {
            let (n, cursor) = (mode.layout().len(), mode.cursor());
            diagnostic(format_args!("[Btt] phase={phase:?} n={n} cursor={cursor:?} p1={top:?} text=\"{}\"", text.as_str()));
        }
    }
    dispatch(&mut mode, false);
    drop(mode);
    // Placement alone owns Fixed; Start, Off and UI/scene ownership restore the saved native mode.
    btt_camera::request(btt::BTT_PLACEMENT_OWNER, btt::wants_camera(phase, owners.covers_strip(), facts));
    broken
}

pub fn bind_course_save(root: &Path, id: &str) {
    if let Ok(layout) = btt::library(root).load(id) {
        if let Some(save) = layout.start_save {
            crate::engine::rr_host::bind_named(root, &save);
        }
    }
}

/// The writer thread, every poll: the game thread's asks (a Save makes a new file, a Load uses one, a Delete removes one), then,
/// when anything changed or was asked for, this stage's hot five for the game thread.
pub fn service() {
    let (root, mut asked, mut saved) = (Path::new(ROOT), false, false);
    ASKS.drain(|ask| {
        asked = true;
        let done = match ask {
            Ask::Save(stage, n, at, purple) => btt::save_new(root, stage, &stage_label(stage), &at[..usize::from(n)], purple,
                START_SAVE.load(Ordering::Acquire).then(|| crate::engine::rr_host::bound_id(root)).flatten()).map(|_| saved = true),
            Ask::Use(id) => btt::use_file(root, id.as_str(), None).map(|()| bind_course_save(root, id.as_str())),
            Ask::Delete(id) => btt::library(root).delete(id.as_str()),
            Ask::Race(ticket) => { COURSE.advance(ticket); Ok(()) }
        };
        if let Err(why) = done {
            diagnostic(format_args!("[Btt] layout {ask:?} failed: {why}"));
            notices::post(HEADER, "Could not save the target layouts", 120, DEFAULT_COLOR);
        }
    });
    let stage = stage();
    if (READ.swap(false, Ordering::AcqRel) || asked) && stage != NONE {
        let (all, skipped) = btt::all(root);
        let (rows, hot) = btt::listed(&all, stage);
        RESULT.publish((stage, btt::five(&rows, hot), saved));
        // For the Eden rows: the stage's list after each change, its first (newest) file named.
        #[cfg(feature = "diag")]
        {
            let first = rows.first().map_or("", |r| r.1.name.as_str());
            diagnostic(format_args!("[Btt] layouts stage={stage} files={} hot={hot} skipped={skipped} saved={saved} first=\"{first}\"", rows.len()));
        }
        #[cfg(not(feature = "diag"))]
        let _ = skipped;
    }
}

#[derive(Clone, Copy)]
enum Contact {
    Ordinary,
    Rejected,
    Selected(u32, f32),
}

fn post_sim_projectile_hit(
    hits: &[TraceHit], spot: [f32; 2], rule: u8, aerial: bool, deepest: bool,
    mut best: Option<(u32, f32)>,
) -> Option<(u32, f32)> {
    for hit in hits {
        if !eggs::counts(rule, aerial, hit.pill.3) { continue; }
        if let Some(depth) = eggs::depth(&hit.pill, spot) {
            if !deepest { return Some((hit.object, depth)); }
            if best.is_none_or(|(_, previous)| depth > previous) {
                best = Some((hit.object, depth));
            }
        }
    }
    best
}

static USABLE: AtomicBool = AtomicBool::new(false);
pub fn set_usable(on: bool) { USABLE.store(on, Ordering::Release); }

/// # Safety
/// Called on the game thread with a live fighter or null.
/// Break the Targets' pass (`runtime::features::btt`): Player 1's entry-0 fighters read the same pills Eggs-ercise does, while the mode
/// needs them. Idle (the mode Off, no menu open) it does nothing; with a menu open and the row Off it only keeps the stage's layouts current.
pub unsafe fn frame(fighter: usize) -> Option<()> {
    if !USABLE.load(Ordering::Acquire) { return None; }
    (fighter != 0).then_some(())?;
    let entry = ((fighter + crate::model::lra_reset::FIGHTER_ENTRY_ID_FIELD) as *const i32).read();
    (entry == 0 && !idle()).then_some(())?;
    let at = Some(natives::fighter_accessor(fighter)).filter(|at| *at != 0)?;
    let (top, hits, n, aerial, _) = reading().then(|| super::hitbox::p1_read(at)).unwrap_or_default();
    let rule = super::hitbox::egg_rule();
    let mut melee = false;
    let grader = super::input_display::grader_live();
    let fighter_id = (*(at as *const smash::app::BattleObjectModuleAccessor)).battle_object_id;
    let broke = pass(at, top, &hits[..n], rule, aerial, |slot, spot, contact, post_sim| {
        match contact {
            Contact::Selected(source, depth) => {
                melee |= source == fighter_id;
                super::input_display::target_grade(depth);
                return Some(source);
            }
            Contact::Rejected => return None,
            Contact::Ordinary => {}
        }
        if let Some(depth) = eggs::deepest(rule, aerial, &hits[..n], spot) {
            melee = true;
            super::input_display::target_grade(depth);
            Some(fighter_id)
        } else {
            let helper = super::lockon::hit(at, slot + 1, lockon_key(spot), rule, aerial, projectiles());
            let mut source = helper;
            let depth = eggs::other_break(grader, helper.is_some(), |deepest| {
                let stock = super::btt_projectiles::hit(
                    at,
                    spot,
                    rule,
                    aerial,
                    projectiles(),
                    if deepest { crate::model::btt::Search::Deepest } else { crate::model::btt::Search::First }, true,
                );
                let (projectile, depth) = if deepest || stock.is_none() {
                    post_sim_projectile_hit(post_sim, spot, rule, aerial, deepest, stock)
                } else {
                    stock
                }?;
                source = helper.or(Some(projectile));
                Some(depth)
            })?;
            if let Some(depth) = depth {
                super::input_display::target_grade(depth);
            }
            source
        }
    });
    // V2.1: the fighter whose attack broke a target freezes, as on a hit.
    let frames = (broke > 0 && melee).then(scene::facts).and_then(eggs::hitlag)?;
    let _ = natives::set_hit_stop_frame(at, frames, false);
    Some(())
}
