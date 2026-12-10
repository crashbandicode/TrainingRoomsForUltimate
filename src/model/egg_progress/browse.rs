//! Progress screen queries run on the file worker. One scan gets the chart, the caption and the
//! next/previous historical keys. Space does not grow with the number of captures or sessions.
use super::{adaptive::{Book, Metric}, history::{self, Chart, Filter, Trend}, Hitbox, Rule, Series, View, CELLS};
use crate::model::menu::input::Button;
use std::io::{self, BufRead};

impl Filter {
    pub fn enter(fighter: i32, rule: Rule) -> Self {
        Self { fighter, rule, hitbox: (rule == Rule::Any).then_some(Hitbox::Any), view: View::Speed }
    }
}

pub struct Page {
    pub filter: Filter, pub chart: Chart, pub caption: String, pub trace_number: Option<u32>,
    /// The map is absent when this fighter has no matching key or no readable book.
    pub map: Option<[Option<Metric>; CELLS]>,
    previous: Option<Hitbox>, next: Option<Hitbox>, accuracy_run: bool,
}

impl Page {
    pub fn read(r: impl BufRead, book: Option<&Book>, mut filter: Filter) -> io::Result<Self> {
        let mut trend = Trend::new(filter);
        let (mut previous, mut next) = (None::<Hitbox>, None::<Hitbox>);
        let (mut first, mut last) = (None::<Hitbox>, None::<Hitbox>);
        let (mut accuracy_run, mut caption, mut number) = (false, String::new(), None);
        history::scan(r, |row| {
            if row.incomplete || (row.series.fighter, row.series.rule) != (filter.fighter, filter.rule) { return Ok(()); }
            let key = row.series.hitbox;
            let selected = *filter.hitbox.get_or_insert(key);
            first = Some(first.map_or(key, |k| k.min(key))); last = Some(last.map_or(key, |k| k.max(key)));
            if key < selected { previous = Some(previous.map_or(key, |k| k.max(key))); }
            if key > selected { next = Some(next.map_or(key, |k| k.min(key))); }
            if selected == key {
                accuracy_run |= row.accuracy;
                caption.clear(); caption.push_str(row.name); number = row.number;
                trend.target(row.session, row.series, row.sample, row.accuracy)?;
            }
            Ok(())
        })?;
        let map = filter.hitbox.zip(book).map(|(hitbox, b)| b.map(Series { fighter: filter.fighter, rule: filter.rule, hitbox })
            .map(|cell| cell.metric(filter.view)));
        Ok(Self { filter, chart: trend.finish(), caption, trace_number: number, map, previous: previous.or(last), next: next.or(first), accuracy_run })
    }

    /// `fighters` is the file worker's sorted save-file fighter kinds, including the current P1.
    /// A button belongs solely to Progress until Back. Opening another menu never handles it too.
    pub fn press(&self, button: Button, fighters: &[i32]) -> Action {
        let mut f = self.filter;
        match button {
            Button::B => return Action::Back,
            Button::Up | Button::Down => {
                let fighter = if button == Button::Up {
                    fighters.iter().rev().find(|&&k| k < f.fighter).or(fighters.last())
                } else { fighters.iter().find(|&&k| k > f.fighter).or(fighters.first()) };
                if let Some(&kind) = fighter.filter(|&&k| k != f.fighter) { f = Filter::enter(kind, f.rule); }
            }
            Button::Y => f = Filter::enter(f.fighter, match f.rule { Rule::Any => Rule::Selected, Rule::Selected => Rule::Quiz, Rule::Quiz => Rule::Any }),
            Button::L | Button::R if f.rule != Rule::Any => {
                f.hitbox = if button == Button::L { self.previous } else { self.next };
            }
            Button::X if self.accuracy_run || f.view == View::Accuracy => {
                f.view = if f.view == View::Speed { View::Accuracy } else { View::Speed };
            }
            _ => {}
        }
        if f == self.filter { Action::Stay } else { Action::Read(f) }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Action { Stay, Back, Read(Filter) }
