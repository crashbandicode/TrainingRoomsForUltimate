//! Buffs applied after a state is placed (SPEC-state-03): Hero's spells, Joker's Arsene, Wii Fit's Deep
//! Breathing, Cloud's Limit, Little Mac's KO Punch, Sephiroth's Winged form, a Shulk Monado Art, Min Min's
//! Power Dragon arm and a Wario waft level. Pure: one `BuffState` per save-state record (player, CPU)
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
    /// A whole number `lo..=hi`, stored plus one, shown with a five-step bar.
    Number { lo: u8, hi: u8, unit: &'static str },
    /// An action with no storage: A exchanges the values of each pair of storage indices.
    Swap(&'static [(u8, u8)]),
}

impl Domain {
    /// The options after Natural.
    fn count(self) -> usize {
        match self {
            Domain::Tick => 1,
            Domain::Pick(values) => values.len(),
            Domain::Number { lo, hi, .. } => usize::from(hi - lo) + 1,
            Domain::Swap(_) => 0,
        }
    }

    /// The code of option `at` (`0` is Natural).
    fn code(self, at: usize) -> u8 {
        match self {
            _ if at == 0 => 0,
            Domain::Pick(values) => values[at - 1].0,
            Domain::Number { lo, .. } => lo + at as u8,
            _ => at as u8,
        }
    }

    /// Which option `code` is; a code this cell does not take is Natural.
    fn at(self, code: u8) -> usize {
        (0..=self.count()).find(|at| self.code(*at) == code).unwrap_or(0)
    }

    /// `code`, or Natural when this cell does not take it.
    pub fn normal(self, code: u8) -> u8 {
        self.code(self.at(code))
    }

    /// The code after A (`forward`) or X: ticks and picks wrap through Natural, a number stops at its ends.
    pub fn next(self, code: u8, forward: bool) -> u8 {
        let (n, at) = (self.count(), self.at(code));
        self.code(match self {
            Domain::Number { .. } if forward => (at + 1).min(n),
            Domain::Number { .. } => at.saturating_sub(1),
            _ if forward => (at + 1) % (n + 1),
            _ => (at + n) % (n + 1),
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
        let (label, (sep, natural)) = (self.label, if full { (": ", "Natural") } else { (" ", "Nat") });
        match self.domain {
            Domain::Swap(_) => out.write_str(label),
            Domain::Tick if !full => write!(out, "{} {label}", if code == 0 { '-' } else { 'x' }),
            _ if code == 0 => write!(out, "{label}{sep}{natural}"),
            Domain::Tick => write!(out, "{label}{sep}ticked"),
            Domain::Pick(values) => write!(out, "{label}{sep}{}", values.iter().find(|v| v.0 == code).map_or("-", |v| v.1)),
            Domain::Number { hi, unit, .. } => {
                let fill = (usize::from(code - 1) * 5 / usize::from(hi.max(1))).min(5);
                write!(out, "{label}{sep}{}{} {}{unit}", &"#####"[..fill], &"....."[fill..], code - 1)
            }
        }
    }
}

/// The storage index of an action.
pub const NONE: u8 = u8::MAX;
/// Cells per role. A new cell takes the next index, also for a fighter already in the table.
pub const CELLS: usize = 16;
/// One role's choices, by storage index.
pub type Cells = [u8; CELLS];

const fn def(fighter: BuffKind, label: &'static str, domain: Domain, line: u8, index: u8) -> Def {
    Def { fighter, label, domain, line, index }
}

const ACTIVE: Domain = Domain::Pick(&[(1, "Active")]);
const FULL: Domain = Domain::Number { lo: 100, hi: 100, unit: "%" };

/// Every fighter's cells, one run per fighter in the order its pop-up shows them. Indices 0-14 are the legacy
/// `buff_state` bits of the same number; 15 is Wario's level.
pub static DEFS: [Def; 16] = {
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
        def(Wario, "Waft", Domain::Pick(&[(1, "Mini"), (2, "Half"), (3, "Full")]), 0, 15),
    ]
};

/// A fighter's run of `DEFS`.
pub fn defs(kind: BuffKind) -> &'static [Def] {
    let start = DEFS.iter().position(|d| d.fighter == kind).unwrap_or(DEFS.len());
    &DEFS[start..start + DEFS[start..].iter().take_while(|d| d.fighter == kind).count()]
}

/// The lines of a fighter's pop-up.
pub fn lines(defs: &[Def]) -> u8 {
    defs.iter().map(|d| d.line + 1).max().unwrap_or(0)
}

/// `kind`'s stored codes in one role's cells, in table order.
fn values(cells: &Cells, kind: BuffKind) -> impl Iterator<Item = u8> + '_ {
    defs(kind).iter().filter(|d| d.index != NONE).map(|d| d.value(cells))
}

/// The entries of `of` whose cell, in table order, is not Natural.
fn ticked<T: Copy>(cells: &Cells, kind: BuffKind, of: &'static [T]) -> impl Iterator<Item = T> + '_ {
    values(cells, kind).zip(of).filter(|(v, _)| *v != 0).map(|(_, t)| *t)
}

/// The first cell of a one-cell fighter is set.
fn on(cells: &Cells, kind: BuffKind) -> bool {
    values(cells, kind).next().is_some_and(|v| v != 0)
}

/// The legacy checklist's 18 bits as one role's cells: bits 0-14 set the cell of the same index (Active, ticked or
/// 100%), bits 15-17 set Waft to the highest level ticked.
pub fn migrate(row: &[u8]) -> Cells {
    let mut cells = [0; CELLS];
    for d in DEFS.iter().filter(|d| d.index < 15 && row.get(usize::from(d.index)).is_some_and(|b| *b != 0)) {
        cells[usize::from(d.index)] = if let Domain::Number { hi, .. } = d.domain { hi + 1 } else { 1 };
    }
    cells[15] = (15..18).rev().find(|b| row.get(*b).is_some_and(|v| *v != 0)).map_or(0, |b| b as u8 - 14);
    cells
}

/// Line `line` of a fighter's pop-up: its cells two spaces apart, the one at `focus` in brackets (`<` `>` while its
/// number is edited).
pub fn write_line(defs: &[Def], cells: &Cells, line: u8, focus: usize, edit: bool, out: &mut impl Write) -> fmt::Result {
    let mut gap = "";
    for (i, d) in defs.iter().enumerate().filter(|(_, d)| d.line == line) {
        let (open, close) = match (i == focus, edit) {
            (false, _) => ("", ""),
            (true, false) => ("[", "]"),
            (true, true) => ("<", ">"),
        };
        write!(out, "{gap}{open}")?;
        d.write(d.value(cells), false, out)?;
        out.write_str(close)?;
        gap = "  ";
    }
    Ok(())
}

/// The focus after a D-pad move: along the line, or to the same column of the line above or below, clamped to a
/// shorter line. The edges stay.
pub fn moved(defs: &[Def], focus: usize, forward: bool, vertical: bool) -> usize {
    let here = defs[focus].line;
    if !vertical {
        let next = if forward { focus + 1 } else { focus.wrapping_sub(1) };
        return if defs.get(next).is_some_and(|d| d.line == here) { next } else { focus };
    }
    let first = |line: u8| defs.iter().position(|d| d.line == line);
    let line = if forward { here + 1 } else { here.wrapping_sub(1) };
    let (Some(start), Some(from)) = (first(line), first(here)) else { return focus };
    start + (focus - from).min(defs.iter().filter(|d| d.line == line).count() - 1)
}

/// One key of a fighter's pop-up over one role's cells (the design's key map): the D-pad moves the focus, or steps the
/// number being edited; A ticks, cycles forward, swaps, or starts and ends a number's edit; X goes back one choice or
/// one down; Y sets every cell of the fighter back to Natural. False for a key the pop-up does not take here.
pub fn press(defs: &[Def], cells: &mut Cells, focus: &mut usize, edit: &mut bool, button: Button) -> bool {
    let def = defs[*focus];
    let at = usize::from(def.index);
    match (button, def.domain) {
        (Button::Up | Button::Down, _) if *edit => cells[at] = def.domain.next(cells[at], button == Button::Up),
        (Button::Up | Button::Down | Button::Left | Button::Right, _) if !*edit => {
            *focus = moved(defs, *focus, matches!(button, Button::Down | Button::Right), matches!(button, Button::Up | Button::Down));
        }
        (Button::A, Domain::Number { .. }) => *edit = !*edit,
        (Button::A, Domain::Swap(pairs)) => pairs.iter().for_each(|&(a, b)| cells.swap(usize::from(a), usize::from(b))),
        (Button::A | Button::X, Domain::Tick | Domain::Pick(_) | Domain::Number { .. }) => {
            cells[at] = def.domain.next(cells[at], button == Button::A);
        }
        (Button::Y, _) => {
            for d in defs {
                if let Some(cell) = cells.get_mut(usize::from(d.index)) {
                    *cell = 0;
                }
            }
        }
        _ => return false,
    }
    true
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

    /// The `k`-th ticked Hero spell in menu order.
    fn hero_spell(cells: &Cells, k: u8) -> Option<Spell> {
        ticked(cells, BuffKind::Hero, &Self::SPELLS).nth(usize::from(k))
    }

    fn hero_count(cells: &Cells) -> u8 {
        ticked(cells, BuffKind::Hero, &Self::SPELLS).count() as u8
    }

    fn draw_art(cells: &Cells, rng: &mut Rng) -> Option<Art> {
        let count = ticked(cells, BuffKind::Shulk, &Self::ARTS).count() as u32;
        if count == 0 {
            return None;
        }
        ticked(cells, BuffKind::Shulk, &Self::ARTS).nth(rng.below(count) as usize)
    }

    /// One `ApplyBuff` frame for a fighter of `kind`, with its role's cells.
    pub fn step(&mut self, kind: BuffKind, cells: &Cells, facts: &BuffFacts, rng: &mut Rng) -> BuffOut {
        let mut out = BuffOut::default();
        let first = !self.started;
        match kind {
            BuffKind::Hero => {
                if first {
                    self.started = true;
                    self.buffing = true;
                    self.remaining = Self::hero_count(cells);
                }
                if facts.hero_cast_before && !facts.hero_cast_now {
                    self.remaining = self.remaining.saturating_sub(1);
                }
                if self.remaining == 0 {
                    // The spell's sound is late: a 3-frame tail, still silenced.
                    out.done = !self.still_delaying(3);
                } else if let Some(spell) = Self::hero_spell(cells, self.remaining - 1) {
                    if facts.hero_cast_now {
                        out.motion_rate = Some(50.0);
                    } else {
                        out.hero_cast = Some(spell);
                    }
                } else {
                    // The list shrank under the index (a setting changed mid-cast).
                    self.remaining = Self::hero_count(cells);
                }
            }
            BuffKind::Cloud | BuffKind::Joker | BuffKind::LittleMac => {
                if !on(cells, kind) {
                    out.done = true;
                } else {
                    if first {
                        self.started = true;
                        self.buffing = true;
                        out.add_limit = kind == BuffKind::Cloud;
                        out.add_rebel = kind == BuffKind::Joker;
                        out.ko_gauge = kind == BuffKind::LittleMac;
                    }
                    // The voice or KO sound is late: a 2-frame tail.
                    out.done = !self.still_delaying(2);
                }
            }
            BuffKind::Sephiroth => {
                if !on(cells, kind) {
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
                    let level = values(cells, kind).next().and_then(|v| usize::from(v).checked_sub(1));
                    out.waft = level.and_then(|i| [Waft::Mini, Waft::Half, Waft::Full].get(i).copied());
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
                if !on(cells, kind) {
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
            BuffKind::MinMin => {
                if !on(cells, kind) {
                    out.done = true;
                } else {
                    // Upstream never sets the buffing flag for Min Min.
                    self.started = true;
                    out.minmin = true;
                    out.done = true;
                }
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
