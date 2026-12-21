//! `doubles_tables` and `doubles_versions` (env::doubles::versions::slot::call): the guessed versions of the
//! hidden side of one decision as cells, with their arrays and our seat's history under each version.

use super::cells::PyDoublesCells;
use super::obs_bufs::OpenBufs;
use crate::{err, guarded, panic_text, read_ints};
use env::doubles::versions::slot::call::{parse_options, versions_for, DVersions, VersionTables, VersionsCall};
use env::doubles::N_PAIRS;
use env::ruleset::{GameType, Ruleset};
use env::teams::{read_team, Json};
use obs::doubles::open::DOpen;
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDict, PyList, PyTuple};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;

/// The builds file and the counts file a call reads, each read once, and the finished replays kept.
#[pyclass(name = "DoublesTables", module = "champions_gym._cg")]
pub struct PyDoublesTables {
    pub(crate) t: Arc<VersionTables>,
}

#[pymethods]
impl PyDoublesTables {
    /// (hits, misses, misses of another digest) of the kept replays.
    fn cache_counts(&self) -> (u64, u64, u64) {
        let c = self.t.cache.lock().unwrap_or_else(|e| e.into_inner()).counts;
        (c.hits, c.misses, c.digest_misses)
    }
}

/// The tables of a call: a builds file and a counts file, by path (None: no table, every rate 0.5).
#[pyfunction(name = "doubles_tables", signature = (builds = None, brings = None))]
fn py_doubles_tables(builds: Option<String>, brings: Option<String>) -> PyResult<PyDoublesTables> {
    let read = |p: &Option<String>| -> PyResult<Option<String>> { p.as_ref().map(|p| std::fs::read_to_string(p).map_err(|e| err(format!("doubles_tables: {}: {}", p, e)))).transpose() };
    let (b, c) = (read(&builds)?, read(&brings)?);
    let t = VersionTables::read(b.as_deref(), c.as_deref()).map_err(|e| err(format!("doubles_tables: {}", e)))?;
    Ok(PyDoublesTables { t: Arc::new(t) })
}

#[pyclass(name = "DoublesVersions", module = "champions_gym._cg")]
/// The guessed versions of one decision as cells, exposed to Python as `DoublesVersions`.
pub struct PyDoublesVersions {
    v: DVersions,
    broken: Option<String>,
}

impl PyDoublesVersions {
    fn check(&self) -> PyResult<()> {
        match &self.broken {
            Some(e) => Err(err(format!("versions unusable after an earlier panic: {}", e))),
            None => Ok(()),
        }
    }
}

/// Little-endian bytes of every value of `v`, `size` bytes each.
fn bytes_of<'py, T: Copy>(py: Python<'py>, v: &[T], size: usize, to: impl Fn(T, &mut [u8])) -> Bound<'py, PyBytes> {
    PyBytes::new_with(py, v.len() * size, |b| {
        for (x, o) in v.iter().zip(b.chunks_exact_mut(size)) {
            to(*x, o);
        }
        Ok(())
    })
    .expect("bytes")
}

#[pymethods]
impl PyDoublesVersions {
    /// The number of versions (cells).
    fn __len__(&self) -> usize {
        self.v.len()
    }

    /// (game, i, j) as int32 bytes: each version's position, -1, -1 (and its cells' after a play).
    #[getter]
    fn origin<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let o = self.v.cells.origin();
        let col = |k: usize| bytes_of(py, &o.iter().map(|x| [x.0, x.1, x.2][k]).collect::<Vec<i32>>(), 4, |v, x| x.copy_from_slice(&v.to_le_bytes()));
        PyTuple::new(py, [col(0), col(1), col(2)])
    }

    #[getter]
    /// done uint8[N] as bytes (a copy).
    fn done<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        self.check()?;
        Ok(PyBytes::new(py, self.v.cells.done()))
    }

    #[getter]
    /// winner int8[N] as bytes (a copy).
    fn winner<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        self.check()?;
        Ok(bytes_of(py, self.v.cells.winner(), 1, |v: i8, x| x[0] = v as u8))
    }

    /// (seat uint8[N], kind uint8[N]) as bytes; a finished version (0, 255).
    fn pending<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        self.check()?;
        let n = self.v.len();
        let seat: Vec<u8> = (0..n).map(|c| self.v.cells.pending(c).0).collect();
        let kind: Vec<u8> = (0..n).map(|c| self.v.cells.pending(c).1).collect();
        PyTuple::new(py, [PyBytes::new(py, &seat), PyBytes::new(py, &kind)])
    }

    /// Every version's open observation into the nineteen buffers, as `DoublesCells.observe_open_into`, our
    /// seat's pair mask restricted to its masked set while a version waits on its first decision.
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
        let a = [rows, row_ids, field, positions, pos_rows, last, last_ids, context, actions, action_ids, pair_mask, seat, kind, slot, episode, decision, turn, pending, has_decision];
        let bufs = OpenBufs::get(self.v.len(), a)?;
        // the buffers stay held by `bufs` for the whole call and were checked disjoint
        let out = unsafe { bufs.out() };
        let v = &self.v;
        py.detach(move || guarded(|| v.observe_open(of_seat, out, threads))).map_err(err)
    }

    /// One entry per version: -1 leaves it; a version waiting on its first decision takes a replace pair of
    /// our seat's masked set only (a turn is played through `expand`).
    fn act(&mut self, py: Python<'_>, actions: &Bound<'_, PyAny>) -> PyResult<()> {
        self.check()?;
        let mut ints = Vec::new();
        read_ints(py, actions, &mut ints)?;
        let n = self.v.len();
        if ints.len() != n {
            return Err(err(format!("act: {} actions for {} versions", ints.len(), n)));
        }
        let mut acts = Vec::with_capacity(n);
        for (c, &a) in ints.iter().enumerate() {
            if self.v.cells.done()[c] == 0 && !(-1..N_PAIRS as i64).contains(&a) {
                return Err(err(format!("act: version {}: {} outside -1..{} (-1 leaves it as it is)", c, a, N_PAIRS - 1)));
            }
            acts.push(if self.v.cells.done()[c] != 0 { -1 } else { a as i32 });
        }
        let v = &mut self.v;
        let r = py.detach(|| match catch_unwind(AssertUnwindSafe(|| v.act(&acts))) {
            Ok(r) => r.map_err(|e| (e, false)),
            Err(p) => Err((format!("panic: {}", panic_text(p)), true)),
        });
        if let Err((e, panicked)) = r {
            if panicked {
                self.broken = Some(e.clone());
            }
            return Err(err(e));
        }
        Ok(())
    }

    /// `DoublesCells.expand` over the versions; our seat's pairs of a version waiting on its first decision
    /// must be in its masked set.
    fn expand(&self, py: Python<'_>, pairs0: &Bound<'_, PyAny>, pairs1: &Bound<'_, PyAny>, seed: u64) -> PyResult<PyDoublesCells> {
        self.check()?;
        let n = self.v.len();
        let (a, b) = (super::cells::Pairs::get(pairs0, "pairs0", n)?, super::cells::Pairs::get(pairs1, "pairs1", n)?);
        // held by `a` and `b` for the call
        let (v0, v1) = unsafe { (a.values(), b.values()) };
        let v = &self.v;
        let child = py.detach(|| guarded(|| v.expand(v0, v1, a.k, b.k, seed))).map_err(err)?;
        Ok(PyDoublesCells::new(child))
    }

    /// The arrays of the versions as little-endian bytes: weights float32 [N], version_hash uint64 [N],
    /// their_four int32 [N, 4], their_seen uint8 [N, 6], build_kind uint8 [N, 6], evidence int32 [N, 6, 5],
    /// cands_left int32 [6], lost uint32 [N].
    fn arrays<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let v = &self.v;
        let d = PyDict::new(py);
        d.set_item("weights", bytes_of(py, &v.weights, 4, |x: f32, o| o.copy_from_slice(&x.to_le_bytes())))?;
        d.set_item("version_hash", bytes_of(py, &v.version_hash, 8, |x: u64, o| o.copy_from_slice(&x.to_le_bytes())))?;
        let i32s = |x: i32, o: &mut [u8]| o.copy_from_slice(&x.to_le_bytes());
        d.set_item("their_four", bytes_of(py, &v.their_four.concat(), 4, i32s))?;
        d.set_item("their_seen", PyBytes::new(py, &v.their_seen.concat()))?;
        d.set_item("build_kind", PyBytes::new(py, &v.build_kind.concat()))?;
        let ev: Vec<i32> = v.evidence.iter().flat_map(|e| e.iter().flatten().copied()).collect();
        d.set_item("evidence", bytes_of(py, &ev, 4, i32s))?;
        d.set_item("cands_left", bytes_of(py, &v.cands_left, 4, i32s))?;
        d.set_item("lost", bytes_of(py, &v.lost, 4, |x: u32, o| o.copy_from_slice(&x.to_le_bytes())))?;
        Ok(d)
    }

    /// Drawn versions left out: one pair for our seat where the given mask holds two or more.
    #[getter]
    fn versions_dropped_single_pair(&self) -> u32 {
        self.v.versions_dropped_single_pair
    }

    /// The versions' id texts.
    fn names(&self) -> Vec<String> {
        self.v.ids.clone()
    }

    /// (member, field, reason) the guessed side's check finds in any version (empty for drawn versions).
    fn rejected<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyList>> {
        PyList::new(py, self.v.rejected.iter().map(|&(m, f, r)| (m, f, r)))
    }

    /// (hits, misses, misses of another digest) of the kept replays during this call.
    fn cache_counts(&self) -> (u64, u64, u64) {
        (self.v.cache.hits, self.v.cache.misses, self.v.cache.digest_misses)
    }

    /// Our seat's earlier asked decisions under version `row`'s builds (at most min(depth, 15), oldest first,
    /// those numbered below `below`): (T, the eleven arrays as bytes, decision int64 bytes). The other seat:
    /// T = 0.
    #[pyo3(signature = (seat, row, depth, below = None))]
    fn history_rows<'py>(&self, py: Python<'py>, seat: u8, row: usize, depth: usize, below: Option<i64>) -> PyResult<(usize, Vec<Bound<'py, PyBytes>>, Bound<'py, PyBytes>)> {
        let h = self.v.history(seat, row, depth, below).map_err(err)?;
        let obs: Vec<&DOpen> = h.iter().map(|e| &*e.obs).collect();
        let f32s = |f: &dyn Fn(&DOpen) -> &[f32]| bytes_of(py, &obs.iter().flat_map(|o| f(o).iter().copied()).collect::<Vec<f32>>(), 4, |x: f32, o| o.copy_from_slice(&x.to_le_bytes()));
        let i32s = |f: &dyn Fn(&DOpen) -> &[i32]| bytes_of(py, &obs.iter().flat_map(|o| f(o).iter().copied()).collect::<Vec<i32>>(), 4, |x: i32, o| o.copy_from_slice(&x.to_le_bytes()));
        let arrays = vec![
            f32s(&|o| o.rows.as_flattened()),
            i32s(&|o| o.row_ids.as_flattened()),
            f32s(&|o| &o.field[..]),
            f32s(&|o| o.positions.as_flattened()),
            i32s(&|o| &o.pos_rows[..]),
            f32s(&|o| o.last.as_flattened()),
            i32s(&|o| o.last_ids.as_flattened()),
            f32s(&|o| &o.context[..]),
            f32s(&|o| o.actions.as_flattened().as_flattened()),
            i32s(&|o| o.action_ids.as_flattened()),
            PyBytes::new(py, &obs.iter().flat_map(|o| o.pair_mask.as_flattened().iter().copied()).collect::<Vec<u8>>()),
        ];
        let dec: Vec<i64> = h.iter().map(|e| e.decision as i64).collect();
        Ok((h.len(), arrays, bytes_of(py, &dec, 8, |x: i64, o| o.copy_from_slice(&x.to_le_bytes()))))
    }
}

/// The guessed versions of one decision as cells (interface section 8). `own_team` is the JSON text of our
/// six sets; `own_options` 2,025 bytes (our seat's pair mask, left * 45 + right) or None; `versions` None: the
/// setting in `options`, else 8.
#[pyfunction(name = "doubles_versions", signature = (lines, seat, ruleset, own_team, decision = None, own_four = None, own_options = None, tables = None, versions = None, options = "", episode = 0, key = 0, threads = 1))]
#[allow(clippy::too_many_arguments)]
fn py_doubles_versions(
    py: Python<'_>,
    lines: Vec<String>,
    seat: u8,
    ruleset: &str,
    own_team: &str,
    decision: Option<usize>,
    own_four: Option<[u8; 4]>,
    own_options: Option<&Bound<'_, PyBytes>>,
    tables: Option<PyRef<'_, PyDoublesTables>>,
    versions: Option<usize>,
    options: &str,
    episode: u64,
    key: u64,
    threads: usize,
) -> PyResult<PyDoublesVersions> {
    let rs = Ruleset::load(ruleset).map_err(|e| err(format!("doubles_versions: ruleset: {}", e)))?;
    rs.require(GameType::Doubles).map_err(|e| err(format!("doubles_versions: ruleset: {}", e)))?;
    let team_json = Json::parse(own_team).map_err(|e| err(format!("doubles_versions: own_team: {}", e)))?;
    let team = read_team(&team_json).map_err(|e| err(format!("doubles_versions: own_team: {}", e)))?;
    let mask = match own_options {
        None => None,
        Some(b) => {
            let b = b.as_bytes();
            if b.len() != N_PAIRS {
                return Err(err(format!("doubles_versions: own_options holds {} values, need 45 x 45", b.len())));
            }
            let mut m = [[0u8; 45]; 45];
            for (k, x) in b.iter().enumerate() {
                m[k / 45][k % 45] = (*x != 0) as u8;
            }
            Some(m)
        }
    };
    let opts = parse_options(options, versions).map_err(|e| err(format!("doubles_versions: {}", e)))?;
    let t: Arc<VersionTables> = match &tables {
        Some(t) => t.t.clone(),
        None => Arc::new(VersionTables::default()),
    };
    let t = &*t;
    let call = VersionsCall { lines: &lines, seat, ruleset: &rs, own_team: &team, decision, own_four, own_options: mask, opts, episode, key, threads: threads.max(1) };
    let v = py.detach(|| guarded(|| versions_for(&call, t))).map_err(|e| err(format!("doubles_versions: {}", e)))?;
    Ok(PyDoublesVersions { v, broken: None })
}

/// Registers the version classes and functions on `_cg`.
pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyDoublesTables>()?;
    m.add_class::<PyDoublesVersions>()?;
    m.add_function(wrap_pyfunction!(py_doubles_tables, m)?)?;
    m.add_function(wrap_pyfunction!(py_doubles_versions, m)?)?;
    Ok(())
}
