//! The value before Training's first change and the last value written to that owner.
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

pub(super) struct Word {
    address: AtomicUsize,
    values: AtomicU64,
}

impl Word {
    pub(super) const fn new() -> Self {
        Self { address: AtomicUsize::new(0), values: AtomicU64::new(0) }
    }

    pub(super) fn remember(&self, address: usize, before: u32, after: u32) {
        if before == after { return; }
        let previous = self.values.load(Ordering::Acquire);
        let original = if self.address.load(Ordering::Acquire) == address && previous as u32 == before {
            (previous >> 32) as u32
        } else { before };
        self.values.store((u64::from(original) << 32) | u64::from(after), Ordering::Release);
        self.address.store(address, Ordering::Release);
    }

    /// The caller must resolve the current owner afresh before reading from it.
    pub(super) fn restore(&self, address: usize, read: impl FnOnce() -> u32, write: impl FnOnce(u32)) -> bool {
        let owner = self.address.swap(0, Ordering::AcqRel);
        if owner == 0 || owner != address { return false; }
        let values = self.values.load(Ordering::Acquire);
        let original = (values >> 32) as u32;
        if original == values as u32 || read() != values as u32 { return false; }
        write(original);
        true
    }

    pub(super) fn held(&self) -> bool { self.address.load(Ordering::Acquire) != 0 }
}

/// Keep the native write and its loan record together across a concurrent departure.
/// A departing hook never waits. The callback holding the borrow finishes its return.
pub(super) struct BorrowAccess(std::sync::atomic::AtomicU8);

impl BorrowAccess {
    const BUSY: u8 = 1;
    const RETURN: u8 = 2;

    pub(super) const fn new() -> Self { Self(std::sync::atomic::AtomicU8::new(0)) }

    pub(super) fn enter<F: FnOnce()>(&self, restore: F) -> Option<BorrowUse<'_, F>> {
        self.0.compare_exchange(0, Self::BUSY, Ordering::AcqRel, Ordering::Acquire).ok()?;
        Some(BorrowUse { access: self, restore: Some(restore) })
    }

    pub(super) fn return_loan(&self, restore: impl FnOnce()) {
        if self.0.fetch_or(Self::RETURN, Ordering::AcqRel) == 0 {
            restore();
            self.0.store(0, Ordering::Release);
        }
    }
}

pub(super) struct BorrowUse<'a, F: FnOnce()> {
    access: &'a BorrowAccess,
    restore: Option<F>,
}

impl<F: FnOnce()> Drop for BorrowUse<'_, F> {
    fn drop(&mut self) {
        if self.access.0.compare_exchange(BorrowAccess::BUSY, 0, Ordering::AcqRel, Ordering::Acquire).is_err() {
            if let Some(restore) = self.restore.take() { restore(); }
            self.access.0.store(0, Ordering::Release);
        }
    }
}
