//! Docs gates (ordered 2026-11-15): `tools/docs_check.py` reads `README.md` and `docs/**/*.md` and fails on a
//! relative link or image that points nowhere, an `#anchor` the forge would not find, a page no link reaches,
//! a missing README stable release declaration, an entry point that does not link the named stable tag,
//! a "newest" or "current" sentence that names another one, and a quoted notice or refusal text that is not a string literal
//! of the code the release build compiles (test, simulator and diag-only code do not count). The rules, the forge's slug rules and the allowlists (each entry with its reason) are at the top of that file.
//!
//! The release body checker validates the dual-renderer video lead, Markdown shape and word budgets offline.
//! The fixtures (`tools/test_docs_check.py`, `tools/test_check_external_links.py`) prove each rule fails on a seeded
//! break and passes on the clean case; the external-link script's tests use a server on 127.0.0.1 only. The network check
//! itself (`tools/check_external_links.py`) is a release step and is not run here (docs/BUILD.md, "Release checklist").
//!
//! Like the size gate's host tests (`tests/size_budget.rs`) these shell out to `/usr/bin/python3` (`python` on Windows) and have no skip switch. Neither this
//! file nor the scripts are counted by the size gate (`tools/sloc.py` leaves `tests/` out and counts Rust only).

use crate::common::PYTHON;
use std::process::Command;

fn python(script: &str) {
    let path = format!("{}/tools/{script}", env!("CARGO_MANIFEST_DIR"));
    let output = Command::new(PYTHON)
        .args(["-I", "-B", &path])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap_or_else(|error| panic!("the docs gates need {PYTHON}: {error}"));
    let text = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    assert!(output.status.success(), "{script} failed:\n{text}");
}

#[test]
fn the_docs_checks_fail_on_every_seeded_break() {
    python("test_docs_check.py");
}

#[test]
fn the_external_link_script_reports_every_status_it_knows() {
    python("test_check_external_links.py");
}

#[test]
fn the_docs_have_no_broken_link_anchor_orphan_or_stale_release() {
    python("docs_check.py");
}

#[test]
fn the_hardware_evidence_tool_checks_the_frozen_log_format() {
    python("test_hw_evidence.py");
}

#[test]
fn the_release_body_checker_rejects_each_seeded_break() {
    python("test_release_body_check.py");
}

#[test]
fn the_nro_path_checker_rejects_embedded_build_machine_paths() {
    python("test_nro_path_check.py");
}

#[test]
fn the_switch_wrapper_preserves_cargos_arguments() {
    let directory = crate::test_scratch::Scratch::new("tr-test-switch-rustc");
    let executable = directory.join(format!("wrapper-test{}", std::env::consts::EXE_SUFFIX));
    let built = Command::new("rustc")
        .args(["--edition=2024", "--test", "-D", "warnings", "tools/switch_rustc.rs", "-o"])
        .arg(&executable)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("start rustc wrapper test build");
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let tested = Command::new(&executable).output().expect("start wrapper tests");
    assert!(tested.status.success(), "{}", String::from_utf8_lossy(&tested.stdout));
}

#[test]
fn a_switch_build_without_the_launcher_explains_what_to_run() {
    let directory = crate::test_scratch::Scratch::new("tr-test-switch-launcher-guard");
    let executable = directory.join(format!("build-script{}", std::env::consts::EXE_SUFFIX));
    let built = Command::new("rustc")
        .args(["--edition=2024", "build.rs", "-o"])
        .arg(&executable)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("compile the build script");
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    for wrapper in [
        None,
        Some(std::env::current_exe().expect("test executable")),
    ] {
        let mut build = Command::new(&executable);
        build
            .env("CARGO_CFG_TARGET_OS", "switch")
            .env("PROFILE", "release");
        if let Some(wrapper) = wrapper {
            build.env("RUSTC_WRAPPER", wrapper);
        } else {
            build.env_remove("RUSTC_WRAPPER");
        }
        let denied = build.output().expect("invoke the build script");
        assert!(!denied.status.success());
        let stderr = String::from_utf8_lossy(&denied.stderr);
        assert!(
            stderr
                .contains("Switch release and diagnostic builds require ./tools/build_switch.ps1"),
            "{stderr}"
        );
    }
}
