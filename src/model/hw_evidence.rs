//! Bounded first-seen checkpoints for native Training.
use crate::model::fighter_choices::COSTUME_ROWS;
use core::fmt;
use core::sync::atomic::{AtomicU32, AtomicU8, Ordering::SeqCst};

const DIMENSIONS: (usize, usize) = {
    let (mut row, mut kind_bound, mut count) = (0, 0, 0);
    while row < COSTUME_ROWS.len() {
        let item = &COSTUME_ROWS[row];
        let end = item.kind as usize + 1;
        if end > kind_bound { kind_bound = end; }
        count += item.groups.len();
        row += 1;
    }
    assert!(kind_bound <= 256 && count <= 256);
    (kind_bound, count)
};
const OPTIONS: usize = DIMENSIONS.1;
const FORMS: usize = OPTIONS * 2;
const SPENT: u8 = u8::MAX;
const MAP: ([(u8, u8); DIMENSIONS.0], [u8; OPTIONS]) = {
    let (mut rows, mut kinds) = ([(0, 0); DIMENSIONS.0], [0; OPTIONS]);
    let (mut row, mut base) = (0, 0);
    while row < COSTUME_ROWS.len() {
        let item = &COSTUME_ROWS[row];
        let len = item.groups.len();
        rows[item.kind as usize] = (base as u8, len as u8);
        let end = base + len;
        while base < end {
            kinds[base] = item.kind as u8;
            base += 1;
        }
        row += 1;
    }
    (rows, kinds)
};

pub(crate) const fn native(initialized: bool, melee: u8, mode: u32) -> bool {
    initialized && melee == 0x20 && mode == 0x04040000
}

#[derive(Clone, Copy)]
pub(crate) enum BttPath { Preview, AnyBreak, SelectedBreak }

pub(crate) struct Slots {
    bytes: [AtomicU8; FORMS + 4],
    epoch: AtomicU32,
    // Layout and scoring callbacks can straddle a scene transition. Each
    // pending BTT receipt therefore carries the epoch from its own callback.
    btt: [AtomicU32; 3],
}

impl Slots {
    pub(crate) const fn new() -> Self {
        Self { bytes: [const { AtomicU8::new(0) }; FORMS + 4], epoch: AtomicU32::new(0), btt: [const { AtomicU32::new(0) }; 3] }
    }

    pub(crate) fn form(&self, offline: bool, cpu: bool, kind: u32, group: usize, from: u8, costume: u8) {
        let Some(&(base, count)) = MAP.0.get(kind as usize) else { return };
        if offline && group < usize::from(count) && from < 8 && costume < 8 {
            self.put(2 * (usize::from(base) + group) + usize::from(cpu), (from << 3) | costume);
        }
    }

    pub(crate) fn refresh(&self, offline: bool, cpu: bool, costume: u8, solo: bool) {
        if offline && (4..8).contains(&costume) {
            self.put(FORMS + 2 * usize::from(cpu) + usize::from(solo), costume);
        }
    }

    pub(crate) fn scene_epoch(&self) -> u32 { self.epoch.load(SeqCst) }

    pub(crate) fn btt(&self, offline: bool, epoch: u32, path: BttPath) {
        if offline && epoch & 1 == 0 && self.scene_epoch() == epoch {
            let _ = self.btt[path as usize].compare_exchange(0, epoch | 1, SeqCst, SeqCst);
        }
    }

    fn put(&self, index: usize, payload: u8) {
        let _ = self.bytes[index].compare_exchange(0, payload + 1, SeqCst, SeqCst);
    }

    /// The game callback serializes this transition with palette and refresh producers.
    pub(crate) fn exit(&self) {
        self.epoch.fetch_add(1, SeqCst);
        for slot in &self.bytes {
            if slot.load(SeqCst) != 0 { slot.store(SPENT, SeqCst); }
        }
        self.epoch.fetch_add(1, SeqCst);
    }

    pub(crate) fn drain(&self, is_offline: impl Fn() -> bool, mut emit: impl FnMut(Receipt)) {
        for (index, slot) in self.bytes.iter().enumerate() {
            let epoch = self.epoch.load(SeqCst);
            let value = slot.load(SeqCst);
            if value == 0 || value == SPENT || epoch & 1 != 0 || self.epoch.load(SeqCst) != epoch {
                continue;
            }
            // Consume on a lost write or unknown scope too. An exit retires this exact sample.
            if slot.compare_exchange(value, SPENT, SeqCst, SeqCst).is_ok()
                && is_offline()
                && self.epoch.load(SeqCst) == epoch
            {
                emit(Receipt(index, value - 1));
            }
        }
        for (index, slot) in self.btt.iter().enumerate() {
            let tag = slot.load(SeqCst);
            // A pending tag is odd. Two is the permanent consumed value.
            if tag & 1 != 0 && slot.compare_exchange(tag, 2, SeqCst, SeqCst).is_ok()
                && is_offline() && self.scene_epoch() == tag - 1
            {
                emit(Receipt(FORMS + 4 + index, 0));
            }
        }
    }
}

pub(crate) struct Receipt(usize, u8);
impl Receipt {
    pub(crate) fn at<'a>(&'a self, ms: u64, build: &'a str) -> impl fmt::Display + 'a {
        Line(self, ms, build)
    }
}

struct Line<'a>(&'a Receipt, u64, &'a str);
/// Offline first-seen evidence. Single-spaced ASCII, writer uptime in decimal, footer build verbatim.
/// `<ms> hw=1 path=form.palette build=<tag> role=<p1|cpu> kind=XX costume=XX from=XX`
/// `<ms> hw=1 path=ic.refresh build=<tag> role=<p1|cpu> costume=XX target=<solo|pair>`
/// `<ms> hw=1 path=btt.path_preview build=<tag>`
/// `<ms> hw=1 path=btt.path_break build=<tag> rule=<any|selected>`
/// XX is lower-case two-digit hex. The event writer adds the terminal LF.
impl fmt::Display for Line<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self(&Receipt(index, payload), ms, build) = *self;
        if index < FORMS {
            let (role, kind) = (role(index & 1), MAP.1[index / 2]);
            write!(f, "{ms} hw=1 path=form.palette build={build} role={role} kind={kind:02x} costume={:02x} from={:02x}", payload & 7, payload >> 3)
        } else if index < FORMS + 4 {
            let role = role((index - FORMS) / 2);
            let target = if index & 1 == 1 { "solo" } else { "pair" };
            write!(f, "{ms} hw=1 path=ic.refresh build={build} role={role} costume={payload:02x} target={target}")
        } else if index == FORMS + 4 {
            write!(f, "{ms} hw=1 path=btt.path_preview build={build}")
        } else {
            let rule = if index == FORMS + 5 { "any" } else { "selected" };
            write!(f, "{ms} hw=1 path=btt.path_break build={build} rule={rule}")
        }
    }
}

fn role(cpu: usize) -> &'static str {
    if cpu == 0 { "p1" } else { "cpu" }
}

#[cfg(test)]
#[path = "hw_evidence_tests.rs"]
mod tests;
