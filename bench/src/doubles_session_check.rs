//! Checks of the doubles live session, one section per run.
//!
//! - `contract`: the contract file against the message parser, the reply validator and
//!   `live_spec()` (see `session_contract`). With `--replies`, every reply example of the file is
//!   compared with the session's reply to its case (see `session_replies`).
//! - `reader`: games read line by line through the online reader (see `session_reader`).
//! - `replay`: the games of a set played through the session core, with the true sheets as the
//!   board (see `session_replay`).
//! - `agree`: the session's reading and masks against the offline reading (see `session_agree`).
//! - `picker`: the team preview answers (see `session_picker`).
//! - `refuse`: the refusal loop and the trap memory on engine games (see `session_refuse`), and
//!   refusals whose orders cannot be read (see `session_unreadable`).
//! - `all` is not built: the tool says so and exits 2.
//!
//! Usage: doubles_session_check --section contract [--file contracts/LIVE-DOUBLES.md]
//!        [--max-seconds 540] [--ruleset NAME|PATH]
//!        doubles_session_check --section contract --replies [--file contracts/LIVE-DOUBLES.md]
//!        [--ruleset NAME|PATH]
//!        doubles_session_check --section agree --source set --set DIR [--first-game N] [--games M]
//!        [--threads N] [--max-seconds 540]
//!        doubles_session_check --section reader --source set --set DIR [--first-game N] [--games M]
//!        [--strip-colour] [--marker] [--threads N] [--max-seconds 540]
//!        doubles_session_check --section reader --source engine --teams FILE [--teams FILE]
//!        [--games N] [--first-game N] [--seed N] [--hp public|mixed|both] [--threads N]
//!        [--examples-file FILE]
//!        doubles_session_check --section replay --set DIR [--player random|first] [--offer]
//!        [--strip-colour] [--set-header] [--first-game N] [--games M] [--seed N] [--threads N]
//!        [--max-seconds 540]
//!        doubles_session_check --section picker [--teams FILE ...] [--set DIR] [--games N]
//!        [--first-game N] [--seed N] [--threads N] [--ruleset NAME|PATH] [--break a|b]
//!        [--max-seconds 540]
//!        doubles_session_check --section refuse --source engine --teams FILE [--teams FILE ...]
//!        [--games N] [--first-game N] [--seed N] [--threads N] [--ruleset NAME|PATH]
//!        [--break a|b|c] [--max-seconds 540]
//!
//! `--break` runs a deliberate break of the section, which must then fail. Ids in `battle_start`
//! are checked against the engine's tables, or against `--ruleset` when one is given.
//! `--max-seconds` is above 0 and at most 600 (default 540).
//!
//! Exit 0: a pass. Exit 1: a count that must be 0 is not 0, or a unit is below its minimum. Exit 2:
//! a bad argument, a section that is not built, or a run stopped at `--max-seconds` (not a pass).

mod session_contract;
mod session_reader;
mod session_replay;
mod session_replies;
mod session_agree;
mod session_picker;
mod session_refuse;
mod session_unreadable;

use env::doubles::live::message::{Known, Tables};
use env::ruleset::{GameType, Ruleset};
use std::process::exit;
use std::time::Instant;

/// Sections that are named but not built; asking for one exits with code 2.
const SECTIONS_LATER: [&str; 1] = ["all"];
/// Default of `--max-seconds`.
const DEFAULT_SECONDS: f64 = 540.0;
/// Largest `--max-seconds` accepted.
const MAX_SECONDS: f64 = 600.0;

/// Prints `why` and a usage line to stderr and exits with code 2.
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
    let mut rd = session_reader::Args { source: String::new(), set: None, teams: vec![], first: 0, games: None, seed: 1, threads: std::thread::available_parallelism().map_or(4, |n| n.get()), hp: "both".into(), strip: false, marker: false, examples_file: None };
    let (mut offer, mut player) = (false, "random".to_string());
    let mut header = false;
    let mut replies = false;
    let mut brk = None;
    let mut i = 0;
    while i < args.len() {
        let val = || args.get(i + 1).cloned().unwrap_or_else(|| usage(&format!("{} needs a value", args[i])));
        match args[i].as_str() {
            "--section" => section = Some(val()),
            "--file" => file = val(),
            "--max-seconds" => seconds = val().parse().unwrap_or_else(|_| usage("--max-seconds is not a number")),
            "--ruleset" => ruleset = Some(val()),
            "--source" => rd.source = val(),
            "--set" => rd.set = Some(val()),
            "--teams" => rd.teams.push(val()),
            "--first-game" => rd.first = val().parse().unwrap_or_else(|_| usage("--first-game is not a number")),
            "--games" => rd.games = Some(val().parse().unwrap_or_else(|_| usage("--games is not a number"))),
            "--seed" => rd.seed = val().parse().unwrap_or_else(|_| usage("--seed is not a number")),
            "--threads" => rd.threads = val().parse().unwrap_or_else(|_| usage("--threads is not a number")),
            "--hp" => rd.hp = val(),
            "--player" => player = val(),
            "--offer" => {
                offer = true;
                i += 1;
                continue;
            }
            "--examples-file" => rd.examples_file = Some(val()),
            "--break" => brk = Some(val()),
            "--replies" => {
                replies = true;
                i += 1;
                continue;
            }
            "--set-header" => {
                header = true;
                i += 1;
                continue;
            }
            "--strip-colour" | "--marker" => {
                rd.strip |= args[i] == "--strip-colour";
                rd.marker |= args[i] == "--marker";
                i += 1;
                continue;
            }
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
    if section == "reader" {
        exit(session_reader::run(&rd, t0, seconds));
    }
    if section == "replay" {
        if player != "random" && player != "first" {
            usage("--player takes random or first");
        }
        let a = session_replay::Args { set: rd.set.clone(), first: rd.first, games: rd.games, seed: rd.seed, threads: rd.threads, offer, strip: rd.strip, header, player, agree: false };
        exit(session_replay::run(&a, t0, seconds));
    }
    if section == "agree" {
        exit(session_agree::run(&rd, t0, seconds));
    }
    if section == "picker" {
        let a = session_picker::Args { teams: rd.teams.clone(), set: rd.set.clone(), games: rd.games.unwrap_or(session_picker::MIN_BATTLES), first: rd.first, seed: rd.seed, threads: rd.threads, ruleset: ruleset.clone(), brk: brk.clone() };
        exit(session_picker::run(&a, t0, seconds));
    }
    if section == "refuse" {
        if !(rd.source.is_empty() || rd.source == "engine") {
            usage("--section refuse takes --source engine");
        }
        let a = session_refuse::Args { teams: rd.teams.clone(), games: rd.games.unwrap_or(1_500), first: rd.first, seed: rd.seed, threads: rd.threads, ruleset: ruleset.clone(), brk: brk.clone() };
        exit(session_refuse::run(&a, t0, seconds));
    }
    if section != "contract" {
        usage(&format!("unknown section {} (contract, reader, replay, agree, picker, refuse, {})", section, SECTIONS_LATER.join(", ")));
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
    // Output names the contract file by its file name only, never by its path.
    let shown = std::path::Path::new(&file).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let text = std::fs::read_to_string(&file).unwrap_or_else(|_| usage(&format!("cannot read the file {}", shown)));
    if replies {
        exit(session_replies::main(&text, ruleset.as_deref(), &shown, t0, seconds));
    }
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
