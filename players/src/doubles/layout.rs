//! The doubles action layout (PROJECT.md DD8), one number per decision.
//!
//! - turn and replace (45): `0..20` move slot m at target t as `m * 5 + t`, t = 0..4 meaning locations
//!   -2, -1, 0, +1, +2; `20..40` the same with Mega Evolution; `40..44` switch to brought slot 0..3; `44` pass.
//!   Struggle or a forced move (recharge, a locked move outside the slots) is action 2 (slot 0, location 0).
//! - preview (90): `lead_pair * 6 + back_pair`; lead pair = one of the 15 unordered pairs of roster indices
//!   in ascending order, back pair = one of the 6 unordered pairs of the remaining four in ascending order.
//!   The leads stand left and right in roster order.

use cg_engine::sim::battle::STRUGGLE;
use cg_engine::sim::doubles::{DSideOptions, PosChoice, PosKind, PosOptions};
use cg_engine::sim::state::MAX_TEAM;
use cg_engine::sim::Kind;

/// Single actions of one position at a turn or replace.
pub const N_TURN: usize = 45;
/// Team-preview actions.
pub const N_PREVIEW: usize = 90;
/// The mask length: the larger of the two layouts.
pub const N_ACTIONS: usize = N_PREVIEW;
/// The first Mega Evolution move action.
pub const MEGA0: u16 = 20;
/// The first switch action.
pub const SWITCH0: u16 = 40;
/// The pass action.
pub const PASS: u16 = 44;
/// Target location of t = 0..4.
pub const TARGET_LOCS: [i8; 5] = [-2, -1, 0, 1, 2];
/// The action of Struggle or a forced move.
pub const FORCED: u16 = 2;

/// The 15 lead pairs in ascending order.
pub const LEAD_PAIRS: [(u8, u8); 15] =
    [(0, 1), (0, 2), (0, 3), (0, 4), (0, 5), (1, 2), (1, 3), (1, 4), (1, 5), (2, 3), (2, 4), (2, 5), (3, 4), (3, 5), (4, 5)];
/// The 6 pairs of the remaining four (indices into them, ascending).
pub const BACK_PAIRS: [(u8, u8); 6] = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)];

/// What a decision asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DKind {
    /// Team preview: bring four, two of them leading.
    #[default]
    Preview,
    /// A turn's choice for one position.
    Turn,
    /// A switch the game asks for, at the end of a turn or in the middle of one.
    Replace,
}

impl DKind {
    /// 0 preview, 1 turn, 2 replace (the singles environment's codes).
    pub fn code(self) -> u8 {
        match self {
            DKind::Preview => 0,
            DKind::Turn => 1,
            DKind::Replace => 2,
        }
    }
}

/// Picks for a preview action: the two leads (left, right) then the two in the back, as roster indices.
pub fn preview_picks(action: u16) -> Option<[u8; 4]> {
    if action as usize >= N_PREVIEW {
        return None;
    }
    let (a, b) = LEAD_PAIRS[(action / 6) as usize];
    let rest: Vec<u8> = (0..6u8).filter(|&x| x != a && x != b).collect();
    let (i, j) = BACK_PAIRS[(action % 6) as usize];
    Some([a, b, rest[i as usize], rest[j as usize]])
}

/// The preview action for four distinct roster indices (two leads, then two in the back; the order within
/// each pair does not matter).
pub fn preview_action(picks: [u8; 4]) -> Option<u16> {
    if picks.iter().any(|&x| x >= 6) || (0..4).any(|i| picks[..i].contains(&picks[i])) {
        return None;
    }
    let lead = (picks[0].min(picks[1]), picks[0].max(picks[1]));
    let l = LEAD_PAIRS.iter().position(|&p| p == lead)?;
    let rest: Vec<u8> = (0..6u8).filter(|&x| x != lead.0 && x != lead.1).collect();
    let x = rest.iter().position(|&r| r == picks[2])? as u8;
    let y = rest.iter().position(|&r| r == picks[3])? as u8;
    let b = BACK_PAIRS.iter().position(|&p| p == (x.min(y), x.max(y)))?;
    Some((l * 6 + b) as u16)
}

/// A turn or replace action decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnAction {
    /// Move slot `slot` at target location `loc` (-2..=2), with Mega Evolution when `mega`.
    Move { slot: u8, loc: i8, mega: bool },
    /// Switch to brought slot 0..=3.
    Switch(u8),
    /// Pass.
    Pass,
}

/// Decodes a turn or replace action (None outside 0..45).
pub fn decode(action: u16) -> Option<TurnAction> {
    Some(match action {
        0..=39 => {
            let r = action % 20;
            TurnAction::Move { slot: (r / 5) as u8, loc: TARGET_LOCS[(r % 5) as usize], mega: action >= MEGA0 }
        }
        40..=43 => TurnAction::Switch((action - SWITCH0) as u8),
        44 => TurnAction::Pass,
        _ => return None,
    })
}

/// The action of a move slot at a target location.
pub fn move_action(slot: u8, loc: i8, mega: bool) -> u16 {
    slot as u16 * 5 + (loc + 2) as u16 + if mega { MEGA0 } else { 0 }
}

/// A target location as text: "0", "+1", "-2".
fn loc_text(loc: i8) -> String {
    match loc {
        0 => "0".into(),
        l if l > 0 => format!("+{}", l),
        l => l.to_string(),
    }
}

/// An action as text: "lead 0,3 back 1,5", "move 2 +1", "move 0 -2 mega", "switch 3", "pass".
pub fn describe(kind: DKind, action: u16) -> String {
    if kind == DKind::Preview {
        return match preview_picks(action) {
            Some(p) => format!("lead {},{} back {},{}", p[0], p[1], p[2], p[3]),
            None => format!("bad preview action {}", action),
        };
    }
    match decode(action) {
        Some(TurnAction::Move { slot, loc, mega }) => format!("move {} {}{}", slot, loc_text(loc), if mega { " mega" } else { "" }),
        Some(TurnAction::Switch(s)) => format!("switch {}", s),
        Some(TurnAction::Pass) => "pass".into(),
        None => format!("bad action {}", action),
    }
}

/// The engine choice an action stands for under a position's options (assumed inside its mask).
pub fn pos_choice(po: &PosOptions, action: u16) -> Option<PosChoice> {
    Some(match decode(action)? {
        TurnAction::Move { slot, loc, mega } => {
            if po.struggle || po.forced.is_some() {
                PosChoice::Move { index: STRUGGLE, mega: false, target: 0 }
            } else {
                PosChoice::Move { index: slot, mega, target: loc }
            }
        }
        TurnAction::Switch(s) => PosChoice::Switch(s),
        TurnAction::Pass => PosChoice::Pass,
    })
}

/// The action of an engine choice (the inverse of `pos_choice`).
pub fn choice_action(po: &PosOptions, c: PosChoice) -> u16 {
    match c {
        PosChoice::Move { index, mega, target } => {
            if index == STRUGGLE || po.struggle || po.forced.is_some() {
                FORCED
            } else {
                move_action(index, target, mega)
            }
        }
        PosChoice::Switch(s) => SWITCH0 + s as u16,
        PosChoice::Pass => PASS,
    }
}

/// The mask of one position given the side's kind and `need`, and the choices of the same side's earlier
/// positions (`earlier`, position 0 first): no second Mega Evolution, no switch to a slot already chosen,
/// and in a replace exactly `need` switches over the side (`later_switch` = positions after this one that
/// must or may switch).
pub fn pos_mask(po: &PosOptions, side_kind: Kind, need: u8, earlier: &[PosChoice], later_switch: usize) -> [bool; N_TURN] {
    let mut m = [false; N_TURN];
    let mega_taken = earlier.iter().any(|c| matches!(c, PosChoice::Move { mega: true, .. }));
    let taken = |s: usize| earlier.iter().any(|c| *c == PosChoice::Switch(s as u8));
    match po.kind {
        PosKind::Pass => m[PASS as usize] = true,
        PosKind::Move => {
            if po.struggle || po.forced.is_some() {
                m[FORCED as usize] = true;
            } else {
                for i in 0..4 {
                    if !po.moves[i] {
                        continue;
                    }
                    for loc in po.target_list(i) {
                        m[move_action(i as u8, loc, false) as usize] = true;
                        if po.mega && !mega_taken {
                            m[move_action(i as u8, loc, true) as usize] = true;
                        }
                    }
                }
            }
            for s in 0..MAX_TEAM {
                if po.switches[s] && !taken(s) {
                    m[SWITCH0 as usize + s] = true;
                }
            }
        }
        PosKind::Switch => {
            let done = earlier.iter().filter(|c| matches!(c, PosChoice::Switch(_))).count();
            let left = (need as usize).saturating_sub(done);
            let can_switch = side_kind != Kind::Replace || left > 0;
            let can_pass = po.pass && (side_kind != Kind::Replace || left <= later_switch);
            if can_switch {
                for s in 0..MAX_TEAM {
                    if po.switches[s] && !taken(s) {
                        m[SWITCH0 as usize + s] = true;
                    }
                }
            }
            if can_pass {
                m[PASS as usize] = true;
            }
        }
    }
    m
}

/// Pairs of one seat's decision: `left * 45 + right`.
pub const N_PAIRS: usize = N_TURN * N_TURN;

/// The pair of a left and a right single action.
pub fn pair(left: u16, right: u16) -> u16 {
    left * N_TURN as u16 + right
}

/// The left and right single actions of a pair.
pub fn unpair(p: u16) -> (u16, u16) {
    (p / N_TURN as u16, p % N_TURN as u16)
}

/// The left mask of a deciding side.
fn left_mask(side: &DSideOptions) -> [bool; N_TURN] {
    let later = (side.pos[1].kind == PosKind::Switch) as usize;
    pos_mask(&side.pos[0], side.kind, side.need, &[], later)
}

/// The right mask after the left chose `left` (None when `left` is not a choice of the left).
fn right_mask(side: &DSideOptions, left: u16) -> Option<[bool; N_TURN]> {
    let c0 = pos_choice(&side.pos[0], left)?;
    Some(pos_mask(&side.pos[1], side.kind, side.need, &[c0], 0))
}

/// The legal pairs of one side from its true options. A side with no decision has the one placeholder
/// pair (pass, pass); a left with no legal right is in no pair.
pub fn pair_mask(side: &DSideOptions) -> [bool; N_PAIRS] {
    let mut m = [false; N_PAIRS];
    if !matches!(side.kind, Kind::Turn | Kind::Replace) {
        m[pair(PASS, PASS) as usize] = true;
        return m;
    }
    let left = left_mask(side);
    for l in 0..N_TURN as u16 {
        if !left[l as usize] {
            continue;
        }
        let Some(right) = right_mask(side, l) else { continue };
        for r in 0..N_TURN as u16 {
            if right[r as usize] {
                m[pair(l, r) as usize] = true;
            }
        }
    }
    m
}

/// `pair_mask(side)[p]`, without building the whole mask.
pub fn pair_legal(side: &DSideOptions, p: u16) -> bool {
    if p as usize >= N_PAIRS {
        return false;
    }
    if !matches!(side.kind, Kind::Turn | Kind::Replace) {
        return p == pair(PASS, PASS);
    }
    let (l, r) = unpair(p);
    left_mask(side)[l as usize] && right_mask(side, l).map_or(false, |m| m[r as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairs_round_trip() {
        assert_eq!(N_PAIRS, 2025);
        for l in 0..N_TURN as u16 {
            for r in 0..N_TURN as u16 {
                let p = pair(l, r);
                assert!((p as usize) < N_PAIRS);
                assert_eq!(unpair(p), (l, r));
            }
        }
        assert_eq!(pair(0, 0), 0);
        assert_eq!(pair(44, 44), 2024);
        assert_eq!(pair(1, 2), 47);
        assert_eq!(unpair(47), (1, 2));
    }

    fn move_pos(moves: [bool; 4], mega: bool, switches: [bool; MAX_TEAM]) -> PosOptions {
        PosOptions { kind: PosKind::Move, moves, mega, switches, ..Default::default() }
    }

    fn check_legal(side: &DSideOptions) -> [bool; N_PAIRS] {
        let m = pair_mask(side);
        for p in 0..N_PAIRS as u16 {
            assert_eq!(pair_legal(side, p), m[p as usize], "pair {:?}", unpair(p));
        }
        assert!(!pair_legal(side, N_PAIRS as u16));
        m
    }

    #[test]
    fn no_decision_is_one_placeholder_pair() {
        for kind in [Kind::Wait, Kind::Done] {
            let m = check_legal(&DSideOptions { kind, ..Default::default() });
            assert_eq!(m.iter().filter(|x| **x).count(), 1);
            assert!(m[pair(PASS, PASS) as usize]);
        }
    }

    #[test]
    fn turn_pairs_exclude_second_mega_and_same_switch() {
        let mut sw = [false; MAX_TEAM];
        sw[2] = true;
        let p = move_pos([true, false, false, false], true, sw);
        let side = DSideOptions { kind: Kind::Turn, need: 0, pos: [p, p] };
        let m = check_legal(&side);
        let (plain, mega, s2) = (move_action(0, 0, false), move_action(0, 0, true), SWITCH0 + 2);
        assert!(m[pair(plain, plain) as usize] && m[pair(mega, plain) as usize] && m[pair(plain, mega) as usize]);
        assert!(!m[pair(mega, mega) as usize], "a second Mega Evolution");
        assert!(m[pair(s2, plain) as usize] && m[pair(plain, s2) as usize]);
        assert!(!m[pair(s2, s2) as usize], "the same switch twice");
        assert_eq!(m.iter().filter(|x| **x).count(), 9 - 2);
    }

    #[test]
    fn forced_positions_have_one_action() {
        let recharge = PosOptions { kind: PosKind::Move, forced: Some("recharge"), ..Default::default() };
        let empty = PosOptions::default();
        let side = DSideOptions { kind: Kind::Turn, need: 0, pos: [recharge, empty] };
        let m = check_legal(&side);
        assert_eq!(m.iter().filter(|x| **x).count(), 1);
        assert!(m[pair(FORCED, PASS) as usize]);
    }

    #[test]
    fn replace_pairs_count_switches() {
        let mut bench = [false; MAX_TEAM];
        bench[2] = true;
        bench[3] = true;
        // Both flagged, one must switch (one Pokémon may pass).
        let sw = PosOptions { kind: PosKind::Switch, switches: [true, false, true, false], pass: true, ..Default::default() };
        let side = DSideOptions { kind: Kind::Replace, need: 1, pos: [sw, sw] };
        let m = check_legal(&side);
        let legal: Vec<(u16, u16)> = (0..N_PAIRS as u16).filter(|&p| m[p as usize]).map(unpair).collect();
        let (a, c) = (SWITCH0, SWITCH0 + 2);
        assert_eq!(legal, vec![(a, PASS), (c, PASS), (PASS, a), (PASS, c)]);
        // One flagged, two on the bench: the left alone switches.
        let one = DSideOptions { kind: Kind::Replace, need: 1, pos: [PosOptions { kind: PosKind::Switch, switches: bench, ..Default::default() }, PosOptions::default()] };
        let m = check_legal(&one);
        let legal: Vec<(u16, u16)> = (0..N_PAIRS as u16).filter(|&p| m[p as usize]).map(unpair).collect();
        assert_eq!(legal, vec![(SWITCH0 + 2, PASS), (SWITCH0 + 3, PASS)]);
    }

    #[test]
    fn preview_round_trip() {
        let mut seen = std::collections::HashSet::new();
        for a in 0..N_PREVIEW as u16 {
            let p = preview_picks(a).unwrap();
            assert!(p[0] < p[1] && p[2] < p[3]);
            assert!(seen.insert(p));
            assert_eq!(preview_action(p), Some(a));
            assert_eq!(preview_action([p[1], p[0], p[3], p[2]]), Some(a));
        }
        assert_eq!(preview_picks(0), Some([0, 1, 2, 3]));
        assert_eq!(preview_picks(89), Some([4, 5, 2, 3]));
        assert_eq!(preview_action([0, 0, 1, 2]), None);
        assert_eq!(preview_picks(90), None);
    }

    #[test]
    fn turn_actions_decode() {
        for a in 0..N_TURN as u16 {
            let d = decode(a).unwrap();
            if let TurnAction::Move { slot, loc, mega } = d {
                assert_eq!(move_action(slot, loc, mega), a);
            }
        }
        assert_eq!(decode(7), Some(TurnAction::Move { slot: 1, loc: 0, mega: false }));
        assert_eq!(decode(24), Some(TurnAction::Move { slot: 0, loc: 2, mega: true }));
        assert_eq!(describe(DKind::Turn, 3), "move 0 +1");
        assert_eq!(describe(DKind::Turn, 20), "move 0 -2 mega");
        assert_eq!(describe(DKind::Turn, 42), "switch 2");
        assert_eq!(describe(DKind::Preview, 0), "lead 0,1 back 2,3");
    }
}
