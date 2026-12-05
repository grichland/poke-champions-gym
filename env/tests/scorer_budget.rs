//! The time budget of lookahead with a scorer (contracts/SCORER.md 0.4.1 section 2.1 step 7): the scorer's
//! time predicted from its calls, depth 2's level 2 pruned before it is dropped, deeper levels dropped, the
//! cut noted; `budget_ms=0` unchanged and deterministic. Timed tests: run with `--test-threads=1`.

mod common;

use battle::{Battle, ReqKind};
use env::lookahead::{budget_margin, Config, LookaheadPlayer};
use env::scorer::{Batch, Material, Scorer};
use std::time::Instant;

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

/// Material, then busy for `per_call` ms plus `per_pos` ms per position (as a network on a CPU is).
struct Slow {
    per_call: f64,
    per_pos: f64,
}

impl Scorer for Slow {
    fn scale(&self) -> (f64, f64) {
        (-1.0, 1.0)
    }
    fn score(&mut self, b: &Batch, values: &mut [f32], odds: &mut [f32]) -> Result<(), String> {
        let t = Instant::now();
        Material::default().score(b, values, odds)?;
        let ms = self.per_call + self.per_pos * b.len() as f64;
        while t.elapsed().as_secs_f64() * 1000.0 < ms {
            std::hint::spin_loop();
        }
        Ok(())
    }
}

fn mk(name: &str, s: Box<dyn Scorer>) -> LookaheadPlayer {
    LookaheadPlayer::with_scorer(Config::parse(name).unwrap(), s).unwrap()
}

fn slow() -> Box<Slow> {
    Box::new(Slow { per_call: 5.0, per_pos: 0.2 })
}

#[test]
fn the_margin() {
    assert_eq!(budget_margin(7000), 700.0);
    assert_eq!(budget_margin(2000), 200.0);
    assert_eq!(budget_margin(500), 100.0);
    assert_eq!(budget_margin(150), 75.0);
    assert_eq!(budget_margin(0), 0.0);
}

/// With a scorer of 5 ms per call and 0.2 ms per position, a decision keeps its budget at depth 2 and 4
/// (within a small tolerance: what follows the last call, and the prediction's error); the scorer's rate is
/// learnt; the cuts are noted and counted; depth 2 prunes its level 2 before it drops it.
#[test]
fn the_budget_is_kept() {
    let bs = battles(6, 41);
    let budget = 600u64;
    let tolerance = 60.0;
    // on one thread and on four (the worlds built side by side, contract 0.7)
    for (depth, threads) in [(2u8, 1u8), (4, 1), (2, 4), (4, 4)] {
        let mut p = mk(&format!("lookahead@threads=2,depth={},worlds=5,budget_ms={},threads={}", depth, budget, threads), slow());
        let (mut worst, mut cuts, mut pruned, mut dropped, mut deeper, mut n) = (0f64, 0u64, 0usize, 0usize, 0usize, 0usize);
        for (k, (b, kind)) in bs.iter().enumerate().take(30) {
            let t = Instant::now();
            let Ok(an) = p.analyse(b, *kind, k as u64) else { continue };
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            n += 1;
            worst = worst.max(ms);
            let sd = an.scored.as_ref().unwrap();
            let bn = &sd.budget;
            assert_eq!(bn.ms, budget);
            let r = bn.scorer_ms_per_position.unwrap();
            assert!(r > 0.15 && r < 0.4, "the scorer's rate per position: {}", r);
            cuts += bn.cut.is_some() as u64;
            match bn.cut.as_deref() {
                None => assert!(!sd.budget_stopped),
                Some("pruned_level_2") => {
                    assert_eq!(depth, 2);
                    assert_eq!(sd.reached, 2);
                    assert!(!sd.budget_stopped);
                    assert!(sd.pruned_root > 0 || sd.pruned_theirs > 0 || sd.pruned_ours > 0);
                    pruned += 1;
                }
                Some(c) => {
                    assert_eq!(c, format!("dropped_level_{}", sd.reached + 1));
                    assert!(sd.budget_stopped && sd.reached < depth);
                    dropped += 1;
                }
            }
            deeper += (sd.reached >= 2) as usize;
            assert_eq!(an.depth, sd.reached);
            assert!(ms <= budget as f64 + tolerance, "depth {} decision {}: {:.1} ms over the budget {} ({:?})", depth, k, ms, budget, (sd.level_positions.clone(), bn.predicted_ms, &bn.cut));
        }
        let f: std::collections::BTreeMap<_, _> = players::Player::fired(&p).into_iter().collect();
        println!("depth {} threads {}: {} decisions, slowest {:.1} ms, cut {} (level 2 pruned {}, dropped {}), searched deeper {}", depth, threads, n, worst, cuts, pruned, dropped, deeper);
        assert_eq!(f["scorer_budget"], cuts);
        assert!(n >= 25 && deeper > n / 2, "{} {}", n, deeper);
        if depth == 2 {
            // the full level 2 (thousands of positions) does not fit in 600 ms: it is pruned, not dropped
            // (with `keepswitches`, the default, the pruned level is larger: it is dropped a little more often)
            assert!(pruned >= n / 2 && pruned > 2 * dropped, "{} of {} ({} dropped)", pruned, n, dropped);
        } else {
            assert!(dropped > n / 2, "{} of {}", dropped, n);
        }
    }
}

/// Too small a budget for depth 2's pruned level 2: the level is dropped (depth reached 1); a first call
/// predicted not to fit is still made and noted.
#[test]
fn the_level_is_dropped_and_the_first_call_noted() {
    let bs = battles(1, 43);
    let mut p = mk("lookahead@threads=2,depth=2,worlds=5,budget_ms=10", slow());
    for (k, (b, kind)) in bs.iter().enumerate().take(6) {
        let an = p.analyse(b, *kind, k as u64).unwrap();
        let sd = an.scored.as_ref().unwrap();
        assert_eq!((sd.reached, sd.calls, sd.budget.cut.as_deref()), (1, 1, Some("dropped_level_2")));
        assert!(sd.budget_stopped);
        assert!(sd.kept.iter().all(|&x| x));
        // the first decision has nothing to predict from; then each first call (5 ms and more, with a margin of 5) is predicted over
        if k == 0 {
            assert!(sd.budget.predicted_ms.is_none() && !sd.budget.first_over);
        } else {
            assert!(sd.budget.predicted_ms.unwrap() > 5.0 && sd.budget.first_over, "{:?}", sd.budget);
        }
    }
}

/// The notes say what the budget did; the counter counts it; a budget never reached changes nothing.
#[test]
fn the_notes_say_so() {
    use players::Player;
    let bs = battles(1, 47);
    let (b, kind) = bs.iter().find(|x| x.1 == ReqKind::Turn).copied().unwrap();
    let mut p = mk("lookahead@threads=2,depth=2,worlds=5,budget_ms=600", slow());
    p.choose_move(&b, kind, &mut players::Rng::new(3));
    let n = p.search_notes().unwrap();
    let bn = n.get("budget").unwrap();
    assert_eq!(bn.get("ms").and_then(|x| x.as_f64()), Some(600.0));
    assert_eq!(bn.get("cut").and_then(|x| x.as_str().map(String::from)).as_deref(), Some("pruned_level_2"));
    let r = bn.get("scorer_ms_per_position").and_then(|x| x.as_f64()).unwrap();
    assert!(r > 0.15 && r < 0.4, "{}", r);
    assert!(bn.get("predicted_ms").and_then(|x| x.as_f64()).unwrap() < 600.0);
    let sc = n.get("scorer").unwrap();
    assert_eq!(sc.get("depth_reached").and_then(|x| x.as_f64()), Some(2.0));
    assert_eq!(sc.get("budget_stopped").map(|x| x.to_string()), Some("false".into()));
    // only the kept root actions can be chosen
    let kept = sc.get("kept").and_then(|x| x.as_arr()).unwrap();
    assert!(kept.iter().any(|x| x.to_string() == "false"), "{:?}", kept.len());
    let f: std::collections::BTreeMap<_, _> = p.fired().into_iter().collect();
    assert_eq!(f["scorer_budget"], 1);
    // no limit, and a budget never reached: the same search, no cut
    let run = |name: &str| {
        let mut p = mk(name, Box::new(Material::default()));
        let mut out = Vec::new();
        for (k, (b, kind)) in bs.iter().enumerate().take(20) {
            let an = p.analyse(b, *kind, k as u64).unwrap();
            let sd = an.scored.as_ref().unwrap();
            assert!(sd.budget.cut.is_none() && !sd.budget_stopped);
            out.push(format!("{:?} {} {:?} {:?}", an.scores, an.steps, sd.level_positions, sd.kept));
        }
        let f: std::collections::BTreeMap<_, _> = p.fired().into_iter().collect();
        assert_eq!(f["scorer_budget"], 0);
        out
    };
    for d in [2, 3] {
        let a = run(&format!("lookahead@threads=2,depth={},worlds=2,budget_ms=0", d));
        assert_eq!(a, run(&format!("lookahead@threads=2,depth={},worlds=2,budget_ms=0", d)), "deterministic");
        assert_eq!(a, run(&format!("lookahead@threads=2,depth={},worlds=2,budget_ms=3600000", d)), "a budget never reached");
    }
}

/// Depth 2 and 3 with no budget: a digest of every batch (positions and arrays) and per decision the scores,
/// steps and positions per call.
fn budget_zero_digest(name: &str, games: u64, seed: u64) -> (u64, usize) {
    use battle::ReqKind;
    use env::batch::preview_action;
    use env::teams::TeamMode;
    use env::{BatchEnv, EnvConfig, Picker, RequestKind};
    use std::sync::{Arc, Mutex};
    struct H(env::scorer::Material, Arc<Mutex<u64>>);
    fn mixh(h: u64, x: u64) -> u64 {
        (h ^ x).wrapping_mul(0x100000001b3).rotate_left(17)
    }
    impl env::scorer::Scorer for H {
        fn scale(&self) -> (f64, f64) {
            (-1.0, 1.0)
        }
        fn history(&self) -> usize {
            self.0.history
        }
        fn score(&mut self, b: &env::scorer::Batch, values: &mut [f32], odds: &mut [f32]) -> Result<(), String> {
            let mut h = *self.1.lock().unwrap();
            h = mixh(h, b.call as u64);
            h = mixh(h, b.offset as u64);
            for p in &b.positions {
                for x in [p.world as u64, p.root as u64, p.root_index as u64, p.ours as u64, p.theirs as u64, p.our_action as u64, p.their_action as u64, p.history as u64, p.after as u64, p.between as u64, p.prev as u64, p.level as u64, p.parent as u64] {
                    h = mixh(h, x);
                }
            }
            for x in b.obs.rows.iter().chain(&b.obs.field) {
                h = mixh(h, x.to_bits() as u64);
            }
            *self.1.lock().unwrap() = h;
            self.0.score(b, values, odds)
        }
    }
    let h = Arc::new(Mutex::new(0u64));
    let mut p = env::lookahead::LookaheadPlayer::with_scorer(env::lookahead::Config::parse(name).unwrap(), Box::new(H(env::scorer::Material { history: 2 }, h.clone()))).unwrap();
    let cfg = EnvConfig { games: 1, seed, team_mode: TeamMode::AsGiven, max_steps: 1000, checks: false, keep_records: false, auto_locked: true, replace_before_rows: true, pickers: [Picker::Manual; 2] };
    let mut env = BatchEnv::new(Arc::new(common::pool()), cfg);
    let mut opp = env::builtin::by_name("tower").unwrap();
    let mut rng = players::Rng::new(seed);
    let (mut lg, mut n) = (Vec::new(), 0usize);
    while env.games_done < games {
        let pd = env.pending(0);
        let seat = pd.seat as usize;
        let b = *env.battle(0, seat);
        let act = match pd.kind {
            RequestKind::Preview => preview_action(if seat == 0 { players::Player::teampreview(&mut p, &b, &mut rng) } else { opp.teampreview(&b, &mut rng) }).unwrap(),
            k => {
                let rk = if k == RequestKind::Replace { ReqKind::Replace } else { ReqKind::Turn };
                if seat == 0 {
                    p.record(&b, rk);
                    let a = if battle::legal(&b, rk).count() > 1 {
                        let an = p.analyse(&b, rk, 100 + n as u64).unwrap();
                        let sd = an.scored.as_ref().unwrap();
                        let mut x = *h.lock().unwrap();
                        for s in &an.scores {
                            x = mixh(x, s.map_or(u64::MAX, |v| v.to_bits()));
                        }
                        x = mixh(x, an.steps);
                        for &l in &sd.level_positions {
                            x = mixh(x, l as u64);
                        }
                        *h.lock().unwrap() = x;
                        n += 1;
                        let best = (0..an.scores.len()).filter(|&i| sd.kept[i]).max_by(|&i, &j| an.scores[i].unwrap_or(f64::MIN).partial_cmp(&an.scores[j].unwrap_or(f64::MIN)).unwrap().then(j.cmp(&i)));
                        best.map_or(0, |i| an.actions[i])
                    } else {
                        battle::legal(&b, rk).mask.iter().position(|&m| m).unwrap_or(0)
                    };
                    a as u16
                } else {
                    opp.choose_move(&b, rk, &mut rng) as u16
                }
            }
        };
        env.legal_actions(0, &mut lg);
        env.act(&[if lg.contains(&act) { act } else { lg[0] }]).unwrap();
    }
    let d = *h.lock().unwrap();
    (d, n)
}

const DIGEST_CASES: &[(&str, u64, u64)] = &[("lookahead@threads=2,depth=2,worlds=2,budget_ms=0,previewscorer=0", 2, 51), ("lookahead@threads=2,depth=3,worlds=3,budget_ms=0,previewscorer=0", 2, 53)];

/// What 0.9.0.dev6 (commit 4bd3a0f, before the budget's prediction) gives for `DIGEST_CASES`, with
/// 0.9.0.dev9's draws of the worlds' builds (the stratified draw, `worlds::Strata`, pcsa request M; with the
/// exponential race of dev6 to dev8 they were 0x091d374a26835313 and 0x56cb7c3583da4a85).
/// `previewscorer=0`: the digest hashes every scorer call, and 4bd3a0f had no scorer preview. Since
/// contract 0.7 (the worlds built side by side, the transposition cache, `keepswitches`) these are the
/// digests with `keepswitches=0`, on any number of threads (the cache is off by default).
const DIGESTS: &[(u64, usize)] = &[(0xb5c82d12d9c1d05f, 12), (0xd19f7924420d2849, 15)];

/// The digests of `DIGEST_CASES` as named, on one thread and on four: the old ones, and this covers nothing of
/// `keepswitches=1` (the default since contract 0.7). Depth 2 prunes nothing without a budget; at depth 3
/// with `unseen=0` the opponent in these decisions never had a switch to choose (no member of theirs had
/// entered but the active one): no switch at any root, `switches_added` 0. `keepswitches=1` is pinned by
/// `UNSEEN_CASE` below.
const DIGESTS_NOW: &[(u64, usize)] = DIGESTS;

/// pcsa's shape under the default options: `unseen=1` (their switches to any member of a world's three),
/// depth 3, three worlds, no budget, so that `keepswitches=1` keeps switches the odds did not.
const UNSEEN_CASE: (&str, u64, u64) = ("lookahead@threads=2,depth=3,worlds=3,unseen=1,budget_ms=0,previewscorer=0", 2, 57);

/// `UNSEEN_CASE` with `keepswitches=0`, and as named (`keepswitches=1`), on any number of threads.
const UNSEEN_DIGESTS: [(u64, usize); 2] = [(0xf9148f3c7e85837f, 19), (0x31976c9b533b7c58, 19)];

/// `keepswitches=1` pinned: `UNSEEN_CASE`'s digest as named differs from its digest with `keepswitches=0`, and
/// both are pinned, on one thread and on four.
#[test]
fn every_switch_kept_is_pinned() {
    let (name, games, seed) = UNSEEN_CASE;
    for (extra, want) in [(",keepswitches=0", UNSEEN_DIGESTS[0]), ("", UNSEEN_DIGESTS[1])] {
        for t in [1, 4] {
            let got = budget_zero_digest(&format!("{}{},threads={}", name, extra, t), games, seed);
            println!("{}{},threads={} -> {:#018x} over {} decisions", name, extra, t, got.0, got.1);
            assert_eq!(got, want, "{}{},threads={}", name, extra, t);
        }
    }
    assert_ne!(UNSEEN_DIGESTS[0].0, UNSEEN_DIGESTS[1].0);
}

/// With `cache=1` as well, on one thread and on four (fewer positions in the batches, the same scores).
const DIGESTS_CACHED: &[(u64, usize)] = &[(0x607758b96512cfa2, 12), (0x11b7625208e81195, 15)];

/// With no budget the deeper search is the one before the budget's prediction, bit for bit, on one thread
/// or several, with `keepswitches=0`; as named and with `cache=1`, on one thread or four, the digests of 0.7.
#[test]
fn no_budget_is_unchanged() {
    for (extra, want, threads) in [(",keepswitches=0", DIGESTS, [1, 3]), ("", DIGESTS_NOW, [1, 4]), (",cache=1", DIGESTS_CACHED, [1, 4])] {
        for t in threads {
            let got: Vec<(u64, usize)> = DIGEST_CASES.iter().map(|(name, games, seed)| budget_zero_digest(&format!("{}{},threads={}", name, extra, t), *games, *seed)).collect();
            for ((name, _, _), got) in DIGEST_CASES.iter().zip(&got) {
                println!("{}{},threads={} -> {:#018x} over {} decisions", name, extra, t, got.0, got.1);
            }
            for (((name, _, _), got), want) in DIGEST_CASES.iter().zip(&got).zip(want) {
                assert_eq!(got, want, "{}{},threads={}", name, extra, t);
            }
        }
    }
}
