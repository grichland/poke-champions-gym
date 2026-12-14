//! Complete opposing builds in every world (`env::complete`, the owner's decision of 4 Dec 2026): the live
//! cases of pcsa run run-D (Mega Charizard Y with Heat Wave, Torkoal with Scorching Sands,
//! Rhyperior with no build in the pool), the function match (`movefix`), Ditto, legality of every build
//! over many worlds of played games, and determinism.

mod common;

use battle::{Battle, ItemState, ReqKind};
use cg_engine::sim::data::*;
use env::batch::preview_action;
use env::builtin::by_name;
use env::complete::BuildKind;
use env::lookahead::{opponent_worlds_scaled, opponent_worlds_with, world_problems, Config, LookaheadPlayer};
use env::ruleset::Ruleset;
use env::sets::BuildTable;
use env::teams::{Json, TeamMode, TeamPool};
use env::worlds::{Checks, Member, World};
use env::{BatchEnv, EnvConfig, RequestKind};
use players::Rng;
use std::sync::Arc;

fn sp(x: &str) -> SpeciesId {
    SpeciesId::from_id(x).unwrap()
}

fn mv(x: &str) -> MoveId {
    MoveId::from_id(x).unwrap()
}

/// A Battle at turn 8: their six shown at preview, `lead` (preview index 0) on the field with `moves`
/// revealed.
fn battle(six: [&str; 6], moves: &[&str]) -> Battle {
    let mut b = Battle { started: true, turn: 8, ..Battle::default() };
    for (i, s) in six.iter().enumerate() {
        b.sides[1].team[i].preview = SpeciesId::from_id(s);
    }
    let m = &mut b.sides[1].team[0];
    m.species = Some(sp(six[0]));
    m.form = m.species;
    m.seen = true;
    m.was_lead = true;
    for (k, x) in moves.iter().enumerate() {
        m.moves[k] = Some(mv(x));
    }
    b.sides[1].active.slot = Some(0);
    b
}

/// Mega Charizard Y in front, as live.
fn charizard_y(moves: &[&str]) -> Battle {
    let mut b = battle(["charizard", "garchomp", "gholdengo", "rotomwash", "dragonite", "corviknight"], moves);
    let m = &mut b.sides[1].team[0];
    m.form = Some(sp("charizardmegay"));
    m.mega = true;
    m.base_ability = AbilityId::from_id("drought");
    m.ability = m.base_ability;
    b
}

/// The build table of the shipped pool before pcsa's dated ladder teams of 4-5 Dec 2026 joined it (its
/// undated teams: 874 then, 869 since 0.9.0.dev17 dropped five incoherent ones): the live cases below are
/// pinned to it. Those ladder teams hold the builds the live cases
/// lacked (Rhyperior; Torkoal with Scorching Sands; Mega Charizard Y with Air Slash, Ancient Power and a Fire
/// attack), so the shipped table now has a build for each (`the_ladder_teams_hold_the_live_cases`).
fn table_before_ladder() -> BuildTable {
    let p = common::pool();
    let undated: Vec<[cg_engine::sim::MonSpec; 6]> = p.teams.iter().zip(&p.dates).filter(|(_, d)| d.is_none()).map(|(t, _)| *t).collect();
    assert_eq!(undated.len(), 869);
    BuildTable::of(&undated)
}

fn worlds(b: &Battle, table: &BuildTable, checks: Checks) -> Vec<World> {
    opponent_worlds_with(b, 2, table, 5, None, 17, checks)
}

fn lead(w: &World) -> &Member {
    w.members.iter().find(|m| m.slot == 0).unwrap()
}

fn complete(b: &Battle, ws: &[World]) {
    for w in ws {
        assert!(world_problems(b, w).is_empty(), "{}: {:?}", w.id(), world_problems(b, w));
        for m in &w.members {
            let g = &m.guess;
            assert!(g.item.map_or(false, |i| !i.is_none()) && g.ability.is_some() && g.nature.is_some() && g.points.is_some(), "{:?}", g);
        }
    }
}

#[test]
fn charizard_y_with_heat_wave() {
    let table = table_before_ladder();
    // Air Slash, Ancient Power and Heat Wave: no Y build has a Flying, a Rock and a Fire attack, so the fill
    // makes one; it keeps the Mega Stone and takes the species' most common move of a new type (Solar Beam)
    let b = charizard_y(&["airslash", "ancientpower", "heatwave"]);
    let ws = worlds(&b, &table, Checks::ALL);
    complete(&b, &ws);
    for w in &ws {
        let m = lead(w);
        let g = &m.guess;
        assert_eq!(m.build, BuildKind::Generated, "{}", w.id());
        assert_eq!(g.moves.len(), 4);
        for x in ["airslash", "ancientpower", "heatwave", "solarbeam"] {
            assert!(g.moves.contains(&mv(x)), "{:?}", g.moves);
        }
        assert_eq!(g.item, ItemId::from_id("charizarditey"));
        assert_eq!(g.ability, AbilityId::from_id("blaze"));
        assert_eq!(NATURES[g.nature.unwrap() as usize].plus, Some(Stat::Spa), "a special attacker: {:?}", g);
    }
    // Air Slash and Heat Wave: the builds with Air Slash and a Fire attack, Heat Wave in the Fire attack's
    // slot, the rest kept (Solar Beam where the build had it)
    let b = charizard_y(&["airslash", "heatwave"]);
    let ws = worlds(&b, &table, Checks::ALL);
    complete(&b, &ws);
    let cands = table.get(sp("charizard"));
    let mut solar = 0;
    for w in &ws {
        let m = lead(w);
        let g = &m.guess;
        assert_eq!(m.build, BuildKind::Matched, "{}", w.id());
        assert!(w.id().contains("-m"), "{}", w.id());
        assert!(!m.given);
        assert_eq!(m.passed_over as usize, cands.len(), "every table build passed over: {}", w.id());
        assert_eq!(m.movefix.len(), 1);
        let (out, inn) = m.movefix[0];
        assert_eq!(inn, mv("heatwave"));
        assert_eq!(out.data().ty, Type::Fire);
        assert!(out.data().category != Category::Status);
        // the table build it came from: Heat Wave put back as the move it replaced
        let orig: Vec<MoveId> = g.moves.iter().map(|&x| if x == inn { out } else { x }).collect();
        let from = cands.iter().find(|c| {
            let mut a: Vec<MoveId> = c.spec.moves[..c.spec.nmoves as usize].to_vec();
            let mut o = orig.clone();
            a.sort();
            o.sort();
            a == o && Some(c.spec.item) == g.item && Some(c.spec.nature) == g.nature && Some(c.spec.evs) == g.points
        });
        let from = from.unwrap_or_else(|| panic!("no table build behind {:?}", g));
        assert_eq!(from.spec.moves.contains(&mv("solarbeam")), g.moves.contains(&mv("solarbeam")));
        solar += g.moves.contains(&mv("solarbeam")) as usize;
        assert_eq!(g.item, ItemId::from_id("charizarditey"));
    }
    assert!(solar > 0, "Solar Beam kept in some world");
    // movefix=0: no function match, the fill instead (still complete)
    let off = worlds(&b, &table, Checks { movefix: false, ..Checks::ALL });
    complete(&b, &off);
    assert!(off.iter().all(|w| lead(w).build == BuildKind::Generated && lead(w).movefix.is_empty()));
}

#[test]
fn torkoal_with_scorching_sands() {
    let table = table_before_ladder();
    assert!(!table.get(sp("torkoal")).is_empty());
    let b = battle(["torkoal", "venusaur", "gholdengo", "rotomwash", "dragonite", "corviknight"], &["scorchingsands", "temperflare"]);
    let ws = worlds(&b, &table, Checks::ALL);
    complete(&b, &ws);
    for w in &ws {
        let m = lead(w);
        let g = &m.guess;
        // no Torkoal build has a Ground attack: the fill, its moves from Torkoal's builds
        assert_eq!(m.build, BuildKind::Generated);
        assert_eq!(g.moves.len(), 4);
        assert!(g.moves.contains(&mv("scorchingsands")) && g.moves.contains(&mv("temperflare")));
        assert!(g.moves.contains(&mv("stealthrock")), "{:?}", g.moves);
        assert_eq!(g.ability, AbilityId::from_id("drought"));
        assert!(g.item.map_or(false, |i| !i.is_none()));
    }
}

#[test]
fn rhyperior_without_a_build() {
    let table = table_before_ladder();
    assert!(table.get(sp("rhyperior")).is_empty(), "the pool before the ladder teams has no Rhyperior");
    // turn 1, nothing revealed, and it has not entered: every world holding it holds a full build
    let mut b = battle(["garchomp", "rhyperior", "gholdengo", "rotomwash", "dragonite", "corviknight"], &[]);
    b.turn = 1;
    let ws = worlds(&b, &table, Checks::ALL);
    complete(&b, &ws);
    let rh: Vec<&Member> = ws.iter().flat_map(|w| w.members.iter()).filter(|m| m.slot == 1).collect();
    assert!(!rh.is_empty());
    for m in &rh {
        let g = &m.guess;
        assert_eq!(m.build, BuildKind::Generated);
        assert_eq!(g.moves.len(), 4);
        assert!(g.moves.iter().all(|x| env::complete::move_legal(sp("rhyperior"), *x)));
        assert!(g.moves.iter().any(|x| [Type::Ground, Type::Rock].contains(&x.data().ty) && x.data().category == Category::Physical), "a physical STAB: {:?}", g.moves);
        assert!(sp("rhyperior").data().abilities.contains(&g.ability.unwrap()));
        assert_eq!(NATURES[g.nature.unwrap() as usize].plus, Some(Stat::Atk));
        // slow: bulk, not Speed
        assert_eq!(g.points, Some([32, 32, 0, 0, 2, 0]));
    }
    // and once it is out with a move shown, the move is kept
    let mut b = battle(["rhyperior", "garchomp", "gholdengo", "rotomwash", "dragonite", "corviknight"], &["rockslide"]);
    b.sides[1].team[0].item = ItemState::Held(ItemId::from_id("weaknesspolicy").unwrap());
    let ws = worlds(&b, &table, Checks::ALL);
    complete(&b, &ws);
    for w in &ws {
        let g = &lead(w).guess;
        assert!(g.moves.contains(&mv("rockslide")) && g.moves.len() == 4);
        assert_eq!(g.item, ItemId::from_id("weaknesspolicy"), "the item shown");
    }
}

/// With the ladder teams the shipped table has a build for each live case: matched, not made by the fill.
#[test]
fn the_ladder_teams_hold_the_live_cases() {
    let table = env::sets::default_builds();
    assert!(!table.get(sp("rhyperior")).is_empty());
    let mut b = battle(["garchomp", "rhyperior", "gholdengo", "rotomwash", "dragonite", "corviknight"], &[]);
    b.turn = 1;
    let ws = worlds(&b, &table, Checks::ALL);
    complete(&b, &ws);
    assert!(ws.iter().flat_map(|w| w.members.iter()).filter(|m| m.slot == 1).all(|m| m.build != BuildKind::Generated));
    for b in [
        battle(["torkoal", "venusaur", "gholdengo", "rotomwash", "dragonite", "corviknight"], &["scorchingsands", "temperflare"]),
        charizard_y(&["airslash", "ancientpower", "heatwave"]),
    ] {
        let ws = worlds(&b, &table, Checks::ALL);
        complete(&b, &ws);
        for w in &ws {
            assert_eq!(lead(w).build, BuildKind::Matched, "{}", w.id());
        }
    }
}

#[test]
fn item_clause_in_the_fill() {
    // their Garchomp is known to hold Life Orb: Rhyperior's fill takes another item
    let table = env::sets::default_builds();
    let mut b = battle(["garchomp", "rhyperior", "gholdengo", "rotomwash", "dragonite", "corviknight"], &["earthquake"]);
    b.sides[1].team[0].item = ItemState::Held(items::LIFEORB);
    let ws = worlds(&b, &table, Checks::ALL);
    complete(&b, &ws);
    for w in &ws {
        let items: Vec<ItemId> = w.members.iter().filter_map(|m| m.guess.item).collect();
        for m in w.members.iter().filter(|m| m.slot == 1) {
            assert_ne!(m.guess.item, Some(items::LIFEORB), "{}", w.id());
        }
        let mut d = items.clone();
        d.sort();
        d.dedup();
        assert_eq!(d.len(), items.len(), "no item twice in {}: {:?}", w.id(), items);
    }
}

#[test]
fn ditto_keeps_one_move() {
    // no table at all: every build from the fill; Ditto has one legal move
    let empty = BuildTable::default();
    let b = battle(["ditto", "garchomp", "gholdengo", "rotomwash", "dragonite", "corviknight"], &["transform"]);
    let ws = worlds(&b, &empty, Checks::ALL);
    complete(&b, &ws);
    for w in &ws {
        assert_eq!(lead(w).guess.moves, vec![mv("transform")]);
        assert!(w.members.iter().all(|m| m.build == BuildKind::Generated));
        for m in w.members.iter().filter(|m| m.slot != 0) {
            assert_eq!(m.guess.moves.len(), 4);
        }
    }
}

#[test]
fn a_short_build_from_a_file_is_topped_up() {
    // a builds file whose Garchomp has three moves and no item
    let text = r#"{"Garchomp": [{"count": 3, "item": "", "ability": "Rough Skin", "moves": ["Earthquake", "Dragon Claw", "Swords Dance"], "nature": "Jolly", "evs": {"hp": 2, "atk": 32, "spe": 32}}]}"#;
    let t = BuildTable::from_json(text).unwrap();
    let b = battle(["garchomp", "gholdengo", "rotomwash", "dragonite", "corviknight", "rhyperior"], &["earthquake"]);
    let ws = worlds(&b, &t, Checks::ALL);
    complete(&b, &ws);
    for w in &ws {
        let m = lead(w);
        assert_eq!((m.build, m.topped), (BuildKind::Exact, true));
        assert_eq!(m.guess.moves.len(), 4);
        assert_eq!(&m.guess.moves[..3], &[mv("earthquake"), mv("dragonclaw"), mv("swordsdance")]);
        assert_eq!(m.guess.nature, nature_from_id("jolly"));
        assert_eq!(m.guess.points, Some([2, 32, 0, 0, 0, 32]));
    }
}

/// Every turn and replace Battle of `games` games of tower against max damage on the shipped pool.
fn battles(games: u64, seed: u64) -> Vec<(Battle, ReqKind)> {
    battles_in(common::pool(), games, seed)
}

fn rig_pool() -> TeamPool {
    TeamPool::from_file(concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/rig/data/teams.json")).unwrap()
}

/// `battles` on another pool.
fn battles_in(pool: TeamPool, games: u64, seed: u64) -> Vec<(Battle, ReqKind)> {
    let cfg = EnvConfig { games: 1, seed, team_mode: TeamMode::AsGiven, max_steps: 1000, checks: false, keep_records: false, auto_locked: true, replace_before_rows: true, pickers: [env::Picker::Manual; 2] };
    let mut env = BatchEnv::new(Arc::new(pool), cfg);
    let mut ps = [by_name("tower").unwrap(), by_name("max_damage").unwrap()];
    let mut out = vec![];
    let mut rng = Rng::new(seed);
    let mut lg = Vec::new();
    while env.games_done < games {
        let p = env.pending(0);
        let seat = p.seat as usize;
        let b = *env.battle(0, seat);
        let act = match p.kind {
            RequestKind::Preview => preview_action(ps[seat].teampreview(&b, &mut rng)).unwrap(),
            k => {
                let rk = if k == RequestKind::Replace { ReqKind::Replace } else { ReqKind::Turn };
                out.push((b, rk));
                ps[seat].choose_move(&b, rk, &mut rng) as u16
            }
        };
        env.legal_actions(0, &mut lg);
        env.act(&[if lg.contains(&act) { act } else { lg[0] }]).unwrap();
    }
    out
}

/// A world member's build as a teams.json set, for the ruleset's checker.
fn set_json(b: &Battle, m: &Member) -> Json {
    let mon = &b.sides[1].team[m.slot as usize];
    let s = mon.species.or(mon.preview).unwrap();
    let g = &m.guess;
    let st = |x: &str| Json::Str(x.to_string());
    let evs = ["hp", "atk", "def", "spa", "spd", "spe"].iter().enumerate().map(|(k, n)| (n.to_string(), Json::Num(g.points.map_or(0, |p| p[k]) as f64))).collect();
    Json::Obj(vec![
        ("species".into(), st(s.id())),
        ("item".into(), st(g.item.map_or("", |i| i.id()))),
        ("ability".into(), st(g.ability.map_or("", |a| a.id()))),
        ("moves".into(), Json::Arr(g.moves.iter().map(|x| st(x.id())).collect())),
        ("nature".into(), st(g.nature.map_or("", |n| NATURES[n as usize].id))),
        ("evs".into(), Json::Obj(evs)),
    ])
}

#[test]
fn every_build_is_complete_and_legal() {
    let rules = Ruleset::load("regmd-singles").unwrap();
    // the shipped pool's table (as the games' teams), none at all (every build from the fill), and the rig
    // pool's (other builds: matched and generated ones)
    let rig = rig_pool();
    let tables = [("shipped", (*env::sets::default_builds()).clone()), ("none", BuildTable::default()), ("rig", BuildTable::of(&rig.teams))];
    // games on the shipped pool, then on the rig pool (100 and 60 games: the rig table matches a few builds
    // by function in the shipped pool's games, 5 in 100 with pcsa's bebd4a0 ladder teams; 60 gave 5 before)
    let mut bs = battles(100, 91);
    bs.extend(battles_in(rig_pool(), 60, 92));
    for (name, t) in &tables {
        let mut kinds = [0u64; 4];
        let mut sets = 0;
        for (i, (b, _)) in bs.iter().enumerate() {
            for checks in [Checks::ALL, Checks { movefix: false, ..Checks::ALL }] {
                let ws = opponent_worlds_with(b, 2, t, 5, None, i as u64, checks);
                for w in &ws {
                    assert!(world_problems(b, w).is_empty(), "{} {}: {:?}", name, w.id(), world_problems(b, w));
                    for m in &w.members {
                        kinds[m.build as usize] += 1;
                        sets += 1;
                        let problems: Vec<String> = rules.check_team(&Json::Arr(vec![set_json(b, m)])).into_iter().filter(|p| p.kind != "team size" && !p.is_warning()).map(|p| format!("{}: {}", p.kind, p.msg)).collect();
                        let revealed = env::complete::revealed_moves(&b.sides[1].team[m.slot as usize]);
                        // a move the battle showed is the battle's word, whatever the ruleset says
                        let problems: Vec<&String> = problems.iter().filter(|p| !revealed.iter().any(|r| p.contains(r.id()))).collect();
                        assert!(problems.is_empty(), "{} {}: {:?} {:?}", name, w.id(), problems, m.guess);
                    }
                }
            }
        }
        println!("table {}: {} builds checked, by kind (given, exact, matched, generated) {:?}", name, sets, kinds);
        assert!(sets > 1000);
        if *name == "none" {
            assert_eq!(kinds[3], sets);
        }
        if *name == "rig" {
            assert!(kinds[2] > 0 && kinds[3] > 0, "{:?}", kinds);
        }
    }
}

#[test]
fn movefix_0_matches_as_before_where_nothing_is_matched() {
    // a world with no member matched by function is the same with movefix 0 and 1
    let rig = TeamPool::from_file(concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/rig/data/teams.json")).unwrap();
    let t = BuildTable::of(&rig.teams);
    // 60 games: in 0.9.0.dev13's shipped pool the first 30 meet no match (472 decisions, 0 with one; 30 sufficed
    // before; 60 give 922 and 24)
    let bs = battles(60, 93);
    let (mut same, mut differ) = (0, 0);
    for (i, (b, _)) in bs.iter().enumerate() {
        let on = opponent_worlds_with(b, 2, &t, 5, None, i as u64, Checks::ALL);
        let off = opponent_worlds_with(b, 2, &t, 5, None, i as u64, Checks { movefix: false, ..Checks::ALL });
        if on.iter().all(|w| w.members.iter().all(|m| m.build != BuildKind::Matched)) {
            assert_eq!(format!("{:?}", on), format!("{:?}", off));
            same += 1;
        } else {
            differ += 1;
        }
        // the same key, the same worlds
        assert_eq!(format!("{:?}", on), format!("{:?}", opponent_worlds_with(b, 2, &t, 5, None, i as u64, Checks::ALL)));
    }
    println!("decisions without a match {}, with {}", same, differ);
    assert!(same > 0 && differ > 0);
}

#[test]
fn one_world_is_complete() {
    // worlds=1: every build the caller does not give is made by the fill
    let bs = battles(20, 95);
    let mut p = LookaheadPlayer::new(Config::parse("lookahead@depth=1,worlds=1").unwrap());
    let mut n = 0;
    for (i, (b, k)) in bs.iter().enumerate() {
        let Ok(an) = p.analyse(b, *k, i as u64) else { continue };
        for r in &an.runs {
            assert!(r.members.iter().all(|m| m.build == BuildKind::Generated && m.given));
            let w = World { completion: 0, three: String::new(), draw: 0, weight: 1.0, members: r.members.clone(), holders: 0, theirmega: None };
            assert!(world_problems(b, &w).is_empty(), "{:?}", world_problems(b, &w));
            n += 1;
        }
    }
    assert!(n > 100);
}

#[test]
fn an_illusion_users_moves_are_kept() {
    // Zoroark-Hisui under Goodra-Hisui's name: moves Goodra-Hisui cannot learn are the battle's word, kept,
    // and the build is still complete (nothing reported)
    let table = env::sets::default_builds();
    let b = battle(["goodrahisui", "garchomp", "gholdengo", "rotomwash", "dragonite", "corviknight"], &["shadowball", "bittermalice"]);
    assert!(!obs::can_learn(sp("goodrahisui"), mv("bittermalice")));
    let ws = worlds(&b, &table, Checks::ALL);
    complete(&b, &ws);
    for w in &ws {
        let g = &lead(w).guess;
        assert!(g.moves.contains(&mv("shadowball")) && g.moves.contains(&mv("bittermalice")) && g.moves.len() == 4, "{:?}", g.moves);
    }
}

#[test]
fn a_build_the_rules_refuse_is_mended() {
    // a table made by hand (no checks): Gengar with Earthquake and Rough Skin, three moves, no item
    let mut moves = [MoveId::NONE; 4];
    for (k, x) in ["earthquake", "shadowball", "sludgebomb"].iter().enumerate() {
        moves[k] = mv(x);
    }
    let bad = cg_engine::sim::MonSpec { species: sp("gengar"), item: ItemId::NONE, ability: AbilityId::from_id("roughskin").unwrap(), moves, nmoves: 3, nature: nature_from_id("timid").unwrap(), evs: [2, 0, 0, 32, 0, 32], gender: 1 };
    let t = BuildTable::of(&[[bad; 6]]);
    let b = battle(["gengar", "garchomp", "gholdengo", "rotomwash", "dragonite", "corviknight"], &["shadowball"]);
    let ws = worlds(&b, &t, Checks::ALL);
    complete(&b, &ws);
    for w in &ws {
        let m = lead(w);
        assert_eq!((m.build, m.topped), (BuildKind::Exact, true));
        assert!(!m.guess.moves.contains(&mv("earthquake")) && m.guess.moves.contains(&mv("sludgebomb")));
        assert!(sp("gengar").data().abilities.contains(&m.guess.ability.unwrap()));
        assert_eq!(m.guess.points, Some([2, 0, 0, 32, 0, 32]), "its legal nature and points kept");
    }
}

#[test]
fn world_accuracy_options_off_are_as_before() {
    // the world-accuracy branch's options (14 Dec 2026): off, the worlds as before; `cover` 1 without a floor
    // is the counts themselves as the proposal (every importance ratio 1), so the same builds and weights
    let t = table_before_ladder();
    let bs = battles(20, 7);
    let mut n = 0;
    for (i, (b, _)) in bs.iter().enumerate() {
        let base = opponent_worlds_with(b, 2, &t, 16, None, i as u64, Checks::ALL);
        let off = format!("{:?}", base);
        assert_eq!(off, format!("{:?}", opponent_worlds_scaled(b, 2, &t, 16, None, i as u64, Checks::ALL, None)));
        assert_eq!(off, format!("{:?}", opponent_worlds_scaled(b, 2, &t, 16, None, i as u64, Checks::ALL, Some(&|_, _| 1.0))));
        assert_eq!(off, format!("{:?}", opponent_worlds_with(b, 2, &t, 16, None, i as u64, Checks { choices: 0.0, cover: 0.0, choicebeta: 3.0, coverfloor: 0.2, ..Checks::ALL })));
        let cov = opponent_worlds_with(b, 2, &t, 16, None, i as u64, Checks { cover: 1.0, ..Checks::ALL });
        assert_eq!(base.len(), cov.len());
        for (x, y) in base.iter().zip(&cov) {
            assert_eq!(format!("{:?}", x.members), format!("{:?}", y.members));
            assert!((x.weight - y.weight).abs() < 1e-9, "{} {}", x.weight, y.weight);
        }
        n += 1;
    }
    assert!(n > 100);
    // `backoff` with L 1: the table's own builds at their shares, nothing made
    let bo = t.backoff(&env::sets::Backoff { lambda: 1.0, ..Default::default() });
    for (a, b) in t.by.iter().zip(&bo.by) {
        assert_eq!(a.len(), b.len());
        let (na, nb): (f64, f64) = (a.iter().map(|c| c.count as f64).sum(), b.iter().map(|c| c.count as f64).sum());
        for (x, y) in a.iter().zip(b) {
            assert_eq!(x.spec, y.spec);
            assert!((x.count as f64 / na - y.count as f64 / nb).abs() < 1e-5);
        }
    }
}
