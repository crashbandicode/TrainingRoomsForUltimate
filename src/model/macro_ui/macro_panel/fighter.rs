//! Which fighter plays a recording's inputs: the one it was recorded with, or the
//! CPU already on stage.
//!
//! Recordings carry inputs, so any fighter can play them. When the recorded
//! fighter differs from the settled CPU the user chooses once per explicit
//! selection. This module is value-only: the runtime computes `matches` with its
//! exact readiness predicate (a same-class Mii with different exact
//! configuration is not a match) and owns every native request.

use super::{Pad, View, PAGE};
use crate::model::recording_menu::ViewRole;

/// What a selection must do before it may play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gate {
    /// The recorded identity is already the settled CPU. Nothing to choose.
    Proceed,
    /// Play on the current CPU. No prompt, no CPU change.
    Keep,
    /// Ask once for this selection.
    Prompt,
}

/// `matches`: the recorded identity is already the settled CPU.
/// `switchable`: an exact recorded target exists to switch to; an older Mii file
/// without its exact Mii has none, so there is nothing to offer.
/// `prompt_enabled`: the persistent Fighter Prompt setting.
pub fn gate(prompt_enabled: bool, switchable: bool, matches: bool) -> Gate {
    if matches {
        Gate::Proceed
    } else if !prompt_enabled || !switchable {
        Gate::Keep
    } else {
        Gate::Prompt
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Safe default: inputs play on the current CPU, which is never reloaded.
    Keep,
    /// Load the recorded fighter through the existing exact-fighter route.
    Switch,
}

/// The roles the clip editor's question switches to the capture's fighters. Neither is "None".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Roles { pub player: bool, pub cpu: bool }

/// One role of the clip editor's question: the capture's fighter for it, and the fighter it has now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Side { pub role: ViewRole, pub recorded: String, pub current: String }

/// The clip editor's question. `plays`: the role the macro is made for (the role in view) and the selected track's
/// fighter. `other`: the other role and the capture's other fighter, only when that role's fighter differs from it too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipAsk { pub plays: Side, pub other: Option<Side> }

/// Which selection owns the prompt. The runtime routes the result by origin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Named library load. The UI keeps the candidate and applies the choice.
    Named,
    /// Replay clip/track selection. The clip editor keeps the candidate.
    Clip,
    /// A chosen combo (SPEC-input-07 §4a): the question is about Player 1's
    /// fighter, and the combos UI keeps the candidate.
    Combo,
    /// A recording, a combo drill, or a chain's macro 1. The recording worker keeps the candidate.
    Recording,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    None,
    Chose(Choice),
    Roles(Roles),
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prompt {
    origin: Origin,
    /// The side the inputs play on; `current` is its fighter.
    side: ViewRole,
    revision: u64,
    recorded: String,
    current: String,
    cursor: usize,
    clip: Option<ClipAsk>,
}

const ROWS: [(&str, Choice); 2] = [
    ("Keep current fighter", Choice::Keep),
    ("Switch to recorded fighter", Choice::Switch),
];

impl Prompt {
    /// `revision` is the owning selection's revision. The caller drops a prompt
    /// whose revision is no longer current. The cursor starts on Keep.
    pub fn new(origin: Origin, side: ViewRole, revision: u64, recorded: String, current: String) -> Self {
        Self { origin, side, revision, recorded, current, cursor: 0, clip: None }
    }

    pub fn clip(revision: u64, ask: ClipAsk) -> Self {
        Self { origin: Origin::Clip, side: ask.plays.role, revision, recorded: String::new(), current: String::new(), cursor: 0, clip: Some(ask) }
    }

    fn clip_rows(&self) -> Vec<(&'static str, Roles)> {
        let Some(ask) = &self.clip else { return Vec::new() };
        let player = ask.plays.role == ViewRole::Player || ask.other.as_ref().is_some_and(|side| side.role == ViewRole::Player);
        let cpu = ask.plays.role == ViewRole::Cpu || ask.other.as_ref().is_some_and(|side| side.role == ViewRole::Cpu);
        let mut rows = vec![("None", Roles::default())];
        if player { rows.push(("Just P1", Roles { player: true, cpu: false })); }
        if cpu { rows.push(("Just CPU", Roles { player: false, cpu: true })); }
        if player && cpu { rows.push(("Both", Roles { player: true, cpu: true })); }
        rows
    }

    /// The bridge reads the same highlighted answer as Confirm, including the role-specific clip rows.
    pub fn bridge_question(&self) -> (&'static str, &'static str) {
        let kind = match self.origin {
            Origin::Named => "fighter.named",
            Origin::Combo => "fighter.combo",
            Origin::Recording => "fighter.recording",
            Origin::Clip => return ("fighter.clip", self.clip_rows()[self.cursor].0),
        };
        (kind, match self.choice() { Choice::Keep => "keep", Choice::Switch => "switch" })
    }

    pub fn origin(&self) -> Origin {
        self.origin
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn choice(&self) -> Choice {
        ROWS[self.cursor].1
    }

    pub fn on_pad(&mut self, pad: Pad) -> Outcome {
        if self.clip.is_some() {
            let rows = self.clip_rows();
            match pad {
                Pad::Left | Pad::Up => self.cursor = crate::model::menu::stepped(self.cursor, rows.len(), false),
                Pad::Right | Pad::Down => self.cursor = crate::model::menu::stepped(self.cursor, rows.len(), true),
                Pad::Confirm => return Outcome::Roles(rows[self.cursor].1),
                Pad::Back => return Outcome::Cancelled,
                Pad::Extra | Pad::Rename => {}
            }
            return Outcome::None;
        }
        match pad {
            Pad::Left | Pad::Up => self.cursor = crate::model::menu::stepped(self.cursor, ROWS.len(), false),
            Pad::Right | Pad::Down => self.cursor = crate::model::menu::stepped(self.cursor, ROWS.len(), true),
            Pad::Confirm => return Outcome::Chose(self.choice()),
            Pad::Back => return Outcome::Cancelled,
            Pad::Extra | Pad::Rename => {}
        }
        Outcome::None
    }

    pub fn view(&self) -> View {
        let mut labels = vec![String::new(); PAGE];
        if let Some(ask) = &self.clip {
            for (label, (text, _)) in labels.iter_mut().zip(self.clip_rows()) {
                *label = text.to_owned();
            }
            let role = |role| match role { ViewRole::Player => ("Player 1", "Player 1", "P1", "ZL + L"), ViewRole::Cpu => ("the CPU", "The CPU", "CPU", "ZL + R") };
            let (plays, capital, plays_short, plays_key) = role(ask.plays.role);
            let first = format!("The macro is for {plays} and plays {}'s moves. {capital} is {}.", ask.plays.recorded, ask.plays.current);
            let second = if let Some(other) = &ask.other {
                let (_, _, other_short, other_key) = role(other.role);
                format!("Switch to the recording's fighters? {plays_short}: {} · {other_short}: {}. {plays_key} / {other_key} switch later.", ask.plays.recorded, other.recorded)
            } else {
                format!("Switch {plays} to {}? {plays_key} switches later.", ask.plays.recorded)
            };
            return View { title: "Fighter Mismatch".to_owned(), footer: format!("{first}\n{second}"), labels, selected: self.cursor };
        }
        for (label, (text, _)) in labels.iter_mut().zip(ROWS) {
            *label = text.to_owned();
        }
        let footer = match self.origin {
            Origin::Combo => format!(
                "Recorded on {} · P1 is {}\nThe combo is graded the same on either. A chooses, B cancels.",
                self.recorded, self.current
            ),
            Origin::Named | Origin::Clip | Origin::Recording => format!(
                "Recorded {} · current {} {}\nInputs are the same either way. A chooses, B cancels.",
                self.recorded, self.side.label(), self.current
            ),
        };
        View {
            title: "Fighter Mismatch".to_owned(),
            footer,
            labels,
            selected: self.cursor,
        }
    }
}

#[cfg(test)]
mod tests {
    lib_unit_tests! {
    use super::*;

    #[test]
    fn f2_fighter_prompt_wraps() {
        let mut prompt = Prompt::new(Origin::Recording, ViewRole::Cpu, 1, "Mario".into(), "Kirby".into());
        assert_eq!(prompt.choice(), Choice::Keep);
        assert_eq!(prompt.on_pad(Pad::Up), Outcome::None);
        assert_eq!(prompt.choice(), Choice::Switch);
        assert_eq!(prompt.on_pad(Pad::Down), Outcome::None);
        assert_eq!(prompt.choice(), Choice::Keep);
        assert_eq!(prompt.on_pad(Pad::Left), Outcome::None);
        assert_eq!(prompt.choice(), Choice::Switch);
        assert_eq!(prompt.on_pad(Pad::Right), Outcome::None);
        assert_eq!(prompt.choice(), Choice::Keep);
    }

    fn side(role: ViewRole, recorded: &str, current: &str) -> Side {
        Side { role, recorded: recorded.into(), current: current.into() }
    }

    #[test]
    fn clip_prompt_offers_only_applicable_roles_and_wraps() {
        let cpu = side(ViewRole::Cpu, "Kirby", "Hero");
        let player = side(ViewRole::Player, "Hero", "Kirby");
        for (ask, expected) in [
            (ClipAsk { plays: cpu.clone(), other: None }, vec![("None", Roles::default()), ("Just CPU", Roles { player: false, cpu: true })]),
            (ClipAsk { plays: player.clone(), other: None }, vec![("None", Roles::default()), ("Just P1", Roles { player: true, cpu: false })]),
            (ClipAsk { plays: cpu.clone(), other: Some(player.clone()) }, vec![
                ("None", Roles::default()), ("Just P1", Roles { player: true, cpu: false }),
                ("Just CPU", Roles { player: false, cpu: true }), ("Both", Roles { player: true, cpu: true })]),
        ] {
            let mut prompt = Prompt::clip(7, ask.clone());
            assert_eq!(prompt.view().selected, 0);
            assert_eq!(prompt.view().labels.iter().take(expected.len()).map(String::as_str).collect::<Vec<_>>(),
                expected.iter().map(|row| row.0).collect::<Vec<_>>());
            assert!(prompt.view().labels[expected.len()..].iter().all(String::is_empty));
            assert_eq!(prompt.on_pad(Pad::Up), Outcome::None);
            assert_eq!(prompt.view().selected, expected.len() - 1);
            assert_eq!(prompt.on_pad(Pad::Down), Outcome::None);
            assert_eq!(prompt.view().selected, 0);
            assert_eq!(prompt.on_pad(Pad::Left), Outcome::None);
            assert_eq!(prompt.view().selected, expected.len() - 1);
            assert_eq!(prompt.on_pad(Pad::Right), Outcome::None);
            assert_eq!(prompt.view().selected, 0);
            for (index, (_, roles)) in expected.iter().enumerate() {
                let mut probe = Prompt::clip(7, ask.clone());
                for _ in 0..index { probe.on_pad(Pad::Down); }
                assert_eq!(probe.on_pad(Pad::Confirm), Outcome::Roles(*roles));
            }
            assert_eq!(prompt.on_pad(Pad::Back), Outcome::Cancelled);
        }
    }

    #[test]
    fn clip_prompt_footers_name_the_role_and_later_keys() {
        let cpu = side(ViewRole::Cpu, "Kirby", "Hero");
        let player = side(ViewRole::Player, "Hero", "Kirby");
        let prompt = Prompt::clip(1, ClipAsk { plays: cpu.clone(), other: Some(player.clone()) });
        assert_eq!(prompt.view().footer, "The macro is for the CPU and plays Kirby's moves. The CPU is Hero.\nSwitch to the recording's fighters? CPU: Kirby · P1: Hero. ZL + R / ZL + L switch later.");
        let prompt = Prompt::clip(1, ClipAsk { plays: cpu, other: None });
        assert_eq!(prompt.view().footer, "The macro is for the CPU and plays Kirby's moves. The CPU is Hero.\nSwitch the CPU to Kirby? ZL + R switches later.");
        let prompt = Prompt::clip(1, ClipAsk { plays: player, other: None });
        assert_eq!(prompt.view().footer, "The macro is for Player 1 and plays Hero's moves. Player 1 is Kirby.\nSwitch Player 1 to Hero? ZL + L switches later.");
    }
    }
}
