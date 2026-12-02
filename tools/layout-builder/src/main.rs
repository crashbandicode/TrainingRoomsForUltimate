//! Host tool: builds the plugin's `info_training` layout archive from the player's own stock archive
//! (SPEC-core-05 §4.2, SPEC-core-07 §4.2, question 2). Usage:
//!
//!   layout-builder build <stock info_training.arc> <out dir>
//!       writes `<out>/target.arc` (the plugin's archive, game bytes inside: keep it private),
//!       `<out>/info_training.tra1` (the recipe the plugin embeds: copy ranges and the changed bytes only)
//!       and `<out>/report.json`.
//!   layout-builder build-waiting <stock info_waiting.arc> <out dir>
//!       adds the same panes beneath `TrModPort` and writes `info_waiting.tra1`.
//!   layout-builder dump <bflyt> <pane>...   prints the named panes (development).
//!
//! The pane inventory is `src/model/ui/panes.rs`, shared with the runtime. The layout is flat: one container
//! under `RootPane` with text boxes cloned from a stock text box and flat rectangles cloned from a stock solid
//! picture. The 38 provenance-recorded item icons are appended to the stock BNTX; stock textures are retained.
//! The recording floppy and loop (`tr_icon_save`, `tr_icon_repeat`) are white glyphs appended the same way.
//! rr-6 binds those material names and tints them with the pane's vertex colour.

use nx_layout_toolbox::bflyt::{read_bflyt, write_bflyt, BlendMode, ClonePaneSpec, Color8, PaneEdit, PaneTexCoord, Vec2, BFLYT};
use nx_layout_toolbox::sarc::{read_arc, write_arc};
use nx_layout_toolbox::bntx::{read_bntx, write_bntx, BntxFile, TextureFormat, pipeline::{import_dds, import_png_file, ImportOptions, ImportTextureFormat}};
use nx_layout_toolbox::dds::Dds;

// rc.9: the unit tests of the by-path `src` files run in the plugin's own test binary (`lib_unit_tests!`, src/lib.rs), not here.
#[cfg(test)]
macro_rules! lib_unit_tests {
    ($($body:tt)*) => {};
}
#[path = "../../../src/model/archive_recipe.rs"]
#[allow(dead_code)]
mod archive_recipe;
#[path = "../../../src/model/ui/panes.rs"]
#[allow(dead_code)]
mod panes;
#[path = "../../../src/model/ui/maturity_atlas.rs"]
mod maturity_atlas;
mod olimar_art;
mod pane_table;

use panes::{Align, Kind, Spec};

const BFLYT_MEMBER: &str = "blyt/info_training.bflyt";
/// A stock `pic1` over the plain white texture (`com_white16`), vertex colours white.
const RECT_TEMPLATE: &str = "pic_bg_mode_main_00";
/// A stock text box in the `nintendo64` font with a plain white material.
const TEXT_TEMPLATE: &str = "set_txt_help_00";
const TEXT_FONT: &str = "nintendo64";
const OWNED_TEXT_MATERIAL: &str = "tr_text_neutral";
const WAITING_PORT: panes::Name = panes::Name::new("TrModPort");
const INFLUENCED_ALPHA: u8 = 0x02;
/// 	xt1 flag bit 1: the buffer is 	ext_buf_bytes long even when the string in it is shorter.
const FORCE_ASSIGN_TEXT_LENGTH: u16 = 0x0002;

type Result<T> = std::result::Result<T, String>;

fn err<E: std::fmt::Debug>(what: &str) -> impl FnOnce(E) -> String + '_ {
    move |e| format!("{what}: {e:?}")
}

fn layout_specs(waiting: bool) -> Vec<Spec> {
    let mut specs = panes::specs();
    if waiting {
        // The panel roots belong to the waiting host: menu, notices and
        // frame strip. Keep their internal parent relationships unchanged. The
        // hitbox orbs and the egg's target stay under RootPane (`orbs_first`).
        let under_all: Vec<_> = std::iter::once(panes::IDX_ORBS).chain(panes::IDX_EGG..panes::IDX_EGG + panes::EGG_PANES).map(panes::name_of).collect();
        for spec in &mut specs {
            if spec.parent == panes::Name::new("RootPane") && !under_all.contains(&spec.name) {
                spec.parent = WAITING_PORT;
            }
        }
    }
    specs
}

/// The hitbox orbs are drawn under every stock and plugin pane, as the game's effect spheres were (under the HUD, the
/// pause menu and the plugin's menu): their container becomes RootPane's first child. Eggs-ercise's target (rc.14) goes
/// and the practice games' other pictures (`panes::IDX_EGG`.., in index order, so the cursor is over the targets) go
/// before it, so the orbs of the attack that breaks the egg draw over the target.
fn orbs_first(layout: &mut BFLYT) -> Result<()> {
    let root = layout.root_pane.as_mut().ok_or("root pane missing")?;
    for index in std::iter::once(panes::IDX_ORBS).chain((panes::IDX_EGG..panes::IDX_EGG + panes::EGG_PANES).rev()) {
        let name = panes::name_of(index);
        let at = root.children.iter().position(|p| p.name == name.as_str()).ok_or("orb container or egg missing")?;
        let pane = root.children.remove(at);
        root.children.insert(0, pane);
    }
    Ok(())
}

fn add_pane(layout: &mut BFLYT, spec: &Spec, waiting: bool) -> Result<()> {
    // Resolve the font by identity in this archive, never by Training's index.
    let text_font = if matches!(spec.kind, Kind::Text { .. }) {
        Some(u16::try_from(layout.fonts.iter().position(|name| name == TEXT_FONT)
            .ok_or("qualified text font missing")?).map_err(err("font index"))?)
    } else {
        None
    };
    let template = match spec.kind {
        Kind::Null => "RootPane",
        Kind::Rect { .. } => if waiting { "pic_bg_main_00" } else { RECT_TEMPLATE },
        Kind::Text { .. } => if waiting { "set_txt_status" } else { TEXT_TEMPLATE },
    };
    let name = spec.name.as_str();
    layout
        .clone_pane(&ClonePaneSpec {
            template: template.into(),
            new_name: name.into(),
            parent: Some(spec.parent.as_str().into()),
            translate_x: Some(spec.x),
            translate_y: Some(spec.y),
            translate_z: Some(0.0),
            width: Some(spec.w),
            height: Some(spec.h),
            alpha: Some(255),
            visible: Some(spec.visible),
            ..Default::default()
        })
        .map_err(err(name))?;
    if text_font.is_some() {
        layout.set_pane(name, &PaneEdit {
            scale_x: Some(1.0), scale_y: Some(1.0),
            bind_material: waiting.then(|| OWNED_TEXT_MATERIAL.into()),
            ..Default::default()
        }).map_err(err(name))?;
    }
    let pane = layout.find_pane_mut(name).ok_or("pane missing")?;
    pane.flag |= INFLUENCED_ALPHA;
    match spec.kind {
        Kind::Null => {}
        Kind::Rect { color } => {
            let picture = pane.picture.as_mut().ok_or("not a picture")?;
            let color = panes::linear(color);
            for vertex in &mut picture.vertex_colors {
                vertex.r = color[0];
                vertex.g = color[1];
                vertex.b = color[2];
                vertex.a = color[3];
            }
        }
        Kind::Text { align, font, chars, color } => {
            let text = pane.text.as_mut().ok_or("not a text box")?;
            text.font_index = text_font.ok_or("text font missing")?;
            let (position, alignment) = match align {
                // Origin: horizontal * 3 + vertical (centre, left, right; centre, top, bottom); lines align alike.
                Align::Left => (3, 1),
                Align::Center => (0, 2),
                Align::Right => (6, 3),
            };
            text.text_position = position;
            text.text_alignment = alignment;
            text.font_size.x = font.0;
            text.font_size.y = font.1;
            let color = panes::linear(color);
            // The string buffer keeps the length the layout gives it, not the length of the empty string it starts with.
            text.text_box_flag |= FORCE_ASSIGN_TEXT_LENGTH;
            for c in &mut text.text_cols {
                c.r = color[0];
                c.g = color[1];
                c.b = color[2];
                c.a = color[3];
            }
            // The string buffer (`chars` UTF-16 units, empty), then the text id the stock box carries.
            let buffer = usize::from(chars) * 2;
            let padded = buffer.next_multiple_of(4);
            text.text_buf_bytes = buffer as u16;
            // The string is declared as long as the buffer (all NULs, so it reads as empty): the game sizes the live
            // buffer from the string it was given.
            text.text_str_bytes = buffer as u16;
            // No text id: with one the game takes the live text from its message tables and sizes the buffer
            // from that (empty) result.
            text.text_id_offset = 0;
            text.trailing = vec![0u8; padded];
        }
    }
    Ok(())
}

/// Eggs-ercise's target texture and material (rc.14).
const EGG_TEXTURE: &str = "tr_egg_target";

/// The practice games' pictures in `panes::EggPicture` order: (texture and material, file in assets/egg-target/).
fn egg_pictures() -> [(&'static str, &'static str); 3] {
    [(EGG_TEXTURE, "target.png"), ("tr_egg_cracked", "cracked.png"), ("tr_egg_cursor", "cursor.png")]
}

/// The texture of egg pane `k` (after `panes::IDX_EGG`): its pool's picture.
fn egg_picture_of(k: usize) -> &'static str {
    let pool = panes::EGG_POOLS.iter().position(|&(first, count)| k >= first && k < first + count).expect("an egg pane");
    egg_pictures()[pool].0
}

/// The orb disc's diameter in pixels: the height of the pill textures.
const ORB_DISC: u32 = 64;

/// A hitbox pill texture (RGBA8, white) cut from one disc: opacity rises from a translucent middle to a brighter rim and
/// fades over its last pixels, so a tinted pill reads as the outline of its capsule; 4 x 4 samples per pixel for a smooth
/// edge. Column `x` lies `dx(x)` pixels from the disc's vertical centre line (decision HB-PILLS): the cap is the disc's left
/// half, its flat side on that line, and the band repeats the line itself, so a cap and a band meet with one profile.
fn orb_texture(width: u32, dx: impl Fn(f32) -> f32) -> Vec<u8> {
    let alpha = |d: f32| -> f32 {
        if d >= 1.0 {
            return 0.0;
        }
        let rim = ((d - 0.70) / 0.30).max(0.0);
        let a = 0.30 + 0.58 * rim * rim;
        if d > 0.94 { a * (1.0 - d) / 0.06 } else { a }
    };
    let size = ORB_DISC as f32;
    let mut out = Vec::with_capacity((width * ORB_DISC * 4) as usize);
    for y in 0..ORB_DISC {
        for x in 0..width {
            let mut total = 0.0;
            for sy in 0..4 {
                for sx in 0..4 {
                    let dx = dx(x as f32 + (sx as f32 + 0.5) / 4.0);
                    let dy = y as f32 + (sy as f32 + 0.5) / 4.0 - size / 2.0;
                    total += alpha((dx * dx + dy * dy).sqrt() / (size / 2.0));
                }
            }
            out.extend_from_slice(&[255, 255, 255, (255.0 * total / 16.0).round() as u8]);
        }
    }
    out
}


const MATURITY_ATLAS: &str = "tr_pikmin_maturity";

fn add_maturity_atlas(layout: &mut BFLYT, bntx: &mut BntxFile, template: &str) -> Result<()> {
    let size = maturity_atlas::SIZE as u32;
    let dds = Dds {
        format: TextureFormat::R8G8B8A8UnormSrgb,
        width: size,
        height: size,
        depth: 1,
        mip_count: 1,
        array_count: 1,
        is_cube: false,
        data: olimar_art::rgba(),
    };
    import_dds(bntx, MATURITY_ATLAS, &dds, None).map_err(err("import Olimar maturity atlas"))?;
    layout.add_texture_ref(MATURITY_ATLAS);
    layout.add_material_from_template(template, MATURITY_ATLAS, Some(MATURITY_ATLAS))
        .map_err(err("Olimar maturity material"))?;

    // Each hidden slot starts with one valid Leaf quad. The runtime selects its window before showing it.
    let [top_left, top_right, bottom_left, bottom_right] = maturity_atlas::uv(0).map(|[x, y]| Vec2 { x, y });
    let quad = PaneTexCoord { top_left, top_right, bottom_left, bottom_right };
    let first = panes::IDX_BUFF_OVERLAY_PICTURE + maturity_atlas::FIRST_PICTURE;
    for index in first..first + maturity_atlas::PICTURE_COUNT {
        let name = panes::name_of(index);
        layout.set_pane(name.as_str(), &PaneEdit { bind_material: Some(MATURITY_ATLAS.into()), ..Default::default() })
            .map_err(err("Olimar maturity picture material"))?;
        let picture = layout.find_pane_mut(name.as_str())
            .and_then(|pane| pane.picture.as_mut())
            .ok_or("Olimar maturity pane is missing its picture")?;
        picture.tex_coords = vec![quad];
    }
    Ok(())
}

fn add_waiting_text_material(layout: &mut BFLYT) -> Result<()> {
    if layout.materials.iter().any(|m| m.name == OWNED_TEXT_MATERIAL) {
        return Err("owned text material already exists".into());
    }
    // Preserve the complete stock text material, including undecoded render
    // state. Material::default erased the v8 word at +0x20 (0x08040200)
    // in UI20's invisible text. Only our clone's name and tint may change.
    let index = layout.find_pane("set_txt_status").and_then(|p| p.text.as_ref())
        .ok_or("waiting text template missing")?.material_index;
    let mut material = layout.materials.get(usize::from(index))
        .ok_or("waiting text material missing")?.clone();
    material.name = OWNED_TEXT_MATERIAL.into();
    material.black_color = Color8 { r: 0, g: 0, b: 0, a: 0 };
    material.white_color = Color8 { r: 252, g: 252, b: 252, a: 255 };
    layout.materials.push(material);
    Ok(())
}

/// rr-6 binds these material names. The glyphs stay white so the pane's vertex colour is the tint.
const SAVE_TEXTURE: &str = "tr_icon_save";
/// rr-6 binds this material for the loop mark. Off and on share the glyph; the dot and the count badge are separate.
const REPEAT_TEXTURE: &str = "tr_icon_repeat";

fn recording_icon_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/recording-icons")
}

/// Append the floppy and the loop. Uncompressed RGBA8 keeps the glyph's edge, which a vertex colour then tints.
fn import_recording_icons(bntx: &mut BntxFile) -> Result<()> {
    let options = ImportOptions {
        texture_format: ImportTextureFormat::Rgba8,
        srgb: false,
        mip_count: 1,
        ..Default::default()
    };
    let dir = recording_icon_dir();
    for (name, file) in [(SAVE_TEXTURE, "save.png"), (REPEAT_TEXTURE, "repeat.png")] {
        import_png_file(bntx, name, &dir.join(file), &options).map_err(err("import recording icon"))?;
    }
    Ok(())
}

/// One material per icon, cloned from the stock white picture so the vertex colour is the only tint.
fn add_recording_icon_materials(layout: &mut BFLYT, waiting: bool) -> Result<()> {
    let template_pane = if waiting { "pic_bg_main_00" } else { RECT_TEMPLATE };
    let index = layout.find_pane(template_pane).and_then(|pane| pane.picture.as_ref())
        .ok_or("recording icon template missing")?.material_index;
    let template = layout.materials.get(usize::from(index)).ok_or("recording icon template material missing")?.name.clone();
    for name in [SAVE_TEXTURE, REPEAT_TEXTURE] {
        layout.add_texture_ref(name);
        layout.add_material_from_template(&template, name, Some(name)).map_err(err("recording icon material"))?;
    }
    Ok(())
}

/// rc.13 E1 x1: the material of the chips' layer panes (`panes::CHIP_LAYERS` blocks of `CHIPS`).
const CHIP_ADD_MATERIAL: &str = "tr_chip_add";
/// Neutral's first-block pane: its square keeps the rect template's normal alpha (`options::DIRECTIONS` index 8).
const NEUTRAL_CHIP: usize = 8;

/// The layers blend additively, as the game draws its particles: the rect template's material with the blend the stock
/// cursor highlights' `_add` materials carry (`com_csr_lct0_01.bflyt`: Add, source alpha, one). The runtime binds each
/// layer's effect texture over it. Every layer, the glow too: rc13-di-1 drew flare01 at normal alpha as an opaque dark
/// box (its texels are dark where the game's additive blend leaves the scene as it was). The SDI burst and the arrows
/// share the first block, so they blend additively as well; only Neutral's square keeps normal alpha.
fn add_chip_blend(layout: &mut BFLYT, waiting: bool) -> Result<()> {
    let template_pane = if waiting { "pic_bg_main_00" } else { RECT_TEMPLATE };
    let index = layout.find_pane(template_pane).and_then(|pane| pane.picture.as_ref())
        .ok_or("chip blend template missing")?.material_index;
    let mut material = layout.materials.get(usize::from(index)).ok_or("chip blend template material missing")?.clone();
    if material.blend_mode.is_some() || layout.materials.iter().any(|m| m.name == CHIP_ADD_MATERIAL) {
        return Err("chip blend template already blends, or the material exists".into());
    }
    material.name = CHIP_ADD_MATERIAL.into();
    material.blend_mode = Some(BlendMode { blend_op: 1, src_factor: 4, dst_factor: 1, logic_op: 0 });
    material.flags_raw |= 1 << 10;
    layout.materials.push(material);
    for i in (0..panes::CHIP_LAYERS * panes::CHIPS).filter(|i| *i != NEUTRAL_CHIP) {
        let name = panes::name_of(panes::IDX_CHIP_NEEDLE + i);
        layout.set_pane(name.as_str(), &PaneEdit { bind_material: Some(CHIP_ADD_MATERIAL.into()), ..Default::default() })
            .map_err(err("chip blend material"))?;
    }
    Ok(())
}

fn build(stock_path: &str, out: &str, waiting: bool) -> Result<()> {
    let stock = std::fs::read(stock_path).map_err(err("read stock"))?;
    let mut arc = read_arc(&stock).map_err(err("read arc"))?;
    // The writer must keep what it was given: an untouched archive round-trips to the same bytes.
    let untouched = write_arc(&arc).map_err(err("write untouched"))?;
    let member = if waiting { "blyt/info_waiting.bflyt" } else { BFLYT_MEMBER };
    let recipe_name = if waiting { "info_waiting" } else { "info_training" };
    let index = arc.position(member).ok_or("requested layout not in the archive")?;
    let mut layout = read_bflyt(&arc.files[index].data).map_err(err("read bflyt"))?;
    let specs = layout_specs(waiting);
    if waiting {
        add_waiting_text_material(&mut layout)?;
        // The waiting archive already has com_white16, a plain UV0 material and
        // the game's text font. Build our own flat panes from those stock templates;
        // no Training archive or upstream artwork is used; item textures are appended below.
        layout.clone_pane(&ClonePaneSpec {
            template: "RootPane".into(), new_name: "TrModPort".into(),
            parent: Some("RootPane".into()), visible: Some(true),
            ..Default::default()
        }).map_err(err("waiting port"))?;
    }
    for spec in &specs {
        add_pane(&mut layout, spec, waiting)?;
    }
    orbs_first(&mut layout)?;
    add_chip_blend(&mut layout, waiting)?;
    // These are the approved owned-game item renders, not baked fighter/stage portraits.
    // Keep the stock archive private; the distributed recipe contains only the delta.
    let textures = arc.position("timg/__Combined.bntx").ok_or("stock combined texture missing")?;
    let mut bntx = read_bntx(&arc.files[textures].data).map_err(err("read stock textures"))?;
    let options = ImportOptions { srgb: true, ..Default::default() };
    let assets = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/item-icons");
    for i in 0..panes::ITEM_ICONS {
        let name = panes::name_of(panes::IDX_ITEM_ICON + i);
        let texture = format!("tr_item_{i:02}");
        import_png_file(&mut bntx, &texture, &assets.join(format!("icon-{i:02}.png")), &options)
            .map_err(err("import owned item icon"))?;
        let material_index = layout.find_pane(name.as_str()).and_then(|p| p.picture.as_ref())
            .ok_or("item picture missing")?.material_index;
        let template = layout.materials.get(usize::from(material_index)).ok_or("item template material missing")?.name.clone();
        layout.add_texture_ref(&texture);
        layout.add_material_from_template(&template, &texture, Some(&texture)).map_err(err("item material"))?;
        layout.set_pane(name.as_str(), &PaneEdit { bind_material: Some(texture), ..Default::default() })
            .map_err(err("item picture material"))?;
    }
    // The hitbox visualizer's own orbs, pills (decision HB-PILLS): two textures drawn here (`orb_texture`, the plugin's own
    // artwork, no picture file), the half-disc cap for the first `CAPS` pictures and the band for the rest, each its own
    // material with the template's wrap modes; vertex colours tint them.
    let first_orb = panes::name_of(panes::IDX_ORB);
    let orb_template_index = layout.find_pane(first_orb.as_str()).and_then(|p| p.picture.as_ref())
        .ok_or("orb picture missing")?.material_index;
    let orb_template = layout.materials.get(usize::from(orb_template_index)).ok_or("orb template material missing")?.name.clone();
    let half = ORB_DISC as f32 / 2.0;
    let pieces: [(&str, u32, Vec<u8>, core::ops::Range<usize>); 2] = [
        ("tr_orb_cap", ORB_DISC / 2, orb_texture(ORB_DISC / 2, |x| x - half), 0..panes::CAPS),
        ("tr_orb_band", 4, orb_texture(4, |_| 0.0), panes::CAPS..panes::ORBS),
    ];
    for (texture, width, data, pictures) in pieces {
        let dds = Dds {
            format: TextureFormat::R8G8B8A8Unorm, width, height: ORB_DISC, depth: 1, mip_count: 1, array_count: 1, is_cube: false, data,
        };
        import_dds(&mut bntx, texture, &dds, None).map_err(err("import orb texture"))?;
        layout.add_texture_ref(texture);
        layout.add_material_from_template(&orb_template, texture, Some(texture)).map_err(err("orb material"))?;
        for i in pictures {
            let name = panes::name_of(panes::IDX_ORB + i);
            layout.set_pane(name.as_str(), &PaneEdit { bind_material: Some(texture.into()), ..Default::default() })
                .map_err(err("orb picture material"))?;
        }
    }
    // Eggs-ercise's target (rc.14): the plugin's own picture (tools/draw_egg_target.py), BC7 sRGB as the item icons (16 KB;
    // its flat rings keep their colours); its own material from the orbs' template (the template's wrap modes, HB-PILLS),
    // and a white vertex colour. The break's cracked picture and the placing cursor the same way; each pane of a pool
    // (`panes::EGG_POOLS`) binds its picture's material.
    for (texture, file) in egg_pictures() {
        let picture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/egg-target").join(file);
        import_png_file(&mut bntx, texture, &picture, &options).map_err(err("import egg picture"))?;
        layout.add_texture_ref(texture);
        layout.add_material_from_template(&orb_template, texture, Some(texture)).map_err(err("egg material"))?;
    }
    for k in 0..panes::EGG_PANES {
        let edit = PaneEdit { bind_material: Some(egg_picture_of(k).into()), ..Default::default() };
        layout.set_pane(panes::name_of(panes::IDX_EGG + k).as_str(), &edit).map_err(err("egg picture material"))?;
    }
    layout.set_pane(panes::name_of(panes::IDX_BTT + 2).as_str(),
        &PaneEdit { bind_material: Some(EGG_TEXTURE.into()), ..Default::default() }).map_err(err("target HUD chip"))?;
    // The floppy and the loop. The panes are white; the runtime tints them.
    import_recording_icons(&mut bntx)?;
    add_recording_icon_materials(&mut layout, waiting)?;
    for i in 0..panes::FLOPPIES {
        let name = panes::name_of(panes::IDX_FLOPPY + i);
        layout.set_pane(name.as_str(), &PaneEdit { bind_material: Some(SAVE_TEXTURE.into()), ..Default::default() })
            .map_err(err("floppy material"))?;
    }
    for i in 0..panes::LOOPS {
        let name = panes::name_of(panes::IDX_LOOP + i);
        layout.set_pane(name.as_str(), &PaneEdit { bind_material: Some(REPEAT_TEXTURE.into()), ..Default::default() })
            .map_err(err("loop material"))?;
    }
    add_maturity_atlas(&mut layout, &mut bntx, &orb_template)?;
    arc.files[textures].data = write_bntx(&bntx).map_err(err("write item textures"))?;
    arc.files[index].data = write_bflyt(&layout).map_err(err("write bflyt"))?;
    let target = write_arc(&arc).map_err(err("write arc"))?;
    let recipe = archive_recipe::make(&stock, &target);
    let rebuilt = archive_recipe::build(&stock, &recipe).map_err(|e| e.to_string())?;
    if rebuilt != target {
        return Err("the recipe does not rebuild the target".into());
    }
    std::fs::create_dir_all(out).map_err(err("out dir"))?;
    std::fs::write(format!("{out}/target.arc"), &target).map_err(err("write target"))?;
    std::fs::write(format!("{out}/{recipe_name}.tra1"), &recipe).map_err(err("write recipe"))?;
    // The pane table this recipe was built from (both layouts share it): committed as assets/panes-recipe.sha256 and
    // checked by the plugin's tests/pane_recipe_guard.rs, so a pane-table change without a rebuild fails the gates.
    let pane_table = pane_table::digest(&panes::specs());
    std::fs::write(format!("{out}/panes-recipe.sha256"), format!("{pane_table}\n")).map_err(err("write pane digest"))?;
    let report = serde_json::json!({
        "pane_table_sha256": pane_table,
        "builder": pane_table::BUILDER,
        "stock_bytes": stock.len(),
        "stock_fnv": format!("{:016x}", archive_recipe::fingerprint(&stock)),
        "untouched_roundtrip_identical": untouched == stock,
        "untouched_roundtrip_bytes": untouched.len(),
        "target_bytes": target.len(),
        "target_fnv": format!("{:016x}", archive_recipe::fingerprint(&target)),
        "recipe_bytes": recipe.len(),
        "panes_added": specs.len() + usize::from(waiting),
        "item_icons": panes::ITEM_ICONS,
        "recording_icons": [SAVE_TEXTURE, REPEAT_TEXTURE],
        "maturity_atlas": MATURITY_ATLAS,
        "egg_pictures": egg_pictures().map(|(texture, _)| texture),
    });
    std::fs::write(format!("{out}/report.json"), serde_json::to_string_pretty(&report).unwrap() + "\n")
        .map_err(err("write report"))?;
    println!("{}", serde_json::to_string_pretty(&report).unwrap());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use nx_layout_toolbox::bntx::decode::decode_texture_image;

    /// Pin both rebuilt archives. A pane-count change needs a boot of each layout.
    #[test]
    fn the_built_layouts_match_the_pinned_resource_counts() {
        fn count(pane: &nx_layout_toolbox::bflyt::BasePane) -> usize {
            1 + pane.children.iter().map(count).sum::<usize>()
        }
        let dir = std::env::var("UI_STOCK_FIXTURE").unwrap_or_else(|_| "/home/intpa/smash-training-lobby/pkg5-scratch/stock".into());
        for (kind, waiting, expected) in [
            ("training", false, (1909, 133, 90)),
            ("waiting", true, (1795, 86, 138)),
        ] {
            let stock = std::path::Path::new(&dir).join(format!("info_{kind}.arc"));
            assert!(stock.is_file(), "{kind} stock fixture {} is missing: both archives are required (UI_STOCK_FIXTURE)", stock.display());
            let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
            let out = std::env::temp_dir().join(format!("layout-count-{}-{nonce}-{kind}", std::process::id()));
            std::fs::create_dir(&out).unwrap();
            build(stock.to_str().unwrap(), out.to_str().unwrap(), waiting).unwrap();
            let arc = read_arc(&std::fs::read(out.join("target.arc")).unwrap()).unwrap();
            let layout = read_bflyt(&arc.files[arc.position(&format!("blyt/info_{kind}.bflyt")).unwrap()].data).unwrap();
            let bntx = read_bntx(&arc.files[arc.position("timg/__Combined.bntx").unwrap()].data).unwrap();
            let actual = (count(layout.root_pane.as_ref().unwrap()), layout.materials.len(), bntx.textures.len());
            std::fs::remove_dir_all(&out).unwrap();
            assert_eq!(actual, expected, "{kind} pane, material and texture counts changed: boot the build to Training");
            check_maturity_atlas(&layout, &bntx);
        }
    }


    fn check_maturity_atlas(layout: &BFLYT, bntx: &BntxFile) {
        const NAME: &str = "tr_pikmin_maturity";
        const ORIGINS: [(usize, usize); 5] = [(1, 1), (43, 1), (85, 1), (1, 43), (43, 43)];
        const GREEN: [u8; 4] = [91, 147, 33, 255];
        const DARK: [u8; 4] = [54, 105, 19, 255];
        const WHITE: [u8; 4] = [228, 232, 234, 255];
        const PINK: [u8; 4] = [241, 41, 143, 255];
        const YELLOW: [u8; 4] = [232, 161, 26, 255];

        let index = bntx.texture_index_by_name(NAME).expect("maturity atlas texture");
        let texture = &bntx.textures[index];
        assert_eq!((texture.width, texture.height, texture.mips_count), (128, 128, 1));
        assert_eq!(texture.format, TextureFormat::R8G8B8A8UnormSrgb);
        let image = decode_texture_image(bntx, index, 0, 0, true).unwrap();
        let pixel = |x: usize, y: usize| -> [u8; 4] {
            let offset = (y * 128 + x) * 4;
            image.rgba[offset..offset + 4].try_into().unwrap()
        };
        let sample = |variant: usize, x: usize, y: usize| {
            let (left, top) = ORIGINS[variant];
            pixel(left + x, top + y)
        };
        for y in 0..128 {
            for x in 0..128 {
                if !ORIGINS.iter().any(|&(left, top)| (left..left + 40).contains(&x) && (top..top + 40).contains(&y)) {
                    assert_eq!(pixel(x, y)[3], 0, "atlas gutter at ({x}, {y})");
                }
            }
        }
        assert_eq!(sample(0, 25, 13), GREEN);
        let stem = sample(0, 6, 29);
        assert_eq!(stem[..3], DARK[..3], "the tilted leaf's stalk");
        assert!(stem[3] > 100);
        for (variant, petal) in [(1, WHITE), (2, PINK)] {
            assert_eq!(sample(variant, 20, 19), petal, "closed bud");
            assert_eq!(sample(variant, 25, 27), GREEN, "bud cup");
            assert_eq!(sample(variant, 20, 34), GREEN, "bud stem");
        }
        for (variant, petal) in [(3, WHITE), (4, PINK)] {
            assert_eq!(sample(variant, 20, 20), YELLOW, "flower centre");
            for (x, y) in [(20, 11), (27, 17), (24, 26), (15, 26), (12, 17)] {
                assert_eq!(sample(variant, x, y), petal, "petal at ({x}, {y})");
            }
        }
        for (first, second) in [(1, 2), (3, 4)] {
            for y in 0..40 {
                for x in 0..40 {
                    assert_eq!(sample(first, x, y)[3], sample(second, x, y)[3]);
                }
            }
        }

        let material = layout.materials.iter().position(|material| material.name == NAME).expect("maturity atlas material");
        let maps = &layout.materials[material].texture_maps;
        assert_eq!(maps.len(), 1);
        assert_eq!(layout.textures[maps[0].index as usize], NAME);
        for i in 0..panes::BUFF_OVERLAY_PICTURES {
            let name = panes::name_of(panes::IDX_BUFF_OVERLAY_PICTURE + i);
            let pane = layout.find_pane(name.as_str()).unwrap();
            let picture = pane.picture.as_ref().unwrap();
            assert_eq!(usize::from(picture.material_index) == material, (43..46).contains(&i), "{name:?}");
            if (43..46).contains(&i) {
                assert!(!pane.visible());
                assert!(picture.vertex_colors.iter().all(|c| [c.r, c.g, c.b, c.a] == [255; 4]));
                assert_eq!(picture.tex_coords.len(), 1);
                let uv = &picture.tex_coords[0];
                let xy = |v: nx_layout_toolbox::bflyt::Vec2| [v.x, v.y];
                assert_eq!(
                    [xy(uv.top_left), xy(uv.top_right), xy(uv.bottom_left), xy(uv.bottom_right)],
                    [[1.0 / 128.0, 1.0 / 128.0], [41.0 / 128.0, 1.0 / 128.0],
                     [1.0 / 128.0, 41.0 / 128.0], [41.0 / 128.0, 41.0 / 128.0]],
                );
            }
        }
    }

    /// Both glyphs land in a round-tripped archive under the names rr-6 binds, and the opaque texels are white.
    #[test]
    fn save_and_repeat_land_in_the_built_archive() {
        let stock_dir = std::env::var("UI_STOCK_FIXTURE").unwrap_or_else(|_| {
            "/home/intpa/smash-training-lobby/pkg5-scratch/stock".to_string()
        });
        let stock_path = std::path::Path::new(&stock_dir).join("info_training.arc");
        let stock = std::fs::read(&stock_path).unwrap_or_else(|error| panic!("read {}: {error}", stock_path.display()));
        let mut arc = read_arc(&stock).unwrap();
        let textures = arc.position("timg/__Combined.bntx").unwrap();
        let layout_at = arc.position(BFLYT_MEMBER).unwrap();
        let mut bntx = read_bntx(&arc.files[textures].data).unwrap();
        let before: Vec<u32> = bntx.textures.iter().map(|texture| texture.name_string_index).collect();
        for index in before {
            let name = &bntx.strings[index as usize];
            let low = name.to_ascii_lowercase();
            for word in ["save", "floppy", "loop", "repeat"] {
                assert!(!low.contains(word), "stock texture {name} already matches the {word}; do not import over it");
            }
        }
        import_recording_icons(&mut bntx).unwrap();
        let mut layout = read_bflyt(&arc.files[layout_at].data).unwrap();
        let template = layout.find_pane(RECT_TEMPLATE).unwrap().picture.as_ref().unwrap().material_index;
        let template_colour = layout.materials[usize::from(template)].white_color;
        add_recording_icon_materials(&mut layout, false).unwrap();
        arc.files[textures].data = write_bntx(&bntx).unwrap();
        arc.files[layout_at].data = write_bflyt(&layout).unwrap();
        let built = write_arc(&arc).unwrap();
        let arc = read_arc(&built).unwrap();
        let bntx = read_bntx(&arc.files[arc.position("timg/__Combined.bntx").unwrap()].data).unwrap();
        let layout = read_bflyt(&arc.files[arc.position(BFLYT_MEMBER).unwrap()].data).unwrap();
        for name in [SAVE_TEXTURE, REPEAT_TEXTURE] {
            let index = bntx.texture_index_by_name(name).unwrap_or_else(|| panic!("{name} missing from the archive"));
            let texture = &bntx.textures[index];
            assert_eq!(texture.format, TextureFormat::R8G8B8A8Unorm);
            assert_eq!((texture.width, texture.height), (64u32, 64u32));
            let image = decode_texture_image(&bntx, index, 0, 0, true).unwrap();
            let mut opaque = 0;
            let mut clear = 0;
            for pixel in image.rgba.chunks_exact(4) {
                if pixel[3] > 200 {
                    opaque += 1;
                    assert!(pixel[0] >= 240 && pixel[1] >= 240 && pixel[2] >= 240, "{name} baked a colour {pixel:?}");
                } else if pixel[3] < 8 {
                    clear += 1;
                }
            }
            assert!(opaque > 100, "{name} has no glyph");
            assert!(clear > 100, "{name} has no clear ground");
            assert!(layout.textures.iter().any(|texture| texture == name), "{name} is not a texture ref");
            let material = layout.materials.iter().find(|material| material.name == name).unwrap_or_else(|| panic!("{name} material missing"));
            assert_eq!(material.white_color, template_colour, "{name} material carries its own tint");
        }
        let licence = std::fs::read_to_string(recording_icon_dir().join("LICENSE-Apache-2.0.txt")).unwrap();
        assert!(licence.contains("Apache License"));
        assert!(licence.contains("Version 2.0"));
        let source = std::fs::read_to_string(recording_icon_dir().join("SOURCE.txt")).unwrap();
        assert!(source.contains("symbols/web/save/materialsymbolsoutlined/save_24px.svg"));
        assert!(source.contains("symbols/web/repeat/materialsymbolsoutlined/repeat_24px.svg"));
    }

    #[test]
    #[ignore = "requires operator-owned stock arcs in UI_STOCK_FIXTURE"]
    fn owned_text_style_preserves_stock_and_resolves_reordered_fonts() {
        let dir = std::env::var("UI_STOCK_FIXTURE").expect("set UI_STOCK_FIXTURE");
        for waiting in [false, true] {
            let kind = if waiting { "waiting" } else { "training" };
            let stock = std::fs::read(format!("{dir}/info_{kind}.arc")).unwrap();
            let arc = read_arc(&stock).unwrap();
            let member = arc.position(&format!("blyt/info_{kind}.bflyt")).unwrap();
            let mut layout = read_bflyt(&arc.files[member].data).unwrap();
            // Original failing control: the real waiting clone inherits green
            // mapping and half-scale even though nominal font size is correct.
            if waiting {
                let template = layout.find_pane("set_txt_status").unwrap();
                assert_eq!((template.scale.x,template.scale.y),(0.5,0.52));
                let material = &layout.materials[usize::from(template.text.as_ref().unwrap().material_index)];
                assert_eq!((material.white_color.r,material.white_color.g,material.white_color.b),(0,184,3));
            }
            let before = format!("{:?}", layout.root_pane);
            let materials = format!("{:?}", layout.materials);
            let stock_count = layout.materials.len();
            if waiting { add_waiting_text_material(&mut layout).unwrap(); }
            assert_eq!(before,format!("{:?}",layout.root_pane));
            assert_eq!(materials,format!("{:?}",&layout.materials[..stock_count]));
            // Move the qualified font to another index in this isolated fixture.
            let font = layout.fonts.iter().position(|f| f == TEXT_FONT).unwrap();
            layout.fonts.swap(0,font);
            let mut spec = panes::specs().into_iter().find(|s| matches!(s.kind,Kind::Text { .. })).unwrap();
            spec.parent = panes::Name::new("RootPane");
            add_pane(&mut layout,&spec,waiting).unwrap();
            let pane = layout.find_pane(spec.name.as_str()).unwrap();
            assert_eq!((pane.scale.x,pane.scale.y),(1.0,1.0));
            let text = pane.text.as_ref().unwrap();
            assert_eq!(text.font_index,0);
            assert_eq!(layout.fonts[usize::from(text.font_index)],TEXT_FONT);
            let material = &layout.materials[usize::from(text.material_index)];
            assert_eq!((material.white_color.r,material.white_color.g,material.white_color.b),(252,252,252));
            if waiting { assert_eq!(material.name,OWNED_TEXT_MATERIAL); }
            if waiting {
                let template = layout.find_pane("set_txt_status").unwrap().text.as_ref().unwrap();
                let stock = &layout.materials[usize::from(template.material_index)];
                assert_eq!(stock.flags_unknown, 0x0804_0200, "actual UI20 stock render-state word");
                let mut expected = stock.clone();
                expected.name = OWNED_TEXT_MATERIAL.into();
                expected.black_color = Color8 { r: 0, g: 0, b: 0, a: 0 };
                expected.white_color = Color8 { r: 252, g: 252, b: 252, a: 255 };
                assert_eq!(format!("{material:?}"), format!("{expected:?}"),
                    "all non-tint render state must survive cloning");
            }
            assert_eq!(materials,format!("{:?}",&layout.materials[..stock_count]));
            layout.fonts.clear();
            assert_eq!(add_pane(&mut layout,&spec,waiting),Err("qualified text font missing".into()));
        }
    }

    /// rc.13 E1 x1: every chip layer pane blends additively, as the game draws `P_CmnVector`, with the blend the stock
    /// cursor highlight's `_add` materials carry (Add, source alpha, one); Neutral's square keeps normal alpha.
    #[test]
    fn the_chip_layers_bind_the_stock_additive_blend() {
        let dir = std::env::var("UI_STOCK_FIXTURE").unwrap_or_else(|_| "/home/intpa/smash-training-lobby/pkg5-scratch/stock".into());
        let arc = read_arc(&std::fs::read(format!("{dir}/info_training.arc")).unwrap()).unwrap();
        let cursor = read_bflyt(&arc.files[arc.position("blyt/com_csr_lct0_01.bflyt").unwrap()].data).unwrap();
        let stock_add = cursor.materials.iter().find(|m| m.name.ends_with("_addLT")).and_then(|m| m.blend_mode.clone()).unwrap();
        assert_eq!((stock_add.blend_op, stock_add.src_factor, stock_add.dst_factor, stock_add.logic_op), (1, 4, 1, 0));
        let mut layout = read_bflyt(&arc.files[arc.position(BFLYT_MEMBER).unwrap()].data).unwrap();
        for spec in &layout_specs(false) {
            add_pane(&mut layout, spec, false).unwrap();
        }
        add_chip_blend(&mut layout, false).unwrap();
        let layout = read_bflyt(&write_bflyt(&layout).unwrap()).unwrap();
        let template = layout.find_pane(RECT_TEMPLATE).unwrap().picture.as_ref().unwrap().material_index;
        for k in 0..panes::CHIP_LAYERS {
            for i in 0..panes::CHIPS {
                let name = panes::name_of(panes::IDX_CHIP_NEEDLE + k * panes::CHIPS + i);
                let name = name.as_str();
                let index = layout.find_pane(name).unwrap().picture.as_ref().unwrap().material_index;
                let material = &layout.materials[usize::from(index)];
                if k == 0 && i == NEUTRAL_CHIP {
                    assert_eq!(index, template, "{name}: Neutral's square keeps normal alpha");
                } else {
                    assert_eq!(material.name, CHIP_ADD_MATERIAL);
                    assert_eq!(format!("{:?}", material.blend_mode), format!("{:?}", Some(stock_add.clone())), "{name}");
                }
            }
        }
    }

    /// `pane_table::BUILDER` names this builder's version and the pinned layout library revision.
    #[test]
    fn the_builder_identity_matches_the_manifest() {
        let manifest = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")).unwrap();
        let rev = manifest.split("rev = \"").nth(1).and_then(|s| s.split('"').next()).expect("pinned toolbox rev");
        assert_eq!(pane_table::BUILDER, format!("layout-builder {}; nx-layout-toolbox {rev}", env!("CARGO_PKG_VERSION")));
    }

    #[test]
    fn the_sha256_matches_the_standard_vectors() {
        let hex = |d: [u8; 32]| d.iter().map(|b| format!("{b:02x}")).collect::<String>();
        assert_eq!(hex(pane_table::sha256(b"")), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(hex(pane_table::sha256(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let two_blocks = b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
        assert_eq!(hex(pane_table::sha256(two_blocks)), "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1");
    }

    #[test]
    fn waiting_host_contains_every_panel_without_changing_internal_parents() {
        let training = layout_specs(false);
        let waiting = layout_specs(true);
        assert_eq!(training.len(), waiting.len());
        let under_all: Vec<_> = std::iter::once(panes::IDX_ORBS).chain(panes::IDX_EGG..panes::IDX_EGG + panes::EGG_PANES).map(panes::name_of).collect();
        let mut roots = 0;
        for (a, b) in training.iter().zip(&waiting) {
            assert_eq!(a.name, b.name);
            if a.parent == panes::Name::new("RootPane") && !under_all.contains(&a.name) {
                assert_eq!(b.parent, WAITING_PORT);
                roots += 1;
            } else {
                assert_eq!(a.parent, b.parent);
            }
        }
        assert_eq!(roots, 3, "menu, notices and frame strip");
        for root in [panes::IDX_MENU, panes::IDX_NOTICE, panes::IDX_IV] {
            assert_eq!(waiting[root].parent, WAITING_PORT);
        }
        assert_eq!(waiting[panes::IDX_ORBS].parent, panes::Name::new("RootPane"), "the orbs stay under RootPane, drawn first");
        for egg in panes::IDX_EGG..panes::IDX_EGG + panes::EGG_PANES {
            assert_eq!(waiting[egg].parent, panes::Name::new("RootPane"), "the practice games' pictures too");
        }
    }

    #[test]
    fn egg_pools_tile_the_egg_panes_and_bind_their_pictures() {
        let mut next = 0;
        for (first, count) in panes::EGG_POOLS {
            assert_eq!(first, next, "pools are contiguous, in EggPicture order");
            next += count;
        }
        assert_eq!(next, panes::EGG_PANES);
        assert_eq!(panes::COUNT, panes::IDX_EGG + panes::EGG_PANES, "the egg panes are the table's last");
        let names: Vec<_> = (0..panes::EGG_PANES).map(|k| panes::name_of(panes::IDX_EGG + k)).collect();
        assert_eq!([names[0].as_str(), names[29].as_str()], ["tr_egg_00", "tr_egg_29"]);
        assert_eq!([names[30].as_str(), names[31].as_str(), names[32].as_str()], ["tr_eggcr_00", "tr_eggcr_01", "tr_egg_cursor"]);
        let table = egg_pictures();
        for (pool, (first, count)) in panes::EGG_POOLS.into_iter().enumerate() {
            for k in first..first + count {
                assert_eq!(egg_picture_of(k), table[pool].0, "pane {k}");
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let result = match args.get(1).map(String::as_str) {
        Some("build") if args.len() == 4 => build(&args[2], &args[3], false),
        Some("build-waiting") if args.len() == 4 => build(&args[2], &args[3], true),
        Some("dump") if args.len() >= 4 => {
            let layout = read_bflyt(&std::fs::read(&args[2]).expect("read bflyt")).expect("parse");
            for name in &args[3..] {
                println!("{name}: {:#?}", layout.find_pane(name));
            }
            Ok(())
        }
        _ => Err("usage: layout-builder build|build-waiting <stock.arc> <out dir> | dump <bflyt> <pane>...".into()),
    };
    if let Err(message) = result {
        eprintln!("layout-builder: {message}");
        std::process::exit(1);
    }
}
