//! World quality, from an audit of live lookahead notes: Mega Stones (any
//! number per team, one Mega Evolution per side: after it a teammate keeps its stone and cannot evolve),
//! Item Clause against items a teammate is known to have had (consumed ones too, never broken by a
//! fallback), turn order against the worlds' speeds, and the items that would have shown (Sitrus Berry,
//! Focus Sash). Real cases are replayed from the live-play client's logs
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

/// 24 worlds over the table of the shipped pool's 780 undated teams (`table_before_ladder`, without the
/// dated ladder teams). The live runs searched 5 or 24 worlds, over an earlier shipped pool or over the
/// live-play client's own builds file; this pool reproduces each case here, or a test gives a small table of
/// its own. The ladder teams bring Scolipede builds without a Focus Sash and a slower Regidrago, so on the
/// full shipped table those two cases do not arise (its worlds are checked for Item Clause all the same).
fn worlds(b: &Battle, checks: Checks) -> Vec<World> {
    worlds_in(b, &table_before_ladder(), checks)
}

fn worlds_in(b: &Battle, table: &env::sets::BuildTable, checks: Checks) -> Vec<World> {
    let w = env::lookahead::opponent_worlds_with(b, 2, table, 24, None, b.key, checks);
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

/// The shipped pool's 780 undated teams as a plain teams.json (the cases below arise on them).
fn pool_plain_text() -> String {
    let text = include_str!("../../python/champions_gym/data/teams.json");
    let teams: Vec<&str> = text.lines().map(|l| l.trim_end_matches(&['\r', ','][..])).filter(|l| l.starts_with("[{")).collect();
    assert_eq!(teams.len(), 780);
    format!("[
{}
]
", teams.join(",
"))
}

/// A builds file of `pool_plain_text`, written once per process.
fn pool_plain_path() -> String {
    static P: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    P.get_or_init(|| builds_file(&pool_plain_text())).clone()
}

/// The build table of the 780 undated teams (`builds=` a plain teams.json is read as the shipped pool is).
fn table_before_ladder() -> std::sync::Arc<env::sets::BuildTable> {
    static T: std::sync::OnceLock<std::sync::Arc<env::sets::BuildTable>> = std::sync::OnceLock::new();
    T.get_or_init(|| env::sets::builds_file(&pool_plain_path()).unwrap()).clone()
}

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
/// Evolution clears every other's (a live battle, turn 3, Meganium on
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
    // the pool's table too keeps two stones in some worlds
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

/// After their Meganium Mega Evolved (a live battle, turn 3), Greninja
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
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    // a file per call: tests on other threads write theirs at the same time
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("cg-world-quality-{}-{:016x}-{}", std::process::id(), h.finish(), n));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("builds.json");
    std::fs::write(&p, text).unwrap();
    p.to_str().unwrap().replace('\\', "/")
}

/// A live battle: Grafaiai's Focus Sash was spent on turn 1, and once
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
        // today's shipped table (with the ladder teams): Item Clause holds there too
        for w in worlds_in(&b, &env::sets::default_builds(), Checks::default()) {
            for m in &w.members {
                assert!(!known_items(&b, m.slot).contains(&m.guess.item.unwrap()), "shipped table, turn {}", b.turn);
            }
        }
        let sc = slot(&b, "scolipede");
        before += worlds(&b, Checks::DEV10).iter().flat_map(|w| w.members.iter()).filter(|m| m.slot == sc && m.guess.item == Some(sash)).count();
        checked += 1;
    }
    assert!(checked >= 3 && replaced > 0 && before > 0, "{} {} {}", checked, replaced, before);
}

/// A live battle's Regidrago, flagged by the audit: it moved after our Swampert on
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
    // on a table of four fast Regidrago builds (the shipped pool's undated teams hold one build only)
    let fast_table = env::sets::builds_file(&builds_file(
        r#"{"Regidrago":[{"count":5,"item":"Choice Specs","ability":"Dragon's Maw","moves":["Dragon Energy","Draco Meteor","Earth Power","Dragon Pulse"],"nature":"Modest","evs":{"hp":2,"spa":32,"spe":32}},
        {"count":4,"item":"Choice Scarf","ability":"Dragon's Maw","moves":["Dragon Energy","Draco Meteor","Earth Power","Explosion"],"nature":"Timid","evs":{"hp":2,"spa":32,"spe":32}},
        {"count":4,"item":"Weakness Policy","ability":"Dragon's Maw","moves":["Dragon Dance","Dragon Claw","Earthquake","Fire Fang"],"nature":"Jolly","evs":{"hp":2,"atk":32,"spe":32}},
        {"count":4,"item":"Dragon Fang","ability":"Dragon's Maw","moves":["Dragon Energy","Draco Meteor","Earth Power","Ancient Power"],"nature":"Timid","evs":{"hp":2,"spa":32,"spe":32}}]}"#,
    ))
    .unwrap();
    let ws = worlds_in(&dry, &fast_table, Checks::default());
    let mut repaired = 0;
    for m in ws.iter().flat_map(|w| w.members.iter()).filter(|m| m.slot as usize == r) {
        assert!(m.speed_dropped == 0 && env::speedfix::speed_excluded(&f, &spec(m), false).is_none(), "{:?}", m.guess);
        repaired += m.repaired.is_some() as usize;
    }
    assert!(repaired > 0, "no Regidrago of the table is that slow: the drawn builds are repaired");
}

/// A live battle: our Make It Rain took their Primarina from 100% to 29% on turn 5, it used Sparkling Aria
/// and ate no Sitrus Berry; without the fact the worlds give it one in 96% of their weight for the rest of
/// its stay. The fact is recorded and no world holds one (`berry=0`: the worlds without the fact).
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
        assert!(held(Checks { berry: false, ..Checks::default() }) > 0, "the undated teams' Primarina holds Sitrus Berry");
        assert!(worlds(&b, Checks::default()).iter().flat_map(|w| w.members.iter()).any(|m| m.slot == p && m.kinds & env::worlds::kind_bit(Exclusion::SitrusBerry) != 0));
        checked += 1;
    }
    assert!(checked >= 1);
}

/// A table whose Latios mostly holds a Focus Sash (the live run's own builds file gave it one
/// in 8% of its worlds; the shipped pool's Latios holds none).
fn latios_table() -> std::sync::Arc<env::sets::BuildTable> {
    env::sets::builds_file(&latios_path()).unwrap()
}

/// A live battle: Latios came in at full HP and our Moonblast took it to 0 in one hit with no Focus Sash
/// row; without the fact the worlds still give it a Focus Sash in 8% of their weight (which also keeps
/// the Sash from its teammates there). With a table where Latios holds a Sash in 3 builds of 4:
/// `sash=0` gives it one in some worlds, the default in none.
#[test]
fn latios_fell_from_full_without_a_sash() {
    let file = "live_latios_sash.jsonl";
    let sash = ItemId::from_id("focussash").unwrap();
    let table = latios_table();
    let mut checked = 0;
    for seq in turn_seqs(file) {
        let b = replay(file, Some(seq));
        let l = slot(&b, "latios");
        if !b.sides[1].team[l as usize].fainted {
            assert_eq!(b.facts.mons[l as usize] & battle::facts_items::F_SASH, 0);
            continue;
        }
        assert_ne!(b.facts.mons[l as usize] & battle::facts_items::F_SASH, 0, "turn {}", b.turn);
        let held = |c: Checks| env::lookahead::opponent_worlds_with(&b, 2, &table, 24, None, b.key, c).iter().flat_map(|w| w.members.iter()).filter(|m| m.slot == l && m.guess.item == Some(sash)).count();
        assert!(held(Checks { sash: false, ..Checks::default() }) > 0, "turn {}", b.turn);
        assert_eq!(held(Checks::default()), 0, "turn {}", b.turn);
        checked += 1;
    }
    assert!(checked >= 3);
}

// ---------------------------------------------------------------------------------------------------------
// The notes and the rule counts

/// Every opposing member of every world in a decision's notes.
fn note_members(n: &Json) -> Vec<Json> {
    n.get("worlds").and_then(|w| w.as_arr()).into_iter().flatten().flat_map(|w| w.get("three").and_then(|t| t.as_arr()).cloned().unwrap_or_default()).collect()
}

/// A depth-1 lookahead's decision at `seq` of `file`: its notes and rule counts.
fn decide(file: &str, seq: i64, opts: &str) -> (Json, Vec<(&'static str, u64)>) {
    use players::Player;
    let b = replay(file, Some(seq));
    let mut p = env::lookahead::LookaheadPlayer::new(env::lookahead::Config::check(&format!("lookahead@depth=1,worlds=24{}", opts)).unwrap());
    p.choose_move(&b, ReqKind::Turn, &mut players::Rng::new(3));
    (p.search_notes().expect("notes"), p.fired())
}

fn count(f: &[(&'static str, u64)], k: &str) -> u64 {
    f.iter().find(|x| x.0 == k).map_or_else(|| panic!("no count {}", k), |x| x.1)
}

#[test]
fn notes_name_replaced_items_and_counts_follow() {
    // Scolipede's Focus Sash replaced (Item Clause against Grafaiai's spent one)
    let file = "live_grafaiai_scolipede.jsonl";
    let seq = *turn_seqs(file).last().unwrap();
    // over the undated teams' table, as the live run (see `worlds`)
    let pool = format!(",builds={}", pool_plain_path());
    let (n, f) = decide(file, seq, &pool);
    let ms = note_members(&n);
    let rep: Vec<&Json> = ms.iter().filter_map(|m| m.get("replaced")).collect();
    assert!(!rep.is_empty(), "{}", n.to_string());
    for r in &rep {
        assert_eq!(r.get("why").and_then(|x| x.as_str()), Some("item_clause"));
        assert!(r.get("item").and_then(|x| x.as_str()).is_some());
    }
    assert!(ms.iter().any(|m| m.get("mon").and_then(|x| x.as_str()) == Some("scolipede") && m.get("replaced").and_then(|r| r.get("item")).and_then(|x| x.as_str()) == Some("focussash")));
    assert!(ms.iter().all(|m| m.get("reasons").map_or(false, |r| r.get("sitrus_berry").is_some() && r.get("focus_sash").is_some())));
    assert!(count(&f, "items_replaced") >= 1 && count(&f, "excl_item_clause") >= 1, "{:?}", f);
    let (_, f0) = decide(file, seq, &format!("{},clause=0", pool));
    assert_eq!(count(&f0, "items_replaced"), 0);
    // the Sitrus Berry and Focus Sash checks
    let file = "live_primarina_sitrus.jsonl";
    let seq = turn_seqs(file).into_iter().find(|&q| replay(file, Some(q)).turn == 6).unwrap();
    let (n, f) = decide(file, seq, "");
    assert_eq!(count(&f, "excl_sitrus_berry"), 1);
    assert!(note_members(&n).iter().any(|m| m.get("mon").and_then(|x| x.as_str()) == Some("primarina") && m.get("reasons").and_then(|r| r.get("sitrus_berry")).is_some()));
    assert_eq!(count(&decide(file, seq, ",berry=0").1, "excl_sitrus_berry"), 0);
    let file = "live_latios_sash.jsonl";
    let path = latios_path();
    let seq = *turn_seqs(file).last().unwrap();
    let (_, f) = decide(file, seq, &format!(",builds={}", path));
    assert_eq!(count(&f, "excl_focus_sash"), 1);
    assert_eq!(count(&decide(file, seq, &format!(",builds={},sash=0", path)).1, "excl_focus_sash"), 0);
}

/// The Latios table's file.
fn latios_path() -> String {
    builds_file(r#"{"Latios":[{"count":3,"item":"Focus Sash","ability":"Levitate","moves":["Draco Meteor","Psyshock","Calm Mind","Recover"],"nature":"Timid","evs":{"hp":2,"spa":32,"spe":32}},
        {"count":1,"item":"Life Orb","ability":"Levitate","moves":["Draco Meteor","Psyshock","Calm Mind","Recover"],"nature":"Timid","evs":{"hp":2,"spa":32,"spe":32}}]}"#)
}

#[test]
fn notes_say_whether_a_stone_holder_can_still_evolve() {
    let file = "live_meganium_greninja.jsonl";
    let path = builds_file(r#"{"Greninja":[{"count":3,"item":"Greninjite","ability":"Protean","moves":["Sludge Wave","Dark Pulse","Hydro Pump","Ice Beam"],"nature":"Timid","evs":{"hp":2,"spa":32,"spe":32}}],
        "Meganium":[{"count":3,"item":"Meganiumite","ability":"Overgrow","moves":["Solar Beam","Giga Drain","Earth Power","Synthesis"],"nature":"Modest","evs":{"hp":2,"spa":32,"spe":32}}]}"#);
    let can = |n: &Json, mon: &str| -> Vec<Option<bool>> { note_members(n).iter().filter(|m| m.get("mon").and_then(|x| x.as_str()) == Some(mon)).map(|m| m.get("can_mega").map(|x| matches!(x, Json::Bool(true)))).collect() };
    // before their Mega: every stone holder may evolve
    let (n, _) = decide(file, 2, &format!(",builds={}", path));
    assert!(!can(&n, "meganium").is_empty() && can(&n, "meganium").iter().all(|x| *x == Some(true)));
    assert!(can(&n, "greninja").iter().all(|x| *x == Some(true)) && !can(&n, "greninja").is_empty());
    // after Meganium's: Greninja keeps its stone and may not; the Mega itself carries no key
    let (n, _) = decide(file, *turn_seqs(file).last().unwrap(), &format!(",builds={}", path));
    assert!(!can(&n, "greninja").is_empty() && can(&n, "greninja").iter().all(|x| *x == Some(false)));
    assert!(can(&n, "meganium").iter().all(|x| x.is_none()));
}

// ---------------------------------------------------------------------------------------------------------
// Hand-made battles: Illusion and Item Clause, a replaced item against the speed facts

fn own_set(species: &str, item: &str, ability: &str, moves: [&str; 4], spe: i32) -> SetMsg {
    SetMsg { species: species.into(), item: Some(item.into()), ability: ability.into(), moves: moves.iter().map(|m| m.to_string()).collect(), nature: None, points: None, stats: [160, 100, 100, 100, 100, spe] }
}

fn msg(body: Body) -> Input {
    Input::Msg(Message { v: CONTRACT_VERSION.into(), battle: "b-world-quality".into(), body })
}

fn ev(b: &mut Builder, list: &[&str]) {
    let events = list.iter().map(|j| Event::from_json(&Json::parse(j).unwrap()).unwrap()).collect();
    b.apply(&msg(Body::Events { events, fallback: None }));
}

fn turn_request(b: &mut Builder, seq: i64) {
    b.apply(&msg(Body::DecisionRequest { seq, kind: ReqKind::Turn, deadline_ms: None, refused: None, retry: false, screen_offer: None }));
}

/// Our Gholdengo (Choice Scarf, Speed 140: 210) against their lead `lead`, whose item row shows `shown`;
/// then `lead` gives way to Garchomp, which moves before our Gholdengo the next turn.
fn shown_then_garchomp(preview: [&str; 6], lead: &str, shown: &str) -> Battle {
    let mut b = Builder::new();
    let own = vec![
        own_set("gholdengo", "choicescarf", "goodasgold", ["makeitrain", "shadowball", "nastyplot", "recover"], 140),
        own_set("primarina", "leftovers", "torrent", ["moonblast", "hypervoice", "hyperbeam", "surf"], 100),
        own_set("mamoswine", "leftovers", "thickfat", ["earthquake", "iceshard", "iciclecrash", "rest"], 100),
    ];
    b.apply(&msg(Body::BattleStart { own_team: own, opp_preview: preview.iter().map(|s| Some(s.to_string())).collect() }));
    b.apply(&Input::Picks(Picks { picks: vec![0, 1, 2] }));
    ev(&mut b, &[r#"{"k":"turn","n":1}"#, &format!(r#"{{"k":"enter","side":"opp","mon":"{}"}}"#, lead), r#"{"k":"enter","side":"own","mon":"gholdengo"}"#]);
    turn_request(&mut b, 1);
    ev(&mut b, &[
        &format!(r#"{{"k":"item","side":"opp","mon":"{}","item":"{}","what":"activated"}}"#, lead, shown),
        &format!(r#"{{"k":"withdraw","side":"opp","mon":"{}"}}"#, lead),
        r#"{"k":"enter","side":"opp","mon":"garchomp"}"#,
        r#"{"k":"move","side":"own","mon":"gholdengo","move":"nastyplot"}"#,
        r#"{"k":"turn","n":2}"#,
    ]);
    turn_request(&mut b, 2);
    ev(&mut b, &[r#"{"k":"move","side":"opp","mon":"garchomp","move":"earthquake"}"#, r#"{"k":"move","side":"own","mon":"gholdengo","move":"nastyplot"}"#, r#"{"k":"turn","n":3}"#]);
    turn_request(&mut b, 3);
    assert!(b.anomalies.is_empty(), "{:?}", b.anomalies);
    b.battle
}

const GARCHOMP_SCARF: &str = r#"{"count":5,"item":"Choice Scarf","ability":"Rough Skin","moves":["Earthquake","Dragon Claw","Stone Edge","Fire Fang"],"nature":"Jolly","evs":{"hp":2,"atk":32,"spe":32}}"#;

/// Rotom-Wash showed Leftovers; Corviknight's and Rotom-Wash's every build holds Leftovers. With or without a
/// possible Illusion (a Zoroark-Hisui in their preview), a world gives Rotom-Wash its Leftovers (the battle's
/// word), so Corviknight's is replaced in every world, whatever the draw order (Corviknight first in preview
/// order here), no world holds Leftovers twice, and no member is noted `replaced` while it kept its item.
/// Without the possible Illusion, Item Clause against the shown item is also hard (`worlds::hard_clause`).
#[test]
fn an_item_shown_is_its_holders_in_every_world() {
    let corv = r#"{"count":3,"item":"Leftovers","ability":"Pressure","moves":["Brave Bird","Roost","U-turn","Iron Defense"],"nature":"Impish","evs":{"hp":32,"def":32,"spd":2}}"#;
    let rotom = r#"{"count":3,"item":"Leftovers","ability":"Levitate","moves":["Hydro Pump","Volt Switch","Will-O-Wisp","Pain Split"],"nature":"Bold","evs":{"hp":32,"def":32,"spd":2}}"#;
    let table = env::sets::builds_file(&builds_file(&format!(r#"{{"Garchomp":[{}],"Corviknight":[{}],"Rotom-Wash":[{}]}}"#, GARCHOMP_SCARF, corv, rotom))).unwrap();
    let left = ItemId::from_id("leftovers").unwrap();
    for (zoroark, preview) in [(true, ["corviknight", "garchomp", "rotomwash", "zoroarkhisui", "dragonite", "gyarados"]), (false, ["corviknight", "garchomp", "rotomwash", "gengar", "dragonite", "gyarados"])] {
        let b = shown_then_garchomp(preview, "rotomwash", "leftovers");
        assert_eq!(battle::speed::illusion_possible(&b), zoroark);
        assert_eq!(env::worlds::hard_clause(&b, Checks::default(), false), !zoroark);
        let (c, r) = (slot(&b, "corviknight"), slot(&b, "rotomwash"));
        let ws = env::lookahead::opponent_worlds_with(&b, 2, &table, 24, None, b.key, Checks::default());
        let mut corv_seen = 0;
        for w in &ws {
            assert!(env::lookahead::world_problems(&b, w).is_empty());
            let items: Vec<ItemId> = w.members.iter().map(|m| m.guess.item.unwrap()).collect();
            for (x, it) in items.iter().enumerate() {
                assert!(!items[..x].contains(it), "zoroark {}: {} holds {} twice", zoroark, w.id(), it.id());
            }
            for m in &w.members {
                assert!(m.replaced.map_or(true, |(from, _)| Some(from) != m.guess.item), "a replacement that kept its item: {:?}", m.guess);
                if m.slot == r {
                    assert_eq!((m.guess.item, m.replaced), (Some(left), None));
                }
                if m.slot == c {
                    corv_seen += 1;
                    assert_eq!(m.replaced.map(|x| x.0), Some(left));
                }
            }
        }
        assert!(corv_seen > 0);
    }
}

/// Garchomp moved before our 210-Speed Gholdengo: only its Choice Scarf builds fit, and Rotom-Wash showed a
/// Choice Scarf. Its item is replaced; no other item fits the order and no nature or points reach 211, so
/// the speed facts are dropped (named in the notes) instead of a world keeping a contradiction.
#[test]
fn a_replaced_item_meets_the_speed_facts() {
    let b = shown_then_garchomp(["rotomwash", "garchomp", "corviknight", "gengar", "dragonite", "gyarados"], "rotomwash", "choicescarf");
    let g = slot(&b, "garchomp") as usize;
    let f: Vec<_> = b.speed.of(g).copied().collect();
    assert_eq!(f.len(), 1);
    assert!(f[0].first && f[0].ours == 210);
    let table = env::sets::builds_file(&builds_file(&format!(r#"{{"Garchomp":[{}]}}"#, GARCHOMP_SCARF))).unwrap();
    let ws = env::lookahead::opponent_worlds_with(&b, 2, &table, 24, None, b.key, Checks::default());
    let gs: Vec<&Member> = ws.iter().flat_map(|w| w.members.iter()).filter(|m| m.slot as usize == g).collect();
    assert!(!gs.is_empty());
    let spec = |m: &Member| cg_engine::sim::MonSpec { species: SpeciesId::from_id("garchomp").unwrap(), item: m.guess.item.unwrap(), ability: m.guess.ability.unwrap(), nature: m.guess.nature.unwrap(), evs: m.guess.points.unwrap(), ..Default::default() };
    for m in &gs {
        assert_eq!(m.replaced.map(|r| (r.0.id(), r.1)), Some(("choicescarf", Exclusion::ItemClause)));
        assert!(m.guess.item.map(|i| i.id()) != Some("choicescarf"));
        let contradicts = env::speedfix::speed_excluded(&f, &spec(m), false).is_some();
        assert!(!contradicts || m.speed_dropped > 0, "a world keeps a contradiction: {:?}", m.guess);
        assert!(m.speed_dropped > 0 && m.repaired.is_none(), "{:?} {:?} {:?}", m.guess, m.repaired, m.speed_dropped);
    }
    // the speed check off: nothing to drop
    let ws = env::lookahead::opponent_worlds_with(&b, 2, &table, 24, None, b.key, Checks { speed: false, speedfix: false, ..Checks::default() });
    assert!(ws.iter().flat_map(|w| w.members.iter()).filter(|m| m.slot as usize == g).all(|m| m.speed_dropped == 0));
}

// ---------------------------------------------------------------------------------------------------------
// The audit of the live-play client's battles

/// Every turn decision of every live battle under `CG_PCSA_RUNS` (the live-play client's `output/runs`
/// folder; each
/// `<run>/battle-<n>/cg-messages.jsonl` is read), 24 worlds over `CG_PCSA_BUILDS` (a builds file; else the
/// shipped pool): Item Clause broken, items replaced, worlds contradicting any turn order seen (also those
/// older than the four kept), same-priority move turns recorded or silent, Sitrus Berry and Focus Sash facts
/// and those an item shown later contradicts, and States offering a second Mega Evolution. Skipped when
/// `CG_PCSA_RUNS` is unset. Run: `CG_PCSA_RUNS=<client>/output/runs
/// CG_PCSA_BUILDS=<client>/assets/sets/lookahead_builds.json cargo test --release -p env --test
/// world_quality -- --ignored audit_pcsa_runs --nocapture`, with `<client>` the live-play client's folder.
#[test]
#[ignore]
fn audit_pcsa_runs() {
    use battle::speed::{First, SpeedFact};
    let Ok(root) = std::env::var("CG_PCSA_RUNS") else {
        println!("CG_PCSA_RUNS not set: nothing audited");
        return;
    };
    let table = match std::env::var("CG_PCSA_BUILDS") {
        Ok(p) => env::sets::builds_file(&p).unwrap(),
        Err(_) => env::sets::default_builds(),
    };
    let mut files: Vec<std::path::PathBuf> = Vec::new();
    for run in std::fs::read_dir(&root).unwrap().flatten() {
        for bat in std::fs::read_dir(run.path()).into_iter().flatten().flatten() {
            let f = bat.path().join("cg-messages.jsonl");
            if bat.file_name().to_string_lossy().starts_with("battle-") && f.exists() {
                files.push(f);
            }
        }
    }
    files.sort();
    let mut c: std::collections::BTreeMap<&str, u64> = Default::default();
    for path in &files {
        let mut bld = Builder::new();
        let mut all: Vec<Vec<SpeedFact>> = vec![Vec::new(); 6];
        let mut first_fact: [[bool; 6]; 2] = [[false; 6]; 2];
        for line in std::fs::read_to_string(path).unwrap().lines() {
            let Ok(e) = Json::parse(line) else { continue };
            let Some(m) = e.get("message") else { continue };
            match e.get("dir").and_then(|d| d.as_str()) {
                Some("received") => {
                    if let Some(p) = m.get("picks") {
                        let mut o = Json::obj();
                        o.set("picks", p.clone());
                        if let Ok(p) = Picks::from_json(&o) {
                            bld.apply(&Input::Picks(p));
                        }
                    }
                    continue;
                }
                Some("sent") => {}
                _ => continue,
            }
            let Ok(msg) = Message::from_json(m) else { continue };
            let is_turn = matches!(msg.body, Body::DecisionRequest { kind: ReqKind::Turn, .. });
            if let Body::Events { events, fallback: None } = &msg.body {
                for e in events {
                    if matches!(e, Event::Turn { .. }) {
                        let p = bld.battle.speed.pend;
                        if let [First::Move(a, pa), First::Move(o, po)] = p.first {
                            let pr = |m: MoveId, p: Option<i32>| p.unwrap_or(m.data().priority as i32);
                            if pr(a, pa) == pr(o, po) {
                                *c.entry(if p.snap.is_some() && !p.dead { "same_priority_turns_recorded" } else { "same_priority_turns_silent" }).or_default() += 1;
                            }
                        }
                    }
                    bld.apply_event(e);
                }
            } else {
                bld.apply(&Input::Msg(msg));
            }
            for i in 0..6 {
                for f in bld.battle.speed.of(i) {
                    if !all[i].iter().any(|x| x.turn == f.turn) {
                        all[i].push(*f);
                    }
                }
                for (k, bit) in [battle::facts_items::F_SITRUS, battle::facts_items::F_SASH].into_iter().enumerate() {
                    first_fact[k][i] |= bld.battle.facts.mons[i] & bit != 0;
                }
            }
            if !is_turn {
                continue;
            }
            let b = &bld.battle;
            let free = env::from_battle::items_may_move(b);
            *c.entry("turn_decisions").or_default() += 1;
            for w in env::lookahead::opponent_worlds_with(b, 2, &table, 24, None, b.key, Checks::default()) {
                *c.entry("worlds").or_default() += 1;
                if b.sides[1].mega_used {
                    let st = env::from_battle::state_from_battle(b, ReqKind::Turn, 0, &w.guesses(), &[None; 6], 1).unwrap().0;
                    *c.entry("worlds_after_their_mega").or_default() += 1;
                    if st.options()[1].mega || st.sides[1].mons.iter().any(|m| m.can_mega.is_some()) {
                        *c.entry("states_offering_a_second_mega").or_default() += 1;
                    }
                }
                for m in &w.members {
                    let it = m.guess.item.unwrap_or(ItemId::NONE);
                    if !it.is_none() && env::worlds::hard_items(b, m.slot, Checks::default(), free).contains(&it) {
                        *c.entry("members_holding_an_item_a_teammate_had").or_default() += 1;
                    }
                    if m.replaced.is_some() {
                        *c.entry("members_with_an_item_replaced").or_default() += 1;
                    }
                    if (it == ItemId::from_id("sitrusberry").unwrap() && first_fact[0][m.slot as usize]) || (it == ItemId::from_id("focussash").unwrap() && first_fact[1][m.slot as usize]) {
                        *c.entry("members_holding_an_item_against_its_fact").or_default() += 1;
                    }
                    let t = &b.sides[1].team[m.slot as usize];
                    let g = &m.guess;
                    if let (Some(sp), false) = (t.species.or(t.preview), all[m.slot as usize].is_empty() || m.speed_dropped > 0) {
                        let spec = cg_engine::sim::MonSpec { species: sp, item: it, ability: g.ability.unwrap_or(AbilityId::NONE), nature: g.nature.unwrap_or(0), evs: g.points.unwrap_or([0; 6]), ..Default::default() };
                        if env::speedfix::speed_excluded(&all[m.slot as usize], &spec, free).is_some() {
                            *c.entry("members_contradicting_a_turn_order").or_default() += 1;
                        }
                    }
                }
            }
        }
        *c.entry("battles").or_default() += 1;
        for i in 0..6 {
            let shown = match bld.battle.sides[1].team[i].item {
                ItemState::Held(x) | ItemState::Gone(Some(x)) => Some(x),
                _ => None,
            };
            for (k, (name, it)) in [("sitrus_berry", "sitrusberry"), ("focus_sash", "focussash")].into_iter().enumerate() {
                if first_fact[k][i] {
                    *c.entry(if k == 0 { "facts_sitrus_berry" } else { "facts_focus_sash" }).or_default() += 1;
                    if shown == ItemId::from_id(it) {
                        *c.entry(if k == 0 { "false_facts_sitrus_berry" } else { "false_facts_focus_sash" }).or_default() += 1;
                        println!("a false {} fact: {} slot {}", name, path.display(), i);
                    }
                }
            }
        }
    }
    println!("{:?}", c);
    assert_eq!(c.get("members_holding_an_item_a_teammate_had").copied().unwrap_or(0), 0);
    assert_eq!(c.get("states_offering_a_second_mega").copied().unwrap_or(0), 0);
}
