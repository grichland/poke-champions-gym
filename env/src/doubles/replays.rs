//! `DReplays`: the games of a clean set of public doubles games (`docs/doubles-interface.md`
//! section 5.4), each waiting at its next asked decision, with the two seats' open views fed from
//! the reader's rows and the built States. It never plays: `step` moves every game to its next
//! asked decision, `observe_open` writes the open observation of a seat as
//! `DoublesEnv::observe_open` does, and `labels` gives what the log shows of the pending seat's
//! choice.
//!
//! A game the reader refuses is left out and counted by reason. A game cut (a line the reader
//! cannot place, a step the builder cannot build, a label that meets no legal pair) keeps the
//! decisions before the cut and ends there. Games are independent: every result is the same for any
//! thread count.
//!
//! The set: `games.jsonl` (one record per line), `teams.json` and `manifest.json` (its `ruleset`).

use super::open::DOpenBatch;
use crate::pool::{Chunks, Pool, Shards};
use crate::ruleset::{GameType, Ruleset};
use crate::teams::{Json, TeamPool};
use cg_engine::sim::data::Overrides;
use cg_engine::sim::state::State;
use ingest::game::{seat_game, Cut, OpenKindCode, Replay, Visit};
use ingest::label::SeatLabel;
use ingest::turn::one_turn;
use obs::doubles::open::{observe_open_into, open_ready, DOpenOut, OpenEntries, OpenKind, KIND_ENDED};
use players::doubles::layout::N_PAIRS;
use players::doubles::view::DView;
use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::{Arc, Once};

pub use ingest::game::{CutCause, Left, Record};
pub use ingest::label::N_SINGLE;
pub use ingest::turn::{Cause as TurnCause, Outcome as TurnOutcome, Skip as TurnSkip, TurnRow};

/// The most memory the games of one environment may hold, by the estimate of
/// `Replay::approx_bytes`.
pub const MAX_REPLAY_BYTES: usize = 4 << 30;

/// Games opened per round of the loader; the memory limit is checked between rounds.
const LOAD_ROUND: usize = 256;

/// The set as read: the team list's text, the ruleset's name (None: no ruleset, the engine's own
/// tables) and the games in set order.
#[derive(Clone, Debug, Default)]
pub struct ReplaySetIn {
    /// the text of `teams.json`
    pub teams_json: String,
    /// the manifest's ruleset name
    pub ruleset: Option<String>,
    /// the records of `games.jsonl`, in set order
    pub games: Vec<Record>,
}

// ---------------------------------------------------------------------------------------------
// reading

/// An integer a JSON number holds exactly: below 2^53 in size (2^53 itself is also what the numbers
/// just above it read as).
fn int_of(j: &Json, key: &str) -> Result<i64, String> {
    let x = j.as_f64().ok_or_else(|| format!("key '{}' is not a number", key))?;
    if !x.is_finite() || x.fract() != 0.0 || x.abs() >= 9_007_199_254_740_992.0 {
        return Err(format!("key '{}' is not an integer a double holds exactly", key));
    }
    Ok(x as i64)
}

fn int_in<T: TryFrom<i64>>(j: &Json, key: &str) -> Result<T, String> {
    let x = int_of(j, key)?;
    T::try_from(x).map_err(|_| format!("key '{}': {} is out of range", key, x))
}

fn ints<T: TryFrom<i64> + Copy + Default, const N: usize>(j: &Json, key: &str) -> Result<[T; N], String> {
    let a = j.as_arr().ok_or_else(|| format!("key '{}' is not a list", key))?;
    if a.len() != N {
        return Err(format!("key '{}' holds {} values, not {}", key, a.len(), N));
    }
    let mut out = [T::default(); N];
    for (o, x) in out.iter_mut().zip(a) {
        *o = int_in(x, key)?;
    }
    Ok(out)
}

/// One record of a set (`games.jsonl`): the nine keys of the clean set. `true_picks` is never read.
pub fn parse_record(json_line: &str) -> Result<Record, String> {
    let j = Json::parse(json_line)?;
    if !matches!(j, Json::Obj(_)) {
        return Err("a record is not an object".into());
    }
    let key = |k: &str| j.get(k).ok_or_else(|| format!("no key '{}'", k));
    let lines = key("lines")?.as_arr().ok_or("key 'lines' is not a list")?;
    let lines = lines.iter().map(|l| l.as_str().map(str::to_string).ok_or_else(|| "key 'lines' holds a value that is not a string".to_string())).collect::<Result<Vec<_>, _>>()?;
    let held_out = match key("held_out")? {
        Json::Bool(b) => *b,
        x => match int_of(x, "held_out")? {
            0 => false,
            1 => true,
            n => return Err(format!("key 'held_out': {} is not 0 or 1", n)),
        },
    };
    Ok(Record {
        lines,
        teams: ints(key("teams")?, "teams")?,
        format: int_in(key("format")?, "format")?,
        series: int_in(key("series")?, "series")?,
        series_game: int_in(key("series_game")?, "series_game")?,
        rating: ints(key("rating")?, "rating")?,
        winner: int_in(key("winner")?, "winner")?,
        end: int_in(key("end")?, "end")?,
        held_out,
        true_picks: None,
    })
}

/// A set folder: `games.jsonl` (uncompressed), `teams.json` and `manifest.json` (its `ruleset`, if
/// any).
pub fn read_set_dir(dir: &Path) -> Result<ReplaySetIn, String> {
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).map_err(|e| format!("{}: {}", name, e));
    let games_path = dir.join("games.jsonl");
    if !games_path.exists() && dir.join("games.jsonl.gz").exists() {
        return Err("the set holds games.jsonl.gz only: unzip it, or open it through the Python class".into());
    }
    let manifest = Json::parse(&read("manifest.json")?).map_err(|e| format!("manifest.json: {}", e))?;
    let ruleset = match manifest.get("ruleset") {
        None | Some(Json::Null) => None,
        Some(x) => Some(x.as_str().ok_or("manifest.json: key 'ruleset' is not a string")?.to_string()),
    };
    let teams_json = read("teams.json")?;
    let text = read("games.jsonl")?;
    let mut games = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        games.push(parse_record(line).map_err(|e| format!("game {} of the set: {}", i, e))?);
    }
    Ok(ReplaySetIn { teams_json, ruleset, games })
}

// ---------------------------------------------------------------------------------------------
// panics

static SILENT: Once = Once::new();

/// The word the silent panic hook prints for every panic.
pub const PANIC_WORD: &str = "panic";

/// Installs, once per process, a panic hook that prints one fixed word and never the payload (a
/// panic while a game is read may hold a line's text).
pub fn silent_panics() {
    SILENT.call_once(|| std::panic::set_hook(Box::new(|_| eprintln!("{}", PANIC_WORD))));
}

// --------------------------------------------------------------------------------------------- per
// game

/// One game's result: `done` for the `step` that ended it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RResult {
    /// the last `step` ended the game
    pub done: bool,
    /// the record's: 0 or 1, -1 for a tie
    pub winner: i8,
    /// the turn of the last decision kept
    pub turns: u16,
    /// the game was cut before its end
    pub cut: bool,
    /// the record's `end` is a forfeit
    pub forfeit: bool,
    /// the game's number in the set
    pub episode: u64,
}

/// What a game's walk counted (it starts again at `reset`).
#[derive(Clone, Debug, Default, PartialEq)]
struct Walk {
    /// asked decisions by kind: turn, replace at the end, replace in the middle
    decisions: [u64; 3],
    /// full, part, unseen
    classes: [u64; 3],
    widened: u64,
    /// positions: known, unseen, other
    positions: [u64; 3],
    filled_checks: u64,
    steps_unasked: u64,
    last_step_failures: u64,
}

struct RGame {
    replay: Replay,
    episode: u64,
    /// the next step to visit
    next: usize,
    walk_done: bool,
    /// asked decisions given before the current one
    given: u64,
    visit: Option<Visit>,
    /// the pending seat's index in `visit.asked`
    idx: usize,
    views: Box<[DView; 2]>,
    started: bool,
    live: bool,
    cut: Option<Cut>,
    last_turn: u16,
    walk: Walk,
}

fn open_kind(k: OpenKindCode) -> OpenKind {
    match k {
        OpenKindCode::Turn => OpenKind::Turn,
        OpenKindCode::ReplaceEnd => OpenKind::ReplaceEnd,
        OpenKindCode::ReplaceMid => OpenKind::ReplaceMid,
    }
}

fn new_views(r: &Replay) -> Box<[DView; 2]> {
    let sh = r.sheets();
    Box::new([DView::preview_open(0, &sh[0], &sh[1]), DView::preview_open(1, &sh[1], &sh[0])])
}

impl RGame {
    fn new(replay: Replay, episode: u64) -> RGame {
        let views = new_views(&replay);
        RGame { replay, episode, next: 1, walk_done: false, given: 0, visit: None, idx: 0, views, started: false, live: true, cut: None, last_turn: 0, walk: Walk::default() }
    }

    /// Back to the state before the first visit.
    fn restart(&mut self) {
        self.views = new_views(&self.replay);
        self.next = 1;
        self.walk_done = false;
        self.given = 0;
        self.visit = None;
        self.idx = 0;
        self.started = false;
        self.live = true;
        self.cut = None;
        self.last_turn = 0;
        self.walk = Walk::default();
    }

    /// The reader's walk: every step in order, then the reader's own cut, then nothing.
    fn walk_next(&mut self, ov: &Overrides) -> Option<Result<Visit, Cut>> {
        if self.walk_done {
            return None;
        }
        if self.next < self.replay.steps() {
            let r = self.replay.visit(self.next, ov);
            self.next += 1;
            if r.is_err() {
                self.walk_done = true;
            }
            return Some(r);
        }
        self.walk_done = true;
        self.replay.follower_cut().cloned().map(Err)
    }

    fn feed(&mut self, v: &Visit) {
        let order = [self.replay.picks()[0].order, self.replay.picks()[1].order];
        if !self.started {
            let rows = self.replay.step(0).map_or(&[][..], |s| &s.rows[..]);
            for seat in 0..2 {
                self.views[seat].start(&v.state, order[seat], order[1 - seat], rows);
            }
            self.started = true;
        } else {
            let rows = self.replay.step(v.step - 1).map_or(&[][..], |s| &s.rows[..]);
            for seat in 0..2 {
                self.views[seat].update(&v.state, order[1 - seat], rows);
            }
        }
    }

    fn end(&mut self, cut: Option<Cut>) {
        if let Some(c) = &cut {
            if c.cause != CutCause::Unplaced && self.replay.read_to_end() && c.step + 1 == self.replay.steps() {
                self.walk.last_step_failures += 1;
            }
        }
        self.cut = cut;
        self.visit = None;
        self.live = false;
    }

    /// Walks to the next visit with an asked seat, feeding the views at every visit; else the game
    /// ends.
    fn advance(&mut self, ov: &Overrides) {
        loop {
            match self.walk_next(ov) {
                None => return self.end(None),
                Some(Err(c)) => return self.end(Some(c)),
                Some(Ok(v)) => {
                    self.feed(&v);
                    let deciding = (0..2).filter(|&s| v.truth[s].kind == cg_engine::sim::Kind::Turn || v.truth[s].kind == cg_engine::sim::Kind::Replace).count();
                    self.walk.filled_checks += (deciding - v.asked.len()) as u64;
                    if v.asked.is_empty() {
                        self.walk.steps_unasked += 1;
                        continue;
                    }
                    if self.views.iter().any(|w| open_ready(w).is_err()) {
                        let c = Cut { cause: CutCause::ItemUnknown, step: v.step, turn: v.turn, line_kind: None };
                        return self.end(Some(c));
                    }
                    for a in &v.asked {
                        let k = match a.open_kind {
                            OpenKindCode::Turn => 0,
                            OpenKindCode::ReplaceEnd => 1,
                            OpenKindCode::ReplaceMid => 2,
                        };
                        self.walk.decisions[k] += 1;
                        self.walk.classes[a.label.class as usize] += 1;
                        self.walk.widened += a.label.widened as u64;
                        for p in 0..2 {
                            let w = if a.label.pos_known[p] {
                                0
                            } else if a.label.pos_unseen[p] {
                                1
                            } else {
                                2
                            };
                            self.walk.positions[w] += 1;
                        }
                    }
                    self.last_turn = v.turn.min(u16::MAX as u32) as u16;
                    self.idx = 0;
                    self.visit = Some(v);
                    return;
                }
            }
        }
    }

    /// `advance` with a panic caught: the game is cut with cause `Panic`.
    fn advance_guarded(&mut self, ov: &Overrides) {
        if catch_unwind(AssertUnwindSafe(|| self.advance(ov))).is_err() {
            let step = self.next.saturating_sub(1);
            let turn = self.replay.step(step).and_then(|s| s.decision.as_ref()).map_or(0, |d| d.turn);
            self.end(Some(Cut { cause: CutCause::Panic, step, turn, line_kind: None }));
        }
    }

    /// Moves to the next asked decision: the second seat of the same step, or the next step with
    /// one.
    fn step(&mut self, ov: &Overrides) {
        let more = self.visit.as_ref().map_or(false, |v| self.idx + 1 < v.asked.len());
        self.given += 1;
        if more {
            self.idx += 1;
        } else {
            self.advance_guarded(ov);
        }
    }

    fn pending_label(&self) -> Option<(u8, &SeatLabel)> {
        let v = self.visit.as_ref().filter(|_| self.live)?;
        let a = &v.asked[self.idx];
        Some((a.seat, &a.label))
    }

    fn result(&self, done: bool) -> RResult {
        let rec = self.replay.record();
        RResult { done, winner: rec.winner, turns: self.last_turn, cut: self.cut.is_some(), forfeit: rec.end == 1, episode: self.episode }
    }

    /// The seat's open observation at the pending decision (`seat` None: the pending seat); a game
    /// with no decision left gives zeros and `kind` 255.
    fn write(&self, slot: usize, seat: Option<u8>, out: DOpenOut<'_>) -> OpenEntries {
        let Some(v) = self.visit.as_ref().filter(|_| self.live) else {
            write_ended(out);
            return OpenEntries { kind: KIND_ENDED, ..OpenEntries::default() };
        };
        let a = &v.asked[self.idx];
        let who = seat.unwrap_or(a.seat) as usize;
        let kind = open_kind(a.open_kind);
        observe_open_into(&self.views[who], &v.truth[who], kind, out);
        let pairs = v.mask[who].iter().filter(|x| **x).count();
        OpenEntries {
            seat: who as u8,
            kind: kind.code(),
            slot: slot as i32,
            episode: self.episode,
            decision: self.given as i64,
            turn: self.views[who].turn,
            pending: (who == a.seat as usize) as u8,
            has_decision: (pairs >= 2) as u8,
        }
    }
}

/// The observation of a game with no decision left: every array 0.
fn write_ended(out: DOpenOut<'_>) {
    out.rows.fill(0.0);
    out.row_ids.fill(0);
    out.field.fill(0.0);
    out.positions.fill(0.0);
    out.pos_rows.fill(0);
    out.last.fill(0.0);
    out.last_ids.fill(0);
    out.context.fill(0.0);
    out.actions.fill(0.0);
    out.action_ids.fill(0);
    out.pair_mask.fill(0);
}

// ---------------------------------------------------------------------------------------------
// labels

/// The pending seat's labels of every game, flat [G, ...] arrays (`labels`), named and laid out as
/// in `docs/doubles-interface.md` section 5.3.
pub struct DReplayLabels<'a> {
    pub left_allowed: &'a mut [u8],
    pub right_allowed: &'a mut [u8],
    pub pair: &'a mut [i32],
    pub outcome: &'a mut [i8],
    pub forfeit: &'a mut [u8],
    pub rating: &'a mut [i16],
    pub format: &'a mut [u8],
    pub series_game: &'a mut [u8],
    pub completed: &'a mut [u8],
    pub team: &'a mut [i32],
}

impl DReplayLabels<'_> {
    fn games(&self) -> Result<usize, String> {
        let n = self.pair.len();
        let lens = [
            ("left_allowed", self.left_allowed.len(), N_SINGLE),
            ("right_allowed", self.right_allowed.len(), N_SINGLE),
            ("outcome", self.outcome.len(), 1),
            ("forfeit", self.forfeit.len(), 1),
            ("rating", self.rating.len(), 1),
            ("format", self.format.len(), 1),
            ("series_game", self.series_game.len(), 1),
            ("completed", self.completed.len(), 2),
            ("team", self.team.len(), 2),
        ];
        for (name, l, per) in lens {
            if l != n * per {
                return Err(format!("labels: {} has {} elements, need {} x {}", name, l, n, per));
            }
        }
        Ok(n)
    }
}

/// Owned label arrays (tests and tools), named as in `DReplayLabels`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DReplayLabelBufs {
    pub left_allowed: Vec<u8>,
    pub right_allowed: Vec<u8>,
    pub pair: Vec<i32>,
    pub outcome: Vec<i8>,
    pub forfeit: Vec<u8>,
    pub rating: Vec<i16>,
    pub format: Vec<u8>,
    pub series_game: Vec<u8>,
    pub completed: Vec<u8>,
    pub team: Vec<i32>,
}

impl DReplayLabelBufs {
    /// Zeroed arrays for `n` games.
    pub fn new(n: usize) -> DReplayLabelBufs {
        DReplayLabelBufs {
            left_allowed: vec![0; n * N_SINGLE],
            right_allowed: vec![0; n * N_SINGLE],
            pair: vec![0; n],
            outcome: vec![0; n],
            forfeit: vec![0; n],
            rating: vec![0; n],
            format: vec![0; n],
            series_game: vec![0; n],
            completed: vec![0; n * 2],
            team: vec![0; n * 2],
        }
    }

    /// The arrays as label output to write into.
    pub fn out(&mut self) -> DReplayLabels<'_> {
        DReplayLabels {
            left_allowed: &mut self.left_allowed,
            right_allowed: &mut self.right_allowed,
            pair: &mut self.pair,
            outcome: &mut self.outcome,
            forfeit: &mut self.forfeit,
            rating: &mut self.rating,
            format: &mut self.format,
            series_game: &mut self.series_game,
            completed: &mut self.completed,
            team: &mut self.team,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// report

/// What the environment counted. The walk's counts (decisions, classes, positions, filled-seat
/// checks, steps with nobody asked, cuts and the failures at the reader's last step) are those of
/// the walk so far: they start again at `reset`. The rest is fixed when the set is read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// the reader's version and its table of fill rules (id, text)
    pub version: String,
    pub fill_rules: Vec<(String, String)>,
    /// games in the selection
    pub games_read: usize,
    /// games held (not left out)
    pub games_kept: usize,
    /// reason to the games' numbers in the set
    pub left_out: BTreeMap<Left, Vec<u64>>,
    /// the causes of the games cut before their first asked decision
    pub cut_before_first: BTreeMap<CutCause, usize>,
    /// games cut after a decision was kept, by cause
    pub cut: BTreeMap<CutCause, usize>,
    /// the cuts' line kinds (an unplaced line) and builder error classes, as "cause word"; for cuts
    /// after a decision was kept, then for cuts before the first
    pub cut_kinds: BTreeMap<String, usize>,
    pub cut_before_first_kinds: BTreeMap<String, usize>,
    /// build, option, kind or label failures at the reader's last step of a game read to its end
    /// (cut)
    pub last_step_failures: u64,
    /// asked decisions: turn, replace at the end, replace in the middle
    pub decisions: [u64; 3],
    /// full, part, unseen
    pub classes: [u64; 3],
    /// of the unseen: widened by the filled-in rule
    pub widened: u64,
    /// positions of asked decisions: known (one single), unseen (every legal single), other
    pub positions: [u64; 3],
    /// filled seats whose label was checked
    pub filled_checks: u64,
    /// steps where nobody was asked
    pub steps_unasked: u64,
    /// sides with a member that never came out
    pub completed_sides: usize,
    /// the estimated memory the games hold (`Replay::approx_bytes`)
    pub approx_bytes: usize,
    /// games held that the walk so far has cut
    pub games_cut: usize,
    /// the record's `end` is a forfeit
    pub forfeit_games: usize,
    /// the record has no winner (a tie)
    pub no_winner_games: usize,
    /// ratings neither empty nor in 0..=32767
    pub rating_outside: usize,
    /// games read to their end with `end` 1 or 2 whose last step has no action line (an empty last
    /// turn or a replace owed, at the end of a turn or inside it)
    pub forfeit_no_action: usize,
    /// games with `end` 1 or 2 whose last decision was never played
    pub last_unplayed: usize,
    /// games whose record's winner differs from the result line the reader read
    pub winner_differs: usize,
    /// games with `end` 1 or 2 whose last turn is empty (the set manifest counts the same games)
    pub last_turn_empty: usize,
}

/// What the loader counted (fixed until the environment is dropped).
#[derive(Clone, Debug, Default)]
struct Loaded {
    games_read: usize,
    left_out: BTreeMap<Left, Vec<u64>>,
    cut_before_first: BTreeMap<CutCause, usize>,
    cut_before_first_kinds: BTreeMap<String, usize>,
    approx_bytes: usize,
}

fn cause_word(c: CutCause) -> String {
    match c {
        CutCause::Label(m) => format!("label {:?}", m).to_lowercase(),
        CutCause::FilledLabel(m) => format!("filled label {:?}", m).to_lowercase(),
        c => format!("{:?}", c).to_lowercase(),
    }
}

/// The word of a cut cause, as the report and the manifest write it.
pub fn cut_word(c: CutCause) -> String {
    cause_word(c)
}

fn kind_key(c: &Cut) -> Option<String> {
    c.line_kind.as_ref().map(|k| format!("{} {}", cause_word(c.cause), k))
}

// --------------------------------------------------------------------------------------------- the
// environment

/// The games of a replay set, each at its next asked decision (see the module documentation).
pub struct DReplays {
    games: Vec<RGame>,
    results: Vec<RResult>,
    episodes: Vec<u64>,
    held: Vec<bool>,
    pool: Arc<TeamPool>,
    workers: Option<Arc<Pool>>,
    loaded: Loaded,
}

/// Games per unit of work handed to a worker.
fn chunk_len(n: usize, threads: usize) -> usize {
    (n / (threads * 8)).clamp(1, 64)
}

/// Runs `f` on every element of `items` (with its index), on `pool` when given; each element is one
/// worker's alone.
fn each<T: Send>(items: &mut [T], pool: Option<&Pool>, f: impl Fn(usize, &mut T) + Sync) {
    let n = items.len();
    let Some(pool) = pool.filter(|p| p.threads() > 1 && n > 1) else {
        for (i, x) in items.iter_mut().enumerate() {
            f(i, x);
        }
        return;
    };
    let ch = chunk_len(n, pool.threads());
    let chunks = Chunks::new(n.div_ceil(ch));
    let sh = Shards::new(items);
    let job = |_: usize| {
        while let Some(c) = chunks.take() {
            let (a, b) = (c * ch, ((c + 1) * ch).min(n));
            // each chunk is handed out once: its elements are this worker's alone
            let part = unsafe { sh.part(a, b) };
            for (i, x) in part.iter_mut().enumerate() {
                f(a + i, x);
            }
        }
    };
    pool.run(&job);
}

/// A game as the loader opened it: kept, or left out with the cut that left it so.
type Opened = Result<RGame, (Left, Option<Cut>)>;

impl DReplays {
    /// The selected games of a set (`select` None: all, in set order) on `threads` threads.
    pub fn new(set: &ReplaySetIn, select: Option<&[usize]>, threads: usize) -> Result<DReplays, String> {
        DReplays::new_limited(set, select, threads, MAX_REPLAY_BYTES)
    }

    /// `new` with another memory limit (tests).
    pub fn new_limited(set: &ReplaySetIn, select: Option<&[usize]>, threads: usize, limit: usize) -> Result<DReplays, String> {
        let rs = match &set.ruleset {
            None => None,
            Some(name) => {
                let r = Ruleset::load(name)?;
                r.require(GameType::Doubles)?;
                Some(Arc::new(r))
            }
        };
        let pool = Arc::new(TeamPool::read_under(&set.teams_json, rs)?);
        DReplays::with_pool(pool, &set.games, select, threads, limit)
    }

    /// The games of a set over a team list already read (its `ruleset` gives the overrides).
    pub fn with_pool(pool: Arc<TeamPool>, games: &[Record], select: Option<&[usize]>, threads: usize, limit: usize) -> Result<DReplays, String> {
        if threads == 0 {
            return Err("threads: 0 (at least 1)".into());
        }
        let chosen: Vec<usize> = match select {
            None => (0..games.len()).collect(),
            Some(s) => {
                let mut seen = vec![false; games.len()];
                for &i in s {
                    if i >= games.len() {
                        return Err(format!("games: index {} is not a game of the set ({} games)", i, games.len()));
                    }
                    if seen[i] {
                        return Err(format!("games: index {} is given twice", i));
                    }
                    seen[i] = true;
                }
                s.to_vec()
            }
        };
        let mut inverse = vec![usize::MAX; pool.file_count];
        for (k, &f) in pool.file_index.iter().enumerate() {
            inverse[f] = k;
        }
        let workers = (threads > 1).then(|| Arc::new(Pool::new(threads)));
        let ov = pool.overrides();
        let mut kept: Vec<RGame> = Vec::new();
        let mut loaded = Loaded { games_read: chosen.len(), ..Loaded::default() };
        for round in chosen.chunks(LOAD_ROUND) {
            let mut opened: Vec<Option<Opened>> = (0..round.len()).map(|_| None).collect();
            each(&mut opened, workers.as_deref(), |i, o| {
                let ep = round[i];
                *o = Some(open_game(&games[ep], ep as u64, &pool, &inverse, ov));
            });
            for (i, o) in opened.into_iter().enumerate() {
                let ep = round[i] as u64;
                match o.expect("opened") {
                    Ok(g) => {
                        loaded.approx_bytes += g.replay.approx_bytes();
                        kept.push(g);
                    }
                    Err((l, c)) => {
                        loaded.left_out.entry(l).or_default().push(ep);
                        if let Some(c) = c {
                            *loaded.cut_before_first.entry(c.cause).or_default() += 1;
                            if let Some(k) = kind_key(&c) {
                                *loaded.cut_before_first_kinds.entry(k).or_default() += 1;
                            }
                        }
                    }
                }
            }
            if loaded.approx_bytes > limit {
                let mb = |b: usize| b.div_ceil(1 << 20);
                return Err(format!(
                    "memory: the first {} games kept of {} selected need about {} MB, above the limit of {} MB; pass games= to read fewer",
                    kept.len(),
                    chosen.len(),
                    mb(loaded.approx_bytes),
                    mb(limit)
                ));
            }
        }
        let episodes: Vec<u64> = kept.iter().map(|g| g.episode).collect();
        let held: Vec<bool> = kept.iter().map(|g| g.replay.record().held_out).collect();
        let results = kept.iter().map(|g| g.result(false)).collect();
        Ok(DReplays { games: kept, results, episodes, held, pool, workers, loaded })
    }

    /// Games held (left-out ones are not).
    pub fn len(&self) -> usize {
        self.games.len()
    }

    /// Whether no game is held.
    pub fn is_empty(&self) -> bool {
        self.games.is_empty()
    }

    /// The number of worker threads (1: the calling thread only).
    pub fn threads(&self) -> usize {
        self.workers.as_ref().map_or(1, |p| p.threads())
    }

    /// Sets the number of worker threads (at least 1).
    pub fn set_threads(&mut self, n: usize) {
        let t = n.max(1);
        if t != self.threads() {
            self.workers = (t > 1).then(|| Arc::new(Pool::new(t)));
        }
    }

    /// Per game: the pending seat and the kind (1 turn, 2 replace, 255 no decision left).
    pub fn pending(&self, seat: &mut [u8], kind: &mut [u8]) {
        for (g, x) in self.games.iter().enumerate() {
            match x.visit.as_ref().filter(|_| x.live) {
                Some(v) => {
                    let a = &v.asked[x.idx];
                    if let Some(s) = seat.get_mut(g) {
                        *s = a.seat;
                    }
                    if let Some(k) = kind.get_mut(g) {
                        *k = open_kind(a.open_kind).code();
                    }
                }
                None => {
                    if let Some(s) = seat.get_mut(g) {
                        *s = 0;
                    }
                    if let Some(k) = kind.get_mut(g) {
                        *k = KIND_ENDED;
                    }
                }
            }
        }
    }

    /// Every game's open observation, for its pending seat (`seat` None) or for `seat` in every
    /// game, as `DoublesEnv::observe_open`. Every check runs before the first write. Nothing
    /// changes.
    pub fn observe_open(&self, seat: Option<u8>, mut out: DOpenBatch<'_>, threads: Option<usize>) -> Result<(), String> {
        if let Some(s) = seat.filter(|&s| s > 1) {
            return Err(format!("observe_open: seat {} (0 or 1)", s));
        }
        let n = out.games()?;
        if n != self.len() {
            return Err(format!("observe_open: arrays for {} games, the environment has {}", n, self.len()));
        }
        for g in &self.games {
            if !g.live {
                continue;
            }
            let who = seat.unwrap_or_else(|| g.pending_label().map_or(0, |p| p.0)) as usize;
            open_ready(&g.views[who]).map_err(|e| format!("observe_open: game {} of the set: {}", g.episode, e))?;
        }
        let threads = threads.unwrap_or_else(|| self.threads()).max(1);
        let pool = self.workers.as_deref().filter(|_| threads > 1 && n >= 32);
        let games = &self.games;
        let fill = |a: usize, part: &mut DOpenBatch<'_>| {
            for i in 0..part.seat.len() {
                let e = games[a + i].write(a + i, seat, part.one(i));
                part.set(i, &e);
            }
        };
        let Some(pool) = pool else {
            fill(0, &mut out);
            return Ok(());
        };
        use obs::doubles::open::LENS;
        let ch = (n / (pool.threads() * 8)).clamp(8, 256);
        let chunks = Chunks::new(n.div_ceil(ch));
        let sh = (
            Shards::new(out.rows),
            Shards::new(out.row_ids),
            Shards::new(out.field),
            Shards::new(out.positions),
            Shards::new(out.pos_rows),
            Shards::new(out.last),
            Shards::new(out.last_ids),
            Shards::new(out.context),
            Shards::new(out.actions),
            Shards::new(out.action_ids),
            Shards::new(out.pair_mask),
        );
        let se = (
            Shards::new(out.seat),
            Shards::new(out.kind),
            Shards::new(out.slot),
            Shards::new(out.episode),
            Shards::new(out.decision),
            Shards::new(out.turn),
            Shards::new(out.pending),
            Shards::new(out.has_decision),
        );
        let job = |w: usize| {
            if w >= threads {
                return;
            }
            while let Some(c) = chunks.take() {
                let (a, b) = (c * ch, ((c + 1) * ch).min(n));
                let r = |k: usize| (a * LENS[k], b * LENS[k]);
                // each chunk is handed out once: these parts are this worker's alone
                let mut part = unsafe {
                    DOpenBatch {
                        rows: sh.0.part(r(0).0, r(0).1),
                        row_ids: sh.1.part(r(1).0, r(1).1),
                        field: sh.2.part(r(2).0, r(2).1),
                        positions: sh.3.part(r(3).0, r(3).1),
                        pos_rows: sh.4.part(r(4).0, r(4).1),
                        last: sh.5.part(r(5).0, r(5).1),
                        last_ids: sh.6.part(r(6).0, r(6).1),
                        context: sh.7.part(r(7).0, r(7).1),
                        actions: sh.8.part(r(8).0, r(8).1),
                        action_ids: sh.9.part(r(9).0, r(9).1),
                        pair_mask: sh.10.part(r(10).0, r(10).1),
                        seat: se.0.part(a, b),
                        kind: se.1.part(a, b),
                        slot: se.2.part(a, b),
                        episode: se.3.part(a, b),
                        decision: se.4.part(a, b),
                        turn: se.5.part(a, b),
                        pending: se.6.part(a, b),
                        has_decision: se.7.part(a, b),
                    }
                };
                fill(a, &mut part);
            }
        };
        pool.run(&job);
        Ok(())
    }

    /// The pending seat's labels of every game; a game with no decision left gives zeros and `pair`
    /// -1.
    pub fn labels(&self, out: &mut DReplayLabels<'_>) -> Result<(), String> {
        let n = out.games()?;
        if n != self.len() {
            return Err(format!("labels: arrays for {} games, the environment has {}", n, self.len()));
        }
        for (g, x) in self.games.iter().enumerate() {
            let la = &mut out.left_allowed[g * N_SINGLE..(g + 1) * N_SINGLE];
            let ra = &mut out.right_allowed[g * N_SINGLE..(g + 1) * N_SINGLE];
            let Some((seat, l)) = x.pending_label() else {
                la.fill(0);
                ra.fill(0);
                out.pair[g] = -1;
                out.outcome[g] = 0;
                out.forfeit[g] = 0;
                out.rating[g] = 0;
                out.format[g] = 0;
                out.series_game[g] = 0;
                out.completed[2 * g..2 * g + 2].fill(0);
                out.team[2 * g..2 * g + 2].fill(0);
                continue;
            };
            for a in 0..N_SINGLE {
                la[a] = l.left[a] as u8;
                ra[a] = l.right[a] as u8;
            }
            out.pair[g] = l.pair.map_or(-1, |p| p as i32);
            let sg = seat_game(x.replay.record(), seat, x.replay.completed());
            out.outcome[g] = sg.outcome;
            out.forfeit[g] = sg.forfeit;
            out.rating[g] = sg.rating;
            out.format[g] = sg.format;
            out.series_game[g] = sg.series_game;
            out.completed[2 * g..2 * g + 2].copy_from_slice(&sg.completed);
            out.team[2 * g..2 * g + 2].copy_from_slice(&sg.team);
        }
        Ok(())
    }

    /// Every game with a decision left moves to its next asked decision; `results` holds `done` for
    /// the games this step ended.
    pub fn step(&mut self) -> Result<(), String> {
        let ov = self.pool.overrides();
        let pool = self.workers.clone();
        let live: Vec<bool> = self.games.iter().map(|g| g.live).collect();
        each(&mut self.games, pool.as_deref(), |_, g| {
            if g.live {
                g.step(ov);
            }
        });
        for (g, x) in self.games.iter().enumerate() {
            self.results[g] = x.result(live[g] && !x.live);
        }
        Ok(())
    }

    /// One entry per game.
    pub fn results(&self) -> &[RResult] {
        &self.results
    }

    /// Per game, the file index of side 1's team and side 2's ([G, 2]).
    pub fn team_ids(&self, out: &mut [i32]) {
        for (g, x) in self.games.iter().enumerate() {
            let t = x.replay.record().teams;
            if let Some(o) = out.get_mut(2 * g..2 * g + 2) {
                o[0] = t[0] as i32;
                o[1] = t[1] as i32;
            }
        }
    }

    /// Every game back to its first asked decision; the walk's counts start again.
    pub fn reset(&mut self) -> Result<(), String> {
        let ov = self.pool.overrides();
        let pool = self.workers.clone();
        each(&mut self.games, pool.as_deref(), |_, g| {
            g.restart();
            g.advance_guarded(ov);
        });
        self.results = self.games.iter().map(|g| g.result(false)).collect();
        Ok(())
    }

    /// Each game's number in the set.
    pub fn episodes(&self) -> &[u64] {
        &self.episodes
    }

    /// Each game's `held_out` flag from its record.
    pub fn held_out(&self) -> &[bool] {
        &self.held
    }

    /// The game kept at `g`: the reader's record of it (tools).
    pub fn replay(&self, g: usize) -> &Replay {
        &self.games[g].replay
    }

    /// The pending decision's step of game `g`, built (None: no decision left).
    pub fn visit(&self, g: usize) -> Option<&Visit> {
        self.games[g].visit.as_ref().filter(|_| self.games[g].live)
    }

    /// The cut of game `g`, once it happened.
    pub fn cut(&self, g: usize) -> Option<&Cut> {
        self.games[g].cut.as_ref()
    }

    /// What the environment counted so far.
    pub fn report(&self) -> Report {
        let l = &self.loaded;
        let mut r = Report {
            version: ingest::VERSION.to_string(),
            fill_rules: ingest::FILL_RULES.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
            games_read: l.games_read,
            games_kept: self.games.len(),
            left_out: l.left_out.clone(),
            cut_before_first: l.cut_before_first.clone(),
            cut_before_first_kinds: l.cut_before_first_kinds.clone(),
            approx_bytes: l.approx_bytes,
            ..Report::default()
        };
        for g in &self.games {
            let w = &g.walk;
            for k in 0..3 {
                r.decisions[k] += w.decisions[k];
                r.classes[k] += w.classes[k];
                r.positions[k] += w.positions[k];
            }
            r.widened += w.widened;
            r.filled_checks += w.filled_checks;
            r.steps_unasked += w.steps_unasked;
            r.last_step_failures += w.last_step_failures;
            if let Some(c) = &g.cut {
                r.games_cut += 1;
                *r.cut.entry(c.cause).or_default() += 1;
                if let Some(k) = kind_key(c) {
                    *r.cut_kinds.entry(k).or_default() += 1;
                }
            }
            let rp = &g.replay;
            let rec = rp.record();
            r.completed_sides += rp.completed().iter().filter(|x| **x).count();
            r.forfeit_games += (rec.end == 1) as usize;
            r.no_winner_games += (rec.winner == -1) as usize;
            r.rating_outside += rec.rating.iter().filter(|&&x| x != -1 && !(0..=32767).contains(&x)).count();
            let quit = rec.end == 1 || rec.end == 2;
            r.forfeit_no_action += (quit && rp.read_to_end() && !rp.last_step_acted()) as usize;
            let last = rp.step(rp.steps() - 1).and_then(|s| s.decision.as_ref());
            r.last_unplayed += (quit && last.map_or(false, |d| !d.played)) as usize;
            r.winner_differs += rp.read_result().map_or(false, |w| w != rec.winner) as usize;
            r.last_turn_empty += (quit && rp.last_turn_empty()) as usize;
        }
        r
    }

    /// The one-turn check over every game kept, in game order.
    pub fn turn_check(&self, samples: u32, seed: u64) -> Vec<TurnRow> {
        self.turn_check_games(samples, seed).into_iter().flatten().collect()
    }

    /// `turn_check` per game.
    pub fn turn_check_games(&self, samples: u32, seed: u64) -> Vec<Vec<TurnRow>> {
        let mut out: Vec<Vec<TurnRow>> = vec![Vec::new(); self.games.len()];
        let ov = self.pool.overrides();
        let games = &self.games;
        each(&mut out, self.workers.as_deref(), |g, o| {
            let x = &games[g];
            *o = catch_unwind(AssertUnwindSafe(|| one_turn(&x.replay, ov, samples, seed, x.episode))).unwrap_or_default();
        });
        out
    }

    /// The State of game `g`'s pending decision (tools).
    pub fn state(&self, g: usize) -> Option<&State> {
        self.visit(g).map(|v| &*v.state)
    }

    /// The pair mask of `seat` at game `g`'s pending decision.
    pub fn pair_mask(&self, g: usize, seat: usize) -> Option<&[bool; N_PAIRS]> {
        self.visit(g).map(|v| &v.mask[seat.min(1)])
    }
}

/// A recorded engine game as the writer's lines (`HpMode`), without the kinds the reader ignores:
/// the lines of a set record (tools and tests).
pub fn trace_lines(t: &super::Trace, teams: [&[cg_engine::sim::MonSpec]; 2], picks: [[u8; 4]; 2], mode: ingest::write::HpMode) -> Vec<String> {
    let mut w = ingest::write::Writer::new(teams, picks, mode);
    let mut out: Vec<ingest::line::Line> = w.start(&t.start.0, &t.start.1);
    for s in &t.steps {
        out.extend(w.step(&s.choices, &s.rows, &s.after));
    }
    out.iter().filter(|l| !l.is_ignored()).map(|l| l.to_string()).collect()
}

/// Opens one game: its teams, the reader, and the walk to its first asked decision.
fn open_game(rec: &Record, episode: u64, pool: &TeamPool, inverse: &[usize], ov: &Overrides) -> Opened {
    let team = |t: u32| -> Result<usize, Left> {
        let t = t as usize;
        if t >= inverse.len() {
            return Err(Left::TeamNumber);
        }
        match inverse[t] {
            usize::MAX => Err(Left::TeamRefused),
            k => Ok(k),
        }
    };
    let ids = match (team(rec.teams[0]), team(rec.teams[1])) {
        (Ok(a), Ok(b)) => [a, b],
        (a, b) => {
            let why = a.err().into_iter().chain(b.err()).min().expect("a reason");
            // a line that does not parse and a refused log come before the teams
            let blank = Default::default();
            return match Replay::open_why(rec, [&blank, &blank], ov) {
                Err((l @ (Left::Unparsed | Left::Illusion | Left::AllySwitch), c)) => Err((l, c)),
                _ => Err((why, None)),
            };
        }
    };
    let replay = Replay::open_why(rec, [&pool.teams[ids[0]], &pool.teams[ids[1]]], ov)?;
    let mut g = RGame::new(replay, episode);
    g.advance_guarded(ov);
    if g.live {
        return Ok(g);
    }
    match g.cut.take() {
        Some(c) => Err((Left::CutBeforeFirst, Some(c))),
        None => Err((Left::NoDecision, None)),
    }
}
