//! Executors of the save states' charge plans and buff steps (SPEC-state-02, SPEC-state-03): they turn
//! the pure model's answers into game calls. No allocation, no lock held. NOT YET SWITCH-RUN.

use crate::model::cpu::hash::hash40;
use crate::model::state::buff::{Art, BuffOut, Spell, Waft};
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

/// Resolve the other entry's current body on the game thread before accessing its ink module.
unsafe fn ink_opponent(entry: i32, accessor: usize) -> Option<usize> {
    if !natives::ACTIVE_CELL_GUARDED.load(std::sync::atomic::Ordering::Acquire) {
        return None;
    }
    let other = if entry == 0 { super::edge_juggle::cpu_entry() } else { 0 };
    let foe = natives::module_accessor(other)?;
    let object = natives::battle_object_id(foe);
    (foe != accessor && object >> 28 == 0 && n::object_is_active(object)
        && n::object_accessor(object) == foe).then_some(foe)
}

/// Execute a charge plan on one fighter (SPEC-state-02 §4).
///
/// # Safety
/// The charge sites passed their guards; `accessor` is a live fighter's module accessor.
pub unsafe fn run_charge(accessor: usize, fighter: usize, entry: i32, ids: &Table, plan: &Plan) {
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
            Step::Visual(Op::Kill(c)) => {
                if let Some(slot) = id(ids, c) {
                    let handle = natives::get_int(accessor, slot);
                    if handle != 0 {
                        natives::effect_kill(accessor, handle as u32);
                    }
                    natives::set_int(accessor, 0, slot);
                }
            }
            Step::OlimarLine(line) => state_restore::olimar_respawn(accessor, ids, &line),
            Step::SoraSpell(saved) => state_restore::sora_spell(accessor, fighter, ids, saved),
            Step::RevengeTimerFromParam => {
                if let Some(slot) = id(ids, C::IncineroarRevengeTimer) {
                    let seconds = natives::get_param_float(accessor, hash40("param_special_lw"), 0x17_1f99_8cf9);
                    natives::set_int(accessor, (seconds * 60.0) as i32, slot);
                }
            }
            Step::RevengeAura(joint) => {
                follow(accessor, ids, "gaogaen_revenge_aura", joint, [0.0; 3], [0.0; 3], 32768, -1, None);
            }
            Step::Ink(ink) => n::inkling_change_ink(fighter, ink),
            Step::FoeInk(share) => {
                if let Some(foe) = ink_opponent(entry, accessor) {
                    n::ink_share(foe, share, natives::battle_object_id(accessor));
                }
            }
            Step::PunchKind(kind) => n::tantan_set_punch_kind(fighter, kind),
            Step::RobinHud => {
                if let Some(slot) = id(ids, C::RobinHudMagicKind) {
                    n::reflet_change_hud_kind(fighter, natives::get_int(accessor, slot));
                }
            }
            Step::Steve(cells) => state_restore::steve_patch(accessor, ids, &cells),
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

/// Execute one `ApplyBuff` frame's answer.
///
/// # Safety
/// The buff sites passed their guards; `accessor` is a live fighter's module accessor (Cloud's limit gauge takes it too since
/// 1076ddc) and `fighter` that fighter's object (the natives of the Limit clear, the dragon arm, Revenge and MP take it).
pub unsafe fn run_buff(accessor: usize, fighter: usize, entry: i32, ids: &Table, out: &BuffOut) {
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
    if let Some(limit) = out.limit {
        n::cloud_limit_clear(fighter);
        n::cloud_add_limit(accessor, limit);
    }
    if out.add_rebel {
        n::jack_add_rebel(accessor, entry, 120.0);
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
    if out.waft == Some(Waft::Empty) {
        n::wario_gass_reset(accessor);
    } else if let Some(level) = out.waft {
        let (param, level_c) = match level {
            Waft::Mini => ("gass_middle_time", C::WarioGassLevelM),
            Waft::Half => ("gass_large_time", C::WarioGassLevelL),
            _ => ("gass_max_time", C::WarioGassLevelFly),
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
    match out.minmin {
        Some(true) => n::min_min_dragon_on(accessor, n::get_param_int(accessor, 0xdf05c072b, 0xf4fd45d48)),
        Some(false) => n::min_min_dragon_off(fighter),
        None => {}
    }
    if let Some(on) = out.rage {
        n::kazuya_set_rage(accessor, on);
    }
    if out.revenge_off {
        n::revenge_off(fighter);
    }
    if let Some(mp) = out.hero_mp {
        n::hero_set_sp(fighter, mp);
    }
    run_charge(accessor, fighter, entry, ids, &out.plan);
}
