//! The doubles observation (contracts/MODEL-DOUBLES.md) over random games: every value finite and inside
//! its documented range, ids inside their vocabularies, the mask the environment's, every condition the
//! view shows encoded; the same arrays for any thread count; labels match what was asked.

use cg_engine::sim::log::Row;
use env::doubles::observe::{DLabel, DObsBufs};
use env::doubles::{DConfig, DKind, DoublesEnv};
use env::teams::{mix, TeamPool};
use obs::doubles::layout::*;
use obs::doubles::{encoded, DObs, LENS};
use obs::vocab;
use std::sync::Arc;

fn pool() -> Arc<TeamPool> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/rig/data/doubles/teams.json");
    Arc::new(TeamPool::from_file(path).expect("doubles teams"))
}

fn env(games: usize, seed: u64, threads: usize) -> DoublesEnv {
    let mut e = DoublesEnv::new(pool(), DConfig { games, seed, max_steps: 300, stop_on_unimplemented: true });
    e.set_threads(threads);
    e
}

/// Every float of one decision inside its column's range; problems as text.
fn check(o: &DObs, mask: &[bool], kind: DKind, bad: &mut Vec<String>) {
    for (name, t) in all_tables() {
        let (data, width) = match name {
            "rows" => (o.rows.as_flattened(), ROW),
            "field" => (&o.field[..], FIELD),
            "positions" => (o.positions.as_flattened(), POS),
            "last" => (o.last.as_flattened(), LAST),
            "context" => (&o.context[..], CONTEXT),
            _ => (o.actions.as_flattened(), ACTION),
        };
        for (i, &x) in data.iter().enumerate() {
            let col = i % width;
            let c = t.iter().find(|c| (c.offset..c.offset + c.size).contains(&col)).expect("a column");
            if !x.is_finite() || x < c.lo || x > c.hi {
                bad.push(format!("{}[{}] {} = {}", name, i, c.name, x));
            }
        }
    }
    let n = if kind == DKind::Preview { N_PREVIEW } else { 45 };
    for i in 0..N_PREVIEW {
        if o.mask[i] != (i < n && mask[i]) as u8 {
            bad.push(format!("mask[{}]", i));
        }
    }
    let within = |x: i32, lo: i32, hi: usize| x >= lo && (x as i64) < hi as i64;
    for r in 0..N_ROWS {
        let ids = &o.row_ids[r];
        let ok = within(ids[0], 1, vocab::SPECIES_VOCAB)
            && within(ids[1], 1, vocab::SPECIES_VOCAB)
            && within(ids[2], 0, vocab::ITEM_VOCAB)
            && within(ids[3], 0, vocab::ABILITY_VOCAB)
            && ids[4..8].iter().all(|&m| within(m, 0, vocab::MOVE_VOCAB))
            && ids[8..11].iter().all(|&a| within(a, 0, vocab::ABILITY_VOCAB));
        if !ok {
            bad.push(format!("row_ids[{}] {:?}", r, ids));
        }
        let l = &o.last_ids[r];
        if !within(l[0], 0, vocab::MOVE_VOCAB) || !within(l[1], -1, N_ROWS) {
            bad.push(format!("last_ids[{}] {:?}", r, l));
        }
    }
    for p in 0..N_POS {
        let x = o.pos_rows[p];
        let side = if p < 2 { 0..6 } else { 6..12 };
        if x != -1 && !side.contains(&x) {
            bad.push(format!("pos_rows[{}] = {}", p, x));
        }
    }
    let c = &o.context_ids;
    if !within(c[0], -1, 6) || !within(c[1], 0, vocab::MOVE_VOCAB) || !within(c[2], -1, 6) {
        bad.push(format!("context_ids {:?}", c));
    }
    if o.action_ids.iter().any(|&m| !within(m, 0, vocab::MOVE_VOCAB)) {
        bad.push("action_ids".into());
    }
    // one-hot groups hold exactly one 1
    for r in 0..N_ROWS {
        let s: f32 = o.rows[r][R_BROUGHT..R_BROUGHT + 3].iter().sum();
        if s != 1.0 {
            bad.push(format!("rows[{}] brought sum {}", r, s));
        }
    }
    let s: f32 = o.context[C_KIND..C_KIND + 3].iter().sum();
    if s != 1.0 {
        bad.push("context kind".into());
    }
}

#[test]
fn layout_widths_and_shapes_agree() {
    for (name, t) in all_tables() {
        let mut at = 0;
        for c in t {
            assert_eq!(c.offset, at, "{} {} is not contiguous", name, c.name);
            assert!(c.size > 0 && c.lo < c.hi, "{} {}", name, c.name);
            at += c.size;
        }
        let a = ARRAYS.iter().find(|a| a.name == name).expect("array");
        assert_eq!(*a.shape.last().unwrap(), at, "{} width", name);
    }
    for (a, &len) in ARRAYS.iter().zip(LENS.iter()) {
        assert_eq!(a.shape.iter().product::<usize>(), len, "{}", a.name);
    }
    assert_eq!(R_MOVES + 4 * SLOT_W, ROW);
    for (i, t) in cg_engine::sim::data::ALL_TYPES[..18].iter().enumerate() {
        assert_eq!(*t as usize, i, "type order");
    }
    assert_eq!(S_TYPE + 18, SLOT_W);
    // every volatile the doubles view keeps has a column
    for c in 0..cg_engine::sim::data::CONDITIONS.len() {
        let c = cg_engine::sim::data::Cond(c as u16);
        if cg_engine::sim::log::vol_start_show(c) != cg_engine::sim::log::VolShow::Silent {
            assert!(VOL_NAMES.contains(&c.id()), "{} has no volatile column", c.id());
        }
    }
}

#[test]
fn values_in_range_over_random_decisions() {
    let games = 512;
    let mut e = env(games, 41, 1);
    let mut acts = vec![0u16; games];
    let mut o = Box::<DObs>::default();
    let mut bad = Vec::new();
    let (mut decisions, mut by_kind, mut firsts, mut megas, mut unencoded) = (0u64, [0u64; 3], 0u64, 0u64, Vec::new());
    let mut i = 0u64;
    while decisions < 100_000 {
        for g in 0..games {
            e.observe_game(g, &mut o);
            let s = e.slot(g);
            check(&o, &s.mask[..], s.pending.kind, &mut bad);
            decisions += 1;
            by_kind[s.pending.kind.code() as usize] += 1;
            firsts += (o.context[C_FIRST] == 1.0) as u64;
            megas += o.actions.iter().any(|a| a[A_MEGA] == 1.0) as u64;
            for v in &s.views {
                let conds = v.sides.iter().flat_map(|sd| sd.conds().iter().map(|c| c.c).chain(sd.slot_conds.iter().flatten().copied()));
                let field = [v.weather.c, v.terrain.c].into_iter().chain(v.rooms().iter().map(|x| x.c));
                let vols = v.sides.iter().flat_map(|sd| sd.mons.iter().flat_map(|m| m.vols().iter().copied()));
                for c in conds.chain(field).chain(vols) {
                    if !encoded(c) && !unencoded.contains(&c.id()) {
                        unencoded.push(c.id());
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{} problems, first {:?}", bad.len(), &bad[..bad.len().min(10)]);
        e.builtin_actions("random", mix(7, i), &mut acts).unwrap();
        e.act(&acts).unwrap();
        i += 1;
    }
    println!("{} decisions (preview {}, turn {}, replace {}), right after left {}, with Mega actions {}", decisions, by_kind[0], by_kind[1], by_kind[2], firsts, megas);
    assert!(unencoded.is_empty(), "conditions the view shows without a column: {:?}", unencoded);
    assert!(by_kind.iter().all(|&k| k > 1000) && firsts > 10_000 && megas > 1000);
}

fn play_hash(threads: usize, games: usize, steps: usize) -> (u64, u64) {
    let mut e = env(games, 9, threads);
    let mut acts = vec![0u16; games];
    let mut b = DObsBufs::new(games);
    let mut h = 0u64;
    let mut labels = vec![DLabel::default(); games];
    let mut refused = 0u64;
    for i in 0..steps {
        e.observe_batch(b.batch(), None).unwrap();
        h = mix(h, b.hash());
        e.builtin_actions(if i % 2 == 0 { "max_damage" } else { "random" }, mix(3, i as u64), &mut acts).unwrap();
        for g in 0..games {
            if i % 3 == 0 && g % 2 == 0 {
                acts[g] = e.mask(g).iter().position(|x| *x).unwrap() as u16;
            }
        }
        let before: Vec<i64> = b.decision.clone();
        e.act_labelled(&acts, &mut labels).unwrap();
        for g in 0..games {
            assert_eq!(labels[g].decision as i64, before[g]);
            assert_eq!(labels[g].action, acts[g]);
            refused += labels[g].refused as u64;
        }
    }
    assert_eq!(refused, e.counters.refusals, "labels marked refused vs the environment's count");
    (h, refused)
}

#[test]
fn same_arrays_at_one_and_eight_threads() {
    let a = play_hash(1, 256, 300);
    let b = play_hash(8, 256, 300);
    assert_eq!(a, b);
    println!("observation hash {:x}, refusals {}", a.0, a.1);
}

/// An opposing Illusion user on the field is shown as the Pokémon it imitated when it came in (the last one
/// behind it in the party order then) until the disguise breaks, then as itself; every other opposing
/// Pokémon on the field as itself. When the imitated Pokémon comes in while the disguise holds, the Illusion
/// user is found out and shown as itself, also when it came in and left again (fainted and was replaced)
/// between two decisions.
#[test]
fn illusion_is_shown_as_its_disguise() {
    let mut p = TeamPool::from_file(concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/rig/data/doubles/teams.json")).unwrap();
    let illusion = |t: &env::teams::Team| t.iter().any(|m| m.ability.id() == "illusion");
    let keep: Vec<usize> = (0..p.teams.len()).filter(|&i| illusion(&p.teams[i]) || i % 50 == 0).collect();
    p.teams = keep.iter().map(|&i| p.teams[i]).collect();
    p.file_index = keep.clone();
    assert!(p.teams.iter().filter(|t| illusion(t)).count() >= 2);
    let mut e = DoublesEnv::new(Arc::new(p), DConfig { games: 256, seed: 21, max_steps: 300, stop_on_unimplemented: true });
    let mut acts = vec![0u16; 256];
    let (mut disguised, mut plain) = (0u64, 0u64);
    // by game, side and engine slot: whom it came in as
    let mut entered: std::collections::HashMap<(usize, usize, usize), Option<usize>> = Default::default();
    for i in 0..400u64 {
        for g in 0..256 {
            let s = e.slot(g);
            if s.in_preview {
                continue;
            }
            for c in 0..2usize {
                let o = 1 - c;
                let Some(picks) = s.picks[o] else { continue };
                for slot in 0..4usize {
                    let m = &s.state.sides[o].mons[slot];
                    let Some(pos) = s.state.sides[o].pos_of_slot(slot).filter(|_| !m.fainted && m.illusion) else {
                        entered.remove(&(g * 1000 + s.episode as usize, o, slot));
                        if let Some(pos) = s.state.sides[o].pos_of_slot(slot).filter(|_| !m.fainted) {
                            plain += 1;
                            assert_eq!(s.views[c].sides[1].at(pos), Some(picks[slot] as usize), "game {} seat {} turn {}", g, c, s.state.turn);
                        }
                        continue;
                    };
                    let shown = s.views[c].sides[1].at(pos);
                    disguised += 1;
                    let ep = s.episode as usize;
                    let key = (g * 1000 + ep, o, slot);
                    // the steps since the last decision: one that brought it in starts its disguise afresh
                    let rows = &s.act_rows;
                    let came = rows.iter().rposition(|r| matches!(*r, Row::Enter { p, .. } if p == (o as u8, slot as u8)));
                    if came.is_some() {
                        entered.remove(&key);
                    }
                    // no disguise the view can show (the imitated one on the field): itself
                    let at_entry = players::doubles::view::disguised_as(&s.state, o, slot, &[]).map_or(picks[slot], |t| picks[t]) as usize;
                    let e = entered.entry(key).or_insert(Some(at_entry));
                    // the imitated Pokémon itself on the field, or come in since (it may have fainted and been
                    // replaced in the same act, with no decision between): the Illusion user is found out
                    let on_field = |x: usize| (0..4).any(|t| picks[t] as usize == x && s.state.sides[o].pos_of_slot(t).is_some());
                    let came_in = |x: usize| {
                        rows[came.map_or(0, |i| i + 1)..].iter().any(|r| matches!(*r, Row::Enter { p, .. } if p.0 == o as u8 && picks[p.1 as usize % 4] as usize == x))
                    };
                    let imitated_out = e.map_or(false, |x| on_field(x) || came_in(x));
                    if imitated_out {
                        *e = Some(picks[slot] as usize);
                    }
                    let want = *e;
                    assert_eq!(shown, want, "game {} seat {} position {} turn {} illusion {}", g, c, pos, s.state.turn, m.illusion);
                }
            }
        }
        e.builtin_actions("random", mix(5, i), &mut acts).unwrap();
        e.act(&acts).unwrap();
    }
    println!("opposing Pokémon on the field checked: {} disguised, {} as themselves", disguised, plain);
    assert!(disguised > 100);
}
