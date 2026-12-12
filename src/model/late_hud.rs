//! The Less Lag late HUD step, shared with Online Deluxe (lane lesslag-coop, 2026-12-08). Deluxe's Less Lag records the
//! fighter models after the scene update, so they show the new pose while the UI walk drew the shapes from the previous
//! sample. Deluxe asks TrainingRooms, through the export `SYMBOL`, whether it can redraw them late (`begin`, in the
//! game's Draw job before the Training pass is drawn), then has it redraw them for the new sample with the camera the
//! models use (`late`, after the relocated fighter work), then recalculates the holder `late` returns and draws and
//! closes the Training pass itself. `cancel` drops a begun frame. Pure: the ABI, the port of the game's projection,
//! the frame gate and the code pin;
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
    /// The main thread after the relocated fighter work and before the frame is submitted: the UI holder whose layout
    /// was redrawn (the caller recalculates it before the pass is drawn), or 0 when it stands as the walk drew it.
    /// Never blocks.
    pub late: unsafe extern "C" fn(frame: u64) -> usize,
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
    /// A setup screen changed between the walk and its redraw.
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
pub struct Gate<C> {
    due: u64,
    planned: Option<u32>,
    begun: Option<(u64, u32, C)>,
}

impl<C> Gate<C> {
    pub const NEW: Self = Self { due: 0, planned: None, begun: None };

    /// The regular pass drew plan `seq`. A frame begun earlier and never finished is dropped.
    pub fn plan(&mut self, seq: u32) {
        self.planned = Some(seq);
        self.begun = None;
    }

    /// The regular pass drew a frame that cannot be redrawn.
    pub fn unplan(&mut self) {
        self.planned = None;
    }

    /// Each call requests the walk for the following scene frame. A gap in calls (e.g. Vanilla)
    /// expires an unclaimed plan; only a current plan needs a camera snapshot.
    pub fn begin(&mut self, frame: u64, camera: impl FnOnce() -> Option<C>) -> Count {
        let due = core::mem::replace(&mut self.due, frame.wrapping_add(1));
        let Some(seq) = self.planned.take().filter(|_| due == frame) else { return Count::Unplanned };
        self.begun = camera().map(|c| (frame, seq, c));
        if self.begun.is_some() { Count::Accepted } else { Count::Stale }
    }

    /// The walk sequence accepted by `begin`.
    pub fn begun_seq(&self) -> Option<u32> { self.begun.as_ref().map(|(_, seq, _)| *seq) }

    /// Finish `frame`: consume only its own plan and camera.
    pub fn late(&mut self, frame: u64) -> Option<(u32, C)> {
        self.begun.take_if(|(owner, _, _)| *owner == frame).map(|(_, seq, camera)| (seq, camera))
    }

    /// Drop `frame` without a redraw.
    pub fn cancel(&mut self, frame: u64) {
        let _ = self.late(frame);
    }
}

/// An accepted pass covers the simulation observed by its walk and the following one.
/// The fighter may run before Draw's next `begin`. Only `begin` renews the window;
/// neither reading it nor finishing a pass changes its expiry.
pub struct SampleRequest(core::sync::atomic::AtomicU64);

impl SampleRequest {
    pub const fn empty() -> Self { Self(core::sync::atomic::AtomicU64::new(0)) }

    pub fn renew(&self, walk_tick: u64) { self.0.store(walk_tick + 2, core::sync::atomic::Ordering::Release); }

    pub fn requested(&self, tick: u64) -> bool {
        matches!(self.0.load(core::sync::atomic::Ordering::Acquire).checked_sub(tick), Some(1 | 2))
    }
}

/// A wizard may move or lose its pointer under reprojection, never acquire one. The BTT editor
/// reprojects its own saved cursor and path as before.
pub fn late_border<T>(projected: Option<T>, walked: bool, btt_editor: bool) -> Option<T> {
    projected.filter(|_| walked || btt_editor)
}

/// The screens which own the walk's world pictures. A late projection must respect the same ownership.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modes {
    pub zone_wizard: bool,
    pub edge_wizard: bool,
    pub record_wizard: bool,
    pub trace: bool,
    pub drill: bool,
}

impl Modes {
    /// Keep the walk's panes if a different screen has opened since it drew.
    pub fn late(self, planned: Self) -> Result<(), Decline> {
        if self == planned { Ok(()) } else { Err(Decline::Mode) }
    }

    /// The walk's target paths and targets are drawn with no mode up, the drill included.
    pub fn annotations(self) -> bool {
        !(self.zone_wizard || self.edge_wizard || self.record_wizard || self.trace || self.drill)
    }

    /// The active practice layout owns these modes and any input-driven target editor pictures.
    pub fn plan(self, active: bool, editor: bool) -> Option<(Self, bool)> {
        active.then_some((self, editor))
    }
}

/// Where a HUD pass gets the drill's marks. The walk asks the drill (`Read`; `look` reads it under the drill's own lock)
/// and its plan keeps what it drew; the late step has only that copy (`Planned`, `None` when the walk saw no drill).
#[derive(Clone, Copy, Debug)]
pub enum DrillMarks<L> {
    Read { running: fn() -> bool, look: fn(bool) -> L },
    Planned(Option<L>),
}

impl<L> DrillMarks<L> {
    /// Whether this pass draws the drill.
    pub fn runs(&self) -> bool {
        match self {
            Self::Read { running, .. } => running(),
            Self::Planned(planned) => planned.is_some(),
        }
    }

    /// The drill's marks for a layout that is `active` or not.
    pub fn looks(self, active: bool) -> Option<L> {
        match self {
            Self::Read { look, .. } => Some(look(active)),
            Self::Planned(planned) => planned,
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
    /// Only a truly axis-aligned fighter plane admits rectangular world-space cuts.
    pub fn flat_axes(&self) -> Option<([f32; 2], [f32; 2])> {
        let [x,y,_,o] = self.columns;
        if x[1] != 0. || y[0] != 0. || x[3] != 0. || y[3] != 0. || o[3] == 0. { return None; }
        let scale = [x[0],y[1]].map(|v| v/o[3]);
        let canvas = super::hitbox_orbs::CANVAS_HALF;
        let s = [scale[0]*canvas[0],scale[1]*canvas[1]];
        (s[0]>0. && s[1]>0.).then_some((s,[o[0]/o[3]*canvas[0],o[1]/o[3]*canvas[1]]))
    }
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

/// FNV-1a over code bytes: the pin below was taken from the owned 13.0.5 ELF
/// (`artifacts/phase23/v055/lesslag-coop/scripts/words.py`).
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// The ported path of `main+0x1341280` (view and projection loads through the two stores).
pub const PROJECTION_CODE: (usize, usize, u64) = (0x134_1380, 0x134_1654, 0xb643_d3a3_8574_8c3a);
/// The camera words the port reads (offsets from `.text`; the blocks are 16 bytes each).
pub const VIEW_HOLDER: usize = 0x533_7ce8;
pub const VIEW_FIELD: usize = 0x490;
pub const PROJECTION_HOLDER: usize = 0x533_75a8;
pub const CAMERA_OVERRIDE_FLAG: usize = 0xd8;
pub const CAMERA_OVERRIDE: usize = 0xe0;
pub const CAMERA_DEFAULT: usize = 0x533_4060;
pub const PROJECTION_COLUMNS: usize = 0x290;

/// The pinned projection matches `read` (`read(offset, out)` fills `out` from `.text + offset`).
pub fn code_matches(read: impl FnOnce(usize, &mut [u8])) -> bool {
    let (start, end, digest) = PROJECTION_CODE;
    let mut bytes = [0u8; 0x2d4];
    read(start, &mut bytes[..end - start]);
    fnv1a64(&bytes[..end - start]) == digest
}

#[cfg(test)]
mod tests {
    lib_unit_tests! {
    use super::*;

    /// One frame: the plan the walk left is begun once, finished once with the frame that began it, and never reused.
    #[test]
    fn late_hud_gate_pairs_begin_with_late_or_cancel() {
        let mut gate = Gate::NEW;
        let unused = || -> Option<u32> { panic!("read camera without a plan") };
        assert_eq!(gate.begin(6, unused), Count::Unplanned);
        gate.plan(3);
        assert_eq!(gate.begin(7, || Some(101)), Count::Accepted);
        assert_eq!(gate.begin(7, unused), Count::Unplanned, "a plan begins one frame");
        assert_eq!(gate.late(8), None, "another frame's late is refused");
        gate.plan(4);
        assert_eq!(gate.late(7), None, "a new walk drops the frame begun before it");
        assert_eq!(gate.begin(8, || Some(102)), Count::Accepted);
        gate.cancel(7);
        assert_eq!(gate.late(8), Some((4, 102)), "another frame's cancel leaves the camera with its plan");
        assert_eq!(gate.late(8), None, "finished once");
        gate.plan(5);
        assert_eq!(gate.begin(9, || Some(103)), Count::Accepted);
        gate.cancel(9);
        assert_eq!(gate.late(9), None, "cancelled");
        gate.plan(6);
        gate.unplan();
        assert_eq!(gate.begin(10, unused), Count::Unplanned, "a walk that cannot be redrawn leaves no plan");
        gate.plan(7);
        assert_eq!(gate.begin(11, || None), Count::Stale);
        assert_eq!(gate.late(11), None);
    }

    #[test]
    fn consecutive_begins_publish_each_hold_then_expire() {
        let request = SampleRequest::empty();
        let mut gate = Gate::NEW;
        gate.begin(70, || None);
        let mut published = Vec::new();
        for seq in 1..=6 {
            let frame = 70 + u64::from(seq);
            gate.plan(seq);
            let early = seq % 2 == 0;
            let tick = 900 + u64::from(seq); // phase-8 clock, independent of Deluxe's scene clock
            if early && request.requested(tick) { published.push(frame); }
            assert_eq!(gate.begin(frame, || Some(())), Count::Accepted);
            request.renew(tick); // use the walk's tick even if phase 8 has already completed
            if !early && request.requested(tick) { published.push(frame); }
        }
        assert_eq!(published, [71, 72, 73, 74, 75, 76], "a hold can precede its frame's Draw job");
        assert!(request.requested(907)); // the hold need not know yet whether Draw will run
        assert!(!request.requested(908)); // no begin for 907; no late or cancel needed
    }

    #[test]
    fn abandoned_begin_cannot_subscribe_future_samples() {
        let request = SampleRequest::empty();
        assert!(!request.requested(0));
        request.renew(12);
        assert!(request.requested(12) && request.requested(13));
        assert!(!request.requested(14) && !request.requested((1 << 32) + 12));
        request.renew(19);
        assert!(!request.requested(18) && request.requested(19));
    }

    #[test]
    fn late_hud_reactivation_does_not_consume_a_plan_from_before_vanilla() {
        let mut gate = Gate::NEW;
        gate.begin(70, || None);
        gate.plan(4);
        // The walk fulfilled 70's request; Deluxe did not call on Vanilla frames 71 and 72.
        assert_eq!(gate.begin(73, || panic!("stale plan took a camera")), Count::Unplanned);
        gate.plan(5);
        assert_eq!(gate.begin(74, || Some(42)), Count::Accepted);
        assert_eq!(gate.late(73), None);
        assert_eq!(gate.late(74), Some((5, 42)));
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

    #[test]
    fn lesslag_modes_keeps_the_v056_pair_contract() {
        assert_eq!(env!("CARGO_PKG_VERSION"), "0.5.10");
        assert_eq!(SYMBOL, b"trainingrooms_late_hud_v1\0");
        let mut gate = Gate::NEW;
        gate.begin(10, || None);
        gate.plan(17);
        assert_eq!(gate.begin(11, || Some(4)), Count::Accepted);
        assert_eq!(gate.begun_seq(), Some(17));
        gate.cancel(11);
        assert_eq!(gate.begun_seq(), None);
        assert_eq!(gate.late(11), None);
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

    /// A practice layout can plan each setup picture. This must not turn on the walk's ordinary target
    /// annotations under a wizard, trace review or Tech, or let an inactive layout claim a frame.
    #[test]
    fn late_hud_setup_modes_plan_without_changing_walk_annotations() {
        let idle = Modes::default();
        // (screen, modes, editor visible, walk draws ordinary target annotations)
        let rows = [
            ("zone", Modes { zone_wizard: true, ..idle }, false, false),
            ("edge", Modes { edge_wizard: true, ..idle }, false, false),
            ("record", Modes { record_wizard: true, ..idle }, false, false),
            ("trace", Modes { trace: true, ..idle }, false, false),
            ("target editor", idle, true, true),
            ("ordinary practice", idle, false, true),
        ];
        for (screen, modes, editor, annotations) in rows {
            for drill in [false, true] {
                let modes = Modes { drill, ..modes };
                assert_eq!(modes.annotations(), annotations && !drill, "{screen}: changed walk");
                assert!(modes.plan(false, editor).is_none(), "{screen}: inactive layout");
                let (planned, planned_editor) = modes.plan(true, editor).expect("active layout left no plan");
                assert_eq!(planned_editor, editor, "{screen}: editor picture source changed");
                assert_eq!(modes.late(planned), Ok(()), "{screen}: declined begun frame");
                let changed = Modes { trace: !modes.trace, ..modes };
                assert_eq!(changed.late(planned), Err(Decline::Mode), "{screen}: redrew another screen's panes");
            }
        }
    }

    /// The walk asks the drill whether it runs and for its marks (its answer for an inactive layout included); the late
    /// step answers from the plan's copy, which holds no way to ask the drill.
    #[test]
    fn late_hud_drill_marks_are_read_by_the_walk_and_planned_for_the_late_step() {
        let walk = DrillMarks::Read { running: || true, look: |active| if active { 7 } else { 0 } };
        assert!(walk.runs());
        assert_eq!(walk.looks(true), Some(7));
        assert_eq!(walk.looks(false), Some(0));
        let stopped = DrillMarks::Read { running: || false, look: |_| -> u8 { panic!("asked for marks") } };
        assert!(!stopped.runs());
        let planned = DrillMarks::Planned(Some(7));
        assert!(planned.runs());
        assert_eq!(planned.looks(true), Some(7));
        let none = DrillMarks::<u8>::Planned(None);
        assert!(!none.runs());
        assert_eq!(none.looks(true), None);
    }

    /// The pin rejects other code and covers the ported range.
    #[test]
    fn late_hud_code_pins_reject_a_changed_byte() {
        assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
        let zero = |_: usize, out: &mut [u8]| out.fill(0);
        assert!(!code_matches(zero));
        let (start, end, _) = PROJECTION_CODE;
        assert_eq!(end - start, 0x2d4);
    }
    }
}
