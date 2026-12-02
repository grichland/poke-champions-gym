//! Regulation M-D in the engine, played through the public API with scripted outcomes: Special Order, the
//! Champions changes to Flash Fire, Stalwart and Toxic Boost, Battle Bond Greninja and its Mega, the new moves
//! (Magma Storm, Thunder Cage, Mist Ball, Luster Purge, Crush Grip, Dragon Energy, Doodle, Conversion,
//! Conversion 2, Order Up), the Showdown fixes since c0845f33d (trapping immunity, Last Resort, Struggle recoil)
//! and the abilities the new Pokémon bring into play.

use cg_engine::sim::data::*;
use cg_engine::sim::outcome::{Key, Outcomes, Site};
use cg_engine::sim::outcome::EffectRef;
use cg_engine::sim::state::State;
use cg_engine::sim::log::Fx;
use cg_engine::sim::{Choice, Kind, MonSpec, Row};

/// Accuracy always hits; no crits; chance effects as `procs` says; the lowest of every range; ties go to the
/// first named; every pick is the first entry.
#[derive(Default)]
struct Script {
    procs: bool,
    /// string picks drawn so far
    picks: usize,
}

impl Outcomes for Script {
    fn chance(&mut self, site: &Site, _: u32, _: u32) -> bool {
        match site.key {
            Key::Accuracy | Key::Protect => true,
            Key::Crit => false,
            _ => self.procs,
        }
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
        self.picks += 1;
        0
    }
}

fn mv(id: &str) -> MoveId {
    MoveId::from_id(id).unwrap_or_else(|| panic!("move {}", id))
}

fn ab(id: &str) -> AbilityId {
    AbilityId::from_id(id).unwrap_or_else(|| panic!("ability {}", id))
}

fn sp(id: &str) -> SpeciesId {
    SpeciesId::from_id(id).unwrap_or_else(|| panic!("species {}", id))
}

fn it(id: &str) -> ItemId {
    if id.is_empty() {
        return ItemId::NONE;
    }
    ItemId::from_id(id).unwrap_or_else(|| panic!("item {}", id))
}

/// species, ability, item, moves
type Set<'a> = (&'a str, &'a str, &'a str, &'a [&'a str]);

fn spec(s: &Set) -> MonSpec {
    let mut m = [MoveId::NONE; 4];
    for (i, x) in s.3.iter().enumerate() {
        m[i] = mv(x);
    }
    MonSpec {
        species: sp(s.0),
        ability: ab(s.1),
        item: it(s.2),
        moves: m,
        nmoves: s.3.len() as u8,
        nature: nature_from_id("serious").unwrap(),
        evs: [0; 6],
        gender: 1,
    }
}

/// Teams of up to three (brought in that order); the rest of the six repeat slot 0 without its item.
fn battle(p1: &[Set], p2: &[Set], o: &mut Script) -> State {
    let team = |t: &[Set]| -> Vec<MonSpec> {
        let mut v: Vec<MonSpec> = t.iter().map(spec).collect();
        while v.len() < 6 {
            let mut x = spec(&t[0]);
            x.item = ItemId::NONE;
            v.push(x);
        }
        v
    };
    State::start([&team(p1), &team(p2)], [[0, 1, 2], [0, 1, 2]], o).unwrap()
}

fn m(i: u8) -> Option<Choice> {
    Some(Choice::Move { index: i, mega: false })
}

fn mega(i: u8) -> Option<Choice> {
    Some(Choice::Move { index: i, mega: true })
}

fn sw(s: u8) -> Option<Choice> {
    Some(Choice::Switch(s))
}

/// a move that changes nothing the test looks at
const WAIT: &[&str] = &["swordsdance"];
const SLAM: &[&str] = &["bodyslam"];

/// The HP side 1 loses to side 0's move 0 after `turns` turns of the given choices (side 1 waits).
fn lost(st: &mut State, o: &mut Script, side: usize, choices: [Option<Choice>; 2]) -> u16 {
    let hp = st.single_mon(side).hp;
    st.step(choices, o).unwrap();
    hp - st.single_mon(side).hp
}

fn ratio(a: u16, b: u16) -> f64 {
    a as f64 / b as f64
}

// ------------------------------------------------------------------------------------------ abilities

#[test]
fn special_order_on_entry_and_on_mega_evolution() {
    let mut o = Script::default();
    let st = battle(&[("tatsugiri", "specialorder", "", WAIT)], &[("snorlax", "thickfat", "", WAIT)], &mut o);
    assert_eq!(st.single_mon(0).boosts[2], 1, "+1 SpA on entry");
    // Tatsugirinite serves all three forms; the Mega's ability starts on the form change
    for (form, to) in [("tatsugiri", "tatsugiricurlymega"), ("tatsugiridroopy", "tatsugiridroopymega"), ("tatsugiristretchy", "tatsugiristretchymega")] {
        let mut st = battle(&[(form, "stormdrain", "tatsugirinite", WAIT)], &[("snorlax", "thickfat", "", WAIT)], &mut o);
        assert_eq!(st.single_mon(0).boosts[2], 0);
        assert!(st.options()[0].mega, "{}", form);
        st.step([mega(0), m(0)], &mut o).unwrap();
        let t = st.single_mon(0);
        assert_eq!(t.species, sp(to));
        assert_eq!(t.ability, ab("specialorder"));
        assert_eq!((t.boosts[0], t.boosts[2]), (2, 1), "Swords Dance and Special Order on the Mega turn");
        assert_eq!(st.unimpl.count, 0);
    }
}

/// Mega Heatran's Flamethrower damage on Toxapex on turn 2; turn 1 the foe uses `foe_first` on Heatran.
fn heatran_mega_flamethrower(foe_first: &str, o: &mut Script) -> (u16, State) {
    let mut st = battle(&[("heatran", "flashfire", "heatranite", &["flamethrower", "swordsdance"])], &[("toxapex", "regenerator", "", &[foe_first, "swordsdance"])], o);
    st.step([m(1), m(0)], o).unwrap();
    let hp = st.single_mon(1).hp;
    st.step([mega(0), m(1)], o).unwrap();
    (hp - st.single_mon(1).hp, st)
}

#[test]
fn flash_fire_survives_mega_evolution() {
    let mut o = Script::default();
    let (boosted, st) = heatran_mega_flamethrower("flamethrower", &mut o);
    let h = st.single_mon(0);
    assert_eq!(h.species, sp("heatranmega"));
    assert_eq!(h.ability, ab("watercompaction"));
    assert_eq!(h.hp, h.maxhp, "Flash Fire took the Flamethrower");
    assert!(st.sides[0].single_pos().has_vol(conds::FLASHFIRE), "the volatile outlasts the ability change");
    let (plain, st) = heatran_mega_flamethrower("swordsdance", &mut o);
    assert!(!st.sides[0].single_pos().has_vol(conds::FLASHFIRE));
    let r = ratio(boosted, plain);
    assert!((1.4..1.6).contains(&r), "{} vs {}", boosted, plain);
}

#[test]
fn flash_fire_survives_losing_the_ability() {
    let mut o = Script::default();
    // turn 1 the foe fires into Flash Fire; turn 2 Simple Beam replaces the ability; turn 3 Heatran attacks
    let run = |first: &str, o: &mut Script| {
        let mut st = battle(&[("heatran", "flashfire", "", &["flamethrower", "swordsdance"])], &[("toxapex", "regenerator", "", &[first, "simplebeam", "swordsdance"])], o);
        st.step([m(1), m(0)], o).unwrap();
        st.step([m(1), m(1)], o).unwrap();
        assert_eq!(st.single_mon(0).ability, ab("simple"));
        let d = lost(&mut st, o, 1, [m(0), m(2)]);
        (d, st.sides[0].single_pos().has_vol(conds::FLASHFIRE))
    };
    let (boosted, kept) = run("flamethrower", &mut o);
    let (plain, none) = run("swordsdance", &mut o);
    assert!(kept && !none);
    let r = ratio(boosted, plain);
    assert!((1.4..1.6).contains(&r), "{} vs {}", boosted, plain);
    // Skill Swap hands the ability over; the volatile stays with Heatran
    let mut st = battle(&[("heatran", "flashfire", "", &["swordsdance"])], &[("toxapex", "regenerator", "", &["flamethrower", "skillswap"])], &mut o);
    st.step([m(0), m(0)], &mut o).unwrap();
    st.step([m(0), m(1)], &mut o).unwrap();
    assert_eq!(st.single_mon(0).ability, ab("regenerator"));
    assert!(st.sides[0].single_pos().has_vol(conds::FLASHFIRE));
}

#[test]
fn stalwart_passes_substitutes_but_not_screens() {
    let mut o = Script::default();
    for (a, para) in [("stalwart", true), ("sturdy", false)] {
        // Alakazam (faster) makes a substitute; then Archaludon's Thunder Wave
        let mut st = battle(&[("archaludon", a, "", &["thunderwave", "irondefense"])], &[("alakazam", "synchronize", "", &["substitute", "calmmind"])], &mut o);
        st.step([m(1), m(0)], &mut o).unwrap();
        assert!(st.sides[1].single_pos().has_vol(conds::SUBSTITUTE));
        st.step([m(0), m(1)], &mut o).unwrap();
        assert_eq!(st.single_mon(1).status == Status::Par, para, "{}", a);
    }
    // a damaging move hits the Pokémon behind the substitute
    let mut st = battle(&[("archaludon", "stalwart", "", &["bodyslam"])], &[("garchomp", "roughskin", "", &["substitute", "swordsdance"])], &mut o);
    st.step([m(0), m(0)], &mut o).unwrap();
    let hp = st.single_mon(1).hp;
    st.step([m(0), m(1)], &mut o).unwrap();
    assert!(st.single_mon(1).hp < hp, "Body Slam went past the substitute");
    assert!(st.sides[1].single_pos().has_vol(conds::SUBSTITUTE), "and left it standing");
    // Reflect still halves its physical damage
    let dmg = |foe: &str, o: &mut Script| {
        let mut st = battle(&[("archaludon", "stalwart", "", &["bodyslam", "irondefense"])], &[("snorlax", "thickfat", "", &[foe, "swordsdance"])], o);
        st.step([m(1), m(0)], o).unwrap();
        lost(&mut st, o, 1, [m(0), m(1)])
    };
    let (screened, open) = (dmg("reflect", &mut o), dmg("swordsdance", &mut o));
    let r = ratio(screened, open);
    assert!((0.45..0.55).contains(&r), "{} vs {}", screened, open);
}

#[test]
fn toxic_boost_doubles_physical_power() {
    let mut o = Script::default();
    let dmg = |a: &str, o: &mut Script| {
        let mut st = battle(&[("zangoose", a, "", &["bodyslam", "swordsdance"])], &[("corviknight", "pressure", "", &["toxic", "swordsdance"])], o);
        st.step([m(1), m(0)], o).unwrap();
        assert_eq!(st.single_mon(0).status, Status::Tox);
        lost(&mut st, o, 1, [m(0), m(1)])
    };
    let (with, without) = (dmg("toxicboost", &mut o), dmg("pressure", &mut o));
    let r = ratio(with, without);
    assert!((1.9..2.1).contains(&r), "{} vs {}", with, without);
}

/// Greninja-Bond's Dark Pulse until a foe faints; the foe's replacement comes in. Returns the turns taken.
fn ko(st: &mut State, o: &mut Script, choice: Option<Choice>) -> u32 {
    let left = st.sides[1].pokemon_left;
    let mut turns = 0;
    let mut c = choice;
    while st.sides[1].pokemon_left == left {
        st.step([c, m(0)], o).unwrap();
        c = m(0);
        turns += 1;
        assert!(turns < 6);
    }
    if !st.ended && st.options()[1].kind == Kind::Replace {
        let next = st.options()[1].switch_list()[0];
        st.step([None, sw(next)], o).unwrap();
    }
    turns
}

#[test]
fn battle_bond_once_per_battle() {
    let mut o = Script::default();
    let foes: &[Set] = &[("gengar", "cursedbody", "", WAIT), ("gengar", "cursedbody", "", WAIT), ("gengar", "cursedbody", "", WAIT)];
    let mut st = battle(&[("greninjabond", "battlebond", "", &["darkpulse"])], foes, &mut o);
    ko(&mut st, &mut o, m(0));
    assert_eq!(&st.single_mon(0).boosts[..5], &[1, 0, 1, 0, 1], "+1 Atk, SpA, Spe after the first KO");
    ko(&mut st, &mut o, m(0));
    assert_eq!(&st.single_mon(0).boosts[..5], &[1, 0, 1, 0, 1], "only once a battle");
    assert_eq!(st.unimpl.count, 0);
    // Greninja (not the Bond form) with the ability does nothing
    let mut st = battle(&[("greninja", "battlebond", "", &["darkpulse"])], foes, &mut o);
    ko(&mut st, &mut o, m(0));
    assert_eq!(st.single_mon(0).boosts[..5], [0; 5]);
}

#[test]
fn battle_bond_shows_its_ability_after_the_boosts() {
    // Showdown: the boost (its `-ability ... boost` line), then `-activate|ability: Battle Bond` (rig rows, seed 212)
    let mut o = Script::default();
    let foes: &[Set] = &[("gengar", "cursedbody", "", WAIT), ("gengar", "cursedbody", "", WAIT), ("gengar", "cursedbody", "", WAIT)];
    let mut st = battle(&[("greninjabond", "battlebond", "", &["darkpulse"])], foes, &mut o);
    let mut found = false;
    for _ in 0..6 {
        let mut rows = Vec::new();
        st.step_logged([m(0), m(0)], &mut o, &mut rows).unwrap();
        if let Some(i) = rows.iter().position(|r| matches!(r, Row::Boost { by: Fx::Ability(a), .. } if *a == ab("battlebond"))) {
            assert!(matches!(rows.get(i + 1), Some(Row::Ability { ab: a, of: None, .. }) if *a == ab("battlebond")), "{:?}", &rows[i..]);
            found = true;
            break;
        }
    }
    assert!(found, "Battle Bond acted");
}

#[test]
fn battle_bond_greninja_mega_evolves_and_keeps_the_boost() {
    let mut o = Script::default();
    let foes: &[Set] = &[("gengar", "cursedbody", "", WAIT), ("gengar", "cursedbody", "", WAIT), ("gengar", "cursedbody", "", WAIT)];
    let mut st = battle(&[("greninjabond", "battlebond", "greninjite", &["darkpulse"])], foes, &mut o);
    assert!(st.options()[0].mega, "Greninjite takes Greninja-Bond to Mega Greninja");
    ko(&mut st, &mut o, m(0));
    assert_eq!(st.single_mon(0).boosts[2], 1);
    ko(&mut st, &mut o, mega(0));
    let g = st.single_mon(0);
    assert_eq!(g.species, sp("greninjamega"));
    assert_eq!(g.ability, ab("protean"));
    assert_eq!(&g.boosts[..5], &[1, 0, 1, 0, 1], "the boosts stay, no second Battle Bond");
    // Mega on the first turn: Protean from then on, Battle Bond never acts
    let mut st = battle(&[("greninjabond", "battlebond", "greninjite", &["darkpulse"])], foes, &mut o);
    ko(&mut st, &mut o, mega(0));
    assert_eq!(st.single_mon(0).boosts[..5], [0; 5]);
}

// ------------------------------------------------------------------------------------------ moves

#[test]
fn magma_storm_and_thunder_cage_trap() {
    let mut o = Script::default();
    for (user, mvid) in [("heatran", "magmastorm"), ("regieleki", "thundercage")] {
        let mut st = battle(&[(user, "pressure", "", &[mvid])], &[("snorlax", "thickfat", "", WAIT), ("garchomp", "roughskin", "", WAIT)], &mut o);
        st.step([m(0), m(0)], &mut o).unwrap();
        let v = st.sides[1].single_pos().vol(conds::PARTIALLYTRAPPED).copied();
        assert!(v.is_some_and(|v| v.mv == mv(mvid)), "{}", mvid);
        assert!(st.options()[1].switches.iter().all(|x| !x), "{}: the foe cannot switch", mvid);
        assert_eq!(st.unimpl.count, 0);
    }
}

#[test]
fn mist_ball_and_luster_purge_lower_spa_and_spd() {
    let mut o = Script { procs: true, ..Script::default() };
    let mut st = battle(&[("latias", "levitate", "", &["mistball", "lusterpurge"])], &[("snorlax", "thickfat", "", WAIT)], &mut o);
    st.step([m(0), m(0)], &mut o).unwrap();
    assert_eq!(st.single_mon(1).boosts[2], -1);
    st.step([m(1), m(0)], &mut o).unwrap();
    assert_eq!(st.single_mon(1).boosts[3], -1);
    assert_eq!(st.unimpl.count, 0);
}

#[test]
fn crush_grip_and_dragon_energy_scale_with_hp() {
    let mut o = Script::default();
    // Crush Grip: weaker on a damaged target
    let mut st = battle(&[("regigigas", "pressure", "", &["crushgrip"])], &[("snorlax", "thickfat", "", WAIT)], &mut o);
    let first = lost(&mut st, &mut o, 1, [m(0), m(0)]);
    let second = lost(&mut st, &mut o, 1, [m(0), m(0)]);
    assert!(second < first, "{} then {}", first, second);
    assert_eq!(st.unimpl.count, 0);
    // Dragon Energy: weaker from a damaged user
    let dmg = |foe: &str, o: &mut Script| {
        let mut st = battle(&[("regidrago", "pressure", "", &["dragonenergy", "swordsdance"])], &[("corviknight", "pressure", "", &[foe, "swordsdance"])], o);
        st.step([m(1), m(0)], o).unwrap();
        let hurt = st.single_mon(0).hp < st.single_mon(0).maxhp;
        (lost(&mut st, o, 1, [m(0), m(1)]), hurt)
    };
    let ((weak, hurt), (full, whole)) = (dmg("bodyslam", &mut o), dmg("swordsdance", &mut o));
    assert!(hurt && !whole);
    assert!(weak < full, "{} vs {}", weak, full);
}

#[test]
fn doodle_copies_the_target_ability() {
    let mut o = Script::default();
    let mut st = battle(&[("porygonz", "adaptability", "", &["doodle"])], &[("garchomp", "roughskin", "", WAIT)], &mut o);
    st.step([m(0), m(0)], &mut o).unwrap();
    assert_eq!(st.single_mon(0).ability, ab("roughskin"));
    // the same ability already: it fails, nothing changes
    st.step([m(0), m(0)], &mut o).unwrap();
    assert_eq!(st.single_mon(0).ability, ab("roughskin"));
    // Battle Bond cannot be copied (failroleplay)
    let mut st = battle(&[("porygonz", "adaptability", "", &["doodle"])], &[("greninjabond", "battlebond", "", WAIT)], &mut o);
    st.step([m(0), m(0)], &mut o).unwrap();
    assert_eq!(st.single_mon(0).ability, ab("adaptability"));
    assert_eq!(st.unimpl.count, 0);
}

#[test]
fn conversion_takes_the_first_move_type() {
    let mut o = Script::default();
    let mut st = battle(&[("porygonz", "adaptability", "", &["flamethrower", "conversion"])], &[("snorlax", "thickfat", "", WAIT)], &mut o);
    st.step([m(1), m(0)], &mut o).unwrap();
    let p = st.single_mon(0);
    assert_eq!(&p.types[..p.ntypes as usize], &[Type::Fire]);
    // its own type already: fails
    let mut st = battle(&[("porygonz", "adaptability", "", &["bodyslam", "conversion"])], &[("snorlax", "thickfat", "", WAIT)], &mut o);
    st.step([m(1), m(0)], &mut o).unwrap();
    let p = st.single_mon(0);
    assert_eq!(&p.types[..p.ntypes as usize], &[Type::Normal]);
    assert_eq!(st.unimpl.count, 0);
}

#[test]
fn conversion_2_resists_the_last_move_as_used() {
    let mut o = Script::default();
    // the first resisting type in type-chart order: Dragon resists Fire
    let mut st = battle(&[("porygonz", "adaptability", "", &["conversion2"])], &[("alakazam", "synchronize", "", &["flamethrower"])], &mut o);
    st.step([m(0), m(0)], &mut o).unwrap();
    let p = st.single_mon(0);
    assert_eq!(&p.types[..p.ntypes as usize], &[Type::Dragon]);
    // Pixilate made Hyper Voice Fairy: Fire is the first type that resists it (Ghost would be Normal's)
    let mut st = battle(&[("porygonz", "adaptability", "", &["conversion2"])], &[("alakazam", "pixilate", "", &["hypervoice"])], &mut o);
    st.step([m(0), m(0)], &mut o).unwrap();
    let p = st.single_mon(0);
    assert_eq!(&p.types[..p.ntypes as usize], &[Type::Fire]);
    // no move used by the target yet (the user moves first): fails
    let mut st = battle(&[("alakazam", "synchronize", "", &["conversion2"])], &[("snorlax", "thickfat", "", WAIT)], &mut o);
    st.step([m(0), m(0)], &mut o).unwrap();
    let p = st.single_mon(0);
    assert_eq!(&p.types[..p.ntypes as usize], &[Type::Psychic]);
    assert_eq!(st.unimpl.count, 0);
}

#[test]
fn conversion_2_with_one_candidate_draws_nothing() {
    // Shadow Ball: Normal is immune but the user is Normal already, so Dark is the only type; a certain pick is
    // no event (CONTRACT.md section 5), as Showdown's oracle reports it (rig, Reg M-D pool, seed 202 battle 803)
    let mut o = Script::default();
    let mut st = battle(&[("porygonz", "adaptability", "", &["conversion2"])], &[("alakazam", "synchronize", "", &["shadowball"])], &mut o);
    st.step([m(0), m(0)], &mut o).unwrap();
    let p = st.single_mon(0);
    assert_eq!(&p.types[..p.ntypes as usize], &[Type::Dark]);
    assert_eq!(o.picks, 0);
    // two candidates (Fire: Dragon, Fire, Rock, Water) still draw
    let mut st = battle(&[("porygonz", "adaptability", "", &["conversion2"])], &[("alakazam", "synchronize", "", &["flamethrower"])], &mut o);
    st.step([m(0), m(0)], &mut o).unwrap();
    assert_eq!(o.picks, 1);
    assert_eq!(st.unimpl.count, 0);
}

#[test]
fn order_up_in_singles_only_deals_damage() {
    let mut o = Script::default();
    for form in ["tatsugiri", "tatsugiridroopy", "tatsugiristretchy"] {
        let mut st = battle(&[(form, "commander", "", &["orderup"])], &[("snorlax", "thickfat", "", WAIT)], &mut o);
        let d = lost(&mut st, &mut o, 1, [m(0), m(0)]);
        assert!(d > 0);
        assert_eq!(st.single_mon(0).boosts, [0; 7], "{}: no commanded Dondozo, no boost", form);
    }
}

// ------------------------------------------------------------------------------------------ Showdown fixes

#[test]
fn trapping_moves_fail_on_ghosts() {
    let mut o = Script::default();
    for mvid in ["block", "meanlook"] {
        let mut st = battle(&[("snorlax", "thickfat", "", &[mvid])], &[("gengar", "cursedbody", "", WAIT), ("garchomp", "roughskin", "", WAIT)], &mut o);
        st.step([m(0), m(0)], &mut o).unwrap();
        assert!(!st.sides[1].single_pos().has_vol(conds::TRAPPED), "{}", mvid);
        let mut st = battle(&[("snorlax", "thickfat", "", &[mvid])], &[("garchomp", "roughskin", "", WAIT), ("gengar", "cursedbody", "", WAIT)], &mut o);
        st.step([m(0), m(0)], &mut o).unwrap();
        assert!(st.sides[1].single_pos().has_vol(conds::TRAPPED), "{}", mvid);
    }
    // Jaw Lock: neither side is trapped when either is a Ghost
    let mut st = battle(&[("snorlax", "thickfat", "", &["jawlock"])], &[("gengar", "cursedbody", "", WAIT)], &mut o);
    st.step([m(0), m(0)], &mut o).unwrap();
    assert!(!st.sides[0].single_pos().has_vol(conds::TRAPPED) && !st.sides[1].single_pos().has_vol(conds::TRAPPED));
    let mut st = battle(&[("snorlax", "thickfat", "", &["jawlock"])], &[("garchomp", "roughskin", "", WAIT)], &mut o);
    st.step([m(0), m(0)], &mut o).unwrap();
    assert!(st.sides[0].single_pos().has_vol(conds::TRAPPED) && st.sides[1].single_pos().has_vol(conds::TRAPPED));
}

#[test]
fn no_retreat_on_a_ghost_holds_trapped_but_can_switch() {
    // Showdown a99ea8717 took Ghost's immunity to the `trapped` volatile out of the type chart: No Retreat adds it
    // to a Ghost too (rig, stage 5, seed 203 battle 1628), and the trap itself still checks Ghost
    let mut o = Script::default();
    let mut st = battle(&[("gengar", "cursedbody", "", &["noretreat"]), ("snorlax", "thickfat", "", WAIT)], &[("snorlax", "thickfat", "", WAIT)], &mut o);
    st.step([m(0), m(0)], &mut o).unwrap();
    let pos = st.sides[0].single_pos();
    assert!(pos.has_vol(conds::NORETREAT) && pos.has_vol(conds::TRAPPED));
    assert!(st.options()[0].switches.iter().any(|&x| x), "a Ghost is never trapped");
    // not a Ghost: trapped
    let mut st = battle(&[("snorlax", "thickfat", "", &["noretreat"]), ("garchomp", "roughskin", "", WAIT)], &[("snorlax", "thickfat", "", WAIT)], &mut o);
    st.step([m(0), m(0)], &mut o).unwrap();
    let pos = st.sides[0].single_pos();
    assert!(pos.has_vol(conds::NORETREAT) && pos.has_vol(conds::TRAPPED));
    assert!(!st.options()[0].switches.iter().any(|&x| x));
    assert_eq!(st.unimpl.count, 0);
}

#[test]
fn dragon_darts_in_singles_counts_both_hits_for_rage_fist() {
    // getSmartTargets clears smartTarget when the target has no ally, so timesAttacked gains hit - 1 = 2, not 1
    // (rig, focus 5, seed 204 battle 465: Rage Fist at 250 after two Dragon Darts)
    let mut o = Script::default();
    let mut st = battle(&[("garchomp", "roughskin", "", &["dragondarts"])], &[("snorlax", "thickfat", "", WAIT)], &mut o);
    st.step([m(0), m(0)], &mut o).unwrap();
    assert_eq!(st.single_mon(1).times_attacked, 2);
    assert_eq!(st.unimpl.count, 0);
}

#[test]
fn last_resort_is_disabled_until_usable() {
    let mut o = Script::default();
    let mut st = battle(&[("snorlax", "thickfat", "", &["lastresort", "swordsdance"])], &[("corviknight", "pressure", "", &["roost"])], &mut o);
    assert!(!st.options()[0].moves[0], "Swords Dance not used yet");
    assert!(st.options()[0].moves[1]);
    st.step([m(1), m(0)], &mut o).unwrap();
    assert!(st.options()[0].moves[0], "every other move used");
    assert_eq!(st.sides[0].mons[st.sides[0].single_slot()].moves[0].disabled, false);
    // alone it can never be used: Struggle
    let st = battle(&[("snorlax", "thickfat", "", &["lastresort"])], &[("corviknight", "pressure", "", &["roost"])], &mut o);
    assert!(!st.options()[0].moves[0]);
    assert!(st.options()[0].struggle);
}

#[test]
fn struggle_recoils_into_a_substitute() {
    let mut o = Script::default();
    // Alakazam (faster) makes a substitute, then taunts; Snorlax has only a status move and must Struggle
    let mut st = battle(&[("snorlax", "thickfat", "", WAIT)], &[("alakazam", "synchronize", "", &["substitute", "taunt", "calmmind"])], &mut o);
    st.step([m(0), m(0)], &mut o).unwrap();
    st.step([m(0), m(1)], &mut o).unwrap();
    assert!(st.options()[0].struggle);
    let s = *st.single_mon(0);
    st.step([m(cg_engine::sim::battle::STRUGGLE), m(2)], &mut o).unwrap();
    assert!(st.sides[1].single_pos().has_vol(conds::SUBSTITUTE) || st.single_mon(1).hp == st.single_mon(1).maxhp - st.single_mon(1).maxhp / 4);
    let recoil = (s.base_maxhp as f64 / 4.0).round() as u16;
    assert_eq!(st.single_mon(0).hp, s.hp - recoil, "a quarter of its HP although the substitute took the hit");
}

// ------------------------------------------------------------------------------------------ newly reachable abilities

#[test]
fn slow_start_halves_attack_for_five_turns() {
    let mut o = Script::default();
    let dmg = |a: &str, o: &mut Script| {
        let mut st = battle(&[("regigigas", a, "", &["bodyslam", "swordsdance"])], &[("corviknight", "pressure", "", WAIT)], o);
        (lost(&mut st, o, 1, [m(0), m(0)]), st)
    };
    let ((slow, mut st), (full, _)) = (dmg("slowstart", &mut o), dmg("pressure", &mut o));
    let r = ratio(slow, full);
    assert!((0.45..0.55).contains(&r), "{} vs {}", slow, full);
    let mut turns = 1;
    while st.single_mon(0).ab_data != 0 {
        st.step([m(1), m(0)], &mut o).unwrap();
        turns += 1;
        assert!(turns <= 6);
    }
    assert!(turns >= 5, "{}", turns);
}

#[test]
fn transistor_and_dragons_maw() {
    let mut o = Script::default();
    for (user, a, mvid, want) in [("regieleki", "transistor", "thunderbolt", 5325.0 / 4096.0), ("regidrago", "dragonsmaw", "dragonclaw", 1.5)] {
        let dmg = |a: &str, o: &mut Script| {
            let mut st = battle(&[(user, a, "", &[mvid])], &[("snorlax", "thickfat", "", WAIT)], o);
            lost(&mut st, o, 1, [m(0), m(0)])
        };
        let r = ratio(dmg(a, &mut o), dmg("pressure", &mut o));
        assert!((r - want).abs() < 0.06, "{}: {}", a, r);
    }
}

#[test]
fn justified_download_color_change_protean() {
    let mut o = Script::default();
    let mut st = battle(&[("terrakion", "justified", "", WAIT)], &[("alakazam", "synchronize", "", &["darkpulse"])], &mut o);
    st.step([m(0), m(0)], &mut o).unwrap();
    assert_eq!(st.single_mon(0).boosts[0], 3, "Justified +1, then Swords Dance +2");
    // Download: Garchomp's Defense is higher than its Sp. Def (SpA), Snorlax's lower (Atk)
    let st = battle(&[("porygonz", "download", "", WAIT)], &[("garchomp", "roughskin", "", WAIT)], &mut o);
    assert_eq!((st.single_mon(0).boosts[0], st.single_mon(0).boosts[2]), (0, 1));
    let st = battle(&[("porygonz", "download", "", WAIT)], &[("snorlax", "thickfat", "", WAIT)], &mut o);
    assert_eq!((st.single_mon(0).boosts[0], st.single_mon(0).boosts[2]), (1, 0));
    let mut st = battle(&[("kecleon", "colorchange", "", WAIT)], &[("alakazam", "synchronize", "", &["flamethrower"])], &mut o);
    st.step([m(0), m(0)], &mut o).unwrap();
    let k = st.single_mon(0);
    assert_eq!(&k.types[..k.ntypes as usize], &[Type::Fire]);
    let mut st = battle(&[("kecleon", "protean", "", &["shadowball"])], &[("snorlax", "thickfat", "", WAIT)], &mut o);
    st.step([m(0), m(0)], &mut o).unwrap();
    let k = st.single_mon(0);
    assert_eq!(&k.types[..k.ntypes as usize], &[Type::Ghost]);
    assert_eq!(st.unimpl.count, 0);
}

#[test]
fn unburden_storm_drain_water_veil_levitate() {
    let mut o = Script::default();
    // Grafaiai eats its Sitrus Berry below half: Unburden
    let mut st = battle(&[("grafaiai", "unburden", "sitrusberry", WAIT)], &[("garchomp", "roughskin", "", SLAM)], &mut o);
    while st.single_mon(0).item != ItemId::NONE && !st.single_mon(0).fainted {
        st.step([m(0), m(0)], &mut o).unwrap();
    }
    assert!(!st.single_mon(0).fainted);
    assert!(st.sides[0].single_pos().has_vol(conds::UNBURDEN));
    let mut st = battle(&[("tatsugiri", "stormdrain", "", WAIT)], &[("alakazam", "synchronize", "", &["surf"])], &mut o);
    st.step([m(0), m(0)], &mut o).unwrap();
    assert_eq!(st.single_mon(0).hp, st.single_mon(0).maxhp);
    assert_eq!(st.single_mon(0).boosts[2], 1);
    let mut st = battle(&[("dondozo", "waterveil", "", WAIT)], &[("alakazam", "synchronize", "", &["willowisp"])], &mut o);
    st.step([m(0), m(0)], &mut o).unwrap();
    assert_eq!(st.single_mon(0).status, Status::None);
    let mut st = battle(&[("latias", "levitate", "", WAIT)], &[("garchomp", "roughskin", "", &["earthquake"])], &mut o);
    st.step([m(0), m(0)], &mut o).unwrap();
    assert_eq!(st.single_mon(0).hp, st.single_mon(0).maxhp);
    assert_eq!(st.unimpl.count, 0);
}

#[test]
fn unaware_light_metal_ice_body_water_compaction() {
    let mut o = Script::default();
    // Unaware ignores the foe's Swords Dance
    let dmg = |first: &str, o: &mut Script| {
        let mut st = battle(&[("dondozo", "unaware", "", &["rest"])], &[("garchomp", "roughskin", "", &[first, "bodyslam"])], o);
        st.step([m(0), m(0)], o).unwrap();
        lost(&mut st, o, 0, [m(0), m(1)])
    };
    assert_eq!(dmg("swordsdance", &mut o), dmg("roost", &mut o));
    // Light Metal: Registeel at half weight takes a 100 BP Low Kick, not 120
    let dmg = |a: &str, o: &mut Script| {
        let mut st = battle(&[("registeel", a, "", WAIT)], &[("garchomp", "roughskin", "", &["lowkick"])], o);
        lost(&mut st, o, 0, [m(0), m(0)])
    };
    let r = ratio(dmg("lightmetal", &mut o), dmg("clearbody", &mut o));
    assert!((r - 100.0 / 120.0).abs() < 0.06, "{}", r);
    // Ice Body heals a sixteenth in snow
    let hp = |a: &str, o: &mut Script| {
        let mut st = battle(&[("regice", a, "", &["snowscape"])], &[("garchomp", "roughskin", "", &["bodyslam"])], o);
        st.step([m(0), m(0)], o).unwrap();
        (st.single_mon(0).hp, st.single_mon(0).maxhp)
    };
    let ((with, max), (without, _)) = (hp("icebody", &mut o), hp("clearbody", &mut o));
    assert_eq!(with - without, max / 16);
    // Water Compaction: +2 Def from a Water hit
    let mut st = battle(&[("heatran", "watercompaction", "", WAIT)], &[("alakazam", "synchronize", "", &["surf"])], &mut o);
    st.step([m(0), m(0)], &mut o).unwrap();
    assert_eq!(st.single_mon(0).boosts[1], 2);
    assert_eq!(st.unimpl.count, 0);
}
