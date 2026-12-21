//! Command-line front end of the open observation's twin check (module `open_twin`), which tests that the
//! open observation of a seat does not depend on what that seat cannot know. Each game is played beside
//! twins in which the unseen brought members of the side not checked are exchanged for members that side
//! left out (both back slots, or one of them). All are played with the same seed and pairs, and the checked
//! seat's open observation is compared at every decision until a twin drifts apart (an exchanged member is
//! seen, or a step's rows differ). Different answers by seat 0 must leave seat 1's observation unchanged,
//! and choices still queued must not show. Every view and observation must show as brought exactly the
//! other side's members that have entered, by the tool's own record of the Enter rows played (which also
//! decides when an exchanged member is seen). The team pool is read under `--ruleset` as `doubles_run`
//! reads it. The printed report is the same for any thread count (the time and the thread count go to
//! stderr).
//!
//! Usage: doubles_open_twin [--games 3000] [--seed 1] [--threads 1] [--cap 300]
//!        [--teams python/champions_gym/data/teams_doubles.json] [--ruleset NAME|PATH|none]
//!        [--picker random|max_damage|tower|A,B]
//! The values shown are the defaults. `--cap` is the environment's step limit per game (`max_steps`).
//! `--ruleset` defaults to the built-in doubles ruleset. `--picker` names the built-in player that makes
//! each seat's team preview picks (default `random`); `A,B` names one per seat.
//! The exit code is 1 when a count that must be 0 is not.

mod open_twin;

use env::ruleset::{GameType, Ruleset, DEFAULT_DOUBLES};
use env::teams::{read_file, TeamPool};
use open_twin::{run, text, Opts};
use players::doubles::NAMES;
use std::sync::Arc;
use std::time::Instant;

fn main() {
    let v: Vec<String> = std::env::args().collect();
    let get = |k: &str| v.iter().position(|a| a == k).and_then(|i| v.get(i + 1)).cloned();
    let games: usize = get("--games").map_or(3000, |x| x.parse().expect("--games"));
    let seed: u64 = get("--seed").map_or(1, |x| x.parse().expect("--seed"));
    let threads: usize = get("--threads").map_or(1, |x| x.parse().expect("--threads"));
    let cap: u32 = get("--cap").map_or(300, |x| x.parse().expect("--cap"));
    let teams = get("--teams").unwrap_or_else(|| "python/champions_gym/data/teams_doubles.json".into());
    let picker = get("--picker").unwrap_or_else(|| "random".into());
    let name = |p: &str| -> &'static str { NAMES.iter().copied().find(|n| *n == p).unwrap_or_else(|| panic!("--picker: no built-in doubles player {:?} ({})", p, NAMES.join(", "))) };
    let pickers = match picker.split_once(',') {
        Some((a, b)) => [name(a), name(b)],
        None => [name(&picker), name(&picker)],
    };
    let ruleset = get("--ruleset").unwrap_or_else(|| DEFAULT_DOUBLES.into());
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
    let pool = pool.at_least_two().unwrap_or_else(|e| panic!("{}", e));
    let o = Opts { games, seed, threads, max_steps: cap, pickers };
    let t0 = Instant::now();
    let r = run(&pool, &o);
    eprintln!("doubles_open_twin: {} threads, {:.1} s", threads, t0.elapsed().as_secs_f64());
    let title = format!("doubles_open_twin {} ruleset {} seed {} pickers {}/{} cap {}", teams, ruleset, seed, pickers[0], pickers[1], cap);
    print!("{}", text(&r, &title));
    let bad: Vec<String> = r.must_be_zero().iter().filter(|x| x.1 > 0).map(|(n, c)| format!("{} {}", n, c)).collect();
    if bad.is_empty() {
        println!("PASS");
    } else {
        println!("FAIL: {}", bad.join(", "));
        std::process::exit(1);
    }
}
