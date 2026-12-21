//! The check of `expand` behind `doubles_expand_check` (and `env/tests/doubles_expand.rs`, which includes this
//! file): every cell against the same turn played by hand and against the bare engine.
//!
//! Games are played in per-seat environments with seeded random legal pairs, in batches of `slots` games
//! (each batch its own environment and seed, one thread each, so the report is the same for any thread
//! count). Every `every`-th turn decision of a game is expanded with random candidate lists for both seats
//! (K0 and K1 from 1 to `k`, padding and repeated pairs; a seat with one legal pair gets exactly that pair).
//! For each cell:
//!
//! - by hand: a clone of the origin slot with `rng = Seeded::new(luck(..))` and `keep_end`, then the
//!   seats' pairs through `act_pair` as hand play gives them (origin at seat 0: seat 0's pair, then seat 1's
//!   only if seat 1 is asked in the same turn; origin at seat 1: seat 0's choice set from its pair, then seat
//!   1's pair). No counter of the slot is edited. Compared: State, both views, both open views, luck, steps,
//!   `asked_in_game`, `act_rows`, `act_steps`, `ended`, the result, and for a live cell its pending decision,
//!   `decision` and pair mask;
//! - bare: the origin State stepped with `step_doubles` and the two pairs' choices built here, then on while
//!   no seat has two or more legal pairs (the single pairs filled), to the first asked seat or the end;
//!   compared: State, rows, steps;
//! - its observations of both seats run through `obs::doubles::open::check`; a live cell's equal the hand
//!   cell's but for `slot`; numbering: `episode` the origin's, `turn` not smaller, `decision` greater (D+2
//!   when seat 0 was pending and seat 1 has a choice).
//!
//! Replaces are then answered with random legal pairs through the child's `act` (and the same pairs by hand)
//! until every cell is at a turn or finished, comparing after each. Some live cells are expanded again (depth
//! 2) and compared the same way. The environment must be unchanged by all of it (its slots' `Debug` text,
//! counters, results, totals).

#![allow(dead_code)]

use cg_engine::sim::doubles::{DSideOptions, PosChoice};
use cg_engine::sim::outcome::Seeded;
use cg_engine::sim::state::{State, SIDES};
use cg_engine::sim::{Kind, Row};
use env::doubles::cells::{DCells, KIND_FINISHED};
use env::doubles::open::DOpenBufs;
use env::doubles::{layout, unpair, DConfig, DCounters, DCtx, DKind, DResult, DSlot, DoublesEnv, N_PAIRS};
use env::teams::{mix, TeamPool};
use obs::doubles::open::{check, DOpen, OpenKind, KIND_ENDED};
use players::Rng;
use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// What to run.
#[derive(Clone, Copy, Debug)]
pub struct Opts {
    pub games: usize,
    pub seed: u64,
    pub threads: usize,
    /// candidates per seat at most
    pub k: usize,
    /// expand every this many turn decisions of a game
    pub every: u64,
    pub max_steps: u32,
    /// games in flight per batch
    pub slots: usize,
    pub pickers: [&'static str; 2],
}

/// The rows of the numbering table: who is pending at the call and whether the other seat has a choice.
pub const ROWS: [&str; 4] = ["seat 0 pending, seat 1 has a choice", "seat 0 pending, seat 1 has one pair", "seat 1 pending, seat 0 was asked", "seat 1 pending, seat 0 had one pair"];

/// How a cell stopped.
pub const STOPS: [&str; 9] = ["ended with a winner", "tie", "next turn", "replace at the end", "replace in the middle", "replace after a replace", "both seats replacing", "cap", "problem"];
pub const WIN: usize = 0;
pub const TIE: usize = 1;
pub const NEXT: usize = 2;
pub const END: usize = 3;
pub const MID: usize = 4;
pub const AFTER: usize = 5;
pub const BOTH: usize = 6;
pub const CAP: usize = 7;
pub const PROBLEM: usize = 8;

/// Everything counted; the same for any thread count.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub games: u64,
    /// turn decisions met, and expanded by row of the numbering table
    pub turn_decisions: u64,
    pub expanded: [u64; 4],
    pub cells: u64,
    /// cell states compared with hand play: at the first stop, and after answered replaces
    pub hand: u64,
    pub hand_after: u64,
    /// cells compared with the bare engine, and those it could not replay (an engine error)
    pub bare: u64,
    pub bare_skipped: u64,
    /// stops by kind (`STOPS`): first stops and stops after an answered replace
    pub stops: [u64; 9],
    /// cells that played through a turn in which no seat had a choice
    pub nobody_chose: u64,
    /// cell observations run through `check` (both seats)
    pub observations: u64,
    /// cells made by expanding a cell, and compared with hand play and the bare engine
    pub depth2_cells: u64,
    pub depth2_compared: u64,
    /// environments and children compared before and after
    pub unchanged_checks: u64,
    pub mismatches: u64,
    pub mismatch_kinds: BTreeMap<String, u64>,
    /// the first few mismatches, as text
    pub first: Vec<String>,
}

impl Report {
    /// Every count that must be 0: mismatches, and the coverage the check needs (cells made, every cell
    /// compared by hand, every cell replayed on the bare engine, at least one such replay, every depth-2
    /// cell compared).
    pub fn must_be_zero(&self) -> Vec<(&'static str, u64)> {
        vec![
            ("mismatches", self.mismatches),
            ("no cell made", (self.cells == 0) as u64),
            ("cells not compared by hand", self.cells.abs_diff(self.hand)),
            ("cells the bare engine could not replay", self.bare_skipped),
            ("no cell compared with the bare engine", (self.bare == 0) as u64),
            ("depth-2 cells not compared", self.depth2_cells.abs_diff(self.depth2_compared)),
        ]
    }

    pub fn clean(&self) -> bool {
        self.must_be_zero().iter().all(|x| x.1 == 0)
    }

    fn bad(&mut self, kind: &str, what: String) {
        self.mismatches += 1;
        *self.mismatch_kinds.entry(kind.to_string()).or_insert(0) += 1;
        if self.first.len() < 16 {
            self.first.push(format!("{}: {}", kind, what));
        }
    }

    fn merge(&mut self, b: Report) {
        self.games += b.games;
        self.turn_decisions += b.turn_decisions;
        for k in 0..4 {
            self.expanded[k] += b.expanded[k];
        }
        self.cells += b.cells;
        self.hand += b.hand;
        self.hand_after += b.hand_after;
        self.bare += b.bare;
        self.bare_skipped += b.bare_skipped;
        for k in 0..STOPS.len() {
            self.stops[k] += b.stops[k];
        }
        self.nobody_chose += b.nobody_chose;
        self.observations += b.observations;
        self.depth2_cells += b.depth2_cells;
        self.depth2_compared += b.depth2_compared;
        self.unchanged_checks += b.unchanged_checks;
        self.mismatches += b.mismatches;
        for (k, v) in b.mismatch_kinds {
            *self.mismatch_kinds.entry(k).or_insert(0) += v;
        }
        for f in b.first {
            if self.first.len() < 16 {
                self.first.push(f);
            }
        }
    }
}

/// The report as text (one count a line).
pub fn text(r: &Report, title: &str) -> String {
    let mut s = format!("{}\n", title);
    let mut line = |k: &str, v: u64| s.push_str(&format!("  {:<52} {:>12}\n", k, v));
    line("games", r.games);
    line("turn decisions met", r.turn_decisions);
    for (k, n) in ROWS.iter().zip(r.expanded) {
        line(&format!("expanded: {}", k), n);
    }
    line("cells", r.cells);
    line("cells compared by hand (first stop)", r.hand);
    line("cells compared by hand (after an answered replace)", r.hand_after);
    line("cells compared with the bare engine", r.bare);
    line("cells the bare engine could not replay", r.bare_skipped);
    for (k, n) in STOPS.iter().zip(r.stops) {
        line(&format!("stops: {}", k), n);
    }
    line("cells that played through a turn nobody chose in", r.nobody_chose);
    line("cell observations checked", r.observations);
    line("depth-2 cells", r.depth2_cells);
    line("depth-2 cells compared", r.depth2_compared);
    line("environments and children compared unchanged", r.unchanged_checks);
    line("mismatches", r.mismatches);
    for (k, n) in &r.mismatch_kinds {
        s.push_str(&format!("    {}: {}\n", k, n));
    }
    for f in &r.first {
        s.push_str(&format!("    {}\n", f));
    }
    s
}

fn deciding(k: Kind) -> bool {
    matches!(k, Kind::Turn | Kind::Replace)
}

/// The legal pairs of a seat's true options.
pub fn legal(t: &DSideOptions) -> Vec<u16> {
    let m = layout::pair_mask(t);
    (0..N_PAIRS as u16).filter(|&p| m[p as usize]).collect()
}

/// The numbering-table row of a game at a turn decision.
pub fn table_row(s: &DSlot) -> usize {
    let other = 1 - s.pending.seat as usize;
    let choice = legal(&s.truth[other]).len() >= 2;
    match (s.pending.seat, choice) {
        (0, true) => 0,
        (0, false) => 1,
        (_, true) => 2,
        _ => 3,
    }
}

/// The luck `expand` gives every cell of game `o`: the stated chain of `mix` over the call's seed and the
/// game's slot, episode and decision, written out here rather than through `cell_seed`.
pub fn luck(o: &DSlot, seed: u64) -> u64 {
    mix(mix(mix(seed, o.index as u64), o.episode), o.decision)
}

/// A cell played by hand (module doc); the result when the game ended.
pub fn hand_cell(o: &DSlot, cfg: &DConfig, pool: &TeamPool, seed: u64, p0: u16, p1: u16) -> (DSlot, Option<DResult>) {
    let mut c = DCounters::default();
    let mut cx = DCtx { cfg, pool, c: &mut c };
    let mut s = o.clone();
    s.rng = Seeded::new(luck(o, seed));
    s.keep_end = true;
    if o.pending.seat == 0 {
        let r = s.act_pair(&mut cx, p0);
        if r.is_none() && s.pending.seat == 1 && s.act_steps == 0 {
            let r = s.act_pair(&mut cx, p1);
            return (s, r);
        }
        (s, r)
    } else {
        let (l, r) = unpair(p0);
        let t = &o.truth[0];
        s.chosen[0] = [layout::pos_choice(&t.pos[0], l), layout::pos_choice(&t.pos[1], r)];
        let res = s.act_pair(&mut cx, p1);
        (s, res)
    }
}

/// One more pair answered by hand (a replace, or the next turn's decision).
pub fn hand_act(s: &mut DSlot, cfg: &DConfig, pool: &TeamPool, p: u16) -> Option<DResult> {
    let mut c = DCounters::default();
    let mut cx = DCtx { cfg, pool, c: &mut c };
    s.act_pair(&mut cx, p)
}

/// How the bare engine replay stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BareStop {
    Asked,
    Ended,
    Cap,
    Unimplemented,
    Error,
}

/// A cell's first stop on the bare engine (module doc).
#[derive(Clone, Debug)]
pub struct Bare {
    pub state: State,
    pub rows: Vec<Row>,
    pub steps: u32,
    pub stop: BareStop,
    /// steps played at a turn in which no seat had a choice
    pub nobody: u32,
    /// the last step played answered a replace
    pub last_replace: bool,
}

fn choices(t: &DSideOptions, p: u16) -> [PosChoice; 2] {
    let (l, r) = unpair(p);
    [layout::pos_choice(&t.pos[0], l).unwrap_or(PosChoice::Pass), layout::pos_choice(&t.pos[1], r).unwrap_or(PosChoice::Pass)]
}

pub fn bare_cell(o: &DSlot, seed: u64, p0: u16, p1: u16, max_steps: u32) -> Bare {
    let opts = o.state.doubles_options();
    let mut ch: [Option<[PosChoice; 2]>; SIDES] = [None; SIDES];
    for (side, p) in [p0, p1].into_iter().enumerate() {
        if deciding(opts[side].kind) {
            ch[side] = Some(choices(&opts[side], p));
        }
    }
    bare_run(o.state, Seeded::new(luck(o, seed)), o.steps, ch, max_steps)
}

/// The bare replay of one more pair `p` for a cell's pending seat (the other seat's stored choice, or its
/// single pair); None when the other seat is asked next with no step played.
pub fn bare_act(s: &DSlot, p: u16, max_steps: u32) -> Option<Bare> {
    let opts = s.state.doubles_options();
    let seat = s.pending.seat as usize;
    let other = 1 - seat;
    let mut ch: [Option<[PosChoice; 2]>; SIDES] = [None; SIDES];
    ch[seat] = Some(choices(&opts[seat], p));
    if deciding(opts[other].kind) {
        ch[other] = match s.chosen[other][0] {
            Some(c0) => Some([c0, s.chosen[other][1].unwrap_or(PosChoice::Pass)]),
            None => {
                let l = legal(&opts[other]);
                if l.len() != 1 || seat != 0 {
                    return None;
                }
                Some(choices(&opts[other], l[0]))
            }
        };
    }
    Some(bare_run(s.state, s.rng.clone(), s.steps, ch, max_steps))
}

/// Steps from `state` with the first step's choices `ch`, then on while no seat has two or more legal pairs.
fn bare_run(mut state: State, mut rng: Seeded, mut steps: u32, mut ch: [Option<[PosChoice; 2]>; SIDES], max_steps: u32) -> Bare {
    let mut rows = Vec::new();
    let unimpl = state.unimpl.count;
    let mut opts = state.doubles_options();
    let (mut nobody, mut first) = (0, true);
    loop {
        let last_replace = opts.iter().any(|t| t.kind == Kind::Replace);
        if !first && opts.iter().any(|t| t.kind == Kind::Turn) {
            nobody += 1;
        }
        first = false;
        let mut step_rows = Vec::new();
        let r = catch_unwind(AssertUnwindSafe(|| state.step_doubles(ch, &mut rng, Some(&mut step_rows))));
        let stop = |state, rows, steps, stop| Bare { state, rows, steps, stop, nobody, last_replace };
        if !matches!(r, Ok(Ok(()))) {
            return stop(state, rows, steps, BareStop::Error);
        }
        steps += 1;
        rows.extend_from_slice(&step_rows);
        if state.unimpl.count > unimpl {
            return stop(state, rows, steps, BareStop::Unimplemented);
        }
        if state.ended {
            return stop(state, rows, steps, BareStop::Ended);
        }
        if steps >= max_steps {
            return stop(state, rows, steps, BareStop::Cap);
        }
        opts = state.doubles_options();
        let l = [legal(&opts[0]), legal(&opts[1])];
        if !deciding(opts[0].kind) && !deciding(opts[1].kind) || l.iter().any(|x| x.is_empty()) {
            return stop(state, rows, steps, BareStop::Error);
        }
        if l.iter().any(|x| x.len() >= 2) {
            return stop(state, rows, steps, BareStop::Asked);
        }
        ch = [None; SIDES];
        for side in 0..SIDES {
            if deciding(opts[side].kind) {
                ch[side] = Some(choices(&opts[side], l[side][0]));
            }
        }
    }
}

/// The fields of a cell that differ from the hand cell's (module doc).
pub fn differs(cell: &DSlot, cell_done: bool, cell_winner: i8, hand: &DSlot, hand_res: Option<DResult>) -> Vec<&'static str> {
    let mut d = Vec::new();
    let hand_done = hand.ended;
    let hand_winner = hand_res.and_then(|r| r.winner).map_or(-1, |w| w as i8);
    let mut eq = |name: &'static str, same: bool| {
        if !same {
            d.push(name);
        }
    };
    eq("state", cell.state == hand.state);
    eq("views", cell.views == hand.views);
    eq("open views", cell.open_views == hand.open_views);
    eq("luck", format!("{:?}", cell.rng) == format!("{:?}", hand.rng));
    eq("steps", cell.steps == hand.steps);
    eq("asked_in_game", cell.asked_in_game == hand.asked_in_game);
    eq("act_rows", cell.act_rows == hand.act_rows);
    eq("act_steps", cell.act_steps == hand.act_steps);
    eq("ended", cell.ended == hand.ended);
    eq("done", cell_done == hand_done);
    if hand_res.is_some() {
        eq("winner", cell_winner == hand_winner);
    }
    if !cell_done && !hand_done {
        eq("pending", cell.pending == hand.pending);
        eq("decision", cell.decision == hand.decision);
        eq("pair mask", cell.pair_mask() == hand.pair_mask());
    }
    d
}

/// The bare replay against the cell: State, rows, steps.
pub fn bare_differs(cell: &DSlot, b: &Bare) -> Vec<&'static str> {
    let mut d = Vec::new();
    if cell.state != b.state {
        d.push("bare state");
    }
    if cell.act_rows != b.rows {
        d.push("bare rows");
    }
    if cell.steps != b.steps {
        d.push("bare steps");
    }
    let stopped_live = !cell.ended;
    if stopped_live != (b.stop == BareStop::Asked) {
        d.push("bare stop");
    }
    d
}

/// The kind of a cell's stop (`STOPS`); `from_replace`: the call that led here answered a replace.
pub fn stop_kind(cells: &DCells, c: usize, max_steps: u32, from_replace: bool) -> usize {
    let s = cells.slot(c);
    if cells.done()[c] != 0 {
        return if cells.winner()[c] >= 0 {
            WIN
        } else if s.state.ended {
            TIE
        } else if s.steps >= max_steps {
            CAP
        } else {
            PROBLEM
        };
    }
    if s.pending.kind == DKind::Turn {
        return NEXT;
    }
    let other = s.truth[1].kind == Kind::Replace && legal(&s.truth[1]).len() >= 2;
    if (s.pending.seat == 0 && other) || (s.pending.seat == 1 && s.act_steps == 0) {
        return BOTH;
    }
    if from_replace {
        return AFTER;
    }
    match s.open_kind() {
        OpenKind::ReplaceMid => MID,
        _ => END,
    }
}

/// `n` random candidates of a seat (`legal` its pairs) in a row of `k`, -1 elsewhere; a seat with one pair
/// gets exactly that pair once.
fn row(rng: &mut Rng, legal: &[u16], k: usize) -> Vec<i32> {
    let mut r = vec![-1i32; k];
    if legal.len() == 1 {
        r[rng.below(k)] = legal[0] as i32;
        return r;
    }
    let n = 1 + rng.below(k);
    let mut cols: Vec<usize> = (0..k).collect();
    for i in 0..n {
        let j = i + rng.below(k - i);
        cols.swap(i, j);
        r[cols[i]] = legal[rng.below(legal.len())] as i32;
    }
    // a repeated pair now and then
    if n >= 2 && rng.below(4) == 0 {
        r[cols[1]] = r[cols[0]];
    }
    r
}

/// Debug text of everything an environment holds that `expand` must not change.
fn env_text(e: &DoublesEnv) -> String {
    let slots: Vec<String> = (0..e.len()).map(|g| format!("{:?}", e.slot(g))).collect();
    format!("{:?} {:?} {:?} {} {}", slots, e.counters, e.results(), e.games_done, e.decisions)
}

fn cells_text(c: &DCells) -> String {
    let slots: Vec<String> = (0..c.len()).map(|k| format!("{:?}", c.slot(k))).collect();
    format!("{:?} {:?} {:?} {:?} {:?}", slots, c.origin(), c.done(), c.winner(), c.counters())
}

/// Every cell's observations of both seats: checked, finished cells zero, live cells equal to the hand
/// cells' but for `slot`, the numbering rules against the origin.
fn observations(r: &mut Report, cells: &DCells, hand: &[DSlot], origins: &[&DSlot], first: bool, at: &str) {
    let n = cells.len();
    for seat in 0..2u8 {
        let mut b = DOpenBufs::new(n);
        // stale data in the buffers: a finished cell must overwrite it
        b.rows.fill(1.0);
        b.kind.fill(7);
        if let Err(e) = cells.observe_open(Some(seat), b.batch(), None) {
            r.bad("observe", format!("{}: {}", at, e));
            continue;
        }
        for c in 0..n {
            let (o, e) = b.get(c);
            r.observations += 1;
            if let Err(m) = check(o.view(), &e) {
                r.bad("observation check", format!("{} cell {} seat {}: {}", at, c, seat, m));
                continue;
            }
            if cells.done()[c] != 0 {
                if e.kind != KIND_ENDED || e != (obs::doubles::open::OpenEntries { kind: KIND_ENDED, ..Default::default() }) || o != DOpen::default() {
                    r.bad("finished observation", format!("{} cell {} seat {}", at, c, seat));
                }
                if cells.pending(c) != (0, KIND_FINISHED) {
                    r.bad("finished pending", format!("{} cell {}", at, c));
                }
                continue;
            }
            let mut ho = DOpen::default();
            let mut he = hand[c].observe_open(seat as usize, &mut ho);
            he.slot = c as i32;
            if ho != o || he != e {
                r.bad("observation", format!("{} cell {} seat {}: {:?} vs hand {:?}", at, c, seat, e, he));
            }
            let og = origins[c];
            let ok = e.episode == og.episode && e.turn >= og.state.turn && e.decision > og.decision as i64;
            if !ok {
                r.bad("numbering", format!("{} cell {}: {:?} from decision {} turn {}", at, c, e, og.decision, og.state.turn));
            }
        }
    }
    if first {
        for c in 0..n {
            if cells.done()[c] == 0 && origins[c].pending.seat == 0 && table_row(origins[c]) == 0 && cells.slot(c).decision != origins[c].decision + 2 {
                r.bad("numbering", format!("{} cell {}: decision {} from {} (seat 1 had a choice)", at, c, cells.slot(c).decision, origins[c].decision));
            }
        }
    }
}

/// Compares every cell of `cells` (made from `parent` slots by `seed`) with hand play and the bare engine;
/// returns the hand cells.
fn compare_cells(r: &mut Report, cells: &DCells, parent: &dyn Fn(usize) -> DSlot, rows: (&[i32], &[i32], usize, usize), seed: u64, cfg: &DConfig, pool: &TeamPool, at: &str, depth2: bool) -> Vec<DSlot> {
    let (p0s, p1s, k0, k1) = rows;
    let mut hands = Vec::with_capacity(cells.len());
    let mut origins = Vec::with_capacity(cells.len());
    for c in 0..cells.len() {
        let (g, i, j) = cells.origin()[c];
        let (g, i, j) = (g as usize, i as usize, j as usize);
        let o = parent(g);
        let (p0, p1) = (p0s[g * k0 + i] as u16, p1s[g * k1 + j] as u16);
        let (h, hr) = hand_cell(&o, cfg, pool, seed, p0, p1);
        let d = differs(cells.slot(c), cells.done()[c] != 0, cells.winner()[c], &h, hr);
        if depth2 {
            r.depth2_compared += 1;
        } else {
            r.hand += 1;
        }
        if !d.is_empty() {
            r.bad(if depth2 { "depth 2 hand" } else { "hand" }, format!("{} cell {} (game {} pairs {} {}): {:?}", at, c, g, p0, p1, d));
        }
        let b = bare_cell(&o, seed, p0, p1, cfg.max_steps);
        if b.stop == BareStop::Error {
            r.bare_skipped += 1;
        } else {
            r.bare += 1;
            let d = bare_differs(cells.slot(c), &b);
            if !d.is_empty() {
                r.bad("bare", format!("{} cell {} (game {} pairs {} {}): {:?} stop {:?}", at, c, g, p0, p1, d, b.stop));
            }
        }
        if b.nobody > 0 {
            r.nobody_chose += 1;
        }
        if !depth2 {
            r.stops[stop_kind(cells, c, cfg.max_steps, b.last_replace && b.stop == BareStop::Asked)] += 1;
        }
        hands.push(h);
        origins.push(o);
    }
    let refs: Vec<&DSlot> = origins.iter().collect();
    observations(r, cells, &hands, &refs, true, at);
    hands
}

/// One batch: an environment of `o.slots` games played until `target` games finished.
fn batch(pool: &Arc<TeamPool>, o: &Opts, b: u64, target: u64) -> Report {
    let mut r = Report::default();
    let cfg = DConfig { games: o.slots, seed: mix(o.seed, b), max_steps: o.max_steps, stop_on_unimplemented: true };
    let mut env = match DoublesEnv::new_per_seat(pool.clone(), cfg, o.pickers) {
        Ok(e) => e,
        Err(e) => {
            r.bad("environment", e);
            return r;
        }
    };
    let n = env.len();
    let mut ticks = vec![0u64; n];
    let mut call = 0u64;
    while env.games_done < target && call < 200_000 {
        call += 1;
        let mut rng = Rng::new(mix(mix(o.seed, b), call));
        let (k0, k1) = (1 + rng.below(o.k), 1 + rng.below(o.k));
        let mut p0 = vec![-1i32; n * k0];
        let mut p1 = vec![-1i32; n * k1];
        let mut any = false;
        for g in 0..n {
            let s = env.slot(g);
            if s.pending.kind != DKind::Turn {
                continue;
            }
            r.turn_decisions += 1;
            ticks[g] += 1;
            if ticks[g] % o.every != 0 {
                continue;
            }
            r.expanded[table_row(s)] += 1;
            p0[g * k0..(g + 1) * k0].copy_from_slice(&row(&mut rng, &legal(&s.truth[0]), k0));
            p1[g * k1..(g + 1) * k1].copy_from_slice(&row(&mut rng, &legal(&s.truth[1]), k1));
            any = true;
        }
        if any {
            let seed = mix(mix(o.seed, b), call ^ 0x5eed);
            let full = call % 8 == 1;
            let before = full.then(|| env_text(&env));
            one_table(&mut r, &env, (&p0, &p1, k0, k1), seed, &mut rng, o, full, &format!("batch {} call {}", b, call));
            if let Some(t) = before {
                r.unchanged_checks += 1;
                if env_text(&env) != t {
                    r.bad("environment changed", format!("batch {} call {}", b, call));
                }
            }
        }
        let acts: Vec<u16> = (0..n)
            .map(|g| {
                let l = legal(&env.slot(g).truth[env.slot(g).pending.seat as usize]);
                l[Rng::new(mix(mix(mix(o.seed, b), call), g as u64)).below(l.len())]
            })
            .collect();
        if let Err(e) = env.act(&acts) {
            r.bad("environment act", e);
            break;
        }
    }
    r.games = env.games_done;
    r
}

/// Expands one table, compares, answers replaces, expands some cells again.
fn one_table(r: &mut Report, env: &DoublesEnv, rows: (&[i32], &[i32], usize, usize), seed: u64, rng: &mut Rng, o: &Opts, full: bool, at: &str) {
    let (p0, p1, k0, k1) = rows;
    let cfg = *env.config();
    let pool = env.pool();
    let mut cells = match env.expand(p0, p1, k0, k1, seed) {
        Ok(c) => c,
        Err(e) => {
            r.bad("expand", format!("{}: {}", at, e));
            return;
        }
    };
    r.cells += cells.len() as u64;
    let parent = |g: usize| env.slot(g).clone();
    let mut hands = compare_cells(r, &cells, &parent, rows, seed, &cfg, pool, at, false);
    let n = cells.len();
    // answer replaces until every cell is at a turn or finished
    for round in 0..16 {
        let mut acts = vec![-1i32; n];
        let mut any = false;
        for c in 0..n {
            let (seat, kind) = cells.pending(c);
            if kind == DKind::Replace.code() {
                let l = legal(&cells.slot(c).truth[seat as usize]);
                acts[c] = l[rng.below(l.len())] as i32;
                any = true;
            }
        }
        if !any {
            break;
        }
        let mut bares: Vec<Option<Bare>> = (0..n).map(|c| if acts[c] >= 0 { bare_act(cells.slot(c), acts[c] as u16, cfg.max_steps) } else { None }).collect();
        let key = |cells: &DCells| -> Vec<(State, String, u64, u32, u8)> {
            (0..n).filter(|&c| acts[c] < 0).map(|c| (cells.slot(c).state, format!("{:?} {:?}", cells.slot(c).rng, cells.slot(c).pending), cells.slot(c).decision, cells.slot(c).act_steps, cells.done()[c])).collect()
        };
        let was = key(&cells);
        if let Err(e) = cells.act(&acts) {
            r.bad("child act", format!("{} round {}: {}", at, round, e));
            return;
        }
        if was != key(&cells) {
            r.bad("child act", format!("{} round {}: a cell given -1 changed", at, round));
        }
        let mut res = vec![None; n];
        for c in 0..n {
            if let Some(b) = bares[c].take() {
                if b.stop == BareStop::Error {
                    r.bare_skipped += 1;
                } else {
                    r.bare += 1;
                    if b.nobody > 0 {
                        r.nobody_chose += 1;
                    }
                    let d = bare_differs(cells.slot(c), &b);
                    if !d.is_empty() {
                        r.bad("bare after a replace", format!("{} round {} cell {}: {:?} stop {:?}", at, round, c, d, b.stop));
                    }
                }
            }
            if acts[c] >= 0 {
                res[c] = hand_act(&mut hands[c], &cfg, pool, acts[c] as u16);
                let d = differs(cells.slot(c), cells.done()[c] != 0, cells.winner()[c], &hands[c], res[c]);
                r.hand_after += 1;
                if !d.is_empty() {
                    r.bad("hand after a replace", format!("{} round {} cell {}: {:?}", at, round, c, d));
                }
                r.stops[stop_kind(&cells, c, cfg.max_steps, true)] += 1;
            }
        }
        let origins: Vec<DSlot> = (0..n).map(|c| env.slot(cells.origin()[c].0 as usize).clone()).collect();
        let refs: Vec<&DSlot> = origins.iter().collect();
        observations(r, &cells, &hands, &refs, false, &format!("{} round {}", at, round));
    }
    for c in 0..n {
        let (_, kind) = cells.pending(c);
        if kind != DKind::Turn.code() && kind != KIND_FINISHED {
            r.bad("replaces answered", format!("{} cell {} still at kind {}", at, c, kind));
        }
    }
    // depth 2: about a third of the live cells, up to 3 candidates a seat
    let (q0, q1) = (1 + rng.below(3), 1 + rng.below(3));
    let mut d0 = vec![-1i32; n * q0];
    let mut d1 = vec![-1i32; n * q1];
    let mut any = false;
    for c in 0..n {
        let s = cells.slot(c);
        if cells.done()[c] != 0 || s.pending.kind != DKind::Turn || rng.below(3) != 0 {
            continue;
        }
        d0[c * q0..(c + 1) * q0].copy_from_slice(&row(rng, &legal(&s.truth[0]), q0));
        d1[c * q1..(c + 1) * q1].copy_from_slice(&row(rng, &legal(&s.truth[1]), q1));
        any = true;
    }
    if !any || o.k == 0 {
        return;
    }
    let before = full.then(|| cells_text(&cells));
    let seed2 = mix(seed, 2);
    match cells.expand(&d0, &d1, q0, q1, seed2) {
        Ok(gc) => {
            r.depth2_cells += gc.len() as u64;
            let parent = |c: usize| cells.slot(c).clone();
            compare_cells(r, &gc, &parent, (&d0, &d1, q0, q1), seed2, &cfg, pool, &format!("{} depth 2", at), true);
        }
        Err(e) => r.bad("depth 2 expand", format!("{}: {}", at, e)),
    }
    if let Some(t) = before {
        r.unchanged_checks += 1;
        if cells_text(&cells) != t {
            r.bad("child changed", at.to_string());
        }
    }
}

/// Runs the check: `games` finished games in batches of `slots`, on `threads` threads; the same report for
/// any thread count.
pub fn run(pool: &Arc<TeamPool>, o: &Opts) -> Report {
    let per = (o.slots as u64 * 2).max(1);
    let nb = (o.games as u64).div_ceil(per);
    let target = |b: u64| per.min(o.games as u64 - b * per);
    let out: Vec<Mutex<Option<Report>>> = (0..nb).map(|_| Mutex::new(None)).collect();
    let next = AtomicUsize::new(0);
    let work = || loop {
        let b = next.fetch_add(1, Ordering::Relaxed) as u64;
        if b >= nb {
            break;
        }
        let rep = batch(pool, o, b, target(b));
        *out[b as usize].lock().unwrap() = Some(rep);
    };
    if o.threads <= 1 {
        work();
    } else {
        std::thread::scope(|sc| {
            for _ in 0..o.threads.min(nb as usize).max(1) {
                sc.spawn(work);
            }
        });
    }
    let mut r = Report::default();
    for x in out {
        r.merge(x.into_inner().unwrap().expect("every batch ran"));
    }
    r
}
