//! The tape checks on a small pinned set of unpacked tapes (`target/doubles-<set>/`, unpacked by
//! `python tools/rig/doubles_unpack.py`): every line parses, prints back, the writer's lines equal the tape's,
//! and the Follower's rows, views, decisions, choices and picks agree with the engine's replay. A tape that is
//! not unpacked is reported and skipped; with none present the test says so and passes.

use ingest::gates::run_tape;

/// (set, tapes): a few of each set, among them games with perish faints, Eject Button, drags, Commander,
/// Supreme Overlord, Shell Side Arm, Natural Cure, Mimicry, Revival Blessing, Regenerator and Zero to Hero on
/// a pivot, Encore before acting, Armor Tail, Future Sight and Dragon Darts.
const PINNED: [(&str, &[&str]); 6] = [
    ("tapes", &["battle-0000", "battle-0001", "battle-0002", "battle-0038"]),
    ("tapes-doubles-pool", &["battle-0000", "battle-0227", "battle-0296"]),
    ("tapes-scenarios", &["flower-veil-ally"]),
    (
        "heldout-a-ladder",
        &["battle-0004", "battle-0018", "battle-0037", "battle-0086", "battle-0146", "battle-0160", "battle-0244", "battle-0322"],
    ),
    ("heldout-a-pool", &["battle-0088", "battle-0162", "battle-0303", "battle-0382", "battle-0417", "battle-0449"]),
    (
        SECOND_POOL,
        &["battle-0031", "battle-0049", "battle-0052", "battle-0239", "battle-0304", "battle-0313", "battle-0406", "battle-0409", "battle-0465"],
    ),
];

/// The set of the second team pool's tapes: its folder is the one pool folder of tapes besides the doubles
/// pool's (`doubles-tapes-<name>-pool`), found on disk rather than named here.
const SECOND_POOL: &str = "the second pool";

/// The folder of a pinned set under `root`, when it is there.
fn folder(root: &std::path::Path, set: &str) -> Option<std::path::PathBuf> {
    if set != SECOND_POOL {
        return Some(root.join(format!("doubles-{}", set)));
    }
    let mut found: Vec<std::path::PathBuf> = std::fs::read_dir(root)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            let n = p.file_name().map_or(String::new(), |n| n.to_string_lossy().to_string());
            p.is_dir() && n.starts_with("doubles-tapes-") && n.ends_with("-pool") && n != "doubles-tapes-doubles-pool"
        })
        .collect();
    found.sort();
    (found.len() == 1).then(|| found.remove(0))
}

#[test]
fn pinned_tapes_pass_the_line_writer_and_follower_checks() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("target");
    let (mut read, mut missing) = (0, Vec::new());
    let mut wrong = Vec::new();
    for (set, names) in PINNED {
        for name in names {
            let path = folder(&root, set).map(|d| d.join(format!("{}.jsonl", name)));
            let Some(path) = path.filter(|p| p.exists()) else {
                missing.push(format!("{}: {}", set, name));
                continue;
            };
            read += 1;
            let c = run_tape(&path, 2);
            let f = &c.follow;
            let follower = f.unplaced + f.row_mismatches() + f.boost_stages_differ + f.views_differ + f.choice_outside() + f.choice_not_one();
            let follower = follower + f.structure_mismatches() + f.pick_mismatches();
            let bad = (c.parse_errors, c.print_diffs(), c.c_mismatches(), c.replay_errors, follower);
            if bad != (0, 0, 0, 0, 0) {
                let first: Vec<&String> = c.examples.values().flatten().take(2).collect();
                let what = "parse errors, print differences, mismatches, replay errors, follower mismatches";
                wrong.push(format!("{}: {}: {} {:?}\n{:?}", set, name, what, bad, first));
            }
        }
    }
    // written past the test harness's capture, so that a pass with nothing read is seen
    let say = |t: String| {
        use std::io::Write;
        let _ = writeln!(std::io::stderr(), "{}", t);
    };
    if !missing.is_empty() {
        say(format!("not unpacked (python tools/rig/doubles_unpack.py), skipped: {}", missing.join(", ")));
    }
    if read == 0 {
        say("NOTHING TO READ: none of the pinned tapes is unpacked; the tape checks were not run".into());
        return;
    }
    say(format!("tape checks on {} pinned tapes", read));
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
