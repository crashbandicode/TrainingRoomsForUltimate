//! Cycle and hat traversal for the swap engine's fixed-capacity planning paths.

use crate::model::ordered_roster::ALL_ROSTER;
use crate::model::trio::{TrioFighter, CHOICES};
pub use crate::model::ordered_roster::OrderedFighterRoster;

/// Allocation-free roster and hat lists (R5, F10): the catalog bounds their length.
pub type FighterList = crate::engine::compat::fixed::FixedList<TrioFighter, { CHOICES.len() }>;
pub type KindList = crate::engine::compat::fixed::FixedList<u32, { CHOICES.len() }>;

impl OrderedFighterRoster {
    pub fn fighters(&self) -> Vec<TrioFighter> {
        self.fighters_excluding(None)
    }

    /// `hat_kinds` without heap (the preload planner's per-tick form).
    pub fn hat_kinds_fixed(&self) -> KindList {
        let mut out = KindList::new(0);
        for fighter in self.fighters_excluding_fixed(None).iter() {
            if fighter.kind() != TrioFighter::KIRBY.kind() {
                out.push(fighter.kind());
            }
        }
        out
    }

    pub fn fighters_excluding(&self, original: Option<u32>) -> Vec<TrioFighter> {
        self.fighters_excluding_fixed(original).to_vec()
    }

    /// `fighters_excluding` without heap: All in CSS order, otherwise by rank, excluding the original's native group.
    pub fn fighters_excluding_fixed(&self, original: Option<u32>) -> FighterList {
        use super::roster_grid::{css_order_each, group_kind};
        let mut out = FighterList::new(TrioFighter::MARIO);
        let (header, ranks) = self.header_and_ranks();
        if header == ALL_ROSTER {
            let kinds: [u32; CHOICES.len()] = std::array::from_fn(|index| CHOICES[index].0);
            css_order_each(&kinds, &self.rank_values(), original, |kind| {
                if let Some(fighter) = self.choice(kind) { out.push(fighter); }
            });
            return out;
        }
        let excluded = original.map(group_kind);
        for rank in 1..=CHOICES.len() as u8 {
            let Some(index) = ranks.iter().position(|&candidate| candidate == rank) else { break };
            let kind = CHOICES[index].0;
            if excluded != Some(group_kind(kind)) {
                if let Some(fighter) = self.choice_at(index) { out.push(fighter); }
            }
        }
        out
    }
}
