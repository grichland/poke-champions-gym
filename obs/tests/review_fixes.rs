//! Regressions: the decision type after a pivot move that did not work, the speed flags against an
//! Unburden the Battle cannot date, the truth fill of an itemless Unburden user, and the switch-in cost of a
//! Pokémon whose ability changed on the field.

mod common;

use battle::*;
use cg_engine::sim::data::*;
use cg_engine::sim::MonSpec;
use common::*;
use obs::layout::*;
use obs::{DecisionType, Truth};
use players::view::{hazard_loss, speed, speed_range, vf, Fighter, FieldView};

fn own_w(slot: u8) -> Who {
    Who { side: Side::Own, slot }
}
fn opp_w(slot: u8) -> Who {
    Who { side: Side::Opp, slot }
}

fn no_anomalies(g: &G) {
    assert!(g.b.anomalies.is_empty(), "{:?}", g.b.anomalies);
}

/// Our Cinderace (U-turn, Eject Button) and Gholdengo (Baton Pass, Eject Button) lead in turn against
/// Rotom-Wash.
fn pivot_team() -> Vec<SetMsg> {
    let mut team = gold();
    team[5] = set("cinderace", Some("ejectbutton"), "blaze", ["pyroball", "uturn", "highjumpkick", "suckerpunch"]);
    team[0] = set("gholdengo", Some("ejectbutton"), "goodasgold", ["batonpass", "nastyplot", "makeitrain", "recover"]);
    team
}

fn eject(who: &str) -> Event {
    Event::Item { who: Some(own(who)), item: "ejectbutton".into(), what: ItemWhat::Used, of: None }
}

#[test]
fn pivot_that_did_not_switch_then_eject_button_is_forced() {
    let cases: Vec<(&str, Vec<Event>)> = vec![
        ("protected", vec![Event::Protect { who: opp("rotomwash") }]),
        ("missed", vec![Event::Miss { who: opp("rotomwash") }]),
        ("failed", vec![Event::Fail { who: Some(own("cinderace")), reason: None }]),
        ("immune", vec![Event::Result { how: Eff::Immune, who: Some(opp("rotomwash")) }]),
    ];
    for (name, after) in cases {
        let mut g = G::new(pivot_team(), &PREVIEW);
        g.picks([5, 1, 2]);
        g.evs(vec![enter(own("cinderace")), enter(opp("rotomwash")), turn(1), mv(own("cinderace"), "uturn")]);
        g.evs(after);
        g.evs(vec![mv(opp("rotomwash"), "hydropump"), hp_opp("rotomwash", 100.0, 100.0), eject("cinderace")]);
        let d = obs::decision(g.battle(), ReqKind::Replace);
        assert_eq!((d.kind, d.passes_on), (DecisionType::ForcedExit, false), "{}", name);
    }
    // Emergency Exit (no Eject Button row) after a U-turn that hit Protect
    let mut g = G::new(gold(), &PREVIEW);
    g.picks([2, 1, 0]);
    g.evs(vec![enter(own("golisopod")), enter(opp("rotomwash")), turn(1), mv(own("golisopod"), "uturn"), Event::Protect { who: opp("rotomwash") }]);
    g.evs(vec![mv(opp("rotomwash"), "hydropump"), hp_own("golisopod", 150, 60), Event::Ability { who: own("golisopod"), ability: "emergencyexit".into() }]);
    assert_eq!(obs::decision(g.battle(), ReqKind::Replace).kind, DecisionType::ForcedExit);
    // a U-turn that hit: a pivot
    let mut g = G::new(pivot_team(), &PREVIEW);
    g.picks([5, 1, 2]);
    g.evs(vec![enter(own("cinderace")), enter(opp("rotomwash")), turn(1), mv(own("cinderace"), "uturn"), hp_opp("rotomwash", 100.0, 80.0)]);
    no_anomalies(&g);
    assert_eq!(obs::decision(g.battle(), ReqKind::Replace).kind, DecisionType::Pivot);
}

#[test]
fn failed_baton_pass_then_eject_button_passes_nothing() {
    let mut g = G::new(pivot_team(), &PREVIEW);
    g.picks([0, 1, 2]);
    g.evs(vec![enter(own("gholdengo")), enter(opp("rotomwash")), turn(1), mv(own("gholdengo"), "nastyplot"), boost(own("gholdengo"), "spa", 2), turn(2)]);
    g.evs(vec![mv(own("gholdengo"), "batonpass"), Event::Fail { who: Some(own("gholdengo")), reason: None }, mv(opp("rotomwash"), "hydropump"), eject("gholdengo")]);
    let d = obs::decision(g.battle(), ReqKind::Replace);
    assert_eq!((d.kind, d.passes_on), (DecisionType::ForcedExit, false));
}

const HAWLUCHA_PREVIEW: [&str; 6] = ["hawlucha", "snorlax", "glimmora", "dragonite", "tyranitar", "mamoswine"];

/// The opponent's true sets: Hawlucha (Unburden, `item`, a slow build), Snorlax and Glimmora.
fn hawlucha_sets(item: ItemId) -> [MonSpec; 6] {
    let mk = |sp: &str, it: ItemId, ab: &str, mv: [&str; 4], nature: &str, evs: [u8; 6]| MonSpec {
        species: SpeciesId::from_id(sp).unwrap(),
        ability: AbilityId::from_id(ab).unwrap(),
        item: it,
        moves: mv.map(|x| MoveId::from_id(x).unwrap()),
        nmoves: 4,
        nature: nature_from_id(nature).unwrap(),
        evs,
        gender: 0,
    };
    let left = ItemId::from_id("leftovers").unwrap();
    let mut s = [MonSpec::default(); 6];
    s[0] = mk("hawlucha", item, "unburden", ["acrobatics", "closecombat", "swordsdance", "protect"], "brave", [32, 32, 2, 0, 0, 0]);
    s[1] = mk("snorlax", left, "thickfat", ["bodyslam", "curse", "rest", "earthquake"], "adamant", [32, 32, 2, 0, 0, 0]);
    s[2] = mk("glimmora", left, "toxicdebris", ["stealthrock", "powergem", "mortalspin", "earthpower"], "timid", [2, 0, 0, 32, 0, 32]);
    for i in 3..6 {
        s[i] = s[1];
        s[i].species = SpeciesId::from_id(HAWLUCHA_PREVIEW[i]).unwrap();
        s[i].ability = s[i].species.data().abilities[0];
    }
    s
}

/// Hawlucha as the oracle reads it: its true stats.
fn true_hawlucha(ob: &Battle, sets: &[MonSpec; 6]) -> Fighter {
    let mut f = Fighter::of(ob, opp_w(0), false);
    f.stats = obs::set_stats(&sets[0], sets[0].species);
    f
}

#[test]
fn itemless_unburden_user_is_not_doubled_with_the_truth() {
    let mut g = G::new(gold(), &HAWLUCHA_PREVIEW);
    g.picks([1, 0, 2]);
    g.evs(vec![enter(own("garchomp")), enter(opp("hawlucha")), turn(1)]);
    no_anomalies(&g);
    let b = *g.battle();
    let sets = hawlucha_sets(ItemId(0));
    let t = Truth::of(&sets, [0, 1, 2]);
    let (_, x) = both(&b, ReqKind::Turn, &t);
    let ob = obs::reveal(&b, &t);
    let field = FieldView::of(&ob);
    let raw = true_hawlucha(&ob, &sets);
    // the filled Battle alone shows "no item now", which reads as a lost item
    assert!(raw.vols & vf::UNBURDEN != 0);
    let plain = Fighter { vols: raw.vols & !vf::ABILITY_BITS, ..raw };
    assert!(close(row(&x, 3, F5_4), speed(&plain, &field) as f32 / 400.0));

    // a Sitrus Berry eaten on the field: doubled
    let mut g = G::new(gold(), &HAWLUCHA_PREVIEW);
    g.picks([1, 0, 2]);
    g.evs(vec![enter(own("garchomp")), enter(opp("hawlucha")), turn(1)]);
    g.evs(vec![Event::Item { who: Some(opp("hawlucha")), item: "sitrusberry".into(), what: ItemWhat::Used, of: None }]);
    let b = *g.battle();
    let sets = hawlucha_sets(ItemId::from_id("sitrusberry").unwrap());
    let t = Truth::of(&sets, [0, 1, 2]);
    let (_, x) = both(&b, ReqKind::Turn, &t);
    let ob = obs::reveal(&b, &t);
    let f = true_hawlucha(&ob, &sets);
    assert!(f.vols & vf::UNBURDEN != 0);
    assert!(close(row(&x, 3, F5_4), speed(&f, &FieldView::of(&ob)) as f32 / 400.0));
}

#[test]
fn undated_unburden_leaves_the_speed_flags_unsure() {
    let mut g = G::new(gold(), &HAWLUCHA_PREVIEW);
    g.picks([1, 0, 2]);
    g.evs(vec![enter(own("garchomp")), enter(opp("hawlucha")), turn(1), withdraw(opp("hawlucha")), enter(opp("snorlax")), turn(2)]);
    g.evs(vec![withdraw(opp("snorlax")), enter(opp("hawlucha")), turn(3)]);
    g.evs(vec![Event::Item { who: Some(opp("hawlucha")), item: "sitrusberry".into(), what: ItemWhat::Used, of: None }]);
    no_anomalies(&g);
    let b = *g.battle();
    let sets = hawlucha_sets(ItemId::from_id("sitrusberry").unwrap());
    let t = Truth::of(&sets, [0, 1, 2]);
    let (_, x) = both(&b, ReqKind::Turn, &t);
    let ob = obs::reveal(&b, &t);
    let field = FieldView::of(&ob);
    let theirs = true_hawlucha(&ob, &sets);
    assert!(theirs.vols & vf::UNBURDEN_MAYBE != 0);
    let (lo, hi) = speed_range(&theirs, &field);
    let ours = speed(&Fighter::of(&ob, own_w(1), false), &field);
    assert!(lo < ours && ours < hi, "{} {} {}", lo, ours, hi);
    // garchomp is faster than the plain speed, slower than the doubled one: neither is sure
    assert_eq!((row(&x, 0, F5_1_1), row(&x, 0, F5_1_2)), (0.0, 0.0));
    assert_eq!((row(&x, 3, F5_1_1), row(&x, 3, F5_1_2)), (0.0, 0.0));
}

#[test]
fn switch_in_cost_uses_the_ability_it_reenters_with() {
    let mut g = G::new(gold(), &PREVIEW);
    g.picks([1, 0, 2]);
    g.evs(vec![enter(own("garchomp")), enter(opp("rotomwash")), turn(1), side_start(Side::Own, "stealthrock")]);
    g.evs(vec![Event::AbilityChange { who: own("garchomp"), from: "roughskin".into(), to: "magicguard".into() }, turn(2)]);
    no_anomalies(&g);
    let b = *g.battle();
    let field = FieldView::of(&b);
    let now = Fighter::of(&b, own_w(1), false);
    assert_eq!(now.ab(), "magicguard");
    assert_eq!(hazard_loss(&b, &now, &field), 0.0);
    let back = Fighter { ability: Some(AbilityId::from_id("roughskin").unwrap()), ..now };
    let loss = hazard_loss(&b, &back, &field);
    assert!(loss > 0.0);
    let o = g.obs(ReqKind::Turn);
    assert!(close(row(&o, 0, F10_1), loss));
}
