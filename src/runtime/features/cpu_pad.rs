//! One late input decision at the native AI epilogue. The pointers belong to this call alone.

use crate::model::recording::{Inject, FLICK_JUMP};

pub(super) struct CpuPad {
    control: usize,
    actor: usize,
    replaced: bool,
}

impl CpuPad {
    /// The stock AI function has just published this actor's mapped pad and advanced its history.
    pub(super) fn new(control: usize, actor: usize) -> Self {
        Self { control, actor, replaced: false }
    }

    pub(super) unsafe fn read(&self) -> Inject {
        let word = |offset: usize| ((self.actor + offset) as *const u32).read();
        Inject {
            buttons: word(0xc),
            stick_x: f32::from_bits(word(0x10)),
            stick_y: f32::from_bits(word(0x14)),
            clamped_x: f32::from_bits(word(0x40)),
            clamped_y: f32::from_bits(word(0x44)),
        }
    }

    pub(super) unsafe fn replace(&mut self, write: Inject) {
        let at = |offset: usize| (self.actor + offset) as *mut u32;
        at(0xc).write(write.buttons);
        at(0x10).write(write.stick_x.to_bits());
        at(0x14).write(write.stick_y.to_bits());
        at(0x40).write(write.clamped_x.to_bits());
        at(0x44).write(write.clamped_y.to_bits());
        self.replaced = true;
    }

    /// After all input owners have run, the winning input occupies the slot stock follow will read.
    /// The caller supplies the verified native-layout and current session/CPU ownership decision.
    pub(super) unsafe fn finish(self, admitted: impl FnOnce() -> bool) {
        if !self.replaced || !admitted() { return; }
        if ((self.control + 0x980) as *const usize).read() == 0 { return; }
        let slot = ((self.control + 0x150) as *const u32).read() as usize;
        let stick = (self.control + 0x10 + 16 * slot) as *mut u32;
        let buttons = (self.control + 0x110 + 4 * slot) as *mut u32;
        stick.write(((self.actor + 0x10) as *const u32).read());
        stick.add(1).write(((self.actor + 0x14) as *const u32).read());
        buttons.write(((self.actor + 0xc) as *const u32).read() & !FLICK_JUMP);
    }
}
