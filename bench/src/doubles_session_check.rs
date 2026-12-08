//! Checks of the doubles live session, by section. `contract`: the contract file against the message
//! parser, the reply validator and `live_spec()` (see `session_contract`). The other sections (`reader`,
//! `agree`, `refuse`, `picker`, `all`) are not built yet: the tool says so and exits 2.
//!
//! Usage: doubles_session_check --section contract [--file contracts/LIVE-DOUBLES.md] [--max-seconds 540]
//!        [--ruleset NAME|PATH]
//! Ids in `battle_start` are checked against the engine's tables, or against `--ruleset` when given.
//! Exit 0: a pass. Exit 1: a must-be-0 count is not 0 or a unit is below its minimum. Exit 2: a bad
//! argument, a section not built, or the run stopped at `--max-seconds` (not a pass).

mod session_contract;

use env::doubles::live::message::{Known, Tables};
use env::ruleset::{GameType, Ruleset};
use std::process::exit;
use std::time::Instant;

const SECTIONS_LATER: [&str; 5] = ["reader", "agree", "refuse", "picker", "all"];
const DEFAULT_SECONDS: f64 = 540.0;
const MAX_SECONDS: f64 = 600.0;

fn usage(why: &str) -> ! {
    eprintln!("doubles_session_check: {}", why);
    eprintln!("usage: doubles_session_check --section contract [--file PATH] [--max-seconds N (at most 600)] [--ruleset NAME|PATH]");
    exit(2)
}

fn main() {
    let t0 = Instant::now();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut section = None;
    let mut file = "contracts/LIVE-DOUBLES.md".to_string();
    let mut seconds = DEFAULT_SECONDS;
    let mut ruleset = None;
    let mut i = 0;
    while i < args.len() {
        let val = || args.get(i + 1).cloned().unwrap_or_else(|| usage(&format!("{} needs a value", args[i])));
        match args[i].as_str() {
            "--section" => section = Some(val()),
            "--file" => file = val(),
            "--max-seconds" => seconds = val().parse().unwrap_or_else(|_| usage("--max-seconds is not a number")),
            "--ruleset" => ruleset = Some(val()),
            a => usage(&format!("unknown argument {}", a)),
        }
        i += 2;
    }
    if !(seconds > 0.0 && seconds <= MAX_SECONDS) {
        usage("--max-seconds must be above 0 and at most 600");
    }
    let section = section.unwrap_or_else(|| usage("--section is required"));
    if SECTIONS_LATER.contains(&section.as_str()) {
        println!("section {} is not built yet", section);
        exit(2);
    }
    if section != "contract" {
        usage(&format!("unknown section {} (contract, {})", section, SECTIONS_LATER.join(", ")));
    }

    let rs = ruleset.as_deref().map(|r| {
        let r = Ruleset::load(r).unwrap_or_else(|e| usage(&e));
        r.require(GameType::Doubles).unwrap_or_else(|e| usage(&e));
        r
    });
    let known: &dyn Known = match &rs {
        Some(r) => r,
        None => &Tables,
    };
    // the file is named by its name only
    let shown = std::path::Path::new(&file).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let text = std::fs::read_to_string(&file).unwrap_or_else(|_| usage(&format!("cannot read the file {}", shown)));
    let r = session_contract::run(&text, known, t0, seconds);
    let against = if rs.is_some() { "the given ruleset" } else { "the engine's tables" };
    let title = format!("doubles_session_check section contract, file {}, ids against {}, max-seconds {}", shown, against, seconds);
    print!("{}", session_contract::text(&r, &title));
    println!("time {:.2} s", t0.elapsed().as_secs_f64());
    if let Some((done, next)) = r.stopped {
        println!("STOPPED after {} examples, next example index {}: not a pass", done, next);
        exit(2);
    }
    let f = r.failures();
    if f.is_empty() {
        println!("PASS");
    } else {
        println!("FAIL: {}", f.join(", "));
        exit(1);
    }
}
