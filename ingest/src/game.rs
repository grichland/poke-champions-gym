//! A game of a clean set read as a list of steps, each built into an engine State on demand, with the seats
//! asked at each step and their labels.
//!
//! `Replay::open` parses the lines, refuses what the reader refuses, checks the rosters against the sheets,
//! reads the picks (or takes the true ones) and follows the log in the game's orientation. `Replay::visit`
//! builds one step and applies the asking rule: a seat is asked when its side is deciding and has two or more
//! legal pairs, seat 0 first. A seat with one legal pair is filled, and its label is still checked. `Walker`
//! visits the steps in order and numbers the asked decisions. A failure of the reader drops the turn it is in;
//! a failure found while building or labelling drops that step and the later ones.

use crate::build::{build, Fill, ERR_CLASSES};
use crate::follow::{DBattle, Follower, Kind, Refusal, Step, Stop, BROUGHT};
use crate::label::{mask_of, seat_label, Ctx, Miss, SeatLabel};
use crate::line::{parse, Line};
use crate::picks::{self, Picks, WithTrueError};
use cg_engine::sim::data::{Overrides, SpeciesId};
use cg_engine::sim::doubles::DSideOptions;
use cg_engine::sim::log::Row;
use cg_engine::sim::options::Kind as OptKind;
use cg_engine::sim::state::State;
use cg_engine::sim::MonSpec;
use players::doubles::layout::N_PAIRS;
use std::panic::{catch_unwind, AssertUnwindSafe};

/// One game of a clean set. `true_picks` is for the engine check only: never read from or written to a set.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Record {
    pub lines: Vec<String>,
    pub teams: [u32; 2],
    pub format: u8,
    pub series: i64,
    pub series_game: u8,
    pub rating: [i32; 2],
    pub winner: i8,
    pub end: u8,
    pub held_out: bool,
    pub true_picks: Option<[[u8; 4]; 2]>,
}

/// Why a game is not in the environment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Left {
    Illusion,
    AllySwitch,
    /// A team number outside the team list.
    TeamNumber,
    /// The sets are not six valid sets, or the ruleset refuses them.
    TeamRefused,
    /// The log's roster is not the team's.
    TeamMismatch,
    /// A line that does not parse.
    Unparsed,
    /// Fewer than two distinct leads shown.
    LeadsNotShown,
    /// Played to its end and no seat was ever asked.
    NoDecision,
    /// Cut before its first asked decision.
    CutBeforeFirst,
}

impl From<Refusal> for Left {
    fn from(r: Refusal) -> Left {
        match r {
            Refusal::Illusion => Left::Illusion,
            Refusal::AllySwitch => Left::AllySwitch,
        }
    }
}

/// Why a game was cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CutCause {
    /// The reader met a line it cannot place.
    Unplaced,
    /// The builder gave no State.
    Build,
    /// A deciding side with no legal pair.
    Options,
    /// The sides the built State asks differ from the reader's.
    AskedMismatch,
    /// The kind of decision differs (turn, replace at the end, replace in the middle).
    KindMismatch,
    /// An item the open view does not know.
    ItemUnknown,
    Panic,
    /// An asked seat's label meets no legal pair.
    Label(Miss),
    /// A filled seat's label meets no legal pair.
    FilledLabel(Miss),
}

/// Where and why a game was cut. `line_kind` is the kind word of the line the reader could not place, or the
/// class word of the builder's error; never text of a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cut {
    pub cause: CutCause,
    /// The first step dropped.
    pub step: usize,
    pub turn: u32,
    pub line_kind: Option<String>,
}

/// The kind of an asked decision as the open observation gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum OpenKindCode {
    Turn,
    ReplaceEnd,
    ReplaceMid,
}

/// An asked seat at a step.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    pub seat: u8,
    pub label: SeatLabel,
    pub open_kind: OpenKindCode,
}

/// One step built: the State, both sides' true options and pair masks, the asked seats in seat order, and the
/// values the builder set by a rule.
#[derive(Clone, Debug)]
pub struct Visit {
    pub step: usize,
    pub kind: Kind,
    pub turn: u32,
    pub state: Box<State>,
    pub truth: [DSideOptions; 2],
    pub mask: Box<[[bool; N_PAIRS]; 2]>,
    pub asked: Vec<Asked>,
    pub fills: Vec<Fill>,
    pub played: bool,
}

/// A game read by the Follower: its picks, the steps kept and the reader's cut.
#[derive(Clone, Debug)]
pub struct Replay {
    rec: Record,
    sheets: [[MonSpec; 6]; 2],
    picks: [Picks; 2],
    steps: Vec<Step>,
    cut: Option<Cut>,
    result: Option<i8>,
    last_turn_empty: bool,
    owed_at_end: bool,
    last_step_acted: bool,
}

/// The class word of a builder error (the text up to the first colon when it is a known class).
pub fn class_word(e: &str) -> String {
    let head = e.split(':').next().unwrap_or("");
    ERR_CLASSES.iter().find(|c| **c == head).map_or("other", |c| c).to_string()
}

fn root(s: SpeciesId) -> SpeciesId {
    let d = s.data();
    d.mega_from.map_or(d.base_species, |m| m.data().base_species)
}

/// After the last `turn` line, nothing but blank lines, messages and ignored lines before the result.
pub fn last_turn_empty(lines: &[Line]) -> bool {
    let Some(t) = lines.iter().rposition(|l| matches!(l, Line::Turn(_))) else { return false };
    for l in &lines[t + 1..] {
        match l {
            Line::Win(_) | Line::Tie => return true,
            Line::Blank | Line::Message { .. } => {}
            l if l.is_ignored() => {}
            _ => return false,
        }
    }
    true
}

/// A row only an action writes: a move, a Pokémon unable to move, a Pokémon coming in or swapping places.
fn acted(r: &Row) -> bool {
    matches!(r, Row::Move { .. } | Row::Cant { .. } | Row::Enter { .. } | Row::Swap { .. })
}

/// The sides owed a replace when the game ended: a position with no Pokémon able to stand there and a brought
/// member able to come in, and neither side out of Pokémon.
fn owed_replace(b: &DBattle, order: &[[u8; BROUGHT]; 2]) -> bool {
    let alive = |side: usize, r: u8| b.sides[side].mons.get(r as usize).map_or(false, |m| !m.fainted);
    if (0..2).any(|side| order[side].iter().all(|&r| !alive(side, r))) {
        return false;
    }
    (0..2).any(|side| {
        let at = b.sides[side].at;
        let empty = at.iter().any(|p| p.map_or(true, |r| !alive(side, r)));
        let bench = order[side].iter().any(|&r| alive(side, r) && !at.contains(&Some(r)));
        empty && bench
    })
}

#[cfg(test)]
thread_local! {
    /// A line with this text makes the guarded part of `open` panic (the panic test).
    static PANIC_LINE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

impl Replay {
    /// The game, or why it is left out.
    pub fn open(rec: &Record, sheets: [&[MonSpec; 6]; 2], ov: &Overrides) -> Result<Replay, Left> {
        Replay::open_why(rec, sheets, ov).map_err(|e| e.0)
    }

    /// `open`, with the cut that left the game with no decision (`CutBeforeFirst` from a cut of the reader or a
    /// panic).
    pub fn open_why(rec: &Record, sheets: [&[MonSpec; 6]; 2], _ov: &Overrides) -> Result<Replay, (Left, Option<Cut>)> {
        match catch_unwind(AssertUnwindSafe(|| Replay::open_inner(rec, sheets))) {
            Ok(r) => r,
            Err(_) => Err((Left::CutBeforeFirst, Some(Cut { cause: CutCause::Panic, step: 1, turn: 0, line_kind: None }))),
        }
    }

    fn open_inner(rec: &Record, sheets: [&[MonSpec; 6]; 2]) -> Result<Replay, (Left, Option<Cut>)> {
        let left = |l: Left| (l, None);
        let mut lines = Vec::with_capacity(rec.lines.len());
        for text in &rec.lines {
            #[cfg(test)]
            PANIC_LINE.with(|p| {
                if p.borrow().as_deref() == Some(text.as_str()) {
                    panic!("{}", text);
                }
            });
            if !text.starts_with('|') {
                return Err(left(Left::Unparsed));
            }
            lines.push(parse(text).map_err(|_| left(Left::Unparsed))?);
        }
        if let Some(r) = picks::refusal(&lines) {
            return Err(left(r.into()));
        }
        let rosters = picks::rosters(&lines).map_err(|r| left(r.into()))?;
        for side in 0..2 {
            let ok = rosters[side].len() == 6 && rosters[side].iter().zip(sheets[side].iter()).all(|(&a, b)| a == b.species || root(a) == root(b.species));
            if !ok {
                return Err(left(Left::TeamMismatch));
            }
        }
        let read = match rec.true_picks {
            Some(t) => picks::with_true(&lines, &t).map_err(|e| match e {
                WithTrueError::Refused(r) => left(r.into()),
                WithTrueError::NotAmongTrue => left(Left::LeadsNotShown),
            })?,
            None => picks::infer(&lines).map_err(|r| left(r.into()))?,
        };
        if read.iter().any(|p| p.leads[0] == p.leads[1]) {
            return Err(left(Left::LeadsNotShown));
        }
        let order = [read[0].order, read[1].order];
        let mut f = Follower::new_mirrored(order, [read[0].mirror, read[1].mirror]);
        let mut stop: Option<(Stop, String)> = None;
        for l in &lines {
            if let Err(s) = f.feed(l) {
                stop = Some((s, l.kind().to_string()));
                break;
            }
        }
        if stop.is_none() {
            if let Err(s) = f.finish() {
                stop = Some((s, String::new()));
            }
        }
        let mut steps = f.take_steps();
        let mut cut = None;
        match stop {
            Some((Stop::Refused(r), _)) => return Err(left(r.into())),
            Some((Stop::Unplaced { turn, .. }, kind)) => {
                let keep = 1 + steps.iter().skip(1).take_while(|s| s.decision.as_ref().map_or(false, |d| d.turn < turn)).count();
                steps.truncate(keep.min(steps.len()));
                let line_kind = (!kind.is_empty()).then_some(kind);
                let c = Cut { cause: CutCause::Unplaced, step: steps.len().max(1), turn, line_kind };
                if steps.len() < 2 {
                    return Err((Left::CutBeforeFirst, Some(c)));
                }
                cut = Some(c);
            }
            None => {}
        }
        if steps.len() < 2 {
            return Err(left(Left::NoDecision));
        }
        let b = &f.battle;
        let result = b.ended.then(|| b.winner.map_or(-1, |w| w as i8));
        let owed_at_end = cut.is_none() && b.ended && owed_replace(b, &order);
        let last_step_acted = steps.last().map_or(false, |s| s.rows.iter().any(acted));
        Ok(Replay {
            rec: rec.clone(),
            sheets: [*sheets[0], *sheets[1]],
            picks: read,
            steps,
            cut,
            result,
            last_turn_empty: last_turn_empty(&lines),
            owed_at_end,
            last_step_acted,
        })
    }

    /// Steps kept, the start step included.
    pub fn steps(&self) -> usize {
        self.steps.len()
    }

    /// A step kept (its decision, the record at it and the rows of its lines).
    pub fn step(&self, k: usize) -> Option<&Step> {
        self.steps.get(k)
    }

    /// The picks: `order` is the game's brought order (the leads in roster order, then the other two).
    pub fn picks(&self) -> &[Picks; 2] {
        &self.picks
    }

    /// Each side holds a member that never came out.
    pub fn completed(&self) -> [bool; 2] {
        [0, 1].map(|s| self.picks[s].completed.iter().any(|x| *x))
    }

    /// Where and why the Follower cut the game, if it did.
    pub fn follower_cut(&self) -> Option<&Cut> {
        self.cut.as_ref()
    }

    /// The Follower read a result line and stopped on none.
    pub fn read_to_end(&self) -> bool {
        self.cut.is_none() && self.result.is_some()
    }

    /// The result line the Follower read: the winning side (0 or 1), -1 for a tie; None with no result line.
    pub fn read_result(&self) -> Option<i8> {
        self.result
    }

    /// After the log's last `turn` line no Pokémon acted before the result.
    pub fn last_turn_empty(&self) -> bool {
        self.last_turn_empty
    }

    /// The game ended with a replace owed (read to its end, no side out of Pokémon).
    pub fn owed_at_end(&self) -> bool {
        self.owed_at_end
    }

    /// The last step kept holds an action line (a move, a Pokémon unable to move, one coming in).
    pub fn last_step_acted(&self) -> bool {
        self.last_step_acted
    }

    /// The game's record as the set holds it.
    pub fn record(&self) -> &Record {
        &self.rec
    }

    /// The sheets of both sides, in sheet order.
    pub fn sheets(&self) -> &[[MonSpec; 6]; 2] {
        &self.sheets
    }

    /// About the bytes the game holds with its two views and one State (sizes of the types, not their heap).
    pub fn approx_bytes(&self) -> usize {
        use std::mem::size_of;
        let steps: usize = self.steps.iter().map(|s| size_of::<Step>() + size_of::<DBattle>() + s.rows.len() * size_of::<Row>()).sum();
        let lines: usize = self.rec.lines.iter().map(|l| l.len()).sum();
        size_of::<Replay>() + steps + lines + 2 * size_of::<players::doubles::view::DView>() + size_of::<State>()
    }

    /// A walk over the game's steps from the first.
    pub fn walker(&self) -> Walker<'_> {
        Walker { replay: self, next: 1, asked: 0, last: 0, done: false }
    }

    /// Builds step `step` (1 <= step < steps()) and applies the asking rule.
    pub fn visit(&self, step: usize, ov: &Overrides) -> Result<Visit, Cut> {
        let turn = self.steps.get(step).and_then(|s| s.decision.as_ref()).map_or(0, |d| d.turn);
        match catch_unwind(AssertUnwindSafe(|| self.visit_inner(step, ov))) {
            Ok(r) => r,
            Err(_) => Err(Cut { cause: CutCause::Panic, step, turn, line_kind: None }),
        }
    }

    fn visit_inner(&self, step: usize, ov: &Overrides) -> Result<Visit, Cut> {
        let s = self.steps.get(step).filter(|_| step >= 1);
        let turn = s.and_then(|s| s.decision.as_ref()).map_or(0, |d| d.turn);
        let cut = |cause: CutCause| Cut { cause, step, turn, line_kind: None };
        let Some(s) = s else { return Err(cut(CutCause::Panic)) };
        let (Some(d), Some(rec)) = (&s.decision, &s.record) else { return Err(cut(CutCause::Build)) };
        let order = [self.picks[0].order, self.picks[1].order];
        let teams = [&self.sheets[0][..], &self.sheets[1][..]];
        let built = build(rec, teams, &order, d, ov).map_err(|e| Cut { cause: CutCause::Build, step, turn, line_kind: Some(class_word(&e)) })?;
        let state = built.state;
        let truth = state.doubles_options();
        let mask = Box::new([mask_of(&truth[0]), mask_of(&truth[1])]);
        let deciding = |seat: usize| matches!(truth[seat].kind, OptKind::Turn | OptKind::Replace);
        for seat in 0..2 {
            if deciding(seat) && !mask[seat].iter().any(|x| *x) {
                return Err(cut(CutCause::Options));
            }
        }
        if (0..2).any(|seat| deciding(seat) != d.asked[seat]) {
            return Err(cut(CutCause::AskedMismatch));
        }
        let turn_kind = (0..2).any(|seat| deciding(seat) && (truth[seat].kind == OptKind::Turn) != (d.kind == Kind::Turn));
        if turn_kind || (d.kind == Kind::MidReplace) != state.turn_unfinished() {
            return Err(cut(CutCause::KindMismatch));
        }
        let open_kind = match d.kind {
            Kind::Turn => OpenKindCode::Turn,
            Kind::EndReplace => OpenKindCode::ReplaceEnd,
            Kind::MidReplace => OpenKindCode::ReplaceMid,
        };
        let mut asked = Vec::new();
        for seat in 0..2 {
            if !deciding(seat) {
                continue;
            }
            let cx = Ctx { state: &state, side: seat, opts: &truth[seat], mask: &mask[seat], picks: &order[seat], completed: &self.picks[seat].completed };
            let is_asked = crate::label::asked(&truth[seat], &mask[seat]);
            match seat_label(d, &cx) {
                Ok(label) if is_asked => asked.push(Asked { seat: seat as u8, label, open_kind }),
                Ok(_) => {}
                Err(m) if is_asked => return Err(cut(CutCause::Label(m))),
                Err(m) => return Err(cut(CutCause::FilledLabel(m))),
            }
        }
        Ok(Visit { step, kind: d.kind, turn: d.turn, state: Box::new(state), truth, mask, asked, fills: built.fills, played: d.played })
    }
}

/// The steps of a game in order, each visited once, with the asked decisions numbered from 0 (both seats, seat
/// 0 first). After a cut it gives nothing more; a cut of the reader comes after the last step kept.
pub struct Walker<'a> {
    replay: &'a Replay,
    next: usize,
    asked: u64,
    /// Asked seats of the visit given last, counted at the next call.
    last: u64,
    done: bool,
}

impl Walker<'_> {
    /// The next step, asked or not; the first cut; then None.
    pub fn next(&mut self, ov: &Overrides) -> Option<Result<Visit, Cut>> {
        if self.done {
            return None;
        }
        self.asked += self.last;
        self.last = 0;
        if self.next < self.replay.steps.len() {
            let r = self.replay.visit(self.next, ov);
            self.next += 1;
            match &r {
                Ok(v) => self.last = v.asked.len() as u64,
                Err(_) => self.done = true,
            }
            return Some(r);
        }
        self.done = true;
        self.replay.cut.clone().map(Err)
    }

    /// The number of the first asked decision of the visit given last (its second seat's is one more); before
    /// any visit, 0.
    pub fn asked_so_far(&self) -> u64 {
        self.asked
    }
}

// --------------------------------------------------------------------------------------------- game labels

/// A seat's game-level labels, from the record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeatGame {
    /// +1 won, 0 tie, -1 lost
    pub outcome: i8,
    /// 1 when the game ended by an explicit forfeit
    pub forfeit: u8,
    /// The seat's rating, -1 when empty or outside 0..=32767.
    pub rating: i16,
    /// The rating was neither empty nor in 0..=32767.
    pub rating_outside: bool,
    pub format: u8,
    pub series_game: u8,
    /// Own side, other side.
    pub completed: [u8; 2],
    pub team: [i32; 2],
    pub held_out: bool,
}

/// The game-level labels of `seat` (0 is side 1). `completed` per side: a member that never came out.
pub fn seat_game(rec: &Record, seat: u8, completed: [bool; 2]) -> SeatGame {
    let s = (seat as usize).min(1);
    let o = 1 - s;
    let outcome = if rec.winner == s as i8 {
        1
    } else if rec.winner == -1 {
        0
    } else {
        -1
    };
    let r = rec.rating[s];
    let rating_outside = r != -1 && !(0..=32767).contains(&r);
    let rating = if (0..=32767).contains(&r) { r as i16 } else { -1 };
    SeatGame {
        outcome,
        forfeit: (rec.end == 1) as u8,
        rating,
        rating_outside,
        format: rec.format,
        series_game: rec.series_game,
        completed: [completed[s] as u8, completed[o] as u8],
        team: [rec.teams[s] as i32, rec.teams[o] as i32],
        held_out: rec.held_out,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_inside_open_is_a_cut_before_the_first_decision_and_holds_no_text() {
        const MARK: &str = "|-message|marker 0x5EA7 text";
        PANIC_LINE.with(|p| *p.borrow_mut() = Some(MARK.to_string()));
        let rec = Record { lines: vec!["|start".into(), MARK.into()], ..Default::default() };
        let sheet = [MonSpec::default(); 6];
        let hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let r = Replay::open_why(&rec, [&sheet, &sheet], &cg_engine::sim::data::NO_OVERRIDES);
        std::panic::set_hook(hook);
        PANIC_LINE.with(|p| *p.borrow_mut() = None);
        let (left, cut) = r.err().expect("refused");
        assert_eq!(left, Left::CutBeforeFirst);
        let cut = cut.expect("a cut");
        assert_eq!((cut.cause, cut.step), (CutCause::Panic, 1));
        assert!(!format!("{:?}", cut).contains("0x5EA7"));
    }

    #[test]
    fn the_class_word_of_a_build_error_and_nothing_more() {
        assert_eq!(class_word("roster: p1 the record holds 5 members, the sheet 6"), "roster");
        assert_eq!(class_word("picks: a Pokémon at a position is not among the picks"), "picks");
        assert_eq!(class_word("|move|p1a: Somebody|Tackle"), "other");
    }

    #[test]
    fn game_labels_from_the_record() {
        let rec = Record { teams: [7, 3], format: 2, series_game: 1, rating: [1500, -1], winner: 1, end: 1, held_out: true, ..Default::default() };
        let a = seat_game(&rec, 0, [true, false]);
        assert_eq!((a.outcome, a.forfeit, a.rating, a.team, a.completed), (-1, 1, 1500, [7, 3], [1, 0]));
        let b = seat_game(&rec, 1, [true, false]);
        assert_eq!((b.outcome, b.rating, b.rating_outside, b.team, b.completed), (1, -1, false, [3, 7], [0, 1]));
        assert!(b.held_out);
        // a loss by inactivity is not a forfeit
        assert_eq!(seat_game(&Record { end: 2, ..rec.clone() }, 0, [false; 2]).forfeit, 0);
        assert_eq!(seat_game(&Record { winner: -1, ..rec.clone() }, 0, [false; 2]).outcome, 0);
        let odd = seat_game(&Record { rating: [40000, 0], ..rec }, 0, [false; 2]);
        assert_eq!((odd.rating, odd.rating_outside), (-1, true));
    }
}
