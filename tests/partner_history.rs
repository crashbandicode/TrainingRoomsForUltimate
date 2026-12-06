//! Synthetic, aligned native-pad storage. The expected bytes are constructed independently from
//! the 13.0.5 native writer and the released actor layout witnessed in input_sites.

use crate::model::recording::{Inject, FLICK_JUMP};
use super::cpu_pad::CpuPad;

const RAW: Inject = Inject { buttons: 0x8123, stick_x: -0.125, stick_y: 0.75, clamped_x: 0.0, clamped_y: 0.75 };

fn original_actor(mut actor: [u32; 20], pad: Inject) -> [u32; 20] {
    for (i, bits) in [(3, pad.buttons), (4, pad.stick_x.to_bits()), (5, pad.stick_y.to_bits()),
                      (16, pad.clamped_x.to_bits()), (17, pad.clamped_y.to_bits())] {
        actor[i] = bits;
    }
    actor
}

fn native_control(slot: usize, paired: bool) -> [u64; 312] {
    let mut control = [0xa52e3b1c_1f234567; 312];
    let bytes = control.as_mut_ptr().cast::<u8>();
    unsafe {
        bytes.add(0x150).cast::<u32>().write(slot as u32);
        bytes.add(0x980).cast::<usize>().write(usize::from(paired));
    }
    control
}

fn expected(mut control: [u64; 312], slot: usize, pad: Inject) -> [u64; 312] {
    control[2 + 2*slot] = u64::from(pad.stick_x.to_bits()) | (u64::from(pad.stick_y.to_bits()) << 32);
    let half = (slot % 2) * 32;
    let word = &mut control[34 + slot / 2];
    *word = (*word & !(0xffff_ffff_u64 << half)) | (u64::from(pad.buttons & !FLICK_JUMP) << half);
    control
}

#[test]
fn winning_cpu_input_reaches_only_the_already_enqueued_partner_slot() {
    for slot in 0..16 {
        let mut actor = [0x3f00_0000; 20];
        let mut control = native_control(slot, true);
        let old = control;
        let mut out = CpuPad::new(control.as_mut_ptr() as usize, actor.as_mut_ptr() as usize);
        unsafe {
            out.replace(Inject::NEUTRAL);
            out.replace(RAW);
            assert_eq!(out.read(), RAW);
            out.finish(|| true);
        }
        assert_eq!(actor, original_actor([0x3f00_0000; 20], RAW));
        assert_eq!(control, expected(old, slot, RAW), "partner history at slot {slot}");
    }
}

#[test]
fn solo_rejected_guard_or_retired_session_preserves_all_stock_history_and_actor_bytes() {
    for (paired, admitted) in [(false, true), (true, false), (false, false)] {
        let mut actor = [0xdec0_adde; 20];
        let before = actor;
        let mut control = native_control(15, paired);
        let old = control;
        let mut out = CpuPad::new(control.as_mut_ptr() as usize, actor.as_mut_ptr() as usize);
        unsafe { out.replace(RAW); out.finish(|| admitted); }
        assert_eq!(actor, original_actor(before, RAW));
        assert_eq!(control, old);
    }
}

#[test]
fn a_native_poll_without_a_winning_owner_reads_no_partner_or_history() {
    let mut actor = [0u32; 20];
    let out = CpuPad::new(0, actor.as_mut_ptr() as usize);
    unsafe { out.finish(|| panic!("untouched pad requested partner admission")); }
}

#[test]
fn capture_and_playback_publish_one_sample_per_leader_tick_with_native_follow_delay() {
    use crate::model::input_delay::MappedInputs;
    use crate::model::recording::{CpuRoleDrive, SlotRun};
    let samples = [
        MappedInputs { buttons: 0x8001, lstick_x: -15, ..MappedInputs::NEUTRAL },
        MappedInputs { buttons: 0x8000, lstick_y: 90, ..MappedInputs::NEUTRAL },
        MappedInputs { buttons: 0x8110, lstick_x: 72, ..MappedInputs::NEUTRAL },
    ];
    let mut capture = CpuRoleDrive::idle();
    capture.begin_placed();
    let mut playback = SlotRun::start(0, samples.len() as u16, 1, 1, None, 1);
    let mut recorded = Vec::new();
    for take in [true, false] {
        let mut actor = [0u32; 20];
        let mut control = native_control(15, true);
        for (i, &sample) in samples.iter().enumerate() {
            let pad = if take {
                let mut p1 = sample;
                recorded.push(capture.poll(&mut p1).unwrap());
                assert_eq!(p1, MappedInputs::NEUTRAL);
                capture.control().write.unwrap()
            } else {
                playback.control(false, |at| recorded.get(usize::from(at)).copied()).unwrap()
            };
            let ptr = control.as_mut_ptr().cast::<u8>();
            unsafe {
                ptr.add(0x150).cast::<u32>().write(i as u32);
                let mut out = CpuPad::new(ptr as usize, actor.as_mut_ptr() as usize);
                out.replace(pad);
                out.finish(|| true);
                // Stock follow reads an older sample; it never advances the recorder.
                if i > 0 {
                    let previous = ptr.add(0x110).cast::<u32>().add(i-1).read();
                    assert_eq!(previous, samples[i-1].buttons & !FLICK_JUMP);
                }
            }
            if !take { assert_eq!(playback.frame(), (i+1) as u16); }
        }
    }
    assert_eq!(recorded, samples);
    assert_eq!(playback.post(), Some(0));
}
