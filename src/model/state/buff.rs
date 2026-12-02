//! Buffs applied after a state is placed (SPEC-state-03): Hero's spells, Joker's Arsene, Wii Fit's Deep
//! Breathing, Cloud's Limit, Little Mac's KO Punch, Sephiroth's Winged form, a Shulk Monado Art, Min Min's
//! Power Dragon arm and a Wario waft level, and the resource fighters' meters (Steve, Robin, R.O.B., Inkling, King K. Rool,
//! Piranha Plant, Min Min's right ARM) as one plan of writes. Pure: one `BuffState` per save-state record (player, CPU)
//! steps on every `ApplyBuff` frame, reads facts the runtime took from the game and answers what to write.
//!
//! What each role chose is a row of one-byte cells (`Cells`), named by one table (`DEFS`): the Buffs pop-up draws and
//! edits it, the step reads it. `0` is Natural: the mod leaves that mechanic alone.
//!
//! Decisions of the open questions (the specs' recommendations): one delay counter per record (OQ 5), a
//! Shulk art is drawn once per load (OQ 2), the Sephiroth flags are cleared whenever the step ends
//! without the wing activating (OQ 4). The bookkeeping belongs to the save-state record, never to "who
//! operates the fighter" (fork fix, folded).

use core::fmt::{self, Write};

use super::charge::{self, Plan, Step};
use super::ids::C;
use crate::model::cpu::rng::Rng;
use crate::model::menu::input::Button;

/// The fighters a buff can apply to, as native fighter kinds: the roster catalog's (`fighter_choices::CHOICES`), which
/// the portrait grid shows and the game's fighter carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuffKind {
    Wario = 0x21,
    WiiFit = 0x32,
    LittleMac = 0x34,
    Shulk = 0x39,
    Cloud = 0x3e,
    Joker = 0x52,
    Hero = 0x53,
    MinMin = 0x57,
    Sephiroth = 0x59,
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
            Domain::Number(..) if forward => (at + 1).min(n),
            Domain::Number(..) => at.saturating_sub(1),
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

    /// The cell as a pop-up line shows it, or (`full`) as the help line spells it out.
    pub fn write(&self, code: u8, full: bool, out: &mut impl Write) -> fmt::Result {
        let (label, sep) = (self.label, [" ", ": "][usize::from(full)]);
        let tick = ["-", "x"][usize::from(code != 0)];
        let text = match self.domain {
            Domain::Swap(_) => return out.write_str(label),
            Domain::Tick if !full => return write!(out, "{tick} {label}"),
            _ if code == 0 => ["Nat", "Natural"][usize::from(full)],
            Domain::Tick => "ticked",
            Domain::Pick(values) => values.iter().find(|v| v.0 == code).map_or("-", |v| v.1),
            // A number without a unit is a counter (Steve's materials): no bar.
            Domain::Number(.., "") => return write!(out, "{label}{sep}{}", code - 1),
            Domain::Number(_, hi, unit) => {
                let fill = usize::from(code - 1) * 5 / usize::from(hi.max(1));
                let bar = &"#####....."[5 - fill..10 - fill];
                return write!(out, "{label}{sep}{bar} {}{unit}", code - 1);
            }
        };
        write!(out, "{label}{sep}{text}")
    }
}

/// The storage index of an action.
pub const NONE: u8 = u8::MAX;
/// Cells per role. A new cell takes the next index, also for a fighter already in the table.
pub const CELLS: usize = 71;
/// One role's choices, by storage index.
pub type Cells = [u8; CELLS];

const fn def(fighter: BuffKind, label: &'static str, domain: Domain, line: u8, index: u8) -> Def {
    Def { fighter, label, domain, line, index }
}

const ACTIVE: Domain = Domain::Pick(&[(1, "Active")]);
const FULL: Domain = Domain::Number(100, 100, "%");
const WAFT: Domain = Domain::Pick(&[(1, "Mini"), (2, "Half"), (3, "Full")]);
const PERCENT: Domain = Domain::Number(0, 100, "%");
const COUNT: Domain = Domain::Number(0, 100, "");
/// Steve's craftable tool tiers, coded by the game's material values.
const MATERIAL: Domain = Domain::Pick(&[(1, "Wood"), (2, "Stone"), (3, "Iron"), (4, "Gold"), (6, "Diamond")]);
const DURABILITY: Domain = Domain::Pick(&[(1, "Full"), (2, "Half"), (3, "Broken")]);
/// Min Min's right ARM, coded by the game's punch kind plus one (the mapping is the Eden still per value's).
const ARM: Domain = Domain::Pick(&[(3, "Ramram"), (2, "Megawatt"), (1, "Dragon")]);

/// Every fighter's cells, one run per fighter in the order its pop-up shows them. Indices 0-14 are the legacy
/// `buff_state` bits of the same number; 15 is Wario's level; 48-70 are the resource fighters'.
pub static DEFS: [Def; 39] = {
    use BuffKind::*;
    use Domain::Tick;
    [
        def(Hero, "Acceleratle", Tick, 0, 0),
        def(Hero, "Oomph", Tick, 0, 1),
        def(Hero, "Psyche Up", Tick, 1, 2),
        def(Hero, "Bounce", Tick, 1, 3),
        def(Joker, "Arsene", ACTIVE, 0, 4),
        def(WiiFit, "Deep Breathing", ACTIVE, 0, 5),
        def(Cloud, "Limit", FULL, 0, 6),
        def(LittleMac, "KO Meter", FULL, 0, 7),
        def(Sephiroth, "Wing", ACTIVE, 0, 8),
        def(Shulk, "Jump", Tick, 0, 9),
        def(Shulk, "Speed", Tick, 0, 10),
        def(Shulk, "Shield", Tick, 1, 11),
        def(Shulk, "Buster", Tick, 1, 12),
        def(Shulk, "Smash", Tick, 2, 13),
        def(MinMin, "Power Dragon", ACTIVE, 0, 14),
        def(MinMin, "Right ARM", ARM, 1, 70),
        def(Wario, "Waft", WAFT, 0, 15),
        def(Steve, "Dirt", COUNT, 0, 48),
        def(Steve, "Wood", COUNT, 0, 49),
        def(Steve, "Stone", COUNT, 0, 50),
        def(Steve, "Iron", COUNT, 0, 51),
        def(Steve, "Gold", Domain::Number(0, 12, ""), 1, 52),
        def(Steve, "Diamond", Domain::Number(0, 5, ""), 1, 53),
        def(Steve, "Redstone", Domain::Number(0, 15, ""), 1, 54),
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
    let count = share(69, 75.0).map(|v| v.round() as i32);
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
        BuffKind::Piranha => return charge::plan_of(C::KindPiranha, |p| p.int_x = count),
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

/// The lines of a fighter's pop-up.
pub fn lines(defs: &[Def]) -> u8 {
    defs.iter().map(|d| d.line + 1).max().unwrap_or(0)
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

/// The focus marks of a pop-up cell: none, focused, focused while its number is edited.
const MARKS: [(&str, &str); 3] = [("", ""), ("[", "]"), ("<", ">")];

/// A fighter's pop-up over its chip of the grid: the chip, the fighter, the focused cell (in `defs`) and whether that
/// cell's number is being edited.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pop {
    pub cell: usize,
    pub kind: BuffKind,
    pub focus: usize,
    pub edit: bool,
}

impl Pop {
    /// Line `line`: its cells two spaces apart, the focused one marked.
    pub fn line(&self, defs: &[Def], cells: &Cells, line: u8, out: &mut impl Write) -> fmt::Result {
        let (mut gap, mark) = ("", 1 + usize::from(self.edit));
        for (i, d) in defs.iter().enumerate().filter(|(_, d)| d.line == line) {
            let (open, close) = MARKS[usize::from(i == self.focus) * mark];
            write!(out, "{gap}{open}")?;
            d.write(d.value(cells), false, out)?;
            out.write_str(close)?;
            gap = "  ";
        }
        Ok(())
    }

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
        let next = def.domain.next(def.value(cells), forward);
        match (button, def.domain) {
            (Button::Up | Button::Down, _) if self.edit => cells[at] = next,
            (Button::Left | Button::Right, _) if self.edit => return false,
            (Button::Up | Button::Down | Button::Left | Button::Right, _) => self.walk(defs, button),
            (Button::A, Domain::Number(..)) => self.edit = !self.edit,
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
    /// Sephiroth: the `ONE_WINGED_ACTIVATED` flag is set.
    pub wing_activated: bool,
    /// Steve has a drawn tool or Min Min has an extended right ARM.
    pub weapon_in_use: bool,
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

/// The Wario waft levels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waft {
    Mini,
    Half,
    Full,
}

/// What one `ApplyBuff` frame does.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BuffOut {
    /// The record's buffing flag after this frame (the effect, sound, wing and heal hooks read it).
    pub buffing: bool,
    /// Hero: write this spell into the decide-command work int and force `SPECIAL_LW_START` (blocking
    /// shield).
    pub hero_cast: Option<Spell>,
    /// Hero or Shulk or Wii Fit: set the motion rate (50 / 40 / 40) while in the buff's status.
    pub motion_rate: Option<f32>,
    /// Cloud: add 100 limit. Joker: add 120 rebel gauge. Little Mac: KO gauge 100.
    pub add_limit: bool,
    pub add_rebel: bool,
    pub ko_gauge: bool,
    /// Sephiroth: raise / clear the two rule flags.
    pub wing_flags_on: bool,
    pub wing_flags_off: bool,
    /// Wario: write this waft level.
    pub waft: Option<Waft>,
    /// Shulk: write the art, the select timer 29 and the select flag, then force `SPECIAL_N_ACTION`.
    pub shulk_write: Option<Art>,
    /// Wii Fit: force `SPECIAL_LW_SUCCESS` (not blocking shield).
    pub wii_force: bool,
    /// Min Min: the whole Power Dragon sequence.
    pub minmin: bool,
    /// The resource fighters' writes (`resources`), run as a charge plan.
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
}

impl BuffState {
    pub const fn new() -> Self {
        Self { buffing: false, started: false, remaining: 0, delay_started: false, delay_count: 0, art: None, wing_raised: false }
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
                    // The spell's sound is late: a 3-frame tail, still silenced.
                    out.done = !self.still_delaying(3);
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
            BuffKind::Cloud | BuffKind::Joker | BuffKind::LittleMac => {
                let limit = kind == BuffKind::Cloud && cells[6] != 0;
                let rebel = kind == BuffKind::Joker && cells[4] != 0;
                let ko = kind == BuffKind::LittleMac && cells[7] != 0;
                if !(limit || rebel || ko) {
                    out.done = true;
                } else {
                    if first {
                        self.started = true;
                        self.buffing = true;
                        out.add_limit = limit;
                        out.add_rebel = rebel;
                        out.ko_gauge = ko;
                    }
                    // The voice or KO sound is late: a 2-frame tail.
                    out.done = !self.still_delaying(2);
                }
            }
            BuffKind::Sephiroth => {
                if cells[8] == 0 {
                    out.wing_flags_off = self.wing_raised;
                    self.wing_raised = false;
                    out.done = true;
                } else {
                    if first {
                        self.started = true;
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
                    out.waft = [Waft::Mini, Waft::Half, Waft::Full].get(level).copied();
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
                if cells[5] == 0 {
                    out.done = true;
                } else {
                    self.started = true;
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
            // Steve's drawn tool needs to return before changing tool data.
            BuffKind::MinMin if facts.weapon_in_use && cells[70] != 0 => {}
            BuffKind::Steve if facts.weapon_in_use && cells[55..59] != [0; 4] => {}
            // Min Min and the resource fighters: one frame.
            _ => {
                out.minmin = kind == BuffKind::MinMin && cells[14] != 0;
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
