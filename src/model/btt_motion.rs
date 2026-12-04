//! Fixed-subunit distance along a compiled target path.

const SUBUNITS: i32 = 1024;

pub(super) const SPIKE_PATH: [[i32; 2]; 2] = [[0, 0], [32 * SUBUNITS, 0]];
pub(super) const SPIKE_SPEED: u32 = SUBUNITS as u32 / 2;
pub(super) const SPIKE_SLOT: usize = 0;

/// Offsets from the authored anchor. Cumulative lengths are computed once for
/// each path so every tick, including a reversal, is measured from the origin.
#[derive(Clone, Copy)]
pub(super) struct MotionPath<const N: usize> {
    offsets: [[i32; 2]; N],
    distance_at: [u64; N],
    speed: u32,
}

impl<const N: usize> MotionPath<N> {
    pub(super) fn new(offsets: [[i32; 2]; N], speed: u32) -> Self {
        let mut distance_at = [0; N];
        for (i, span) in offsets.windows(2).enumerate() {
            let [dx, dy] = core::array::from_fn(|axis|
                i128::from(span[1][axis]) - i128::from(span[0][axis]));
            let length = ((dx * dx + dy * dy) as u128).isqrt() as u64;
            distance_at[i + 1] = distance_at[i] + length;
        }
        Self { offsets, distance_at, speed }
    }

    fn offset(&self, tick: u32) -> [i32; 2] {
        let length = self.distance_at.last().copied().unwrap_or(0);
        if length == 0 {
            return self.offsets.first().copied().unwrap_or([0, 0]);
        }
        let travel = u64::from(tick) * u64::from(self.speed);
        let distance = length - length.abs_diff(travel % (2 * length));
        let end = self.distance_at.partition_point(|&at| at <= distance);
        if end == N {
            return self.offsets[N - 1];
        }
        // The upper bound skips any zero spans, including duplicates at a bend.
        let from = self.distance_at[end - 1];
        let progress = i128::from(distance - from);
        let span = i128::from(self.distance_at[end] - from);
        core::array::from_fn(|axis| {
            let a = i128::from(self.offsets[end - 1][axis]);
            let b = i128::from(self.offsets[end][axis]);
            (a + (b - a) * progress / span) as i32
        })
    }

    pub(super) fn position(&self, anchor: [f32; 2], tick: u32) -> [f32; 2] {
        let offset = self.offset(tick);
        core::array::from_fn(|axis| {
            if offset[axis] == 0 { anchor[axis] } else { anchor[axis] + offset[axis] as f32 / SUBUNITS as f32 }
        })
    }
}

#[cfg(test)]
mod tests {
    lib_unit_tests! {
    use super::*;

    #[test]
    fn path_sampler_reverses_with_exact_carry() {
        let path = MotionPath::new([[0, 0], [10, 0]], 7);
        let expected = [0, 7, 6, 1, 8, 5, 2, 9, 4, 3, 10, 3];
        for (tick, x) in expected.into_iter().enumerate() {
            assert_eq!(path.offset(tick as u32), [x, 0]);
        }
        let fast = MotionPath::new([[0, 0], [10, 0]], u32::MAX);
        assert_eq!(fast.offset(u32::MAX), [5, 0]);
    }

    #[test]
    fn path_sampler_uses_length_across_bends_and_skips_zero_spans() {
        let path = MotionPath::new([[0, 0], [0, 0], [3, 4], [3, 4], [3, 8], [3, 8]], 1);
        assert_eq!(path.offset(0), [0, 0]);
        assert_eq!(path.offset(3), [1, 2]);
        assert_eq!(path.offset(5), [3, 4]);
        assert_eq!(path.offset(7), [3, 6]);
        assert_eq!(path.offset(9), [3, 8]);
        assert_eq!(path.offset(11), [3, 6]);
        assert_eq!(path.offset(18), [0, 0]);
        let zero = MotionPath::new([[0, 0]; 3], u32::MAX);
        assert_eq!(zero.position([1.234, -5.678], u32::MAX), [1.234, -5.678]);
    }
    }
}
