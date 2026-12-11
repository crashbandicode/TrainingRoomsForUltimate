//! Attempt-local scoring, feedback and frozen random requirements for the two target practice games.

use super::{btt::{CoursePrecision, MAX}, cpu::rng::Rng, eggs, trace_hit::{TraceHit, TraceKey}};

pub const FLASH_TICKS: u32 = 30;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum QuizDraw { #[default] Any, Bag, Keep }

/// Index into the latched selection list. A serial is assigned once, by `ensure_target`.
pub struct QuizDeal {
    pub policy: QuizDraw,
    order: Vec<usize>,
    remaining: usize,
    current: Option<usize>,
    serial: Option<u32>,
}

impl QuizDeal {
    pub const EMPTY: Self = Self { policy: QuizDraw::Any, order: Vec::new(), remaining: 0, current: None, serial: None };

    /// Only the worker creates storage. Retry makes the entire permutation available again.
    pub fn prepare(policy: QuizDraw, count: usize) -> Self {
        let order = if policy == QuizDraw::Bag { (0..count).collect() } else { Vec::new() };
        Self { policy, remaining: order.len(), order, current: None, serial: None }
    }

    pub fn restart(&mut self) { self.current = None; self.serial = None; self.remaining = self.order.len(); }

    pub fn current(&self) -> Option<usize> { self.current }

    /// Called before choosing coordinates, and again when the live scoring slot is installed.
    /// Geometry retries and installation share one deal. The old scoring slot remains readable
    /// through replacement, so the old target's wrong count is never taken from the new slot.
    pub fn for_birth(&mut self, serial: u32, rules: &CoursePrecision, broken: bool, rng: &mut Rng) -> Option<usize> {
        if !rules.options.random || rules.required_hits().is_empty() { return None; }
        if self.serial != Some(serial) {
            self.next(rules.required_hits().len(), broken, rng);
            self.serial = Some(serial);
        }
        self.current
    }

    fn next(&mut self, count: usize, broken: bool, rng: &mut Rng) -> usize {
        if self.policy == QuizDraw::Keep && !broken {
            if let Some(i) = self.current { return i; }
        }
        let i = if self.policy == QuizDraw::Bag {
            // [0, remaining) is the bag. The just-drawn index sits at `remaining`,
            // so undoing an expired draw is O(1), even for the last choice in a bag.
            if !broken && self.current.is_some() { self.remaining += 1; }
            if self.remaining == 0 { self.remaining = self.order.len(); }
            let slot = rng.below(self.remaining as u32) as usize;
            self.remaining -= 1;
            self.order.swap(slot, self.remaining);
            self.order[self.remaining]
        } else { rng.below(count as u32) as usize };
        self.current = Some(i);
        i
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NumberedRule {
    pub key: TraceKey,
    pub number: u32,
}

/// All active slots in the same object's part share one activation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Part {
    pub object: u32,
    pub part: u8,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IssuerClock {
    pub execution: u32,
    pub frame: f32,
    pub stopped: bool,
}

impl IssuerClock {
    fn verified(self) -> Option<Self> {
        (self.execution != 0 && self.frame.is_finite() && self.frame >= 0.0).then_some(self)
    }
}

#[derive(Clone, Copy)]
struct ObservedPart {
    part: Part,
    clock: Option<IssuerClock>,
}

#[derive(Clone, Copy)]
struct WrongContact {
    part: Part,
    interval: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Verdict {
    None,
    Valid,
    Wrong,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Summary {
    pub valid: u32,
    pub wrong: u32,
}

impl Summary {
    pub fn percent(self) -> Option<u8> {
        let valid = u64::from(self.valid);
        let total = valid + u64::from(self.wrong);
        (valid * 100 + total / 2)
            .checked_div(total)
            .map(|value| value as u8)
    }
}

#[derive(Clone, Copy, Default)]
struct Target {
    rule: Option<NumberedRule>,
    serial: Option<u32>,
    flash: Option<u32>,
    wrong_at_birth: u32,
}

struct PartState {
    part: Part,
    contacted: u32,
    last_wrong: [f32; MAX],
    clock: Option<IssuerClock>,
    continuous_since: f32,
    advanced: bool,
}

impl PartState {
    fn new(part: Part) -> Self {
        Self {
            part,
            contacted: 0,
            last_wrong: [f32::NAN; MAX],
            clock: None,
            continuous_since: 0.0,
            advanced: false,
        }
    }

    fn observe(&mut self, clock: Option<IssuerClock>, consecutive: bool) {
        self.advanced = false;
        let Some(next) = clock else {
            self.clock = None;
            return;
        };
        let same_run = consecutive && self.clock.is_some_and(|previous| {
            previous.execution == next.execution && previous.frame <= next.frame
                && (!next.stopped || previous.frame == next.frame)
        });
        if same_run {
            self.advanced = !next.stopped && self.clock.is_some_and(|previous| previous.frame < next.frame);
        } else {
            // Keep consumed targets. A fresh interval must be verified before their next strike.
            self.continuous_since = next.frame;
            self.last_wrong.fill(f32::NAN);
        }
        self.clock = Some(next);
    }

    fn contact(&mut self, target: usize, bit: u32, interval: u16) -> bool {
        let frame = self.clock.map_or(f32::NAN, |clock| clock.frame);
        let first = self.contacted & bit == 0;
        let since = self.last_wrong[target].max(self.continuous_since);
        if !(first || interval != 0 && self.advanced && frame - since >= f32::from(interval)) {
            return false;
        }
        self.contacted |= bit;
        self.last_wrong[target] = frame;
        true
    }
}

pub struct Attempt {
    targets: Box<[Target]>,
    parts: Vec<PartState>,
    capacity: usize,
    tick: u32,
    sample: Option<u32>,
    complete: bool,
    red: u32,
    broken: u32,
    signature: u64,
    summary: Summary,
}

impl Attempt {
    /// Allocate once on the worker before entering practice. A full tracker
    /// refuses untracked wrong contacts until known-inactive parts leave it.
    pub fn new(max_parts: usize) -> Self {
        Self {
            targets: vec![Target::default(); MAX].into_boxed_slice(),
            parts: Vec::with_capacity(max_parts),
            capacity: max_parts,
            tick: 0,
            sample: None,
            complete: false,
            red: 0,
            broken: 0,
            signature: 0,
            summary: Summary::default(),
        }
    }

    pub fn start(
        &mut self,
        seed: u64,
        random: bool,
        red_mask: u32,
        count: usize,
        rule_at: impl Fn(usize) -> NumberedRule,
    ) {
        self.retry();
        self.red = red_mask;
        let count = u32::try_from(count).ok().filter(|&n| random && n != 0);
        let mut rng = Rng::new(seed);
        let mut signature = 0;
        for (i, target) in self.targets.iter_mut().enumerate() {
            target.serial = None;
            target.rule = count.filter(|_| red_mask >> i & 1 != 0).map(|n| {
                let rule = rule_at(rng.below(n) as usize);
                signature = add_rule(signature, i, rule);
                rule
            });
        }
        self.signature = signature;
    }

    pub fn retry(&mut self) {
        self.parts.clear();
        self.broken = 0;
        self.sample = None;
        self.complete = false;
        self.summary = Summary::default();
        for target in &mut self.targets {
            target.flash = None;
        }
    }

    /// Replace one target in an ongoing attempt. Motion of the same target keeps its
    /// number, contact history and feedback. Its replacement starts with a fresh slot.
    pub fn ensure_target(&mut self, index: usize, serial: u32, rule: impl FnOnce() -> Option<NumberedRule>) {
        if !self.is_red(index) || self.targets[index].serial == Some(serial) { return; }
        self.targets[index] = Target { serial: Some(serial), rule: rule(), flash: None, wrong_at_birth: self.summary.wrong };
        let bit = 1 << index;
        self.broken &= !bit;
        for part in &mut self.parts {
            part.contacted &= !bit;
            part.last_wrong[index] = f32::NAN;
        }
    }

    pub fn assign_egg(&mut self, serial: u32, rules: &CoursePrecision, deal: &mut QuizDeal, rng: &mut Rng) {
        let broken = self.broken & 1 != 0;
        self.ensure_target(0, serial, || {
            let picked = rules.required_hits()[deal.for_birth(serial, rules, broken, rng)?];
            Some(NumberedRule { key: picked.key, number: picked.number })
        });
    }

    /// None permits any approved rule. An unrestricted course approves every
    /// eligible hit. Hazards and out-of-range indices have no assignment.
    pub fn requirement(&self, target: usize) -> Option<NumberedRule> {
        self.targets.get(target)?.rule
    }

    /// Read before dealing for the replacement. A delayed native contact cannot borrow its total.
    pub fn egg_wrong(&self, serial: u32) -> Option<u32> {
        let target = self.targets.first()?;
        (target.serial == Some(serial)).then(|| self.summary.wrong.saturating_sub(target.wrong_at_birth))
    }

    pub fn egg_broken(&self) -> bool { self.broken & 1 != 0 }

    pub fn accepts(
        &self,
        target: usize,
        live: TraceKey,
        approved: impl FnOnce(TraceKey) -> bool,
    ) -> bool {
        self.is_red(target)
            && self
                .requirement(target)
                .map_or_else(|| approved(live), |rule| rule.key.matches(live))
    }

    pub fn assignment_signature(&self) -> u64 {
        self.signature
    }

    pub fn summary(&self) -> Summary {
        self.summary
    }

    pub fn flash_mask(&self) -> u32 {
        self.targets
            .iter()
            .enumerate()
            .fold(0, |mask, (i, target)| {
                mask | (u32::from(target.flash.is_some()) << i)
            })
    }

    pub fn flashing(&self, target: usize) -> bool {
        self.targets
            .get(target)
            .is_some_and(|target| target.flash.is_some())
    }

    fn observe_frame(&mut self, tick: u32, sample: u32, complete: bool, active: &[ObservedPart]) {
        self.tick = tick;
        let distance = self.sample.map_or(1, |previous| sample.wrapping_sub(previous));
        let consecutive = self.complete && distance == 1;
        let fresh = (1..(1 << 31)).contains(&distance);
        if fresh {
            self.sample = Some(sample);
        }
        self.complete = complete && fresh;
        for target in &mut self.targets {
            if target
                .flash
                .is_some_and(|start| tick.wrapping_sub(start) >= FLASH_TICKS)
            {
                target.flash = None;
            }
        }
        if !self.complete {
            return;
        }

        self.parts.retain(|state| active.iter().any(|seen| seen.part == state.part));
        for &ObservedPart { part, clock } in active {
            if let Some(state) = self.parts.iter_mut().find(|state| state.part == part) {
                state.observe(clock, consecutive);
            } else if self.parts.len() < self.capacity {
                let mut state = PartState::new(part);
                state.observe(clock, false);
                self.parts.push(state);
            }
        }
    }

    /// Submit one decision per target, after checking every overlap. With
    /// incomplete observations a known correct contact still wins, while a
    /// wrong contact requires proof that no correct contact was hidden.
    fn contact(
        &mut self,
        target: usize,
        correct: bool,
        overlaps: impl IntoIterator<Item = WrongContact>,
    ) -> Verdict {
        if !self.is_red(target) {
            return Verdict::None;
        }
        let bit = 1 << target;
        if self.broken & bit != 0 {
            return Verdict::None;
        }
        if correct {
            self.broken |= bit;
            self.targets[target].flash = None;
            self.summary.valid += 1;
            return Verdict::Valid;
        }
        if !self.complete {
            return Verdict::None;
        }

        let mut wrong = false;
        for overlap in overlaps {
            if let Some(state) = self
                .parts
                .iter_mut()
                .find(|state| state.part == overlap.part)
            {
                if state.contact(target, bit, overlap.interval) {
                    self.summary.wrong = self.summary.wrong.saturating_add(1);
                    wrong = true;
                }
            }
        }
        if wrong {
            self.targets[target].flash = Some(self.tick);
            Verdict::Wrong
        } else {
            Verdict::None
        }
    }

    fn is_red(&self, target: usize) -> bool {
        target < MAX && self.red >> target & 1 != 0
    }
}

/// Slots in the same part with the same native rehit interval can share an
/// overlap mask. The part owns one shared contact history per target.
struct SlotContacts {
    part: usize,
    interval: u16,
    wrong: u32,
}

/// A drawn target accepts a capsule overlap. A native CPU accepts the attack
/// slot that its damage transaction identified, even beyond the drawn disc.
#[derive(Clone, Copy)]
pub enum ContactTarget {
    Disc([f32; 2]),
    SphereTrail(eggs::Disc),
    Defender { object: u32, slot: u8 },
}

impl ContactTarget {
    pub fn practice(disc: eggs::Disc, trail: bool) -> Self {
        if trail { Self::SphereTrail(disc) } else { Self::Disc(disc.0) }
    }

    fn depth(self, hit: &TraceHit) -> Option<f32> {
        match self {
            Self::Disc(position) => eggs::depth(&hit.pill, position),
            Self::SphereTrail(disc) => disc.depth(&hit.pill, true),
            // Only the verdict is used for a native receiver. Its own hit handler grades spacing.
            Self::Defender { object, slot } => (object == hit.object && slot == hit.key.slot).then_some(0.0),
        }
    }
}

/// Preallocated per-pass contact evidence. A checked stamp represents all
/// eligible active parts, including sources whose volumes miss every target.
pub struct ScoringFrame {
    active: Vec<ObservedPart>,
    slots: Vec<SlotContacts>,
    best: [Option<(u32, f32)>; MAX],
    egg_choice: Option<u32>,
    capacity: usize,
    overflow: bool,
}

impl ScoringFrame {
    pub fn new(max_parts: usize) -> Self {
        Self {
            active: Vec::with_capacity(max_parts),
            slots: Vec::with_capacity(max_parts),
            best: [None; MAX],
            egg_choice: None,
            capacity: max_parts,
            overflow: false,
        }
    }

    pub fn begin(&mut self) {
        self.active.clear();
        self.slots.clear();
        self.best.fill(None);
        self.egg_choice = None;
        self.overflow = false;
    }

    /// Track every eligible issuer, including misses. A single sample can cover
    /// many placed targets, or one flying target with a native contact receipt.
    pub fn candidate(
        &mut self, attempt: &Attempt, definition: &CoursePrecision, candidate: TraceHit,
        (breaks_on, aerial): (u8, bool), targets: impl IntoIterator<Item = (usize, ContactTarget)>,
        mut observed: impl FnMut(usize, Option<f32>, bool),
    ) {
        let part = Part { object: candidate.object, part: candidate.key.part };
        let clock = IssuerClock {
            execution: candidate.execution, frame: candidate.motion_frame, stopped: candidate.stopped,
        };
        let slot = self.track(part, clock, candidate.rehit);
        if !eggs::counts(breaks_on, aerial, candidate.pill.3) { return; }
        let rules = definition.required_hits();
        let choice = super::egg_progress::matched_choice(rules, candidate.key);
        let selected = rules.is_empty() || choice.is_some();
        for (index, target) in targets {
            let depth = target.depth(&candidate);
            let accepted = depth.is_some() && attempt.accepts(index, candidate.key, |_| selected);
            observed(index, depth, accepted);
            if let Some(depth) = depth {
                if self.overlap(index, slot, candidate.object, depth, accepted) && index == 0 {
                    self.egg_choice = choice.map(|i| i as u32);
                }
            }
        }
    }

    pub fn egg_candidate(&mut self, attempt: &Attempt, rules: &CoursePrecision, hit: TraceHit, breaks_on: (u8, bool),
        sample: (Option<eggs::Disc>, bool), allowance: Option<(&mut super::hit_streak::Streak, usize)>) {
        let (disc, trail) = sample;
        let target = disc.filter(|_| allowance.is_some_and(|(s, body)| s.egg_available(body, hit.object, false)))
            .map(|disc| (0, ContactTarget::practice(disc, trail)));
        self.candidate(attempt, rules, hit, breaks_on, target, |_, _, _| {});
    }

    /// Projectiles Off with no key restriction: each native damage event
    /// supplies its own issuer and slot, including an entry-0 partner fighter.
    pub fn native_body_contact(
        &mut self, object: u32, hit: Option<(bool, f32)>, rule: u8,
    ) {
        if hit.is_some_and(|(aerial, power)| power.is_finite() && power > 0.0 && eggs::counts(rule, aerial, power)) {
            self.overlap(0, None, object, 0.0, true);
        }
    }

    pub fn track(&mut self, part: Part, clock: IssuerClock, interval: u16) -> Option<usize> {
        let clock = clock.verified();
        let part = if let Some(i) = self.active.iter().position(|seen| seen.part == part) {
            if self.active[i].clock != clock {
                self.active[i].clock = None;
            }
            i
        } else {
            let i = self.active.len();
            if i == self.capacity {
                self.overflow = true;
                return None;
            }
            self.active.push(ObservedPart { part, clock });
            i
        };
        if let Some(i) = self.slots.iter().position(|slot| slot.part == part && slot.interval == interval) {
            return Some(i);
        }
        let i = self.slots.len();
        if i == self.capacity {
            self.overflow = true;
            return None;
        }
        self.slots.push(SlotContacts { part, interval, wrong: 0 });
        Some(i)
    }

    pub fn overlap(
        &mut self,
        target: usize,
        slot: Option<usize>,
        object: u32,
        depth: f32,
        approved: bool,
    ) -> bool {
        let Some(best) = self.best.get_mut(target) else {
            return false;
        };
        if approved {
            if best.is_none_or(|(_, previous)| depth > previous) {
                *best = Some((object, depth));
                if target == 0 { self.egg_choice = None; }
                return true;
            }
        } else if let Some(slot) = slot.and_then(|i| self.slots.get_mut(i)) {
            slot.wrong |= 1 << target;
        }
        false
    }

    /// The index follows the same winning receipt as object and depth; it is not chosen after a score change.
    pub fn egg_choice(&self) -> Option<u32> { self.egg_choice }

    pub fn observe(&self, attempt: &mut Attempt, tick: u32, sample: u32, complete: bool) {
        attempt.observe_frame(tick, sample, complete && !self.overflow, &self.active);
    }

    pub fn resolve(&self, attempt: &mut Attempt, target: usize) -> (Option<(u32, f32)>, Verdict) {
        let Some(best) = self.best.get(target).copied() else {
            return (None, Verdict::None);
        };
        let overlaps = self.slots.iter().filter_map(|slot| {
            (slot.wrong >> target & 1 != 0).then_some(WrongContact {
                part: self.active[slot.part].part,
                interval: slot.interval,
            })
        });
        let verdict = attempt.contact(target, best.is_some(), overlaps);
        (best.filter(|_| verdict == Verdict::Valid), verdict)
    }
}

/// Stable across processes and independent of the seed when two deals match.
fn add_rule(signature: u64, target: usize, rule: NumberedRule) -> u64 {
    let mut signature = if signature == 0 {
        0xcbf2_9ce4_8422_2325
    } else {
        signature
    };
    let key = rule.key.selection();
    let values = [
        target as u64,
        u64::from(rule.number),
        u64::from(key.kind as u32),
        key.motion,
        u64::from(key.slot),
        u64::from(key.part),
        key.line,
    ];
    // The original stream stays byte-identical for old files and their saved bests.
    let ordinal = (key.ordinal != 0).then_some(u64::from(key.ordinal));
    for byte in values.into_iter().chain(ordinal).flat_map(u64::to_le_bytes) {
        signature = (signature ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
    }
    signature.max(1)
}

#[cfg(test)]
#[path = "btt_precision_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "practice_hitbox_tests.rs"]
mod practice_hitbox_tests;
