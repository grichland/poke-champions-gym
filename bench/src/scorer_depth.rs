//! What `lookahead` with a scorer costs per decision at depth 1..4 (contracts/SCORER.md 0.4; 0.7: the
//! positions built on one thread unless `--opts threads=N`, and the transposition cache's hits),
//! with the material scorer (`env::scorer::Material`, a plumbing check: these numbers are about cost,
//! not strength). Plays `--games` games of `lookahead` against tower on the pool (the shipped one by
//! default), keeps every request of its seat (for the scorer's history), then for each depth runs the search
//! on the first `--decisions` searched decisions (`analyse`, a fresh player per depth, every request stored as
//! in play) and reports per decision: positions per call (level), calls, positions of ours searched further
//! per level, engine steps, ms building the positions (the steps, their events, the arrays), ms in the
//! scorer, total ms, and the pruning counts. `--budget` sets `budget_ms` (0: no limit); `--name` adds options
//! (e.g. `worlds=1`). `--pos_ms` and `--call_ms` make the scorer that much slower per position and per call
//! (busy, as a network on a CPU is), to see the time budget kept (with its cuts: level 2 pruned, a level
//! dropped). One JSON line per (depth, decision) to `--out`.
//!
//! Usage: scorer_depth --games 60 --decisions 300 --depths 1,2,3 [--budget 0] [--seed 1] [--history 0]
//!        [--teams python/champions_gym/data/teams.json] [--opts worlds=5] [--pos_ms 0] [--call_ms 0]
//!        [--out FILE.jsonl]

use battle::json::Json;
use battle::{legal, Battle, ReqKind};
use env::batch::preview_action;
use env::builtin::by_name;
use env::lookahead::{Config, LookaheadPlayer};
use env::teams::{mix, TeamMode, TeamPool};
use env::{BatchEnv, EnvConfig, RequestKind};
use players::{Player, Rng};
use std::io::Write;
use std::sync::Arc;
use std::time::Instant;

fn pct(v: &[f64], q: f64) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    s[((s.len() - 1) as f64 * q).round() as usize]
}

fn line(name: &str, v: &[f64]) -> String {
    let mean = v.iter().sum::<f64>() / v.len().max(1) as f64;
    format!("{:<36} mean {:>10.1}  median {:>10.1}  p90 {:>10.1}  p99 {:>10.1}  max {:>10.1}", name, mean, pct(v, 0.5), pct(v, 0.9), pct(v, 0.99), pct(v, 1.0))
}

/// Material, then busy for `call_ms` plus `pos_ms` per position.
struct Delayed {
    m: env::scorer::Material,
    pos_ms: f64,
    call_ms: f64,
}

impl env::scorer::Scorer for Delayed {
    fn scale(&self) -> (f64, f64) {
        self.m.scale()
    }
    fn history(&self) -> usize {
        self.m.history()
    }
    fn score(&mut self, b: &env::scorer::Batch, values: &mut [f32], odds: &mut [f32]) -> Result<(), String> {
        let t = Instant::now();
        self.m.score(b, values, odds)?;
        let ms = self.call_ms + self.pos_ms * b.len() as f64;
        while t.elapsed().as_secs_f64() * 1000.0 < ms {
            std::hint::spin_loop();
        }
        Ok(())
    }
}

fn main() {
    let v: Vec<String> = std::env::args().collect();
    let get = |k: &str| v.iter().position(|a| a == k).and_then(|i| v.get(i + 1)).cloned();
    let games: u64 = get("--games").and_then(|x| x.parse().ok()).unwrap_or(60);
    let decisions: usize = get("--decisions").and_then(|x| x.parse().ok()).unwrap_or(300);
    let seed: u64 = get("--seed").and_then(|x| x.parse().ok()).unwrap_or(1);
    let budget: u64 = get("--budget").and_then(|x| x.parse().ok()).unwrap_or(0);
    let history: usize = get("--history").and_then(|x| x.parse().ok()).unwrap_or(0);
    let pos_ms: f64 = get("--pos_ms").and_then(|x| x.parse().ok()).unwrap_or(0.0);
    let call_ms: f64 = get("--call_ms").and_then(|x| x.parse().ok()).unwrap_or(0.0);
    let depths: Vec<u8> = get("--depths").unwrap_or_else(|| "1,2,3,4".into()).split(',').filter_map(|x| x.trim().parse().ok()).collect();
    let teams = get("--teams").unwrap_or_else(|| "python/champions_gym/data/teams.json".into());
    let opts = get("--opts").map(|o| format!(",{}", o)).unwrap_or_default();
    // one builder thread unless `--opts` names `threads`
    let opts = if opts.contains("threads=") { opts } else { format!(",threads=1{}", opts) };
    let mut out = get("--out").map(|p| std::fs::OpenOptions::new().create(true).append(true).open(p).expect("out"));
    let pool = Arc::new(TeamPool::open(&teams).expect("teams"));
    let cfg = EnvConfig { games: 1, seed, team_mode: TeamMode::AsGiven, max_steps: 1000, checks: false, keep_records: false, auto_locked: true, replace_before_rows: true, pickers: [env::Picker::Manual; 2] };
    let mut env = BatchEnv::new(pool.clone(), cfg);
    let mut ps = [by_name("lookahead").expect("player"), by_name("tower").unwrap()];
    for p in ps.iter_mut() {
        p.use_pool(&pool.teams);
    }
    // every request of the lookahead seat, in order, and whether it is searched
    let mut all: Vec<(Battle, ReqKind)> = Vec::new();
    let mut acts = Vec::new();
    let t0 = Instant::now();
    while env.games_done < games {
        let p = env.pending(0);
        let seat = p.seat as usize;
        let who = (seat + env.games_done as usize) % 2;
        let b = *env.battle(0, seat);
        let mut rng = Rng::new(mix(seed, env.decisions << 1 | who as u64));
        let act = match p.kind {
            RequestKind::Preview => preview_action(ps[who].teampreview(&b, &mut rng)).unwrap_or(0),
            k => {
                let rk = if k == RequestKind::Replace { ReqKind::Replace } else { ReqKind::Turn };
                if who == 0 {
                    all.push((b, rk));
                }
                ps[who].choose_move(&b, rk, &mut rng) as u16
            }
        };
        env.legal_actions(0, &mut acts);
        let act = if acts.contains(&act) { act } else { acts[0] };
        env.act(&[act]).expect("act");
    }
    let searched = all.iter().filter(|(b, k)| legal(b, *k).count() > 1).count();
    println!("{} games of lookahead vs tower (seed {}, {}): {} requests, {} searched, recorded in {:.1} s", games, seed, teams, all.len(), searched, t0.elapsed().as_secs_f64());
    for &d in &depths {
        let name = format!("lookahead@depth={},budget_ms={}{}", d, budget, opts);
        let mut p = LookaheadPlayer::with_scorer(Config::parse(&name).expect("name"), Box::new(Delayed { m: env::scorer::Material { history }, pos_ms, call_ms })).expect("player");
        p.use_pool(&pool.teams);
        let mut per_level: Vec<Vec<f64>> = vec![Vec::new(); d as usize];
        let mut exp_level: Vec<Vec<f64>> = vec![Vec::new(); d as usize];
        let (mut pos, mut calls, mut reached, mut steps, mut obs_ms, mut sc_ms, mut total, mut guard, mut missing, mut stopped) = (vec![], vec![], vec![], vec![], vec![], vec![], vec![], vec![], 0usize, 0usize);
        let (mut hits, mut sw_added, mut threads) = (vec![], vec![], 0usize);
        let mut cuts: std::collections::BTreeMap<String, usize> = Default::default();
        let mut by_reached = [0usize; 5];
        let mut n = 0usize;
        let tw = Instant::now();
        for (k, (b, kind)) in all.iter().enumerate() {
            p.record(b, *kind);
            if legal(b, *kind).count() < 2 {
                continue;
            }
            if n >= decisions {
                break;
            }
            let ta = Instant::now();
            let Ok(an) = p.analyse(b, *kind, mix(seed, k as u64)) else { continue };
            let ms = ta.elapsed().as_secs_f64() * 1000.0;
            n += 1;
            let sd = an.scored.as_ref().unwrap();
            for l in 0..d as usize {
                per_level[l].push(sd.level_positions.get(l).copied().unwrap_or(0) as f64);
                exp_level[l].push(sd.level_expanded.get(l).copied().unwrap_or(0) as f64);
            }
            pos.push(sd.positions as f64);
            calls.push(sd.calls as f64);
            reached.push(sd.reached as f64);
            steps.push(an.steps as f64);
            obs_ms.push(sd.obs_ms);
            sc_ms.push(sd.scorer_ms);
            total.push(ms);
            guard.push(sd.guard_added as f64);
            hits.push(sd.cache_hits as f64);
            sw_added.push(sd.switches_added as f64);
            threads = sd.threads;
            missing += sd.ours_missing;
            stopped += sd.budget_stopped as usize;
            *cuts.entry(sd.budget.cut.clone().unwrap_or_else(|| "none".into())).or_default() += 1;
            by_reached[(sd.reached as usize).min(4)] += 1;
            if let Some(f) = out.as_mut() {
                let ints = |v: &[usize]| Json::from(v.iter().map(|&x| Json::from(x as i64)).collect::<Vec<_>>());
                let mut o = Json::obj();
                o.set("name", name.as_str());
                o.set("depth", d as i64);
                o.set("budget_ms", budget as f64);
                o.set("decision", k as i64);
                o.set("kind", if *kind == ReqKind::Replace { "replace" } else { "turn" });
                o.set("actions", an.actions.len() as i64);
                o.set("worlds", an.worlds as i64);
                o.set("reached", sd.reached as i64);
                o.set("calls", sd.calls as i64);
                o.set("level_positions", ints(&sd.level_positions));
                o.set("level_expanded", ints(&sd.level_expanded));
                o.set("steps", an.steps as f64);
                o.set("obs_ms", sd.obs_ms);
                o.set("scorer_ms", sd.scorer_ms);
                o.set("total_ms", ms);
                o.set("guard_added", sd.guard_added as i64);
                o.set("switches_added", sd.switches_added as i64);
                o.set("cache_hits", sd.cache_hits as i64);
                o.set("threads", sd.threads as i64);
                o.set("ours_missing", sd.ours_missing as i64);
                o.set("pruned_root", sd.pruned_root as i64);
                o.set("budget_stopped", sd.budget_stopped);
                o.set("cut", sd.budget.cut.as_deref().map_or(Json::Null, Json::from));
                o.set("predicted_ms", sd.budget.predicted_ms.map_or(Json::Null, Json::from));
                writeln!(f, "{}", o.to_string()).unwrap();
            }
        }
        println!("== depth {} ({}), {} decisions in {:.1} s; budget stopped {}, positions with our odds missing {}", d, name, n, tw.elapsed().as_secs_f64(), stopped, missing);
        println!("  cuts {:?}; decisions by depth reached 1..4: {:?}", cuts, &by_reached[1..]);
        for l in 0..d as usize {
            println!("{}", line(&format!("  positions in call {}", l + 1), &per_level[l]));
        }
        for l in 1..d as usize {
            println!("{}", line(&format!("  positions of ours expanded, level {}", l), &exp_level[l]));
        }
        println!("{}", line("  positions, all calls", &pos));
        println!("{}", line("  calls", &calls));
        println!("{}", line("  depth reached", &reached));
        println!("{}", line("  engine steps", &steps));
        println!("{}", line("  replies added by the guard", &guard));
        println!("{}", line("  replies added by keepswitches", &sw_added));
        let (sp, sh) = (pos.iter().sum::<f64>(), hits.iter().sum::<f64>());
        println!("{}", line("  cache hits", &hits));
        println!("  cache hit rate (hits / (positions + hits)) {:.1}%; threads building {}", 100.0 * sh / (sp + sh).max(1.0), threads);
        println!("{}", line("  ms building positions", &obs_ms));
        println!("{}", line("  ms in the scorer (Rust material)", &sc_ms));
        println!("{}", line("  ms total", &total));
    }
}
