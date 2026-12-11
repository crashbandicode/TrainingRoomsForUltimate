//! The hitbox visualizer, the runtime half (SPEC-core-06; the rules are `model::hitbox`).
//!
//! With items of the `hitbox_vis` checklist ticked (rc.14, `model::legend`), the ticked kinds of a fighter's boxes in Training (every
//! active hitbox by strength, every hurtbox by status, every grab box; launch-angle marks on request) are drawn with the plugin's own translucent panes (decision HB-OWN-ORBS, option 1, operator 2026-11-05: "go with
//! discs for all"), a capsule as one pill (decision HB-PILLS, 2026-11-14), placed on its bone and projected with the game's
//! camera every layout tick. An article's hitboxes
//! are own orbs too (rc.13, `draw_articles`): the game's effect sphere on a projectile lived its whole flight but never
//! showed. The overlay leaves native animation-command effects to the game.
//!
//! The spheres are kept, not respawned (lead ruling 2026-11-02 on Q3): each fighter's pass works out the spheres it wants and
//! `model::hitbox::HandleSet` holds them through `OrbSink` (never refused, ended at a status change), keeps the unchanged ones
//! and drops the ones that changed or went away. The pass publishes the held spheres' world positions; `draw_orbs` draws them.
//!
//! The animation hooks change the tracked membership and hand grabs and rebounds to phase 8, which applies them before or after sampling. The CPU frame wrapper queues the fighter identities
//! and runs practice gameplay. The phase-8 `process_end` hook samples world geometry after the stock model updates.
//! All entry points are behind the install gates and the phase-8 sampling uses bounded lock acquisitions.
//!
//! The hurt spheres (decision HB1) come from the `HitModule` reader (`GameHurt`, over the three relied `hurtbox_*` guard
//! rows in `sites_hitbox`), planned into the same wants as the hit spheres. The game's shared effect pool refused part of a
//! large fighter's spheres every pass (two Ridleys: 22 of 55, Eden run tr-p23-hitbox-ab4); own orbs are never refused.
//! The visualizer's Off and stop paths read no HitModule. A live Perfect recovery plan may sample the current P1's
//! hurtbox height at its original phase through the same guarded reader.
//! The diag build additionally runs the reader once per
//! fighter per frame as the hurt census (`[Hitbox] hurt census`: the parts, the first pass and the read cost).
//! No allocation: the spheres and the handle sets are fixed storage, the Lua stack and attack data are read in place, and
//! every entry point counts under a `HookScope`. Fighter initialization can run on a stock worker.
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering};

use hos_lock::Mutex;

use crate::model::cpu::hash::{hash40, lua_bind_hash};
use crate::model::cpu::role::LOBBY_CPU_ENTRY;
use crate::model::crosshair::Marks;
use crate::model::eggs::{self, Recovery, Run, TargetEvent, HEADER, NOTICE_ID};
use crate::model::egg_zone::{Side, Zone};
use crate::runtime::features::{btt, egg_progress, hitbox_choice, target_precision};
use crate::model::notify::DEFAULT_COLOR;
use crate::model::guard::GuardOutcome;
use crate::model::hit_streak::ArticleMotion;
use crate::model::hitbox::{self, layout, AttackReader, Cell, Counts, FighterGenerations, FighterLife, FrameFacts, Indices, SetTable, Sphere, StatusIds};
use crate::model::panes::EggLook;
use crate::model::hitbox_orbs::{self as orbs, Board, Orb, OrbSink};
use crate::model::handoff::{Handoff, Put, Record};
use crate::model::install_line::SiteReport;
use crate::model::legend;
use crate::model::practice_games::{self, Game};
use crate::model::scene::Scene;
use crate::model::settings::Snapshot;
use crate::model::sites_hitbox;
use crate::runtime::alloc::{HookId, HookScope};
use crate::runtime::game::{self, natives};
use crate::runtime::{scene, state_natives};

/// Boot: the feature's closure (its rows, the Training predicate and the rows of the natives it shares) passed its guards and its
/// hooks are installed. The two frame entry points do nothing before.
static INSTALLED: AtomicBool = AtomicBool::new(false);
/// `hitbox_vis` draws something (`legend::draws`).
static SETTING: AtomicBool = AtomicBool::new(false);
/// The ticked items of `hitbox_vis` (`legend::shown`): which kinds of orb show, the frame data colours and the angles.
static SHOWN: AtomicU8 = AtomicU8::new(0);

/// Item `bit` of the checklist is ticked.
fn shown(bit: u8) -> bool {
    SHOWN.load(Ordering::Acquire) & bit != 0
}
/// The game's status ids were resolved through its constant table.
static READY: AtomicBool = AtomicBool::new(false);
static IDS: [AtomicI32; hitbox::STATUS_NAMES.len()] = [const { AtomicI32::new(0) }; hitbox::STATUS_NAMES.len()];
/// The work id of a fighter's entry (`hitbox::ENTRY_ID_NAME`), for the lobby gate; resolved with the status ids.
static ENTRY_WORK: AtomicI32 = AtomicI32::new(0);
static ENTRY_WORK_READY: AtomicBool = AtomicBool::new(false);
/// Calls of `ensure_ready` since boot: the table is asked again every 30th call until it answers.
static TRIES: AtomicU32 = AtomicU32::new(0);

/// Boot: the feature installed (or not).
pub fn set_installed(on: bool) {
    INSTALLED.store(on, Ordering::Release);
}

/// Every settings publish.
pub fn publish(snapshot: &Snapshot) {
    let shown = hitbox::shown(snapshot);
    SHOWN.store(shown, Ordering::Release);
    let draws = legend::draws(shown);
    if SETTING.swap(draws, Ordering::AcqRel) && !draws {
        CLEAR_ARTICLES.store(true, Ordering::Release);
    }
    let mut row_bytes = [0; 8];
    row_bytes[..5].copy_from_slice(&eggs::choices(snapshot));
    row_bytes[4] = eggs::checklist(snapshot, eggs::ROW_AREA);
    row_bytes[5] = eggs::choice(snapshot, "eggsercise_hit_streak");
    row_bytes[6] = eggs::checklist(snapshot, eggs::ROW_PATHS);
    row_bytes[7] = eggs::choice(snapshot, eggs::ROW_EXPIRY);
    let rows = u64::from_le_bytes(row_bytes);
    EGG_ROWS.store(rows, Ordering::Release);
    let hide = eggs::choice(snapshot, eggs::ROW_PRACTICE_CPU) == 0;
    PRACTICE_HIDE.store(hide, Ordering::Release);
    btt::publish(snapshot);
    super::tech::publish(snapshot);
    super::edge_juggle::publish(snapshot);
    super::parry::publish(snapshot);
}

// ---- Eggs-ercise (rc.14, `model::eggs`) -------------------------------------------------------------------------------
//
// The rows reach the game thread as atomics (a publish runs on a plugin thread); the run is game-thread state, read by the
// layout tick for the egg's orb like `BOARD`.

/// The rows (`eggs::choices`, little-endian), as every settings publish leaves them.
static EGG_ROWS: AtomicU64 = AtomicU64::new(0);
/// The rows of the run: latched by every practice game's Start (`practice_started`; rc.15 practice menu: a running
/// game's settings apply at its next Start). The Eggs-ercise run and the Breaks on rule of both target games read these.
static EGG_LIVE: AtomicU64 = AtomicU64::new(0);
/// CPU during a game: Hide (the first option).
static PRACTICE_HIDE: AtomicBool = AtomicBool::new(true);
/// CPU during a game for the running game, latched by its Start.
static PRACTICE_HIDE_RUN: AtomicBool = AtomicBool::new(true);
/// Start (rc.15 practice menu; D9 (c) is reversed: a close no longer restarts it): the next pass starts a run.
static EGG_START: AtomicBool = AtomicBool::new(false);
// Save-state placement cannot complete an off-stage recovery.
static EGG_STATE_LOAD: AtomicBool = AtomicBool::new(false);

pub(crate) fn egg_state_loaded() {
    EGG_STATE_LOAD.store(true, Ordering::Release);
}
struct EggState {
    run: eggs::Run,
    progress: egg_progress::Slot,
    streak: crate::model::hit_streak::Streak,
    cpu_streak_dirty: bool,
}
static RUN: Mutex<EggState> = Mutex::new(EggState {
    run: eggs::Run::IDLE,
    progress: None,
    streak: crate::model::hit_streak::Streak::EMPTY,
    cpu_streak_dirty: false,
});
/// The menu reads the round state without taking `RUN`.
static EGG_ARMED: AtomicBool = AtomicBool::new(false);
static EGG_FINISHED: AtomicBool = AtomicBool::new(false);
static EGG_GENERATION: AtomicU32 = AtomicU32::new(0);
// Even tickets name successive egg targets; the BTT running tickets are odd.
static EGG_POST_TARGET: AtomicU32 = AtomicU32::new(0);
// An unobserved CPU hit invalidates a wrong verdict for its simulation pass.
// A later confirmed selected contact can still win, just as for disc geometry.
static MISSED_CPU_SAMPLE: AtomicU64 = AtomicU64::new(u64::MAX);

fn lockon_key(serial: u32) -> u64 {
    (u64::from(EGG_GENERATION.load(Ordering::Relaxed)) << 32) | u64::from(serial)
}

pub(crate) fn lockon_egg() -> Option<Option<crate::model::lockon::Target>> {
    let state = RUN.try_lock()?;
    let run = &state.run;
    let key = lockon_key(run.target_id());
    let egg = run.egg_at().filter(|_| Run::running(run) && !run.cpu_target());
    Some(egg.map(|at| crate::model::lockon::Target { key, at }))
}

fn filtered_cpu_contacts() -> bool {
    hitbox_choice::egg_rules_needed() || !hitbox_choice::eggs_projectiles()
}

/// Called only for the published receiver in ordinary Training. The event owns its collision entry
/// and stack until return. Qualify the source now: scalar polling later cannot separate two hits.
pub(super) unsafe fn helper_transaction(origin: scene::Session, (revision, target): (u64, u64), module: usize, entry: usize, sp: usize) -> Option<()> {
    if !INSTALLED.load(Ordering::Acquire) || EGG_START.load(Ordering::Acquire) || RESET_PENDING.load(Ordering::Acquire)
        || hitbox_choice::egg_rules_needed() || egg_input_held() || super::states::is_loading() { return None; }
    let record = trace_fields::child(module, sites_hitbox::damage_record::RECORDS)?;
    let (before, increment) = (trace_fields::read(record, 4)?, trace_fields::read(sp, 0xc)?);
    let damage = crate::model::hit_streak::PositiveDamage::checked(before, increment)?;
    let mut guard = super::lockon::EGG_OBSERVATION.capture(revision, &RUN)?;
    let EggState { run, streak, .. } = &mut *guard;
    (Run::running(run) && !run.cpu_target() && run.egg_at().is_some() && lockon_key(run.target_id()) == target).then_some(())?;
    let source: u32 = trace_fields::read(entry, 0x24)?;
    let p1 = natives::module_accessor(0)?;
    let (owner, from) = if source >> 28 == 0 { let from = egg_player_body(source, p1)?; (from, from) } else {
        (hitbox_choice::eggs_projectiles() && matches!(source >> 28, 1 | 4) && state_natives::object_is_active(source)).then_some(())?;
        let from = optional_actor_accessor(source)?;
        (trace_source(from)?.object == source).then_some(())?;
        (egg_player_body(trace_combat_owner(from)?, p1)?, from)
    };
    let actor = CollisionFighter::capture(origin, owner)?;
    let motion = super::btt_projectiles::practice_motion(actor)?;
    let power = if run.rule() >= eggs::STRONG {
        let slot = i32::from(trace_fields::read::<u8>(entry, 0x32)?);
        (slot < hitbox::SLOTS).then_some(())?;
        let data = natives::attack_data(from, slot);
        crate::model::btt::pointer_ok(data).then_some(())?;
        trace_fields::read(data, layout::POWER)?
    } else { 0.0 };
    (eggs::counts(run.rule(), motion.status == eggs::ATTACK_AIR, power) && actor.collision_live()).then_some(())?;
    let partner = natives::fighter_kind(owner)? == *smash::lib::lua_const::FIGHTER_KIND_NANA;
    (super::lockon::EGG_OBSERVATION.revision() == revision).then_some(())?;
    streak.observe_helper((partner, actor.life.bits(), RESTORE_EPOCH.load(Ordering::Acquire)), motion,
        target, source, damage, &FIGHTER_GENERATIONS);
    Some(())
}

pub(super) fn egg_target_ticket() -> u32 { EGG_POST_TARGET.load(Ordering::Acquire) }

fn egg_keys_needed() -> bool {
    super::practice::is(Game::Eggs) && hitbox_choice::egg_rules_needed() && !eggs_finished()
}

fn egg_input_held() -> bool {
    crate::runtime::published::input_owners().covers_strip()
        || super::egg_zone::wizard_active() || super::states::buff_hold()
}

fn egg_post_sim_attempt() -> Option<u32> {
    (egg_keys_needed() && hitbox_choice::eggs_projectiles() && !EGG_START.load(Ordering::Acquire)
        && !egg_input_held())
        // A BTT running attempt has its low bit set. Both games share the same post-sim buffer.
        .then(|| EGG_POST_TARGET.load(Ordering::Acquire))
}

pub(crate) fn egg_precision_feedback() -> Option<target_precision::EggFeedback> {
    if !super::practice::is(Game::Eggs) || !hitbox_choice::egg_rules_needed()
        || !crate::runtime::ui::facts::fact_practice_enabled() || EGG_START.load(Ordering::Acquire) { return None; }
    let state = RUN.try_lock()?;
    let run = &state.run;
    let at = run.egg_at().filter(|_| Run::running(run) && !run.recovering());
    hitbox_choice::with_egg_run(|rules| target_precision::PRECISION.get()?.try_lock()?.feedback(
        EGG_GENERATION.load(Ordering::Acquire), run.target_id(), at, rules?))
}

fn seed() -> u32 {
    // SAFETY: `GetSystemTick` has no preconditions.
    unsafe { skyline::nn::os::GetSystemTick() as u32 }
}

/// Explicit Start on the menu worker: load settings and reserve the capture. FILES may wait for IniWriter.
pub(crate) fn prepare_eggs() {
    let settings = hitbox_choice::latch_eggs();
    let ready = crate::runtime::ui::worker::menu_session().and_then(|owner| settings?.read(owner));
    egg_progress::stage_capture(ready);
    let cpu = EGG_ROWS.load(Ordering::Acquire).to_le_bytes()[3] == eggs::CPU;
    if hitbox_choice::egg_rules_needed() || cpu && !hitbox_choice::eggs_projectiles() {
        target_precision::prepare();
    }
}

pub fn eggs_start() {
    EGG_START.store(true, Ordering::Release);
}

static PROGRESS_STOP: AtomicU64 = AtomicU64::new(0);
static RESET_PENDING: AtomicBool = AtomicBool::new(false);

pub(super) fn stop_progress(origin: scene::Session) {
    PROGRESS_STOP.store(origin.serial(), Ordering::Release);
    service_progress_control();
}

fn apply_progress_stop(s: &mut EggState) {
    let stamp = PROGRESS_STOP.load(Ordering::Acquire);
    if stamp != 0 {
        s.streak.restart(false);
        if let Some(p) = s.progress.as_mut() { p.stopped(scene::PRACTICE.current().filter(|s| s.serial() == stamp)); }
        egg_progress::park_capture(&mut s.progress);
        let _ = PROGRESS_STOP.compare_exchange(stamp, 0, Ordering::AcqRel, Ordering::Acquire);
    }
}

/// Game input poll: also runs while fighters are paused or after a practice exit.
pub(crate) fn service_progress_control() {
    if PROGRESS_STOP.load(Ordering::Acquire) != 0 {
        if let Some(mut s) = RUN.try_lock() { apply_progress_stop(&mut s); }
    }
}

/// Any practice game's Start (the menu worker, after the close's publish; atomics only): CPU during a game and the
/// Eggs-ercise rows are the ones the menu showed at the Start. Break the Targets reads Breaks on from these rows too.
pub fn practice_started() {
    PRACTICE_HIDE_RUN.store(PRACTICE_HIDE.load(Ordering::Acquire), Ordering::Release);
    EGG_LIVE.store(EGG_ROWS.load(Ordering::Acquire), Ordering::Release);
}

/// The fighters participating in an Eggs-ercise or Break the Targets run, using its latched settings.
pub(super) fn target_buff_roles(game: Game) -> u8 {
    let hide = PRACTICE_HIDE_RUN.load(Ordering::Acquire);
    let cpu_target = egg_cpu_target();
    let globally_hidden = crate::runtime::published::live().is_some_and(|live| live.cpu.hide_cpu);
    if globally_hidden || eggs::hides_cpu(hide, game == Game::Eggs, cpu_target, game == Game::Btt) {
        super::states::PLAYER
    } else {
        super::states::BOTH
    }
}

pub(super) fn egg_cpu_target() -> bool {
    EGG_LIVE.load(Ordering::Acquire).to_le_bytes()[3] == eggs::CPU
}

/// An Eggs-ercise run is armed, or a Start is on its way to the next pass (the menu worker; atomics only).
pub fn eggs_running() -> bool {
    EGG_ARMED.load(Ordering::Acquire) || EGG_START.load(Ordering::Acquire)
}

pub fn eggs_finished() -> bool {
    EGG_FINISHED.load(Ordering::Acquire) && !EGG_START.load(Ordering::Acquire)
}

/// The reset hub ran (an L+R+A reset, or a new Training scene's first CPU init): an armed run starts over. Game thread.
/// A TR Change Stage initialises no fighter and does not reach the hub (trace boot latch-order-2, release 116a3829).
pub fn eggs_reset() {
    RESET_PENDING.store(true, Ordering::Release);
    if let Some(mut state) = RUN.try_lock() { apply_eggs_reset(&mut state); }
}

fn apply_eggs_reset(state: &mut EggState) {
    if !RESET_PENDING.swap(false, Ordering::AcqRel) { return; }
    apply_progress_stop(state);
    Run::reset(&mut state.run, seed());
    if let Some((p, owner)) = state.progress.as_mut().zip(scene::PRACTICE.current()).filter(|_| super::practice::is(Game::Eggs)) {
        p.begin_capture(&mut state.run, owner, None, false);
    }
    state.run.set_best_group(hitbox_choice::egg_best_group());
    state.cpu_streak_dirty = false;
    state.streak.restart(crate::model::hit_streak::Streak::enabled(&state.streak));
    EGG_FINISHED.store(false, Ordering::Release);
    EGG_GENERATION.fetch_add(1, Ordering::Relaxed);
    EGG_POST_TARGET.fetch_add(2, Ordering::Release);
}

/// Player 1's pass (entry 0, Ice Climbers' Nana too) steps the run: the clock, the egg, its pills against the egg. It runs
/// ahead of the visualizer's Off return, so it does not depend on Hitbox Visualization. Off, no run, an ended run and every
/// other fighter make no game call.
unsafe fn eggs_pass(fighter: usize, actor: CollisionFighter, kept_cursor: &mut Option<usize>) -> Option<()> {
    let origin = actor.origin;
    let capture = crate::runtime::bridge_state::PracticeCapture::in_session(Game::Eggs, Some(origin));
    let mut state = RUN.lock();
    apply_eggs_reset(&mut state);
    apply_progress_stop(&mut state);
    let seed = EGG_START.swap(false, Ordering::AcqRel).then(seed);
    if seed.is_some() { egg_progress::claim_capture(&mut state.progress, origin); }
    let bytes = EGG_LIVE.load(Ordering::Acquire).to_le_bytes();
    let mut rows = [bytes[0], bytes[1], bytes[2], bytes[3], eggs::IN_VIEW];
    // rc.15 practice menu: the mode while Eggs-ercise is the running game, Off otherwise.
    rows[0] = practice_games::effective(Game::Eggs, rows[0], super::practice::active());
    // The fighter object's own entry field, as the reset hub reads it: not a game call.
    let entry = ((fighter + crate::model::lra_reset::FIGHTER_ENTRY_ID_FIELD) as *const i32).read();
    let EggState { run, streak, cpu_streak_dirty, progress } = &mut *state;
    let previous_target = run.target_id();
    let plan = run.plan(rows, seed, entry, scene::facts);
    if seed.is_some() {
        if let Some(p) = progress.as_mut().filter(|_| rows[0] != eggs::OFF && scene::receipt() == Some(origin)) {
            let kind = natives::module_accessor(0).and_then(|p1| natives::fighter_kind(p1));
            p.begin_capture(run, origin, kind, true);
        }
        run.set_best_group(hitbox_choice::egg_best_group());
        run.set_areas(bytes[4]);
        run.configure(bytes[6], bytes[7]);
        *cpu_streak_dirty = false;
        streak.restart(bytes[5] == 1 && Run::running(run));
        EGG_GENERATION.fetch_add(1, Ordering::Relaxed);
        EGG_POST_TARGET.fetch_add(2, Ordering::Release);
    }
    // V2.6: the CPU is hidden while a practice game runs and `CPU during a game` says Hide, unless it is the target
    // (`eggs::hides_cpu`). The CPU's body, its tag and its panel follow this one request (`cpu::hide::step`).
    if scene::receipt() != Some(origin) { return None; }
    let armed = run.armed();
    EGG_ARMED.store(armed, Ordering::Release);
    EGG_FINISHED.store(armed && !Run::running(run), Ordering::Release);
    super::hide_cpu::hide(origin, super::tech::running() || eggs::hides_cpu(PRACTICE_HIDE_RUN.load(Ordering::Acquire), armed, run.cpu_target(), btt::running()));
    if plan == eggs::Plan::Clear {
        streak.restart(false);
        super::notices::clear(NOTICE_ID);
    }
    if entry != 0 {
        return eggs_cpu(run, streak, cpu_streak_dirty, progress.as_deref_mut(), fighter, entry, origin, kept_cursor);
    }
    // Any menu over the game holds the clock: the plugin's, the game's own pause menu (the fighters' frames run on under
    // it: Eden wa-eggs-07bae4c1-1, E11) and the waiting room's busy native UI.
    let held = egg_input_held() || super::states::is_loading();
    (plan == eggs::Plan::Read).then_some(())?;
    run.plates=crate::runtime::ui::tick::egg_plates(origin);
    let at = actor.accessor;
    let tick = run.keeper(at) && !held;
    #[cfg(feature = "diag")]
    {
        static SAID: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(2);
        if SAID.swap(u8::from(held), Ordering::Relaxed) != u8::from(held) {
            crate::runtime::diag_log::diagnostic(format_args!("[Eggs] held={held} owners={:#x}", crate::runtime::published::input_owners().bits()));
        }
    }
    let restricted = hitbox_choice::egg_rules_needed();
    let Some((top, hits, n, aerial, kind, trails)) = p1_read(actor, !run.cpu_target() && !restricted) else {
        if tick { run.observation_gap(run.target_id()); } return None;
    };
    let hits = &hits[..if held { 0 } else { n }];
    let before = streak.counts();
    let cpu = run.cpu_target();
    let projectiles = hitbox_choice::eggs_projectiles();
    let mut post_sim = [TraceHit::EMPTY; trace_hit::POST_SIM_HITS];
    let (count, complete, raw) = if restricted && tick && !cpu {
        egg_post_sim_attempt().and_then(|attempt| take_btt_projectiles(at, attempt, &mut post_sim)).unwrap_or((0, !projectiles, None))
    } else { (0, false, None) };
    let (owner, moves) = if !held && !run.ended() {
        let disc = (!cpu).then(|| (kind == *smash::lib::lua_const::FIGHTER_KIND_NANA, RESTORE_EPOCH.load(Ordering::Acquire)));
        let current = |s: &mut crate::model::hit_streak::Streak| super::btt_projectiles::sample(s, actor, hits.iter().any(|h| h.3 > 0.0), false, disc);
        if let Some((partner, epoch)) = disc.filter(|_| restricted) {
            streak.ruled_keeper((partner, actor.life.bits(), epoch), raw, post_sim[..count].iter().map(|h| h.object), current).unzip()
        } else { (current(streak), None) }
    } else { (None, None) };
    let mut source = None;
    #[cfg(feature = "diag")]
    if let Some([dx, dy]) = crate::runtime::diag_reload::take_egg_request() {
        run.place([top[0] + dx, top[1] + dy]);
    }
    #[cfg(feature = "diag")]
    if n != 0 {
        let score = run.score;
        let egg = run.egg_at();
        let breaks = |e| hits.iter().any(|h| eggs::breaks(eggs::ANY, true, h, e));
        let overlap = egg.is_some_and(breaks);
        crate::runtime::diag_log::diagnostic(format_args!(
            "[Eggs] pass at={at:#x} p1={top:?} egg={egg:?} overlap={overlap} air={aerial} score={score} hits={hits:?}"
        ));
    }
    let primary = if run.uses_paths() || run.needs_recovery() || run.wants_zone() {
        natives::module_accessor(0).unwrap_or(at)
    } else {
        at
    };
    if run.wants_zone() && primary == at && !held {
        use super::egg_zone::{self, Geometry};
        let id = natives::stage_id();
        let preferences = (id >= 0)
            .then(|| run.zone_preferences(id, || crate::runtime::ui::worker::egg_zone(id)))
            .flatten();
        match egg_zone::prepare(at) {
            Geometry::Ready => {
                if let Some(zone) = egg_zone::with_stage(|stage| {
                    (stage.id() == id).then(|| stage.resolve(preferences))
                })
                .flatten()
                {
                    run.set_zone(zone);
                }
            }
            Geometry::Unavailable => {
                if let Some(reason) = run.disable_offstage() {
                    let _ = super::notices::post_required(HEADER, reason, 120, DEFAULT_COLOR);
                }
            }
            Geometry::Pending => {}
        }
    }
    if run.floors_wanted() {
        eggs_floors(run, at);
    }
    if run.wants_blast() && !held {
        if let Some(blast) = super::egg_zone::blast() {
            run.set_blast(blast);
        }
    }
    let state_loaded = tick && EGG_STATE_LOAD.swap(false, Ordering::AcqRel);
    if !held && run.needs_recovery() {
        let recovery = if state_loaded && run.recovering() { Recovery::Lost } else { egg_recovery(primary) };
        run.observe_recovery(recovery);
    }
    let player = if primary == at { [top[0], top[1]] } else { [natives::pos_x(primary), natives::pos_y(primary)] };
    run.sense(player);
    // rc.15: Player 1's articles break the target too, as `Breaks on` allows (docs/DECISIONS.md).
    let rule = run.rule();
    let grader = super::input_display::grader_live();
    let pass = eggs::Pass { tick, y: top[1], hits, air: aerial, kind };
    let tracking = progress.as_ref().is_some_and(|p| p.active());
    let prior = run.previous_disc(tick);
    let disc = |serial, at| eggs::Disc(at, prior.filter(|_| serial == previous_target));
    let progress_kind = tracking.then(|| natives::module_accessor(0).and_then(|p1| natives::fighter_kind(p1))).flatten();
    let (length, depth) = if restricted {
        let generation = EGG_GENERATION.load(Ordering::Acquire);
        hitbox_choice::with_egg_run(|rules| {
            let mut tracker = target_precision::PRECISION.get().and_then(Mutex::try_lock);
            let busy = tracking && (rules.is_none() || tracker.is_none());
            if busy && tick && !cpu { run.observation_gap(previous_target); }
            let mut drive = egg_progress::Driver { tracker: tracker.as_deref_mut().map(Box::as_mut), rules, generation,
                capture: progress.as_deref_mut(), old: None, request: None,
                contact: &mut |tracker, rules, serial, position| {
                if !tick { return None; }
                let rules = rules?;
                let tracker = tracker?;
                tracker.prepare_egg(generation, serial, rules);
                // A target created inside this pass did not exist when the preceding sample was taken.
                let articles = if serial == previous_target { (&post_sim[..count], complete) } else { (&[][..], !projectiles) };
                tracker.egg_frame(at, &rules.definition, (rule, aerial), Some(disc(serial, position)), articles, moves);
                let contact = tracker.resolve_egg(position);
                tracker.finish_egg_frame();
                let (issuer, melee, depth) = streak.ruled_disc(moves?, contact?)?;
                source = Some(issuer);
                Some((melee, depth))
            }};
            let result = run.pass_driven(pass, &mut drive, &egg_clearance);
            if busy && run.target_id() != previous_target { run.observation_gap(run.target_id()); }
            drive.finish(run, progress_kind, true);
            if Run::running(run) && run.egg_at().is_some() {
                if let Some((tracker, rules)) = drive.tracker.zip(drive.rules) {
                    tracker.prepare_egg(generation, run.target_id(), rules);
                }
            }
            result
        })
    } else {
        let mut drive = egg_progress::Driver { tracker: None, rules: None, generation: 0,
            capture: progress.as_deref_mut(), old: None, request: None,
            contact: &mut |_, _, serial, egg| {
                let (_, body) = owner?;
                let key = lockon_key(serial);
                streak.validate_helper(key, &FIGHTER_GENERATIONS);
                let native = streak.read_helper(super::lockon::observed_pass(key), key, |streak| {
                    let mut issuer = body;
                    let (id, _) = super::lockon::poll_hit(origin, 0, key, rule, projectiles, |root| {
                        if root == actor.life.id { return Some(aerial); }
                        if !actor_accessor_granted() {
                            let (slot, air) = streak.bound_egg_body(FIGHTER_GENERATIONS.stamp(root)?, RESTORE_EPOCH.load(Ordering::Acquire))?;
                            issuer = slot; return Some(air);
                        }
                        let other = egg_player_body(root, natives::module_accessor(0)?)?;
                        let partner = natives::fighter_kind(other)? == *smash::lib::lua_const::FIGHTER_KIND_NANA;
                        let other = CollisionFighter::capture(origin, other)?;
                        let motion = super::btt_projectiles::practice_motion(other)?;
                        issuer = streak.begin_disc(partner, other.life.bits(), RESTORE_EPOCH.load(Ordering::Acquire), motion, false);
                        Some(motion.status == eggs::ATTACK_AIR)
                    })?;
                    Some((issuer, id))
                });
                let (issuer, melee, depth) = streak.plain_disc(body, || disc(serial, egg).deepest(rule, aerial, hits, trails), native, grader,
                    |deepest| super::btt_projectiles::hit(actor, egg, rule, aerial, projectiles,
                        if deepest { crate::model::btt::Search::Deepest } else { crate::model::btt::Search::First }, false))?;
                source = Some(issuer);
                Some((melee, depth))
            }};
        let result = run.pass_driven(pass, &mut drive, &egg_clearance);
        drive.finish(run, progress_kind, true);
        result
    };
    if run.target_id() != previous_target { EGG_POST_TARGET.fetch_add(2, Ordering::Release); }
    if let Some(depth) = depth {
        super::input_display::target_grade(depth);
    }
    let event = run.event();
    let contact = matches!(event, TargetEvent::Hit | TargetEvent::Pending);
    if run.cpu_target() { egg_streak(streak, event, None); } else {
        streak.finish_disc(lockon_key(run.target_id()), event, source);
    }
    if let Some((_, body)) = owner {
        if run.cpu_target() { streak.end(body); } else { streak.end_disc(body, |id| state_natives::object_is_active(id)); }
    }
    // The fighter whose attack broke the egg freezes on contact, including a pending break.
    let broke = contact && run.melee();
    if let Some(frames) = broke.then(scene::facts).and_then(eggs::hitlag) {
        if scene::receipt() != Some(origin) { return None; }
        let _ = natives::set_hit_stop_frame(at, frames, false);
    }
    capture.submit(|| run.practice_fields());
    let streak_changed = core::mem::take(cpu_streak_dirty) || streak.counts() != before;
    let length = length.or_else(|| streak_changed.then_some(u16::MAX))?;
    let mut text = crate::model::storage::FixedPath::<96>::new();
    let _ = run.write_notice(&mut text);
    let _ = streak.write(&mut text);
    super::notices::upsert(NOTICE_ID, HEADER, text.as_str(), length, DEFAULT_COLOR);
    #[cfg(feature = "diag")]
    crate::runtime::diag_log::diagnostic(format_args!(
        "[Eggs] notice=\"{}\" at={at:#x} p1={top:?} egg={:?} rest={:?} tick={tick} view={:?}",
        text.as_str(),
        run.egg_at(),
        run.rest(),
        run.view
    ));
    Some(())
}

fn egg_clearance(zone: &Zone, side: Side, from: [f32; 2], to: [f32; 2]) -> bool {
    super::egg_zone::with_stage(|stage| stage.allows_move(zone, side, from, to)) == Some(true)
}

unsafe fn egg_recovery(primary: usize) -> Recovery {
    use crate::model::cpu::ids::{C, UNRESOLVED};
    use crate::model::sites_pkg2::{POS_X_OFFSET, POS_Y_OFFSET, SITUATION_KIND_OFFSET, STATUS_KIND_OFFSET};
    use crate::model::tech::surface::Kind;
    use super::cpu::konst;

    if !game::granted(STATUS_KIND_OFFSET) || !game::granted(SITUATION_KIND_OFFSET) {
        return Recovery::Unknown;
    }
    let matches_id = |id, kind| id != UNRESOLVED && id == konst(kind);
    let status = natives::status_kind(primary);
    let situation = natives::situation_kind(primary);
    if matches_id(status, C::StatusDead) || matches_id(status, C::StatusRebirth) {
        return Recovery::Lost;
    }

    if !game::granted(POS_X_OFFSET) || !game::granted(POS_Y_OFFSET) {
        return Recovery::Unknown;
    }
    let player = [natives::pos_x(primary), natives::pos_y(primary)];
    if !player.into_iter().all(f32::is_finite) {
        return Recovery::Unknown;
    }
    let terrain = super::egg_zone::with_stage(|stage| {
        let [left, right] = stage.main_span();
        (player[1] <= stage.bottom_blast(), player[0] < left || player[0] > right || stage.under_main(player))
    });
    let Some((below_blast, away)) = terrain else { return Recovery::Unknown };
    if below_blast {
        return Recovery::Lost;
    }
    if matches_id(status, C::StatusCliffCatch) || matches_id(status, C::StatusCliffWait) {
        return Recovery::Returned;
    }
    if matches_id(situation, C::SituationGround) {
        if let Some(line) = super::tech_surfaces::NativeSource::new(primary).and_then(|mut source| source.touched()) {
            if !line.passable && line.kind() == Some(Kind::Floor)
                && super::egg_zone::with_stage(|stage| stage.supports(line.ends.map(|p| [p.x, p.y]))) == Some(true)
            {
                return Recovery::Returned;
            }
        }
        // A platform is on stage at contact but does not complete a pending return.
        return Recovery::Unchanged;
    }
    if away { Recovery::Away } else { Recovery::Unchanged }
}

fn egg_streak(
    streak: &mut crate::model::hit_streak::Streak,
    event: TargetEvent,
    credit: Option<(u32, u32)>,
) {
    match (event, credit) {
        (TargetEvent::Hit, Some((owner, source))) => streak.hit(owner, source),
        (TargetEvent::Pending, Some((owner, source))) => streak.defer(owner, source),
        (TargetEvent::Recovered, _) => streak.recover(),
        (TargetEvent::Miss, _) => streak.miss(),
        _ => {}
    }
}

/// Native rays of the floor read a pass (`eggs_floors`): Training's stage, the widest, takes about a hundred.
const RAYS_PER_PASS: usize = 12;

/// The floor read of the running game (rc.15): Tech's column walk (`Rays`, stacked platforms included) over the stage's
/// camera range, at most `RAYS_PER_PASS` rays a pass, kept as world geometry. Only Player 1's pass on the game thread uses it.
struct FloorRead(core::cell::RefCell<(Option<crate::model::tech::discovery::Rays>, [eggs::Floor; eggs::FLOORS], usize)>);
// SAFETY: only `eggs_floors`, on the game thread's Player 1 pass, touches the cell; no borrow crosses a call that re-enters it.
unsafe impl Sync for FloorRead {}
static FLOOR_READ: FloorRead = FloorRead(core::cell::RefCell::new((None, [[[0.0; 2]; 2]; eggs::FLOORS], 0)));

/// One pass of the floor read: a run that wants its floors starts it; done, broken or unusable (Tech's surface guards did not
/// pass, no camera range) it hands the floors found so far to the run (none: the run's ground is used).
unsafe fn eggs_floors(run: &mut eggs::Run, at: usize) {
    use super::tech_surfaces::{FloorStep, NativeSource};
    let Ok(mut read) = FLOOR_READ.0.try_borrow_mut() else { return };
    let (rays, floors, n) = &mut *read;
    if !run.pending() {
        run.want_floors();
        (*rays, *n) = (natives::camera_limit_range().and_then(crate::model::tech::discovery::Rays::new), 0);
    }
    let (Some(walk), Some(mut source)) = (rays.as_mut(), NativeSource::new(at)) else {
        run.set_floors(&floors[..*n]);
        return;
    };
    for _ in 0..RAYS_PER_PASS {
        match source.floor_step(walk) {
            FloorStep::Next(Some(f)) if *n < eggs::FLOORS && !floors[..*n].contains(&f) => (floors[*n], *n) = (f, *n + 1),
            FloorStep::Next(_) => {}
            FloorStep::Done | FloorStep::Broken => {
                #[cfg(feature = "diag")]
                crate::runtime::diag_log::diagnostic(format_args!("[Eggs] floors n={} {:?}", *n, &floors[..*n]));
                run.set_floors(&floors[..*n]);
                return;
            }
        }
    }
}

fn actor_accessor_granted() -> bool { game::granted(crate::model::sites_pkg3::STATE_OBJECT_MODULE_ACCESSOR_OFFSET) }

/// Secondary bodies and articles need a separate ID-to-accessor getter. The
/// primary fighter remains available from the already admitted fighter manager.
unsafe fn optional_actor_accessor(id: u32) -> Option<usize> {
    if !game::granted(crate::model::sites_pkg3::STATE_OBJECT_MODULE_ACCESSOR_OFFSET) { return None; }
    Some(state_natives::object_accessor(id))
}

/// Use the native fighter-entry work id for secondary bodies, as the normal
/// Eggs pass does. A projectile can never borrow its owner's entry here.
unsafe fn egg_player_body(source: u32, p1: usize) -> Option<usize> {
    if natives::battle_object_id(p1) == source { return Some(p1); }
    if source >> 28 != 0 || !state_natives::object_is_active(source) { return None; }
    let at = optional_actor_accessor(source)?;
    (trace_source(at)?.object == source && natives::is_fighter(at)
        && (ENTRY_WORK_READY.load(Ordering::Acquire) || ensure_ready())
        && natives::get_int(at, ENTRY_WORK.load(Ordering::Acquire)) == 0).then_some(at)
}

/// The native damage handler is also used by the spacing grader. Keep every
/// game read for this consumer inside the ruled CPU practice scene and target.
pub(super) fn egg_native_needed() -> bool {
    super::practice::is(Game::Eggs) && egg_cpu_target() && filtered_cpu_contacts()
        && !eggs_finished()
}

pub(super) unsafe fn egg_native_hit(module: usize, entry: usize, slot: u8) -> Option<()> {
    if !INSTALLED.load(Ordering::Acquire) || !egg_native_needed() || !trace_scene_live() { return None; }
    let primary = [1, LOBBY_CPU_ENTRY][usize::from(scene::current()? == Scene::Lobby)];
    let cpu = natives::module_accessor(primary)?;
    (trace_fields::child(cpu, sites_hitbox::damage_record::MODULE)? == module).then_some(())?;
    if egg_input_held() { return None; }
    let generation = EGG_GENERATION.load(Ordering::Acquire);
    if capture_egg_cpu_contact(entry, slot, generation).is_none() {
        let stamp = (u64::from(generation) << 32) | u64::from(trace_tick());
        MISSED_CPU_SAMPLE.store(stamp, Ordering::Release);
    }
    Some(())
}

unsafe fn capture_egg_cpu_contact(entry: usize, slot: u8, generation: u32) -> Option<()> {
    let state = RUN.try_lock()?;
    let run = &state.run;
    (run.cpu_target() && Run::running(run) && run.egg_at().is_some()).then_some(())?;
    let attacker = trace_fields::read::<u32>(entry, 0x24)?;
    let p1 = natives::module_accessor(0)?;
    hitbox_choice::with_egg_run(|rules| {
        let rules = rules?;
        let mut live = target_precision::PRECISION.get()?.try_lock()?;
        live.prepare_egg(generation, run.target_id(), rules);
        let rules = &rules.definition;
        live.begin_native_hit();
        if rules.required_hits().is_empty() {
            let hit = egg_player_body(attacker, p1).and_then(|at| {
                let (data, _) = trace_slot(at, trace_table(at)?, i32::from(slot))?;
                let power = trace_fields::read(data, layout::POWER)?;
                Some((natives::status_kind(at) == eggs::ATTACK_AIR, power))
            });
            live.frame.native_body_contact(attacker, hit, run.rule());
        } else {
            let root = natives::battle_object_id(p1);
            let body = root == attacker;
            let issuer = if body {
                p1
            } else {
                if !hitbox_choice::eggs_projectiles() || !matches!(attacker >> 28, 1 | 4) { return Some(()); }
                if !state_natives::object_is_active(attacker) { return None; }
                let at = optional_actor_accessor(attacker)?;
                (trace_source(at)?.object == attacker).then_some(())?;
                super::btt_projectiles::owns_trace_issuer(root, attacker, at)?;
                at
            };
            let mut sample = None;
            trace_object(issuer, body, &mut |hit, _| {
                if hit.key.slot == slot { sample = Some(hit); }
            });
            let breaks_on = (run.rule(), natives::status_kind(p1) == eggs::ATTACK_AIR);
            live.native_key(rules, breaks_on, attacker, slot, sample);
            #[cfg(feature = "diag")]
            crate::runtime::diag_log::enqueue_diagnostic(format_args!(
                "[EggsTrace] native target={} attacker={attacker:#x} slot={slot} key={:?} power={:?}",
                run.target_id(), sample.map(|hit| hit.key), sample.map(|hit| hit.pill.3),
            ));
        }
        Some(())
    })
}

/// The CPU target's pass (V2.1; the practice CPU's own frame, only while a run has it as the target): put it where the run
/// asks, on the target's flight (the operator, 11-15), its speed cleared; afresh, at 0% and in the game's own fall (in the
/// air) or standing (at rest), as a save state's load places a fighter; and standing once the flight comes to rest.
unsafe fn eggs_cpu(
    run: &mut eggs::Run,
    streak: &mut crate::model::hit_streak::Streak,
    streak_dirty: &mut bool,
    mut progress: Option<&mut egg_progress::Capture>,
    fighter: usize,
    entry: i32,
    origin: scene::Session,
    kept_cursor: &mut Option<usize>,
) -> Option<()> {
    run.cpu_target().then_some(())?;
    let primary = [1, LOBBY_CPU_ENTRY][usize::from(scene::current()? == Scene::Lobby)];
    (entry == primary).then_some(())?;
    let at = Some(natives::fighter_accessor(fighter)).filter(|at| *at != 0)?;
    let (damage, stopped) = (natives::damage(at, 0), natives::is_stop(at));
    #[cfg(feature = "diag")]
    let score = run.score;
    let previous_target = run.target_id();
    let tracking = progress.as_ref().is_some_and(|p| p.active());
    let p1 = tracking.then(|| natives::module_accessor(0)).flatten();
    let kind = p1.and_then(|p1| natives::fighter_kind(p1));
    let moved = if egg_input_held() || super::states::is_loading() {
        return Some(());
    } else {
        run.plates=crate::runtime::ui::tick::egg_plates(origin);
        let recovery = || natives::module_accessor(0).map_or(Recovery::Unknown, |p1| egg_recovery(p1));
        if filtered_cpu_contacts() {
            let generation = EGG_GENERATION.load(Ordering::Acquire);
            let projectiles = hitbox_choice::eggs_projectiles();
            let mut post_sim = [TraceHit::EMPTY; trace_hit::POST_SIM_HITS];
            hitbox_choice::with_egg_run(|mut rules| {
                let mut tracker = target_precision::PRECISION.get().and_then(Mutex::try_lock);
                let busy = tracking && (rules.is_none() || tracker.is_none());
                let observed = (|| {
                    let position = run.egg_at()?;
                    let (live, rules) = tracker.as_mut().zip(rules.as_deref_mut())?;
                    let owner = natives::module_accessor(0)?;
                    live.prepare_egg(generation, run.target_id(), rules);
                    let (count, complete, _) = egg_post_sim_attempt().and_then(|attempt| take_btt_projectiles(owner, attempt, &mut post_sim))
                        .unwrap_or((0, !projectiles, None));
                    let missed = MISSED_CPU_SAMPLE.swap(u64::MAX, Ordering::AcqRel);
                    let lost = missed != u64::MAX && missed >> 32 == u64::from(generation)
                        && trace_tick().wrapping_sub(missed as u32) <= 1;
                    if tracking && lost { run.observation_gap(previous_target); }
                    live.egg_frame(owner, &rules.definition, (eggs::ANY, false), None, (&post_sim[..count], complete && !lost), None);
                    Some(position)
                })();
                if tracking && observed.is_none() { run.observation_gap(previous_target); }
                let qualifies = run.will_grade_damage(damage) && tracker.as_mut().zip(observed).is_some_and(|(live, at)| live.resolve_egg(at).is_some());
                let mut drive = egg_progress::Driver { tracker: tracker.as_deref_mut().map(Box::as_mut), rules, generation,
                    capture: progress.take(), old: None, request: None,
                    contact: &mut |_, _, _, _| None };
                let moved = run.cpu_pass_driven(damage, stopped, &egg_clearance, recovery, |_| qualifies, &mut drive);
                if busy && run.target_id() != previous_target { run.observation_gap(run.target_id()); }
                drive.finish(run, kind, qualifies);
                if let Some(live) = drive.tracker {
                    live.finish_egg_frame();
                    if let Some(rules) = drive.rules.filter(|_| Run::running(run) && run.egg_at().is_some()) {
                        live.prepare_egg(generation, run.target_id(), rules);
                    }
                }
                moved
            })
        } else {
            let counts = run.ordinary_cpu_counts(damage);
            // The native damage record binds the damaging source to its root, even when an
            // article has already despawned. Never credit P1 from damage amount alone.
            let local = p1.is_some_and(|p1| run.will_grade_damage(damage) && super::lockon::damage_source_ready()
                && super::lockon::damage_source(at).is_some_and(|(root, source)| {
                    egg_player_body(source, p1).is_some() || matches!(source >> 28, 1 | 4) && egg_player_body(root, p1).is_some()
                }));
            let mut drive = egg_progress::Driver { tracker: None, rules: None, generation: 0, capture: progress, old: None, request: None,
                contact: &mut |_, _, _, _| None };
            let moved = run.cpu_pass_driven(damage, stopped, &egg_clearance, recovery, |_| counts, &mut drive);
            drive.finish(run, kind, local);
            moved
        }
    };
    if run.target_id() != previous_target { EGG_POST_TARGET.fetch_add(2, Ordering::Release); }
    let event = run.event();
    let before = streak.counts();
    let source = if crate::model::hit_streak::Streak::enabled(streak) && matches!(event, TargetEvent::Hit | TargetEvent::Pending)
        && super::lockon::damage_source_ready()
    {
        super::lockon::damage_source(at)
    } else {
        None
    };
    egg_streak(streak, event, source);
    *streak_dirty |= before != streak.counts();
    #[cfg(feature = "diag")]
    eggs_cpu_diag(run, score, at, damage, stopped, moved);
    // The game turns the placed CPU's tag flag off in the air: while TR owns the placement and the body is shown, the CPU frame
    // wrapper writes it on again right after this pass (`hide_cpu::write_kept_cursor`).
    if scene::receipt() != Some(origin) { return None; }
    *kept_cursor = eggs::keeps_cursor(moved, super::hide_cpu::hidden()).then_some(at);
    let ([x, y], put) = moved?;
    state_natives::set_pos(at, &state_natives::Vector3f { x, y, z: 0.0 });
    if scene::receipt() != Some(origin) { return None; }
    state_natives::clear_speed_all(at);
    let air = match put {
        eggs::Put::Hold => return Some(()),
        eggs::Put::Fresh(air) => {
            let damage = natives::damage(at, 0);
            if scene::receipt() != Some(origin) { return None; }
            state_natives::heal(at, -damage);
            air
        }
        eggs::Put::Land => false,
    };
    let name = ["FIGHTER_STATUS_KIND_WAIT", "FIGHTER_STATUS_KIND_FALL"][usize::from(air)];
    if let Some(status) = game::lua_const(lua_bind_hash(name)) {
        if scene::receipt() != Some(origin) { return None; }
        state_natives::status_request(at, status);
    }
    Some(())
}

/// Diag: one line per event of the CPU target (a placement afresh, a landing, a counted hit) and every 6th held tick: where
/// the game's frame left it (`at`, its `top` joint before this pass moves it), where the last pass put it (`want`), the
/// flight's tick and launch, its status and the ids of FALL and WAIT. Eden reads the flight and the game's drift from the
/// path off these. Only natives the feature's closure already has (the joint read, the status, the constant table).
#[cfg(feature = "diag")]
unsafe fn eggs_cpu_diag(run: &eggs::Run, before: u32, at: usize, damage: f32, stop: bool, moved: Option<([f32; 2], eggs::Put)>) {
    // The last pass's position as two f32 bit patterns; all ones is none.
    static WANT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(u64::MAX);
    static TICK: AtomicU32 = AtomicU32::new(0);
    let score = run.score;
    let event = score > before || moved.is_some_and(|m| m.1 != eggs::Put::Hold);
    let next = moved.map_or(u64::MAX, |([x, y], _)| u64::from(x.to_bits()) << 32 | u64::from(y.to_bits()));
    let last = WANT.swap(next, Ordering::Relaxed);
    let tick = TICK.fetch_add(1, Ordering::Relaxed);
    if !event && (last == u64::MAX || moved.is_none() || tick % 6 != 0) {
        return;
    }
    let want = (last != u64::MAX).then(|| [f32::from_bits((last >> 32) as u32), f32::from_bits(last as u32)]);
    let pos = natives::joint_position(at, hash40("top"), &[0.0; 3]).map_or([f32::NAN; 2], |p| [p[0], p[1]]);
    let (status, (egg, age, fly)) = (natives::status_kind(at), run.flight());
    let id = |name| game::lua_const(lua_bind_hash(name)).unwrap_or(-1);
    let (fall, wait) = (id("FIGHTER_STATUS_KIND_FALL"), id("FIGHTER_STATUS_KIND_WAIT"));
    crate::runtime::diag_log::diagnostic(format_args!(
        "[Eggs] cpu damage={damage} score={score} move={moved:?} want={want:?} at={pos:?} egg={egg:?} age={age} fly={fly:?} \
         status={status} fall={fall} wait={wait} stop={stop}"
    ));
}

/// What a practice game reads of Player 1: its top joint, its live attack pills and their number, whether it is in an aerial
/// and its kind.
pub(crate) type P1 = ([f32; 3], [eggs::Hit; hitbox::SLOTS as usize], usize, bool, i32, u32);

/// Native fighter lifetime from the on-init hook, including linked bodies sharing entry 0.
/// The optional projectile module-accessor row is unnecessary for an existing fighter's own frame.
#[derive(Clone, Copy)]
pub(super) struct CollisionFighter {
    pub(super) origin: scene::Session,
    pub(super) accessor: usize,
    pub(super) life: FighterLife,
}

impl CollisionFighter {
    pub(super) unsafe fn capture(origin: scene::Session, accessor: usize) -> Option<Self> {
        if accessor == 0 || scene::receipt() != Some(origin) { return None; }
        let life = FIGHTER_GENERATIONS.stamp(natives::battle_object_id(accessor))?;
        Some(Self { origin, accessor, life })
    }

    pub(super) unsafe fn collision_live(self) -> bool {
        let issued = || scene::receipt() == Some(self.origin) && FIGHTER_GENERATIONS.is_current(self.life);
        issued() && state_natives::object_is_active(self.life.id) && issued()
            && natives::battle_object_id(self.accessor) == self.life.id
    }
}

/// # Safety
/// `at` is a live fighter's accessor.
pub(super) unsafe fn p1_read(actor: CollisionFighter, discs: bool) -> Option<P1> {
    use crate::model::state::read_while_current;
    let at = actor.accessor;
    let live = || actor.collision_live();
    let top = read_while_current(&live, || natives::joint_position(at, hash40("top"), &[0.0; 3]))?.unwrap_or_default();
    let (mut trails, mut i) = (0, 0);
    let mut table = None;
    let (hits, n) = object_hits_with(at, &live, |slot, data, hit| {
        if discs && data != 0 && live() {
            if let Some((rows, limit)) = *table.get_or_insert_with(|| trace_table(at)) {
                if slot < limit && rows.checked_add(slot as usize * 0x130) == Some(data) && trace_fields::object(data) {
                    if let Some((shape, sphere)) = published_pill(data, hit.3) { *hit = shape; trails |= u32::from(sphere) << i; }
                }
            }
        }
        i += 1;
    });
    let aerial = read_while_current(&live, || natives::status_kind(at))? == eggs::ATTACK_AIR;
    let kind = read_while_current(&live, || natives::fighter_kind(at))?.unwrap_or(-1);
    Some((top, hits, n, aerial, kind, trails))
}

mod collision_attacks {
    use super::{hitbox::AttackReader, GameAttacks};

    pub(super) struct CollisionReader<'a> {
        pub(super) attacks: GameAttacks,
        pub(super) live: &'a dyn Fn() -> bool,
    }

    impl AttackReader for CollisionReader<'_> {
        fn active(&mut self, slot: i32) -> bool {
            (self.live)() && GameAttacks::active(&mut self.attacks, slot) && (self.live)()
        }
        fn data(&mut self, slot: i32) -> usize {
            crate::model::state::read_while_current(self.live, || GameAttacks::data(&mut self.attacks, slot)).unwrap_or(0)
        }
        // The planner copies shape fields together after data(), before it calls another native.
        fn read_f32(&mut self, at: usize) -> f32 { GameAttacks::read_f32(&mut self.attacks, at) }
        fn read_u64(&mut self, at: usize) -> u64 { GameAttacks::read_u64(&mut self.attacks, at) }
    }
}

unsafe fn collision_joint(at: usize, joint: u64, offset: &[f32; 3], live: &dyn Fn() -> bool) -> Option<[f32; 3]> {
    crate::model::state::read_while_current(live, || natives::joint_position(at, joint, offset)).flatten()
}

pub(super) unsafe fn object_hits_for(at: usize, live: &dyn Fn() -> bool) -> ([eggs::Hit; hitbox::SLOTS as usize], usize) {
    object_hits_with(at, live, |_, _, _| {})
}

unsafe fn object_hits_with(at: usize, live: &dyn Fn() -> bool, mut placed: impl FnMut(i32, usize, &mut eggs::Hit)) -> ([eggs::Hit; hitbox::SLOTS as usize], usize) {
    let (mut wants, mut len) = ([Sphere::NONE; 2 * hitbox::SLOTS as usize], 0);
    let mut reader = collision_attacks::CollisionReader { attacks: GameAttacks(at), live };
    hitbox::want_hitboxes(&mut reader, &mut wants, &mut len);
    let mut hits = [eggs::Hit::default(); hitbox::SLOTS as usize];
    let place = |s: &Sphere| collision_joint(at, s.joint, &s.pos, live);
    let finish = |slot, hit: &mut eggs::Hit| {
        let data = reader.data(slot);
        hit.3 = if data == 0 { 0.0 } else { reader.read_f32(data + layout::POWER) };
        placed(slot, data, hit);
    };
    let n = eggs::pills(&wants[..len], place, finish, &mut hits);
    (hits, if live() { n } else { 0 })
}

use crate::engine::seams::native_fields as trace_fields;
use crate::model::trace_hit::{self, PostSimFrame, PostSimStamp, Source as TraceSource, TraceHit, TraceKey, Writes};

static TRACE_WRITES: std::sync::OnceLock<Mutex<Writes>> = std::sync::OnceLock::new();
static BTT_PROJECTILES: std::sync::OnceLock<Mutex<PostSimFrame>> = std::sync::OnceLock::new();
static TRACE_EPOCH: AtomicU32 = AtomicU32::new(0);

pub(super) fn expire_trace_receipts() {
    TRACE_EPOCH.fetch_add(1, Ordering::AcqRel);
}

pub(super) fn trace_receipt_epoch() -> u32 {
    TRACE_EPOCH.load(Ordering::Acquire)
}

pub(super) fn trace_projectile_receipts(epoch: u32, out: &mut [TraceSource]) -> Option<usize> {
    TRACE_WRITES.get()?.try_lock()?.projectiles(epoch, out)
}
static TRACE_TICK: AtomicU64 = AtomicU64::new(0);

pub(crate) fn simulation_tick() -> u64 { TRACE_TICK.load(Ordering::Relaxed) }
pub(crate) fn trace_tick() -> u32 { simulation_tick() as u32 }

fn trace_needed() -> bool {
    (super::target_trace::wants_sample() || super::btt::trace_keys_needed() || egg_keys_needed())
        && trace_scene_live()
}

fn trace_scene_live() -> bool {
    scene::current().is_some() && !super::states::is_loading()
}

fn projectile_receipts_needed() -> bool {
    (super::btt::projectile_receipts_needed() || egg_keys_needed() && hitbox_choice::eggs_projectiles())
        && super::btt_projectiles::ready() && trace_scene_live()
}

/// Bind every live reader to a validated native object and the current restore epoch.
unsafe fn trace_source(at: usize) -> Option<TraceSource> {
    if !crate::model::btt::pointer_ok(at) || !trace_fields::object(at) { return None; }
    let object = natives::battle_object_id(at);
    if !state_natives::object_is_active(object) {
        return None;
    }
    Some(TraceSource { object, accessor: at, epoch: trace_receipt_epoch() })
}

/// The existing Hitbox closure owns TeamModule dispatch. The getter follows
/// accessor +0xd8 without checking for a missing module.
pub(super) unsafe fn trace_combat_owner(at: usize) -> Option<u32> {
    if !INSTALLED.load(Ordering::Acquire) { return None; }
    trace_fields::child(at, 0xd8)?;
    natives::team_owner_id(at)
}

/// The normal AttackModule table from R1 Q1. Both the class and slot pointer
/// are checked before accessing fields beyond the existing AttackData prefix.
unsafe fn trace_table(at: usize) -> Option<(usize, i32)> {
    let module = trace_fields::child(at, 0xa0)?;
    (trace_fields::read::<usize>(module, 0)? == game::text_base() + 0x4f6a5b8).then_some(())?;
    let count = trace_hit::slot_limit(trace_fields::read(module, 0x60)?);
    (count > 0).then_some(())?;
    Some((trace_fields::child(module, 0x68)?, count))
}

unsafe fn trace_slot(at: usize, table: (usize, i32), slot: i32) -> Option<(usize, u8)> {
    if !(0..table.1).contains(&slot) || !natives::attack_is_attack(at, slot) { return None; }
    trace_data(at, table, slot)
}

/// Called only for an active slot below the checked native count.
unsafe fn trace_data(at: usize, table: (usize, i32), slot: i32) -> Option<(usize, u8)> {
    trace_data_for(at, table, slot, &|| true)
}

unsafe fn trace_data_for(at: usize, table: (usize, i32), slot: i32, live: &dyn Fn() -> bool) -> Option<(usize, u8)> {
    if !live() { return None; }
    let data = natives::attack_data(at, slot);
    if !live() || table.0.checked_add(slot as usize * 0x130)? != data || !trace_fields::object(data) { return None; }
    Some((data, u8::try_from(trace_fields::read::<u32>(data, 0x110)?).ok()?))
}

unsafe fn trace_pill_for(at: usize, data: usize, live: &dyn Fn() -> bool) -> Option<eggs::Hit> {
    if !live() { return None; }
    let joint = trace_fields::read(data, layout::NODE)?;
    let xyz = |offset| core::array::from_fn(|i| trace_fields::read(data, offset + 4 * i).unwrap_or(f32::NAN));
    // Finish reading this AttackData row before calling any joint getter.
    let first = xyz(layout::OFFSET);
    let second = (trace_fields::read::<u8>(data, 0x73)? == 2).then(|| xyz(layout::OFFSET2));
    let radius: f32 = trace_fields::read(data, layout::SIZE)?;
    let damage: f32 = trace_fields::read(data, layout::POWER)?;
    let point = |offset| collision_joint(at, joint, offset, live).filter(|pos| pos.iter().all(|x| x.is_finite()));
    let a = point(&first)?;
    if !live() { return None; }
    let b = if let Some(second) = second { let b = point(&second)?; if !live() { return None; } b } else { a };
    (radius.is_finite() && radius > 0.0 && damage.is_finite()).then_some(eggs::Hit(a, b, radius, damage))
}

/// Published normal fighter collision shape (13.0.5 AttackModule phase 4).
/// The same record supplies both endpoints and effective radius; no pointer survives this pass.
unsafe fn published_pill(data: usize, damage: f32) -> Option<(eggs::Hit, bool)> {
    if trace_fields::read::<u32>(data, 0x108)? != 2 { return None; }
    let shape = trace_fields::child(data, 0x100)?;
    let kind: u32 = trace_fields::read(shape, 0x80)?;
    if !matches!(kind, 0 | 2) || trace_fields::read::<u8>(shape, 0x84)? == 0 { return None; }
    let a: [f32; 2] = trace_fields::read(shape, 0x90)?;
    let delta: [f32; 2] = trace_fields::read(shape, 0xb0)?;
    let r: f32 = trace_fields::read(shape, 0xa0)?;
    let b = [a[0] + delta[0], a[1] + delta[1], 0.0];
    (r > 0.0 && r.is_finite() && a.into_iter().chain(b).all(f32::is_finite))
        .then_some((eggs::Hit([a[0], a[1], 0.0], b, r, damage), kind == 0))
}

/// New nested weapons use the validated slot count for unrestricted courses as well.
pub(super) unsafe fn guarded_object_hits(at: usize, current: &dyn Fn() -> bool) -> ([eggs::Hit; hitbox::SLOTS as usize], usize) {
    let (mut hits, mut n) = ([eggs::Hit::default(); hitbox::SLOTS as usize], 0);
    if !current() { return (hits, 0); }
    if let Some(table) = trace_table(at) {
        let live = || current() && trace_table(at) == Some(table);
        for slot in 0..table.1 {
            if !live() { return (hits, 0); }
            if !natives::attack_is_attack(at, slot) { continue; }
            if let Some(pill) = trace_data_for(at, table, slot, &live).and_then(|(data, _)| trace_pill_for(at, data, &live)) {
                hits[n] = pill;
                n += 1;
            }
        }
    }
    (hits, if current() { n } else { 0 })
}

unsafe fn prune_trace_writes(writes: &mut Writes) {
    use crate::model::sites_pkg3::STATE_OBJECT_IS_ACTIVE_OFFSET;

    let epoch = trace_receipt_epoch();
    writes.prune_at_limit(|source| {
        if source.epoch != epoch { return false; }
        if !game::granted(STATE_OBJECT_IS_ACTIVE_OFFSET) { return true; }
        if !state_natives::object_is_active(source.object) { return false; }
        super::btt_projectiles::retains_trace_source(source)
    });
}

unsafe fn trace_object(at: usize, body: bool, visit: &mut dyn FnMut(TraceHit, f32)) -> bool {
    trace_object_for(at, body, &|| true, &mut |hit, _| visit(hit, hit.motion_frame))
}

unsafe fn trace_object_for(at: usize, body: bool, current: &dyn Fn() -> bool, visit: &mut dyn FnMut(TraceHit, usize)) -> bool {
    if !current() { return false; }
    let Some(source) = trace_source(at) else { return false; };
    let live = || current() && source.epoch == trace_receipt_epoch()
        && state_natives::object_is_active(source.object) && current()
        && smash::app::sv_battle_object::module_accessor(source.object) as usize == at && current();
    if !live() { return false; }
    let Some(table) = trace_table(at) else { return !body; };
    let motion = natives::motion_kind(at);
    if !live() { return false; }
    let frame = natives::motion_frame(at);
    if !live() || !frame.is_finite() { return false; }
    let Some(execution) = TRACE_WRITES.get().and_then(Mutex::try_lock)
        .map(|mut writes| {
            prune_trace_writes(&mut writes);
            writes.observe(source, motion, frame)
        }) else { return false; };
    if execution == 0 { return false; }
    let mut complete = true;
    let mut stopped = None;
    let table_live = || live() && trace_table(at) == Some(table);
    for slot in 0..table.1 {
        if !table_live() { return false; }
        if !natives::attack_is_attack(at, slot) { continue; }
        let Some((data, part)) = trace_data_for(at, table, slot, &table_live) else {
            complete = false;
            continue;
        };
        if trace_fields::read::<f32>(data, layout::POWER).is_some_and(|damage| damage <= 0.0) {
            continue;
        }
        let result = (|| {
            let key = TRACE_WRITES.get().and_then(Mutex::try_lock)?.get(source, slot as u8, part, motion, execution)?;
            let rehit = u16::try_from(trace_fields::read::<u32>(data, 0x78)?).unwrap_or(0);
            let pill = trace_pill_for(at, data, &table_live)?;
            let stopped = *stopped.get_or_insert_with(|| {
                !game::granted(crate::model::sites_pkg4::STOP_IS_STOP_OFFSET) || natives::is_stop(at)
            });
            if !table_live() { return None; }
            Some(TraceHit {
                key, object: source.object, execution, motion_frame: frame, pill,
                rehit, stopped,
            })
        })();
        if let Some(hit) = result {
            visit(hit, data);
        } else {
            complete = false;
        }
    }
    complete
}

/// Current fighter geometry stays on the normal gameplay pass.
pub(super) unsafe fn visit_btt_body_hits(owner: usize, disc: bool, mut visit: impl FnMut(TraceHit, bool)) -> bool {
    if !trace_needed() || natives::module_accessor(0) != Some(owner) { return false; }
    trace_object_for(owner, true, &|| true, &mut |mut hit, data| {
        let published = disc.then(|| published_pill(data, hit.pill.3)).flatten();
        let (pill, trail) = published.unwrap_or((hit.pill, false));
        hit.pill = pill;
        visit(hit, trail);
    })
}

unsafe fn visit_trace_slots(owner: usize, include_body: bool, current: &dyn Fn() -> bool, mut visit: impl FnMut(TraceHit, f32)) -> (bool, bool) {
    if !(trace_needed() || projectile_receipts_needed()) || !current() || natives::module_accessor(0) != Some(owner) || !current() {
        return (false, false);
    }
    let mut sample = |hit: TraceHit, _| visit(hit, hit.motion_frame);
    let body_complete = !include_body || trace_object_for(owner, true, current, &mut sample);
    if !current() { return (false, false); }
    let mut projectile_complete = true;
    let walk = super::btt_projectiles::visit_articles(owner, true, true, current, &mut |_, at, article_live| {
        if !current() { return true; }
        projectile_complete &= trace_object_for(at, false, article_live, &mut sample);
        !current()
    });
    (body_complete, projectile_complete && walk.is_some())
}

/// Copy from the preceding overlay only after proving this is the live P1.
pub(super) unsafe fn take_btt_projectiles(owner: usize, attempt: u32, out: &mut [TraceHit]) -> Option<(usize, bool, Option<ArticleMotion>)> {
    if !trace_scene_live() || super::btt::post_sim_attempt().or_else(egg_post_sim_attempt) != Some(attempt)
        || natives::module_accessor(0) != Some(owner)
    {
        return None;
    }
    let source = trace_source(owner)?;
    let stamp = PostSimStamp { source, attempt, tick: trace_tick() };
    let (n, complete, ruled) = BTT_PROJECTILES.get()?.try_lock()?.take(stamp, out)?;
    #[cfg(feature = "diag")]
    if n != 0 {
        crate::runtime::diag_log::enqueue_diagnostic(format_args!(
            "[Btt] post-simulation projectiles sampled_tick={} fighter_tick={} owner={:#x} hits={n} complete={complete}",
            stamp.tick.wrapping_sub(1), stamp.tick, source.object,
        ));
    }
    Some((n, complete, ruled))
}

unsafe fn publish_btt_projectiles(stamp: PostSimStamp, hits: &[TraceHit], complete: bool, fighter: QueuedFighter) {
    let ruled = if stamp.attempt & 1 == 0 && !hits.is_empty() && !egg_cpu_target() {
        if super::states::is_loading() { return; }
        let raw = sample_ruled_articles(fighter);
        if !fighter.trace_player_live() || super::states::is_loading() { return; }
        Some(raw)
    } else { None };
    if let Some(mut frame) = BTT_PROJECTILES.get().and_then(Mutex::try_lock) {
        frame.publish(stamp, hits, complete, ruled);
    }
}

unsafe fn trace_write(lua: usize) -> Option<(TraceSource, TraceKey, f32)> {
    if lua == 0 { return None; }
    let keyed = trace_needed();
    if !keyed && !projectile_receipts_needed() { return None; }
    let issuer = trace_source(natives::lua_accessor(lua))?;
    if !keyed && !matches!(issuer.object >> 28, 1 | 4) { return None; }
    let owner = trace_source(natives::module_accessor(0)?)?;
    if issuer != owner {
        if !matches!(issuer.object >> 28, 1 | 4) { return None; }
        super::btt_projectiles::owns_trace_issuer(owner.object, issuer.object, issuer.accessor)?;
    }
    let at = issuer.accessor;
    let kind = trace_hit::source_kind(issuer.object >> 28, natives::fighter_kind(at)?)?;
    let frame = natives::motion_frame(at);
    let key = TraceKey::from_attack(kind, natives::motion_kind(at), frame, |index| lua_cell(lua, index))?;
    Some((issuer, key, frame))
}

unsafe fn record_trace_write(source: TraceSource, key: TraceKey, frame: f32) {
    if !(trace_needed() || projectile_receipts_needed()) || trace_source(source.accessor) != Some(source) { return; }
    let slot = trace_table(source.accessor)
        .and_then(|table| trace_slot(source.accessor, table, i32::from(key.slot)));
    let active = slot.is_some_and(|(_, part)| part == key.part);
    let published = TRACE_WRITES.get().and_then(Mutex::try_lock).and_then(|mut writes| {
        prune_trace_writes(&mut writes);
        let execution = writes.observe(source, key.motion, frame);
        // The issued ATTACK counts even if its live shape could not be verified.
        let saved = writes.put(source, key, execution);
        if active {
            writes.remember_projectile(source);
        } else {
            writes.invalidate_slot(source, key.slot);
        }
        saved
    });
    #[cfg(feature = "diag")]
    trace_log("write", source.object, published.unwrap_or(key), active && published.is_some(), frame);
    #[cfg(not(feature = "diag"))]
    let _ = published;
}

#[cfg(feature = "diag")]
fn trace_log(phase: &str, object: u32, key: TraceKey, active: bool, motion_frame: f32) {
    let tick = trace_tick();
    let TraceKey { kind, motion, slot, part, line, ordinal } = key;
    crate::runtime::diag_log::enqueue_diagnostic(format_args!(
        "[BttTrace] phase={phase} tick={tick} object={object:#x} kind={kind} motion={motion:#x} slot={slot} part={part} active={active} motion_frame={motion_frame:.3} line={line:#x} ordinal={ordinal}"
    ));
}

#[cfg(feature = "diag")]
unsafe fn trace_phase_begin(owner: usize, phase: &str) {
    let tick = trace_tick();
    let root = natives::battle_object_id(owner);
    crate::runtime::diag_log::enqueue_diagnostic(format_args!("[BttTrace] phase={phase} tick={tick} owner={root:#x} sample=begin"));
}

#[cfg(feature = "diag")]
fn trace_phase_end(phase: &str, complete: bool) {
    let tick = trace_tick();
    crate::runtime::diag_log::enqueue_diagnostic(format_args!("[BttTrace] phase={phase} tick={tick} sample=end complete={complete}"));
}

unsafe fn sample_target_trace(queued: &[Option<QueuedFighter>; hitbox::FIGHTER_SETS], origin: Option<scene::Session>) {
    let Some(origin) = origin.filter(|s| scene::receipt() == Some(*s)) else { return };
    let keyed = trace_needed();
    let attempt = super::btt::post_sim_attempt().or_else(egg_post_sim_attempt).filter(|_| projectile_receipts_needed());
    if !keyed && attempt.is_none() {
        if !projectile_receipts_needed() {
            if let Some(mut writes) = TRACE_WRITES.get().and_then(Mutex::try_lock) {
                writes.clear();
            }
        }
        return;
    }
    let capture = super::target_trace::sample_status();
    #[cfg(not(feature = "diag"))]
    if capture.is_none() && attempt.is_none() { return; }
    let Some(owner) = natives::module_accessor(0) else { return; };
    let Some(&fighter) = queued.iter().flatten().find(|fighter| fighter.origin == origin && fighter.accessor == owner && fighter.trace_owned())
        else { return; };
    if !fighter.trace_player_live() {
        if let Some(capture) = capture { super::target_trace::sample(fighter, capture, None); }
        return;
    }
    let Some(source) = trace_source(owner).filter(|s| s.object == fighter.life.id && s.epoch == fighter.trace_epoch) else {
        if let Some(capture) = capture { super::target_trace::sample(fighter, capture, None); }
        return;
    };
    #[cfg(feature = "diag")]
    trace_phase_begin(owner, "overlay");
    // The walk visits the fighter before projectiles. Reserve room for both
    // consumers while keeping the existing capture limit and projectile limit.
    let mut hits = [TraceHit::EMPTY; trace_hit::POST_SIM_HITS + hitbox::SLOTS as usize];
    let mut len = 0;
    let mut body = 0;
    let (body_complete, projectile_complete) = visit_trace_slots(
        owner, capture.is_some() || (cfg!(feature = "diag") && keyed), &|| fighter.trace_player_live(), |hit, _frame| {
            #[cfg(feature = "diag")]
            trace_log("overlay", hit.object, hit.key, true, _frame);
            let is_body = hit.object == source.object;
            if capture.is_some() || (attempt.is_some() && !is_body) {
                if let Some(slot) = hits.get_mut(len) { *slot = hit; }
                len += 1;
                body += usize::from(is_body);
            }
        },
    );
    let complete = body_complete && projectile_complete;
    #[cfg(feature = "diag")]
    trace_phase_end("overlay", complete);
    if let Some(attempt) = attempt.filter(|_| fighter.trace_player_live()) {
        let stamp = PostSimStamp { source, attempt, tick: trace_tick() };
        let n = len - body;
        let end = body + n.min(trace_hit::POST_SIM_HITS);
        let hits = &hits[body..end];
        publish_btt_projectiles(stamp, hits, projectile_complete && n <= trace_hit::POST_SIM_HITS, fighter);
    }
    if let Some(capture) = capture {
        let hits = if complete && len <= trace_hit::POST_SIM_HITS { Some(&hits[..len]) } else { None };
        super::target_trace::sample(fighter, capture, hits);
    }
}

/// The layout may hold RUN throughout this read. Only the keeper resolves serial and expenditure.
unsafe fn sample_ruled_articles(fighter: QueuedFighter) -> ArticleMotion {
    let actor = CollisionFighter { origin: fighter.origin, accessor: fighter.accessor, life: fighter.life };
    let restore = RESTORE_EPOCH.load(Ordering::Acquire);
    let motion = super::btt_projectiles::practice_motion(actor);
    let partner = fighter.trace_player_live().then(|| natives::fighter_kind(actor.accessor)).flatten().map(|k| k == *smash::lib::lua_const::FIGHTER_KIND_NANA);
    ArticleMotion { fighter: actor.life.bits(), restore, partner, motion }
}

/// One guarded P1 height sample for a live Perfect recovery plan when the visualizer does not read fighter hurtboxes.
unsafe fn perfect_player_height(attempt: &super::edge_juggle::LivePerfect) -> Option<f32> {
    let player = attempt.player();
    let mut reader = hitbox::GameHurt { accessor: player, load: mem_load };
    let mut top = f32::NEG_INFINITY;
    hitbox::hurt_parts(&mut reader, false, |_, shape, _| {
        for offset in std::iter::once(shape.a).chain(shape.b) {
            if let Some([_, y, _]) = natives::joint_position(player, shape.joint, &offset) {
                top = top.max(y + shape.size);
            }
        }
    });
    (top.is_finite()).then_some(top)
}

unsafe fn drawn_player_height(player: usize, wants: &[Sphere]) -> Option<f32> {
    wants.iter()
        .filter(|sphere| sphere.key >> 24 == hitbox::KIND_HURT)
        .filter_map(|sphere| {
            let [_, y, _] = natives::joint_position(player, sphere.joint, &sphere.pos)?;
            let top = y + sphere.scale / hitbox::SCALE;
            top.is_finite().then_some(top)
        })
        .reduce(f32::max)
}

/// The status ids, resolved once through the game's constant table (`None` until it answers; it may not be
/// built at boot). Asked again every 30th call.
fn ensure_ready() -> bool {
    if READY.load(Ordering::Acquire) {
        return true;
    }
    if TRIES.fetch_add(1, Ordering::Relaxed) % 30 != 0 {
        return false;
    }
    let mut ids = [0; hitbox::STATUS_NAMES.len()];
    for (slot, name) in ids.iter_mut().zip(hitbox::STATUS_NAMES) {
        // SAFETY: the constant lookup is a guarded called site (`lua_const` checks its grant).
        let Some(value) = (unsafe { game::lua_const(lua_bind_hash(name)) }) else { return false };
        *slot = value;
    }
    // SAFETY: as above.
    let Some(entry_work) = (unsafe { game::lua_const(lua_bind_hash(hitbox::ENTRY_ID_NAME)) }) else { return false };
    ENTRY_WORK.store(entry_work, Ordering::Release);
    ENTRY_WORK_READY.store(true, Ordering::Release);
    for (slot, value) in IDS.iter().zip(ids) {
        slot.store(value, Ordering::Release);
    }
    READY.store(true, Ordering::Release);
    true
}

fn status_ids() -> StatusIds {
    StatusIds::from_values(std::array::from_fn(|i| IDS[i].load(Ordering::Acquire)))
}

/// Whether the practice visualizes this object (`hitbox::visualizes_entry`): native Training, every object; the waiting room's
/// practice, only its practice fighters (Player 1 and package 2's lobby CPU entry, read from the fighter's work), never an article
/// there; every other scene (online, a hot swap) never.
///
/// The entry's work id comes from the constant table (`ensure_ready`), asked here on the waiting room's own path
/// (`hitbox::practice_entry`): the pass asks `visualizes` before `ensure_ready`, so a boot whose first practice was the waiting
/// room never resolved it and drew no orb until an attack command ran (Eden tr-p23-rc5-1, 2026-11-05).
unsafe fn visualizes(accessor: usize) -> bool {
    let scene = scene::current();
    let fighter = matches!(scene, Some(Scene::Lobby)) && natives::is_fighter(accessor);
    let entry = hitbox::practice_entry(
        scene,
        fighter,
        || (ENTRY_WORK_READY.load(Ordering::Acquire) || ensure_ready()).then(|| ENTRY_WORK.load(Ordering::Acquire)),
        // SAFETY: `accessor` is a live fighter's (the pass's or the hook's own), as `is_fighter` said.
        |work| unsafe { natives::get_int(accessor, work) },
    );
    hitbox::visualizes_entry(scene, entry)
}

// ---- the spheres the plugin keeps (lead ruling 2026-11-02 on Q3) ------------------------------------------------------

/// Every fighter's held spheres, the scratch list of the spheres a pass wants, and the save-state epoch each set last saw.
struct Store {
    table: SetTable,
    seen_epoch: [u32; hitbox::FIGHTER_SETS],
    wants: [Sphere; hitbox::WANT_SCRATCH],
    #[cfg(feature = "diag")]
    article_signatures: [(u32, u64); 8],
    #[cfg(feature = "diag")]
    census: stats::CensusBook,
}

static FIGHTER_GENERATIONS: FighterGenerations = FighterGenerations::new();

static STORE: Mutex<Store> = Mutex::new(Store {
    table: SetTable::new(),
    seen_epoch: [0; hitbox::FIGHTER_SETS],
    wants: [Sphere::NONE; hitbox::WANT_SCRATCH],
    #[cfg(feature = "diag")]
    article_signatures: [(0, 0); 8],
    #[cfg(feature = "diag")]
    census: stats::CensusBook::new(),
});

// ---- own orbs (decision HB-OWN-ORBS, option 1; `model::hitbox_orbs`) -------------------------------------------------
//
// A fighter's spheres are the plugin's own orbs, never game effects: the pass keeps them in the same `HandleSet` through
// `OrbSink` (never refused; an orb ends at a status change, as the game's `CONCLUDE_STATUS` ended an effect), places each on
// its bone with the game's `joint_global_position_with_offset` (a read: the joint flag is false) and publishes them on
// `BOARD`. The layout tick (`draw_orbs`) projects them with the game's own `world_to_screen` and writes each orb's pill,
// two half-disc caps and the band between them; the panes' container is RootPane's first child, so the HUD, the pause menu and the plugin's menu draw over them as
// they drew over the effect spheres. Articles' hitboxes join them (`draw_articles`).

type PracticePictures = ([eggs::Look; 3], btt::TargetPictures);
/// The Tech drill's marks (`tech::look`).
type DrillLooks = [eggs::Look; btt::LOOKS];
type WorldAnchor = (FighterLife, [f32; 3]);

struct OverlaySample {
    board: Board,
    scene: Option<Scene>,
    pictures: PracticePictures,
    anchors: [Option<WorldAnchor>; hitbox::FIGHTER_SETS],
    quiz_head: Option<(scene::Session, u32, FighterLife, [f32; 3])>,
    setup_tick: u64,
}

/// Only read for an accepted late frame. The walk never consumes a relocated pose.
#[derive(Clone, Copy)]
pub(super) enum SampledSetup {
    Record(Marks),
    Edge(Marks),
    Trace(super::target_trace::Ink),
}

// Writers already own their fighter/hold state. No reader of the picture needs a gameplay lock.
static SETUP: Mutex<Option<(scene::Session, u64, SampledSetup)>> = Mutex::new(None);

pub(super) fn publish_setup(origin: scene::Session, picture: impl FnOnce() -> Option<SampledSetup>) {
    let tick = simulation_tick();
    if crate::runtime::late_hud::requested_sample(tick) {
        let picture = picture();
        if let Some(mut slot) = SETUP.try_lock() { *slot = picture.map(|p| (origin, tick, p)); }
    }
}

// All zero bytes, which keeps the board in `.bss`. No reader accepts a sample before the board's first frame.
// SAFETY: zero is a valid value of every field; the compiler rejects this initializer otherwise.
static BOARD: Mutex<OverlaySample> = Mutex::new(unsafe { core::mem::zeroed() });
static SAMPLE: AtomicU32 = AtomicU32::new(0);
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct QueuedFighter {
    pub(super) origin: scene::Session,
    pub(super) life: FighterLife,
    pub(super) accessor: usize,
    pub(super) trace_epoch: u32,
}

impl QueuedFighter {
    pub(super) fn trace_owned(self) -> bool {
        scene::PRACTICE.owns(self.origin) && self.trace_epoch == trace_receipt_epoch()
    }

    pub(super) unsafe fn trace_player_live(self) -> bool {
        self.trace_owned() && FIGHTER_GENERATIONS.is_current(self.life) && scene::receipt() == Some(self.origin)
            && natives::module_accessor(0) == Some(self.accessor)
            && self.trace_owned() && FIGHTER_GENERATIONS.is_current(self.life)
            && natives::battle_object_id(self.accessor) == self.life.id
    }
}

static FIGHTERS: Mutex<[Option<QueuedFighter>; hitbox::FIGHTER_SETS]> =
    Mutex::new([None; hitbox::FIGHTER_SETS]);

/// The renderer can hold its last board while projecting. A fighter frame never waits on it.
fn clear_board(accessor: usize, life: FighterLife, frame: u32) {
    if let Some(mut sample) = BOARD.try_lock() {
        sample.board.clear_publication(accessor, life, frame);
    }
}

/// Clear set `i`; its orbs go too. Nothing is asked of the game.
fn clear_set(store: &mut Store, board: &mut Board, i: usize, accessor: usize) -> Counts {
    board.clear(accessor);
    store.table.sets[i].clear(&mut OrbSink { status: i32::MIN })
}

unsafe fn sphere_world_position(accessor: usize, sphere: &Sphere) -> Option<[f32; 3]> {
    natives::joint_position(accessor, sphere.joint, &sphere.pos)
}

/// Place every sphere `set` holds on its bone and publish them as `accessor`'s orbs, with the launch-angle marks while that row is On
/// and the fighter's wind `areas` (Windboxes ticked).
unsafe fn publish_orbs(board: &mut Board, accessor: usize, life: FighterLife, set: &hitbox::HandleSet, areas: &[legend::WindArea]) -> usize {
    let mut placed = [Orb::NONE; orbs::BOARD_ORBS];
    let lr = shown(legend::ANGLES).then(|| natives::lr(accessor));
    let place = |s: &Sphere| sphere_world_position(accessor, s);
    let mut len = orbs::place_orbs(set, place, lr, |slot| orbs::slot_angle(&mut GameAttacks(accessor), slot), &mut placed);
    let colour = legend::area_colour();
    for orb in areas.iter().enumerate().flat_map(|(k, area)| legend::area_orbs(area, k, 0.0, colour)).flatten() {
        if len < placed.len() {
            (placed[len], len) = (orb, len + 1);
        }
    }
    board.publish_fighter(accessor, life, placed[..len].iter().copied())
}

/// One raw game-memory read for `GameArea`, the wind-area reader: the pass (`frame`) runs it only behind `enabled` with Windboxes
/// ticked, through `object_wind_areas`.
fn area_load(at: usize, out: &mut [u8]) {
    // SAFETY: called only by `GameArea`, whose every address `legend::wind_areas` derived from a pointer it type-checked first
    // (non-zero, aligned) or from the live fighter's accessor; the read writes nothing but `out`.
    unsafe { std::ptr::copy_nonoverlapping(at as *const u8, out.as_mut_ptr(), out.len()) };
}

/// `legend::AreaReader` over game memory (`area_load`): `legend::wind_areas` type-checks every pointer before it reads through it.
struct GameArea;

impl legend::AreaReader for GameArea {
    fn area_usize(&mut self, at: usize) -> usize {
        let mut b = [0u8; 8];
        area_load(at, &mut b);
        u64::from_le_bytes(b) as usize
    }
    fn area_u8(&mut self, at: usize) -> u8 {
        let mut b = [0u8; 1];
        area_load(at, &mut b);
        b[0]
    }
    fn area_u32(&mut self, at: usize) -> u32 {
        let mut b = [0u8; 4];
        area_load(at, &mut b);
        u32::from_le_bytes(b)
    }
    fn area_f32(&mut self, at: usize) -> f32 {
        f32::from_bits(self.area_u32(at))
    }
}

/// An object's enabled gameplay wind areas (its AreaModule at accessor `+0xc0`, `legend::area`) with their angles from the game's wind
/// manager: a fighter's, an article's or an item's (every AreaModule writes the same table: `legend_every_area_module_writes_the_table_the_reader_reads`).
unsafe fn object_wind_areas(accessor: usize, out: &mut [legend::WindArea]) -> usize {
    use legend::AreaReader;
    let mut reader = GameArea;
    let module = reader.area_usize(accessor + legend::area::MODULE);
    let slot = reader.area_usize(crate::runtime::game::text_base() + legend::area::MANAGER_SLOT);
    let entries = if slot != 0 && slot.is_multiple_of(8) { reader.area_usize(slot) } else { 0 };
    legend::wind_areas(&mut reader, module, entries, out)
}

/// The orb panes of the layout last drawn into, resolved once per layout registration, and how many were shown.
struct OrbPanes {
    layout: usize,
    registrations: u32,
    container: usize,
    /// The caps (`0..CAPS`), then the bands.
    panes: [usize; crate::model::panes::ORBS],
    /// Caps and bands shown.
    shown: [usize; 2],
    /// The practice games' pictures (`panes::IDX_EGG`..) and how many of each pool (`panes::EGG_POOLS`) show.
    egg: ([usize; crate::model::panes::EGG_PANES], [usize; 3]),
}

static ORB_PANES: Mutex<OrbPanes> = Mutex::new(OrbPanes {
    layout: 0,
    registrations: 0,
    container: 0,
    panes: [0; crate::model::panes::ORBS],
    shown: [0; 2],
    egg: ([0; crate::model::panes::EGG_PANES], [0; 3]),
});

/// An unavailable waiting-room menu must not be interpreted as a scene departure.
fn overlay_layout_scene(name: &[u8]) -> Result<Option<Scene>, ()> {
    match name {
        b"info_training" => Ok(scene::current()),
        b"info_waiting" => {
            let requested = crate::runtime::lobby::training::lobby::try_requested().map_err(|_| ())?;
            Ok(requested.then_some(Scene::Lobby).filter(|_| scene::current() == Some(Scene::Lobby)))
        }
        _ => Ok(None),
    }
}

fn read_overlay_sample(scene: Scene) -> Option<hos_lock::MutexGuard<'static, OverlaySample>> {
    BOARD.try_lock().filter(|sample| sample.scene == Some(scene) && sample.board.is_frame(SAMPLE.load(Ordering::Acquire)))
}

fn hud_half() -> Option<[f32; 2]> {
    let words = unsafe { natives::screen_size_words()? };
    Some(core::array::from_fn(|i| orbs::screen_half(words[i], orbs::SCREEN_HALF_DEFAULT[i])))
}

unsafe fn project_to_canvas(at: [f32; 3], half: [f32; 2]) -> Option<[f32; 2]> {
    let canvas = orbs::to_canvas(natives::world_to_screen(&at)?, half);
    canvas.into_iter().all(f32::is_finite).then_some(canvas)
}

/// Project a stored trace volume using the live practice HUD camera.
pub(crate) unsafe fn trace_point(world: [f32; 3]) -> Option<[f32; 2]> {
    if !INSTALLED.load(Ordering::Acquire) { return None; }
    scene::current()?;
    project_to_canvas(world, hud_half()?)
}

/// Snapshot the practice screen scale once for a batch of world points.
pub(crate) unsafe fn target_projector() -> Option<impl Fn([f32; 3]) -> Option<[f32; 2]>> {
    if !INSTALLED.load(Ordering::Acquire) { return None; }
    scene::current()?;
    let half = hud_half()?;
    Some(move |world| project_to_canvas(world, half))
}

/// Only the local leader sampled in this practice, run and pose can own the pin.
pub(crate) fn quiz_p1_head(origin: scene::Session) -> Option<[f32; 3]> {
    if !hitbox_choice::quiz_pin() { return None; }
    let (owner, generation, life, point) = read_overlay_sample(origin.scene())?.quiz_head?;
    (owner == origin && generation == EGG_GENERATION.load(Ordering::Acquire)
        && FIGHTER_GENERATIONS.is_current(life)).then_some(point)
}

/// `quiz_p1_head` for the Less Lag late step (`tick::late_cue`): the head in the newest sample, or why there is none.
pub(crate) fn late_quiz_head(origin: scene::Session) -> Result<[f32; 3], crate::model::late_hud::Decline> {
    use crate::model::late_hud::Decline;
    if !hitbox_choice::quiz_pin() { return Err(Decline::Stale); }
    let sample = BOARD.try_lock().ok_or(Decline::Busy)?;
    if sample.scene != Some(origin.scene()) || !sample.board.is_frame(SAMPLE.load(Ordering::Acquire)) {
        return Err(Decline::NoSample);
    }
    let (owner, generation, life, point) = sample.quiz_head.ok_or(Decline::Stale)?;
    (owner == origin && generation == EGG_GENERATION.load(Ordering::Acquire)
        && FIGHTER_GENERATIONS.is_current(life)).then_some(point).ok_or(Decline::Stale)
}

/// Fit the held native P1 pose and all recorded collision shapes, including
/// articles that are nowhere near the fighter. This runs on P1's game pass.
pub(super) unsafe fn trace_preview_shift(frame: super::target_trace::CameraFrame, depth: [f32; 2]) -> Option<([f32; 3], bool)> {
    if !INSTALLED.load(Ordering::Acquire) { return None; }
    if !super::target_trace::camera_frame_current(&frame) { return None; }
    if scene::current()? != frame.scene || natives::stage_id() != frame.stage { return None; }
    let player = natives::module_accessor(0)?;
    if player != frame.accessor || natives::battle_object_id(player) != frame.body { return None; }
    let mut bounds = frame.bounds;
    // Include the feet and allow clearance for costume mesh around hurt parts.
    bounds.include_capsule(frame.root, frame.root, 4.0);
    let live = || super::target_trace::camera_frame_current(&frame);
    let mut reader = hitbox::GameHurt { accessor: player, load: |at, out: &mut [u8]| {
        if live() { mem_load(at, out); } else { out.fill(0); }
    } };
    let mut complete = true;
    let parts = hitbox::hurt_parts(&mut reader, false, |_, shape, _| {
        let joint = |offset: [f32; 3]| crate::model::state::read_while_current(&live,
            || natives::joint_position(player, shape.joint, &offset)).flatten();
        let a = joint(shape.a);
        let b = shape.b.map_or(a, joint);
        if let (Some(a), Some(b)) = (a, b) {
            if a.into_iter().chain(b).all(f32::is_finite) && shape.size.is_finite() {
                bounds.include_capsule(a, b, shape.size + 4.0);
                return;
            }
        }
        complete = false;
    });
    if parts == 0 || !complete || !live() { return None; }
    let half = hud_half()?;
    let project = |world| crate::model::state::read_while_current(&live, || project_to_canvas(world, half)).flatten();
    #[cfg(feature = "diag")]
    crate::runtime::diag_log::enqueue_diagnostic(format_args!(
        "[TargetTrace] frame-camera-observed cursor={} bounds={:?}", frame.cursor, bounds.projected_now(&project),
    ));
    bounds.camera_shift(depth, project)
}

/// The current pose's fighter origin and its position on the HUD.
#[derive(Clone, Copy)]
pub struct FighterScreenAnchor {
    pub object_id: u32,
    pub world: [f32; 3],
    pub canvas: [f32; 2],
}

/// Read the same scene/pose as the orb renderer, even with its legend toggled off. A readiness boundary: no anchors
/// before boot installed the overlay.
///
/// # Safety
/// Call on the HUD layout thread while the named layout is current.
pub unsafe fn fighter_screen_anchors(name: &[u8]) -> Option<[Option<FighterScreenAnchor>; hitbox::FIGHTER_SETS]> {
    if !INSTALLED.load(Ordering::Acquire) {
        return None;
    }
    let scene = overlay_layout_scene(name).ok()??;
    let anchors = read_overlay_sample(scene)?.anchors;
    let half = hud_half()?;
    Some(anchors.map(|anchor| {
        let (life, world) = anchor?;
        let canvas = project_to_canvas(world, half)?;
        FIGHTER_GENERATIONS.is_current(life).then_some(FighterScreenAnchor { object_id: life.id, world, canvas })
    }))
}

/// The layout tick's draw (`ui::hud`): every live orb projected with the game's own `world_to_screen` (so the orbs follow
/// the camera, paused or not) and written into the plugin's panes as a pill; the rest hidden. A readiness boundary:
/// nothing before boot installed the feature. Writes only the plugin's own panes.
///
/// # Safety
/// `layout` is the live layout the tick passed; called on the UI job thread inside the tick.
pub(crate) unsafe fn draw_orbs(layout: *mut skyline::nn::ui2d::Layout, name: &[u8], owner: crate::model::practice_games::TargetHudOwner, course: Option<&mut btt::CourseHud>, drawn: &mut crate::runtime::ui::hud::Drawn, origin: Option<crate::runtime::scene::Session>) {
    if !INSTALLED.load(Ordering::Acquire) {
        return;
    }
    let drill = crate::model::late_hud::DrillMarks::Read { running: super::tech::running, look: super::tech::look };
    let _ = draw_orbs_at(layout, name, owner, course, &mut drawn.border, origin, Pass::Walk(drill));
}

/// The pass `draw_orbs_at` draws: the UI walk, handed the drill's reads by `draw_orbs`, or the Less Lag late step.
enum Pass<'a> {
    Walk(crate::model::late_hud::DrillMarks<DrillLooks>),
    Late(LateDraw<'a>),
}

/// What the Less Lag late step draws with (`late_orbs`): the camera the relocated models used, and the practice pictures,
/// drill marks and sample frame of this frame's regular pass.
struct LateDraw<'a> {
    camera: &'a crate::model::late_hud::Camera,
    plan: &'a LateOrbs,
    menu: Option<crate::runtime::ui::tick::LateMenu>,
}

/// What this frame's regular pass drew, kept for the late step only while a caller is armed (`runtime::late_hud`).
#[derive(Clone, Copy)]
struct LateOrbs {
    seq: u32,
    layout: usize,
    waiting: bool,
    registrations: u32,
    origin: Option<scene::Session>,
    owner: crate::model::practice_games::TargetHudOwner,
    frame: Option<u32>,
    pictures: PracticePictures,
    /// The running drill's marks as the walk drew them; `None` without a drill.
    drill: Option<DrillLooks>,
    modes: crate::model::late_hud::Modes,
    editor: bool,
    zone: Option<super::egg_zone::Display>,
    path: Option<crate::runtime::ui::view::PathHud>,
}

static LATE_ORBS: Mutex<Option<LateOrbs>> = Mutex::new(None);

/// The regular pass `seq` left a plan the late step can redraw.
pub(crate) fn late_planned(seq: u32) -> bool {
    LATE_ORBS.try_lock().is_some_and(|plan| plan.is_some_and(|plan| plan.seq == seq))
}

/// The regular pass's note for the late step: only while a caller is armed and this layout's pass is open
/// (`runtime::late_hud::pass_seq`); a pass that cannot be redrawn leaves none.
fn note_late_plan<T>(layout: usize, screen: Option<T>, plan: impl FnOnce(u32, T) -> LateOrbs) {
    let Some(seq) = crate::runtime::late_hud::pass_seq(layout) else { return };
    let Some(mut slot) = LATE_ORBS.try_lock() else {
        crate::runtime::late_hud::count(crate::model::late_hud::Count::Busy);
        return;
    };
    *slot = screen.map(|screen| plan(seq, screen));
}

/// The Less Lag late step (`runtime::late_hud`): redraw pass `seq`'s orbs and practice pictures on `layout` for the
/// newest shapes sample, projected with `camera`. It runs no practice game, reads no menu input and never waits on a lock;
/// it keeps the walk's picture when the screen or layout changed or no matching newer sample was published.
///
/// # Safety
/// The main thread after the UI walk and Draw job joined and before the frame is submitted; `layout` is the live
/// layout of the holder the walk recalculated.
pub(crate) unsafe fn late_orbs(seq: u32, layout: usize, camera: &crate::model::late_hud::Camera) -> Result<(), crate::model::late_hud::Decline> {
    use crate::model::late_hud::Decline;
    if !INSTALLED.load(Ordering::Acquire) {
        return Err(Decline::Stale);
    }
    let plan = (*LATE_ORBS.try_lock().ok_or(Decline::Busy)?).filter(|plan| plan.seq == seq).ok_or(Decline::Stale)?;
    if plan.layout != layout || scene::receipt() != plan.origin
        || plan.registrations != crate::runtime::ui::tick::REGISTRATIONS.load(Ordering::Acquire) {
        return Err(Decline::Stale);
    }
    let name: &[u8] = if plan.waiting { b"info_waiting" } else { b"info_training" };
    let m = plan.modes;
    let menu = (m.zone_wizard || m.record_wizard || m.edge_wizard || m.trace || plan.editor)
        .then(|| crate::runtime::ui::tick::late_menu(seq, layout)).transpose()?;
    let late = LateDraw { camera, plan: &plan, menu };
    draw_orbs_at(layout as *mut _, name, plan.owner, None, &mut None, plan.origin, Pass::Late(late))
}

/// Project `world` onto the layout canvas with the late step's camera.
pub(crate) fn late_projector(camera: &crate::model::late_hud::Camera) -> impl Fn([f32; 3]) -> Option<[f32; 2]> + '_ {
    move |world| {
        let canvas = orbs::to_canvas(camera.screen(world), camera.half);
        canvas.into_iter().all(f32::is_finite).then_some(canvas)
    }
}

/// The newest shapes sample for the late step: one the regular pass (`drawn`) did not draw.
fn late_sample(scene: Scene, drawn: Option<u32>) -> Result<hos_lock::MutexGuard<'static, OverlaySample>, crate::model::late_hud::Decline> {
    use crate::model::late_hud::Decline;
    let sample = BOARD.try_lock().ok_or(Decline::Busy)?;
    let newer = sample.scene == Some(scene) && sample.board.is_frame(SAMPLE.load(Ordering::Acquire))
        && sample.board.frame_number() != drawn;
    if newer { Ok(sample) } else { Err(Decline::NoSample) }
}

/// `draw_orbs`, or for `Pass::Late` the late step's redraw. The regular pass ignores the result.
unsafe fn draw_orbs_at(layout: *mut skyline::nn::ui2d::Layout, name: &[u8], owner: crate::model::practice_games::TargetHudOwner, mut course: Option<&mut btt::CourseHud>, border: &mut Option<[f32; 2]>, origin: Option<crate::runtime::scene::Session>, pass: Pass) -> Result<(), crate::model::late_hud::Decline> {
    use crate::model::late_hud::{Decline, DrillMarks, Modes};
    use crate::model::panes as p;
    use crate::runtime::ui::{pane, tick};
    if !INSTALLED.load(Ordering::Acquire) {
        return Err(Decline::Stale);
    }
    let (mut late, drill) = match pass {
        Pass::Walk(drill) => (None, drill),
        Pass::Late(late) => {
            let drill = DrillMarks::Planned(late.plan.drill);
            (Some(late), drill)
        }
    };
    let Ok(scene) = overlay_layout_scene(name) else { return Err(Decline::Busy) };
    if crate::runtime::scene::receipt() != origin { return Err(Decline::Stale); }
    let active = scene.is_some();
    if layout.is_null() || late.is_some() && !active {
        return Err(Decline::Stale);
    }
    let _scope = HookScope::enter_hook(HookId::HitboxOrbs);
    if late.is_none() {
        owner.eggs(|| RUN.lock().run.see(active, || view()));
    }
    let board = match (&late, scene) {
        (Some(late), Some(scene)) => Some(late_sample(scene, late.plan.frame)?),
        _ => scene.and_then(read_overlay_sample),
    };
    let (eggs_orbs, targets_in_play) = match &late {
        Some(late) => late.plan.pictures,
        None => board.as_ref().map_or(([None; 3], btt::TargetPictures::EMPTY), |s| s.pictures),
    };
    // Resolve the editor handoff while this sample is held, so the first Running
    // sample and its updated target pictures become visible together.
    let modes = Modes {
        zone_wizard: super::egg_zone::wizard_active(),
        edge_wizard: super::edge_juggle::wizard_active(),
        record_wizard: super::record_place::wizard_active(),
        drill: drill.runs(),
        trace: super::target_trace::visible(),
    };
    let Modes { zone_wizard, edge_wizard, record_wizard, trace, drill: tech } = modes;
    let annotations = modes.annotations();
    if let Some(late) = &late { modes.late(late.plan.modes)?; }
    let paths = course.as_mut().filter(|_| annotations).map(|course| &mut course.paths);
    let (targets_in_play, editor_visible) = if let Some(late) = &late { (targets_in_play, late.plan.editor) } else { owner.btt(|| {
        let editor = btt::editor_pictures(active, paths);
        let pictures = editor.unwrap_or_else(|| if btt::running() { targets_in_play } else { btt::TargetPictures::EMPTY });
        (pictures, editor.is_some())
    }).unwrap_or((btt::TargetPictures::EMPTY, false)) };
    let screen = |at: &[f32; 3]| match &late {
        Some(late) => Some(late.camera.screen(*at)),
        None => natives::world_to_screen(at),
    };
    let marks = targets_in_play.looks;
    let mut own = [None; 3 + btt::LOOKS];
    owner.eggs(|| own[..3].copy_from_slice(&eggs_orbs));
    let grader = super::input_display::grader_live();
    // The break volume supplies the geometry for both the hurt disc and the grade zones.
    let hurt_on = SETTING.load(Ordering::Acquire) && legend::shows(SHOWN.load(Ordering::Acquire), hitbox::KIND_HURT);
    let mut targets = [Orb::NONE; 1 + crate::model::btt::MAX];
    let mut n_targets = 0;
    if (hurt_on || grader) && !tech && !edge_wizard && !zone_wizard && !record_wizard {
        n_targets = orbs::target_hurt_orbs(&own[..3], &mut targets);
        n_targets += orbs::target_hurt_orbs(&marks, &mut targets[n_targets..]);
    }
    let slot = if late.is_some() && (trace || record_wizard || edge_wizard) {
        let slot = SETUP.try_lock().ok_or(Decline::Busy)?;
        if !slot.as_ref().is_some_and(|(session, tick, _)| Some(*session) == origin && board.as_ref().is_some_and(|b| b.setup_tick == *tick)) { return Err(Decline::NoSample); }
        Some(slot)
    } else { None };
    let sampled = slot.as_deref().and_then(Option::as_ref).map(|(_, _, pose)| pose);
    let ink = match sampled {
        Some(SampledSetup::Trace(ink)) if trace => Some(ink),
        Some(_) if trace => return Err(Decline::NoSample),
        _ => None,
    };
    let mut marks = if let Some(pose) = sampled.filter(|_| record_wizard || edge_wizard) {
        match pose {
            SampledSetup::Record(marks) if record_wizard => *marks,
            SampledSetup::Edge(marks) if edge_wizard => *marks,
            _ => return Err(Decline::NoSample),
        }
    } else if record_wizard {
        super::record_place::look(active)
    } else if edge_wizard {
        super::edge_juggle::look(active)
    } else if tech {
        Marks { looks: drill.looks(active).unwrap_or([None; btt::LOOKS]), pointer: None }
    } else {
        Marks { looks: marks, pointer: None }
    };
    own[3..].copy_from_slice(&marks.looks);
    if zone_wizard {
        own.fill(None);
        marks.pointer = None;
    }
    let zone = if !zone_wizard || !active { None } else {
        match &late {
            Some(l) => {
                let (scale, origin) = plane(late_projector(l.camera)).ok_or(Decline::NoSample)?;
                Some((l.plan.zone.ok_or(Decline::NoSample)?, scale, origin))
            }
            None => view().and_then(|eggs::View(scale, origin, ..)| Some((super::egg_zone::display()?, scale, origin))),
        }
    };
    let mut cache = match &late {
        None => ORB_PANES.lock(),
        Some(_) => ORB_PANES.try_lock().ok_or(Decline::Busy)?,
    };
    let registrations = tick::REGISTRATIONS.load(Ordering::Acquire);
    if late.is_some() && (cache.layout != layout as usize || cache.registrations != registrations || cache.container == 0) {
        return Err(Decline::Stale);
    }
    if late.is_none() {
        let frame = board.as_ref().and_then(|sample| sample.board.frame_number());
        note_late_plan(layout as usize, modes.plan(active, editor_visible), |seq, (modes, editor)| LateOrbs {
            seq, layout: layout as usize, waiting: name == b"info_waiting", registrations, origin, owner, frame,
            pictures: (eggs_orbs, targets_in_play), drill: tech.then_some(marks.looks),
            modes, editor, zone: zone.map(|z| z.0), path: course.as_ref().and_then(|c| c.paths),
        });
    }
    if !active {
        hide_layout_orbs(&mut cache, layout as usize, registrations);
        return Ok(());
    }
    let on = SETTING.load(Ordering::Acquire) && !zone_wizard && !trace;
    let any = on || trace || zone_wizard || own.iter().any(Option::is_some);
    if !any && late.as_ref().is_none_or(|l| l.menu.is_none()) && cache.shown == [0; 2] && cache.egg.1 == [0; 3] && cache.layout == layout as usize {
        return Ok(());
    }
    if cache.layout != layout as usize || cache.registrations != registrations {
        let container = pane::find_child((*layout).root_pane, p::name_of(p::IDX_ORBS).as_bytes());
        cache.layout = layout as usize;
        cache.registrations = registrations;
        cache.container = container as usize;
        cache.shown = [p::CAPS, p::BANDS];
        let root = (*layout).root_pane;
        for k in 0..p::EGG_PANES {
            cache.egg.0[k] = pane::find_child(root, p::name_of(p::IDX_EGG + k).as_bytes()) as usize;
        }
        for k in 0..p::ORBS {
            cache.panes[k] = if container.is_null() { 0 } else { pane::find_child(container, p::name_of(p::IDX_ORB + k).as_bytes()) as usize };
        }
    }
    if cache.container == 0 {
        if let Some(course) = course { course.paths = None; }
        // The layout has no orb panes (the plugin's archive did not load): nothing is drawn; said once.
        static MISSING_SAID: AtomicBool = AtomicBool::new(false);
        if any && !MISSING_SAID.swap(true, Ordering::Relaxed) {
            crate::runtime::diag_log::diagnostic(format_args!("[Hitbox] orb panes missing in the layout: fighter spheres are not drawn"));
        }
        return Ok(());
    }
    if let Some(course) = course.filter(|_| annotations) { course.targets = targets_in_play; }
    let mut used = orbs::PaneUse::default();
    let mut crop = None;
    let (mut over, mut looks) = (0u32, [None; 3 + btt::LOOKS]);
    if any {
        let half = match &late {
            Some(late) => late.camera.half,
            None => hud_half().unwrap_or_default(),
        };
        let canvas = |at: [f32; 3]| {
            let canvas = orbs::to_canvas(screen(&at)?, half);
            canvas.into_iter().all(f32::is_finite).then_some(canvas)
        };
        let plan = |orb: &Orb, color| {
            let end = |at| {
                let [x, y] = orbs::edge_points(at, orb.radius);
                Some((screen(&at)?, [screen(&x)?, screen(&y)?]))
            };
            let ((a, ea), (b, eb)) = (end(orb.centre)?, end(orb.tail)?);
            orbs::plan_pill([a, b], [ea, eb], half, color)
        };
        let mut draw_line = |[a, b]: [[f32; 2]; 2], width, color| {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let length = dx.hypot(dy);
            if length > 0.0 && length.is_finite() {
                if let Some(band) = used.take_band() {
                    let center = [a[0].midpoint(b[0]), a[1].midpoint(b[1])];
                    write_pane(cache.panes[p::CAPS + band], center, [length, width], dy.atan2(dx).to_degrees(), color);
                }
            }
        };
        if let Some((display, scale, origin)) = &zone {
            let rects = super::egg_zone::draw(display, *scale, *origin, &mut draw_line);
            if late.is_some() { crop = Some(rects); } else { super::egg_zone::publish_crop(layout as usize, rects); }
            for (slot, spot) in own.iter_mut().zip(display.samples) {
                *slot = spot.map(|spot| (spot, p::EGG_WHOLE));
            }
        }
        // The target and its break animations are pictures whatever Hitbox Visualization says (rc.14): each is planned at the
        // target's size in the texture's colours; its look scales and fades it (a break grows and fades).
        let mut dot = Orb::NONE;
        dot.radius = eggs::RADIUS;
        let mut pointer = |[x, y]: [f32; 2]| {
            *border = canvas([x, y, 0.0]).filter(|&point| orbs::off_canvas(point));
            border.is_some()
        };
        looks = own.map(|look| {
            let ([x, y], look) = look?;
            if annotations && editor_visible && look.picture == p::EggPicture::Cursor && pointer([x, y]) {
                return None;
            }
            [dot.centre, dot.tail] = [[x, y, 0.0]; 2];
            Some((plan(&dot, [255; 4])?, look))
        });
        if let Some(at) = marks.pointer {
            pointer(at);
        }
        let hide = super::hide_cpu::draw_hide(origin);
        let combat = board.as_ref().filter(|_| on).map(|sample| &sample.board);
        // Hitboxes and grabs take the panes first. Uncertain snapshots yield no fighter panes this tick.
        let bits = SHOWN.load(Ordering::Acquire);
        let drawn = orbs::targets_drawn(combat.is_some() || !on, hurt_on || grader, n_targets);
        let write_pill = |pill: orbs::Pill, used: &mut orbs::PaneUse, over: &mut u32, panes: &[usize; p::ORBS]| {
            let Some((cap, band)) = used.take(pill.length > 0.0) else {
                *over += 1;
                return;
            };
            for (k, at) in pill.caps.into_iter().enumerate() {
                unsafe { write_pane(panes[cap + k], at, [pill.size / 2.0, pill.size], pill.rot + 180.0 * k as f32, pill.color) };
            }
            if let Some(band) = band {
                unsafe { write_pane(panes[p::CAPS + band], pill.band, [pill.length, pill.size], pill.rot, pill.color) };
            }
        };
        if trace {
            let mut paint = |ink: &super::target_trace::Ink| {
                let steps = orbs::trace_outline_steps(ink.shapes().count());
                for (shape, number) in ink.shapes() {
                    let selected = number.is_some();
                    // The cap texture itself has 30% opacity at its centre.
                    let (color, edge) = if selected { ([0, 219, 39, 255], [0, 111, 20, 255]) }
                        else { ([250, 27, 41, 255], [148, 6, 22, 255]) };
                    let orb = Orb { centre: shape.pill.0, tail: shape.pill.1, radius: shape.pill.2, color, key: 0 };
                    if let Some(pill) = plan(&orb, color) {
                        write_pill(pill, &mut used, &mut over, &cache.panes);
                        let width = (pill.size * 0.15).clamp(4.0, 9.0);
                        let mut points = pill.outline(steps);
                        let Some(first) = points.next() else { continue };
                        let mut prev = first;
                        for point in points.chain(core::iter::once(first)) {
                            let (dx, dy) = (point[0] - prev[0], point[1] - prev[1]);
                            let len = dx.hypot(dy);
                            if len > 0.01 {
                                if let Some(band) = used.take_band() {
                                    let mid = [prev[0].midpoint(point[0]), prev[1].midpoint(point[1])];
                                    write_pane(cache.panes[p::CAPS + band], mid, [len + width * 0.5, width], dy.atan2(dx).to_degrees(), edge);
                                }
                            }
                            prev = point;
                        }
                    }
                }
            };
            if let Some(ink) = ink { paint(ink); } else { super::target_trace::with_view(|v| paint(&v.ink())); }
        }
        for orb in combat
            .iter()
            .flat_map(|b| b.draw_slots_in_order(b.draw_slots(&hide, &FIGHTER_GENERATIONS)))
            .filter(|o| legend::shows(bits, o.kind()))
        {
            if orb.kind() == legend::KIND_AREA && orb.key & 0xff == legend::AREA_BOX {
                let Some((centre, size)) = orbs::plan_wind_box(orb, half, |corner| screen(&corner)) else { continue };
                let Some(band) = used.take_band() else {
                    over += 1;
                    continue;
                };
                write_pane(cache.panes[p::CAPS + band], centre, size, 0.0, orb.color);
                continue;
            }
            let Some(pill) = plan(orb, orb.color) else { continue };
            write_pill(pill, &mut used, &mut over, &cache.panes);
        }
        for target in &targets[..drawn] {
            for layer in crate::model::spacing::target_layers(target, hurt_on, grader).into_iter().flatten() {
                let Some(pill) = plan(&layer, layer.color) else { continue };
                write_pill(pill, &mut used, &mut over, &cache.panes);
            }
        }
    }
    let n = used.caps / 2;
    let shown = cache.shown;
    write_tick(&mut cache, [orbs::pane_tick(used.caps, shown[0]), orbs::pane_tick(used.bands, shown[1])]);
    #[cfg(feature = "diag")]
    let written = (late.is_none() && annotations && btt::running() && crate::runtime::diag_reload::path_observing())
        .then(|| (board.as_ref().and_then(|s| s.board.frame_number()).unwrap_or(0), own.as_slice()));
    write_eggs(&mut cache, &looks, #[cfg(feature = "diag")] written);
    if let Some(l) = &mut late {
        if let Some(menu) = &mut l.menu {
            let editor = (annotations && l.plan.editor).then_some((&targets_in_play, l.plan.path.as_ref()));
            menu.paint(*border, crop.as_ref(), ink, editor, l.camera);
        }
    }
    #[cfg(feature = "diag")]
    if late.is_none() && active && btt::running() && crate::runtime::diag_reload::path_observing() {
        if let (Some(sample), Some((world, look)), Some((pill, _))) = (&board, own[3], looks[3]) {
            crate::runtime::diag_reload::path_event(5, u64::from(sample.board.frame_number().unwrap_or(0)),
                world, look.picture as u64, crate::runtime::diag_reload::pack_floats(pill.band));
        }
    }
    // Release builds say it too, once: more orbs than panes means a fighter's spheres were cut (review HB-2).
    static OVER_SAID: AtomicBool = AtomicBool::new(false);
    if over != 0 && !OVER_SAID.swap(true, Ordering::Relaxed) {
        #[cfg(feature = "diag")]
        use crate::runtime::diag_log::enqueue_diagnostic as report;
        #[cfg(not(feature = "diag"))]
        use crate::runtime::diag_log::diagnostic as report;
        report(format_args!(
            "[Hitbox] more orbs than panes: drawn={n} cut={over} (hurtboxes cut first; said once)"
        ));
    }
    #[cfg(feature = "diag")]
    if late.is_none() {
        stats::orbs_drawn(n as u32, over);
    }
    Ok(())
}

/// The camera this tick (`eggs::View`): two points of the fighters' plane projected on the canvas.
unsafe fn view() -> Option<eggs::View> {
    let half = hud_half()?;
    let (scale, a) = plane(|p| project_to_canvas(p, half))?;
    let limit = natives::camera_limit_range();
    Some(eggs::View(scale, a, eggs::range(limit), eggs::vertical(limit)))
}

fn plane(canvas: impl Fn([f32; 3]) -> Option<[f32; 2]>) -> Option<([f32; 2], [f32; 2])> {
    let (a, b) = (canvas([0.0; 3])?, canvas([10.0, 10.0, 0.0])?);
    let scale = [(b[0] - a[0]) / 10.0, (b[1] - a[1]) / 10.0];
    (scale[0] > 0.0 && scale[1] > 0.0).then_some((scale, a))
}

/// Capture the settled Fixed projection and the same bounds the tracing pass admitted.
#[cfg(feature = "diag")]
pub(super) unsafe fn observe_placement_extent(stage: i32, blast: [[f32; 2]; 2]) {
    use crate::runtime::diag_reload::{pack_floats, path_event, path_observing};
    if !path_observing() { return; }
    if let Some(eggs::View(scale, origin, _, _)) = view() {
        path_event(43, stage as u64, origin, pack_floats(scale), pack_floats(blast[0]));
        path_event(44, stage as u64, blast[1], pack_floats(orbs::CANVAS_HALF), u64::from(super::btt_camera::holding()));
    }
}

/// Show one cap or band picture (`target`, 0 when the layout lacks it) at `at`, `size` (width, height), turned by `rot`.
pub(crate) unsafe fn retire_layout_orbs(layout: *mut skyline::nn::ui2d::Layout) {
    let Some(mut cache) = ORB_PANES.try_lock() else { return };
    hide_layout_orbs(&mut cache, layout as usize, crate::runtime::ui::tick::REGISTRATIONS.load(Ordering::Acquire));
}

unsafe fn hide_layout_orbs(cache: &mut OrbPanes, layout: usize, registrations: u32) {
    if cache.layout == layout && cache.registrations == registrations && cache.container != 0
        && (cache.shown != [0; 2] || cache.egg.1 != [0; 3]) {
        let shown = cache.shown;
        write_tick(cache, [orbs::pane_tick(0, shown[0]), orbs::pane_tick(0, shown[1])]);
        write_eggs(cache, &[], #[cfg(feature = "diag")] None);
    }
}

unsafe fn write_pane(target: usize, at: [f32; 2], size: [f32; 2], rot: f32, color: [u8; 4]) {
    use crate::runtime::ui::pane;
    let target = target as *mut skyline::nn::ui2d::Pane;
    if !target.is_null() {
        pane::set_pos(target, at[0], at[1]);
        pane::set_width(target, size[0]);
        pane::set_height(target, size[1]);
        pane::set_rot_z(target, rot);
        pane::set_rect_color(target, color);
        pane::set_visible(target, true);
    }
}

/// Show this frame's practice-game pictures, each at its planned point pill (`orbs::plan_pill` with both ends on the
/// spot): centred on it, `size × look.scale` across, unturned, in the texture's own colours at pane alpha `look.alpha`,
/// on the next free pane of `look.picture`'s pool (a pool's extra pictures are not drawn). The panes that showed last
/// frame and not this one hide.
unsafe fn write_eggs(cache: &mut OrbPanes, eggs: &[Option<(orbs::Pill, EggLook)>],
    #[cfg(feature = "diag")] observed: Option<(u32, &[crate::model::eggs::Look])>) {
    use crate::model::panes::{self as p, EGG_POOLS};
    use crate::runtime::ui::pane;
    let mut used = [0; 3];
    for (_index, picture) in eggs.iter().enumerate() {
        let Some((pill, look)) = *picture else { continue };
        let pool = look.picture as usize;
        let (first, count) = EGG_POOLS[pool];
        let slot = first + used[pool];
        if used[pool] < count && cache.egg.0[slot] != 0 {
            let (target, size) = (cache.egg.0[slot], [pill.size * look.scale; 2]);
            let color = if look.purple { p::linear(p::EGG_PURPLE) }
                else if look.wrong { p::linear(p::EGG_WRONG) }
                else { [255; 4] };
            write_pane(target, pill.band, size, 0.0, color);
            pane::set_alpha(target as *mut _, look.alpha);
            #[cfg(feature = "diag")]
            if let Some((frame, world)) = observed.filter(|_| _index >= 3) {
                if let Some((point, _)) = world[_index] {
                    use crate::runtime::diag_reload::{pack_floats, path_event};
                    path_event(27, u64::from(frame), point, ((_index as u64 - 3) << 32) | pool as u64,
                        pack_floats(pill.band));
                }
            }
            used[pool] += 1;
        }
    }
    for (pool, (first, _)) in EGG_POOLS.into_iter().enumerate() {
        for k in first + used[pool]..first + cache.egg.1[pool] {
            pane::set_visible(cache.egg.0[k] as *mut _, false);
        }
    }
    cache.egg.1 = used;
}

/// Apply one tick's pane writes (`orbs::pane_tick`, the caps' and the bands'): hide the panes that stop showing, show or
/// hide the container, and keep how many show.
unsafe fn write_tick(cache: &mut OrbPanes, ticks: [Option<orbs::PaneTick>; 2]) {
    use crate::model::panes::{BANDS, CAPS};
    use crate::runtime::ui::pane;
    let mut container = None;
    for (pool, (base, size)) in [(0, CAPS), (CAPS, BANDS)].into_iter().enumerate() {
        let Some(tick) = ticks[pool] else { continue };
        for k in tick.hide.0..tick.hide.1.min(size) {
            let target = cache.panes[base + k] as *mut skyline::nn::ui2d::Pane;
            if !target.is_null() {
                pane::set_visible(target, false);
            }
        }
        container = Some(container == Some(true) || tick.container);
        cache.shown[pool] = tick.shown;
    }
    if let (Some(show), true) = (container, cache.container != 0) {
        pane::set_visible(cache.container as *mut skyline::nn::ui2d::Pane, show);
    }
}

/// Spheres held by every fighter together (the per-frame pass skips everything when this is 0 and the setting is Off).
static HELD: AtomicUsize = AtomicUsize::new(0);
/// Bumped when a save state was loaded: every fighter's set kills its spheres on its next pass.
static RESTORE_EPOCH: AtomicU32 = AtomicU32::new(0);

/// A save state finished loading (package 3's restore completion calls this; no game call here).
pub fn on_state_restored() {
    RESTORE_EPOCH.fetch_add(1, Ordering::AcqRel);
    super::lockon::EGG_OBSERVATION.forget_missed();
    expire_trace_receipts();
}

/// The game initialised this fighter object again (the reset hub's on-init wrapper calls this): its records are dropped without a
/// game call, since its effect module may hand out the same numbers again; the game ends the old spheres with their status.
pub fn forget_fighter(fighter: usize) {
    if fighter == 0 {
        return;
    }
    // SAFETY: a field read of the fighter object the game just initialised.
    let accessor = unsafe { natives::fighter_accessor(fighter) };
    if accessor == 0 {
        return;
    }
    // SAFETY: this accessor belongs to the fighter the game just initialized.
    let id = unsafe { (*(accessor as *const smash::app::BattleObjectModuleAccessor)).battle_object_id };
    FIGHTER_GENERATIONS.retire(id);
    super::lockon::EGG_OBSERVATION.forget_missed();
}

/// One raw game-memory read for `hitbox::GameHurt` (the per-frame pass's hurt reader, route B; the diag census uses the
/// same read). The reader type-checks every pointer it dereferences before it calls this: a null or misaligned address or
/// pointer is refused there (Eden answers 0 for an unmapped read, so a missing check would not show there).
fn mem_load(at: usize, out: &mut [u8]) {
    // SAFETY: the reader runs only inside the installed feature's pass for a live fighter, on the game thread, and only
    // while the setting is On (`frame` constructs it behind `enabled`); every address the reader passes was type-checked
    // first (`model::hitbox::GameHurt`), and the read writes nothing but `out`.
    unsafe { std::ptr::copy_nonoverlapping(at as *const u8, out.as_mut_ptr(), out.len()) };
}

pub(crate) struct GameAttacks(pub(crate) usize);

impl hitbox::AttackReader for GameAttacks {
    fn active(&mut self, slot: i32) -> bool {
        // SAFETY: the current fighter's pass, after the feature's closure passed.
        unsafe { natives::attack_is_attack(self.0, slot) }
    }

    fn data(&mut self, slot: i32) -> usize {
        // SAFETY: as above; only an active AttackModule slot is queried.
        unsafe { natives::attack_data(self.0, slot) }
    }

    fn motion(&mut self) -> f32 {
        // SAFETY: as above.
        unsafe { natives::motion_frame(self.0) }
    }

    fn read_u64(&mut self, at: usize) -> u64 {
        // SAFETY: the planner reads only the guarded AttackData node field.
        unsafe { (at as *const u64).read() }
    }

    fn read_f32(&mut self, at: usize) -> f32 {
        // SAFETY: the planner reads only the guarded AttackData shape fields.
        unsafe { (at as *const f32).read() }
    }
}

/// Articles tracked by animation commands and active items. The post-update overlay pass samples their world shapes.
static ARTICLES: Mutex<orbs::Articles> = Mutex::new(orbs::Articles::new());
/// The command hooks' handoff, made by `install`.
static COMMANDS: std::sync::OnceLock<Handoff> = std::sync::OnceLock::new();
/// An Off transition clears tracked articles even when no fighter orbs are held.
static CLEAR_ARTICLES: AtomicBool = AtomicBool::new(false);

/// Each tracked article's live attack slots as its own orbs, placed on its bones, and with *Windboxes* ticked its wind areas; an
/// article that is gone (its id inactive or now another object's), or whose attack, grab and wind ended, is forgotten.
/// `sv_battle_object` as `cpu_pilot` uses it.
unsafe fn draw_articles(
    origin: scene::Session,
    board: &mut Board,
    articles: &mut orbs::Articles,
    owners: &[usize],
    #[cfg(feature = "diag")] article_signatures: &mut [(u32, u64); 8],
) -> u32 {
    if scene::receipt() != Some(origin) { return 0; }
    articles.clear_evicted(board);
    let hide = super::hide_cpu::draw_hide(Some(origin));
    let wind = shown(legend::WINDBOXES);
    let hurt = shown(legend::ARTICLE_HURTBOXES) && matches!(scene::current(), Some(Scene::Training));
    let (mut dropped, mut budget) = (0, hitbox::ARTICLE_HURT_BATCH);
    let mut hurts = [Sphere::NONE; hitbox::ARTICLE_HURT_LIMIT];
    let mut areas = [legend::WindArea::NONE; legend::area::MAX_AREAS];
    // A thrown item (a bomb, a turnip) runs no `ATTACK`: an active item with a live attack slot, or with Windboxes ticked an
    // enabled wind area, is tracked as an article (`legend::tracks_item`). The list holds this frame's active items; a tracked one
    // is checked again on every later pass (below).
    let manager = state_natives::item_manager();
    let count = match manager {
        0 => 0,
        m => state_natives::item_active_count(m).min(16),
    };
    let items = (0..count).map(|i| state_natives::item_active(manager, i)).filter(|&item| item != 0).map(|item| state_natives::item_object_id(item));
    let instances = owners.iter().flat_map(|&owner| {
        hitbox::article_instances(hurt, move |kind, ordinal| state_natives::article_get_from_no(owner, kind, ordinal))
    }).map(|article| state_natives::article_object_id(article));
    // The lock-on helpers are never drawn: a target's hurtbox is its picture disc (`orbs::target_hurt_orbs`).
    for id in items.chain(instances).filter(|&id| state_natives::object_is_active(id) && !super::lockon::is_helper(id)) {
        let key = smash::app::sv_battle_object::module_accessor(id) as usize;
        if key == 0 {
            continue;
        }
        let live_slot = hitbox::live_slot(&mut GameAttacks(key)).is_some();
        let found = if wind && !live_slot { object_wind_areas(key, &mut areas) } else { 0 };
        if legend::tracks_item(live_slot, found) {
            #[cfg(feature = "diag")]
            stats::item(articles, id, key);
            let _ = articles.track(id, key, Some(board), true);
        }
        if hurt && !articles.tracked().contains(&(id, key)) {
            let (mut len, mut cap) = (0, hurts.len());
            let mut reader = hitbox::GameHurt { accessor: key, load: mem_load };
            let cut = hitbox::want_article_hurt(&mut reader, &mut hurts, &mut len, false, &mut cap);
            #[cfg(feature = "diag")]
            stats::article_hurt(id, key, len, cut);
            if len != 0 && articles.track(id, key, Some(board), false).is_none() { dropped += cut + len as u32; }
        }
    }
    for (id, key) in articles.tracked().into_iter().filter(|t| t.0 != 0) {
        if scene::receipt() != Some(origin) { return dropped; }
        let live = article_is_current(origin, id, key);
        // `key` is the live article's accessor (checked above); the natives check their own grants. Tracked: its set.
        let Some((set, attacking)) = articles.track(id, key, Some(board), false) else { continue };
        let place = |s: &Sphere| sphere_world_position(key, s);
        // Only a live article is read: its areas, its facing and its status (`legend::keeps_article` inside the pass).
        let kept = live && {
            let found = if wind { object_wind_areas(key, &mut areas) } else { 0 };
            #[cfg(feature = "diag")]
            stats::object(article_signatures, id, key, &areas[..found]);
            let mut len = 0;
            if hurt {
                let mut reader = hitbox::GameHurt { accessor: key, load: mem_load };
                let cut = hitbox::want_article_hurt(&mut reader, &mut hurts, &mut len, true, &mut budget);
                dropped += cut;
                #[cfg(feature = "diag")]
                stats::article_hurt(id, key, len, cut);
            }
            let read_owner = || sample_article_owner(origin, id, key, || hide.owner(|| natives::team_owner_id(key)));
            let extras = orbs::Extras {
                lr: shown(legend::ANGLES).then(|| natives::lr(key)),
                areas: &areas[..found],
                hurt: &hurts[..len],
                owner: Some(&read_owner),
            };
            let kept = orbs::article_pass(board, set, (id, key), natives::status_kind(key), &mut GameAttacks(key), place, extras);
            *attacking = found != 0 || set.spheres().any(|s| s.key >> 24 != hitbox::KIND_ARTICLE_HURT);
            kept
        };
        if !kept {
            articles.forget(id, board);
        }
    }
    articles.settle();
    board.finish_articles(hide.generation());
    dropped
}

unsafe fn article_is_current(origin: scene::Session, id: u32, key: usize) -> bool {
    key != 0 && scene::receipt() == Some(origin) && state_natives::object_is_active(id)
        && scene::receipt() == Some(origin) && smash::app::sv_battle_object::module_accessor(id) as usize == key
        && scene::receipt() == Some(origin)
}

unsafe fn sample_article_owner(origin: scene::Session, id: u32, key: usize, read: impl FnOnce() -> Option<u32>) -> orbs::ArticleOwner {
    orbs::live_owner_id(|| article_is_current(origin, id, key), || matches!(id >> 28, 1 | 4).then(read).flatten(),
        |owner| state_natives::object_is_active(owner))
}

/// The input grader only consumes positive ownership; an absent owner or a revoked sample gives it no fighter.
pub(crate) unsafe fn article_owner(origin: scene::Session, id: u32, key: usize) -> Option<u32> {
    match sample_article_owner(origin, id, key, || natives::team_owner_id(key)) {
        orbs::ArticleOwner::Live(owner) => owner,
        orbs::ArticleOwner::Departed => None,
    }
}

/// *Frame data colours* (spots-3): what this fighter's hitboxes launch, by which they rank: its own damage multiplier (the smash charge) and
/// the other practice fighter as it is now (Player 1's hitboxes against the primary CPU, any other fighter's against Player 1); a standard
/// target (weight 100, 0%) when there is none.
unsafe fn fighter_launch(accessor: usize) -> crate::model::spots::Launch {
    let p1 = natives::module_accessor(0);
    let target = if p1 == Some(accessor) { natives::module_accessor(i32::from(crate::runtime::features::cpu::primary_entry_now())) } else { p1 };
    let mul = natives::attack_power_mul(accessor);
    let standard = crate::model::spots::Launch::STANDARD;
    match target.filter(|&t| t != accessor) {
        Some(t) => crate::model::spots::Launch { mul, percent: natives::damage(t, 0), weight: natives::weight(t), ..standard },
        None => crate::model::spots::Launch { mul, ..standard },
    }
}

// ---- the per-frame pass ---------------------------------------------------------------------------------------------

/// The early fighter pass retains the gameplay work. Only the live object identity crosses into the overlay sample.
///
/// # Safety
/// `fighter` is the fighter object the game just ran a frame of.
pub unsafe fn frame(fighter: usize, origin: Option<scene::Session>, kept_cursor: &mut Option<usize>) {
    if !INSTALLED.load(Ordering::Acquire) {
        return;
    }
    let _scope = HookScope::enter_hook(HookId::HitboxFrame);
    let Some(origin) = origin.filter(|s| scene::receipt() == Some(*s)) else { return };
    let accessor = natives::fighter_accessor(fighter);
    if accessor == 0 { return; }
    let Some(life) = FIGHTER_GENERATIONS.stamp(natives::battle_object_id(accessor)) else { return };
    let queued = QueuedFighter { origin, life, accessor, trace_epoch: trace_receipt_epoch() };
    let collision = CollisionFighter { origin, accessor, life };
    super::egg_zone::frame(fighter);
    if scene::receipt() != Some(origin) || !FIGHTER_GENERATIONS.is_current(life) { return; }
    eggs_pass(fighter, collision, kept_cursor);
    if !scene::PRACTICE.owns(origin) || !FIGHTER_GENERATIONS.is_current(life) { return; }
    #[cfg(feature = "diag")]
    if trace_needed() && natives::module_accessor(0) == Some(accessor) && trace_source(accessor).is_some() {
        trace_phase_begin(accessor, "fighter");
        let (body_complete, projectile_complete) = visit_trace_slots(
            accessor, true, &|| queued.trace_player_live(), |hit, frame| trace_log("fighter", hit.object, hit.key, true, frame),
        );
        trace_phase_end("fighter", body_complete && projectile_complete);
    }
    if !scene::PRACTICE.owns(origin) || !FIGHTER_GENERATIONS.is_current(life) { return; }
    if let Some(mut fighters) = FIGHTERS.try_lock() {
        let object = Some(queued);
        if !fighters.contains(&object) {
            if let Some(slot) = fighters.iter_mut().find(|slot| slot.is_none()) {
                *slot = object;
            }
        }
    }
    if !super::edge_juggle::may_request_player_height() {
        return;
    }
    if let Some(attempt) = super::edge_juggle::player_height_request(accessor) {
        let height = if SETTING.load(Ordering::Acquire) && shown(legend::HURTBOXES) {
            perfect_visualizer_height(attempt.player())
        } else {
            perfect_player_height(&attempt)
        };
        attempt.record_height(height);
    }
}

/// Keep the Perfect recovery measurement on its original fighter phase, including the visualizer's shape policy.
unsafe fn perfect_visualizer_height(player: usize) -> Option<f32> {
    if !visualizes(player) || !ensure_ready() {
        return None;
    }
    let status = natives::status_kind(player);
    let facts = FrameFacts { visualizes: true, enabled: true, status, ids: status_ids() };
    if facts.ids.shielding(status) {
        return None;
    }
    let mut wants = [Sphere::NONE; hitbox::WANT_SCRATCH];
    let mut len = 0;
    if facts.draws_attacks() {
        hitbox::want_hits(&mut GameAttacks(player), &mut wants, &mut len, true);
    }
    hitbox::want_hurt(&mut hitbox::GameHurt { accessor: player, load: mem_load }, &mut wants, &mut len, true, hitbox::KIND_HURT);
    drawn_player_height(player, &wants[..len])
}

/// The one game-thread sampling point for combat geometry and the practice discs.
/// The HUD projects the completed sample with the current camera.
unsafe fn sample_overlay(origin: Option<scene::Session>) {
    if scene::receipt() != origin { return; }
    if !INSTALLED.load(Ordering::Acquire) {
        return;
    }
    apply_commands();
    let Some(mut fighters) = FIGHTERS.try_lock() else { return };
    if fighters[0].is_none() {
        // A paused simulation has no new fighter pose to publish.
        return;
    }
    let queued = std::mem::take(&mut *fighters);
    drop(fighters);
    sample_target_trace(&queued, origin);
    let sample_id = SAMPLE.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
    let Some(mut sample) = BOARD.try_lock() else { return };
    let Some(mut store) = STORE.try_lock() else { return };
    let Some(mut articles) = ARTICLES.try_lock() else { return };
    drain_commands(&mut store, &mut articles, None);
    store.table.forget_retired(&FIGHTER_GENERATIONS);
    let OverlaySample { board, scene: sampled_scene, pictures, anchors, quiz_head, setup_tick } = &mut *sample;
    *setup_tick = simulation_tick();
    board.begin_frame(sample_id);
    *sampled_scene = scene::current();
    let active = sampled_scene.is_some();
    anchors.fill(None);
    *quiz_head = None;
    let quiz_player = origin.filter(|_| active && hitbox_choice::quiz_pin() && egg_keys_needed())
        .and_then(|_| natives::module_accessor(0));
    let enabled = active && SETTING.load(Ordering::Acquire);
    if CLEAR_ARTICLES.swap(false, Ordering::AcqRel) {
        articles.forget_all(Some(board));
    }
    let mut owners = [0; hitbox::FIGHTER_SETS];
    let mut owner_count = 0;
    for (slot, object) in queued.into_iter().enumerate() {
        let Some(QueuedFighter { life, accessor, origin, .. }) = object else { continue };
        if !FIGHTER_GENERATIONS.is_current(life) || !scene::PRACTICE.owns(origin) { continue; }
        let id = life.id;
        if !state_natives::object_is_active(id)
            || smash::app::sv_battle_object::module_accessor(id) as usize != accessor
        {
            continue;
        }
        let drawable = active && visualizes(accessor);
        if Some(accessor) == quiz_player {
            let actor = CollisionFighter { origin, accessor, life };
            *quiz_head = collision_joint(accessor, hash40("head"), &[0.0; 3], &|| actor.collision_live())
                .filter(|p| p.iter().all(|v| v.is_finite()))
                .map(|world| (origin, EGG_GENERATION.load(Ordering::Acquire), life, world));
        }
        if drawable {
            anchors[slot] = natives::joint_position(accessor, hash40("top"), &[0.0; 3])
                .filter(|point| point.iter().all(|x| x.is_finite()))
                .map(|world| (life, world));
        }
        let held = store.table.find_life(accessor, life).filter(|&i| !store.table.sets[i].is_empty());
        if !enabled && held.is_none() {
            continue;
        }
        if !drawable || !ensure_ready() {
            if let Some(i) = held {
                clear_set(&mut store, board, i, accessor);
            }
            continue;
        }
        if enabled {
            owners[owner_count] = accessor;
            owner_count += 1;
        }
        sample_fighter(&mut store, board, accessor, life, enabled);
    }
    if let Some(owner) = origin.filter(|s| owner_count != 0 && scene::receipt() == Some(*s)) {
        let _ = draw_articles(
            owner,
            board,
            &mut articles,
            &owners[..owner_count],
            #[cfg(feature = "diag")]
            &mut store.article_signatures,
        );
    }
    HELD.store(store.table.held_spheres(), Ordering::Relaxed);
    *pictures = if active {
        let eggs = RUN.try_lock().map_or([None; 3], |state| state.run.pictures());
        (eggs, btt::overlay_pictures(#[cfg(feature = "diag")] sample_id))
    } else {
        ([None; 3], btt::TargetPictures::EMPTY)
    };
    drop(sample);
    drain_commands(&mut store, &mut articles, Some(sample_id));
}

unsafe fn sample_fighter(store: &mut Store, board: &mut Board, accessor: usize, life: FighterLife, enabled: bool) {
    let ids = status_ids();
    let status = if enabled { natives::status_kind(accessor) } else { 0 };
    #[cfg(feature = "diag")]
    stats::frame_begin();
    let facts = FrameFacts { visualizes: true, enabled, status, ids };
    let i = store.table.index_for(accessor, life);
    let epoch = RESTORE_EPOCH.load(Ordering::Acquire);
    let mut counts = Counts::default();
    if store.seen_epoch[i] != epoch {
        // A save state was loaded since this fighter's last pass: its spheres go and come back from the restored state.
        store.seen_epoch[i] = epoch;
        counts = clear_set(store, board, i, accessor);
    }
    let Store { table, wants, .. } = store;
    let set = &mut table.sets[i];
    if enabled {
        set.launch = fighter_launch(accessor);
    }
    // The current pose is available to every shape through the same joint transform.
    let mut hurt = (enabled && shown(legend::HURTBOXES)).then(|| hitbox::GameHurt { accessor, load: mem_load });
    let hurt: Option<&mut dyn hitbox::HurtboxReader> = hurt.as_mut().map(|h| h as _);
    let (c, len) = hitbox::reconcile_frame(set, facts, wants, &mut GameAttacks(accessor), hurt, &mut OrbSink { status });
    // Wind areas (Windboxes ticked): pushes that are not hitboxes, read from the fighter's AreaModule.
    let mut areas = [legend::WindArea::NONE; legend::area::MAX_AREAS];
    let found = if enabled && shown(legend::WINDBOXES) { object_wind_areas(accessor, &mut areas) } else { 0 };
    let placed = publish_orbs(board, accessor, life, set, &areas[..found]);
    #[cfg(feature = "diag")]
    let (hits, hurts) = {
        let hits = wants[..len].iter().filter(|s| s.key >> 24 != hitbox::KIND_HURT).count() as u32;
        (hits, len as u32 - hits)
    };
    #[cfg(feature = "diag")]
    let grabs = set.spheres().filter(|s| s.key >> 24 == hitbox::KIND_GRAB).count() as u32;
    #[cfg(feature = "diag")]
    stats::wanted(hits, hurts);
    let held_now = set.len();
    counts.kept += c.kept;
    counts.spawned += c.spawned;
    counts.killed += c.killed;
    counts.ended += c.ended;
    counts.failed += c.failed;
    counts.dropped += c.dropped;
    #[cfg(feature = "diag")]
    stats::orbs_pass(i, placed as u32, [hits, hurts, grabs], status);
    #[cfg(not(feature = "diag"))]
    let _ = placed;
    // The diag hurt census (decision HB1): a second HitModule read per fighter per frame over the pass's own read,
    // for the census line's parts/first-pass/cost fields; no sphere is requested by the census itself, and the
    // shipped build has no census at all (the module notes).
    #[cfg(feature = "diag")]
    if enabled {
        stats::hurt_census(&mut store.census, accessor);
    }
    #[cfg(feature = "diag")]
    stats::frame_end(facts.draws_attacks(), counts, held_now as u32, HELD.load(Ordering::Relaxed) as u32);
    #[cfg(not(feature = "diag"))]
    let _ = (counts, held_now, len);
}

// ---- the hooks --------------------------------------------------------------------------------------------------------

/// The Lua stack value of argument `index` (1-based) of the command running on `lua`, read as the command code reads it.
unsafe fn lua_cell(lua: usize, index: usize) -> Cell {
    let frame = ((lua + layout::LUA_FRAME) as *const usize).read() as *const usize;
    if frame.is_null() {
        return Cell::NIL;
    }
    let base = frame.read();
    let top = ((lua + layout::LUA_TOP) as *const usize).read();
    hitbox::stack_cell(base, top, index, |slot| Cell { raw: (slot as *const u64).read(), tag: ((slot + layout::TAG_FIELD) as *const u32).read() })
}

/// What phase 8 does after a waiting command was applied.
fn applied(record: &Record, did: orbs::Applied, published: Option<u32>) {
    match did {
        orbs::Applied::Rebound(Some((c, held))) => {
            HELD.store(held, Ordering::Relaxed);
            if let (Record::Rebound { key, life }, Some(frame)) = (*record, published) {
                clear_board(key, life, frame);
            }
            #[cfg(feature = "diag")]
            stats::rebound_cleared(c.killed);
            #[cfg(not(feature = "diag"))]
            let _ = c;
        }
        orbs::Applied::Grab(Some(made)) => {
            #[cfg(feature = "diag")]
            if let Record::Grab { life, shape, .. } = *record {
                stats::command(true, life.is_some(), shape.id, shape.joint, shape.size, shape.b.is_some(), made);
            }
            #[cfg(not(feature = "diag"))]
            let _ = (record, made);
        }
        _ => {}
    }
}

fn handed(put: Put) {
    #[cfg(feature = "diag")]
    stats::handed(put);
    #[cfg(not(feature = "diag"))]
    let _ = put;
}

/// Phase 8 applies the sets' waiting commands since its last pass.
fn apply_commands() {
    let (Some(mut store), Some(mut articles)) = (STORE.try_lock(), ARTICLES.try_lock()) else { return };
    drain_commands(&mut store, &mut articles, None);
}

/// Apply a batch under the caller's guards, optionally clearing a newly published board.
fn drain_commands(store: &mut Store, articles: &mut orbs::Articles, published: Option<u32>) {
    let count = orbs::apply_fighters(&mut store.table, &FIGHTER_GENERATIONS, &mut |record, did| applied(record, did, published))
        + articles.apply_grabs(&mut |record, did| applied(record, did, None));
    #[cfg(feature = "diag")]
    stats::drained(count);
    #[cfg(not(feature = "diag"))]
    let _ = count;
}

/// Fighter attacks are read from active slots in the post-update pass. A grab is queued with its command status,
/// and an article is tracked by its battle-object id.
unsafe fn animation_command(lua: usize, indices: Indices, grab: bool) {
    let _scope = HookScope::enter_hook(if grab { HookId::HitboxCatch } else { HookId::HitboxAttack });
    if lua == 0 || !SETTING.load(Ordering::Acquire) || !ensure_ready() {
        return;
    }
    let accessor = natives::lua_accessor(lua);
    if accessor == 0 || !hitbox::draw_on_command(true, visualizes(accessor)) {
        return;
    }
    // A fighter's hitbox is not taken from the command: the fighter's pass reads its attack slots. A grab box waits in its
    // set with the status its command ran in, an article's (Olimar's Pikmin) in the article's (`draw_articles`).
    let fighter = natives::is_fighter(accessor);
    if fighter && !grab {
        return;
    }
    let id = (*(accessor as *const smash::app::BattleObjectModuleAccessor)).battle_object_id;
    let life = fighter.then(|| FIGHTER_GENERATIONS.stamp(id)).flatten();
    let Some(shape) = hitbox::parse(indices, |i| lua_cell(lua, i)) else { return };
    let status = natives::status_kind(accessor);
    if fighter && life.is_none() { return; }
    let Some(link) = COMMANDS.get() else { return };
    let put = match life {
        Some(life) if !FIGHTER_GENERATIONS.is_current(life) => return,
        Some(life) => link.catch_command(accessor, life, shape, status),
        None => link.article_command(id, accessor, grab.then_some((shape, status))),
    };
    handed(put);
    #[cfg(feature = "diag")]
    if life.is_none() && !grab {
        stats::command(false, false, shape.id, shape.joint, shape.size, shape.b.is_some(), 0);
    }
}

/// `sv_animcmd::ATTACK`: the plugin part first, then the game's own command.
#[skyline::hook(offset = sites_hitbox::HITBOX_ATTACK_OFFSET)]
pub unsafe fn hitbox_attack_hook(lua_state: usize) {
    let trace = trace_write(lua_state);
    animation_command(lua_state, hitbox::ATTACK, false);
    call_original!(lua_state);
    if let Some((source, key, frame)) = trace {
        record_trace_write(source, key, frame);
    }
}

/// `sv_animcmd::CATCH`: the plugin part first, then the game's own command.
#[skyline::hook(offset = sites_hitbox::HITBOX_CATCH_OFFSET)]
pub unsafe fn hitbox_catch_hook(lua_state: usize) {
    animation_command(lua_state, hitbox::CATCH, true);
    call_original!(lua_state)
}

/// The plugin part of a wind-area command (rc.14 wind-articles): an article the practice visualizes that adds a wind area (Zelda's
/// Triforce of Wisdom, Hero's Bang and Kaboom, a Final Smash's black hole) is tracked by its battle-object id, as an ATTACK's is, so
/// `draw_articles` reads its own AreaModule. A fighter's areas are read by its own pass (`legend::wind_tracks`).
unsafe fn wind_command(lua: usize) {
    let _scope = HookScope::enter_hook(HookId::HitboxWind);
    let (enabled, windboxes) = (SETTING.load(Ordering::Acquire), shown(legend::WINDBOXES));
    if lua == 0 || !enabled || !windboxes || !ensure_ready() {
        return;
    }
    let accessor = natives::lua_accessor(lua);
    if accessor == 0 {
        return;
    }
    let fighter = natives::is_fighter(accessor);
    if !legend::wind_tracks(enabled, windboxes, fighter, !fighter && visualizes(accessor)) {
        return;
    }
    let id = (*(accessor as *const smash::app::BattleObjectModuleAccessor)).battle_object_id;
    if let Some(link) = COMMANDS.get() {
        handed(link.article_command(id, accessor, None));
    }
}

/// `sv_animcmd::AREA_WIND_2ND` (a box): the plugin part first, then the game's own command.
#[skyline::hook(offset = sites_hitbox::AREA_WIND_OFFSET)]
pub unsafe fn hitbox_area_wind_hook(lua_state: usize) {
    wind_command(lua_state);
    call_original!(lua_state)
}

/// `sv_animcmd::AREA_WIND_2ND_arg10` (a box): the plugin part first, then the game's own command.
#[skyline::hook(offset = sites_hitbox::AREA_WIND_ARG10_OFFSET)]
pub unsafe fn hitbox_area_wind_arg10_hook(lua_state: usize) {
    wind_command(lua_state);
    call_original!(lua_state)
}

/// `sv_animcmd::AREA_WIND_2ND_RAD` (a circle): the plugin part first, then the game's own command.
#[skyline::hook(offset = sites_hitbox::AREA_WIND_RAD_OFFSET)]
pub unsafe fn hitbox_area_wind_rad_hook(lua_state: usize) {
    wind_command(lua_state);
    call_original!(lua_state)
}

/// `sv_animcmd::AREA_WIND_2ND_RAD_arg9` (a circle): the plugin part first, then the game's own command.
#[skyline::hook(offset = sites_hitbox::AREA_WIND_RAD_ARG9_OFFSET)]
pub unsafe fn hitbox_area_wind_rad_arg9_hook(lua_state: usize) {
    wind_command(lua_state);
    call_original!(lua_state)
}

/// `GrabModule::set_rebound`: a grab ended when the rebound is cleared; the fighter's spheres go (by their own handles) unless it
/// shields, and its next pass brings back what still stands.
#[skyline::hook(offset = sites_hitbox::HITBOX_REBOUND_OFFSET)]
pub unsafe fn hitbox_rebound_hook(accessor: usize, rebound: bool) {
    call_original!(accessor, rebound);
    let _scope = HookScope::enter_hook(HookId::HitboxRebound);
    if rebound || accessor == 0 || !SETTING.load(Ordering::Acquire) || !ensure_ready() || !visualizes(accessor) {
        return;
    }
    let id = (*(accessor as *const smash::app::BattleObjectModuleAccessor)).battle_object_id;
    let Some(life) = FIGHTER_GENERATIONS.stamp(id) else { return };
    let shielding = status_ids().shielding(natives::status_kind(accessor));
    if hitbox::kill_on_rebound(rebound, true, true, shielding) {
        let frame = SAMPLE.load(Ordering::Acquire);
        if FIGHTER_GENERATIONS.is_current(life) {
            if let Some(link) = COMMANDS.get() {
                handed(link.rebound_command(accessor, life));
            }
            clear_board(accessor, life, frame);
        }
    }
}

/// BattleObjectManager's last simulation phase updates the live object models before sampling.
#[skyline::hook(offset = sites_hitbox::OVERLAY_PROCESS_END_OFFSET)]
unsafe fn overlay_process_end_hook(context: usize) {
    let origin = scene::receipt();
    call_original!(context);
    let _scope = HookScope::enter_hook(HookId::HitboxFrame);
    sample_overlay(origin);
    if scene::current().is_some() {
        TRACE_TICK.fetch_add(1, Ordering::Relaxed);
    }
}

/// Number of rows of `sites_hitbox`.
pub const N: usize = sites_hitbox::SITES.len();

/// Compare every row of `sites_hitbox` (before anything is written: `set_rebound`'s window holds its neighbours' thunks, so no
/// write may precede the comparison).
pub fn check(poisoned: &dyn Fn(&str) -> bool) -> [GuardOutcome; N] {
    std::array::from_fn(|i| {
        let site = &sites_hitbox::SITES[i];
        if poisoned(site.name) {
            GuardOutcome::Foreign { first_diff: 0 }
        } else {
            site.outcome(&game::read_window(site.offset))
        }
    })
}

/// Install the overlay hooks after its full closure and the CPU frame wrapper pass their guards.
pub fn install(closure: bool) -> bool {
    let closure = closure && Handoff::new().is_some_and(|handoff| COMMANDS.set(handoff).is_ok())
        && COMMANDS.get().zip(STORE.try_lock()).zip(ARTICLES.try_lock()).map(|((link, mut store), mut articles)| {
            store.table.link(link);
            articles.link(link);
        }).is_some();
    if closure {
        TRACE_WRITES.get_or_init(|| Mutex::new(Writes::new()));
        BTT_PROJECTILES.get_or_init(|| Mutex::new(PostSimFrame::new()));
        skyline::install_hook!(hitbox_attack_hook);
        skyline::install_hook!(hitbox_catch_hook);
        skyline::install_hook!(hitbox_rebound_hook);
        skyline::install_hook!(hitbox_area_wind_hook);
        skyline::install_hook!(hitbox_area_wind_arg10_hook);
        skyline::install_hook!(hitbox_area_wind_rad_hook);
        skyline::install_hook!(hitbox_area_wind_rad_arg9_hook);
        skyline::install_hook!(overlay_process_end_hook);
    }
    set_installed(closure);
    closure
}

/// Record the visualizer and the separately installed spacing hook in the same install line.
pub fn reports(found: &[GuardOutcome; N], visualizer: bool, spacing: bool, helper: bool) -> [SiteReport; N] {
    std::array::from_fn(|i| {
        let site = &sites_hitbox::SITES[i];
        SiteReport { site: site.name, found: found[i], written: sites_hitbox::reported_write(site, found[i], visualizer, spacing, helper) }
    })
}

// ---- diag: the cost of the pass and the plugin's share of the effect pool -------------------------------------------------

/// Counters and one line per 600 passes (`[Hitbox] stats ...`), so the Eden rows read the cost per frame, the spheres the plugin
/// holds (its share of the game's effect pool), the requests the game refused, and what changed; the shipped build compiles all of
/// it away.
#[cfg(feature = "diag")]
mod stats {
    use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

    use crate::model::hitbox::{self, Counts};
    use crate::runtime::diag_log::diagnostic;

    static PASSES: AtomicU32 = AtomicU32::new(0);
    static WORK: AtomicU32 = AtomicU32::new(0);
    static WANT_HIT: AtomicU32 = AtomicU32::new(0);
    static WANT_HURT: AtomicU32 = AtomicU32::new(0);
    static KEPT: AtomicU32 = AtomicU32::new(0);
    static SPAWNED: AtomicU32 = AtomicU32::new(0);
    static KILLED: AtomicU32 = AtomicU32::new(0);
    static ENDED: AtomicU32 = AtomicU32::new(0);
    static FAILED: AtomicU32 = AtomicU32::new(0);
    static DROPPED: AtomicU32 = AtomicU32::new(0);
    static COMMANDS: AtomicU32 = AtomicU32::new(0);
    static HANDOFF_PEAK: AtomicU32 = AtomicU32::new(0);
    static HANDOFF_FULL: AtomicU32 = AtomicU32::new(0);
    static HANDOFF_EMPTY: AtomicU32 = AtomicU32::new(0);
    static MAX_HELD: AtomicU32 = AtomicU32::new(0);
    static TICKS: AtomicU64 = AtomicU64::new(0);
    static MAX_TICKS: AtomicU64 = AtomicU64::new(0);
    static START: AtomicU64 = AtomicU64::new(0);
    static LAST: AtomicU64 = AtomicU64::new(u64::MAX);
    static LAST_ARTICLE_HURT: [AtomicU64; 16] = [const { AtomicU64::new(u64::MAX) }; 16];
    const REPORT_EVERY: u32 = 600;

    fn now() -> u64 {
        // SAFETY: `GetSystemTick` has no preconditions.
        unsafe { skyline::nn::os::GetSystemTick() as u64 }
    }

    pub fn frame_begin() {
        START.store(now(), Ordering::Relaxed);
    }

    /// Native group evidence, including live objects with no enabled part; no additional read in release.
    pub fn article_hurt(id: u32, key: usize, drawn: usize, cut: u32) {
        use hitbox::HurtboxReader;
        let sig = (u64::from(id) << 32) | ((drawn as u64) << 16) | u64::from(cut.min(0xffff));
        if LAST_ARTICLE_HURT[(id >> 16) as usize % 16].swap(sig, Ordering::Relaxed) == sig { return; }
        let mut reader = hitbox::GameHurt { accessor: key, load: super::mem_load };
        let module = reader.module();
        let groups = if module == 0 { 0 } else { reader.read_usize(module + hitbox::layout::HIT_GROUPS) };
        let count = if groups == 0 { 0 } else { reader.read_i16(groups + hitbox::layout::HIT_GROUP_COUNT) };
        let enabled = hitbox::hurt_parts(&mut reader, false, |_, _, _| {});
        let kind = unsafe { super::natives::fighter_kind(key) };
        diagnostic(format_args!("[Hitbox] article hurt id={id:#x} kind={kind:?} accessor={key:#x} group=0 parts={count} enabled={enabled} endpoints={drawn} cut={cut}"));
    }

    pub fn wanted(hits: u32, hurts: u32) {
        WANT_HIT.fetch_add(hits, Ordering::Relaxed);
        WANT_HURT.fetch_add(hurts, Ordering::Relaxed);
    }

    pub fn frame_end(redraw: bool, c: Counts, held: u32, held_total: u32) {
        let ticks = now().wrapping_sub(START.load(Ordering::Relaxed));
        TICKS.fetch_add(ticks, Ordering::Relaxed);
        MAX_TICKS.fetch_max(ticks, Ordering::Relaxed);
        WORK.fetch_add(1, Ordering::Relaxed);
        KEPT.fetch_add(c.kept, Ordering::Relaxed);
        SPAWNED.fetch_add(c.spawned, Ordering::Relaxed);
        KILLED.fetch_add(c.killed, Ordering::Relaxed);
        ENDED.fetch_add(c.ended, Ordering::Relaxed);
        FAILED.fetch_add(c.failed, Ordering::Relaxed);
        DROPPED.fetch_add(c.dropped, Ordering::Relaxed);
        MAX_HELD.fetch_max(held_total, Ordering::Relaxed);
        // One line whenever this fighter's set changed (a sphere was requested, killed, ended or refused).
        let change = (u64::from(held) << 32) | u64::from(c.spawned + c.killed + c.ended + c.failed);
        if (c.spawned | c.killed | c.ended | c.failed) != 0 && LAST.swap(change, Ordering::Relaxed) != change {
            diagnostic(format_args!(
                "[Hitbox] pass held={held} held_total={held_total} kept={} spawned={} killed={} ended={} failed={} dropped={} sleep=false redraw={redraw}",
                c.kept, c.spawned, c.killed, c.ended, c.failed, c.dropped
            ));
        }
        let passes = PASSES.fetch_add(1, Ordering::Relaxed) + 1;
        if passes >= REPORT_EVERY {
            let take = |c: &AtomicU32| c.swap(0, Ordering::Relaxed);
            let passes = take(&PASSES).max(1);
            diagnostic(format_args!(
                "[Hitbox] stats passes={passes} with_work={} want_hit={} want_hurt={} kept={} spawned={} killed={} ended={} failed={} dropped={} held_max={} held_now={held_total} sleeps=0 restores=0 commands={} pass_ticks_avg={} pass_ticks_max={} heap_allocations={}",
                take(&WORK),
                take(&WANT_HIT),
                take(&WANT_HURT),
                take(&KEPT),
                take(&SPAWNED),
                take(&KILLED),
                take(&ENDED),
                take(&FAILED),
                take(&DROPPED),
                take(&MAX_HELD),
                take(&COMMANDS),
                TICKS.swap(0, Ordering::Relaxed) / u64::from(passes),
                MAX_TICKS.swap(0, Ordering::Relaxed),
                crate::runtime::alloc::hook_allocations()
            ));
            diagnostic(format_args!("[Hitbox] handoff peak={} full={} empty={} buffers={}",
                take(&HANDOFF_PEAK), take(&HANDOFF_FULL), take(&HANDOFF_EMPTY), crate::model::handoff::BUFFERS));
        }
    }

    pub fn handed(outcome: crate::model::handoff::Put) {
        match outcome {
            crate::model::handoff::Put::Stored => {}
            crate::model::handoff::Put::Full => { HANDOFF_FULL.fetch_add(1, Ordering::Relaxed); }
            crate::model::handoff::Put::NoBuffer => { HANDOFF_EMPTY.fetch_add(1, Ordering::Relaxed); }
        }
    }

    pub fn drained(count: usize) {
        HANDOFF_PEAK.fetch_max(count as u32, Ordering::Relaxed);
    }

    pub fn command(grab: bool, fighter: bool, id: i32, joint: u64, size: f32, extended: bool, made: u32) {
        COMMANDS.fetch_add(1, Ordering::Relaxed);
        crate::runtime::diag_log::enqueue_diagnostic(format_args!(
            "[Hitbox] command kind={} fighter={fighter} id={id} joint={joint:#x} size={size:.2} extended={extended} spheres={made}",
            if grab { "catch" } else { "attack" }
        ));
    }

    /// An item about to be tracked: its first live attack slot and that hitbox's size (once per item).
    pub fn item(articles: &super::orbs::Articles, id: u32, key: usize) {
        if articles.tracked().contains(&(id, key)) {
            return;
        }
        let mut g = super::GameAttacks(key);
        let slot = hitbox::live_slot(&mut g).unwrap_or(0);
        let at = hitbox::AttackReader::data(&mut g, slot) + hitbox::layout::SIZE;
        let size = hitbox::AttackReader::read_f32(&mut g, at);
        diagnostic(format_args!("[Hitbox] item tracked id={id:#x} slot={slot} size={size:.2}"));
    }

    /// rc.14 wind-articles probe (diag only): a tracked article's or item's live attack slots (the no-reaction byte, the knockback
    /// words, the damage) and its wind areas (shape, angle), one group of `[Legend] object` lines whenever they change. The Eden
    /// settle rows read them (Sheik's Burst Grenade, R.O.B.'s Gyro, items).
    pub(super) fn object(last: &mut [(u32, u64); 8], id: u32, key: usize, areas: &[crate::model::legend::WindArea]) {
        use crate::model::legend::{self, AreaShape};
        use hitbox::AttackReader;
        let fnv = |h: u64, v: u64| (h ^ v).wrapping_mul(0x0000_0100_0000_01b3);
        let mut g = super::GameAttacks(key);
        let mut slots = [(0i32, 0u8, [0i32; 3], 0f32); 8];
        let mut live = 0;
        let mut sig = fnv(0xcbf2_9ce4_8422_2325, u64::from(id));
        for slot in 0..hitbox::SLOTS {
            let data = if g.active(slot) { g.data(slot) } else { 0 };
            if data == 0 || live == slots.len() {
                continue;
            }
            let nr = g.read_u64(data + legend::NO_REACTION) as u8;
            let [a, b] = legend::KNOCKBACK_QUADS.map(|at| g.read_u64(data + at));
            let kb = [(a >> 32) as i32, b as i32, (b >> 32) as i32];
            let dmg = g.read_f32(data + hitbox::layout::POWER);
            slots[live] = (slot, nr, kb, dmg);
            live += 1;
            sig = [u64::from(slot as u32), u64::from(nr), a, b].into_iter().fold(sig, fnv);
        }
        for area in areas {
            let words = match area.shape {
                AreaShape::Box { min, max } => [min[0], min[1], max[0], max[1]],
                AreaShape::Circle { centre, radius } => [centre[0], centre[1], radius, 0.0],
            };
            sig = words.iter().chain(area.angle.iter()).fold(sig, |h, v| fnv(h, (*v as i32) as u32 as u64));
        }
        let i = last.iter().position(|e| e.0 == id).or_else(|| last.iter().position(|e| e.0 == 0)).unwrap_or(id as usize % 8);
        if last[i] == (id, sig) {
            return;
        }
        last[i] = (id, sig);
        // SAFETY: `key` is the live tracked object's accessor (draw_articles checked it this pass).
        let status = unsafe { super::natives::status_kind(key) };
        diagnostic(format_args!("[Legend] object id={id:#x} status={status} slots={live} areas={}", areas.len()));
        for (slot, nr, [g, f, b], dmg) in &slots[..live] {
            diagnostic(format_args!("[Legend] object id={id:#x} slot={slot} nr={nr} kb={g}/{f}/{b} dmg={dmg:.2}"));
        }
        for (k, area) in areas.iter().enumerate() {
            match area.shape {
                AreaShape::Box { min, max } => diagnostic(format_args!(
                    "[Legend] object id={id:#x} area={k} box=({:.1},{:.1})-({:.1},{:.1}) angle={:?}",
                    min[0], min[1], max[0], max[1], area.angle
                )),
                AreaShape::Circle { centre, radius } => diagnostic(format_args!(
                    "[Legend] object id={id:#x} area={k} circle=({:.1},{:.1}) r={radius:.1} angle={:?}",
                    centre[0], centre[1], area.angle
                )),
            }
        }
    }

    pub fn rebound_cleared(killed: u32) {
        crate::runtime::diag_log::enqueue_diagnostic(format_args!("[Hitbox] rebound cleared: killed={killed}"));
    }

    // ---- own orbs (decision HB-OWN-ORBS) ------------------------------------------------------------------------------

    static PASS_NO: AtomicU32 = AtomicU32::new(0);
    static LAST_ORB_PASS: [AtomicU64; hitbox::FIGHTER_SETS] = [const { AtomicU64::new(u64::MAX) }; hitbox::FIGHTER_SETS];
    static LAST_DRAWN: AtomicU64 = AtomicU64::new(u64::MAX);

    /// One fighter's (set `set`) pass: a line whenever its placed orbs, its wanted hit / hurt spheres, its held grab spheres
    /// or its status change.
    pub fn orbs_pass(set: usize, placed: u32, kinds: [u32; 3], status: i32) {
        let pass = PASS_NO.fetch_add(1, Ordering::Relaxed) + 1;
        let [hits, hurts, grabs] = kinds;
        let key = [u64::from(placed), u64::from(hits), u64::from(hurts), u64::from(grabs), u64::from(status as u32)]
            .iter()
            .fold(0xcbf2_9ce4_8422_2325u64, |h, v| (h ^ v).wrapping_mul(0x0000_0100_0000_01b3));
        if LAST_ORB_PASS[set % hitbox::FIGHTER_SETS].swap(key, Ordering::Relaxed) != key {
            diagnostic(format_args!(
                "[Hitbox] orbs pass set={set} placed={placed} hits={hits} hurts={hurts} grabs={grabs} status={status} pass={pass}"
            ));
        }
    }

    /// One layout tick's draw: a line whenever the number of orb panes shown changes, with the pass count it was drawn at.
    pub fn orbs_drawn(n: u32, over: u32) {
        let pass = PASS_NO.load(Ordering::Relaxed);
        let key = (u64::from(n) << 32) | u64::from(over);
        if LAST_DRAWN.swap(key, Ordering::Relaxed) != key {
            diagnostic(format_args!("[Hitbox] orbs drawn n={n} over={over} pass={pass}"));
        }
    }

    // ---- the hurt census (decision HB1) -------------------------------------------------------------------------------

    /// Census kinds tracked at once (eight distinct fighter kinds in a Training boot; a ninth takes the least
    /// recently used slot).
    const CENSUS_KINDS: usize = 8;

    /// One slot per fighter kind: the kind's open census window and its LRU clock.
    /// The sampler owns this state for the duration of the phase-8 pass.
    pub(super) struct CensusBook {
        kinds: [i32; CENSUS_KINDS],
        used: [u64; CENSUS_KINDS],
        clock: u64,
        states: [hitbox::HurtCensus; CENSUS_KINDS],
    }

    impl CensusBook {
        pub(super) const fn new() -> CensusBook {
            CensusBook { kinds: [i32::MIN; CENSUS_KINDS], used: [0; CENSUS_KINDS], clock: 0, states: [hitbox::HurtCensus::EMPTY; CENSUS_KINDS] }
        }

        fn slot_for(&mut self, kind: i32) -> &mut hitbox::HurtCensus {
            self.clock += 1;
            let i = match self.kinds.iter().position(|k| *k == kind) {
                Some(i) => i,
                None => {
                    let i = (0..CENSUS_KINDS).min_by_key(|&i| (self.kinds[i] != i32::MIN, self.used[i])).unwrap_or(0);
                    self.kinds[i] = kind;
                    self.states[i] = hitbox::HurtCensus::EMPTY;
                    i
                }
            };
            self.used[i] = self.clock;
            &mut self.states[i]
        }
    }

    /// The census read of one fighter's pass: the enabled parts and the spheres they want, the read's cost in
    /// ticks, one bounded line per fighter kind per `REPORT_EVERY` frames. No sphere is requested, nothing drawn.
    pub(super) fn hurt_census(book: &mut CensusBook, accessor: usize) {
        // SAFETY: the current fighter's pass, after the feature's closure passed; the native checks its own grant.
        let kind = unsafe { crate::runtime::game::natives::fighter_kind(accessor) }.unwrap_or(-1);
        let window = {
            let slot = book.slot_for(kind);
            let mut reader = hitbox::GameHurt { accessor, load: super::mem_load };
            let start = now();
            let mut spheres = 0usize;
            let parts = hitbox::hurt_parts(&mut reader, false, |_, shape, _| spheres += 1 + usize::from(shape.b.is_some()));
            slot.observe(parts, spheres, now().wrapping_sub(start));
            slot.window(REPORT_EVERY)
        };
        if let Some(window) = window {
            diagnostic(format_args!("[Hitbox] hurt census kind={kind} {window}"));
        }
    }

}

pub(crate) fn egg_rule() -> u8 { EGG_LIVE.load(Ordering::Acquire).to_le_bytes()[1] }

pub(super) fn end_eggs() {
    PROGRESS_STOP.store(u64::MAX, Ordering::Release);
    service_progress_control();
    EGG_START.store(false, Ordering::Release);
    EGG_ARMED.store(false, Ordering::Release);
    EGG_FINISHED.store(false, Ordering::Release);
    EGG_GENERATION.fetch_add(1, Ordering::AcqRel);
    EGG_POST_TARGET.fetch_add(2, Ordering::AcqRel);
}
