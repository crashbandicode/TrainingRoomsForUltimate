//! Exercise the production thumbnail owner against synthetic resource and pane handles.

use std::collections::BTreeMap;
use std::sync::Mutex;

use crate::model::frame::{Frame, View};
use crate::model::panes as p;
use crate::model::state::buff::{defs, BuffKind};
use crate::nn::ui2d::Picture;
use crate::runtime::ui::{thumbs, view::Panes};

static TEST: Mutex<()> = Mutex::new(());
static NATIVE: Mutex<Native> = Mutex::new(Native {
    requests: Vec::new(),
    released: Vec::new(),
    retired: Vec::new(),
    panes: BTreeMap::new(),
    pickel: None,
});

type Identity = (usize, usize);

struct Native {
    requests: Vec<u64>,
    released: Vec<texture::Texture>,
    retired: Vec<texture::Texture>,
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
        NATIVE.lock().unwrap().retired.push(texture);
        true
    }

    pub fn retired_waiting() -> usize { NATIVE.lock().unwrap().retired.len() }

    pub fn release_retired() {
        let retired = core::mem::take(&mut NATIVE.lock().unwrap().retired);
        for texture in retired { release(texture); }
    }

    pub fn binding(picture: &Picture) -> Option<Texture> {
        NATIVE.lock().unwrap().panes.get(&(&picture.pane as *const _ as usize)).copied()
    }
}

pub mod effect_texture {}

fn reset() {
    unsafe { thumbs::lose_layout() };
    let mut native = NATIVE.lock().unwrap();
    native.requests.clear();
    native.retired.clear();
    native.released.clear();
    native.panes.clear();
    native.pickel = None;
}

fn fixtures() -> (Vec<Picture>, Panes) {
    let mut tiles: Vec<Picture> = (0..p::TILES).map(|_| unsafe { core::mem::zeroed() }).collect();
    let mut panes = super::absent();
    for (i, tile) in tiles.iter_mut().enumerate() {
        panes.all[p::IDX_TILE + i] = &mut tile.pane;
    }
    (tiles, panes)
}

fn card(kind: BuffKind) -> Frame {
    let mut frame = Frame::new();
    frame.view = View::BuffCard;
    frame.tile_n[0] = kind as u16;
    frame.tile_count = defs(kind).len() as u8;
    frame
}

#[test]
fn olimar_preloads_once_shares_and_reclaims_spirits_on_immediate_reopen() {
    let _test = TEST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    reset();
    let (tiles, panes) = fixtures();
    // Card tile order: two outline rectangles, then the swatch in each column.
    const SWATCHES: [usize; 3] = [2, 9, 16];
    const RED: u64 = 0x36636992d9;
    let mut frame = card(BuffKind::Olimar);
    frame.tile_state[..3].copy_from_slice(&[1, 1, 0]);
    thumbs::note_frame(&frame);
    unsafe { thumbs::run(&panes) };
    let requests = NATIVE.lock().unwrap().requests.clone();
    assert_eq!(
        requests,
        [RED, 0x39a0d57098, 0x37c9eb24b1, 0x382c246941, 0x39208f39dc],
        "one file request per colour regardless of visible slot colours",
    );
    let red = texture::binding(&tiles[SWATCHES[0]]).expect("red spirit bound");
    assert_eq!(texture::binding(&tiles[SWATCHES[1]]), Some(red));
    assert_eq!(texture::binding(&tiles[SWATCHES[2]]), None);
    frame.tile_state[0] = 2;
    thumbs::note_frame(&frame);
    unsafe { thumbs::run(&panes) };
    assert_ne!(texture::binding(&tiles[SWATCHES[0]]), Some(red));
    assert_eq!(texture::binding(&tiles[SWATCHES[1]]), Some(red));

    thumbs::hide();
    unsafe { thumbs::run(&panes) };
    assert!(NATIVE.lock().unwrap().panes.is_empty());
    assert!(NATIVE.lock().unwrap().released.is_empty());
    thumbs::note_frame(&frame);
    unsafe { thumbs::run(&panes) };
    assert_eq!(NATIVE.lock().unwrap().requests.len(), 5);
    assert_eq!(texture::binding(&tiles[SWATCHES[1]]), Some(red));

    thumbs::hide();
    unsafe { thumbs::run(&panes) };
    texture::release_retired();
    assert_eq!(NATIVE.lock().unwrap().released.len(), 5);
}

#[test]
fn missing_or_replaced_steve_effects_refresh_an_unchanged_frame() {
    let _test = TEST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    reset();
    let (tiles, panes) = fixtures();
    const WOOD: usize = 7;
    let frame = card(BuffKind::Steve);
    thumbs::note_frame(&frame);
    NATIVE.lock().unwrap().pickel = Some((0x1000, 0x2000));
    assert!(unsafe { thumbs::run(&panes) }, "initial resident pictures change the bindings");
    let original = texture::binding(&tiles[WOOD]).expect("wood was bound");
    assert_eq!(NATIVE.lock().unwrap().panes.len(), 7);
    unsafe { panes.draw(&frame) };
    assert_eq!(tiles[WOOD].vertex_colors, [[255; 4]; 4]);
    assert_eq!(tiles[WOOD].pane.size_x, 2.0 * tiles[WOOD].pane.size_y);

    NATIVE.lock().unwrap().pickel = None;
    assert!(unsafe { thumbs::run(&panes) }, "loss of residency invalidates the unchanged frame");
    assert!(NATIVE.lock().unwrap().panes.is_empty());
    unsafe { panes.draw(&frame) };
    assert_ne!(tiles[WOOD].vertex_colors, [[255; 4]; 4]);
    assert_eq!(tiles[WOOD].pane.size_x, tiles[WOOD].pane.size_y);

    // Even a replaced particle resource under the same file requires new bindings.
    NATIVE.lock().unwrap().pickel = Some((0x1000, 0x3000));
    assert!(unsafe { thumbs::run(&panes) });
    assert_ne!(texture::binding(&tiles[WOOD]).expect("new wood bound"), original);
    assert_eq!(NATIVE.lock().unwrap().panes.len(), 7);
    assert!(!unsafe { thumbs::run(&panes) }, "unchanged residency leaves the bindings alone");
    thumbs::hide();
    unsafe { thumbs::run(&panes) };
    texture::release_retired();
    assert_eq!(NATIVE.lock().unwrap().released.len(), 14);
    assert!(NATIVE.lock().unwrap().requests.is_empty(), "material icons do not request files");
}
