//! `DoublesCells`: the cells `DoublesEnv.expand` makes (env::doubles::cells, interface D2 section 6.1).

use super::obs_bufs::OpenBufs;
use crate::{err, guarded, panic_text, read_ints};
use env::doubles::cells::{cell_seed, DCells};
use env::doubles::N_PAIRS;
use pyo3::buffer::PyBuffer;
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyList, PyTuple};
use std::panic::{catch_unwind, AssertUnwindSafe};

/// A table argument: a C-contiguous int32 buffer of shape [n, K], or a list or tuple of n rows of K ints
/// (the package's path without numpy; N or K may be 0); its values and K.
pub(super) struct Pairs {
    buf: Option<PyBuffer<i32>>,
    rows: Vec<i32>,
    pub k: usize,
}

impl Pairs {
    /// Reads table argument `name` for `n` games (ValueError when its shape or type is wrong).
    pub fn get(obj: &Bound<'_, PyAny>, name: &str, n: usize) -> PyResult<Pairs> {
        if obj.is_instance_of::<PyList>() || obj.is_instance_of::<PyTuple>() {
            let rows: Vec<Vec<i32>> = obj.extract().map_err(|e| err(format!("expand: {}: need {} rows of int32 values ({})", name, n, e)))?;
            if rows.len() != n {
                return Err(err(format!("expand: {}: shape [{}, K], need [{}, K] (one row per game)", name, rows.len(), n)));
            }
            let k = rows.first().map_or(0, |r| r.len());
            if let Some(g) = rows.iter().position(|r| r.len() != k) {
                return Err(err(format!("expand: {}: row {} has {} values, row 0 has {} (every row K values)", name, g, rows[g].len(), k)));
            }
            return Ok(Pairs { buf: None, rows: rows.concat(), k });
        }
        let buf = PyBuffer::<i32>::get(obj).map_err(|e| err(format!("expand: {}: need an int32 array of shape [{}, K] ({})", name, n, e)))?;
        if buf.dimensions() != 2 || buf.shape()[0] != n {
            return Err(err(format!("expand: {}: shape {:?}, need [{}, K] (one row per game)", name, buf.shape(), n)));
        }
        if !buf.is_c_contiguous() {
            return Err(err(format!("expand: {}: the array is not C-contiguous", name)));
        }
        let k = buf.shape()[1];
        Ok(Pairs { buf: Some(buf), rows: Vec::new(), k })
    }

    /// The values, row by row.
    ///
    /// # Safety
    /// The buffer is held by `self`; its contents must not change while the slice is used.
    pub unsafe fn values(&self) -> &[i32] {
        let Some(buf) = &self.buf else { return &self.rows };
        let n = buf.item_count();
        if n == 0 {
            return &[];
        }
        std::slice::from_raw_parts(buf.buf_ptr() as *const i32, n)
    }
}

#[pyclass(name = "DoublesCells", module = "champions_gym._cg")]
/// The cells of one `expand` call, exposed to Python as `DoublesCells`: for each game not skipped,
/// one game per (i, j) of its candidate pairs, after that pair of pairs is played.
pub struct PyDoublesCells {
    cells: DCells,
    broken: Option<String>,
}

impl PyDoublesCells {
    pub(super) fn new(cells: DCells) -> Self {
        PyDoublesCells { cells, broken: None }
    }

    fn check(&self) -> PyResult<()> {
        match &self.broken {
            Some(e) => Err(err(format!("cells unusable after an earlier panic: {}", e))),
            None => Ok(()),
        }
    }
}

/// Little-endian bytes of `n` values.
fn le_bytes<'py, T: Copy>(py: Python<'py>, n: usize, size: usize, f: impl Fn(usize) -> T, to: impl Fn(T, &mut [u8])) -> PyResult<Bound<'py, PyBytes>> {
    PyBytes::new_with(py, n * size, |b| {
        for (c, x) in b.chunks_exact_mut(size).enumerate() {
            to(f(c), x);
        }
        Ok(())
    })
}

#[pymethods]
impl PyDoublesCells {
    /// The number of cells, C.
    fn __len__(&self) -> usize {
        self.cells.len()
    }

    /// (game int32[C], i int32[C], j int32[C]) as bytes: each cell's origin game and its columns in the rows
    /// of `pairs0` and `pairs1`, padding counted.
    #[getter]
    fn origin<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let o = self.cells.origin();
        let col = |k: usize| {
            le_bytes(
                py,
                o.len(),
                4,
                |c| match k {
                    0 => o[c].0,
                    1 => o[c].1,
                    _ => o[c].2,
                },
                |v: i32, x| x.copy_from_slice(&v.to_le_bytes()),
            )
        };
        PyTuple::new(py, [col(0)?, col(1)?, col(2)?])
    }

    /// done uint8[C] as bytes (a copy).
    #[getter]
    fn done<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        self.check()?;
        Ok(PyBytes::new(py, self.cells.done()))
    }

    /// winner int8[C] as bytes (a copy).
    #[getter]
    fn winner<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        self.check()?;
        let w = self.cells.winner();
        le_bytes(py, w.len(), 1, |c| w[c], |v: i8, x| x[0] = v as u8)
    }

    /// (seat uint8[C], kind uint8[C]) as bytes; a finished cell (0, 255).
    fn pending<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        self.check()?;
        let n = self.cells.len();
        let seat = le_bytes(py, n, 1, |c| self.cells.pending(c).0, |v: u8, x| x[0] = v)?;
        let kind = le_bytes(py, n, 1, |c| self.cells.pending(c).1, |v: u8, x| x[0] = v)?;
        PyTuple::new(py, [seat, kind])
    }

    /// Every cell's open observation into the nineteen buffers of `DoublesEnv.observe_open_into`; a
    /// finished cell is all zero with kind 255. Runs without the GIL.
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
        let bufs = OpenBufs::get(self.cells.len(), a)?;
        // the buffers stay held by `bufs` for the whole call and were checked disjoint
        let out = unsafe { bufs.out() };
        let cells = &self.cells;
        py.detach(move || guarded(|| cells.observe_open(of_seat, out, threads))).map_err(err)
    }

    /// One entry per cell (int32 or int64): -1 leaves a cell as it is, an entry for a finished cell is
    /// ignored, every other must be a legal pair of the cell's pending seat (all checked first).
    fn act(&mut self, py: Python<'_>, actions: &Bound<'_, PyAny>) -> PyResult<()> {
        self.check()?;
        let mut ints = Vec::new();
        read_ints(py, actions, &mut ints)?;
        let n = self.cells.len();
        if ints.len() != n {
            return Err(err(format!("act: {} actions for {} cells", ints.len(), n)));
        }
        let mut acts = Vec::with_capacity(n);
        for (c, &a) in ints.iter().enumerate() {
            if self.cells.done()[c] == 0 && !(-1..N_PAIRS as i64).contains(&a) {
                return Err(err(format!("act: cell {}: {} outside -1..{} (-1 leaves the cell as it is)", c, a, N_PAIRS - 1)));
            }
            acts.push(a.clamp(-1, N_PAIRS as i64) as i32);
        }
        // a finished cell's entry is ignored whatever it is
        for (c, a) in acts.iter_mut().enumerate() {
            if self.cells.done()[c] != 0 {
                *a = -1;
            }
        }
        let cells = &mut self.cells;
        let r = py.detach(|| match catch_unwind(AssertUnwindSafe(|| cells.act(&acts))) {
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

    /// The same as `DoublesEnv.expand` with this child's cells as the games.
    fn expand(&self, py: Python<'_>, pairs0: &Bound<'_, PyAny>, pairs1: &Bound<'_, PyAny>, seed: u64) -> PyResult<PyDoublesCells> {
        self.check()?;
        let n = self.cells.len();
        let (a, b) = (Pairs::get(pairs0, "pairs0", n)?, Pairs::get(pairs1, "pairs1", n)?);
        // held by `a` and `b` for the call
        let (v0, v1) = unsafe { (a.values(), b.values()) };
        let cells = &self.cells;
        let child = py.detach(|| guarded(|| cells.expand(v0, v1, a.k, b.k, seed))).map_err(err)?;
        Ok(PyDoublesCells::new(child))
    }
}

/// The luck of every cell of one game: `mix_seed` of the call's seed and the game's slot, episode and
/// decision as `observe_open` reports them at the call.
#[pyfunction(name = "doubles_cell_seed")]
pub(super) fn py_cell_seed(seed: u64, slot: u64, episode: u64, decision: u64) -> u64 {
    cell_seed(seed, slot, episode, decision)
}
