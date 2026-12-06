#!/usr/bin/env python3
"""Emit a standalone Cargo fixture for the actual taunt publication and hook predicates.

Use a full TrainingRooms checkout containing the three commits and a fresh output
directory. Through the host gate, test all three binaries. The release and initial
session gate must each fail all three tests and the repaired revision must pass all
three. An overall test exit of 101 is expected for this deliberate red/green matrix.
"""
import argparse
import re
import subprocess
from pathlib import Path

REVISIONS = (
    ("release", "a0ce2f68b8650428d9dc1a85772720808716477a"),
    ("pinned", "7003322cb4e011356e860e66a7949d91083a66f5"),
    ("repaired", "d8b901a9eb76903f606ca7b5ecbcd77558b5c4a1"),
)
REPAIRED = REVISIONS[-1][1]

def blob(repo, revision, name):
    return subprocess.check_output(
        ["git", "-c", "core.packedGitWindowSize=4m", "-c", "core.packedGitLimit=32m",
         "-C", str(repo), "show", f"{revision}:{name}"], text=True, encoding="utf-8"
    )

def function(text, header):
    start = text.index(header)
    # These top-level items have no unindented inner closing brace.
    finish = text.index("\n}", start) + 2
    return text[start:finish]

def module_source(text):
    # Exercise the production items while omitting their separate embedded suite.
    return text.split("\n#[cfg(test)]", 1)[0]

COMMON = r'''use std::sync::{atomic::{AtomicU8, AtomicUsize, Ordering}, Mutex};

mod model {
    pub mod cpu {
        pub mod ids { pub const UNRESOLVED: i32 = -1; }
    }
    pub mod lobby_flag {
        #[derive(Clone, Copy)]
        pub struct Scene { pub initialized: bool, pub mode: u32, pub melee: u8 }
        pub fn is_waiting_room(_: Scene) -> bool { false }
    }
    pub mod taunts {
__TAUNT_POLICY__
    }
}
mod runtime {
    pub mod scene {
        use std::sync::atomic::{AtomicBool, Ordering};
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Scene { Training, Lobby }
        mod practice_session {
__PRACTICE_SESSION__
        }
        pub use practice_session::{Request, Session, PRACTICE};
        pub static NATIVE_TRAINING: AtomicBool = AtomicBool::new(false);
        fn eligible() -> Option<Scene> {
            NATIVE_TRAINING.load(Ordering::Acquire).then_some(Scene::Training)
        }
__RUNTIME_RECEIPT__
    }
}
use model::cpu::ids::UNRESOLVED;
use runtime::scene::{NATIVE_TRAINING, PRACTICE, Scene, Session};

const FIGHTER_KIND_FIELD: usize = 0;
#[repr(i32)]
#[derive(Clone, Copy)]
enum C { TermContAppealU, TermContAppealS, TermContAppealLw, KirbyFlagCopy, KindKirby, KindNana }
fn konst(id: C) -> i32 { id as i32 }
mod natives { pub unsafe fn is_flag(_: usize, _: i32) -> bool { false } }
struct Settings { taunts: bool }
struct Cpu { settings: Settings }
fn with<T>(f: impl FnOnce(&mut Cpu) -> T) -> Option<T> {
    Some(f(&mut Cpu { settings: Settings { taunts: false } }))
}
macro_rules! cpu_event_on_change { ($($ignored:tt)*) => {} }

__CPU_SNIPPETS__

const REUSED_ACCESSOR: usize = 0x2000;
const APPEAL: i32 = C::TermContAppealU as i32;
static TEST_OWNER: Mutex<()> = Mutex::new(());

fn publish(accessor: usize, origin: Option<Session>) {
    unsafe { taunt_frame(0, accessor, __PUBLISH_ORIGIN__); }
}

fn depart() {
    NATIVE_TRAINING.store(false, Ordering::Release);
    if let Some(end) = PRACTICE.player_destroyed() { PRACTICE.finish(end); }
}

fn practice() -> Session {
    NATIVE_TRAINING.store(true, Ordering::Release);
    let observation = PRACTICE.observe();
    assert!(PRACTICE.sample(observation, Some(Scene::Training), true, true).is_none());
    runtime::scene::receipt().expect("native Training and a newly initialized P1")
}

fn begin() -> (std::sync::MutexGuard<'static, ()>, Session) {
    let guard = TEST_OWNER.lock().unwrap_or_else(|e| e.into_inner());
    depart();
    publish(0, None);
    let first = practice();
    publish(REUSED_ACCESSOR, Some(first));
    assert!(taunt_denied(REUSED_ACCESSOR, APPEAL), "Taunts Off denies the practice appeal");
    assert!(!taunt_denied(REUSED_ACCESSOR + 8, APPEAL), "this mask belongs to one body");
    (guard, first)
}

#[test]
fn same_accessor_in_match_before_the_typed_clock_observes_departure() {
    let (_guard, first) = begin();
    NATIVE_TRAINING.store(false, Ordering::Release);
    assert_eq!(PRACTICE.current(), Some(first), "no departure callback has run");
    assert_eq!(runtime::scene::receipt(), None, "the native mode has already changed");
    assert!(!taunt_denied(REUSED_ACCESSOR, APPEAL), "the old mask must not deny the match appeal");
}

#[test]
fn same_accessor_in_match_after_practice_retires() {
    let (_guard, _) = begin();
    depart();
    assert!(PRACTICE.current().is_none(), "the practice receipt is retired");
    assert!(!taunt_denied(REUSED_ACCESSOR, APPEAL), "retired practice must not deny the match appeal");
}

#[test]
fn same_accessor_in_next_practice_requires_its_own_publication() {
    let (_guard, first) = begin();
    depart();
    let next = practice();
    assert_ne!(first, next);
    let inherited = taunt_denied(REUSED_ACCESSOR, APPEAL);
    publish(REUSED_ACCESSOR, Some(next));
    assert!(taunt_denied(REUSED_ACCESSOR, APPEAL), "the same mask still denies the new practice appeal after publication");
    assert!(!inherited, "an old publication must not deny the new practice appeal");
}
'''

def emit(repo, root, label, revision):
    cpu = blob(repo, revision, "src/runtime/features/cpu.rs")
    session = module_source(blob(repo, REPAIRED, "src/model/practice_session.rs"))
    policy = module_source(blob(repo, revision, "src/model/taunts.rs"))
    # Inner doc comments belong to their original file preambles. Omit them when inlining.
    session = "\n".join(line for line in session.splitlines() if not line.startswith("//!"))
    policy = "\n".join(line for line in policy.splitlines() if not line.startswith("//!"))
    state = "\n".join(re.findall(r"^static TAUNT_(?:BODY|MASK):.*;$", cpu, re.M))
    assert state.count("static ") == 2
    denied = function(cpu, "fn taunt_denied(")
    publish = function(cpu, "unsafe fn taunt_frame(")
    scoped = "origin: Option" in publish
    runtime = blob(repo, REPAIRED, "src/runtime/scene.rs")
    test = COMMON.replace("__TAUNT_POLICY__", policy).replace("__PRACTICE_SESSION__", session)
    test = test.replace("__RUNTIME_RECEIPT__", function(runtime, "pub(crate) fn receipt("))
    test = test.replace("__CPU_SNIPPETS__", "\n\n".join((state, denied, publish)))
    test = test.replace("__PUBLISH_ORIGIN__", "origin" if scoped else "origin.is_some()")
    root.joinpath(f"taunt-{label}.rs").write_text(
        f"// CPU and taunt policy from {revision}\n// Owner clock and native-mode receipt from {REPAIRED}\n" + test,
        encoding="utf-8", newline="\n",
    )

def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("repo", type=Path)
    cli.add_argument("output", type=Path)
    options = cli.parse_args()
    options.output.mkdir(parents=True, exist_ok=True)
    manifest = '[package]\nname = "taunt-revisions"\nversion = "0.0.0"\nedition = "2021"\n'
    for label, _ in REVISIONS:
        manifest += f'\n[[test]]\nname = "taunt-{label}"\npath = "taunt-{label}.rs"\n'
    (options.output / "Cargo.toml").write_text(manifest, encoding="utf-8", newline="\n")
    (options.output / "Cargo.lock").write_text('version = 4\n\n[[package]]\nname = "taunt-revisions"\nversion = "0.0.0"\n', encoding="utf-8", newline="\n")
    (options.output / "rust-toolchain.toml").write_bytes((options.repo / "rust-toolchain.toml").read_bytes())
    for label, revision in REVISIONS:
        emit(options.repo, options.output, label, revision)

if __name__ == "__main__":
    main()
