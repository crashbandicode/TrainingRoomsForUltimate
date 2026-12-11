//! One published receiver. Only the primary fighter pass writes the payload; teardown can
//! revoke concurrently. The low two stamp bits mean live / missed. Never wait for a writer.
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering::SeqCst};
use hos_lock::{Mutex, MutexGuard};

pub(crate) struct Observation {
    stamp: AtomicU64,
    module: AtomicUsize,
    key: AtomicU64,
    item: AtomicU64, // target-change ticket and full native object ID
}

impl Observation {
    pub(crate) const fn new() -> Self {
        Self { stamp: AtomicU64::new(0), module: AtomicUsize::new(0), key: AtomicU64::new(0), item: AtomicU64::new(0) }
    }

    pub(crate) fn revision(&self) -> u64 { self.stamp.load(SeqCst) & !2 }

    pub(crate) fn forget_missed(&self) {
        // Keep the live receiver. A capture racing retirement cannot restore its old missed mark.
        let _ = self.stamp.fetch_update(SeqCst, SeqCst, |s| (s & 1 != 0).then(|| (s | 3).wrapping_add(1) | 1));
    }

    pub(crate) fn revoke(&self) -> u64 {
        let advance = |s: u64| (s | 3).wrapping_add(1);
        advance(self.stamp.fetch_update(SeqCst, SeqCst, |s| Some(advance(s))).unwrap())
    }

    // A late publisher must not adopt a teardown's newer revision.
    fn withdraw(&self, s: u64) -> Option<u64> {
        let next = (s | 3).wrapping_add(1);
        self.stamp.fetch_update(SeqCst, SeqCst, |old| (old & !2 == s).then_some(next)).ok().map(|_| next)
    }

    /// A failed snapshot (layout owns RUN) says nothing about whether the target changed.
    /// A known change is revoked *before* native placement/retirement, which may reenter.
    pub(crate) fn refresh<T>(&self, s: u64, snapshot: Option<T>, current: impl FnOnce(&T, u64) -> bool) -> Option<(T, u64)> {
        let value = snapshot?;
        let s = if s & 1 != 0 && !current(&value, self.key.load(SeqCst)) { self.withdraw(s).unwrap_or(s) } else { s };
        Some((value, s))
    }

    pub(crate) fn publish(&self, s: u64, key: u64, ticket: u32, module: usize, id: u32) {
        if self.revision() != s { return; }
        let item = (u64::from(ticket) << 32) | u64::from(id);
        if s & 1 != 0 && self.key.load(SeqCst) == key && self.module.load(SeqCst) == module && self.item.load(SeqCst) == item { return; }
        let s = if s & 1 != 0 { let Some(next) = self.withdraw(s) else { return; }; next } else { s };
        if module == 0 { return; }
        self.key.store(key, SeqCst);
        self.module.store(module, SeqCst);
        self.item.store(item, SeqCst);
        let _ = self.stamp.compare_exchange(s, s | 1, SeqCst, SeqCst);
    }

    pub(crate) fn receiver(&self, module: usize, ticket: impl FnOnce() -> u32) -> Option<(u64, u64, u32)> {
        let s = self.revision();
        if s & 1 == 0 || self.module.load(SeqCst) != module { return None; }
        let item = self.item.load(SeqCst);
        if (item >> 32) as u32 != ticket() { return None; }
        let key = self.key.load(SeqCst);
        (self.revision() == s).then_some((s, key, item as u32))
    }

    pub(crate) fn capture<'a,T>(&self, s: u64, run: &'a Mutex<T>) -> Option<MutexGuard<'a,T>> {
        if let Some(guard) = run.try_lock() { return (self.revision() == s).then_some(guard); }
        let _ = self.stamp.compare_exchange(s, s | 2, SeqCst, SeqCst);
        None
    }

    pub(crate) fn take_missed(&self, key: u64, ticket: u32) -> bool {
        let s = self.stamp.load(SeqCst);
        s & 3 == 3 && self.key.load(SeqCst) == key && (self.item.load(SeqCst) >> 32) as u32 == ticket &&
            self.stamp.compare_exchange(s, s & !2, SeqCst, SeqCst).is_ok()
    }
}
