//! The twin check of the open observation behind `doubles_open_twin` (and `env/tests/doubles_open_twin.rs`,
//! which includes this file). Interface D2 section 3: an observation is the same whichever unseen members
//! the other side brought, and whatever the other seat chose this turn.
//!
//! Each game is drawn as a per-seat environment draws slot g's first game (teams, the pickers' picks, the
//! game's luck) and played with seeded random legal pairs. Beside it run up to three twins in which the side
//! that is not checked brings, in its back slots, members it left out: both back slots exchanged, or one of
//! them only (the checked seat alternates by game). Each twin is played with the same seed and the same
//! pairs. The tool keeps its own record, per game and side, of the members that have entered (the Enter
//! rows of the steps played, through that game's picks); no other row names a member that has not entered.
//! After every step, in this order:
//!
//! - (a) if the members of the other side that have entered differ between the games (by the records), the
//!   pair stops;
//! - (b) if the step's rows differ (anything that reads the bench), the pair stops;
//! - (c) else the checked seat's open observation and its eight entries must be byte-identical at the new
//!   decision, whoever is pending. A difference is a mismatch, and so is a pair the twin cannot take.
//!
//! A member that is the same in both games may enter without ending the comparison. A twin is played only
//! when the start uses luck the same way: for each exchanged slot, whether its speed ties with the other
//! side's slot of the same number must be the same in both games (the start's actions are sorted by slot,
//! then speed, ties shuffled).
//!
//! The other seat's choice: at every decision where seat 0 is pending and seat 1 will be asked in the same
//! step, seat 0 answers up to six different ways in copies of the game (a Mega pair, a switch pair, two pairs
//! that differ only in a target when legal, then random ones): seat 1's observation must be the same in all,
//! and seat 0's the one it had, but for `pending` and `decision`. Seat 1 then answers the same pair in every
//! copy; where the copies played the same rows and hold the same State but for the queue (seat 0's choices
//! not yet played), the asked seat's observation must be the same. At every replace in the middle of a turn,
//! a not-yet-played move of the other side is changed in a copy's queue (another of its moves, another
//! target) and the asked seat's observation must not change. Every observation made is run through
//! `obs::doubles::open::check`, and its seat's open view and observation must show as brought exactly the
//! other side's members in the record (`rows.brought`, `field.seen`); so must the other seat's view of each
//! twin. Counts are the same for any thread count.

#![allow(dead_code)]

use cg_engine::sim::abilities::ability_implemented;
use cg_engine::sim::battle::Sim;
use cg_engine::sim::items::item_implemented;
use cg_engine::sim::outcome::Seeded;
use cg_engine::sim::state::{ActionKind, Queue, State};
use cg_engine::sim::log::Fx;
use cg_engine::sim::{Kind, Row};
use env::doubles::{layout, seat_picks, unpair, DConfig, DCounters, DCtx, DResult, DSlot, N_PAIRS};
use env::teams::{mix, Team, TeamMode, TeamPool};
use obs::doubles::open::{check, DOpen, DOpenRef, OpenEntries, OpenKind, FIELD_COLS, ROW_COLS};
use players::doubles::view::{DView, ROSTER};
use players::Rng;
use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// What to run.
#[derive(Clone, Copy, Debug)]
pub struct Opts {
    pub games: usize,
    pub seed: u64,
    pub threads: usize,
    pub max_steps: u32,
    pub pickers: [&'static str; 2],
}

/// The twins of a game: which back slots hold members the other side left out.
pub const VARIANTS: [&str; 3] = ["both back slots exchanged", "the first back slot exchanged", "the second back slot exchanged"];

/// Everything counted; the same for any thread count.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub games: u64,
    /// games that ended or stopped before their first asked decision, by reason
    pub no_decision: BTreeMap<String, u64>,
    /// twins played, by variant
    pub accepted: [u64; 3],
    /// twins not played, by variant and reason
    pub rejected: BTreeMap<String, u64>,
    /// checked-seat comparisons of game and twin, by variant and kind (turn, replace at the end, replace in
    /// the middle)
    pub compared: [[u64; 3]; 3],
    /// of which the checked seat was not the pending one, by variant
    pub compared_not_pending: [u64; 3],
    /// why each pair stopped (or that it played to the end), by variant and cause
    pub stopped: BTreeMap<String, u64>,
    /// decisions where seat 0 answered several ways, by kind
    pub other_seat: [u64; 3],
    /// seat 0's answers in those (all of them)
    pub other_seat_answers: u64,
    /// of those decisions: with a Mega pair, a switch pair, two pairs that differ only in a target
    pub other_seat_with: [u64; 3],
    /// copies compared after seat 1's same answer, by the kind of the decision that followed
    pub queued_compared: [u64; 3],
    /// copies with the same rows whose State differs apart from the queue (not compared)
    pub queued_state_differs: u64,
    /// queue edits compared at a replace in the middle of a turn: a move changed, a target changed
    pub queue_edits: [u64; 2],
    /// replaces in the middle of a turn with no move of the other side left in the queue
    pub queue_nothing: u64,
    /// asked decisions of the games (both seats), and observations run through `check`
    pub decisions: u64,
    pub checked: u64,
    /// open views and observations checked against the record of members that have entered
    pub seen_views: u64,
    pub seen_observations: u64,
    pub mismatches: u64,
    pub mismatch_kinds: BTreeMap<String, u64>,
    pub check_failures: u64,
    /// the first few mismatches and check failures, as text (game order)
    pub first: Vec<String>,
}

impl Report {
    /// Every count that must be 0.
    pub fn must_be_zero(&self) -> Vec<(&'static str, u64)> {
        vec![("mismatches", self.mismatches), ("check failures", self.check_failures)]
    }

    pub fn clean(&self) -> bool {
        self.must_be_zero().iter().all(|x| x.1 == 0)
    }

    fn note(&mut self, what: String) {
        if self.first.len() < 16 {
            self.first.push(what);
        }
    }

    fn merge(&mut self, b: Report) {
        self.games += b.games;
        add_map(&mut self.no_decision, b.no_decision);
        add_map(&mut self.rejected, b.rejected);
        for v in 0..3 {
            self.accepted[v] += b.accepted[v];
            self.compared_not_pending[v] += b.compared_not_pending[v];
            for k in 0..3 {
                self.compared[v][k] += b.compared[v][k];
            }
        }
        for k in 0..3 {
            self.other_seat[k] += b.other_seat[k];
            self.other_seat_with[k] += b.other_seat_with[k];
            self.queued_compared[k] += b.queued_compared[k];
        }
        self.other_seat_answers += b.other_seat_answers;
        self.queued_state_differs += b.queued_state_differs;
        for k in 0..2 {
            self.queue_edits[k] += b.queue_edits[k];
        }
        self.queue_nothing += b.queue_nothing;
        add_map(&mut self.stopped, b.stopped);
        self.decisions += b.decisions;
        self.checked += b.checked;
        self.seen_views += b.seen_views;
        self.seen_observations += b.seen_observations;
        self.mismatches += b.mismatches;
        add_map(&mut self.mismatch_kinds, b.mismatch_kinds);
        self.check_failures += b.check_failures;
        for f in b.first {
            self.note(f);
        }
    }

    fn mismatch(&mut self, kind: &str, what: String) {
        self.mismatches += 1;
        *self.mismatch_kinds.entry(kind.to_string()).or_default() += 1;
        self.note(format!("mismatch: {}", what));
    }

    fn count(m: &mut BTreeMap<String, u64>, k: &str) {
        *m.entry(k.to_string()).or_default() += 1;
    }
}

fn add_map(a: &mut BTreeMap<String, u64>, b: BTreeMap<String, u64>) {
    for (k, v) in b {
        *a.entry(k).or_default() += v;
    }
}

/// The column of a kind in the per-kind counts.
fn kind_index(k: OpenKind) -> usize {
    match k {
        OpenKind::Turn => 0,
        OpenKind::ReplaceEnd => 1,
        OpenKind::ReplaceMid => 2,
    }
}

fn kind_name(k: OpenKind) -> &'static str {
    ["a turn", "a replace at the end of a turn", "a replace in the middle of a turn"][kind_index(k)]
}

/// The first array (and index) where two observations differ bit for bit.
fn first_diff(x: &DOpen, y: &DOpen) -> Option<String> {
    let (a, b) = (x.view(), y.view());
    fn floats(n: &str, a: &[f32], b: &[f32]) -> Option<String> {
        a.iter().zip(b).position(|(p, q)| p.to_bits() != q.to_bits()).map(|i| format!("{}[{}] {} / {}", n, i, a[i], b[i]))
    }
    fn ints<T: PartialEq + std::fmt::Debug>(n: &str, a: &[T], b: &[T]) -> Option<String> {
        a.iter().zip(b).position(|(p, q)| p != q).map(|i| format!("{}[{}] {:?} / {:?}", n, i, a[i], b[i]))
    }
    let DOpenRef { rows, row_ids, field, positions, pos_rows, last, last_ids, context, actions, action_ids, pair_mask } = a;
    floats("rows", rows, b.rows)
        .or_else(|| ints("row_ids", row_ids, b.row_ids))
        .or_else(|| floats("field", field, b.field))
        .or_else(|| floats("positions", positions, b.positions))
        .or_else(|| ints("pos_rows", pos_rows, b.pos_rows))
        .or_else(|| floats("last", last, b.last))
        .or_else(|| ints("last_ids", last_ids, b.last_ids))
        .or_else(|| floats("context", context, b.context))
        .or_else(|| floats("actions", actions, b.actions))
        .or_else(|| ints("action_ids", action_ids, b.action_ids))
        .or_else(|| ints("pair_mask", pair_mask, b.pair_mask))
}

/// The first difference of two observations with their entries.
fn diff_with_entries(a: &(DOpen, OpenEntries), b: &(DOpen, OpenEntries)) -> Option<String> {
    first_diff(&a.0, &b.0).or_else(|| (a.1 != b.1).then(|| format!("entries {:?} / {:?}", a.1, b.1)))
}

/// One game's work: settings shared by every game.
struct Ctx<'a> {
    pool: &'a TeamPool,
    cfg: DConfig,
    pickers: [&'static str; 2],
    seed: u64,
}

/// Mismatch kinds: a seat's open view or observation shows as brought other members of the other side than
/// those that have entered.
pub const SEEN_VIEW: &str = "seen members: the open view's brought differs from the members that entered";
pub const SEEN_OBS: &str = "seen members: the observation's brought or seen differs from the members that entered";

/// Adds to `rec` (per side, a bit per roster index) the members the Enter rows of `rows` bring in, through
/// the game's picks. Reads nothing else.
pub fn entered(rec: &mut [u8; 2], rows: &[Row], picks: &[[u8; 4]; 2]) {
    for r in rows {
        if let Row::Enter { p, .. } = *r {
            let (side, slot) = (p.0 as usize, p.1 as usize);
            if side < 2 && slot < 4 {
                rec[side] |= 1 << picks[side][slot];
            }
        }
    }
}

fn members(bits: u8) -> String {
    format!("{:?}", (0..ROSTER).filter(|&r| bits & 1 << r != 0).collect::<Vec<_>>())
}

/// Seat `seat`'s open view of the other side marks brought exactly the members in `rec`.
pub fn seen_view(s: &DSlot, seat: usize, rec: [u8; 2], rep: &mut Report, at: &str) {
    let v = &s.open_views.as_ref().expect("open views")[seat];
    let got = (0..ROSTER).filter(|&r| v.sides[1].mons[r].brought).fold(0u8, |m, r| m | 1 << r);
    let want = rec[1 - seat];
    rep.seen_views += 1;
    if got != want {
        rep.mismatch(SEEN_VIEW, format!("{} seat {}: view {} / entered {}", at, seat, members(got), members(want)));
    }
}

/// The observation of `seat` agrees with `rec`: their rows brought (entered), not brought (four entered,
/// not this one) or unknown, and `field.seen`.
fn seen_obs(o: &DOpen, seat: usize, rec: [u8; 2], rep: &mut Report, at: &str) {
    let col = |t: &[obs::doubles::layout::Col], n: &str| t.iter().find(|c| c.name == n).expect("a column").offset;
    let (b, f) = (col(ROW_COLS, "brought"), col(FIELD_COLS, "seen"));
    let want = rec[1 - seat];
    let n = want.count_ones();
    rep.seen_observations += 1;
    let mut bad = None;
    for r in 0..ROSTER {
        let k = if want & 1 << r != 0 { 0 } else if n >= 4 { 1 } else { 2 };
        let exp: [f32; 3] = std::array::from_fn(|i| (i == k) as u8 as f32);
        let got = &o.rows[ROSTER + r][b..b + 3];
        if got.iter().zip(&exp).any(|(x, y)| x.to_bits() != y.to_bits()) {
            bad = Some(format!("row {} brought {:?}, want {:?}", ROSTER + r, got, exp));
            break;
        }
    }
    let seen = (n as f32 / 4.0).min(1.0);
    if bad.is_none() && o.field[f].to_bits() != seen.to_bits() {
        bad = Some(format!("field seen {}, want {}", o.field[f], seen));
    }
    if let Some(d) = bad {
        rep.mismatch(SEEN_OBS, format!("{} seat {}: {} (entered {})", at, seat, d, members(want)));
    }
}

/// A slot's observation of `seat`, run through `check` and checked against `rec`, the members of each side
/// that have entered.
fn observe(s: &DSlot, seat: usize, rec: [u8; 2], rep: &mut Report, at: &str) -> (DOpen, OpenEntries) {
    let mut o = DOpen::default();
    let e = s.observe_open(seat, &mut o);
    rep.checked += 1;
    if let Err(m) = check(o.view(), &e) {
        rep.check_failures += 1;
        rep.note(format!("check: {} seat {}: {}", at, seat, m));
    }
    seen_view(s, seat, rec, rep, at);
    if !s.ended {
        seen_obs(&o, seat, rec, rep, at);
    }
    (o, e)
}

/// Both seats' observations and open views of a slot checked against `rec` (the comparison every
/// observation gets).
pub fn check_seen(s: &DSlot, rec: [u8; 2], rep: &mut Report, at: &str) {
    for seat in 0..2 {
        observe(s, seat, rec, rep, at);
    }
}

/// How the first member that made the records differ entered: the game's rows, then the twin's.
fn seen_cause(rows: [(&[Row], &[u8; 4]); 2], side: usize, kind: Option<OpenKind>, diff: u8) -> String {
    for (rows, picks) in rows {
        for r in rows {
            if let Row::Enter { p, forced } = *r {
                if p.0 as usize == side && (p.1 as usize) < 4 && diff & (1 << picks[p.1 as usize]) != 0 {
                    let how = match (forced, kind) {
                        (true, _) => "forced in (drag, Red Card)",
                        (false, None) => "before the first decision",
                        (false, Some(OpenKind::Turn)) => "a switch chosen at a turn",
                        (false, Some(OpenKind::ReplaceEnd)) => "a replace at the end of a turn",
                        (false, Some(OpenKind::ReplaceMid)) => "a replace in the middle of a turn",
                    };
                    return format!("(a) seen: {}", how);
                }
            }
        }
    }
    "(a) seen: no entry found".into()
}

/// The first row two steps differ in, as its kind (an HP change with its cause in the first game).
fn rows_cause(a: &[Row], b: &[Row]) -> String {
    match a.iter().zip(b).position(|(x, y)| x != y) {
        Some(i) => match a[i] {
            Row::Hp { cause, .. } => format!("(b) rows differ: hp, by {}", fx_text(cause)),
            _ => format!("(b) rows differ: {}", a[i].kind()),
        },
        None => "(b) rows differ: number of rows".into(),
    }
}

fn fx_text(fx: Fx) -> String {
    match fx {
        Fx::Move(m) => format!("move {}", m.id()),
        Fx::Recoil(m) => format!("recoil of {}", m.id()),
        Fx::Drain(m) => format!("drain of {}", m.id()),
        Fx::Crash(m) => format!("crash of {}", m.id()),
        Fx::Cost(m) => format!("cost of {}", m.id()),
        Fx::Ability(a) => format!("ability {}", a.id()),
        Fx::Item(x) => format!("item {}", x.id()),
        Fx::Cond(c) => format!("condition {}", c.id()),
        _ => format!("{:?}", fx).to_lowercase(),
    }
}

/// The start's action speed of `slot` on both sides of a game started from `picks` (the start's sort
/// keys; the back slots stand on the bench after the start, so their speed is the one the start used).
fn start_speeds(cx: &Ctx, teams: &[Team; 2], picks: [[u8; 4]; 2], seed: u64) -> Result<[[i32; 4]; 2], String> {
    let mut rng = Seeded::new(mix(seed, 1));
    let r = catch_unwind(AssertUnwindSafe(|| State::start_doubles_under([&teams[0][..], &teams[1][..]], picks, &mut rng, None, cx.pool.overrides())));
    let mut st = match r {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => return Err(format!("start error: {}", e)),
        Err(_) => return Err("start panic".into()),
    };
    let mut o = Seeded::new(0);
    let mut sim = Sim::new(&mut st, &mut o);
    let mut out = [[0i32; 4]; 2];
    for (side, row) in out.iter_mut().enumerate() {
        for (slot, x) in row.iter_mut().enumerate() {
            *x = sim.action_speed(side, slot);
        }
    }
    Ok(out)
}

/// Why `seat_with` gave no game, as a short reason.
fn no_game_reason(e: &str) -> String {
    if e.contains("not implemented") {
        "an effect not implemented".into()
    } else if e.contains("panic") {
        "an engine panic".into()
    } else if e.contains("error") {
        "an engine error".into()
    } else {
        "the game ended before any decision".into()
    }
}

fn is_mega(a: u16) -> bool {
    (20..40).contains(&a)
}

fn is_switch(a: u16) -> bool {
    (40..44).contains(&a)
}

/// The same move slot and Mega choice aimed at another target.
fn target_only(a: u16, b: u16) -> bool {
    a != b && a < 40 && b < 40 && a / 5 == b / 5
}

/// Up to six distinct legal pairs of seat 0: a Mega pair, a switch pair and two pairs that differ only in a
/// target when legal, then random ones. Also which of the three it holds.
fn answers(legal: &[u16], rng: &mut Rng) -> (Vec<u16>, [bool; 3]) {
    let mut out: Vec<u16> = Vec::new();
    let mut held = [false; 3];
    let pick = |v: Vec<u16>, rng: &mut Rng| -> Option<u16> { (!v.is_empty()).then(|| v[rng.below(v.len())]) };
    let mega: Vec<u16> = legal.iter().copied().filter(|&p| is_mega(unpair(p).0) || is_mega(unpair(p).1)).collect();
    if let Some(p) = pick(mega, rng) {
        out.push(p);
        held[0] = true;
    }
    let sw: Vec<u16> = legal.iter().copied().filter(|&p| !out.contains(&p) && (is_switch(unpair(p).0) || is_switch(unpair(p).1))).collect();
    if let Some(p) = pick(sw, rng) {
        out.push(p);
        held[1] = true;
    }
    let mut twins: Vec<(u16, u16)> = Vec::new();
    for &p in legal {
        for &q in legal {
            let ((l1, r1), (l2, r2)) = (unpair(p), unpair(q));
            if p < q && ((r1 == r2 && target_only(l1, l2)) || (l1 == l2 && target_only(r1, r2))) {
                twins.push((p, q));
            }
        }
    }
    if !twins.is_empty() {
        let (p, q) = twins[rng.below(twins.len())];
        for x in [p, q] {
            if !out.contains(&x) {
                out.push(x);
            }
        }
        held[2] = true;
    }
    let mut rest: Vec<u16> = legal.iter().copied().filter(|p| !out.contains(p)).collect();
    while out.len() < 6 && !rest.is_empty() {
        out.push(rest.swap_remove(rng.below(rest.len())));
    }
    (out, held)
}

/// Seat 0 pending, seat 1 asked in the same step: several answers of seat 0 give seat 1 the same
/// observation, and seat 0 keeps its own; then seat 1's same answer in every copy, compared where the copies
/// played the same. False when it does not apply. `picks` and `rec`: the game's picks and record.
fn other_seat(cx: &Ctx, a: &DSlot, picks: &[[u8; 4]; 2], rec: [u8; 2], rep: &mut Report, at: &str, rng: &mut Rng) -> bool {
    if a.pending.seat != 0 || !matches!(a.truth[1].kind, Kind::Turn | Kind::Replace) {
        return false;
    }
    let pm1 = layout::pair_mask(&a.truth[1]);
    let legal1: Vec<u16> = (0..N_PAIRS as u16).filter(|&p| pm1[p as usize]).collect();
    if legal1.len() < 2 {
        return false;
    }
    let pm0 = layout::pair_mask(&a.truth[0]);
    let legal: Vec<u16> = (0..N_PAIRS as u16).filter(|&p| pm0[p as usize]).collect();
    if legal.len() < 2 {
        return false;
    }
    let (chosen, held) = answers(&legal, rng);
    let (b0, eb) = observe(a, 0, rec, rep, at);
    let mut copies: Vec<(DSlot, [u8; 2])> = Vec::new();
    let mut outs: Vec<(DOpen, OpenEntries)> = Vec::new();
    for &p in &chosen {
        let mut x = a.clone();
        x.keep_end = true;
        let mut c = DCounters::default();
        let mut cxx = DCtx { cfg: &cx.cfg, pool: cx.pool, c: &mut c };
        let r = x.act_pair(&mut cxx, p);
        if r.is_some() || x.pending.seat != 1 || x.act_steps != 0 {
            rep.mismatch("the other seat's choice: seat 1 not asked in the same step", format!("{}: seat 0 pair {}", at, p));
            return true;
        }
        let mut rx = rec;
        entered(&mut rx, &x.act_rows, picks);
        let o1 = observe(&x, 1, rx, rep, at);
        let (o0, e0) = observe(&x, 0, rx, rep, at);
        let want = OpenEntries { pending: 0, decision: eb.decision + 1, ..eb };
        if let Some(d) = first_diff(&o0, &b0) {
            rep.mismatch("the other seat's choice: seat 0's observation changed by its own answer", format!("{}: pair {}: {}", at, p, d));
        } else if e0 != want {
            rep.mismatch("the other seat's choice: seat 0's entries", format!("{}: {:?}, want {:?}", at, e0, want));
        }
        outs.push(o1);
        copies.push((x, rx));
    }
    for (k, o) in outs.iter().enumerate().skip(1) {
        if let Some(d) = diff_with_entries(&outs[0], o) {
            rep.mismatch("the other seat's choice: seat 1 sees seat 0's choice", format!("{}: pairs {} / {}: {}", at, chosen[0], chosen[k], d));
            break;
        }
    }
    rep.other_seat_answers += chosen.len() as u64;
    for k in 0..3 {
        rep.other_seat_with[k] += held[k] as u64;
    }
    // seat 1 answers the same in every copy; seat 0's choices not yet played sit in the queue
    let q = legal1[rng.below(legal1.len())];
    let mut after: Vec<(DSlot, State, [u8; 2])> = Vec::new();
    for (mut x, mut rx) in copies {
        let mut c = DCounters::default();
        let mut cxx = DCtx { cfg: &cx.cfg, pool: cx.pool, c: &mut c };
        if x.act_pair(&mut cxx, q).is_some() {
            continue;
        }
        entered(&mut rx, &x.act_rows, picks);
        let mut st = x.state;
        st.queue = Queue::default();
        after.push((x, st, rx));
    }
    let mut done = vec![false; after.len()];
    for i in 0..after.len() {
        if done[i] {
            continue;
        }
        let base = observe(&after[i].0, after[i].0.pending.seat as usize, after[i].2, rep, at);
        for j in i + 1..after.len() {
            if done[j] || after[j].0.act_rows != after[i].0.act_rows || after[j].0.pending != after[i].0.pending {
                continue;
            }
            done[j] = true;
            if after[j].1 != after[i].1 {
                rep.queued_state_differs += 1;
                continue;
            }
            let kind = after[i].0.open_kind();
            rep.queued_compared[kind_index(kind)] += 1;
            let o = observe(&after[j].0, after[j].0.pending.seat as usize, after[j].2, rep, at);
            if let Some(d) = diff_with_entries(&base, &o) {
                rep.mismatch("a choice still queued is seen", format!("{}: then {}: {}", at, kind_name(kind), d));
            }
        }
    }
    true
}

/// At a replace in the middle of a turn: each not-yet-played move of the other side, changed in a copy's
/// queue to another of its moves or another target, leaves the asked seat's observation as it was.
fn queue_edits(a: &DSlot, rec: [u8; 2], rep: &mut Report, at: &str) {
    let seat = a.pending.seat as usize;
    let other = 1 - seat;
    let before = observe(a, seat, rec, rep, at);
    let mut any = false;
    let n = a.state.queue.len as usize;
    for i in 0..n {
        let act = a.state.queue.list[i];
        if act.kind != ActionKind::Move || act.side as usize != other || act.move_index >= 4 {
            continue;
        }
        let m = &a.state.sides[other].mons[act.slot as usize];
        let new_move = (0..m.nmoves as usize).find(|&j| j != act.move_index as usize && m.moves[j].pp > 0 && !m.moves[j].id.is_none());
        let new_target = match act.tloc {
            1 | 2 => Some(3 - act.tloc),
            -1 | -2 => Some(-3 - act.tloc),
            _ => None,
        };
        for (k, edit) in [(0, new_move.map(|j| (Some(j), None))), (1, new_target.map(|t| (None, Some(t))))] {
            let Some((j, t)) = edit else { continue };
            any = true;
            let mut x = a.clone();
            let q = &mut x.state.queue.as_mut_slice()[i];
            if let Some(j) = j {
                q.move_index = j as u8;
                q.mv = m.moves[j].id;
            }
            if let Some(t) = t {
                q.tloc = t;
            }
            rep.queue_edits[k] += 1;
            let o = observe(&x, seat, rec, rep, at);
            if let Some(d) = diff_with_entries(&before, &o) {
                rep.mismatch("a queued move edit is seen", format!("{}: queue entry {}: {}", at, i, d));
            }
        }
    }
    if !any {
        rep.queue_nothing += 1;
    }
}

/// One twin: its variant, its picks, its game while it is compared and its record of members entered.
struct Twin {
    v: usize,
    picks: [[u8; 4]; 2],
    s: Option<DSlot>,
    rec: [u8; 2],
}

/// Plays game g with its twins.
fn one_game(cx: &Ctx, g: usize) -> Report {
    let mut rep = Report { games: 1, ..Report::default() };
    let seed = mix(mix(cx.cfg.seed, g as u64), 0);
    let (ids, teams) = cx.pool.draw(&mut Seeded::new(seed), TeamMode::AsGiven);
    let views = [DView::preview(0, &teams[0], &teams[1]), DView::preview(1, &teams[1], &teams[0])];
    let picks = match catch_unwind(AssertUnwindSafe(|| seat_picks(cx.pickers, &views, seed))) {
        Ok(p) => p,
        Err(_) => {
            Report::count(&mut rep.no_decision, "a picker panic");
            return rep;
        }
    };
    let (c, u) = (g % 2, 1 - g % 2);
    let mut counters = DCounters::default();
    let made = {
        let mut cxx = DCtx { cfg: &cx.cfg, pool: cx.pool, c: &mut counters };
        DSlot::seat_with(&mut cxx, g, teams, ids, picks, seed, cx.pickers)
    };
    let mut a = match made {
        Ok(s) => s,
        Err(e) => {
            Report::count(&mut rep.no_decision, &no_game_reason(&e));
            return rep;
        }
    };
    a.keep_end = true;
    // the members the other side left out, in roster order; each variant's exchanged back slots
    let out: Vec<u8> = (0..6u8).filter(|r| !picks[u].contains(r)).collect();
    let exchanges: [&[(usize, u8)]; 3] = [&[(2, out[0]), (3, out[1])], &[(2, out[1])], &[(3, out[0])]];
    let sa = start_speeds(cx, &teams, picks, seed);
    let mut twins: Vec<Twin> = Vec::new();
    for (v, ex) in exchanges.iter().enumerate() {
        let mut tp = picks;
        for &(slot, r) in ex.iter() {
            tp[u][slot] = r;
        }
        let made: Result<DSlot, String> = (|| {
            for &(_, r) in ex.iter() {
                let m = &teams[u][r as usize];
                if !ability_implemented(m.ability) || (!m.item.is_none() && !item_implemented(m.item.data())) {
                    return Err("an exchanged member's ability or item is not implemented".into());
                }
            }
            let sa = sa.clone()?;
            let sb = start_speeds(cx, &teams, tp, seed)?;
            for &(slot, _) in ex.iter() {
                if (sa[u][slot] == sa[c][slot]) != (sb[u][slot] == sb[c][slot]) {
                    return Err("a speed tie at the start differs".into());
                }
            }
            let mut cxx = DCtx { cfg: &cx.cfg, pool: cx.pool, c: &mut counters };
            DSlot::seat_with(&mut cxx, g, teams, ids, tp, seed, cx.pickers).map_err(|e| format!("the twin: {}", no_game_reason(&e)))
        })();
        match made {
            Ok(mut s) => {
                s.keep_end = true;
                rep.accepted[v] += 1;
                let mut rec = [0u8; 2];
                entered(&mut rec, &s.act_rows, &tp);
                twins.push(Twin { v, picks: tp, s: Some(s), rec });
            }
            Err(why) => {
                let why = if why.starts_with("start") { "the twin cannot start".to_string() } else { why };
                Report::count(&mut rep.rejected, &format!("{}: {}", VARIANTS[v], why));
            }
        }
    }
    let stop = |rep: &mut Report, t: &mut Twin, why: &str| {
        Report::count(&mut rep.stopped, &format!("{}: {}", VARIANTS[t.v], why));
        t.s = None;
    };
    // the start and any steps played before the first decision count as the first step
    let mut rec_a = [0u8; 2];
    entered(&mut rec_a, &a.act_rows, &picks);
    for t in twins.iter_mut() {
        let y = t.s.as_ref().unwrap();
        let cause = if rec_a[u] != t.rec[u] {
            Some(seen_cause([(&a.act_rows, &picks[u]), (&y.act_rows, &t.picks[u])], u, None, rec_a[u] ^ t.rec[u]))
        } else if a.act_rows != y.act_rows {
            Some(rows_cause(&a.act_rows, &y.act_rows))
        } else {
            None
        };
        if let Some(k) = cause {
            stop(&mut rep, t, &k);
        }
    }
    let mut rng = Rng::new(mix(mix(cx.seed, 0x7717), g as u64));
    let mut rng_other = Rng::new(mix(mix(cx.seed, 0x7718), g as u64));
    loop {
        let kind = a.open_kind();
        let at = format!("seed {} game {} decision {} turn {} ({}, seat {} pending, seat {} checked)", cx.cfg.seed, g, a.decision, a.state.turn, kind_name(kind), a.pending.seat, c);
        rep.decisions += 1;
        // (c) the checked seat in the game and in each twin, and the other seat of the game
        let oa = observe(&a, c, rec_a, &mut rep, &at);
        observe(&a, u, rec_a, &mut rep, &at);
        for t in twins.iter_mut() {
            let Some(y) = t.s.as_ref() else { continue };
            let at_t = format!("{} ({})", at, VARIANTS[t.v]);
            let ob = observe(y, c, t.rec, &mut rep, &at_t);
            seen_view(y, u, t.rec, &mut rep, &at_t);
            rep.compared[t.v][kind_index(kind)] += 1;
            if oa.1.pending == 0 {
                rep.compared_not_pending[t.v] += 1;
            }
            if let Some(d) = diff_with_entries(&oa, &ob) {
                rep.mismatch(&format!("observation at {} ({})", kind_name(kind), VARIANTS[t.v]), format!("{}: {}", at, d));
                stop(&mut rep, t, "a mismatch");
            }
        }
        if other_seat(cx, &a, &picks, rec_a, &mut rep, &at, &mut rng_other) {
            rep.other_seat[kind_index(kind)] += 1;
        }
        if kind == OpenKind::ReplaceMid {
            queue_edits(&a, rec_a, &mut rep, &at);
        }
        // the pair every game plays
        let seat = a.pending.seat as usize;
        let pm = layout::pair_mask(&a.truth[seat]);
        let legal: Vec<u16> = (0..N_PAIRS as u16).filter(|&p| pm[p as usize]).collect();
        let p = legal[rng.below(legal.len())];
        for t in twins.iter_mut() {
            let Some(y) = t.s.as_ref() else { continue };
            if y.pending.seat as usize != seat || !layout::pair_legal(&y.truth[seat], p) {
                rep.mismatch(&format!("the pair is not legal in the twin ({})", VARIANTS[t.v]), format!("{}: pair {}", at, p));
                stop(&mut rep, t, "a mismatch");
            }
        }
        let ra: Option<DResult> = {
            let mut cxx = DCtx { cfg: &cx.cfg, pool: cx.pool, c: &mut counters };
            a.act_pair(&mut cxx, p)
        };
        entered(&mut rec_a, &a.act_rows, &picks);
        for t in twins.iter_mut() {
            let Some(y) = t.s.as_mut() else { continue };
            let rb = {
                let mut cxx = DCtx { cfg: &cx.cfg, pool: cx.pool, c: &mut counters };
                y.act_pair(&mut cxx, p)
            };
            entered(&mut t.rec, &y.act_rows, &t.picks);
            let cause = if rec_a[u] != t.rec[u] {
                Some(seen_cause([(&a.act_rows, &picks[u]), (&y.act_rows, &t.picks[u])], u, Some(kind), rec_a[u] ^ t.rec[u]))
            } else if a.act_rows != y.act_rows {
                Some(rows_cause(&a.act_rows, &y.act_rows))
            } else {
                match (ra, rb) {
                    (None, None) => None,
                    (Some(x), Some(z)) if x == z => Some(if x.truncated { "played to a truncated end together".to_string() } else { "played to the end together".to_string() }),
                    (x, z) => {
                        rep.mismatch(&format!("the games ended differently ({})", VARIANTS[t.v]), format!("{}: {:?} / {:?}", at, x, z));
                        Some("a mismatch".into())
                    }
                }
            };
            if let Some(k) = cause {
                stop(&mut rep, t, &k);
            }
        }
        if ra.is_some() {
            break;
        }
    }
    rep
}

/// Runs the check on `threads` threads; the report is the same for any thread count.
pub fn run(pool: &TeamPool, o: &Opts) -> Report {
    let cx = Ctx { pool, cfg: DConfig { games: 1, seed: o.seed, max_steps: o.max_steps, stop_on_unimplemented: true }, pickers: o.pickers, seed: o.seed };
    let n = o.games;
    let next = AtomicUsize::new(0);
    let out: Vec<Mutex<Option<Report>>> = (0..n).map(|_| Mutex::new(None)).collect();
    std::thread::scope(|sc| {
        for _ in 0..o.threads.max(1).min(n.max(1)) {
            sc.spawn(|| loop {
                let g = next.fetch_add(1, Ordering::Relaxed);
                if g >= n {
                    break;
                }
                let r = one_game(&cx, g);
                *out[g].lock().unwrap() = Some(r);
            });
        }
    });
    let mut rep = Report::default();
    for m in out {
        rep.merge(m.into_inner().unwrap().expect("a game's report"));
    }
    rep
}

/// The report as printed (the same for any thread count).
pub fn text(r: &Report, title: &str) -> String {
    let mut s = String::new();
    let map = |m: &BTreeMap<String, u64>| if m.is_empty() { "none".to_string() } else { m.iter().map(|(k, v)| format!("{} {}", k, v)).collect::<Vec<_>>().join(", ") };
    let no_decision: u64 = r.no_decision.values().sum();
    s.push_str(&format!("{}\n", title));
    s.push_str(&format!("games {} (no decision {}: {})\n", r.games, no_decision, map(&r.no_decision)));
    for (v, name) in VARIANTS.iter().enumerate() {
        let rejected: u64 = r.rejected.iter().filter(|(k, _)| k.starts_with(&format!("{}: ", name))).map(|(_, n)| *n).sum();
        s.push_str(&format!("twins, {}: accepted {}, rejected {}\n", name, r.accepted[v], rejected));
        s.push_str(&format!(
            "  decisions compared: turn {}, replace at the end of a turn {}, replace in the middle of a turn {} (checked seat not pending {})\n",
            r.compared[v][0], r.compared[v][1], r.compared[v][2], r.compared_not_pending[v]
        ));
    }
    s.push_str(&format!("twins rejected: {}\n", map(&r.rejected)));
    s.push_str("pairs stopped ((a) the other side's seen members differ; (b) the step's rows differ, as when Beat Up reads the bench; neither is a mismatch):\n");
    for (k, v) in &r.stopped {
        s.push_str(&format!("  {:7} {}\n", v, k));
    }
    s.push_str(&format!(
        "other seat's choice: decisions compared at a turn {}, a replace at the end of a turn {}, a replace in the middle of a turn {}; answers {}; with a Mega pair {}, with a switch pair {}, with two pairs that differ only in a target {}\n",
        r.other_seat[0], r.other_seat[1], r.other_seat[2], r.other_seat_answers, r.other_seat_with[0], r.other_seat_with[1], r.other_seat_with[2]
    ));
    s.push_str(&format!(
        "choices still queued: copies compared after the same rows, then a turn {}, a replace at the end of a turn {}, a replace in the middle of a turn {} (not compared, the State differs apart from the queue: {})\n",
        r.queued_compared[0], r.queued_compared[1], r.queued_compared[2], r.queued_state_differs
    ));
    s.push_str(&format!(
        "queued moves edited at a replace in the middle of a turn: another move {}, another target {} (no move of the other side queued: {})\n",
        r.queue_edits[0], r.queue_edits[1], r.queue_nothing
    ));
    s.push_str(&format!("decisions played {}, observations checked {}\n", r.decisions, r.checked));
    s.push_str(&format!(
        "the other side's seen members checked against the members that entered (own record from the rows played): open views {}, observations {}\n",
        r.seen_views, r.seen_observations
    ));
    s.push_str(&format!("mismatches {} (must be 0): {}\n", r.mismatches, map(&r.mismatch_kinds)));
    s.push_str(&format!("check failures {} (must be 0)\n", r.check_failures));
    for f in &r.first {
        s.push_str(&format!("  first: {}\n", f));
    }
    s
}
