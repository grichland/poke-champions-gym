//! Section AGREE: the session's reading of a game against the offline reading of the same game, for every unit
//! read (a game and one seat) of a set, with the true sheets as the board.
//!
//! It runs, on the same games and in one time cap:
//! - the reader's own comparison (`session_reader`, the clean-set run): the online record against the offline
//!   record, the States both make with the true sheets by every path (the look-ahead classes counted by path and
//!   class, everything else a failure), and their side's mirror against the offline picks rule;
//! - the games played through the session core (`session_replay`) with no offer, then with the offer built from
//!   the offline State: at each request the mask handed to the player against the pair mask of the offline
//!   State's offered options, every differing pair a failure (so no cause is split out), in mirrored and
//!   unmirrored units alike (mask, orders and the pair they map to).
//!
//! The history check (the last entry of the guessed versions' replay against the online record) needs the
//! versions and is printed as waiting for them. The run passes when every part passes.

use crate::session_reader::{self, Args};
use crate::session_replay;
use std::time::Instant;

pub fn run(rd: &Args, t0: Instant, seconds: f64) -> i32 {
    if rd.source != "set" {
        eprintln!("doubles_session_check: section agree takes --source set");
        return 2;
    }
    if rd.strip || rd.marker {
        eprintln!("doubles_session_check: section agree takes no --strip-colour or --marker");
        return 2;
    }
    println!("AGREE part 1 of 3: records, States and their mirror (the reader's comparison)");
    let a = session_reader::run(rd, t0, seconds);
    let mut codes = vec![("records, States and their mirror", a)];
    for (i, offer) in [(2, false), (3, true)] {
        println!("AGREE part {} of 3: masks through the session, {}", i, if offer { "the offer built from the offline State" } else { "no offer" });
        let ra = session_replay::Args { set: rd.set.clone(), first: rd.first, games: rd.games, seed: rd.seed, threads: rd.threads, offer, strip: false, header: false, player: "random".into(), agree: true };
        codes.push((if offer { "masks with the offer" } else { "masks with no offer" }, session_replay::run(&ra, t0, seconds)));
    }
    println!("AGREE the history of the guessed versions against the online record: waits for the versions");
    for (k, c) in &codes {
        println!("AGREE {}: {}", k, match c {
            0 => "pass",
            1 => "fail",
            _ => "stopped or not run (not a pass)",
        });
    }
    let worst = codes.iter().map(|x| x.1).max().unwrap_or(2);
    // a stopped part makes the run stopped; else any failure fails it
    let code = if codes.iter().any(|x| x.1 == 2) { 2 } else { worst };
    println!("{}", match code {
        0 => "AGREE PASS",
        1 => "AGREE FAIL",
        _ => "AGREE STOPPED: not a pass",
    });
    code
}
