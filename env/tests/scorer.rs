//! The scorer interface of `lookahead` (contracts/SCORER.md): a searched step gives the real next
//! observation, the reply odds and the blend match a hand computation, a scripted scorer gives the scores
//! worked by hand, the material scorer plays games, positions are played on to the next turn request in
//! both replace orders, the history and lines played on are kept, and a scorer survives a panic and an
//! interrupt.

mod common;

use battle::ReqKind;
use cg_engine::sim::outcome::Seeded;
use cg_engine::sim::state::State;
use cg_engine::sim::Choice;
use emit::Emitter;
use env::batch::choice_of;
use env::observe::{observe_one, ObsArrays};
use env::scorer::{leaf_with, observe, root_views};
use env::teams::TeamMode;
use env::{BatchEnv, EnvConfig, Picker, RequestKind};
use std::sync::Arc;

/// Every array but `seat`, `kind`, `decision` and `set_fallbacks` (the scorer's positions carry their own).
fn same_obs(a: &ObsArrays, b: &ObsArrays) -> Vec<&'static str> {
    let mut d = Vec::new();
    let checks: [(&str, bool); 9] = [
        ("rows", a.rows == b.rows),
        ("row_ids", a.row_ids == b.row_ids),
        ("field", a.field == b.field),
        ("last", a.last == b.last),
        ("last_ids", a.last_ids == b.last_ids),
        ("mask", a.mask == b.mask),
        ("opp_prior", a.opp_prior == b.opp_prior),
        ("opp_preview", a.opp_preview == b.opp_preview),
        ("opp_preview_seen", a.opp_preview_seen == b.opp_preview_seen),
    ];
    for (k, ok) in checks {
        if !ok {
            d.push(k);
        }
    }
    d
}

/// Our seat's request before a step: its Battle, the request kind, the step count and episode.
struct Asked {
    b: battle::Battle,
    kind: ReqKind,
    steps: u32,
    episode: u64,
}

/// The scorer's way to a searched position (our Battle at the request as a Builder, the step's events
/// emitted from the State by a fresh emitter, the next request), replayed on real games with the real
/// State and outcomes: the Battle and the arrays reached equal those of the real next request of our seat
/// (`tensors(battle, opp_sets=...)` with the true sets), and where we are not asked next, the Battle. The
/// only differences come from an Illusion user's disguise, which a fresh emitter does not know (the search's
/// State has none either: `from_battle` takes what the Battle saw as true); with the game's own emitter there
/// are none.
#[test]
fn a_searched_step_gives_the_real_next_observation() {
    let pool = Arc::new(common::pool());
    let (mut compared, mut replaces, mut not_asked, mut skipped_refused, mut disguised, mut explained, mut labelled) = (0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
    let mut bad: Vec<String> = Vec::new();
    for seed in 0..6u64 {
        let cfg = EnvConfig { games: 1, seed: 9100 + seed, team_mode: TeamMode::AsGiven, max_steps: 400, checks: false, keep_records: false, auto_locked: true, replace_before_rows: false, pickers: [Picker::Random; 2] };
        let mut env = BatchEnv::new(pool.clone(), cfg);
        let mut rng = Seeded::new(seed);
        let mut asked: Option<Asked> = None;
        let mut legal = Vec::new();
        while env.games_done < 40 {
            let p = env.pending(0);
            if p.kind == RequestKind::Preview {
                env.act(&[0]).unwrap();
                continue;
            }
            let seat = p.seat as usize;
            let s = env.slot(0).clone();
            if seat == 0 {
                let kind = if p.kind == RequestKind::Replace { ReqKind::Replace } else { ReqKind::Turn };
                asked = Some(Asked { b: *env.battle(0, 0), kind, steps: s.steps, episode: s.episode });
            }
            env.legal_actions(0, &mut legal);
            let a = legal[rng.below(legal.len() as u32) as usize];
            env.act(&[a]).unwrap();
            let now = env.slot(0);
            if now.episode != s.episode || now.steps != s.steps + 1 {
                if now.episode == s.episode && now.steps == s.steps && !now.refused_here.is_empty() {
                    skipped_refused += 1;
                }
                continue;
            }
            let Some(q) = asked.as_ref().filter(|q| q.steps == s.steps && q.episode == s.episode) else { continue };
            let mut ch: [Option<Choice>; 2] = s.chosen;
            ch[seat] = choice_of(&s.state_opts[seat], a);
            let (picks, team) = (s.picks[1].unwrap(), s.rosters[1]);
            let st0: State = s.game.state;
            let root = root_views(&q.b, q.kind, &st0, &team, picks);
            let mut r = s.game.rng.clone();
            let mut rows = Vec::new();
            let (st1, v) = leaf_with(&root, &st0, ch, &mut r, &mut rows).unwrap();
            assert!(st1 == now.game.state, "seed {} ep {} turn {}: the replayed step reached another State", seed, s.episode, st0.turn);
            // the real game's emitter knows an Illusion user's disguise; the search's starts from the State
            let dis = s.seats.emitter.disguise != Emitter::new(&st0).disguise;
            disguised += dis as usize;
            let mut root_real = root.clone();
            root_real.seats.emitter = s.seats.emitter;
            let (_, vr) = leaf_with(&root_real, &st0, ch, &mut s.game.rng.clone(), &mut rows).unwrap();
            let ctx = format!("seed {} ep {} turn {} kind {:?}", seed, s.episode, st0.turn, q.kind);
            let real_b = env.battle(0, 0);
            let pn = env.pending(0);
            // the opponent's choice as the scorer maps it is the action its label records
            let lab = env.labels()[0][0];
            if lab.valid && !lab.refused {
                let e = env::labels::opp_entries(&q.b, &st0, 0, &team, picks, q.kind == ReqKind::Replace, &[ch[1]]);
                labelled += 1;
                if e[0] != lab.opp_action {
                    bad.push(format!("{}: their choice {:?} maps to {}, the label says {}", ctx, ch[1], e[0], lab.opp_action));
                }
            }
            let mut check = |name: &str, d: bool, by_emitter: bool| {
                if d {
                    if by_emitter && dis {
                        explained += 1;
                    } else {
                        bad.push(format!("{}: {}", ctx, name));
                    }
                }
            };
            check("Battle (real emitter)", vr.battle(0) != real_b, false);
            check("Battle", v.battle(0) != real_b, true);
            if pn.seat != 0 {
                not_asked += 1;
                continue;
            }
            compared += 1;
            let rk = if pn.kind == RequestKind::Replace { ReqKind::Replace } else { ReqKind::Turn };
            replaces += (rk == ReqKind::Replace) as usize;
            let mut want = ObsArrays::new(1);
            let sets = env::opp_sets::true_rows(real_b, &team, picks);
            let falls = observe_one(&mut want.batch(), 0, real_b, rk, None, Some(&sets), Some(&now.opts[0]), None, true);
            assert_eq!(falls, 0, "{}: the true sets fell back", ctx);
            for (name, view, by_emitter) in [("arrays (real emitter)", &vr, false), ("arrays", &v, true)] {
                let mut got = ObsArrays::new(1);
                observe(view, &mut got, 0).unwrap();
                let d = same_obs(&got, &want);
                check(name, !d.is_empty(), by_emitter);
                assert_eq!(got.kind[0], if rk == ReqKind::Replace { 2 } else { 1 }, "{}", ctx);
            }
        }
    }
    eprintln!("compared {} ({} replace), Battle only (we are not asked next) {}, refusals skipped {}, steps under a disguise {}, differences under a disguise {}, opposing choices checked against their label {}, others {}", compared, replaces, not_asked, skipped_refused, disguised, explained, labelled, bad.len());
    for b in bad.iter().take(10) {
        eprintln!("  {}", b);
    }
    assert!(compared > 3000 && replaces > 100 && labelled > 3000, "{} {} {}", compared, replaces, labelled);
    assert!(bad.is_empty(), "{} differences", bad.len());
}

#[test]
fn reply_odds_and_the_blend_by_hand() {
    use env::scorer::{blended, reply_odds};
    let mut odds = [0f32; 14];
    odds[0] = 0.2;
    odds[9] = 0.3;
    odds[4] = 0.1;
    odds[13] = 0.4;
    // two choices share action 0; action 13 is no choice: dropped
    let p = reply_odds(&odds, &[0, 0, 9, 4]);
    let want = [1.0 / 6.0, 1.0 / 6.0, 0.5, 1.0 / 6.0];
    for (a, b) in p.iter().zip(want) {
        assert!((a - b).abs() < 1e-6, "{:?}", p);
    }
    // nothing left on the choices: all equal
    assert_eq!(reply_odds(&odds, &[1, 2]), vec![0.5, 0.5]);
    let mut neg = [0f32; 14];
    neg[1] = -1.0;
    neg[2] = f32::NAN;
    assert_eq!(reply_odds(&neg, &[1, 2, 3, 4]), vec![0.25; 4]);
    // the failed fourth is left out: mean (1/6 - 1/6 + 0.25) / (5/6) = 0.3, worst -1
    let s = blended(&[1.0, -1.0, 0.5, f64::NAN], &p, 0.8).unwrap();
    assert!((s - (0.8 * 0.3 - 0.2)).abs() < 1e-6, "{}", s);
    assert_eq!(blended(&[f64::NAN], &[1.0], 0.8), None);
    assert!((blended(&[2.0, 4.0], &[0.0, 0.0], 1.0).unwrap() - 3.0).abs() < 1e-12, "no odds left: equal");
    assert!((blended(&[2.0, 4.0], &[0.25, 0.75], 0.0).unwrap() - 2.0).abs() < 1e-12, "blend 0: the worst");
}

/// Every turn and replace Battle of `games` games of tower against max damage, with the request kind.
fn battles(games: u64, seed: u64) -> Vec<(battle::Battle, ReqKind)> {
    use env::batch::preview_action;
    let cfg = EnvConfig { games: 1, seed, team_mode: TeamMode::AsGiven, max_steps: 1000, checks: false, keep_records: false, auto_locked: true, replace_before_rows: true, pickers: [Picker::Manual; 2] };
    let mut env = BatchEnv::new(Arc::new(common::pool()), cfg);
    let mut ps = [env::builtin::by_name("tower").unwrap(), env::builtin::by_name("max_damage").unwrap()];
    let mut out = vec![];
    let mut rng = players::Rng::new(seed);
    let mut lg = Vec::new();
    while env.games_done < games {
        let p = env.pending(0);
        let seat = p.seat as usize;
        let b = *env.battle(0, seat);
        let act = match p.kind {
            RequestKind::Preview => preview_action(ps[seat].teampreview(&b, &mut rng)).unwrap(),
            k => {
                let rk = if k == RequestKind::Replace { ReqKind::Replace } else { ReqKind::Turn };
                if battle::legal(&b, rk).count() > 1 {
                    out.push((b, rk));
                }
                ps[seat].choose_move(&b, rk, &mut rng) as u16
            }
        };
        env.legal_actions(0, &mut lg);
        env.act(&[if lg.contains(&act) { act } else { lg[0] }]).unwrap();
    }
    out
}

/// A scorer whose answers make the scores computable: a leaf's value from our action, their action and
/// the world; a root's odds rising with the action (13, never a choice, included), or for every third
/// world only on 11..13 (nothing on a choice: all equal). Keeps every batch it is given.
struct Script {
    seen: std::sync::Arc<std::sync::Mutex<Vec<env::scorer::Batch>>>,
    history: usize,
}

fn script_value(p: &env::scorer::Position) -> f32 {
    if p.root {
        0.5
    } else {
        0.1 * p.our_action as f32 - 0.02 * p.their_action as f32 + 0.001 * p.world as f32
    }
}

fn script_odds(world: u16) -> [f32; 14] {
    let mut o = [0f32; 14];
    for (k, x) in o.iter_mut().enumerate() {
        *x = if world % 3 == 2 { if k >= 11 { 1.0 } else { 0.0 } } else { (k + 1) as f32 };
    }
    o
}

impl env::scorer::Scorer for Script {
    fn scale(&self) -> (f64, f64) {
        (-1.0, 1.0)
    }
    fn history(&self) -> usize {
        self.history
    }
    fn notes(&mut self) -> Option<String> {
        Some("{\"script\": 1}".into())
    }
    fn score(&mut self, batch: &env::scorer::Batch, values: &mut [f32], odds: &mut [f32]) -> Result<(), String> {
        for (i, p) in batch.positions.iter().enumerate() {
            values[i] = script_value(p);
            odds[i * 14..(i + 1) * 14].copy_from_slice(&script_odds(p.world));
        }
        self.seen.lock().unwrap().push(batch.clone());
        Ok(())
    }
}

/// The scores of the scripted scorer, recomputed by hand: one batch per decision holding every world's root
/// and every leaf not at a game's end; the opposing choices' actions as the batch carries them; the odds
/// mapped (dropped where no choice, all equal when nothing is left); the 0.8 / 0.2 blend; the worlds' mean.
#[test]
fn a_scripted_scorer_gives_the_scores_by_hand() {
    use env::lookahead::{Config, LookaheadPlayer};
    let bs = battles(30, 7);
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut p = LookaheadPlayer::with_scorer(Config::parse("lookahead@threads=2,worlds=5,rewardmix=0").unwrap(), Box::new(Script { seen: seen.clone(), history: 0 })).unwrap();
    let (mut decisions, mut uniform, mut dropped, mut ended, mut leaves, mut replace) = (0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
    let (mut exact, mut played_on) = (0usize, 0usize);
    for (k, (b, kind)) in bs.iter().enumerate() {
        let Ok(an) = p.analyse(b, *kind, k as u64) else { continue };
        decisions += 1;
        replace += (*kind == ReqKind::Replace) as usize;
        let batches = seen.lock().unwrap();
        assert_eq!(batches.len(), decisions, "one call per decision");
        let batch = batches.last().unwrap();
        let sd = an.scored.as_ref().expect("scored");
        assert_eq!((an.depth, sd.positions, batch.len()), (1, batch.len(), batch.obs.seat.len()));
        assert_eq!(batch.worlds, an.runs.iter().map(|r| r.id.clone()).collect::<Vec<_>>());
        assert_eq!(batch.battle_key, b.key);
        let mut wsum = (0.0, 0.0, vec![(0.0, 0.0); an.actions.len()]);
        for (w, r) in an.runs.iter().enumerate() {
            let roots: Vec<usize> = (0..batch.len()).filter(|&i| batch.positions[i].root && batch.positions[i].world == w as u16).collect();
            assert_eq!(roots.len(), 1);
            let root = roots[0];
            assert_eq!(batch.obs.kind[root], if *kind == ReqKind::Replace { 2 } else { 1 });
            // the odds, by hand
            let o = script_odds(w as u16);
            let raw: Vec<f64> = r.opp_actions.iter().map(|&e| o[e as usize] as f64 / r.opp_actions.iter().filter(|&&x| x == e).count() as f64).collect();
            let total: f64 = raw.iter().sum();
            let want: Vec<f64> = if total > 0.0 { raw.iter().map(|x| x / total).collect() } else { vec![1.0 / raw.len() as f64; raw.len()] };
            uniform += (total == 0.0) as usize;
            dropped += (total > 0.0) as usize;
            assert_eq!(r.odds.len(), r.theirs.len());
            for (a, b) in r.odds.iter().zip(&want) {
                assert!((a - b).abs() < 1e-9, "world {}: odds {:?}, want {:?}", w, r.odds, want);
            }
            assert_eq!(r.value, Some(0.5));
            // the leaves: their place, our action and theirs, their value. A line with no replacement after its
            // step is one position: the matrix holds its value. A line with replacements played on is our best
            // replacement over their blended ones (`Node::value`), whose branches may be positions or finished
            // games (-1, 0, 1); our replace requests inside it (`between`) are sent but not read back: such a
            // pair's value lies within its positions' values and the finished games'.
            let mut found = vec![vec![false; r.theirs.len()]; an.actions.len()];
            let mut lines: std::collections::BTreeMap<(usize, usize), Vec<f64>> = Default::default();
            for p in batch.positions.iter().filter(|p| !p.root && p.world == w as u16) {
                leaves += 1;
                assert_eq!(p.root_index as usize, root);
                let (i, j) = (p.ours as usize, p.theirs as usize);
                assert_eq!((p.our_action as usize, p.their_action), (an.actions[i], r.opp_actions[j]));
                found[i][j] = true;
                if p.between {
                    continue;
                }
                if p.after == 0 {
                    assert!((r.matrix[i][j] - script_value(p) as f64).abs() < 1e-9);
                    exact += 1;
                } else {
                    lines.entry((i, j)).or_default().push(script_value(p) as f64);
                }
            }
            for ((i, j), vs) in lines {
                let lo = vs.iter().copied().fold(-1.0f64, f64::min);
                let hi = vs.iter().copied().fold(1.0f64, f64::max);
                let x = r.matrix[i][j];
                assert!(x.is_nan() || (lo - 1e-9..=hi + 1e-9).contains(&x), "{} outside {:?}", x, vs);
                played_on += 1;
            }
            for i in 0..an.actions.len() {
                for j in 0..r.theirs.len() {
                    if !found[i][j] {
                        ended += 1;
                        assert!([-1.0, 0.0, 1.0].contains(&r.matrix[i][j]) || r.matrix[i][j].is_nan(), "{}", r.matrix[i][j]);
                    }
                }
                // the blend, by hand
                let row = &r.matrix[i];
                let ok: Vec<usize> = (0..row.len()).filter(|&j| !row[j].is_nan()).collect();
                let pw: f64 = ok.iter().map(|&j| want[j]).sum();
                let mean = ok.iter().map(|&j| want[j] * row[j]).sum::<f64>() / pw;
                let worst = ok.iter().map(|&j| row[j]).fold(f64::INFINITY, f64::min);
                let s = 0.8 * mean + 0.2 * worst;
                assert!((r.scores[i].unwrap() - s).abs() < 1e-9, "world {} action {}", w, i);
                wsum.2[i].0 += s * r.weight;
                wsum.2[i].1 += r.weight;
            }
            wsum.0 += 0.5 * r.weight;
            wsum.1 += r.weight;
        }
        for (i, (sum, wt)) in wsum.2.iter().enumerate() {
            assert!((an.scores[i].unwrap() - sum / wt).abs() < 1e-9, "the worlds' weighted mean");
        }
        assert!((sd.value.unwrap() - wsum.0 / wsum.1).abs() < 1e-9);
    }
    println!("decisions {} ({} replace), worlds with odds dropped {} / all equal {}, leaves asked {} ({} one position, {} lines played on), not asked (game over) {}", decisions, replace, dropped, uniform, leaves, exact, played_on, ended);
    assert!(decisions > 200 && replace > 10 && uniform > 50 && dropped > 100 && ended > 0 && exact > 10000 && played_on > 1000);
    // the reply's notes carry each world's odds, lined up with its choices, and the scorer's summary
    let (b, kind) = bs.iter().find(|(b, k)| *k == ReqKind::Turn && battle::legal(b, *k).count() > 2).unwrap();
    use players::Player;
    p.choose_move(b, *kind, &mut players::Rng::new(1));
    let notes = p.search_notes().unwrap().to_string();
    let n = battle::json::Json::parse(&notes).unwrap();
    let worlds = n.get("worlds").and_then(|w| w.as_arr()).unwrap();
    for w in worlds {
        let theirs = w.get("theirs").and_then(|x| x.as_arr()).unwrap().len();
        assert_eq!(w.get("odds").and_then(|x| x.as_arr()).unwrap().len(), theirs);
        assert_eq!(w.get("opp_actions").and_then(|x| x.as_arr()).unwrap().len(), theirs);
        assert!(w.get("value").is_some());
    }
    let sc = n.get("scorer").unwrap();
    assert!(sc.get("positions").is_some() && sc.get("value").is_some() && sc.get("blend").is_some());
    assert_eq!(sc.get("notes").and_then(|x| x.get("script")).and_then(|x| x.as_f64()), Some(1.0), "the scorer's own notes");
}

#[test]
fn a_scorer_searches_one_turn() {
    use env::lookahead::{Config, LookaheadPlayer};
    let mk = |n: &str| LookaheadPlayer::with_scorer(Config::parse(n).unwrap(), Box::new(env::scorer::Material::default()));
    // 0.4: depth 1..4 with a scorer (env/tests/scorer_depth.rs), 5 refused
    let e = mk("lookahead@threads=2,depth=5").err().unwrap();
    assert!(e.contains("depth=5") && e.contains("depth 1..4"), "{}", e);
    assert_eq!(mk("lookahead@threads=2,depth=3,worlds=2").unwrap().cfg.depth, 3);
    let p = mk("lookahead@threads=2").unwrap();
    assert_eq!((p.cfg.depth, p.cfg.samples, p.cfg.blend), (1, 1, 0.8));
    let p = mk("lookahead@threads=2,depth=1,samples=3,blend=0.5").unwrap();
    assert_eq!((p.cfg.depth, p.cfg.samples, p.cfg.blend), (1, 3, 0.5));
    assert!(Config::check("lookahead@threads=2,blend=1.5").unwrap_err().contains("blend"));
    // without a scorer the options stay as they are
    assert_eq!(Config::parse("lookahead@threads=2,blend=0.3").map(|c| (c.depth, c.samples)), Some((2, 4)));
}

/// The material scorer plays whole games against tower: legal choices, one scorer call per searched
/// decision, no failed call, few fallbacks.
#[test]
fn the_material_scorer_plays_games() {
    use env::batch::preview_action;
    use env::lookahead::{Config, LookaheadPlayer};
    use players::Player;
    let cfg = EnvConfig { games: 1, seed: 61, team_mode: TeamMode::AsGiven, max_steps: 1000, checks: true, keep_records: true, auto_locked: true, replace_before_rows: true, pickers: [Picker::Manual; 2] };
    let mut env = BatchEnv::new(Arc::new(common::pool()), cfg);
    let mut ps: [Box<dyn Player>; 2] = [Box::new(LookaheadPlayer::with_scorer(Config::parse("lookahead@threads=2").unwrap(), Box::new(env::scorer::Material::default())).unwrap()), env::builtin::by_name("tower").unwrap()];
    let (mut lg, mut outside) = (Vec::new(), 0);
    while env.games_done < 30 {
        let p = env.pending(0);
        let seat = p.seat as usize;
        let who = (seat + env.games_done as usize) % 2;
        let b = *env.battle(0, seat);
        let mut rng = players::Rng::new(env.decisions);
        let act = match p.kind {
            RequestKind::Preview => preview_action(ps[who].teampreview(&b, &mut rng)).unwrap(),
            k => {
                let rk = if k == RequestKind::Replace { ReqKind::Replace } else { ReqKind::Turn };
                let a = ps[who].choose_move(&b, rk, &mut rng);
                outside += (who == 0 && !battle::legal(&b, rk).mask[a]) as usize;
                a as u16
            }
        };
        env.legal_actions(0, &mut lg);
        env.act(&[if lg.contains(&act) { act } else { lg[0] }]).unwrap();
    }
    let f: std::collections::BTreeMap<_, _> = ps[0].fired().into_iter().collect();
    println!("{:?}", f);
    assert_eq!(outside, 0);
    assert_eq!(env.counters.anomalies.unexplained() + env.counters.errors, 0);
    assert_eq!(f["scorer_errors"], 0);
    assert_eq!(f["scorer_calls"], f["scorer_decisions"]);
    assert_eq!(f["scorer_decisions"], f["search"] + f["search_replace"]);
    assert!(f["scorer_decisions"] > 150 && f["scorer_positions"] > 10 * f["scorer_decisions"], "{:?}", f);
    assert!(f["fallback"] * 50 <= f["decisions"], "{:?}", f);
}

/// The search's lines played on to our next turn request, replayed on real games with the real States and
/// outcomes from each turn request of ours: through every step between (our replacements and theirs), the
/// Battle and arrays at our next turn request equal the real ones, in both orders of the environment (a
/// replace request before or after its turn's rows): played on to a turn request, the order does not matter.
#[test]
fn played_on_to_the_next_turn_request_in_both_orders() {
    let pool = Arc::new(common::pool());
    for rbr in [false, true] {
        let (mut compared, mut through_replace, mut disguised, mut between) = (0usize, 0usize, 0usize, 0usize);
        let mut bad: Vec<String> = Vec::new();
        for seed in 0..4u64 {
            let cfg = EnvConfig { games: 1, seed: 9300 + seed, team_mode: TeamMode::AsGiven, max_steps: 400, checks: false, keep_records: false, auto_locked: true, replace_before_rows: rbr, pickers: [Picker::Random; 2] };
            let mut env = BatchEnv::new(pool.clone(), cfg);
            let mut rng = Seeded::new(seed + 50);
            // from our last turn request: its Battle, the State, the emitter then, and the steps since
            let mut chain: Option<(battle::Battle, State, emit::Emitter, Vec<(State, Seeded, [Option<Choice>; 2])>, Vec<(usize, battle::Battle, cg_engine::sim::SideOptions)>)> = None;
            let mut legal = Vec::new();
            while env.games_done < 40 {
                let p = env.pending(0);
                if p.kind == RequestKind::Preview {
                    chain = None;
                    env.act(&[0]).unwrap();
                    continue;
                }
                let seat = p.seat as usize;
                let s = env.slot(0).clone();
                if seat == 0 && p.kind == RequestKind::Turn {
                    if let Some((b0, st0, em, steps, reps)) = chain.take().filter(|c| !c.3.is_empty()) {
                        let (picks, team) = (s.picks[1].unwrap(), s.rosters[1]);
                        let dis = em.disguise != Emitter::new(&st0).disguise;
                        let mut v = env::scorer::root_views_in(&b0, ReqKind::Turn, &st0, &team, picks, !rbr);
                        v.seats.emitter = em;
                        let mut rows = Vec::new();
                        let mut st = st0;
                        for (k, (sx, r, ch)) in steps.iter().enumerate() {
                            assert!(st == *sx);
                            let (s1, v1) = leaf_with(&v, &st, *ch, &mut r.clone(), &mut rows).unwrap();
                            st = s1;
                            v = v1;
                            // our replace request inside the line, in the environment's order
                            for (_, rb, ro) in reps.iter().filter(|x| x.0 == k + 1) {
                                between += 1;
                                let c = format!("rbr {} seed {} ep {} replace after step {}", rbr, seed, s.episode, k + 1);
                                // the game refused a choice at this request and asked again: the Battle holds the
                                // refusal, which a line played from the turn request cannot
                                if rb.refused.iter().any(|x| *x) {
                                    continue;
                                }
                                if v.battle(0) != rb {
                                    bad.push(format!("{}: Battle differs", c));
                                }
                                let mut want = ObsArrays::new(1);
                                let sets = env::opp_sets::true_rows(rb, &team, picks);
                                observe_one(&mut want.batch(), 0, rb, ReqKind::Replace, None, Some(&sets), Some(ro), None, true);
                                let mut got = ObsArrays::new(1);
                                observe(&v, &mut got, 0).unwrap();
                                let d = same_obs(&got, &want);
                                if !d.is_empty() || got.kind[0] != 2 {
                                    bad.push(format!("{}: arrays differ: {:?}", c, d));
                                }
                            }
                        }
                        assert!(st == s.game.state);
                        compared += 1;
                        through_replace += (steps.len() > 1) as usize;
                        disguised += dis as usize;
                        let ctx = format!("rbr {} seed {} ep {} turn {} steps {}", rbr, seed, s.episode, st.turn, steps.len());
                        if v.battle(0) != env.battle(0, 0) {
                            bad.push(format!("{}: Battle differs", ctx));
                        }
                        let mut want = ObsArrays::new(1);
                        let sets = env::opp_sets::true_rows(env.battle(0, 0), &team, picks);
                        observe_one(&mut want.batch(), 0, env.battle(0, 0), ReqKind::Turn, None, Some(&sets), Some(&s.opts[0]), None, true);
                        let mut got = ObsArrays::new(1);
                        observe(&v, &mut got, 0).unwrap();
                        let d = same_obs(&got, &want);
                        if !d.is_empty() || got.kind[0] != 1 {
                            bad.push(format!("{}: arrays differ: {:?}", ctx, d));
                        }
                    }
                    chain = Some((*env.battle(0, 0), s.game.state, s.seats.emitter, Vec::new(), Vec::new()));
                }
                if seat == 0 && p.kind == RequestKind::Replace {
                    if let Some(c) = chain.as_mut() {
                        c.4.push((c.3.len(), *env.battle(0, 0), s.opts[0]));
                    }
                }
                env.legal_actions(0, &mut legal);
                let a = legal[rng.below(legal.len() as u32) as usize];
                env.act(&[a]).unwrap();
                let now = env.slot(0);
                if now.episode != s.episode || now.steps > s.steps + 1 {
                    chain = None;
                    continue;
                }
                if now.steps == s.steps + 1 {
                    let mut ch: [Option<Choice>; 2] = s.chosen;
                    ch[seat] = choice_of(&s.state_opts[seat], a);
                    if let Some(c) = chain.as_mut() {
                        c.3.push((s.game.state, s.game.rng.clone(), ch));
                    }
                }
            }
        }
        eprintln!("replace before rows {}: compared {} turn requests ({} through replacements) and {} replace requests of ours between, under a disguise {}, differences {}", rbr, compared, through_replace, between, disguised, bad.len());
        for b in bad.iter().take(10) {
            eprintln!("  {}", b);
        }
        assert!(compared > 2000 && through_replace > 300 && between > 200, "{} {} {}", compared, through_replace, between);
        assert!(bad.is_empty(), "{} differences", bad.len());
    }
}

/// A digest of position `i`'s arrays (all nine, and `kind`).
fn pos_digest(b: &env::scorer::Batch, i: usize) -> u64 {
    use env::observe::{ROWS_LEN, ROW_IDS_LEN};
    let o = &b.obs;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    use std::hash::{Hash, Hasher};
    o.rows[i * ROWS_LEN..(i + 1) * ROWS_LEN].iter().for_each(|x| x.to_bits().hash(&mut h));
    o.row_ids[i * ROW_IDS_LEN..(i + 1) * ROW_IDS_LEN].hash(&mut h);
    o.field[i * 86..(i + 1) * 86].iter().for_each(|x| x.to_bits().hash(&mut h));
    o.last[i * 45..(i + 1) * 45].iter().for_each(|x| x.to_bits().hash(&mut h));
    o.last_ids[i * 4..(i + 1) * 4].hash(&mut h);
    o.mask[i * 14..(i + 1) * 14].hash(&mut h);
    o.opp_prior[i * 14..(i + 1) * 14].iter().for_each(|x| x.to_bits().hash(&mut h));
    o.opp_preview[i * 6..(i + 1) * 6].hash(&mut h);
    o.opp_preview_seen[i * 6..(i + 1) * 6].hash(&mut h);
    o.kind[i].hash(&mut h);
    h.finish()
}

#[derive(Default, Debug)]
struct HistoryRun {
    searched: usize,
    matched: usize,
    after: usize,
    leaves: usize,
    hist: usize,
    betweens: usize,
    with_prev: usize,
    /// every batch's digest, in order
    digests: Vec<u64>,
}

/// `games` games of `la` against tower (or against itself, `both`), checking every batch: each world's
/// history has min(want, earlier requests of that side) entries, then the root, then lines; between
/// positions are our replace requests; and every history entry whose world held the same builds at that
/// request equals, in all its arrays, the root that world had then (so the entries are those requests,
/// oldest first).
fn history_run(la: &mut env::lookahead::LookaheadPlayer, seen: &std::sync::Arc<std::sync::Mutex<Vec<env::scorer::Batch>>>, want: usize, seed: u64, games: u64, both: bool) -> HistoryRun {
    use env::batch::preview_action;
    use players::Player;
    let cfg = EnvConfig { games: 1, seed, team_mode: TeamMode::AsGiven, max_steps: 1000, checks: false, keep_records: false, auto_locked: true, replace_before_rows: true, pickers: [Picker::Manual; 2] };
    let mut env = BatchEnv::new(Arc::new(common::pool()), cfg);
    let mut tower = env::builtin::by_name("tower").unwrap();
    let mut lg = Vec::new();
    let mut r = HistoryRun::default();
    // per side: requests asked this game, and per searched request the (world id, builds) -> root digest
    let mut asked = [0usize; 2];
    let mut roots: [Vec<Vec<(String, String, u64)>>; 2] = [Vec::new(), Vec::new()];
    let mut reask = [false; 2];
    while env.games_done < games {
        let p = env.pending(0);
        let seat = p.seat as usize;
        let mine = both || seat == (env.games_done as usize) % 2;
        let b = *env.battle(0, seat);
        let mut rng = players::Rng::new(env.decisions);
        if p.kind == RequestKind::Preview {
            let pk = if mine { la.teampreview(&b, &mut rng) } else { tower.teampreview(&b, &mut rng) };
            // the preview's own batch (contracts/SCORER.md 0.5, section 2.2) is not a decision's
            seen.lock().unwrap().retain(|x| !x.preview);
            asked[seat] = 0;
            roots[seat].clear();
            env.act(&[preview_action(pk).unwrap()]).unwrap();
            continue;
        }
        let rk = if p.kind == RequestKind::Replace { ReqKind::Replace } else { ReqKind::Turn };
        let a = if mine { la.choose_move(&b, rk, &mut rng) } else { tower.choose_move(&b, rk, &mut rng) };
        // a request asked again after the game refused our choice is the same request
        if mine && std::mem::replace(&mut reask[seat], false) {
            asked[seat] -= 1;
            roots[seat].pop();
        }
        if mine {
            let batch = seen.lock().unwrap().pop();
            let mut now = Vec::new();
            if let Some(batch) = batch {
                r.searched += 1;
                let mut d = 0u64;
                for i in 0..batch.len() {
                    d = d.wrapping_mul(1_000_003).wrapping_add(pos_digest(&batch, i));
                }
                r.digests.push(d);
                let notes = la.search_notes().unwrap();
                let threes: Vec<String> = notes.get("worlds").and_then(|w| w.as_arr()).unwrap().iter().map(|w| w.get("three").unwrap().to_string()).collect();
                for w in 0..batch.worlds.len() {
                    let ps: Vec<usize> = (0..batch.len()).filter(|&i| batch.positions[i].world == w as u16).collect();
                    let nh = ps.iter().take_while(|&&i| batch.positions[i].history).count();
                    assert_eq!(nh, asked[seat].min(want), "history of world {}", w);
                    r.hist += nh;
                    let root = ps[nh];
                    assert!(batch.positions[root].root && ps[..nh].iter().all(|&i| batch.positions[i].root_index as usize == root));
                    assert_eq!(batch.obs.kind[root], if rk == ReqKind::Replace { 2 } else { 1 });
                    for (j, &i) in ps[..nh].iter().enumerate() {
                        let req = asked[seat] - nh + j;
                        if let Some((_, _, dg)) = roots[seat][req].iter().find(|(id, three, _)| *id == batch.worlds[w] && *three == threes[w]) {
                            assert_eq!(*dg, pos_digest(&batch, i), "world {}: history entry {} is not the root it had at that request", batch.worlds[w], j);
                            r.matched += 1;
                        }
                    }
                    for &i in &ps[nh + 1..] {
                        let q = &batch.positions[i];
                        assert!(!q.root && !q.history && q.root_index as usize == root);
                        if q.prev >= 0 {
                            let bt = &batch.positions[q.prev as usize];
                            assert!(bt.between && (q.prev as usize) < i && bt.world == q.world && (bt.ours, bt.theirs) == (q.ours, q.theirs));
                        }
                        if q.between {
                            assert_eq!(batch.obs.kind[i], 2, "a between position is our replace request");
                            r.betweens += 1;
                            continue;
                        }
                        assert!(batch.obs.kind[i] == 1 || batch.obs.kind[i] == 3, "a leaf at a replace request");
                        r.leaves += 1;
                        r.after += (q.after > 0) as usize;
                        r.with_prev += (q.prev >= 0) as usize;
                    }
                    now.push((batch.worlds[w].clone(), threes[w].clone(), pos_digest(&batch, root)));
                }
            }
            roots[seat].push(now);
            asked[seat] += 1;
            assert_eq!(la.requests(&b), asked[seat], "every request of ours stored once: turn {} kind {:?}", b.turn, rk);
        }
        env.legal_actions(0, &mut lg);
        let r0 = env.counters.refusals;
        env.act(&[if lg.contains(&(a as u16)) { a as u16 } else { lg[0] }]).unwrap();
        reask[seat] = mine && env.counters.refusals > r0;
    }
    r
}

/// With a history wanted, each world's positions are its earlier requests of ours in this battle (every
/// request asked, single-action ones included, oldest first, at most the number wanted), the root, then
/// lines; leaves are at a turn request of ours or where we have no choice (never at a replace request:
/// pending replacements are played on, our replace requests sent as between positions). A history entry is
/// the request re-observed with the world's current builds: where the world held the same builds then, it
/// equals the root it had at that request in every array.
#[test]
fn history_and_lines_played_on() {
    use env::lookahead::{Config, LookaheadPlayer};
    let want = 15usize;
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut la = LookaheadPlayer::with_scorer(Config::parse("lookahead@threads=2").unwrap(), Box::new(Script { seen: seen.clone(), history: want })).unwrap();
    let r = history_run(&mut la, &seen, want, 67, 30, false);
    println!("a stored request: {} bytes (Battle)", std::mem::size_of::<battle::Battle>() + std::mem::size_of::<ReqKind>());
    println!("{:?}", HistoryRun { digests: vec![], ..r });
    let r = history_run(&mut la, &seen, want, 67, 30, false);
    assert!(r.searched > 150 && r.matched > 1000 && r.after > 100 && r.betweens > 100 && r.with_prev > r.betweens, "{:?}", HistoryRun { digests: vec![], ..r });
}

/// The store is safe without the caller's help: the same games played again by the same player give the
/// same batches (the earlier run's requests are not taken for this one's), and one player on both seats of
/// a game keeps each side's requests apart.
#[test]
fn history_store_on_a_rerun_and_both_seats() {
    use env::lookahead::{Config, LookaheadPlayer};
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut la = LookaheadPlayer::with_scorer(Config::parse("lookahead@threads=2,worlds=2").unwrap(), Box::new(Script { seen: seen.clone(), history: 6 })).unwrap();
    let a = history_run(&mut la, &seen, 6, 71, 5, false);
    let b = history_run(&mut la, &seen, 6, 71, 5, false);
    assert!(a.searched > 25 && a.digests == b.digests, "{} {}", a.digests.len(), b.digests.len());
    let mut fresh = LookaheadPlayer::with_scorer(Config::parse("lookahead@threads=2,worlds=2").unwrap(), Box::new(Script { seen: seen.clone(), history: 6 })).unwrap();
    assert_eq!(history_run(&mut fresh, &seen, 6, 71, 5, false).digests, a.digests, "a fresh player");
    let both = history_run(&mut la, &seen, 6, 73, 3, true);
    assert!(both.searched > 40 && both.matched > 50, "{:?}", HistoryRun { digests: vec![], ..both });
    // a repeat is stored once; a request asked again after a refusal replaces the one it repeats
    let bt = both_battle(73);
    let mut la = LookaheadPlayer::with_scorer(Config::parse("lookahead@threads=2").unwrap(), Box::new(Script { seen: seen.clone(), history: 3 })).unwrap();
    la.record(&bt, ReqKind::Turn);
    la.record(&bt, ReqKind::Turn);
    assert_eq!(la.requests(&bt), 1);
    let mut again = bt;
    again.refused[0] = true;
    la.record(&again, ReqKind::Turn);
    assert_eq!(la.requests(&bt), 1);
    let mut no_history = LookaheadPlayer::with_scorer(Config::parse("lookahead@threads=2").unwrap(), Box::new(env::scorer::Material::default())).unwrap();
    no_history.record(&bt, ReqKind::Turn);
    assert_eq!(no_history.requests(&bt), 0, "nothing kept without a history wanted");
}

/// Seat 0's Battle at its first turn request of a game.
fn both_battle(seed: u64) -> battle::Battle {
    let cfg = EnvConfig { games: 1, seed, team_mode: TeamMode::AsGiven, max_steps: 1000, checks: false, keep_records: false, auto_locked: true, replace_before_rows: true, pickers: [Picker::Random; 2] };
    let env = BatchEnv::new(Arc::new(common::pool()), cfg);
    *env.battle(0, env.pending(0).seat as usize)
}

/// A scorer that panics on its second call: the player keeps its scorer, counts the failure and says so.
struct Boom {
    calls: usize,
}

impl env::scorer::Scorer for Boom {
    fn scale(&self) -> (f64, f64) {
        (-1.0, 1.0)
    }
    fn score(&mut self, b: &env::scorer::Batch, values: &mut [f32], odds: &mut [f32]) -> Result<(), String> {
        self.calls += 1;
        if self.calls == 2 {
            panic!("boom");
        }
        env::scorer::Material::default().score(b, values, odds)
    }
}

#[test]
fn a_panic_keeps_the_scorer() {
    use env::lookahead::{Config, LookaheadPlayer};
    use players::Player;
    let bs = battles(3, 11);
    let mut p = LookaheadPlayer::with_scorer(Config::parse("lookahead@threads=2").unwrap(), Box::new(Boom { calls: 0 })).unwrap();
    let mut by = Vec::new();
    let mut fell = Vec::new();
    for (k, (b, kind)) in bs.iter().enumerate().take(6) {
        p.choose_move(b, *kind, &mut players::Rng::new(k as u64));
        let n = p.search_notes().unwrap();
        by.push((n.get("answered_by").and_then(|x| x.as_str()).unwrap().to_string(), n.get("reason").and_then(|x| x.as_str()).map(String::from)));
        fell.extend(p.fallback_reason().map(String::from));
    }
    let f: std::collections::BTreeMap<_, _> = p.fired().into_iter().collect();
    // the cause of every fallback answer is given (ScorerPlayer.errors)
    assert_eq!(fell.len(), 1);
    assert!(fell[0].contains("panic in the search with the scorer: boom"));
    assert_eq!(by[1].0, "fallback");
    assert!(by[1].1.as_deref().unwrap().contains("panic in the search with the scorer: boom"), "{:?}", by[1]);
    assert!(by[2..].iter().all(|x| x.0 == "scorer"), "{:?}", by);
    assert_eq!((f["scorer_errors"], f["fallback"], f["scorer_calls"]), (1, 1, 6));
}

/// A scorer the caller stops on its second call (Python's KeyboardInterrupt): not a failure.
struct Stop {
    calls: usize,
}

impl env::scorer::Scorer for Stop {
    fn scale(&self) -> (f64, f64) {
        (-1.0, 1.0)
    }
    fn score(&mut self, b: &env::scorer::Batch, values: &mut [f32], odds: &mut [f32]) -> Result<(), String> {
        self.calls += 1;
        if self.calls == 2 {
            return Err("KeyboardInterrupt".into());
        }
        env::scorer::Material::default().score(b, values, odds)
    }
    fn interrupted(&self) -> bool {
        self.calls == 2
    }
}

#[test]
fn an_interrupt_is_not_counted() {
    use env::lookahead::{Config, LookaheadPlayer};
    use players::Player;
    let bs = battles(3, 11);
    let mut p = LookaheadPlayer::with_scorer(Config::parse("lookahead@threads=2").unwrap(), Box::new(Stop { calls: 0 })).unwrap();
    for (k, (b, kind)) in bs.iter().enumerate().take(2) {
        p.choose_move(b, *kind, &mut players::Rng::new(k as u64));
    }
    let f: std::collections::BTreeMap<_, _> = p.fired().into_iter().collect();
    assert_eq!((f["scorer_errors"], f["fallback"], f["scorer_calls"]), (0, 0, 2));
}
