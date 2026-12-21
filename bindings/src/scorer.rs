//! A Python scorer for `lookahead` (contracts/SCORER.md): `ScoredLookahead(name, scorer, seed)` is the
//! lookahead player with a Python object as its scorer. Each decision's batch goes to Python in one call
//! (`champions_gym.scorer._score`, which builds the arrays and calls the object's `score`); the answers come
//! back as float32 buffers. The GIL is held through a decision: one decision at a time.

use crate::view::PyBattle;
use env::lookahead::LookaheadPlayer;
use env::scorer::{Batch, Scorer};
use env::teams::mix;
use players::{Player, Rng};
use pyo3::buffer::PyBuffer;
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyTuple};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

/// Failures kept for `errors()`: the last ones of this many, and the count of all.
const KEEP_ERRORS: usize = 100;

/// A Python scorer's memory per position of a call when it does not give its own
/// (`memory_per_position`, bytes; contracts/SCORER.md section 2.1 step 10): 160 KiB, above the up to
/// 137 KB per position measured for an external transformer policy (a measurement sampled every
/// 5 ms, so true peaks are a little higher), with room.
pub const DEFAULT_POSITION_BYTES: usize = 160 * 1024;

/// The decisions max damage answered (`fallback`: a failed scorer call, a panic in the search, any other
/// failed search) and the team previews the matchup preview answered (`preview_fallback`): how many, the
/// last `KEEP_ERRORS` causes, and an interrupt to raise from the decision.
#[derive(Default)]
struct Failures {
    count: u64,
    last: VecDeque<String>,
    interrupt: Option<PyErr>,
}

fn bytes_of<T: Copy>(v: &[T]) -> &[u8] {
    // plain numbers: any byte view of them is valid
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, std::mem::size_of_val(v)) }
}

/// A Python object as a `Scorer`: its scale and history read once, `score` called through
/// `champions_gym.scorer._score`.
struct PyScorer {
    obj: Py<PyAny>,
    call: Py<PyAny>,
    scale: (f64, f64),
    history: usize,
    notes: Option<String>,
    errors: Arc<Mutex<Failures>>,
    /// its memory per position of a call (`Scorer::position_bytes`): the batch's copy made for Python (the
    /// arrays and the position fields) and the scorer's own (`memory_per_position`, else
    /// `DEFAULT_POSITION_BYTES`)
    position_bytes: usize,
}

impl PyScorer {
    fn raw<'py>(py: Python<'py>, b: &Batch) -> PyResult<Bound<'py, PyTuple>> {
        let p = &b.positions;
        let col = |f: &dyn Fn(&env::scorer::Position) -> i32| -> Vec<i32> { p.iter().map(f).collect() };
        let o = &b.obs;
        let pos = [
            col(&|x| x.world as i32),
            col(&|x| x.root as i32),
            col(&|x| x.root_index as i32),
            col(&|x| x.ours as i32),
            col(&|x| x.theirs as i32),
            col(&|x| x.our_action as i32),
            col(&|x| x.their_action as i32),
            col(&|x| x.history as i32),
            col(&|x| x.after as i32),
            col(&|x| x.between as i32),
            col(&|x| x.prev),
            col(&|x| x.level as i32),
            col(&|x| x.parent),
        ];
        let pos: Vec<Bound<'py, PyBytes>> = pos.iter().map(|v| PyBytes::new(py, bytes_of(v))).collect();
        let arrays: Vec<Bound<'py, PyBytes>> = vec![
            PyBytes::new(py, bytes_of(&o.rows)),
            PyBytes::new(py, bytes_of(&o.row_ids)),
            PyBytes::new(py, bytes_of(&o.field)),
            PyBytes::new(py, bytes_of(&o.last)),
            PyBytes::new(py, bytes_of(&o.last_ids)),
            PyBytes::new(py, bytes_of(&o.mask)),
            PyBytes::new(py, bytes_of(&o.opp_prior)),
            PyBytes::new(py, bytes_of(&o.opp_preview)),
            PyBytes::new(py, bytes_of(&o.opp_preview_seen)),
            PyBytes::new(py, bytes_of(&o.seat)),
            PyBytes::new(py, bytes_of(&o.kind)),
            PyBytes::new(py, bytes_of(&o.decision)),
        ];
        (b.battle_key, b.turn, b.worlds.clone(), b.len(), pos, arrays, b.call, b.offset, b.preview).into_pyobject(py)
    }
}

impl Scorer for PyScorer {
    fn scale(&self) -> (f64, f64) {
        self.scale
    }
    fn history(&self) -> usize {
        self.history
    }
    fn notes(&mut self) -> Option<String> {
        self.notes.take()
    }
    fn score(&mut self, batch: &Batch, values: &mut [f32], odds: &mut [f32]) -> Result<(), String> {
        let mut ours = vec![0f32; batch.len() * env::scorer::N_OPP];
        self.score_with_ours(batch, values, odds, &mut ours).map(|_| ())
    }
    fn score_with_ours(&mut self, batch: &Batch, values: &mut [f32], odds: &mut [f32], ours: &mut [f32]) -> Result<bool, String> {
        let n = batch.len();
        let r = Python::attach(|py| -> PyResult<(Option<String>, bool)> {
            let raw = PyScorer::raw(py, batch)?;
            let out = self.call.bind(py).call1((self.obj.bind(py), raw))?;
            let (v, o, notes, q): (Bound<'_, PyAny>, Bound<'_, PyAny>, Option<String>, Option<Bound<'_, PyAny>>) = out.extract()?;
            let read = |x: &Bound<'_, PyAny>, len: usize, into: &mut [f32], name: &str| -> PyResult<()> {
                let b = PyBuffer::<f32>::get(x)?;
                let s = b.as_slice(py).ok_or_else(|| crate::err(format!("scorer {}: not C-contiguous", name)))?;
                if s.len() != len {
                    return Err(crate::err(format!("scorer {}: {} values, need {}", name, s.len(), len)));
                }
                for (d, c) in into.iter_mut().zip(s) {
                    *d = c.get();
                }
                Ok(())
            };
            read(&v, n, values, "values")?;
            read(&o, n * env::scorer::N_OPP, odds, "odds")?;
            let gave = match &q {
                Some(q) => {
                    read(q, n * env::scorer::N_OPP, ours, "ours")?;
                    true
                }
                None => false,
            };
            Ok((notes, gave))
        });
        match r {
            Ok((notes, gave)) => {
                self.notes = notes;
                Ok(gave)
            }
            Err(e) => {
                let s = e.to_string();
                // an interrupt is not a scorer failure: it is raised from the decision, not counted
                let stop = Python::attach(|py| e.is_instance_of::<pyo3::exceptions::PyKeyboardInterrupt>(py) || e.is_instance_of::<pyo3::exceptions::PySystemExit>(py));
                if stop {
                    self.errors.lock().unwrap_or_else(|x| x.into_inner()).interrupt = Some(e);
                }
                Err(s)
            }
        }
    }
    fn interrupted(&self) -> bool {
        self.errors.lock().unwrap_or_else(|x| x.into_inner()).interrupt.is_some()
    }
    fn position_bytes(&self) -> usize {
        self.position_bytes
    }
}

/// `lookahead` with a Python scorer (contracts/SCORER.md). A request's search draws from a source seeded
/// `mix_seed(seed, battle.decision)`, so an answer does not depend on the requests asked before it (a
/// restart replays to the same answers). One decision at a time.
#[pyclass(name = "ScoredLookahead", module = "champions_gym._cg", skip_from_py_object)]
pub struct PyScoredLookahead {
    p: Mutex<LookaheadPlayer>,
    #[pyo3(get)]
    /// The seed every request's search source is derived from.
    seed: u64,
    errors: Arc<Mutex<Failures>>,
    #[pyo3(get)]
    /// The lookahead name the player was made with.
    name: String,
}

#[pymethods]
impl PyScoredLookahead {
    /// `name`: a lookahead name (`lookahead@...`; `sets=` and `oracle=` are refused); `scorer`: the Python
    /// object (`champions_gym.scorer`); its scale and history are read here.
    #[new]
    #[pyo3(signature = (name, scorer, seed = 0))]
    fn new(py: Python<'_>, name: &str, scorer: Py<PyAny>, seed: u64) -> PyResult<Self> {
        let (cfg, sets, oracle) = env::builtin::lookahead_config(name).map_err(crate::err)?;
        if sets || oracle {
            return Err(crate::err("a lookahead with a scorer takes no sets= or oracle="));
        }
        let m = py.import("champions_gym.scorer")?;
        let (lo, hi, history): (f64, f64, usize) = m.getattr("_spec")?.call1((scorer.bind(py),))?.extract()?;
        let errors = Arc::new(Mutex::new(Failures::default()));
        // what the scorer says one position of a call takes (bytes), if it says
        let own: Option<usize> = match scorer.bind(py).getattr("memory_per_position") {
            Ok(x) if !x.is_none() => Some(x.extract::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0 && *v < 1e12).ok_or_else(|| crate::err("scorer memory_per_position: need a number of bytes, 0 or more"))? as usize),
            _ => None,
        };
        let position_bytes = env::scorer::ARRAY_BYTES + 13 * 4 + own.unwrap_or(DEFAULT_POSITION_BYTES);
        let s = PyScorer { obj: scorer, call: m.getattr("_score")?.unbind(), scale: (lo, hi), history, notes: None, errors: errors.clone(), position_bytes };
        let p = LookaheadPlayer::with_scorer(cfg, Box::new(s)).map_err(crate::err)?;
        Ok(PyScoredLookahead { p: Mutex::new(p), seed, errors, name: name.to_string() })
    }

    /// Three team indices, lead first: the preview with the scorer (contracts/SCORER.md section 2.2), or the
    /// matchup preview when it fails (counted with its cause, as `choose_move`'s fallbacks).
    fn teampreview(&mut self, battle: &PyBattle) -> PyResult<(u8, u8, u8)> {
        let p = self.p.get_mut().unwrap_or_else(|e| e.into_inner());
        if let Some(pool) = &battle.pool {
            p.use_pool_sets(&pool.teams, &pool.dates, &pool.sets);
        }
        let mut rng = Rng::new(mix(self.seed, battle.decision as u64));
        let k = crate::guarded(|| Ok(p.teampreview(&battle.b, &mut rng))).map_err(crate::err)?;
        let mut f = self.errors.lock().unwrap_or_else(|x| x.into_inner());
        if let Some(e) = f.interrupt.take() {
            return Err(e);
        }
        if let Some(why) = p.fallback_reason() {
            f.count += 1;
            if f.last.len() >= KEEP_ERRORS {
                f.last.pop_front();
            }
            f.last.push_back(why.to_string());
        }
        Ok((k[0], k[1], k[2]))
    }

    /// A turn or replace action 0..10 (the search's, or max damage's when it fails).
    fn choose_move(&mut self, battle: &PyBattle) -> PyResult<usize> {
        let p = self.p.get_mut().unwrap_or_else(|e| e.into_inner());
        if let Some(pool) = &battle.pool {
            p.use_pool_sets(&pool.teams, &pool.dates, &pool.sets);
        }
        let kind = battle.req();
        let mut rng = Rng::new(mix(self.seed, battle.decision as u64));
        let a = crate::guarded(|| Ok(p.choose_move(&battle.b, kind, &mut rng))).map_err(crate::err)?;
        let mut f = self.errors.lock().unwrap_or_else(|x| x.into_inner());
        if let Some(e) = f.interrupt.take() {
            return Err(e);
        }
        // every fallback answer is a failure, with its cause: as `fallback` counts them
        if let Some(why) = p.fallback_reason() {
            f.count += 1;
            if f.last.len() >= KEEP_ERRORS {
                f.last.pop_front();
            }
            f.last.push_back(why.to_string());
        }
        Ok(a)
    }

    /// A request of ours answered without asking (a restart's replay): stored for the scorer's history.
    fn observe(&mut self, battle: &PyBattle) {
        if battle.kind == 1 || battle.kind == 2 {
            self.p.get_mut().unwrap_or_else(|e| e.into_inner()).record(&battle.b, battle.req());
        }
    }

    /// Drops the stored requests of every battle (a battle ended).
    fn forget(&mut self) {
        self.p.get_mut().unwrap_or_else(|e| e.into_inner()).forget();
    }

    /// Requests stored for the battle and side of this Battle.
    fn requests(&self, battle: &PyBattle) -> usize {
        self.p.lock().unwrap_or_else(|e| e.into_inner()).requests(&battle.b)
    }

    /// The last decision's `notes.search` as JSON text (None when no search ran).
    fn search_notes(&mut self) -> Option<String> {
        self.p.get_mut().unwrap_or_else(|e| e.into_inner()).search_notes().map(|j| j.to_string())
    }

    /// The player's counts: rule firings and the scorer's (`env::lookahead::SCORER_COUNTS`).
    fn counts(&self) -> Vec<(&'static str, u64)> {
        self.p.lock().unwrap_or_else(|e| e.into_inner()).fired()
    }

    /// `blend` in use.
    #[getter]
    fn blend(&self) -> f64 {
        self.p.lock().unwrap_or_else(|e| e.into_inner()).cfg.blend
    }

    /// The fallback answers' causes: (how many so far, the last ones, at most 100).
    fn errors(&self) -> (u64, Vec<String>) {
        let f = self.errors.lock().unwrap_or_else(|e| e.into_inner());
        (f.count, f.last.iter().cloned().collect())
    }
}

/// Registers `ScoredLookahead` on `_cg`.
pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyScoredLookahead>()?;
    Ok(())
}
