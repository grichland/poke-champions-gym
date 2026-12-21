//! Observations per second on a fixed set of random Battles (seeded), single thread, capped at `--cap`
//! seconds per mode. One mode per cost group, so the differences give each group's cost:
//! - `player`: the player's fill (the estimates give only move facts there; damage is -1)
//! - `player_no_estimates`: the same without any estimate (the rows, field and last-turn blocks alone)
//! - `reveal`: `obs::reveal` alone
//! - `oracle_no_estimates`: the oracle fill without estimates (reveal, true stats, Mega forms, rows)
//! - `oracle_active`: + the actives' moves against each other (and so the incoming hits on the actives)
//! - `oracle_bench`: + the bench rows' moves against the opposing active
//! - `oracle`: + the opposing active's moves into each bench row (the whole oracle fill)
//! - `legal_only`, `fill_only`: the legal rule and clearing the arrays
//!
//! The truth of each Battle is drawn to agree with what it shows. Prints one JSON line per mode; `--out FILE`
//! appends them to FILE.

use battle::{legal, Battle, ItemState, ReqKind};
use cg_engine::sim::data::*;
use cg_engine::sim::MonSpec;
use obs::{observe_parts, reveal, ObsBuffers, Parts, Truth};
use players::gen::random_battle;
use players::Rng;
use std::io::Write;
use std::time::Instant;

/// A truth that agrees with what `b` shows: the seen ones brought, then the first unseen; shown species,
/// item, ability and moves kept, the rest drawn.
fn truth_for(b: &Battle, rng: &mut Rng) -> ([MonSpec; 6], [bool; 6]) {
    let team = &b.sides[1].team;
    let mut brought = [false; 6];
    let mut n = 0;
    for seen in [true, false] {
        for i in 0..6 {
            if team[i].seen == seen && n < 3 {
                brought[i] = true;
                n += 1;
            }
        }
    }
    let items = ["leftovers", "choicescarf", "sitrusberry", "lifeorb", "focussash"];
    let mut sets = [MonSpec::default(); 6];
    for i in 0..6 {
        let m = &team[i];
        let sp = m.species.or(m.preview).unwrap_or_else(|| SpeciesId::from_id("snorlax").unwrap());
        let item = match m.item {
            ItemState::Held(it) | ItemState::Gone(Some(it)) => it,
            ItemState::Gone(None) => ItemId(0),
            ItemState::Unknown => ItemId::from_id(items[rng.below(items.len())]).unwrap(),
        };
        let ability = m.base_ability.or(m.ability).unwrap_or(sp.data().abilities[0]);
        let mut moves = [MoveId::NONE; 4];
        let mut k = 0;
        for x in m.moves.iter().flatten() {
            moves[k] = *x;
            k += 1;
        }
        let mut tries = 0;
        while k < 4 && tries < 2000 {
            tries += 1;
            let x = MoveId((1 + rng.below(MOVES.len() - 1)) as u16);
            if obs::can_learn(sp, x) && !moves.contains(&x) {
                moves[k] = x;
                k += 1;
            }
        }
        let mut evs = [0u8; 6];
        let mut left = 66i32;
        for e in evs.iter_mut() {
            let x = (rng.below(33) as i32).min(left);
            *e = x as u8;
            left -= x;
        }
        sets[i] = MonSpec { species: sp, ability, item, moves, nmoves: k as u8, nature: rng.below(25) as u8, evs, gender: 0 };
    }
    (sets, brought)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let arg = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let n: usize = arg("--battles").and_then(|x| x.parse().ok()).unwrap_or(5000);
    let rounds: usize = arg("--rounds").and_then(|x| x.parse().ok()).unwrap_or(200);
    let seed: u64 = arg("--seed").and_then(|x| x.parse().ok()).unwrap_or(1);
    let cap_s: f64 = arg("--cap").and_then(|x| x.parse().ok()).unwrap_or(60.0);
    let out = arg("--out");
    let mut rng = Rng::new(seed);
    let set: Vec<_> = (0..n).map(|_| random_battle(&mut rng, false)).collect();
    let truths: Vec<_> = set.iter().map(|(b, _)| truth_for(b, &mut rng)).collect();
    let mut buf = Box::new(ObsBuffers::default());
    let mut lines = vec![];
    let active = Parts { active: true, bench: false, incoming_bench: false };
    let bench = Parts { active: true, bench: true, incoming_bench: false };
    let modes: [(&str, u8, Parts); 9] = [
        ("player", 0, Parts::ALL),
        ("player_no_estimates", 0, Parts::NONE),
        ("reveal", 1, Parts::NONE),
        ("oracle_no_estimates", 2, Parts::NONE),
        ("oracle_active", 2, active),
        ("oracle_bench", 2, bench),
        ("oracle", 2, Parts::ALL),
        ("legal_only", 3, Parts::NONE),
        ("fill_only", 4, Parts::NONE),
    ];
    for (name, mode, parts) in modes {
        let mut sink = 0f64;
        let t = Instant::now();
        let mut calls = 0u64;
        let mut capped = false;
        for _ in 0..rounds {
            for ((b, k), (sets, brought)) in set.iter().zip(truths.iter()) {
                let truth = Truth { sets, brought: *brought };
                match mode {
                    0 => {
                        observe_parts(b, None, *k, buf.out(), parts);
                        sink += buf.rows[0][34] as f64 + buf.field[0] as f64;
                    }
                    1 => sink += reveal(b, &truth).turn as f64,
                    2 => {
                        observe_parts(b, Some(&truth), *k, buf.out(), parts);
                        sink += buf.rows[0][34] as f64 + buf.field[0] as f64;
                    }
                    3 => sink += legal(b, *k).count() as f64,
                    _ => {
                        let o = buf.out();
                        o.rows.fill(0.0);
                        o.row_ids.fill(0);
                        sink += o.rows[7] as f64 + (*k == ReqKind::Turn) as u8 as f64;
                    }
                }
            }
            calls += set.len() as u64;
            if t.elapsed().as_secs_f64() > cap_s {
                capped = true;
                break;
            }
        }
        let dt = t.elapsed().as_secs_f64();
        let line = format!(
            "{{\"bench\":\"obs\",\"mode\":\"{}\",\"battles\":{},\"calls\":{},\"seconds\":{:.3},\"calls_per_s\":{:.0},\"us_per_call\":{:.3},\"capped\":{},\"seed\":{},\"sink\":{:.1}}}",
            name,
            set.len(),
            calls,
            dt,
            calls as f64 / dt,
            dt * 1e6 / calls as f64,
            capped,
            seed,
            sink
        );
        println!("{}", line);
        lines.push(line);
    }
    if let Some(p) = out {
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(p).expect("open --out");
        for l in lines {
            writeln!(f, "{}", l).unwrap();
        }
    }
}
