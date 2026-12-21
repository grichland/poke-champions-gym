//! `DoublesEnv`: N doubles games with strict turn-taking (`PROJECT.md` DD7), the sibling of
//! `BatchEnv`. Each game waits on exactly one decision (seat, kind, position). Team preview asks
//! seat 0, then seat
//! 1. In a game turn seat 0's positions are asked first, then seat 1's, left position first; a
//!    position
//! with nothing to decide is not asked and the environment fills its choice: pass (fainted with no
//! replacement, not flagged in a replace, commanding), the locked move or recharge, and in a
//! replace the one choice `need` leaves. The second position's mask already excludes what the first
//! choice rules out (the same switch target, a second Mega Evolution, a count of switches other
//! than `need`).
//!
//! Masks are the engine's options as Showdown's request gives them: a trap by an ability not yet
//! shown and moves disabled by Imprison not yet shown are offered to the side's last position in
//! play. Once a side's choices are complete the engine refuses them as the game does
//! (`refuse_doubles`): the side learns what was hidden and is asked again from its left position
//! (`refusals`).
//!
//! Each seat's knowledge is a `DView` (`players::doubles::view`), updated from the State and every
//! step's rows. A finished game records its result and restarts from the team pool. A game the
//! engine cannot play on (a panic, an error, an effect it reports as not implemented) ends as
//! truncated with its cause counted (`DCounters::problems`); the environment carries on.
//!
//! Games are independent and step on a persistent worker pool (`set_threads`) with results
//! identical to one thread for the same seed. Action layout: `players::doubles::layout`.
//!
//! Per-seat mode (`DoublesEnv::new_per_seat`, `docs/doubles-interface.md`): the environment answers
//! team preview with its pickers (`seat_picks`), and each decision is one seat's pair
//! `left * 45 + right` from the true options (`layout::pair_mask`): nothing is offered and then
//! refused. A seat with exactly one legal pair is filled, not asked; a step in which no seat has a
//! choice is played without asking. A game that ends before its first asked decision is counted
//! (`DCounters::unasked`) and the slot draws the next one.

pub mod cells;
pub mod live;
pub mod observe;
pub mod open;
pub mod replays;
pub mod snapshot;
pub mod twin;
pub mod versions;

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
use obs::doubles::open::OpenKind;
use players::doubles::view::{kept_target, DView};
use players::doubles::{by_name, Decision, DoublesPlayer, NAMES};
use players::Rng;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex};

pub use players::doubles::layout::{self, describe, pair, preview_action, preview_picks, unpair, DKind, N_ACTIONS, N_PAIRS, N_PREVIEW, N_TURN};

/// Games in a row a per-seat slot may end before any decision is asked before it is stuck (a broken
/// pool).
pub const MAX_UNASKED_RUN: u32 = 64;

/// Why a game ended without a winner decided by the battle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stop {
    /// the battle decided the game (or it has not ended)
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
    /// The cause as a number, in declaration order (0 for `None`).
    pub fn code(self) -> u8 {
        self as u8
    }
}

/// A game that ended during the last `act`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DResult {
    /// whether the game ended during the last `act`
    pub done: bool,
    /// 0 or 1; None for a tie or a truncated game
    pub winner: Option<u8>,
    /// turns played
    pub turns: u16,
    /// stopped before the battle decided it (`stop` says why)
    pub truncated: bool,
    /// the episode that ended (0 based, per game)
    pub episode: u64,
    /// why a truncated game stopped
    pub stop: Stop,
}

/// The settings of a `DoublesEnv`.
#[derive(Clone, Copy, Debug)]
pub struct DConfig {
    /// number of games stepped together
    pub games: usize,
    /// seed of every game's luck and of the seeded pickers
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

/// The one decision a game waits on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DPending {
    /// the seat asked, 0 or 1
    pub seat: u8,
    /// the kind of decision
    pub kind: DKind,
    /// 0 left, 1 right (0 at preview)
    pub pos: u8,
}

/// What the environment counted since creation.
#[derive(Clone, Debug, Default)]
pub struct DCounters {
    /// turn and replace decisions asked (refused ones included)
    pub asked: u64,
    /// positions filled by the environment (locked, recharging, the one replace choice left);
    /// passes not counted
    pub auto: u64,
    /// choices the game offered and refused (hidden trap, hidden Imprison)
    pub refusals: u64,
    /// steps played
    pub steps: u64,
    /// log rows produced
    pub rows: u64,
    /// games finished
    pub games: u64,
    /// of those, games truncated
    pub truncated: u64,
    /// truncated games by cause: the step cap, a panic, an effect not implemented, an engine error
    pub capped: u64,
    pub panics: u64,
    pub unimplemented: u64,
    pub engine_errors: u64,
    /// the engine's problems: panics, errors and effects not implemented, by message, with examples
    pub problems: Tally,
    /// per-seat mode: games that ended before any decision was asked (also counted in `games`)
    pub unasked: u64,
}

impl DCounters {
    /// Adds the counts of another environment or unit of work to these.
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
        self.unasked += b.unasked;
    }
}

/// One game of the environment.
#[derive(Clone, Debug)]
pub struct DSlot {
    /// the game's index in its environment (a cell's number in a `DCells`)
    pub index: usize,
    /// the battle State
    pub state: State,
    /// the game's source of luck
    pub rng: Seeded,
    /// the game waits at team preview
    pub in_preview: bool,
    /// both teams as drawn from the pool
    pub rosters: [Team; 2],
    /// the pool indices of the two teams
    pub team_ids: [usize; 2],
    /// roster indices by brought slot, the two leads first
    pub picks: [Option<[u8; 4]>; SIDES],
    /// the episode number of the game under way (0 based, per game)
    pub episode: u64,
    /// steps played in this game
    pub steps: u32,
    /// the seed of this episode's luck and seeded picks
    pub episode_seed: u64,
    /// the decision the game waits on
    pub pending: DPending,
    /// what each side is offered (the engine's options with the request's hidden choices)
    pub opts: [DSideOptions; SIDES],
    /// the engine's own options
    pub truth: [DSideOptions; SIDES],
    /// each position's choice for the step under way, once given
    pub chosen: [[Option<PosChoice>; MAX_ACTIVE]; SIDES],
    /// the pending decision's mask
    pub mask: [bool; N_ACTIONS],
    /// what each seat knows
    pub views: [DView; SIDES],
    /// per-seat mode: each seat's open view (perfect information), beside `views`; None per
    /// position
    pub open_views: Option<Box<[DView; SIDES]>>,
    /// id of the pending decision (per game, from 1, never reset)
    pub decision: u64,
    /// the rows of the last step (or of the start)
    pub rows: Vec<Row>,
    /// the rows of every step the last `act` played, and how many steps (with the start) it played
    pub act_rows: Vec<Row>,
    pub act_steps: u32,
    /// a finished game keeps its last State and views instead of restarting (the twin check reads
    /// them)
    pub keep_end: bool,
    /// the game has ended and the slot holds it (`keep_end`)
    pub ended: bool,
    unimpl_seen: u32,
    /// per-seat mode: the two seats' preview pickers (None: per-position mode)
    pub seat_mode: Option<[&'static str; 2]>,
    /// per-seat mode: the episode the game was drawn as (a restored game keeps its own)
    pub draw_episode: u64,
    /// per-seat mode: decisions asked in this game so far (the next decision's id)
    pub asked_in_game: u64,
    /// per-seat mode: the game has not been acted on since it started (a restore may replace it)
    pub fresh: bool,
    /// per-seat mode: games in a row that ended before any decision was asked
    unasked_run: u32,
    /// per-seat mode: the slot gave up drawing games (`MAX_UNASKED_RUN` in a row ended unasked)
    pub stuck: bool,
    /// the game's start and steps, kept when on (tools); off by default, never copied
    pub trace: Recorder,
}

/// A game's start (State and rows) and every step played since.
#[derive(Clone, Debug, Default)]
pub struct Trace {
    /// the State at the start and the start's rows
    pub start: (State, Vec<Row>),
    /// every step played since
    pub steps: Vec<TraceStep>,
}

/// One step played: each side's choices, the step's rows and the State after it.
#[derive(Clone, Debug)]
pub struct TraceStep {
    /// each side's choices (None: the side chose nothing this step)
    pub choices: [Option<[PosChoice; MAX_ACTIVE]>; SIDES],
    /// the step's rows
    pub rows: Vec<Row>,
    /// the State after the step
    pub after: State,
}

/// A slot's trace when switched on. A copy of the slot (a cell, a clone) gets an empty one.
#[derive(Default)]
pub struct Recorder(pub Option<Box<Trace>>);

impl Clone for Recorder {
    fn clone(&self) -> Self {
        Recorder(None)
    }
}

impl std::fmt::Debug for Recorder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Recorder")
    }
}

/// What a game's step reads; the counts it adds go to `c`.
pub struct DCtx<'a> {
    /// the environment's settings
    pub cfg: &'a DConfig,
    /// the team pool
    pub pool: &'a TeamPool,
    /// the counts the step adds to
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

/// The options a side is offered: the engine's, plus what Showdown's request offers and the game
/// refuses (hidden trap: switches; hidden Imprison: those moves, with their targets).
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
            open_views: None,
            decision: 0,
            rows: Vec::with_capacity(96),
            act_rows: Vec::with_capacity(96),
            act_steps: 0,
            keep_end: false,
            ended: false,
            unimpl_seen: 0,
            seat_mode: None,
            draw_episode: 0,
            asked_in_game: 0,
            fresh: false,
            unasked_run: 0,
            stuck: false,
            trace: Recorder(None),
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
        if self.seat_mode.is_some() {
            let ov = [DView::preview_open(0, &teams[0], &teams[1]), DView::preview_open(1, &teams[1], &teams[0])];
            match self.open_views.as_mut() {
                Some(b) => **b = ov,
                None => self.open_views = Some(Box::new(ov)),
            }
        }
        self.rows.clear();
        self.unimpl_seen = 0;
        self.ended = false;
    }

    fn reset(&mut self, cx: &DCtx) {
        let seed = mix(mix(cx.cfg.seed, self.index as u64), self.episode);
        let mut rng = Seeded::new(seed);
        let (ids, teams) = cx.pool.draw(&mut rng, TeamMode::AsGiven);
        self.begin(ids, teams, seed);
    }

    /// The action a position's choice stands for as its partner sees it: what the engine will do. A
    /// locked move is its real slot at the target the engine keeps (0 for a move that takes none);
    /// `PASS` when the position uses none of its move slots (no Pokémon, recharging, Struggle, a
    /// forced move outside them).
    pub fn told_action(&self, seat: usize, pos: usize, c: PosChoice) -> u16 {
        let PosChoice::Move { index, mega, target } = c else { return layout::choice_action(&self.opts[seat].pos[pos], c) };
        let sd = &self.state.sides[seat];
        let Some(slot) = sd.slot_at(pos) else { return layout::PASS };
        match self.state.locked_move((seat, slot)) {
            None if index == STRUGGLE || index >= 4 => layout::PASS,
            None => layout::move_action(index, target, mega),
            Some(mv) => match kept_target(&self.state, seat, pos, slot, mv) {
                Some((i, loc)) => layout::move_action(i, loc, false),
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

    /// One action for the pending decision (inside its mask). Returns the result when the game
    /// ended.
    pub fn act(&mut self, cx: &mut DCtx, a: u16) -> Option<DResult> {
        debug_assert!(self.seat_mode.is_none(), "a per-position action for a per-seat slot");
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
        if let Some(r) = self.open(cx) {
            return Some(r);
        }
        self.after_step(cx)
    }

    /// Starts the battle from both picks; the result when the engine could not.
    fn open(&mut self, cx: &mut DCtx) -> Option<DResult> {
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
        if let Some(ov) = self.open_views.as_mut() {
            for seat in 0..SIDES {
                ov[seat].start(&self.state, picks[seat], picks[1 - seat], &self.rows);
            }
        }
        if let Some(t) = self.trace.0.as_mut() {
            t.start = (self.state, self.rows.clone());
            t.steps.clear();
        }
        cx.c.rows += self.rows.len() as u64;
        self.act_rows.extend_from_slice(&self.rows);
        self.act_steps += 1;
        None
    }

    /// Asks the next position that has something to decide, from (`seat`, `pos`) on, filling the
    /// others; resolves the step when every position has its choice.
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

    /// A side's complete choices as the game takes them (the engine's `refuse_doubles`): when
    /// refused, the side has learned what its request hid and is asked again from its left
    /// position.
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
        if let Some(r) = self.play(cx) {
            return Some(r);
        }
        self.next(cx, 0, 0)
    }

    /// Plays one step with every side's choices and reads the options after it; the result when the
    /// game ended.
    fn play(&mut self, cx: &mut DCtx) -> Option<DResult> {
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
        if let Some(ov) = self.open_views.as_mut() {
            for seat in 0..SIDES {
                ov[seat].update(&self.state, p[1 - seat], &self.rows);
            }
        }
        if let Some(t) = self.trace.0.as_mut() {
            t.steps.push(TraceStep { choices: ch, rows: self.rows.clone(), after: self.state });
        }
        self.settle(cx)
    }

    fn after_step(&mut self, cx: &mut DCtx) -> Option<DResult> {
        if let Some(r) = self.settle(cx) {
            return Some(r);
        }
        self.next(cx, 0, 0)
    }

    /// After the start or a step: ends the game when it is over or cannot go on, else reads both
    /// sides' options.
    fn settle(&mut self, cx: &mut DCtx) -> Option<DResult> {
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
        None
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
        self.ended = true;
        cx.c.games += 1;
        if r.truncated {
            cx.c.truncated += 1;
        }
        // a per-seat slot restarts in its caller (`act_pair`, `seat_restart`), never from here
        if !self.keep_end && self.seat_mode.is_none() {
            self.episode += 1;
            self.reset(cx);
        }
        r
    }

    /// Whether the slot is in per-seat mode.
    pub fn per_seat(&self) -> bool {
        self.seat_mode.is_some()
    }

    /// The pair mask of the pending seat (from its true options).
    pub fn pair_mask(&self) -> [bool; N_PAIRS] {
        layout::pair_mask(&self.truth[self.pending.seat as usize])
    }

    /// Per-seat mode: one pair for the pending seat (inside its pair mask). Returns the result when
    /// the game ended; the slot has then restarted with a new game at its first asked decision.
    pub fn act_pair(&mut self, cx: &mut DCtx, a: u16) -> Option<DResult> {
        debug_assert!(self.seat_mode.is_some(), "a pair for a per-position slot");
        self.fresh = false;
        self.act_rows.clear();
        self.act_steps = 0;
        let seat = self.pending.seat as usize;
        let (l, r) = unpair(a);
        let t = &self.truth[seat];
        self.chosen[seat] = [layout::pos_choice(&t.pos[0], l), layout::pos_choice(&t.pos[1], r)];
        let res = self.drive(cx, seat + 1);
        if res.is_some() && !self.keep_end {
            // the rows stay those of the game that ended
            let (rows, steps) = (std::mem::take(&mut self.act_rows), self.act_steps);
            self.episode += 1;
            self.seat_restart(cx);
            self.act_rows = rows;
            self.act_steps = steps;
        }
        res
    }

    /// Per-seat mode: asks the next seat with a choice from `seat` on, filling a seat with one
    /// legal pair and playing steps until a seat is asked (None) or the game ended.
    fn drive(&mut self, cx: &mut DCtx, mut seat: usize) -> Option<DResult> {
        loop {
            while seat < SIDES {
                let t = self.truth[seat];
                if deciding(t.kind) && self.chosen[seat][0].is_none() {
                    let m = layout::pair_mask(&t);
                    let mut legal = (0..N_PAIRS).filter(|&p| m[p]);
                    let Some(first) = legal.next() else {
                        return self.problem(cx, Stop::EngineError, "no legal choice for a seat".into(), format!("p{}", seat + 1));
                    };
                    if legal.next().is_some() {
                        let kind = if t.kind == Kind::Replace { DKind::Replace } else { DKind::Turn };
                        self.pending = DPending { seat: seat as u8, kind, pos: 0 };
                        self.decision = self.asked_in_game;
                        self.asked_in_game += 1;
                        self.unasked_run = 0;
                        cx.c.asked += 1;
                        return None;
                    }
                    let (l, r) = unpair(first as u16);
                    self.chosen[seat] = [layout::pos_choice(&t.pos[0], l), layout::pos_choice(&t.pos[1], r)];
                    if t.pos.iter().any(|p| p.kind != PosKind::Pass) {
                        cx.c.auto += 1;
                    }
                }
                seat += 1;
            }
            if let Some(r) = self.play(cx) {
                return Some(r);
            }
            seat = 0;
        }
    }

    /// Per-seat mode: draws the slot's next game (episode `self.episode`), answers its preview with
    /// the pickers and plays to its first asked decision. A game that ends first is counted as
    /// unasked and the next episode is drawn. False when `MAX_UNASKED_RUN` games in a row ended so
    /// (the slot is stuck).
    fn seat_restart(&mut self, cx: &mut DCtx) -> bool {
        let pickers = self.seat_mode.expect("a per-seat slot");
        loop {
            self.reset(cx);
            self.seat_fresh();
            let (views, seed) = (&self.views, self.episode_seed);
            let ended = match catch_unwind(AssertUnwindSafe(|| seat_picks(pickers, views, seed))) {
                Ok(p) => self.seat_play_to_first(cx, p),
                Err(p) => self.problem(cx, Stop::Panic, format!("panic: {}", panic_text(p)), "preview".into()),
            };
            if ended.is_none() {
                return true;
            }
            cx.c.unasked += 1;
            self.unasked_run += 1;
            self.episode += 1;
            if self.unasked_run >= MAX_UNASKED_RUN {
                self.stuck = true;
                return false;
            }
        }
    }

    /// Per-seat mode, a game just drawn (`begin`): its first decision is the next one asked.
    fn seat_fresh(&mut self) {
        self.mask = [false; N_ACTIONS];
        self.draw_episode = self.episode;
        self.asked_in_game = 0;
        self.decision = 0;
        self.fresh = true;
        self.act_rows.clear();
        self.act_steps = 0;
    }

    /// Per-seat mode: starts the drawn game from both seats' picks and plays to its first asked
    /// decision (None) or its end.
    fn seat_play_to_first(&mut self, cx: &mut DCtx, picks: [[u8; 4]; 2]) -> Option<DResult> {
        self.picks = [Some(picks[0]), Some(picks[1])];
        match self.open(cx) {
            Some(r) => Some(r),
            None => match self.settle(cx) {
                Some(r) => Some(r),
                None => self.drive(cx, 0),
            },
        }
    }

    /// A per-seat game with the given teams and picks (roster indices by brought slot, the two
    /// leads first), episode 0 of slot `index`, played to its first asked decision; for tests and
    /// tools. No pool draw and no picker is used for it (`pickers` are the slot's for the games
    /// after it). Err with the reason when the game ends or stops before any decision is asked.
    pub fn seat_with(cx: &mut DCtx, index: usize, teams: [Team; 2], ids: [usize; 2], picks: [[u8; 4]; 2], episode_seed: u64, pickers: [&'static str; 2]) -> Result<DSlot, String> {
        DSlot::seat_with_trace(cx, index, teams, ids, picks, episode_seed, pickers, false)
    }

    /// `seat_with` with the recorder on from the start (`trace`).
    pub fn seat_with_recorder(cx: &mut DCtx, index: usize, teams: [Team; 2], ids: [usize; 2], picks: [[u8; 4]; 2], episode_seed: u64, pickers: [&'static str; 2]) -> Result<DSlot, String> {
        DSlot::seat_with_trace(cx, index, teams, ids, picks, episode_seed, pickers, true)
    }

    #[allow(clippy::too_many_arguments)]
    fn seat_with_trace(cx: &mut DCtx, index: usize, teams: [Team; 2], ids: [usize; 2], picks: [[u8; 4]; 2], episode_seed: u64, pickers: [&'static str; 2], record: bool) -> Result<DSlot, String> {
        for p in &picks {
            if p.iter().any(|&x| x as usize >= players::doubles::view::ROSTER) || (0..4).any(|i| p[..i].contains(&p[i])) {
                return Err(format!("seat_with: picks {:?} are not four distinct roster indices", p));
            }
        }
        let mut s = DSlot::new(index, teams);
        s.seat_mode = Some(pickers);
        s.begin(ids, teams, episode_seed);
        s.seat_fresh();
        if record {
            s.trace = Recorder(Some(Box::default()));
        }
        let before = cx.c.problems.counts.clone();
        match s.seat_play_to_first(cx, picks) {
            None => Ok(s),
            Some(r) => {
                let why: Vec<&str> = cx.c.problems.counts.iter().filter(|(k, n)| before.get(*k) != Some(*n)).map(|(k, _)| k.as_str()).collect();
                Err(format!("seat_with: the game ended before any decision was asked ({:?}, turn {}, winner {:?}) {}", r.stop, r.turns, r.winner, why.join("; ")))
            }
        }
    }

    /// Per-seat mode: the kind of the pending decision as the open observation gives it. A replace
    /// is in the middle of a turn while the turn's end is still queued (`State::turn_unfinished`).
    pub fn open_kind(&self) -> OpenKind {
        match self.pending.kind {
            DKind::Replace if self.state.turn_unfinished() => OpenKind::ReplaceMid,
            DKind::Replace => OpenKind::ReplaceEnd,
            _ => OpenKind::Turn,
        }
    }
}

/// The team preview answers of two pickers (built-in player names), both from the preview views:
/// `picks[seat]` for seat 0 and 1, each picker's source seeded `mix(episode_seed, 2 + seat)`. An
/// answer outside the 90 preview actions is action 0.
pub fn seat_picks(pickers: [&str; 2], views: &[DView; 2], episode_seed: u64) -> [[u8; 4]; 2] {
    let all = [true; N_ACTIONS];
    let mut out = [[0u8; 4]; 2];
    for seat in 0..2 {
        let mut p = by_name(pickers[seat]).unwrap_or_else(|| panic!("no built-in doubles player {:?}", pickers[seat]));
        let mut rng = Rng::new(mix(episode_seed, 2 + seat as u64));
        let d = Decision { kind: DKind::Preview, pos: 0, mask: &all, partner: None, forced: false };
        let a = p.choose(&views[seat], &d, &mut rng);
        let a = if (a as usize) < N_PREVIEW { a } else { 0 };
        out[seat] = preview_picks(a).expect("a preview action");
    }
    out
}

/// One chunk of games' counts in one `act`, merged in game order afterwards.
#[derive(Default)]
struct Local {
    counters: DCounters,
}

/// N doubles games with strict turn-taking (see the module documentation).
pub struct DoublesEnv {
    cfg: DConfig,
    pool: Arc<TeamPool>,
    slots: Vec<DSlot>,
    results: Vec<DResult>,
    /// games finished since creation
    pub games_done: u64,
    /// actions taken since creation, one per game per `act`
    pub decisions: u64,
    /// detailed counts since creation
    pub counters: DCounters,
    /// shared with the cells `expand` makes
    workers: Option<Arc<Pool>>,
    locals: Vec<Mutex<Local>>,
    /// per-seat mode: the pickers (each slot holds them too)
    pickers: Option<[&'static str; 2]>,
}

/// Games per unit of work handed to a worker.
fn chunk_len(n: usize, threads: usize) -> usize {
    (n / (threads * 8)).clamp(8, 256)
}

impl DoublesEnv {
    /// An environment in per-position mode: every position asked on its own (see the module
    /// documentation).
    pub fn new(pool: Arc<TeamPool>, cfg: DConfig) -> DoublesEnv {
        assert!(pool.teams.len() >= 2, "a doubles pool needs two teams");
        let mut env = DoublesEnv { cfg, pool, slots: Vec::with_capacity(cfg.games), results: vec![DResult::default(); cfg.games], games_done: 0, decisions: 0, counters: DCounters::default(), workers: None, locals: Vec::new(), pickers: None };
        let mut c = DCounters::default();
        for g in 0..cfg.games {
            let mut s = DSlot::new(g, [env.pool.teams[0], env.pool.teams[1]]);
            s.reset(&DCtx { cfg: &env.cfg, pool: &env.pool, c: &mut c });
            env.slots.push(s);
        }
        env
    }

    /// An environment in per-seat mode: team preview answered by `pickers` (built-in player names,
    /// seat 0 then seat 1), one pair per seat decision. Each game is at its first asked decision.
    /// Errors on an unknown picker, `max_steps` 0, or a pool whose games end before any decision is
    /// asked.
    pub fn new_per_seat(pool: Arc<TeamPool>, cfg: DConfig, pickers: [&str; 2]) -> Result<DoublesEnv, String> {
        let mut names = [""; 2];
        for (k, p) in pickers.iter().enumerate() {
            names[k] = NAMES.iter().copied().find(|n| n == p).ok_or_else(|| format!("no built-in doubles player {:?} ({})", p, NAMES.join(", ")))?;
        }
        if cfg.max_steps == 0 {
            return Err("a per-seat environment needs max_steps of at least 1".into());
        }
        if pool.teams.len() < 2 {
            return Err("a doubles pool needs two teams".into());
        }
        let mut env = DoublesEnv { cfg, pool, slots: Vec::with_capacity(cfg.games), results: vec![DResult::default(); cfg.games], games_done: 0, decisions: 0, counters: DCounters::default(), workers: None, locals: Vec::new(), pickers: Some(names) };
        for g in 0..cfg.games {
            let mut s = DSlot::new(g, [env.pool.teams[0], env.pool.teams[1]]);
            s.seat_mode = Some(names);
            let ok = s.seat_restart(&mut DCtx { cfg: &env.cfg, pool: &env.pool, c: &mut env.counters });
            if !ok {
                return Err(format!("game {}: {} games in a row ended before any decision was asked", g, MAX_UNASKED_RUN));
            }
            env.slots.push(s);
        }
        Ok(env)
    }

    /// Whether the environment is in per-seat mode (`new_per_seat`).
    pub fn per_seat(&self) -> bool {
        self.pickers.is_some()
    }

    /// The preview pickers of a per-seat environment.
    pub fn pickers(&self) -> Option<[&'static str; 2]> {
        self.pickers
    }

    /// The pair mask of game `g`'s pending seat (per-seat mode; `pair(left, right)` indexes it).
    pub fn pair_mask(&self, g: usize) -> [bool; N_PAIRS] {
        self.slots[g].pair_mask()
    }

    /// Every game's pair mask as bytes (1 legal), `N_PAIRS` per game in game order, on the
    /// environment's workers. The same for any thread count.
    pub fn pair_masks_into(&self, out: &mut [u8]) -> Result<(), String> {
        let n = self.slots.len();
        if out.len() != n * N_PAIRS {
            return Err(format!("pair masks: {} bytes, need {} x {}", out.len(), n, N_PAIRS));
        }
        let fill = |a: usize, part: &mut [u8]| {
            for (i, row) in part.chunks_mut(N_PAIRS).enumerate() {
                let m = self.slots[a + i].pair_mask();
                for (o, x) in row.iter_mut().zip(m.iter()) {
                    *o = *x as u8;
                }
            }
        };
        let threads = self.threads();
        let Some(pool) = self.workers.as_ref().filter(|_| threads > 1 && n >= 32) else {
            fill(0, out);
            return Ok(());
        };
        let ch = chunk_len(n, threads);
        let chunks = Chunks::new(n.div_ceil(ch));
        let sh = Shards::new(out);
        let job = |_: usize| {
            while let Some(c) = chunks.take() {
                let (a, b) = (c * ch, ((c + 1) * ch).min(n));
                // each chunk is handed out once: its bytes are this worker's alone
                let part = unsafe { sh.part(a * N_PAIRS, b * N_PAIRS) };
                fill(a, part);
            }
        };
        pool.run(&job);
        Ok(())
    }

    /// Worker threads `act` and the built-in players use (1: the calling thread only).
    pub fn set_threads(&mut self, threads: usize) {
        let t = threads.max(1);
        if t != self.threads() {
            self.workers = (t > 1).then(|| Arc::new(Pool::new(t)));
        }
    }

    /// The number of worker threads (1: the calling thread only).
    pub fn threads(&self) -> usize {
        self.workers.as_ref().map_or(1, |p| p.threads())
    }

    /// The number of games.
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    /// Whether the environment has no games.
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// The settings.
    pub fn config(&self) -> &DConfig {
        &self.cfg
    }

    /// The team pool.
    pub fn pool(&self) -> &TeamPool {
        &self.pool
    }

    /// Everything slot `g` holds.
    pub fn slot(&self, g: usize) -> &DSlot {
        &self.slots[g]
    }

    /// Finished games keep their last State and views instead of restarting (tools that read them).
    pub fn set_keep_end(&mut self, on: bool) {
        for s in &mut self.slots {
            s.keep_end = on;
        }
    }

    /// The one decision game `g` waits on.
    pub fn pending(&self, g: usize) -> DPending {
        self.slots[g].pending
    }

    /// The legal-action mask of game `g`'s pending decision (per-position mode).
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

    /// `out[g] = f(&mut state, g, slot)` for every game on the worker pool, one `init` per chunk.
    /// When `f` depends only on its game the result does not depend on the thread count.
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
        let per_seat = self.per_seat();
        if per_seat {
            if let Some(g) = self.slots.iter().position(|s| s.stuck) {
                return Err(format!("act: game {} is stuck: {} games in a row ended before any decision was asked", g, MAX_UNASKED_RUN));
            }
        }
        for (g, &a) in actions.iter().enumerate() {
            let s = &self.slots[g];
            if per_seat {
                let p = s.pending;
                if !layout::pair_legal(&s.truth[p.seat as usize], a) {
                    let what = if (a as usize) < N_PAIRS {
                        let (l, r) = unpair(a);
                        format!("{} / {}", describe(p.kind, l), describe(p.kind, r))
                    } else {
                        format!("out of 0..{}", N_PAIRS)
                    };
                    return Err(format!("act: game {} seat {}: pair {} ({}) not legal for {:?}", g, p.seat, a, what, p.kind));
                }
            } else if (a as usize) >= N_ACTIONS || !s.mask[a as usize] {
                let p = s.pending;
                return Err(format!("act: game {} seat {} position {}: action {} ({}) not legal for {:?}", g, p.seat, p.pos, a, describe(p.kind, a), p.kind));
            }
        }
        self.decisions += n as u64;
        let threads = self.threads();
        if threads == 1 || n < 32 {
            let mut cx = DCtx { cfg: &self.cfg, pool: &self.pool, c: &mut self.counters };
            for g in 0..n {
                let s = &mut self.slots[g];
                self.results[g] = if per_seat { s.act_pair(&mut cx, actions[g]) } else { s.act(&mut cx, actions[g]) }.unwrap_or_default();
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
                        rs[i] = if per_seat { ss[i].act_pair(&mut cx, actions[a + i]) } else { ss[i].act(&mut cx, actions[a + i]) }.unwrap_or_default();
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
        if let Some(g) = self.slots.iter().position(|s| s.stuck) {
            return Err(format!("act: game {} is stuck: {} games in a row ended before any decision was asked", g, MAX_UNASKED_RUN));
        }
        Ok(())
    }

    /// The action built-in player `names[which(g, seat)]` takes at every game's pending decision,
    /// its source seeded `mix(mix(seed, g), decision)`; in per-seat mode the pair it gives the
    /// pending seat (`builtin_pair`). The same for any thread count.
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
                if s.per_seat() {
                    builtin_pair(p.as_mut(), g, s, seed)
                } else {
                    builtin_action(p.as_mut(), g, s, seed)
                }
            },
        );
        Ok(())
    }

    /// `players_actions` with one player for every game.
    pub fn builtin_actions(&self, name: &str, seed: u64, out: &mut [u16]) -> Result<(), String> {
        self.players_actions(&[name], |_, _| 0, seed, out)
    }
}

/// Per-seat mode: the pair player `p` gives game `g`'s pending seat, its left then its right
/// position asked as single decisions, one source seeded `mix(mix(mix(seed, g), draw_episode),
/// decision)` for both. A position with one legal action (no Pokémon, locked, recharging, a forced
/// replace) takes it without asking the player. An answer outside its mask is the lowest legal one.
pub fn builtin_pair(p: &mut dyn DoublesPlayer, g: usize, s: &DSlot, seed: u64) -> u16 {
    let seat = s.pending.seat as usize;
    let kind = s.pending.kind;
    let t = &s.truth[seat];
    let pm = layout::pair_mask(t);
    let mut rng = Rng::new(mix(mix(mix(seed, g as u64), s.draw_episode), s.decision));
    let forced = |po: &PosOptions| po.struggle || po.forced.is_some();
    // one position's answer from its mask, the player asked only when it has a choice
    let mut half = |d: &Decision, rng: &mut Rng| -> u16 {
        let first = d.first_legal().unwrap_or(0);
        if d.legal().nth(1).is_none() {
            return first;
        }
        let a = p.choose(&s.views[seat], d, rng);
        if (a as usize) < N_TURN && d.mask[a as usize] {
            a
        } else {
            first
        }
    };
    let mut lm = [false; N_ACTIONS];
    for l in 0..N_TURN {
        lm[l] = pm[l * N_TURN..(l + 1) * N_TURN].iter().any(|x| *x);
    }
    let l = half(&Decision { kind, pos: 0, mask: &lm, partner: None, forced: forced(&t.pos[0]) }, &mut rng);
    let mut rm = [false; N_ACTIONS];
    rm[..N_TURN].copy_from_slice(&pm[l as usize * N_TURN..(l as usize + 1) * N_TURN]);
    let partner = match (kind, layout::pos_choice(&t.pos[0], l)) {
        (DKind::Turn, Some(c)) => Some(s.told_action(seat, 0, c)),
        _ => None,
    };
    let r = half(&Decision { kind, pos: 1, mask: &rm, partner, forced: forced(&t.pos[1]) }, &mut rng);
    pair(l, r)
}

/// The action player `p` takes at game `g`'s pending decision (the first legal one if it answers
/// outside the mask).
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

    fn seat_cfg(games: usize, seed: u64) -> DConfig {
        DConfig { games, seed, max_steps: 300, stop_on_unimplemented: true }
    }

    /// A pair's engine choices under a side's true options.
    fn decode_pair(t: &DSideOptions, p: u16) -> [PosChoice; 2] {
        let (l, r) = unpair(p);
        [layout::pos_choice(&t.pos[0], l).unwrap(), layout::pos_choice(&t.pos[1], r).unwrap()]
    }

    /// Every one of the 2,025 pairs of the pending seat against the engine: inside the mask
    /// accepted, outside refused unless it names the same choices as a pair inside (a Struggle or
    /// forced position).
    fn check_against_engine(s: &DSlot, m: &[bool; N_PAIRS]) -> u64 {
        let seat = s.pending.seat as usize;
        let t = &s.truth[seat];
        let inside: Vec<[PosChoice; 2]> = (0..N_PAIRS as u16).filter(|&p| m[p as usize]).map(|p| decode_pair(t, p)).collect();
        let mut aliases = 0;
        for p in 0..N_PAIRS as u16 {
            let cs = decode_pair(t, p);
            let ok = s.state.accepts_doubles(seat, Some(&cs)).is_ok();
            if m[p as usize] {
                assert!(ok, "pair {:?} in the mask refused: {:?}", unpair(p), s.state.accepts_doubles(seat, Some(&cs)));
            } else if ok {
                let (l, r) = unpair(p);
                let twin = (0..N_PAIRS as u16).filter(|&q| m[q as usize]).find(|&q| decode_pair(t, q) == cs).expect("an accepted pair outside the mask");
                let (tl, tr) = unpair(twin);
                let forced = |k: usize| t.pos[k].struggle || t.pos[k].forced.is_some();
                assert!((l == tl || forced(0)) && (r == tr || forced(1)), "pair {:?} outside the mask accepted", unpair(p));
                aliases += 1;
            }
        }
        assert!(!inside.is_empty());
        assert!(s.state.accepts_doubles(seat, None).is_err());
        let other = 1 - seat;
        if !deciding(s.truth[other].kind) {
            assert!(s.state.accepts_doubles(other, None).is_ok());
        }
        aliases
    }

    /// Random legal pairs in a per-seat environment: a hash of every result and pair, the counters,
    /// and the decisions checked against the engine.
    fn play_seat(threads: usize, games: usize, seed: u64, calls: usize, check: bool) -> (u64, DCounters, u64) {
        let mut env = DoublesEnv::new_per_seat(pool(), seat_cfg(games, seed), ["random", "random"]).unwrap();
        env.set_threads(threads);
        assert!(env.per_seat());
        let mut out = vec![0u16; games];
        let mut masks = vec![0u8; games * N_PAIRS];
        let mut h: u64 = 0;
        let mut checked = 0u64;
        for i in 0..calls {
            env.pair_masks_into(&mut masks).unwrap();
            for g in 0..games {
                let s = env.slot(g);
                assert_ne!(s.pending.kind, DKind::Preview, "a preview pending");
                assert_eq!(s.pending.pos, 0);
                assert!(!s.mask.iter().any(|x| *x));
                let m = env.pair_mask(g);
                assert!(masks[g * N_PAIRS..(g + 1) * N_PAIRS].iter().zip(m.iter()).all(|(a, b)| (*a != 0) == *b));
                let legal: Vec<u16> = (0..N_PAIRS as u16).filter(|&p| m[p as usize]).collect();
                assert!(legal.len() >= 2, "a seat asked with {} pairs", legal.len());
                if check && (i + g) % 8 == 0 {
                    check_against_engine(s, &m);
                    checked += 1;
                }
                let mut rng = Rng::new(mix(mix(seed, i as u64), g as u64));
                out[g] = legal[rng.below(legal.len())];
                h = mix(h, out[g] as u64);
            }
            env.act(&out).unwrap();
            for (g, r) in env.results().iter().enumerate() {
                if r.done {
                    h = mix(h, ((r.winner.map_or(2, |w| w as u64)) << 32) | ((r.turns as u64) << 8) | r.stop.code() as u64);
                    let s = env.slot(g);
                    assert_eq!(s.decision, 0, "the new game's first decision");
                    assert_eq!(s.draw_episode, s.episode);
                    assert!(s.fresh);
                }
            }
        }
        (h, env.counters.clone(), checked)
    }

    #[test]
    fn per_seat_random_pairs_stay_legal_and_threads_agree() {
        let (h1, c1, checked) = play_seat(1, 64, 11, 500, true);
        let (h4, c4, _) = play_seat(4, 64, 11, 500, false);
        let (h7, c7, _) = play_seat(7, 64, 11, 500, false);
        println!("{:?} checked {}", c1, checked);
        assert_eq!(h1, h4);
        assert_eq!(h1, h7);
        for c in [&c4, &c7] {
            assert_eq!((c1.asked, c1.auto, c1.steps, c1.rows, c1.games, c1.truncated, c1.unasked), (c.asked, c.auto, c.steps, c.rows, c.games, c.truncated, c.unasked));
        }
        assert!(c1.asked >= 32_000 && c1.games > 500, "{:?}", c1);
        assert!(checked > 3000);
        assert_eq!(c1.refusals, 0);
        assert_eq!(c1.engine_errors + c1.panics + c1.unimplemented, 0, "{:?}", c1.problems.counts);
    }

    #[test]
    fn per_seat_builtins_answer_inside_the_mask() {
        let games = 48;
        let run = |threads: usize| {
            let mut env = DoublesEnv::new_per_seat(pool(), seat_cfg(games, 5), ["tower", "max_damage"]).unwrap();
            env.set_threads(threads);
            let mut out = vec![0u16; games];
            let mut trace = Vec::new();
            for i in 0..150 {
                env.players_actions(&["tower", "max_damage", "random"], |g, seat| (g + seat as usize) % 3, 9 + i, &mut out).unwrap();
                for g in 0..games {
                    assert!(env.pair_mask(g)[out[g] as usize], "game {} pair {:?}", g, unpair(out[g]));
                }
                trace.extend_from_slice(&out);
                env.act(&out).unwrap();
            }
            (trace, env.counters.games)
        };
        let (t1, g1) = run(1);
        let (t5, g5) = run(5);
        assert_eq!(t1, t5);
        assert_eq!(g1, g5);
        assert!(g1 > 20);
    }

    #[test]
    fn per_seat_restore_plays_on_as_the_original() {
        let games = 8;
        let mut a = DoublesEnv::new_per_seat(pool(), seat_cfg(games, 3), ["random", "random"]).unwrap();
        let mut out = vec![0u16; games];
        for i in 0..5 {
            a.builtin_actions("random", i, &mut out).unwrap();
            a.act(&out).unwrap();
        }
        let save = a.save(2);
        assert!(save.per_seat());
        assert_eq!(save.pair_mask(), a.pair_mask(2));
        let mut b = DoublesEnv::new_per_seat(pool(), seat_cfg(games, 3), ["random", "random"]).unwrap();
        b.restore(2, &save, None).unwrap();
        assert!(b.restore(2, &save, None).unwrap_err().contains("being played"));
        let per_pos = DoublesEnv::new(pool(), seat_cfg(games, 3));
        let mut per_pos_target = DoublesEnv::new(pool(), seat_cfg(games, 3));
        assert!(per_pos_target.restore(0, &save, None).unwrap_err().contains("other settings"));
        assert!(b.restore(3, &per_pos.save(0), None).unwrap_err().contains("other settings"));
        for i in 5..40 {
            a.builtin_actions("random", i, &mut out).unwrap();
            let mut o2 = vec![0u16; games];
            b.builtin_actions("random", i, &mut o2).unwrap();
            assert_eq!(out[2], o2[2]);
            let (sa, sb) = (a.slot(2), b.slot(2));
            assert_eq!(format!("{:?}", (sa.state, sa.views, sa.pending, sa.chosen, sa.decision)), format!("{:?}", (sb.state, sb.views, sb.pending, sb.chosen, sb.decision)));
            a.act(&out).unwrap();
            b.act(&o2).unwrap();
            if a.results()[2].done {
                assert_eq!(a.results()[2].winner, b.results()[2].winner);
                break;
            }
        }
    }

    #[test]
    fn per_seat_constructor_refuses() {
        let e = DoublesEnv::new_per_seat(pool(), seat_cfg(2, 1), ["random", "nobody"]).err().unwrap();
        assert!(e.contains("nobody") && e.contains("tower"), "{}", e);
        let e = DoublesEnv::new_per_seat(pool(), DConfig { max_steps: 0, ..seat_cfg(2, 1) }, ["random", "random"]).err().unwrap();
        assert!(e.contains("max_steps"), "{}", e);
    }
}
