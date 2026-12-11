//! Worker-allocated scoring workspace shared by the two target games.
use std::sync::OnceLock;
use hos_lock::Mutex;
use crate::model::{
    btt::{CourseOptions, CoursePrecision},
    btt_precision::{Attempt, ContactTarget, ScoringFrame, Summary, Verdict},
    cpu::rng::Rng,
    frame::Text,
    trace_hit::{TraceHit, POST_SIM_HITS},
};

const MAX_PARTS: usize = POST_SIM_HITS + crate::model::hitbox::SLOTS as usize;

pub(super) static PRECISION: OnceLock<Mutex<Box<PrecisionRun>>> = OnceLock::new();

pub(super) fn prepare() {
    PRECISION.get_or_init(|| Mutex::new(Box::new(PrecisionRun {
        attempt: Attempt::new(MAX_PARTS), frame: ScoringFrame::new(MAX_PARTS),
        rng: Rng::new(Rng::seed_from(crate::runtime::clock::uptime_ms(), 0xcfb5_a63c_9d42_86d0)),
        tick: 0, signature: 0, options: CourseOptions::default(), egg_generation: None,
        egg_serial: None, requested: None, winner: None, impact: None, native_tick: None, native_complete: true,
    })));
}

pub(super) struct PrecisionRun {
    pub(super) attempt: Attempt,
    pub(super) frame: ScoringFrame,
    pub(super) rng: Rng,
    pub(super) tick: u32,
    pub(super) signature: u64,
    pub(super) options: CourseOptions,
    egg_generation: Option<u32>,
    egg_serial: Option<u32>,
    requested: Option<u32>,
    winner: Option<u32>,
    impact: Option<[f32; 2]>,
    native_tick: Option<u32>,
    native_complete: bool,
}

/// Current P1 body, then the matching preceding post-simulation projectile sample.
pub(super) unsafe fn visit_candidates(at: usize, disc: bool, projectiles: &[TraceHit], mut visit: impl FnMut(TraceHit, bool)) -> bool {
    let complete = super::hitbox::visit_btt_body_hits(at, disc, &mut visit);
    projectiles.iter().copied().for_each(|hit| visit(hit, false));
    complete
}

impl PrecisionRun {
    pub(super) fn leave_eggs(&mut self) -> bool { self.egg_generation.take().is_some() }

    fn egg_generation(&mut self, generation: u32, rules: &mut super::hitbox_choice::EggRules) {
        if self.egg_generation != Some(generation) {
            rules.draw.restart();
            self.attempt.start(0, false, 1, 0, |_| unreachable!());
            self.egg_generation = Some(generation);
            self.egg_serial = None;
            self.options = rules.definition.options;
        }
    }

    pub(super) fn reserve_birth(&mut self, generation: u32, serial: u32, rules: &mut super::hitbox_choice::EggRules) -> Option<usize> {
        self.egg_generation(generation, rules);
        rules.draw.for_birth(serial, &rules.definition, self.attempt.egg_broken(), &mut self.rng)
    }

    pub(super) fn grade(&self, serial: u32) -> Option<crate::model::egg_progress::Grade> {
        Some(crate::model::egg_progress::Grade { serial, wrong: self.attempt.egg_wrong(serial)?, requested: self.requested, winner: self.winner })
    }

    pub(super) fn prepare_egg(&mut self, generation: u32, serial: u32, rules: &mut super::hitbox_choice::EggRules) {
        self.egg_generation(generation, rules);
        if self.egg_serial != Some(serial) {
            self.finish_egg_frame();
            self.impact = None;
            self.egg_serial = Some(serial);
            self.attempt.assign_egg(serial, &rules.definition, &mut rules.draw, &mut self.rng);
            self.requested = rules.draw.current().map(|i| i as u32);
            self.winner = None;
        }
    }

    pub(super) unsafe fn egg_frame(
        &mut self, at: usize, rules: &CoursePrecision, breaks_on: (u8, bool),
        position: Option<crate::model::eggs::Disc>, projectiles: (&[TraceHit], bool),
        mut available: impl FnMut(u32) -> bool,
    ) {
        self.tick = self.tick.wrapping_add(1);
        // Native CPU contacts have already been submitted at the collision. For
        // that target this pass adds only currently active parts and their clocks.
        let sample = super::hitbox::trace_tick();
        if self.native_tick.is_some_and(|captured| sample.wrapping_sub(captured) > 1) {
            self.finish_egg_frame();
        }
        let complete = rules.required_hits().is_empty() || visit_candidates(at, position.is_some(), projectiles.0, |candidate, trail| {
            let target = position.filter(|_| available(candidate.object)).map(|disc| (0, ContactTarget::practice(disc, trail)));
            self.frame.candidate(&self.attempt, rules, candidate, breaks_on, target, |_, _, _| {});
        });
        self.frame.observe(&mut self.attempt, self.tick, sample,
            complete && projectiles.1 && self.native_complete);
    }

    /// Bind the exact native attack slot before the article can be destroyed or
    /// the next ATTACK command can reuse its slot. The CPU pass owns the damage transition.
    pub(super) fn begin_native_hit(&mut self) {
        let sample = super::hitbox::trace_tick();
        if self.native_tick.is_some_and(|previous| previous != sample) { self.finish_egg_frame(); }
        self.native_tick = Some(sample);
    }

    pub(super) fn native_key(
        &mut self, rules: &CoursePrecision, breaks_on: (u8, bool), object: u32, slot: u8, hit: Option<TraceHit>,
    ) {
        if let Some(hit) = hit {
            self.frame.candidate(&self.attempt, rules, hit, breaks_on,
                [(0, ContactTarget::Defender { object, slot })], |_, _, _| {});
        } else {
            self.native_complete = false;
        }
    }

    pub(super) fn resolve_egg(&mut self, position: [f32; 2]) -> Option<(u32, f32)> {
        let (source, verdict) = self.frame.resolve(&mut self.attempt, 0);
        if source.is_some() { self.winner = self.frame.egg_choice(); }
        #[cfg(feature = "diag")]
        if verdict != Verdict::None {
            let summary = self.attempt.summary();
            crate::runtime::diag_log::enqueue_diagnostic(format_args!(
                "[EggsTrace] generation={:?} target={:?} verdict={verdict:?} hits={} wrong={} at={position:?}",
                self.egg_generation, self.egg_serial, summary.valid, summary.wrong,
            ));
        }
        if verdict == Verdict::Wrong { self.impact = Some(position); }
        source
    }

    pub(super) fn finish_egg_frame(&mut self) {
        self.frame.begin();
        self.native_tick = None;
        self.native_complete = true;
    }

    pub(super) fn feedback(
        &self, generation: u32, serial: u32, position: Option<[f32; 2]>, rules: &super::hitbox_choice::EggRules,
    ) -> Option<EggFeedback> {
        if self.egg_generation != Some(generation) { return None; }
        let current = self.egg_serial == Some(serial);
        let number = position.filter(|_| current).zip(self.attempt.requirement(0).map(|rule| rule.number));
        let impact = self.impact.filter(|_| current && self.options.flash && self.attempt.flashing(0));
        let caption = number.and_then(|_| rules.captions.get(rules.draw.current()?).copied());
        Some(EggFeedback { number, impact, caption,
            summary: self.options.counters.then(|| self.attempt.summary()) })
    }
}

pub(crate) struct EggFeedback {
    pub(crate) number: Option<([f32; 2], u32)>,
    pub(crate) impact: Option<[f32; 2]>,
    pub(crate) caption: Option<Text<64>>,
    pub(crate) summary: Option<Summary>,
}
