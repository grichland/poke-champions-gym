//! Stepping on the worker pool gives exactly what one thread gives for the same seed: every game's State,
//! both Battles, pending decision, result, labels and observation, and the counters, whatever the thread
//! count, with and without the checks; the seeded random team preview included.

mod common;

use env::observe::ObsArrays;
use env::{BatchEnv, Counters, EnvConfig, TeamMode};
use obs::MASK;
use cg_engine::sim::outcome::Seeded;
use std::sync::Arc;

type Obs = ObsArrays;

/// The observation of every game through `observe_batch` (the pool when the env has one).
fn observe_all(env: &BatchEnv) -> Obs {
    let mut o = ObsArrays::new(env.len());
    env.observe_batch_with(o.batch(), env::ObsOptions { threads: env.threads(), damage: true }).unwrap();
    o
}

fn counts(c: &Counters) -> String {
    format!(
        "{} {} {} {} {} {} {} {:?} {:?} {:?} {:?} {} {} {} {} {} {} {} {:?} {:?} {} {} {:?}",
        c.asked,
        c.auto,
        c.refusals,
        c.battle_empty,
        c.refusal_fallbacks,
        c.checked,
        c.legal_equal,
        c.agree.counts,
        c.legal.counts,
        c.refused.counts,
        c.anomalies.counts,
        c.rebuilt,
        c.rebuild_equal,
        c.steps,
        c.rows,
        c.refused_trapped,
        c.errors,
        c.labels_checked,
        c.prior0.counts,
        c.truth.counts,
        c.hidden_games,
        c.hidden_steps,
        c.hidden.counts
    )
}

/// Plays `calls` act calls of random legal actions on `threads` workers; returns everything seen.
fn play(threads: usize, checks: bool, calls: usize) -> (Vec<String>, BatchEnv) {
    let pool = Arc::new(common::pool());
    let cfg = EnvConfig { games: 300, seed: 77, team_mode: TeamMode::AsGiven, max_steps: 1000, checks, keep_records: checks, auto_locked: true, replace_before_rows: true, pickers: [env::Picker::Random; 2] };
    let mut env = BatchEnv::new(pool, cfg);
    env.set_threads(threads);
    assert_eq!(env.threads(), threads);
    let mut rng = Seeded::new(5);
    let mut acts = vec![0u16; env.len()];
    let mut out = Vec::new();
    for call in 0..calls {
        let o = observe_all(&env);
        for g in 0..env.len() {
            let legal: Vec<u16> = (0..MASK).filter(|&a| o.mask[g * MASK + a] == 1).map(|a| a as u16).collect();
            acts[g] = legal[rng.below(legal.len() as u32) as usize];
        }
        if call % 50 == 0 {
            out.push(format!("{:?}", o));
        }
        env.act(&acts).unwrap();
        out.push(format!("{:?} {:?}", env.results(), env.labels()));
    }
    for g in 0..env.len() {
        out.push(format!("{:?} {:?} {:?} {:?}", env.slot(g).game.state, env.battle(g, 0), env.battle(g, 1), env.pending(g)));
    }
    out.push(counts(&env.counters));
    out.push(format!("{} {}", env.games_done, env.decisions));
    (out, env)
}

#[test]
fn threads_give_the_same_games() {
    let (one, e1) = play(1, false, 400);
    assert!(e1.games_done > 300, "games {}", e1.games_done);
    for t in [2, 8, 24] {
        let (many, _) = play(t, false, 400);
        assert_eq!(one.len(), many.len());
        for (i, (a, b)) in one.iter().zip(&many).enumerate() {
            assert!(a == b, "{} threads differ from one at entry {}", t, i);
        }
    }
}

#[test]
fn threads_give_the_same_checks() {
    let (one, e1) = play(1, true, 250);
    assert!(e1.counters.checked > 10_000 && e1.counters.hidden_games > 10, "{} {}", e1.counters.checked, e1.counters.hidden_games);
    let (many, _) = play(8, true, 250);
    for (i, (a, b)) in one.iter().zip(&many).enumerate() {
        assert!(a == b, "8 threads differ from one at entry {}", i);
    }
}
