//! Turn order against speed (`battle::speed`) against the engine, over positions from real play:
//! - `speed_chain_agrees`: the integer chain on the engine's own inputs is the engine's getStat('spe') for
//!   every active; our speed from the Battle (`own_speed`) is the engine's whenever it gives one; the
//!   interval of the true build in the opposing context now (`their_context`, `cand_range`) holds the
//!   engine's speed.
//! - `speed_facts_keep_truth`: every fact the Builder records keeps the true build (`contradicts` is false
//!   for the true build's interval), from both seats.
//! Every count is printed (run with `--nocapture`).

mod common;

use battle::speed::{cand_range, contradicts, own_speed, speed, their_context, SpeedIn};
use cg_engine::sim::battle::Sim;
use cg_engine::sim::data::{conds, Cond, ItemId, Stat};
use cg_engine::sim::outcome::Seeded;
use cg_engine::sim::state::State;
use env::{BatchEnv, EnvConfig, Picker, RequestKind, TeamMode, TeamPool};
use players::{by_name, Rng};
use std::sync::Arc;

fn pools() -> Vec<(&'static str, TeamPool)> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../bench/data/pools/");
    let mut out = vec![("real", common::pool())];
    for name in ["pilot_trickroom", "pilot_priority", "pilot_weather", "pilot_pivot", "field", "stages", "items", "abilities", "traps", "exchanges"] {
        let p = TeamPool::from_file(&format!("{}{}.json", dir, name)).unwrap_or_else(|e| panic!("{}: {}", name, e));
        out.push((name, p));
    }
    let p = TeamPool::from_file(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/illusion.json")).expect("illusion pool");
    out.push(("illusion", p));
    let rare = concat!(env!("CARGO_MANIFEST_DIR"), "/../bench/data/gate_rare.json");
    if let Ok(p) = TeamPool::from_file(rare) {
        out.push(("gate_rare", p));
    }
    out
}

/// Plays `games` games of `pool`, calling `seen` at every pending decision and `stepped` after every `act`.
fn play(pool: &TeamPool, seed: u64, games: u64, a: &str, b: &str, mut seen: impl FnMut(&BatchEnv, usize), mut stepped: impl FnMut(&BatchEnv)) {
    let n = 8;
    let cfg = EnvConfig { games: n, seed, team_mode: TeamMode::AsGiven, max_steps: 300, checks: false, keep_records: false, auto_locked: true, replace_before_rows: false, pickers: [Picker::Random; 2] };
    let mut env = BatchEnv::new(Arc::new(pool.clone()), cfg);
    let mut ps: Vec<[Box<dyn players::Player>; 2]> = (0..n).map(|_| [by_name(a).unwrap(), by_name(b).unwrap()]).collect();
    let mut rng = Rng::new(seed);
    let mut legal = Vec::new();
    while env.games_done < games {
        let mut acts = vec![0u16; n];
        for g in 0..n {
            seen(&env, g);
            let p = env.pending(g);
            let seat = p.seat as usize;
            let rk = if p.kind == RequestKind::Replace { battle::ReqKind::Replace } else { battle::ReqKind::Turn };
            let act = ps[g][seat].choose_move(env.battle(g, seat), rk, &mut rng) as u16;
            env.legal_actions(g, &mut legal);
            acts[g] = if legal.contains(&act) { act } else { legal[rng.below(legal.len())] };
        }
        env.act(&acts).unwrap();
        stepped(&env);
    }
}

/// The engine's inputs to getStat('spe') of `side`'s active, read from its State.
fn engine_in(st: &State, side: usize) -> (SpeedIn, u32) {
    let mut s = *st;
    let mut o = Seeded::new(0);
    let slot = s.sides[side].single_slot();
    let mut sim = Sim::with_log(&mut s, &mut o, None);
    let p = (side, slot);
    let m = *sim.mon_at(p);
    let ab_on = !sim.ignoring_ability(p);
    let ability = if ab_on { m.ability } else { cg_engine::sim::data::AbilityId::NONE };
    let item = if sim.ignoring_item(p, false) { ItemId::NONE } else { m.item };
    let vol = |c: Cond| sim.pos_vol(p, c);
    let booster = [conds::PROTOSYNTHESIS, conds::QUARKDRIVE].iter().any(|c| vol(*c).map_or(false, |v| v.data == 4));
    let x = SpeedIn {
        raw: m.stats[4],
        stage: m.boosts[4],
        ability,
        item,
        status: m.status,
        weather: sim.weather(),
        terrain: sim.terrain(),
        tailwind: sim.side_cond(side, conds::TAILWIND).is_some(),
        slow_start: m.ab_data != 0,
        unburden: vol(conds::UNBURDEN).is_some() && m.item == ItemId::NONE,
        booster,
    };
    let v = sim.get_stat(side, slot, Stat::Spe, false, false);
    (x, v)
}

#[derive(Default, Debug)]
struct Agree {
    actives: u64,
    chain_wrong: Vec<String>,
    own_given: u64,
    own_none: u64,
    own_wrong: Vec<String>,
    their_given: u64,
    their_pass: u64,
    their_outside: Vec<String>,
}

fn check(env: &BatchEnv, g: usize, t: &mut Agree, pool: &str) {
    let s = env.slot(g);
    if s.in_preview || s.pending.kind != RequestKind::Turn {
        return;
    }
    let seat = s.pending.seat as usize;
    let st = s.game.state;
    for side in 0..2 {
        if st.single_mon(side).fainted || !st.single_mon(side).is_active {
            continue;
        }
        t.actives += 1;
        let (x, v) = engine_in(&st, side);
        if speed(&x) != v {
            t.chain_wrong.push(format!("{} turn {} side {}: chain {} engine {} {:?}", pool, st.turn, side, speed(&x), v, x));
        }
    }
    let b = env.battle(g, seat);
    let ours = st.single_mon(seat);
    if !ours.fainted && ours.is_active {
        let (_, v) = engine_in(&st, seat);
        match own_speed(b) {
            Some(o) => {
                t.own_given += 1;
                if o != v {
                    t.own_wrong.push(format!("{} turn {} seat {} {}: own_speed {} engine {}", pool, st.turn, seat, ours.species.id(), o, v));
                }
            }
            None => t.own_none += 1,
        }
    }
    // the true build's interval in their context now (Trick Room and Transform are the caller's silence)
    let theirs = st.single_mon(1 - seat);
    let tr = b.field.rooms[0].is_some() || b.sides.iter().any(|x| x.active.transformed.is_some());
    if theirs.fainted || !theirs.is_active || tr || battle::speed::illusion_possible(b) || env::from_battle::items_may_move(b) {
        return;
    }
    let (Some((i, f)), Some(pk)) = (their_context(b), s.picks[1 - seat]) else { return };
    let truth = &s.rosters[1 - seat][i as usize];
    if !pk.contains(&i) {
        return;
    }
    let (_, v) = engine_in(&st, 1 - seat);
    match cand_range(&f, truth.nature, truth.evs[5], truth.ability, truth.item) {
        None => t.their_pass += 1,
        Some((lo, hi)) => {
            t.their_given += 1;
            if v < lo || v > hi {
                t.their_outside.push(format!("{} turn {} seat {} {}: [{}, {}] engine {} fact {:?} truth {:?}", pool, st.turn, seat, theirs.species.id(), lo, hi, v, f, truth));
            }
        }
    }
}

#[test]
fn speed_chain_agrees() {
    let mut t = Agree::default();
    for (k, (name, pool)) in pools().iter().enumerate() {
        let games = if *name == "real" { 60 } else { 12 };
        for (a, b) in [("random", "max_damage"), ("max_damage", "random")] {
            play(pool, 500 + k as u64, games, a, b, |env, g| check(env, g, &mut t, name), |_| {});
        }
    }
    eprintln!(
        "speed agreement: {} actives, chain wrong {}; own speed given {} (none {}), wrong {}; their interval given {} (passes {}), outside {}",
        t.actives,
        t.chain_wrong.len(),
        t.own_given,
        t.own_none,
        t.own_wrong.len(),
        t.their_given,
        t.their_pass,
        t.their_outside.len()
    );
    assert!(t.actives > 5000 && t.own_given > 2000 && t.their_given > 2000, "{:?}", t);
    t.chain_wrong.truncate(10);
    assert!(t.chain_wrong.is_empty(), "chain differs from the engine:\n{}", t.chain_wrong.join("\n"));
    t.own_wrong.truncate(10);
    assert!(t.own_wrong.is_empty(), "own speed differs from the engine:\n{}", t.own_wrong.join("\n"));
    t.their_outside.truncate(10);
    assert!(t.their_outside.is_empty(), "true build's interval misses the engine:\n{}", t.their_outside.join("\n"));
}

#[derive(Default, Debug)]
struct Gate {
    facts: u64,
    passes: u64,
    first: u64,
    excluded_truth: Vec<String>,
}

#[test]
fn speed_facts_keep_truth() {
    let mut t = Gate::default();
    for (k, (name, pool)) in pools().iter().enumerate() {
        let games = if *name == "real" { 80 } else { 16 };
        for (a, b) in [("random", "max_damage"), ("max_damage", "random"), ("random", "random")] {
            // facts already checked, per game and seat
            let mut seen = vec![[0usize; 2]; 8];
            play(
                pool,
                700 + k as u64,
                games,
                a,
                b,
                |_, _| {},
                |env| {
                    for g in 0..8 {
                        let s = env.slot(g);
                        for seat in 0..2 {
                            let bt = env.battle(g, seat);
                            let n: usize = (0..6).map(|i| bt.speed.count(i)).sum();
                            if n < seen[g][seat] {
                                // a new game
                                seen[g][seat] = 0;
                            }
                            if n == seen[g][seat] {
                                continue;
                            }
                            seen[g][seat] = n;
                            let Some(pk) = s.picks[1 - seat] else { continue };
                            for i in 0..6 {
                                for f in bt.speed.of(i) {
                                    if !pk.contains(&(i as u8)) {
                                        t.excluded_truth.push(format!("{}: fact on a Pokemon not brought: {:?}", name, f));
                                        continue;
                                    }
                                    let truth = &s.rosters[1 - seat][i];
                                    let r = cand_range(f, truth.nature, truth.evs[5], truth.ability, truth.item);
                                    t.facts += 1;
                                    t.passes += r.is_none() as u64;
                                    t.first += f.first as u64;
                                    if contradicts(f, r) {
                                        t.excluded_truth.push(format!("{} seat {} {}: {:?} truth {:?} range {:?}", name, seat, truth.species.id(), f, truth, r));
                                    }
                                }
                            }
                        }
                    }
                },
            );
            let _ = &mut seen;
        }
    }
    eprintln!("speed fact checks {} (true build passes outright {}, they moved first {}), true build excluded {}", t.facts, t.passes, t.first, t.excluded_truth.len());
    assert!(t.facts > 500, "too few facts: {:?}", t);
    t.excluded_truth.sort();
    t.excluded_truth.dedup();
    t.excluded_truth.truncate(10);
    assert!(t.excluded_truth.is_empty(), "a fact excludes the true build:\n{}", t.excluded_truth.join("\n"));
}

mod worlds_use {
    use battle::speed::SpeedFact;
    use battle::Battle;
    use cg_engine::sim::data::*;
    use cg_engine::sim::MonSpec;
    use env::from_battle::OppGuess;
    use env::sets::BuildTable;
    use env::worlds::{worlds, Checks, Exclusion, World, EXCLUSIONS};

    fn spec(sp: &str, nature: &str, spe: u8) -> MonSpec {
        let mut moves = [MoveId::NONE; 4];
        moves[0] = moves::EARTHQUAKE;
        MonSpec { species: SpeciesId::from_id(sp).unwrap(), ability: AbilityId::from_id("roughskin").unwrap(), item: ItemId::NONE, moves, nmoves: 1, nature: nature_from_id(nature).unwrap(), evs: [2, 32, 0, 32 - spe.min(32), 0, spe], gender: 1 }
    }

    /// Garchomp leads (preview index 0); one fact: it moved first against our 150.
    fn battle() -> Battle {
        let mut b = Battle { started: true, turn: 3, ..Battle::default() };
        for (i, sp) in ["garchomp", "gengar", "corviknight", "rotomwash", "dragonite", "gholdengo"].iter().enumerate() {
            b.sides[1].team[i].preview = SpeciesId::from_id(sp);
        }
        let m = &mut b.sides[1].team[0];
        m.species = SpeciesId::from_id("garchomp");
        m.form = m.species;
        m.seen = true;
        m.was_lead = true;
        b.sides[1].active.slot = Some(0);
        b.speed.mons[0][0] = Some(SpeedFact { turn: 2, ours: 150, first: true, form: SpeciesId::from_id("garchomp").unwrap(), ..SpeedFact::default() });
        b
    }

    fn table(builds: &[MonSpec]) -> BuildTable {
        let filler = spec("gengar", "serious", 0);
        let teams: Vec<[MonSpec; 6]> = builds.iter().map(|s| [*s, filler, filler, filler, filler, filler]).collect();
        BuildTable::of(&teams)
    }

    fn run(b: &Battle, t: &BuildTable, checks: Checks) -> Vec<World> {
        worlds(b, t, 5, None, 7, &|i| OppGuess { slot: i, ..OppGuess::default() }, &|_| false, checks)
    }

    fn chomp(w: &World) -> &env::worlds::Member {
        w.members.iter().find(|m| m.slot == 0).unwrap()
    }

    #[test]
    fn excludes_and_repairs() {
        let b = battle();
        let slow = spec("garchomp", "adamant", 0); // 122
        let fast = spec("garchomp", "jolly", 32); // 169
        let speed_k = EXCLUSIONS.iter().position(|x| x.0 == Exclusion::Speed).unwrap();
        // the slow build is never drawn while the fast one is there
        let ws = run(&b, &table(&[slow, slow, slow, fast]), Checks::ALL);
        for w in &ws {
            let m = chomp(w);
            assert_eq!(m.guess.nature, Some(fast.nature), "{}", w.id());
            assert!(m.repaired.is_none());
            assert_eq!(m.reasons[speed_k], m.passed_over);
        }
        assert!(ws.iter().any(|w| chomp(w).reasons[speed_k] > 0));
        // off: drawn as before
        let off = run(&b, &table(&[slow, slow, slow, fast]), Checks { speed: false, speedfix: false, ..Checks::ALL });
        assert!(off.iter().any(|w| chomp(w).guess.nature == Some(slow.nature)));
        // only the slow build: repaired to 28 Speed points (150), the points from SpA (not used)
        let ws = run(&b, &table(&[slow]), Checks::ALL);
        for w in &ws {
            let m = chomp(w);
            let r = m.repaired.expect("repaired");
            assert_eq!((r.points[5], r.points[3], r.donor), (28, 4, Some(3)));
            assert_eq!(m.guess.points, Some(r.points));
            assert!(!m.given);
            assert!(w.id().contains("-s"), "{}", w.id());
        }
        // without the repair the fact is dropped and the build drawn as it is
        let ws = run(&b, &table(&[slow]), Checks { speedfix: false, ..Checks::ALL });
        for w in &ws {
            let m = chomp(w);
            assert!(m.repaired.is_none() && m.speed_dropped == 1);
            assert_eq!(m.guess.points, Some(slow.evs));
            assert!(!w.id().contains("-s"));
        }
        // a fact beyond any repair: dropped
        let mut far = battle();
        far.speed.mons[0][0].as_mut().unwrap().ours = 400;
        let ws = run(&far, &table(&[slow]), Checks::ALL);
        assert!(ws.iter().all(|w| chomp(w).repaired.is_none() && chomp(w).speed_dropped == 1));
    }
}
