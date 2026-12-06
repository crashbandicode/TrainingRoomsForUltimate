//! Native pane writes inherit the issuing layout callback across synchronous native reentry.
use super::DRAW_STAMP;

pub(crate) struct DrawScope { previous: usize, thread: core::marker::PhantomData<*mut ()> }

impl DrawScope {
    pub(crate) fn enter(stamp: usize) -> Option<Self> {
        let previous = DRAW_STAMP.try_with(|slot| slot.replace(stamp)).ok()?;
        Some(Self { previous, thread: core::marker::PhantomData })
    }
}

impl Drop for DrawScope {
    fn drop(&mut self) { let _ = DRAW_STAMP.try_with(|slot| slot.set(self.previous)); }
}

/// An unscoped caller retains its own admission contract. A layout-scoped write compares the current native receipt.
pub(crate) fn admitted(current: impl FnOnce() -> usize) -> bool {
    DRAW_STAMP.try_with(|slot| { let owner = slot.get(); owner == 0 || owner == current() }).unwrap_or(false)
}
