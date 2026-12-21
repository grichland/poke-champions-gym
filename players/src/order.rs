//! Turn order for the players: which of two moves surely goes first this turn (Showdown's speedSort
//! of the move actions). The order is priority with its fractional part, then effective speed (Trick
//! Room reverses it), a tie at random. It is read at the start of the turn, after Mega Evolution: the
//! move's priority and the speed are those of the form it moves as, while the fractional part (Stall,
//! Mycelium Might, Quick Draw, Quick Claw) is set when the action is chosen, so it comes from the form
//! before Mega Evolving.

use crate::estimate::priority;
use crate::view::{speed_range, Fighter, FieldView};
use cg_engine::sim::data::*;

/// Fractional priorities, in tenths, the action of `f` (as chosen, before Mega Evolving) using `mv` can
/// take: (lowest, highest). Stall: -1 for every move; Mycelium Might: -1 for status moves; Quick Draw (non-
/// status moves, 30%) and Quick Claw (20%, not with Mycelium Might on a status move) may make it +1.
pub fn frac_priority(f: &Fighter, mv: MoveId) -> (i8, i8) {
    let status = mv.data().category == Category::Status;
    let ab = f.ab();
    let fixed = if ab == "stall" || (ab == "myceliummight" && status) { -1 } else { 0 };
    let random = (ab == "quickdraw" && !status) || (f.it() == "quickclaw" && !(ab == "myceliummight" && status));
    if random {
        (fixed.min(1), 1)
    } else {
        (fixed, fixed)
    }
}

/// One side's move action this turn.
#[derive(Clone, Copy, Debug)]
pub struct Act<'a> {
    /// The user as chosen (it sets the fractional priority and its item).
    pub before: &'a Fighter,
    /// The form it moves as: its Mega form when it Mega Evolves this turn, else `before`.
    pub moves_as: &'a Fighter,
    /// The move used.
    pub mv: MoveId,
}

impl<'a> Act<'a> {
    /// The action of `f` using `mv` without Mega Evolving.
    pub fn plain(f: &'a Fighter, mv: MoveId) -> Act<'a> {
        Act { before: f, moves_as: f, mv }
    }
    /// (lowest, highest) priority in tenths and the (lowest, highest) speed key (negated under Trick
    /// Room); the speeds differ when an Unburden the Battle cannot date may be doubling the speed.
    fn key(&self, field: &FieldView) -> (i32, i32, i64, i64) {
        let p = priority(self.moves_as, self.mv, field) as i32 * 10;
        let (lo, hi) = frac_priority(self.before, self.mv);
        let (s, s2) = speed_range(self.moves_as, field);
        let (s, s2) = (s as i64, s2 as i64);
        let (slo, shi) = if field.trick_room { (-s2, -s) } else { (s, s2) };
        (p + lo as i32, p + hi as i32, slo, shi)
    }
}

/// (surely before, surely after) of action `a` against action `b`. Equal priority and speed: neither.
pub fn pair_order(field: &FieldView, a: Act, b: Act) -> (bool, bool) {
    let (alo, ahi, aslo, ashi) = a.key(field);
    let (blo, bhi, bslo, bshi) = b.key(field);
    let first = alo > bhi || (alo == bhi && aslo > bshi);
    let last = ahi < blo || (ahi == blo && ashi < bslo);
    (first, last)
}

/// (first for sure, last for sure) of `me` using `mv` against every move in `foe_moves` of the opposing
/// `foe`. `me_mega`: our Mega form when the move is used with Mega Evolution (None: no Mega). `foe_mega`:
/// their Mega form when they may Mega Evolve this turn: a flag then holds for both their forms. No foe
/// moves: (false, false).
pub fn turn_order(
    field: &FieldView,
    me: &Fighter,
    me_mega: Option<&Fighter>,
    mv: MoveId,
    foe: &Fighter,
    foe_mega: Option<&Fighter>,
    foe_moves: &[MoveId],
) -> (bool, bool) {
    let ours = Act { before: me, moves_as: me_mega.unwrap_or(me), mv };
    let mut any = false;
    let (mut first, mut last) = (true, true);
    for &fm in foe_moves.iter().filter(|m| !m.is_none()) {
        for form in [Some(foe), foe_mega].into_iter().flatten() {
            let (f, l) = pair_order(field, ours, Act { before: foe, moves_as: form, mv: fm });
            first &= f;
            last &= l;
            any = true;
        }
    }
    (first && any, last && any)
}
