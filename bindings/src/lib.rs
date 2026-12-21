//! `champions_gym._cg`: the batched environment and per-game trees for Python. Arrays leave as `bytes`
//! (Python wraps them with `numpy.frombuffer` or `memoryview.cast`); actions arrive through the buffer
//! protocol (int32 or int64). Every engine call is guarded: an error or a panic becomes `CGError`.
//!
//! The shared action space of 14 for every turn and replace decision (both players):
//! - 0..4 move slot i; 4..8 move slot i with Mega Evolution; 8..11 switch to team slot (token row) 0..2;
//!   11..14 never legal. A seat with no real choice (locked, charging, recharging, Struggle only) is not
//!   asked.
//! Team preview is not an action: each seat's picker answers it (`BatchEnv(picker=...)`); a "manual" seat's
//! game waits at preview until `BatchEnv.pick` gives its picks.

use battle::ReqKind;
use env::batch::{each_turn_action, preview_action, Slot, N_TURN_ACTIONS};
use env::ruleset::{GameType, Ruleset, DEFAULT_DOUBLES, DEFAULT_SINGLES, EMBEDDED};
use env::teams::{mix, read_file, TeamMode, TeamPool};
use env::{BatchEnv, EnvConfig, Picker, RequestKind, Rule};
use env::builtin::{by_name, NAMES};
use players::{Player, Rng};
use pyo3::buffer::PyBuffer;
use pyo3::create_exception;
use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyBytes;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;

pub(crate) mod doubles;
mod doubles_live;
pub(crate) mod game;
mod live;
mod masks;
mod replays;
mod scorer;
mod tensors;
mod view;

use game::PyGame;

create_exception!(_cg, CGError, PyRuntimeError, "An error from the CG engine or environment.");

/// Turn actions per seat in the environment's internal space.
pub(crate) const N_TURN: usize = N_TURN_ACTIONS;
/// The public action space (`obs::N_ACTIONS`).
pub(crate) const N_ACTIONS: usize = obs::N_ACTIONS;

/// Batch entry `kind`: waiting at team preview.
const KIND_PREVIEW: u8 = 0;
/// Batch entry `kind`: a turn decision.
pub(crate) const KIND_TURN: u8 = 1;
/// Batch entry `kind`: a replace decision.
pub(crate) const KIND_REPLACE: u8 = 2;
/// A seat with no decision (`Game` only).
pub(crate) const KIND_NONE: i8 = -1;

/// Wraps any error as a `CGError`.
pub(crate) fn err(e: impl std::fmt::Display) -> PyErr {
    CGError::new_err(e.to_string())
}

/// The message of a caught panic payload.
pub(crate) fn panic_text(p: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = p.downcast_ref::<&str>() {
        s.to_string()
    } else if let Some(s) = p.downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown panic".into()
    }
}

/// Runs `f`, turning a panic into an error string.
pub(crate) fn guarded<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(r) => r,
        Err(p) => Err(format!("engine panic: {}", panic_text(p))),
    }
}

/// An int buffer (int32 or int64, C-contiguous) as i64 values.
pub(crate) fn read_ints(py: Python<'_>, obj: &Bound<'_, PyAny>, out: &mut Vec<i64>) -> PyResult<()> {
    out.clear();
    if let Ok(b) = PyBuffer::<i32>::get(obj) {
        let s = b.as_slice(py).ok_or_else(|| err("actions: buffer is not C-contiguous"))?;
        out.extend(s.iter().map(|c| c.get() as i64));
        return Ok(());
    }
    if let Ok(b) = PyBuffer::<i64>::get(obj) {
        let s = b.as_slice(py).ok_or_else(|| err("actions: buffer is not C-contiguous"))?;
        out.extend(s.iter().map(|c| c.get()));
        return Ok(());
    }
    Err(err("actions: need a C-contiguous int32 or int64 buffer"))
}

/// The action built-in player `p` takes at game `g`'s pending decision: what `BuiltinPlayer` returns for
/// the same Battle, with the player's source seeded `mix(mix(seed, g), decision)`. -1 for a game waiting
/// at team preview (no action), -2 when nothing is legal.
fn builtin_action(p: &mut dyn Player, g: usize, s: &Slot, seed: u64) -> i32 {
    let seat = s.pending.seat as usize;
    let b = &s.seats.builders[seat].battle;
    let mut rng = Rng::new(mix(mix(seed, g as u64), s.decision));
    match s.pending.kind {
        RequestKind::Preview => -1,
        k => {
            let rk = if k == RequestKind::Replace { ReqKind::Replace } else { ReqKind::Turn };
            let truth = if p.wants_truth() { env::builtin::slot_truth(s, seat) } else { None };
            let a = env::builtin::choose(p, b, truth, rk, &mut rng);
            // outside the request's mask: its first legal action, as BuiltinPlayer does
            let (mut first, mut ok) = (None, false);
            each_turn_action(&s.opts[seat], |x| {
                first.get_or_insert(x);
                ok |= x as usize == a;
            });
            if ok {
                a as i32
            } else {
                first.map_or(-2, |x| x as i32)
            }
        }
    }
}

fn check_name(name: &str) -> Result<(), String> {
    match by_name(name) {
        Some(_) => Ok(()),
        None => Err(env::builtin::unknown_name(name)),
    }
}

/// A picker by name: "random", "manual", "observed" (the team's recorded brings, random picks as the
/// fallback), "observed:NAME" (a built-in player's as the fallback), or a built-in player's name (kept for
/// the process's life).
fn picker_of(name: Option<&str>) -> Result<Picker, String> {
    static NAMES: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
    match name {
        None | Some("random") => Ok(Picker::Random),
        Some("manual") => Ok(Picker::Manual),
        Some("observed") | Some("observed:random") => Ok(Picker::Observed(None)),
        Some(n) if n.starts_with("observed:") => match picker_of(Some(&n["observed:".len()..]))? {
            Picker::Builtin(f) => Ok(Picker::Observed(Some(f))),
            _ => Err(format!("picker {:?}: the fallback after \"observed:\" is \"random\" or a built-in player's name", n)),
        },
        Some(n) => {
            check_name(n)?;
            let mut v = NAMES.lock().unwrap_or_else(|e| e.into_inner());
            let s = match v.iter().find(|x| **x == n) {
                Some(s) => *s,
                None => {
                    let s: &'static str = Box::leak(n.to_string().into_boxed_str());
                    v.push(s);
                    s
                }
            };
            Ok(Picker::Builtin(s))
        }
    }
}

/// The `picker` argument: None, a name for both seats, or a pair (seat 0, seat 1) of names or None.
fn pickers_arg(obj: Option<&Bound<'_, PyAny>>) -> PyResult<[Picker; 2]> {
    let Some(o) = obj.filter(|o| !o.is_none()) else { return Ok([Picker::Random; 2]) };
    if let Ok(s) = o.extract::<String>() {
        let p = picker_of(Some(&s)).map_err(PyValueError::new_err)?;
        return Ok([p, p]);
    }
    let v: Vec<Option<String>> = o.extract().map_err(|_| PyValueError::new_err("picker: None, a name (\"random\", \"manual\" or a built-in player), or a pair of them"))?;
    if v.len() != 2 {
        return Err(PyValueError::new_err(format!("picker: {} entries (one per seat)", v.len())));
    }
    Ok([picker_of(v[0].as_deref()).map_err(PyValueError::new_err)?, picker_of(v[1].as_deref()).map_err(PyValueError::new_err)?])
}

/// The picker's name as `BatchEnv(picker=...)` takes it.
fn picker_name(p: Picker) -> String {
    match p {
        Picker::Random => "random".into(),
        Picker::Manual => "manual".into(),
        Picker::Builtin(n) => n.to_string(),
        Picker::Observed(None) => "observed".into(),
        Picker::Observed(Some(n)) => format!("observed:{}", n),
    }
}

/// A built-in player by name, reading the environment's pool.
fn pool_player(env: &BatchEnv<Rule>, name: &str) -> Box<dyn Player> {
    let mut p = by_name(name).expect("player");
    let pool = env.pool();
    p.use_pool_sets(&pool.teams, &pool.dates, &pool.sets);
    p
}

/// `builtin_action` for every game on the environment's workers.
fn builtin_fill(env: &BatchEnv<Rule>, name: &str, seed: u64, out: &mut [i32]) -> Result<(), String> {
    check_name(name)?;
    env.map_games(out, || pool_player(env, name), |p, g, s| builtin_action(p.as_mut(), g, s, seed));
    match out.iter().position(|&a| a == -2) {
        Some(g) => Err(format!("{}: no legal action at game {}", name, g)),
        None => Ok(()),
    }
}

/// `builtin_action` for the listed games only (`vals[i]` for `games[i]`), each game with player
/// `names[which(g)]`, balanced by game over the workers. Players are made per worker and call, as in
/// `builtin_fill`; a decision depends only on its game, so the answers are the full call's.
fn builtin_some(env: &BatchEnv<Rule>, names: &[&str], which: impl Fn(usize) -> usize + Sync, seed: u64, games: &[usize], vals: &mut [i32]) -> Result<(), String> {
    for n in names {
        check_name(n)?;
    }
    env.map_some_games(games, vals, || -> Vec<Option<Box<dyn Player>>> { (0..names.len()).map(|_| None).collect() }, |ps, g, s| {
        let k = which(g);
        let p = ps[k].get_or_insert_with(|| pool_player(env, names[k]));
        builtin_action(p.as_mut(), g, s, seed)
    });
    let bad = games.iter().zip(vals.iter()).filter(|&(_, &a)| a == -2).map(|(&g, _)| g).min();
    match bad {
        Some(g) => Err(format!("{}: no legal action at game {}", names[which(g)], g)),
        None => Ok(()),
    }
}

/// Game indices from an int buffer: each in 0..n, none twice (ValueError otherwise).
fn read_games(py: Python<'_>, obj: &Bound<'_, PyAny>, n: usize) -> PyResult<Vec<usize>> {
    let mut v = Vec::new();
    // an empty buffer is not readable as a slice
    if obj.len().ok() == Some(0) {
        return Ok(Vec::new());
    }
    read_ints(py, obj, &mut v).map_err(|_| PyValueError::new_err("games: need a C-contiguous int32 or int64 buffer"))?;
    let mut seen = vec![false; n];
    let mut out = Vec::with_capacity(v.len());
    for &g in &v {
        if g < 0 || g as usize >= n {
            return Err(PyValueError::new_err(format!("games: game {} of {}", g, n)));
        }
        if std::mem::replace(&mut seen[g as usize], true) {
            return Err(PyValueError::new_err(format!("games: game {} listed twice", g)));
        }
        out.push(g as usize);
    }
    Ok(out)
}

/// A writable int32 or int64 output of length n.
enum OutInts {
    I32(PyBuffer<i32>),
    I64(PyBuffer<i64>),
}

impl OutInts {
    fn get(out: &Bound<'_, PyAny>, n: usize) -> PyResult<OutInts> {
        match tensors::writable::<i32>(out, "out", n) {
            Ok(b) => Ok(OutInts::I32(b)),
            Err(e) => tensors::writable::<i64>(out, "out", n).map(OutInts::I64).map_err(|_| e),
        }
    }
    /// out[games[i]] = vals[i]; the other entries are left as they are.
    fn scatter(&self, games: &[usize], vals: &[i32]) {
        match self {
            // the buffer is held by `self`
            OutInts::I32(b) => {
                let o = unsafe { tensors::slice_mut(b) };
                for (&g, &a) in games.iter().zip(vals) {
                    o[g] = a;
                }
            }
            OutInts::I64(b) => {
                let o = unsafe { tensors::slice_mut(b) };
                for (&g, &a) in games.iter().zip(vals) {
                    o[g] = a as i64;
                }
            }
        }
    }
}

fn kind_code(k: RequestKind) -> u8 {
    match k {
        RequestKind::Preview => KIND_PREVIEW,
        RequestKind::Turn => KIND_TURN,
        RequestKind::Replace => KIND_REPLACE,
    }
}

fn team_mode(s: &str) -> PyResult<TeamMode> {
    match s {
        "stage3" => Ok(TeamMode::Stage3),
        "real" | "as_given" => Ok(TeamMode::AsGiven),
        _ => Err(err(format!("team_mode: {:?} (real or stage3)", s))),
    }
}

/// The batched environment: N games, strict turn-taking, one pending decision per game.
#[pyclass(name = "BatchEnv", module = "champions_gym._cg")]
struct PyBatchEnv {
    env: BatchEnv<Rule>,
    acts: Vec<u16>,
    ints: Vec<i64>,
    /// The opponent's actions in `act(..., opponent=...)`, for the games in `opp_games`.
    opp: Vec<i32>,
    opp_games: Vec<usize>,
    /// Set after a panic: the environment's state can no longer be trusted.
    broken: Option<String>,
}

impl PyBatchEnv {
    fn check(&self) -> PyResult<()> {
        match &self.broken {
            Some(e) => Err(err(format!("environment unusable after an earlier engine panic: {}", e))),
            None => Ok(()),
        }
    }

    fn game_index(&self, g: i64) -> PyResult<usize> {
        if g < 0 || g as usize >= self.env.len() {
            return Err(pyo3::exceptions::PyIndexError::new_err(format!("game {} of {}", g, self.env.len())));
        }
        Ok(g as usize)
    }

    /// Game `g`; with `save`, it also carries the slot for `restore`.
    fn game_of(&self, g: i64, views: bool, save: bool) -> PyResult<PyGame> {
        self.check()?;
        let g = self.game_index(g)?;
        let s = self.env.slot(g);
        if s.in_preview {
            return Err(err(format!("game {} is in team preview: no game yet", g)));
        }
        let mut x = if views {
            let (game, t) = self.env.tracked(g).expect("not in preview");
            PyGame::new(game, Some(t))
        } else {
            PyGame::new(s.game.clone(), None)
        };
        if save {
            x.save = self.env.save(g).map(Arc::new);
        }
        Ok(x)
    }

    fn fill_masks(&self, out: &mut [u8]) {
        for g in 0..self.env.len() {
            self.env.action_mask(g, &mut out[g * N_ACTIONS..(g + 1) * N_ACTIONS]);
        }
    }
}

#[pymethods]
impl PyBatchEnv {
    /// `teams`: a teams.json path. `games`: N, the number of games stepped together. `seed`: the
    /// root of every game's luck and of the seeded pickers. `team_mode`: "real" (the sets as
    /// written; "as_given" is the same) or "stage3" (No Ability, no item, stage-3 moves).
    /// `max_steps`: steps after which a game is stopped as truncated.
    /// `rule`: "battle" (what each seat may choose comes from its Battle) or "state" (the State's
    /// options). Under both, a seat with no real choice (locked, charging, recharging, Struggle only)
    /// is not asked.
    /// `threads`: worker threads `act` and `observe_into` step the games on (results do not depend
    /// on it).
    /// `strict_teams`: a team that cannot be read raises ValueError instead of being dropped.
    /// `team_weights`: None (uniform), [w] for both seats or [w_agent, w_other], one weight per team
    /// in the file. `agent_seat`: one 0/1 per game, the seat that draws first, from the first
    /// weights (default 0).
    /// `replace_before_rows`: the live order, a replace request before the rows of its turn (False,
    /// the default: after them, so it sees the turn's events).
    /// `ruleset`: None (default: the teams are only read), or a built-in ruleset's name or a ruleset
    /// file's path; teams failing it are not accepted.
    /// `picker`: team preview, per seat: None or "random" (three seeded random picks, from the seed,
    /// the game index and the episode), a built-in player's name (its `teampreview`), "manual" (the
    /// game waits at preview until `pick`), or "observed" / "observed:NAME" (the team's recorded
    /// `brings`, with random or a built-in player's picks as the fallback; `Picker::Observed`); one
    /// value for both seats or a pair (seat 0, seat 1). Random, observed and built-in pickers answer
    /// inside the environment, so their games never wait at preview.
    /// `recent`, `since`: only the N most recent teams by date, or those dated on or after a day
    /// (`teams::DateFilter`; None for both: every accepted team); the others are counted in
    /// `team_filtered`.
    #[new]
    #[pyo3(signature = (teams, games, seed = 0, team_mode = "real", max_steps = 1000, rule = "battle", threads = 1, strict_teams = false, team_weights = None, agent_seat = None, replace_before_rows = false, ruleset = None, picker = None, recent = None, since = None))]
    #[allow(clippy::too_many_arguments)]
    fn new(
        py: Python<'_>,
        teams: &str,
        games: usize,
        seed: u64,
        team_mode: &str,
        max_steps: u32,
        rule: &str,
        threads: usize,
        strict_teams: bool,
        team_weights: Option<Vec<Vec<f64>>>,
        agent_seat: Option<Vec<u8>>,
        replace_before_rows: bool,
        ruleset: Option<&str>,
        picker: Option<&Bound<'_, PyAny>>,
        recent: Option<usize>,
        since: Option<&str>,
    ) -> PyResult<Self> {
        let pickers = pickers_arg(picker)?;
        let filter = env::teams::DateFilter::new(recent, since).map_err(PyValueError::new_err)?;
        if games == 0 {
            return Err(err("games must be at least 1"));
        }
        let agent = agent_seat.unwrap_or_else(|| vec![0; games]);
        if agent.len() != games {
            return Err(PyValueError::new_err(format!("agent_seat: {} seats for {} games", agent.len(), games)));
        }
        if let Some(g) = agent.iter().position(|&x| x > 1) {
            return Err(PyValueError::new_err(format!("agent_seat: game {} has seat {} (0 or 1)", g, agent[g])));
        }
        let mode = self::team_mode(team_mode)?;
        let rule = match rule {
            "battle" => Rule::Battle,
            "state" => Rule::State,
            r => return Err(err(format!("rule: {:?} (battle or state)", r))),
        };
        let path = teams.to_string();
        let rs = ruleset_arg(ruleset, Some(GameType::Singles))?;
        let pool = py.detach(|| guarded(|| TeamPool::read_under(&read_file(&path)?, rs))).map_err(err)?;
        if strict_teams && !pool.errors.is_empty() {
            return Err(PyValueError::new_err(format!("{}: {}", path, pool.dropped_message())));
        }
        let mut pool = pool;
        pool.filter(&filter);
        // an explicit team_weights replaces the file's own weights: those are not checked then
        let mut pool = pool.at_least_two_with(team_weights.is_none()).map_err(err)?;
        match team_weights.as_deref() {
            None => {}
            Some([w]) => pool.set_weights(w, w, true).map_err(PyValueError::new_err)?,
            Some([w0, w1]) => pool.set_weights(w0, w1, false).map_err(PyValueError::new_err)?,
            Some(v) => return Err(PyValueError::new_err(format!("team_weights: {} sequences (one, or two: agent seat, other seat)", v.len()))),
        }
        let pool = Arc::new(pool);
        let env = py
            .detach(move || {
                guarded(|| {
                    let cfg = EnvConfig { games, seed, team_mode: mode, max_steps, replace_before_rows, pickers, ..EnvConfig::default() };
                    let mut env = BatchEnv::with_agent(pool, cfg, rule, agent);
                    env.set_threads(threads);
                    Ok(env)
                })
            })
            .map_err(err)?;
        Ok(PyBatchEnv { env, acts: vec![0; games], ints: Vec::with_capacity(games), opp: Vec::with_capacity(games), opp_games: Vec::with_capacity(games), broken: None })
    }

    /// Teams in the file that were not accepted: [(index in the file, reason)].
    #[getter]
    fn team_errors(&self) -> Vec<(usize, String)> {
        self.env.pool().errors.clone()
    }

    /// Teams accepted (the pool indices of `team_ids` are 0..team_count).
    #[getter]
    fn team_count(&self) -> usize {
        self.env.pool().teams.len()
    }

    /// Per pool index, the team's date (an ISO date or date-time; None: undated).
    #[getter]
    fn team_dates(&self) -> Vec<Option<String>> {
        self.env.pool().dates.clone()
    }

    /// Accepted teams the date filter (`recent`, `since`) left out.
    #[getter]
    fn team_filtered(&self) -> usize {
        self.env.pool().filtered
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

    /// For each pool index, the team's index in the file.
    #[getter]
    fn team_file_index(&self) -> Vec<usize> {
        self.env.pool().file_index.clone()
    }

    /// Each game's agent seat (uint8[N]).
    fn agent_seat<'py>(&self, py: Python<'py>) -> Bound<'py, PyBytes> {
        PyBytes::new(py, self.env.agent_seats())
    }

    /// Writes into `out` (a writable C-contiguous int32 or int64 buffer of length N) the action (0..10) that
    /// built-in player `name` takes at every game's pending decision (-1 for a game waiting at preview). The player's
    /// source for game g's decision d is seeded `mix_seed(mix_seed(seed, g), d)` (seed None: the
    /// environment's seed). Runs without the GIL on the environment's workers. `games` (an int32 or
    /// int64 buffer of distinct game indices, any order): only those games are computed, balanced by
    /// game over the workers, and only their entries of `out` are written, with the full call's answers.
    #[pyo3(signature = (name, out, seed = None, games = None))]
    fn builtin_into(&self, py: Python<'_>, name: &str, out: &Bound<'_, PyAny>, seed: Option<u64>, games: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        self.check()?;
        let n = self.env.len();
        let seed = seed.unwrap_or(self.env.config().seed);
        let env = &self.env;
        if let Some(gs) = games {
            check_name(name).map_err(err)?;
            let gs = read_games(py, gs, n)?;
            let o = OutInts::get(out, n)?;
            let mut vals = vec![0i32; gs.len()];
            py.detach(|| guarded(|| builtin_some(env, &[name], |_| 0, seed, &gs, &mut vals))).map_err(err)?;
            o.scatter(&gs, &vals);
            return Ok(());
        }
        let e32 = match tensors::writable::<i32>(out, "out", n) {
            Ok(b) => {
                // held by `b` for the whole call
                let o = unsafe { tensors::slice_mut(&b) };
                return py.detach(|| guarded(|| builtin_fill(env, name, seed, o))).map_err(err);
            }
            Err(e) => e,
        };
        let Ok(b) = tensors::writable::<i64>(out, "out", n) else { return Err(e32) };
        let mut tmp = vec![0i32; n];
        py.detach(|| guarded(|| builtin_fill(env, name, seed, &mut tmp))).map_err(err)?;
        let o = unsafe { tensors::slice_mut(&b) };
        for (x, y) in o.iter_mut().zip(&tmp) {
            *x = *y as i64;
        }
        Ok(())
    }

    /// Several built-in players in one pass: game g takes player `names[player[g]]` (`player`: an int32
    /// or int64 buffer of length N; -1 skips the game), seeded as in `builtin_into`, and only the games
    /// not skipped are written into `out`. Every name and index is checked before anything is computed.
    #[pyo3(signature = (names, player, out, seed = None))]
    fn builtin_multi_into(&self, py: Python<'_>, names: Vec<String>, player: &Bound<'_, PyAny>, out: &Bound<'_, PyAny>, seed: Option<u64>) -> PyResult<()> {
        self.check()?;
        let n = self.env.len();
        let seed = seed.unwrap_or(self.env.config().seed);
        for name in &names {
            check_name(name).map_err(err)?;
        }
        let mut pl = Vec::new();
        read_ints(py, player, &mut pl).map_err(|_| PyValueError::new_err("player: need a C-contiguous int32 or int64 buffer"))?;
        if pl.len() != n {
            return Err(PyValueError::new_err(format!("player: {} entries for {} games", pl.len(), n)));
        }
        if let Some(g) = pl.iter().position(|&k| k < -1 || k >= names.len() as i64) {
            return Err(PyValueError::new_err(format!("player: game {} has index {} ({} names; -1 skips)", g, pl[g], names.len())));
        }
        let o = OutInts::get(out, n)?;
        let gs: Vec<usize> = (0..n).filter(|&g| pl[g] >= 0).collect();
        let refs: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
        let mut vals = vec![0i32; gs.len()];
        let env = &self.env;
        let pl = &pl;
        py.detach(|| guarded(|| builtin_some(env, &refs, |g| pl[g] as usize, seed, &gs, &mut vals))).map_err(err)?;
        o.scatter(&gs, &vals);
        Ok(())
    }

    /// The number of games, N.
    fn __len__(&self) -> usize {
        self.env.len()
    }

    /// The number of games, N.
    #[getter]
    fn games(&self) -> usize {
        self.env.len()
    }

    /// Worker threads used by `act` and `observe_into`.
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

    /// (seat uint8[N], kind uint8[N]); kind 1 turn, 2 replace (0: waiting at preview, manual pickers only).
    fn pending<'py>(&self, py: Python<'py>) -> PyResult<(Bound<'py, PyBytes>, Bound<'py, PyBytes>)> {
        self.check()?;
        let n = self.env.len();
        let seat = PyBytes::new_with(py, n, |b| {
            for (g, x) in b.iter_mut().enumerate() {
                *x = self.env.pending(g).seat;
            }
            Ok(())
        })?;
        let kind = PyBytes::new_with(py, n, |b| {
            for (g, x) in b.iter_mut().enumerate() {
                *x = kind_code(self.env.pending(g).kind);
            }
            Ok(())
        })?;
        Ok((seat, kind))
    }

    /// bool[N, 14] as bytes (0 or 1): what `act` accepts (all 0 for a game waiting at preview).
    fn masks<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        self.check()?;
        PyBytes::new_with(py, self.env.len() * N_ACTIONS, |b| {
            self.fill_masks(b);
            Ok(())
        })
    }

    /// pending() and masks() in one call.
    #[allow(clippy::type_complexity)]
    fn observe<'py>(&self, py: Python<'py>) -> PyResult<(Bound<'py, PyBytes>, Bound<'py, PyBytes>, Bound<'py, PyBytes>)> {
        let (s, k) = self.pending(py)?;
        Ok((s, k, self.masks(py)?))
    }

    /// Every game's observation for its pending seat, written into twelve writable C-contiguous buffers:
    /// rows f32[N,6,312], row_ids i32[N,6,8], field f32[N,86], last f32[N,45], last_ids i32[N,4],
    /// mask u8[N,14] (what `act` accepts), opp_prior f32[N,14], opp_preview i32[N,6], opp_preview_seen
    /// u8[N,6], seat u8[N], kind u8[N], decision i64[N]. Runs without the GIL on the environment's workers
    /// (`threads=None`), or on that many threads; `damage=False` leaves the damage features at 0.
    /// `oracle`: bytes, one per game (or two per game, seat 0 then seat 1, with `oracle_per_seat`); a
    /// nonzero entry gives that game's pending seat the oracle observation (the opponent's brought team as
    /// it really is). `opp_sets`: the caller's opponent sets for the other games, a sequence of six buffers
    /// (slot int8[N,3], moves int32[N,3,4], item int32[N,3], ability int32[N,3], nature uint8[N,3], points
    /// uint8[N,3,6]) indexed by their token row in the truth order (a game whose slots are all -1 gets the
    /// player's view); `set_fallbacks` (a writable int32[N]) receives each game's fallback count.
    #[pyo3(signature = (rows, row_ids, field, last, last_ids, mask, opp_prior, opp_preview, opp_preview_seen, seat, kind, decision, threads = None, damage = true, oracle = None, oracle_per_seat = false, opp_sets = None, set_fallbacks = None))]
    #[allow(clippy::too_many_arguments)]
    fn observe_into(
        &self,
        py: Python<'_>,
        rows: &Bound<'_, PyAny>,
        row_ids: &Bound<'_, PyAny>,
        field: &Bound<'_, PyAny>,
        last: &Bound<'_, PyAny>,
        last_ids: &Bound<'_, PyAny>,
        mask: &Bound<'_, PyAny>,
        opp_prior: &Bound<'_, PyAny>,
        opp_preview: &Bound<'_, PyAny>,
        opp_preview_seen: &Bound<'_, PyAny>,
        seat: &Bound<'_, PyAny>,
        kind: &Bound<'_, PyAny>,
        decision: &Bound<'_, PyAny>,
        threads: Option<usize>,
        damage: bool,
        oracle: Option<Bound<'_, PyBytes>>,
        oracle_per_seat: bool,
        opp_sets: Option<&Bound<'_, PyAny>>,
        set_fallbacks: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let threads = threads.unwrap_or_else(|| self.env.threads());
        self.check()?;
        let n = self.env.len();
        let bufs = tensors::BatchBufs::get(n, [rows, row_ids, field, last, last_ids, mask, opp_prior, opp_preview, opp_preview_seen, seat, kind, decision], set_fallbacks)?;
        let sets = opp_sets.filter(|s| !s.is_none()).map(|s| tensors::SetsOwned::read(py, s, n)).transpose()?;
        let env = &self.env;
        let opt = tensors::options(threads, damage);
        let or = oracle.as_ref().map(|b| env::Oracle { mask: b.as_bytes(), per_seat: oracle_per_seat });
        let bufs = &bufs;
        let sets = sets.as_ref();
        // the buffers stay held by `bufs` for the whole call and were checked disjoint
        py.detach(move || guarded(|| env.observe_batch_sets(unsafe { bufs.out() }, opt, or, sets.map(|s| s.view())))).map_err(err)
    }

    /// Games waiting at team preview (manual pickers): (games int64[K], seats uint8[K]) as bytes.
    fn previews<'py>(&self, py: Python<'py>) -> PyResult<(Bound<'py, PyBytes>, Bound<'py, PyBytes>)> {
        self.check()?;
        let p = self.env.previews();
        let g: Vec<u8> = p.iter().flat_map(|(g, _)| (*g as i64).to_le_bytes()).collect();
        let s: Vec<u8> = p.iter().map(|(_, s)| *s).collect();
        Ok((PyBytes::new(py, &g), PyBytes::new(py, &s)))
    }

    /// Picks for games waiting at team preview: `games` (int32 or int64 buffer of distinct game indices),
    /// `picks` (int32 or int64 buffer [K, 3]: roster indices 0..5, lead first). Each game's pending seat
    /// takes its picks; the other seat's picker answers if it is not manual, and a game whose seats have
    /// both picked starts and waits on its first decision. No other game moves; `results` and `labels`
    /// keep the last `act`'s. Everything is checked before any game moves.
    fn pick(&mut self, py: Python<'_>, games: &Bound<'_, PyAny>, picks: &Bound<'_, PyAny>) -> PyResult<()> {
        self.check()?;
        let gs = read_games(py, games, self.env.len())?;
        let mut v = Vec::new();
        if !gs.is_empty() {
            read_ints(py, picks, &mut v).map_err(|_| PyValueError::new_err("picks: need a C-contiguous int32 or int64 buffer"))?;
        }
        if v.len() != 3 * gs.len() {
            return Err(PyValueError::new_err(format!("picks: {} values for {} games (three each)", v.len(), gs.len())));
        }
        let mut pk = Vec::with_capacity(gs.len());
        for (i, c) in v.chunks_exact(3).enumerate() {
            if c.iter().any(|&x| !(0..6).contains(&x)) {
                return Err(PyValueError::new_err(format!("picks: game {}: {:?} (roster indices 0..5)", gs[i], c)));
            }
            pk.push([c[0] as u8, c[1] as u8, c[2] as u8]);
        }
        let env = &mut self.env;
        let r = py.detach(|| match catch_unwind(AssertUnwindSafe(|| env.pick(&gs, &pk))) {
            Ok(r) => r.map_err(|e| (e, false)),
            Err(p) => Err((format!("engine panic: {}", panic_text(p)), true)),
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

    /// Each seat's picker: ("random" | "manual" | "observed" | "observed:NAME" | a built-in name)
    /// x 2.
    #[getter]
    fn picker(&self) -> (String, String) {
        let p = self.env.config().pickers;
        (picker_name(p[0]), picker_name(p[1]))
    }

    /// One action per game (int32 or int64 buffer of length N), in the shared space: an action
    /// outside the game's mask (11..13 always) is refused, as is a game waiting at preview (give its
    /// picks with `pick`). Every action is checked before any game moves; stepping runs without the
    /// GIL. With `opponent` (a built-in player's name), a game waiting on the seat that is not its
    /// agent seat takes that player's action (seeded as in `builtin_into`, seed `opponent_seed` or
    /// the environment's) and its entry in `actions` is ignored.
    #[pyo3(signature = (actions, opponent = None, opponent_seed = None))]
    fn act(&mut self, py: Python<'_>, actions: &Bound<'_, PyAny>, opponent: Option<&str>, opponent_seed: Option<u64>) -> PyResult<()> {
        self.check()?;
        let mut ints = std::mem::take(&mut self.ints);
        read_ints(py, actions, &mut ints)?;
        let n = self.env.len();
        if ints.len() != n {
            let m = format!("act: {} actions for {} games", ints.len(), n);
            self.ints = ints;
            return Err(err(m));
        }
        if let Some(name) = opponent {
            // only the games waiting on the seat that is not their agent seat, balanced by game
            let seed = opponent_seed.unwrap_or(self.env.config().seed);
            let agent = self.env.agent_seats();
            self.opp_games.clear();
            self.opp_games.extend((0..n).filter(|&g| self.env.pending(g).seat != agent[g]));
            self.opp.resize(self.opp_games.len(), 0);
            let (env, gs, opp) = (&self.env, &self.opp_games, &mut self.opp);
            if let Err(e) = py.detach(|| guarded(|| builtin_some(env, &[name], |_| 0, seed, gs, opp))) {
                self.ints = ints;
                return Err(err(e));
            }
            for (&g, &o) in self.opp_games.iter().zip(&self.opp) {
                ints[g] = o as i64;
            }
        }
        for (g, &a) in ints.iter().enumerate() {
            let p = self.env.pending(g);
            if p.kind == RequestKind::Preview {
                self.ints = ints;
                return Err(err(format!("act: game {} waits at team preview (seat {}): give its picks with pick()", g, p.seat)));
            }
            if !(0..N_ACTIONS as i64).contains(&a) {
                self.ints = ints;
                return Err(err(format!("act: game {} seat {}: action {} is outside 0..{}", g, p.seat, a, N_ACTIONS)));
            }
            // 11..13 and anything outside the mask: `env.act` refuses it as illegal
            self.acts[g] = a as u16;
        }
        self.ints = ints;
        let env = &mut self.env;
        let acts = &self.acts;
        let r = py.detach(|| match catch_unwind(AssertUnwindSafe(|| env.act(acts))) {
            Ok(r) => r.map_err(|e| (e, false)),
            Err(p) => Err((format!("engine panic: {}", panic_text(p)), true)),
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

    /// Games that ended in the last act: (done uint8[N], winner int8[N] (-1 tie or truncated),
    /// turns uint16[N], truncated uint8[N], episode uint64[N]), little-endian bytes.
    #[allow(clippy::type_complexity)]
    fn results<'py>(
        &self,
        py: Python<'py>,
    ) -> PyResult<(Bound<'py, PyBytes>, Bound<'py, PyBytes>, Bound<'py, PyBytes>, Bound<'py, PyBytes>, Bound<'py, PyBytes>)> {
        self.check()?;
        let r = self.env.results();
        let n = r.len();
        let done = PyBytes::new_with(py, n, |b| {
            for (x, r) in b.iter_mut().zip(r) {
                *x = r.done as u8;
            }
            Ok(())
        })?;
        let winner = PyBytes::new_with(py, n, |b| {
            for (x, r) in b.iter_mut().zip(r) {
                *x = r.winner.map_or(-1i8, |w| w as i8) as u8;
            }
            Ok(())
        })?;
        let turns = PyBytes::new_with(py, n * 2, |b| {
            for (x, r) in b.chunks_exact_mut(2).zip(r) {
                x.copy_from_slice(&r.turns.to_le_bytes());
            }
            Ok(())
        })?;
        let trunc = PyBytes::new_with(py, n, |b| {
            for (x, r) in b.iter_mut().zip(r) {
                *x = r.truncated as u8;
            }
            Ok(())
        })?;
        let episode = PyBytes::new_with(py, n * 8, |b| {
            for (x, r) in b.chunks_exact_mut(8).zip(r) {
                x.copy_from_slice(&r.episode.to_le_bytes());
            }
            Ok(())
        })?;
        Ok((done, winner, turns, trunc, episode))
    }

    /// Labels of the decisions the last act completed, per game and seat, little-endian bytes:
    /// (valid u8[N,2], decision i64[N,2], refused u8[N,2], own_action i8[N,2], opp_action i8[N,2],
    /// opp_forced u8[N,2], opp_move i32[N,2], opp_shown u8[N,2], opp_prior f32[N,2,14], opp_true_slot
    /// i8[N,2,3], opp_true_moves i32[N,2,3,4], opp_true_item i32[N,2,3], opp_true_ability i32[N,2,3],
    /// opp_true_nature u8[N,2,3], opp_true_points u8[N,2,3,6]). Actions in the shared space; the truth by
    /// their token row in the truth order, as `opp_sets` takes it.
    fn labels<'py>(&self, py: Python<'py>) -> PyResult<Vec<Bound<'py, PyBytes>>> {
        self.check()?;
        let l = self.env.labels();
        let all: Vec<&env::Label> = l.iter().flat_map(|x| x.iter()).collect();
        let col = |size: usize, f: &dyn Fn(&env::Label, &mut [u8])| {
            PyBytes::new_with(py, all.len() * size, |b| {
                for (x, l) in b.chunks_exact_mut(size).zip(&all) {
                    f(l, x);
                }
                Ok(())
            })
        };
        Ok(vec![
            col(1, &|l, x| x[0] = l.valid as u8)?,
            col(8, &|l, x| x.copy_from_slice(&(l.decision as i64).to_le_bytes()))?,
            col(1, &|l, x| x[0] = l.refused as u8)?,
            col(1, &|l, x| x[0] = l.own_action as u8)?,
            col(1, &|l, x| x[0] = l.opp_action as u8)?,
            col(1, &|l, x| x[0] = l.opp_forced)?,
            col(4, &|l, x| x.copy_from_slice(&l.opp_move.to_le_bytes()))?,
            col(1, &|l, x| x[0] = l.opp_shown)?,
            col(4 * env::N_OPP_ACTIONS, &|l, x| {
                for (c, v) in x.chunks_exact_mut(4).zip(l.opp_prior) {
                    c.copy_from_slice(&v.to_le_bytes());
                }
            })?,
            col(3, &|l, x| {
                for i in 0..3 {
                    x[i] = l.opp_true_slot[i] as u8;
                }
            })?,
            col(48, &|l, x| {
                for (c, v) in x.chunks_exact_mut(4).zip(l.opp_true_moves.iter().flatten()) {
                    c.copy_from_slice(&v.to_le_bytes());
                }
            })?,
            col(12, &|l, x| {
                for (c, v) in x.chunks_exact_mut(4).zip(l.opp_true_item) {
                    c.copy_from_slice(&v.to_le_bytes());
                }
            })?,
            col(12, &|l, x| {
                for (c, v) in x.chunks_exact_mut(4).zip(l.opp_true_ability) {
                    c.copy_from_slice(&v.to_le_bytes());
                }
            })?,
            col(3, &|l, x| x.copy_from_slice(&l.opp_true_nature))?,
            col(18, &|l, x| x.copy_from_slice(l.opp_true_points.as_flattened()))?,
        ])
    }

    /// Each game's two teams' build alternative drawn per member (-1 for a plain set):
    /// int8[N, 2, 6] as bytes.
    fn team_builds<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        self.check()?;
        PyBytes::new_with(py, self.env.len() * 12, |b| {
            for (g, x) in b.chunks_exact_mut(12).enumerate() {
                let t = self.env.slot(g).team_builds;
                for (k, v) in t.as_flattened().iter().enumerate() {
                    x[k] = *v as u8;
                }
            }
            Ok(())
        })
    }

    /// Each game's two teams' `id` (None for a team without one): [(seat 0's, seat 1's)] per game.
    fn team_ids_str(&self) -> PyResult<Vec<(Option<String>, Option<String>)>> {
        self.check()?;
        let ids = &self.env.pool().ids;
        Ok((0..self.env.len()).map(|g| {
            let t = self.env.slot(g).team_ids;
            (ids.get(t[0]).cloned().flatten(), ids.get(t[1]).cloned().flatten())
        }).collect())
    }

    /// The teams of the games that ended during the last `act` (where `results` has done): (pool indices
    /// uint32[N, 2], build alternatives int8[N, 2, 6], ids [(seat 0's, seat 1's)]) as the game was played;
    /// zeros, -1 and None for a game that did not end.
    #[allow(clippy::type_complexity)]
    fn ended_teams<'py>(&self, py: Python<'py>) -> PyResult<(Bound<'py, PyBytes>, Bound<'py, PyBytes>, Vec<(Option<String>, Option<String>)>)> {
        self.check()?;
        let r = self.env.results();
        let ids = &self.env.pool().ids;
        let a = PyBytes::new_with(py, r.len() * 8, |b| {
            for (x, r) in b.chunks_exact_mut(8).zip(r) {
                let t = if r.done { r.team_ids } else { [0, 0] };
                x[..4].copy_from_slice(&(t[0] as u32).to_le_bytes());
                x[4..].copy_from_slice(&(t[1] as u32).to_le_bytes());
            }
            Ok(())
        })?;
        let bb = PyBytes::new_with(py, r.len() * 12, |b| {
            for (x, r) in b.chunks_exact_mut(12).zip(r) {
                let t = if r.done { r.team_builds } else { [env::teams::PLAIN_BUILDS; 2] };
                for (k, v) in t.as_flattened().iter().enumerate() {
                    x[k] = *v as u8;
                }
            }
            Ok(())
        })?;
        let s = r.iter().map(|r| if r.done { (ids.get(r.team_ids[0]).cloned().flatten(), ids.get(r.team_ids[1]).cloned().flatten()) } else { (None, None) }).collect();
        Ok((a, bb, s))
    }

    /// Per pool index, the team's `id` (None: a plain list or an object without one).
    #[getter]
    fn team_id_list(&self) -> Vec<Option<String>> {
        self.env.pool().ids.clone()
    }

    /// Per team in the file, its own `weight` (1 where not given); None when no team gives one.
    #[getter]
    fn team_file_weights(&self) -> Option<Vec<f64>> {
        self.env.pool().file_weights.clone()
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

    /// The legal actions of game `g`'s pending decision (0..10; empty while it waits at preview).
    fn legal_actions(&self, g: i64) -> PyResult<Vec<usize>> {
        self.check()?;
        let g = self.game_index(g)?;
        if self.env.pending(g).kind == RequestKind::Preview {
            return Ok(vec![]);
        }
        let mut v = Vec::new();
        self.env.legal_actions(g, &mut v);
        Ok(v.into_iter().map(|a| a as usize).collect())
    }

    /// What the pending seat of game `g` knows (or `seat`'s): its Battle, with the request and its mask
    /// (14 entries; kind 0 and an all-zero mask while it waits at preview: the Battle a picker reads).
    #[pyo3(signature = (g, seat = None))]
    fn battle(&self, g: i64, seat: Option<u8>) -> PyResult<view::PyBattle> {
        self.check()?;
        let gi = self.game_index(g)?;
        let p = self.env.pending(gi);
        let seat = seat.unwrap_or(p.seat);
        if seat > 1 {
            return Err(err("seat is 0 or 1"));
        }
        let mut mask = vec![0u8; N_ACTIONS];
        if seat == p.seat {
            self.env.action_mask(gi, &mut mask);
        }
        let truth = env::builtin::slot_truth(self.env.slot(gi), seat as usize);
        Ok(view::PyBattle { b: *self.env.battle(gi, seat as usize), game: gi, seat, decision: if seat == p.seat { self.env.slot(gi).decision as i64 } else { -1 }, kind: if seat == p.seat { kind_code(p.kind) } else { 3 }, mask, truth, pool: Some(self.env.pool_arc()) })
    }

    /// Counts since creation: refusals (orders the State refused that the Battle allowed), Battles that
    /// allowed nothing, and seats not asked because they had no real choice (locked, charging,
    /// recharging, Struggle only).
    fn counters(&self) -> (u64, u64, u64) {
        let c = &self.env.counters;
        (c.refusals, c.battle_empty + c.refusal_fallbacks, c.auto)
    }

    /// Effects the engine has no code for, noted since creation: (games, steps, [(effect at hook, notes)]).
    fn unimplemented(&self) -> (u64, u64, Vec<(String, u64)>) {
        let c = &self.env.counters;
        (c.unimpl_games, c.unimpl_steps, c.unimpl.counts.iter().map(|(k, n)| (k.clone(), *n)).collect())
    }

    /// Replace requests since creation: (asked, asked before rows the seat had not been given, events
    /// held back at those).
    fn replace_counters(&self) -> (u64, u64, u64) {
        let c = &self.env.counters;
        (c.replace_asked, c.stale_replace, c.stale_events)
    }

    /// Whether a replace request comes before the rows of its turn (the live order).
    #[getter]
    fn replace_before_rows(&self) -> bool {
        self.env.config().replace_before_rows
    }

    /// An exact copy of game `g` (same seed state: the same continuation). Not during team preview.
    /// `views`: the Game carries both seats' Battles (`Game.battle`, `Game.tensors`).
    /// With views it also carries the slot (both Battles, labels, ids) for `restore`.
    #[pyo3(signature = (g, views = false))]
    fn snapshot(&self, g: i64, views: bool) -> PyResult<PyGame> {
        self.game_of(g, views, views)
    }

    /// A copy of game `g` with its own seed: same State, independent continuation.
    #[pyo3(signature = (g, seed, views = false))]
    fn fork(&self, g: i64, seed: u64, views: bool) -> PyResult<PyGame> {
        let mut x = self.game_of(g, views, false)?;
        x.reseed(seed);
        Ok(x)
    }

    /// Replaces slot `slot`'s game with a copy of `game` (from `snapshot(g, views=True)`; the Game
    /// stays usable), its luck from then on drawn from `seed` alone, waiting on the game's pending
    /// decision. Only into a slot whose game has not started (it just ended, or the environment is
    /// new), from an environment with the same settings and teams.
    fn restore(&mut self, slot: i64, game: &PyGame, seed: u64) -> PyResult<()> {
        self.check()?;
        let g = self.game_index(slot)?;
        let save = game.save.as_ref().ok_or_else(|| {
            err("restore: this Game does not carry its slot: take it with BatchEnv.snapshot(g, views=True) and do not step it (a plain snapshot, BatchEnv.fork, outcomes, sample and game_from_battle carry none)")
        })?;
        self.env.restore(g, save, seed).map_err(err)
    }
}

/// Whether picks (lead first, roster indices) are three distinct indices 0..5.
#[pyfunction(name = "picks_ok")]
fn py_picks_ok(picks: (i64, i64, i64)) -> bool {
    let p = [picks.0, picks.1, picks.2];
    p.iter().all(|x| (0..6).contains(x)) && preview_action([p[0] as u8, p[1] as u8, p[2] as u8]).is_some()
}

/// A `ruleset` argument: a built-in name or a file path, loaded and checked against the environment's game
/// type (None: no ruleset).
pub(crate) fn ruleset_arg(name: Option<&str>, game: Option<GameType>) -> PyResult<Option<Arc<Ruleset>>> {
    let Some(name) = name else { return Ok(None) };
    let r = Ruleset::load(name).map_err(PyValueError::new_err)?;
    if let Some(g) = game {
        r.require(g).map_err(PyValueError::new_err)?;
    }
    Ok(Some(Arc::new(r)))
}

/// Reads a teams file (a path, or the JSON text itself when it starts with `[`) without building an
/// environment: (teams accepted, [(index in the file, reason) for each team not accepted], the dates read:
/// {"dated", "undated", "first", "last", "filtered"} over the accepted teams the filter keeps). With
/// `ruleset` (a built-in name or a file path) teams are also checked against it; None (default) only reads
/// them. `recent`, `since`: the date filter (`teams::DateFilter`).
#[pyfunction(name = "check_teams")]
#[pyo3(signature = (path_or_text, ruleset = None, recent = None, since = None))]
#[allow(clippy::type_complexity)]
fn py_check_teams<'py>(py: Python<'py>, path_or_text: &str, ruleset: Option<&str>, recent: Option<usize>, since: Option<&str>) -> PyResult<(usize, Vec<(usize, String)>, Bound<'py, pyo3::types::PyDict>)> {
    let src = path_or_text.to_string();
    let rs = ruleset_arg(ruleset, None)?;
    let filter = env::teams::DateFilter::new(recent, since).map_err(PyValueError::new_err)?;
    let p = py
        .detach(move || {
            let text = if src.trim_start().starts_with('[') { src } else { read_file(&src)? };
            let mut p = TeamPool::read_under(&text, rs)?;
            p.filter(&filter);
            Ok::<_, String>(p)
        })
        .map_err(err)?;
    let i = p.date_info();
    let d = pyo3::types::PyDict::new(py);
    d.set_item("dated", i.dated)?;
    d.set_item("undated", i.undated)?;
    d.set_item("first", i.first)?;
    d.set_item("last", i.last)?;
    d.set_item("filtered", p.filtered)?;
    // Team-file features: teams with a weight, with build alternatives, with recorded brings.
    d.set_item("weighted", p.file_weights.is_some())?;
    d.set_item("alternatives", p.joints.iter().filter(|j| j.is_some()).count())?;
    d.set_item("brings", p.brings.iter().filter(|b| !b.is_empty()).count())?;
    Ok((p.teams.len(), p.errors, d))
}

/// Every problem of each team in a teams file (path or JSON text) under a ruleset, as
/// tools/data/check_team.py reports them: [[(kind, what), ...] per team]. Warnings are included.
#[pyfunction(name = "team_problems")]
fn py_team_problems(py: Python<'_>, path_or_text: &str, ruleset: &str) -> PyResult<Vec<Vec<(String, String)>>> {
    let src = path_or_text.to_string();
    let rs = Ruleset::load(ruleset).map_err(PyValueError::new_err)?;
    py.detach(move || {
        let text = if src.trim_start().starts_with('[') { src } else { read_file(&src)? };
        let j = env::teams::Json::parse(&text)?;
        let list = j.as_arr().ok_or("teams: not a list")?;
        // a dated team object is checked as its sets (`Ruleset::check_team`)
        Ok::<_, String>(list.iter().map(|t| rs.check_team(t).into_iter().map(|p| (p.kind.to_string(), p.msg)).collect()).collect())
    })
    .map_err(err)
}

/// A derived seed (SplitMix64), the same one the environment uses.
#[pyfunction(name = "mix_seed")]
fn py_mix(a: u64, b: u64) -> u64 {
    mix(a, b)
}

/// The `champions_gym._cg` extension module: registers every class, function and constant.
#[pymodule]
fn _cg(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyBatchEnv>()?;
    m.add_class::<PyGame>()?;
    m.add_class::<view::PyBattle>()?;
    m.add_class::<view::PyPokemon>()?;
    m.add_class::<view::PyRustPlayer>()?;
    m.add("BUILTIN_PLAYERS", NAMES.to_vec())?;
    m.add_function(wrap_pyfunction!(py_picks_ok, m)?)?;
    m.add_function(wrap_pyfunction!(py_mix, m)?)?;
    m.add_function(wrap_pyfunction!(py_check_teams, m)?)?;
    m.add_function(wrap_pyfunction!(py_team_problems, m)?)?;
    m.add("RULESETS", EMBEDDED.iter().map(|x| x.0).collect::<Vec<_>>())?;
    m.add("DEFAULT_SINGLES_RULESET", DEFAULT_SINGLES)?;
    m.add("DEFAULT_DOUBLES_RULESET", DEFAULT_DOUBLES)?;
    m.add_function(wrap_pyfunction!(tensors::features, m)?)?;
    m.add_function(wrap_pyfunction!(tensors::layout_sizes, m)?)?;
    m.add_function(wrap_pyfunction!(tensors::learnset_into, m)?)?;
    game::register(m)?;
    doubles::register(m)?;
    doubles_live::register(m)?;
    doubles::versions::register(m)?;
    replays::register(m)?;
    live::register(m)?;
    masks::register(m)?;
    scorer::register(m)?;
    m.add("CGError", m.py().get_type::<CGError>())?;
    m.add("N_ACTIONS", N_ACTIONS)?;
    m.add("N_TURN_ACTIONS", N_TURN)?;
    m.add("N_ROWS", obs::N_ROWS)?;
    m.add("PREVIEW", obs::PREVIEW)?;
    m.add("KIND_PREVIEW", KIND_PREVIEW)?;
    m.add("KIND_TURN", KIND_TURN)?;
    m.add("KIND_REPLACE", KIND_REPLACE)?;
    Ok(())
}
