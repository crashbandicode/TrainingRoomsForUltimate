//! Reads and writes of the game's `nn::ui2d` panes, through nnsdk's bindings (MIT, clean-room reverse
//! engineered; the pane structures are the library's). A pane is found by name in the pane tree; text
//! is written as UTF-16 straight into the text box's buffer; colours, visibility and positions are plain
//! field writes. Everything here runs on the UI job thread inside the layout tick.

use core::mem::offset_of;
use std::sync::atomic::{AtomicUsize, Ordering};

use skyline::nn::ui2d::{Pane, PaneFlag, PaneNode, Picture, TextBox};

/// The most panes a walk visits (a guard against a corrupted list).
const WALK_LIMIT: usize = 4096;

unsafe fn pane_of_node(node: *mut PaneNode) -> *mut Pane {
    (node as *mut u8).sub(offset_of!(Pane, link)) as *mut Pane
}

unsafe fn name_is(pane: *const Pane, name: &[u8]) -> bool {
    let raw = &(*pane).name;
    let mut i = 0;
    while i < raw.len() && raw[i] != 0 {
        if i >= name.len() || raw[i] != name[i] {
            return false;
        }
        i += 1;
    }
    i == name.len()
}

/// Read a known child in resource order, checking its identity without a recursive search.
/// The caller owns the same live child list as `find_child` for the duration of this call.
pub(super) unsafe fn child_at(parent: *mut Pane, index: usize, name: &[u8]) -> Option<*mut Pane> {
    let parent = parent.as_ref()?;
    let head = core::ptr::addr_of!(parent.children_list).cast_mut();
    let mut link = (*head).next;
    for i in 0..=index {
        if link.is_null() || link == head { break; }
        if i == index {
            let pane = pane_of_node(link);
            return name_is(pane, name).then_some(pane);
        }
        link = (*link).next;
    }
    None
}

/// The pane called `name` below `root` (depth first), or null.
/// # Safety
/// `root` may be null; otherwise it and every reachable child/list link must
/// remain aligned, initialized, readable live `Pane`/`PaneNode` objects for the
/// call, with links embedded at the binding's `Pane::link` offset. Run on the UI
/// job thread without concurrent tree mutation or destruction. The visit bound
/// does not validate pointers. A returned pane is borrowed from that same tree.
pub unsafe fn find(root: *mut Pane, name: &[u8]) -> *mut Pane {
    let mut budget = WALK_LIMIT;
    find_in(root, name, &mut budget)
}

/// Resolve a plugin container at its declared parent boundary. Stock parts may
/// contain thousands of descendants before our containers; they are not searched.
/// The same child-list ABI and corruption bound as `find` apply.
/// # Safety
/// `parent` may be null; otherwise it and its direct child list must remain
/// aligned, initialized, readable live binding objects for the call. Every link
/// must be embedded in a live `Pane` at `Pane::link`. Run on the UI job thread
/// without concurrent list mutation or destruction; the walk bound does not make
/// invalid links safe. Any result has only the parent tree's lifetime.
pub unsafe fn find_child(parent: *mut Pane, name: &[u8]) -> *mut Pane {
    if parent.is_null() {
        return core::ptr::null_mut();
    }
    let head = core::ptr::addr_of_mut!((*parent).children_list);
    let mut node = (*head).next;
    let mut budget = WALK_LIMIT;
    while !node.is_null() && node != head && budget > 0 {
        budget -= 1;
        let child = pane_of_node(node);
        if name_is(child, name) {
            return child;
        }
        node = (*node).next;
    }
    core::ptr::null_mut()
}

unsafe fn find_in(pane: *mut Pane, name: &[u8], budget: &mut usize) -> *mut Pane {
    if pane.is_null() || *budget == 0 {
        return core::ptr::null_mut();
    }
    *budget -= 1;
    if name_is(pane, name) {
        return pane;
    }
    let head = core::ptr::addr_of_mut!((*pane).children_list);
    let mut node = (*head).next;
    while !node.is_null() && node != head && *budget > 0 {
        let found = find_in(pane_of_node(node), name, budget);
        if !found.is_null() {
            return found;
        }
        node = (*node).next;
    }
    core::ptr::null_mut()
}

/// How many panes live below `pane` (itself included), for the diagnostics.
/// # Safety
/// `pane` may be null; otherwise it and all reachable child/list links must
/// remain aligned, initialized, readable live binding objects, with every link
/// embedded at `Pane::link`. Run on the UI job thread without concurrent tree
/// mutation or destruction. The visit bound does not validate pointers.
pub unsafe fn count(pane: *mut Pane) -> usize {
    let mut budget = WALK_LIMIT;
    let mut n = 0;
    count_in(pane, &mut budget, &mut n);
    n
}

unsafe fn count_in(pane: *mut Pane, budget: &mut usize, n: &mut usize) {
    if pane.is_null() || *budget == 0 {
        return;
    }
    *budget -= 1;
    *n += 1;
    let head = core::ptr::addr_of_mut!((*pane).children_list);
    let mut node = (*head).next;
    while !node.is_null() && node != head && *budget > 0 {
        count_in(pane_of_node(node), budget, n);
        node = (*node).next;
    }
}

/// # Safety
/// `pane` must be a non-null, aligned live `Pane` of the pinned binding, with
/// exclusive access to its flags on the UI job thread for the call.
pub unsafe fn visible(pane: *mut Pane) -> bool { (*pane).flags & (1 << PaneFlag::Visible as u8) != 0 }

/// # Safety
/// The current UI callback owns the live pane.
pub unsafe fn set_visible(pane: *mut Pane, visible: bool) {
    if !crate::runtime::scene::layout_write_admitted() { return; }
    (*pane).set_visible(visible);
}

/// # Safety
/// `pane` must be a non-null, aligned live `Pane` of the pinned binding, with
/// exclusive access to its alpha field on the UI job thread for the call.
pub unsafe fn set_alpha(pane: *mut Pane, alpha: u8) {
    if !crate::runtime::scene::layout_write_admitted() { return; }
    (*pane).alpha = alpha;
}

/// Move a pane (centre, relative to its parent) and mark its matrix stale.
/// # Safety
/// `pane` must be a non-null, aligned live `Pane` of the pinned binding, with
/// exclusive access to its position and flags on the UI job thread for the call.
pub unsafe fn set_pos(pane: *mut Pane, x: f32, y: f32) {
    if !crate::runtime::scene::layout_write_admitted() { return; }
    if (*pane).pos_x != x || (*pane).pos_y != y {
        (*pane).pos_x = x;
        (*pane).pos_y = y;
        (*pane).flags |= 1 << PaneFlag::IsGlobalMatrixDirty as u8;
    }
}

/// # Safety
/// `pane` must be a non-null, aligned live `Pane` of the pinned binding, with
/// exclusive access to its size and flags on the UI job thread for the call.
pub unsafe fn set_width(pane: *mut Pane, width: f32) {
    if !crate::runtime::scene::layout_write_admitted() { return; }
    if (*pane).size_x != width {
        (*pane).size_x = width;
        (*pane).flags |= 1 << PaneFlag::IsGlobalMatrixDirty as u8;
    }
}

/// # Safety
/// `pane` must be a non-null, aligned live `Pane` of the pinned binding, with
/// exclusive access to its size and flags on the UI job thread for the call.
pub unsafe fn set_height(pane: *mut Pane, height: f32) {
    if !crate::runtime::scene::layout_write_admitted() { return; }
    if (*pane).size_y != height {
        (*pane).size_y = height;
        (*pane).flags |= 1 << PaneFlag::IsGlobalMatrixDirty as u8;
    }
}

/// Scale a pane from its centre.
/// # Safety
/// The caller has exclusive UI-thread access to the live pane's transform.
pub unsafe fn set_scale(pane: *mut Pane, x: f32, y: f32) {
    if !crate::runtime::scene::layout_write_admitted() { return; }
    if (*pane).scale_x != x || (*pane).scale_y != y {
        (*pane).scale_x = x;
        (*pane).scale_y = y;
        (*pane).flags |= 1 << PaneFlag::IsGlobalMatrixDirty as u8;
    }
}

/// Turn a pane about its centre (degrees, counter-clockwise).
/// # Safety
/// `pane` must be a non-null, aligned live `Pane` of the pinned binding, with
/// exclusive access to its rotation and flags on the UI job thread for the call.
pub unsafe fn set_rot_z(pane: *mut Pane, degrees: f32) {
    if !crate::runtime::scene::layout_write_admitted() { return; }
    if (*pane).rot_z != degrees {
        (*pane).rot_z = degrees;
        (*pane).flags |= 1 << PaneFlag::IsGlobalMatrixDirty as u8;
    }
}

/// The four vertex colours of a picture pane.
/// # Safety
/// `pane` must be a non-null, aligned live `Picture`, not merely a base pane,
/// with the pinned binding's base layout and writable vertex colors. The UI job
/// thread must have exclusive access to the picture for the call.
pub unsafe fn set_rect_color(pane: *mut Pane, color: [u8; 4]) {
    if !crate::runtime::scene::layout_write_admitted() { return; }
    let picture = pane as *mut Picture;
    (*picture).vertex_colors = [color; 4];
}

/// # Safety
/// `pane` must be a non-null, aligned live `TextBox` with the pinned binding's
/// base layout and initialized capacity field, readable for the whole call on
/// the UI job thread without concurrent mutation or destruction.
pub unsafe fn text_capacity(pane: *mut Pane) -> usize {
    usize::from((*(pane as *mut TextBox)).text_buf_len)
}

/// Set a text box's text through the game's own pane text setter (it grows the buffer to fit, then sets the
/// text and marks the box for layout). Returns whether anything changed; the text is cut to `MAX_UNITS`.
/// # Safety
/// `pane` must be a non-null, aligned live UTF-16 `TextBox` with the pinned
/// binding's base layout and exclusive access on the UI job thread. If its
/// buffer is non-null and its length equals the clamped input length, that
/// buffer must be aligned and readable for that many initialized `u16` units.
/// Any installed nonzero setter must remain executable with the exact
/// `extern "C" fn(*mut Pane, *const u16, i32, u32)` ABI and synchronously copy
/// its input without retaining the staged stack pointer. It must accept this
/// live text box and keep its owned buffer/length fields valid after growth.
pub unsafe fn set_text(pane: *mut Pane, units: &[u16]) -> bool {
    if !crate::runtime::scene::layout_write_admitted() { return false; }
    let tb = pane as *mut TextBox;
    let len = units.len().min(MAX_UNITS);
    let buffer = (*tb).text_buf as *const u16;
    if !buffer.is_null() && usize::from((*tb).text_len) == len && core::slice::from_raw_parts(buffer, len) == &units[..len] {
        return false;
    }
    let setter = TEXT_SETTER.load(Ordering::Acquire);
    if setter == 0 {
        return false;
    }
    // A NUL-terminated copy on the stack: the setter copies it into the box's own buffer.
    let mut staged = [0u16; MAX_UNITS + 1];
    staged[..len].copy_from_slice(&units[..len]);
    let set: extern "C" fn(*mut Pane, *const u16, i32, u32) = core::mem::transmute::<usize, extern "C" fn(*mut Pane, *const u16, i32, u32)>(setter);
    if !crate::runtime::scene::layout_write_admitted() { return false; }
    set(pane, staged.as_ptr(), len as i32, 0);
    true
}

/// The text setter's address, set at install when its 64-byte guard passed.
pub fn set_text_setter(address: usize) {
    TEXT_SETTER.store(address, Ordering::Release);
}

/// Longest owned text body, including complete startup shortcut alternatives.
pub const MAX_UNITS: usize = crate::model::notify::BODY_MAX;
static TEXT_SETTER: AtomicUsize = AtomicUsize::new(0);
/// # Safety
/// `pane` must be a non-null, aligned live `TextBox`, not merely a base pane,
/// with the pinned binding's base layout. The UI job thread must have exclusive
/// access to its text colors and dirty bits for the call.
pub unsafe fn set_text_color(pane: *mut Pane, color: [u8; 4]) {
    if !crate::runtime::scene::layout_write_admitted() { return; }
    (*(pane as *mut TextBox)).set_color(color[0], color[1], color[2], color[3]);
}

/// # Safety
/// `pane` must be a non-null, aligned live `Pane` of the pinned binding,
/// readable for the whole call on the UI job thread without concurrent mutation
/// or destruction.
pub unsafe fn pos_y(pane: *const Pane) -> f32 {
    (*pane).pos_y
}

/// # Safety
/// `pane` must be a non-null, aligned live `Pane` of the pinned binding,
/// readable for the whole call on the UI job thread without concurrent mutation
/// or destruction.
pub unsafe fn pos_x(pane: *const Pane) -> f32 {
    (*pane).pos_x
}
