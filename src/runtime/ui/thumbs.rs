//! The sole owner of the menu's tile texture overrides: stage thumbnails, roster stock icons,
//! and Buffs card pictures. When a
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
//! keeps its text tile. The Olimar card shares one game-loaded spirit per colour across its panes.
//! The Steve card borrows resident particle views and drops its overrides when the source changes.
//!
//! Runs on the UI job thread inside the layout tick (`tick::tick`), where `texture` requires its calls. Never allocates
//! (fixed slots, a stack path buffer). A layout destroyed or re-registered while textures are bound drops them without
//! touching the panes (`lose_layout`); textures still observe the same GPU retirement grace.

use std::sync::atomic::{AtomicBool, Ordering};

use hos_lock::Mutex;

use crate::model::buff_card::{self, Picture};
use crate::model::frame::{Frame, View};
use crate::model::state::buff::BuffKind;
use crate::model::{panes as p, stage_textures, ui_texture as facts};
use crate::runtime::diag_log::diagnostic;
use crate::runtime::ui::effect_texture;
use crate::runtime::ui::texture::{self, Readiness, Texture};
use crate::runtime::ui::view::Panes;

/// Frames a requested texture may stay "loading" before its tile gives up and keeps the text (10 s at 60 fps).
pub const GIVE_UP_FRAMES: u32 = 600;

/// Stock 13.0.5 hash40 keys, ui/replace/spirits/spirits_1/spirits_1_<colour>_pikmin.bntx.
const SPIRITS: [u64; facts::SPIRIT_SLOTS] = [0x36636992d9, 0x39a0d57098, 0x37c9eb24b1, 0x382c246941, 0x39208f39dc];
const MATERIALS: usize = 7;
type CardPanes = [Option<(u8, Picture)>; MATERIALS];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    None,
    Stage,
    Roster,
    Olimar,
    Steve,
}

#[derive(Clone, Copy)]
enum Slot {
    Idle,
    Loading { texture: Texture, hash: u64, frames: u32 },
    Bound { texture: Texture, hash: u64 },
    /// A card picture ready to share across the panes that want it.
    Ready(Texture),
    /// No file, no texture or too slow: the text tile stays.
    Failed,
}

/// The hash of the file a slot holds, `None` when it holds nothing.
fn held(slot: &Slot) -> Option<u64> {
    match slot {
        Slot::Loading { hash, .. } | Slot::Bound { hash, .. } => Some(*hash),
        Slot::Idle | Slot::Ready(_) | Slot::Failed => None,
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
    pictures: CardPanes,
    attached: CardPanes,
    pickel: Option<(usize, usize)>,
    /// Owned once per grid pane or once per unique card picture.
    slots: [Slot; p::TILES],
}

static STATE: Mutex<State> = Mutex::new(State {
    want: [u16::MAX; p::TILES],
    count: 0,
    page: Page::None,
    loaded: Page::None,
    requested: u32::MAX,
    sig: 0,
    pictures: [None; MATERIALS],
    attached: [None; MATERIALS],
    pickel: None,
    slots: [Slot::Idle; p::TILES],
});

/// One flag per pane: the roster has more than 64 tiles.
static BOUND: [AtomicBool; p::TILES] = [const { AtomicBool::new(false) }; p::TILES];

/// One log line (the page-level events are once per page, counted as per-load, not steady-state, allocations).
fn log(args: core::fmt::Arguments<'_>) {
    crate::model::hook_stats::per_load(|| diagnostic(args));
}

/// Whether tile `i` shows a picture now.
pub fn is_bound(i: usize) -> bool {
    BOUND.get(i).is_some_and(|flag| flag.load(Ordering::Acquire))
}

/// Record the texture overrides wanted by the frame the menu is about to draw.
pub fn note_frame(frame: &Frame) {
    let Some(mut s) = STATE.try_lock() else { return };
    s.page = match frame.view {
        View::Tiles if frame.tile_roster_grid => Page::Roster,
        View::Tiles if frame.tile_stage_grid => Page::Stage,
        View::BuffCard if frame.tile_n[0] == BuffKind::Olimar as u16 => Page::Olimar,
        View::BuffCard if frame.tile_n[0] == BuffKind::Steve as u16 => Page::Steve,
        _ => Page::None,
    };
    match s.page {
        Page::Stage | Page::Roster => {
            s.count = usize::from(frame.tile_count).min(p::TILES);
            s.sig = frame.tile_sig;
            s.want = frame.tile_n;
        }
        Page::Olimar | Page::Steve => {
            s.pictures = [None; MATERIALS];
            let mut pictures = s.pictures.iter_mut();
            buff_card::pictures(frame, |tile, picture| {
                if let Some(slot) = pictures.next() {
                    *slot = Some((tile as u8, picture));
                }
            });
        }
        Page::None => {}
    }
}

/// The menu is not showing: no thumbnails are wanted.
pub fn hide() {
    if let Some(mut s) = STATE.try_lock() {
        s.page = Page::None;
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
        (s.want[i] != u16::MAX)
            .then(|| crate::runtime::roster::character_roster::menu_stock_icon_hash(u32::from(s.want[i])))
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
    let opening = s.loaded != s.page;
    let mut changed = false;
    if opening {
        changed |= release_all(&mut s, Some(panes));
        s.loaded = s.page;
    }
    changed |= match s.page {
        Page::Stage | Page::Roster => run_grid(&mut s, panes),
        Page::Olimar => run_olimar(&mut s, panes, opening),
        Page::Steve => run_steve(&mut s, panes, opening),
        Page::None => false,
    };
    if changed {
        let bound = BOUND.iter().filter(|flag| flag.load(Ordering::Relaxed)).count();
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
    for (i, bound) in BOUND[..s.count].iter().enumerate() {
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
/// change by `release_all`) is left alone and counted; the rest are requested.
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
    for (i, bound) in BOUND.iter().enumerate() {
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
                Slot::Idle | Slot::Ready(_) | Slot::Failed => {}
            },
        }
    }
    s.requested = u32::MAX;
    shown
}

/// Load each colour once per open, reclaiming any copy still in the GPU grace period.
unsafe fn run_olimar(s: &mut State, panes: &Panes, opening: bool) -> bool {
    let mut reclaimed = 0;
    let mut requested = 0;
    for (color, (slot, hash)) in s.slots.iter_mut().zip(SPIRITS).enumerate() {
        if opening {
            let texture = if let Some(texture) = texture::reclaim_spirit(color) {
                reclaimed += 1;
                Some(texture)
            } else {
                let texture = texture::load(hash);
                requested += usize::from(texture.is_some());
                texture
            };
            *slot = texture.map_or(Slot::Failed, |texture| Slot::Loading { texture, hash, frames: 0 });
        }
        if let Some((texture, _)) = poll(slot) {
            *slot = Slot::Ready(texture);
        }
    }
    if opening && cfg!(feature = "diag") {
        log(format_args!("[Thumbs] Olimar requested={requested} reclaimed={reclaimed}"));
    }
    sync_card_panes(s, panes)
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

/// Only borrow particle views from the resource still resident on this UI tick.
unsafe fn run_steve(s: &mut State, panes: &Panes, opening: bool) -> bool {
    let identity = effect_texture::pickel_resource();
    let mut changed = false;
    if opening || identity != s.pickel {
        changed = release_card(s, Some(panes));
        s.pickel = identity;
        let mut resolved = 0;
        let mut wrapped = 0;
        if let Some(identity) = identity {
            for (material, slot) in s.slots[..MATERIALS].iter_mut().enumerate() {
                *slot = effect_texture::material_view(identity, material as u8)
                    .and_then(|(view, width, height)| {
                        resolved += 1;
                        let texture = texture::load_resident(view, width, height);
                        wrapped += usize::from(texture.is_some());
                        texture
                    })
                    .map_or(Slot::Failed, Slot::Ready);
            }
        }
        if cfg!(feature = "diag") {
            log(format_args!("[Thumbs] Steve resource={identity:x?} resolved={resolved} wrapped={wrapped}"));
        }
    }
    sync_card_panes(s, panes) | changed
}

unsafe fn detach(panes: Option<&Panes>, tile: usize) {
    BOUND[tile].store(false, Ordering::Release);
    if let Some(panes) = panes {
        texture::unbind(panes.all[p::IDX_TILE + tile]);
    }
}

unsafe fn sync_card_panes(s: &mut State, panes: &Panes) -> bool {
    let mut changed = false;
    for (attached, wanted) in s.attached.iter_mut().zip(s.pictures) {
        if *attached != wanted {
            if let Some((tile, _)) = attached.take() {
                detach(Some(panes), usize::from(tile));
                changed = true;
            }
        }
    }
    for (attached, wanted) in s.attached.iter_mut().zip(s.pictures) {
        let Some((tile, picture)) = wanted.filter(|_| attached.is_none()) else { continue };
        let color = match picture {
            Picture::Pikmin(color) | Picture::Material(color) => usize::from(color),
        };
        let Slot::Ready(t) = s.slots[color] else { continue };
        let tile = usize::from(tile);
        let pane = panes.all[p::IDX_TILE + tile];
        if !pane.is_null() && texture::bind(pane, &t) {
            BOUND[tile].store(true, Ordering::Release);
            *attached = wanted;
            changed = true;
        }
    }
    changed
}

unsafe fn release_card(s: &mut State, panes: Option<&Panes>) -> bool {
    let mut changed = false;
    for (tile, _) in s.attached.into_iter().flatten() {
        detach(panes, usize::from(tile));
        changed = true;
    }
    s.attached = [None; MATERIALS];
    s.pickel = None;
    let spirit = s.loaded == Page::Olimar;
    let count = if spirit { SPIRITS.len() } else { MATERIALS };
    for (index, slot) in s.slots[..count].iter_mut().enumerate() {
        let texture = match core::mem::replace(slot, Slot::Idle) {
            Slot::Ready(t) | Slot::Loading { texture: t, .. } => t,
            _ => continue,
        };
        let queued = if spirit { texture::retire_spirit(index, texture) } else { texture::retire(texture) };
        if !queued {
            texture::release(texture);
        }
    }
    changed
}

unsafe fn release_all(s: &mut State, panes: Option<&Panes>) -> bool {
    match s.loaded {
        Page::Stage | Page::Roster => release_grid(s, panes, false),
        Page::Olimar | Page::Steve => release_card(s, panes),
        Page::None => false,
    }
}

/// The layout is gone or about to be registered again (panes destroyed or unresolved): drop every texture without touching a
/// pane, so nothing dangles.
///
/// # Safety
/// On the UI job thread.
pub unsafe fn lose_layout() {
    if let Some(mut s) = STATE.try_lock() {
        release_all(&mut s, None);
        s.loaded = Page::None;
    }
}
