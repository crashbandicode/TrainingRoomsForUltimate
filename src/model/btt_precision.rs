//! Attempt-local scoring, feedback and frozen random requirements for Break the Targets.

use core::num::NonZeroU32;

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

#[derive(Clone, Copy, Debug)]
pub struct WrongContact {
    pub part: Part,
    /// A proof serial for a new rehit of this target by this part. A caller must
    /// establish that the rehit was eligible; elapsed wall time is insufficient.
    /// Serials advance within an activation, and zero is reserved.
    pub verified_rehit: Option<NonZeroU32>,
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
    this_tick: u32,
    rehit: [Option<NonZeroU32>; MAX],
}

impl PartState {
    fn contact(&mut self, target: usize, bit: u32, rehit: Option<NonZeroU32>) -> bool {
        if self.this_tick & bit != 0 {
            return false;
        }
        let first = self.contacted & bit == 0;
        let newer = rehit.is_some_and(|next| {
            self.rehit[target].is_none_or(|previous| {
                let distance = next.get().wrapping_sub(previous.get());
                distance > 0 && distance < (1 << 31)
            })
        });
        if !first && !newer {
            return false;
        }
        self.contacted |= bit;
        self.this_tick |= bit;
        self.rehit[target] = rehit;
        true
    }
}

pub struct Attempt {
    targets: Box<[Target]>,
    parts: Vec<PartState>,
    capacity: usize,
    tick: u32,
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

    pub fn observe_frame(&mut self, tick: u32, complete: bool, active: &[Part]) {
        if tick != self.tick {
            for state in &mut self.parts {
                state.this_tick = 0;
            }
        }
        self.tick = tick;
        self.complete = complete;
        for target in &mut self.targets {
            if target
                .flash
                .is_some_and(|start| tick.wrapping_sub(start) >= FLASH_TICKS)
            {
                target.flash = None;
            }
        }
        if !complete {
            return;
        }

        self.parts.retain(|state| active.contains(&state.part));
        for &part in active {
            if self.parts.len() == self.capacity {
                break;
            }
            if self.parts.iter().all(|state| state.part != part) {
                self.parts.push(PartState {
                    part,
                    contacted: 0,
                    this_tick: 0,
                    rehit: [None; MAX],
                });
            }
        }
    }

    /// Submit one decision per target, after checking every overlap. With
    /// incomplete observations a known correct contact still wins, while a
    /// wrong contact requires proof that no correct contact was hidden.
    pub fn contact(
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
                if state.contact(target, bit, overlap.verified_rehit) {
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

/// Preallocated per-pass contact evidence. A checked stamp represents all
/// eligible active parts, including sources whose volumes miss every target.
pub struct ScoringFrame {
    parts: Vec<Part>,
    wrong: Vec<u32>,
    best: [Option<(u32, f32)>; MAX],
    capacity: usize,
    overflow: bool,
}

impl ScoringFrame {
    pub fn new(max_parts: usize) -> Self {
        Self {
            parts: Vec::with_capacity(max_parts),
            wrong: Vec::with_capacity(max_parts),
            best: [None; MAX],
            capacity: max_parts,
            overflow: false,
        }
    }

    pub fn begin(&mut self) {
        self.parts.clear();
        self.wrong.clear();
        self.best.fill(None);
        self.overflow = false;
    }

    pub fn track(&mut self, part: Part) -> Option<usize> {
        if let Some(i) = self.parts.iter().position(|&active| active == part) {
            return Some(i);
        }
        let i = self.parts.len();
        if i == self.capacity {
            self.overflow = true;
            return None;
        }
        self.parts.push(part);
        self.wrong.push(0);
        Some(i)
    }

    pub fn overlap(
        &mut self,
        target: usize,
        part: Option<usize>,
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
        } else if let Some(mask) = part.and_then(|i| self.wrong.get_mut(i)) {
            *mask |= 1 << target;
        }
    }

    pub fn observe(&self, attempt: &mut Attempt, tick: u32, complete: bool) {
        attempt.observe_frame(tick, complete && !self.overflow, &self.parts);
    }

    pub fn resolve(&self, attempt: &mut Attempt, target: usize) -> (Option<(u32, f32)>, Verdict) {
        let Some(best) = self.best.get(target).copied() else {
            return (None, Verdict::None);
        };
        // Native geometry does not prove that a victim's rehit timer elapsed.
        let overlaps = self
            .parts
            .iter()
            .zip(&self.wrong)
            .filter_map(|(&part, &mask)| {
                (mask >> target & 1 != 0).then_some(WrongContact {
                    part,
                    verified_rehit: None,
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
        WrongContact {
            part,
            verified_rehit: None,
        }
    }

    fn rehit(part: Part, serial: u32) -> WrongContact {
        WrongContact {
            part,
            verified_rehit: NonZeroU32::new(serial),
        }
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
        play.observe_frame(1, true, &[BODY, ARTICLE]);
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
        play.observe_frame(1, true, &[BODY, BODY]);
        assert_eq!(
            play.contact(0, false, [wrong(BODY), wrong(BODY)]),
            Verdict::Wrong
        );
        play.observe_frame(2, true, &[BODY]);
        assert_eq!(play.contact(0, false, []), Verdict::None);
        play.observe_frame(3, true, &[BODY]);
        assert_eq!(play.contact(0, false, [wrong(BODY)]), Verdict::None);
        assert_eq!(play.summary().wrong, 1);
    }

    #[test]
    fn absence_in_incomplete_samples_cannot_rearm_or_decide_wrong() {
        let mut play = attempt(0b11);
        play.observe_frame(1, true, &[BODY]);
        assert_eq!(play.contact(0, false, [wrong(BODY)]), Verdict::Wrong);
        play.observe_frame(2, false, &[]);
        assert_eq!(play.contact(1, false, [wrong(ARTICLE)]), Verdict::None);
        assert_eq!(play.contact(1, true, []), Verdict::Valid);
        play.observe_frame(3, true, &[BODY]);
        assert_eq!(play.contact(0, false, [wrong(BODY)]), Verdict::None);
        assert_eq!(play.summary(), Summary { valid: 1, wrong: 1 });
    }

    #[test]
    fn detached_part_and_fresh_parts_rearm_independently() {
        let mut play = attempt(1);
        play.observe_frame(1, true, &[BODY]);
        assert_eq!(play.contact(0, false, [wrong(BODY)]), Verdict::Wrong);
        play.observe_frame(2, true, &[NEXT_PART, ARTICLE]);
        assert_eq!(
            play.contact(0, false, [wrong(NEXT_PART), wrong(ARTICLE)]),
            Verdict::Wrong
        );
        play.observe_frame(3, true, &[BODY, NEXT_PART, ARTICLE]);
        assert_eq!(
            play.contact(0, false, [wrong(BODY), wrong(ARTICLE)]),
            Verdict::Wrong
        );
        assert_eq!(play.summary().wrong, 4);
    }

    #[test]
    fn verified_rehit_can_rearm_once_per_serial_after_initial_contact() {
        let mut play = attempt(1);
        play.observe_frame(10, true, &[ARTICLE]);
        assert_eq!(play.contact(0, false, [wrong(ARTICLE)]), Verdict::Wrong);
        assert_eq!(play.contact(0, false, [rehit(ARTICLE, 7)]), Verdict::None);
        play.observe_frame(11, true, &[ARTICLE]);
        assert_eq!(
            play.contact(0, false, [rehit(ARTICLE, 7), rehit(ARTICLE, 7)]),
            Verdict::Wrong
        );
        play.observe_frame(12, true, &[ARTICLE]);
        assert_eq!(play.contact(0, false, [rehit(ARTICLE, 7)]), Verdict::None);
        assert_eq!(play.contact(0, false, [rehit(ARTICLE, 8)]), Verdict::Wrong);
        assert_eq!(play.summary().wrong, 3);
    }

    #[test]
    fn flash_is_per_target_and_expires_across_tick_wrap() {
        let mut play = attempt(0b11);
        let start = u32::MAX - 1;
        play.observe_frame(start, true, &[BODY]);
        assert_eq!(play.contact(0, false, [wrong(BODY)]), Verdict::Wrong);
        assert!(play.flashing(0));
        assert!(!play.flashing(1));
        play.observe_frame(start.wrapping_add(1), true, &[BODY]);
        assert_eq!(play.contact(1, false, [wrong(BODY)]), Verdict::Wrong);
        play.observe_frame(start.wrapping_add(FLASH_TICKS), true, &[BODY]);
        assert!(!play.flashing(0));
        assert!(play.flashing(1));
        play.retry();
        assert!(!play.flashing(1));
    }

    #[test]
    fn accuracy_ignores_whiffs_rounds_and_resets_for_retry() {
        let mut play = attempt(0b111);
        play.observe_frame(1, true, &[BODY]);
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
        play.observe_frame(2, true, &[BODY]);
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
        play.observe_frame(1, true, &[BODY]);
        assert_eq!(play.contact(0, false, [wrong(BODY)]), Verdict::Wrong);
        play.observe_frame(2, true, &[BODY, ARTICLE]);
        assert_eq!(play.contact(0, false, [wrong(ARTICLE)]), Verdict::None);
        play.observe_frame(3, true, &[ARTICLE]);
        assert_eq!(play.contact(0, false, [wrong(ARTICLE)]), Verdict::Wrong);
        assert_eq!(play.parts.capacity(), 1);
    }

    #[test]
    fn replayed_rehit_serial_is_rejected_and_wrap_advances() {
        let mut play = attempt(1);
        play.observe_frame(1, true, &[BODY]);
        assert_eq!(
            play.contact(0, false, [rehit(BODY, u32::MAX - 1)]),
            Verdict::Wrong
        );
        play.observe_frame(2, true, &[BODY]);
        assert_eq!(
            play.contact(0, false, [rehit(BODY, u32::MAX)]),
            Verdict::Wrong
        );
        play.observe_frame(3, true, &[BODY]);
        assert_eq!(play.contact(0, false, [rehit(BODY, 1)]), Verdict::Wrong);
        play.observe_frame(4, true, &[BODY]);
        assert_eq!(
            play.contact(0, false, [rehit(BODY, u32::MAX)]),
            Verdict::None
        );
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
        let body = frame.track(BODY);
        let article = frame.track(ARTICLE);
        frame.overlap(0, body, BODY.object, 9.0, false);
        frame.overlap(0, article, ARTICLE.object, 2.0, true);
        frame.overlap(0, body, BODY.object, 4.0, true);
        frame.overlap(1, article, ARTICLE.object, 1.0, false);
        frame.observe(&mut play, 1, true);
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
        let body = frame.track(BODY);
        frame.overlap(0, body, BODY.object, 1.0, false);
        frame.observe(&mut play, 1, true);
        assert_eq!(frame.resolve(&mut play, 0), (None, Verdict::Wrong));

        frame.begin();
        let article = frame.track(ARTICLE);
        assert_eq!(frame.track(BODY), None);
        frame.overlap(1, article, ARTICLE.object, 1.0, false);
        frame.observe(&mut play, 2, true);
        assert_eq!(frame.resolve(&mut play, 1), (None, Verdict::None));

        frame.begin();
        let article = frame.track(ARTICLE);
        frame.overlap(1, article, ARTICLE.object, 1.0, false);
        frame.observe(&mut play, 3, false);
        assert_eq!(frame.resolve(&mut play, 1), (None, Verdict::None));

        frame.begin();
        let body = frame.track(BODY);
        frame.overlap(0, body, BODY.object, 1.0, false);
        frame.overlap(1, body, BODY.object, 1.0, true);
        frame.observe(&mut play, 4, true);
        assert_eq!(frame.resolve(&mut play, 0), (None, Verdict::None));
        assert_eq!(
            frame.resolve(&mut play, 1),
            (Some((BODY.object, 1.0)), Verdict::Valid)
        );
    }
}
}
