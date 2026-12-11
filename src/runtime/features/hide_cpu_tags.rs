//! Return canonical visible body state and the original cursor bits to the same live fighter.
use super::{FrameOwner, natives, FighterKey, UNRESOLVED};
use crate::model::cpu::ids::C;
use crate::model::cpu::hide::TagFlag;
use crate::model::sites_pkg2;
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
    hidden: u8,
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
    /// Call only with this record's current live accessor, on the game's body pass/return.
    unsafe fn shield(&mut self, hidden: bool) {
        use crate::engine::seams::native_fields::{child, read};
        use super::hide::SHIELD_SLEEP;
        const IMPLEMENTATION: usize = 0x4c6cd0;
        if !hidden && self.hidden & 0x80 == 0 { return; }
        let base = game::text_base();
        let asleep = (|| {
            (game::granted(SHIELD_SLEEP.offset) && game::read_window(SHIELD_SLEEP.offset) == SHIELD_SLEEP.guard
                && crate::model::late_hud::fnv1a64(&game::read_window(IMPLEMENTATION)) == 0x70e75b4acabc5247).then_some(())?;
            let module = child(self.accessor, 0x100)?;
            (read::<usize>(child(module, 0)?, 0x1d0)? == base + IMPLEMENTATION).then_some(())?;
            read::<u8>(module, 0x7f)
        })();
        if let Some(sleep) = super::hide::shield_step(&mut self.hidden, hidden, asleep) {
            let call: extern "C" fn(usize, bool) = std::mem::transmute(base + SHIELD_SLEEP.offset);
            call(self.accessor, sleep);
        }
    }

    unsafe fn same_body(self, slot: usize) -> bool {
        let epoch = &EPOCH[slot / 2];
        epoch.load(Ordering::Acquire) == self.entry_epoch && returning(self.session)
            && native::object_is_active(self.object) && epoch.load(Ordering::Acquire) == self.entry_epoch
            && native::object_accessor(self.object) == self.accessor && returning(self.session)
            && epoch.load(Ordering::Acquire) == self.entry_epoch
            && natives::battle_object_id(self.accessor) == self.object
    }

    unsafe fn return_body_fields(mut self, slot: usize) {
        if !identity_grants() { return; }
        let base = super::BASE.load(Ordering::Acquire);
        if base != 0 {
            super::hide::return_body(self.hidden, &super::NATIVES, || self.same_body(slot), |offset, [a, b]| {
                let call: extern "C" fn(usize, usize, usize) = std::mem::transmute(base + offset);
                call(self.accessor, a, b);
            });
            if self.hidden & 0x80 != 0 && self.same_body(slot) { self.shield(false); }
        }
        if !cursor_grants() { return; }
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

    unsafe fn return_held_fields(&self, slot: usize, owner: scene::Session) {
        if let Some(record) = self.take_for(owner) { record.return_body_fields(slot); }
    }
}

pub(super) fn identity_grants() -> bool {
    object_activity_granted() && object_accessor_granted()
}

fn object_activity_granted() -> bool {
    game::granted(crate::model::sites_pkg3::STATE_OBJECT_IS_ACTIVE_OFFSET)
}

fn object_accessor_granted() -> bool {
    game::granted(crate::model::sites_pkg3::STATE_OBJECT_MODULE_ACCESSOR_OFFSET)
}

fn cursor_grants() -> bool {
    game::granted(sites_pkg2::WORK_IS_FLAG_OFFSET) && game::granted(sites_pkg2::WORK_SET_FLAG_OFFSET)
}

unsafe fn with_record(owner: FrameOwner, action: impl FnOnce(&mut Tags) -> Option<()>) -> Option<()> {
    let slot = owner.body_slot()?;
    let body = &BODIES[slot];
    let _lease = body.access.enter(|| body.return_held_fields(slot, owner.session))?;
    if !identity_grants() { return Some(()); }
    let epoch = &EPOCH[slot / 2];
    let entry_epoch = epoch.load(Ordering::Acquire);
    let accessor = owner.accessor()?;
    let object = natives::battle_object_id(accessor);
    let new_record = || Tags { session: owner.session, entry_epoch, object, accessor, flags: [None; 2], hidden: 0 };
    let previous = *body.held.try_lock()?;
    let mut record = match previous {
        Some(old) if old.session == owner.session && old.entry_epoch == entry_epoch && old.object == object && old.accessor == accessor => old,
        Some(old) => { old.return_body_fields(slot); new_record() }
        None => new_record(),
    };
    let current = owner.hide_frame_current();
    let result = if super::hide::current_body(&mut record.hidden, epoch.load(Ordering::Acquire) == entry_epoch, current) {
        action(&mut record)
    } else { None };
    if let Some(mut held) = body.held.try_lock() {
        *held = (record.hidden != 0 || record.flags.iter().any(Option::is_some)).then_some(record);
    }
    result
}

unsafe fn set_flag(record: &mut Tags, owner: FrameOwner, index: usize, flag: i32, shown: bool) -> Option<()> {
    if !cursor_grants() { return Some(()); }
    let observed = natives::is_flag(owner.accessor()?, flag);
    natives::set_flag(owner.accessor()?, shown, flag);
    record.flags[index] = TagFlag::after_write(record.flags[index], observed, shown);
    Some(())
}

pub(super) unsafe fn set(owner: FrameOwner, index: usize, flag: i32, shown: bool) {
    let _ = with_record(owner, |record| set_flag(record, owner, index, flag, shown));
}

pub(super) unsafe fn retry_show(owner: FrameOwner, base: usize, flags: [i32; 2]) -> Option<()> {
    let held = *BODIES[owner.body_slot()?].held.try_lock()?;
    if held.is_some_and(|r| r.session == owner.session && r.hidden & super::hide::SHOW_DUE != 0) {
        body_step(owner, base, None, flags)?;
    }
    Some(())
}

pub(super) unsafe fn body_step(owner: FrameOwner, base: usize, edge: Option<bool>, flags: [i32; 2]) -> Option<()> {
    with_record(owner, |record| {
        let Some(hidden) = super::hide::body_action(record.hidden, edge) else { return Some(()) };
        if hidden { record.hidden |= super::hide::SHOW_DUE; record.shield(true); }
        super::HIDDEN.post(&scene::PRACTICE, owner.session, u8::from(hidden));
        for (i, (name, offset, hid, vis)) in super::NATIVES.into_iter().enumerate() {
            if edge.is_none() && (!super::hide::canonical(name) || record.hidden & (1 << i) == 0) { continue; }
            let [a, b] = if hidden { hid } else { vis };
            let call: extern "C" fn(usize, usize, usize) = std::mem::transmute(base + offset);
            call(owner.accessor()?, a, b);
            if super::hide::canonical(name) {
                if hidden { record.hidden |= 1 << i; } else { record.hidden &= !(1 << i); }
            }
        }
        for (index, flag) in flags.into_iter().enumerate() {
            if flag != UNRESOLVED { set_flag(record, owner, index, flag, !hidden)?; }
        }
        if !hidden {
            let slot = owner.body_slot()?;
            let current = owner.hide_frame_current();
            if !super::hide::current_body(&mut record.hidden, EPOCH[slot / 2].load(Ordering::Acquire) == record.entry_epoch, current) { return None; }
            if natives::battle_object_id(record.accessor) != record.object { record.hidden &= !(0x80 | super::hide::SHOW_DUE); return None; }
            record.shield(false);
            record.hidden &= !super::hide::SHOW_DUE;
        }
        Some(())
    })
}

pub(super) fn end(owner: scene::Session) {
    for (slot, body) in BODIES.iter().enumerate() {
        body.access.return_loan(|| unsafe { body.return_held_fields(slot, owner) });
    }
}
