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
    const fn decode(value: u8) -> Option<Self> {
        match value {
            1 => Some(Self::First),
            2 => Some(Self::Second),
            _ => None,
        }
    }
}

const COSTUME_PAIRS: [(u32, u8, [&str; 2]); 2] = [
    (0x2b, 4, ["Olimar", "Alph"]),
    (0x56, 1, ["Byleth", "Byleth"]),
];

const fn pair_index(kind: u32) -> Option<usize> {
    let mut i = 0;
    while i < COSTUME_PAIRS.len() {
        if COSTUME_PAIRS[i].0 == kind {
            return Some(i);
        }
        i += 1;
    }
    None
}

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
            code if code & 0x20 != 0 => {
                let pick = Self::saved_costume(kind, ((code >> 2) & 7) as u8)?;
                (pick.encoded() == value).then_some(pick)
            }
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

    /// An exact saved or temporary body's palette, transported only on an internal direct request.
    pub fn saved_costume(kind: u32, costume: u8) -> Option<Self> {
        let form = Self::at_costume(kind, costume)?;
        form.form()?;
        Some(Self(form.0 | 0x2000 | (u32::from(costume) << 10)))
    }

    pub fn is_saved_costume(self) -> bool { self.0 & 0x2000 != 0 }

    pub fn requested_costume(self, inherited: u8) -> Option<u8> {
        if self.is_saved_costume() { return Some(((self.0 >> 10) & 7) as u8); }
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

