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
pub struct CostumeForm(std::num::NonZeroU8);

impl CostumeForm {
    pub const FIRST: Self = Self(std::num::NonZeroU8::MIN);
    pub const fn decode(code: u8) -> Option<Self> {
        match std::num::NonZeroU8::new(code) {
            Some(code) => Some(Self(code)),
            None => None,
        }
    }
    pub const fn code(self) -> u8 { self.0.get() }
    pub const fn index(self) -> usize { (self.code() - 1) as usize }

    fn at(index: usize) -> Self {
        // Each nonempty group contains at least one of the eight native costumes.
        Self(std::num::NonZeroU8::new((index + 1) as u8).unwrap())
    }
}

use crate::model::fighter_choices::costume_row;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrioFighter {
    kind: u8,
    form: Option<CostumeForm>,
}

impl TrioFighter {
    const fn plain(kind: u8) -> Self { Self { kind, form: None } }
    pub const MARIO: Self = Self::plain(0);
    pub const KIRBY: Self = Self::plain(0x06);
    #[cfg(test)]
    pub const PIKACHU: Self = Self::plain(0x08);
    #[cfg(test)]
    pub const BOWSER: Self = Self::plain(0x0f);
    #[cfg(test)]
    pub const GAMEWATCH: Self = Self::plain(0x1c);
    #[cfg(test)]
    pub const PALUTENA: Self = Self::plain(0x36);
    #[cfg(test)]
    pub const BAYONETTA: Self = Self::plain(0x40);

    pub const fn kind(self) -> u32 { self.kind as u32 }

    /// A complete choice for the existing atomic handoff, independent of catalog order.
    pub const fn encoded(self) -> u32 {
        let code = match self.form { Some(form) => form.code(), None => 0 };
        self.kind() | ((code as u32) << 8)
    }

    pub fn from_encoded(value: u32) -> Option<Self> {
        let fighter = Self::from_kind(value & 0xff)?;
        match CostumeForm::decode(u8::try_from(value >> 8).ok()?) {
            None => Some(fighter),
            Some(form) => fighter.with_form(form),
        }
    }

    pub fn supports_form(kind: u32) -> bool { costume_row(kind).is_some() }

    pub const fn form(self) -> Option<CostumeForm> { self.form }

    pub fn with_form(self, form: CostumeForm) -> Option<Self> {
        costume_row(self.kind())?.groups.get(form.index())?;
        Some(Self { form: Some(form), ..self })
    }

    pub fn next_form(self) -> Option<Self> {
        let row = costume_row(self.kind())?;
        let next = row.next(self.form.unwrap_or(CostumeForm::FIRST).index());
        Some(Self { form: Some(CostumeForm::at(next)), ..self })
    }

    pub fn at_costume(kind: u32, costume: u8) -> Option<Self> {
        let mut fighter = Self::from_kind(kind)?;
        if let Some(row) = costume_row(kind) {
            fighter.form = Some(CostumeForm::at(row.group(costume)?.0));
        }
        Some(fighter)
    }

    pub fn preview_costume(self) -> Option<u8> {
        costume_row(self.kind())?.groups[self.form?.index()].0.first().copied()
    }

    pub fn requested_costume(self, inherited: u8) -> Option<u8> {
        costume_row(self.kind())?.palette(self.form?.index(), inherited)
    }

    pub(crate) fn pick_value(self) -> u8 {
        self.form.map_or(1, |form| form.code() + 1)
    }

    pub(crate) fn from_pick_value(kind: u32, value: u8) -> Option<Self> {
        let fighter = Self::from_kind(kind)?;
        match CostumeForm::decode(value.checked_sub(1)?) {
            None => Some(fighter),
            Some(form) => fighter.with_form(form),
        }
    }

    pub fn name(self) -> &'static str {
        let stock = CHOICES.iter().find(|(kind, _)| *kind == self.kind())
            .map_or("Unavailable", |(_, name)| *name);
        match (self.form, costume_row(self.kind())) {
            (Some(form), Some(row)) => row.label(form.index(), stock),
            _ => stock,
        }
    }
    pub fn supported_kind(kind: u32) -> bool {
        CHOICES.iter().any(|(candidate, _)| *candidate == kind)
    }
    pub fn available() -> Vec<Self> {
        CHOICES.iter().map(|(kind, _)| Self::plain(*kind as u8)).collect()
    }
    pub fn from_kind(kind: u32) -> Option<Self> {
        Self::supported_kind(kind).then_some(Self::plain(kind as u8))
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
    lib_unit_tests! {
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
        let native = CostumeRow { kind: 0x2b, groups: &[CostumeGroup(&[4], Some("Fallback"))] };
        assert_eq!(native.label(0, "Olimar"), "Alph");
    }

    #[test]
    fn all_declared_forms_round_trip_through_picks_and_keep_their_palette_position() {
        use super::TrioFighter;
        for row in crate::model::fighter_choices::COSTUME_ROWS {
            let base = TrioFighter::from_kind(row.kind).unwrap();
            let mut seen = [false; 8];
            for (index, group) in row.groups.iter().enumerate() {
                assert!(!group.0.is_empty());
                for &costume in group.0 {
                    assert!(!std::mem::replace(&mut seen[usize::from(costume)], true));
                    let pick = TrioFighter::at_costume(row.kind, costume).unwrap();
                    assert_eq!(pick.form().unwrap().index(), index);
                    let chosen = if row.kind == 0x08 { group.0[0] } else { costume };
                    assert_eq!(pick.requested_costume(costume), Some(chosen));
                    assert_eq!(pick.preview_costume(), group.0.first().copied());
                    assert_eq!(TrioFighter::from_encoded(pick.encoded()), Some(pick));
                    assert_eq!(TrioFighter::from_pick_value(row.kind, pick.pick_value()), Some(pick));
                    assert_eq!(pick.next_form().unwrap().form().unwrap().index(), row.next(index));
                }
            }
            assert!(!row.groups.is_empty());
            assert!(base.form().is_none());
        }
    }
    }
}
