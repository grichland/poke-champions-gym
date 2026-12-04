//! Turn-order facts (`battle::speed`) as the Builder records them: both directions, every silence case, the
//! clean-battle rule (also through a live Session), the screen copy, a restart's replay, Illusion, Mega
//! forms and the slot limit.

mod common;
use battle::speed::{SpeedFact, SPEED_SLOTS};
use battle::*;
use cg_engine::sim::data::*;
use common::*;

const OWN_MOVE: &str = r#"{"k":"move","side":"own","mon":"gholdengo","move":"makeitrain"}"#;
const OPP_MOVE: &str = r#"{"k":"move","side":"opp","mon":"garchomp","move":"earthquake"}"#;

fn turn(n: u32) -> String {
    format!(r#"{{"k":"turn","n":{}}}"#, n)
}

/// Gholdengo (Choice Scarf, shown Speed 100: 150) against Garchomp, turn 1 with `rows`, then turn 2.
fn one_turn(rows: &[&str]) -> T {
    let mut t = T::new("gholdengo", "garchomp");
    t.e(&turn(1));
    t.es(rows);
    t.e(&turn(2));
    t
}

fn facts(t: &T) -> Vec<SpeedFact> {
    (0..6).flat_map(|i| t.b.battle.speed.of(i).copied().collect::<Vec<_>>()).collect()
}

#[test]
fn both_directions() {
    let t = one_turn(&[OPP_MOVE, OWN_MOVE]);
    let f = facts(&t);
    assert_eq!(f.len(), 1, "{:?}", t.b.anomalies);
    assert!(f[0].first);
    assert_eq!(f[0].ours, 150);
    assert_eq!(f[0].form, SpeciesId::from_id("garchomp").unwrap());
    assert_eq!(t.b.battle.speed.count(0), 1);
    let t = one_turn(&[OWN_MOVE, OPP_MOVE]);
    let f = facts(&t);
    assert_eq!(f.len(), 1);
    assert!(!f[0].first);
    // the context: stage, status, Tailwind, weather as they were before the first move
    let t = one_turn(&[
        r#"{"k":"boost","side":"opp","mon":"garchomp","stats":["spe"],"by":1}"#,
        r#"{"k":"side","side":"opp","effect":"tailwind","what":"start"}"#,
        OPP_MOVE,
        r#"{"k":"boost","side":"opp","mon":"garchomp","stats":["spe"],"by":1}"#,
        OWN_MOVE,
    ]);
    let f = facts(&t);
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].stage, 1);
    assert_ne!(f[0].flags & battle::speed::ff::TAILWIND, 0);
}

#[test]
fn nothing_until_the_next_turn() {
    let mut t = T::new("gholdengo", "garchomp");
    t.es(&[&turn(1), OPP_MOVE, OWN_MOVE]);
    assert!(facts(&t).is_empty());
    // never at the end of the battle
    t.e(r#"{"k":"end","result":"win"}"#);
    assert!(facts(&t).is_empty());
}

#[test]
fn silent_cases() {
    let cases: Vec<(&str, Vec<&str>)> = vec![
        ("a switch first", vec![r#"{"k":"withdraw","side":"opp","mon":"garchomp"}"#, r#"{"k":"enter","side":"opp","mon":"gengar"}"#, OWN_MOVE]),
        ("cant first", vec![r#"{"k":"cant","side":"opp","mon":"garchomp","reason":"par"}"#, OWN_MOVE]),
        ("only one moved", vec![OWN_MOVE, r#"{"k":"faint","side":"opp","mon":"garchomp"}"#]),
        ("a charge", vec![r#"{"k":"prepare","side":"opp","mon":"garchomp","move":"solarbeam"}"#, OWN_MOVE]),
        ("a called move", vec![r#"{"k":"move","side":"opp","mon":"garchomp","move":"earthquake","called_by":"copycat"}"#, OWN_MOVE]),
        ("Counter", vec![OWN_MOVE, r#"{"k":"move","side":"opp","mon":"garchomp","move":"counter"}"#]),
        ("Focus Punch", vec![OWN_MOVE, r#"{"k":"move","side":"opp","mon":"garchomp","move":"focuspunch"}"#]),
        ("Round", vec![r#"{"k":"move","side":"opp","mon":"garchomp","move":"round"}"#, OWN_MOVE]),
        ("Instruct", vec![OWN_MOVE, r#"{"k":"move","side":"opp","mon":"garchomp","move":"instruct"}"#]),
        ("Grassy Glide", vec![r#"{"k":"move","side":"opp","mon":"garchomp","move":"grassyglide"}"#, OWN_MOVE]),
        ("different priorities", vec![r#"{"k":"move","side":"opp","mon":"garchomp","move":"aquajet"}"#, OWN_MOVE]),
        ("a priority shown off the table", vec![r#"{"k":"move","side":"opp","mon":"garchomp","move":"earthquake","priority":1}"#, OWN_MOVE]),
        ("Quick Claw", vec![r#"{"k":"item","side":"opp","mon":"garchomp","item":"quickclaw","what":"activated"}"#, OPP_MOVE, OWN_MOVE]),
        ("Quick Draw", vec![r#"{"k":"ability","side":"opp","mon":"garchomp","ability":"quickdraw"}"#, OPP_MOVE, OWN_MOVE]),
        ("Encore mid-turn", vec![OWN_MOVE, r#"{"k":"volatile","side":"opp","mon":"garchomp","effect":"encore","detail":"earthquake"}"#, OPP_MOVE]),
        ("Trick Room", vec![r#"{"k":"field","effect":"trickroom","what":"start"}"#, OPP_MOVE, OWN_MOVE]),
        ("Transform", vec![r#"{"k":"transform","side":"opp","mon":"garchomp","into":"gholdengo"}"#, OPP_MOVE, OWN_MOVE]),
        ("a gap", vec![r#"{"k":"gap","what":"rows"}"#, OPP_MOVE, OWN_MOVE]),
        ("an unread row", vec![OPP_MOVE, r#"{"k":"unread","text":"?"}"#, OWN_MOVE]),
        ("an anomaly", vec![OPP_MOVE, r#"{"k":"move","side":"opp","mon":"garchomp","move":"notamove"}"#, OWN_MOVE]),
        ("confusion self-hit", vec![r#"{"k":"volatile_hit","side":"opp","mon":"garchomp","effect":"confusion"}"#, r#"{"k":"volatile_hit","side":"opp","mon":"garchomp","effect":"confusion_self_hit"}"#, OWN_MOVE]),
    ];
    for (name, rows) in cases {
        let t = one_turn(&rows);
        assert!(facts(&t).is_empty(), "{}: {:?}", name, facts(&t));
    }
    // a plain turn after Speed Swap, or after a gap, still gives nothing
    for first in [vec![r#"{"k":"move","side":"opp","mon":"garchomp","move":"speedswap"}"#, OWN_MOVE], vec![r#"{"k":"gap","what":"rows"}"#]] {
        let mut t = one_turn(&first);
        t.es(&[OPP_MOVE, OWN_MOVE, &turn(3)]);
        assert!(facts(&t).is_empty());
    }
}

#[test]
fn own_order_changers_are_silent() {
    // Prankster of ours, and Quick Claw of ours
    for (ability, item) in [("prankster", "leftovers"), ("keeneye", "quickclaw")] {
        let mut team = team();
        team[0] = set("sableye", Some(item), ability, ["shadowball", "recover", "willowisp", "foulplay"], 125);
        let mut t = T::from_team(team, [0, 1, 2], "sableye", "garchomp");
        t.es(&[&turn(1), OPP_MOVE, r#"{"k":"move","side":"own","mon":"sableye","move":"shadowball"}"#, &turn(2)]);
        assert!(facts(&t).is_empty(), "{}", ability);
    }
}

#[test]
fn illusion_keeps_quiet() {
    let mut t = T { b: Builder::new(), rec: vec![] };
    let preview: Vec<Option<String>> = ["garchomp", "zoroark", "corviknight", "rotomwash", "dragonite", "ditto"].iter().map(|s| Some(s.to_string())).collect();
    t.input(Input::Msg(msg(Body::BattleStart { own_team: team(), opp_preview: preview })));
    t.input(Input::Picks(Picks { picks: vec![0, 1, 2] }));
    t.es(&[r#"{"k":"enter","side":"own","mon":"gholdengo"}"#, r#"{"k":"enter","side":"opp","mon":"garchomp"}"#, &turn(1), OPP_MOVE, OWN_MOVE, &turn(2)]);
    assert!(facts(&t).is_empty());
    // after the Illusion user fainted too: what a disguise showed may sit on another Pokemon
    t.es(&[
        r#"{"k":"withdraw","side":"opp","mon":"garchomp"}"#,
        r#"{"k":"enter","side":"opp","mon":"zoroark"}"#,
        OWN_MOVE,
        r#"{"k":"faint","side":"opp","mon":"zoroark"}"#,
        r#"{"k":"enter","side":"opp","mon":"garchomp"}"#,
        &turn(3),
        OPP_MOVE,
        OWN_MOVE,
        &turn(4),
    ]);
    assert!(t.b.battle.sides[1].team[1].fainted);
    assert!(facts(&t).is_empty());
    // an ability its species cannot have (Regenerator read at a disguise's entry) does not rule it out
    t.b.battle.sides[1].team[1].base_ability = AbilityId::from_id("regenerator");
    assert!(battle::speed::illusion_possible(&t.b.battle));
    t.b.battle.sides[1].team[1].base_ability = AbilityId::from_id("illusion");
    assert!(battle::speed::illusion_possible(&t.b.battle));
}

#[test]
fn mega_form_and_replay() {
    let t = one_turn(&[r#"{"k":"mega","side":"opp","mon":"garchomp","form":"garchompmega"}"#, OPP_MOVE, OWN_MOVE]);
    let f = facts(&t);
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].form, SpeciesId::from_id("garchompmega").unwrap());
    // a restart rebuilds the same facts
    let again = Builder::rebuild(&t.rec);
    assert_eq!(again.battle.speed, t.b.battle.speed);
    assert_eq!(again.battle, t.b.battle);
}

#[test]
fn slots_keep_the_newest() {
    let mut t = T::new("gholdengo", "garchomp");
    for n in 1..=(SPEED_SLOTS as u32 + 2) {
        t.e(&turn(n));
        t.es(&[OPP_MOVE, OWN_MOVE]);
    }
    t.e(&turn(SPEED_SLOTS as u32 + 3));
    let f: Vec<SpeedFact> = t.b.battle.speed.of(0).copied().collect();
    assert_eq!(f.len(), SPEED_SLOTS);
    assert_eq!(f[0].turn, 3);
    assert_ne!(t.b.battle.speed.overflow & 1, 0);
}

#[test]
fn screen_copy_and_session() {
    use battle::json::Json;
    use battle::live::{Session, Step};
    let m = |body: Body| msg(body).to_json().to_string();
    let evs = |list: &[&str]| list.iter().map(|j| Event::from_json(&Json::parse(j).unwrap()).unwrap()).collect::<Vec<_>>();
    let run = |screen: bool, gap: bool| -> Session {
        let mut s = Session::new();
        let preview = ["garchomp", "gengar", "corviknight", "rotomwash", "dragonite", "ditto"].iter().map(|x| Some(x.to_string())).collect();
        s.handle_text(&m(Body::BattleStart { own_team: team(), opp_preview: preview }));
        s.handle_text(&m(Body::PreviewRequest { deadline_ms: None }));
        s.answer_picks(&[0, 1, 2], "t");
        let start = [r#"{"k":"turn","n":1}"#, r#"{"k":"enter","side":"own","mon":"gholdengo"}"#, r#"{"k":"enter","side":"opp","mon":"garchomp"}"#];
        s.handle_text(&m(Body::Events { events: evs(&start), fallback: None }));
        let r = s.handle_text(&m(Body::DecisionRequest { seq: 1, kind: ReqKind::Turn, deadline_ms: None, refused: None, retry: false, screen_offer: None }));
        assert!(matches!(r, Step::Ask(_)));
        s.answer(0, "t");
        if screen {
            // provisional messages of the turn: never a fact
            s.handle_text(&m(Body::ScreenMessages { turn: 1, events: evs(&[OPP_MOVE, OWN_MOVE]) }));
        }
        let mut rows = vec![OPP_MOVE, OWN_MOVE];
        if gap {
            rows.insert(0, r#"{"k":"gap","what":"rows"}"#);
        }
        rows.push(r#"{"k":"turn","n":2}"#);
        s.handle_text(&m(Body::Events { events: evs(&rows), fallback: None }));
        s
    };
    let plain = run(false, false);
    assert_eq!((0..6).map(|i| plain.builder.battle.speed.count(i)).sum::<usize>(), 1);
    let shown = run(true, false);
    assert_eq!(shown.builder.battle.speed, plain.builder.battle.speed);
    let dirty = run(false, true);
    assert_eq!((0..6).map(|i| dirty.builder.battle.speed.count(i)).sum::<usize>(), 0);
    let _ = AbilityId::NONE;
}
