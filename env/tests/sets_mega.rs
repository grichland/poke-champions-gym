//! The usage-build fill the pilots read (`env::sets::from_pool`): a Mega form's own ability, shown since it
//! Mega Evolved (the Battle keeps it as `base_ability`), is not evidence about the ability it was brought
//! with, so it never drops the species' common build. Counted against the rule that compared it, on a fixed
//! pool (Dragonite with Inner Focus and Dragoninite: Mega Dragonite shows Multiscale) and on the shipped one.

mod common;

use battle::{Battle, ItemState, ReqKind};
use env::sets::{from_pool, usage_for, Usage};
use env::{BatchEnv, EnvConfig, RequestKind, TeamMode, TeamPool};
use players::{by_name, Rng};
use std::sync::Arc;

#[derive(Default, Debug)]
struct Count {
    /// decisions seen
    calls: u64,
    /// opposing rows in a Mega form whose item agrees with the species' common build
    mega_rows: u64,
    /// of those, the ones the old rule (any shown ability against the build's) dropped
    old_dropped: u64,
    /// decisions where the old rule's fill differs from the fill now
    calls_changed: u64,
    /// Mega rows the fill now leaves without the build (must stay 0)
    dropped_now: u64,
}

fn check(b: &Battle, u: &Usage, t: &mut Count) {
    t.calls += 1;
    let v = from_pool(b, u);
    let mut changed = false;
    for j in 0..6 {
        let m = &b.sides[1].team[j];
        let (Some(f), Some(sp)) = (m.form, m.species.or(m.preview)) else { continue };
        if !f.data().is_mega {
            continue;
        }
        let Some(bd) = u.get(sp).and_then(|su| su.build) else { continue };
        let item_ok = match m.item {
            ItemState::Unknown => true,
            ItemState::Held(i) | ItemState::Gone(Some(i)) => i == bd.item,
            ItemState::Gone(None) => bd.item.0 == 0,
        };
        if !item_ok {
            continue;
        }
        t.mega_rows += 1;
        let old_ok = m.base_ability.or(m.ability).map_or(true, |a| a == bd.ability);
        t.old_dropped += !old_ok as u64;
        changed |= !old_ok;
        t.dropped_now += v.build[j].is_none() as u64;
    }
    t.calls_changed += changed as u64;
}

fn run(pool: TeamPool, games: u64, seed: u64) -> Count {
    let mut t = Count::default();
    let u = usage_for(&pool.teams);
    let cfg = EnvConfig { games: 16, seed, team_mode: TeamMode::AsGiven, max_steps: 300, checks: false, keep_records: false, auto_locked: true, replace_before_rows: true, pickers: [env::Picker::Random; 2] };
    let mut env = BatchEnv::new(Arc::new(pool), cfg);
    let mut ps: Vec<[Box<dyn players::Player>; 2]> = (0..16).map(|_| [by_name("tower").unwrap(), by_name("max_damage").unwrap()]).collect();
    let mut rng = Rng::new(seed);
    let mut legal = Vec::new();
    while env.games_done < games {
        let mut acts = vec![0u16; 16];
        for g in 0..16 {
            let p = env.pending(g);
            let seat = p.seat as usize;
            let b = env.battle(g, seat);
            check(b, &u, &mut t);
            let rk = if p.kind == RequestKind::Replace { ReqKind::Replace } else { ReqKind::Turn };
            let a = ps[g][seat].choose_move(b, rk, &mut rng) as u16;
            env.legal_actions(g, &mut legal);
            acts[g] = if legal.contains(&a) { a } else { legal[0] };
        }
        env.act(&acts).unwrap();
    }
    t
}

#[test]
fn a_megas_shown_ability_keeps_the_common_build() {
    let fixed = TeamPool::from_file(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/mega_ability.json")).expect("pool");
    let u = usage_for(&fixed.teams);
    let dn = cg_engine::sim::data::SpeciesId::from_id("dragonite").unwrap();
    assert_eq!(u.get(dn).and_then(|s| s.build).map(|b| b.ability.id()), Some("innerfocus"), "the fixed pool's common Dragonite build");
    let t = run(fixed, 120, 5);
    eprintln!("fixed pool (Inner Focus Mega Dragonite): {:?}", t);
    assert!(t.mega_rows > 100 && t.old_dropped > 50, "the case must be met: {:?}", t);
    assert_eq!(t.dropped_now, 0, "{:?}", t);
    let s = run(common::pool(), 200, 6);
    eprintln!("shipped pool: {:?}", s);
    assert_eq!(s.dropped_now, 0, "{:?}", s);
}
