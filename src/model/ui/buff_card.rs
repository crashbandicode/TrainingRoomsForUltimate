//! Pure geometry for the Buffs editor. Code and text indices follow the fighter's definition order.

use crate::model::frame::{Frame, View};
use crate::model::state::buff::{self, BuffKind, Def, Domain};

/// Pane centre and size in menu coordinates, with positive y up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    const fn inset(self, pad: f32) -> Self {
        Self::new(self.x, self.y, self.w - 2.0 * pad, self.h - 2.0 * pad)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Item {
    Backdrop(Rect),
    Rect { bounds: Rect, fill: Fill, rotation: f32 },
    Text { bounds: Rect, text: Text },
    Focus(Rect),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    Border,
    Surface,
    Track,
    Progress,
    Handle,
    Check,
    Divider,
    Swatch(Swatch),
}

/// Zero-based position in the Pikmin colour or Steve material definitions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picture {
    Pikmin(u8),
    Material(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Swatch {
    pub fallback: [u8; 4],
    pub picture: Option<Picture>,
}

impl Swatch {
    pub fn draw(self, mut bounds: Rect, bound: bool) -> (Rect, [u8; 4]) {
        let color = match (bound, self.picture) {
            (true, Some(Picture::Material(1))) => {
                // Wood's texture contains the side and end of the log side by side.
                bounds.w *= 2.0;
                [255; 4]
            }
            (true, Some(_)) => [255; 4],
            _ => self.fallback,
        };
        (bounds, color)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Text {
    Title,
    Reset,
    Caption(&'static str),
    Field(usize),
    CenteredField(usize),
    Value(usize),
}

pub fn field_label(def: &Def) -> &'static str {
    match (def.fighter, def.line, def.label) {
        (BuffKind::Olimar, 0, "1") => "1 · Next to attack",
        (BuffKind::Olimar, 3, _) => "Next Pikmin to pluck",
        (BuffKind::MinMin, 1, _) => "Equipped ARM",
        _ => def.label,
    }
}

const EDGE: f32 = 496.0;
const WIDTH: f32 = 2.0 * EDGE;
const ROW: f32 = 54.0;
const GAP: f32 = 16.0;

const MATERIAL: [[u8; 4]; 7] = [
    [116, 77, 54, 255],   // Dirt
    [197, 152, 98, 255],  // Wood
    [133, 137, 153, 255], // Stone
    [197, 209, 219, 255], // Iron
    [250, 202, 65, 255],  // Gold
    [85, 229, 229, 255],  // Diamond
    [225, 66, 66, 255],   // Redstone
];

const PIKMIN: [[u8; 4]; 6] = [
    [110, 115, 128, 255], // Natural / None
    [236, 72, 76, 255],
    [249, 204, 71, 255],
    [88, 141, 243, 255],
    [240, 238, 229, 255],
    [173, 101, 213, 255],
];

#[derive(Clone, Copy)]
enum Layout {
    Rows,
    Materials,
    Pikmin,
}

fn sections(kind: BuffKind) -> &'static [(usize, &'static str, Layout)] {
    use BuffKind::*;
    use Layout::*;
    match kind {
        Hero => &[(0, "Spells", Rows), (4, "", Rows)],
        Steve => &[(0, "Materials", Materials), (7, "Tools", Rows)],
        Olimar => &[(0, "Pikmin lineup · First to last", Pikmin), (8, "", Rows)],
        Robin => &[(0, "Sword", Rows), (1, "Tomes", Rows)],
        MinMin => &[(0, "Left ARM", Rows), (1, "Right ARM", Rows)],
        Shulk => &[(0, "Monado Arts", Rows)],
        _ => &[(0, "", Rows)],
    }
}

/// Visit the pictures requested by this frame in the renderer's tile pane order.
pub fn pictures(frame: &Frame, mut emit: impl FnMut(usize, Picture)) {
    if frame.view != View::BuffCard {
        return;
    }
    let Some(kind @ (BuffKind::Steve | BuffKind::Olimar)) = BuffKind::of(i32::from(frame.tile_n[0])) else { return };
    let count = usize::from(frame.tile_count).min(buff::defs(kind).len());
    let mut tile = 0;
    visit(kind, &frame.tile_state[..count], usize::from(frame.tile_focus), |item| {
        // Rotated check strokes are drawn from the end of the pane family.
        let Item::Rect { fill, rotation: 0.0, .. } = item else { return };
        if let Fill::Swatch(Swatch { picture: Some(picture), .. }) = fill {
            emit(tile, picture);
        }
        tile += 1;
    });
}

/// Visit the existing panes needed to draw this card. The renderer places the backdrop
/// below the content and supplies the role tabs and footer.
pub fn visit(kind: BuffKind, codes: &[u8], focus: usize, emit: impl FnMut(Item)) {
    let defs = buff::defs(kind);
    // The header's role plate ends at y = 414.
    let mut card = Card { codes, focus, emit, top: 396.0 };
    card.text(Rect::new(-226.0, 440.0, 540.0, 44.0), Text::Title);
    card.text(Rect::new(425.0, 440.0, 142.0, 44.0), Text::Reset);

    let sections = sections(kind);
    for (section, &(start, caption, layout)) in sections.iter().enumerate() {
        if section > 0 {
            card.rect(Rect::new(0.0, card.top - 7.0, WIDTH, 2.0), Fill::Divider);
            card.top -= 14.0;
        }
        if !caption.is_empty() {
            card.text(Rect::new(0.0, card.top - 20.0, WIDTH, 32.0), Text::Caption(caption));
            card.top -= 40.0;
        }

        let end = sections.get(section + 1).map_or(defs.len(), |next| next.0);
        let defs = &defs[start..end];
        match layout {
            Layout::Rows => card.rows(start, defs),
            Layout::Materials => card.materials(start, defs),
            Layout::Pikmin => card.pikmin(start),
        }
    }

    let top = 472.0;
    let bottom = card.top - 16.0;
    (card.emit)(Item::Backdrop(Rect::new(0.0, (top + bottom) / 2.0, 1040.0, top - bottom)));
}

struct Card<'a, F> {
    codes: &'a [u8],
    focus: usize,
    emit: F,
    top: f32,
}

fn column(count: usize, index: usize) -> (f32, f32) {
    let width = (WIDTH + GAP) / count as f32 - GAP;
    (-EDGE + width / 2.0 + index as f32 * (width + GAP), width)
}

impl<F: FnMut(Item)> Card<'_, F> {
    fn rect(&mut self, bounds: Rect, fill: Fill) {
        (self.emit)(Item::Rect { bounds, fill, rotation: 0.0 });
    }

    fn text(&mut self, bounds: Rect, text: Text) {
        (self.emit)(Item::Text { bounds, text });
    }

    fn outline(&mut self, bounds: Rect) {
        self.rect(bounds, Fill::Border);
        self.rect(bounds.inset(2.0), Fill::Surface);
    }

    fn focus(&mut self, index: usize, bounds: Rect) {
        if index == self.focus {
            (self.emit)(Item::Focus(bounds));
        }
    }

    fn pill(&mut self, index: usize, x: f32, y: f32, width: f32, label: Text) {
        let bounds = Rect::new(x, y, width, 40.0);
        self.outline(bounds);
        self.text(bounds.inset(6.0), label);
        self.focus(index, bounds);
    }

    fn rows(&mut self, mut index: usize, defs: &[Def]) {
        for row in defs.chunk_by(|a, b| a.line == b.line) {
            let mut height = ROW;
            for (col, def) in row.iter().enumerate() {
                let (x, w) = column(row.len(), col);
                let left = x - w / 2.0;
                let y = self.top - ROW / 2.0;
                let code = self.codes.get(index).copied().unwrap_or(0);
                if def.domain == Domain::Tick {
                    self.tick(index, left, y, w, code == 1);
                } else {
                    let pill_width = 210.0;
                    let label_width = w - pill_width - 20.0;
                    self.text(Rect::new(left + label_width / 2.0, y, label_width, 34.0), Text::Field(index));
                    self.pill(index, x + (w - pill_width) / 2.0, y, pill_width, Text::Value(index));
                    if let Domain::Number(_, max, _) = def.domain {
                        self.bar(x, self.top - 64.0, w - 40.0, code, max);
                        height = 84.0;
                    }
                }
                index += 1;
            }
            self.top -= height;
        }
    }

    fn tick(&mut self, index: usize, left: f32, y: f32, width: f32, selected: bool) {
        let x = left + 26.0;
        let bounds = Rect::new(x, y, 40.0, 40.0);
        self.outline(bounds);
        if selected {
            // The strip helper's two-stroke check, at twice its original size.
            for (length, rotation, dx, dy) in
                [(18.0, -45.0, -6.363_961, 6.363_961), (32.0, 50.0, 10.284_602, 12.256_711)]
            {
                (self.emit)(Item::Rect {
                    bounds: Rect::new(x - 4.0 + dx, y - 10.0 + dy, length, 6.0),
                    fill: Fill::Check,
                    rotation,
                });
            }
        }
        self.text(Rect::new(left + (width + 54.0) / 2.0, y, width - 54.0, 34.0), Text::Field(index));
        self.focus(index, Rect::new(left + width / 2.0, y, width, 48.0));
    }

    fn bar(&mut self, x: f32, y: f32, width: f32, code: u8, max: u8) {
        self.rect(Rect::new(x, y, width, 6.0), Fill::Track);
        if let Some(value) = code.checked_sub(1) {
            let left = x - width / 2.0;
            let fill = width * f32::from(value.min(max)) / f32::from(max.max(1));
            if fill > 0.0 {
                self.rect(Rect::new(left + fill / 2.0, y, fill, 6.0), Fill::Progress);
            }
            self.rect(Rect::new(left + fill, y, 16.0, 20.0), Fill::Handle);
        }
    }

    fn materials(&mut self, start: usize, defs: &[Def]) {
        const HEIGHT: f32 = 160.0;
        let mut index = start;
        for row in defs.chunk_by(|a, b| a.line == b.line) {
            for col in 0..row.len() {
                let (x, w) = column(4, col);
                self.outline(Rect::new(x, self.top - HEIGHT / 2.0, w, HEIGHT));
                let material = index - start;
                let swatch = Swatch { fallback: MATERIAL[material], picture: Some(Picture::Material(material as u8)) };
                self.rect(Rect::new(x, self.top - 37.0, 52.0, 52.0), Fill::Swatch(swatch));
                self.text(Rect::new(x, self.top - 83.0, w - 20.0, 32.0), Text::CenteredField(index));
                self.pill(index, x, self.top - 128.0, w - 40.0, Text::Value(index));
                index += 1;
            }
            self.top -= HEIGHT + 12.0;
        }
    }

    fn pikmin(&mut self, start: usize) {
        const HEIGHT: f32 = 248.0;
        for col in 0..3 {
            let index = start + col;
            let (x, w) = column(3, col);
            self.outline(Rect::new(x, self.top - HEIGHT / 2.0, w, HEIGHT));
            self.text(Rect::new(x, self.top - 24.0, w - 16.0, 32.0), Text::CenteredField(index));
            let code = self.codes.get(index).copied().unwrap_or(0);
            let picture = (1..=5).contains(&code).then(|| Picture::Pikmin(code - 1));
            let fallback = PIKMIN.get(usize::from(code)).copied().unwrap_or(PIKMIN[0]);
            self.rect(Rect::new(x, self.top - 96.0, 96.0, 96.0), Fill::Swatch(Swatch { fallback, picture }));
            self.pill(index, x, self.top - 173.0, 220.0, Text::Value(index));
            self.pill(index + 3, x, self.top - 222.0, 220.0, Text::Value(index + 3));
        }
        self.top -= HEIGHT + 12.0;
        for (col, x) in [-116.0, 116.0].into_iter().enumerate() {
            let index = start + 6 + col;
            self.pill(index, x, self.top - ROW / 2.0, 218.0, Text::CenteredField(index));
        }
        self.top -= ROW;
    }
}
