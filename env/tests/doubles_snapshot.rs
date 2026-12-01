//! `DoublesEnv::save` / `fork` / `restore`: a snapshot restored with its own source plays on exactly as
//! the original game, at every decision kind (each seat's preview, a turn's left position, a turn's right
//! position after the left chose, a replace); a fork or a new seed gives legal, different continuations,
//! the same in any slot; what restore refuses.

use env::doubles::snapshot::DSlotSave;
use env::doubles::{DConfig, DKind, DSlot, DoublesEnv};
use env::teams::{mix, TeamPool};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

fn pool() -> Arc<TeamPool> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/rig/data/doubles/teams.json");
    Arc::new(TeamPool::from_file(path).expect("doubles teams"))
}

fn cfg(games: usize, seed: u64) -> DConfig {
    DConfig { games, seed, max_steps: 300, stop_on_unimplemented: true }
}

/// Seat 0 tower, seat 1 the other player; built-in draws seeded by slot and decision.
fn acts(env: &DoublesEnv, other: &str, out: &mut [u16]) {
    env.players_actions(&["tower", other], |_, seat| seat as usize, 77, out).unwrap();
}

/// Everything a slot shows of its game: State, both views, pending decision, mask, ids, step count.
fn fingerprint(s: &DSlot) -> u64 {
    let mut h = DefaultHasher::new();
    format!("{:?}|{:?}|{:?}|{:?}|{}|{}|{:?}|{:?}", s.state, s.views, s.pending, s.chosen, s.decision, s.steps, s.team_ids, s.in_preview).hash(&mut h);
    s.mask.hash(&mut h);
    h.finish()
}

/// The kind of decision a save is taken at: 0 preview seat 0, 1 preview seat 1, 2 turn left, 3 turn right
/// after the left chose, 4 replace.
fn kind_of(s: &DSlot) -> usize {
    let p = s.pending;
    match p.kind {
        DKind::Preview => p.seat as usize,
        DKind::Turn if p.pos == 0 => 2,
        DKind::Turn => {
            assert!(s.chosen[p.seat as usize][0].is_some(), "right position asked before the left chose");
            3
        }
        DKind::Replace => 4,
    }
}

/// One step of a trace: the action, the result and the slot after (a slot whose game ended has restarted
/// with a game of its own: left out).
fn step_hash(s: &DSlot, a: u16, r: &env::doubles::DResult) -> u64 {
    mix(mix(if r.done { 0 } else { fingerprint(s) }, a as u64), ((r.done as u64) << 40) | ((r.winner.map_or(9, |w| w as u64)) << 32) | ((r.turns as u64) << 8) | r.stop.code() as u64)
}

/// Saves one game per slot at the kind `g % 5` (after at least `g % 7` acts), then plays the source on and
/// returns each save with the trace of its game from the save to its end.
fn saves_and_traces(games: usize, seed: u64, other: &str) -> (Vec<Option<DSlotSave>>, Vec<Vec<u64>>, [u32; 5]) {
    let mut env = DoublesEnv::new(pool(), cfg(games, seed));
    env.set_threads(4);
    let mut out = vec![0u16; games];
    let mut saves: Vec<Option<DSlotSave>> = vec![None; games];
    let mut traces = vec![Vec::new(); games];
    let mut live = vec![false; games];
    let mut kinds = [0u32; 5];
    for call in 0..6000 {
        for g in 0..games {
            if saves[g].is_none() && call >= g % 7 && kind_of(env.slot(g)) == g % 5 {
                saves[g] = Some(env.save(g));
                live[g] = true;
                kinds[g % 5] += 1;
            }
        }
        if saves.iter().all(|s| s.is_some()) && !live.iter().any(|&x| x) {
            break;
        }
        acts(&env, other, &mut out);
        let before: Vec<u64> = (0..games).map(|g| if live[g] { fingerprint(env.slot(g)) } else { 0 }).collect();
        env.act(&out).unwrap();
        for g in 0..games {
            if live[g] {
                let r = env.results()[g];
                traces[g].push(mix(before[g], step_hash(env.slot(g), out[g], &r)));
                if r.done {
                    live[g] = false;
                }
            }
        }
    }
    (saves, traces, kinds)
}

/// Restores `saves[g]` into slot `slot_of(g)` of a new environment with `seed_of(g)` and plays every
/// restored game to its end with the same players; returns the traces by save.
fn replay(saves: &[Option<DSlotSave>], other: &str, env_seed: u64, slot_of: impl Fn(usize) -> usize, seed_of: impl Fn(usize) -> Option<u64>) -> Vec<Vec<u64>> {
    let n = saves.len();
    let mut env = DoublesEnv::new(pool(), cfg(n, env_seed));
    env.set_threads(3);
    let mut at = vec![usize::MAX; n];
    for (g, s) in saves.iter().enumerate() {
        let s = s.as_ref().unwrap();
        let h = slot_of(g);
        env.restore(h, s, seed_of(g)).unwrap();
        assert_eq!(env.pending(h), s.pending());
        at[h] = g;
    }
    let mut out = vec![0u16; n];
    let mut traces = vec![Vec::new(); n];
    let mut live = vec![true; n];
    for _ in 0..6000 {
        if !live.iter().any(|&x| x) {
            break;
        }
        acts(&env, other, &mut out);
        let before: Vec<u64> = (0..n).map(|h| fingerprint(env.slot(h))).collect();
        env.act(&out).unwrap();
        for h in 0..n {
            let g = at[h];
            if g != usize::MAX && live[g] {
                let r = env.results()[h];
                traces[g].push(mix(before[h], step_hash(env.slot(h), out[h], &r)));
                if r.done {
                    live[g] = false;
                }
            }
        }
    }
    assert!(live.iter().all(|&x| !x), "restored games still running");
    traces
}

#[test]
fn restore_then_play_equals_play_without_snapshot() {
    for (seed, other) in [(41u64, "random"), (42, "max_damage")] {
        let (saves, traces, kinds) = saves_and_traces(80, seed, other);
        eprintln!("saves by kind (preview 0, preview 1, turn left, turn right, replace): {:?}", kinds);
        assert!(kinds.iter().all(|&k| k == 16), "{:?}", kinds);
        // the same slot index, the save's own source, an environment with another seed
        let again = replay(&saves, other, seed + 1000, |g| g, |_| None);
        let mut steps = 0;
        for g in 0..saves.len() {
            assert!(!traces[g].is_empty());
            assert_eq!(traces[g], again[g], "save {} (kind {}) played on differently", g, g % 5);
            steps += traces[g].len();
        }
        eprintln!("{} saves, {} steps identical", saves.len(), steps);
    }
}

#[test]
fn new_seeds_give_legal_different_continuations_the_same_in_any_slot() {
    let (saves, _, _) = saves_and_traces(80, 43, "max_damage");
    let n = saves.len();
    // tower and max damage draw nothing: only the game's luck differs
    let a = replay(&saves, "max_damage", 1, |g| (g + 1) % n, |g| Some(5000 + g as u64));
    let b = replay(&saves, "max_damage", 2, |g| (g + 7) % n, |g| Some(5000 + g as u64));
    let c = replay(&saves, "max_damage", 3, |g| (g + 1) % n, |g| Some(9000 + g as u64));
    let forks: Vec<Option<DSlotSave>> = saves.iter().enumerate().map(|(g, s)| s.as_ref().map(|s| s.fork(9000 + g as u64))).collect();
    let f = replay(&forks, "max_damage", 4, |g| g, |_| None);
    let f2 = replay(&forks, "max_damage", 5, |g| (g + 3) % n, |_| None);
    let mut differ = 0;
    for g in 0..n {
        assert_eq!(a[g], b[g], "save {}: the same seed gave another game in another slot", g);
        assert_eq!(f[g], f2[g], "fork {}: another game in another slot", g);
        differ += (a[g] != c[g]) as usize;
    }
    eprintln!("{} of {} continuations differ under another seed", differ, n);
    assert!(differ * 2 > n, "{} of {}", differ, n);
}

#[test]
fn restore_refuses_what_it_cannot_do() {
    let (saves, _, _) = saves_and_traces(10, 44, "random");
    let s = saves[2].as_ref().unwrap();
    let mut env = DoublesEnv::new(pool(), cfg(4, 1));
    assert!(env.restore(9, s, None).is_err());
    env.restore(0, s, None).unwrap();
    assert!(env.restore(0, s, None).unwrap_err().contains("being played"));
    // preview with seat 0's picks given
    let mut out = vec![0u16; 4];
    env.builtin_actions("random", 1, &mut out).unwrap();
    env.act(&out).unwrap();
    assert!(env.slot(1).in_preview && env.slot(1).picks[0].is_some());
    assert!(env.restore(1, s, None).unwrap_err().contains("being played"));
    let mut other = DoublesEnv::new(pool(), DConfig { max_steps: 200, ..cfg(4, 1) });
    assert!(other.restore(0, s, None).unwrap_err().contains("other settings"));
    let mut p = TeamPool::from_file(concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/rig/data/doubles/teams.json")).unwrap();
    p.teams.swap(0, 1);
    let mut other = DoublesEnv::new(Arc::new(p), cfg(4, 1));
    assert!(other.restore(0, s, None).unwrap_err().contains("other teams"));
    // the same teams read again: accepted
    let mut same = DoublesEnv::new(pool(), cfg(4, 1));
    same.restore(3, s, Some(5)).unwrap();
}

#[test]
fn many_cycles_end_every_restored_game() {
    let (saves, _, _) = saves_and_traces(20, 45, "random");
    let mut env = DoublesEnv::new(pool(), cfg(32, 2));
    env.set_threads(4);
    let mut out = vec![0u16; 32];
    let (mut restored, mut ended) = (0u64, 0u64);
    let mut live = vec![false; 32];
    for g in 0..32 {
        env.restore(g, saves[g % 20].as_ref().unwrap(), Some(g as u64)).unwrap();
        live[g] = true;
        restored += 1;
    }
    while restored < 10_000 {
        env.builtin_actions("random", restored, &mut out).unwrap();
        env.act(&out).unwrap();
        for g in 0..32 {
            if env.results()[g].done {
                if live[g] {
                    ended += 1;
                }
                env.restore(g, saves[(restored % 20) as usize].as_ref().unwrap(), Some(restored)).unwrap();
                live[g] = true;
                restored += 1;
            }
        }
    }
    eprintln!("restored {}, ended {}, engine errors {}", restored, ended, env.counters.engine_errors);
    assert!(ended + 32 >= restored);
    assert_eq!(env.counters.engine_errors + env.counters.panics, 0);
}
