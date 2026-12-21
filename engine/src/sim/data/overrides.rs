//! Table fields a ruleset changes that a battle takes when it starts (data/rulesets/*.json `overrides`).
//! Everything not listed here comes from the static tables.

use super::MoveId;

/// A ruleset's changes to the static tables.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Overrides {
    /// (move, max PP) for moves whose maximum PP differs from the table.
    pub max_pp: Vec<(MoveId, u8)>,
}

/// No changes: the tables as generated.
pub static NO_OVERRIDES: Overrides = Overrides { max_pp: Vec::new() };

impl Overrides {
    /// Nothing changed.
    pub fn is_empty(&self) -> bool {
        self.max_pp.is_empty()
    }

    /// The maximum PP a move slot starts with.
    #[inline]
    pub fn max_pp(&self, mv: MoveId) -> u8 {
        match self.max_pp.iter().find(|x| x.0 == mv) {
            Some(x) => x.1,
            None => mv.data().max_pp,
        }
    }
}
