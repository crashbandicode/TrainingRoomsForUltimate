//! The temporary rule flags that force Sephiroth's wing belong to one fighter.
use super::{konst, n, natives, scene, BuffKind, Raw, C, UNRESOLVED};
use crate::runtime::features::native_loan::BorrowAccess;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering};

struct Wing {
    access: BorrowAccess,
    session: AtomicU64,
    object: AtomicU32,
    accessor: AtomicUsize,
    raised: AtomicU8,
}

impl Wing {
    const fn new() -> Self {
        Self { access: BorrowAccess::new(), session: AtomicU64::new(0), object: AtomicU32::new(0),
            accessor: AtomicUsize::new(0), raised: AtomicU8::new(0) }
    }

    unsafe fn return_raised_wing_flags(&self, owner: scene::Session) {
        if self.session.load(Ordering::Acquire) != owner.serial() { return; }
        let raised = self.raised.swap(0, Ordering::AcqRel);
        let object = self.object.load(Ordering::Acquire);
        let accessor = self.accessor.load(Ordering::Acquire);
        for (i, flag) in flags().into_iter().enumerate() {
            if raised & (1 << i) != 0 && flag != UNRESOLVED && same_actor(owner, object, accessor, true)
                && natives::is_flag(accessor, flag) && same_actor(owner, object, accessor, true) {
                natives::set_flag(accessor, false, flag);
            }
        }
    }
}

static WINGS: [Wing; 2] = [const { Wing::new() }; 2];

fn flags() -> [i32; 2] { [C::SephirothRuleHp, C::SephirothSuddenDeath].map(konst) }

fn permission(owner: scene::Session, returning: bool) -> bool {
    if scene::receipt() == Some(owner) { return true; }
    returning && scene::can_return_to(owner) && match owner.scene() {
        crate::model::scene::Scene::Training => scene::is_native_training(),
        crate::model::scene::Scene::Lobby => scene::waiting_room_now(),
    } && scene::can_return_to(owner)
}

unsafe fn same_actor(owner: scene::Session, object: u32, accessor: usize, returning: bool) -> bool {
    accessor != 0 && permission(owner, returning) && n::object_is_active(object)
        && n::object_accessor(object) == accessor && natives::battle_object_id(accessor) == object
        && natives::fighter_kind(accessor) == Some(BuffKind::Sephiroth as i32) && permission(owner, returning)
}

pub(super) unsafe fn update(owner: scene::Session, raw: &Raw, raise: bool, release: bool) {
    if !raise && !release { return; }
    let wing = &WINGS[raw.role.index()];
    let Some(_use) = wing.access.enter(|| wing.return_raised_wing_flags(owner)) else { return; };
    if !same_actor(owner, raw.object_id, raw.accessor, false) { return; }
    if raise {
        if wing.session.load(Ordering::Acquire) == owner.serial() && wing.object.load(Ordering::Acquire) != raw.object_id {
            wing.return_raised_wing_flags(owner);
        }
        if wing.session.swap(owner.serial(), Ordering::AcqRel) != owner.serial() { wing.raised.store(0, Ordering::Release); }
        wing.object.store(raw.object_id, Ordering::Release);
        wing.accessor.store(raw.accessor, Ordering::Release);
        for (i, flag) in flags().into_iter().enumerate() {
            if flag != UNRESOLVED && same_actor(owner, raw.object_id, raw.accessor, false)
                && !natives::is_flag(raw.accessor, flag) && same_actor(owner, raw.object_id, raw.accessor, false) {
                wing.raised.fetch_or(1 << i, Ordering::AcqRel);
                natives::set_flag(raw.accessor, true, flag);
            }
        }
    }
    if release { wing.return_raised_wing_flags(owner); }
}

pub(super) fn unwind(owner: scene::Session, slot: usize, object: u32) {
    let wing = &WINGS[slot];
    if wing.session.load(Ordering::Acquire) != owner.serial() || wing.object.load(Ordering::Acquire) != object { return; }
    wing.access.return_loan(|| unsafe { wing.return_raised_wing_flags(owner) });
}

pub(super) fn end(owner: scene::Session) {
    if !super::ACTIVE.load(Ordering::Acquire) { return; }
    for wing in &WINGS {
        wing.access.return_loan(|| unsafe { wing.return_raised_wing_flags(owner) });
    }
}
