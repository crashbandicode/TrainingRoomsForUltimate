//! One wrapper per native (lead ruling 2026-11-02, after the package 2 merge): every game function the plugin calls through the
//! grant check is wrapped by exactly one function of the native-call layers (`runtime::game::natives`, `runtime::state_natives`).
//! Two wrappers of one address drift apart (defaults, argument order, fixed arguments) and the capability model cannot tell them
//! apart; the one kept is the `game::natives` one.

use crate::callgraph;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

// This wrapper only holds a staged value, so the native layout and byte
// mutation tests can run on the host without invoking the install address.
macro_rules! lib_unit_tests {
    ($($body:tt)*) => { $($body)* };
}

#[path = "../src/runtime/roster/native_fighter_install.rs"]
mod native_fighter_install;

/// The modules that call game functions through an `at::<F>(offset)` grant check.
const LAYERS: [&str; 2] = ["src/runtime/game.rs", "src/runtime/state_natives.rs"];

/// `(function, offset constant)` for every line of a layer that calls or grants a native by an `*_OFFSET` constant.
fn wrapped(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut current = String::new();
    for line in text.lines() {
        if let Some(at) = line.find("fn ") {
            let name: String = line[at + 3..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            if !name.is_empty() {
                current = name;
            }
        }
        let calls = line.contains("at::<") || line.contains("granted(") || line.contains("transmute(text_base() + ");
        if !calls || current.is_empty() {
            continue;
        }
        for word in line.split(|c: char| !(c.is_alphanumeric() || c == '_')) {
            if word.ends_with("_OFFSET") && word.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
                out.push((current.clone(), word.to_owned()));
            }
        }
    }
    out
}

#[test]
fn no_native_address_is_wrapped_twice() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let offsets = callgraph::model_offsets(&root.join("src/model"));
    let mut by_address: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    let mut seen = 0;
    for layer in LAYERS {
        let text = fs::read_to_string(root.join(layer)).unwrap();
        for (function, constant) in wrapped(&text) {
            let address = *offsets.get(&constant).unwrap_or_else(|| panic!("{layer}::{function} names {constant}, which is not a model offset"));
            let who = format!("{layer}::{function}");
            let list = by_address.entry(address).or_default();
            if !list.contains(&who) {
                list.push(who);
                seen += 1;
            }
        }
    }
    assert!(seen > 50, "the scan found {seen} wrappers: the layers' shape changed, update the scan");
    let twice: Vec<String> = by_address.iter().filter(|(_, who)| who.len() > 1).map(|(a, who)| format!("{a:#x}: {}", who.join(", "))).collect();
    assert!(twice.is_empty(), "natives wrapped more than once (keep the runtime::game::natives one):\n{}", twice.join("\n"));
}

#[test]
fn the_scan_sees_a_duplicate() {
    let text = "pub unsafe fn a(x: usize) -> f32 {\n    at::<extern \"C\" fn(usize) -> f32>(s::POS_Y_OFFSET).map_or(0.0, |f| f(x))\n}\n\
                pub unsafe fn b(x: usize) -> f32 {\n    at::<extern \"C\" fn(usize) -> f32>(sites_pkg2::POS_Y_OFFSET).map_or(0.0, |f| f(x))\n}\n";
    assert_eq!(wrapped(text), vec![("a".to_owned(), "POS_Y_OFFSET".to_owned()), ("b".to_owned(), "POS_Y_OFFSET".to_owned())]);
}

#[test]
fn kirby_cleanup_never_uses_an_activity_predicate_as_an_object_pointer() {
    // ABI regression: the pinned predicate returned x0=1 in lr14. A guarded
    // function address is not proof that its result has the right type.
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let game = fs::read_to_string(root.join("src/runtime/game.rs")).unwrap();
    assert!(!game.contains("sites_pkg6::ROSTER_FIND_BATTLE_OBJECT_OFFSET"));
    let common = fs::read_to_string(root.join("src/runtime/compat/common.rs")).unwrap();
    assert!(common.contains("pub unsafe fn try_get_fighter_object(entry: i32) -> Option<std::ptr::NonNull<smash::app::Fighter>>"));
    assert!(common.contains("entry_cells::read_cleanup_body("));
    assert!(!common.contains("natives::find_battle_object("));
    let sources = fs::read_to_string(root.join("src/runtime/roster/character_sources.rs")).unwrap();
    assert!(sources.contains("common::try_get_fighter_object(entry)"));
    assert!(sources.contains("entry_cells::cleanup_identity_matches("));
    assert!(sources.contains("body as usize, (*body).battle_object_id"));
    assert!(sources.contains("object.module_accessor as usize, object.battle_object_id"));
    assert!(sources.contains("clear(object.as_ptr(), 0)"));
}

// The descriptor, presentation and teardown live on Switch. These assertions
// pin the audited seams in the same host suite as the other native wrappers.
#[test]
fn cold_form_install_names_only_the_native_costume_byte() {
    let native = include_str!("../src/runtime/roster/native_fighter_install.rs");
    assert!(native.contains("const COSTUME: usize = 0x41;"), "native descriptor colour is +0x41");
    let setter = native.split("fn set_costume(").nth(1).expect("a staged native costume setter");
    let setter = setter.split("\n    }").next().unwrap();
    assert!(setter.contains("costume > 7"), "invalid colours must leave the descriptor untouched");
    assert!(setter.contains("self.0[COSTUME] = costume;"), "change the local copied descriptor");
    assert_eq!(setter.matches("self.0[").count(), 1, "write exactly one descriptor byte");
}

#[test]
fn cold_form_presents_colour_at_the_native_role_row() {
    let native = include_str!("../src/runtime/roster/presentation.rs");
    let setter = native.split("fn publish_costume(").nth(1).expect("role-scoped presentation publication");
    let setter = setter.split("\n}").next().unwrap();
    assert!(setter.contains("PRESENTATION_ROWS_OFFSET") && setter.contains("PRESENTATION_ROW_STRIDE"));
    assert!(setter.contains("PRESENTATION_ROW_COLOUR") && setter.contains("write_unchecked"));
    assert!(setter.contains("owner as usize"), "only the triggering role's +0x19 changes");
}

#[test]
fn cold_form_reload_releases_through_the_owner_before_native_configure() {
    let native = include_str!("../src/runtime/roster/native_body_bank.rs");
    assert!(native.contains("fn before_costume_reload("), "dedicated forced-colour teardown");
    assert!(native.contains("fn resource_costume("), "read the actual resource owner, not just the descriptor");
    let reload = native.split("fn reload_room(").nth(1).unwrap();
    let reload = reload.split("\n}").next().unwrap();
    assert!(reload.contains("costume_changed"), "memory admission must discriminate same-kind costume replacement");
}

#[test]
fn form_hud_readback_samples_the_committed_costume_of_the_existing_owner_slot() {
    let native = include_str!("../src/runtime/roster/presentation.rs");
    let observation = native.split("unsafe fn observe(").nth(1).unwrap().split("\n}").next().unwrap();
    assert!(observation.contains("mii_hud_portrait::slot_of_owner(base, owner)"));
    assert!(observation.contains("fields::read::<u32>(p, 0x178)"));
    assert!(native.lines().any(|line| line.contains("[Hud] readback owner=") && line.contains("slot_costume=")));
    assert!(native.lines().any(|line| line.contains("[Hud] state_load owner=") && line.contains("slot_costume=")));
}
