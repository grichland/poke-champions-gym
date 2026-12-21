//! A caller's scorer for `lookahead` (`contracts/SCORER.md`): asked about positions seen from our
//! seat, it gives each a value for us and the odds of the opponent's 14 actions
//! (`contracts/MODEL.md` section 5).
//!
//! - Positions: per world, the scorer's `history` earlier requests of ours in this battle and its
//!   root (our Battle at each request, as the environment gave it, with the world's builds as the
//!   truth), then for each of our actions against each of the world's opposing choices the position
//!   reached: the step, and every replacement it leaves pending played on, ours and theirs, to our
//!   next turn request. A step's events go to a copy of our Battle as a seat's Builder takes them
//!   (`views::Views`, rows delivered at once, the next request as the environment sends it), so a
//!   leaf's arrays are those `tensors(battle, opp_sets=...)` gives for that Battle with the world's
//!   three as the opponent's sets.
//! - A finished game is not asked: a win is the top of the scale, a loss the bottom, anything else
//!   the middle.
//! - Root odds onto a world's choices (`reply_odds`): each choice takes the odds of its action in
//!   our observation (`labels::opp_entries`, the labels' rule), shared evenly by choices of the
//!   same action; the rest is dropped and the remainder renormalised; nothing left: all equal.
//! - An action's score in a world (`blended`): blend x the odds-weighted mean of its values against
//!   the choices + (1 - blend) x its value against the worst choice; failed steps are left out.
//! - Deeper (depth 2..4, `LookaheadPlayer::scored`): one batch per searched turn (`Batch::call`,
//!   `Batch::offset`), its positions related to the earlier calls by `Position::level` and
//!   `Position::parent`; the scorer may also give our own actions' odds
//!   (`Scorer::score_with_ours`).
//! - Team preview (`Batch::preview`): one position per (our option, their world), each our Battle
//!   at our first turn request (`turn_one`), roots of no search; see `LookaheadPlayer`'s preview.

use crate::batch::{battle_options, each_turn_action};
use crate::from_battle::{items_may_move, opp_spec, OppGuess};
use crate::observe::ObsArrays;
use crate::views::Views;
use battle::{Battle, Builder, ReqKind};
use cg_engine::sim::outcome::{Outcomes, Seeded};
use cg_engine::sim::state::{State, Winner, SINGLES_TEAM as TEAM};
use cg_engine::sim::{Choice, Kind, MonSpec, Row};
use emit::{Emitter, Seats};

/// The opponent's actions in an observation (MODEL.md section 5).
pub const N_OPP: usize = obs::OPP_ACTIONS;

/// One position of a batch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    /// index of its world in `Batch::worlds`
    pub world: u16,
    /// a world's root: our Battle at the decision
    pub root: bool,
    /// batch index of its world's root
    pub root_index: u32,
    /// a leaf: index into our searched actions (`notes.search.actions`); -1 at a root
    pub ours: i16,
    /// a leaf: index into the world's choices (`notes.search.worlds[w].theirs`); -1 at a root
    pub theirs: i16,
    /// a leaf: our action (0..10) and their choice as an action of the root's observation (0..13);
    /// -1 at a root
    pub our_action: i8,
    pub their_action: i8,
    /// an earlier request of ours in this battle (oldest first, before its world's root); not read
    /// back
    pub history: bool,
    /// a leaf: replacement steps played on after the step (0: none)
    pub after: u8,
    /// our replace request inside a line (played on after the step), in the environment's order;
    /// not read back
    pub between: bool,
    /// a leaf or a `between` position: the index of the last `between` position before it in its
    /// line (-1: none); following `prev` gives our replace requests between the root and the leaf,
    /// latest first
    pub prev: i32,
    /// our turns searched to reach it: 0 a history entry or a root, 1 a leaf of the root's lines
    /// (or a `between` position in one), d a position of the d-th call (depth 2 and up)
    pub level: u8,
    /// level 2 and up: the position of ours it was reached from by one searched turn, as its
    /// decision index (its call's `Batch::offset` + its index in that call); -1 at levels 0 and 1
    pub parent: i32,
}

/// The positions of one decision, every world's root and leaves, with their observation arrays.
#[derive(Clone, Debug)]
pub struct Batch {
    /// `Battle::key` of the battle (a scorer serving several battles keeps them apart by it)
    pub battle_key: u64,
    /// the Battle's turn at the decision
    pub turn: u16,
    /// the world ids, `worlds::World::id`
    pub worlds: Vec<String>,
    /// every position, in batch order
    pub positions: Vec<Position>,
    /// one entry per position, in `positions` order
    pub obs: ObsArrays,
    /// the call of this decision, 1 first (depth d: at most d calls, one per searched turn)
    pub call: u8,
    /// the decision index of this batch's first position: the number of positions in the decision's
    /// earlier calls (0 in the first); position i of this batch is the decision's position `offset
    /// + i`
    pub offset: u32,
    /// a team preview's batch (`LookaheadPlayer`'s preview with a scorer, contracts/SCORER.md
    /// section 2.2): one position per (our option, their world), each our Battle at our first turn
    /// request
    pub preview: bool,
}

impl Batch {
    /// The number of positions.
    pub fn len(&self) -> usize {
        self.positions.len()
    }
    /// Whether the batch holds no position.
    pub fn is_empty(&self) -> bool {
        self.positions.is_empty()
    }
}

/// A caller's scorer: a batch of positions in; per position a value (`values`, [N]) and the odds of
/// the opponent's 14 actions (`odds`, [N, 14], read at the roots and at the positions searched
/// further). Both arrays arrive zeroed. Optionally (`score_with_ours`) the odds of our own actions
/// too.
pub trait Scorer: Send {
    /// (bottom, top) of the value scale: a lost game is the bottom, a won one the top.
    fn scale(&self) -> (f64, f64);
    /// Fills `values` [N] and `odds` [N, 14] for the batch's positions; an error fails the call.
    fn score(&mut self, batch: &Batch, values: &mut [f32], odds: &mut [f32]) -> Result<(), String>;
    /// `score`, and also our own actions' odds `ours` [N, 14] in our observation's numbering (the
    /// entries of `mask`), arriving zeroed; true when it gave them. The search calls this one; the
    /// default calls `score` and gives none (false). Read only where depth 3 and up keeps our best
    /// actions (`keepours`).
    fn score_with_ours(&mut self, batch: &Batch, values: &mut [f32], odds: &mut [f32], ours: &mut [f32]) -> Result<bool, String> {
        let _ = ours;
        self.score(batch, values, odds).map(|_| false)
    }
    /// Earlier requests of ours wanted before each world's root (0: none).
    fn history(&self) -> usize {
        0
    }
    /// The last call was stopped by the caller (Python's KeyboardInterrupt or SystemExit): not a
    /// failure, not counted.
    fn interrupted(&self) -> bool {
        false
    }
    /// The scorer's own notes on its last call, a JSON text (`notes.search.scorer.notes`).
    fn notes(&mut self) -> Option<String> {
        None
    }
    /// The memory one of its calls takes per position of the batch, in bytes, beside the batch the
    /// search holds (its copies of the arrays, its working memory): what `memory_mb` counts for the
    /// scorer (contracts/SCORER.md section 2.1 step 10). Default 0 (a scorer that reads the batch
    /// in place).
    fn position_bytes(&self) -> usize {
        0
    }
}

/// The bytes of one position's arrays in an `ObsArrays` (every array's share of one entry).
pub const ARRAY_BYTES: usize = {
    use crate::observe::{ROWS_LEN, ROW_IDS_LEN};
    ROWS_LEN * 4 + ROW_IDS_LEN * 4 + obs::FIELD * 4 + obs::LAST * 4 + obs::LAST_IDS * 4 + obs::MASK + N_OPP * 4 + obs::PREVIEW * 4 + obs::PREVIEW + 1 + 1 + 8 + 4
};

/// The value of a finished game on the scale: top for a win of side `us`, bottom for a loss, the
/// middle otherwise (a tie).
pub fn end_value(st: &State, us: usize, scale: (f64, f64)) -> f64 {
    match st.winner {
        Winner::Side(s) if s as usize == us => scale.1,
        Winner::Side(_) => scale.0,
        _ => 0.5 * (scale.0 + scale.1),
    }
}

/// The opponent's three of a world as the State has them (`state_from_battle`'s rule): their sets
/// by preview slot and their preview slots in the State's team order (the lead first).
pub fn world_team(b: &Battle, guesses: &[OppGuess]) -> Result<([MonSpec; 6], [u8; TEAM]), String> {
    if guesses.len() != TEAM {
        return Err(format!("{} opposing Pokémon given, need three", guesses.len()));
    }
    let opp = &b.sides[1];
    let mut slots: Vec<u8> = guesses.iter().map(|g| g.slot).collect();
    if let Some(lead) = (0..6u8).find(|&i| opp.team[i as usize].was_lead) {
        if let Some(k) = slots.iter().position(|&x| x == lead) {
            slots.swap(0, k);
        }
    }
    let free = items_may_move(b);
    let mut team = [MonSpec::default(); 6];
    let mut rej = Vec::new();
    for g in guesses {
        team[g.slot as usize % 6] = opp_spec(&opp.team[g.slot as usize % 6], g, &mut rej, false, free)?;
    }
    Ok((team, [slots[0], slots[1], slots[2]]))
}

/// Our seat's view at the root of a world: our Battle at its open request (`kind`) as a Builder,
/// the emitter of the world's State (seat 0 in it) and the world's three as the opponent's truth.
/// Rows reach the Builder at once (a replace request sees the rows of its turn).
pub fn root_views(b: &Battle, kind: ReqKind, st: &State, team: &[MonSpec; 6], picks: [u8; TEAM]) -> Views {
    root_views_in(b, kind, st, team, picks, true)
}

/// `root_views` in an order of the environment: `rows_first` false, the live order (a replace
/// request before the rows of its turn; they reach the Battle at the next turn request).
pub fn root_views_in(b: &Battle, kind: ReqKind, st: &State, team: &[MonSpec; 6], picks: [u8; TEAM], rows_first: bool) -> Views {
    let mut seats = Seats::new("scorer".into(), false);
    seats.replace_before_rows = !rows_first;
    seats.builders[0] = Builder { battle: *b, request: Some((0, kind)), ..Builder::default() };
    seats.emitter = Emitter::new(st);
    let mut v = Views::live(seats, 0, kind, 0);
    let k = if kind == ReqKind::Replace { Kind::Replace } else { Kind::Turn };
    v.opts[0] = battle_options(b, k);
    let mut any = false;
    each_turn_action(&v.opts[0], |_| any = true);
    if !any {
        v.opts[0] = st.options()[0];
    }
    v.truth = Some(([[MonSpec::default(); 6], *team], [[0, 1, 2], picks]));
    v
}

/// Our Battle at our first turn request of a game, from our Battle at team preview `b`: our picks
/// `ours` (lead first) given, the game started from our team as the Battle holds it
/// (`from_battle::own_spec`) and the opponent's sets `team` (by preview slot) with their picks
/// `picks` (lead first), the leads' entry rows (drawn from `seed`: the engine draws only what the
/// leads' entry effects draw) given to our seat, then the turn-1 request, as the environment sends
/// them. Also the State at that request.
pub fn turn_one(b: &Battle, ours: [u8; TEAM], team: &[MonSpec; 6], picks: [u8; TEAM], seed: u64) -> Result<(Battle, State), String> {
    let mut own = [MonSpec::default(); 6];
    for (i, o) in own.iter_mut().enumerate().take((b.n_own as usize).min(6)) {
        *o = crate::from_battle::own_spec(b, i, None);
    }
    let mut rows = Vec::with_capacity(32);
    let st = State::start_logged([&own[..], &team[..]], [ours, picks], &mut Seeded::new(seed), &mut rows)?;
    let mut seats = Seats::new("scorer".into(), false);
    seats.builders[0] = Builder { battle: *b, ..Builder::default() };
    seats.picks(0, ours);
    seats.leads(&rows, &st);
    seats.request(0, ReqKind::Turn, None, emit::screen_offer(&st, 0));
    Ok((seats.builders[0].battle, st))
}

/// One step of a world from its root: our choice and theirs, the step's events to our view, the
/// next request. Returns the State and view reached.
pub fn leaf(root: &Views, st: &State, ch: [Option<Choice>; 2], seed: u64, rows: &mut Vec<Row>) -> Result<(State, Views), String> {
    leaf_with(root, st, ch, &mut Seeded::new(seed), rows)
}

/// `leaf` with any outcome source.
pub fn leaf_with<O: Outcomes>(root: &Views, st: &State, ch: [Option<Choice>; 2], r: &mut O, rows: &mut Vec<Row>) -> Result<(State, Views), String> {
    let mut v = root.clone();
    let mut s = *st;
    v.step(&mut s, r, ch, rows)?;
    Ok((s, v))
}

/// Entry `i` of `out`: our arrays at a request of ours, Battle `b` as the environment gave it, with
/// the world's three (`team`, `picks`) as the truth; `mask` the Battle's legal actions, `kind` 1 or
/// 2, `seat` 0, `decision` -1 (a root or a history entry).
pub fn observe_request(b: &Battle, kind: ReqKind, team: &[MonSpec; 6], picks: [u8; TEAM], out: &mut ObsArrays, i: usize) {
    ensure(out, i + 1);
    let t = obs::Truth::of(team, picks);
    let opts = battle_options(b, if kind == ReqKind::Replace { Kind::Replace } else { Kind::Turn });
    let mut o = out.batch();
    crate::observe::observe_one(&mut o, i, b, kind, Some(t), None, Some(&opts), None, true);
    o.seat[i] = 0;
    o.kind[i] = if kind == ReqKind::Replace { crate::observe::KIND_REPLACE } else { crate::observe::KIND_TURN };
    o.decision[i] = -1;
}

/// Entry `i` of `out`: seat 0's arrays in view `v` with the world's three as the truth (no engine
/// prior: `opp_prior` as `tensors(battle, opp_sets=...)` computes it). `seat` 0 and `decision` -1;
/// `kind` 1 or 2 at a request, 3 (`KIND_NONE`, `mask` 0) when we are not asked.
pub fn observe(v: &Views, out: &mut ObsArrays, i: usize) -> Result<(), String> {
    ensure(out, i + 1);
    let mut o = out.batch();
    v.observe(0, &mut o, i, true, true, None, None)?;
    o.decision[i] = -1;
    o.seat[i] = 0;
    Ok(())
}

/// A world's reply odds over its choices: each choice takes the odds of its action (`entries`,
/// 0..13), shared evenly by the choices of the same action; odds that are not finite or below 0
/// count 0; the rest renormalised; when nothing is left, all equal.
pub fn reply_odds(odds: &[f32], entries: &[i8]) -> Vec<f64> {
    let n = entries.len();
    let mut count = [0u32; N_OPP];
    for &e in entries {
        if (0..N_OPP as i8).contains(&e) {
            count[e as usize] += 1;
        }
    }
    let mut p: Vec<f64> = entries
        .iter()
        .map(|&e| match usize::try_from(e).ok().filter(|&e| e < N_OPP).map(|e| (e, odds.get(e).copied().unwrap_or(0.0) as f64)) {
            Some((e, x)) if x.is_finite() && x > 0.0 => x / count[e] as f64,
            _ => 0.0,
        })
        .collect();
    let s: f64 = p.iter().sum();
    if s > 0.0 && s.is_finite() {
        p.iter_mut().for_each(|x| *x /= s);
    } else if n > 0 {
        p.iter_mut().for_each(|x| *x = 1.0 / n as f64);
    }
    p
}

/// An action's score in a world from its values against the choices (`row`, NaN: failed) and the
/// choices' odds: blend x the odds-weighted mean + (1 - blend) x the worst value, over the choices
/// that did not fail (their odds renormalised; all 0: equal). None when every one failed.
pub fn blended(row: &[f64], p: &[f64], blend: f64) -> Option<f64> {
    let ok: Vec<usize> = (0..row.len()).filter(|&j| !row[j].is_nan()).collect();
    if ok.is_empty() {
        return None;
    }
    let w: f64 = ok.iter().map(|&j| p.get(j).copied().unwrap_or(0.0)).sum();
    let mean = if w > 0.0 { ok.iter().map(|&j| p[j] * row[j]).sum::<f64>() / w } else { ok.iter().map(|&j| row[j]).sum::<f64>() / ok.len() as f64 };
    let worst = ok.iter().map(|&j| row[j]).fold(f64::INFINITY, f64::min);
    Some(blend * mean + (1.0 - blend) * worst)
}

/// A reference scorer for tests and plumbing checks, not a player: material from the arrays (per
/// side, each brought Pokémon's HP fraction, F3-1, plus one for each one standing, G1-4), ours less
/// theirs over 6, so -1..1; uniform odds over the opponent's live actions (`opp_prior` above 0).
/// `history`: earlier requests asked for (not read).
#[derive(Clone, Debug, Default)]
pub struct Material {
    /// earlier requests asked for per world
    pub history: usize,
}

impl Scorer for Material {
    fn scale(&self) -> (f64, f64) {
        (-1.0, 1.0)
    }
    fn history(&self) -> usize {
        self.history
    }
    fn score(&mut self, batch: &Batch, values: &mut [f32], odds: &mut [f32]) -> Result<(), String> {
        let hp = feature("F3-1").offset;
        let (own, opp) = (feature("G1-4.1").offset, feature("G1-4.2").offset);
        let o = &batch.obs;
        for i in 0..batch.len() {
            let rows = &o.rows[i * crate::observe::ROWS_LEN..(i + 1) * crate::observe::ROWS_LEN];
            let side = |r0: usize| (r0..r0 + 3).map(|r| rows[r * obs::ROW + hp].max(0.0)).sum::<f32>();
            let f = &o.field[i * obs::FIELD..(i + 1) * obs::FIELD];
            let m = (side(0) + 3.0 * f[own]) - (side(3) + 3.0 * f[opp]);
            values[i] = (m / 6.0).clamp(-1.0, 1.0);
            let q = &o.opp_prior[i * N_OPP..(i + 1) * N_OPP];
            let live = q.iter().filter(|x| **x > 0.0).count().max(1) as f32;
            for k in 0..N_OPP {
                odds[i * N_OPP + k] = if q[k] > 0.0 { 1.0 / live } else { 0.0 };
            }
        }
        Ok(())
    }
}

/// A feature of the layout by id.
pub fn feature(id: &str) -> &'static obs::layout::Feature {
    obs::layout::FEATURES.iter().find(|f| f.id == id).unwrap_or_else(|| panic!("no feature {}", id))
}

/// Room for at least `n` entries in `o` (grown by doubling).
pub fn ensure(o: &mut ObsArrays, n: usize) {
    if o.seat.len() >= n {
        return;
    }
    let m = n.max(2 * o.seat.len());
    use crate::observe::{ROWS_LEN, ROW_IDS_LEN};
    o.rows.resize(m * ROWS_LEN, 0.0);
    o.row_ids.resize(m * ROW_IDS_LEN, 0);
    o.field.resize(m * obs::FIELD, 0.0);
    o.last.resize(m * obs::LAST, 0.0);
    o.last_ids.resize(m * obs::LAST_IDS, 0);
    o.mask.resize(m * obs::MASK, 0);
    o.opp_prior.resize(m * N_OPP, 0.0);
    o.opp_preview.resize(m * obs::PREVIEW, 0);
    o.opp_preview_seen.resize(m * obs::PREVIEW, 0);
    o.seat.resize(m, 0);
    o.kind.resize(m, 0);
    o.decision.resize(m, 0);
    o.set_fallbacks.resize(m, 0);
}

/// Keeps the first `n` entries of `o`.
pub fn truncate(o: &mut ObsArrays, n: usize) {
    use crate::observe::{ROWS_LEN, ROW_IDS_LEN};
    o.rows.truncate(n * ROWS_LEN);
    o.row_ids.truncate(n * ROW_IDS_LEN);
    o.field.truncate(n * obs::FIELD);
    o.last.truncate(n * obs::LAST);
    o.last_ids.truncate(n * obs::LAST_IDS);
    o.mask.truncate(n * obs::MASK);
    o.opp_prior.truncate(n * N_OPP);
    o.opp_preview.truncate(n * obs::PREVIEW);
    o.opp_preview_seen.truncate(n * obs::PREVIEW);
    o.seat.truncate(n);
    o.kind.truncate(n);
    o.decision.truncate(n);
    o.set_fallbacks.truncate(n);
}

/// Keeps the first `n` entries of `o` and gives back the memory past them (a part built with room
/// to grow, before `concat` copies it: the copy then never stands beside spare room).
pub fn shrink(o: &mut ObsArrays, n: usize) {
    truncate(o, n);
    o.rows.shrink_to_fit();
    o.row_ids.shrink_to_fit();
    o.field.shrink_to_fit();
    o.last.shrink_to_fit();
    o.last_ids.shrink_to_fit();
    o.mask.shrink_to_fit();
    o.opp_prior.shrink_to_fit();
    o.opp_preview.shrink_to_fit();
    o.opp_preview_seen.shrink_to_fit();
    o.seat.shrink_to_fit();
    o.kind.shrink_to_fit();
    o.decision.shrink_to_fit();
    o.set_fallbacks.shrink_to_fit();
}

/// The first `n` entries of each of `parts`, one part after the other, in one `ObsArrays`; the
/// parts are copied side by side on `pool`'s threads when one is given.
pub fn concat(parts: &[(&ObsArrays, usize)], pool: Option<&crate::pool::Pool>) -> ObsArrays {
    use crate::observe::{ROWS_LEN, ROW_IDS_LEN};
    use crate::pool::{Chunks, Shards};
    let total: usize = parts.iter().map(|p| p.1).sum();
    let mut out = ObsArrays::new(total);
    let mut starts = Vec::with_capacity(parts.len());
    let mut a = 0;
    for p in parts {
        starts.push(a);
        a += p.1;
    }
    let o = &mut out;
    let sh = (
        Shards::new(&mut o.rows),
        Shards::new(&mut o.row_ids),
        Shards::new(&mut o.field),
        Shards::new(&mut o.last),
        Shards::new(&mut o.last_ids),
        Shards::new(&mut o.mask),
        Shards::new(&mut o.opp_prior),
        Shards::new(&mut o.opp_preview),
        Shards::new(&mut o.opp_preview_seen),
        Shards::new(&mut o.seat),
        Shards::new(&mut o.kind),
        Shards::new(&mut o.decision),
        Shards::new(&mut o.set_fallbacks),
    );
    let next = Chunks::new(parts.len());
    let job = |_: usize| {
        while let Some(i) = next.take() {
            let (src, n) = parts[i];
            let (a, b) = (starts[i], starts[i] + n);
            // SAFETY: the parts' entries a..b do not overlap, and `out` outlives the job
            unsafe {
                sh.0.part(a * ROWS_LEN, b * ROWS_LEN).copy_from_slice(&src.rows[..n * ROWS_LEN]);
                sh.1.part(a * ROW_IDS_LEN, b * ROW_IDS_LEN).copy_from_slice(&src.row_ids[..n * ROW_IDS_LEN]);
                sh.2.part(a * obs::FIELD, b * obs::FIELD).copy_from_slice(&src.field[..n * obs::FIELD]);
                sh.3.part(a * obs::LAST, b * obs::LAST).copy_from_slice(&src.last[..n * obs::LAST]);
                sh.4.part(a * obs::LAST_IDS, b * obs::LAST_IDS).copy_from_slice(&src.last_ids[..n * obs::LAST_IDS]);
                sh.5.part(a * obs::MASK, b * obs::MASK).copy_from_slice(&src.mask[..n * obs::MASK]);
                sh.6.part(a * N_OPP, b * N_OPP).copy_from_slice(&src.opp_prior[..n * N_OPP]);
                sh.7.part(a * obs::PREVIEW, b * obs::PREVIEW).copy_from_slice(&src.opp_preview[..n * obs::PREVIEW]);
                sh.8.part(a * obs::PREVIEW, b * obs::PREVIEW).copy_from_slice(&src.opp_preview_seen[..n * obs::PREVIEW]);
                sh.9.part(a, b).copy_from_slice(&src.seat[..n]);
                sh.10.part(a, b).copy_from_slice(&src.kind[..n]);
                sh.11.part(a, b).copy_from_slice(&src.decision[..n]);
                sh.12.part(a, b).copy_from_slice(&src.set_fallbacks[..n]);
            }
        }
    };
    match pool {
        Some(p) if parts.len() > 1 => p.run(&job),
        _ => job(0),
    }
    out
}

/// Entries `i` and `j` of `o` are the same arrays, bit for bit.
pub fn same_entry(o: &ObsArrays, i: usize, j: usize) -> bool {
    use crate::observe::{ROWS_LEN, ROW_IDS_LEN};
    fn eq<T: Copy + PartialEq>(v: &[T], len: usize, i: usize, j: usize) -> bool {
        v[i * len..(i + 1) * len] == v[j * len..(j + 1) * len]
    }
    fn eqf(v: &[f32], len: usize, i: usize, j: usize) -> bool {
        v[i * len..(i + 1) * len].iter().zip(&v[j * len..(j + 1) * len]).all(|(a, b)| a.to_bits() == b.to_bits())
    }
    eqf(&o.rows, ROWS_LEN, i, j)
        && eqf(&o.field, obs::FIELD, i, j)
        && eqf(&o.last, obs::LAST, i, j)
        && eqf(&o.opp_prior, N_OPP, i, j)
        && eq(&o.row_ids, ROW_IDS_LEN, i, j)
        && eq(&o.last_ids, obs::LAST_IDS, i, j)
        && eq(&o.mask, obs::MASK, i, j)
        && eq(&o.opp_preview, obs::PREVIEW, i, j)
        && eq(&o.opp_preview_seen, obs::PREVIEW, i, j)
        && eq(&o.seat, 1, i, j)
        && eq(&o.kind, 1, i, j)
        && eq(&o.decision, 1, i, j)
        && eq(&o.set_fallbacks, 1, i, j)
}

/// Entry `i` of `o` zeroed (as a new entry is before it is written).
pub fn clear_entry(o: &mut ObsArrays, i: usize) {
    use crate::observe::{ROWS_LEN, ROW_IDS_LEN};
    o.rows[i * ROWS_LEN..(i + 1) * ROWS_LEN].fill(0.0);
    o.row_ids[i * ROW_IDS_LEN..(i + 1) * ROW_IDS_LEN].fill(0);
    o.field[i * obs::FIELD..(i + 1) * obs::FIELD].fill(0.0);
    o.last[i * obs::LAST..(i + 1) * obs::LAST].fill(0.0);
    o.last_ids[i * obs::LAST_IDS..(i + 1) * obs::LAST_IDS].fill(0);
    o.mask[i * obs::MASK..(i + 1) * obs::MASK].fill(0);
    o.opp_prior[i * N_OPP..(i + 1) * N_OPP].fill(0.0);
    o.opp_preview[i * obs::PREVIEW..(i + 1) * obs::PREVIEW].fill(0);
    o.opp_preview_seen[i * obs::PREVIEW..(i + 1) * obs::PREVIEW].fill(0);
    o.seat[i] = 0;
    o.kind[i] = 0;
    o.decision[i] = 0;
    o.set_fallbacks[i] = 0;
}
