//! The committed layout recipes (`assets/info_training.tra1`, `assets/info_waiting.tra1`) must be built from the pane
//! table the runtime resolves (`src/model/ui/panes.rs`). 2026-11-04: the badge port added 354 panes, the recipes were
//! not rebuilt, and on the candidate the menu never opened (`menu_panes=665 missing=354`). `tools/layout-builder` writes
//! the digest of the pane table it built from (`tools/layout-builder/src/pane_table.rs`) to `panes-recipe.sha256`,
//! committed beside the recipes; this test recomputes it.

// rc.9 test cut: the by-path `src` files' own unit tests run once, in the lib's test binary (`src/lib.rs`), not again here.
use crate::model::panes;
#[path = "../tools/layout-builder/src/pane_table.rs"]
mod pane_table;

const REBUILD: &str = "the pane table (src/model/ui/panes.rs) differs from the one assets/*.tra1 were built from: rebuild \
both recipes as docs/BUILD.md \"Layout archive recipe\" says (cargo build --release --manifest-path \
tools/layout-builder/Cargo.toml; layout-builder build <stock info_training.arc> <out>; layout-builder build-waiting \
<stock info_waiting.arc> <out>) and copy info_training.tra1, info_waiting.tra1 and panes-recipe.sha256 into assets/";

fn committed() -> String {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/panes-recipe.sha256");
    std::fs::read_to_string(path).expect("assets/panes-recipe.sha256").trim().to_owned()
}

#[test]
fn the_committed_recipes_were_built_from_this_pane_table() {
    assert_eq!(pane_table::digest(&panes::specs()), committed(), "{REBUILD}");
}

/// The Buffs overlay adds 65 menu panes. A count change needs a boot that reaches Training.
#[test]
fn the_pane_table_keeps_the_count_the_game_loaded() {
    assert_eq!(panes::specs().len(), 1731, "pane count changed: boot the build to Training");
}

#[test]
fn buff_overlay_has_its_own_hidden_panes_above_marks_and_below_connections() {
    let specs = panes::specs();
    let family: Vec<_> = specs.iter().enumerate()
        .filter(|(_, spec)| spec.name.as_str().starts_with("tr_bf_"))
        .collect();
    assert_eq!(family.len(), 65);
    let first = family[0].0;
    assert!(first > panes::IDX_TILE_SOLO + 1);
    assert!(first + family.len() <= panes::IDX_CONN_DIV);
    assert!(first + family.len() <= panes::MENU_COUNT);

    for (offset, (index, spec)) in family.into_iter().enumerate() {
        let name = match offset {
            0 => String::from("tr_bf_panel"),
            1..=46 => format!("tr_bf_pic_{:02}", offset - 1),
            _ => format!("tr_bf_txt_{:02}", offset - 47),
        };
        assert_eq!(index, first + offset, "{name} is outside the overlay's contiguous z-order");
        assert_eq!(spec.name.as_str(), name);
        assert_eq!(spec.parent, panes::ROOT, "{name} must be a menu pane");
        assert!(!spec.visible, "{name} must start hidden in all builds");
        if offset < 47 {
            assert!(matches!(spec.kind, panes::Kind::Rect { .. }), "{name} must be a picture-capable rectangle");
        } else {
            assert!(matches!(spec.kind, panes::Kind::Text { .. }), "{name} must be a text pane");
        }
    }
}

#[test]
fn both_layout_recipes_include_the_buff_card_pane_families() {
    use crate::model::archive_recipe;
    for (layout, recipe, output_fingerprint) in [
        ("info_training", &include_bytes!("../assets/info_training.tra1")[..], 16_103_199_023_542_482_031),
        ("info_waiting", &include_bytes!("../assets/info_waiting.tra1")[..], 13_145_256_777_478_663_221),
    ] {
        // The game checks this fingerprint after applying the recipe. Pin the outputs so names split
        // across copy and literal ops are covered too, without storing either game's stock archive.
        assert_eq!(archive_recipe::header(recipe).unwrap().output_fingerprint, output_fingerprint, "{layout}");
        let mut operations = &recipe[28..];
        let mut literals = Vec::new();
        while let Some((&tag, rest)) = operations.split_first() {
            let len = u32::from_le_bytes(rest[..4].try_into().unwrap()) as usize;
            let args = &rest[4..];
            operations = match tag {
                0 => &args[4..],
                2 => {
                    literals.push(&args[..len]);
                    &args[len..]
                }
                _ => panic!("{layout}: invalid archive recipe op {tag}"),
            };
        }
        // Choose a wholly literal member of each pool. The table digest above covers every member,
        // including the first chip and the first several tiles whose names span two operations.
        for pane in [
            panes::IDX_CHIP + 3, panes::IDX_TILE + 3, panes::IDX_TILE_LABEL + 3,
            panes::IDX_CONN_HEAD, panes::IDX_CONN, panes::IDX_CONN_BOX, panes::IDX_CONN_BOX + 3,
            panes::IDX_ROLE_BG, panes::IDX_ROLE_HI, panes::IDX_ROLE, panes::IDX_ROLE + 1,
            panes::IDX_ROLE_CAP, panes::IDX_ROLE_KEY, panes::IDX_HELP, panes::IDX_HELP + 1,
        ] {
            let name = panes::name_of(pane);
            assert!(literals.iter().any(|bytes| bytes.windows(name.as_bytes().len()).any(|w| w == name.as_bytes())),
                "{layout}: missing pane family witness {}", name.as_str());
        }
        for name in ["tr_bf_panel", "tr_bf_pic_17", "tr_bf_pic_45", "tr_bf_txt_07", "tr_bf_txt_17"] {
            assert!(literals.iter().any(|bytes| bytes.windows(name.len()).any(|w| w == name.as_bytes())),
                "{layout}: missing overlay family witness {name}");
        }
    }
}

#[test]
fn the_orb_pools_keep_the_pill_cap() {
    assert_eq!((panes::ORBS, panes::CAPS, panes::BANDS), (512, 340, 172));
    assert_eq!(panes::CAPS / 2, 170);
}

/// The guard sees a change to any spec field, a renamed pane and an added pane, as the badge port's were.
#[test]
fn a_changed_pane_table_fails_the_guard() {
    let specs = panes::specs();
    let mut moved = specs.clone();
    moved[panes::IDX_TILE_BADGE].w += 1.0;
    let mut renamed = specs.clone();
    renamed[panes::IDX_TILE_SOLO].name = panes::Name::new("tr_rp_99");
    let shorter = &specs[..specs.len() - 1];
    for changed in [pane_table::digest(&moved), pane_table::digest(&renamed), pane_table::digest(shorter)] {
        assert_ne!(changed, committed());
    }
}
