//! `DoublesEnv` for Python: N doubles games, one pending decision each (seat, kind, position), actions in
//! the doubles layout (`players::doubles::layout`): turn and replace 0..45, preview 0..90, masks of 90.
//! In per-seat mode (`per_seat=True`) each decision is a seat's pair `left * 45 + right`, 0..2025, and
//! team preview is answered by the environment's pickers (docs/doubles-interface.md).

use crate::{err, guarded, panic_text, read_ints, ruleset_arg, tensors};
use env::ruleset::{GameType, DEFAULT_DOUBLES};
use env::doubles::twin::twin_check;
use env::doubles::{describe, pair, preview_action, preview_picks, unpair, DConfig, DKind, DoublesEnv, N_ACTIONS, N_PAIRS, N_PREVIEW, N_TURN};
use env::teams::{read_file, TeamPool};
use players::doubles::layout::{MEGA0, PASS, SWITCH0, TARGET_LOCS};
use players::doubles::view::{CondSeen, DMon, DSideView, DView, Did, ItemSeen};
use players::doubles::NAMES;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDict, PyString, PyTuple};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;

/// `DoublesCells`: the outcome table of `DoublesEnv.expand`.
mod cells;
/// `DoublesSnapshot`: a copy of one doubles game for `restore`.
mod snapshot;
/// The doubles interface versions and their checks.
pub(crate) mod versions;

/// The batched doubles environment: N games, one pending decision each, exposed to Python as
/// `DoublesEnv`.
#[pyclass(name = "DoublesEnv", module = "champions_gym._cg")]
pub struct PyDoublesEnv {
    env: DoublesEnv,
    acts: Vec<u16>,
    /// Set after a panic: the environment's state can no longer be trusted.
    ints: Vec<i64>,
    broken: Option<String>,
}

fn kind_of(code: u8) -> PyResult<DKind> {
    Ok(match code {
        0 => DKind::Preview,
        1 => DKind::Turn,
        2 => DKind::Replace,
        k => return Err(PyValueError::new_err(format!("kind {} (0 preview, 1 turn, 2 replace)", k))),
    })
}

fn status_name(s: cg_engine::sim::data::Status) -> &'static str {
    use cg_engine::sim::data::Status::*;
    match s {
        None => "",
        Brn => "brn",
        Par => "par",
        Slp => "slp",
        Frz => "frz",
        Psn => "psn",
        Tox => "tox",
    }
}

fn cond_dict<'py>(py: Python<'py>, c: &CondSeen) -> PyResult<Bound<'py, PyDict>> {
    let d = PyDict::new(py);
    d.set_item("name", c.c.id())?;
    d.set_item("layers", c.layers)?;
    d.set_item("since", c.since)?;
    Ok(d)
}

fn mon_dict<'py>(py: Python<'py>, r: usize, m: &DMon, own: bool) -> PyResult<Bound<'py, PyDict>> {
    let d = PyDict::new(py);
    d.set_item("roster", r)?;
    d.set_item("species", m.species.id())?;
    d.set_item("form", m.form.id())?;
    d.set_item("brought", m.brought)?;
    d.set_item("slot", m.slot)?;
    d.set_item("position", m.position)?;
    if own {
        d.set_item("hp", m.hp)?;
        d.set_item("maxhp", m.maxhp)?;
        d.set_item("pp", m.pp[..m.nmoves as usize].to_vec())?;
    }
    d.set_item("hp_pct", m.hp_pct)?;
    d.set_item("fainted", m.fainted)?;
    d.set_item("status", status_name(m.status))?;
    d.set_item("types", m.types.iter().filter(|t| t.is_real()).map(|t| t.id()).collect::<Vec<_>>())?;
    d.set_item("stats", m.stats.to_vec())?;
    d.set_item("moves", m.moves().iter().map(|x| x.id()).collect::<Vec<_>>())?;
    match m.item {
        ItemSeen::Unknown => d.set_item("item", py.None())?,
        ItemSeen::Held(i) => d.set_item("item", i.id())?,
        ItemSeen::Gone => d.set_item("item", "")?,
    }
    d.set_item("ability", m.ability.map(|a| a.id()))?;
    d.set_item("mega", m.mega)?;
    d.set_item("boosts", m.boosts.to_vec())?;
    d.set_item("volatiles", m.vols().iter().map(|c| c.id()).collect::<Vec<_>>())?;
    Ok(d)
}

fn did_dict<'py>(py: Python<'py>, x: &Did) -> PyResult<Bound<'py, PyDict>> {
    let d = PyDict::new(py);
    match *x {
        Did::Nothing => d.set_item("kind", "none")?,
        Did::Move { mv, target } => {
            d.set_item("kind", "move")?;
            d.set_item("move", mv.id())?;
            d.set_item("target", target.map(|(s, r)| (if s == 0 { "own" } else { "opp" }, r)))?;
        }
        Did::Switch => d.set_item("kind", "switch")?,
        Did::Cant { mv, .. } => {
            d.set_item("kind", "cant")?;
            d.set_item("move", if mv.is_none() { None } else { Some(mv.id()) })?;
        }
    }
    Ok(d)
}

fn side_dict<'py>(py: Python<'py>, s: &DSideView, own: bool) -> PyResult<Bound<'py, PyDict>> {
    let d = PyDict::new(py);
    let mons: Vec<Bound<'py, PyDict>> = (0..6).map(|r| mon_dict(py, r, &s.mons[r], own)).collect::<PyResult<_>>()?;
    d.set_item("mons", mons)?;
    let conds: Vec<Bound<'py, PyDict>> = s.conds().iter().map(|c| cond_dict(py, c)).collect::<PyResult<_>>()?;
    d.set_item("conditions", conds)?;
    let slot: Vec<Vec<&str>> = s.slot_conds.iter().map(|p| p.iter().filter(|c| !c.is_none()).map(|c| c.id()).collect()).collect();
    d.set_item("slot_conditions", slot)?;
    d.set_item("mega_used", s.mega_used)?;
    let last: Vec<Bound<'py, PyDict>> = s.last.iter().map(|x| did_dict(py, x)).collect::<PyResult<_>>()?;
    d.set_item("last", last)?;
    d.set_item("at", (0..2).map(|p| s.at(p)).collect::<Vec<_>>())?;
    Ok(d)
}

/// A doubles view as a plain dict (for debugging and tests).
pub fn view_dict<'py>(py: Python<'py>, v: &DView) -> PyResult<Bound<'py, PyDict>> {
    let d = PyDict::new(py);
    d.set_item("seat", v.seat)?;
    d.set_item("turn", v.turn)?;
    d.set_item("own", side_dict(py, &v.sides[0], true)?)?;
    d.set_item("opp", side_dict(py, &v.sides[1], false)?)?;
    d.set_item("weather", if v.weather.c.is_none() { None } else { Some(cond_dict(py, &v.weather)?) })?;
    d.set_item("terrain", if v.terrain.c.is_none() { None } else { Some(cond_dict(py, &v.terrain)?) })?;
    let rooms: Vec<Bound<'py, PyDict>> = v.rooms().iter().map(|c| cond_dict(py, c)).collect::<PyResult<_>>()?;
    d.set_item("rooms", rooms)?;
    Ok(d)
}

impl PyDoublesEnv {
    fn check(&self) -> PyResult<()> {
        match &self.broken {
            Some(e) => Err(err(format!("environment unusable after an earlier panic: {}", e))),
            None => Ok(()),
        }
    }
    fn game_index(&self, g: i64) -> PyResult<usize> {
        if g < 0 || g as usize >= self.env.len() {
            return Err(pyo3::exceptions::PyIndexError::new_err(format!("game {} of {}", g, self.env.len())));
        }
        Ok(g as usize)
    }
    /// Raises for a per-position call on a per-seat environment.
    fn per_position_only(&self, what: &str) -> PyResult<()> {
        if self.env.per_seat() {
            return Err(err(format!("{}: per-position mode only, this environment is per-seat (legal pairs: legal_actions; the per-seat observation: observe_open)", what)));
        }
        Ok(())
    }
    /// The largest action plus one `act` takes in this mode.
    fn n_acts(&self) -> usize {
        if self.env.per_seat() {
            N_PAIRS
        } else {
            N_ACTIONS
        }
    }
}

/// The two pickers of a per-seat environment: None ("random" for both), a name for both seats, or a
/// sequence of two names (seat 0, seat 1).
fn picker_names(picker: Option<&Bound<'_, PyAny>>) -> PyResult<[String; 2]> {
    let Some(p) = picker else {
        return Ok(["random".to_string(), "random".to_string()]);
    };
    if let Ok(s) = p.cast::<PyString>() {
        let s = s.to_string();
        return Ok([s.clone(), s]);
    }
    let v: Vec<String> = p.extract().map_err(|_| err("picker: a built-in player's name, or a pair of names (seat 0, seat 1)"))?;
    match <[String; 2]>::try_from(v) {
        Ok(a) => Ok(a),
        Err(v) => Err(err(format!("picker: {} names, need 2 (seat 0, seat 1)", v.len()))),
    }
}

#[pymethods]
impl PyDoublesEnv {
    #[new]
    /// `teams`: a teams.json path. `games`: N, the number of games stepped together. `seed`: the
    /// root of every game's luck. `threads`: worker threads (results do not depend on them).
    /// `max_steps`: steps after which a game is stopped as truncated. `strict_teams`: a team that
    /// cannot be read raises ValueError instead of being dropped. `stop_on_unimplemented`: end a game
    /// as truncated once the engine reports an effect it does not implement. `ruleset`: a built-in
    /// ruleset's name or a ruleset file's path (default: the default doubles ruleset; None: the
    /// teams are only read). `recent`, `since`: the date filter (`teams::DateFilter`). `per_seat`:
    /// one decision per seat, a pair of single actions, with team preview answered by `picker`
    /// (None: "random" for both seats, a name for both, or a pair of names); `picker` is refused in
    /// per-position mode, where team preview is asked.
    #[pyo3(signature = (teams, games, seed = 0, threads = 1, max_steps = 1000, strict_teams = false, stop_on_unimplemented = true, ruleset = Some(DEFAULT_DOUBLES), recent = None, since = None, per_seat = false, picker = None))]
    #[allow(clippy::too_many_arguments)]
    fn new(py: Python<'_>, teams: &str, games: usize, seed: u64, threads: usize, max_steps: u32, strict_teams: bool, stop_on_unimplemented: bool, ruleset: Option<&str>, recent: Option<usize>, since: Option<&str>, per_seat: bool, picker: Option<&Bound<'_, PyAny>>) -> PyResult<Self> {
        if games == 0 {
            return Err(err("games must be at least 1"));
        }
        if !per_seat && picker.is_some() {
            return Err(err("picker: only with per_seat=True (the per-position mode asks team preview)"));
        }
        let pickers = if per_seat { Some(picker_names(picker)?) } else { None };
        let filter = env::teams::DateFilter::new(recent, since).map_err(PyValueError::new_err)?;
        let path = teams.to_string();
        let rs = ruleset_arg(ruleset, Some(GameType::Doubles))?;
        let pool = py.detach(|| guarded(|| TeamPool::read_under(&read_file(&path)?, rs))).map_err(err)?;
        if strict_teams && !pool.errors.is_empty() {
            return Err(PyValueError::new_err(format!("{}: {}", path, pool.dropped_message())));
        }
        let mut pool = pool;
        pool.filter(&filter);
        let pool = Arc::new(pool.at_least_two().map_err(err)?);
        let env = py
            .detach(move || {
                guarded(|| {
                    let cfg = DConfig { games, seed, max_steps, stop_on_unimplemented };
                    let mut e = match &pickers {
                        Some([a, b]) => DoublesEnv::new_per_seat(pool, cfg, [a.as_str(), b.as_str()])?,
                        None => DoublesEnv::new(pool, cfg),
                    };
                    e.set_threads(threads);
                    Ok(e)
                })
            })
            .map_err(err)?;
        Ok(PyDoublesEnv { env, acts: vec![0; games], ints: Vec::with_capacity(games), broken: None })
    }

    /// Per pool index, the team's date (None: undated).
    #[getter]
    fn team_dates(&self) -> Vec<Option<String>> {
        self.env.pool().dates.clone()
    }

    /// Accepted teams the date filter (`recent`, `since`) left out.
    #[getter]
    fn team_filtered(&self) -> usize {
        self.env.pool().filtered
    }

    /// Teams in the file that were not accepted: [(index in the file, reason)].
    #[getter]
    fn team_errors(&self) -> Vec<(usize, String)> {
        self.env.pool().errors.clone()
    }

    /// Teams accepted.
    #[getter]
    fn team_count(&self) -> usize {
        self.env.pool().teams.len()
    }

    /// The ruleset the teams were checked against (None: not checked).
    #[getter]
    fn ruleset(&self) -> Option<String> {
        self.env.pool().ruleset.as_ref().map(|r| r.name.clone())
    }

    /// Accepted teams with a warning of the ruleset check: [(index in the file, warning)].
    #[getter]
    fn team_warnings(&self) -> Vec<(usize, String)> {
        self.env.pool().warnings.clone()
    }

    /// Teams in the file, accepted or not.
    #[getter]
    fn team_file_count(&self) -> usize {
        self.env.pool().file_count
    }

    /// The number of games, N.
    #[getter]
    fn games(&self) -> usize {
        self.env.len()
    }

    /// The number of games, N.
    fn __len__(&self) -> usize {
        self.env.len()
    }

    /// Worker threads used by `act` and the observation calls.
    #[getter]
    fn threads(&self) -> usize {
        self.env.threads()
    }

    /// Sets the worker threads (results do not depend on them).
    #[setter]
    fn set_threads(&mut self, threads: usize) {
        self.env.set_threads(threads);
    }

    /// Decisions taken since creation.
    #[getter]
    fn decisions(&self) -> u64 {
        self.env.decisions
    }

    /// Games finished since creation.
    #[getter]
    fn games_done(&self) -> u64 {
        self.env.games_done
    }

    /// Per-seat mode: one decision per seat, a pair each.
    #[getter]
    fn per_seat(&self) -> bool {
        self.env.per_seat()
    }

    /// (seat uint8[N], kind uint8[N], position uint8[N]); kind 0 preview, 1 turn, 2 replace. Per-seat mode:
    /// (seat uint8[N], kind uint8[N]), kind 1 or 2.
    fn pending<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        self.check()?;
        let n = self.env.len();
        let col = |f: &dyn Fn(usize) -> u8| {
            PyBytes::new_with(py, n, |b| {
                for (g, x) in b.iter_mut().enumerate() {
                    *x = f(g);
                }
                Ok(())
            })
        };
        let seat = col(&|g| self.env.pending(g).seat)?;
        let kind = col(&|g| self.env.pending(g).kind.code())?;
        if self.env.per_seat() {
            return PyTuple::new(py, [seat, kind]);
        }
        PyTuple::new(py, [seat, kind, col(&|g| self.env.pending(g).pos)?])
    }

    /// Per-seat mode: every game's pair mask as bytes, `N * 2025` (game, left, right), 1 legal. Runs
    /// without the GIL on the environment's workers.
    fn pair_masks<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        self.check()?;
        if !self.env.per_seat() {
            return Err(err("pair_masks: per-seat mode only (per_seat=True)"));
        }
        let env = &self.env;
        PyBytes::new_with(py, env.len() * N_PAIRS, |b| py.detach(|| guarded(|| env.pair_masks_into(b))).map_err(err))
    }

    /// bool[N, 90] as bytes (a turn or replace uses the first 45). Per-position mode only.
    fn masks<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        self.check()?;
        self.per_position_only("masks")?;
        PyBytes::new_with(py, self.env.len() * N_ACTIONS, |b| {
            for (g, row) in b.chunks_exact_mut(N_ACTIONS).enumerate() {
                for (x, &m) in row.iter_mut().zip(self.env.mask(g).iter()) {
                    *x = m as u8;
                }
            }
            Ok(())
        })
    }

    /// The legal actions of game g's pending decision (per-seat mode: its legal pairs).
    fn legal_actions(&self, g: i64) -> PyResult<Vec<usize>> {
        self.check()?;
        let g = self.game_index(g)?;
        if self.env.per_seat() {
            let m = self.env.pair_mask(g);
            return Ok((0..N_PAIRS).filter(|&p| m[p]).collect());
        }
        Ok((0..N_ACTIONS).filter(|&a| self.env.mask(g)[a]).collect())
    }

    /// One action per game (int32 or int64 buffer of length N; per-seat mode: a pair each). Raises CGError
    /// on an illegal one before any game moves.
    fn act(&mut self, py: Python<'_>, actions: &Bound<'_, PyAny>) -> PyResult<()> {
        self.check()?;
        let mut ints = std::mem::take(&mut self.ints);
        read_ints(py, actions, &mut ints)?;
        let n = self.env.len();
        if ints.len() != n {
            let m = format!("act: {} actions for {} games", ints.len(), n);
            self.ints = ints;
            return Err(err(m));
        }
        let top = self.n_acts();
        let per_seat = self.env.per_seat();
        for (g, &a) in ints.iter().enumerate() {
            if !(0..top as i64).contains(&a) {
                let p = self.env.pending(g);
                self.ints = ints;
                if per_seat {
                    return Err(err(format!("act: game {} seat {}: action {} outside 0..{}", g, p.seat, a, top)));
                }
                return Err(err(format!("act: game {} seat {} position {}: action {} outside 0..{}", g, p.seat, p.pos, a, N_ACTIONS)));
            }
            self.acts[g] = a as u16;
        }
        self.ints = ints;
        let env = &mut self.env;
        let acts = &self.acts;
        let r = py.detach(|| match catch_unwind(AssertUnwindSafe(|| env.act(acts))) {
            Ok(r) => r.map_err(|e| (e, false)),
            Err(p) => Err((format!("panic: {}", panic_text(p)), true)),
        });
        match r {
            Ok(()) => Ok(()),
            Err((e, panicked)) => {
                if panicked {
                    self.broken = Some(e.clone());
                }
                Err(err(e))
            }
        }
    }

    /// Games that ended in the last act: (done uint8[N], winner int8[N] (-1 tie or truncated), turns
    /// uint16[N], truncated uint8[N], episode uint64[N], stop uint8[N]), little-endian bytes. stop: 0 none,
    /// 1 step cap, 2 engine panic, 3 effect not implemented, 4 engine error.
    #[allow(clippy::type_complexity)]
    fn results<'py>(&self, py: Python<'py>) -> PyResult<(Bound<'py, PyBytes>, Bound<'py, PyBytes>, Bound<'py, PyBytes>, Bound<'py, PyBytes>, Bound<'py, PyBytes>, Bound<'py, PyBytes>)> {
        self.check()?;
        let r = self.env.results();
        let n = r.len();
        let col = |size: usize, f: &dyn Fn(&env::doubles::DResult, &mut [u8])| {
            PyBytes::new_with(py, n * size, |b| {
                for (x, r) in b.chunks_exact_mut(size).zip(r) {
                    f(r, x);
                }
                Ok(())
            })
        };
        Ok((
            col(1, &|r, x| x[0] = r.done as u8)?,
            col(1, &|r, x| x[0] = r.winner.map_or(-1i8, |w| w as i8) as u8)?,
            col(2, &|r, x| x.copy_from_slice(&r.turns.to_le_bytes()))?,
            col(1, &|r, x| x[0] = r.truncated as u8)?,
            col(8, &|r, x| x.copy_from_slice(&r.episode.to_le_bytes()))?,
            col(1, &|r, x| x[0] = r.stop.code())?,
        ))
    }

    /// Pool indices of each game's two teams: uint32[N, 2] as bytes.
    fn team_ids<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        self.check()?;
        PyBytes::new_with(py, self.env.len() * 8, |b| {
            for (g, x) in b.chunks_exact_mut(8).enumerate() {
                let t = self.env.slot(g).team_ids;
                x[..4].copy_from_slice(&(t[0] as u32).to_le_bytes());
                x[4..].copy_from_slice(&(t[1] as u32).to_le_bytes());
            }
            Ok(())
        })
    }

    /// Writes into `out` (writable C-contiguous int32 or int64, length N) the action built-in doubles player
    /// `name` takes at every game's pending decision, its source seeded `mix_seed(mix_seed(seed, g),
    /// decision)` (seed None: the environment's). Per-seat mode: the pending seat's pair, seeded by game,
    /// the episode the game was drawn as and decision. Runs without the GIL on the environment's workers.
    #[pyo3(signature = (name, out, seed = None))]
    fn builtin_into(&self, py: Python<'_>, name: &str, out: &Bound<'_, PyAny>, seed: Option<u64>) -> PyResult<()> {
        self.check()?;
        let n = self.env.len();
        let seed = seed.unwrap_or(self.env.config().seed);
        let mut tmp = vec![0u16; n];
        let env = &self.env;
        py.detach(|| guarded(|| env.builtin_actions(name, seed, &mut tmp))).map_err(err)?;
        if let Ok(b) = tensors::writable::<i32>(out, "out", n) {
            // held by `b` for this call
            let o = unsafe { tensors::slice_mut(&b) };
            for (x, &y) in o.iter_mut().zip(&tmp) {
                *x = y as i32;
            }
            return Ok(());
        }
        let b = tensors::writable::<i64>(out, "out", n)?;
        let o = unsafe { tensors::slice_mut(&b) };
        for (x, &y) in o.iter_mut().zip(&tmp) {
            *x = y as i64;
        }
        Ok(())
    }

    /// What `seat` of game g knows (default: the pending seat), as a dict.
    #[pyo3(signature = (g, seat = None))]
    fn view<'py>(&self, py: Python<'py>, g: i64, seat: Option<u8>) -> PyResult<Bound<'py, PyDict>> {
        self.check()?;
        let g = self.game_index(g)?;
        let seat = seat.unwrap_or(self.env.pending(g).seat);
        if seat > 1 {
            return Err(err("seat is 0 or 1"));
        }
        view_dict(py, self.env.view(g, seat as usize))
    }

    /// Counts since creation, as a dict; `problems` maps each engine problem (panic, error, effect not
    /// implemented) to (count, examples). Per-seat mode adds `unasked`: games that ended before any
    /// decision was asked (also in `games`).
    fn counters<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let c = &self.env.counters;
        let d = PyDict::new(py);
        for (k, v) in [
            ("asked", c.asked),
            ("auto", c.auto),
            ("refusals", c.refusals),
            ("steps", c.steps),
            ("rows", c.rows),
            ("games", c.games),
            ("truncated", c.truncated),
            ("capped", c.capped),
            ("panics", c.panics),
            ("unimplemented", c.unimplemented),
            ("engine_errors", c.engine_errors),
        ] {
            d.set_item(k, v)?;
        }
        if self.env.per_seat() {
            d.set_item("unasked", c.unasked)?;
        }
        let p = PyDict::new(py);
        for (k, n) in &c.problems.counts {
            p.set_item(k, (*n, c.problems.examples.get(k).cloned().unwrap_or_default()))?;
        }
        d.set_item("problems", p)?;
        Ok(d)
    }

    /// An exact copy of game g at its pending decision (any kind): restored with its own source it plays
    /// on as game g would.
    fn snapshot(&self, g: i64) -> PyResult<snapshot::PyDoublesSnapshot> {
        self.check()?;
        Ok(snapshot::PyDoublesSnapshot::new(self.env.save(self.game_index(g)?)))
    }

    /// A copy of game g with its own luck from `seed` on.
    fn fork(&self, g: i64, seed: u64) -> PyResult<snapshot::PyDoublesSnapshot> {
        self.check()?;
        Ok(snapshot::PyDoublesSnapshot::new(self.env.fork(self.game_index(g)?, seed)))
    }

    /// Puts a copy of `game` into slot `slot`, waiting on its pending decision; `seed` None keeps the
    /// game's own source. Only into a slot whose game has not started (per-seat mode: not acted on since
    /// it started), from an environment with the same settings, mode and teams.
    #[pyo3(signature = (slot, game, seed = None))]
    fn restore(&mut self, slot: i64, game: &snapshot::PyDoublesSnapshot, seed: Option<u64>) -> PyResult<()> {
        self.check()?;
        let g = self.game_index(slot)?;
        self.env.restore(g, &game.save, seed).map_err(err)
    }

    /// Every game's observation for its pending seat (contracts/MODEL-DOUBLES.md), written into sixteen
    /// writable C-contiguous buffers: the twelve arrays of `doubles_obs_spec()` with a leading N, then
    /// seat u8[N], kind u8[N], position u8[N], decision i64[N]. Runs without the GIL on the environment's
    /// workers (`threads` None: all of them); the same for any thread count. Per-position mode only.
    #[pyo3(signature = (rows, row_ids, field, positions, pos_rows, last, last_ids, context, context_ids, actions, action_ids, mask, seat, kind, pos, decision, threads = None))]
    #[allow(clippy::too_many_arguments)]
    fn observe_into(
        &self,
        py: Python<'_>,
        rows: &Bound<'_, PyAny>,
        row_ids: &Bound<'_, PyAny>,
        field: &Bound<'_, PyAny>,
        positions: &Bound<'_, PyAny>,
        pos_rows: &Bound<'_, PyAny>,
        last: &Bound<'_, PyAny>,
        last_ids: &Bound<'_, PyAny>,
        context: &Bound<'_, PyAny>,
        context_ids: &Bound<'_, PyAny>,
        actions: &Bound<'_, PyAny>,
        action_ids: &Bound<'_, PyAny>,
        mask: &Bound<'_, PyAny>,
        seat: &Bound<'_, PyAny>,
        kind: &Bound<'_, PyAny>,
        pos: &Bound<'_, PyAny>,
        decision: &Bound<'_, PyAny>,
        threads: Option<usize>,
    ) -> PyResult<()> {
        self.check()?;
        self.per_position_only("observe")?;
        let bufs = obs_bufs::DBufs::get(self.env.len(), [rows, row_ids, field, positions, pos_rows, last, last_ids, context, context_ids, actions, action_ids, mask, seat, kind, pos, decision])?;
        // the buffers stay held by `bufs` for the whole call and were checked disjoint
        let out = unsafe { bufs.out() };
        let env = &self.env;
        py.detach(move || guarded(|| env.observe_batch(out, threads))).map_err(err)
    }

    /// Per-seat mode: every game's open observation (contracts/MODEL-DOUBLES-OPEN.md) for its pending seat
    /// (`of_seat` None) or for seat `of_seat` in every game, written into nineteen writable C-contiguous
    /// buffers: the eleven arrays of `doubles_open_spec()` with a leading N, then seat u8[N], kind u8[N],
    /// slot i32[N], episode u64[N], decision i64[N], turn u16[N], pending u8[N], has_decision u8[N]. Runs
    /// without the GIL on the environment's workers (`threads` None: all of them); the same for any thread
    /// count; changes nothing in the environment. Ended games restart here, so kind is 1 or 2 (255 is a
    /// finished cell of `DoublesCells`, or a game kept after its end in Rust tools). After an error the
    /// contents of the buffers are undefined.
    #[pyo3(signature = (rows, row_ids, field, positions, pos_rows, last, last_ids, context, actions, action_ids, pair_mask, seat, kind, slot, episode, decision, turn, pending, has_decision, of_seat = None, threads = None))]
    #[allow(clippy::too_many_arguments)]
    fn observe_open_into(
        &self,
        py: Python<'_>,
        rows: &Bound<'_, PyAny>,
        row_ids: &Bound<'_, PyAny>,
        field: &Bound<'_, PyAny>,
        positions: &Bound<'_, PyAny>,
        pos_rows: &Bound<'_, PyAny>,
        last: &Bound<'_, PyAny>,
        last_ids: &Bound<'_, PyAny>,
        context: &Bound<'_, PyAny>,
        actions: &Bound<'_, PyAny>,
        action_ids: &Bound<'_, PyAny>,
        pair_mask: &Bound<'_, PyAny>,
        seat: &Bound<'_, PyAny>,
        kind: &Bound<'_, PyAny>,
        slot: &Bound<'_, PyAny>,
        episode: &Bound<'_, PyAny>,
        decision: &Bound<'_, PyAny>,
        turn: &Bound<'_, PyAny>,
        pending: &Bound<'_, PyAny>,
        has_decision: &Bound<'_, PyAny>,
        of_seat: Option<u8>,
        threads: Option<usize>,
    ) -> PyResult<()> {
        self.check()?;
        if !self.env.per_seat() {
            return Err(err("observe_open: a per-position environment has no open observation (per_seat=True; per-position mode: observe)"));
        }
        let a = [rows, row_ids, field, positions, pos_rows, last, last_ids, context, actions, action_ids, pair_mask, seat, kind, slot, episode, decision, turn, pending, has_decision];
        let bufs = obs_bufs::OpenBufs::get(self.env.len(), a)?;
        // the buffers stay held by `bufs` for the whole call and were checked disjoint
        let out = unsafe { bufs.out() };
        let env = &self.env;
        py.detach(move || guarded(|| env.observe_open(of_seat, out, threads))).map_err(err)
    }

    /// Per-seat mode: plays a table of pairs (interface D2 section 6.1): `pairs0` int32 [N, K0] and `pairs1`
    /// int32 [N, K1] (C-contiguous, read as given), each game's candidate pairs for seat 0 and seat 1, -1
    /// padding. Returns the `DoublesCells` of every (i, j) of every game not skipped; changes nothing in the
    /// environment. Runs without the GIL on the environment's workers.
    fn expand(&self, py: Python<'_>, pairs0: &Bound<'_, PyAny>, pairs1: &Bound<'_, PyAny>, seed: u64) -> PyResult<cells::PyDoublesCells> {
        self.check()?;
        if !self.env.per_seat() {
            return Err(err("expand: a per-position environment has no cells (per_seat=True)"));
        }
        let n = self.env.len();
        let (a, b) = (cells::Pairs::get(pairs0, "pairs0", n)?, cells::Pairs::get(pairs1, "pairs1", n)?);
        // held by `a` and `b` for the call
        let (v0, v1) = unsafe { (a.values(), b.values()) };
        let env = &self.env;
        let child = py.detach(|| guarded(|| env.expand(v0, v1, a.k, b.k, seed))).map_err(err)?;
        Ok(cells::PyDoublesCells::new(child))
    }

    /// `act`, returning per game the decision id the action answered (int64[N]) and whether the game
    /// refused it (uint8[N]; the seat is asked again from its left position; always 0 in per-seat mode), as
    /// bytes.
    fn act_labelled<'py>(&mut self, py: Python<'py>, actions: &Bound<'_, PyAny>) -> PyResult<(Bound<'py, PyBytes>, Bound<'py, PyBytes>)> {
        self.check()?;
        let mut ints = std::mem::take(&mut self.ints);
        read_ints(py, actions, &mut ints)?;
        let n = self.env.len();
        let top = self.n_acts();
        let bad = if ints.len() != n {
            Some(format!("act: {} actions for {} games", ints.len(), n))
        } else {
            ints.iter().position(|a| !(0..top as i64).contains(a)).map(|g| format!("act: game {}: action {} outside 0..{}", g, ints[g], top))
        };
        if let Some(m) = bad {
            self.ints = ints;
            return Err(err(m));
        }
        for (g, &a) in ints.iter().enumerate() {
            self.acts[g] = a as u16;
        }
        self.ints = ints;
        let mut labels = vec![env::doubles::observe::DLabel::default(); n];
        let env = &mut self.env;
        let acts = &self.acts;
        let r = py.detach(|| match catch_unwind(AssertUnwindSafe(|| env.act_labelled(acts, &mut labels))) {
            Ok(r) => r.map_err(|e| (e, false)),
            Err(p) => Err((format!("panic: {}", panic_text(p)), true)),
        });
        if let Err((e, panicked)) = r {
            if panicked {
                self.broken = Some(e.clone());
            }
            return Err(err(e));
        }
        let d = PyBytes::new_with(py, n * 8, |b| {
            for (x, l) in b.chunks_exact_mut(8).zip(&labels) {
                x.copy_from_slice(&(l.decision as i64).to_le_bytes());
            }
            Ok(())
        })?;
        let f = PyBytes::new_with(py, n, |b| {
            for (x, l) in b.iter_mut().zip(&labels) {
                *x = l.refused as u8;
            }
            Ok(())
        })?;
        Ok((d, f))
    }
}

/// Picks (two leads, then two in the back; roster indices) of a doubles preview action 0..90.
#[pyfunction(name = "doubles_preview_picks")]
fn py_preview_picks(action: i64) -> PyResult<(u8, u8, u8, u8)> {
    let p = (0..N_PREVIEW as i64).contains(&action).then(|| preview_picks(action as u16)).flatten().ok_or_else(|| err(format!("doubles preview action {} outside 0..90", action)))?;
    Ok((p[0], p[1], p[2], p[3]))
}

/// The doubles preview action for picks (two leads, then two in the back; order within each pair free).
#[pyfunction(name = "doubles_preview_action")]
fn py_preview_action(picks: (u8, u8, u8, u8)) -> PyResult<usize> {
    preview_action([picks.0, picks.1, picks.2, picks.3]).map(|a| a as usize).ok_or_else(|| err(format!("picks {:?}: need four distinct roster indices 0..5", picks)))
}

/// The pair of a seat's left and right single actions (0..45 each): `left * 45 + right`.
#[pyfunction(name = "doubles_pair")]
fn py_pair(left: i64, right: i64) -> PyResult<usize> {
    let r = 0..N_TURN as i64;
    if !r.contains(&left) || !r.contains(&right) {
        return Err(err(format!("doubles_pair: left {} and right {} must be in 0..{}", left, right, N_TURN)));
    }
    Ok(pair(left as u16, right as u16) as usize)
}

/// The left and right single actions of a pair 0..2025.
#[pyfunction(name = "doubles_unpair")]
fn py_unpair(p: i64) -> PyResult<(usize, usize)> {
    if !(0..N_PAIRS as i64).contains(&p) {
        return Err(err(format!("doubles_unpair: pair {} outside 0..{}", p, N_PAIRS)));
    }
    let (l, r) = unpair(p as u16);
    Ok((l as usize, r as usize))
}

/// A doubles action as text for a kind (0 preview, 1 turn, 2 replace).
#[pyfunction(name = "doubles_describe_action")]
fn py_describe(kind: u8, action: i64) -> PyResult<String> {
    if !(0..N_ACTIONS as i64).contains(&action) {
        return Err(err(format!("action {} outside 0..{}", action, N_ACTIONS)));
    }
    Ok(describe(kind_of(kind)?, action as u16))
}

/// The hidden-information twin check of the doubles view on `games` games of a teams file: a dict with
/// games, changed, decisions, steps, shown, twin_illegal and mismatches ({kind: (count, examples)}).
#[pyfunction(name = "doubles_twin_check")]
#[pyo3(signature = (teams, games, seed = 0, max_steps = 300))]
fn py_twin_check<'py>(py: Python<'py>, teams: &str, games: usize, seed: u64, max_steps: u32) -> PyResult<Bound<'py, PyDict>> {
    let path = teams.to_string();
    let r = py.detach(|| guarded(|| Ok(twin_check(&TeamPool::from_file(&path)?, games, seed, max_steps)))).map_err(err)?;
    let d = PyDict::new(py);
    for (k, v) in [("games", r.games), ("changed", r.changed), ("special", r.special), ("decisions", r.decisions), ("observations", r.observations), ("steps", r.steps), ("shown", r.shown), ("twin_illegal", r.twin_illegal)] {
        d.set_item(k, v)?;
    }
    let m = PyDict::new(py);
    for (k, n) in &r.mismatches.counts {
        m.set_item(k, (*n, r.mismatches.examples.get(k).cloned().unwrap_or_default()))?;
    }
    d.set_item("mismatches", m)?;
    Ok(d)
}

/// Registers the doubles environment's classes and functions on `_cg`.
pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyDoublesEnv>()?;
    m.add_class::<snapshot::PyDoublesSnapshot>()?;
    m.add_class::<cells::PyDoublesCells>()?;
    m.add_function(wrap_pyfunction!(cells::py_cell_seed, m)?)?;
    m.add_function(wrap_pyfunction!(py_preview_picks, m)?)?;
    m.add_function(wrap_pyfunction!(py_preview_action, m)?)?;
    m.add_function(wrap_pyfunction!(py_describe, m)?)?;
    m.add_function(wrap_pyfunction!(py_pair, m)?)?;
    m.add_function(wrap_pyfunction!(py_unpair, m)?)?;
    m.add_function(wrap_pyfunction!(py_twin_check, m)?)?;
    m.add("DOUBLES_BUILTIN_PLAYERS", NAMES.to_vec())?;
    m.add("DOUBLES_N_ACTIONS", N_ACTIONS)?;
    m.add("DOUBLES_N_TURN_ACTIONS", N_TURN)?;
    m.add("DOUBLES_N_PREVIEW_ACTIONS", N_PREVIEW)?;
    m.add("DOUBLES_MEGA0", MEGA0)?;
    m.add("DOUBLES_SWITCH0", SWITCH0)?;
    m.add("DOUBLES_PASS", PASS)?;
    m.add("DOUBLES_TARGET_LOCS", TARGET_LOCS.to_vec())?;
    obs_bufs::register(m)?;
    Ok(())
}

/// The doubles observation's buffers and layout for Python.
pub(crate) mod obs_bufs {
    use crate::tensors::{disjoint, slice_mut, span, writable};
    use crate::err;
    use env::doubles::observe::DObsBatch;
    use env::doubles::open::DOpenBatch;
    use obs::doubles::layout::{all_tables, ARRAYS, ID_COLS, VOL_NAMES};
    use obs::doubles::open;
    use obs::doubles::LENS;
    use obs::vocab;
    use pyo3::buffer::PyBuffer;
    use pyo3::prelude::*;
    use pyo3::types::PyDict;

    /// The sixteen batch buffers, checked.
    pub struct DBufs {
        f: [PyBuffer<f32>; 6],
        i: [PyBuffer<i32>; 5],
        u: [PyBuffer<u8>; 4],
        decision: PyBuffer<i64>,
    }

    impl DBufs {
        /// Checks the sixteen buffers for `n` games: each writable, C-contiguous, of its dtype and
        /// shape, and none overlapping another.
        pub fn get(n: usize, a: [&Bound<'_, PyAny>; 16]) -> PyResult<DBufs> {
            let name = |k: usize| ARRAYS[k].name;
            let b = DBufs {
                f: [
                    writable(a[0], name(0), n * LENS[0])?,
                    writable(a[2], name(2), n * LENS[2])?,
                    writable(a[3], name(3), n * LENS[3])?,
                    writable(a[5], name(5), n * LENS[5])?,
                    writable(a[7], name(7), n * LENS[7])?,
                    writable(a[9], name(9), n * LENS[9])?,
                ],
                i: [
                    writable(a[1], name(1), n * LENS[1])?,
                    writable(a[4], name(4), n * LENS[4])?,
                    writable(a[6], name(6), n * LENS[6])?,
                    writable(a[8], name(8), n * LENS[8])?,
                    writable(a[10], name(10), n * LENS[10])?,
                ],
                u: [writable(a[11], name(11), n * LENS[11])?, writable(a[12], "seat", n)?, writable(a[13], "kind", n)?, writable(a[14], "pos", n)?],
                decision: writable(a[15], "decision", n)?,
            };
            let mut spans = Vec::with_capacity(16);
            spans.extend(b.f.iter().map(|x| span("a float array", x)));
            spans.extend(b.i.iter().map(|x| span("an int32 array", x)));
            spans.extend(b.u.iter().map(|x| span("a uint8 array", x)));
            spans.push(span("decision", &b.decision));
            disjoint(&spans)?;
            Ok(b)
        }

        /// # Safety
        /// As `slice_mut`: the buffers are held by `self` and were checked disjoint.
        pub unsafe fn out(&self) -> DObsBatch<'_> {
            DObsBatch {
                rows: slice_mut(&self.f[0]),
                row_ids: slice_mut(&self.i[0]),
                field: slice_mut(&self.f[1]),
                positions: slice_mut(&self.f[2]),
                pos_rows: slice_mut(&self.i[1]),
                last: slice_mut(&self.f[3]),
                last_ids: slice_mut(&self.i[2]),
                context: slice_mut(&self.f[4]),
                context_ids: slice_mut(&self.i[3]),
                actions: slice_mut(&self.f[5]),
                action_ids: slice_mut(&self.i[4]),
                mask: slice_mut(&self.u[0]),
                seat: slice_mut(&self.u[1]),
                kind: slice_mut(&self.u[2]),
                pos: slice_mut(&self.u[3]),
                decision: slice_mut(&self.decision),
            }
        }
    }

    /// The doubles observation's layout: arrays (name, shape, dtype, lo, hi, meaning), float columns
    /// (array, name, offset, size, lo, hi, meaning), id columns (array, column, vocabulary, meaning),
    /// vocabulary sizes and the volatile order.
    #[pyfunction]
    fn doubles_obs_spec<'py>(py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let d = PyDict::new(py);
        let arrays: Vec<_> = ARRAYS.iter().map(|a| (a.name, a.shape.to_vec(), a.dtype, a.lo, a.hi, a.what)).collect();
        d.set_item("arrays", arrays)?;
        let mut cols = Vec::new();
        for (name, t) in all_tables() {
            for c in t {
                cols.push((name, c.name, c.offset, c.size, c.lo, c.hi, c.what));
            }
        }
        d.set_item("columns", cols)?;
        d.set_item("id_columns", ID_COLS.to_vec())?;
        d.set_item("vocab", vec![("species", vocab::SPECIES_VOCAB), ("moves", vocab::MOVE_VOCAB), ("items", vocab::ITEM_VOCAB), ("abilities", vocab::ABILITY_VOCAB)])?;
        d.set_item("volatiles", VOL_NAMES.to_vec())?;
        d.set_item("markdown", obs::doubles::layout::columns_markdown())?;
        d.set_item("version", obs::doubles::layout::CONTRACT_VERSION)?;
        Ok(d)
    }

    /// The nineteen buffers of an open observation batch, checked.
    pub struct OpenBufs {
        /// rows, field, positions, last, context, actions
        f: [PyBuffer<f32>; 6],
        /// row_ids, pos_rows, last_ids, action_ids, slot
        i: [PyBuffer<i32>; 5],
        /// pair_mask, seat, kind, pending, has_decision
        u: [PyBuffer<u8>; 5],
        episode: PyBuffer<u64>,
        decision: PyBuffer<i64>,
        turn: PyBuffer<u16>,
    }

    impl OpenBufs {
        /// Checks the nineteen buffers for `n` games: each writable, C-contiguous, of its dtype and
        /// shape, and none overlapping another.
        pub fn get(n: usize, a: [&Bound<'_, PyAny>; 19]) -> PyResult<OpenBufs> {
            let name = |k: usize| open::ARRAYS[k].name;
            let len = |k: usize| n * open::LENS[k];
            let b = OpenBufs {
                f: [
                    writable(a[0], name(0), len(0))?,
                    writable(a[2], name(2), len(2))?,
                    writable(a[3], name(3), len(3))?,
                    writable(a[5], name(5), len(5))?,
                    writable(a[7], name(7), len(7))?,
                    writable(a[8], name(8), len(8))?,
                ],
                i: [writable(a[1], name(1), len(1))?, writable(a[4], name(4), len(4))?, writable(a[6], name(6), len(6))?, writable(a[9], name(9), len(9))?, writable(a[13], "slot", n)?],
                u: [writable(a[10], name(10), len(10))?, writable(a[11], "seat", n)?, writable(a[12], "kind", n)?, writable(a[17], "pending", n)?, writable(a[18], "has_decision", n)?],
                episode: writable(a[14], "episode", n)?,
                decision: writable(a[15], "decision", n)?,
                turn: writable(a[16], "turn", n)?,
            };
            let mut spans = Vec::with_capacity(19);
            spans.extend(b.f.iter().zip([0, 2, 3, 5, 7, 8]).map(|(x, k)| span(name(k), x)));
            spans.extend(b.i.iter().zip([name(1), name(4), name(6), name(9), "slot"]).map(|(x, k)| span(k, x)));
            spans.extend(b.u.iter().zip([name(10), "seat", "kind", "pending", "has_decision"]).map(|(x, k)| span(k, x)));
            spans.push(span("episode", &b.episode));
            spans.push(span("decision", &b.decision));
            spans.push(span("turn", &b.turn));
            disjoint(&spans)?;
            Ok(b)
        }

        /// # Safety
        /// As `slice_mut`: the buffers are held by `self` and were checked disjoint.
        pub unsafe fn out(&self) -> DOpenBatch<'_> {
            DOpenBatch {
                rows: slice_mut(&self.f[0]),
                row_ids: slice_mut(&self.i[0]),
                field: slice_mut(&self.f[1]),
                positions: slice_mut(&self.f[2]),
                pos_rows: slice_mut(&self.i[1]),
                last: slice_mut(&self.f[3]),
                last_ids: slice_mut(&self.i[2]),
                context: slice_mut(&self.f[4]),
                actions: slice_mut(&self.f[5]),
                action_ids: slice_mut(&self.i[3]),
                pair_mask: slice_mut(&self.u[0]),
                seat: slice_mut(&self.u[1]),
                kind: slice_mut(&self.u[2]),
                slot: slice_mut(&self.i[4]),
                episode: slice_mut(&self.episode),
                decision: slice_mut(&self.decision),
                turn: slice_mut(&self.turn),
                pending: slice_mut(&self.u[3]),
                has_decision: slice_mut(&self.u[4]),
            }
        }
    }

    /// The open observation's layout (contracts/MODEL-DOUBLES-OPEN.md): interface, arrays and batch entries
    /// (name, shape, dtype, lo, hi, meaning), float columns (array, name, offset, size, lo, hi, meaning), the
    /// columns inside a move slot (`move_slot`: name, offset, size, lo, hi, meaning), id columns (array,
    /// column, vocabulary, meaning), vocabulary sizes, the type and volatile orders, the hash of all of
    /// these, and the contract's generated column list.
    #[pyfunction]
    fn doubles_open_spec<'py>(py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let d = PyDict::new(py);
        d.set_item("interface", open::INTERFACE)?;
        let arrays: Vec<_> = open::ARRAYS.iter().chain(open::ENTRIES.iter()).map(|a| (a.name, a.shape.to_vec(), a.dtype, a.lo, a.hi, a.what)).collect();
        d.set_item("arrays", arrays)?;
        let mut cols = Vec::new();
        for (name, t) in open::all_tables() {
            for c in t {
                cols.push((name, c.name, c.offset, c.size, c.lo, c.hi, c.what));
            }
        }
        d.set_item("columns", cols)?;
        let slot: Vec<_> = open::SLOT_COLS.iter().map(|c| (c.name, c.offset, c.size, c.lo, c.hi, c.what)).collect();
        d.set_item("move_slot", slot)?;
        d.set_item("id_columns", open::ID_COLS.to_vec())?;
        d.set_item("vocab", open::vocab_sizes().to_vec())?;
        let types: Vec<&str> = cg_engine::sim::data::ALL_TYPES[..18].iter().map(|t| t.id()).collect();
        d.set_item("types", types)?;
        d.set_item("volatiles", VOL_NAMES.to_vec())?;
        d.set_item("hash", open::spec_hash())?;
        d.set_item("markdown", open::columns_markdown())?;
        Ok(d)
    }

    /// A readable C-contiguous buffer of `T` (read-only allowed) whose shape is `shape`.
    fn readable<T: pyo3::buffer::Element>(obj: &Bound<'_, PyAny>, name: &str, shape: &[usize]) -> PyResult<PyBuffer<T>> {
        let b = PyBuffer::<T>::get(obj).map_err(|e| err(format!("doubles_open_check: {}: {}", name, e)))?;
        if b.shape() != shape {
            return Err(err(format!("doubles_open_check: {}: shape {:?}, need {:?}", name, b.shape(), shape)));
        }
        if !b.is_c_contiguous() {
            return Err(err(format!("doubles_open_check: {}: buffer is not C-contiguous", name)));
        }
        Ok(b)
    }

    /// The buffer's elements, read while the GIL is held.
    ///
    /// # Safety
    /// The buffer must stay alive and unchanged while the slice is used.
    unsafe fn slice<'a, T: pyo3::buffer::Element>(b: &'a PyBuffer<T>) -> &'a [T] {
        std::slice::from_raw_parts(b.buf_ptr() as *const T, b.item_count())
    }

    /// Checks a batch of open observations against the contract (`obs::doubles::open::check`): the nineteen
    /// buffers of `DoublesOpenObs` (numpy arrays or memoryviews, read-only allowed), their shapes and dtypes
    /// compared with the spec first. Raises CGError naming the first array that fails.
    #[pyfunction]
    #[pyo3(signature = (rows, row_ids, field, positions, pos_rows, last, last_ids, context, actions, action_ids, pair_mask, seat, kind, slot, episode, decision, turn, pending, has_decision))]
    #[allow(clippy::too_many_arguments)]
    fn doubles_open_check(
        rows: &Bound<'_, PyAny>,
        row_ids: &Bound<'_, PyAny>,
        field: &Bound<'_, PyAny>,
        positions: &Bound<'_, PyAny>,
        pos_rows: &Bound<'_, PyAny>,
        last: &Bound<'_, PyAny>,
        last_ids: &Bound<'_, PyAny>,
        context: &Bound<'_, PyAny>,
        actions: &Bound<'_, PyAny>,
        action_ids: &Bound<'_, PyAny>,
        pair_mask: &Bound<'_, PyAny>,
        seat: &Bound<'_, PyAny>,
        kind: &Bound<'_, PyAny>,
        slot: &Bound<'_, PyAny>,
        episode: &Bound<'_, PyAny>,
        decision: &Bound<'_, PyAny>,
        turn: &Bound<'_, PyAny>,
        pending: &Bound<'_, PyAny>,
        has_decision: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let seat_b = PyBuffer::<u8>::get(seat).map_err(|e| err(format!("doubles_open_check: seat: {}", e)))?;
        if seat_b.dimensions() != 1 {
            return Err(err(format!("doubles_open_check: seat: shape {:?}, need [N]", seat_b.shape())));
        }
        let n = seat_b.shape()[0];
        let shape = |k: usize| -> Vec<usize> { std::iter::once(n).chain(open::ARRAYS[k].shape.iter().copied()).collect() };
        let f = [
            readable::<f32>(rows, "rows", &shape(0))?,
            readable::<f32>(field, "field", &shape(2))?,
            readable::<f32>(positions, "positions", &shape(3))?,
            readable::<f32>(last, "last", &shape(5))?,
            readable::<f32>(context, "context", &shape(7))?,
            readable::<f32>(actions, "actions", &shape(8))?,
        ];
        let i = [
            readable::<i32>(row_ids, "row_ids", &shape(1))?,
            readable::<i32>(pos_rows, "pos_rows", &shape(4))?,
            readable::<i32>(last_ids, "last_ids", &shape(6))?,
            readable::<i32>(action_ids, "action_ids", &shape(9))?,
            readable::<i32>(slot, "slot", &[n])?,
        ];
        let u = [
            readable::<u8>(pair_mask, "pair_mask", &shape(10))?,
            readable::<u8>(seat, "seat", &[n])?,
            readable::<u8>(kind, "kind", &[n])?,
            readable::<u8>(pending, "pending", &[n])?,
            readable::<u8>(has_decision, "has_decision", &[n])?,
        ];
        let episode = readable::<u64>(episode, "episode", &[n])?;
        let decision = readable::<i64>(decision, "decision", &[n])?;
        let turn = readable::<u16>(turn, "turn", &[n])?;
        // read with the GIL held; nothing here runs Python code
        let (f, i, u) = unsafe { (f.each_ref().map(|b| slice(b)), i.each_ref().map(|b| slice(b)), u.each_ref().map(|b| slice(b))) };
        let (episode, decision, turn) = unsafe { (slice(&episode), slice(&decision), slice(&turn)) };
        let l = open::LENS;
        for g in 0..n {
            let at = |k: usize| g * l[k]..(g + 1) * l[k];
            let o = open::DOpenRef {
                rows: &f[0][at(0)],
                row_ids: &i[0][at(1)],
                field: &f[1][at(2)],
                positions: &f[2][at(3)],
                pos_rows: &i[1][at(4)],
                last: &f[3][at(5)],
                last_ids: &i[2][at(6)],
                context: &f[4][at(7)],
                actions: &f[5][at(8)],
                action_ids: &i[3][at(9)],
                pair_mask: &u[0][at(10)],
            };
            let e = open::OpenEntries { seat: u[1][g], kind: u[2][g], slot: i[4][g], episode: episode[g], decision: decision[g], turn: turn[g], pending: u[3][g], has_decision: u[4][g] };
            open::check(o, &e).map_err(|m| err(format!("doubles_open_check: observation {}: {}", g, m)))?;
        }
        Ok(())
    }

    /// Registers the doubles observation functions on `_cg`.
    pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
        m.add_function(wrap_pyfunction!(doubles_obs_spec, m)?)?;
        m.add_function(wrap_pyfunction!(doubles_open_spec, m)?)?;
        m.add_function(wrap_pyfunction!(doubles_open_check, m)?)?;
        Ok(())
    }
}
