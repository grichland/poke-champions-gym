//! `DoublesSnapshot`: a doubles game at its pending decision, from `DoublesEnv.snapshot` / `fork`, for
//! `DoublesEnv.restore` (env::doubles::snapshot).

use super::view_dict;
use crate::err;
use env::doubles::snapshot::DSlotSave;
use env::doubles::{N_ACTIONS, N_PAIRS};
use pyo3::prelude::*;
use pyo3::types::PyDict;
use std::sync::Arc;

#[pyclass(name = "DoublesSnapshot", module = "champions_gym._cg", frozen, skip_from_py_object)]
/// A doubles game at its pending decision, exposed to Python as `DoublesSnapshot`.
pub struct PyDoublesSnapshot {
    pub(super) save: Arc<DSlotSave>,
}

impl PyDoublesSnapshot {
    pub(super) fn new(save: DSlotSave) -> Self {
        PyDoublesSnapshot { save: Arc::new(save) }
    }
}

#[pymethods]
impl PyDoublesSnapshot {
    /// (seat, kind, position) of the pending decision; kind 0 preview, 1 turn, 2 replace (a per-seat save:
    /// position 0).
    #[getter]
    fn pending(&self) -> (u8, u8, u8) {
        let p = self.save.pending();
        (p.seat, p.kind.code(), p.pos)
    }

    #[getter]
    /// The current turn number.
    fn turn(&self) -> u16 {
        self.save.state().turn
    }

    /// The pending decision's id (per game; a restore carries it).
    #[getter]
    fn decision(&self) -> u64 {
        self.save.decision()
    }

    #[getter]
    /// Steps the game has taken.
    fn steps(&self) -> u32 {
        self.save.steps()
    }

    #[getter]
    /// Pool indices of the game's two teams (seat 0, seat 1).
    fn team_ids(&self) -> (usize, usize) {
        (self.save.team_ids[0], self.save.team_ids[1])
    }

    /// The seed a fork draws its luck from; None for an exact snapshot.
    #[getter]
    fn seed(&self) -> Option<u64> {
        self.save.seed
    }

    /// The legal actions of the pending decision (a per-seat save: its legal pairs).
    fn legal_actions(&self) -> Vec<usize> {
        if self.save.per_seat() {
            let m = self.save.pair_mask();
            return (0..N_PAIRS).filter(|&p| m[p]).collect();
        }
        (0..N_ACTIONS).filter(|&a| self.save.mask()[a]).collect()
    }

    /// What `seat` knows (default: the pending seat), as `DoublesEnv.view` gives it.
    #[pyo3(signature = (seat = None))]
    fn view<'py>(&self, py: Python<'py>, seat: Option<u8>) -> PyResult<Bound<'py, PyDict>> {
        let seat = seat.unwrap_or(self.save.pending().seat);
        if seat > 1 {
            return Err(err("seat is 0 or 1"));
        }
        view_dict(py, self.save.view(seat as usize))
    }

    /// A copy with its own luck from `seed` on (at team preview the start's draws too).
    fn fork(&self, seed: u64) -> Self {
        PyDoublesSnapshot::new(self.save.fork(seed))
    }

    /// The turn, seat, kind, position and decision of the pending decision as text.
    fn __repr__(&self) -> String {
        let p = self.save.pending();
        format!("DoublesSnapshot(turn={}, seat={}, kind={:?}, position={}, decision={})", self.save.state().turn, p.seat, p.kind, p.pos, self.save.decision())
    }
}
