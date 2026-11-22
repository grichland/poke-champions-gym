//! The oracle observation (`obs::observe_oracle_into`, `BatchEnv::observe_batch_oracle`): the revealed
//! Battle agrees with the State on every brought opposing Pokémon's set, item, ability and stats where
//! the seat's Battle is up to date; its damage and speed features equal a recomputation from the State's
//! own numbers; the seat that brought a team sees in its own rows the stats the other seat's oracle
//! shows; off it changes nothing, and nothing stays behind after an oracle call.

mod common;

use battle::{Battle, ItemState, ReqKind, Side, R_MAGICROOM};
use cg_engine::sim::data::*;
use cg_engine::sim::outcome::Seeded;
use cg_engine::sim::state::{State, TEAM};
use emit::check::Tally;
use env::observe::{ObsBatch, ObsOptions, ROWS_LEN, ROW_IDS_LEN};
use env::teams::{mix, TeamPool};
use env::{BatchEnv, EnvConfig, Oracle, RequestKind, TeamMode, N_ALL_ACTIONS};
use obs::layout::*;
use obs::{vocab, ObsBuffers, FIELD, LAST, LAST_IDS, MASK, OPP_ACTIONS};
use players::estimate::estimate;
use players::view::{own_form_stats, speed, Fighter, FieldView};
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
    EnvConfig { games, seed, team_mode: TeamMode::AsGiven, max_steps: 300, checks: false, keep_records: false, auto_locked: true, replace_before_rows: rbr }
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
fn state_fighter(ob: &Battle, st: &State, side: usize, w: battle::Who) -> Fighter {
    let m = &st.sides[side].mons[st.sides[side].active as usize];
    let mut f = Fighter::of(ob, w, false);
    f.stats = [m.maxhp, m.stats[0], m.stats[1], m.stats[2], m.stats[3], m.stats[4]];
    f.ability = Some(m.ability);
    f.item = (m.item.0 != 0).then_some(m.item);
    f.no_item = m.item.0 == 0;
    f
}

#[test]
fn damage_and_speed_come_from_the_truth() {
    let mut t = Tally::default();
    let mut moves = 0u64;
    let mut speeds = 0u64;
    let mut transformed = 0u64;
    let n = each_current(9200, 120, |name, env, g, b, ob, st, o, slots| {
        let seat = 1 - o;
        let (Some(ow), Some(tw)) = (b.active(Side::Own), b.active(Side::Opp)) else { return };
        let (oa, ta) = (&b.side(Side::Own).active, &b.side(Side::Opp).active);
        // the State's items are not suppressed here: without Magic Room and Klutz
        if b.field.rooms[R_MAGICROOM].is_some() || b.mon(ow).fainted || b.mon(tw).fainted {
            return;
        }
        if st.sides.iter().flat_map(|x| x.mons.iter()).any(|m| m.ability.id() == "klutz") || !st.sides[o].has_active || !st.sides[seat].has_active {
            return;
        }
        let sa = st.sides[o].active as usize;
        if slots[sa] != tw.slot {
            return;
        }
        // the Battle keeps a form the log did not show leaving (Aegislash back in Shield form after a
        // switch): the oracle takes the Battle's form
        let ours = &st.sides[seat].mons[st.sides[seat].active as usize];
        let forms = [
            (ta.transformed.or(ob.mon(tw).form).or(ob.mon(tw).species), st.sides[o].mons[sa].species),
            (oa.transformed.or(ob.mon(ow).form).or(Some(ob.sets[ow.slot as usize].species)), ours.species),
        ];
        for (bf, sf) in forms {
            if bf != Some(sf) {
                t.add(&format!("explained:battle_form {} state {}", bf.map_or("?", |x| x.id()), sf.id()), || format!("{} game {} turn {}", name, g, st.turn));
                return;
            }
        }
        let truth = env.truth(g, seat).unwrap();
        let kind = if env.pending(g).kind == RequestKind::Replace { ReqKind::Replace } else { ReqKind::Turn };
        let mut out = ObsBuffers::default();
        obs::observe_oracle(b, &truth, kind, &mut out);
        let rows = obs::row_order(b);
        let field = FieldView::of(ob);
        let them = state_fighter(ob, st, o, tw);
        let us = state_fighter(ob, st, seat, ow);
        transformed += (oa.transformed.is_some() || ta.transformed.is_some()) as u64;
        let ctx = || format!("{} game {} turn {} seat {}", name, g, st.turn, seat);
        let our_row = rows.iter().position(|x| *x == Some(ow)).unwrap();
        assert_eq!(rows[6], Some(tw));
        let near = |x: f32, y: f32| (x - y).abs() <= 1e-6;
        // their moves on us, our moves on them
        for (r, atk, def) in [(6, &them, &us), (our_row, &us, &them)] {
            for j in 0..4 {
                let id = out.row_ids[r][F7_13 + j];
                if id == 0 {
                    continue;
                }
                let m = MoveId(id as u16);
                let h = estimate(&field, atk, m, def, Some(ob));
                let s = &out.rows[r][MOVE_BASE + MOVE_STRIDE * j..];
                moves += 1;
                if !near(s[F7_10_1], h.expected().clamp(0.0, 2.0)) || !near(s[F7_10_2], h.max_frac().clamp(0.0, 2.0)) {
                    t.add("damage", || format!("{} row {} {}: oracle {} {} state {} {}", ctx(), r, m.id(), s[F7_10_1], s[F7_10_2], h.expected(), h.max_frac()));
                }
            }
        }
        // exact speeds both ways
        let (x, y) = (speed(&us, &field), speed(&them, &field));
        let (faster, slower) = if field.trick_room { (x < y, x > y) } else { (x > y, x < y) };
        speeds += 1;
        if out.rows[our_row][F5_1_1] != faster as u8 as f32 || out.rows[our_row][F5_1_2] != slower as u8 as f32 || out.rows[6][F5_1_1] != slower as u8 as f32 || out.rows[6][F5_1_2] != faster as u8 as f32 {
            t.add("speed", || format!("{} ours {} theirs {}", ctx(), x, y));
        }
    });
    eprintln!("oracle damage: {} decisions, {} moves and {} speed pairs compared ({} with a Transform); differences {:?}", n, moves, speeds, transformed, t);
    assert!(moves > 50_000 && speeds > 10_000 && transformed > 20, "too few compared: {} {} {}", moves, speeds, transformed);
    assert!(t.unexplained() == 0, "oracle features differ from the State's numbers: {:?}", t);
}

#[test]
fn oracle_stats_are_the_other_seats_own_stats() {
    let mut t = Tally::default();
    let mut rows_checked = 0u64;
    for (k, (name, pool)) in pools().into_iter().enumerate().take(3) {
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
                for (r, w) in obs::row_order(b).iter().enumerate().skip(6) {
                    let Some(w) = *w else { continue };
                    let f = &out.rows[r][F2_4_1..F2_4_1 + 6];
                    if !truth.brought[w.slot as usize] {
                        if f.iter().any(|x| *x != 0.0) || out.rows[r][F4_1] != 0.0 {
                            t.add("unbrought", || format!("{} game {} row {}", name, g, r));
                        }
                        continue;
                    }
                    rows_checked += 1;
                    let m = ob.mon(w);
                    let form = m.form.or(m.species).unwrap();
                    let st = own_form_stats(other, w.slot as usize, form);
                    let want: Vec<f32> = st.iter().map(|x| (*x as f32 / 400.0).clamp(0.0, 2.0)).collect();
                    if f != &want[..] || out.rows[r][F4_1] != 1.0 {
                        t.add("stats", || format!("{} game {} row {} {}: {:?} vs {:?}", name, g, r, form.id(), f, want));
                    }
                }
            }
            random_acts(&env, mix(9300, call) ^ k as u64, &mut a);
            env.act(&a).unwrap();
        }
    }
    eprintln!("oracle stats: {} rows; differences {:?}", rows_checked, t);
    assert!(rows_checked > 10_000);
    assert!(t.total() == 0, "{:?}", t);
}

#[derive(Clone, PartialEq, Debug)]
struct Arrays {
    rows: Vec<f32>,
    row_ids: Vec<i32>,
    field: Vec<f32>,
    last: Vec<f32>,
    last_ids: Vec<i32>,
    mask: Vec<u8>,
    actions: Vec<u8>,
    seat: Vec<u8>,
    kind: Vec<u8>,
    decision: Vec<i64>,
    opp_prior: Vec<f32>,
}

impl Arrays {
    fn new(n: usize) -> Arrays {
        Arrays {
            rows: vec![7.0; n * ROWS_LEN],
            row_ids: vec![7; n * ROW_IDS_LEN],
            field: vec![7.0; n * FIELD],
            last: vec![7.0; n * LAST],
            last_ids: vec![7; n * LAST_IDS],
            mask: vec![7; n * MASK],
            actions: vec![7; n * N_ALL_ACTIONS],
            seat: vec![7; n],
            kind: vec![7; n],
            decision: vec![7; n],
            opp_prior: vec![7.0; n * OPP_ACTIONS],
        }
    }
    fn batch(&mut self) -> ObsBatch<'_> {
        ObsBatch {
            rows: &mut self.rows,
            row_ids: &mut self.row_ids,
            field: &mut self.field,
            last: &mut self.last,
            last_ids: &mut self.last_ids,
            mask: &mut self.mask,
            actions: &mut self.actions,
            seat: &mut self.seat,
            kind: &mut self.kind,
            decision: &mut self.decision,
            opp_prior: &mut self.opp_prior,
        }
    }
    /// Game g's rows entry.
    fn row(&self, g: usize) -> &[f32] {
        &self.rows[g * ROWS_LEN..(g + 1) * ROWS_LEN]
    }
}

fn observe(env: &BatchEnv, threads: usize, oracle: Option<Oracle<'_>>) -> Arrays {
    let mut a = Arrays::new(env.len());
    env.observe_batch_oracle(a.batch(), ObsOptions { threads, damage: true }, oracle).unwrap();
    a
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
                    assert_eq!(or.row(g), want.row(g), "call {} game {}", call, g);
                } else if or.row(g) != want.row(g) {
                    changed += 1;
                }
                assert_eq!(&or.mask[g * MASK..(g + 1) * MASK], &want.mask[g * MASK..(g + 1) * MASK]);
                assert_eq!(&or.actions[g * N_ALL_ACTIONS..(g + 1) * N_ALL_ACTIONS], &want.actions[g * N_ALL_ACTIONS..(g + 1) * N_ALL_ACTIONS]);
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
