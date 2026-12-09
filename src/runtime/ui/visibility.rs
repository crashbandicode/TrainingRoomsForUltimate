//! A visibility loan belongs to a particular registration of a stock layout.
use crate::model::scene::session::Session;
use std::sync::atomic::Ordering;

#[derive(Clone, Copy, PartialEq, Eq)]
struct PaneKey { layout: usize, pane: usize, registration: u32 }

/// Only an originally visible pane is borrowed. Child-pane loans expire on every registration.
pub(super) struct PaneVisibility {
    registration: std::sync::atomic::AtomicU32,
    owed: std::sync::atomic::AtomicBool,
    owner: hos_lock::Mutex<Option<(Session, PaneKey)>>,
}

pub(super) struct VisibilityRequest { pub origin: Option<Session>, pub layout: usize, pub hide: bool }

impl PaneVisibility {
    pub(super) const fn new() -> Self {
        Self { registration: std::sync::atomic::AtomicU32::new(0), owed: std::sync::atomic::AtomicBool::new(false),
            owner: hos_lock::Mutex::new(None) }
    }

    pub(super) fn registered(&self) {
        self.registration.fetch_add(1, Ordering::AcqRel);
        self.owed.store(false, Ordering::Release);
    }

    /// The manager can reinsert a stock HUD root for its next show without rebuilding it.
    pub(super) fn reregistered(&self, layout: usize, pane: usize) {
        let registration = self.registration.fetch_add(1, Ordering::AcqRel);
        if !self.owed.load(Ordering::Acquire) { return; }
        if let Some(mut owner) = self.owner.try_lock() {
            if let Some((_, key)) = owner.as_mut() {
                if *key == (PaneKey { layout, pane, registration }) {
                    key.registration = registration.wrapping_add(1);
                    return;
                }
            }
        }
        self.owed.store(false, Ordering::Release);
    }

    pub(super) fn needed(&self, hide: bool) -> bool { hide || self.owed.load(Ordering::Acquire) }

    pub(super) fn set_stock_visibility(&self, request: VisibilityRequest,
        resolve: impl FnOnce() -> usize, visible: impl FnOnce(usize) -> bool,
        live: impl Fn(Session) -> bool, returning: impl Fn(Session) -> bool, write: impl FnOnce(usize, bool)) -> Option<bool> {
        let VisibilityRequest { origin, layout, hide } = request;
        if !self.needed(hide) { return None; }
        let registration = self.registration.load(Ordering::Acquire);
        let target = resolve();
        if target == 0 { return None; }
        let key = PaneKey { layout, pane: target, registration };
        let mut owner = self.owner.try_lock()?;
        if self.registration.load(Ordering::Acquire) != registration { return None; }
        if owner.is_some_and(|(_, prior)| prior != key) { *owner = None; self.owed.store(false, Ordering::Release); }
        let visible = visible(target);
        if hide {
            let origin = origin.filter(|&s| live(s))?;
            if owner.is_some_and(|(session, _)| session != origin) { *owner = None; self.owed.store(false, Ordering::Release); }
            if !visible { return None; }
            let first = owner.is_none();
            *owner = Some((origin, key));
            self.owed.store(true, Ordering::Release);
            if self.registration.load(Ordering::Acquire) == registration && live(origin) {
                write(target, false);
                return first.then_some(false);
            }
        } else if let Some((prior, _)) = owner.take() {
            self.owed.store(false, Ordering::Release);
            if !visible && self.registration.load(Ordering::Acquire) == registration && returning(prior) {
                write(target, true);
                return Some(true);
            }
        }
        None
    }
}
