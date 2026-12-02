//! N doubles games between two built-in doubles players (`players::doubles::NAMES`) on `DoublesEnv`, each
//! seeing only its own view. The environment holds `--slots` games at once (default the smaller of N and
//! 1024); the first N games to finish, in step order, are counted. A sits in seat 0 when game index plus
//! episode is even, else in seat 1. Seeded and repeatable for any thread count. The pool is read under
//! `--ruleset` (a built-in name or a file path; default the built-in doubles one, `none` only reads the
//! teams) and battles start under it, as `DoublesEnv` in Python does.
//!
//! Usage: doubles_run --a max_damage --b random --games 2000 [--seed 1] [--threads 8] [--cap 300]
//!        [--slots 1024] [--teams tools/rig/data/doubles/teams.json] [--ruleset regmd-doubles|PATH|none]
//!        [--keep-unimplemented] [--problems] [--fired]
//! Prints one summary line; `--problems` adds the engine's problems (panics, errors, effects not
//! implemented) with examples; `--fired` how often each rule of `tower` fired (both seats together) and, when
//! A is `tower`, A's rules per game in its wins and its losses.

use env::doubles::{DConfig, DoublesEnv, Stop};
use env::ruleset::{GameType, Ruleset, DEFAULT_DOUBLES};
use env::teams::{read_file, TeamPool};
use players::doubles::tower;
use std::sync::Arc;
use std::time::Instant;

fn main() {
    let v: Vec<String> = std::env::args().collect();
    let get = |k: &str| v.iter().position(|a| a == k).and_then(|i| v.get(i + 1)).cloned();
    let has = |k: &str| v.iter().any(|a| a == k);
    let a = get("--a").unwrap_or_else(|| "max_damage".into());
    let b = get("--b").unwrap_or_else(|| "random".into());
    let games: usize = get("--games").map_or(2000, |x| x.parse().expect("--games"));
    let seed: u64 = get("--seed").map_or(1, |x| x.parse().expect("--seed"));
    let threads: usize = get("--threads").map_or(1, |x| x.parse().expect("--threads"));
    let cap: u32 = get("--cap").map_or(300, |x| x.parse().expect("--cap"));
    let teams = get("--teams").unwrap_or_else(|| "tools/rig/data/doubles/teams.json".into());
    let rs = match get("--ruleset").unwrap_or_else(|| DEFAULT_DOUBLES.into()).as_str() {
        "none" => None,
        name => {
            let r = Ruleset::load(name).unwrap_or_else(|e| panic!("{}", e));
            r.require(GameType::Doubles).unwrap_or_else(|e| panic!("{}", e));
            Some(Arc::new(r))
        }
    };
    let text = read_file(&teams).unwrap_or_else(|e| panic!("{}", e));
    let pool = TeamPool::read_under(&text, rs).unwrap_or_else(|e| panic!("{}", e));
    if !pool.errors.is_empty() {
        eprintln!("warning: {}: {}", teams, pool.dropped_message());
    }
    let pool = Arc::new(pool.at_least_two().unwrap_or_else(|e| panic!("{}", e)));
    let slots: usize = get("--slots").map_or(games.min(1024), |x| x.parse().expect("--slots"));
    let cfg = DConfig { games: slots, seed, max_steps: cap, stop_on_unimplemented: !has("--keep-unimplemented") };
    let mut env = DoublesEnv::new(pool, cfg);
    env.set_threads(threads);
    let names = [a.as_str(), b.as_str()];
    let mut acts = vec![0u16; slots];
    let (mut a_wins, mut a_seat_wins, mut a_seat_games) = (0u64, [0u64; 2], [0u64; 2]);
    let (mut turns_sum, mut turns_max, mut truncated, mut finished) = (0u64, 0u16, 0u64, 0usize);
    let mut by_stop = [0u64; 5];
    let t0 = Instant::now();
    let mut decisions = 0u64;
    let tally = has("--fired") && a == "tower";
    let n_rules = tower::RULE_NAMES.len();
    let mut per_game = vec![vec![0u32; n_rules]; if tally { slots } else { 0 }];
    // A's rules summed over its wins and its losses, and the game counts
    let (mut in_wins, mut in_losses, mut n_wins, mut n_losses) = (vec![0u64; n_rules], vec![0u64; n_rules], 0u64, 0u64);
    while finished < games {
        let ep: Vec<u64> = (0..slots).map(|g| env.slot(g).episode).collect();
        env.players_actions(&names, |g, seat| (((g as u64 + ep[g]) % 2) as u8 != seat) as usize, seed, &mut acts).unwrap_or_else(|e| panic!("{}", e));
        if tally {
            for (g, counts) in per_game.iter_mut().enumerate() {
                let s = env.slot(g);
                let seat = s.pending.seat as usize;
                if seat as u64 != (g as u64 + ep[g]) % 2 {
                    continue;
                }
                counts[tower::decide(&s.views[seat], &s.decision_view()).1 as usize] += 1;
            }
        }
        env.act(&acts).unwrap_or_else(|e| panic!("{}", e));
        decisions += slots as u64;
        for (g, r) in env.results().iter().enumerate() {
            if tally && r.done {
                let counts = std::mem::replace(&mut per_game[g], vec![0u32; n_rules]);
                if finished < games {
                    let won = r.winner == Some(((g as u64 + r.episode) % 2) as u8);
                    let (into, n) = if won { (&mut in_wins, &mut n_wins) } else { (&mut in_losses, &mut n_losses) };
                    *n += 1;
                    for k in 0..n_rules {
                        into[k] += counts[k] as u64;
                    }
                }
            }
            if !r.done || finished >= games {
                continue;
            }
            finished += 1;
            let a_seat = ((g as u64 + r.episode) % 2) as usize;
            a_seat_games[a_seat] += 1;
            turns_sum += r.turns as u64;
            turns_max = turns_max.max(r.turns);
            if r.truncated {
                truncated += 1;
            }
            by_stop[r.stop.code() as usize] += 1;
            if r.winner == Some(a_seat as u8) {
                a_wins += 1;
                a_seat_wins[a_seat] += 1;
            }
        }
    }
    let secs = t0.elapsed().as_secs_f64();
    let c = &env.counters;
    let pct = |x: u64, n: u64| 100.0 * x as f64 / n.max(1) as f64;
    println!(
        "{} vs {} (doubles): {} games, A {:.1}% (A seat0 {:.1}%, A seat1 {:.1}%), turns mean {:.1} max {}, truncated {} (cap {}, panic {}, unimplemented {}, engine error {}), refusals {}, auto {}, steps {}, {:.0} battles/s, {:.0} decisions/s, threads {}",
        a,
        b,
        games,
        pct(a_wins, games as u64),
        pct(a_seat_wins[0], a_seat_games[0]),
        pct(a_seat_wins[1], a_seat_games[1]),
        turns_sum as f64 / games as f64,
        turns_max,
        truncated,
        by_stop[Stop::Cap.code() as usize],
        by_stop[Stop::Panic.code() as usize],
        by_stop[Stop::Unimplemented.code() as usize],
        by_stop[Stop::EngineError.code() as usize],
        c.refusals,
        c.auto,
        c.steps,
        games as f64 / secs,
        decisions as f64 / secs,
        env.threads(),
    );
    if has("--fired") {
        let f: Vec<String> = players::doubles::tower::fired().iter().filter(|x| x.1 > 0).map(|(n, c)| format!("{} {}", n, c)).collect();
        println!("tower rules fired: {}", f.join(", "));
        if tally {
            println!("A's rules per game, in {} wins / {} losses:", n_wins, n_losses);
            for k in 0..n_rules {
                println!("  {:13} {:6.3} {:6.3}", tower::RULE_NAMES[k], in_wins[k] as f64 / n_wins.max(1) as f64, in_losses[k] as f64 / n_losses.max(1) as f64);
            }
        }
    }
    if has("--problems") {
        for (k, n) in &c.problems.counts {
            println!("  {:6} {}", n, k);
            for ex in c.problems.examples.get(k).into_iter().flatten() {
                println!("         {}", ex);
            }
        }
    }
}
