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

#[test]
fn native_gc_loop_preserves_well_formed_cells_and_skips_only_collectable_nulls() {
    // Execute the differing prefix of the two 13.0.5 loops. Its live output is the
    // object supplied to the shared colour test and marking call, or a skip.
    let source = include_str!("../src/runtime/roster/native_gc_guard.rs");
    let words = |name: &str| {
        let rhs = source.split_once(name).unwrap().1.split_once("= [").unwrap().1.split_once("];").unwrap().0;
        rhs.lines().flat_map(|line| line.split("//").next().unwrap().split(|c: char| !(c.is_ascii_hexdigit() || c == 'x'))
            .filter_map(|s| s.strip_prefix("0x")).map(|s| u32::from_str_radix(s, 16).unwrap())).collect::<Vec<_>>()
    };
    let stock = words("const EXPECTED:");
    let mut patched = stock.clone();
    let changes = words("const PATCHES:");
    assert_eq!((stock.len(), changes.len()), (15, 6));
    for change in changes.as_chunks::<2>().0 {
        patched[((change[0] - 0x38ffcc0) / 4) as usize] = change[1];
    }
    assert_eq!(stock[0], 0xf9401a89); // x9 = constants table
    assert_eq!(stock[5..], [0x39402429, 0x7200053f, 0x54000080, 0xaa1303e0, 0x97fff997,
        0xb9401688, 0x910006d6, 0x910042b5, 0xeb28c2df, 0x54fffe4b]);
    assert_eq!((patched[0], &patched[5..]), (stock[0], &stock[5..]));
    fn mark(words: &[u32], cells: &[[u64; 2]], index: usize, colour: u8) -> Result<Option<u64>, ()> {
        let (mut x9, mut x10, mut x1) = (0, 0, u64::MAX);
        let x21 = index * 16;
        for &op in &words[1..5] {
            match op {
                0x8b15012a => x10 = x9 + x21 as u64, // add x10, x9, x21
                0x3940214a => x10 = u64::from(cells[x10 as usize / 16][1] as u8),
                0x8b150129 => x9 += x21 as u64, // add x9, x9, x21
                0xa9402921 => [x1, x10] = cells[x9 as usize / 16],
                0x3630010a if x10 & 0x40 == 0 => return Ok(None),
                0xf8756921 => x1 = cells[(x9 as usize + x21) / 16][0],
                0xb40000e1 if x1 == 0 => return Ok(None),
                0x3630010a | 0xb40000e1 => {}
                _ => panic!("unexpected guard instruction {op:#x}"),
            }
        }
        if x1 == 0 { return Err(()); } // stock ldrb w9, [x1, #9]
        Ok((colour & 3 != 0).then_some(x1))
    }
    for tag in 0..=255u64 {
        let cells = [[0, 0], [0x8140, 0xaafe_1234_5678_0000 | tag], [0x9270, !tag]];
        for colour in 0..=255 {
            for index in 0..cells.len() {
                assert_eq!(mark(&patched, &cells, index, colour), mark(&stock, &cells, index, colour));
            }
        }
    }
    let malformed = [[0, 0x40]];
    assert_eq!(mark(&stock, &malformed, 0, 3), Err(()));
    assert_eq!(mark(&patched, &malformed, 0, 3), Ok(None));
}
