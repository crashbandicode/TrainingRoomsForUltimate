//! P0 (Surface run `tr-p23-surface-combo3`, `LANE-SURFACE-REPORT.md` "P0"): the cycle-badge port's roster marks
//! were indexed past the menu's resolved pane array (`view.rs`: `index out of bounds: the len is 311 but the index
//! is 763`, every menu open). The production renderer (`src/runtime/ui/view.rs`) runs here over a `Panes` of the
//! real length (`MENU_COUNT`, as `tick::resolve` builds it) with every pane absent, so an index past the array
//! panics in the test instead of on the console. Native structs use the same host shim as `ui_native_pause.rs`.
extern crate self as skyline;
// rc.9 test cut: the by-path `src` files' own unit tests run once, in the lib's test binary (`src/lib.rs`), not again here.
macro_rules! lib_unit_tests {
    ($($body:tt)*) => {};
}
#[path = "support/scratch.rs"]
mod test_scratch;

#[path = "../src/model.rs"]
#[allow(dead_code)]
pub mod model;
pub mod nn { pub mod ui2d {
    #[repr(C)] pub struct PaneNode { pub prev: *mut PaneNode, pub next: *mut PaneNode }
    #[repr(C)] pub struct Pane {
        pub link: PaneNode, pub children_list: PaneNode, pub name: [u8; 25],
        pub alpha: u8, pub flags: u8, pub pos_x: f32, pub pos_y: f32,
        pub size_x: f32, pub size_y: f32, pub rot_z: f32,
        pub scale_x: f32, pub scale_y: f32,
        pub vtable: u64, pub base_position: u8, pub global_alpha: u8, pub global_matrix: [[f32;3];4],
    }
    #[repr(C)] pub struct Parts { pub pane: Pane, pub layout: *mut Layout }
    #[repr(C)] pub struct Layout { pub root_pane: *mut Pane, pub layout_name: *const std::ffi::c_char }
    impl Pane { pub fn set_visible(&mut self, on: bool) { self.flags = u8::from(on); } }
    pub enum PaneFlag { Visible = 0, IsGlobalMatrixDirty = 1 }
    #[repr(C)] pub struct Picture {
        pub pane: Pane, pub vertex_colors: [[u8; 4]; 4], pub uv: [[f32; 2]; 4],
    }
    #[repr(C)] pub struct TextBox {
        pub pane: Pane, pub text_buf_len: u16, pub text_len: u16, pub text_buf: *mut u16,
        pub bits: u32, pub text_position: u32,
    }
    impl TextBox { pub fn set_color(&mut self, _: u8, _: u8, _: u8, _: u8) {} }
} }
#[path = "../src/runtime/ui/pane.rs"]
#[allow(dead_code)]
mod pane;
#[path = "../src/runtime/ui/registry.rs"] mod registry;
#[path = "../src/runtime/ui/fighter_tag.rs"] mod fighter_tag;
#[path = "support/quiz_tag_tree.rs"] mod quiz_tag_tree;
#[path = "../src/runtime/ui/view.rs"]
mod view;
#[path = "../src/runtime/ui/thumbs.rs"]
mod thumbs;
mod ui_thumb_lifecycle;

mod engine {
    pub mod stages {
        pub mod catalog {
            pub const STAGES: &[(u32, &str)] = &[];
            pub fn grid_stage_index(_: usize) -> Option<usize> { None }
        }
        pub mod lobby_stages {
            pub const STAGES: &[u32] = &[];
        }
    }
}

mod runtime { pub mod clock { pub fn uptime_ms() -> u64 { 42 } }
pub mod game { pub fn text_base() -> usize { 0x7100_0000 } }
pub mod scene { pub(crate) fn layout_write_admitted() -> bool { true }
    pub fn current() -> Option<crate::model::scene::Scene> { Some(crate::model::scene::Scene::Lobby) }
    pub use current as receipt;
}
pub mod lobby { pub mod training { pub mod lobby { pub fn try_requested() -> Result<bool, ()> { Ok(true) } } } }
pub mod ui {
    pub(crate) use crate::{pane, thumbs, view};
    pub(crate) use crate::ui_thumb_lifecycle::{effect_texture, texture};
    pub mod chips {
        pub const NEUTRAL: usize = 8;
        pub fn layer(_: usize) -> Option<crate::model::effect_chips::LayerWord> { None }
    }
}
pub mod features {
    pub mod hitbox {
        pub(crate) fn target_projector() -> Option<impl Fn([f32; 3]) -> Option<[f32; 2]>> {
            Some(|[x,y,z]: [f32; 3]| Some([x + z, y]))
        }
    }
}
pub mod alloc {
    pub enum HookId { MenuThumbs }
    pub struct HookScope;
    impl HookScope { pub fn enter_hook(_: HookId) -> Self { Self } }
    pub fn hook_allocations() -> usize { 0 }
}
pub mod diag_log {
    pub fn diagnostic(_: core::fmt::Arguments<'_>) {}
    #[cfg(feature = "diag")] pub fn enqueue_diagnostic(_: core::fmt::Arguments<'_>) {}
}
pub mod roster {
    pub mod character_roster {
        pub fn menu_stock_icon_hash(kind: u32, costume: u32) -> Option<u64> { Some(u64::from(kind | (costume << 16))) }
    }
}
}

use model::frame::{Frame, View};
use model::panes as p;
use runtime::ui::view::Panes;

fn absent() -> Panes {
    Panes { container: core::ptr::null_mut(), all: [core::ptr::null_mut(); p::MENU_COUNT] }
}

#[test]
fn progress_filter_and_back_clear_the_shared_chart_panes() {
    use core::fmt::Write;
    use model::{egg_progress::plot::BARS, frame::{Frame, View}};
    let mut p = absent();
    let mut bar: nn::ui2d::Picture = unsafe { core::mem::zeroed() };
    let mut cell: nn::ui2d::Picture = unsafe { core::mem::zeroed() };
    let mut label: nn::ui2d::TextBox = unsafe { core::mem::zeroed() };
    let mut text = [0u16; 28]; label.text_buf = text.as_mut_ptr(); label.text_buf_len = text.len() as u16;
    p.all[p::IDX_TILE_STRIPE] = &mut bar.pane; p.all[p::IDX_TILE_STRIPE+BARS+4] = &mut cell.pane;
    p.all[p::IDX_TILE_LABEL+4] = &mut label.pane;
    let mut f = Frame::default(); f.view = View::EggProgress;
    f.tile_n.fill(0); f.tile_n[1] = (120f32.to_bits() >> 16) as u16; f.tiles[4].write_str("12.0f").unwrap();
    unsafe { p.draw(&f); }
    assert_eq!((bar.pane.size_y, bar.pane.flags & 1, cell.pane.flags & 1, label.pane.flags & 1), (120., 1, 1, 1));
    f.tiles[4].clear(); unsafe { p.draw(&f); }
    assert_eq!((bar.pane.flags & 1, cell.pane.flags & 1, label.pane.flags & 1), (1, 0, 0));
    f.reset(); unsafe { p.draw(&f); } assert_eq!(bar.pane.flags & 1, 0);
}

#[test]
fn late_hud_only_resolves_a_saved_holder_still_in_the_registry() {
    let mut layout = nn::ui2d::Layout { root_pane: core::ptr::null_mut(), layout_name: c"info_training".as_ptr() };
    let layout = &raw mut layout;
    let mut holder = [0usize; 0x460 / 8];
    holder[0x458 / 8] = layout as usize;
    let saved = holder.as_ptr().cast::<u8>();
    // The unregistered fixture is still allocated and still contains the old layout.
    // Reading its layout would appear to succeed; membership must decide first.
    unsafe {
        assert_eq!(registry::saved_layout(&[saved], saved as usize), Some(layout));
        assert_eq!(registry::saved_layout(&[], saved as usize), None, "retired holder");
    }
}

/// At equal cameras the walk and late editor paint exactly the same path, target number backing and impact.
/// Across the right edge the dot disappears, the label and impact clamp, and the fixed panel never moves.
#[test]
fn late_hud_setup_picture_parity() {
    use nn::ui2d::Picture;
    let mut panes = absent();
    let mut marks: [Picture; 4] = core::array::from_fn(|_| unsafe { core::mem::zeroed() });
    for (i, mark) in [view::PATH_DOT_FIRST, p::IDX_TILE, view::IMPACT_FIRST, p::IDX_BUFF_OVERLAY_PANEL].into_iter().zip(&mut marks) {
        panes.all[i] = &mut mark.pane;
    }
    let mut hud = view::TargetHud::EMPTY;
    hud.looks[0] = Some(([30.0, 75.0], p::EGG_WHOLE));
    hud.whole_slots = 1;
    hud.moving = 1;
    hud.flashing = 1;
    hud.impacts[0] = [20.0, 40.0];
    let path = view::PathHud { count: 1, dots: [([32.0, 74.0], true); model::btt::PATH_DOTS],
        selected: Some(0), vertices_left: Some(5), panel: None };
    let mut course = view::CoursePanes::EMPTY;
    let state = |m: &Picture| (m.pane.pos_x, m.pane.pos_y, m.pane.size_x, m.pane.size_y, m.pane.flags & 1, m.vertex_colors);
    unsafe { panes.draw_precision(&mut course, &hud, Some(&path), None, false); }
    let walk = marks.each_ref().map(state);
    assert_eq!((walk[0].0, walk[0].1, walk[0].2, walk[0].4), (32.0, 74.0, 8.0, 1));
    assert_eq!((walk[1].0, walk[1].1), (30.0, 123.0));
    assert_eq!((walk[2].0, walk[2].1), (1.0, 40.0));
    for dx in [0.0, 1000.0, 0.0] {
        unsafe { panes.course_geometry(&mut course, &hud, Some(&path), &|[x,y,_]| Some([x + dx, y])); }
        let late = marks.each_ref().map(state);
        if dx == 0.0 { assert_eq!(late, walk); } else {
            assert_eq!(late[0].4, 0);
            assert_eq!(late[1].0, 952.0 - walk[1].2 / 2.0);
            assert_eq!(late[2].0, 917.0);
            assert_eq!(late[3], walk[3]);
        }
    }
}

#[test]
fn late_hud_moves_the_existing_quiz_panes_without_restyling_them() {
    let mut backing: nn::ui2d::Picture = unsafe { core::mem::zeroed() };
    let mut label: nn::ui2d::TextBox = unsafe { core::mem::zeroed() };
    let caption: Vec<_> = "bair 1 · #4".encode_utf16().collect();
    let mut units = caption.clone();
    label.text_buf = units.as_mut_ptr();
    label.text_len = units.len() as u16;
    label.text_buf_len = label.text_len;
    let mut panes = absent();
    panes.all[p::IDX_TILE + 1] = &mut backing.pane;
    panes.all[p::IDX_CONN] = &mut label.pane;
    unsafe { panes.move_cue([12.0, 28.0, 120.0]); }
    for pane in [&backing.pane, &label.pane] {
        assert_eq!([pane.pos_x, pane.pos_y], [12.0, 28.0]);
        assert_eq!(pane.size_x, 0.0, "the late move changed the walk's styling");
    }
    assert_eq!(label.text_buf, units.as_mut_ptr());
    assert_eq!(usize::from(label.text_len), caption.len());
    assert_eq!(units, caption);
}

/// Every index range the renderer writes, by its constants, lies inside the resolved array; the roster grid's
/// per-role marks (badges, All-stripes, Solo Popo) included. The notification panel and the input log are the
/// input package's panes (found by name when it draws), after the menu's block.
#[test]
fn every_index_the_renderer_can_write_is_inside_the_resolved_array() {
    let ranges = [
        ("tiles", p::IDX_TILE, p::TILES),
        ("tile labels", p::IDX_TILE_LABEL, p::TILES),
        ("item icons", p::IDX_ITEM_ICON, p::ITEM_ICONS),
        ("chips", p::IDX_CHIP, p::CHIPS),
        ("chip layers (glow, body, streaks, core)", p::IDX_CHIP_NEEDLE, p::CHIP_LAYERS * p::CHIPS),
        ("chip labels", p::IDX_CHIP_LABEL, p::CHIPS),
        ("chip badges", p::IDX_CHIP_BADGE, p::CHIPS),
        ("roster badges (Player, CPU)", p::IDX_TILE_BADGE, 2 * p::TILES),
        ("roster All-stripes (Player, CPU)", p::IDX_TILE_STRIPE, 2 * p::TILES),
        ("Solo Popo markers (Player, CPU)", p::IDX_TILE_SOLO, 2),
        ("recording floppies", p::IDX_FLOPPY, p::FLOPPIES),
        ("recording loops", p::IDX_LOOP, p::LOOPS),
    ];
    let panes = absent();
    assert!(panes.container.is_null());
    let all = panes.all;
    for (what, first, n) in ranges {
        assert!(first + n <= all.len(), "{what}: {first}..{} past the resolved array of {}", first + n, all.len());
    }
    for single in [p::IDX_TILE_HI, p::IDX_CHIP_HI, p::IDX_TAB_HI, p::IDX_MENU] {
        assert!(single < all.len());
    }
    const { assert!(p::IDX_NOTICE >= p::MENU_COUNT && p::IDX_IV >= p::MENU_COUNT, "the input package's panes stay outside") };
}

/// rc.13 E1 x1: each chip has four layer panes (glow, body, streaks, core, back to front), one block of `CHIPS` per
/// layer, between the chip tiles and the labels; every one is a hidden rect at the chip block's place, as the one
/// pointer was.
#[test]
fn the_four_chip_layers_lie_between_the_tiles_and_the_labels() {
    assert_eq!(p::CHIP_LAYERS, 4);
    assert_eq!(p::IDX_CHIP_NEEDLE, p::IDX_CHIP + p::CHIPS);
    assert_eq!(p::IDX_CHIP_LABEL, p::IDX_CHIP_NEEDLE + p::CHIP_LAYERS * p::CHIPS);
    let first = p::spec(p::IDX_CHIP_NEEDLE);
    for index in p::IDX_CHIP_NEEDLE..p::IDX_CHIP_LABEL {
        let spec = p::spec(index);
        assert!(matches!(spec.kind, p::Kind::Rect { .. }) && !spec.visible, "{index}: {spec:?}");
        assert_eq!((spec.x, spec.y, spec.w, spec.h, spec.parent), (first.x, first.y, first.w, first.h, first.parent));
        assert!((0..p::COUNT).all(|other| other == index || p::name_of(other) != spec.name), "{index}: name taken twice");
    }
}

/// The renderer itself, over a `Panes` of the real length: the hide-all path (no roster grid), the roster grid
/// with both roles' badges, stripes and Solo Popo markers on every tile, and the other views.
#[test]
fn the_renderer_runs_every_view_over_the_real_pane_array() {
    let panes = absent();
    let mut frame = Frame::new();
    unsafe { panes.draw(&frame) }; // hide-all: every roster mark hidden
    frame.view = View::Tiles;
    frame.tile_roster_grid = true;
    frame.tile_count = p::TILES as u8;
    for role in 0..2 {
        frame.tile_stripes[role] = [true; p::TILES];
        frame.tile_solo[role] = true;
        for badge in frame.tile_badges[role].iter_mut() {
            let _ = core::fmt::Write::write_str(badge, "12");
        }
    }
    frame.tile_n[3] = 0x4b; // the Ice Climbers cell carries the Solo Popo markers
    unsafe { panes.draw(&frame) };
    frame.tile_cpu = true;
    unsafe { panes.draw(&frame) };
    for view in [View::List, View::Delay, View::Overrides, View::Clip] {
        let mut other = Frame::new();
        other.view = view;
        unsafe { panes.draw(&other) };
    }
    frame.tile_roster_grid = false;
    frame.tile_stage_grid = true;
    unsafe { panes.draw(&frame) };
}

#[test]
fn solo_marks_follow_the_role_flags_on_both_ice_climbers_portraits() {
    let mut panes = absent();
    let mut marks: [nn::ui2d::TextBox; 2] = unsafe { core::mem::zeroed() };
    for (role, mark) in marks.iter_mut().enumerate() {
        panes.all[p::IDX_TILE_SOLO + role] = &mut mark.pane;
    }
    let mut frame = Frame::new();
    frame.view = View::Tiles;
    frame.tile_roster_grid = true;
    frame.tile_count = 1;
    for portrait in [0x004b, 0x044b] {
        frame.tile_n[0] = portrait;
        for enabled in [[true, false], [false, true], [true, true], [false, false]] {
            frame.tile_solo = enabled;
            unsafe { panes.draw(&frame) };
            assert_eq!(marks.each_ref().map(|m| m.pane.flags != 0), enabled, "portrait {portrait:#06x}");
        }
    }
}

#[test]
fn scenario_marks_draw_on_spare_stripes_and_hide_when_empty() {
    let mut panes = absent();
    let mut tick: Box<nn::ui2d::Picture> = Box::new(unsafe { core::mem::zeroed() });
    let mut band: Box<nn::ui2d::Picture> = Box::new(unsafe { core::mem::zeroed() });
    let move_slots = Frame::new().clip.marks.len();
    let first = p::IDX_TILE_STRIPE + 2 * move_slots;
    panes.all[first] = &mut tick.pane;
    panes.all[first + 1] = &mut band.pane;
    let mut marks = [(0, 0, 0); 16];
    marks[0] = (10, 90, 1);
    unsafe { panes.draw_scenario_marks(&marks, 1, move_slots) };
    assert_eq!((tick.pane.pos_x, tick.pane.size_x, tick.pane.size_y), (-790.0, 4.0, 16.0));
    assert_eq!((band.pane.pos_x, band.pane.size_x, band.pane.size_y), (-750.0, 80.0, 6.0));
    assert_eq!(tick.vertex_colors, [p::linear(p::SCENARIO_COLOURS[1]); 4]);
    assert_eq!(band.vertex_colors, [p::linear(p::SCENARIO_COLOURS[1]); 4]);
    unsafe { panes.draw_scenario_marks(&marks, 0, move_slots) };
    assert_eq!(tick.pane.flags, 0);
    assert_eq!(band.pane.flags, 0);
}

/// rc.13: every give-item tile has its picture (Wario's bike, tile 38, included): one icon pane per tile, and the
/// layout builder's `assets/item-icons/icon-NN.png` for each.
#[test]
fn every_item_tile_has_an_icon() {
    assert_eq!(p::ITEM_ICONS, model::menu::grid::ITEM_TILES);
    for i in 0..p::ITEM_ICONS {
        let png = format!("{}/assets/item-icons/icon-{i:02}.png", env!("CARGO_MANIFEST_DIR"));
        assert!(std::path::Path::new(&png).is_file(), "{png}");
    }
}

/// The zone editor's crop window (design 3) over shim panes of the real length: entering hides every menu pane, the
/// draw shows only its rectangles, and leaving puts every pane back to the table's starting visibility, also when the
/// layout was resolved again with the editor up and the window entered twice (review 2026-11-22 17:53:48Z).
#[test]
fn the_crop_window_leaves_every_menu_pane_as_the_table_starts_it() {
    use model::egg_zone::{CropRect, CROP_RECTS};
    use nn::ui2d::Picture;

    let mut pictures: Vec<Picture> = (0..p::MENU_COUNT).map(|_| unsafe { core::mem::zeroed() }).collect();
    let mut all = [core::ptr::null_mut(); p::MENU_COUNT];
    for (i, picture) in pictures.iter_mut().enumerate() {
        picture.pane.flags = u8::from(p::spec(i).visible);
        all[i] = &mut picture.pane;
    }
    let panes = Panes { container: all[0], all };
    let mut rects = [None; CROP_RECTS];
    rects[0] = Some(CropRect { x: 10.0, y: 20.0, w: 30.0, h: 40.0, color: [1, 2, 3, 4] });
    rects[CROP_RECTS - 1] = Some(CropRect { x: -50.0, y: 60.0, w: 70.0, h: 80.0, color: [5, 6, 7, 8] });

    unsafe { panes.crop_enter(); }
    for (i, picture) in pictures.iter().enumerate().skip(1) {
        assert_eq!(picture.pane.flags & 1, 0, "{} should be hidden on enter", p::name_of(i).as_str());
    }
    unsafe { panes.crop_draw(&rects) };
    for (i, picture) in pictures.iter().enumerate().skip(1) {
        let visible = i == p::IDX_TILE_STRIPE || i == p::IDX_TILE_STRIPE + CROP_RECTS - 1;
        assert_eq!(picture.pane.flags & 1 != 0, visible, "{} visibility during crop", p::name_of(i).as_str());
    }
    for offset in [0, CROP_RECTS - 1] {
        let rect = rects[offset].unwrap();
        let pane = &pictures[p::IDX_TILE_STRIPE + offset].pane;
        assert_eq!((pane.pos_x, pane.pos_y, pane.size_x, pane.size_y), (rect.x, rect.y, rect.w, rect.h));
    }
    unsafe { panes.crop_enter(); panes.crop_leave(); }
    for (i, picture) in pictures.iter().enumerate().skip(1) {
        assert_eq!(picture.pane.flags & 1 != 0, p::spec(i).visible, "{} visibility after leave", p::name_of(i).as_str());
    }
}

#[test]
fn offscreen_arrow_borrows_four_flat_stripes_and_restores_them() {
    use nn::ui2d::Picture;
    let mut pictures: [Picture; 4] = unsafe { core::mem::zeroed() };
    let mut all = [core::ptr::null_mut(); p::MENU_COUNT];
    for (i, picture) in pictures.iter_mut().enumerate() {
        all[p::IDX_TILE_STRIPE + 44 + i] = &mut picture.pane;
    }
    let panes = Panes { container: all[0], all };
    unsafe { panes.draw_border(Some([0.0, 800.0])); }
    for (i, picture) in pictures.iter().enumerate() {
        let color = if i < 2 { [8, 8, 8, 255] } else { p::linear([255, 221, 105, 255]) };
        assert_eq!(picture.vertex_colors, [color; 4]);
        assert_eq!(picture.pane.flags & 1, 1);
        assert_ne!(picture.pane.rot_z, 0.0);
    }
    unsafe { panes.draw_border(None); panes.crop_leave(); }
    for picture in pictures {
        assert_eq!(picture.pane.rot_z, 0.0);
        assert_eq!(picture.pane.flags & 1, 0);
    }
}

#[test]
fn crop_stripes_are_matching_hidden_rectangles_under_the_same_parent() {
    use model::egg_zone::CROP_RECTS;
    assert_eq!(CROP_RECTS, 29);
    let first = p::spec(p::IDX_TILE_STRIPE);
    for i in 0..CROP_RECTS {
        let spec = p::spec(p::IDX_TILE_STRIPE + i);
        assert!(matches!(spec.kind, p::Kind::Rect { .. }) && !spec.visible);
        assert_eq!(spec.parent, first.parent);
    }
}

/// The crop window's state through a layout resolved again (review 2026-11-22 19:00:21Z): a registration with the
/// editor up, the editor ended, and the regular calculate resolving the same panes; the editor still up through the
/// second resolve; and a new layout's panes while the window is up.
#[test]
fn the_crop_window_is_put_back_when_the_layout_is_resolved_again() {
    use model::egg_zone::{CropRect, CROP_RECTS};
    use nn::ui2d::Picture;
    use view::Crop;

    fn fixture() -> (Vec<Picture>, Panes) {
        let mut pictures: Vec<Picture> = (0..p::MENU_COUNT).map(|_| unsafe { core::mem::zeroed() }).collect();
        let mut all = [core::ptr::null_mut(); p::MENU_COUNT];
        for (i, picture) in pictures.iter_mut().enumerate() {
            picture.pane.flags = u8::from(p::spec(i).visible);
            all[i] = &mut picture.pane;
        }
        (pictures, Panes { container: all[0], all })
    }
    fn check(pictures: &[Picture], table: bool, stage: &str) {
        for (i, picture) in pictures.iter().enumerate().skip(1) {
            assert_eq!(picture.pane.flags & 1 != 0, table && p::spec(i).visible,
                "{} visibility {stage}", p::name_of(i).as_str());
        }
    }
    let (pictures, a) = fixture();
    let b = Panes { container: a.container, all: a.all };
    let mut rects = [None; CROP_RECTS];
    rects[0] = Some(CropRect { x: 10.0, y: 20.0, w: 30.0, h: 40.0, color: [1, 2, 3, 4] });
    rects[5] = Some(CropRect { x: -50.0, y: 60.0, w: 70.0, h: 80.0, color: [5, 6, 7, 8] });
    let mut crop = Crop::new();
    unsafe { crop.resolved(Some(&a)); crop.pass(&a, true, Some(&rects)); }
    for (i, picture) in pictures.iter().enumerate().skip(1) {
        let visible = i == p::IDX_TILE_STRIPE || i == p::IDX_TILE_STRIPE + 5;
        assert_eq!(picture.pane.flags & 1 != 0, visible, "{} visibility during crop", p::name_of(i).as_str());
    }
    unsafe { crop.resolved(Some(&b)); crop.pass(&b, false, None); }
    check(&pictures, true, "after the editor ended and the layout was resolved again");

    let mut crop = Crop::new();
    unsafe {
        crop.resolved(Some(&a));
        crop.pass(&a, true, Some(&rects));
        crop.resolved(Some(&b));
        crop.pass(&b, true, None);
    }
    check(&pictures, false, "after resolving again while editing");
    unsafe { crop.pass(&b, false, None) };
    check(&pictures, true, "after leaving");

    unsafe { crop.pass(&a, true, Some(&rects)) };
    let (other_pictures, c) = fixture();
    unsafe { crop.resolved(Some(&c)) };
    check(&other_pictures, true, "on a newly resolved layout");
    unsafe { crop.pass(&c, true, None) };
    check(&other_pictures, false, "after entering on the new layout");
}

/// SOLO-S-PLACEMENT (operator 2026-11-05): on every layout the roster grid uses, the Player and CPU "S" marks never
/// intersect the tile's name label. With the portrait drawn they sit on its lower corners (covering it partly), clear
/// of the order badges above; without it the centred name stays clear too.
#[test]
fn the_solo_marks_never_cover_the_tile_name() {
    use model::menu::grid::{ConsoleMode, GridKind, GridLayout, RosterUse};
    for mode in [ConsoleMode::Docked, ConsoleMode::Handheld] {
        for use_ in [RosterUse::Cycles, RosterUse::Hats, RosterUse::PlayerPick, RosterUse::CpuPick] {
            let layout = GridLayout::new(GridKind::Roster(use_), mode);
            let cell_w = (p::ROW_RIGHT - p::ROW_LEFT) / f32::from(layout.cols);
            let cell_h = p::TILE_AREA_H / f32::from(layout.rows);
            for pictured in [true, false] {
                let (icon, label, marks) = p::roster_tile(cell_w, cell_h, pictured);
                for mark in marks {
                    assert!(!mark.overlaps(label), "{mode:?} {use_:?} pictured={pictured}: {mark:?} covers the name {label:?}");
                    if pictured {
                        assert!(mark.overlaps(icon), "the mark sits on the portrait's corner: {mark:?} {icon:?}");
                        let badge = p::Area { x: mark.x, y: 35.0, w: 52.0, h: p::MARK_H };
                        assert!(!mark.overlaps(badge), "clear of the order badge above");
                    }
                }
                assert!(!marks[0].overlaps(marks[1]), "the Player and CPU marks stay apart");
            }
        }
    }
}

// The pane traversal uses the same host types as the production renderer probe above.
#[path = "../src/test_table.rs"]
mod test_table;
mod ui_pane_boundary;

// The byte meter needs the System allocator for unrelated test allocations.
mod hook_heap_meter;

/// The actual draw must put the plate on roster cell boundaries without touching the underlying tile.
#[test]
fn buff_overlay_snaps_to_the_roster_and_releases_its_own_panes_on_back() {
    use model::menu::{input::Button, table::ROWS, Entry, Env, Menu};
    use model::state::buff::BuffKind;
    let row = ROWS.iter().position(|r| r.title == "Buffs").unwrap();
    for waiting_room in [false, true] {
        let mut menu = Menu::new(model::settings::Settings::factory(), Env { waiting_room, ..Env::default() });
        for _ in 0..6 {
            if menu.page() == ROWS[row].page() { break; }
            menu.press(Button::R);
        }
        for _ in 0..menu.entry_count(menu.page()) {
            if menu.focus() == Some(Entry::Row(row)) { break; }
            menu.press(Button::Down);
        }
        assert_eq!(menu.focus(), Some(Entry::Row(row)));
        menu.press(Button::A);
        let mut panes = absent();
        let mut plate: Box<nn::ui2d::Picture> = Box::new(unsafe { core::mem::zeroed() });
        let mut tile: Box<nn::ui2d::Picture> = Box::new(unsafe { core::mem::zeroed() });
        panes.all[p::IDX_BUFF_OVERLAY_PANEL] = &mut plate.pane;
        panes.all[p::IDX_TILE] = &mut tile.pane;
        let draw = |menu: &Menu| {
            let mut frame = Frame::new();
            model::screens::frame_of(menu, &mut frame, |_| "");
            unsafe { panes.draw(&frame) };
            frame
        };
        let grid = draw(&menu);
        let original = (tile.pane.pos_x, tile.pane.pos_y, tile.pane.size_x, tile.pane.size_y, tile.vertex_colors);
        let (cw, ch) = grid.tile_cell();
        for kind in [BuffKind::Cloud, BuffKind::Olimar, BuffKind::Steve] {
            menu.buffs_open(kind);
            draw(&menu);
            assert_ne!(plate.pane.flags & 1, 0, "{kind:?}: absent overlay");
            assert_ne!(tile.pane.flags & 1, 0);
            assert_eq!(original, (tile.pane.pos_x, tile.pane.pos_y, tile.pane.size_x, tile.pane.size_y, tile.vertex_colors));
            assert_eq!(plate.vertex_colors, [p::linear([21, 25, 33, 255]); 4]);
            let b = &plate.pane;
            for x in [b.pos_x - b.size_x / 2.0, b.pos_x + b.size_x / 2.0] {
                assert!((0..=grid.tile_cols).any(|col| x.round() == (p::ROW_LEFT + f32::from(col) * cw).round()));
            }
            for y in [b.pos_y - b.size_y / 2.0, b.pos_y + b.size_y / 2.0] {
                assert!((0..=grid.tile_rows).any(|row| y.round() == (320.0 - f32::from(row) * ch).round()));
            }
            menu.press(Button::B);
            draw(&menu);
            assert_eq!(plate.pane.flags & 1, 0, "plate left on the grid");
        }
    }
}

#[test]
fn olimar_maturity_selects_all_five_atlas_images_on_three_live_panes() {
    use model::state::buff::BuffKind;

    // In texels, from the approved 128x128 atlas with 40x40 images and one-texel gutters.
    const ORIGINS: [[f32; 2]; 5] = [[1.0, 1.0], [43.0, 1.0], [85.0, 1.0], [1.0, 43.0], [43.0, 43.0]];
    let quad = |index: usize| {
        let [x, y] = ORIGINS[index];
        [[x, y], [x + 40.0, y], [x, y + 40.0], [x + 40.0, y + 40.0]]
            .map(|pair| pair.map(|texel| texel / 128.0))
    };
    let mut panes = absent();
    let mut icons: [Box<nn::ui2d::Picture>; 3] = core::array::from_fn(|_| Box::new(unsafe { core::mem::zeroed() }));
    for (slot, art) in icons.iter_mut().enumerate() {
        panes.all[p::IDX_BUFF_OVERLAY_PICTURE + 43 + slot] = &raw mut art.pane;
    }
    let mut roster = Frame::new();
    roster.view = View::Tiles;
    roster.tile_roster_grid = true;
    roster.tile_cols = 13;
    roster.tile_rows = 7;
    let mut card = roster;
    let draw = |frame: &mut Frame, [a, b, c]: [u8; 3], [first, second, third]: [u8; 3]| {
        frame.set_buff_card(BuffKind::Olimar, &[a, b, c, first, second, third, 0, 0, 0], 0);
        unsafe { panes.draw(frame) };
    };
    let check = |expected: [Option<usize>; 3]| {
        for (slot, (art, image)) in icons.iter().zip(expected).enumerate() {
            assert_eq!(art.pane.flags & 1 != 0, image.is_some(), "maturity slot {slot}");
            if let Some(image) = image {
                assert_eq!(art.uv, quad(image), "maturity slot {slot} atlas image {image}");
                assert!(art.pane.size_x > 0.0 && art.pane.size_y > 0.0, "maturity slot {slot} has visible area");
                assert_eq!(art.vertex_colors, [[255; 4]; 4], "the atlas retains its own colours");
            }
        }
    };

    for colour in 1..=5 {
        let images = if colour < 4 { [0, 1, 3] } else { [0, 2, 4] };
        for offset in 0..3 {
            let stages = core::array::from_fn(|slot| (slot + offset) % 3);
            draw(&mut card, [colour; 3], stages.map(|i| i as u8 + 1));
            check(stages.map(|i| Some(images[i])));
        }
    }

    draw(&mut card, [0, 6, 5], [1, 2, 0]); // Natural colour, absent Pikmin, Natural maturity.
    check([None; 3]);
    draw(&mut card, [1, 5, 4], [2, 3, 2]);
    check([Some(1), Some(4), Some(2)]);
    unsafe { panes.draw(&roster) };
    check([None; 3]);
}

/// Boot ee475bb49 (stills 05, 15, 68): the names of covered tiles showed their descenders under the plate's lower edge,
/// and a covered cursor its rim. A tile under the plate draws nothing; every other tile and the grid after B are whole.
#[test]
fn tiles_under_the_open_buff_card_draw_no_name_and_no_cursor() {
    use model::menu::{input::Button, table::ROWS, Entry, Env, Menu};
    use model::state::buff::BuffKind;
    let row = ROWS.iter().position(|r| r.title == "Buffs").unwrap();
    let mut menu = Menu::new(model::settings::Settings::factory(), Env::default());
    for _ in 0..6 {
        if menu.page() == ROWS[row].page() { break; }
        menu.press(Button::R);
    }
    for _ in 0..menu.entry_count(menu.page()) {
        if menu.focus() == Some(Entry::Row(row)) { break; }
        menu.press(Button::Down);
    }
    menu.press(Button::A);
    let mut panes = absent();
    let mut plate: Box<nn::ui2d::Picture> = Box::new(unsafe { core::mem::zeroed() });
    let mut cursor: Box<nn::ui2d::Picture> = Box::new(unsafe { core::mem::zeroed() });
    let mut names: Vec<Box<nn::ui2d::TextBox>> = (0..p::TILES).map(|_| Box::new(unsafe { core::mem::zeroed() })).collect();
    panes.all[p::IDX_BUFF_OVERLAY_PANEL] = &mut plate.pane;
    panes.all[p::IDX_TILE_HI] = &mut cursor.pane;
    for (i, name) in names.iter_mut().enumerate() {
        panes.all[p::IDX_TILE_LABEL + i] = &mut name.pane;
    }
    let draw = |menu: &Menu| {
        let mut frame = Frame::new();
        model::screens::frame_of(menu, &mut frame, |_| "");
        unsafe { panes.draw(&frame) };
        frame
    };
    let shown = |pane: &nn::ui2d::Pane| pane.flags & 1 != 0;
    let (mut hidden_cursor, mut shown_cursor) = (false, false);
    for cell in [13, 14, 27, 28, 41, 42] {
        menu.picker_focus(cell);
        draw(&menu);
        let grid: Vec<bool> = names.iter().map(|name| shown(&name.pane)).collect();
        assert!(shown(&cursor.pane) && grid.iter().any(|on| *on), "the grid draws its cursor and names");
        for kind in [BuffKind::Cloud, BuffKind::Olimar, BuffKind::Steve] {
            menu.buffs_open(kind);
            let frame = draw(&menu);
            let b = &plate.pane;
            let under = |i: usize| {
                let (x, y) = frame.tile_centre(i);
                (x - b.pos_x).abs() < b.size_x / 2.0 && (y - b.pos_y).abs() < b.size_y / 2.0
            };
            let count = usize::from(frame.tile_count);
            assert!((0..count).any(under) && !(0..count).all(under), "{kind:?}: the plate covers part of the grid");
            for (i, name) in names.iter().enumerate().take(count) {
                assert_eq!(shown(&name.pane), grid[i] && !under(i), "{kind:?}: name of tile {i}");
            }
            let focus = usize::from(frame.tile_focus);
            assert_eq!(shown(&cursor.pane), !under(focus), "{kind:?}: cursor on tile {focus}");
            if under(focus) { hidden_cursor = true } else { shown_cursor = true }
            menu.press(Button::B);
            draw(&menu);
            let after: Vec<bool> = names.iter().map(|name| shown(&name.pane)).collect();
            assert!(after == grid && shown(&cursor.pane), "{kind:?}: the grid returns whole");
        }
    }
    assert!(hidden_cursor && shown_cursor, "the walk puts the cursor both under a plate and beside one");
}

#[test]
fn accuracy_panel_clears_the_visible_score_notice_in_both_practice_layouts() {
    use model::{btt_precision::Summary, notice_box};
    let mut panes = absent();
    let mut panel: nn::ui2d::Picture = unsafe { core::mem::zeroed() };
    panes.all[p::IDX_BUFF_OVERLAY_PANEL] = &mut panel.pane;
    for waiting in [false, true] {
        let drop = p::strip_layout::C.scene_drop(waiting);
        for text in ["Eggs 0", "Score\nSecond line"] {
            let mut heading = [0; notice_box::HEADER_UNITS];
            let mut body: Vec<_> = text.encode_utf16().collect();
            let len = body.len();
            let (notice, _, _) = notice_box::layout("Eggs-ercise", &mut heading, &mut body, len);
            let bottom = notice.plate[1] - notice.plate[3] / 2.0 - drop;
            let mut shown = view::CoursePanes::EMPTY;
            shown.notice_bottom = Some(bottom);
            unsafe { panes.draw_precision(&mut shown, &view::TargetHud::EMPTY, None, Some(Summary::default()), waiting) };
            let top = panel.pane.pos_y + panel.pane.size_y / 2.0;
            assert!(top + notice_box::GAP <= bottom, "waiting={waiting}: counter top {top}, notice bottom {bottom}");
        }
    }
}

#[test]
fn precision_hud_layers_numbers_and_counters_and_releases_every_pane() {
    use model::{btt::MAX, btt_precision::Summary};
    use nn::ui2d::{Picture, TextBox};
    let mut panes = absent();
    let mut plates: [Picture; MAX] = core::array::from_fn(|_| unsafe { core::mem::zeroed() });
    let mut labels: [TextBox; MAX] = core::array::from_fn(|_| unsafe { core::mem::zeroed() });
    let mut counter = Box::<Picture>::new(unsafe { core::mem::zeroed() });
    let mut counts: [TextBox; 3] = core::array::from_fn(|_| unsafe { core::mem::zeroed() });
    for i in 0..MAX {
        let (back, text) = (p::IDX_TILE + i, p::IDX_TILE_LABEL + i);
        assert!(back < text);
        assert_eq!(p::spec(back).parent, p::spec(text).parent);
        panes.all[back] = &mut plates[i].pane;
        panes.all[text] = &mut labels[i].pane;
    }
    panes.all[p::IDX_BUFF_OVERLAY_PANEL] = &mut counter.pane;
    for (i, count) in counts.iter_mut().enumerate() {
        let text = p::IDX_BUFF_OVERLAY_LABEL + i;
        assert!(p::IDX_BUFF_OVERLAY_PANEL < text);
        assert_eq!(p::spec(p::IDX_BUFF_OVERLAY_PANEL).parent, p::spec(text).parent);
        panes.all[text] = &mut count.pane;
    }
    let mut targets = view::TargetHud::EMPTY;
    targets.numbered = (1 << MAX) - 1;
    targets.whole_slots = targets.numbered;
    for (i, disc) in targets.looks[..MAX].iter_mut().enumerate() {
        *disc = Some(([i as f32 * 20.0, -100.0], p::EGG_WHOLE));
    }
    targets.numbers = core::array::from_fn(|i| i as u32);
    targets.looks[MAX - 1] = Some(([900.0, -100.0], p::EGG_WHOLE));
    targets.numbers[MAX - 1] = u32::MAX;

    let mut crop = view::Crop::new();
    let mut course = view::CoursePanes::EMPTY;
    unsafe {
        crop.pass(&panes, true, None);
        panes.draw_precision(&mut course, &targets, None, Some(Summary { valid: 1, wrong: 2 }), false);
    }
    for (plate, text) in plates.iter().zip(&labels) {
        assert!(plate.pane.flags & 1 != 0 && text.pane.flags & 1 != 0);
        assert_eq!((plate.pane.pos_x, plate.pane.pos_y), (text.pane.pos_x, text.pane.pos_y));
        assert!(plate.pane.pos_x + plate.pane.size_x / 2.0 <= 960.0);
    }
    assert!(plates[0].pane.size_x < 72.0 && plates[MAX - 1].pane.size_x > plates[0].pane.size_x);
    assert!(counter.pane.flags & 1 != 0 && counts.iter().all(|count| count.pane.flags & 1 != 0));
    assert!(counter.pane.pos_x + counter.pane.size_x / 2.0 < -648.0, "left of the frame-data strip");
    assert!(counter.pane.pos_y + counter.pane.size_y / 2.0 < 480.0, "below the timer");

    let offline_counter_y = counter.pane.pos_y;
    unsafe { panes.draw_precision(&mut course, &targets, None, Some(Summary::default()), true) };
    assert_eq!(counter.pane.pos_y, offline_counter_y - p::LOBBY_DROP);
    assert!(counts.iter().all(|count| count.pane.flags & 1 != 0));

    targets.numbered &= !1;
    unsafe { panes.draw_precision(&mut course, &targets, None, None, false) };
    assert_eq!(plates[0].pane.flags & 1, 0);
    assert_eq!(labels[0].pane.flags & 1, 0);
    assert_eq!(counter.pane.flags & 1, 0);
    assert!(counts.iter().all(|count| count.pane.flags & 1 == 0));
    unsafe { crop.pass(&panes, false, None) };
    assert!(plates.iter().all(|plate| plate.pane.flags & 1 == 0));
    assert!(labels.iter().all(|label| label.pane.flags & 1 == 0));
}

#[test]
fn moving_course_draws_bounded_stripes_and_releases_them_in_the_same_crop() {
    use model::btt::{motion::MAX_MOVING_PATHS, PathPanel, PATH_DOTS};
    use nn::ui2d::{Picture, TextBox};

    let mut panes = absent();
    let mut marks: [Picture; PATH_DOTS + 4 * MAX_MOVING_PATHS] =
        core::array::from_fn(|_| unsafe { core::mem::zeroed() });
    for (i, picture) in marks.iter_mut().enumerate() {
        let index = view::PATH_DOT_FIRST + i;
        assert!(matches!(p::spec(index).kind, p::Kind::Rect { .. }) && !p::spec(index).visible);
        panes.all[index] = &mut picture.pane;
    }
    let mut panel: Picture = unsafe { core::mem::zeroed() };
    panes.all[p::IDX_BUFF_OVERLAY_PANEL] = &mut panel.pane;
    let mut rows: [TextBox; 7] = core::array::from_fn(|_| unsafe { core::mem::zeroed() });
    for (i, row) in rows.iter_mut().enumerate() {
        panes.all[p::IDX_BUFF_OVERLAY_LABEL + i] = &mut row.pane;
    }

    let mut crop = view::Crop::new();
    let mut course = view::CoursePanes::EMPTY;
    let mut paths = view::PathHud {
        selected: Some(1),
        panel: Some(PathPanel { slot: 1, row: 2, speed: 512, back_and_forth: true,
            can_undo: true, has_path: true, preview: false }),
        vertices_left: None,
        dots: [([120.0, 40.0], false); PATH_DOTS],
        count: PATH_DOTS,
    };
    paths.dots[0].1 = true;
    let shown = |pane: &nn::ui2d::Pane| pane.flags & 1 != 0;
    unsafe {
        crop.pass(&panes, true, None);
        panes.draw_precision(&mut course, &view::TargetHud::EMPTY, Some(&paths), None, false);
    }
    assert!(marks[..PATH_DOTS].iter().all(|mark| shown(&mark.pane)));
    assert!(marks[PATH_DOTS..].iter().all(|mark| !shown(&mark.pane)));
    for (index, mark) in marks[..PATH_DOTS].iter().enumerate() {
        let (size, color) = if index == 0 {
            (8.0, p::linear([255, 221, 105, 255]))
        } else {
            (6.0, [255, 255, 255, 255])
        };
        assert_eq!((mark.pane.size_x, mark.pane.size_y), (size, size), "path dot {index}");
        assert_eq!(mark.vertex_colors, [color; 4], "path dot {index}");
    }
    assert!(shown(&panel.pane) && rows.iter().all(|row| shown(&row.pane)));

    paths.panel.as_mut().unwrap().preview = true;
    unsafe { panes.draw_precision(&mut course, &view::TargetHud::EMPTY, Some(&paths), None, true) };
    assert!(rows[..3].iter().all(|row| shown(&row.pane)));
    assert!(rows[3..].iter().all(|row| !shown(&row.pane)));

    let mut targets = view::TargetHud::EMPTY;
    targets.flashing = (1 << MAX_MOVING_PATHS) - 1;
    targets.impacts.fill([33.0, 71.0]);
    assert!(targets.visible());
    unsafe { panes.draw_precision(&mut course, &targets, None, None, true) };
    assert!(marks[..PATH_DOTS].iter().all(|mark| !shown(&mark.pane)));
    assert!(marks[PATH_DOTS..].iter().all(|mark| shown(&mark.pane)));
    assert_eq!((marks[PATH_DOTS].pane.pos_x, marks[PATH_DOTS].pane.pos_y), (14.0, 71.0));
    assert!(!shown(&panel.pane) && rows.iter().all(|row| !shown(&row.pane)));

    unsafe { panes.draw_precision(&mut course, &view::TargetHud::EMPTY, None, None, false) };
    assert!(marks.iter().all(|mark| !shown(&mark.pane)));
}

#[test]
fn broken_slots_and_burst_pictures_never_shift_a_later_target_label() {
    let mut targets = view::TargetHud::EMPTY;
    targets.whole_slots = (1 << 3) | (1 << 29);
    targets.moving = 1 << 29;
    targets.numbered = 1 << 29;
    targets.numbers[29] = 4;
    targets.looks[0] = Some(([-20.0, 10.0], p::EGG_WHOLE));
    targets.looks[1] = Some(([18.0, 9.0], p::EGG_WHOLE));
    targets.looks[2] = Some(([44.0, 2.0], p::EggLook { picture: p::EggPicture::Cracked, ..p::EGG_WHOLE }));
    assert_eq!(targets.label(0), None);
    assert_eq!(targets.label(29), Some(([18.0, 9.0], true, Some(4))));
}

#[test]
fn numbered_egg_and_wrong_impact_feed_the_existing_precision_panes() {
    let hud = view::TargetHud::egg(Some(([4.0, 8.0], 7)), Some([-1.0, 2.0]));
    assert!(hud.visible());
    assert_eq!(hud.label(0), Some(([4.0, 8.0], false, Some(7))));
    assert_eq!(hud.label(1), None);
    assert_eq!(hud.impacts().collect::<Vec<_>>(), [[-1.0, 2.0]]);
    assert!(!view::TargetHud::egg(None, None).visible());
}

#[test]
fn quiz_cue_lifecycle_and_anchor() {
    use core::fmt::Write;
    use nn::ui2d::{Picture, TextBox};
    let mut panes = absent();
    let mut plate: Picture = unsafe { core::mem::zeroed() };
    let mut full: TextBox = unsafe { core::mem::zeroed() };
    let mut short: TextBox = unsafe { core::mem::zeroed() };
    panes.all[p::IDX_TILE + 1] = &mut plate.pane;
    panes.all[p::IDX_CONN] = &mut full.pane;
    panes.all[p::IDX_TILE_LABEL] = &mut short.pane;
    let mut shown = view::CoursePanes::EMPTY;
    for waiting in [false, true] {
        for (player, x, y, numbered) in [(None, 10.0, 68.0, false), (Some([50.0,100.0]), 50.0,148.0,true),
            (Some([80.0,150.0]),80.0,198.0,true), (Some([970.0, 80.0]),10.0,68.0,false)] {
            let mut hud = view::TargetHud::egg(Some(([10.0,20.0], 4)), None);
            let mut caption = model::frame::Text::new(); write!(caption, "bair 1 · #4").unwrap();
            hud.egg_cue = Some((caption, player.map(|[px, py]| [px, py, 0.])));
            unsafe { panes.draw_precision(&mut shown, &hud, None, None, waiting) };
            assert_ne!(full.pane.flags & 1, 0, "required name is visible");
            assert_eq!((plate.pane.pos_x, plate.pane.pos_y), (x,y));
            assert_eq!(short.pane.flags & 1 != 0, numbered);
        }
        unsafe { panes.draw_precision(&mut shown, &view::TargetHud::EMPTY, None, None, waiting) };
        assert_eq!((full.pane.flags & 1, short.pane.flags & 1, plate.pane.flags & 1), (0,0,0));
    }
}

#[test]
fn quiz_review_pin_uses_joint_depth() {
    use core::fmt::Write;
    let mut panes = absent();
    let mut plate: nn::ui2d::Picture = unsafe { core::mem::zeroed() };
    panes.all[p::IDX_TILE + 1] = &mut plate.pane;
    let mut hud = view::TargetHud::egg(Some(([10.,20.], 4)), None);
    let mut caption = model::frame::Text::new(); write!(caption, "tip · #4").unwrap();
    for (head, expected) in [([50., 100., 30.], [80., 148.]), ([950., 100., 30.], [10., 68.])] {
        hud.egg_cue = Some((caption, Some(head)));
        let mut shown = view::CoursePanes::EMPTY;
        unsafe { panes.draw_precision(&mut shown, &hud, None, None, false) };
        assert_eq!([plate.pane.pos_x, plate.pane.pos_y], expected);
    }
}

#[path = "../src/runtime/features/hitbox_choice.rs"]
mod quiz_choice;

#[test]
fn quiz_pin_native_tag_bounds() {
    use core::fmt::Write;
    let mut panes = absent();
    let mut cue: nn::ui2d::Picture = unsafe { core::mem::zeroed() };
    let mut number: nn::ui2d::Picture = unsafe { core::mem::zeroed() };
    panes.all[p::IDX_TILE + 1] = &mut cue.pane;
    panes.all[p::IDX_TILE] = &mut number.pane;
    let mut hud = view::TargetHud::egg(Some(([10., 20.], 4)), None);
    let mut caption = model::frame::Text::new(); write!(caption, "bair 1 · #4").unwrap();
    // Native bounds are [left, bottom, right, top] in the centred, Y-up HUD canvas.
    // Move the tag independently of the head; a constant head offset cannot satisfy these reads.
    for waiting in [false, true] {
        let mut shown = view::CoursePanes::EMPTY;
        for (name, head, bounds, center, has_number) in [
            ("hidden", [40., 100., 0.], None, [40., 148.], true),
            ("ground", [40., 100., 0.], Some([12., 170., 88., 206.]), [50., 224.], true),
            ("jump", [190., 278., 0.], Some([148., 335., 244., 387.]), [196., 405.], true),
            ("flipped", [210., 510., 0.], Some([155., 402., 253., 448.]), [204., 384.], true),
            ("top-right", [930., 450., 0.], Some([920., 478., 960., 530.]), [849., 522.], true),
            ("offscreen P1", [961., 480., 0.], Some([920., 478., 960., 530.]), [10., 68.], false),
            ("hidden again", [80., 60., 20.], None, [100., 108.], true),
        ] {
            hud.egg_tag = bounds;
            hud.egg_cue = Some((caption, Some(head)));
            let pinned = unsafe { panes.draw_precision(&mut shown, &hud, None, None, waiting) };
            assert_eq!([cue.pane.pos_x, cue.pane.pos_y], center, "{name}, waiting={waiting}");
            assert_eq!(number.pane.flags & 1 != 0, has_number, "short label: {name}");
            // The late step keeps geometry only. At the walk's head it must recover the full drawn rect.
            assert_eq!(pinned.is_some(), has_number, "offscreen heads leave no pin: {name}");
            if let Some(pinned) = pinned {
                assert_eq!(pinned.moved([head[0] + head[2], head[1]]),
                    Some([center[0], center[1], cue.pane.size_x]), "late at the walk's pose: {name}");
            }
        }
    }
}
use quiz_choice as hitbox_choice;
#[path = "../src/runtime/features/target_precision.rs"]
mod target_precision;
mod hitbox {
    pub fn trace_tick() -> u32 { 0 }
    pub fn visit_btt_body_hits(_: usize, _: bool, _: impl FnMut(crate::model::trace_hit::TraceHit, bool)) -> bool { true }
}
mod btt {
    use crate::model::hitbox_choice::{CourseSelection, CourseOptions};
    pub(super) fn with_course_rules<R>(read: impl FnOnce(Option<(&[CourseSelection], CourseOptions)>) -> R) -> R { read(None) }
    pub(super) fn selected_number(_: crate::model::trace_hit::TraceKey) -> Option<u32> { None }
}

#[test]
fn quiz_review_rename_during_run_keeps_question_and_score() {
    use model::{practice_games::Game, settings::parse};
    let mut snapshot = parse(r#"{"menu":{"eggsercise_precision":{"selections":[{"key":{"kind":1,"motion":123,"slot":1,"part":0,"line":17},"number":4}],"options":{"random":true,"counters":true}},"eggsercise_quiz_pin":[0,1]}}"#).settings.menu;
    let rules = snapshot.egg_precision(); let c = rules.selections[0];
    quiz_choice::publish(&snapshot); assert!(quiz_choice::latch_eggs().is_none());
    target_precision::prepare();
    let mut run = target_precision::PRECISION.get().unwrap().lock();
    quiz_choice::with_egg_run(|r| {
        let rules = r.unwrap();
        assert_eq!(run.reserve_birth(2, 1, rules), Some(0));
        run.prepare_egg(2, 1, rules);
        let g = run.grade(1).unwrap();
        assert_eq!((g.serial, g.requested, g.winner, g.wrong), (1, Some(0), None, 0));
        assert!(run.grade(2).is_none());
    });
    // A missing CPU contact is already in flight when the name is edited.
    run.begin_native_hit(); run.native_key(&rules, (model::eggs::ANY, false), 9, 1, None);
    unsafe { run.egg_frame(0, &rules, (model::eggs::ANY, false), None, (&[], true), |_| true) };
    let clocks = (run.tick, run.signature);
    let group = quiz_choice::egg_best_group();
    for (alias, expected) in [("tip","tip · #4"),("","move 1 · #4")] {
        let mut book = snapshot.egg_names(&rules); book.get_mut(&4).unwrap().rename(alias);
        snapshot.set_kept(model::egg_names::KEY,serde_json::json!(book)).unwrap(); quiz_choice::publish(&snapshot);
        quiz_choice::with_egg_run(|r| {
            let r = r.unwrap();
            let feedback = run.feedback(2,1,Some([1.,2.]),r).unwrap();
            assert_eq!(feedback.number, Some(([1.,2.],4))); assert!(feedback.impact.is_none());
            assert_eq!(feedback.summary, Some(Default::default()));
            let cue = |generation, serial, position| run.feedback(generation, serial, position, r).and_then(|f| f.caption);
            assert_eq!(cue(2,1,Some([0.;2])).unwrap().string_lossy(),expected);
            assert!(cue(1,1,Some([0.;2])).is_none() && cue(2,2,Some([0.;2])).is_none() && cue(2,1,None).is_none());
        });
        assert_eq!(quiz_choice::selected_number(Game::Eggs,c.key),Some(4)); assert_eq!(run.attempt.requirement(0).unwrap().key,c.key);
        assert_eq!(quiz_choice::egg_best_group(),group); assert!(quiz_choice::quiz_pin() && quiz_choice::egg_rules_needed() && quiz_choice::eggs_projectiles());
        assert_eq!((run.tick, run.signature), clocks);
    }
    assert!(run.resolve_egg([1.,2.]).is_none()); assert!(run.leave_eggs());
    quiz_choice::with_egg_run(|r| assert!(run.feedback(2,1,Some([1.,2.]),r.unwrap()).is_none()));
}

#[test]
fn target_hud_switches_owners_before_another_fighter_pass() {
    use model::practice_games::{Game, TargetHudOwner};
    use std::cell::Cell;

    for (before, after) in [(Game::Eggs, Game::Btt), (Game::Btt, Game::Eggs)] {
        for one_frame in [false, true] {
            let mut step = model::lobby_speed::FrameStep::default();
            let entry = model::lobby_speed::EntryNow {
                armed: one_frame, in_practice: true, waiting_area: one_frame,
                paused: 0, current_n: 1, target_n: 1,
            };
            step.poll(false, false, false);
            assert_eq!(model::lobby_speed::entry_holds(entry, step.take()), one_frame);
            // The game last advanced by a fighter remains unchanged across this layout tick.
            let last_fighter_game = before;
            let owner = TargetHudOwner::from_active(Some(after));
            let (egg_reads, btt_reads, preview) = (Cell::new(0), Cell::new(0), Cell::new(0));
            owner.eggs(|| egg_reads.set(egg_reads.get() + 1));
            owner.btt(|| btt_reads.set(btt_reads.get() + 1));
            owner.btt(|| preview.set(preview.get() + 1));
            let expected = match after { Game::Btt => (0, 1, 1), _ => (1, 0, 0) };
            assert_eq!((egg_reads.get(), btt_reads.get(), preview.get()), expected,
                "from {last_fighter_game:?} to {after:?}, One Frame {one_frame}");
        }
    }
    for active in [None, Some(Game::Tech)] {
        let owner = TargetHudOwner::from_active(active);
        assert_eq!(owner.eggs(|| 1), None);
        assert_eq!(owner.btt(|| 1), None);
    }
}

#[test]
fn a_still_running_egg_only_observes_the_owning_layout() {
    use model::{eggs, practice_games::{Game, TargetHudOwner}};
    let mut run = eggs::Run::IDLE;
    run.start([eggs::FREE, eggs::ANY, 0, eggs::DISC, 0], 7);
    assert!(run.running());
    for (game, active, expected) in [
        (Some(Game::Btt), true, 0), (None, true, 0), (Some(Game::Tech), true, 0),
        (Some(Game::Eggs), false, 0), (Some(Game::Eggs), true, 1),
    ] {
        let mut reads = 0;
        TargetHudOwner::from_active(game).eggs(|| run.see(active, || {
            reads += 1;
            None
        }));
        assert_eq!(reads, expected, "view read in {game:?}, active {active}");
    }
    let hitbox = include_str!("../src/runtime/features/hitbox.rs");
    assert_eq!(hitbox.matches(".see(").count(), 1, "only the owning draw samples the egg view");
    let Some((_, body)) = hitbox.split_once("unsafe fn draw_orbs_at(") else { panic!("missing hitbox draw owner") };
    let Some((mut rest, _)) = body.split_once("let board = match") else { panic!("missing board draw after camera admission") };
    for fence in ["if !INSTALLED.load(", "let Ok(scene) = overlay_layout_scene(name) else { return",
        "if crate::runtime::scene::receipt() != origin { return", "let active = scene.is_some()", "if layout.is_null() || late.is_some() && !active",
        "if late.is_none() {", "owner.eggs(|| RUN.lock().run.see(active, || view()));"] {
        let Some((_, tail)) = rest.split_once(fence) else { panic!("missing or out-of-order camera fence: {fence}") };
        rest = tail;
    }
    assert!(!include_str!("../src/runtime/ui/tick.rs").contains("observe_egg_hud("));
}

mod egg_draw_contention {
    use crate::{model::{eggs::{self, Run}, late_hud::{Decline,DrillMarks}, practice_games::TargetHudOwner, scene::Scene},runtime::scene};
    use std::sync::{atomic::{AtomicBool, Ordering},mpsc,OnceLock};
    static INSTALLED: AtomicBool=AtomicBool::new(true);
    struct State { run:Run }
    struct Observed(hos_lock::Mutex<State>);
    static RUN: Observed=Observed(hos_lock::Mutex::new(State {run:Run::IDLE}));
    static BUSY: OnceLock<mpsc::SyncSender<()>>=OnceLock::new();
    impl Observed {
        fn lock(&self)->hos_lock::MutexGuard<'_,State> {
            if let Some(g)=self.0.try_lock() { return g; }
            // Only the draw uses this adapter. Receipt means it actually found the keeper's lock held.
            BUSY.get().unwrap().send(()).unwrap(); self.0.lock()
        }
    }
    enum HookId { HitboxOrbs }
    struct HookScope;
    impl HookScope { fn enter_hook(_:HookId)->Self { Self } }
    struct Plan { drill: Option<()> } struct Late { plan:Plan }
    enum Pass { Walk(DrillMarks<()>), Late(Late) }
    unsafe fn view()->Option<eggs::View> { Some(eggs::View([20.;2],[0.;2],[-60.,60.],None)) }
    fn draw(pass:Pass,owner:TargetHudOwner)->Result<(),Decline> {
        let layout=std::ptr::dangling::<u8>(); let name=b"info_training"; let origin=scene::receipt();
        // The production view callback is unsafe; the native stand-in returns a fixed camera.
        unsafe { include!(concat!(env!("OUT_DIR"),"/egg_draw_prefix.rs")) }
    }
    #[test]
    fn contended_regular_draw_in_lobby_still_admits_on_draw_eleven() {
        let walk=||draw(Pass::Walk(DrillMarks::Planned(None)),TargetHudOwner::Eggs).unwrap();
        let keeper=|| { let mut g=RUN.0.lock(); let r=&mut g.run; let tick=r.keeper(0x1000); r.step(tick,0.,&[],false,7); r.target_id() };
        { let mut g=RUN.0.lock(); g.run.start([eggs::FREE,eggs::ANY,eggs::NORMAL,eggs::DISC,eggs::IN_VIEW],7); }
        walk(); { let mut g=RUN.0.lock(); g.run.reset(11); g.run.set_floors(&[[[-80.,0.],[80.,0.]]]); }
        assert_eq!(keeper(),0); let (tx,rx)=mpsc::sync_channel(1); BUSY.set(tx).unwrap();
        for frame in 1..=11 {
            draw(Pass::Late(Late{plan:Plan{drill:None}}),TargetHudOwner::Eggs).unwrap();
            if frame==5 { std::thread::scope(|s| {
                let held=RUN.0.lock(); let drawing=s.spawn(walk);
                let observed=rx.recv_timeout(std::time::Duration::from_secs(4)); drop(held);
                observed.expect("draw did not wait on the held run lock"); drawing.join().unwrap();
            }); } else { walk(); }
            assert_eq!(keeper(),u32::from(frame==11),"draw {frame}");
        }
    }
}
