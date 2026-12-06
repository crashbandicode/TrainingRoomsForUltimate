//! Execute the real CPU roster request routing and readiness functions in a host-only fixture.
use std::{fs, process::Command};

#[test]
fn invalid_cold_reload_rows_are_refused_before_install_ownership() {
    for (label, source, seam) in [
        ("Player", include_str!("../src/runtime/mii/mii_ordinary_player.rs"), "unsafe fn begin_prepare("),
        ("CPU", include_str!("../src/runtime/mii/mii_ordinary_cpu.rs"), "unsafe fn begin_prepare("),
        ("generic", include_str!("../src/runtime/roster/character_roster.rs"), "unsafe fn service_body("),
    ] {
        let phase = block(source, seam);
        let admission = phase.rfind("body_bank::reload_room(").unwrap();
        let refusal = phase[admission..].find("Err(reason)").unwrap() + admission;
        let install = phase[admission..].find("INSTALL.try_begin").unwrap() + admission;
        assert!(admission < refusal && refusal < install, "{label}");
        assert!(phase[refusal..install].contains("return"));
    }
}

#[test]
fn player_receipt_checks_the_derived_control_and_the_protected_union() {
    let player = include_str!("../src/runtime/mii/mii_ordinary_native.rs");
    for phase in ["pub(super) unsafe fn completed(", "pub(super) unsafe fn generic_completed("] {
        let guard = block(player, phase);
        assert!(guard.contains("now.control == role_owner::expected_control("), "{phase}");
        assert!(guard.contains("now.protected=="), "{phase}");
    }
}

#[test]
fn selector_receipts_preserve_control_on_bank_switches_and_for_parked_owners() {
    let selector = include_str!("../src/runtime/mii/mii_selector_native.rs");
    for phase in ["pub(super) unsafe fn publication_in(", "pub(crate) unsafe fn completed("] {
        let guard = block(selector, phase);
        assert!(guard.contains("source.is_none()"), "{phase}");
        assert!(guard.contains("role_owner::expected_control(before.control, before.binding.owner, &before.descriptor, descriptor)?"), "{phase}");
        assert!(guard.contains("else { before.control }"), "{phase}");
        assert!(guard.contains("now.control == control") && guard.contains("now.protected == before.protected"), "{phase}");
    }
    assert!(block(selector, "pub(super) unsafe fn publication_in(")
        .contains("phase == PublicationPhase::Reload && source.is_none()"));
}

#[test]
fn generic_cpu_ready_uses_the_same_selector_as_the_ordinary_cpu() {
    let cpu = include_str!("../src/runtime/mii/mii_ordinary_cpu_native.rs");
    for phase in ["pub(super) unsafe fn completed(", "pub(super) unsafe fn generic_completed("] {
        assert!(block(cpu, phase).contains("shared::completed("), "{phase}");
    }
}

#[test]
fn both_warm_mii_writers_keep_the_original_raw_mode_after_g() {
    let roster = include_str!("../src/runtime/roster/character_roster.rs");
    let player = block(include_str!("../src/runtime/mii/mii_ordinary_native.rs"), "pub(super) unsafe fn bank_publish(");
    let cpu = block(include_str!("../src/runtime/mii/mii_ordinary_cpu_native.rs"), "pub(super) unsafe fn bank_publish(");
    let selector = include_str!("../src/runtime/mii/mii_selector_native.rs");
    let selector_lock = block(selector, "pub(super) unsafe fn publication_in(");
    fn span<'a>(source: &'a str, first: &str, after: &str) -> &'a str {
        let begin = source.find(first).unwrap();
        let end = source[begin..].find(after).unwrap() + begin;
        &source[begin..end]
    }
    assert!(cpu.contains("ExpectedMutation::None, Some((owned,bank.token)))"));
    let fixture = include_str!("support/mii_warm_mode.rs")
        .replace("// BOUND_IN_MODE", block(roster, "unsafe fn bound_in_mode("))
        .replace("// PLAYER_LOCK", span(player, "check(owned.permits(bank.token) && owned.bound_in_mode", "let now=current_locked"))
        .replace("// PLAYER_WRITE", span(player, "check(owned.bound_in_mode(bank.token),\"bank publication issuing actor/mode retired before write", "drop(registry)"))
        .replace("// CPU_SELECTOR_LOCK", span(selector_lock, "let warm_live", "// A bank switch publishes"))
        .replace("// CPU_NATIVE_WRITE", span(cpu, "check(owned.bound_in_mode(bank.token)", "drop(registry)"))
        .replace("// CPU_WRITER_IMPL", block(selector, "impl PublicationGuard {"));
    run_fixture("mii-warm-mode", &fixture);
}

#[test]
fn cold_reload_costume_writer_requires_a_staged_change_and_valid_row() {
    let roster = include_str!("../src/runtime/roster/character_roster.rs");
    let reload = [
        block(roster, "struct ReloadOwner {"), block(roster, "impl ReloadOwner {"),
        block(roster, "struct OwnedReloadPose {"), block(roster, "unsafe fn reload_at_pose("),
        block(roster, "unsafe fn prepare_visible_reload("), block(roster, "unsafe fn issue_visible_reload("),
    ].join("\n");
    let writer = block(
        include_str!("../src/runtime/roster/presentation.rs"),
        "pub(super) unsafe fn publish_costume(",
    );
    let model = include_str!("../src/model/mii/role_owner.rs");
    let fixture = include_str!("support/form_receipt_writer.rs")
        .replace("// RELOAD_WRITER", &reload)
        .replace("// ROW_WRITER", &writer.replace("pub(super)", "pub(crate)"))
        .replace("// MODEL", &[
            block(model, "pub(crate) fn costume_row_allowed("),
            block(model, "pub(crate) fn reload_costume("),
            block(model, "pub fn expected_control("),
        ].join("\n"));
    run_fixture_with_flags("form-receipt-writer", &fixture, &["-C", "debug-assertions=no"]);
}

#[test]
fn published_costume_keys_require_the_issuing_practice_and_native_owner() {
    let source = include_str!("../src/runtime/roster/identity_view.rs");
    let model = include_str!("../src/model/swap/identity_view.rs");
    let model = &model[model.find("/// R.O.B.").unwrap()
        ..model.find("/// The per-body costume a selector copy must produce.").unwrap()];
    let declaration = |seam| source.lines().find(|line| line.starts_with(seam)).unwrap();
    let ledger = include_str!("../src/runtime/roster/r_handle.rs");
    let native_dispatch = [
        ledger.lines().find(|line| line.starts_with("const RELEASE_KIND:")).unwrap(),
        ledger.lines().find(|line| line.starts_with("const RELEASE_KEY:")).unwrap(),
        block(ledger, "unsafe fn execute("),
    ].join("\n");
    let g68 = include_str!("../src/runtime/roster/g68_step.rs");
    let g68 = &g68[g68.find("use core::sync::atomic").unwrap()
        ..g68.find("pub(crate) fn install_hook(").unwrap()];
    let g68 = g68.replace("use skyline::hooks::InlineCtx;", "use super::{skyline, InlineCtx};")
        .replace("#[skyline::hook(offset = 0x17e87ac, inline)]\n", "");
    let production = [
        declaration("const OWNER_TABLE:"), declaration("const OWNERS:"),
        declaration("static BASE:"), declaration("static VIEWS:"),
        block(source, "struct View {"), block(source, "impl View {"),
        block(source, "fn object("), block(source, "unsafe fn word("),
        block(source, "unsafe fn header("), block(source, "unsafe fn native_owner("),
        block(source, "unsafe fn published("), block(source, "unsafe fn region("),
        block(source, "unsafe fn rekey("), block(source, "fn reg_w("),
        block(source, "fn reg_x("), block(source, "unsafe fn acquire("),
        block(source, "unsafe fn release("), block(source, "pub(crate) unsafe fn publish("),
    ].join("\n");
    let publish_adapter = "unsafe fn publish_body(origin: scene::Session, r: usize, kind: u32) { publish(origin, r, kind); }";
    let fixture = include_str!("support/resource_identity_receipt.rs")
        .replace("// IDENTITY_MODEL", model)
        .replace("// IDENTITY_PRODUCTION", &production)
        .replace("// PUBLISH_ADAPTER", publish_adapter)
        .replace("// NATIVE_DISPATCH", &native_dispatch)
        .replace("// NATIVE_G68_STEP", &g68);
    run_fixture("resource-identity-receipt", &fixture);
}

fn replace_once(template: String, marker: &str, replacement: &str) -> String {
    assert_eq!(
        template.matches(marker).count(),
        1,
        "unique fixture seam: {marker}"
    );
    template.replace(marker, replacement)
}

fn requester_model() -> String {
    let source = include_str!("../src/model/mii/ordinary_player.rs");
    [
        block(source, "#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]\npub enum Requester"),
        block(source, "impl Requester"),
    ].join("\n")
}

// Include the declaration's own attributes and fields in the stand-alone host fixture.
fn derived_type<'a>(source: &'a str, name: &str) -> &'a str {
    let marker = format!("pub struct {name}");
    let (before, after) = source.split_once(&marker).unwrap();
    let start = before.rfind("#[derive(").unwrap();
    let length = if after.trim_start().starts_with('{') {
        block(source, &marker).len()
    } else {
        marker.len() + after.find(';').unwrap() + 1
    };
    &source[start..before.len() + length]
}

// Find the Rust function body without counting braces inside strings or comments.
pub(super) fn block<'a>(source: &'a str, marker: &str) -> &'a str {
    assert_eq!(
        source.matches(marker).count(),
        1,
        "unique actual-runtime seam: {marker}"
    );
    let start = source.find(marker).unwrap();
    let opening = start + source[start..].find('{').unwrap();
    let bytes = source.as_bytes();
    let mut i = opening;
    let mut depth = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'/') {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i += 2;
            let mut comments = 1usize;
            while i < bytes.len() && comments != 0 {
                if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
                    comments += 1;
                    i += 2;
                } else if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                    comments -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            continue;
        }
        if let Some(end) = raw_string_end(bytes, i) {
            i = end;
            continue;
        }
        if bytes[i] == b'"' {
            i = quoted_end(bytes, i, b'"');
            continue;
        }
        if bytes[i] == b'\'' {
            if let Some(end) = char_literal_end(bytes, i) {
                i = end;
                continue;
            }
        }
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return &source[start..=i];
                }
            }
            _ => {}
        }
        i += 1;
    }
    panic!("unterminated actual-runtime seam: {marker}");
}

fn quoted_end(bytes: &[u8], start: usize, quote: u8) -> usize {
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i = (i + 2).min(bytes.len());
        } else if bytes[i] == quote {
            return i + 1;
        } else {
            i += 1;
        }
    }
    bytes.len()
}

fn char_literal_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut i = start + 1;
    if i >= bytes.len() || bytes[i] == b'\n' || bytes[i] == b'\'' {
        return None;
    }
    if bytes[i] == b'\\' {
        i += 1;
        match *bytes.get(i)? {
            b'u' if bytes.get(i + 1) == Some(&b'{') => {
                i += 2;
                while i < bytes.len() && bytes[i] != b'}' {
                    i += 1;
                }
                if i >= bytes.len() {
                    return None;
                }
                i += 1;
            }
            b'x' => i = (i + 3).min(bytes.len()),
            _ => i += 1,
        }
    } else {
        let width = match bytes[i] {
            b if b & 0x80 == 0 => 1,
            b if b & 0xe0 == 0xc0 => 2,
            b if b & 0xf0 == 0xe0 => 3,
            _ => 4,
        };
        i = (i + width).min(bytes.len());
    }
    (bytes.get(i) == Some(&b'\'')).then_some(i + 1)
}

fn raw_string_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut i = start;
    if bytes.get(i) == Some(&b'b') {
        i += 1;
    }
    if bytes.get(i) != Some(&b'r') {
        return None;
    }
    i += 1;
    let mut hashes = 0usize;
    while bytes.get(i) == Some(&b'#') {
        hashes += 1;
        i += 1;
    }
    if bytes.get(i) != Some(&b'"') {
        return None;
    }
    i += 1;
    while i < bytes.len() {
        if bytes[i] == b'"'
            && bytes
                .get(i + 1..i + 1 + hashes)
                .is_some_and(|tail| tail.iter().all(|b| *b == b'#'))
        {
            return Some(i + 1 + hashes);
        }
        i += 1;
    }
    None
}

#[test]
fn a_late_new_mii_retires_the_same_setup_session_as_an_ordinary_new_pick() {
    let mut memory = crate::engine::swap::character_memory::WaitingSession::empty();
    let first = (0x49, [0, 1, 2, 0]);
    let second = (0x49, [2, 0, 1, 2]);
    memory.scene_changed(true, 0x0d, 0x07010101);
    assert!(!memory.observe(0, first));
    memory.scene_changed(true, 0x0e, 0x07010101);
    memory.scene_changed(true, 0x0d, 0x07010101);
    assert!(!memory.arrived(0, |origin| origin.0 == second.0));
    assert!(memory.observe(0, second), "only the exact observation proves a fresh lobby");
    assert!(!memory.observe(0, second), "do not retire the new session twice");

    let roster = include_str!("../src/runtime/roster/character_roster.rs");
    for (caller, branch) in [("fn observe_mii_origin(", "if fresh {"), ("unsafe fn service_body(", "if fresh_lobby {")] {
        let body = block(roster, caller);
        let fresh = block(body, branch);
        assert!(fresh.contains("retire_waiting_lobby();"), "{caller} must retire Setup as well as hats when fresh");
    }
    let retire = block(roster, "fn retire_waiting_lobby()");
    assert!(retire.contains("kirby_hats::fresh_lobby();"));
    assert!(retire.contains("named_macros::waiting_scene_changed(false);"));
}

#[test]
fn actual_owned_waiting_commit_restores_the_settled_costume() {
    for adapter in [
        include_str!("../src/runtime/mii/mii_ordinary_player.rs"),
        include_str!("../src/runtime/mii/mii_ordinary_cpu.rs"),
    ] {
        let prepare = block(adapter, "unsafe fn begin_prepare(");
        assert!(prepare.contains("value.costume.or_else(|| resolve_form_palette("));
        assert!(prepare.contains("value.matches_original(fighter, descriptor_forms(&origin.descriptor), origin_saved, fighter.form().map(|_| colour))"));
        assert!(prepare.contains("let colour_change = descriptor[0x41] != current.descriptor[0x41];"));
        assert!(prepare.contains("if !colour_change && (bank_same"));
    }
    let roster = include_str!("../src/runtime/roster/character_roster.rs");
    let service = block(roster, "unsafe fn service_body(");
    assert!(service.contains("same_body && costume.is_none_or(|wanted| wanted == inherited)"));
    assert!(service.contains("same_body && target.requested_costume(colour).is_none_or(|wanted| wanted == colour)"));
    assert!(service.contains("body_bank::resource_costume(owner) == Some(colour)"), "a reload still verifies its live R at Ready");
    let trio = include_str!("../src/model/swap/trio.rs");
    let choices = include_str!("../src/model/swap/choices.rs");
    let memory = include_str!("../src/model/swap/character_memory.rs").split("\n#[cfg(test)]").next().unwrap();
    let backend = include_str!("../src/model/mii/backend.rs");
    let remembered = include_str!("../src/model/mii/remembered.rs");
    let mut fixture = include_str!("support/waiting_costume_fixture.rs").to_owned();
    let palette = roster.split_once("let inherited: u8 = read(entry, 0x41);").unwrap().1
        .split_once("let saved_costume =").unwrap().0;
    fixture = replace_once(fixture, "// GENERIC_PALETTE", palette);
    for (marker, actual) in [
        ("// CHOICES", choices),
        ("// STOCK_COSTUME_NAMES", include_str!("../src/model/swap/stock_costume_names.rs")
            .split("\n#[cfg(test)]").next().unwrap()),
        ("// [COSTUME_FORM]", derived_type(trio, "CostumeForm")),
        ("// [COSTUME_FORM_IMPL]", block(trio, "impl CostumeForm")),
        ("// [TRIO_FIGHTER]", derived_type(trio, "TrioFighter")),
        ("// TRIO_FIGHTER_IMPL", block(trio, "impl TrioFighter")),
        ("// WAITING_SESSION", memory),
        ("// WAITING_VALUE", remembered),
        ("// CONTINUATION", block(backend, "pub const fn continuation(")),
        ("// QUICKPLAY_FAMILY", block(backend, "pub const fn quickplay_family(")),
        ("// COMMIT_OWNED_PICK", block(roster, "fn commit_owned_pick(")),
        ("// FIGHTER_LOOK_IMPL", block(trio, "impl FighterLook")),
        ("// RESOLVE_FORM_PALETTE", block(roster, "fn resolve_form_palette(")),
        ("// ORIGINAL_PICK", block(roster, "fn original_pick(")),
    ] {
        fixture = replace_once(fixture, marker, actual);
    }
    run_fixture("waiting-costume", &fixture);
}

#[test]
fn actual_cpu_request_handoff_and_reload_readiness() {
    let roster = include_str!("../src/runtime/roster/character_roster.rs");
    let cpu = include_str!("../src/runtime/mii/mii_ordinary_cpu.rs");
    let player = include_str!("../src/runtime/mii/mii_ordinary_player.rs");
    let saved_alpha = include_str!("../src/runtime/mii/mii_saved_alpha.rs");

    let queue = block(
        roster,
        "fn queue_admitted(role: Role, selection: Selection, restoring: bool, once: bool)",
    );
    let queue_with = block(
        roster,
        "fn queue_admitted_with(role: Role, selection: Selection, restoring: bool, once: bool,",
    );
    let request = block(roster, "pub fn request_cpu_kind(kind: u32)");
    let request_with = block(roster, "fn request_cpu_kind_with(kind: u32,");
    let readiness = block(roster, "pub fn cpu_reload_ready() -> bool");
    let readiness_with = block(roster, "fn cpu_reload_ready_with(read_scope:");
    let notice_blocked = block(roster, "pub(crate) fn notice_blocked() -> bool");
    let notice_with = block(roster, "fn notice_blocked_with(backend_ready:");
    let preload_pending = block(cpu, "pub(super) fn preload_pending()->bool");
    let intercept = block(cpu,
        "pub(super) fn intercept_with(role:Role,selection:Selection,user_request:bool,requester:Requester,read_menu:impl Fn()->TrainingModpackMenu)->Option<crate::engine::swap::cycle_members::Admission>");

    assert!(player.contains(
        "pub(super) fn intercept_with(role:Role,selection:Selection,user_request:bool,requester:Requester,read_menu:impl Fn()->TrainingModpackMenu)->Option<crate::engine::swap::cycle_members::Admission>"
    ));
    let player_stub = "pub fn intercept_with(_: Role, _: Selection, _: bool, _: Requester, _: impl Fn() -> super::TrainingModpackMenu) -> Option<super::Admission> { None }";
    assert!(saved_alpha.contains(
        "pub(super) fn intercept_with(roster_role: Role, selection: Selection, read_menu: impl Fn() -> TrainingModpackMenu) -> Option<bool>"
    ));
    let saved_stub = "pub fn intercept_with(_: Role, _: Selection, _: impl Fn() -> super::TrainingModpackMenu) -> Option<bool> { *super::SAVED_RESULT.lock() }";

    let model_player = include_str!("../src/model/mii/ordinary_player.rs");
    let owned = block(
        roster,
        "fn queue_owned(role: Role, selection: Selection, restoring: bool, once: bool, owner: Requester)",
    );
    let live_owner = block(roster, "fn live_owner(role: Role, kind: u32) -> Requester");
    let sync_selection = block(roster, "fn sync_selection(self, fighter: TrioFighter, owner: Requester)");
    let persists = block(model_player, "pub fn persists_selection(owner:Requester)->bool");
    let mut fixture = replace_once(FIXTURE.to_owned(), "// REQUESTER_MODEL", &requester_model());
    let policy = include_str!("../src/model/state/costume_restore.rs");
    fixture = replace_once(fixture, "// RECORDING_POLICY", block(policy, "pub fn recording_blocks_swap("));
    let clip_commits = block(roster, "fn clip_commits(role: Role, selection: Selection, user: bool)");
    fixture = replace_once(fixture, "// CLIP_COMMITS", &clip_commits.replace("super::roster_requests::", "roster_requests::"));
    let selection_impl = block(roster, "impl Selection {");
    let state_blocks_roster = block(roster, "fn state_blocks_roster(restores_costume: bool)");
    let recording_blocks = block(roster, "fn recording_blocks(owner: Requester)");
    let recording_busy = roster.lines().find(|line| line.starts_with("const RECORDING_BUSY:"))
        .expect("the production recording notice");
    fixture = replace_once(
        fixture,
        "// QUEUE_OWNED",
        &format!("{selection_impl}\n{state_blocks_roster}\n{recording_busy}\n{recording_blocks}\n{owned}"),
    );
    fixture = replace_once(fixture, "// LIVE_OWNER", live_owner);
    fixture = replace_once(fixture, "// SYNC_SELECTION", sync_selection);
    fixture = replace_once(fixture, "// PERSISTS_SELECTION", persists);
    // RESHIP-3: the card moved admission and its notice into one pure owner.
    // Execute that production dependency along with the extracted runtime caller.
    let ordinary_cpu = include_str!("../src/model/mii/ordinary_cpu.rs");
    let admission = block(ordinary_cpu, "pub fn cpu_intercept_admission(");
    let busy_notice = ordinary_cpu.lines()
        .find(|line| line.starts_with("pub const SWAP_BUSY_NOTICE:"))
        .expect("the production admission notice");
    fixture = replace_once(fixture, "pub mod mii {", &format!(
        "pub mod mii {{ pub mod ordinary_cpu {{ {busy_notice}\n{admission} }}"
    ));
    let cycle_members = include_str!("../src/model/swap/cycle_members.rs");
    let admission_type = block(cycle_members, "pub enum Admission {");
    let over_pending = block(cycle_members, "pub const fn over_pending(");
    let admitted = block(cycle_members, "pub fn admitted(");
    let loading_notice = cycle_members.lines()
        .find(|line| line.starts_with("pub const FIGHTER_STILL_LOADING:"))
        .expect("the production pending-request notice");
    fixture = replace_once(fixture, "// ADMISSION_MODEL", &format!(
        "#[derive(Clone, Copy, Debug, PartialEq, Eq)]\n{admission_type}\n{over_pending}\n{admitted}\n{loading_notice}"
    ));
    fixture = replace_once(fixture, "// CPU_PRELOAD_PENDING", preload_pending);
    // Existing fixture assertions call the wrapper; routing executes the exact
    // closure-based native-owner implementation extracted above.
    let cpu_intercept = format!("{intercept}\npub fn intercept(role: Role, selection: Selection, user_request: bool) -> Option<Admission> {{ intercept_with(role, selection, user_request, Requester::User, || setting(&MENU)) }}");
    fixture = replace_once(fixture, "// CPU_INTERCEPT", &cpu_intercept);
    fixture = replace_once(
        fixture,
        "// NOTICE_BLOCKED",
        &format!("{notice_blocked}\n{notice_with}"),
    );
    fixture = replace_once(
        fixture,
        "// QUEUE_ADMITTED",
        &format!("{queue}\n{queue_with}"),
    );
    fixture = replace_once(
        fixture,
        "// CPU_RELOAD_READY",
        &format!("{readiness}\n{readiness_with}"),
    );
    fixture = replace_once(
        fixture,
        "// REQUEST_CPU_KIND",
        &format!("{request}\n{request_with}"),
    );
    fixture = replace_once(fixture, "// PLAYER_INTERCEPT_STUB", player_stub);
    fixture = replace_once(fixture, "// SAVED_ALPHA_INTERCEPT_STUB", saved_stub);
    fixture.push_str(
        r#"
// Dependency stand-ins for the real closure-taking runtime fragments.
type Scope = RequestScope;
impl Role {
    fn enabled_with(self, read_menu: impl Fn() -> TrainingModpackMenu) -> bool {
        let _ = read_menu();
        self.enabled()
    }
}
"#,
    );

    run_fixture("roster-request-handoff", &fixture);
}

pub(super) fn native_read_guard() -> &'static str {
    block(include_str!("../src/model/state/mod.rs"), "pub fn read_while_current<")
}

pub(super) fn run_fixture(label: &str, fixture: &str) {
    run_fixture_with_flags(label, fixture, &[]);
}

fn run_fixture_with_flags(label: &str, fixture: &str, flags: &[&str]) {
    let dir = crate::test_scratch::Scratch::new(label);
    let input = dir.join("actual.rs");
    let binary = dir.join(format!("actual{}", std::env::consts::EXE_SUFFIX));
    fs::write(&input, fixture).unwrap();
    let compiler = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let compiled = Command::new(compiler)
        .args(["--edition=2021", "--test"])
        .args(flags)
        .arg(&input)
        .arg("-o")
        .arg(&binary)
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "actual runtime fragments did not compile: {}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    let run = Command::new(&binary)
        .args(["--test-threads=1", "--nocapture"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&run.stdout);
    print!("{stdout}");
    assert!(stdout.lines().any(|line| line.strip_prefix("running ").and_then(|s| s.split_whitespace().next())
        .and_then(|n| n.parse::<usize>().ok()).is_some_and(|n| n > 0)), "{label} ran zero nested tests: {stdout}");
    assert!(
        run.status.success(),
        "{label} regression failed ({}):\n{}\n{}",
        run.status,
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}

const FIXTURE: &str = include_str!("support/roster_request_handoff_fixture.rs");

#[test]
fn only_the_own_install_clear_preserves_the_editor() {
    let training = include_str!("../src/runtime/lobby/training/mod.rs");
    let recorder = include_str!("../src/runtime/features/recorder.rs");
    assert!(block(training, "pub(crate) fn clear_session_state(keep_clip:").contains("clear_session_state_for(keep_clip, None)"));
    assert!(block(training, "pub(crate) fn clear_session_state_for(").contains("recorder::session_clear(origin, keep_clip)"));
    assert!(block(recorder, "pub fn session_clear(").contains("named_macros::clear_session(keep_clip)"));
    for (production, sites) in [
        (include_str!("../src/runtime/roster/character_roster.rs"), 1),
        (include_str!("../src/runtime/mii/mii_ordinary_player.rs"), 2),
        (include_str!("../src/runtime/mii/mii_ordinary_cpu.rs"), 2),
    ] {
        let clears: Vec<_> = production.lines().filter(|line| {
            let line = line.trim_start();
            line.contains("training::clear_session_state(")
                || (line.contains("clear_roster_session(") && !line.starts_with("fn clear_roster_session("))
        }).collect();
        assert_eq!(clears.len(), sites, "each warm and cold dispatch retains its clear");
        if sites == 2 {
            assert!(clears.iter().any(|line| line.contains("if owned.permits(track.token) { clear_roster_session(")));
        }
        assert!(clears.iter().all(|l| l.contains("roster_requests::owns_install(") || l.contains("clear_roster_session(")));
        if production.contains("fn clear_roster_session(") {
            assert!(block(production, "fn clear_roster_session(").contains("clear_session_state_for(!saved && super::roster_requests::owns_install(player, kind)"));
        }
    }
    let named = include_str!("../src/runtime/macros/named_macros.rs");
    let event = named.lines().find(|l| l.starts_with("enum Lifecycle ")).unwrap();
    let producer = block(named, "pub fn clear_session(");
    let flags = ["static SUSPENDED:", "static END_DUE:"].map(|head|
        named.lines().find(|line| line.starts_with(head)).expect(head)
    ).join("\n");
    let source = include_str!("support/clip_clear_fixture.rs").replace("// EVENT", event)
        .replace("// LIFECYCLE_FLAGS", &flags)
        .replace("// PRODUCER", &format!("{producer}\nuse clear_session as clear_for_test;"))
        .replace("// DRAIN",block(named,"pub fn worker_lifecycle()"));
    let scratch = crate::test_scratch::Scratch::new("clip-install-clear");
    let src = scratch.join("clear.rs");
    let exe = scratch.join("clear");
    fs::write(&src, source).unwrap();
    let build = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
        .args(["--edition=2021","-Awarnings"]).arg(src).arg("-o").arg(&exe).output().unwrap();
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    let run = Command::new(exe).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
}

#[test]
fn clip_switch_reports_the_rosters_answer_on_the_next_worker_pass() {
    let runtime = include_str!("../src/runtime/macros/replay_capture.rs");
    let source = include_str!("support/clip_admission.rs")
        .replace("// REQUESTER_MODEL", &requester_model())
        .replace("// WORKER", block(runtime, "fn service_wanted_fighter()"))
        .replace("PROJECT_ROOT", &env!("CARGO_MANIFEST_DIR").replace('\\', "/"));
    let scratch = crate::test_scratch::Scratch::new("clip-admission");
    let src = scratch.join("check.rs");
    let exe = scratch.join("check");
    fs::write(&src, source).unwrap();
    let build = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
        .args(["--edition=2021", "-Awarnings"]).arg(src).arg("-o").arg(&exe).output().unwrap();
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    let run = Command::new(exe).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
}

#[test]
fn the_editor_asks_for_a_fighter_only_while_no_copy_packages_load() {
    // Both's CPU switch is not a clip ticket (`editor.switch`), so the wait sits where the editor asks: f5-proof-xps-1
    // and f5-proof-ally-1 showed a wait on the ticket's BUSY bit never held Player 1's request back.
    let editor = include_str!("../src/runtime/macros/replay_capture.rs");
    let wanted = block(editor, "fn service_wanted_fighter()");
    assert!(wanted.contains("editor.wanted_fighter().is_some() && SLOT.released() && !roster_requests::copies_loading()"));
    let requests = include_str!("../src/runtime/roster/roster_requests.rs");
    let service = block(requests, "pub(crate) fn service()");
    assert!(service.contains("super::copy_packages::loading(base, 0) || super::copy_packages::loading(base, 1)"));
    assert!(service.contains("COPIES_LOADING.store(false, Ordering::Release);"));
    assert!(service.contains("let busy = super::character_roster::notice_blocked();"), "the ticket's BUSY bit is the roster's alone");
}

#[test]
fn a_copy_package_acquisition_is_published_at_once() {
    // The CPU's bank takes a package as it becomes ready, after that frame's `service` read "resident"; the editor's
    // worker asks for Player 1 twelve milliseconds later (f5-diag-xps-3). The acquisition itself raises the flag.
    let packages = include_str!("../src/runtime/roster/copy_packages.rs");
    let sync = block(packages, "pub(crate) unsafe fn sync(");
    let (acquire, mark) = ("call(acquire, g68, acquisition);", "if !plan.acquire.is_empty() { super::roster_requests::copies_acquired(); }");
    assert!(sync.contains(mark));
    assert!(sync.find(acquire) < sync.find(mark));
    let requests = include_str!("../src/runtime/roster/roster_requests.rs");
    assert!(block(requests, "pub(crate) fn copies_acquired()").contains("COPIES_LOADING.store(true, Ordering::Release);"));
    assert!(block(requests, "pub(crate) fn copies_loading() -> bool").contains("COPIES_LOADING.load(Ordering::Acquire)"));
}
#[test]
fn copy_package_readiness_has_one_native_query_shared_with_admit() {
    let source = include_str!("../src/runtime/roster/copy_packages.rs");
    let loading = block(source, "pub(crate) unsafe fn loading(base: usize, role: usize) -> bool");
    let admit = block(source, "pub(crate) unsafe fn admit(");
    let read = "fields::read::<usize>(vtable, 0x30)";
    assert_eq!(source.matches(read).count(), 1);
    assert!(loading.contains(read));
    assert!(loading.contains("!ready(g68)"));
    assert!(admit.contains("let resident = !loading(base, role);"));
}

#[test]
fn copy_admission_reads_the_role_holdings_once_before_the_native_query() {
    // One emptiness read, in `loading`, and its guard is gone before the trace below takes the lock again.
    let source = include_str!("../src/runtime/roster/copy_packages.rs");
    let loading = block(source, "pub(crate) unsafe fn loading(base: usize, role: usize) -> bool");
    let admit = block(source, "pub(crate) unsafe fn admit(");
    assert!(loading.contains("if HELD[role].lock().is_empty() { return false; }"));
    assert!(!admit.contains("is_empty()"));
}

#[test]
fn dropped_and_refused_clip_tickets_show_their_own_notices() {
    let source = include_str!("../src/runtime/macros/replay_capture.rs");
    let service = block(source, "fn service_wanted_fighter()");
    assert!(service.contains(
        "if outcome == Some(roster_requests::ClipOutcome::Dropped) {\n            notify(crate::engine::swap::cycle_members::FIGHTER_STILL_LOADING.into());\n        } else {\n            notify(FIGHTER_REFUSED.into());\n        }"
    ));
    assert!(service.contains("Some(roster_requests::ClipOutcome::Refused | roster_requests::ClipOutcome::Dropped) => FighterOutcome::Refused"));
}

#[test]
fn saved_costume_and_drill_borrow_use_owned_look_requests() {
    let roster = include_str!("../src/runtime/roster/character_roster.rs");
    let save = block(roster, "fn request_saved_costume(");
    let drill = block(roster, "fn request_practice_cpu_in(");
    assert!(drill.contains("scope(Role::Cpu).filter(|s| s.session == session)"));
    assert!(save.contains("FighterLook::exact(kind, costume)"));
    assert!(save.contains("Requester::SavedCostume"));
    assert!(save.contains("scope(role).filter(|scope| scope.session == origin)"));
    let costume = include_str!("../src/runtime/features/states/costume_restore.rs");
    assert!(costume.contains("roster::request_saved_costume(pending.origin,"));
    assert!(drill.contains("Requester::Practice"));
    assert!(block(roster, "enum Selection").contains("Direct(FighterLook)"));
    for adapter in [
        include_str!("../src/runtime/mii/mii_ordinary_player.rs"),
        include_str!("../src/runtime/mii/mii_ordinary_cpu.rs"),
    ] {
        let prepare = block(adapter, "unsafe fn begin_prepare(");
        assert!(prepare.contains("look, inherited)"));
        assert!(prepare.contains("resolve_form_palette("));
        assert!(!prepare.contains("is_saved_costume"));
    }
}

#[test]
fn partner_refresh_keeps_only_the_settled_costume_in_both_staged_receipts() {
    for (label, adapter) in [
        ("player", include_str!("../src/runtime/mii/mii_ordinary_player.rs")),
        ("cpu", include_str!("../src/runtime/mii/mii_ordinary_cpu.rs")),
    ] {
        let prepare = block(adapter, "unsafe fn begin_prepare(");
        let start = prepare.find("// A ready owned bank whose live member").unwrap();
        let end = prepare[start..].find("let bank_same=").unwrap() + start;
        let fixture = r#"
struct Snapshot { descriptor: [u8; 0x70], layout: Layout }
struct Layout;
impl Layout { fn waiting(&self) -> bool { false } }
struct Request(bool);
static RECEIPTS: std::sync::Mutex<Vec<(bool, u32, u8, bool)>> = std::sync::Mutex::new(Vec::new());
mod runtime {
    pub mod diag_log {
        pub fn ic_refresh(cpu: bool, kind: u32, costume: u8, solo: bool) {
            crate::RECEIPTS.lock().unwrap().push((cpu, kind, costume, solo));
        }
    }
}
DESCRIPTOR_KIND
impl Request { fn refresh_partners(&self) -> bool { self.0 } }
fn stage(mut descriptor: [u8; 0x70], current: &Snapshot, request: Request) -> ([u8; 0x70], bool) {
    let restore: Option<()> = None;
    STAGE_AND_COMPARE
    (descriptor, colour_change)
}
#[test]
fn original_and_repeated_partner_transitions() {
    for live_colour in [2, 6] {
        let mut live = Snapshot { descriptor: [0x91; 0x70], layout: Layout };
        live.descriptor[0x41] = live_colour;
        for count in [1u32, 2, 1, 2] {
            let mut staged = [0x37; 0x70];
            staged[0x14..0x18].copy_from_slice(&count.to_le_bytes());
            staged[0x18..0x1c].copy_from_slice(&0x4bu32.to_le_bytes());
            staged[0x1c..0x20].copy_from_slice(&(if count == 2 { 0x4cu32 } else { u32::MAX }).to_le_bytes());
            staged[0x28..0x2c].copy_from_slice(&count.to_le_bytes());
            staged[0x41] = 2;
            let mut wanted = staged;
            wanted[0x41] = live_colour;
            assert_eq!(stage(staged, &live, Request(true)), (wanted, false));
            assert_eq!(stage(staged, &live, Request(false)), (staged, live_colour != 2));
            let mut receipts = RECEIPTS.lock().unwrap();
            assert_eq!(receipts.as_slice(), &[(ROLE_CPU, 0x4b, live_colour, count == 1)]);
            receipts.clear();
            live.descriptor = wanted;
        }
    }
}
"#.replace("STAGE_AND_COMPARE", &prepare[start..end])
            .replace("DESCRIPTOR_KIND", block(adapter, "fn descriptor_kind("))
            .replace("ROLE_CPU", if label == "cpu" { "true" } else { "false" });
        run_fixture(label, &fixture);
    }
}

#[test]
fn waiting_hud_writes_keep_the_issuing_pane_and_pre_p1_loader() {
    let roster = include_str!("../src/runtime/roster/character_roster.rs");
    let portrait = include_str!("../src/runtime/mii/mii_hud_portrait.rs");
    let mut fixture = include_str!("support/waiting_hud_receipts.rs").to_owned();
    for (marker, source, items) in [
        ("// ICON_LOADER", roster, &[
            "struct WaitingIconLoader {", "impl WaitingIconLoader {", "unsafe fn waiting_icon_loader(",
            "unsafe fn load_local_waiting_icons(", "unsafe fn load_online_waiting_icons(",
            "unsafe fn preload_waiting_icons(",
        ][..]),
        ("// WAITING_PORTRAIT", portrait, &["unsafe fn bind_target(", "unsafe fn waiting_uv("][..]),
    ] {
        let selected = items.iter().map(|item| block(source, item)).collect::<Vec<_>>().join("\n");
        fixture = fixture.replace(marker, &selected);
    }
    run_fixture("waiting-hud-receipts", &fixture);
}

#[test]
fn clip_browser_release_status_needs_the_issuing_actor() {
    let named = include_str!("../src/runtime/macros/named_macros.rs");
    let browser = include_str!("../src/runtime/macros/replay_capture.rs");
    let practice = include_str!("../src/runtime/lobby/training/practice.rs");
    let mut fixture = include_str!("support/browser_panel_release_receipts.rs").to_owned();
    for (marker, source, items) in [
        ("// NAMED_PANEL", named, &["unsafe fn panel_actor_live(", "pub unsafe fn hold_panel_fighter("][..]),
        ("// CLIP_BROWSER", browser, &["pub(super) unsafe fn browser_needs_native_update("][..]),
        ("// PANEL_LOOKUP", practice, &[
            "pub unsafe fn panel_entry_in(", "unsafe fn native_entry_while(", "pub(crate) unsafe fn role_in_while(",
        ][..]),
    ] {
        let selected = items.iter().map(|item| block(source, item)).collect::<Vec<_>>().join("
");
        fixture = fixture.replace(marker, &selected);
    }
    run_fixture("clip-browser-release-receipt", &fixture);
}
