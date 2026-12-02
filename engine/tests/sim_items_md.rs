//! The eight items Regulation M-D adds, played through the public API with scripted outcomes: Choice Band and
//! Choice Specs (the stat and the lock), Assault Vest, Weakness Policy, Toxic Orb and Flame Orb, Adrenaline
//! Orb and Mirror Herb.

use cg_engine::sim::data::*;
use cg_engine::sim::doubles::PosChoice;
use cg_engine::sim::events::Boosts;
use cg_engine::sim::log::{Fx, ItemWhat};
use cg_engine::sim::outcome::{EffectRef, Key, Outcomes, Site};
use cg_engine::sim::state::{Mon, State};
use cg_engine::sim::{Choice, MonSpec, Row};

/// Accuracy always hits; no crits; chance effects never happen; fixed rolls; ties go to the first named.
#[derive(Default)]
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

fn mv(id: &str) -> MoveId {
    MoveId::from_id(id).unwrap_or_else(|| panic!("move {}", id))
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
        species: SpeciesId::from_id(s.0).unwrap_or_else(|| panic!("species {}", s.0)),
        ability: AbilityId::from_id(s.1).unwrap_or_else(|| panic!("ability {}", s.1)),
        item: it(s.2),
        moves: m,
        nmoves: s.3.len() as u8,
        nature: nature_from_id("serious").unwrap(),
        evs: [0; 6],
        gender: 1,
    }
}

/// Teams of up to three (brought in that order); the rest of the six repeat slot 0 without its item.
fn battle(p1: &[Set], p2: &[Set]) -> State {
    let team = |t: &[Set]| -> Vec<MonSpec> {
        let mut v: Vec<MonSpec> = t.iter().map(spec).collect();
        while v.len() < 6 {
            let mut x = spec(&t[0]);
            x.item = ItemId::NONE;
            v.push(x);
        }
        v
    };
    State::start([&team(p1), &team(p2)], [[0, 1, 2], [0, 1, 2]], &mut Script).unwrap()
}

fn m(i: u8) -> Option<Choice> {
    Some(Choice::Move { index: i, mega: false })
}

fn sw(s: u8) -> Option<Choice> {
    Some(Choice::Switch(s))
}

fn step(st: &mut State, a: Option<Choice>, b: Option<Choice>) {
    st.step([a, b], &mut Script).unwrap();
}

/// The damage p1's first move does to p2's lead in one turn (p2 uses its first move), after `prep`.
fn damage_with(p1: Set, p2: Set, prep: impl Fn(&mut State)) -> u16 {
    let mut st = battle(&[p1], &[p2]);
    prep(&mut st);
    let hp = st.single_mon(1).hp;
    step(&mut st, m(0), m(0));
    hp - st.single_mon(1).hp
}

fn damage(p1: Set, p2: Set) -> u16 {
    damage_with(p1, p2, |_| {})
}

/// A 1.5x stat modifier (chainModify(1.5): round half down) equals a +1 stage (floor of x 3/2) on any
/// stat, so an item's damage is compared exactly with the plain holder at +1.
fn at_plus_one(side: usize, stat: usize) -> impl Fn(&mut State) {
    move |st: &mut State| st.single_mon_mut(side).boosts[stat] = 1
}

// ------------------------------------------------------------------------------------------ doubles helpers

/// A doubles battle: four brought each, the first two lead.
fn battle2(p1: &[Set; 4], p2: &[Set; 4]) -> State {
    let team = |t: &[Set; 4]| -> Vec<MonSpec> {
        let mut v: Vec<MonSpec> = t.iter().map(spec).collect();
        while v.len() < 6 {
            let mut x = spec(&t[0]);
            x.item = ItemId::NONE;
            v.push(x);
        }
        v
    };
    State::start_doubles([&team(p1), &team(p2)], [[0, 1, 2, 3], [0, 1, 2, 3]], &mut Script, None).unwrap()
}

/// The Pokémon at a doubles position.
fn at(st: &State, side: usize, pos: usize) -> Mon {
    let p = st.at(side, pos).unwrap();
    *st.mon(p.0, p.1)
}

/// Each position uses move `idx` (Mega Evolving when `mega`) at its first accepted target.
fn dmoves(st: &State, side: usize, c: [(u8, bool); 2]) -> Option<[PosChoice; 2]> {
    let o = st.doubles_options()[side];
    let mut out = [PosChoice::Pass; 2];
    for pos in 0..2 {
        let (index, mega) = c[pos];
        let target = o.pos[pos].target_list(index as usize)[0];
        out[pos] = PosChoice::Move { index, mega, target };
    }
    Some(out)
}

fn dstep(st: &mut State, a: [(u8, bool); 2], b: [(u8, bool); 2], log: Option<&mut Vec<Row>>) {
    let (ca, cb) = (dmoves(st, 0, a), dmoves(st, 1, b));
    st.step_doubles([ca, cb], &mut Script, log).unwrap();
}

const PLAIN: [(u8, bool); 2] = [(0, false), (0, false)];

/// a move that changes nothing in singles
const WAIT: &[&str] = &["helpinghand"];
/// immune to Earthquake, resists Dragon Claw: a target that survives a locked Choice user
const CORV: &str = "corviknight";

#[test]
fn new_items_are_implemented() {
    for id in ["choiceband", "choicespecs", "assaultvest", "weaknesspolicy", "toxicorb", "flameorb", "adrenalineorb", "mirrorherb"] {
        assert!(cg_engine::sim::items::item_implemented(it(id).data()), "{}", id);
    }
}

#[test]
fn the_last_item_row_counts_its_own_triggers() {
    use std::sync::atomic::Ordering;
    let wp = it("weaknesspolicy");
    assert_eq!(wp.0 as usize, ITEMS.len() - 1, "Weakness Policy is the last row");
    let count = |i: ItemId| cg_engine::sim::items::TRIGGERS[i.0 as usize].load(Ordering::Relaxed);
    cg_engine::sim::abilities::COVERAGE.store(true, Ordering::Relaxed);
    let before = count(wp);
    let mut st = battle(&[("garchomp", "roughskin", "", &["machpunch"])], &[("snorlax", "thickfat", "weaknesspolicy", WAIT)]);
    step(&mut st, m(0), m(0));
    assert_eq!(st.single_mon(1).item, ItemId::NONE);
    assert!(count(wp) > before, "a trigger counted on its own row, not clamped onto another");
}

// ------------------------------------------------------------------------------------------ Choice Band, Specs

#[test]
fn band_and_specs_raise_their_stat_by_half() {
    let foe: Set = ("snorlax", "thickfat", "", WAIT);
    fn eq(item: &'static str) -> Set<'static> {
        ("garchomp", "roughskin", item, &["earthquake"])
    }
    fn ps(item: &'static str) -> Set<'static> {
        ("alakazam", "synchronize", item, &["psychic"])
    }
    assert_eq!(damage(eq("choiceband"), foe), damage_with(eq(""), foe, at_plus_one(0, 0)));
    assert_eq!(damage(eq("choicespecs"), foe), damage(eq(""), foe), "Specs leave a physical move alone");
    assert_eq!(damage(ps("choicespecs"), foe), damage_with(ps(""), foe, at_plus_one(0, 2)));
    assert_eq!(damage(ps("choiceband"), foe), damage(ps(""), foe), "Band leaves a special move alone");
    assert!(damage(eq("choiceband"), foe) > damage(eq(""), foe));
}

#[test]
fn band_locks_until_the_switch() {
    let p1: &[Set] = &[("garchomp", "roughskin", "choiceband", &["earthquake", "dragonclaw"]), ("snorlax", "thickfat", "", WAIT)];
    let mut st = battle(p1, &[(CORV, "pressure", "", WAIT)]);
    assert_eq!(st.options()[0].move_list(), vec![0, 1]);
    step(&mut st, m(1), m(0));
    assert!(st.sides[0].single_pos().has_vol(conds::CHOICELOCK));
    assert_eq!(st.options()[0].move_list(), vec![1], "locked into Dragon Claw");
    step(&mut st, sw(1), m(0));
    step(&mut st, sw(0), m(0));
    assert!(!st.sides[0].single_pos().has_vol(conds::CHOICELOCK), "switching clears the lock");
    assert_eq!(st.options()[0].move_list(), vec![0, 1]);
}

#[test]
fn specs_lock_with_the_locked_move_out_of_pp_leaves_struggle() {
    let mut st = battle(&[("alakazam", "synchronize", "choicespecs", &["psychic", "shadowball"])], &[("snorlax", "thickfat", "", WAIT)]);
    step(&mut st, m(0), m(0));
    st.single_mon_mut(0).moves[0].pp = 0;
    let o = st.options()[0];
    assert!(o.struggle, "{:?}", o);
    assert!(o.move_list().is_empty());
}

#[test]
fn band_locked_into_a_taunted_status_move_leaves_struggle() {
    let mut st = battle(&[("garchomp", "roughskin", "choiceband", &["swordsdance", "earthquake"])], &[("sableye", "prankster", "", &["helpinghand", "taunt"])]);
    step(&mut st, m(0), m(0));
    assert_eq!(st.options()[0].move_list(), vec![0]);
    step(&mut st, m(0), m(1));
    let o = st.options()[0];
    assert!(o.struggle, "Taunt disables Swords Dance, the lock the rest: {:?}", o);
}

#[test]
fn trick_hands_over_a_lock_to_be() {
    // the faster foe moves before it receives the Band: it is not locked until its next move
    let mut st = battle(&[("snorlax", "thickfat", "choiceband", &["trick", "bodyslam"])], &[("alakazam", "synchronize", "leftovers", &["psychic", "calmmind"])]);
    step(&mut st, m(0), m(1));
    assert_eq!(st.single_mon(1).item, it("choiceband"));
    assert_eq!(st.single_mon(0).item, it("leftovers"));
    assert!(!st.sides[1].single_pos().has_vol(conds::CHOICELOCK));
    assert_eq!(st.options()[1].move_list(), vec![0, 1], "no lock before its next move");
    assert_eq!(st.options()[0].move_list(), vec![0, 1], "the user's lock goes with the Band");
    step(&mut st, m(1), m(0));
    assert_eq!(st.options()[1].move_list(), vec![0], "locked from the next move");
    // the slower receiver moves after the Trick in the same turn: that move locks it
    let mut st = battle(&[("alakazam", "synchronize", "choicescarf", &["trick", "psychic"])], &[("snorlax", "thickfat", "leftovers", &["bodyslam", "curse"])]);
    step(&mut st, m(0), m(1));
    assert_eq!(st.options()[1].move_list(), vec![1]);
}

#[test]
fn knock_off_removes_the_band_and_its_lock() {
    let mut st = battle(&[("grafaiai", "unburden", "choiceband", &["earthquake", "dragonclaw"])], &[("kingambit", "defiant", "", &["knockoff"])]);
    step(&mut st, m(0), m(0));
    assert_eq!(st.single_mon(0).item, ItemId::NONE);
    assert!(st.sides[0].single_pos().has_vol(conds::UNBURDEN), "Unburden on losing it");
    assert_eq!(st.options()[0].move_list(), vec![0, 1]);
}

#[test]
fn klutz_and_magic_room_suspend_the_lock() {
    let mut st = battle(&[("lopunny", "klutz", "choiceband", &["bodyslam", "highjumpkick"])], &[("snorlax", "thickfat", "", WAIT)]);
    step(&mut st, m(0), m(0));
    assert_eq!(st.options()[0].move_list(), vec![0, 1], "Klutz: no lock");
    // Magic Room after the lock: the lock stays but does not act
    let mut st = battle(&[("garchomp", "roughskin", "choiceband", &["earthquake", "dragonclaw"])], &[(CORV, "pressure", "", &["helpinghand", "magicroom"])]);
    step(&mut st, m(0), m(0));
    assert_eq!(st.options()[0].move_list(), vec![0]);
    step(&mut st, m(0), m(1));
    assert_eq!(st.options()[0].move_list(), vec![0, 1], "Magic Room: the lock is suspended");
}

#[test]
fn band_and_gorilla_tactics_lock_the_same_move() {
    let mut st = battle(&[("garchomp", "gorillatactics", "choiceband", &["earthquake", "dragonclaw"])], &[(CORV, "pressure", "", WAIT)]);
    step(&mut st, m(0), m(0));
    assert_eq!(st.options()[0].move_list(), vec![0]);
    step(&mut st, m(0), m(0));
    assert_eq!(st.options()[0].move_list(), vec![0]);
}

// ------------------------------------------------------------------------------------------ Assault Vest

#[test]
fn assault_vest_raises_special_defense() {
    let atk: Set = ("alakazam", "synchronize", "", &["psychic"]);
    // the holder attacks (a status move would leave it Struggle and its recoil)
    let hit: &[&str] = &["bodyslam"];
    let vest = damage(atk, ("snorlax", "thickfat", "assaultvest", hit));
    assert_eq!(vest, damage_with(atk, ("snorlax", "thickfat", "", hit), at_plus_one(1, 3)));
    assert!(vest < damage(atk, ("snorlax", "thickfat", "", hit)));
    let atk: Set = ("garchomp", "roughskin", "", &["earthquake"]);
    assert_eq!(damage(atk, ("snorlax", "thickfat", "", hit)), damage(atk, ("snorlax", "thickfat", "assaultvest", hit)));
}

#[test]
fn assault_vest_blocks_status_moves() {
    let mut st = battle(&[("snorlax", "thickfat", "assaultvest", &["curse", "bodyslam", "rest"])], &[("garchomp", "roughskin", "", WAIT)]);
    assert_eq!(st.options()[0].move_list(), vec![1]);
    assert_eq!(st.disabled_flags(0, 0)[..3], [true, false, true]);
    step(&mut st, m(1), m(0));
    assert_eq!(st.options()[0].move_list(), vec![1]);
    // every move a status move: Struggle
    let st = battle(&[("snorlax", "thickfat", "assaultvest", &["curse", "rest"])], &[("garchomp", "roughskin", "", WAIT)]);
    assert!(st.options()[0].struggle);
}

#[test]
fn assault_vest_under_klutz_magic_room_and_after_a_trick() {
    // Klutz: the vest does nothing, Trick can be chosen and hands it over
    let mut st = battle(&[("lopunny", "klutz", "assaultvest", &["trick", "bodyslam"])], &[("snorlax", "thickfat", "", &["curse", "bodyslam"])]);
    assert_eq!(st.options()[0].move_list(), vec![0, 1]);
    step(&mut st, m(0), m(1));
    assert_eq!(st.single_mon(1).item, it("assaultvest"));
    assert_eq!(st.options()[1].move_list(), vec![1], "the receiver loses Curse");
    // Magic Room lifts the block
    let mut st = battle(&[("snorlax", "thickfat", "assaultvest", &["curse", "bodyslam"])], &[("alakazam", "synchronize", "", &["magicroom", "psychic"])]);
    assert_eq!(st.options()[0].move_list(), vec![1]);
    step(&mut st, m(1), m(0));
    assert_eq!(st.options()[0].move_list(), vec![0, 1]);
}

// ------------------------------------------------------------------------------------------ Weakness Policy

const TTAR: &str = "tyranitar";

#[test]
fn weakness_policy_on_a_super_effective_hit() {
    let mut st = battle(&[("garchomp", "roughskin", "", &["machpunch", "bodyslam"])], &[("snorlax", "thickfat", "weaknesspolicy", WAIT)]);
    step(&mut st, m(1), m(0));
    assert_eq!(st.single_mon(1).item, it("weaknesspolicy"), "a neutral hit leaves it");
    step(&mut st, m(0), m(0));
    let t = st.single_mon(1);
    assert!(t.hp > 0);
    assert_eq!(t.item, ItemId::NONE);
    assert_eq!(t.last_item, it("weaknesspolicy"));
    assert_eq!((t.boosts[0], t.boosts[2]), (2, 2));
}

#[test]
fn weakness_policy_not_on_fixed_damage_or_through_a_substitute() {
    let mut st = battle(&[("machamp", "noguard", "", &["seismictoss"])], &[(TTAR, "sandstream", "weaknesspolicy", WAIT)]);
    step(&mut st, m(0), m(0));
    assert_eq!(st.single_mon(1).item, it("weaknesspolicy"), "Seismic Toss is fixed damage");
    let mut st = battle(&[("garchomp", "roughskin", "", &["helpinghand", "earthquake"])], &[(TTAR, "sandstream", "weaknesspolicy", &["substitute"])]);
    step(&mut st, m(0), m(0));
    assert!(st.sides[1].single_pos().has_vol(conds::SUBSTITUTE));
    step(&mut st, m(1), m(0));
    assert_eq!(st.single_mon(1).item, it("weaknesspolicy"), "the substitute took the hit");
}

#[test]
fn weakness_policy_once_on_a_multi_hit_move_and_unburden() {
    let mut st = battle(&[("garchomp", "roughskin", "", &["bulletseed"])], &[(TTAR, "unburden", "weaknesspolicy", WAIT)]);
    step(&mut st, m(0), m(0));
    let t = st.single_mon(1);
    assert_eq!(t.item, ItemId::NONE);
    assert_eq!((t.boosts[0], t.boosts[2]), (2, 2), "used on the first hit, once");
    assert!(st.sides[1].single_pos().has_vol(conds::UNBURDEN));
}

#[test]
fn weakness_policy_after_sturdy() {
    let mut st = battle(&[("garchomp", "roughskin", "", &["earthquake"])], &[("aggron", "sturdy", "weaknesspolicy", WAIT)]);
    step(&mut st, m(0), m(0));
    let t = st.single_mon(1);
    assert_eq!(t.hp, 1);
    assert_eq!((t.boosts[0], t.boosts[2], t.item), (2, 2, ItemId::NONE));
}

#[test]
fn weakness_policy_used_even_at_plus_six() {
    // provisional (Showdown 8a85ddd): used at +6/+6 too; Bulbapedia says SV keeps it
    let mut st = battle(&[("garchomp", "roughskin", "", &["earthquake"])], &[(TTAR, "sandstream", "weaknesspolicy", WAIT)]);
    st.single_mon_mut(1).boosts[0] = 6;
    st.single_mon_mut(1).boosts[2] = 6;
    step(&mut st, m(0), m(0));
    let t = st.single_mon(1);
    assert!(t.hp > 0);
    assert_eq!((t.item, t.last_item), (ItemId::NONE, it("weaknesspolicy")));
    assert_eq!((t.boosts[0], t.boosts[2]), (6, 6));
}

#[test]
fn mirror_herb_copies_weakness_policy() {
    let mut st = battle(&[("garchomp", "roughskin", "mirrorherb", &["earthquake"])], &[(TTAR, "sandstream", "weaknesspolicy", WAIT)]);
    step(&mut st, m(0), m(0));
    let a = st.single_mon(0);
    assert_eq!((a.boosts[0], a.boosts[2]), (2, 2));
    assert_eq!(a.item, ItemId::NONE);
}

// ------------------------------------------------------------------------------------------ Toxic Orb, Flame Orb

fn after_turns(p1: Set, n: usize) -> State {
    let mut st = battle(&[p1], &[("snorlax", "thickfat", "", WAIT)]);
    for _ in 0..n {
        step(&mut st, m(0), m(0));
    }
    st
}

#[test]
fn orbs_status_their_holder_at_the_end_of_the_turn() {
    let st = after_turns(("gliscor", "poisonheal", "toxicorb", WAIT), 1);
    assert_eq!(st.single_mon(0).status, Status::Tox);
    assert_eq!(st.single_mon(0).item, it("toxicorb"), "an Orb is not used up");
    let st = after_turns(("conkeldurr", "guts", "flameorb", WAIT), 1);
    assert_eq!(st.single_mon(0).status, Status::Brn);
    // immune types
    for (s, item) in [("toxapex", "toxicorb"), ("corviknight", "toxicorb"), ("heatran", "flameorb")] {
        let st = after_turns((s, "pressure", item, WAIT), 1);
        assert_eq!(st.single_mon(0).status, Status::None, "{}", s);
    }
    // Purifying Salt and Comatose
    let st = after_turns(("garganacl", "purifyingsalt", "flameorb", WAIT), 1);
    assert_eq!(st.single_mon(0).status, Status::None);
    let st = after_turns(("snorlax", "comatose", "toxicorb", WAIT), 1);
    assert_eq!(st.single_mon(0).status, Status::None);
}

#[test]
fn orb_keeps_an_existing_status() {
    let mut st = battle(&[("gliscor", "hypercutter", "toxicorb", WAIT)], &[("snorlax", "thickfat", "", WAIT)]);
    st.single_mon_mut(0).status = Status::Par;
    step(&mut st, m(0), m(0));
    assert_eq!(st.single_mon(0).status, Status::Par);
}

#[test]
fn own_orb_goes_through_safeguard_and_shows_the_item() {
    let mut st = battle(&[("gliscor", "poisonheal", "toxicorb", &["safeguard"])], &[("snorlax", "thickfat", "", WAIT)]);
    let mut rows = Vec::new();
    st.step_logged([m(0), m(0)], &mut Script, &mut rows).unwrap();
    assert!(st.sides[0].conds().iter().any(|c| c.id == conds::SAFEGUARD));
    assert_eq!(st.single_mon(0).status, Status::Tox);
    assert!(
        rows.iter().any(|r| matches!(r, Row::Status { st: Status::Tox, by: Fx::Item(i), .. } if *i == it("toxicorb"))),
        "the status row names the Orb: {:?}",
        rows
    );
}

#[test]
fn magic_guard_poison_heal_and_guts_with_an_orb() {
    let mut st = after_turns(("clefable", "magicguard", "flameorb", WAIT), 1);
    assert_eq!(st.single_mon(0).status, Status::Brn);
    step(&mut st, m(0), m(0));
    assert_eq!(st.single_mon(0).hp, st.single_mon(0).maxhp, "Magic Guard: no burn damage");
    let mut st = after_turns(("gliscor", "poisonheal", "toxicorb", WAIT), 1);
    let max = st.single_mon(0).maxhp;
    st.single_mon_mut(0).hp = max / 2;
    step(&mut st, m(0), m(0));
    assert_eq!(st.single_mon(0).hp, max / 2 + max / 8, "Poison Heal heals an eighth");
    // Guts: burned by its Orb, it hits as hard as at +1 Attack (no burn halving)
    let mut st = battle(&[("conkeldurr", "guts", "flameorb", &["machpunch"])], &[("toxapex", "regenerator", "", WAIT)]);
    step(&mut st, m(0), m(0));
    assert_eq!(st.single_mon(0).status, Status::Brn);
    let hp = st.single_mon(1).hp;
    step(&mut st, m(0), m(0));
    let burned = hp - st.single_mon(1).hp;
    let plus_one = damage_with(("conkeldurr", "guts", "", &["machpunch"]), ("toxapex", "regenerator", "", WAIT), at_plus_one(0, 0));
    assert_eq!(burned, plus_one);
}

#[test]
fn flung_orbs_status_the_target() {
    for (item, st_want) in [("toxicorb", Status::Tox), ("flameorb", Status::Brn)] {
        let mut st = battle(&[("kingambit", "defiant", item, &["fling"])], &[("snorlax", "thickfat", "", WAIT)]);
        step(&mut st, m(0), m(0));
        assert_eq!(st.single_mon(1).status, st_want, "{}", item);
        assert_eq!(st.single_mon(0).item, ItemId::NONE);
        assert_eq!(st.single_mon(0).status, Status::None, "the thrower is not statused");
    }
}

// ------------------------------------------------------------------------------------------ Adrenaline Orb

#[test]
fn adrenaline_orb_on_intimidate() {
    let st = battle(&[("gyarados", "intimidate", "", WAIT)], &[("snorlax", "thickfat", "adrenalineorb", WAIT)]);
    let t = st.single_mon(1);
    assert_eq!((t.boosts[0], t.boosts[4], t.item), (-1, 1, ItemId::NONE));
    // a blocked drop still uses it
    let st = battle(&[("gyarados", "intimidate", "", WAIT)], &[("metagross", "clearbody", "adrenalineorb", WAIT)]);
    let t = st.single_mon(1);
    assert_eq!((t.boosts[0], t.boosts[4], t.item), (0, 1, ItemId::NONE));
    // Contrary turns both around
    let st = battle(&[("gyarados", "intimidate", "", WAIT)], &[("snorlax", "contrary", "adrenalineorb", WAIT)]);
    let t = st.single_mon(1);
    assert_eq!((t.boosts[0], t.boosts[4], t.item), (1, -1, ItemId::NONE));
    // not on another drop
    let mut st = battle(&[("garchomp", "roughskin", "", &["charm"])], &[("snorlax", "thickfat", "adrenalineorb", WAIT)]);
    step(&mut st, m(0), m(0));
    assert_eq!(st.single_mon(1).item, it("adrenalineorb"));
}

#[test]
fn adrenaline_orb_stays_at_its_limits() {
    let p1: &[Set] = &[("garchomp", "roughskin", "", WAIT), ("gyarados", "intimidate", "", WAIT)];
    for (stat, v) in [(4usize, 6i8), (0, -6)] {
        let mut st = battle(p1, &[("snorlax", "thickfat", "adrenalineorb", WAIT)]);
        st.single_mon_mut(1).boosts[stat] = v;
        step(&mut st, sw(1), m(0));
        assert_eq!(st.single_mon(1).item, it("adrenalineorb"), "stage {} at {}", stat, v);
    }
}

// ------------------------------------------------------------------------------------------ Mirror Herb

#[test]
fn mirror_herb_copies_a_foes_raise_after_its_move() {
    let mut st = battle(&[("garchomp", "roughskin", "", &["swordsdance"])], &[("snorlax", "thickfat", "mirrorherb", WAIT)]);
    step(&mut st, m(0), m(0));
    let t = st.single_mon(1);
    assert_eq!((t.boosts[0], t.item, t.last_item), (2, ItemId::NONE, it("mirrorherb")));
    assert!(st.sides[1].single_pos().mirror_boosts.is_none());
}

#[test]
fn mirror_herb_ignores_its_own_raises_and_drops() {
    let mut st = battle(&[("garchomp", "roughskin", "", &["charm"])], &[("snorlax", "thickfat", "mirrorherb", &["swordsdance"])]);
    step(&mut st, m(0), m(0));
    assert_eq!(st.single_mon(1).item, it("mirrorherb"));
    assert_eq!(st.single_mon(1).boosts[0], 0, "its own +2, the foe's -2");
}

#[test]
fn mirror_herb_copies_a_switch_in_raise() {
    // Download raises Attack (Snorlax's Defense is the lower) as the leads enter
    let st = battle(&[("porygonz", "download", "", WAIT)], &[("snorlax", "thickfat", "mirrorherb", WAIT)]);
    assert_eq!(st.single_mon(0).boosts[0], 1);
    assert_eq!(st.single_mon(1).boosts[0], 1);
    assert_eq!(st.single_mon(1).item, ItemId::NONE);
}

#[test]
fn mirror_herb_against_opportunist() {
    // neither copies what the other copied
    let mut st = battle(&[("espathra", "opportunist", "", &["calmmind"])], &[("garchomp", "roughskin", "mirrorherb", &["swordsdance"])]);
    step(&mut st, m(0), m(0));
    let (a, b) = (st.single_mon(0), st.single_mon(1));
    assert_eq!((a.boosts[0], a.boosts[2], a.boosts[3]), (2, 1, 1));
    assert_eq!((b.boosts[0], b.boosts[2], b.boosts[3]), (2, 1, 1));
    assert_eq!(b.item, ItemId::NONE);
}

// ------------------------------------------------------------------------------------------ doubles, suppression, clearing

#[test]
fn weakness_policy_per_target_of_a_spread_move() {
    // Rock Slide: super effective on Gyarados, neutral on Snorlax; in either order only Gyarados's is used
    let gyara: Set = ("gyarados", "pressure", "weaknesspolicy", WAIT);
    let lax: Set = ("snorlax", "thickfat", "weaknesspolicy", WAIT);
    // a weak attacker and an ally that does not Helping Hand it: both targets survive
    let p1: [Set; 4] = [(CORV, "pressure", "", &["rockslide"]), (CORV, "pressure", "", &["protect"]), (CORV, "pressure", "", WAIT), (CORV, "pressure", "", WAIT)];
    for (pos_g, foes) in [(0usize, [gyara, lax]), (1, [lax, gyara])] {
        let mut st = battle2(&p1, &[foes[0], foes[1], lax, lax]);
        dstep(&mut st, PLAIN, PLAIN, None);
        let (g, l) = (at(&st, 1, pos_g), at(&st, 1, 1 - pos_g));
        assert!(g.hp > 0 && g.hp < g.maxhp && l.hp > 0 && l.hp < l.maxhp, "both hit, both standing");
        assert_eq!((g.item, g.boosts[0], g.boosts[2]), (ItemId::NONE, 2, 2), "Gyarados at {}", pos_g);
        assert_eq!((l.item, l.boosts[0], l.boosts[2]), (it("weaknesspolicy"), 0, 0), "Snorlax at {}", 1 - pos_g);
    }
}

#[test]
fn mirror_herb_ignores_an_allys_raise() {
    let p1: [Set; 4] = [("snorlax", "thickfat", "mirrorherb", WAIT), ("garchomp", "roughskin", "", &["swordsdance"]), (CORV, "pressure", "", WAIT), (CORV, "pressure", "", WAIT)];
    let p2: [Set; 4] = [(CORV, "pressure", "", WAIT), (CORV, "pressure", "", WAIT), (CORV, "pressure", "", WAIT), (CORV, "pressure", "", WAIT)];
    let mut st = battle2(&p1, &p2);
    dstep(&mut st, PLAIN, PLAIN, None);
    assert_eq!(at(&st, 0, 1).boosts[0], 2);
    let h = at(&st, 0, 0);
    assert_eq!((h.item, h.boosts[0]), (it("mirrorherb"), 0));
    assert!(st.sides[0].pos[0].mirror_boosts.is_none(), "nothing recorded");
}

#[test]
fn mirror_herb_copies_at_a_foes_mega_evolution() {
    // Mega Raichu X's Electric Surge sets Electric Terrain; its ally's Electric Seed raises Defense; the herb
    // copies it on AfterMega, before any move
    let p1: [Set; 4] = [("snorlax", "thickfat", "mirrorherb", WAIT), (CORV, "pressure", "", WAIT), (CORV, "pressure", "", WAIT), (CORV, "pressure", "", WAIT)];
    let p2: [Set; 4] = [("raichu", "static", "raichunitex", WAIT), ("snorlax", "thickfat", "electricseed", WAIT), (CORV, "pressure", "", WAIT), (CORV, "pressure", "", WAIT)];
    let mut st = battle2(&p1, &p2);
    assert!(st.doubles_options()[1].pos[0].mega);
    let mut rows = Vec::new();
    dstep(&mut st, PLAIN, [(0, true), (0, false)], Some(&mut rows));
    assert_eq!(at(&st, 1, 0).species, SpeciesId::from_id("raichumegax").unwrap());
    assert_eq!(at(&st, 1, 1).boosts[1], 1, "the seed was used");
    let h = at(&st, 0, 0);
    assert_eq!((h.item, h.boosts[1]), (ItemId::NONE, 1));
    let herb = rows.iter().position(|r| matches!(r, Row::Item { item, what: ItemWhat::Used, .. } if *item == it("mirrorherb"))).expect("herb row");
    let first_move = rows.iter().position(|r| matches!(r, Row::Move { .. })).expect("move row");
    assert!(herb < first_move, "copied on AfterMega, not after a move: {:?}", rows);
}

#[test]
fn mirror_herb_suppressed_by_klutz_and_magic_room() {
    let mut st = battle(&[("garchomp", "roughskin", "", &["swordsdance"])], &[("lopunny", "klutz", "mirrorherb", WAIT)]);
    step(&mut st, m(0), m(0));
    let h = st.single_mon(1);
    assert_eq!((h.item, h.boosts[0]), (it("mirrorherb"), 0), "Klutz");
    assert!(st.sides[1].single_pos().mirror_boosts.is_none());
    let mut st = battle(&[("garchomp", "roughskin", "", &["magicroom", "swordsdance"])], &[("snorlax", "thickfat", "mirrorherb", WAIT)]);
    step(&mut st, m(0), m(0));
    step(&mut st, m(1), m(0));
    let h = st.single_mon(1);
    assert_eq!((h.item, h.boosts[0]), (it("mirrorherb"), 0), "Magic Room");
    assert!(st.sides[1].single_pos().mirror_boosts.is_none());
}

/// The holder's move: Rest at full HP fails at priority 0 (Helping Hand, at +5, would end before the foe's move
/// and let the herb copy first)
const REST: &[&str] = &["rest"];

/// A record the herb has not copied yet (a raise copies at the end of the same move, so it is set here)
fn pending(st: &mut State, side: usize) {
    st.sides[side].single_pos_mut().mirror_boosts = Some(Boosts::of(&[(0, 2)]));
}

#[test]
fn mirror_herb_record_is_live_until_cleared() {
    // control: a pending record is copied after the next move
    let mut st = battle(&[("kingambit", "defiant", "", WAIT)], &[("snorlax", "thickfat", "mirrorherb", REST)]);
    pending(&mut st, 1);
    step(&mut st, m(0), m(0));
    assert_eq!((st.single_mon(1).boosts[0], st.single_mon(1).item), (2, ItemId::NONE));
}

#[test]
fn mirror_herb_record_cleared_by_knock_off_and_trick() {
    // Knock Off (the faster foe) takes the herb with its record
    let mut st = battle(&[("kingambit", "defiant", "", &["knockoff"])], &[("snorlax", "thickfat", "mirrorherb", REST)]);
    pending(&mut st, 1);
    step(&mut st, m(0), m(0));
    assert_eq!((st.single_mon(1).item, st.single_mon(1).boosts[0]), (ItemId::NONE, 0));
    assert!(st.sides[1].single_pos().mirror_boosts.is_none());
    // Trick: neither the old holder nor the new one keeps a record
    let mut st = battle(&[("alakazam", "synchronize", "leftovers", &["trick"])], &[("snorlax", "thickfat", "mirrorherb", REST)]);
    pending(&mut st, 1);
    step(&mut st, m(0), m(0));
    assert_eq!(st.single_mon(0).item, it("mirrorherb"));
    assert_eq!(st.single_mon(1).item, it("leftovers"));
    assert!(st.sides[0].single_pos().mirror_boosts.is_none() && st.sides[1].single_pos().mirror_boosts.is_none());
    assert_eq!((st.single_mon(0).boosts[0], st.single_mon(1).boosts[0]), (0, 0));
}

#[test]
fn mirror_herb_record_cleared_on_switch_out() {
    // the next holder at the same position finds no record when it enters
    let p2: &[Set] = &[("snorlax", "thickfat", "mirrorherb", REST), ("garchomp", "roughskin", "mirrorherb", WAIT)];
    let mut st = battle(&[("kingambit", "defiant", "", WAIT)], p2);
    pending(&mut st, 1);
    step(&mut st, m(0), sw(1));
    let h = st.single_mon(1);
    assert_eq!(h.species, SpeciesId::from_id("garchomp").unwrap());
    assert_eq!((h.item, h.boosts), (it("mirrorherb"), [0; 7]));
    assert!(st.sides[1].single_pos().mirror_boosts.is_none());
}

