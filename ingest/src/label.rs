//! What a position's label allows: its legal single choices, and which of them fit what the log shows. The
//! allowed set of a position is `{c in legal(po) : fits(label, c, ..)}`.

use crate::follow::{Aim, Choice, Label, Why, BROUGHT};
use cg_engine::sim::battle::STRUGGLE;
use cg_engine::sim::data::*;
use cg_engine::sim::doubles::{PosChoice, PosKind, PosOptions};
use cg_engine::sim::state::State;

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
