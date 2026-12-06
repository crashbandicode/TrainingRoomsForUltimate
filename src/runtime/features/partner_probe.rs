//! Paired input and fighter readback for S09. All native references stay in the sampling call.

use std::fmt;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::engine::rr_host;
use crate::model::cpu::ids::{C, UNRESOLVED};
use crate::model::hud_row::Take;
use crate::model::recording::Inject;
use crate::model::{sites_pkg2 as cpu_sites, sites_pkg3 as state_sites};
use crate::runtime::diag_log::enqueue_diagnostic;
use crate::runtime::game::{self, natives};
use crate::runtime::macros::diag;
use crate::runtime::scene::{self, Session};
use crate::runtime::{state_natives, ui::facts};

use super::cpu::konst;
use super::recorder::{self, Body, FIGHTER_KIND_FIELD};

// Fingerprints suppress identical lines. They contain no native addresses and never feed the game.
static LAST_INPUT: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static LAST_POSITION: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static LAST_REACTION: AtomicU64 = AtomicU64::new(0);

struct Sample {
    id: u32,
    pad: Inject,
    status: i32,
    situation: i32,
    x: f32,
    y: f32,
}

impl Sample {
    /// The caller owns this live body for this game-thread callback.
    unsafe fn read(accessor: usize, pad: Inject) -> Self {
        Self {
            id: natives::battle_object_id(accessor),
            pad,
            status: natives::status_kind(accessor),
            situation: natives::situation_kind(accessor),
            x: natives::pos_x(accessor),
            y: natives::pos_y(accessor),
        }
    }

    fn inputs(&self) -> (u32, u32, u32, u32, i32, i32) {
        (self.id, self.pad.buttons, self.pad.stick_x.to_bits(), self.pad.stick_y.to_bits(), self.status, self.situation)
    }

    fn position(&self) -> (i32, i32) {
        (self.x as i32, self.y as i32)
    }
}

impl fmt::Display for Sample {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:08x},{:08x},{},{},{},{},{:.3},{:.3}",
            self.id, self.pad.buttons, self.pad.stick_x, self.pad.stick_y, self.status, self.situation, self.x, self.y)
    }
}

enum Partner {
    Present(Sample),
    Absent,
    Unavailable,
}

impl fmt::Display for Partner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Present(sample) => sample.fmt(f),
            Self::Absent => f.write_str("absent"),
            Self::Unavailable => f.write_str("unavailable"),
        }
    }
}

fn fingerprint(input: impl Hash) -> u64 {
    let mut hash = DefaultHasher::new();
    input.hash(&mut hash);
    hash.finish()
}

/// The native Popo work ID identifies the BOMA. The independently verified actor link supplies its pad.
unsafe fn read_partner(
    leader: usize, entry: i32, pad: Option<(usize, Inject)>, [_, nana, partner_id, entry_id, invalid]: [i32; 5],
) -> Partner {
    let object = natives::get_int(leader, partner_id) as u32;
    if object == invalid as u32 || object >> 28 == 0 && !state_natives::object_is_active(object) {
        return if pad.is_none() { Partner::Absent } else { Partner::Unavailable };
    }
    let Some((_, pad)) = pad else { return Partner::Unavailable };
    if object >> 28 != 0 { return Partner::Unavailable; }
    let accessor = state_natives::object_accessor(object);
    if accessor == 0 || accessor == leader || natives::fighter_kind(accessor) != Some(nana)
        || natives::get_int(accessor, entry_id) != entry || natives::battle_object_id(accessor) != object
    {
        return Partner::Unavailable;
    }
    Partner::Present(Sample::read(accessor, pad))
}

unsafe fn observe(body: Body, entry: i32, role: usize, owner: u64, tick: u64, phase: &str, ids: [i32; 5]) {
    let [popo, ..] = ids;
    if ((body.fighter + FIGHTER_KIND_FIELD) as *const i32).read() != popo { return; }
    let Some(((_, pad), linked)) = recorder::partner_probe_controls(&body) else { return };
    let leader = Sample::read(body.accessor, pad);
    let partner = read_partner(body.accessor, entry, linked, ids);
    let (kind, other) = match &partner {
        Partner::Present(sample) => (0, Some(sample)),
        Partner::Absent => (1, None),
        Partner::Unavailable => (2, None),
    };
    let input = fingerprint((owner, phase, leader.inputs(), kind, other.map(Sample::inputs)));
    let input_changed = LAST_INPUT[role].swap(input, Ordering::Relaxed) != input;
    if !input_changed && tick % 8 != 0 { return; }
    let pos = fingerprint((leader.position(), other.map(Sample::position)));
    let position_changed = LAST_POSITION[role].swap(pos, Ordering::Relaxed) != pos;
    if input_changed || position_changed {
        enqueue_diagnostic(format_args!(
            "[TrainingRooms] partner_probe frame={tick} owner={owner} entry={entry} phase={phase} leader={leader} partner={partner}"
        ));
    }
}

/// The primary CPU callback has already checked its current frame receipt. Read both roles now so every actor
/// observation uses the same game-frame fact. An old or unverified active body cannot supply a sample.
#[inline(never)]
pub(super) unsafe fn frame(cpu: usize, cpu_entry: i32) {
    let ids = [C::KindPopo, C::KindNana, C::PopoPartnerObjectId, C::WorkIntEntryId, C::InvalidBattleObjectId].map(konst);
    if ids.contains(&UNRESOLVED) || ![
        cpu_sites::STATUS_KIND_OFFSET, cpu_sites::SITUATION_KIND_OFFSET, cpu_sites::POS_X_OFFSET,
        cpu_sites::POS_Y_OFFSET, cpu_sites::WORK_GET_INT_OFFSET, cpu_sites::UTILITY_GET_KIND_OFFSET,
        state_sites::STATE_OBJECT_IS_ACTIVE_OFFSET, state_sites::STATE_OBJECT_MODULE_ACCESSOR_OFFSET,
    ].into_iter().all(game::granted) {
        return;
    }
    let Some(session) = scene::receipt() else { return };
    let tick = diag::native_frame();
    if tick == 0 || !facts::fact_ready_go() { return; }
    let Some(cpu_body) = recorder::body_of(cpu_entry).filter(|body| body.accessor == cpu) else { return };
    let owner = session.serial();
    let playing = rr_host::playback_roles();
    let capture = rr_host::capture_take();
    if let Some(player) = recorder::body_of(0) {
        let phase = if playing[0] { "p1-play" } else if capture == Some(Take::Player) { "p1-record" } else { "human" };
        observe(player, 0, 0, owner, tick, phase, ids);
    }
    let phase = if playing[1] { "cpu-play" } else if capture == Some(Take::Cpu) { "cpu-record" } else { "cpu-idle" };
    observe(cpu_body, cpu_entry, 1, owner, tick, phase, ids);
}

/// The AI writer has applied a winning late reaction to the current leader controller.
#[inline(never)]
pub(super) unsafe fn reaction(session: Session, entry: i32, accessor: usize, before: Inject, after: Inject) {
    let source = (before.buttons, before.stick_x.to_bits(), before.stick_y.to_bits());
    let applied = (after.buttons, after.stick_x.to_bits(), after.stick_y.to_bits());
    let popo = konst(C::KindPopo);
    if source == applied || popo == UNRESOLVED || scene::receipt() != Some(session)
        || natives::fighter_kind(accessor) != Some(popo)
    {
        return;
    }
    let tick = diag::native_frame();
    let id = natives::battle_object_id(accessor);
    let owner = session.serial();
    let event = fingerprint((owner, id, source, applied, tick / 8));
    if LAST_REACTION.swap(event, Ordering::Relaxed) == event { return; }
    enqueue_diagnostic(format_args!(
        "[TrainingRooms] partner_probe_reaction frame={tick} owner={owner} entry={entry} id={id:08x} stock={:08x},{},{} applied={:08x},{},{}",
        before.buttons, before.stick_x, before.stick_y, after.buttons, after.stick_x, after.stick_y
    ));
}
