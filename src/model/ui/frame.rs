//! The menu as one frame of text: everything the renderer writes into the layout's panes, built from the
//! menu model (`model::menu`) with no allocation in the frame itself (fixed UTF-16 buffers), so the
//! renderer's tick only copies. SPEC-core-03 §2.2 (page, footer, key hints), §2.5 (two-line help panel).
//!
//! The model decides what is on screen and where the cursor is; this module only says how it reads.

use core::fmt::{self, Write};
use super::practice_games::SessionStatus;
use super::recording_menu::{Face, Floppy, RecordingScreens};

use super::menu::table::{Control, Editor, Info, GROUPS, ROWS};
use super::menu::{group_of, Entry, Grey, Menu, RowValue, LOOP_ROW};
use super::panes as p;
use super::panes::{text_width, GROUPS as GROUP_LINES, ROWS as ROW_LINES, TABS};
use super::state::buff::BuffKind;

/// Fixed-capacity UTF-16 text: what a text pane's buffer holds. Writing past the capacity cuts the text.
#[derive(Clone, Copy)]
pub struct Text<const N: usize> {
    units: [u16; N],
    len: u16,
}

impl<const N: usize> Text<N> {
    pub const fn new() -> Text<N> {
        Text { units: [0; N], len: 0 }
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }

    pub fn units(&self) -> &[u16] {
        &self.units[..usize::from(self.len)]
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// One UTF-16 unit as is (a private-use key glyph of the game's font).
    pub fn push_unit(&mut self, unit: u16) {
        if usize::from(self.len) < N {
            self.units[usize::from(self.len)] = unit;
            self.len += 1;
        }
    }

    pub fn string_lossy(&self) -> String {
        String::from_utf16_lossy(self.units())
    }
}

impl<const N: usize> Default for Text<N> {
    fn default() -> Self {
        Text::new()
    }
}

impl<const N: usize> PartialEq for Text<N> {
    fn eq(&self, other: &Self) -> bool {
        self.units() == other.units()
    }
}

impl<const N: usize> fmt::Debug for Text<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.string_lossy())
    }
}

impl<const N: usize> Write for Text<N> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for unit in s.encode_utf16() {
            self.push_unit(unit);
        }
        Ok(())
    }
}

/// How a line is coloured.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Normal,
    /// Unfocused chrome: inactive tabs and groups, hints.
    Dim,
    /// A switch that is on.
    On,
    /// A switch that is off, or a row greyed by its dependency.
    Off,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RowLine {
    pub label: Text<80>,
    pub value: Text<72>,
    /// The r8 line under a recording row ("Recorded on …"); empty for any other row.
    pub sub: Text<64>,
    pub label_tone: Tone,
    pub value_tone: Tone,
}

/// The effect visual of the direction chips.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChipVisual {
    /// The clean room's own arrow chips (Airdodge Direction, Shield Tilt; and DI / SDI while the game's visual is not available).
    #[default]
    None,
    /// DI Direction: the game's `sys_vector`.
    Di,
    /// SDI Direction: the game's `sys_hitstop_spark`.
    Sdi,
}

/// What fills the area right of the divider.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    /// The rows of the page or a popup.
    #[default]
    List,
    /// The direction grid's chips.
    Chips,
    /// The item or stage grid's tiles.
    Tiles,
    /// The delay popup (N3, mockup 19): the checklist as a grid of boxes over the min-max range control.
    Delay,
    /// The situation overrides screen (mockup 06): the situation line over two columns of action boxes.
    Overrides,
    /// The replay window's clip editor: its text lines over a timeline (the crop window and the playhead).
    Clip,
    /// Historical session bars and birth-cell scores, using the roster's flat stripes and labels.
    EggProgress,
}

/// What a frame writes to the CONNECTIONS divider's pane (`panes::IDX_CONN_DIV`). The roster grid's popup has no box pane of its own
/// and draws its box on this pane, so every write states the pane's whole look: a write that only showed it would show the last popup's box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DivWrite {
    Hide,
    /// Centre and size (`[x, y, w, h]`) and the sRGB colour.
    Rect([f32; 4], [u8; 4]),
}

/// The roster popup's box colour.
pub const POP_BOX: [u8; 4] = [24, 24, 30, 255];
/// The roster popup's line height.
pub const POP_LINE_H: f32 = 46.0;

/// The delay popup's range control: two handles on a bar over the row's value set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RangeView {
    /// Both handles are set (else the bar is empty).
    pub set: bool,
    pub min: u8,
    pub max: u8,
    /// The last value index (the bar's scale).
    pub top: u8,
    /// The control is greyed (the checklist holds a value).
    pub grey: bool,
    /// Which handle the cursor is on: 0 none (the cursor is on the checklist), 1 Min, 2 Max.
    pub focus: u8,
    pub editing: bool,
}

/// The clip editor's timeline (frames of the capture: the whole length, the crop window and the playhead).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClipBar {
    pub total: u32,
    pub start: u32,
    pub end: u32,
    pub cursor: u32,
    /// Which handle the Left / Right keys move: 0 the playhead, 1 the start, 2 the end.
    pub handle: u8,
    pub playing: bool,
    pub marks: [(u16, u16); 24],
    pub mark_count: u8,
}

/// One frame of the menu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub view: View,
    buff_kind: Option<BuffKind>,
    /// Direction chip weights and focus, reused by the Buffs card for codes and focus.
    pub chip_weights: [u8; super::panes::CHIPS],
    pub chip_focus: u8,
    /// Which of the game's own effect visuals the chips draw (SPEC-core-07 section 4.6): DI and SDI only, the other grids keep the arrows.
    pub chip_visual: ChipVisual,
    /// The tile grid: its geometry, the labels of the tiles on this page and the focused tile.
    pub tile_cols: u8,
    pub tile_rows: u8,
    pub tiles: [Text<28>; super::panes::TILES],
    pub tile_count: u8,
    pub tile_focus: u8,
    /// The stage grid's tiles: tile number per tile (0 = All, n = catalog stage n - 1; `u16::MAX` = none), whether this is a
    /// stage grid at all, and a signature that changes when the page or the layout changes (thumbnails are requested per page).
    pub tile_n: [u16; super::panes::TILES],
    pub tile_stage_grid: bool,
    pub tile_item_grid: bool,
    pub tile_roster_grid: bool,
    pub tile_cpu: bool,
    /// A short last row is centred under the full ones (the portrait roster's last row of 9 under 13 columns).
    pub tile_centre_last: bool,
    pub tile_sig: u32,
    /// Delay popup: per tile 0 clear, 1 ticked, 2 greyed (tile_focus 255 = the cursor is on a range handle).
    pub tile_state: [u8; super::panes::TILES],
    /// The roster grid's per-role marks, `[Player, CPU]`: the fork's corner badges (the order number, `0` or
    /// `All`), All-stripes (the cell is in that role's All order) and Solo Popo "S" markers (the Ice Climbers cell).
    pub tile_badges: [[Text<4>; super::panes::TILES]; 2],
    pub tile_stripes: [[bool; super::panes::TILES]; 2],
    pub tile_solo: [bool; 2],
    pub range: RangeView,
    pub clip: ClipBar,
    pub title: Text<40>,
    pub tabs: [Text<40>; TABS],
    pub tab_count: u8,
    pub tab_active: u8,
    pub crumb: Text<120>,
    pub groups: [Text<48>; GROUP_LINES],
    pub group_count: u8,
    pub group_active: u8,
    pub rows: [RowLine; ROW_LINES],
    pub row_count: u8,
    /// The focused line of `rows`, if any (a popup's cursor too).
    pub focus: Option<u8>,
    pub help: [Text<160>; 2],
    pub hint: Text<160>,
    /// Floppy panes, then the two loop panes. Hidden until a recording screen places one.
    pub icons: [MarkIcon; super::panes::FLOPPIES + super::panes::LOOPS],
    /// The recording pop-up is the window. The background shrinks so the match HUD stays visible.
    pub popup: bool,
    /// A dialog (a confirmation, the Fighter Mismatch question, a panel): drawn in a box sized to it (`dialog_box`).
    pub dialog: bool,
    /// Green plate behind a recording row (the active file or the bound save).
    pub green: [bool; ROW_LINES],
    /// White cursor border and left bar, instead of the dark highlight, on a recording screen.
    pub white_cursor: bool,
    /// Row under which the hot-five hairline is drawn, when that boundary is on screen.
    pub hairline: Option<u8>,
    /// Visible hot block of each section: first row slot and how many rows it covers.
    pub outline: [Option<(u8, u8)>; 2],
    /// A chain row. The link glyph is drawn when the layout has imported it.
    pub chain: [bool; ROW_LINES],
    /// The pop-up's CONNECTIONS column (r8 mockup): its header and lines, the row under the cursor first. Empty on the
    /// page, which keeps CONNECTIONS in the help lines.
    pub conn_head: Text<48>,
    pub conn: [Text<72>; super::panes::CONN_LINES],
    pub conn_tone: [Tone; super::panes::CONN_LINES],
    /// Number of CONNECTIONS lines on a list or formatted values on a Buffs card.
    pub conn_count: u8,
    /// What each CONNECTIONS line is in the r8 tree: a kind box (with its pill), a heading, a link, a plain line.
    pub conn_kind: [super::recording_menu::ConnKind; super::panes::CONN_LINES],
    /// The pop-up's and Recording page's role tabs: 0 Player, 1 CPU.
    pub role_tab: Option<u8>,
    pub role_keys: super::panes::RoleKeys,
    /// The pop-up's section headers sit on a dark band (r8), with their kind's mark before the name: the floppy for
    /// SAVE STATES, a square for the others.
    pub band: [bool; ROW_LINES],
    pub head_tag: [Option<super::recording_menu::FileTag>; 2],
    /// The pop-up's red order badges at a row's left edge (r8 "Red number"): row slot and number.
    pub badges: [Option<(u8, u8)>; super::panes::BADGES],
    /// The pop-up draws its page tabs as outlined boxes, the active one in green (r8), not on the red accent bar.
    pub tab_boxes: bool,
    /// Mash out's popup over a chip of its grid.
    pub pop: PopView,
}

/// Mash out's popup: the grid cell it is drawn over, its lines and the focused one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PopView {
    pub anchor: Option<u8>,
    pub lines: [Text<48>; super::mashout::picker::MAX],
    pub count: u8,
    pub focus: u8,
}

/// The space between the popup's box and its widest line, on each side.
pub const POP_PAD: f32 = 28.0;

impl PopView {
    pub const EMPTY: PopView = PopView { anchor: None, lines: [Text::new(); super::mashout::picker::MAX], count: 0, focus: 0 };

    /// The box's width: its widest line, measured as the dialogs measure the menu fonts (a 1.2 margin), plus the padding.
    pub fn width(&self) -> f32 {
        let line = |t: &Text<48>| 1.2 * super::notice_box::measure(t.units().iter().copied(), super::panes::FONT_SMALL.0).0;
        self.lines[..usize::from(self.count)].iter().map(line).fold(0.0, f32::max) + 2.0 * POP_PAD
    }
}

/// One floppy or loop mark. `color` is sRGB; the renderer converts it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarkIcon {
    pub on: bool,
    pub x: f32,
    pub y: f32,
    pub color: [u8; 4],
}

impl MarkIcon {
    pub const HIDDEN: MarkIcon = MarkIcon { on: false, x: 0.0, y: 0.0, color: [255, 255, 255, 255] };
}

impl Frame {
    pub fn clear_recording_chrome(&mut self) {
        self.icons = [MarkIcon::HIDDEN; super::panes::FLOPPIES + super::panes::LOOPS];
        self.green = [false; ROW_LINES];
        self.white_cursor = false;
        self.hairline = None;
        self.outline = [None; 2];
        self.chain = [false; ROW_LINES];
        self.conn_head.clear();
        self.conn.fill(Text::new());
        self.conn_tone = [Tone::Normal; super::panes::CONN_LINES];
        self.conn_count = 0;
        self.conn_kind = [super::recording_menu::ConnKind::Detail; super::panes::CONN_LINES];
        self.band = [false; ROW_LINES];
        self.head_tag = [None; 2];
        self.badges = [None; super::panes::BADGES];
    }

    /// A tile's width and height on the current grid.
    pub fn tile_cell(&self) -> (f32, f32) {
        let (cols, rows) = (f32::from(self.tile_cols.max(1)), f32::from(self.tile_rows.max(1)));
        ((p::ROW_RIGHT - p::ROW_LEFT) / cols, p::TILE_AREA_H / rows)
    }

    /// The centre of tile `i`.
    pub fn tile_centre(&self, i: usize) -> (f32, f32) {
        let (cell_w, cell_h) = self.tile_cell();
        let per_row = usize::from(self.tile_cols.max(1));
        let (c, r) = (i % per_row, i / per_row);
        // The roster's short last row sits centred under the full rows (the character select's own layout).
        let count = usize::from(self.tile_count);
        let last_len = count - (count.saturating_sub(1) / per_row) * per_row;
        let shift = if self.tile_centre_last && r == count.saturating_sub(1) / per_row { (per_row - last_len) as f32 / 2.0 } else { 0.0 };
        (p::ROW_LEFT + (c as f32 + shift + 0.5) * cell_w, 320.0 - (r as f32 + 0.5) * cell_h)
    }

    /// The roster popup's box over its chip (`[x, y, w, h]`), `None` when no popup is up.
    pub fn pop_box(&self) -> Option<[f32; 4]> {
        let anchor = self.pop.anchor.filter(|_| self.view == View::Tiles && self.pop.count > 0)?;
        let count = usize::from(self.pop.count).min(p::CONN_LINES);
        let (cx, cy) = self.tile_centre(usize::from(anchor));
        // Sized to its widest line (`PopView::width`), at most the grid's width.
        let (w, h) = (self.pop.width().min(p::ROW_RIGHT - p::ROW_LEFT), count as f32 * POP_LINE_H + 24.0);
        // Over the chip: the box's top at the chip's centre, kept inside the grid area.
        let x = cx.clamp(p::ROW_LEFT + w / 2.0, p::ROW_RIGHT - w / 2.0);
        let y = (cy - h / 2.0 + 20.0).clamp(-300.0 + h / 2.0, 330.0 - h / 2.0);
        Some([x, y, w, h])
    }

    /// This frame's write to the divider pane: the popup's box, else the divider as the pane table has it, else hidden.
    pub fn conn_div(&self) -> DivWrite {
        if let Some(rect) = self.pop_box() {
            DivWrite::Rect(rect, POP_BOX)
        } else if self.popup && self.view == View::List {
            let div = p::spec(p::IDX_CONN_DIV);
            let p::Kind::Rect { color } = div.kind else { return DivWrite::Hide };
            DivWrite::Rect([div.x, div.y, div.w, div.h], color)
        } else {
            DivWrite::Hide
        }
    }

    /// The fighter card, its values in definition order, and its focused control.
    pub fn buff_card(&self) -> Option<(BuffKind, &[u8], usize)> {
        if self.view != View::Tiles {
            return None;
        }
        let kind = self.buff_kind?;
        Some((kind, &self.chip_weights[..usize::from(self.conn_count)], usize::from(self.chip_focus)))
    }

    pub(crate) fn set_buff_card(&mut self, kind: BuffKind, codes: &[u8], focus: usize) {
        self.buff_kind = Some(kind);
        self.conn_count = codes.len() as u8;
        self.chip_weights.fill(0);
        self.chip_weights[..codes.len()].copy_from_slice(codes);
        self.chip_focus = focus as u8;
    }

    /// Reuse a frame in place. Constructing a whole temporary on each nested
    /// screen path exhausted the menu thread's stack when the roster grew.
    pub fn reset(&mut self) {
        self.view = View::List;
        self.buff_kind = None;
        self.chip_weights.fill(0);
        self.chip_focus = 0;
        self.chip_visual = ChipVisual::None;
        self.tile_cols = 0;
        self.tile_rows = 0;
        self.tiles.fill(Text::new());
        self.tile_count = 0;
        self.tile_focus = 0;
        self.tile_n.fill(u16::MAX);
        self.tile_stage_grid = false;
        self.tile_item_grid = false;
        self.tile_roster_grid = false;
        self.tile_cpu = false;
        self.tile_centre_last = false;
        self.tile_sig = 0;
        self.tile_state.fill(0);
        self.tile_badges = [[Text::new(); super::panes::TILES]; 2];
        self.tile_stripes = [[false; super::panes::TILES]; 2];
        self.tile_solo = [false; 2];
        self.range = RangeView::default();
        self.clip = ClipBar::default();
        self.title.clear();
        self.tabs.fill(Text::new());
        self.tab_count = 0;
        self.tab_active = 0;
        self.crumb.clear();
        self.groups.fill(Text::new());
        self.group_count = 0;
        self.group_active = 0;
        self.rows.fill(RowLine::default());
        self.row_count = 0;
        self.focus = None;
        self.help.fill(Text::new());
        self.hint.clear();
        self.clear_recording_chrome();
        self.popup = false;
        self.dialog = false;
        self.role_tab = None;
        self.role_keys = super::panes::RoleKeys::None;
        self.tab_boxes = false;
        self.pop = PopView::EMPTY;
    }

    pub const fn new() -> Frame {
        const EMPTY_ROW: RowLine = RowLine {
            label: Text::new(),
            value: Text::new(),
            sub: Text::new(),
            label_tone: Tone::Normal,
            value_tone: Tone::Normal,
        };
        Frame {
            view: View::List,
            buff_kind: None,
            chip_weights: [0; super::panes::CHIPS],
            chip_focus: 0,
            chip_visual: ChipVisual::None,
            tile_cols: 0,
            tile_rows: 0,
            tiles: [Text::new(); super::panes::TILES],
            tile_count: 0,
            tile_focus: 0,
            tile_n: [u16::MAX; super::panes::TILES],
            tile_stage_grid: false,
            tile_item_grid: false,
            tile_roster_grid: false,
            tile_cpu: false,
            tile_centre_last: false,
            tile_sig: 0,
            tile_state: [0; super::panes::TILES],
            tile_badges: [[Text::new(); super::panes::TILES]; 2],
            tile_stripes: [[false; super::panes::TILES]; 2],
            tile_solo: [false; 2],
            range: RangeView { set: false, min: 0, max: 0, top: 0, grey: false, focus: 0, editing: false },
            clip: ClipBar { total: 0, start: 0, end: 0, cursor: 0, handle: 0, playing: false,
                marks: [(0, 0); 24], mark_count: 0 },
            title: Text::new(),
            tabs: [Text::new(); TABS],
            tab_count: 0,
            tab_active: 0,
            crumb: Text::new(),
            groups: [Text::new(); GROUP_LINES],
            group_count: 0,
            group_active: 0,
            rows: [EMPTY_ROW; ROW_LINES],
            row_count: 0,
            focus: None,
            help: [Text::new(); 2],
            hint: Text::new(),
            icons: [MarkIcon::HIDDEN; super::panes::FLOPPIES + super::panes::LOOPS],
            popup: false,
            dialog: false,
            green: [false; ROW_LINES],
            white_cursor: false,
            hairline: None,
            outline: [None; 2],
            chain: [false; ROW_LINES],
            conn_head: Text::new(),
            conn: [Text::new(); super::panes::CONN_LINES],
            conn_tone: [Tone::Normal; super::panes::CONN_LINES],
            conn_count: 0,
            conn_kind: [super::recording_menu::ConnKind::Detail; super::panes::CONN_LINES],
            role_tab: None,
            role_keys: super::panes::RoleKeys::None,
            band: [false; ROW_LINES],
            head_tag: [None; 2],
            badges: [None; super::panes::BADGES],
            tab_boxes: false,
            pop: PopView::EMPTY,
        }
    }
}

impl Default for Frame {
    fn default() -> Self {
        Frame::new()
    }
}

impl Frame {
    /// A dialog's box (2026-11-17: every dialog takes only the space it needs), for a dialog (`dialog`) or the recording
    /// pop-up (`popup`): the background `[x, y, w, h]` around the crumb, the content and the help and hint lines, and the
    /// help lines' and hint's y, which follow the content instead of the page's foot. `None` for a page (the full panel).
    pub fn dialog_box(&self) -> Option<([f32; 4], [f32; 2], f32)> {
        use super::notice_box::measure;
        use super::panes as p;
        if self.view == View::Clip {
            return Some((p::CLIP_STRIP, p::CLIP_HELP_Y, p::CLIP_HINT_Y));
        }
        const LEFT: f32 = -880.0;
        const PAD: f32 = 24.0;
        (self.dialog || self.popup || self.view == View::Delay).then_some(())?;
        // The menu fonts render wider than the notice-calibrated estimate: ~6 % for prose, ~14 % for a 48-W crumb (Eden,
        // notice-compact-72451433 and -9f90e741), so a dialog measures its text with a 1.2 margin.
        let width = |text: &[u16], font: (f32, f32)| 1.2 * measure(text.iter().copied(), font.0).0;
        let (mut right, mut bottom) = if self.view == View::Tiles {
            let (cols, rows) = (usize::from(self.tile_cols.max(1)), usize::from(self.tile_rows.max(1)));
            // A panel's page carries all its cells; the empty ones draw nothing, so the box ends at the last label.
            let count = self.tiles[..usize::from(self.tile_count)].iter().rposition(|t| !t.units().is_empty()).map_or(0, |i| i + 1);
            let cell_w = (p::ROW_RIGHT - p::ROW_LEFT) / cols as f32;
            (p::ROW_LEFT + count.min(cols) as f32 * cell_w, 320.0 - count.div_ceil(cols) as f32 * p::TILE_AREA_H / rows as f32)
        } else if self.view == View::Delay {
            // The delay pop-up: eight tile columns across the rows and the range bar, its handle labels lowest (y -165,
            // the view's DELAY_HANDLE_LABEL_Y).
            (p::ROW_RIGHT, -165.0 - p::ROW_H / 2.0)
        } else {
            let (x, w) = p::row_label_box(self.popup);
            let rows = &self.rows[..usize::from(self.row_count)];
            let widest = rows.iter().map(|r| width(r.label.units(), p::FONT)).fold(0.0, f32::max);
            // A row's value is right-aligned in the value column (Chord Entry's chord), so a valued row spans to it.
            let valued = rows.iter().any(|r| !r.value.units().is_empty());
            (if valued { p::row_value_right(self.popup) } else { x - w / 2.0 + widest }, p::row_y(rows.len().max(1) - 1) - p::ROW_H / 2.0)
        };
        // Every pop-up draws its role tabs and L/R key caps (x ≤ 836), the row bands and the CONNECTIONS divider (review 2);
        // its connection lines end above the divider's foot and left of CONN_RIGHT, so the box spans to both.
        let div = p::spec(p::IDX_CONN_DIV);
        if self.popup {
            (right, bottom) = (right.max(p::CONN_RIGHT), bottom.min(div.y - div.h / 2.0));
        }
        right = right.max(LEFT + width(self.crumb.units(), p::FONT));
        let (mut y, mut help_y) = (bottom - 8.0, p::HELP_Y);
        for (at, line) in help_y.iter_mut().zip(&self.help).filter(|(_, line)| !line.units().is_empty()) {
            (y, *at) = (y - 48.0, y - 48.0);
            right = right.max(LEFT + width(line.units(), p::FONT_SMALL));
        }
        let hint_y = y - 52.0;
        right = right.max(LEFT + width(self.hint.units(), p::FONT_SMALL)) + PAD;
        let top = if self.popup { p::TAB_Y } else { p::CRUMB_Y } + 28.0 + PAD;
        let (left, bottom) = (LEFT - PAD, hint_y - 22.0 - PAD);
        Some(([(left + right) / 2.0, (top + bottom) / 2.0, right - left, top - bottom], help_y, hint_y))
    }
}

pub const TITLE: &str = "TrainingRooms";

/// Which build this is (R13): the crate version, the internal build name and the commit's short sha (`-dirty` with
/// uncommitted changes, `unknown` without git), set by `build.rs` at compile time.
pub const BUILD_TAG: &str = concat!(env!("CARGO_PKG_VERSION"), " · ", env!("TR_BUILD_NAME"), " ", env!("TR_BUILD_SHA"));

/// Real frames of discarded input and fade after the menu closes (SPEC-core-03 §2.3).
pub const CLOSE_FRAMES: u32 = 15;

/// The panel's alpha count real frames after a close: 255 / log10(16) * log10(remaining + 1) with remaining = 15 - count (saturating), 255 before the first frame, 0 when none is left (SPEC-core-03 §5).
pub fn fade_alpha(count: u32) -> u8 {
    let remaining = CLOSE_FRAMES.saturating_sub(count);
    if remaining >= CLOSE_FRAMES {
        255
    } else if remaining == 0 {
        0
    } else {
        (255.0 / 16f32.log10() * ((remaining + 1) as f32).log10()).clamp(0.0, 255.0) as u8
    }
}
/// The page's last line, and the title of its confirmation.
pub const RESET_LABEL: &str = "Reset page to defaults";
const HINT_PAGE: &str = "L/R page   Up/Down move   ZL+Up/Down section   Left/Right change   A open   X save defaults   Y reset row   B close";

/// A name row's value (the combo target, the draft): the name, or "none".
fn named(out: &mut Text<72>, name: &str) -> fmt::Result {
    if name.is_empty() {
        out.write_str("none  >")
    } else {
        write!(out, "{name}  >")
    }
}

/// How a row's value reads on the page (the mockups' right-hand column).
pub fn write_value(menu: &Menu, row: usize, out: &mut Text<72>) {
    let r = &ROWS[row];
    if r.id == "egg_requirement" && menu.empty_egg_quiz() {
        let _ = out.write_str("<  Quiz · No choices · plays Any hit  >");
        return;
    }
    if let Control::SubRows(group) = r.control {
        use super::menu::{options as o, table};
        let settings = &menu.settings().menu;
        let selected = |id| super::tech_settings::selected(settings, id);
        let _ = match group {
            table::EGG_FLIGHT => write!(out, "{} · {}  >", o::EGGS_TARGET[selected("eggsercise_target")], o::EGGS_SPEED[selected("eggsercise_speed")]),
            _ if r.id == "eggsercise_hitboxes" => write!(out, "{} selected  >", menu.egg_choice_count()),
            table::EDGE_START => write!(out, "{}% · Jumps {}  >", selected("edge_cpu_percent"), if selected("edge_jumps") == 0 { "kept" } else { "used" }),
            table::TRAP_RULES => write!(out, "{}% · {}  >", selected("trap_cpu_percent"), o::TRAP_TIME[selected("trap_time")]),
            table::TECH_ATTEMPT => write!(out, "DI {} · {}  >", o::TECH_DI[selected("tech_di")], o::TECH_CAMERA[selected("tech_camera")]),
            table::TECH_LAUNCH => {
                write_tech_summary(settings, "tech_damage_range", false, out);
                let _ = out.write_str(" · ");
                write_tech_summary(settings, "tech_speed_range", false, out);
                out.write_str("  >")
            }
            _ if r.group == table::TECH_LAUNCH => {
                if let Some(child) = ROWS.iter().find(|r| r.group == group && matches!(r.control, Control::Slider)) {
                    write_tech_summary(settings, child.id, true, out);
                }
                out.write_str("  >")
            }
            _ => out.write_str(">"),
        };
        return;
    }
    if r.id == LOOP_ROW {
        let _ = write!(out, "<  {}  >", menu.recording().loop_label(menu.recording().page_role()));
        return;
    }
    if let Some(reaction @ crate::model::edge_juggle::Reaction::Custom(_)) = menu.reaction(row) {
        let _ = write!(out, "<  Custom {} f  >", reaction.frames());
        return;
    }
    let cycles = matches!(r.control, Control::Dropdown(_) | Control::Number { .. } | Control::YesNoRandom);
    if cycles {
        let _ = out.write_str("<  ");
    }
    match menu.value(row) {
        RowValue::Toggle(on) => _ = out.write_str(if on { "[ON]" } else { "[OFF]" }),
        RowValue::Choice(at) => {
            let label = match (r.control, at) {
                (Control::Dropdown(_), Some(i)) => {
                    let (name, qualifier) = menu.dropdown_label(row, i).unwrap_or(("-", ""));
                    let _ = out.write_str(name);
                    if !qualifier.is_empty() { let _ = write!(out, " · {qualifier}"); }
                    ""
                },
                (Control::YesNoRandom, Some(i)) => super::menu::options::YES_NO_RANDOM.get(i).copied().unwrap_or("-"),
                _ => "-",
            };
            let _ = out.write_str(label);
        }
        RowValue::Number(Some(n)) => _ = write!(out, "{n}"),
        RowValue::Number(None) => _ = out.write_str("-"),
        RowValue::Checklist { ticked, total } => _ = write!(out, "{ticked} of {total}  >"),
        RowValue::Delay(view) => {
            use super::menu::DelayView;
            let _ = match view {
                DelayView::Empty => out.write_str("none  >"),
                DelayView::Ticked(n) => write!(out, "{n} selected  >"),
                DelayView::Range(range) => write!(out, "{} - {}  >", range.min, range.max),
            };
        }
        RowValue::Slider { lower, upper } => {
            if let Some(spec) = super::tech_settings::scale(r.id) {
                let _ = spec.write(lower as u8, out);
                if !menu.fixed_tech_value(r.id) {
                    let _ = out.write_str(" - ");
                    let _ = spec.write(upper as u8, out);
                }
                let _ = out.write_str("  >");
            } else if super::settings::is_half_slider(r.id) {
                let _ = super::settings::write_half(lower, out);
                let _ = out.write_str(" - ");
                let _ = super::settings::write_half(upper, out);
                let _ = out.write_str("  >");
            } else { let _ = write!(out, "{lower} - {upper}  >"); }
        }
        RowValue::Chips(mask) => _ = write!(out, "{} selected  >", mask.count_ones()),
        RowValue::Chord(chord) => _ = write!(out, "{chord}  >"),
        RowValue::OverridesSet(n) => _ = write!(out, "{n} of 13 set  >"),
        RowValue::None => {
            let _ = match r.control {
                Control::Info(Info::PermanentShortcut) => out.write_str("B + D-pad Up"),
                Control::Info(Info::PilotControl) => out.write_str("CPU pilot plugin"),
                Control::Editor(Editor::ReviewTrace) => named(out, menu.hitbox_label()),
                Control::Editor(Editor::ComboTarget) => named(out, menu.env().combo_target.as_str()),
                Control::Editor(Editor::ComboName) => named(out, menu.env().combo_draft.as_str()),
                // Mash out's saved fighter and move: "Steve · Empty minecart", "Mario · Grab (Dash)", "-" when invalid.
                Control::Editor(Editor::MashoutPicker) => {
                    use super::mashout::picker;
                    match menu.mashout_config().and_then(|c| picker::choice_of(c).map(|line| (line, c))) {
                        Some((line, c)) => {
                            let attacker = c.attacker_choice().filter(|choice| choice.form().is_some());
                            if let Some(attacker) = attacker {
                                let _ = write!(out, "{} · ", attacker.name());
                            }
                            let _ = picker::write_name(line, attacker.is_none(), out);
                            if line.grab { let _ = write!(out, " ({})", picker::grab_label(c.grab)); }
                        }
                        None => _ = out.write_str("-"),
                    }
                    out.write_str("  >")
                }
                Control::Editor(Editor::PracticeCpu(game)) => {
                    let pick = menu.practice_cpu_pick(game);
                    let fighter = pick.fighter_choice().map_or("Current CPU", crate::model::trio::TrioFighter::name);
                    let _ = out.write_str(fighter);
                    if !pick.stock {
                        let _ = out.write_str(" · ");
                        let _ = pick.mode().write(out);
                    }
                    out.write_str("  >")
                }
                Control::Editor(Editor::TechWizard) => out.write_str("Tech wizard  >"),
                Control::Game(game) | Control::Start(game) => match menu.session_status(game) {
                    Some(status) => write!(out, "{}  >", status.label()),
                    None => out.write_str(">"),
                },
                _ => out.write_str(">"),
            };
        }
    }
    if cycles {
        let _ = out.write_str("  >");
    }
}

fn write_tech_summary(settings: &super::settings::Snapshot, id: &str, show_mode: bool, out: &mut Text<72>) {
    use super::tech_settings::{self as tech, Mode};
    let Some(spec) = tech::scale(id) else { return };
    let n = tech::numeric(settings, id);
    let unit = if spec.unit == "f" { " f" } else { spec.unit };
    let _ = match n.mode {
        Mode::Auto => out.write_str("Auto (approximate)"),
        Mode::Set => write!(out, "{}{:.0}{unit}", if show_mode { "Set · " } else { "" }, n.lo),
        Mode::Random => write!(out, "{}{:.0}–{:.0}{unit}", if show_mode { "Random · " } else { "" }, n.lo,n.hi),
    };
}

fn value_tone(menu: &Menu, row: usize) -> Tone {
    if menu.grey(row).is_some() {
        return Tone::Off;
    }
    match (menu.value(row), ROWS[row].control) {
        (RowValue::Toggle(true), _) => Tone::On,
        (RowValue::Toggle(false), _) => Tone::Off,
        // rc.15 practice menu: "Running" in green.
        (_, Control::Game(game) | Control::Start(game)) if menu.session_status(game) == Some(SessionStatus::Running) => Tone::On,
        _ => Tone::Normal,
    }
}

/// A row's label: its title, except that a game's Start row reads Stop while that game runs.
pub fn row_title(menu: &Menu, row: usize) -> &'static str {
    match ROWS[row].control {
        Control::Slider if menu.fixed_tech_value(ROWS[row].id) => "Value",
        Control::Start(game) if menu.running() == Some(game) => "Stop",
        _ => ROWS[row].title,
    }
}

/// The two help lines of a row: its own, the running game's for a game's rows while it runs, and a greyed row's reason
/// on the second line.
fn write_help(menu: &Menu, row: usize, help: &mut [Text<160>; 2]) {
    help.iter_mut().for_each(Text::clear);
    let r = &ROWS[row];
    let _ = match r.control {
        _ if r.id == "egg_requirement" => {
            let (rule, proj, tip) = menu.egg_requirement_help();
            write!(help[0], "Breaks on: {rule} · Projectiles: {proj}").and_then(|()| help[1].write_str(tip))
        }
        Control::Game(game) | Control::Start(game) if menu.session_status(game) == Some(SessionStatus::Finished) => {
            let action = if matches!(r.control, Control::Start(_)) { "A stops it." } else { "A opens it." };
            write!(help[0], "{} finished. {action}", game.title())
                .and_then(|()| help[1].write_str("Close the menu and press L+R+A to restart."))
        }
        Control::Game(game) | Control::Start(game) if matches!(menu.session_status(game), Some(SessionStatus::PlacingTargets | SessionStatus::Ready | SessionStatus::Preparing)) => {
            let status = menu.env().session_status;
            let action = if matches!(r.control, Control::Start(_)) { "A stops it." } else { "A opens it." };
            write!(help[0], "{}: {}. {action}", game.title(), status.label())
                .and_then(|()| help[1].write_str("B returns to practice."))
        }
        Control::Game(game) if menu.running() == Some(game) => {
            write!(help[0], "{} is running. A opens it to stop it or change it.", game.title())
                .and_then(|()| help[1].write_str("Closing the menu (B) leaves it running."))
        }
        Control::Start(game) if menu.running() == Some(game) => {
            write!(help[0], "{} is running. A stops it, and the row reads Start.", game.title())
                .and_then(|()| help[1].write_str("Changed settings apply at the next Start. B leaves it running."))
        }
        _ => {
            let (one, two) = r.help_lines();
            help[0].write_str(one).and_then(|()| help[1].write_str(two))
        }
    };
    if let Some(grey) = menu.grey(row) {
        help[1].clear();
        let _ = help[1].write_str(Grey::text(grey));
    }
}

/// One row of a list of rows, as the page and a game's sub-screen draw it.
fn row_line(menu: &Menu, row: usize, line: &mut RowLine) {
    let _ = line.label.write_str(row_title(menu, row));
    if ROWS[row].advanced {
        let _ = line.label.write_str("  (advanced)");
    }
    write_value(menu, row, &mut line.value);
    line.value_tone = value_tone(menu, row);
    line.label_tone = if menu.grey(row).is_some() { Tone::Off } else { Tone::Normal };
}

/// The rows of a game's sub-screen (`Screen::Rows`): the focused one is `cursor`. The help panel is that row's.
pub(crate) fn rows_lines(menu: &Menu, group: u8, cursor: usize, frame: &mut Frame) {
    let total = menu.sub_rows(group).count();
    let first = super::screens::window_start(cursor, total);
    for (slot, row) in menu.sub_rows(group).skip(first).take(ROW_LINES).enumerate() {
        row_line(menu, row, &mut frame.rows[slot]);
        frame.row_count += 1;
    }
    frame.focus = Some((cursor.saturating_sub(first)) as u8);
    if let Some(row) = menu.sub_rows(group).nth(cursor) {
        write_help(menu, row, &mut frame.help);
    }
}

/// One tab of the tab row as the renderer places it: where its text starts (layout units), its estimated text width, and
/// whether it is the active one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabSlot {
    pub left: f32,
    pub width: f32,
    pub active: bool,
}

impl Frame {
    /// The tab row: a slot for each tab the frame names. A frame that names none (the clip editor is drawn alone, with no
    /// menu chrome) has none, so the renderer draws no label and no active tab's box.
    pub fn tab_slots(&self) -> [Option<TabSlot>; TABS] {
        let mut slots = [None; TABS];
        let mut left = -840.0;
        for (i, slot) in slots.iter_mut().enumerate().take(usize::from(self.tab_count)) {
            let width = text_width(self.tabs[i].units().iter().copied());
            *slot = Some(TabSlot { left, width, active: i == usize::from(self.tab_active) });
            left += width + if self.tab_boxes { 84.0 } else { 64.0 };
        }
        slots
    }
}

/// The page view: tabs, the groups of the page on the left, the active group's rows on the right,
/// the focused row's two help lines and the key hints.
pub fn page_frame(menu: &Menu, frame: &mut Frame) {
    frame.reset();
    let _ = frame.title.write_str(TITLE);
    for (i, page) in menu.ring().take(TABS).enumerate() {
        let _ = frame.tabs[i].write_str(page.title());
        frame.tab_count = (i + 1) as u8;
        if page == menu.page() {
            frame.tab_active = i as u8;
        }
    }

    // The groups of the page, with how many rows each has now.
    let page = menu.page();
    let active = menu.focus().map(group_of);
    let pilot = menu.env().pilot_present;
    for n in 0..menu.entry_count(page) {
        let Some(Entry::Group(g)) = menu.entry(page, n) else { continue };
        let at = usize::from(frame.group_count);
        if at >= GROUP_LINES {
            break;
        }
        let _ = write!(frame.groups[at], "{}  ({})", GROUPS[g].title, group_rows(menu, g, pilot));
        if Some(g) == active {
            frame.group_active = at as u8;
        }
        frame.group_count += 1;
    }

    // The entries of the active group; the focus is one of them.
    let mut lines: [Option<Entry>; 40] = [None; 40];
    let mut count = 0;
    let mut focus_line = None;
    for n in 0..menu.entry_count(page) {
        let Some(entry) = menu.entry(page, n) else { continue };
        if Some(group_of(entry)) != active {
            continue;
        }
        // A section header is a line of the right-hand list only for a collapsible group.
        if let Entry::Group(g) = entry {
            if !GROUPS[g].advanced {
                continue;
            }
        }
        if count < lines.len() {
            if n == menu.cursor() {
                focus_line = Some(count);
            }
            lines[count] = Some(entry);
            count += 1;
        }
    }
    let first = match focus_line {
        Some(f) if f >= ROW_LINES => f + 1 - ROW_LINES,
        _ => 0,
    };
    for (slot, entry) in lines[first..count.min(first + ROW_LINES)].iter().enumerate() {
        let line = &mut frame.rows[slot];
        match entry {
            Some(Entry::Group(g)) => {
                let marker = if menu.group_is_open(*g) { "v" } else { ">" };
                let _ = write!(line.label, "{marker} {} (advanced)", GROUPS[*g].title);
                line.label_tone = Tone::Dim;
            }
            Some(Entry::Row(r)) => row_line(menu, *r, line),
            Some(Entry::ResetPage(_)) => {
                let _ = line.label.write_str(RESET_LABEL);
                let _ = line.value.write_str(">");
            }
            None => {}
        }
        frame.row_count += 1;
    }
    frame.focus = focus_line.map(|f| (f - first) as u8);

    match menu.focused_row() {
        Some(row) => write_help(menu, row, &mut frame.help),
        None if matches!(menu.focus(), Some(Entry::ResetPage(_))) => {
            let _ = frame.help[0].write_str("Puts every setting of this page back to your saved defaults (X saves them).");
            let _ = frame.help[1].write_str("A asks first. On Fighters & Stages, both fighter picks reset and load on close.");
        }
        None => _ = frame.help[0].write_str("A opens or closes this section."),
    }
    let _ = frame.hint.write_str(HINT_PAGE);
    paint_recording(menu, frame);
    // The build tag ends the page's own key hints, after them, in the same dim line (R13); the recording pop-up keeps its
    // r8 footer.
    let tag = menu.env().build_tag;
    if !frame.popup && !tag.is_empty() {
        let _ = write!(frame.hint, "      {tag}");
    }
}

/// The count beside a group title: the rows it lists. A recording library group lists files, not
/// settings rows (it has none), so it counts the catalog's files.
fn group_rows(menu: &Menu, g: usize, pilot: bool) -> usize {
    use super::menu::table::{COMBOS_SEQ, SAVES_MACROS};
    let files = menu.recording().catalog();
    match u8::try_from(g) {
        Ok(SAVES_MACROS) => files.saves.len() + files.macros.len(),
        Ok(COMBOS_SEQ) => files.combos.len() + files.sequences.len(),
        _ => ROWS.iter().filter(|row| usize::from(row.group) == g && row.visible(pilot)).count(),
    }
}

/// Rows of one section the twelve row panes can show under a header.
const SECTION_ROWS: usize = 4;

pub fn chord_hint(record: super::menu::chord::Chord, player: super::menu::chord::Chord, cpu: super::menu::chord::Chord) -> String {
    let pane = p::spec(p::IDX_HELP);
    let p::Kind::Text { font, chars, .. } = pane.kind else {
        return "Record and Play chords: Display & Controls > Button chords".into();
    };
    let fits = |text: &str| {
        let units = text.encode_utf16().count();
        units <= usize::from(chars) && units as f32 * font.0 * 0.56 <= pane.w
    };
    let full = format!("Record {record}   Play on Player 1 {player}   Play on CPU {cpu}");
    if fits(&full) { return full; }
    let short = format!("Record {record}   P1 {player}   CPU {cpu}");
    if fits(&short) { return short; }
    "Record and Play chords: Display & Controls > Button chords".into()
}

fn paint_recording(menu: &Menu, frame: &mut Frame) {
    use super::menu::table::{Page, COMBOS_SEQ, SAVES_MACROS};
    use super::recording_menu::Face;
    let rec = menu.recording();
    let popup = rec.popup_open();
    let on_page = menu.page() == Page::Recording && menu.screen().is_none();
    if !popup && !on_page {
        return;
    }
    let face = if popup { Face::Popup } else { Face::Page };
    if popup {
        frame.popup = true;
        frame.group_count = 0;
        frame.tabs.fill(Text::new());
        frame.tab_count = 0;
        for (i, name) in rec.tab_names().iter().enumerate().take(TABS) {
            let _ = frame.tabs[i].write_str(name);
            frame.tab_count = (i + 1) as u8;
        }
        frame.tab_active = rec.tab() as u8;
        // The r8 title: "Recording", with the role tabs beside it.
        let _ = frame.crumb.write_str("Recording");
        frame.role_tab = Some(u8::from(rec.role(face) == super::recording_menu::ViewRole::Cpu));
        frame.role_keys = if rec.popup_accepts_place_first() { super::panes::RoleKeys::ZR } else { super::panes::RoleKeys::None };
        // The page tabs are outlined boxes under the title line; the red tab is the role's.
        frame.tab_boxes = true;
    } else {
        frame.role_tab = Some(u8::from(rec.page_role() == super::recording_menu::ViewRole::Cpu));
        frame.role_keys = if rec.page_overlay_open() { super::panes::RoleKeys::None } else { super::panes::RoleKeys::ZR };
    }
    // The recording hint replaces the page hint page_frame wrote; appended, the two ran together.
    frame.hint.clear();
    let group_now = menu.focus().map(group_of);
    let on_library = group_now.is_some_and(|g| g == usize::from(SAVES_MACROS) || g == usize::from(COMBOS_SEQ));
    let _ = frame.hint.write_str(rec.hint_at(face, group_now.filter(|_| on_library).map(|group| group as u8)));
    if !(popup || on_library || rec.file_open() || rec.picker_open()) {
        return;
    }
    let group = if popup {
        if rec.tab() == 0 { SAVES_MACROS } else { COMBOS_SEQ }
    } else {
        group_now.unwrap_or(usize::from(SAVES_MACROS)) as u8
    };
    frame.rows.fill(RowLine::default());
    frame.row_count = 0;
    frame.focus = None;
    frame.white_cursor = true;
    if rec.picker_open() {
        paint_picker(rec, frame);

    } else if rec.file_open() && face == Face::Page {
        paint_file(rec, frame);
    } else {
        paint_sections(rec, frame, face, group);
    }
    let lines = if popup { Vec::new() } else { rec.connections(face, group) };
    if popup {
        frame.help[0].clear();
        frame.help[1].clear();
        let chord = |id| super::menu::chord::Chord::from_row(menu.settings().menu.get(id).unwrap_or(&[]));
        let _ = frame.help[0].write_str(&chord_hint(chord("input_record"), chord("play_player"), chord("input_playback")));
        if rec.popup_accepts_place_first() {
            let on = menu.settings().menu.get("recording_place").and_then(|row| row.first()).copied().unwrap_or(0) != 0;
            let _ = write!(frame.help[1], "Y place first · {}", if on { "On" } else { "Off" });
        }
        // Its own column, right of the list: the header, then the row under the cursor and the files joined to it in
        // kind boxes, the headings over them, and plain lines.
        let items = rec.connection_items(face, group);
        if !items.is_empty() {
            let _ = frame.conn_head.write_str("CONNECTIONS  of the row under the cursor");
        }
        for (slot, item) in items.iter().take(super::panes::CONN_LINES).enumerate() {
            use super::recording_menu::ConnKind;
            let _ = frame.conn[slot].write_str(&item.text);
            frame.conn_kind[slot] = item.kind;
            frame.conn_tone[slot] = match item.kind {
                ConnKind::Heading | ConnKind::LinkSub => Tone::Dim,
                _ => Tone::Normal,
            };
            frame.conn_count = (slot + 1) as u8;
        }
    } else if !lines.is_empty() {
        frame.help[0].clear();
        frame.help[1].clear();
        let _ = frame.help[0].write_str("CONNECTIONS");
        let mut joined = String::new();
        for (i, line) in lines.iter().enumerate() {
            if i > 0 {
                joined.push_str(" | ");
            }
            if joined.len() + line.text.len() > 150 {
                break;
            }
            joined.push_str(&line.text);
        }
        let _ = frame.help[1].write_str(&joined);
    }
    if let Some(refusal) = rec.refusal().filter(|_| face == Face::Page && !rec.picker_open()) {
        frame.help[0].clear();
        frame.help[1].clear();
        let _ = frame.help[0].write_str(refusal);
    }
}

fn paint_file(rec: &RecordingScreens, frame: &mut Frame) {
    let rows = rec.file_rows();
    let cursor = rec.file_cursor();
    let start = window_start(cursor, rows.len(), ROW_LINES);
    for (offset, row) in rows.iter().enumerate().skip(start).take(ROW_LINES) {
        let slot = offset - start;
        let _ = frame.rows[slot].label.write_str(&row.title);
        let _ = frame.rows[slot].value.write_str(&row.value);
        frame.row_count += 1;
        if offset == cursor {
            frame.focus = Some(slot as u8);
        }
        // Before the start save's name: the value is right-aligned, so the chip sits left of its text.
        if let Some(floppy) = row.floppy {
            let x = super::panes::row_value_right(false) - super::panes::text_width(row.value.encode_utf16()) - 22.0;
            place_icon(frame, 2, x, super::panes::row_y(slot), floppy);
        }
    }
    let _ = frame.crumb.write_str(&rec.file_crumb());
}

fn paint_picker(rec: &RecordingScreens, frame: &mut Frame) {
    let rows = rec.picker_rows();
    let cursor = rows.iter().position(|row| row.cursor).unwrap_or(0);
    let start = window_start(cursor, rows.len(), ROW_LINES);
    for (offset, row) in rows.iter().enumerate().skip(start).take(ROW_LINES) {
        let slot = offset - start;
        let _ = if row.rank == 0 {
            frame.rows[slot].label.write_str(&row.name)
        } else {
            write!(frame.rows[slot].label, "{} {}", row.rank, row.name)
        };
        frame.row_count += 1;
        if row.cursor {
            frame.focus = Some(slot as u8);
        }
    }
}

fn paint_sections(rec: &RecordingScreens, frame: &mut Frame, face: Face, group: u8) {
    use super::recording_menu::FileTag;
    let popup = face == super::recording_menu::Face::Popup;
    let mut badges = 0;
    for section in 0..2u8 {
        let view = rec.section(face, group, section);
        let base = usize::from(section) * (SECTION_ROWS + 1);
        if base >= ROW_LINES {
            break;
        }
        // The r8 header carries its file count ("SAVE STATES (7)"), or that the card is still being read (menu speed).
        if view.loading {
            let _ = write!(frame.rows[base].label, "{}  (loading…)", view.header);
        } else {
            let _ = write!(frame.rows[base].label, "{}  ({})", view.header, view.files);
        }
        frame.rows[base].label_tone = Tone::Dim;
        frame.row_count = (base + 1) as u8;
        // In the pop-up it sits on a dark band with its kind's mark before the name (r8): the floppy for SAVE STATES.
        if popup {
            frame.band[base] = true;
            frame.head_tag[usize::from(section)] = match view.header {
                "SAVE STATES" => Some(FileTag::Save),
                "MACROS" => Some(FileTag::Macro),
                "COMBOS" => Some(FileTag::Combo),
                "DRILLS" => Some(FileTag::Drill),
                "SEQUENCES" => Some(FileTag::Sequence),
                _ => None,
            };
        }
        if let Some(floppy) = view.header_floppy {
            let x = if popup { super::panes::HEAD_MARK_X } else { p_row_x(false) };
            place_icon(frame, usize::from(section), x, super::panes::row_y(base), floppy);
        }
        if let Some(mark) = view.header_loop {
            // Left of the right-aligned count, as a start save's floppy sits left of its name (`paint_file`).
            let right = super::panes::row_value_right(face == super::recording_menu::Face::Popup);
            let x = right - super::panes::text_width(mark.label().encode_utf16()) - 22.0;
            place_icon_color(frame, super::panes::FLOPPIES + usize::from(section), x, super::panes::row_y(base), [236, 238, 242, 255]);
            let _ = write!(frame.rows[base].value, "{}", mark.label());
        }
        let start = window_start(view.cursor, view.rows.len(), SECTION_ROWS);
        let mut hot_lo: Option<usize> = None;
        let mut hot_hi: Option<usize> = None;
        for (offset, row) in view.rows.iter().enumerate().skip(start).take(SECTION_ROWS) {
            let slot = base + 1 + (offset - start);
            if slot >= ROW_LINES {
                break;
            }
            match row.order {
                // The pop-up's red badge at the row's left edge (r8); the page keeps the number before the name.
                Some(order) if popup && badges < super::panes::BADGES => {
                    frame.badges[badges] = Some((slot as u8, order));
                    badges += 1;
                    let _ = frame.rows[slot].label.write_str(&row.name);
                }
                Some(order) => _ = write!(frame.rows[slot].label, "{order} {}", row.name),
                None => _ = frame.rows[slot].label.write_str(&row.name),
            }
            if let Some(count) = row.chain_count {
                let _ = write!(frame.rows[slot].value, "{count}");
            }
            frame.rows[slot].label_tone = Tone::Normal;
            let _ = frame.rows[slot].sub.write_str(&row.sub);
            frame.green[slot] = row.green;
            frame.chain[slot] = row.chain_count.is_some();
            if row.hot {
                hot_lo.get_or_insert(slot);
                hot_hi = Some(slot);
            }
            if view.hairline_after == Some(offset + 1) {
                frame.hairline = Some(slot as u8);
            }
            frame.row_count = (slot + 1) as u8;
            if row.cursor {
                frame.focus = Some(slot as u8);
            }
            if let Some(floppy) = row.floppy {
                let icon = 2 + usize::from(section) * SECTION_ROWS + (offset - start);
                place_icon(frame, icon, p_row_x(face == super::recording_menu::Face::Popup), super::panes::row_y(slot), floppy);
            }
        }
        if let (Some(lo), Some(hi)) = (hot_lo, hot_hi) {
            frame.outline[usize::from(section)] = Some((lo as u8, (hi - lo + 1) as u8));
        }
    }
}

fn place_icon(frame: &mut Frame, index: usize, x: f32, y: f32, floppy: Floppy) {
    place_icon_color(frame, index, x, y, floppy.color());
}

fn place_icon_color(frame: &mut Frame, index: usize, x: f32, y: f32, color: [u8; 4]) {
    if let Some(slot) = frame.icons.get_mut(index) {
        *slot = MarkIcon { on: true, x, y, color };
    }
}

fn p_row_x(popup: bool) -> f32 {
    super::panes::row_value_right(popup) - 40.0
}

fn window_start(cursor: usize, len: usize, shown: usize) -> usize {
    if len <= shown {
        0
    } else {
        cursor.saturating_sub(shown / 2).min(len - shown)
    }
}

#[cfg(test)]
mod tests {
    lib_unit_tests! {
    use super::*;
    use crate::model::menu::input::Button;
    use crate::model::menu::Env;
    use crate::model::settings::Settings;

    fn menu() -> Menu {
        Menu::new(Settings::factory(), Env::default())
    }

    fn recording_paint_uses_a_green_plate_a_white_cursor_and_the_visible_hot_rows() {
        use crate::model::menu::table::SAVES_MACROS;
        use crate::model::recording_menu::{Catalog, Face, LoopMark, MacroFile};
        let mut menu = menu();
        menu.press(Button::R);
        menu.press(Button::R);
        let mut macros = Vec::new();
        for index in 0..6 {
            macros.push(MacroFile {
                id: format!("m{index}"),
                name: format!("Macro {index}"),
                chain: false,
                steps: Vec::new(),
                start_save: None,
                start_save_on: true,
                recorded_on: String::new(),
                span: 4,
            });
        }
        macros.push(MacroFile {
            id: "ch".into(),
            name: "Chain".into(),
            chain: true,
            steps: vec!["m0".into(), "m1".into()],
            start_save: None,
            start_save_on: true,
            recorded_on: String::new(),
            span: 0,
        });
        menu.recording_mut().set_catalog(Catalog {
            macros,
            hot_macros: vec!["m0".into(), "m1".into(), "ch".into(), "m2".into(), "m3".into()],
            ..Catalog::default()
        });
        menu.recording_mut().adopt(
            None,
            [Some("m2".into()), None],
            [LoopMark::Finite(1), LoopMark::Finite(1)],
            None,
        );
        menu.recording_mut().set_cursor(Face::Page, SAVES_MACROS, 1, 5);
        let mut frame = Frame::new();
        page_frame(&menu, &mut frame);
        assert!(frame.white_cursor);
        assert!(frame.hairline.is_some(), "the fifth hot file is in this window");
        assert!(frame.outline[1].is_some());
        assert!(frame.green.iter().any(|on| *on));
        assert!(frame.chain.iter().any(|on| *on));
        let green = frame.green.iter().position(|on| *on).unwrap();
        assert_eq!(frame.rows[green].label_tone, Tone::Normal);
        assert_eq!(frame.rows[green].label.string_lossy(), "Macro 2");
    }

    /// GIF evidence `macro-screen-1140.png` (2026-11-08): the macro's own screen drew "Macro 1 · start · On" and no
    /// floppy. RECORDING-REDESIGN puts the chip before the start save's name on that row.
    fn a_macro_screen_draws_the_floppy_before_the_start_save_name() {
        use crate::model::menu::table::SAVES_MACROS;
        use crate::model::recording_menu::{Catalog, Face, Floppy, MacroFile, SaveFile};
        let mut menu = menu();
        menu.press(Button::R);
        menu.press(Button::R);
        menu.recording_mut().set_catalog(Catalog {
            saves: vec![SaveFile { id: "m1-start".into(), name: "Macro 1 · start".into(), fighters: String::new() }],
            macros: vec![MacroFile {
                id: "m1".into(),
                name: "Jab".into(),
                chain: false,
                steps: Vec::new(),
                start_save: Some("m1-start".into()),
                start_save_on: true,
                recorded_on: "Mario".into(),
                span: 25,
            }],
            hot_saves: vec!["m1-start".into()],
            hot_macros: vec!["m1".into()],
            ..Catalog::default()
        });
        menu.recording_mut().set_cursor(Face::Page, SAVES_MACROS, 1, 1);
        menu.press(Button::A);
        assert!(menu.recording().file_open(), "A opens the macro's own screen");
        let mut frame = Frame::new();
        page_frame(&menu, &mut frame);
        assert_eq!(frame.rows[0].label.string_lossy(), "Start save");
        let value = frame.rows[0].value.string_lossy();
        assert_eq!(value, "Macro 1 · start · On");
        let chip = frame.icons[2];
        assert!(chip.on, "the Start save row has its floppy");
        assert_eq!(chip.color, Floppy::On.color());
        assert_eq!(chip.y, super::super::panes::row_y(0));
        let text_left = super::super::panes::row_value_right(false) - super::super::panes::text_width(value.encode_utf16());
        assert!(chip.x < text_left, "the chip sits before the name, not over it");
        assert!(frame.icons.iter().enumerate().all(|(i, icon)| i == 2 || !icon.on), "one chip on a file screen");
    }

    fn recording_menu_with_files() -> Menu {
        use crate::model::recording_menu::{Catalog, ComboFile, MacroFile, SaveFile, SequenceFile};
        let mut menu = menu();
        menu.press(Button::R);
        menu.press(Button::R);
        let save = SaveFile { id: "s1".into(), name: "Macro 1 · start".into(), fighters: String::new() };
        let jab = MacroFile {
            id: "m1".into(),
            name: "Jab".into(),
            chain: false,
            steps: Vec::new(),
            start_save: Some("s1".into()),
            start_save_on: true,
            recorded_on: "Mario".into(),
            span: 25,
        };
        let combo = |id: &str| ComboFile { input_only: false, id: id.into(), name: id.into(), recorded_on: String::new(), made_from: None, take: None, combo: Box::new(crate::model::combo::Combo::EMPTY), fighter: None, span: 1 };
        let sequence = SequenceFile { id: "q1".into(), name: "Sequence 1".into(), combos: vec!["c1".into()], streak: 0, best: 0 };
        menu.recording_mut().set_catalog(Catalog {
            saves: vec![save],
            macros: vec![jab],
            combos: vec![combo("c1"), combo("c2")],
            sequences: vec![sequence],
            hot_saves: vec!["s1".into()],
            hot_macros: vec!["m1".into()],
            hot_combos: vec!["c1".into(), "c2".into()],
            hot_sequences: vec!["q1".into()],
        });
        menu
    }

    fn a_capture_refusal_replaces_the_file_screen_help() {
        use crate::model::menu::table::SAVES_MACROS;
        use crate::model::recording_menu::{Face, RecordingFile, RecordingSide};
        let mut menu = recording_menu_with_files();
        let rec = menu.recording_mut();
        rec.set_cursor(Face::Page, SAVES_MACROS, 1, 0);
        rec.handle_page(Button::A, true, SAVES_MACROS);
        rec.set_recordings(vec![RecordingFile {
            id: "saved:01".into(), name: "Replay".into(), frames: 100, partial: false,
            sides: vec![RecordingSide { entry: 0, fighter: "Mario".into() }],
        }]);
        rec.handle_page(Button::A, true, SAVES_MACROS);
        assert!(rec.file_open());
        let mut frame = Frame::new();
        for text in ["Open the clip editor while the CPU is idle or falling",
            "Wait for the practice CPU before opening a capture"] {
            assert!(menu.recording_mut().refuse(text.into()));
            page_frame(&menu, &mut frame);
            assert_eq!(frame.help[0].string_lossy(), text);
            assert_eq!(frame.help[1].string_lossy(), "");
        }
    }

    fn popup_with_settings(settings: Settings, waiting_room: bool) -> Menu {
        let mut menu = Menu::new(settings, Env { waiting_room, ..Env::default() });
        menu.recording_mut().toggle_popup();
        menu
    }

    fn popup_chords(settings: &Settings) -> [crate::model::menu::chord::Chord; 3] {
        use crate::model::menu::chord::Chord;
        ["input_record", "play_player", "input_playback"].map(|id| Chord::from_row(settings.menu.get(id).unwrap()))
    }

    fn popup_shows_the_configured_record_and_play_chords() {
        let settings = Settings::factory();
        let [record, player, cpu] = popup_chords(&settings);
        let expected = format!("Record {record}   Play on Player 1 {player}   Play on CPU {cpu}");
        assert_eq!(expected, "Record ZR + D-pad Down   Play on Player 1 ZR + D-pad Left   Play on CPU ZR + D-pad Up");
        for waiting_room in [false, true] {
            let mut menu = popup_with_settings(settings.clone(), waiting_room);
            let mut frame = Frame::new();
            page_frame(&menu, &mut frame);
            assert_eq!(frame.help[0].string_lossy(), expected);
            assert_eq!(frame.help[1].string_lossy(), "Y place first · Off");
            menu.recording_mut().press_popup(Button::ZR);
            page_frame(&menu, &mut frame);
            assert_eq!(frame.help[0].string_lossy(), expected);
            assert_eq!(frame.help[1].string_lossy(), "Y place first · Off");
            menu.recording_mut().toggle_popup();
            page_frame(&menu, &mut frame);
            assert_ne!(frame.help[0].string_lossy(), expected);
        }
    }

    fn popup_chord_hint_follows_a_rebound_chord() {
        use crate::model::menu::chord::Chord;
        let mut settings = Settings::factory();
        let [old, player, cpu] = popup_chords(&settings);
        let rebound = Chord((1 << 0) | (1 << 3));
        assert_ne!(old, rebound);
        for record in [rebound, Chord::NONE] {
            settings.menu.set("input_record", &record.to_row()).unwrap();
            let menu = popup_with_settings(settings.clone(), false);
            let mut frame = Frame::new();
            page_frame(&menu, &mut frame);
            let expected = format!("Record {record}   Play on Player 1 {player}   Play on CPU {cpu}");
            assert_eq!(frame.help[0].string_lossy(), expected);
            if record == Chord::NONE { assert!(expected.starts_with("Record disabled")); }
        }
    }

    fn popup_chord_hint_fits_its_line() {
        use super::super::panes::{spec, Kind, IDX_HELP};
        use crate::model::menu::chord::Chord;
        let pane = spec(IDX_HELP);
        let Kind::Text { font, chars, .. } = pane.kind else { panic!("help is a text pane") };
        let fits = |text: &str| {
            let units = text.encode_utf16().count();
            units <= usize::from(chars) && units as f32 * font.0 * 0.56 <= pane.w
        };
        let chord = |buttons: &[u8]| Chord(buttons.iter().fold(0u16, |mask, &bit| mask | (1u16 << bit)));
        let factory = popup_chords(&Settings::factory());
        let review = [chord(&[9, 13, 14, 15]), chord(&[10, 13, 14, 15]), chord(&[11, 13, 14, 15])];
        let longest = [chord(&[10, 11, 14, 15]); 3];
        let short_form = [chord(&[0, 1, 14, 15]); 3];
        for (chords, form) in [(factory, 1), (review, 3), (longest, 3), (short_form, 2)] {
            let [record, player, cpu] = chords;
            let full = format!("Record {record}   Play on Player 1 {player}   Play on CPU {cpu}");
            let short = format!("Record {record}   P1 {player}   CPU {cpu}");
            let pointer = "Record and Play chords: Display & Controls > Button chords".to_owned();
            let expected = if fits(&full) { &full } else if fits(&short) { &short } else { &pointer };
            assert_eq!(if fits(&full) { 1 } else if fits(&short) { 2 } else { 3 }, form);
            assert!(fits(expected));
            let mut settings = Settings::factory();
            for (id, chord) in ["input_record", "play_player", "input_playback"].into_iter().zip(chords) {
                settings.menu.set(id, &chord.to_row()).unwrap();
            }
            let menu = popup_with_settings(settings, false);
            let mut frame = Frame::new();
            page_frame(&menu, &mut frame);
            assert_eq!(chord_hint(record, player, cpu), *expected);
            assert_eq!(frame.help[0].string_lossy(), *expected);
        }
    }

    #[test]
    fn the_popup_y_flips_place_first() {
        use crate::model::menu::table::SAVES_MACROS;
        use crate::model::recording_menu::Face;
        let mut menu = recording_menu_with_files();
        menu.recording_mut().toggle_popup();
        let mut frame = Frame::new();
        page_frame(&menu, &mut frame);
        assert_eq!(frame.help[1].string_lossy(), "Y place first · Off");
        let ([_, center_y, _, height], help_y, hint_y) = frame.dialog_box().unwrap();
        assert!(help_y[1] > hint_y && hint_y > center_y - height / 2.0);
        assert!(menu.press_outcome(Button::Y));
        assert_eq!(menu.settings().menu.get("recording_place"), Some(&[1, 0][..]));
        assert!(menu.outbox().changed);
        page_frame(&menu, &mut frame);
        assert_eq!(frame.help[1].string_lossy(), "Y place first · On");
        assert!(menu.press_outcome(Button::Y));
        assert_eq!(menu.settings().menu.get("recording_place"), Some(&[0, 1][..]));
        page_frame(&menu, &mut frame);
        assert_eq!(frame.help[1].string_lossy(), "Y place first · Off");

        let last = menu.recording().section(Face::Popup, SAVES_MACROS, 1).rows.len() - 1;
        menu.recording_mut().set_cursor(Face::Popup, SAVES_MACROS, 1, last);
        assert!(menu.press_outcome(Button::A));
        assert!(menu.recording().picker_open());
        assert!(!menu.press_outcome(Button::Y));
        assert_eq!(menu.settings().menu.get("recording_place"), Some(&[0, 1][..]));
        page_frame(&menu, &mut frame);
        assert!(frame.help[1].is_empty());
    }

    #[test]
    fn the_popup_y_reports_the_new_place_first_value_once() {
        use crate::model::menu::table::SAVES_MACROS;
        use crate::model::recording_menu::Face;
        let mut menu = recording_menu_with_files();
        menu.recording_mut().toggle_popup();
        assert!(menu.press_outcome(Button::Y));
        assert_eq!(menu.take_place_first(), Some(true));
        assert_eq!(menu.take_place_first(), None);
        assert!(menu.press_outcome(Button::Y));
        assert_eq!(menu.take_place_first(), Some(false));
        assert_eq!(menu.take_place_first(), None);

        let last = menu.recording().section(Face::Popup, SAVES_MACROS, 1).rows.len() - 1;
        menu.recording_mut().set_cursor(Face::Popup, SAVES_MACROS, 1, last);
        assert!(menu.press_outcome(Button::A));
        assert!(menu.recording().picker_open());
        assert!(!menu.press_outcome(Button::Y));
        assert_eq!(menu.take_place_first(), None);
    }

    /// Primary 2026-11-08 15:55Z, the r8 pop-up as drawn (`RECORDING-REDESIGN-r8-popup-combo.png`): the title
    /// "Recording" with the ZR role key, each section header with its file count, CONNECTIONS as kind boxes in a tree,
    /// and the r8 footer.
    fn the_popup_has_the_r8_title_counts_boxes_and_footer() {
        use crate::model::menu::table::COMBOS_SEQ;
        use crate::model::recording_menu::{ConnKind, Face, FileTag};
        let mut menu = recording_menu_with_files();
        menu.recording_mut().toggle_popup();
        menu.recording_mut().press_popup(Button::ZL);
        menu.recording_mut().set_cursor(Face::Popup, COMBOS_SEQ, 1, 1);
        let mut frame = Frame::new();
        page_frame(&menu, &mut frame);
        assert_eq!(frame.crumb.string_lossy(), "Recording");
        assert_eq!(frame.role_tab, Some(0), "Player 1's tab is lit");
        let labels: Vec<String> = (0..usize::from(frame.row_count)).map(|i| frame.rows[i].label.string_lossy()).collect();
        assert!(labels.contains(&"SEQUENCES  (1)".to_string()) && labels.contains(&"COMBOS  (2)".to_string()), "{labels:?}");
        assert_eq!(frame.conn_kind[0], ConnKind::Head(FileTag::Combo));
        assert_eq!(frame.conn[0].string_lossy(), "c1");
        assert_eq!(frame.conn_kind[1], ConnKind::Heading);
        assert_eq!(frame.conn_kind[2], ConnKind::Child(FileTag::Sequence));
        assert!(frame.hint.string_lossy().starts_with("A drill   Left/Right section"));
        menu.recording_mut().press_popup(Button::ZR);
        let mut frame = Frame::new();
        page_frame(&menu, &mut frame);
        assert_eq!(frame.role_tab, Some(1), "ZR lights the CPU's tab");
        let mut page = Frame::new();
        menu.recording_mut().toggle_popup();
        page_frame(&menu, &mut page);
        assert_eq!(page.role_tab, Some(0), "the page has its own Player tab");
    }

    fn the_recording_page_shows_its_role_like_the_popup() {
        use super::super::panes::RoleKeys;
        use crate::model::menu::table::{COMBOS_SEQ, SAVES_MACROS};
        let mut menu = recording_menu_with_files();
        let mut f = Frame::new();
        page_frame(&menu, &mut f);
        assert_eq!((f.role_tab, f.role_keys), (Some(0), RoleKeys::ZR));
        menu.press(Button::ZR);
        page_frame(&menu, &mut f);
        assert_eq!((f.role_tab, f.role_keys), (Some(1), RoleKeys::ZR));
        for _ in 0..40 {
            if menu.focus().is_some_and(|entry| {
                let group = group_of(entry);
                group != usize::from(SAVES_MACROS) && group != usize::from(COMBOS_SEQ)
            }) { break; }
            menu.press(if matches!(menu.focus(), Some(Entry::Group(g)) if g == usize::from(SAVES_MACROS) || g == usize::from(COMBOS_SEQ)) {
                Button::JumpDown
            } else {
                Button::Down
            });
        }
        let group = group_of(menu.focus().unwrap());
        assert!(group != usize::from(SAVES_MACROS) && group != usize::from(COMBOS_SEQ));
        page_frame(&menu, &mut f);
        assert_eq!((f.role_tab, f.role_keys), (Some(1), RoleKeys::ZR));
        menu.recording_mut().toggle_popup();
        page_frame(&menu, &mut f);
        assert_eq!((f.role_tab, f.role_keys), (Some(0), RoleKeys::ZR));
        menu.recording_mut().toggle_popup();
        menu.press(Button::R);
        page_frame(&menu, &mut f);
        assert_eq!((f.role_tab, f.role_keys), (None, RoleKeys::None));
    }

    fn popup_frame_shows_the_zr_cap() {
        use super::super::panes::RoleKeys;
        use crate::model::menu::table::SAVES_MACROS;
        use crate::model::recording_menu::Face;
        let mut menu = recording_menu_with_files();
        menu.recording_mut().toggle_popup();
        let mut f = Frame::new();
        page_frame(&menu, &mut f);
        assert_eq!(f.role_keys, RoleKeys::ZR);
        let last = menu.recording().section(Face::Popup, SAVES_MACROS, 1).rows.len() - 1;
        menu.recording_mut().set_cursor(Face::Popup, SAVES_MACROS, 1, last);
        assert!(menu.press_outcome(Button::A));
        assert!(menu.recording().picker_open());
        page_frame(&menu, &mut f);
        assert_eq!(f.role_keys, RoleKeys::None);
    }

    fn a_file_screen_keeps_the_role_tabs_without_the_zr_cap() {
        use super::super::panes::RoleKeys;
        use crate::model::menu::table::SAVES_MACROS;
        use crate::model::recording_menu::{Face, ViewRole};
        let mut menu = recording_menu_with_files();
        menu.press(Button::ZR);
        menu.recording_mut().set_cursor(Face::Page, SAVES_MACROS, 1, 1);
        menu.press(Button::A);
        assert!(menu.recording().file_open());
        let mut f = Frame::new();
        page_frame(&menu, &mut f);
        assert_eq!((f.role_tab, f.role_keys), (Some(1), RoleKeys::None));
        menu.press(Button::ZR);
        assert_eq!(menu.recording().page_role(), ViewRole::Cpu);
        menu.press(Button::B);
        page_frame(&menu, &mut f);
        assert_eq!((f.role_tab, f.role_keys), (Some(1), RoleKeys::ZR));
        let index = menu.recording().section(Face::Page, SAVES_MACROS, 1).rows.iter()
            .position(|row| row.name == "+ New chain").unwrap();
        menu.recording_mut().set_cursor(Face::Page, SAVES_MACROS, 1, index);
        menu.press(Button::A);
        assert!(menu.recording().picker_open());
        page_frame(&menu, &mut f);
        assert_eq!((f.role_tab, f.role_keys), (Some(1), RoleKeys::None));
    }

    fn the_page_tabs_end_left_of_the_role_plate() {
        use super::super::panes::{ROLE_TAB_W, ROLE_X};
        let mut menu = Menu::new(Settings::factory(), Env { developer_page: true, ..Env::default() });
        menu.press(Button::R);
        menu.press(Button::R);
        let mut f = Frame::new();
        page_frame(&menu, &mut f);
        assert_eq!(f.tab_count, 6);
        let last = f.tab_slots().into_iter().flatten().next_back().unwrap();
        assert!(last.left + last.width < ROLE_X - ROLE_TAB_W - 4.0, "last tab ends at {}", last.left + last.width);
    }

    fn the_fade_is_logarithmic_from_255_to_0_over_15_frames() {
        assert_eq!(fade_alpha(0), 255);
        assert_eq!(fade_alpha(15), 0);
        assert_eq!(fade_alpha(99), 0);
        let curve: Vec<u8> = (1..15).map(fade_alpha).collect();
        assert!(curve.windows(2).all(|w| w[0] >= w[1]), "{curve:?}");
        assert!(curve[0] > 240 && curve[13] < 70);
    }

    /// R13: the crate version, the build name and the commit's short sha (`git rev-parse --short=8`: 8 hex digits, more only if
    /// 8 are ambiguous), `-dirty` with uncommitted changes, or `unknown` without git.
    fn the_build_tag_reads_version_name_and_short_sha() {
        let rest = BUILD_TAG.strip_prefix(env!("CARGO_PKG_VERSION")).expect(BUILD_TAG);
        let sha = rest.strip_prefix(" · release ").expect(BUILD_TAG);
        let hex = sha.strip_suffix("-dirty").unwrap_or(sha);
        assert!(sha == "unknown" || (hex.len() >= 8 && hex.bytes().all(|b| b.is_ascii_hexdigit())), "{BUILD_TAG}");
    }

    /// R13: the tag ends the page's key hints, after them, on the page and on the Recording page; the pop-up and a
    /// sub-screen keep their own keys, and a menu without a tag keeps the hint as it was.
    fn the_page_footer_ends_with_the_build_tag() {
        use crate::model::recording_menu::Face;
        let mut m = Menu::new(Settings::factory(), Env { build_tag: BUILD_TAG, ..Env::default() });
        let mut f = Frame::new();
        page_frame(&m, &mut f);
        assert_eq!(f.hint.string_lossy(), format!("{HINT_PAGE}      {BUILD_TAG}"));
        assert!(!f.help[0].is_empty(), "the help lines are kept");
        m.press(Button::R);
        m.press(Button::R);
        page_frame(&m, &mut f);
        assert_eq!(m.recording().hint(Face::Page), "A open   X loop in MACROS   ZL+Up/Down section   ZR role   L/R page   B close");
        assert_eq!(f.hint.string_lossy(), format!("{}      {BUILD_TAG}", m.recording().hint(Face::Page)));
        m.recording_mut().toggle_popup();
        page_frame(&m, &mut f);
        assert_eq!(f.hint.string_lossy(), m.recording().hint(Face::Popup), "the pop-up keeps its r8 footer");
        let mut c = Menu::new(Settings::factory(), Env { build_tag: BUILD_TAG, ..Env::default() });
        c.press(Button::Up);
        c.press(Button::A);
        crate::model::screens::frame_of(&c, &mut f, |_| "Stage");
        assert_eq!(f.hint.string_lossy(), "A reset   B cancel", "a sub-screen keeps its own keys");
        page_frame(&menu(), &mut f);
        assert_eq!(f.hint.string_lossy(), HINT_PAGE);
    }

    /// R13: with the longest tag a build makes (`-dirty`), every page's hint line fits its pane (`panes::spec`): the tag
    /// is not cut at the pane's capacity, and the line's width at the pane's font (`text_width`'s 0.56 em) stays inside
    /// the pane.
    fn the_build_tag_fits_every_page_footer() {
        use super::super::panes::{spec, Kind, IDX_HINT};
        const LONGEST: &str = concat!(env!("CARGO_PKG_VERSION"), " · ", env!("TR_BUILD_NAME"), " 0123abcd-dirty");
        let pane = spec(IDX_HINT);
        let Kind::Text { font, chars, .. } = pane.kind else { panic!("the hint pane is a text box") };
        for tag in [BUILD_TAG, LONGEST] {
            for developer in [false, true] {
                let mut m = Menu::new(Settings::factory(), Env { developer_page: developer, build_tag: tag, ..Env::default() });
                for _ in 0..8 {
                    let page = m.page();
                    for _ in 0..m.entry_count(page) + 1 {
                        let mut f = Frame::new();
                        page_frame(&m, &mut f);
                        let hint = f.hint.string_lossy();
                        assert!(hint.ends_with(tag), "{page:?}: {hint}");
                        let units = f.hint.units().len();
                        assert!(units <= usize::from(chars), "{page:?}: {units} units");
                        assert!(units as f32 * font.0 * 0.56 <= pane.w, "{page:?}: {hint}");
                        m.press(Button::Down);
                    }
                    m.press(Button::R);
                }
            }
        }
    }

    /// rc.14 recfix (Eden rc.13 still `p2-replay-editor`): the renderer draws the active tab's box from the frame's tab
    /// slots, one slot per tab the frame names and exactly one active, the pop-up's box tabs spaced wider than the page's.
    fn the_tab_row_has_a_slot_per_named_tab_and_one_active() {
        let mut f = Frame::new();
        page_frame(&menu(), &mut f);
        let (slots, named) = (f.tab_slots(), usize::from(f.tab_count));
        assert!(named >= 5);
        assert!(slots[..named].iter().all(Option::is_some) && slots[named..].iter().all(Option::is_none));
        assert_eq!(slots.iter().flatten().filter(|slot| slot.active).count(), 1);
        let (a, b) = (slots[0].unwrap(), slots[1].unwrap());
        assert_eq!(b.left, a.left + a.width + 64.0);
        f.tab_boxes = true;
        assert_eq!(f.tab_slots()[1].unwrap().left, a.left + a.width + 84.0);
    }

    /// rc.14 list-padding (GIF review of `8199c696`, Saved layouts): the cursor's left bar and the outline's edges ran
    /// through the first letter of every row, and "3 targets" touched the outline's right edge. Every list places its
    /// text through `row_label_box` and `row_value_box`; on both faces the text is at least `GAP` layout units (pixels of
    /// the 1920 x 1080 layout) from the innermost chrome edge on each side, and the two boxes do not overlap.
    fn list_text_keeps_a_gap_to_the_outline_and_the_cursor_on_both_sides() {
        use super::super::panes::{row_label_box, row_span, row_value_box, CHROME_EDGE, CURSOR_BAR_W, CURSOR_BAR_X};
        const GAP: f32 = 12.0;
        for popup in [false, true] {
            let (left, right) = row_span(popup);
            let ((lx, lw), (vx, vw)) = (row_label_box(popup), row_value_box(popup));
            let (label_left, label_right) = (lx - lw / 2.0, lx + lw / 2.0);
            let (value_left, value_right) = (vx - vw / 2.0, vx + vw / 2.0);
            let chrome_left = left + CHROME_EDGE.max(CURSOR_BAR_X + CURSOR_BAR_W / 2.0);
            let chrome_right = right - CHROME_EDGE;
            assert!(label_left - chrome_left >= GAP, "popup={popup}: the label starts {} units from the cursor's bar", label_left - chrome_left);
            assert!(chrome_right - value_right >= GAP, "popup={popup}: the value ends {} units from the outline", chrome_right - value_right);
            assert!(label_right < value_left, "popup={popup}: the label's box runs into the value's");
        }
    }

    /// Menu speed: a section whose catalog the worker is still reading says so beside its header, not "(0)".
    fn a_loading_section_says_so_in_its_header() {
        use crate::model::menu::table::SAVES_MACROS;
        use crate::model::recording_menu::{Face, RecordingScreens};
        let header = |rec: &RecordingScreens| {
            let mut frame = Frame::new();
            paint_sections(rec, &mut frame, Face::Page, SAVES_MACROS);
            String::from_utf16(frame.rows[0].label.units()).unwrap()
        };
        let mut rec = RecordingScreens::new();
        rec.set_loading();
        assert_eq!(header(&rec), "SAVE STATES  (loading…)");
        rec.set_catalog(Default::default());
        assert_eq!(header(&rec), "SAVE STATES  (0)");
    }

    /// rc.9: this module's cases in one table. Each case runs on its own thread, as the test harness ran it.
    #[test]
    fn case_table() {
        crate::test_table::run(&[
            ("a_capture_refusal_replaces_the_file_screen_help", a_capture_refusal_replaces_the_file_screen_help as fn()),
            ("popup_shows_the_configured_record_and_play_chords", popup_shows_the_configured_record_and_play_chords as fn()),
            ("popup_chord_hint_follows_a_rebound_chord", popup_chord_hint_follows_a_rebound_chord as fn()),
            ("popup_chord_hint_fits_its_line", popup_chord_hint_fits_its_line as fn()),
            ("the_recording_page_shows_its_role_like_the_popup", the_recording_page_shows_its_role_like_the_popup as fn()),
            ("popup_frame_shows_the_zr_cap", popup_frame_shows_the_zr_cap as fn()),
            ("a_file_screen_keeps_the_role_tabs_without_the_zr_cap", a_file_screen_keeps_the_role_tabs_without_the_zr_cap as fn()),
            ("the_page_tabs_end_left_of_the_role_plate", the_page_tabs_end_left_of_the_role_plate as fn()),
            ("a_loading_section_says_so_in_its_header", a_loading_section_says_so_in_its_header as fn()),
            ("list_text_keeps_a_gap_to_the_outline_and_the_cursor_on_both_sides", list_text_keeps_a_gap_to_the_outline_and_the_cursor_on_both_sides as fn()),
            ("the_tab_row_has_a_slot_per_named_tab_and_one_active", the_tab_row_has_a_slot_per_named_tab_and_one_active as fn()),
            ("recording_paint_uses_a_green_plate_a_white_cursor_and_the_visible_hot_rows", recording_paint_uses_a_green_plate_a_white_cursor_and_the_visible_hot_rows as fn()),
            ("a_macro_screen_draws_the_floppy_before_the_start_save_name", a_macro_screen_draws_the_floppy_before_the_start_save_name as fn()),
            ("the_popup_has_the_r8_title_counts_boxes_and_footer", the_popup_has_the_r8_title_counts_boxes_and_footer as fn()),
            ("the_fade_is_logarithmic_from_255_to_0_over_15_frames", the_fade_is_logarithmic_from_255_to_0_over_15_frames as fn()),
            ("the_build_tag_reads_version_name_and_short_sha", the_build_tag_reads_version_name_and_short_sha as fn()),
            ("the_page_footer_ends_with_the_build_tag", the_page_footer_ends_with_the_build_tag as fn()),
            ("the_build_tag_fits_every_page_footer", the_build_tag_fits_every_page_footer as fn()),
        ]);
    }
    }
}
