//! `Game`: one game outside the batch, for trees. Both seats choose together and the engine resolves the
//! step. A Game taken from the environment with views carries both seats' Battles (`env::views`), kept
//! lazily: the rows of the steps taken are emitted when a view is asked for.

use crate::tensors::{self, BatchBufs, SetsOwned, OBS_BUFFERS};
use crate::view::PyBattle;
use crate::{err, guarded, KIND_NONE, KIND_REPLACE, KIND_TURN, N_ACTIONS, N_TURN};
use env::views::KIND_NONE as VIEW_NONE;
use env::batch::{choice_of, turn_actions};
use env::observe::{ObsBatch, ROWS_LEN, ROW_IDS_LEN};
use env::views::{Source, Tracked, Views};
use env::{sample_step, EnumOptions, Enumeration, Game, OppSet, SlotSave};
use cg_engine::sim::outcome::Seeded;
use cg_engine::sim::state::{State, Winner, SIDES, SINGLES_TEAM as TEAM};
use cg_engine::sim::{Choice, Kind, SideOptions};
use obs::{FIELD, LAST, LAST_IDS, MASK, OPP_ACTIONS, PREVIEW};
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDict, PyList};
use battle::ReqKind;
use cg_engine::sim::data::{nature_from_id, to_id, AbilityId, ItemId, MoveId};
use env::from_battle::{OppGuess, Rejected};
use std::sync::Arc;

/// One game outside the batch, exposed to Python as `Game`.
#[pyclass(name = "Game", module = "champions_gym._cg", skip_from_py_object)]
#[derive(Clone)]
pub struct PyGame {
    /// The game: State and seeded source.
    pub game: Game,
    /// Both seats' Battles, when the Game was taken with views.
    pub views: Option<Tracked>,
    /// The slot it was taken from, for `BatchEnv.restore`; dropped once the Game is stepped.
    pub save: Option<Arc<SlotSave>>,
}

/// An outcome list for Python: (probability or weight, path, leaves, Game).
type OutcomeList = Vec<(f64, Vec<u16>, u32, PyGame)>;

impl PyGame {
    /// A Game over `game`, with the seats' views when given.
    pub fn new(game: Game, views: Option<Tracked>) -> PyGame {
        PyGame { game, views, save: None }
    }

    /// A new seeded source; the State and the views stay.
    pub fn reseed(&mut self, seed: u64) {
        self.game.rng = Seeded::new(seed);
    }

    fn options(&self) -> [SideOptions; SIDES] {
        self.game.state.options()
    }

    fn choices(&self, a: [Option<i64>; SIDES]) -> Result<[Option<Choice>; SIDES], String> {
        if self.game.state.ended {
            return Err("the game has ended".into());
        }
        let o = self.options();
        let mut ch = [None; SIDES];
        for s in 0..SIDES {
            let deciding = matches!(o[s].kind, Kind::Turn | Kind::Replace);
            match (deciding, a[s]) {
                (true, Some(x)) => {
                    let c = if (0..N_TURN as i64).contains(&x) { choice_of(&o[s], x as u16) } else { None };
                    ch[s] = Some(c.ok_or_else(|| format!("seat {}: action {} not legal for {:?}", s, x, o[s].kind))?);
                }
                (true, None) => return Err(format!("seat {} must choose", s)),
                (false, Some(x)) => return Err(format!("seat {} has no decision (got action {})", s, x)),
                (false, None) => {}
            }
        }
        Ok(ch)
    }

    /// The views now (built from the recorded steps on first use).
    fn views_now(&mut self) -> PyResult<&Views> {
        let st = self.game.state;
        match &mut self.views {
            None => Err(err("this Game has no views (take it with snapshot/fork(..., views=True), or from game_from_battle)")),
            Some(t) => t.views(&st).map_err(err),
        }
    }

    /// The views now, for a seat whose Battle is known.
    fn views_of(&mut self, seat: usize) -> PyResult<&Views> {
        let v = self.views_now()?;
        if !v.known[seat] {
            return Err(err(format!("seat {}'s Battle is not known: this Game was built from the other seat's live Battle", seat)));
        }
        Ok(v)
    }

    fn seat_of(seat: i64) -> PyResult<usize> {
        if !(0..SIDES as i64).contains(&seat) {
            return Err(err(format!("seat {} (0 or 1)", seat)));
        }
        Ok(seat as usize)
    }

    /// Children of an enumeration or a sample: each keeps this game's seed state and, with views, records
    /// its forced path.
    fn children(&self, e: Enumeration, ch: [Option<Choice>; SIDES]) -> OutcomeList {
        let rng = self.game.rng.clone();
        e.outcomes
            .into_iter()
            .map(|o| {
                let views = self.views.clone().map(|mut t| {
                    t.record(ch, Source::Path(Arc::new(o.path.clone())));
                    t
                });
                (o.p, o.path, o.leaves, PyGame { game: Game { state: o.state, rng: rng.clone() }, views, save: None })
            })
            .collect()
    }
}

/// Writes one Game's view of `seat` into entry `i` of `out`: the fallbacks of `sets`.
fn observe(v: &Views, st: &State, seat: usize, out: &mut ObsBatch<'_>, i: usize, damage: bool, oracle: bool, sets: Option<&OppSet>) -> Result<u32, String> {
    v.observe(seat, out, i, damage, oracle, sets, Some(st))
}

#[pymethods]
impl PyGame {
    /// The current turn number.
    #[getter]
    fn turn(&self) -> u16 {
        self.game.state.turn
    }

    /// Whether the game has ended.
    #[getter]
    fn ended(&self) -> bool {
        self.game.state.ended
    }

    /// The winning seat, 0 or 1, once ended; None while playing or for a tie.
    #[getter]
    fn winner(&self) -> Option<u8> {
        match self.game.state.winner {
            Winner::Side(x) if self.game.state.ended => Some(x),
            _ => None,
        }
    }

    /// Whether this Game carries the seats' views.
    #[getter]
    fn has_views(&self) -> bool {
        self.views.is_some()
    }

    /// Whether `BatchEnv.restore` takes this Game (an unstepped `BatchEnv.snapshot` or a copy of one).
    #[getter]
    fn restorable(&self) -> bool {
        self.save.is_some()
    }

    /// Each seat's decision kind: 1 turn, 2 replace, -1 none.
    fn kinds(&self) -> (i8, i8) {
        let o = self.options();
        let k = |o: &SideOptions| match o.kind {
            Kind::Turn => KIND_TURN as i8,
            Kind::Replace => KIND_REPLACE as i8,
            _ => KIND_NONE,
        };
        (k(&o[0]), k(&o[1]))
    }

    /// bool[2, 14] as bytes: each seat's legal actions under the State (what `step` accepts).
    fn masks<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        let o = self.options();
        PyBytes::new_with(py, SIDES * N_ACTIONS, |b| {
            let mut v = Vec::with_capacity(16);
            for s in 0..SIDES {
                v.clear();
                turn_actions(&o[s], &mut v);
                for &a in &v {
                    b[s * N_ACTIONS + a as usize] = 1;
                }
            }
            Ok(())
        })
    }

    /// An exact copy (same seed state).
    fn snapshot(&self) -> PyGame {
        self.clone()
    }

    /// A copy with its own seed.
    fn fork(&self, seed: u64) -> PyGame {
        let mut g = self.clone();
        g.reseed(seed);
        g
    }

    /// One step with the game's seeded source. `a0`, `a1`: each seat's action, None for a seat with no
    /// decision.
    #[pyo3(signature = (a0, a1))]
    fn step(&mut self, py: Python<'_>, a0: Option<i64>, a1: Option<i64>) -> PyResult<()> {
        let ch = self.choices([a0, a1]).map_err(err)?;
        let before = self.views.as_ref().map(|_| self.game.rng.clone());
        let g = &mut self.game;
        py.detach(|| guarded(|| g.step(ch))).map_err(err)?;
        self.save = None;
        if let (Some(t), Some(r)) = (&mut self.views, before) {
            t.record(ch, Source::Seeded(r));
        }
        Ok(())
    }

    /// One step with every random event forced from `path` (an outcome's path from `outcomes`).
    #[pyo3(signature = (a0, a1, path))]
    fn step_forced(&mut self, py: Python<'_>, a0: Option<i64>, a1: Option<i64>, path: Vec<u16>) -> PyResult<()> {
        let ch = self.choices([a0, a1]).map_err(err)?;
        let g = &mut self.game;
        let p = &path;
        py.detach(|| guarded(|| g.step_forced(ch, p))).map_err(err)?;
        self.save = None;
        if let Some(t) = &mut self.views {
            t.record(ch, Source::Path(Arc::new(path)));
        }
        Ok(())
    }

    /// Every outcome of the next step with these actions: (outcomes, covered, capped, leaves), where each
    /// outcome is (probability, path, leaves merged, Game). Each Game keeps this game's seed state.
    /// `merge` joins outcomes with equal States; `max_branches` caps the replays (then `capped` is true
    /// and `covered` < 1).
    #[pyo3(signature = (a0, a1, merge = true, max_branches = 100_000))]
    fn outcomes(&self, py: Python<'_>, a0: Option<i64>, a1: Option<i64>, merge: bool, max_branches: usize) -> PyResult<(OutcomeList, f64, bool, usize)> {
        let ch = self.choices([a0, a1]).map_err(err)?;
        let opts = EnumOptions { merge, max_branches: max_branches.max(1), keep_events: false };
        let g = &self.game;
        let e = py.detach(|| guarded(|| g.outcomes(ch, &opts))).map_err(err)?;
        let (covered, capped, leaves) = (e.covered, e.capped, e.leaves);
        Ok((self.children(e, ch), covered, capped, leaves))
    }

    /// `n` outcomes of the next step drawn with the engine's probabilities (draw k seeded
    /// `mix_seed(seed, k)`): (outcomes, 1.0, False, n), each outcome (weight, path, draws, Game). Each
    /// draw has weight 1/n; with `merge`, draws with equal States are one outcome with their summed weight.
    /// `path` forces the outcome again with `step_forced`.
    #[pyo3(signature = (a0, a1, n, seed = 0, merge = true))]
    fn sample(&self, py: Python<'_>, a0: Option<i64>, a1: Option<i64>, n: usize, seed: u64, merge: bool) -> PyResult<(OutcomeList, f64, bool, usize)> {
        let ch = self.choices([a0, a1]).map_err(err)?;
        if n == 0 {
            return Err(err("sample: n must be at least 1"));
        }
        let st = &self.game.state;
        let e = py.detach(|| guarded(|| sample_step(st, ch, n, seed, merge))).map_err(err)?;
        let leaves = e.leaves;
        Ok((self.children(e, ch), 1.0, false, leaves))
    }

    /// Whether the two games' States are equal (the seed state is not compared).
    fn same_state(&self, other: &PyGame) -> bool {
        self.game.state == other.game.state
    }

    /// What `seat` knows now: its Battle, with its open request's kind, decision id and mask (kind 3,
    /// decision -1 and an empty mask with none open).
    fn battle(&mut self, seat: i64) -> PyResult<PyBattle> {
        let seat = Self::seat_of(seat)?;
        let v = self.views_of(seat)?;
        let mut mask = vec![0u8; N_ACTIONS];
        v.action_mask(seat, &mut mask);
        let (decision, kind) = match v.request(seat) {
            Some((d, k)) => (d as i64, k),
            None => (-1, VIEW_NONE),
        };
        Ok(PyBattle { b: *v.battle(seat), game: 0, seat: seat as u8, decision, kind, mask, truth: None, pool: None })
    }

    /// Writes `seat`'s observation into nine writable C-contiguous buffers (rows f32[6,312], row_ids
    /// i32[6,8], field f32[86], last f32[45], last_ids i32[4], mask u8[14], opp_prior f32[14], opp_preview
    /// i32[6], opp_preview_seen u8[6]) and returns (seat, kind, decision, set_fallbacks): what
    /// `BatchEnv.observe_into` writes for this seat. `oracle`: the oracle observation (CGError when the
    /// Game's teams are not known); else `opp_sets`: the caller's opponent sets as the truth, six buffers
    /// (slot int8[3], moves int32[3,4], item int32[3], ability int32[3], nature uint8[3], points
    /// uint8[3,6]) by their token row in the truth order.
    #[pyo3(signature = (seat, rows, row_ids, field, last, last_ids, mask, opp_prior, opp_preview, opp_preview_seen, damage = true, oracle = false, opp_sets = None))]
    #[allow(clippy::too_many_arguments)]
    fn tensors_into(
        &mut self,
        py: Python<'_>,
        seat: i64,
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
        oracle: bool,
        opp_sets: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<(u8, u8, i64, i32)> {
        let seat = Self::seat_of(seat)?;
        let (mut s, mut k, mut d, mut fb) = ([0u8; 1], [0u8; 1], [0i64; 1], [0i32; 1]);
        let r = tensors::writable::<f32>(rows, "rows", ROWS_LEN)?;
        let i = tensors::writable::<i32>(row_ids, "row_ids", ROW_IDS_LEN)?;
        let f = tensors::writable::<f32>(field, "field", FIELD)?;
        let l = tensors::writable::<f32>(last, "last", LAST)?;
        let li = tensors::writable::<i32>(last_ids, "last_ids", LAST_IDS)?;
        let m = tensors::writable::<u8>(mask, "mask", MASK)?;
        let q = tensors::writable::<f32>(opp_prior, "opp_prior", OPP_ACTIONS)?;
        let pv = tensors::writable::<i32>(opp_preview, "opp_preview", PREVIEW)?;
        let ps = tensors::writable::<u8>(opp_preview_seen, "opp_preview_seen", PREVIEW)?;
        tensors::disjoint(&[
            tensors::span("rows", &r),
            tensors::span("row_ids", &i),
            tensors::span("field", &f),
            tensors::span("last", &l),
            tensors::span("last_ids", &li),
            tensors::span("mask", &m),
            tensors::span("opp_prior", &q),
            tensors::span("opp_preview", &pv),
            tensors::span("opp_preview_seen", &ps),
        ])?;
        let sets = opp_sets.filter(|x| !x.is_none()).map(|x| SetsOwned::read(py, x, 1)).transpose()?;
        let set = sets.as_ref().map(|x| x.game(0));
        let st = self.game.state;
        let v = self.views_of(seat)?;
        if oracle && v.truth.is_none() {
            return Err(err(NO_TRUTH));
        }
        // the buffers are held above for the whole call and were checked disjoint
        let mut out = unsafe {
            ObsBatch {
                rows: tensors::slice_mut(&r),
                row_ids: tensors::slice_mut(&i),
                field: tensors::slice_mut(&f),
                last: tensors::slice_mut(&l),
                last_ids: tensors::slice_mut(&li),
                mask: tensors::slice_mut(&m),
                opp_prior: tensors::slice_mut(&q),
                opp_preview: tensors::slice_mut(&pv),
                opp_preview_seen: tensors::slice_mut(&ps),
                seat: &mut s,
                kind: &mut k,
                decision: &mut d,
                set_fallbacks: &mut fb,
            }
        };
        guarded(|| observe(v, &st, seat, &mut out, 0, damage, oracle, set.as_ref())).map_err(err)?;
        Ok((s[0], k[0], d[0], fb[0]))
    }

    /// Both sides' Pokémon from the State, in team-slot order (the picks, lead first; switch action 8 + i
    /// is slot i): (hp fraction f32[2,3], fainted u8[2,3], status u8[2,3] (0 none, 1 brn, 2 par, 3 slp,
    /// 4 frz, 5 psn, 6 tox), active i8[2] (the slot on the field, -1 none)), little-endian bytes.
    #[allow(clippy::type_complexity)]
    fn readout<'py>(&self, py: Python<'py>) -> PyResult<(Bound<'py, PyBytes>, Bound<'py, PyBytes>, Bound<'py, PyBytes>, Bound<'py, PyBytes>)> {
        let st = &self.game.state;
        let hp = PyBytes::new_with(py, SIDES * TEAM * 4, |b| {
            for (k, x) in b.chunks_exact_mut(4).enumerate() {
                let m = &st.sides[k / TEAM].mons[k % TEAM];
                x.copy_from_slice(&(m.hp as f32 / m.maxhp.max(1) as f32).to_le_bytes());
            }
            Ok(())
        })?;
        let fainted = PyBytes::new_with(py, SIDES * TEAM, |b| {
            for (k, x) in b.iter_mut().enumerate() {
                *x = st.sides[k / TEAM].mons[k % TEAM].fainted as u8;
            }
            Ok(())
        })?;
        let status = PyBytes::new_with(py, SIDES * TEAM, |b| {
            for (k, x) in b.iter_mut().enumerate() {
                *x = st.sides[k / TEAM].mons[k % TEAM].status as u8;
            }
            Ok(())
        })?;
        let active = PyBytes::new_with(py, SIDES, |b| {
            for (k, x) in b.iter_mut().enumerate() {
                let sd = &st.sides[k];
                *x = if sd.single_occupied() && !sd.single_mon().fainted { sd.single_slot() as u8 } else { 0xFF };
            }
            Ok(())
        })?;
        Ok((hp, fainted, status, active))
    }
}

/// Raw pointers handed to worker threads; the objects stay borrowed by the caller for the whole call.
// SAFETY: a `Ptr` is only dereferenced while the caller holds the pointee borrowed, and the worker
// threads only read through it.
struct Ptr<T>(*const T);
unsafe impl<T> Send for Ptr<T> {}
unsafe impl<T> Sync for Ptr<T> {}

/// Writes the observation of `seats[i]` in `games[i]` into entry i of twelve writable C-contiguous buffers
/// (the arrays of `BatchEnv.observe_into` with N = len(games), same order). The same Game may appear more
/// than once. The views are built under the GIL; the observations are written without it, on `threads`
/// threads. `oracle`: bytes, one per entry; a nonzero entry gets the oracle observation (CGError when that
/// Game's teams are not known). `opp_sets`, `set_fallbacks`: as `BatchEnv.observe_into`, per entry.
#[pyfunction]
#[pyo3(signature = (games, seats, rows, row_ids, field, last, last_ids, mask, opp_prior, opp_preview, opp_preview_seen, seat, kind, decision, threads = 1, damage = true, oracle = None, opp_sets = None, set_fallbacks = None))]
#[allow(clippy::too_many_arguments)]
pub fn games_tensors_into(
    py: Python<'_>,
    games: &Bound<'_, PyList>,
    seats: Vec<i64>,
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
    threads: usize,
    damage: bool,
    oracle: Option<Bound<'_, PyBytes>>,
    opp_sets: Option<&Bound<'_, PyAny>>,
    set_fallbacks: Option<&Bound<'_, PyAny>>,
) -> PyResult<()> {
    let n = games.len();
    if seats.len() != n {
        return Err(err(format!("games_tensors: {} seats for {} games", seats.len(), n)));
    }
    let oracle: &[u8] = oracle.as_ref().map_or(&[], |b| b.as_bytes());
    if !oracle.is_empty() && oracle.len() != n {
        return Err(err(format!("games_tensors: oracle has {} entries for {} games", oracle.len(), n)));
    }
    let on = |i: usize| oracle.get(i).map_or(false, |x| *x != 0);
    let bufs: [&Bound<'_, PyAny>; OBS_BUFFERS] = [rows, row_ids, field, last, last_ids, mask, opp_prior, opp_preview, opp_preview_seen, seat, kind, decision];
    let bufs = BatchBufs::get(n, bufs, set_fallbacks)?;
    let sets = opp_sets.filter(|x| !x.is_none()).map(|x| SetsOwned::read(py, x, n)).transpose()?;
    // each distinct Game borrowed once, its views built
    let mut held: Vec<PyRefMut<'_, PyGame>> = Vec::new();
    let mut ptrs: Vec<*mut pyo3::ffi::PyObject> = Vec::new();
    let mut which = Vec::with_capacity(n);
    for (i, g) in games.iter().enumerate() {
        let p = g.as_ptr();
        let at = match ptrs.iter().position(|&x| x == p) {
            Some(j) => j,
            None => {
                let mut r: PyRefMut<'_, PyGame> = g.extract().map_err(|_| err(format!("games[{}] is not a Game", i)))?;
                r.views_now()?;
                held.push(r);
                ptrs.push(p);
                held.len() - 1
            }
        };
        which.push(at);
        let st = PyGame::seat_of(seats[i])?;
        if held[at].views_of(st)?.truth.is_none() && on(i) {
            return Err(err(format!("games[{}]: {}", i, NO_TRUTH)));
        }
    }
    let views: Vec<Ptr<Views>> = held.iter().map(|g| Ptr(g.views.as_ref().and_then(|t| t.built()).expect("built") as *const Views)).collect();
    let states: Vec<State> = held.iter().map(|g| g.game.state).collect();
    // the buffers stay held by `bufs` and were checked disjoint; the Games stay borrowed by `held`
    let out = unsafe { bufs.out() };
    let sets = &sets;
    let work = |a: usize, mut part: ObsBatch<'_>| -> Result<(), String> {
        for k in 0..part.seat.len() {
            let v = unsafe { &*views[which[a + k]].0 };
            let set = sets.as_ref().map(|x| x.game(a + k));
            observe(v, &states[which[a + k]], seats[a + k] as usize, &mut part, k, damage, on(a + k), set.as_ref())?;
        }
        Ok(())
    };
    py.detach(|| {
        guarded(|| {
            let t = threads.clamp(1, n.max(1));
            if t == 1 {
                return work(0, out);
            }
            let per = n.div_ceil(t);
            std::thread::scope(|sc| {
                let mut rest = out;
                let mut a = 0;
                let mut hs = Vec::new();
                while a < n {
                    let k = per.min(n - a);
                    let (part, tail) = rest.split_at(k);
                    rest = tail;
                    let w = &work;
                    hs.push(sc.spawn(move || w(a, part)));
                    a += k;
                }
                hs.into_iter().map(|h| h.join().unwrap_or_else(|_| Err("games_tensors: a worker panicked".into()))).collect::<Result<(), String>>()
            })
        })
    })
    .map_err(err)?;
    drop(held);
    Ok(())
}

const NO_TRUTH: &str = "oracle: the opposing team of this Game is not known (a Game from a live Battle holds the caller's guesses)";

/// One opposing guess from a dict: slot, moves, item, ability, nature, points, gender. Unknown ids are
/// rejected (the fallback is used).
fn guess_of(d: &Bound<'_, PyDict>, rej: &mut Vec<Rejected>) -> PyResult<OppGuess> {
    let slot: u8 = d.get_item("slot")?.ok_or_else(|| err("opponent entry without 'slot' (its preview index 0..5)"))?.extract()?;
    let who = format!("preview slot {}", slot);
    let mut g = OppGuess { slot, ..OppGuess::default() };
    let mut bad = |field: &'static str, reason: String| rej.push(Rejected { mon: who.clone(), field, reason });
    if let Some(ms) = d.get_item("moves")? {
        if !ms.is_none() {
            for m in ms.extract::<Vec<String>>()? {
                match MoveId::from_id(&to_id(&m)).filter(|x| !x.is_none()) {
                    Some(x) => g.moves.push(x),
                    None => bad("moves", format!("unknown move {:?}", m)),
                }
            }
        }
    }
    if let Some(x) = d.get_item("item")? {
        if !x.is_none() {
            let i: String = x.extract()?;
            if to_id(&i).is_empty() {
                g.item = Some(ItemId::NONE);
            } else {
                match ItemId::from_id(&to_id(&i)) {
                    Some(it) => g.item = Some(it),
                    None => bad("item", format!("unknown item {:?}", i)),
                }
            }
        }
    }
    if let Some(x) = d.get_item("ability")? {
        if !x.is_none() {
            let a: String = x.extract()?;
            match AbilityId::from_id(&to_id(&a)) {
                Some(ab) => g.ability = Some(ab),
                None => bad("ability", format!("unknown ability {:?}", a)),
            }
        }
    }
    if let Some(x) = d.get_item("nature")? {
        if !x.is_none() {
            let n: String = x.extract()?;
            match nature_from_id(&to_id(&n)) {
                Some(k) => g.nature = Some(k),
                None => bad("nature", format!("unknown nature {:?}", n)),
            }
        }
    }
    if let Some(x) = d.get_item("points")? {
        if !x.is_none() {
            let p: Vec<i64> = if let Ok(m) = x.cast::<PyDict>() {
                ["hp", "atk", "def", "spa", "spd", "spe"].iter().map(|k| m.get_item(*k).ok().flatten().and_then(|v| v.extract::<i64>().ok()).unwrap_or(0)).collect()
            } else {
                x.extract()?
            };
            if p.len() != 6 || p.iter().any(|&v| !(0..=255).contains(&v)) {
                bad("points", format!("{:?}: need six numbers 0..255 (hp, atk, def, spa, spd, spe)", p));
            } else {
                g.points = Some([p[0] as u8, p[1] as u8, p[2] as u8, p[3] as u8, p[4] as u8, p[5] as u8]);
            }
        }
    }
    if let Some(x) = d.get_item("gender")? {
        if !x.is_none() {
            let s: String = x.extract()?;
            g.gender = match s.as_str() {
                "M" => Some(1),
                "F" => Some(2),
                _ => {
                    bad("gender", format!("{:?} (M or F)", s));
                    None
                }
            };
        }
    }
    Ok(g)
}

/// The opponent's guesses (dicts: the three brought, lead first) and our genders by team index.
#[allow(clippy::type_complexity)]
pub fn guesses_of(opponent: &Bound<'_, PyList>, genders: Option<Vec<Option<String>>>) -> PyResult<(Vec<OppGuess>, [Option<u8>; 6], Vec<Rejected>)> {
    let mut rej = Vec::new();
    let mut gs = Vec::new();
    for o in opponent.iter() {
        let d = o.cast::<PyDict>().map_err(|_| err("opponent: a list of dicts, one per opposing Pokémon brought"))?;
        gs.push(guess_of(d, &mut rej)?);
    }
    let mut gd = [None; 6];
    for (i, g) in genders.unwrap_or_default().iter().enumerate().take(6) {
        gd[i] = match g.as_deref() {
            Some("M") => Some(1),
            Some("F") => Some(2),
            _ => None,
        };
    }
    Ok((gs, gd, rej))
}

/// (mon, field, reason) tuples.
pub fn rejected_list(r: Vec<Rejected>) -> Vec<(String, String, String)> {
    r.into_iter().map(|x| (x.mon, x.field.to_string(), x.reason)).collect()
}

/// A Game from a Battle (`Session.battle`) at its open turn or replace request, with the opponent's
/// guesses: (Game, rejected). The Session's own `LiveCore.game` is preferred (the whole Builder).
#[pyfunction]
#[pyo3(signature = (battle, opponent, seat = 0, genders = None, seed = 0))]
pub fn game_from_battle(battle: &PyBattle, opponent: &Bound<'_, PyList>, seat: usize, genders: Option<Vec<Option<String>>>, seed: u64) -> PyResult<(PyGame, Vec<(String, String, String)>)> {
    if seat > 1 {
        return Err(err("seat is 0 or 1"));
    }
    let kind = match battle.kind {
        1 => ReqKind::Turn,
        2 => ReqKind::Replace,
        _ => return Err(err("the Battle has no open turn or replace request")),
    };
    let (gs, gd, mut rej) = guesses_of(opponent, genders)?;
    let mut b = battle::Builder::new();
    b.battle = battle.b;
    b.request = Some((battle.decision, kind));
    let (game, t, r) = guarded(|| env::from_battle::game_from_builder(&b, kind, battle.decision, seat, &gs, &gd, seed, "live")).map_err(err)?;
    rej.extend(r);
    Ok((PyGame::new(game, Some(t)), rejected_list(rej)))
}

/// Registers this module's functions on `_cg`.
pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(games_tensors_into, m)?)?;
    m.add_function(wrap_pyfunction!(game_from_battle, m)?)?;
    m.add("KIND_NO_REQUEST", VIEW_NONE)?;
    m.add("GAME_UNKNOWN", env::from_battle::UNKNOWN.to_vec())?;
    Ok(())
}
