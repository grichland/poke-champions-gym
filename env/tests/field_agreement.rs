//! The 0.7 addendum's oracle columns against the engine, over positions from real play:
//! - `turns_left_agree`: turns left of the weather, the terrain and each side's screens, Tailwind and
//!   Safeguard (G9-4, G2-9, G3-5.x, G3-6.x) are the engine's remaining durations over 8;
//! - `grounded_agrees`: each active row's grounded flag (F3-13) is the engine's isGrounded;
//! - `opp_trapped_agrees`: at a turn request the opposing active's trapped flag (G1-2.3) is the engine's
//!   (rule "state"), where no locked move traps it anyway.
//! Every count is printed (run with `--nocapture`); a disagreement fails with its case.

use battle::ReqKind;
use cg_engine::sim::battle::Sim;
use cg_engine::sim::data::{conds, Cond};
use cg_engine::sim::outcome::Seeded;
use cg_engine::sim::state::State;
use env::observe::{ObsArrays, ROWS_LEN};
use env::{BatchEnv, EnvConfig, ObsOptions, Oracle, Picker, RequestKind, TeamMode, TeamPool};
use obs::layout::*;
use obs::{FIELD, ROW};
use players::{by_name, Rng};
use std::collections::BTreeMap;
use std::sync::Arc;

mod common;

fn pools() -> Vec<(&'static str, TeamPool)> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../bench/data/pools/");
    let mut out = vec![("real", common::pool())];
    for name in ["field", "pilot_weather", "pilot_screens", "pilot_hazard", "traps", "hidden_trap", "items", "abilities", "turn_end", "pilot_pivot"] {
        let p = TeamPool::from_file(&format!("{}{}.json", dir, name)).unwrap_or_else(|e| panic!("{}: {}", name, e));
        out.push((name, p));
    }
    out
}

/// Plays `games` games with players `a` and `b`, calling `seen` at every pending decision with the oracle
/// observation of all games.
fn play(pool: &TeamPool, seed: u64, games: u64, a: &str, b: &str, rbr: bool, mut seen: impl FnMut(&BatchEnv, usize, &ObsArrays)) {
    let n = 8;
    let cfg = EnvConfig { games: n, seed, team_mode: TeamMode::AsGiven, max_steps: 300, checks: false, keep_records: false, auto_locked: true, replace_before_rows: rbr, pickers: [Picker::Random; 2] };
    let mut env = BatchEnv::new(Arc::new(pool.clone()), cfg);
    let mut ps: Vec<[Box<dyn players::Player>; 2]> = (0..n).map(|_| [by_name(a).unwrap(), by_name(b).unwrap()]).collect();
    let mut rng = Rng::new(seed);
    let mut ob = ObsArrays::new(n);
    let ones = vec![1u8; n];
    let mut legal = Vec::new();
    while env.games_done < games {
        env.observe_batch_oracle(ob.batch(), ObsOptions::default(), Some(Oracle { mask: &ones, per_seat: false })).unwrap();
        let mut acts = vec![0u16; n];
        for g in 0..n {
            let p = env.pending(g);
            seen(&env, g, &ob);
            let seat = p.seat as usize;
            let rk = if p.kind == RequestKind::Replace { ReqKind::Replace } else { ReqKind::Turn };
            let act = ps[g][seat].choose_move(env.battle(g, seat), rk, &mut rng) as u16;
            env.legal_actions(g, &mut legal);
            acts[g] = if legal.contains(&act) { act } else { legal[rng.below(legal.len())] };
        }
        env.act(&acts).unwrap();
    }
}

/// The players of each pool's games: plain ones, and the pilots that set weather, terrain and screens.
const MATCHES: [(&str, &str); 3] = [("random", "max_damage"), ("pilot_weather", "pilot_hazard"), ("max_damage", "pilot_weather")];

#[derive(Default, Debug)]
struct Count {
    checked: BTreeMap<&'static str, u64>,
    /// the effect is up with a duration in the engine (not 0)
    timed: BTreeMap<&'static str, u64>,
    extended: u64,
    /// decisions skipped: asked before the rows of their turn were read
    unread: u64,
    wrong: BTreeMap<String, u64>,
    examples: Vec<String>,
}

impl Count {
    fn check(&mut self, what: &'static str, ok: bool, case: impl FnOnce() -> String) {
        *self.checked.entry(what).or_default() += 1;
        if !ok {
            *self.wrong.entry(what.to_string()).or_default() += 1;
            if self.examples.len() < 20 {
                self.examples.push(format!("{}: {}", what, case()));
            }
        }
    }
}

fn duration_of(st: &State, side: usize, c: Cond) -> Option<i8> {
    st.sides[side].conds().iter().find(|x| x.id == c).map(|x| x.duration)
}

#[test]
fn turns_left_agree() {
    let mut t = Count::default();
    for (k, (name, pool)) in pools().iter().enumerate() {
        for (a, b) in MATCHES {
            for rbr in [false, true] {
                play(pool, 500 + k as u64, 10, a, b, rbr, |env, g, ob| {
                    let s = env.slot(g);
                    let st = &s.game.state;
                    let seat = s.pending.seat as usize;
                    let f = &ob.field[g * FIELD..(g + 1) * FIELD];
                    // a replace asked before the rows of its turn (the phone's order): the Battle shows the
                    // field as it was before them
                    if env.battle(g, seat).ctx.unread {
                        t.unread += 1;
                        return;
                    }
                    let note = || format!("{} turn {} seat {} kind {:?} rbr {}", name, st.turn, seat, s.pending.kind, rbr);
                    // weather: the engine's duration counts down at each end of turn; 0 is one that never ends
                    let w = st.field.weather;
                    if !w.id.is_none() {
                        let want = if w.duration == 0 { 1.0 } else { w.duration as f32 / 8.0 };
                        if w.duration > 5 {
                            t.extended += 1;
                        }
                        *t.timed.entry("weather").or_default() += (w.duration != 0) as u64;
                        t.check("weather", (f[G9_4] - want).abs() < 1e-6, || format!("{} obs {} engine {} ({}); {}", w.id.id(), f[G9_4] * 8.0, w.duration, want * 8.0, note()));
                    } else {
                        t.check("weather none", f[G9_4] == 0.0, || format!("obs {}; {}", f[G9_4], note()));
                    }
                    let tr = st.field.terrain;
                    if !tr.id.is_none() {
                        if tr.duration > 5 {
                            t.extended += 1;
                        }
                        *t.timed.entry("terrain").or_default() += 1;
                        t.check("terrain", (f[G2_9] - tr.duration as f32 / 8.0).abs() < 1e-6, || format!("{} obs {} engine {}; {}", tr.id.id(), f[G2_9] * 8.0, tr.duration, note()));
                    } else {
                        t.check("terrain none", f[G2_9] == 0.0, || format!("obs {}; {}", f[G2_9], note()));
                    }
                    let screens = [conds::REFLECT, conds::LIGHTSCREEN, conds::AURORAVEIL, conds::TAILWIND, conds::SAFEGUARD];
                    let names = ["reflect", "lightscreen", "auroraveil", "tailwind", "safeguard"];
                    for (side, at) in [(seat, G3_5_1), (1 - seat, G3_6_1)] {
                        for (i, c) in screens.into_iter().enumerate() {
                            let got = f[at + i];
                            match duration_of(st, side, c) {
                                Some(d) => {
                                    if d > 5 {
                                        t.extended += 1;
                                    }
                                    *t.timed.entry(names[i]).or_default() += 1;
                                    t.check(names[i], (got - d as f32 / 8.0).abs() < 1e-6, || format!("side {} obs {} engine {}; {}", side, got * 8.0, d, note()));
                                }
                                None => t.check("side condition none", got == 0.0, || format!("{} side {} obs {}; {}", names[i], side, got, note())),
                            }
                        }
                    }
                });
            }
        }
    }
    let examples = std::mem::take(&mut t.examples);
    eprintln!("turns left: {:?}", t);
    assert!(t.timed.get("weather").copied().unwrap_or(0) > 300 && t.timed.get("terrain").copied().unwrap_or(0) > 100, "{:?}", t.timed);
    assert!(t.timed.get("reflect").copied().unwrap_or(0) + t.timed.get("lightscreen").copied().unwrap_or(0) > 100 && t.timed.get("tailwind").copied().unwrap_or(0) > 50, "{:?}", t.timed);
    assert!(t.extended > 50, "rocks, Terrain Extender and Light Clay must be met: {}", t.extended);
    assert!(t.unread > 0);
    assert!(t.wrong.is_empty(), "turns left differ from the engine: {:?}\n{}", t.wrong, examples.join("\n"));
}

/// The engine's isGrounded of the Pokémon at a side's position.
fn engine_grounded(st: &State, side: usize) -> bool {
    let mut s = *st;
    let mut o = Seeded::new(0);
    let slot = s.sides[side].single_slot();
    let mut sim = Sim::with_log(&mut s, &mut o, None);
    sim.grounded((side, slot))
}

/// The opposing active of `seat` in game `g` is an Illusion user the Battle still shows as another
/// Pokémon (the State's active is not the slot the Battle shows).
fn disguised(env: &BatchEnv, g: usize, seat: usize) -> bool {
    let s = env.slot(g);
    let (o, st) = (1 - seat, &s.game.state);
    let Some(pk) = s.picks[o] else { return false };
    let shown = env.battle(g, seat).active(battle::Side::Opp).map(|w| w.slot);
    let real = env::labels::true_active(st, o, pk);
    real.is_some() && shown.is_some() && shown != real && st.single_mon(o).ability == cg_engine::sim::data::abilities::ILLUSION
}

#[test]
fn grounded_agrees() {
    let mut t = Count::default();
    let (mut ungrounded, mut rows, mut illusion_up) = (0u64, 0u64, 0u64);
    for (k, (name, pool)) in pools().iter().enumerate() {
        for (a, b) in MATCHES {
            play(pool, 600 + k as u64, 10, a, b, false, |env, g, ob| {
                let s = env.slot(g);
                let st = &s.game.state;
                let seat = s.pending.seat as usize;
                for r in 0..obs::N_ROWS {
                    let x = &ob.rows[g * ROWS_LEN + r * ROW..g * ROWS_LEN + (r + 1) * ROW];
                    if x[F3_9] != 1.0 {
                        continue;
                    }
                    let side = if r < obs::OUR_ROWS { seat } else { 1 - seat };
                    if st.single_mon(side).fainted || !st.sides[side].single_occupied() {
                        continue;
                    }
                    let want = engine_grounded(st, side);
                    rows += 1;
                    ungrounded += !want as u64;
                    let m = st.single_mon(side);
                    // their Illusion user still disguised: its row is the disguise's (contract section 2)
                    if r >= obs::OUR_ROWS && x[F3_13] != want as u8 as f32 && disguised(env, g, seat) {
                        illusion_up += 1;
                        continue;
                    }
                    t.check("grounded", x[F3_13] == want as u8 as f32, || {
                        format!("{} turn {} row {} side {} {} item {} ability {} obs {} engine {}", name, st.turn, r, side, m.species.id(), m.item.id(), m.ability.id(), x[F3_13], want)
                    });
                }
            });
        }
    }
    let examples = std::mem::take(&mut t.examples);
    eprintln!("grounded: {} active rows ({} not grounded), {} explained (their Illusion up): {:?}", rows, ungrounded, illusion_up, t);
    assert!(rows > 5000 && ungrounded > 500, "{} {}", rows, ungrounded);
    assert!(t.wrong.is_empty(), "grounded differs from the engine: {:?}\n{}", t.wrong, examples.join("\n"));
}

#[test]
fn opp_trapped_agrees() {
    let mut t = Count::default();
    let (mut trapped, mut locked) = (0u64, 0u64);
    for (k, (name, pool)) in pools().iter().enumerate() {
        for (a, b) in MATCHES {
            play(pool, 700 + k as u64, 10, a, b, false, |env, g, ob| {
                let s = env.slot(g);
                if s.pending.kind != RequestKind::Turn {
                    return;
                }
                let st = &s.game.state;
                let o = 1 - s.pending.seat as usize;
                if !st.sides[o].single_occupied() || st.single_mon(o).fainted {
                    return;
                }
                // a locked move (or a recharge) traps as well: the engine's flag cannot tell them apart
                if st.single_locked_move(o).is_some() {
                    locked += 1;
                    return;
                }
                let want = st.single_mon(o).trapped;
                trapped += want as u64;
                let got = ob.field[g * FIELD + G1_2_3];
                let m = st.single_mon(o);
                let mine = st.single_mon(1 - o);
                t.check("opp_trapped", got == want as u8 as f32, || {
                    let vols: Vec<&str> = st.vols((o, st.sides[o].single_slot())).iter().map(|v| v.id.id()).collect();
                    format!("{} turn {}: {} item {} ability {} vols {:?} vs {} ability {}: obs {} engine {}", name, st.turn, m.species.id(), m.item.id(), m.ability.id(), vols, mine.species.id(), mine.ability.id(), got, want)
                });
            });
        }
    }
    let examples = std::mem::take(&mut t.examples);
    eprintln!("opp_trapped: {} trapped, {} locked skipped: {:?}", trapped, locked, t);
    assert!(t.checked.get("opp_trapped").copied().unwrap_or(0) > 5000 && trapped > 100, "{} {:?}", trapped, t.checked);
    assert!(t.wrong.is_empty(), "opp_trapped differs from the engine: {:?}\n{}", t.wrong, examples.join("\n"));
}
