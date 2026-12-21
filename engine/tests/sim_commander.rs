//! Commander in doubles (data/abilities.ts commander, data/conditions.ts commanding and commanded, the
//! Champions getTarget and getRandomTarget of Showdown fa76963) and Order Up's boost, played through the
//! public API with scripted outcomes: Tatsugiri goes inside an ally Dondozo at the start, when either comes
//! in, not into a Dondozo already commanded; it cannot be hit (single-target moves at it go to Dondozo, spread
//! moves and Perish Song miss it) and passes its turns; Dondozo gets +2 to five stats once and cannot leave
//! (no switch, Roar, Dragon Tail, U-turn, Eject Button); Dondozo fainting lets Tatsugiri out. In singles
//! Commander does nothing.

use cg_engine::sim::data::*;
use cg_engine::sim::doubles::{PosChoice, PosKind};
use cg_engine::sim::outcome::{Key, Outcomes, Site};
use cg_engine::sim::state::{Request, State, Winner};
use cg_engine::sim::{Choice, Kind, MonSpec};

/// Accuracy always hits; no crits or chance effects; the lowest roll; ties and random targets go to the
/// first.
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
    fn tie_effects(&mut self, _: &Site, _: cg_engine::sim::outcome::EffectRef, _: cg_engine::sim::outcome::EffectRef) -> bool {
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
        item: if s.2.is_empty() { ItemId::NONE } else { ItemId::from_id(s.2).unwrap() },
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

fn step(s: &mut State, a: Option<[PosChoice; 2]>, b: Option<[PosChoice; 2]>) {
    s.step_doubles([a, b], &mut Script, None).unwrap();
}

fn mv(index: u8, target: i8) -> PosChoice {
    PosChoice::Move { index, mega: false, target }
}

const PASS: PosChoice = PosChoice::Pass;

fn sw(slot: u8) -> PosChoice {
    PosChoice::Switch(slot)
}

fn commanding(s: &State, side: usize, pos: usize) -> bool {
    s.sides[side].pos[pos].has_vol(conds::COMMANDING)
}

fn commanded(s: &State, side: usize, pos: usize) -> bool {
    s.sides[side].pos[pos].has_vol(conds::COMMANDED)
}

const WALL: Set = ("snorlax", "thickfat", "", &["bodyslam", "earthquake", "swordsdance", "roar"]);
const TATSU: Set = ("tatsugiri", "commander", "", &["swordsdance", "dracometeor"]);
const DOZO: Set = ("dondozo", "unaware", "", &["swordsdance", "orderup", "explosion", "uturn"]);

#[test]
fn leads_combine_and_tatsugiri_only_passes() {
    let mut s = doubles(&[WALL, WALL, WALL, WALL], &[TATSU, DOZO, WALL, WALL]);
    assert!(commanding(&s, 1, 0) && commanded(&s, 1, 1));
    assert!(!commanded(&s, 1, 0) && !commanding(&s, 1, 1));
    assert_eq!(s.sides[1].mons[1].boosts, [2, 2, 2, 2, 2, 0, 0]);
    assert_eq!(s.sides[1].mons[0].boosts, [0; 7]);
    assert_eq!(s.unimpl.count, 0, "{:?}", s.unimpl.describe());
    let o = s.doubles_options()[1];
    assert_eq!(o.kind, Kind::Turn);
    assert_eq!(o.pos[0].kind, PosKind::Pass, "commanding Tatsugiri passes");
    assert_eq!(o.pos[1].kind, PosKind::Move);
    assert!(o.pos[1].trapped && !o.pos[1].switches.iter().any(|x| *x), "Dondozo cannot switch: {:?}", o.pos[1]);
    // Tatsugiri can neither move nor be switched by its player
    let wait = Some([mv(2, 0), mv(2, 0)]);
    assert!(s.clone().step_doubles([wait, Some([mv(0, 0), mv(0, 0)])], &mut Script, None).is_err());
    assert!(s.clone().step_doubles([wait, Some([sw(2), mv(0, 0)])], &mut Script, None).is_err());
    step(&mut s, wait, Some([PASS, mv(0, 0)]));
    assert_eq!(s.sides[1].mons[0].boosts, [0; 7], "Tatsugiri did not act");
    assert_eq!(s.sides[1].mons[1].boosts[0], 4);
    assert!(commanding(&s, 1, 0) && commanded(&s, 1, 1));
}

#[test]
fn moves_at_tatsugiri_go_to_dondozo_and_spread_moves_miss_it() {
    let mut s = doubles(&[WALL, WALL, WALL, WALL], &[TATSU, DOZO, WALL, WALL]);
    // Body Slam at Tatsugiri's location (+1), Earthquake (everyone adjacent)
    step(&mut s, Some([mv(0, 1), mv(1, 0)]), Some([PASS, mv(0, 0)]));
    let (t, d) = (s.sides[1].mons[0], s.sides[1].mons[1]);
    assert_eq!(t.hp, t.maxhp, "Tatsugiri untouched");
    assert!(d.hp < d.maxhp);
    assert_eq!(d.times_attacked, 2, "both moves hit Dondozo");
    // Dragon Darts at Tatsugiri: both darts on Dondozo
    let darts: Set = ("dragapult", "clearbody", "", &["dragondarts"]);
    let mut s = doubles(&[darts, WALL, WALL, WALL], &[TATSU, DOZO, WALL, WALL]);
    step(&mut s, Some([mv(0, 1), mv(2, 0)]), Some([PASS, mv(0, 0)]));
    assert_eq!(s.sides[1].mons[0].hp, s.sides[1].mons[0].maxhp);
    assert_eq!(s.sides[1].mons[1].times_attacked, 2, "two darts on Dondozo");
}

#[test]
fn perish_song_misses_tatsugiri_and_haze_clears_dondozo() {
    let singer: Set = ("snorlax", "thickfat", "", &["perishsong", "haze"]);
    let mut s = doubles(&[singer, singer, WALL, WALL], &[TATSU, DOZO, WALL, WALL]);
    step(&mut s, Some([mv(0, 0), mv(1, 0)]), Some([PASS, mv(0, 0)]));
    assert!(!s.sides[1].pos[0].has_vol(conds::PERISHSONG), "Tatsugiri is not perished");
    assert!(s.sides[1].pos[1].has_vol(conds::PERISHSONG));
    assert_eq!(s.sides[1].mons[1].boosts, [0; 7], "Haze clears Dondozo's boosts");
    assert!(commanded(&s, 1, 1), "the condition stays: no second boost");
}

#[test]
fn dondozo_cannot_be_forced_out_or_pivot() {
    let phazer: Set = ("snorlax", "thickfat", "", &["roar", "dragontail", "whirlwind"]);
    let held: Set = ("dondozo", "unaware", "ejectbutton", &["uturn", "batonpass"]);
    let mut s = doubles(&[phazer, phazer, WALL, WALL], &[TATSU, held, WALL, WALL]);
    // Roar and Dragon Tail at Dondozo; Dondozo U-turns
    step(&mut s, Some([mv(0, 2), mv(1, 2)]), Some([PASS, mv(0, 1)]));
    assert_eq!(s.sides[1].request, Request::Move, "no switch for p2");
    assert_eq!(s.sides[1].active, [0, 1], "nobody left the field");
    assert_eq!(s.sides[1].mons[1].item, ItemId::from_id("ejectbutton").unwrap(), "Eject Button not used");
    assert!(commanding(&s, 1, 0) && commanded(&s, 1, 1));
    // Whirlwind at Tatsugiri's location; Baton Pass fails
    step(&mut s, Some([mv(2, 1), mv(2, 1)]), Some([PASS, mv(1, 0)]));
    assert_eq!(s.sides[1].request, Request::Move);
    assert_eq!(s.sides[1].active, [0, 1]);
}

#[test]
fn dondozo_fainting_lets_tatsugiri_out_and_another_dondozo_takes_it() {
    let mut s = doubles(&[WALL, WALL, WALL, WALL], &[TATSU, DOZO, DOZO, WALL]);
    // Dondozo explodes (Tatsugiri dodges it)
    step(&mut s, Some([mv(2, 0), mv(2, 0)]), Some([PASS, mv(2, 0)]));
    assert!(s.sides[1].mons[1].fainted);
    assert_eq!(s.sides[1].mons[0].hp, s.sides[1].mons[0].maxhp);
    assert!(!commanding(&s, 1, 0), "out once Dondozo fainted");
    let o = s.doubles_options()[1];
    assert_eq!(o.kind, Kind::Replace);
    assert_eq!(o.pos[0].kind, PosKind::Pass);
    step(&mut s, None, Some([PASS, sw(2)]));
    // the second Dondozo is commanded at once
    assert!(commanding(&s, 1, 0) && commanded(&s, 1, 1));
    assert_eq!(s.sides[1].mons[2].boosts, [2, 2, 2, 2, 2, 0, 0]);
    assert_eq!(s.doubles_options()[1].pos[0].kind, PosKind::Pass);
}

#[test]
fn dondozo_coming_in_cancels_tatsugiris_move() {
    let other: Set = ("tatsugiristretchy", "commander", "", &["swordsdance"]);
    let mut s = doubles(&[WALL, WALL, WALL, WALL], &[TATSU, other, DOZO, WALL]);
    assert!(!commanding(&s, 1, 0) && !commanding(&s, 1, 1), "two Tatsugiri, no Dondozo");
    assert_eq!(s.doubles_options()[1].pos[0].kind, PosKind::Move);
    // Tatsugiri chooses Swords Dance; its partner switches to Dondozo, which goes first
    step(&mut s, Some([mv(2, 0), mv(2, 0)]), Some([mv(0, 0), sw(2)]));
    assert!(commanding(&s, 1, 0) && commanded(&s, 1, 1));
    assert_eq!(s.sides[1].mons[0].boosts[0], 0, "Swords Dance was cancelled");
    assert_eq!(s.sides[1].mons[2].boosts, [2, 2, 2, 2, 2, 0, 0]);
}

#[test]
fn tatsugiri_coming_in_next_to_dondozo() {
    let mut s = doubles(&[WALL, WALL, WALL, WALL], &[WALL, DOZO, TATSU, WALL]);
    assert!(!commanded(&s, 1, 1));
    step(&mut s, Some([mv(2, 0), mv(2, 0)]), Some([sw(2), mv(0, 0)]));
    assert_eq!(s.sides[1].active[0], 2);
    assert!(commanding(&s, 1, 0) && commanded(&s, 1, 1));
    // +2 from Commander and +2 from its own Swords Dance (the switch went first)
    assert_eq!(s.sides[1].mons[1].boosts[0], 4);
}

#[test]
fn a_tatsugiri_fainted_inside_leaves_dondozo_commanded_with_its_form() {
    let sand: Set = ("tyranitar", "sandstream", "", &["swordsdance"]);
    let droopy: Set = ("tatsugiridroopy", "commander", "", &["swordsdance"]);
    let mut s = doubles(&[sand, WALL, WALL, WALL], &[TATSU, DOZO, droopy, WALL]);
    assert!(commanding(&s, 1, 0));
    s.sides[1].mons[0].hp = 1;
    step(&mut s, Some([mv(0, 0), mv(2, 0)]), Some([PASS, mv(0, 0)]));
    assert!(s.sides[1].mons[0].fainted, "the sandstorm reaches Tatsugiri inside");
    assert!(commanded(&s, 1, 1));
    step(&mut s, None, Some([sw(2), PASS]));
    assert!(!commanding(&s, 1, 0), "the Dondozo is taken");
    let o = s.doubles_options()[1];
    assert_eq!(o.pos[0].kind, PosKind::Move);
    assert!(o.pos[1].trapped, "Dondozo still cannot switch");
    // Order Up: +1 Attack from the fainted Curly Tatsugiri, not Defense from the Droopy one
    step(&mut s, Some([mv(0, 0), mv(2, 0)]), Some([mv(0, 0), mv(1, 1)]));
    assert_eq!(s.sides[1].mons[1].boosts[0], 2 + 2 + 1);
    assert_eq!(s.sides[1].mons[1].boosts[1], 2);
}

#[test]
fn order_up_boosts_by_the_commanding_form() {
    for (form, stat) in [("tatsugiri", 0usize), ("tatsugiridroopy", 1), ("tatsugiristretchy", 4)] {
        let t: Set = (form, "commander", "", &["swordsdance"]);
        let mut s = doubles(&[WALL, WALL, WALL, WALL], &[t, DOZO, WALL, WALL]);
        step(&mut s, Some([mv(2, 0), mv(2, 0)]), Some([PASS, mv(1, 1)]));
        let mut want = [2, 2, 2, 2, 2, 0, 0];
        want[stat] += 1;
        assert_eq!(s.sides[1].mons[1].boosts, want, "{}", form);
    }
    // without a Tatsugiri inside: damage only
    let mut s = doubles(&[WALL, WALL, WALL, WALL], &[WALL, DOZO, WALL, WALL]);
    step(&mut s, Some([mv(2, 0), mv(2, 0)]), Some([mv(2, 0), mv(1, 1)]));
    assert_eq!(s.sides[1].mons[1].boosts, [0; 7]);
    assert!(s.sides[0].mons[0].hp < s.sides[0].mons[0].maxhp);
}

#[test]
fn transformed_pokemon_do_not_combine() {
    // Imposter Ditto becomes the Dondozo across from it
    let imposter: Set = ("ditto", "imposter", "", &["transform"]);
    let mut s = doubles(&[DOZO, WALL, WALL, WALL], &[TATSU, imposter, WALL, WALL]);
    assert_eq!(s.sides[1].mons[1].species, SpeciesId::from_id("dondozo").unwrap());
    assert!(!commanding(&s, 1, 0) && !commanded(&s, 1, 1));
    step(&mut s, Some([mv(0, 0), mv(2, 0)]), Some([mv(0, 0), mv(0, 0)]));
    assert!(!commanding(&s, 1, 0));
    // Transform into Dondozo
    let ditto: Set = ("ditto", "limber", "", &["transform"]);
    let mut s = doubles(&[WALL, DOZO, WALL, WALL], &[TATSU, ditto, WALL, WALL]);
    step(&mut s, Some([mv(2, 0), mv(0, 0)]), Some([mv(0, 0), mv(0, 2)]));
    assert!(s.sides[1].mons[1].transformed);
    assert!(!commanding(&s, 1, 0) && !commanded(&s, 1, 1));
}

#[test]
fn gastro_acid_and_skill_swap_at_tatsugiri_land_on_dondozo() {
    let user: Set = ("snorlax", "thickfat", "", &["gastroacid", "skillswap"]);
    let mut s = doubles(&[user, user, WALL, WALL], &[TATSU, DOZO, WALL, WALL]);
    step(&mut s, Some([mv(0, 1), mv(1, 1)]), Some([PASS, mv(0, 0)]));
    assert!(!s.sides[1].pos[0].has_vol(conds::GASTROACID));
    assert_eq!(s.sides[1].mons[0].ability, abilities::COMMANDER);
    assert!(s.sides[1].pos[1].has_vol(conds::GASTROACID), "Gastro Acid went to Dondozo");
    assert!(commanding(&s, 1, 0) && commanded(&s, 1, 1));
}

/// Marks a side's back two fainted, so the two leads are all it has left.
fn leads_only(s: &mut State, side: usize) {
    for slot in 2..4 {
        let m = &mut s.sides[side].mons[slot];
        m.hp = 0;
        m.fainted = true;
    }
    s.sides[side].pokemon_left = 2;
    s.sides[side].total_fainted = 2;
}

#[test]
fn the_last_tatsugiri_comes_out_and_the_game_goes_on() {
    let memento: Set = ("dondozo", "unaware", "", &["memento"]);
    let mut s = doubles(&[WALL, WALL, WALL, WALL], &[TATSU, memento, WALL, WALL]);
    leads_only(&mut s, 1);
    step(&mut s, Some([mv(2, 0), mv(2, 0)]), Some([PASS, mv(0, 1)]));
    assert!(s.sides[1].mons[1].fainted && !s.ended);
    assert!(!commanding(&s, 1, 0));
    let o = s.doubles_options()[1];
    assert_eq!(o.kind, Kind::Turn);
    assert_eq!(o.pos[0].kind, PosKind::Move, "Tatsugiri acts again");
    step(&mut s, Some([mv(2, 0), mv(2, 0)]), Some([mv(0, 0), PASS]));
    assert_eq!(s.sides[1].mons[0].boosts[0], 2);
}

#[test]
fn a_side_wins_while_its_tatsugiri_is_inside() {
    let quake: Set = ("dondozo", "unaware", "", &["earthquake"]);
    let mut s = doubles(&[WALL, WALL, WALL, WALL], &[TATSU, quake, WALL, WALL]);
    leads_only(&mut s, 0);
    s.sides[0].mons[0].hp = 1;
    s.sides[0].mons[1].hp = 1;
    step(&mut s, Some([mv(2, 0), mv(2, 0)]), Some([PASS, mv(0, 0)]));
    assert!(s.ended);
    assert_eq!(s.winner, Winner::Side(1));
    assert_eq!(s.sides[1].mons[0].hp, s.sides[1].mons[0].maxhp, "its own Earthquake misses Tatsugiri");
}

#[test]
fn commander_does_nothing_in_singles() {
    let t: Set = ("tatsugiri", "commander", "", &["swordsdance"]);
    let d: Set = ("dondozo", "unaware", "", &["orderup"]);
    let mut s = State::start([&team(&[WALL, WALL, WALL]), &team(&[t, d, WALL])], [[0, 1, 2], [0, 1, 2]], &mut Script).unwrap();
    assert_eq!(s.unimpl.count, 0);
    s.step([Some(Choice::Move { index: 2, mega: false }), Some(Choice::Move { index: 0, mega: false })], &mut Script).unwrap();
    assert_eq!(s.sides[1].mons[0].boosts[0], 2, "Tatsugiri acts");
    s.step([Some(Choice::Move { index: 2, mega: false }), Some(Choice::Switch(1))], &mut Script).unwrap();
    s.step([Some(Choice::Move { index: 2, mega: false }), Some(Choice::Move { index: 0, mega: false })], &mut Script).unwrap();
    assert!(s.sides.iter().all(|sd| sd.pos.iter().all(|p| !p.has_vol(conds::COMMANDING) && !p.has_vol(conds::COMMANDED))));
    assert_eq!(s.sides[1].mons[1].boosts, [0; 7], "Order Up only deals damage");
    assert_eq!(s.unimpl.count, 0, "{:?}", s.unimpl.describe());
}

#[test]
fn a_mega_evolution_chosen_before_going_inside_does_not_happen() {
    let mega: Set = ("tatsugiri", "commander", "tatsugirinite", &["swordsdance"]);
    let mut s = doubles(&[WALL, WALL, WALL, WALL], &[mega, WALL, DOZO, WALL]);
    assert!(s.doubles_options()[1].pos[0].mega);
    step(&mut s, Some([mv(2, 0), mv(2, 0)]), Some([PosChoice::Move { index: 0, mega: true, target: 0 }, sw(2)]));
    let t = &s.sides[1].mons[0];
    assert!(commanding(&s, 1, 0));
    assert_eq!(t.species, species::TATSUGIRI, "no Mega Evolution");
    assert_eq!(t.ability, abilities::COMMANDER);
    assert!(!s.sides[1].mega_spent && t.can_mega.is_some(), "the side keeps its Mega Evolution");
}
