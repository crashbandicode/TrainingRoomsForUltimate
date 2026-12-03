//! Stable serialized fighter catalog, shared by roster and practice games.
//! Moved verbatim from trio.rs; keep every existing index and native kind.

pub(crate) const CHOICES: &[(u32, &str)] = &[
    (0x00, "Mario"),
    (0x01, "Donkey Kong"),
    (0x02, "Link"),
    (0x03, "Samus"),
    (0x04, "Dark Samus"),
    (0x05, "Yoshi"),
    (0x06, "Kirby"),
    (0x07, "Fox"),
    (0x08, "Pikachu"),
    (0x09, "Luigi"),
    (0x0a, "Ness"),
    (0x0b, "Captain Falcon"),
    (0x0c, "Jigglypuff"),
    (0x0d, "Peach"),
    (0x0e, "Daisy"),
    (0x0f, "Bowser"),
    (0x10, "Sheik"),
    (0x11, "Zelda"),
    (0x12, "Dr. Mario"),
    (0x13, "Pichu"),
    (0x14, "Falco"),
    (0x15, "Marth"),
    (0x16, "Lucina"),
    (0x17, "Young Link"),
    (0x18, "Ganondorf"),
    (0x19, "Mewtwo"),
    (0x1a, "Roy"),
    (0x1b, "Chrom"),
    (0x1c, "Mr. Game & Watch"),
    (0x1d, "Meta Knight"),
    (0x1e, "Pit"),
    (0x1f, "Dark Pit"),
    (0x20, "Zero Suit Samus"),
    (0x21, "Wario"),
    (0x22, "Snake"),
    (0x23, "Ike"),
    (0x27, "Diddy Kong"),
    (0x28, "Lucas"),
    (0x29, "Sonic"),
    (0x2a, "King Dedede"),
    (0x2b, "Olimar"),
    (0x2c, "Lucario"),
    (0x2d, "R.O.B."),
    (0x2e, "Toon Link"),
    (0x2f, "Wolf"),
    (0x30, "Villager"),
    (0x31, "Mega Man"),
    (0x32, "Wii Fit Trainer"),
    (0x33, "Rosalina & Luma"),
    (0x34, "Little Mac"),
    (0x35, "Greninja"),
    (0x36, "Palutena"),
    (0x37, "PAC-MAN"),
    (0x38, "Robin"),
    (0x39, "Shulk"),
    (0x3a, "Bowser Jr."),
    (0x3b, "Duck Hunt"),
    (0x3c, "Ryu"),
    (0x3d, "Ken"),
    (0x3e, "Cloud"),
    (0x3f, "Corrin"),
    (0x40, "Bayonetta"),
    (0x41, "Inkling"),
    (0x42, "Ridley"),
    (0x43, "Simon"),
    (0x44, "Richter"),
    (0x45, "King K. Rool"),
    (0x46, "Isabelle"),
    (0x47, "Incineroar"),
    (0x51, "Piranha Plant"),
    (0x52, "Joker"),
    (0x53, "Hero"),
    (0x54, "Banjo & Kazooie"),
    (0x55, "Terry"),
    (0x56, "Byleth"),
    (0x57, "Min Min"),
    (0x58, "Steve"),
    (0x59, "Sephiroth"),
    (0x5c, "Kazuya"),
    (0x5d, "Sora"),
    // Append forms: old saved catalog positions must not move.
    (0x5a, "Pyra"),
    (0x5b, "Mythra"),
    (0x24, "Squirtle"),
    (0x25, "Ivysaur"),
    (0x26, "Charizard"),
    // Native entry descriptor, not the individual Popo/Nana actor kinds.
    (0x4b, "Ice Climbers"),
    (0x49, "Mii Swordfighter"),
    // Append only: retain the existing Sword index in persisted arrays.
    (0x48, "Mii Brawler"),
    (0x4a, "Mii Gunner"),
];

/// Stable identity of a native CSS group. IC's 0x4b descriptor stays distinct
/// from the Popo/Nana actor kinds; the runtime owns that boundary.
pub const fn group_kind(kind: u32) -> u32 {
    match kind {
        0x24..=0x26 => 0x24,
        0x5a | 0x5b => 0x5a,
        _ => kind,
    }
}

/// Costumes in palette order. The label is optional for forms with a stock name.
pub(crate) struct CostumeGroup(pub &'static [u8], pub Option<&'static str>);
pub(crate) struct CostumeRow {
    pub kind: u32,
    first: bool,
    pub groups: &'static [CostumeGroup],
}

const ALTERNATING: &[CostumeGroup] = &[CostumeGroup(&[0, 2, 4, 6], None), CostumeGroup(&[1, 3, 5, 7], None)];

pub(crate) const COSTUME_ROWS: &[CostumeRow] = &[
    CostumeRow::by_position(0x2b, &[CostumeGroup(&[0, 1, 2, 3], None), CostumeGroup(&[4, 5, 6, 7], None)]),
    CostumeRow::by_position(0x56, ALTERNATING), // Byleth
    CostumeRow::by_position(0x38, ALTERNATING), // Robin
    CostumeRow::by_position(0x3f, ALTERNATING), // Corrin
    CostumeRow::by_position(0x32, ALTERNATING), // Wii Fit Trainer
    CostumeRow::by_position(0x41, ALTERNATING), // Inkling
    CostumeRow::by_position(0x3a, &[ // Bowser Jr. and the Koopalings
        CostumeGroup(&[0], None), CostumeGroup(&[1], None), CostumeGroup(&[2], None), CostumeGroup(&[3], None),
        CostumeGroup(&[4], None), CostumeGroup(&[5], None), CostumeGroup(&[6], None), CostumeGroup(&[7], None),
    ]),
    CostumeRow::by_position(0x53, &[ // Hero
        CostumeGroup(&[0, 4], None), CostumeGroup(&[1, 5], None), CostumeGroup(&[2, 6], None), CostumeGroup(&[3, 7], None),
    ]),
    CostumeRow::by_position(0x58, &[ // Steve
        CostumeGroup(&[0, 2, 4], None), CostumeGroup(&[1, 3, 5], None), CostumeGroup(&[6], None), CostumeGroup(&[7], None),
    ]),
    CostumeRow::by_position(0x30, ALTERNATING), // Villager
    CostumeRow::by_position(0x4b, &[ // Ice Climbers
        CostumeGroup(&[0, 1, 2, 3], Some("Popo leads")), CostumeGroup(&[4, 5, 6, 7], Some("Nana leads")),
    ]),
    CostumeRow { kind: 0x08, first: true, groups: &[ // Pikachu
        CostumeGroup(&[0, 1, 2, 3, 4, 5], Some("Pikachu (M)")), CostumeGroup(&[6, 7], Some("Pikachu (F)")),
    ] },
];

pub(crate) const fn costume_row_index(kind: u32) -> Option<usize> {
    let mut index = 0;
    while index < COSTUME_ROWS.len() {
        if COSTUME_ROWS[index].kind == kind { return Some(index); }
        index += 1;
    }
    None
}
pub(crate) fn costume_row(kind: u32) -> Option<&'static CostumeRow> {
    COSTUME_ROWS.get(costume_row_index(kind)?)
}

impl CostumeRow {
    pub(crate) const fn by_position(kind: u32, groups: &'static [CostumeGroup]) -> Self {
        Self { kind, groups, first: false }
    }

    pub(crate) fn group(&self, costume: u8) -> Option<(usize, usize)> {
        self.groups.iter().enumerate().find_map(|(i, group)| {
            group.0.iter().position(|&colour| colour == costume).map(|position| (i, position))
        })
    }
    pub(crate) fn palette(&self, target: usize, inherited: u8) -> Option<u8> {
        let (_, position) = self.group(inherited)?;
        let colours = self.groups.get(target)?.0;
        colours.get(if self.first { 0 } else { position }).or_else(|| colours.last()).copied()
    }
    pub(crate) fn next(&self, index: usize) -> usize {
        (index + 1) % self.groups.len()
    }
    pub(crate) fn label(&self, index: usize, stock: &'static str) -> &'static str {
        let group = &self.groups[index];
        group.0.first().and_then(|&costume| crate::model::stock_costume_names::stock_costume_name(self.kind, costume))
            .or(group.1).unwrap_or(stock)
    }
}
