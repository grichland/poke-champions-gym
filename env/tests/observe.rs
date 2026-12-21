//! `observe_batch`: each game's entry equals `obs::observe` of its pending seat's Battle, threads change
//! nothing, the mask equals `legal_actions` (14 wide, 11..14 never set), no game shows a preview with the
//! default pickers, and a manual picker's game waits at preview until `pick`.

mod common;

use battle::{legal, ReqKind};
use env::observe::{kind_code, ObsArrays, ObsOptions, KIND_PREVIEW, ROWS_LEN, ROW_IDS_LEN};
use env::{BatchEnv, EnvConfig, Picker, RequestKind, TeamMode};
use obs::{ObsBuffers, FIELD, LAST, LAST_IDS, MASK, OPP_ACTIONS, PREVIEW};
use cg_engine::sim::outcome::Seeded;
use std::sync::Arc;

/// Arrays for `n` games filled with junk, so every element must be written.
fn dirty(n: usize) -> ObsArrays {
    let mut a = ObsArrays::new(n);
    a.rows.fill(7.0);
    a.row_ids.fill(7);
    a.field.fill(7.0);
    a.last.fill(7.0);
    a.last_ids.fill(7);
    a.mask.fill(7);
    a.opp_prior.fill(7.0);
    a.opp_preview.fill(7);
    a.opp_preview_seen.fill(7);
    a.seat.fill(7);
    a.kind.fill(7);
    a.decision.fill(7);
    a.set_fallbacks.fill(7);
    a
}

#[test]
fn batch_entries_equal_single_observations() {
    let pool = Arc::new(common::pool());
    let n = 24;
    let cfg = EnvConfig { games: n, seed: 5, team_mode: TeamMode::Stage3, max_steps: 1000, ..Default::default() };
    let mut env = BatchEnv::new(pool, cfg);
    let mut rng = Seeded::new(1);
    let mut legal_v = Vec::new();
    let mut one = Box::new(ObsBuffers::default());
    let (mut turns, mut same_as_battle) = (0, 0);
    for step in 0..600 {
        let mut a = dirty(n);
        env.observe_batch(a.batch()).unwrap();
        if step % 50 == 0 {
            let mut t = dirty(n);
            env.observe_batch_with(t.batch(), ObsOptions { threads: 5, damage: true }).unwrap();
            assert_eq!(a, t, "threads changed the tensors");
        }
        for g in 0..n {
            let p = env.pending(g);
            assert_ne!(p.kind, RequestKind::Preview, "random pickers leave no game at preview");
            assert_eq!((a.seat[g], a.kind[g]), (p.seat, kind_code(p.kind)));
            assert_eq!(a.set_fallbacks[g], 0);
            let b = env.battle(g, p.seat as usize);
            let rk = if p.kind == RequestKind::Replace { ReqKind::Replace } else { ReqKind::Turn };
            obs::observe(b, rk, &mut one);
            assert_eq!(&a.rows[g * ROWS_LEN..(g + 1) * ROWS_LEN], one.rows.as_flattened());
            assert_eq!(&a.row_ids[g * ROW_IDS_LEN..(g + 1) * ROW_IDS_LEN], one.row_ids.as_flattened());
            assert_eq!(&a.field[g * FIELD..(g + 1) * FIELD], &one.field[..]);
            assert_eq!(&a.last[g * LAST..(g + 1) * LAST], &one.last[..]);
            assert_eq!(&a.last_ids[g * LAST_IDS..(g + 1) * LAST_IDS], &one.last_ids[..]);
            assert_eq!(&a.opp_prior[g * OPP_ACTIONS..(g + 1) * OPP_ACTIONS], &one.opp_prior[..]);
            assert_eq!(&a.opp_preview[g * PREVIEW..(g + 1) * PREVIEW], &one.opp_preview[..]);
            assert_eq!(&a.opp_preview_seen[g * PREVIEW..(g + 1) * PREVIEW], &one.opp_preview_seen[..]);
            let m = &a.mask[g * MASK..(g + 1) * MASK];
            env.legal_actions(g, &mut legal_v);
            for x in 0..MASK {
                assert_eq!(m[x] == 1, legal_v.contains(&(x as u16)), "game {} action {}", g, x);
                assert!(m[x] <= 1);
            }
            assert!(m[11..].iter().all(|&x| x == 0));
            turns += 1;
            // the Battle's own legal set, except where the environment fell back to the State's
            same_as_battle += (m[..11].iter().map(|&x| x == 1).collect::<Vec<_>>() == legal(b, rk).mask.to_vec()) as usize;
        }
        let acts: Vec<u16> = (0..n)
            .map(|g| {
                env.legal_actions(g, &mut legal_v);
                legal_v[rng.below(legal_v.len() as u32) as usize]
            })
            .collect();
        env.act(&acts).unwrap();
    }
    assert!(turns > 10_000, "turns {}", turns);
    assert!(same_as_battle * 1000 >= turns * 995, "mask equal to the Battle's legal set in {} of {}", same_as_battle, turns);
}

#[test]
fn manual_pickers_wait_at_preview() {
    let pool = Arc::new(common::pool());
    let n = 6;
    let cfg = EnvConfig { games: n, seed: 9, pickers: [Picker::Random, Picker::Manual], ..Default::default() };
    let mut env = BatchEnv::new(pool, cfg);
    // seat 0 picked at random, seat 1 waits
    assert_eq!(env.previews(), (0..n).map(|g| (g, 1u8)).collect::<Vec<_>>());
    let mut a = dirty(n);
    env.observe_batch(a.batch()).unwrap();
    for g in 0..n {
        assert_eq!((a.kind[g], a.seat[g]), (KIND_PREVIEW, 1));
        assert!(a.mask[g * MASK..(g + 1) * MASK].iter().all(|&x| x == 0));
        assert!(env.slot(g).picks[0].is_some() && env.slot(g).picks[1].is_none());
    }
    // a game not at preview, picks not distinct, a game twice: refused, nothing moves
    assert!(env.pick(&[0, 1], &[[0, 1, 2], [3, 3, 4]]).is_err());
    assert!(env.pick(&[0, 0], &[[0, 1, 2], [0, 1, 2]]).is_err());
    assert_eq!(env.previews().len(), n);
    env.pick(&[2, 4], &[[5, 0, 1], [1, 2, 3]]).unwrap();
    assert_eq!(env.previews(), vec![(0, 1), (1, 1), (3, 1), (5, 1)]);
    for g in [2, 4] {
        assert_ne!(env.pending(g).kind, RequestKind::Preview);
        assert_eq!(env.slot(g).game.state.turn, 1);
    }
    assert_eq!(env.slot(2).picks[1], Some([5, 0, 1]));
    assert!(env.pick(&[2], &[[0, 1, 2]]).is_err());
    let rest: Vec<usize> = env.previews().iter().map(|x| x.0).collect();
    env.pick(&rest, &vec![[0, 1, 2]; rest.len()]).unwrap();
    assert!(env.previews().is_empty());
}

#[test]
fn random_picks_do_not_depend_on_threads() {
    let pool = Arc::new(common::pool());
    let cfg = EnvConfig { games: 64, seed: 3, max_steps: 60, ..Default::default() };
    let mut envs = [BatchEnv::new(pool.clone(), cfg), BatchEnv::new(pool, cfg)];
    envs[1].set_threads(4);
    let mut legal_v = Vec::new();
    for _ in 0..300 {
        let picks: Vec<_> = (0..64).map(|g| envs[0].slot(g).picks).collect();
        assert_eq!(picks, (0..64).map(|g| envs[1].slot(g).picks).collect::<Vec<_>>());
        let acts: Vec<u16> = (0..64)
            .map(|g| {
                envs[0].legal_actions(g, &mut legal_v);
                legal_v[g % legal_v.len()]
            })
            .collect();
        for e in &mut envs {
            e.act(&acts).unwrap();
        }
    }
    assert!(envs[0].games_done > 64);
}

#[test]
fn wrong_lengths_are_refused() {
    let pool = Arc::new(common::pool());
    let cfg = EnvConfig { games: 4, ..Default::default() };
    let env = BatchEnv::new(pool, cfg);
    let mut a = ObsArrays::new(3);
    assert!(env.observe_batch(a.batch()).is_err());
    let mut a = ObsArrays::new(4);
    a.field.pop();
    assert!(env.observe_batch(a.batch()).is_err());
    let mut a = ObsArrays::new(4);
    a.opp_preview.pop();
    assert!(env.observe_batch(a.batch()).is_err());
}
