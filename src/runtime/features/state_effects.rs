//! Executors of the save states' charge plans and buff steps (SPEC-state-02, SPEC-state-03): they turn
//! the pure model's answers into game calls. No allocation, no lock held. NOT YET SWITCH-RUN.

use super::placement::Actor;
use crate::model::cpu::hash::hash40;
use crate::model::state::buff::{Art, BuffOut, Luma, Spell, Waft};
use crate::model::state::charge::{self, Joint, Op, Plan, Step};
use crate::model::state::ids::{Table, C};
use crate::runtime::features::state_restore;
use crate::runtime::game::natives;
use crate::runtime::state_natives as n;

// Each role uses one of the three process-wide parameter values. Workers publish numbers, never guest pointers.
static AURA_POINTS: [std::sync::atomic::AtomicU32; 3] =
    [const { std::sync::atomic::AtomicU32::new(f32::NAN.to_bits()) }; 3];

pub(crate) fn refresh_aura_points(buffs: &crate::model::state::settings::Buffs) {
    // Only where a preset can apply (Training or lobby practice): no read of the game's table during a match.
    if crate::runtime::scene::is_training() && buffs.cells.iter().any(|role| role[22] != 0) {
        let points = unsafe { read_aura_points() }.unwrap_or([f32::NAN; 3]);
        for (slot, value) in AURA_POINTS.iter().zip(points) {
            slot.store(value.to_bits(), std::sync::atomic::Ordering::Release);
        }
    }
}

unsafe fn read_aura_points() -> Option<[f32; 3]> {
    use crate::runtime::game;
    use super::tech_surfaces::{pointer, readable};
    if !game::granted(crate::model::sites_pkg3::STATE_LUCARIO_DAMAGE_TABLE_OFFSET) {
        return None;
    }
    // The game's percent routine at +0xc5c064 follows this singleton, profile and table.
    let singleton = pointer(game::text_base() + 0x52bc3b0)?;
    let profile = pointer(singleton.checked_add(0xa10)?)?;
    let table = pointer(profile.checked_add(0xe0)?)?;
    let first = table.checked_add(8)?;
    readable(first, 12).then(|| (first as *const [f32; 3]).read())
}

pub unsafe fn damage_preset(accessor: usize, preset: crate::model::state::buff_damage::Preset) -> Option<f32> {
    use crate::model::state::buff_damage::Preset::*;
    let index = match preset {
        TerryOff | TerryActive => {
            return crate::runtime::game::granted(crate::model::sites_pkg2::WORK_GET_PARAM_FLOAT_OFFSET)
                .then(|| natives::get_param_float(accessor, hash40("param_private"), 0x14240a5def));
        }
        AuraMinimum => 0,
        AuraNormal => 1,
        AuraMaximum => 2,
    };
    Some(f32::from_bits(AURA_POINTS[index].load(std::sync::atomic::Ordering::Acquire)))
}

/// A game constant, `None` when it did not resolve.
fn id(ids: &Table, c: C) -> Option<i32> {
    ids.resolved(c).then(|| ids.get(c))
}

unsafe fn follow(origin: crate::runtime::scene::Session, accessor: usize, ids: &Table, effect: &str, joint: u64, pos: [f32; 3], rot: [f32; 3], attribute: u32, lifetime: i32, handle: Option<C>) {
    if !super::states::origin_live(origin) { return; }
    let made = natives::effect_req_follow(accessor, hash40(effect), joint, &pos, &rot, 1.0, (false, attribute, 0, lifetime, 0, 0, false, false));
    if !super::states::origin_live(origin) { return; }
    if let Some(slot) = handle.and_then(|c| id(ids, c)) {
        natives::set_int(accessor, made as i32, slot);
    }
}

/// Resolve the other entry's current body on the game thread before accessing its ink module.
unsafe fn ink_opponent(origin: crate::runtime::scene::Session, entry: i32, accessor: usize) -> Option<usize> {
    if !natives::ACTIVE_CELL_GUARDED.load(std::sync::atomic::Ordering::Acquire) {
        return None;
    }
    let other = if entry == 0 { super::edge_juggle::cpu_entry() } else { 0 };
    let live = || super::states::origin_live(origin);
    // fighter_entry performs a native call. Recheck before reading the returned entry and body.
    let entry = crate::model::state::read_while_current(&live, || natives::fighter_entry(other))?;
    let foe = natives::fighter_accessor(natives::entry_active_body(entry));
    if foe == 0 || !live() { return None; }
    let object = natives::battle_object_id(foe);
    (foe != accessor && object >> 28 == 0 && n::object_is_active(object)
        && live() && n::object_accessor(object) == foe && live()).then_some(foe)
}

/// Execute a charge plan on one fighter (SPEC-state-02 §4).
///
/// # Safety
/// The charge sites passed their guards; `accessor` is a live fighter's module accessor.
pub unsafe fn run_charge(origin: crate::runtime::scene::Session, accessor: usize, fighter: usize, entry: i32, ids: &Table, plan: &Plan) {
    for step in plan.iter() {
        if !super::states::origin_live(origin) { return; }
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
                follow(origin, accessor, ids, effect, joint, pos, rot, attribute, lifetime, handle);
            }
            Step::Visual(Op::FollowRaw { effect, joint, lifetime, handle }) => {
                let made = natives::effect_req_follow(accessor, effect, joint, &[0.0; 3], &[0.0; 3], 1.0, (false, 0, 0, lifetime, 0, 0, false, false));
                if !super::states::origin_live(origin) { return; }
                if let Some(slot) = handle.and_then(|c| id(ids, c)) {
                    natives::set_int(accessor, made as i32, slot);
                }
            }
            Step::SheikNeedles(count) => {
                if let Some(article) = id(ids, C::SheikNeedleArticle) {
                    n::article_generate_enable(accessor, article);
                    if !super::states::origin_live(origin) { return; }
                    n::article_set_visibility(accessor, article, hash40("set_main"), hash40(charge::sheik_group(count)));
                }
            }
            Step::Visual(Op::Kill(c)) => {
                if let Some(slot) = id(ids, c) {
                    let handle = natives::get_int(accessor, slot);
                    if handle != 0 {
                        if !super::states::origin_live(origin) { return; }
                        natives::effect_kill(accessor, handle as u32);
                    }
                    if !super::states::origin_live(origin) { return; }
                    natives::set_int(accessor, 0, slot);
                }
            }
            Step::OlimarLine(line) => state_restore::olimar_respawn(origin, accessor, ids, &line),
            Step::SoraSpell(saved) => state_restore::sora_spell(origin, accessor, fighter, ids, saved),
            Step::RevengeTimerFromParam => {
                if let Some(slot) = id(ids, C::IncineroarRevengeTimer) {
                    let seconds = natives::get_param_float(accessor, hash40("param_special_lw"), 0x17_1f99_8cf9);
                    if !super::states::origin_live(origin) { return; }
                    natives::set_int(accessor, (seconds * 60.0) as i32, slot);
                }
            }
            Step::RevengeAura(joint) => {
                follow(origin, accessor, ids, "gaogaen_revenge_aura", joint, [0.0; 3], [0.0; 3], 32768, -1, None);
            }
            Step::Ink(ink) => n::inkling_change_ink(fighter, ink),
            Step::FoeInk(share) => {
                if let Some(foe) = ink_opponent(origin, entry, accessor) {
                    if !super::states::origin_live(origin) { return; }
                    n::ink_share(foe, share, natives::battle_object_id(accessor));
                }
            }
            Step::PunchKind(kind) => n::tantan_set_punch_kind(fighter, kind),
            Step::RobinHud => {
                if let Some(slot) = id(ids, C::RobinHudMagicKind) {
                    let kind = natives::get_int(accessor, slot);
                    if !super::states::origin_live(origin) { return; }
                    n::reflet_change_hud_kind(fighter, kind);
                }
            }
            Step::Steve(cells) => state_restore::steve_patch(origin, accessor, ids, &cells),
        }
    }
}

/// The common silencing of every `ApplyBuff` frame (SPEC-state-03 §4).
unsafe fn silence(origin: crate::runtime::scene::Session, accessor: usize, ids: &Table) {
    if !super::states::origin_live(origin) { return; }
    n::stop_all_sound(accessor);
    if !super::states::origin_live(origin) { return; }
    n::stop_rumble(accessor, false);
    if !super::states::origin_live(origin) { return; }
    n::set_sleep(accessor, false);
    for quake in [C::QuakeKindM, C::QuakeKindS] {
        if let Some(kind) = id(ids, quake) {
            if !super::states::origin_live(origin) { return; }
            n::camera_stop_quake(accessor, kind);
        }
    }
}

/// Execute one `ApplyBuff` frame's answer; `body` is the fighter's partner body the answer writes to (Nana, Luma), or 0.
///
/// # Safety
/// The buff sites passed their guards; `accessor` is a live fighter's module accessor (Cloud's limit gauge takes it too since
/// 1076ddc), `fighter` that fighter's object (the natives of the Limit clear, the dragon arm, Revenge and MP take it) and
/// `body` a live partner body or 0.
pub(super) unsafe fn run_buff(origin: crate::runtime::scene::Session, accessor: usize, fighter: usize, partner: Option<Actor>, entry: i32, ids: &Table, out: &BuffOut) {
    if !super::states::origin_live(origin) { return; }
    silence(origin, accessor, ids);
    if let Some(spell) = out.hero_cast {
        let command = match spell {
            Spell::Accelerate => C::HeroSpellAccelerate,
            Spell::Oomph => C::HeroSpellOomph,
            Spell::Psyche => C::HeroSpellPsyche,
            Spell::Bounce => C::HeroSpellBounce,
        };
        if let (Some(slot), Some(value), Some(status)) = (id(ids, C::HeroDecideCommand), id(ids, command), id(ids, C::HeroStatusSpecialLwStart)) {
            if !super::states::origin_live(origin) { return; }
            natives::set_int(accessor, value, slot);
            // `true` blocks shielding out of the cast.
            if !super::states::origin_live(origin) { return; }
            natives::change_status_force(accessor, status, true);
        }
    }
    if let Some(limit) = out.limit {
        if !super::states::origin_live(origin) { return; }
        n::cloud_limit_clear(fighter);
        if !super::states::origin_live(origin) { return; }
        n::cloud_add_limit(accessor, limit);
    }
    if out.add_rebel {
        if !super::states::origin_live(origin) { return; }
        n::jack_add_rebel(accessor, entry, 120.0);
    }
    if out.waft == Some(Waft::Empty) {
        if !super::states::origin_live(origin) { return; }
        n::wario_gass_reset(accessor);
    } else if let Some(level) = out.waft {
        let (param, level_c) = match level {
            Waft::Mini => ("gass_middle_time", C::WarioGassLevelM),
            Waft::Half => ("gass_large_time", C::WarioGassLevelL),
            _ => ("gass_max_time", C::WarioGassLevelFly),
        };
        if !super::states::origin_live(origin) { return; }
        let seconds = natives::get_param_float(accessor, hash40("param_special_lw"), hash40(param));
        if let (Some(count_id), Some(level_id), Some(level_value)) = (id(ids, C::WarioGassCount), id(ids, C::WarioGassLevel), id(ids, level_c)) {
            if !super::states::origin_live(origin) { return; }
            natives::set_int(accessor, (seconds * 60.0) as i32, count_id);
            if !super::states::origin_live(origin) { return; }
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
            if !super::states::origin_live(origin) { return; }
            natives::set_int(accessor, art_value, type_id);
            if !super::states::origin_live(origin) { return; }
            natives::set_int(accessor, 29, timer);
            if !super::states::origin_live(origin) { return; }
            n::work_on_flag(accessor, flag);
            if !super::states::origin_live(origin) { return; }
            natives::change_status_force(accessor, status, true);
        }
    }
    if out.wii_force {
        if let Some(status) = id(ids, C::WiiFitStatusSuccess) {
            if !super::states::origin_live(origin) { return; }
            natives::change_status_force(accessor, status, false);
        }
    }
    if let Some(rate) = out.motion_rate {
        if !super::states::origin_live(origin) { return; }
        n::motion_set_rate(accessor, rate);
    }
    if !super::states::origin_live(origin) { return; }
    match out.minmin {
        Some(true) => {
            let duration = n::get_param_int(accessor, 0xdf05c072b, 0xf4fd45d48);
            if !super::states::origin_live(origin) { return; }
            n::min_min_dragon_on(accessor, duration);
        }
        Some(false) => n::min_min_dragon_off(fighter),
        None => {}
    }
    if let Some(on) = out.rage {
        if !super::states::origin_live(origin) { return; }
        n::kazuya_set_rage(accessor, on);
    }
    if out.revenge_off {
        if !super::states::origin_live(origin) { return; }
        n::revenge_off(fighter);
    }
    if let Some(mp) = out.hero_mp {
        if !super::states::origin_live(origin) { return; }
        n::hero_set_sp(fighter, mp);
    }
    if let Some(bloom) = out.pikmin {
        if !super::states::origin_live(origin) { return; }
        state_restore::olimar_bloom(origin, accessor, ids, bloom);
    }
    let hud = [C::BanjoFeathers, C::BanjoHudFrame, C::BanjoHudEffect].map(|c| id(ids, c));
    if let (Some(count), [Some(remain), Some(frame), Some(handle)]) = (out.feathers, hud) {
        // The counter over Banjo's head re-reads the count each frame; a fresh one is drawn (at full size: he is buffing)
        // while its frame count runs (`param_special_s`, 90), as at his spawn.
        if !super::states::origin_live(origin) { return; }
        natives::set_int(accessor, count, remain);
        if !super::states::origin_live(origin) { return; }
        let old = natives::get_int(accessor, handle);
        if old != 0 {
            if !super::states::origin_live(origin) { return; }
            natives::effect_kill(accessor, old as u32);
            if !super::states::origin_live(origin) { return; }
            natives::set_int(accessor, 0, handle);
        }
        if !super::states::origin_live(origin) { return; }
        let shown = n::get_param_int(accessor, hash40("param_special_s"), 0x11f8ea9ff1);
        if !super::states::origin_live(origin) { return; }
        natives::set_int(accessor, shown, frame);
    }
    if let Some(partner) = partner {
        let body = partner.accessor;
        if let (Some(life), Some(slot)) = (out.doyle_life, id(ids, C::DoyleLife)) {
            if !partner.live() { return; }
            natives::set_float(body, life, slot);
        }
        if let Some(damage) = out.body_damage {
            if !partner.live() { return; }
            set_damage_current(body, damage, &|| partner.live());
        }
        if let (true, Some(dead)) = (out.luma_away, id(ids, C::TicoDead)) {
            if !partner.live() { return; }
            natives::change_status_force(body, dead, false);
        }
        if let (Some(frames), Some(slot)) = (out.luma_wait, id(ids, C::TicoStandbyFrame)) {
            if !partner.live() { return; }
            natives::set_int(body, frames, slot);
        }
    }
    run_charge(origin, accessor, fighter, entry, ids, &out.plan);
}

/// Heal a body's damage, then add `target` percent (the load's damage rule).
///
/// # Safety
/// `accessor` is a live fighter's or weapon's module accessor.
pub unsafe fn set_damage(origin: crate::runtime::scene::Session, accessor: usize, target: f32) {
    set_damage_current(accessor, target, &|| super::states::origin_live(origin));
}

unsafe fn set_damage_current(accessor: usize, target: f32, live: &dyn Fn() -> bool) {
    if !live() { return; }
    let current = natives::damage(accessor, 0);
    if !live() { return; }
    n::heal(accessor, -current);
    if !live() { return; }
    n::add_damage(accessor, target);
}

/// Popo's active Nana accessor, or 0 when there is no matching body.
///
/// # Safety
/// `popo` is Popo's live module accessor.
pub(super) unsafe fn nana(popo: Actor, ids: &Table) -> Option<Actor> {
    use crate::model::state::read_while_current;
    let partner = id(ids, C::PopoPartner)?;
    let entry = id(ids, C::WorkIntEntryId)?;
    let live = || popo.live();
    let object = read_while_current(&live, || natives::get_int(popo.accessor, partner))? as u32;
    if object >> 28 != 0 { return None; }
    let nana = popo.related(object)?;
    let pair = || popo.live() && nana.live();
    if nana.accessor == popo.accessor || !ids.is(C::KindNana, read_while_current(&pair, || n::object_kind(nana.accessor))?) {
        return None;
    }
    let child_entry = read_while_current(&pair, || natives::get_int(nana.accessor, entry))?;
    let parent_entry = read_while_current(&pair, || natives::get_int(popo.accessor, entry))?;
    (child_entry == parent_entry).then_some(nana)
}

/// Resolve an article of the requested kind while its owner and object remain current.
pub(super) unsafe fn live_article(owner: Actor, ids: &Table, article: C, kind: C) -> Option<Actor> {
    use crate::model::state::read_while_current;
    let slot = id(ids, article)?;
    let live = || owner.live();
    if !read_while_current(&live, || n::article_is_exist(owner.accessor, slot))? { return None; }
    let article = read_while_current(&live, || n::article_get(owner.accessor, slot))?;
    if article == 0 { return None; }
    let object = read_while_current(&live, || n::article_object_id(article))?;
    if object >> 28 != 1 { return None; }
    let child = owner.related(object)?;
    let actual = read_while_current(&|| owner.live() && child.live(), || n::object_kind(child.accessor))?;
    ids.is(kind, actual).then_some(child)
}

/// Rosalina's linked Luma and its current status.
pub(super) unsafe fn luma(rosalina: Actor, ids: &Table) -> (Option<Actor>, Luma) {
    use crate::model::state::read_while_current;
    let [Some(standby), Some(dead), Some(_), Some(dead_parent)] =
        [C::TicoStandby, C::TicoDead, C::TicoStandbyFrame, C::TicoDeadParent].map(|c| id(ids, c))
    else { return (None, Luma::Gone); };
    let Some(tico) = live_article(rosalina, ids, C::ArticleRosalinaTico, C::KindRosalinaTico) else { return (None, Luma::Gone); };
    let current = || rosalina.live() && tico.live();
    let Some(status) = read_while_current(&current, || natives::status_kind(tico.accessor)) else { return (None, Luma::Gone); };
    if status < 0 { return (None, Luma::Gone); }
    let state = if status == standby && read_while_current(&current, || natives::is_flag(tico.accessor, dead_parent)) == Some(false) {
        Luma::Away
    } else if status <= dead { Luma::Busy } else { Luma::Live };
    if current() { (Some(tico), state) } else { (None, Luma::Gone) }
}
