//! The speed repair against the truth: N games between two named Players; at every turn or replace decision
//! of each seat, `lookahead`'s worlds of the opponent are drawn from a builds table (`--builds`) three ways
//! (speed check off; on without repair; on with repair), and for each opposing Pokemon with a turn-order
//! fact and a drawn build, the guessed Speed stat (its form at the latest fact, nature and points) is
//! compared with the true one.
//!
//! Usage: speed_repair --a tower --b max_damage --games 1000 --builds FILE [--teams FILE] [--seed 1]
//!        [--threads 6] [--cap 300] [--worlds 5]
//! Prints one JSON line: member-decisions with a fact, the share where the repair triggered, mean absolute
//! error of the guessed raw Speed (per world) for each way, the share of worlds within 0 and 5 points, and
//! the time `worlds` took per decision.

use battle::json::Json;
use battle::speed::raw_speed;
use battle::ReqKind;
use env::batch::preview_action;
use env::builtin::by_name;
use env::lookahead::base_guess;
use env::teams::{mix, TeamMode, TeamPool};
use env::worlds::{speed_use, worlds, Checks};
use env::{BatchEnv, EnvConfig, RequestKind, Rule};
use players::Rng;
use std::sync::Arc;
use std::time::Instant;

#[derive(Default, Clone, Copy)]
struct Way {
    /// seconds in `worlds` for this way, over all decisions
    secs: f64,
    worlds: u64,
    abs: f64,
    exact: u64,
    near: u64,
}

#[derive(Default)]
struct Out {
    games: u64,
    decisions: u64,
    members: u64,
    triggered: u64,
    dropped: u64,
    ways: [Way; 3],
    capped: bool,
}

fn main() {
    let v: Vec<String> = std::env::args().collect();
    let get = |k: &str| v.iter().position(|a| a == k).and_then(|i| v.get(i + 1)).cloned();
    let a = get("--a").unwrap_or_else(|| "tower".into());
    let b = get("--b").unwrap_or_else(|| "max_damage".into());
    let games: usize = get("--games").and_then(|x| x.parse().ok()).unwrap_or(1000);
    let seed: u64 = get("--seed").and_then(|x| x.parse().ok()).unwrap_or(1);
    let threads: usize = get("--threads").and_then(|x| x.parse().ok()).unwrap_or(1).max(1);
    let cap: f64 = get("--cap").and_then(|x| x.parse().ok()).unwrap_or(300.0);
    let n_worlds: usize = get("--worlds").and_then(|x| x.parse().ok()).unwrap_or(5);
    let teams = get("--teams").unwrap_or_else(|| "tools/rig/data/teams.json".into());
    let builds = get("--builds").expect("--builds FILE");
    let table = env::sets::builds_file(&builds).expect("builds");
    let pool = Arc::new(TeamPool::open(&teams).expect("teams"));
    let t0 = Instant::now();
    let per = games / 2;
    let outs: Vec<Out> = std::thread::scope(|sc| {
        let hs: Vec<_> = (0..threads)
            .map(|t| {
                let n = per / threads + (t < per % threads) as usize;
                let (pool, table, a, b) = (pool.clone(), table.clone(), a.clone(), b.clone());
                sc.spawn(move || {
                    let mut out = Out::default();
                    let seed = mix(seed, t as u64);
                    let ways = [Checks::NONE, Checks { speed: true, speedfix: false, ..Checks::NONE }, Checks { speed: true, speedfix: true, ..Checks::NONE }];
                    for assign in 0..2usize {
                        let names = if assign == 0 { [a.as_str(), b.as_str()] } else { [b.as_str(), a.as_str()] };
                        let mut players = [by_name(names[0]).expect("player"), by_name(names[1]).expect("player")];
                        for p in players.iter_mut() {
                            p.use_pool(&pool.teams);
                        }
                        let cfg = EnvConfig { games: 1, seed: mix(seed, assign as u64), team_mode: TeamMode::AsGiven, max_steps: 1000, checks: false, keep_records: false, auto_locked: true, replace_before_rows: true, pickers: [env::Picker::Manual; 2] };
                        let mut env = BatchEnv::with_rule(pool.clone(), cfg, Rule::Battle);
                        let mut rngs = [Rng::new(mix(seed, 1)), Rng::new(mix(seed, 2))];
                        let mut legal = Vec::new();
                        let mut done = 0;
                        while done < n {
                            if t0.elapsed().as_secs_f64() > cap {
                                out.capped = true;
                                break;
                            }
                            let p = env.pending(0);
                            let seat = p.seat as usize;
                            let bt = *env.battle(0, seat);
                            let act = match p.kind {
                                RequestKind::Preview => preview_action(players[seat].teampreview(&bt, &mut rngs[seat])).unwrap_or(0),
                                k => {
                                    out.decisions += 1;
                                    let truth = env.slot(0).rosters[1 - seat];
                                    let free = env::from_battle::items_may_move(&bt);
                                    let key = mix(bt.key, 0);
                                    let ws: Vec<_> = ways
                                        .iter()
                                        .enumerate()
                                        .map(|(k, c)| {
                                            let t = Instant::now();
                                            let w = worlds(&bt, &table, n_worlds, None, key, &|i| base_guess(&bt, i, 2), &|_| false, *c);
                                            out.ways[k].secs += t.elapsed().as_secs_f64();
                                            w
                                        })
                                        .collect();
                                    for i in 0..6usize {
                                        let Some(last) = bt.speed.of(i).last().copied() else { continue };
                                        let m = &bt.sides[1].team[i];
                                        let Some(sp) = m.species else { continue };
                                        let tr = &truth[i];
                                        let true_raw = raw_speed(last.form, tr.nature, tr.evs[5]) as f64;
                                        let u = speed_use(&bt, i, table.get(sp), 0, ways[2], free);
                                        if table.get(sp).is_empty() {
                                            continue;
                                        }
                                        out.members += 1;
                                        out.triggered += u.repairs.is_some() as u64;
                                        out.dropped += (u.dropped > 0) as u64;
                                        for (w, way) in ws.iter().zip(out.ways.iter_mut()) {
                                            for x in w.iter().flat_map(|x| x.members.iter()).filter(|x| x.slot as usize == i && !x.given) {
                                                let (Some(n), Some(pts)) = (x.guess.nature, x.guess.points) else { continue };
                                                let g = raw_speed(last.form, n, pts[5]) as f64;
                                                let d = (g - true_raw).abs();
                                                way.worlds += 1;
                                                way.abs += d;
                                                way.exact += (d == 0.0) as u64;
                                                way.near += (d <= 5.0) as u64;
                                            }
                                        }
                                    }
                                    let rk = if k == RequestKind::Replace { ReqKind::Replace } else { ReqKind::Turn };
                                    let truth = if players[seat].wants_truth() { env::builtin::slot_truth(env.slot(0), seat) } else { None };
                                    env::builtin::choose(players[seat].as_mut(), &bt, truth, rk, &mut rngs[seat]) as u16
                                }
                            };
                            env.legal_actions(0, &mut legal);
                            let act = if legal.contains(&act) { act } else { legal[0] };
                            if env.act(&[act]).is_err() {
                                break;
                            }
                            if env.results()[0].done {
                                done += 1;
                                out.games += 1;
                            }
                        }
                    }
                    out
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().expect("thread")).collect()
    });
    let mut all = Out::default();
    for o in outs {
        all.games += o.games;
        all.decisions += o.decisions;
        all.members += o.members;
        all.triggered += o.triggered;
        all.dropped += o.dropped;
        all.capped |= o.capped;
        for k in 0..3 {
            let (x, y) = (&mut all.ways[k], o.ways[k]);
            x.secs += y.secs;
            x.worlds += y.worlds;
            x.abs += y.abs;
            x.exact += y.exact;
            x.near += y.near;
        }
    }
    let r4 = |x: f64| (x * 10000.0).round() / 10000.0;
    let mut o = Json::obj();
    o.set("a", a.as_str());
    o.set("b", b.as_str());
    o.set("games", all.games as i64);
    o.set("decisions", all.decisions as i64);
    o.set("member_decisions_with_facts", all.members as i64);
    o.set("repair_triggered", r4(all.triggered as f64 / all.members.max(1) as f64));
    o.set("facts_dropped_with_repair", r4(all.dropped as f64 / all.members.max(1) as f64));
    for (k, name) in ["off", "speed", "speed_repair"].iter().enumerate() {
        let w = all.ways[k];
        let mut e = Json::obj();
        e.set("worlds", w.worlds as i64);
        e.set("us_per_decision_in_worlds", r4(w.secs * 1e6 / all.decisions.max(1) as f64));
        e.set("mean_abs_error", r4(w.abs / w.worlds.max(1) as f64));
        e.set("exact", r4(w.exact as f64 / w.worlds.max(1) as f64));
        e.set("within_5", r4(w.near as f64 / w.worlds.max(1) as f64));
        o.set(name, e);
    }
    o.set("capped", all.capped);
    o.set("seconds", r4(t0.elapsed().as_secs_f64()));
    println!("{}", o.to_string());
}
