//! Process-memory admission of extra groups (GS-PANIC root fix, C116.1;
//! `D175/refactor/gs-panic-pool14/PROGRESS.md`).
//!
//! FACTs (13.0.5 ELF `0789f0a4…`, Eden s19/s21 crash logs):
//! - The game's heap `0x392e290` (freed by `0x392eb40`) grows through the page provider `0x37c9600`, which commits
//!   64 KiB pages of a reserved region (`*(main+0x593d430)`, here `0x1180000000`) with
//!   `nn::os::AllocateMemoryPages` (`0x37ca664`) and calls `abort()` at `0x37ca688` when the kernel refuses
//!   (s19/s21: `AllocateMemoryPages(0x123ACB0000|0x123FF20000, 0x50000)`, `nnosBreak`, Userspace PANIC).
//! - The kernel refuses when the process charge (svcGetInfo id 7) would pass the process budget (id 6),
//!   3,444,572,160 bytes (3285 MiB) in every sample of both runs. `headroom` (id 6 − id 7) is that margin.
//! - A group spends it in two phases seconds apart: its prefetch (the resource owner's file loads) and its build at
//!   the request (`0x658af0`; each body's init creates its article models: `0x6081f8 → 0x3a7320 → … → 0x3a6408 →
//!   0x33a0974 0x17def20 → 0x35c2e50 → … → 0x392e290`). Measured costs range 3–147 MiB (prefetch) and 0–98 MiB
//!   (build) per kind ([`super::memory_table`]); Game & Watch builds 80–98 MiB alone.
//!
//! The rule before this module admitted a group when the current headroom covered 96 MiB per body of that group
//! only. A second group admitted between the first group's prefetch and its build was measured against headroom the
//! first group's build still needed, and 96 MiB is below several kinds' measured cost (Simon/Richter ≈ 100 MiB,
//! Game & Watch ≈ 151 MiB). Both crashes are that sequence (s21 L7770/L7804/L7889, s19 L9037/L9084/L9219).
//!
//! This module owns the accounting for **every fighter load the mod starts** (s30, `D175/refactor/gs-panic-pool14`
//! PROGRESS §10: a helper source slot's speculative Reload of Joker at 63 MiB headroom took the same `abort()`):
//! - a group's prefetch and build ([`group_cost`]), and a helper source load ([`helper_cost`]), cost what the logs
//!   measured for them;
//! - an admitted group holds its unspent part ([`outstanding`]) until it is built, failed or torn down; a helper load
//!   in flight holds its whole cost ([`helper_outstanding`]) until it settles;
//! - a discretionary load (a group prefetch, a speculative helper load or the helper owner created for one) starts
//!   only when the headroom minus what every other consumer still holds covers its whole cost, with a margin and a
//!   floor ([`admit`]). A refused group fails and is served canonically; a refused helper preload stays in the plan
//!   and is tried again later. A load a visible request waits for is not refused here; it holds its cost while in
//!   flight so the discretionary ones wait for it.
//! - The Kirby copy packages (`swap_native::copy_packages`) are acquired only for the sets of the window and of
//!   groups that hold keys or bodies, in the tick an admitted group's prefetch starts: they are part of that group's
//!   prefetch, inside its admission and its measured cost.

use super::memory_table::{
    DEFAULT_BUILD, DEFAULT_PREFETCH, HELPER_COSTS, KIND_COSTS, SET_COSTS,
};
use super::GroupState;

pub const MIB: u64 = 1 << 20;
/// Every estimate is raised by `1/MARGIN_DIVISOR` (12.5 %). Leave-one-out over the 2,653 usable observations of the
/// regenerated table (`gs-panic-pool14/re/margin_loo.py`): no prefetch (663 checked) or build (590) observation
/// exceeds the largest of its key's other observations by more than this margin plus [`FLOOR`].
pub const MARGIN_DIVISOR: u64 = 8;
/// Headroom left after an admitted group's prefetch and build, for the request's own allocations around the build
/// (HUD, effects, the swap's bookkeeping).
pub const FLOOR: u64 = 16 * MIB;

/// A group's charge to the process budget, per phase.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GroupCost {
    /// Committed by the prefetch (the resource owner's loads).
    pub prefetch: u64,
    /// Committed by the build at the request (the bodies and their article models).
    pub build: u64,
}

impl GroupCost {
    pub fn total(self) -> u64 {
        self.prefetch.saturating_add(self.build)
    }
}

/// `bytes` raised by the margin.
pub fn with_margin(bytes: u64) -> u64 {
    bytes.saturating_add(bytes.div_ceil(MARGIN_DIVISOR))
}

/// One kind's measured cost; a phase never measured for the kind takes the largest estimate of that phase.
pub fn kind_cost(kind: u32) -> GroupCost {
    let (prefetch, build) = KIND_COSTS.iter().find(|(k, ..)| *k == kind).map_or((0, 0), |(_, p, b)| (*p, *b));
    GroupCost {
        prefetch: if prefetch == 0 { DEFAULT_PREFETCH } else { prefetch },
        build: if build == 0 { DEFAULT_BUILD } else { build },
    }
}

/// A group's cost: per phase, the measured cost of exactly this member set when the logs have it at least twice,
/// otherwise the larger of a single set observation and the sum of its members' costs (each an upper bound,
/// [`super::memory_table`]). One observation of a set is not a spread: gsp6 #295 built `[12,13,14]` for 33.1 MB
/// where the only earlier observation had been 17.9 MB.
pub fn group_cost(kinds: &[u32]) -> GroupCost {
    let summed = kinds.iter().fold(GroupCost::default(), |sum, kind| {
        let cost = kind_cost(*kind);
        GroupCost { prefetch: sum.prefetch.saturating_add(cost.prefetch), build: sum.build.saturating_add(cost.build) }
    });
    if !(2..=3).contains(&kinds.len()) {
        return summed;
    }
    let mut key = [u32::MAX; 3];
    key[..kinds.len()].copy_from_slice(kinds);
    key[..kinds.len()].sort_unstable();
    let phase = |measured: u64, observations: u16, sum: u64| match observations {
        0 => sum,
        1 => measured.max(sum),
        _ => measured,
    };
    match SET_COSTS.iter().find(|(set, ..)| *set == key) {
        Some((_, prefetch, build, prefetch_n, build_n)) => GroupCost {
            prefetch: phase(*prefetch, *prefetch_n, summed.prefetch),
            build: phase(*build, *build_n, summed.build),
        },
        None => summed,
    }
}

/// The bodies a helper source load of `kind` brings in: the native groups load whole (Pokémon Trainer
/// `[24,25,26]`, Pyra/Mythra `[5a,5b]`, Ice Climbers `[4b,4c]`; s30 L6171 `incoming=(3, [24, 25, 26] …)`).
pub fn helper_members(kind: u32) -> ([u32; 3], usize) {
    match kind {
        0x24..=0x26 => ([0x24, 0x25, 0x26], 3),
        0x5a | 0x5b => ([0x5a, 0x5b, u32::MAX], 2),
        0x4b => ([0x4b, 0x4c, u32::MAX], 2),
        _ => ([kind, u32::MAX, u32::MAX], 1),
    }
}

/// A helper source load of `kind` (a native Reload of a helper entry: its files and its bodies): the group cost of
/// the members it brings in, or the largest net charge a helper load of that kind was measured at, whichever is
/// larger (the measured value is net of what the outgoing helper kind released, so it is only a floor).
pub fn helper_cost(kind: u32) -> GroupCost {
    let (members, count) = helper_members(kind);
    let group = group_cost(&members[..count]);
    let measured = HELPER_COSTS.iter().find(|(k, _)| *k == kind).map_or(0, |(_, bytes)| *bytes);
    GroupCost { prefetch: group.prefetch, build: group.build.saturating_add(measured.saturating_sub(group.total())) }
}

/// What a helper load in flight holds against the budget: all of it, until it settles (ready, failed or departed).
pub fn helper_outstanding(cost: GroupCost) -> u64 {
    with_margin(cost.total())
}

/// What an admitted group still holds against the budget: a prefetch in flight its whole cost, a prefetched group
/// its build. Planned, built and failed groups hold nothing (a built group's charge is in the headroom).
pub fn outstanding(state: GroupState, cost: GroupCost) -> u64 {
    match state {
        GroupState::Prefetching => with_margin(cost.total()),
        GroupState::Prefetched => with_margin(cost.build),
        GroupState::Planned | GroupState::Held(_) | GroupState::Built | GroupState::Failed | GroupState::Released => 0,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Admission {
    /// The headroom less every admitted group's unspent part covers this group: prefetch it.
    Admit,
    /// The headroom covers this group only with what admitted groups still hold: keep it planned and decide again
    /// once they have built (their builds spend at most what they hold).
    Defer,
    /// The headroom does not cover this load (or could not be read). A group fails and is served canonically; a
    /// speculative helper load stays in the plan and is tried again on a later callback.
    Refuse,
}

/// One admission decision with the values it was taken on (logged by the adapter).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decision {
    pub admission: Admission,
    pub headroom: Option<u64>,
    pub outstanding: u64,
    /// Headroom minus `outstanding`.
    pub available: u64,
    /// The group's cost with the margin, plus the floor.
    pub need: u64,
}

pub fn admit(headroom: Option<u64>, outstanding: u64, cost: GroupCost) -> Decision {
    let need = with_margin(cost.total()).saturating_add(FLOOR);
    let available = headroom.map_or(0, |headroom| headroom.saturating_sub(outstanding));
    let admission = match headroom {
        Some(headroom) if headroom >= need => {
            if available >= need { Admission::Admit } else { Admission::Defer }
        }
        _ => Admission::Refuse,
    };
    Decision { admission, headroom, outstanding, available, need }
}

/// Charge incoming costume files in full on a palette change. Otherwise resident kinds only
/// need a new build. The outgoing window returns its build in both cases.
pub fn reload_cost(incoming: &[u32], outgoing: &[u32], costume_changed: bool) -> (GroupCost, u64) {
    let mut cost = group_cost(incoming);
    if !costume_changed && incoming.iter().all(|k| outgoing.contains(k)) { cost.prefetch = 0; }
    (cost, group_cost(outgoing).build)
}

/// What a fighter Reload does about process memory (F6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReloadRoom { Fits, Freeing, Short }

pub const RELOAD_WAIT_TICKS: u32 = 300;

/// Owned by one pending press; the release watch it observes is process-wide.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReloadWait { pub ticks: u32, asked: bool }
impl ReloadWait {
    pub const NEW: Self = Self { ticks: 0, asked: false };

    pub fn step(&mut self, decision: &Decision, coming: bool) -> (ReloadRoom, bool) {
        let purge = self.ticks < RELOAD_WAIT_TICKS && reload_purge(decision, coming, self.asked);
        let room = reload_room(decision, coming || purge, self.ticks);
        self.asked |= purge;
        if room == ReloadRoom::Freeing { self.ticks += 1; }
        (room, purge)
    }
}

/// A Reload's own admission: the outgoing window's build returns before the incoming form loads. Outstanding is 0
/// because the visible request is not held back by discretionary loads; unreadable headroom admits as before.
pub fn reload_admission(headroom: Option<u64>, incoming: GroupCost, outgoing_build: u64) -> Decision {
    let mut decision = admit(headroom.map(|h| h.saturating_add(outgoing_build)), 0, incoming);
    decision.headroom = headroom;
    if headroom.is_none() { decision.admission = Admission::Admit; }
    decision
}

/// An admitted Reload fits; a refused one waits boundedly for released room, or is short.
pub fn reload_room(decision: &Decision, coming: bool, waited: u32) -> ReloadRoom {
    match (decision.admission, coming && waited < RELOAD_WAIT_TICKS) {
        (Admission::Admit, _) => ReloadRoom::Fits,
        (_, true) => ReloadRoom::Freeing,
        _ => ReloadRoom::Short,
    }
}

/// The heap can hold freed pages outside the figure: ask for one purge before the next reading decides.
pub fn reload_purge(decision: &Decision, coming: bool, asked: bool) -> bool {
    decision.admission != Admission::Admit && !coming && !asked
}

/// rc.6 window admission (primary 2026-11-09 13:28Z; Eden `final-e39-xps-hot` hs08b on `e39479df`: the window
/// `[42, 44, 1c]` was planned at 27.6 MB of headroom, both supplements were acquired and the page commit aborted in the
/// build). How many of a switch's new window's supplemental members, in the planner's order, the process can hold, and
/// the decision that stopped the count, if one did. The prefix `supplements[..k]` is admitted while [`admit`] admits
/// its [`group_cost`] against the headroom less what every other consumer still holds: a group prefetch's rule and
/// margin. A `Defer` stops it too: the window is built at this request and cannot wait. The target is not charged here:
/// a Reload's own visible request has its separate [`reload_admission`].
pub fn window_extras(headroom: Option<u64>, outstanding: u64, supplements: &[u32]) -> (usize, Option<Decision>) {
    for k in 1..=supplements.len() {
        let decision = admit(headroom, outstanding, group_cost(&supplements[..k]));
        if decision.admission != Admission::Admit {
            return (k - 1, Some(decision));
        }
    }
    (supplements.len(), None)
}

/// What a window that [`window_extras`] cut waits for: the refused supplements' cost with the margin, 0 when every one
/// was admitted. Created entries leave it ([`created_admission`]).
pub fn window_waiting(supplements: &[u32], admitted: usize) -> u64 {
    supplements.get(admitted..).filter(|refused| !refused.is_empty())
        .map_or(0, |refused| with_margin(group_cost(refused).total()))
}

/// A created entry's creation or speculative load (primary 2026-11-09 13:28Z: created entries give way to a window or a
/// group that needs the room; operator 13:20Z: what the player's cycle needs gets memory first). It is admitted only
/// when the headroom also leaves `waiting`, what the cycle's refused window supplements and memory-held groups need
/// ([`window_waiting`]); otherwise it is deferred and stays planned. With nothing waiting it is [`admit`].
pub fn created_admission(headroom: Option<u64>, outstanding: u64, waiting: u64, cost: GroupCost) -> Decision {
    admit(headroom, outstanding.saturating_add(waiting), cost)
}

/// rc.14 mem-headroom (F1, the primary 2026-11-15 ~06:20Z): a speculative helper load, on Training's seats (entries 2
/// and 3) as on a created entry. A seat's load used [`admit`] alone and took the room a group held for memory waited
/// for (Eden smoke2r-2 #6912: seat 2 held for Pyra while the CPU's `[5a, 5b]` group waited).
pub fn speculative_admission(headroom: Option<u64>, outstanding: u64, waiting: u64, cost: GroupCost) -> Decision {
    created_admission(headroom, outstanding, waiting, cost)
}

#[cfg(test)]
mod tests {
    //! Replays of the logged sequences. Headroom values are the `[GroupSwap] prefetch … headroom=` admission samples
    //! and `[PreloadMetrics]` records of the cited lines; costs are the measured table.
    lib_unit_tests! {
    use super::*;

    fn cost(kinds: &[u32]) -> GroupCost {
        group_cost(kinds)
    }

    fn every_measured_kind_set_and_helper_load_is_charged_at_least_its_measurement() {
        for (kind, prefetch, build) in KIND_COSTS {
            let c = kind_cost(*kind);
            assert!(c.prefetch >= *prefetch && c.build >= *build, "kind {:#x}", kind);
        }
        for (set, prefetch, build, _, _) in SET_COSTS {
            let kinds: Vec<u32> = set.iter().copied().filter(|k| *k != u32::MAX).collect();
            let c = group_cost(&kinds);
            assert!(c.prefetch >= *prefetch && c.build >= *build, "set {:x?}", set);
        }
        for (kind, bytes) in HELPER_COSTS {
            assert!(helper_cost(*kind).total() >= *bytes, "helper {:#x}", kind);
        }
    }

    /// Primary 2026-11-09 13:28Z ("created entries … must yield to a window or group that needs the room"; operator
    /// 13:20Z: what the player's cycle needs gets memory first). A created entry's hat load (Falco, the hs06 plan's first
    /// hat) that today's admission takes is not admitted while the supplements a window was refused wait for the room:
    /// it would take the memory the cycle's next window needs. It is deferred, not refused: it stays planned.
    fn a_created_entry_gives_way_to_what_the_cycle_waits_for() {
        let hat = helper_cost(0x14);
        let room = with_margin(hat.total()) + FLOOR;
        assert_eq!(admit(Some(room), 0, hat).admission, Admission::Admit);
        let (admitted, _) = window_extras(Some(room), 0, &[0x44, 0x1c]);
        let waiting = window_waiting(&[0x44, 0x1c], admitted);
        assert_eq!(waiting, with_margin(cost(&[0x44, 0x1c]).total()), "both refused supplements wait");
        let decision = created_admission(Some(room), 0, waiting, hat);
        assert_eq!(decision.admission, Admission::Defer, "{decision:?}");
        assert_eq!(created_admission(Some(room + waiting), 0, waiting, hat).admission, Admission::Admit,
            "with room for both, the hat loads beside the window's wait");
        assert_eq!(window_waiting(&[0x44, 0x1c], 2), 0, "an admitted window leaves nothing waiting");
    }

    /// rc.14 mem-headroom F1 (Eden smoke2r-2 a2-pyra-keep-all, #6912/#6949): a seat's speculative load (Pichu, a seat
    /// member of the CPU's rotation) that the headroom holds alone is not admitted while the CPU's Pyra/Mythra group waits
    /// for memory; it is deferred, not refused, exactly as a created entry's load is, and loads once there is room for both.
    fn a_seat_speculative_load_leaves_what_the_cycle_waits_for() {
        let seat = helper_cost(0x13);
        let room = with_margin(seat.total()) + FLOOR;
        let waiting = with_margin(cost(&[0x5a, 0x5b]).total());
        assert_eq!(speculative_admission(Some(room), 0, 0, seat).admission, Admission::Admit, "nothing waits: it loads");
        let held = speculative_admission(Some(room), 0, waiting, seat);
        assert_eq!(held.admission, Admission::Defer, "{held:?}");
        assert_eq!(held, created_admission(Some(room), 0, waiting, seat), "a seat's rule is a created entry's");
        assert_eq!(speculative_admission(Some(room + waiting), 0, waiting, seat).admission, Admission::Admit,
            "with room for both, the seat loads beside the group's wait");
    }

    /// rc.14 ic-pair-cost (the primary 2026-11-15 ~10:20Z): the Ice Climbers pair `[4b, 4c]` is charged what it was
    /// measured at, not two default builds. The table had no build observation for the set (n=0), so each member took
    /// `DEFAULT_BUILD` (101.4 MiB): 270.3 MB, need 320.8 MB. Measured over the 131 final-pass and lane logs that carry
    /// `[GroupSwap] memory … kinds=[4b, 4c] phase=…` lines: prefetch at most 59,506,688 B, build at most 19,398,656 B.
    /// Eden rr1-n1 a1-paircontrol2 #8903 held the pair at 255,021,056 B of headroom; that headroom admits it.
    fn the_ice_climbers_pair_is_charged_its_measured_cost() {
        let pair = cost(&[0x4b, 0x4c]);
        assert!(pair.total() >= 59_506_688 + 19_398_656, "at least the measured maxima: {pair:?}");
        assert!(pair.total() <= 100 * MIB, "not two default builds: {pair:?}");
        assert_eq!(admit(Some(255_021_056), 0, pair).admission, Admission::Admit, "rr1-n1 #8903's headroom");
    }

    fn reload_at_boot3_numbers_is_refused() {
        let pair = group_cost(&[0x4b, 0x4c]);
        assert_eq!(pair, GroupCost { prefetch: 59_506_688, build: 19_398_656 });
        assert_eq!(kind_cost(0x4a).build, 24_707_072);
        let decision = reload_admission(Some(36_917_248), pair, 24_707_072);
        assert_eq!((decision.admission, decision.need, decision.available, decision.headroom),
            (Admission::Refuse, 105_545_728, 61_624_320, Some(36_917_248)));
        // The logged helper figure is the upper end.
        let upper = reload_admission(Some(36_917_248), pair, 26_804_224);
        assert_eq!((upper.admission, upper.available), (Admission::Refuse, 63_721_472));
    }

    fn a_reload_of_resident_kinds_is_charged_its_build_only() {
        let (same, returned) = reload_cost(&[0x4a], &[0x4a], false);
        assert_eq!(same, GroupCost { prefetch: 0, build: kind_cost(0x4a).build });
        assert_eq!(returned, kind_cost(0x4a).build);
        assert_eq!(reload_admission(Some(36_917_248), same, returned).admission, Admission::Admit);
        let (pair, returned) = reload_cost(&[0x4b, 0x4c], &[0x4a], false);
        assert_eq!(pair.prefetch, 59_506_688);
        assert_eq!(reload_admission(Some(36_917_248), pair, returned).admission, Admission::Refuse);
        assert_eq!(reload_cost(&[0x4b, 0x4c], &[0x4b], false).0.prefetch, 59_506_688);
        assert_eq!(reload_cost(&[0x4b, 0x4c], &[0x4b, 0x4c, 0x14], false).0.prefetch, 0);
    }

    fn a_same_kind_costume_reload_charges_incoming_files() {
        for kind in [0x2b, 0x56] {
            let (resident, resident_returned) = reload_cost(&[kind], &[kind], false);
            let (cold, returned) = reload_cost(&[kind], &[kind], true);
            assert_eq!(cold, group_cost(&[kind]));
            assert!(cold.prefetch > 0);
            assert_eq!(resident.prefetch, 0);
            assert_eq!(returned, resident_returned);
            let boundary = admit(Some(u64::MAX), 0, cold).need - returned;
            assert_eq!(reload_admission(Some(boundary), cold, returned).admission, Admission::Admit);
            assert_eq!(reload_admission(Some(boundary - 1), cold, returned).admission, Admission::Refuse);
            assert_eq!(reload_admission(Some(boundary - 1), resident, returned).admission, Admission::Admit);
        }
    }

    fn a_reload_that_fits_is_admitted() {
        let pair = group_cost(&[0x4b, 0x4c]);
        let returned = 24_707_072;
        assert_eq!(reload_admission(Some(127_619_072), pair, returned).admission, Admission::Admit);
        let boundary = admit(Some(u64::MAX), 0, pair).need - returned;
        assert_eq!(reload_admission(Some(boundary), pair, returned).admission, Admission::Admit);
        assert_eq!(reload_admission(Some(boundary - 1), pair, returned).admission, Admission::Refuse);
    }

    fn an_unreadable_headroom_admits_the_reload() {
        assert_eq!(reload_admission(None, group_cost(&[0x4b, 0x4c]), 24_707_072).admission, Admission::Admit);
    }

    fn a_short_reload_frees_parked_groups_before_it_is_refused() {
        let pair = group_cost(&[0x4b, 0x4c]);
        let short = reload_admission(Some(36_917_248), pair, 24_707_072);
        let fits = reload_admission(Some(127_619_072), pair, 24_707_072);
        assert_eq!(reload_room(&short, true, 0), ReloadRoom::Freeing);
        assert_eq!(reload_room(&short, false, 0), ReloadRoom::Short);
        assert_eq!(reload_room(&fits, true, 0), ReloadRoom::Fits);
        assert_eq!(reload_room(&fits, false, 0), ReloadRoom::Fits);
    }

    fn a_short_reload_requests_one_purge_when_no_room_is_coming() {
        let cost = group_cost(&[0x4b, 0x4c]);
        let short = reload_admission(Some(36_917_248), cost, 24_707_072);
        let fits = reload_admission(Some(127_619_072), cost, 24_707_072);
        for coming in [false, true] {
            for asked in [false, true] {
                assert!(!reload_purge(&fits, coming, asked));
                assert_eq!(reload_purge(&short, coming, asked), !coming && !asked);
            }
        }
    }

    fn reload_watch_and_purge_are_checked_before_the_refusal() {
        let source = include_str!("../../../runtime/roster/native_body_bank.rs");
        let body = source.split("pub(super) fn reload_room(").nth(1).unwrap().split("\n}\n").next().unwrap();
        let watch = body.find("RELEASE_WATCH.lock()").unwrap();
        let admission = body.find("admit_reload(").unwrap();
        let purge = body.find("wait.step(").unwrap();
        let short = body.find("refused consumer=reload").unwrap();
        assert!(watch < admission && admission < purge && purge < short);
    }

    fn reload_wait_is_bounded_before_a_short_decision() {
        let short = reload_admission(Some(36_917_248), group_cost(&[0x4b, 0x4c]), 24_707_072);
        assert_eq!(reload_room(&short, true, RELOAD_WAIT_TICKS - 1), ReloadRoom::Freeing);
        assert_eq!(reload_room(&short, true, RELOAD_WAIT_TICKS), ReloadRoom::Short);
        assert_eq!(reload_room(&short, false, 0), ReloadRoom::Short);
        let (mut cpu, mut player) = (ReloadWait::NEW, ReloadWait::NEW);
        for _ in 0..RELOAD_WAIT_TICKS {
            assert_eq!(cpu.step(&short, true), (ReloadRoom::Freeing, false));
        }
        // A peer asks for its first purge just as the CPU's last allowed tick settles.
        assert_eq!(player.step(&short, false), (ReloadRoom::Freeing, true));
        assert_eq!(cpu.step(&short, false), (ReloadRoom::Short, false));
        assert_eq!(player.step(&short, false), (ReloadRoom::Short, false));
        assert_eq!((cpu.ticks, player.ticks), (300, 1));
    }

    fn reload_admission_is_wired_before_install_for_both_roles() {
        for (source, refusal, role) in [
            (include_str!("../../../runtime/mii/mii_ordinary_cpu.rs"), "refuse_request(request", "Role::Cpu"),
            (include_str!("../../../runtime/mii/mii_ordinary_player.rs"), "clear_request_with_notice(request,false)", "Role::Player"),
        ] {
            let body = source.split("unsafe fn begin_prepare(").nth(1).unwrap().split("\n}\n").next().unwrap();
            let demand = body.find("if waits {return false;}").unwrap();
            let room = body.find("super::body_bank::reload_room(").unwrap();
            let install = body.find("INSTALL.try_begin").unwrap();
            assert!(demand < room && room < install, "{role}: {demand} {room} {install}");
            let short = body[room..].split("ReloadRoom::Short").nth(1).unwrap().split("return false;").next().unwrap();
            assert!(short.contains(refusal) && short.contains("notify(") && short.contains(role));
            assert!(short.contains("Not enough memory to load this fighter"));
        }
    }

    /// rc.9: this module's cases in one table. Each case runs on its own thread, as the test harness ran it.
    #[test]
    fn case_table() {
        crate::test_table::run(&[
            ("every_measured_kind_set_and_helper_load_is_charged_at_least_its_measurement", every_measured_kind_set_and_helper_load_is_charged_at_least_its_measurement as fn()),
            ("a_created_entry_gives_way_to_what_the_cycle_waits_for", a_created_entry_gives_way_to_what_the_cycle_waits_for as fn()),
            ("a_seat_speculative_load_leaves_what_the_cycle_waits_for", a_seat_speculative_load_leaves_what_the_cycle_waits_for as fn()),
            ("the_ice_climbers_pair_is_charged_its_measured_cost", the_ice_climbers_pair_is_charged_its_measured_cost as fn()),
            ("reload_at_boot3_numbers_is_refused", reload_at_boot3_numbers_is_refused as fn()),
            ("a_reload_of_resident_kinds_is_charged_its_build_only", a_reload_of_resident_kinds_is_charged_its_build_only as fn()),
            ("a_same_kind_costume_reload_charges_incoming_files", a_same_kind_costume_reload_charges_incoming_files as fn()),
            ("a_reload_that_fits_is_admitted", a_reload_that_fits_is_admitted as fn()),
            ("an_unreadable_headroom_admits_the_reload", an_unreadable_headroom_admits_the_reload as fn()),
            ("a_short_reload_frees_parked_groups_before_it_is_refused", a_short_reload_frees_parked_groups_before_it_is_refused as fn()),
            ("reload_wait_is_bounded_before_a_short_decision", reload_wait_is_bounded_before_a_short_decision as fn()),
            ("a_short_reload_requests_one_purge_when_no_room_is_coming", a_short_reload_requests_one_purge_when_no_room_is_coming as fn()),
            ("reload_watch_and_purge_are_checked_before_the_refusal", reload_watch_and_purge_are_checked_before_the_refusal as fn()),
            ("reload_admission_is_wired_before_install_for_both_roles", reload_admission_is_wired_before_install_for_both_roles as fn()),
        ]);
    }
    }
}
