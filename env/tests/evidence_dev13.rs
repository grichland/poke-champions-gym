//! The evidence of 0.9.0.dev13 on the live cases that asked for it (pcsa run 20261205-170015, the
//! investigation of 5 Dec, wrong-worlds cases 1, 3 and 4): one-sided turn-order facts, the Scarf fallback of
//! the speed repair and the freed points into HP, and the damage facts. Real cases are replayed from pcsa's
//! live logs (`env/tests/data/live_*.jsonl`: the messages CG was sent, its picks and its orders) over the
//! live builds table's rows for those species (`live_builds_cases.json`, pcsa bebd4a0, the table the run
//! searched; `live_builds_dragapult_0dfcc8e.json`, pcsa's next table, which has Scarf Dragapults).

use battle::json::Json;
use battle::*;
use cg_engine::sim::data::*;
use cg_engine::sim::MonSpec;
use env::worlds::{Checks, Member, World};

/// The Battle after the live messages of `file` up to decision request `seq` (None: all), with our orders.
fn replay(file: &str, seq: Option<i64>) -> Battle {
    let path = format!("{}/tests/data/{}", env!("CARGO_MANIFEST_DIR"), file);
    let text = std::fs::read_to_string(&path).unwrap();
    let mut b = Builder::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let j = Json::parse(line).unwrap();
        if let Some(o) = j.get("order") {
            b.apply(&Input::Order(Order::from_json(o).unwrap()));
            continue;
        }
        if j.get("type").is_none() {
            b.apply(&Input::Picks(Picks::from_json(&j).unwrap()));
            continue;
        }
        let m = Message::from_json(&j).unwrap();
        let stop = matches!((seq, &m.body), (Some(s), Body::DecisionRequest { seq: q, .. }) if *q == s);
        b.apply(&Input::Msg(m));
        if stop {
            break;
        }
    }
    assert!(b.anomalies.is_empty(), "{:?}", b.anomalies);
    b.battle
}

fn slot(b: &Battle, sp: &str) -> usize {
    let id = SpeciesId::from_id(sp).unwrap();
    (0..6).find(|&i| b.sides[1].team[i].species.or(b.sides[1].team[i].preview) == Some(id)).unwrap()
}

fn table(file: &str) -> std::sync::Arc<env::sets::BuildTable> {
    env::sets::builds_file(&format!("{}/tests/data/{}", env!("CARGO_MANIFEST_DIR"), file)).unwrap()
}

fn worlds(b: &Battle, file: &str, checks: Checks) -> Vec<World> {
    let w = env::lookahead::opponent_worlds_with(b, 2, &table(file), 24, None, b.key, checks);
    for x in &w {
        assert!(env::lookahead::world_problems(b, x).is_empty(), "{:?}", env::lookahead::world_problems(b, x));
    }
    w
}

/// Per world holding preview index `i`: (its weight, the member).
fn members(ws: &[World], i: usize) -> Vec<(f64, &Member)> {
    ws.iter().filter_map(|w| w.members.iter().find(|m| m.slot as usize == i).map(|m| (w.weight, m))).collect()
}

/// The weight share of the worlds where member `i` agrees with `f`.
fn share(ws: &[World], i: usize, f: &dyn Fn(&Member) -> bool) -> f64 {
    let ms = members(ws, i);
    let all: f64 = ms.iter().map(|x| x.0).sum();
    ms.iter().filter(|x| f(x.1)).map(|x| x.0).sum::<f64>() / all
}

fn item(m: &Member) -> ItemId {
    m.guess.item.unwrap_or(ItemId::NONE)
}

fn nature(m: &Member) -> &'static str {
    NATURES[m.guess.nature.unwrap() as usize].id
}

/// The checks before 0.9.0.dev13.
const OLD: Checks = Checks::DEV12;

/// Case 1 (battle 20261205T173318, turn 5): their Dragapult's Dragon Darts KO'd our Choice Scarf Garchomp
/// (231) before it acted, which only a Choice Scarf Dragapult does; its first dart took 104. The live table
/// has no Scarf Dragapult; the worlds held Choice Band and Focus Sash ones. Now the turn gives a one-sided
/// fact, no nature and points reach 231, so the Scarf fallback gives the drawn builds a Choice Scarf; with
/// pcsa's next table the Scarf ones are drawn as they are. The damage facts favour Adamant.
#[test]
fn case_1_dragapult_outsped_a_scarf_garchomp() {
    let file = "live_dragapult_scarf.jsonl";
    let b = replay(file, Some(6));
    let d = slot(&b, "dragapult");
    assert_eq!(b.speed.count(d), 0, "no two-sided fact: our Garchomp never moved");
    let one: Vec<_> = b.speed.ones_of(d).copied().collect();
    assert_eq!(one.len(), 1);
    assert_eq!((one[0].turn, one[0].ours, one[0].first), (5, 231, true));
    let dmg: Vec<_> = b.damage.of(d).copied().collect();
    assert_eq!(dmg.len(), 2, "{:?}", dmg);
    let darts = dmg.iter().find(|f| f.by_them).unwrap();
    assert_eq!((darts.before, darts.after, darts.flags), (183, 79, 0));
    let eq = dmg.iter().find(|f| !f.by_them).unwrap();
    assert_eq!((eq.before, eq.after), (100, 27));
    let scarf = cg_engine::sim::data::items::CHOICESCARF;
    // before: no world's Dragapult is fast enough
    let old = worlds(&b, "live_builds_cases.json", OLD);
    assert_eq!(share(&old, d, &|m| item(m) == scarf), 0.0);
    // now: every world's Dragapult holds a Choice Scarf the repair gave it
    let ws = worlds(&b, "live_builds_cases.json", Checks::default());
    for (_, m) in members(&ws, d) {
        assert_eq!(item(m), scarf, "{:?}", m.guess);
        assert!(m.repaired.map_or(false, |r| r.item_changed()), "{:?}", m.repaired);
        assert_eq!(m.speed_dropped, 0);
    }
    let adamant = share(&ws, d, &|m| nature(m) == "adamant");
    assert!(adamant > 0.8, "Adamant fits the 104 dart: {}", adamant);
    // the Scarf fallback off: the speed facts are dropped as before
    let off = worlds(&b, "live_builds_cases.json", Checks { scarf: false, ..Checks::default() });
    assert!(members(&off, d).iter().all(|(_, m)| item(m) != scarf && m.speed_dropped > 0));
    // pcsa's next table holds Scarf Dragapults: drawn as they are, mostly Adamant
    let ws = worlds(&b, "live_builds_dragapult_0dfcc8e.json", Checks::default());
    assert_eq!(share(&ws, d, &|m| item(m) == scarf && m.repaired.is_none()), 1.0);
    let adamant = share(&ws, d, &|m| nature(m) == "adamant");
    assert!(adamant > 0.8, "{}", adamant);
}

/// Case 3 (battle 20261205T170107): our Mega Froslass's Thunderbolt took their Primarina from 100% to 63%
/// on turn 1, then to 24% on turn 2; only an Assault Vest (Modest 32 HP / 32 SpA) explains 37%. The worlds
/// held Sitrus, Chesto and Mystic Water builds.
#[test]
fn case_3_primarina_took_37_percent() {
    let file = "live_primarina_vest.jsonl";
    let vest = cg_engine::sim::data::items::ASSAULTVEST;
    let b = replay(file, Some(1));
    let p = slot(&b, "primarina");
    let f: Vec<_> = b.damage.of(p).copied().collect();
    assert_eq!(f.len(), 2, "{:?}", f);
    let old = worlds(&b, "live_builds_cases.json", OLD);
    let before = share(&old, p, &|m| item(m) == vest);
    let ws = worlds(&b, "live_builds_cases.json", Checks::default());
    let soft = share(&ws, p, &|m| item(m) == vest && nature(m) == "modest");
    let hard = share(&worlds(&b, "live_builds_cases.json", Checks { damage_hard: true, ..Checks::default() }), p, &|m| item(m) == vest && nature(m) == "modest");
    println!("case 3 at the turn-2 decision: Assault Vest Modest {:.3} (before {:.3}), hard {:.3}", soft, before, hard);
    assert!(before < 0.3);
    assert!(soft > 0.5, "by weight, mostly Assault Vest Modest: {}", soft);
    assert_eq!(hard, 1.0);
    for (_, m) in members(&ws, p) {
        assert_eq!(m.damage.facts, 2);
        assert!(m.damage.down > 0 && !m.damage.dropped);
    }
    // the second Thunderbolt (39%) pins it further
    let b = replay(file, Some(3));
    let ws = worlds(&b, "live_builds_cases.json", Checks::default());
    let after = share(&ws, p, &|m| item(m) == vest && nature(m) == "modest");
    assert!(after > soft, "{} {}", after, soft);
}

/// Case 4 (battle 20261205T170945): their Gyarados's Earthquake took 83 from our Froslass (Def 92) on
/// turn 2: 32 Attack points and Adamant; the worlds' top build was Impish 2 Atk. Then Lucario-Mega-Z took
/// our Mega Froslass's Shadow Ball from 100% to 38% after the worlds repaired its speed (1 Speed point):
/// the points the repair freed go to HP now.
#[test]
fn case_4_gyarados_earthquake_and_lucario() {
    let file = "live_gyarados_lucario.jsonl";
    let b = replay(file, Some(2));
    let g = slot(&b, "gyarados");
    let f: Vec<_> = b.damage.of(g).copied().collect();
    assert_eq!(f.len(), 1);
    assert_eq!((f[0].before, f[0].after, f[0].by_them), (145, 62, true));
    let old = worlds(&b, "live_builds_cases.json", OLD);
    let before = share(&old, g, &|m| nature(m) == "adamant");
    let ws = worlds(&b, "live_builds_cases.json", Checks::default());
    let now = share(&ws, g, &|m| nature(m) == "adamant");
    println!("case 4 Gyarados Adamant {:.3} (before {:.3})", now, before);
    assert!(now > 0.9 && before < 0.6, "{} {}", now, before);
    // Lucario-Mega-Z: its speed repaired, every point spent (HP first)
    let b = replay(file, Some(5));
    let l = slot(&b, "lucario");
    assert!(b.speed.count(l) > 0);
    let ws = worlds(&b, "live_builds_cases.json", Checks::default());
    let old = worlds(&b, "live_builds_cases.json", Checks { speedhp: false, ..Checks::default() });
    let total = |m: &Member| m.guess.points.unwrap().iter().map(|&x| x as u32).sum::<u32>();
    let mut repaired = 0;
    for ((_, m), (_, o)) in members(&ws, l).into_iter().zip(members(&old, l)) {
        if let Some(r) = m.repaired {
            repaired += 1;
            assert_eq!(total(m), r.points_before.iter().map(|&x| x as u32).sum::<u32>(), "{:?}", r);
            assert!(m.guess.points.unwrap()[0] > r.points_before[0]);
        }
        if o.repaired.is_some() {
            assert!(total(o) < 66, "the old rule leaves points unspent: {:?}", o.guess.points);
        }
    }
    assert!(repaired > 0);
}

/// The new checks give no verdict where they must not, and the old values come back with them off.
#[test]
fn options_and_old_behaviour() {
    let c = |s: &str| env::lookahead::Config::check(s).map(|c| c.checks);
    assert_eq!(c("lookahead@checks=0"), Ok(Checks::NONE));
    // 0.9.0.dev12's default: also without 0.9.0.dev14's `theirmega`
    assert_eq!(c("lookahead@speed_one=0,scarf=0,speedhp=0,damage=0,theirmega=1"), Ok(Checks::DEV12));
    assert_eq!(c("lookahead@speed_one=0,scarf=0,speedhp=0,damage=0"), Ok(Checks { theirmega: env::worlds::THEIRMEGA_DEFAULT, ..Checks::DEV12 }));
    assert_eq!(c("lookahead@damage_hard=1"), Ok(Checks { damage_hard: true, ..Checks::default() }));
    assert_eq!(c("lookahead@checks=0,damage=1"), Ok(Checks { damage: true, ..Checks::NONE }));
    assert!(Checks::default().damage && !Checks::default().damage_hard);
    // with the new options off the worlds are those of before, whatever the Battle recorded
    for (file, seq) in [("live_dragapult_scarf.jsonl", 6), ("live_primarina_vest.jsonl", 1), ("live_gyarados_lucario.jsonl", 5)] {
        let b = replay(file, Some(seq));
        let mut bare = b;
        bare.damage = Default::default();
        bare.speed.ones = Default::default();
        let ids = |b: &Battle| worlds(b, "live_builds_cases.json", OLD).iter().map(|w| (w.id(), w.weight.to_bits(), w.guesses().iter().map(|g| format!("{:?}", g)).collect::<Vec<_>>())).collect::<Vec<_>>();
        assert_eq!(ids(&b), ids(&bare), "{}", file);
    }
}

/// The damage check itself on case 4's Earthquake: Adamant 32 Atk fits 83, Impish 2 Atk does not; a
/// critical hit or a move the estimate does not follow gives no verdict.
#[test]
fn damage_check_verdicts() {
    let b = replay("live_gyarados_lucario.jsonl", Some(2));
    let g = slot(&b, "gyarados");
    let f = *b.damage.of(g).next().unwrap();
    let gy = |nature: &str, evs: [u8; 6], item: &str| MonSpec {
        species: SpeciesId::from_id("gyarados").unwrap(),
        item: ItemId::from_id(item).unwrap(),
        ability: abilities::INTIMIDATE,
        nature: nature_from_id(nature).unwrap(),
        evs,
        ..Default::default()
    };
    assert_eq!(env::damage::fits(&b, &f, g as u8, &gy("adamant", [32, 32, 0, 0, 0, 2], "gyaradosite")), Some(true));
    assert_eq!(env::damage::fits(&b, &f, g as u8, &gy("impish", [32, 2, 32, 0, 0, 0], "gyaradosite")), Some(false));
    assert_eq!(env::damage::fits(&b, &f, g as u8, &gy("adamant", [32, 32, 0, 0, 0, 2], "lifeorb")), Some(false));
    let crit = battle::facts_damage::DamageFact { flags: battle::facts_damage::df::CRIT, ..f };
    assert_eq!(env::damage::fits(&b, &crit, g as u8, &gy("impish", [32, 2, 32, 0, 0, 0], "gyaradosite")), None);
    let gyro = battle::facts_damage::DamageFact { mv: MoveId::from_id("gyroball").unwrap(), ..f };
    assert_eq!(env::damage::fits(&b, &gyro, g as u8, &gy("impish", [32, 2, 32, 0, 0, 0], "gyaradosite")), None);
    assert!(!env::damage::move_checked(MoveId::from_id("ragefist").unwrap()));
    assert!(env::damage::move_checked(MoveId::from_id("earthquake").unwrap()));
}


/// The attacker abilities the damage check passes over act only on the hits the engine changes (fix18, 9 Dec
/// 2026): a Liquid Voice candidate's Moonblast or Earthquake has a verdict (before, every hit of a Liquid
/// Voice build gave none, so its builds never failed a damage fact and the worlds drifted to them); its Hyper
/// Voice (made Water) has none, its Sparkling Aria (Water already) one. Likewise Steely Spirit only on a Steel
/// move, Fire Mane on a Fire move, Electromorphosis on an Electric one, Piercing Drill on a contact move,
/// Merciless into a poisoned target; Sniper, Battery, Power Spot, Plus and Minus never change a singles hit
/// without a crit. Case 4's Earthquake, its user's ability not shown and its form the plain Gyarados.
#[test]
fn damage_check_attacker_abilities() {
    let b = replay("live_gyarados_lucario.jsonl", Some(2));
    let g = slot(&b, "gyarados");
    let f = *b.damage.of(g).next().unwrap();
    assert!(f.by_them);
    let plain = SpeciesId::from_id("gyarados").unwrap();
    let f = battle::facts_damage::DamageFact { opp: battle::facts_damage::DSide { ability: None, form: plain, types: plain.data().types, ..f.opp }, ..f };
    let with = |ab: &str| MonSpec { species: plain, item: cg_engine::sim::data::items::LEFTOVERS, ability: AbilityId::from_id(ab).unwrap(), nature: nature_from_id("adamant").unwrap(), evs: [32, 32, 0, 0, 0, 2], ..Default::default() };
    let on = |mv: &str| battle::facts_damage::DamageFact { mv: MoveId::from_id(mv).unwrap(), ..f };
    let verdict = |mv: &str, ab: &str| env::damage::fits(&b, &on(mv), g as u8, &with(ab)).is_some();
    // the control: Intimidate changes no hit
    assert!(verdict("earthquake", "intimidate") && verdict("moonblast", "intimidate"));
    // Liquid Voice: a sound move that is not Water becomes Water; nothing else changes
    assert!(verdict("earthquake", "liquidvoice") && verdict("moonblast", "liquidvoice"));
    assert!(!verdict("hypervoice", "liquidvoice") && !verdict("boomburst", "liquidvoice"));
    assert!(verdict("sparklingaria", "liquidvoice") && verdict("hypervoice", "intimidate"));
    // each narrowed ability: no verdict only where it acts
    for (ab, acts, not) in [("steelyspirit", "ironhead", "earthquake"), ("firemane", "flamethrower", "earthquake"), ("electromorphosis", "thunderbolt", "earthquake"), ("windpower", "thunderbolt", "surf"), ("piercingdrill", "waterfall", "earthquake")] {
        assert!(!verdict(acts, ab), "{} on {}", ab, acts);
        assert!(verdict(not, ab), "{} on {}", ab, not);
    }
    // Merciless: a crit into a poisoned target
    assert!(verdict("earthquake", "merciless"));
    let psn = battle::facts_damage::DamageFact { own: battle::facts_damage::DSide { status: Status::Psn, ..f.own }, ..f };
    assert_eq!(env::damage::fits(&b, &psn, g as u8, &with("merciless")), None);
    assert!(env::damage::fits(&b, &psn, g as u8, &with("intimidate")).is_some());
    // nothing for a singles hit without a crit
    for ab in ["sniper", "battery", "powerspot", "plus", "minus"] {
        assert!(verdict("earthquake", ab) && verdict("moonblast", ab), "{}", ab);
    }
    // still passed over on every hit
    for ab in ["parentalbond", "analytic", "protean"] {
        assert!(!verdict("earthquake", ab), "{}", ab);
    }
}

/// What the evidence of 0.9.0.dev13 adds to the Battle (printed: the README's figure).
#[test]
fn battle_size() {
    use std::mem::size_of;
    let ones = size_of::<[[Option<battle::speed::SpeedFact>; battle::speed::ONE_SLOTS]; 6]>();
    println!("bytes: Battle {}, damage facts {}, one-sided speed facts {}, DamageFact {}", size_of::<Battle>(), size_of::<battle::facts_damage::DamageFacts>(), ones, size_of::<battle::facts_damage::DamageFact>());
    assert!(size_of::<battle::facts_damage::DamageFacts>() < 2600);
}

fn fighter(side: Side, sp: &str, nat: &str, pts: [u8; 6], ab: &str, it: Option<&str>) -> players::view::Fighter {
    let s = SpeciesId::from_id(sp).unwrap();
    players::view::Fighter { side, who: None, form: s, types: s.data().types, stats: players::view::build_stats(s, nature_from_id(nat).unwrap(), pts), boosts: Default::default(), ability: AbilityId::from_id(ab), item: it.and_then(ItemId::from_id), no_item: it.is_none(), status: Status::None, hp: 100.0, vols: 0, active: true }
}

/// The shared estimate, as the engine plays it (the review of 6 Dec): a Ground move into a Flying Iron Ball
/// holder is neutral against the whole Pokemon, and a resist Berry is not eaten under Unnerve or As One.
#[test]
fn estimate_iron_ball_and_unnerve() {
    use players::estimate::{estimate_mode, Mode};
    let fv = players::view::FieldView::default();
    let eq = MoveId::from_id("earthquake").unwrap();
    let rhyperior = fighter(Side::Own, "rhyperior", "adamant", [32, 32, 0, 0, 2, 0], "solidrock", Some("leftovers"));
    let corv = |it: &str| fighter(Side::Opp, "corviknight", "impish", [32, 0, 32, 0, 2, 0], "pressure", Some(it));
    let ball = estimate_mode(&fv, &rhyperior, eq, &corv("ironball"), None, Mode::default());
    assert_eq!(ball.effectiveness, 1.0, "neutral, not super effective on Steel");
    assert!(estimate_mode(&fv, &rhyperior, eq, &corv("leftovers"), None, Mode::default()).is_zero(), "no Iron Ball: immune");
    // grounded otherwise (Gravity): the Flying type is left out and Steel's weakness counts
    let grav = players::view::FieldView { gravity: true, ..fv };
    assert_eq!(estimate_mode(&grav, &rhyperior, eq, &corv("ironball"), None, Mode::default()).effectiveness, 2.0);
    let bp = MoveId::from_id("bodypress").unwrap();
    let corv_un = fighter(Side::Opp, "corviknight", "impish", [32, 0, 32, 0, 2, 0], "unnerve", Some("leftovers"));
    let corv_pr = fighter(Side::Opp, "corviknight", "impish", [32, 0, 32, 0, 2, 0], "pressure", Some("leftovers"));
    let mamo = fighter(Side::Own, "mamoswine", "hardy", [0, 3, 20, 0, 23, 20], "thickfat", Some("chopleberry"));
    let bare = fighter(Side::Own, "mamoswine", "hardy", [0, 3, 20, 0, 23, 20], "thickfat", None);
    let h = |a: &players::view::Fighter, d: &players::view::Fighter| estimate_mode(&fv, a, bp, d, None, Mode::default()).max;
    assert_eq!(h(&corv_un, &mamo), h(&corv_un, &bare), "Unnerve: the berry is not eaten");
    assert!(h(&corv_pr, &mamo) < h(&corv_pr, &bare), "without Unnerve it halves the hit");
}

/// The Scarf fallback gives no Choice Scarf to a Pokemon seen using two different moves in one stay.
#[test]
fn scarf_fallback_respects_the_choice_lock() {
    let file = "live_dragapult_scarf.jsonl";
    let mut b = replay(file, Some(6));
    let d = slot(&b, "dragapult");
    b.facts.mons[d] |= battle::facts::F_CHOICE_LOCK;
    let ws = worlds(&b, "live_builds_cases.json", Checks::default());
    for (_, m) in members(&ws, d) {
        assert_ne!(item(m), cg_engine::sim::data::items::CHOICESCARF, "{:?}", m.guess);
    }
}
