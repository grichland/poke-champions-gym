//! Damage facts (`battle::facts_damage`, 0.9.0.dev13) as the Builder records them: both directions, the
//! context, the first hit of a multi-hit move, critical hits, KOs and endured hits, every silence case, the
//! commit rule and the slot limit.

mod common;
use battle::facts_damage::{df, DamageFact, DAMAGE_SLOTS};
use battle::*;
use cg_engine::sim::data::*;
use common::*;

const OWN_MOVE: &str = r#"{"k":"move","side":"own","mon":"gholdengo","move":"makeitrain"}"#;
const OPP_MOVE: &str = r#"{"k":"move","side":"opp","mon":"garchomp","move":"earthquake"}"#;
const OPP_HIT: &str = r#"{"k":"hp","side":"opp","mon":"garchomp","dir":"lost","before_pct":100,"after_pct":63}"#;
const OWN_HIT: &str = r#"{"k":"hp","side":"own","mon":"gholdengo","dir":"lost","before":162,"after":80}"#;

fn turn(n: u32) -> String {
    format!(r#"{{"k":"turn","n":{}}}"#, n)
}

fn one_turn(rows: &[&str]) -> T {
    let mut t = T::new("gholdengo", "garchomp");
    t.e(&turn(1));
    t.es(rows);
    t.e(&turn(2));
    t
}

fn facts(t: &T) -> Vec<DamageFact> {
    (0..6).flat_map(|i| t.b.battle.damage.of(i).copied().collect::<Vec<_>>()).collect()
}

#[test]
fn both_directions() {
    let t = one_turn(&[OWN_MOVE, OPP_HIT, r#"{"k":"result","how":"super"}"#, OPP_MOVE, OWN_HIT]);
    let f = facts(&t);
    assert_eq!(f.len(), 2, "{:?}", t.b.anomalies);
    assert_eq!(t.b.battle.damage.count(0), 2);
    let ours = f.iter().find(|x| !x.by_them).unwrap();
    assert_eq!((ours.mv, ours.before, ours.after, ours.flags), (MoveId::from_id("makeitrain").unwrap(), 100, 63, 0));
    assert_eq!(ours.own.form, SpeciesId::from_id("gholdengo").unwrap());
    assert_eq!(ours.opp.form, SpeciesId::from_id("garchomp").unwrap());
    assert_eq!(ours.opp.ability, None);
    assert_eq!(ours.own_slot, 0);
    let theirs = f.iter().find(|x| x.by_them).unwrap();
    assert_eq!((theirs.before, theirs.after), (162, 80));
    // the context at the move row: stages, screens on the target's side
    let t = one_turn(&[
        r#"{"k":"boost","side":"opp","mon":"garchomp","stats":["atk"],"by":2}"#,
        r#"{"k":"side","side":"own","effect":"reflect","what":"start"}"#,
        OPP_MOVE,
        OWN_HIT,
    ]);
    let f = facts(&t);
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].opp.boosts[0], 2);
    assert_eq!(f[0].screens, 1);
    // nothing before the turn's end
    let mut t = T::new("gholdengo", "garchomp");
    t.es(&[&turn(1), OPP_MOVE, OWN_HIT]);
    assert!(facts(&t).is_empty());
}

#[test]
fn first_hit_crit_ko_endured() {
    // a multi-hit move: the first HP row
    let t = one_turn(&[
        r#"{"k":"move","side":"opp","mon":"garchomp","move":"scaleshot"}"#,
        r#"{"k":"hp","side":"own","mon":"gholdengo","dir":"lost","before":162,"after":140}"#,
        r#"{"k":"hp","side":"own","mon":"gholdengo","dir":"lost","before":140,"after":118}"#,
        r#"{"k":"hits","n":2}"#,
    ]);
    let f = facts(&t);
    assert_eq!((f[0].before, f[0].after), (162, 140));
    // a critical hit: its row after the hit's
    let t = one_turn(&[OPP_MOVE, OWN_HIT, r#"{"k":"crit"}"#]);
    assert_ne!(facts(&t)[0].flags & df::CRIT, 0);
    // a KO, an endured hit: a lower bound
    let t = one_turn(&[OPP_MOVE, r#"{"k":"hp","side":"own","mon":"gholdengo","dir":"lost","before":162,"after":0}"#, r#"{"k":"faint","side":"own","mon":"gholdengo"}"#]);
    assert_ne!(facts(&t)[0].flags & df::CAPPED, 0);
    let t = one_turn(&[OWN_MOVE, r#"{"k":"hp","side":"opp","mon":"garchomp","dir":"lost","before_pct":100,"after_pct":1}"#, r#"{"k":"item","side":"opp","mon":"garchomp","item":"focussash","what":"activated"}"#]);
    assert_ne!(facts(&t)[0].flags & df::CAPPED, 0);
}

#[test]
fn silent_cases() {
    let cases: Vec<(&str, Vec<&str>)> = vec![
        ("a status move", vec![r#"{"k":"move","side":"opp","mon":"garchomp","move":"swordsdance"}"#]),
        ("a called move", vec![r#"{"k":"move","side":"opp","mon":"garchomp","move":"earthquake","called_by":"copycat"}"#, OWN_HIT]),
        ("a row before the hit", vec![OPP_MOVE, r#"{"k":"ability","side":"own","mon":"gholdengo","ability":"goodasgold"}"#, OWN_HIT]),
        ("a berry before the hit", vec![OWN_MOVE, r#"{"k":"item","side":"opp","mon":"garchomp","item":"habanberry","what":"used"}"#, OPP_HIT]),
        ("missed", vec![OPP_MOVE, r#"{"k":"miss","side":"opp","mon":"garchomp"}"#]),
        ("a gap", vec![r#"{"k":"gap","what":"rows"}"#, OPP_MOVE, OWN_HIT]),
        ("an unread row", vec![OPP_MOVE, OWN_HIT, r#"{"k":"unread","text":"?"}"#]),
        ("Transform", vec![r#"{"k":"transform","side":"opp","mon":"garchomp","into":"gholdengo"}"#, OPP_MOVE, OWN_HIT]),
        ("a Substitute", vec![r#"{"k":"volatile","side":"own","mon":"gholdengo","effect":"substitute"}"#, OPP_MOVE, OWN_HIT]),
        ("a one-hit KO move", vec![r#"{"k":"move","side":"opp","mon":"garchomp","move":"fissure"}"#, OWN_HIT]),
    ];
    for (name, rows) in cases {
        let t = one_turn(&rows);
        assert!(facts(&t).is_empty(), "{}: {:?}", name, facts(&t));
    }
}

#[test]
fn illusion_keeps_quiet() {
    let mut t = T { b: Builder::new(), rec: vec![] };
    let preview: Vec<Option<String>> = ["garchomp", "zoroark", "corviknight", "rotomwash", "dragonite", "ditto"].iter().map(|s| Some(s.to_string())).collect();
    t.input(Input::Msg(msg(Body::BattleStart { own_team: team(), opp_preview: preview })));
    t.input(Input::Picks(Picks { picks: vec![0, 1, 2] }));
    t.es(&[r#"{"k":"enter","side":"own","mon":"gholdengo"}"#, r#"{"k":"enter","side":"opp","mon":"garchomp"}"#, &turn(1), OPP_MOVE, OWN_HIT, &turn(2)]);
    assert!(facts(&t).is_empty());
}

#[test]
fn slots_keep_the_newest() {
    let mut t = T::new("gholdengo", "garchomp");
    for n in 1..=(DAMAGE_SLOTS as u32 + 2) {
        t.e(&turn(n));
        t.es(&[OPP_MOVE, r#"{"k":"hp","side":"own","mon":"gholdengo","dir":"lost","before":162,"after":161}"#, r#"{"k":"hp","side":"own","mon":"gholdengo","dir":"restored","before":161,"after":162}"#]);
    }
    t.e(&turn(DAMAGE_SLOTS as u32 + 3));
    let f: Vec<DamageFact> = t.b.battle.damage.of(0).copied().collect();
    assert_eq!(f.len(), DAMAGE_SLOTS);
    assert_eq!(f[0].turn, 3);
    // a restart rebuilds the same facts
    assert_eq!(Builder::rebuild(&t.rec).battle.damage, t.b.battle.damage);
}
