//! SOL-R23 (kh2-repro-xps-1): a Kirby hat request whose native hat pair was released must wait, not copy.


use crate::model::kirby_copy_pair;

use kirby_copy_pair::copy_ready;

fn hats_source() -> String {
    std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/runtime/roster/kirby_hats.rs")).unwrap()
}

#[test]
fn the_crash_state_waits() {
    // frame 43268: Falco from source slot 7, record found, pair {0, 0}.
    assert!(!copy_ready(0x14, Some(0)));
    assert!(copy_ready(0x14, Some(0x0011_fcc9_9400)));
}

#[test]
fn the_hat_request_leases_before_the_pair_check_and_copies_only_when_ready() {
    let code = hats_source();
    let prepare = code.find("match sources::prepare(pending.origin, role, pending.kind,").expect("prepare call");
    let pair = code.find("PAIR_KINDS.contains(&kind).then(|| copy_pair(body, kind)).flatten()")
        .expect("on_frame does not read the native copy pair");
    let gate = code.find("if hat_step(kind, pending.lease.is_some(), pair) == HatStep::WaitPair")
        .expect("on_frame does not wait on the pair");
    let copy = code.find("training::charge::setup_copy_ability(body, slot, pending.kind as i32)").expect("copy call");
    assert!(prepare < pair && pair < gate && gate < copy, "the lease precedes the pair check and the copy");
    assert!(code[prepare..pair].contains("pending.lease = Some(lease)"));
    let waiting_end = code[gate..].find("pending.lease.map(").unwrap() + gate;
    let waiting = &code[gate..waiting_end];
    assert!(waiting.contains("state.pending = Some(pending);") && waiting.contains("return;"),
        "a missing pair keeps the request pending (the existing timeout ends it)");
    assert!(!waiting.contains("clear_pending"), "a missing pair is not a refusal");
}

#[test]
fn a_fresh_lobby_settles_started_and_unstarted_leases_like_cancellation() {
    let code = hats_source();
    let start = code.find("fn invalidate_runtime(").unwrap();
    let end = code[start..].find("pub fn scene_changed(").unwrap() + start;
    let invalidate = &code[start..end];
    assert!(code.contains("pub fn fresh_lobby() { invalidate_runtime(Some(false)); }"));
    assert!(invalidate.contains("finish_pending(&mut state);"),
        "fresh-lobby invalidation must transfer started leases as well as releasing unstarted leases");
    assert!(!invalidate.contains("state.pending = None"));
    let clear = &code[code.find("fn clear_pending(").unwrap()..code.find("fn notice(").unwrap()];
    assert!(clear.contains("finish_pending(state);"));
    let finish = &code[code.find("fn finish_pending(").unwrap()..code.find("fn clear_pending(").unwrap()];
    assert!(finish.contains("state.pending.take()"));
    assert!(finish.contains("if pending.started { sources::retain_hat(lease, pending.body_id); }"));
    assert!(finish.contains("else { sources::release(lease); }"));
}
