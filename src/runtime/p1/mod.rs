//! Package 6 CPU-as-P1 (Q11 fallback): the carried `cpu_pilot.rs` and the boot, frame, input and settings call-ins (the only code
//! here that is not carried). Everything the carried file names from outside is answered by the shared `runtime::compat` and the
//! declared roster and lobby facades. Switch only.
//!
//! The fallback runs only while the standalone CPU pilot plugin is ABSENT (decision Q11, the fork's handoff design): with the pilot
//! present, the external pilot retains ownership. The fallback uses the existing practice frame and input callbacks.

use smash::app::BattleObjectModuleAccessor;

use crate::model::guard::GuardOutcome;
use crate::model::input_delay::MappedInputs;
use crate::model::install_line::{SiteReport, Written};
use crate::model::settings::Snapshot;
use crate::model::sites::Feature;
use crate::model::sites_pkg6::SITES;
use crate::runtime::game::{self, natives};
use crate::runtime::ui::state::PILOT_PRESENT;

pub(crate) mod cpu_pilot;
mod transaction;
use crate::engine::seams::native_fields as field;

pub(crate) fn end_practice(owner: crate::runtime::scene::Session) { cpu_pilot::end_practice(owner); }

/// Number of rows of `sites_pkg6`.
pub(crate) const N: usize = SITES.len();

/// Compare every row of `sites_pkg6` (before anything is written): the fallback's, the roster cycle's and the diag probes'.
pub(crate) fn check() -> [GuardOutcome; N] {
    game::outcomes(&SITES)
}

/// Install the fallback when its prerequisites passed and the standalone pilot is absent. Returns whether the pilot's hook is
/// installed, why not (the install line's `reason=`), and the per-row install state.
pub(crate) fn install(found: &[GuardOutcome; N], prerequisites: bool) -> (bool, Option<&'static str>, [Written; N]) {
    let mut written = [Written::Skipped; N];
    for (slot, outcome) in written.iter_mut().zip(found) {
        if outcome.usable() {
            *slot = Written::Checked;
        }
    }
    if PILOT_PRESENT.load(std::sync::atomic::Ordering::Acquire) {
        return (false, Some("standalone_pilot_present"), written);
    }
    if !SITES.iter().zip(found).filter(|(site, _)| site.feature == Feature::P1Cpu).all(|(_, f)| f.usable()) {
        return (false, Some("site_guard"), written);
    }
    if !prerequisites {
        return (false, Some("prerequisite_feature"), written);
    }
    cpu_pilot::init();
    if cpu_pilot::installed() {
        (true, None, written)
    } else {
        (false, Some("seam_gate"), written)
    }
}

/// The rows of `sites_pkg6` for the install line.
pub(crate) fn reports(found: &[GuardOutcome; N], written: &[Written; N]) -> [SiteReport; N] {
    std::array::from_fn(|i| SiteReport { site: SITES[i].name, found: found[i], written: written[i] })
}

/// The Q11 fallback rows' values, from every settings publish (`p1_cpu_control` On, `p1_cpu_level` 1..=9).
pub(crate) fn publish(snapshot: &Snapshot) {
    let enabled = snapshot.get("p1_cpu_control").is_some_and(|row| row.first().is_some_and(|v| *v != 0));
    let level = snapshot.get("p1_cpu_level").and_then(|row| row.iter().position(|v| *v != 0)).map(|index| (index + 1) as u8);
    cpu_pilot::menu_settings_changed(enabled, level);
}

/// The ordinary human P1 is never registered as an opponent CPU role. Capture its entry
/// incarnation and native body before stock, and resolve both again at each pilot actuator.
#[derive(Clone, Copy)]
pub(crate) struct PilotOwner {
    pub(super) session: crate::runtime::scene::Session,
    frame: crate::model::cpu::role::FrameReceipt,
    fighter: usize,
    accessor: usize,
    object: u32,
}

impl PilotOwner {
    pub(super) fn pilot_accessor(self) -> Option<usize> {
        let (at, object) = unsafe { player_body(self.session, self.frame, self.fighter)? };
        (at == self.accessor && object == self.object).then_some(at)
    }
}

unsafe fn player_body(session: crate::runtime::scene::Session, frame: crate::model::cpu::role::FrameReceipt,
    fighter: usize) -> Option<(usize, u32)> {
    let current = || crate::runtime::scene::receipt() == Some(session) && crate::runtime::features::cpu::pilot_player_frame(frame);
    if !current() { return None; }
    let entry = natives::fighter_entry(0);
    if entry == 0 || !current() || natives::entry_active_body(entry) != fighter { return None; }
    let at = natives::fighter_accessor(fighter);
    (at != 0).then(|| (at, natives::battle_object_id(at)))
}

pub(crate) unsafe fn incoming(fighter: usize, issuing: Option<(crate::runtime::scene::Session, crate::model::cpu::role::FrameReceipt)>) -> Option<PilotOwner> {
    if !cpu_pilot::installed() || fighter == 0 { return None; }
    let (session, frame) = issuing?;
    let (accessor, object) = player_body(session, frame, fighter)?;
    Some(PilotOwner { session, frame, fighter, accessor, object })
}

/// Run only the P1 whose native fighter frame entered the original callback.
pub(crate) unsafe fn frame(incoming: Option<PilotOwner>) {
    if !cpu_pilot::installed() { return; }
    let Some(owner) = incoming else { return };
    if let Some(accessor) = owner.pilot_accessor() {
        cpu_pilot::on_frame(owner, &mut *(accessor as *mut BattleObjectModuleAccessor));
    }
}

/// The pilot's file work (its request.json read and its receipts), on the heartbeat thread: never in a hook.
pub(crate) fn service() {
    cpu_pilot::service();
}

/// P1's mapped input record after the delay: the pilot writes its pad here.
///
/// # Safety
/// `out` is the 8-byte record the game wrote for `slot`.
pub(crate) unsafe fn input(slot: i32, out: *mut MappedInputs, origin: crate::runtime::scene::Session) {
    if cpu_pilot::installed() {
        cpu_pilot::input(slot, out.cast(), origin);
    }
}