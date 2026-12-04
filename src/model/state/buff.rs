//! Per-role buff settings and the fighter's step on each ApplyBuff frame.
//!
//! What each role chose is a row of one-byte cells (`Cells`), named by one table (`DEFS`): the Buffs pop-up draws and
//! edits it, the step reads it. `0` is Natural: the mod leaves that mechanic alone.
//!
//! Decisions of the open questions (the specs' recommendations): one delay counter per record (OQ 5), a
//! Shulk art is drawn once per load (OQ 2), the Sephiroth flags are cleared whenever the step ends
//! without the wing activating (OQ 4). The bookkeeping belongs to the save-state record, never to "who
//! operates the fighter" (fork fix, folded).

use core::fmt::{self, Write};

use super::charge::{self, prev_colour, Line, Op, Plan, Step};
use super::ids::C;
use super::record::Charge;
use crate::model::cpu::rng::Rng;
use crate::model::menu::input::Button;

/// The fighters a buff can apply to, as native fighter kinds: the roster catalog's (`fighter_choices::CHOICES`), which
/// the portrait grid shows and the game's fighter carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuffKind {
    GameWatch = 0x1c,
    Wario = 0x21,
    Olimar = 0x2b,
    Lucario = 0x2c,
    WiiFit = 0x32,
    Rosalina = 0x33,
    LittleMac = 0x34,
    Shulk = 0x39,
    Cloud = 0x3e,
    Incineroar = 0x47,
    /// Popo, the leader; Nana's body (`FIGHTER_KIND_NANA`, 0x4c) shares these cells.
    IceClimbers = 0x4b,
    Joker = 0x52,
    Hero = 0x53,
    Banjo = 0x54,
    Terry = 0x55,
    MinMin = 0x57,
    Sephiroth = 0x59,
    Kazuya = 0x5c,
    Sora = 0x5d,
    Rob = 0x2d,
    Robin = 0x38,
    Inkling = 0x41,
    Krool = 0x45,
    Piranha = 0x51,
    Steve = 0x58,
}

impl BuffKind {
    /// The fighter of native kind `kind`, when the table has cells for it.
    pub fn of(kind: i32) -> Option<BuffKind> {
        let kind = kind - i32::from(kind == 0x4c); // Nana's body (0x4c) is the Ice Climbers'.
        DEFS.iter().map(|d| d.fighter).find(|f| *f as i32 == kind)
    }
}

/// What a cell holds besides Natural (`0`). Stored codes are frozen: a new value takes a new code wherever it is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Domain {
    /// Ticked (`1`).
    Tick,
    /// Named values in the order shown, with their codes.
    Pick(&'static [(u8, &'static str)]),
    /// A whole number `lo..=hi` and its unit, stored plus one, shown with a five-step bar.
    Number(u8, u8, &'static str),
    /// A counter `0..=hi` (Steve's materials), stored plus one, shown as the bare count.
    Count(u8),
    /// An action with no storage: A exchanges the values of each pair of storage indices.
    Swap(&'static [(u8, u8)]),
}

impl Domain {
    /// The options after Natural.
    fn count(self) -> usize {
        match self {
            Domain::Tick => 1,
            Domain::Pick(values) => values.len(),
            Domain::Number(lo, hi, _) => usize::from(hi - lo) + 1,
            Domain::Count(hi) => usize::from(hi) + 1,
            Domain::Swap(_) => 0,
        }
    }

    /// The code of option `at` (`0` is Natural).
    fn code(self, at: usize) -> u8 {
        match self {
            _ if at == 0 => 0,
            Domain::Pick(values) => values[at - 1].0,
            Domain::Number(lo, ..) => lo + at as u8,
            _ => at as u8,
        }
    }

    /// Which option `code` is; a code this cell does not take is Natural.
    fn at(self, code: u8) -> usize {
        let n = self.count();
        (0..=n).find(|at| self.code(*at) == code).unwrap_or(0)
    }

    /// `code`, or Natural when this cell does not take it.
    pub fn normal(self, code: u8) -> u8 {
        self.code(self.at(code))
    }

    /// The code after A (`forward`) or X: ticks and picks wrap through Natural, a number stops at its ends.
    pub fn next(self, code: u8, forward: bool) -> u8 {
        let (n, at) = (self.count(), self.at(code));
        self.code(match self {
            Domain::Number(..) | Domain::Count(_) if forward => (at + 1).min(n),
            Domain::Number(..) | Domain::Count(_) => at.saturating_sub(1),
            _ => (at + [n, 1][usize::from(forward)]) % (n + 1),
        })
    }
}

/// One focus target of a fighter's pop-up: a stored cell, or an action.
#[derive(Clone, Copy, Debug)]
pub struct Def {
    pub fighter: BuffKind,
    pub label: &'static str,
    pub domain: Domain,
    /// The pop-up line; the cells of a line are its columns, in table order.
    pub line: u8,
    /// The frozen storage index in a role's cells; `NONE` for an action.
    pub index: u8,
}

impl Def {
    /// This cell's code in `cells` (Natural for an action).
    pub fn value(&self, cells: &Cells) -> u8 {
        cells.get(usize::from(self.index)).copied().unwrap_or(0)
    }

    pub fn menu_cap(&self, cells: &Cells) -> Option<u8> {
        (self.index == 42 && cells[4] == 2).then_some(JOKER_OFF_GAUGE_MAX)
    }

    /// Preview the effective percentage without replacing a saved 100% on a mode switch.
    pub fn menu_code(&self, cells: &Cells, code: u8) -> u8 {
        code.min(self.menu_cap(cells).map_or(u8::MAX, |max| max + 1))
    }

    /// Display value shared by the outlined pill and the focused control's help.
    pub fn write_value(&self, code: u8, out: &mut impl Write) -> fmt::Result {
        match self.domain {
            Domain::Swap(_) => out.write_str(self.label),
            _ if code == 0 => out.write_str("Natural"),
            Domain::Tick => out.write_str("ticked"),
            Domain::Pick(values) => out.write_str(values.iter().find(|v| v.0 == code).map_or("Natural", |v| v.1)),
            Domain::Number(_, hi, "") => write!(out, "{} / {hi}", code - 1),
            Domain::Number(_, _, unit) => write!(out, "{}{unit}", code - 1),
            Domain::Count(_) => write!(out, "{}", code - 1),
        }
    }
}

/// The storage index of an action.
pub const NONE: u8 = u8::MAX;
/// Cells per role. New cells take an unused index, also for a fighter already in the table.
pub const CELLS: usize = 71;
/// One role's choices, by storage index.
pub type Cells = [u8; CELLS];

const fn def(fighter: BuffKind, label: &'static str, domain: Domain, line: u8, index: u8) -> Def {
    Def { fighter, label, domain, line, index }
}

/// The highest whole percentage below the game's summon threshold.
pub const JOKER_OFF_GAUGE_MAX: u8 = 99;
/// Off is `2`, Active `1` (the legacy code).
const ACTIVE: Domain = Domain::Pick(&[(2, "Off"), (1, "Active")]);
const PERCENT: Domain = Domain::Number(0, 100, "%");
const WAFT: Domain = Domain::Pick(&[(4, "Empty"), (1, "Mini"), (2, "Half"), (3, "Full")]);
/// Revenge's rate: the game caps it at 3 (`param_special_lw` 0x1b3f8ea8af).
const REVENGE: Domain = Domain::Pick(&[(1, "1x"), (2, "1.5x"), (3, "2x"), (4, "2.5x"), (5, "3x")]);
/// Sora's spells in the game's cycle; a code is the game's `MAGIC_KIND` plus one.
const MAGIC: Domain = Domain::Pick(&[(1, "Fire"), (3, "Thunder"), (2, "Blizzard")]);
/// Game & Watch's bucket: a code is the oil drops plus one.
const OIL: Domain = Domain::Pick(&[(1, "Empty"), (2, "1"), (3, "2"), (4, "Full")]);
const COUNT: Domain = Domain::Count(100);
/// Steve's craftable tool tiers, coded by the game's material values.
const MATERIAL: Domain = Domain::Pick(&[(1, "Wood"), (2, "Stone"), (3, "Iron"), (4, "Gold"), (6, "Diamond")]);
const DURABILITY: Domain = Domain::Pick(&[(1, "Full"), (2, "Half"), (3, "Broken")]);
/// Min Min's right ARM, coded by the game's punch kind plus one (the mapping is the Eden still per value's).
const ARM: Domain = Domain::Pick(&[(3, "Ramram"), (2, "Megawatt"), (1, "Dragon")]);

/// A Pikmin colour is its `WEAPON_PIKMIN_PIKMIN_VARIATION_*` plus one; None leaves that slot (and the ones after) empty.
const COLOURS: &[(u8, &str)] = &[(1, "Red"), (2, "Yellow"), (3, "Blue"), (4, "White"), (5, "Purple"), (6, "None")];
const COLOUR: Domain = Domain::Pick(COLOURS);
const PLUCK: Domain = Domain::Pick(COLOURS.split_at(5).0);
const BLOOM: Domain = Domain::Pick(&[(1, "Leaf"), (2, "Bud"), (3, "Flower")]);
const LUMA: Domain = Domain::Pick(&[(1, "Present"), (2, "Absent")]);

/// Each fighter occupies one run. Stored indices are frozen. Solo Popo covers Nana availability.
pub static DEFS: [Def; 61] = {
    use BuffKind::*;
    use Domain::{Number, Swap, Tick};
    [
        def(Hero, "Acceleratle", Tick, 0, 0),
        def(Hero, "Oomph", Tick, 0, 1),
        def(Hero, "Psyche Up", Tick, 1, 2),
        def(Hero, "Bounce", Tick, 1, 3),
        def(Hero, "MP", Domain::Number(0, 100, ""), 2, 16),
        def(Joker, "Arsène", Domain::Pick(&[(2, "Off"), (1, "On")]), 0, 4),
        def(Joker, "Rebel Gauge", PERCENT, 1, 42),
        def(WiiFit, "Deep Breathing", ACTIVE, 0, 5),
        def(Cloud, "Limit", PERCENT, 0, 6),
        def(LittleMac, "KO Meter", PERCENT, 0, 7),
        def(Sephiroth, "Wing", ACTIVE, 0, 8),
        def(Shulk, "Jump", Tick, 0, 9),
        def(Shulk, "Speed", Tick, 1, 10),
        def(Shulk, "Shield", Tick, 2, 11),
        def(Shulk, "Buster", Tick, 3, 12),
        def(Shulk, "Smash", Tick, 4, 13),
        def(MinMin, "Power Dragon", ACTIVE, 0, 14),
        def(MinMin, "Right ARM", ARM, 1, 70),
        def(Wario, "Waft", WAFT, 0, 15),
        def(Kazuya, "Rage", ACTIVE, 0, 17),
        def(Incineroar, "Revenge", REVENGE, 0, 18),
        def(GameWatch, "Oil Panic", OIL, 0, 19),
        def(Sora, "Magic", MAGIC, 0, 20),
        def(Terry, "GO", Domain::Pick(&[(1, "Off"), (2, "Active")]), 0, 21),
        def(Lucario, "Aura", Domain::Pick(&[(1, "Minimum"), (2, "Normal"), (3, "Maximum")]), 0, 22),
        def(Olimar, "1", COLOUR, 0, 32),
        def(Olimar, "2", COLOUR, 0, 33),
        def(Olimar, "3", COLOUR, 0, 34),
        def(Olimar, "1", BLOOM, 1, 35),
        def(Olimar, "2", BLOOM, 1, 36),
        def(Olimar, "3", BLOOM, 1, 37),
        def(Olimar, "Swap 1-2", Swap(&[(32, 33), (35, 36)]), 2, NONE),
        def(Olimar, "Swap 2-3", Swap(&[(33, 34), (36, 37)]), 2, NONE),
        def(Olimar, "Next to pluck", PLUCK, 3, 38),
        def(Rosalina, "Luma", LUMA, 0, 39),
        def(Rosalina, "Luma health", Number(1, 40, " HP"), 1, 40),
        def(Rosalina, "Luma respawn", Number(1, 10, " s"), 2, 41),
        def(IceClimbers, "Partner damage", Number(0, 150, "%"), 0, 43),
        def(Banjo, "Wonderwings", Number(0, 5, ""), 0, 44),
        def(Steve, "Dirt", COUNT, 0, 48),
        def(Steve, "Wood", COUNT, 0, 49),
        def(Steve, "Stone", COUNT, 0, 50),
        def(Steve, "Iron", COUNT, 0, 51),
        def(Steve, "Gold", Domain::Count(12), 1, 52),
        def(Steve, "Diamond", Domain::Count(5), 1, 53),
        def(Steve, "Redstone", Domain::Count(15), 1, 54),
        def(Steve, "Sword", MATERIAL, 2, 55),
        def(Steve, "Pickaxe", MATERIAL, 3, 56),
        def(Steve, "Axe", MATERIAL, 4, 57),
        def(Steve, "Tool durability", DURABILITY, 5, 58),
        def(Robin, "Levin Sword", Domain::Number(0, 8, "/8"), 0, 59),
        def(Robin, "Thunder", Domain::Number(0, 20, "/20"), 1, 60),
        def(Robin, "Arcfire", Domain::Number(0, 6, "/6"), 2, 61),
        def(Robin, "Elwind", Domain::Number(0, 10, "/10"), 3, 62),
        def(Robin, "Nosferatu", Domain::Number(0, 3, "/3"), 4, 63),
        def(Rob, "Fuel", PERCENT, 0, 64),
        def(Rob, "Laser", PERCENT, 1, 65),
        def(Inkling, "Ink", PERCENT, 0, 66),
        def(Inkling, "Opponent ink", PERCENT, 1, 67),
        def(Krool, "Belly armor", Domain::Number(1, 100, "%"), 0, 68),
        def(Piranha, "Poison Breath", PERCENT, 0, 69),
    ]
};

/// Robin's weapons in pop-up order: the uses, the recharge count and the game's recharge time (`param_private`). The count
/// runs only while the weapon is empty; set to the full time, an empty weapon stays empty that long, as after its last use.
const ROBIN: [(C, C, i32); 5] = [
    (C::RobinLevinCharge, C::RobinLevinRecharge, 600),
    (C::RobinYellow, C::RobinYellowRevival, 720),
    (C::RobinRed, C::RobinRedRevival, 720),
    (C::RobinGreen, C::RobinGreenRevival, 360),
    (C::RobinPurple, C::RobinPurpleRevival, 1800),
];

/// The writes of a resource fighter's cells, all on one frame (no status, no wait); Natural writes nothing. Percentages are
/// of the game's full values: R.O.B.'s fuel 160 and laser 860, Inkling's tank 150, King K. Rool's belly 18.01, Piranha
/// Plant's charge 75 (through its charge entry, which adds or removes the full-charge visuals).
fn resources(kind: BuffKind, c: &Cells) -> Plan {
    let value = |i: usize| c[i].checked_sub(1).map(f32::from);
    let share = |i: usize, full: f32| value(i).map(|v| v * full / 100.0);
    let float = |i: usize, field: C, full: f32| share(i, full).map(|v| Step::SetFloat(field, v));
    let steve: [u8; 11] = core::array::from_fn(|i| c[48 + i]);
    let mut plan = Plan::default();
    match kind {
        BuffKind::Rob => {
            plan.extend(float(65, C::RobBeam, 860.0));
            plan.extend(float(64, C::RobBurner, 160.0));
        }
        BuffKind::Krool => plan.extend(float(68, C::KroolWaistLife, 18.01)),
        BuffKind::Inkling => {
            plan.extend(share(66, 150.0).map(Step::Ink));
            plan.extend(share(67, 1.0).map(Step::FoeInk));
        }
        BuffKind::MinMin => plan.extend(value(70).map(|v| Step::PunchKind(v as i32))),
        BuffKind::Steve if steve != [0; 11] => plan.push(Step::Steve(steve)),
        BuffKind::Piranha => {
            let charge = Charge { int_x: share(69, 75.0).map(|v| v.round() as i32), ..Charge::default() };
            return charge::plan_for(C::KindPiranha, &charge);
        }
        BuffKind::Robin => {
            for (i, (at, revival, time)) in ROBIN.into_iter().enumerate() {
                if let Some(uses) = value(59 + i) {
                    // Arcfire's uses are a float.
                    let int = Step::SetInt(at, uses as i32);
                    plan.push([int, Step::SetFloat(at, uses)][usize::from(at == C::RobinRed)]);
                    plan.push(Step::SetInt(revival, time));
                }
            }
            plan.extend((!plan.is_empty()).then_some(Step::RobinHud));
        }
        _ => {}
    }
    plan
}

/// A fighter's run of `DEFS`.
pub fn defs(kind: BuffKind) -> &'static [Def] {
    let start = DEFS.iter().position(|d| d.fighter == kind).unwrap_or(0);
    &DEFS[start..start + DEFS.iter().filter(|d| d.fighter == kind).count()]
}

/// The old checklist has fixed meanings independent of the current pop-up order.
pub fn migrate(row: &[u8]) -> Cells {
    let mut cells = [0; CELLS];
    for (i, _) in row.iter().take(18).enumerate().filter(|(_, v)| **v != 0) {
        match i {
            6 | 7 => cells[i] = 101, // 100% Limit or KO meter
            15..=17 => cells[15] = (i - 14) as u8, // highest ticked Waft level wins
            _ => cells[i] = 1,
        }
    }
    cells
}

/// The open fighter card and its focused control in definition order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pop {
    pub kind: BuffKind,
    pub focus: usize,
    pub edit: bool,
}

impl Pop {
    /// The D-pad: along the line, or to the same column of the line above or below, clamped to a shorter line.
    fn walk(&mut self, defs: &[Def], button: Button) {
        let row = |line: u8| (0..defs.len()).filter(move |i| defs[*i].line == line);
        let line = defs[self.focus].line;
        let dx = isize::from(button == Button::Right) - isize::from(button == Button::Left);
        let dy = i8::from(button == Button::Down) - i8::from(button == Button::Up);
        let col = row(line).position(|i| i == self.focus).unwrap_or(0);
        let col = col.saturating_add_signed(dx);
        let to = line.wrapping_add_signed(dy);
        let to = [line, to][usize::from(row(to).next().is_some())];
        self.focus = row(to).take(col + 1).last().unwrap_or(self.focus);
    }

    /// One key over one role's cells (the design's key map): the D-pad moves the focus, or steps the number being
    /// edited; A ticks, cycles forward, swaps, or starts and ends a number's edit; X goes back one choice or one down;
    /// Y sets every cell of the fighter back to Natural. False for a key the pop-up does not take here.
    pub fn press(&mut self, defs: &[Def], cells: &mut Cells, button: Button) -> bool {
        let def = defs[self.focus];
        let (at, forward) = (usize::from(def.index), matches!(button, Button::A | Button::Up));
        let stored = def.value(cells);
        let code = def.menu_code(cells, stored);
        let next = def.menu_code(cells, def.domain.next(code, forward));
        let next = if next == code { stored } else { next };
        match (button, def.domain) {
            (Button::Up | Button::Down, _) if self.edit => cells[at] = next,
            (Button::Left | Button::Right, _) if self.edit => return false,
            (Button::Up | Button::Down | Button::Left | Button::Right, _) => self.walk(defs, button),
            (Button::A, Domain::Number(..) | Domain::Count(_)) => self.edit = !self.edit,
            (Button::A, Domain::Swap(pairs)) => {
                for &(a, b) in pairs {
                    cells.swap(a.into(), b.into());
                }
            }
            (Button::X, Domain::Swap(_)) => return false,
            (Button::A | Button::X, _) => cells[at] = next,
            (Button::Y, _) => {
                for d in defs.iter().filter(|d| d.index != NONE) {
                    cells[usize::from(d.index)] = 0;
                }
            }
            _ => return false,
        }
        true
    }
}

/// The facts one `ApplyBuff` frame reads.
#[derive(Clone, Copy, Debug, Default)]
pub struct BuffFacts {
    /// Hero: the current status / the previous status is `SPECIAL_LW_START`.
    pub hero_cast_now: bool,
    pub hero_cast_before: bool,
    /// Shulk: the current / previous status is `SPECIAL_N_ACTION`.
    pub shulk_action_now: bool,
    pub shulk_action_before: bool,
    /// Wii Fit: the current / previous status is `SPECIAL_LW_SUCCESS`.
    pub wii_success_now: bool,
    pub wii_success_before: bool,
    /// Wii Fit: the remaining Deep Breathing effect duration.
    pub wii_effective_frames: i32,
    /// Sephiroth: the `ONE_WINGED_ACTIVATED` flag is set.
    pub wing_activated: bool,
    pub mac_meter_max: f32,
    pub doyle_exists: bool,
    /// Current and full timer for a live Arsène whose article can be written this frame.
    pub doyle_life: Option<(f32, f32)>,
    /// Steve has a drawn tool or Min Min has an extended right ARM.
    pub weapon_in_use: bool,
    /// Olimar: his Pikmin line now.
    pub pikmin: Line,
    /// Rosalina: where Luma is now.
    pub luma: Luma,
}

/// Denominator of Joker's native gauge calculation (13.0.5 main+0xb31570).
pub fn doyle_max_life(frames: i32, reduction: f32) -> f32 {
    (1.0 - reduction * 0.01) * frames as f32
}

/// Where Rosalina's Luma is, from its status.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Luma {
    /// No Luma object.
    #[default]
    Gone,
    /// On the stage, in a status of its own.
    Live,
    /// Away after a KO, its respawn timer running (`STANDBY`, Rosalina alive).
    Away,
    /// On its way: entering, being KO'd, reappearing, or waiting for Rosalina to reappear.
    Busy,
}

/// Olimar's cells over his live line. Any colour set rebuilds the line through `plan` (one ordered respawn; a Natural slot
/// keeps its live colour and maturity). Otherwise the live Pikmin stay: the next pluck goes through `plan`, and the
/// selected maturities come back for an in-place edit. Nothing when every cell is Natural.
pub fn olimar_change(cells: &Cells, live: &Line, plan: &mut Plan) -> Option<[Option<i32>; 3]> {
    let set = &cells[32..39];
    let bloom: [Option<i32>; 3] = core::array::from_fn(|slot| set[3 + slot].checked_sub(1).map(|m| 1200 * i32::from(m)));
    let pre = set[6].checked_sub(1).map(|colour| prev_colour(i32::from(colour)));
    if set[..3].iter().any(|c| *c != 0) {
        plan.push(Step::OlimarLine(Line {
            colour: core::array::from_fn(|slot| match set[slot] {
                0 => live.colour[slot],
                6 => None,
                colour => Some(i32::from(colour) - 1),
            }),
            bloom: core::array::from_fn(|slot| bloom[slot].or(live.bloom[slot])),
            pre: pre.or(live.pre),
        }));
        return None;
    }
    if let Some(pre) = pre {
        plan.push(Step::SetInt(C::OlimarPreVariation, pre));
    }
    bloom.iter().any(Option::is_some).then_some(bloom)
}

/// The Hero spells, in menu order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spell {
    Accelerate,
    Oomph,
    Psyche,
    Bounce,
}

/// The Monado Arts, in menu order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Art {
    Jump,
    Speed,
    Shield,
    Buster,
    Smash,
}

/// The Wario waft levels, and Empty (the game's own gas reset).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waft {
    Mini,
    Half,
    Full,
    Empty,
}

/// What a raised wing's deactivate point is set to for Off: above its threshold, so the game's own deactivation runs
/// (it zeroes the point again).
pub const WING_OFF: f32 = 99_999.0;

/// What one `ApplyBuff` frame does.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BuffOut {
    /// The record's buffing flag after this frame (the effect, sound, wing and heal hooks read it).
    pub buffing: bool,
    /// Hero: write this spell into the decide-command work int and force `SPECIAL_LW_START` (blocking
    /// shield).
    pub hero_cast: Option<Spell>,
    /// Hero or Shulk or Wii Fit: set the motion rate (50 / 40 / 40) while in the buff's status.
    pub motion_rate: Option<f32>,
    /// Cloud: clear the gauge (the game's own Limit clear), then add this many percent. Joker: add 120 rebel gauge.
    pub limit: Option<f32>,
    pub add_rebel: bool,
    pub doyle_life: Option<f32>,
    /// Sephiroth: raise / clear the two rule flags.
    pub wing_flags_on: bool,
    pub wing_flags_off: bool,
    /// Wario: write this waft level.
    pub waft: Option<Waft>,
    /// Shulk: write the art, the select timer 29 and the select flag, then force `SPECIAL_N_ACTION`.
    pub shulk_write: Option<Art>,
    /// Wii Fit: force `SPECIAL_LW_SUCCESS` (not blocking shield).
    pub wii_force: bool,
    /// Min Min: the whole Power Dragon sequence, or the game's own dragon-arm off.
    pub minmin: Option<bool>,
    /// Kazuya: the game's Rage on or off. Incineroar: the game's Revenge off. Hero: MP through the game's setter.
    pub rage: Option<bool>,
    pub revenge_off: bool,
    pub hero_mp: Option<f32>,
    /// Olimar: these maturities (bloom counts) on the live Pikmin, in place.
    pub pikmin: Option<[Option<i32>; 3]>,
    /// Banjo: this many Wonderwing feathers, the counter over his head drawn again.
    pub feathers: Option<i32>,
    /// The partner body's damage (Nana's, Luma's), in percent.
    pub body_damage: Option<f32>,
    /// Luma: send it away (its KO status); set its respawn timer, in frames.
    pub luma_away: bool,
    pub luma_wait: Option<i32>,
    /// Work fields and visuals, executed as a charge plan after everything above.
    pub plan: Plan,
    /// The step is complete: clear the flag, the marker goes to `NoAction`.
    pub done: bool,
}

/// One record's buff bookkeeping.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BuffState {
    buffing: bool,
    started: bool,
    /// Hero: spells still to cast.
    remaining: u8,
    /// The delay counter's started flag and count (`should_delay`).
    delay_started: bool,
    delay_count: u8,
    /// Shulk: the art drawn for this load.
    art: Option<Art>,
    /// Sephiroth: the rule flags are currently raised by this step.
    wing_raised: bool,
    /// Rosalina: the Present step has released Luma's native respawn timer.
    luma_return_requested: bool,
}

impl BuffState {
    pub const fn new() -> Self {
        Self {
            buffing: false, started: false, remaining: 0, delay_started: false, delay_count: 0, art: None, wing_raised: false,
            luma_return_requested: false,
        }
    }

    /// The buffing flag.
    #[cfg(test)]
    pub fn buffing(&self) -> bool {
        self.buffing
    }

    /// Clear everything (session end, a new load request, a training reset).
    pub fn clear(&mut self) {
        *self = Self::new();
    }

    /// `should_delay(n)`: the first call starts counting and says "still delaying"; the call at which `n`
    /// frames have elapsed says "done" and resets itself (SPEC-state-03 §3).
    fn still_delaying(&mut self, n: u8) -> bool {
        if !self.delay_started {
            self.delay_started = true;
            self.delay_count = 0;
            return true;
        }
        self.delay_count = self.delay_count.saturating_add(1);
        if self.delay_count >= n {
            self.delay_started = false;
            self.delay_count = 0;
            false
        } else {
            true
        }
    }

    const SPELLS: [Spell; 4] = [Spell::Accelerate, Spell::Oomph, Spell::Psyche, Spell::Bounce];
    const ARTS: [Art; 5] = [Art::Jump, Art::Speed, Art::Shield, Art::Buster, Art::Smash];

    fn choices<'a, T: Copy + 'a>(choices: &'a [T], codes: &'a [u8]) -> impl Iterator<Item = T> + Clone + 'a {
        choices.iter().zip(codes).filter_map(|(&choice, &v)| (v != 0).then_some(choice))
    }

    fn draw_art(cells: &Cells, rng: &mut Rng) -> Option<Art> {
        let mut arts = Self::choices(&Self::ARTS, &cells[9..14]);
        let count = arts.clone().count() as u32;
        if count == 0 {
            return None;
        }
        arts.nth(rng.below(count) as usize)
    }

    /// One `ApplyBuff` frame for a fighter of `kind`, with its role's cells.
    pub fn step(&mut self, kind: BuffKind, cells: &Cells, facts: &BuffFacts, rng: &mut Rng) -> BuffOut {
        let mut out = BuffOut::default();
        let first = !self.started;
        match kind {
            BuffKind::Hero => {
                let spells = Self::choices(&Self::SPELLS, &cells[..4]);
                if first {
                    self.started = true;
                    self.buffing = true;
                    self.remaining = spells.clone().count() as u8;
                }
                if facts.hero_cast_before && !facts.hero_cast_now {
                    self.remaining = self.remaining.saturating_sub(1);
                }
                if self.remaining == 0 {
                    // The spell's sound is late: a 3-frame tail, still silenced. The spells spent MP: it is set last.
                    out.done = !self.still_delaying(3);
                    out.hero_mp = (out.done && cells[16] != 0).then_some(f32::from(cells[16]) - 1.0);
                } else if let Some(spell) = spells.clone().nth(usize::from(self.remaining - 1)) {
                    if facts.hero_cast_now {
                        out.motion_rate = Some(50.0);
                    } else {
                        out.hero_cast = Some(spell);
                    }
                } else {
                    // The list shrank under the index (a setting changed mid-cast).
                    self.remaining = spells.clone().count() as u8;
                }
            }
            BuffKind::Joker => {
                let gauge = cells[42].checked_sub(1);
                let percent = f32::from(if cells[4] == 1 { gauge.unwrap_or(100) } else { gauge.unwrap_or(0).min(JOKER_OFF_GAUGE_MAX) });
                match cells[4] {
                    1 => {
                        if first && !facts.doyle_exists {
                            self.started = true;
                            self.buffing = true;
                            out.add_rebel = true;
                            self.still_delaying(2);
                        } else if !self.delay_started || !self.still_delaying(2) {
                            if let Some((_, max)) = facts.doyle_life {
                                // The game's expiry event fires when a positive LIFE counts down to zero.
                                out.doyle_life = Some((max * percent / 100.0).max(1.0));
                                out.done = true;
                            }
                        }
                    }
                    2 if facts.doyle_exists => {
                        // At zero the stock departure is already underway. Wait for DOYLE_EXIST to clear.
                        if first && facts.doyle_life.is_some_and(|(life, _)| life > 0.0) {
                            out.doyle_life = Some(1.0);
                            self.started = true;
                        }
                    }
                    2 => {
                        out.plan.push(Step::SetFlag(C::JokerSummon, false));
                        out.plan.push(Step::SetFlag(C::JokerReserve, false));
                        out.plan.push(Step::SetInt(C::JokerDispatchWait, 0));
                        out.done = true;
                    }
                    _ => out.done = true,
                }
                // Native departure retains the stored gauge. Set it with LIFE, and again once Off has cleared.
                if out.doyle_life.is_some() || (cells[4] == 2 && out.done) {
                    out.plan.push(Step::SetFloat(C::JokerRebelGauge, percent));
                }
            }
            BuffKind::Cloud | BuffKind::LittleMac | BuffKind::Kazuya | BuffKind::Banjo => {
                let code = match kind {
                    BuffKind::Cloud => cells[6],
                    BuffKind::LittleMac => cells[7],
                    BuffKind::Banjo => cells[44],
                    _ => cells[17],
                };
                if code == 0 {
                    out.done = true;
                } else {
                    if first {
                        self.started = true;
                        self.buffing = true;
                        let percent = f32::from(code - 1);
                        match kind {
                            BuffKind::Cloud => out.limit = Some(percent),
                            BuffKind::Banjo => out.feathers = Some(i32::from(code - 1)),
                            BuffKind::LittleMac => {
                                out.plan.push(Step::SetFloat(C::LittleMacKoGauge, facts.mac_meter_max * percent / 100.0));
                                out.plan.push(Step::SetInt(C::LittleMacKeepFrame, 0));
                                out.plan.push(Step::SetFlag(C::LittleMacMaxEffect, code == 101));
                            }
                            _ => {
                                // Off: Rage ends and counts as used for this stock, so damage does not start it again.
                                out.rage = Some(code == 1);
                                if code == 2 {
                                    out.plan.push(Step::SetFlag(C::KazuyaRageDone, true));
                                }
                            }
                        }
                    }
                    // The voice, KO or Rage sound is late, Banjo's counter is drawn on the next frame: a 2-frame tail.
                    out.done = !self.still_delaying(2);
                }
            }
            BuffKind::Sephiroth => {
                if cells[8] != 1 {
                    out.wing_flags_off = self.wing_raised;
                    self.wing_raised = false;
                    self.buffing = false;
                    out.done = cells[8] != 2 || !facts.wing_activated;
                    // The game clears the wing on a later frame. Keep waiting without raising the rule flags.
                    if !out.done && first {
                        out.plan.push(Step::SetFloat(C::SephirothDeactivatePoint, WING_OFF));
                        self.started = true;
                    }
                } else {
                    self.started = false;
                    if !self.buffing {
                        self.wing_raised = true;
                        out.wing_flags_on = true;
                    }
                    self.buffing = true;
                    if facts.wing_activated {
                        // Later deaths must not respawn with the wing.
                        out.wing_flags_off = true;
                        self.wing_raised = false;
                        out.done = true;
                    }
                }
            }
            BuffKind::Wario => {
                if first {
                    self.started = true;
                    let level = usize::from(cells[15]).wrapping_sub(1);
                    out.waft = [Waft::Mini, Waft::Half, Waft::Full, Waft::Empty].get(level).copied();
                }
                out.done = true;
            }
            BuffKind::Shulk => {
                if first {
                    self.started = true;
                    self.art = Self::draw_art(cells, rng);
                }
                match self.art {
                    None => out.done = true,
                    Some(art) => {
                        self.buffing = true;
                        if facts.shulk_action_before && !facts.shulk_action_now {
                            // The "JUMP!" voice line is late: a 3-frame tail.
                            out.done = !self.still_delaying(3);
                        } else if !facts.shulk_action_now {
                            out.shulk_write = Some(art);
                        } else {
                            out.motion_rate = Some(40.0);
                        }
                    }
                }
            }
            BuffKind::WiiFit => {
                if cells[5] != 1 {
                    self.buffing = false;
                    out.done = cells[5] != 2 || facts.wii_effective_frames <= 0;
                    // The game restores the multipliers and removes the effects when the timer reaches zero.
                    if !out.done && first && facts.wii_effective_frames > 1 {
                        out.plan.push(Step::SetInt(C::WiiFitEffectiveFrame, 1));
                        self.started = true;
                    }
                } else {
                    self.started = false;
                    self.buffing = true;
                    if facts.wii_success_before && !facts.wii_success_now {
                        out.done = true;
                    } else if !facts.wii_success_now {
                        out.wii_force = true;
                    } else {
                        out.motion_rate = Some(40.0);
                    }
                }
            }
            // An extended right ARM, or Steve's drawn tool, has to return before its data changes.
            BuffKind::MinMin if facts.weapon_in_use && cells[70] != 0 => {}
            BuffKind::Steve if facts.weapon_in_use && cells[55..59] != [0; 4] => {}
            BuffKind::MinMin => {
                out.minmin = [None, Some(true), Some(false)][usize::from(cells[14].min(2))];
                out.plan = resources(kind, cells);
                out.done = true;
            }
            BuffKind::Incineroar => {
                // 1x: the game's own Revenge off; more: the charge restore's Revenge, with a fresh timer and its aura.
                out.revenge_off = cells[18] == 1;
                if cells[18] > 1 {
                    let rate = Some(0.5 + 0.5 * f32::from(cells[18]));
                    let revenge = Charge { int_x: Some(-1), float_x: Some(0.0), float_y: rate, has_charge: Some(true), ..Charge::default() };
                    out.plan = charge::plan_for(C::KindIncineroar, &revenge);
                }
                out.done = true;
            }
            BuffKind::GameWatch | BuffKind::Sora => {
                // The charge restore's steps: the bucket and its flash (an empty absorbed total: the weakest Oil Panic), the spell
                // (a Sora code is the game's MAGIC_KIND plus one).
                if kind == BuffKind::Sora && cells[20] != 0 {
                    out.plan.push(Step::SoraSpell(i32::from(cells[20]) - 1));
                } else if kind == BuffKind::GameWatch && cells[19] != 0 {
                    let gauge = f32::from(cells[19] - 1);
                    let full = cells[19] == 4;
                    out.plan.push(Step::SetFloat(C::GameWatchGauge, gauge));
                    out.plan.push(Step::SetFloat(C::GameWatchAttack, 0.0));
                    out.plan.push(Step::SetFlag(C::GameWatchChargeMax, full));
                    out.plan.push(Step::Visual([Op::RemoveChargeMax, Op::ChargeMax][usize::from(full)]));
                }
                out.done = true;
            }
            // One frame each.
            BuffKind::Olimar | BuffKind::IceClimbers => {
                if kind == BuffKind::Olimar {
                    out.pikmin = olimar_change(cells, &facts.pikmin, &mut out.plan);
                }
                out.body_damage = cells[43].checked_sub(1).filter(|_| kind == BuffKind::IceClimbers).map(f32::from);
                out.done = true;
            }
            BuffKind::Rosalina => {
                let (away, hp, wait) = (cells[39], cells[40], cells[41]);
                let absent = away == 2;
                out.done = match facts.luma {
                    _ if away == 0 && hp == 0 => true,
                    Luma::Gone => true,
                    Luma::Busy => false,
                    // Present: back now, then its health.
                    Luma::Away if away == 1 => {
                        // STANDBY requests REBIRTH when its own countdown goes below zero.
                        out.luma_wait = (!self.luma_return_requested).then_some(0);
                        self.luma_return_requested = true;
                        false
                    }
                    // Away already (sent, or KO'd before): its respawn timer; Natural leaves an absent Luma alone.
                    Luma::Away => {
                        out.luma_wait = (absent && wait != 0).then_some((i32::from(wait) - 1) * 60);
                        true
                    }
                    // Sent away, still live: the KO did not take; the step ends rather than wait for it.
                    Luma::Live if self.started => true,
                    Luma::Live => {
                        out.body_damage = (hp != 0 && !absent).then_some(f32::from(41 - hp));
                        (out.luma_away, self.started) = (absent, absent);
                        !absent
                    }
                };
            }
            // The damage step applies these presets.
            BuffKind::Terry | BuffKind::Lucario => out.done = true,
            // The resource fighters: one frame.
            BuffKind::Steve | BuffKind::Robin | BuffKind::Rob | BuffKind::Inkling | BuffKind::Krool | BuffKind::Piranha => {
                out.plan = resources(kind, cells);
                out.done = true;
            }
        }
        out.buffing = self.buffing;
        if out.done {
            let raised = self.wing_raised;
            self.clear();
            self.wing_raised = false;
            out.buffing = false;
            if raised && kind == BuffKind::Sephiroth {
                out.wing_flags_off = true;
            }
        }
        out
    }
}
