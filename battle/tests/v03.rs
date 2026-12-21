//! Tests of the event rows and wordings that version 0.3 of the live contract added
//! (contracts/LIVE.md): multi-stat boosts and boost limits, Mega forms without a named form, lost types,
//! item and side-condition rows, switches without a withdraw row, Illusion and forfeits.

mod common;
use battle::*;
use common::*;
use cg_engine::sim::data::*;

/// A `boost` row may name several stats, and a `boost_limit` row sets the named stats to the limit
/// (+6 for `up`).
#[test]
fn multi_stat_boost_and_limit() {
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    t.es(&[
        &mv("opp", "garchomp", "dragondance"),
        r#"{"k":"boost","side":"opp","mon":"garchomp","stats":["atk","spe"],"by":1}"#,
        r#"{"k":"boost","side":"own","mon":"gholdengo","stats":["accuracy","evasion"],"by":-1}"#,
        r#"{"k":"boost_limit","side":"opp","mon":"garchomp","stats":["def","spd"],"dir":"up"}"#,
    ]);
    let b = t.opp_active().boosts;
    assert_eq!((b[0], b[1], b[3], b[4]), (1, 6, 6, 1));
    assert_eq!(t.own_active().boosts[5..], [-1, -1]);
    t.assert_clean();
}

#[test]
fn mega_form_from_stone_above_or_own_set() {
    let mut t = T::new("garchomp", "dragonite");
    t.turn(1);
    // Our Garchomp holds Garchompite Z, so a `mega` row that names no form means Mega Garchomp Z.
    t.e(r#"{"k":"mega","side":"own","mon":"garchomp"}"#);
    assert_eq!(t.own(1).form, SpeciesId::from_id("garchompmegaz"));
    // The opponent's form comes from the `mega_stone` row above the `mega` row.
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    t.es(&[
        r#"{"k":"mega_stone","side":"opp","mon":"garchomp","stone":"garchompite"}"#,
        r#"{"k":"mega","side":"opp","mon":"garchomp"}"#,
    ]);
    assert_eq!(t.opp(0).form, SpeciesId::from_id("garchompmega"));
    assert!(t.bt().side(Side::Opp).mega_used);
    t.assert_clean();
    // With no stone row and two possible Mega forms the form is unknown: this is an anomaly, and the
    // side's Mega Evolution still counts as used.
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    t.e(r#"{"k":"mega","side":"opp","mon":"garchomp"}"#);
    assert!(t.bt().side(Side::Opp).mega_used && t.opp(0).mega);
    assert_eq!(t.b.anomalies.len(), 1);
}

/// A `types` row with `lose` removes one type; the slot becomes typeless.
#[test]
fn types_lost() {
    let mut t = T::new("gholdengo", "rotomwash");
    t.turn(1);
    // Rotom-Wash is Electric/Water: losing Electric (as after Double Shock) leaves Water.
    t.e(r#"{"k":"types","side":"opp","mon":"rotomwash","lose":"electric"}"#);
    assert_eq!(t.bt().types(Who { side: Side::Opp, slot: 3 }), Some([Type::Water, Type::Typeless]));
    t.e(r#"{"k":"types","side":"opp","mon":"rotomwash","lose":"water"}"#);
    assert_eq!(t.bt().types(Who { side: Side::Opp, slot: 3 }), Some([Type::Typeless, Type::Typeless]));
    t.assert_clean();
}

/// Three row shapes are read without an anomaly: the Rest status row, a Sticky Web row that names the
/// Pokemon it acted on, and a gem `item` row that names no Pokemon (it belongs to the last mover).
#[test]
fn rest_row_sticky_web_on_a_mon_gem_without_a_mon() {
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    t.es(&[
        &mv("opp", "garchomp", "rest"),
        r#"{"k":"status","side":"opp","mon":"garchomp","status":"slp","effect":"slept_and_restored"}"#,
        r#"{"k":"side","side":"own","effect":"stickyweb","what":"start"}"#,
    ]);
    assert_eq!(t.opp(0).status, Status::Slp);
    t.turn(2);
    t.es(&[
        r#"{"k":"withdraw","side":"own","mon":"gholdengo"}"#,
        r#"{"k":"enter","side":"own","mon":"garchomp"}"#,
        r#"{"k":"side","side":"own","effect":"stickyweb","what":"acted","mon":"garchomp"}"#,
        &mv("opp", "garchomp", "fakeout"),
        r#"{"k":"item","item":"normalgem","what":"used"}"#,
    ]);
    assert_eq!(t.opp(0).item, ItemState::Gone(ItemId::from_id("normalgem")));
    t.assert_clean();
}

/// Effect ids taken from the game's message wording (`energy_drained`, `lost_some_hp`, `pain_split`,
/// `endured_hit`, `type_power_rose`) are read; `type_power_rose` sets the Charge volatile.
#[test]
fn wording_ids_are_accepted() {
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    t.es(&[
        &mv("opp", "garchomp", "drainpunch"),
        &hp_own("gholdengo", 162, 100),
        r#"{"k":"cause","effect":"energy_drained","side":"opp","mon":"garchomp"}"#,
        &hp_opp("garchomp", 100, 100),
        r#"{"k":"cause","effect":"lost_some_hp","side":"opp","mon":"garchomp"}"#,
        &hp_opp("garchomp", 100, 90),
        r#"{"k":"cause","effect":"pain_split"}"#,
        r#"{"k":"volatile_hit","effect":"endured_hit","side":"opp","mon":"garchomp"}"#,
        r#"{"k":"volatile","side":"opp","mon":"garchomp","effect":"type_power_rose","detail":"electric"}"#,
    ]);
    assert!(t.opp_active().vols.iter().flatten().any(|v| v.cond.id() == "charge"));
    t.assert_clean();
}

/// Red Card and Eject Button switches are read from the item row followed by an enter row.
#[test]
fn red_card_and_eject_button_switches() {
    // Red Card: our attacker is dragged out and the log has no withdraw row.
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    t.es(&[
        &mv("own", "gholdengo", "shadowball"),
        r#"{"k":"item","side":"opp","mon":"garchomp","item":"redcard","what":"used","of":{"side":"own","mon":"gholdengo"}}"#,
        r#"{"k":"enter","side":"own","mon":"garchomp","forced":true}"#,
    ]);
    assert_eq!(t.bt().active(Side::Own), Some(Who { side: Side::Own, slot: 1 }));
    assert!(t.bt().side(Side::Own).now.dragged);
    // Eject Button: the item row followed by an enter row is a switch.
    t.turn(2);
    t.es(&[
        &mv("own", "garchomp", "earthquake"),
        r#"{"k":"item","side":"opp","mon":"garchomp","item":"ejectbutton","what":"used"}"#,
        r#"{"k":"enter","side":"opp","mon":"gengar"}"#,
    ]);
    assert_eq!(t.bt().active(Side::Opp), Some(Who { side: Side::Opp, slot: 1 }));
    t.assert_clean();
}

/// When an Illusion ends, everything recorded under the shown name moves to the real Pokemon.
#[test]
fn illusion_is_re_addressed() {
    // Zoroark-Hisui appears as Garchomp; its rows carry the shown name until the Illusion ends.
    let mut t = T { b: Builder::new(), rec: vec![] };
    let pv = ["garchomp", "zoroarkhisui", "corviknight", "rotomwash", "dragonite", "ditto"];
    let opp_preview = pv.iter().map(|s| Some(s.to_string())).collect();
    t.input(Input::Msg(msg(Body::BattleStart { own_team: team(), opp_preview })));
    t.input(Input::Picks(Picks { picks: vec![0, 1, 2] }));
    t.e(r#"{"k":"enter","side":"own","mon":"gholdengo"}"#);
    t.e(r#"{"k":"enter","side":"opp","mon":"corviknight"}"#);
    t.turn(1);
    t.es(&[
        r#"{"k":"withdraw","side":"opp","mon":"corviknight"}"#,
        r#"{"k":"enter","side":"opp","mon":"garchomp"}"#,
        &mv("opp", "garchomp", "shadowball"),
        &mv("own", "gholdengo", "makeitrain"),
        &hp_opp("garchomp", 100, 40),
        r#"{"k":"volatile_end","side":"opp","mon":"zoroarkhisui","effect":"illusion"}"#,
    ]);
    let zor = t.bt().active(Side::Opp).unwrap();
    assert_eq!(t.bt().mon(zor).species, SpeciesId::from_id("zoroarkhisui"));
    assert_eq!(t.bt().mon(zor).hp, 40.0);
    assert_eq!(t.bt().mon(zor).moves[0], MoveId::from_id("shadowball"));
    // The Garchomp that was shown never entered.
    assert!(!t.opp(0).seen && t.opp(0).hp == 100.0 && t.opp(0).moves[0].is_none());
    t.assert_clean();
}

/// Extra PP charged for Pressure is returned when the target turns out to be an Illusion user.
#[test]
fn pressure_paid_against_an_illusion_is_given_back() {
    // Corviknight showed Pressure. Zoroark-Hisui then enters under its name, so our move is charged for
    // a Pressure that the target does not have.
    let mut t = T { b: Builder::new(), rec: vec![] };
    let pv = ["garchomp", "zoroarkhisui", "corviknight", "rotomwash", "dragonite", "ditto"];
    let opp_preview = pv.iter().map(|s| Some(s.to_string())).collect();
    t.input(Input::Msg(msg(Body::BattleStart { own_team: team(), opp_preview })));
    t.input(Input::Picks(Picks { picks: vec![0, 1, 2] }));
    t.e(r#"{"k":"enter","side":"own","mon":"gholdengo"}"#);
    t.e(r#"{"k":"enter","side":"opp","mon":"corviknight"}"#);
    t.e(r#"{"k":"ability","side":"opp","mon":"corviknight","ability":"pressure"}"#);
    t.turn(1);
    t.e(&mv("own", "gholdengo", "shadowball"));
    assert_eq!(t.own(0).pp_used[1], 2);
    t.turn(2);
    t.es(&[r#"{"k":"withdraw","side":"opp","mon":"corviknight"}"#, r#"{"k":"enter","side":"opp","mon":"corviknight"}"#]);
    t.e(&mv("own", "gholdengo", "shadowball"));
    assert_eq!(t.own(0).pp_used[1], 4);
    t.e(r#"{"k":"volatile_end","side":"opp","mon":"zoroarkhisui","effect":"illusion"}"#);
    // Only the extra PP of turn 2 is returned; the PP spent against the real Corviknight's Pressure in
    // turn 1 stays spent.
    assert_eq!(t.own(0).pp_used[1], 3);
    t.assert_clean();
}

/// Leads are recognised when their enter rows follow the first `turn` event, and a `forfeit` result
/// ends the battle as `Outcome::Forfeit`.
#[test]
fn leads_after_the_first_turn_event_and_forfeit() {
    let mut t = T { b: Builder::new(), rec: vec![] };
    t.input(Input::Msg(msg(Body::BattleStart { own_team: team(), opp_preview: preview() })));
    t.input(Input::Picks(Picks { picks: vec![0, 1, 2] }));
    t.turn(1);
    t.e(r#"{"k":"enter","side":"opp","mon":"garchomp"}"#);
    t.e(r#"{"k":"enter","side":"own","mon":"gholdengo"}"#);
    assert!(t.own(0).was_lead && t.opp(0).was_lead);
    assert_eq!(t.bt().side(Side::Own).now.act, Act::None);
    t.input(Input::Msg(msg(Body::BattleEnd { result: "forfeit".into() })));
    assert_eq!(t.bt().result, Some(Outcome::Forfeit));
    t.assert_clean();
}

#[test]
fn switching_moves_and_abilities_without_a_withdraw_row() {
    // The game's log shows no withdraw row after Baton Pass: the enter row is the move's switch, and the
    // boosts are passed on.
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    t.es(&[
        &mv("opp", "garchomp", "swordsdance"),
        r#"{"k":"boost","side":"opp","mon":"garchomp","stats":["atk"],"by":2}"#,
    ]);
    t.turn(2);
    t.es(&[&mv("opp", "garchomp", "batonpass"), r#"{"k":"enter","side":"opp","mon":"gengar"}"#]);
    assert_eq!(t.opp_active().boosts[0], 2);
    assert_eq!(t.bt().side(Side::Opp).now.act, Act::Pivot);
    // Emergency Exit: the ability row followed by the enter row is a switch.
    let mut t = T::new("golisopod", "garchomp");
    t.turn(1);
    t.es(&[
        &mv("opp", "garchomp", "earthquake"),
        &hp_own("golisopod", 150, 60),
        r#"{"k":"ability","side":"own","mon":"golisopod","ability":"emergencyexit"}"#,
        r#"{"k":"enter","side":"own","mon":"gholdengo"}"#,
    ]);
    assert_eq!(t.bt().active(Side::Own), Some(Who { side: Side::Own, slot: 0 }));
    t.assert_clean();
}
