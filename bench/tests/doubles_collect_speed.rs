//! The collection speed tool (`doubles_collect_speed`) on tiny cells: its counts agree with each other, no
//! draw is illegal, and a run stopped after a fixed number of steps is repeatable.

use std::collections::BTreeMap;
use std::process::Command;

const TEAMS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../python/champions_gym/data/teams_doubles.json");

/// Runs the tool; its exit status and the `key=value` fields of its line.
fn run(args: &[&str]) -> (bool, BTreeMap<String, String>) {
    let out = Command::new(env!("CARGO_BIN_EXE_doubles_collect_speed"))
        .args(["--teams", TEAMS])
        .args(args)
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/.."))
        .output()
        .expect("the tool runs");
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let line = text.lines().find(|l| l.starts_with("tool=doubles_collect_speed")).unwrap_or_else(|| panic!("no result line: {}\n{}", text, String::from_utf8_lossy(&out.stderr)));
    let kv = line.split(' ').filter_map(|p| p.split_once('=')).map(|(k, v)| (k.to_string(), v.to_string())).collect();
    (out.status.success(), kv)
}

fn n(kv: &BTreeMap<String, String>, k: &str) -> u64 {
    kv.get(k).unwrap_or_else(|| panic!("no {}", k)).parse().unwrap_or_else(|_| panic!("{} is not a count", k))
}

#[test]
fn tiny_cell_counts_agree() {
    let (ok, kv) = run(&["--games-in-flight", "8", "--threads", "1", "--seconds", "0.2", "--warmup", "0"]);
    assert!(!kv.contains_key("error"), "{:?}", kv);
    let (steps, asked, seen) = (n(&kv, "steps"), n(&kv, "asked"), n(&kv, "seen"));
    assert!(steps > 0, "{:?}", kv);
    // the environment's asked counter equals the games that had a decision, summed over steps
    assert_eq!(asked, seen, "{:?}", kv);
    assert!(seen <= steps * 8, "{:?}", kv);
    // games read from results() equal the environment's count; its game counter adds the unasked ones
    assert_eq!(n(&kv, "games"), n(&kv, "games_counter"), "{:?}", kv);
    assert_eq!(n(&kv, "games_all"), n(&kv, "games") + n(&kv, "unasked"), "{:?}", kv);
    assert_eq!(n(&kv, "illegal"), 0, "{:?}", kv);
    assert_eq!(n(&kv, "refusals"), 0, "{:?}", kv);
    assert_eq!(n(&kv, "bytes_per_step"), 8 * 31_059, "{:?}", kv);
    assert_eq!(ok, n(&kv, "problems") == 0, "exit status follows problems and illegal draws: {:?}", kv);
}

#[test]
fn fixed_steps_repeat() {
    let args = ["--games-in-flight", "8", "--threads", "1", "--seed", "7", "--steps", "60", "--warmup-steps", "5"];
    let (a, b) = (run(&args).1, run(&args).1);
    let counts = ["steps", "games", "games_counter", "games_all", "asked", "seen", "turns_mean", "truncated", "unasked", "problems", "illegal"];
    for k in counts {
        assert_eq!(a.get(k), b.get(k), "{}: {:?} / {:?}", k, a, b);
    }
    assert_eq!(n(&a, "steps"), 60);
    assert_eq!(n(&a, "asked"), n(&a, "seen"));
    assert!(n(&a, "games") > 0, "60 steps of 8 games finish some: {:?}", a);
}
