use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::model::fighter_choices::{costume_row_index, COSTUME_ROWS};
use crate::model::trio::{
    TrioFighter, CHOICES, LEGACY_CHOICE_COUNT, MII_ALPHA_CHOICE_COUNT, MII_CLASSES_CHOICE_COUNT,
    PRE_IC_CHOICE_COUNT, PRE_MII_CHOICE_COUNT,
};

pub(crate) const ALL_ROSTER: u8 = 1;
const RANK_VALUES: usize = 1 + CHOICES.len();
pub(crate) const CYCLE_VALUES: usize = RANK_VALUES + CHOICES.len();

/// Allocation-free roster and hat lists (R5, F10): the catalog bounds their length.
pub type FighterList = crate::engine::compat::fixed::FixedList<TrioFighter, { CHOICES.len() }>;
pub type KindList = crate::engine::compat::fixed::FixedList<u32, { CHOICES.len() }>;

/// Catalog positions stay fixed. A selected fighter has one cycle rank and an optional relative form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OrderedFighterRoster {
    header: u8,
    ranks: [u8; CHOICES.len()],
    /// Only declared costume rows need storage; rank and wire order are still the stable fighter catalog.
    forms: [u8; COSTUME_ROWS.len()],
}

impl OrderedFighterRoster {
    pub const fn all() -> Self {
        Self { header: ALL_ROSTER, ranks: [0; CHOICES.len()], forms: [0; COSTUME_ROWS.len()] }
    }

    /// Retains the first occurrence of each supported native group. Empty input is invalid.
    pub const fn from_fighters(fighters: &[TrioFighter]) -> Option<Self> {
        let mut roster = Self { header: 0, ..Self::all() };
        let mut rank = 0;
        let mut input = 0;
        while input < fighters.len() {
            let fighter = fighters[input];
            let group = super::roster_grid::group_kind(fighter.kind());
            let mut seen = false;
            let mut catalog = 0;
            while catalog < CHOICES.len() {
                if roster.ranks[catalog] != 0 && super::roster_grid::group_kind(CHOICES[catalog].0) == group {
                    seen = true;
                    break;
                }
                catalog += 1;
            }
            if !seen {
                let mut index = 0;
                while index < CHOICES.len() {
                    if CHOICES[index].0 == fighter.kind() {
                        rank += 1;
                        roster.ranks[index] = rank;
                        if let (Some(row), Some(form)) = (costume_row_index(fighter.kind()), fighter.form()) {
                            roster.forms[row] = form.code();
                        }
                        break;
                    }
                    index += 1;
                }
            }
            input += 1;
        }
        if rank == 0 { None } else { Some(roster) }
    }

    /// Rank-only view for the grid's reorder operations. The All bit remains in the first byte.
    pub fn rank_values(&self) -> [u8; RANK_VALUES] {
        let mut values = [0; RANK_VALUES];
        values[0] = self.header;
        values[1..].copy_from_slice(&self.ranks);
        values
    }

    /// Apply the grid's new rank order and retain forms on its surviving members, or all members in All.
    pub fn with_rank_values(mut self, values: &[u8]) -> Option<Self> {
        let (&header, ranks) = values.split_first()?;
        if ranks.len() != CHOICES.len() || !valid_ranks(header, ranks, true) {
            return None;
        }
        self.header = header;
        self.ranks.copy_from_slice(ranks);
        if header == 0 {
            for (row, form) in COSTUME_ROWS.iter().zip(&mut self.forms) {
                let retained = CHOICES.iter().zip(&self.ranks)
                    .any(|((kind, _), &rank)| *kind == row.kind && rank != 0);
                if !retained { *form = 0; }
            }
        }
        Some(self)
    }

    /// Canonical persisted values: the All flag, then ranks and form codes in matching catalog order.
    pub fn values(&self) -> Vec<u8> {
        self.entries().collect()
    }

    fn entries(&self) -> impl Iterator<Item = u8> + '_ {
        std::iter::once(self.header)
            .chain(self.ranks.iter().copied())
            .chain(CHOICES.iter().map(|(kind, _)| self.form_code(*kind)))
    }

    pub fn choice(&self, kind: u32) -> Option<TrioFighter> {
        let index = CHOICES.iter().position(|(candidate, _)| *candidate == kind)?;
        if !self.contains(index) {
            return None;
        }
        member(kind, self.form_code(kind))
    }

    fn form_code(&self, kind: u32) -> u8 {
        costume_row_index(kind).map_or(0, |row| self.forms[row])
    }

    /// Set a member's relative form without changing its rank. In All every catalog kind is a member.
    pub fn set_choice(&mut self, fighter: TrioFighter) -> bool {
        let kind = fighter.kind();
        let Some(row) = costume_row_index(kind) else { return false };
        let Some(index) = CHOICES.iter().position(|(candidate, _)| *candidate == kind) else { return false };
        let form = fighter.form().map_or(0, |form| form.code());
        if !self.contains(index) || self.forms[row] == form {
            return false;
        }
        self.forms[row] = form;
        true
    }

    fn contains(&self, index: usize) -> bool {
        self.header == ALL_ROSTER || self.ranks[index] != 0
    }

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
        if self.header == ALL_ROSTER {
            let kinds: [u32; CHOICES.len()] = std::array::from_fn(|index| CHOICES[index].0);
            css_order_each(&kinds, &self.rank_values(), original, |kind| {
                if let Some(fighter) = self.choice(kind) { out.push(fighter); }
            });
            return out;
        }
        let excluded = original.map(group_kind);
        for rank in 1..=CHOICES.len() as u8 {
            let Some(index) = self.ranks.iter().position(|&candidate| candidate == rank) else { break };
            let kind = CHOICES[index].0;
            if excluded != Some(group_kind(kind)) {
                if let Some(fighter) = member(kind, self.form_code(kind)) { out.push(fighter); }
            }
        }
        out
    }

    pub(crate) fn from_values(values: &[u8]) -> Option<Self> {
        let (&header, entries) = values.split_first()?;
        if values.len() == CYCLE_VALUES {
            let (rank_values, forms) = values.split_at(RANK_VALUES);
            let mut roster = Self::all().with_rank_values(rank_values)?;
            for (index, &form) in forms.iter().enumerate().filter(|(_, form)| **form != 0) {
                if !roster.set_choice(member(CHOICES[index].0, form)?) {
                    return None;
                }
            }
            return Some(roster);
        }
        if ![LEGACY_CHOICE_COUNT, PRE_IC_CHOICE_COUNT, PRE_MII_CHOICE_COUNT, MII_ALPHA_CHOICE_COUNT, MII_CLASSES_CHOICE_COUNT]
            .contains(&entries.len())
            || (header > ALL_ROSTER && entries.len() != CHOICES.len())
            || header >> 5 != 0 || header >> 1 & 3 == 3 || header >> 3 & 3 == 3
        {
            return None;
        }
        let mode = header & ALL_ROSTER;
        let admits_shared_starts = entries.len() >= PRE_MII_CHOICE_COUNT;
        if !valid_ranks(mode, entries, admits_shared_starts) {
            return None;
        }
        let mut roster = Self { header: mode, ..Self::all() };
        let retained = entries.len().min(CHOICES.len());
        roster.ranks[..retained].copy_from_slice(&entries[..retained]);
        if mode == 0 {
            // Old files could rank several starts for a native group. Keep its earliest rank.
            let mut order = entries.iter().take(retained).enumerate().filter(|(_, rank)| **rank != 0).collect::<Vec<_>>();
            order.sort_unstable_by_key(|&(_, rank)| *rank);
            let fighters = order.into_iter().filter_map(|(index, _)| TrioFighter::from_kind(CHOICES[index].0)).collect::<Vec<_>>();
            // On a catalog without the alpha Mii choices a valid Mii-only file gets the old fallback.
            roster = if fighters.is_empty() && matches!(entries.len(), MII_ALPHA_CHOICE_COUNT | MII_CLASSES_CHOICE_COUNT) {
                Self::from_fighters(&[TrioFighter::MARIO])?
            } else {
                Self::from_fighters(&fighters)?
            };
        }
        // Only the two kinds that existed when this header was written ever had legacy bits.
        for (kind, shift) in [(0x2b, 1), (0x56, 3)] {
            let form = header >> shift & 3;
            if form != 0 {
                roster.set_choice(member(kind, form)?);
            }
        }
        Some(roster)
    }
}

fn member(kind: u32, form: u8) -> Option<TrioFighter> {
    TrioFighter::from_encoded(kind | u32::from(form) << 8)
}

fn valid_ranks(header: u8, ranks: &[u8], admits_shared_starts: bool) -> bool {
    if header == ALL_ROSTER {
        let valid_start = |(index, &rank)| {
            rank == 0 || (admits_shared_starts && rank == 1 && CHOICES.get(index)
                .is_some_and(|(kind, _)| [0x5b, 0x25, 0x26].contains(kind)))
        };
        return ranks.iter().enumerate().all(valid_start)
            && ranks.iter().zip(CHOICES)
                .filter(|(rank, (kind, _))| **rank != 0 && [0x25, 0x26].contains(kind))
                .count() <= 1;
    }
    if header != 0 {
        return false;
    }
    let mut seen = [false; MII_CLASSES_CHOICE_COUNT + 1];
    let mut count = 0;
    for rank in ranks.iter().copied().filter(|&rank| rank != 0) {
        let Some(present) = seen.get_mut(usize::from(rank)) else { return false };
        if std::mem::replace(present, true) {
            return false;
        }
        count += 1;
    }
    count > 0 && seen[1..=count].iter().all(|&present| present)
}

impl Serialize for OrderedFighterRoster {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.entries())
    }
}

impl<'de> Deserialize<'de> for OrderedFighterRoster {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let values = Vec::<u8>::deserialize(deserializer)?;
        Self::from_values(&values).ok_or_else(|| serde::de::Error::custom("invalid ordered character roster"))
    }
}

#[cfg(test)]
pub const DEFAULT_PLAYER_ROSTER: OrderedFighterRoster =
    match OrderedFighterRoster::from_fighters(&[
        TrioFighter::GAMEWATCH,
        TrioFighter::PALUTENA,
        TrioFighter::PIKACHU,
    ]) {
        Some(roster) => roster,
        None => unreachable!(),
    };

#[cfg(test)]
pub const DEFAULT_CPU_ROSTER: OrderedFighterRoster = match OrderedFighterRoster::from_fighters(&[
    TrioFighter::PIKACHU,
    TrioFighter::KIRBY,
    TrioFighter::BOWSER,
    TrioFighter::BAYONETTA,
]) {
    Some(roster) => roster,
    None => unreachable!(),
};

/// Kirby hats start on Mario, separate from either fighter-cycle default.
pub const DEFAULT_KIRBY_HATS: OrderedFighterRoster =
    match OrderedFighterRoster::from_fighters(&[TrioFighter::MARIO]) {
        Some(roster) => roster,
        None => unreachable!(),
    };

#[cfg(test)]
mod tests {
    lib_unit_tests! {
    use super::*;


    fn invalid_empty_duplicate_gapped_or_mixed_ranks_are_rejected() {
        let mut values = vec![0u8; CHOICES.len() + 1];
        for sample in [
            values.clone(),
            {
                values[1] = 1;
                values[2] = 1;
                values.clone()
            },
            {
                values[2] = 3;
                values.clone()
            },
            {
                values[0] = 1;
                values.clone()
            },
        ] {
            assert!(serde_json::from_str::<OrderedFighterRoster>(
                &serde_json::to_string(&sample).unwrap()
            )
            .is_err());
        }
    }

    fn ordered_cycle_round_trips_member_forms_and_order() {
        let alph = TrioFighter::from_encoded(0x22b).unwrap();
        let byleth = TrioFighter::from_encoded(0x156).unwrap();
        let expected = [byleth, TrioFighter::MARIO, alph];
        let roster = OrderedFighterRoster::from_fighters(&expected).unwrap();
        let values = serde_json::to_value(roster).unwrap();
        let values = values.as_array().unwrap();
        assert_eq!(values.len(), 1 + 2 * CHOICES.len());
        let position = |kind| CHOICES.iter().position(|(candidate, _)| *candidate == kind).unwrap();
        let alph_index = position(0x2b);
        let byleth_index = position(0x56);
        assert_eq!(values[0], 0);
        assert_eq!(values[1 + byleth_index], 1);
        assert_eq!(values[1 + position(0)], 2);
        assert_eq!(values[1 + alph_index], 3);
        assert_eq!(values[1 + CHOICES.len() + byleth_index], 1);
        assert_eq!(values[1 + CHOICES.len() + alph_index], 2);
        let reopened = serde_json::from_value::<OrderedFighterRoster>(serde_json::json!(values)).unwrap();
        assert_eq!(reopened.fighters(), expected);
        assert_eq!(reopened.fighters_excluding(Some(0x56)), [TrioFighter::MARIO, alph]);
    }

    fn legacy_cycle_headers_decode_and_write_member_forms() {
        let alph = TrioFighter::from_encoded(0x22b).unwrap();
        let byleth = TrioFighter::from_encoded(0x256).unwrap();
        let index = |kind| CHOICES.iter().position(|(candidate, _)| *candidate == kind).unwrap();
        for header in [4, 5, 21] {
            let mut legacy = vec![0u8; CHOICES.len() + 1];
            legacy[0] = header;
            if header == 4 {
                legacy[1 + index(0x2b)] = 1;
            }
            let roster = serde_json::from_value::<OrderedFighterRoster>(serde_json::json!(legacy)).unwrap();
            assert_eq!(roster.choice(0x2b), Some(alph));
            if header == 4 {
                assert_eq!(roster.fighters(), [alph]);
            } else if header == 21 {
                assert_eq!(roster.choice(0x56), Some(byleth));
            }
            let canonical = serde_json::to_value(roster).unwrap();
            assert_eq!(canonical[0], header & 1);
            assert_eq!(canonical[1 + CHOICES.len() + index(0x2b)], 2);
            assert_eq!(serde_json::from_value::<OrderedFighterRoster>(canonical).unwrap(), roster);
        }
    }

    fn canonical_cycle_with_pyra_and_mythra_is_rejected() {
        let values = rank_same_group(0x5a, 0x5b);
        assert!(serde_json::from_value::<OrderedFighterRoster>(serde_json::json!(values)).is_err());
    }

    fn canonical_cycle_with_two_trainer_starts_is_rejected() {
        let values = rank_same_group(0x26, 0x25);
        assert!(serde_json::from_value::<OrderedFighterRoster>(serde_json::json!(values)).is_err());
    }

    fn legacy_cycle_same_group_retains_the_earliest_start() {
        for (first, second) in [(0x5a, 0x5b), (0x26, 0x25)] {
            let mut values = rank_same_group(first, second);
            values.truncate(RANK_VALUES);
            let roster = serde_json::from_value::<OrderedFighterRoster>(serde_json::json!(values)).unwrap();
            assert_eq!(roster.fighters(), [TrioFighter::from_kind(first).unwrap()]);
            assert_eq!(serde_json::from_value::<OrderedFighterRoster>(serde_json::to_value(roster).unwrap()).unwrap(), roster);
        }
    }

    fn rank_same_group(first: u32, second: u32) -> Vec<u8> {
        let index = |kind| 1 + CHOICES.iter().position(|(candidate, _)| *candidate == kind).unwrap();
        let mut values = vec![0; CYCLE_VALUES];
        values[index(first)] = 1;
        values[index(second)] = 2;
        values
    }

    /// rc.9: this module's cases in one table. Each case runs on its own thread, as the test harness ran it.
    #[test]
    fn case_table() {
        crate::test_table::run(&[
            ("invalid_empty_duplicate_gapped_or_mixed_ranks_are_rejected", invalid_empty_duplicate_gapped_or_mixed_ranks_are_rejected as fn()),
            ("ordered_cycle_round_trips_member_forms_and_order", ordered_cycle_round_trips_member_forms_and_order as fn()),
            ("legacy_cycle_headers_decode_and_write_member_forms", legacy_cycle_headers_decode_and_write_member_forms as fn()),
            ("canonical_cycle_with_pyra_and_mythra_is_rejected", canonical_cycle_with_pyra_and_mythra_is_rejected as fn()),
            ("canonical_cycle_with_two_trainer_starts_is_rejected", canonical_cycle_with_two_trainer_starts_is_rejected as fn()),
            ("legacy_cycle_same_group_retains_the_earliest_start", legacy_cycle_same_group_retains_the_earliest_start as fn()),
        ]);
    }
    }
}
