//! The scorer search's cost under several option sets, side by side on the same decisions (contracts/SCORER.md
//! 0.7: `threads`, `cache`, `keepswitches`): plays `--games` games of `lookahead` against tower on the pool
//! (the shipped one by default), keeps every request of its seat, then searches the first `--decisions`
//! searched decisions at `--depth` with each configuration of `--configs` (option sets separated by `;`, each
//! added to `--base`) in turn, decision by decision (the order rotated each decision), so that a machine
//! whose load changes over the run weighs on every configuration alike. The scorer is the material scorer
//! made `--pos_ms` slower per position and `--call_ms` per call (busy, as a network on a CPU is). Prints per
//! configuration ms per decision (all, building the positions, in the scorer), positions asked, the cache's
//! hits and hit rate, the depth reached, the replies `keepswitches` added and the budget's cuts; one JSON
//! line per (configuration, decision) to `--out`.
//!
//! Usage: search_speed --depth 3 --decisions 12 [--games 12] [--seed 1] [--budget 0] [--pos_ms 0.1]
//!        [--call_ms 0] [--base worlds=24,unseen=1,onemega=1,blend=0.5,rules=1]
//!        [--configs "threads=1,cache=0,keepswitches=0;threads=4"] [--teams FILE] [--out FILE.jsonl]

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

fn mean(v: &[f64]) -> f64 {
    v.iter().sum::<f64>() / v.len().max(1) as f64
}

fn pct(v: &[f64], q: f64) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    s.get(((s.len().max(1) - 1) as f64 * q).round() as usize).copied().unwrap_or(f64::NAN)
}

#[derive(Default)]
struct Acc {
    total: Vec<f64>,
    obs: Vec<f64>,
    scorer: Vec<f64>,
    pos: Vec<f64>,
    hits: Vec<f64>,
    reached: Vec<f64>,
    switches: Vec<f64>,
    cuts: std::collections::BTreeMap<String, usize>,
}

fn main() {
    let v: Vec<String> = std::env::args().collect();
    let get = |k: &str| v.iter().position(|a| a == k).and_then(|i| v.get(i + 1)).cloned();
    let games: u64 = get("--games").and_then(|x| x.parse().ok()).unwrap_or(12);
    let decisions: usize = get("--decisions").and_then(|x| x.parse().ok()).unwrap_or(12);
    let depth: u8 = get("--depth").and_then(|x| x.parse().ok()).unwrap_or(3);
    let seed: u64 = get("--seed").and_then(|x| x.parse().ok()).unwrap_or(1);
    let budget: u64 = get("--budget").and_then(|x| x.parse().ok()).unwrap_or(0);
    let pos_ms: f64 = get("--pos_ms").and_then(|x| x.parse().ok()).unwrap_or(0.1);
    let call_ms: f64 = get("--call_ms").and_then(|x| x.parse().ok()).unwrap_or(0.0);
    let base = get("--base").unwrap_or_else(|| "worlds=24,unseen=1,onemega=1,blend=0.5,rules=1".into());
    let configs: Vec<String> = get("--configs").unwrap_or_else(|| "threads=1,cache=0,keepswitches=0;threads=4".into()).split(';').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    let teams = get("--teams").unwrap_or_else(|| "python/champions_gym/data/teams.json".into());
    let mut out = get("--out").map(|p| std::fs::OpenOptions::new().create(true).append(true).open(p).expect("out"));
    let pool = Arc::new(TeamPool::open(&teams).expect("teams"));
    let cfg = EnvConfig { games: 1, seed, team_mode: TeamMode::AsGiven, max_steps: 1000, checks: false, keep_records: false, auto_locked: true, replace_before_rows: true, pickers: [env::Picker::Manual; 2] };
    let mut env = BatchEnv::new(pool.clone(), cfg);
    let mut ps = [by_name("lookahead").expect("player"), by_name("tower").unwrap()];
    for p in ps.iter_mut() {
        p.use_pool(&pool.teams);
    }
    let mut all: Vec<(Battle, ReqKind)> = Vec::new();
    let mut acts = Vec::new();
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
    let names: Vec<String> = configs.iter().map(|c| format!("lookahead@depth={},budget_ms={},{},{}", depth, budget, base, c)).collect();
    println!("{} games (seed {}, {}): {} requests; depth {}, budget {} ms, {} ms per position; {} decisions per configuration, {} configurations in turn", games, seed, teams, all.len(), depth, budget, pos_ms, decisions, names.len());
    let mut players: Vec<LookaheadPlayer> = names
        .iter()
        .map(|n| {
            let mut p = LookaheadPlayer::with_scorer(Config::parse(n).expect("name"), Box::new(Delayed { m: env::scorer::Material::default(), pos_ms, call_ms })).expect("player");
            p.use_pool(&pool.teams);
            p
        })
        .collect();
    let mut acc: Vec<Acc> = (0..names.len()).map(|_| Acc::default()).collect();
    let mut n = 0usize;
    for (k, (b, kind)) in all.iter().enumerate() {
        for p in players.iter_mut() {
            p.record(b, *kind);
        }
        if legal(b, *kind).count() < 2 || n >= decisions {
            continue;
        }
        for r in 0..names.len() {
            let c = (r + n) % names.len();
            let t = Instant::now();
            let Ok(an) = players[c].analyse(b, *kind, mix(seed, k as u64)) else { continue };
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            let sd = an.scored.as_ref().unwrap();
            let a = &mut acc[c];
            a.total.push(ms);
            a.obs.push(sd.obs_ms);
            a.scorer.push(sd.scorer_ms);
            a.pos.push(sd.positions as f64);
            a.hits.push(sd.cache_hits as f64);
            a.reached.push(sd.reached as f64);
            a.switches.push(sd.switches_added as f64);
            *a.cuts.entry(sd.budget.cut.clone().unwrap_or_else(|| "none".into())).or_default() += 1;
            if let Some(f) = out.as_mut() {
                let mut o = Json::obj();
                o.set("name", names[c].as_str());
                o.set("depth", depth as i64);
                o.set("budget_ms", budget as f64);
                o.set("pos_ms", pos_ms);
                o.set("decision", k as i64);
                o.set("total_ms", ms);
                o.set("obs_ms", sd.obs_ms);
                o.set("scorer_ms", sd.scorer_ms);
                o.set("positions", sd.positions as i64);
                o.set("level_positions", Json::from(sd.level_positions.iter().map(|&x| Json::from(x as i64)).collect::<Vec<_>>()));
                o.set("cache_hits", sd.cache_hits as i64);
                o.set("reached", sd.reached as i64);
                o.set("switches_added", sd.switches_added as i64);
                o.set("threads", sd.threads as i64);
                o.set("steps", an.steps as f64);
                o.set("cut", sd.budget.cut.as_deref().map_or(Json::Null, Json::from));
                writeln!(f, "{}", o.to_string()).unwrap();
            }
        }
        n += 1;
    }
    println!("| options | decisions | ms total mean / p90 / max | ms building | ms scorer | positions | cache hits (rate) | depth reached | switches added | cuts |");
    println!("|---|---|---|---|---|---|---|---|---|---|");
    for (c, a) in acc.iter().enumerate() {
        let (sp, sh) = (a.pos.iter().sum::<f64>(), a.hits.iter().sum::<f64>());
        println!(
            "| `{}` | {} | {:.0} / {:.0} / {:.0} | {:.0} | {:.0} | {:.0} | {:.0} ({:.1}%) | {:.2} | {:.0} | {:?} |",
            configs[c],
            a.total.len(),
            mean(&a.total),
            pct(&a.total, 0.9),
            pct(&a.total, 1.0),
            mean(&a.obs),
            mean(&a.scorer),
            mean(&a.pos),
            mean(&a.hits),
            100.0 * sh / (sp + sh).max(1.0),
            mean(&a.reached),
            mean(&a.switches),
            a.cuts
        );
    }
}
