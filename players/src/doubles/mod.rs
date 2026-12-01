//! Doubles players (DD11) on a seat's doubles view (`view`), in the doubles action layout (`layout`).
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
    pub kind: DKind,
    pub pos: u8,
    pub mask: &'a [bool; N_ACTIONS],
    /// at the right position of a turn: the action the side's left position took this step (`FORCED` for
    /// a locked move or recharge, `PASS` for none); None otherwise
    pub partner: Option<u16>,
}

impl Decision<'_> {
    pub fn legal(&self) -> impl Iterator<Item = u16> + '_ {
        (0..N_ACTIONS as u16).filter(move |&a| self.mask[a as usize])
    }
    pub fn first_legal(&self) -> Option<u16> {
        self.legal().next()
    }
}

/// Something that chooses for one seat from what that seat knows. Returns an action inside the mask.
pub trait DoublesPlayer: Send {
    fn name(&self) -> &'static str;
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
