//! The sites package 4 adds (SPEC-input-01 §4, SPEC-input-05 §4), checked against the owned 13.0.5 ELF:
//! each Called row is the symbol it claims, every row's 64 bytes are the ELF's, the AI epilogue hook sits
//! on the one path that follows the controller write, and no site or guard window is near a site of the
//! CPU pilot plugin or of another row of this plugin.

use crate::common;

use crate::model;

use model::guard::{guard_outcome, GuardOutcome, SeamKind, GUARD_BYTES};
use model::{capabilities, sites};
use model::sites_pkg4::{self as pkg4, SITES};

// `work_get_int` is package 2's row (`sites_pkg2`, symbol checked in `tests/cpu_sites.rs`); the recorder
// calls that row, so this table does not repeat it.
const SYMBOLS: [(&str, &str); 5] = [
    ("posture_lr", "_ZN3app8lua_bind22PostureModule__lr_implEPNS_26BattleObjectModuleAccessorE"),
    ("stop_is_stop", "_ZN3app8lua_bind24StopModule__is_stop_implEPNS_26BattleObjectModuleAccessorE"),
    ("work_set_int", "_ZN3app8lua_bind24WorkModule__set_int_implEPNS_26BattleObjectModuleAccessorEii"),
    ("model_set_color_rgb", "_ZN3app8lua_bind31ModelModule__set_color_rgb_implEPNS_26BattleObjectModuleAccessorEfffNS_16MODEL_COLOR_TYPEE"),
    ("fighter_manager_get_entry", "_ZN3app8lua_bind38FighterManager__get_fighter_entry_implEPNS_14FighterManagerENS_14FighterEntryIDE"),
];

/// The pilot's sites (see `tests/cpu_sites.rs`).
const PILOT_SITES: [usize; 23] = [
    0x1750df0, 0x1751ce8, 0x2da180, 0x6b8400, 0x2d8d40, 0x375ef8c, 0x59970, 0x37a2270, 0x376309c, 0x1d59560,
    0x147fb64, 0x150ea38, 0x1d59dc4, 0x1d5b5a8, 0x1d5b650, 0x1d5a590, 0x1d5a840, 0x32f22c4, 0x376db18, 0x32f1630,
    0x30c770, 0x3119d0, 0x1671650,
];

fn find(name: &str) -> &'static model::sites::Site {
    SITES.iter().find(|s| s.name == name).unwrap_or_else(|| panic!("no row {name}"))
}

#[test]
fn rows_are_the_symbols_they_name() {
    let Some(owned) = common::owned_main("rows_are_the_symbols_they_name") else { return };
    for (row, symbol) in SYMBOLS {
        assert_eq!(owned.symbol(symbol), Some(find(row).offset), "{row} is not {symbol}");
    }
}

#[test]
fn the_named_offsets_are_the_rows() {
    for (name, offset) in [
        ("posture_lr", pkg4::POSTURE_LR_OFFSET),
        ("stop_is_stop", pkg4::STOP_IS_STOP_OFFSET),
        ("work_set_int", pkg4::WORK_SET_INT_OFFSET),
        ("model_set_color_rgb", pkg4::MODEL_SET_COLOR_RGB_OFFSET),
        ("fighter_manager_get_entry", pkg4::FIGHTER_MANAGER_GET_ENTRY_OFFSET),
    ] {
        assert_eq!(find(name).offset, offset, "{name}");
    }
}

#[test]
fn every_row_matches_the_owned_elf() {
    let Some(owned) = common::owned_main("every_row_matches_the_owned_elf") else { return };
    for site in &SITES {
        assert_eq!(owned.window(site.offset), site.guard, "{} at {:#x}", site.name, site.offset);
    }
    // Names are unique across both tables.
    for site in &SITES {
        assert!(sites::find(site.name).is_none(), "{} is also a row of sites.rs", site.name);
        assert_eq!(SITES.iter().filter(|s| s.name == site.name).count(), 1);
    }
}

#[test]
fn the_ai_epilogue_follows_the_controller_write() {
    let Some(owned) = common::owned_main("the_ai_epilogue_follows_the_controller_write") else { return };
    let word = |at: usize| {
        let w = owned.window(at);
        u32::from_le_bytes([w[0], w[1], w[2], w[3]])
    };
    // `ldr x8, [x19, #0x8]` (the CPU controller pointer of the AI object) twice before the writes of the
    // sticks and the clamped sticks, and `str w9, [x8, #0xc]` (the buttons) just before the epilogue.
    assert_eq!(word(0x2dbbac), 0xf940_0668);
    assert_eq!(word(0x2dbbb4), 0xf900_0d09, "str x9, [x8, #0x18]");
    assert_eq!(word(0x2dbbbc), 0xf900_0909, "str x9, [x8, #0x10]");
    assert_eq!(word(0x2dbbd0), 0xf900_2109, "str x9, [x8, #0x40]");
    assert_eq!(word(0x2dbbe0), 0xb900_0d09, "str w9, [x8, #0xc]");
    // The hooked word is the first of the epilogue (an `ldp d9, d8`, not PC-relative) and `x19` is
    // restored only by the `ldp x20, x19` after it, so the hook sees the AI object in x19.
    assert_eq!(word(pkg4::AI_EPILOGUE_OFFSET), 0x6d51_23e9);
    assert_eq!(word(0x2dbc4c), 0xa956_4ff4, "ldp x20, x19, [sp, #0x160]");
    assert_eq!(word(0x2dbc64), 0xd65f_03c0, "ret");
    // The function's entry word is the pilot's hook site; this hook is far from it.
    let entry = 0x2da180usize;
    assert!(pkg4::AI_EPILOGUE_OFFSET > entry + GUARD_BYTES);
}

fn assert_words(owned: &common::OwnedMain, words: &[(usize, u32)]) {
    for &(offset, expected) in words {
        let guard = owned.window(offset);
        let word = u32::from_le_bytes(guard[..4].try_into().unwrap());
        assert_eq!(word, expected, "main+{offset:#x}");
    }
}

#[test]
fn the_ai_history_cell_contains_the_current_native_sample() {
    let Some(owned) = common::owned_main("the_ai_history_cell_contains_the_current_native_sample") else { return };
    assert_words(&owned, &[
        // A new control initializes both rings and the cursor to zero.
        (0x6b7124, 0x5280_2902), // mov w2, #0x148
        (0x6b7128, 0x2a1f_03e1), // mov w1, wzr
        (0x6b714c, 0x9100_4320), // add x0, x25, #0x10
        (0x6b7158, 0x94cc_2452), // bl memset
        // Direct output carries the flick-jump bit. The history store reads the same
        // button source before this bit is added.
        (0x2dbbd4, 0xb94c_4269), // ldr w9, [x19, #0xc40]
        (0x2dbbdc, 0x3211_0129), // orr w9, w9, #0x8000
        (0x2dbbe0, 0xb900_0d09), // str w9, [x8, #0xc]
        (0x2dbbe4, 0xb941_526a), // ldr w10, [x19, #0x150]
        (0x2dbbe8, 0x7100_395f), // cmp w10, #14
        (0x2dbbec, 0x1a8a_c7ea), // csinc w10, wzr, w10, gt
        (0x2dbbf0, 0xb901_526a), // str w10, [x19, #0x150]
        // The actor and the history cell get the same vector, each as two qwords.
        (0x2dbbb0, 0xf940_06a9), // ldr x9, [x21, #8]
        (0x2dbbb8, 0xf940_02a9), // ldr x9, [x21]
        (0x2dbbf4, 0xf940_06ab), // ldr x11, [x21, #8]
        (0x2dbbf8, 0x9100_4269), // add x9, x19, #0x10
        (0x2dbbfc, 0x8b2a_d12a), // add x10, x9, w10, sxtw #4
        (0x2dbc00, 0xb94c_4268), // ldr w8, [x19, #0xc40]
        (0x2dbc04, 0xf900_054b), // str x11, [x10, #8]
        (0x2dbc08, 0xf940_02ab), // ldr x11, [x21]
        (0x2dbc0c, 0xf900_014b), // str x11, [x10]
        (0x2dbc10, 0xb981_526a), // ldrsw x10, [x19, #0x150]
        (0x2dbc14, 0x8b0a_0929), // add x9, x9, x10, lsl #2
        (0x2dbc18, 0xb901_0128), // str w8, [x9, #0x100]
    ]);
}

fn branch_target(offset: usize, word: u32) -> Option<usize> {
    let delta = if word & 0x7c00_0000 == 0x1400_0000 {
        ((word << 6) as i32) >> 6 // B / BL
    } else if word & 0xff00_0010 == 0x5400_0000 || word & 0x7e00_0000 == 0x3400_0000 {
        ((word << 8) as i32) >> 13 // B.cond / CBZ / CBNZ
    } else if word & 0x7e00_0000 == 0x3600_0000 {
        ((word << 13) as i32) >> 18 // TBZ / TBNZ
    } else {
        return None;
    };
    offset.checked_add_signed(delta as isize * 4)
}

#[test]
fn every_stock_ai_return_passes_through_the_history_commit() {
    let Some(owned) = common::owned_main("every_stock_ai_return_passes_through_the_history_commit") else { return };
    let entry = 0x2da180;
    let publish = 0x2dbbac;
    let return_at = 0x2dbc64;
    let end = 0x2dccb0;

    let (text, _) = owned.bytes[owned.text.offset..owned.text.offset + owned.text.size].as_chunks::<4>();
    let mut returns = Vec::new();
    let mut indirect = Vec::new();
    let mut branches_to_publication = Vec::new();
    let mut callers = Vec::new();
    for (i, bytes) in text.iter().enumerate() {
        let word = u32::from_le_bytes(*bytes);
        let offset = owned.text.addr + 4 * i;
        if (entry..end).contains(&offset) {
            if word & 0xffff_fc1f == 0xd65f_0000 {
                returns.push(offset);
            }
            if word & 0xffff_fc1f == 0xd61f_0000 {
                indirect.push(offset);
            }
        }
        if let Some(target) = branch_target(offset, word) {
            if (publish + 4..=return_at).contains(&target) {
                branches_to_publication.push((offset, target));
            }
            if target == entry {
                callers.push((offset, word));
            }
        }
    }
    assert_eq!(returns, [return_at]);
    assert_eq!(callers, [(0x6b8014, 0x97f0_885b)]);
    assert_eq!(branches_to_publication, [(0x2dbc24, 0x2dbc2c)], "only the post-commit countdown may skip a word");

    // All four computed branches use a signed word from .rodata as an offset from
    // the table pointer. The table setup and dispatch words pin that interpretation.
    let switches = [
        (0x2da308, 0x44a9bf4, 88),
        (0x2da968, 0x44a9b30, 49),
        (0x2dac40, 0x44a9de8, 10),
        (0x2dbf60, 0x44a9d54, 37),
    ];
    assert_eq!(indirect, switches.map(|(branch, _, _)| branch));
    assert_words(&owned, &[
        (0x2da2f0, 0x7101_5d5f), (0x2da2f4, 0x5400_00c8),
        (0x2da2f8, 0xf002_0e69), (0x2da2fc, 0x912f_d129), (0x2da300, 0xb8aa_792a), (0x2da304, 0x8b09_0149), (0x2da308, 0xd61f_0120),
        (0x2da94c, 0x7100_c19f), (0x2da950, 0x5400_0ea8),
        (0x2da954, 0xf002_0e6b), (0x2da958, 0x912c_c16b), (0x2da960, 0xb8ac_796c), (0x2da964, 0x8b0b_018b), (0x2da968, 0xd61f_0160),
        (0x2dac28, 0x7100_271f), (0x2dac2c, 0x5400_bdc8),
        (0x2dac30, 0xf002_0e68), (0x2dac34, 0x9137_a108), (0x2dac38, 0xb8b8_7909), (0x2dac3c, 0x8b08_0128), (0x2dac40, 0xd61f_0100),
        (0x2dbf44, 0x7100_911f), (0x2dbf48, 0x5400_00e8),
        (0x2dbf4c, 0xd002_0e6a), (0x2dbf50, 0x9135_514a), (0x2dbf58, 0xb8a8_7948), (0x2dbf5c, 0x8b0a_0108), (0x2dbf60, 0xd61f_0100),
    ]);
    for (branch, table, count) in switches {
        let section = owned.rodata;
        let table_offset = table - section.addr;
        assert!(table_offset + 4 * count <= section.size);
        let at = section.offset + table_offset;
        let (entries, _) = owned.bytes[at..at + 4 * count].as_chunks::<4>();
        for &delta in entries {
            let target = table.checked_add_signed(i32::from_le_bytes(delta) as isize).unwrap();
            assert!(target.is_multiple_of(4) && (entry..end).contains(&target), "main+{branch:#x} targets {target:#x}");
            assert!(!(publish + 4..=return_at).contains(&target), "main+{branch:#x} skips publication at {target:#x}");
        }
    }
}

#[test]
fn the_native_dispatch_reuses_player_history_and_follow_for_p2_control() {
    let Some(owned) = common::owned_main("the_native_dispatch_reuses_player_history_and_follow_for_p2_control") else { return };
    assert_words(&owned, &[
        (0x155c40c, 0xb94b_4d08), // read the Training Behavior choice
        (0x155c410, 0x5100_0908), // choice minus 2
        (0x155c41c, 0xd37d_f109), // convert the index to a bit shift
        (0x155c424, 0xf2e0_048a), // P2 Control (choice 8) gives byte 0x24
        (0x155c428, 0x9ac9_2549), // extract the selected byte
        (0x155cdb0, 0x97c5_6d40), // pass the type to the native setter
        (0x6b82c0, 0x3930_2001), // write the type to control +0xc08
        (0x6b8014, 0x97f0_885b), // bl AI think
        (0x6b801c, 0xaa13_03e0), // pass the same x19 control to follow
        (0x6b8038, 0x17f0_ff12), // b native follow
        (0x6b7b54, 0x3970_2268), // check the operation control byte
        (0x6b7b58, 0x7100_911f), // cmp w8, #0x24
        (0x6b7b5c, 0x5400_03a0), // b.eq physical input path
        (0x6b7bc4, 0x3970_226d), // check the operation control byte
        (0x6b7bc8, 0x7100_91bf), // cmp w13, #0x24
        (0x6b7bcc, 0x5400_0421), // b.ne away from physical input
        (0x6b7bd4, 0x97f4_fd9b), // bl physical pad collection
        (0x6b7be0, 0xf940_1108), // actor's vector getter via vtable +0x20
        (0x6b7bf0, 0xf940_1908), // actor's buttons getter via vtable +0x30
        (0x3f7410, 0x3dc0_0400), // getter loads 16 raw stick bytes from actor +0x10
        (0x3f7430, 0xb940_0c00), // getter loads buttons from actor +0xc
        (0x6b7bfc, 0xb941_526a), // read the same cursor
        (0x6b7c0c, 0x1a8a_c7ea), // advance with the same wrap
        (0x6b7c14, 0x3caa_d920), // write the raw stick vector to the current cell
        (0x6b7c20, 0x1210_7808), // clear the flick-jump bit from history
        (0x6b7c28, 0xb901_0128), // write the button word to the current cell
        (0x6b7c2c, 0x97f1_0015), // bl the same native follow
        (0x2f7cb0, 0xf944_c014), // linked control pointer at leader control +0x980
        (0x2f7cb4, 0xb400_ee74), // early exit with no linked control
        (0x2f8190, 0xb941_4108), // follow delay parameter
        (0x2f8194, 0x7100_3d1f), // clamp to at most 15 frames
        (0x2f819c, 0xb941_526a), // read the leader cursor
        (0x2f81bc, 0x3ce8_d921), // read the delayed raw stick vector
        (0x2f81c8, 0xb941_0108), // read the delayed button word
        (0x2f8264, 0xf940_1908), // look up current leader buttons separately
        (0x2f99fc, 0xf940_0689), // partner actor from the linked control
        (0x2f9a00, 0x7100_011f), // current-button test
        (0x2f9a04, 0x3211_014b), // candidate with the current flick-jump bit
        (0x2f9a08, 0x1a8a_1168), // choose the final button word
        (0x2f9a0c, 0xb900_0d28), // publish final partner buttons
    ]);
    assert_eq!(branch_target(0x6b8038, 0x17f0_ff12), Some(0x2f7c80));
    assert_eq!(branch_target(0x6b7c2c, 0x97f1_0015), Some(0x2f7c80));
    assert_eq!(branch_target(0x6b7b5c, 0x5400_03a0), Some(0x6b7bd0));
}

#[test]
fn partner_input_requires_exact_windows_and_is_independent_of_recording() {
    let names = ["partner_input_history_write", "partner_input_follow_link"];
    assert_eq!(pkg4::sites_of(sites::Feature::PartnerInput).map(|site| site.name).collect::<Vec<_>>(), names);
    assert!(capabilities::unit_usable(sites::Feature::PartnerInput, &|site| site.outcome(&site.guard).usable()));
    for name in names {
        let row = find(name);
        assert!(matches!(row.kind, SeamKind::Relied));
        for hook in capabilities::all_sites().filter(|site| capabilities::writes_code(site)) {
            assert!(!row.overlaps(hook), "{} and {} overlap", row.name, hook.name);
        }
        assert_eq!(row.outcome(&row.guard), GuardOutcome::Stock);
        for byte in 0..GUARD_BYTES {
            let mut changed = row.guard;
            changed[byte] ^= 1;
            assert_eq!(row.outcome(&changed), GuardOutcome::Foreign { first_diff: byte });
        }
        // A branch later in the window is ordinarily usable on a Relied row.
        let mut hook = row.guard;
        hook[60..64].copy_from_slice(&0x1400_0001u32.to_le_bytes());
        assert!(guard_outcome(&row.guard, &hook, row.kind).usable());
        let usable = |site: &sites::Site| if site.name == name { site.outcome(&hook).usable() } else { true };
        assert!(!capabilities::unit_usable(sites::Feature::PartnerInput, &usable));
        assert_eq!(capabilities::blocked_by(sites::Feature::PartnerInput, &usable), Some(name));
        assert!(capabilities::unit_usable(sites::Feature::Recording, &usable));
    }
}

#[test]
fn no_row_window_is_near_a_pilot_site_or_another_row() {
    for site in &SITES {
        for pilot in PILOT_SITES {
            assert!(
                site.offset + GUARD_BYTES <= pilot || pilot + GUARD_BYTES <= site.offset,
                "{} at {:#x} is within 0x40 of the pilot site {pilot:#x}",
                site.name,
                site.offset
            );
        }
    }
    // Hook rows must not overlap another HOOK or each other's first words; reads of pinned words
    // (Relied rows) deliberately overlap their hook, which is the point of the pin.
    for (i, a) in SITES.iter().enumerate() {
        for b in &SITES[i + 1..] {
            let hooks = matches!(a.kind, SeamKind::Hook { .. }) && matches!(b.kind, SeamKind::Hook { .. });
            // The two Combo Display observers are 0x3c apart: their windows overlap, which boot's two
            // phases (compare every window, then write) handle (SPEC-core-01 §6 "Overlapping thunks").
            let allowed = a.name == "combo_display_a" && b.name == "combo_display_b";
            if hooks && !allowed {
                assert!(!a.overlaps(b), "{} and {} overlap", a.name, b.name);
            }
        }
    }
    // Against the whole of sites.rs: no package-1/2 hook word window overlaps one of ours.
    for a in &SITES {
        for b in sites::SITES.iter() {
            if matches!(a.kind, SeamKind::Hook { .. }) && matches!(b.kind, SeamKind::Hook { .. }) {
                assert!(!a.overlaps(b), "{} and {} overlap", a.name, b.name);
            }
        }
    }
}

#[test]
fn combo_display_pins_are_the_specs_words() {
    let Some(owned) = common::owned_main("combo_display_pins_are_the_specs_words") else { return };
    let words = |at: usize| {
        let w = owned.window(at);
        [0, 4, 8, 12].map(|o| u32::from_le_bytes([w[o], w[o + 1], w[o + 2], w[o + 3]]))
    };
    assert_eq!(words(0x13e5498), [0x396d_b114, 0x6b14_013f, 0x5400_02c0, 0x3400_0234]);
    assert_eq!(words(0x13e54d4), [0x396d_b108, 0x3908_c268, 0x3200_03e8, 0x3908_be68]);
}

#[test]
fn the_recording_and_notice_rows_are_unchanged() {
    assert_eq!(pkg4::sites_of(sites::Feature::Recording).count(), 6);
    assert_eq!(pkg4::sites_of(sites::Feature::Notices).count(), 5);
}
