//! The columns of the 0.7 addendum to contracts/MODEL.md, from protocol rows: ability changed,
//! grounded, the last-turn outcome flags, turns left of timed field effects, whether a side can still
//! Mega Evolve, the opposing active trapped, entries, the timed volatiles and the last move id.

mod common;

use battle::*;
use cg_engine::sim::data::*;
use cg_engine::sim::MonSpec;
use common::*;
use obs::layout::*;
use obs::{vocab, ObsBuffers, Truth};

fn no_anomalies(g: &G) {
    assert!(g.b.anomalies.is_empty(), "{:?}", g.b.anomalies);
}

/// An opposing set: neutral nature, no points.
fn spec(sp: &str, item: &str, ab: &str, moves: [&str; 4]) -> MonSpec {
    MonSpec {
        species: SpeciesId::from_id(sp).unwrap(),
        ability: AbilityId::from_id(ab).unwrap(),
        item: if item.is_empty() { ItemId(0) } else { ItemId::from_id(item).unwrap() },
        moves: moves.map(|x| MoveId::from_id(x).unwrap()),
        nmoves: 4,
        nature: 0,
        evs: [0; 6],
        gender: 0,
    }
}

/// The opponent's six for `PREVIEW` (rotomwash, snorlax, glimmora, dragonite, tyranitar, mamoswine) with
/// the first three brought; `items` for those three.
fn truth_sets(items: [&str; 3]) -> [MonSpec; 6] {
    let mut s = [MonSpec::default(); 6];
    s[0] = spec("rotomwash", items[0], "levitate", ["hydropump", "voltswitch", "lightscreen", "raindance"]);
    s[1] = spec("snorlax", items[1], "thickfat", ["bodyslam", "curse", "rest", "roar"]);
    s[2] = spec("glimmora", items[2], "toxicdebris", ["stealthrock", "powergem", "mortalspin", "earthpower"]);
    s[3] = spec("dragonite", "leftovers", "multiscale", ["extremespeed", "outrage", "earthquake", "firepunch"]);
    s[4] = spec("tyranitar", "leftovers", "sandstream", ["stoneedge", "crunch", "earthquake", "protect"]);
    s[5] = spec("mamoswine", "leftovers", "thickfat", ["earthquake", "iciclecrash", "iceshard", "stealthrock"]);
    s
}

fn oracle(g: &G, sets: &[MonSpec; 6], kind: ReqKind) -> (Box<ObsBuffers>, Box<ObsBuffers>) {
    both(g.battle(), kind, &Truth::of(sets, [0, 1, 2]))
}

/// Our Garchomp leads (row 0) against their Rotom-Wash (row 3); Gholdengo and Golisopod on our bench.
fn start() -> G {
    let mut g = G::new(gold(), &PREVIEW);
    g.picks([1, 0, 2]);
    g.evs(vec![enter(own("garchomp")), enter(opp("rotomwash")), turn(1)]);
    g
}

#[test]
fn ability_changed_by_skill_swap() {
    let mut g = start();
    assert_eq!((row(&g.obs(ReqKind::Turn), 0, F3_12), row(&g.obs(ReqKind::Turn), 3, F3_12)), (0.0, 0.0));
    g.evs(vec![
        mv(opp("rotomwash"), "skillswap"),
        Event::AbilityChange { who: opp("rotomwash"), from: "levitate".into(), to: "roughskin".into() },
        Event::AbilityChange { who: own("garchomp"), from: "roughskin".into(), to: "levitate".into() },
        turn(2),
    ]);
    no_anomalies(&g);
    let o = g.obs(ReqKind::Turn);
    assert_eq!((row(&o, 0, F3_12), row(&o, 3, F3_12)), (1.0, 1.0));
    // the same with the truth (shown by rows)
    let (p, x) = oracle(&g, &truth_sets(["leftovers", "leftovers", "leftovers"]), ReqKind::Turn);
    assert_eq!((p.rows[0][F3_12], p.rows[3][F3_12]), (x.rows[0][F3_12], x.rows[3][F3_12]));
    // a bench row never shows it; back on the bench our Garchomp has its own again
    g.evs(vec![withdraw(own("garchomp")), enter(own("gholdengo")), turn(3)]);
    let o = g.obs(ReqKind::Turn);
    assert_eq!((row(&o, 0, F3_12), row(&o, 1, F3_12), row(&o, 3, F3_12)), (0.0, 0.0, 1.0));
}

#[test]
fn grounded_with_air_balloon_known_and_unknown() {
    let mut g = G::new(gold(), &PREVIEW);
    g.picks([1, 0, 2]);
    g.evs(vec![enter(own("garchomp")), enter(opp("snorlax")), turn(1)]);
    let o = g.obs(ReqKind::Turn);
    // ours: known (Garchomp and Golisopod grounded, Gholdengo too: Steel/Ghost); theirs: item and ability unknown
    assert_eq!((row(&o, 0, F3_13), row(&o, 1, F3_13), row(&o, 2, F3_13)), (1.0, 1.0, 1.0));
    assert_eq!(row(&o, 3, F3_13), -1.0);
    // the truth: an Air Balloon
    let sets = truth_sets(["leftovers", "airballoon", "leftovers"]);
    let (_, x) = oracle(&g, &sets, ReqKind::Turn);
    assert_eq!(x.rows[3][F3_13], 0.0);
    // the balloon shown: still -1 while the ability is not
    g.ev(Event::Item { who: Some(opp("snorlax")), item: "airballoon".into(), what: ItemWhat::Activated, of: None });
    assert_eq!(row(&g.obs(ReqKind::Turn), 3, F3_13), -1.0);
    g.ev(Event::Ability { who: opp("snorlax"), ability: "thickfat".into() });
    no_anomalies(&g);
    assert_eq!(row(&g.obs(ReqKind::Turn), 3, F3_13), 0.0);
    // popped: grounded
    g.ev(Event::Item { who: Some(opp("snorlax")), item: "airballoon".into(), what: ItemWhat::Removed, of: None });
    assert_eq!(row(&g.obs(ReqKind::Turn), 3, F3_13), 1.0);
    // Rotom-Wash (Levitate) on their bench, once its ability and item are known: not grounded
    let mut g = start();
    g.evs(vec![Event::Ability { who: opp("rotomwash"), ability: "levitate".into() }]);
    g.evs(vec![Event::Item { who: Some(opp("rotomwash")), item: "leftovers".into(), what: ItemWhat::Activated, of: None }]);
    g.evs(vec![turn(2), withdraw(opp("rotomwash")), enter(opp("snorlax")), turn(3)]);
    no_anomalies(&g);
    let o = g.obs(ReqKind::Turn);
    assert_eq!((row(&o, 3, F3_13), row(&o, 4, F3_13)), (-1.0, 0.0));
}

/// The last-turn columns of one side after `evs` in turn 1, read at turn 2.
fn last_after(evs: Vec<Event>) -> Box<ObsBuffers> {
    let mut g = start();
    g.evs(evs);
    g.ev(turn(2));
    no_anomalies(&g);
    g.obs(ReqKind::Turn)
}

/// Which own last-turn outcome columns (L4-1.x, 1-based) are set.
fn own_set(o: &ObsBuffers) -> Vec<usize> {
    (0..14).filter(|i| o.last[L4_1_1 + i] != 0.0).map(|i| i + 1).collect()
}

fn opp_set(o: &ObsBuffers) -> Vec<usize> {
    (0..14).filter(|i| o.last[L4_2_1 + i] != 0.0).map(|i| i + 1).collect()
}

#[test]
fn last_turn_outcomes() {
    assert_eq!(L4_1_14, L4_1_1 + 13);
    assert_eq!(L4_2_14, L4_2_1 + 13);
    // a miss
    let o = last_after(vec![mv(own("garchomp"), "dragonclaw"), Event::Miss { who: opp("rotomwash") }]);
    assert_eq!((own_set(&o), opp_set(&o)), (vec![1], vec![]));
    // a failed move
    let o = last_after(vec![mv(own("garchomp"), "swordsdance"), Event::Fail { who: Some(own("garchomp")), reason: None }]);
    assert_eq!(own_set(&o), vec![2]);
    // blocked by Protect
    let o = last_after(vec![mv(opp("rotomwash"), "protect"), vol(opp("rotomwash"), "protect", None), mv(own("garchomp"), "earthquake"), Event::Protect { who: opp("rotomwash") }]);
    assert_eq!((own_set(&o), opp_set(&o)), (vec![3], vec![]));
    // a multi-hit move: hits / 5
    let o = last_after(vec![mv(opp("rotomwash"), "hydropump"), Event::Hits { n: 2 }]);
    assert!(close(o.last[L4_2_1 + 3], 0.4));
    // super effective, then an immune hit
    let o = last_after(vec![mv(own("garchomp"), "dragonclaw"), Event::Result { how: Eff::Super, who: Some(opp("rotomwash")) }, hp_opp("rotomwash", 100.0, 40.0)]);
    assert_eq!(own_set(&o), vec![5]);
    let o = last_after(vec![mv(own("garchomp"), "earthquake"), Event::Result { how: Eff::Immune, who: Some(opp("rotomwash")) }]);
    assert_eq!(own_set(&o), vec![7]);
    let o = last_after(vec![mv(opp("rotomwash"), "hydropump"), Event::Result { how: Eff::Resisted, who: Some(own("garchomp")) }]);
    assert_eq!(opp_set(&o), vec![6]);
    // could not move: asleep, frozen, fully paralysed, flinched, another reason
    for (st, reason, k) in [(Some("slp"), "slp", 8), (Some("frz"), "frz", 9), (Some("par"), "par", 10), (None, "flinch", 11), (None, "attract", 12)] {
        let mut evs = vec![];
        if let Some(st) = st {
            evs.push(Event::Status { who: own("garchomp"), status: st.into(), effect: None });
        }
        evs.push(Event::Cant { who: Some(own("garchomp")), reason: reason.into() });
        let o = last_after(evs);
        assert_eq!(own_set(&o), vec![k], "{}", reason);
    }
    // confused, it moved all the same: no self-hit
    let o = last_after(vec![
        vol(own("garchomp"), "confusion", None),
        Event::VolatileHit { effect: "confusion".into(), who: Some(own("garchomp")) },
        mv(own("garchomp"), "dragonclaw"),
    ]);
    assert_eq!(own_set(&o), Vec::<usize>::new());
    // hurt itself in its confusion
    let o = last_after(vec![
        vol(own("garchomp"), "confusion", None),
        Event::VolatileHit { effect: "confusion_self_hit".into(), who: Some(own("garchomp")) },
    ]);
    assert_eq!(own_set(&o), vec![13]);
    // Roar drags in our Gholdengo
    let o = last_after(vec![mv(opp("rotomwash"), "roar"), enter(own("gholdengo")).dragged()]);
    assert_eq!((own_set(&o), opp_set(&o)), (vec![14], vec![]));
    // the same in the oracle fill
    let mut g = start();
    g.evs(vec![mv(own("garchomp"), "dragonclaw"), Event::Miss { who: opp("rotomwash") }, turn(2)]);
    let (p, x) = oracle(&g, &truth_sets(["leftovers", "leftovers", "leftovers"]), ReqKind::Turn);
    assert_eq!(p.last, x.last);
}

trait Dragged {
    fn dragged(self) -> Event;
}

impl Dragged for Event {
    fn dragged(self) -> Event {
        match self {
            Event::Enter { who, .. } => Event::Enter { who, forced: true },
            e => e,
        }
    }
}

/// Turns left of a timed field effect over 8.
fn left(n: f32) -> f32 {
    n / 8.0
}

#[test]
fn turns_left_with_and_without_light_clay() {
    let mut team = gold();
    team[0] = set("gholdengo", Some("lightclay"), "goodasgold", ["reflect", "lightscreen", "tailwind", "makeitrain"]);
    team[1] = set("garchomp", Some("garchompitez"), "roughskin", ["reflect", "dragonclaw", "swordsdance", "protect"]);
    let mut g = G::new(team.clone(), &PREVIEW);
    g.picks([0, 1, 2]);
    g.evs(vec![enter(own("gholdengo")), enter(opp("rotomwash")), turn(1)]);
    g.evs(vec![mv(own("gholdengo"), "reflect"), side_start(Side::Own, "reflect"), mv(opp("rotomwash"), "lightscreen"), side_start(Side::Opp, "lightscreen"), turn(2)]);
    no_anomalies(&g);
    let o = g.obs(ReqKind::Turn);
    // ours with Light Clay: 8 from turn 1, one end of turn passed
    assert!(close(o.field[G3_5_1], left(7.0)));
    // theirs: the setter's item not known
    assert_eq!(o.field[G3_6_1 + 1], -1.0);
    // with the truth: Light Clay or not
    let (p, x) = oracle(&g, &truth_sets(["lightclay", "leftovers", "leftovers"]), ReqKind::Turn);
    assert_eq!(p.field[G3_6_1 + 1], -1.0);
    assert!(close(x.field[G3_6_1 + 1], left(7.0)));
    let (_, x) = oracle(&g, &truth_sets(["leftovers", "leftovers", "leftovers"]), ReqKind::Turn);
    assert!(close(x.field[G3_6_1 + 1], left(4.0)));
    // their item shown (Frisk): known without the truth
    g.ev(Event::Item { who: Some(opp("rotomwash")), item: "leftovers".into(), what: ItemWhat::Found, of: None });
    assert!(close(g.obs(ReqKind::Turn).field[G3_6_1 + 1], left(4.0)));
    // Tailwind 4 (no item extends it); a turn later both count down
    g.evs(vec![turn(3), mv(own("gholdengo"), "tailwind"), side_start(Side::Own, "tailwind"), turn(4)]);
    let o = g.obs(ReqKind::Turn);
    assert!(close(o.field[G3_5_1 + 3], left(3.0)));
    assert!(close(o.field[G3_5_1], left(5.0)));
    assert!(close(o.field[G3_6_1 + 1], left(2.0)));
    // Reflect by our Garchomp, which holds no Light Clay: 5
    let mut g = G::new(team, &PREVIEW);
    g.picks([1, 0, 2]);
    g.evs(vec![enter(own("garchomp")), enter(opp("rotomwash")), turn(1), mv(own("garchomp"), "reflect"), side_start(Side::Own, "reflect"), turn(2)]);
    no_anomalies(&g);
    assert!(close(g.obs(ReqKind::Turn).field[G3_5_1], left(4.0)));
}

#[test]
fn weather_and_terrain_turns_left() {
    // Sand Stream on entry before turn 1: five ends of turn from turn 1 on
    let preview = ["tyranitar", "snorlax", "glimmora", "dragonite", "rotomwash", "mamoswine"];
    let mut g = G::new(gold(), &preview);
    g.picks([1, 0, 2]);
    g.evs(vec![enter(own("garchomp")), enter(opp("tyranitar")), Event::Ability { who: opp("tyranitar"), ability: "sandstream".into() }]);
    g.evs(vec![Event::Weather { weather: "sandstorm".into(), what: StartEnd::Start }, turn(1)]);
    no_anomalies(&g);
    let o = g.obs(ReqKind::Turn);
    assert_eq!(o.field[G9_4], -1.0);
    let mut sets = truth_sets(["smoothrock", "leftovers", "leftovers"]);
    sets[0] = spec("tyranitar", "smoothrock", "sandstream", ["stoneedge", "crunch", "earthquake", "protect"]);
    sets[4] = spec("rotomwash", "leftovers", "levitate", ["hydropump", "voltswitch", "lightscreen", "raindance"]);
    let (_, x) = both(g.battle(), ReqKind::Turn, &Truth::of(&sets, [0, 1, 2]));
    assert!(close(x.field[G9_4], left(8.0)));
    sets[0].item = ItemId::from_id("leftovers").unwrap();
    let (_, x) = both(g.battle(), ReqKind::Turn, &Truth::of(&sets, [0, 1, 2]));
    assert!(close(x.field[G9_4], left(5.0)));
    // a terrain set by our Garchomp (no Terrain Extender) on turn 1, read on turn 3
    g.evs(vec![mv(own("garchomp"), "earthquake"), Event::Field { effect: "electricterrain".into(), what: StartEnd::Start }, turn(2), turn(3)]);
    assert!(close(g.obs(ReqKind::Turn).field[G2_9], left(3.0)));
    // strong weather never ends
    g.ev(Event::Weather { weather: "desolateland".into(), what: StartEnd::Start });
    assert_eq!(g.obs(ReqKind::Turn).field[G9_4], 1.0);
}

#[test]
fn turns_left_from_the_item_held_as_it_began() {
    let mut team = gold();
    team[0] = set("gholdengo", Some("lightclay"), "goodasgold", ["reflect", "lightscreen", "tailwind", "makeitrain"]);
    team[1] = set("garchomp", Some("leftovers"), "roughskin", ["reflect", "dragonclaw", "swordsdance", "protect"]);
    let knock = |who: Mon| Event::Item { who: Some(who), item: "lightclay".into(), what: ItemWhat::Removed, of: Some(opp("rotomwash")) };
    // Light Clay knocked off before Reflect: 5
    let mut g = G::new(team.clone(), &PREVIEW);
    g.picks([0, 1, 2]);
    g.evs(vec![enter(own("gholdengo")), enter(opp("rotomwash")), turn(1), mv(opp("rotomwash"), "knockoff"), knock(own("gholdengo"))]);
    g.evs(vec![mv(own("gholdengo"), "reflect"), side_start(Side::Own, "reflect"), turn(2)]);
    no_anomalies(&g);
    assert!(close(g.obs(ReqKind::Turn).field[G3_5_1], left(4.0)));
    // knocked off after Reflect: still 8
    let mut g = G::new(team.clone(), &PREVIEW);
    g.picks([0, 1, 2]);
    g.evs(vec![enter(own("gholdengo")), enter(opp("rotomwash")), turn(1), mv(own("gholdengo"), "reflect"), side_start(Side::Own, "reflect")]);
    g.evs(vec![mv(opp("rotomwash"), "knockoff"), knock(own("gholdengo")), turn(2)]);
    no_anomalies(&g);
    assert!(close(g.obs(ReqKind::Turn).field[G3_5_1], left(7.0)));
    // their Light Screen with their item not shown, then Trick: what it held then is still not known
    let mut g = G::new(team, &PREVIEW);
    g.picks([1, 0, 2]);
    g.evs(vec![enter(own("garchomp")), enter(opp("rotomwash")), turn(1), mv(opp("rotomwash"), "lightscreen"), side_start(Side::Opp, "lightscreen"), turn(2)]);
    g.evs(vec![
        mv(opp("rotomwash"), "trick"),
        Event::Once { effect: "trick".into(), who: Some(opp("rotomwash")) },
        Event::Item { who: Some(own("garchomp")), item: "lightclay".into(), what: ItemWhat::Received, of: None },
        Event::Item { who: Some(opp("rotomwash")), item: "leftovers".into(), what: ItemWhat::Received, of: None },
        turn(3),
    ]);
    no_anomalies(&g);
    assert_eq!(g.obs(ReqKind::Turn).field[G3_6_1 + 1], -1.0);
    let (p, x) = oracle(&g, &truth_sets(["lightclay", "leftovers", "leftovers"]), ReqKind::Turn);
    assert_eq!(p.field[G3_6_1 + 1], -1.0);
    assert!(close(x.field[G3_6_1 + 1], left(6.0)));
    // its item shown after it set one, and not changed since: what it held then
    let mut g = start();
    g.evs(vec![mv(opp("rotomwash"), "lightscreen"), side_start(Side::Opp, "lightscreen"), turn(2)]);
    g.ev(Event::Item { who: Some(opp("rotomwash")), item: "lightclay".into(), what: ItemWhat::Found, of: None });
    assert!(close(g.obs(ReqKind::Turn).field[G3_6_1 + 1], left(7.0)));
}

#[test]
fn opp_trapped_with_our_copied_ability_unknown() {
    let mut team = gold();
    team[3] = set("ditto", None, "imposter", ["transform", "transform", "transform", "transform"]);
    let preview = ["gengar", "snorlax", "rotomwash", "dragonite", "tyranitar", "mamoswine"];
    let mut sets = [MonSpec::default(); 6];
    sets[0] = spec("gengar", "gengarite", "cursedbody", ["shadowball", "sludgebomb", "protect", "taunt"]);
    sets[1] = spec("snorlax", "leftovers", "thickfat", ["bodyslam", "curse", "rest", "roar"]);
    sets[2] = spec("rotomwash", "leftovers", "levitate", ["hydropump", "voltswitch", "lightscreen", "raindance"]);
    let truth = Truth::of(&sets, [0, 1, 2]);
    // into a Gengar whose ability was never shown: none of Gengar's traps
    let mut g = G::new(team.clone(), &preview);
    g.picks([3, 0, 1]);
    g.evs(vec![enter(own("ditto")), enter(opp("gengar")), turn(1), mv(own("ditto"), "transform"), Event::Transform { who: own("ditto"), into: "gengar".into() }]);
    g.evs(vec![withdraw(opp("gengar")), enter(opp("snorlax")), turn(2)]);
    no_anomalies(&g);
    assert_eq!(g.battle().mon(Who { side: Side::Own, slot: 3 }).ability, None);
    let (p, x) = both(g.battle(), ReqKind::Turn, &truth);
    assert_eq!((p.field[G1_2_3], x.field[G1_2_3]), (0.0, 0.0));
    // into Mega Gengar (Shadow Tag) with what we copied not shown: not known without the truth
    let mut g = G::new(team, &preview);
    g.picks([3, 0, 1]);
    g.evs(vec![enter(own("ditto")), enter(opp("gengar")), turn(1)]);
    g.evs(vec![Event::MegaStone { who: opp("gengar"), stone: "gengarite".into() }, Event::Mega { who: opp("gengar"), form: Some("gengarmega".into()) }]);
    g.evs(vec![mv(own("ditto"), "transform"), Event::Transform { who: own("ditto"), into: "gengarmega".into() }]);
    g.evs(vec![withdraw(opp("gengar")), enter(opp("snorlax")), turn(2)]);
    no_anomalies(&g);
    let mut b = *g.battle();
    assert_eq!(b.mon(Who { side: Side::Own, slot: 3 }).ability.map(|a| a.id()), Some("shadowtag"));
    b.sides[0].team[3].ability = None;
    let (p, x) = both(&b, ReqKind::Turn, &truth);
    assert_eq!((p.field[G1_2_3], x.field[G1_2_3]), (-1.0, 1.0));
}

#[test]
fn rooms_elapsed() {
    let mut g = start();
    g.evs(vec![mv(opp("rotomwash"), "gravity"), Event::Field { effect: "gravity".into(), what: StartEnd::Start }]);
    g.evs(vec![Event::Field { effect: "magicroom".into(), what: StartEnd::Start }, turn(2)]);
    g.evs(vec![Event::Field { effect: "wonderroom".into(), what: StartEnd::Start }, turn(3)]);
    let o = g.obs(ReqKind::Turn);
    assert!(close(o.field[G2_8_1], 2.0 / 5.0) && close(o.field[G2_8_2], 2.0 / 5.0) && close(o.field[G2_8_3], 1.0 / 5.0));
    assert_eq!(o.field[G2_7], 0.0);
}

#[test]
fn opp_can_mega_before_and_after() {
    let preview = ["tyranitar", "snorlax", "rotomwash", "mamoswine", "corviknight", "hippowdon"];
    let mut g = G::new(gold(), &preview);
    g.picks([1, 0, 2]);
    g.evs(vec![enter(own("garchomp")), enter(opp("tyranitar")), turn(1)]);
    let o = g.obs(ReqKind::Turn);
    // ours: Garchomp holds its stone; theirs: Tyranitar's item not shown
    assert_eq!((o.field[G1_8_1], o.field[G1_8_2]), (1.0, -1.0));
    let mut sets = [MonSpec::default(); 6];
    for (i, sp) in preview.iter().enumerate() {
        sets[i] = spec(sp, "leftovers", SpeciesId::from_id(sp).unwrap().data().abilities[0].id(), ["protect", "rest", "earthquake", "substitute"]);
    }
    sets[0] = spec("tyranitar", "tyranitarite", "sandstream", ["stoneedge", "crunch", "earthquake", "protect"]);
    let (_, x) = both(g.battle(), ReqKind::Turn, &Truth::of(&sets, [0, 1, 2]));
    assert_eq!(x.field[G1_8_2], 1.0);
    sets[0].item = ItemId::from_id("leftovers").unwrap();
    let (_, x) = both(g.battle(), ReqKind::Turn, &Truth::of(&sets, [0, 1, 2]));
    assert_eq!(x.field[G1_8_2], 0.0);
    // the stone shown, then their Mega Evolution
    g.ev(Event::MegaStone { who: opp("tyranitar"), stone: "tyranitarite".into() });
    assert_eq!(g.obs(ReqKind::Turn).field[G1_8_2], 1.0);
    g.ev(Event::Mega { who: opp("tyranitar"), form: Some("tyranitarmega".into()) });
    no_anomalies(&g);
    assert_eq!(g.obs(ReqKind::Turn).field[G1_8_2], 0.0);
    // ours after our Mega Evolution
    let mut gm = start();
    assert_eq!(gm.obs(ReqKind::Turn).field[G1_8_1], 1.0);
    gm.evs(vec![Event::MegaStone { who: own("garchomp"), stone: "garchompitez".into() }, Event::Mega { who: own("garchomp"), form: None }]);
    no_anomalies(&gm);
    assert_eq!(gm.obs(ReqKind::Turn).field[G1_8_1], 0.0);
    // a preview with no Mega anywhere: 0 from the start
    let mut g = G::new(gold(), &["snorlax", "rotomwash", "mamoswine", "corviknight", "hippowdon", "kingambit"]);
    g.picks([1, 0, 2]);
    g.evs(vec![enter(own("garchomp")), enter(opp("snorlax")), turn(1)]);
    assert_eq!(g.obs(ReqKind::Turn).field[G1_8_2], 0.0);
}

#[test]
fn opp_trapped_by_shadow_tag() {
    let mut team = gold();
    team[3] = set("gengar", None, "shadowtag", ["shadowball", "sludgebomb", "protect", "taunt"]);
    let mut g = G::new(team, &PREVIEW);
    g.picks([3, 0, 1]);
    g.evs(vec![enter(own("gengar")), enter(opp("snorlax")), turn(1)]);
    let o = g.obs(ReqKind::Turn);
    // a trap applies: their item (Shed Shell) and ability (Shadow Tag, Run Away) not known
    assert_eq!(o.field[G1_2_3], -1.0);
    let sets = truth_sets(["leftovers", "leftovers", "leftovers"]);
    let (_, x) = oracle(&g, &sets, ReqKind::Turn);
    assert_eq!(x.field[G1_2_3], 1.0);
    let (_, x) = oracle(&g, &truth_sets(["leftovers", "shedshell", "leftovers"]), ReqKind::Turn);
    assert_eq!(x.field[G1_2_3], 0.0);
    // both shown: trapped
    g.evs(vec![
        Event::Ability { who: opp("snorlax"), ability: "thickfat".into() },
        Event::Item { who: Some(opp("snorlax")), item: "leftovers".into(), what: ItemWhat::Activated, of: None },
    ]);
    no_anomalies(&g);
    assert_eq!(g.obs(ReqKind::Turn).field[G1_2_3], 1.0);
    // with no trap at all the answer is known
    let mut g = start();
    assert_eq!(g.obs(ReqKind::Turn).field[G1_2_3], 0.0);
    g.evs(vec![mv(own("garchomp"), "dragonclaw"), turn(2)]);
    assert_eq!(g.obs(ReqKind::Turn).field[G1_2_3], 0.0);
}

#[test]
fn entries_timers_flags_and_last_move() {
    let mut g = start();
    g.evs(vec![mv(own("garchomp"), "dragonclaw"), vol(own("garchomp"), "confusion", None), vol(opp("rotomwash"), "yawn", None)]);
    g.evs(vec![vol(own("garchomp"), "disable", Some(Detail::Id("dragonclaw".into()))), vol(own("garchomp"), "magnetrise", None), turn(2)]);
    // Yawn one turn on (it acts at the end of this turn)
    assert!(close(g.obs(ReqKind::Turn).rows[3][F9_1_6], 1.0 / 2.0));
    g.evs(vec![mv(opp("rotomwash"), "whirlpool"), vol(own("garchomp"), "partiallytrapped", Some(Detail::Id("whirlpool".into()))), turn(3)]);
    no_anomalies(&g);
    let o = g.obs(ReqKind::Turn);
    let r = &o.rows[0];
    assert!(close(r[F9_1_3], 2.0 / 4.0) && close(r[F9_1_4], 2.0 / 4.0) && close(r[F9_1_5], 1.0 / 5.0) && close(r[F9_1_7], 2.0 / 5.0));
    // Yawn has acted: gone
    assert_eq!(o.rows[3][F9_1_6], 0.0);
    assert_eq!(o.row_ids[0][F3_14], vocab::mv(MoveId::from_id("dragonclaw")));
    assert_eq!(o.row_ids[3][F3_14], vocab::mv(MoveId::from_id("whirlpool")));
    // the bench: no timers, no last move
    assert!(o.rows[1][F9_1_3..=F9_1_11].iter().all(|x| *x == 0.0) && o.row_ids[1][F3_14] == 0);
    // entries: Garchomp twice after a switch back
    assert!(close(r[F6_3], 0.25));
    g.evs(vec![withdraw(own("garchomp")), enter(own("gholdengo")), turn(4), withdraw(own("gholdengo")), enter(own("garchomp")), turn(5)]);
    let o = g.obs(ReqKind::Turn);
    assert!(close(o.rows[0][F6_3], 0.5) && close(o.rows[1][F6_3], 0.25) && o.rows[2][F6_3] == 0.0);
    // the Battle's own uncertainty flags
    let mut b = *g.battle();
    b.sides[1].team[0].hp_estimated = true;
    b.sides[0].team[1].pp_uncertain = true;
    let mut o = Box::new(ObsBuffers::default());
    obs::observe(&b, ReqKind::Turn, &mut o);
    assert_eq!((o.rows[3][F4_5], o.rows[0][F4_6], o.rows[0][F4_5]), (1.0, 1.0, 0.0));
}

/// Their Ditto copied our Aegislash in Blade form, which then went back to Shield: the copy keeps the Blade
/// stats it took (our set's, so known in both fills), not the Ditto's own.
#[test]
fn copied_stats_kept_after_the_copied_form_changes() {
    let mut team = gold();
    team[3] = set("aegislash", Some("leftovers"), "stancechange", ["shadowball", "kingsshield", "closecombat", "shadowsneak"]);
    let preview = ["ditto", "snorlax", "rotomwash", "dragonite", "tyranitar", "mamoswine"];
    let mut sets = [MonSpec::default(); 6];
    sets[0] = spec("ditto", "choicescarf", "imposter", ["transform", "transform", "transform", "transform"]);
    sets[1] = spec("snorlax", "leftovers", "thickfat", ["bodyslam", "curse", "rest", "roar"]);
    sets[2] = spec("rotomwash", "leftovers", "levitate", ["hydropump", "voltswitch", "lightscreen", "raindance"]);
    let truth = Truth::of(&sets, [0, 1, 2]);
    let mut g = G::new(team, &preview);
    g.picks([3, 0, 1]);
    g.evs(vec![enter(own("aegislash")), enter(opp("ditto")), turn(1)]);
    g.evs(vec![Event::Form { who: own("aegislash"), form: "aegislashblade".into() }, mv(own("aegislash"), "shadowball")]);
    g.evs(vec![Event::Transform { who: opp("ditto"), into: "aegislashblade".into() }, turn(2)]);
    g.evs(vec![Event::Form { who: own("aegislash"), form: "aegislash".into() }, mv(own("aegislash"), "kingsshield"), turn(3)]);
    no_anomalies(&g);
    let want: Vec<f32> = stats_of("aegislashblade", "jolly", [2, 32, 0, 0, 0, 32])[1..].iter().map(|x| (*x as f32 / 400.0).clamp(0.0, 2.0)).collect();
    let (p, x) = both(g.battle(), ReqKind::Turn, &truth);
    assert_eq!(&p.rows[3][F2_4_1 + 1..F2_4_1 + 6], &want[..], "player's fill");
    assert_eq!(&x.rows[3][F2_4_1 + 1..F2_4_1 + 6], &want[..], "with the truth");
}
