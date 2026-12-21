//! Training labels (`contracts/MODEL.md` section 7): what each seat chose, the other seat's choice
//! of the same step as one of the 14 shared actions seen from this seat's side, and the truth of
//! the opponent's three brought. Never inputs.
//!
//! Matching: every request of a game has a decision id (`Slot::decision`, per game, from 1, never
//! reset across episodes). `observe_batch` returns the pending decision's id with its tensors. A
//! decision's label is complete once its step has resolved (both seats of a turn have chosen, or a
//! replace is in), and appears in `BatchEnv::labels()` right after the `act` call that completed
//! it, with the same decision id. One `act` can complete two decisions of a game (seat 0 and seat 1
//! of the same turn), so labels are per game and seat. A decision whose action the State refused is
//! labelled at once with `refused` set and nothing else; the seat is asked again under a new id.
//! Team preview is not a decision of the public surface and has no label.
//!
//! Opponent actions, in the truth order of the decision (the order of `obs::row_order_with` with
//! the truth: row 3 their active, then their brought ones seen, then those not seen, in preview
//! order): 0..4 their active used the move in its slot 0..4 (the slots the oracle shows: revealed
//! set moves in their slots, the rest of the set in set order in the empty ones); 4..8 the same
//! with Mega; 9, 10 they switched to the Pokémon of row 4, 5 (8, row 3, is their active). When they
//! had no choice, the entry `opp_prior` keeps live: a locked or charging move's slot, else entry 0
//! (Struggle, a recharge, a replace of ours with no replacement of theirs at the same moment). -1
//! only for a refused decision.
//!
//! Illusion: row 3 is the Pokémon the Battle shows as their active, the disguise. While the
//! engine's active is another one (the Illusion user), its moves take the move slots of ITS row in
//! the truth order (the slots the oracle shows on that row), and a switch to the disguised-as
//! Pokémon (on the bench) is entry 8, its row 3. The labels and `engine_prior` both follow this
//! rule, so the recorded choice is always live in the oracle's opp_prior; `obs::opp_prior_oracle`
//! reads the Battle only and can miss it.
//!
//! `opp_prior` is the observation's input of the same name at that decision (the player's view).
//! The recorded opposing choice is live in it (every empty move slot of the player's view is live),
//! and in the oracle's, but under Illusion. Truth (`opp_true_*`): their three brought by token row
//! of the truth order (index 0 = row 3), in the `opp_sets` conventions (`opp_sets`), so a label fed
//! back as `opp_sets` gives the oracle observation.

use crate::opp_sets::{true_rows, OppSet};
use battle::*;
use cg_engine::sim::battle::STRUGGLE;
use cg_engine::sim::data::*;
use cg_engine::sim::state::{State, SIDES};
use cg_engine::sim::{Choice, Kind, MonSpec};
use obs::vocab;

/// The number of opponent actions in a label's 14 space.
pub const N_OPP_ACTIONS: usize = obs::OPP_ACTIONS;

/// One seat's label for one decision (see the module documentation).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Label {
    /// a decision of this seat was completed in the last `act`
    pub valid: bool,
    /// the id of the decision labelled
    pub decision: u64,
    /// the State refused this action; the seat was asked again
    pub refused: bool,
    /// 0..14 in the shared action space
    pub own_action: i8,
    /// 0..14 as above (-1 only for a refused decision)
    pub opp_action: i8,
    /// the opponent had nothing to choose (locked, charging, recharging, Struggle only)
    pub opp_forced: u8,
    /// obs move id of the move chosen or forced; 0 for a switch, Recharge or no choice
    pub opp_move: i32,
    /// the events this seat was shown during the step revealed the opposing choice
    pub opp_shown: u8,
    /// the observation's opp_prior at the decision
    pub opp_prior: [f32; N_OPP_ACTIONS],
    /// their three brought by truth token row (index 0 = row 3): preview slot, move ids, item id (1
    /// = none), ability id, nature index, stat points (as `opp_sets`)
    pub opp_true_slot: [i8; 3],
    pub opp_true_moves: [[i32; 4]; 3],
    pub opp_true_item: [i32; 3],
    pub opp_true_ability: [i32; 3],
    pub opp_true_nature: [u8; 3],
    pub opp_true_points: [[u8; 6]; 3],
}

impl Default for Label {
    fn default() -> Self {
        Label {
            valid: false,
            decision: 0,
            refused: false,
            own_action: -1,
            opp_action: -1,
            opp_forced: 0,
            opp_move: 0,
            opp_shown: 0,
            opp_prior: [0.0; N_OPP_ACTIONS],
            opp_true_slot: [-1; 3],
            opp_true_moves: [[0; 4]; 3],
            opp_true_item: [0; 3],
            opp_true_ability: [0; 3],
            opp_true_nature: [0; 3],
            opp_true_points: [[0; 6]; 3],
        }
    }
}

impl Label {
    /// The truth part as `opp_sets` rows.
    pub fn opp_set(&self) -> OppSet {
        OppSet { slot: self.opp_true_slot, moves: self.opp_true_moves, item: self.opp_true_item, ability: self.opp_true_ability, nature: self.opp_true_nature, points: self.opp_true_points }
    }
}

/// A seat's decision as asked, kept until its step resolves.
#[derive(Clone, Copy, Debug, Default)]
pub struct Asked {
    /// the decision's id
    pub decision: u64,
    /// in the shared action space
    pub action: u16,
    /// a replace request
    pub replace: bool,
    /// at a replace: the observation shows the opponent replacing at the same moment
    /// (`opp_replacing_too`)
    pub opp_replacing: bool,
    /// truth row (3..6) of each opposing team slot (preview index) at this decision, -1 none
    pub opp_rows: [i8; 6],
    /// row 3's move slots as the oracle shows them (copied ones while transformed)
    pub opp_moves: [Option<MoveId>; 4],
    /// their three brought in the truth order (the label's truth)
    pub truth: OppSet,
    /// each opposing Pokémon's own revealed moves by team slot
    pub revealed: [[Option<MoveId>; 4]; 6],
    /// the observation's opp_prior at the decision
    pub opp_prior: [f32; N_OPP_ACTIONS],
    /// with checks on: the oracle's opp_prior, for the check that the opposing choice is live
    pub prior_truth: Option<[f32; N_OPP_ACTIONS]>,
}

/// What a seat did at the step under way.
#[derive(Clone, Copy, Debug, Default)]
pub enum Took {
    /// nothing yet
    #[default]
    Nothing,
    /// asked, with the decision as asked
    Asked(Asked),
    /// not asked: locked, charging, recharging or Struggle only
    Locked,
}

/// The preview slot of side `side`'s Pokémon on the field in the State (None with nobody there).
pub fn true_active(st: &State, side: usize, picks: [u8; 3]) -> Option<u8> {
    let sd = &st.sides[side];
    sd.single_occupied().then(|| picks[sd.single_slot() % 3])
}

/// A seat's decision, from its Battle at the request and the opponent's six sets and picks. `real`:
/// the preview slot of their Pokémon on the field in the State (`true_active`), for Illusion.
pub fn asked(b: &Battle, decision: u64, replace: bool, opp: Option<(&[MonSpec; 6], [u8; 3])>, real: Option<u8>, checks: bool) -> Asked {
    let mut a = Asked { decision, replace, opp_rows: [-1; 6], ..Asked::default() };
    let kind = if replace { ReqKind::Replace } else { ReqKind::Turn };
    let mut p = [0f32; N_OPP_ACTIONS];
    obs::opp_prior(b, kind, &mut p);
    a.opp_prior = p;
    a.opp_replacing = replace && obs::decision(b, kind).opp_replacing_too;
    for t in 0..6 {
        a.revealed[t] = b.sides[1].team[t].moves;
    }
    let Some((sets, picks)) = opp else {
        return a;
    };
    let t = obs::Truth::of(sets, picks);
    a.truth = true_rows(b, sets, picks);
    (a.opp_rows, a.opp_moves) = truth_slots(b, &t, &a.truth, real);
    if checks {
        let mut q = [0f32; N_OPP_ACTIONS];
        obs::opp_prior_oracle(b, &t, kind, &mut q);
        a.prior_truth = Some(q);
    }
    a
}

/// The truth row (3..6) of each opposing team slot, -1 none, and the move slots of their active as
/// the oracle shows them: row 3's (copied ones while transformed), or under Illusion (`real`, the
/// engine's active, is not the one shown) the real one's row's. Where the labels and `engine_prior`
/// put an opposing action.
fn truth_slots(b: &Battle, t: &obs::Truth<'_>, truth: &OppSet, real: Option<u8>) -> ([i8; 6], [Option<MoveId>; 4]) {
    let mut opp_rows = [-1i8; 6];
    for (r, w) in obs::row_order_with(b, Some(t)).iter().enumerate().skip(obs::THEIR_FIRST_ROW) {
        if let Some(w) = w {
            opp_rows[w.slot as usize % 6] = r as i8;
        }
    }
    let mut opp_moves = [None; 4];
    if let Some(w) = b.active(Side::Opp) {
        let act = &b.side(Side::Opp).active;
        // the row of the Pokémon really on the field: row 3, or the Illusion user's
        let row = match real.filter(|&r| r != w.slot).map(|r| opp_rows[r as usize % 6]) {
            Some(r) if r >= obs::THEIR_FIRST_ROW as i8 => r as usize - obs::THEIR_FIRST_ROW,
            _ => 0,
        };
        opp_moves = if act.slot == Some(w.slot) && !act.out && act.transformed.is_some() {
            act.t_moves
        } else {
            truth.moves[row].map(|m| (m > 0).then(|| MoveId(m as u16)))
        };
    }
    (opp_rows, opp_moves)
}

/// The entry of a move of their active: its slot in `opp_moves`, plus 4 with Mega. A recharge,
/// Struggle, or a move the slots lack that the State locks them into: entry 0. Another move the
/// slots lack (a transformed Pokemon's copied move not shown yet): the first empty slot.
fn move_entry(opp_moves: &[Option<MoveId>; 4], mv: MoveId, mega: bool, locked: bool) -> i8 {
    let m = if mega { 4 } else { 0 };
    match opp_moves.iter().position(|x| *x == Some(mv)) {
        _ if mv.is_none() || mv == moves::STRUGGLE => 0,
        Some(j) => j as i8 + m,
        None if locked => 0,
        None => opp_moves.iter().position(|x| x.is_none()).map_or(0, |j| j as i8 + m),
    }
}

/// The entry of their switch to their pick `p`: 8 + its truth row - 3; None when it has no row.
fn switch_entry(opp_rows: &[i8; 6], picks: [u8; 3], p: u8) -> Option<i8> {
    let r = opp_rows[picks[p as usize % 3] as usize % 6];
    (obs::THEIR_FIRST_ROW as i8..obs::N_ROWS as i8).contains(&r).then(|| 8 + r - obs::THEIR_FIRST_ROW as i8)
}

/// `opp_prior` from the real game: the opponent's legal choices in the State `st` at this step (its
/// options), in the 14 space of `seat`'s decision on Battle `b`, given their true `sets` and
/// `picks`. Exact 0 or 1, and the opposing choice a label records is always live: it uses the
/// labels' slots and rows (`move_entry`, `switch_entry`). On a turn: each legal move (and its Mega
/// entry when they can Mega Evolve) and each legal switch; Struggle, a recharge or a locked move
/// outside the slots is entry 0, a locked move in the slots its slot. At a replace: their
/// replacements when they replace at the same moment as the observation shows it (as the label),
/// else entry 0 (no action at this step).
pub fn engine_prior(b: &Battle, st: &State, seat: usize, sets: &[MonSpec; 6], picks: [u8; 3], replace: bool) -> [f32; N_OPP_ACTIONS] {
    let o = 1 - seat;
    let t = obs::Truth::of(sets, picks);
    let (opp_rows, opp_moves) = truth_slots(b, &t, &true_rows(b, sets, picks), true_active(st, o, picks));
    let op = st.options()[o];
    let mut out = [0f32; N_OPP_ACTIONS];
    let switches = |out: &mut [f32; N_OPP_ACTIONS]| {
        for p in 0..3u8 {
            if op.switches[p as usize] {
                if let Some(e) = switch_entry(&opp_rows, picks, p) {
                    out[e as usize] = 1.0;
                }
            }
        }
    };
    match op.kind {
        Kind::Turn if !replace => {
            let locked = st.single_locked_move(o);
            if op.struggle || op.forced.is_some() {
                out[move_entry(&opp_moves, locked.unwrap_or(moves::STRUGGLE), false, true) as usize] = 1.0;
            } else {
                let mon = st.single_mon(o);
                for i in 0..4 {
                    if op.moves[i] {
                        let mv = mon.moves[i].id;
                        out[move_entry(&opp_moves, mv, false, locked.is_some()) as usize] = 1.0;
                        if op.mega {
                            out[move_entry(&opp_moves, mv, true, locked.is_some()) as usize] = 1.0;
                        }
                    }
                }
            }
            switches(&mut out);
        }
        Kind::Replace if replace && obs::decision(b, ReqKind::Replace).opp_replacing_too => switches(&mut out),
        _ => {}
    }
    if out.iter().all(|x| *x == 0.0) {
        out[0] = 1.0;
    }
    out
}

/// Each of the opponent's `choices` at State `st` as the action a label records for it
/// (`step_labels`), in the 14 space of `seat`'s decision on Battle `b` with their `sets` and
/// `picks` (preview slots in the State's team order) as the truth: a move by its slot in the
/// truth's move slots (+4 with Mega; a locked move or Struggle outside them 0), a switch 8 + its
/// truth row - 3; no choice, or at our replace anything but their replacement at the same moment,
/// 0.
pub fn opp_entries(b: &Battle, st: &State, seat: usize, sets: &[MonSpec; 6], picks: [u8; 3], replace: bool, choices: &[Option<Choice>]) -> Vec<i8> {
    let o = 1 - seat;
    let t = obs::Truth::of(sets, picks);
    let (opp_rows, opp_moves) = truth_slots(b, &t, &true_rows(b, sets, picks), true_active(st, o, picks));
    let replacing = replace && obs::decision(b, ReqKind::Replace).opp_replacing_too;
    let locked = st.single_locked_move(o);
    choices
        .iter()
        .map(|c| match *c {
            Some(Choice::Switch(p)) if !replace || replacing => switch_entry(&opp_rows, picks, p).unwrap_or(0),
            Some(Choice::Move { index, mega }) if !replace => {
                let mv = if index == STRUGGLE { locked.unwrap_or(moves::STRUGGLE) } else { st.single_mon(o).moves[index as usize].id };
                move_entry(&opp_moves, mv, mega, index == STRUGGLE || locked.is_some())
            }
            _ => 0,
        })
        .collect()
}

fn base(a: &Asked) -> Label {
    let t = &a.truth;
    Label {
        valid: true,
        decision: a.decision,
        own_action: a.action as i8,
        opp_prior: a.opp_prior,
        opp_true_slot: t.slot,
        opp_true_moves: t.moves,
        opp_true_item: t.item,
        opp_true_ability: t.ability,
        opp_true_nature: t.nature,
        opp_true_points: t.points,
        ..Label::default()
    }
}

/// Labels of the step just resolved. `s0` is the State before it; `shown[seat]` the events emitted
/// to that seat during the step.
pub fn step_labels(s0: &State, took: &[Took; SIDES], chosen: &[Option<Choice>; SIDES], picks: &[Option<[u8; 3]>; SIDES], shown: [&[Event]; SIDES], out: &mut [Label; SIDES]) {
    for seat in 0..SIDES {
        let Took::Asked(a) = took[seat] else { continue };
        let o = 1 - seat;
        let mut l = base(&a);
        l.opp_action = 0;
        // at a replace, only their replacement at the same moment (as the observation shows it) is
        // a choice
        let c = match chosen[o] {
            Some(Choice::Switch(p)) if a.replace && a.opp_replacing => Some(Choice::Switch(p)),
            _ if a.replace => None,
            c => c,
        };
        let Some(c) = c else {
            out[seat] = l;
            continue;
        };
        let forced = matches!(took[o], Took::Locked);
        l.opp_forced = forced as u8;
        match c {
            Choice::Move { index, mega } => {
                let locked = s0.single_locked_move(o);
                let mv = if index == STRUGGLE { locked.unwrap_or(moves::STRUGGLE) } else { s0.single_mon(o).moves[index as usize].id };
                let recharge = mv.is_none();
                l.opp_move = if recharge { 0 } else { vocab::mv(Some(mv)) };
                // a move the slots lack that the State locks them into: entry 0, as opp_prior
                l.opp_action = move_entry(&a.opp_moves, mv, mega, index == STRUGGLE || locked.is_some());
                l.opp_shown = shown[seat].iter().any(|e| match e {
                    Event::Move { who, mv: m, called_by, .. } => !recharge && who.side == Side::Opp && called_by.is_none() && *m == mv.id(),
                    Event::Cant { who, reason } => recharge && who.as_ref().map_or(false, |w| w.side == Side::Opp) && reason == "recharge",
                    _ => false,
                }) as u8;
            }
            Choice::Switch(p) => {
                if let Some(e) = picks[o].and_then(|pk| switch_entry(&a.opp_rows, pk, p)) {
                    l.opp_action = e;
                }
                l.opp_shown = shown[seat].iter().any(|e| match e {
                    Event::Withdraw { who, .. } => who.side == Side::Opp,
                    Event::Enter { who, forced } => who.side == Side::Opp && !forced,
                    _ => false,
                }) as u8;
            }
        }
        out[seat] = l;
    }
}

/// Why the label's opposing action can have `prior` 0 (an opp_prior computed by `obs` from a
/// Battle, the player's or with the truth), when it is a known limit of that computation rather
/// than a labelling error. None when the action is live or nothing explains it. No limit is left
/// but Illusion (a Pokémon shown doing what another did), which the callers name from the rosters:
/// `obs` makes entry 0 live whenever Struggle is possible, never narrows to a lock it cannot be
/// sure of, and in the player's view keeps every empty move slot live (the label puts a move not
/// shown yet in its true slot); `engine_prior` (the oracle observation's) is exact.
pub fn prior_miss_reason(l: &Label, prior: &[f32; N_OPP_ACTIONS]) -> Option<&'static str> {
    let a = usize::try_from(l.opp_action).ok()?;
    if prior[a] != 0.0 {
        return None;
    }
    None
}

/// The label of a decision whose action the State refused: `refused` set, the action, nothing else.
pub fn refused_label(decision: u64, action: u16) -> Label {
    Label { valid: true, decision, refused: true, own_action: action as i8, ..Label::default() }
}
