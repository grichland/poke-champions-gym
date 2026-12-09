//! The exit status of `doubles_expand_check`: a small run passes; a run that expands nothing fails.

use std::process::Command;

/// Runs the tool from the repository root; its exit status and printed report.
fn run(args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_doubles_expand_check"))
        .args(args)
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/.."))
        .output()
        .expect("the tool runs");
    let text = format!("{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    (out.status.success(), text)
}

#[test]
fn a_small_run_passes() {
    let (ok, text) = run(&["--games", "24", "--every", "1", "--seed", "4"]);
    assert!(ok && text.contains("\nPASS"), "{}", text);
}

#[test]
fn a_run_that_expands_nothing_fails() {
    let (ok, text) = run(&["--games", "16", "--every", "100000", "--seed", "4"]);
    assert!(!ok, "{}", text);
    assert!(text.contains("FAIL") && text.contains("no cell made"), "{}", text);
}
