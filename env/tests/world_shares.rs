//! Worlds that follow the counts (pcsa request M, 5 Dec 2026): a Pokemon's build shares across `lookahead`'s
//! worlds follow its count shares in the build table, as closely as the number of worlds allows (stratified
//! draws, `worlds::worlds`). The live case: pcsa run run-C, Glimmora led with the shipped
//! pool's 47 Focus Sash, 31 Glimmoranite and 8 Air Balloon sets; 16 worlds gave Focus Sash 28%.

mod common;

use battle::{Battle, ReqKind};
use cg_engine::sim::data::*;
use env::batch::preview_action;
use env::builtin::by_name;
use env::lookahead::{opponent_worlds_with, world_problems};
use env::sets::BuildTable;
use env::teams::TeamMode;
use env::worlds::{item_shares, Checks, Member, World};
use env::{BatchEnv, EnvConfig, RequestKind};
use players::Rng;
use std::sync::Arc;

/// The default checks with `theirmega` off (0.9.0.dev14): these tests are about the draws, and below 1 the
/// worlds' weights lean away from the threes without exactly one Mega Stone holder (Glimmoranite here), so
/// the item shares no longer follow the table (`a_glimmoranite_three_is_weighted`).
const DRAWS: Checks = Checks { theirmega: 1.0, ..Checks::ALL };

fn sp(x: &str) -> SpeciesId {
    SpeciesId::from_id(x).unwrap()
}

fn item(x: &str) -> ItemId {
    ItemId::from_id(x).unwrap()
}

/// Turn 1: their six shown at preview, Glimmora (preview index 0) leading, nothing revealed.
fn glimmora_leads() -> Battle {
    let six = ["glimmora", "regieleki", "grimmsnarl", "skeledirge", "lopunny", "clefable"];
    let mut b = Battle { started: true, turn: 1, ..Battle::default() };
    for (i, s) in six.iter().enumerate() {
        b.sides[1].team[i].preview = SpeciesId::from_id(s);
    }
    let m = &mut b.sides[1].team[0];
    m.species = Some(sp(six[0]));
    m.form = m.species;
    m.seen = true;
    m.was_lead = true;
    b.sides[1].active.slot = Some(0);
    b
}

/// Each item's weight share among the worlds holding preview index `slot`.
fn shares(ws: &[World], slot: u8) -> Vec<(ItemId, f64)> {
    let mut out: Vec<(ItemId, f64)> = Vec::new();
    let held: Vec<(f64, ItemId)> = ws.iter().filter_map(|w| w.members.iter().find(|m| m.slot == slot).map(|m| (w.weight, m.guess.item.unwrap()))).collect();
    let total: f64 = held.iter().map(|h| h.0).sum();
    for (w, it) in held {
        match out.iter_mut().find(|x| x.0 == it) {
            Some(x) => x.1 += w / total,
            None => out.push((it, w / total)),
        }
    }
    out
}

fn share(ws: &[World], slot: u8, it: &str) -> f64 {
    shares(ws, slot).iter().find(|x| x.0 == item(it)).map_or(0.0, |x| x.1)
}

/// Glimmora's three items as a builds file, at counts `n` (Focus Sash, Glimmoranite, Air Balloon).
fn glimmora_file(n: [u64; 3]) -> String {
    format!(
        r#"{{"Glimmora": [
 {{"item": "Focus Sash", "ability": "Toxic Debris", "moves": ["Sludge Wave", "Energy Ball", "Mud Shot", "Stealth Rock"], "nature": "Timid", "evs": {{"hp": 1, "spa": 32, "spd": 1, "spe": 32}}, "count": {}}},
 {{"item": "Glimmoranite", "ability": "Toxic Debris", "moves": ["Power Gem", "Sludge Wave", "Stealth Rock", "Energy Ball"], "nature": "Modest", "evs": {{"hp": 1, "spa": 32, "spd": 1, "spe": 32}}, "count": {}}},
 {{"item": "Air Balloon", "ability": "Toxic Debris", "moves": ["Stealth Rock", "Earth Power", "Power Gem", "Sludge Wave"], "nature": "Timid", "evs": {{"hp": 2, "spa": 32, "spe": 32}}, "count": {}}}
]}}"#,
        n[0], n[1], n[2]
    )
}

/// The largest weight share of one world among those holding `slot`: the stratified draw's bound on an
/// item's share error (each end of an item's stratum is off by at most half a world).
fn bound(ws: &[World], slot: u8) -> f64 {
    let held: Vec<f64> = ws.iter().filter(|w| w.members.iter().any(|m| m.slot == slot)).map(|w| w.weight).collect();
    let total: f64 = held.iter().sum();
    held.iter().fold(0.0f64, |a, &w| a.max(w / total))
}

/// The live case: the shipped pool, 16 worlds at turn 1 with Glimmora leading. The pool's Focus Sash share
/// is 74 / 115 (64%; Glimmoranite 33 / 115, Air Balloon 8 / 115 on 0.9.0.dev21's pool: 6 more Glimmora, all
/// with Focus Sash, than 0.9.0.dev20's pool (1,550 teams): 68 / 109, 33 / 109, 8 / 109, 8 more Glimmora, all
/// with Focus Sash, than 0.9.0.dev17's pool (1,385 teams): 60 / 101, 33 / 101, 8 / 101, one more Glimmora with
/// Focus Sash and one more with Glimmoranite than 0.9.0.dev15's 59 / 99, 32 / 99, 8 / 99; 53 / 92 in
/// 0.9.0.dev13, 52 / 91 in 0.9.0.dev11, 47 / 86 before its 144 dated ladder teams, which hold 5 more Glimmora,
/// all with Focus Sash; the 9 ladder teams of 0.9.0.dev13 add one more, with Focus Sash; 0.9.0.dev15's ladder
/// and op.gg teams 7 more, 6 with Focus Sash, 1 with Glimmoranite); the worlds' share is within one world's
/// weight of it for every key, and near it on average.
#[test]
fn glimmora_holds_focus_sash_as_often_as_the_pool() {
    let table = env::sets::default_builds();
    let cs = table.get(sp("glimmora"));
    let count = |it: &str| cs.iter().filter(|c| c.spec.item == item(it)).map(|c| c.count).sum::<u32>() as f64;
    let total: f64 = cs.iter().map(|c| c.count as f64).sum();
    let (sash, stone, balloon) = (count("focussash") / total, count("glimmoranite") / total, count("airballoon") / total);
    assert!((sash - 74.0 / 115.0).abs() < 1e-9 && (stone - 33.0 / 115.0).abs() < 1e-9 && (balloon - 8.0 / 115.0).abs() < 1e-9, "the shipped pool's Glimmora: {} {} {}", sash, stone, balloon);
    let b = glimmora_leads();
    let (mut mean, keys) = (0.0, 64u64);
    for key in 0..keys {
        let ws = opponent_worlds_with(&b, 2, &table, 16, None, key, DRAWS);
        assert_eq!(ws.len(), 16);
        let lim = bound(&ws, 0) + 1e-9;
        for (it, want) in [("focussash", sash), ("glimmoranite", stone), ("airballoon", balloon)] {
            let got = share(&ws, 0, it);
            assert!((got - want).abs() <= lim, "key {}: {} {:.3} in the worlds, {:.3} in the pool (bound {:.3})", key, it, got, want, lim);
        }
        mean += share(&ws, 0, "focussash") / keys as f64;
    }
    println!("Focus Sash over {} keys: {:.3} (pool {:.3})", keys, mean, sash);
    assert!((mean - sash).abs() < 0.03, "{} {}", mean, sash);
}

/// pcsa's route: a `builds=` file with its counts (the shipped pool plus live sightings counted 5 times).
/// Glimmora at 52 / 31 / 8, and the same shares at counts a thousand times larger: the worlds follow them.
#[test]
fn a_builds_file_with_counts_is_followed() {
    let b = glimmora_leads();
    for scale in [1u64, 1000, 1_000_000] {
        let table = BuildTable::from_json(&glimmora_file([52 * scale, 31 * scale, 8 * scale])).unwrap();
        let sash = 52.0 / 91.0;
        let mut mean = 0.0;
        for key in 0..32u64 {
            for n in [16usize, 24] {
                let ws = opponent_worlds_with(&b, 2, &table, n, None, key, DRAWS);
                let got = share(&ws, 0, "focussash");
                assert!((got - sash).abs() <= bound(&ws, 0) + 1e-9, "x{} key {} worlds {}: {:.3}", scale, key, n, got);
                assert!((share(&ws, 0, "glimmoranite") - 31.0 / 91.0).abs() <= bound(&ws, 0) + 1e-9);
                assert!((share(&ws, 0, "airballoon") - 8.0 / 91.0).abs() <= bound(&ws, 0) + 1e-9);
                for w in &ws {
                    assert!(world_problems(&b, w).is_empty(), "{}", w.id());
                }
                if n == 16 {
                    mean += got / 32.0;
                }
            }
        }
        assert!((mean - sash).abs() < 0.03, "x{}: {}", scale, mean);
        // the notes' shares (`item_shares`) say the same
        let ws = opponent_worlds_with(&b, 2, &table, 16, None, 3, DRAWS);
        let pairs: Vec<(f64, &[Member])> = ws.iter().map(|w| (w.weight, &w.members[..])).collect();
        let rows = item_shares(&b, &table, &pairs, &|_| false, DRAWS);
        let g = rows.iter().find(|r| r.0 == 0).expect("Glimmora's shares");
        assert_eq!(g.1[0].0, item("focussash"), "largest table share first");
        assert!((g.1[0].2 - sash).abs() < 1e-9);
        assert!((g.1[0].1 - share(&ws, 0, "focussash")).abs() < 1e-9);
        assert!((g.1.iter().map(|r| r.1).sum::<f64>() - 1.0).abs() < 1e-9 && (g.1.iter().map(|r| r.2).sum::<f64>() - 1.0).abs() < 1e-9);
    }
}

/// With the default `theirmega` (0.3) the draws are the same, only the weights move: where some worlds
/// hold exactly one Mega Stone holder (Glimmora with Glimmoranite, or another of the six with its stone)
/// and others do not, those holding one gain weight, the total unchanged.
#[test]
fn a_glimmoranite_three_is_weighted() {
    let table = env::sets::default_builds();
    let b = glimmora_leads();
    let (mut moved, mut up) = (0, 0);
    for key in 0..16u64 {
        let off = opponent_worlds_with(&b, 2, &table, 16, None, key, DRAWS);
        let on = opponent_worlds_with(&b, 2, &table, 16, None, key, Checks::default());
        let drawn = |ws: &[World]| ws.iter().map(|w| format!("{} {:?}", w.id(), w.members)).collect::<Vec<_>>();
        assert_eq!(drawn(&on), drawn(&off), "key {}", key);
        assert!((on.iter().map(|w| w.weight).sum::<f64>() - off.iter().map(|w| w.weight).sum::<f64>()).abs() < 1e-12);
        if on.iter().any(|w| w.theirmega.is_some()) {
            moved += 1;
            // the one-holder worlds gain weight
            let one = |ws: &[World]| ws.iter().filter(|w| w.holders == 1).map(|w| w.weight).sum::<f64>();
            up += (one(&on) > one(&off)) as usize;
        }
    }
    assert!(moved > 0 && up == moved, "{} {}", moved, up);
}

/// A seed decides: the same Battle and key give the same worlds; another key other draws.
#[test]
fn the_draws_are_a_function_of_the_key() {
    let table = env::sets::default_builds();
    let b = glimmora_leads();
    let ids = |ws: &[World]| ws.iter().map(|w| format!("{} {:?}", w.id(), w.guesses())).collect::<Vec<_>>();
    let a = opponent_worlds_with(&b, 2, &table, 16, None, 9, DRAWS);
    assert_eq!(ids(&a), ids(&opponent_worlds_with(&b, 2, &table, 16, None, 9, DRAWS)));
    assert!((10..20u64).any(|k| ids(&opponent_worlds_with(&b, 2, &table, 16, None, k, DRAWS)) != ids(&a)));
}

/// Every turn, replace and preview Battle of `games` games of tower and max_damage on the shipped pool.
fn battles(games: u64, seed: u64) -> Vec<Battle> {
    let cfg = EnvConfig { games: 1, seed, team_mode: TeamMode::AsGiven, max_steps: 1000, checks: false, keep_records: false, auto_locked: true, replace_before_rows: true, pickers: [env::Picker::Manual; 2] };
    let mut env = BatchEnv::new(Arc::new(common::pool()), cfg);
    let mut ps = [by_name("tower").unwrap(), by_name("max_damage").unwrap()];
    let mut out = vec![];
    let mut rng = Rng::new(seed);
    let mut lg = Vec::new();
    while env.games_done < games {
        let p = env.pending(0);
        let seat = p.seat as usize;
        let b = *env.battle(0, seat);
        out.push(b);
        let act = match p.kind {
            RequestKind::Preview => preview_action(ps[seat].teampreview(&b, &mut rng)).unwrap(),
            k => ps[seat].choose_move(&b, if k == RequestKind::Replace { ReqKind::Replace } else { ReqKind::Turn }, &mut rng) as u16,
        };
        env.legal_actions(0, &mut lg);
        env.act(&[if lg.contains(&act) { act } else { lg[0] }]).unwrap();
    }
    out
}

/// Over the decisions of played games (team preview included), 16 and 24 worlds: a member none of whose
/// candidates any check excludes (its table shares are the whole table's) has item shares within the
/// stratified bound; over all members the mean error is small; every build is complete.
#[test]
fn item_shares_follow_the_table_in_played_games() {
    let table = env::sets::default_builds();
    let bs = battles(12, 77);
    let (mut members, mut bounded, mut sum, mut worst) = (0usize, 0usize, 0.0, 0.0f64);
    for (i, b) in bs.iter().enumerate() {
        for n in [16usize, 24] {
            let ws = opponent_worlds_with(b, 2, &table, n, None, i as u64, DRAWS);
            for w in &ws {
                assert!(world_problems(b, w).is_empty(), "{}", w.id());
            }
            let pairs: Vec<(f64, &[Member])> = ws.iter().map(|w| (w.weight, &w.members[..])).collect();
            for (slot, rows) in item_shares(b, &table, &pairs, &|_| false, DRAWS) {
                let err = rows.iter().map(|r| (r.1 - r.2).abs()).fold(0.0f64, f64::max);
                members += 1;
                sum += err;
                worst = worst.max(err);
                let m = &b.sides[1].team[slot as usize];
                let cs = table.get(m.species.or(m.preview).unwrap());
                let total: f64 = cs.iter().map(|c| c.count as f64).sum();
                let whole = rows.iter().all(|r| (cs.iter().filter(|c| c.spec.item == r.0).map(|c| c.count as f64).sum::<f64>() / total - r.2).abs() < 1e-9);
                // and no world replaced its item (0.9.0.dev11: Item Clause against a teammate's draw that left
                // nothing else, where two members held the same item before), and no damage fact down-weighted
                // a candidate or speed fact repaired the build (0.9.0.dev13: the draw leans away from the table
                // by design; met on 0.9.0.dev15's shipped pool), and no build drawn short of something was completed
                // by the fill (`topped`: an itemless candidate given an item leans away from the table by design;
                // met on 0.9.0.dev17's shipped pool)
                let none_over = ws.iter().flat_map(|w| w.members.iter()).filter(|x| x.slot == slot).all(|x| x.passed_over == 0 && x.replaced.is_none() && x.damage.down == 0 && x.repaired.is_none() && !x.topped);
                if whole && none_over {
                    let why: Vec<String> = ws.iter().flat_map(|w| w.members.iter()).filter(|x| x.slot == slot).map(|x| format!("{:?} kinds {} dropped {} speed_dropped {}", x.damage, x.kinds, x.dropped, x.speed_dropped)).collect();
                    assert!(err <= bound(&ws, slot) + 1e-9, "decision {} worlds {} slot {}: {:?} (bound {:.3}) {:?}", i, n, slot, rows, bound(&ws, slot), why);
                    bounded += 1;
                }
            }
        }
    }
    let mean = sum / members.max(1) as f64;
    println!("{} member-decisions, {} checked against the bound; mean error {:.4}, worst {:.3}", members, bounded, mean, worst);
    assert!(members > 500 && bounded > members / 4, "{} {}", members, bounded);
    // 0.0701 on the shipped pool's 874 teams, 0.0769 with its 144 dated ladder teams of pcsa bebd4a0 (0.0835
    // with pcsa's first export of them, 1bfb9a1)
    assert!(mean < 0.08, "{}", mean);
}
