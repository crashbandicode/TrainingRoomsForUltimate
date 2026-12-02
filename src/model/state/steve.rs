//! Steve's materials and tool records (SPEC-state-05 §5.4): the layout of what a Save reads and a Load
//! writes. Pure; the runtime does the raw reads and writes through the tool buffer pointer, which it
//! re-reads on every use (a stored address from another Training session crashes).

use super::ids::C;
use super::record::Steve;

/// The seven material counts, in the record's order, and the work int each lives in.
pub const COUNT_IDS: [C; 7] = [
    C::SteveMatG1,
    C::SteveMatWood,
    C::SteveMatStone,
    C::SteveMatIron,
    C::SteveMatGold,
    C::SteveMatRedstone,
    C::SteveMatDiamond,
];

/// Buff cell indices in record order (redstone before diamond, axe before pickaxe).
pub const COUNT_CELLS: [usize; 7] = [0, 1, 2, 3, 4, 6, 5];
pub const TOOL_CELLS: [usize; 3] = [7, 9, 8];
pub const DURABILITY_CELL: usize = 10;

/// Tool records: sword, axe, pick, shovel, each `TOOL_STRIDE` bytes into the buffer, the material kind a
/// byte at `+0`, the durability an `f32` at `+4`.
pub const TOOLS: usize = 4;
pub const TOOL_STRIDE: usize = 0xC;
pub const TOOL_MATERIAL_OFFSET: usize = 0;
pub const TOOL_DURABILITY_OFFSET: usize = 4;
/// The tool's broken flag, a byte the game's durability setter keeps (R3: 1 at durability 0, else 0).
pub const TOOL_BROKEN_OFFSET: usize = 8;

/// A new tool's durability (`get_init_weapon_durability_param`): the sword (tool 0) or the others, by material; the game
/// reads any material but wood (1), stone (2), iron (3) and gold (4) as diamond.
pub fn full(tool: usize, material: u8) -> f32 {
    let row = [2, 0, 1, 2, 0, 2, 2][usize::from(material).min(6)];
    [[25.0, 40.0, 50.0], [70.0, 85.0, 95.0]][usize::from(tool != 0)][row]
}

/// Limit the counts being written. Existing Natural counts take their share of the common cap first.
pub fn cap_counts(counts: &mut [i32; 7], selected: [bool; 7]) {
    let mut room = counts[..4].iter().zip(selected).filter(|(_, write)| !*write)
        .fold(100, |room, (&count, _)| (room - count.max(0)).max(0));
    for (i, (count, write)) in counts.iter_mut().zip(selected).enumerate() {
        if write {
            let cap = if i < 4 { room } else { [12, 15, 5][i - 4] };
            *count = (*count).clamp(0, cap);
            if i < 4 {
                room -= *count;
            }
        }
    }
}

/// Steve's buff cells (pop-up order: Dirt, Wood, Stone, Iron, Gold, Diamond, Redstone, Sword, Pickaxe, Axe, Tool durability)
/// over his live parts; Natural keeps the live value. Dirt, wood, stone and iron share the game's cap of 100 on their sum
/// (above it the next pickup drives a count negative): set counts fill what the Natural ones leave, in record order.
/// Durability Full / Half / Broken applies to the sword, pickaxe and axe at their (new or live) material; the shovel stays.
pub fn patch(parts: &mut Parts, cells: &[u8; 11]) {
    for (slot, cell) in COUNT_CELLS.into_iter().enumerate() {
        if let Some(value) = cells[cell].checked_sub(1) {
            parts.counts[slot] = i32::from(value);
        }
    }
    cap_counts(&mut parts.counts, COUNT_CELLS.map(|cell| cells[cell] != 0));
    let share = [1.0, 0.5, 0.0].get(usize::from(cells[DURABILITY_CELL]).wrapping_sub(1));
    for (slot, cell) in TOOL_CELLS.into_iter().enumerate() {
        let tool = &mut parts.tools[slot];
        tool.0 = Some(cells[cell]).filter(|m| *m != 0).unwrap_or(tool.0);
        tool.1 = share.map_or(tool.1, |share| full(slot, tool.0) * share);
    }
}

/// The values of a Steve record as the game stores them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Parts {
    pub counts: [i32; 7],
    pub tools: [(u8, f32); TOOLS],
}

pub fn parts(steve: &Steve) -> Parts {
    Parts {
        counts: [steve.mat_g1, steve.mat_wood, steve.mat_stone, steve.mat_iron, steve.mat_gold, steve.mat_redstone, steve.mat_diamond],
        tools: [
            (steve.sword_mat as u8, steve.sword_durability),
            (steve.axe_mat as u8, steve.axe_durability),
            (steve.pick_mat as u8, steve.pick_durability),
            (steve.shovel_mat as u8, steve.shovel_durability),
        ],
    }
}

pub fn from_parts(parts: &Parts) -> Steve {
    let [g1, wood, stone, iron, gold, redstone, diamond] = parts.counts;
    let [sword, axe, pick, shovel] = parts.tools;
    Steve {
        mat_g1: g1,
        mat_wood: wood,
        mat_stone: stone,
        mat_iron: iron,
        mat_gold: gold,
        mat_redstone: redstone,
        mat_diamond: diamond,
        sword_mat: u32::from(sword.0),
        sword_durability: sword.1,
        axe_mat: u32::from(axe.0),
        axe_durability: axe.1,
        pick_mat: u32::from(pick.0),
        pick_durability: pick.1,
        shovel_mat: u32::from(shovel.0),
        shovel_durability: shovel.1,
    }
}

/// The byte offset of tool `i`'s record in the buffer.
pub const fn tool_offset(i: usize) -> usize {
    i * TOOL_STRIDE
}

#[cfg(test)]
mod tests {
    lib_unit_tests! {
    use super::*;

    /// rc.9 coverage. A Steve record and its parts are the same values in the record's order: the seven counts, then the four tools'
    /// material byte and durability; tool records are `TOOL_STRIDE` apart.
    #[test]
    fn a_steve_record_and_its_parts_carry_the_same_values_in_order() {
        let parts_in = Parts { counts: [1, 2, 3, 4, 5, 6, 7], tools: [(1, 10.5), (2, 20.25), (3, 0.0), (4, 99.0)] };
        let steve = from_parts(&parts_in);
        assert_eq!((steve.mat_g1, steve.mat_wood, steve.mat_stone, steve.mat_iron), (1, 2, 3, 4));
        assert_eq!((steve.mat_gold, steve.mat_redstone, steve.mat_diamond), (5, 6, 7));
        assert_eq!((steve.sword_mat, steve.axe_mat, steve.pick_mat, steve.shovel_mat), (1, 2, 3, 4));
        assert_eq!((steve.sword_durability, steve.shovel_durability), (10.5, 99.0));
        assert_eq!(parts(&steve), parts_in);
        assert_eq!(COUNT_IDS.len(), parts_in.counts.len());
        assert_eq!((0..TOOLS).map(tool_offset).collect::<Vec<_>>(), [0, 0xC, 0x18, 0x24]);
        assert_eq!((TOOL_MATERIAL_OFFSET, TOOL_DURABILITY_OFFSET), (0, 4));
    }
    }
}
