//! Gate check of the per-seat mode of `DoublesEnv` (the checks themselves are in `seat_check`).
//!
//! The tool plays random legal action pairs in a per-seat `DoublesEnv`. Every seat decision of every
//! step, asked or filled by the environment, is checked pair by pair against the engine's
//! `accepts_doubles`. Every game is compared with a replay on the bare engine and with a
//! per-position `DoublesEnv` of the same seed that is fed the same picks and actions: the state at
//! every decision, the rows of every call and the results must agree. The team pool is read under
//! `--ruleset` as `doubles_run` reads it. The counts are the same for any thread count.
//!
//! Usage: doubles_seat_check --games 2000 [--seed 1] [--threads 8] [--slots 256] [--cap 300]
//!        [--teams tools/rig/data/doubles/teams.json] [--ruleset regmd-doubles|PATH|none]
//!        [--picker random|max_damage|tower|A,B] [--keep-unimplemented]
//!
//! `--picker` names the built-in doubles player that answers team preview: one name for both seats,
//! or `A,B` for seat 0 and seat 1.
//!
//! Exit code 1 when a count that must be 0 is not 0, or when an environment stops.

mod seat_check;

use env::ruleset::{GameType, Ruleset, DEFAULT_DOUBLES};
use env::teams::{read_file, TeamPool};
use players::doubles::NAMES;
use seat_check::{run, Opts};
use std::sync::Arc;
use std::time::Instant;

fn main() {
    let v: Vec<String> = std::env::args().collect();
    let get = |k: &str| v.iter().position(|a| a == k).and_then(|i| v.get(i + 1)).cloned();
    let has = |k: &str| v.iter().any(|a| a == k);
    let games: usize = get("--games").map_or(2000, |x| x.parse().expect("--games"));
    let seed: u64 = get("--seed").map_or(1, |x| x.parse().expect("--seed"));
    let threads: usize = get("--threads").map_or(1, |x| x.parse().expect("--threads"));
    let slots: usize = get("--slots").map_or(games.min(256), |x| x.parse().expect("--slots"));
    let cap: u32 = get("--cap").map_or(300, |x| x.parse().expect("--cap"));
    let teams = get("--teams").unwrap_or_else(|| "tools/rig/data/doubles/teams.json".into());
    let picker = get("--picker").unwrap_or_else(|| "random".into());
    let name = |p: &str| -> &'static str { NAMES.iter().copied().find(|n| *n == p).unwrap_or_else(|| panic!("--picker: no built-in doubles player {:?} ({})", p, NAMES.join(", "))) };
    let pickers = match picker.split_once(',') {
        Some((a, b)) => [name(a), name(b)],
        None => [name(&picker), name(&picker)],
    };
    let rs = match get("--ruleset").unwrap_or_else(|| DEFAULT_DOUBLES.into()).as_str() {
        "none" => None,
        n => {
            let r = Ruleset::load(n).unwrap_or_else(|e| panic!("{}", e));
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
    let o = Opts { games, seed, threads, slots, max_steps: cap, stop_on_unimplemented: !has("--keep-unimplemented"), pickers };
    let t0 = Instant::now();
    let r = match run(pool, &o) {
        Ok(r) => r,
        Err(e) => {
            println!("doubles_seat_check: stopped: {}", e);
            std::process::exit(1);
        }
    };
    let k = &r.kinds;
    println!("doubles_seat_check {} seed {} pickers {}/{} slots {} threads {} cap {}: {:.1} s", teams, seed, pickers[0], pickers[1], slots, threads, cap, t0.elapsed().as_secs_f64());
    println!("games {} (asked {}, unasked {}), games compared {}", r.games, r.asked_games, r.unasked, r.compared);
    println!("seat decisions: turn {}, replace at end of turn {}, replace mid-turn {}; mid-turn steps with both seats asked {}", k.turn, k.replace_end, k.replace_mid, k.mid_both);
    println!(
        "decisions with: Revival Blessing {}, locked {}, recharging or forced {}, Struggle {}, Mega offered {}, Commander {}, hidden trap {}, hidden Imprison {}",
        k.revival, k.locked, k.recharge, k.struggle, k.mega, k.commander, k.hidden_trap, k.hidden_imprison
    );
    println!("asked seats {}, filled seats {}, steps {} (played without asking {})", k.asked, k.filled, k.steps, k.steps_unasked);
    println!("pairs checked {}, aliases {}, mask mismatches {} (must be 0)", k.pairs_checked, k.aliases, k.mismatches);
    println!("state mismatches {}, rows mismatches {}, result mismatches {} (must be 0)", r.state_mm, r.rows_mm, r.result_mm);
    println!("refusals {} (per-position env {}, per-seat env {}; must be 0), preview decisions seen {} (must be 0), actions outside the mask {} (must be 0)", r.refusals, r.refusals_per_position, r.refusals - r.refusals_per_position, r.preview_seen, r.outside);
    println!("engine problems: panic {}, unimplemented {}, engine error {} (the replay: {:?})", r.problems[0], r.problems[1], r.problems[2], r.replay_problems);
    for (m, n) in &r.problem_msgs {
        println!("  {:6} {}", n, m);
    }
    println!("per-seat env counters: asked {}, auto {}, steps {}", r.env_asked, r.env_auto, r.env_steps);
    for f in &r.first {
        println!("  first: {}", f);
    }
    let bad: Vec<String> = r.must_be_zero().iter().filter(|x| x.1 > 0).map(|(n, c)| format!("{} {}", n, c)).collect();
    if bad.is_empty() {
        println!("PASS");
    } else {
        println!("FAIL: {}", bad.join(", "));
        std::process::exit(1);
    }
}
