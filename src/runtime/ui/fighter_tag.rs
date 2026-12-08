//! P1's rendered stock cursor. All pane pointers are borrowed from the live UI pass.
use skyline::nn::ui2d::{Layout, Pane, Parts};
use std::sync::atomic::{AtomicUsize, Ordering};
use super::{pane, registry};

const CURSOR: &[u8] = b"info_playercursor";
// Identity, never a pointer to dereference. Replace even on address reuse.
static CURSOR_ID: AtomicUsize = AtomicUsize::new(0);
pub(super) fn observe(layout: *mut Layout, name: &[u8]) {
    if name == CURSOR { CURSOR_ID.store(layout as usize, Ordering::Release); }
}

// 13.0.5 Parts constructor +0x5de34: loads the vtable symbol via GOT +0x52a4730,
// stores its address point (+16) and initializes layout at +0xe8. Its type getter
// at +0x5e010 returns the descriptor checked by the game's +0x379de90. Compare
// identity only: never invoke that getter or read a vtable supplied by a pane.
const PARTS_VPTR: usize = 0x4f3_f928;
#[cfg(target_os = "switch")]
const _: () = assert!(core::mem::offset_of!(Parts, layout) == 0xe8 && core::mem::offset_of!(Pane, global_matrix) == 0x70);

/// Called only by the regular Calculate pass, which keeps its holder vector stable from
/// +0x375eeec through +0x375efec. Registration callbacks do not own that vector.
pub(super) unsafe fn p1_bounds() -> Option<[f32; 4]> {
    let id = CURSOR_ID.load(Ordering::Acquire);
    if id == 0 { return None; }
    let live = registry::holders().iter().find_map(|&holder| registry::layout_of(holder).filter(|p| *p as usize == id))?;
    if registry::layout_name(live)? != CURSOR { return None; }
    bounds((*live).root_pane, (crate::runtime::game::text_base() + PARTS_VPTR) as u64)
}

unsafe fn shown(p: *mut Pane) -> bool {
    p.as_ref().is_some_and(|p| p.flags & 1 != 0 && p.alpha != 0 && p.global_alpha != 0)
}

/// Native storage is three affine rows of four floats (13.0.5 +0x379e030); include
/// all four transformed corners, including non-centred and reflected panes.
unsafe fn rect(p: *mut Pane) -> Option<[f32; 4]> {
    if !shown(p) { return None; }
    let p = &*p;
    let extent = |size: f32, anchor, sign| {
        let offset = match anchor { 0 => -0.5, 1 => if sign { 0.0 } else { -1.0 }, 2 => if sign { -1.0 } else { 0.0 }, _ => return None };
        (size.is_finite() && size > 0.0).then_some([size * offset, size * (offset + 1.0)])
    };
    let xs = extent(p.size_x, p.base_position & 3, true)?;
    let ys = extent(p.size_y, (p.base_position >> 2) & 3, false)?;
    let m = p.global_matrix.as_flattened();
    let mut r = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];
    for x in xs { for y in ys {
        let (u, v) = (m[0]*x + m[1]*y + m[3], m[4]*x + m[5]*y + m[7]);
        if !u.is_finite() || !v.is_finite() { return None; }
        r = [r[0].min(u), r[1].min(v), r[2].max(u), r[3].max(v)];
    }}
    (r[2] > r[0] && r[3] > r[1]).then_some(r)
}

pub(super) unsafe fn bounds(root: *mut Pane, parts_vptr: u64) -> Option<[f32; 4]> {
    // Follow names at their own parent boundary. Sibling order is not part of P1's identity.
    let canvas = pane::find_child(root, b"720p");
    let part = pane::find_child(canvas, b"set_cursor_p1");
    if ![root, canvas, part].into_iter().all(|p| shown(p)) || (*part).vtable != parts_vptr { return None; }
    let sub = (*part.cast::<Parts>()).layout.as_ref()?.root_pane;
    let on = pane::find_child(sub, b"cursor_onoff");
    let player = pane::find_child(on, b"player");
    if ![sub, on, player].into_iter().all(|p| shown(p)) { return None; }
    let child_rect = |parent, name: &[u8]| rect(pane::find_child(parent, name));
    let name = child_rect(player, b"set_txt_name");
    let mut r = name.or_else(|| child_rect(player, b"set_txt_num"))?;
    for other in [name.and_then(|_| child_rect(player, b"name_bg")), child_rect(on, b"cursor")].into_iter().flatten() {
        r = [r[0].min(other[0]), r[1].min(other[1]), r[2].max(other[2]), r[3].max(other[3])];
    }
    (r[0] < 960.0 && r[2] > -960.0 && r[1] < 540.0 && r[3] > -540.0).then_some(r)
}
