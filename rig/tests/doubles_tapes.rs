//! The doubles tape sets replay identically (the counts below are the harness's measure of progress; raise them
//! as the engine improves, never lower them). The sets are unpacked by `python tools/rig/doubles_unpack.py`
//! into `target/doubles-<set>/`; a set that is not unpacked is reported and skipped.

use rig::doubles::{read_tape, replay_tape, tape_files};

/// (set, tapes identical, steps identical) when every tape of the set replays to its end. Recorded under Reg M-D
/// (Showdown 8a85dddf9, 2 Dec 2026); a re-recording changes the step counts.
const EXPECTED: [(&str, usize, usize); 6] = [
    ("tapes", 200, 2590),
    ("tapes-doubles-pool", 400, 7070),
    ("tapes-scenarios", 37, 69),
    ("heldout-a-ladder", 500, 7040),
    ("heldout-a-pool", 500, 8889),
    ("tapes-regmd-pool", 500, 8033),
];

#[test]
fn doubles_tape_sets_replay_identically() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("target");
    let mut wrong = Vec::new();
    for (set, tapes, steps) in EXPECTED {
        let files = tape_files(&root.join(format!("doubles-{}", set)));
        if files.is_empty() {
            eprintln!("doubles-{}: not unpacked (python tools/rig/doubles_unpack.py), skipped", set);
            continue;
        }
        let (mut t, mut s) = (0, 0);
        let mut first = Vec::new();
        for f in &files {
            let r = replay_tape(&read_tape(f), false, false);
            s += r.ok;
            match r.fail {
                None => t += 1,
                Some(x) if first.len() < 5 => first.push(format!("{} step {}: {}", f.display(), x.step, x.key)),
                Some(_) => {}
            }
        }
        eprintln!("doubles-{}: {} of {} tapes identical, {} steps identical", set, t, files.len(), s);
        if (t, s) != (tapes, steps) {
            wrong.push(format!("doubles-{}: tapes and steps identical {:?}, expected {:?}; first differences {:?}", set, (t, s), (tapes, steps), first));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
