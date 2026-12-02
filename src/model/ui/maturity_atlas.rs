//! Atlas geometry shared by the layout builder and live Olimar card.

pub const SIZE: usize = 128;
pub const CELL: usize = 40;
pub const VARIANTS: usize = 5;
pub const FIRST_PICTURE: usize = 43;
pub const PICTURE_COUNT: usize = 3;

const GUTTER: usize = 1;
const PITCH: usize = CELL + 2 * GUTTER;
const COLUMNS: usize = 3;

/// Interior origin, in texels, for Leaf, BudWhite, BudPink, FlowerWhite and FlowerPink.
pub const fn origin(index: usize) -> [usize; 2] {
    assert!(index < VARIANTS);
    [index % COLUMNS * PITCH + GUTTER, index / COLUMNS * PITCH + GUTTER]
}

/// Native Picture quad order is top left, top right, bottom left, bottom right.
pub const fn uv(index: usize) -> [[f32; 2]; 4] {
    let [left, top] = origin(index);
    let size = SIZE as f32;
    let (u0, v0) = (left as f32 / size, top as f32 / size);
    let (u1, v1) = ((left + CELL) as f32 / size, (top + CELL) as f32 / size);
    [[u0, v0], [u1, v0], [u0, v1], [u1, v1]]
}
