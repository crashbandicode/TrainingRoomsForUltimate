//! Shared attempt clock and scoring for Guard the Edge and Juggler (DESIGN v2).
use super::btt;
use super::crosshair::{Crosshair, Marks};
use super::panes::EGG_WHOLE;
use crate::model::practice_state::Fields;
use crate::model::stage_geometry as geometry;
use super::practice_games::{record_max, record_time, result_tick, Game};

#[path = "edge_juggle/perfect.rs"]
pub mod perfect;
#[path = "edge_juggle/picker.rs"]
pub mod picker;
#[path = "edge_juggle/trap.rs"]
pub mod trap;
#[path = "edge_juggle/zoom.rs"]
pub mod zoom;
#[path = "edge_juggle/saved.rs"]
pub mod saved;
#[cfg(test)]
#[path = "edge_juggle/saved_tests.rs"]
mod saved_tests;
#[cfg(test)]
#[path = "edge_juggle/crosshair_tests.rs"]
mod crosshair_tests;
#[cfg(test)]
#[path = "edge_juggle/offstage_tests.rs"]
mod offstage_tests;
#[cfg(test)]
#[path = "edge_juggle/trap_tests.rs"]
mod trap_tests;
#[cfg(test)]
#[path = "edge_juggle/spawn_tests.rs"]
mod spawn_tests;
#[cfg(test)]
#[path = "edge_juggle/spawn2_tests.rs"]
mod spawn2_tests;

const EDGE_TIMEOUT: u32 = 15 * 60;
const RESULT_FRAMES: u16 = 90;
pub const RETURN_FRAMES: u16 = 10 * 60;

/// The game teeters within 1.06 (0.86 + 0.1 + 0.1, GroundModule::is_ottotto) of the floor end it faces, moving
/// the fighter to 0.96; this inset stays outside that range. See docs/design/gj4-player-start.md.
pub const PLAYER_INSET: f32 = 1.25;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Drill {
    GuardEdge,
    Juggler,
    LedgeTrap,
}

impl Drill {
    pub const fn from_game(game: Game) -> Option<Self> {
        match game {
            Game::GuardEdge => Some(Self::GuardEdge),
            Game::Juggler => Some(Self::Juggler),
            Game::LedgeTrap => Some(Self::LedgeTrap),
            _ => None,
        }
    }

    pub const fn game(self) -> Game {
        match self {
            Self::GuardEdge => Game::GuardEdge,
            Self::Juggler => Game::Juggler,
            Self::LedgeTrap => Game::LedgeTrap,
        }
    }

    /// The Edge recovery start is already airborne, so only aerial jumps are restored. With the jumps `used`, the
    /// counter starts at the fighter's own `max` (its `jump_count_max`), so no midair jump is left.
    pub const fn placed_jump_count(self, used: bool, max: i32) -> i32 {
        match self {
            Self::GuardEdge if used && max > 1 => max,
            Self::GuardEdge | Self::LedgeTrap => 1,
            Self::Juggler => 0,
        }
    }

    pub const fn ready_frames(self) -> u16 {
        match self {
            Self::GuardEdge | Self::LedgeTrap => 60,
            Self::Juggler => 45,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reaction {
    FramePerfect,
    Human,
    Custom(u8),
}

impl Reaction {
    /// The custom row stores a zero-based index for 1–30 frames.
    pub fn from_settings(option: usize, frames_index: usize) -> Self {
        match option {
            0 => Self::FramePerfect,
            2 => Self::Custom((frames_index.min(29) + 1) as u8),
            _ => Self::Human,
        }
    }

    pub const fn frames(self) -> u8 {
        match self {
            Self::FramePerfect => 0,
            Self::Human => 12,
            Self::Custom(frames) => frames,
        }
    }
}

pub struct DifficultyRows {
    pub difficulty: &'static str,
    pub reaction: &'static str,
    pub frames: &'static str,
}

pub const EDGE_ROWS: DifficultyRows = DifficultyRows {
    difficulty: "edge_difficulty",
    reaction: "edge_reaction",
    frames: "edge_reaction_frames",
};
pub const JUGGLE_ROWS: DifficultyRows = DifficultyRows {
    difficulty: "juggle_difficulty",
    reaction: "juggle_reaction",
    frames: "juggle_reaction_frames",
};
pub const TRAP_ROWS: DifficultyRows = DifficultyRows {
    difficulty: "trap_difficulty",
    reaction: "",
    frames: "",
};

impl Drill {
    pub const fn difficulty_rows(self) -> &'static DifficultyRows {
        match self {
            Self::GuardEdge => &EDGE_ROWS,
            Self::Juggler => &JUGGLE_ROWS,
            Self::LedgeTrap => &TRAP_ROWS,
        }
    }
}

pub fn reaction_rows(id: &str) -> Option<&'static DifficultyRows> {
    [&EDGE_ROWS, &JUGGLE_ROWS]
        .into_iter()
        .find(|rows| rows.reaction == id)
}

/// Training's pause-menu CPU selection. The native apply maps its menu value to a controller type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CpuBehavior {
    pub menu: u32,
    pub level: u32,
}

impl CpuBehavior {
    pub const fn stock(level: u8) -> Self {
        Self { menu: 2, level: (level - 1) as u32 }
    }

    pub fn control_type(self) -> Option<u8> {
        [1, 1, 0, 2, 5, 3, 0x19, 0x1a, 0x24].get(self.menu as usize).copied()
    }

    pub fn applied(self, entry: u8, ai: u8, operation_cpu: bool) -> bool {
        self.control_type().is_some_and(|control| {
            control == entry && control == ai && operation_cpu == (control != 0x24)
        })
    }

    /// The control type the drill sets itself with the pause menu closed: the wanted selection and the live fighter
    /// are both AI kinds (not Control) and the operator flag already says CPU, so the game's own apply would change
    /// only the type. `None`: the stock pause apply has to make the change.
    pub fn direct(self, entry: u8, ai: u8, operation_cpu: bool, menu: BehaviorMenu, pause: BehaviorPause) -> Option<u8> {
        let control = self.control_type()?;
        (operation_cpu && menu == BehaviorMenu::Closed && pause == BehaviorPause::Idle
            && ![control, entry, ai].contains(&0x24)).then_some(control)
    }
}

/// Save the selection once. Retain it through Stop until the game applies the restored selection.
#[derive(Default)]
pub struct BehaviorLease(Option<(usize, CpuBehavior)>);

impl BehaviorLease {
    pub const fn new() -> Self {
        Self(None)
    }

    pub fn held(&self) -> bool {
        self.0.is_some()
    }

    pub fn step(
        &mut self,
        level: Option<u8>,
        panel: usize,
        current: CpuBehavior,
        applied: bool,
    ) -> Option<CpuBehavior> {
        if self.0.is_some_and(|(owner, _)| owner != panel) {
            self.0 = None;
        }
        let desired = if let Some(level) = level {
            self.0.get_or_insert((panel, current));
            CpuBehavior::stock(level)
        } else {
            self.0?.1
        };
        if desired != current || !applied {
            return Some(desired);
        }
        if level.is_none() {
            self.0 = None;
        }
        None
    }
}

/// The waiting room has no pause panel: the first training partner's control type is the room's Training Partner
/// Behavior. Save the room's type, follow a fighter swap while the entry holds the drill's 0, and give it back at Stop.
#[derive(Default)]
pub struct PartnerLease(Option<(usize, u8)>);

impl PartnerLease {
    pub const fn new() -> Self { Self(None) }
    pub fn held(&self) -> bool { self.0.is_some() }

    /// The slot has no fighter this poll: the saved type stays while a drill runs or its borrowed fighter is still to go back.
    pub fn absent(&mut self, level: Option<u8>, swapping: bool) {
        if level.is_none() && !swapping {
            self.0 = None;
        }
    }

    /// `owner`: the partner's controller; `entry` and `ai`: its two live control types. The type to write now, if any.
    /// The saved type follows a fighter swap while the entry holds the drill's 0. Control (0x24) or non-CPU is never written.
    pub fn step(&mut self, level: Option<u8>, owner: usize, entry: u8, ai: u8, operation_cpu: bool) -> Option<u8> {
        if let Some((old, saved)) = self.0 {
            if old != owner {
                self.0 = (entry == 0).then_some((owner, saved));
            }
        }
        if !operation_cpu || entry == 0x24 || ai == 0x24 {
            return None;
        }
        if level.is_some() {
            match &mut self.0 {
                None => self.0 = Some((owner, entry)),
                Some((_, saved)) if entry != 0 => *saved = entry,
                Some(_) => {}
            }
            return (entry != 0 || ai != 0).then_some(0);
        }
        let (_, saved) = self.0?;
        if entry == saved && ai == saved {
            self.0 = None;
            return None;
        }
        Some(saved)
    }
}

/// The guarded Training HUD state used by the stock pause input handler.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BehaviorMenu {
    Closed,
    Transition,
    Open,
}

impl BehaviorMenu {
    pub fn from_stock(state: u32, pause_owner: bool) -> Self {
        match state {
            2 if !pause_owner => Self::Closed,
            5 => Self::Open,
            _ => Self::Transition,
        }
    }
}

/// Drive the native pause/resume once when a behavior requires the stock apply.
/// A pause opened by the player is never closed by the drill.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BehaviorPause {
    Idle,
    Opening,
    Closing,
}

impl BehaviorPause {
    pub fn pulse(&mut self, needs_stock: bool, menu: BehaviorMenu, quiet: bool) -> bool {
        match *self {
            Self::Idle if needs_stock && menu == BehaviorMenu::Closed && quiet => {
                *self = Self::Opening;
                true
            }
            Self::Opening if menu == BehaviorMenu::Open && quiet => {
                *self = Self::Closing;
                true
            }
            Self::Closing if menu == BehaviorMenu::Closed => {
                *self = Self::Idle;
                false
            }
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    ZoomWin,
    ZoomMiss,
    Secured,
    NotCountedKo,
    NoReturn,
    PlayerKo,
    RecoveredAtLedge,
    RecoveredOnStage,
    Unresolved,
    Landed,
    GrabbedLedge,
    KnockedOut,
    KeptOffKo,
    KeptOffTime,
    OnStage,
}

impl Outcome {
    const fn bridge_name(self) -> &'static str {
        match self {
            Self::ZoomWin => "zoom_win",
            Self::ZoomMiss => "zoom_miss",
            Self::Secured => "secured",
            Self::NotCountedKo => "not_counted_p1_ko",
            Self::NoReturn => "not_counted_no_return",
            Self::PlayerKo => "p1_ko",
            Self::RecoveredAtLedge => "recovered_at_ledge",
            Self::RecoveredOnStage => "recovered_on_stage",
            Self::Unresolved => "unresolved",
            Self::Landed => "landed",
            Self::GrabbedLedge => "grabbed_ledge",
            Self::KnockedOut => "knocked_out",
            Self::KeptOffKo => "kept_off_ko",
            Self::KeptOffTime => "kept_off_time",
            Self::OnStage => "on_stage",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Observation {
    pub dead_or_rebirthing: bool,
    pub grounded: bool,
    pub cliff_catch: bool,
    pub hit: bool,
    /// The CPU hangs on a ledge.
    pub hanging: bool,
    /// The CPU's x is within the floor run's ends.
    pub on_run: bool,
    /// Player 1 holds or throws the CPU.
    pub grabbed: bool,
    /// The CPU is in hitlag or hitstun.
    pub stunned: bool,
    /// The CPU is knocked down or tripped, until its getup ends.
    pub downed: bool,
    /// Player 1 stands on a floor or a platform, or holds a ledge.
    pub player_back: bool,
    /// Player 1 is KO'd: Dead, Standby or Rebirth.
    pub player_ko: bool,
}

/// Player 1 as the drill reads it around its start write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlacedPlayer {
    /// The game's own hit freeze.
    pub hit_freeze: bool,
    /// Standing idle, the status the start write asks for.
    pub wait: bool,
}

impl PlacedPlayer {
    /// A start write that finds Player 1 idle holds. One that finds it in a hit does not: a speed outlives the write
    /// and Player 1 slides off its point in Wait (docs/design/rc15-gte-wizard-start.md).
    pub const fn watch(self) -> bool {
        self.hit_freeze || !self.wait
    }

    /// On a frame between a watched start write and Ready: write the start again? Only while the hit still freezes
    /// Player 1 or it stands idle off its point; a status of its own is the player's. `spent` counts the rewrites of
    /// this attempt: at most one ready period of them, then the drill goes on as before.
    pub const fn rewrite(self, on_point: bool, drill: Drill, spent: u16) -> bool {
        spent < drill.ready_frames() && (self.hit_freeze || self.wait && !on_point)
    }

    /// One placement update between the start write and Ready. `watched` is, for a watched start, Player 1 as read on
    /// this update, whether it stands on its start (`None` when the floor under it could not be read), and the rewrites
    /// spent; `None` for a start that found it idle.
    /// Player 1 is judged on every update, also while the CPU is not in Fall yet. Returns (write the start again,
    /// start Ready): Ready starts on the first update with the CPU in Fall and nothing written.
    pub const fn before_ready(watched: Option<(Self, Option<bool>, u16)>, cpu_falling: bool, drill: Drill) -> (bool, bool) {
        let rewrite = match watched {
            // An unread floor shows no displacement: only a hit freeze is written again then.
            Some((player, on_start, spent)) => player.rewrite(
                match on_start {
                    Some(on_start) => on_start,
                    None => true,
                },
                drill,
                spent,
            ),
            None => false,
        };
        (rewrite, cpu_falling && !rewrite)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Place,
    Ready(u16),
    Live,
    Return(u16),
    Result(Outcome, u16),
    Done,
}

impl Phase {
    pub fn trap_live(self, drill: Drill) -> bool {
        drill == Drill::LedgeTrap && self == Self::Live
    }

    pub const fn card(self) -> &'static str {
        match self {
            Self::Return(_) => "KO · get back to the stage",
            Self::Result(result, _) => match result {
                Outcome::ZoomWin => "Win",
                Outcome::ZoomMiss => "Miss",
                Outcome::Secured => "Secured",
                Outcome::NotCountedKo => "Not counted · P1 KO",
                Outcome::NoReturn => "Not counted · no return",
                Outcome::PlayerKo => "P1 KO",
                Outcome::RecoveredAtLedge => "Recovered at the ledge",
                Outcome::RecoveredOnStage => "Recovered on stage",
                Outcome::Unresolved => "Unresolved",
                Outcome::Landed => "Landed",
                Outcome::GrabbedLedge => "Ledge",
                Outcome::KnockedOut => "KO",
                Outcome::KeptOffKo => "Kept off · KO",
                Outcome::KeptOffTime => "Kept off · time",
                Outcome::OnStage => "On stage",
            },
            Self::Done => "Set complete · L+R+A restarts",
            _ => "",
        }
    }

    /// Keep stock stick and buttons neutral until the attempt releases the CPU.
    pub fn held_pad(self, buttons: u32) -> Option<perfect::Correction> {
        matches!(self, Self::Place | Self::Ready(_) | Self::Return(_)).then_some(perfect::Correction {
            stick: Some([0.0, 0.0]),
            release: buttons & !perfect::FLICK_JUMP,
            ..perfect::Correction::default()
        })
    }
}

/// The game's answer for an object that has no kind, or no status, yet.
pub const NO_NATIVE_VALUE: i32 = -1;

/// Entry 1's object as a run meets it on one frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CpuObject {
    /// The object the run owns.
    Owned,
    /// A replacement the game made active before giving it a kind and a first status (the
    /// Aegis swap). A status request ends the current status and it has none, so nothing
    /// may be requested of it, and it is not a new CPU yet.
    Arriving,
    /// A replacement with a kind and a status.
    Replaced,
}

impl CpuObject {
    pub fn sighted(owned: bool, kind: i32, status: i32) -> Self {
        if owned {
            Self::Owned
        } else if kind == NO_NATIVE_VALUE || status == NO_NATIVE_VALUE {
            Self::Arriving
        } else {
            Self::Replaced
        }
    }
}

/// Placement has a native grounded resource reset before the airborne start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    ResetResources,
    Grounded,
    Airborne,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlacementAction {
    RestartPlacement,
    ResetResources,
    PlaceStart,
    AwaitNativeWait,
    RequestFall,
    HoldStart,
    Reach,
}

#[derive(Clone, Copy, Default)]
pub struct PlacementFrame {
    pub dead_or_rebirthing: bool,
    /// Player 1 is KO'd: Dead, Standby or Rebirth.
    pub player_ko: bool,
    pub grounded: bool,
    pub airborne: bool,
    pub wait: bool,
    pub fall: bool,
    pub hanging: bool,
    pub cliff_wait: bool,
    pub trap: bool,
    pub reach_frames: u8,
}

impl Placement {
    pub fn wizard_retarget(placed: Option<[f32; 2]>, asked: [f32; 2], held: bool, hanging: bool) -> bool {
        placed.is_some_and(|point| point != asked) || held && !hanging
    }

    pub fn action(self, frame: PlacementFrame) -> PlacementAction {
        use PlacementAction as A;
        if frame.dead_or_rebirthing || frame.player_ko {
            return A::RestartPlacement;
        }
        if frame.trap && self == Self::Airborne {
            return if frame.hanging && frame.cliff_wait {
                A::HoldStart
            } else if frame.hanging {
                A::AwaitNativeWait
            } else if frame.airborne && frame.reach_frames < trap::REACH_FRAMES {
                A::Reach
            } else {
                A::RestartPlacement
            };
        }
        match self {
            Self::ResetResources => A::ResetResources,
            Self::Grounded if frame.grounded && frame.wait => A::PlaceStart,
            Self::Grounded if frame.grounded => A::AwaitNativeWait,
            Self::Grounded => A::RestartPlacement,
            Self::Airborne if frame.airborne && frame.fall => A::HoldStart,
            Self::Airborne if frame.airborne => A::RequestFall,
            Self::Airborne => A::RestartPlacement,
        }
    }
}

/// Which live pad owner runs at the AI epilogue.
pub const fn drill_owns_pad(owns_primary: bool, recorder_active: bool) -> bool {
    owns_primary && !recorder_active
}

/// CPU settings affect both registered bodies of the scene's primary opposed entry.
pub const fn suspends_cpu_settings(active: bool, key: crate::model::cpu::role::FighterKey, primary: u8) -> bool {
    active && key.entry == primary
}

/// Runtime admits placement, then ticks only on eligible simulation frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Session {
    drill: Drill,
    limit: Option<u16>,
    last: Option<Outcome>,
    rewrites: u16,
    trap: trap::Trap,
    pub phase: Phase,
    pub attempts: u16,
    pub secured: u16,
    pub streak: u16,
    pub best_streak: u16,
    pub frames: u32,
    pub hits: u16,
}

impl Session {
    pub const fn new(drill: Drill, limit: Option<u16>) -> Self {
        Self {
            drill,
            limit,
            last: None,
            rewrites: 0,
            trap: trap::Trap::new(trap::Rules::DEFAULT),
            phase: Phase::Place,
            attempts: 0,
            secured: 0,
            streak: 0,
            best_streak: 0,
            frames: 0,
            hits: 0,
        }
    }

    pub const fn with_rules(mut self, rules: trap::Rules) -> Self {
        self.trap = trap::Trap::new(rules);
        self
    }

    pub const fn trap(&self) -> trap::Trap {
        self.trap
    }

    pub fn restart_drill(&mut self) {
        *self = Self::new(self.drill, self.limit).with_rules(self.trap.rules);
    }

    pub fn discard_attempt(&mut self) {
        if matches!(self.phase, Phase::Ready(_) | Phase::Live | Phase::Return(_)) {
            self.phase = Phase::Place;
        }
    }

    pub fn guard_trap_ready(&mut self, hanging: bool) -> bool {
        if self.drill == Drill::LedgeTrap && matches!(self.phase, Phase::Ready(_)) && !hanging {
            self.discard_attempt();
            false
        } else {
            true
        }
    }

    pub fn placed(&mut self) {
        if self.phase == Phase::Place {
            self.rewrites = 0;
            self.frames = 0;
            self.hits = 0;
            self.trap = trap::Trap::new(self.trap.rules);
            self.phase = Phase::Ready(self.drill.ready_frames());
        }
    }

    /// Rewrites of Player 1's start spent since this session's last Ready. A placement that starts again keeps
    /// them; Ready and a new session (a Training reset, another CPU body) start a new allowance.
    pub const fn player_rewrites(&self) -> u16 {
        self.rewrites
    }

    pub fn player_rewritten(&mut self) {
        self.rewrites = self.rewrites.saturating_add(1);
    }

    pub fn advance_zoom(
        &mut self,
        attempt: &mut zoom::Attempt,
        observed: Observation,
        mut read: zoom::Observation,
        tolerance: u8,
    ) {
        if self.phase != Phase::Live {
            self.advance_attempt(observed);
            return;
        }
        self.frames = self.frames.saturating_add(1);
        read.ended = observed.dead_or_rebirthing || observed.cliff_catch || self.frames == EDGE_TIMEOUT;
        let Some(verdict) = attempt.step(self.frames, read, tolerance) else { return };
        self.finish_attempt(match verdict {
            zoom::Verdict::Win => Outcome::ZoomWin,
            zoom::Verdict::Miss => Outcome::ZoomMiss,
        });
    }

    fn finish_attempt(&mut self, outcome: Outcome) {
        self.last = Some(outcome);
        if outcome != Outcome::Unresolved {
            self.attempts = self.attempts.saturating_add(1);
            if matches!(outcome, Outcome::Secured | Outcome::ZoomWin | Outcome::KeptOffKo | Outcome::KeptOffTime) {
                self.secured = self.secured.saturating_add(1);
                self.streak = self.streak.saturating_add(1);
                self.best_streak = self.best_streak.max(self.streak);
            } else {
                self.streak = 0;
            }
        }
        self.phase = Phase::Result(outcome, RESULT_FRAMES);
    }

    /// Guard the Edge after the CPU's KO: a KO'd Player 1 is not counted, one that is back secures, else the window runs.
    fn after_ko(&mut self, observed: Observation, left: u16) {
        if observed.player_ko {
            self.finish_attempt(Outcome::NotCountedKo);
        } else if observed.player_back {
            self.finish_attempt(Outcome::Secured);
        } else if left == 0 {
            self.finish_attempt(Outcome::NoReturn);
        } else {
            self.phase = Phase::Return(left);
        }
    }

    /// The transition to Live is the release frame (time zero).
    pub fn advance_attempt(&mut self, observed: Observation) {
        match self.phase {
            Phase::Ready(mut left) => {
                self.phase = if result_tick(&mut left, true) {
                    Phase::Live
                } else {
                    Phase::Ready(left)
                };
            }
            Phase::Live => {
                self.frames = self.frames.saturating_add(1);
                self.hits = self.hits.saturating_add(u16::from(observed.hit));
                if self.drill == Drill::LedgeTrap {
                    if observed.grabbed && self.hits == 0 {
                        self.hits = 1;
                    }
                    let Some(outcome) = self.trap.step(self.frames, self.hits > 0, observed) else { return };
                    self.finish_attempt(outcome);
                    return;
                }
                let outcome = match (self.drill, observed) {
                    (
                        Drill::GuardEdge,
                        Observation {
                            dead_or_rebirthing: true,
                            ..
                        },
                    ) => {
                        self.after_ko(observed, RETURN_FRAMES);
                        return;
                    }
                    (
                        Drill::GuardEdge,
                        Observation {
                            cliff_catch: true, ..
                        },
                    ) => Outcome::RecoveredAtLedge,
                    (Drill::GuardEdge, Observation { grounded: true, .. }) => {
                        Outcome::RecoveredOnStage
                    }
                    (Drill::GuardEdge, Observation { player_ko: true, .. }) => Outcome::PlayerKo,
                    (Drill::GuardEdge, _) if self.frames == EDGE_TIMEOUT => Outcome::Unresolved,
                    (
                        Drill::Juggler,
                        Observation {
                            dead_or_rebirthing: true,
                            ..
                        },
                    ) => Outcome::KnockedOut,
                    (
                        Drill::Juggler,
                        Observation {
                            cliff_catch: true, ..
                        },
                    ) => Outcome::GrabbedLedge,
                    (Drill::Juggler, Observation { grounded: true, .. }) => Outcome::Landed,
                    _ => return,
                };
                self.finish_attempt(outcome);
            }
            Phase::Return(left) => self.after_ko(observed, left - 1),
            Phase::Result(outcome, mut left) => {
                self.phase = if !result_tick(&mut left, true) || observed.dead_or_rebirthing {
                    Phase::Result(outcome, left)
                } else if self.limit.is_some_and(|limit| self.attempts >= limit) {
                    Phase::Done
                } else {
                    Phase::Place
                };
            }
            Phase::Done | Phase::Place => {}
        }
    }

    /// The scored window starts at release and ends at its first result.
    /// Return the attempt number and the stable event code for the trace.
    pub fn trace_event(self, before: Phase) -> Option<(u16, u8)> {
        let outcome = match (before, self.phase) {
            (Phase::Ready(_), Phase::Live) => return Some((self.attempts.saturating_add(1), 0)),
            (Phase::Live, Phase::Return(_)) => return Some((self.attempts.saturating_add(1), 8)),
            (Phase::Live | Phase::Return(_), Phase::Result(outcome, _)) => outcome,
            _ => return None,
        };
        let code = match outcome {
            Outcome::Secured => 1,
            Outcome::RecoveredAtLedge => 2,
            Outcome::RecoveredOnStage => 3,
            Outcome::Unresolved => return Some((self.attempts.saturating_add(1), 4)),
            Outcome::Landed => 5,
            Outcome::GrabbedLedge => 6,
            Outcome::KnockedOut => 7,
            Outcome::NotCountedKo => 9,
            Outcome::NoReturn => 10,
            Outcome::PlayerKo => 11,
            Outcome::KeptOffKo => 12,
            Outcome::KeptOffTime => 13,
            Outcome::OnStage => 14,
            Outcome::ZoomWin | Outcome::ZoomMiss => return None,
        };
        Some((self.attempts, code))
    }

    /// Projects the same attempt state that drives the drill HUD onto the bridge.
    pub fn practice_fields(&self, wizard: Option<Wizard>, best: Option<u32>) -> Fields {
        if let Some(wizard) = wizard {
            let (step, point, player, value) = match wizard.step {
                WizardStep::Cpu => ("cpu", Some(wizard.setup.cpu), None, None),
                WizardStep::Percent => ("percent", None, None, Some(u32::from(wizard.setup.percent))),
                WizardStep::Player => ("player", Some(wizard.setup.p1), None, None),
                WizardStep::Preview => (
                    "preview",
                    Some(wizard.setup.cpu),
                    Some(wizard.setup.p1),
                    Some(u32::from(wizard.setup.percent)),
                ),
            };
            return Fields {
                phase: "wizard",
                wizard_step: step,
                wizard_point: point,
                wizard_player_point: player,
                wizard_value: value,
                ..Fields::default()
            };
        }

        let (phase, remaining_frames) = match self.phase {
            Phase::Place => ("place", None),
            Phase::Ready(left) => ("ready", Some(u32::from(left))),
            Phase::Live if self.drill == Drill::LedgeTrap => {
                ("live", Some(u32::from(self.trap.rules.fail.saturating_sub(self.trap.clock()))))
            }
            Phase::Live => ("live", None),
            Phase::Return(left) => ("return", Some(u32::from(left))),
            Phase::Result(_, left) => ("result", Some(u32::from(left))),
            Phase::Done => ("done", None),
        };
        let edge = self.drill != Drill::Juggler;
        Fields {
            phase,
            attempt_frames: Some(self.frames),
            remaining_frames,
            score: edge.then_some(u32::from(self.secured)),
            streak: edge.then_some(u32::from(self.streak)),
            best,
            attempts: Some(u32::from(self.attempts)),
            hits: (self.drill != Drill::GuardEdge).then_some(u32::from(self.hits)),
            last_outcome: self.last.map_or("", |outcome| outcome.bridge_name()),
            ..Fields::default()
        }
    }

    pub fn record_result<K: Copy + Eq, const N: usize>(
        &self,
        bests: &mut [Option<(K, u32)>; N],
        key: K,
    ) -> Option<u32> {
        match self.phase {
            Phase::Result(Outcome::Secured | Outcome::KeptOffKo, RESULT_FRAMES) => {
                Some(record_time(bests, key, self.frames))
            }
            Phase::Result(
                Outcome::Landed | Outcome::GrabbedLedge | Outcome::KnockedOut,
                RESULT_FRAMES,
            ) => Some(record_max(bests, key, self.frames)),
            _ => None,
        }
    }
}

/// Coordinates come from the live main floor, blast bounds, and camera limits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stage {
    blast: [f32; 4],
    camera: [f32; 4],
    pub ledges: [[f32; 2]; 2],
    /// For the left and the right end: the default CPU start in the open air beside it; none where that end is
    /// not a ledge with open air.
    spots: [Option<[f32; 2]>; 2],
}

/// Stored facings override the defaults, except Ledge Trap's CPU faces the stage.
pub fn placed_facing(
    drill: Drill, stored: Option<[f32; 2]>, default_p1: f32, default_cpu: f32, trap_cpu: f32,
) -> [f32; 2] {
    [stored.map_or(default_p1, |f| f[0]), if drill == Drill::LedgeTrap { trap_cpu } else { stored.map_or(default_cpu, |f| f[1]) }]
}

/// Starting damage for a Juggler set-up made from a frame.
pub const JUGGLE_PERCENT: u16 = 60;

/// Whether a drill's CPU start accepts this classified point.
pub fn takes_start(drill: Drill, place: geometry::Place, options: StartOptions) -> bool {
    match drill {
        Drill::GuardEdge => place.off_stage(options.under),
        Drill::Juggler => matches!(place, geometry::Place::OverStage | geometry::Place::Open),
        Drill::LedgeTrap => true,
    }
}

/// Why a drill cannot start where Player 1 stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartRefusal {
    /// The stage could not be read.
    Unread,
    /// No solid floor under Player 1.
    NoFloor,
    /// Guard the Edge: the floor run has no ledge with open air beside it.
    NoLedge,
}

/// The stage a drill starts on: the floor run Player 1 stands on, by the off-stage rule, with the default CPU start
/// beside each of its ledges with open air, and Player 1's default start on it.
pub fn start_stage(
    stage: &mut impl geometry::Probe, drill: Drill, blast: [f32; 4], camera: [f32; 4], p1: [f32; 2],
) -> Result<(Stage, [f32; 2]), StartRefusal> {
    let unread = |_: geometry::Unread| StartRefusal::Unread;
    let run = geometry::floor_run(stage, blast, p1).map_err(unread)?.ok_or(StartRefusal::NoFloor)?;
    let mut spots = [None; 2];
    for (spot, ledge) in spots.iter_mut().zip(run.ledges) {
        if let Some(ledge) = ledge {
            *spot = geometry::default_spot(stage, blast, ledge).map_err(unread)?;
        }
    }
    if drill != Drill::Juggler && spots == [None; 2] {
        return Err(StartRefusal::NoLedge);
    }
    let found = Stage::of_run(blast, camera, run.ends, spots).ok_or(StartRefusal::Unread)?;
    // Player 1's default start: the camera's middle when the run holds it, as before; else Player 1's own column.
    let middle = camera[0].midpoint(camera[1]);
    let from = if found.on_run(middle) { [middle, blast[2]] } else { [p1[0], p1[1] + geometry::SLACK] };
    let floor = stage.first(from, blast[3], false).map_err(unread)?.filter(|line| line.solid_floor());
    Ok((found, floor.and_then(|line| line.height(from[0])).map_or(p1, |y| [from[0], y])))
}

impl Stage {
    pub const fn blast(self) -> [f32; 4] {
        self.blast
    }

    /// A floor run and the default spots beside its ends. Unlike `new`, an end may lie outside the blast lines:
    /// it then has no spot.
    pub fn of_run(blast: [f32; 4], camera: [f32; 4], ledges: [[f32; 2]; 2], spots: [Option<[f32; 2]>; 2]) -> Option<Self> {
        let [_, _, top, bottom] = blast;
        let [[lx, ly], [rx, ry]] = ledges;
        (blast.into_iter().chain(camera).chain(ledges.into_iter().flatten()).all(f32::is_finite)
            && lx < rx
            && [ly, ry].into_iter().all(|y| bottom < y && y < top))
        .then_some(Self { blast, camera, ledges, spots })
    }

    /// The default CPU start beside an end; none where the end has no open air.
    pub fn spot(self, side: usize) -> Option<[f32; 2]> {
        self.spots[side]
    }

    /// Ledge Trap's CPU start beside an end; none where the end has no open air.
    pub fn hang(self, side: usize) -> Option<[f32; 2]> {
        self.spots[side].map(|_| {
            let [x, y] = self.ledges[side];
            [if side == 0 { x - trap::HANG_OUT } else { x + trap::HANG_OUT }, y]
        })
    }

    /// Whether `x` lies on the floor run.
    pub fn on_run(self, x: f32) -> bool {
        self.ledges[0][0] <= x && x <= self.ledges[1][0]
    }

    #[cfg(test)]
    pub fn new(blast: [f32; 4], camera: [f32; 4], ledges: [[f32; 2]; 2]) -> Option<Self> {
        let [left, right, top, bottom] = blast;
        let [[lx, ly], [rx, ry]] = ledges;
        (blast
            .into_iter()
            .chain(ledges.into_iter().flatten())
            .all(f32::is_finite)
            && clamp_point([lx, ly], camera).is_some()
            && left < lx
            && lx < rx
            && rx < right
            && [ly, ry].into_iter().all(|y| bottom < y && y < top))
        .then(|| {
            let stage = Self { blast, camera, ledges, spots: [None; 2] };
            Self { spots: [stage.lower_middle(0), stage.lower_middle(1)], ..stage }
        })
    }

    pub fn side(self, x: f32) -> usize {
        usize::from(x > self.ledges[0][0].midpoint(self.ledges[1][0]))
    }

    pub fn edge_cursor(self, point: [f32; 2]) -> Option<[f32; 2]> {
        let [left, right, top, bottom] = self.blast;
        clamp_point(point, [left + 1.0, right - 1.0, top - 1.0, bottom + 1.0])
    }

    #[cfg(test)]
    pub fn off_stage(self, point: [f32; 2]) -> Option<[f32; 2]> {
        (self.edge_cursor(point) == Some(point)
            && (point[0] <= self.ledges[0][0] - 1.0 || point[0] >= self.ledges[1][0] + 1.0))
            .then_some(point)
    }

    #[cfg(test)]
    fn lower_middle(self, side: usize) -> Option<[f32; 2]> {
        let [left, right, _, bottom] = self.blast;
        let [x, y] = self.ledges[side];
        let [lo, hi] = if side == 0 {
            [left + 1.0, x - 1.0]
        } else {
            [x + 1.0, right - 1.0]
        };
        self.off_stage([lo.midpoint(hi), (bottom + 1.0).midpoint(y)])
    }

    pub fn bucket(self, point: [f32; 2]) -> u8 {
        let side = self.side(point[0]);
        side as u8 + 2 * u8::from(point[1] >= self.ledges[side][1])
    }

    pub fn camera_point(self, point: [f32; 2]) -> Option<[f32; 2]> {
        clamp_point(point, self.camera)
    }

    pub fn player_x(self, drill: Drill, x: f32) -> f32 {
        if drill != Drill::GuardEdge {
            return x;
        }
        let lo = self.ledges[0][0] + PLAYER_INSET;
        let hi = self.ledges[1][0] - PLAYER_INSET;
        if lo <= hi {
            x.clamp(lo, hi)
        } else {
            self.ledges[0][0].midpoint(self.ledges[1][0])
        }
    }

    pub fn player_cursor(self, drill: Drill, point: [f32; 2]) -> Option<[f32; 2]> {
        let [x, y] = self.camera_point(point)?;
        let x = self.player_x(drill, x);
        Some([x, y])
    }

    pub fn default_juggle(self, p1: [f32; 2]) -> [f32; 2] {
        [p1[0], p1[1].midpoint(self.camera[2])]
    }
}

/// Guard the Edge's two start options (the menu rows `edge_under` and `edge_jumps`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StartOptions {
    pub under: bool,
    pub jumps_used: bool,
}

impl StartOptions {
    pub fn read(snapshot: &crate::model::settings::Snapshot) -> Self {
        let select = |id| crate::model::tech_settings::selected(snapshot, id);
        Self { under: select("edge_under") == 0, jumps_used: select("edge_jumps") == 1 }
    }

    /// Names the options in the drill's bridge state (`under=`, `jumps=`); Juggler has neither.
    pub fn describe(self, drill: Drill, fields: &mut Fields) {
        if drill == Drill::GuardEdge {
            fields.start_options = Some([self.under, self.jumps_used]);
        }
    }
}

fn clamp_point([x, y]: [f32; 2], [left, right, top, bottom]: [f32; 4]) -> Option<[f32; 2]> {
    (x.is_finite() && y.is_finite() && left <= right && bottom <= top)
        .then(|| [x.clamp(left, right), y.clamp(bottom, top)])
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Setup {
    pub cpu: [f32; 2],
    pub p1: [f32; 2],
    pub percent: u16,
}

pub fn recovery_away_facing(
    drill: Drill,
    stage_key: (i32, u32),
    stage: Stage,
    setup: Setup,
    fighter: Option<i32>,
) -> Option<f32> {
    if drill != Drill::GuardEdge {
        return None;
    }
    let [left, right] = stage.ledges;
    let takes_away_facing_route = match fighter {
        Some(perfect::link::KIND) => {
            perfect::link::in_region(stage_key, stage.ledges, setup.cpu, setup.percent.into())
        }
        Some(perfect::snake::KIND) => perfect::snake::in_region(stage_key, stage.ledges, setup.cpu),
        _ => false,
    };
    takes_away_facing_route.then_some(if setup.cpu[0] < left[0].midpoint(right[0]) { -1.0 } else { 1.0 })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WizardStep {
    Cpu,
    Percent,
    Player,
    Preview,
}

/// A setup kept for Start without the wizard: the ends of the floor run it was made on, whether its CPU start is
/// still the default, and whether A confirmed that start under the stage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Kept {
    pub run: perfect::Segment,
    pub setup: Setup,
    pub unmoved: bool,
    pub under: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wizard {
    drill: Drill,
    #[cfg(test)]
    area_offset: Option<[f32; 2]>,
    #[cfg(test)]
    left_start: Option<[f32; 2]>,
    /// The default CPU start beside the left and the right end of the floor run.
    starts: [Option<[f32; 2]>; 2],
    moved: bool,
    /// The CPU start A confirmed lies under the stage.
    under: bool,
    cross: Crosshair,
    floor_at: [f32; 2],
    pub step: WizardStep,
    pub setup: Setup,
}

impl Wizard {
    /// As `new`, with a fighter's own start kept only where `open` says the point is open air by the off-stage
    /// rule; elsewhere the side's default is the rule's spot.
    pub fn on(
        drill: Drill, stage: Stage, p1: [f32; 2], percent: u16,
        stage_key: (i32, u32), fighter: Option<i32>, mut open: impl FnMut([f32; 2]) -> bool,
    ) -> Option<Self> {
        let link_start = drill == Drill::GuardEdge
            && fighter == Some(perfect::link::KIND)
            && perfect::link::in_region(stage_key, stage.ledges, [stage.ledges[0][0] - 30.0, stage.ledges[0][1] + 18.0], percent.into());
        let lucario_left_start = if drill == Drill::GuardEdge && fighter == Some(perfect::lucario::KIND) {
            perfect::lucario::wizard_offset(stage_key, percent)
        } else {
            None
        };
        let left_start = if let Some(offset) = lucario_left_start {
            Some(offset)
        } else if link_start {
            Some([30.0, 18.0])
        } else if drill == Drill::GuardEdge && fighter == Some(perfect::greninja::KIND) {
            perfect::greninja::wizard_offset(stage_key)
        } else if drill == Drill::GuardEdge && fighter == Some(perfect::mario::KIND)
            && perfect::mario::reference_stage(stage_key)
        {
            Some([34.0, -46.0])
        } else if drill == Drill::GuardEdge && fighter == Some(perfect::snake::KIND)
            && perfect::is_crossing_stage(stage_key)
        {
            Some([20.0, -4.0])
        } else if drill == Drill::GuardEdge && perfect::is_crossing_stage(stage_key) {
            match fighter {
                Some(perfect::ness::KIND) => perfect::ness::wizard_offset(stage_key),
                Some(perfect::lucas::KIND) if perfect::lucas::reference_stage(stage_key) => {
                    Some(perfect::lucas::WIZARD_OFFSET)
                }
                Some(perfect::sonic::KIND) => Some(perfect::sonic::WIZARD_OFFSET),
                Some(perfect::hero::KIND) if perfect::hero::reference_stage(stage_key) => {
                    Some(perfect::hero::WIZARD_OFFSET)
                }
                Some(perfect::steve::KIND) => Some([18.0, 30.0]),
                Some(perfect::pyra::PYRA) => Some([104.0, -50.0]),
                Some(perfect::incineroar::KIND) => Some([110.0, 10.0]),
                _ => None,
            }
        } else {
            None
        };
        let area_offset = match (drill, fighter) {
            (Drill::GuardEdge, Some(perfect::link::KIND)) if link_start => Some([38.0, 38.0]),
            (Drill::GuardEdge, Some(perfect::snake::KIND)) if stage_key == (3, 0) => {
                Some([20.0, -4.0])
            }
            (Drill::GuardEdge, Some(0x8)) if perfect::is_crossing_stage(stage_key) => {
                Some([20.0, -55.0])
            }
            (Drill::GuardEdge, Some(0xc)) if stage_key == (311, 0) => {
                Some([40.0, 20.0])
            }
            (Drill::GuardEdge, Some(0xc)) if perfect::is_crossing_stage(stage_key) => {
                Some([20.0, -28.0])
            }
            (Drill::GuardEdge, Some(0xd | 0xe | perfect::rob::KIND)) if perfect::is_crossing_stage(stage_key) => {
                Some([40.0, 20.0])
            }
            (Drill::GuardEdge, Some(0x1d..=0x1f)) if perfect::is_crossing_stage(stage_key) => {
                Some([30.0, 6.0])
            }
            (Drill::GuardEdge, Some(0x10)) if perfect::is_crossing_stage(stage_key) => {
                Some([18.0, -30.0])
            }
            (Drill::GuardEdge, Some(0x13)) if perfect::is_crossing_stage(stage_key) => {
                Some([20.0, -28.0])
            }
            (Drill::GuardEdge, Some(perfect::sora_flight::KIND)) if perfect::is_crossing_stage(stage_key) => {
                Some([20.0, -28.0])
            }
            (Drill::GuardEdge, Some(perfect::olimar::KIND)) if perfect::is_crossing_stage(stage_key) => {
                Some([26.0, -26.0])
            }
            (Drill::GuardEdge, Some(perfect::kart::KIND)) if perfect::is_crossing_stage(stage_key) => {
                Some([22.0, -42.0])
            }
            (Drill::GuardEdge, Some(perfect::diddy::KIND)) if perfect::is_crossing_stage(stage_key) => {
                Some([14.0, -30.0])
            }
            (Drill::GuardEdge, Some(perfect::pacman::KIND)) if perfect::is_crossing_stage(stage_key) => {
                Some([26.0, 14.0])
            }
            _ => None,
        };
        let mut starts = [None; 2];
        for (side, start) in starts.iter_mut().enumerate() {
            if drill == Drill::LedgeTrap {
                *start = stage.hang(side);
                continue;
            }
            let Some(spot) = stage.spot(side) else { continue };
            let offset = if side == 0 { left_start.or(area_offset) } else { area_offset };
            let own = offset.map(|[outside, height]| {
                let ledge = stage.ledges[side];
                [if side == 0 { ledge[0] - outside } else { ledge[0] + outside }, ledge[1] + height]
            });
            *start = Some(own.filter(|&point| open(point)).unwrap_or(spot));
        }
        let cpu = stage.default_juggle(p1);
        let mut wizard = Self {
            drill,
            #[cfg(test)]
            area_offset,
            #[cfg(test)]
            left_start,
            starts,
            moved: false,
            under: false,
            cross: Crosshair::new(cpu),
            floor_at: cpu,
            step: WizardStep::Cpu,
            setup: Setup {
                cpu,
                p1: stage.player_cursor(drill, p1)?,
                percent: percent.min(300),
            },
        };
        if drill != Drill::Juggler {
            wizard.setup.cpu = wizard.default_cpu(stage, 0).or_else(|| wizard.default_cpu(stage, 1))?;
            wizard.cross.jump(wizard.setup.cpu);
        }
        wizard.floor_at = wizard.cross.at;
        Some(wizard)
    }

    /// The one-solid form of `on`: a fighter's own start is kept where it is at least 1 unit outside a ledge.
    #[cfg(test)]
    pub fn new(
        drill: Drill, stage: Stage, p1: [f32; 2], percent: u16,
        stage_key: (i32, u32), fighter: Option<i32>,
    ) -> Option<Self> {
        Self::on(drill, stage, p1, percent, stage_key, fighter, |point| stage.off_stage(point).is_some())
    }

    /// The default CPU start on a side of the stage the wizard was made for: the fighter's own start where the
    /// rule called it open air, else the rule's spot; none where that end of the floor run has no open air.
    pub fn default_cpu(&self, _stage: Stage, side: usize) -> Option<[f32; 2]> {
        self.starts[side]
    }

    pub fn unmoved(&self) -> bool {
        self.drill != Drill::Juggler && !self.moved
    }

    pub fn cursor(&self) -> [f32; 2] {
        self.cross.at
    }

    pub fn marks(&self) -> Marks {
        let mut looks = [None; btt::LOOKS];
        let pointer = match self.step {
            WizardStep::Cpu => {
                looks[btt::LOOKS - 1] = Some(self.cross.look());
                Some(self.setup.cpu)
            }
            WizardStep::Percent => {
                looks[0] = Some((self.setup.cpu, EGG_WHOLE));
                None
            }
            WizardStep::Player | WizardStep::Preview => {
                looks[0] = Some((self.setup.cpu, EGG_WHOLE));
                looks[btt::LOOKS - 1] = Some(Crosshair::new(self.setup.p1).look());
                (self.step == WizardStep::Preview).then_some(self.setup.cpu)
            }
        };
        Marks { looks, pointer }
    }

    pub fn back_to_defaults(&mut self, defaults: Setup) {
        self.setup = defaults;
        self.moved = false;
        self.under = false;
        self.step = WizardStep::Preview;
        self.jump_page();
    }

    pub fn remembered(&self, stage: Stage, mut setup: Setup, unmoved: bool) -> Setup {
        if unmoved {
            if let Some(cpu) = self.default_cpu(stage, stage.side(setup.cpu[0])) {
                setup.cpu = cpu;
            }
        }
        setup
    }

    /// What Start keeps of this wizard's setup.
    pub fn kept(&self, stage: Stage) -> Kept {
        Kept { run: stage.ledges, setup: self.setup, unmoved: self.unmoved(), under: self.under }
    }

    /// The setup Start uses without the wizard. A kept one is reused only on the floor run it was made on (the
    /// saved ends are compared), and a CPU start that A confirmed under the stage only while that option is On.
    /// The place A confirmed decides; nothing is read or measured again. `None`: Start opens the wizard at this
    /// run's defaults.
    pub fn kept_setup(&self, stage: Stage, kept: Kept, options: StartOptions) -> Option<Setup> {
        let taken = self.drill == Drill::Juggler || !kept.under || options.under;
        (kept.run == stage.ledges && taken).then(|| self.remembered(stage, kept.setup, kept.unmoved))
    }

    pub fn set_side_default(&mut self, stage: Stage, other: bool) -> bool {
        if self.drill == Drill::Juggler || self.step != WizardStep::Cpu || (other && self.starts.contains(&None)) {
            return false;
        }
        let side = stage.side(self.setup.cpu[0]) ^ usize::from(other);
        // The point's own side may have no ledge with open air: its default is then the other side's.
        let own = || self.default_cpu(stage, side).or_else(|| self.default_cpu(stage, side ^ 1));
        if let Some(cpu) = if other { self.default_cpu(stage, side) } else { own() } {
            let changed = self.setup.cpu != cpu;
            self.setup.cpu = cpu;
            self.moved = false;
            self.cross.jump(cpu);
            changed
        } else {
            false
        }
    }

    pub fn steer(&mut self, stage: Stage, pad: &btt::Pad) {
        match self.step {
            WizardStep::Cpu => {
                if self.drill == Drill::LedgeTrap {
                    return;
                }
                let changed = self.cross.step(pad, |p| match self.drill {
                    Drill::GuardEdge => stage.edge_cursor(p),
                    Drill::Juggler | Drill::LedgeTrap => stage.camera_point(p),
                });
                if changed {
                    self.setup.cpu = self.cross.at;
                    self.moved = true;
                }
            }
            WizardStep::Player => {
                self.cross.step(pad, |p| stage.player_cursor(self.drill, p));
            }
            _ => {}
        }
    }

    /// Whether the drill takes a CPU start at this place: Guard the Edge in open air, or under the stage with
    /// that option; Juggler over the stage or in open air.
    pub fn takes(&self, place: geometry::Place, options: StartOptions) -> bool {
        takes_start(self.drill, place, options)
    }

    /// A on the CPU page, once the rule has classed the point A was pressed on. `None`: the press is stale, the
    /// page or the point has changed since. An unread stage refuses the point.
    pub fn confirm_start(
        &mut self, at: [f32; 2], place: Result<geometry::Place, geometry::Unread>, options: StartOptions,
    ) -> Option<bool> {
        if self.step != WizardStep::Cpu || self.setup.cpu != at {
            return None;
        }
        let taken = place.is_ok_and(|place| self.takes(place, options));
        if taken {
            self.under = place == Ok(geometry::Place::Under);
            self.advance();
        }
        Some(taken)
    }

    /// The Player page keeps its cursor over a floor: a move with none under it is undone.
    pub fn settle_player(&mut self, mut sample: impl FnMut([f32; 2]) -> Option<[f32; 2]>) -> bool {
        let (at, was) = (self.cross.at, self.floor_at);
        for cursor in [Some(at), (at != was).then_some(was)].into_iter().flatten() {
            if let Some(p1) = sample(cursor) {
                if cursor != at {
                    self.cross.jump(cursor);
                }
                (self.floor_at, self.setup.p1) = (cursor, p1);
                return true;
            }
        }
        self.cross.jump(was);
        false
    }

    pub fn change_percent(&mut self, delta: i16) {
        self.setup.percent =
            (i32::from(self.setup.percent) + i32::from(delta)).clamp(0, 300) as u16;
    }

    pub fn advance(&mut self) {
        self.step = match self.step {
            WizardStep::Cpu if self.drill == Drill::Juggler => WizardStep::Percent,
            WizardStep::Cpu | WizardStep::Percent => WizardStep::Player,
            WizardStep::Player | WizardStep::Preview => WizardStep::Preview,
        };
        self.jump_page();
    }

    /// False means B on the first step cancels the wizard.
    pub fn back(&mut self) -> bool {
        self.step = match self.step {
            WizardStep::Cpu => return false,
            WizardStep::Percent => WizardStep::Cpu,
            WizardStep::Player if self.drill == Drill::Juggler => WizardStep::Percent,
            WizardStep::Player => WizardStep::Cpu,
            WizardStep::Preview => WizardStep::Player,
        };
        self.jump_page();
        true
    }

    fn jump_page(&mut self) {
        let at = match self.step {
            WizardStep::Cpu | WizardStep::Percent => self.setup.cpu,
            WizardStep::Player | WizardStep::Preview => self.setup.p1,
        };
        self.cross.jump(at);
        self.floor_at = at;
    }
}

#[cfg(test)]
mod tests {
    lib_unit_tests! {
    use super::*;

    #[test]
    fn edge_wizard_opens_on_the_left_default() {
        let stage = Stage::new(
            [-230.0, 230.0, 185.0, -140.0], [-160.0, 160.0, 100.0, -110.0],
            [[-80.0, 0.0], [80.0, 0.0]],
        ).unwrap();
        let fresh = Wizard::new(Drill::GuardEdge, stage, [0.0; 2], 100, (3, 0), None).unwrap();
        assert_eq!(fresh.step, WizardStep::Cpu);
        assert_eq!(fresh.setup.cpu, [-155.0, -69.5]);
        let diddy = Wizard::new(Drill::GuardEdge, stage, [0.0; 2], 100, (3, 0), Some(perfect::diddy::KIND)).unwrap();
        assert_eq!(diddy.setup.cpu, [-94.0, -30.0]);
        let link = Wizard::new(Drill::GuardEdge, stage, [0.0; 2], 100, (3, 0), Some(perfect::link::KIND)).unwrap();
        assert_eq!(link.setup.cpu, [-110.0, 18.0]);
        let lucas = Wizard::new(Drill::GuardEdge, stage, [0.0; 2], 100, (3, 0), Some(perfect::lucas::KIND)).unwrap();
        assert_eq!(lucas.setup.cpu, [-98.0, 2.0]);
        let sonic = Wizard::new(Drill::GuardEdge, stage, [0.0; 2], 100, (3, 0), Some(perfect::sonic::KIND)).unwrap();
        assert_eq!(sonic.setup.cpu, [-106.0, 34.0]);
    }

    #[test]
    fn hit_player_start_is_rewritten_until_it_holds() {
        let idle = PlacedPlayer { hit_freeze: false, wait: true };
        let own_status = PlacedPlayer { hit_freeze: false, wait: false };
        let frozen_idle = PlacedPlayer { hit_freeze: true, wait: true };
        let frozen_other = PlacedPlayer { hit_freeze: true, wait: false };
        assert!(!idle.watch());
        assert!(own_status.watch());
        assert!(frozen_idle.watch());
        assert!(frozen_other.watch());

        assert!(idle.rewrite(false, Drill::GuardEdge, 0));
        assert!(!idle.rewrite(true, Drill::GuardEdge, 0));
        assert!(frozen_idle.rewrite(true, Drill::GuardEdge, 0));
        assert!(!own_status.rewrite(false, Drill::GuardEdge, 0));
        assert!(frozen_other.rewrite(false, Drill::GuardEdge, 0));

        assert_eq!(Drill::GuardEdge.ready_frames(), 60);
        assert_eq!(Drill::Juggler.ready_frames(), 45);
        assert!(idle.rewrite(false, Drill::GuardEdge, 59));
        assert!(!idle.rewrite(false, Drill::GuardEdge, 60));
        assert!(idle.rewrite(false, Drill::Juggler, 44));
        assert!(!idle.rewrite(false, Drill::Juggler, 45));

        let mut spent = 0;
        for (player, on_point) in [(frozen_idle, true); 8].into_iter().chain([(idle, false); 5]) {
            if player.rewrite(on_point, Drill::GuardEdge, spent) {
                spent += 1;
            }
        }
        assert_eq!(spent, 13);
        assert!(!idle.rewrite(true, Drill::GuardEdge, spent));
    }

    #[test]
    fn player_start_is_judged_on_every_update_before_ready() {
        let idle = PlacedPlayer { hit_freeze: false, wait: true };
        let own = PlacedPlayer { hit_freeze: false, wait: false };
        let frozen = PlacedPlayer { hit_freeze: true, wait: true };
        let g = Drill::GuardEdge;
        let j = Drill::Juggler;
        assert_eq!(PlacedPlayer::before_ready(None, false, g), (false, false));
        assert_eq!(PlacedPlayer::before_ready(None, true, g), (false, true));
        assert_eq!(PlacedPlayer::before_ready(Some((idle, Some(false), 0)), false, g), (true, false));
        assert_eq!(PlacedPlayer::before_ready(Some((idle, Some(false), 0)), true, g), (true, false));
        assert_eq!(PlacedPlayer::before_ready(Some((idle, Some(true), 0)), false, g), (false, false));
        assert_eq!(PlacedPlayer::before_ready(Some((idle, Some(true), 0)), true, g), (false, true));
        assert_eq!(PlacedPlayer::before_ready(Some((frozen, Some(true), 0)), true, g), (true, false));
        assert_eq!(PlacedPlayer::before_ready(Some((own, Some(false), 0)), true, g), (false, true));
        assert_eq!(PlacedPlayer::before_ready(Some((idle, Some(false), 59)), true, g), (true, false));
        assert_eq!(PlacedPlayer::before_ready(Some((idle, Some(false), 60)), true, g), (false, true));
        assert_eq!(PlacedPlayer::before_ready(Some((idle, Some(false), 44)), true, j), (true, false));
        assert_eq!(PlacedPlayer::before_ready(Some((idle, Some(false), 45)), true, j), (false, true));
        assert_eq!(PlacedPlayer::before_ready(Some((idle, None, 0)), true, g), (false, true));
        assert_eq!(PlacedPlayer::before_ready(Some((idle, None, 0)), false, g), (false, false));
        assert_eq!(PlacedPlayer::before_ready(Some((frozen, None, 0)), true, g), (true, false));
    }

    #[test]
    fn player_rewrites_survive_a_placement_restart_within_a_session() {
        let idle = PlacedPlayer { hit_freeze: false, wait: true };
        let airborne = PlacementFrame { airborne: true, ..PlacementFrame::default() };
        let grounded = PlacementFrame { grounded: true, ..PlacementFrame::default() };
        let wait = PlacementFrame { wait: true, ..grounded };
        let fall = PlacementFrame { fall: true, ..airborne };
        for (drill, before_restart) in [(Drill::GuardEdge, 59), (Drill::Juggler, 44)] {
            let mut session = Session::new(drill, None);
            let mut placement = Placement::Airborne;
            let mut writes = 0;
            for _ in 0..before_restart {
                assert_eq!(placement.action(airborne), PlacementAction::RequestFall);
                assert_eq!(PlacedPlayer::before_ready(Some((idle, Some(false), session.player_rewrites())), false, drill), (true, false));
                session.player_rewritten();
                writes += 1;
            }
            assert_eq!(placement.action(grounded), PlacementAction::RestartPlacement);
            placement = Placement::ResetResources;
            assert_eq!(placement.action(grounded), PlacementAction::ResetResources);
            placement = Placement::Grounded;
            assert_eq!(placement.action(wait), PlacementAction::PlaceStart);
            placement = Placement::Airborne;
            assert_eq!(session.player_rewrites(), before_restart);
            assert_eq!(placement.action(fall), PlacementAction::HoldStart);
            assert_eq!(PlacedPlayer::before_ready(Some((idle, Some(false), session.player_rewrites())), true, drill), (true, false));
            session.player_rewritten();
            writes += 1;
            assert_eq!(placement.action(fall), PlacementAction::HoldStart);
            assert_eq!(PlacedPlayer::before_ready(Some((idle, Some(false), session.player_rewrites())), true, drill), (false, true));
            assert_eq!(writes, drill.ready_frames());
            session.placed();
            assert_eq!(session.player_rewrites(), 0);
            assert_eq!(session.phase, Phase::Ready(drill.ready_frames()));
        }
    }

    #[test]
    fn placement_waits_for_a_knocked_out_player() {
        let cases = [
            (Placement::ResetResources, PlacementFrame::default(), PlacementAction::ResetResources),
            (Placement::Grounded, PlacementFrame { grounded: true, wait: true, ..PlacementFrame::default() },
             PlacementAction::PlaceStart),
            (Placement::Airborne, PlacementFrame { airborne: true, fall: true, ..PlacementFrame::default() },
             PlacementAction::HoldStart),
        ];
        for (placement, frame, normal) in cases {
            assert_eq!(placement.action(PlacementFrame { player_ko: true, ..frame }), PlacementAction::RestartPlacement);
            assert_eq!(placement.action(PlacementFrame { player_ko: false, ..frame }), normal);
        }
    }

    #[test]
    fn a_new_session_and_ready_start_a_new_player_allowance() {
        let idle = PlacedPlayer { hit_freeze: false, wait: true };
        let drill = Drill::GuardEdge;
        let mut session = Session::new(drill, None);
        for _ in 0..59 {
            session.player_rewritten();
        }
        session.restart_drill();
        assert_eq!(session.player_rewrites(), 0);
        assert_eq!(PlacedPlayer::before_ready(Some((idle, Some(false), session.player_rewrites())), true, drill), (true, false));
        for _ in 0..59 {
            session.player_rewritten();
        }
        session.placed();
        assert_eq!(session.player_rewrites(), 0);
        assert_eq!(session.phase, Phase::Ready(drill.ready_frames()));
        session.discard_attempt();
        assert_eq!(session.player_rewrites(), 0);
        assert_eq!(session.phase, Phase::Place);
    }

    #[test]
    fn placement_defers_airborne_start_until_the_stock_escape_settles_in_wait() {
        use PlacementAction as A;
        let escape_back = PlacementFrame { grounded: true, ..PlacementFrame::default() };
        assert_eq!(Placement::Grounded.action(escape_back), A::AwaitNativeWait);
        let wait = PlacementFrame { wait: true, ..escape_back };
        assert_eq!(Placement::Grounded.action(wait), A::PlaceStart);
    }

    #[test]
    fn placement_restarts_refill_when_airborne_handoff_lands_before_fall() {
        use PlacementAction as A;
        let escape_air = PlacementFrame { airborne: true, ..PlacementFrame::default() };
        assert_eq!(Placement::Airborne.action(escape_air), A::RequestFall);
        let landing_light = PlacementFrame { grounded: true, ..PlacementFrame::default() };
        assert_eq!(Placement::Airborne.action(landing_light), A::RestartPlacement);
        assert_eq!(Placement::ResetResources.action(landing_light), A::ResetResources);
        let fall = PlacementFrame { fall: true, ..escape_air };
        assert_eq!(Placement::Airborne.action(fall), A::HoldStart);
        let stale_fall = PlacementFrame { fall: true, ..landing_light };
        assert_eq!(Placement::Airborne.action(stale_fall), A::RestartPlacement);
    }

    fn release(drill: Drill, limit: Option<u16>) -> Session {
        let mut session = Session::new(drill, limit);
        session.placed();
        for _ in 0..drill.ready_frames() {
            session.advance_attempt(Observation::default());
        }
        assert_eq!((session.phase, session.frames), (Phase::Live, 0));
        session
    }

    fn gj1_check(session: &Session, phase: Phase, counts: (u16, u16, u16, u16), card: &str, field_phase: &str, last: &str) {
        assert_eq!(session.phase, phase);
        assert_eq!((session.attempts, session.secured, session.streak, session.best_streak), counts);
        assert_eq!(session.phase.card(), card);
        let fields = session.practice_fields(None, None);
        assert_eq!((fields.phase, fields.last_outcome), (field_phase, last));
    }

    #[test]
    fn gj1_back_on_ko_frame() {
        let mut session = release(Drill::GuardEdge, None);
        session.advance_attempt(Observation { dead_or_rebirthing: true, player_back: true, ..Observation::default() });
        gj1_check(&session, Phase::Result(Outcome::Secured, RESULT_FRAMES), (1, 1, 1, 1), "Secured", "result", "secured");
        assert_eq!(session.frames, 1);
        assert_eq!(session.trace_event(Phase::Live), Some((1, 1)));
    }

    #[test]
    fn gj1_air_then_return() {
        let mut session = release(Drill::GuardEdge, None);
        for _ in 0..7 { session.advance_attempt(Observation::default()); }
        session.advance_attempt(Observation { dead_or_rebirthing: true, hit: true, ..Observation::default() });
        gj1_check(&session, Phase::Return(RETURN_FRAMES), (0, 0, 0, 0), "KO · get back to the stage", "return", "");
        assert_eq!(session.practice_fields(None, None).remaining_frames, Some(600));
        assert!(session.phase.held_pad(0).is_some());
        assert_eq!(session.trace_event(Phase::Live), Some((1, 8)));
        let frames = session.frames;
        let hits = session.hits;
        for _ in 0..30 { session.advance_attempt(Observation { hit: true, ..Observation::default() }); }
        gj1_check(&session, Phase::Return(RETURN_FRAMES - 30), (0, 0, 0, 0), "KO · get back to the stage", "return", "");
        assert_eq!((session.frames, session.hits), (frames, hits));
        let before = session.phase;
        session.advance_attempt(Observation { player_back: true, ..Observation::default() });
        gj1_check(&session, Phase::Result(Outcome::Secured, RESULT_FRAMES), (1, 1, 1, 1), "Secured", "result", "secured");
        assert_eq!(session.frames, frames);
        let mut bests = [None; 1];
        assert_eq!(session.record_result(&mut bests, 42), Some(frames));
        assert_eq!(session.trace_event(before), Some((1, 1)));
    }

    #[test]
    fn gj1_player_ko_in_window() {
        let mut session = release(Drill::GuardEdge, None);
        for _ in 0..2 {
            session.advance_attempt(Observation { dead_or_rebirthing: true, player_back: true, ..Observation::default() });
            for _ in 0..RESULT_FRAMES { session.advance_attempt(Observation::default()); }
            session.placed();
            for _ in 0..Drill::GuardEdge.ready_frames() { session.advance_attempt(Observation::default()); }
        }
        session.advance_attempt(Observation { dead_or_rebirthing: true, ..Observation::default() });
        let before = session.phase;
        session.advance_attempt(Observation { player_ko: true, ..Observation::default() });
        gj1_check(&session, Phase::Result(Outcome::NotCountedKo, RESULT_FRAMES), (3, 2, 0, 2), "Not counted · P1 KO", "result", "not_counted_p1_ko");
        assert_eq!(session.record_result(&mut [None; 1], 42), None);
        assert_eq!(session.trace_event(before), Some((3, 9)));
    }

    #[test]
    fn gj1_limit() {
        for back in [false, true] {
            let mut session = release(Drill::GuardEdge, None);
            session.advance_attempt(Observation { dead_or_rebirthing: true, ..Observation::default() });
            for _ in 0..599 { session.advance_attempt(Observation::default()); }
            gj1_check(&session, Phase::Return(1), (0, 0, 0, 0), "KO · get back to the stage", "return", "");
            let before = session.phase;
            session.advance_attempt(Observation { player_back: back, ..Observation::default() });
            if back {
                gj1_check(&session, Phase::Result(Outcome::Secured, RESULT_FRAMES), (1, 1, 1, 1), "Secured", "result", "secured");
                assert_eq!(session.trace_event(before), Some((1, 1)));
            } else {
                gj1_check(&session, Phase::Result(Outcome::NoReturn, RESULT_FRAMES), (1, 0, 0, 0), "Not counted · no return", "result", "not_counted_no_return");
                assert_eq!(session.trace_event(before), Some((1, 10)));
                assert_eq!(session.record_result(&mut [None; 1], 42), None);
            }
            assert_eq!(session.frames, 1);
        }
    }

    #[test]
    fn gj1_player_ko_while_cpu_recovers() {
        let mut edge = release(Drill::GuardEdge, None);
        edge.advance_attempt(Observation { player_ko: true, ..Observation::default() });
        gj1_check(&edge, Phase::Result(Outcome::PlayerKo, RESULT_FRAMES), (1, 0, 0, 0), "P1 KO", "result", "p1_ko");
        assert_eq!(edge.trace_event(Phase::Live), Some((1, 11)));
        let mut juggle = release(Drill::Juggler, None);
        juggle.advance_attempt(Observation { player_ko: true, ..Observation::default() });
        gj1_check(&juggle, Phase::Live, (0, 0, 0, 0), "", "live", "");
    }

    #[test]
    fn gj1_same_frame_priorities() {
        let mut edge = release(Drill::GuardEdge, None);
        edge.advance_attempt(Observation { dead_or_rebirthing: true, player_ko: true, player_back: true, ..Observation::default() });
        gj1_check(&edge, Phase::Result(Outcome::NotCountedKo, RESULT_FRAMES), (1, 0, 0, 0), "Not counted · P1 KO", "result", "not_counted_p1_ko");
        assert_eq!(edge.trace_event(Phase::Live), Some((1, 9)));
        let mut recovered = release(Drill::GuardEdge, None);
        recovered.advance_attempt(Observation { grounded: true, player_ko: true, ..Observation::default() });
        gj1_check(&recovered, Phase::Result(Outcome::RecoveredOnStage, RESULT_FRAMES), (1, 0, 0, 0), "Recovered on stage", "result", "recovered_on_stage");
        assert_eq!(recovered.trace_event(Phase::Live), Some((1, 3)));
    }

    #[test]
    fn gj1_discard_return() {
        let mut session = release(Drill::GuardEdge, None);
        session.advance_attempt(Observation { dead_or_rebirthing: true, ..Observation::default() });
        gj1_check(&session, Phase::Return(RETURN_FRAMES), (0, 0, 0, 0), "KO · get back to the stage", "return", "");
        session.discard_attempt();
        gj1_check(&session, Phase::Place, (0, 0, 0, 0), "", "place", "");
    }

    #[test]
    fn gj1_unchanged_juggler_and_labels() {
        let mut session = release(Drill::Juggler, None);
        session.advance_attempt(Observation { dead_or_rebirthing: true, ..Observation::default() });
        gj1_check(&session, Phase::Result(Outcome::KnockedOut, RESULT_FRAMES), (1, 0, 0, 0), "KO", "result", "knocked_out");
        for (phase, label) in [
            (Phase::Result(Outcome::ZoomWin, 1), "Win"), (Phase::Result(Outcome::ZoomMiss, 1), "Miss"),
            (Phase::Result(Outcome::Secured, 1), "Secured"), (Phase::Result(Outcome::RecoveredAtLedge, 1), "Recovered at the ledge"),
            (Phase::Result(Outcome::RecoveredOnStage, 1), "Recovered on stage"), (Phase::Result(Outcome::Unresolved, 1), "Unresolved"),
            (Phase::Result(Outcome::Landed, 1), "Landed"), (Phase::Result(Outcome::GrabbedLedge, 1), "Ledge"),
            (Phase::Result(Outcome::KnockedOut, 1), "KO"), (Phase::Done, "Set complete · L+R+A restarts"),
            (Phase::Place, ""), (Phase::Ready(1), ""), (Phase::Live, ""),
        ] { assert_eq!(phase.card(), label); }
    }

    #[test]
    fn edge_free_fall_restores_stock_aerial_jump_reserve() {
        // Stock jump_count_max includes the ground jump. The verified Sheik,
        // Pit and Meta Knight starts have one, three and five aerial jumps.
        for (native_max, reference_reserve) in [(2, 1), (4, 3), (6, 5)] {
            assert_eq!(native_max - Drill::GuardEdge.placed_jump_count(false, native_max), reference_reserve);
        }
        assert_eq!(Drill::Juggler.placed_jump_count(false, 2), 0);
    }

    #[test]
    fn guard_edge_publishes_wizard_and_scored_attempt() {
        let stage = Stage::new(
            [-160.0, 150.0, 110.0, -85.0],
            [-160.0, 150.0, 110.0, -85.0],
            [[-60.0, 5.0], [80.0, 8.0]],
        ).unwrap();
        let wizard = Wizard::new(Drill::GuardEdge, stage, [0.0, 7.0], 100, (0, 0), None).unwrap();
        let mut session = Session::new(Drill::GuardEdge, Some(1));
        let fields = session.practice_fields(Some(wizard), None);
        assert_eq!((fields.phase, fields.wizard_step), ("wizard", "cpu"));
        assert_eq!(fields.wizard_point, Some(wizard.setup.cpu));
        let mut wire = String::new();
        crate::model::practice_state::snapshot(Some(Drill::GuardEdge.game()), fields, [0; 8], &mut wire);
        assert!(wire.contains("phase=wizard\nwizard.step=cpu\n"));

        assert_eq!(session.practice_fields(None, None).phase, "place");
        session.placed();
        let ready = session.practice_fields(None, None);
        assert_eq!((ready.phase, ready.remaining_frames), ("ready", Some(u32::from(Drill::GuardEdge.ready_frames()))));
        for _ in 0..Drill::GuardEdge.ready_frames() {
            session.advance_attempt(Observation::default());
        }
        let live = session.practice_fields(None, None);
        assert_eq!((live.phase, live.attempt_frames), ("live", Some(0)));
        session.advance_attempt(Observation { dead_or_rebirthing: true, player_back: true, ..Observation::default() });
        let result = session.practice_fields(None, Some(1));
        assert_eq!((result.phase, result.last_outcome), ("result", "secured"));
        assert_eq!((result.attempt_frames, result.score, result.attempts), (Some(1), Some(1), Some(1)));
        assert_eq!((result.streak, result.best), (Some(1), Some(1)));
        crate::model::practice_state::snapshot(Some(Drill::GuardEdge.game()), result, [0; 8], &mut wire);
        for line in ["game=guard_edge", "phase=result", "last.outcome=secured", "score=1", "streak=1", "best=1"] {
            assert!(wire.lines().any(|candidate| candidate == line));
        }
        for _ in 0..RESULT_FRAMES {
            session.advance_attempt(Observation::default());
        }
        assert_eq!(session.practice_fields(None, Some(1)).phase, "done");
    }

    #[test]
    fn drill_outcome_stays_between_attempts_and_clears_on_restart() {
        let mut session = release(Drill::GuardEdge, None);
        session.advance_attempt(Observation { dead_or_rebirthing: true, player_back: true, ..Observation::default() });
        assert_eq!(session.phase, Phase::Result(Outcome::Secured, RESULT_FRAMES));
        assert_eq!(session.practice_fields(None, None).last_outcome, "secured");
        for _ in 0..RESULT_FRAMES {
            session.advance_attempt(Observation::default());
        }
        assert_eq!(session.phase, Phase::Place);
        assert_eq!(session.practice_fields(None, None).last_outcome, "secured");
        session.placed();
        assert!(matches!(session.phase, Phase::Ready(_)));
        assert_eq!(session.practice_fields(None, None).last_outcome, "secured");
        for _ in 0..Drill::GuardEdge.ready_frames() {
            session.advance_attempt(Observation::default());
        }
        assert_eq!(session.phase, Phase::Live);
        assert_eq!(session.practice_fields(None, None).last_outcome, "secured");
        session.discard_attempt();
        assert_eq!(session.phase, Phase::Place);
        assert_eq!(session.practice_fields(None, None).last_outcome, "secured");
        session.restart_drill();
        assert_eq!(session.practice_fields(None, None).last_outcome, "");
        assert_eq!(session.practice_fields(None, None).attempts, Some(0));
        assert_eq!(Session::new(Drill::GuardEdge, None).practice_fields(None, None).last_outcome, "");

        let mut unresolved = release(Drill::GuardEdge, None);
        for _ in 0..EDGE_TIMEOUT {
            unresolved.advance_attempt(Observation::default());
        }
        assert_eq!(unresolved.phase, Phase::Result(Outcome::Unresolved, RESULT_FRAMES));
        assert_eq!(unresolved.practice_fields(None, None).last_outcome, "unresolved");
        for _ in 0..RESULT_FRAMES {
            unresolved.advance_attempt(Observation::default());
        }
        assert_eq!(unresolved.practice_fields(None, None).last_outcome, "unresolved");
        assert_eq!(unresolved.practice_fields(None, None).attempts, Some(0));

        let mut juggler = release(Drill::Juggler, None);
        juggler.advance_attempt(Observation { grounded: true, ..Observation::default() });
        for _ in 0..RESULT_FRAMES {
            juggler.advance_attempt(Observation::default());
        }
        assert_eq!(juggler.practice_fields(None, None).last_outcome, "landed");
        juggler.restart_drill();
        assert_eq!(juggler.practice_fields(None, None).last_outcome, "");
    }

    #[test]
    fn juggler_publishes_percent_preview_and_airtime_result() {
        let stage = Stage::new(
            [-160.0, 150.0, 110.0, -85.0],
            [-160.0, 150.0, 110.0, -85.0],
            [[-60.0, 5.0], [80.0, 8.0]],
        ).unwrap();
        let mut wizard = Wizard::new(Drill::Juggler, stage, [0.0, 7.0], 60, (0, 0), None).unwrap();
        let mut session = release(Drill::Juggler, Some(1));
        assert_eq!(session.practice_fields(Some(wizard), None).wizard_step, "cpu");
        let initial = wizard.cursor();
        wizard.steer(stage, &btt::Pad { stick: [-1.0, 1.0], ..btt::Pad::default() });
        let moved = wizard.cursor();
        assert_ne!(moved, initial);
        wizard.advance();
        wizard.change_percent(10);
        let percent = session.practice_fields(Some(wizard), None);
        assert_eq!((percent.wizard_step, percent.wizard_value), ("percent", Some(70)));
        wizard.advance();
        assert_eq!(session.practice_fields(Some(wizard), None).wizard_step, "player");
        wizard.advance();
        let preview = session.practice_fields(Some(wizard), None);
        assert_eq!((preview.wizard_step, preview.wizard_value), ("preview", Some(70)));
        assert_eq!((preview.wizard_point, preview.wizard_player_point), (Some(moved), Some([0.0, 7.0])));

        session.advance_attempt(Observation { hit: true, ..Observation::default() });
        session.advance_attempt(Observation { grounded: true, ..Observation::default() });
        let result = session.practice_fields(None, Some(2));
        assert_eq!((result.phase, result.last_outcome), ("result", "landed"));
        assert_eq!((result.attempt_frames, result.hits, result.best), (Some(2), Some(1), Some(2)));
        let mut wire = String::new();
        crate::model::practice_state::snapshot(Some(Drill::Juggler.game()), result, [0; 8], &mut wire);
        for line in ["game=juggler", "phase=result", "last.outcome=landed", "attempt.frames=2", "hits=1", "best=2"] {
            assert!(wire.lines().any(|candidate| candidate == line));
        }
    }

    #[test]
    fn drill_behavior_between_ai_kinds_is_set_directly() {
        use BehaviorMenu::Closed;
        let nine = CpuBehavior::stock(9);
        for menu in 0..8u32 {
            let from = CpuBehavior { menu, level: 0 };
            let kind = from.control_type().unwrap();
            assert_eq!(nine.direct(kind, kind, true, Closed, BehaviorPause::Idle), Some(0), "start from menu {menu}");
            assert_eq!(from.direct(0, 0, true, Closed, BehaviorPause::Idle), Some(kind), "restore to menu {menu}");
        }
        // A half-applied type (the entry's copy and the AI disagree) is still between AI kinds.
        assert_eq!(nine.direct(1, 5, true, Closed, BehaviorPause::Idle), Some(0));
    }

    #[test]
    fn control_or_an_open_menu_takes_the_stock_pause_apply() {
        use BehaviorMenu::{Closed, Open, Transition};
        let (nine, control, idle) = (CpuBehavior::stock(9), CpuBehavior { menu: 8, level: 2 }, BehaviorPause::Idle);
        assert_eq!(control.direct(0, 0, true, Closed, idle), None, "to Control");
        assert_eq!(nine.direct(0x24, 0x24, false, Closed, idle), None, "from Control");
        assert_eq!(nine.direct(0x24, 1, true, Closed, idle), None);
        assert_eq!(nine.direct(1, 0x24, true, Closed, idle), None);
        assert_eq!(nine.direct(1, 1, false, Closed, idle), None, "the operator flag is not CPU");
        assert_eq!(nine.direct(1, 1, true, Open, idle), None, "the player's own pause applies it on resume");
        assert_eq!(nine.direct(1, 1, true, Transition, idle), None);
        assert_eq!(nine.direct(1, 1, true, Closed, BehaviorPause::Opening), None, "a pause transaction is in flight");
        assert_eq!(nine.direct(1, 1, true, Closed, BehaviorPause::Closing), None);
        assert_eq!(CpuBehavior { menu: 9, level: 0 }.direct(1, 1, true, Closed, idle), None, "not a menu value");
    }

    #[test]
    fn the_waiting_room_partner_is_a_stock_cpu_for_the_drill_and_gets_its_type_back() {
        struct Game { owner: usize, entry: u8, ai: u8, cpu: bool }
        fn poll(game: &mut Game, lease: &mut PartnerLease, level: Option<u8>) -> Option<u8> {
            let write = lease.step(level, game.owner, game.entry, game.ai, game.cpu);
            if let Some(control) = write {
                game.entry = control;
                game.ai = control;
            }
            write
        }

        let mut game = Game { owner: 1, entry: 7, ai: 7, cpu: true };
        let mut lease = PartnerLease::new();
        assert_eq!(poll(&mut game, &mut lease, Some(9)), Some(0));
        assert_eq!(poll(&mut game, &mut lease, Some(9)), None);
        assert!(lease.held());
        assert_eq!(poll(&mut game, &mut lease, None), Some(7));
        assert_eq!(poll(&mut game, &mut lease, None), None);
        assert!(!lease.held());

        assert_eq!(poll(&mut game, &mut lease, Some(9)), Some(0));
        game.entry = 1;
        game.ai = 1;
        assert_eq!(poll(&mut game, &mut lease, Some(9)), Some(0));
        assert_eq!(poll(&mut game, &mut lease, None), Some(1));
        assert_eq!(poll(&mut game, &mut lease, None), None);
        assert!(!lease.held());

        game.entry = 0;
        game.ai = 0;
        assert_eq!(poll(&mut game, &mut lease, Some(9)), None);
        assert!(lease.held());
        assert_eq!(poll(&mut game, &mut lease, None), None);
        assert!(!lease.held());

        game.entry = 7;
        game.ai = 7;
        assert_eq!(poll(&mut game, &mut lease, Some(9)), Some(0));
        game.ai = 7;
        assert_eq!(poll(&mut game, &mut lease, Some(9)), Some(0));
        assert_eq!(poll(&mut game, &mut lease, None), Some(7));
        assert_eq!(poll(&mut game, &mut lease, None), None);

        for (entry, ai, cpu) in [(7, 7, false), (0x24, 7, true), (7, 0x24, true)] {
            let mut game = Game { owner: 1, entry, ai, cpu };
            let mut lease = PartnerLease::new();
            assert_eq!(poll(&mut game, &mut lease, Some(9)), None);
            assert!(!lease.held());
            assert_eq!(poll(&mut game, &mut lease, None), None);

            let mut held = PartnerLease::new();
            assert_eq!(held.step(Some(9), 1, 7, 7, true), Some(0));
            assert_eq!(held.step(None, 1, entry, ai, cpu), None);
            assert!(held.held());
        }
        let mut lease = PartnerLease::new();
        assert_eq!(lease.step(Some(9), 1, 7, 7, true), Some(0));
        assert_eq!(lease.step(None, 2, 1, 1, true), None);
        assert!(!lease.held());
    }

    #[test]
    fn the_rooms_type_follows_the_drills_fighter_swap() {
        for room_type in [1, 0x22] {
            let mut lease = PartnerLease::new();
            assert_eq!(lease.step(Some(9), 1, room_type, room_type, true), Some(0));
            assert_eq!(lease.step(Some(9), 2, 0, 0, true), None);
            assert!(lease.held());
            assert_eq!(lease.step(None, 2, 0, 0, true), Some(room_type));
            assert_eq!(lease.step(None, 3, 0, 0, true), Some(room_type));
            assert_eq!(lease.step(None, 3, room_type, room_type, true), None);
            assert!(!lease.held());
        }

        let mut lease = PartnerLease::new();
        assert_eq!(lease.step(Some(9), 1, 1, 1, true), Some(0));
        assert_eq!(lease.step(Some(9), 2, 0x22, 0x22, true), Some(0));
        assert_eq!(lease.step(None, 2, 0, 0, true), Some(0x22));

        let mut lease = PartnerLease::new();
        assert_eq!(lease.step(Some(9), 1, 1, 1, true), Some(0));
        assert_eq!(lease.step(Some(9), 2, 0, 1, true), Some(0));
        assert!(lease.held());
        assert_eq!(lease.step(None, 2, 0, 0, true), Some(1));

        let mut lease = PartnerLease::new();
        lease.absent(None, false);
        assert!(!lease.held());
        assert_eq!(lease.step(Some(9), 1, 1, 1, true), Some(0));
        lease.absent(Some(9), false);
        assert!(lease.held());
        lease.absent(None, true);
        assert!(lease.held());
        assert_eq!(lease.step(None, 2, 0, 0, true), Some(1));
        lease.absent(None, false);
        assert!(!lease.held());
    }

    #[test]
    fn lobby_practice_off_gives_the_partner_back_first_and_a_departure_writes_nothing() {
        use crate::model::lobby_flag::{self, FlagClock, Scene};
        use crate::model::edge_juggle::picker::{self, Settled, Tick};
        use crate::model::trio::FighterLook;
        let original_look = FighterLook::exact(0x2b, 5).unwrap();
        let drill_look = FighterLook::exact(0x56, 3).unwrap();
        let requested = drill_look.fighter.encoded();
        let room = Scene { initialized: true, melee: 0x0d, mode: 0x0701_0100 };
        let battle = Scene { initialized: true, melee: 0x0e, mode: 0x0701_0101 };
        let ready = || FlagClock { last_key: lobby_flag::scene_key(room), ui_ready: true, was_active: true };
        let held = || {
            let mut lease = PartnerLease::new();
            assert_eq!(lease.step(Some(9), 1, 7, 7, true), Some(0));
            lease
        };
        for draw_first in [false, true] {
            let mut clock = ready();
            clock.ui_ready = !draw_first;
            let mut lease = held();
            let mut entry = 0;
            let mut ai = 0;
            let mut original = Some(original_look);
            let mut observed = Some(drill_look);
            let mut selected = Some(requested);
            let mut settled = Settled::new(selected);
            let mut releasing = false;
            let mut stops = 0;
            let mut behavior_writes = Vec::new();
            let mut fighter_requests = Vec::new();
            let mut ended = false;
            for tick in 0..10 {
                let holds = selected.is_some() || lease.held() || original.is_some();
                let (on, next_releasing, stop) = lobby_flag::release(false, clock.was_active, holds, releasing);
                releasing = next_releasing;
                let (next, decision) = lobby_flag::step(lobby_flag::released_clock(clock, releasing), Some(room), on);
                clock = next;
                if !decision.active {
                    assert!(!holds && !stop);
                    ended = true;
                    break;
                }
                if stop {
                    stops += 1;
                    assert_eq!(tick, 0);
                    selected = None;
                }
                if let Some(value) = lease.step(selected.map(|_| 9), 1, entry, ai, true) {
                    behavior_writes.push(value);
                    entry = value;
                    ai = value;
                }
                let (next, tick) = picker::tick(settled, selected, original, true, || false, || observed);
                settled = next;
                if let Tick::Serve { target, observed: seen, step } = tick {
                    if step.request {
                        fighter_requests.push(target);
                        observed = Some(target);
                    } else if seen.is_some() && selected.is_none() {
                        original = None;
                    }
                }
            }
            assert!(ended);
            assert_eq!(stops, 1);
            assert_eq!(behavior_writes, [7]);
            assert!(!lease.held());
            assert_eq!(fighter_requests, [original_look]);
            assert_eq!(original, None);
        }

        for (setting, releasing) in [(true, false), (false, true)] {
            let clock = ready();
            let mut lease = held();
            assert!(lease.held());
            let (on, _, _) = lobby_flag::release(setting, clock.was_active, true, releasing);
            let (_, decision) = lobby_flag::step(clock, Some(battle), on);
            assert!(!decision.active);
            lease = PartnerLease::new();
            assert!(!lease.held());
            let (_, tick) = picker::tick(Settled::new(Some(requested)), None, Some(original_look), false, || false, || Some(drill_look));
            assert_eq!(tick, Tick::Left);
        }
        for replaced in [false, true] {
            let mut blocked = held();
            let mut clock = ready();
            let mut releasing = false;
            for tick in 0..20_001 {
                let (on, next_releasing, stop) = lobby_flag::release(false, clock.was_active, blocked.held(), releasing);
                releasing = next_releasing;
                let (next, decision) = lobby_flag::step(clock, Some(room), on);
                clock = next;
                assert!(decision.active);
                assert_eq!(stop, tick == 0);
                assert_eq!(blocked.step(None, 1, 0, 0, false), None);
                assert!(blocked.held());
            }
            assert!(blocked.held());
            if replaced {
                assert_eq!(blocked.step(None, 2, 0, 0, true), Some(7));
                assert!(blocked.held());
                assert_eq!(blocked.step(None, 2, 7, 7, true), None);
                assert!(!blocked.held());
                let (on, releasing, stop) = lobby_flag::release(false, clock.was_active, blocked.held(), releasing);
                assert_eq!((on, releasing, stop), (false, false, false));
                let (_, decision) = lobby_flag::step(clock, Some(room), on);
                assert!(!decision.active);
            } else {
                let (on, _, _) = lobby_flag::release(false, clock.was_active, blocked.held(), releasing);
                let (_, decision) = lobby_flag::step(clock, Some(battle), on);
                assert!(!decision.active);
                blocked = PartnerLease::new();
                assert!(!blocked.held());
            }
        }
    }

    #[test]
    fn a_drill_between_ai_kinds_never_asks_for_the_pause() {
        // The game as the drill's poll sees it, and one poll written the way `step_drill_panel` composes the model.
        struct Game { panel: CpuBehavior, entry: u8, ai: u8, cpu: bool }
        fn poll(game: &mut Game, lease: &mut BehaviorLease, pause: &mut BehaviorPause, level: Option<u8>) -> bool {
            let applied = game.panel.applied(game.entry, game.ai, game.cpu);
            let desired = lease.step(level, 7, game.panel, applied);
            let needs_stock = desired.is_some_and(|d| !applied || d.menu != game.panel.menu);
            if let Some((d, control)) = desired.filter(|_| needs_stock)
                .and_then(|d| Some((d, d.direct(game.entry, game.ai, game.cpu, BehaviorMenu::Closed, *pause)?)))
            {
                (game.ai, game.entry, game.panel) = (control, control, d);
                return false;
            }
            if let Some(d) = desired.filter(|_| !needs_stock) { game.panel = d; }
            pause.pulse(needs_stock, BehaviorMenu::Closed, true)
        }
        for menu in 0..8u32 {
            let original = CpuBehavior { menu, level: 2 };
            let kind = original.control_type().unwrap();
            let mut game = Game { panel: original, entry: kind, ai: kind, cpu: true };
            let (mut lease, mut pause) = (BehaviorLease::new(), BehaviorPause::Idle);
            for _ in 0..4 { assert!(!poll(&mut game, &mut lease, &mut pause, Some(9)), "start, menu {menu}"); }
            assert_eq!((game.panel, game.entry, game.ai), (CpuBehavior::stock(9), 0, 0), "menu {menu}");
            assert!(lease.held());
            for _ in 0..4 { assert!(!poll(&mut game, &mut lease, &mut pause, None), "stop, menu {menu}"); }
            assert_eq!((game.panel, game.entry, game.ai), (original, kind, kind), "menu {menu}");
            assert!(!lease.held());
        }
        // Control still asks for the stock pause.
        let mut game = Game { panel: CpuBehavior { menu: 8, level: 2 }, entry: 0x24, ai: 0x24, cpu: false };
        let (mut lease, mut pause) = (BehaviorLease::new(), BehaviorPause::Idle);
        assert!(poll(&mut game, &mut lease, &mut pause, Some(9)));
        assert_eq!((game.entry, game.ai), (0x24, 0x24), "nothing written outside the pause");
    }

    #[test]
    fn cpu_behavior_returns_to_its_saved_value_after_a_load() {
        let original = CpuBehavior { menu: 0, level: 3 };
        let changed_in_pause = CpuBehavior { menu: 4, level: 3 };
        let mut lease = BehaviorLease::new();
        assert_eq!(lease.step(Some(9), 1, original, true), Some(CpuBehavior::stock(9)));
        assert_eq!(lease.step(Some(9), 1, CpuBehavior::stock(9), true), None);
        assert_eq!(lease.step(Some(9), 1, changed_in_pause, true), Some(CpuBehavior::stock(9)));
        assert_eq!(lease.step(None, 1, CpuBehavior::stock(9), true), Some(original));
        assert_eq!(lease.step(None, 1, original, true), None);
    }

    #[test]
    fn cpu_behavior_control_restore_waits_for_stock_apply() {
        let control = CpuBehavior { menu: 8, level: 2 };
        let cpu = CpuBehavior::stock(9);
        let mut lease = BehaviorLease::new();
        assert!(control.applied(0x24, 0x24, false));
        assert_eq!(lease.step(Some(9), 1, control, true), Some(cpu));
        assert_eq!(lease.step(Some(9), 1, cpu, cpu.applied(0, 0, false)), Some(cpu));
        assert_eq!(lease.step(Some(9), 1, cpu, cpu.applied(0, 0, true)), None);
        assert_eq!(lease.step(None, 1, cpu, true), Some(control));
        assert!(lease.held(), "the restore stays owned until stock acknowledges Control");
        assert_eq!(lease.step(None, 1, control, control.applied(0x24, 0x24, true)), Some(control));
        assert_eq!(lease.step(None, 1, control, control.applied(0x24, 0x24, false)), None);
        assert!(!lease.held());
    }

    #[test]
    fn cpu_behavior_does_not_write_the_old_settings_to_a_replaced_panel() {
        let a = CpuBehavior { menu: 0, level: 2 };
        let b = CpuBehavior { menu: 5, level: 4 };
        let mut lease = BehaviorLease::new();
        assert_eq!(lease.step(Some(9), 1, a, true), Some(CpuBehavior::stock(9)));
        assert_eq!(lease.step(None, 2, b, true), None);
        assert_eq!(lease.step(Some(9), 2, b, true), Some(CpuBehavior::stock(9)));
        assert_eq!(lease.step(None, 2, CpuBehavior::stock(9), true), Some(b));
    }

    #[test]
    fn behavior_pause_pulses_once_per_edge_and_leaves_a_player_pause_open() {
        use BehaviorMenu::{Closed, Open, Transition};
        let mut pause = BehaviorPause::Idle;
        assert!(!pause.pulse(true, Open, true));
        assert!(!pause.pulse(true, Closed, false));
        assert!(pause.pulse(true, Closed, true));
        assert!(!pause.pulse(true, Closed, true));
        assert!(!pause.pulse(true, Open, false));
        assert!(pause.pulse(false, Open, true));
        assert!(!pause.pulse(false, Open, true));
        assert!(!pause.pulse(true, Transition, true));
        assert!(!pause.pulse(false, Closed, true));
        assert!(!pause.pulse(false, Closed, true));
    }

    #[test]
    fn behavior_resume_waits_for_stock_pause_input() {
        let mut pause = BehaviorPause::Idle;
        assert!(pause.pulse(true, BehaviorMenu::from_stock(2, false), true));
        assert!(
            !pause.pulse(true, BehaviorMenu::from_stock(3, true), true),
            "the moving pause pane appears before stock accepts resume"
        );
        assert!(pause.pulse(true, BehaviorMenu::from_stock(5, true), true));
        assert!(!pause.pulse(true, BehaviorMenu::from_stock(21, false), true));
        assert!(!pause.pulse(true, BehaviorMenu::from_stock(2, false), true));
        assert!(pause.pulse(true, BehaviorMenu::from_stock(2, false), true), "a subsequent transaction can open");
    }

    #[test]
    fn reaction_setting_three_values() {
        assert_eq!(Reaction::from_settings(0, 29).frames(), 0);
        assert_eq!(Reaction::from_settings(1, 0).frames(), 12);
        assert_eq!(Reaction::from_settings(2, 0).frames(), 1);
        assert_eq!(Reaction::from_settings(2, 29).frames(), 30);
        assert_eq!(Reaction::from_settings(2, usize::MAX).frames(), 30);
    }

    #[test]
    fn drill_status_uses_the_existing_standing_notice_lifetime() {
        // The text is only posted again when it changes. A player can leave the
        // wizard on one step, or the finished set on screen, for several seconds.
        let adapter = include_str!("../runtime/features/edge_juggle.rs");
        assert!(
            adapter.contains("notices::upsert(NOTICE, header, text.as_str(), u16::MAX, DEFAULT_COLOR)"),
            "an unchanged drill notice must survive the ordinary transient notice lifetime"
        );
    }

    #[test]
    fn edge_wizard_cursor_uses_the_blast_box() {
        let stage = Stage::new([-160.0, 150.0, 110.0, -85.0], [-160.0, 150.0, 110.0, -85.0], [[-60.0, 5.0], [80.0, 8.0]]).unwrap();
        for (start, expected) in [
            ([300.0, 70.0], [149.0, 70.0]),
            ([0.0, -100.0], [0.0, -84.0]),
            ([0.0, -20.0], [0.0, -20.0]),
            ([200.0, 180.0], [149.0, 109.0]),
        ] {
            assert_eq!(stage.edge_cursor(start), Some(expected));
        }
        assert_eq!(stage.edge_cursor([f32::NAN, 0.0]), None);
    }

    #[test]
    fn edge_player_cursor_reverses_immediately_after_the_yoshi_story_lip() {
        let stage = Stage::new(
            [-180.0, 180.0, 120.0, -90.0],
            [-160.0, 160.0, 118.0, -80.0],
            [[-68.0, -4.25], [68.0, -4.25]],
        ).unwrap();
        for side in [-1.0, 1.0] {
            let lip = [side * (68.0 - PLAYER_INSET), -4.25];
            let outside = [side * 130.0, -4.25];
            let cursor = stage.player_cursor(Drill::GuardEdge, outside).unwrap();
            assert_eq!(
                stage.player_cursor(Drill::GuardEdge, [cursor[0] - side * 2.0, cursor[1]]),
                Some([side * (68.0 - PLAYER_INSET - 2.0), -4.25]),
            );
            assert_eq!(cursor, lip);
            assert_eq!(stage.player_cursor(Drill::Juggler, outside), Some(outside));
        }
    }

    #[test]
    fn guard_player_point_stops_outside_the_teeter_range_of_each_floor_end() {
        // GroundModule::is_ottotto includes two 0.1 margins.
        const TEETER_RANGE: f32 = 0.86 + 0.1 + 0.1;
        let stage = Stage::new(
            [-230.0, 230.0, 185.0, -140.0], [-160.0, 160.0, 100.0, -110.0],
            [[-79.9856, 0.0], [79.9893, 0.0]],
        ).unwrap();
        for (outside, inside, expected, literal) in [
            ([-150.0, 4.0], [-79.9856_f32 + 1.5, 4.0],
             [-79.9856_f32 + PLAYER_INSET, 4.0], [-79.9856_f32 + 1.25, 4.0]),
            ([150.0, 4.0], [79.9893_f32 - 1.5, 4.0],
             [79.9893_f32 - PLAYER_INSET, 4.0], [79.9893_f32 - 1.25, 4.0]),
        ] {
            assert_eq!(stage.player_cursor(Drill::GuardEdge, outside), Some(expected));
            assert_eq!(expected, literal);
            assert_eq!(stage.player_cursor(Drill::GuardEdge, inside), Some(inside));
            assert_eq!(stage.player_cursor(Drill::Juggler, outside), Some(outside));
        }
        assert!(std::hint::black_box(PLAYER_INSET > TEETER_RANGE));
    }

    #[test]
    fn a_main_floor_narrower_than_two_insets_keeps_the_player_on_its_middle() {
        let stage = Stage::new(
            [-10.0, 10.0, 10.0, -10.0], [-9.0, 9.0, 9.0, -9.0],
            [[-0.5, 0.0], [1.0, 0.0]],
        ).unwrap();
        for x in [-8.0, 0.0, 8.0] {
            assert_eq!(stage.player_cursor(Drill::GuardEdge, [x, 0.0]), Some([0.25, 0.0]));
            assert_eq!(stage.player_cursor(Drill::Juggler, [x, 0.0]), Some([x, 0.0]));
        }
        let exactly_two_insets = Stage::new(
            [-10.0, 10.0, 10.0, -10.0], [-9.0, 9.0, 9.0, -9.0],
            [[-PLAYER_INSET, 0.0], [PLAYER_INSET, 0.0]],
        ).unwrap();
        assert_eq!(exactly_two_insets.player_cursor(Drill::GuardEdge, [8.0, 0.0]), Some([0.0, 0.0]));
        let wide_enough = Stage::new(
            [-10.0, 10.0, 10.0, -10.0], [-9.0, 9.0, 9.0, -9.0],
            [[-2.0, 0.0], [2.0, 0.0]],
        ).unwrap();
        assert_eq!(wide_enough.player_cursor(Drill::GuardEdge, [8.0, 0.0]), Some([2.0 - PLAYER_INSET, 0.0]));
    }

    fn player_stage() -> Stage {
        Stage::new(
            [-230.0, 230.0, 185.0, -140.0], [-160.0, 160.0, 100.0, -110.0],
            [[-79.9856, 0.0], [79.9893, 0.0]],
        ).unwrap()
    }

    fn player_wizard(drill: Drill, stage: Stage) -> Wizard {
        let mut w = Wizard::new(drill, stage, [0.0, 0.0], 60, (0, 0), None).unwrap();
        assert_eq!(w.floor_at, w.cursor());
        w.advance();
        if drill == Drill::Juggler {
            w.advance();
        }
        assert_eq!(w.step, WizardStep::Player);
        assert_eq!(w.floor_at, w.cursor());
        w
    }

    fn player_floor_sample([x, _]: [f32; 2]) -> Option<[f32; 2]> {
        (-79.9856..=79.9893).contains(&x).then_some([x, 0.0])
    }

    fn player_frame(
        w: &mut Wizard, stage: Stage, stick: [f32; 2], held: u16,
        sample: impl FnMut([f32; 2]) -> Option<[f32; 2]>,
    ) -> bool {
        w.steer(stage, &btt::Pad { stick, held, ..btt::Pad::default() });
        w.settle_player(sample)
    }

    #[test]
    fn a_juggler_player_cursor_stays_where_its_floor_was_read() {
        let stage = player_stage();
        let mut w = player_wizard(Drill::Juggler, stage);
        let mut all_placed = true;
        for _ in 0..64 {
            all_placed &= player_frame(&mut w, stage, [-1.0, 0.0], 0, player_floor_sample);
        }
        assert_eq!(w.cursor(), [-78.0, 0.0]);
        assert_eq!(w.setup.p1, [-78.0, 0.0]);
        assert!(all_placed);
        let mut right = w;
        let right_key = 1 << crate::model::chords::logical::DPAD_RIGHT;
        assert!(player_frame(&mut right, stage, [0.0; 2], right_key, player_floor_sample));
        assert_eq!(right.cursor(), [-77.0, 0.0]);
        assert_eq!(right.setup.p1, [-77.0, 0.0]);
        assert!(player_frame(&mut w, stage, [1.0, 0.0], 0, player_floor_sample));
        assert_eq!(w.cursor(), [-76.0, 0.0]);
        assert_eq!(w.setup.p1, [-76.0, 0.0]);
    }

    #[test]
    fn a_dpad_step_reaches_the_last_whole_unit_of_a_floor() {
        use crate::model::chords::logical::DPAD_LEFT;

        let stage = player_stage();
        let mut w = player_wizard(Drill::Juggler, stage);
        for _ in 0..64 {
            player_frame(&mut w, stage, [-1.0, 0.0], 0, player_floor_sample);
        }
        let left = 1 << DPAD_LEFT;
        assert!(player_frame(&mut w, stage, [0.0; 2], left, player_floor_sample));
        assert_eq!(w.cursor(), [-79.0, 0.0]);
        assert_eq!(w.setup.p1, [-79.0, 0.0]);
        assert!(player_frame(&mut w, stage, [0.0; 2], 0, player_floor_sample));
        assert!(player_frame(&mut w, stage, [0.0; 2], left, player_floor_sample));
        assert_eq!(w.cursor(), [-79.0, 0.0]);
        assert_eq!(w.setup.p1, [-79.0, 0.0]);

        let mut repeat = player_wizard(Drill::Juggler, stage);
        for _ in 0..20 {
            assert!(player_frame(&mut repeat, stage, [0.0; 2], left, player_floor_sample));
        }
        assert_eq!(repeat.cursor(), [-4.0, 0.0]);
        assert_eq!(repeat.setup.p1, [-4.0, 0.0]);
    }

    // A floor read can miss where a floor meets a wall (the removed lip case); this pins cursor behavior, not a fix.
    #[test]
    fn a_floor_read_that_misses_at_one_x_undoes_a_step_that_lands_on_it() {
        use crate::model::chords::logical::DPAD_LEFT;

        let stage = player_stage();
        let mut w = player_wizard(Drill::Juggler, stage);
        let floor = |point: [f32; 2]| {
            if point[0] == -40.0 { None } else { player_floor_sample(point) }
        };
        for _ in 0..19 {
            assert!(player_frame(&mut w, stage, [-1.0, 0.0], 0, floor));
        }
        let left = 1 << DPAD_LEFT;
        assert!(player_frame(&mut w, stage, [0.0; 2], left, floor));
        assert_eq!(w.cursor(), [-39.0, 0.0]);
        for _ in 0..2 {
            assert!(player_frame(&mut w, stage, [0.0; 2], 0, floor));
            assert!(player_frame(&mut w, stage, [0.0; 2], left, floor));
            assert_eq!(w.cursor(), [-39.0, 0.0]);
            assert_eq!(w.setup.p1, [-39.0, 0.0]);
        }
        assert!(player_frame(&mut w, stage, [-1.0, 0.0], 0, floor));
        assert_eq!(w.cursor(), [-41.0, 0.0]);
        assert_eq!(w.setup.p1, [-41.0, 0.0]);
    }

    #[test]
    fn a_player_point_whose_floor_is_gone_is_refused() {
        let stage = player_stage();
        let mut w = player_wizard(Drill::Juggler, stage);
        assert!(w.settle_player(player_floor_sample));
        let (cursor, p1) = (w.cursor(), w.setup.p1);
        assert!(!w.settle_player(|_| None));
        assert_eq!((w.cursor(), w.setup.p1), (cursor, p1));
        assert!(!player_frame(&mut w, stage, [1.0, 0.0], 0, |_| None));
        assert_eq!((w.cursor(), w.setup.p1), (cursor, p1));
    }

    #[test]
    fn a_guard_player_cursor_on_a_point_with_no_floor_goes_back_to_its_last_floor() {
        let stage = player_stage();
        let mut w = player_wizard(Drill::GuardEdge, stage);
        let stop = stage.ledges[0][0] + PLAYER_INSET;
        let floor = |point: [f32; 2]| {
            if point[0] == stop { None } else { player_floor_sample(point) }
        };
        let mut all_placed = true;
        for _ in 0..64 {
            all_placed &= player_frame(&mut w, stage, [-1.0, 0.0], 0, floor);
        }
        assert_eq!(w.cursor(), [-78.0, 0.0]);
        assert_eq!(w.setup.p1, [-78.0, 0.0]);
        assert!(all_placed);
    }

    #[test]
    fn both_ice_climbers_yield_cpu_settings_but_only_primary_owns_the_pad() {
        use crate::model::cpu::role::FighterKey;

        let primary = FighterKey::new(1, false).unwrap();
        let partner = FighterKey::new(1, true).unwrap();
        for key in [primary, partner] {
            assert!(suspends_cpu_settings(true, key, 1));
            assert!(!suspends_cpu_settings(false, key, 1));
        }
        for entry in [0, 2, 4] {
            assert!(!suspends_cpu_settings(true, FighterKey::new(entry, false).unwrap(), 1));
        }
        for partner in [false, true] {
            assert!(suspends_cpu_settings(true, FighterKey::new(4, partner).unwrap(), 4));
            assert!(!suspends_cpu_settings(false, FighterKey::new(4, partner).unwrap(), 4));
            assert!(!suspends_cpu_settings(true, FighterKey::new(1, partner).unwrap(), 4));
        }
        assert!(drill_owns_pad(true, false));
        assert!(!drill_owns_pad(false, false));
    }

    #[test]
    fn pre_release_drift_and_jump_cannot_spend_recovery_resources() {
        use perfect::{Correction, FLICK_JUMP, JUMP, SPECIAL};

        let stock = FLICK_JUMP | JUMP | SPECIAL;
        let neutral = Some(Correction {
            stick: Some([0.0, 0.0]),
            release: JUMP | SPECIAL,
            ..Correction::default()
        });
        for drill in [Drill::GuardEdge, Drill::Juggler] {
            let mut session = Session::new(drill, None);
            assert_eq!(session.phase.held_pad(stock), neutral);
            session.placed();
            for _ in 0..drill.ready_frames() {
                assert_eq!(session.phase.held_pad(stock), neutral);
                session.advance_attempt(Observation::default());
            }
            assert_eq!(session.phase, Phase::Live);
            assert_eq!(session.phase.held_pad(stock), None);
        }
    }

    #[test]
    fn attempt_trace_follows_release_and_first_scored_contact() {
        let mut session = Session::new(Drill::GuardEdge, Some(2));
        session.placed();
        let before = session.phase;
        session.advance_attempt(Observation::default());
        assert_eq!(session.trace_event(before), None);
        session = release(Drill::GuardEdge, Some(2));
        assert_eq!(session.trace_event(Phase::Ready(1)), Some((1, 0)));
        assert_eq!(session.trace_event(Phase::Live), None);

        session.advance_attempt(Observation { grounded: true, ..Observation::default() });
        assert_eq!(session.trace_event(Phase::Live), Some((1, 3)));
        assert_eq!(session.frames, 1);
        let before = session.phase;
        session.advance_attempt(Observation { cliff_catch: true, ..Observation::default() });
        assert_eq!(session.trace_event(before), None);

        let mut juggle = release(Drill::Juggler, None);
        juggle.advance_attempt(Observation { dead_or_rebirthing: true, ..Observation::default() });
        assert_eq!(juggle.trace_event(Phase::Live), Some((1, 7)));

        let mut timeout = release(Drill::GuardEdge, None);
        for _ in 0..EDGE_TIMEOUT {
            timeout.advance_attempt(Observation::default());
        }
        assert_eq!(timeout.trace_event(Phase::Live), Some((1, 4)));
        assert_eq!(timeout.attempts, 0);
    }

    #[test]
    fn edge_scores_ko_and_waits_for_respawn() {
        let mut session = release(Drill::GuardEdge, None);
        let dead = Observation { dead_or_rebirthing: true, player_back: true, ..Observation::default() };
        session.advance_attempt(dead);
        assert_eq!((session.secured, session.attempts, session.streak), (1, 1, 1));
        let bests = &mut [None; 4];
        assert_eq!(session.record_result(bests, 42), Some(1));
        for _ in 0..=RESULT_FRAMES {
            session.advance_attempt(dead);
        }
        assert_eq!(session.phase, Phase::Result(Outcome::Secured, 0));
        session.advance_attempt(Observation::default());
        assert_eq!(session.phase, Phase::Place);
        session.restart_drill();
        assert_eq!(session, Session::new(Drill::GuardEdge, None));
        assert_eq!(super::super::practice_games::best_time(bests, 42), Some(1));
    }

    #[test]
    fn edge_timeout_does_not_spend_an_attempt() {
        let mut session = release(Drill::GuardEdge, Some(10));
        for _ in 0..EDGE_TIMEOUT {
            session.advance_attempt(Observation::default());
        }
        assert_eq!(session.phase, Phase::Result(Outcome::Unresolved, RESULT_FRAMES));
        assert_eq!((session.secured, session.attempts), (0, 0));
    }

    #[test]
    fn the_pointer_steps_are_the_ones_that_show_the_cpu_coordinates() {
        let stage = Stage::new(
            [-230.0, 230.0, 185.0, -140.0], [-160.0, 160.0, 100.0, -110.0],
            [[-80.0, 0.0], [80.0, 0.0]],
        ).unwrap();
        let steps = |drill| {
            let mut wizard = Wizard::new(drill, stage, [0.0; 2], 100, (0, 0), None).unwrap();
            [(); 4].map(|()| {
                let seen = (wizard.step, wizard.marks().pointer.is_some());
                wizard.advance();
                seen
            })
        };
        assert_eq!(steps(Drill::GuardEdge), [
            (WizardStep::Cpu, true), (WizardStep::Player, false), (WizardStep::Preview, true), (WizardStep::Preview, true),
        ]);
        assert_eq!(steps(Drill::Juggler), [
            (WizardStep::Cpu, true), (WizardStep::Percent, false), (WizardStep::Player, false), (WizardStep::Preview, true),
        ]);
    }

    #[test]
    fn a_moved_start_stays_as_set_even_back_on_its_default() {
        let stage = Stage::new(
            [-230.0, 230.0, 185.0, -140.0], [-160.0, 160.0, 100.0, -110.0],
            [[-80.0, 0.0], [80.0, 0.0]],
        ).unwrap();
        let key = (0, 0);
        let fresh = Wizard::new(Drill::GuardEdge, stage, [0.0; 2], 100, key, None).unwrap();
        let diddy = Wizard::new(Drill::GuardEdge, stage, [0.0; 2], 100, key, Some(perfect::diddy::KIND)).unwrap();
        let default = fresh.setup.cpu;
        assert_ne!(default, diddy.setup.cpu);

        let mut a = fresh;
        a.steer(stage, &btt::Pad::default());
        a.steer(stage, &btt::Pad { stick: [f32::NAN, 0.0], ..btt::Pad::default() });
        assert_eq!(a, fresh);
        assert!(a.unmoved());

        a.steer(stage, &btt::Pad { stick: [1.0, 0.0], ..btt::Pad::default() });
        assert_ne!(a.setup.cpu, default);
        a.steer(stage, &btt::Pad { stick: [-1.0, 0.0], ..btt::Pad::default() });
        assert_eq!(a.setup.cpu, default);
        assert!(!a.unmoved());
        assert_eq!(diddy.remembered(stage, a.setup, a.unmoved()).cpu, default);

        let mut b = a;
        b.set_side_default(stage, true);
        assert!(b.unmoved());

        let mut c = a;
        c.step = WizardStep::Cpu;
        c.back_to_defaults(fresh.setup);
        assert!(c.unmoved());
        assert_eq!((c.setup, c.step), (fresh.setup, WizardStep::Preview));
        assert_eq!(diddy.remembered(stage, c.setup, c.unmoved()).cpu, diddy.setup.cpu);
    }

    #[test]
    fn unmoved_remembered_start_follows_the_current_fighter() {
        let stage = Stage::new(
            [-230.0, 230.0, 185.0, -140.0], [-160.0, 160.0, 100.0, -110.0],
            [[-80.0, 0.0], [80.0, 0.0]],
        ).unwrap();
        let key = (0, 0);
        let mut a = Wizard::new(Drill::GuardEdge, stage, [0.0; 2], 100, key, None).unwrap();
        let diddy = Wizard::new(Drill::GuardEdge, stage, [0.0; 2], 100, key, Some(perfect::diddy::KIND)).unwrap();
        assert_eq!(diddy.setup.cpu, [-94.0, -30.0]);
        assert_ne!(a.setup.cpu, diddy.setup.cpu);
        assert_eq!(diddy.remembered(stage, a.setup, true).cpu, diddy.setup.cpu);
        assert!(a.unmoved());
        assert_eq!(diddy.remembered(stage, a.setup, false).cpu, a.setup.cpu);
        a.steer(stage, &btt::Pad { stick: [1.0, 0.0], ..btt::Pad::default() });
        assert!(!a.unmoved());
        a.set_side_default(stage, true);
        assert_eq!(stage.side(a.setup.cpu[0]), 1);
        assert!(a.unmoved());
        let mut right_diddy = diddy;
        right_diddy.set_side_default(stage, true);
        assert_eq!(diddy.remembered(stage, a.setup, true).cpu, right_diddy.setup.cpu);
        let juggler = Wizard::new(Drill::Juggler, stage, [0.0; 2], 100, key, None).unwrap();
        assert!(!juggler.unmoved());

        let lucario_100 = Wizard::new(Drill::GuardEdge, stage, [0.0; 2], 100, key, Some(perfect::lucario::KIND)).unwrap();
        let lucario_130 = Wizard::new(Drill::GuardEdge, stage, [0.0; 2], 130, key, Some(perfect::lucario::KIND)).unwrap();
        assert!(lucario_100.unmoved());
        assert_ne!(lucario_100.setup.cpu, lucario_130.setup.cpu);
        assert_eq!(lucario_130.remembered(stage, lucario_100.setup, true).cpu, lucario_130.setup.cpu);
    }

    #[test]
    fn diddy_lower_wizard_defaults_to_the_measured_rocketbarrel_release() {
        let stage = Stage::new(
            [-230.0, 230.0, 185.0, -140.0], [-160.0, 160.0, 100.0, -110.0],
            [[-80.0, 0.0], [80.0, 0.0]],
        ).unwrap();
        for key in [(0, 0), (3, 0), (311, 0)] {
            let mut wizard = Wizard::new(Drill::GuardEdge, stage, [0.0; 2], 100, key, Some(0x27)).unwrap();
            assert_eq!(wizard.setup.cpu, [-94.0, -30.0], "{key:?}");
            wizard.set_side_default(stage, true);
            assert_eq!(wizard.setup.cpu, [94.0, -30.0], "{key:?}");
            wizard.set_side_default(stage, true);
            assert_eq!(wizard.setup.cpu, [-94.0, -30.0], "{key:?}");
        }
        for key in [(0, 1), (89, 0)] {
            let wizard = Wizard::new(Drill::GuardEdge, stage, [0.0; 2], 100, key, Some(0x27)).unwrap();
            assert_eq!(wizard.setup.cpu, stage.lower_middle(0).unwrap());
        }
    }

    #[test]
    fn link_starts_facing_away_on_each_proven_side() {
        let stage = Stage::new(
            [-230.0, 230.0, 185.0, -140.0], [-160.0, 160.0, 100.0, -110.0],
            [[-80.0, 0.0], [80.0, 0.0]],
        ).unwrap();
        let left = Setup { cpu: [-102.0, -2.0], p1: [0.0, 0.0], percent: 100 };
        let right = Setup { cpu: [118.0, 38.0], percent: 105, ..left };
        let facing = |drill, stage_key, start| {
            recovery_away_facing(drill, stage_key, stage, start, Some(perfect::link::KIND))
        };
        assert_eq!(facing(Drill::GuardEdge, (3, 0), left), Some(-1.0));
        assert_eq!(facing(Drill::GuardEdge, (3, 0), right), Some(1.0));
        for key in [(3, 0), (0, 0), (311, 0)] {
            assert_eq!(facing(Drill::GuardEdge, key, right), Some(1.0), "{key:?}");
        }
        assert_eq!(facing(Drill::GuardEdge, (3, 1), right), None);
        assert_eq!(facing(Drill::Juggler, (3, 0), right), None);
    }

    #[test]
    fn pyra_wizard_offers_the_low_jump_first_reference_from_both_difficulties() {
        let stage = Stage::new(
            [-230.0, 230.0, 185.0, -140.0], [-160.0, 160.0, 100.0, -110.0],
            [[-80.0, 0.0], [80.0, 0.0]],
        ).unwrap();
        for key in [(0, 0), (3, 0), (311, 0)] {
            let mut wizard = Wizard::new(
                Drill::GuardEdge, stage, [-75.0, 0.0], 60, key, Some(perfect::pyra::PYRA),
            ).unwrap();
            assert_eq!(wizard.setup.cpu, [-184.0, -50.0], "{key:?}");
            wizard.set_side_default(stage, true);
            assert_eq!(wizard.setup.cpu, stage.lower_middle(1).unwrap());
        }
        for (stage_key, fighter) in [((44, 0), perfect::pyra::PYRA), ((3, 0), perfect::pyra::MYTHRA)] {
            let wizard = Wizard::new(
                Drill::GuardEdge, stage, [0.0; 2], 60, stage_key, Some(fighter),
            ).unwrap();
            assert_eq!(wizard.setup.cpu, stage.lower_middle(0).unwrap());
        }
    }

    #[test]
    fn steve_wizard_places_the_left_elytra_release_in_a_flown_column() {
        let stage = Stage::new(
            [-230.0, 230.0, 185.0, -140.0], [-160.0, 160.0, 100.0, -110.0],
            [[-80.0, 0.0], [80.0, 0.0]],
        ).unwrap();
        for key in [(0, 0), (3, 0), (311, 0)] {
            let mut wizard = Wizard::new(Drill::GuardEdge, stage, [0.0; 2], 60, key, Some(0x58)).unwrap();
            assert_eq!(wizard.setup.cpu, [-98.0, 30.0], "native stage {key:?}");
            wizard.set_side_default(stage, true);
            assert_eq!(wizard.setup.cpu, stage.lower_middle(1).unwrap());
        }
    }

    #[test]
    fn incineroar_upper_left_wizard_offers_the_measured_long_whip_start() {
        let stage = Stage::new(
            [-230.0, 230.0, 185.0, -140.0], [-160.0, 160.0, 100.0, -110.0],
            [[-80.0, 0.0], [80.0, 0.0]],
        ).unwrap();
        for key in [(0, 0), (3, 0), (311, 0)] {
            let mut wizard = Wizard::new(Drill::GuardEdge, stage, [0.0; 2], 60, key, Some(0x47)).unwrap();
            assert_eq!(wizard.setup.cpu, [-190.0, 10.0], "native stage {key:?}");
            wizard.set_side_default(stage, true);
            assert_eq!(wizard.setup.cpu, stage.lower_middle(1).unwrap());
        }
    }

    #[test]
    fn lucario_default_shares_the_flown_starts_at_measured_aura() {
        let stage = Stage::new(
            [-230.0, 230.0, 185.0, -140.0], [-160.0, 160.0, 100.0, -110.0],
            [[-80.0, 0.0], [80.0, 0.0]],
        ).unwrap();
        for key in [(0, 0), (3, 0), (311, 0)] {
            for (damage, expected) in [(100, [-102.0, -14.0]), (130, [-102.0, -22.0])] {
                let wizard = Wizard::new(Drill::GuardEdge, stage, [0.0; 2], damage, key, Some(0x2c)).unwrap();
                assert_eq!(wizard.setup.cpu, expected, "{key:?}, {damage}%");
            }
        }
        for (key, damage) in [((89, 0), 100), ((3, 1), 100), ((3, 0), 65)] {
            let wizard = Wizard::new(Drill::GuardEdge, stage, [0.0; 2], damage, key, Some(0x2c)).unwrap();
            assert_eq!(wizard.setup.cpu, stage.lower_middle(0).unwrap());
        }
    }

    #[test]
    fn mario_lower_left_wizard_offers_the_flown_cape_start() {
        let stage = Stage::new(
            [-240.0, 240.0, 180.0, -140.0], [-180.0, 180.0, 110.0, -85.0],
            [[-80.0, 0.0], [80.0, 0.0]],
        ).unwrap();
        for key in [(0, 0), (3, 0), (311, 0), (4, 0), (3, 1)] {
            let mut wizard = Wizard::new(Drill::GuardEdge, stage, [-76.0, 0.0], 100, key, Some(0)).unwrap();
            let left = if perfect::mario::reference_stage(key) { [-114.0, -46.0] }
                else { stage.lower_middle(0).unwrap() };
            assert_eq!(wizard.setup.cpu, left);
            wizard.set_side_default(stage, true);
            assert_eq!(wizard.setup.cpu, stage.lower_middle(1).unwrap());
            wizard.set_side_default(stage, true);
            assert_eq!(wizard.setup.cpu, left);
        }
    }

    #[test]
    fn snake_wizard_offers_the_mirror_cypher_start_only_on_final_destination() {
        let stage = Stage::new(
            [-240.0, 240.0, 180.0, -140.0], [-180.0, 180.0, 110.0, -85.0],
            [[-80.0, 0.0], [80.0, 0.0]],
        ).unwrap();
        for key in [(0, 0), (3, 0), (311, 0), (4, 0), (3, 1)] {
            let mut wizard = Wizard::new(Drill::GuardEdge, stage, [-76.0, 0.0], 100, key, Some(0x22)).unwrap();
            let left = if perfect::is_crossing_stage(key) { [-100.0, -4.0] }
                else { stage.lower_middle(0).unwrap() };
            assert_eq!(wizard.setup.cpu, left);
            assert_eq!(recovery_away_facing(Drill::GuardEdge, key, stage, wizard.setup, Some(0x22)),
                perfect::is_crossing_stage(key).then_some(-1.0));
            assert_eq!(recovery_away_facing(Drill::Juggler, key, stage, wizard.setup, Some(0x22)), None);
            wizard.set_side_default(stage, true);
            let right = if key == (3, 0) { [100.0, -4.0] }
                else { stage.lower_middle(1).unwrap() };
            assert_eq!(wizard.setup.cpu, right);
            assert_eq!(recovery_away_facing(Drill::GuardEdge, key, stage, wizard.setup, Some(0x22)),
                (key == (3, 0)).then_some(1.0));
            wizard.set_side_default(stage, true);
            assert_eq!(wizard.setup.cpu, left);
        }
    }

    #[test]
    fn link_wizard_places_the_proven_bomb_starts_in_both_difficulties() {
        let stage = Stage::new(
            [-240.0, 240.0, 185.0, -140.0], [-160.0, 160.0, 100.0, -110.0],
            [[-79.99, 0.0], [79.99, 0.0]],
        ).unwrap();
        for key in [(0, 0), (3, 0), (311, 0), (0, 1), (89, 0)] {
            let mut wizard = Wizard::new(Drill::GuardEdge, stage, [-76.0, 0.0], 100, key, Some(0x2)).unwrap();
            if perfect::is_crossing_stage(key) {
                assert_eq!(wizard.setup.cpu, [-109.99, 18.0]);
                assert_eq!(recovery_away_facing(Drill::GuardEdge, key, stage, wizard.setup, Some(0x2)), Some(-1.0));
                assert_eq!(recovery_away_facing(Drill::Juggler, key, stage, wizard.setup, Some(0x2)), None);
                assert_eq!(recovery_away_facing(Drill::GuardEdge, key, stage, Setup { percent: 120, ..wizard.setup }, Some(0x2)), None);
            } else {
                assert_eq!(wizard.setup.cpu, stage.lower_middle(0).unwrap());
            }
            wizard.set_side_default(stage, true);
            if perfect::is_crossing_stage(key) {
                assert_eq!(wizard.setup.cpu, [117.99, 38.0]);
                assert_eq!(recovery_away_facing(Drill::GuardEdge, key, stage, wizard.setup, Some(0x2)), Some(1.0));
            } else {
                assert_eq!(wizard.setup.cpu, stage.lower_middle(1).unwrap());
                assert_eq!(recovery_away_facing(Drill::GuardEdge, key, stage, wizard.setup, Some(0x2)), None);
            }
        }
    }

    #[test]
    fn rob_upper_release_uses_the_flown_cell_on_each_allowed_stage() {
        let stage = Stage::new(
            [-230.0, 230.0, 185.0, -140.0],
            [-200.0, 200.0, 120.0, -120.0],
            [[-80.0, 0.0], [80.0, 0.0]],
        ).unwrap();
        for key in [(3, 0), (0, 0), (311, 0), (0, 1), (89, 0)] {
            let mut wizard = Wizard::new(
                Drill::GuardEdge, stage, [0.0; 2], 100, key, Some(0x2d),
            ).unwrap();
            for (side, expected) in [(0, [-120.0, 20.0]), (1, [120.0, 20.0])] {
                if side == 1 {
                    wizard.set_side_default(stage, true);
                }
                let actual = if perfect::is_crossing_stage(key) {
                    expected
                } else {
                    stage.lower_middle(side).unwrap()
                };
                assert_eq!(wizard.setup.cpu, actual, "stage {key:?}, side {side:?}");
            }
        }
    }

    #[test]
    fn wing_wizard_defaults_to_the_measured_upper_release_on_each_normal_crossing_stage() {
        let stage = Stage::new(
            [-230.0, 230.0, 185.0, -140.0], [-160.0, 160.0, 100.0, -110.0],
            [[-80.0, 0.0], [80.0, 0.0]],
        ).unwrap();
        for fighter in [0x1d, 0x1e, 0x1f] {
            for key in [(0, 0), (3, 0), (311, 0), (0, 1)] {
                let wizard = Wizard::new(Drill::GuardEdge, stage, [0.0; 2], 100, key, Some(fighter)).unwrap();
                let expected = if key.1 == 0 { [-110.0, 6.0] } else { stage.lower_middle(0).unwrap() };
                assert_eq!(wizard.setup.cpu, expected);
            }
        }
    }

    #[test]
    fn peach_and_daisy_wizard_offers_the_measured_parasol_start_on_both_sides() {
        let stage = Stage::new(
            [-230.0, 230.0, 185.0, -140.0], [-160.0, 160.0, 100.0, -110.0],
            [[-80.0, 0.0], [80.0, 0.0]],
        ).unwrap();
        for fighter in [0xd, 0xe] {
            for key in [(0, 0), (3, 0), (311, 0), (0, 1), (89, 0)] {
                let mut wizard = Wizard::new(Drill::GuardEdge, stage, [0.0; 2], 100, key, Some(fighter)).unwrap();
                assert_eq!(wizard.setup.cpu, if perfect::is_crossing_stage(key) {
                    [-120.0, 20.0]
                } else {
                    stage.lower_middle(0).unwrap()
                });
                wizard.set_side_default(stage, true);
                assert_eq!(wizard.setup.cpu, if perfect::is_crossing_stage(key) {
                    [120.0, 20.0]
                } else {
                    stage.lower_middle(1).unwrap()
                });
            }
        }
    }

    #[test]
    fn pacman_upper_wizard_defaults_to_the_measured_pellet_start() {
        let stage = Stage::new(
            [-230.0, 230.0, 185.0, -140.0],
            [-160.0, 160.0, 100.0, -110.0],
            [[-80.0, 0.0], [80.0, 0.0]],
        ).unwrap();
        for key in [(0, 0), (3, 0), (311, 0)] {
            let mut wizard = Wizard::new(Drill::GuardEdge, stage, [0.0; 2], 100, key, Some(0x37)).unwrap();
            assert_eq!(wizard.setup.cpu, [-106.0, 14.0]);
            wizard.set_side_default(stage, true);
            assert_eq!(wizard.setup.cpu, [106.0, 14.0]);
        }
    }

    #[test]
    fn pichu_lower_wizard_starts_in_its_measured_skull_bash_region() {
        let stage = Stage::new(
            [-240.0, 240.0, 160.0, -140.0],
            [-160.0, 160.0, 110.0, -105.0],
            [[-80.0, 0.0], [80.0, 0.0]],
        ).unwrap();
        let pichu = Some(0x13);
        for key in [(3, 0), (0, 0), (311, 0)] {
            let mut wizard = Wizard::new(Drill::GuardEdge, stage, [0.0; 2], 0, key, pichu).unwrap();
            assert_eq!(wizard.setup.cpu, [-100.0, -28.0], "{key:?}");
            wizard.set_side_default(stage, true);
            assert_eq!(wizard.setup.cpu, [100.0, -28.0], "{key:?}");
            wizard.set_side_default(stage, true);
            assert_eq!(wizard.setup.cpu, [-100.0, -28.0], "{key:?}");
        }
        for key in [(89, 0), (3, 1)] {
            let wizard = Wizard::new(Drill::GuardEdge, stage, [0.0; 2], 0, key, pichu).unwrap();
            assert_eq!(wizard.setup.cpu, stage.lower_middle(0).unwrap());
        }
    }

    #[test]
    fn puff_wizard_releases_inside_the_measured_three_stage_ring() {
        let stage = Stage::new(
            [-240.0, 240.0, 160.0, -140.0],
            [-160.0, 160.0, 110.0, -105.0],
            [[-80.0, 0.0], [80.0, 0.0]],
        ).unwrap();
        let puff = Some(0xc);
        for key in [(3, 0), (0, 0)] {
            let mut wizard = Wizard::new(Drill::GuardEdge, stage, [0.0, 0.0], 100, key, puff)
                .unwrap();
            assert_eq!(wizard.setup.cpu, [-100.0, -28.0], "stage {key:?}");
            wizard.set_side_default(stage, true);
            assert_eq!(wizard.setup.cpu, [100.0, -28.0], "stage {key:?}");
            wizard.set_side_default(stage, true);
            assert_eq!(wizard.setup.cpu, [-100.0, -28.0], "stage {key:?}");
        }
        let mut waiting_room =
            Wizard::new(Drill::GuardEdge, stage, [0.0; 2], 100, (311, 0), puff).unwrap();
        assert_eq!(waiting_room.setup.cpu, [-120.0, 20.0]);
        waiting_room.set_side_default(stage, true);
        assert_eq!(waiting_room.setup.cpu, [120.0, 20.0]);
        for key in [(3, 1), (0, 1), (311, 1)] {
            let wizard = Wizard::new(Drill::GuardEdge, stage, [0.0, 0.0], 100, key, puff).unwrap();
            assert_eq!(wizard.setup.cpu, stage.lower_middle(0).unwrap());
        }
    }

    #[test]
    fn sora_wizard_uses_the_widened_default_release_on_the_three_measured_stages() {
        let stage = Stage::new(
            [-200.0, 200.0, 180.0, -140.0],
            [-160.0, 160.0, 120.0, -100.0],
            [[-80.0, 0.0], [80.0, 0.0]],
        )
        .unwrap();
        for id in [0, 3, 311] {
            let mut wizard = Wizard::new(
                Drill::GuardEdge,
                stage,
                [0.0, 0.0],
                100,
                (id, 0),
                Some(perfect::sora_flight::KIND),
            )
            .unwrap();
            assert_eq!(wizard.setup.cpu, [-100.0, -28.0]);
            wizard.set_side_default(stage, true);
            assert_eq!(wizard.setup.cpu, [100.0, -28.0]);
        }
    }

    #[test]
    fn sheik_lower_wizard_release_remains_in_the_proven_fish_region() {
        let stage = Stage::new(
            [-200.0, 200.0, 180.0, -140.0],
            [-160.0, 160.0, 120.0, -100.0],
            [[-80.0, 0.0], [80.0, 0.0]],
        ).unwrap();
        let sheik = Some(0x10);
        for id in [0, 3, 311] {
            let mut wiz = Wizard::new(Drill::GuardEdge, stage, [0.0, 0.0], 100, (id, 0), sheik).unwrap();
            assert_eq!(wiz.setup.cpu, [-98.0, -30.0]);
            wiz.set_side_default(stage, true);
            assert_eq!(wiz.setup.cpu, [98.0, -30.0]);
            wiz.set_side_default(stage, true);
            assert_eq!(wiz.setup.cpu, [-98.0, -30.0]);
        }
        for key in [(89, 0), (0, 1)] {
            let wiz = Wizard::new(Drill::GuardEdge, stage, [0.0, 0.0], 100, key, sheik).unwrap();
            assert_eq!(wiz.setup.cpu, stage.lower_middle(0).unwrap());
        }
    }

    #[test]
    fn pikachu_low_wizard_release_starts_below_the_cliff_inside_the_crossing_region() {
        let stage = Stage::new(
            [-240.0, 240.0, 160.0, -140.0],
            [-160.0, 160.0, 110.0, -105.0],
            [[-80.0, 0.0], [80.0, 0.0]],
        ).unwrap();
        let pikachu = Some(0x8);
        for stage_key in [(0, 0), (3, 0), (311, 0)] {
            let mut wizard = Wizard::new(Drill::GuardEdge, stage, [0.0, 0.0], 100, stage_key, pikachu)
                .unwrap();
            assert_eq!(wizard.setup.cpu, [-100.0, -55.0]);
            wizard.set_side_default(stage, true);
            assert_eq!(wizard.setup.cpu, [100.0, -55.0]);
            for _ in 0..12 {
                wizard.steer(stage, &btt::Pad { stick: [1.0, 0.625], ..btt::Pad::default() });
            }
            wizard.steer(stage, &btt::Pad { stick: [0.5, 0.0], ..btt::Pad::default() });
            assert_eq!(wizard.setup.cpu, [125.0, -40.0], "the wizard still edits the point");
            wizard.set_side_default(stage, true);
            assert_eq!(wizard.setup.cpu, [-100.0, -55.0]);
        }

        for (id, kind) in [((3, 1), pikachu), ((89, 0), pikachu), ((3, 0), Some(0x18)), ((3, 0), None)] {
            let wizard = Wizard::new(Drill::GuardEdge, stage, [0.0, 0.0], 100, id, kind).unwrap();
            assert_eq!(wizard.setup.cpu, stage.lower_middle(0).unwrap());
        }
        let juggle = Wizard::new(Drill::Juggler, stage, [0.0, 0.0], 100, (3, 0), pikachu).unwrap();
        assert_eq!(juggle.setup.cpu, stage.default_juggle([0.0, 0.0]));
    }

    #[test]
    fn juggle_wizard_percent_and_player_step() {
        let stage = Stage::new([-160.0, 150.0, 110.0, -85.0], [-160.0, 150.0, 110.0, -85.0], [[-60.0, 5.0], [80.0, 8.0]]).unwrap();
        let mut wizard = Wizard::new(Drill::Juggler, stage, [0.0, 7.0], 60, (3, 0), None).unwrap();
        assert_eq!(wizard.step, WizardStep::Cpu);
        for _ in 0..75 {
            wizard.steer(stage, &btt::Pad { stick: [-1.0, 0.0], ..btt::Pad::default() });
        }
        for _ in 0..15 {
            wizard.steer(stage, &btt::Pad { stick: [0.0, 1.0], ..btt::Pad::default() });
        }
        wizard.steer(stage, &btt::Pad { stick: [0.0, 0.75], ..btt::Pad::default() });
        wizard.advance();
        assert_eq!(wizard.step, WizardStep::Percent);
        assert_eq!(wizard.setup.cpu, [-150.0, 90.0]);
        wizard.change_percent(300);
        assert_eq!(wizard.setup.percent, 300);
        wizard.change_percent(-301);
        assert_eq!(wizard.setup.percent, 0);
        wizard.advance();
        assert_eq!(wizard.step, WizardStep::Player);
        wizard.back();
        assert_eq!(wizard.step, WizardStep::Percent);
    }

    #[test]
    fn juggle_clock_starts_at_release() {
        let mut session = release(Drill::Juggler, Some(1));
        for _ in 0..25 {
            session.advance_attempt(Observation::default());
        }
        session.advance_attempt(Observation { hit: true, ..Observation::default() });
        session.advance_attempt(Observation { grounded: true, ..Observation::default() });
        assert_eq!(session.phase, Phase::Result(Outcome::Landed, RESULT_FRAMES));
        assert_eq!((session.frames, session.hits), (27, 1));
        let bests = &mut [Some((0, 15)), None];
        assert_eq!(session.record_result(bests, 0), Some(27));
        for _ in 0..RESULT_FRAMES {
            session.advance_attempt(Observation::default());
        }
        assert_eq!(session.phase, Phase::Done);
    }

    #[test]
    fn menu_interruption_discards_the_current_attempt_only() {
        let mut session = release(Drill::GuardEdge, None);
        session.advance_attempt(Observation { cliff_catch: true, ..Observation::default() });
        for _ in 0..RESULT_FRAMES {
            session.advance_attempt(Observation::default());
        }
        session.placed();
        session.discard_attempt();
        assert_eq!((session.phase, session.attempts), (Phase::Place, 1));
    }
    }
}
