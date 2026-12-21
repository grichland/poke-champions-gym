//! Cells (`docs/doubles-interface.md` section 6.1): copies of per-seat games in which both seats'
//! pairs for the current turn are given and the turn is played, each to its next asked decision or
//! its end (`DoublesEnv::expand`, `DCells::expand`). A cell never restarts. It keeps its origin
//! game's episode, step count and decision numbers, and draws its luck from `cell_seed`. Nothing in
//! the environment or in a parent `DCells` changes.
//!
//! A cell is the origin slot's clone with: `index` the cell number, `keep_end` set, `ended` and
//! `fresh` false, `act_rows` cleared, `rng` reseeded, both seats' `chosen` set from the two pairs
//! and, when seat 0 is pending and seat 1 has a choice, one decision added to `asked_in_game` (seat
//! 1's decision of the turn, answered by its pair), so the cell numbers its decisions as hand play
//! would. It is then played by `drive` from seat 0.

use super::open::{write_open, DOpenBatch};
use super::{chunk_len, describe, layout, unpair, DConfig, DCounters, DCtx, DKind, DSlot, DoublesEnv, MAX_UNASKED_RUN, N_PAIRS};
use crate::pool::{Chunks, Pool, Shards};
use crate::teams::{mix, TeamPool};
use cg_engine::sim::doubles::PosChoice;
use cg_engine::sim::outcome::Seeded;
use cg_engine::sim::state::{MAX_ACTIVE, SIDES};
use cg_engine::sim::Row;
use players::doubles::view::DView;
use std::mem::{size_of, ManuallyDrop, MaybeUninit};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The most memory one `expand` call may give its cells (`cell_bytes` each): 4 GiB.
pub const MAX_EXPAND_BYTES: u64 = 4 << 30;

/// `pending` kind of a finished cell.
pub const KIND_FINISHED: u8 = 255;

/// Rows a cell holds without growing: one turn's.
const ROW_ROOM: usize = 96;

/// Below this many cells the calling thread does all the work.
const MIN_PARALLEL: usize = 32;

/// The luck of every cell of one game: `mix` of the call's `seed` and the game's `slot`, `episode`
/// and `decision` as `observe_open` reports them at the call.
pub fn cell_seed(seed: u64, slot: u64, episode: u64, decision: u64) -> u64 {
    mix(mix(mix(seed, slot), episode), decision)
}

/// Bytes one cell takes: the slot, its boxed open views, room for a turn's rows in `rows` and
/// `act_rows`, and its entries in the child.
pub fn cell_bytes() -> usize {
    size_of::<DSlot>() + size_of::<[DView; SIDES]>() + 2 * ROW_ROOM * size_of::<Row>() + size_of::<(i32, i32, i32)>() + 2
}

/// What a `DCells` needs from where its slots came from (`DoublesEnv::cells_ctx`).
#[derive(Clone)]
pub struct DCellsCtx {
    /// the environment's configuration
    pub cfg: DConfig,
    /// the team pool
    pub pool: Arc<TeamPool>,
    /// the worker pool, if any
    pub workers: Option<Arc<Pool>>,
    /// worker threads the calls use
    pub threads: usize,
}

/// What a `DCells` counted: its plays (finished cells by cause in `games`, `truncated`, `capped`,
/// `panics`, `unimplemented`, `engine_errors`) and the chunks its calls ran on the worker pool.
#[derive(Clone, Debug, Default)]
pub struct DCellsCounters {
    /// the plays' counts
    pub counters: DCounters,
    /// chunks run on the worker pool
    pub chunks: u64,
}

/// Cells of a table (`DoublesEnv::expand`), or games given as slots (`from_slots`).
pub struct DCells {
    slots: Vec<DSlot>,
    origin: Vec<(i32, i32, i32)>,
    done: Vec<u8>,
    winner: Vec<i8>,
    cfg: DConfig,
    pool: Arc<TeamPool>,
    workers: Option<Arc<Pool>>,
    threads: usize,
    counters: DCellsCounters,
    /// wall time of the copy and of the play when `expand` made these cells
    made_in: (Duration, Duration),
}

/// How a call splits `n` items: chunks on the pool, or one piece on this thread.
struct Split<'a> {
    pool: Option<&'a Pool>,
    ch: usize,
    nc: usize,
}

impl<'a> Split<'a> {
    fn new(n: usize, workers: Option<&'a Pool>, threads: usize) -> Split<'a> {
        match workers.filter(|_| threads > 1 && n >= MIN_PARALLEL) {
            Some(p) => {
                let ch = chunk_len(n, p.threads());
                Split { pool: Some(p), ch, nc: n.div_ceil(ch) }
            }
            None => Split { pool: None, ch: n.max(1), nc: (n > 0) as usize },
        }
    }

    /// `f(chunk, a, b)` for every chunk; the chunks it ran on the pool.
    fn run(&self, n: usize, f: &(dyn Fn(usize, usize, usize) + Sync)) -> u64 {
        match self.pool {
            Some(p) => {
                let chunks = Chunks::new(self.nc);
                p.run(&|_| {
                    while let Some(c) = chunks.take() {
                        f(c, c * self.ch, ((c + 1) * self.ch).min(n));
                    }
                });
                self.nc as u64
            }
            None => {
                if n > 0 {
                    f(0, 0, n);
                }
                0
            }
        }
    }
}

/// A pair's engine choices under a seat's true options (as `act_pair` reads them).
fn pair_choices(t: &cg_engine::sim::doubles::DSideOptions, p: u16) -> [Option<PosChoice>; MAX_ACTIVE] {
    let (l, r) = unpair(p);
    [layout::pos_choice(&t.pos[0], l), layout::pos_choice(&t.pos[1], r)]
}

fn legal_count(t: &cg_engine::sim::doubles::DSideOptions) -> usize {
    layout::pair_mask(t).iter().filter(|x| **x).count()
}

/// The problem examples of a child name cells.
fn cell_words(c: &mut DCounters) {
    for ex in c.problems.examples.values_mut() {
        for x in ex.iter_mut() {
            *x = x.replacen(" game ", " cell ", 1);
        }
    }
}

/// What a game of the table needs for its cells.
struct Origin {
    seed: u64,
    add: bool,
}

/// `expand` over `slots` (an environment's games or a child's cells, named `what` in errors).
#[allow(clippy::too_many_arguments)]
fn expand_slots(slots: &[DSlot], ctx: &DCellsCtx, what: &str, pairs0: &[i32], pairs1: &[i32], k0: usize, k1: usize, seed: u64, max_bytes: u64) -> Result<DCells, String> {
    let n = slots.len();
    let args = [("pairs0", pairs0, k0), ("pairs1", pairs1, k1)];
    for (name, p, k) in args {
        if n.checked_mul(k) != Some(p.len()) {
            return Err(format!("expand: {} has {} values, need {} {}s x {}", name, p.len(), n, what, k));
        }
    }
    for (name, p, k) in args {
        if let Some(x) = p.iter().position(|&v| !(-1..N_PAIRS as i32).contains(&v)) {
            return Err(format!("expand: {} {} {} column {}: {} outside -1..{} (-1 pads; a pair is 0..{})", name, what, x / k, x % k, p[x], N_PAIRS - 1, N_PAIRS - 1));
        }
    }
    let row = |k: usize, g: usize| g * k..(g + 1) * k;
    let mut cells: usize = 0;
    let mut origins: Vec<Option<Origin>> = Vec::with_capacity(n);
    for (g, s) in slots.iter().enumerate() {
        let (r0, r1) = (&pairs0[row(k0, g)], &pairs1[row(k1, g)]);
        let n0 = r0.iter().filter(|&&v| v >= 0).count();
        let n1 = r1.iter().filter(|&&v| v >= 0).count();
        if n0 == 0 || n1 == 0 {
            origins.push(None);
            continue;
        }
        if !s.per_seat() {
            return Err(format!("expand: {} {} is not a per-seat game", what, g));
        }
        if s.stuck {
            return Err(format!("expand: {} {} is stuck: {} games in a row ended before any decision was asked", what, g, MAX_UNASKED_RUN));
        }
        if s.ended {
            return Err(format!("expand: {} {} is finished; pass all -1 to skip it", what, g));
        }
        if s.pending.kind != DKind::Turn {
            return Err(format!("expand: {} {} waits on a {:?} of seat {}, not a turn decision; answer it or pass all -1 to skip it", what, g, s.pending.kind, s.pending.seat));
        }
        for (seat, (name, r)) in [("pairs0", r0), ("pairs1", r1)].into_iter().enumerate() {
            for (i, &v) in r.iter().enumerate() {
                if v >= 0 && !layout::pair_legal(&s.truth[seat], v as u16) {
                    let (l, rr) = unpair(v as u16);
                    return Err(format!("expand: {} {} {} column {}: pair {} ({} / {}) not legal for seat {}", name, what, g, i, v, describe(DKind::Turn, l), describe(DKind::Turn, rr), seat));
                }
            }
        }
        cells = n0.checked_mul(n1).and_then(|c| cells.checked_add(c)).ok_or_else(|| format!("expand: the number of cells overflows ({} {}s, K0 {}, K1 {})", n, what, k0, k1))?;
        let add = s.pending.seat == 0 && legal_count(&s.truth[1]) >= 2;
        origins.push(Some(Origin { seed: cell_seed(seed, s.index as u64, s.episode, s.decision), add }));
    }
    let per = cell_bytes() as u64;
    let mb = |b: u128| b / (1 << 20);
    let need = cells as u128 * per as u128;
    if need > max_bytes as u128 {
        return Err(format!("expand: {} cells need about {} MB, the limit is {} MB", cells, mb(need).max(1), mb(max_bytes as u128)));
    }
    let oom = |e: std::collections::TryReserveError| format!("expand: no memory for {} cells (about {} MB): {}", cells, mb(need).max(1), e);
    let mut origin: Vec<(i32, i32, i32)> = Vec::new();
    origin.try_reserve_exact(cells).map_err(oom)?;
    let mut done: Vec<u8> = Vec::new();
    done.try_reserve_exact(cells).map_err(oom)?;
    let mut winner: Vec<i8> = Vec::new();
    winner.try_reserve_exact(cells).map_err(oom)?;
    let mut made: Vec<MaybeUninit<DSlot>> = Vec::new();
    made.try_reserve_exact(cells).map_err(oom)?;
    for (g, o) in origins.iter().enumerate() {
        if o.is_none() {
            continue;
        }
        let (r0, r1) = (&pairs0[row(k0, g)], &pairs1[row(k1, g)]);
        for (i, &a) in r0.iter().enumerate() {
            for (j, &b) in r1.iter().enumerate() {
                if a >= 0 && b >= 0 {
                    origin.push((g as i32, i as i32, j as i32));
                }
            }
        }
    }
    done.resize(cells, 0);
    winner.resize(cells, -1);
    let workers = ctx.workers.as_deref();
    let split = Split::new(cells, workers, ctx.threads);
    let mut chunks = 0;
    // the copy: every cell written once by the chunk that holds it
    let t0 = Instant::now();
    // SAFETY: MaybeUninit needs no initialisation; each element is written below before it is read
    unsafe { made.set_len(cells) };
    {
        let sh = Shards::new(&mut made[..]);
        let (origin, origins) = (&origin, &origins);
        chunks += split.run(cells, &|_, a, b| {
            // each chunk is handed out once: its cells are this worker's alone
            let part = unsafe { sh.part(a, b) };
            for (k, x) in part.iter_mut().enumerate() {
                let (g, i, j) = origin[a + k];
                let (g, i, j) = (g as usize, i as usize, j as usize);
                let o = origins[g].as_ref().expect("a game with cells");
                x.write(make_cell(&slots[g], a + k, o, pairs0[g * k0 + i] as u16, pairs1[g * k1 + j] as u16));
            }
        });
    }
    // every element was written: a panic on the pool would have unwound past here
    let mut slots_out: Vec<DSlot> = unsafe {
        let mut v = ManuallyDrop::new(made);
        Vec::from_raw_parts(v.as_mut_ptr() as *mut DSlot, v.len(), v.capacity())
    };
    let copy = t0.elapsed();
    let t1 = Instant::now();
    let mut counters = DCounters::default();
    chunks += play(&mut slots_out, &mut done, &mut winner, &ctx.cfg, &ctx.pool, &split, &mut counters, None);
    let play_time = t1.elapsed();
    Ok(DCells {
        slots: slots_out,
        origin,
        done,
        winner,
        cfg: ctx.cfg,
        pool: ctx.pool.clone(),
        workers: ctx.workers.clone(),
        threads: ctx.threads,
        counters: DCellsCounters { counters, chunks },
        made_in: (copy, play_time),
    })
}

/// A cell of game `o_slot` (module doc).
fn make_cell(o_slot: &DSlot, index: usize, o: &Origin, p0: u16, p1: u16) -> DSlot {
    let mut c = o_slot.clone();
    c.index = index;
    c.keep_end = true;
    c.ended = false;
    c.fresh = false;
    c.act_rows.clear();
    c.act_rows.reserve(ROW_ROOM);
    c.act_steps = 0;
    c.rows.reserve(ROW_ROOM.saturating_sub(c.rows.len()));
    c.rng = Seeded::new(o.seed);
    if o.add {
        c.asked_in_game += 1;
    }
    c.chosen = [pair_choices(&o_slot.truth[0], p0), pair_choices(&o_slot.truth[1], p1)];
    c
}

/// Plays every cell on, in chunks: from the expand (`acts` None: `drive` from seat 0 with both
/// pairs set) or one `act` (a pair for the pending seat; -1 and finished cells left alone). Counts
/// go to `total` in chunk order; returns the chunks run on the pool.
#[allow(clippy::too_many_arguments)]
fn play(slots: &mut [DSlot], done: &mut [u8], winner: &mut [i8], cfg: &DConfig, pool: &TeamPool, split: &Split, total: &mut DCounters, acts: Option<&[i32]>) -> u64 {
    let n = slots.len();
    let locals: Vec<Mutex<DCounters>> = (0..split.nc).map(|_| Mutex::new(DCounters::default())).collect();
    let (ss, ds, ws) = (Shards::new(slots), Shards::new(done), Shards::new(winner));
    let ran = split.run(n, &|c, a, b| {
        // each chunk is handed out once: its cells are this worker's alone
        let (s, d, w) = unsafe { (ss.part(a, b), ds.part(a, b), ws.part(a, b)) };
        let mut loc = locals[c].lock().unwrap_or_else(|e| e.into_inner());
        let mut cx = DCtx { cfg, pool, c: &mut loc };
        for k in 0..b - a {
            if d[k] != 0 {
                continue;
            }
            let r = match acts {
                None => s[k].drive(&mut cx, 0),
                Some(x) if x[a + k] < 0 => continue,
                Some(x) => s[k].act_pair(&mut cx, x[a + k] as u16),
            };
            if let Some(r) = r {
                d[k] = 1;
                w[k] = r.winner.map_or(-1, |x| x as i8);
            }
        }
    });
    for l in locals {
        let mut l = l.into_inner().unwrap_or_else(|e| e.into_inner());
        cell_words(&mut l);
        total.merge(&l);
    }
    ran
}

impl DoublesEnv {
    /// What a `DCells` built from this environment's slots needs (`DCells::from_slots`).
    pub fn cells_ctx(&self) -> DCellsCtx {
        DCellsCtx { cfg: self.cfg, pool: self.pool.clone(), workers: self.workers.clone(), threads: self.threads() }
    }

    /// Plays a table of pairs (`docs/doubles-interface.md` section 6.1): `pairs0` N x `k0` and
    /// `pairs1` N x `k1` values, row g the candidates of game g's seat 0 and seat 1, -1 padding. A
    /// game whose row is all -1 on either side is skipped. Every other game must wait on a turn
    /// decision of either seat, and every candidate must be legal for its seat; any error is
    /// returned before a cell is made. Each (i, j) of a game with both pairs given is one cell,
    /// numbered by game, i, j. Changes nothing in the environment.
    pub fn expand(&self, pairs0: &[i32], pairs1: &[i32], k0: usize, k1: usize, seed: u64) -> Result<DCells, String> {
        self.expand_limited(pairs0, pairs1, k0, k1, seed, MAX_EXPAND_BYTES)
    }

    /// `expand` with a byte limit of the caller's in place of `MAX_EXPAND_BYTES`.
    pub fn expand_limited(&self, pairs0: &[i32], pairs1: &[i32], k0: usize, k1: usize, seed: u64, max_bytes: u64) -> Result<DCells, String> {
        if !self.per_seat() {
            return Err("expand: a per-position environment has no cells (per_seat=True)".into());
        }
        expand_slots(&self.slots, &self.cells_ctx(), "game", pairs0, pairs1, k0, k1, seed, max_bytes)
    }
}

impl DCells {
    /// Games given as slots, as cells with no origin ((position, -1, -1)): `index` set to the
    /// position, `keep_end` set, `fresh` false, `act_rows` cleared. Refuses a slot that has ended,
    /// is stuck or is not per-seat.
    pub fn from_slots(ctx: DCellsCtx, slots: Vec<DSlot>) -> Result<DCells, String> {
        let mut slots = slots;
        for (k, s) in slots.iter_mut().enumerate() {
            if !s.per_seat() {
                return Err(format!("from_slots: slot {} is not a per-seat game", k));
            }
            if s.ended || s.stuck {
                return Err(format!("from_slots: slot {} has {}", k, if s.ended { "ended" } else { "stuck" }));
            }
            s.index = k;
            s.keep_end = true;
            s.fresh = false;
            s.act_rows.clear();
            s.act_steps = 0;
        }
        let n = slots.len();
        Ok(DCells {
            slots,
            origin: (0..n).map(|k| (k as i32, -1, -1)).collect(),
            done: vec![0; n],
            winner: vec![-1; n],
            cfg: ctx.cfg,
            pool: ctx.pool,
            workers: ctx.workers,
            threads: ctx.threads,
            counters: DCellsCounters::default(),
            made_in: (Duration::ZERO, Duration::ZERO),
        })
    }

    fn ctx(&self) -> DCellsCtx {
        DCellsCtx { cfg: self.cfg, pool: self.pool.clone(), workers: self.workers.clone(), threads: self.threads }
    }

    /// The number of cells.
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    /// Whether there are no cells.
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// The threads the cells' calls use (the environment's at the call that made them).
    pub fn threads(&self) -> usize {
        self.threads
    }

    /// (game, i, j) of every cell: the origin game (a cell number one level up) and the column
    /// numbers in its rows of `pairs0` and `pairs1`, padding counted.
    pub fn origin(&self) -> &[(i32, i32, i32)] {
        &self.origin
    }

    /// 1 for a finished cell; it stays set.
    pub fn done(&self) -> &[u8] {
        &self.done
    }

    /// 0 or 1 for a finished cell with a winner; -1 for a tie, a truncated cell (the step cap
    /// counted from the game's start, or an engine problem), and while `done` is 0.
    pub fn winner(&self) -> &[i8] {
        &self.winner
    }

    /// (seat, kind) of cell `c`: kind 1 turn, 2 replace; (0, 255) for a finished cell.
    pub fn pending(&self, c: usize) -> (u8, u8) {
        if self.done[c] != 0 {
            return (0, KIND_FINISHED);
        }
        let p = self.slots[c].pending;
        (p.seat, p.kind.code())
    }

    /// Cell `c`'s slot.
    pub fn slot(&self, c: usize) -> &DSlot {
        &self.slots[c]
    }

    /// Counts of the plays of `expand` (for these cells) and of `act`, and the chunks run on the
    /// pool.
    pub fn counters(&self) -> &DCellsCounters {
        &self.counters
    }

    /// Wall time of the copy and of the play when `expand` made these cells.
    pub fn made_in(&self) -> (Duration, Duration) {
        self.made_in
    }

    /// Every cell's open observation, as `DoublesEnv::observe_open`. A finished cell gives the
    /// all-zero observation with `kind` 255 and every other entry 0 for either seat, over whatever
    /// `out` held.
    pub fn observe_open(&self, seat: Option<u8>, out: DOpenBatch<'_>, threads: Option<usize>) -> Result<(), String> {
        if let Some(s) = seat.filter(|&s| s > 1) {
            return Err(format!("observe_open: seat {} (0 or 1)", s));
        }
        let n = out.games()?;
        if n != self.len() {
            return Err(format!("observe_open: arrays for {} cells, the child has {}", n, self.len()));
        }
        // what the writer asserts, checked for every cell before any is written: no panic on a
        // worker
        for (c, s) in self.slots.iter().enumerate() {
            let who = seat.unwrap_or(s.pending.seat) as usize;
            s.open_ready(who).map_err(|e| format!("observe_open: cell {}: {}", c, e))?;
        }
        let threads = threads.unwrap_or(self.threads).max(1);
        write_open(&self.slots, seat, out, self.workers.as_deref().filter(|_| threads > 1 && n >= MIN_PARALLEL), threads);
        Ok(())
    }

    /// One entry per cell for its pending seat: -1 leaves a cell as it is, an entry for a finished
    /// cell is ignored, every other must be a legal pair (all checked before any cell moves). Each
    /// cell given a pair runs to its next asked decision or finishes.
    pub fn act(&mut self, actions: &[i32]) -> Result<(), String> {
        let n = self.slots.len();
        if actions.len() != n {
            return Err(format!("act: {} actions for {} cells", actions.len(), n));
        }
        for (c, &a) in actions.iter().enumerate() {
            if a == -1 || self.done[c] != 0 {
                continue;
            }
            let p = self.slots[c].pending;
            if !(0..N_PAIRS as i32).contains(&a) {
                return Err(format!("act: cell {} seat {}: {} outside -1..{} (-1 leaves the cell as it is)", c, p.seat, a, N_PAIRS - 1));
            }
            if !layout::pair_legal(&self.slots[c].truth[p.seat as usize], a as u16) {
                let (l, r) = unpair(a as u16);
                return Err(format!("act: cell {} seat {}: pair {} ({} / {}) not legal for {:?}", c, p.seat, a, describe(p.kind, l), describe(p.kind, r), p.kind));
            }
        }
        let split = Split::new(n, self.workers.as_deref(), self.threads);
        let (cfg, pool) = (self.cfg, self.pool.clone());
        let mut total = DCounters::default();
        let ran = play(&mut self.slots, &mut self.done, &mut self.winner, &cfg, &pool, &split, &mut total, Some(actions));
        self.counters.counters.merge(&total);
        self.counters.chunks += ran;
        Ok(())
    }

    /// `DoublesEnv::expand` one level deeper: this child's cells are the games (`origin.game`
    /// numbers them). A finished cell or one at a replace is skipped with all -1 and refused with
    /// candidates.
    pub fn expand(&self, pairs0: &[i32], pairs1: &[i32], k0: usize, k1: usize, seed: u64) -> Result<DCells, String> {
        self.expand_limited(pairs0, pairs1, k0, k1, seed, MAX_EXPAND_BYTES)
    }

    /// `expand` with a byte limit of the caller's.
    pub fn expand_limited(&self, pairs0: &[i32], pairs1: &[i32], k0: usize, k1: usize, seed: u64, max_bytes: u64) -> Result<DCells, String> {
        expand_slots(&self.slots, &self.ctx(), "cell", pairs0, pairs1, k0, k1, seed, max_bytes)
    }
}
