//! The doubles `tower` player on `DoublesEnv`: every answer inside the mask, no damaging move aimed at the
//! ally (Pollen Puff on a hurt ally aside), the same actions for any thread count, and stronger than
//! `random` and `max_damage`.

use env::doubles::layout::{choice_action, decode, TurnAction};
use env::doubles::{DConfig, DKind, DSlot, DoublesEnv};
use env::teams::TeamPool;
use players::doubles::{tower, Decision};
use std::sync::Arc;

fn pool() -> Arc<TeamPool> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/rig/data/doubles/teams.json");
    Arc::new(TeamPool::from_file(path).expect("doubles teams"))
}

fn cfg(games: usize, seed: u64) -> DConfig {
    DConfig { games, seed, max_steps: 300, stop_on_unimplemented: true }
}

/// Tower's raw answer at a slot's pending decision (no fallback), as `builtin_action` asks it.
fn raw(s: &DSlot) -> u16 {
    let seat = s.pending.seat as usize;
    let partner = match (s.pending.kind, s.pending.pos) {
        (DKind::Turn, 1) => s.chosen[seat][0].map(|c| choice_action(&s.opts[seat].pos[0], c)),
        _ => None,
    };
    let d = Decision { kind: s.pending.kind, pos: s.pending.pos, mask: &s.mask, partner };
    tower::decide(&s.views[seat], &d).0
}

#[test]
fn tower_answers_inside_the_mask_and_never_hits_the_ally() {
    let mut env = DoublesEnv::new(pool(), cfg(128, 31));
    env.set_threads(4);
    let mut out = vec![0u16; env.len()];
    let mut raws = vec![0u16; env.len()];
    let (mut checked, mut at_ally) = (0u64, 0u64);
    for _ in 0..1500 {
        // seat 0 tower, seat 1 random
        env.players_actions(&["tower", "random"], |_, seat| seat as usize, 5, &mut out).unwrap();
        env.map_games(&mut raws, || (), |_, _, s| raw(s));
        for g in 0..env.len() {
            let s = env.slot(g);
            if s.pending.seat != 0 {
                continue;
            }
            let a = raws[g];
            assert!(s.mask[a as usize], "game {}: tower chose {} outside the mask", g, a);
            assert_eq!(a, out[g], "builtin_action differs from the raw answer");
            checked += 1;
            if s.pending.kind == DKind::Turn {
                if let Some(TurnAction::Move { slot, loc, .. }) = decode(a) {
                    let me = s.views[0].own_at(s.pending.pos as usize).unwrap();
                    let mv = s.views[0].sides[0].mons[me].moves[slot as usize];
                    let own = -(s.pending.pos as i8 + 1);
                    if loc < 0 && loc != own && !mv.is_none() && mv.data().category != cg_engine::sim::data::Category::Status {
                        assert_eq!(mv.data().id, "pollenpuff", "game {}: damaging {} at the ally", g, mv.data().id);
                        at_ally += 1;
                    }
                }
            }
        }
        env.act(&out).unwrap();
    }
    eprintln!("checked {} tower decisions, Pollen Puff on the ally {}", checked, at_ally);
    assert!(checked > 50_000);
    assert_eq!(env.counters.engine_errors, 0);
}

#[test]
fn tower_is_the_same_for_any_thread_count() {
    let run = |threads: usize| {
        let mut env = DoublesEnv::new(pool(), cfg(96, 8));
        env.set_threads(threads);
        let mut out = vec![0u16; env.len()];
        let mut trace = Vec::new();
        for _ in 0..400 {
            env.builtin_actions("tower", 3, &mut out).unwrap();
            trace.extend_from_slice(&out);
            env.act(&out).unwrap();
        }
        trace
    };
    assert!(run(1) == run(6));
}

/// Win rate of A over `games` games, A in seat 0 when slot index plus episode is even.
fn win_rate(a: &str, b: &str, games: u64, seed: u64) -> f64 {
    let mut env = DoublesEnv::new(pool(), cfg(256, seed));
    env.set_threads(8);
    let mut out = vec![0u16; env.len()];
    let (mut done, mut won) = (0u64, 0u64);
    while done < games {
        let ep: Vec<u64> = (0..env.len()).map(|g| env.slot(g).episode).collect();
        env.players_actions(&[a, b], |g, seat| (((g as u64 + ep[g]) % 2) as u8 != seat) as usize, seed, &mut out).unwrap();
        env.act(&out).unwrap();
        for (g, r) in env.results().iter().enumerate() {
            if r.done && done < games {
                done += 1;
                won += (r.winner == Some(((g as u64 + r.episode) % 2) as u8)) as u64;
            }
        }
    }
    won as f64 / games as f64
}

#[test]
fn tower_beats_random_and_max_damage() {
    let r = win_rate("tower", "random", 1000, 11);
    let m = win_rate("tower", "max_damage", 4000, 12);
    eprintln!("tower vs random {:.3}, vs max_damage {:.3}", r, m);
    assert!(r > 0.95, "{}", r);
    assert!(m > 0.53, "{}", m);
    let fired = tower::fired();
    for name in ["preview", "replace", "fake_out", "protect", "ko", "attack"] {
        assert!(fired.iter().any(|&(n, c)| n == name && c > 0), "{} never fired: {:?}", name, fired);
    }
}
