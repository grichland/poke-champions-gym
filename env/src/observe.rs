//! Observations for the whole batch: for every game, the tensors of the seat that must act now,
//! read from that seat's Battle (`obs::observe_into`), written into caller-owned arrays of shape
//! [N, ...]. The arrays are those of `contracts/MODEL.md` section 3, with the batch entries below.
//!
//! | array | shape | dtype |
//! |---|---|---|
//! | rows | [N, 6, 312] | f32 |
//! | row_ids | [N, 6, 8] | i32 |
//! | field | [N, 86] | f32 |
//! | last | [N, 45] | f32 |
//! | last_ids | [N, 4] | i32 |
//! | mask | [N, 14] | u8: what `act` accepts, in the shared action space (11..14 never legal) |
//! | opp_prior | [N, 14] | f32: how available each opponent action is (`obs::opp_prior`), an input |
//! | opp_preview | [N, 6] | i32: the opponent's preview species |
//! | opp_preview_seen | [N, 6] | u8 |
//! | seat | [N] | u8 |
//! | kind | [N] | u8: 1 turn, 2 replace (0 preview: only a game a manual picker holds there) |
//! | decision | [N] | i64: the pending decision's id, the key of its label (`labels`) |
//! | set_fallbacks | [N] | i32: fallbacks taken from the game's `opp_sets` (0 without them) |
//!
//! `mask` is what the environment accepts: the rule's options (the Battle's, or the State's under
//! the State rule, falling back to the State's where the Battle allowed nothing or kept offering a
//! refused action). Under the State rule the field's `trapped` is the State's too. A game held at
//! preview (a manual picker) is observed as its seat's Battle at a turn request with `mask` all 0.
//!
//! `observe_batch_oracle` gives the games an `Oracle` mask marks the oracle observation: the seat's
//! Battle with the opponent's brought team revealed from the game's teams and picks
//! (`obs::observe_oracle_into`), with `opp_prior` taken from the game's State: the opponent's legal
//! choices at this step (`labels::engine_prior`, exact). `opp_sets` gives the other games the
//! caller's sets as the truth (`opp_sets`), with the fallbacks counted per game. Same arrays, row
//! order and `mask`; computed per call, nothing kept.

use crate::batch::{each_turn_action, BatchEnv, LegalRule, RequestKind, Rule, N_PREVIEW_ACTIONS, N_TURN_ACTIONS};
use crate::opp_sets::{truth_of, OppSet, OppSets};
use crate::pool::{Chunks, Shards};
use battle::{Battle, ReqKind};
use cg_engine::sim::state::State;
use cg_engine::sim::SideOptions;
use obs::{ObsOut, FIELD, LAST, LAST_IDS, MASK, N_ROWS, OPP_ACTIONS, PREVIEW, ROW, ROW_IDS};

/// The internal action numbering: 11 turn and replace actions, then the 60 preview actions (manual
/// pickers' `act` only).
pub const N_ALL_ACTIONS: usize = N_TURN_ACTIONS + N_PREVIEW_ACTIONS;
/// First preview action in the internal numbering.
pub const PREVIEW0: usize = N_TURN_ACTIONS;
/// The public action space of both players (`obs::N_ACTIONS`): 0..11 the turn and replace actions,
/// 11..14 never legal.
pub const N_ACTIONS: usize = obs::N_ACTIONS;

/// `kind` of a game held at team preview.
pub const KIND_PREVIEW: u8 = 0;
/// `kind` of a turn request.
pub const KIND_TURN: u8 = 1;
/// `kind` of a replace request.
pub const KIND_REPLACE: u8 = 2;

/// Per-game length of `rows`.
pub const ROWS_LEN: usize = N_ROWS * ROW;
/// Per-game length of `row_ids`.
pub const ROW_IDS_LEN: usize = N_ROWS * ROW_IDS;

/// The `kind` entry of a request kind.
pub fn kind_code(k: RequestKind) -> u8 {
    match k {
        RequestKind::Preview => KIND_PREVIEW,
        RequestKind::Turn => KIND_TURN,
        RequestKind::Replace => KIND_REPLACE,
    }
}

/// Caller-owned batch arrays, each flat in C order with N games, named as in the module
/// documentation.
pub struct ObsBatch<'a> {
    pub rows: &'a mut [f32],
    pub row_ids: &'a mut [i32],
    pub field: &'a mut [f32],
    pub last: &'a mut [f32],
    pub last_ids: &'a mut [i32],
    pub mask: &'a mut [u8],
    pub opp_prior: &'a mut [f32],
    pub opp_preview: &'a mut [i32],
    pub opp_preview_seen: &'a mut [u8],
    pub seat: &'a mut [u8],
    pub kind: &'a mut [u8],
    pub decision: &'a mut [i64],
    pub set_fallbacks: &'a mut [i32],
}

/// Owned arrays for `n` games (tests, benchmarks, small callers), named as in `ObsBatch`.
#[derive(Clone, Debug, PartialEq)]
pub struct ObsArrays {
    pub rows: Vec<f32>,
    pub row_ids: Vec<i32>,
    pub field: Vec<f32>,
    pub last: Vec<f32>,
    pub last_ids: Vec<i32>,
    pub mask: Vec<u8>,
    pub opp_prior: Vec<f32>,
    pub opp_preview: Vec<i32>,
    pub opp_preview_seen: Vec<u8>,
    pub seat: Vec<u8>,
    pub kind: Vec<u8>,
    pub decision: Vec<i64>,
    pub set_fallbacks: Vec<i32>,
}

impl ObsArrays {
    /// Zeroed arrays for `n` games.
    pub fn new(n: usize) -> ObsArrays {
        ObsArrays {
            rows: vec![0.0; n * ROWS_LEN],
            row_ids: vec![0; n * ROW_IDS_LEN],
            field: vec![0.0; n * FIELD],
            last: vec![0.0; n * LAST],
            last_ids: vec![0; n * LAST_IDS],
            mask: vec![0; n * MASK],
            opp_prior: vec![0.0; n * OPP_ACTIONS],
            opp_preview: vec![0; n * PREVIEW],
            opp_preview_seen: vec![0; n * PREVIEW],
            seat: vec![0; n],
            kind: vec![0; n],
            decision: vec![0; n],
            set_fallbacks: vec![0; n],
        }
    }

    /// The arrays as a batch to write into.
    pub fn batch(&mut self) -> ObsBatch<'_> {
        ObsBatch {
            rows: &mut self.rows,
            row_ids: &mut self.row_ids,
            field: &mut self.field,
            last: &mut self.last,
            last_ids: &mut self.last_ids,
            mask: &mut self.mask,
            opp_prior: &mut self.opp_prior,
            opp_preview: &mut self.opp_preview,
            opp_preview_seen: &mut self.opp_preview_seen,
            seat: &mut self.seat,
            kind: &mut self.kind,
            decision: &mut self.decision,
            set_fallbacks: &mut self.set_fallbacks,
        }
    }

    /// The number of games.
    pub fn len(&self) -> usize {
        self.seat.len()
    }

    /// Whether the arrays hold no game.
    pub fn is_empty(&self) -> bool {
        self.seat.is_empty()
    }

    /// Game `g`'s mask.
    pub fn mask_of(&self, g: usize) -> &[u8] {
        &self.mask[g * MASK..(g + 1) * MASK]
    }
}

impl<'a> ObsBatch<'a> {
    /// Games held, or an error naming the first array whose length does not fit.
    pub fn games(&self) -> Result<usize, String> {
        let n = self.seat.len();
        let lens = [
            ("rows", self.rows.len(), ROWS_LEN),
            ("row_ids", self.row_ids.len(), ROW_IDS_LEN),
            ("field", self.field.len(), FIELD),
            ("last", self.last.len(), LAST),
            ("last_ids", self.last_ids.len(), LAST_IDS),
            ("mask", self.mask.len(), MASK),
            ("opp_prior", self.opp_prior.len(), OPP_ACTIONS),
            ("opp_preview", self.opp_preview.len(), PREVIEW),
            ("opp_preview_seen", self.opp_preview_seen.len(), PREVIEW),
            ("kind", self.kind.len(), 1),
            ("decision", self.decision.len(), 1),
            ("set_fallbacks", self.set_fallbacks.len(), 1),
        ];
        for (name, len, per) in lens {
            if len != n * per {
                return Err(format!("observe: {} has {} elements, need {} x {}", name, len, n, per));
            }
        }
        Ok(n)
    }

    /// The first `g` games and the rest.
    pub fn split_at(self, g: usize) -> (ObsBatch<'a>, ObsBatch<'a>) {
        let (r0, r1) = self.rows.split_at_mut(g * ROWS_LEN);
        let (i0, i1) = self.row_ids.split_at_mut(g * ROW_IDS_LEN);
        let (f0, f1) = self.field.split_at_mut(g * FIELD);
        let (l0, l1) = self.last.split_at_mut(g * LAST);
        let (d0, d1) = self.last_ids.split_at_mut(g * LAST_IDS);
        let (m0, m1) = self.mask.split_at_mut(g * MASK);
        let (q0, q1) = self.opp_prior.split_at_mut(g * OPP_ACTIONS);
        let (p0, p1) = self.opp_preview.split_at_mut(g * PREVIEW);
        let (n0, n1) = self.opp_preview_seen.split_at_mut(g * PREVIEW);
        let (s0, s1) = self.seat.split_at_mut(g);
        let (k0, k1) = self.kind.split_at_mut(g);
        let (e0, e1) = self.decision.split_at_mut(g);
        let (b0, b1) = self.set_fallbacks.split_at_mut(g);
        (
            ObsBatch { rows: r0, row_ids: i0, field: f0, last: l0, last_ids: d0, mask: m0, opp_prior: q0, opp_preview: p0, opp_preview_seen: n0, seat: s0, kind: k0, decision: e0, set_fallbacks: b0 },
            ObsBatch { rows: r1, row_ids: i1, field: f1, last: l1, last_ids: d1, mask: m1, opp_prior: q1, opp_preview: p1, opp_preview_seen: n1, seat: s1, kind: k1, decision: e1, set_fallbacks: b1 },
        )
    }

    /// Entry `i`'s observation slices.
    pub fn obs_out(&mut self, i: usize) -> ObsOut<'_> {
        ObsOut {
            rows: &mut self.rows[i * ROWS_LEN..(i + 1) * ROWS_LEN],
            row_ids: &mut self.row_ids[i * ROW_IDS_LEN..(i + 1) * ROW_IDS_LEN],
            field: &mut self.field[i * FIELD..(i + 1) * FIELD],
            last: &mut self.last[i * LAST..(i + 1) * LAST],
            last_ids: &mut self.last_ids[i * LAST_IDS..(i + 1) * LAST_IDS],
            mask: &mut self.mask[i * MASK..(i + 1) * MASK],
            opp_prior: &mut self.opp_prior[i * OPP_ACTIONS..(i + 1) * OPP_ACTIONS],
            opp_preview: &mut self.opp_preview[i * PREVIEW..(i + 1) * PREVIEW],
            opp_preview_seen: &mut self.opp_preview_seen[i * PREVIEW..(i + 1) * PREVIEW],
        }
    }
}

/// Entry `i` of `out`: the observation of Battle `b` for a request of kind `rk`, with `truth` (the
/// oracle's) or else the caller's `sets` as the truth; `mask` is then set from `opts` (None: all 0)
/// and, with `state` (the State rule), the field's `trapped` from the State. Returns the fallbacks
/// of `sets`.
#[allow(clippy::too_many_arguments)]
pub fn observe_one(out: &mut ObsBatch<'_>, i: usize, b: &Battle, rk: ReqKind, truth: Option<obs::Truth<'_>>, sets: Option<&OppSet>, opts: Option<&SideOptions>, state: Option<(&State, usize)>, damage: bool) -> u32 {
    let mut falls = 0;
    let o = out.obs_out(i);
    match truth {
        Some(t) => obs::observe_oracle_into(b, &t, rk, o, damage),
        None => {
            let owned = sets.and_then(|s| {
                let (t, f) = truth_of(b, s);
                falls = f;
                t
            });
            match &owned {
                Some(t) => obs::observe_oracle_into(b, &t.truth(), rk, o, damage),
                None => obs::observe_into(b, rk, o, damage),
            }
        }
    }
    let mask = &mut out.mask[i * MASK..(i + 1) * MASK];
    mask.fill(0);
    if let Some(o) = opts {
        each_turn_action(o, |a| mask[a as usize] = 1);
    }
    if let Some((st, seat)) = state {
        let trapped = rk == ReqKind::Turn && (st.single_locked_move(seat).is_some() || st.single_mon(seat).trapped);
        out.field[i * FIELD + obs::layout::G1_2_2] = trapped as u8 as f32;
    }
    out.set_fallbacks[i] = falls as i32;
    falls
}

/// Entry `i`'s opp_prior from the real game (`labels::engine_prior`): the opponent's options in the
/// State `st` at this step, exact and never contradicted by their actual choice. The oracle
/// observation's opp_prior wherever the game's State is at hand.
#[allow(clippy::too_many_arguments)]
pub fn engine_prior_into(out: &mut ObsBatch<'_>, i: usize, b: &Battle, st: &State, seat: usize, sets: &[cg_engine::sim::MonSpec; 6], picks: [u8; 3], rk: ReqKind) {
    let p = crate::labels::engine_prior(b, st, seat, sets, picks, rk == ReqKind::Replace);
    out.opp_prior[i * OPP_ACTIONS..(i + 1) * OPP_ACTIONS].copy_from_slice(&p);
}

/// Options of a batch observation.
#[derive(Clone, Copy, Debug)]
pub struct ObsOptions {
    /// worker threads for the batch (1: the calling thread only)
    pub threads: usize,
    /// false leaves the damage features at 0
    pub damage: bool,
}

impl Default for ObsOptions {
    fn default() -> Self {
        ObsOptions { threads: 1, damage: true }
    }
}

/// Which games' pending seats get the oracle observation (`obs::observe_oracle_into`): one flag per
/// game, or one per game and seat (`[N, 2]`, game-major). Nonzero = on. A game held at preview is
/// never changed.
#[derive(Clone, Copy, Debug)]
pub struct Oracle<'a> {
    /// the flags, nonzero = on
    pub mask: &'a [u8],
    /// one flag per game and seat rather than per game
    pub per_seat: bool,
}

impl Oracle<'_> {
    /// Checks the mask's length against `n` games.
    pub fn check(&self, n: usize) -> Result<(), String> {
        let want = if self.per_seat { 2 * n } else { n };
        if self.mask.len() != want {
            return Err(format!("observe: oracle mask has {} entries, need {}", self.mask.len(), want));
        }
        Ok(())
    }

    /// Whether game `g`'s `seat` gets the oracle observation.
    #[inline]
    pub fn on(&self, g: usize, seat: usize) -> bool {
        let i = if self.per_seat { 2 * g + seat } else { g };
        self.mask.get(i).map_or(false, |x| *x != 0)
    }
}

impl<R: LegalRule + Sync> BatchEnv<R> {
    /// Every game's tensors for its pending seat (see the module doc), with all features.
    pub fn observe_batch(&self, out: ObsBatch<'_>) -> Result<(), String> {
        self.observe_batch_with(out, ObsOptions::default())
    }

    /// `observe_batch` with these options.
    pub fn observe_batch_with(&self, out: ObsBatch<'_>, opt: ObsOptions) -> Result<(), String> {
        self.observe_batch_oracle(out, opt, None)
    }

    /// `observe_batch_with`, where the games `oracle` marks see the opponent's brought team as it
    /// really is (`obs::observe_oracle_into`: the truth from the game's teams and picks). Nothing
    /// is kept: the seats' Battles are not changed.
    pub fn observe_batch_oracle(&self, out: ObsBatch<'_>, opt: ObsOptions, oracle: Option<Oracle<'_>>) -> Result<(), String> {
        self.observe_batch_sets(out, opt, oracle, None)
    }

    /// `observe_batch_oracle` with the caller's opponent sets (`opp_sets`) as the truth of the
    /// games the oracle does not mark (a game whose slots are all -1 gets the player's view);
    /// `set_fallbacks` counts what fell back per game.
    pub fn observe_batch_sets(&self, out: ObsBatch<'_>, opt: ObsOptions, oracle: Option<Oracle<'_>>, sets: Option<OppSets<'_>>) -> Result<(), String> {
        let n = out.games()?;
        if n != self.len() {
            return Err(format!("observe: arrays for {} games, the environment has {}", n, self.len()));
        }
        if let Some(o) = &oracle {
            o.check(n)?;
        }
        if let Some(s) = &sets {
            s.check(n)?;
        }
        let oracle = oracle.as_ref();
        let sets = sets.as_ref();
        let threads = opt.threads.clamp(1, n.max(1));
        if threads == 1 {
            self.observe_range(0, out, opt.damage, oracle, sets);
            return Ok(());
        }
        if let Some(pool) = self.workers() {
            // the environment's worker pool, in chunks of games
            let ch = (n / (pool.threads() * 8)).clamp(8, 256);
            let chunks = Chunks::new(n.div_ceil(ch));
            let sh = (
                Shards::new(out.rows),
                Shards::new(out.row_ids),
                Shards::new(out.field),
                Shards::new(out.last),
                Shards::new(out.last_ids),
                Shards::new(out.mask),
                Shards::new(out.opp_prior),
                Shards::new(out.opp_preview),
                Shards::new(out.opp_preview_seen),
                Shards::new(out.seat),
                Shards::new(out.kind),
                Shards::new(out.decision),
                Shards::new(out.set_fallbacks),
            );
            let job = |_: usize| {
                while let Some(c) = chunks.take() {
                    let (a, b) = (c * ch, ((c + 1) * ch).min(n));
                    // each chunk is handed out once: these parts are this worker's alone
                    let part = unsafe {
                        ObsBatch {
                            rows: sh.0.part(a * ROWS_LEN, b * ROWS_LEN),
                            row_ids: sh.1.part(a * ROW_IDS_LEN, b * ROW_IDS_LEN),
                            field: sh.2.part(a * FIELD, b * FIELD),
                            last: sh.3.part(a * LAST, b * LAST),
                            last_ids: sh.4.part(a * LAST_IDS, b * LAST_IDS),
                            mask: sh.5.part(a * MASK, b * MASK),
                            opp_prior: sh.6.part(a * OPP_ACTIONS, b * OPP_ACTIONS),
                            opp_preview: sh.7.part(a * PREVIEW, b * PREVIEW),
                            opp_preview_seen: sh.8.part(a * PREVIEW, b * PREVIEW),
                            seat: sh.9.part(a, b),
                            kind: sh.10.part(a, b),
                            decision: sh.11.part(a, b),
                            set_fallbacks: sh.12.part(a, b),
                        }
                    };
                    self.observe_range(a, part, opt.damage, oracle, sets);
                }
            };
            pool.run(&job);
            return Ok(());
        }
        let per = n.div_ceil(threads);
        std::thread::scope(|sc| {
            let mut rest = out;
            let mut g0 = 0;
            while g0 < n {
                let k = per.min(n - g0);
                let (part, tail) = rest.split_at(k);
                rest = tail;
                let start = g0;
                sc.spawn(move || self.observe_range(start, part, opt.damage, oracle, sets));
                g0 += k;
            }
        });
        Ok(())
    }

    /// The opponent's truth for `seat` of game `g` (None during team preview).
    pub fn truth(&self, g: usize, seat: usize) -> Option<obs::Truth<'_>> {
        let s = self.slot(g);
        let o = 1 - seat;
        if s.in_preview {
            return None;
        }
        s.picks[o].map(|p| obs::Truth::of(&s.rosters[o], p))
    }

    /// The truth of `seat`'s opponent in game `g` as `opp_sets` rows in the truth order of its
    /// Battle now (what the labels of the pending decision give). None during team preview.
    pub fn true_sets(&self, g: usize, seat: usize) -> Option<OppSet> {
        let s = self.slot(g);
        let o = 1 - seat;
        if s.in_preview {
            return None;
        }
        s.picks[o].map(|p| crate::opp_sets::true_rows(self.battle(g, seat), &s.rosters[o], p))
    }

    /// Fills `out` (games g0..g0 + len) in place.
    fn observe_range(&self, g0: usize, mut out: ObsBatch<'_>, damage: bool, oracle: Option<&Oracle<'_>>, sets: Option<&OppSets<'_>>) {
        let state_rule = self.rule_now() == Rule::State;
        for i in 0..out.seat.len() {
            let g = g0 + i;
            let s = self.slot(g);
            let p = s.pending;
            let seat = p.seat as usize;
            out.seat[i] = p.seat;
            out.kind[i] = kind_code(p.kind);
            out.decision[i] = s.decision as i64;
            let b = self.battle(g, seat);
            let rk = if p.kind == RequestKind::Replace { ReqKind::Replace } else { ReqKind::Turn };
            let truth = oracle.filter(|x| x.on(g, seat)).and_then(|_| self.truth(g, seat));
            let set = match (&truth, sets) {
                (None, Some(x)) if !s.in_preview => Some(x.game(g)),
                _ => None,
            };
            let opts = (p.kind != RequestKind::Preview).then(|| &s.opts[seat]);
            let state = (state_rule && !s.in_preview).then(|| (&s.game.state, seat));
            let oracle_on = truth.is_some();
            observe_one(&mut out, i, b, rk, truth, set.as_ref(), opts, state, damage);
            if let (true, Some(picks)) = (oracle_on, s.picks[1 - seat]) {
                engine_prior_into(&mut out, i, b, &s.game.state, seat, &s.rosters[1 - seat], picks, rk);
            }
        }
    }

    /// Game `g`'s legal actions in the public space (14 entries, 1 = legal), without allocating;
    /// all 0 while it waits at preview.
    pub fn action_mask(&self, g: usize, out: &mut [u8]) {
        out.fill(0);
        let s = self.slot(g);
        if s.pending.kind != RequestKind::Preview {
            each_turn_action(&s.opts[s.pending.seat as usize], |a| out[a as usize] = 1);
        }
    }
}
