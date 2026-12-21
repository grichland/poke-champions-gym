//! Counter and Mirror Coat in doubles redirect only themselves (Showdown's counter and mirrorcoat conditions,
//! onRedirectTarget: `if (move.id !== 'counter') return`). A Pokémon that chose Counter and was hit carries the
//! condition for the rest of the turn; any other move it uses before Counter (repeated by Instruct, danced by
//! Dancer, forced by Encore) keeps its own target: a self move its user, a kept location the Pokémon there.

use cg_engine::sim::data::*;
use cg_engine::sim::doubles::PosChoice;
use cg_engine::sim::log::{Fx, Row};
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

fn id(x: &str) -> MoveId {
    MoveId::from_id(x).unwrap()
}

/// The target of the first move row of `p` with move `m`.
fn aimed(rows: &[Row], p: (u8, u8), m: &str) -> Option<(u8, u8)> {
    let m = id(m);
    rows.iter()
        .find_map(|r| match r {
            Row::Move { p: q, mv, target, .. } if *q == p && *mv == m => Some(*target),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no {:?} move row of {:?} in {:#?}", m, p, rows))
}

const SPA: usize = 2;

/// p1a: chooses Counter (index 1) in the second turn
const COUNTERER: Set = ("snorlax", "thickfat", "", &["calmmind", "counter", "rest", "pollenpuff"]);
/// p1b
const INSTRUCTOR: Set = ("oranguru", "innerfocus", "", &["instruct", "swordsdance"]);
/// p2a: hits p1a first with a physical move, and has Pressure
const HITTER: Set = ("garchomp", "pressure", "", &["dragonclaw", "swordsdance"]);
/// p2b
const SLOW: Set = ("snorlax", "thickfat", "", &["swordsdance", "calmmind", "encore"]);
const BENCH: Set = ("pikachu", "static", "", &["thunderbolt"]);

/// Turn 1: p1a uses `first`; turn 2: p1a chooses Counter, p2a hits it, p1b instructs it.
fn instructed(first: PosChoice) -> (State, Vec<Row>) {
    let mut s = doubles(&[COUNTERER, INSTRUCTOR, BENCH, BENCH], &[HITTER, SLOW, BENCH, BENCH]);
    step(&mut s, Some([first, mv(1, 0)]), Some([mv(1, 0), mv(0, 0)]));
    let rows = step(&mut s, Some([mv(1, 0), mv(0, -1)]), Some([mv(0, 1), mv(0, 0)]));
    assert!(rows.iter().any(|r| matches!(r, Row::Once { p: Some((0, 0)), fx: Fx::Move(m), .. } if *m == id("instruct"))));
    (s, rows)
}

#[test]
fn instructed_self_move_after_counter_stays_on_its_user() {
    let (s, rows) = instructed(mv(0, 0));
    assert_eq!(aimed(&rows, (0, 0), "calmmind"), Some((0, 0)));
    assert_eq!(s.sides[0].mons[0].boosts[SPA], 2, "both Calm Minds on the user");
    assert_eq!(s.sides[1].mons[0].boosts[SPA], 0, "nothing for the attacker");
    // Counter itself still goes to the attacker
    assert_eq!(aimed(&rows, (0, 0), "counter"), Some((1, 0)));
}

#[test]
fn instructed_rest_after_counter_puts_its_user_to_sleep() {
    let (s, rows) = instructed(mv(2, 0));
    assert_eq!(aimed(&rows, (0, 0), "rest"), Some((0, 0)));
    assert_eq!(s.sides[0].mons[0].status, Status::Slp);
    assert_eq!(s.sides[1].mons[0].status, Status::None);
    // two uses, no Pressure (the move is aimed at its user)
    let ms = s.sides[0].mons[0].moves[2];
    assert_eq!(ms.pp + 2, ms.max_pp, "Rest's PP");
}

#[test]
fn instructed_move_at_an_ally_after_counter_keeps_its_location() {
    let (s, rows) = instructed(mv(3, -2));
    assert_eq!(aimed(&rows, (0, 0), "pollenpuff"), Some((0, 1)));
    assert!(!rows.iter().any(|r| matches!(r, Row::Hp { p: (1, 0), cause: Fx::Move(m), .. } if *m == id("pollenpuff"))));
    assert_eq!(s.sides[1].mons[0].hp < s.sides[1].mons[0].maxhp, true, "Counter hit the attacker");
}

#[test]
fn instructed_move_at_a_foe_after_counter_keeps_its_location() {
    // turn 1 Pollen Puff at p2b; repeated at p2b, not at the attacker p2a
    let (_, rows) = instructed(mv(3, 2));
    assert_eq!(aimed(&rows, (0, 0), "pollenpuff"), Some((1, 1)));
    assert!(!rows.iter().any(|r| matches!(r, Row::Hp { p: (1, 0), cause: Fx::Move(m), .. } if *m == id("pollenpuff"))));
}

#[test]
fn dance_after_counter_stays_on_the_dancer() {
    let dancer: Set = ("snorlax", "dancer", "", &["calmmind", "counter"]);
    let partner: Set = ("oranguru", "innerfocus", "", &["swordsdance"]);
    let mut s = doubles(&[dancer, partner, BENCH, BENCH], &[HITTER, SLOW, BENCH, BENCH]);
    // p1a chooses Counter and is hit; its partner's Swords Dance is danced by p1a
    let rows = step(&mut s, Some([mv(1, 0), mv(0, 0)]), Some([mv(0, 1), mv(1, 0)]));
    assert!(rows.iter().any(|r| matches!(r, Row::Move { p: (0, 0), mv: m, called_by: Fx::Ability(_), .. } if *m == id("swordsdance"))));
    assert_eq!(s.sides[0].mons[0].boosts[0], 2, "the dancer's own Swords Dance");
    assert_eq!(s.sides[1].mons[0].boosts[0], 0, "nothing for the attacker");
}

#[test]
fn encored_move_after_counter_stays_on_its_user() {
    let mut s = doubles(&[COUNTERER, INSTRUCTOR, BENCH, BENCH], &[HITTER, SLOW, BENCH, BENCH]);
    step(&mut s, Some([mv(0, 0), mv(1, 0)]), Some([mv(1, 0), mv(0, 0)]));
    // p1a chooses Counter and is hit; p2b's Encore turns it into Calm Mind
    let rows = step(&mut s, Some([mv(1, 0), mv(1, 0)]), Some([mv(0, 1), mv(2, 1)]));
    assert_eq!(aimed(&rows, (0, 0), "calmmind"), Some((0, 0)));
    assert_eq!(s.sides[0].mons[0].boosts[SPA], 2);
    assert_eq!(s.sides[1].mons[0].boosts[SPA], 0);
}

#[test]
fn instructed_self_move_after_mirror_coat_stays_on_its_user() {
    let coater: Set = ("snorlax", "thickfat", "", &["calmmind", "mirrorcoat"]);
    let special: Set = ("garchomp", "pressure", "", &["dragonpulse", "swordsdance"]);
    // the attacker is p2b, so Mirror Coat reaching it is the redirect, not the default foe
    let mut s = doubles(&[coater, INSTRUCTOR, BENCH, BENCH], &[SLOW, special, BENCH, BENCH]);
    step(&mut s, Some([mv(0, 0), mv(1, 0)]), Some([mv(0, 0), mv(1, 0)]));
    let rows = step(&mut s, Some([mv(1, 0), mv(0, -1)]), Some([mv(0, 0), mv(0, 1)]));
    assert_eq!(aimed(&rows, (0, 0), "calmmind"), Some((0, 0)));
    assert_eq!(s.sides[0].mons[0].boosts[SPA], 2);
    assert_eq!(s.sides[1].mons[1].boosts[SPA], 0);
    assert_eq!(aimed(&rows, (0, 0), "mirrorcoat"), Some((1, 1)));
}

#[test]
fn counter_goes_to_an_attacker_in_the_second_position() {
    let mut s = doubles(&[COUNTERER, INSTRUCTOR, BENCH, BENCH], &[SLOW, HITTER, BENCH, BENCH]);
    step(&mut s, Some([mv(0, 0), mv(1, 0)]), Some([mv(0, 0), mv(1, 0)]));
    let rows = step(&mut s, Some([mv(1, 0), mv(1, 0)]), Some([mv(0, 0), mv(0, 1)]));
    assert_eq!(aimed(&rows, (0, 0), "counter"), Some((1, 1)));
    assert!(rows.iter().any(|r| matches!(r, Row::Hp { p: (1, 1), cause: Fx::Move(m), .. } if *m == id("counter"))));
}
