//! Attempt-local scoring, feedback and frozen random requirements for Break the Targets.

use super::{btt::MAX, cpu::rng::Rng, trace_hit::TraceKey};

pub const FLASH_TICKS: u32 = 30;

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
    flash: Option<u32>,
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

    /// None permits any approved rule. An unrestricted course approves every
    /// eligible hit. Hazards and out-of-range indices have no assignment.
    pub fn requirement(&self, target: usize) -> Option<NumberedRule> {
        self.targets.get(target)?.rule
    }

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

/// Preallocated per-pass contact evidence. A checked stamp represents all
/// eligible active parts, including sources whose volumes miss every target.
pub struct ScoringFrame {
    active: Vec<ObservedPart>,
    slots: Vec<SlotContacts>,
    best: [Option<(u32, f32)>; MAX],
    capacity: usize,
    overflow: bool,
}

impl ScoringFrame {
    pub fn new(max_parts: usize) -> Self {
        Self {
            active: Vec::with_capacity(max_parts),
            slots: Vec::with_capacity(max_parts),
            best: [None; MAX],
            capacity: max_parts,
            overflow: false,
        }
    }

    pub fn begin(&mut self) {
        self.active.clear();
        self.slots.clear();
        self.best.fill(None);
        self.overflow = false;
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
    ) {
        let Some(best) = self.best.get_mut(target) else {
            return;
        };
        if approved {
            if best.is_none_or(|(_, previous)| depth > previous) {
                *best = Some((object, depth));
            }
        } else if let Some(slot) = slot.and_then(|i| self.slots.get_mut(i)) {
            slot.wrong |= 1 << target;
        }
    }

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
    let key = rule.key;
    let values = [
        target as u64,
        u64::from(rule.number),
        u64::from(key.kind as u32),
        key.motion,
        u64::from(key.slot),
        u64::from(key.part),
        key.line,
    ];
    for byte in values.into_iter().flat_map(u64::to_le_bytes) {
        signature = (signature ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
    }
    signature.max(1)
}

#[cfg(test)]
lib_unit_tests! {
mod tests {
    use super::*;

    const BODY: Part = Part { object: 1, part: 0 };
    const NEXT_PART: Part = Part { object: 1, part: 1 };
    const ARTICLE: Part = Part {
        object: 0x1000_0010,
        part: 0,
    };

    fn wrong(part: Part) -> WrongContact {
        WrongContact { part, interval: 0 }
    }

    fn issuer(execution: u32, frame: f32, stopped: bool) -> IssuerClock {
        IssuerClock { execution, frame, stopped }
    }

    fn observe(play: &mut Attempt, tick: u32, complete: bool, parts: &[Part]) {
        let active: Vec<_> = parts.iter().map(|&part| ObservedPart {
            part, clock: Some(issuer(1, tick as f32, false)),
        }).collect();
        play.observe_frame(tick, tick, complete, &active);
    }

    fn rules() -> [NumberedRule; 3] {
        [2, 6, 300].map(|number| NumberedRule {
            key: TraceKey {
                kind: 0,
                motion: 1,
                slot: 0,
                part: 0,
                line: u64::from(number),
            },
            number,
        })
    }

    fn attempt(mask: u32) -> Attempt {
        let mut play = Attempt::new(4);
        play.start(0, false, mask, 0, |_| unreachable!());
        play
    }

    #[test]
    fn correct_contact_wins_without_wrong_even_when_other_parts_overlap() {
        let mut play = attempt(0b11);
        observe(&mut play, 1, true, &[BODY, ARTICLE]);
        assert_eq!(
            play.contact(0, true, [wrong(BODY), wrong(ARTICLE)]),
            Verdict::Valid
        );
        assert_eq!(play.contact(0, true, [wrong(BODY)]), Verdict::None);
        assert_eq!(play.summary(), Summary { valid: 1, wrong: 0 });
        assert!(!play.flashing(0));
    }

    #[test]
    fn same_part_reissue_and_separation_without_clear_cannot_rearm() {
        let mut play = attempt(1);
        observe(&mut play, 1, true, &[BODY, BODY]);
        assert_eq!(
            play.contact(0, false, [wrong(BODY), wrong(BODY)]),
            Verdict::Wrong
        );
        observe(&mut play, 2, true, &[BODY]);
        assert_eq!(play.contact(0, false, []), Verdict::None);
        observe(&mut play, 3, true, &[BODY]);
        assert_eq!(play.contact(0, false, [wrong(BODY)]), Verdict::None);
        assert_eq!(play.summary().wrong, 1);
    }

    #[test]
    fn absence_in_incomplete_samples_cannot_rearm_or_decide_wrong() {
        let mut play = attempt(0b11);
        observe(&mut play, 1, true, &[BODY]);
        assert_eq!(play.contact(0, false, [wrong(BODY)]), Verdict::Wrong);
        observe(&mut play, 2, false, &[]);
        assert_eq!(play.contact(1, false, [wrong(ARTICLE)]), Verdict::None);
        assert_eq!(play.contact(1, true, []), Verdict::Valid);
        observe(&mut play, 3, true, &[BODY]);
        assert_eq!(play.contact(0, false, [wrong(BODY)]), Verdict::None);
        assert_eq!(play.summary(), Summary { valid: 1, wrong: 1 });
    }

    #[test]
    fn detached_part_and_fresh_parts_rearm_independently() {
        let mut play = attempt(1);
        observe(&mut play, 1, true, &[BODY]);
        assert_eq!(play.contact(0, false, [wrong(BODY)]), Verdict::Wrong);
        observe(&mut play, 2, true, &[NEXT_PART, ARTICLE]);
        assert_eq!(
            play.contact(0, false, [wrong(NEXT_PART), wrong(ARTICLE)]),
            Verdict::Wrong
        );
        observe(&mut play, 3, true, &[BODY, NEXT_PART, ARTICLE]);
        assert_eq!(
            play.contact(0, false, [wrong(BODY), wrong(ARTICLE)]),
            Verdict::Wrong
        );
        assert_eq!(play.summary().wrong, 4);
    }

    #[test]
    fn rehit_uses_the_overlapping_slots_interval_and_each_targets_last_contact() {
        let mut play = attempt(0b11);
        let mut frame = ScoringFrame::new(4);
        let pass = |frame: &mut ScoringFrame, play: &mut Attempt, tick, motion, contacts: &[(usize, u16)]| {
            frame.begin();
            for &(target, interval) in contacts {
                let slot = frame.track(ARTICLE, issuer(9, motion, false), interval);
                frame.overlap(target, slot, ARTICLE.object, 1.0, false);
            }
            frame.observe(play, tick, tick, true);
            [frame.resolve(play, 0).1, frame.resolve(play, 1).1]
        };
        assert_eq!(pass(&mut frame, &mut play, 1, 10.0, &[(0, 6), (0, 3)]), [Verdict::Wrong, Verdict::None]);
        assert_eq!(pass(&mut frame, &mut play, 2, 11.0, &[(0, 3), (1, 3)]), [Verdict::None, Verdict::Wrong]);
        // An overwritten slot in the same part still uses the previous contact.
        assert_eq!(pass(&mut frame, &mut play, 3, 12.75, &[(0, 3), (1, 3)]), [Verdict::None; 2]);
        assert_eq!(pass(&mut frame, &mut play, 4, 13.0, &[(0, 6), (1, 3)]), [Verdict::None; 2]);
        assert_eq!(pass(&mut frame, &mut play, 5, 13.25, &[(0, 3), (1, 3)]), [Verdict::Wrong, Verdict::None]);
        assert_eq!(pass(&mut frame, &mut play, 6, 14.0, &[(0, 3), (1, 3)]), [Verdict::None, Verdict::Wrong]);
        assert_eq!(pass(&mut frame, &mut play, 7, 17.0, &[(0, 0), (1, 0)]), [Verdict::None; 2]);
        assert_eq!(play.summary().wrong, 4);
    }

    #[test]
    fn rehit_requires_progress_through_complete_samples_and_a_live_motion() {
        let mut play = attempt(1);
        let mut frame = ScoringFrame::new(4);
        let pass = |frame: &mut ScoringFrame, play: &mut Attempt, tick, serial, motion, stopped, complete, execution| {
            frame.begin();
            let slot = frame.track(BODY, issuer(execution, motion, stopped), 3);
            frame.overlap(0, slot, BODY.object, 1.0, false);
            frame.observe(play, tick, serial, complete);
            frame.resolve(play, 0).1
        };
        assert_eq!(pass(&mut frame, &mut play, 1, 10, 1.0, false, true, 7), Verdict::Wrong);
        assert_eq!(pass(&mut frame, &mut play, 2, 11, 2.0, false, true, 7), Verdict::None);
        assert_eq!(pass(&mut frame, &mut play, 3, 12, 2.0, true, true, 7), Verdict::None);
        assert_eq!(pass(&mut frame, &mut play, 4, 13, 4.0, true, true, 7), Verdict::None);
        assert_eq!(pass(&mut frame, &mut play, 5, 14, 4.0, false, true, 7), Verdict::None);
        assert_eq!(pass(&mut frame, &mut play, 6, 15, 6.0, false, false, 7), Verdict::None);
        assert_eq!(pass(&mut frame, &mut play, 7, 16, 8.0, false, true, 7), Verdict::None);
        assert_eq!(pass(&mut frame, &mut play, 8, 17, 11.0, false, true, 7), Verdict::Wrong);
        assert_eq!(pass(&mut frame, &mut play, 9, 19, 20.0, false, true, 7), Verdict::None);
        assert_eq!(pass(&mut frame, &mut play, 10, 20, 0.0, false, true, 8), Verdict::None);
        assert_eq!(pass(&mut frame, &mut play, 11, 21, 0.0, false, true, 8), Verdict::None);
        assert_eq!(pass(&mut frame, &mut play, 12, 22, 3.0, false, true, 8), Verdict::Wrong);
        assert_eq!(pass(&mut frame, &mut play, 13, 23, 1.0, false, true, 8), Verdict::None);
    }

    #[test]
    fn flash_is_per_target_and_expires_across_tick_wrap() {
        let mut play = attempt(0b11);
        let start = u32::MAX - 1;
        observe(&mut play, start, true, &[BODY]);
        assert_eq!(play.contact(0, false, [wrong(BODY)]), Verdict::Wrong);
        assert!(play.flashing(0));
        assert!(!play.flashing(1));
        observe(&mut play, start.wrapping_add(1), true, &[BODY]);
        assert_eq!(play.contact(1, false, [wrong(BODY)]), Verdict::Wrong);
        observe(&mut play, start.wrapping_add(FLASH_TICKS), true, &[BODY]);
        assert!(!play.flashing(0));
        assert!(play.flashing(1));
        play.retry();
        assert!(!play.flashing(1));
    }

    #[test]
    fn accuracy_ignores_whiffs_rounds_and_resets_for_retry() {
        let mut play = attempt(0b111);
        observe(&mut play, 1, true, &[BODY]);
        assert_eq!(play.contact(0, false, []), Verdict::None);
        assert_eq!(play.summary().percent(), None);
        assert_eq!(play.contact(3, true, [wrong(BODY)]), Verdict::None);
        assert_eq!(play.contact(0, false, [wrong(BODY)]), Verdict::Wrong);
        assert_eq!(play.contact(0, true, []), Verdict::Valid);
        assert_eq!(play.contact(1, true, []), Verdict::Valid);
        assert_eq!(play.summary().percent(), Some(67));
        assert_eq!(play.contact(2, true, []), Verdict::Valid);
        assert_eq!(play.summary().percent(), Some(75));
        play.retry();
        assert_eq!(play.summary().percent(), None);
        observe(&mut play, 2, true, &[BODY]);
        assert_eq!(play.contact(0, false, [wrong(BODY)]), Verdict::Wrong);
    }

    #[test]
    fn seeded_deal_is_stable_keeps_original_numbers_and_skips_hazards() {
        let mut play = Attempt::new(4);
        let rules = rules();
        let mask = 0b1111_1101;
        play.start(0, true, mask, rules.len(), |i| rules[i]);
        let dealt = core::array::from_fn::<_, 8, _>(|i| play.requirement(i));
        let signature = play.assignment_signature();
        assert_ne!(signature, 0);
        assert_eq!(dealt[1], None);
        assert!(dealt.iter().flatten().all(|rule| rules.contains(rule)));
        assert!(dealt.iter().flatten().any(|rule| rule.number == 300));
        play.retry();
        assert_eq!(signature, play.assignment_signature());
        assert_eq!(dealt, core::array::from_fn(|i| play.requirement(i)));
        play.start(0, true, mask, rules.len(), |i| rules[i]);
        assert_eq!(signature, play.assignment_signature());
        assert_eq!(dealt, core::array::from_fn(|i| play.requirement(i)));
        play.start(1, true, mask, rules.len(), |i| rules[i]);
        assert_ne!(signature, play.assignment_signature());
    }

    #[test]
    fn no_random_means_any_approved_and_single_rule_keeps_its_number() {
        let mut play = Attempt::new(4);
        let [first, second, _] = rules();
        play.start(0, false, 0b11, 2, |_| unreachable!());
        for i in 0..2 {
            assert_eq!(play.requirement(i), None);
            assert!(play.accepts(i, first.key, |_| true));
            assert!(play.accepts(i, second.key, |_| true));
            assert!(!play.accepts(i, first.key, |_| false));
        }
        assert_eq!(play.assignment_signature(), 0);
        play.start(0, true, 0b11, 1, |_| second);
        assert_eq!(play.requirement(0), Some(second));
        assert_eq!(play.requirement(1), Some(second));
        assert!(!play.accepts(0, first.key, |_| true));
        assert!(play.accepts(0, second.key, |_| false));
        play.start(0, true, 1, 0, |_| unreachable!());
        assert_eq!(play.requirement(0), None);
        assert_eq!(play.assignment_signature(), 0);
    }

    #[test]
    fn track_capacity_can_replace_detached_parts_without_growing() {
        let mut play = Attempt::new(1);
        play.start(0, false, 1, 0, |_| unreachable!());
        observe(&mut play, 1, true, &[BODY]);
        assert_eq!(play.contact(0, false, [wrong(BODY)]), Verdict::Wrong);
        observe(&mut play, 2, true, &[BODY, ARTICLE]);
        assert_eq!(play.contact(0, false, [wrong(ARTICLE)]), Verdict::None);
        observe(&mut play, 3, true, &[ARTICLE]);
        assert_eq!(play.contact(0, false, [wrong(ARTICLE)]), Verdict::Wrong);
        assert_eq!(play.parts.capacity(), 1);
    }

    #[test]
    fn repeated_frame_and_same_tick_cannot_count_twice_even_when_serial_wraps() {
        let mut play = attempt(1);
        let mut frame = ScoringFrame::new(4);
        frame.begin();
        let slot = frame.track(BODY, issuer(1, 3.0, false), 1);
        frame.overlap(0, slot, BODY.object, 1.0, false);
        frame.observe(&mut play, u32::MAX, u32::MAX, true);
        assert_eq!(frame.resolve(&mut play, 0).1, Verdict::Wrong);
        assert_eq!(frame.resolve(&mut play, 0).1, Verdict::None);
        frame.begin();
        let slot = frame.track(BODY, issuer(1, 4.0, false), 1);
        frame.overlap(0, slot, BODY.object, 1.0, false);
        frame.observe(&mut play, 0, 0, true);
        assert_eq!(frame.resolve(&mut play, 0).1, Verdict::Wrong);
        assert_eq!(frame.resolve(&mut play, 0).1, Verdict::None);
        frame.observe(&mut play, 1, 1, true);
        assert_eq!(frame.resolve(&mut play, 0).1, Verdict::None);
        frame.begin();
        frame.observe(&mut play, 2, 1, true);
        frame.begin();
        let slot = frame.track(BODY, issuer(1, 4.0, false), 1);
        frame.overlap(0, slot, BODY.object, 1.0, false);
        frame.observe(&mut play, 3, 2, true);
        assert_eq!(frame.resolve(&mut play, 0).1, Verdict::None);
    }

    #[test]
    fn deal_signature_tracks_layout_and_actual_rule() {
        let mut play = Attempt::new(4);
        let [mut rule, _, _] = rules();
        play.start(0, true, 0b11, 1, |_| rule);
        let same_rule = play.assignment_signature();
        play.start(1000, true, 0b11, 1, |_| rule);
        assert_eq!(same_rule, play.assignment_signature());
        play.start(0, true, 0b101, 1, |_| rule);
        assert_ne!(same_rule, play.assignment_signature());
        rule.key.line += 1;
        play.start(0, true, 0b11, 1, |_| rule);
        assert_ne!(same_rule, play.assignment_signature());
    }

    #[test]
    fn assignment_uses_directional_trace_key_matching() {
        let mut play = Attempt::new(4);
        let [mut choice, _, _] = rules();
        let early = TraceKey {
            line: choice.key.line | (3 << 48),
            ..choice.key
        };
        let late = TraceKey {
            line: choice.key.line | (6 << 48),
            ..choice.key
        };
        play.start(0, true, 1, 1, |_| choice);
        assert!(play.accepts(0, early, |_| false));
        assert!(play.accepts(0, late, |_| false));
        choice.key = early;
        play.start(0, true, 1, 1, |_| choice);
        assert!(play.accepts(0, early, |_| false));
        assert!(!play.accepts(0, late, |_| true));
    }

    #[test]
    fn frame_keeps_deepest_correct_and_defers_wrong_until_all_contacts() {
        let mut play = attempt(0b11);
        let mut frame = ScoringFrame::new(4);
        frame.begin();
        let body = frame.track(BODY, issuer(1, 0.0, false), 0);
        let article = frame.track(ARTICLE, issuer(1, 0.0, false), 0);
        frame.overlap(0, body, BODY.object, 9.0, false);
        frame.overlap(0, article, ARTICLE.object, 2.0, true);
        frame.overlap(0, body, BODY.object, 4.0, true);
        frame.overlap(1, article, ARTICLE.object, 1.0, false);
        frame.observe(&mut play, 1, 1, true);
        assert_eq!(
            frame.resolve(&mut play, 0),
            (Some((BODY.object, 4.0)), Verdict::Valid)
        );
        assert_eq!(frame.resolve(&mut play, 1), (None, Verdict::Wrong));
        assert_eq!(play.summary(), Summary { valid: 1, wrong: 1 });
        assert_eq!(play.flash_mask(), 0b10);
    }

    #[test]
    fn frame_gap_and_working_set_overflow_suppress_wrong_without_rearm() {
        let mut play = attempt(0b11);
        let mut frame = ScoringFrame::new(1);
        frame.begin();
        let body = frame.track(BODY, issuer(1, 0.0, false), 0);
        frame.overlap(0, body, BODY.object, 1.0, false);
        frame.observe(&mut play, 1, 1, true);
        assert_eq!(frame.resolve(&mut play, 0), (None, Verdict::Wrong));

        frame.begin();
        let article = frame.track(ARTICLE, issuer(1, 0.0, false), 0);
        assert_eq!(frame.track(BODY, issuer(1, 0.0, false), 0), None);
        frame.overlap(1, article, ARTICLE.object, 1.0, false);
        frame.observe(&mut play, 2, 2, true);
        assert_eq!(frame.resolve(&mut play, 1), (None, Verdict::None));

        frame.begin();
        let article = frame.track(ARTICLE, issuer(1, 0.0, false), 0);
        frame.overlap(1, article, ARTICLE.object, 1.0, false);
        frame.observe(&mut play, 3, 3, false);
        assert_eq!(frame.resolve(&mut play, 1), (None, Verdict::None));

        frame.begin();
        let body = frame.track(BODY, issuer(1, 0.0, false), 0);
        frame.overlap(0, body, BODY.object, 1.0, false);
        frame.overlap(1, body, BODY.object, 1.0, true);
        frame.observe(&mut play, 4, 4, true);
        assert_eq!(frame.resolve(&mut play, 0), (None, Verdict::None));
        assert_eq!(
            frame.resolve(&mut play, 1),
            (Some((BODY.object, 1.0)), Verdict::Valid)
        );
    }
}
}
