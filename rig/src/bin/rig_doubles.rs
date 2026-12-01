//! `rig_doubles DIR [--limit N] [--quiet]`: replays doubles tapes (contract section 11, decompressed JSON
//! lines) on the engine with every event forced, and compares options, events and snapshots step by step.
//! Prints one `TAPE` line per tape (`OK` or the first step and field that differ), then a `SUMMARY` line and
//! the first-difference causes, most frequent first.

use rig::doubles::{first_diff, new_battle, options_json, snapshot, step};
use rig::json::Json;
use std::collections::BTreeMap;

struct Fail {
    step: String,
    key: String,
    detail: String,
    moves: Vec<String>,
}

/// A short cause key: the kind and the path with indices folded, or the tape error's kind, key and move.
fn path_key(kind: &str, path: &str) -> String {
    let mut out = String::new();
    let mut skip = false;
    for ch in path.chars() {
        if ch == '[' {
            out.push_str("[#]");
            skip = true;
        } else if ch == ']' {
            skip = false;
        } else if !skip {
            out.push(ch);
        }
    }
    format!("{}:{}", kind, out)
}

fn field(msg: &str, name: &str) -> Option<String> {
    let i = msg.find(&format!("{}:", name))?;
    let rest = &msg[i + name.len() + 1..];
    let end = rest.find(|c: char| c == ',' || c == '}' || c == ' ').unwrap_or(rest.len());
    Some(rest[..end].trim_matches('"').to_string())
}

fn error_key(msg: &str) -> String {
    let what = if msg.contains("missing event") {
        "missing"
    } else if msg.contains("unused event") {
        "unused"
    } else if msg.contains("does not match") {
        "mismatch"
    } else if msg.contains("impossible value") {
        "value"
    } else if msg.contains("does not fit") {
        "order"
    } else if msg.starts_with("tape:") {
        "tape"
    } else {
        let s: String = msg.chars().take(48).collect();
        return format!("error:{}", s);
    };
    // the engine's needed event (after "needed"), else the tape's
    let tail = msg.split("needed").nth(1).unwrap_or(msg);
    let key = field(tail, "key").or_else(|| field(msg, "key")).or_else(|| if msg.contains("shuffle") { Some("shuffle".into()) } else if msg.contains("insert") { Some("insert".into()) } else { None }).unwrap_or_default();
    let mv = field(tail, "move").or_else(|| field(tail, "effect")).or_else(|| field(tail, "what")).unwrap_or_default();
    format!("events:{} {} {}", what, key, mv)
}

fn moves_of(log: Option<&Json>) -> Vec<String> {
    let mut out = Vec::new();
    for l in log.and_then(Json::as_arr).into_iter().flatten() {
        let s = l.as_str().unwrap_or("");
        if let Some(rest) = s.strip_prefix("|move|") {
            if let Some(m) = rest.split('|').nth(1) {
                out.push(m.to_string());
            }
        }
    }
    out
}

fn run_tape(recs: &[Json]) -> (usize, usize, Option<Fail>) {
    let n_steps = recs.iter().filter(|r| r.get("type").and_then(Json::as_str) == Some("step")).count();
    let options_after = |i: usize| -> Option<&Json> { recs.get(i + 1).and_then(|r| r.get("options")) };
    let Some(first) = recs.first() else { return (0, 0, None) };
    let req = first.get("request").cloned().unwrap_or(Json::Null);
    let mut st = match new_battle(&req, first.get("events")) {
        Ok(s) => s,
        Err(e) => return (0, n_steps, Some(Fail { step: "new".into(), key: if e.starts_with("tape:") { error_key(&e) } else { format!("new:{}", e.chars().take(48).collect::<String>()) }, detail: e, moves: vec![] })),
    };
    let check = |st: &cg_engine::sim::State, i: usize, label: &str, moves: &[String]| -> Option<Fail> {
        if let Some(want) = recs[i].get("state") {
            if let Some((p, a, b)) = first_diff(&snapshot(st), want, "state") {
                if std::env::var("RIG_DUMP").is_ok() {
                    eprintln!("ENGINE {}", snapshot(st).to_string());
                    eprintln!("TAPE   {}", want.to_string());
                }
                return Some(Fail { step: label.into(), key: path_key("state", &p), detail: format!("{} engine={} tape={}", p, a, b), moves: moves.to_vec() });
            }
        }
        if let Some(want) = options_after(i) {
            if let Some((p, a, b)) = first_diff(&options_json(st), want, "options") {
                return Some(Fail { step: label.into(), key: path_key("options", &p), detail: format!("{} engine={} tape={}", p, a, b), moves: moves.to_vec() });
            }
        }
        None
    };
    if let Some(f) = check(&st, 0, "new", &[]) {
        return (0, n_steps, Some(f));
    }
    let mut ok = 0;
    for i in 1..recs.len() {
        let r = &recs[i];
        if r.get("type").and_then(Json::as_str) != Some("step") {
            continue;
        }
        let label = format!("{}", r.get("step").and_then(Json::as_i64).unwrap_or(i as i64 - 1));
        let moves = moves_of(r.get("log"));
        let choices = r.get("choices").cloned().unwrap_or_else(Json::obj);
        let events = r.get("events").cloned().unwrap_or(Json::Arr(vec![]));
        if let Err(e) = step(&mut st, &choices, &events) {
            let key = if e.starts_with("tape:") { error_key(&e) } else { format!("error:{}", e.chars().take(48).collect::<String>()) };
            return (ok, n_steps, Some(Fail { step: label, key, detail: e, moves }));
        }
        if let Some(f) = check(&st, i, &label, &moves) {
            return (ok, n_steps, Some(f));
        }
        ok += 1;
    }
    (ok, n_steps, None)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let Some(dir) = args.get(1) else {
        eprintln!("usage: rig_doubles DIR [--limit N] [--quiet]");
        std::process::exit(2);
    };
    let limit = args.iter().position(|a| a == "--limit").and_then(|i| args.get(i + 1)).and_then(|x| x.parse::<usize>().ok()).unwrap_or(usize::MAX);
    let quiet = args.iter().any(|a| a == "--quiet");
    let mut files: Vec<_> = std::fs::read_dir(dir).expect("tape dir").flatten().map(|e| e.path()).filter(|p| p.extension().map_or(false, |x| x == "jsonl")).collect();
    files.sort();
    files.truncate(limit);
    let (mut tapes_ok, mut steps_ok, mut steps_all) = (0, 0, 0);
    let mut causes: BTreeMap<String, usize> = BTreeMap::new();
    let mut by_move: BTreeMap<String, usize> = BTreeMap::new();
    for f in &files {
        let text = std::fs::read_to_string(f).expect("tape");
        let recs: Vec<Json> = text.lines().filter(|l| !l.trim().is_empty()).map(|l| Json::parse(l).expect("json")).collect();
        let name = f.file_stem().unwrap().to_string_lossy().to_string();
        let (ok, n, fail) = run_tape(&recs);
        steps_ok += ok;
        steps_all += n;
        match fail {
            None => {
                tapes_ok += 1;
                if !quiet {
                    println!("TAPE {} OK steps {}", name, n);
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
}
