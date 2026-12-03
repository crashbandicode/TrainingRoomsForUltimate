//! Exercise the production thumbnail owner against synthetic resource and pane handles.

use std::collections::BTreeMap;
use std::sync::Mutex;

use crate::model::frame::{Frame, View};
use crate::model::panes as p;
use crate::model::state::buff::BuffKind;
use crate::model::ui_texture::{RetireQueue, RETIRE_DELAY_FRAMES, RETIRE_SLOTS};
use crate::nn::ui2d::Picture;
use crate::runtime::ui::{thumbs, view::Panes};

static TEST: Mutex<()> = Mutex::new(());
static NATIVE: Mutex<Native> = Mutex::new(Native {
    requests: Vec::new(),
    released: Vec::new(),
    retired: RetireQueue::new(RETIRE_DELAY_FRAMES),
    now: 0,
    panes: BTreeMap::new(),
    pickel: None,
});

type Identity = (usize, usize);

struct Native {
    requests: Vec<u64>,
    released: Vec<texture::Texture>,
    retired: RetireQueue<texture::Texture, RETIRE_SLOTS>,
    now: u64,
    panes: BTreeMap<usize, texture::Texture>,
    pickel: Option<Identity>,
}

pub mod texture {
    use super::{NATIVE, Picture};

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Texture(pub u64);

    pub enum Readiness {
        Ready,
        Loading,
    }

    impl Texture {
        pub fn poll(&self) -> Readiness {
            if self.0 == 0 { Readiness::Loading } else { Readiness::Ready }
        }
    }

    pub fn path_hash(_: &str) -> u64 { unreachable!("stage catalog shim is empty") }

    pub fn usable() -> bool { true }

    pub fn load(hash: u64) -> Option<Texture> {
        let mut native = NATIVE.lock().unwrap();
        native.requests.push(hash);
        Some(Texture(native.requests.len() as u64))
    }

    pub fn load_resident(view: usize, _: u16, _: u16) -> Option<Texture> {
        Some(Texture(view as u64))
    }

    pub fn bind(pane: *mut crate::nn::ui2d::Pane, texture: &Texture) -> bool {
        let previous = NATIVE.lock().unwrap().panes.insert(pane as usize, *texture);
        assert_eq!(previous, None, "the old override must be unbound first");
        true
    }

    pub fn unbind(pane: *mut crate::nn::ui2d::Pane) {
        assert!(NATIVE.lock().unwrap().panes.remove(&(pane as usize)).is_some());
    }

    pub fn release(texture: Texture) {
        let mut native = NATIVE.lock().unwrap();
        assert!(native.panes.values().all(|value| *value != texture));
        assert!(!native.released.contains(&texture), "double release");
        native.released.push(texture);
    }

    pub fn retire(texture: Texture) -> bool {
        let mut native = NATIVE.lock().unwrap();
        let now = native.now;
        native.retired.push(texture, now)
    }

    pub fn retired_waiting() -> usize { NATIVE.lock().unwrap().retired.len() }

    pub fn advance_frames(frames: u64) {
        NATIVE.lock().unwrap().now += frames;
        loop {
            let texture = {
                let mut native = NATIVE.lock().unwrap();
                let now = native.now;
                native.retired.pop_due(now)
            };
            let Some(texture) = texture else { return };
            release(texture);
        }
    }

    pub unsafe fn set_picture_uv(pane: *mut crate::nn::ui2d::Pane, quad: &[[f32; 2]; 4]) -> bool {
        if pane.is_null() {
            return false;
        }
        (*pane.cast::<Picture>()).uv = *quad;
        true
    }

    pub fn binding(picture: &Picture) -> Option<Texture> {
        NATIVE.lock().unwrap().panes.get(&(&picture.pane as *const _ as usize)).copied()
    }
}

pub mod effect_texture {
    use super::{Identity, NATIVE};

    pub fn pickel_resource() -> Option<Identity> { NATIVE.lock().unwrap().pickel }

    pub fn material_view(identity: Identity, index: u8) -> Option<(usize, u16, u16)> {
        assert_eq!(pickel_resource(), Some(identity));
        let width = if index == 1 { 32 } else { 16 };
        Some((identity.1 + usize::from(index), width, 16))
    }
}

fn reset() {
    unsafe { thumbs::lose_layout() };
    let mut native = NATIVE.lock().unwrap();
    native.requests.clear();
    native.retired = RetireQueue::new(RETIRE_DELAY_FRAMES);
    native.now = 0;
    native.released.clear();
    native.panes.clear();
    native.pickel = None;
}

fn fixtures() -> (Vec<Picture>, Vec<Picture>, Panes) {
    let mut tiles: Vec<Picture> = (0..p::TILES).map(|_| unsafe { core::mem::zeroed() }).collect();
    let mut overlay: Vec<Picture> = (0..p::BUFF_OVERLAY_PICTURES).map(|_| unsafe { core::mem::zeroed() }).collect();
    let mut panes = super::absent();
    for (i, tile) in tiles.iter_mut().enumerate() {
        panes.all[p::IDX_TILE + i] = &mut tile.pane;
    }
    for (i, picture) in overlay.iter_mut().enumerate() {
        panes.all[p::IDX_BUFF_OVERLAY_PICTURE + i] = &mut picture.pane;
    }
    (tiles, overlay, panes)
}

fn card(kind: BuffKind, codes: &[u8]) -> Frame {
    let mut frame = Frame::new();
    frame.view = View::Tiles;
    frame.set_buff_card(kind, codes, 0);
    frame
}

#[test]
fn olimar_card_uses_no_native_file_requests_or_texture_bindings() {
    let _test = TEST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    reset();
    let (_tiles, _overlay, panes) = fixtures();
    let frame = card(BuffKind::Olimar, &[1, 3, 0]);
    thumbs::note_frame(&frame);
    unsafe { thumbs::run(&panes) };
    let activity = {
        let native = NATIVE.lock().unwrap();
        (native.requests.len(), native.panes.len())
    };
    assert_eq!(
        activity,
        (0, 0),
        "Olimar swatches require neither native file requests nor texture bindings",
    );
}

fn roster() -> Frame {
    let mut frame = Frame::new();
    frame.view = View::Tiles;
    frame.tile_roster_grid = true;
    frame.tile_count = 2;
    frame.tile_n[..2].copy_from_slice(&[BuffKind::Steve as u16, 0]);
    frame.tile_sig = 1;
    frame
}

fn with_steve_card(mut frame: Frame) -> Frame {
    frame.set_buff_card(BuffKind::Steve, &[0; 11], 0);
    frame
}

#[test]
fn opening_closing_and_reopening_a_buff_card_keeps_the_roster_bound() {
    let _test = TEST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    reset();
    let (tiles, overlay, panes) = fixtures();
    let roster = roster();
    let card = with_steve_card(roster);

    thumbs::note_frame(&roster);
    unsafe { thumbs::run(&panes) };
    let roster_binding = [texture::binding(&tiles[0]), texture::binding(&tiles[1])];
    assert!(roster_binding.iter().all(Option::is_some));

    for frame in [&card, &roster, &card, &roster] {
        thumbs::note_frame(frame);
        unsafe { thumbs::run(&panes) };
        assert_eq!(
            [texture::binding(&tiles[0]), texture::binding(&tiles[1])],
            roster_binding,
            "the same roster textures stay bound throughout the card's lifetime",
        );
        assert!(overlay.iter().all(|pane| texture::binding(pane).is_none()));
        assert_eq!(texture::retired_waiting(), 0);
    }

    let requests = NATIVE.lock().unwrap().requests.clone();
    assert_eq!(requests, [BuffKind::Steve as u64, 0], "each roster file is requested once");
}

#[test]
fn first_steve_card_frame_binds_roster_and_materials_to_their_own_panes() {
    let _test = TEST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    reset();
    let (tiles, overlay, panes) = fixtures();
    let roster = roster();
    let card = with_steve_card(roster);

    NATIVE.lock().unwrap().pickel = Some((0x1000, 0x2000));
    thumbs::note_frame(&card);
    unsafe { thumbs::run(&panes) };

    let requests = NATIVE.lock().unwrap().requests.len();
    let roster_bindings = tiles[..2].iter().filter(|pane| texture::binding(pane).is_some()).count();
    let overlay_bindings = overlay.iter().filter(|pane| texture::binding(pane).is_some()).count();
    let other_grid_bindings = tiles[2..].iter().filter(|pane| texture::binding(pane).is_some()).count();
    assert_eq!(
        (requests, roster_bindings, overlay_bindings, other_grid_bindings),
        (2, 2, 7, 0),
        "the first card frame keeps both portrait requests and seven dedicated material panes",
    );

    assert!(thumbs::is_bound(0) && thumbs::is_bound(1));
    assert!(thumbs::material_bound(7), "Wood uses an overlay binding flag");
    assert!(!thumbs::is_bound(7), "Wood leaves the corresponding grid flag clear");

    thumbs::note_frame(&roster);
    assert!(unsafe { thumbs::run(&panes) }, "closing removes the material bindings");
    assert!(overlay.iter().all(|pane| texture::binding(pane).is_none()));
    assert!(!thumbs::material_bound(7));
    assert!(thumbs::is_bound(0) && thumbs::is_bound(1));
    assert_eq!(texture::retired_waiting(), 7, "only the overlay materials retire");
    NATIVE.lock().unwrap().pickel = Some((0x1000, 0x3000));
    assert!(!unsafe { thumbs::run(&panes) }, "a replacement cannot redraw a closed card");
    assert!(overlay.iter().all(|pane| texture::binding(pane).is_none()));
    let requests = NATIVE.lock().unwrap().requests.clone();
    assert_eq!(requests, [BuffKind::Steve as u64, 0]);
}

#[test]
fn missing_or_replaced_steve_effects_refresh_an_unchanged_frame() {
    let _test = TEST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    reset();
    let (_tiles, overlay, panes) = fixtures();
    const WOOD: usize = 7;
    let frame = card(BuffKind::Steve, &[0; 11]);
    thumbs::note_frame(&frame);
    NATIVE.lock().unwrap().pickel = Some((0x1000, 0x2000));
    assert!(unsafe { thumbs::run(&panes) }, "initial resident pictures change the bindings");
    let original = texture::binding(&overlay[WOOD]).expect("wood was bound");
    assert_eq!(NATIVE.lock().unwrap().panes.len(), 7);
    unsafe { panes.draw(&frame) };
    assert_eq!(overlay[WOOD].vertex_colors, [[255; 4]; 4]);
    assert_eq!(overlay[WOOD].pane.size_x, 2.0 * overlay[WOOD].pane.size_y);

    NATIVE.lock().unwrap().pickel = None;
    assert!(unsafe { thumbs::run(&panes) }, "loss of residency invalidates the unchanged frame");
    assert!(NATIVE.lock().unwrap().panes.is_empty());
    unsafe { panes.draw(&frame) };
    assert_ne!(overlay[WOOD].vertex_colors, [[255; 4]; 4]);
    assert_eq!(overlay[WOOD].pane.size_x, overlay[WOOD].pane.size_y);

    // Even a replaced particle resource under the same file requires new bindings.
    NATIVE.lock().unwrap().pickel = Some((0x1000, 0x3000));
    assert!(unsafe { thumbs::run(&panes) });
    let second = texture::binding(&overlay[WOOD]).expect("new wood bound");
    assert_ne!(second, original);
    assert_eq!(NATIVE.lock().unwrap().panes.len(), 7);

    NATIVE.lock().unwrap().pickel = Some((0x1000, 0x4000));
    assert!(unsafe { thumbs::run(&panes) }, "a replacement without a missing tick refreshes the panes");
    assert_ne!(texture::binding(&overlay[WOOD]).expect("replacement wood bound"), second);
    assert_eq!(NATIVE.lock().unwrap().panes.len(), 7);
    assert!(!unsafe { thumbs::run(&panes) }, "unchanged residency leaves the bindings alone");
    thumbs::hide();
    unsafe { thumbs::run(&panes) };
    texture::advance_frames(RETIRE_DELAY_FRAMES);
    assert_eq!(NATIVE.lock().unwrap().released.len(), 21);
    assert!(NATIVE.lock().unwrap().requests.is_empty(), "material icons do not request files");
}

#[test]
fn changing_shared_costume_requests_only_its_stock_portrait() {
    let _test = TEST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    reset();
    let (tiles, _overlay, panes) = fixtures();
    let mut frame = roster();
    frame.tile_n[0] = 0x2b;
    thumbs::note_frame(&frame);
    assert!(unsafe { thumbs::run(&panes) });
    let original = texture::binding(&tiles[0]);
    let neighbour = texture::binding(&tiles[1]);

    frame.tile_n[0] = 0x042b;
    frame.tile_sig += 1;
    thumbs::note_frame(&frame);
    assert!(unsafe { thumbs::run(&panes) });
    assert_ne!(texture::binding(&tiles[0]), original);
    assert_eq!(texture::binding(&tiles[1]), neighbour);
    let requests = NATIVE.lock().unwrap().requests.clone();
    assert_eq!(requests, [0x2b, 0, 0x0004_002b], "the resolver receives kind and costume independently");
}
