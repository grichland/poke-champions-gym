//! What `lookahead`'s team preview with a scorer costs (contracts/SCORER.md 0.5, section 2.2), on one thread,
//! with the material scorer (`env::scorer::Material`, a plumbing check: cost, not strength). Takes our
//! Battle at team preview from `--previews` games on the pool (the shipped one by default; random picks, both
//! seats), then for each configuration in `--names` (lookahead names) runs `teampreview` with Material on
//! every one and reports per preview: options, worlds used and available, positions, ms building them (the
//! turn-1 Battles and the arrays), ms in the scorer, total ms; how often the picks equal today's matchup
//! preview (the same name without a scorer), and today's preview's own time. One JSON line per (name,
//! preview) to `--out`.
//!
//! Usage: preview_cost --previews 200 [--seed 1] [--teams python/champions_gym/data/teams.json]
//!        [--names "lookahead;lookahead@onemega=1"] [--out FILE.jsonl]

use battle::json::Json;
use battle::Battle;
use env::lookahead::{Config, LookaheadPlayer};
use env::teams::{TeamMode, TeamPool};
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
    format!("{:<34} mean {:>9.2}  median {:>9.2}  p90 {:>9.2}  max {:>9.2}", name, mean, pct(v, 0.5), pct(v, 0.9), pct(v, 1.0))
}

fn main() {
    let v: Vec<String> = std::env::args().collect();
    let get = |k: &str| v.iter().position(|a| a == k).and_then(|i| v.get(i + 1)).cloned();
    let n: usize = get("--previews").and_then(|x| x.parse().ok()).unwrap_or(200);
    let seed: u64 = get("--seed").and_then(|x| x.parse().ok()).unwrap_or(1);
    let teams = get("--teams").unwrap_or_else(|| "python/champions_gym/data/teams.json".into());
    let names: Vec<String> = get("--names").unwrap_or_else(|| "lookahead".into()).split(';').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
    let mut out = get("--out").map(|p| std::fs::OpenOptions::new().create(true).append(true).open(p).expect("out"));
    let pool = Arc::new(TeamPool::open(&teams).expect("teams"));
    // our Battles at team preview, both seats
    let cfg = EnvConfig { games: 1, seed, team_mode: TeamMode::AsGiven, max_steps: 1, checks: false, keep_records: false, auto_locked: true, replace_before_rows: false, pickers: [env::Picker::Manual; 2] };
    let mut env = BatchEnv::new(pool.clone(), cfg);
    let mut rng = Rng::new(seed);
    let mut bs: Vec<Battle> = Vec::new();
    let mut lg = Vec::new();
    while bs.len() < n {
        let p = env.pending(0);
        env.legal_actions(0, &mut lg);
        if p.kind == RequestKind::Preview {
            bs.push(*env.battle(0, p.seat as usize));
        }
        let a = lg[rng.below(lg.len())];
        env.act(&[a]).unwrap();
    }
    println!("{} previews from {} (seed {}), one thread, scorer: Rust Material", bs.len(), teams, seed);
    for name in &names {
        let mut plain = LookaheadPlayer::new(Config::parse(name).expect("name"));
        plain.use_pool(&pool.teams);
        let mut p = LookaheadPlayer::with_scorer(Config::parse(name).expect("name"), Box::new(env::scorer::Material::default())).expect("player");
        p.use_pool(&pool.teams);
        let (mut opts, mut used, mut avail, mut pos, mut obs_ms, mut sc_ms, mut ms, mut old_ms) = (vec![], vec![], vec![], vec![], vec![], vec![], vec![], vec![]);
        let (mut same, mut fell, mut cut) = (0usize, 0usize, 0usize);
        for (k, b) in bs.iter().enumerate() {
            let t = Instant::now();
            let old = plain.teampreview(b, &mut Rng::new(k as u64));
            old_ms.push(t.elapsed().as_secs_f64() * 1e3);
            let t = Instant::now();
            let got = p.teampreview(b, &mut Rng::new(k as u64));
            let total = t.elapsed().as_secs_f64() * 1e3;
            ms.push(total);
            same += (got == old) as usize;
            let nt = Json::parse(&p.search_notes().expect("notes").to_string()).unwrap();
            if nt.get("answered_by").and_then(|x| x.as_str()) != Some("scorer") {
                fell += 1;
                continue;
            }
            let sc = nt.get("scorer").unwrap();
            let num = |j: &Json, k: &str| j.get(k).and_then(|x| x.as_f64()).unwrap_or(f64::NAN);
            opts.push(nt.get("options").and_then(|x| x.as_arr()).map_or(0, |x| x.len()) as f64);
            used.push(num(sc, "worlds_used"));
            avail.push(num(sc, "worlds_available"));
            pos.push(num(sc, "positions"));
            obs_ms.push(num(sc, "obs_ms"));
            sc_ms.push(num(sc, "scorer_ms"));
            cut += (sc.get("budget_stopped") == Some(&Json::Bool(true))) as usize;
            if let Some(f) = out.as_mut() {
                let mut o = Json::obj();
                o.set("name", name.as_str());
                o.set("preview", k as i64);
                o.set("options", *opts.last().unwrap());
                o.set("worlds_used", *used.last().unwrap());
                o.set("worlds_available", *avail.last().unwrap());
                o.set("positions", *pos.last().unwrap());
                o.set("obs_ms", *obs_ms.last().unwrap());
                o.set("scorer_ms", *sc_ms.last().unwrap());
                o.set("ms", total);
                o.set("old_ms", *old_ms.last().unwrap());
                o.set("same_as_old", got == old);
                writeln!(f, "{}", o.to_string()).unwrap();
            }
        }
        println!("\n{}: {} previews, {} answered by the matchup preview (failed), {} cut by previewms, picks equal to the matchup preview's {}", name, bs.len(), fell, cut, same);
        println!("{}", line("options", &opts));
        println!("{}", line("worlds used", &used));
        println!("{}", line("worlds available", &avail));
        println!("{}", line("positions", &pos));
        println!("{}", line("ms building positions", &obs_ms));
        println!("{}", line("ms in the scorer (Rust Material)", &sc_ms));
        println!("{}", line("ms total", &ms));
        println!("{}", line("ms, matchup preview (no scorer)", &old_ms));
        let f: std::collections::BTreeMap<_, _> = p.fired().into_iter().collect();
        println!("counts: previews {} positions {} preview_fallback {} errors {} incomplete {}", f["scorer_previews"], f["scorer_preview_positions"], f["preview_fallback"], f["scorer_preview_errors"], f["builds_incomplete"]);
    }
}
