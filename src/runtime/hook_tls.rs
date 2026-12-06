//! Scalar storage for hook counters. Boot publishes all four keys together.
//! The allocator may read before publication; it must not initialize TLS.
use crate::model::scalar_tls::{Bank, Scalar};
use super::native_tls::NativeTls;

static BANK: Bank<4> = Bank::new();
pub(crate) fn init() -> Result<(), u32> { BANK.init(&NativeTls) }

pub(crate) trait Word: Copy {
    fn word(self) -> usize;
    fn from_word(value: usize) -> Self;
}
impl Word for u32 {
    fn word(self) -> usize { self as usize }
    fn from_word(value: usize) -> Self { value as u32 }
}
impl Word for u8 {
    fn word(self) -> usize { self as usize }
    fn from_word(value: usize) -> Self { value as u8 }
}

impl Word for usize {
    fn word(self) -> usize { self }
    fn from_word(value: usize) -> Self { value }
}

pub(crate) struct Local<T> { index: usize, default: T, mask: usize, shift: u32 }
impl<T: Word> Local<T> {
    const fn new(index: usize, default: T) -> Self { Self { index, default, mask: usize::MAX, shift: 0 } }
    pub(crate) fn try_with<R>(&self, work: impl FnOnce(&Value<'_, T>) -> R) -> Result<R, ()> {
        let scalar = BANK.cell(&NativeTls, self.index, 0).ok_or(())?;
        Ok(work(&Value { scalar, local: self }))
    }
}
pub(crate) struct Value<'a, T> {
    scalar: Scalar<'a, NativeTls, 4>,
    local: &'a Local<T>,
}
impl<T: Word> Value<'_, T> {
    pub(crate) fn get(&self) -> T {
        T::from_word(((self.scalar.get() & self.local.mask) >> self.local.shift) ^ self.local.default.word())
    }
    pub(crate) fn set(&self, value: T) {
        let bits = ((value.word() ^ self.local.default.word()) << self.local.shift) & self.local.mask;
        let kept = if self.local.mask == usize::MAX { 0 } else { self.scalar.get() & !self.local.mask };
        self.scalar.set(kept | bits);
    }
    pub(crate) fn replace(&self, value: T) -> T { let old = self.get(); self.set(value); old }
}

pub(crate) static HOOK_DEPTH: Local<u32> = Local::new(0, 0);
pub(crate) static LOAD_DEPTH: Local<u32> = Local::new(1, 0);
pub(crate) static UNCOUNTED_DEPTH: Local<u32> = Local::new(2, 0);
pub(crate) static CURRENT: Local<u8> = Local { index: 3, default: crate::model::hook_stats::HookId::Other as u8, mask: 0xff, shift: 0 };
/// Layout draws retain a compact practice generation in the unused upper bits of the current-hook slot.
/// Nested hooks can change their attribution independently. Neither operation reserves an extra SDK TLS slot.
pub(crate) static DRAW_STAMP: Local<usize> = Local { index: 3, default: 0, mask: !0xff, shift: 8 };
