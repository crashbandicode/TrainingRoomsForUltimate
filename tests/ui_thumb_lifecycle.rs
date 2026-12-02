//! Exercise the production thumbnail owner against synthetic resource and pane handles.

use std::collections::BTreeMap;
use std::sync::Mutex;

use crate::model::frame::{Frame, View};
use crate::model::panes as p;
use crate::model::state::buff::{defs, BuffKind};
use crate::model::ui_texture::{RetireQueue, RETIRE_DELAY_FRAMES, RETIRE_SLOTS, SPIRIT_SLOTS};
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
    retired: RetireQueue<texture::Texture, RETIRE_SLOTS, SPIRIT_SLOTS>,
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

    pub fn retire_spirit(color: usize, texture: Texture) -> bool {
        let mut native = NATIVE.lock().unwrap();
        let now = native.now;
        native.retired.park(color, texture, now)
    }

    pub fn reclaim_spirit(color: usize) -> Option<Texture> {
        NATIVE.lock().unwrap().retired.reclaim(color)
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
fn olimar_card_uses_no_native_file_requests_or_texture_bindings() {
    let _test = TEST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    reset();
    let (_tiles, panes) = fixtures();
    let mut frame = card(BuffKind::Olimar);
    frame.tile_state[..3].copy_from_slice(&[1, 3, 0]);
    thumbs::note_frame(&frame);
    unsafe { thumbs::run(&panes) };
    let native = NATIVE.lock().unwrap();
    assert_eq!(
        (native.requests.len(), native.panes.len()),
        (0, 0),
        "Olimar swatches require neither native file requests nor texture bindings",
    );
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
    texture::advance_frames(RETIRE_DELAY_FRAMES - 1);
    thumbs::note_frame(&frame);
    unsafe { thumbs::run(&panes) };
    assert_eq!(NATIVE.lock().unwrap().requests.len(), 5);
    assert_eq!(texture::binding(&tiles[SWATCHES[1]]), Some(red));

    thumbs::hide();
    unsafe { thumbs::run(&panes) };
    texture::advance_frames(RETIRE_DELAY_FRAMES - 1);
    assert!(NATIVE.lock().unwrap().released.is_empty(), "renewed GPU grace after the last close");
    texture::advance_frames(1);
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
    let second = texture::binding(&tiles[WOOD]).expect("new wood bound");
    assert_ne!(second, original);
    assert_eq!(NATIVE.lock().unwrap().panes.len(), 7);

    NATIVE.lock().unwrap().pickel = Some((0x1000, 0x4000));
    assert!(unsafe { thumbs::run(&panes) }, "a replacement without a missing tick refreshes the panes");
    assert_ne!(texture::binding(&tiles[WOOD]).expect("replacement wood bound"), second);
    assert_eq!(NATIVE.lock().unwrap().panes.len(), 7);
    assert!(!unsafe { thumbs::run(&panes) }, "unchanged residency leaves the bindings alone");
    thumbs::hide();
    unsafe { thumbs::run(&panes) };
    texture::advance_frames(RETIRE_DELAY_FRAMES);
    assert_eq!(NATIVE.lock().unwrap().released.len(), 21);
    assert!(NATIVE.lock().unwrap().requests.is_empty(), "material icons do not request files");
}
