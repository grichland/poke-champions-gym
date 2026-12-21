//! The normal views of a fixed per-position run: a hash of the Debug text of both seats' views after every
//! act. Fields the open view adds are left out of the text, and each must hold its default in a normal view.
//! The hash is only printed, not asserted: the gate compares the printed value between two trees.

use env::doubles::{DConfig, DoublesEnv};
use env::teams::TeamPool;
use std::sync::Arc;

/// Fields only an open view writes.
const OPEN_ONLY: [&str; 7] = ["open", "first_turn", "protect_run", "kept_loc", "can_mega", "nature", "evs"];

fn fnv(h: &mut u64, s: &str) {
    for b in s.bytes() {
        *h ^= b as u64;
        *h = h.wrapping_mul(0x100000001b3);
    }
}

/// `text` without the `, name: value` entries of the open-only fields; panics on a value that is not a
/// default.
fn without_open(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    'outer: while i < b.len() {
        if b[i] == b',' {
            for name in OPEN_ONLY {
                let key = format!(", {name}: ");
                if text[i..].starts_with(&key) {
                    let start = i + key.len();
                    let mut j = start;
                    let mut depth = 0i32;
                    while j < b.len() {
                        match b[j] {
                            b'[' | b'{' | b'(' => depth += 1,
                            b']' | b'}' | b')' if depth == 0 => break,
                            b']' | b'}' | b')' => depth -= 1,
                            b',' if depth == 0 => break,
                            _ => {}
                        }
                        j += 1;
                    }
                    let v = text[start..j].trim_end();
                    let default = v == "false" || v == "0" || v == "None" || (v.starts_with('[') && v[1..v.len() - 1].split(", ").all(|x| x == "0"));
                    assert!(default, "{name} is {v} in a normal view");
                    i = start + v.len();
                    continue 'outer;
                }
            }
        }
        out.push(b[i] as char);
        i += 1;
    }
    out
}

#[test]
fn normal_views_of_a_fixed_run() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/rig/data/doubles/teams.json");
    let pool = Arc::new(TeamPool::from_file(path).expect("doubles teams"));
    let games = 48;
    let mut env = DoublesEnv::new(pool, DConfig { games, seed: 0x0135_2957, max_steps: 300, stop_on_unimplemented: true });
    env.set_threads(4);
    let mut out = vec![0u16; games];
    let mut h = 0xcbf29ce484222325u64;
    for _ in 0..500 {
        env.players_actions(&["tower", "max_damage"], |_, seat| seat as usize, 5, &mut out).unwrap();
        env.act(&out).unwrap();
        for g in 0..games {
            fnv(&mut h, &without_open(&format!("{:?}", env.slot(g).views)));
        }
    }
    println!("views hash {h:016x}");
}
