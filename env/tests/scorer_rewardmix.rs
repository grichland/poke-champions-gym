//! `rewardmix` with a scorer (pcsa's request Q, 0.9.0.dev15, contracts/SCORER.md section 2.1 step 6): each
//! line end's value mixed with its line's built-in reward from the root. The search against a plain
//! recursion is in scorer_depth.rs (`rewardmix_equals_a_brute_force_recursion`); here the invariants.

mod common;

use battle::{Battle, ReqKind};
use env::lookahead::{Config, LookaheadPlayer};
use env::scorer::{Batch, Material, Scorer};
use players::Player;
use std::sync::{Arc, Mutex};

/// Every turn and replace Battle (more than one legal action) of `games` games of tower against max damage,
/// with the request kind.
fn battles(games: u64, seed: u64) -> Vec<(Battle, ReqKind)> {
    use env::batch::preview_action;
    use env::teams::TeamMode;
    use env::{BatchEnv, EnvConfig, Picker, RequestKind};
    let cfg = EnvConfig { games: 1, seed, team_mode: TeamMode::AsGiven, max_steps: 1000, checks: false, keep_records: false, auto_locked: true, replace_before_rows: true, pickers: [Picker::Manual; 2] };
    let mut env = BatchEnv::new(std::sync::Arc::new(common::pool()), cfg);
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
                if seat == 0 && battle::legal(&b, rk).count() > 1 {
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

fn mk(name: &str, s: Box<dyn Scorer>) -> LookaheadPlayer {
    LookaheadPlayer::with_scorer(Config::parse(name).unwrap(), s).unwrap()
}

fn h(h: u64, x: u64) -> u64 {
    (h ^ x).wrapping_mul(0x100000001b3).rotate_left(17)
}

/// Material, hashing every batch it is given (its positions and arrays).
struct Hashed {
    h: Arc<Mutex<u64>>,
}

impl Scorer for Hashed {
    fn scale(&self) -> (f64, f64) {
        (-1.0, 1.0)
    }
    fn score(&mut self, b: &Batch, values: &mut [f32], odds: &mut [f32]) -> Result<(), String> {
        let mut d = *self.h.lock().unwrap();
        for p in &b.positions {
            for x in [p.world as u64, p.root as u64, p.ours as u64, p.theirs as u64, p.our_action as u64, p.their_action as u64, p.after as u64, p.between as u64, p.prev as u64, p.level as u64, p.parent as u64] {
                d = h(d, x);
            }
        }
        for x in b.obs.rows.iter().chain(&b.obs.field).chain(&b.obs.opp_prior) {
            d = h(d, x.to_bits() as u64);
        }
        *self.h.lock().unwrap() = d;
        Material::default().score(b, values, odds)
    }
}

/// Material's odds, its values moved (0.5 v + 0.1): another scorer with the same odds.
struct Moved;

impl Scorer for Moved {
    fn scale(&self) -> (f64, f64) {
        (-1.0, 1.0)
    }
    fn score(&mut self, b: &Batch, values: &mut [f32], odds: &mut [f32]) -> Result<(), String> {
        Material::default().score(b, values, odds)?;
        values.iter_mut().for_each(|v| *v = 0.5 * *v + 0.1);
        Ok(())
    }
}

/// Per decision: the scores, the parts and every world's matrix and scores, as bits.
fn search_bits(name: &str, bs: &[(Battle, ReqKind)], n: usize) -> Vec<Vec<u64>> {
    let mut p = mk(name, Box::new(Material::default()));
    let f = |x: f64| x.to_bits();
    bs.iter()
        .take(n)
        .enumerate()
        .map(|(k, (b, kind))| {
            let Ok(an) = p.analyse(b, *kind, 500 + k as u64) else { return Vec::new() };
            let sd = an.scored.as_ref().unwrap();
            let mut v: Vec<u64> = an.scores.iter().map(|s| s.map_or(7, f)).collect();
            for x in sd.parts.as_ref().unwrap().iter() {
                v.extend(x.map_or([7, 7], |(a, b)| [f(a), f(b)]));
            }
            for r in &an.runs {
                v.extend(r.matrix.iter().flatten().map(|&x| f(x)));
                v.extend(r.scores.iter().map(|s| s.map_or(7, f)));
            }
            v.extend(sd.kept.iter().map(|&x| x as u64));
            v
        })
        .collect()
}

/// At W = 0.3 the transposition cache and the threads change no score, part or matrix (depth 2 and 3, the
/// root pruned at 3): a leaf found again by its arrays is the same line end only with the same reward.
#[test]
fn the_cache_and_the_threads_change_nothing() {
    let bs = battles(3, 41);
    for depth in [2, 3] {
        let base = format!("lookahead@depth={},worlds=3,budget_ms=0,rewardmix=0.3", depth);
        let n = if depth == 3 { 10 } else { 20 };
        let one = search_bits(&format!("{},threads=1,cache=0", base), &bs, n);
        for extra in ["threads=3,cache=0", "threads=1,cache=1", "threads=3,cache=1"] {
            assert_eq!(search_bits(&format!("{},{}", base, extra), &bs, n), one, "depth {} {}", depth, extra);
        }
    }
}

/// The mix reads only States the search already holds: at depth 2 (no pruning, no cache) W = 0.5 asks the
/// same batches as W = 0 (positions and arrays) and takes the same engine steps. (Deeper, the root's
/// pruning ranks the mixed depth-1 scores, so other root actions can be searched.)
#[test]
fn the_same_positions_and_steps() {
    let bs = battles(3, 43);
    let run = |w: &str| {
        let d = Arc::new(Mutex::new(0u64));
        let mut p = mk(&format!("lookahead@threads=2,depth=2,worlds=2,budget_ms=0,rewardmix={}", w), Box::new(Hashed { h: d.clone() }));
        let mut out = Vec::new();
        for (k, (b, kind)) in bs.iter().enumerate().take(25) {
            let Ok(an) = p.analyse(b, *kind, k as u64) else { continue };
            let sd = an.scored.as_ref().unwrap();
            out.push((an.steps, sd.level_positions.clone(), sd.level_expanded.clone(), *d.lock().unwrap()));
        }
        out
    };
    let (zero, half) = (run("0"), run("0.5"));
    assert_eq!(zero, half);
    assert!(zero.iter().any(|x| x.1.len() == 2), "a second level was searched");
}

/// The notes (contracts/LIVE.md section 3): with W above 0 each action's `score` is (1 - W) x
/// `score_scorer` + W x `score_reward`, each world's `scores` likewise of `scores_scorer` and
/// `scores_reward`, and the scorer object says `rewardmix` and `rewardscale` (by default W = 0.1); with W = 0
/// none of these keys.
#[test]
fn the_notes_carry_both_parts() {
    let bs = battles(3, 47);
    for (name, w) in [("depth=2,rewardmix=0.3", 0.3), ("depth=3,rewardmix=0.7,rewardscale=6", 0.7), ("depth=1,rewardmix=1", 1.0), ("depth=2,rewardmix=0", 0.0), ("depth=1", env::lookahead::REWARDMIX_DEFAULT)] {
        let mut p = mk(&format!("lookahead@threads=2,worlds=2,budget_ms=0,{}", name), Box::new(Material::default()));
        let mut rng = players::Rng::new(5);
        let (mut checked, mut parts) = (0usize, 0usize);
        for (b, kind) in bs.iter().take(15) {
            p.choose_move(b, *kind, &mut rng);
            let n = p.search_notes().unwrap();
            let sc = n.get("scorer").unwrap();
            let acts = n.get("actions").unwrap().as_arr().unwrap();
            let worlds = n.get("worlds").unwrap().as_arr().unwrap();
            if w == 0.0 {
                assert!(sc.get("rewardmix").is_none() && sc.get("rewardscale").is_none());
                assert!(acts.iter().all(|a| a.get("score_scorer").is_none() && a.get("score_reward").is_none()));
                assert!(worlds.iter().all(|x| x.get("scores_scorer").is_none() && x.get("scores_reward").is_none()));
                checked += 1;
                continue;
            }
            assert_eq!(sc.get("rewardmix").and_then(|x| x.as_f64()), Some(w));
            assert!(sc.get("rewardscale").and_then(|x| x.as_f64()).is_some());
            let check = |s: &battle::json::Json, a: &battle::json::Json, z: &battle::json::Json| -> bool {
                match (s.as_f64(), a.as_f64(), z.as_f64()) {
                    (Some(s), Some(a), Some(z)) => {
                        assert!((s - ((1.0 - w) * a + w * z)).abs() < 1e-9, "{} vs {} {}", s, a, z);
                        assert!((-1.0..=1.0).contains(&z), "the reward's part on the scale: {}", z);
                        true
                    }
                    (None, None, None) => false,
                    x => panic!("a part without its score or a score without its parts: {:?}", x),
                }
            };
            for a in acts {
                parts += check(a.get("score").unwrap(), a.get("score_scorer").unwrap(), a.get("score_reward").unwrap()) as usize;
            }
            for x in worlds {
                let (s, a, z) = (x.get("scores").unwrap().as_arr().unwrap(), x.get("scores_scorer").unwrap().as_arr().unwrap(), x.get("scores_reward").unwrap().as_arr().unwrap());
                assert!(s.len() == a.len() && s.len() == z.len());
                for i in 0..s.len() {
                    check(&s[i], &a[i], &z[i]);
                }
            }
            checked += 1;
        }
        println!("{}: {} decisions, {} actions with parts", name, checked, parts);
        assert!(checked >= 10 && (w == 0.0 || parts >= 20));
    }
}

/// At W = 1 the scorer's values do not count: two scorers with the same odds and other (finite) values give
/// the same scores, at depth 1 to 3.
#[test]
fn at_one_the_values_do_not_count() {
    let bs = battles(3, 53);
    for depth in [1, 2, 3] {
        let name = format!("lookahead@threads=2,depth={},worlds=2,budget_ms=0,rewardmix=1", depth);
        let (mut a, mut b) = (mk(&name, Box::new(Material::default())), mk(&name, Box::new(Moved)));
        let mut differ = 0usize;
        for (k, (bt, kind)) in bs.iter().enumerate().take(15) {
            let (Ok(x), Ok(y)) = (a.analyse(bt, *kind, k as u64), b.analyse(bt, *kind, k as u64)) else { continue };
            assert_eq!(x.scores, y.scores, "depth {} decision {}", depth, k);
            differ += (x.scored.as_ref().unwrap().value != y.scored.as_ref().unwrap().value) as usize;
        }
        assert!(differ > 0, "the root's value stays the scorer's");
        // at W = 0 the two differ
        let name0 = format!("lookahead@threads=2,depth={},worlds=2,budget_ms=0,rewardmix=0", depth);
        let (mut a, mut b) = (mk(&name0, Box::new(Material::default())), mk(&name0, Box::new(Moved)));
        let (bt, kind) = &bs[0];
        assert_ne!(a.analyse(bt, *kind, 0).unwrap().scores, b.analyse(bt, *kind, 0).unwrap().scores);
    }
}

/// A line that ends the game is worth its end value at every W (top for a win, bottom for a loss): at depth
/// 1 with one world and one draw, the pair values at the scale's ends are the same lines at W 0, 0.3 and 1
/// (a line that does not end the game stays inside the scale once mixed).
#[test]
fn a_finished_game_keeps_its_end_value() {
    let bs = battles(8, 59);
    let ends = |w: &str| -> Vec<(usize, usize, usize, u64)> {
        let mut p = mk(&format!("lookahead@threads=2,depth=1,worlds=1,budget_ms=0,rewardmix={}", w), Box::new(Material::default()));
        let mut out = Vec::new();
        for (k, (b, kind)) in bs.iter().enumerate() {
            let Ok(an) = p.analyse(b, *kind, k as u64) else { continue };
            for (i, row) in an.matrix.iter().enumerate() {
                for (j, &x) in row.iter().enumerate() {
                    if x.abs() == 1.0 {
                        out.push((k, i, j, x.to_bits()));
                    }
                }
            }
        }
        out
    };
    let zero = ends("0");
    println!("lines at the scale's ends: {}", zero.len());
    assert!(zero.len() >= 3);
    assert_eq!(ends("0.3"), zero);
    assert_eq!(ends("1"), zero);
}

/// A tiny mix (W = 0.05, `rewardscale` 1000: the reward's part within about 0.07 of the middle) moves no
/// score by more than W x (1 + 0.07), and keeps the choice of W = 0 on nearly every decision.
#[test]
fn a_tiny_mix_keeps_the_choice() {
    let bs = battles(4, 61);
    let run = |extra: &str| -> Vec<Vec<Option<f64>>> {
        let mut p = mk(&format!("lookahead@threads=2,depth=2,worlds=2,budget_ms=0{}", extra), Box::new(Material::default()));
        bs.iter().enumerate().take(40).map(|(k, (b, kind))| p.analyse(b, *kind, k as u64).map_or(Vec::new(), |a| a.scores)).collect()
    };
    let (zero, tiny) = (run(",rewardmix=0"), run(",rewardmix=0.05,rewardscale=1000"));
    let best = |s: &[Option<f64>]| s.iter().enumerate().filter_map(|(i, x)| x.map(|x| (i, x))).fold(None, |b: Option<(usize, f64)>, (i, x)| if b.map_or(true, |b| x > b.1) { Some((i, x)) } else { b }).map(|b| b.0);
    let mut same = 0usize;
    for (a, b) in zero.iter().zip(&tiny) {
        for (x, y) in a.iter().zip(b) {
            match (x, y) {
                (Some(x), Some(y)) => assert!((x - y).abs() <= 0.05 * 1.07 + 1e-12, "{} vs {}", x, y),
                (x, y) => assert_eq!(x.is_some(), y.is_some()),
            }
        }
        same += (best(a) == best(b)) as usize;
    }
    println!("the same choice on {} of {} decisions", same, zero.len());
    assert!(same * 10 >= zero.len() * 9, "{} of {}", same, zero.len());
}
