//! `DoublesEnv` for Python: N doubles games, one pending decision each (seat, kind, position), actions in
//! the doubles layout (`players::doubles::layout`): turn and replace 0..45, preview 0..90, masks of 90.

use crate::{err, guarded, panic_text, read_ints, tensors};
use env::doubles::twin::twin_check;
use env::doubles::{describe, preview_action, preview_picks, DConfig, DKind, DoublesEnv, N_ACTIONS, N_PREVIEW, N_TURN};
use env::teams::{read_file, TeamPool};
use players::doubles::layout::{MEGA0, PASS, SWITCH0, TARGET_LOCS};
use players::doubles::view::{CondSeen, DMon, DSideView, DView, Did, ItemSeen};
use players::doubles::NAMES;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDict};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;

mod snapshot;

#[pyclass(name = "DoublesEnv", module = "champions_gym._cg")]
pub struct PyDoublesEnv {
    env: DoublesEnv,
    acts: Vec<u16>,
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
}

#[pymethods]
impl PyDoublesEnv {
    #[new]
    #[pyo3(signature = (teams, games, seed = 0, threads = 1, max_steps = 1000, strict_teams = false, stop_on_unimplemented = true))]
    fn new(py: Python<'_>, teams: &str, games: usize, seed: u64, threads: usize, max_steps: u32, strict_teams: bool, stop_on_unimplemented: bool) -> PyResult<Self> {
        if games == 0 {
            return Err(err("games must be at least 1"));
        }
        let path = teams.to_string();
        let pool = py.detach(|| guarded(|| TeamPool::read(&read_file(&path)?))).map_err(err)?;
        if strict_teams && !pool.errors.is_empty() {
            return Err(PyValueError::new_err(format!("{}: {}", path, pool.dropped_message())));
        }
        let pool = Arc::new(pool.at_least_two().map_err(err)?);
        let env = py
            .detach(move || {
                guarded(|| {
                    let mut e = DoublesEnv::new(pool, DConfig { games, seed, max_steps, stop_on_unimplemented });
                    e.set_threads(threads);
                    Ok(e)
                })
            })
            .map_err(err)?;
        Ok(PyDoublesEnv { env, acts: vec![0; games], ints: Vec::with_capacity(games), broken: None })
    }

    #[getter]
    fn team_errors(&self) -> Vec<(usize, String)> {
        self.env.pool().errors.clone()
    }

    #[getter]
    fn team_count(&self) -> usize {
        self.env.pool().teams.len()
    }

    #[getter]
    fn team_file_count(&self) -> usize {
        self.env.pool().file_count
    }

    #[getter]
    fn games(&self) -> usize {
        self.env.len()
    }

    fn __len__(&self) -> usize {
        self.env.len()
    }

    #[getter]
    fn threads(&self) -> usize {
        self.env.threads()
    }

    #[setter]
    fn set_threads(&mut self, threads: usize) {
        self.env.set_threads(threads);
    }

    #[getter]
    fn decisions(&self) -> u64 {
        self.env.decisions
    }

    #[getter]
    fn games_done(&self) -> u64 {
        self.env.games_done
    }

    /// (seat uint8[N], kind uint8[N], position uint8[N]); kind 0 preview, 1 turn, 2 replace.
    fn pending<'py>(&self, py: Python<'py>) -> PyResult<(Bound<'py, PyBytes>, Bound<'py, PyBytes>, Bound<'py, PyBytes>)> {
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
        Ok((col(&|g| self.env.pending(g).seat)?, col(&|g| self.env.pending(g).kind.code())?, col(&|g| self.env.pending(g).pos)?))
    }

    /// bool[N, 90] as bytes (a turn or replace uses the first 45).
    fn masks<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        self.check()?;
        PyBytes::new_with(py, self.env.len() * N_ACTIONS, |b| {
            for (g, row) in b.chunks_exact_mut(N_ACTIONS).enumerate() {
                for (x, &m) in row.iter_mut().zip(self.env.mask(g).iter()) {
                    *x = m as u8;
                }
            }
            Ok(())
        })
    }

    /// The legal actions of game g's pending decision.
    fn legal_actions(&self, g: i64) -> PyResult<Vec<usize>> {
        self.check()?;
        let g = self.game_index(g)?;
        Ok((0..N_ACTIONS).filter(|&a| self.env.mask(g)[a]).collect())
    }

    /// One action per game (int32 or int64 buffer of length N). Raises CGError on an illegal one before any
    /// game moves.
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
        for (g, &a) in ints.iter().enumerate() {
            if !(0..N_ACTIONS as i64).contains(&a) {
                let p = self.env.pending(g);
                self.ints = ints;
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
    /// decision)` (seed None: the environment's). Runs without the GIL on the environment's workers.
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
    /// implemented) to (count, examples).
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
    /// game's own source. Only into a slot whose game has not started, from an environment with the same
    /// settings and teams.
    #[pyo3(signature = (slot, game, seed = None))]
    fn restore(&mut self, slot: i64, game: &snapshot::PyDoublesSnapshot, seed: Option<u64>) -> PyResult<()> {
        self.check()?;
        let g = self.game_index(slot)?;
        self.env.restore(g, &game.save, seed).map_err(err)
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
    for (k, v) in [("games", r.games), ("changed", r.changed), ("decisions", r.decisions), ("steps", r.steps), ("shown", r.shown), ("twin_illegal", r.twin_illegal)] {
        d.set_item(k, v)?;
    }
    let m = PyDict::new(py);
    for (k, n) in &r.mismatches.counts {
        m.set_item(k, (*n, r.mismatches.examples.get(k).cloned().unwrap_or_default()))?;
    }
    d.set_item("mismatches", m)?;
    Ok(d)
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyDoublesEnv>()?;
    m.add_class::<snapshot::PyDoublesSnapshot>()?;
    m.add_function(wrap_pyfunction!(py_preview_picks, m)?)?;
    m.add_function(wrap_pyfunction!(py_preview_action, m)?)?;
    m.add_function(wrap_pyfunction!(py_describe, m)?)?;
    m.add_function(wrap_pyfunction!(py_twin_check, m)?)?;
    m.add("DOUBLES_BUILTIN_PLAYERS", NAMES.to_vec())?;
    m.add("DOUBLES_N_ACTIONS", N_ACTIONS)?;
    m.add("DOUBLES_N_TURN_ACTIONS", N_TURN)?;
    m.add("DOUBLES_N_PREVIEW_ACTIONS", N_PREVIEW)?;
    m.add("DOUBLES_MEGA0", MEGA0)?;
    m.add("DOUBLES_SWITCH0", SWITCH0)?;
    m.add("DOUBLES_PASS", PASS)?;
    m.add("DOUBLES_TARGET_LOCS", TARGET_LOCS.to_vec())?;
    Ok(())
}
