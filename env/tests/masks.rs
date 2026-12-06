//! `lookahead`'s rule masks (`env::masks`): each rule on a small hand-made Battle (it closes; not when that
//! would leave nothing open; the Mega copy with the plain move; a replacement neither counts nor ends a run),
//! the options, and with `rules=1` over played games: no closed action played, the counts and the notes.

#[path = "../../players/tests/common/mod.rs"]
mod hand;
mod common;

use battle::{legal, Battle, ReqKind, SetMsg};
use env::batch::preview_action;
use env::builtin::by_name;
use env::lookahead::{Config, LookaheadPlayer};
use env::masks::{closed, Rule, Rules};
use env::teams::TeamMode;
use env::{BatchEnv, EnvConfig, RequestKind, Rule as EnvRule};
use hand::*;
use players::{Player, Rng};
use std::sync::Arc;

fn rules(opts: &str) -> Rules {
    Config::check(&format!("lookahead@{}", opts)).unwrap().rules
}

/// The closed actions at the turn request of `t` under `opts`.
fn shut(t: &T, opts: &str) -> Vec<(usize, Rule)> {
    closed(&rules(opts), t.bt(), ReqKind::Turn)
}

fn acts(c: &[(usize, Rule)], rule: Rule) -> Vec<usize> {
    let mut v: Vec<usize> = c.iter().filter(|x| x.1 == rule).map(|x| x.0).collect();
    v.sort();
    v
}

const PV: [&str; 6] = ["snorlax", "gengar", "corviknight", "rotomwash", "dragonite", "garchomp"];

fn chomp(item: Option<&str>) -> SetMsg {
    set("garchomp", item, "roughskin", &["earthquake", "dragonclaw", "stoneedge", "swordsdance"])
}

/// Our lead uses `m` on each of `n` turns (turn 1 first).
fn uses(t: &mut T, mon: &str, m: &str, from: u32, n: u32) {
    for k in 0..n {
        t.e(&mv("own", mon, m));
        t.turn(from + k + 1);
    }
}

#[test]
fn options_parse_and_bad_values_are_refused() {
    assert!(Config::default().rules.is_off() && Config::parse("lookahead").unwrap().rules.is_off());
    let all = rules("rules=1");
    assert_eq!(all, Rules::all());
    assert_eq!((all.max_same, all.max_switches, all.max_boosts, all.max_heals), (3, 3, 3, 3));
    assert!(all.null && all.boost_ko && all.fail_status && all.redundant && all.double_protect && all.wasted);
    assert_eq!(all.mirrors.iter().map(|s| s.id()).collect::<Vec<_>>(), vec!["primarina"]);
    assert!(rules("rules=0").is_off());
    // a single rule overrides rules=1 whatever the order
    for o in ["rules=1,maxsame=4,nonull=0", "maxsame=4,nonull=0,rules=1"] {
        let r = rules(o);
        assert_eq!((r.max_same, r.null, r.max_switches, r.boost_ko), (4, false, 3, true), "{}", o);
    }
    let r = rules("maxsame=2,mirrors=primarina+garchomp+primarina");
    assert_eq!((r.max_same, r.max_switches, r.null), (2, 0, false));
    assert_eq!(r.mirrors.iter().map(|s| s.id()).collect::<Vec<_>>(), vec!["primarina", "garchomp"]);
    assert!(rules("maxsame=0,maxswitches=0,maxboosts=0,maxheals=0,nonull=0,mirrors=primarina").mirrors.len() == 1);
    for (bad, says) in [
        ("lookahead@rules=2", "rules=2: need 0 or 1"),
        ("lookahead@maxsame=x", "maxsame=x: need a whole number 0..255"),
        ("lookahead@maxswitches=300", "maxswitches=300"),
        ("lookahead@maxboosts=-1", "maxboosts=-1"),
        ("lookahead@nonull=yes", "nonull=yes: need 0 or 1"),
        ("lookahead@nowasted=2", "nowasted=2"),
        ("lookahead@mirrors=notamon", "unknown species \"notamon\""),
        ("lookahead@mirrors=primarina+", "unknown species \"\""),
        ("lookahead@mirrors=", "unknown species"),
        ("lookahead@maxsome=1", "rules 0|1"),
    ] {
        let e = Config::check(bad).unwrap_err();
        assert!(e.contains(says), "{}: {}", bad, e);
        assert!(by_name(bad).is_none(), "{}", bad);
    }
    assert!(by_name("lookahead@rules=1,depth=1,worlds=1").is_some());
    assert!(env::masks::unknown_moves().is_empty(), "{:?}", env::masks::unknown_moves());
}

#[test]
fn the_same_move_with_its_mega_copy() {
    let mut t = T::new(fill(vec![chomp(Some("garchompite"))]), &PV);
    assert!(t.legal().mask[4], "Mega offered");
    uses(&mut t, "garchomp", "earthquake", 1, 2);
    assert!(shut(&t, "maxsame=3").is_empty());
    assert_eq!(t.bt().track.sides[0].same_run, 2);
    uses(&mut t, "garchomp", "earthquake", 3, 1);
    let c = shut(&t, "maxsame=3");
    assert_eq!(acts(&c, Rule::SameMove), vec![0, 4], "the plain move and its Mega copy");
    assert_eq!(c.len(), 2);
    // another move resets the run
    uses(&mut t, "garchomp", "dragonclaw", 4, 1);
    assert!(shut(&t, "maxsame=3").is_empty());
    assert_eq!((t.bt().track.sides[0].same_run, t.bt().track.sides[0].run_move.map(|m| m.id())), (1, Some("dragonclaw")));
}

#[test]
fn the_same_move_needs_another_move_open() {
    // locked by a Choice item into Earthquake: switches are open, but no other move: left alone
    let mut t = T::new(fill(vec![chomp(Some("choicescarf"))]), &PV);
    uses(&mut t, "garchomp", "earthquake", 1, 3);
    let l = t.legal();
    assert!(l.mask[0] && !l.mask[1] && l.mask[8..].iter().any(|x| *x));
    assert!(shut(&t, "maxsame=3").is_empty());
}

#[test]
fn a_turn_without_an_action_leaves_the_run() {
    let mut t = T::new(fill(vec![chomp(None)]), &PV);
    uses(&mut t, "garchomp", "earthquake", 1, 2);
    t.e(r#"{"k":"cant","side":"own","mon":"garchomp","reason":"par"}"#);
    t.turn(4);
    assert_eq!(t.bt().track.sides[0].same_run, 2);
    assert!(shut(&t, "maxsame=3").is_empty());
    uses(&mut t, "garchomp", "earthquake", 4, 1);
    assert_eq!(acts(&shut(&t, "maxsame=3"), Rule::SameMove), vec![0]);
    // a switch by choice ends the runs
    t.switch("own", "garchomp", "snorlax");
    t.turn(6);
    let tr = t.bt().track.sides[0];
    assert_eq!((tr.same_run, tr.setup_run, tr.heal_run, tr.switch_run), (0, 0, 0, 1));
}

#[test]
fn switches_in_a_row_and_a_replacement() {
    let mut t = T::new(fill(vec![chomp(None)]), &PV);
    t.switch("own", "garchomp", "snorlax");
    t.turn(2);
    // turn 2: a switch, the Pokemon sent in faints, a replacement at the turn's end
    t.switch("own", "snorlax", "lucario");
    t.e(r#"{"k":"faint","side":"own","mon":"lucario"}"#);
    t.e(r#"{"k":"enter","side":"own","mon":"garchomp"}"#);
    t.turn(3);
    assert_eq!(t.bt().track.sides[0].switch_run, 2, "the replacement neither counts nor ends the run");
    assert!(shut(&t, "maxswitches=3").is_empty());
    let c = shut(&t, "maxswitches=2");
    let open: Vec<usize> = (8..11).filter(|&a| t.legal().mask[a]).collect();
    assert!(!open.is_empty());
    assert_eq!(acts(&c, Rule::Switches), open);
    // a replace request is never masked
    assert!(closed(&rules("maxswitches=2"), t.bt(), ReqKind::Replace).is_empty());
    t.switch("own", "garchomp", "snorlax");
    t.turn(4);
    assert_eq!(acts(&shut(&t, "maxswitches=3"), Rule::Switches).len(), 1, "one Pokemon left to switch to");
    // a move resets it
    t.e(&mv("own", "snorlax", "bodyslam"));
    t.turn(5);
    assert!(shut(&t, "maxswitches=1").is_empty());
}

#[test]
fn setup_and_recovery_runs() {
    let mut t = T::new(fill(vec![set("garchomp", None, "roughskin", &["earthquake", "swordsdance", "dragondance", "recover"])]), &PV);
    for (k, m) in ["swordsdance", "dragondance", "swordsdance"].iter().enumerate() {
        uses(&mut t, "garchomp", m, k as u32 + 1, 1);
    }
    assert_eq!(t.bt().track.sides[0].setup_run, 3);
    assert_eq!(acts(&shut(&t, "maxboosts=3"), Rule::Boosts), vec![1, 2]);
    assert!(shut(&t, "maxboosts=4").is_empty());
    // three heals; the setup run ends
    uses(&mut t, "garchomp", "recover", 4, 3);
    let tr = t.bt().track.sides[0];
    assert_eq!((tr.setup_run, tr.heal_run, tr.same_run), (0, 3, 3));
    let c = shut(&t, "maxheals=3,maxsame=3");
    assert_eq!(c, vec![(3, Rule::Heals)], "the first rule to close it is named");
}

#[test]
fn moves_that_do_nothing() {
    // Earthquake into Flying, Ground into a Levitate that is the form's only ability
    for (foe, closes) in [("corviknight", true), ("rotomwash", true), ("snorlax", false)] {
        let pv = [foe, "gengar", "dragonite", "garchomp", "scizor", "lucario"];
        let t = T::new(fill(vec![chomp(None)]), &pv);
        let c = shut(&t, "nonull=1");
        assert_eq!(acts(&c, Rule::NullMove).contains(&0), closes, "{}: {:?}", foe, c);
    }
    // Mold Breaker hits the Levitate
    let pv = ["rotomwash", "gengar", "dragonite", "garchomp", "scizor", "lucario"];
    let t = T::new(fill(vec![set("excadrill", None, "moldbreaker", &["earthquake", "ironhead", "rockslide", "swordsdance"])]), &pv);
    assert!(acts(&shut(&t, "nonull=1"), Rule::NullMove).is_empty());
    // a Normal move into a Ghost
    let pv = ["gengar", "snorlax", "dragonite", "garchomp", "scizor", "lucario"];
    let t = T::new(fill(vec![set("snorlax", None, "thickfat", &["bodyslam", "icepunch", "crunch", "rest"])]), &pv);
    assert_eq!(acts(&shut(&t, "nonull=1"), Rule::NullMove), vec![0]);
    // priority into Psychic Terrain on a grounded foe, not on a Flying one
    for (foe, closes) in [("snorlax", true), ("corviknight", false)] {
        let pv = [foe, "gengar", "dragonite", "garchomp", "scizor", "lucario"];
        let mut t = T::new(fill(vec![set("scizor", None, "technician", &["bulletpunch", "uturn", "swordsdance", "roost"])]), &pv);
        t.e(&field("psychicterrain"));
        assert_eq!(acts(&shut(&t, "nonull=1"), Rule::NullMove), if closes { vec![0] } else { vec![] }, "{}", foe);
    }
}

#[test]
fn never_all_closed() {
    // trapped, every move a Normal move into a Ghost: nothing would stay open, nothing is closed
    let pv = ["gengar", "snorlax", "dragonite", "garchomp", "scizor", "lucario"];
    let mut t = T::new(fill(vec![set("snorlax", None, "thickfat", &["bodyslam", "hyperbeam", "facade", "doubleedge"])]), &pv);
    assert_eq!(acts(&shut(&t, "nonull=1"), Rule::NullMove), vec![0, 1, 2, 3], "switches open");
    t.e(&vol("own", "snorlax", "trapped"));
    assert!(t.legal().mask[8..].iter().all(|x| !*x));
    assert!(shut(&t, "rules=1").is_empty());
}

#[test]
fn status_that_cannot_land() {
    let me = || fill(vec![set("clefable", None, "magicguard", &["thunderwave", "willowisp", "toxic", "leechseed"])]);
    let at = |foe: &str| {
        let pv = [foe, "gengar", "dragonite", "snorlax", "scizor", "lucario"];
        T::new(me(), &pv)
    };
    let st = |t: &T| acts(&shut(t, "nofailstatus=1"), Rule::FailingStatus);
    assert_eq!(st(&at("garchomp")), vec![0], "Thunder Wave into Ground");
    assert_eq!(st(&at("heatran")), vec![1, 2], "burn into Fire, poison into Steel");
    assert_eq!(st(&at("venusaur")), vec![2, 3], "poison into Poison, Leech Seed into Grass");
    assert_eq!(st(&at("gholdengo")), vec![0, 1, 2, 3], "Good as Gold");
    assert!(st(&at("dragonite")).is_empty());
    let mut t = at("dragonite");
    t.e(&status("opp", "dragonite", "par"));
    assert_eq!(st(&t), vec![0, 1, 2], "already statused: Leech Seed still lands");
    let mut t = at("dragonite");
    t.e(&side_cond("opp", "safeguard"));
    assert_eq!(st(&t), vec![0, 1, 2]);
    let mut t = at("dragonite");
    t.e(&vol("opp", "dragonite", "substitute"));
    assert_eq!(st(&t), vec![0, 1, 2, 3], "a Substitute");
}

#[test]
fn hazards_weather_and_terrain_already_up() {
    let mut t = T::new(fill(vec![set("garchomp", None, "roughskin", &["stealthrock", "spikes", "sunnyday", "electricterrain"])]), &PV);
    let f = |t: &T| acts(&shut(t, "noredundant=1"), Rule::RedundantField);
    assert!(f(&t).is_empty());
    t.e(&side_cond("opp", "stealthrock"));
    t.e(&side_cond("opp", "spikes"));
    t.e(&side_cond("opp", "spikes"));
    assert_eq!(f(&t), vec![0]);
    t.e(&side_cond("opp", "spikes"));
    assert_eq!(f(&t), vec![0, 1]);
    t.e(&weather("sunnyday"));
    t.e(&field("electricterrain"));
    assert_eq!(f(&t), vec![0, 1, 2, 3]);
    // our own side's hazards do not count
    let mut t = T::new(fill(vec![set("garchomp", None, "roughskin", &["stealthrock", "earthquake", "raindance", "psychicterrain"])]), &PV);
    t.e(&side_cond("own", "stealthrock"));
    t.e(&weather("sunnyday"));
    assert!(f(&t).is_empty(), "rain is not up");
}

#[test]
fn protect_twice() {
    let mut t = T::new(fill(vec![set("garchomp", None, "roughskin", &["earthquake", "protect", "detect", "swordsdance"])]), &PV);
    uses(&mut t, "garchomp", "protect", 1, 1);
    assert_eq!(acts(&shut(&t, "nodoubleprotect=1"), Rule::DoubleProtect), vec![1, 2]);
    uses(&mut t, "garchomp", "earthquake", 2, 1);
    assert!(shut(&t, "nodoubleprotect=1").is_empty());
}

#[test]
fn wasted_self_moves() {
    let mut t = T::new(fill(vec![set("clefable", None, "magicguard", &["moonblast", "softboiled", "calmmind", "substitute"])]), &PV);
    let w = |t: &T| acts(&shut(t, "nowasted=1"), Rule::WastedSelf);
    assert_eq!(w(&t), vec![1], "recovery at full HP");
    t.e(&boost("own", "clefable", "spa", 6));
    assert_eq!(w(&t), vec![1], "Sp. Def can still rise");
    t.e(&boost("own", "clefable", "spd", 6));
    assert_eq!(w(&t), vec![1, 2]);
    let max = t.bt().sets[0].stats[0] as i32;
    t.e(&hp_own("clefable", max, max / 5));
    assert_eq!(w(&t), vec![2, 3], "a quarter HP or less: no Substitute");
    let mut t = T::new(fill(vec![set("clefable", None, "magicguard", &["moonblast", "softboiled", "calmmind", "substitute"])]), &PV);
    t.e(&hp_own("clefable", max, max / 2));
    assert!(w(&t).is_empty());
    t.e(&vol("own", "clefable", "substitute"));
    assert_eq!(w(&t), vec![3], "behind a Substitute");
}

#[test]
fn setup_into_a_knockout() {
    let me = || fill(vec![set("garchomp", None, "roughskin", &["earthquake", "swordsdance", "irondefense", "dragonclaw"])]);
    let pv = ["garchomp", "gengar", "dragonite", "snorlax", "weavile", "lucario"];
    let mut t = T::new(me(), &pv);
    t.e(&mv("opp", "garchomp", "earthquake"));
    t.turn(2);
    assert!(shut(&t, "noboostko=1").is_empty(), "at full HP Earthquake does not knock us out");
    let max = t.bt().sets[0].stats[0] as i32;
    t.e(&hp_own("garchomp", max, max / 10));
    assert_eq!(shut(&t, "noboostko=1"), vec![(1, Rule::BoostKo)], "Iron Defense (Defense only) stays open");
    // nothing shown: no hit known
    let mut t = T::new(me(), &pv);
    t.e(&hp_own("garchomp", max, max / 10));
    assert!(shut(&t, "noboostko=1").is_empty());
}

/// Setup moves are status moves: Sucker Punch fails against them, so a Sucker Punch that would knock us out
/// is no reason to close Nasty Plot (pcsa's live game of 5 Dec 2026, run 20261205-170015 battle 6 turn 10);
/// a plain priority move or another attack that knocks us out still closes it.
#[test]
fn setup_into_sucker_punch() {
    let me = || fill(vec![set("gholdengo", None, "goodasgold", &["shadowball", "nastyplot", "makeitrain", "recover"])]);
    let low = |t: &mut T, frac: i32| {
        let max = t.bt().sets[0].stats[0] as i32;
        t.e(&hp_own("gholdengo", max, max / frac));
    };
    let mut t = T::new(me(), &["golisopod", "gengar", "dragonite", "snorlax", "weavile", "lucario"]);
    t.e(&mv("opp", "golisopod", "suckerpunch"));
    t.turn(2);
    low(&mut t, 10);
    assert!(acts(&shut(&t, "noboostko=1"), Rule::BoostKo).is_empty(), "only Sucker Punch knocks us out: Nasty Plot stays open");
    t.e(&mv("opp", "golisopod", "aquajet"));
    t.turn(3);
    assert_eq!(acts(&shut(&t, "noboostko=1"), Rule::BoostKo), vec![1], "Aqua Jet knocks us out too");
    // another attack (not a priority one) that knocks us out
    let mut t = T::new(me(), &["golisopod", "gengar", "dragonite", "snorlax", "weavile", "lucario"]);
    t.e(&mv("opp", "golisopod", "suckerpunch"));
    t.e(&mv("opp", "golisopod", "liquidation"));
    t.turn(2);
    low(&mut t, 10);
    assert_eq!(acts(&shut(&t, "noboostko=1"), Rule::BoostKo), vec![1], "Liquidation knocks us out");
    // Bullet Punch
    let mut t = T::new(me(), &["scizor", "gengar", "dragonite", "snorlax", "weavile", "lucario"]);
    t.e(&mv("opp", "scizor", "bulletpunch"));
    t.turn(2);
    low(&mut t, 25);
    assert_eq!(acts(&shut(&t, "noboostko=1"), Rule::BoostKo), vec![1], "Bullet Punch knocks us out");
    // Upper Hand fails against a status move too
    let mut t = T::new(me(), &["lucario", "gengar", "dragonite", "snorlax", "weavile", "scizor"]);
    t.e(&mv("opp", "lucario", "upperhand"));
    t.turn(2);
    low(&mut t, 25);
    assert!(acts(&shut(&t, "noboostko=1"), Rule::BoostKo).is_empty(), "Upper Hand alone: Nasty Plot stays open");
}

/// The Battle after the live messages of `env/tests/data/{file}` up to decision request `seq` (the messages
/// CG was sent, and its team preview picks).
fn replay(file: &str, seq: i64) -> Battle {
    use battle::json::Json;
    use battle::{Body, Builder, Input, Message, Picks};
    let text = std::fs::read_to_string(format!("{}/tests/data/{}", env!("CARGO_MANIFEST_DIR"), file)).unwrap();
    let mut b = Builder::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let j = Json::parse(line).unwrap();
        if j.get("type").is_none() {
            b.apply(&Input::Picks(Picks::from_json(&j).unwrap()));
            continue;
        }
        let m = Message::from_json(&j).unwrap();
        let stop = matches!(&m.body, Body::DecisionRequest { seq: q, .. } if *q == seq);
        b.apply(&Input::Msg(m));
        if stop {
            break;
        }
    }
    assert!(b.anomalies.is_empty(), "{:?}", b.anomalies);
    b.battle
}

/// Live, 5 Dec (pcsa run 20261205-170015 battle 6, decision request 10, turn 10): our full-HP Gholdengo
/// against a +2 Mega Golisopod that had shown Swords Dance and Sucker Punch. `rules=1` closed Nasty Plot by
/// `boost_ko` on the Sucker Punch line alone, and the search switched out. Sucker Punch fails against Nasty
/// Plot: it stays open now (Recover, at full HP, is still closed by `wasted_self`).
#[test]
fn live_nasty_plot_into_sucker_punch() {
    let b = replay("live_gholdengo_sucker_punch.jsonl", 10);
    assert_eq!(b.turn, 10);
    let me = b.sides[0].active.slot.unwrap() as usize;
    assert_eq!(b.sides[0].team[me].species.map(|s| s.id()), Some("gholdengo"));
    let foe = b.sides[1].active.slot.unwrap() as usize;
    let shown: Vec<&str> = b.sides[1].team[foe].moves.iter().flatten().map(|m| m.id()).collect();
    assert!(shown.contains(&"suckerpunch") && shown.contains(&"swordsdance"), "{:?}", shown);
    let np = (0..4).find(|&i| b.sets[me].moves[i].map(|m| m.id()) == Some("nastyplot")).unwrap();
    let c = closed(&rules("rules=1"), &b, ReqKind::Turn);
    assert!(!c.iter().any(|x| x.0 == np), "Nasty Plot closed: {:?}", c);
    assert!(acts(&c, Rule::BoostKo).is_empty(), "{:?}", c);
    assert!(c.iter().any(|x| x.1 == Rule::WastedSelf), "{:?}", c);
}

#[test]
fn status_free_mirrors() {
    let me = || fill(vec![set("primarina", None, "liquidvoice", &["moonblast", "sparklingaria", "calmmind", "haze"])]);
    let t = T::new(me(), &["primarina", "gengar", "dragonite", "snorlax", "scizor", "lucario"]);
    assert_eq!(shut(&t, "mirrors=primarina"), vec![(2, Rule::Mirror), (3, Rule::Mirror)]);
    assert!(shut(&t, "mirrors=garchomp").is_empty());
    let t = T::new(me(), &PV);
    assert!(shut(&t, "mirrors=primarina").is_empty());
}

/// Max damage would use Earthquake a fourth time; the search does not see it.
#[test]
fn a_closed_move_is_not_searched() {
    // the fallback (max damage) would use Earthquake a fourth time
    let mut t = T::new(fill(vec![chomp(None)]), &PV);
    uses(&mut t, "garchomp", "earthquake", 1, 3);
    let b = *t.bt();
    assert_eq!(t.md(), 0);
    let mut p = LookaheadPlayer::new(Config::parse("lookahead@depth=1,worlds=1,maxsame=3").unwrap());
    let a = p.choose_move(&b, ReqKind::Turn, &mut Rng::new(1));
    assert!(a != 0 && a != 4 && legal(&b, ReqKind::Turn).mask[a], "{}", a);
    let fired: std::collections::BTreeMap<_, _> = p.fired().into_iter().collect();
    assert_eq!(fired["mask_same_move"], 1);
    let n = p.search_notes().expect("searched").to_string();
    assert!(n.contains(r#""closed":[{"action":0,"rule":"same_move"}]"#), "{}", n);
}

/// No State (our picks unknown to the Battle): the fallback answers, and its choice the masks close becomes
/// its best open one. (Until 0.9.0.dev6 a Ditto that had shown no move gave no State; with complete builds it
/// has Transform.)
#[test]
fn a_fallback_answer_stays_open() {
    let mut t = T::new(fill(vec![chomp(None)]), &["ditto", "gengar", "dragonite", "snorlax", "scizor", "lucario"]);
    uses(&mut t, "garchomp", "earthquake", 1, 3);
    let mut b = *t.bt();
    let mut p = LookaheadPlayer::new(Config::parse("lookahead@depth=1,worlds=1").unwrap());
    assert!(p.analyse(&b, ReqKind::Turn, 1).is_ok(), "a State: Ditto's build is complete");
    b.picks = Default::default();
    let mut p = LookaheadPlayer::new(Config::parse("lookahead@depth=1,worlds=1").unwrap());
    assert!(p.analyse(&b, ReqKind::Turn, 1).is_err(), "no State");
    assert_eq!(p.choose_move(&b, ReqKind::Turn, &mut Rng::new(1)), 0, "max damage: Earthquake");
    let mut p = LookaheadPlayer::new(Config::parse("lookahead@depth=1,worlds=1,maxsame=3").unwrap());
    let a = p.choose_move(&b, ReqKind::Turn, &mut Rng::new(1));
    let fired: std::collections::BTreeMap<_, _> = p.fired().into_iter().collect();
    assert_eq!((fired["fallback"], fired["mask_same_move"]), (1, 1));
    // max damage over the open actions
    let mut l = legal(&b, ReqKind::Turn);
    l.mask[0] = false;
    let want = players::max_damage::choose(&b, &l, &players::Options::default(), &mut players::estimate::Estimator::new(&b));
    assert!(a != 0 && a < 4 && a == want, "{} {}", a, want);
}

/// `rules=1` over played games: every answer at a turn request is open by the rule function, the counts
/// match it, and the notes list what it closed.
#[test]
fn no_closed_action_is_played() {
    let name = "lookahead@depth=1,worlds=1,rules=1";
    let cfg = EnvConfig { games: 1, seed: 71, team_mode: TeamMode::AsGiven, max_steps: 1000, checks: true, keep_records: true, auto_locked: true, replace_before_rows: true, pickers: [env::Picker::Manual; 2] };
    let mut env = BatchEnv::with_rule(Arc::new(common::pool()), cfg, EnvRule::Battle);
    let mut ps = [by_name(name).unwrap(), by_name("tower").unwrap()];
    let r = rules("rules=1");
    let mut lg = Vec::new();
    let (mut turns, mut with_closed, mut guarded, mut per_rule) = (0u64, 0u64, 0u64, [0u64; 11]);
    while env.games_done < 300 {
        let p = env.pending(0);
        let seat = p.seat as usize;
        let who = (seat + env.games_done as usize) % 2;
        let b: Battle = *env.battle(0, seat);
        let mut rng = Rng::new(env.decisions ^ who as u64);
        let act = match p.kind {
            RequestKind::Preview => preview_action(ps[who].teampreview(&b, &mut rng)).unwrap(),
            k => {
                let rk = if k == RequestKind::Replace { ReqKind::Replace } else { ReqKind::Turn };
                let fb = |p: &dyn Player| p.fired().into_iter().find(|x| x.0 == "fallback").map_or(0, |x| x.1);
                let before = fb(ps[who].as_ref());
                let a = ps[who].choose_move(&b, rk, &mut rng);
                if who == 0 {
                    let c = closed(&r, &b, rk);
                    assert!(!c.iter().any(|x| x.0 == a), "closed action {} played: {:?}", a, c);
                    if rk == ReqKind::Turn {
                        turns += 1;
                        let l = legal(&b, rk);
                        assert!((0..11).any(|x| l.mask[x] && !c.iter().any(|y| y.0 == x)) || l.count() == 0, "all closed");
                        if !c.is_empty() {
                            with_closed += 1;
                            guarded += (fb(ps[0].as_ref()) > before) as u64;
                            let mut seen = [false; 11];
                            for (_, rule) in &c {
                                if !std::mem::replace(&mut seen[*rule as usize], true) {
                                    per_rule[*rule as usize] += 1;
                                }
                            }
                            if let Some(n) = ps[0].search_notes() {
                                let j = battle::json::Json::parse(&n.to_string()).unwrap();
                                let got: Vec<(i64, String)> = j.get("closed").and_then(|x| x.as_arr()).unwrap().iter().map(|x| (x.get("action").unwrap().as_i64().unwrap(), x.get("rule").unwrap().as_str().unwrap().to_string())).collect();
                                let want: Vec<(i64, String)> = c.iter().map(|(a, r)| (*a as i64, r.name().to_string())).collect();
                                assert_eq!(got, want);
                            }
                        }
                    } else {
                        assert!(c.is_empty());
                    }
                }
                a as u16
            }
        };
        env.legal_actions(0, &mut lg);
        env.act(&[if lg.contains(&act) { act } else { lg[0] }]).unwrap();
    }
    assert_eq!(env.counters.rebuilt, env.counters.rebuild_equal, "Battles rebuilt from the record, with the runs");
    let fired: std::collections::BTreeMap<_, _> = ps[0].fired().into_iter().collect();
    println!("turn decisions {}, with something closed {} (the fallback answered {}), per rule {:?}, fired {:?}", turns, with_closed, guarded, per_rule, fired);
    for (k, name) in env::masks::FIRED.iter().enumerate() {
        assert_eq!(fired[name], per_rule[k], "{}", name);
    }
    assert!(with_closed > 50, "{}", with_closed);
    for rule in [Rule::NullMove, Rule::SameMove, Rule::WastedSelf] {
        assert!(per_rule[rule as usize] > 0, "{:?} never closed anything", rule);
    }
}

/// Our three for the leave runs: two that pivot, Golisopod with Emergency Exit, Snorlax with an Eject Button.
fn leavers() -> Vec<SetMsg> {
    vec![
        set("corviknight", None, "pressure", &["uturn", "bravebird", "roost", "bodypress"]),
        set("golisopod", None, "emergencyexit", &["uturn", "liquidation", "knockoff", "firstimpression"]),
        set("snorlax", Some("ejectbutton"), "thickfat", &["bodyslam", "crunch", "protect", "rest"]),
    ]
}

fn pivot(t: &mut T, from: &str, to: &str) {
    t.e(&mv("own", from, "uturn"));
    t.e(&format!(r#"{{"k":"withdraw","side":"own","mon":"{}","pivot":true}}"#, from));
    t.e(&format!(r#"{{"k":"enter","side":"own","mon":"{}"}}"#, to));
}

/// `maxswitches` counts every way our active leaves by our own choice or effect: U-turn, U-turn, then a
/// switch is the third in a row and closes switching at 3.
#[test]
fn pivots_count_towards_the_switch_limit() {
    let mut t = T::new(leavers(), &PV);
    pivot(&mut t, "corviknight", "golisopod");
    t.turn(2);
    pivot(&mut t, "golisopod", "corviknight");
    t.turn(3);
    assert_eq!(t.bt().track.sides[0].leave_run, 2);
    assert!(shut(&t, "maxswitches=3").is_empty());
    assert!(!acts(&shut(&t, "maxswitches=2"), Rule::Switches).is_empty(), "two U-turns are two in a row");
    t.switch("own", "corviknight", "snorlax");
    t.turn(4);
    let tr = t.bt().track.sides[0];
    assert_eq!((tr.leave_run, tr.switch_run), (3, 1), "the switch_run the players read counts switches alone");
    let open: Vec<usize> = (8..11).filter(|&a| t.legal().mask[a]).collect();
    assert!(!open.is_empty());
    assert_eq!(acts(&shut(&t, "maxswitches=3"), Rule::Switches), open);
    assert!(shut(&t, "maxswitches=4").is_empty());
    // a turn the active stays in and moves ends the run
    t.e(&mv("own", "snorlax", "bodyslam"));
    t.turn(5);
    assert_eq!(t.bt().track.sides[0].leave_run, 0);
    assert!(shut(&t, "maxswitches=1").is_empty());
}

/// An Emergency Exit in the middle of a run counts, and so does an Eject Button; a faint's replacement
/// neither counts nor ends the run.
#[test]
fn emergency_exit_and_eject_button_count() {
    let mut t = T::new(leavers(), &PV);
    t.switch("own", "corviknight", "golisopod");
    t.turn(2);
    // turn 2: Golisopod attacks, is hit below half and leaves by Emergency Exit
    t.e(&mv("own", "golisopod", "liquidation"));
    t.e(&mv("opp", "snorlax", "bodyslam"));
    t.e(&hp_own("golisopod", 150, 60));
    t.e(r#"{"k":"enter","side":"own","mon":"corviknight"}"#);
    t.turn(3);
    let tr = t.bt().track.sides[0];
    assert_eq!((tr.leave_run, tr.switch_run), (2, 0), "the Emergency Exit counts");
    assert!(!acts(&shut(&t, "maxswitches=2"), Rule::Switches).is_empty());
    // turn 3: a switch to Snorlax, which then leaves by its Eject Button
    t.switch("own", "corviknight", "snorlax");
    t.turn(4);
    t.e(&mv("opp", "snorlax", "bodyslam"));
    t.e(&hp_own("snorlax", 220, 180));
    t.e(r#"{"k":"item","side":"own","mon":"snorlax","item":"ejectbutton","what":"used"}"#);
    t.e(r#"{"k":"enter","side":"own","mon":"golisopod"}"#);
    t.turn(5);
    assert_eq!(t.bt().track.sides[0].leave_run, 4, "the Eject Button counts");
    assert!(!acts(&shut(&t, "maxswitches=4"), Rule::Switches).is_empty());
    // a faint and its replacement leave the run as it is
    t.e(&mv("opp", "snorlax", "bodyslam"));
    t.e(r#"{"k":"faint","side":"own","mon":"golisopod"}"#);
    t.e(r#"{"k":"enter","side":"own","mon":"corviknight"}"#);
    t.turn(6);
    assert_eq!(t.bt().track.sides[0].leave_run, 0, "a turn our active did not leave by choice ends the run");
}

/// pcsa's live loss (run 20261205-170015 battle 6): three Shadow Balls into Gyarados, the third a KO, then
/// Golisopod comes in; `maxsame=3` must not close the move against the new target. A run counts the same move
/// against the same opposing active only.
#[test]
fn the_same_move_against_a_new_target_starts_a_new_run() {
    let mut t = T::new(fill(vec![chomp(None)]), &PV);
    uses(&mut t, "garchomp", "earthquake", 1, 2);
    // turn 3: the third Earthquake knocks their Snorlax out; Gengar replaces it at the end of the turn
    t.e(&mv("own", "garchomp", "earthquake"));
    t.e(r#"{"k":"faint","side":"opp","mon":"snorlax"}"#);
    t.e(r#"{"k":"enter","side":"opp","mon":"gengar"}"#);
    t.turn(4);
    assert_eq!(t.bt().track.sides[0].same_run, 3, "three in a row against Snorlax");
    assert!(acts(&shut(&t, "maxsame=3"), Rule::SameMove).is_empty(), "a new target: the move stays open");
    // turn 4: Earthquake into Gengar starts a new run of one
    uses(&mut t, "garchomp", "earthquake", 4, 1);
    assert_eq!(t.bt().track.sides[0].same_run, 1);
    uses(&mut t, "garchomp", "earthquake", 5, 2);
    assert_eq!(acts(&shut(&t, "maxsame=3"), Rule::SameMove), vec![0], "three against Gengar: closed");
    // a switch on their side between our moves also starts the run again
    t.switch("opp", "gengar", "corviknight");
    uses(&mut t, "garchomp", "earthquake", 7, 1);
    assert_eq!(t.bt().track.sides[0].same_run, 1);
    assert!(shut(&t, "maxsame=2").is_empty());
}
