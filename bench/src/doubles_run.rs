//! Plays N doubles games between two built-in doubles players (`players::doubles::NAMES`) on
//! `DoublesEnv` and prints the result as one summary line. Each player sees only its own view.
//!
//! The environment holds `--slots` games at once (default: the smaller of N and 1024). The first N
//! games to finish, in step order, are counted. Player A sits in seat 0 when the slot index plus the
//! slot's episode number is even, and in seat 1 otherwise. A run is seeded and gives the same result
//! for any thread count. `--cap` is the step limit of one game; a game that reaches it is truncated.
//! The team pool is read under `--ruleset` (a built-in name or a file path; default: the built-in
//! doubles ruleset; `none` reads the teams without a ruleset) and battles start under it, as
//! `DoublesEnv` does in Python.
//!
//! Usage: doubles_run --a max_damage --b random --games 2000 [--seed 1] [--threads 8] [--cap 300]
//!        [--slots 1024] [--teams tools/rig/data/doubles/teams.json]
//!        [--ruleset regmd-doubles|PATH|none] [--keep-unimplemented] [--problems] [--fired]
//!        [--per-seat [--picker own|random]]
//!
//! - `--keep-unimplemented` keeps a game running after an effect that is not implemented, instead of
//!   stopping it there.
//! - `--problems` adds the engine's problems (panics, errors, effects not implemented), each with
//!   examples.
//! - `--fired` adds how often each rule of the `tower` player fired (both seats together) and, when
//!   A is `tower`, A's rules per game in its wins and in its losses.
//! - `--per-seat` plays per-seat environments (`DoublesEnv::new_per_seat`: one action pair per seat
//!   decision, team preview answered by the environment) as a paired design. Two environments share
//!   the seed; A sits in seat 0 of the first and in seat 1 of the second. The slots and the games
//!   are split between them (the first gets the larger half), and each counts its own first games
//!   to finish. `--picker own` (default) answers each seat's preview with that seat's player;
//!   `random` answers it with seeded random picks. `--per-seat` cannot be combined with `--fired`.

use env::doubles::{DConfig, DCounters, DoublesEnv, Stop};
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
    if has("--per-seat") {
        let picker = get("--picker").unwrap_or_else(|| "own".into());
        per_seat(pool, cfg, [a.as_str(), b.as_str()], &picker, games, threads, has("--fired"), has("--problems"));
        return;
    }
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
    // A's rule counts summed over its wins and over its losses, and the number of games in each.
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

/// Runs `--per-seat`: the paired design of two per-seat environments (A in seat 0 of the first, in
/// seat 1 of the second), each counting its own first games to finish, and prints one summary line.
#[allow(clippy::too_many_arguments)]
fn per_seat(pool: Arc<TeamPool>, cfg: DConfig, names: [&str; 2], picker: &str, games: usize, threads: usize, fired: bool, problems: bool) {
    assert!(!fired, "--fired is not available with --per-seat");
    assert!(cfg.games >= 2 && games >= 2, "--per-seat needs at least 2 slots and 2 games (they are split between two environments)");
    let (a, b) = (names[0], names[1]);
    // Per environment: the seat A sits in, its number of slots and its number of games.
    let halves = [(0usize, cfg.games.div_ceil(2), games.div_ceil(2)), (1, cfg.games / 2, games / 2)];
    let (mut a_wins, mut a_seat_wins, mut a_seat_games) = (0u64, [0u64; 2], [0u64; 2]);
    let (mut turns_sum, mut turns_max, mut truncated) = (0u64, 0u16, 0u64);
    let mut by_stop = [0u64; 5];
    let mut c = DCounters::default();
    let mut decisions = 0u64;
    let t0 = Instant::now();
    let mut used_threads = 1;
    for (a_seat, slots, n) in halves {
        let seat_names = if a_seat == 0 { [a, b] } else { [b, a] };
        let pickers = match picker {
            "own" => seat_names,
            "random" => ["random", "random"],
            x => panic!("--picker: own or random, not {:?}", x),
        };
        let mut env = DoublesEnv::new_per_seat(pool.clone(), DConfig { games: slots, ..cfg }, pickers).unwrap_or_else(|e| panic!("{}", e));
        env.set_threads(threads);
        used_threads = env.threads();
        let mut acts = vec![0u16; slots];
        let mut finished = 0usize;
        while finished < n {
            env.players_actions(&seat_names, |_, seat| seat as usize, cfg.seed, &mut acts).unwrap_or_else(|e| panic!("{}", e));
            env.act(&acts).unwrap_or_else(|e| panic!("{}", e));
            decisions += slots as u64;
            for r in env.results() {
                if !r.done || finished >= n {
                    continue;
                }
                finished += 1;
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
        c.merge(&env.counters);
    }
    let secs = t0.elapsed().as_secs_f64();
    let pct = |x: u64, n: u64| 100.0 * x as f64 / n.max(1) as f64;
    println!(
        "{} vs {} (doubles, per-seat, picker {}, paired: two environments of seed {}, A in seat 0 of one and seat 1 of the other): {} games, A {:.1}% (A seat0 {:.1}%, A seat1 {:.1}%), turns mean {:.1} max {}, truncated {} (cap {}, panic {}, unimplemented {}, engine error {}), refusals {}, auto {}, unasked {}, steps {}, {:.0} battles/s, {:.0} decisions/s, threads {}",
        a,
        b,
        picker,
        cfg.seed,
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
        c.unasked,
        c.steps,
        games as f64 / secs,
        decisions as f64 / secs,
        used_threads,
    );
    if problems {
        for (k, n) in &c.problems.counts {
            println!("  {:6} {}", n, k);
            for ex in c.problems.examples.get(k).into_iter().flatten() {
                println!("         {}", ex);
            }
        }
    }
}
