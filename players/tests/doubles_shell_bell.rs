//! Shell Bell after a redirected move in doubles: the heal's row names the Pokémon the move hit (Showdown's
//! useMoveInner takes the last of the move's targets, so `[of]` is the redirector), and the doubles view
//! marks the healed Pokémon as the holder, not the one the row names. The same event target serves a spread
//! move (the last target, hit or not), a multi-hit move and Magician.

use cg_engine::sim::data::*;
use cg_engine::sim::doubles::PosChoice;
use cg_engine::sim::log::{Fx, ItemWhat, Row, Who};
use cg_engine::sim::outcome::{EffectRef, Key, Outcomes, Site};
use cg_engine::sim::state::State;
use cg_engine::sim::MonSpec;
use players::doubles::view::{DView, ItemSeen};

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

/// Six sets: the ones given (brought in that order), then copies of the last.
fn roster(t: &[Set]) -> [MonSpec; 6] {
    std::array::from_fn(|i| spec(&t[i.min(t.len() - 1)]))
}

fn mv(index: u8, target: i8) -> PosChoice {
    PosChoice::Move { index, mega: false, target }
}

const BELL: Set = ("snorlax", "thickfat", "shellbell", &["bodyslam", "calmmind"]);
const WALL: Set = ("snorlax", "thickfat", "", &["bodyslam", "calmmind"]);
const FOLLOWER: Set = ("clefable", "friendguard", "", &["followme", "calmmind"]);
const PICKS: [u8; 4] = [0, 1, 2, 3];

#[test]
fn shell_bell_after_a_redirected_move_names_the_hit_and_shows_on_the_healed() {
    let (p0, p1) = (roster(&[BELL, WALL]), roster(&[FOLLOWER, WALL]));
    let mut rows: Vec<Row> = Vec::new();
    let mut s = State::start_doubles([&p0[..], &p1[..]], [PICKS, PICKS], &mut Script, Some(&mut rows)).unwrap();
    // each seat's view: the holder is seat 1's opponent, the redirector seat 0's
    let mut v0 = DView::preview(0, &p0, &p1);
    let mut v1 = DView::preview(1, &p1, &p0);
    v0.start(&s, PICKS, PICKS, &rows);
    v1.start(&s, PICKS, PICKS, &rows);
    s.sides[0].mons[0].hp = 100;
    // the holder aims Body Slam at the right foe; Follow Me on the left draws it
    rows.clear();
    s.step_doubles([Some([mv(0, 2), mv(1, 0)]), Some([mv(0, 0), mv(1, 0)])], &mut Script, Some(&mut rows)).unwrap();
    v0.update(&s, PICKS, &rows);
    v1.update(&s, PICKS, &rows);
    let hit = rows.iter().any(|r| matches!(r, Row::Hp { p: (1, 0), cause: Fx::Move(_), .. }));
    assert!(hit, "Follow Me drew the hit: {:?}", rows);
    let shellbell = ItemId::from_id("shellbell").unwrap();
    let heal = rows.iter().find_map(|r| match *r {
        Row::Hp { p, before, after, cause: Fx::Item(i), of } if i == shellbell => Some((p, before, after, of)),
        _ => None,
    });
    let (p, before, after, of) = heal.unwrap_or_else(|| panic!("no Shell Bell row: {:?}", rows));
    assert_eq!(p, (0, 0));
    assert!(after > before);
    assert_eq!(of, Some((1, 0)), "the heal names the Pokémon hit, not the one aimed at");
    assert_eq!(v1.sides[1].mons[0].item, ItemSeen::Held(shellbell), "the healed Pokémon holds Shell Bell");
    assert_eq!(v0.sides[1].mons[0].item, ItemSeen::Unknown, "the Pokémon hit does not");
    assert_eq!(v0.sides[1].mons[1].item, ItemSeen::Unknown, "the Pokémon aimed at does not");
}

/// The Shell Bell heal of one step: (holder, HP before, HP after, of).
fn shell_bell_heal(rows: &[Row]) -> (Who, u16, u16, Option<Who>) {
    let shellbell = ItemId::from_id("shellbell").unwrap();
    rows.iter()
        .find_map(|r| match *r {
            Row::Hp { p, before, after, cause: Fx::Item(i), of } if i == shellbell => Some((p, before, after, of)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no Shell Bell row: {:?}", rows))
}

#[test]
fn shell_bell_after_a_spread_move_names_the_last_target_even_unhit() {
    // Hyper Voice hits the left foe only (the right one is a Ghost); Showdown's [of] is still the last target
    let bell: Set = ("snorlax", "thickfat", "shellbell", &["hypervoice", "calmmind"]);
    let ghost: Set = ("gengar", "cursedbody", "", &["calmmind"]);
    let (p0, p1) = (roster(&[bell, WALL]), roster(&[WALL, ghost]));
    let mut rows: Vec<Row> = Vec::new();
    let mut s = State::start_doubles([&p0[..], &p1[..]], [PICKS, PICKS], &mut Script, Some(&mut rows)).unwrap();
    let mut v0 = DView::preview(0, &p0, &p1);
    let mut v1 = DView::preview(1, &p1, &p0);
    v0.start(&s, PICKS, PICKS, &rows);
    v1.start(&s, PICKS, PICKS, &rows);
    s.sides[0].mons[0].hp = 100;
    rows.clear();
    s.step_doubles([Some([mv(0, 0), mv(1, 0)]), Some([mv(1, 0), mv(0, 0)])], &mut Script, Some(&mut rows)).unwrap();
    v0.update(&s, PICKS, &rows);
    v1.update(&s, PICKS, &rows);
    let hit = |q: Who| rows.iter().any(|r| matches!(r, Row::Hp { p, cause: Fx::Move(_), .. } if *p == q));
    assert!(hit((1, 0)) && !hit((1, 1)), "only the left foe is hit: {:?}", rows);
    let (p, before, after, of) = shell_bell_heal(&rows);
    assert_eq!(p, (0, 0));
    assert!(after > before);
    assert_eq!(of, Some((1, 1)), "the heal names the last of the move's targets");
    let shellbell = ItemId::from_id("shellbell").unwrap();
    assert_eq!(v1.sides[1].mons[0].item, ItemSeen::Held(shellbell));
    assert_eq!(v0.sides[1].mons[0].item, ItemSeen::Unknown);
    assert_eq!(v0.sides[1].mons[1].item, ItemSeen::Unknown);
}

#[test]
fn shell_bell_after_a_redirected_multi_hit_heals_an_eighth_of_the_total() {
    let bell: Set = ("snorlax", "thickfat", "shellbell", &["doublehit", "calmmind"]);
    let (p0, p1) = (roster(&[bell, WALL]), roster(&[FOLLOWER, WALL]));
    let mut rows: Vec<Row> = Vec::new();
    let mut s = State::start_doubles([&p0[..], &p1[..]], [PICKS, PICKS], &mut Script, Some(&mut rows)).unwrap();
    s.sides[0].mons[0].hp = 100;
    rows.clear();
    s.step_doubles([Some([mv(0, 2), mv(1, 0)]), Some([mv(0, 0), mv(1, 0)])], &mut Script, Some(&mut rows)).unwrap();
    let hits: Vec<u16> = rows
        .iter()
        .filter_map(|r| match *r {
            Row::Hp { p: (1, 0), before, after, cause: Fx::Move(_), .. } => Some(before - after),
            _ => None,
        })
        .collect();
    assert_eq!(hits.len(), 2, "both hits drawn by Follow Me: {:?}", rows);
    let (p, before, after, of) = shell_bell_heal(&rows);
    assert_eq!(p, (0, 0));
    assert_eq!(of, Some((1, 0)), "the heal names the Pokémon hit");
    assert_eq!(after - before, (hits.iter().sum::<u16>() / 8).max(1), "one heal of an eighth of both hits");
}

#[test]
fn magician_after_a_redirected_move_steals_from_the_pokemon_hit() {
    let magician: Set = ("delphox", "magician", "", &["bodyslam", "calmmind"]);
    let follower: Set = ("clefable", "friendguard", "lightclay", &["followme", "calmmind"]);
    let wall: Set = ("snorlax", "thickfat", "leftovers", &["bodyslam", "calmmind"]);
    let (p0, p1) = (roster(&[magician, WALL]), roster(&[follower, wall]));
    let mut rows: Vec<Row> = Vec::new();
    let mut s = State::start_doubles([&p0[..], &p1[..]], [PICKS, PICKS], &mut Script, Some(&mut rows)).unwrap();
    rows.clear();
    s.step_doubles([Some([mv(0, 2), mv(1, 0)]), Some([mv(0, 0), mv(1, 0)])], &mut Script, Some(&mut rows)).unwrap();
    let (lightclay, leftovers) = (ItemId::from_id("lightclay").unwrap(), ItemId::from_id("leftovers").unwrap());
    let stolen = rows.iter().find_map(|r| match *r {
        Row::Item { p, item, what: ItemWhat::Received, of, by: Fx::Ability(_) } => Some((p, item, of)),
        _ => None,
    });
    assert_eq!(stolen, Some(((0, 0), lightclay, Some((1, 0)))), "Magician takes the redirector's item: {:?}", rows);
    assert_eq!(s.sides[0].mons[0].item, lightclay);
    assert_eq!(s.sides[1].mons[0].item, ItemId::NONE);
    assert_eq!(s.sides[1].mons[1].item, leftovers, "the Pokémon aimed at keeps its item");
}
