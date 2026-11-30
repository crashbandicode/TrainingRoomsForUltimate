//! The frame strip (SPEC-input-06, operator decision INPUT-VIZ option A, 2026-11-05): the last 60 game frames of
//! P1 and the primary CPU as coloured lanes, P1's presses as chips above them, and how the last hits linked. Pure:
//! the runtime samples both fighters once per game frame (`Tracker::step`) and the HUD tick turns the tracker into
//! pane looks (`frame_strip_plan`). Fixed arrays only, so nothing here allocates.

use super::input_delay::MappedInputs;
use super::move_names::Normal;
use super::spots::{self, Peak, Powers, Spot};
use super::spacing::{Grade, Taken};

pub fn acting(cpu_pass: bool) -> [usize; 2] { if cpu_pass { [1, 0] } else { [0, 1] } }

/// Frames on screen and links kept for the LAST row (the pane table's numbers).
pub const WINDOW: usize = super::panes::iv::WINDOW;
pub const HISTORY: usize = super::panes::iv::HISTORY;
pub const TAGS: usize = super::panes::iv::TAGS;
/// Presses kept (chips and the input look-back).
pub const PRESSES: usize = 16;
/// Both fighters actionable and no new press for this many frames: the strip stops scrolling.
pub const FREEZE_AFTER: u16 = 30;
/// How far back a follow-up's press is looked for (SPEC-input-06 §2, "input").
pub const INPUT_LOOKBACK: u32 = 15;
/// The sampling constant `K` (SPEC-input-06 §4): the free frame a hitstun read predicts is `(H - 1) + ceil(r) + K`.
/// Measured 0 on Eden (`tr-p23-ally-iv1`, 2026-11-05: every one of 30 stun checks with K = 1 predicted one frame late;
/// on the frame the CPU reads `r = 0` it is already actionable).
pub const K: i32 = 0;
/// A follow-up that comes more than this many frames after the CPU could act is a new exchange, not a drop.
pub const DROP_MAX: u32 = 20;
/// A hitstun read above this is not believed (the game's largest reactions stay far below it).
pub const REACTION_MAX: f32 = 255.0;

/// One fighter's state on one frame (SPEC-input-06 §3.2, the lane colours).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Actionable,
    Startup,
    Active,
    Recovery,
    Hitlag,
    Hitstun,
    Shieldstun,
}

impl Cell {
    /// The lane colour (sRGB).
    pub const fn color(self) -> [u8; 4] {
        match self {
            Cell::Actionable => [64, 72, 88, 255],
            Cell::Startup => [244, 180, 52, 255],
            Cell::Active => [238, 70, 84, 255],
            Cell::Recovery => [82, 136, 232, 255],
            Cell::Hitlag => [232, 232, 236, 255],
            Cell::Hitstun => [170, 98, 234, 255],
            Cell::Shieldstun => [48, 196, 188, 255],
        }
    }

    /// Runs this long of these states show their length.
    pub const fn counted(self) -> bool {
        matches!(self, Cell::Recovery | Cell::Hitstun | Cell::Shieldstun)
    }
}

/// The engine-common move a P1 attack status belongs to (for the LAST row's names).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Jab,
    DashAttack,
    SideTilt,
    UpTilt,
    DownTilt,
    SideSmash,
    UpSmash,
    DownSmash,
    Aerial,
    NeutralSpecial,
    SideSpecial,
    UpSpecial,
    DownSpecial,
    Grab,
    Throw,
    FinalSmash,
    LedgeAttack,
    GetupAttack,
    TripAttack,
    /// A fighter's own attack status, or one this list does not name.
    Other,
}

impl Move {
    pub const fn name(self) -> &'static str {
        match self {
            Move::Jab => "Jab",
            Move::DashAttack => "Dash attack",
            Move::SideTilt => "Side tilt",
            Move::UpTilt => "Up tilt",
            Move::DownTilt => "Down tilt",
            Move::SideSmash => "Side smash",
            Move::UpSmash => "Up smash",
            Move::DownSmash => "Down smash",
            Move::Aerial => "Aerial",
            Move::NeutralSpecial => "Neutral B",
            Move::SideSpecial => "Side B",
            Move::UpSpecial => "Up B",
            Move::DownSpecial => "Down B",
            Move::Grab => "Grab",
            Move::Throw => "Throw",
            Move::FinalSmash => "Final Smash",
            Move::LedgeAttack => "Ledge attack",
            Move::GetupAttack => "Getup attack",
            Move::TripAttack => "Trip attack",
            Move::Other => "Move",
        }
    }

    /// The move understood by older combo files.
    pub const fn legacy(self) -> Move {
        match self {
            Move::Grab | Move::Throw | Move::FinalSmash
            | Move::LedgeAttack | Move::GetupAttack | Move::TripAttack => Move::Other,
            _ => self,
        }
    }
}

/// The angle of a side tilt or side smash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Angle {
    Up,
    Down,
}

impl Angle {
    /// The screen-direction stick bin.
    pub const fn dir(self) -> u8 {
        match self {
            Self::Up => 2,
            Self::Down => 6,
        }
    }
}

/// The angle named by a side attack's motion.
pub fn angle_of(motion: u64) -> Option<Angle> {
    use super::hash40::hash40;
    const S3_HI: u64 = hash40("attack_s3_hi");
    const S4_HI: u64 = hash40("attack_s4_hi");
    const S3_LW: u64 = hash40("attack_s3_lw");
    const S4_LW: u64 = hash40("attack_s4_lw");
    match motion {
        S3_HI | S4_HI => Some(Angle::Up),
        S3_LW | S4_LW => Some(Angle::Down),
        _ => None,
    }
}

/// What the runtime read from one fighter on one frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample {
    /// `StopModule::is_stop`.
    pub stop: bool,
    pub hitstun: bool,
    pub shieldstun: bool,
    /// The frame-advantage test (SPEC-cpu-07 §3).
    pub actionable: bool,
    /// P1 only: any attack slot active.
    pub active: bool,
    /// P1 only: the status is an attack, and which.
    pub attack: Option<Move>,
    /// P1 only: a named non-attack status (`ids::Table::named_move`).
    pub named: Option<Move>,
    /// P1 only: the animation's hash40; 0 when it was not read.
    pub motion: u64,
    /// P1 only: the angle of a side attack.
    pub angle: Option<Angle>,
    /// P1 only: its position, when the position reads are on.
    pub pos: Option<(f32, f32)>,
    /// The CPU only, in hitstun: the hitstun frames left (`None` when it could not be read).
    pub reaction: Option<f32>,
    /// Holding or raising a shield (`GUARD_ON ..= GUARD_DAMAGE`).
    pub shielding: bool,
    /// The fighter's damage (percent) and the launch numbers of each attack slot that is active, for the spot of a hit (rc.14, SP1).
    pub damage: f32,
    pub powers: Powers,
    /// The fighter's status-scoped damage multiplier (`AttackModule::power_mul_status`: 1.0, or the smash charge); 0.0 is a read that was not
    /// made, which leaves a hit unlabelled.
    pub power_mul: f32,
    /// As the other fighter's target (spots-3): its weight and the knockback it received this frame (`DamageModule::reaction`; 0.0 when not
    /// read or none), and with it the attacker's object id and attack slot its damage record keeps (`+0x44`, `+0x52`) and the damage the
    /// record says the frame's hit dealt (`+0x8`; 0.0 when not read).
    pub weight: f32,
    pub launched: f32,
    pub struck: Option<(u32, u8)>,
    pub dealt: f32,
    /// The battle object id (accessor `+0x8`): what a record's attacker is compared with.
    pub object_id: u32,
    /// The status kind and the motion frame (a new move starts when either goes back).
    pub status: i32,
    pub motion_frame: f32,
    /// `PostureModule::lr`: negative faces left, anything else faces right. `0` (the default, and an ungranted
    /// read) is right, so a sample that does not set it keeps the old left-stick bins.
    pub facing: i8,
    /// `StatusModule::situation_kind == SITUATION_KIND_AIR`. A fast-fall is recorded only while this is set;
    /// the crouch line is the same stick value.
    pub airborne: bool,
}

fn was_hit(sample: &Sample) -> bool {
    sample.hitstun || sample.shieldstun || sample.shielding
}

fn on_shield(sample: &Sample) -> bool {
    (sample.shieldstun || sample.shielding) && !sample.hitstun
}

/// Which button a press was: the chip's colour and glyph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Attack,
    Special,
    Jump,
    Shield,
    Grab,
}

impl Button {
    pub const fn color(self) -> [u8; 4] {
        match self {
            Button::Attack => [72, 190, 110, 255],
            Button::Special => [226, 82, 76, 255],
            Button::Jump => [64, 170, 220, 255],
            Button::Shield => [90, 110, 160, 255],
            Button::Grab => [140, 100, 210, 255],
        }
    }

    /// The glyph: a private-use unit of the game's font where it has one, else a plain letter.
    pub const fn glyph(self) -> u16 {
        match self {
            Button::Attack => 0xE0E0,
            Button::Special => 0x42,
            Button::Jump => 0xE0E2,
            Button::Shield => 0xE0E4,
            Button::Grab => 0xE0E7,
        }
    }
}

/// The mapped ("Smash") button bits a press is read from (SPEC-input-01 §3.1), in chip priority order.
pub const PRESS_BITS: [(u32, Button); 5] = [
    (0x1 | 0x200, Button::Attack),
    (0x2 | 0x20000, Button::Special),
    (0x10, Button::Grab),
    (0x4 | 0x8000, Button::Jump),
    (0x8 | 0x10000, Button::Shield),
];

/// The stick thresholds of the old log (SPEC-input-02 §3.3, kept by SPEC-input-06 §3.3).
pub const WALK_THRESHOLD: i16 = 20;
pub const DEAD_ZONE: i16 = 30;

/// A stick binned to one of 8 directions: 0 right, counter-clockwise, 45 degrees apart (`0..8`).
pub fn bin_stick(x: i8, y: i8) -> Option<u8> {
    let (x, y) = (i16::from(x), i16::from(y));
    let right = x > WALK_THRESHOLD;
    let left = x < -WALK_THRESHOLD;
    let up = y > DEAD_ZONE;
    let down = y < -DEAD_ZONE;
    Some(match (right, left, up, down) {
        (true, _, true, _) => 1,
        (_, true, true, _) => 3,
        (_, true, _, true) => 5,
        (true, _, _, true) => 7,
        (true, ..) => 0,
        (_, _, true, _) => 2,
        (_, true, ..) => 4,
        (.., true) => 6,
        _ => return None,
    })
}

/// Mapped bit the game sets when the C-stick, rather than the left stick, caused the attack (SPEC-input-01 §3.1).
pub const CSTICK_ON: u32 = 0x80;

/// `FLICK_JUMP` (SPEC-input-01 §3.1). It is also inside the jump press group, so a rising edge is a jump press
/// and, when the stick is high enough, a tap-jump flick.
pub const FLICK_JUMP: u32 = 0x8000;

/// Not a mapped bit: the runtime sets it in the buttons of a poll on which Player 1 commands the game's own
/// Training reset (raw L+R+A in native Training with L+R+A Reset On). No press is read from it.
pub const RESET_COMMAND: u32 = 1 << 31;

/// Snaps kept for a link's events. The visible strip is 60 columns; a follow-up's inputs can start before that
/// window, and 96 covers the exchange the helper grades.
pub const SNAP_RING: usize = 96;

/// Stick unit of SPEC-input-01 (decided 2026-11-02): `clamp(i8 / 120, ±1)`.
pub fn stick_axis(axis: i8) -> f32 {
    (f32::from(axis) / 120.0).clamp(-1.0, 1.0)
}

/// Stock 13.0.5 `fighter/common/param/common.prc`. The f32 bits are the file's; the integers are the flick windows
/// (`get_flick_*() < window` in the status scripts). Age 0, the crossing frame, is inside every window here.
pub const DASH_STICK_X: f32 = f32::from_bits(0x3f59_999a);
pub const DASH_FLICK_X: i32 = 2;
pub const JUMP_STICK_Y: f32 = f32::from_bits(0x3f33_3333);
pub const JUMP_FLICK_Y: i32 = 3;
pub const DIVE_CONT: f32 = f32::from_bits(0xbf28_f5c3);
pub const DIVE_FLICK: i32 = 4;

/// The game still accepts a fresh flick while its age is below `window`.
pub const fn flick_fresh(age: i32, window: i32) -> bool {
    age >= 0 && age < window
}

/// One frame of P1's mapped input, facing, and airborne flag. The combo helper reads a link's events from these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Snap {
    pub frame: u32,
    pub buttons: u32,
    pub lstick_x: i8,
    pub lstick_y: i8,
    pub rstick_x: i8,
    pub rstick_y: i8,
    pub facing: i8,
    pub airborne: bool,
    pub aim: super::aim::Seen,
}

impl Snap {
    pub const fn empty(frame: u32) -> Self {
        Self {
            frame,
            buttons: 0,
            lstick_x: 0,
            lstick_y: 0,
            rstick_x: 0,
            rstick_y: 0,
            facing: 0,
            airborne: false,
            aim: super::aim::Seen::NONE,
        }
    }
}

/// A new press on one frame. `stick` is the chip's arrow: the C-stick when [`CSTICK_ON`] is set and that stick bins,
/// otherwise the left stick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Press {
    pub frame: u32,
    pub button: Button,
    pub stick: Option<u8>,
}

/// The arrow on a chip. `CSTICK_ON` is how a C-stick press is told apart; its direction is the right stick, binned
/// the same way as the left. A C-stick that does not bin keeps the left stick's arrow.
pub fn arrow_stick(now: MappedInputs) -> Option<u8> {
    if now.buttons & CSTICK_ON != 0 {
        if let Some(dir) = bin_stick(now.rstick_x, now.rstick_y) {
            return Some(dir);
        }
    }
    bin_stick(now.lstick_x, now.lstick_y)
}

/// The press P1's mapped inputs show on this frame against the last frame's buttons: the first button in
/// `PRESS_BITS` order that went down.
pub fn press_of(now: MappedInputs, before: u32, frame: u32) -> Option<Press> {
    let down = now.buttons & !before;
    PRESS_BITS
        .iter()
        .find(|(bits, _)| down & bits != 0)
        .map(|&(_, button)| Press {
            frame,
            button,
            stick: arrow_stick(now),
        })
}

/// How a follow-up linked (SPEC-input-06 §2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// A true combo; `Some(link)` (`<= 0`) when the hitstun left could be read.
    True(Option<i32>),
    /// The CPU had `link` (`>= 1`) actionable frames before the hit.
    Drop(i32),
}

/// Direction marks kept by the strip.
pub const AIMS: usize = 4;

/// A direction on the frame a move began.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Aim {
    pub frame: u32,
    pub dir: u8,
}

/// A move's displayed name and its directions in order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub of: Option<Move>,
    pub dirs: [Option<u8>; 2],
}

/// One follow-up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Link {
    pub verdict: Verdict,
    /// The follow-up hit `H₂`.
    pub hit: u32,
    /// The CPU's free frame the first hit gave (`F₁`: observed for a drop, predicted for a true combo).
    pub free: Option<u32>,
    /// P1's first actionable frame after the first hit (`A₁`).
    pub actionable: u32,
    /// The press `I` and `input = I − A₁`.
    pub press: u32,
    pub input: i32,
    /// The combo window `A₁ ..= S₂ − link` (`None` when even a frame-perfect press drops, or the link is unknown).
    pub window: Option<(u32, u32)>,
    pub from: Move,
    pub to: Move,
    pub shown: [Shown; 2],
    pub variants: [u8; 2],
    /// The displayed move each of `shown` was copied from; a direction that arrives later reaches the copy.
    pub(crate) owners: [u32; 2],
    /// The spot the follow-up hit landed (rc.14, SP4), `None` when it could not be told.
    pub spot: Option<Spot>,
}


/// Hits whose spot the strip keeps (the label panes show the newest few of them).
pub const MARKS: usize = 8;

/// One labelled hit (rc.14, SP3): the frame it connected, the lane of the fighter it hit (0 P1, 1 the CPU; that lane's hitlag block is where it is
/// labelled, since the fighter that was hit is always in hitstop and the attacker is not always painted) and its spot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    pub frame: u32,
    pub lane: u8,
    pub spot: Spot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tag {
    pub frame: u32,
    pub lane: u8,
    pub grade: Grade,
}

impl Link {
    /// Frames to spare (true combo) or past the window (drop, negative). `None` without a number.
    pub fn spare(&self) -> Option<i32> {
        match self.verdict {
            Verdict::True(Some(link)) => Some(-link),
            Verdict::True(None) => None,
            Verdict::Drop(link) => Some(-link),
        }
    }
}

/// The frame advantage after an exchange (SPEC-input-06 §2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Advantage {
    pub value: i32,
    pub on_shield: bool,
    /// P1's and the CPU's first actionable frames.
    pub p1: u32,
    pub cpu: u32,
}

/// One frame on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Column {
    pub frame: u32,
    pub p1: Cell,
    pub cpu: Cell,
    /// Left-stick bin for this frame (`bin_stick`), `None` inside the dead zone. The stick row, not the chip arrow.
    pub stick: Option<u8>,
}

/// The last hit and what followed it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Hit {
    frame: u32,
    on_shield: bool,
    action: u32,
    mv: Move,
    shown: Shown,
    variant: u8,
    owner: u32,
    spot: Option<Spot>,
    /// P1's and the CPU's first actionable frames after it.
    p1_free: Option<u32>,
    cpu_free: Option<u32>,
}

/// The sampling state and what the strip shows. `Copy`, so the HUD tick can take a snapshot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tracker {
    columns: [Column; WINDOW],
    len: usize,
    head: usize,
    presses: [Option<Press>; PRESSES],
    press_head: usize,
    aims: [Option<Aim>; AIMS],
    aim_head: usize,
    rule: super::aim::Rule,
    late: super::action::Late,
    history: [Option<Link>; HISTORY],
    advantage: Option<Advantage>,
    frame: u32,
    quiet: u16,
    buttons: u32,
    /// Left-stick bin on the previous frame, including a frame that arrived while the strip was frozen.
    stick: Option<u8>,
    // P1's action.
    p1_was_actionable: bool,
    action: super::action::Action,
    active_seen: bool,
    p1_status: i32,
    p1_motion_frame: f32,
    // The CPU.
    cpu_was_stop: bool,
    cpu_was_hitstun: bool,
    reaction: Option<f32>,
    last_hit: Option<Hit>,
    /// Stun checks for the diag build: a hit not followed up, its predicted and observed free frames.
    pub stun_check: Option<(u32, u32)>,
    /// Exchanges started since the last clear, and the open one's first hit (SPEC-input-07 §2).
    exchange: u32,
    exchange_hit: u32,
    /// Recent input snaps, oldest to newest through [`Self::snaps`]. Written on every step, including a frozen frame.
    snaps: [Snap; SNAP_RING],
    snap_head: usize,
    snap_len: usize,
    /// Spots (rc.14, SP1): each fighter's damage on the frame before (`None` right after a clear), its action's strongest
    /// hitbox, whether P1 was in hitstop, and the labelled hits, oldest overwritten first.
    damage: [Option<f32>; 2],
    peaks: [Peak; 2],
    p1_was_stop: bool,
    marks: [Option<Mark>; MARKS],
    mark_head: usize,
    tags: [Option<Tag>; TAGS],
    tag_head: usize,
    #[cfg(feature = "diag")]
    /// Diag build: the frame, what the defender took, the attacker's launch and hitboxes of the last hitstop that began (the `[Spots]` line).
    pub spot_read: Option<(u32, spots::Landed, spots::Launch, Powers)>,
}

impl Tracker {
    pub(crate) const fn new() -> Self {
        Self {
            columns: [Column {
                frame: 0,
                p1: Cell::Actionable,
                cpu: Cell::Actionable,
                stick: None,
            }; WINDOW],
            len: 0,
            head: 0,
            presses: [None; PRESSES],
            press_head: 0,
            aims: [None; AIMS],
            aim_head: 0,
            rule: super::aim::Rule::new(),
            late: super::action::Late::NONE,
            history: [None; HISTORY],
            advantage: None,
            frame: 0,
            quiet: 0,
            buttons: 0,
            stick: None,
            p1_was_actionable: true,
            action: super::action::Action::new(),
            active_seen: false,
            p1_status: -1,
            p1_motion_frame: 0.0,
            cpu_was_stop: false,
            cpu_was_hitstun: false,
            reaction: None,
            last_hit: None,
            stun_check: None,
            exchange: 0,
            exchange_hit: 0,
            snaps: [Snap::empty(0); SNAP_RING],
            snap_head: 0,
            snap_len: 0,
            damage: [None; 2],
            peaks: [Peak::new(); 2],
            p1_was_stop: false,
            marks: [None; MARKS],
            mark_head: 0,
            tags: [None; TAGS],
            tag_head: 0,
            #[cfg(feature = "diag")]
            spot_read: None,
        }
    }

    /// The labelled hits (rc.14, SP3), newest first.
    pub fn marks(&self) -> impl Iterator<Item = Mark> + '_ {
        (0..MARKS).filter_map(move |i| self.marks[(self.mark_head + MARKS - 1 - i) % MARKS])
    }

    /// The direction marks, newest first.
    pub fn aims(&self) -> impl Iterator<Item = Aim> + '_ {
        (0..AIMS).filter_map(move |i| self.aims[(self.aim_head + AIMS - 1 - i) % AIMS])
    }

    /// The entry frame of a travel whose direction is not known yet.
    pub fn aim_pending(&self) -> Option<u32> {
        self.rule.pending()
    }

    pub fn tags(&self) -> impl Iterator<Item = &Tag> + '_ {
        (0..TAGS).filter_map(move |i| self.tags[(self.tag_head + TAGS - 1 - i) % TAGS].as_ref())
    }

    fn push_tag(&mut self, lane: u8, grade: Grade) {
        self.tags[self.tag_head] = Some(Tag { frame: self.frame, lane, grade });
        self.tag_head = (self.tag_head + 1) % TAGS;
    }

    fn push_aim(&mut self, frame: u32, dir: u8) {
        let slot = usize::from(self.action.shown.dirs[0].is_some());
        self.action.shown.dirs[slot] = Some(dir);
        self.aims[self.aim_head] = Some(Aim { frame, dir });
        self.aim_head = (self.aim_head + 1) % AIMS;
        let (shown, id) = (self.action.shown, self.action.shown_id);
        if let Some(hit) = self.last_hit.as_mut().filter(|hit| hit.owner == id) {
            hit.shown = shown;
        }
        for link in self.history.iter_mut().flatten() {
            for (copy, owner) in link.shown.iter_mut().zip(link.owners) {
                if owner == id {
                    *copy = shown;
                }
            }
        }
    }

    /// The frames stepped since the last clear.
    pub fn frame(&self) -> u32 {
        self.frame
    }

    /// The press that opened the current action, if it was seen.
    pub fn origin(&self) -> Option<u32> {
        self.action.origin
    }

    /// The action decision reported on the latest frame.
    pub fn late(&self) -> super::action::Late {
        self.late
    }

    /// How many exchanges started since the last clear, and the frame of the open one's first hit. A hit the strip does
    /// not link to the one before starts one; another hit of the same action does not (SPEC-input-07 §2).
    pub fn exchange(&self) -> (u32, u32) {
        (self.exchange, self.exchange_hit)
    }

    /// Whether a follow-up could still link to the last hit (the follow-up rule of `on_hit`).
    pub fn exchange_open(&self) -> bool {
        self.last_hit.is_some_and(|hit| {
            !hit.on_shield
                && hit
                    .cpu_free
                    .is_none_or(|free| self.frame.saturating_sub(free) <= DROP_MAX)
        })
    }

    /// The frames on screen, oldest first.
    pub fn columns(&self) -> impl Iterator<Item = Column> + '_ {
        (0..self.len).map(move |i| self.columns[(self.head + WINDOW - self.len + i) % WINDOW])
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The newest frame on screen.
    pub fn newest(&self) -> Option<u32> {
        (self.len > 0).then(|| self.columns[(self.head + WINDOW - 1) % WINDOW].frame)
    }

    /// Input snaps, oldest first, including frames that arrived while the strip was frozen.
    pub fn snaps(&self) -> impl Iterator<Item = Snap> + '_ {
        let start = if self.snap_len == SNAP_RING {
            self.snap_head
        } else {
            0
        };
        (0..self.snap_len).map(move |i| self.snaps[(start + i) % SNAP_RING])
    }

    /// Presses, newest first.
    pub fn presses(&self) -> impl Iterator<Item = Press> + '_ {
        (0..PRESSES)
            .filter_map(move |i| self.presses[(self.press_head + PRESSES - 1 - i) % PRESSES])
    }

    /// Links, newest first.
    pub fn history(&self) -> impl Iterator<Item = Link> + '_ {
        self.history.iter().flatten().copied()
    }

    pub fn contact_now(&self) -> bool { self.last_hit.is_some_and(|hit| hit.frame == self.frame) }

    pub fn latest_link(&self) -> Option<Link> {
        self.history[0]
    }

    pub fn advantage(&self) -> Option<Advantage> {
        self.advantage
    }

    pub fn frozen(&self) -> bool {
        self.quiet >= FREEZE_AFTER
    }

    /// Leaving the scene, a hot swap, a save-state load: nothing on screen happened in this timeline any more.
    /// Keep the pad state so a held input is not a new press.
    pub fn clear(&mut self) {
        *self = Self { buttons: self.buttons, stick: self.stick, ..Self::new() };
    }

    pub fn clear_live_strip(&mut self, names: &super::move_names::Published) {
        self.clear();
        names.set_player(None);
    }

    pub fn step_graded(&mut self, p1: Sample, cpu: Sample, inputs: MappedInputs, taken: Taken) {
        if let Some(grade) = taken.earlier {
            self.push_tag(0, grade);
        }
        let shields = [on_shield(&p1), on_shield(&cpu)];
        self.step(p1, cpu, inputs);
        for (lane, grade) in taken.hits.into_iter().enumerate() {
            if let Some(grade) = grade.filter(|_| !shields[1 - lane]) {
                self.push_tag(lane as u8, grade);
            }
        }
    }

    /// One game frame: P1's and the CPU's samples and P1's mapped inputs.
    pub fn step(&mut self, p1: Sample, cpu: Sample, inputs: MappedInputs) {
        self.late = super::action::Late::NONE;
        self.frame = self.frame.wrapping_add(1);
        let frame = self.frame;
        self.snaps[self.snap_head] = Snap {
            frame,
            buttons: inputs.buttons,
            lstick_x: inputs.lstick_x,
            lstick_y: inputs.lstick_y,
            rstick_x: inputs.rstick_x,
            rstick_y: inputs.rstick_y,
            facing: p1.facing,
            airborne: p1.airborne,
            aim: super::aim::Seen::NONE,
        };
        self.snap_head = (self.snap_head + 1) % SNAP_RING;
        self.snap_len = (self.snap_len + 1).min(SNAP_RING);
        let press = press_of(inputs, self.buttons, frame);
        self.buttons = inputs.buttons;
        if let Some(press) = press {
            self.presses[self.press_head] = Some(press);
            self.press_head = (self.press_head + 1) % PRESSES;
        }
        // P1's action (SPEC-input-06 §2): it starts on the first frame P1 cannot act, or when a buffered press starts a
        // new attack without an actionable frame between (another move, or the same status from its motion's start).
        let p1_busy = !p1.actionable && !p1.hitstun && !p1.shieldstun;
        // A grab or the Final Smash that follows another move with no actionable frame between is a new action; a
        // throw continues its grab.
        // A ledge, get-up or trip attack starts from a wait that may not count as actionable: it opens its own action.
        let edge = matches!(p1.named, Some(Move::LedgeAttack | Move::GetupAttack | Move::TripAttack));
        let named = p1.named.is_some_and(|m| {
            m != self.action.mv && (edge || self.action.mv != Move::Other) && !(m == Move::Throw && self.action.mv == Move::Grab)
        });
        let restarted = named || p1.attack.is_some_and(|m| {
            (m != self.action.mv && self.action.mv != Move::Other)
                || (p1.status == self.p1_status
                    && p1.motion_frame < self.p1_motion_frame
                    && !p1.stop)
        });
        let opened = p1_busy && (self.p1_was_actionable || restarted);
        // A status left while Player 1 could already act is no longer part of the action.
        self.late.turned = (p1.status != self.p1_status)
            .then_some(if self.p1_was_actionable { None } else { self.action.origin });
        if opened {
            if self.p1_was_actionable {
                self.action.base = None;
            } else if self.action.mv != Move::Other {
                self.action.base = Some(self.action.mv);
            }
            if !(self.rule.inside() && self.action.mv == Move::Other && p1.attack == Some(Move::Other)) {
                self.action.shown = Shown::default();
                self.action.shown_id = self.action.shown_id.wrapping_add(1);
            }
            self.action.angle = None;
            self.action.id = self.action.id.wrapping_add(1);
            self.action.start = frame;
            let origin = self.presses().find(|p| p.frame <= frame && frame - p.frame <= INPUT_LOOKBACK).map(|p| p.frame);
            self.action.origin = origin;
            self.action.told = None;
            self.action.told_named = None;
            self.action.variant = 0;
            self.action.variant_known = false;
            self.active_seen = false;
            self.action.mv = Move::Other;
        }
        if p1_busy && self.action.mv == Move::Other {
            if let Some(mv) = p1.attack.or(p1.named) {
                self.action.mv = mv;
                if !self.action.variant_known {
                    self.action.variant = super::action::variant(p1.motion);
                    self.action.variant_known = true;
                }
            }
        } else if self.action.mv == Move::Jab && p1.attack == Some(Move::Jab) {
            // ATTACK -> ATTACK_100 can change the hit's name without opening a new action.
            if let rapid @ (Normal::RapidJab | Normal::RapidJabFinisher) = Normal::of(p1.motion) {
                self.action.variant = rapid as u8;
            }
        }
        if p1.named == Some(Move::Throw) && self.action.mv == Move::Grab {
            self.action.mv = Move::Throw;
            self.action.variant = super::action::variant(p1.motion);
        }
        if p1_busy && p1.attack == Some(Move::Other) && self.action.mv == Move::Other {
            self.action.shown.of = self.action.base;
        }
        if p1.angle != self.action.angle {
            self.action.angle = p1.angle;
            if let Some(angle) = p1.angle {
                self.push_aim(frame, angle.dir());
            }
        }
        let side = matches!(p1.attack, Some(Move::SideTilt | Move::SideSmash)).then_some(p1.angle);
        if opened || (side.is_some() && side != self.action.told) {
            self.late.open = Some((self.action.origin, side));
            self.action.told = side;
        }
        let named = (self.action.mv, self.action.shown.of, self.action.variant);
        if (named.0 != Move::Other || named.1.is_some()) && self.action.told_named != Some(named) {
            self.late.named = Some((self.action.origin, named.0, named.1, named.2));
            self.action.told_named = Some(named);
        }
        let start = match p1.attack {
            Some(Move::NeutralSpecial) => Some(super::aim::Family::Neutral),
            Some(Move::SideSpecial) => Some(super::aim::Family::Side),
            Some(Move::UpSpecial) => Some(super::aim::Family::Up),
            Some(Move::DownSpecial) => Some(super::aim::Family::Down),
            _ => None,
        };
        let (snaps, head, len) = (&self.snaps, self.snap_head, self.snap_len);
        let seen = self.rule.step(super::aim::Now {
            frame,
            status: p1.status,
            start,
            own: p1.attack == Some(Move::Other),
            pos: p1.pos,
            stop: p1.stop,
            facing: p1.facing,
            grounded: !p1.airborne,
            press: self.action.origin.unwrap_or(frame),
            stick: (inputs.lstick_x, inputs.lstick_y),
        }, |from, heading, ground| {
            (0..len)
                .map(|i| snaps[(head + SNAP_RING - 1 - i) % SNAP_RING])
                .take_while(|snap| snap.frame >= from)
                .find_map(|snap| {
                    let stick = (snap.lstick_x, snap.lstick_y);
                    super::aim::follows(stick, heading, ground).then_some(stick)
                })
        });
        self.late.travel = self.rule.ended();
        if let Some((press, family)) = self.rule.cast().filter(|_| seen.part > 1) {
            self.late.press = press;
            self.late.continuation = Some(match family {
                super::aim::Family::Neutral => Move::NeutralSpecial, super::aim::Family::Side => Move::SideSpecial,
                super::aim::Family::Up => Move::UpSpecial, super::aim::Family::Down => Move::DownSpecial,
            });
        }
        if let Some((0, _)) = self.late.travel {
            self.late.press = self.rule.own_press();
        }
        if let Some(dir) = seen.dir.filter(|_| seen.part != 0) {
            self.push_aim(frame.saturating_sub(u32::from(seen.age)), dir);
        }
        self.snaps[(self.snap_head + SNAP_RING - 1) % SNAP_RING].aim = seen;
        self.p1_was_actionable = p1.actionable || p1.hitstun || p1.shieldstun;
        self.p1_status = p1.status;
        self.p1_motion_frame = p1.motion_frame;
        let p1_cell = classify(&p1, true, self.active_seen);
        if p1.active {
            self.active_seen = true;
        }
        let cpu_cell = classify(&cpu, false, false);
        // A hit on the CPU begins with hitstop, or with hitstun on a throw release without hitstop.
        let p1_hit = was_hit(&p1);
        let spot = self.spots(&p1, &cpu);
        let cpu_hit = (cpu.stop && !self.cpu_was_stop)
            || (!cpu.stop && cpu.hitstun && !self.cpu_was_hitstun && p1.named == Some(Move::Throw));
        if cpu_hit && !p1_hit {
            self.on_hit(frame, on_shield(&cpu), spot);
        }
        self.cpu_was_stop = cpu.stop;
        self.cpu_was_hitstun = cpu.hitstun;
        // Both fighters' first actionable frames after the last hit.
        if let Some(hit) = self.last_hit.as_mut() {
            if p1.actionable && hit.p1_free.is_none() {
                hit.p1_free = Some(frame);
            }
            if cpu.actionable && hit.cpu_free.is_none() {
                hit.cpu_free = Some(frame);
                if let (Some(r), false) = (self.reaction, hit.on_shield) {
                    // Diag only: the free frame the read predicted against the one observed.
                    self.stun_check = Some((predicted_free(frame - 1, r).unwrap_or(0), frame));
                }
            }
            if let (Some(p), Some(c)) = (hit.p1_free, hit.cpu_free) {
                let value = c as i32 - p as i32;
                let advantage = Advantage {
                    value,
                    on_shield: hit.on_shield,
                    p1: p,
                    cpu: c,
                };
                if self.advantage != Some(advantage) && hit.p1_free.max(hit.cpu_free) == Some(frame)
                {
                    self.advantage = Some(advantage);
                }
            }
        }
        self.reaction = if cpu.hitstun && !cpu.actionable {
            cpu.reaction
        } else {
            None
        };
        // Freeze while nothing happens.
        let stick = bin_stick(inputs.lstick_x, inputs.lstick_y);
        let stick_moved = stick != self.stick;
        self.stick = stick;
        let quiet = p1.actionable
            && cpu.actionable
            && press.is_none()
            && !stick_moved
            && !p1.stop
            && !cpu.stop;
        self.quiet = if quiet {
            self.quiet.saturating_add(1)
        } else {
            0
        };
        if !self.frozen() {
            self.columns[self.head] = Column {
                frame,
                p1: p1_cell,
                cpu: cpu_cell,
                stick,
            };
            self.head = (self.head + 1) % WINDOW;
            self.len = (self.len + 1).min(WINDOW);
        }
    }

    /// The spots of this frame (rc.14, SP1 and SP3): the hit that began on it, if one did, is attributed by what the defender took (`spots::attribute`:
    /// the damage it gained and the knockback it received) and, when its spot can be told, kept as a mark on the lane of the fighter that was hit; the
    /// frame's hitboxes join each fighter's action peak. Returns P1's spot when P1 hit the CPU. A frame where both fighters were struck is a trade:
    /// nobody's hit is labelled.
    fn spots(&mut self, p1: &Sample, cpu: &Sample) -> Option<Spot> {
        // Each fighter's percent before this frame and the damage it took: the rise, or the record's when the damage cap cut that short.
        let (p1_before, cpu_before) = (self.damage[0].unwrap_or(p1.damage), self.damage[1].unwrap_or(cpu.damage));
        let gained = |before: f32, now: &Sample| spots::added(now.damage - before, now.dealt, now.damage);
        let (p1_gain, cpu_gain) = (gained(p1_before, p1), gained(cpu_before, cpu));
        self.damage = [Some(p1.damage), Some(cpu.damage)];
        let (cpu_rise, p1_rise) = (cpu.stop && !self.cpu_was_stop, p1.stop && !self.p1_was_stop);
        let (on_cpu, on_p1) = (cpu_rise && cpu_gain > 0.0, p1_rise && p1_gain > 0.0);
        self.p1_was_stop = p1.stop;
        let earlier = [self.peaks[0].earlier(p1.status, p1.motion_frame), self.peaks[1].earlier(cpu.status, cpu.motion_frame)];
        // Each fighter's hitboxes against the other as it was before this frame's hit.
        let launch = |attacker: &Sample, target: &Sample, before: f32| spots::Launch {
            mul: attacker.power_mul,
            percent: before,
            weight: target.weight,
            attacker: attacker.damage,
        };
        let launches = [launch(p1, cpu, cpu_before), launch(cpu, p1, p1_before)];
        // The slot the target's damage record names counts only when the record's attacker is the other fighter (not its projectile).
        let took = |target: &Sample, gained: f32, by: &Sample| spots::Landed {
            gained,
            launched: target.launched,
            slot: target.struck.filter(|(id, _)| *id == by.object_id).map(|(_, slot)| usize::from(slot)),
        };
        #[cfg(feature = "diag")]
        if cpu_rise || p1_rise {
            let attacker = usize::from(p1_gain > cpu_gain);
            let landed = [took(cpu, cpu_gain, p1), took(p1, p1_gain, cpu)][attacker];
            self.spot_read = Some((self.frame, landed, launches[attacker], [p1.powers, cpu.powers][attacker]));
        }
        let hit = match (on_cpu, on_p1) {
            (true, false) => Some((1, spots::attribute(took(cpu, cpu_gain, p1), &p1.powers, launches[0], &earlier[0]))),
            (false, true) => Some((0, spots::attribute(took(p1, p1_gain, cpu), &cpu.powers, launches[1], &earlier[1]))),
            _ => None,
        };
        self.peaks[0].fold(&p1.powers, launches[0]);
        self.peaks[1].fold(&cpu.powers, launches[1]);
        let (lane, spot) = hit.and_then(|(lane, spot)| Some((lane, spot?)))?;
        self.marks[self.mark_head] = Some(Mark { frame: self.frame, lane, spot });
        self.mark_head = (self.mark_head + 1) % MARKS;
        (lane == 1).then_some(spot)
    }

    fn on_hit(&mut self, frame: u32, on_shield: bool, spot: Option<Spot>) {
        // A hit long after the CPU could act again opens a new exchange instead of dropping a link.
        let follow_up = self.last_hit.filter(|prev| {
            !prev.on_shield
                && !on_shield
                && prev.action != self.action.id
                && prev
                    .cpu_free
                    .is_none_or(|free| frame.saturating_sub(free) <= DROP_MAX)
        });
        if follow_up.is_none() && self.last_hit.is_none_or(|prev| prev.action != self.action.id) {
            self.exchange = self.exchange.wrapping_add(1);
            self.exchange_hit = frame;
        }
        if let Some(prev) = follow_up {
            // A buffered follow-up starts on the first frame P1 could act, without an actionable sample between.
            let actionable = prev
                .p1_free
                .unwrap_or(self.action.start)
                .min(self.action.start);
            let (verdict, free) = match prev.cpu_free {
                Some(free) if free < frame => (Verdict::Drop((frame - free) as i32), Some(free)),
                _ => match self.reaction.and_then(|r| predicted_free(frame - 1, r)) {
                    Some(free) if free >= frame => {
                        (Verdict::True(Some(frame as i32 - free as i32)), Some(free))
                    }
                    _ => (Verdict::True(None), None),
                },
            };
            let press = self.action.origin.unwrap_or(self.action.start);
            let link = match verdict {
                Verdict::True(link) => link,
                Verdict::Drop(link) => Some(link),
            };
            let window = link.and_then(|link| {
                let end = self.action.start as i64 - i64::from(link);
                (end >= i64::from(actionable)).then_some((actionable, end as u32))
            });
            let item = Link {
                verdict,
                hit: frame,
                free,
                actionable,
                press,
                input: press as i32 - actionable as i32,
                window,
                from: prev.mv,
                to: self.action.mv,
                shown: [prev.shown, self.action.shown],
                variants: [prev.variant, self.action.variant],
                owners: [prev.owner, self.action.shown_id],
                spot,
            };
            self.history.copy_within(0..HISTORY - 1, 1);
            self.history[0] = Some(item);
        }
        // A hit of the same action as the last one (a multi-hit move) keeps its first actionable frames unknown.
        self.last_hit = Some(Hit {
            frame,
            on_shield,
            action: self.action.id,
            mv: self.action.mv,
            shown: self.action.shown,
            variant: self.action.variant,
            owner: self.action.shown_id,
            spot,
            p1_free: None,
            cpu_free: None,
        });
    }
}

/// The CPU's free frame a hitstun read `r` on frame `at` predicts: `at + ceil(r) + K` (SPEC-input-06 §2 and §4).
/// `None` for a value that is not a believable frame count.
pub fn predicted_free(at: u32, r: f32) -> Option<u32> {
    if !r.is_finite() || !(0.0..=REACTION_MAX).contains(&r) {
        return None;
    }
    let left = r as u32 + u32::from(r.fract() > 0.0);
    Some(at + left + K as u32)
}

/// One fighter's lane colour on one frame, by the first rule that matches (SPEC-input-06 §3.2). `active_seen`: P1's
/// current action already had an active frame.
pub fn classify(s: &Sample, p1: bool, active_seen: bool) -> Cell {
    if s.stop {
        Cell::Hitlag
    } else if s.hitstun {
        Cell::Hitstun
    } else if s.shieldstun {
        Cell::Shieldstun
    } else if s.actionable {
        Cell::Actionable
    } else if p1 && s.active {
        Cell::Active
    } else if p1 && !active_seen && s.attack.is_some() {
        Cell::Startup
    } else {
        Cell::Recovery
    }
}

/// The game constants the strip reads, by name (resolved through the game's own table at run time; SPEC-input-06 §4).
pub mod ids {
    crate::model::cpu::ids::game_constants! {
        ReactionFrame = "FIGHTER_INSTANCE_WORK_ID_FLOAT_DAMAGE_REACTION_FRAME",
        Damage = "FIGHTER_STATUS_KIND_DAMAGE",
        DamageFall = "FIGHTER_STATUS_KIND_DAMAGE_FALL",
        GuardOn = "FIGHTER_STATUS_KIND_GUARD_ON",
        GuardDamage = "FIGHTER_STATUS_KIND_GUARD_DAMAGE",
        GuardOff = "FIGHTER_STATUS_KIND_GUARD_OFF",
        Attack = "FIGHTER_STATUS_KIND_ATTACK",
        Attack100 = "FIGHTER_STATUS_KIND_ATTACK_100",
        AttackDash = "FIGHTER_STATUS_KIND_ATTACK_DASH",
        AttackS3 = "FIGHTER_STATUS_KIND_ATTACK_S3",
        AttackHi3 = "FIGHTER_STATUS_KIND_ATTACK_HI3",
        AttackLw3 = "FIGHTER_STATUS_KIND_ATTACK_LW3",
        AttackS4Start = "FIGHTER_STATUS_KIND_ATTACK_S4_START",
        AttackS4 = "FIGHTER_STATUS_KIND_ATTACK_S4",
        AttackLw4Start = "FIGHTER_STATUS_KIND_ATTACK_LW4_START",
        AttackLw4 = "FIGHTER_STATUS_KIND_ATTACK_LW4",
        AttackHi4Start = "FIGHTER_STATUS_KIND_ATTACK_HI4_START",
        AttackHi4 = "FIGHTER_STATUS_KIND_ATTACK_HI4",
        AttackAir = "FIGHTER_STATUS_KIND_ATTACK_AIR",
        Catch = "FIGHTER_STATUS_KIND_CATCH",
        CatchAttack = "FIGHTER_STATUS_KIND_CATCH_ATTACK",
        Throw = "FIGHTER_STATUS_KIND_THROW",
        CliffAttack = "FIGHTER_STATUS_KIND_CLIFF_ATTACK",
        DownStandAttack = "FIGHTER_STATUS_KIND_DOWN_STAND_ATTACK",
        SlipStandAttack = "FIGHTER_STATUS_KIND_SLIP_STAND_ATTACK",
        SpecialN = "FIGHTER_STATUS_KIND_SPECIAL_N",
        SpecialS = "FIGHTER_STATUS_KIND_SPECIAL_S",
        SpecialHi = "FIGHTER_STATUS_KIND_SPECIAL_HI",
        SpecialLw = "FIGHTER_STATUS_KIND_SPECIAL_LW",
        Final = "FIGHTER_STATUS_KIND_FINAL",
        SituationAir = "SITUATION_KIND_AIR",
        // rc.15 Parry practice: the parry flag and the just-shield window (FACTS.md §4.1).
        JustShield = "FIGHTER_STATUS_GUARD_ON_WORK_FLAG_JUST_SHIELD",
        JustFrame = "FIGHTER_STATUS_GUARD_ON_WORK_INT_JUST_FRAME",
    }

    impl Table {
        fn within(&self, from: C, to: C, status: i32) -> bool {
            self.resolved(from)
                && self.resolved(to)
                && (self.get(from)..=self.get(to)).contains(&status)
        }

        /// Named non-attack statuses.
        pub fn named_move(&self, status: i32) -> Option<super::Move> {
            use super::Move;
            if self.within(C::Catch, C::CatchAttack, status) { Some(Move::Grab) }
            else if self.is(C::Throw, status) { Some(Move::Throw) }
            else if self.is(C::Final, status) { Some(Move::FinalSmash) }
            else if self.is(C::CliffAttack, status) { Some(Move::LedgeAttack) }
            else if self.is(C::DownStandAttack, status) { Some(Move::GetupAttack) }
            else if self.is(C::SlipStandAttack, status) { Some(Move::TripAttack) }
            else { None }
        }

        /// Hitstun: `DAMAGE ..< DAMAGE_FALL` (the range of the CPU specs' predicate, tumble included).
        pub fn hitstun(&self, status: i32) -> bool {
            self.resolved(C::Damage)
                && self.resolved(C::DamageFall)
                && (self.get(C::Damage)..self.get(C::DamageFall)).contains(&status)
        }

        /// Shieldstun: `GUARD_DAMAGE`, or `GUARD_OFF` right after it.
        pub fn shieldstun(&self, status: i32, prev: i32) -> bool {
            self.is(C::GuardDamage, status)
                || (self.is(C::GuardOff, status) && self.is(C::GuardDamage, prev))
        }

        /// Holding or raising a shield: `GUARD_ON ..= GUARD_DAMAGE`.
        pub fn shielding(&self, status: i32) -> bool {
            self.within(C::GuardOn, C::GuardDamage, status)
        }

        /// The move an attack status belongs to; a fighter's own status (above `FINAL`) is `Other`.
        pub fn attack(&self, status: i32) -> Option<super::Move> {
            use super::Move;
            let one = [
                (C::Attack, Move::Jab),
                (C::Attack100, Move::Jab),
                (C::AttackDash, Move::DashAttack),
                (C::AttackS3, Move::SideTilt),
                (C::AttackHi3, Move::UpTilt),
                (C::AttackLw3, Move::DownTilt),
                (C::AttackAir, Move::Aerial),
                (C::SpecialN, Move::NeutralSpecial),
                (C::SpecialS, Move::SideSpecial),
                (C::SpecialHi, Move::UpSpecial),
                (C::SpecialLw, Move::DownSpecial),
            ];
            if let Some((_, m)) = one.iter().find(|(c, _)| self.is(*c, status)) {
                return Some(*m);
            }
            let ranges = [
                (C::AttackS4Start, C::AttackS4, Move::SideSmash),
                (C::AttackLw4Start, C::AttackLw4, Move::DownSmash),
                (C::AttackHi4Start, C::AttackHi4, Move::UpSmash),
            ];
            if let Some((.., m)) = ranges.iter().find(|(a, b, _)| self.within(*a, *b, status)) {
                return Some(*m);
            }
            (self.resolved(C::Final) && status > self.get(C::Final)).then_some(Move::Other)
        }
    }
}

/// Settings read by the frame strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub on: bool,
    /// Sweet/sour spot labels on the hit blocks (rc.14, SP3), Off by default.
    pub spots: bool,
    pub link_history: bool,
    pub grader: bool,
}

/// The new row's id, and the old rows it replaces (SPEC-input-06 §3.1).
pub const ROW: &str = "input_display_strip";
pub const OLD_ROW: &str = "input_display";

impl Settings {
    pub const fn factory() -> Self {
        Self { on: true, spots: false, link_history: true, grader: false }
    }

    pub const fn samples(self, parry: bool) -> bool {
        self.on || parry || self.grader
    }

    pub fn from_snapshot(snapshot: &super::settings::Snapshot) -> Self {
        let on = snapshot
            .get(ROW)
            .and_then(|r| r.iter().position(|v| *v != 0))
            .is_none_or(|i| i == 1);
        Self {
            on,
            spots: spots::row_on(snapshot, spots::ROW_STRIP),
            link_history: snapshot.get("link_history").and_then(|row| row.iter().position(|v| *v != 0)).is_none_or(|choice| choice == 0),
            grader: spots::row_on(snapshot, super::spacing::ROW),
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self::factory()
    }
}

/// The migration of SPEC-input-06 §3.1: the new row's value from the old `input_display` array (its elements are
/// already 0 or 1), read as the base read it (review IV-3): `settings::parse_row` padded or cut the array to its four
/// options, and the display mode was the first option set (`None` = Off; Smash, Raw, Status Only, or nothing set,
/// showed the display). Off stays Off; everything else is the frame strip.
pub fn migrate(old: &[u8]) -> [u8; 2] {
    if old.iter().take(4).position(|v| *v != 0) == Some(0) {
        [1, 0]
    } else {
        [0, 1]
    }
}

/// rc.8's input display bind (`docs/design/rc8-binds.md`): the row's next value, Off <-> Frame strip, read the way
/// `Settings::from_snapshot` reads it (a missing or unreadable row is the factory Frame strip, so it turns Off).
pub fn toggled(row: Option<&[u8]>) -> ([u8; 2], bool) {
    let on = row.and_then(|r| r.iter().position(|v| *v != 0)).is_none_or(|i| i == 1);
    if on {
        ([1, 0], false)
    } else {
        ([0, 1], true)
    }
}

/// Whether the strip samples and shows, and so owns the frame advantage (the Frame Advantage notice stands down while
/// the strip shows the same number, SPEC-input-06 §3.5): boot enabled it, its row is On and the layout has its panes.
/// Without the panes (another mod's `info_training`, the stock archive) nothing draws the strip, so the notice posts as
/// before (review IV-2).
pub const fn strip_owns_advantage(enabled: bool, on: bool, panes: bool) -> bool {
    enabled && on && panes
}

#[cfg(test)]
#[path = "frame_strip_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "action_moves_tests.rs"]
mod action_moves_tests;

#[cfg(test)]
#[path = "action_edge_tests.rs"]
mod action_edge_tests;

#[path = "strip_back.rs"]
pub mod back;
