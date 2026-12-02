//! Session trace data. Retain pose and collision samples from the same observer tick.
use crate::model::{eggs::Hit, trace_hit::{TraceHit, TraceKey}};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TracePose {
    pub at: [f32; 2],
    pub kind: i32,
    pub facing: f32,
    pub motion: [u32; 2],
}

struct Frame {
    pose: Option<TracePose>,
    end: u16,
}

struct Rule {
    id: u16,
    raw: TraceKey,
    uses_frame: bool,
}

impl Rule {
    fn selection(&self) -> TraceKey {
        if self.uses_frame { self.raw } else { self.raw.without_write_frame() }
    }
}

struct Observation {
    rule: u16,
    object: u32,
    execution: u32,
    pill: Hit,
}

pub(crate) struct TraceTake {
    frames: Vec<Frame>,
    hits: Vec<Observation>,
    keys: Vec<Rule>,
    anchor: Option<TracePose>,
}

/// Both ends move with the fighter's root. An equal pair stays a sphere.
pub(crate) fn translate(Hit(a, b, radius, damage): Hit, offset: [f32; 3]) -> Hit {
    let add = |point: [f32; 3]| core::array::from_fn(|i| point[i] + offset[i]);
    Hit(add(a), add(b), radius, damage)
}

impl TraceTake {
    /// Reserve everything before the game takes ownership of the Record chord.
    pub(crate) fn new(frames: usize, hits: usize) -> Option<Self> {
        if hits > usize::from(u16::MAX) - 8 { return None; }
        let mut take = Self { frames: Vec::new(), hits: Vec::new(), keys: Vec::new(), anchor: None };
        take.frames.try_reserve_exact(frames).ok()?;
        take.hits.try_reserve_exact(hits).ok()?;
        // There can be no more identities than there are shapes.
        take.keys.try_reserve_exact(hits).ok()?;
        Some(take)
    }

    pub(crate) fn len(&self) -> usize { self.frames.len() }
    pub(crate) fn anchor(&self) -> Option<TracePose> { self.anchor }
    pub(crate) fn pose(&self, at: usize) -> Option<TracePose> { self.frames.get(at)?.pose }

    fn first_hit(&self, at: usize) -> usize {
        at.checked_sub(1).map_or(0, |prev| usize::from(self.frames[prev].end))
    }

    pub(crate) fn activity(&self, at: usize) -> Option<bool> {
        let frame = self.frames.get(at)?;
        frame.pose.map(|_| usize::from(frame.end) > self.first_hit(at))
    }

    pub(crate) fn hitboxes(&self, at: usize) -> impl Iterator<Item = (u16, TraceKey, Hit)> + '_ {
        let range = self.frames.get(at).map_or(0..0, |frame| self.first_hit(at)..usize::from(frame.end));
        self.hits[range].iter().map(|hit| {
            let rule = &self.keys[usize::from(hit.rule)];
            (rule.id, rule.raw, hit.pill)
        })
    }

    pub(crate) fn selection_key(&self, raw: TraceKey) -> TraceKey {
        self.keys.iter().find(|rule| rule.raw == raw).map_or(raw, Rule::selection)
    }

    /// On the worker, test whether identical literals appeared at separate
    /// write frames within one execution, then number the resulting rules.
    pub(crate) fn finish(&mut self) -> bool {
        let mut occurrences = HashMap::new();
        if occurrences.try_reserve(self.hits.len()).is_err() { return false; }
        for hit in &self.hits {
            let current = usize::from(hit.rule);
            let literals = self.keys[current].raw.without_write_frame();
            if let Some(prior) = occurrences.insert((hit.object, hit.execution, literals), current) {
                if prior != current {
                    self.keys[prior].uses_frame = true;
                    self.keys[current].uses_frame = true;
                }
            }
        }
        occurrences.clear();
        for rule in self.keys.iter().filter(|rule| rule.uses_frame) {
            occurrences.insert((0, 0, rule.raw.without_write_frame()), 0);
        }
        for rule in &mut self.keys {
            rule.uses_frame = occurrences.contains_key(&(0, 0, rule.raw.without_write_frame()));
        }
        occurrences.clear();
        for rule in &mut self.keys {
            let id = occurrences.entry((0, 0, rule.selection())).or_insert(usize::from(rule.id));
            rule.id = *id as u16;
        }
        true
    }

    /// Full storage ends the take on the last complete frame.
    pub(crate) fn push(&mut self, pose: Option<TracePose>, body: u32, z: f32, hits: &[TraceHit]) -> bool {
        if self.frames.len() == self.frames.capacity() { return false; }
        if let Some(frame) = pose {
            if hits.len() > self.hits.capacity() - self.hits.len() { return false; }
            let offset = [-frame.at[0], -frame.at[1], -z];
            let (prev_keys, prev_hits) = (self.keys.len(), self.hits.len());
            for hit in hits {
                let Some(index) = self.intern(hit, body) else {
                    self.keys.truncate(prev_keys);
                    self.hits.truncate(prev_hits);
                    return false;
                };
                self.hits.push(Observation { rule: index, object: hit.object, execution: hit.execution,
                    pill: translate(hit.pill, offset) });
            }
            self.anchor.get_or_insert(frame);
        }
        self.frames.push(Frame { pose, end: self.hits.len() as u16 });
        true
    }

    fn intern(&mut self, hit: &TraceHit, body: u32) -> Option<u16> {
        if let Some(index) = self.keys.iter().position(|rule| rule.raw == hit.key) {
            return u16::try_from(index).ok();
        }
        if self.keys.len() == self.keys.capacity() { return None; }
        let index = u16::try_from(self.keys.len()).ok()?;
        // Reserve the native slot ids for unambiguous body attacks. Rewrites
        // and weapons get disjoint ids even if their slot numbers coincide.
        let slot = u16::from(hit.key.slot);
        let id = if hit.object == body && slot < 8 && !self.keys.iter().any(|rule| rule.id == slot) {
            slot
        } else {
            index.checked_add(8)?
        };
        self.keys.push(Rule { id, raw: hit.key, uses_frame: false });
        Some(index)
    }
}

#[derive(Default)]
pub(crate) struct TraceCursor {
    pub(crate) frame: usize,
    pub(crate) focus: Option<u16>,
}

impl TraceCursor {
    pub(crate) fn seek(&mut self, take: &TraceTake, delta: i32) {
        self.frame = self.frame.saturating_add_signed(delta as isize).min(take.len().saturating_sub(1));
        let mut ids = take.hitboxes(self.frame).map(|(id, _, _)| id);
        if !ids.any(|id| Some(id) == self.focus) {
            self.focus = take.hitboxes(self.frame).map(|(id, _, _)| id).min();
        }
    }

    pub(crate) fn browse(&mut self, take: &TraceTake, direction: i32) {
        let Some(current) = self.focus else { return };
        let ids = || take.hitboxes(self.frame).map(|(id, _, _)| id);
        self.focus = if direction < 0 {
            ids().filter(|&id| id < current).max().or_else(|| ids().max())
        } else {
            ids().filter(|&id| id > current).min().or_else(|| ids().min())
        };
    }

    pub(crate) fn focused_key(&self, take: &TraceTake) -> Option<TraceKey> {
        let focus = self.focus?;
        take.hitboxes(self.frame).find_map(|(id, key, _)| (id == focus).then_some(key))
    }
}

#[cfg(test)]
#[path = "target_trace_tests.rs"]
mod tests;
