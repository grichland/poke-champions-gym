//! `BatchEnv::map_some_games`: for any subset, order and thread count, the listed games get what
//! `map_games` gives them, and only they are visited.

use env::builtin::{by_name, choose, slot_truth};
use env::teams::{mix, TeamPool};
use env::{BatchEnv, EnvConfig, RequestKind};
use players::{Player, Rng};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

fn action(p: &mut dyn Player, g: usize, s: &env::batch::Slot, seed: u64) -> i32 {
    let seat = s.pending.seat as usize;
    let b = &s.seats.builders[seat].battle;
    let mut rng = Rng::new(mix(mix(seed, g as u64), s.decision));
    match s.pending.kind {
        RequestKind::Preview => env::batch::preview_action(p.teampreview(b, &mut rng)).map_or(-2, |a| a as i32),
        k => {
            let rk = if k == RequestKind::Replace { battle::ReqKind::Replace } else { battle::ReqKind::Turn };
            choose(p, b, slot_truth(s, seat), rk, &mut rng) as i32
        }
    }
}

#[test]
fn subsets_match_the_full_map() {
    let pool = Arc::new(TeamPool::open(&format!("{}/../tools/rig/data/teams.json", env!("CARGO_MANIFEST_DIR"))).expect("pool"));
    let n = 64;
    let mut envs: Vec<BatchEnv> = [1usize, 4]
        .iter()
        .map(|&t| {
            let mut e = BatchEnv::new(pool.clone(), EnvConfig { games: n, seed: 91, ..EnvConfig::default() });
            e.set_threads(t);
            e
        })
        .collect();
    let mut r = Rng::new(5);
    for step in 0..25 {
        let name = ["tower", "pilot_stall@endgame=0", "max_damage@sets=pool"][step % 3];
        let mk = || by_name(name).unwrap();
        let mut full = vec![0i32; n];
        envs[0].map_games(&mut full, mk, |p, g, s| action(p.as_mut(), g, s, 3));
        for e in &envs {
            for size in [0usize, 1, 7, n / 2, n] {
                let mut games: Vec<usize> = (0..n).collect();
                for i in (1..n).rev() {
                    games.swap(i, (r.next_u64() % (i as u64 + 1)) as usize);
                }
                games.truncate(size);
                let visits = AtomicUsize::new(0);
                let mut got = vec![0i32; size];
                e.map_some_games(&games, &mut got, mk, |p, g, s| {
                    visits.fetch_add(1, Ordering::Relaxed);
                    action(p.as_mut(), g, s, 3)
                });
                assert_eq!(visits.load(Ordering::Relaxed), size);
                for (i, &g) in games.iter().enumerate() {
                    assert_eq!(got[i], full[g], "{} step {} game {}", name, step, g);
                }
            }
        }
        let mut lg = Vec::new();
        let acts: Vec<u16> = (0..n)
            .map(|g| {
                envs[0].legal_actions(g, &mut lg);
                let a = full[g] as u16;
                if envs[0].pending(g).kind == RequestKind::Preview || lg.contains(&a) {
                    a
                } else {
                    lg[0]
                }
            })
            .collect();
        for e in &mut envs {
            e.act(&acts).unwrap();
        }
    }
}
