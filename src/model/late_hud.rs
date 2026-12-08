//! The Less Lag late HUD step, shared with Online Deluxe (lane lesslag-coop, 2026-12-08). Deluxe's Less Lag records the
//! fighter models after the scene update, so they show the new pose while the UI walk drew the shapes from the previous
//! sample. Deluxe asks TrainingRooms, through the export `SYMBOL`, whether it can redraw them late (`begin`, in the
//! game's Draw job before the Training pass is drawn), then has it redraw them for the new sample with the camera the
//! models use (`late`, after the relocated fighter work), then draws and closes the Training pass itself. `cancel`
//! drops a begun frame. Pure: the ABI, the port of the game's projection, the frame gate and the code pins;
//! `runtime::late_hud` runs them. Nothing here advances gameplay, menu input or timers.

/// The export's name, NUL-terminated for `nn::ro::LookupSymbol`.
pub const SYMBOL: &[u8] = b"trainingrooms_late_hud_v1\0";
/// The table version a caller must see; any other version is no interface.
pub const VERSION: u32 = 1;

/// The exported table (`#[repr(C)]`, static for the process).
#[repr(C)]
pub struct LateHudV1 {
    /// `size_of::<LateHudV1>()`.
    pub size: u32,
    /// `VERSION`.
    pub version: u32,
    /// The game's Draw job, before the Training pass is drawn: 1 when this frame can be redrawn late (the caller then
    /// draws the pass after `late`), 0 to keep it where it is. Never blocks.
    pub begin: unsafe extern "C" fn(frame: u64) -> u32,
    /// The main thread after the relocated fighter work and before the frame is submitted: 1 when the HUD was redrawn
    /// and its layout recalculated, 0 when it stands as the walk drew it. Never blocks.
    pub late: unsafe extern "C" fn(frame: u64) -> u32,
    /// The begun frame is drawn without `late` (a teardown or a latch that came out inactive).
    pub cancel: unsafe extern "C" fn(frame: u64),
}

/// Why a frame keeps the walk's picture. Each is counted (`Count`) so a take can show how often it happens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decline {
    /// A lock the step needs was held; the step never waits.
    Busy,
    /// No shapes sample newer than the one the walk drew.
    NoSample,
    /// A wizard, drill, trace view or editor came up since the walk.
    Mode,
    /// The plan, layout generation, scene, holder or quiz state changed since the walk.
    Stale,
}

/// The counters the bridge shows (`late_hud="code=… <name>=…"`, in this order).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Count {
    Begin,
    Accepted,
    Unplanned,
    Drawn,
    Busy,
    NoSample,
    Mode,
    Stale,
    Cancelled,
}

pub const COUNTS: usize = 9;
const COUNT_NAMES: [&str; COUNTS] = ["begin", "accepted", "unplanned", "drawn", "busy", "no_sample", "mode", "stale", "cancelled"];

impl From<Decline> for Count {
    fn from(decline: Decline) -> Self {
        match decline {
            Decline::Busy => Self::Busy,
            Decline::NoSample => Self::NoSample,
            Decline::Mode => Self::Mode,
            Decline::Stale => Self::Stale,
        }
    }
}

/// The bridge line: whether the code pins matched, then every counter, on one line so the snapshot's rows keep their room.
pub fn write_counts(code: bool, counts: [u32; COUNTS], out: &mut String) {
    use core::fmt::Write as _;
    let _ = write!(out, "late_hud=\"code={}", u8::from(code));
    for (name, count) in COUNT_NAMES.into_iter().zip(counts) {
        let _ = write!(out, " {name}={count}");
    }
    out.push_str("\"\n");
}

/// `begin`, `late` and `cancel` of one frame, in that order. A plan is the regular UI pass's note that it drew a
/// frame that can be redrawn; `begin` consumes it, so a plan is used by one frame at most.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Gate {
    planned: Option<u32>,
    begun: Option<(u32, u64)>,
}

impl Gate {
    pub const NEW: Self = Self { planned: None, begun: None };

    /// The regular pass drew plan `seq`. A frame begun earlier and never finished is dropped.
    pub fn plan(&mut self, seq: u32) {
        *self = Self { planned: Some(seq), begun: None };
    }

    /// The regular pass drew a frame that cannot be redrawn.
    pub fn unplan(&mut self) {
        self.planned = None;
    }

    /// Begin `frame` with the pending plan, once.
    pub fn begin(&mut self, frame: u64) -> Option<u32> {
        let seq = self.planned.take()?;
        self.begun = Some((seq, frame));
        Some(seq)
    }

    /// Finish `frame`: its plan when it was begun for this frame.
    pub fn late(&mut self, frame: u64) -> Option<u32> {
        match self.begun.take() {
            Some((seq, begun)) if begun == frame => Some(seq),
            _ => None,
        }
    }

    /// Drop `frame` without a redraw.
    pub fn cancel(&mut self, frame: u64) {
        if self.begun.is_some_and(|(_, begun)| begun == frame) {
            self.begun = None;
        }
    }
}

/// The game's world-to-screen camera, as `main+0x1341280` reads it with its flag false: the view block's four columns
/// (`[[main+0x5337ce8]+0x490]`) times the projection's (`[main+0x53375a8]`, `+0x290..+0x2c0`, the third and fourth with
/// their x and y lanes cleared), and the screen size words halved (`hitbox_orbs::screen_half`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    columns: [[f32; 4]; 4],
    pub half: [f32; 2],
}

impl Camera {
    /// The product in the game's order: per column, `fmul` by the first view lane, then `fmla` of the next three.
    pub fn new(view: [[f32; 4]; 4], projection: [[f32; 4]; 4], words: [f32; 2], default_half: [f32; 2]) -> Self {
        let mut p = projection;
        for column in &mut p[2..] {
            column[0] = 0.0;
            column[1] = 0.0;
        }
        let columns = view.map(|v| core::array::from_fn(|r| {
            p[3][r].mul_add(v[3], p[2][r].mul_add(v[2], p[1][r].mul_add(v[1], p[0][r] * v[0])))
        }));
        let half = core::array::from_fn(|i| super::hitbox_orbs::screen_half(words[i], default_half[i]));
        Self { columns, half }
    }

    /// The screen point (pixels, y down) `world_to_screen` returns for `at`: separately rounded products and sums,
    /// the perspective divide unless w is zero, then the half extents.
    pub fn screen(&self, [x, y, z]: [f32; 3]) -> [f32; 2] {
        let [m0, m1, m2, m3] = self.columns;
        let lane = |r: usize| m3[r] + ((x * m0[r] + y * m1[r]) + z * m2[r]);
        let (mut sx, mut sy, w) = (lane(0), lane(1), lane(3));
        if w != 0.0 {
            sx /= w;
            sy /= w;
        }
        [self.half[0] + self.half[0] * sx, self.half[1] - self.half[1] * sy]
    }
}

/// FNV-1a over code bytes: the pins below were taken from the owned 13.0.5 ELF
/// (`artifacts/phase23/v055/lesslag-coop/scripts/words.py`).
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// The ported path of `main+0x1341280` (view and projection loads through the two stores).
pub const PROJECTION_CODE: (usize, usize, u64) = (0x134_1380, 0x134_1654, 0xb643_d3a3_8574_8c3a);
/// The UI walk's recalculation of one holder (`main+0x375ef80..0x375efec`), around TrainingRooms' own inline hook at
/// `+0x375efa8`: the slot select and buffer map before it, the Calculate, unmap and finish after it.
pub const WALK_CODE: [(usize, usize, u64); 2] =
    [(0x375_ef80, 0x375_efa8, 0xa263_0f64_5323_6966), (0x375_efac, 0x375_efec, 0x4caf_98dc_74a6_56ec)];
/// The three natives the walk calls around Calculate (two entry words each) and the manager's per-kind holder lists
/// (`main+0x3785dc4`: `madd` by 0x18, then `ldp` at `+0x18`).
pub const CODE_WORDS: [(usize, u32); 8] = [
    (MAP_BUFFER, 0xa9be_4ff4), (MAP_BUFFER + 4, 0xa901_7bfd),
    (UNMAP_BUFFER, 0xf81e_0ff3), (UNMAP_BUFFER + 4, 0xa901_7bfd),
    (FINISH_BUFFER, 0xf940_6408), (FINISH_BUFFER + 4, 0xb400_0048),
    (0x378_5dc4, 0x9b09_0109), (0x378_5dc8, 0xa941_a52a),
];
/// `main+0x44cb0(draw_info, 0)`: map the holder's GPU buffer and reset its offsets.
pub const MAP_BUFFER: usize = 0x4_4cb0;
/// `main+0x44d00(draw_info)`: unmap it.
pub const UNMAP_BUFFER: usize = 0x4_4d00;
/// `main+0x44d40(draw_info, 0)`.
pub const FINISH_BUFFER: usize = 0x4_4d40;
/// A holder's DrawInfo, and the layout's Calculate slot in its vtable.
pub const HOLDER_DRAW_INFO: usize = 0x50;
pub const LAYOUT_CALCULATE_SLOT: usize = 0x98;
/// The UI manager's holder list of draw kind `k`: `[begin, end)` at `+0x18 + k * 0x18`. Training is kind 1.
pub const MANAGER_KIND_LIST: usize = 0x18;
pub const MANAGER_KIND_STRIDE: usize = 0x18;
pub const TRAINING_KIND: usize = 1;
/// The camera words the port reads (offsets from `.text`; the blocks are 16 bytes each).
pub const VIEW_HOLDER: usize = 0x533_7ce8;
pub const VIEW_FIELD: usize = 0x490;
pub const PROJECTION_HOLDER: usize = 0x533_75a8;
pub const CAMERA_OVERRIDE_FLAG: usize = 0xd8;
pub const CAMERA_OVERRIDE: usize = 0xe0;
pub const CAMERA_DEFAULT: usize = 0x533_4060;
pub const PROJECTION_COLUMNS: usize = 0x290;

/// Every pinned byte range and word matches `read` (`read(offset, out)` fills `out` from `.text + offset`).
pub fn code_matches(mut read: impl FnMut(usize, &mut [u8])) -> bool {
    let mut buffer = [0u8; 0x2d4];
    let mut range = |(start, end, digest): (usize, usize, u64)| {
        let bytes = &mut buffer[..end - start];
        read(start, bytes);
        fnv1a64(bytes) == digest
    };
    range(PROJECTION_CODE) && WALK_CODE.into_iter().all(&mut range) && CODE_WORDS.into_iter().all(|(at, word)| {
        let mut bytes = [0u8; 4];
        read(at, &mut bytes);
        u32::from_le_bytes(bytes) == word
    })
}

#[cfg(test)]
mod tests {
    lib_unit_tests! {
    use super::*;

    /// One frame: the plan the walk left is begun once, finished once with the frame that began it, and never reused.
    #[test]
    fn late_hud_gate_pairs_begin_with_late_or_cancel() {
        let mut gate = Gate::NEW;
        assert_eq!(gate.begin(7), None, "no plan: Deluxe keeps the pass where it is");
        gate.plan(3);
        assert_eq!(gate.begin(7), Some(3));
        assert_eq!(gate.begin(7), None, "a plan begins one frame");
        assert_eq!(gate.late(8), None, "another frame's late is refused");
        gate.plan(4);
        assert_eq!(gate.late(7), None, "a new walk drops the frame begun before it");
        assert_eq!(gate.begin(9), Some(4));
        gate.cancel(8);
        assert_eq!(gate.late(9), Some(4), "another frame's cancel leaves it");
        assert_eq!(gate.late(9), None, "finished once");
        gate.plan(5);
        assert_eq!(gate.begin(10), Some(5));
        gate.cancel(10);
        assert_eq!(gate.late(10), None, "cancelled");
        gate.plan(6);
        gate.unplan();
        assert_eq!(gate.begin(11), None, "a walk that cannot be redrawn leaves no plan");
    }

    /// The table is what Deluxe's copy of the ABI expects: three entries after two words, 32 bytes on the Switch.
    #[test]
    fn late_hud_table_has_the_v1_shape() {
        assert_eq!(core::mem::offset_of!(LateHudV1, begin), 8);
        assert_eq!(core::mem::offset_of!(LateHudV1, late), 8 + core::mem::size_of::<usize>());
        assert_eq!(core::mem::size_of::<LateHudV1>(), 8 + 3 * core::mem::size_of::<usize>());
        assert_eq!(SYMBOL.last(), Some(&0));
        assert_eq!(VERSION, 1);
    }

    /// The port follows the native's arithmetic: an identity view and a perspective-like projection map the origin to
    /// the screen centre and divide by w; the cleared lanes do not reach x or y; w = 0 skips the divide; zero size
    /// words fall back to the default half extents.
    #[test]
    fn late_hud_camera_ports_the_projection() {
        let view = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
        let projection = [[2.0, 0.0, 0.0, 0.0], [0.0, 4.0, 0.0, 0.0], [9.0, 9.0, 1.0, -1.0], [9.0, 9.0, 0.5, 0.0]];
        let camera = Camera::new(view, projection, [1920.0, 1080.0], [960.0, 540.0]);
        assert_eq!(camera.half, [960.0, 540.0]);
        assert_eq!(camera.screen([0.0, 0.0, -1.0]), [960.0, 540.0]);
        // w = -z = 2: x = 2 * 1 / 2 = 1, y = 4 * 0.5 / 2 = 1.
        assert_eq!(camera.screen([1.0, 0.5, -2.0]), [1920.0, 0.0]);
        // z = 0: w = 0, no divide.
        assert_eq!(camera.screen([0.25, 0.0, 0.0]), [960.0 + 960.0 * 0.5, 540.0]);
        let fallback = Camera::new(view, projection, [0.0, 0.0], [960.0, 540.0]);
        assert_eq!(fallback.half, [960.0, 540.0]);
        let small = Camera::new(view, projection, [1280.0, 721.75], [960.0, 540.0]);
        assert_eq!(small.half, [640.0, 360.5], "the words are truncated to integers, then halved");
    }

    /// The product is fused per lane in the native's order. A value whose separately rounded sum differs from the
    /// fused one shows the port keeps the fusion.
    #[test]
    fn late_hud_camera_fuses_like_fmla() {
        let e = f32::EPSILON;
        let a = 1.0 + e;
        let view = [[a, a, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
        let projection = [[a, 0.0, 0.0, 0.0], [-(1.0 + 2.0 * e), 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
        let camera = Camera::new(view, projection, [2.0, 2.0], [1.0, 1.0]);
        // Column 0, lane 0: fma(-(1 + 2e), a, a * a). Fused, the e^2 term survives; rounded first, it is lost.
        let fused = (-(1.0 + 2.0 * e)).mul_add(a, a * a);
        let rounded = a * a + (-(1.0 + 2.0 * e)) * a;
        assert_ne!(fused, rounded);
        assert_eq!(camera.columns[0][0], fused);
    }

    /// Every decline has its own counter, and the bridge lines name each counter once in a fixed order.
    #[test]
    fn late_hud_counts_every_decline_for_the_bridge() {
        let declines = [Decline::Busy, Decline::NoSample, Decline::Mode, Decline::Stale];
        let mut slots: Vec<usize> = declines.into_iter().map(|d| Count::from(d) as usize).collect();
        slots.dedup();
        assert_eq!(slots.len(), declines.len());
        let mut out = String::new();
        write_counts(true, core::array::from_fn(|i| i as u32 * 10), &mut out);
        assert_eq!(out, "late_hud=\"code=1 begin=0 accepted=10 unplanned=20 drawn=30 busy=40 no_sample=50 mode=60 stale=70 \
            cancelled=80\"\n");
        assert_eq!(Count::Cancelled as usize + 1, COUNTS);
    }

    /// The pins reject any changed byte and accept the recorded code.
    #[test]
    fn late_hud_code_pins_reject_a_changed_byte() {
        assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
        let zero = |_: usize, out: &mut [u8]| out.fill(0);
        assert!(!code_matches(zero));
        for (start, end, _) in [PROJECTION_CODE].into_iter().chain(WALK_CODE) {
            assert!(end > start && end - start <= 0x2d4 && (end - start).is_multiple_of(4));
        }
    }
    }
}
