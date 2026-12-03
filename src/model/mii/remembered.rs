//! Accepted lobby choices contain values only, never native binding/resource authority.
use crate::engine::mii::lifetime::Configuration;
use crate::engine::swap::trio::TrioFighter;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Value<F, P> {
    pub fighter: F,
    pub forms: P,
    pub cursor: Option<usize>,
    pub configuration: Option<Configuration>,
    pub costume: Option<u8>,
    pub owned: bool,
    pub original: bool,
}

impl<F: PartialEq, P: PartialEq> Value<F, P> {
    pub fn ordinary(fighter: F, forms: P, cursor: Option<usize>) -> Self {
        Self { fighter, forms, cursor, configuration: None, costume: None, owned: false, original: false }
    }

    /// Original slot0 remains the newly captured native origin. A differing remembered
    /// value is restored explicitly rather than silently replaced by that new origin.
    pub fn matches_original(
        &self,
        fighter: F,
        forms: P,
        configuration: Option<Configuration>,
        costume: Option<u8>,
    ) -> bool {
        self.original && self.fighter == fighter && self.forms == forms
            && self.configuration == configuration && self.costume == costume
    }
}

impl<P> Value<TrioFighter, P> {
    /// Capture the settled palette for a supported form while retaining the relative fighter choice.
    pub fn with_costume(mut self, costume: u8) -> Self {
        if let Some(fighter) = TrioFighter::at_costume(self.fighter.kind(), costume)
            .filter(|fighter| fighter.form().is_some())
        {
            self.fighter = fighter;
            self.costume = Some(costume);
        }
        self
    }

    pub fn requested_costume(&self, inherited: u8) -> Option<u8> {
        self.costume.or_else(|| self.fighter.requested_costume(inherited))
    }
}
