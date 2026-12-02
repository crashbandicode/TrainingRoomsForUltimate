//! Generate the operator-approved smooth shapes for the Olimar card, 2026-12-02 14:51Z.
//! The proportions and palette come from `shape_smooth` in the approved mock-up. The recipe uses our drawing.

use crate::maturity_atlas::{self, CELL, SIZE, VARIANTS};

const GREEN: [u8; 3] = [91, 147, 33];
const DARK_GREEN: [u8; 3] = [54, 105, 19];
const WHITE: [u8; 3] = [228, 232, 234];
const PINK: [u8; 3] = [241, 41, 143];
const YELLOW: [u8; 3] = [232, 161, 26];

const ART_SIZE: f32 = 62.0;
const SAMPLES: usize = 4;

pub fn rgba() -> Vec<u8> {
    let mut atlas = vec![0; SIZE * SIZE * 4];
    let petals = core::array::from_fn(|i| {
        let radians = (-90.0 + 72.0 * i as f32).to_radians();
        let (sin, cos) = radians.sin_cos();
        [13.0 * cos, 13.0 * sin]
    });
    let leaf_rotation = (-35.0_f32).to_radians().sin_cos();

    for variant in 0..VARIANTS {
        let [left, top] = maturity_atlas::origin(variant);
        let petal = if matches!(variant, 2 | 4) { PINK } else { WHITE };
        for y in 0..CELL {
            for x in 0..CELL {
                let mut channels = [0usize; 3];
                let mut covered = 0;
                for dy in 0..SAMPLES {
                    for dx in 0..SAMPLES {
                        let x = position(x, dx);
                        let y = position(y, dy);
                        let color = match variant {
                            0 => leaf(x, y, leaf_rotation),
                            1 | 2 => bud(x, y, petal),
                            _ => flower(x, y, &petals, petal),
                        };
                        if let Some(color) = color {
                            for (total, channel) in channels.iter_mut().zip(color) {
                                *total += usize::from(channel);
                            }
                            covered += 1;
                        }
                    }
                }
                if covered > 0 {
                    let offset = ((top + y) * SIZE + left + x) * 4;
                    for (out, total) in atlas[offset..offset + 3].iter_mut().zip(channels) {
                        *out = ((total + covered / 2) / covered) as u8;
                    }
                    atlas[offset + 3] = ((255 * covered + SAMPLES * SAMPLES / 2) / (SAMPLES * SAMPLES)) as u8;
                }
            }
        }
    }
    atlas
}

fn position(pixel: usize, sample: usize) -> f32 {
    let offset = (sample as f32 + 0.5) / SAMPLES as f32;
    ((pixel as f32 + offset) / CELL as f32 - 0.5) * ART_SIZE
}

fn leaf(x: f32, y: f32, (sin, cos): (f32, f32)) -> Option<[u8; 3]> {
    const LENGTH: f32 = 25.0;
    let (dx, dy) = (x - 3.0, y + 3.0);
    let (across, height) = (dx * cos + dy * sin, -dx * sin + dy * cos);
    if (-LENGTH - 9.0..=LENGTH * 0.86).contains(&across) && height.abs() <= 1.2 {
        return Some(DARK_GREEN);
    }
    let t = across / LENGTH;
    (t.abs() <= 1.0 && height.abs() <= 10.5 * (1.0 - t * t)).then_some(GREEN)
}

fn bud(x: f32, y: f32, petal: [u8; 3]) -> Option<[u8; 3]> {
    let t = (y + 24.0) / 15.0 - 1.0;
    if t.abs() <= 1.0 && x.abs() <= 12.0 * (1.0 - t * t) {
        return Some(petal);
    }
    let (cup_x, cup_y) = (x / 11.0, (y - 11.0) / 7.0);
    let cup = cup_x * cup_x + cup_y * cup_y <= 1.0;
    let stem = x.abs() <= 2.0 && (15.0..=25.0).contains(&y);
    (cup || stem).then_some(GREEN)
}

fn flower(x: f32, y: f32, petals: &[[f32; 2]; 5], petal: [u8; 3]) -> Option<[u8; 3]> {
    if x * x + y * y <= 7.5 * 7.5 {
        return Some(YELLOW);
    }
    petals.iter().any(|&[cx, cy]| {
        let (dx, dy) = (x - cx, y - cy);
        dx * dx + dy * dy <= 11.0 * 11.0
    }).then_some(petal)
}
