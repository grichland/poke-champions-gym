//! `champions_gym._cg.DoublesLiveCore`: the doubles live session core (`env::doubles::live::session`) for
//! `champions_gym.doubles_live`. Messages, replies and requests cross as JSON text; an asked request's mask as
//! 2,025 bytes (1 = legal, pair = left * 45 + right).

use crate::err;
use battle::json::Json;
use crate::doubles::versions::PyDoublesTables;
use env::doubles::live::board::{cg_order, GuessedBoard, NoBoard, TestOfferBoard, TruthBoard, Versioner};
use env::doubles::versions::slot::call::parse_options;
use env::doubles::live::message::read_json;
use env::doubles::live::reply::check_reply_text;
use env::doubles::live::session::{played_picks, request_points, LiveConfig, LiveCore, Open, PlayerAnswer, Step};
use env::doubles::live::spec::live_spec;
use env::ruleset::Ruleset;
use env::teams::{mon_spec, Json as SetJson};
use players::doubles::layout::N_PAIRS;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyBytes;
use std::sync::{Mutex, MutexGuard};

/// What a step leaves Python: 0 nothing, 1 a reply, 2 ask the player, 3 ask the picker.
type PyStep = (u8, Option<String>, Option<Py<PyBytes>>);

/// An open request as the JSON object Python receives.
fn open_json(o: &Open) -> Json {
    let mut j = Json::obj();
    j.set("seq", o.seq);
    j.set("kind", o.kind as i64);
    j.set("when", o.when.id());
    j.set("turn", o.turn as i64);
    j.set("seat", o.seat as i64);
    j.set("battle", o.battle.as_str());
    j.set("mask_source", o.mask_source.id());
    j.set("refused", Json::Arr(o.refused.iter().map(|&p| Json::from(p as i64)).collect()));
    j.set("retry", o.retry);
    j.set("own_four", Json::Arr(o.own_four.iter().map(|&x| Json::from(x as i64)).collect()));
    j.set("own_mirror", o.own_mirror);
    j.set("seed", Json::Str(o.seed.to_string()));
    j.set("decision", o.decision as i64);
    j.set("deadline_ms", o.deadline_ms.map_or(Json::Null, Json::from));
    let v = &o.versions_input;
    j.set("lines_at", v.lines.len() as i64);
    j.set("episode", Json::Str(v.episode.to_string()));
    j.set("key", Json::Str(v.key.to_string()));
    j
}

/// A session step as the tuple Python receives (`PyStep`).
fn step(py: Python<'_>, s: Step) -> PyStep {
    match s {
        Step::None => (0, None, None),
        Step::Reply(r) => (1, Some(r.to_string()), None),
        Step::Ask(o) => {
            let mask = PyBytes::new(py, &o.mask[..]).unbind();
            (2, Some(open_json(&o).to_string()), Some(mask))
        }
        Step::AskPicks { battle, seed } => {
            let mut j = Json::obj();
            j.set("battle", battle.as_str());
            j.set("seed", Json::Str(seed.to_string()));
            (3, Some(j.to_string()), None)
        }
    }
}

/// The true-sheets board from `{"teams": [[set x6], [set x6]], "four": [[i,j,k,l], [i,j,k,l]]}` (sides `p1`
/// first, sets as `env::teams::mon_spec` reads them, the fours as played).
fn truth_board(text: &str, ruleset: &str) -> Result<TruthBoard, String> {
    let j = SetJson::parse(text)?;
    let teams = j.get("teams").and_then(|t| t.as_arr()).filter(|t| t.len() == 2).ok_or("teams: two lists")?;
    let fours = j.get("four").and_then(|t| t.as_arr()).filter(|t| t.len() == 2).ok_or("four: two lists")?;
    let mut ts: [Vec<_>; 2] = Default::default();
    let mut order = [[0u8; 4]; 2];
    for side in 0..2 {
        let sets = teams[side].as_arr().ok_or("teams: a list of sets")?;
        ts[side] = sets.iter().map(mon_spec).collect::<Result<_, _>>()?;
        let f = fours[side].as_arr().filter(|f| f.len() == 4).ok_or("four: four indices")?;
        let mut x = [0u8; 4];
        for (k, v) in f.iter().enumerate() {
            x[k] = v.as_f64().filter(|v| v.fract() == 0.0 && (0.0..6.0).contains(v)).ok_or("four: indices 0..5")? as u8;
        }
        order[side] = cg_order(x);
    }
    let overrides = Ruleset::load(ruleset)?.overrides;
    Ok(TruthBoard { teams: ts, order, overrides })
}

#[pyclass(name = "DoublesLiveCore", module = "champions_gym._cg")]
/// The doubles live session core, exposed to Python as `DoublesLiveCore`; one lock guards it.
pub struct PyDoublesLiveCore {
    core: Mutex<LiveCore>,
}

impl PyDoublesLiveCore {
    fn c(&self) -> MutexGuard<'_, LiveCore> {
        self.core.lock().unwrap_or_else(|p| p.into_inner())
    }
}

#[pymethods]
impl PyDoublesLiveCore {
    /// `ruleset`: a built-in name or a ruleset file's path. `player`, `picker`: built-in doubles
    /// player names for turns and team preview. `versions`: guessed versions per decision.
    /// `max_refusals`: refusals of one decision after which the session answers with a last-resort
    /// pair. `log_dir`: where the session writes one record per battle, `<tag>.jsonl` (None: no
    /// record). `board`: `none` (the guessed versions drawn from `tables` with `options`; without
    /// tables there is no reference board and turn requests get no orders), or a stand-in:
    /// `test_offer` (the offer alone, a simple target rule; tests) or `truth` (the true sheets in
    /// `truth`; checks).
    #[new]
    #[pyo3(signature = (ruleset, seed = 0, player = "random", picker = "random", versions = 8, max_refusals = 32, log_dir = None, board = "none", truth = None, tables = None, options = ""))]
    #[allow(clippy::too_many_arguments)]
    fn new(ruleset: &str, seed: u64, player: &str, picker: &str, versions: usize, max_refusals: usize, log_dir: Option<String>, board: &str, truth: Option<&str>, tables: Option<PyRef<'_, PyDoublesTables>>, options: &str) -> PyResult<Self> {
        let mut cfg = LiveConfig::new(ruleset);
        cfg.seed = seed;
        cfg.player = player.into();
        cfg.picker = picker.into();
        cfg.versions = versions;
        cfg.max_refusals = max_refusals;
        cfg.log_dir = log_dir.map(Into::into);
        let v: Box<dyn Versioner> = match (board, truth) {
            ("none", _) => match &tables {
                Some(t) => {
                    let opts = parse_options(options, Some(versions)).map_err(PyValueError::new_err)?;
                    let rs = Ruleset::load(ruleset).map_err(PyValueError::new_err)?;
                    Box::new(GuessedBoard { tables: t.t.clone(), ruleset: rs, opts })
                }
                None => Box::new(NoBoard),
            },
            ("test_offer", _) => Box::new(TestOfferBoard),
            ("truth", Some(t)) => Box::new(truth_board(t, ruleset).map_err(|e| PyValueError::new_err(format!("truth: {}", e)))?),
            ("truth", None) => return Err(PyValueError::new_err("board 'truth' needs truth")),
            (b, _) => return Err(PyValueError::new_err(format!("no board {:?} (none, test_offer, truth)", b))),
        };
        let core = LiveCore::new(cfg, v).map_err(PyValueError::new_err)?;
        Ok(PyDoublesLiveCore { core: Mutex::new(core) })
    }

    /// One message as JSON text.
    fn handle(&mut self, py: Python<'_>, text: &str) -> PyStep {
        let s = self.c().handle_text(text);
        step(py, s)
    }

    /// The player's answer to the open request `seq`: `pair` outside 0..2024 means none given.
    #[pyo3(signature = (seq, pair, ranking, notes = None))]
    fn answer(&mut self, py: Python<'_>, seq: i64, pair: i64, ranking: Vec<i64>, notes: Option<&str>) -> PyStep {
        let ok = |p: i64| (0..N_PAIRS as i64).contains(&p);
        let pair = if ok(pair) { pair as u16 } else { N_PAIRS as u16 };
        let ranking = ranking.into_iter().filter(|&p| ok(p)).map(|p| p as u16).collect();
        let notes = notes.and_then(|t| read_json(t).ok());
        let s = self.c().answer(seq, PlayerAnswer { pair, ranking, notes });
        step(py, s)
    }

    /// The picker's four roster indices, in any order.
    fn answer_picks(&mut self, py: Python<'_>, picks: Vec<i64>) -> PyStep {
        let ok = picks.len() == 4 && picks.iter().all(|p| (0..6).contains(p));
        let four = if ok { [picks[0] as u8, picks[1] as u8, picks[2] as u8, picks[3] as u8] } else { [6; 4] };
        let s = self.c().answer_picks(four, Json::Null);
        step(py, s)
    }

    #[pyo3(signature = (battle = None))]
    /// The `{"status": ...}` reply body (contract section 6.4) as JSON text, for `battle` or the
    /// current battle.
    fn status(&self, battle: Option<&str>) -> String {
        self.c().status(battle).to_string()
    }

    /// The open request (JSON) and its mask, or None.
    fn open_request(&self, py: Python<'_>) -> Option<(String, Py<PyBytes>)> {
        self.c().open_request().map(|o| (open_json(o).to_string(), PyBytes::new(py, &o.mask[..]).unbind()))
    }

    /// The hook calls since the last call (a JSON list).
    fn take_events(&mut self) -> String {
        Json::Arr(self.c().take_events()).to_string()
    }

    /// The current battle's lines held, header first.
    fn lines(&self) -> Vec<String> {
        self.c().lines()
    }

    /// Records an anomaly the caller met (`source`: `python`, `versions`).
    fn note_anomaly(&mut self, source: &str, what: &str) {
        self.c().note_anomaly(source, what);
    }

    #[getter]
    /// The anomalies recorded in the current battle: (source, message index, what).
    fn anomalies(&self) -> Vec<(String, usize, String)> {
        self.c().anomalies()
    }

    #[getter]
    /// Corrections the session made to its record: (message index, what).
    fn corrections(&self) -> Vec<(usize, String)> {
        self.c().corrections()
    }

    #[getter]
    /// The current battle's tag (None before the first battle start).
    fn tag(&self) -> Option<String> {
        self.c().tag().map(str::to_string)
    }

    #[getter]
    /// Whether the current battle has ended.
    fn ended(&self) -> bool {
        self.c().ended()
    }

    #[getter]
    /// Battle-start messages received again for the current battle's tag.
    fn restarts(&self) -> u32 {
        self.c().restarts()
    }
}

/// The doubles live contract as JSON text: version, message types, error codes, its hash.
#[pyfunction]
fn doubles_live_spec() -> String {
    live_spec().to_json().to_string()
}

/// Where each request of `seat` stands in a whole game's lines (JSON text; tools only).
#[pyfunction]
fn doubles_request_points(lines: Vec<String>, seat: u8) -> PyResult<String> {
    request_points(&lines, seat).map(|j| j.to_string()).map_err(err)
}

/// Each side's four as played in a whole game's lines (JSON text; tools only).
#[pyfunction]
fn doubles_played_picks(lines: Vec<String>) -> PyResult<String> {
    played_picks(&lines).map(|j| j.to_string()).map_err(err)
}

/// The kind of a reply (JSON text) as the contract names it; ValueError naming the first wrong field.
#[pyfunction]
fn doubles_check_reply(text: &str) -> PyResult<&'static str> {
    check_reply_text(text).map(|k| k.id()).map_err(PyValueError::new_err)
}

/// Registers the doubles live functions and class on `_cg`.
pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyDoublesLiveCore>()?;
    m.add_function(wrap_pyfunction!(doubles_live_spec, m)?)?;
    m.add_function(wrap_pyfunction!(doubles_request_points, m)?)?;
    m.add_function(wrap_pyfunction!(doubles_check_reply, m)?)?;
    m.add_function(wrap_pyfunction!(doubles_played_picks, m)?)?;
    Ok(())
}
