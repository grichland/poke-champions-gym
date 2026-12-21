//! The per-seat check behind `doubles_seat_check` (and `env/tests/doubles_seat.rs`, which includes this
//! file): random legal pairs in a per-seat `DoublesEnv`, checked game by game against
//!
//! - a replay of each game on the bare engine (`State::start_doubles_under` / `step_doubles`, the same
//!   draws as the environment's slot): at every seat decision of every step, asked or filled, all 2,025
//!   pairs go through `State::accepts_doubles` against the pair mask;
//! - a per-position `DoublesEnv` with the same seed, fed the same preview picks (`seat_picks`) and the same
//!   single actions (a position it asks that the per-seat env filled gets the filled action).
//!
//! The replay is the reference for both: states at every asked decision, the rows of every call, and the
//! results must be identical, so the two environments are identical to each other. An episode the per-seat
//! env counts as unasked is played through by the per-position env and not compared. Counts are over the
//! episodes the per-seat env finished (asked or unasked) until it finished `games` asked games; they are the
//! same for any thread count.

#![allow(dead_code)]

use cg_engine::sim::data::conds;
use cg_engine::sim::doubles::{DSideOptions, PosChoice, PosKind};
use cg_engine::sim::outcome::Seeded;
use cg_engine::sim::state::{State, Winner, SIDES};
use cg_engine::sim::{Kind, Row};
use env::doubles::{layout, pair, preview_action, seat_picks, unpair, DConfig, DKind, DResult, DSlot, DoublesEnv, Stop, MAX_UNASKED_RUN, N_ACTIONS, N_PAIRS, N_TURN};
use env::teams::{mix, TeamMode, TeamPool};
use players::doubles::view::DView;
use players::Rng;
use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// What to run.
#[derive(Clone, Copy, Debug)]
pub struct Opts {
    /// asked games the per-seat env must finish
    pub games: usize,
    pub seed: u64,
    pub threads: usize,
    /// games held at once by each environment
    pub slots: usize,
    pub max_steps: u32,
    pub stop_on_unimplemented: bool,
    pub pickers: [&'static str; 2],
}

/// The seat decisions seen, by kind (each deciding seat at each step, asked or filled).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Kinds {
    pub turn: u64,
    pub replace_end: u64,
    pub replace_mid: u64,
    /// steps in the middle of a turn where both seats replace and both are asked
    pub mid_both: u64,
    pub revival: u64,
    pub locked: u64,
    /// recharging, or a forced move outside the slots
    pub recharge: u64,
    pub struggle: u64,
    pub mega: u64,
    pub commander: u64,
    pub hidden_trap: u64,
    pub hidden_imprison: u64,
    pub asked: u64,
    pub filled: u64,
    /// steps played, and those played without asking either seat
    pub steps: u64,
    pub steps_unasked: u64,
    pub pairs_checked: u64,
    pub aliases: u64,
    /// pair mask against `accepts_doubles`
    pub mismatches: u64,
}

impl Kinds {
    fn merge(&mut self, b: &Kinds) {
        let pairs = [
            (&mut self.turn, b.turn),
            (&mut self.replace_end, b.replace_end),
            (&mut self.replace_mid, b.replace_mid),
            (&mut self.mid_both, b.mid_both),
            (&mut self.revival, b.revival),
            (&mut self.locked, b.locked),
            (&mut self.recharge, b.recharge),
            (&mut self.struggle, b.struggle),
            (&mut self.mega, b.mega),
            (&mut self.commander, b.commander),
            (&mut self.hidden_trap, b.hidden_trap),
            (&mut self.hidden_imprison, b.hidden_imprison),
            (&mut self.asked, b.asked),
            (&mut self.filled, b.filled),
            (&mut self.steps, b.steps),
            (&mut self.steps_unasked, b.steps_unasked),
            (&mut self.pairs_checked, b.pairs_checked),
            (&mut self.aliases, b.aliases),
            (&mut self.mismatches, b.mismatches),
        ];
        for (a, x) in pairs {
            *a += x;
        }
    }
}

/// Everything counted. Every field but `first` is the same for any thread count.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// episodes the per-seat env finished (asked and unasked)
    pub games: u64,
    pub asked_games: u64,
    pub unasked: u64,
    pub kinds: Kinds,
    /// asked games whose end was compared on both environments
    pub compared: u64,
    pub state_mm: u64,
    pub rows_mm: u64,
    pub result_mm: u64,
    /// refusals of either environment (the per-seat env must never refuse; the per-position one is fed
    /// only accepted choices)
    pub refusals: u64,
    /// of which the per-position env's
    pub refusals_per_position: u64,
    pub preview_seen: u64,
    /// pairs given to the per-seat env outside its own pair mask (the replay's pair not in the env's mask)
    pub outside: u64,
    /// engine problems of the finished episodes by kind (panic, unimplemented, engine error), from the
    /// per-seat env's counters, and the problem messages with their counts
    pub problems: [u64; 3],
    pub problem_msgs: Vec<(String, u64)>,
    /// the same kinds from the replays of the finished episodes
    pub replay_problems: [u64; 3],
    /// the per-seat env's own counters
    pub env_asked: u64,
    pub env_auto: u64,
    pub env_steps: u64,
    /// the first few mismatches, as text
    pub first: Vec<String>,
}

impl Report {
    /// Every count that must be 0.
    pub fn must_be_zero(&self) -> Vec<(&'static str, u64)> {
        vec![
            ("mask mismatches", self.kinds.mismatches),
            ("state mismatches", self.state_mm),
            ("rows mismatches", self.rows_mm),
            ("result mismatches", self.result_mm),
            ("refusals", self.refusals),
            ("preview decisions seen", self.preview_seen),
            ("actions outside the mask", self.outside),
            ("asked games not compared", self.asked_games.abs_diff(self.compared)),
        ]
    }

    pub fn clean(&self) -> bool {
        self.must_be_zero().iter().all(|x| x.1 == 0)
    }

    fn note(&mut self, what: String) {
        if self.first.len() < 12 {
            self.first.push(what);
        }
    }

    /// The report without the texts (for comparing runs).
    pub fn counts(&self) -> Report {
        Report { first: Vec::new(), ..self.clone() }
    }
}

/// One decision point of a replayed game: the state before step k and what each seat plays from it.
struct Point {
    state: State,
    asked: [bool; SIDES],
    /// the pair of each deciding seat (None: no decision)
    pairs: [Option<u16>; SIDES],
    /// the rows of the step played from here (None: no step was played)
    rows: Option<Vec<Row>>,
}

/// One game (slot, episode) replayed on the engine.
struct Script {
    picks: Option<[[u8; 4]; SIDES]>,
    start_rows: Vec<Row>,
    points: Vec<Point>,
    end: DResult,
    asked: u64,
    kinds: Kinds,
    first: Vec<String>,
    /// the per-seat and the per-position env compared this game's end with it
    s_done: bool,
    p_done: bool,
}

impl Script {
    /// The asked decisions in order: (point, seat).
    fn asks(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.points.iter().enumerate().flat_map(|(k, p)| (0..SIDES).filter(move |&s| p.asked[s]).map(move |s| (k, s)))
    }

    /// The ask after (k, seat), if any.
    fn next_ask(&self, k: usize, seat: usize) -> Option<(usize, usize)> {
        self.asks().find(|&(k2, s2)| (k2, s2) > (k, seat))
    }

    /// The rows of the steps played from points a..b.
    fn rows(&self, a: usize, b: usize) -> Vec<Row> {
        let mut v = Vec::new();
        for p in self.points.iter().take(b).skip(a) {
            if let Some(r) = &p.rows {
                v.extend_from_slice(r);
            }
        }
        v
    }

    /// Steps played (points with a step).
    fn steps(&self) -> usize {
        self.points.iter().filter(|p| p.rows.is_some()).count()
    }
}

struct Ctx<'a> {
    pool: &'a TeamPool,
    cfg: DConfig,
    pickers: [&'static str; 2],
    seed: u64,
}

fn deciding(k: Kind) -> bool {
    matches!(k, Kind::Turn | Kind::Replace)
}

fn decode(t: &DSideOptions, p: u16) -> Option<[PosChoice; 2]> {
    let (l, r) = unpair(p);
    Some([layout::pos_choice(&t.pos[0], l)?, layout::pos_choice(&t.pos[1], r)?])
}

/// Every pair of one deciding seat against the engine; counts into `k`, texts into `first`.
fn check_seat(state: &State, seat: usize, t: &DSideOptions, pm: &[bool; N_PAIRS], k: &mut Kinds, first: &mut Vec<String>, at: &str) {
    let mut bad = |k: &mut Kinds, what: String| {
        k.mismatches += 1;
        if first.len() < 4 {
            first.push(format!("{} p{}: {}", at, seat + 1, what));
        }
    };
    let inside: Vec<(u16, [PosChoice; 2])> = (0..N_PAIRS as u16).filter(|&p| pm[p as usize]).filter_map(|p| decode(t, p).map(|c| (p, c))).collect();
    for p in 0..N_PAIRS as u16 {
        let Some(cs) = decode(t, p) else {
            if pm[p as usize] {
                bad(k, format!("pair {:?} in the mask cannot be decoded", unpair(p)));
            }
            continue;
        };
        k.pairs_checked += 1;
        let ok = state.accepts_doubles(seat, Some(&cs));
        if pm[p as usize] {
            if let Err(e) = ok {
                bad(k, format!("pair {:?} in the mask refused: {}", unpair(p), e));
            }
        } else if ok.is_ok() {
            // the same engine choices as a pair inside, differing only where the position is forced
            let (l, r) = unpair(p);
            let forced = |i: usize| t.pos[i].struggle || t.pos[i].forced.is_some();
            let twin = inside.iter().find(|(q, c)| {
                let (tl, tr) = unpair(*q);
                *c == cs && (tl == l || forced(0)) && (tr == r || forced(1))
            });
            if twin.is_some() {
                k.aliases += 1;
            } else {
                bad(k, format!("pair {:?} outside the mask accepted", (l, r)));
            }
        }
    }
    if state.accepts_doubles(seat, None).is_ok() {
        bad(k, "a deciding seat accepted no choice".into());
    }
}

/// The kinds of one deciding seat's decision.
fn count_kinds(state: &State, seat: usize, t: &DSideOptions, k: &mut Kinds) {
    match t.kind {
        Kind::Turn => k.turn += 1,
        _ if mid_turn(state) => k.replace_mid += 1,
        _ => k.replace_end += 1,
    }
    let sd = &state.sides[seat];
    let mut seen = [false; 8];
    for pos in 0..2 {
        let po = &t.pos[pos];
        let slot = sd.slot_at(pos);
        if po.kind == PosKind::Switch && sd.pos[pos].slot_cond(conds::REVIVALBLESSING).is_some() {
            seen[0] = true;
        }
        if po.kind == PosKind::Move {
            if po.forced.is_some() {
                seen[2] = true;
            } else if po.struggle {
                seen[3] = true;
            } else if slot.is_some_and(|s| state.locked_move((seat, s)).is_some()) {
                seen[1] = true;
            }
            if po.mega {
                seen[4] = true;
            }
            if po.hidden_switches.iter().any(|x| *x) {
                seen[6] = true;
            }
            if po.hidden_moves.iter().any(|x| *x) {
                seen[7] = true;
            }
        }
        if sd.pos[pos].has_vol(conds::COMMANDING) {
            seen[5] = true;
        }
    }
    let fields = [&mut k.revival, &mut k.locked, &mut k.recharge, &mut k.struggle, &mut k.mega, &mut k.commander, &mut k.hidden_trap, &mut k.hidden_imprison];
    for (f, s) in fields.into_iter().zip(seen) {
        *f += s as u64;
    }
}

/// A replace in the middle of a turn: the turn's end is still queued (the open observation's rule).
fn mid_turn(state: &State) -> bool {
    state.turn_unfinished()
}

fn end_of(state: &State, stop: Stop, episode: u64) -> DResult {
    let ended = stop == Stop::None && state.ended;
    let winner = match state.winner {
        Winner::Side(x) if ended => Some(x),
        _ => None,
    };
    DResult { done: true, winner, turns: state.turn, truncated: !ended, episode, stop }
}

/// Replays game (g, e) on the engine as the per-seat env plays it, the asked seats answered with seeded
/// random legal pairs; `check` enumerates every pair of every seat decision.
fn script(cx: &Ctx, g: usize, e: u64, check: bool) -> Script {
    let seed = mix(mix(cx.cfg.seed, g as u64), e);
    let (_, teams) = cx.pool.draw(&mut Seeded::new(seed), TeamMode::AsGiven);
    let views = [DView::preview(0, &teams[0], &teams[1]), DView::preview(1, &teams[1], &teams[0])];
    let mut sc = Script { picks: None, start_rows: Vec::new(), points: Vec::new(), end: DResult::default(), asked: 0, kinds: Kinds::default(), first: Vec::new(), s_done: false, p_done: false };
    let blank = State::default();
    let picks = match catch_unwind(AssertUnwindSafe(|| seat_picks(cx.pickers, &views, seed))) {
        Ok(p) => p,
        Err(_) => {
            sc.end = end_of(&blank, Stop::Panic, e);
            return sc;
        }
    };
    sc.picks = Some(picks);
    let mut rng = Seeded::new(mix(seed, 1));
    let mut rows = Vec::new();
    let started = catch_unwind(AssertUnwindSafe(|| State::start_doubles_under([&teams[0][..], &teams[1][..]], picks, &mut rng, Some(&mut rows), cx.pool.overrides())));
    let mut state = match started {
        Ok(Ok(s)) => s,
        Ok(Err(_)) => {
            sc.end = end_of(&blank, Stop::EngineError, e);
            return sc;
        }
        Err(_) => {
            sc.end = end_of(&blank, Stop::Panic, e);
            return sc;
        }
    };
    sc.start_rows = rows;
    let (mut seen, mut steps) = (0u32, 0u32);
    loop {
        let u = state.unimpl;
        if u.count > seen {
            seen = u.count;
            if cx.cfg.stop_on_unimplemented {
                sc.end = end_of(&state, Stop::Unimplemented, e);
                break;
            }
        }
        if state.ended {
            sc.end = end_of(&state, Stop::None, e);
            break;
        }
        if steps >= cx.cfg.max_steps {
            sc.end = end_of(&state, Stop::Cap, e);
            break;
        }
        let truth = state.doubles_options();
        if !deciding(truth[0].kind) && !deciding(truth[1].kind) {
            sc.end = end_of(&state, Stop::EngineError, e);
            break;
        }
        let at = format!("seed {} game {} ep {} step {} turn {}", cx.cfg.seed, g, e, steps, state.turn);
        let mut pt = Point { state, asked: [false; SIDES], pairs: [None; SIDES], rows: None };
        let mut failed = false;
        for seat in 0..SIDES {
            let t = &truth[seat];
            if !deciding(t.kind) {
                let pm = layout::pair_mask(t);
                let only = pm.iter().filter(|x| **x).count() == 1 && pm[layout::pair(layout::PASS, layout::PASS) as usize];
                if check && (state.accepts_doubles(seat, None).is_err() || !only) {
                    sc.kinds.mismatches += 1;
                    sc.first.push(format!("{} p{}: a seat with no decision is not (pass, pass) with no choice accepted", at, seat + 1));
                }
                continue;
            }
            let pm = layout::pair_mask(t);
            count_kinds(&state, seat, t, &mut sc.kinds);
            if check {
                check_seat(&state, seat, t, &pm, &mut sc.kinds, &mut sc.first, &at);
            }
            let legal: Vec<u16> = (0..N_PAIRS as u16).filter(|&p| pm[p as usize]).collect();
            if legal.is_empty() {
                failed = true;
                break;
            }
            if legal.len() >= 2 {
                let mut r = Rng::new(mix(mix(mix(cx.seed, g as u64), e), sc.asked));
                pt.pairs[seat] = Some(legal[r.below(legal.len())]);
                pt.asked[seat] = true;
                sc.asked += 1;
                sc.kinds.asked += 1;
            } else {
                pt.pairs[seat] = Some(legal[0]);
                sc.kinds.filled += 1;
            }
        }
        if failed {
            sc.points.push(pt);
            sc.end = end_of(&state, Stop::EngineError, e);
            break;
        }
        if truth[0].kind == Kind::Replace && truth[1].kind == Kind::Replace && mid_turn(&state) && pt.asked == [true, true] {
            sc.kinds.mid_both += 1;
        }
        let mut ch: [Option<[PosChoice; 2]>; SIDES] = [None; SIDES];
        for seat in 0..SIDES {
            ch[seat] = pt.pairs[seat].map(|p| decode(&truth[seat], p).expect("a legal pair decodes"));
        }
        let before = state;
        let mut step_rows = Vec::new();
        let r = catch_unwind(AssertUnwindSafe(|| state.step_doubles(ch, &mut rng, Some(&mut step_rows))));
        match r {
            Ok(Ok(())) => {}
            Ok(Err(_)) => {
                sc.points.push(pt);
                sc.end = end_of(&state, Stop::EngineError, e);
                break;
            }
            Err(_) => {
                state = before;
                sc.points.push(pt);
                sc.end = end_of(&state, Stop::Panic, e);
                break;
            }
        }
        steps += 1;
        sc.kinds.steps += 1;
        if pt.asked == [false, false] {
            sc.kinds.steps_unasked += 1;
        }
        pt.rows = Some(step_rows);
        sc.points.push(pt);
    }
    sc
}

/// Replays several games on `threads` threads; the same for any thread count.
fn scripts(cx: &Ctx, jobs: &[(usize, u64)], threads: usize) -> Vec<Script> {
    if threads <= 1 || jobs.len() < 2 {
        return jobs.iter().map(|&(g, e)| script(cx, g, e, true)).collect();
    }
    let next = AtomicUsize::new(0);
    let out: Vec<Mutex<Option<Script>>> = jobs.iter().map(|_| Mutex::new(None)).collect();
    std::thread::scope(|sc| {
        for _ in 0..threads.min(jobs.len()) {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= jobs.len() {
                    break;
                }
                let s = script(cx, jobs[i].0, jobs[i].1, true);
                *out[i].lock().unwrap() = Some(s);
            });
        }
    });
    out.into_iter().map(|m| m.into_inner().unwrap().expect("a script")).collect()
}

/// The lowest action of a per-position game's pending position that its seat's true pair mask allows
/// (given the left choice already made), for play outside the replay: never refused.
fn true_lowest(s: &DSlot, mask: &[bool; N_ACTIONS]) -> u16 {
    let p = s.pending;
    let lowest = (0..N_ACTIONS as u16).find(|&a| mask[a as usize]).unwrap_or(0);
    if p.kind == DKind::Preview {
        return lowest;
    }
    let seat = p.seat as usize;
    let t = &s.truth[seat];
    let pm = layout::pair_mask(t);
    let ok = |a: u16| -> bool {
        match (p.pos, s.chosen[seat][0]) {
            (0, _) => (0..N_TURN as u16).any(|r| pm[pair(a, r) as usize]),
            (_, Some(c)) => pm[pair(layout::choice_action(&t.pos[0], c), a) as usize],
            (_, None) => (0..N_TURN as u16).any(|l| pm[pair(l, a) as usize]),
        }
    };
    (0..N_TURN as u16).find(|&a| mask[a as usize] && ok(a)).unwrap_or(lowest)
}

/// The per-seat env's position in a game's replay: its pending ask.
#[derive(Clone, Copy, Debug)]
struct Cur {
    e: u64,
    k: usize,
    seat: usize,
    /// the ask's index in the game (its decision id)
    ask: u64,
    /// the env left the replay: compare nothing more of this game
    off: bool,
}

struct Run<'a> {
    cx: Ctx<'a>,
    threads: usize,
    games: Vec<BTreeMap<u64, Script>>,
    rep: Report,
}

impl Run<'_> {
    fn ensure(&mut self, g: usize, e: u64) {
        if !self.games[g].contains_key(&e) {
            let s = script(&self.cx, g, e, true);
            self.games[g].insert(e, s);
        }
    }

    fn prefetch(&mut self, jobs: Vec<(usize, u64)>) {
        let jobs: Vec<(usize, u64)> = jobs.into_iter().filter(|&(g, e)| !self.games[g].contains_key(&e)).collect();
        let made = scripts(&self.cx, &jobs, self.threads);
        for (&(g, e), s) in jobs.iter().zip(made) {
            self.games[g].insert(e, s);
        }
    }

    fn sc(&self, g: usize, e: u64) -> &Script {
        &self.games[g][&e]
    }

    fn bad(&mut self, what: String) {
        self.rep.note(what);
    }

    /// The per-seat env's game g at its first ask of a game started at episode `from` or later (unasked
    /// episodes skipped): its cursor, the slot compared with the replay.
    fn sync_start(&mut self, env: &DoublesEnv, g: usize, from: u64) -> Cur {
        let mut e = from;
        let mut run = 0u32;
        loop {
            self.ensure(g, e);
            if self.sc(g, e).asked > 0 {
                break;
            }
            run += 1;
            e += 1;
            if run >= MAX_UNASKED_RUN {
                break;
            }
        }
        let s = env.slot(g);
        if s.episode != e || self.sc(g, e).asked == 0 {
            self.rep.result_mm += 1;
            self.bad(format!("game {}: the per-seat env is at episode {}, the replay at {} (unasked games skipped differently)", g, s.episode, e));
            return Cur { e: s.episode, k: 0, seat: 0, ask: 0, off: true };
        }
        let (k, seat) = self.sc(g, e).asks().next().expect("an asked game");
        let cur = Cur { e, k, seat, ask: 0, off: false };
        if s.picks != self.sc(g, e).picks.map(|p| [Some(p[0]), Some(p[1])]).unwrap_or([None, None]) {
            self.rep.state_mm += 1;
            self.bad(format!("game {} ep {}: picks {:?}", g, e, s.picks));
        }
        if !s.fresh || s.draw_episode != e {
            self.rep.state_mm += 1;
            self.bad(format!("game {} ep {}: a restarted game not fresh or drawn as episode {}", g, e, s.draw_episode));
        }
        self.compare_ask(env, g, cur)
    }

    /// The per-seat env's pending decision against the replay's ask `cur`.
    fn compare_ask(&mut self, env: &DoublesEnv, g: usize, mut cur: Cur) -> Cur {
        let s = env.slot(g);
        let sc = &self.games[g][&cur.e];
        let pt = &sc.points[cur.k];
        let mut what = Vec::new();
        // a pending preview is counted once per call in `run`
        if s.pending.kind == DKind::Preview {
            self.rep.state_mm += 1;
            what.push("a preview pending".to_string());
        }
        if s.state != pt.state {
            self.rep.state_mm += 1;
            what.push("state".into());
        }
        let truth = pt.state.doubles_options();
        let kind = if truth[cur.seat].kind == Kind::Replace { DKind::Replace } else { DKind::Turn };
        if (s.pending.seat as usize, s.pending.kind, s.pending.pos) != (cur.seat, kind, 0) {
            self.rep.state_mm += 1;
            what.push(format!("pending {:?}", s.pending));
        }
        if s.decision != cur.ask {
            self.rep.state_mm += 1;
            what.push(format!("decision id {} (replay {})", s.decision, cur.ask));
        }
        let pm = env.pair_mask(g);
        if pm != layout::pair_mask(&truth[cur.seat]) || pm.iter().filter(|x| **x).count() < 2 {
            self.rep.state_mm += 1;
            what.push("pair mask".into());
        }
        if s.mask.iter().any(|x| *x) {
            self.rep.state_mm += 1;
            what.push("the per-position mask is set".into());
        }
        if !what.is_empty() {
            cur.off = true;
            let t = format!("game {} ep {} step {} p{}: per-seat env differs: {}", g, cur.e, cur.k, cur.seat + 1, what.join(", "));
            self.bad(t);
        }
        cur
    }

    /// The replay's pair for the per-seat env's pending ask.
    fn pair_for(&self, cur: &Cur, g: usize) -> Option<u16> {
        if cur.off {
            return None;
        }
        self.games[g][&cur.e].points[cur.k].pairs[cur.seat]
    }

    /// Drops replays both environments are past, counting those of finished episodes.
    fn drop_past(&mut self, g: usize, before: u64) {
        let keep = self.games[g].split_off(&before);
        let gone = std::mem::replace(&mut self.games[g], keep);
        for (_, sc) in gone {
            self.count(sc);
        }
    }

    fn count(&mut self, sc: Script) {
        self.rep.games += 1;
        if sc.asked == 0 {
            self.rep.unasked += 1;
        } else {
            self.rep.asked_games += 1;
            if sc.s_done && sc.p_done {
                self.rep.compared += 1;
            }
        }
        self.rep.kinds.merge(&sc.kinds);
        match sc.end.stop {
            Stop::Panic => self.rep.replay_problems[0] += 1,
            Stop::Unimplemented => self.rep.replay_problems[1] += 1,
            Stop::EngineError => self.rep.replay_problems[2] += 1,
            _ => {}
        }
        for f in sc.first {
            self.rep.note(f);
        }
    }
}

/// Runs the check; Err when an environment cannot be built or stops (a stuck slot).
pub fn run(pool: Arc<TeamPool>, o: &Opts) -> Result<Report, String> {
    let cfg = DConfig { games: o.slots, seed: o.seed, max_steps: o.max_steps, stop_on_unimplemented: o.stop_on_unimplemented };
    let mut se = DoublesEnv::new_per_seat(pool.clone(), cfg, o.pickers)?;
    se.set_threads(o.threads);
    let mut pe = DoublesEnv::new(pool.clone(), cfg);
    pe.set_threads(o.threads);
    let n = o.slots;
    let mut run = Run { cx: Ctx { pool: &pool, cfg, pickers: o.pickers, seed: mix(o.seed, 0x5ea7) }, threads: o.threads, games: (0..n).map(|_| BTreeMap::new()).collect(), rep: Report::default() };
    run.prefetch((0..n).map(|g| (g, 0)).collect());
    let mut cur: Vec<Cur> = (0..n).map(|g| run.sync_start(&se, g, 0)).collect();
    let mut s_acts = vec![0u16; n];
    let mut p_acts = vec![0u16; n];
    let mut finished = 0usize;
    // the per-seat env's episodes at its stop (None while it plays)
    let mut stop_at: Option<Vec<u64>> = None;
    // per-position game state: the episode it left the replay in (u64::MAX: none)
    let mut p_off = vec![u64::MAX; n];
    let mut masks = vec![0u8; n * N_PAIRS];
    loop {
        let s_playing = stop_at.is_none();
        let p_behind = match &stop_at {
            None => true,
            Some(stop) => (0..n).any(|g| pe.slot(g).episode < stop[g]),
        };
        if !s_playing && !p_behind {
            break;
        }
        // the replays the next calls may reach
        let mut jobs = Vec::new();
        for g in 0..n {
            if s_playing {
                let c = &cur[g];
                if !c.off && run.games[g][&c.e].next_ask(c.k, c.seat).is_none() {
                    jobs.push((g, c.e + 1));
                }
            }
            let pe_e = pe.slot(g).episode;
            if stop_at.as_ref().map_or(true, |s| pe_e < s[g]) {
                jobs.push((g, pe_e));
            }
        }
        run.prefetch(jobs);
        if s_playing {
            se.pair_masks_into(&mut masks).map_err(|e| e.to_string())?;
            for g in 0..n {
                if se.pending(g).kind == DKind::Preview {
                    run.rep.preview_seen += 1;
                    run.bad(format!("game {}: a preview is pending", g));
                }
                let pm = se.pair_mask(g);
                if masks[g * N_PAIRS..(g + 1) * N_PAIRS].iter().zip(pm.iter()).any(|(a, b)| (*a != 0) != *b) {
                    run.rep.state_mm += 1;
                    run.bad(format!("game {}: pair_masks_into differs from pair_mask", g));
                }
                let lowest = (0..N_PAIRS as u16).find(|&p| pm[p as usize]).unwrap_or(0);
                s_acts[g] = match run.pair_for(&cur[g], g) {
                    Some(p) if pm[p as usize] => p,
                    Some(p) => {
                        run.rep.outside += 1;
                        run.bad(format!("game {} ep {}: the replay's pair {:?} is outside the env's mask", g, cur[g].e, unpair(p)));
                        cur[g].off = true;
                        lowest
                    }
                    None => lowest,
                };
            }
            se.act(&s_acts)?;
            for g in 0..n {
                let r = se.results()[g];
                let c = cur[g];
                if r.done {
                    finished += 1;
                }
                if c.off {
                    if r.done {
                        cur[g] = run.sync_start(&se, g, r.episode + 1);
                    }
                    continue;
                }
                let next = run.sc(g, c.e).next_ask(c.k, c.seat);
                let s = se.slot(g);
                match next {
                    Some((k2, s2)) => {
                        let rows = run.sc(g, c.e).rows(c.k, k2);
                        if r.done {
                            run.rep.result_mm += 1;
                            run.bad(format!("game {} ep {}: the per-seat env ended a game the replay goes on with", g, c.e));
                            cur[g] = run.sync_start(&se, g, r.episode + 1);
                            continue;
                        }
                        if s.act_rows != rows || s.act_steps as usize != k2 - c.k || s.fresh {
                            run.rep.rows_mm += 1;
                            run.bad(format!("game {} ep {} steps {}..{}: rows or steps of the call differ", g, c.e, c.k, k2));
                        }
                        cur[g] = run.compare_ask(&se, g, Cur { e: c.e, k: k2, seat: s2, ask: c.ask + 1, off: false });
                    }
                    None => {
                        let sc = run.sc(g, c.e);
                        let rows = sc.rows(c.k, sc.points.len());
                        let end = sc.end;
                        if !r.done {
                            run.rep.result_mm += 1;
                            run.bad(format!("game {} ep {}: the replay ended, the per-seat env goes on", g, c.e));
                            cur[g].off = true;
                            continue;
                        }
                        let (res_ok, rows_ok) = (r == end, s.act_rows == rows);
                        if !res_ok {
                            run.rep.result_mm += 1;
                            run.bad(format!("game {} ep {}: result {:?}, replay {:?}", g, c.e, r, end));
                        }
                        if !rows_ok {
                            run.rep.rows_mm += 1;
                            run.bad(format!("game {} ep {}: rows of the last call differ", g, c.e));
                        }
                        run.games[g].get_mut(&c.e).unwrap().s_done = res_ok && rows_ok;
                        cur[g] = run.sync_start(&se, g, c.e + 1);
                    }
                }
            }
            if finished >= o.games {
                stop_at = Some((0..n).map(|g| se.slot(g).episode).collect());
            }
        }
        // the per-position env, one position per game
        let mut before = Vec::with_capacity(n);
        for g in 0..n {
            let s = pe.slot(g);
            let e = s.episode;
            let p = s.pending;
            before.push((e, s.in_preview, p, s.steps));
            let mask = pe.mask(g);
            let lowest = true_lowest(s, mask);
            let in_play = stop_at.as_ref().map_or(true, |st| e < st[g]);
            if !in_play || p_off[g] == e {
                p_acts[g] = lowest;
                continue;
            }
            run.ensure(g, e);
            let sc = run.sc(g, e);
            let k = s.steps as usize;
            // the action the replay plays here, or why there is none
            let want: Result<u16, String> = if p.kind == DKind::Preview {
                sc.picks.and_then(|pk| preview_action(pk[p.seat as usize])).ok_or_else(|| "no picks".to_string())
            } else {
                match sc.points.get(k) {
                    Some(pt) if pt.state != s.state => Err(format!("step {}: the per-position state differs", k)),
                    Some(pt) => pt.pairs[p.seat as usize]
                        .map(|pr| {
                            let (l, r) = unpair(pr);
                            if p.pos == 0 { l } else { r }
                        })
                        .ok_or_else(|| format!("step {}: the replay has no decision for p{}", k, p.seat + 1)),
                    None => Err(format!("step {}: the replay has ended", k)),
                }
            };
            let want = want.and_then(|a| if mask[a as usize] { Ok(a) } else { Err(format!("step {}: action {} outside the per-position mask at {:?}", k, a, p)) });
            p_acts[g] = match want {
                Ok(a) => a,
                Err(why) => {
                    // an episode the per-seat env did not ask is only played through
                    if run.sc(g, e).asked > 0 {
                        run.rep.state_mm += 1;
                        run.bad(format!("game {} ep {}: {}", g, e, why));
                    }
                    p_off[g] = e;
                    lowest
                }
            };
        }
        pe.act(&p_acts)?;
        for g in 0..n {
            let (e, was_preview, p, k0) = before[g];
            let r = pe.results()[g];
            let in_play = stop_at.as_ref().map_or(true, |st| e < st[g]);
            if !in_play || p_off[g] == e || !run.games[g].contains_key(&e) {
                continue;
            }
            let sc = run.sc(g, e);
            if sc.asked == 0 {
                continue;
            }
            let s = pe.slot(g);
            let started = was_preview && p.seat == 1;
            if was_preview && p.seat == 0 {
                continue;
            }
            let k1 = if r.done { sc.points.len() } else { s.steps as usize };
            let mut rows = if started { sc.start_rows.clone() } else { Vec::new() };
            rows.extend(sc.rows(k0 as usize, k1));
            let end = sc.end;
            let rows_ok = s.act_rows == rows;
            let res_ok = !r.done || r == end;
            if !rows_ok {
                run.rep.rows_mm += 1;
                run.bad(format!("game {} ep {} steps {}..{}: per-position rows differ", g, e, k0, k1));
            }
            if !res_ok {
                run.rep.result_mm += 1;
                run.bad(format!("game {} ep {}: per-position result {:?}, replay {:?}", g, e, r, end));
            }
            if r.done && rows_ok && res_ok {
                run.games[g].get_mut(&e).unwrap().p_done = true;
            }
        }
        for g in 0..n {
            let s_e = stop_at.as_ref().map_or(cur[g].e, |st| st[g]);
            let low = s_e.min(pe.slot(g).episode);
            run.drop_past(g, low);
        }
    }
    let stop = stop_at.expect("stopped");
    for g in 0..n {
        let rest = std::mem::take(&mut run.games[g]);
        for (e, sc) in rest {
            if e < stop[g] {
                run.count(sc);
            }
        }
    }
    let c = &se.counters;
    let mut rep = run.rep;
    if c.games != rep.games || c.unasked != rep.unasked {
        rep.result_mm += 1;
        rep.note(format!("the per-seat env counted {} games ({} unasked), the replay {} ({})", c.games, c.unasked, rep.games, rep.unasked));
    }
    rep.refusals = c.refusals + pe.counters.refusals;
    rep.refusals_per_position = pe.counters.refusals;
    rep.problems = [c.panics, c.unimplemented, c.engine_errors];
    if rep.problems != rep.replay_problems {
        rep.result_mm += 1;
        rep.note(format!("engine problems (panic, unimplemented, engine error): the per-seat env {:?}, the replay {:?}", rep.problems, rep.replay_problems));
    }
    rep.problem_msgs = c.problems.counts.iter().map(|(k, v)| (k.clone(), *v as u64)).collect();
    rep.env_asked = c.asked;
    rep.env_auto = c.auto;
    rep.env_steps = c.steps;
    Ok(rep)
}
