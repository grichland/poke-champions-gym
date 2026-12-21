//! Tests of the evidence facts (`battle::facts`): the Choice fact and the entry announcements, each
//! where it is recorded and in each case where it stays silent; the clean-log guard through a live
//! `Session`; and a `screen_messages` copy, which records nothing.

mod common;
use battle::facts::*;
use battle::json::Json;
use battle::live::Session;
use battle::*;
use common::*;

/// The opposing preview: six species, none of which can have Illusion.
const OPP: [&str; 6] = ["garchomp", "gyarados", "tyranitar", "kingambit", "rotomwash", "dragonite"];
// Preview indices of the opposing species whose facts the tests read.
const GARCHOMP: usize = 0;
const GYARADOS: usize = 1;
const TYRANITAR: usize = 2;
const KINGAMBIT: usize = 3;

/// Returns the fact bit of the entry announcement named `name`.
fn bit(name: &str) -> u32 {
    entry_bit(ENTRY.iter().position(|x| x.name == name).expect(name))
}

/// Applies `body` as a message to the builder.
fn input(t: &mut T, body: Body) {
    t.input(Input::Msg(msg(body)));
}

/// Applies a turn `decision_request` with sequence number 1.
fn request(t: &mut T) {
    input(t, Body::DecisionRequest { seq: 1, kind: ReqKind::Turn, deadline_ms: None, refused: None, retry: false, screen_offer: None });
}

/// Starts a battle against `preview` with picks [0, 1, 2]: turn 1, their lead `opp` and then ours
/// entering (the order in which the controller writes them), `rows`, then the turn 1 request.
fn lead(preview: [&str; 6], opp: &str, rows: &[&str]) -> T {
    let mut t = T { b: Builder::new(), rec: vec![] };
    input(&mut t, Body::BattleStart { own_team: team(), opp_preview: preview.iter().map(|s| Some(s.to_string())).collect() });
    t.input(Input::Picks(Picks { picks: vec![0, 1, 2] }));
    t.turn(1);
    t.e(&format!(r#"{{"k":"enter","side":"opp","mon":"{}"}}"#, opp));
    t.e(r#"{"k":"enter","side":"own","mon":"gholdengo"}"#);
    t.es(rows);
    request(&mut t);
    t
}

/// Returns the fact bits recorded for the opposing Pokemon at preview index `slot`.
fn facts(t: &T, slot: usize) -> u32 {
    t.bt().facts.mons[slot]
}

/// Has their lead use `a` in turn 1 and `b` in turn 2, with the rows of `between` after the first
/// move and the rows of `with` after the second. Returns the lead's facts once turn 3 has begun,
/// and the test state.
fn two_moves(lead_mon: &str, a: &str, between: &[&str], b: &str, with: &[&str]) -> (u32, T) {
    let mut t = lead(OPP, lead_mon, &[]);
    t.e(&mv("opp", lead_mon, a));
    t.es(between);
    t.turn(2);
    request(&mut t);
    t.e(&mv("opp", lead_mon, b));
    t.es(with);
    let slot = OPP.iter().position(|x| *x == lead_mon).unwrap();
    let pending = facts(&t, slot);
    t.turn(3);
    assert_eq!(pending & F_CHOICE_LOCK, 0, "recorded only at the end of the turn");
    (facts(&t, slot), t)
}

/// Two different moves chosen in one stay on the field prove that the Pokemon holds no Choice item.
#[test]
fn two_moves_in_a_stay_record_the_choice_fact() {
    let (f, t) = two_moves("garchomp", "earthquake", &[], "dragonclaw", &[]);
    t.assert_clean();
    assert_ne!(f & F_CHOICE_LOCK, 0);
    // The same move twice, or one move per stay.
    assert_eq!(two_moves("garchomp", "earthquake", &[], "earthquake", &[]).0 & F_CHOICE_LOCK, 0);
    let (f, _) = two_moves(
        "garchomp",
        "earthquake",
        &[r#"{"k":"withdraw","side":"opp","mon":"garchomp"}"#, r#"{"k":"enter","side":"opp","mon":"gyarados"}"#, r#"{"k":"withdraw","side":"opp","mon":"gyarados"}"#, r#"{"k":"enter","side":"opp","mon":"garchomp"}"#],
        "dragonclaw",
        &[],
    );
    assert_eq!(f & F_CHOICE_LOCK, 0, "a switch starts a new stay");
}

/// The Choice fact is not recorded when the second move was not freely chosen, when the item or the
/// ability may have changed or stopped working, or when the log is not clean.
#[test]
fn the_choice_fact_stays_silent() {
    let none = |between: &[&str], b: &str, with: &[&str], why: &str| {
        let (f, _) = two_moves("garchomp", "earthquake", between, b, with);
        assert_eq!(f & F_CHOICE_LOCK, 0, "{}", why);
    };
    // A move called by another (Sleep Talk's) is not chosen; nor is one an ability used (Dancer).
    let (f, _) = two_moves("garchomp", "sleeptalk", &[&mv("opp", "garchomp", "earthquake")], "sleeptalk", &[&mv("opp", "garchomp", "dragonclaw")]);
    assert_eq!(f & F_CHOICE_LOCK, 0, "called moves");
    none(&[r#"{"k":"ability","side":"opp","mon":"garchomp","ability":"dancer"}"#, &mv("opp", "garchomp", "swordsdance")], "earthquake", &[], "Dancer");
    none(&[], "struggle", &[], "Struggle");
    none(&[], "dragonclaw", &[r#"{"k":"cant","reason":"nopp"}"#], "a move a nopp row undid");
    none(&[&vol("opp", "garchomp", "encore")], "dragonclaw", &[], "Encore");
    none(&[&vol("opp", "garchomp", "gastroacid")], "dragonclaw", &[], "Gastro Acid");
    none(&[r#"{"k":"item","side":"opp","mon":"garchomp","item":"leftovers","what":"activated"}"#], "dragonclaw", &[], "its item shown");
    none(&[r#"{"k":"field","effect":"magicroom","what":"start"}"#], "dragonclaw", &[], "Magic Room");
    none(&[r#"{"k":"transform","side":"opp","mon":"garchomp","into":"gholdengo"}"#], "shadowball", &[], "Transform");
    none(&[r#"{"k":"ability_change","side":"opp","mon":"garchomp","from":"roughskin","to":"klutz"}"#], "dragonclaw", &[], "an ability change (Skill Swap, Trace)");
    none(&[r#"{"k":"mega_stone","side":"opp","mon":"garchomp","stone":"garchompite"}"#, r#"{"k":"mega","side":"opp","mon":"garchomp","form":"garchompmega"}"#], "dragonclaw", &[], "Mega Evolution");
    // A log that is not clean: a gap, an unread row or an anomaly in the turn.
    none(&[], "dragonclaw", &[r#"{"k":"gap","what":"rows"}"#], "a gap");
    none(&[], "dragonclaw", &[r#"{"k":"unread","text":"?"}"#], "an unread row");
    none(&[], "dragonclaw", &[&mv("opp", "dragonite", "extremespeed")], "an anomaly");
    // ... or in an earlier turn of the stay.
    none(&[r#"{"k":"unread","text":"?"}"#], "dragonclaw", &[], "an unread row earlier in the stay");
}

/// After a calling move, a later row of a different move may be the called move going on, so no
/// Choice fact is recorded.
#[test]
fn a_calling_move_ends_the_choice_reading() {
    let prepare = r#"{"k":"prepare","side":"opp","mon":"garchomp"}"#;
    let fail = r#"{"k":"fail","side":"opp","mon":"garchomp"}"#;
    // A Choice holder locked into Copycat: the called charge move's release, as the controller
    // writes it.
    let (f, t) = two_moves("garchomp", "copycat", &[&mv("opp", "garchomp", "solarbeam"), prepare], "solarbeam", &[]);
    t.assert_clean();
    assert_eq!(f & F_CHOICE_LOCK, 0, "a called charge move's release");
    // ... and the next turn of a called locking move (the Choice lock fails it).
    let (f, t) = two_moves("garchomp", "copycat", &[&mv("opp", "garchomp", "outrage")], "outrage", &[fail]);
    t.assert_clean();
    assert_eq!(f & F_CHOICE_LOCK, 0, "a called locking move's next turn");
    let (f, _) = two_moves("garchomp", "sleeptalk", &[&mv("opp", "garchomp", "outrage")], "outrage", &[]);
    assert_eq!(f & F_CHOICE_LOCK, 0, "Sleep Talk's locking move");
    // Its own charge move: the release is the same move.
    let (f, _) = two_moves("garchomp", "solarbeam", &[prepare], "solarbeam", &[]);
    assert_eq!(f & F_CHOICE_LOCK, 0);
}

/// While a species that can have Illusion may still be disguised, no fact is recorded for any
/// opposing Pokemon.
#[test]
fn a_possible_illusion_silences_every_fact() {
    let mut p = OPP;
    p[5] = "zoroarkhisui";
    let mut t = lead(p, "garchomp", &[]);
    t.e(&mv("opp", "garchomp", "earthquake"));
    t.turn(2);
    t.e(&mv("opp", "garchomp", "dragonclaw"));
    t.turn(3);
    assert_eq!(facts(&t, GARCHOMP), 0, "{:b}", facts(&t, GARCHOMP));
    // Once it fainted the others are read again.
    let mut t = lead(p, "garchomp", &[]);
    t.e(r#"{"k":"withdraw","side":"opp","mon":"garchomp"}"#);
    t.e(r#"{"k":"enter","side":"opp","mon":"zoroarkhisui"}"#);
    t.e(r#"{"k":"faint","side":"opp","mon":"zoroarkhisui"}"#);
    t.turn(2);
    t.e(r#"{"k":"enter","side":"opp","mon":"gyarados"}"#);
    t.turn(3);
    assert_ne!(facts(&t, GYARADOS) & bit("intimidate"), 0);
}

/// A lead that enters with no announcement row gets the fact of every announcement that would have
/// shown; an announcement that did show, or that could not have, gives no fact.
#[test]
fn a_silent_lead_rules_out_the_announcements() {
    let t = lead(OPP, "gyarados", &[]);
    t.assert_clean();
    let f = facts(&t, GYARADOS);
    for name in ["intimidate", "pressure", "moldbreaker", "slowstart", "frisk", "sandstream", "drizzle", "drought", "snowwarning", "grassysurge", "psychicsurge", "airballoon"] {
        assert_ne!(f & bit(name), 0, "{}", name);
    }
    // None of theirs fainted; no terrain up for a Seed.
    for name in ["supremeoverlord", "psychicseed", "grassyseed"] {
        assert_eq!(f & bit(name), 0, "{}", name);
    }
    assert_eq!(f & F_CHOICE_LOCK, 0);
    // What it showed is not ruled out.
    let t = lead(OPP, "gyarados", &[r#"{"k":"ability","side":"opp","mon":"gyarados","ability":"intimidate"}"#, r#"{"k":"boost","side":"own","mon":"gholdengo","stats":["atk"],"by":-1}"#]);
    assert_eq!(facts(&t, GYARADOS), bit("airballoon"), "its ability shown: no ability fact; its item not shown: Air Balloon");
    let t = lead(OPP, "tyranitar", &[r#"{"k":"ability","side":"opp","mon":"tyranitar","ability":"sandstream"}"#, r#"{"k":"weather","weather":"sandstorm","what":"start"}"#]);
    assert_eq!(facts(&t, TYRANITAR) & bit("sandstream"), 0);
    // A weather row alone shows the setter (the controller may write no ability row).
    let mut t = lead(OPP, "garchomp", &[]);
    t.e(&mv("own", "gholdengo", "makeitrain"));
    t.e(r#"{"k":"withdraw","side":"opp","mon":"garchomp"}"#);
    t.e(r#"{"k":"enter","side":"opp","mon":"tyranitar"}"#);
    t.e(r#"{"k":"weather","weather":"sandstorm","what":"start"}"#);
    t.turn(2);
    assert_eq!(facts(&t, TYRANITAR) & bit("sandstream"), 0);
    assert_ne!(facts(&t, TYRANITAR) & bit("intimidate"), 0);
    let t = lead(OPP, "rotomwash", &[r#"{"k":"item","side":"opp","mon":"rotomwash","item":"airballoon","what":"activated"}"#]);
    assert_eq!(facts(&t, 4) & bit("airballoon"), 0);
    // Our item used up in the same batch (our Seed on our terrain) may be gone before Frisk acts.
    let t = lead(OPP, "garchomp", &[r#"{"k":"item","side":"own","mon":"gholdengo","item":"choicescarf","what":"used"}"#]);
    assert_eq!(facts(&t, GARCHOMP) & bit("frisk"), 0);
    // Frisk's row names the frisker as `of`.
    let t = lead(OPP, "garchomp", &[r#"{"k":"item","side":"own","mon":"gholdengo","item":"choicescarf","what":"found","of":{"side":"opp","mon":"garchomp"}}"#]);
    assert_eq!(facts(&t, GARCHOMP) & bit("frisk"), 0);
}

/// Has their lead Garchomp switch to `to`, or be dragged out for it when `forced`, with the rows of
/// `before` ahead of the switch in turn 1 and the rows of `after` behind the entry. Returns the
/// facts of `to` once turn 2 has begun.
fn switch_in(to: &str, before: &[&str], forced: bool, after: &[&str]) -> u32 {
    let mut t = lead(OPP, "garchomp", &[]);
    t.es(before);
    if forced {
        t.e(&format!(r#"{{"k":"enter","side":"opp","mon":"{}","forced":true}}"#, to));
    } else {
        t.e(r#"{"k":"withdraw","side":"opp","mon":"garchomp"}"#);
        t.e(&format!(r#"{{"k":"enter","side":"opp","mon":"{}"}}"#, to));
    }
    t.es(after);
    t.turn(2);
    facts(&t, OPP.iter().position(|x| *x == to).unwrap())
}

/// An entry gives a fact only for an announcement the engine would have written in that situation.
#[test]
fn entry_facts_stay_silent_where_the_engine_writes_no_row() {
    // A switch by choice: read.
    assert_ne!(switch_in("gyarados", &[], false, &[]) & bit("intimidate"), 0);
    // A drag, and an entry whose Pokemon fainted or changed ability before acting.
    assert_eq!(switch_in("gyarados", &[&mv("own", "gholdengo", "makeitrain")], true, &[]), 0, "a drag");
    assert_eq!(switch_in("gyarados", &[], false, &[r#"{"k":"faint","side":"opp","mon":"gyarados"}"#]), 0, "fainted on entry");
    assert_eq!(switch_in("gyarados", &[], false, &[r#"{"k":"ability_change","side":"opp","mon":"gyarados","from":"intimidate","to":"moxie"}"#]), 0, "ability changed");
    // Weather or terrain already up: their setter writes nothing.
    let sand = [r#"{"k":"weather","weather":"sandstorm","what":"start"}"#];
    let f = switch_in("tyranitar", &sand, false, &[]);
    assert_eq!(f & bit("sandstream"), 0);
    assert_ne!(f & bit("drizzle"), 0);
    let psy = [r#"{"k":"field","effect":"psychicterrain","what":"start"}"#];
    let f = switch_in("gyarados", &psy, false, &[]);
    assert_eq!(f & bit("psychicsurge"), 0);
    // A Seed acts only on its terrain, and is ruled out only when the terrain stayed through the
    // entry.
    assert_ne!(f & bit("psychicseed"), 0);
    assert_eq!(f & bit("grassyseed"), 0);
    assert_eq!(switch_in("gyarados", &psy, false, &[r#"{"k":"field","effect":"psychicterrain","what":"end"}"#]) & bit("psychicseed"), 0);
    // Gravity or Magic Room: no Air Balloon row.
    assert_eq!(switch_in("gyarados", &[r#"{"k":"field","effect":"gravity","what":"start"}"#], false, &[]) & bit("airballoon"), 0);
    assert_eq!(switch_in("gyarados", &[r#"{"k":"field","effect":"magicroom","what":"start"}"#], false, &[]) & bit("airballoon"), 0);
    // Its item shown before: not the item it brought any more.
    let mut t = lead(OPP, "gyarados", &[]);
    t.e(r#"{"k":"item","side":"opp","mon":"gyarados","item":"leftovers","what":"activated"}"#);
    t.e(r#"{"k":"withdraw","side":"opp","mon":"gyarados"}"#);
    t.e(r#"{"k":"enter","side":"opp","mon":"garchomp"}"#);
    t.e(r#"{"k":"withdraw","side":"opp","mon":"garchomp"}"#);
    t.e(r#"{"k":"enter","side":"opp","mon":"gyarados"}"#);
    let before = facts(&t, GYARADOS);
    t.turn(2);
    assert_eq!(facts(&t, GYARADOS), before | (facts(&t, GYARADOS) & !bit("airballoon") & !bit("intimidate")) | (facts(&t, GYARADOS) & bit("intimidate")));
    // Supreme Overlord only after one of theirs fainted.
    assert_eq!(switch_in("kingambit", &[], false, &[]) & bit("supremeoverlord"), 0);
    let mut t = lead(OPP, "garchomp", &[]);
    t.e(r#"{"k":"faint","side":"opp","mon":"garchomp"}"#);
    t.turn(2);
    t.e(r#"{"k":"enter","side":"opp","mon":"kingambit"}"#);
    t.turn(3);
    assert_ne!(facts(&t, KINGAMBIT) & bit("supremeoverlord"), 0);
    // A Mega Evolved Pokemon coming back: its form's ability, not the one it brought.
    let mut t = lead(OPP, "garchomp", &[]);
    t.e(r#"{"k":"mega_stone","side":"opp","mon":"garchomp","stone":"garchompite"}"#);
    t.e(r#"{"k":"mega","side":"opp","mon":"garchomp","form":"garchompmega"}"#);
    t.e(r#"{"k":"withdraw","side":"opp","mon":"garchomp"}"#);
    t.e(r#"{"k":"enter","side":"opp","mon":"gyarados"}"#);
    t.e(r#"{"k":"withdraw","side":"opp","mon":"gyarados"}"#);
    let lead_facts = facts(&t, GARCHOMP);
    t.e(r#"{"k":"enter","side":"opp","mon":"garchomp"}"#);
    t.turn(2);
    assert_eq!(facts(&t, GARCHOMP), lead_facts);
}

/// Intimidate and Frisk are ruled out only when our Pokemon was on the field as theirs entered.
#[test]
fn intimidate_needs_ours_on_the_field() {
    // Their pivot brings it in while ours has fainted: it entered alone, ours came at the end of
    // the turn.
    let mut t = lead(OPP, "garchomp", &[]);
    t.e(&mv("opp", "garchomp", "uturn"));
    t.e(&hp_own("gholdengo", 162, 0));
    t.e(r#"{"k":"faint","side":"own","mon":"gholdengo"}"#);
    t.e(r#"{"k":"withdraw","side":"opp","mon":"garchomp","pivot":true}"#);
    t.e(r#"{"k":"enter","side":"opp","mon":"gyarados"}"#);
    t.e(r#"{"k":"enter","side":"own","mon":"garchomp"}"#);
    t.turn(2);
    let f = facts(&t, GYARADOS);
    assert_eq!(f & (bit("intimidate") | bit("frisk")), 0, "{:b}", f);
    assert_ne!(f & bit("pressure"), 0);
    // Both replacing fainted Pokemon: one batch, ours is there for its handlers.
    let mut t = lead(OPP, "garchomp", &[]);
    t.e(r#"{"k":"faint","side":"opp","mon":"garchomp"}"#);
    t.e(r#"{"k":"faint","side":"own","mon":"gholdengo"}"#);
    t.e(r#"{"k":"enter","side":"opp","mon":"gyarados"}"#);
    t.e(r#"{"k":"enter","side":"own","mon":"garchomp"}"#);
    t.turn(2);
    assert_ne!(facts(&t, GYARADOS) & bit("intimidate"), 0);
}

/// After a `gap` row no fact is recorded for the rest of the battle.
#[test]
fn a_gap_ends_all_recording() {
    let mut t = lead(OPP, "garchomp", &[r#"{"k":"gap","what":"rows"}"#]);
    t.turn(2);
    t.e(r#"{"k":"withdraw","side":"opp","mon":"garchomp"}"#);
    t.e(r#"{"k":"enter","side":"opp","mon":"gyarados"}"#);
    t.turn(3);
    assert_eq!(t.bt().facts.mons, [0; 6]);
}

#[test]
fn an_unread_row_ends_all_recording() {
    // An unread row (a Magic Room the log could not name) in turn 1: a clean entry and two moves
    // later record nothing.
    for bad in [r#"{"k":"unread","text":"?"}"#, r#"{"k":"gap","what":"rows"}"#, &mv("opp", "dragonite", "extremespeed")] {
        let mut t = lead(OPP, "garchomp", &[]);
        t.e(bad);
        t.turn(2);
        t.e(r#"{"k":"withdraw","side":"opp","mon":"garchomp"}"#);
        t.e(r#"{"k":"enter","side":"opp","mon":"gyarados"}"#);
        t.turn(3);
        t.e(&mv("opp", "gyarados", "waterfall"));
        t.turn(4);
        t.e(&mv("opp", "gyarados", "earthquake"));
        t.turn(5);
        assert_eq!(t.bt().facts.mons[GYARADOS], 0, "{}", bad);
        // What was committed before stays.
        assert_ne!(t.bt().facts.mons[GARCHOMP] & bit("intimidate"), 0, "{}", bad);
    }
}

/// Serialises `body` as the JSON text of a message.
fn session_msg(body: Body) -> String {
    msg(body).to_json().to_string()
}

/// Builds the JSON text of an `events` message from the JSON texts of its events.
fn events(list: &[&str]) -> String {
    let evs = list.iter().map(|j| Event::from_json(&Json::parse(j).unwrap()).unwrap()).collect();
    session_msg(Body::Events { events: evs, fallback: None })
}

/// Builds the JSON text of a `decision_request` with no optional field set.
fn live_request(seq: i64, kind: ReqKind) -> String {
    session_msg(Body::DecisionRequest { seq, kind, deadline_ms: None, refused: None, retry: false, screen_offer: None })
}

/// Through a live `Session`, a turn with an unread row or a gap records no fact, the facts of
/// earlier clean turns stay, and a restart rebuilds the same facts from the messages.
#[test]
fn the_clean_log_guard_holds_in_a_live_session() {
    let start = session_msg(Body::BattleStart { own_team: team(), opp_preview: OPP.iter().map(|s| Some(s.to_string())).collect() });
    let play = |turn2: &[&str]| {
        let mut s = Session::new();
        s.handle_text(&start);
        s.handle_text(&session_msg(Body::PreviewRequest { deadline_ms: None }));
        s.answer_picks(&[0, 1, 2], "t");
        s.handle_text(&events(&[r#"{"k":"turn","n":1}"#, r#"{"k":"enter","side":"opp","mon":"gyarados"}"#, r#"{"k":"enter","side":"own","mon":"gholdengo"}"#]));
        s.handle_text(&live_request(1, ReqKind::Turn));
        s.answer(1, "t");
        s.handle_text(&events(&[&mv("own", "gholdengo", "makeitrain"), &mv("opp", "gyarados", "waterfall"), r#"{"k":"turn","n":2}"#]));
        s.handle_text(&live_request(2, ReqKind::Turn));
        s.answer(2, "t");
        let mut rows: Vec<&str> = turn2.to_vec();
        rows.push(r#"{"k":"turn","n":3}"#);
        s.handle_text(&events(&rows));
        s
    };
    let clean = play(&[&mv("opp", "gyarados", "earthquake")]);
    assert_ne!(clean.battle().facts.mons[GYARADOS] & F_CHOICE_LOCK, 0);
    assert_ne!(clean.battle().facts.mons[GYARADOS] & bit("intimidate"), 0, "the lead's entry, read at the turn 1 request");
    for bad in [r#"{"k":"unread","text":"?"}"#, r#"{"k":"gap","what":"rows"}"#] {
        let s = play(&[&mv("opp", "gyarados", "earthquake"), bad]);
        assert_eq!(s.battle().facts.mons[GYARADOS] & F_CHOICE_LOCK, 0, "{}", bad);
        assert_ne!(s.battle().facts.mons[GYARADOS] & bit("intimidate"), 0, "facts of clean turns before stay");
    }
    // A restart rebuilds the same facts from the messages.
    let mut s = play(&[&mv("opp", "gyarados", "earthquake")]);
    let before = *s.battle();
    s.handle_text(&start);
    s.handle_text(&session_msg(Body::PreviewRequest { deadline_ms: None }));
    s.handle_text(&events(&[r#"{"k":"turn","n":1}"#, r#"{"k":"enter","side":"opp","mon":"gyarados"}"#, r#"{"k":"enter","side":"own","mon":"gholdengo"}"#]));
    s.handle_text(&live_request(1, ReqKind::Turn));
    s.handle_text(&events(&[&mv("own", "gholdengo", "makeitrain"), &mv("opp", "gyarados", "waterfall"), r#"{"k":"turn","n":2}"#]));
    s.handle_text(&live_request(2, ReqKind::Turn));
    s.handle_text(&events(&[&mv("opp", "gyarados", "earthquake"), r#"{"k":"turn","n":3}"#]));
    assert_eq!(s.battle().facts, before.facts);
}

#[test]
fn a_screen_offer_disagreement_leaves_the_battle_clean() {
    // The screen offers a move the Battle does not hold legal for ours: a Session note about our
    // own move list, not an anomaly; their facts are still recorded on later turns.
    let start = session_msg(Body::BattleStart { own_team: team(), opp_preview: OPP.iter().map(|s| Some(s.to_string())).collect() });
    let mut s = Session::new();
    s.handle_text(&start);
    s.handle_text(&session_msg(Body::PreviewRequest { deadline_ms: None }));
    s.answer_picks(&[0, 1, 2], "t");
    s.handle_text(&events(&[r#"{"k":"turn","n":1}"#, r#"{"k":"enter","side":"opp","mon":"gyarados"}"#, r#"{"k":"enter","side":"own","mon":"gholdengo"}"#]));
    let offer = Json::parse(r#"{"moves":["hyperbeam","makeitrain"]}"#).unwrap();
    s.handle_text(&session_msg(Body::DecisionRequest { seq: 1, kind: ReqKind::Turn, deadline_ms: None, refused: None, retry: false, screen_offer: Some(offer) }));
    s.answer(1, "t");
    assert!(s.notes.iter().any(|n| n.what.contains("screen_offer move hyperbeam not in the legal set")), "{:?}", s.notes.iter().map(|n| &n.what).collect::<Vec<_>>());
    s.handle_text(&events(&[&mv("own", "gholdengo", "makeitrain"), &mv("opp", "gyarados", "waterfall"), r#"{"k":"turn","n":2}"#]));
    s.handle_text(&live_request(2, ReqKind::Turn));
    s.answer(2, "t");
    s.handle_text(&events(&[&mv("opp", "gyarados", "earthquake"), r#"{"k":"turn","n":3}"#]));
    assert_eq!(s.battle().anomalies, 0);
    assert_ne!(s.battle().facts.mons[GYARADOS] & bit("intimidate"), 0);
    assert_ne!(s.battle().facts.mons[GYARADOS] & F_CHOICE_LOCK, 0);
}

/// The events of a `screen_messages` message go to a copy of the Battle and record no fact in the
/// real one.
#[test]
fn a_screen_messages_copy_records_nothing() {
    let mut s = Session::new();
    s.handle_text(&session_msg(Body::BattleStart { own_team: team(), opp_preview: OPP.iter().map(|s| Some(s.to_string())).collect() }));
    s.handle_text(&session_msg(Body::PreviewRequest { deadline_ms: None }));
    s.answer_picks(&[0, 1, 2], "t");
    s.handle_text(&events(&[r#"{"k":"turn","n":1}"#, r#"{"k":"enter","side":"opp","mon":"garchomp"}"#, r#"{"k":"enter","side":"own","mon":"gholdengo"}"#]));
    s.handle_text(&live_request(1, ReqKind::Turn));
    s.answer(1, "t");
    s.handle_text(&events(&[&mv("opp", "garchomp", "earthquake"), &mv("own", "gholdengo", "makeitrain"), r#"{"k":"turn","n":2}"#]));
    s.handle_text(&live_request(2, ReqKind::Turn));
    s.answer(2, "t");
    let real = s.builder.battle.facts;
    // Turn 2 read on screen: a second move of theirs, our faint, a replacement of theirs in the
    // copy.
    let screen = session_msg(Body::ScreenMessages {
        turn: 2,
        events: [mv("opp", "garchomp", "dragonclaw"), r#"{"k":"faint","side":"own","mon":"gholdengo"}"#.to_string()]
            .iter()
            .map(|j| Event::from_json(&Json::parse(j).unwrap()).unwrap())
            .collect(),
    });
    s.handle_text(&screen);
    assert!(s.screen.is_some());
    s.handle_text(&live_request(3, ReqKind::Replace));
    assert_eq!(s.battle().facts, real, "the copy took no fact");
    s.answer(3, "t");
    assert_eq!(s.builder.battle.facts, real);
    // The turn's rows drop the copy; the Battle reads them as usual.
    s.handle_text(&events(&[&mv("opp", "garchomp", "dragonclaw"), &hp_own("gholdengo", 162, 0), r#"{"k":"faint","side":"own","mon":"gholdengo"}"#, r#"{"k":"enter","side":"own","mon":"garchomp"}"#, r#"{"k":"turn","n":3}"#]));
    assert!(s.screen.is_none());
    assert_ne!(s.battle().facts.mons[GARCHOMP] & F_CHOICE_LOCK, 0);
}
