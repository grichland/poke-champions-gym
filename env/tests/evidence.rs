//! The evidence checks in `worlds::excluded`: each fact against builds that explain it and builds that do
//! not, the options that switch them, and the drop-and-report rule (worlds, notes and the count in fired).

use battle::facts::{entry_bit, ENTRY, F_CHOICE_LOCK};
use battle::json::Json;
use battle::*;
use cg_engine::sim::data::*;
use cg_engine::sim::MonSpec;
use env::lookahead::{Config, LookaheadPlayer};
use env::worlds::{excluded, fact_excludes, usable_facts, Checks, Exclusion};
use players::{Player, Rng};

fn spec(sp: &str, item: &str, ability: &str, mv: &[&str]) -> MonSpec {
    let mut moves = [MoveId::NONE; 4];
    for (i, m) in mv.iter().enumerate() {
        moves[i] = MoveId::from_id(m).unwrap();
    }
    MonSpec { species: SpeciesId::from_id(sp).unwrap(), item: ItemId::from_id(item).unwrap_or(ItemId::NONE), ability: AbilityId::from_id(ability).unwrap(), moves, nmoves: mv.len() as u8, nature: 0, evs: [0; 6], gender: 1 }
}

fn entry(name: &str) -> usize {
    1 + ENTRY.iter().position(|x| x.name == name).unwrap()
}

#[test]
fn each_fact_excludes_only_builds_it_contradicts() {
    let eq = ["earthquake", "dragonclaw", "stoneedge", "firefang"];
    // the Choice fact: Choice items, unless Klutz; Gorilla Tactics
    for item in ["choicescarf", "choiceband", "choicespecs"] {
        assert!(fact_excludes(0, &spec("garchomp", item, "roughskin", &eq), false), "{}", item);
        assert!(fact_excludes(0, &spec("garchomp", item, "roughskin", &eq), true), "{} with items free: the item was never shown", item);
    }
    assert!(!fact_excludes(0, &spec("garchomp", "lifeorb", "roughskin", &eq), false));
    assert!(!fact_excludes(0, &spec("lopunny", "choicescarf", "klutz", &["fakeout"]), false), "Klutz: the item does not act");
    // entry: the ability, where the species has it outside a Mega form
    let i = entry("intimidate");
    assert!(fact_excludes(i, &spec("gyarados", "leftovers", "intimidate", &["waterfall"]), false));
    assert!(!fact_excludes(i, &spec("gyarados", "leftovers", "moxie", &["waterfall"]), false));
    assert!(fact_excludes(entry("drought"), &spec("ninetales", "heatrock", "drought", &["flamethrower"]), false));
    assert!(!fact_excludes(entry("drought"), &spec("charizard", "charizarditey", "drought", &["flamethrower"]), false), "a set naming its Mega's ability: the base form need not have it");
    // entry: the item, unless Klutz or items may have changed hands
    let b = entry("airballoon");
    assert!(fact_excludes(b, &spec("rotomwash", "airballoon", "levitate", &["hydropump"]), false));
    assert!(!fact_excludes(b, &spec("rotomwash", "airballoon", "levitate", &["hydropump"]), true));
    assert!(!fact_excludes(b, &spec("lopunny", "airballoon", "klutz", &["fakeout"]), false));
    // in excluded: reveals first, then the facts, by kind
    let m = MonState { species: SpeciesId::from_id("garchomp"), preview: SpeciesId::from_id("garchomp"), ..MonState::default() };
    let scarf = spec("garchomp", "choicescarf", "roughskin", &eq);
    assert_eq!(excluded(&m, 0, &scarf, false), None);
    assert_eq!(excluded(&m, F_CHOICE_LOCK, &scarf, false), Some(Exclusion::ChoiceLock));
    let gy = MonState { species: SpeciesId::from_id("gyarados"), preview: SpeciesId::from_id("gyarados"), ..MonState::default() };
    assert_eq!(excluded(&gy, entry_bit(i - 1), &spec("gyarados", "leftovers", "intimidate", &["waterfall"]), false), Some(Exclusion::Entry));
    let shown = MonState { item: ItemState::Held(ItemId::from_id("leftovers").unwrap()), ..m };
    assert_eq!(excluded(&shown, F_CHOICE_LOCK, &scarf, false), Some(Exclusion::Item), "a reveal comes first");
}

#[test]
fn options_switch_the_checks() {
    let c = |n: &str| Config::check(n).map(|c| c.checks);
    assert_eq!(c("lookahead"), Ok(Checks::default()));
    assert_eq!(c("lookahead@checks=0"), Ok(Checks::NONE));
    assert_eq!(c("lookahead@checks=1"), Ok(Checks::ALL));
    assert_eq!(c("lookahead@checks=0,entry=1"), Ok(Checks { choice_lock: false, entry: true }));
    assert_eq!(c("lookahead@entry=1,checks=0"), Ok(Checks { choice_lock: false, entry: true }), "the kind wins whatever the order");
    assert_eq!(c("lookahead@choice_lock=0"), Ok(Checks { choice_lock: false, ..Checks::default() }));
    assert_eq!(Checks::NONE.mask(), 0);
    assert!(Config::check("lookahead@checks=2").unwrap_err().contains("checks=2"));
    assert!(Config::check("lookahead@entry=x").unwrap_err().contains("entry=x"));
}

fn set(species: &str, item: &str, ability: &str, moves: [&str; 4]) -> SetMsg {
    SetMsg { species: species.into(), item: Some(item.into()), ability: ability.into(), moves: moves.iter().map(|m| m.to_string()).collect(), nature: None, points: None, stats: [160, 100, 100, 100, 100, 100] }
}

fn msg(body: Body) -> Input {
    Input::Msg(Message { v: CONTRACT_VERSION.into(), battle: "b-evidence".into(), body })
}

fn ev(b: &mut Builder, list: &[&str]) {
    let events = list.iter().map(|j| Event::from_json(&Json::parse(j).unwrap()).unwrap()).collect();
    b.apply(&msg(Body::Events { events, fallback: None }));
}

fn turn_request(b: &mut Builder, seq: i64) {
    b.apply(&msg(Body::DecisionRequest { seq, kind: ReqKind::Turn, deadline_ms: None, refused: None, retry: false, screen_offer: None }));
}

/// Their Garchomp used Earthquake, then Dragon Claw in the same stay: the Choice fact is recorded.
fn choice_battle() -> Battle {
    let mut b = Builder::new();
    let own = vec![
        set("gholdengo", "leftovers", "goodasgold", ["makeitrain", "shadowball", "nastyplot", "recover"]),
        set("primarina", "leftovers", "torrent", ["moonblast", "hypervoice", "hyperbeam", "surf"]),
        set("mamoswine", "leftovers", "thickfat", ["earthquake", "iceshard", "iciclecrash", "rest"]),
    ];
    let preview = ["garchomp", "gyarados", "tyranitar", "kingambit", "rotomwash", "dragonite"].iter().map(|s| Some(s.to_string())).collect();
    b.apply(&msg(Body::BattleStart { own_team: own, opp_preview: preview }));
    b.apply(&Input::Picks(Picks { picks: vec![0, 1, 2] }));
    ev(&mut b, &[r#"{"k":"turn","n":1}"#, r#"{"k":"enter","side":"opp","mon":"garchomp"}"#, r#"{"k":"enter","side":"own","mon":"gholdengo"}"#]);
    turn_request(&mut b, 1);
    ev(&mut b, &[r#"{"k":"move","side":"opp","mon":"garchomp","move":"earthquake"}"#, r#"{"k":"move","side":"own","mon":"gholdengo","move":"nastyplot"}"#, r#"{"k":"turn","n":2}"#]);
    turn_request(&mut b, 2);
    ev(&mut b, &[r#"{"k":"move","side":"opp","mon":"garchomp","move":"dragonclaw"}"#, r#"{"k":"move","side":"own","mon":"gholdengo","move":"nastyplot"}"#, r#"{"k":"turn","n":3}"#]);
    turn_request(&mut b, 3);
    assert!(b.anomalies.is_empty(), "{:?}", b.anomalies);
    assert_ne!(b.battle.facts.mons[0] & F_CHOICE_LOCK, 0);
    b.battle
}

fn builds_file(extra: &str) -> String {
    let dir = std::env::temp_dir().join(format!("cg-evidence-{}-{}", std::process::id(), extra.len()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("builds.json");
    let set = |item: &str, count: u32| format!(r#"{{"count":{},"item":"{}","ability":"Rough Skin","moves":["Earthquake","Dragon Claw","Stone Edge","Fire Fang"],"nature":"Jolly","evs":{{"atk":32,"spe":32,"hp":2}}}}"#, count, item);
    std::fs::write(&p, format!(r#"{{"Garchomp":[{},{}{}]}}"#, set("Choice Scarf", 5), set("Choice Band", 2), extra)).unwrap();
    p.to_str().unwrap().replace('\\', "/")
}

#[test]
fn a_fact_that_leaves_no_build_is_dropped_and_reported() {
    let b = choice_battle();
    let free = env::from_battle::items_may_move(&b);
    // every Garchomp build holds a Choice item: the fact is dropped, the builds are kept
    let path = builds_file("");
    let table = env::sets::builds_file(&path).unwrap();
    let gar = SpeciesId::from_id("garchomp").unwrap();
    let (used, dropped) = usable_facts(&b.sides[1].team[0], b.facts.mons[0], table.get(gar), free);
    assert_eq!((used & F_CHOICE_LOCK, dropped), (0, F_CHOICE_LOCK));
    let w = env::lookahead::opponent_worlds(&b, 2, &table, 5, None, 7);
    let g: Vec<_> = w.iter().flat_map(|x| x.members.iter()).filter(|m| m.slot == 0).collect();
    assert!(!g.is_empty() && g.iter().all(|m| !m.given && m.dropped == F_CHOICE_LOCK && m.guess.item.map_or(false, |i| i.data().is_choice)));
    // with the check off nothing is dropped
    let w0 = env::lookahead::opponent_worlds_with(&b, 2, &table, 5, None, 7, Checks::NONE);
    assert!(w0.iter().flat_map(|x| x.members.iter()).all(|m| m.dropped == 0));
    // the notes name it, fired counts it
    let mut p = LookaheadPlayer::new(Config::check(&format!("lookahead@depth=1,builds={}", path)).unwrap());
    p.choose_move(&b, ReqKind::Turn, &mut Rng::new(3));
    let notes = p.search_notes().expect("notes").to_string();
    assert!(notes.contains(r#""dropped":["choice_lock"]"#), "{}", notes);
    assert!(notes.contains(r#""choice_lock":0"#) && notes.contains(r#""entry":"#), "{}", notes);
    assert!(p.fired().iter().any(|(k, n)| *k == "facts_dropped" && *n > 0), "{:?}", p.fired());
    // a build without a Choice item: the fact is kept, and every world draws that one
    let path = builds_file(r#",{"count":1,"item":"Life Orb","ability":"Rough Skin","moves":["Earthquake","Dragon Claw","Stone Edge","Fire Fang"],"nature":"Jolly","evs":{"atk":32,"spe":32,"hp":2}}"#);
    let table = env::sets::builds_file(&path).unwrap();
    let w = env::lookahead::opponent_worlds(&b, 2, &table, 5, None, 7);
    let g: Vec<_> = w.iter().flat_map(|x| x.members.iter()).filter(|m| m.slot == 0).collect();
    assert!(g.iter().all(|m| m.dropped == 0 && m.guess.item.map(|i| i.id()) == Some("lifeorb")), "{:?}", g.iter().map(|m| (m.dropped, m.guess.item)).collect::<Vec<_>>());
}
