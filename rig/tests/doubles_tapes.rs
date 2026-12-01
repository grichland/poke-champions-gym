//! The doubles tape sets replay identically (the counts below are the harness's measure of progress; raise them
//! as the engine improves, never lower them). The sets are unpacked by `python tools/rig/doubles_unpack.py`
//! into `target/doubles-<set>/`; a set that is not unpacked is reported and skipped.

use rig::doubles::{read_tape, replay_tape, tape_files};

/// (set, tapes identical, steps identical) when every tape of the set replays to its end.
const EXPECTED: [(&str, usize, usize); 5] = [
    ("tapes", 200, 2584),
    ("tapes-doubles-pool", 400, 7121),
    ("tapes-scenarios", 37, 64),
    ("heldout-a-ladder", 500, 7054),
    ("heldout-a-pool", 500, 8934),
];

#[test]
fn doubles_tape_sets_replay_identically() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("target");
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
        assert_eq!((t, s), (tapes, steps), "doubles-{}: tapes and steps identical; first differences {:?}", set, first);
    }
}
