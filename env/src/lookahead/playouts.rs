//! Team preview by playouts (`contracts/SCORER.md` section 2.3, `previewplayouts=1`). Section 2.2's
//! preview runs first (`scored_preview`): its options and worlds are the playouts' too, and its
//! pick is the fallback and the tie-break. Then our options are played out against their worlds,
//! the scorer's odds the policy of both sides without search, and successive halving keeps the
//! better half of our options after each round, the whole preview within `previewms`.
//!
//! - **A playout**: one (option, world) pairing from our first turn request (`scorer::turn_one`,
//!   our view as the turn search's root, `scorer::root_views_in`) played to the game's end. At each
//!   request where a side has more than one choice our position (our seat's view, the world's three
//!   as the truth) goes to the scorer; our action is the best of its `ours` odds over our actions
//!   (in the turn search's order: Mega variants, moves, switches; ties to the first), theirs the
//!   best of its `odds` mapped onto their choices (`labels::opp_entries`, `scorer::reply_odds`;
//!   ties to the first). No `ours` given, or all 0 on our actions: the built-in one-turn worst case
//!   of `keepours` chooses ours. Steps where neither side has a choice are played without asking;
//!   replace requests are played the same way. Each step's draws come from the playout's seed and
//!   its step count, shared by every option against the same world draw. The best, not a draw from
//!   the odds: a network's greedy policy is its best guess of each side's play, and the playouts
//!   already differ by their worlds and the engine's draws; sampling would add the policy's own
//!   noise to results that few playouts per option must separate. A scorer with flat odds (the
//!   material one) plays the first choice.
//! - **Its result** on the scorer's scale: top for a win, bottom for a loss, the middle for a tie;
//!   at `previewturns` turns played, the scorer's value of its position there; stopped by the time
//!   limit, the value of the last position of it the scorer was asked about.
//! - **Batched**: one call per playout turn holding every playout in flight in the round.
//! - **Rounds** (successive halving): round 1 plays every option against K worlds drawn by weight
//!   with replacement (seeded; the same K for every option, so each option meets the same draws);
//!   after a round the better half (rounded up) of the options left is kept by their results so far
//!   (ties: section 2.2's score, then the lower index); later rounds have more worlds per option.
//!   The rounds end with the round whose halving would leave one option (two options with 2 or 3
//!   left: 60, 30, 15, 8, 4, 2 options), when no option has a result, or when the time is up; the
//!   options of the last round played are the options left.
//! - **K**: `previewms` 0 (no limit): 4 in round 1, doubled each round. Otherwise the time left
//!   (0.9 of it, less the margin) shared evenly by the rounds still needed, divided by the
//!   predicted ms of a playout (its positions, by the mean of the playouts so far, 30 before any,
//!   times the ms building a position and the scorer's ms per position as `ScorerTiming` predicts
//!   them) and less the predicted calls' ms (the most calls of a round so far, `previewturns` + 6
//!   before any, times the ms per call); at least 1 in round 1, at least the previous round's
//!   later, at most what fits in the time left (the 0.9: a round larger than predicted is then
//!   seldom cut); at most `MAX_IN_FLIGHT` playouts in a round. A round predicted not to fit with K
//!   1 is not started.
//! - **The time limit**: before each playout turn, the turn (building its positions, the call) is
//!   predicted; when it would pass `previewms` less the margin (`budget_margin`), the round stops
//!   and its unfinished playouts take the value of their last position asked.
//! - **Score**: per option, over its playouts so far: per world drawn, the mean of its playouts'
//!   results; the mean over its playouts (the worlds were drawn by weight, so each playout counts
//!   once: the weighted mean) and the worst world; `blend` x mean + (1 - `blend`) x worst, as at
//!   turns.
//! - **Choice**: among the options left the best score; a tie, or no result, keeps section 2.2's
//!   pick (a tie: the tied option with the best section 2.2 score).

use super::*;
use crate::scorer::{end_value, observe, reply_odds, root_views_in, turn_one, world_team, Batch, Position, N_OPP};
use crate::views::Views;
use cg_engine::sim::Row;

/// Playouts in a round at most.
pub const MAX_IN_FLIGHT: usize = 4096;
/// Worlds per option in round 1 without a time limit (`previewms=0`), doubled each round.
pub const NO_LIMIT_WORLDS: usize = 4;
/// Positions per playout assumed before any playout has been played.
const PRIOR_POSITIONS: f64 = 30.0;
/// The part of the time left (less the margin) a round is planned in.
const PLAN_SHARE: f64 = 0.9;
/// Steps without a choice on either side in a row before a playout is given up (no result).
const MAX_FORCED: u32 = 200;

/// How a playout ended.
#[derive(Clone, Copy, Debug, PartialEq)]
enum End {
    Live,
    /// the game ended: its value on the scale
    Ended(f64),
    /// `previewturns` reached: the scorer's value there
    Capped(f64),
    /// stopped by the time limit: the value of its last position asked
    Cut(f64),
    /// a step failed or nothing could be valued: no result
    Failed,
}

struct Playout {
    opt: usize,
    world: usize,
    st: State,
    v: Views,
    seed: u64,
    steps: u64,
    turn0: u16,
    last: Option<f64>,
    end: End,
    positions: u32,
    /// replace requests where our Battle's choice was refused and the engine's first stood in
    /// (`step`)
    replace_fixed: u32,
}

impl Playout {
    fn result(&self) -> Option<f64> {
        match self.end {
            End::Ended(x) | End::Capped(x) | End::Cut(x) => Some(x),
            _ => None,
        }
    }

    /// One step from the playout's seed and step count. Our choice comes from our Battle, which at
    /// a replace request (the live order: the request before the turn's rows) has not read the turn
    /// yet: when a Pokemon that switched in during the turn (dragged in or ejected) fainted, it can
    /// offer a replacement the engine refuses. The game refuses such a choice and asks again; here
    /// the first replacement the engine allows stands in (counted: `replace_fixed`). Anything else
    /// the engine refuses still fails the playout.
    fn step(&mut self, mut ch: [Option<Choice>; 2], rows: &mut Vec<Row>) {
        let o = self.st.options()[0];
        if let (Kind::Replace, Some(c)) = (o.kind, ch[0]) {
            if !o.allows(c) {
                if let Some(alt) = side_choices(&self.st, 0, None).into_iter().flatten().next() {
                    ch[0] = Some(alt);
                    self.replace_fixed += 1;
                }
            }
        }
        let mut r = Seeded::new(mix(self.seed, self.steps));
        self.steps += 1;
        if self.v.step(&mut self.st, &mut r, ch, rows).is_err() {
            self.end = End::Failed;
        }
    }
}

/// What a playout in flight needs from the scorer.
enum Need {
    /// a choice: our actions (as numbered in our observation; -1 where we are not asked), our
    /// choices and theirs
    Decide { acts: Vec<i8>, ours: Vec<Option<Choice>>, theirs: Vec<Option<Choice>> },
    /// `previewturns` reached: the value only
    Cap,
}

/// The steps where neither side has a choice played; then what the playout needs (None: it ended).
fn settle(p: &mut Playout, cap: u16, scale: (f64, f64), rows: &mut Vec<Row>) -> Option<Need> {
    for _ in 0..MAX_FORCED {
        if p.end != End::Live {
            return None;
        }
        if p.st.ended {
            p.end = End::Ended(end_value(&p.st, 0, scale));
            return None;
        }
        if p.st.turn.saturating_sub(p.turn0) >= cap {
            return Some(Need::Cap);
        }
        let (acts, ours) = our_actions(&p.st, &p.v);
        let theirs = side_choices(&p.st, 1, None);
        if ours.len() > 1 || theirs.len() > 1 {
            return Some(Need::Decide { acts, ours, theirs });
        }
        p.step([ours[0], theirs[0]], rows);
    }
    p.end = End::Failed;
    None
}

/// A world ready to play: their three as the State holds it (the lead first).
struct Ready {
    team: [MonSpec; 6],
    picks: [u8; TEAM],
}

/// What a round did (`notes.search.playouts.rounds`).
struct RoundNote {
    options: usize,
    worlds: usize,
    playouts: usize,
    positions: usize,
    calls: usize,
    ms: f64,
    predicted_ms: Option<f64>,
    stopped: bool,
}

/// An option's results so far: (mean, worst, score); None without one.
fn option_score(res: &[(usize, f64)], blend: f64) -> Option<(f64, f64, f64)> {
    if res.is_empty() {
        return None;
    }
    let mut per: std::collections::BTreeMap<usize, (f64, usize)> = Default::default();
    for &(w, x) in res {
        let e = per.entry(w).or_insert((0.0, 0));
        e.0 += x;
        e.1 += 1;
    }
    let mean = res.iter().map(|x| x.1).sum::<f64>() / res.len() as f64;
    let worst = per.values().map(|&(s, c)| s / c as f64).fold(f64::INFINITY, f64::min);
    Some((mean, worst, blend * mean + (1.0 - blend) * worst))
}

/// The rounds successive halving (the better half, rounded up) needs from `n` options down to one.
fn rounds_needed(mut n: usize) -> usize {
    let mut r = 0;
    while n > 1 {
        n = n.div_ceil(2);
        r += 1;
    }
    r.max(1)
}

/// The options kept after a round: the better half (rounded up) of `left` by their scores, then
/// section 2.2's score, then the lower index; in index order.
fn halve(left: &[usize], res: &[Vec<(usize, f64)>], one: &[Option<f64>], blend: f64) -> Vec<usize> {
    let key = |o: usize| option_score(&res[o], blend).map_or(f64::NEG_INFINITY, |s| s.2);
    let first = |o: usize| one.get(o).copied().flatten().filter(|x| x.is_finite()).unwrap_or(f64::NEG_INFINITY);
    let mut order = left.to_vec();
    order.sort_by(|&x, &y| key(y).partial_cmp(&key(x)).unwrap_or(std::cmp::Ordering::Equal).then(first(y).partial_cmp(&first(x)).unwrap_or(std::cmp::Ordering::Equal)).then(x.cmp(&y)));
    order.truncate(left.len().div_ceil(2));
    order.sort();
    order
}

/// The choice among `left`: the best score, a tie broken by section 2.2's score (then the lower
/// index); (option, chosen by "playouts" or "turn_one", why section 2.2 decided). None: no option
/// left has a result.
fn choose(left: &[usize], res: &[Vec<(usize, f64)>], one: &[Option<f64>], blend: f64) -> Option<(usize, &'static str, Option<&'static str>)> {
    let scored: Vec<(usize, f64)> = left.iter().filter_map(|&o| option_score(&res[o], blend).map(|s| (o, s.2))).collect();
    let top = scored.iter().map(|x| x.1).fold(f64::NEG_INFINITY, f64::max);
    let tied: Vec<usize> = scored.iter().filter(|x| x.1 == top).map(|x| x.0).collect();
    match tied.len() {
        0 => None,
        1 => Some((tied[0], "playouts", None)),
        _ => {
            let first = |o: usize| one.get(o).copied().flatten().filter(|x| x.is_finite()).unwrap_or(f64::NEG_INFINITY);
            let mut best = tied[0];
            for &o in &tied[1..] {
                if first(o) > first(best) {
                    best = o;
                }
            }
            Some((best, "turn_one", Some("tie")))
        }
    }
}

/// The indices of `key` best first (NaN last, ties to the lower index).
fn ranked(key: &[f64]) -> Vec<usize> {
    let f = |x: f64| if x.is_nan() { f64::NEG_INFINITY } else { x };
    let mut order: Vec<usize> = (0..key.len()).collect();
    order.sort_by(|&x, &y| f(key[y]).partial_cmp(&f(key[x])).unwrap_or(std::cmp::Ordering::Equal).then(x.cmp(&y)));
    order
}

/// K world draws by weight, with replacement (`rng`).
fn draw(weights: &[f64], total: f64, k: usize, rng: &mut Rng) -> Vec<usize> {
    (0..k)
        .map(|_| {
            let mut u = rng.unit() * total;
            let mut last = 0;
            for (w, &x) in weights.iter().enumerate() {
                if x > 0.0 {
                    last = w;
                    if u < x {
                        return w;
                    }
                    u -= x;
                }
            }
            last
        })
        .collect()
}

fn r2(x: f64) -> Json {
    if x.is_finite() {
        Json::from((x * 100.0).round() / 100.0)
    } else {
        Json::Null
    }
}

impl LookaheadPlayer {
    /// Team preview by playouts from section 2.2's preview `one` (module header); `t0` the
    /// preview's start. The picks, the notes (section 2.2's with `playouts` added, `chosen` and
    /// `picks` the answer) and, when the playouts failed (a scorer error), why: then section 2.2's
    /// pick answers.
    pub(super) fn preview_playouts(&mut self, b: &Battle, sc: &mut dyn Scorer, one: PreviewOne, t0: Instant) -> ([u8; 3], Json, Option<String>) {
        let PreviewOne { picks: picks_one, mut notes, options, worlds, scores: scores_one, chosen: chosen_one, first, positions: m1, obs_ms: obs1, scorer_ms: sc1 } = one;
        let scale = sc.scale();
        let blend = self.cfg.blend;
        let cap = self.cfg.previewturns.max(1);
        let budget = self.cfg.previewms;
        let margin = budget_margin(budget);
        let elapsed = || t0.elapsed().as_secs_f64() * 1000.0;
        let fits = |need: f64| budget == 0 || elapsed() + need + margin <= budget as f64;
        // the scorer's times: those kept for the turns and section 2.2's call (not kept after the
        // preview)
        let mut tm = self.timing.clone();
        tm.build(m1, obs1);
        tm.call(m1, sc1);
        self.scorer_counts.hit(S_PLAYOUT_PREVIEWS);
        let ready: Vec<Option<Ready>> = worlds
            .iter()
            .map(|(w, lead, _)| {
                let mut g = w.guesses();
                if let Some(p) = g.iter().position(|x| x.slot == *lead) {
                    let x = g.remove(p);
                    g.insert(0, x);
                }
                world_team(b, &g).ok().map(|(team, picks)| Ready { team, picks })
            })
            .collect();
        let ids: Vec<String> = worlds.iter().map(|(w, l, _)| preview_world_id(w, *l)).collect();
        let weights: Vec<f64> = worlds.iter().zip(&ready).map(|((_, _, x), r)| if r.is_some() && x.is_finite() && *x > 0.0 { *x } else { 0.0 }).collect();
        let total_w: f64 = weights.iter().sum();
        let key = mix(mix(b.key, self.cfg.seed), 0x706c_6179);
        let n = options.len();
        // per option: (world, result) of its playouts
        let mut res: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n];
        let mut per_opt_playouts = vec![0usize; n];
        let mut left: Vec<usize> = (0..n).collect();
        let mut rounds: Vec<RoundNote> = Vec::new();
        let (mut calls, mut positions, mut started, mut finished_pos, mut finished) = (0usize, 0usize, 0usize, 0usize, 0usize);
        let (mut ended, mut capped, mut cut, mut failed, mut ours_missing, mut replace_fixed) = (0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
        let (mut obs_ms, mut scorer_ms) = (0.0f64, 0.0f64);
        let mut most_calls: Option<usize> = None;
        let mut budget_stopped = false;
        let mut failure: Option<String> = None;
        let mut steps = 0u64;
        let mut rows: Vec<Row> = Vec::with_capacity(64);
        let mut k_prev = 0usize;
        let share = self.cfg.share;
        // the first playout of round 1, decision by decision (`notes.search.playouts.trace`)
        let mut trace: Vec<Json> = Vec::new();
        let mut trace_end = Json::Null;
        let stop: &'static str = 'rounds: loop {
            if n < 2 {
                break 'rounds "one_option";
            }
            if total_w <= 0.0 {
                break 'rounds "no_world";
            }
            let r = rounds.len() + 1;
            let nr = left.len();
            let max_k = (MAX_IN_FLIGHT / nr).max(1);
            // the round's predicted ms with K worlds per option
            let (per_call, per_pos) = tm.rates().unwrap_or((0.0, 0.0));
            let build = tm.build_rate();
            let a = if finished > 0 { finished_pos as f64 / finished as f64 } else { PRIOR_POSITIONS };
            let l = most_calls.map_or(cap as f64 + 6.0, |c| c as f64);
            let per_playout = (a * (build + per_pos)).max(1e-6);
            let round_ms = |k: usize| (nr * k) as f64 * per_playout + l * per_call;
            let k = if budget == 0 {
                (NO_LIMIT_WORLDS << (r - 1).min(20)).min(max_k)
            } else {
                // planned within a part of the time left: a round larger than predicted is cut, not
                // finished
                let rem = PLAN_SHARE * (budget as f64 - elapsed() - margin);
                let fit_in = |ms: f64| ((ms - l * per_call) / (nr as f64 * per_playout)).floor().max(0.0).min(max_k as f64) as usize;
                let k = fit_in(rem / rounds_needed(nr) as f64).max(if r == 1 { 1 } else { k_prev });
                k.min(fit_in(rem))
            };
            if k == 0 {
                budget_stopped = true;
                break 'rounds "budget";
            }
            let predicted = (budget > 0).then(|| round_ms(k));
            k_prev = k;
            let tr = Instant::now();
            let mut it = Instant::now();
            let mut rng = Rng::new(mix(key, r as u64));
            let drawn = draw(&weights, total_w, k, &mut rng);
            let seeds: Vec<u64> = (0..k).map(|s| mix(mix(key, 0x5000 + r as u64), s as u64)).collect();
            let mut ps: Vec<Playout> = Vec::with_capacity(nr * k);
            for &o in &left {
                for s in 0..k {
                    let w = drawn[s];
                    let rd = ready[w].as_ref().expect("a world drawn is ready");
                    per_opt_playouts[o] += 1;
                    started += 1;
                    match turn_one(b, options[o], &rd.team, rd.picks, seeds[s]) {
                        Ok((tb, st)) => {
                            let v = root_views_in(&tb, ReqKind::Turn, &st, &rd.team, rd.picks, self.cfg.rowsfirst);
                            ps.push(Playout { opt: o, world: w, turn0: st.turn, st, v, seed: seeds[s], steps: 0, last: None, end: End::Live, positions: 0, replace_fixed: 0 });
                        }
                        Err(_) => failed += 1,
                    }
                }
            }
            let (mut r_calls, mut r_pos, mut stopped) = (0usize, 0usize, false);
            loop {
                let mut need: Vec<(usize, Need)> = Vec::new();
                for (i, p) in ps.iter_mut().enumerate() {
                    if let Some(nd) = settle(p, cap, scale, &mut rows) {
                        need.push((i, nd));
                    }
                }
                if need.is_empty() {
                    break;
                }
                // the turn predicted: its positions built and the call
                let (per_call, per_pos) = tm.rates().unwrap_or((0.0, 0.0));
                if !fits(need.len() as f64 * (tm.build_rate() + per_pos) + per_call) {
                    stopped = true;
                    break;
                }
                let mut obs = crate::observe::ObsArrays::new(need.len());
                let mut pos: Vec<Position> = Vec::with_capacity(need.len());
                let mut asked: Vec<(usize, Need)> = Vec::with_capacity(need.len());
                for (i, nd) in need {
                    let p = &mut ps[i];
                    if p.v.open[0].is_none() {
                        // no request of ours (we have no choice): the rows held for one are
                        // delivered
                        p.v.seats.flush(0);
                    }
                    let j = pos.len();
                    if observe(&p.v, &mut obs, j).is_err() {
                        p.end = End::Failed;
                        continue;
                    }
                    let level = p.st.turn.saturating_sub(p.turn0).min(255) as u8;
                    pos.push(Position { world: p.world as u16, root: true, root_index: j as u32, ours: p.opt as i16, theirs: -1, our_action: -1, their_action: -1, history: false, after: 0, between: false, prev: -1, level, parent: -1 });
                    p.positions += 1;
                    asked.push((i, nd));
                }
                let m = pos.len();
                if m == 0 {
                    continue;
                }
                crate::scorer::truncate(&mut obs, m);
                let pre_ms = it.elapsed().as_secs_f64() * 1000.0;
                let batch = Batch { battle_key: b.key, turn: b.turn, worlds: ids.clone(), positions: pos, obs, call: (calls + 2).min(255) as u8, offset: (m1 + positions) as u32, preview: true };
                let (mut values, mut odds, mut ours_q) = (vec![0f32; m], vec![0f32; m * N_OPP], vec![0f32; m * N_OPP]);
                let t1 = Instant::now();
                self.scorer_counts.hit(S_PLAYOUT_CALLS);
                let gave = match sc.score_with_ours(&batch, &mut values, &mut odds, &mut ours_q) {
                    Ok(g) => g,
                    Err(e) => {
                        if !sc.interrupted() {
                            self.scorer_counts.hit(S_PREVIEW_ERRORS);
                        }
                        failure = Some(format!("scorer: {}", e));
                        break 'rounds "scorer_error";
                    }
                };
                drop(batch);
                let call_ms = t1.elapsed().as_secs_f64() * 1000.0;
                tm.call(m, call_ms);
                scorer_ms += call_ms;
                calls += 1;
                positions += m;
                r_calls += 1;
                r_pos += m;
                let t2 = Instant::now();
                for (j, (i, nd)) in asked.into_iter().enumerate() {
                    let p = &mut ps[i];
                    let x = values[j] as f64;
                    let val = x.is_finite().then_some(x);
                    match nd {
                        Need::Cap => {
                            p.end = match val.or(p.last) {
                                Some(x) => End::Capped(x),
                                None => End::Failed,
                            };
                        }
                        Need::Decide { acts, ours, theirs } => {
                            if val.is_some() {
                                p.last = val;
                            }
                            let rd = ready[p.world].as_ref().expect("ready");
                            // ours: the best of our odds, else the built-in one-turn worst case
                            let a = if ours.len() <= 1 {
                                0
                            } else {
                                let q = &ours_q[j * N_OPP..(j + 1) * N_OPP];
                                let mine: Vec<f64> = acts.iter().map(|&a| usize::try_from(a).ok().and_then(|a| q.get(a)).map(|&x| x as f64).filter(|x| x.is_finite() && *x > 0.0).unwrap_or(0.0)).collect();
                                let key: Vec<f64> = if gave && mine.iter().any(|&x| x > 0.0) {
                                    mine
                                } else {
                                    ours_missing += 1;
                                    let nseed = mix(p.seed, 0xd00 + p.steps);
                                    ours
                                        .iter()
                                        .map(|&c| {
                                            let r = one_step(&p.st, c, &theirs, nseed, share, &mut steps);
                                            let worst = r.iter().copied().filter(|x| !x.is_nan()).fold(f64::INFINITY, f64::min);
                                            if worst.is_finite() { worst } else { f64::NAN }
                                        })
                                        .collect()
                                };
                                // the best that the engine allows (our Battle's options can allow a
                                // choice the engine refuses, as a switch out of a trap it has not
                                // shown)
                                let ok = side_choices(&p.st, 0, None);
                                let order = ranked(&key);
                                order.iter().copied().find(|&i| ok.contains(&ours[i])).unwrap_or(order[0])
                            };
                            // theirs: the best of their odds in our observation, onto their choices
                            let o = if theirs.len() <= 1 {
                                0
                            } else {
                                let replace = p.v.open[0].is_some() && p.v.kind[0] == Kind::Replace;
                                let entries = crate::labels::opp_entries(p.v.battle(0), &p.st, 0, &rd.team, rd.picks, replace, &theirs);
                                let pr = reply_odds(&odds[j * N_OPP..(j + 1) * N_OPP], &entries);
                                keep_best(&pr, 1)[0]
                            };
                            if i == 0 && rounds.is_empty() {
                                let mut t = Json::obj();
                                t.set("call", (calls + 1) as i64);
                                t.set("index", j as i64);
                                t.set("turn", p.st.turn as i64);
                                t.set("ours", acts[a] as i64);
                                if theirs.len() > 1 {
                                    let replace = p.v.open[0].is_some() && p.v.kind[0] == Kind::Replace;
                                    let entries = crate::labels::opp_entries(p.v.battle(0), &p.st, 0, &rd.team, rd.picks, replace, &theirs);
                                    t.set("theirs", entries[o] as i64);
                                    t.set("their_entries", entries.iter().map(|&e| Json::from(e as i64)).collect::<Vec<_>>());
                                } else {
                                    t.set("theirs", -1i64);
                                }
                                trace.push(t);
                            }
                            p.step([ours[a], theirs[o]], &mut rows);
                        }
                    }
                }
                let build_ms = pre_ms + t2.elapsed().as_secs_f64() * 1000.0;
                tm.build(m, build_ms);
                obs_ms += build_ms;
                it = Instant::now();
            }
            // the playouts stopped by the time limit: the value of their last position asked
            for p in ps.iter_mut().filter(|p| p.end == End::Live) {
                p.end = match p.last {
                    Some(x) => End::Cut(x),
                    None => End::Failed,
                };
            }
            if let Some(p) = ps.first().filter(|_| rounds.is_empty()) {
                let mut t = Json::obj();
                t.set("option", p.opt as i64);
                t.set("world", p.world as i64);
                t.set(
                    "end",
                    match p.end {
                        End::Ended(_) => "ended",
                        End::Capped(_) => "capped",
                        End::Cut(_) => "cut",
                        _ => "failed",
                    },
                );
                t.set("result", p.result().map_or(Json::Null, Json::from));
                t.set("turns", p.st.turn.saturating_sub(p.turn0) as i64);
                trace_end = t;
            }
            for p in &ps {
                replace_fixed += p.replace_fixed as usize;
                match p.end {
                    End::Ended(_) => ended += 1,
                    End::Capped(_) => capped += 1,
                    End::Cut(_) => cut += 1,
                    _ => failed += 1,
                }
                if let Some(x) = p.result() {
                    res[p.opt].push((p.world, x));
                    if !matches!(p.end, End::Cut(_)) {
                        finished += 1;
                        finished_pos += p.positions as usize;
                    }
                }
            }
            if !stopped {
                most_calls = Some(most_calls.map_or(r_calls, |c| c.max(r_calls)));
            }
            rounds.push(RoundNote { options: nr, worlds: k, playouts: nr * k, positions: r_pos, calls: r_calls, ms: tr.elapsed().as_secs_f64() * 1000.0, predicted_ms: predicted, stopped });
            if stopped {
                budget_stopped = true;
                break 'rounds "budget";
            }
            if left.iter().all(|&o| res[o].is_empty()) {
                // nothing valued: another round would halve by section 2.2's scores alone
                break 'rounds "no_result";
            }
            // the last round (two options, or one more round would leave one): the choice is among
            // its options
            if left.len().div_ceil(2) <= 1 {
                break 'rounds "final_round";
            }
            left = halve(&left, &res, &scores_one, blend);
        };
        let c = &mut self.scorer_counts.n;
        c[S_PLAYOUTS] += started as u64;
        c[S_PLAYOUT_POSITIONS] += positions as u64;
        c[S_PLAYOUT_OBS_US] += (obs_ms * 1000.0) as u64;
        c[S_PLAYOUT_US] += (scorer_ms * 1000.0) as u64;
        c[S_PLAYOUT_CAPPED] += capped as u64;
        c[S_PLAYOUT_CUT] += cut as u64;
        c[S_PLAYOUT_BUDGET] += budget_stopped as u64;
        c[S_PLAYOUT_OURS_MISSING] += ours_missing as u64;
        c[S_PLAYOUT_REPLACE_FIXED] += replace_fixed as u64;
        // the choice
        let (chosen, by, why): (usize, &str, Option<String>) = match (&failure, choose(&left, &res, &scores_one, blend)) {
            (Some(e), _) => (chosen_one, "turn_one", Some(e.clone())),
            (None, Some((o, by, why))) => (o, by, why.map(String::from)),
            (None, None) => (chosen_one, "turn_one", Some("no result".into())),
        };
        let picks = if chosen == chosen_one { picks_one } else if same_option(&options[chosen], &first) { first } else { options[chosen] };
        // the notes
        let ints = |v: &[u8]| Json::from(v.iter().map(|&k| Json::from(k as i64)).collect::<Vec<_>>());
        let mut x = Json::obj();
        x.set("policy", "best");
        x.set(
            "rounds",
            rounds
                .iter()
                .map(|r| {
                    let mut o = Json::obj();
                    o.set("options", r.options as i64);
                    o.set("worlds_per_option", r.worlds as i64);
                    o.set("playouts", r.playouts as i64);
                    o.set("positions", r.positions as i64);
                    o.set("calls", r.calls as i64);
                    o.set("ms", r2(r.ms));
                    o.set("predicted_ms", r.predicted_ms.map_or(Json::Null, r2));
                    o.set("stopped", r.stopped);
                    o
                })
                .collect::<Vec<_>>(),
        );
        x.set(
            "options",
            (0..n)
                .map(|o| {
                    let mut j = Json::obj();
                    let s = option_score(&res[o], blend);
                    j.set("playouts", per_opt_playouts[o] as i64);
                    j.set("results", res[o].len() as i64);
                    j.set("mean", s.map_or(Json::Null, |s| Json::from(s.0)));
                    j.set("worst", s.map_or(Json::Null, |s| Json::from(s.1)));
                    j.set("score", s.map_or(Json::Null, |s| Json::from(s.2)));
                    j
                })
                .collect::<Vec<_>>(),
        );
        let mut t = Json::obj();
        t.set("playout", trace_end);
        t.set("decisions", trace);
        x.set("trace", t);
        x.set("left", left.iter().map(|&o| Json::from(o as i64)).collect::<Vec<_>>());
        x.set("playouts", started as i64);
        x.set("ended", ended as i64);
        x.set("turn_cap_hits", capped as i64);
        x.set("cut", cut as i64);
        x.set("failed", failed as i64);
        x.set("replace_fixed", replace_fixed as i64);
        x.set("positions", positions as i64);
        x.set("calls", calls as i64);
        x.set("ours_missing", ours_missing as i64);
        x.set("obs_ms", r2(obs_ms));
        x.set("scorer_ms", r2(scorer_ms));
        x.set("previewturns", cap as i64);
        x.set("previewms", budget as i64);
        x.set("budget_stopped", budget_stopped);
        x.set("stop", stop);
        x.set("turn_one_chosen", chosen_one as i64);
        x.set("chosen", chosen as i64);
        x.set("chosen_by", by);
        x.set("reason", why.as_deref().map_or(Json::Null, |w| Json::from(short(w))));
        notes.set("playouts", x);
        notes.set("chosen", chosen as i64);
        notes.set("picks", ints(&picks));
        (picks, notes, failure)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halving_keeps_the_better_half_rounded_up() {
        assert_eq!((rounds_needed(36), rounds_needed(60), rounds_needed(2), rounds_needed(1)), (6, 6, 1, 1));
        // option results: 0 mean 0, 1 mean 1, 2 none, 3 mean -1, 4 mean 1 (ties 1: section 2.2
        // decides)
        let res = vec![vec![(0, 0.0)], vec![(0, 1.0)], vec![], vec![(0, -1.0)], vec![(1, 1.0)]];
        let one = vec![Some(0.0), Some(0.1), Some(0.9), Some(0.0), Some(0.2)];
        assert_eq!(halve(&[0, 1, 2, 3, 4], &res, &one, 0.8), vec![0, 1, 4]);
        assert_eq!(choose(&[0, 1, 4], &res, &one, 0.8), Some((4, "turn_one", Some("tie"))));
        assert_eq!(choose(&[0, 3], &res, &one, 0.8), Some((0, "playouts", None)));
        assert_eq!(choose(&[2], &res, &one, 0.8), None);
    }

    #[test]
    fn an_options_score_is_the_blend_over_its_worlds() {
        // world 0: +1, -1 (mean 0); world 1: +1; mean over playouts 1/3, worst world 0
        let s = option_score(&[(0, 1.0), (0, -1.0), (1, 1.0)], 0.8).unwrap();
        assert!((s.0 - 1.0 / 3.0).abs() < 1e-12 && s.1 == 0.0 && (s.2 - 0.8 / 3.0).abs() < 1e-12);
    }
}
