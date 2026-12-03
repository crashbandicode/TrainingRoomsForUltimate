//! Practice roster choices, including individual starting forms.
//! Order is serialized as one-hot menu choices: keep it stable.
use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub(crate) const LEGACY_CHOICE_COUNT: usize = 80;
pub(crate) const PRE_IC_CHOICE_COUNT: usize = 85;
pub(crate) const PRE_MII_CHOICE_COUNT: usize = 86;
pub(crate) const MII_ALPHA_CHOICE_COUNT: usize = 87; // Existing Sword-only envelope.
pub(crate) const MII_CLASSES_CHOICE_COUNT: usize = 89;

pub(crate) use crate::model::fighter_choices::CHOICES;

/// Explicit costume group on a shared tile. A kind-only value retains native inheritance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum CostumeForm {
    First = 1,
    Second = 2,
}

impl CostumeForm {
    pub(crate) const fn decode(value: u8) -> Option<Self> {
        match value {
            1 => Some(Self::First),
            2 => Some(Self::Second),
            _ => None,
        }
    }
}

use crate::model::fighter_choices::{pair_index, COSTUME_PAIRS};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrioFighter(u32);

impl TrioFighter {
    pub const MARIO: Self = Self(0);
    pub const KIRBY: Self = Self(0x06);
    #[cfg(test)]
    pub const PIKACHU: Self = Self(0x08);
    #[cfg(test)]
    pub const BOWSER: Self = Self(0x0f);
    #[cfg(test)]
    pub const GAMEWATCH: Self = Self(0x1c);
    #[cfg(test)]
    pub const PALUTENA: Self = Self(0x36);
    #[cfg(test)]
    pub const BAYONETTA: Self = Self(0x40);

    pub const fn kind(self) -> u32 {
        self.0 & 0xff
    }

    pub const fn encoded(self) -> u32 {
        self.0
    }

    pub fn from_encoded(value: u32) -> Option<Self> {
        let kind = value & 0xff;
        match value >> 8 {
            0 => Self::from_kind(kind),
            1 | 2 if Self::supports_form(kind) => Some(Self(value)),
            _ => None,
        }
    }

    pub const fn supports_form(kind: u32) -> bool {
        pair_index(kind).is_some()
    }

    pub const fn form(self) -> Option<CostumeForm> {
        CostumeForm::decode(((self.0 >> 8) & 3) as u8)
    }

    pub const fn with_form(self, form: CostumeForm) -> Option<Self> {
        if Self::supports_form(self.kind()) {
            Some(Self(self.kind() | ((form as u32) << 8)))
        } else {
            None
        }
    }

    pub fn at_costume(kind: u32, costume: u8) -> Option<Self> {
        let fighter = Self::from_kind(kind)?;
        let Some(i) = pair_index(kind) else { return Some(fighter) };
        if costume >= 8 {
            return None;
        }
        fighter.with_form(if costume & COSTUME_PAIRS[i].1 == 0 { CostumeForm::First } else { CostumeForm::Second })
    }

    pub fn requested_costume(self, inherited: u8) -> Option<u8> {
        let (_, stride, _) = COSTUME_PAIRS[pair_index(self.kind())?];
        let form = self.form()?;
        (inherited < 8).then_some((inherited & !stride) | if form == CostumeForm::Second { stride } else { 0 })
    }

    pub(crate) fn pick_value(self) -> u8 {
        self.form().map_or(1, |form| form as u8 + 1)
    }

    pub(crate) fn from_pick_value(kind: u32, value: u8) -> Option<Self> {
        let fighter = Self::from_kind(kind)?;
        if value == 1 {
            return Some(fighter);
        }
        fighter.with_form(CostumeForm::decode(value.checked_sub(1)?)?)
    }

    pub fn name(self) -> &'static str {
        if let (Some(form), Some(i)) = (self.form(), pair_index(self.kind())) {
            return COSTUME_PAIRS[i].2[form as usize - 1];
        }
        CHOICES
            .iter()
            .find(|(kind, _)| *kind == self.kind())
            .map(|(_, name)| *name)
            .unwrap_or("Unavailable")
    }
    pub fn supported_kind(kind: u32) -> bool {
        CHOICES.iter().any(|(candidate, _)| *candidate == kind)
    }
    pub fn available() -> Vec<Self> {
        CHOICES.iter().map(|(kind, _)| Self(*kind)).collect()
    }
    pub fn from_kind(kind: u32) -> Option<Self> {
        Self::supported_kind(kind).then_some(Self(kind))
    }
}

/// The runtime look of a fighter choice. Menu values only keep the relative form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FighterLook {
    pub fighter: TrioFighter,
    costume: Option<u8>,
}

impl FighterLook {
    pub const fn relative(fighter: TrioFighter) -> Self {
        Self { fighter, costume: None }
    }

    pub fn exact(kind: u32, costume: u8) -> Option<Self> {
        let fighter = TrioFighter::at_costume(kind, costume)?;
        fighter.form()?;
        Some(Self { fighter, costume: Some(costume) })
    }

    pub const fn costume(self) -> Option<u8> {
        self.costume
    }

    pub const fn kind(self) -> u32 {
        self.fighter.kind()
    }

    pub fn requested_costume(self, inherited: u8) -> Option<u8> {
        self.costume.or_else(|| self.fighter.requested_costume(inherited))
    }

    pub(crate) fn matches_practice_cpu(self, live: Self) -> bool {
        self.kind() == live.kind() && if self.costume.is_some() {
            self == live
        } else {
            self.fighter.form().is_none_or(|form| live.fighter.form() == Some(form))
        }
    }
}

impl Serialize for TrioFighter {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        CHOICES
            .iter()
            .map(|(kind, _)| if *kind == self.kind() { self.pick_value() } else { 0 })
            .collect::<Vec<_>>()
            .serialize(serializer)
    }
}
impl<'de> Deserialize<'de> for TrioFighter {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let values = Vec::<u8>::deserialize(deserializer)?;
        if ![
            LEGACY_CHOICE_COUNT,
            PRE_IC_CHOICE_COUNT,
            PRE_MII_CHOICE_COUNT,
            MII_ALPHA_CHOICE_COUNT,
            MII_CLASSES_CHOICE_COUNT,
        ]
        .contains(&values.len())
            || values.iter().filter(|v| **v != 0).count() != 1
        {
            return Err(serde::de::Error::custom(
                "select exactly one supported trio fighter",
            ));
        }
        let selected = values.iter().position(|v| *v != 0).unwrap();
        let Some(&(kind, _)) = CHOICES.get(selected) else {
            // Existing alpha choices can be missing from a legacy catalog.
            return (values[selected] == 1).then_some(Self::MARIO)
                .ok_or_else(|| serde::de::Error::custom("invalid fighter costume form"));
        };
        if values.len() != CHOICES.len() && values[selected] != 1 {
            return Err(serde::de::Error::custom("invalid legacy fighter choice"));
        }
        Self::from_pick_value(kind, values[selected])
            .ok_or_else(|| serde::de::Error::custom("invalid fighter costume form"))
    }
}


#[cfg(test)]
mod costume_group_tests {
    use crate::model::fighter_choices::{CostumeGroup, CostumeRow};
    #[test]
    fn three_unequal_named_groups_wrap_and_pair_by_position() {
        let row = CostumeRow { kind: 0xffff, groups: &[
            CostumeGroup(&[6, 0, 3], None),
            CostumeGroup(&[5, 1], Some("Middle")),
            CostumeGroup(&[2, 7, 4], None),
        ] };
        assert_eq!((row.next(0), row.next(1), row.next(2)), (1, 2, 0));
        for (from, target, expected) in [(6, 1, 5), (0, 1, 1), (3, 1, 1),
                                         (1, 2, 7), (4, 0, 3), (5, 0, 6)] {
            assert_eq!(row.palette(target, from), Some(expected));
        }
        assert_eq!(row.group(4), Some((2, 2)));
        assert_eq!(row.palette(3, 6), None);
        assert_eq!(row.palette(0, 8), None);
        assert_eq!(row.label(1, "Native"), "Middle");
        assert_eq!(row.label(2, "Native"), "Native");
    }
}
