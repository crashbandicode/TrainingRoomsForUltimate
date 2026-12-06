//! Return only the player's two cursor flags whose original bits were read from the same body.
use super::{FrameOwner, natives, FighterKey, UNRESOLVED};
use crate::model::cpu::ids::C;
use crate::model::cpu::hide::TagFlag;
use crate::model::{sites_pkg2, sites_pkg3};
use crate::runtime::features::{cpu::konst, native_loan::BorrowAccess};
use crate::runtime::{game, scene, state_natives as native};
use hos_lock::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy)]
struct Tags {
    session: scene::Session,
    object: u32,
    accessor: usize,
    entry_epoch: u64,
    flags: [Option<TagFlag>; 2],
}

struct Body { access: BorrowAccess, held: Mutex<Option<Tags>> }
static BODIES: [Body; FighterKey::COUNT] = [const { Body { access: BorrowAccess::new(), held: Mutex::new(None) } }; FighterKey::COUNT];
static EPOCH: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];

pub(super) fn invalidate(entry: u32) {
    if let Some(epoch) = EPOCH.get(entry as usize) { epoch.fetch_add(1, Ordering::AcqRel); }
}

fn returning(owner: scene::Session) -> bool {
    if scene::receipt() == Some(owner) { return true; }
    scene::can_return_to(owner) && match owner.scene() {
        crate::model::scene::Scene::Training => scene::is_native_training(),
        crate::model::scene::Scene::Lobby => scene::waiting_room_now(),
    } && scene::can_return_to(owner)
}

impl Tags {
    unsafe fn same_body(self, slot: usize) -> bool {
        let epoch = &EPOCH[slot / 2];
        epoch.load(Ordering::Acquire) == self.entry_epoch && returning(self.session)
            && native::object_is_active(self.object) && epoch.load(Ordering::Acquire) == self.entry_epoch
            && native::object_accessor(self.object) == self.accessor && returning(self.session)
            && epoch.load(Ordering::Acquire) == self.entry_epoch
            && natives::battle_object_id(self.accessor) == self.object
    }

    unsafe fn restore(self, slot: usize) {
        let ids = [C::WorkFlagCursor, C::WorkFlagNameCursor].map(konst);
        for (flag, change) in ids.into_iter().zip(self.flags) {
            let Some(change) = change else { continue };
            if flag == UNRESOLVED || !self.same_body(slot) { continue; }
            if let Some(before) = change.return_value(natives::is_flag(self.accessor, flag)) {
                if self.same_body(slot) { natives::set_flag(self.accessor, before, flag); }
            }
        }
    }
}

impl Body {
    fn take_for(&self, owner: scene::Session) -> Option<Tags> {
        self.held.try_lock()?.take_if(|r| r.session == owner)
    }

    unsafe fn restore(&self, slot: usize, owner: scene::Session) {
        if let Some(record) = self.take_for(owner) { record.restore(slot); }
    }
}

pub(super) unsafe fn set(owner: FrameOwner, flag_slot: usize, flag: i32, shown: bool) {
    let Some(slot) = owner.body_slot() else { return };
    let body = &BODIES[slot];
    let Some(_lease) = body.access.enter(|| body.restore(slot, owner.session)) else { return };
    if ![sites_pkg2::WORK_IS_FLAG_OFFSET, sites_pkg2::WORK_SET_FLAG_OFFSET,
        sites_pkg3::STATE_OBJECT_IS_ACTIVE_OFFSET, sites_pkg3::STATE_OBJECT_MODULE_ACCESSOR_OFFSET].into_iter().all(game::granted) { return; }
    let epoch = &EPOCH[slot / 2];
    let entry_epoch = epoch.load(Ordering::Acquire);
    let Some(accessor) = owner.accessor() else { return };
    let object = natives::battle_object_id(accessor);
    let new_record = || Tags { session: owner.session, entry_epoch, object, accessor, flags: [None; 2] };
    let previous = body.held.try_lock().and_then(|slot| *slot);
    let mut record = match previous {
        Some(old) if old.session == owner.session && old.entry_epoch == entry_epoch && old.object == object && old.accessor == accessor => old,
        Some(old) => { old.restore(slot); new_record() }
        None => new_record(),
    };
    if owner.accessor() != Some(accessor) { return; }
    let observed = natives::is_flag(accessor, flag);
    if owner.accessor() != Some(accessor) || epoch.load(Ordering::Acquire) != entry_epoch { return; }
    natives::set_flag(accessor, shown, flag);
    record.flags[flag_slot] = TagFlag::after_write(record.flags[flag_slot], observed, shown);
    if let Some(mut held) = body.held.try_lock() {
        *held = record.flags.iter().any(Option::is_some).then_some(record);
    }
}

pub(super) fn end(owner: scene::Session) {
    for (slot, body) in BODIES.iter().enumerate() {
        body.access.return_loan(|| unsafe { body.restore(slot, owner) });
    }
}
