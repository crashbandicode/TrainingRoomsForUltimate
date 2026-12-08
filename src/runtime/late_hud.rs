//! The Less Lag late HUD step (`model::late_hud`): the export Online Deluxe looks up, the bracket the UI walk opens
//! around a practice layout's regular pass, the camera snapshot and the holder's second Calculate. Nothing runs until a
//! caller's first `begin` arms it; before that each holder's pass pays one relaxed load. Every entry takes its locks with
//! `try_lock` and counts what it declines (the bridge snapshot's `late_hud` line).

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, AtomicUsize, Ordering};

use hos_lock::Mutex;
use skyline::nn::ui2d::Layout;

use crate::model::hitbox_orbs::SCREEN_HALF_DEFAULT;
use crate::model::late_hud::{self as m, Camera, Count, Decline, Gate, LateHudV1};
use crate::runtime::features::hitbox;
use crate::runtime::game::{self, natives};
use crate::runtime::ui::{registry, tick};

static TABLE: LateHudV1 = LateHudV1 {
    size: core::mem::size_of::<LateHudV1>() as u32,
    version: m::VERSION,
    begin,
    late,
    cancel,
};

#[no_mangle]
pub extern "C" fn trainingrooms_late_hud_v1() -> *const LateHudV1 {
    &TABLE
}

/// A caller began a frame with matching code: the walk brackets practice passes from now on.
static ARMED: AtomicBool = AtomicBool::new(false);
/// The code pins (`m::code_matches`): 0 not read yet, 1 matched, 2 refused for the boot.
static CODE: AtomicU8 = AtomicU8::new(0);
static COUNTS: [AtomicU32; m::COUNTS] = [const { AtomicU32::new(0) }; m::COUNTS];
/// The practice pass open on the UI walk's thread, and the last pass number handed out.
static OPEN_LAYOUT: AtomicUsize = AtomicUsize::new(0);
static OPEN_SEQ: AtomicU32 = AtomicU32::new(0);
static NEXT_SEQ: AtomicU32 = AtomicU32::new(0);

struct State {
    gate: Gate,
    holder: usize,
    layout: usize,
    camera: Option<Camera>,
}

static STATE: Mutex<State> = Mutex::new(State { gate: Gate::NEW, holder: 0, layout: 0, camera: None });

pub(crate) fn count(count: Count) {
    COUNTS[count as usize].fetch_add(1, Ordering::Relaxed);
}

/// The bridge's `late_hud` line, once a caller has called `begin`.
pub(crate) fn write_bridge(out: &mut String) {
    if COUNTS[Count::Begin as usize].load(Ordering::Relaxed) == 0 {
        return;
    }
    let counts = core::array::from_fn(|i| COUNTS[i].load(Ordering::Relaxed));
    m::write_counts(CODE.load(Ordering::Relaxed) == 1, counts, out);
}

/// One practice layout's regular pass, open between `open_pass` and `close_pass`.
pub(crate) struct Pass {
    seq: u32,
    holder: usize,
    layout: usize,
}

/// The UI walk is about to tick `holder`'s `layout`: a pass number for its practice layouts once armed.
///
/// # Safety
/// The regular pass's hook on the UI walk's thread, with the live holder and its layout.
pub(crate) unsafe fn open_pass(holder: *const u8, layout: *mut Layout) -> Option<Pass> {
    if !ARMED.load(Ordering::Relaxed) {
        return None;
    }
    let name = registry::layout_name(layout)?;
    if name != b"info_training" && name != b"info_waiting" {
        return None;
    }
    let seq = NEXT_SEQ.fetch_add(1, Ordering::Relaxed).wrapping_add(1).max(1);
    OPEN_LAYOUT.store(layout as usize, Ordering::Relaxed);
    OPEN_SEQ.store(seq, Ordering::Relaxed);
    Some(Pass { seq, holder: holder as usize, layout: layout as usize })
}

/// The open pass's number for `layout`, read by the HUD draws inside it.
pub(crate) fn pass_seq(layout: usize) -> Option<u32> {
    if !ARMED.load(Ordering::Relaxed) || OPEN_LAYOUT.load(Ordering::Relaxed) != layout {
        return None;
    }
    Some(OPEN_SEQ.load(Ordering::Relaxed)).filter(|&seq| seq != 0)
}

/// The pass ended: plan its frame for `begin` when its draws left a plan, else none.
pub(crate) fn close_pass(pass: Option<Pass>) {
    let Some(pass) = pass else { return };
    OPEN_LAYOUT.store(0, Ordering::Relaxed);
    OPEN_SEQ.store(0, Ordering::Relaxed);
    let planned = hitbox::late_planned(pass.seq);
    let Some(mut state) = STATE.try_lock() else {
        count(Count::Busy);
        return;
    };
    if planned {
        state.gate.plan(pass.seq);
        state.holder = pass.holder;
        state.layout = pass.layout;
    } else {
        state.gate.unplan();
    }
}

fn code_matches() -> bool {
    match CODE.load(Ordering::Relaxed) {
        1 => true,
        2 => false,
        _ => {
            let text = game::text_base();
            // SAFETY: the pinned ranges lie inside the game's mapped, readable .text.
            let matched = m::code_matches(|at, out| unsafe {
                core::ptr::copy_nonoverlapping((text + at) as *const u8, out.as_mut_ptr(), out.len());
            });
            CODE.store(if matched { 1 } else { 2 }, Ordering::Relaxed);
            matched
        }
    }
}

/// The camera `main+0x1341280` projects with (its flag false), read before the scene update moves it.
unsafe fn camera() -> Option<Camera> {
    let text = game::text_base();
    let word = |at: usize| *(at as *const usize);
    let block = |object: usize| match object {
        0 => None,
        _ if word(object + m::CAMERA_OVERRIDE_FLAG) != 0 => Some(word(object + m::CAMERA_OVERRIDE)).filter(|&at| at != 0),
        _ => Some(text + m::CAMERA_DEFAULT),
    };
    let views = word(text + m::VIEW_HOLDER);
    if views == 0 {
        return None;
    }
    let view = block(word(views + m::VIEW_FIELD))?;
    let projection = block(word(text + m::PROJECTION_HOLDER))?;
    let columns = |at: usize| core::ptr::read_unaligned(at as *const [[f32; 4]; 4]);
    let words = natives::screen_size_words()?;
    Some(Camera::new(columns(view), columns(projection + m::PROJECTION_COLUMNS), words, SCREEN_HALF_DEFAULT))
}

/// Deluxe's Draw job, before the Training pass is drawn.
unsafe extern "C" fn begin(frame: u64) -> u32 {
    count(Count::Begin);
    if !code_matches() {
        return 0;
    }
    ARMED.store(true, Ordering::Relaxed);
    let Some(mut state) = STATE.try_lock() else {
        count(Count::Busy);
        return 0;
    };
    if state.gate.begin(frame).is_none() {
        count(Count::Unplanned);
        return 0;
    }
    state.camera = crate::runtime::scene::current().and_then(|_| camera());
    if state.camera.is_none() {
        state.gate.cancel(frame);
        count(Count::Stale);
        return 0;
    }
    count(Count::Accepted);
    1
}

/// Deluxe's main thread after the relocated fighter work, before it draws and closes the Training pass.
unsafe extern "C" fn late(frame: u64) -> u32 {
    let begun = match STATE.try_lock() {
        None => Err(Decline::Busy),
        Some(mut state) => match (state.gate.late(frame), state.camera.take()) {
            (Some(seq), Some(camera)) => Ok((seq, state.holder, state.layout, camera)),
            _ => Err(Decline::Stale),
        },
    };
    match begun.and_then(|(seq, holder, layout, camera)| redraw(seq, holder as *const u8, layout as *mut Layout, &camera)) {
        Ok(()) => {
            count(Count::Drawn);
            1
        }
        Err(decline) => {
            count(decline.into());
            0
        }
    }
}

/// The begun frame is drawn without `late`.
unsafe extern "C" fn cancel(frame: u64) {
    if let Some(mut state) = STATE.try_lock() {
        state.gate.cancel(frame);
        state.camera = None;
    }
    count(Count::Cancelled);
}

/// Redraw pass `seq` on the holder's layout for the newest sample, then recalculate the holder into the buffer the walk
/// filled for this frame.
unsafe fn redraw(seq: u32, holder: *const u8, layout: *mut Layout, camera: &Camera) -> Result<(), Decline> {
    if !registry::kind_holders(m::TRAINING_KIND).contains(&holder) || registry::layout_of(holder) != Some(layout) {
        return Err(Decline::Stale);
    }
    hitbox::late_orbs(seq, layout as usize, camera)?;
    if let Err(decline) = tick::late_cue(seq, layout as usize, camera) {
        count(decline.into());
    }
    recalculate(holder, layout);
    Ok(())
}

/// The walk's own sequence for one holder (`main+0x375efa4..0x375efd0`) without its slot select: map the slot buffer the
/// walk selected, Calculate, unmap, finish. The animation step, the slot index and the buffer pointers stay as the walk
/// left them.
unsafe fn recalculate(holder: *const u8, layout: *mut Layout) {
    let text = game::text_base();
    let info = holder.add(m::HOLDER_DRAW_INFO) as *mut u8;
    let map: extern "C" fn(*mut u8, u32) = core::mem::transmute(text + m::MAP_BUFFER);
    let unmap: extern "C" fn(*mut u8) = core::mem::transmute(text + m::UNMAP_BUFFER);
    let finish: extern "C" fn(*mut u8, u32) = core::mem::transmute(text + m::FINISH_BUFFER);
    let vtable = *(layout as *const *const u8);
    let calculate: extern "C" fn(*mut Layout, *mut u8, u32) =
        core::mem::transmute(*(vtable.add(m::LAYOUT_CALCULATE_SLOT) as *const usize));
    map(info, 0);
    calculate(layout, info, 0);
    unmap(info);
    finish(info, 0);
}
