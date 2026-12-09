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
    assert_eq!(c("lookahead@checks=0,entry=1"), Ok(Checks { entry: true, ..Checks::NONE }));
    assert_eq!(c("lookahead@entry=1,checks=0"), Ok(Checks { entry: true, ..Checks::NONE }), "the kind wins whatever the order");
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

/// A builds file at a temp path named `tag` holding Garchomps with the four moves, (item, count) each.
fn garchomp_builds(tag: &str, items: &[(&str, u32)]) -> std::sync::Arc<env::sets::BuildTable> {
    let dir = std::env::temp_dir().join(format!("cg-evidence-{}-{}", std::process::id(), tag));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("builds.json");
    let sets: Vec<String> = items.iter().map(|(item, count)| format!(r#"{{"count":{},"item":"{}","ability":"Rough Skin","moves":["Earthquake","Dragon Claw","Stone Edge","Fire Fang"],"nature":"Jolly","evs":{{"atk":32,"spe":32,"hp":2}}}}"#, count, item)).collect();
    std::fs::write(&p, format!(r#"{{"Garchomp":[{}]}}"#, sets.join(","))).unwrap();
    env::sets::builds_file(&p.to_str().unwrap().replace('\\', "/")).unwrap()
}

/// An item-effect fact that leaves no build (fix18, 9 Dec 2026; pcsa's Annihilape whose every build with its
/// revealed moves held a Sitrus Berry): kept, the build drawn as usual and its item replaced through
/// `complete::rehome` with every fact (`replaced` names the fact), nothing dropped. Before, the facts were
/// dropped in bit order until a build passed: the Choice fact (which the Sitrus builds pass) first, then the
/// Sitrus one, and the worlds held a Sitrus Berry the battle had ruled out.
#[test]
fn an_item_fact_is_never_dropped_the_item_is_replaced() {
    let mut b = choice_battle();
    b.facts.mons[0] |= battle::facts_items::F_SITRUS;
    let free = env::from_battle::items_may_move(&b);
    assert!(!free);
    let table = garchomp_builds("sitrus", &[("Sitrus Berry", 5)]);
    let gar = SpeciesId::from_id("garchomp").unwrap();
    let all = b.facts.mons[0];
    assert_eq!(usable_facts(&b.sides[1].team[0], all, table.get(gar), free), (all, 0));
    assert_eq!(env::worlds::item_rehome(&b.sides[1].team[0], all, table.get(gar), free), battle::facts_items::F_SITRUS);
    let w = env::lookahead::opponent_worlds(&b, 2, &table, 5, None, 7);
    let g: Vec<_> = w.iter().flat_map(|x| x.members.iter()).filter(|m| m.slot == 0).collect();
    assert!(!g.is_empty());
    for m in &g {
        let it = m.guess.item.unwrap();
        assert!(it != cg_engine::sim::data::items::SITRUSBERRY && !it.data().is_choice, "{:?}", m.guess);
        assert_eq!((m.dropped, m.replaced), (0, Some((cg_engine::sim::data::items::SITRUSBERRY, Exclusion::SitrusBerry))));
        assert_eq!(m.build, env::complete::BuildKind::Exact);
        assert_eq!(m.guess.nature, Some(nature_from_id("jolly").unwrap()), "the build's own spread kept");
    }
    for x in &w {
        assert!(env::lookahead::world_problems(&b, x).is_empty(), "{:?}", env::lookahead::world_problems(&b, x));
    }
    // a build without the Sitrus Berry: the fact excludes as before, that one drawn as it is
    let table = garchomp_builds("sitrus2", &[("Sitrus Berry", 5), ("Life Orb", 1)]);
    assert_eq!(env::worlds::item_rehome(&b.sides[1].team[0], all, table.get(gar), free), 0);
    let w = env::lookahead::opponent_worlds(&b, 2, &table, 5, None, 7);
    assert!(w.iter().flat_map(|x| x.members.iter()).filter(|m| m.slot == 0).all(|m| m.guess.item == Some(cg_engine::sim::data::items::LIFEORB) && m.replaced.is_none()));
}

/// Only the facts needed to leave a build are dropped (fix18): with the Choice fact and an Air Balloon entry
/// fact (no balloon announced) against builds that all hold an Air Balloon, the entry fact goes and the
/// Choice fact stays. Before, bit order dropped the Choice fact first although no build needed it.
#[test]
fn only_the_needed_facts_are_dropped() {
    let mut b = choice_battle();
    let balloon = entry_bit(entry("airballoon") - 1);
    b.facts.mons[0] |= balloon;
    let free = env::from_battle::items_may_move(&b);
    let table = garchomp_builds("balloon", &[("Air Balloon", 5)]);
    let gar = SpeciesId::from_id("garchomp").unwrap();
    let all = b.facts.mons[0];
    assert_eq!(all & F_CHOICE_LOCK, F_CHOICE_LOCK);
    assert_eq!(usable_facts(&b.sides[1].team[0], all, table.get(gar), free), (all & !balloon, balloon));
    // two ways to leave one: the fewest facts, ties by the lowest bits
    let table = garchomp_builds("balloon2", &[("Air Balloon", 5), ("Choice Scarf", 1)]);
    assert_eq!(usable_facts(&b.sides[1].team[0], all, table.get(gar), free), (all & !F_CHOICE_LOCK, F_CHOICE_LOCK));
    let w = env::lookahead::opponent_worlds(&b, 2, &table, 5, None, 7);
    assert!(w.iter().flat_map(|x| x.members.iter()).filter(|m| m.slot == 0).all(|m| m.dropped == F_CHOICE_LOCK && m.guess.item == Some(cg_engine::sim::data::items::CHOICESCARF)));
}

/// Speed ties in the draws (fix18, 9 Dec 2026), facts of both directions: a build whose speed equals ours in
/// a fact explains it only by a tie, so its share of the draws halves per such fact; when every build has
/// three or more ties all one way, the ties are a contradiction and the drawn build's Speed is repaired.
/// Before, a tie never counted: a 0-Speed build tied with ours survived any number of "they moved first".
#[test]
fn speed_ties_weigh_and_three_one_way_are_repaired() {
    let mut b = choice_battle();
    let gar = SpeciesId::from_id("garchomp").unwrap();
    let path = |tag: &str, sets: &[(&str, &str, u32)]| {
        let dir = std::env::temp_dir().join(format!("cg-evidence-{}-{}", std::process::id(), tag));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("builds.json");
        let v: Vec<String> = sets.iter().map(|(nature, evs, count)| format!(r#"{{"count":{},"item":"Life Orb","ability":"Rough Skin","moves":["Earthquake","Dragon Claw","Stone Edge","Fire Fang"],"nature":"{}","evs":{}}}"#, count, nature, evs)).collect();
        std::fs::write(&p, format!(r#"{{"Garchomp":[{}]}}"#, v.join(","))).unwrap();
        env::sets::builds_file(&p.to_str().unwrap().replace('\\', "/")).unwrap()
    };
    // Adamant 0 Speed: 122; Jolly 32: 169
    let slow = r#"{"hp":32,"atk":32,"spd":2}"#;
    let fast = r#"{"hp":2,"atk":32,"spe":32}"#;
    let fact = |first: bool, ours: u16| battle::speed::SpeedFact { turn: 1, ours, first, form: gar, item: ItemState::Unknown, ..Default::default() };
    let set = |b: &mut Battle, f: battle::speed::SpeedFact, n: usize| {
        b.speed.mons[0] = [None; battle::speed::SPEED_SLOTS];
        b.speed.ones[0] = Default::default();
        for k in 0..n {
            b.speed.mons[0][k] = Some(f);
        }
    };
    let members = |b: &Battle, t: &env::sets::BuildTable| -> Vec<(f64, env::worlds::Member)> {
        let w = env::lookahead::opponent_worlds(b, 2, t, 24, None, 7);
        w.iter().flat_map(|x| x.members.iter().filter(|m| m.slot == 0).map(move |m| (x.weight, m.clone()))).collect()
    };
    let share = |ms: &[(f64, env::worlds::Member)], f: &dyn Fn(&env::worlds::Member) -> bool| ms.iter().filter(|x| f(&x.1)).map(|x| x.0).sum::<f64>() / ms.iter().map(|x| x.0).sum::<f64>();
    let spe = |m: &env::worlds::Member| m.guess.points.unwrap()[5];
    // even counts: with no fact each holds half the worlds
    let both = path("ties-both", &[("Adamant", slow, 1), ("Jolly", fast, 1)]);
    set(&mut b, fact(true, 122), 0);
    let base = share(&members(&b, &both), &|m| spe(m) == 0);
    assert!((base - 0.5).abs() < 0.05, "{}", base);
    // they moved first twice at 122: the slow build tied both times, a quarter of the fast one's share
    set(&mut b, fact(true, 122), 2);
    let two = share(&members(&b, &both), &|m| spe(m) == 0);
    assert!((two - 0.2).abs() < 0.05, "1/4 against 1: {}", two);
    // they moved second at 169 twice: the fast build tied
    set(&mut b, fact(false, 169), 2);
    let two = share(&members(&b, &both), &|m| spe(m) == 32);
    assert!((two - 0.2).abs() < 0.05, "{}", two);
    // only the slow build, first at 122 four times: tie-struck, repaired to one point more
    let only_slow = path("ties-slow", &[("Adamant", slow, 1)]);
    set(&mut b, fact(true, 122), 4);
    for (_, m) in members(&b, &only_slow) {
        let r = m.repaired.expect("repaired");
        assert_eq!((r.points_before[5], r.points[5]), (0, 1), "{:?}", r);
        assert_eq!(m.speed_dropped, 0);
    }
    // only the fast one, second at 169 three times: one point fewer
    let only_fast = path("ties-fast", &[("Jolly", fast, 1)]);
    set(&mut b, fact(false, 169), 3);
    for (_, m) in members(&b, &only_fast) {
        let r = m.repaired.expect("repaired");
        assert_eq!((r.points_before[5], r.points[5]), (32, 31), "{:?}", r);
    }
    // ties both ways (won two, lost one): a true tie, weighed but not repaired
    set(&mut b, fact(true, 122), 2);
    b.speed.mons[0][2] = Some(fact(false, 122));
    for (_, m) in members(&b, &only_slow) {
        assert!(m.repaired.is_none() && spe(&m) == 0, "{:?}", m.repaired);
    }
}
