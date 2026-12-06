//! Native facts for CPU reactions at the recorder's admitted AI controller seam.

use std::sync::atomic::Ordering;

use crate::model::cpu::command::CmdFacts;
use crate::model::cpu::ids::{C, UNRESOLVED};
use crate::model::cpu::role::{FighterKey, FrameReceipt};
use crate::model::cpu::state::Cpu;
use crate::model::cpu::status::Situation;
use crate::model::recording::Inject;
use crate::runtime::game::natives;
use crate::runtime::scene::{PRACTICE, Session};

use super::{CPU, MASH_ON, PARRY_MOTION, konst, player_pos, recorder, term_on};

pub(super) fn try_current<R>(session: Session, apply: impl FnOnce(&mut Cpu) -> R) -> Option<R> {
    let mut table = CPU.try_lock()?;
    table.as_mut()?.in_reaction_session(&PRACTICE, session, apply)
}

fn receipt(session: Session, key: FighterKey, accessor: usize, wants: impl FnOnce(&Cpu) -> bool) -> Option<FrameReceipt> {
    try_current(session, |cpu| {
        if cpu.roles.accessor_of(Some(session.scene()), key) != Some(accessor) || !wants(cpu) {
            return None;
        }
        cpu.roles.receipt(i32::from(key.entry))
    }).flatten()
}

/// Read native facts outside the CPU lock. In particular the transition term
/// query reenters an installed hook.
unsafe fn trigger_facts(accessor: usize) -> (CmdFacts, i32) {
    let mut facts = CmdFacts {
        status: natives::status_kind(accessor),
        motion_frame: natives::motion_frame(accessor) as i32,
        in_parry: natives::motion_kind(accessor) == PARRY_MOTION.load(Ordering::Acquire),
        cont_catch_dash: term_on(accessor, C::TermContCatchDash),
        ..CmdFacts::default()
    };
    if let Some((px, py, pz)) = player_pos() {
        let dx = px - natives::pos_x(accessor);
        let dy = py - natives::pos_y(accessor);
        let dz = pz - natives::pos_z(accessor);
        facts.distance = (dx.powi(2) + dy.powi(2) + dz.powi(2)).sqrt();
        facts.relative_x = dx;
    }
    (facts, natives::situation_kind(accessor))
}

/// Propose a value for this poll only. The recorder owns the live receipt and
/// pad write and must recheck the same session at consumption.
///
/// # Safety
/// The accessor must be the live native CPU body matched to the controller by
/// the admitted AI epilogue.
pub(crate) unsafe fn contribution(
    session: Session,
    key: FighterKey,
    accessor: usize,
    stock: Inject,
) -> Option<Inject> {
    if !MASH_ON.load(Ordering::Acquire) {
        return None;
    }
    let receipt = receipt(session, key, accessor, |cpu| cpu.wants_reaction(key))?;
    let (mut facts, situation) = trigger_facts(accessor);
    let invalid = konst(C::WorkIntInvalidCatchFrame);
    let gravity = konst(C::KineticGravity);
    facts.prev_status = natives::prev_status_kind(accessor, 0);
    facts.invalid_catch_frame = if invalid != UNRESOLVED { natives::get_int(accessor, invalid) } else { 0 };
    facts.cont_dash = term_on(accessor, C::TermContDash);
    facts.cont_attack_air = term_on(accessor, C::TermContAttackAir);
    facts.falling = gravity != UNRESOLVED && natives::sum_speed_y(accessor, gravity) < 0.0;
    facts.actionable = super::actionable(accessor);
    let facing = recorder::facing_of(natives::lr(accessor));
    try_current(session, |cpu| {
        if !cpu.roles.current(receipt) || cpu.roles.accessor_of(Some(session.scene()), key) != Some(accessor) {
            return None;
        }
        facts.situation = Situation::of(&cpu.ids, situation);
        cpu.reaction_frame(key, &facts, facing, stock).0.or_else(|| {
            let x = cpu.aerial_drift(key, facts.relative_x, f32::from(facing))??;
            Some(Inject { stick_x: x, clamped_x: x, ..stock })
        })
    }).flatten()
}

/// Observe a Mash trigger while playback owns the pad. The recorder may stop
/// playback at its own seam after rechecking the receipt.
///
/// # Safety
/// The accessor must be the live native CPU body matched to active playback.
pub(crate) unsafe fn interrupt(session: Session, key: FighterKey, accessor: usize) -> bool {
    if !MASH_ON.load(Ordering::Acquire) {
        return false;
    }
    let Some(receipt) = receipt(session, key, accessor, |cpu| cpu.wants_playback_interrupt(key)) else { return false };
    let (mut facts, situation) = trigger_facts(accessor);
    try_current(session, |cpu| {
        if !cpu.roles.current(receipt) || cpu.roles.accessor_of(Some(session.scene()), key) != Some(accessor) {
            return false;
        }
        facts.situation = Situation::of(&cpu.ids, situation);
        cpu.reaction_interrupt(key, &facts)
    }).unwrap_or(false)
}
