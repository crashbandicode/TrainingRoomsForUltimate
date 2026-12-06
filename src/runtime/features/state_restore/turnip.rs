//! The probability hooks borrow a face only for one synchronous native grant.
use crate::model::scene::session::{PracticeClock, Request, Session};
use crate::model::state::items;

pub(super) struct Override(Request);

impl Override {
    pub(super) const fn new() -> Self { Self(Request::new()) }

    pub(super) fn enter<'a>(&'a self, clock: &'a PracticeClock, owner: Session, face: u8) -> Option<Scope<'a>> {
        if !(1..=8).contains(&face) || !clock.owns(owner) { return None; }
        let previous = self.0.peek(clock);
        if !clock.owns(owner) { return None; }
        self.0.post(clock, owner, face);
        Some(Scope { selected: &self.0, clock, owner, previous })
    }

    pub(super) fn probability(&self, clock: &PracticeClock, origin: Option<Session>, variant: u8, stock: impl FnOnce() -> f32) -> f32 {
        let face = origin.and_then(|owner| self.0.peek(clock).filter(|_| clock.owns(owner)));
        items::face_probability(variant, face.map(u32::from)).unwrap_or_else(stock)
    }
}

pub(super) struct Scope<'a> {
    selected: &'a Request,
    clock: &'a PracticeClock,
    owner: Session,
    previous: Option<u8>,
}

impl Drop for Scope<'_> {
    fn drop(&mut self) {
        if let Some(previous) = self.previous {
            self.selected.post(self.clock, self.owner, previous);
        } else {
            self.selected.clear_for(self.owner);
        }
    }
}
