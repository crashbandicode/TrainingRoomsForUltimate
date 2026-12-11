//! Optional P1-article boundary of both practice games (rc.15: Break the Targets and Eggs-ercise; docs/DECISIONS.md): a
//! rejected accessor guard leaves melee and Hitbox installed.
use std::sync::atomic::{AtomicBool, Ordering};

use crate::model::btt::{self, Search};
use crate::model::eggs;
use crate::model::hit_streak::{Motion, Streak};
use crate::model::trace_hit;
use crate::engine::seams::native_fields as fields;
use crate::runtime::{game, state_natives};
use game::natives;
use super::hitbox;

static READY: AtomicBool = AtomicBool::new(false);
pub fn set_ready(on: bool) { READY.store(on, Ordering::Release); }
pub fn ready() -> bool { READY.load(Ordering::Acquire) }

/// # Safety
/// A live guarded fighter accessor and its article ID.
unsafe fn active_article(article: usize) -> Option<(u32, usize)> {
    btt::pointer_ok(article).then_some(())?;
    let id = state_natives::article_object_id(article);
    state_natives::object_is_active(id).then_some(())?;
    let at = state_natives::object_accessor(id);
    btt::pointer_ok(at).then_some((id, at))
}

/// Observe attack boundaries and owned live weapons before the target-scoring pass.
/// # Safety
/// Called on the game thread with a live fighter accessor.
pub(super) unsafe fn sample(streak: &mut Streak, owner: hitbox::CollisionFighter, damaging: bool, nested: bool, discs: bool) -> Option<(u32, usize)> {
    if !discs && !Streak::enabled(streak) {
        return None;
    }
    let id = owner.life.id;
    let live = || owner.collision_live();
    use crate::model::state::read_while_current;
    let mut motion = Motion {
        status: read_while_current(&live, || game::natives::status_kind(owner.accessor))?,
        kind: read_while_current(&live, || game::natives::motion_kind(owner.accessor))?,
        frame: read_while_current(&live, || game::natives::motion_frame(owner.accessor))?,
    };
    // The looping rapid jab and its finishing animation are one attack.
    let rapid = crate::model::hash40::hash40("attack_100");
    if [rapid, crate::model::hash40::hash40("attack_100_start"), crate::model::hash40::hash40("attack_100_end")].contains(&motion.kind) {
        motion.kind = rapid;
        motion.frame = 0.0;
    }
    let body = streak.begin(id, motion, damaging);
    if Streak::enabled(streak) { observe_articles(streak, owner, body, nested); }
    live().then_some((id, body))
}

/// Enumerate live article records until the visitor accepts one. The guarded
/// path checks the nullable ArticleModule before using it on a weapon.
#[inline(never)]
unsafe fn visit_ring(owner: usize, guarded: bool, current: &dyn Fn() -> bool, visit: &mut dyn FnMut(usize) -> bool) -> bool {
    if !current() { return false; }
    if guarded {
        let Some(module) = fields::child(owner, 0x98) else { return false; };
        if fields::read::<usize>(module, 0) != Some(game::text_base() + 0x4f6a230)
            || !fields::read::<i32>(module, 0x20).is_some_and(|count| count > 0)
        {
            return false;
        }
    }
    for kind in 0..crate::model::state::ids::ARTICLE_COUNT {
        for ordinal in 0.. {
            if !current() { return false; }
            let article = state_natives::article_get_from_no(owner, kind, ordinal);
            if !current() { return false; }
            if article == 0 { break; }
            if visit(article) { return true; }
        }
    }
    false
}


unsafe fn owned_article(article: usize, parent: u32, root: u32) -> Option<(u32, usize)> {
    if !btt::pointer_ok(article) || !fields::object(article) {
        return None;
    }
    let base = game::text_base();
    let table = fields::read::<usize>(article, 0)?;
    if table != base + 0x5071a40 && table != base + 0x5186a58 {
        return None;
    }
    let (id, at) = active_article(article)?;
    if !matches!(id >> 28, 1 | 4)
        || !fields::object(at)
        || natives::battle_object_id(at) != id
    {
        return None;
    }
    trace_hit::owned_by(root, parent, hitbox::trace_combat_owner(at)?).then_some((id, at))
}

/// Keep an active source unless the optional accessor proves it was replaced.
pub(super) unsafe fn retains_trace_source(source: trace_hit::Source) -> bool {
    if !READY.load(Ordering::Acquire) { return true; }
    let at = state_natives::object_accessor(source.object);
    at == 0 || at == source.accessor
}

/// Ownership of a live command issuer. The one permitted intermediate object
/// must be a live article that itself belongs to Player 1.
pub(super) unsafe fn owns_trace_issuer(root: u32, issuer: u32, at: usize) -> Option<()> {
    if !READY.load(Ordering::Acquire) { return None; }
    let owner = hitbox::trace_combat_owner(at)?;
    if owner != root {
        if !matches!(owner >> 28, 1 | 4) || owner == issuer || !state_natives::object_is_active(owner) {
            return None;
        }
        let parent = state_natives::object_accessor(owner);
        if !btt::pointer_ok(parent) || !fields::object(parent) || natives::battle_object_id(parent) != owner
            || hitbox::trace_combat_owner(parent)? != root
        {
            return None;
        }
    }
    #[cfg(feature = "diag")]
    crate::runtime::diag_reload::path_event(34, u64::from(issuer), [0.0; 2], u64::from(owner), u64::from(root));
    Some(())
}

/// The pool and ring keep their original order. The command receipts then
/// supply sources which ArticleModule does not expose, such as Thunder segments.
#[inline(never)]
pub(super) unsafe fn visit_articles(owner: usize, nested: bool, include_receipts: bool,
    current: &dyn Fn() -> bool, visit: &mut dyn FnMut(u32, usize, &dyn Fn() -> bool) -> bool) -> Option<bool> {
    if !READY.load(Ordering::Acquire) { return Some(false); }
    if !current() { return None; }
    let root = natives::battle_object_id(owner);
    let epoch = hitbox::trace_receipt_epoch();
    let mut sources = [trace_hit::Source::EMPTY; trace_hit::WRITE_LIMIT];
    let count = if include_receipts { hitbox::trace_projectile_receipts(epoch, &mut sources) } else { Some(0) };
    let sources = &mut sources[..count.unwrap_or(0)];
    let pool = crate::engine::seams::article_pool::read(owner, game::text_base());
    let mut visit_current = |id, at| {
        let article_live = || current() && state_natives::object_is_active(id) && current()
            && state_natives::object_accessor(id) == at && current();
        article_live() && visit(id, at, &article_live)
    };
    let mut visit_native = |id, at| {
        if let Some(source) = sources.iter_mut().find(|source| source.object == id && source.accessor == at) {
            source.accessor = 0;
        }
        visit_current(id, at)
    };
    let mut visit_root = |article| {
        if !current() { return false; }
        let active = if nested { owned_article(article, root, root) } else { active_article(article) };
        let Some((id, at)) = active else { return false; };
        let live = || current() && state_natives::object_accessor(id) == at && current();
        if !live() { return false; }
        visit_native(id, at) || (nested && visit_ring(at, true, &live, &mut |child| {
            owned_article(child, id, root).is_some_and(|(id, at)| live() && visit_native(id, at))
        }))
    };
    for &article in pool.iter().flatten() {
        if !current() { return None; }
        if crate::engine::seams::article_pool::read(owner, game::text_base()).contains(&Some(article))
            && visit_root(article) { return Some(true); }
    }
    if visit_ring(owner, nested, current, &mut |article| {
        (!nested || !pool.contains(&Some(article))) && visit_root(article)
    }) {
        return Some(true);
    }

    for &source in sources.iter() {
        if !current() { return None; }
        if source.accessor == 0 || source.epoch != hitbox::trace_receipt_epoch()
            || !state_natives::object_is_active(source.object)
        {
            continue;
        }
        let at = state_natives::object_accessor(source.object);
        if !current() || at != source.accessor || !btt::pointer_ok(at) || !fields::object(at)
            || natives::battle_object_id(at) != source.object || owns_trace_issuer(root, source.object, at).is_none()
        {
            continue;
        }
        if visit_current(source.object, at) { return Some(true); }
    }
    count.map(|_| false)
}

unsafe fn hits(at: usize, nested: bool, live: &dyn Fn() -> bool) -> ([eggs::Hit; crate::model::hitbox::SLOTS as usize], usize) {
    if nested { hitbox::guarded_object_hits(at, live) } else { hitbox::object_hits_for(at, live) }
}

/// This part of the observation runs only when the existing article-accessor guards passed.
unsafe fn observe_articles(streak: &mut Streak, owner: hitbox::CollisionFighter, body: usize, nested: bool) {
    if !READY.load(Ordering::Acquire) { return; }
    let _ = visit_articles(owner.accessor, nested, false, &|| owner.collision_live(), &mut |id, at, live| {
        streak.projectile(body, id, || {
            let (hits, n) = hits(at, nested, live);
            hits[..n].iter().any(|h| h.3 > 0.0)
        });
        false
    });
}

/// The damaging object and depth of a qualifying hit among the owner's live articles.
/// # Safety
/// Called on the game thread with a live fighter accessor.
pub(super) unsafe fn hit(owner: hitbox::CollisionFighter, spot: [f32; 2], rule: u8, aerial: bool, enabled: bool, search: Search, nested: bool, available: &mut dyn FnMut(u32) -> bool) -> Option<(u32, f32)> {
    if !READY.load(Ordering::Acquire) || !enabled || search == Search::Off { return None; }
    let mut best = None;
    let _ = visit_articles(owner.accessor, nested, false, &|| owner.collision_live(), &mut |id, at, live| {
        if !available(id) { return false; }
        let (hits, n) = hits(at, nested, live);
        #[cfg(feature = "diag")]
        if hits[..n].iter().any(|h| h.3 > 0.0 && eggs::breaks(eggs::ANY, false, h, spot)) {
            crate::runtime::diag_log::diagnostic(format_args!("[Btt] projectile id={id:#x} owner={:#x} at={at:#x} hits={n} target={spot:?} rule={rule}", owner.accessor));
        }
        for hit in &hits[..n] {
            if hit.3 <= 0.0 || !eggs::counts(rule, aerial, hit.3) { continue; }
            if let Some(depth) = eggs::depth(hit, spot) {
                if best.is_none_or(|(_, previous)| depth > previous) {
                    best = Some((id, depth));
                }
                if search == Search::First { return true; }
            }
        }
        false
    });
    owner.collision_live().then_some(best).flatten()
}
