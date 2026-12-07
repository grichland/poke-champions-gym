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

fn emergency_exit(who: Mon) -> Event {
    Event::Ability { who, ability: "emergencyexit".into() }
}

/// The counters without the item and ability row flags (an Eject Button's row is an item row, Emergency
/// Exit's an ability row).
fn without_row_flags(mut t: battle::track::Track) -> battle::track::Track {
    for s in t.sides.iter_mut() {
        (s.item_now, s.item_last, s.ability_now, s.ability_last) = (false, false, false, false);
    }
    t
}

/// Our U-turn drops their Emergency Exit Golisopod to half before it moves: both sides switch (Champions),
/// and its move never runs. The Ability row takes their active out, as their Eject Button's Used row does:
/// at our pivot replace request opp_yet_to_act is 0, and the rows after it give the Battle the Eject Button
/// gives (the departure counted once).
#[test]
fn their_emergency_exit_against_our_pivot() {
    let preview = ["golisopod", "snorlax", "glimmora", "dragonite", "tyranitar", "mamoswine"];
    let play = |leave: Event| {
        let mut g = G::new(pivot_team(), &preview);
        g.picks([5, 1, 2]);
        g.evs(vec![enter(own("cinderace")), enter(opp("golisopod")), turn(1), mv(own("cinderace"), "uturn"), hp_opp("golisopod", 100.0, 45.0), leave]);
        no_anomalies(&g);
        let at_request = *g.battle();
        g.evs(vec![Event::Withdraw { who: own("cinderace"), pivot: true }, enter(own("garchomp")), enter(opp("snorlax")), turn(2)]);
        no_anomalies(&g);
        (at_request, *g.battle())
    };
    let (b, after) = play(emergency_exit(opp("golisopod")));
    assert_eq!(b.active(Side::Opp), None, "their Golisopod is going out");
    assert_eq!(b.ctx.withdrawn[1], Some((0, false)), "a forced exit, not a pivot");
    let d = obs::decision(&b, ReqKind::Replace);
    assert_eq!((d.kind, d.opp_yet_to_act, d.opp_replacing_too, d.passes_on), (DecisionType::Pivot, false, false, false));
    let (eb, eafter) = play(Event::Item { who: Some(opp("golisopod")), item: "ejectbutton".into(), what: ItemWhat::Used, of: None });
    assert_eq!(obs::decision(&eb, ReqKind::Replace), d);
    assert_eq!((b.sides[1].active, b.sides[1].now, without_row_flags(b.track)), (eb.sides[1].active, eb.sides[1].now, without_row_flags(eb.track)));
    // after the switches: the same records, actives and counters (their Golisopod left once)
    assert_eq!(without_row_flags(after.track), without_row_flags(eafter.track));
    assert_eq!(after.track.sides[1].leave_run, 1);
    assert_eq!((after.sides[0], after.sides[1].active, after.sides[1].now, after.sides[1].last), (eafter.sides[0], eafter.sides[1].active, eafter.sides[1].now, eafter.sides[1].last));
    assert_eq!(after.mon(opp_w(0)).ability, Some(AbilityId::from_id("emergencyexit").unwrap()));
}

/// The mirror: their U-turn into our Emergency Exit Golisopod. A forced exit, they have acted, our active is
/// out at the request; after the switches the Battle is the one built without the Ability row (the `enter`
/// alone took our Golisopod out before): the departure is counted once. The evidence facts too: their faster
/// replacement enters while our Golisopod is out, but both instant switches come before the switch-in
/// handlers (engine `run_switch`: one batch), so Intimidate and Frisk act on our Garchomp and their absence
/// is a fact, as it was when the Golisopod still stood there. Our Eject Button's Used row in its place (in
/// Champions their pivot's switch stays) gives the same facts.
#[test]
fn our_emergency_exit_against_their_pivot() {
    let preview = ["meowscarada", "snorlax", "glimmora", "dragonite", "tyranitar", "mamoswine"];
    // our Golisopod holds an item, as our Garchomp does: Frisk has one to find either way
    let mut team = gold();
    team[2] = set("golisopod", Some("ejectbutton"), "emergencyexit", ["uturn", "liquidation", "spikes", "protect"]);
    let play = |row: Option<Event>| {
        let mut g = G::new(team.clone(), &preview);
        g.picks([2, 1, 0]);
        g.evs(vec![enter(own("golisopod")), enter(opp("meowscarada")), turn(1), mv(opp("meowscarada"), "uturn"), hp_own("golisopod", 152, 60)]);
        if let Some(e) = row {
            g.ev(e);
        }
        no_anomalies(&g);
        let at_request = *g.battle();
        g.evs(vec![Event::Withdraw { who: opp("meowscarada"), pivot: true }, enter(opp("snorlax")), enter(own("garchomp")), turn(2)]);
        no_anomalies(&g);
        (at_request, *g.battle())
    };
    let (b, after) = play(Some(emergency_exit(own("golisopod"))));
    assert_eq!(b.active(Side::Own), None, "our Golisopod is going out");
    let d = obs::decision(&b, ReqKind::Replace);
    assert_eq!((d.kind, d.opp_yet_to_act, d.opp_replacing_too, d.passes_on), (DecisionType::ForcedExit, false, false, false));
    let (_, without) = play(None);
    assert_eq!((after.sides, without_row_flags(after.track), after.picks), (without.sides, without_row_flags(without.track), without.picks));
    assert_eq!(after.track.sides[0].leave_run, 1);
    let bit = |name: &str| battle::facts::entry_bit(battle::facts::ENTRY.iter().position(|x| x.name == name).unwrap());
    let both = bit("intimidate") | bit("frisk");
    assert_eq!(without.facts.mons[1] & both, both, "Snorlax showed no Intimidate and no Frisk");
    assert_eq!(after.facts, without.facts, "the facts of the Battle without the row");
    let (eb, eafter) = play(Some(eject("golisopod")));
    assert_eq!(eb.active(Side::Own), None, "our Golisopod is going out");
    assert_eq!(eafter.facts, without.facts, "the facts with our Eject Button");
}

/// Our Golisopod's Liquidation KOs their Destiny Bond Gengar; Rocky Helmet dropped it below half inside the
/// hit, so its Emergency Exit row came first, and the faints that follow take it too (engine moves.rs: the
/// Emergency Exit check inside the hit, then `resolve_faints`). A faint, not a departure: after the
/// replacements the Battle is the one built without the Ability row (no leave run, no replacement in the
/// turn record, no withdrawal left for the `enter`). The rows are in the engine's order (bench/results
/// 2026-12-07-fz-probe2.log, Rocky Helmet's cause and the Destiny Bond rows aside): a faint clears the switch
/// flag (status.rs `faint_by`, Showdown's pokemon.faint), so the holder is not replaced mid-turn on its own;
/// both fainted actives are replaced together after the end of the turn (`check_fainted`), the faster
/// side's first.
#[test]
fn emergency_exit_then_faint_is_a_faint() {
    let preview = ["gengar", "snorlax", "glimmora", "dragonite", "tyranitar", "mamoswine"];
    let play = |row: bool| {
        let mut g = G::new(gold(), &preview);
        g.picks([2, 1, 0]);
        g.evs(vec![enter(own("golisopod")), enter(opp("gengar")), turn(1), mv(opp("gengar"), "destinybond"), mv(own("golisopod"), "liquidation"), hp_opp("gengar", 100.0, 0.0), hp_own("golisopod", 152, 60)]);
        if row {
            g.ev(emergency_exit(own("golisopod")));
        }
        g.evs(vec![Event::Faint { who: opp("gengar") }, Event::Faint { who: own("golisopod") }]);
        no_anomalies(&g);
        let fainted = *g.battle();
        g.evs(vec![enter(opp("snorlax")), enter(own("garchomp")), turn(2)]);
        no_anomalies(&g);
        (fainted, *g.battle())
    };
    let (b, after) = play(true);
    let (wb, without) = play(false);
    assert_eq!((b.ctx.withdrawn, b.track.sides[0].left_now), (wb.ctx.withdrawn, wb.track.sides[0].left_now), "nothing left to count");
    assert_eq!(obs::decision(&b, ReqKind::Replace), obs::decision(&wb, ReqKind::Replace));
    assert_eq!(after.track.sides[0].leave_run, 0, "a faint is not a departure");
    assert_eq!(after.sides[0].last.to, None);
    assert_eq!((after.sides, without_row_flags(after.track), after.picks, after.facts), (without.sides, without_row_flags(without.track), without.picks, without.facts));
}

/// Their faster Golisopod has acted; our slower Cinderace's U-turn drops it to half: both switch (Champions).
/// Their instant switch goes first, so Snorlax's `enter` opens the facts window while our Cinderace still
/// stands, and our pivot's withdraw row comes after it. Both switch-ins are one batch (engine `run_switch`:
/// both instant switches come before the switch-in handlers), so Intimidate and Frisk act on our Garchomp:
/// their absence is a fact, as in the same batch with our rows first. Their Eject Button's Used row in place
/// of the Ability row gives the same. (Only Snorlax's facts are compared: Golisopod's Rocky Helmet fact from
/// our U-turn closes at the next `enter` or withdraw row, and is not read once Snorlax has taken its place.)
#[test]
fn their_forced_exit_before_our_slower_pivot() {
    let preview = ["golisopod", "snorlax", "glimmora", "dragonite", "tyranitar", "mamoswine"];
    let play = |leave: Event, ours_first: bool| {
        let mut g = G::new(pivot_team(), &preview);
        g.picks([5, 1, 2]);
        g.evs(vec![enter(own("cinderace")), enter(opp("golisopod")), turn(1), mv(opp("golisopod"), "swordsdance"), boost(opp("golisopod"), "atk", 2)]);
        g.evs(vec![mv(own("cinderace"), "uturn"), hp_opp("golisopod", 100.0, 45.0), leave]);
        no_anomalies(&g);
        let ours = vec![Event::Withdraw { who: own("cinderace"), pivot: true }, enter(own("garchomp"))];
        if ours_first {
            g.evs(ours);
            g.ev(enter(opp("snorlax")));
        } else {
            g.ev(enter(opp("snorlax")));
            g.evs(ours);
        }
        g.ev(turn(2));
        no_anomalies(&g);
        *g.battle()
    };
    let bit = |name: &str| battle::facts::entry_bit(battle::facts::ENTRY.iter().position(|x| x.name == name).unwrap());
    let both = bit("intimidate") | bit("frisk");
    let truth = play(emergency_exit(opp("golisopod")), true);
    assert_eq!(truth.facts.mons[1] & both, both, "Snorlax showed no Intimidate and no Frisk with our Garchomp in");
    let after = play(emergency_exit(opp("golisopod")), false);
    assert_eq!(after.facts.mons[1], truth.facts.mons[1], "the facts of the batch, their switch-in first");
    let eject = Event::Item { who: Some(opp("golisopod")), item: "ejectbutton".into(), what: ItemWhat::Used, of: None };
    assert_eq!(play(eject, false).facts.mons[1], truth.facts.mons[1], "the same with their Eject Button");
}
