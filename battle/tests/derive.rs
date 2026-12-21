//! Tests of the Battle builder's derivation rules (contracts/LIVE.md section 5): one hand-written
//! event list per rule, plus the builder's handling of malformed and random input.

mod common;
use battle::*;
use common::*;
use cg_engine::sim::data::*;

/// Looks up a move by its id. Panics on an unknown id.
fn id(m: &str) -> MoveId {
    MoveId::from_id(m).unwrap()
}

/// `battle_start` and the picks fill our sets completely; an opposing Pokemon starts with its
/// preview species only.
#[test]
fn start_fills_own_sets_and_preview() {
    let t = T::new("gholdengo", "garchomp");
    t.assert_clean();
    let b = t.bt();
    assert_eq!(b.n_own, 6);
    assert_eq!(b.picks, [Some(0), Some(1), Some(2)]);
    assert_eq!(t.own(0).item, ItemState::Held(ItemId::from_id("choicescarf").unwrap()));
    assert_eq!(t.own(0).hp, 100.0);
    assert!(t.own(0).was_lead && t.own(0).seen);
    // The opponent: preview only, item and ability unknown, moves unknown.
    let g = t.opp(0);
    assert_eq!(g.species, SpeciesId::from_id("garchomp"));
    assert_eq!(g.item, ItemState::Unknown);
    assert_eq!(g.ability, None);
    assert_eq!(g.moves, [None; 4]);
    assert!(t.opp(1).species.is_none() && t.opp(1).preview == SpeciesId::from_id("gengar"));
    assert_eq!(b.active(Side::Opp), Some(Who { side: Side::Opp, slot: 0 }));
}

/// Rule 1: `result`, `hits` and `fail` rows that name no Pokemon belong to the most recent move.
#[test]
fn rule1_nameless_rows_belong_to_the_last_move() {
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    t.es(&[&mv("own", "gholdengo", "shadowball"), r#"{"k":"result","how":"super"}"#]);
    t.es(&[&mv("opp", "garchomp", "earthquake"), r#"{"k":"result","how":"immune","side":"own","mon":"gholdengo"}"#]);
    t.turn(2);
    t.es(&[&mv("opp", "garchomp", "scaleshot"), r#"{"k":"hits","n":4}"#]);
    t.es(&[&mv("own", "gholdengo", "nastyplot"), r#"{"k":"fail"}"#]);
    t.assert_clean();
    let own_last = t.bt().side(Side::Own).last;
    assert_eq!(own_last.eff, Some(Eff::Super));
    assert_eq!(t.bt().side(Side::Opp).last.eff, Some(Eff::Immune));
    assert_eq!(t.bt().side(Side::Opp).now.hits, 4);
    assert!(t.bt().side(Side::Own).now.failed);
    assert!(!t.bt().side(Side::Opp).now.failed);
    // A nameless row with no move before it is an anomaly.
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    t.e(r#"{"k":"fail"}"#);
    assert_eq!(t.b.anomalies.len(), 1);
}

/// Rule 1: a critical hit's nameless row belongs to the most recent move, and a multi-hit move may
/// write any number of them. The flag changes nothing else in the Battle except the critical-hit
/// mark of the damage facts.
#[test]
fn rule1_critical_hits_belong_to_the_last_move() {
    let rows = |crits: usize| {
        let mut t = T::new("gholdengo", "garchomp");
        t.turn(1);
        t.es(&[&mv("own", "gholdengo", "shadowball"), &hp_opp("garchomp", 100, 52), r#"{"k":"result","how":"resisted"}"#]);
        for _ in 0..crits.min(1) {
            t.e(r#"{"k":"crit"}"#);
        }
        // Three hits; the opposing move's critical hits after its first hits.
        t.es(&[&mv("opp", "garchomp", "scaleshot"), &hp_own("gholdengo", 162, 150)]);
        for k in 1..3 {
            if k < crits {
                t.e(r#"{"k":"crit"}"#);
            }
            t.e(&hp_own("gholdengo", 150 - 10 * (k as i32 - 1), 140 - 10 * (k as i32 - 1)));
        }
        t.e(r#"{"k":"hits","n":3}"#);
        t
    };
    let t = rows(1);
    t.assert_clean();
    assert!(t.bt().side(Side::Own).now.crit);
    assert!(!t.bt().side(Side::Opp).now.crit);
    // Any number of rows for one move.
    let t = rows(3);
    t.assert_clean();
    assert!(t.bt().side(Side::Opp).now.crit && t.bt().side(Side::Own).now.crit);
    assert_eq!(t.bt().side(Side::Opp).now.hits, 3);
    // The flag only: damage, biggest hit and effectiveness are those of the same rows without it.
    let mut a = rows(1);
    let mut b = T::new("gholdengo", "garchomp");
    b.turn(1);
    b.es(&[&mv("own", "gholdengo", "shadowball"), &hp_opp("garchomp", 100, 52), r#"{"k":"result","how":"resisted"}"#]);
    b.es(&[&mv("opp", "garchomp", "scaleshot"), &hp_own("gholdengo", 162, 150), &hp_own("gholdengo", 150, 140), &hp_own("gholdengo", 140, 130), r#"{"k":"hits","n":3}"#]);
    a.turn(2);
    b.turn(2);
    let (x, y) = (a.bt().side(Side::Own).last, b.bt().side(Side::Own).last);
    assert!(x.crit && !y.crit);
    assert_eq!(TurnRecord { crit: false, ..x }, y);
    assert_eq!(a.opp(0).biggest_hit, b.opp(0).biggest_hit);
    let mut ab = *a.bt();
    ab.sides[0].last.crit = false;
    // The damage facts mark their critical hits, which is the only other difference.
    let crits = |t: &T| t.bt().damage.of(0).map(|f| f.flags & battle::facts_damage::df::CRIT != 0).collect::<Vec<_>>();
    assert!(crits(&a).iter().any(|&c| c) && crits(&b).iter().all(|&c| !c));
    ab.damage = Default::default();
    let mut bb = *b.bt();
    bb.damage = Default::default();
    assert!(ab == bb);
    // With no move before it, the row is an anomaly.
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    t.e(r#"{"k":"crit"}"#);
    assert_eq!(t.anomalies(), ["nameless row with no move before it"]);
}

/// `boost` with `to` sets the stage (Belly Drum, Anger Point); with `by` it changes the stage by
/// that amount.
#[test]
fn boost_to_sets_the_stage_and_by_changes_it() {
    let mut t = T::new("garchomp", "garchomp");
    t.turn(1);
    t.es(&[
        &mv("own", "garchomp", "swordsdance"),
        r#"{"k":"boost","side":"own","mon":"garchomp","stats":["atk"],"by":2}"#,
        &mv("opp", "garchomp", "screech"),
        r#"{"k":"boost","side":"own","mon":"garchomp","stats":["def"],"by":-2}"#,
    ]);
    assert_eq!(t.own_active().boosts[..2], [2, -2]);
    t.e(r#"{"k":"boost","side":"own","mon":"garchomp","stats":["atk"],"to":6}"#);
    assert_eq!(t.own_active().boosts[..2], [6, -2]);
    t.e(r#"{"k":"boost","side":"own","mon":"garchomp","stats":["atk"],"by":-1}"#);
    assert_eq!(t.own_active().boosts[0], 5);
    // Contrary: set to the lowest; a stage out of range is clamped.
    t.e(r#"{"k":"boost","side":"opp","mon":"garchomp","stats":["atk","spa"],"to":-6}"#);
    t.e(r#"{"k":"boost","side":"own","mon":"garchomp","stats":["spe"],"to":9}"#);
    assert_eq!((t.opp_active().boosts[0], t.opp_active().boosts[2], t.own_active().boosts[4]), (-6, -6, 6));
    t.assert_clean();
    // The same Battle as the changes that reach the stage.
    let mut u = T::new("garchomp", "garchomp");
    u.turn(1);
    u.es(&[
        &mv("own", "garchomp", "swordsdance"),
        r#"{"k":"boost","side":"own","mon":"garchomp","stats":["atk"],"by":2}"#,
        &mv("opp", "garchomp", "screech"),
        r#"{"k":"boost","side":"own","mon":"garchomp","stats":["def"],"by":-2}"#,
        r#"{"k":"boost","side":"own","mon":"garchomp","stats":["atk"],"by":4}"#,
        r#"{"k":"boost","side":"own","mon":"garchomp","stats":["atk"],"by":-1}"#,
        r#"{"k":"boost","side":"opp","mon":"garchomp","stats":["atk","spa"],"by":-6}"#,
        r#"{"k":"boost","side":"own","mon":"garchomp","stats":["spe"],"by":6}"#,
    ]);
    assert!(t.bt() == u.bt());
}

/// Rule 1: a nameless confusion self-hit belongs to the Pokemon that the row before it names.
#[test]
fn rule1_confusion_self_hit_is_the_last_named() {
    // "X is confused!" then the nameless self-hit, after the other side's move.
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    t.es(&[
        &mv("own", "gholdengo", "shadowball"),
        &hp_opp("garchomp", 100, 60),
        r#"{"k":"volatile_hit","effect":"confusion","side":"opp","mon":"garchomp"}"#,
        r#"{"k":"volatile_hit","effect":"confusion"}"#,
        &hp_opp("garchomp", 60, 50),
    ]);
    let opp = t.bt().side(Side::Opp).now;
    assert!(opp.confusion_hit && opp.mon == Some(0));
    assert!(!t.bt().side(Side::Own).now.confusion_hit);
    // A nameless self-hit right after an own HP row is ours.
    t.turn(2);
    t.es(&[&hp_own("gholdengo", 162, 150), r#"{"k":"volatile_hit","effect":"confusion"}"#]);
    assert!(t.bt().side(Side::Own).now.confusion_hit);
    t.assert_clean();
}

/// A confusion announcement that a move follows is not a self-hit; only a self-hit row marks one.
#[test]
fn confused_and_moved_is_no_self_hit() {
    // "X is confused!" comes on every attempt: with no self-hit after it, the move went on.
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    t.es(&[
        r#"{"k":"volatile_hit","effect":"confusion","side":"opp","mon":"garchomp"}"#,
        &mv("opp", "garchomp", "earthquake"),
        &hp_own("gholdengo", 162, 100),
    ]);
    assert!(!t.bt().side(Side::Opp).now.confusion_hit);
    // The explicit self-hit row (`confusion_self_hit`) marks one.
    t.turn(2);
    t.es(&[r#"{"k":"volatile_hit","effect":"confusion","side":"opp","mon":"garchomp"}"#, r#"{"k":"volatile_hit","effect":"confusion_self_hit"}"#]);
    assert!(t.bt().side(Side::Opp).now.confusion_hit);
    t.assert_clean();
}

/// Rule 11: Regenerator restores a third of maximum HP on switching out without writing a row.
#[test]
fn silent_regenerator_on_switch_out() {
    let team = vec![
        set("gholdengo", None, "goodasgold", ["makeitrain", "shadowball", "nastyplot", "recover"], 162),
        set("slowbro", None, "regenerator", ["scald", "slackoff", "psychic", "calmmind"], 201),
        set("golisopod", None, "emergencyexit", ["firstimpression", "liquidation", "knockoff", "uturn"], 150),
    ];
    let mut t = T::from_team(team, [1, 0, 2], "slowbro", "garchomp");
    t.turn(1);
    t.es(&[&mv("opp", "garchomp", "earthquake"), &hp_own("slowbro", 201, 100)]);
    t.turn(2);
    t.es(&[r#"{"k":"withdraw","side":"own","mon":"slowbro"}"#, r#"{"k":"enter","side":"own","mon":"gholdengo"}"#]);
    // 100 + floor(201 / 3) = 167 of 201.
    assert!((t.own(1).hp - 167.0 * 100.0 / 201.0).abs() < 0.01);
    // The opponent's Regenerator is applied only once the ability has been shown.
    t.es(&[&mv("own", "gholdengo", "shadowball"), &hp_opp("garchomp", 100, 40)]);
    t.es(&[r#"{"k":"withdraw","side":"opp","mon":"garchomp"}"#, r#"{"k":"enter","side":"opp","mon":"gengar"}"#]);
    assert_eq!(t.opp(0).hp, 40.0);
    t.turn(3);
    t.es(&[
        r#"{"k":"withdraw","side":"opp","mon":"gengar"}"#,
        r#"{"k":"enter","side":"opp","mon":"corviknight"}"#,
        r#"{"k":"ability","side":"opp","mon":"corviknight","ability":"regenerator"}"#,
        r#"{"k":"status","side":"opp","mon":"corviknight","status":"brn"}"#,
        &hp_opp("corviknight", 100, 70),
        r#"{"k":"withdraw","side":"opp","mon":"corviknight"}"#,
        r#"{"k":"enter","side":"opp","mon":"garchomp"}"#,
    ]);
    assert!((t.opp(2).hp - 100.0).abs() < 0.01);
    t.assert_clean();
}

/// Rule 1: a `protect` or `miss` row marks the turn record of the side whose move it stopped.
#[test]
fn rule1_protect_and_miss() {
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    t.es(&[&mv("opp", "garchomp", "protect"), &mv("own", "gholdengo", "makeitrain"), r#"{"k":"protect","side":"opp","mon":"garchomp"}"#]);
    assert!(t.bt().side(Side::Own).now.protected);
    t.turn(2);
    t.es(&[&mv("opp", "garchomp", "stoneedge"), r#"{"k":"miss","side":"own","mon":"gholdengo"}"#]);
    assert!(t.bt().side(Side::Opp).now.missed);
    t.assert_clean();
}

/// Rule 2: an HP change belongs to the move unless a `cause` row beside it names another source.
#[test]
fn rule2_cause_of_hp_change() {
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    // Damage from a move: no cause row, so the move took it.
    t.es(&[&mv("opp", "garchomp", "earthquake"), &hp_own("gholdengo", 162, 81)]);
    assert_eq!(t.bt().side(Side::Opp).now.damage, 50.0);
    assert_eq!(t.own(0).hp, 50.0);
    assert_eq!(t.own(0).biggest_hit, 50.0);
    // A cause row before the HP row: not the move's.
    t.es(&[r#"{"k":"cause","effect":"brn","side":"own","mon":"gholdengo"}"#, &hp_own("gholdengo", 81, 71)]);
    assert_eq!(t.bt().side(Side::Opp).now.damage, 50.0);
    // A cause row right after the HP row takes it off the move, and reveals the item on its holder.
    t.es(&[&mv("own", "gholdengo", "makeitrain"), &hp_opp("garchomp", 100, 60), &hp_opp("garchomp", 60, 50)]);
    t.e(r#"{"k":"cause","effect":"lifeorb","side":"opp","mon":"garchomp"}"#);
    assert_eq!(t.bt().side(Side::Own).now.damage, 40.0);
    assert_eq!(t.opp(0).biggest_hit, 40.0);
    assert_eq!(t.opp(0).item, ItemState::Held(ItemId::from_id("lifeorb").unwrap()));
    // `of` names the holder of the item that caused it.
    t.e(r#"{"k":"cause","effect":"rockyhelmet","side":"own","mon":"gholdengo","of":{"side":"opp","mon":"garchomp"}}"#);
    assert_eq!(t.opp(0).item, ItemState::Held(ItemId::from_id("rockyhelmet").unwrap()));
    t.assert_clean();
}

/// Rule 3: a weather, a room or a side condition is attributed to the Pokemon of the most recent
/// `ability` or `move` row.
#[test]
fn rule3_setter_of_weather_terrain_side() {
    let mut t = T::new("gholdengo", "garchomp");
    t.es(&[r#"{"k":"ability","side":"opp","mon":"garchomp","ability":"sandstream"}"#, r#"{"k":"weather","weather":"sandstorm","what":"start"}"#]);
    let w = t.bt().field.weather.unwrap();
    assert_eq!(w.cond.id(), "sandstorm");
    assert_eq!(w.by, Some(Who { side: Side::Opp, slot: 0 }));
    assert_eq!(w.start, START_TURN);
    t.turn(1);
    t.es(&[&mv("own", "gholdengo", "shadowball"), r#"{"k":"side","side":"opp","effect":"stealthrock","what":"start"}"#]);
    let c = t.bt().side(Side::Opp).conds[SIDE_CONDS.iter().position(|x| *x == "stealthrock").unwrap()].unwrap();
    assert_eq!(c.by, Some(Who { side: Side::Own, slot: 0 }));
    assert_eq!(c.start, 1);
    t.es(&[&mv("opp", "garchomp", "trickroom"), r#"{"k":"field","effect":"trickroom","what":"start"}"#]);
    assert_eq!(t.bt().field.rooms[0].unwrap().by, Some(Who { side: Side::Opp, slot: 0 }));
    t.assert_clean();
}

/// Rule 4: a `boost_limit` row sets the stage to its limit and must follow a move or an ability; a
/// stage never leaves the range -6 to 6.
#[test]
fn rule4_stat_limit() {
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    t.es(&[&mv("opp", "garchomp", "swordsdance"), r#"{"k":"boost","side":"opp","mon":"garchomp","stats":["atk"],"by":2}"#]);
    assert_eq!(t.opp_active().boosts[0], 2);
    t.e(r#"{"k":"boost","side":"opp","mon":"garchomp","stats":["atk"],"by":12}"#);
    assert_eq!(t.opp_active().boosts[0], 6);
    t.e(r#"{"k":"boost","side":"opp","mon":"garchomp","stats":["spe"],"by":-1}"#);
    t.es(&[&mv("own", "gholdengo", "nastyplot"), r#"{"k":"boost_limit","side":"own","mon":"gholdengo","stats":["spa"],"dir":"up"}"#]);
    assert_eq!(t.own_active().boosts[2], 6);
    t.assert_clean();
    // With no move or ability before it, the row cannot be tied: an anomaly, the stage still set.
    let mut t = T::new("gholdengo", "garchomp");
    t.e(r#"{"k":"boost_limit","side":"own","mon":"gholdengo","stats":["def"],"dir":"down"}"#);
    assert_eq!(t.own_active().boosts[1], -6);
    assert_eq!(t.b.anomalies.len(), 1);
}

/// Rule 5: weather, terrain, rooms and side conditions count their turns from the `start` row and
/// end on the `end` row.
#[test]
fn rule5_field_turns_counted_from_start() {
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    t.es(&[&mv("opp", "garchomp", "sunnyday"), r#"{"k":"weather","weather":"sunnyday","what":"start"}"#]);
    t.turn(2);
    t.turn(3);
    assert_eq!(t.bt().elapsed(t.bt().field.weather.unwrap().start), 2);
    // A new weather replaces the old and restarts the count.
    t.es(&[&mv("own", "gholdengo", "shadowball"), r#"{"k":"weather","weather":"raindance","what":"start"}"#]);
    assert_eq!(t.bt().field.weather.unwrap().cond.id(), "raindance");
    assert_eq!(t.bt().field.weather.unwrap().start, 3);
    t.e(r#"{"k":"weather","weather":"raindance","what":"end"}"#);
    assert!(t.bt().field.weather.is_none());
    // Terrain, a room, a screen and layered hazards.
    t.es(&[
        r#"{"k":"field","effect":"grassyterrain","what":"start"}"#,
        r#"{"k":"field","effect":"gravity","what":"start"}"#,
        r#"{"k":"side","side":"opp","effect":"reflect","what":"start"}"#,
        r#"{"k":"side","side":"own","effect":"spikes","what":"start"}"#,
        r#"{"k":"side","side":"own","effect":"spikes","what":"start"}"#,
    ]);
    assert_eq!(t.bt().field.terrain.unwrap().cond.id(), "grassyterrain");
    assert!(t.bt().field.rooms[R_GRAVITY].is_some());
    let spikes = SIDE_CONDS.iter().position(|x| *x == "spikes").unwrap();
    assert_eq!(t.bt().side(Side::Own).conds[spikes].unwrap().layers, 2);
    t.turn(4);
    t.es(&[r#"{"k":"side","side":"opp","effect":"reflect","what":"end"}"#, r#"{"k":"field","effect":"grassyterrain","what":"end"}"#]);
    assert!(t.bt().side(Side::Opp).conds[0].is_none());
    assert!(t.bt().field.terrain.is_none());
    t.assert_clean();
    // An end row for something that was not up is an anomaly.
    t.e(r#"{"k":"weather","weather":"snowscape","what":"end"}"#);
    assert_eq!(t.b.anomalies.len(), 1);
}

/// Rule 6: PP is counted from `move` rows, two per use on a move that targets a Pokemon whose
/// Pressure has been shown.
#[test]
fn rule6_pp_counted_with_pressure() {
    let mut t = T::new("gholdengo", "corviknight");
    let ball = id("shadowball");
    let max = ball.data().max_pp;
    t.turn(1);
    t.e(&mv("own", "gholdengo", "shadowball"));
    assert_eq!(t.own(0).pp_used[1], 1);
    // An opposing Pressure shown: two per use on a move that targets it.
    t.e(r#"{"k":"ability","side":"opp","mon":"corviknight","ability":"pressure"}"#);
    t.turn(2);
    t.e(&mv("own", "gholdengo", "shadowball"));
    assert_eq!(t.own(0).pp_used[1], 3);
    // A move on the user itself pays one.
    t.turn(3);
    t.e(&mv("own", "gholdengo", "nastyplot"));
    assert_eq!(t.own(0).pp_used[2], 1);
    assert_eq!(t.bt().pp_left(Who { side: Side::Own, slot: 0 })[1], Some(max - 3));
    // The opponent's moves are counted as they are seen.
    t.e(&mv("opp", "corviknight", "bravebird"));
    t.turn(4);
    t.e(&mv("opp", "corviknight", "roost"));
    t.e(&mv("opp", "corviknight", "bravebird"));
    let c = t.opp(2);
    assert_eq!(c.moves[0], Some(id("bravebird")));
    assert_eq!(c.moves[1], Some(id("roost")));
    assert_eq!(c.pp_used, [2, 1, 0, 0]);
    assert_eq!(t.bt().pp_left(Who { side: Side::Opp, slot: 2 })[2], None);
    t.assert_clean();
}

/// Rule 6: a locked move and a charge move pay PP once, not on every turn they run.
#[test]
fn rule6_pp_of_locked_and_charged_moves() {
    let mut t = T::new("garchomp", "corviknight");
    for n in 1..=3 {
        t.turn(n);
        t.e(&mv("own", "garchomp", "outrage"));
    }
    // A locked move pays only on its first turn.
    assert_eq!(t.own(1).pp_used[1], 1);
    let mut t = T::new("primarina", "corviknight");
    t.turn(1);
    t.es(&[&mv("own", "primarina", "solarbeam"), r#"{"k":"prepare","side":"own","mon":"primarina"}"#]);
    t.turn(2);
    t.e(&mv("own", "primarina", "solarbeam"));
    assert_eq!(t.own(3).pp_used[3], 1);
    // A charge row with no move row before it pays when it names the move.
    t.turn(3);
    t.e(r#"{"k":"prepare","side":"own","mon":"primarina","move":"solarbeam"}"#);
    t.turn(4);
    t.e(&mv("own", "primarina", "solarbeam"));
    assert_eq!(t.own(3).pp_used[3], 2);
    t.assert_clean();
}

/// Rule 6: a move that Sleep Talk calls costs no PP and is revealed as one of the user's moves.
#[test]
fn rule6_called_moves_pay_nothing_and_reveal() {
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    t.es(&[&mv("opp", "garchomp", "sleeptalk"), r#"{"k":"move","side":"opp","mon":"garchomp","move":"earthquake","called_by":"sleeptalk"}"#]);
    assert_eq!(t.opp(0).moves[0], Some(id("sleeptalk")));
    assert_eq!(t.opp(0).moves[1], Some(id("earthquake")));
    assert_eq!(t.opp(0).pp_used, [1, 0, 0, 0]);
    assert_eq!(t.bt().side(Side::Opp).now.called, Some(id("earthquake")));
    t.assert_clean();
}

/// The release turn of a charge move that Copycat called reveals no move and costs no PP, whether
/// or not the called move's first row names its caller.
#[test]
fn called_charge_move_release_is_not_its_own() {
    // The release row of a charge move Copycat called names no caller: not a move of the user's
    // set.
    for named in [true, false] {
        let by = if named { r#","called_by":"copycat""# } else { "" };
        let mut team = team();
        team[0] = set("gholdengo", Some("leftovers"), "goodasgold", ["makeitrain", "shadowball", "copycat", "recover"], 162);
        let mut t = T::from_team(team, [0, 1, 2], "gholdengo", "garchomp");
        t.turn(1);
        let called = |side: &str, mon: &str| format!(r#"{{"k":"move","side":"{}","mon":"{}","move":"solarbeam"{}}}"#, side, mon, by);
        let prep = |side: &str, mon: &str| format!(r#"{{"k":"prepare","side":"{}","mon":"{}","move":"solarbeam"}}"#, side, mon);
        t.es(&[&mv("opp", "garchomp", "copycat"), &called("opp", "garchomp"), &prep("opp", "garchomp")]);
        t.es(&[&mv("own", "gholdengo", "copycat"), &called("own", "gholdengo"), &prep("own", "gholdengo")]);
        t.turn(2);
        t.es(&[&mv("opp", "garchomp", "solarbeam"), &mv("own", "gholdengo", "solarbeam")]);
        t.turn(3);
        assert_eq!(t.opp(0).moves, [Some(id("copycat")), None, None, None]);
        assert_eq!(t.opp(0).pp_used, [1, 0, 0, 0]);
        assert_eq!(t.own(0).pp_used, [0, 0, 1, 0]);
        t.assert_clean();
    }
}

/// Rule 7: an `activated` row spends an item that is used up when it acts and shows any other item
/// as held; `removed`, `used` and `found` rows set the item state directly.
#[test]
fn rule7_items_activated_table() {
    let item = |s: &str| ItemId::from_id(s).unwrap();
    assert!(battle::items::spent_when_activated(item("sitrusberry")));
    assert!(battle::items::spent_when_activated(item("focussash")));
    assert!(battle::items::spent_when_activated(item("whiteherb")));
    assert!(!battle::items::spent_when_activated(item("leftovers")));
    assert!(!battle::items::spent_when_activated(item("rockyhelmet")));
    assert!(!battle::items::spent_when_activated(item("airballoon")));
    for id in battle::items::SPENT_NON_BERRIES {
        assert!(ItemId::from_id(id).is_some(), "{}", id);
    }
    let mut t = T::new("gholdengo", "garchomp");
    t.e(r#"{"k":"item","side":"opp","mon":"garchomp","item":"airballoon","what":"activated"}"#);
    assert_eq!(t.opp(0).item, ItemState::Held(item("airballoon")));
    t.e(r#"{"k":"item","side":"opp","mon":"garchomp","item":"airballoon","what":"removed"}"#);
    assert_eq!(t.opp(0).item, ItemState::Gone(Some(item("airballoon"))));
    t.e(r#"{"k":"enter","side":"opp","mon":"corviknight","forced":true}"#);
    t.e(r#"{"k":"item","side":"opp","mon":"corviknight","item":"sitrusberry","what":"activated"}"#);
    assert_eq!(t.opp(2).item, ItemState::Gone(Some(item("sitrusberry"))));
    t.e(r#"{"k":"item","side":"opp","mon":"corviknight","item":"leftovers","what":"activated"}"#);
    assert_eq!(t.opp(2).item, ItemState::Held(item("leftovers")));
    t.e(r#"{"k":"item","side":"opp","mon":"corviknight","item":"focussash","what":"used"}"#);
    assert_eq!(t.opp(2).item, ItemState::Gone(Some(item("focussash"))));
    t.e(r#"{"k":"item","side":"opp","mon":"corviknight","item":"choicescarf","what":"found"}"#);
    assert_eq!(t.opp(2).item, ItemState::Held(item("choicescarf")));
    t.assert_clean();
}

/// Rule 7: an activated Leppa Berry is spent and restores up to 10 PP of the move.
#[test]
fn rule7_leppa_restores_pp() {
    let mut t = T::new("cinderace", "corviknight");
    for n in 1..=8 {
        t.turn(n);
        t.e(&mv("own", "cinderace", "protect"));
    }
    let max = id("protect").data().max_pp;
    assert_eq!(t.own(5).pp_used[3], max.min(8));
    t.e(r#"{"k":"item","side":"own","mon":"cinderace","item":"leppaberry","what":"activated"}"#);
    assert_eq!(t.own(5).item, ItemState::Gone(Some(ItemId::from_id("leppaberry").unwrap())));
    assert_eq!(t.own(5).pp_used[3], max.min(8).saturating_sub(10));
}

/// Rule 8: our HP is held as a percent of maximum HP and kept across switches; an `hp` row that
/// disagrees with the held value is an anomaly, and the row wins.
#[test]
fn rule8_own_hp_as_percent() {
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    t.es(&[&mv("opp", "garchomp", "earthquake"), &hp_own("gholdengo", 162, 54)]);
    assert!((t.own(0).hp - 100.0 / 3.0).abs() < 1e-4);
    t.es(&[r#"{"k":"withdraw","side":"own","mon":"gholdengo"}"#, r#"{"k":"enter","side":"own","mon":"golisopod"}"#]);
    // Entering with no HP row: 100 if never seen.
    assert_eq!(t.own(2).hp, 100.0);
    t.turn(2);
    t.es(&[r#"{"k":"withdraw","side":"own","mon":"golisopod"}"#, r#"{"k":"enter","side":"own","mon":"gholdengo"}"#]);
    // The percent it last held.
    assert!((t.own(0).hp - 100.0 / 3.0).abs() < 1e-4);
    // An HP row that disagrees with what the Battle held is an anomaly; the row wins.
    t.e(&hp_own("gholdengo", 100, 81));
    assert_eq!(t.own(0).hp, 50.0);
    assert_eq!(t.b.anomalies.len(), 1);
}

/// Rule 9: `withdraw` then `enter` is a switch, `withdraw` with `pivot` is a pivot move's switch,
/// and a forced `enter` with no withdraw is a drag.
#[test]
fn rule9_switch_pivot_drag() {
    let mut t = T::new("golisopod", "garchomp");
    t.turn(1);
    t.es(&[r#"{"k":"withdraw","side":"opp","mon":"garchomp"}"#, r#"{"k":"enter","side":"opp","mon":"gengar"}"#]);
    let r = t.bt().side(Side::Opp).now;
    assert_eq!((r.act, r.mon, r.to, r.order), (Act::Switch, Some(0), Some(1), 1));
    assert_eq!(t.opp(1).species, SpeciesId::from_id("gengar"));
    assert!(t.opp(1).seen);
    // A pivot: the move, the withdraw with pivot, our replace decision, then the enter.
    t.es(&[&mv("own", "golisopod", "uturn"), r#"{"k":"withdraw","side":"own","mon":"golisopod","pivot":true}"#]);
    assert!(t.bt().active(Side::Own).is_none());
    let l = legal(t.bt(), ReqKind::Replace);
    assert_eq!(l.mask[8..], [false, true, true]);
    t.e(r#"{"k":"enter","side":"own","mon":"gholdengo"}"#);
    let r = t.bt().side(Side::Own).now;
    assert_eq!((r.act, r.mv, r.to, r.order), (Act::Pivot, Some(id("uturn")), Some(0), 2));
    // A drag: forced enter with no withdraw.
    t.turn(2);
    t.es(&[&mv("opp", "gengar", "roar"), r#"{"k":"enter","side":"own","mon":"garchomp","forced":true}"#]);
    let r = t.bt().side(Side::Own).now;
    assert!(r.dragged && r.to == Some(1));
    assert_eq!(t.bt().active(Side::Own), Some(Who { side: Side::Own, slot: 1 }));
    t.assert_clean();
    // A pivot withdraw with no move before it is accepted (the Move row can be lost).
    t.turn(3);
    t.e(r#"{"k":"withdraw","side":"own","mon":"garchomp","pivot":true}"#);
    t.assert_clean();
}

/// Rule 9: at a `turn` row each side's record of the turn becomes its last-turn record, and an
/// empty record starts.
#[test]
fn rule9_last_turn_record_rotates() {
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    t.es(&[&mv("opp", "garchomp", "earthquake"), &mv("own", "gholdengo", "shadowball")]);
    t.turn(2);
    let (o, p) = (t.bt().side(Side::Own).last, t.bt().side(Side::Opp).last);
    assert_eq!((o.mv, o.order), (Some(id("shadowball")), 2));
    assert_eq!((p.mv, p.order), (Some(id("earthquake")), 1));
    assert_eq!(t.bt().side(Side::Own).now, TurnRecord::default());
}

/// A passing move hands the user's stat stages and its Substitute to the Pokemon that enters.
#[test]
fn baton_pass_and_shed_tail_pass_state() {
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    t.es(&[
        &mv("opp", "garchomp", "swordsdance"),
        r#"{"k":"boost","side":"opp","mon":"garchomp","stats":["atk"],"by":2}"#,
        &vol("opp", "garchomp", "substitute"),
    ]);
    t.turn(2);
    t.es(&[&mv("opp", "garchomp", "batonpass"), r#"{"k":"withdraw","side":"opp","mon":"garchomp","pivot":true}"#, r#"{"k":"enter","side":"opp","mon":"dragonite"}"#]);
    assert_eq!(t.opp_active().boosts[0], 2);
    assert!(t.opp_active().vols[0].map(|v| v.cond.id()) == Some("substitute"));
    t.assert_clean();
}

/// A status records its start turn and counts the `cant` rows it causes; `cure` ends it, and a cure
/// by an item reveals and spends that item.
#[test]
fn status_counters() {
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    t.e(r#"{"k":"status","side":"own","mon":"gholdengo","status":"slp"}"#);
    t.turn(2);
    t.e(r#"{"k":"cant","side":"own","mon":"gholdengo","reason":"slp"}"#);
    t.turn(3);
    t.e(r#"{"k":"cant","side":"own","mon":"gholdengo","reason":"slp"}"#);
    assert_eq!(t.own(0).status, Status::Slp);
    assert_eq!((t.own(0).status_start, t.own(0).status_count), (1, 2));
    t.e(r#"{"k":"cure","side":"own","mon":"gholdengo","status":"slp"}"#);
    assert_eq!(t.own(0).status, Status::None);
    // An item cure reveals and spends a Berry.
    t.e(r#"{"k":"status","side":"opp","mon":"garchomp","status":"par"}"#);
    t.e(r#"{"k":"cure","side":"opp","mon":"garchomp","status":"par","item":"lumberry"}"#);
    assert_eq!(t.opp(0).item, ItemState::Gone(ItemId::from_id("lumberry")));
    t.assert_clean();
}

/// Volatile conditions record their start turn, detail and setter, end on `volatile_end`, and are
/// all cleared by switching out.
#[test]
fn volatiles_with_turns() {
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    t.e(&mv("own", "gholdengo", "shadowball"));
    t.turn(2);
    t.es(&[&mv("opp", "garchomp", "encore"), &vol("own", "gholdengo", "encore"), &vol("own", "gholdengo", "confusion")]);
    let v = t.own_active().vols[0].unwrap();
    assert_eq!((v.cond.id(), v.start, v.detail), ("encore", 2, VolDetail::Move(id("shadowball"))));
    t.e(r#"{"k":"volatile","side":"opp","mon":"garchomp","effect":"perishsong","detail":3}"#);
    t.e(r#"{"k":"volatile","side":"opp","mon":"garchomp","effect":"perishsong","detail":2}"#);
    assert_eq!(t.opp_active().vols[0].unwrap().detail, VolDetail::Num(2));
    t.e(r#"{"k":"volatile_end","side":"own","mon":"gholdengo","effect":"encore"}"#);
    assert_eq!(t.own_active().vols[0].unwrap().cond.id(), "confusion");
    assert!(t.own_active().vols[1].is_none());
    // A trapping move row names the move; the condition is partiallytrapped.
    t.e(&vol("own", "gholdengo", "firespin"));
    let v = t.own_active().vols[1].unwrap();
    assert_eq!((v.cond.id(), v.detail), ("partiallytrapped", VolDetail::Move(id("firespin"))));
    assert_eq!(v.by, Some(Who { side: Side::Opp, slot: 0 }));
    // Switching clears them.
    t.es(&[r#"{"k":"withdraw","side":"own","mon":"gholdengo"}"#, r#"{"k":"enter","side":"own","mon":"garchomp"}"#]);
    assert!(t.own_active().vols.iter().all(|v| v.is_none()));
    t.assert_clean();
}

/// Mega Evolution sets the form, its single ability and the held stone, and marks the side's Mega
/// Evolution as used.
#[test]
fn mega_evolution() {
    let mut t = T::new("garchomp", "gengar");
    t.turn(1);
    t.es(&[
        r#"{"k":"mega_stone","side":"opp","mon":"gengar","stone":"gengarite"}"#,
        r#"{"k":"mega","side":"opp","mon":"gengar","form":"gengarmega"}"#,
        r#"{"k":"mega_stone","side":"own","mon":"garchomp","stone":"garchompitez"}"#,
        r#"{"k":"mega","side":"own","mon":"garchomp","form":"garchompmegaz"}"#,
    ]);
    let g = t.opp(1);
    assert!(g.mega && g.form == SpeciesId::from_id("gengarmega"));
    assert_eq!(g.item, ItemState::Held(ItemId::from_id("gengarite").unwrap()));
    // A Mega has one ability, so it is known.
    assert_eq!(g.ability.map(|a| a.id()), Some("shadowtag"));
    assert!(t.bt().side(Side::Opp).mega_used && t.bt().side(Side::Own).mega_used);
    assert_eq!(t.own(1).form, SpeciesId::from_id("garchompmegaz"));
    // Rows after Mega Evolution still name it by the species it was brought as.
    t.es(&[&mv("own", "garchomp", "earthquake")]);
    t.assert_clean();
    // Mega without the stone row: the stone is known from the data.
    let mut t = T::new("gholdengo", "gengar");
    t.e(r#"{"k":"mega","side":"opp","mon":"gengar","form":"gengarmega"}"#);
    assert_eq!(t.opp(1).item, ItemState::Held(ItemId::from_id("gengarite").unwrap()));
}

/// Weakness Policy, Adrenaline Orb and Mirror Herb are spent when they act; a Toxic Orb or Flame
/// Orb that acts is shown and stays held.
#[test]
fn reg_md_items_used_up_and_orbs_shown() {
    let item = |s: &str| ItemId::from_id(s).unwrap();
    for id in ["weaknesspolicy", "adrenalineorb", "mirrorherb"] {
        assert!(battle::items::spent_when_activated(item(id)), "{}", id);
    }
    for id in ["toxicorb", "flameorb", "assaultvest", "choiceband", "choicespecs"] {
        assert!(!battle::items::spent_when_activated(item(id)), "{}", id);
    }
    // Weakness Policy: its `activated` row and its `used` row, then its boosts (attributed to the
    // holder).
    let mut t = T::new("gholdengo", "gengar");
    t.turn(1);
    t.es(&[
        &mv("own", "gholdengo", "shadowball"),
        r#"{"k":"item","side":"opp","mon":"gengar","item":"weaknesspolicy","what":"activated"}"#,
        r#"{"k":"item","side":"opp","mon":"gengar","item":"weaknesspolicy","what":"used"}"#,
        r#"{"k":"boost","side":"opp","mon":"gengar","stats":["atk","spa"],"by":2}"#,
    ]);
    assert_eq!(t.opp(1).item, ItemState::Gone(Some(item("weaknesspolicy"))));
    assert_eq!((t.opp_active().boosts[0], t.opp_active().boosts[2]), (2, 2));
    assert!(t.bt().track.sides[1].item_now);
    assert_eq!(t.bt().ctx.last_actor, Some(Who { side: Side::Opp, slot: 1 }));
    t.assert_clean();
    // Toxic Orb at the end of the turn: the item row shows it, and it stays held.
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    t.es(&[
        r#"{"k":"item","side":"opp","mon":"garchomp","item":"toxicorb","what":"activated"}"#,
        r#"{"k":"status","side":"opp","mon":"garchomp","status":"tox"}"#,
    ]);
    assert_eq!(t.opp(0).item, ItemState::Held(item("toxicorb")));
    assert_eq!(t.opp(0).status, Status::Tox);
    assert!(t.bt().ctx.residual && t.bt().track.sides[1].item_now);
    t.assert_clean();
}

/// A Flash Fire boost lasts through Mega Evolution and through a change of ability, and ends on
/// switching out.
#[test]
fn flash_fire_boost_survives_mega_evolution_and_ability_change() {
    let mut t = T::new("garchomp", "gengar");
    t.turn(1);
    t.e(r#"{"k":"volatile","side":"own","mon":"garchomp","effect":"type_power_rose","detail":"fire"}"#);
    let ff = Cond::from_id("flashfire").unwrap();
    let has = |t: &T| t.own_active().vols.iter().flatten().any(|v| v.cond == ff);
    assert!(has(&t));
    // Reg M-D: kept through Mega Evolution (a new ability without a row).
    t.es(&[r#"{"k":"mega_stone","side":"own","mon":"garchomp","stone":"garchompitez"}"#, r#"{"k":"mega","side":"own","mon":"garchomp","form":"garchompmegaz"}"#]);
    assert!(has(&t));
    // Provisional, following Pokemon Showdown commit 8a85ddd: kept through another change of
    // ability.
    t.e(r#"{"k":"ability_change","side":"own","mon":"garchomp","from":"roughskin","to":"insomnia"}"#);
    assert!(has(&t));
    // Switching out ends it.
    t.es(&[r#"{"k":"withdraw","side":"own","mon":"garchomp"}"#, r#"{"k":"enter","side":"own","mon":"gholdengo"}"#]);
    assert!(t.own_active().vols.iter().flatten().all(|v| v.cond != ff));
}

/// `ability_change`, `types`, `item` `removed` and `transform` rows update the ability, the types,
/// the item and the move list of the Pokemon they name.
#[test]
fn abilities_items_types_forms() {
    let mut t = T::new("gholdengo", "rotomwash");
    t.e(r#"{"k":"ability_change","side":"opp","mon":"rotomwash","from":"trace","to":"goodasgold"}"#);
    assert_eq!(t.opp(3).base_ability.map(|a| a.id()), Some("trace"));
    assert_eq!(t.opp(3).ability.map(|a| a.id()), Some("goodasgold"));
    t.e(r#"{"k":"types","side":"own","mon":"gholdengo","type":"water"}"#);
    assert_eq!(t.bt().types(Who { side: Side::Own, slot: 0 }), Some([Type::Water, Type::Typeless]));
    t.e(r#"{"k":"item","side":"own","mon":"gholdengo","item":"choicescarf","what":"removed","of":{"side":"opp","mon":"rotomwash"}}"#);
    assert_eq!(t.own(0).item, ItemState::Gone(ItemId::from_id("choicescarf")));
    t.e(r#"{"k":"transform","side":"opp","mon":"rotomwash","into":"gholdengo"}"#);
    // Transformed into ours: our moves are its moves.
    assert_eq!(t.opp_active().t_moves, t.own(0).moves);
    t.assert_clean();
}

/// A battle-only form (Stance Change, Forecast) reverts on switching out and on fainting, and is
/// kept while its Pokemon stays on the field.
#[test]
fn battle_only_forms_end_off_the_field() {
    let mut team = team();
    team[0] = set("aegislash", Some("leftovers"), "stancechange", ["shadowball", "kingsshield", "sacredsword", "shadowsneak"], 135);
    team[1] = set("morpeko", Some("sitrusberry"), "hungerswitch", ["aurawheel", "protect", "partingshot", "uturn"], 133);
    let mut t = T { b: Builder::new(), rec: vec![] };
    let opp_preview = ["aegislash", "castform", "garchomp", "gengar", "corviknight", "ditto"].iter().map(|s| Some(s.to_string())).collect();
    t.input(Input::Msg(msg(Body::BattleStart { own_team: team, opp_preview })));
    t.input(Input::Picks(Picks { picks: vec![0, 1, 2] }));
    t.es(&[r#"{"k":"enter","side":"own","mon":"aegislash"}"#, r#"{"k":"enter","side":"opp","mon":"castform"}"#]);
    t.turn(1);
    t.es(&[
        r#"{"k":"form","side":"own","mon":"aegislash","form":"aegislashblade"}"#,
        r#"{"k":"form","side":"opp","mon":"castform","form":"castformsunny"}"#,
        r#"{"k":"withdraw","side":"own","mon":"aegislash"}"#,
        r#"{"k":"enter","side":"own","mon":"morpeko"}"#,
        r#"{"k":"withdraw","side":"opp","mon":"castform"}"#,
        r#"{"k":"enter","side":"opp","mon":"aegislash"}"#,
    ]);
    // No row says so: Stance Change and Forecast forms end on switching out.
    assert_eq!(t.own(0).form, SpeciesId::from_id("aegislash"));
    assert_eq!(t.opp(1).form, SpeciesId::from_id("castform"));
    t.turn(2);
    t.es(&[
        r#"{"k":"form","side":"own","mon":"morpeko","form":"morpekohangry"}"#,
        r#"{"k":"form","side":"opp","mon":"aegislash","form":"aegislashblade"}"#,
        &hp_opp("aegislash", 100, 0),
        r#"{"k":"faint","side":"opp","mon":"aegislash"}"#,
    ]);
    // And on fainting.
    assert_eq!(t.opp(0).form, SpeciesId::from_id("aegislash"));
    assert_eq!(t.own(1).form, SpeciesId::from_id("morpekohangry"));
    t.assert_clean();
}

/// `faint`, `revive`, `unread` and `end` rows set the fainted flag, restore half HP, count the
/// unread rows and record the result.
#[test]
fn faint_revive_unread_end() {
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    t.es(&[&mv("opp", "garchomp", "earthquake"), &hp_own("gholdengo", 162, 0), r#"{"k":"faint","side":"own","mon":"gholdengo"}"#]);
    assert!(t.own(0).fainted && t.own(0).hp == 0.0);
    assert!(t.bt().active(Side::Own).is_none());
    t.e(r#"{"k":"enter","side":"own","mon":"garchomp"}"#);
    t.turn(2);
    t.es(&[&mv("own", "garchomp", "earthquake"), r#"{"k":"revive","side":"own","mon":"gholdengo"}"#]);
    assert!(!t.own(0).fainted);
    assert_eq!(t.own(0).hp, 50.0);
    t.e(r#"{"k":"unread","text":"???"}"#);
    t.e(r#"{"k":"unread","text":"!!!"}"#);
    assert_eq!(t.bt().unread, 2);
    t.e(r#"{"k":"end","result":"win"}"#);
    assert_eq!(t.bt().result, Some(Outcome::Win));
    t.assert_clean();
}

/// A `gap` row marks the Battle incomplete and is counted; a rebuild from the recorded inputs gives
/// the same Battle.
#[test]
fn gaps_mark_the_battle_incomplete() {
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    t.e(&mv("own", "gholdengo", "shadowball"));
    assert!(!t.bt().incomplete);
    t.turn(2);
    t.e(r#"{"k":"gap","what":"turn","n":2}"#);
    t.turn(3);
    t.e(r#"{"k":"gap","what":"rows"}"#);
    t.e(&mv("own", "gholdengo", "shadowball"));
    assert!(t.bt().incomplete && t.bt().gaps == 2);
    assert_eq!(t.bt().turn, 3);
    // A rebuild gives the same Battle.
    assert_eq!(Builder::rebuild(&t.rec).battle, *t.bt());
    t.assert_clean();
}

/// An event that names an unknown Pokemon, move, effect or stat, or that comes before
/// `battle_start`, is recorded as an anomaly and does not panic.
#[test]
fn bad_events_are_anomalies_not_panics() {
    let mut t = T::new("gholdengo", "garchomp");
    t.es(&[
        r#"{"k":"move","side":"opp","mon":"mewtwo","move":"psychic"}"#,
        r#"{"k":"move","side":"opp","mon":"garchomp","move":"notamove"}"#,
        r#"{"k":"enter","side":"own","mon":"pikachu"}"#,
        r#"{"k":"hp","side":"opp","mon":"garchomp","dir":"lost","before_pct":50,"after_pct":5}"#,
        r#"{"k":"refused","order":{"kind":"move","move":"tackle","mega":false}}"#,
        r#"{"k":"volatile","side":"own","mon":"gholdengo","effect":"made_up"}"#,
        r#"{"k":"boost","side":"own","mon":"gholdengo","stats":["luck"],"by":1}"#,
        r#"{"k":"weather","weather":"meteors","what":"start"}"#,
        r#"{"k":"side","side":"own","effect":"mist","what":"start"}"#,
    ]);
    assert_eq!(t.b.anomalies.len(), 9, "{:?}", t.anomalies());
    assert_eq!(t.bt().anomalies, 9);
    // Events before battle_start.
    let mut b = Builder::new();
    b.apply_event(&Event::Turn { n: 1 });
    assert_eq!(b.anomalies.len(), 1);
}

/// The builder and the legality check never panic on random event lists drawn from a pool that
/// includes out-of-range values.
#[test]
fn random_event_lists_never_panic() {
    let pool: Vec<Event> = {
        let mons = ["gholdengo", "garchomp", "golisopod", "gengar", "corviknight", "mewtwo"];
        let mut v = vec![];
        for (i, m) in mons.iter().enumerate() {
            let side = if i % 2 == 0 { Side::Own } else { Side::Opp };
            for s in [Side::Own, Side::Opp, side] {
                let who = Mon::new(s, m);
                v.push(Event::Enter { who: who.clone(), forced: i % 3 == 0 });
                v.push(Event::Withdraw { who: who.clone(), pivot: i % 2 == 1 });
                v.push(Event::Move { who: who.clone(), mv: "outrage".into(), priority: None, called_by: None });
                v.push(Event::Move { who: who.clone(), mv: "hyperbeam".into(), priority: None, called_by: None });
                v.push(Event::Prepare { who: who.clone(), mv: None });
                v.push(Event::Faint { who: who.clone() });
                v.push(Event::Revive { who: who.clone() });
                v.push(Event::Volatile { who: who.clone(), effect: "encore".into(), detail: None });
                v.push(Event::VolatileEnd { who: who.clone(), effect: "illusion".into() });
                v.push(Event::Item { who: Some(who.clone()), item: "ejectbutton".into(), what: ItemWhat::Used, of: None });
                v.push(Event::Transform { who: who.clone(), into: "ditto".into() });
                v.push(Event::Hp { who: who.clone(), dir: HpDir::Lost, hp: Hp::Own { before: 300, after: -5 } });
                v.push(Event::Hp { who: who.clone(), dir: HpDir::Lost, hp: Hp::Opp { before_pct: 50.0, after_pct: 250.0 } });
                v.push(Event::Cant { who: Some(who.clone()), reason: "slp".into() });
                v.push(Event::Mega { who: who.clone(), form: Some("garchompmegaz".into()) });
            }
        }
        v.push(Event::Turn { n: 0 });
        v.push(Event::Turn { n: 70000 });
        v.push(Event::Fail { who: None, reason: None });
        v.push(Event::Crit);
        v.push(Event::BoostReset { who: None, what: ResetWhat::Copy, of: None, stats: None });
        v.push(Event::Refused { order: Order::Switch { mon: "x".into() } });
        v
    };
    let mut seed: u64 = 0x9e3779b97f4a7c15;
    for _ in 0..300 {
        let mut t = T::new("gholdengo", "garchomp");
        for _ in 0..80 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            t.b.apply_event(&pool[(seed % pool.len() as u64) as usize]);
            let _ = legal(t.bt(), ReqKind::Turn);
            let _ = legal(t.bt(), ReqKind::Replace);
        }
    }
}
