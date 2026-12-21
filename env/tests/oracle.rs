//! The oracle observation (`obs::observe_oracle_into`, `BatchEnv::observe_batch_oracle`): the revealed
//! Battle agrees with the State on every brought opposing Pokémon's set, item, ability and stats where
//! the seat's Battle is up to date; its damage and speed features equal a recomputation from the State's
//! own numbers; the seat that brought a team sees in its own rows the stats the other seat's oracle
//! shows; off it changes nothing, and nothing stays behind after an oracle call. The true sets given as
//! `opp_sets` (what the labels hold) give exactly the oracle arrays but `opp_prior` (the oracle takes it from
//! the engine's options, `opp_sets` from obs's computation), and the labels hold them.

mod common;

use battle::{Battle, ItemState, ReqKind, Side, R_MAGICROOM};
use cg_engine::sim::data::*;
use cg_engine::sim::outcome::Seeded;
use cg_engine::sim::state::{State, SINGLES_TEAM as TEAM};
use emit::check::Tally;
use env::observe::{ObsArrays, ObsOptions, ROWS_LEN};
use env::teams::{mix, TeamPool};
use env::{BatchEnv, EnvConfig, OppSet, OppSets, Oracle, RequestKind, TeamMode};
use obs::layout::*;
use obs::{vocab, ObsBuffers, MASK, THEIR_FIRST_ROW};
use std::collections::HashMap;
use players::estimate::estimate;
use players::view::{own_form_stats, speed_range, vf, Fighter, FieldView};
use std::sync::Arc;

fn pools() -> Vec<(String, Arc<TeamPool>)> {
    let mut v = vec![("real".to_string(), Arc::new(common::pool()))];
    for name in ["items", "abilities", "calls", "exchanges", "traps", "stages", "pilot_encore", "imprison"] {
        let p = TeamPool::from_file(&format!("{}/../bench/data/pools/{}.json", env!("CARGO_MANIFEST_DIR"), name)).expect("pool");
        v.push((name.to_string(), Arc::new(p)));
    }
    v
}

fn cfg(games: usize, seed: u64, rbr: bool) -> EnvConfig {
    EnvConfig { games, seed, team_mode: TeamMode::AsGiven, max_steps: 300, checks: false, keep_records: false, auto_locked: true, replace_before_rows: rbr, pickers: [env::Picker::Manual; 2] }
}

fn random_acts(env: &BatchEnv, call: u64, out: &mut Vec<u16>) {
    let mut legal = Vec::new();
    out.clear();
    for g in 0..env.len() {
        env.legal_actions(g, &mut legal);
        let mut r = Seeded::new(mix(call, g as u64));
        out.push(legal[r.below(legal.len() as u32) as usize]);
    }
}

/// The opposing side brought Illusion: the Battle can name the wrong Pokémon.
fn illusion(env: &BatchEnv, g: usize, opp: usize) -> bool {
    let s = env.slot(g);
    s.picks[opp].map_or(false, |p| p.iter().any(|&i| s.rosters[opp][i as usize].ability == abilities::ILLUSION))
}

/// For each State slot of the opposing side, its preview slot.
fn preview_slots(env: &BatchEnv, g: usize, opp: usize) -> [u8; TEAM] {
    env.slot(g).picks[opp].expect("picks")
}

fn state_item(it: ItemId) -> i32 {
    if it.0 == 0 {
        vocab::ITEM_NONE
    } else {
        vocab::item(ItemState::Held(it))
    }
}

/// Decisions of every pool with the seat's Battle up to date and the opponent without Illusion: `f` with
/// the Battle, the truth's revealed Battle, the State, the opposing side and the preview slot of each State
/// slot.
fn each_current(seed: u64, acts: usize, mut f: impl FnMut(&str, &BatchEnv, usize, &Battle, &Battle, &State, usize, [u8; TEAM])) -> u64 {
    let mut seen = 0;
    for (k, (name, pool)) in pools().into_iter().enumerate() {
        for rbr in [true, false] {
            let mut env = BatchEnv::new(pool.clone(), cfg(48, seed + k as u64 * 10 + rbr as u64, rbr));
            let mut a = Vec::new();
            for call in 0..acts as u64 {
                for g in 0..env.len() {
                    let s = env.slot(g);
                    let seat = s.pending.seat as usize;
                    let o = 1 - seat;
                    if s.pending.kind == RequestKind::Preview || s.seats.held_events[seat] > 0 || illusion(&env, g, o) {
                        continue;
                    }
                    let t = env.truth(g, seat).expect("truth");
                    let b = env.battle(g, seat);
                    let ob = obs::reveal(b, &t);
                    f(&name, &env, g, b, &ob, &s.game.state, o, preview_slots(&env, g, o));
                    seen += 1;
                }
                random_acts(&env, mix(seed, call) ^ k as u64, &mut a);
                env.act(&a).unwrap();
            }
        }
    }
    seen
}

#[test]
fn revealed_battle_agrees_with_the_state() {
    let mut t = Tally::default();
    let mut checked = 0u64;
    let n = each_current(9100, 160, |name, env, g, _b, ob, st, o, slots| {
        let s = env.slot(g);
        for i in 0..TEAM {
            let m = &st.sides[o].mons[i];
            let p = slots[i] as usize;
            let spec = &s.rosters[o][p];
            let om = &ob.sides[1].team[p];
            let ctx = || format!("{} game {} turn {} {} slot {}", name, g, st.turn, spec.species.id(), p);
            checked += 1;
            assert_eq!(m.set_species, spec.species, "{}", ctx());
            if !om.seen || om.species != Some(spec.species) {
                t.add("seen_species", ctx);
            }
            if !m.transformed {
                let want = [m.maxhp, m.stats[0], m.stats[1], m.stats[2], m.stats[3], m.stats[4]];
                if obs::set_stats(spec, m.species) != want {
                    t.add("stats", || format!("{} oracle {:?} state {:?}", ctx(), obs::set_stats(spec, m.species), want));
                }
                let mut sm: Vec<i32> = m.moves().iter().map(|x| vocab::mv(Some(x.id))).collect();
                let mut om_: Vec<i32> = om.moves.iter().flatten().map(|x| vocab::mv(Some(*x))).collect();
                sm.sort();
                om_.sort();
                if sm != om_ {
                    t.add("moves", || format!("{} oracle {:?} state {:?}", ctx(), om_, sm));
                }
            }
            if vocab::item(om.item) != state_item(m.item) {
                t.add("item", || format!("{} oracle {:?} state {}", ctx(), om.item, m.item.id()));
            }
            if om.ability != Some(m.ability) {
                t.add("ability", || format!("{} oracle {:?} state {}", ctx(), om.ability.map(|a| a.id()), m.ability.id()));
            }
        }
        for p in 0..6 {
            let brought = slots.contains(&(p as u8));
            let om = &ob.sides[1].team[p];
            if !brought && om.species.is_some() && om.seen {
                t.add("unbrought_seen", || format!("{} game {} slot {}", name, g, p));
            }
        }
    });
    eprintln!("oracle truth: {} decisions, {} Pokémon checked; differences {:?}", n, checked, t);
    assert!(n > 20_000, "too few decisions: {}", n);
    assert!(t.total() == 0, "the revealed Battle differs from the State: {:?}", t);
}

/// A side's active as a Fighter with the State's own numbers (stats, copied ones while transformed, item,
/// ability) and the Battle's shown condition.
/// An opposing item the seat's Battle never showed was never lost: the truth's "no item" sets no Unburden
/// bit (as `obs::observe_oracle`).
fn state_fighter(b: &Battle, ob: &Battle, st: &State, side: usize, w: battle::Who) -> Fighter {
    let m = &st.sides[side].mons[st.sides[side].single_slot() as usize];
    let mut f = Fighter::of(ob, w, false);
    f.stats = [m.maxhp, m.stats[0], m.stats[1], m.stats[2], m.stats[3], m.stats[4]];
    f.ability = Some(m.ability);
    f.item = (m.item.0 != 0).then_some(m.item);
    f.no_item = m.item.0 == 0;
    if w.side == Side::Opp && b.mon(w).item == ItemState::Unknown {
        f.vols &= !(vf::UNBURDEN | vf::UNBURDEN_MAYBE);
    }
    f
}

/// The engine's speed of the active Pokémon of `side` (getStat('spe'), before Trick Room's negation).
fn engine_speed(st: &State, side: usize) -> u32 {
    let mut s = *st;
    let mut o = Seeded::new(0);
    let slot = s.sides[side].single_slot();
    let mut sim = cg_engine::sim::battle::Sim::with_log(&mut s, &mut o, None);
    sim.get_stat(side, slot, cg_engine::sim::data::Stat::Spe, false, false)
}

#[test]
fn damage_and_speed_come_from_the_truth() {
    let mut t = Tally::default();
    let mut moves = 0u64;
    let mut speeds = 0u64;
    let mut transformed = 0u64;
    let mut undated = 0u64;
    let n = each_current(9200, 120, |name, env, g, b, ob, st, o, slots| {
        let seat = 1 - o;
        let (Some(ow), Some(tw)) = (b.active(Side::Own), b.active(Side::Opp)) else { return };
        let (oa, ta) = (&b.side(Side::Own).active, &b.side(Side::Opp).active);
        // the State's items are not suppressed here: without Magic Room and Klutz
        if b.field.rooms[R_MAGICROOM].is_some() || b.mon(ow).fainted || b.mon(tw).fainted {
            return;
        }
        if st.sides.iter().flat_map(|x| x.mons.iter()).any(|m| m.ability.id() == "klutz") || !st.sides[o].single_occupied() || !st.sides[seat].single_occupied() {
            return;
        }
        let sa = st.sides[o].single_slot() as usize;
        if slots[sa] != tw.slot {
            return;
        }
        // the oracle takes the Battle's form, which is the State's
        let ours = &st.sides[seat].mons[st.sides[seat].single_slot() as usize];
        let forms = [
            (ta.transformed.or(ob.mon(tw).form).or(ob.mon(tw).species), st.sides[o].mons[sa].species),
            (oa.transformed.or(ob.mon(ow).form).or(Some(ob.sets[ow.slot as usize].species)), ours.species),
        ];
        for (bf, sf) in forms {
            if bf != Some(sf) {
                t.add(&format!("battle_form {} state {}", bf.map_or("?", |x| x.id()), sf.id()), || format!("{} game {} turn {}", name, g, st.turn));
                return;
            }
        }
        let truth = env.truth(g, seat).unwrap();
        let kind = if env.pending(g).kind == RequestKind::Replace { ReqKind::Replace } else { ReqKind::Turn };
        let mut out = ObsBuffers::default();
        obs::observe_oracle(b, &truth, kind, &mut out);
        let rows = obs::row_order(b);
        let field = FieldView::of(ob);
        let them = state_fighter(b, ob, st, o, tw);
        let us = state_fighter(b, ob, st, seat, ow);
        transformed += (oa.transformed.is_some() || ta.transformed.is_some()) as u64;
        let ctx = || format!("{} game {} turn {} seat {}", name, g, st.turn, seat);
        let our_row = rows.iter().position(|x| *x == Some(ow)).unwrap();
        let their_row = THEIR_FIRST_ROW;
        assert_eq!(rows[their_row], Some(tw));
        let near = |x: f32, y: f32| (x - y).abs() <= 1e-6;
        // their moves on us, our moves on them
        for (r, atk, def) in [(their_row, &them, &us), (our_row, &us, &them)] {
            for j in 0..4 {
                let id = out.row_ids[r][F7_13 + j];
                if id == 0 {
                    continue;
                }
                let m = MoveId(id as u16);
                let h = estimate(&field, atk, m, def, Some(ob));
                let s = &out.rows[r][MOVE_BASE + MOVE_STRIDE * j..];
                moves += 1;
                if !near(s[F7_19_1], h.min_frac().clamp(0.0, 2.0)) || !near(s[F7_19_2], h.max_frac().clamp(0.0, 2.0)) {
                    t.add("damage", || format!("{} row {} {}: oracle {} {} state {} {}", ctx(), r, m.id(), s[F7_19_1], s[F7_19_2], h.min_frac(), h.max_frac()));
                }
            }
        }
        // speeds both ways: sure only over the range an Unburden the Battle cannot date leaves (F5-1), and
        // that range holds the engine's speed
        let ((xlo, xhi), (ylo, yhi)) = (speed_range(&us, &field), speed_range(&them, &field));
        for (lo, hi, side, who) in [(xlo, xhi, seat, "ours"), (ylo, yhi, o, "theirs")] {
            let e = engine_speed(st, side);
            if e < lo || e > hi {
                t.add("speed_range", || format!("{} {} {}..{} engine {}", ctx(), who, lo, hi, e));
            }
        }
        let (faster, slower) = if field.trick_room { (xhi < ylo, xlo > yhi) } else { (xlo > yhi, xhi < ylo) };
        speeds += 1;
        undated += (xlo != xhi || ylo != yhi) as u64;
        if out.rows[our_row][F5_1_1] != faster as u8 as f32 || out.rows[our_row][F5_1_2] != slower as u8 as f32 || out.rows[their_row][F5_1_1] != slower as u8 as f32 || out.rows[their_row][F5_1_2] != faster as u8 as f32 {
            t.add("speed", || format!("{} ours {}..{} theirs {}..{}", ctx(), xlo, xhi, ylo, yhi));
        }
    });
    eprintln!("oracle damage: {} decisions, {} moves and {} speed pairs compared ({} with a Transform, {} with an undated Unburden); differences {:?}", n, moves, speeds, transformed, undated, t);
    assert!(moves > 50_000 && speeds > 10_000 && transformed > 20, "too few compared: {} {} {}", moves, speeds, transformed);
    assert!(t.unexplained() == 0, "oracle features differ from the State's numbers: {:?}", t);
}

#[test]
fn oracle_stats_are_the_other_seats_own_stats() {
    let mut t = Tally::default();
    let (mut rows_checked, mut transformed) = (0u64, 0u64);
    for (k, (name, pool)) in pools().into_iter().enumerate() {
        let mut env = BatchEnv::new(pool.clone(), cfg(48, 9300 + k as u64, true));
        let mut a = Vec::new();
        for call in 0..120u64 {
            for g in 0..env.len() {
                let s = env.slot(g);
                let seat = s.pending.seat as usize;
                if s.pending.kind == RequestKind::Preview || illusion(&env, g, 1 - seat) {
                    continue;
                }
                let b = env.battle(g, seat);
                let other = env.battle(g, 1 - seat);
                let truth = env.truth(g, seat).unwrap();
                let mut out = ObsBuffers::default();
                obs::observe_oracle(b, &truth, ReqKind::Turn, &mut out);
                let ob = obs::reveal(b, &truth);
                for (r, w) in obs::row_order(b).iter().enumerate().skip(THEIR_FIRST_ROW) {
                    let Some(w) = *w else { continue };
                    let f = &out.rows[r][F2_4_1..F2_4_1 + 6];
                    // a transformed active shows the stats it copied (its own HP): the State's
                    let act = &b.side(Side::Opp).active;
                    if act.slot == Some(w.slot) && !act.out && act.transformed.is_some() {
                        // (when the seat's Battle is up to date: the State's active is that Pokémon, transformed)
                        let side = &s.game.state.sides[1 - seat];
                        let m = side.single_mon();
                        let same = s.picks[1 - seat].map_or(false, |p| p[side.single_slot()] == w.slot) && m.transformed;
                        if s.seats.held_events[seat] > 0 || !same {
                            continue;
                        }
                        let want: Vec<f32> = [m.maxhp, m.stats[0], m.stats[1], m.stats[2], m.stats[3], m.stats[4]].iter().map(|x| (*x as f32 / 400.0).clamp(0.0, 2.0)).collect();
                        transformed += 1;
                        if f != &want[..] {
                            t.add("transformed", || format!("{} game {} row {} turn {}: {:?} vs {:?}; into {:?}, our active {:?} transformed {:?}", name, g, r, b.turn, f, want, act.transformed.map(|x| x.id()), b.active(Side::Own).map(|o| b.mon(o).form.or(b.mon(o).species).map(|x| x.id())), b.side(Side::Own).active.transformed.map(|x| x.id())));
                        }
                        continue;
                    }
                    if !truth.brought[w.slot as usize] {
                        if f.iter().any(|x| *x != 0.0) {
                            t.add("unbrought", || format!("{} game {} row {}", name, g, r));
                        }
                        continue;
                    }
                    rows_checked += 1;
                    let m = ob.mon(w);
                    let form = m.form.or(m.species).unwrap();
                    let st = own_form_stats(other, w.slot as usize, form);
                    let want: Vec<f32> = st.iter().map(|x| (*x as f32 / 400.0).clamp(0.0, 2.0)).collect();
                    if f != &want[..] {
                        t.add("stats", || format!("{} game {} row {} {}: {:?} vs {:?}", name, g, r, form.id(), f, want));
                    }
                }
            }
            random_acts(&env, mix(9300, call) ^ k as u64, &mut a);
            env.act(&a).unwrap();
        }
    }
    eprintln!("oracle stats: {} rows ({} transformed); differences {:?}", rows_checked, transformed, t);
    assert!(rows_checked > 10_000 && transformed > 10, "{} {}", rows_checked, transformed);
    assert!(t.total() == 0, "{:?}", t);
}

type Arrays = ObsArrays;

/// Game g's rows entry.
fn row(a: &Arrays, g: usize) -> &[f32] {
    &a.rows[g * ROWS_LEN..(g + 1) * ROWS_LEN]
}

fn observe(env: &BatchEnv, threads: usize, oracle: Option<Oracle<'_>>) -> Arrays {
    let mut a = Arrays::new(env.len());
    a.rows.fill(7.0);
    a.mask.fill(7);
    env.observe_batch_oracle(a.batch(), ObsOptions { threads, damage: true }, oracle).unwrap();
    a
}

/// `opp_sets` arrays for N games.
#[derive(Default)]
struct SetArrays {
    slot: Vec<i8>,
    moves: Vec<i32>,
    item: Vec<i32>,
    ability: Vec<i32>,
    nature: Vec<u8>,
    points: Vec<u8>,
}

impl SetArrays {
    fn push(&mut self, o: &OppSet) {
        self.slot.extend(o.slot);
        self.moves.extend(o.moves.as_flattened());
        self.item.extend(o.item);
        self.ability.extend(o.ability);
        self.nature.extend(o.nature);
        self.points.extend(o.points.as_flattened());
    }
    fn view(&self) -> OppSets<'_> {
        OppSets { slot: &self.slot, moves: &self.moves, item: &self.item, ability: &self.ability, nature: &self.nature, points: &self.points }
    }
}

/// Game g's entry of every per-game array but `set_fallbacks`.
fn entry(a: &Arrays, g: usize) -> Vec<String> {
    fn part<T: std::fmt::Debug>(v: &[T], g: usize, n: usize) -> String {
        { let k = v.len() / n; format!("{:?}", &v[g * k..(g + 1) * k]) }
    }
    let n = a.len();
    vec![
        part(&a.rows, g, n),
        part(&a.row_ids, g, n),
        part(&a.field, g, n),
        part(&a.last, g, n),
        part(&a.last_ids, g, n),
        part(&a.mask, g, n),
        part(&a.opp_prior, g, n),
        part(&a.opp_preview, g, n),
        part(&a.opp_preview_seen, g, n),
        format!("{} {} {}", a.seat[g], a.kind[g], a.decision[g]),
    ]
}

/// Whether a set passes the `opp_sets` checks: every move in the learnset table, an ability of the species
/// or of the Mega form its item's stone gives (the mechanics pools hold sets outside them on purpose).
fn legal_set(m: &cg_engine::sim::MonSpec) -> bool {
    let sp = m.species;
    let moves = m.moves[..m.nmoves as usize].iter().all(|x| obs::can_learn(sp, *x));
    let megas = SPECIES.iter().filter(|d| d.mega_from == Some(sp) && d.mega_stone == Some(m.item)).flat_map(|d| d.abilities.iter());
    let ability = sp.data().abilities.iter().chain(megas).any(|a| *a == m.ability && a.0 != 0);
    moves && ability
}

#[test]
fn true_sets_give_the_oracle_arrays() {
    let names = ["array", "row_ids", "field", "last", "last_ids", "mask", "opp_prior", "opp_preview", "opp_preview_seen", "request"];
    let mut t = Tally::default();
    let (mut compared, mut labels_seen) = (0u64, 0u64);
    for (k, (name, pool)) in pools().into_iter().enumerate() {
        for rbr in [false, true] {
            let n = 32;
            let mut env = BatchEnv::new(pool.clone(), EnvConfig { pickers: [env::Picker::Random; 2], ..cfg(n, 9500 + k as u64 * 10 + rbr as u64, rbr) });
            env.set_threads(3);
            let mut a = Vec::new();
            // the true sets at each pending decision, by game and decision id
            let mut at: HashMap<(usize, u64), OppSet> = HashMap::new();
            for call in 0..100u64 {
                let want = observe(&env, 1, Some(Oracle { mask: &vec![1; n], per_seat: false }));
                let mut sets = SetArrays::default();
                for g in 0..n {
                    let s = env.slot(g);
                    let o = env.true_sets(g, s.pending.seat as usize).unwrap_or_default();
                    at.insert((g, s.decision), o);
                    sets.push(&o);
                }
                let mut got = Arrays::new(n);
                got.rows.fill(7.0);
                env.observe_batch_sets(got.batch(), ObsOptions { threads: 3, damage: true }, None, Some(sets.view())).unwrap();
                for g in 0..n {
                    let s = env.slot(g);
                    let o = 1 - s.pending.seat as usize;
                    if s.picks[o].map_or(true, |p| p.iter().any(|&i| !legal_set(&s.rosters[o][i as usize]))) {
                        t.add("explained:set_outside_the_checks", || name.clone());
                        continue;
                    }
                    compared += 1;
                    let (x, y) = (entry(&got, g), entry(&want, g));
                    for i in 0..x.len() {
                        if x[i] != y[i] {
                            // the oracle's opp_prior is the engine's options; opp_sets use obs's computation
                            let pre = if names[i] == "opp_prior" { "explained:" } else { "" };
                            t.add(&format!("{}differs:{}", pre, names[i]), || format!("{} game {} call {}", name, g, call));
                        }
                    }
                    if got.set_fallbacks[g] != 0 {
                        let s = env.slot(g);
                        let seat = s.pending.seat as usize;
                        let why = env::opp_sets::truth_why(env.battle(g, seat), &env.true_sets(g, seat).unwrap()).1;
                        t.add("fallbacks", || format!("{} game {} call {}: {:?}", name, g, call, why));
                    }
                }
                random_acts(&env, mix(9500, call) ^ k as u64, &mut a);
                env.act(&a).unwrap();
                for g in 0..n {
                    for l in &env.labels()[g] {
                        if !l.valid || l.refused {
                            continue;
                        }
                        labels_seen += 1;
                        match at.get(&(g, l.decision)) {
                            Some(o) if *o == l.opp_set() => {}
                            _ => t.add("label_truth", || format!("{} game {} decision {}", name, g, l.decision)),
                        }
                        assert!((0..14).contains(&l.opp_action) && (0..11).contains(&l.own_action), "{:?}", l);
                    }
                }
            }
        }
    }
    eprintln!("true sets as opp_sets: {} entries, {} labels; differences {:?}", compared, labels_seen, t);
    assert!(compared > 20_000 && labels_seen > 20_000, "{} {}", compared, labels_seen);
    assert!(t.unexplained() == 0, "{:?}", t);
}

/// A revealed move of their active left out of four legal guessed moves is a contradiction: it is counted
/// and the revealed moves stay in the truth (no preview Pokémon of theirs can have Illusion, and the
/// Pokémon revealed no calling move, so the move is its own).
#[test]
fn a_revealed_move_left_out_is_counted() {
    let pool = Arc::new(common::pool());
    let n = 32;
    let mut env = BatchEnv::new(pool, EnvConfig { pickers: [env::Picker::Random; 2], ..cfg(n, 9700, false) });
    let mut a = Vec::new();
    let callers = ["sleeptalk", "copycat", "metronome", "assist", "mefirst", "mirrormove", "naturepower"];
    let mut checked = 0;
    for call in 0..80u64 {
        for g in 0..n {
            let seat = env.slot(g).pending.seat as usize;
            let Some(mut x) = env.true_sets(g, seat) else { continue };
            let b = env.battle(g, seat);
            let team = &b.side(Side::Opp).team;
            let illusion = team.iter().any(|m| m.species.or(m.preview).map_or(false, |sp| sp.data().abilities.contains(&abilities::ILLUSION)));
            if x.slot[0] < 0 || illusion {
                continue;
            }
            let m = &team[x.slot[0] as usize];
            let revealed: Vec<MoveId> = m.moves.iter().flatten().copied().collect();
            let Some(sp) = m.species.or(m.preview) else { continue };
            if revealed.is_empty() || revealed.iter().any(|mv| callers.contains(&mv.id())) {
                continue;
            }
            let other: Vec<MoveId> = (1..MOVES.len() as u16).map(MoveId).filter(|mv| obs::can_learn(sp, *mv) && !revealed.contains(mv)).take(4).collect();
            if other.len() < 4 {
                continue;
            }
            x.moves[0] = [0, 1, 2, 3].map(|j| vocab::mv(Some(other[j])));
            let (t, why) = env::opp_sets::truth_why(b, &x);
            assert!(why.iter().any(|w| w.contains("moves")), "game {} call {}: {:?}", g, call, why);
            let spec = &t.unwrap().sets[x.slot[0] as usize];
            for mv in &revealed {
                assert!(spec.moves[..spec.nmoves as usize].contains(mv), "{} dropped: {:?}", mv.id(), spec);
            }
            checked += 1;
        }
        random_acts(&env, mix(9700, call), &mut a);
        env.act(&a).unwrap();
    }
    assert!(checked > 200, "{}", checked);
}

#[test]
fn bad_sets_fall_back_and_are_counted() {
    let pool = Arc::new(common::pool());
    let n = 16;
    let mut env = BatchEnv::new(pool, EnvConfig { pickers: [env::Picker::Random; 2], ..cfg(n, 9600, false) });
    let mut a = Vec::new();
    let mut checked = 0;
    for call in 0..60u64 {
        let (mut good, mut bad, mut none) = (SetArrays::default(), SetArrays::default(), SetArrays::default());
        for g in 0..n {
            let s = env.slot(g);
            let o = env.true_sets(g, s.pending.seat as usize).unwrap();
            good.push(&o);
            none.push(&OppSet::default());
            let mut x = o;
            // points over the limit, an unknown move, a nature out of range
            x.points[0] = [32, 32, 32, 0, 0, 0];
            x.moves[1][3] = 99_999;
            x.nature[2] = 77;
            bad.push(&x);
        }
        let plain = observe(&env, 1, None);
        let mut got = Arrays::new(n);
        env.observe_batch_sets(got.batch(), ObsOptions::default(), None, Some(none.view())).unwrap();
        assert_eq!(got, plain, "all slots -1: the player's view");
        env.observe_batch_sets(got.batch(), ObsOptions::default(), None, Some(bad.view())).unwrap();
        for g in 0..n {
            assert!(got.set_fallbacks[g] >= 3, "game {}: {} fallbacks", g, got.set_fallbacks[g]);
            checked += 1;
        }
        let mut wrong = got.clone();
        assert!(env.observe_batch_sets(wrong.batch(), ObsOptions::default(), None, Some(OppSets { slot: &good.slot[1..], ..good.view() })).is_err());
        random_acts(&env, mix(9600, call), &mut a);
        env.act(&a).unwrap();
    }
    assert!(checked > 0);
}

#[test]
fn off_is_unchanged_and_nothing_stays() {
    let pool = Arc::new(common::pool());
    let n = 64;
    for rbr in [true, false] {
        let mut plain = BatchEnv::new(pool.clone(), cfg(n, 9400 + rbr as u64, rbr));
        let mut mixed = BatchEnv::new(pool.clone(), cfg(n, 9400 + rbr as u64, rbr));
        mixed.set_threads(4);
        let mut a = Vec::new();
        let mut rng = Seeded::new(77);
        let mut changed = 0;
        for call in 0..300u64 {
            let want = observe(&plain, 1, None);
            // an oracle call first, on random games and seats
            let mask: Vec<u8> = (0..2 * n).map(|_| rng.below(2) as u8).collect();
            let or = observe(&mixed, 4, Some(Oracle { mask: &mask, per_seat: true }));
            assert_eq!(observe(&mixed, 1, None), want, "call {}", call);
            assert_eq!(observe(&mixed, 4, Some(Oracle { mask: &vec![0; n], per_seat: false })), want, "call {}", call);
            assert_eq!(observe(&mixed, 1, Some(Oracle { mask: &mask, per_seat: true })), or, "threads, call {}", call);
            for g in 0..n {
                let seat = mixed.pending(g).seat as usize;
                let on = mask[2 * g + seat] != 0 && mixed.pending(g).kind != RequestKind::Preview;
                if !on {
                    assert_eq!(row(&or, g), row(&want, g), "call {} game {}", call, g);
                } else if row(&or, g) != row(&want, g) {
                    changed += 1;
                }
                assert_eq!(&or.mask[g * MASK..(g + 1) * MASK], &want.mask[g * MASK..(g + 1) * MASK]);
                assert_eq!(mixed.battle(g, 0), plain.battle(g, 0));
                assert_eq!(mixed.battle(g, 1), plain.battle(g, 1));
            }
            assert_eq!((or.seat.clone(), or.kind.clone(), or.decision.clone()), (want.seat.clone(), want.kind.clone(), want.decision.clone()));
            random_acts(&plain, mix(9400, call), &mut a);
            plain.act(&a).unwrap();
            mixed.act(&a).unwrap();
            assert_eq!(plain.labels(), mixed.labels());
            assert_eq!(plain.results(), mixed.results());
        }
        assert!(changed > 1000, "oracle changed only {} entries", changed);
    }
}

#[test]
fn oracle_mask_length_is_checked() {
    let env = BatchEnv::new(Arc::new(common::pool()), cfg(8, 1, true));
    let mut a = Arrays::new(8);
    let e = env.observe_batch_oracle(a.batch(), ObsOptions::default(), Some(Oracle { mask: &[1; 9], per_seat: false }));
    assert!(e.is_err());
    let e = env.observe_batch_oracle(a.batch(), ObsOptions::default(), Some(Oracle { mask: &[1; 8], per_seat: true }));
    assert!(e.is_err());
}

/// A Game's views (`Views::observe`, what `Game.tensors` and `game_tensors` give) with the oracle equal
/// `BatchEnv`'s oracle arrays for the same decision, `opp_prior` included (both the engine's options).
#[test]
fn game_views_equal_the_batch_oracle() {
    let (mut compared, mut engine_differs) = (0u64, 0u64);
    for (k, (name, pool)) in pools().into_iter().enumerate() {
        for rbr in [true, false] {
            let mut env = BatchEnv::new(pool.clone(), cfg(24, 9500 + k as u64 * 10 + rbr as u64, rbr));
            let mut a = Vec::new();
            for call in 0..60u64 {
                let batch = observe(&env, 1, Some(Oracle { mask: &vec![1; env.len()], per_seat: false }));
                for g in 0..env.len() {
                    let seat = env.pending(g).seat as usize;
                    let Some((game, tr)) = env.tracked(g) else { continue };
                    let mut one = Arrays::new(1);
                    tr.built().unwrap().observe(seat, &mut one.batch(), 0, true, true, None, Some(&game.state)).unwrap();
                    assert_eq!(entry(&one, 0), entry(&batch, g), "{} rbr {} call {} game {}", name, rbr, call, g);
                    compared += 1;
                    // the opp_prior obs computes with the truth, where the engine's differs from it
                    let rk = if env.pending(g).kind == RequestKind::Replace { ReqKind::Replace } else { ReqKind::Turn };
                    let mut q = [0f32; obs::OPP_ACTIONS];
                    obs::opp_prior_oracle(env.battle(g, seat), &env.truth(g, seat).unwrap(), rk, &mut q);
                    engine_differs += (one.opp_prior[..] != q[..]) as u64;
                }
                random_acts(&env, mix(9500, call) ^ k as u64, &mut a);
                env.act(&a).unwrap();
            }
        }
    }
    eprintln!("game views vs batch oracle: {} decisions, {} where the engine's opp_prior is not obs's", compared, engine_differs);
    assert!(compared > 10_000 && engine_differs > 50, "{} {}", compared, engine_differs);
}
