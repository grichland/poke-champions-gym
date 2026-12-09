//! Revival Blessing in doubles (Showdown's battle.runAction 'revivalblessing', sim/battle.ts): a Pokémon revived
//! while it still stands in its own position (it fainted this turn and was not replaced) is switched back in
//! there by an instaswitch action. That action is queued last, so it runs at once when a move comes next (the
//! queue is sorted again before a move) and after the residual when the reviver moved last. The revived
//! Pokémon does not act this turn; its entry runs the switch-in effects (Intimidate, hazards). A Pokémon
//! revived from the bench stays on the bench. In singles the revived Pokémon is always on the bench.

use cg_engine::sim::data::*;
use cg_engine::sim::doubles::PosChoice;
use cg_engine::sim::log::{Fx, Row};
use cg_engine::sim::options::Kind;
use cg_engine::sim::outcome::{EffectRef, Key, Outcomes, Site};
use cg_engine::sim::state::State;
use cg_engine::sim::MonSpec;

/// Accuracy always hits; no crits or chance effects; the lowest roll; ties go to the first.
struct Script;

impl Outcomes for Script {
    fn chance(&mut self, site: &Site, _: u32, _: u32) -> bool {
        matches!(site.key, Key::Accuracy | Key::Protect)
    }
    fn range(&mut self, _: &Site, lo: i32, _: i32) -> i32 {
        lo
    }
    fn sample(&mut self, _: &Site, values: &[i32]) -> i32 {
        values[0]
    }
    fn tie(&mut self, _: &Site, a: u8, _: u8) -> u8 {
        a
    }
    fn tie_effects(&mut self, _: &Site, _: EffectRef, _: EffectRef) -> bool {
        true
    }
    fn sample_str(&mut self, _: &Site, _: &[&'static str]) -> usize {
        0
    }
}

/// species, ability, item, moves
type Set<'a> = (&'a str, &'a str, &'a str, &'a [&'a str]);

fn spec(s: &Set) -> MonSpec {
    let mut m = [MoveId::NONE; 4];
    for (i, x) in s.3.iter().enumerate() {
        m[i] = MoveId::from_id(x).unwrap_or_else(|| panic!("move {}", x));
    }
    MonSpec {
        species: SpeciesId::from_id(s.0).unwrap_or_else(|| panic!("species {}", s.0)),
        ability: AbilityId::from_id(s.1).unwrap_or_else(|| panic!("ability {}", s.1)),
        item: if s.2.is_empty() { ItemId::NONE } else { ItemId::from_id(s.2).unwrap_or_else(|| panic!("item {}", s.2)) },
        moves: m,
        nmoves: s.3.len() as u8,
        nature: nature_from_id("serious").unwrap(),
        evs: [0; 6],
        gender: 1,
    }
}

/// Sides of four (leads first); the six are padded with copies of the last.
fn team(t: &[Set]) -> Vec<MonSpec> {
    let mut v: Vec<MonSpec> = t.iter().map(spec).collect();
    while v.len() < 6 {
        v.push(spec(t.last().unwrap()));
    }
    v
}

fn doubles(p1: &[Set], p2: &[Set]) -> State {
    State::start_doubles([&team(p1), &team(p2)], [[0, 1, 2, 3], [0, 1, 2, 3]], &mut Script, None).unwrap()
}

fn step(s: &mut State, a: Option<[PosChoice; 2]>, b: Option<[PosChoice; 2]>) -> Vec<Row> {
    let mut rows = Vec::new();
    s.step_doubles([a, b], &mut Script, Some(&mut rows)).unwrap();
    rows
}

fn mv(index: u8, target: i8) -> PosChoice {
    PosChoice::Move { index, mega: false, target }
}

const PASS: PosChoice = PosChoice::Pass;

fn first(rows: &[Row], f: impl Fn(&Row) -> bool) -> usize {
    rows.iter().position(f).unwrap_or_else(|| panic!("row not found in {:#?}", rows))
}

fn entered(r: &Row, p: (u8, u8)) -> bool {
    matches!(r, Row::Enter { p: q, .. } if *q == p)
}

fn moved(r: &Row, p: (u8, u8)) -> bool {
    matches!(r, Row::Move { p: q, .. } if *q == p)
}

const PAWMOT: Set = ("pawmot", "naturalcure", "", &["revivalblessing", "protect"]);
/// a slow reviver: the last to move
const SLOW_REVIVER: Set = ("snorlax", "thickfat", "", &["revivalblessing", "protect"]);
const QUICK: Set = ("pikachu", "static", "", &["swordsdance"]);
const INCIN: Set = ("incineroar", "intimidate", "", &["swordsdance", "fakeout"]);
const PIKA: Set = ("pikachu", "static", "", &["thunderbolt"]);
const CHOMP: Set = ("garchomp", "roughskin", "leftovers", &["quickattack", "dragonclaw", "stealthrock"]);
const LAX: Set = ("snorlax", "thickfat", "", &["swordsdance", "bodyslam"]);

#[test]
fn revived_in_its_empty_position_comes_back_at_once() {
    let mut s = doubles(&[PAWMOT, INCIN, PIKA, PIKA], &[CHOMP, LAX, LAX, LAX]);
    assert_eq!(s.sides[1].mons[0].boosts[0], -1, "Intimidate at the start");
    s.sides[0].mons[1].hp = 1;
    // Garchomp's Quick Attack faints Incineroar; Pawmot revives it before Snorlax moves
    step(&mut s, Some([mv(0, 0), mv(0, 0)]), Some([mv(0, 2), mv(0, 0)]));
    assert!(s.sides[0].mons[1].fainted);
    assert_eq!(s.doubles_options()[0].kind, Kind::Replace, "the revival choice");
    let rows = step(&mut s, Some([PosChoice::Switch(1), PASS]), None);
    let m = s.sides[0].mons[1];
    assert!(!m.fainted && m.is_active, "back on the field");
    assert_eq!(s.sides[0].active, [0, 1]);
    assert_eq!(m.hp, m.maxhp / 2);
    let revive = first(&rows, |r| matches!(r, Row::Revive { p: (0, 1) }));
    let enter = first(&rows, |r| entered(r, (0, 1)));
    let lax = first(&rows, |r| moved(r, (1, 1)));
    assert!(revive < enter && enter < lax, "the switch comes before the next move: {:#?}", rows);
    assert_eq!(s.sides[1].mons[0].boosts[0], -2, "Intimidate again on the way back in");
    assert_eq!(m.boosts[0], 0, "the revived Pokémon does not act this turn");
    assert!(!rows.iter().any(|r| moved(r, (0, 1))));
    // nothing to replace at the end of the turn
    assert_eq!(s.doubles_options()[0].kind, Kind::Turn);
    assert_eq!(s.doubles_options()[1].kind, Kind::Turn);
}

#[test]
fn revived_by_the_last_mover_comes_back_after_the_residual() {
    let mut s = doubles(&[SLOW_REVIVER, INCIN, PIKA, PIKA], &[CHOMP, QUICK, LAX, LAX]);
    // Stealth Rock on Pawmot's side
    step(&mut s, Some([mv(1, 0), mv(0, 0)]), Some([mv(2, 0), mv(0, 0)]));
    s.sides[0].mons[1].hp = 1;
    s.sides[1].mons[0].hp = 100;
    step(&mut s, Some([mv(0, 0), mv(0, 0)]), Some([mv(1, 2), mv(0, 0)]));
    assert!(s.sides[0].mons[1].fainted);
    let rows = step(&mut s, Some([PosChoice::Switch(1), PASS]), None);
    let leftovers = first(&rows, |r| matches!(r, Row::Hp { p: (1, 0), cause: Fx::Item(_), .. }));
    let enter = first(&rows, |r| entered(r, (0, 1)));
    let rock = first(&rows, |r| matches!(r, Row::Hp { p: (0, 1), .. }));
    let turn = first(&rows, |r| matches!(r, Row::Turn(_)));
    assert!(leftovers < enter && enter < rock && rock < turn, "residual, then the switch and its hazard: {:#?}", rows);
    let m = s.sides[0].mons[1];
    assert!(m.is_active && m.hp < m.maxhp / 2, "Stealth Rock on the way in");
    assert_eq!(s.sides[1].mons[0].boosts[0], -2, "Intimidate again");
    assert_eq!(s.doubles_options()[0].kind, Kind::Turn);
}

#[test]
fn revived_from_the_bench_stays_there() {
    let mut s = doubles(&[PAWMOT, INCIN, PIKA, PIKA], &[CHOMP, LAX, LAX, LAX]);
    s.sides[0].mons[1].hp = 1;
    step(&mut s, Some([mv(1, 0), mv(0, 0)]), Some([mv(0, 2), mv(0, 0)]));
    assert!(s.sides[0].mons[1].fainted);
    // Pikachu replaces Incineroar at the end of the turn
    step(&mut s, Some([PASS, PosChoice::Switch(2)]), None);
    assert_eq!(s.sides[0].active, [0, 2]);
    step(&mut s, Some([mv(0, 0), mv(0, 1)]), Some([mv(1, 2), mv(0, 0)]));
    let rows = step(&mut s, Some([PosChoice::Switch(1), PASS]), None);
    let m = s.sides[0].mons[1];
    assert!(!m.fainted && !m.is_active, "revived on the bench");
    assert_eq!(m.hp, m.maxhp / 2);
    assert_eq!(s.sides[0].active, [0, 2]);
    assert!(!rows.iter().any(|r| entered(r, (0, 1))));
}
