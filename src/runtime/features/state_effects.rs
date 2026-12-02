//! Executors of the save states' charge plans and buff steps (SPEC-state-02, SPEC-state-03): they turn
//! the pure model's answers into game calls. No allocation, no lock held. NOT YET SWITCH-RUN.

use crate::model::cpu::hash::hash40;
use crate::model::state::buff::{Art, BuffOut, Luma, PikminChange, Spell, Waft};
use crate::model::state::charge::{self, Joint, Op, Plan, Step};
use crate::model::state::ids::{Table, C};
use crate::runtime::features::state_restore;
use crate::runtime::game::natives;
use crate::runtime::state_natives as n;

/// A game constant, `None` when it did not resolve.
fn id(ids: &Table, c: C) -> Option<i32> {
    ids.resolved(c).then(|| ids.get(c))
}

unsafe fn follow(accessor: usize, ids: &Table, effect: &str, joint: u64, pos: [f32; 3], rot: [f32; 3], attribute: u32, lifetime: i32, handle: Option<C>) {
    let made = natives::effect_req_follow(accessor, hash40(effect), joint, &pos, &rot, 1.0, (false, attribute, 0, lifetime, 0, 0, false, false));
    if let Some(slot) = handle.and_then(|c| id(ids, c)) {
        natives::set_int(accessor, made as i32, slot);
    }
}

/// Execute a charge plan on one fighter (SPEC-state-02 §4).
///
/// # Safety
/// The charge sites passed their guards; `accessor` is a live fighter's module accessor.
pub unsafe fn run_charge(accessor: usize, fighter: usize, ids: &Table, plan: &Plan) {
    for step in plan.iter() {
        match step {
            Step::SetInt(c, value) => {
                if let Some(slot) = id(ids, c) {
                    natives::set_int(accessor, value, slot);
                }
            }
            Step::SetFloat(c, value) => {
                if let Some(slot) = id(ids, c) {
                    natives::set_float(accessor, value, slot);
                }
            }
            Step::SetFlag(c, value) => {
                if let Some(slot) = id(ids, c) {
                    natives::set_flag(accessor, value, slot);
                }
            }
            Step::Visual(Op::ChargeMax) => n::effect_req_common(accessor, hash40("charge_max")),
            Step::Visual(Op::RemoveChargeMax) => n::effect_remove_common(accessor, hash40("charge_max")),
            Step::Visual(Op::FaceMotion) => {
                if let Some(facial) = id(ids, C::FacialSpecial) {
                    n::face_motion(accessor, facial, hash40("special_n_max_face"));
                }
            }
            Step::Visual(Op::Follow { effect, joint, pos, rot, attribute, lifetime, handle }) => {
                let joint = match joint {
                    Joint::Name(name) => hash40(name),
                    Joint::Raw(raw) => raw,
                };
                follow(accessor, ids, effect, joint, pos, rot, attribute, lifetime, handle);
            }
            Step::Visual(Op::FollowRaw { effect, joint, lifetime, handle }) => {
                let made = natives::effect_req_follow(accessor, effect, joint, &[0.0; 3], &[0.0; 3], 1.0, (false, 0, 0, lifetime, 0, 0, false, false));
                if let Some(slot) = handle.and_then(|c| id(ids, c)) {
                    natives::set_int(accessor, made as i32, slot);
                }
            }
            Step::SheikNeedles(count) => {
                if let Some(article) = id(ids, C::SheikNeedleArticle) {
                    n::article_generate_enable(accessor, article);
                    n::article_set_visibility(accessor, article, hash40("set_main"), hash40(charge::sheik_group(count)));
                }
            }
            Step::OlimarLine(line) => state_restore::olimar_respawn(accessor, ids, &line),
            Step::SoraSpell(saved) => state_restore::sora_spell(accessor, fighter, ids, saved),
            Step::RevengeAura(joint) => {
                follow(accessor, ids, "gaogaen_revenge_aura", joint, [0.0; 3], [0.0; 3], 32768, -1, None);
            }
        }
    }
}

/// The common silencing of every `ApplyBuff` frame (SPEC-state-03 §4).
unsafe fn silence(accessor: usize, ids: &Table) {
    n::stop_all_sound(accessor);
    n::stop_rumble(accessor, false);
    n::set_sleep(accessor, false);
    for quake in [C::QuakeKindM, C::QuakeKindS] {
        if let Some(kind) = id(ids, quake) {
            n::camera_stop_quake(accessor, kind);
        }
    }
}

/// Execute one `ApplyBuff` frame's answer; `body` is the fighter's partner body the answer writes to (Nana, Luma), or 0.
///
/// # Safety
/// The buff sites passed their guards; `accessor` is a live fighter's module accessor (every buff native takes it, Cloud's limit
/// gauge too since 1076ddc), `body` a live one or 0.
pub unsafe fn run_buff(accessor: usize, body: usize, entry: i32, ids: &Table, out: &BuffOut) {
    silence(accessor, ids);
    if let Some(spell) = out.hero_cast {
        let command = match spell {
            Spell::Accelerate => C::HeroSpellAccelerate,
            Spell::Oomph => C::HeroSpellOomph,
            Spell::Psyche => C::HeroSpellPsyche,
            Spell::Bounce => C::HeroSpellBounce,
        };
        if let (Some(slot), Some(value), Some(status)) = (id(ids, C::HeroDecideCommand), id(ids, command), id(ids, C::HeroStatusSpecialLwStart)) {
            natives::set_int(accessor, value, slot);
            // `true` blocks shielding out of the cast.
            natives::change_status_force(accessor, status, true);
        }
    }
    if out.add_limit {
        n::cloud_add_limit(accessor, 100.0);
    }
    if out.add_rebel {
        n::jack_add_rebel(accessor, entry, 120.0);
    }
    if out.ko_gauge {
        if let Some(slot) = id(ids, C::LittleMacKoGauge) {
            natives::set_float(accessor, 100.0, slot);
        }
    }
    for (wanted, on) in [(out.wing_flags_on, true), (out.wing_flags_off, false)] {
        if wanted {
            for flag in [C::SephirothRuleHp, C::SephirothSuddenDeath] {
                if let Some(slot) = id(ids, flag) {
                    natives::set_flag(accessor, on, slot);
                }
            }
        }
    }
    if let Some(level) = out.waft {
        let (param, level_c) = match level {
            Waft::Mini => ("gass_middle_time", C::WarioGassLevelM),
            Waft::Half => ("gass_large_time", C::WarioGassLevelL),
            Waft::Full => ("gass_max_time", C::WarioGassLevelFly),
        };
        let seconds = natives::get_param_float(accessor, hash40("param_special_lw"), hash40(param));
        if let (Some(count_id), Some(level_id), Some(level_value)) = (id(ids, C::WarioGassCount), id(ids, C::WarioGassLevel), id(ids, level_c)) {
            natives::set_int(accessor, (seconds * 60.0) as i32, count_id);
            natives::set_int(accessor, level_value, level_id);
        }
    }
    if let Some(art) = out.shulk_write {
        let art_c = match art {
            Art::Jump => C::ShulkArtJump,
            Art::Speed => C::ShulkArtSpeed,
            Art::Shield => C::ShulkArtShield,
            Art::Buster => C::ShulkArtBuster,
            Art::Smash => C::ShulkArtSmash,
        };
        if let (Some(type_id), Some(art_value), Some(timer), Some(flag), Some(status)) = (
            id(ids, C::ShulkTypeSelect),
            id(ids, art_c),
            id(ids, C::ShulkSelectTimer),
            id(ids, C::ShulkSelectFlag),
            id(ids, C::ShulkStatusAction),
        ) {
            natives::set_int(accessor, art_value, type_id);
            natives::set_int(accessor, 29, timer);
            n::work_on_flag(accessor, flag);
            natives::change_status_force(accessor, status, true);
        }
    }
    if out.wii_force {
        if let Some(status) = id(ids, C::WiiFitStatusSuccess) {
            natives::change_status_force(accessor, status, false);
        }
    }
    if let Some(rate) = out.motion_rate {
        n::motion_set_rate(accessor, rate);
    }
    if out.minmin {
        min_min_dragon(accessor, ids);
    }
    if let Some(change) = &out.pikmin {
        match change {
            PikminChange::Rebuild(line) => state_restore::olimar_respawn(accessor, ids, line),
            PikminChange::Patch { bloom, pre } => {
                if bloom.iter().any(Option::is_some) {
                    state_restore::olimar_bloom(accessor, ids, bloom);
                }
                if let (Some(last), Some(slot)) = (pre, id(ids, C::OlimarPreVariation)) {
                    natives::set_int(accessor, *last, slot);
                }
            }
        }
    }
    let hud = [C::BanjoFeathers, C::BanjoHudFrame, C::BanjoHudEffect].map(|c| id(ids, c));
    if let (Some(count), [Some(remain), Some(frame), Some(handle)]) = (out.feathers, hud) {
        // The counter over Banjo's head re-reads the count each frame; a fresh one is drawn (at full size: he is buffing)
        // while its frame count runs (`param_special_s`, 90), as at his spawn.
        natives::set_int(accessor, count, remain);
        let old = natives::get_int(accessor, handle);
        if old != 0 {
            natives::effect_kill(accessor, old as u32);
            natives::set_int(accessor, 0, handle);
        }
        let shown = n::get_param_int(accessor, hash40("param_special_s"), 0x11f8ea9ff1);
        natives::set_int(accessor, shown, frame);
    }
    if body != 0 {
        if let Some(damage) = out.body_damage {
            set_damage(body, damage);
        }
        if let (true, Some(dead)) = (out.luma_away, id(ids, C::TicoDead)) {
            natives::change_status_force(body, dead, false);
        }
        if let (Some(frames), Some(slot)) = (out.luma_wait, id(ids, C::TicoStandbyFrame)) {
            natives::set_int(body, frames, slot);
        }
    }
}

/// Heal a body's damage, then add `target` percent (the load's damage rule).
///
/// # Safety
/// `accessor` is a live fighter's or weapon's module accessor.
pub unsafe fn set_damage(accessor: usize, target: f32) {
    n::heal(accessor, -natives::damage(accessor, 0));
    n::add_damage(accessor, target);
}

/// Popo's active Nana accessor, or 0 when there is no matching body.
///
/// # Safety
/// `popo` is Popo's live module accessor.
pub unsafe fn nana(popo: usize, ids: &Table) -> usize {
    let (Some(partner), Some(entry_id)) = (id(ids, C::PopoPartner), id(ids, C::WorkIntEntryId)) else {
        return 0;
    };
    let object = natives::get_int(popo, partner) as u32;
    // A fighter's battle object (category 0, the top four bits), still active.
    if object >> 28 != 0 || !n::object_is_active(object) {
        return 0;
    }
    let nana = n::object_accessor(object);
    if nana == 0 || nana == popo || !ids.is(C::KindNana, n::object_kind(nana))
        || natives::get_int(nana, entry_id) != natives::get_int(popo, entry_id)
    {
        return 0;
    }
    nana
}

/// Rosalina's Luma: its accessor (0 when there is none) and where it is.
///
/// # Safety
/// `rosalina` is Rosalina's live module accessor.
pub unsafe fn luma(rosalina: usize, ids: &Table) -> (usize, Luma) {
    let [Some(kind), Some(standby), Some(dead), Some(_), Some(dead_parent)] =
        [C::KindRosalinaTico, C::TicoStandby, C::TicoDead, C::TicoStandbyFrame, C::TicoDeadParent].map(|c| id(ids, c))
    else {
        return (0, Luma::Gone);
    };
    let tico = id(ids, C::ArticleRosalinaTico)
        .filter(|tico| n::article_is_exist(rosalina, *tico))
        .map(|tico| n::article_get(rosalina, tico))
        .filter(|article| *article != 0)
        .map(|article| n::article_object_id(article))
        .filter(|object| *object >> 28 == 1 && n::object_is_active(*object))
        .map_or(0, |object| n::object_accessor(object));
    if tico == 0 || n::object_kind(tico) != kind {
        return (0, Luma::Gone);
    }
    let status = natives::status_kind(tico);
    if status < 0 {
        return (0, Luma::Gone);
    }
    // ENTRY, STANDBY, REBIRTH and DEAD are its statuses 0 to 3, before those of a Luma on the stage.
    let state = match status {
        _ if status == standby && !natives::is_flag(tico, dead_parent) => Luma::Away,
        _ if status <= dead => Luma::Busy,
        _ => Luma::Live,
    };
    (tico, state)
}

/// Min Min's Power Dragon arm: the sequence of the game's own routine, with its raw hash40 values as
/// opaque constants (SPEC-state-03 open question 6).
unsafe fn min_min_dragon(accessor: usize, ids: &Table) {
    n::visibility_set_status_default(accessor, 0x59a6ef56c, 0x9b7cb3e40);
    n::visibility_set_status_default(accessor, 0xa9ffaf181, 0xef190b4e8);
    if let Some(spiral) = id(ids, C::MinMinSpiralLeft) {
        if n::article_get(accessor, spiral) != 0 {
            n::visibility_set_status_default(accessor, 0x6ec1f4d21, 0xa9aba8db6);
            n::visibility_set(accessor, 0x59a6ef56c, 0xadd214353);
        }
    }
    let big = n::get_param_int(accessor, 0xdf05c072b, 0xf4fd45d48);
    if let (Some(slot), Some(flag), Some(handle_slot), Some(part)) =
        (id(ids, C::MinMinArmBigFrame), id(ids, C::MinMinDragonizeL), id(ids, C::MinMinReinforceHandle), id(ids, C::MinMinPartDragon))
    {
        natives::set_int(accessor, big, slot);
        n::work_on_flag(accessor, flag);
        let old = natives::get_int(accessor, handle_slot);
        if old != 0 {
            natives::effect_kill(accessor, old as u32);
        }
        let handle = natives::effect_req(accessor, 0x12600df9d4, &[0.0; 3], &[0.0; 3], 1.0, (0, -1, false, 0));
        n::effect_set_scale_one(accessor, handle as u32);
        natives::set_int(accessor, handle as i32, handle_slot);
        n::motion_add_partial_dragon(accessor, part, 0xc86296416);
    }
}
