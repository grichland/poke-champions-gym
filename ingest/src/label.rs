//! What a position's label allows: its legal single choices, and which of them fit what the log shows. The
//! allowed set of a position is `{c in legal(po) : fits(label, c, ..)}`. A seat's label (`seat_label`) carries
//! the two positions' sets to the seat's legal pairs.

use crate::follow::{Aim, Choice, Decision, Label, Why, BROUGHT};
use cg_engine::sim::battle::STRUGGLE;
use cg_engine::sim::data::*;
use cg_engine::sim::doubles::{DSideOptions, PosChoice, PosKind, PosOptions};
use cg_engine::sim::options::Kind as OptKind;
use cg_engine::sim::state::State;
use players::doubles::layout::{pair as layout_pair, pair_mask, pos_choice, N_PAIRS, N_TURN, SWITCH0};

/// Every choice a position may make.
pub fn legal(po: &PosOptions) -> Vec<PosChoice> {
    let mut v = Vec::new();
    match po.kind {
        PosKind::Pass => v.push(PosChoice::Pass),
        PosKind::Switch => {
            for (s, &ok) in po.switches.iter().enumerate() {
                if ok {
                    v.push(PosChoice::Switch(s as u8));
                }
            }
            if po.pass {
                v.push(PosChoice::Pass);
            }
        }
        PosKind::Move => {
            if po.struggle || po.forced.is_some() {
                v.push(PosChoice::Move { index: STRUGGLE, mega: false, target: 0 });
            } else {
                for i in 0..4 {
                    if !po.moves[i] {
                        continue;
                    }
                    for t in po.target_list(i) {
                        v.push(PosChoice::Move { index: i as u8, mega: false, target: t });
                        if po.mega {
                            v.push(PosChoice::Move { index: i as u8, mega: true, target: t });
                        }
                    }
                }
            }
            for (s, &ok) in po.switches.iter().enumerate() {
                if ok {
                    v.push(PosChoice::Switch(s as u8));
                }
            }
        }
    }
    v
}

/// The move a move choice names, at a position of a State.
pub fn move_of(s: &State, side: usize, pos: usize, po: &PosOptions, index: u8) -> Option<MoveId> {
    if index == STRUGGLE {
        return match po.forced {
            Some(name) => MoveId::from_id(name),
            None => Some(moves::STRUGGLE),
        };
    }
    let slot = s.sides.get(side)?.slot_at(pos)?;
    s.sides[side].mons.get(slot)?.moves.get(index as usize).map(|m| m.id)
}

/// A legal choice `c` of the position fits what the label shows (`picks`: the side's roster index by brought
/// slot, for a switch).
pub fn fits(l: &Label, c: PosChoice, s: &State, side: usize, pos: usize, po: &PosOptions, picks: &[u8; BROUGHT]) -> bool {
    match (l.choice, c) {
        (Choice::Any, _) => true,
        (Choice::Pass, PosChoice::Pass) => true,
        (Choice::Switch(r), PosChoice::Switch(slot)) => picks.get(slot as usize) == Some(&r),
        (Choice::AnyMove { mega }, PosChoice::Move { mega: m, .. }) => mega.map_or(true, |x| x == m),
        (Choice::Move { mv, aim, mega }, PosChoice::Move { index, mega: m, target }) => {
            m == mega
                && move_of(s, side, pos, po, index) == Some(mv)
                && match aim {
                    Aim::Any => true,
                    Aim::At(t) => t == target,
                }
        }
        _ => false,
    }
}

/// The rules under which the log shows the choice itself.
pub fn shows_one(w: Why) -> bool {
    matches!(w, Why::Shown | Why::NoTargetChoice | Why::Revived)
}

// --------------------------------------------------------------------------------------------- seat labels

/// Single actions of one position (the turn layout: moves, Mega moves, switches, pass).
pub const N_SINGLE: usize = N_TURN;

/// What a seat's label is read against: the State at the decision, the side's true options and pair mask, the
/// side's roster index by brought slot, and by brought slot the members never seen (completed).
pub struct Ctx<'a> {
    pub state: &'a State,
    pub side: usize,
    pub opts: &'a DSideOptions,
    pub mask: &'a [bool; N_PAIRS],
    pub picks: &'a [u8; BROUGHT],
    pub completed: &'a [bool; BROUGHT],
}

/// Why a seat's label meets no legal pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Miss {
    /// No legal single of the left position fits its label.
    Left,
    Right,
    /// Both positions have fitting singles, but no legal pair joins them.
    NoPair,
    /// The label names a member never seen.
    NamesCompleted,
}

/// How much of a seat's decision its label fixes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Class {
    /// One pair.
    Full,
    Part,
    /// Every legal pair.
    Unseen,
}

/// The allowed singles of each position of a seat (only singles of some legal pair), the pair when each set
/// holds one single, and the counting words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeatLabel {
    pub left: [bool; N_SINGLE],
    pub right: [bool; N_SINGLE],
    pub pair: Option<u16>,
    pub class: Class,
    /// The filled-in switches left no legal pair: every legal pair is allowed.
    pub widened: bool,
    /// A position whose set holds one single, and one whose set holds every legal single of it.
    pub pos_known: [bool; 2],
    pub pos_unseen: [bool; 2],
}

/// The legal pairs of a side.
pub fn mask_of(opts: &DSideOptions) -> [bool; N_PAIRS] {
    pair_mask(opts)
}

/// The seat is asked: its side is deciding and has two or more legal pairs.
pub fn asked(opts: &DSideOptions, mask: &[bool; N_PAIRS]) -> bool {
    matches!(opts.kind, OptKind::Turn | OptKind::Replace) && mask.iter().filter(|x| **x).nth(1).is_some()
}

fn pairs_in(left: &[bool; N_SINGLE], right: &[bool; N_SINGLE], mask: &[bool; N_PAIRS]) -> usize {
    (0..N_PAIRS).filter(|&p| mask[p] && left[p / N_SINGLE] && right[p % N_SINGLE]).count()
}

fn only(s: &[bool; N_SINGLE]) -> Option<u16> {
    let mut it = (0..N_SINGLE).filter(|&a| s[a]);
    match (it.next(), it.next()) {
        (Some(a), None) => Some(a as u16),
        _ => None,
    }
}

/// The label of one seat at a decision: what the log shows of each position, carried to the legal pairs.
/// Switches to members never seen are not allowed unless that leaves no legal pair (then every legal pair is).
pub fn seat_label(dec: &Decision, cx: &Ctx) -> Result<SeatLabel, Miss> {
    let labels = dec.labels.get(cx.side).ok_or(Miss::Left)?;
    for l in labels {
        if let Choice::Switch(r) = l.choice {
            if (0..BROUGHT).any(|s| cx.completed[s] && cx.picks[s] == r) {
                return Err(Miss::NamesCompleted);
            }
        }
    }
    let mut legal = [[false; N_SINGLE]; 2];
    for p in (0..N_PAIRS).filter(|&p| cx.mask[p]) {
        legal[0][p / N_SINGLE] = true;
        legal[1][p % N_SINGLE] = true;
    }
    let mut sets = [[false; N_SINGLE]; 2];
    for pos in 0..2 {
        let po = &cx.opts.pos[pos];
        for a in (0..N_SINGLE).filter(|&a| legal[pos][a]) {
            sets[pos][a] = pos_choice(po, a as u16).map_or(false, |c| fits(&labels[pos], c, cx.state, cx.side, pos, po, cx.picks));
        }
    }
    if !sets[0].iter().any(|x| *x) {
        return Err(Miss::Left);
    }
    if !sets[1].iter().any(|x| *x) {
        return Err(Miss::Right);
    }
    if pairs_in(&sets[0], &sets[1], cx.mask) == 0 {
        return Err(Miss::NoPair);
    }
    let mut post = sets;
    for s in (0..BROUGHT).filter(|&s| cx.completed[s]) {
        post[0][SWITCH0 as usize + s] = false;
        post[1][SWITCH0 as usize + s] = false;
    }
    let widened = pairs_in(&post[0], &post[1], cx.mask) == 0;
    let [left, right] = if widened { legal } else { post };
    let pair = match (only(&left), only(&right)) {
        (Some(l), Some(r)) => Some(layout_pair(l, r)),
        _ => None,
    };
    let all = cx.mask.iter().filter(|x| **x).count();
    let class = if pairs_in(&left, &right, cx.mask) == all {
        Class::Unseen
    } else if pair.is_some() {
        Class::Full
    } else {
        Class::Part
    };
    let pos_known = [only(&left).is_some(), only(&right).is_some()];
    let pos_unseen = [left == legal[0], right == legal[1]];
    Ok(SeatLabel { left, right, pair, class, widened, pos_known, pos_unseen })
}

#[cfg(test)]
mod tests {
    use super::*;
    use cg_engine::sim::doubles::LOCS;

    fn lab(choice: Choice, why: Why) -> Label {
        Label { choice, why }
    }

    /// A position offered moves 0 and 2 (move 0 at either foe, move 2 with no target), Mega Evolution and a
    /// switch to slot 3.
    fn options() -> PosOptions {
        let mut po = PosOptions { kind: PosKind::Move, mega: true, ..Default::default() };
        po.moves[0] = true;
        po.moves[2] = true;
        let foes = LOCS.iter().enumerate().filter(|(_, &l)| l == 1 || l == 2).fold(0u8, |b, (k, _)| b | (1 << k));
        po.targets[0] = foes;
        po.switches[3] = true;
        po
    }

    #[test]
    fn the_legal_choices_of_a_move_position() {
        let po = options();
        let v = legal(&po);
        let moves = v.iter().filter(|c| matches!(c, PosChoice::Move { .. })).count();
        let switches: Vec<&PosChoice> = v.iter().filter(|c| matches!(c, PosChoice::Switch(_))).collect();
        assert_eq!(switches, vec![&PosChoice::Switch(3)]);
        // two targets of move 0 and the one entry of move 2, each with and without Mega Evolution
        assert_eq!(moves, (po.target_list(0).len() + po.target_list(2).len()) * 2);
        let pass = PosOptions { kind: PosKind::Pass, ..Default::default() };
        assert_eq!(legal(&pass), vec![PosChoice::Pass]);
        let forced = PosOptions { kind: PosKind::Move, struggle: true, ..Default::default() };
        assert_eq!(legal(&forced), vec![PosChoice::Move { index: STRUGGLE, mega: false, target: 0 }]);
    }

    #[test]
    fn what_each_label_allows() {
        let po = options();
        let s = State::default();
        let picks = [4, 1, 0, 5];
        let fit = |l: &Label, c: PosChoice| fits(l, c, &s, 0, 0, &po, &picks);
        let sw = PosChoice::Switch(3);
        let mv = PosChoice::Move { index: 0, mega: true, target: 1 };
        assert!(fit(&lab(Choice::Any, Why::NeverPlayed), sw));
        assert!(fit(&lab(Choice::Switch(5), Why::Shown), sw));
        assert!(!fit(&lab(Choice::Switch(0), Why::Shown), sw));
        assert!(fit(&lab(Choice::AnyMove { mega: Some(true) }, Why::NotActed), mv));
        assert!(!fit(&lab(Choice::AnyMove { mega: Some(false) }, Why::NotActed), mv));
        assert!(!fit(&lab(Choice::AnyMove { mega: None }, Why::NotActed), sw));
        assert!(fit(&lab(Choice::Pass, Why::Empty), PosChoice::Pass));
        assert!(!fit(&lab(Choice::Pass, Why::Empty), sw));
        // a State with no Pokémon at the position: no move of a slot is known, Struggle is
        let shown = lab(Choice::Move { mv: moves::PROTECT, aim: Aim::Any, mega: true }, Why::Shown);
        assert!(!fit(&shown, mv));
        assert_eq!(move_of(&s, 0, 0, &po, STRUGGLE), Some(moves::STRUGGLE));
        assert_eq!(move_of(&s, 5, 0, &po, 0), None);
        assert!(shows_one(Why::Shown) && shows_one(Why::NoTargetChoice) && shows_one(Why::Revived));
        assert!(!shows_one(Why::Retargeted) && !shows_one(Why::NeverPlayed));
    }
}
