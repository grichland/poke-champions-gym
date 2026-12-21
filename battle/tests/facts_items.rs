//! Tests of the item-effect facts (`battle::facts_items`). A fact is recorded where the engine
//! would have written an item's row and none came; the silence-case tests prove that nothing is
//! recorded otherwise.

mod common;
use battle::facts_items::*;
use battle::*;
use common::*;

// Indices of opposing species in `common::preview`.
const CHOMP: usize = 0;
const CORV: usize = 2;
const ROTOM: usize = 3;

/// Returns the item-effect fact bits recorded for the opposing Pokemon at preview index `slot`.
fn facts(t: &T, slot: usize) -> u32 {
    t.bt().facts.mons[slot] & MASK
}

/// Formats an `item` event whose `what` is `activated`.
fn item(side: &str, mon: &str, it: &str) -> String {
    format!(r#"{{"k":"item","side":"{}","mon":"{}","item":"{}","what":"activated"}}"#, side, mon, it)
}

/// Formats an `enter` event.
fn enter(side: &str, mon: &str) -> String {
    format!(r#"{{"k":"enter","side":"{}","mon":"{}"}}"#, side, mon)
}

/// Formats a `withdraw` event.
fn withdraw(side: &str, mon: &str) -> String {
    format!(r#"{{"k":"withdraw","side":"{}","mon":"{}"}}"#, side, mon)
}

/// Formats a `faint` event.
fn faint(side: &str, mon: &str) -> String {
    format!(r#"{{"k":"faint","side":"{}","mon":"{}"}}"#, side, mon)
}

/// Starts Gholdengo against Corviknight and plays the moves of turn 1: our hit takes Corviknight to
/// `after` percent, then it uses a status move (Substitute), which lands no hit.
fn hit_corviknight(after: i32) -> T {
    let mut t = T::new("gholdengo", "corviknight");
    t.turn(1);
    t.es(&[&mv("own", "gholdengo", "makeitrain"), &hp_opp("corviknight", 100, after), &mv("opp", "corviknight", "substitute")]);
    t
}

// ---------------------------------------------------------------------------------------------- Leftovers

#[test]
fn leftovers_silence_below_full_is_recorded() {
    let mut t = hit_corviknight(60);
    t.turn(2);
    assert_eq!(facts(&t, CORV), F_LEFTOVERS);
    t.assert_clean();
}

#[test]
fn leftovers_row_is_a_reveal_not_a_fact() {
    let mut t = hit_corviknight(60);
    t.es(&[&item("opp", "corviknight", "leftovers"), &hp_opp("corviknight", 60, 66)]);
    t.turn(2);
    assert_eq!(facts(&t, CORV), 0);
    assert_eq!(t.opp(CORV as u8).item, ItemState::Held(cg_engine::sim::data::items::LEFTOVERS));
}

#[test]
fn leftovers_full_hp_records_nothing() {
    let mut t = T::new("gholdengo", "corviknight");
    t.turn(1);
    t.es(&[&mv("own", "gholdengo", "nastyplot"), &mv("opp", "corviknight", "roost")]);
    t.turn(2);
    assert_eq!(facts(&t, CORV), 0);
}

#[test]
fn leftovers_healed_to_full_before_the_end_records_nothing() {
    let mut t = hit_corviknight(60);
    t.es(&[&hp_opp("corviknight", 60, 100)]);
    t.turn(2);
    assert_eq!(facts(&t, CORV), 0);
}

#[test]
fn leftovers_full_at_the_last_action_then_hurt_in_the_residual_records_nothing() {
    // Full when its own move came, then a residual loss (Leftovers runs before it): no fact.
    let mut t = T::new("gholdengo", "corviknight");
    t.turn(1);
    t.es(&[&mv("own", "gholdengo", "nastyplot"), &mv("opp", "corviknight", "roost"), r#"{"k":"cause","effect":"sandstorm","side":"opp","mon":"corviknight"}"#, &hp_opp("corviknight", 100, 94)]);
    t.turn(2);
    assert_eq!(facts(&t, CORV), 0);
}

#[test]
fn leftovers_fainted_or_left_records_nothing() {
    let mut t = hit_corviknight(60);
    t.es(&[&mv("own", "gholdengo", "shadowball"), &hp_opp("corviknight", 60, 0), &faint("opp", "corviknight"), &enter("opp", "garchomp")]);
    t.turn(2);
    assert_eq!(facts(&t, CORV), 0);
    assert_eq!(facts(&t, CHOMP), 0, "entered after the residual step");
    let mut t = T::new("gholdengo", "corviknight");
    t.turn(1);
    t.es(&[&mv("own", "gholdengo", "makeitrain"), &hp_opp("corviknight", 100, 60), &mv("opp", "corviknight", "uturn"), &hp_own("gholdengo", 162, 150), &withdraw("opp", "corviknight"), &enter("opp", "rotomwash")]);
    t.turn(2);
    // Its U-turn hit and no Life Orb row came before it left.
    assert_eq!(facts(&t, CORV), F_LIFE_ORB);
    assert_eq!(facts(&t, ROTOM), 0, "no action row after its entry");
}

#[test]
fn leftovers_after_a_return_needs_an_hp_row() {
    // Rotom hurt, then out before the end of the turn; back in, its HP may have changed silently
    // (Regenerator) until an HP row shows it.
    let mut t = T::new("gholdengo", "rotomwash");
    t.turn(1);
    t.es(&[&mv("own", "gholdengo", "makeitrain"), &hp_opp("rotomwash", 100, 50), &mv("opp", "rotomwash", "uturn"), &withdraw("opp", "rotomwash"), &enter("opp", "corviknight")]);
    t.turn(2);
    assert_eq!(facts(&t, ROTOM), 0);
    t.es(&[&withdraw("opp", "corviknight"), &enter("opp", "rotomwash"), &mv("own", "gholdengo", "nastyplot")]);
    t.turn(3);
    assert_eq!(facts(&t, ROTOM), 0, "HP unknown since it returned");
    t.es(&[&mv("own", "gholdengo", "shadowball"), &hp_opp("rotomwash", 50, 30)]);
    t.turn(4);
    // And at 30% it ate no Sitrus Berry.
    assert_eq!(facts(&t, ROTOM), F_LEFTOVERS | F_SITRUS);
}

#[test]
fn leftovers_under_magic_room_or_heal_block_records_nothing() {
    let mut t = hit_corviknight(60);
    t.e(r#"{"k":"field","effect":"magicroom","what":"start"}"#);
    t.turn(2);
    assert_eq!(facts(&t, CORV), 0);
    // The room ends in the residual step, after Leftovers would have run.
    t.es(&[&mv("own", "gholdengo", "nastyplot"), r#"{"k":"field","effect":"magicroom","what":"end"}"#]);
    t.turn(3);
    assert_eq!(facts(&t, CORV), 0);
    let mut t = hit_corviknight(60);
    t.e(&vol("opp", "corviknight", "healblock"));
    t.turn(2);
    assert_eq!(facts(&t, CORV), 0);
}

#[test]
fn leftovers_in_a_turn_with_a_gap_records_nothing() {
    let mut t = hit_corviknight(60);
    t.e(r#"{"k":"gap","what":"rows"}"#);
    t.turn(2);
    assert_eq!(facts(&t, CORV), 0);
}

#[test]
fn an_unread_row_in_an_earlier_turn_ends_item_facts() {
    // A Magic Room the log could not name may still be up: a later clean turn records nothing.
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    t.e(r#"{"k":"unread","text":"?"}"#);
    t.turn(2);
    t.es(&[&mv("opp", "garchomp", "earthquake"), &hp_own("gholdengo", 162, 60), r#"{"k":"result","how":"super"}"#, &mv("own", "gholdengo", "nastyplot")]);
    t.turn(3);
    assert_eq!(facts(&t, CHOMP), 0);
}

// ---------------------------------------------------------------------------------------------- Life Orb

#[test]
fn life_orb_silence_after_a_hit_is_recorded() {
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    t.es(&[&mv("opp", "garchomp", "earthquake"), &hp_own("gholdengo", 162, 60), r#"{"k":"result","how":"super"}"#, &mv("own", "gholdengo", "nastyplot")]);
    t.turn(2);
    assert_eq!(facts(&t, CHOMP), F_LIFE_ORB);
    // A move with a secondary effect: the Sheer Force fact.
    t.es(&[&mv("opp", "garchomp", "crunch"), &hp_own("gholdengo", 60, 20), &mv("own", "gholdengo", "nastyplot")]);
    t.turn(3);
    assert_eq!(facts(&t, CHOMP), F_LIFE_ORB | F_LIFE_ORB_SF);
    t.assert_clean();
}

#[test]
fn life_orb_row_is_a_reveal_not_a_fact() {
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    t.es(&[&mv("opp", "garchomp", "earthquake"), &hp_own("gholdengo", 162, 60), &item("opp", "garchomp", "lifeorb"), &hp_opp("garchomp", 100, 90), r#"{"k":"cause","effect":"lost_some_hp","side":"opp","mon":"garchomp"}"#]);
    t.turn(2);
    assert_eq!(facts(&t, CHOMP), 0);
    assert_eq!(t.opp(CHOMP as u8).item, ItemState::Held(cg_engine::sim::data::items::LIFEORB));
}

#[test]
fn life_orb_silence_cases_record_nothing() {
    let cases: [&[&str]; 6] = [
        // Missed, protected, a status move, a called move.
        &[&mv("opp", "garchomp", "earthquake"), r#"{"k":"miss","side":"opp","mon":"garchomp"}"#],
        &[&mv("own", "gholdengo", "protect"), &mv("opp", "garchomp", "earthquake"), r#"{"k":"protect","side":"own","mon":"gholdengo"}"#],
        &[&mv("opp", "garchomp", "swordsdance")],
        &[&mv("opp", "garchomp", "sleeptalk"), r#"{"k":"move","side":"opp","mon":"garchomp","move":"earthquake","called_by":"sleeptalk"}"#, &hp_own("gholdengo", 162, 60)],
        // Into our Substitute: no HP row of ours.
        &[&mv("opp", "garchomp", "earthquake"), r#"{"k":"volatile_hit","effect":"substitute","side":"own","mon":"gholdengo"}"#],
        // The user fainted (Rocky Helmet of ours took the rest).
        &[&mv("opp", "garchomp", "earthquake"), &hp_own("gholdengo", 162, 60), &faint("opp", "garchomp")],
    ];
    for (i, rows) in cases.iter().enumerate() {
        let mut t = T::new("gholdengo", "garchomp");
        t.turn(1);
        t.es(rows);
        t.turn(2);
        assert_eq!(facts(&t, CHOMP) & (F_LIFE_ORB | F_LIFE_ORB_SF), 0, "case {}", i);
    }
    // A Red Card dragged it out.
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    t.es(&[&mv("opp", "garchomp", "earthquake"), &hp_own("gholdengo", 162, 60), r#"{"k":"item","side":"own","mon":"gholdengo","item":"redcard","what":"used"}"#]);
    t.turn(2);
    assert_eq!(facts(&t, CHOMP) & (F_LIFE_ORB | F_LIFE_ORB_SF), 0);
}

// ---------------------------------------------------------------------------------------------- Rocky Helmet

#[test]
fn rocky_helmet_silence_after_our_contact_hit_is_recorded() {
    let mut t = T::new("garchomp", "corviknight");
    t.turn(1);
    t.es(&[&mv("own", "garchomp", "outrage"), &hp_opp("corviknight", 100, 70), &mv("opp", "corviknight", "roost"), &hp_opp("corviknight", 70, 100)]);
    t.turn(2);
    assert_eq!(facts(&t, CORV), F_ROCKY_HELMET);
}

#[test]
fn rocky_helmet_row_is_a_reveal_not_a_fact() {
    let mut t = T::new("garchomp", "corviknight");
    t.turn(1);
    t.es(&[&mv("own", "garchomp", "outrage"), &hp_opp("corviknight", 100, 70), &item("opp", "corviknight", "rockyhelmet"), &hp_own("garchomp", 183, 153)]);
    t.turn(2);
    assert_eq!(facts(&t, CORV) & F_ROCKY_HELMET, 0);
    assert_eq!(t.opp(CORV as u8).item, ItemState::Held(cg_engine::sim::data::items::ROCKYHELMET));
}

#[test]
fn rocky_helmet_silence_cases_record_nothing() {
    let cases: [&[&str]; 4] = [
        // Not a contact move.
        &[&mv("own", "garchomp", "earthquake"), &hp_opp("corviknight", 100, 90)],
        // Our attacker fainted in the move (another effect took it first).
        &[&mv("own", "garchomp", "outrage"), &hp_opp("corviknight", 100, 70), &hp_own("garchomp", 10, 0), &faint("own", "garchomp")],
        // The holder fainted.
        &[&mv("own", "garchomp", "outrage"), &hp_opp("corviknight", 100, 0), &faint("opp", "corviknight")],
        // Into its Substitute.
        &[&mv("own", "garchomp", "outrage"), r#"{"k":"volatile_hit","effect":"substitute","side":"opp","mon":"corviknight"}"#],
    ];
    for (i, rows) in cases.iter().enumerate() {
        let mut t = T::new("garchomp", "corviknight");
        t.turn(1);
        t.es(rows);
        t.turn(2);
        assert_eq!(facts(&t, CORV) & F_ROCKY_HELMET, 0, "case {}", i);
    }
    // Under Magic Room.
    let mut t = T::new("garchomp", "corviknight");
    t.turn(1);
    t.es(&[r#"{"k":"field","effect":"magicroom","what":"start"}"#, &mv("own", "garchomp", "outrage"), &hp_opp("corviknight", 100, 70)]);
    t.turn(2);
    assert_eq!(facts(&t, CORV) & F_ROCKY_HELMET, 0);
}

// ---------------------------------------------------------------------------------------------- Sitrus Berry

#[test]
fn sitrus_silence_at_half_hp_or_less_is_recorded() {
    // Our hit takes it to 40%, its own move comes: the berry would have been eaten before it.
    let mut t = hit_corviknight(40);
    assert_eq!(facts(&t, CORV) & F_SITRUS, 0, "pending until the turn's commit");
    t.turn(2);
    assert_eq!(facts(&t, CORV) & F_SITRUS, F_SITRUS);
    t.assert_clean();
    // Brought to 46% in the residual step: the turn's end closes the watch.
    let mut t = T::new("gholdengo", "corviknight");
    t.turn(1);
    t.es(&[&mv("own", "gholdengo", "makeitrain"), &hp_opp("corviknight", 100, 52), &mv("opp", "corviknight", "swordsdance"), r#"{"k":"cause","effect":"sandstorm","side":"opp","mon":"corviknight"}"#, &hp_opp("corviknight", 52, 46)]);
    t.turn(2);
    assert_eq!(facts(&t, CORV) & F_SITRUS, F_SITRUS);
}

#[test]
fn sitrus_row_is_a_reveal_not_a_fact() {
    let mut t = T::new("gholdengo", "corviknight");
    t.turn(1);
    t.es(&[&mv("own", "gholdengo", "makeitrain"), &hp_opp("corviknight", 100, 40), &item("opp", "corviknight", "sitrusberry"), &hp_opp("corviknight", 40, 65), &mv("opp", "corviknight", "roost")]);
    t.turn(2);
    assert_eq!(facts(&t, CORV) & F_SITRUS, 0);
    assert_eq!(t.opp(CORV as u8).item, ItemState::Gone(Some(cg_engine::sim::data::items::SITRUSBERRY)));
    // Eaten once: nothing more is read later.
    t.es(&[&mv("own", "gholdengo", "makeitrain"), &hp_opp("corviknight", 65, 30), &mv("opp", "corviknight", "roost")]);
    t.turn(3);
    assert_eq!(facts(&t, CORV) & F_SITRUS, 0);
}

#[test]
fn sitrus_silence_cases_record_nothing() {
    // Above the margin (50% may be the berry's threshold rounded); fainted; left before the next
    // action.
    let cases: [&[&str]; 3] = [
        &[&mv("own", "gholdengo", "makeitrain"), &hp_opp("corviknight", 100, 50), &mv("opp", "corviknight", "roost")],
        &[&mv("own", "gholdengo", "makeitrain"), &hp_opp("corviknight", 100, 0), &faint("opp", "corviknight")],
        &[&mv("own", "gholdengo", "makeitrain"), &hp_opp("corviknight", 100, 30), &withdraw("opp", "corviknight"), &enter("opp", "rotomwash")],
    ];
    for (i, rows) in cases.iter().enumerate() {
        let mut t = T::new("gholdengo", "corviknight");
        t.turn(1);
        t.es(rows);
        t.turn(2);
        assert_eq!(facts(&t, CORV) & F_SITRUS, 0, "case {}", i);
    }
    // Heal Block (the berry's TryHeal fails), Magic Room.
    for pre in [vol("opp", "corviknight", "healblock"), r#"{"k":"field","effect":"magicroom","what":"start"}"#.to_string()] {
        let mut t = T::new("gholdengo", "corviknight");
        t.turn(1);
        t.es(&[&pre, &mv("own", "gholdengo", "makeitrain"), &hp_opp("corviknight", 100, 30), &mv("opp", "corviknight", "roost")]);
        t.turn(2);
        assert_eq!(facts(&t, CORV) & F_SITRUS, 0, "{}", pre);
    }
    // Our Unnerve on the field.
    let mut team = team();
    team[0] = set("tyranitar", Some("leftovers"), "unnerve", ["crunch", "stoneedge", "earthquake", "protect"], 175);
    let mut t = T::from_team(team, [0, 1, 2], "tyranitar", "corviknight");
    t.turn(1);
    t.es(&[&mv("own", "tyranitar", "stoneedge"), &hp_opp("corviknight", 100, 30), &mv("opp", "corviknight", "roost")]);
    t.turn(2);
    assert_eq!(facts(&t, CORV) & F_SITRUS, 0, "Unnerve");
    t.assert_clean();
}

#[test]
fn sitrus_after_the_block_ends_records_nothing_in_that_stay() {
    // Our Unnerve leaves while it is at 30%: whether the game eats the berry then is not verified.
    let mut team = team();
    team[0] = set("tyranitar", Some("leftovers"), "unnerve", ["crunch", "stoneedge", "earthquake", "protect"], 175);
    let mut t = T::from_team(team, [0, 1, 2], "tyranitar", "corviknight");
    t.turn(1);
    t.es(&[&mv("own", "tyranitar", "stoneedge"), &hp_opp("corviknight", 100, 30), &mv("opp", "corviknight", "swordsdance")]);
    t.turn(2);
    t.es(&[&withdraw("own", "tyranitar"), &enter("own", "garchomp"), &mv("opp", "corviknight", "swordsdance")]);
    t.turn(3);
    t.es(&[&mv("own", "garchomp", "swordsdance"), &mv("opp", "corviknight", "swordsdance")]);
    t.turn(4);
    assert_eq!(facts(&t, CORV) & F_SITRUS, 0);
    t.assert_clean();
    // Magic Room ends while it is at 30%.
    let mut t = T::new("gholdengo", "corviknight");
    t.turn(1);
    t.es(&[r#"{"k":"field","effect":"magicroom","what":"start"}"#, &mv("own", "gholdengo", "makeitrain"), &hp_opp("corviknight", 100, 30), &mv("opp", "corviknight", "swordsdance"), r#"{"k":"field","effect":"magicroom","what":"end"}"#]);
    t.turn(2);
    t.es(&[&mv("own", "gholdengo", "nastyplot"), &mv("opp", "corviknight", "swordsdance")]);
    t.turn(3);
    assert_eq!(facts(&t, CORV) & F_SITRUS, 0);
    // A new stay reads again: out and back, then brought low with nothing in the way.
    t.es(&[&withdraw("opp", "corviknight"), &enter("opp", "rotomwash"), &mv("own", "gholdengo", "nastyplot")]);
    t.turn(4);
    t.es(&[&withdraw("opp", "rotomwash"), &enter("opp", "corviknight"), &mv("own", "gholdengo", "makeitrain"), &hp_opp("corviknight", 30, 20), &mv("opp", "corviknight", "swordsdance")]);
    t.turn(5);
    assert_eq!(facts(&t, CORV) & F_SITRUS, F_SITRUS);
}

// ---------------------------------------------------------------------------------------------- Focus Sash

#[test]
fn sash_silence_on_a_one_hit_ko_from_full_is_recorded() {
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    t.es(&[&mv("own", "gholdengo", "makeitrain"), r#"{"k":"crit"}"#, &hp_opp("garchomp", 100, 0), r#"{"k":"result","how":"super"}"#, &faint("opp", "garchomp"), &enter("opp", "corviknight")]);
    t.turn(2);
    assert_eq!(facts(&t, CHOMP) & F_SASH, F_SASH);
    t.assert_clean();
}

#[test]
fn sash_row_is_a_reveal_not_a_fact() {
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    t.es(&[&mv("own", "gholdengo", "makeitrain"), &hp_opp("garchomp", 100, 1), &item("opp", "garchomp", "focussash"), r#"{"k":"item","side":"opp","mon":"garchomp","item":"focussash","what":"used"}"#, &mv("opp", "garchomp", "earthquake")]);
    t.turn(2);
    assert_eq!(facts(&t, CHOMP) & F_SASH, 0);
    assert_eq!(t.opp(CHOMP as u8).item, ItemState::Gone(Some(cg_engine::sim::data::items::FOCUSSASH)));
}

#[test]
fn sash_silence_cases_record_nothing() {
    // Not surely at full HP: chip before (even healed back to 100%); a multi-hit move's first hit
    // did not KO; a status move; under Magic Room.
    let cases: [Vec<String>; 3] = [
        vec![mv("own", "gholdengo", "makeitrain"), hp_opp("garchomp", 100, 40), hp_opp("garchomp", 40, 0), r#"{"k":"hits","n":2}"#.to_string(), faint("opp", "garchomp")],
        vec![r#"{"k":"field","effect":"magicroom","what":"start"}"#.to_string(), mv("own", "gholdengo", "makeitrain"), hp_opp("garchomp", 100, 0), faint("opp", "garchomp")],
        vec![mv("own", "gholdengo", "makeitrain"), r#"{"k":"volatile_hit","effect":"substitute","side":"opp","mon":"garchomp"}"#.to_string(), mv("opp", "garchomp", "earthquake")],
    ];
    for (i, rows) in cases.iter().enumerate() {
        let mut t = T::new("gholdengo", "garchomp");
        t.turn(1);
        let r: Vec<&str> = rows.iter().map(|x| x.as_str()).collect();
        t.es(&r);
        t.turn(2);
        assert_eq!(facts(&t, CHOMP) & F_SASH, 0, "case {}", i);
    }
    // Chip before the KO; healed back to 100% after chip: still not surely full.
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    t.es(&[&mv("own", "gholdengo", "makeitrain"), &hp_opp("garchomp", 100, 75), &mv("opp", "garchomp", "swordsdance")]);
    t.turn(2);
    t.es(&[&mv("own", "gholdengo", "makeitrain"), &hp_opp("garchomp", 75, 0), &faint("opp", "garchomp")]);
    t.turn(3);
    assert_eq!(facts(&t, CHOMP) & F_SASH, 0);
    let mut t = T::new("gholdengo", "garchomp");
    t.turn(1);
    t.es(&[&mv("own", "gholdengo", "makeitrain"), &hp_opp("garchomp", 100, 90), &mv("opp", "garchomp", "roost"), &hp_opp("garchomp", 90, 100)]);
    t.turn(2);
    t.es(&[&mv("own", "gholdengo", "makeitrain"), &hp_opp("garchomp", 100, 0), &faint("opp", "garchomp")]);
    t.turn(3);
    assert_eq!(facts(&t, CHOMP) & F_SASH, 0);
}

/// Every item-effect fact has a name in `facts::fact_name`, and the item-effect facts are the last
/// fact bits.
#[test]
fn item_facts_have_names() {
    for (i, n) in NAMES.iter().enumerate() {
        assert_eq!(facts::fact_name(BIT0 + i), *n);
    }
    assert_eq!(facts::N_FACTS, BIT0 + NAMES.len());
}

#[test]
fn nothing_is_recorded_while_an_illusion_is_possible() {
    // Zoroark-Hisui disguised as Rotom-Heat takes our contact hit and faints: the rows were
    // Zoroark's.
    let mut t = T { b: Builder::new(), rec: vec![] };
    let pv = ["garchomp", "zoroarkhisui", "corviknight", "rotomheat", "dragonite", "ditto"].iter().map(|s| Some(s.to_string())).collect();
    t.input(Input::Msg(msg(Body::BattleStart { own_team: team(), opp_preview: pv })));
    t.input(Input::Picks(Picks { picks: vec![1, 0, 2] }));
    t.es(&[&enter("own", "garchomp"), &enter("opp", "rotomheat")]);
    t.turn(1);
    t.es(&[
        &mv("own", "garchomp", "outrage"),
        &hp_opp("rotomheat", 100, 0),
        r#"{"k":"volatile_end","side":"opp","mon":"zoroarkhisui","effect":"illusion"}"#,
        &faint("opp", "zoroarkhisui"),
        &enter("opp", "rotomheat"),
    ]);
    t.turn(2);
    for slot in 0..6 {
        assert_eq!(facts(&t, slot), 0, "slot {}", slot);
    }
}
