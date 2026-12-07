//! How closely `lookahead`'s worlds follow the build table's counts (pcsa request M): N games between two
//! named Players; at every decision of each seat (team preview, turn and replace requests) the opponent's
//! worlds are drawn (`worlds::worlds`, default evidence checks, `theirmega` off, for each `--worlds` count) and, for each
//! opposing Pokemon with table builds that pass every check, its item shares across the worlds holding it
//! (by weight) are compared with the items' count shares among those builds (less those holding an item
//! another of theirs is known to hold, unless that leaves none). Per member-decision the error
//! is the largest |world share - table share| over its items (`max`) and half their sum (`tv`).
//!
//! Usage: world_shares [--a tower] [--b max_damage] [--games 200] [--seed 1] [--threads 8]
//!        [--worlds 16,24] [--teams FILE] [--builds FILE]
//! Prints one JSON line per worlds count: member-decisions, mean / p90 / max of both errors at preview and
//! at turns, incomplete members, and microseconds per `worlds` call.

use battle::json::Json;
use battle::ReqKind;
use cg_engine::sim::data::ItemId;
use env::batch::preview_action;
use env::builtin::by_name;
use env::teams::{mix, TeamMode, TeamPool};
use env::worlds::{excluded, known_items, speed_use, usable_facts, worlds, Checks};
use env::{BatchEnv, EnvConfig, RequestKind, Rule};
use players::Rng;
use std::sync::Arc;
use std::time::Instant;

#[derive(Default, Clone)]
struct Acc {
    /// (max, tv) per member-decision, at preview and at turns
    pre: Vec<(f64, f64)>,
    turn: Vec<(f64, f64)>,
    calls: u64,
    secs: f64,
    incomplete: u64,
}

fn stats(v: &[f64]) -> Json {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let r4 = |x: f64| (x * 10000.0).round() / 10000.0;
    let mut o = Json::obj();
    o.set("n", s.len() as i64);
    o.set("mean", r4(s.iter().sum::<f64>() / s.len().max(1) as f64));
    o.set("p90", r4(s.get(((s.len() as f64 * 0.9) as usize).min(s.len().saturating_sub(1))).copied().unwrap_or(0.0)));
    o.set("max", r4(s.last().copied().unwrap_or(0.0)));
    o
}

fn main() {
    let v: Vec<String> = std::env::args().collect();
    let get = |k: &str| v.iter().position(|a| a == k).and_then(|i| v.get(i + 1)).cloned();
    let a = get("--a").unwrap_or_else(|| "tower".into());
    let b = get("--b").unwrap_or_else(|| "max_damage".into());
    let games: usize = get("--games").and_then(|x| x.parse().ok()).unwrap_or(200);
    let seed: u64 = get("--seed").and_then(|x| x.parse().ok()).unwrap_or(1);
    let threads: usize = get("--threads").and_then(|x| x.parse().ok()).unwrap_or(8).max(1);
    let counts: Vec<usize> = get("--worlds").unwrap_or_else(|| "16,24".into()).split(',').filter_map(|x| x.trim().parse().ok()).collect();
    let teams = get("--teams").unwrap_or_else(|| "python/champions_gym/data/teams.json".into());
    let table = match get("--builds") {
        Some(f) => env::sets::builds_file(&f).expect("builds"),
        None => env::sets::default_builds(),
    };
    let pool = Arc::new(TeamPool::open(&teams).expect("teams"));
    // `theirmega` off: the draws are measured, and below 1 (its default 0.3, 0.9.0.dev14) the weights lean
    // away from the threes without exactly one Mega Stone holder on purpose
    let checks = Checks { theirmega: 1.0, ..Checks::default() };
    let t0 = Instant::now();
    let per = games / 2;
    let outs: Vec<Vec<Acc>> = std::thread::scope(|sc| {
        let hs: Vec<_> = (0..threads)
            .map(|t| {
                let n = per / threads + (t < per % threads) as usize;
                let (pool, table, a, b, counts) = (pool.clone(), table.clone(), a.clone(), b.clone(), counts.clone());
                sc.spawn(move || {
                    let mut acc = vec![Acc::default(); counts.len()];
                    let seed = mix(seed, t as u64);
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
                            let p = env.pending(0);
                            let seat = p.seat as usize;
                            let bt = *env.battle(0, seat);
                            let preview = p.kind == RequestKind::Preview;
                            let free = env::from_battle::items_may_move(&bt);
                            let key = mix(bt.key, 0);
                            for (ai, &nw) in counts.iter().enumerate() {
                                let t1 = Instant::now();
                                let ws = worlds(&bt, &table, nw, None, key, 2, &|_| false, checks);
                                acc[ai].secs += t1.elapsed().as_secs_f64();
                                acc[ai].calls += 1;
                                for w in &ws {
                                    acc[ai].incomplete += env::lookahead::world_problems(&bt, w).len() as u64;
                                }
                                for i in 0..6usize {
                                    let m = &bt.sides[1].team[i];
                                    let Some(sp) = m.species.or(m.preview) else { continue };
                                    let cs = table.get(sp);
                                    // builds matched by function (no table build agrees with the moves) are left out
                                    if cs.is_empty() || !cs.iter().any(|c| excluded(m, 0, &c.spec, free).is_none()) {
                                        continue;
                                    }
                                    let used = usable_facts(m, bt.facts.mons[i] & checks.mask(), cs, free).0;
                                    let su = speed_use(&bt, i, cs, used, checks, free);
                                    let pass: Vec<usize> = (0..cs.len())
                                        .filter(|&k| {
                                            excluded(m, used, &cs[k].spec, free).is_none()
                                                && match &su.repairs {
                                                    Some(r) => r[k].is_some(),
                                                    None => env::speedfix::speed_excluded(&su.facts, &cs[k].spec, free).is_none(),
                                                }
                                        })
                                        .collect();
                                    // Item Clause against the items another of theirs is known to hold, unless it leaves nothing
                                    let taken = known_items(&bt, i as u8);
                                    let kept: Vec<usize> = pass.iter().copied().filter(|&k| cs[k].spec.item.is_none() || !taken.contains(&cs[k].spec.item)).collect();
                                    let pass = if kept.is_empty() { pass } else { kept };
                                    if pass.is_empty() {
                                        continue;
                                    }
                                    let mut rows: Vec<(ItemId, f64, f64)> = Vec::new();
                                    let total: f64 = pass.iter().map(|&k| cs[k].count as f64).sum();
                                    for &k in &pass {
                                        let it = cs[k].spec.item;
                                        match rows.iter_mut().find(|r| r.0 == it) {
                                            Some(r) => r.2 += cs[k].count as f64 / total,
                                            None => rows.push((it, 0.0, cs[k].count as f64 / total)),
                                        }
                                    }
                                    let held: Vec<(f64, ItemId)> = ws.iter().filter_map(|w| w.members.iter().find(|x| x.slot as usize == i).map(|x| (w.weight, x.guess.item.unwrap_or(ItemId::NONE)))).collect();
                                    let wsum: f64 = held.iter().map(|h| h.0).sum();
                                    if held.is_empty() || wsum <= 0.0 {
                                        continue;
                                    }
                                    for (w, it) in held {
                                        match rows.iter_mut().find(|r| r.0 == it) {
                                            Some(r) => r.1 += w / wsum,
                                            None => rows.push((it, w / wsum, 0.0)),
                                        }
                                    }
                                    let mx = rows.iter().map(|r| (r.1 - r.2).abs()).fold(0.0, f64::max);
                                    let tv = rows.iter().map(|r| (r.1 - r.2).abs()).sum::<f64>() / 2.0;
                                    if preview {
                                        acc[ai].pre.push((mx, tv));
                                    } else {
                                        acc[ai].turn.push((mx, tv));
                                    }
                                }
                            }
                            let act = match p.kind {
                                RequestKind::Preview => preview_action(players[seat].teampreview(&bt, &mut rngs[seat])).unwrap_or(0),
                                k => {
                                    let rk = if k == RequestKind::Replace { ReqKind::Replace } else { ReqKind::Turn };
                                    env::builtin::choose(players[seat].as_mut(), &bt, None, rk, &mut rngs[seat]) as u16
                                }
                            };
                            env.legal_actions(0, &mut legal);
                            let act = if legal.contains(&act) { act } else { legal[0] };
                            if env.act(&[act]).is_err() {
                                break;
                            }
                            if env.results()[0].done {
                                done += 1;
                            }
                        }
                    }
                    acc
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().expect("thread")).collect()
    });
    for (ai, &nw) in counts.iter().enumerate() {
        let mut all = Acc::default();
        for o in &outs {
            all.pre.extend_from_slice(&o[ai].pre);
            all.turn.extend_from_slice(&o[ai].turn);
            all.calls += o[ai].calls;
            all.secs += o[ai].secs;
            all.incomplete += o[ai].incomplete;
        }
        let mut o = Json::obj();
        o.set("worlds", nw as i64);
        o.set("games", games as i64);
        o.set("teams", teams.as_str());
        for (name, v) in [("preview", &all.pre), ("turns", &all.turn)] {
            let mut x = Json::obj();
            x.set("max", stats(&v.iter().map(|e| e.0).collect::<Vec<_>>()));
            x.set("tv", stats(&v.iter().map(|e| e.1).collect::<Vec<_>>()));
            o.set(name, x);
        }
        o.set("incomplete", all.incomplete as i64);
        o.set("us_per_call", ((all.secs * 1e6 / all.calls.max(1) as f64) * 10.0).round() / 10.0);
        o.set("seconds", (t0.elapsed().as_secs_f64() * 10.0).round() / 10.0);
        println!("{}", o.to_string());
    }
}
