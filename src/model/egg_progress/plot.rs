//! Worker-side projection into the menu's existing stripe and tile-label panes. Indices are
//! stable across queries: hide unused slots rather than leaving bars from the previous fighter.
use super::{browse::Page, Hitbox, Rule, View, CELLS};
use crate::model::{frame::Text, panes::Area};
use core::fmt::{self, Write};

pub const BARS: usize = 20;
pub const STRIPES: usize = BARS + CELLS;
const _: () = assert!(STRIPES <= 2 * crate::model::panes::TILES && CELLS <= crate::model::panes::TILES);

#[derive(Clone, Copy, Debug)]
pub struct Cell { pub area: Area, pub label: Text<28> }

pub struct Plot {
    pub bars: [Option<Area>; BARS], pub cells: [Option<Cell>; CELLS], pub title: Text<120>,
    pub summary: Text<120>, pub axes: Text<120>,
}

struct Value(Option<f64>, View);
impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.0, self.1) {
            (None, _) => f.write_str("—"), (Some(v), View::Speed) => write!(f, "{v:.1}f"),
            (Some(v), View::Accuracy) => write!(f, "{:.1}%", v * 100.),
        }
    }
}

impl Plot {
    /// Both boxes are in menu coordinates (positive y up). The renderer supplies the free
    /// rectangles inside its panel so the same code works with either console layout.
    pub fn new(page: &Page, fighter_name: &str, bars: Area, map: Area) -> Self {
        let mut p = Self { bars: [None; BARS], cells: [None; CELLS], title: Text::new(), summary: Text::new(), axes: Text::new() };
        let f = page.filter;
        let chart = &page.chart;
        let rule = match f.rule { Rule::Any => "Any hit", Rule::Selected => "Selected hitbox", Rule::Quiz => "Quiz" };
        let (view, direction) = match f.view { View::Speed => ("Speed", "lower is better"), View::Accuracy => ("Accuracy", "higher is better") };
        let _ = write!(p.title, "{fighter_name} · {rule} · {view}");
        match f.hitbox {
            Some(Hitbox::Trace(_)) if !page.caption.is_empty() => { let _ = write!(p.title, " · {}", page.caption); }
            Some(Hitbox::Trace(k)) => { let _ = write!(p.title, " · {:x} slot {}", k.motion, k.slot); }
            Some(Hitbox::Unassigned) => { let _ = p.title.write_str(" · Unassigned"); }
            None => { let _ = p.title.write_str(" · All hitboxes"); }
            _ => {}
        }
        let latest = chart.recent.back().map(|s| s.1);
        let _ = write!(p.summary, "Best {}   Latest {}   First {}: {}", Value(chart.best, f.view), Value(latest, f.view),
            chart.first.len(), Value(chart.baseline(), f.view));
        if let Some((first, last)) = chart.recent.front().zip(chart.recent.back()) {
            let _ = write!(p.axes, "Sessions {}–{} · {direction}", first.0, last.0);
        } else { let _ = write!(p.axes, "No matching {view} samples"); }
        let tick = bars.w / BARS as f32;
        let ceiling = if f.view == View::Accuracy { 1. } else { chart.recent.iter().map(|s| s.1).fold(0., f64::max) };
        for (i, &(_, y)) in chart.recent.iter().enumerate() {
            // A zero sample still has a one-pixel baseline mark. A missing session has no bar.
            let h = if ceiling == 0. { 1. } else { ((y / ceiling) as f32 * bars.h).max(1.) };
            p.bars[i] = Some(Area { x: bars.x - bars.w / 2. + (i as f32 + 0.5) * tick,
                y: bars.y - (bars.h - h) / 2., w: tick * 0.8, h });
        }
        if let Some(scores) = page.map {
            let (cw, ch) = (map.w / 5., map.h / 3.);
            for (i, score) in scores.into_iter().enumerate() {
                // Offstage appears as two flanking cells, only where a score has been observed.
                if i >= 9 && score.is_none() { continue; }
                let (x, y) = match i { 9 => (0, 1), 10 => (4, 1), _ => (1 + i % 3, i / 3) };
                let mut label = Text::new();
                if i >= 9 { let _ = label.write_str(if i == 9 { "Off L " } else { "Off R " }); }
                let _ = write!(label, "{}", Value(score.map(|m| m.score), f.view));
                p.cells[i] = Some(Cell { area: Area { x: map.x + (x as f32 - 2.) * cw, y: map.y + (y as f32 - 1.) * ch,
                    w: cw * 0.95, h: ch * 0.9 }, label });
            }
        } else if f.hitbox.is_none() { let _ = p.axes.write_str(" · L/R: pick a hitbox for its map"); }
        p
    }
}
