//! Command-line front end of the `expand` check (module `expand_check`). Games are played with random
//! legal pairs, and every `--every`-th turn decision is expanded with random candidate lists of up to
//! `--k` pairs a seat. Every cell is compared with the same turn played by hand and with the bare engine,
//! its observations are checked, its replace decisions are answered and compared again, and some cells are
//! expanded once more (depth 2). The environment must not change. The team pool is read under `--ruleset`
//! as `doubles_run` reads it. The printed report is the same for any thread count (the time and the thread
//! count go to stderr).
//!
//! Usage: doubles_expand_check [--games 3000] [--seed 1] [--threads 1] [--k 6] [--every 3]
//!        [--max-steps 300] [--teams python/champions_gym/data/teams_doubles.json]
//!        [--ruleset NAME|PATH|none] [--slots 16] [--picker random|max_damage|tower|A,B]
//! The values shown are the defaults. `--ruleset` defaults to the built-in doubles ruleset. `--picker`
//! names the built-in player given to the per-seat environment for each seat (default `random`); `A,B`
//! names one per seat.
//! The exit code is 1 when a mismatch is found, when no cell was made, when a cell was not compared by
//! hand or could not be replayed on the bare engine, or when no cell was compared with the bare engine.

mod expand_check;

use env::ruleset::{GameType, Ruleset, DEFAULT_DOUBLES};
use env::teams::{read_file, TeamPool};
use expand_check::{run, text, Opts};
use players::doubles::NAMES;
use std::sync::Arc;
use std::time::Instant;

fn main() {
    let v: Vec<String> = std::env::args().collect();
    let get = |k: &str| v.iter().position(|a| a == k).and_then(|i| v.get(i + 1)).cloned();
    let games: usize = get("--games").map_or(3000, |x| x.parse().expect("--games"));
    let seed: u64 = get("--seed").map_or(1, |x| x.parse().expect("--seed"));
    let threads: usize = get("--threads").map_or(1, |x| x.parse().expect("--threads"));
    let k: usize = get("--k").map_or(6, |x| x.parse().expect("--k"));
    let every: u64 = get("--every").map_or(3, |x| x.parse().expect("--every"));
    let max_steps: u32 = get("--max-steps").map_or(300, |x| x.parse().expect("--max-steps"));
    let slots: usize = get("--slots").map_or(16, |x| x.parse().expect("--slots"));
    assert!(k >= 1 && every >= 1 && slots >= 1 && max_steps >= 1, "--k, --every, --slots and --max-steps must be at least 1");
    let teams = get("--teams").unwrap_or_else(|| "python/champions_gym/data/teams_doubles.json".into());
    let picker = get("--picker").unwrap_or_else(|| "random".into());
    let name = |p: &str| -> &'static str { NAMES.iter().copied().find(|n| *n == p).unwrap_or_else(|| panic!("--picker: no built-in doubles player {:?} ({})", p, NAMES.join(", "))) };
    let pickers = match picker.split_once(',') {
        Some((a, b)) => [name(a), name(b)],
        None => [name(&picker), name(&picker)],
    };
    let given = get("--ruleset");
    let ruleset = given.clone().unwrap_or_else(|| DEFAULT_DOUBLES.into());
    // The report's title names a ruleset only when one was given, and says "default" otherwise.
    let shown = given.unwrap_or_else(|| "default".into());
    let rs = match ruleset.as_str() {
        "none" => None,
        n => {
            let r = Ruleset::load(n).unwrap_or_else(|e| panic!("{}", e));
            r.require(GameType::Doubles).unwrap_or_else(|e| panic!("{}", e));
            Some(Arc::new(r))
        }
    };
    let text_in = read_file(&teams).unwrap_or_else(|e| panic!("{}", e));
    let pool = TeamPool::read_under(&text_in, rs).unwrap_or_else(|e| panic!("{}", e));
    if !pool.errors.is_empty() {
        eprintln!("warning: {}: {}", teams, pool.dropped_message());
    }
    let pool = Arc::new(pool.at_least_two().unwrap_or_else(|e| panic!("{}", e)));
    let o = Opts { games, seed, threads, k, every, max_steps, slots, pickers };
    let t0 = Instant::now();
    let r = run(&pool, &o);
    eprintln!("doubles_expand_check: {} threads, {:.1} s", threads, t0.elapsed().as_secs_f64());
    let title = format!("doubles_expand_check {} ruleset {} seed {} k {} every {} max-steps {} slots {} pickers {}/{}", teams, shown, seed, k, every, max_steps, slots, pickers[0], pickers[1]);
    print!("{}", text(&r, &title));
    let bad: Vec<String> = r.must_be_zero().iter().filter(|x| x.1 > 0).map(|(n, c)| format!("{} {}", n, c)).collect();
    if bad.is_empty() {
        println!("PASS");
    } else {
        println!("FAIL: {}", bad.join(", "));
        std::process::exit(1);
    }
}
