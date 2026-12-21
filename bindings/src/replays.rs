//! `DoublesReplays` for Python: the games of a clean set of public doubles games, each waiting at its next
//! asked decision (docs/doubles-interface.md section 5.4). The Python class reads the set folder and hands
//! the records here; Rust reads no file of the set.

use crate::doubles::obs_bufs::OpenBufs;
use crate::err;
use crate::tensors::{disjoint, slice_mut, span, writable};
use env::doubles::replays::{cut_word, silent_panics, CutCause, DReplayLabels, DReplays, Left, Record, ReplaySetIn, Report, TurnCause, TurnOutcome, TurnSkip, N_SINGLE};
use pyo3::buffer::PyBuffer;
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDict, PyTuple};
use std::panic::{catch_unwind, AssertUnwindSafe};

/// One record as the Python class hands it over: lines, teams, format, series, series_game, rating, winner,
/// end, held_out.
type PyRecord = (Vec<String>, [u32; 2], u8, i64, u8, [i32; 2], i8, u8, bool);

/// Runs `f`; a panic becomes an error that holds no payload (it may hold a line's text).
fn quiet<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(r) => r,
        Err(_) => Err("panic".into()),
    }
}

/// The word of a reason a game is left out.
fn left_word(l: Left) -> &'static str {
    match l {
        Left::Illusion => "illusion",
        Left::AllySwitch => "ally_switch",
        Left::TeamNumber => "team_number",
        Left::TeamRefused => "team_refused",
        Left::TeamMismatch => "team_mismatch",
        Left::Unparsed => "unparsed",
        Left::LeadsNotShown => "leads_not_shown",
        Left::NoDecision => "no_decision",
        Left::CutBeforeFirst => "cut_before_first",
    }
}

/// Counts by cut cause, as a dict keyed by the cause word.
fn causes<'py>(py: Python<'py>, m: &std::collections::BTreeMap<CutCause, usize>) -> PyResult<Bound<'py, PyDict>> {
    let d = PyDict::new(py);
    for (c, n) in m {
        d.set_item(cut_word(*c), n)?;
    }
    Ok(d)
}

/// Counts by word, as a dict.
fn words<'py>(py: Python<'py>, m: &std::collections::BTreeMap<String, usize>) -> PyResult<Bound<'py, PyDict>> {
    let d = PyDict::new(py);
    for (k, n) in m {
        d.set_item(k, n)?;
    }
    Ok(d)
}

/// The set's report as a dict.
fn report_dict<'py>(py: Python<'py>, r: &Report) -> PyResult<Bound<'py, PyDict>> {
    let d = PyDict::new(py);
    d.set_item("version", &r.version)?;
    d.set_item("fill_rules", r.fill_rules.clone())?;
    d.set_item("games_read", r.games_read)?;
    d.set_item("games_kept", r.games_kept)?;
    let lo = PyDict::new(py);
    for (l, eps) in &r.left_out {
        lo.set_item(left_word(*l), eps.clone())?;
    }
    d.set_item("left_out", lo)?;
    d.set_item("cut_before_first", causes(py, &r.cut_before_first)?)?;
    d.set_item("cut_before_first_kinds", words(py, &r.cut_before_first_kinds)?)?;
    d.set_item("cut", causes(py, &r.cut)?)?;
    d.set_item("cut_kinds", words(py, &r.cut_kinds)?)?;
    d.set_item("last_step_failures", r.last_step_failures)?;
    let three = |names: [&str; 3], v: [u64; 3]| -> PyResult<Bound<'py, PyDict>> {
        let x = PyDict::new(py);
        for (k, n) in names.iter().zip(v) {
            x.set_item(*k, n)?;
        }
        Ok(x)
    };
    d.set_item("decisions", three(["turn", "replace_end", "replace_mid"], r.decisions)?)?;
    d.set_item("classes", three(["full", "part", "unseen"], r.classes)?)?;
    d.set_item("widened", r.widened)?;
    d.set_item("positions", three(["known", "unseen", "other"], r.positions)?)?;
    for (k, v) in [
        ("filled_checks", r.filled_checks as usize),
        ("steps_unasked", r.steps_unasked as usize),
        ("completed_sides", r.completed_sides),
        ("approx_bytes", r.approx_bytes),
        ("games_cut", r.games_cut),
        ("forfeit_games", r.forfeit_games),
        ("no_winner_games", r.no_winner_games),
        ("rating_outside", r.rating_outside),
        ("forfeit_no_action", r.forfeit_no_action),
        ("last_unplayed", r.last_unplayed),
        ("winner_differs", r.winner_differs),
        ("last_turn_empty", r.last_turn_empty),
    ] {
        d.set_item(k, v)?;
    }
    Ok(d)
}

/// The ten label buffers, checked.
struct LabelBufs {
    /// left_allowed, right_allowed, forfeit, format, series_game, completed
    u: [PyBuffer<u8>; 6],
    /// pair, team
    i: [PyBuffer<i32>; 2],
    outcome: PyBuffer<i8>,
    rating: PyBuffer<i16>,
}

impl LabelBufs {
    fn get(n: usize, a: [&Bound<'_, PyAny>; 10]) -> PyResult<LabelBufs> {
        let b = LabelBufs {
            u: [
                writable(a[0], "left_allowed", n * N_SINGLE)?,
                writable(a[1], "right_allowed", n * N_SINGLE)?,
                writable(a[4], "forfeit", n)?,
                writable(a[6], "format", n)?,
                writable(a[7], "series_game", n)?,
                writable(a[8], "completed", n * 2)?,
            ],
            i: [writable(a[2], "pair", n)?, writable(a[9], "team", n * 2)?],
            outcome: writable(a[3], "outcome", n)?,
            rating: writable(a[5], "rating", n)?,
        };
        let mut spans = Vec::with_capacity(10);
        spans.extend(b.u.iter().zip(["left_allowed", "right_allowed", "forfeit", "format", "series_game", "completed"]).map(|(x, k)| span(k, x)));
        spans.extend(b.i.iter().zip(["pair", "team"]).map(|(x, k)| span(k, x)));
        spans.push(span("outcome", &b.outcome));
        spans.push(span("rating", &b.rating));
        disjoint(&spans)?;
        Ok(b)
    }

    /// # Safety
    /// As `slice_mut`: the buffers are held by `self` and were checked disjoint.
    unsafe fn out(&self) -> DReplayLabels<'_> {
        DReplayLabels {
            left_allowed: slice_mut(&self.u[0]),
            right_allowed: slice_mut(&self.u[1]),
            pair: slice_mut(&self.i[0]),
            outcome: slice_mut(&self.outcome),
            forfeit: slice_mut(&self.u[2]),
            rating: slice_mut(&self.rating),
            format: slice_mut(&self.u[3]),
            series_game: slice_mut(&self.u[4]),
            completed: slice_mut(&self.u[5]),
            team: slice_mut(&self.i[1]),
        }
    }
}

/// The games of a clean set (docs/doubles-interface.md 5.4), from records the Python class read. Making one
/// installs, for the whole process, a panic hook that prints one fixed word and never a panic's text.
#[pyclass(name = "DoublesReplays", module = "champions_gym._cg")]
pub struct PyDoublesReplays {
    inner: DReplays,
    broken: Option<String>,
}

impl PyDoublesReplays {
    fn check(&self) -> PyResult<()> {
        match &self.broken {
            Some(e) => Err(err(format!("DoublesReplays unusable after an earlier panic: {}", e))),
            None => Ok(()),
        }
    }

    /// The result of a call that may change the games: a panic marks the object unusable.
    fn mark<T>(&mut self, r: Result<T, String>) -> PyResult<T> {
        r.map_err(|e| {
            if e == "panic" {
                self.broken = Some(e.clone());
            }
            err(format!("DoublesReplays: {}", e))
        })
    }
}

#[pymethods]
impl PyDoublesReplays {
    /// `teams_json`: the set's team list (JSON text). `ruleset`: a built-in name or a ruleset file's
    /// path. `games`: one `PyRecord` per game of the set. `select`: indices of the games to hold
    /// (None: every game). `threads`: worker threads (results do not depend on them).
    #[new]
    #[pyo3(signature = (teams_json, ruleset, games, select = None, threads = 1))]
    fn new(py: Python<'_>, teams_json: String, ruleset: String, games: Vec<PyRecord>, select: Option<Vec<i64>>, threads: usize) -> PyResult<Self> {
        silent_panics();
        let select = match select {
            None => None,
            Some(s) => Some(
                s.iter()
                    .map(|&i| usize::try_from(i).map_err(|_| err(format!("DoublesReplays: games: index {} is not a game of the set ({} games)", i, games.len()))))
                    .collect::<PyResult<Vec<usize>>>()?,
            ),
        };
        let games: Vec<Record> = games
            .into_iter()
            .map(|(lines, teams, format, series, series_game, rating, winner, end, held_out)| Record { lines, teams, format, series, series_game, rating, winner, end, held_out, true_picks: None })
            .collect();
        let set = ReplaySetIn { teams_json, ruleset: Some(ruleset), games };
        let inner = py.detach(move || quiet(|| DReplays::new(&set, select.as_deref(), threads))).map_err(|e| err(format!("DoublesReplays: {}", e)))?;
        Ok(PyDoublesReplays { inner, broken: None })
    }

    /// Games held (left-out games are not).
    #[getter]
    fn games(&self) -> usize {
        self.inner.len()
    }

    /// Games held, G.
    fn __len__(&self) -> usize {
        self.inner.len()
    }

    /// Worker threads used by the batch calls.
    #[getter]
    fn threads(&self) -> usize {
        self.inner.threads()
    }

    /// Sets the worker threads (results do not depend on them).
    #[setter]
    fn set_threads(&mut self, threads: usize) {
        self.inner.set_threads(threads);
    }

    /// (seat uint8[G], kind uint8[G]): kind 1 turn, 2 replace, 255 no decision left.
    fn pending<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        self.check()?;
        let n = self.inner.len();
        let (mut seat, mut kind) = (vec![0u8; n], vec![0u8; n]);
        self.inner.pending(&mut seat, &mut kind);
        PyTuple::new(py, [PyBytes::new(py, &seat), PyBytes::new(py, &kind)])
    }

    /// Every game's open observation for its pending seat (`of_seat` None) or for seat `of_seat`, written
    /// into the nineteen buffers of `DoublesEnv.observe_open_into`. A game with no decision left gives zeros
    /// and kind 255. Runs without the GIL; the same for any thread count; changes nothing.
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
        let bufs = OpenBufs::get(self.inner.len(), a)?;
        // the buffers stay held by `bufs` for the whole call and were checked disjoint
        let out = unsafe { bufs.out() };
        let inner = &self.inner;
        py.detach(move || quiet(|| inner.observe_open(of_seat, out, threads))).map_err(|e| err(format!("DoublesReplays: {}", e)))
    }

    /// The pending seat's labels of every game into ten buffers: left_allowed uint8[G,45], right_allowed
    /// uint8[G,45], pair int32[G], outcome int8[G], forfeit uint8[G], rating int16[G], format uint8[G],
    /// series_game uint8[G], completed uint8[G,2], team int32[G,2]. A game with no decision left: zeros and
    /// pair -1.
    #[allow(clippy::too_many_arguments)]
    fn labels_into(
        &self,
        py: Python<'_>,
        left_allowed: &Bound<'_, PyAny>,
        right_allowed: &Bound<'_, PyAny>,
        pair: &Bound<'_, PyAny>,
        outcome: &Bound<'_, PyAny>,
        forfeit: &Bound<'_, PyAny>,
        rating: &Bound<'_, PyAny>,
        format: &Bound<'_, PyAny>,
        series_game: &Bound<'_, PyAny>,
        completed: &Bound<'_, PyAny>,
        team: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        self.check()?;
        let bufs = LabelBufs::get(self.inner.len(), [left_allowed, right_allowed, pair, outcome, forfeit, rating, format, series_game, completed, team])?;
        // the buffers stay held by `bufs` for the whole call and were checked disjoint
        let mut out = unsafe { bufs.out() };
        let inner = &self.inner;
        py.detach(move || quiet(|| inner.labels(&mut out))).map_err(|e| err(format!("DoublesReplays: {}", e)))
    }

    /// Every game with a decision left moves to its next asked decision.
    fn step(&mut self, py: Python<'_>) -> PyResult<()> {
        self.check()?;
        let inner = &mut self.inner;
        let r = py.detach(move || quiet(|| inner.step()));
        self.mark(r)
    }

    /// (done uint8[G], winner int8[G], turns uint16[G], cut uint8[G], forfeit uint8[G], episode uint64[G]) as
    /// little-endian bytes; done is 1 for the games the last `step` ended.
    #[allow(clippy::type_complexity)]
    fn results<'py>(&self, py: Python<'py>) -> PyResult<(Bound<'py, PyBytes>, Bound<'py, PyBytes>, Bound<'py, PyBytes>, Bound<'py, PyBytes>, Bound<'py, PyBytes>, Bound<'py, PyBytes>)> {
        self.check()?;
        let r = self.inner.results();
        let col = |size: usize, f: &dyn Fn(&env::doubles::replays::RResult, &mut [u8])| {
            let mut b = vec![0u8; r.len() * size];
            for (x, r) in b.chunks_exact_mut(size).zip(r) {
                f(r, x);
            }
            PyBytes::new(py, &b)
        };
        Ok((
            col(1, &|r, x| x[0] = r.done as u8),
            col(1, &|r, x| x[0] = r.winner as u8),
            col(2, &|r, x| x.copy_from_slice(&r.turns.to_le_bytes())),
            col(1, &|r, x| x[0] = r.cut as u8),
            col(1, &|r, x| x[0] = r.forfeit as u8),
            col(8, &|r, x| x.copy_from_slice(&r.episode.to_le_bytes())),
        ))
    }

    /// Per game the cut's cause word, or None (not cut, or not yet).
    fn cut_causes(&self) -> PyResult<Vec<Option<String>>> {
        self.check()?;
        Ok((0..self.inner.len()).map(|g| self.inner.cut(g).map(|c| cut_word(c.cause))).collect())
    }

    /// Per game where its cut happened: (first step dropped, turn, line kind or None, cause word), or None.
    fn cut_places(&self) -> PyResult<Vec<Option<(usize, u32, Option<String>, String)>>> {
        self.check()?;
        Ok((0..self.inner.len()).map(|g| self.inner.cut(g).map(|c| (c.step, c.turn, c.line_kind.clone(), cut_word(c.cause)))).collect())
    }

    /// Team numbers in the set's team list, side 1 then side 2: int32[G, 2] as bytes.
    fn team_ids<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        self.check()?;
        let mut t = vec![0i32; self.inner.len() * 2];
        self.inner.team_ids(&mut t);
        Ok(PyBytes::new(py, &t.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>()))
    }

    /// Every game back to its first asked decision.
    fn reset(&mut self, py: Python<'_>) -> PyResult<()> {
        self.check()?;
        let inner = &mut self.inner;
        let r = py.detach(move || quiet(|| inner.reset()));
        self.mark(r)
    }

    /// Each game's number in the set: uint64[G] as bytes.
    fn episodes<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        self.check()?;
        Ok(PyBytes::new(py, &self.inner.episodes().iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>()))
    }

    /// Per game 1 when held out: uint8[G] as bytes.
    fn held_out<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        self.check()?;
        Ok(PyBytes::new(py, &self.inner.held_out().iter().map(|&x| x as u8).collect::<Vec<u8>>()))
    }

    /// The counts, as a dict (counts and the games' numbers in the set only).
    fn report<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        self.check()?;
        report_dict(py, &self.inner.report())
    }

    /// The one-turn check over every game held: a dict of little-endian bytes, one entry per step of every
    /// game: game int32 (index among the games held), episode uint64, step uint32, turn uint32, kind uint8 (0
    /// turn, 1 replace at the end, 2 replace in the middle), outcome uint8 (`outcomes` names the codes),
    /// hp_no_interval uint16.
    #[pyo3(signature = (samples = 64, seed = 0))]
    fn turn_check<'py>(&self, py: Python<'py>, samples: u32, seed: u64) -> PyResult<Bound<'py, PyDict>> {
        self.check()?;
        let inner = &self.inner;
        let rows = py.detach(move || quiet(|| Ok(inner.turn_check_games(samples, seed)))).map_err(|e| err(format!("DoublesReplays: {}", e)))?;
        let (mut game, mut episode, mut step, mut turn, mut kind, mut outcome, mut hp) = (vec![], vec![], vec![], vec![], vec![], vec![], vec![]);
        for (g, rs) in rows.iter().enumerate() {
            for r in rs {
                game.extend((g as i32).to_le_bytes());
                episode.extend(self.inner.episodes()[g].to_le_bytes());
                step.extend(r.step.to_le_bytes());
                turn.extend(r.turn.to_le_bytes());
                kind.push(r.kind as u8);
                outcome.push(r.outcome.code());
                hp.extend(r.hp_no_interval.to_le_bytes());
            }
        }
        let d = PyDict::new(py);
        for (k, v) in [("game", game), ("episode", episode), ("step", step), ("turn", turn), ("kind", kind), ("outcome", outcome), ("hp_no_interval", hp)] {
            d.set_item(k, PyBytes::new(py, &v))?;
        }
        let mut names: Vec<(u8, String)> = vec![(TurnOutcome::Inside.code(), "inside".into())];
        for (c, w) in [(TurnCause::EngineError, "engine_error"), (TurnCause::Kind, "kind"), (TurnCause::Faint, "faint"), (TurnCause::Hp, "hp"), (TurnCause::Condition, "condition"), (TurnCause::Field, "field")] {
            names.push((TurnOutcome::Failed(c).code(), w.into()));
        }
        for (s, w) in [(TurnSkip::Last, "skip_last"), (TurnSkip::MidOrigin, "skip_mid_origin"), (TurnSkip::NotPlayed, "skip_not_played"), (TurnSkip::PairUnknown, "skip_pair_unknown"), (TurnSkip::Cut, "skip_cut")] {
            names.push((TurnOutcome::Skipped(s).code(), w.into()));
        }
        d.set_item("outcomes", names)?;
        Ok(d)
    }
}

/// Registers `DoublesReplays` on `_cg`.
pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyDoublesReplays>()?;
    m.add("REPLAY_N_SINGLE", N_SINGLE)?;
    Ok(())
}
