//! The board side of the doubles session: the reference board a request's mask comes from
//! (`Versioner`: `GuessedBoard`, the guessed versions of the opponent; `NoBoard` when no tables are
//! given; and two stand-ins, `TruthBoard`, built from the true sheets for checks, and
//! `TestOfferBoard`, which makes the options from the offer alone for tests), the offer cut over
//! the board's options, and the mapping between a pair and the two orders of the contract.
//!
//! Inside CG every position and target is in CG's order: the two leads in roster order on each
//! side. The game's letters differ from it on a mirrored side (ours: the picks given stood against
//! roster order; theirs: their leads did). `Frame` holds what turns one into the other.

use super::message::{Order, Pos, Set, Target, TargetSide};
use super::picker::spec_of;
use crate::doubles::offered;
use crate::doubles::versions::draw::Opts;
use crate::doubles::versions::slot::call::{draw, orders, prepare, VersionTables, VersionsCall};
use crate::doubles::versions::slot::{follow_steps, replay};
use crate::ruleset::Ruleset;
use std::sync::Arc;
use cg_engine::sim::data::{conds, to_id, Overrides};
use cg_engine::sim::doubles::{DSideOptions, PosKind};
use cg_engine::sim::options::Kind as OptKind;
use cg_engine::sim::MonSpec;
use ingest::build::build;
use ingest::follow::{DBattle, Decision, Kind as DecKind};
use players::doubles::layout::{move_action, pair, pair_mask, unpair, FORCED, MEGA0, N_PAIRS, N_TURN, PASS, SWITCH0};

/// What a reference board is built from: the lines up to the request, our seat, our six sets, our
/// four as played, the seeds, and the online reader's record and decision at the request. `offer`
/// is in CG's order.
#[derive(Clone, Debug)]
pub struct VersionsInput {
    /// the battle's lines up to the request
    pub lines: Vec<String>,
    /// our seat, 0 or 1
    pub seat: u8,
    /// our six sets
    pub own_team: Vec<Set>,
    /// our four as played (roster indices)
    pub own_four: [u8; 4],
    /// our side is mirrored against CG's order
    pub own_mirror: bool,
    /// the battle's episode number, from the session seed and the battle tag
    pub episode: u64,
    /// the per-battle key of the version draw
    pub key: u64,
    /// the kind of decision requested
    pub kind: DecKind,
    /// the online reader's record at the request
    pub record: DBattle,
    /// the online reader's decision at the request
    pub decision: Decision,
    /// their side is mirrored against CG's order, when known
    pub their_mirror: Option<bool>,
    /// the offer, if the request has one
    pub offer: Option<[Pos; 2]>,
}

/// The reference board's options of our seat, as the screen offers them (hidden choices included),
/// and the move in each slot of each position (CG's order; None: the set's moves, as for a PokÃ©mon
/// not transformed).
#[derive(Clone, Debug)]
pub struct Reference {
    /// our seat's options
    pub opts: DSideOptions,
    /// the board State's turn number
    pub state_turn: u32,
    /// the move in each slot of each position
    pub moves: SlotMoves,
}

/// The move ids in the four slots of each position (CG's order); None: the set's.
pub type SlotMoves = [Option<[String; 4]>; 2];

/// The moves in the slots of each position of `seat` in `state` (CG's order).
pub fn slot_moves(state: &cg_engine::sim::State, seat: usize) -> SlotMoves {
    let side = &state.sides[seat];
    let one = |p: usize| side.slot_at(p).map(|k| std::array::from_fn(|i| side.mons[k].moves.get(i).map_or(String::new(), |m| if m.id == cg_engine::sim::data::MoveId::NONE { String::new() } else { m.id.id().to_string() })));
    [one(0), one(1)]
}

/// Where a request's reference board comes from.
pub trait Versioner: Send {
    /// The reference board for a request.
    fn reference(&self, input: &VersionsInput) -> Result<Reference, String>;
    /// a short word for the record
    fn name(&self) -> &'static str;
}

/// The board built from the true sheets of both sides (checks only): each side's six by side (`p1`
/// first) and each side's four in CG's order (the leads in roster order, then the other two in
/// roster order).
pub struct TruthBoard {
    /// each side's six sets
    pub teams: [Vec<MonSpec>; 2],
    /// each side's four in CG's order
    pub order: [[u8; 4]; 2],
    /// the game-data overrides the board is built with
    pub overrides: Overrides,
}

impl Versioner for TruthBoard {
    fn reference(&self, input: &VersionsInput) -> Result<Reference, String> {
        let seat = (input.seat as usize).min(1);
        let teams = [&self.teams[0][..], &self.teams[1][..]];
        let b = build(&input.record, teams, &self.order, &input.decision, &self.overrides)?;
        let truth = b.state.doubles_options()[seat];
        Ok(Reference { opts: offered(&b.state, seat, &truth), state_turn: input.decision.turn, moves: slot_moves(&b.state, seat) })
    }
    fn name(&self) -> &'static str {
        "truth"
    }
}

/// No reference board: the session's board when no tables are given. A turn request gets no orders;
/// a replace is answered from the offer (it has no targets).
pub struct NoBoard;

impl Versioner for NoBoard {
    fn reference(&self, _: &VersionsInput) -> Result<Reference, String> {
        Err("no reference board in this build".into())
    }
    fn name(&self) -> &'static str {
        "none"
    }
}

/// The guessed versions of the opponent (the production board): the versions of the request are
/// drawn from the tables, and the first that replays the lines gives our seat's options.
pub struct GuessedBoard {
    /// the build, bring and lead tables
    pub tables: Arc<VersionTables>,
    /// the ruleset the versions obey
    pub ruleset: Ruleset,
    /// the version options
    pub opts: Opts,
}

impl Versioner for GuessedBoard {
    fn reference(&self, input: &VersionsInput) -> Result<Reference, String> {
        let seat = (input.seat as usize).min(1);
        let own: Vec<MonSpec> = input.own_team.iter().map(spec_of).collect::<Result<_, _>>().map_err(|e| format!("own team: {}", e))?;
        let own: [MonSpec; 6] = own.try_into().map_err(|_| "own team: not six sets".to_string())?;
        let call = VersionsCall { lines: &input.lines, seat: input.seat, ruleset: &self.ruleset, own_team: &own, decision: None, own_four: Some(input.own_four), own_options: None, opts: self.opts, episode: input.episode, key: input.key, threads: 1 };
        let p = prepare(&call)?;
        let list = draw(&p, &self.ruleset, &self.tables, &self.opts, input.key)?;
        let ord = orders(&p, &list)?;
        let mut why = "no version drawn".to_string();
        for (v, o) in list.iter().zip(&ord) {
            let steps = follow_steps(&p.lines, o.0, o.1)?;
            let mut sheets = [own, own];
            sheets[1 - seat] = v.builds;
            match replay(&steps, o.0, [&sheets[0], &sheets[1]], seat, &self.ruleset.overrides) {
                Ok(r) => {
                    let truth = r.state.doubles_options()[seat];
                    return Ok(Reference { opts: offered(&r.state, seat, &truth), state_turn: input.decision.turn, moves: slot_moves(&r.state, seat) });
                }
                Err(e) => why = e,
            }
        }
        Err(why)
    }
    fn name(&self) -> &'static str {
        "versions"
    }
}

/// Options made from the offer alone (tests only: every offered move takes either foe as its
/// target, whatever the move): an offered switch is a switch, and a replace needs one switch per
/// position that shows switches and no pass.
pub struct TestOfferBoard;

impl Versioner for TestOfferBoard {
    fn reference(&self, input: &VersionsInput) -> Result<Reference, String> {
        let offer = input.offer.as_ref().ok_or("no offer")?;
        let fr = Frame::of(input);
        Ok(Reference { opts: offer_options(offer, input.kind, &input.own_team, &fr), state_turn: input.decision.turn, moves: [None, None] })
    }
    fn name(&self) -> &'static str {
        "test_offer"
    }
}

/// The options the offer alone shows (CG's order).
pub fn offer_options(offer: &[Pos; 2], kind: DecKind, team: &[Set], fr: &Frame) -> DSideOptions {
    let mut o = DSideOptions { kind: if kind == DecKind::Turn { OptKind::Turn } else { OptKind::Replace }, ..Default::default() };
    for p in 0..2 {
        let x = &offer[p];
        let po = &mut o.pos[p];
        let switches = |po: &mut cg_engine::sim::doubles::PosOptions| {
            for k in 0..4 {
                po.switches[k] = team.get(fr.order[k] as usize).map_or(false, |s| x.switches.contains(&s.species));
            }
        };
        if kind == DecKind::Turn {
            let Some(r) = fr.at[p] else { continue };
            if x.mon.is_none() {
                continue;
            }
            po.kind = PosKind::Move;
            if x.locked {
                // no choice shown: a forced move
                po.forced = Some("");
                continue;
            }
            let set = team.get(r as usize);
            for i in 0..4 {
                po.moves[i] = set.and_then(|s| s.moves.get(i)).map_or(false, |m| x.moves.contains(m));
                po.targets[i] = 0b1100;
            }
            po.mega = x.mega;
            switches(po);
        } else if !x.switches.is_empty() {
            po.kind = PosKind::Switch;
            po.pass = x.pass;
            switches(po);
            o.need += (!x.pass) as u8;
        }
    }
    o
}

/// How CG's order meets the game's letters for one request.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    /// our side is mirrored against CG's order
    pub own_mirror: bool,
    /// their side is mirrored against CG's order
    pub their_mirror: bool,
    /// CG's brought slot to our roster index
    pub order: [u8; 4],
    /// CG's position to our roster index (None: empty)
    pub at: [Option<u8>; 2],
    /// the board's moves in the slots of each position (a transformed PokÃ©mon's are not its set's)
    pub moves: SlotMoves,
}

impl Frame {
    /// The move id in slot `m` of CG's position `p`.
    pub fn move_id(&self, team: &[Set], p: usize, m: usize) -> Option<String> {
        match &self.moves[p] {
            Some(x) => x.get(m).filter(|s| !s.is_empty()).cloned(),
            None => self.at[p].and_then(|r| team.get(r as usize)).and_then(|s| s.moves.get(m)).cloned(),
        }
    }

    /// The slot of move `mv` at CG's position `p`.
    pub fn slot_of(&self, team: &[Set], p: usize, mv: &str) -> Option<usize> {
        match &self.moves[p] {
            Some(x) => x.iter().position(|s| s == mv),
            None => self.at[p].and_then(|r| team.get(r as usize)).and_then(|s| s.moves.iter().position(|x| x == mv)),
        }
    }
}

/// CG's order of a four given as played: the two leads in roster order, then the other two in
/// roster order.
pub fn cg_order(four: [u8; 4]) -> [u8; 4] {
    let mut rest = [four[2], four[3]];
    rest.sort_unstable();
    [four[0].min(four[1]), four[0].max(four[1]), rest[0], rest[1]]
}

impl Frame {
    /// The frame of a request.
    pub fn of(input: &VersionsInput) -> Frame {
        let seat = (input.seat as usize).min(1);
        Frame { own_mirror: input.own_mirror, their_mirror: input.their_mirror.unwrap_or(false), order: cg_order(input.own_four), at: input.record.sides[seat].at, moves: [None, None] }
    }

    /// The game's position letter of CG's position `p` on our side.
    pub fn own_letter(&self, p: usize) -> usize {
        p ^ self.own_mirror as usize
    }
}

/// What a position of ours shows when it has no choice: `Some(move)` for a forced move (the move id
/// when known).
pub type Forced = [Option<Option<String>>; 2];

/// The forced positions of a request (CG's order): the board's forced move or Struggle, else the
/// offer's `locked`, or without an offer a lock, a recharge or a charging move in the record.
pub fn forced_of(opts: &DSideOptions, offer: Option<&[Pos; 2]>, rec: &DBattle, seat: usize, fr: &Frame) -> Forced {
    let mut out: Forced = [None, None];
    for (p, slot) in out.iter_mut().enumerate() {
        let po = &opts.pos[p];
        let r = fr.at[p];
        let m = r.and_then(|r| rec.sides[seat].mons.get(r as usize));
        let last = m.and_then(|m| m.last_move).map(|mv| to_id(mv.data().name));
        let held = m.map_or(false, |m| m.volatiles.iter().any(|v| v.c == conds::LOCKEDMOVE || v.c == conds::MUSTRECHARGE || v.c == conds::TWOTURNMOVE));
        if po.struggle {
            *slot = Some(Some("struggle".into()));
        } else if let Some(f) = po.forced {
            // a recharge is no move of the set
            *slot = Some(Some(to_id(f)).filter(|s| !s.is_empty() && s != "recharge").or(last));
        } else if offer.map_or(po.kind == PosKind::Move && held, |o| o[p].locked) {
            // the offer's lock flag decides; without an offer, the record's belief
            *slot = Some(last);
        }
    }
    out
}

/// The slot in our set's moves of the move the record shows last for CG's position `p` (a locked
/// position).
pub fn last_slot(rec: &DBattle, seat: usize, team: &[Set], fr: &Frame, p: usize) -> Option<u8> {
    let r = fr.at[p]?;
    let mv = rec.sides[seat].mons.get(r as usize)?.last_move?;
    fr.slot_of(team, p, &to_id(mv.data().name)).map(|i| i as u8)
}

/// The board's options cut to what the offer shows (`contracts/LIVE-DOUBLES.md` section 5.3, step
/// 3), and the anomaly words met (a locked position whose move the record does not hold).
pub fn cut_by_offer(opts: &DSideOptions, offer: &[Pos; 2], team: &[Set], fr: &Frame, locked_slot: [Option<u8>; 2]) -> (DSideOptions, Vec<&'static str>) {
    let mut x = *opts;
    let mut what = Vec::new();
    for p in 0..2 {
        let o = &offer[p];
        let po = &mut x.pos[p];
        let species = |k: usize| team.get(fr.order[k] as usize).map(|s| s.species.as_str());
        match po.kind {
            PosKind::Move => {
                if po.forced.is_some() || po.struggle {
                    continue;
                }
                if o.locked {
                    match locked_slot[p] {
                        Some(m) => {
                            for i in 0..4 {
                                po.moves[i] = i == m as usize;
                            }
                            po.targets[m as usize] = 0;
                            po.mega = false;
                            po.switches = Default::default();
                        }
                        None => what.push("locked_move_unknown"),
                    }
                    continue;
                }
                for i in 0..4 {
                    po.moves[i] &= fr.move_id(team, p, i).map_or(false, |m| o.moves.contains(&m));
                }
                po.mega &= o.mega;
                for k in 0..4 {
                    po.switches[k] &= species(k).map_or(false, |s| o.switches.iter().any(|x| x == s));
                }
            }
            PosKind::Switch => {
                for k in 0..4 {
                    po.switches[k] &= species(k).map_or(false, |s| o.switches.iter().any(|x| x == s));
                }
                let other = po.switches.iter().any(|s| *s);
                po.pass &= o.pass || !other;
            }
            PosKind::Pass => {}
        }
    }
    (x, what)
}

/// The pair mask of options as a boxed table.
pub fn mask_of(opts: &DSideOptions) -> Box<[bool; N_PAIRS]> {
    Box::new(pair_mask(opts))
}

/// The two orders of a pair in the game's letters (`orders[0]` is the game's `a`).
pub fn orders_of(p: u16, team: &[Set], fr: &Frame, forced: &Forced) -> [Order; 2] {
    let (l, r) = unpair(p);
    let cg = [single_order(l, 0, team, fr, forced), single_order(r, 1, team, fr, forced)];
    if fr.own_mirror {
        let [a, b] = cg;
        [b, a]
    } else {
        cg
    }
}

fn single_order(a: u16, p: usize, team: &[Set], fr: &Frame, forced: &Forced) -> Order {
    if a == PASS {
        return Order::Pass;
    }
    if a >= SWITCH0 {
        let r = fr.order[(a - SWITCH0) as usize] as usize;
        return Order::Switch { mon: team.get(r).map_or(String::new(), |s| s.species.clone()) };
    }
    if let Some(mv) = &forced[p] {
        return Order::Forced { mv: mv.clone() };
    }
    let mega = a >= MEGA0;
    let x = a % MEGA0;
    let (m, t) = ((x / 5) as usize, x % 5);
    let mv = fr.move_id(team, p, m).unwrap_or_default();
    let target = match t {
        3 => Some(Target { side: TargetSide::Opp, pos: fr.their_mirror as u8 }),
        4 => Some(Target { side: TargetSide::Opp, pos: 1 - fr.their_mirror as u8 }),
        1 => Some(Target { side: TargetSide::Own, pos: fr.own_letter(0) as u8 }),
        0 => Some(Target { side: TargetSide::Own, pos: fr.own_letter(1) as u8 }),
        _ => None,
    };
    Order::Move { mv, target, mega }
}

/// The pair two orders in the game's letters stand for; None when one cannot be read. A `forced`
/// order is the position's one move single of `mask` (else action 2).
pub fn pair_of(orders: &[Order; 2], team: &[Set], fr: &Frame, mask: &[bool; N_PAIRS]) -> Option<u16> {
    let cg = if fr.own_mirror { [&orders[1], &orders[0]] } else { [&orders[0], &orders[1]] };
    let mut s = [0u16; 2];
    for p in 0..2 {
        s[p] = single_of(cg[p], p, team, fr, mask)?;
    }
    Some(pair(s[0], s[1]))
}

fn single_of(o: &Order, p: usize, team: &[Set], fr: &Frame, mask: &[bool; N_PAIRS]) -> Option<u16> {
    match o {
        Order::Pass => Some(PASS),
        Order::Switch { mon } => {
            let k = fr.order.iter().position(|&r| team.get(r as usize).map_or(false, |s| s.species == *mon))?;
            Some(SWITCH0 + k as u16)
        }
        Order::Forced { .. } => {
            let moves: Vec<u16> = (0..SWITCH0).filter(|&a| (0..N_TURN as u16).any(|b| mask[if p == 0 { pair(a, b) } else { pair(b, a) } as usize])).collect();
            Some(if moves.len() == 1 { moves[0] } else { FORCED })
        }
        Order::Move { mv, target, mega } => {
            fr.at[p]?;
            let m = fr.slot_of(team, p, mv)?;
            let loc: i8 = match target {
                None => 0,
                Some(Target { side: TargetSide::Opp, pos }) => 1 + (*pos ^ fr.their_mirror as u8) as i8,
                Some(Target { side: TargetSide::Own, pos }) => -1 - (*pos as usize ^ fr.own_mirror as usize) as i8,
            };
            Some(move_action(m as u8, loc, *mega))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cg_order_sorts_the_leads_and_the_rest() {
        assert_eq!(cg_order([1, 0, 5, 2]), [0, 1, 2, 5]);
        assert_eq!(cg_order([0, 3, 4, 1]), [0, 3, 1, 4]);
    }
}
