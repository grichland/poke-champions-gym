//! One hand-built Battle per feature group, through the builder, with expected values.

mod common;

use battle::*;
use cg_engine::sim::data::*;
use cg_engine::sim::MonSpec;
use common::*;
use obs::layout::*;
use obs::{vocab, DecisionType, Truth};
use players::estimate::{dex_power, estimate};
use players::order::turn_order;
use players::view::{hazard_loss, Fighter, FieldView};

fn sp(id: &str) -> i32 {
    vocab::species(SpeciesId::from_id(id))
}
fn m(id: &str) -> MoveId {
    MoveId::from_id(id).unwrap()
}
fn own_w(slot: u8) -> Who {
    Who { side: Side::Own, slot }
}
fn opp_w(slot: u8) -> Who {
    Who { side: Side::Opp, slot }
}

/// Our garchomp (team index 1) leads against their Rotom-Wash; gholdengo and golisopod are rows 1 and 2;
/// turn 1 has begun.
fn start() -> G {
    let mut g = G::new(gold(), &PREVIEW);
    g.picks([1, 0, 2]);
    g.evs(vec![enter(own("garchomp")), enter(opp("rotomwash")), turn(1)]);
    g
}

fn no_anomalies(g: &G) {
    assert!(g.b.anomalies.is_empty(), "{:?}", g.b.anomalies);
}

/// The true sets of the preview, Rotom-Wash, Snorlax and Glimmora brought.
fn truth_sets() -> [MonSpec; 6] {
    let mut s = [MonSpec::default(); 6];
    let mk = |sp: &str, it: &str, ab: &str, mv: [&str; 4], nature: &str, evs: [u8; 6]| MonSpec {
        species: SpeciesId::from_id(sp).unwrap(),
        ability: AbilityId::from_id(ab).unwrap(),
        item: ItemId::from_id(it).unwrap(),
        moves: mv.map(m),
        nmoves: 4,
        nature: nature_from_id(nature).unwrap(),
        evs,
        gender: 0,
    };
    s[0] = mk("rotomwash", "leftovers", "levitate", ["hydropump", "voltswitch", "willowisp", "protect"], "bold", [32, 0, 32, 2, 0, 0]);
    s[1] = mk("snorlax", "choicescarf", "thickfat", ["bodyslam", "curse", "rest", "earthquake"], "adamant", [32, 32, 2, 0, 0, 0]);
    s[2] = mk("glimmora", "focussash", "toxicdebris", ["stealthrock", "powergem", "mortalspin", "earthpower"], "timid", [2, 0, 0, 32, 0, 32]);
    for i in 3..6 {
        s[i] = mk(PREVIEW[i], "leftovers", SpeciesId::from_id(PREVIEW[i]).unwrap().data().abilities[0].id(), ["protect", "protect", "protect", "protect"], "serious", [0; 6]);
        s[i].nmoves = 1;
    }
    s
}

#[test]
fn row_order_picks_first() {
    let mut g = start();
    let rows = obs::row_order(g.battle());
    let slots: Vec<Option<u8>> = rows.iter().map(|w| w.map(|w| w.slot)).collect();
    // ours: the picks in pick order; theirs: the active, nothing else seen
    assert_eq!(slots, vec![Some(1), Some(0), Some(2), Some(0), None, None]);
    assert!(rows[..3].iter().all(|w| w.unwrap().side == Side::Own));
    // after a switch to the second pick the rows stay put; only is_active moves
    g.evs(vec![withdraw(own("garchomp")), enter(own("gholdengo")), turn(2)]);
    no_anomalies(&g);
    assert_eq!(obs::row_order(g.battle()), rows);
    let o = g.obs(ReqKind::Turn);
    assert_eq!((row(&o, 0, F3_9), row(&o, 1, F3_9), row(&o, 2, F3_9)), (0.0, 1.0, 0.0));
    // their unseen rows are empty, all zero
    assert!(o.rows[4].iter().chain(o.rows[5].iter()).all(|x| *x == 0.0));
    assert!(o.row_ids[4].iter().chain(o.row_ids[5].iter()).all(|x| *x == 0));
    // with the truth, the brought ones not seen fill them in preview order
    let sets = truth_sets();
    let t = Truth::of(&sets, [0, 1, 2]);
    let rt = obs::row_order_with(g.battle(), Some(&t));
    assert_eq!(rt.map(|w| w.map(|w| w.slot)), [Some(1), Some(0), Some(2), Some(0), Some(1), Some(2)]);
    // the second one seen goes before the unseen
    g.evs(vec![withdraw(opp("rotomwash")), enter(opp("glimmora")), turn(3)]);
    let rt = obs::row_order_with(g.battle(), Some(&t));
    assert_eq!(rt[3..].iter().map(|w| w.unwrap().slot).collect::<Vec<_>>(), vec![2, 0, 1]);
    assert_eq!(obs::row_order(g.battle())[3..].iter().map(|w| w.map(|w| w.slot)).collect::<Vec<_>>(), vec![Some(2), Some(0), None]);
    // before the picks: our rows are empty
    let p = G::new(gold(), &PREVIEW);
    assert!(obs::row_order(p.battle())[..3].iter().all(|w| w.is_none()));
}

/// A later preview fallback: the rows follow the new picks from then on; picks that contradict
/// the log leave them as they were.
#[test]
fn row_order_follows_a_later_picks_fallback() {
    let mut g = start();
    g.picks([1, 4, 3]);
    let slots: Vec<Option<u8>> = obs::row_order(g.battle())[..3].iter().map(|w| w.map(|w| w.slot)).collect();
    assert_eq!(slots, vec![Some(1), Some(4), Some(3)]);
    assert_eq!(g.b.corrections.len(), 1);
    no_anomalies(&g);
    g.picks([0, 1, 3]);
    assert_eq!(obs::row_order(g.battle())[1].map(|w| w.slot), Some(4));
    assert_eq!(g.b.anomalies.len(), 1);
}

/// Every legal switch action 8 + p names the Pokémon in row p.
#[test]
fn switch_actions_name_their_rows() {
    let mut rng = players::Rng::new(5);
    let mut checked = 0;
    for _ in 0..3000 {
        let (b, k) = players::gen::random_battle(&mut rng, false);
        let l = legal(&b, k);
        let rows = obs::row_order(&b);
        let mut o = Box::new(obs::ObsBuffers::default());
        obs::observe(&b, k, &mut o);
        for p in 0..3 {
            if !l.mask[8 + p] {
                continue;
            }
            let Some(Order::Switch { mon }) = order_for(&b, &l, 8 + p) else { panic!("switch {} has no order", p) };
            let w = rows[p].expect("legal switch to an empty row");
            let m = b.mon(w);
            assert_eq!(Some(mon.as_str()), m.species.map(|s| s.id()), "action {} vs row {}", 8 + p, p);
            assert_eq!(o.row_ids[p][F1_3], obs::vocab::species(m.form.or(m.species)));
            checked += 1;
        }
    }
    assert!(checked > 1000, "{}", checked);
}

#[test]
fn identity_and_build() {
    let mut g = start();
    no_anomalies(&g);
    let o = g.obs(ReqKind::Turn);
    // our garchomp
    assert_eq!(o.row_ids[0][F1_3], sp("garchomp"));
    assert_eq!(row(&o, 0, F1_1 + Type::Dragon as usize), 1.0);
    assert_eq!(row(&o, 0, F1_1 + Type::Ground as usize), 1.0);
    assert_eq!(o.rows[0][F1_1..F1_1 + 18].iter().sum::<f32>(), 2.0);
    assert!(close(row(&o, 0, F1_2_1), 108.0 / 255.0) && close(row(&o, 0, F1_2_6), 102.0 / 255.0));
    assert_eq!((row(&o, 0, F2_2), row(&o, 0, F2_5)), (0.0, 1.0));
    let st = stats_of("garchomp", "jolly", [2, 32, 0, 0, 0, 32]);
    for i in 0..6 {
        assert!(close(row(&o, 0, F2_4_1 + i), st[i] as f32 / 400.0));
    }
    assert_eq!(o.row_ids[0][F2_6], ItemId::from_id("garchompitez").unwrap().0 as i32 + 1);
    assert_eq!(o.row_ids[0][F2_7], AbilityId::from_id("roughskin").unwrap().0 as i32);
    // golisopod holds nothing: gone, id "none"
    assert_eq!(o.row_ids[2][F1_3], sp("golisopod"));
    assert_eq!(row(&o, 2, F2_2), 1.0);
    assert_eq!(o.row_ids[2][F2_6], vocab::ITEM_NONE);
    // their rotom: nothing revealed, stats unknown
    assert_eq!(o.row_ids[3][F1_3], sp("rotomwash"));
    assert_eq!(row(&o, 3, F1_1 + Type::Electric as usize) + row(&o, 3, F1_1 + Type::Water as usize), 2.0);
    assert_eq!((row(&o, 3, F2_2), row(&o, 3, F2_5)), (0.0, 0.0));
    assert!(o.rows[3][F2_4_1..F2_4_1 + 6].iter().all(|x| *x == -1.0));
    assert_eq!((o.row_ids[3][F2_6], o.row_ids[3][F2_7]), (vocab::ITEM_UNKNOWN, 0));
    assert_eq!(row(&o, 3, F3_1), 1.0);
    // the opponent's preview, in preview order, and who has been seen
    assert_eq!(o.opp_preview, PREVIEW.map(sp));
    assert_eq!(o.opp_preview_seen, [1, 0, 0, 0, 0, 0]);

    // item and ability shown, then the item knocked off
    g.ev(Event::Item { who: Some(opp("rotomwash")), item: "leftovers".into(), what: ItemWhat::Activated, of: None });
    g.ev(Event::Ability { who: opp("rotomwash"), ability: "levitate".into() });
    let o = g.obs(ReqKind::Turn);
    assert_eq!(o.row_ids[3][F2_6], ItemId::from_id("leftovers").unwrap().0 as i32 + 1);
    assert_eq!(o.row_ids[3][F2_7], AbilityId::from_id("levitate").unwrap().0 as i32);
    g.ev(Event::Item { who: Some(opp("rotomwash")), item: "leftovers".into(), what: ItemWhat::Removed, of: None });
    let o = g.obs(ReqKind::Turn);
    assert_eq!((row(&o, 3, F2_2), o.row_ids[3][F2_6]), (1.0, vocab::ITEM_NONE));
    no_anomalies(&g);

    // with the truth: their stats are the set's
    let sets = truth_sets();
    let t = Truth::of(&sets, [0, 1, 2]);
    let mut o = Box::new(obs::ObsBuffers::default());
    obs::observe_oracle(g.battle(), &t, ReqKind::Turn, &mut o);
    let st = obs::set_stats(&sets[0], sets[0].species);
    for i in 0..6 {
        assert!(close(row(&o, 3, F2_4_1 + i), st[i] as f32 / 400.0));
    }
    assert_eq!((o.row_ids[4][F1_3], o.row_ids[5][F1_3]), (sp("snorlax"), sp("glimmora")));
    assert_eq!(o.row_ids[4][F2_6], ItemId::from_id("choicescarf").unwrap().0 as i32 + 1);
    assert_eq!(o.opp_preview_seen, [1, 0, 0, 0, 0, 0]);
}

#[test]
fn condition() {
    let mut g = start();
    let hp = stats_of("garchomp", "jolly", [2, 32, 0, 0, 0, 32])[0];
    g.evs(vec![
        mv(own("garchomp"), "protect"),
        mv(opp("rotomwash"), "hydropump"),
        Event::Protect { who: own("garchomp") },
        boost(own("garchomp"), "atk", 2),
        boost(opp("rotomwash"), "spe", -1),
        boost(opp("rotomwash"), "accuracy", 1),
        Event::Status { who: opp("rotomwash"), status: "tox".into(), effect: None },
        vol(opp("rotomwash"), "taunt", None),
        vol(opp("rotomwash"), "whirlpool", None),
        vol(own("garchomp"), "perishsong", Some(Detail::Num(2))),
        hp_own("garchomp", hp, hp / 2),
        turn(2),
        mv(own("garchomp"), "protect"),
        turn(3),
    ]);
    no_anomalies(&g);
    let o = g.obs(ReqKind::Turn);
    assert!(close(row(&o, 0, F3_1), (hp / 2) as f32 / hp as f32));
    assert!(close(row(&o, 0, F3_4_1), 0.5));
    assert!(close(row(&o, 3, F3_4_5), (2.0f32 / 3.0).log2() / 2.0));
    assert!(close(row(&o, 3, F3_4_6), (4.0f32 / 3.0).log2() / 2.0));
    assert_eq!(row(&o, 3, F3_2 + 5), 1.0);
    assert!(close(row(&o, 3, F3_3), 2.0 / 5.0));
    let v = |r: usize, name: &str| row(&o, r, F3_5 + obs::vols::VOLS.iter().position(|(n, _)| *n == name).unwrap());
    assert_eq!((v(3, "taunt"), v(3, "partiallytrapped"), v(3, "whirlpool"), v(3, "bind")), (1.0, 1.0, 1.0, 0.0));
    assert_eq!((v(0, "perish2"), v(0, "perish3")), (1.0, 0.0));
    assert_eq!(o.rows[0][F3_5..F3_5 + F3_5_LEN].iter().sum::<f32>(), 1.0);
    // two protects in a row, on the field since the start, has moved
    assert!(close(row(&o, 0, F3_7), 2.0 / 3.0));
    assert!(close(row(&o, 0, F3_8), 0.3));
    assert_eq!((row(&o, 0, F3_9), row(&o, 1, F3_9), row(&o, 0, F3_6_1)), (1.0, 0.0, 0.0));
    // bench rows carry no boosts or volatiles
    assert!(o.rows[1][F3_4_1..F3_6_1].iter().all(|x| *x == 0.0));

    // sleep counter, Mega Evolution
    g.evs(vec![
        Event::MegaStone { who: own("garchomp"), stone: "garchompitez".into() },
        Event::Mega { who: own("garchomp"), form: None },
        Event::Status { who: opp("rotomwash"), status: "slp".into(), effect: None },
        Event::Cant { who: Some(opp("rotomwash")), reason: "slp".into() },
        turn(4),
        Event::Cant { who: Some(opp("rotomwash")), reason: "slp".into() },
    ]);
    no_anomalies(&g);
    let o = g.obs(ReqKind::Turn);
    assert!(close(row(&o, 3, F3_3), 0.4));
    assert_eq!((row(&o, 0, F3_11), o.row_ids[0][F1_3]), (1.0, sp("garchompmegaz")));
    let mz = SpeciesId::from_id("garchompmegaz").unwrap().data();
    assert!(close(row(&o, 0, F1_2_6), mz.base_stats[5] as f32 / 255.0));
    assert_eq!(o.rows[0][F1_1..F1_1 + 18].iter().sum::<f32>(), 1.0);
}

/// Our own Illusion user is known to be disguised until its `-end illusion` row; the opponent's never shows.
#[test]
fn illusion_bit_on_our_rows() {
    let mut team = gold();
    team[5] = set("zoroark", Some("focussash"), "illusion", ["nightdaze", "flamethrower", "sludgebomb", "uturn"]);
    let mut g = G::new(team, &PREVIEW);
    g.picks([5, 0, 1]);
    g.evs(vec![enter(own("zoroark")), enter(opp("rotomwash")), turn(1)]);
    no_anomalies(&g);
    let bit = F3_5 + obs::vols::VOLS.iter().position(|(n, _)| *n == "illusion").unwrap();
    assert_eq!(row(&g.obs(ReqKind::Turn), 0, bit), 1.0);
    g.ev(Event::VolatileEnd { who: own("zoroark"), effect: "illusion".into() });
    assert_eq!(row(&g.obs(ReqKind::Turn), 0, bit), 0.0);
    // the last one standing has nobody to look like
    let mut team = gold();
    team[5] = set("zoroark", Some("focussash"), "illusion", ["nightdaze", "flamethrower", "sludgebomb", "uturn"]);
    let mut g = G::new(team, &PREVIEW);
    g.picks([0, 5, 1]);
    g.evs(vec![enter(own("gholdengo")), enter(opp("rotomwash")), turn(1)]);
    g.evs(vec![Event::Faint { who: own("gholdengo") }, enter(own("zoroark")), turn(2)]);
    assert_eq!(row(&g.obs(ReqKind::Turn), 1, bit), 1.0);
}

#[test]
fn first_turn_out_and_preparing() {
    let mut g = start();
    let o = g.obs(ReqKind::Turn);
    assert_eq!((row(&o, 0, F3_6_1), row(&o, 3, F3_6_1)), (1.0, 1.0));
    g.evs(vec![Event::Prepare { who: opp("rotomwash"), mv: Some("solarbeam".into()) }, turn(2)]);
    let o = g.obs(ReqKind::Turn);
    assert_eq!((row(&o, 3, F3_6_2), row(&o, 3, F3_6_3)), (1.0, 0.0));
    g.evs(vec![mv(opp("rotomwash"), "solarbeam"), mv(own("garchomp"), "gigaimpact"), turn(3)]);
    let o = g.obs(ReqKind::Turn);
    assert_eq!((row(&o, 3, F3_6_2), row(&o, 0, F3_6_3)), (0.0, 1.0));
}

#[test]
fn knowledge_and_evidence() {
    let mut g = start();
    g.evs(vec![
        mv(own("garchomp"), "earthquake"),
        hp_opp("rotomwash", 100.0, 40.0),
        mv(opp("rotomwash"), "hydropump"),
        turn(2),
        withdraw(opp("rotomwash")),
        enter(opp("snorlax")),
        mv(own("garchomp"), "earthquake"),
        hp_opp("snorlax", 100.0, 70.0),
        turn(3),
        withdraw(opp("snorlax")),
        enter(opp("rotomwash")),
        turn(4),
        withdraw(opp("rotomwash")),
        enter(opp("glimmora")),
        turn(5),
    ]);
    no_anomalies(&g);
    let o = g.obs(ReqKind::Turn);
    let rows = obs::row_order(g.battle());
    assert_eq!(rows[3].unwrap().slot, 2);
    assert_eq!((rows[4].unwrap().slot, rows[5].unwrap().slot), (0, 1));
    assert_eq!((row(&o, 4, F4_4), row(&o, 3, F4_4), row(&o, 0, F4_4)), (1.0, 0.0, 1.0));
    assert!(close(row(&o, 4, F6_1), 0.6) && close(row(&o, 5, F6_1), 0.3));
    // turn 1: we moved first, they second
    assert!(close(row(&o, 0, F6_2_1), 0.2) && close(row(&o, 0, F6_2_2), 0.0));
    assert!(close(row(&o, 4, F6_2_2), 0.2));
    assert_eq!(o.opp_preview_seen, [1, 1, 1, 0, 0, 0]);
}

#[test]
fn move_facts_and_state() {
    let mut g = start();
    g.evs(vec![mv(own("garchomp"), "earthquake"), mv(opp("rotomwash"), "hydropump"), turn(2), mv(own("garchomp"), "dragonclaw")]);
    g.ev(vol(own("garchomp"), "encore", None));
    g.ev(mv(opp("rotomwash"), "disable"));
    g.ev(vol(own("garchomp"), "disable", Some(Detail::Id("earthquake".into()))));
    g.ev(vol(opp("rotomwash"), "taunt", None));
    g.ev(turn(3));
    no_anomalies(&g);
    let o = g.obs(ReqKind::Turn);
    // earthquake: ground, physical, 100 power at one hit
    assert_eq!((slot(&o, 0, 0, F7_14 + Type::Ground as usize), slot(&o, 0, 0, F7_2)), (1.0, 1.0));
    assert_eq!(o.rows[0][MOVE_BASE + F7_14..MOVE_BASE + F7_14 + 18].iter().sum::<f32>(), 1.0);
    assert!(close(slot(&o, 0, 0, F7_15_1), 100.0 / 150.0) && close(slot(&o, 0, 0, F7_15_2), 100.0 / 150.0));
    assert!(close(slot(&o, 0, 0, F7_17), 7.0 / 14.0));
    // against their rotom: its ability and item are unknown, so chance to hit and effectiveness too
    assert_eq!((slot(&o, 0, 0, F7_16), slot(&o, 0, 0, F7_18)), (-1.0, -1.0));
    let eq = m("earthquake").data();
    assert!(close(slot(&o, 0, 0, F7_7), (eq.max_pp - 1) as f32 / eq.max_pp as f32));
    assert_eq!((slot(&o, 0, 0, F7_8_1), slot(&o, 0, 1, F7_8_1)), (1.0, 0.0));
    assert_eq!((slot(&o, 0, 1, F7_8_2), slot(&o, 0, 0, F7_8_2)), (1.0, 0.0));
    // swords dance: status, setup, no damage; protect: priority 4
    assert_eq!((slot(&o, 0, 2, F7_2 + 2), slot(&o, 0, 2, F7_6_2)), (1.0, 1.0));
    assert_eq!((slot(&o, 0, 2, F7_18), slot(&o, 0, 2, F7_19_1), slot(&o, 0, 2, F7_20_2)), (0.0, 0.0, 0.0));
    assert!(close(slot(&o, 0, 3, F7_17), 11.0 / 14.0));
    assert_eq!(o.row_ids[0][F7_13..F7_13 + 4], [m("earthquake").0 as i32, m("dragonclaw").0 as i32, m("swordsdance").0 as i32, m("protect").0 as i32]);
    // golisopod's U-turn pivots; gholdengo's Recover heals
    assert_eq!(slot(&o, 2, 0, F7_6_1), 1.0);
    assert_eq!(slot(&o, 1, 3, F7_6_3), 1.0);
    assert_eq!((slot(&o, 1, 0, F7_8_1), slot(&o, 1, 0, F7_8_2)), (0.0, 0.0));
    // theirs: two moves revealed in order of use; type and priority unknown while their ability is
    assert_eq!(o.row_ids[3][F7_13..F7_13 + 4], [m("hydropump").0 as i32, m("disable").0 as i32, 0, 0]);
    assert!(o.rows[3][MOVE_BASE + F7_14..MOVE_BASE + F7_14 + 18].iter().all(|x| *x == -1.0));
    assert_eq!((slot(&o, 3, 0, F7_17), slot(&o, 3, 0, F7_2 + 1)), (-1.0, 1.0));
    let hp = m("hydropump").data();
    assert!(close(slot(&o, 3, 0, F7_7), (hp.max_pp - 1) as f32 / hp.max_pp as f32));
    assert!(o.rows[3][MOVE_BASE + 2 * MOVE_STRIDE..MOVE_BASE + 4 * MOVE_STRIDE].iter().all(|x| *x == 0.0));
    // timers: Encore and Taunt began on turn 2
    assert!(close(row(&o, 0, F9_1_1), 1.0 / 3.0) && close(row(&o, 0, F9_1_2), 0.0));
    assert!(close(row(&o, 3, F9_1_2), 1.0 / 3.0));
    // their ability shown: types and priorities known
    g.ev(Event::Ability { who: opp("rotomwash"), ability: "levitate".into() });
    let o = g.obs(ReqKind::Turn);
    assert_eq!(slot(&o, 3, 0, F7_14 + Type::Water as usize), 1.0);
    assert!(close(slot(&o, 3, 0, F7_17), 0.5));
    // their Encore shown: locked on their active too
    let mut g2 = start();
    g2.evs(vec![mv(opp("rotomwash"), "hydropump"), turn(2)]);
    g2.ev(vol(opp("rotomwash"), "encore", None));
    let o = g2.obs(ReqKind::Turn);
    assert_eq!(slot(&o, 3, 0, F7_8_2), 1.0);
}

#[test]
fn choice_lock_shows_as_locked() {
    let mut g = G::new(gold(), &PREVIEW);
    g.picks([0, 1, 3]);
    g.evs(vec![enter(own("gholdengo")), enter(opp("rotomwash")), turn(1), mv(own("gholdengo"), "makeitrain"), turn(2)]);
    no_anomalies(&g);
    let o = g.obs(ReqKind::Turn);
    assert_eq!((slot(&o, 0, 0, F7_8_2), slot(&o, 0, 1, F7_8_2)), (1.0, 0.0));
}

#[test]
fn power_at_fewest_and_most_hits() {
    assert_eq!(dex_power(m("bulletseed")), (50.0, 125.0));
    assert_eq!(dex_power(m("tripleaxel")), (20.0, 120.0));
    assert_eq!(dex_power(m("earthquake")), (100.0, 100.0));
    let mut team = gold();
    team[0] = set("gholdengo", None, "goodasgold", ["bulletseed", "tailslap", "tripleaxel", "protect"]);
    let mut g = G::new(team, &PREVIEW);
    g.picks([0, 1, 2]);
    g.evs(vec![enter(own("gholdengo")), enter(opp("rotomwash")), turn(1)]);
    let o = g.obs(ReqKind::Turn);
    assert!(close(slot(&o, 0, 0, F7_15_1), 50.0 / 150.0) && close(slot(&o, 0, 0, F7_15_2), 125.0 / 150.0));
    assert!(close(slot(&o, 0, 2, F7_15_2), 120.0 / 150.0));
}

/// Damage, matchup, turn order and switch-in cost: -1 in the player's fill, the calculator's values with
/// the truth.
#[test]
fn damage_speed_and_order() {
    let mut g = start();
    g.evs(vec![mv(opp("rotomwash"), "hydropump"), mv(opp("rotomwash"), "voltswitch"), side_start(Side::Own, "stealthrock"), side_start(Side::Opp, "stealthrock"), turn(2)]);
    let b = *g.battle();
    let o = g.obs(ReqKind::Turn);
    for s in 0..2 {
        for k in [F7_19_1, F7_19_2, F7_20_1, F7_20_2, F7_20_3, F7_20_4, F7_21_1, F7_21_2, F7_21_3, F7_21_4] {
            assert_eq!(slot(&o, 0, s, k), -1.0);
            assert_eq!(slot(&o, 3, s, k), -1.0);
            assert_eq!(slot(&o, 1, s, k), -1.0);
        }
    }
    for r in [0, 1, 3] {
        for k in [F5_1_1, F5_1_2, F5_5_1, F5_5_2] {
            assert_eq!(row(&o, r, k), -1.0, "row {} col {}", r, k);
        }
    }
    assert_eq!(row(&o, 3, F5_4), -1.0);
    // ours: speed and switch-in cost known
    let field = FieldView::of(&b);
    let ours = Fighter::of(&b, own_w(1), false);
    assert!(close(row(&o, 0, F5_4), players::view::speed(&ours, &field) as f32 / 400.0));
    assert!(close(row(&o, 0, F10_1), hazard_loss(&b, &ours, &field)));
    assert_eq!(row(&o, 0, F10_2), 0.0);
    // theirs: unknown without the truth (it depends on their max HP)
    assert_eq!((row(&o, 3, F10_1), row(&o, 3, F10_2)), (-1.0, -1.0));

    // with the truth
    let sets = truth_sets();
    let t = Truth::of(&sets, [0, 1, 2]);
    let (_, x) = both(&b, ReqKind::Turn, &t);
    let ob = obs::reveal(&b, &t);
    let field = FieldView::of(&ob);
    let ours = Fighter::of(&ob, own_w(1), false);
    let mut theirs = Fighter::of(&ob, opp_w(0), false);
    theirs.stats = obs::set_stats(&sets[0], sets[0].species);
    let foe_hp = 1.0;
    // earthquake into Levitate: nothing; dragon claw: its range
    assert_eq!((slot(&x, 0, 0, F7_18), slot(&x, 0, 0, F7_19_2)), (0.0, 0.0));
    let h = estimate(&field, &ours, m("dragonclaw"), &theirs, Some(&ob));
    assert!(h.min_frac() > 0.0 && h.min_frac() < h.max_frac());
    assert!(close(slot(&x, 0, 1, F7_19_1), h.min_frac().min(2.0)));
    assert!(close(slot(&x, 0, 1, F7_19_2), h.max_frac().min(2.0)));
    assert_eq!(slot(&x, 0, 1, F7_20_2), (h.max_frac() >= foe_hp) as u8 as f32);
    assert_eq!(slot(&x, 0, 1, F7_20_4), (2.0 * h.max_frac() >= foe_hp) as u8 as f32);
    assert!(close(slot(&x, 0, 1, F7_18), h.effectiveness / 4.0));
    assert!(close(slot(&x, 0, 1, F7_16), h.accuracy));
    // incoming on our active: the best of their four moves by min and by max
    let their_moves: Vec<MoveId> = sets[0].moves.to_vec();
    let hits: Vec<_> = their_moves.iter().map(|mv| estimate(&field, &theirs, *mv, &ours, Some(&ob))).collect();
    let lo = hits.iter().map(|h| h.min_frac()).fold(0.0f32, f32::max);
    let hi = hits.iter().map(|h| h.max_frac()).fold(0.0f32, f32::max);
    assert!(close(row(&x, 0, F5_5_1), lo.min(2.0)) && close(row(&x, 0, F5_5_2), hi.min(2.0)));
    assert!(row(&x, 0, F5_5_1) <= row(&x, 0, F5_5_2));
    // a bench row: incoming against it too
    let gh = Fighter::of(&ob, own_w(0), false);
    let hb = their_moves.iter().map(|mv| estimate(&field, &theirs, *mv, &gh, Some(&ob)).max_frac()).fold(0.0f32, f32::max);
    assert!(close(row(&x, 1, F5_5_2), hb.min(2.0)));
    // speeds: garchomp (jolly, 32 points) outspeeds a slow bold rotom
    let (sa, sb) = (players::view::speed(&ours, &field), players::view::speed(&theirs, &field));
    assert!(sa > sb);
    assert_eq!((row(&x, 0, F5_1_1), row(&x, 0, F5_1_2)), (1.0, 0.0));
    assert_eq!((row(&x, 3, F5_1_1), row(&x, 3, F5_1_2)), (0.0, 1.0));
    assert!(close(row(&x, 3, F5_4), sb as f32 / 400.0));
    // turn order against their four moves (Protect +4 among them), plain and with Mega Evolution
    for s in 0..4 {
        let mv = ob.mon(own_w(1)).moves[s].unwrap();
        let plain = turn_order(&field, &ours, None, mv, &theirs, None, &their_moves);
        let mega = Fighter::mega_now(&ob, own_w(1), None, None).expect("garchomp can Mega Evolve");
        let with = turn_order(&field, &ours, Some(&mega), mv, &theirs, None, &their_moves);
        assert_eq!((slot(&x, 0, s, F7_21_1), slot(&x, 0, s, F7_21_2)), (plain.0 as u8 as f32, plain.1 as u8 as f32), "slot {}", s);
        assert_eq!((slot(&x, 0, s, F7_21_3), slot(&x, 0, s, F7_21_4)), (with.0 as u8 as f32, with.1 as u8 as f32), "slot {}", s);
    }
    // protect against their protect: faster, so first; earthquake comes after their protect
    assert_eq!((slot(&x, 0, 3, F7_21_1), slot(&x, 0, 0, F7_21_1), slot(&x, 0, 0, F7_21_2)), (1.0, 0.0, 0.0));
    // their switch-in cost from the true set
    let hl = hazard_loss(&ob, &theirs, &field);
    assert!(close(row(&x, 3, F10_1), hl));
    // Trick Room swaps the speed flags
    g.evs(vec![Event::Field { effect: "trickroom".into(), what: StartEnd::Start }]);
    let (_, x) = both(g.battle(), ReqKind::Turn, &t);
    assert_eq!((row(&x, 0, F5_1_1), row(&x, 0, F5_1_2)), (0.0, 1.0));
}

#[test]
fn decision_block() {
    // a turn
    let mut g = start();
    let o = g.obs(ReqKind::Turn);
    assert_eq!(&o.field[G10_1..G10_1 + 5], &[1.0, 0.0, 0.0, 0.0, 0.0]);
    assert_eq!((o.field[G10_2_1], o.field[G10_2_2], o.field[G10_2_3]), (1.0, 0.0, 0.0));
    // our U-turn moved first: their rotom is yet to act
    g.evs(vec![withdraw(own("garchomp")), enter(own("golisopod")), turn(2), mv(own("golisopod"), "uturn"), hp_opp("rotomwash", 100.0, 80.0)]);
    no_anomalies(&g);
    let d = obs::decision(g.battle(), ReqKind::Replace);
    assert_eq!((d.kind, d.opp_yet_to_act, d.opp_replacing_too, d.passes_on), (DecisionType::Pivot, true, false, false));
    let o = g.obs(ReqKind::Replace);
    assert_eq!(&o.field[G10_1..G10_1 + 5], &[0.0, 1.0, 0.0, 0.0, 0.0]);
    // the opponent does nothing at this step
    assert_eq!(o.opp_prior.iter().sum::<f32>(), 1.0);
    assert_eq!(o.opp_prior[0], 1.0);
    // an Eject Button after their move: a forced exit, they have acted
    let mut g = start();
    g.evs(vec![mv(opp("rotomwash"), "hydropump"), Event::Item { who: Some(own("garchomp")), item: "ejectbutton".into(), what: ItemWhat::Used, of: None }]);
    let d = obs::decision(g.battle(), ReqKind::Replace);
    assert_eq!((d.kind, d.opp_yet_to_act), (DecisionType::ForcedExit, false));
    // both actives fainted: both replace at once
    let mut g = start();
    g.evs(vec![Event::Faint { who: opp("rotomwash") }, Event::Faint { who: own("garchomp") }]);
    let d = obs::decision(g.battle(), ReqKind::Replace);
    assert_eq!((d.kind, d.opp_replacing_too, d.opp_yet_to_act), (DecisionType::Fainted, true, false));
    let o = g.obs(ReqKind::Replace);
    assert_eq!(&o.opp_prior[8..11], &[0.0, 1.0, 1.0]);
    assert_eq!(o.opp_prior[..8].iter().sum::<f32>(), 0.0);
    // Baton Pass with a boost passes it on
    let mut team = gold();
    team[0] = set("gholdengo", Some("leftovers"), "goodasgold", ["batonpass", "nastyplot", "makeitrain", "recover"]);
    let mut g = G::new(team, &PREVIEW);
    g.picks([0, 1, 2]);
    g.evs(vec![enter(own("gholdengo")), enter(opp("rotomwash")), turn(1), mv(own("gholdengo"), "nastyplot"), boost(own("gholdengo"), "spa", 2), turn(2), mv(own("gholdengo"), "batonpass")]);
    no_anomalies(&g);
    let d = obs::decision(g.battle(), ReqKind::Replace);
    assert_eq!((d.kind, d.passes_on), (DecisionType::Pivot, true));
    // Revival Blessing
    let mut team = gold();
    team[3] = set("pawmot", None, "naturalcure", ["revivalblessing", "doubleshock", "closecombat", "protect"]);
    let mut g = G::new(team, &PREVIEW);
    g.picks([1, 3, 0]);
    g.evs(vec![enter(own("garchomp")), enter(opp("rotomwash")), turn(1), Event::Faint { who: own("garchomp") }, turn(2)]);
    g.evs(vec![enter(own("pawmot")), turn(3), mv(own("pawmot"), "revivalblessing")]);
    let d = obs::decision(g.battle(), ReqKind::Replace);
    assert_eq!(d.kind, DecisionType::Revival);
}

#[test]
fn opp_prior_entries() {
    let mut g = start();
    g.evs(vec![mv(opp("rotomwash"), "hydropump"), turn(2)]);
    let mut p = [0f32; obs::OPP_ACTIONS];
    obs::opp_prior(g.battle(), ReqKind::Turn, &mut p);
    // the revealed move, every empty slot (a move not shown yet may be any of them); no Mega for rotom;
    // their active's row 0, two unseen rows 1
    assert_eq!(p, [1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0]);
    // with the truth: exact
    let sets = truth_sets();
    let t = Truth::of(&sets, [0, 1, 2]);
    obs::opp_prior_oracle(g.battle(), &t, ReqKind::Turn, &mut p);
    assert_eq!(p, [1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0]);
    let (_, x) = both(g.battle(), ReqKind::Turn, &t);
    assert_eq!(x.opp_prior, p);
    // locked into Outrage: its slot is live, and the lock (which can end unseen) removes nothing
    let mut g = G::new(gold(), &PREVIEW);
    g.picks([1, 0, 2]);
    g.evs(vec![enter(own("garchomp")), enter(opp("dragonite")), turn(1), mv(opp("dragonite"), "earthquake"), mv(opp("dragonite"), "outrage"), turn(2)]);
    obs::opp_prior(g.battle(), ReqKind::Turn, &mut p);
    if matches!(g.battle().sides[1].active.lock, Lock::Locked { .. }) {
        assert_eq!((p[0], p[1]), (1.0, 1.0));
    }
    // our replacement alone: entry 0
    let mut g = start();
    g.ev(Event::Faint { who: own("garchomp") });
    obs::opp_prior(g.battle(), ReqKind::Replace, &mut p);
    assert_eq!(p.iter().sum::<f32>(), 1.0);
    assert_eq!(p[0], 1.0);
}

/// Reg M-D: a shown Assault Vest rules out the opponent's status moves; an unknown item does not.
#[test]
fn opp_prior_assault_vest() {
    let mut g = start();
    g.evs(vec![mv(opp("rotomwash"), "willowisp"), turn(2), mv(opp("rotomwash"), "hydropump"), turn(3)]);
    let mut p = [0f32; obs::OPP_ACTIONS];
    obs::opp_prior(g.battle(), ReqKind::Turn, &mut p);
    assert_eq!(&p[..4], &[1.0, 1.0, 1.0, 1.0]);
    g.ev(Event::Item { who: Some(opp("rotomwash")), item: "assaultvest".into(), what: ItemWhat::Activated, of: None });
    obs::opp_prior(g.battle(), ReqKind::Turn, &mut p);
    // Will-O-Wisp is out; the empty slots may hold an attack
    assert_eq!(&p[..4], &[0.0, 1.0, 1.0, 1.0]);
    // a lock the Battle believes in on a status move does not bring it back under a shown Vest
    let mut h = G::new(gold(), &PREVIEW);
    h.picks([1, 0, 2]);
    h.evs(vec![enter(own("garchomp")), enter(opp("rotomwash")), turn(1), mv(opp("rotomwash"), "hydropump"), mv(opp("rotomwash"), "willowisp")]);
    h.evs(vec![mv(opp("rotomwash"), "voltswitch"), mv(opp("rotomwash"), "protect"), turn(2)]);
    h.ev(Event::Item { who: Some(opp("rotomwash")), item: "assaultvest".into(), what: ItemWhat::Activated, of: None });
    h.b.battle.sides[1].active.lock = Lock::Locked { mv: m("willowisp"), uses: 1, last: 1 };
    obs::opp_prior(h.battle(), ReqKind::Turn, &mut p);
    let wisp = h.battle().mon(opp_w(0)).moves.iter().position(|x| *x == Some(m("willowisp"))).unwrap();
    assert_eq!(wisp, 1);
    assert_eq!(&p[..4], &[1.0, 0.0, 1.0, 0.0]);
    // Magic Room suppresses the Vest
    g.ev(Event::Field { effect: "magicroom".into(), what: StartEnd::Start });
    obs::opp_prior(g.battle(), ReqKind::Turn, &mut p);
    assert_eq!(&p[..4], &[1.0, 1.0, 1.0, 1.0]);
}

/// Reg M-D revives three volatile bits: Magma Storm's and Thunder Cage's partial traps and Slow Start.
#[test]
fn reg_md_volatile_bits() {
    let mut team = gold();
    team[5] = set("regigigas", Some("leftovers"), "slowstart", ["bodyslam", "protect", "substitute", "earthquake"]);
    let mut g = G::new(team, &PREVIEW);
    g.picks([5, 0, 1]);
    g.evs(vec![enter(own("regigigas")), Event::Ability { who: own("regigigas"), ability: "slowstart".into() }, enter(opp("rotomwash")), turn(1)]);
    g.evs(vec![vol(own("regigigas"), "magmastorm", None), vol(opp("rotomwash"), "thundercage", None)]);
    no_anomalies(&g);
    let o = g.obs(ReqKind::Turn);
    let v = |o: &obs::ObsBuffers, r: usize, name: &str| row(o, r, F3_5 + obs::vols::VOLS.iter().position(|(n, _)| *n == name).unwrap());
    assert_eq!((v(&o, 0, "slowstart"), v(&o, 0, "partiallytrapped"), v(&o, 0, "magmastorm"), v(&o, 0, "thundercage")), (1.0, 1.0, 1.0, 0.0));
    assert_eq!((v(&o, 3, "slowstart"), v(&o, 3, "partiallytrapped"), v(&o, 3, "thundercage"), v(&o, 3, "magmastorm")), (0.0, 1.0, 1.0, 0.0));
    // a lead's counter runs out at the end of turn 5
    g.evs(vec![turn(2), turn(3), turn(4), turn(5)]);
    assert_eq!(v(&g.obs(ReqKind::Turn), 0, "slowstart"), 1.0);
    g.ev(turn(6));
    assert_eq!(v(&g.obs(ReqKind::Turn), 0, "slowstart"), 0.0);
}

/// A lead whose entry is written under turn 1's heading (the training environment's and the live
/// game's order) counts from before turn 1: Slow Start's bit and its halved speed end with turn 5, as
/// for a lead entered before it.
#[test]
fn slow_start_lead_written_under_turn_one() {
    let bit = F3_5 + obs::vols::VOLS.iter().position(|(n, _)| *n == "slowstart").unwrap();
    let mut team = gold();
    team[5] = set("regigigas", Some("leftovers"), "slowstart", ["bodyslam", "protect", "substitute", "earthquake"]);
    for written_after in [false, true] {
        let mut g = G::new(team.clone(), &PREVIEW);
        g.picks([5, 0, 1]);
        let entry = vec![enter(own("regigigas")), Event::Ability { who: own("regigigas"), ability: "slowstart".into() }, enter(opp("rotomwash"))];
        if written_after {
            g.ev(turn(1));
            g.evs(entry);
        } else {
            g.evs(entry);
            g.ev(turn(1));
        }
        let speed1 = row(&g.obs(ReqKind::Turn), 0, F5_4);
        assert_eq!(row(&g.obs(ReqKind::Turn), 0, bit), 1.0);
        g.evs(vec![turn(2), turn(3), turn(4), turn(5)]);
        let o = g.obs(ReqKind::Turn);
        assert_eq!((row(&o, 0, bit), row(&o, 0, F5_4)), (1.0, speed1), "turn 5, written after {}", written_after);
        g.ev(turn(6));
        let o = g.obs(ReqKind::Turn);
        assert_eq!(row(&o, 0, bit), 0.0, "turn 6, written after {}", written_after);
        assert!(row(&o, 0, F5_4) > 1.9 * speed1, "speed whole again on turn 6: {} vs {}", row(&o, 0, F5_4), speed1);
        no_anomalies(&g);
    }
    // a lead given Slow Start on turn 1 (Skill Swap): halved to the end of turn 5
    let mut g = G::new(gold(), &PREVIEW);
    g.picks([0, 1, 2]);
    g.evs(vec![turn(1), enter(own("garchomp")), enter(opp("rotomwash"))]);
    g.ev(Event::AbilityChange { who: own("garchomp"), from: "roughskin".into(), to: "slowstart".into() });
    g.evs(vec![turn(2), turn(3), turn(4), turn(5)]);
    assert_eq!(row(&g.obs(ReqKind::Turn), 0, bit), 1.0);
    g.ev(turn(6));
    assert_eq!(row(&g.obs(ReqKind::Turn), 0, bit), 0.0);
}

/// Champions Last Resort in `opp_prior`: out while a revealed move of theirs has not been used since it
/// entered; unrevealed slots block nothing.
#[test]
fn opp_prior_last_resort() {
    let mut g = start();
    g.evs(vec![mv(opp("rotomwash"), "hydropump"), turn(2), mv(opp("rotomwash"), "lastresort"), turn(3)]);
    let mut p = [0f32; obs::OPP_ACTIONS];
    obs::opp_prior(g.battle(), ReqKind::Turn, &mut p);
    assert_eq!(&p[..4], &[1.0, 1.0, 1.0, 1.0]);
    g.evs(vec![withdraw(opp("rotomwash")), enter(opp("snorlax")), turn(4), withdraw(opp("snorlax")), enter(opp("rotomwash")), turn(5)]);
    obs::opp_prior(g.battle(), ReqKind::Turn, &mut p);
    assert_eq!(&p[..4], &[1.0, 0.0, 1.0, 1.0]);
    g.evs(vec![mv(opp("rotomwash"), "hydropump"), turn(6)]);
    obs::opp_prior(g.battle(), ReqKind::Turn, &mut p);
    assert_eq!(&p[..4], &[1.0, 1.0, 1.0, 1.0]);
}

/// Slow Start's bit: from a mid-battle switch-in or replacement, restarted by a change of ability on the
/// field, off under Gastro Acid, and the same in both fills (read from the Battle as shown).
#[test]
fn slow_start_bit_counts_and_fills_agree() {
    let bit = F3_5 + obs::vols::VOLS.iter().position(|(n, _)| *n == "slowstart").unwrap();
    let mut team = gold();
    team[5] = set("regigigas", Some("leftovers"), "slowstart", ["bodyslam", "protect", "substitute", "earthquake"]);
    // switched in during turn 2: halved to the end of turn 7
    let mut g = G::new(team.clone(), &PREVIEW);
    g.picks([1, 5, 0]);
    g.evs(vec![enter(own("garchomp")), enter(opp("rotomwash")), turn(1), turn(2)]);
    g.evs(vec![withdraw(own("garchomp")), enter(own("regigigas")), Event::Ability { who: own("regigigas"), ability: "slowstart".into() }]);
    for k in 3..=7 {
        g.ev(turn(k));
        assert_eq!(row(&g.obs(ReqKind::Turn), 0, bit), 0.0, "bench row");
        assert_eq!(row(&g.obs(ReqKind::Turn), 1, bit), 1.0, "turn {}", k);
    }
    g.ev(turn(8));
    assert_eq!(row(&g.obs(ReqKind::Turn), 1, bit), 0.0);
    no_anomalies(&g);
    // a replacement after a faint in turn 2: the same count
    let mut g = G::new(team.clone(), &PREVIEW);
    g.picks([1, 5, 0]);
    g.evs(vec![enter(own("garchomp")), enter(opp("rotomwash")), turn(1), turn(2), Event::Faint { who: own("garchomp") }]);
    g.evs(vec![enter(own("regigigas")), Event::Ability { who: own("regigigas"), ability: "slowstart".into() }, turn(3)]);
    g.evs(vec![turn(4), turn(5), turn(6), turn(7)]);
    assert_eq!(row(&g.obs(ReqKind::Turn), 1, bit), 1.0);
    g.ev(turn(8));
    assert_eq!(row(&g.obs(ReqKind::Turn), 1, bit), 0.0);
    no_anomalies(&g);
    // Slow Start gained on the field in turn 3 (Skill Swap): halved to the end of turn 7, not 5; Gastro Acid
    // stops it
    let mut g = start();
    g.evs(vec![turn(2), turn(3), Event::AbilityChange { who: own("garchomp"), from: "roughskin".into(), to: "slowstart".into() }]);
    g.evs(vec![turn(4), turn(5), turn(6), turn(7)]);
    assert_eq!(row(&g.obs(ReqKind::Turn), 0, bit), 1.0);
    g.ev(vol(own("garchomp"), "gastroacid", None));
    assert_eq!(row(&g.obs(ReqKind::Turn), 0, bit), 0.0);
    // their Regigigas, its ability not shown: 0 in both fills; once its entry row shows it, 1 in both
    let mut sets = truth_sets();
    sets[0].species = SpeciesId::from_id("regigigas").unwrap();
    sets[0].ability = AbilityId::from_id("slowstart").unwrap();
    let mut pv = PREVIEW;
    pv[0] = "regigigas";
    let t = Truth::of(&sets, [0, 1, 2]);
    let mut g = G::new(gold(), &pv);
    g.picks([1, 0, 2]);
    g.evs(vec![enter(own("garchomp")), enter(opp("regigigas")), turn(1)]);
    let (p, x) = both(g.battle(), ReqKind::Turn, &t);
    assert_eq!((row(&p, 3, bit), row(&x, 3, bit)), (0.0, 0.0));
    g.ev(Event::Ability { who: opp("regigigas"), ability: "slowstart".into() });
    let (p, x) = both(g.battle(), ReqKind::Turn, &t);
    assert_eq!((row(&p, 3, bit), row(&x, 3, bit)), (1.0, 1.0));
}

#[test]
fn field_block() {
    let mut g = start();
    g.evs(vec![
        Event::Weather { weather: "sunnyday".into(), what: StartEnd::Start },
        side_start(Side::Own, "reflect"),
        mv(own("garchomp"), "protect"),
        mv(opp("rotomwash"), "futuresight"),
        side_start(Side::Opp, "spikes"),
        side_start(Side::Opp, "spikes"),
        turn(2),
        Event::Field { effect: "grassyterrain".into(), what: StartEnd::Start },
        Event::Field { effect: "trickroom".into(), what: StartEnd::Start },
        side_start(Side::Opp, "stealthrock"),
        side_start(Side::Own, "tailwind"),
        mv(own("garchomp"), "swordsdance"),
        mv(opp("rotomwash"), "wish"),
        turn(3),
    ]);
    let o = g.obs(ReqKind::Turn);
    let f = &o.field;
    assert!(close(f[G1_1], 0.1));
    assert_eq!((f[G10_1], f[G1_2_2]), (1.0, 0.0));
    assert_eq!((f[G1_4_1], f[G1_4_2]), (1.0, 1.0));
    assert_eq!((f[G2_1], f[G2_1 + 1], f[G2_2]), (1.0, 0.0, 0.0));
    assert!(close(f[G9_1], 2.0 / 8.0));
    assert_eq!(f[G2_4 + 1], 1.0);
    assert!(close(f[G2_5], 1.0 / 8.0));
    assert_eq!((f[G2_6_1], f[G2_6_2]), (1.0, 0.0));
    assert!(close(f[G2_7], 0.2));
    assert_eq!((f[G3_1_1], f[G3_1_4], f[G3_1_7]), (1.0, 1.0, 0.0));
    assert!(close(f[G3_2_1], 2.0 / 8.0) && close(f[G3_2_4], 1.0 / 4.0));
    assert!(close(f[G3_3_8], 2.0 / 3.0));
    assert_eq!((f[G3_3_7], f[G3_1_7]), (1.0, 0.0));
    // tendencies over two turns: ours protect + setup, theirs two attacks
    assert!(close(f[G6_1_2], 0.5) && close(f[G6_1_3], 0.5) && close(f[G6_1_4], 0.0));
    assert!(close(f[G6_2_4], 0.5) && close(f[G6_2_1], 0.0));
    // their Wish (turn 2) heals them this turn; their Future Sight (turn 1) lands on us at its end
    assert_eq!((f[G9_3_1], f[G9_2_1]), (1.0, 0.0));
    assert!(close(f[G9_2_2], 0.5) && close(f[G9_3_2], 0.0));
    g.evs(vec![Event::Cause { effect: "wish".into(), who: Some(opp("rotomwash")), of: None }, turn(4)]);
    let o = g.obs(ReqKind::Turn);
    assert_eq!((o.field[G9_3_1], o.field[G9_2_2]), (0.0, 0.0));
    no_anomalies(&g);

    // a faint and a replace request
    g.evs(vec![Event::Faint { who: own("garchomp") }]);
    let o = g.obs(ReqKind::Replace);
    assert_eq!(&o.field[G10_1..G10_1 + 5], &[0.0, 0.0, 0.0, 0.0, 1.0]);
    assert!(close(o.field[G1_4_1], 2.0 / 3.0));
    assert_eq!(o.mask, [0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 0, 0, 0]);
    assert_eq!(row(&o, 0, F3_9), 0.0);
}

#[test]
fn trapped_flag() {
    let mut g = start();
    g.ev(vol(own("garchomp"), "whirlpool", None));
    let o = g.obs(ReqKind::Turn);
    assert_eq!(o.field[G1_2_2], 1.0);
    assert_eq!(&o.mask[8..], &[0, 0, 0, 0, 0, 0]);
}

#[test]
fn last_turn_block() {
    let mut g = start();
    let hp = stats_of("garchomp", "jolly", [2, 32, 0, 0, 0, 32])[0];
    g.evs(vec![
        mv(own("garchomp"), "earthquake"),
        hp_opp("rotomwash", 100.0, 40.0),
        mv(opp("rotomwash"), "hydropump"),
        hp_own("garchomp", hp, hp - hp / 4),
        Event::Item { who: Some(opp("rotomwash")), item: "leftovers".into(), what: ItemWhat::Activated, of: None },
        hp_opp("rotomwash", 40.0, 46.0),
        Event::Ability { who: opp("rotomwash"), ability: "levitate".into() },
    ]);
    // before the turn ends: nothing yet in the last-turn block
    let o = g.obs(ReqKind::Turn);
    assert_eq!((o.last[L1_1 + 2], o.last[L1_4 + 2], o.last[L3_2]), (1.0, 1.0, 1.0));
    g.ev(turn(2));
    no_anomalies(&g);
    let o = g.obs(ReqKind::Turn);
    let l = &o.last;
    assert_eq!((l[L1_1], l[L1_4], l[L1_2_2], l[L1_5_2]), (1.0, 1.0, 1.0, 0.0));
    assert!(close(l[L1_6_1], 0.6));
    assert!(close(l[L1_3_1], (hp / 4) as f32 / hp as f32));
    assert_eq!((l[L1_6_3], l[L1_6_4], l[L1_3_3], l[L1_3_4]), (1.0, 1.0, 0.0, 0.0));
    assert_eq!((l[L3_2], l[L1_3_2]), (0.0, 0.0));
    assert_eq!(o.last_ids, [m("earthquake").0 as i32, 0, m("hydropump").0 as i32, 0]);
    // item and ability shown: our chance to hit is known now; their switch-in cost needs their max HP
    assert!(row(&o, 3, F10_1) == -1.0 && slot(&o, 0, 1, F7_16) >= 0.0);
    // a switch, and our faint
    g.evs(vec![withdraw(opp("rotomwash")), enter(opp("snorlax")), mv(own("garchomp"), "earthquake"), Event::Faint { who: own("garchomp") }, turn(3)]);
    let o = g.obs(ReqKind::Replace);
    assert_eq!((o.last[L1_4 + 1], o.last_ids[L2_2_2]), (1.0, sp("snorlax")));
    assert!(close(o.last[L1_3_2], 1.0 / 3.0));
    assert_eq!((o.last[L1_2_2], o.last[L1_5_2]), (0.0, 0.0));
}

#[test]
fn mask_is_the_legal_rule() {
    let mut g = start();
    g.evs(vec![mv(own("garchomp"), "earthquake"), turn(2)]);
    for kind in [ReqKind::Turn, ReqKind::Replace] {
        let o = g.obs(kind);
        let l = legal(g.battle(), kind);
        assert_eq!(o.mask[..11].iter().map(|x| *x == 1).collect::<Vec<_>>(), l.mask.to_vec());
        assert_eq!(&o.mask[11..], &[0, 0, 0]);
    }
}

#[test]
fn learnset_table() {
    let mut t = vec![0u8; vocab::SPECIES_VOCAB * vocab::MOVE_VOCAB];
    obs::learnset_table(&mut t);
    let g = SpeciesId::from_id("garchomp").unwrap();
    assert!(obs::can_learn(g, m("earthquake")));
    assert!(!obs::can_learn(g, m("makeitrain")));
    assert_eq!(t[(g.0 as usize + 1) * vocab::MOVE_VOCAB + m("earthquake").0 as usize], 1);
    assert!(t[..vocab::MOVE_VOCAB].iter().all(|x| *x == 0));
    // a Mega uses its base species' learnset
    let mz = SpeciesId::from_id("garchompmegaz").unwrap();
    assert!(obs::can_learn(mz, m("earthquake")));
    // the sizes follow the tables (425, 526, 180, 320 under Reg M-D)
    assert_eq!((vocab::SPECIES_VOCAB, vocab::MOVE_VOCAB, vocab::ITEM_VOCAB, vocab::ABILITY_VOCAB), (SPECIES.len() + 1, MOVES.len(), ITEMS.len() + 1, ABILITIES.len()));
}
