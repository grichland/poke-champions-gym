//! `rig_doubles DIR [--limit N] [--quiet] [--rows FILE] [--expect TAPES STEPS]`: replays doubles tapes (contract
//! section 11, decompressed JSON lines) on the engine with every event forced, and compares options, events
//! and snapshots step by step. Prints one `TAPE` line per tape (`OK` or the first step and field that differ),
//! then a `SUMMARY` line and the first-difference causes, most frequent first.
//!
//! `--rows FILE` writes the engine's battle-log rows of every identical step as JSON lines (`tape`, `step`,
//! `rows`) for `rig/rows_doubles.py`. `--expect` exits with 1 unless the identical tapes and steps are exactly
//! these counts. `RIG_DUMP=1` prints the first differing snapshots of engine and tape to stderr.

use rig::doubles::{read_tape, replay_tape, tape_files};
use rig::json::Json;
use std::collections::BTreeMap;
use std::io::Write;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let Some(dir) = args.get(1) else {
        eprintln!("usage: rig_doubles DIR [--limit N] [--quiet] [--rows FILE] [--expect TAPES STEPS]");
        std::process::exit(2);
    };
    let opt = |name: &str, k: usize| args.iter().position(|a| a == name).and_then(|i| args.get(i + k)).cloned();
    let limit = opt("--limit", 1).and_then(|x| x.parse::<usize>().ok()).unwrap_or(usize::MAX);
    let quiet = args.iter().any(|a| a == "--quiet");
    let rows_path = opt("--rows", 1);
    let expect = opt("--expect", 1).zip(opt("--expect", 2)).map(|(a, b)| (a.parse::<usize>().unwrap_or(0), b.parse::<usize>().unwrap_or(0)));
    let dump = std::env::var("RIG_DUMP").is_ok();
    let mut files = tape_files(std::path::Path::new(dir));
    files.truncate(limit);
    let mut rows_out = rows_path.map(|p| std::io::BufWriter::new(std::fs::File::create(p).expect("rows file")));
    let (mut tapes_ok, mut steps_ok, mut steps_all) = (0, 0, 0);
    let mut causes: BTreeMap<String, usize> = BTreeMap::new();
    let mut by_move: BTreeMap<String, usize> = BTreeMap::new();
    for f in &files {
        let recs = read_tape(f);
        let name = f.file_stem().unwrap().to_string_lossy().to_string();
        let r = replay_tape(&recs, rows_out.is_some(), dump);
        steps_ok += r.ok;
        steps_all += r.steps;
        if let Some(w) = rows_out.as_mut() {
            for (step, rows) in &r.rows {
                let mut o = Json::obj();
                o.set("tape", name.as_str());
                o.set("step", step.as_str());
                o.set("rows", rows.clone());
                writeln!(w, "{}", o.to_string()).expect("rows file");
            }
        }
        match r.fail {
            None => {
                tapes_ok += 1;
                if !quiet {
                    println!("TAPE {} OK steps {}", name, r.steps);
                }
            }
            Some(x) => {
                *causes.entry(x.key.clone()).or_default() += 1;
                for m in &x.moves {
                    *by_move.entry(m.clone()).or_default() += 1;
                }
                if !quiet {
                    println!("TAPE {} DIFF step {} key [{}] {} | moves {:?}", name, x.step, x.key, x.detail, x.moves);
                }
            }
        }
    }
    println!("SUMMARY tapes identical {}/{}, steps identical {}/{}", tapes_ok, files.len(), steps_ok, steps_all);
    let mut c: Vec<_> = causes.into_iter().collect();
    c.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    println!("CAUSES (first difference per tape)");
    for (k, n) in c {
        println!("CAUSE {:4} {}", n, k);
    }
    let mut m: Vec<_> = by_move.into_iter().collect();
    m.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    println!("MOVES in the first differing step");
    for (k, n) in m.iter().take(25) {
        println!("MOVE {:4} {}", n, k);
    }
    if let Some((t, s)) = expect {
        if (tapes_ok, steps_ok) != (t, s) {
            println!("EXPECT failed: wanted {} tapes and {} steps identical", t, s);
            std::process::exit(1);
        }
    }
}
