//! Doubles players (PROJECT.md DD11) on a seat's doubles view (`view`), in the doubles action layout
//! (`layout`).
//! Built in: `random`, `max_damage` and `tower`.

pub mod layout;
pub mod max_damage;
pub mod random;
pub mod tower;
pub mod view;

use crate::Rng;
use layout::{DKind, N_ACTIONS};
use view::DView;

/// One pending decision: its kind, the position asked (0 left, 1 right; 0 at preview) and its mask (for a
/// turn or replace only the first 45 entries are used; at preview all 90 are legal).
#[derive(Clone, Copy, Debug)]
pub struct Decision<'a> {
    /// Preview, turn or replace.
    pub kind: DKind,
    /// The position asked: 0 left, 1 right (0 at preview).
    pub pos: u8,
    /// The legal actions.
    pub mask: &'a [bool; N_ACTIONS],
    /// At the right position of a turn: what the side's left position does this step, as an action (a
    /// locked move at its real slot and kept target; `PASS` when it uses none of its move slots: no
    /// Pokémon, recharging, Struggle, a forced move outside them). None otherwise.
    pub partner: Option<u16>,
    /// The asked position's only move is Struggle or a move outside its slots (recharge): action 2
    /// alone.
    pub forced: bool,
}

impl Decision<'_> {
    /// The legal actions, in increasing order.
    pub fn legal(&self) -> impl Iterator<Item = u16> + '_ {
        (0..N_ACTIONS as u16).filter(move |&a| self.mask[a as usize])
    }
    /// The lowest legal action, if any.
    pub fn first_legal(&self) -> Option<u16> {
        self.legal().next()
    }
}

/// Something that chooses for one seat from what that seat knows. Returns an action inside the mask.
pub trait DoublesPlayer: Send {
    /// The player's registry name (one of [`NAMES`] for the built-in ones).
    fn name(&self) -> &'static str;
    /// The action for decision `d` of the seat whose view is `v`; inside `d.mask`.
    fn choose(&mut self, v: &DView, d: &Decision, rng: &mut Rng) -> u16;
}

/// Every built-in doubles player's name.
pub const NAMES: [&str; 3] = ["random", "max_damage", "tower"];

/// A built-in doubles player by name.
pub fn by_name(name: &str) -> Option<Box<dyn DoublesPlayer>> {
    Some(match name {
        "random" => Box::new(random::RandomDoubles),
        "max_damage" => Box::new(max_damage::MaxDamageDoubles::default()),
        "tower" => Box::new(tower::TowerDoubles),
        _ => return None,
    })
}
