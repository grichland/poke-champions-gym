//! What a scorer's observations cost `lookahead` at depth 1, on one thread. Plays `--games` games of
//! `--name` (default `lookahead`) against tower, keeps the Battle of each of its searched decisions, then
//! per decision runs the depth-1 search's worlds (`analyse`) and builds every position a scorer would be
//! asked: each world's root and each (our action, their choice) leaf, one draw each (`scorer::root_views`,
//! `scorer::leaf`, `scorer::observe`). Reports the counts (our actions A, their choices per world B,
//! worlds W, positions per decision) and the time per position and per decision, split into the step with
//! its events (to our Battle, the next request) and the arrays; the plain engine step of the same pairs is
//! timed for comparison. `--unseen 1` also counts the choices with the opponent free to switch to unseen
//! members.
//!
//! Usage: scorer_cost --games 200 --seed 1 [--name lookahead] [--teams tools/rig/data/teams.json]

use battle::{legal, Battle, ReqKind};
use cg_engine::sim::outcome::Seeded;
use cg_engine::sim::Kind;
use env::batch::{battle_options, choice_of, preview_action};
use env::builtin::by_name;
use env::lookahead::{Config, LookaheadPlayer};
use env::observe::ObsArrays;
use env::scorer::{leaf, root_views, world_team};
use env::teams::{mix, TeamMode, TeamPool};
use env::{BatchEnv, EnvConfig, RequestKind};
use players::{Player, Rng};
use std::sync::Arc;
use std::time::Instant;

fn pct(v: &[f64], q: f64) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    s[((s.len() - 1) as f64 * q).round() as usize]
}

fn line(name: &str, v: &[f64]) -> String {
    let mean = v.iter().sum::<f64>() / v.len().max(1) as f64;
    format!("{:<34} mean {:>9.1}  median {:>9.1}  p90 {:>9.1}  p99 {:>9.1}  max {:>9.1}", name, mean, pct(v, 0.5), pct(v, 0.9), pct(v, 0.99), pct(v, 1.0))
}

fn main() {
    let v: Vec<String> = std::env::args().collect();
    let get = |k: &str| v.iter().position(|a| a == k).and_then(|i| v.get(i + 1)).cloned();
    let name = get("--name").unwrap_or_else(|| "lookahead".into());
    let games: u64 = get("--games").and_then(|x| x.parse().ok()).unwrap_or(200);
    let seed: u64 = get("--seed").and_then(|x| x.parse().ok()).unwrap_or(1);
    let teams = get("--teams").unwrap_or_else(|| "tools/rig/data/teams.json".into());
    let pool = Arc::new(TeamPool::open(&teams).expect("teams"));
    let cfg = EnvConfig { games: 1, seed, team_mode: TeamMode::AsGiven, max_steps: 1000, checks: false, keep_records: false, auto_locked: true, replace_before_rows: true, pickers: [env::Picker::Manual; 2] };
    let mut env = BatchEnv::new(pool.clone(), cfg);
    let mut ps = [by_name(&name).expect("player"), by_name("tower").unwrap()];
    for p in ps.iter_mut() {
        p.use_pool(&pool.teams);
    }
    let mut rec: Vec<(Battle, ReqKind)> = Vec::new();
    // every request of ours, in order, for the history
    let mut all: Vec<(Battle, ReqKind, u64)> = Vec::new();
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
                    all.push((b, rk, env.slot(0).episode));
                    if legal(&b, rk).count() > 1 {
                        rec.push((b, rk));
                    }
                }
                ps[who].choose_move(&b, rk, &mut rng) as u16
            }
        };
        env.legal_actions(0, &mut acts);
        let act = if acts.contains(&act) { act } else { acts[0] };
        env.act(&[act]).expect("act");
    }
    println!("{} games of {} vs tower (seed {}): {} searched decisions recorded in {:.1} s", games, name, seed, rec.len(), t0.elapsed().as_secs_f64());
    let mut la = LookaheadPlayer::new(Config::parse("lookahead@depth=1").unwrap());
    la.use_pool(&pool.teams);
    let mut la_unseen = LookaheadPlayer::new(Config::parse("lookahead@depth=1,unseen=1").unwrap());
    la_unseen.use_pool(&pool.teams);
    let (mut a_n, mut b_n, mut w_n, mut pos_n, mut b_unseen, mut pos_unseen) = (vec![], vec![], vec![], vec![], vec![], vec![]);
    let (mut us_leaf, mut us_obs, mut us_obs_nodmg, mut us_plain, mut us_root, mut us_alloc, mut us_dec) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, vec![]);
    let (mut n_leaf, mut n_obs, mut n_root, mut ended) = (0usize, 0usize, 0usize, 0usize);
    let (mut replace_dec, mut replace_pos) = (0usize, 0usize);
    let mut rows = Vec::with_capacity(64);
    for (k, (b, kind)) in rec.iter().enumerate() {
        let s = mix(seed, k as u64);
        let Ok(an) = la.analyse(b, *kind, s) else { continue };
        if let Ok(u) = la_unseen.analyse(b, *kind, s) {
            b_unseen.extend(u.runs.iter().map(|r| r.theirs.len() as f64));
            pos_unseen.push(u.runs.iter().map(|r| 1 + u.actions.len() * r.theirs.len()).sum::<usize>() as f64);
        }
        let bo = battle_options(b, if *kind == ReqKind::Replace { Kind::Replace } else { Kind::Turn });
        let ours: Vec<_> = an.actions.iter().map(|&a| choice_of(&bo, a as u16)).collect();
        let positions: usize = an.runs.iter().map(|r| 1 + ours.len() * r.theirs.len()).sum();
        a_n.push(ours.len() as f64);
        w_n.push(an.runs.len() as f64);
        pos_n.push(positions as f64);
        if *kind == ReqKind::Replace {
            replace_dec += 1;
            replace_pos += positions;
        }
        let dec0 = us_leaf + us_obs + us_root;
        let ta = Instant::now();
        let mut out = ObsArrays::new(positions);
        us_alloc += ta.elapsed().as_secs_f64() * 1e6;
        let mut i = 0;
        for (w, r) in an.runs.iter().enumerate() {
            b_n.push(r.theirs.len() as f64);
            let tr = Instant::now();
            let (team, picks) = world_team(b, &r.members.iter().map(|m| m.guess.clone()).collect::<Vec<_>>()).expect("world team");
            let root = root_views(b, *kind, &r.state, &team, picks);
            us_root += tr.elapsed().as_secs_f64() * 1e6;
            n_root += 1;
            let to = Instant::now();
            env::scorer::observe(&root, &mut out, i).expect("root");
            us_obs += to.elapsed().as_secs_f64() * 1e6;
            n_obs += 1;
            i += 1;
            for &a in &ours {
                for (j, &o) in r.theirs.iter().enumerate() {
                    let seed_j = mix(mix(s, w as u64), j as u64);
                    let tp = Instant::now();
                    let mut st = r.state;
                    let _ = st.step([a, o], &mut Seeded::new(seed_j));
                    us_plain += tp.elapsed().as_secs_f64() * 1e6;
                    let tl = Instant::now();
                    let res = leaf(&root, &r.state, [a, o], seed_j, &mut rows);
                    us_leaf += tl.elapsed().as_secs_f64() * 1e6;
                    n_leaf += 1;
                    match res {
                        Ok((st, view)) if !st.ended => {
                            let to = Instant::now();
                            env::scorer::observe(&view, &mut out, i).expect("leaf");
                            us_obs += to.elapsed().as_secs_f64() * 1e6;
                            n_obs += 1;
                            let mut o2 = ObsArrays::new(1);
                            let tn = Instant::now();
                            view.observe(0, &mut o2.batch(), 0, false, true, None, None).expect("leaf");
                            us_obs_nodmg += tn.elapsed().as_secs_f64() * 1e6;
                        }
                        Ok(_) => ended += 1,
                        Err(_) => {}
                    }
                    i += 1;
                }
            }
        }
        us_dec.push(us_leaf + us_obs + us_root - dec0);
    }
    println!("decisions measured {} ({} replace, {} positions there)", a_n.len(), replace_dec, replace_pos);
    println!("{}", line("our actions A", &a_n));
    println!("{}", line("their choices B (per world)", &b_n));
    println!("{}", line("their choices B, unseen=1", &b_unseen));
    println!("{}", line("worlds W", &w_n));
    println!("{}", line("positions per decision", &pos_n));
    println!("{}", line("positions per decision, unseen=1", &pos_unseen));
    println!("leaves {} (game over at {}), roots {}, arrays built {}", n_leaf, ended, n_root, n_obs);
    println!("us per leaf: step with events and request {:.2} (plain engine step {:.2}); us per array set {:.2} (damage off {:.2}); us per root view {:.2}", us_leaf / n_leaf as f64, us_plain / n_leaf as f64, us_obs / n_obs as f64, us_obs_nodmg / (n_obs - n_root).max(1) as f64, us_root / n_root as f64);
    println!("{}", line("us per decision (root views, leaves, arrays)", &us_dec));
    println!("us per decision allocating the arrays {:.1}", us_alloc / us_dec.len().max(1) as f64);
    // the search itself with a scorer (material), every request of ours stored for the history
    for history in [0usize, 15] {
        let mut p = LookaheadPlayer::with_scorer(Config::parse("lookahead@threads=1").unwrap(), Box::new(env::scorer::Material { history })).unwrap();
        p.use_pool(&pool.teams);
        let (mut pos, mut hist, mut repl, mut ms, mut sc_ms) = (vec![], vec![], vec![], vec![], vec![]);
        let mut capped = 0;
        for (k, (b, kind, _)) in all.iter().enumerate() {
            p.record(b, *kind);
            if legal(b, *kind).count() < 2 {
                continue;
            }
            let Ok(an) = p.analyse(b, *kind, mix(seed, k as u64)) else { continue };
            let sd = an.scored.unwrap();
            pos.push(sd.positions as f64);
            hist.push(sd.history as f64);
            repl.push(sd.replaced as f64);
            ms.push(sd.obs_ms * 1000.0);
            sc_ms.push(sd.scorer_ms * 1000.0);
            capped += sd.capped;
        }
        println!("search with the material scorer, history {} ({} decisions, lines left out at the cap {}):", history, pos.len(), capped);
        println!("{}", line("  positions", &pos));
        println!("{}", line("  of them history", &hist));
        println!("{}", line("  of them through replacements", &repl));
        println!("{}", line("  us building the positions", &ms));
        println!("{}", line("  us in the scorer (Rust material)", &sc_ms));
    }
}
