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
