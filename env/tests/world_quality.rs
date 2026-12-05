//! World quality (0.9.0.dev11, pcsa's reviewers' audit of live lookahead notes, 5 Dec): Mega Stones (any
//! number per team, one Mega Evolution per side: after it a teammate keeps its stone and cannot evolve),
//! Item Clause against items a teammate is known to have had (consumed ones too, never broken by a
//! fallback), turn order against the worlds' speeds, and the items that would have shown (Sitrus Berry,
//! Focus Sash). Real cases are replayed from pcsa's live logs
//! (`env/tests/data/live_*.jsonl`: the messages CG was sent, and its team preview picks).

use battle::json::Json;
use battle::*;
use cg_engine::sim::data::*;

/// The Battle after the live messages of `file` up to decision request `seq` (None: all), each events
/// message's events kept by `keep`.
fn replay_with(file: &str, seq: Option<i64>, keep: &dyn Fn(&Event) -> bool) -> Battle {
    let path = format!("{}/tests/data/{}", env!("CARGO_MANIFEST_DIR"), file);
    let text = std::fs::read_to_string(&path).unwrap();
    let mut b = Builder::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let j = Json::parse(line).unwrap();
        if j.get("type").is_none() {
            b.apply(&Input::Picks(Picks::from_json(&j).unwrap()));
            continue;
        }
        let mut m = Message::from_json(&j).unwrap();
        if let Body::Events { events, .. } = &mut m.body {
            events.retain(|e| keep(e));
        }
        let stop = matches!((seq, &m.body), (Some(s), Body::DecisionRequest { seq: q, .. }) if *q == s);
        b.apply(&Input::Msg(m));
        if stop {
            break;
        }
    }
    assert!(b.anomalies.is_empty(), "{:?}", b.anomalies);
    b.battle
}

fn replay(file: &str, seq: Option<i64>) -> Battle {
    replay_with(file, seq, &|_| true)
}

/// The turn decision requests of `file`, in order.
fn turn_seqs(file: &str) -> Vec<i64> {
    let path = format!("{}/tests/data/{}", env!("CARGO_MANIFEST_DIR"), file);
    std::fs::read_to_string(&path)
        .unwrap()
        .lines()
        .filter_map(|l| {
            let j = Json::parse(l).ok()?;
            (j.get("type")?.as_str()? == "decision_request" && j.get("kind")?.as_str()? == "turn").then(|| j.get("seq")?.as_f64().map(|x| x as i64)).flatten()
        })
        .collect()
}

fn slot(b: &Battle, sp: &str) -> u8 {
    let id = SpeciesId::from_id(sp).unwrap();
    (0..6u8).find(|&i| b.sides[1].team[i as usize].species.or(b.sides[1].team[i as usize].preview) == Some(id)).unwrap()
}

/// pcsa's live worlds then: 24 (the shipped pool's table: these runs gave no `builds=`).
fn worlds(b: &Battle, checks: Checks) -> Vec<World> {
    let table = env::sets::default_builds();
    let w = env::lookahead::opponent_worlds_with(b, 2, &table, 24, None, b.key, checks);
    for x in &w {
        assert!(env::lookahead::world_problems(b, x).is_empty(), "{:?}", env::lookahead::world_problems(b, x));
    }
    w
}

fn usable_stone(m: &Member, b: &Battle) -> bool {
    let sp = b.sides[1].team[m.slot as usize].species.or(b.sides[1].team[m.slot as usize].preview).unwrap();
    m.guess.item.map_or(false, |i| i.data().mega_stone.iter().any(|(from, _)| *from == sp))
}

use env::worlds::{known_items, Checks, Exclusion, Member, World};

/// A table whose every Meganium and Greninja holds its Mega Stone (the moves agree with what they showed).
fn stone_table() -> std::sync::Arc<env::sets::BuildTable> {
    let path = builds_file(r#"{"Greninja":[{"count":3,"item":"Greninjite","ability":"Protean","moves":["Sludge Wave","Dark Pulse","Hydro Pump","Ice Beam"],"nature":"Timid","evs":{"hp":2,"spa":32,"spe":32}}],
        "Meganium":[{"count":3,"item":"Meganiumite","ability":"Overgrow","moves":["Solar Beam","Giga Drain","Earth Power","Synthesis"],"nature":"Modest","evs":{"hp":2,"spa":32,"spe":32}}]}"#);
    env::sets::builds_file(&path).unwrap()
}

/// The State of world `w` of `b` at a turn request.
fn state_of(b: &Battle, w: &World) -> cg_engine::sim::state::State {
    env::from_battle::state_from_battle(b, ReqKind::Turn, 0, &w.guesses(), &[None; 6], 1).unwrap().0
}

/// Before any Mega Evolution a world may hold two Mega Stone holders (a team may carry any number of
/// stones), each able to evolve; in a searched line only one of the side evolves: the engine's first Mega
/// Evolution clears every other's (live, 4 Dec: pcsa run 20261204-151740, battle 2, turn 3, Meganium on
/// the field, Greninja unseen).
#[test]
fn two_stone_holders_before_a_mega_one_evolves() {
    let file = "live_meganium_greninja.jsonl";
    let b = replay(file, Some(2));
    assert!(!b.sides[1].mega_used);
    let (me, gr) = (slot(&b, "meganium"), slot(&b, "greninja"));
    let table = stone_table();
    let ws = env::lookahead::opponent_worlds_with(&b, 2, &table, 24, None, b.key, Checks::default());
    let both: Vec<&World> = ws.iter().filter(|w| w.members.iter().any(|m| m.slot == gr)).collect();
    assert!(!both.is_empty());
    // the shipped pool too keeps two stones in some worlds
    assert!(worlds(&b, Checks::default()).iter().any(|w| w.members.iter().filter(|m| usable_stone(m, &b)).count() >= 2));
    for w in both {
        assert!(w.members.iter().filter(|m| m.slot == me || m.slot == gr).all(|m| usable_stone(m, &b) && m.replaced.is_none()), "{}", w.id());
        let mut st = state_of(&b, w);
        let k = |sp: &str| st.sides[1].mons.iter().position(|m| m.species == SpeciesId::from_id(sp).unwrap()).unwrap();
        let (km, kg) = (k("meganium"), k("greninja"));
        assert!(st.sides[1].mons[km].can_mega.is_some() && st.sides[1].mons[kg].can_mega.is_some() && !st.sides[1].mega_spent);
        let o = st.options();
        assert!(o[1].mega, "Meganium on the field may evolve");
        let mut first = None;
        env::batch::each_turn_action(&o[0], |a| {
            first.get_or_insert(a);
        });
        let ours = env::batch::choice_of(&o[0], first.unwrap());
        let i = (0..4).find(|&i| o[1].moves[i]).unwrap() as u8;
        st.step([ours, Some(cg_engine::sim::Choice::Move { index: i, mega: true })], &mut cg_engine::sim::outcome::Seeded::new(5)).unwrap();
        assert!(st.sides[1].mons[km].species.data().is_mega && st.sides[1].mega_spent);
        assert!(st.sides[1].mons[kg].can_mega.is_none(), "Greninja keeps its stone but may no longer evolve");
        assert_eq!(st.sides[1].mons[kg].item, ItemId::from_id("greninjite").unwrap());
        assert!(st.sides[1].mons.iter().all(|m| m.can_mega.is_none()));
    }
}

/// After their Meganium Mega Evolved (live, 4 Dec: pcsa run 20261204-151740, battle 2, turn 3), Greninja
/// keeps its Greninjite in the worlds that drew it, in its base form, and the State built for every world
/// knows the side's Mega is spent: no member can evolve, so the search never offers or plays a second Mega
/// Evolution. Item Clause still holds: no teammate holds Meganium's stone or another's item.
#[test]
fn a_teammate_keeps_its_stone_after_a_mega_and_cannot_evolve() {
    let file = "live_meganium_greninja.jsonl";
    let mut checked = 0;
    for seq in turn_seqs(file) {
        let b = replay(file, Some(seq));
        if !b.sides[1].mega_used {
            continue;
        }
        let gr = slot(&b, "greninja");
        for (name, table) in [("shipped", env::sets::default_builds()), ("stones", stone_table())] {
            let ws = env::lookahead::opponent_worlds_with(&b, 2, &table, 24, None, b.key, Checks::default());
            let mut stones = 0;
            for w in &ws {
                assert!(env::lookahead::world_problems(&b, w).is_empty());
                let items: Vec<ItemId> = w.members.iter().map(|m| m.guess.item.unwrap()).collect();
                for (x, m) in w.members.iter().enumerate() {
                    assert!(!items[..x].contains(&items[x]) && !known_items(&b, m.slot).contains(&items[x]), "{} turn {}: {:?}", name, b.turn, items);
                    assert!(m.slot != gr || m.replaced.is_none(), "Greninja's stone is kept: {:?}", m.replaced);
                }
                stones += w.members.iter().filter(|m| m.slot == gr && usable_stone(m, &b)).count();
                let st = state_of(&b, w);
                assert!(st.sides[1].mega_spent && st.sides[1].mons.iter().all(|m| m.can_mega.is_none()), "{} {}", name, w.id());
                assert!(!st.options()[1].mega);
                if let Some(g) = st.sides[1].mons.iter().find(|m| m.species.id().starts_with("greninja")) {
                    assert!(!g.species.data().is_mega);
                }
            }
            if name == "stones" {
                assert!(stones > 0, "Greninja keeps Greninjite");
            }
        }
        checked += 1;
    }
    assert!(checked >= 3);
}

/// A builds file in a fresh temporary directory.
fn builds_file(text: &str) -> String {
    let dir = std::env::temp_dir().join(format!("cg-world-quality-{}-{}", std::process::id(), text.len()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("builds.json");
    std::fs::write(&p, text).unwrap();
    p.to_str().unwrap().replace('\\', "/")
}

/// Live, 4 Dec (pcsa run 20261204-180742, battle 2): Grafaiai's Focus Sash was spent on turn 1, and once
/// Scolipede showed Protect and Iron Defense every world gave it a Focus Sash: every Scolipede build of the
/// table with those moves holds one, and Item Clause against an item another of theirs had was dropped when
/// it left nothing. Now the drawn build keeps its moves and spread and takes its next item.
#[test]
fn item_clause_holds_against_a_spent_item() {
    let file = "live_grafaiai_scolipede.jsonl";
    let sash = ItemId::from_id("focussash").unwrap();
    let (mut checked, mut replaced, mut before) = (0, 0, 0);
    for seq in turn_seqs(file) {
        let b = replay(file, Some(seq));
        let g = slot(&b, "grafaiai");
        if b.sides[1].team[g as usize].item != ItemState::Gone(Some(sash)) {
            continue;
        }
        for w in worlds(&b, Checks::default()) {
            for m in &w.members {
                let it = m.guess.item.unwrap();
                assert!(!known_items(&b, m.slot).contains(&it), "turn {}: {} holds {}", b.turn, m.slot, it.id());
                // replaced: an item another of theirs had, or one a teammate drew before in this world
                if let Some((from, why)) = m.replaced {
                    let drawn = w.members.iter().any(|x| x.slot != m.slot && x.guess.item == Some(from));
                    assert!(why == Exclusion::ItemClause && (known_items(&b, m.slot).contains(&from) || drawn), "{} {:?}", from.id(), why);
                    replaced += (from == sash) as usize;
                }
            }
        }
        let sc = slot(&b, "scolipede");
        before += worlds(&b, Checks::DEV10).iter().flat_map(|w| w.members.iter()).filter(|m| m.slot == sc && m.guess.item == Some(sash)).count();
        checked += 1;
    }
    assert!(checked >= 3 && replaced > 0 && before > 0, "{} {} {}", checked, replaced, before);
}

/// Live, 4 Dec (pcsa run 20261204-151740, battle 1), the reviewers' Regidrago: it moved after our Swampert on
/// turn 5 and worlds kept a Choice Scarf Regidrago (217 Speed) above Swampert's 112. No contradiction: our
/// Swampert Mega Evolved that turn and Mega Swampert has Swift Swim under the rain Pelipper set (122 x 2 =
/// 244), the speed fact was recorded at 244, and no Regidrago reaches it. Without the rain (the weather row
/// taken out) the same order bounds Regidrago at 122, and every world's Regidrago fits it, repaired or not.
#[test]
fn regidrago_after_a_swift_swim_mega_swampert() {
    let file = "live_regidrago_swampert.jsonl";
    let b = replay(file, Some(7));
    let r = slot(&b, "regidrago") as usize;
    let f: Vec<_> = b.speed.of(r).copied().collect();
    assert_eq!(f.len(), 1);
    assert_eq!((f[0].turn, f[0].ours, f[0].first), (5, 244, false));
    let scarf = ItemId::from_id("choicescarf").unwrap();
    let ws = worlds(&b, Checks::default());
    let fast: Vec<_> = ws.iter().flat_map(|w| w.members.iter()).filter(|m| m.slot as usize == r).collect();
    assert!(fast.iter().any(|m| m.guess.item == Some(scarf)), "a Scarf Regidrago (217) fits a 244 Swampert");
    let spec = |m: &Member| cg_engine::sim::MonSpec { species: SpeciesId::from_id("regidrago").unwrap(), item: m.guess.item.unwrap(), ability: m.guess.ability.unwrap(), nature: m.guess.nature.unwrap(), evs: m.guess.points.unwrap(), ..Default::default() };
    for m in &fast {
        assert!(env::speedfix::speed_excluded(&f, &spec(m), false).is_none());
    }
    // the rain taken out: our Mega Swampert at 122
    let dry = replay_with(file, Some(7), &|e| !matches!(e, Event::Weather { .. }));
    let f: Vec<_> = dry.speed.of(r).copied().collect();
    assert_eq!((f[0].ours, f[0].first), (122, false));
    let ws = worlds(&dry, Checks::default());
    let mut repaired = 0;
    for m in ws.iter().flat_map(|w| w.members.iter()).filter(|m| m.slot as usize == r) {
        assert!(m.speed_dropped == 0 && env::speedfix::speed_excluded(&f, &spec(m), false).is_none(), "{:?}", m.guess);
        repaired += m.repaired.is_some() as usize;
    }
    assert!(repaired > 0, "no Regidrago of the table is that slow: the drawn builds are repaired");
}

/// Live, 5 Dec (pcsa run 20261205-014827, battle 16): our Make It Rain took their Primarina from 100% to
/// 29% on turn 5, it used Sparkling Aria and ate no Sitrus Berry; the worlds gave it one in 96% of their
/// weight for the rest of its stay. Now the fact is recorded and no world holds one (`berry=0`: as before).
#[test]
fn primarina_ate_no_sitrus_at_29_percent() {
    let file = "live_primarina_sitrus.jsonl";
    let sitrus = ItemId::from_id("sitrusberry").unwrap();
    let mut checked = 0;
    for seq in turn_seqs(file) {
        let b = replay(file, Some(seq));
        let p = slot(&b, "primarina");
        if b.turn < 6 {
            assert_eq!(b.facts.mons[p as usize] & battle::facts_items::F_SITRUS, 0, "turn {}", b.turn);
            continue;
        }
        assert_ne!(b.facts.mons[p as usize] & battle::facts_items::F_SITRUS, 0, "turn {}", b.turn);
        let held = |c: Checks| worlds(&b, c).iter().flat_map(|w| w.members.iter()).filter(|m| m.slot == p && m.guess.item == Some(sitrus)).count();
        assert_eq!(held(Checks::default()), 0);
        assert!(held(Checks { berry: false, ..Checks::default() }) > 0, "the shipped pool's Primarina holds Sitrus Berry");
        assert!(worlds(&b, Checks::default()).iter().flat_map(|w| w.members.iter()).any(|m| m.slot == p && m.kinds & env::worlds::kind_bit(Exclusion::SitrusBerry) != 0));
        checked += 1;
    }
    assert!(checked >= 1);
}

/// Live, 5 Dec (pcsa run 20261205-014827, battle 18): Latios came in at full HP and our Moonblast took it to
/// 0 in one hit with no Focus Sash row; the worlds still gave it a Focus Sash in 8% of their weight (which
/// also kept the Sash from its teammates there).
#[test]
fn latios_fell_from_full_without_a_sash() {
    let file = "live_latios_sash.jsonl";
    let sash = ItemId::from_id("focussash").unwrap();
    let mut checked = 0;
    for seq in turn_seqs(file) {
        let b = replay(file, Some(seq));
        let l = slot(&b, "latios");
        if !b.sides[1].team[l as usize].fainted {
            continue;
        }
        assert_ne!(b.facts.mons[l as usize] & battle::facts_items::F_SASH, 0, "turn {}", b.turn);
        let held = |c: Checks| worlds(&b, c).iter().flat_map(|w| w.members.iter()).filter(|m| m.slot == l && m.guess.item == Some(sash)).count();
        assert_eq!(held(Checks::default()), 0);
        checked += 1;
    }
    assert!(checked >= 3);
}
