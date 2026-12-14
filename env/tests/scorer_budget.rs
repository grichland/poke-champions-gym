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
            // the full level 2 (thousands of positions) does not fit in 600 ms: it is pruned more often than
            // dropped (pruned 16 of 30 and dropped 6 with the 874 teams; 14 and 7 with the shipped pool of
            // 0.9.0.dev11, with `keepswitches=1`, then the default: the pruned level is larger, it is dropped a
            // little more often)
            assert!(pruned > n / 3 && pruned > dropped, "{} of {}, {} dropped", pruned, n, dropped);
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
    // seed 51 (47 until 0.9.0.dev13): on 0.9.0.dev13's shipped pool the first decision of seed 47's game predicts
    // its pruned level 2 at 450 to 490 ms, too near the budget on a busy machine (dropped in 2 runs of 5); seed
    // 51's at about 320 ms (bench/results/2026-12-06-pool-dec5.md)
    let bs = battles(1, 51);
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
/// `previewscorer=0`: the digest hashes every scorer call, and 4bd3a0f had no scorer preview. Re-pinned for
/// 0.9.0.dev11: its shipped pool (874 teams and 144 dated ladder teams of pcsa bebd4a0: other games, another
/// build table) and its world quality (the Sitrus Berry and Focus Sash facts and Item Clause's replacement
/// change some builds). Since contract 0.7 (the worlds built side by side, the transposition cache,
/// `keepswitches`) these are the digests with `keepswitches=0`, on any number of threads (the cache is off by
/// default). `WORLDS_OFF_DIGESTS`: with `berry=0,sash=0,clause=0` as well the shipped pool's values before
/// the world quality and contract 0.7 come back. On the 874 teams alone with `keepswitches=0`:
/// 0x7efeee3d3791879e over 12 decisions and 0xabd2d08d6183821b over 15, and with the world options off too
/// dev9 and dev10's 0xb5c82d12d9c1d05f over 12 and 0xd19f7924420d2849 over 15 (with pcsa's 1bfb9a1 export of
/// the ladder teams and the options off: 0x55852e2ce08f1ca6 over 12, 0xebf7acb8766b5c04 over 9). On the
/// shipped pool the depth-2 case digests the same with the world options off. Re-pinned for 0.9.0.dev13's
/// shipped pool (874 teams with 42 sets repaired and 153 dated ladder teams of pcsa 61dc7f7), on which both
/// cases digest the same with the world options off; 0.9.0.dev11's pool still gives 0x5e2322d8bd511e13 over
/// 13 and 0x5b0473c737162d3f over 16.
const DIGESTS: &[(u64, usize)] = &[(0x83bdddad5264682c, 18), (0x97052da864597273, 12)];

/// `innerblend`, `rootmargin` (contract 0.7.2) and `rewardmix` (0.9.0.dev15) at their defaults give the defaults' `DIGESTS_15` bit for bit (`DIGESTS_14` with `DEV15_OFF`, `DIGESTS_13` with `DEV14_OFF`, `DIGESTS` with `DEV13_OFF`): `innerblend`
/// equal to `blend`, `rootmargin=0` with any `rootmax`. `innerblend` changes no batch, only the values backed
/// up below the root (the digest hashes both), and `rootmargin` changes nothing at depth 2 without a budget
/// (no root pruned there); with every root action within the margin (2 on Material's -1..1) depth 3
/// searches every root action. `rewardmix=0,seenweight=1` (`DEV15_OFF`), with any `rewardscale`, is the search
/// before 0.9.0.dev15's defaults bit for bit.
#[test]
fn the_new_options_at_their_defaults_are_unchanged() {
    for extra in [",innerblend=0.8", ",rootmargin=0,rootmax=11", ",innerblend=0.8,rootmargin=0,rootmax=1", ",rewardmix=0.1,rewardscale=11"] {
        let got: Vec<(u64, usize)> = DIGEST_CASES.iter().map(|(name, games, seed)| budget_zero_digest(&format!("{}{}", name, extra), *games, *seed)).collect();
        for ((name, _, _), got) in DIGEST_CASES.iter().zip(&got) {
            println!("{}{} -> {:#018x} over {} decisions", name, extra, got.0, got.1);
        }
        assert_eq!(got, DIGESTS_15, "{}", extra);
        let off: Vec<(u64, usize)> = DIGEST_CASES.iter().map(|(name, games, seed)| budget_zero_digest(&format!("{}{}{}", name, extra, DEV15_OFF), *games, *seed)).collect();
        for ((name, _, _), got) in DIGEST_CASES.iter().zip(&off) {
            println!("{}{}{} -> {:#018x} over {} decisions", name, extra, DEV15_OFF, got.0, got.1);
        }
        assert_eq!(off, DIGESTS_14, "{}{}", extra, DEV15_OFF);
        let off: Vec<(u64, usize)> = DIGEST_CASES.iter().map(|(name, games, seed)| budget_zero_digest(&format!("{}{}{}", name, extra, DEV14_OFF), *games, *seed)).collect();
        assert_eq!(off, DIGESTS_13, "{}{}", extra, DEV14_OFF);
        let off: Vec<(u64, usize)> = DIGEST_CASES.iter().map(|(name, games, seed)| budget_zero_digest(&format!("{}{}{}", name, extra, DEV13_OFF), *games, *seed)).collect();
        assert_eq!(off, DIGESTS, "{}{}", extra, DEV13_OFF);
    }
    let run = |extra: &str| -> Vec<(u64, usize)> { DIGEST_CASES.iter().map(|(name, games, seed)| budget_zero_digest(&format!("{}{}", name, extra), *games, *seed)).collect() };
    let half = run(",blend=0.5");
    assert_eq!(run(",blend=0.5,innerblend=0.5"), half, "innerblend equal to blend");
    let other = run(",blend=0.5,innerblend=0.9");
    assert!(other[0].0 != half[0].0 && other[1].0 != half[1].0, "innerblend backs up other values at depth 2 and 3");
    let all = run(",rootmargin=2,rootmax=11");
    assert_eq!(all[0], DIGESTS_15[0], "depth 2 prunes no root");
    assert_ne!(all[1].0, DIGESTS_15[1].0, "depth 3 searches every root action");
    assert_eq!(run(",rewardmix=0,rewardscale=3,seenweight=1"), DIGESTS_14, "rewardscale unused at rewardmix=0");
}

/// `DIGEST_CASES` on the shipped pool with `berry=0,sash=0,clause=0,keepswitches=0`: the digests before the
/// world quality and contract 0.7 (commit f1c2fa1; on 0.9.0.dev11's pool 0x5e2322d8bd511e13 over 13 and
/// 0xd2b86932bbea1af2 over 16).
const WORLDS_OFF_DIGESTS: &[(u64, usize)] = &[(0x74d5586771e5eb30, 18), (0x97052da864597273, 12)];

/// The evidence of 0.9.0.dev13 (one-sided turn-order facts, the Scarf fallback and freed points into HP,
/// the damage facts) turned off, and 0.9.0.dev14's `theirmega` (`DEV14_OFF`): every digest of before comes
/// back (`DIGESTS`, `DIGESTS_KEEPSWITCHES`, `DIGESTS_CACHED`, `UNSEEN_DIGESTS`, `WORLDS_OFF_DIGESTS` are the
/// values without that evidence, now pinned with these options off; `*_13` the values with them on and
/// `theirmega=1`, 0.9.0.dev13's default; `*_14` the default's).
/// Since 7 Dec 2026 both also carry the owner's preview rules off (`previewmega=0,theirlead=none`, as
/// `theirmega=1` was added; these cases have no scored team preview, so the digests do not move), and since
/// 0.9.0.dev15 `rewardmix=0,seenweight=1` (`DEV15_OFF`).
const DEV13_OFF: &str = ",speed_one=0,scarf=0,speedhp=0,damage=0,theirmega=1,previewmega=0,theirlead=none,rewardmix=0,seenweight=1";

/// 0.9.0.dev14's `theirmega` off (its default is 0.3): the `*_13` digests, 0.9.0.dev13's, come back.
const DEV14_OFF: &str = ",theirmega=1,previewmega=0,theirlead=none,rewardmix=0,seenweight=1";

/// 0.9.0.dev15's defaults off (`rewardmix` 0.1 and `seenweight` 5 back to 0 and 1): the `*_14` digests,
/// 0.9.0.dev14's search, come back.
///
/// Every digest here re-pinned for 0.9.0.dev15's shipped pool (874 teams, 352 pcsa-ladder teams with build
/// alternatives and brings, 26 op.gg teams at weight 3: other games, another build table); with
/// `DEV15_OFF` none of 0.9.0.dev14's values comes back on it. On 0.9.0.dev13's pool (as through 0.9.0.dev14):
/// `DIGESTS` (0xc98612880b3d6da9, 12), (0x97c42849b40d7aa0, 11); `DIGESTS_KEEPSWITCHES` (0xc98612880b3d6da9,
/// 12), (0xdbc330bed5905eb8, 11); `DIGESTS_CACHED` (0xc6784cb6363d67be, 12), (0xbdff4e8576b2dae2, 11);
/// `UNSEEN_DIGESTS` (0xc6ac240d62bb2d71, 18), (0x54566fea64be0f84, 17); `WORLDS_OFF_DIGESTS` as `DIGESTS`;
/// `DIGESTS_13` (0xd8b03e803c4a9d67, 12), (0xa59396e1b11b311a, 11); `DIGESTS_KEEPSWITCHES_13`
/// (0xd8b03e803c4a9d67, 12), (0x4cf55101ee1e7206, 11); `DIGESTS_CACHED_13` (0x681902fe6c66d3ff, 12),
/// (0x031f6287d7523806, 11); `UNSEEN_DIGESTS_13` (0x9780f5d5c2c4b742, 18), (0xaa975a676ee6157f, 17);
/// `DIGESTS_14` (0xc0b7f871acb6bca3, 12), (0xeb426333111a4d94, 11); `DIGESTS_KEEPSWITCHES_14`
/// (0xc0b7f871acb6bca3, 12), (0x4fdb7baf4e07e129, 11); `DIGESTS_CACHED_14` (0xb0415af2f6dfae9a, 12),
/// (0x32eb699be24be5c4, 11); `UNSEEN_DIGESTS_14` (0x039756ee4675f63f, 18), (0x5ff83a3561eb9095, 17).
///
/// Every digest here re-pinned for 0.9.0.dev17's pool (1,385 teams: 869 plain, 490 pcsa-ladder teams, 26
/// op.gg teams; other games, another build table; every value the same on one thread and on three or four).
/// On it the depth-2 case no longer digests the same with the world options off (`WORLDS_OFF_DIGESTS`). On
/// 0.9.0.dev15's pool (1,252 teams): `DIGESTS` (0x78e7b9f04a9bf473, 14), (0x2a1deabc1bae2577, 25);
/// `WORLDS_OFF_DIGESTS` (0x78e7b9f04a9bf473, 14), (0x2a1deabc1bae2577, 25); `DIGESTS_KEEPSWITCHES`
/// (0x78e7b9f04a9bf473, 14), (0x0e6cb19661d7b40f, 25); `DIGESTS_CACHED` (0x5636b9bae0484ed6, 14),
/// (0x982878761f4afaf7, 25); `UNSEEN_DIGESTS` (0x6a65f79c5988a586, 14), (0x0e59e4617ac8af9d, 12);
/// `DIGESTS_13` (0x05b59bacb7cf1729, 14), (0xb3a02f3fd418f992, 21); `DIGESTS_KEEPSWITCHES_13`
/// (0x05b59bacb7cf1729, 14), (0x061b433bffd16bcd, 21); `DIGESTS_CACHED_13` (0x9a6244f277f38387, 14),
/// (0x12ae5d8163a53f83, 21); `UNSEEN_DIGESTS_13` (0x24f1bab21e8ee9a3, 13), (0x09d0ec8562fee0e5, 12);
/// `DIGESTS_14` (0xb2497450cf48a00e, 14), (0x67f5cd2628c312a4, 21); `DIGESTS_KEEPSWITCHES_14`
/// (0xb2497450cf48a00e, 14), (0x3ae9b4578dec13f3, 21); `DIGESTS_CACHED_14` (0x60462278ae7bd96a, 14),
/// (0xc53b7c54855b0cf7, 21); `UNSEEN_DIGESTS_14` (0x46e43dbe3808abc3, 14), (0x2b54ba588c8a8366, 12);
/// `DIGESTS_15` (0x6845c261cb11d9ac, 14), (0x2112050ecf963e46, 22); `UNSEEN_DIGESTS_15` (0x3951ee1ae4874fb8,
/// 15), (0xba98ed30554a9a42, 12).
///
/// Re-pinned with 0.9.0.dev18's belief fixes (other searches with the evidence on; with `DEV13_OFF` and
/// the depth-3 `DIGEST_CASES` nothing moves). 0.9.0.dev17's: depth 2 of `DIGESTS_13` and
/// `DIGESTS_KEEPSWITCHES_13` (0x580776a1bb378e69, 33), of `DIGESTS_CACHED_13` (0xceb515e7a1f609c4, 33), of
/// `DIGESTS_14` and `DIGESTS_KEEPSWITCHES_14` (0x47907010f9bd3503, 24), of `DIGESTS_CACHED_14`
/// (0xf3448f475edfa509, 24), of `DIGESTS_15` (0x035dc9c95c19b8cf, 17); `UNSEEN_DIGESTS_13`
/// (0x269cb78b1ef3b08e, 15), (0x106feceb55c38b4b, 15); `UNSEEN_DIGESTS_14` (0xe4a31d43ac3e7145, 15),
/// (0x060f21c7f356247f, 15); `UNSEEN_DIGESTS_15` (0x3947c30c6a74ddd2, 14), (0x0de86f8cea55f0fb, 15).
///
/// Every digest here re-pinned for 0.9.0.dev21's pool (1,885 teams: 869 plain, 990 pcsa-ladder teams, 26 op.gg
/// teams; other games, another build table; every value the same on one thread and on three or four). The
/// depth-3 case still digests the same with the world options off (`WORLDS_OFF_DIGESTS`). On 0.9.0.dev20's pool
/// (1,550 teams): `DIGESTS` (0x24b7a157bfdbb80e, 13), (0x5c2bfb2ff5c81ace, 13); `WORLDS_OFF_DIGESTS`
/// (0xe59ba4f52e44f3e8, 13), (0x5c2bfb2ff5c81ace, 13); `DIGESTS_KEEPSWITCHES` (0x24b7a157bfdbb80e, 13),
/// (0x01bb04f2062b1389, 13); `DIGESTS_CACHED` (0xcce47c3caeb86eb3, 13), (0x5c5d34209f96ffeb, 13);
/// `UNSEEN_DIGESTS` (0xe795dff1fed2f5b0, 27), (0x182cba1ccde16e4e, 27); `DIGESTS_13` (0xada70b6aa040e0d1, 13),
/// (0x8c4a3c9ce714bc95, 13); `DIGESTS_KEEPSWITCHES_13` (0xada70b6aa040e0d1, 13), (0xd0f728aca55616fe, 13);
/// `DIGESTS_CACHED_13` (0xd69e594f9ea7d732, 13), (0xde9eaba9acc2acdc, 13); `UNSEEN_DIGESTS_13`
/// (0xa027060d390c89e5, 27), (0x9f233d3349a58932, 27); `DIGESTS_14` (0x04b5b3464ccd0f98, 13),
/// (0xfa58420863aabb69, 13); `DIGESTS_KEEPSWITCHES_14` (0x04b5b3464ccd0f98, 13), (0xd8012602679a52e4, 13);
/// `DIGESTS_CACHED_14` (0x386ac2645f4ebafd, 13), (0xd20f09c226179a62, 13); `UNSEEN_DIGESTS_14`
/// (0x32b80d49db9989dd, 18), (0x8ff8741f948d3edd, 18); `DIGESTS_15` (0x9d190ec9f96371f0, 14),
/// (0x8ac8e8cf368c41cf, 13); `UNSEEN_DIGESTS_15` (0xc0173ce209097e38, 18), (0x55ce274363330d40, 18). On
/// 0.9.0.dev17's pool (1,385 teams), with 0.9.0.dev18's belief fixes: `DIGESTS` (0xed9d0f1beb3cf671, 33),
/// (0x38fb9a4ae047f816, 16); `WORLDS_OFF_DIGESTS` (0x934cfd35495619f8, 33), (0x38fb9a4ae047f816, 16);
/// `DIGESTS_KEEPSWITCHES` (0xed9d0f1beb3cf671, 33), (0x7a074423524d12a6, 16); `DIGESTS_CACHED`
/// (0x691dc07bba5ef6b4, 33), (0x18ed365f49859c95, 16); `UNSEEN_DIGESTS` (0x5ea66cd6ff1e51ce, 16),
/// (0xa94d6e9ab462a6eb, 15); `DIGESTS_13` (0x37131626bc1a95fb, 33), (0xc3e7e9261e5b5cd6, 16);
/// `DIGESTS_KEEPSWITCHES_13` (0x37131626bc1a95fb, 33), (0x312baad1e87bfa2a, 16); `DIGESTS_CACHED_13`
/// (0x7bc48e398f68f524, 33), (0xbff080e57fe289d4, 16); `UNSEEN_DIGESTS_13` (0x64cbe2b30ef17698, 15),
/// (0x358cafa996cee345, 15); `DIGESTS_14` (0xc84ca5e1e3a3fc6c, 24), (0xdf50697702a7d863, 16);
/// `DIGESTS_KEEPSWITCHES_14` (0xc84ca5e1e3a3fc6c, 24), (0x7b71b9dc42092b54, 16); `DIGESTS_CACHED_14`
/// (0x877b50068f7f4bb4, 24), (0x771119548e3bcebc, 16); `UNSEEN_DIGESTS_14` (0x7881985b792b7100, 15),
/// (0xcc3f8708bc8386b5, 15); `DIGESTS_15` (0x12fdf65eddf818ae, 17), (0xa21fe936b543336c, 16);
/// `UNSEEN_DIGESTS_15` (0xb2e863cf43640930, 14), (0x5a673eac5f1606b6, 15).
const DEV15_OFF: &str = ",rewardmix=0,seenweight=1";

/// With what 0.9.0.dev11 and dev13 added to the worlds turned off and `keepswitches=0`, the deeper search
/// gives the digests without them (on the 874 teams alone 0.9.0.dev10's), on one thread and on three.
#[test]
fn no_budget_with_the_world_options_off_is_as_before() {
    let mut bad = Vec::new();
    for t in [1, 3] {
        for ((name, games, seed), want) in DIGEST_CASES.iter().zip(WORLDS_OFF_DIGESTS) {
            let off = format!("{}{},threads={}", name.replace("lookahead@", "lookahead@berry=0,sash=0,clause=0,keepswitches=0,"), DEV13_OFF, t);
            let got = budget_zero_digest(&off, *games, *seed);
            println!("{} -> {:#018x} over {} decisions", off, got.0, got.1);
            if &got != want {
                bad.push(off);
            }
        }
    }
    assert!(bad.is_empty(), "{:?}", bad);
}

/// The digests of `DIGEST_CASES` with `keepswitches=1` (the default from contract 0.7 to 0.9.0.dev11; the
/// default is 0 again since 0.9.0.dev12, so `DIGEST_CASES` as named give `DIGESTS`), on one thread and on
/// four. Depth 2 prunes nothing without a budget. On the 874 teams they are those with `keepswitches=0` (at
/// depth 3 with `unseen=0` the opponent in those decisions never had a switch to choose: no switch at any
/// root, `switches_added` 0); `keepswitches=1` is pinned by `UNSEEN_CASE` below too. On the shipped pool the
/// depth-3 case meets switches to keep: its digest differs from the one with `keepswitches=0`. Re-pinned for
/// 0.9.0.dev13's shipped pool; on 0.9.0.dev11's pool 0x5e2322d8bd511e13 over 13 and 0xbcd9165d05136236 over 16.
const DIGESTS_KEEPSWITCHES: &[(u64, usize)] = &[(0x83bdddad5264682c, 18), (0xf00509c5dddee76d, 12)];

/// `DIGESTS`, `DIGESTS_KEEPSWITCHES` and `DIGESTS_CACHED` with the evidence of 0.9.0.dev13 on (the default),
/// on 0.9.0.dev13's shipped pool. The damage facts change some draws, so other games. On 0.9.0.dev12's pool
/// (the values pinned by the evidence branch, which this code still gives there):
/// `DIGESTS_13` (0x44adc38ec21d5096, 12), (0xe7ec09a32dcbf9ce, 16); with `keepswitches=1` (0x44adc38ec21d5096,
/// 12), (0xfbd086a75d9cfde5, 16); with `cache=1,keepswitches=1` (0x01f9d4dd30601543, 12), (0xb66e25b2bf57de1f,
/// 16); `UNSEEN_DIGESTS_13` (0x53b51584d5ac40f6, 19), (0xb59c95e1865efc99, 19).
const DIGESTS_13: &[(u64, usize)] = &[(0x6c21620ab33454bc, 16), (0xc56bf819935c8645, 12)];
const DIGESTS_KEEPSWITCHES_13: &[(u64, usize)] = &[(0x6c21620ab33454bc, 16), (0x528f441c4d9b3f58, 12)];
const DIGESTS_CACHED_13: &[(u64, usize)] = &[(0xabfde20b99d6ffb3, 16), (0xa1e788fee2dbbfc4, 12)];
/// `UNSEEN_DIGESTS` with the evidence of 0.9.0.dev13 on.
const UNSEEN_DIGESTS_13: [(u64, usize); 2] = [(0xa12ffd132e8568b4, 15), (0x2ed68c4ab226fe72, 15)];

/// `DIGESTS_13`, `DIGESTS_KEEPSWITCHES_13`, `DIGESTS_CACHED_13` and `UNSEEN_DIGESTS_13` with 0.9.0.dev14's
/// default `theirmega` 0.3 (the worlds whose three does not hold exactly one Mega Stone holder weigh less:
/// other scores, other games); with `theirmega=1` (`DEV14_OFF`) the `*_13` values come back.
const DIGESTS_14: &[(u64, usize)] = &[(0x537fd4064f1f482c, 16), (0xc12535a25fa77334, 12)];
const DIGESTS_KEEPSWITCHES_14: &[(u64, usize)] = &[(0x537fd4064f1f482c, 16), (0xd259acb656b65d5c, 12)];
const DIGESTS_CACHED_14: &[(u64, usize)] = &[(0xdb1f828b1ee9243f, 16), (0xfbffb98df4a36f7a, 12)];
const UNSEEN_DIGESTS_14: [(u64, usize); 2] = [(0x9a6c73a9892a9417, 15), (0xc54ba177b1203661, 15)];

/// `DIGESTS_14` and `UNSEEN_DIGESTS_14` with 0.9.0.dev15's default `rewardmix` 0.1 (each line end's value 10%
/// its line's built-in reward: other scores, other games); with `rewardmix=0` (`DEV15_OFF`) the `*_14` values.
///
/// Every digest in this file re-pinned 7 Dec 2026 to what d96ed56 gives (commit 2af6f4b's code): the
/// values pinned with 0.9.0.dev15 were not what its committed code gives (the same decision counts, other
/// search values, every option set alike; old values in the commit that re-pinned them).
const DIGESTS_15: &[(u64, usize)] = &[(0x6c639a7ee32e8281, 12), (0xbf26885492ac0032, 13)];
const UNSEEN_DIGESTS_15: [(u64, usize); 2] = [(0x1e8deb41c91e371d, 15), (0x1868331345a968e3, 15)];

/// pcsa's shape under the default options: `unseen=1` (their switches to any member of a world's three),
/// depth 3, three worlds, no budget, so that `keepswitches=1` keeps switches the odds did not.
const UNSEEN_CASE: (&str, u64, u64) = ("lookahead@threads=2,depth=3,worlds=3,unseen=1,budget_ms=0,previewscorer=0", 2, 57);

/// `UNSEEN_CASE` with `keepswitches=0` (as named since 0.9.0.dev12), and with `keepswitches=1`, on any number of threads, on the
/// shipped pool with the world quality of 0.9.0.dev11. On the 874 teams with `berry=0,sash=0,clause=0`
/// (contract 0.7 alone): 0xf9148f3c7e85837f and 0x31976c9b533b7c58, over 19 decisions each (the same with
/// the world options on). On the shipped pool with `berry=0,sash=0,clause=0,keepswitches=0`:
/// 0x37965d166eb4cdf8 over 19. Re-pinned for 0.9.0.dev13's shipped pool; on 0.9.0.dev11's:
/// 0x59fa411f7dc77852 and 0x5f30b1a2b8523c96, over 19 decisions each.
const UNSEEN_DIGESTS: [(u64, usize); 2] = [(0x32a4f506e1ce14c8, 15), (0x7269de5e608db5eb, 15)];

/// `keepswitches=1` pinned: `UNSEEN_CASE`'s digest with it differs from its digest with `keepswitches=0`, and
/// both are pinned, on one thread and on four; as named (the default, `keepswitches=0` since 0.9.0.dev12) it
/// is the one with `keepswitches=0`.
#[test]
fn every_switch_kept_is_pinned() {
    let (name, games, seed) = UNSEEN_CASE;
    let mut bad = Vec::new();
    let cases = [
        (",keepswitches=0".to_string(), UNSEEN_DIGESTS_15[0]),
        (String::new(), UNSEEN_DIGESTS_15[0]),
        (",keepswitches=1".to_string(), UNSEEN_DIGESTS_15[1]),
        (DEV15_OFF.to_string(), UNSEEN_DIGESTS_14[0]),
        (format!(",keepswitches=1{}", DEV15_OFF), UNSEEN_DIGESTS_14[1]),
        (DEV14_OFF.to_string(), UNSEEN_DIGESTS_13[0]),
        (format!(",keepswitches=1{}", DEV14_OFF), UNSEEN_DIGESTS_13[1]),
        (format!(",keepswitches=0{}", DEV13_OFF), UNSEEN_DIGESTS[0]),
        (DEV13_OFF.to_string(), UNSEEN_DIGESTS[0]),
        (format!(",keepswitches=1{}", DEV13_OFF), UNSEEN_DIGESTS[1]),
    ];
    for (extra, want) in cases {
        for t in [1, 4] {
            let got = budget_zero_digest(&format!("{}{},threads={}", name, extra, t), games, seed);
            println!("{}{},threads={} -> {:#018x} over {} decisions", name, extra, t, got.0, got.1);
            if got != want {
                bad.push(format!("{}{},threads={}", name, extra, t));
            }
        }
    }
    assert!(bad.is_empty(), "{:?}", bad);
    assert_ne!(UNSEEN_DIGESTS[0].0, UNSEEN_DIGESTS[1].0);
    assert_ne!(UNSEEN_DIGESTS_13[0].0, UNSEEN_DIGESTS_13[1].0);
    assert_ne!(UNSEEN_DIGESTS_14[0].0, UNSEEN_DIGESTS_14[1].0);
    assert_ne!(UNSEEN_DIGESTS_15[0].0, UNSEEN_DIGESTS_15[1].0);
}

/// With `cache=1` and `keepswitches=1`, on one thread and on four (fewer positions in the batches, the same scores as `DIGESTS_KEEPSWITCHES`). On the
/// 874 teams with `berry=0,sash=0,clause=0` (contract 0.7 alone): 0x607758b96512cfa2 over 12 decisions and
/// 0x11b7625208e81195 over 15; on 0.9.0.dev11's shipped pool 0x93ef9cc353d43d4e over 13 and
/// 0xe1701fe3b31e67c9 over 16.
const DIGESTS_CACHED: &[(u64, usize)] = &[(0xd54a9f91ba7381e5, 18), (0x277ef233e414b89f, 12)];

/// With no budget the deeper search is the one before the budget's prediction, bit for bit, on one thread
/// or several, with `keepswitches=0` and as named (the default since 0.9.0.dev12, with `memory_mb`'s default
/// bound); with `keepswitches=1`, alone and with `cache=1`, on one thread or four, the digests of 0.7. With
/// `theirmega=1` (`DEV14_OFF`) each gives 0.9.0.dev13's.
#[test]
fn no_budget_is_unchanged() {
    let cases = [
        (",keepswitches=0".to_string(), DIGESTS_15, [1, 3]),
        (String::new(), DIGESTS_15, [1, 4]),
        (DEV15_OFF.to_string(), DIGESTS_14, [1, 4]),
        (format!(",keepswitches=1{}", DEV15_OFF), DIGESTS_KEEPSWITCHES_14, [1, 4]),
        (format!(",cache=1,keepswitches=1{}", DEV15_OFF), DIGESTS_CACHED_14, [1, 4]),
        (DEV14_OFF.to_string(), DIGESTS_13, [1, 4]),
        (format!(",keepswitches=1{}", DEV14_OFF), DIGESTS_KEEPSWITCHES_13, [1, 4]),
        (format!(",cache=1,keepswitches=1{}", DEV14_OFF), DIGESTS_CACHED_13, [1, 4]),
        (format!(",keepswitches=0{}", DEV13_OFF), DIGESTS, [1, 3]),
        (DEV13_OFF.to_string(), DIGESTS, [1, 4]),
        (format!(",keepswitches=1{}", DEV13_OFF), DIGESTS_KEEPSWITCHES, [1, 4]),
        (format!(",cache=1,keepswitches=1{}", DEV13_OFF), DIGESTS_CACHED, [1, 4]),
    ];
    let mut bad = Vec::new();
    for (extra, want, threads) in cases {
        for t in threads {
            let got: Vec<(u64, usize)> = DIGEST_CASES.iter().map(|(name, games, seed)| budget_zero_digest(&format!("{}{},threads={}", name, extra, t), *games, *seed)).collect();
            for ((name, _, _), got) in DIGEST_CASES.iter().zip(&got) {
                println!("{}{},threads={} -> {:#018x} over {} decisions", name, extra, t, got.0, got.1);
            }
            for (((name, _, _), got), want) in DIGEST_CASES.iter().zip(&got).zip(want) {
                if got != want {
                    bad.push(format!("{}{},threads={}", name, extra, t));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{:?}", bad);
}
