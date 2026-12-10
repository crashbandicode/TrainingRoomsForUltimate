//! Draws one menu frame into the layout's panes (SPEC-core-03 §4.2): text, colours, positions of the
//! highlight bars. Runs inside the layout tick, only when the worker published a new frame.

use skyline::nn::ui2d::Pane;

use crate::model::effect_chips::Placement;
use crate::model::egg_zone::{CropRect, CROP_RECTS};
use crate::model::frame::{DivWrite, Frame, Tone, View, POP_LINE_H, POP_PAD};
use crate::model::hud_row;
use crate::model::menu::options::DIRECTIONS;
use crate::model::menu::CHIP_POS;
use crate::model::screens::{TILE_GREYED, TILE_HIDDEN};
use crate::model::panes as p;
use crate::model::panes::{ACCENT, ACCENT_RING, BADGE_W, BADGE_X, BAND, CHIPS, CHIP_LAYERS, CHIP_SIZE, CONN_BOXES, CONN_BOX_H, CONN_INDENT, CONN_LEFT, CONN_LINES, CONN_RIGHT, CONN_STEM_X, CONN_TREE, CRUMB_Y, CURSOR_WHITE, GREEN_ROW, GROUPS, GROUP_X, HEAD_MARK_X, HEAD_SQ, HIGHLIGHT, IDX_BADGE, IDX_BADGE_NUM, IDX_BG, IDX_CHIP, IDX_CHIP_BADGE, IDX_CHIP_HI, IDX_CHIP_LABEL, IDX_CHIP_NEEDLE, IDX_CONN, IDX_CONN_BOX, IDX_CONN_DIV, IDX_CONN_HEAD, IDX_CONN_PILL, IDX_CONN_PILL_TEXT, IDX_CONN_TREE, IDX_CRUMB, IDX_CURSOR, IDX_DIVIDER, IDX_GREEN, IDX_GROUP_HI, IDX_HAIRLINE, IDX_HEAD_SQ, IDX_HELP, IDX_HINT, IDX_ITEM_ICON, IDX_OUTLINE, IDX_ROLE, IDX_ROLE_BG, IDX_ROLE_CAP, IDX_ROLE_HI, IDX_ROLE_KEY, IDX_ROW, IDX_ROW_HI, IDX_SEP, IDX_SUB, IDX_TAB_BOX, IDX_TAB_HI, IDX_TILE, IDX_TILE_BADGE, IDX_TILE_HI, IDX_TILE_LABEL, IDX_TILE_SOLO, IDX_TILE_STRIPE, IDX_TITLE, ITEM_ICONS, KIND_COMBO, KIND_MACRO, KIND_SEQUENCE, MENU_COUNT, PANEL_H, PANEL_W, PILL_H, POP_TAB_Y, ROLE_CAP, ROLE_CAP_X, ROLE_H, ROLE_TAB_W, ROLE_X, ROWS, ROW_FIRST_Y, ROW_H, ROW_LEFT, ROW_RIGHT, RULE, SUB_DROP, SUB_RISE, TAB_BOXES, TAB_BOX_W, TAB_H, TAB_Y, TEXT, TEXT_DIM, TEXT_OFF, TEXT_ON, TILES, VALUE_DROP};

use crate::runtime::ui::pane;
use crate::model::frame::Text;

/// The crop window's rectangles: the roster grid's stripes, flat rectangles that never take a texture.
const IDX_CROP: usize = IDX_TILE_STRIPE;
const BORDER_FIRST: usize = IDX_TILE_STRIPE + 44;
const _: () = assert!(CROP_RECTS <= 2 * TILES);
#[cfg(target_os = "switch")]
const TRACE_HITS: usize = crate::model::trace_hit::POST_SIM_HITS;
#[cfg(target_os = "switch")]
const TRACE_STEP_ICONS: usize = IDX_TILE_STRIPE + 32;
#[cfg(target_os = "switch")]
const _: () = assert!(3 * TRACE_HITS <= TILES);

#[cfg(target_os = "switch")]
fn trace_digit_panes(i: usize) -> [usize; 4] {
    [IDX_TILE_LABEL + i, IDX_TILE_LABEL + TRACE_HITS + i,
        IDX_TILE_LABEL + 2 * TRACE_HITS + i, IDX_TILE_BADGE + i]
}

#[cfg(any(test, target_os = "switch"))]
fn trace_digit_scale(centers: &[[f32; 2]], at: usize, radius: f32, digits: usize) -> f32 {
    let [x, y] = centers[at];
    let mut gap = f32::INFINITY;
    for (i, &[nx, ny]) in centers.iter().enumerate() {
        if i != at && nx.is_finite() && ny.is_finite() {
            gap = gap.min((nx - x).abs().max((ny - y).abs()));
        }
    }
    // The full-size outlined face occupies about 24 x 34 canvas units per digit.
    let width = 24.0 * digits.max(1) as f32;
    let inside = radius * 1.65 / width.max(34.0);
    inside.min(gap * 0.86 / width).clamp(0.25, 1.0)
}

#[cfg(any(test, target_os = "switch"))]
fn write_trace_source(text: &mut Text<64>, kind: i32, slot: u8) {
    use core::fmt::Write;
    let _ = match kind {
        ..0 => write!(text, " · Projectile {} slot {slot}", !kind),
        0x4000_0000.. => write!(text, " · Item {} slot {slot}", kind & 0x3fff_ffff),
        _ => write!(text, " · P1 body slot {slot}"),
    };
}

// Only the course crop uses these stripes. Both practice layouts construct
// them as hidden flat rectangles in the shared pane specification.
#[cfg(any(test, target_os = "switch"))]
pub(crate) const PATH_DOT_FIRST: usize = IDX_TILE_STRIPE + 48;
#[cfg(any(test, target_os = "switch"))]
pub(crate) const IMPACT_FIRST: usize = PATH_DOT_FIRST + crate::model::btt::PATH_DOTS;
#[cfg(any(test, target_os = "switch"))]
const _: () = assert!(IMPACT_FIRST + 4 * crate::model::btt::motion::MAX_MOVING_PATHS <= IDX_TILE_SOLO);

#[cfg(any(test, target_os = "switch"))]
pub(super) struct CoursePanes {
    pub(super) notice_bottom: Option<f32>,
    dots: usize,
    impacts: usize,
    lines: usize,
}

#[cfg(any(test, target_os = "switch"))]
impl CoursePanes {
    pub(super) const EMPTY: Self = Self { notice_bottom: None, dots: 0, impacts: 0, lines: 0 };

    #[cfg(all(feature = "diag", target_os = "switch"))]
    pub(super) fn visible_dots(&self) -> usize { self.dots }
}

/// The target pane and its annotations come from the same simulation or editor sample.
#[cfg(any(test, target_os = "switch"))]
#[derive(Clone, Copy)]
pub(crate) struct TargetHud {
    pub(crate) egg_cue: Option<(Text<64>, Option<[f32; 3]>)>,
    pub(crate) egg_tag: Option<[f32; 4]>,
    pub(crate) looks: [crate::model::eggs::Look; crate::model::btt::LOOKS],
    pub(crate) whole_slots: u32,
    pub(crate) numbers: [u32; crate::model::btt::MAX],
    pub(crate) moving: u32,
    pub(crate) numbered: u32,
    pub(crate) impacts: [[f32; 2]; crate::model::btt::motion::MAX_MOVING_PATHS],
    pub(crate) flashing: u8,
}

#[cfg(any(test, target_os = "switch"))]
impl TargetHud {
    pub(crate) const EMPTY: Self = Self {
        looks: [None; crate::model::btt::LOOKS],
        egg_cue: None,
        egg_tag: None,
        whole_slots: 0,
        numbers: [0; crate::model::btt::MAX],
        moving: 0,
        numbered: 0,
        impacts: [[0.0; 2]; crate::model::btt::motion::MAX_MOVING_PATHS],
        flashing: 0,
    };

    pub(crate) fn egg(number: Option<([f32; 2], u32)>, impact: Option<[f32; 2]>) -> Self {
        let mut hud = Self::EMPTY;
        if let Some((world, n)) = number {
            hud.looks[0] = Some((world, crate::model::panes::EGG_WHOLE));
            hud.whole_slots = 1;
            hud.numbered = 1;
            hud.numbers[0] = n;
        }
        if let Some(world) = impact {
            hud.flashing = 1;
            hud.impacts[0] = world;
        }
        hud
    }

    pub(crate) fn visible(&self) -> bool { self.moving | self.numbered != 0 || self.flashing != 0 }

    pub(crate) fn has_moving(&self) -> bool { self.moving != 0 }

    pub(crate) fn label(&self, slot: usize) -> Option<([f32; 2], bool, Option<u32>)> {
        let moving = self.moving & (1 << slot) != 0;
        let number = (self.numbered & (1 << slot) != 0).then_some(self.numbers[slot]);
        let bit = 1 << slot;
        if (!moving && number.is_none()) || self.whole_slots & bit == 0 { return None; }
        // Unbroken discs precede all bursts and the cursor, in placement-slot order.
        let picture = (self.whole_slots & (bit - 1)).count_ones() as usize;
        self.looks[picture].map(|(centre, _)| (centre, moving, number))
    }

    pub(crate) fn impacts(&self) -> impl Iterator<Item = [f32; 2]> + '_ {
        self.impacts.iter().copied().enumerate()
            .filter_map(|(i, point)| (self.flashing & (1 << i) != 0).then_some(point))
    }
}

#[cfg(any(test, target_os = "switch"))]
#[derive(Clone, Copy)]
pub(crate) struct PathHud {
    pub(crate) selected: Option<usize>,
    pub(crate) panel: Option<crate::model::btt::PathPanel>,
    pub(crate) vertices_left: Option<usize>,
    pub(crate) dots: [([f32; 2], bool); crate::model::btt::PATH_DOTS],
    pub(crate) count: usize,
}

#[cfg(any(test, target_os = "switch"))]
impl PathHud {
    pub(crate) fn dots(&self) -> &[([f32; 2], bool)] { &self.dots[..self.count] }
}

#[cfg(any(test, target_os = "switch"))]
fn label_overlaps(a: [f32; 3], b: [f32; 3]) -> bool {
    (a[0] - b[0]).abs() < (a[2] + b[2]) / 2.0 + 4.0 && (a[1] - b[1]).abs() < 38.0
}

#[cfg(any(test, target_os = "switch"))]
fn course_label_position([x, y]: [f32; 2], width: f32, occupied: &[[f32; 3]]) -> [f32; 3] {
    let x = x.clamp(-952.0 + width / 2.0, 952.0 - width / 2.0);
    let y = (y + 48.0).clamp(-510.0, 510.0);
    let free = |at| occupied.iter().all(|&other| !label_overlaps(at, other));
    let preferred = [x, y, width];
    if free(preferred) { return preferred; }
    // First keep the label over its own disc horizontally. A full column
    // falls back to the nearest free position in the canvas.
    for row in 1..=7 {
        let dy = 38.0 * row as f32;
        for at in [[x, y + dy, width], [x, y - dy, width]] {
            if at[1].abs() <= 510.0 && free(at) { return at; }
        }
    }
    [-750.0, -375.0, 0.0, 375.0, 750.0].into_iter()
        .flat_map(|x| (0..26).map(move |row| [x, -500.0 + 40.0 * row as f32, width]))
        .filter(|&at| free(at))
        .min_by(|a, b| {
            let distance = |at: &[f32; 3]| (at[0] - x).powi(2) + (at[1] - y).powi(2);
            distance(a).total_cmp(&distance(b))
        })
        .unwrap_or(preferred)
}

/// The quiz caption's backing height.
#[cfg(any(test, target_os = "switch"))]
const CUE_HEIGHT: f32 = 36.0;

/// The quiz caption's `[x, y, width]`: beside the native P1 tag `[left, bottom, right, top]` when the projected head
/// `pin` is known, else at the pin or at the egg (`egg` runs only without a pin).
#[cfg(any(test, target_os = "switch"))]
fn cue_rect(pin: Option<[f32; 2]>, egg: impl FnOnce() -> Option<[f32; 2]>, tag: Option<[f32; 4]>, width: f32) -> Option<[f32; 3]> {
    let point = pin.or_else(egg)?;
    Some(match (pin, tag) {
        (Some([_, head_y]), Some([left, bottom, right, top])) => {
            let x = (left + right) * 0.5;
            let half = CUE_HEIGHT * 0.5;
            let y = if (bottom + top) * 0.5 >= head_y { top + half } else { bottom - half };
            [x.clamp(-960.0 + width * 0.5, 960.0 - width * 0.5), y.clamp(-540.0 + half, 540.0 - half), width]
        }
        _ => course_label_position(point, width, &[]),
    })
}

/// A quiz caption a pass drew at the projected head, kept for the Less Lag late step (`tick::late_cue`).
#[cfg(any(test, target_os = "switch"))]
#[derive(Clone, Copy)]
pub(crate) struct PinnedCue {
    pin: [f32; 2],
    tag: Option<[f32; 4]>,
    width: f32,
}

#[cfg(any(test, target_os = "switch"))]
impl PinnedCue {
    /// The caption's place for the head projected late at `pin`. The native tag was laid out with the walk's pose, so
    /// it is taken where it stands moved by the head's move.
    pub(crate) fn moved(&self, pin: [f32; 2]) -> Option<[f32; 3]> {
        let [dx, dy] = [pin[0] - self.pin[0], pin[1] - self.pin[1]];
        let tag = self.tag.map(|[left, bottom, right, top]| [left + dx, bottom + dy, right + dx, top + dy]);
        cue_rect(Some(pin), || None, tag, self.width)
    }
}

/// The resolved panes of the menu in the layout now showing.
pub struct Panes {
    pub container: *mut Pane,
    pub all: [*mut Pane; MENU_COUNT],
}

// SAFETY: the pointers are only dereferenced on the UI job thread, inside the tick, while the layout lives.
unsafe impl Send for Panes {}

fn tone_color(tone: Tone) -> [u8; 4] {
    match tone {
        Tone::Normal => TEXT,
        Tone::Dim => TEXT_DIM,
        Tone::On => TEXT_ON,
        Tone::Off => TEXT_OFF,
    }
}

impl Panes {
    /// The zone editor is up with the menu closed: hide every menu pane, so the shown container draws only what
    /// `crop_draw` places.
    pub unsafe fn crop_enter(&self) {
        for i in 1..MENU_COUNT {
            self.hide(i);
        }
    }

    /// The editor closed or the menu shows again: every menu pane back to the visibility the pane table starts it
    /// with, which is what the menu's first full draw after a layout registration starts from. Nothing about the
    /// hidden panes is kept, so a layout resolved again while the editor is up loses nothing.
    pub unsafe fn crop_leave(&self) {
        for &rect in &self.all[BORDER_FIRST..BORDER_FIRST + 4] {
            if !rect.is_null() { pane::set_rot_z(rect, 0.0); }
        }
        for i in 1..MENU_COUNT {
            self.show(i, p::spec(i).visible);
        }
    }

    /// Borrow four flat menu stripes; the hitbox bands carry a translucent texture.
    pub(super) unsafe fn draw_border(&self, point: Option<[f32; 2]>) {
        let mut index = BORDER_FIRST;
        if let Some(point) = point {
            crate::model::hitbox_orbs::draw_edge_pointer(point, |[a, b], width, color| {
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                self.rect_at_linear(index, a[0].midpoint(b[0]), a[1].midpoint(b[1]), dx.hypot(dy), width, color);
                let rect = self.all[index];
                if !rect.is_null() { pane::set_rot_z(rect, dy.atan2(dx).to_degrees()); }
                index += 1;
            });
        }
        for i in index..BORDER_FIRST + 4 { self.hide(i); }
    }

    /// This tick's rectangles, back to front; an unused entry hides its pane.
    pub unsafe fn crop_draw(&self, rects: &[Option<CropRect>; CROP_RECTS]) {
        for (i, rect) in rects.iter().enumerate() {
            if let Some(CropRect { x, y, w, h, color }) = *rect {
                self.rect_at(IDX_CROP + i, x, y, w, h, color);
            } else {
                self.hide(IDX_CROP + i);
            }
        }
    }
}

/// The zone editor's crop window on the resolved panes: whether the menu's panes are hidden for it.
pub struct Crop {
    up: bool,
}

impl Crop {
    pub const fn new() -> Self {
        Self { up: false }
    }

    /// The layout's panes were resolved, for the first time or again: what the window hid comes back through the
    /// panes just resolved, whether they are the same panes (still hidden) or a new layout's (as the table starts
    /// them). A pass that still has the editor up enters again.
    pub unsafe fn resolved(&mut self, panes: Option<&Panes>) {
        if core::mem::take(&mut self.up) {
            if let Some(panes) = panes {
                panes.crop_leave();
            }
        }
    }

    /// One pass of the menu tick: enter when the editor is up with the menu closed and place this pass's rectangles;
    /// leave when it is not.
    pub unsafe fn pass(&mut self, panes: &Panes, editing: bool, rects: Option<&[Option<CropRect>; CROP_RECTS]>) {
        if !editing {
            if core::mem::take(&mut self.up) {
                panes.crop_leave();
            }
            return;
        }
        if !core::mem::replace(&mut self.up, true) {
            panes.crop_enter();
        }
        // A pass whose guide was not drawn keeps the rectangles of the pass before.
        if let Some(rects) = rects {
            panes.crop_draw(rects);
        }
    }
}

impl Panes {
    unsafe fn text(&self, index: usize, units: &[u16], color: [u8; 4]) {
        let pane = self.all[index];
        if pane.is_null() {
            return;
        }
        pane::set_text(pane, units);
        pane::set_text_color(pane, p::linear(color));
    }

    /// Position and width of a text pane (the row panes serve the list and the direction grid's panel).
    unsafe fn place(&self, index: usize, x: f32, y: f32, w: f32) {
        let pane = self.all[index];
        if !pane.is_null() {
            pane::set_pos(pane, x, y);
            pane::set_width(pane, w);
        }
    }

    unsafe fn at(&self, index: usize, x: f32, y: f32) {
        let pane = self.all[index];
        if !pane.is_null() {
            pane::set_pos(pane, x, y);
        }
    }

    unsafe fn show(&self, index: usize, shown: bool) {
        let pane = self.all[index];
        if !pane.is_null() {
            pane::set_visible(pane, shown);
        }
    }

    /// Write a frame.
    pub unsafe fn draw(&self, frame: &Frame) {
        // Tabs: the active one on the accent bar. In the r8 pop-up the title line ("Recording" and the role tabs) is on
        // top and the tabs sit under it.
        let tab_y = if frame.popup { POP_TAB_Y } else { TAB_Y };
        let slots = frame.tab_slots();
        for (i, slot) in slots.iter().enumerate() {
            let index = p::tab_index(i);
            let Some(crate::model::frame::TabSlot { left, width, active }) = *slot else {
                self.text(index, &[], TEXT_DIM);
                continue;
            };
            self.text(index, frame.tabs[i].units(), if active { TEXT } else { TEXT_DIM });
            self.at(index, left + TAB_BOX_W / 2.0, tab_y);
            if frame.tab_boxes {
                // r8: each page tab is an outlined box, the active one green on a lighter fill. `width` is an estimate
                // for a proportional font, so the box leaves more room after the text than before it.
                let (x, w, h) = (left + width / 2.0 + 8.0, width + 56.0, TAB_H - 8.0);
                if active {
                    self.rect_at(IDX_TAB_HI, x, tab_y, w, h, BAND);
                }
                if i < TAB_BOXES {
                    self.box_at(IDX_TAB_BOX + 4 * i, x, tab_y, w, h, if active { TEXT_ON } else { RULE });
                }
            } else if active {
                self.rect_at(IDX_TAB_HI, left + width / 2.0, tab_y, width + 36.0, TAB_H, ACCENT);
            }
        }
        // A frame with no active tab (the clip editor is drawn alone) leaves no box where the last frame's tab was.
        if !slots.iter().flatten().any(|slot| slot.active) {
            self.hide(IDX_TAB_HI);
        }
        for i in 0..TAB_BOXES {
            if !frame.tab_boxes || i >= usize::from(frame.tab_count) {
                for edge in 0..4 {
                    self.hide(IDX_TAB_BOX + 4 * i + edge);
                }
            }
        }
        self.text(IDX_TITLE, frame.title.units(), TEXT_DIM);
        let card = frame.buff_card().is_some();
        self.show(IDX_TITLE, frame.role_tab.is_none() || card);
        self.show(IDX_SEP, !frame.popup);
        self.show(IDX_CRUMB, true);
        self.text(IDX_CRUMB, frame.crumb.units(), TEXT);
        self.at(IDX_CRUMB, 0.0, if frame.popup { TAB_Y } else { CRUMB_Y });
        if !card { self.draw_role_tabs(frame, None); }

        // Groups.
        for i in 0..GROUPS {
            let active = i == usize::from(frame.group_active);
            if i < usize::from(frame.group_count) {
                self.text(p::group_index(i), frame.groups[i].units(), if active { TEXT } else { TEXT_DIM });
            } else {
                self.text(p::group_index(i), &[], TEXT_DIM);
            }
        }
        self.show(IDX_GROUP_HI, frame.group_count > 0);
        self.at(IDX_GROUP_HI, GROUP_X, p::group_y(usize::from(frame.group_active)));

        // The overrides screen keeps its situation line as the list's first row.
        let list = matches!(frame.view, View::List | View::Overrides | View::Clip);
        self.draw_chips(frame);
        self.draw_tiles(frame);
        self.draw_delay(frame);
        self.draw_overrides(frame);
        self.draw_clip(frame);
        // Rows; on the direction grid the same panes carry the "Selected (weight)" panel at the right of the chips.
        let panel = if frame.view == View::Chips { selected_panel(frame) } else { [None; ROWS] };
        // The r8 pop-up's list column (left of CONNECTIONS); the page keeps its own.
        // Both boxes sit inside the list's outline and cursor with a pad (`panes::ROW_PAD`), the same for every list.
        let ((label_x, label_w), (value_x, value_w)) = if frame.view == View::Clip {
            (p::CLIP_LABEL_BOX, p::CLIP_VALUE_BOX)
        } else {
            (p::row_label_box(frame.popup), p::row_value_box(frame.popup))
        };
        for (i, line) in panel.into_iter().enumerate() {
            let sub = list && i < usize::from(frame.row_count) && !frame.rows[i].sub.is_empty();
            if sub {
                // The name rises and its subline sits under it, both on the row's plate.
                self.label(IDX_SUB + i, frame.rows[i].sub.units(), label_x, p::row_y(i) - SUB_DROP, label_w, TEXT_DIM);
            } else {
                self.hide(IDX_SUB + i);
            }
            if list && i < usize::from(frame.row_count) {
                let row = &frame.rows[i];
                let rise = if sub { SUB_RISE } else { 0.0 };
                let y = if frame.view == View::Clip { p::CLIP_ROW_Y[i.min(1)] } else { p::row_y(i) };
                self.place(p::row_label_index(i), label_x, y + rise, label_w);
                self.place(p::row_value_index(i), value_x, y - VALUE_DROP + rise, value_w);
                self.text(p::row_label_index(i), row.label.units(), tone_color(row.label_tone));
                self.text(p::row_value_index(i), row.value.units(), tone_color(row.value_tone));
            } else if frame.view == View::Delay && i < 4 {
                // The delay popup's four text lines: the checklist header and count, the range header and value, and the
                // two handle labels under their handles.
                let line = &frame.rows[i];
                let (lx, lw, ly, vx, vw, vy) = delay_text_slot(i, frame);
                self.place(p::row_label_index(i), lx, ly, lw);
                self.place(p::row_value_index(i), vx, vy, vw);
                self.text(p::row_label_index(i), line.label.units(), tone_color(line.label_tone));
                self.text(p::row_value_index(i), line.value.units(), tone_color(line.value_tone));
            } else if let Some((name, weight, tone)) = line {
                self.place(p::row_label_index(i), PANEL_X + PANEL_NAME_W / 2.0, p::row_y(i), PANEL_NAME_W);
                self.place(p::row_value_index(i), PANEL_X + PANEL_NAME_W + PANEL_WEIGHT_W / 2.0, p::row_y(i) - VALUE_DROP, PANEL_WEIGHT_W);
                self.text(p::row_label_index(i), name.units(), tone_color(tone));
                self.text(p::row_value_index(i), weight.units(), tone_color(tone));
            } else {
                self.text(p::row_label_index(i), &[], TEXT);
                self.text(p::row_value_index(i), &[], TEXT);
            }
        }
        // A dialog's cursor spans its box, not the page's row width.
        let edge = |(bg, _, _): ([f32; 4], [f32; 2], f32)| (p::row_span(false).0, bg[0] + bg[2] / 2.0 - 27.0);
        let (left, right) = frame.dialog_box().filter(|_| !frame.popup).map_or(p::row_span(frame.popup), edge);
        match frame.focus.filter(|_| list) {
            Some(row) => {
                self.show(IDX_ROW_HI, true);
                self.at(IDX_ROW_HI, (left + right) / 2.0, p::row_y(usize::from(row)));
                let hi = self.all[IDX_ROW_HI];
                if !hi.is_null() {
                    pane::set_width(hi, right - left + 30.0);
                }
            }
            None => self.show(IDX_ROW_HI, false),
        }

        if frame.white_cursor {
            self.show(IDX_ROW_HI, false);
        }
        // The pop-up has no group column, so the page's divider would cut through its list.
        self.show(IDX_DIVIDER, !frame.popup);
        self.draw_chrome(frame);
        self.draw_connections(frame);
        self.text(IDX_HELP, frame.help[0].units(), TEXT);
        self.text(IDX_HELP + 1, frame.help[1].units(), TEXT);
        self.text(IDX_HINT, frame.hint.units(), TEXT_DIM);
        self.draw_marks(frame);
        let mut divider = frame.conn_div();
        self.draw_buff_card(frame, &mut divider);
        self.draw_conn_div(divider);
        self.draw_mashout_pop(frame);
        if frame.view == View::EggProgress { self.draw_egg_progress(frame); }
    }

    // draw_tiles/draw_roster_badges already hid every unused stripe and label. The next
    // ordinary frame restores those panes through the same paths, including on a filter change.
    unsafe fn draw_egg_progress(&self, f: &Frame) {
        use crate::model::egg_progress::{plot::{Plot, BARS}, CELLS};
        self.hide(IDX_DIVIDER);
        for i in 0..BARS {
            if let Some(a) = Plot::bar_area(f, i) { self.rect_at(IDX_TILE_STRIPE+i, a.x, a.y, a.w, a.h, TEXT_ON); }
        }
        for i in 0..CELLS {
            if f.tiles[i].is_empty() { continue; }
            let a = Plot::menu_cell(i);
            // Stripes may paint after the tile text. Keep the cell's rule below its value.
            self.rect_at(IDX_TILE_STRIPE+BARS+i, a.x, a.y-a.h/2., a.w, 3., RULE);
            self.label(IDX_TILE_LABEL+i, f.tiles[i].units(), a.x, a.y, a.w, TEXT);
        }
    }

    /// Green row plates, the hot outline, the hairline and the white cursor. Hidden until a recording screen asks.
    unsafe fn draw_chrome(&self, frame: &Frame) {
        for index in IDX_GREEN..IDX_ROW {
            self.show(index, false);
        }
        let (left, right) = p::row_span(frame.popup);
        for (i, on) in frame.green.iter().enumerate() {
            if *on {
                self.rect_at(IDX_GREEN + i, (left + right) / 2.0, p::row_y(i), right - left, ROW_H, GREEN_ROW);
            } else if frame.band[i] {
                // A pop-up section header's dark band (r8); a header row is never green.
                self.rect_at(IDX_GREEN + i, (left + right) / 2.0, p::row_y(i), right - left, ROW_H, BAND);
            }
        }
        self.draw_list_marks(frame);
        if let Some(slot) = frame.hairline {
            let y = p::row_y(usize::from(slot)) - ROW_H / 2.0;
            self.rect_at(IDX_HAIRLINE, (left + right) / 2.0, y, right - left, 2.0, RULE);
        }
        for (n, block) in frame.outline.iter().enumerate() {
            if let Some((first, count)) = *block {
                self.stroke(IDX_OUTLINE + n * 4, first, count, (left, right), TEXT_ON);
            }
        }
        if frame.white_cursor {
            if let Some(slot) = frame.focus {
                let x = left + p::CURSOR_BAR_X;
                self.rect_at(IDX_CURSOR, x, p::row_y(usize::from(slot)), p::CURSOR_BAR_W, ROW_H, CURSOR_WHITE);
                self.stroke(IDX_CURSOR + 1, slot, 1, (left, right), CURSOR_WHITE);
            }
        }
    }

    /// The pop-up's section-header squares (the kind's colour; SAVE STATES has its floppy instead) and the red order
    /// badges at a row's left edge (RECORDING-REDESIGN.md "How to read a list").
    unsafe fn draw_list_marks(&self, frame: &Frame) {
        use crate::model::recording_menu::FileTag;
        for index in IDX_HEAD_SQ..IDX_TAB_BOX {
            self.hide(index);
        }
        let headers = (0..ROWS).filter(|i| frame.band[*i]);
        for (section, slot) in headers.take(2).enumerate() {
            let color = match frame.head_tag[section] {
                Some(FileTag::Macro) => KIND_MACRO,
                Some(FileTag::Combo | FileTag::Drill) => KIND_COMBO,
                Some(FileTag::Sequence) => KIND_SEQUENCE,
                Some(FileTag::Save) | None => continue,
            };
            self.rect_at(IDX_HEAD_SQ + section, HEAD_MARK_X, p::row_y(slot), HEAD_SQ, HEAD_SQ, color);
        }
        for (n, badge) in frame.badges.iter().enumerate() {
            let Some((slot, number)) = *badge else { continue };
            let y = p::row_y(usize::from(slot));
            self.rect_at(IDX_BADGE + n, BADGE_X, y, BADGE_W, BADGE_W, ACCENT);
            let digits = [u16::from(b'0' + number / 10 % 10), u16::from(b'0' + number % 10)];
            let units = if number >= 10 { &digits[..] } else { &digits[1..] };
            self.label(IDX_BADGE_NUM + n, units, BADGE_X, y, BADGE_W + 8.0, TEXT);
        }
    }

    /// A box's four edges, `index` to `index + 3`.
    unsafe fn box_at(&self, index: usize, x: f32, y: f32, w: f32, h: f32, color: [u8; 4]) {
        let edge = 2.0;
        self.rect_at(index, x - w / 2.0 + edge / 2.0, y, edge, h, color);
        self.rect_at(index + 1, x + w / 2.0 - edge / 2.0, y, edge, h, color);
        self.rect_at(index + 2, x, y + h / 2.0 - edge / 2.0, w, edge, color);
        self.rect_at(index + 3, x, y - h / 2.0 + edge / 2.0, w, edge, color);
    }

    /// Role tabs: L/R in the pop-up, ZR on the page, no caps on a file screen.
    unsafe fn draw_role_tabs(&self, frame: &Frame, header: Option<(f32, f32, f32)>) {
        const NAMES: [&[u16]; 2] = [&[80, 108, 97, 121, 101, 114], &[67, 80, 85]];
        let Some(lit) = frame.role_tab.map(usize::from) else {
            for index in IDX_ROLE_BG..IDX_ROLE_KEY + 2 {
                self.hide(index);
            }
            return;
        };
        let (x, y, scale) = header.unwrap_or((0.0, TAB_Y, 1.0));
        let tab_x = |tab| if header.is_some() { x } else { p::role_tab_x(tab) };
        let width = if header.is_some() { 132.0 * scale } else { ROLE_TAB_W };
        if header.is_some() {
            self.hide(IDX_ROLE_BG);
        } else {
            self.rect_at(IDX_ROLE_BG, ROLE_X, y, 2.0 * ROLE_TAB_W + 8.0, ROLE_H + 8.0, HIGHLIGHT);
        }
        self.rect_at(IDX_ROLE_HI, tab_x(lit.min(1)), y, width, ROLE_H * scale, ACCENT);
        for (tab, (name, cap)) in NAMES.into_iter().zip(p::role_caps(frame.role_keys)).enumerate() {
            if header.is_some() && tab != lit {
                self.hide(IDX_ROLE + tab);
            } else {
                self.label(IDX_ROLE + tab, name, tab_x(tab), y, width, if tab == lit { TEXT } else { TEXT_DIM });
            }
            let cap_x = if header.is_some() { x + 120.0 * scale } else { ROLE_CAP_X[tab] };
            match cap {
                Some((key, w)) => {
                    self.rect_at(IDX_ROLE_CAP + tab, cap_x, y, w, ROLE_CAP * scale, RULE);
                    self.label(IDX_ROLE_KEY + tab, key, cap_x, y, w, TEXT_DIM);
                }
                None => {
                    self.hide(IDX_ROLE_CAP + tab);
                    self.hide(IDX_ROLE_KEY + tab);
                }
            }
        }
    }

    /// The r8 pop-up's CONNECTIONS column: the rule, the header, and the tree (`RECORDING-REDESIGN-r8-popup-*.png`): the
    /// row under the cursor in its kind box, the headings over the files joined to it, each of those in its own box
    /// with the stem's tick, and plain lines. Hidden on the page, which keeps them in the help lines.
    unsafe fn draw_connections(&self, frame: &Frame) {
        use crate::model::recording_menu::{ConnKind, FileTag};
        let shown = frame.popup && frame.view == View::List;
        let x = (CONN_LEFT + CONN_RIGHT) / 2.0;
        let w = CONN_RIGHT - CONN_LEFT;
        if shown && !frame.conn_head.is_empty() {
            self.label(IDX_CONN_HEAD, frame.conn_head.units(), x, ROW_FIRST_Y, w, TEXT_DIM);
        } else {
            self.hide(IDX_CONN_HEAD);
        }
        for index in IDX_CONN_BOX..IDX_ROLE_BG {
            self.hide(index);
        }
        let mut boxes = 0;
        let mut ticks = 0;
        let mut last_child = None;
        for i in 0..CONN_LINES {
            if !(shown && i < usize::from(frame.conn_count)) {
                self.hide(IDX_CONN + i);
                continue;
            }
            let y = p::conn_y(i);
            let units = frame.conn[i].units();
            let tone = tone_color(frame.conn_tone[i]);
            let (tag, child) = match frame.conn_kind[i] {
                ConnKind::Swatch(colour) => {
                    self.rect_at(IDX_CONN_BOX + i, CONN_LEFT + 12.0, y, 24.0, 24.0, colour);
                    // Checklist popups do not use chip labels; reuse their matching-size text panes.
                    // All meanings start at the same x coordinate.
                    let split = units.iter().position(|u| *u == 0x2014).map_or(0, |i| i + 2);
                    let (colour, meaning) = units.split_at(split);
                    let [(cx, cw), (mx, mw)] = crate::model::legend::swatch_columns(CONN_LEFT, CONN_RIGHT);
                    self.label(IDX_CHIP_LABEL + i, colour, cx + cw / 2.0, y, cw, tone);
                    self.label(IDX_CONN + i, meaning, mx + mw / 2.0, y, mw, tone);
                    continue;
                }
                ConnKind::Head(tag) => (Some(tag), false),
                ConnKind::Child(tag) => (Some(tag), true),
                ConnKind::Heading => {
                    let left = CONN_LEFT + CONN_INDENT;
                    self.label(IDX_CONN + i, units, (left + CONN_RIGHT) / 2.0, y, CONN_RIGHT - left, tone);
                    continue;
                }
                ConnKind::Detail | ConnKind::Link | ConnKind::LinkSub => {
                    self.label(IDX_CONN + i, units, x, y, w, tone);
                    continue;
                }
            };
            let (Some(tag), true) = (tag, boxes < CONN_BOXES) else {
                self.label(IDX_CONN + i, units, x, y, w, tone);
                continue;
            };
            let (pill, color): (&[u16], [u8; 4]) = match tag {
                FileTag::Save => (&[83, 65, 86, 69, 32, 83, 84, 65, 84, 69], [240, 150, 60, 255]),
                FileTag::Macro => (&[77, 65, 67, 82, 79], [92, 150, 240, 255]),
                FileTag::Combo => (&[67, 79, 77, 66, 79], [170, 120, 240, 255]),
                FileTag::Drill => (&[68, 82, 73, 76, 76], [170, 120, 240, 255]),
                FileTag::Sequence => (&[83, 69, 81, 85, 69, 78, 67, 69], [235, 105, 170, 255]),
            };
            let left = if child { CONN_LEFT + CONN_INDENT } else { CONN_LEFT };
            let edge = 2.0;
            self.box_at(IDX_CONN_BOX + 4 * boxes, (left + CONN_RIGHT) / 2.0, y, CONN_RIGHT - left, CONN_BOX_H, color);
            let pill_w = p::pill_w(pill.len());
            let pill_x = left + 8.0 + pill_w / 2.0;
            self.rect_at(IDX_CONN_PILL + boxes, pill_x, y, pill_w, PILL_H, color);
            self.label(IDX_CONN_PILL_TEXT + boxes, pill, pill_x, y, pill_w, [16, 16, 20, 255]);
            let name_left = pill_x + pill_w / 2.0 + 12.0;
            self.label(IDX_CONN + i, units, (name_left + CONN_RIGHT - 8.0) / 2.0, y, CONN_RIGHT - 8.0 - name_left, TEXT);
            boxes += 1;
            if child && ticks + 1 < CONN_TREE {
                ticks += 1;
                let tick_w = left - CONN_STEM_X;
                self.rect_at(IDX_CONN_TREE + ticks, CONN_STEM_X + tick_w / 2.0, y, tick_w, edge, color);
                last_child = Some(y);
            }
        }
        // The stem, from under the head box to the last joined file.
        if let Some(bottom) = last_child {
            let top = p::conn_y(0) - CONN_BOX_H / 2.0;
            self.rect_at(IDX_CONN_TREE, CONN_STEM_X, (top + bottom) / 2.0, 2.0, top - bottom, RULE);
        }
    }

    unsafe fn stroke(&self, index: usize, first: u8, count: u8, (left, right): (f32, f32), color: [u8; 4]) {
        let last = usize::from(first) + usize::from(count.saturating_sub(1));
        let top = p::row_y(usize::from(first)) + ROW_H / 2.0;
        let bottom = p::row_y(last) - ROW_H / 2.0;
        let y = (top + bottom) / 2.0;
        let h = (top - bottom).abs().max(ROW_H);
        let x = (left + right) / 2.0;
        let w = right - left;
        let edge = p::CHROME_EDGE;
        self.rect_at(index, left + edge / 2.0, y, edge, h, color);
        self.rect_at(index + 1, right - edge / 2.0, y, edge, h, color);
        self.rect_at(index + 2, x, top - edge / 2.0, w, edge, color);
        self.rect_at(index + 3, x, bottom + edge / 2.0, w, edge, color);
    }

    unsafe fn rect_at(&self, index: usize, x: f32, y: f32, w: f32, h: f32, color: [u8; 4]) {
        self.rect_at_linear(index, x, y, w, h, p::linear(color));
    }

    unsafe fn rect_at_linear(&self, index: usize, x: f32, y: f32, w: f32, h: f32, color: [u8; 4]) {
        let pane = self.all[index];
        if pane.is_null() {
            return;
        }
        pane::set_visible(pane, true);
        pane::set_pos(pane, x, y);
        pane::set_width(pane, w);
        pane::set_height(pane, h);
        pane::set_rect_color(pane, color);
    }

    /// Floppy and loop pictures, and the smaller pop-up background. Hidden marks stay hidden.
    unsafe fn draw_marks(&self, frame: &Frame) {
        // The floppies' panes run straight into the loops' (`IDX_LOOP` = `IDX_FLOPPY + FLOPPIES`), as their icons do.
        for (i, icon) in frame.icons.iter().enumerate() {
            let index = p::IDX_FLOPPY + i;
            self.show(index, icon.on);
            if icon.on {
                self.at(index, icon.x, icon.y);
                let pane = self.all[index];
                if !pane.is_null() {
                    pane::set_rect_color(pane, p::linear(icon.color));
                }
            }
        }
        // Dialogs take only the space they need (2026-11-17): a box around their content, and no page chrome around it.
        let dialog = frame.dialog_box();
        let chrome = dialog.is_none() || frame.popup;
        for index in (0..p::TABS).map(p::tab_index).chain((0..GROUPS).map(p::group_index)) {
            self.show(index, chrome);
        }
        // The page's fixed help rule (y −324, 1760 wide) would cross under a dialog's box: help follows the content.
        self.show(p::IDX_SEP_HELP, dialog.is_none());
        if !chrome {
            for index in [IDX_TAB_HI, IDX_TITLE, IDX_SEP, IDX_DIVIDER, IDX_GROUP_HI].into_iter().chain(IDX_TAB_BOX..IDX_TAB_BOX + 4 * TAB_BOXES) {
                self.hide(index);
            }
        }
        let ([x, y, w, h], help_y, hint_y) = dialog.unwrap_or(([0.0, 0.0, PANEL_W, PANEL_H], p::HELP_Y, p::HINT_Y));
        let help_w = p::HELP_W;
        self.place(IDX_HELP, p::HELP_X, help_y[0], help_w);
        self.place(IDX_HELP + 1, p::HELP_X, help_y[1], help_w);
        self.place(IDX_HINT, p::HELP_X, hint_y, help_w);
        self.rect_at(IDX_BG, x, y, w, h, p::PANEL);
    }
}

/// Where the "Selected (weight)" panel of the direction grids sits: right of the chips (they end at x = 480).
const PANEL_X: f32 = 520.0;
const PANEL_NAME_W: f32 = 240.0;
const PANEL_WEIGHT_W: f32 = 110.0;

type PanelLine = Option<(Text<24>, Text<8>, Tone)>;

/// The panel's lines (mockup 09): a header, then each chip with a weight in chip order, `xN` at the right;
/// "none selected" while the grid is empty.
fn selected_panel(frame: &Frame) -> [PanelLine; ROWS] {
    use core::fmt::Write;
    let mut lines: [PanelLine; ROWS] = [None; ROWS];
    let mut put = |at: usize, name: &str, weight: Option<u8>, tone: Tone| {
        if let Some(slot) = lines.get_mut(at) {
            let mut n = Text::<24>::new();
            let mut w = Text::<8>::new();
            let _ = n.write_str(name);
            if let Some(weight) = weight {
                let _ = write!(w, "x{weight}");
            }
            *slot = Some((n, w, tone));
        }
    };
    put(0, "Selected (weight)", None, Tone::Normal);
    let mut next = 1;
    for (i, weight) in frame.chip_weights.iter().enumerate().take(CHIPS) {
        if *weight != 0 {
            put(next, DIRECTIONS[i], Some(*weight), Tone::On);
            next += 1;
        }
    }
    if next == 1 {
        put(1, "none selected", None, Tone::Dim);
    }
    lines
}
/// Where a chip's pointer stub sits and how far it is turned: the direction each chip stands for, in degrees
/// (counter-clockwise from the right; In / Out are the screen's left / right here, the menu mirrors them
/// with the opponent), `None` for Neutral, which has no pointer.
const CHIP_ANGLE: [Option<f32>; 11] = [
    Some(0.0),
    Some(45.0),
    Some(90.0),
    Some(135.0),
    Some(180.0),
    Some(225.0),
    Some(270.0),
    Some(315.0),
    None,
    Some(180.0),
    Some(0.0),
];

impl Panes {
    unsafe fn hide(&self, index: usize) {
        self.show(index, false);
    }

    unsafe fn label(&self, index: usize, units: &[u16], x: f32, y: f32, w: f32, color: [u8; 4]) {
        let pane = self.all[index];
        if pane.is_null() {
            return;
        }
        pane::set_visible(pane, true);
        pane::set_pos(pane, x, y);
        pane::set_width(pane, w);
        pane::set_text(pane, units);
        pane::set_text_color(pane, p::linear(color));
    }

    unsafe fn draw_chips(&self, frame: &Frame) {
        let shown = frame.view == View::Chips;
        for i in 0..CHIPS {
            let layers = (0..CHIP_LAYERS).map(move |k| IDX_CHIP_NEEDLE + k * CHIPS + i);
            if !shown {
                for index in [IDX_CHIP, IDX_CHIP_LABEL, IDX_CHIP_BADGE].map(|base| base + i).into_iter().chain(layers) {
                    self.hide(index);
                }
                continue;
            }
            let (col, row) = CHIP_POS[i];
            let (x, y) = p::chip_xy(col, row);
            let weight = frame.chip_weights[i];
            let tile = if weight != 0 { [58, 66, 84, 255] } else { HIGHLIGHT };
            self.rect_at(IDX_CHIP + i, x, y, CHIP_SIZE, CHIP_SIZE, tile);
            // DI / SDI: each layer's pointer carries one of the game's own effect textures (`chips`), turned to the chip's
            // direction; without a texture the first layer draws the arrow (Neutral: the square) and the others hide.
            for (k, needle) in layers.enumerate() {
                let layer = if i == crate::runtime::ui::chips::NEUTRAL { None } else { crate::runtime::ui::chips::layer(k) };
                let (at, tint) = match (CHIP_ANGLE[i], layer) {
                    (Some(angle), Some(layer)) => crate::model::effect_chips::look(layer, angle, x, y, CHIP_SIZE, weight != 0),
                    _ if k > 0 => {
                        self.hide(needle);
                        continue;
                    }
                    (Some(angle), None) => {
                        let (dx, dy) = (angle.to_radians().cos(), angle.to_radians().sin());
                        let at = Placement { x: x + dx * 34.0, y: y + 12.0 + dy * 34.0, w: 12.0, h: 52.0, rot: angle - 90.0 };
                        (at, if weight != 0 { TEXT } else { TEXT_DIM })
                    }
                    (None, _) => (Placement { x, y: y + 12.0, w: 30.0, h: 30.0, rot: 0.0 }, if weight != 0 { TEXT } else { TEXT_DIM }),
                };
                self.rect_at(needle, at.x, at.y, at.w, at.h, tint);
                pane::set_rot_z(self.all[needle], at.rot);
            }
            let mut name = Text::<16>::new();
            let _ = core::fmt::Write::write_str(&mut name, DIRECTIONS[i]);
            self.label(IDX_CHIP_LABEL + i, name.units(), x, y - 70.0, CHIP_SIZE, if weight != 0 { TEXT } else { TEXT_DIM });
            if weight != 0 {
                let mut badge = Text::<4>::new();
                let _ = core::fmt::Write::write_fmt(&mut badge, format_args!("x{weight}"));
                self.label(IDX_CHIP_BADGE + i, badge.units(), x + 60.0, y + 66.0, 60.0, TEXT_ON);
            } else {
                self.hide(IDX_CHIP_BADGE + i);
            }
        }
        if shown {
            let (col, row) = CHIP_POS[usize::from(frame.chip_focus).min(CHIPS - 1)];
            let (x, y) = p::chip_xy(col, row);
            // The ring sits behind the tiles: it is a larger rectangle at the same place.
            self.rect_at(IDX_CHIP_HI, x, y, CHIP_SIZE + 16.0, CHIP_SIZE + 16.0, ACCENT);
        } else {
            self.hide(IDX_CHIP_HI);
        }
    }

    unsafe fn draw_tiles(&self, frame: &Frame) {
        // One archive-owned picture per item, shared across all three handheld pages.
        for i in 0..ITEM_ICONS {
            self.hide(IDX_ITEM_ICON + i);
        }
        let shown = frame.view == View::Tiles;
        let (cell_w, cell_h) = frame.tile_cell();
        let centre = |i: usize| frame.tile_centre(i);
        let plate = crate::model::buff_card::plate(frame);
        let covered = |i: usize| plate.is_some_and(|under| under.holds(centre(i)));
        for i in 0..TILES {
            if !shown || i >= usize::from(frame.tile_count) || frame.tile_state[i] == TILE_HIDDEN || covered(i) {
                self.hide(IDX_TILE + i);
                self.hide(IDX_TILE_LABEL + i);
                continue;
            }
            let (x, y) = centre(i);
            if frame.tile_item_grid && usize::from(frame.tile_n[i]) < ITEM_ICONS {
                self.rect_at(IDX_TILE + i, x, y, cell_w - 10.0, cell_h - 8.0, HIGHLIGHT);
                let size = 64.0_f32.min(cell_h - 12.0).min(cell_w / 3.0);
                let left = x - cell_w / 2.0 + 10.0;
                self.rect_at(IDX_ITEM_ICON + usize::from(frame.tile_n[i]), left + size / 2.0, y, size, size, [255; 4]);
                let label_left = left + size + 8.0;
                let label_w = cell_w - size - 28.0;
                self.label(IDX_TILE_LABEL + i, frame.tiles[i].units(), label_left + label_w / 2.0, y, label_w, TEXT);
                continue;
            }
            // A roster tile the editing role cannot choose draws greyed (the fork's `roster_grid.rs` 197-206 tint).
            let greyed = frame.tile_roster_grid && frame.tile_state[i] == TILE_GREYED;
            if frame.tile_roster_grid && crate::runtime::ui::thumbs::is_bound(i) {
                let (icon, label, _) = p::roster_tile(cell_w, cell_h, true);
                let tint = if greyed { [110, 110, 110, 150] } else { [255, 255, 255, 255] };
                self.rect_at(IDX_TILE + i, x, y + icon.y, icon.w, icon.h, tint);
                self.label(IDX_TILE_LABEL + i, frame.tiles[i].units(), x, y + label.y, label.w, if greyed { TEXT_OFF } else { TEXT });
                continue;
            }
            if frame.tile_stage_grid && crate::runtime::ui::thumbs::is_bound(i) {
                // The tile shows its stage's own picture (108 x 90, aspect kept): docked tiles put it at the left with the
                // name beside it, handheld tiles (tall) put it over the name.
                let tall = cell_h >= 100.0;
                let (image_h, image_x, image_y) = if tall {
                    (cell_h - 48.0, x, y + 20.0)
                } else {
                    (cell_h - 10.0, x - cell_w / 2.0 + 8.0 + (cell_h - 10.0) * 0.6, y)
                };
                let image_w = image_h * 1.2;
                self.rect_at(IDX_TILE + i, image_x, image_y, image_w, image_h, [255, 255, 255, 255]);
                let (label_x, label_w, label_y) = if tall {
                    (x, cell_w - 18.0, y - cell_h / 2.0 + 20.0)
                } else {
                    let left = x - cell_w / 2.0 + 16.0 + image_w;
                    let width = cell_w - 24.0 - image_w;
                    (left + width / 2.0, width, y)
                };
                self.label(IDX_TILE_LABEL + i, frame.tiles[i].units(), label_x, label_y, label_w, TEXT);
                continue;
            }
            self.rect_at(IDX_TILE + i, x, y, cell_w - 10.0, cell_h - 8.0, HIGHLIGHT);
            self.label(IDX_TILE_LABEL + i, frame.tiles[i].units(), x, y, cell_w - 18.0, if greyed { TEXT_OFF } else { TEXT });
        }
        if shown && frame.tile_count > 0 && !covered(usize::from(frame.tile_focus)) {
            let (x, y) = centre(usize::from(frame.tile_focus));
            // The fork's cursor tint (roster_grid.rs:279-291): the active cell's highlight takes the
            // editing role's colour at alpha 80, so the same-role order badge stays legible over it.
            let [r, g, b, _] = [hud_row::PLAYER_COLOR, hud_row::CPU_COLOR][usize::from(frame.tile_cpu)];
            let tint = [ACCENT, [r, g, b, 80]][usize::from(frame.tile_roster_grid)];
            self.rect_at(IDX_TILE_HI, x, y, cell_w + 2.0, cell_h + 2.0, tint);
        } else {
            self.hide(IDX_TILE_HI);
        }
        self.draw_roster_badges(frame, &centre, (cell_w, cell_h));
    }

    /// The roster grid's per-role marks in the fork's geometry (`scripts/roster-grid/main.rs:299-348`), Player
    /// left red, CPU right blue, both roles at once: the All-stripes 4x86 at x±56, the order badges 52x28 at
    /// x±36/y+35, and the Solo Popo "S" 40x28 at x±36 on the Ice Climbers cell (kind 0x4b), off its name label
    /// (`panes::roster_tile`). Empty marks hide.
    unsafe fn draw_roster_badges(&self, frame: &Frame, centre: &dyn Fn(usize) -> (f32, f32), cell: (f32, f32)) {
        let roster = frame.view == View::Tiles && frame.tile_roster_grid;
        let count = usize::from(frame.tile_count);
        let ic = (0..count).find(|i| roster && frame.tile_n[*i] & 0xff == 0x4b);
        for (r, (side, colour)) in [(-1.0, hud_row::PLAYER_COLOR), (1.0, hud_row::CPU_COLOR)].into_iter().enumerate() {
            for i in 0..TILES {
                let on = roster && i < count && frame.tile_state[i] != TILE_HIDDEN;
                let ((x, y), b, at) = (centre(i), &frame.tile_badges[r][i], r * TILES + i);
                let (stripe, badge) = (IDX_TILE_STRIPE + at, IDX_TILE_BADGE + at);
                self.rect_at(stripe, x + side * 56.0, y, 4.0, 86.0, colour);
                self.show(stripe, on && frame.tile_stripes[r][i]);
                self.label(badge, b.units(), x + side * 36.0, y + 35.0, 52.0, colour);
                self.show(badge, on && !b.is_empty());
            }
            let ((x, y), solo) = (centre(ic.unwrap_or(0)), IDX_TILE_SOLO + r);
            let pictured = ic.is_some_and(crate::runtime::ui::thumbs::is_bound);
            let mark = p::roster_tile(cell.0, cell.1, pictured).2[r];
            self.label(solo, &[83], x + mark.x, y + mark.y, mark.w, colour); // "S"
            self.show(solo, ic.is_some() && frame.tile_solo[r]);
        }
    }
}

impl Panes {
    unsafe fn draw_conn_div(&self, divider: DivWrite) {
        match divider {
            DivWrite::Hide => self.hide(IDX_CONN_DIV),
            DivWrite::Rect([x, y, w, h], color) => self.rect_at(IDX_CONN_DIV, x, y, w, h, color),
        }
    }

    /// The roster keeps its portraits underneath these dedicated menu panes.
    unsafe fn draw_buff_card(&self, frame: &Frame, divider: &mut DivWrite) {
        use crate::model::buff_card::{self, Fill, Item, Rect, Text as CardText};
        use crate::model::state::buff::defs;
        use core::fmt::Write;

        // Reset the previous card, including checked strokes and labels a shorter card no longer uses.
        for index in p::IDX_BUFF_OVERLAY_PANEL..p::IDX_BUFF_OVERLAY_LABEL + p::BUFF_OVERLAY_LABELS {
            self.hide(index);
        }
        let Some((kind, codes, focus)) = frame.buff_card() else { return };
        let defs = defs(kind);
        const _: () = assert!(crate::model::maturity_atlas::FIRST_PICTURE + crate::model::maturity_atlas::PICTURE_COUNT == p::BUFF_OVERLAY_PICTURES);
        let mut rects = 0..crate::model::maturity_atlas::FIRST_PICTURE;
        let mut labels = p::IDX_BUFF_OVERLAY_LABEL..p::IDX_BUFF_OVERLAY_LABEL + p::BUFF_OVERLAY_LABELS;
        let mut lines = IDX_CONN..IDX_CONN + CONN_LINES;
        buff_card::over_grid(frame, kind, codes, focus, |item| match item {
            Item::Backdrop(Rect { x, y, w, h }) => self.rect_at(p::IDX_BUFF_OVERLAY_PANEL, x, y, w, h, [21, 25, 33, 255]),
            Item::Rect { bounds, fill: Fill::Maturity { slot, image }, .. } => {
                let index = p::IDX_BUFF_OVERLAY_PICTURE + crate::model::maturity_atlas::FIRST_PICTURE + usize::from(slot);
                let uv = crate::model::maturity_atlas::uv(usize::from(image));
                if crate::runtime::ui::texture::set_picture_uv(self.all[index], &uv) {
                    self.rect_at(index, bounds.x, bounds.y, bounds.w, bounds.h, [255; 4]);
                }
            }
            Item::Rect { bounds, fill: Fill::Divider, .. } => *divider = DivWrite::Rect([bounds.x, bounds.y, bounds.w, bounds.h], RULE),
            Item::Rect { bounds, fill, rotation } => {
                if let Some(slot) = rects.next() {
                    let index = p::IDX_BUFF_OVERLAY_PICTURE + slot;
                    let (Rect { x, y, w, h }, color) = match fill {
                        Fill::Swatch(swatch) => swatch.draw(bounds, crate::runtime::ui::thumbs::material_bound(slot)),
                        Fill::Border => (bounds, RULE),
                        Fill::Divider | Fill::Maturity { .. } => return,
                        Fill::Surface => (bounds, HIGHLIGHT),
                        Fill::Track => (bounds, [70, 78, 92, 255]),
                        Fill::Progress => (bounds, [79, 148, 204, 255]),
                        Fill::Handle | Fill::Check => (bounds, TEXT),
                    };
                    self.rect_at(index, x, y, w, h, color);
                    let pane = self.all[index];
                    if !pane.is_null() {
                        pane::set_rot_z(pane, rotation);
                    }
                }
            }
            Item::Text { bounds: Rect { x, y, w, .. }, text } => {
                let mut label = Text::<72>::new();
                let mut encode = |s| {
                    let _ = label.write_str(s);
                };
                let (index, color) = match text {
                    CardText::Title => {
                        // The authored title and active role are centred at -226 and +175.
                        let scale = w / 540.0;
                        self.draw_role_tabs(frame, Some((x + (175.0 + 226.0) * scale, y, scale)));
                        (Some(IDX_CONN_HEAD), TEXT)
                    },
                    CardText::Value(_) => (labels.next(), TEXT),
                    CardText::Symbol(s) => {
                        encode(s);
                        (labels.next(), [255; 4])
                    }
                    CardText::Reset => {
                        encode("Y Reset");
                        (lines.next(), TEXT_DIM)
                    }
                    CardText::Caption(s) => {
                        encode(s);
                        (lines.next(), TEXT_DIM)
                    }
                    CardText::Field(i) | CardText::CenteredField(i) => {
                        encode(buff_card::field_label(&defs[i]));
                        let panes = if matches!(text, CardText::Field(_)) { &mut lines } else { &mut labels };
                        (panes.next(), TEXT)
                    }
                };
                let units = match text {
                    CardText::Title => frame.conn_head.units(),
                    CardText::Value(i) => frame.conn[i].units(),
                    _ => label.units(),
                };
                if let Some(index) = index {
                    self.label(index, units, x, y, w, color);
                }
            }
            Item::Focus(Rect { x, y, w, h }) => {
                let color = if frame.range.editing { ACCENT } else { ACCENT_RING };
                self.box_at(IDX_CONN_BOX, x, y, w, h, color);
            }
        });
    }

    /// Mash out's popup: its box and lines over the chip (the recording pop-up's CONNECTIONS panes, unused on a grid).
    unsafe fn draw_mashout_pop(&self, frame: &Frame) {
        let Some([x, y, w, h]) = frame.pop_box() else { return };
        let count = usize::from(frame.pop.count).min(CONN_LINES);
        let top = y + h / 2.0 - 12.0 - POP_LINE_H / 2.0;
        for i in 0..count {
            let line_y = top - i as f32 * POP_LINE_H;
            let focused = i == usize::from(frame.pop.focus);
            self.label(IDX_CONN + i, frame.pop.lines[i].units(), x, line_y, w - 2.0 * POP_PAD, if focused { TEXT } else { TEXT_DIM });
            if focused {
                self.box_at(IDX_CONN_BOX, x, line_y, w - 16.0, POP_LINE_H - 6.0, ACCENT);
            }
        }
        self.box_at(IDX_CONN_BOX + 4, x, y, w, h, ACCENT);
    }
}

// ---- the delay popup (mockup 19): a grid of boxes over the min-max range control ----------------------------
const DELAY_CELL_W: f32 = (ROW_RIGHT - ROW_LEFT) / 8.0;
const DELAY_FIRST_Y: f32 = 250.0;
const DELAY_PITCH: f32 = 58.0;
const DELAY_BAR_L: f32 = -300.0;
const DELAY_BAR_W: f32 = 1000.0;
const DELAY_BAR_Y: f32 = -95.0;
const DELAY_RANGE_HEAD_Y: f32 = -10.0;
const DELAY_HANDLE_LABEL_Y: f32 = -165.0;

/// The x of the handle standing on value index `index` of a set whose last index is `top`.
fn delay_handle_x(index: u8, top: u8) -> f32 {
    DELAY_BAR_L + DELAY_BAR_W * f32::from(index) / f32::from(top.max(1))
}

/// Label slot (x, width, y) and value slot (x, width, y) of the popup's text line `i`.
fn delay_text_slot(i: usize, frame: &Frame) -> (f32, f32, f32, f32, f32, f32) {
    let row = |y: f32| (ROW_LEFT + 300.0, 600.0, y, ROW_RIGHT - 150.0, 300.0, y - VALUE_DROP);
    match i {
        0 => row(312.0),
        1 => row(DELAY_RANGE_HEAD_Y),
        _ => {
            let at = if i == 2 { frame.range.min } else { frame.range.max };
            let x = delay_handle_x(at, frame.range.top);
            (x, 220.0, DELAY_HANDLE_LABEL_Y, x, 10.0, DELAY_HANDLE_LABEL_Y)
        }
    }
}

impl Panes {
    unsafe fn draw_delay(&self, frame: &Frame) {
        let shown = frame.view == View::Delay;
        if !shown {
            return;
        }
        let rows = usize::from(frame.tile_rows.max(1));
        for i in 0..TILES {
            if i >= usize::from(frame.tile_count) {
                continue; // draw_tiles hid it
            }
            let (c, r) = (i / rows, i % rows);
            let (x, y) = (ROW_LEFT + (c as f32 + 0.5) * DELAY_CELL_W, DELAY_FIRST_Y - r as f32 * DELAY_PITCH);
            let (fill, text) = match frame.tile_state[i] {
                1 => (ACCENT, TEXT),
                2 => (HIGHLIGHT, TEXT_OFF),
                _ => (HIGHLIGHT, TEXT),
            };
            self.rect_at(IDX_TILE + i, x, y, DELAY_CELL_W - 12.0, DELAY_PITCH - 10.0, fill);
            self.label(IDX_TILE_LABEL + i, frame.tiles[i].units(), x, y, DELAY_CELL_W - 20.0, text);
        }
        if frame.tile_focus != 255 && frame.tile_count > 0 {
            let i = usize::from(frame.tile_focus);
            let (c, r) = (i / rows, i % rows);
            self.rect_at(IDX_TILE_HI, ROW_LEFT + (c as f32 + 0.5) * DELAY_CELL_W, DELAY_FIRST_Y - r as f32 * DELAY_PITCH, DELAY_CELL_W - 2.0, DELAY_PITCH - 2.0, ACCENT_RING);
        } else {
            self.hide(IDX_TILE_HI);
        }
        // The range control: a track, the span between the handles, the two handles, a ring on the focused one.
        let range = frame.range;
        let (track, span, handle) = if range.grey { (HIGHLIGHT, HIGHLIGHT, TEXT_OFF) } else { ([70, 78, 92, 255], ACCENT, TEXT) };
        self.rect_at(IDX_CHIP, DELAY_BAR_L + DELAY_BAR_W / 2.0, DELAY_BAR_Y, DELAY_BAR_W, 8.0, track);
        let (lo, hi) = if range.set { (delay_handle_x(range.min, range.top), delay_handle_x(range.max, range.top)) } else { (DELAY_BAR_L, DELAY_BAR_L + DELAY_BAR_W) };
        if range.set {
            self.rect_at(IDX_CHIP + 1, (lo + hi) / 2.0, DELAY_BAR_Y, (hi - lo).max(4.0), 8.0, span);
        } else {
            self.hide(IDX_CHIP + 1);
        }
        let held = if range.editing { ACCENT } else { handle };
        self.rect_at(IDX_CHIP + 2, lo, DELAY_BAR_Y, 26.0, 44.0, if range.focus == 1 { held } else { handle });
        self.rect_at(IDX_CHIP + 3, hi, DELAY_BAR_Y, 26.0, 44.0, if range.focus == 2 { held } else { handle });
        match range.focus {
            1 => self.rect_at(IDX_CHIP_HI, lo, DELAY_BAR_Y, 44.0, 64.0, ACCENT_RING),
            2 => self.rect_at(IDX_CHIP_HI, hi, DELAY_BAR_Y, 44.0, 64.0, ACCENT_RING),
            _ => self.hide(IDX_CHIP_HI),
        }
        for i in 4..CHIPS {
            self.hide(IDX_CHIP + i);
        }
    }
}

// ---- the situation overrides screen (mockup 06): columns of action boxes under the situation line -------
const OVERRIDE_COL_W: f32 = 420.0;
const OVERRIDE_COL_X: [f32; 3] = [-230.0, 210.0, 650.0];
const OVERRIDE_FIRST_Y: f32 = 250.0;
const OVERRIDE_PITCH: f32 = 54.0;

impl Panes {
    unsafe fn draw_overrides(&self, frame: &Frame) {
        if frame.view != View::Overrides {
            return;
        }
        let rows = usize::from(frame.tile_rows.max(1));
        let at = |i: usize| (OVERRIDE_COL_X[(i / rows).min(2)], OVERRIDE_FIRST_Y - (i % rows) as f32 * OVERRIDE_PITCH);
        for i in 0..TILES {
            if i >= usize::from(frame.tile_count) {
                continue; // draw_tiles hid it
            }
            let (x, y) = at(i);
            let on = frame.tile_state[i] == 1;
            self.rect_at(IDX_TILE + i, x, y, OVERRIDE_COL_W - 12.0, OVERRIDE_PITCH - 12.0, if on { ACCENT } else { HIGHLIGHT });
            self.label(IDX_TILE_LABEL + i, frame.tiles[i].units(), x, y, OVERRIDE_COL_W - 24.0, TEXT);
        }
        if frame.tile_focus != 255 {
            let (x, y) = at(usize::from(frame.tile_focus));
            self.rect_at(IDX_TILE_HI, x, y, OVERRIDE_COL_W, OVERRIDE_PITCH - 4.0, ACCENT_RING);
        } else {
            self.hide(IDX_TILE_HI);
        }
    }
}
// ---- the clip editor (the replay window): its lines are the list rows, the timeline sits under them ------------------
const CLIP_BAR_L: f32 = -800.0;
const CLIP_BAR_W: f32 = 1600.0;

/// The x of frame `at` of a capture of `total` frames on the timeline.
fn clip_x(at: u32, total: u32) -> f32 {
    CLIP_BAR_L + CLIP_BAR_W * at.min(total) as f32 / total.max(1) as f32
}

impl Panes {
    unsafe fn draw_clip(&self, frame: &Frame) {
        if frame.view != View::Clip {
            return;
        }
        let bar = frame.clip;
        let (start, end, now) = (clip_x(bar.start, bar.total), clip_x(bar.end, bar.total), clip_x(bar.cursor, bar.total));
        let held = |handle: u8| if bar.handle == handle { ACCENT_RING } else { TEXT };
        self.rect_at(IDX_CHIP, CLIP_BAR_L + CLIP_BAR_W / 2.0, p::CLIP_BAR_Y, CLIP_BAR_W, 8.0, [70, 78, 92, 255]);
        self.rect_at(IDX_CHIP + 1, (start + end) / 2.0, p::CLIP_BAR_Y, (end - start).max(4.0), 8.0, ACCENT);
        self.rect_at(IDX_CHIP + 2, start, p::CLIP_BAR_Y, 22.0, 44.0, held(1));
        self.rect_at(IDX_CHIP + 3, end, p::CLIP_BAR_Y, 22.0, 44.0, held(2));
        self.rect_at(IDX_CHIP + 4, now, p::CLIP_BAR_Y, 6.0, 36.0, if bar.playing { TEXT_ON } else { held(0) });
        for i in 5..CHIPS {
            self.hide(IDX_CHIP + i);
        }
        self.hide(IDX_CHIP_HI);
        for i in 0..CHIPS {
            self.hide(IDX_CHIP_BADGE + i);
            self.hide(IDX_CHIP_NEEDLE + i);
            self.hide(IDX_CHIP_LABEL + i);
        }
        for (i, &(from, to)) in bar.marks.iter().enumerate() {
            let tick = IDX_TILE_STRIPE + 2 * i;
            let band = tick + 1;
            if i >= usize::from(frame.clip.mark_count) {
                self.hide(tick);
                self.hide(band);
                continue;
            }
            let left = CLIP_BAR_L + f32::from(from);
            let right = CLIP_BAR_L + f32::from(to);
            self.rect_at(tick, left, p::CLIP_BAR_Y, 4.0, 28.0, TEXT);
            if to > from {
                self.rect_at(band, (left + right) / 2.0, p::CLIP_BAR_Y + 12.0, right - left, 4.0, TEXT);
            } else {
                self.hide(band);
            }
        }
        #[cfg(target_os = "switch")]
        {
            let (marks, count) = crate::engine::macro_ui::scrub_track::SLOT.with(|block| block.marks())
                .unwrap_or(([(0, 0, 0); crate::engine::macro_ui::scenario::SHOWN], 0));
            self.draw_scenario_marks(&marks, count, bar.marks.len());
        }
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(super) unsafe fn draw_precision(&self, shown: &mut CoursePanes,
        targets: &TargetHud, path: Option<&PathHud>,
        summary: Option<crate::model::btt_precision::Summary>, waiting: bool) -> Option<PinnedCue> {
        let projector = crate::runtime::features::hitbox::target_projector();
        let world = |point| projector.as_ref().and_then(|project| project(point));
        let pin = self.course_geometry(shown, targets, path, &world);
        let lines = self.course_panel(path, summary, waiting, shown.notice_bottom);
        if lines == 0 && shown.lines != 0 { self.hide(p::IDX_BUFF_OVERLAY_PANEL); }
        for line in lines..shown.lines { self.hide(p::IDX_BUFF_OVERLAY_LABEL + line); }
        shown.lines = lines;
        pin
    }

    #[cfg(any(test, target_os = "switch"))]
    pub(super) unsafe fn course_geometry(&self, shown: &mut CoursePanes, targets: &TargetHud, path: Option<&PathHud>,
        world: &dyn Fn([f32; 3]) -> Option<[f32; 2]>) -> Option<PinnedCue> {
        use crate::model::btt::MAX;
        let project = |[x, y]: [f32; 2]| world([x, y, 0.0]);
        let mut dots = 0;
        if let Some(path) = path {
            let normal = p::linear([255, 255, 255, 255]);
            let active = p::linear([255, 221, 105, 255]);
            for &(point, selected) in path.dots() {
                if let Some([x, y]) = project(point).filter(|[x, y]| x.abs() <= 952.0 && y.abs() <= 532.0) {
                    let (size, color) = if selected { (8.0, active) } else { (6.0, normal) };
                    self.rect_at_linear(PATH_DOT_FIRST + dots, x, y, size, size, color);
                    dots += 1;
                }
            }
        }
        for i in dots..shown.dots { self.hide(PATH_DOT_FIRST + i); }
        shown.dots = dots;

        let mut impacts = 0;
        let tint = p::linear([255, 89, 68, 255]);
        for world in targets.impacts() {
            let Some([x, y]) = project(world) else { continue };
            let x = x.clamp(-936.0, 936.0);
            let y = y.clamp(-516.0, 516.0);
            let first = IMPACT_FIRST + 4 * impacts;
            self.rect_at_linear(first, x - 19.0, y, 4.0, 24.0, tint);
            self.rect_at_linear(first + 1, x + 19.0, y, 4.0, 24.0, tint);
            self.rect_at_linear(first + 2, x, y - 19.0, 24.0, 4.0, tint);
            self.rect_at_linear(first + 3, x, y + 19.0, 24.0, 4.0, tint);
            #[cfg(all(feature = "diag", target_os = "switch"))]
            if self.all[first..first + 4].iter().all(|pane| !pane.is_null()) {
                use crate::runtime::diag_reload::{pack_floats, path_event};
                path_event(25, impacts as u64, world, pack_floats([x, y]), 0);
            }
            impacts += 1;
        }
        for i in 4 * impacts..4 * shown.impacts { self.hide(IMPACT_FIRST + i); }
        shown.impacts = impacts;

        let selected = path.and_then(|path| path.selected);
        let mut occupied = [[0.0; 3]; MAX];
        let mut used = 0;
        // Quiz owns one egg. A valid player anchor keeps the short label at
        // that egg; otherwise its full label takes the short one's place.
        let cue = targets.egg_cue.as_ref().and_then(|(caption, player)| {
            let (egg, _, _) = targets.label(0)?;
            let pin = player.and_then(world).filter(|[x, y]| x.abs() <= 960.0 && y.abs() <= 540.0);
            let width = 18.0 * caption.units().len() as f32 + 24.0;
            let rect = cue_rect(pin, || project(egg), targets.egg_tag, width)?;
            Some((caption, rect, pin))
        });
        if let Some((_, rect, Some(_))) = cue {
            occupied[0] = rect;
            used = 1;
        }
        for slot in selected.into_iter().chain((0..MAX).filter(|&slot| Some(slot) != selected)) {
            if slot == 0 && cue.is_some_and(|(_, _, pin)| pin.is_none()) {
                self.hide(IDX_TILE);
                self.hide(IDX_TILE_LABEL);
                continue;
            }
            if let Some((world, moving, number)) = targets.label(slot) {
                if let Some(point) = project(world) {
                    use core::fmt::Write;
                    let mut label = Text::<24>::new();
                    if moving { let _ = write!(label, "T{}", slot + 1); }
                    if let Some(number) = number {
                        if moving { let _ = label.write_str(" · "); }
                        let _ = write!(label, "#{number}");
                    }
                    let width = 18.0 * label.units().len() as f32 + 12.0;
                    let [x, y, width] = course_label_position(point, width, &occupied[..used]);
                    if targets.has_moving() {
                        occupied[used] = [x, y, width];
                        used += 1;
                    }
                    self.rect_at(IDX_TILE + slot, x, y, width, 34.0, p::PANEL);
                    let tint = if moving && Some(slot) == selected { [255, 221, 105, 255] } else { TEXT };
                    self.label(IDX_TILE_LABEL + slot, label.units(), x, y, width - 8.0, tint);
                    #[cfg(all(feature = "diag", target_os = "switch"))]
                    if !self.all[IDX_TILE_LABEL + slot].is_null() {
                        use crate::runtime::diag_reload::{pack_floats, path_event};
                        path_event(24, slot as u64 + 1, world, pack_floats([x, y]),
                            number.map_or(u64::MAX, u64::from));
                    }
                    continue;
                }
            }
            self.hide(IDX_TILE + slot);
            self.hide(IDX_TILE_LABEL + slot);
        }

        if let Some((caption, [x, y, width], _)) = cue {
            self.rect_at(IDX_TILE + 1, x, y, width, CUE_HEIGHT, p::PANEL);
            self.label(IDX_CONN, caption.units(), x, y, width - 8.0, TEXT);
        } else {
            self.hide(IDX_CONN);
        }
        cue.and_then(|(_, [_, _, width], pin)| Some(PinnedCue { pin: pin?, tag: targets.egg_tag, width }))
    }

    /// Move the walk's caption and backing. Their text, size, tint and visibility are already set.
    #[cfg(any(test, target_os = "switch"))]
    pub(super) unsafe fn move_cue(&self, [x, y, _]: [f32; 3]) {
        self.at(IDX_TILE + 1, x, y);
        self.at(IDX_CONN, x, y);
    }

    #[cfg(any(test, target_os = "switch"))]
    unsafe fn course_panel(&self, path: Option<&PathHud>,
        summary: Option<crate::model::btt_precision::Summary>, waiting: bool, notice_bottom: Option<f32>) -> usize {
        use core::fmt::Write;
        let drop = p::strip_layout::C.scene_drop(waiting);
        if let Some(panel) = path.and_then(|path| path.panel) {
            let (x, top) = (690.0, 450.0 - drop);
            let (line_count, width) = if panel.preview { (3, 500.0) } else { (7, 480.0) };
            let line = |row, args: core::fmt::Arguments<'_>, color| {
                let mut text = Text::<40>::new();
                let _ = text.write_fmt(args);
                self.label(p::IDX_BUFF_OVERLAY_LABEL + row, text.units(),
                    x, top - 30.0 * row as f32, width - 20.0, color);
            };
            let height = 30.0 * line_count as f32 + 20.0;
            self.rect_at(p::IDX_BUFF_OVERLAY_PANEL, x, top - (height - 50.0) / 2.0, width, height, p::PANEL);
            if panel.preview {
                line(0, format_args!("Preview course"), TEXT);
                line(1, format_args!("Race clock and hit scoring are off."), TEXT);
                line(2, format_args!("B Back"), TEXT_DIM);
            } else {
                line(0, format_args!("Target {}", usize::from(panel.slot) + 1), TEXT);
                let speed = match panel.speed { 512 => "½×", 2048 => "2×", _ => "1×" };
                let back = if panel.back_and_forth { "On" } else { "Off" };
                for (row, (action, value, enabled)) in [
                    ("Speed", speed, true), ("Back and forth", back, true),
                    ("Undo last trace", "", panel.can_undo), ("Remove path", "", panel.has_path),
                    ("Preview course", "", true),
                ].into_iter().enumerate() {
                    let (arrow, tint) = if row == usize::from(panel.row) {
                        ("› ", if enabled { TEXT_ON } else { TEXT_DIM })
                    } else {
                        ("", if enabled { TEXT } else { TEXT_DIM })
                    };
                    let gap = if value.is_empty() { "" } else { "   " };
                    line(row + 1, format_args!("{arrow}{action}{gap}{value}"), tint);
                }
                line(6, format_args!("D-pad move/change · A select · B back"), TEXT_DIM);
            }
            line_count
        } else if let Some(left) = path.and_then(|path| path.vertices_left) {
            let (x, y) = (690.0, 450.0 - drop);
            let mut text = Text::<40>::new();
            if left == 0 {
                let _ = text.write_str("Path full · release to keep");
            } else {
                let _ = write!(text, "{left} vertices left");
            }
            self.rect_at(p::IDX_BUFF_OVERLAY_PANEL, x, y, 420.0, 46.0, p::PANEL);
            self.label(p::IDX_BUFF_OVERLAY_LABEL, text.units(), x, y, 400.0, TEXT);
            1
        } else if let Some(stats) = summary {
            // Use the timer's column, to the left of the frame-data strip.
            const X: f32 = -798.0;
            const HEIGHT: f32 = 80.0;
            let preferred = 432.0 - drop;
            let y = notice_bottom.map_or(preferred, |bottom| preferred.min(bottom - crate::model::notice_box::GAP - HEIGHT / 2.0));
            self.rect_at(p::IDX_BUFF_OVERLAY_PANEL, X, y, 276.0, HEIGHT, p::PANEL);
            let mut line = Text::<24>::new();
            let _ = write!(line, "Valid {}", stats.valid);
            self.label(p::IDX_BUFF_OVERLAY_LABEL, line.units(), X, y + 26.0, 252.0, TEXT);
            line.clear();
            let _ = write!(line, "Wrong {}", stats.wrong);
            self.label(p::IDX_BUFF_OVERLAY_LABEL + 1, line.units(), X, y, 252.0, TEXT);
            line.clear();
            match stats.percent() {
                Some(percent) => { let _ = write!(line, "Precision {percent}%"); }
                None => { let _ = line.write_str("Precision —"); }
            }
            self.label(p::IDX_BUFF_OVERLAY_LABEL + 2, line.units(), X, y - 26.0, 252.0, TEXT);
            3
        } else { 0 }
    }

    #[cfg(target_os = "switch")]
    pub(crate) unsafe fn draw_capture(&self, frames: Option<usize>) {
        self.rect_at(IDX_CROP, -655.0, 455.0, 510.0, 74.0, p::PANEL);
        let mut text = Text::<80>::new();
        use core::fmt::Write;
        match frames {
            Some(n) => { let _ = write!(text, "Recording trace · {n} frames"); }
            None => { let _ = text.write_str("Trace armed"); }
        }
        self.label(p::IDX_BUFF_OVERLAY_LABEL, text.units(), -655.0, 455.0, 485.0, TEXT);
    }

    #[cfg(target_os = "switch")]
    pub(crate) unsafe fn trace_leave(&self) {
        for label in (0..TRACE_HITS).flat_map(trace_digit_panes)
            .chain([2, 3, 6].map(|slot| p::IDX_BUFF_OVERLAY_LABEL + slot)) {
            let pane = self.all[label];
            if !pane.is_null() { pane::set_scale(pane, 1.0, 1.0); }
        }
        for index in TRACE_STEP_ICONS..TRACE_STEP_ICONS + 6 {
            let pane = self.all[index];
            if !pane.is_null() { pane::set_rot_z(pane, 0.0); }
        }
    }

    #[cfg(target_os = "switch")]
    unsafe fn trace_text(&self, index: usize, units: &[u16], [x, y, w]: [f32; 3], [sx, sy]: [f32; 2],
        color: [u8; 4]) {
        self.label(index, units, x, y, w, color);
        let pane = self.all[index];
        if !pane.is_null() { pane::set_scale(pane, sx, sy); }
    }

    #[cfg(target_os = "switch")]
    unsafe fn draw_trace_step_icons(&self) {
        for (side, direction) in [-1.0, 1.0].into_iter().enumerate() {
            let first = TRACE_STEP_ICONS + 3 * side;
            let x = 846.0 * direction;
            self.rect_at(first, x + 29.0 * direction, -333.0, 4.0, 30.0, TEXT);
            for (arm, dy) in [-7.0, 7.0].into_iter().enumerate() {
                let index = first + 1 + arm;
                self.rect_at(index, x + 7.0 * direction, -333.0 + dy, 23.0, 4.0, TEXT);
                let pane = self.all[index];
                if !pane.is_null() { pane::set_rot_z(pane, -36.0 * dy.signum() * direction); }
            }
        }
    }

    #[cfg(target_os = "switch")]
    pub(crate) unsafe fn draw_trace(&self, view: &crate::runtime::features::target_trace::TraceView) {
        use core::fmt::Write;
        use crate::model::target_trace::PANEL_TOP;
        use crate::runtime::features::hitbox;
        let text = |index, x, y, width, color, args: core::fmt::Arguments<'_>| {
            let mut line = Text::<160>::new();
            let _ = line.write_fmt(args);
            self.label(index, line.units(), x, y, width, color);
        };
        let green = [37, 205, 100, 255];
        self.rect_at(IDX_BG, 0.0, PANEL_TOP - 150.0, 1920.0, 300.0, p::PANEL);
        let first = view.cursor.saturating_sub(12).min(view.total.saturating_sub(24));
        for cell in 0..24 {
            let frame = first + cell;
            let pane = IDX_TILE_STRIPE + cell;
            if frame >= view.total {
                self.hide(pane);
                continue;
            }
            let color = if frame == view.cursor { green } else {
                match view.frame(frame) {
                    Some(true) => [201, 75, 79, 255],
                    Some(false) => [51, 57, 71, 255],
                    None => [128, 118, 100, 255],
                }
            };
            self.rect_at(pane, -759.0 + cell as f32 * 66.0, -333.0, 59.0, 38.0, color);
        }
        let x = -759.0 + (view.cursor - first) as f32 * 66.0;
        for (i, (dx, dy, w, h)) in [(0.0, 20.0, 63.0, 2.0), (0.0, -20.0, 63.0, 2.0),
            (-30.5, 0.0, 2.0, 39.0), (30.5, 0.0, 2.0, 39.0)].into_iter().enumerate() {
            self.rect_at(IDX_TILE_STRIPE + 28 + i, x + dx, -333.0 + dy, w, h, TEXT);
        }
        let mut frame_label = Text::<32>::new();
        let _ = write!(frame_label, "Frame {} / {}", view.cursor + 1, view.total);
        for (slot, offset) in [(3, -0.8), (6, 0.8)] {
            self.trace_text(p::IDX_BUFF_OVERLAY_LABEL + slot, frame_label.units(), [offset, -405.0, 440.0],
                [1.68, 1.52], TEXT);
        }
        // restriction: trace-pose
        let title = if view.pose_refused { "Pose unavailable here" }
            else if view.truncated { "Trace memory full" }
            else { "Trace editor" };
        text(p::IDX_BUFF_OVERLAY_LABEL + 5, -745.0, -268.0, 390.0, TEXT, format_args!("{title}"));
        text(p::IDX_BUFF_OVERLAY_LABEL + 4, 657.0, -268.0, 440.0, TEXT, format_args!("Player 1 · {}", if view.playing { "Playing" } else { "Paused" }));
        self.draw_trace_step_icons();
        let hints = if view.playing { "X/B pause" }
            else if view.selection.clear_armed() { "Y again clear all   B back" }
            else if view.selection.editing() {
                "Left/Right frame   L/R selected   A remove   Up/Down frame hitbox   Y clear all   B back"
            } else {
                "Left/Right frame   Up/Down hitbox   A choose   L/R selected   Y clear all   X preview   B back"
            };
        text(IDX_HINT, 0.0, -500.0, 1750.0, TEXT_DIM, format_args!("{hints}"));
        let heading = p::IDX_BUFF_OVERLAY_LABEL + 7;
        if let Some((shape, number)) = self.trace_geometry(&view.ink(), &|p| hitbox::trace_point(p)) {
            let mut label = Text::<64>::new();
            let _ = write!(label, "Hitbox #{number}");
            if view.slot_collision(shape.key.slot) { write_trace_source(&mut label, shape.key.kind, shape.key.slot); }
            self.label(heading, label.units(), -700.0, -405.0, 440.0, green);
        } else if view.selection.editing() {
            let mut label = Text::<64>::new();
            match view.selected_edit() {
                Some((total, Some((index, entry)))) => {
                    let _ = write!(label, "Selected {index}/{total} · Hitbox #{}", entry.number);
                    write_trace_source(&mut label, entry.key.kind, entry.key.slot);
                }
                Some((_, None)) => { let _ = label.write_str("No selected hitboxes"); }
                None => { let _ = label.write_str("Updating selection"); }
            }
            self.label(heading, label.units(), -650.0, -405.0, 545.0, green);
        } else { self.hide(heading); }
    }

    #[cfg(target_os = "switch")]
    pub(super) unsafe fn trace_geometry(&self, ink: &crate::runtime::features::target_trace::Ink,
        project: &dyn Fn([f32; 3]) -> Option<[f32; 2]>) -> Option<(crate::runtime::features::target_trace::TraceShape, u32)> {
        use core::fmt::Write;
        use crate::model::target_trace::{callout, TRACE_CALLOUT_HEIGHT, TRACE_CALLOUT_WIDTH};
        let green = [37, 205, 100, 255];
        let ink_back = [16, 18, 25, 235];
        let midpoint = |a: [f32; 3], b: [f32; 3]| core::array::from_fn(|i| a[i].midpoint(b[i]));
        let mut centers = [[f32::NAN; 2]; TRACE_HITS];
        for (center, (shape, _)) in centers.iter_mut().zip(ink.shapes()) {
            if let Some(point) = project(midpoint(shape.pill.0, shape.pill.1)) {
                *center = point;
            }
        }
        let mut shown = 0;
        let mut focus = None;
        for (at, (shape, selected)) in ink.shapes().enumerate() {
            let [x, y] = centers[at];
            if !x.is_finite() || !y.is_finite() { continue; }
            let number = selected.unwrap_or(u32::from(shape.id));
            let mut digits = Text::<16>::new();
            let _ = write!(digits, "{number}");
            let [mx, my, mz] = midpoint(shape.pill.0, shape.pill.1);
            let radius = project([mx, my + shape.pill.2, mz])
                .map_or(0.0, |edge| (edge[1] - y).abs());
            let scale = trace_digit_scale(&centers, at, radius, digits.units().len());
            let [left_edge, right_edge, face, weight] = trace_digit_panes(shown);
            for (index, offset) in [(left_edge, -2.8), (right_edge, 2.8)] {
                self.trace_text(index, digits.units(), [x + offset * scale, y, 135.0], [2.30 * scale, 2.16 * scale], [6, 8, 12, 255]);
            }
            self.trace_text(face, digits.units(), [x - 0.9 * scale, y, 135.0], [2.20 * scale, 1.98 * scale], TEXT);
            if digits.units().len() < 4 {
                self.trace_text(weight, digits.units(), [x + 0.9 * scale, y, 135.0], [2.20 * scale, 1.98 * scale], TEXT);
            } else {
                self.hide(weight);
            }
            shown += 1;
            if shape.focused {
                #[cfg(feature = "diag")]
                crate::runtime::diag_reload::path_event(32, ink.cursor as u64, [mx, my], shape.key.line,
                    (u64::from(shape.key.ordinal) << 32) | (u64::from(shape.key.slot) << 16) | u64::from(shape.id));
                focus = Some((shape, number));
                let color = if selected.is_some() { green } else { TEXT };
                let caption = if selected.is_some() { "A remove hitbox" } else { "A choose hitbox" };
                let extent = [shape.pill.0, shape.pill.1].into_iter()
                    .flat_map(|end| [-shape.pill.2, shape.pill.2].map(|dy| [end[0], end[1] + dy, end[2]]))
                    .filter_map(project)
                    .fold(0.0f32, |extent, [_, edge]| extent.max((edge - y).abs()));
                let callout = callout([x, y], extent);
                let [cx, cy] = callout.label;
                let mut label = Text::<40>::new();
                let _ = label.write_str(caption);
                self.rect_at(IDX_GREEN, cx, cy, 240.0, TRACE_CALLOUT_HEIGHT, ink_back);
                self.trace_text(p::IDX_BUFF_OVERLAY_LABEL + 2, label.units(), [cx, cy, TRACE_CALLOUT_WIDTH],
                    [1.18, 1.18], color);
                for (dash, [x, y]) in callout.leader.into_iter().enumerate() {
                    self.rect_at(IDX_TILE_STRIPE + 24 + dash, x, y, 4.0, 8.0, color);
                }
            }
        }
        for i in shown..TRACE_HITS {
            for index in trace_digit_panes(i) {
                self.hide(index);
            }
        }
        if focus.is_none() {
            self.hide(IDX_GREEN);
            self.hide(p::IDX_BUFF_OVERLAY_LABEL + 2);
            for i in 24..28 { self.hide(IDX_TILE_STRIPE + i); }
        }
        focus
    }

    pub(crate) unsafe fn draw_scenario_marks(&self, marks: &[(u16, u16, u8)], count: u8, move_slots: usize) {
        for (i, &(from, to, kind)) in marks.iter().enumerate() {
            let tick = IDX_TILE_STRIPE + 2 * move_slots + 2 * i;
            let band = tick + 1;
            if i >= usize::from(count) || usize::from(kind) >= p::SCENARIO_COLOURS.len() {
                self.hide(tick);
                self.hide(band);
                continue;
            }
            let left = CLIP_BAR_L + f32::from(from);
            let right = CLIP_BAR_L + f32::from(to);
            let colour = p::SCENARIO_COLOURS[usize::from(kind)];
            self.rect_at(tick, left, p::CLIP_BAR_Y - 16.0, 4.0, 16.0, colour);
            self.rect_at(band, (left + right) / 2.0, p::CLIP_BAR_Y - 16.0, (right - left).max(4.0), 6.0, colour);
        }
    }
}

#[cfg(test)]
#[test]
fn trace_source_labels_distinguish_two_projectile_kinds_on_the_same_slot() {
    let label = |kind| {
        let mut text = Text::<64>::new();
        write_trace_source(&mut text, kind, 0);
        String::from_utf16(text.units()).unwrap()
    };
    assert_eq!(label(!78), " · Projectile 78 slot 0");
    assert_eq!(label(!79), " · Projectile 79 slot 0");
    assert_eq!(label(25), " · P1 body slot 0");
    assert_eq!(label(0x4000_0007), " · Item 7 slot 0");
}

#[cfg(test)]
#[test]
fn centered_trace_digits_fit_their_circle_and_the_gap_to_adjacent_hits() {
    let separate = [[0.0, 0.0], [17.0, 0.0], [34.0, 0.0]];
    let jab = trace_digit_scale(&separate, 1, 18.0, 1);
    assert!(jab * 24.0 <= 17.0 && jab * 34.0 <= 36.0);
    let small = trace_digit_scale(&[[8.0, 0.0]], 0, 8.0, 2);
    assert!(small * 48.0 <= 16.0);
    assert_eq!(trace_digit_scale(&[[0.0, 0.0]], 0, 42.0, 1), 1.0);
}

#[cfg(test)]
#[test]
fn course_labels_keep_the_selected_badge_and_fit_a_full_overlap_at_the_edge() {
    let centre = [1200.0, 600.0];
    let width = 18.0 * 17.0 + 12.0; // T30 · #4294967295
    let mut occupied = [[0.0; 3]; crate::model::btt::MAX];
    for i in 0..occupied.len() {
        occupied[i] = course_label_position(centre, width, &occupied[..i]);
        assert!(occupied[i][0].abs() + width / 2.0 <= 952.0);
        assert!(occupied[i][1].abs() <= 510.0);
        assert!(occupied[..i].iter().all(|&at| !label_overlaps(occupied[i], at)));
    }
    assert_eq!(occupied[0], [952.0 - width / 2.0, 510.0, width]);
}

/// The quiz caption sits above or below the native tag by the head; the late step moves the tag with the head and
/// applies the same rule, and without a tag or a pin the caption keeps the course label's place.
#[cfg(test)]
#[test]
fn quiz_caption_follows_the_head_with_the_tag_moved_by_the_same_amount() {
    let tag = [-40.0, 100.0, 40.0, 140.0];
    assert_eq!(cue_rect(Some([0.0, 60.0]), || None, Some(tag), 100.0), Some([0.0, 158.0, 100.0]));
    assert_eq!(cue_rect(Some([0.0, 200.0]), || None, Some(tag), 100.0), Some([0.0, 82.0, 100.0]));
    assert_eq!(cue_rect(Some([10.0, 20.0]), || None, None, 100.0), Some(course_label_position([10.0, 20.0], 100.0, &[])));
    assert_eq!(cue_rect(None, || Some([5.0, 6.0]), Some(tag), 100.0), Some(course_label_position([5.0, 6.0], 100.0, &[])));
    assert_eq!(cue_rect(None, || None, Some(tag), 100.0), None);
    let pinned = PinnedCue { pin: [0.0, 60.0], tag: Some(tag), width: 100.0 };
    assert_eq!(pinned.moved([0.0, 60.0]), Some([0.0, 158.0, 100.0]));
    assert_eq!(pinned.moved([30.0, 50.0]), Some([30.0, 148.0, 100.0]));
}
