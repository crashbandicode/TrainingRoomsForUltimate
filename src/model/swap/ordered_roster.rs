use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::model::fighter_choices::{pair_index, COSTUME_PAIRS};
use crate::model::trio::{
    CostumeForm, TrioFighter, CHOICES, LEGACY_CHOICE_COUNT, MII_ALPHA_CHOICE_COUNT, MII_CLASSES_CHOICE_COUNT,
    PRE_IC_CHOICE_COUNT, PRE_MII_CHOICE_COUNT,
};

pub(crate) fn costume_kinds() -> impl Iterator<Item = u32> {
    COSTUME_PAIRS.iter().map(|pair| pair.0)
}

/// Bit 0 is All. Each costume pair owns two more bits in the cycle header.
pub(crate) const ALL_ROSTER: u8 = 1;

pub(crate) const fn set_cycle_form(header: u8, fighter: TrioFighter) -> u8 {
    match pair_index(fighter.kind()) {
        Some(i) => {
            let shift = 1 + 2 * i;
            (header & !(3 << shift)) | (((fighter.encoded() >> 8) & 3) as u8) << shift
        }
        None => header,
    }
}

pub(crate) const fn cycle_form(kind: u32, header: u8) -> Option<CostumeForm> {
    match pair_index(kind) {
        Some(i) => CostumeForm::decode((header >> (1 + 2 * i)) & 3),
        None => None,
    }
}

pub(crate) fn valid_cycle_header(header: u8) -> bool {
    header >> (1 + 2 * COSTUME_PAIRS.len()) == 0
        && (0..COSTUME_PAIRS.len()).all(|i| (header >> (1 + 2 * i)) & 3 != 3)
}

/// Allocation-free roster and hat lists (R5, F10): the catalog bounds their length.
pub type FighterList = crate::engine::compat::fixed::FixedList<TrioFighter, { CHOICES.len() }>;
pub type KindList = crate::engine::compat::fixed::FixedList<u32, { CHOICES.len() }>;

/// Catalog positions stay fixed; nonzero ranks represent the user's cycle order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OrderedFighterRoster {
    header: u8,
    ranks: [u8; CHOICES.len()],
}

impl OrderedFighterRoster {
    pub const fn all() -> Self {
        Self {
            header: ALL_ROSTER,
            ranks: [0; CHOICES.len()],
        }
    }

    /// Retains the first occurrence of each supported fighter. Empty input is invalid.
    pub const fn from_fighters(fighters: &[TrioFighter]) -> Option<Self> {
        let mut roster = Self {
            header: 0,
            ranks: [0; CHOICES.len()],
        };
        let mut rank = 0;
        let mut input = 0;
        while input < fighters.len() {
            let mut catalog = 0;
            while catalog < CHOICES.len() {
                let mut seen_group = false;
                let mut earlier = 0;
                while earlier < CHOICES.len() {
                    if roster.ranks[earlier] != 0
                        && crate::engine::swap::roster_grid::group_kind(CHOICES[earlier].0)
                            == crate::engine::swap::roster_grid::group_kind(fighters[input].kind())
                    {
                        seen_group = true;
                    }
                    earlier += 1;
                }
                if fighters[input].kind() == CHOICES[catalog].0 && !seen_group {
                    rank += 1;
                    roster.ranks[catalog] = rank;
                    roster.header = set_cycle_form(roster.header, fighters[input]);
                }
                catalog += 1;
            }
            input += 1;
        }
        if rank == 0 {
            None
        } else {
            Some(roster)
        }
    }

    pub fn choice(self, kind: u32) -> Option<TrioFighter> {
        if self.header & ALL_ROSTER == 0
            && !CHOICES.iter().zip(self.ranks).any(|((k, _), rank)| *k == kind && rank != 0)
        {
            return None;
        }
        self.with_cycle_form(TrioFighter::from_kind(kind)?)
    }

    fn with_cycle_form(self, fighter: TrioFighter) -> Option<TrioFighter> {
        cycle_form(fighter.kind(), self.header).map_or(Some(fighter), |form| fighter.with_form(form))
    }

    pub fn fighters(self) -> Vec<TrioFighter> {
        self.fighters_excluding(None)
    }

    /// `hat_kinds` without heap (the preload planner's per-tick form).
    pub fn hat_kinds_fixed(self) -> KindList {
        let mut out = KindList::new(0);
        for fighter in self.fighters_excluding_fixed(None).iter() {
            if fighter.kind() != TrioFighter::KIRBY.kind() {
                out.push(fighter.kind());
            }
        }
        out
    }

    pub fn fighters_excluding(self, original: Option<u32>) -> Vec<TrioFighter> {
        self.fighters_excluding_fixed(original).to_vec()
    }

    /// `fighters_excluding` without heap (the preload planner's per-tick form): All in CSS order, otherwise the ranked
    /// fighters in rank order, the original's native group left out.
    pub fn fighters_excluding_fixed(self, original: Option<u32>) -> FighterList {
        let mut out = FighterList::new(TrioFighter::MARIO);
        if self.header & ALL_ROSTER != 0 {
            let mut kinds = [0u32; CHOICES.len()];
            for (slot, (kind, _)) in kinds.iter_mut().zip(CHOICES) {
                *slot = *kind;
            }
            let mut values = [0u8; CHOICES.len() + 1];
            values[0] = self.header;
            values[1..].copy_from_slice(&self.ranks);
            crate::engine::swap::roster_grid::css_order_each(&kinds, &values, original, |kind| {
                if let Some(fighter) = self.choice(kind) {
                    out.push(fighter);
                }
            });
            return out;
        }
        let excluded = original.map(crate::engine::swap::roster_grid::group_kind);
        for rank in 1..=CHOICES.len() {
            let Some(index) = self.ranks.iter().position(|r| usize::from(*r) == rank) else { break };
            let Some(fighter) = TrioFighter::from_kind(CHOICES[index].0).and_then(|fighter| self.with_cycle_form(fighter)) else { continue };
            if excluded != Some(crate::engine::swap::roster_grid::group_kind(fighter.kind())) {
                out.push(fighter);
            }
        }
        out
    }


}

impl Serialize for OrderedFighterRoster {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        std::iter::once(self.header)
            .chain(self.ranks.iter().copied())
            .collect::<Vec<_>>()
            .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for OrderedFighterRoster {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let values = Vec::<u8>::deserialize(deserializer)?;
        if ![
            LEGACY_CHOICE_COUNT + 1,
            PRE_IC_CHOICE_COUNT + 1,
            PRE_MII_CHOICE_COUNT + 1,
            MII_ALPHA_CHOICE_COUNT + 1,
            MII_CLASSES_CHOICE_COUNT + 1,
        ]
        .contains(&values.len())
            || !valid_cycle_header(values[0])
            || (values[0] > ALL_ROSTER && values.len() != CHOICES.len() + 1)
        {
            return Err(serde::de::Error::custom("invalid ordered character roster"));
        }
        let mut ranks = [0; CHOICES.len()];
        let supported = (values.len() - 1).min(CHOICES.len());
        ranks[..supported].copy_from_slice(&values[1..=supported]);
        let header = values[0];
        let all = header & ALL_ROSTER != 0;
        // Validate the complete persisted order before dropping the known
        // unsupported alpha choices. A bad tail must not hide a gap or duplicate.
        let mut sorted: Vec<_> = values[1..]
            .iter()
            .copied()
            .filter(|rank| *rank != 0)
            .collect();
        sorted.sort_unstable();
        let valid = if all {
            // New-format All may store one non-default start per group. Legacy
            // mixed All/ranks remains invalid, rather than silently discarding it.
            sorted.is_empty()
                || ([PRE_MII_CHOICE_COUNT + 1, MII_ALPHA_CHOICE_COUNT + 1, MII_CLASSES_CHOICE_COUNT + 1].contains(&values.len())
                    && values[1..].iter().enumerate().all(|(i, rank)| {
                        *rank == 0
                            || (*rank == 1
                                && CHOICES
                                    .get(i)
                                    .is_some_and(|(kind, _)| [0x5b, 0x25, 0x26].contains(kind)))
                    })
                    && ranks
                        .iter()
                        .zip(CHOICES)
                        .filter(|(rank, (kind, _))| **rank != 0 && [0x25, 0x26].contains(kind))
                        .count()
                        <= 1)
        } else {
            !sorted.is_empty() && sorted.iter().copied().eq(1..=sorted.len() as u8)
        };
        if !valid {
            return Err(serde::de::Error::custom(
                "choose All or a nonempty contiguous character order",
            ));
        }
        if all {
            return Ok(Self { header, ranks });
        }
        // Validate the legacy rank sequence before migrating duplicate groups.
        let mut entries: Vec<_> = CHOICES
            .iter()
            .zip(ranks)
            .filter(|(_, rank)| *rank != 0)
            .collect();
        entries.sort_unstable_by_key(|(_, rank)| *rank);
        let fighters: Vec<_> = entries
            .into_iter()
            .filter_map(|((kind, _), _)| TrioFighter::from_kind(*kind))
            .collect();
        // A valid Mii-only alpha roster has no supported choices on base.
        // Preserve a deterministic single choice rather than enabling All.
        if fighters.is_empty() && [MII_ALPHA_CHOICE_COUNT + 1, MII_CLASSES_CHOICE_COUNT + 1].contains(&values.len()) {
            return Ok(Self::from_fighters(&[TrioFighter::MARIO]).unwrap());
        }
        let mut roster = Self::from_fighters(&fighters)
            .ok_or_else(|| serde::de::Error::custom("empty character order"))?;
        roster.header = header;
        Ok(roster)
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

    /// rc.9: this module's cases in one table. Each case runs on its own thread, as the test harness ran it.
    #[test]
    fn case_table() {
        crate::test_table::run(&[
            ("invalid_empty_duplicate_gapped_or_mixed_ranks_are_rejected", invalid_empty_duplicate_gapped_or_mixed_ranks_are_rejected as fn()),
            ("ordered_cycle_round_trips_member_forms_and_order", ordered_cycle_round_trips_member_forms_and_order as fn()),
            ("legacy_cycle_headers_decode_and_write_member_forms", legacy_cycle_headers_decode_and_write_member_forms as fn()),
        ]);
    }
    }
}
