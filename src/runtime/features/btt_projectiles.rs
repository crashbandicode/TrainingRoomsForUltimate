//! Optional P1-article boundary of both practice games (rc.15: Break the Targets and Eggs-ercise; docs/DECISIONS.md): a
//! rejected accessor guard leaves melee and Hitbox installed.
use std::sync::atomic::{AtomicBool, Ordering};

use crate::model::btt::{self, Search};
#[cfg(feature = "diag")]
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
pub unsafe fn sample(streak: &mut Streak, owner: usize, damaging: bool, nested: bool) -> Option<(u32, usize)> {
    if !streak.enabled() {
        return None;
    }
    let id = (*(owner as *const smash::app::BattleObjectModuleAccessor)).battle_object_id;
    let mut motion = Motion {
        status: game::natives::status_kind(owner),
        kind: game::natives::motion_kind(owner),
        frame: game::natives::motion_frame(owner),
    };
    // The looping rapid jab and its finishing animation are one attack.
    let rapid = crate::model::hash40::hash40("attack_100");
    if [rapid, crate::model::hash40::hash40("attack_100_start"), crate::model::hash40::hash40("attack_100_end")].contains(&motion.kind) {
        motion.kind = rapid;
        motion.frame = 0.0;
    }
    let body = streak.begin(id, motion, damaging);
    observe_articles(streak, owner, body, nested);
    Some((id, body))
}

/// The guarded ring is the root fighter's or an article's own (R1 Q3). The type check
/// precedes dispatch, since an accessor can have a null or different ArticleModule.
unsafe fn ring(owner: usize) -> impl Iterator<Item = usize> {
    let has_articles = fields::child(owner, 0x98).is_some_and(|module| {
        fields::read::<usize>(module, 0) == Some(game::text_base() + 0x4f6a230)
            && fields::read::<i32>(module, 0x20).is_some_and(|count| count > 0)
    });
    crate::model::hitbox::article_instances(has_articles, move |kind, ordinal| {
        state_natives::article_get_from_no(owner, kind, ordinal)
    })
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

/// Ownership of a live command issuer. The one permitted intermediate object
/// must be a live article that itself belongs to Player 1.
pub(super) unsafe fn owns_trace_issuer(root: u32, issuer: u32, at: usize) -> Option<()> {
    if !READY.load(Ordering::Acquire) { return None; }
    let owner = hitbox::trace_combat_owner(at)?;
    if owner == root { return Some(()); }
    if !matches!(owner >> 28, 1 | 4) || owner == issuer || !state_natives::object_is_active(owner) {
        return None;
    }
    let parent = state_natives::object_accessor(owner);
    if !btt::pointer_ok(parent) || !fields::object(parent) || natives::battle_object_id(parent) != owner {
        return None;
    }
    (hitbox::trace_combat_owner(parent)? == root).then_some(())
}

/// A single P1-owned level plus each top-level article's live children. The root's
/// pool supplements its ring for fired articles. The nested walk stops at the child.
pub(super) unsafe fn owned_articles(owner: usize) -> impl Iterator<Item = (u32, usize)> {
    let owner = if !READY.load(Ordering::Acquire) { None } else { Some(owner) };
    owner.into_iter().flat_map(|owner| {
        let root = natives::battle_object_id(owner);
        let pool = crate::engine::seams::article_pool::read(owner, game::text_base());
        let current = ring(owner);
        let root_articles = pool.into_iter().flatten().chain(current.filter(move |p| !pool.contains(&Some(*p))));
        root_articles
            .filter_map(move |article| owned_article(article, root, root))
            .flat_map(move |(parent, accessor)| {
                let children = ring(accessor).filter_map(move |child| owned_article(child, parent, root));
                std::iter::once((parent, accessor)).chain(children)
            })
    })
}

/// This part of the observation runs only when the existing article-accessor guards passed.
unsafe fn observe_articles(streak: &mut Streak, owner: usize, body: usize, nested: bool) {
    if !READY.load(Ordering::Acquire) { return; }
    let mut observe = |(id, at)| {
        streak.projectile(body, id, || {
            let (hits, n) = if nested { hitbox::guarded_object_hits(at) } else { hitbox::object_hits(at) };
            hits[..n].iter().any(|h| h.3 > 0.0)
        });
    };
    if nested {
        owned_articles(owner).for_each(observe);
    } else {
        let pool = crate::engine::seams::article_pool::read(owner, game::text_base());
        let current = crate::model::hitbox::article_instances(true, |kind, ordinal| state_natives::article_get_from_no(owner, kind, ordinal));
        for (id, at) in pool.into_iter().flatten().chain(current).filter_map(|article| active_article(article)) {
            observe((id, at));
        }
    }
}

/// The damaging object and depth of a qualifying hit among the owner's live articles.
/// # Safety
/// Called on the game thread with a live fighter accessor.
pub unsafe fn hit(owner: usize, spot: [f32; 2], rule: u8, aerial: bool, enabled: bool, search: Search, nested: bool) -> Option<(u32, f32)> {
    if !READY.load(Ordering::Acquire) || !enabled { return None; }
    let read = |at| {
        let (hits, n) = if nested { hitbox::guarded_object_hits(at) } else { hitbox::object_hits(at) };
        #[cfg(feature = "diag")]
        if hits[..n].iter().any(|h| h.3 > 0.0 && eggs::breaks(eggs::ANY, false, h, spot)) {
            let id = natives::battle_object_id(at);
            crate::runtime::diag_log::diagnostic(format_args!("[Btt] projectile id={id:#x} owner={owner:#x} at={at:#x} hits={n} target={spot:?} rule={rule}"));
        }
        Some((hits, n))
    };
    if nested {
        return btt::projectile_contact(search, rule, aerial, spot, owned_articles(owner).map(|(_, at)| at),
            |_, _| 0, read).map(|(at, depth)| (natives::battle_object_id(at), depth));
    }
    let pool = crate::engine::seams::article_pool::read(owner, game::text_base());
    btt::projectile_contact(search, rule, aerial, spot, pool.into_iter().flatten(),
        |kind, ordinal| state_natives::article_get_from_no(owner, kind, ordinal),
        |article| read(active_article(article)?.1)).map(|(article, depth)| (state_natives::article_object_id(article), depth))
}
