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

pub(crate) const COSTUME_PAIRS: [(u32, u8, [&str; 2]); 2] = [
    (0x2b, 4, ["Olimar", "Alph"]),
    (0x56, 1, ["Byleth", "Byleth"]),
];

pub(crate) const fn pair_index(kind: u32) -> Option<usize> {
    let mut i = 0;
    while i < COSTUME_PAIRS.len() {
        if COSTUME_PAIRS[i].0 == kind {
            return Some(i);
        }
        i += 1;
    }
    None
}
