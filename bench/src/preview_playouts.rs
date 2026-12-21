//! What team preview by playouts costs (contracts/SCORER.md 0.6, section 2.3, `previewplayouts=1`), on one
//! thread, with the material scorer (`env::scorer::Material`) and an artificial cost per position spent in
//! the scorer (`--spin`, default 0.1 ms: about the cost of a live-play network on the CPU). A plumbing and
//! cost check, not strength:
//! Material's odds are uniform and it gives no `ours`, so its playouts are near-random (their side plays its
//! first choice, ours the built-in one-turn worst case, which also costs engine steps per decision);
//! `--ours 1` adds uniform odds of our own actions (our side then plays its first legal action, and the
//! fallback's steps are not taken), closer to a network's building cost.
//!
//! Takes our Battle at team preview from games on the pool (random picks, both seats) where our team has two
//! Mega Stone holders, so that `onemega=1` gives 36 options and no `onemega` 60; runs each name of `--names`
//! on `--previews` of them and reports per preview the rounds (options x worlds per option), playouts,
//! playouts per option, positions, calls, ms building and in the scorer, total ms, why the rounds stopped.
//!
//! Usage: preview_playouts --previews 3 [--seed 1] [--spin 0.1] [--ours 0|1]
//!        [--names "lookahead@previewplayouts=1,previewdraws=3,onemega=1;..."] [--out FILE.jsonl]

use battle::json::Json;
use battle::Battle;
use env::lookahead::{Config, LookaheadPlayer};
use env::scorer::{Batch, Material, Scorer, N_OPP};
use env::teams::{TeamMode, TeamPool};
use env::{BatchEnv, EnvConfig, RequestKind};
use players::{Player, Rng};
use std::io::Write;
use std::sync::Arc;
use std::time::Instant;

/// Material, then `spin` ms per position; with `ours`, uniform odds over our legal actions.
struct Slow {
    m: Material,
    spin: f64,
    ours: bool,
}

impl Scorer for Slow {
    fn scale(&self) -> (f64, f64) {
        self.m.scale()
    }
    fn score(&mut self, b: &Batch, values: &mut [f32], odds: &mut [f32]) -> Result<(), String> {
        let t = Instant::now();
        self.m.score(b, values, odds)?;
        let want = self.spin * b.len() as f64;
        while t.elapsed().as_secs_f64() * 1000.0 < want {
            std::hint::spin_loop();
        }
        Ok(())
    }
    fn score_with_ours(&mut self, b: &Batch, values: &mut [f32], odds: &mut [f32], ours: &mut [f32]) -> Result<bool, String> {
        self.score(b, values, odds)?;
        if self.ours {
            for i in 0..b.len() {
                for k in 0..N_OPP {
                    ours[i * N_OPP + k] = b.obs.mask[i * obs::MASK + k] as f32;
                }
            }
        }
        Ok(self.ours)
    }
}

fn holders(b: &Battle) -> usize {
    (0..b.n_own as usize).filter(|&i| b.sets[i].item.map_or(false, |it| it.data().mega_stone.iter().any(|(from, _)| *from == b.sets[i].species))).count()
}

fn main() {
    let v: Vec<String> = std::env::args().collect();
    let get = |k: &str| v.iter().position(|a| a == k).and_then(|i| v.get(i + 1)).cloned();
    let n: usize = get("--previews").and_then(|x| x.parse().ok()).unwrap_or(3);
    let seed: u64 = get("--seed").and_then(|x| x.parse().ok()).unwrap_or(1);
    let spin: f64 = get("--spin").and_then(|x| x.parse().ok()).unwrap_or(0.1);
    let ours = get("--ours").as_deref() == Some("1");
    let teams = get("--teams").unwrap_or_else(|| "python/champions_gym/data/teams.json".into());
    let names: Vec<String> = get("--names").unwrap_or_else(|| "lookahead@previewplayouts=1,previewdraws=3,onemega=1".into()).split(';').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
    let mut out = get("--out").map(|p| std::fs::OpenOptions::new().create(true).append(true).open(p).expect("out"));
    let pool = Arc::new(TeamPool::open(&teams).expect("teams"));
    let cfg = EnvConfig { games: 1, seed, team_mode: TeamMode::AsGiven, max_steps: 1, checks: false, keep_records: false, auto_locked: true, replace_before_rows: false, pickers: [env::Picker::Manual; 2] };
    let mut env = BatchEnv::new(pool.clone(), cfg);
    let mut rng = Rng::new(seed);
    let mut bs: Vec<Battle> = Vec::new();
    let mut lg = Vec::new();
    while bs.len() < n {
        let p = env.pending(0);
        env.legal_actions(0, &mut lg);
        if p.kind == RequestKind::Preview {
            let b = *env.battle(0, p.seat as usize);
            if holders(&b) == 2 {
                bs.push(b);
            }
        }
        let a = lg[rng.below(lg.len())];
        env.act(&[a]).unwrap();
    }
    println!("{} previews with two Mega Stone holders from {} (seed {}), one thread, scorer: Rust Material + {} ms per position{}", bs.len(), teams, seed, spin, if ours { ", uniform odds of ours" } else { ", no ours" });
    println!("memory: State {} bytes, a playout's view {} bytes", std::mem::size_of::<cg_engine::sim::state::State>(), std::mem::size_of::<env::views::Views>());
    for name in &names {
        let mut p = LookaheadPlayer::with_scorer(Config::parse(name).expect("name"), Box::new(Slow { m: Material::default(), spin, ours })).expect("player");
        p.use_pool(&pool.teams);
        println!("\n{}", name);
        for (k, b) in bs.iter().enumerate() {
            let t = Instant::now();
            p.teampreview(b, &mut Rng::new(k as u64));
            let total = t.elapsed().as_secs_f64() * 1e3;
            let nt = Json::parse(&p.search_notes().expect("notes").to_string()).unwrap();
            let num = |j: &Json, k: &str| j.get(k).and_then(|x| x.as_f64()).unwrap_or(f64::NAN);
            let Some(x) = nt.get("playouts") else {
                println!("  preview {}: no playouts ({:?})", k, nt.get("reason").map(|r| r.to_string()));
                continue;
            };
            let opts = nt.get("options").and_then(|o| o.as_arr()).map_or(0, |o| o.len());
            let sc = nt.get("scorer").unwrap();
            let rounds: Vec<Json> = x.get("rounds").and_then(|r| r.as_arr()).map(|r| r.to_vec()).unwrap_or_default();
            let rs: Vec<String> = rounds.iter().map(|r| format!("{}x{}{}", num(r, "options"), num(r, "worlds_per_option"), if r.get("stopped") == Some(&Json::Bool(true)) { "*" } else { "" })).collect();
            let per: Vec<f64> = x.get("options").and_then(|o| o.as_arr()).map(|o| o.iter().map(|y| num(y, "playouts")).collect()).unwrap_or_default();
            let left: Vec<usize> = x.get("left").and_then(|o| o.as_arr()).map(|o| o.iter().map(|y| y.as_f64().unwrap() as usize).collect()).unwrap_or_default();
            let per_left: Vec<f64> = left.iter().map(|&o| per[o]).collect();
            println!(
                "  preview {}: options {} worlds {} | section 2.2: {} positions, {:.0} ms building, {:.0} ms scorer | rounds {} | playouts {} ({:.1} per option, {} each for the last {}) | positions {} calls {} | ms building {:.0} scorer {:.0} | total {:.0} ms (notes {:.0}) | stop {} | capped {} cut {} failed {} ours missing {} | chosen by {}",
                k,
                opts,
                num(&nt, "world_count"),
                num(sc, "positions"),
                num(sc, "obs_ms"),
                num(sc, "scorer_ms"),
                rs.join(" "),
                num(x, "playouts"),
                num(x, "playouts") / opts.max(1) as f64,
                per_left.iter().map(|x| format!("{}", x)).collect::<Vec<_>>().join("/"),
                left.len(),
                num(x, "positions"),
                num(x, "calls"),
                num(x, "obs_ms"),
                num(x, "scorer_ms"),
                total,
                num(&nt, "ms"),
                x.get("stop").and_then(|s| s.as_str()).unwrap_or("?"),
                num(x, "turn_cap_hits"),
                num(x, "cut"),
                num(x, "failed"),
                num(x, "ours_missing"),
                x.get("chosen_by").and_then(|s| s.as_str()).unwrap_or("?"),
            );
            if let Some(f) = out.as_mut() {
                let mut o = Json::obj();
                o.set("name", name.as_str());
                o.set("preview", k as i64);
                o.set("spin", spin);
                o.set("ours", ours);
                o.set("total_ms", total);
                o.set("options", opts as i64);
                o.set("playouts", x.clone());
                writeln!(f, "{}", o.to_string()).unwrap();
            }
        }
        let f: std::collections::BTreeMap<_, _> = p.fired().into_iter().collect();
        println!("  counts: previews {} playouts {} calls {} positions {} capped {} cut {} budget {} preview_fallback {}", f["scorer_playout_previews"], f["scorer_playouts"], f["scorer_playout_calls"], f["scorer_playout_positions"], f["scorer_playout_capped"], f["scorer_playout_cut"], f["scorer_playout_budget"], f["preview_fallback"]);
    }
}
