//! The sole owner of the menu's tile texture overrides: stage thumbnails, roster stock icons,
//! and Steve's material icons. When a
//! stage page opens, each tile asks the game for its stage's own UI texture
//! (`ui/replace[_patch]/stage/stage_1/stage_1_<name>.bntx`, by path hash, through the game's loader,
//! which is the layer ARCropolis hooks: a stage mod's picture is what loads); when a roster page opens,
//! each tile asks for the fighter's own stock icon (the native key builder's `picture=2`
//! stock-icon set `chara_2`, the 64×64 flat head icon, at the fighter's default costume — the same
//! stock-icon art the fork's menu showed, operator decision 2026-11-03 amended 2026-11-04). Each texture binds
//! to the tile's picture pane once it is ready, and is unbound and
//! retired when the page changes or the menu closes — except a texture the new page wants at the same tile
//! (`facts::carry`): a role switch re-shows the same files, and re-requesting a hash whose previous texture
//! is still being released stalls the game's loader. A tile whose file is missing, refused or too slow
//! keeps its text tile.
//! The Steve card borrows resident particle views for its overlay panes. Opening or closing the
//! overlay leaves the roster's thumbnail page running.
//!
//! Runs on the UI job thread inside the layout tick (`tick::tick`), where `texture` requires its calls. Never allocates
//! (fixed slots, a stack path buffer). A layout destroyed or re-registered while textures are bound drops them without
//! touching the panes (`lose_layout`); textures still observe the same GPU retirement grace.

use std::sync::atomic::{AtomicBool, Ordering};

use hos_lock::Mutex;

use crate::model::buff_card;
use crate::model::frame::{Frame, View};
use crate::model::ui_texture::{self as facts, STEVE_MATERIALS};
use crate::model::{panes as p, stage_textures};
use crate::runtime::diag_log::diagnostic;
use crate::runtime::ui::effect_texture;
use crate::runtime::ui::texture::{self, Readiness, Texture};
use crate::runtime::ui::view::Panes;

/// Frames a requested texture may stay "loading" before its tile gives up and keeps the text (10 s at 60 fps).
pub const GIVE_UP_FRAMES: u32 = 600;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    None,
    Stage,
    Roster,
}

#[derive(Clone, Copy)]
enum Slot {
    Idle,
    Loading { texture: Texture, hash: u64, frames: u32 },
    Bound { texture: Texture, hash: u64 },
    /// No file, no texture or too slow: the text tile stays.
    Failed,
}

/// The hash of the file a slot holds, `None` when it holds nothing.
fn held(slot: &Slot) -> Option<u64> {
    match slot {
        Slot::Loading { hash, .. } | Slot::Bound { hash, .. } => Some(*hash),
        Slot::Idle | Slot::Failed => None,
    }
}

struct State {
    /// The tile numbers of the page showing (0 = All, n = catalog stage n - 1).
    want: [u16; p::TILES],
    count: usize,
    page: Page,
    loaded: Page,
    /// The page signature the slots were requested for (`u32::MAX` = none).
    requested: u32,
    sig: u32,
    slots: [Slot; p::TILES],
    steve: Steve,
}

struct Steve {
    /// Overlay pane slots, indexed by material.
    wanted: [Option<u8>; STEVE_MATERIALS],
    attached: [Option<u8>; STEVE_MATERIALS],
    textures: [Option<Texture>; STEVE_MATERIALS],
    pickel: Option<(usize, usize)>,
}

static STATE: Mutex<State> = Mutex::new(State {
    want: [u16::MAX; p::TILES],
    count: 0,
    page: Page::None,
    loaded: Page::None,
    requested: u32::MAX,
    sig: 0,
    slots: [Slot::Idle; p::TILES],
    steve: Steve {
        wanted: [None; STEVE_MATERIALS],
        attached: [None; STEVE_MATERIALS],
        textures: [None; STEVE_MATERIALS],
        pickel: None,
    },
});

/// One flag per grid pane: the roster has more than 64 tiles.
static GRID_BOUND: [AtomicBool; p::TILES] = [const { AtomicBool::new(false) }; p::TILES];
static MATERIAL_BOUND: [AtomicBool; p::BUFF_OVERLAY_PICTURES] =
    [const { AtomicBool::new(false) }; p::BUFF_OVERLAY_PICTURES];

/// One log line (the page-level events are once per page, counted as per-load, not steady-state, allocations).
fn log(args: core::fmt::Arguments<'_>) {
    crate::model::hook_stats::per_load(|| diagnostic(args));
}

/// Whether tile `i` shows a picture now.
pub fn is_bound(i: usize) -> bool {
    GRID_BOUND.get(i).is_some_and(|flag| flag.load(Ordering::Acquire))
}

/// Whether an overlay picture pane carries a resident Steve material.
pub fn material_bound(slot: usize) -> bool {
    MATERIAL_BOUND.get(slot).is_some_and(|flag| flag.load(Ordering::Acquire))
}

/// Record the texture overrides wanted by the frame the menu is about to draw.
pub fn note_frame(frame: &Frame) {
    let Some(mut s) = STATE.try_lock() else { return };
    s.page = match frame.view {
        View::Tiles if frame.tile_roster_grid => Page::Roster,
        View::Tiles if frame.tile_stage_grid => Page::Stage,
        _ => Page::None,
    };
    if matches!(s.page, Page::Stage | Page::Roster) {
        s.count = usize::from(frame.tile_count).min(p::TILES);
        s.sig = frame.tile_sig;
        s.want = frame.tile_n;
    }
    s.steve.wanted = [None; STEVE_MATERIALS];
    buff_card::pictures(frame, |slot, material| {
        s.steve.wanted[usize::from(material)] = Some(slot as u8);
    });
}

/// The menu is not showing: no thumbnails are wanted.
pub fn hide() {
    if let Some(mut s) = STATE.try_lock() {
        s.page = Page::None;
        s.steve.wanted = [None; STEVE_MATERIALS];
    }
}

fn stage_id(n: u16) -> Option<u32> {
    let display = usize::from(n.checked_sub(1)?);
    let index = crate::engine::stages::catalog::grid_stage_index(display)?;
    crate::engine::stages::catalog::STAGES.get(index).map(|(id, _)| *id)
}

/// The hash of the file tile `i`'s page wants: a roster tile asks for the fighter's stock icon, a stage tile for the
/// stage's UI texture; `None` for a text tile. Called with the page now showing (`note_frame` ran first).
unsafe fn wanted(s: &State, i: usize) -> Option<u64> {
    if s.page == Page::Roster {
        let word = s.want[i];
        (word != u16::MAX)
            .then(|| crate::runtime::roster::character_roster::menu_stock_icon_hash(
                u32::from(word & 0xff), u32::from(word >> 8)))
            .flatten()
    } else {
        let mut buffer = [0u8; 96];
        // rc.14: a tile after the catalog is a Stage Builder stage: the game's custom-stage icon.
        let custom = s.want[i] != u16::MAX && usize::from(s.want[i]) > crate::engine::stages::lobby_stages::STAGES.len();
        let len = if custom { stage_textures::custom_path_into(&mut buffer) } else {
            stage_id(s.want[i]).and_then(|id| stage_textures::path_into(id, &mut buffer))
        };
        len
            .and_then(|len| core::str::from_utf8(&buffer[..len]).ok())
            .map(texture::path_hash)
    }
}

/// One UI frame: ask for what the page needs, poll what is loading, bind what is ready, release what is no longer wanted, then
/// let the helper retire released textures. Returns whether the set of pictures on screen changed (the caller redraws).
///
/// # Safety
/// On the UI job thread, inside the Training layout's tick; `panes` are the resolved panes of that layout.
pub unsafe fn run(panes: &Panes) -> bool {
    let _scope = crate::runtime::alloc::HookScope::enter_hook(crate::runtime::alloc::HookId::MenuThumbs);
    let Some(mut s) = STATE.try_lock() else { return false };
    let mut changed = false;
    if s.loaded != s.page {
        changed |= release_grid(&mut s, Some(panes), false);
        s.loaded = s.page;
    }
    if matches!(s.page, Page::Stage | Page::Roster) {
        changed |= run_grid(&mut s, panes);
    }
    changed |= run_steve(&mut s.steve, panes);
    if changed {
        let bound = GRID_BOUND.iter().chain(&MATERIAL_BOUND).filter(|flag| flag.load(Ordering::Relaxed)).count();
        let loading = s.slots.iter().filter(|slot| matches!(slot, Slot::Loading { .. })).count();
        let failed = s.slots.iter().filter(|slot| matches!(slot, Slot::Failed)).count();
        log(format_args!("[Thumbs] bound={bound} loading={loading} failed={failed} retire_waiting={} allocations={}", texture::retired_waiting(), crate::runtime::alloc::hook_allocations()));
    }
    changed
}

unsafe fn run_grid(s: &mut State, panes: &Panes) -> bool {
    let mut changed = false;
    if s.sig != s.requested {
        changed |= release_grid(s, Some(panes), true);
        if texture::usable() {
            let keyed = request(s);
            let loading = s.slots.iter().take(s.count).filter(|slot| matches!(slot, Slot::Loading { .. })).count();
            log(format_args!("[Thumbs] page sig={:#x} tiles={} requested={loading} keyed={keyed}", s.sig, s.count));
        }
    }
    for (i, bound) in GRID_BOUND[..s.count].iter().enumerate() {
        let Some((t, hash)) = poll(&mut s.slots[i]) else { continue };
        let pane = panes.all[p::IDX_TILE + i];
        if !pane.is_null() && texture::bind(pane, &t) {
            s.slots[i] = Slot::Bound { texture: t, hash };
            bound.store(true, Ordering::Release);
            changed = true;
        } else {
            texture::release(t);
            s.slots[i] = Slot::Failed;
        }
    }
    changed
}

/// Ask for the textures of the page's tiles. A slot that already holds the file its tile wants (kept across the page
/// change by `release_grid`) is left alone and counted; the rest are requested.
unsafe fn request(s: &mut State) -> usize {
    s.requested = s.sig;
    let mut keyed = 0;
    for i in 0..s.count {
        if !matches!(s.slots[i], Slot::Idle | Slot::Failed) {
            keyed += 1;
            continue;
        }
        let slot = match wanted(s, i) {
            Some(hash) => {
                keyed += 1;
                texture::load(hash).map(|texture| Slot::Loading { texture, hash, frames: 0 })
            }
            None => None,
        };
        s.slots[i] = slot.unwrap_or(Slot::Failed);
    }
    keyed
}

/// Unbind what is bound (when the panes still exist) and retire every texture the slots hold — except one the page
/// now showing wants at the same tile (`facts::carry`): a role switch re-shows the same files, and a request for a
/// hash whose previous texture is still being released stalls the game's loader. True when a picture was on screen.
unsafe fn release_grid(s: &mut State, panes: Option<&Panes>, keep: bool) -> bool {
    let mut shown = false;
    for (i, bound) in GRID_BOUND.iter().enumerate() {
        let slot = core::mem::replace(&mut s.slots[i], Slot::Idle);
        let want = if keep && i < s.count { wanted(s, i) } else { None };
        match facts::carry(held(&slot), want) {
            facts::Carry::Keep => {
                s.slots[i] = slot;
                shown |= matches!(slot, Slot::Bound { .. });
            }
            facts::Carry::Request | facts::Carry::Idle => match slot {
                Slot::Bound { texture: t, hash: _ } => {
                    shown |= bound.swap(false, Ordering::AcqRel);
                    if let Some(panes) = panes {
                        let pane = panes.all[p::IDX_TILE + i];
                        if !pane.is_null() {
                            texture::unbind(pane);
                        }
                    }
                    if !texture::retire(t) {
                        texture::release(t);
                    }
                }
                Slot::Loading { texture: t, .. } => texture::release(t),
                Slot::Idle | Slot::Failed => {}
            },
        }
    }
    s.requested = u32::MAX;
    shown
}

/// Advance a file load. On readiness the caller must replace the loading slot.
unsafe fn poll(slot: &mut Slot) -> Option<(Texture, u64)> {
    let Slot::Loading { texture, hash, frames } = *slot else { return None };
    *slot = match texture.poll() {
        Readiness::Ready => return Some((texture, hash)),
        Readiness::Loading if frames >= GIVE_UP_FRAMES => {
            texture::release(texture);
            Slot::Failed
        }
        Readiness::Loading => Slot::Loading { texture, hash, frames: frames + 1 },
    };
    None
}

/// Reconcile the overlay independently of the roster and recheck residency on every UI tick.
unsafe fn run_steve(s: &mut Steve, panes: &Panes) -> bool {
    let identity = if s.wanted.iter().any(Option::is_some) {
        effect_texture::pickel_resource()
    } else {
        None
    };
    let mut changed = false;
    if identity != s.pickel {
        changed = release_steve(s, Some(panes));
        s.pickel = identity;
        let mut resolved = 0;
        let mut wrapped = 0;
        if let Some(identity) = identity {
            for (material, texture) in s.textures.iter_mut().enumerate() {
                *texture = effect_texture::material_view(identity, material as u8)
                    .and_then(|(view, width, height)| {
                        resolved += 1;
                        let texture = texture::load_resident(view, width, height);
                        wrapped += usize::from(texture.is_some());
                        texture
                    });
            }
        }
        if cfg!(feature = "diag") {
            log(format_args!("[Thumbs] Steve resource={identity:x?} resolved={resolved} wrapped={wrapped}"));
        }
    }
    if identity.is_some() {
        changed |= sync_steve_panes(s, panes);
    }
    changed
}

unsafe fn detach_material(panes: Option<&Panes>, slot: u8) {
    let slot = usize::from(slot);
    MATERIAL_BOUND[slot].store(false, Ordering::Release);
    if let Some(panes) = panes {
        texture::unbind(panes.all[p::IDX_BUFF_OVERLAY_PICTURE + slot]);
    }
}

unsafe fn sync_steve_panes(s: &mut Steve, panes: &Panes) -> bool {
    let mut changed = false;
    for (attached, wanted) in s.attached.iter_mut().zip(s.wanted) {
        if *attached != wanted {
            if let Some(slot) = attached.take() {
                detach_material(Some(panes), slot);
                changed = true;
            }
        }
    }
    for ((attached, wanted), texture) in s.attached.iter_mut().zip(s.wanted).zip(&s.textures) {
        let (Some(slot), Some(texture)) = (wanted.filter(|_| attached.is_none()), texture) else { continue };
        let pane = panes.all[p::IDX_BUFF_OVERLAY_PICTURE + usize::from(slot)];
        if !pane.is_null() && texture::bind(pane, texture) {
            MATERIAL_BOUND[usize::from(slot)].store(true, Ordering::Release);
            *attached = wanted;
            changed = true;
        }
    }
    changed
}

unsafe fn release_steve(s: &mut Steve, panes: Option<&Panes>) -> bool {
    let mut changed = false;
    for slot in s.attached.iter_mut().filter_map(Option::take) {
        detach_material(panes, slot);
        changed = true;
    }
    s.pickel = None;
    for texture in s.textures.iter_mut().filter_map(Option::take) {
        if !texture::retire(texture) {
            texture::release(texture);
        }
    }
    changed
}

/// The layout is gone or about to be registered again (panes destroyed or unresolved): drop every texture without touching a
/// pane, so nothing dangles.
///
/// # Safety
/// On the UI job thread.
pub unsafe fn lose_layout() {
    if let Some(mut s) = STATE.try_lock() {
        release_grid(&mut s, None, false);
        release_steve(&mut s.steve, None);
        s.loaded = Page::None;
    }
}
