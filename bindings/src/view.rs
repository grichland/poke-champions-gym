//! A seat's Battle for Python Players: a read-only copy with poke-env's names, and the built-in Rust
//! Players by name. Exposed (all read-only):
//! - the request: `game`, `seat`, `kind` (0 preview, 1 turn, 2 replace, 3 none), `decision`, `mask` (14
//!   bytes, the shared action space; all 0 at preview), `legal_actions()`; `tensors()` the observation
//! - progress: `turn`, `finished`, `won` (None until the end)
//! - `team`, `opponent_team`: lists of `Pokemon`; `active_pokemon`, `opponent_active_pokemon` (or None)
//! - `available_moves` (move ids by action 0..3), `available_switches` (species by action 8..10),
//!   `force_switch`, `can_mega_evolve`, `trapped`
//! - `weather`, `fields` (terrain and rooms), `side_conditions`, `opponent_side_conditions`: dicts of
//!   id -> turns since it began (hazards: layers)
//! - `opponent_preview`: the six species shown at team preview
//! `Pokemon`: `species`, `form`, `current_hp_fraction`, `fainted`, `status`, `boosts` (dict), `effects`
//! (volatile ids), `moves` (list of (id, PP left or None)), `item` ("" none, None unknown), `ability`
//! (None unknown), `types`, `active`, `revealed`.

use battle::{legal, Battle, ItemState, ReqKind, Side, Who, N_ACTIONS as B_ACTIONS, ROOMS, SIDE_CONDS};
use env::builtin::by_name;
use players::{Player, Rng};
use cg_engine::sim::data::BOOST_IDS;
use pyo3::prelude::*;
use pyo3::types::PyDict;
use std::sync::Mutex;

/// One Pokémon as a seat sees it, exposed to Python as `Pokemon`.
#[pyclass(name = "Pokemon", module = "champions_gym._cg", frozen, skip_from_py_object)]
#[derive(Clone)]
pub struct PyPokemon {
    /// Species id (the preview species until it is seen; None for an empty row).
    #[pyo3(get)]
    species: Option<String>,
    /// Current form's species id (None while not known).
    #[pyo3(get)]
    form: Option<String>,
    /// HP as a fraction of the maximum: the Battle's whole percent / 100.
    #[pyo3(get)]
    current_hp_fraction: f64,
    /// Whether it has fainted.
    #[pyo3(get)]
    fainted: bool,
    /// Non-volatile status id ("" for none).
    #[pyo3(get)]
    status: String,
    /// Stat stages atk, def, spa, spd, spe, accuracy, evasion (0 off the field).
    boosts: [i8; 7],
    /// Volatile condition ids (empty off the field).
    #[pyo3(get)]
    effects: Vec<String>,
    /// Known moves as (move id, PP left or None when unknown).
    #[pyo3(get)]
    moves: Vec<(String, Option<u8>)>,
    /// Held item id: "" known to hold nothing, None unknown.
    #[pyo3(get)]
    item: Option<String>,
    /// Ability id, None unknown.
    #[pyo3(get)]
    ability: Option<String>,
    /// Current types.
    #[pyo3(get)]
    types: Vec<String>,
    /// Whether it is on the field.
    #[pyo3(get)]
    active: bool,
    /// Whether it is known: ours always, theirs once seen in battle.
    #[pyo3(get)]
    revealed: bool,
}

#[pymethods]
impl PyPokemon {
    /// Stat stages by id (atk, def, spa, spd, spe, accuracy, evasion).
    #[getter]
    fn boosts<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let d = PyDict::new(py);
        for (i, k) in BOOST_IDS.iter().enumerate() {
            d.set_item(*k, self.boosts[i])?;
        }
        Ok(d)
    }
    /// Species, HP fraction and status as text.
    fn __repr__(&self) -> String {
        format!("Pokemon({:?}, {:.2}, {})", self.species, self.current_hp_fraction, self.status)
    }
}

fn pokemon(b: &Battle, w: Who) -> PyPokemon {
    let m = b.mon(w);
    let active = b.active(w.side) == Some(w);
    let a = &b.side(w.side).active;
    let pp = b.pp_left(w);
    PyPokemon {
        species: m.species.or(m.preview).map(|s| s.id().to_string()),
        form: m.form.map(|s| s.id().to_string()),
        current_hp_fraction: m.hp as f64 / 100.0,
        fainted: m.fainted,
        status: m.status.id().to_string(),
        boosts: if active { a.boosts } else { [0; 7] },
        effects: if active { a.vols.iter().flatten().map(|v| v.cond.id().to_string()).collect() } else { vec![] },
        moves: (0..4).filter_map(|i| m.moves[i].map(|x| (x.id().to_string(), pp[i]))).collect(),
        item: match m.item {
            ItemState::Held(i) => Some(i.id().to_string()),
            ItemState::Gone(_) => Some(String::new()),
            ItemState::Unknown => None,
        },
        ability: m.ability.map(|x| x.id().to_string()),
        types: b.types(w).map(|t| t.iter().filter(|x| x.is_real()).map(|x| x.id().to_string()).collect()).unwrap_or_default(),
        active,
        revealed: w.side == Side::Own || m.seen,
    }
}

/// One seat's Battle at a request.
#[pyclass(name = "Battle", module = "champions_gym._cg", frozen, skip_from_py_object)]
pub struct PyBattle {
    /// The Battle itself.
    pub b: Battle,
    /// The game's index in its environment.
    #[pyo3(get)]
    pub game: usize,
    /// The seat this Battle belongs to.
    #[pyo3(get)]
    pub seat: u8,
    /// The pending decision's id (the key of its label); -1 when this seat is not the one asked.
    #[pyo3(get)]
    pub decision: i64,
    /// The request kind: 0 preview, 1 turn, 2 replace, 3 none.
    #[pyo3(get)]
    pub kind: u8,
    /// The legal-action mask of the request, 14 entries.
    pub mask: Vec<u8>,
    /// The opponent's true sets, for a built-in Player that reads them (a training environment's
    /// Battle only).
    pub truth: Option<players::OppTruth>,
    /// The pool the environment draws from, for a built-in Player that reads it (`sets=pool`).
    pub pool: Option<std::sync::Arc<env::teams::TeamPool>>,
}

impl PyBattle {
    /// The engine request kind: replace for kind 2, else turn.
    pub(crate) fn req(&self) -> ReqKind {
        if self.kind == 2 {
            ReqKind::Replace
        } else {
            ReqKind::Turn
        }
    }
    /// Side conditions of `side` as {id: turns since it began}, hazards as {id: layers}.
    fn timed<'py>(&self, py: Python<'py>, side: Side) -> PyResult<Bound<'py, PyDict>> {
        let d = PyDict::new(py);
        for (i, id) in SIDE_CONDS.iter().enumerate() {
            if let Some(c) = self.b.side(side).conds[i] {
                let hazard = matches!(*id, "spikes" | "toxicspikes" | "stealthrock" | "stickyweb");
                d.set_item(*id, if hazard { c.layers as u16 } else { self.b.elapsed(c.start) })?;
            }
        }
        Ok(d)
    }
}

#[pymethods]
impl PyBattle {
    /// The legal-action mask as bytes (14 entries, 1 = legal).
    #[getter]
    fn mask<'py>(&self, py: Python<'py>) -> Bound<'py, pyo3::types::PyBytes> {
        pyo3::types::PyBytes::new(py, &self.mask)
    }
    /// The legal actions, ascending.
    fn legal_actions(&self) -> Vec<usize> {
        (0..self.mask.len()).filter(|&a| self.mask[a] != 0).collect()
    }
    /// Whether this is a team-preview request.
    #[getter]
    fn teampreview(&self) -> bool {
        self.kind == 0
    }
    /// The current turn number.
    #[getter]
    fn turn(&self) -> u16 {
        self.b.turn
    }
    /// Whether the battle has ended.
    #[getter]
    fn finished(&self) -> bool {
        self.b.result.is_some()
    }
    /// True for a win, False for a loss or tie, None until the end.
    #[getter]
    fn won(&self) -> Option<bool> {
        self.b.result.map(|r| r == battle::Outcome::Win)
    }
    /// Our team, in team order.
    #[getter]
    fn team(&self) -> Vec<PyPokemon> {
        (0..self.b.n_own).map(|i| pokemon(&self.b, Who { side: Side::Own, slot: i })).collect()
    }
    /// The opponent's six, in preview order.
    #[getter]
    fn opponent_team(&self) -> Vec<PyPokemon> {
        (0..6).map(|i| pokemon(&self.b, Who { side: Side::Opp, slot: i })).collect()
    }
    /// The six species shown at the opponent's team preview.
    #[getter]
    fn opponent_preview(&self) -> Vec<Option<String>> {
        self.b.sides[1].team.iter().map(|m| m.preview.map(|s| s.id().to_string())).collect()
    }
    /// Our picks as team indices, lead first (None before they are made).
    #[getter]
    fn picks(&self) -> Vec<Option<u8>> {
        self.b.picks.to_vec()
    }
    /// Our active Pokémon, or None.
    #[getter]
    fn active_pokemon(&self) -> Option<PyPokemon> {
        self.b.active(Side::Own).map(|w| pokemon(&self.b, w))
    }
    /// The opponent's active Pokémon, or None.
    #[getter]
    fn opponent_active_pokemon(&self) -> Option<PyPokemon> {
        self.b.active(Side::Opp).map(|w| pokemon(&self.b, w))
    }
    /// Move id per move action 0..3 (None where that action is not legal).
    #[getter]
    fn available_moves(&self) -> Vec<Option<String>> {
        let l = legal(&self.b, self.req());
        (0..4).map(|i| if l.mask[i] { battle::order_for(&self.b, &l, i).and_then(|o| match o { battle::Order::Move { mv, .. } => Some(mv), _ => None }) } else { None }).collect()
    }
    /// Species per switch action 8..10 (None where not legal).
    #[getter]
    fn available_switches(&self) -> Vec<Option<String>> {
        let l = legal(&self.b, self.req());
        (8..B_ACTIONS).map(|i| if l.mask[i] { battle::order_for(&self.b, &l, i).and_then(|o| match o { battle::Order::Switch { mon } => Some(mon), _ => None }) } else { None }).collect()
    }
    /// Whether this is a replace request.
    #[getter]
    fn force_switch(&self) -> bool {
        self.kind == 2
    }
    /// Whether Mega Evolution is legal now.
    #[getter]
    fn can_mega_evolve(&self) -> bool {
        legal(&self.b, self.req()).can_mega
    }
    /// Whether our active cannot switch out.
    #[getter]
    fn trapped(&self) -> bool {
        legal(&self.b, self.req()).trapped
    }
    /// {weather id: turns since it began}.
    #[getter]
    fn weather<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let d = PyDict::new(py);
        if let Some(w) = self.b.field.weather {
            d.set_item(w.cond.id(), self.b.elapsed(w.start))?;
        }
        Ok(d)
    }
    /// {terrain or room id: turns since it began}.
    #[getter]
    fn fields<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let d = PyDict::new(py);
        if let Some(t) = self.b.field.terrain {
            d.set_item(t.cond.id(), self.b.elapsed(t.start))?;
        }
        for (i, r) in ROOMS.iter().enumerate() {
            if let Some(t) = self.b.field.rooms[i] {
                d.set_item(*r, self.b.elapsed(t.start))?;
            }
        }
        Ok(d)
    }
    /// Our side conditions: {id: turns since it began}, hazards {id: layers}.
    #[getter]
    fn side_conditions<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        self.timed(py, Side::Own)
    }
    /// The opponent's side conditions, as `side_conditions`.
    #[getter]
    fn opponent_side_conditions<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        self.timed(py, Side::Opp)
    }
    /// Builder anomalies and unread rows so far (non-zero means the Battle may be off).
    #[getter]
    fn anomalies(&self) -> u16 {
        self.b.anomalies
    }
    /// This Battle's observation (`champions_gym.Tensors`): the arrays of `BatchEnv.observe_tensors` for one
    /// game. A preview has an all-zero `mask`; a Battle not at its own request is observed as for a turn.
    #[pyo3(signature = (damage = true))]
    fn tensors<'py>(slf: &Bound<'py, Self>, damage: bool) -> PyResult<Bound<'py, PyAny>> {
        slf.py().import("champions_gym.obs")?.getattr("battle_tensors")?.call1((slf, damage))
    }
    /// Writes the observation into nine writable C-contiguous buffers (rows f32[6,312], row_ids i32[6,8],
    /// field f32[86], last f32[45], last_ids i32[4], mask u8[14], opp_prior f32[14], opp_preview i32[6],
    /// opp_preview_seen u8[6]) and returns the fallbacks of `opp_sets`. `mask` is this Battle's `mask` at
    /// its turn or replace request (all 0 at preview; the Battle's own legal actions with no request).
    /// `opp_sets`: the caller's opponent sets as the truth, six buffers (slot int8[3], moves int32[3,4],
    /// item int32[3], ability int32[3], nature uint8[3], points uint8[3,6]) by their token row in the truth
    /// order (`BatchEnv.observe_into`).
    #[pyo3(signature = (rows, row_ids, field, last, last_ids, mask, opp_prior, opp_preview, opp_preview_seen, damage = true, opp_sets = None))]
    #[allow(clippy::too_many_arguments)]
    fn tensors_into(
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
        damage: bool,
        opp_sets: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<i32> {
        use crate::tensors::{disjoint, slice_mut, writable, SetsOwned};
        let r = writable::<f32>(rows, "rows", obs::N_ROWS * obs::ROW)?;
        let i = writable::<i32>(row_ids, "row_ids", obs::N_ROWS * obs::ROW_IDS)?;
        let f = writable::<f32>(field, "field", obs::FIELD)?;
        let l = writable::<f32>(last, "last", obs::LAST)?;
        let d = writable::<i32>(last_ids, "last_ids", obs::LAST_IDS)?;
        let m = writable::<u8>(mask, "mask", obs::MASK)?;
        let q = writable::<f32>(opp_prior, "opp_prior", obs::OPP_ACTIONS)?;
        let pv = writable::<i32>(opp_preview, "opp_preview", obs::PREVIEW)?;
        let ps = writable::<u8>(opp_preview_seen, "opp_preview_seen", obs::PREVIEW)?;
        let sp = |n: &'static str, p: *mut std::ffi::c_void, len: usize| (n, p as usize, len);
        disjoint(&[
            sp("rows", r.buf_ptr(), r.len_bytes()),
            sp("row_ids", i.buf_ptr(), i.len_bytes()),
            sp("field", f.buf_ptr(), f.len_bytes()),
            sp("last", l.buf_ptr(), l.len_bytes()),
            sp("last_ids", d.buf_ptr(), d.len_bytes()),
            sp("mask", m.buf_ptr(), m.len_bytes()),
            sp("opp_prior", q.buf_ptr(), q.len_bytes()),
            sp("opp_preview", pv.buf_ptr(), pv.len_bytes()),
            sp("opp_preview_seen", ps.buf_ptr(), ps.len_bytes()),
        ])?;
        let sets = opp_sets.filter(|x| !x.is_none()).map(|x| SetsOwned::read(py, x, 1)).transpose()?;
        let owned = sets.as_ref().map(|x| env::opp_sets::truth_of(&self.b, &x.game(0)));
        // the buffers are held above for the whole call and were checked disjoint
        let out = unsafe {
            obs::ObsOut {
                rows: slice_mut(&r),
                row_ids: slice_mut(&i),
                field: slice_mut(&f),
                last: slice_mut(&l),
                last_ids: slice_mut(&d),
                mask: slice_mut(&m),
                opp_prior: slice_mut(&q),
                opp_preview: slice_mut(&pv),
                opp_preview_seen: slice_mut(&ps),
            }
        };
        let b = &self.b;
        let rk = self.req();
        crate::guarded(|| {
            match owned.as_ref().and_then(|x| x.0.as_ref()) {
                Some(t) => obs::observe_oracle_into(b, &t.truth(), rk, out, damage),
                None => obs::observe_into(b, rk, out, damage),
            }
            Ok(())
        })
        .map_err(super::err)?;
        let mk = unsafe { slice_mut(&m) };
        match self.kind {
            0 => mk.fill(0),
            1 | 2 if self.mask.len() == obs::MASK => mk.copy_from_slice(&self.mask),
            _ => {}
        }
        Ok(owned.map_or(0, |x| x.1 as i32))
    }
}

/// One of the built-in Rust Players (`env::builtin::NAMES`) with its own seeded source. Any thread
/// may call it, one call at a time (the lock only makes it `Sync`).
#[pyclass(name = "RustPlayer", module = "champions_gym._cg", skip_from_py_object)]
pub struct PyRustPlayer {
    p: Mutex<Box<dyn Player>>,
    rng: Rng,
    /// The player's name.
    #[pyo3(get)]
    name: String,
}

#[pymethods]
impl PyRustPlayer {
    /// The built-in player `name`, its source seeded with `seed`.
    #[new]
    #[pyo3(signature = (name, seed = 0))]
    fn new(name: &str, seed: u64) -> PyResult<Self> {
        let p = by_name(name).ok_or_else(|| super::err(env::builtin::unknown_name(name)))?;
        Ok(PyRustPlayer { p: Mutex::new(p), rng: Rng::new(seed), name: name.to_string() })
    }
    /// Three team indices, lead first.
    fn teampreview(&mut self, battle: &PyBattle) -> (u8, u8, u8) {
        let pl = self.p.get_mut().unwrap_or_else(|e| e.into_inner());
        if let Some(pool) = &battle.pool {
            pl.use_pool_sets(&pool.teams, &pool.dates, &pool.sets);
        }
        let p = pl.teampreview(&battle.b, &mut self.rng);
        (p[0], p[1], p[2])
    }
    /// A turn or replace action 0..10 inside the Battle's legal set.
    fn choose_move(&mut self, battle: &PyBattle) -> usize {
        let p = self.p.get_mut().unwrap_or_else(|e| e.into_inner());
        if let Some(pool) = &battle.pool {
            p.use_pool_sets(&pool.teams, &pool.dates, &pool.sets);
        }
        env::builtin::choose(p.as_mut(), &battle.b, battle.truth, battle.req(), &mut self.rng)
    }
    /// The team pool a run draws from (a teams.json path), for players that read it (`sets=pool`).
    fn use_teams(&mut self, path: &str) -> PyResult<()> {
        let pool = env::teams::TeamPool::from_file(path).map_err(super::err)?;
        self.p.get_mut().unwrap_or_else(|e| e.into_inner()).use_pool_sets(&pool.teams, &pool.dates, &pool.sets);
        Ok(())
    }
}
