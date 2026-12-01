//! `DoublesEnv`: N doubles games with strict turn-taking (DD7), the sibling of `BatchEnv`. Each game waits on
//! exactly one decision (seat, kind, position). Team preview asks seat 0, then seat 1. In a game turn seat
//! 0's positions are asked first, then seat 1's, left position first; a position with nothing to decide
//! is not asked and the environment fills its choice: pass (fainted with no replacement, not flagged in a
//! replace, commanding), the locked move or recharge, and in a replace the one choice `need` leaves. The
//! second position's mask already excludes what the first choice rules out (the same switch target, a
//! second Mega Evolution, a count of switches other than `need`).
//!
//! Masks are the engine's options as Showdown's request gives them: a trap by an ability not yet shown and
//! moves disabled by Imprison not yet shown are offered to the side's last position in play (contract
//! 11.4). Once a side's choices are complete the engine refuses them as the game does (`refuse_doubles`,
//! 11.8): the side learns what was hidden and is asked again from its left position (`refusals`).
//!
//! Each seat's knowledge is a `DView` (players::doubles::view), updated from the State and every step's
//! rows. A finished game records its result and restarts from the team pool. A game the engine cannot
//! play on (a panic, an error, an effect it reports as not implemented) ends as truncated with its cause
//! counted (`DCounters::problems`); the environment carries on.
//!
//! Games are independent and step on a persistent worker pool (`set_threads`) with results identical to
//! one thread for the same seed. Action layout: `players::doubles::layout`.

pub mod observe;
pub mod snapshot;
pub mod twin;

use crate::pool::{Chunks, Pool, Shards};
use crate::teams::{mix, Team, TeamMode, TeamPool};
use cg_engine::sim::battle::STRUGGLE;
use cg_engine::sim::data::*;
use cg_engine::sim::doubles::{chooses_target, DSideOptions, PosChoice, PosKind, PosOptions, LOCS};
use cg_engine::sim::hooks::{effect_of, HOOK_NAMES};
use cg_engine::sim::outcome::{EffectRef, Seeded};
use cg_engine::sim::state::{State, Winner, MAX_ACTIVE, MAX_TEAM, SIDES};
use cg_engine::sim::{Kind, Row};
use emit::check::Tally;
use players::doubles::view::DView;
use players::doubles::{by_name, DoublesPlayer, NAMES};
use players::Rng;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex};

pub use players::doubles::layout::{self, describe, preview_action, preview_picks, DKind, N_ACTIONS, N_PREVIEW, N_TURN};

/// Why a game ended without a winner decided by the battle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stop {
    #[default]
    None,
    /// the step cap
    Cap,
    /// the engine panicked during a step
    Panic,
    /// the engine met an effect it does not implement
    Unimplemented,
    /// the engine refused the choices or had no decision for an unfinished battle
    EngineError,
}

impl Stop {
    pub fn code(self) -> u8 {
        self as u8
    }
}

/// A game that ended during the last `act`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DResult {
    pub done: bool,
    /// 0 or 1; None for a tie or a truncated game
    pub winner: Option<u8>,
    pub turns: u16,
    pub truncated: bool,
    /// the episode that ended (0 based, per game)
    pub episode: u64,
    pub stop: Stop,
}

#[derive(Clone, Copy, Debug)]
pub struct DConfig {
    pub games: usize,
    pub seed: u64,
    /// steps after which a game is stopped as truncated
    pub max_steps: u32,
    /// end a game as truncated once the engine reports an effect it does not implement
    pub stop_on_unimplemented: bool,
}

impl Default for DConfig {
    fn default() -> Self {
        DConfig { games: 1, seed: 0, max_steps: 1000, stop_on_unimplemented: true }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DPending {
    pub seat: u8,
    pub kind: DKind,
    /// 0 left, 1 right (0 at preview)
    pub pos: u8,
}

/// What the environment counted since creation.
#[derive(Clone, Debug, Default)]
pub struct DCounters {
    /// turn and replace decisions asked (refused ones included)
    pub asked: u64,
    /// positions filled by the environment (locked, recharging, the one replace choice left); passes not counted
    pub auto: u64,
    /// choices the game offered and refused (hidden trap, hidden Imprison)
    pub refusals: u64,
    pub steps: u64,
    pub rows: u64,
    pub games: u64,
    pub truncated: u64,
    /// truncated games by cause
    pub capped: u64,
    pub panics: u64,
    pub unimplemented: u64,
    pub engine_errors: u64,
    /// the engine's problems: panics, errors and effects not implemented, by message, with examples
    pub problems: Tally,
}

impl DCounters {
    pub fn merge(&mut self, b: &DCounters) {
        self.asked += b.asked;
        self.auto += b.auto;
        self.refusals += b.refusals;
        self.steps += b.steps;
        self.rows += b.rows;
        self.games += b.games;
        self.truncated += b.truncated;
        self.capped += b.capped;
        self.panics += b.panics;
        self.unimplemented += b.unimplemented;
        self.engine_errors += b.engine_errors;
        self.problems.merge(&b.problems);
    }
}

/// One game of the environment.
#[derive(Clone, Debug)]
pub struct DSlot {
    pub index: usize,
    pub state: State,
    pub rng: Seeded,
    pub in_preview: bool,
    pub rosters: [Team; 2],
    pub team_ids: [usize; 2],
    /// roster indices by brought slot, the two leads first
    pub picks: [Option<[u8; 4]>; SIDES],
    pub episode: u64,
    pub steps: u32,
    pub episode_seed: u64,
    pub pending: DPending,
    /// what each side is offered (the engine's options with the request's hidden choices)
    pub opts: [DSideOptions; SIDES],
    /// the engine's own options
    pub truth: [DSideOptions; SIDES],
    pub chosen: [[Option<PosChoice>; MAX_ACTIVE]; SIDES],
    /// the pending decision's mask
    pub mask: [bool; N_ACTIONS],
    /// what each seat knows
    pub views: [DView; SIDES],
    /// id of the pending decision (per game, from 1, never reset)
    pub decision: u64,
    /// the rows of the last step (or of the start)
    pub rows: Vec<Row>,
    /// the rows of every step the last `act` played, and how many steps (with the start) it played
    pub act_rows: Vec<Row>,
    pub act_steps: u32,
    /// a finished game keeps its last State and views instead of restarting (the twin check reads them)
    pub keep_end: bool,
    unimpl_seen: u32,
}

/// What a game's step reads; the counts it adds go to `c`.
pub struct DCtx<'a> {
    pub cfg: &'a DConfig,
    pub pool: &'a TeamPool,
    pub c: &'a mut DCounters,
}

#[inline]
fn deciding(k: Kind) -> bool {
    matches!(k, Kind::Turn | Kind::Replace)
}

fn panic_text(p: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = p.downcast_ref::<&str>() {
        s.to_string()
    } else if let Some(s) = p.downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown panic".into()
    }
}

/// The name of an effect the engine noted as not implemented.
pub fn effect_name(kind: u8, id: u16, hook: u8) -> String {
    let what = match effect_of(kind, id) {
        EffectRef::Move(m) => format!("move {}", m.id()),
        EffectRef::Ability(a) => format!("ability {}", a.id()),
        EffectRef::Item(i) => format!("item {}", i.id()),
        EffectRef::Cond(c) => format!("condition {}", c.id()),
    };
    format!("{} at {}", what, HOOK_NAMES.get(hook as usize).copied().unwrap_or("?"))
}

/// The options a side is offered: the engine's, plus what Showdown's request offers and the game refuses
/// (hidden trap: switches; hidden Imprison: those moves, with their targets).
pub fn offered(s: &State, side: usize, o: &DSideOptions) -> DSideOptions {
    let mut x = *o;
    for pos in 0..MAX_ACTIVE {
        let po = &mut x.pos[pos];
        if po.kind != PosKind::Move {
            continue;
        }
        for k in 0..MAX_TEAM {
            po.switches[k] |= po.hidden_switches[k];
        }
        let Some(slot) = s.sides[side].slot_at(pos) else { continue };
        let m = &s.sides[side].mons[slot];
        for i in 0..4 {
            if po.hidden_moves[i] && !po.moves[i] {
                po.moves[i] = true;
                let mv = m.moves[i].id;
                let t = mv.data().target;
                let ghost = m.has_type(Type::Ghost) || m.added_type == Type::Ghost;
                let mut b = 0u8;
                if chooses_target(t) && !(mv == moves::CURSE && !ghost) {
                    for (k, &loc) in LOCS.iter().enumerate() {
                        if s.valid_target_loc(pos, loc, t) {
                            b |= 1 << k;
                        }
                    }
                }
                po.targets[i] = b;
            }
        }
    }
    x
}

/// A short text of one step's choices, for problem reports.
fn choices_text(s: &State, ch: &[Option<[PosChoice; MAX_ACTIVE]>; SIDES]) -> String {
    let mut out = Vec::new();
    for side in 0..SIDES {
        let Some(cs) = ch[side] else { continue };
        for pos in 0..MAX_ACTIVE {
            let who = match s.sides[side].slot_at(pos) {
                Some(slot) => s.sides[side].mons[slot].species.id().to_string(),
                None => "-".into(),
            };
            let what = match cs[pos] {
                PosChoice::Move { index, mega, target } => {
                    let mv = match s.sides[side].slot_at(pos) {
                        Some(slot) if index != STRUGGLE && (index as usize) < 4 => s.sides[side].mons[slot].moves[index as usize].id.id().to_string(),
                        _ => "struggle/forced".into(),
                    };
                    format!("{} {}{}", mv, target, if mega { " mega" } else { "" })
                }
                PosChoice::Switch(k) => format!("switch {}", k),
                PosChoice::Pass => "pass".into(),
            };
            out.push(format!("p{}{} {}: {}", side + 1, if pos == 0 { 'a' } else { 'b' }, who, what));
        }
    }
    out.join("; ")
}

impl DSlot {
    fn new(index: usize, rosters: [Team; 2]) -> DSlot {
        DSlot {
            index,
            state: State::default(),
            rng: Seeded::new(0),
            in_preview: true,
            rosters,
            team_ids: [0, 1],
            picks: [None; SIDES],
            episode: 0,
            steps: 0,
            episode_seed: 0,
            pending: DPending { seat: 0, kind: DKind::Preview, pos: 0 },
            opts: [DSideOptions::default(); SIDES],
            truth: [DSideOptions::default(); SIDES],
            chosen: [[None; MAX_ACTIVE]; SIDES],
            mask: [true; N_ACTIONS],
            views: [DView::default(); SIDES],
            decision: 0,
            rows: Vec::with_capacity(96),
            act_rows: Vec::with_capacity(96),
            act_steps: 0,
            keep_end: false,
            unimpl_seen: 0,
        }
    }

    /// A slot holding the given teams at team preview (the twin check builds its games so).
    pub fn with_teams(index: usize, rosters: [Team; 2], team_ids: [usize; 2], episode_seed: u64) -> DSlot {
        let mut s = DSlot::new(index, rosters);
        s.begin(team_ids, rosters, episode_seed);
        s
    }

    fn begin(&mut self, ids: [usize; 2], teams: [Team; 2], episode_seed: u64) {
        self.episode_seed = episode_seed;
        self.rosters = teams;
        self.team_ids = ids;
        self.in_preview = true;
        self.picks = [None; SIDES];
        self.chosen = [[None; MAX_ACTIVE]; SIDES];
        self.opts = [DSideOptions::default(); SIDES];
        self.truth = [DSideOptions::default(); SIDES];
        self.steps = 0;
        self.pending = DPending { seat: 0, kind: DKind::Preview, pos: 0 };
        self.mask = [true; N_ACTIONS];
        self.decision += 1;
        self.views = [DView::preview(0, &teams[0], &teams[1]), DView::preview(1, &teams[1], &teams[0])];
        self.rows.clear();
        self.unimpl_seen = 0;
    }

    fn reset(&mut self, cx: &DCtx) {
        let seed = mix(mix(cx.cfg.seed, self.index as u64), self.episode);
        let mut rng = Seeded::new(seed);
        let (ids, teams) = cx.pool.draw(&mut rng, TeamMode::AsGiven);
        self.begin(ids, teams, seed);
    }

    /// The action a position's choice stands for as its partner sees it: what the engine will do. A locked
    /// move is its real slot at the target the engine keeps (0 for a move that takes none); `PASS` when the
    /// position uses none of its move slots (no Pokémon, recharging, Struggle, a forced move outside them).
    pub fn told_action(&self, seat: usize, pos: usize, c: PosChoice) -> u16 {
        let PosChoice::Move { index, mega, target } = c else { return layout::choice_action(&self.opts[seat].pos[pos], c) };
        let sd = &self.state.sides[seat];
        let Some(slot) = sd.slot_at(pos) else { return layout::PASS };
        let m = &sd.mons[slot];
        match self.state.locked_move((seat, slot)) {
            None if index == STRUGGLE || index >= 4 => layout::PASS,
            None => layout::move_action(index, target, mega),
            Some(mv) => match m.moves().iter().position(|ms| ms.id == mv && !mv.is_none()) {
                Some(i) => {
                    // the engine's rule: the two-turn move's own location, else the last one used
                    let kept = sd.pos[pos].vol(conds::TWOTURNMOVE).map(|v| v.data).filter(|&l| l != 0).unwrap_or(m.last_move_tloc);
                    let loc = if chooses_target(mv.data().target) && (-2..=2).contains(&kept) { kept } else { 0 };
                    layout::move_action(i as u8, loc, false)
                }
                None => layout::PASS,
            },
        }
    }

    /// The side's left choice of this turn when its right position is asked (`Decision::partner`).
    pub fn partner(&self) -> Option<u16> {
        let p = self.pending;
        if p.kind != DKind::Turn || p.pos != 1 {
            return None;
        }
        let seat = p.seat as usize;
        self.chosen[seat][0].map(|c| self.told_action(seat, 0, c))
    }

    /// The mask of position `pos` of `seat` given the side's earlier choices this step.
    fn pos_mask(&self, seat: usize, pos: usize) -> [bool; N_TURN] {
        let o = &self.opts[seat];
        let earlier: Vec<PosChoice> = self.chosen[seat][..pos].iter().map(|c| c.unwrap_or(PosChoice::Pass)).collect();
        let later = (pos + 1..MAX_ACTIVE).filter(|&p| o.pos[p].kind == PosKind::Switch).count();
        layout::pos_mask(&o.pos[pos], o.kind, o.need, &earlier, later)
    }

    /// One action for the pending decision (inside its mask). Returns the result when the game ended.
    pub fn act(&mut self, cx: &mut DCtx, a: u16) -> Option<DResult> {
        self.act_rows.clear();
        self.act_steps = 0;
        let seat = self.pending.seat as usize;
        if self.in_preview {
            let picks = preview_picks(a).expect("a preview action");
            self.picks[seat] = Some(picks);
            if seat == 0 {
                self.pending = DPending { seat: 1, kind: DKind::Preview, pos: 0 };
                self.decision += 1;
                return None;
            }
            return self.start(cx);
        }
        let pos = self.pending.pos as usize;
        let c = layout::pos_choice(&self.opts[seat].pos[pos], a).expect("a turn action");
        self.chosen[seat][pos] = Some(c);
        self.next(cx, seat, pos + 1)
    }

    fn start(&mut self, cx: &mut DCtx) -> Option<DResult> {
        let picks = [self.picks[0].unwrap(), self.picks[1].unwrap()];
        self.rows.clear();
        self.rng = Seeded::new(mix(self.episode_seed, 1));
        self.in_preview = false;
        self.steps = 0;
        let (teams, rng, rows, ov) = (&self.rosters, &mut self.rng, &mut self.rows, cx.pool.overrides());
        let r = catch_unwind(AssertUnwindSafe(|| State::start_doubles_under([&teams[0][..], &teams[1][..]], picks, rng, Some(rows), ov)));
        match r {
            Ok(Ok(s)) => self.state = s,
            Ok(Err(e)) => return self.problem(cx, Stop::EngineError, format!("start error: {}", e), "start".into()),
            Err(p) => return self.problem(cx, Stop::Panic, format!("panic: {}", panic_text(p)), "start".into()),
        }
        for seat in 0..SIDES {
            self.views[seat].start(&self.state, picks[seat], picks[1 - seat], &self.rows);
        }
        cx.c.rows += self.rows.len() as u64;
        self.act_rows.extend_from_slice(&self.rows);
        self.act_steps += 1;
        self.after_step(cx)
    }

    /// Asks the next position that has something to decide, from (`seat`, `pos`) on, filling the others;
    /// resolves the step when every position has its choice.
    fn next(&mut self, cx: &mut DCtx, mut seat: usize, mut pos: usize) -> Option<DResult> {
        while seat < SIDES {
            let kind = self.truth[seat].kind;
            if !deciding(kind) {
                seat += 1;
                pos = 0;
                continue;
            }
            while pos < MAX_ACTIVE {
                if self.chosen[seat][pos].is_none() {
                    let m = self.pos_mask(seat, pos);
                    let n = m.iter().filter(|x| **x).count();
                    let po = self.opts[seat].pos[pos];
                    if n == 0 {
                        return self.problem(cx, Stop::EngineError, "no legal choice for a position".into(), format!("p{} position {}", seat + 1, pos));
                    }
                    let locked = po.kind == PosKind::Move && self.state.sides[seat].slot_at(pos).map_or(false, |slot| self.state.locked_move((seat, slot)).is_some());
                    let auto = po.kind == PosKind::Pass || locked || (kind == Kind::Replace && n == 1);
                    if auto {
                        let a = m.iter().position(|x| *x).unwrap() as u16;
                        self.chosen[seat][pos] = layout::pos_choice(&po, a);
                        if po.kind != PosKind::Pass {
                            cx.c.auto += 1;
                        }
                    } else {
                        self.pending = DPending { seat: seat as u8, kind: if kind == Kind::Replace { DKind::Replace } else { DKind::Turn }, pos: pos as u8 };
                        self.mask = [false; N_ACTIONS];
                        self.mask[..N_TURN].copy_from_slice(&m);
                        self.decision += 1;
                        cx.c.asked += 1;
                        return None;
                    }
                }
                pos += 1;
            }
            if self.refused(cx, seat) {
                pos = 0;
                continue;
            }
            seat += 1;
            pos = 0;
        }
        self.resolve(cx)
    }

    /// A side's complete choices as the game takes them (the engine's `refuse_doubles`): when refused, the
    /// side has learned what its request hid and is asked again from its left position.
    fn refused(&mut self, cx: &mut DCtx, seat: usize) -> bool {
        let hidden = |p: &PosOptions| p.hidden_switches.iter().chain(p.hidden_moves.iter()).any(|x| *x);
        if !self.truth[seat].pos.iter().any(hidden) {
            return false;
        }
        let cs = [self.chosen[seat][0].unwrap_or(PosChoice::Pass), self.chosen[seat][1].unwrap_or(PosChoice::Pass)];
        if self.state.refuse_doubles(seat, &cs).is_none() {
            return false;
        }
        cx.c.refusals += 1;
        self.truth[seat] = self.state.doubles_options()[seat];
        self.opts[seat] = offered(&self.state, seat, &self.truth[seat]);
        self.chosen[seat] = [None; MAX_ACTIVE];
        true
    }

    fn resolve(&mut self, cx: &mut DCtx) -> Option<DResult> {
        let mut ch: [Option<[PosChoice; MAX_ACTIVE]>; SIDES] = [None; SIDES];
        for side in 0..SIDES {
            if deciding(self.truth[side].kind) {
                ch[side] = Some([self.chosen[side][0].unwrap_or(PosChoice::Pass), self.chosen[side][1].unwrap_or(PosChoice::Pass)]);
            }
        }
        self.chosen = [[None; MAX_ACTIVE]; SIDES];
        self.rows.clear();
        let before = self.state;
        let (state, rng, rows) = (&mut self.state, &mut self.rng, &mut self.rows);
        let r = catch_unwind(AssertUnwindSafe(|| state.step_doubles(ch, rng, Some(rows))));
        match r {
            Ok(Ok(())) => {}
            Ok(Err(e)) => return self.problem(cx, Stop::EngineError, format!("step error: {}", e), choices_text(&before, &ch)),
            Err(p) => {
                self.state = before;
                return self.problem(cx, Stop::Panic, format!("panic: {}", panic_text(p)), choices_text(&before, &ch));
            }
        }
        self.steps += 1;
        cx.c.steps += 1;
        cx.c.rows += self.rows.len() as u64;
        self.act_rows.extend_from_slice(&self.rows);
        self.act_steps += 1;
        let p = [self.picks[0].unwrap(), self.picks[1].unwrap()];
        for seat in 0..SIDES {
            self.views[seat].update(&self.state, p[1 - seat], &self.rows);
        }
        self.after_step(cx)
    }

    fn after_step(&mut self, cx: &mut DCtx) -> Option<DResult> {
        let u = self.state.unimpl;
        if u.count > self.unimpl_seen {
            self.unimpl_seen = u.count;
            let names: Vec<String> = u.first[..u.nfirst as usize].iter().map(|&(k, id, h)| effect_name(k, id, h)).collect();
            if cx.cfg.stop_on_unimplemented {
                return self.problem(cx, Stop::Unimplemented, format!("not implemented: {}", names.join(", ")), format!("turn {}", self.state.turn));
            }
        }
        if self.state.ended {
            return Some(self.end(cx, Stop::None));
        }
        if self.steps >= cx.cfg.max_steps {
            cx.c.capped += 1;
            return Some(self.end(cx, Stop::Cap));
        }
        self.truth = self.state.doubles_options();
        for side in 0..SIDES {
            self.opts[side] = offered(&self.state, side, &self.truth[side]);
        }
        if !deciding(self.truth[0].kind) && !deciding(self.truth[1].kind) {
            return self.problem(cx, Stop::EngineError, "no decision and not ended".into(), format!("turn {}", self.state.turn));
        }
        self.next(cx, 0, 0)
    }

    /// The engine could not go on: the problem is counted and the game ends as truncated.
    fn problem(&mut self, cx: &mut DCtx, stop: Stop, what: String, ctx: String) -> Option<DResult> {
        match stop {
            Stop::Panic => cx.c.panics += 1,
            Stop::Unimplemented => cx.c.unimplemented += 1,
            _ => cx.c.engine_errors += 1,
        }
        let key: String = what.chars().take(160).collect();
        let (seed, g, ep, turn) = (cx.cfg.seed, self.index, self.episode, self.state.turn);
        cx.c.problems.add(&key, || format!("seed {} game {} ep {} turn {}: {}", seed, g, ep, turn, ctx));
        Some(self.end(cx, stop))
    }

    fn end(&mut self, cx: &mut DCtx, stop: Stop) -> DResult {
        let st = &self.state;
        let ended = stop == Stop::None && st.ended;
        let winner = match st.winner {
            Winner::Side(x) if ended => Some(x),
            _ => None,
        };
        let r = DResult { done: true, winner, turns: st.turn, truncated: !ended, episode: self.episode, stop };
        cx.c.games += 1;
        if r.truncated {
            cx.c.truncated += 1;
        }
        if !self.keep_end {
            self.episode += 1;
            self.reset(cx);
        }
        r
    }
}

/// One chunk of games' counts in one `act`, merged in game order afterwards.
#[derive(Default)]
struct Local {
    counters: DCounters,
}

pub struct DoublesEnv {
    cfg: DConfig,
    pool: Arc<TeamPool>,
    slots: Vec<DSlot>,
    results: Vec<DResult>,
    /// totals since creation
    pub games_done: u64,
    pub decisions: u64,
    pub counters: DCounters,
    workers: Option<Pool>,
    locals: Vec<Mutex<Local>>,
}

/// Games per unit of work handed to a worker.
fn chunk_len(n: usize, threads: usize) -> usize {
    (n / (threads * 8)).clamp(8, 256)
}

impl DoublesEnv {
    pub fn new(pool: Arc<TeamPool>, cfg: DConfig) -> DoublesEnv {
        assert!(pool.teams.len() >= 2, "a doubles pool needs two teams");
        let mut env = DoublesEnv { cfg, pool, slots: Vec::with_capacity(cfg.games), results: vec![DResult::default(); cfg.games], games_done: 0, decisions: 0, counters: DCounters::default(), workers: None, locals: Vec::new() };
        let mut c = DCounters::default();
        for g in 0..cfg.games {
            let mut s = DSlot::new(g, [env.pool.teams[0], env.pool.teams[1]]);
            s.reset(&DCtx { cfg: &env.cfg, pool: &env.pool, c: &mut c });
            env.slots.push(s);
        }
        env
    }

    /// Worker threads `act` and the built-in players use (1: the calling thread only).
    pub fn set_threads(&mut self, threads: usize) {
        let t = threads.max(1);
        if t != self.threads() {
            self.workers = (t > 1).then(|| Pool::new(t));
        }
    }

    pub fn threads(&self) -> usize {
        self.workers.as_ref().map_or(1, |p| p.threads())
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    pub fn config(&self) -> &DConfig {
        &self.cfg
    }

    pub fn pool(&self) -> &TeamPool {
        &self.pool
    }

    pub fn slot(&self, g: usize) -> &DSlot {
        &self.slots[g]
    }

    pub fn pending(&self, g: usize) -> DPending {
        self.slots[g].pending
    }

    pub fn mask(&self, g: usize) -> &[bool; N_ACTIONS] {
        &self.slots[g].mask
    }

    /// What `seat` of game `g` knows now.
    pub fn view(&self, g: usize, seat: usize) -> &DView {
        &self.slots[g].views[seat]
    }

    /// Results of the last `act`, one per game (`done` false where nothing ended).
    pub fn results(&self) -> &[DResult] {
        &self.results
    }

    /// `out[g] = f(&mut state, g, slot)` for every game on the worker pool, one `init` per chunk. When `f`
    /// depends only on its game the result does not depend on the thread count.
    pub fn map_games<S, T: Send>(&self, out: &mut [T], init: impl Fn() -> S + Sync, f: impl Fn(&mut S, usize, &DSlot) -> T + Sync) {
        let n = self.slots.len();
        assert_eq!(out.len(), n, "map_games: one output per game");
        let threads = self.threads();
        if threads == 1 || n < 32 {
            let mut st = init();
            for (g, o) in out.iter_mut().enumerate() {
                *o = f(&mut st, g, &self.slots[g]);
            }
            return;
        }
        let ch = chunk_len(n, threads);
        let chunks = Chunks::new(n.div_ceil(ch));
        let outs = Shards::new(out);
        let job = |_: usize| {
            while let Some(c) = chunks.take() {
                let (a, b) = (c * ch, ((c + 1) * ch).min(n));
                // each chunk is handed out once: its outputs are this worker's alone
                let os = unsafe { outs.part(a, b) };
                let mut st = init();
                for (i, o) in os.iter_mut().enumerate() {
                    *o = f(&mut st, a + i, &self.slots[a + i]);
                }
            }
        };
        self.workers.as_ref().expect("pool").run(&job);
    }

    /// One action per game for its pending decision. Every action is checked before any game moves.
    pub fn act(&mut self, actions: &[u16]) -> Result<(), String> {
        let n = self.slots.len();
        if actions.len() != n {
            return Err(format!("act: {} actions for {} games", actions.len(), n));
        }
        for (g, &a) in actions.iter().enumerate() {
            let s = &self.slots[g];
            if (a as usize) >= N_ACTIONS || !s.mask[a as usize] {
                let p = s.pending;
                return Err(format!("act: game {} seat {} position {}: action {} ({}) not legal for {:?}", g, p.seat, p.pos, a, describe(p.kind, a), p.kind));
            }
        }
        self.decisions += n as u64;
        let threads = self.threads();
        if threads == 1 || n < 32 {
            let mut cx = DCtx { cfg: &self.cfg, pool: &self.pool, c: &mut self.counters };
            for g in 0..n {
                self.results[g] = self.slots[g].act(&mut cx, actions[g]).unwrap_or_default();
            }
        } else {
            let ch = chunk_len(n, threads);
            let nc = n.div_ceil(ch);
            while self.locals.len() < nc {
                self.locals.push(Mutex::new(Local::default()));
            }
            let slots = Shards::new(&mut self.slots);
            let results = Shards::new(&mut self.results);
            let chunks = Chunks::new(nc);
            let (cfg, pool, locals) = (&self.cfg, &*self.pool, &self.locals);
            let job = |_: usize| {
                while let Some(c) = chunks.take() {
                    let (a, b) = (c * ch, ((c + 1) * ch).min(n));
                    // each chunk is handed out once: its games are this worker's alone
                    let (ss, rs) = unsafe { (slots.part(a, b), results.part(a, b)) };
                    let mut loc = locals[c].lock().unwrap();
                    let mut cx = DCtx { cfg, pool, c: &mut loc.counters };
                    for i in 0..b - a {
                        rs[i] = ss[i].act(&mut cx, actions[a + i]).unwrap_or_default();
                    }
                }
            };
            self.workers.as_ref().expect("pool").run(&job);
            for l in &self.locals[..nc] {
                let mut l = l.lock().unwrap();
                self.counters.merge(&l.counters);
                l.counters = DCounters::default();
            }
        }
        self.games_done += self.results.iter().filter(|r| r.done).count() as u64;
        Ok(())
    }

    /// The action built-in player `names[which(g, seat)]` takes at every game's pending decision, its
    /// source seeded `mix(mix(seed, g), decision)`. The same for any thread count.
    pub fn players_actions(&self, names: &[&str], which: impl Fn(usize, u8) -> usize + Sync, seed: u64, out: &mut [u16]) -> Result<(), String> {
        for n in names {
            if by_name(n).is_none() {
                return Err(format!("no built-in doubles player {:?} ({})", n, NAMES.join(", ")));
            }
        }
        self.map_games(
            out,
            || -> Vec<Option<Box<dyn DoublesPlayer>>> { (0..names.len()).map(|_| None).collect() },
            |ps, g, s| {
                let k = which(g, s.pending.seat);
                let p = ps[k].get_or_insert_with(|| by_name(names[k]).expect("player"));
                builtin_action(p.as_mut(), g, s, seed)
            },
        );
        Ok(())
    }

    /// `players_actions` with one player for every game.
    pub fn builtin_actions(&self, name: &str, seed: u64, out: &mut [u16]) -> Result<(), String> {
        self.players_actions(&[name], |_, _| 0, seed, out)
    }
}

/// The action player `p` takes at game `g`'s pending decision (the first legal one if it answers outside
/// the mask).
pub fn builtin_action(p: &mut dyn DoublesPlayer, g: usize, s: &DSlot, seed: u64) -> u16 {
    let seat = s.pending.seat as usize;
    let mut rng = Rng::new(mix(mix(seed, g as u64), s.decision));
    let d = s.decision_view();
    let a = p.choose(&s.views[seat], &d, &mut rng);
    if (a as usize) < N_ACTIONS && s.mask[a as usize] {
        a
    } else {
        d.first_legal().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pool() -> Arc<TeamPool> {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/rig/data/doubles/teams.json");
        Arc::new(TeamPool::from_file(path).expect("doubles teams"))
    }

    fn play(threads: usize, games: usize, seed: u64, steps: usize) -> (u64, DCounters, Vec<u16>) {
        let mut env = DoublesEnv::new(pool(), DConfig { games, seed, max_steps: 300, stop_on_unimplemented: true });
        env.set_threads(threads);
        let mut out = vec![0u16; games];
        let mut h: u64 = 0;
        let mut trace = Vec::new();
        for i in 0..steps {
            env.builtin_actions("random", seed ^ i as u64, &mut out).unwrap();
            for g in 0..games {
                assert!(env.mask(g)[out[g] as usize]);
            }
            env.act(&out).unwrap();
            for r in env.results() {
                if r.done {
                    h = mix(h, ((r.winner.map_or(2, |w| w as u64)) << 32) | ((r.turns as u64) << 8) | r.stop.code() as u64);
                }
            }
            trace.extend_from_slice(&out[..4.min(games)]);
        }
        (h, env.counters.clone(), trace)
    }

    #[test]
    fn random_games_run_and_threads_agree() {
        let (h1, c1, t1) = play(1, 64, 7, 400);
        let (h4, c4, t4) = play(4, 64, 7, 400);
        assert_eq!(h1, h4);
        assert_eq!(t1, t4);
        assert_eq!(c1.games, c4.games);
        assert!(c1.games > 10, "{:?}", c1);
        assert_eq!(c1.engine_errors, 0, "{:?}", c1.problems.counts);
    }
}
