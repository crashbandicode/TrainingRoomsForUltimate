//! K15 root fix, native side of `swap_model::copy_packages`. This is the only caller of the Kirby
//! copy package acquirer `0x17efb40` and its release `0x17f0290` outside native's own load
//! completion and construction tails.
//!
//! Per role, the bank holds what native's completion would take for every member set the bank may
//! register (the attached window and each group with bodies or keys) against the live roster, and
//! what the attached window needs against its stored `R+0xb0` roster. Each holding is released with
//! the identical roster bytes, member and costume. A registration is admitted only once G68's own readiness
//! (vtable `+0x30`, as `0x17eb140(G)` asks it) is true. No lock is held across a native call.
//!
//! Lines: `[CopyPkg] sync owner={} reason={} sets={:x?} acquired={} released={} held={} keys={:x?}`,
//! `[CopyPkg] loading owner={} keys={:x?}`, `[CopyPkg] forget owner={} held={} reason={}`.

use crate::engine::seams::native_fields as fields;
use crate::engine::compat::fixed::DebugIter;
use hos_lock::Mutex;
use crate::engine::swap::swap_model::copy_packages::{self as model, Acquisition, Holdings, PackageSets, empty_holdings};
use crate::engine::swap::swap_model::copy_registry::{Record, Roster, ENTRIES, SUBS};

macro_rules! trace {
    ($($arg:tt)*) => { crate::engine::compat::logging::diagnostic(format_args!($($arg)*)) };
}

const ACQUIRE: usize = 0x17efb40;
const RELEASE: usize = 0x17f0290;
/// `*(*(main+0x52b94f8))` is the fighter manager: `+0x20 + 8i` its entries (`0x17e5580–0x17e5594`).
const MANAGER_SLOT: usize = 0x52b94f8;
const OWNER_TABLE: usize = 0x5324680;
const G68_SLOT: usize = 0x68;
const REGION_WORD: usize = 0x523d00c;

static HELD: [Mutex<Holdings>; 2] = [Mutex::new(empty_holdings()), Mutex::new(empty_holdings())];

/// Both native routines consume the roster synchronously; callees receive only kind/costume
/// or a key, never its address. Keep the value receipt and reconstruct identical bytes for release.
/// Owned-ELF evidence: docs/provenance/pkg6-copy-roster-lifetime.md.
unsafe fn call(function: unsafe extern "C" fn(usize, *const u8, u32, u32), g68: usize, acquisition: &Acquisition) {
    let bytes = model::roster_bytes(&acquisition.roster);
    function(g68, bytes.as_ptr(), acquisition.member, acquisition.costume);
}

unsafe fn g68(base: usize) -> Option<usize> {
    fields::child(fields::child(base, OWNER_TABLE)?, G68_SLOT)
}

/// The roster `0x17e4f50` writes now: per manager slot `i`, `src = E_i+0x70` while
/// `E_i+0x5935 != 0 && E_i+0x591c <= 4`, else `E_i` (`0x17e5594–0x17e57a0`).
unsafe fn roster_now(base: usize) -> Roster {
    let mut roster = [Record::DEFAULT; ENTRIES];
    let Some(manager) = fields::child(base, MANAGER_SLOT).and_then(|slot| fields::child(slot, 0)) else { return roster; };
    for (i, record) in roster.iter_mut().enumerate() {
        let Some(entry) = fields::child(manager, 0x20 + i * 8) else { continue; };
        let staged = fields::read::<u8>(entry, 0x5935).unwrap_or(0) != 0 && fields::read::<u8>(entry, 0x591c).unwrap_or(u8::MAX) <= 4;
        let src = if staged { entry + 0x70 } else { entry };
        let kinds: [u32; SUBS] = std::array::from_fn(|j| fields::read::<u32>(src, 0x18 + 4 * j).unwrap_or(u32::MAX));
        *record = Record { entry: fields::read::<i32>(entry, 0xe0).unwrap_or(-1), kinds,
            costume: u32::from(fields::read::<u8>(src, 0x41).unwrap_or(0)) };
    }
    roster
}

/// What the bank should hold for `sets` (the window and every group with bodies or keys).
unsafe fn wanted(base: usize, owner: u32, r: usize, sets: &PackageSets) -> Holdings {
    let roster = roster_now(base);
    let costume = fields::read::<u32>(r, 0x64).unwrap_or(0);
    let region = fields::read::<u32>(base, REGION_WORD).unwrap_or(0);
    let stored = if sets.is_empty() { None } else {
        fields::read::<[u8; model::ROSTER_BYTES]>(r, 0xb0).map(|bytes| model::roster_from_bytes(&bytes))
    };
    model::wanted_holdings(&roster, stored.as_ref(), owner, sets, costume, region)
}

/// Bring the role's holdings to `sets`. Acquisitions come first, then releases, so a key two sets
/// share never drops to zero in between. Returns whether anything changed.
///
/// # Safety
/// `base` is the main image base; if `sets` is nonempty, `r` is the role's proved resource owner
/// in this callback. The alias proof supplies mapped readability and lifetime; checked field reads
/// reject only structural errors. No bank lock is held.
pub(crate) unsafe fn sync(base: usize, role: usize, owner: u32, r: usize, sets: &PackageSets, reason: &str) -> bool {
    let Some(g68) = g68(base) else { return false; };
    let wanted = wanted(base, owner, r, sets);
    let plan = {
        let held = HELD[role].lock();
        model::sync_bounded(&held, &wanted)
    };
    if plan.acquire.is_empty() && plan.release.is_empty() { return false; }
    let acquire: unsafe extern "C" fn(usize, *const u8, u32, u32) = std::mem::transmute(base + ACQUIRE);
    let release: unsafe extern "C" fn(usize, *const u8, u32, u32) = std::mem::transmute(base + RELEASE);
    for acquisition in plan.acquire.iter() {
        call(acquire, g68, acquisition);
    }
    // New packages load from now: an editor switch in flight is not settled until they are resident (F5).
    if !plan.acquire.is_empty() { super::roster_requests::copies_acquired(); }
    let released = {
        let mut held = HELD[role].lock();
        let mut released = empty_holdings();
        for index in plan.release.iter() { assert!(released.push(held.remove(*index))); }
        released
    };
    for gone in released.iter() {
        call(release, g68, gone);
    }
    {
        let mut held = HELD[role].lock();
        let added = plan.acquire.len();
        for acquisition in plan.acquire.iter() { assert!(held.push(*acquisition)); }
        trace!("[CopyPkg] sync owner={} reason={} sets={:x?} acquired={} released={} held={}", owner, reason, &**sets, added,
            released.len(), held.len());
        trace!("[CopyPkg] held owner={} acquisitions={} keys={:x?}", owner, held.len(),
            DebugIter(model::referenced_keys(held.iter().copied())));
    }
    true
}

/// The role's bank holds a package that is still loading: G68's own readiness (vtable `+0x30`).
/// False when the bank holds nothing.
///
/// # Safety
/// As for [`sync`].
pub(crate) unsafe fn loading(base: usize, role: usize) -> bool {
    if HELD[role].lock().is_empty() { return false; }
    let Some(g68) = g68(base) else { return true; };
    let Some(ready) = fields::child(g68, 0).and_then(|vtable| fields::read::<usize>(vtable, 0x30)).filter(|f| *f != 0) else { return true; };
    let ready: unsafe extern "C" fn(usize) -> bool = std::mem::transmute(ready);
    !ready(g68)
}

/// Sync for `sets`, then whether every package the bank holds is resident ([`loading`]).
///
/// # Safety
/// As for [`sync`].
pub(crate) unsafe fn admit(base: usize, role: usize, owner: u32, r: usize, sets: &PackageSets) -> bool {
    sync(base, role, owner, r, sets, "admission");
    let resident = !loading(base, role);
    if !resident {
        let held = HELD[role].lock();
        trace!("[CopyPkg] loading owner={} keys={:x?}", owner, DebugIter(model::referenced_keys(held.iter().copied())));
    }
    resident
}

/// Drop the role's holdings without native calls: the scene is ending and its loop resets every
/// holder, G68 included (`0x134efb4`, FEASIBILITY §4.2).
pub(crate) fn forget(role: usize, owner: u32, reason: &str) {
    let mut held = HELD[role].lock();
    if !held.is_empty() {
        trace!("[CopyPkg] forget owner={} held={} reason={}", owner, held.len(), reason);
        held.clear();
    }
}
