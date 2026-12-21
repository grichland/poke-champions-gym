//! The `lookahead` Player: names and options, legal choices with every check on, determinism, rule
//! counts, depth 2, the fallback when no State can be built, and that only its Battle decides.

mod common;

use battle::{legal, Battle, ReqKind};
use env::batch::preview_action;
use env::builtin::{by_name, lookahead_config, NAMES};
use env::from_battle::state_from_battle;
use env::lookahead::{opponent_three, opponent_worlds, Config, LookaheadPlayer};
use env::teams::{TeamMode, TeamPool};
use env::{BatchEnv, EnvConfig, RequestKind, Rule};
use players::{Player, Rng};
use std::collections::BTreeMap;
use std::sync::Arc;

/// One turn, one world: the mechanics tests' player (fast; the default is tested on a few games).
const LA1: &str = "lookahead@depth=1,worlds=1";

fn la1() -> Config {
    Config::parse(LA1).unwrap()
}

#[test]
fn names_and_options() {
    // one name, its depth an option: `lookahead2` is no name, and its error names `lookahead@depth=2`
    assert!(NAMES.contains(&"lookahead") && !NAMES.contains(&"lookahead2"));
    assert!(by_name("lookahead2").is_none() && Config::parse("lookahead2").is_none());
    assert!(env::builtin::unknown_name("lookahead2").contains("lookahead@depth=2"));
    for n in NAMES {
        assert!(by_name(n).is_some(), "{}", n);
    }
    // the ten scripted players keep their place and names
    assert_eq!(&NAMES[..10], &players::NAMES[..]);
    assert_eq!(Config::parse("lookahead"), Some(Config::default()));
    let d = Config::default();
    assert_eq!((d.depth, d.width, d.worlds, d.share, d.discount, d.onehit, d.unseen), (2, 3, 5, 0.25, 0.9, true, false));
    // sets= or oracle=1 select one world unless worlds is given
    let w = |n: &str| lookahead_config(n).map(|(c, s, o)| (c.depth, c.worlds, s, o));
    assert_eq!(w("lookahead"), Ok((2, 5, false, false)));
    assert_eq!(w("lookahead@sets=pool"), Ok((2, 1, true, false)));
    assert_eq!(w("lookahead@sets=fixed"), Ok((2, 1, false, false)));
    assert_eq!(w("lookahead@oracle=1"), Ok((2, 1, false, true)));
    assert_eq!(w("lookahead@oracle=0"), Ok((2, 5, false, false)));
    assert_eq!(w("lookahead@worlds=3,oracle=1"), Ok((2, 3, false, true)));
    assert_eq!(w("lookahead@worlds=3,sets=fixed"), Ok((2, 3, false, false)));
    assert_eq!(w("lookahead@worlds=1,sets=pool"), Ok((2, 1, true, false)));
    assert!(w("lookahead@worlds=2,sets=pool").unwrap_err().contains("leave out sets=pool"));
    assert_eq!(Config::parse("lookahead@depth=2").unwrap().depth, 2);
    let c = Config::parse("lookahead@depth=2,samples=3,replies=1,seed=9,fill=1").unwrap();
    assert_eq!((c.depth, c.samples, c.replies, c.seed, c.fill), (2, 3, 1, 9, 1));
    assert_eq!(Config::parse("lookahead@depth=2,samples=1").unwrap().depth, 2);
    let c = Config::parse("lookahead@depth=6,width=2,share=1,discount=0.6,onehit=0,worlds=5").unwrap();
    assert_eq!((c.depth, c.width, c.share, c.discount, c.onehit, c.worlds), (6, 2, 1.0, 0.6, false, 5));
    assert_eq!(Config::parse("lookahead@share=0,discount=1").map(|c| (c.share, c.discount)), Some((0.0, 1.0)));
    for bad in ["lookahead@samples=0", "lookahead@what=1", "lookahead@samples", "lookahead3", "lookahead@fill=x", "lookahead@fill=0"] {
        assert!(Config::parse(bad).is_none() && by_name(bad).is_none(), "{}", bad);
    }
    // a bad value is refused with the option and what it takes
    for (bad, says) in [
        ("lookahead@depth=7", "depth=7: need a whole number 1..6"),
        ("lookahead@depth=0", "need a whole number 1..6"),
        ("lookahead@width=0", "width=0: need a whole number 1..11"),
        ("lookahead@share=1.5", "share=1.5: need a number 0..1"),
        ("lookahead@share=x", "share=x"),
        ("lookahead@discount=0", "discount=0: need a number above 0, at most 1"),
        ("lookahead@discount=1.1", "discount=1.1"),
        ("lookahead@onehit=2", "onehit=2: need a whole number 0..1"),
        ("lookahead@worlds=0", "worlds=0: need a whole number 1..64"),
        ("lookahead@worlds=65", "worlds=65"),
        ("lookahead@brings=no-such-file.json", "brings"),
        ("lookahead@worlds=1,brings=no-such-file.json", "brings"),
        ("lookahead@builds=no-such-file.json,worlds=3", "builds"),
        ("lookahead@what=1", "no option \"what\""),
        ("lookahead@worlds=3,sets=pool", "leave out sets=pool"),
        ("lookahead@sets=maybe", "sets takes pool or fixed"),
    ] {
        assert!(by_name(bad).is_none(), "{}", bad);
        let e = env::builtin::unknown_name(bad);
        assert!(e.contains(says), "{}: {}", bad, e);
    }
    assert_eq!(by_name("lookahead@samples=2").unwrap().name(), "lookahead");
    assert_eq!(by_name("lookahead@depth=2").unwrap().name(), "lookahead");
    // worlds with the oracle: the truth, one world, where the caller has it
    assert!(by_name("lookahead@worlds=3,oracle=1").unwrap().wants_truth());
}

/// A builds file in each format: per species with counts, and a plain teams.json counted by set.
#[test]
fn builds_files() {
    let dir = std::env::temp_dir().join(format!("cg-lookahead-builds-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let per = dir.join("builds.json");
    let set = |item: &str| format!(r#"{{"item":"{}","ability":"Rough Skin","moves":["Earthquake","Dragon Claw","Stone Edge","Fire Fang"],"nature":"Jolly","evs":{{"atk":32,"spe":32,"hp":2}}}}"#, item);
    std::fs::write(&per, format!(r#"{{"Garchomp":[{},{}]}}"#, set("Choice Scarf").replace("{\"item\"", "{\"count\":5,\"item\""), set("Life Orb"))).unwrap();
    let t = env::sets::BuildTable::from_json(&std::fs::read_to_string(&per).unwrap()).unwrap();
    let g = t.get(cg_engine::sim::data::SpeciesId::from_id("garchomp").unwrap());
    assert_eq!(g.iter().map(|c| (c.spec.item.id(), c.count)).collect::<Vec<_>>(), vec![("choicescarf", 5), ("lifeorb", 1)]);
    let path = per.to_str().unwrap().replace('\\', "/");
    let p = by_name(&format!("lookahead@worlds=3,builds={}", path)).expect("builds file");
    assert_eq!(p.name(), "lookahead");
    // builds need worlds
    assert!(env::builtin::unknown_name(&format!("lookahead@worlds=1,builds={}", path)).contains("worlds=2 or more"));
    assert!(env::builtin::unknown_name(&format!("lookahead@sets=fixed,builds={}", path)).contains("worlds=2 or more"));
    // the default has five worlds: a builds file alone is enough
    assert!(by_name(&format!("lookahead@builds={}", path)).is_some());
    // a teams.json: each distinct set counted by how often it appears, a member's build alternatives at their
    // shares, a team's sets `weight` times (the shipped pool: 780 plain teams at
    // `PLAIN_WEIGHT` 0.1, 1398 ladder teams with alternatives, 26 op.gg teams at 3: 1554 teams' worth), its brings not at all; with shares the counts
    // are the weights times
    // `SCALE`, each rounded
    let file = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../python/champions_gym/data/teams.json")).unwrap();
    let t = env::sets::BuildTable::from_json(&file).unwrap();
    let pool = TeamPool::from_json(&file).unwrap();
    let sets: u64 = t.by.iter().flatten().map(|c| c.count as u64).sum();
    let weighed: f64 = pool.sets.iter().map(|s| s.weight.unwrap_or(if s.ladder { 1.0 } else { env::sets::PLAIN_WEIGHT })).sum();
    assert!((weighed - 1554.0).abs() < 1e-6, "{}", weighed);
    assert_eq!((t.info.scaled, t.info.seen, t.info.from), (true, 0, "builds"));
    let rows = t.by.iter().flatten().count() as f64;
    assert!((sets as f64 - weighed * 6.0 * env::sets::SCALE).abs() <= rows / 2.0, "{} sets for {} teams' worth", sets, weighed);
    assert!(t.by.iter().flatten().count() < pool.teams.len() * 6, "repeated sets are counted, not listed twice");
    let bad = dir.join("bad.json");
    std::fs::write(&bad, r#"{"Garchomp":[{"ability":"Rough Skin","moves":["Not A Move"]}]}"#).unwrap();
    let e = env::builtin::unknown_name(&format!("lookahead@worlds=2,builds={}", bad.to_str().unwrap().replace('\\', "/")));
    assert!(e.contains("unknown move"), "{}", e);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn depth_three_and_four_play_and_repeat() {
    let a = play("lookahead@depth=3,samples=2", "tower", 6, 71, true);
    let b = play("lookahead@depth=3,samples=2", "tower", 6, 71, true);
    assert_eq!(a.actions, b.actions);
    assert_eq!(a.winners, b.winners);
    assert_eq!(a.outside + a.anomalies + a.errors, 0);
    assert!(a.fired["depth2"] > 0, "{:?}", a.fired);
    let c = play("lookahead@depth=4,width=2,samples=1", "max_damage", 2, 73, true);
    let d = play("lookahead@depth=4,width=2,samples=1", "max_damage", 2, 73, true);
    assert_eq!(c.actions, d.actions);
    assert_eq!(c.outside + c.anomalies + c.errors, 0);
}

#[test]
fn worlds_respect_reveals_and_items_and_repeat() {
    let table = env::sets::default_builds();
    let bs = battles(40, 79);
    let (mut drawn, mut multi) = (0, 0);
    for (i, (b, _)) in bs.iter().enumerate() {
        let seed = i as u64 * 31 + 5;
        let w = opponent_worlds(b, 2, &table, 5, None, seed);
        let again = opponent_worlds(b, 2, &table, 5, None, seed);
        assert_eq!(format!("{:?}", w), format!("{:?}", again), "the same key draws the same worlds");
        if w.len() < 2 {
            continue;
        }
        multi += 1;
        let opp = &b.sides[1];
        let free = env::from_battle::items_may_move(b);
        for world in &w {
            assert_eq!(world.members.len(), 3);
            let mut earlier: Vec<cg_engine::sim::data::ItemId> = Vec::new();
            // drawn in ascending preview index
            let mut by_index: Vec<_> = world.guesses();
            by_index.sort_by_key(|g| g.slot);
            for g in &by_index {
                let m = &opp.team[g.slot as usize];
                let Some(item) = g.item else { continue };
                drawn += 1;
                let mut mv = [cg_engine::sim::data::MoveId::NONE; 4];
                for (k, x) in g.moves.iter().enumerate() {
                    mv[k] = *x;
                }
                let sp = m.species.or(m.preview).unwrap();
                let spec = cg_engine::sim::MonSpec { species: sp, item, ability: g.ability.unwrap(), moves: mv, nmoves: g.moves.len() as u8, nature: g.nature.unwrap(), evs: g.points.unwrap(), gender: 1 };
                assert!(env::lookahead::agrees(m, &spec, free), "a drawn build against a reveal: {:?}", g);
                // no item another of theirs is known to hold or was drawn before in this world, while the
                // table offers a build without one
                let mut taken: Vec<_> = (0..6)
                    .filter(|&j| j != g.slot as usize)
                    .filter_map(|j| match opp.team[j].item {
                        battle::ItemState::Held(x) | battle::ItemState::Gone(Some(x)) if !x.is_none() => Some(x),
                        _ => None,
                    })
                    .collect();
                taken.extend(earlier.iter().copied());
                if !item.is_none() && taken.contains(&item) {
                    // the evidence facts in use count as well
                    let used = env::worlds::usable_facts(m, b.facts.mons[g.slot as usize] & env::worlds::Checks::default().mask(), table.get(sp), free).0;
                    // and the speed facts: a candidate that passes them, or one that can be repaired to
                    let cs = table.get(sp);
                    let su = env::worlds::speed_use(b, g.slot as usize, cs, used, env::worlds::Checks::default(), free);
                    let alt = cs.iter().enumerate().any(|(k, c)| {
                        let speed_ok = match &su.repairs {
                            Some(r) => r[k].is_some(),
                            None => env::worlds::excluded_with(m, used, &su.facts, &c.spec, free).is_none(),
                        };
                        (c.spec.item.is_none() || !taken.contains(&c.spec.item)) && env::worlds::excluded(m, used, &c.spec, free).is_none() && speed_ok
                    });
                    assert!(!alt, "item {} taken, with another build left", item.id());
                }
                if !item.is_none() {
                    earlier.push(item);
                }
            }
        }
    }
    println!("{} decisions with several worlds, {} builds drawn", multi, drawn);
    assert!(multi > 50 && drawn > 200);
    // worlds=1: one world, the fill (a complete build: an item, nature and points too)
    for (i, (b, k)) in bs.iter().enumerate().take(40) {
        let Ok(an) = LookaheadPlayer::new(la1()).analyse(b, *k, i as u64) else { continue };
        assert_eq!((an.worlds, an.runs.len()), (1, 1));
        assert!(an.runs[0].members.iter().all(|m| m.guess.item.is_some() && m.given && m.build == env::complete::BuildKind::Generated), "worlds=1: the fill");
    }
}

#[test]
fn worlds_play_and_repeat() {
    let a = play("lookahead@worlds=3", "tower", 10, 83, true);
    let b = play("lookahead@worlds=3", "tower", 10, 83, true);
    assert_eq!(a.actions, b.actions);
    assert_eq!(a.outside + a.anomalies + a.errors, 0);
    assert!(a.fired["worlds"] > 0, "{:?}", a.fired);
    assert_eq!(a.fired["builds_incomplete"], 0, "{:?}", a.fired);
    assert!(a.fired["builds_exact"] > 0, "{:?}", a.fired);
}

/// The one hit: at most our active's whole value; with 1 HP left every damaging hit faints it, so it is
/// the best accuracy among the opposing active's damaging moves times that value.
#[test]
fn the_one_hit() {
    use cg_engine::sim::data::*;
    let bs = battles(20, 89);
    let mut checked = 0;
    for (i, (b, k)) in bs.iter().enumerate() {
        if *k != ReqKind::Turn {
            continue;
        }
        let (g, _) = opponent_three(b, 2);
        let Ok((st, _)) = state_from_battle(b, *k, 0, &g, &[None; 6], i as u64) else { continue };
        let (me, foe) = (st.sides[0].single_mon(), st.sides[1].single_mon());
        if me.fainted || foe.fainted {
            continue;
        }
        let h = me.hp as f64 / me.maxhp as f64;
        let mut low = st;
        low.sides[0].single_mon_mut().hp = 1;
        let mut ys = [0.0; 2];
        for (k, share) in [0.25, 1.0].into_iter().enumerate() {
            let x = env::lookahead::one_hit(&st, 0, share);
            assert!(x >= 0.0 && x <= env::lookahead::mon_value(h, share) + 1e-9, "{} of {}", x, h);
            // at 1 HP any hit faints: the whole value times the best accuracy (30% or more here)
            let v = env::lookahead::mon_value(1.0 / me.maxhp as f64, share);
            ys[k] = env::lookahead::one_hit(&low, 0, share) / v;
            assert!(ys[k] == 0.0 || (ys[k] >= 0.3 - 1e-9 && ys[k] <= 1.0 + 1e-9), "{}", ys[k]);
            // a finished game takes no hit
            let mut over = st;
            over.ended = true;
            assert_eq!(env::lookahead::one_hit(&over, 0, share), 0.0);
        }
        // the same move faints it whatever the share
        assert!((ys[0] - ys[1]).abs() < 1e-9, "{:?}", ys);
        if ys[0] > 0.0 {
            checked += 1;
        }
        // a damaging move with power that the estimate counts is behind every positive hit
        let attacks = foe.moves[..foe.nmoves as usize].iter().any(|m| m.id.data().category != Category::Status);
        assert!(ys[0] == 0.0 || attacks);
    }
    assert!(checked > 50, "{}", checked);
}

struct Run {
    actions: Vec<u16>,
    outside: u64,
    winners: Vec<Option<u8>>,
    fired: BTreeMap<&'static str, u64>,
    refusals: u64,
    anomalies: u64,
    /// the anomalies by kind, with examples
    anomaly_note: String,
    errors: u64,
    rebuilt: (u64, u64),
    kinds: [u64; 3],
}

/// `games` games of `name` against `other` (alternating seats), every check on.
fn play(name: &str, other: &str, games: u64, seed: u64, replace_before_rows: bool) -> Run {
    let cfg = EnvConfig { games: 1, seed, team_mode: TeamMode::AsGiven, max_steps: 1000, checks: true, keep_records: true, auto_locked: true, replace_before_rows, pickers: [env::Picker::Manual; 2] };
    let mut env = BatchEnv::with_rule(Arc::new(common::pool()), cfg, Rule::Battle);
    let mut ps = [by_name(name).unwrap(), by_name(other).unwrap()];
    let mut lg = Vec::new();
    let mut r = Run { actions: vec![], outside: 0, winners: vec![], fired: BTreeMap::new(), refusals: 0, anomalies: 0, anomaly_note: String::new(), errors: 0, rebuilt: (0, 0), kinds: [0; 3] };
    while env.games_done < games {
        let p = env.pending(0);
        let seat = p.seat as usize;
        let who = (seat + env.games_done as usize) % 2;
        let b = *env.battle(0, seat);
        let mut rng = Rng::new(seed ^ (env.decisions << 1) ^ who as u64);
        let act = match p.kind {
            RequestKind::Preview => {
                if who == 0 {
                    r.kinds[0] += 1;
                }
                preview_action(ps[who].teampreview(&b, &mut rng)).expect("three distinct picks")
            }
            k => {
                let rk = if k == RequestKind::Replace { ReqKind::Replace } else { ReqKind::Turn };
                let a = ps[who].choose_move(&b, rk, &mut rng);
                if who == 0 {
                    r.kinds[if rk == ReqKind::Turn { 1 } else { 2 }] += 1;
                    if !legal(&b, rk).mask[a] {
                        r.outside += 1;
                    }
                }
                a as u16
            }
        };
        env.legal_actions(0, &mut lg);
        if who == 0 {
            r.actions.push(act);
        }
        let act = if lg.contains(&act) { act } else { lg[0] };
        env.act(&[act]).unwrap();
        let res = env.results()[0];
        if res.done {
            r.winners.push(res.winner);
        }
    }
    r.fired = ps[0].fired().into_iter().collect();
    r.refusals = env.counters.refusals;
    // an anomaly the env explains (a row about an opposing Illusion user's disguise) is not counted, as in players_run
    r.anomalies = env.counters.anomalies.unexplained();
    r.anomaly_note = format!("{:?} {:?}", env.counters.anomalies.counts, env.counters.anomalies.examples);
    r.errors = env.counters.errors;
    r.rebuilt = (env.counters.rebuilt, env.counters.rebuild_equal);
    r
}

#[test]
fn legal_choices_with_checks_on() {
    for (other, rbr) in [("tower", true), ("max_damage", false), ("disciplined", true)] {
        let r = play(LA1, other, 150, 41, rbr);
        println!("lookahead vs {} (replace before rows {}): kinds {:?} refusals {} fired {:?}", other, rbr, r.kinds, r.refusals, r.fired);
        assert_eq!(r.outside, 0, "a choice outside the Battle's legal set");
        assert_eq!(r.anomalies, 0, "{}", r.anomaly_note);
        assert_eq!(r.errors, 0);
        assert_eq!(r.rebuilt.0, r.rebuilt.1, "Battles rebuilt from the record");
        assert!(r.kinds.iter().all(|&k| k > 0), "preview, turn and replace decisions all made: {:?}", r.kinds);
        assert!(r.fired["search"] > 0 && r.fired["search_replace"] > 0 && r.fired["preview"] > 0, "{:?}", r.fired);
        assert!(r.fired["fallback"] * 20 <= r.fired["decisions"], "{:?}", r.fired);
        // one world: every build made by the fill, complete
        assert!(r.fired["builds_generated"] > 0 && r.fired["builds_incomplete"] == 0, "{:?}", r.fired);
        // refusals come only from what no Battle can know (a hidden trap, a stale replace screen)
        assert!(r.refusals * 50 <= r.kinds[1] + r.kinds[2], "refusals {}", r.refusals);
    }
}

#[test]
fn depth_two_and_options_play() {
    for name in ["lookahead@depth=2,worlds=1", "lookahead@depth=1,worlds=1,samples=1,replies=1,fill=1", "lookahead@depth=2,worlds=1,samples=2,replies=3,fill=1"] {
        let r = play(name, "tower", 25, 43, true);
        println!("{}: {:?}", name, r.fired);
        assert_eq!(r.outside, 0, "{}", name);
        assert_eq!(r.anomalies + r.errors, 0, "{}", name);
        assert!(r.fired["fallback"] * 20 <= r.fired["decisions"], "{}: {:?}", name, r.fired);
        if name.contains("depth=2") {
            assert!(r.fired["depth2"] > 0, "{}: {:?}", name, r.fired);
        }
    }
}

#[test]
fn same_seed_same_games() {
    let a = play(LA1, "tower", 40, 47, true);
    let b = play(LA1, "tower", 40, 47, true);
    assert_eq!(a.actions, b.actions);
    assert_eq!(a.winners, b.winners);
    // the option seed changes the draws, not the legality
    let c = play("lookahead@depth=1,worlds=1,seed=5", "tower", 40, 47, true);
    assert_eq!(c.outside, 0);
}

/// The default (depth 2, five worlds) on a few games: legal, repeatable, searching deeper over worlds.
#[test]
fn the_default_plays_and_repeats() {
    let a = play("lookahead", "tower", 6, 49, true);
    let b = play("lookahead", "tower", 6, 49, true);
    assert_eq!(a.actions, b.actions);
    assert_eq!(a.winners, b.winners);
    assert_eq!(a.outside + a.anomalies + a.errors, 0);
    assert!(a.fired["depth2"] > 0 && a.fired["worlds"] > 0, "{:?}", a.fired);
    assert_eq!(a.fired["builds_incomplete"], 0, "{:?}", a.fired);
}

/// Every turn and replace Battle of `games` games, with the request kind.
fn battles(games: u64, seed: u64) -> Vec<(Battle, ReqKind)> {
    let cfg = EnvConfig { games: 1, seed, team_mode: TeamMode::AsGiven, max_steps: 1000, checks: false, keep_records: false, auto_locked: true, replace_before_rows: true, pickers: [env::Picker::Manual; 2] };
    let mut env = BatchEnv::new(Arc::new(common::pool()), cfg);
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

#[test]
fn a_battle_and_a_seed_decide() {
    let bs = battles(30, 53);
    let mut fresh_vs_used = 0;
    let mut used = LookaheadPlayer::new(la1());
    for (i, (b, k)) in bs.iter().enumerate() {
        let mut p = LookaheadPlayer::new(la1());
        let x = p.choose_move(b, *k, &mut Rng::new(i as u64));
        // the same Player after other decisions, and a copy of the Battle, choose the same
        let copy = *b;
        let y = used.choose_move(&copy, *k, &mut Rng::new(i as u64));
        assert_eq!(x, y, "decision {}", i);
        assert!(legal(b, *k).mask[x] || legal(b, *k).count() == 0);
        fresh_vs_used += 1;
    }
    assert!(fresh_vs_used > 100);
}

#[test]
fn works_from_threads_in_any_order() {
    let bs = Arc::new(battles(20, 59));
    let serial: Vec<usize> = bs.iter().enumerate().map(|(i, (b, k))| LookaheadPlayer::new(la1()).choose_move(b, *k, &mut Rng::new(i as u64 * 7))).collect();
    let par: Vec<usize> = std::thread::scope(|sc| {
        let hs: Vec<_> = (0..4)
            .map(|t| {
                let bs = bs.clone();
                sc.spawn(move || {
                    let mut p = by_name(LA1).unwrap();
                    // each thread takes every fourth decision, last first
                    let mut v: Vec<(usize, usize)> = (0..bs.len()).filter(|i| i % 4 == t).rev().map(|i| (i, p.choose_move(&bs[i].0, bs[i].1, &mut Rng::new(i as u64 * 7)))).collect();
                    v.reverse();
                    v
                })
            })
            .collect();
        let mut all: Vec<(usize, usize)> = hs.into_iter().flat_map(|h| h.join().unwrap()).collect();
        all.sort();
        all.into_iter().map(|x| x.1).collect()
    });
    assert_eq!(serial, par);
}

#[test]
fn no_state_falls_back_to_a_legal_choice() {
    // An opposing Ditto that has not used Transform has a complete build too, so one-world lookahead
    // builds a State for it (without one, max damage would decide): no such decision is left in these
    // games.
    let bs = battles(400, 61);
    let (mut no_state, mut filled) = (0, 0);
    let table = env::sets::default_builds();
    let mut sample: Option<(Battle, ReqKind, usize)> = None;
    for (i, (b, k)) in bs.iter().enumerate() {
        let l = legal(b, *k);
        if l.count() < 2 {
            continue;
        }
        sample = sample.or(Some((*b, *k, i)));
        // the world one-world lookahead searches
        let w = env::lookahead::single_world(b, 2, &table, env::worlds::Checks::default());
        if state_from_battle(b, *k, 0, &w.guesses(), &[None; 6], 1).is_ok() {
            let (g, _) = opponent_three(b, 2);
            filled += state_from_battle(b, *k, 0, &g, &[None; 6], 1).is_err() as usize;
            continue;
        }
        no_state += 1;
        let mut p = LookaheadPlayer::new(la1());
        let a = p.choose_move(b, *k, &mut Rng::new(i as u64));
        assert!(l.mask[a], "fallback outside the legal set");
        assert_eq!(p.fired.get("fallback"), 1);
    }
    println!("decisions with no State and a choice to make: {}; with a State only from complete builds: {}", no_state, filled);
    assert!(filled > 0, "the fixed guess's Battles without a State");
    // no State (our picks not known): the fallback answers with a legal choice
    let (mut b, k, i) = sample.expect("a decision with a choice");
    b.picks = Default::default();
    let l = legal(&b, k);
    let mut p = LookaheadPlayer::new(la1());
    let a = p.choose_move(&b, k, &mut Rng::new(i as u64));
    assert!(l.mask[a], "fallback outside the legal set");
    assert_eq!(p.fired.get("fallback"), 1);
    // a Battle with no battle_start: no State, still an answer
    let empty = Battle::default();
    let mut p = LookaheadPlayer::new(la1());
    let _ = p.choose_move(&empty, ReqKind::Turn, &mut Rng::new(1));
    let _ = p.teampreview(&empty, &mut Rng::new(1));
}

/// Team pool of two teams: the first for seat 0 only, the second for seat 1 only.
fn pair_pool(t0: &str, t1: &str) -> TeamPool {
    let mut p = TeamPool::from_json(&format!("[{},{}]", t1, t0)).expect("teams");
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    p.set_weights(&[0.0, 1.0], &[1.0, 0.0], false).expect("weights");
    p
}

/// Seat 0 (lookahead) against random on fixed teams; its Battles and choices until the game ends.
fn seat0_record(pool: TeamPool, seed: u64) -> Vec<(Battle, usize)> {
    let cfg = EnvConfig { games: 1, seed, team_mode: TeamMode::AsGiven, max_steps: 1000, checks: false, keep_records: false, auto_locked: true, replace_before_rows: true, pickers: [env::Picker::Manual; 2] };
    let mut env = BatchEnv::with_agent(Arc::new(pool), cfg, Rule::Battle, vec![0]);
    let mut ps = [by_name("lookahead").unwrap(), by_name("random").unwrap()];
    let mut out = vec![];
    let mut lg = Vec::new();
    while env.games_done < 1 {
        let p = env.pending(0);
        let seat = p.seat as usize;
        let b = *env.battle(0, seat);
        let mut rng = Rng::new(seed ^ env.decisions << 1 ^ seat as u64);
        let act = match p.kind {
            RequestKind::Preview => preview_action(ps[seat].teampreview(&b, &mut rng)).unwrap(),
            k => {
                let rk = if k == RequestKind::Replace { ReqKind::Replace } else { ReqKind::Turn };
                ps[seat].choose_move(&b, rk, &mut rng) as u16
            }
        };
        if seat == 0 {
            out.push((b, act as usize));
        }
        env.legal_actions(0, &mut lg);
        env.act(&[if lg.contains(&act) { act } else { lg[0] }]).unwrap();
    }
    out
}

#[test]
fn hidden_information_does_not_decide() {
    // the opponent's sets differ in what seat 0 is not shown before they act: natures, stat points, items
    // and the last move of every member, and everything of the members it leaves behind
    let file = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../python/champions_gym/data/teams.json")).unwrap();
    let teams = match battle::json::Json::parse(&file).unwrap() {
        battle::json::Json::Arr(v) => v,
        _ => panic!("teams"),
    };
    let mut compared = 0;
    let mut games = 0;
    for k in 0..12 {
        let mine = teams[2 * k].to_string();
        let theirs = teams[2 * k + 1].to_string();
        let changed = theirs
            .replace("\"Adamant\"", "\"Hardy\"")
            .replace("\"Modest\"", "\"Hardy\"")
            .replace("\"Jolly\"", "\"Hardy\"")
            .replace("\"Timid\"", "\"Hardy\"")
            .replace("\"Leftovers\"", "\"Shell Bell\"")
            .replace("\"Sitrus Berry\"", "\"Shell Bell\"");
        if changed == theirs {
            continue;
        }
        let a = seat0_record(pair_pool(&mine, &theirs), 100 + k as u64);
        let b = seat0_record(pair_pool(&mine, &changed), 100 + k as u64);
        games += 1;
        for ((ba, xa), (bb, xb)) in a.iter().zip(b.iter()) {
            if ba != bb {
                break;
            }
            assert_eq!(xa, xb, "same Battle, different choice (pair {})", k);
            compared += 1;
        }
    }
    println!("{} games, {} decisions with equal Battles compared", games, compared);
    assert!(games >= 5 && compared >= 2 * games);
}

/// A set in teams.json's format.
fn set_json(sp: &str, item: &str, ability: &str, moves: &[&str], nature: &str, spe: u8) -> String {
    set_json_atk(sp, item, ability, moves, nature, 0, spe)
}

fn set_json_atk(sp: &str, item: &str, ability: &str, moves: &[&str], nature: &str, atk: u8, spe: u8) -> String {
    let mv: Vec<String> = moves.iter().map(|m| format!("{:?}", m)).collect();
    format!(r#"{{"species":"{}","item":"{}","ability":"{}","moves":[{}],"nature":"{}","evs":{{"atk":{},"spe":{}}},"gender":"M"}}"#, sp, item, ability, mv.join(","), nature, atk, spe)
}

/// Four harmless members after the given two.
fn team_json(first: String, second: &str) -> String {
    let rest = [
        set_json(second, "", if second == "Snorlax" { "Thick Fat" } else { "Gooey" }, &[if second == "Snorlax" { "Body Slam" } else { "Flash Cannon" }], "Serious", 0),
        set_json("Tyranitar", "", "Sand Stream", &["Rock Blast"], "Serious", 0),
        set_json("Gyarados", "", "Intimidate", &["Waterfall"], "Serious", 0),
        set_json("Salamence", "", "Intimidate", &["Earthquake"], "Serious", 0),
        set_json("Golisopod", "", "Emergency Exit", &["Leech Life"], "Serious", 0),
    ];
    format!("[{},{}]", first, rest.join(","))
}

/// Seat 0's Battle and the opponent's truth at its first turn request, both sides leading with their first.
fn first_turn(t0: &str, t1: &str) -> (Battle, players::OppTruth) {
    let cfg = EnvConfig { games: 1, seed: 3, team_mode: TeamMode::AsGiven, max_steps: 1000, checks: false, keep_records: false, auto_locked: true, replace_before_rows: true, pickers: [env::Picker::Manual; 2] };
    let mut env = BatchEnv::with_agent(Arc::new(pair_pool(t0, t1)), cfg, Rule::Battle, vec![0]);
    loop {
        let p = env.pending(0);
        match p.kind {
            RequestKind::Preview => env.act(&[preview_action([0, 1, 2]).unwrap()]).unwrap(),
            RequestKind::Turn if p.seat == 0 => return (*env.battle(0, 0), env::builtin::slot_truth(env.slot(0), 0).unwrap()),
            _ => env.act(&[0]).unwrap(),
        }
    }
}

/// Speed points (0..32) and nature for `sp` that put its Speed strictly between `lo` and `hi`.
fn speed_between(sp: &str, lo: u16, hi: u16) -> (&'static str, u8) {
    let s = cg_engine::sim::data::SpeciesId::from_id(sp).unwrap();
    for nature in cg_engine::sim::data::NATURES.iter().map(|x| x.id) {
        let n = cg_engine::sim::data::nature_from_id(nature).unwrap();
        for p in 0..=32u8 {
            let v = players::view::build_stats(s, n, [0, 0, 0, 0, 0, p])[5];
            if v > lo && v < hi {
                return (nature, p);
            }
        }
    }
    panic!("no Speed for {} between {} and {}", sp, lo, hi);
}

fn speed(sp: &str) -> u16 {
    players::view::build_stats(cg_engine::sim::data::SpeciesId::from_id(sp).unwrap(), cg_engine::sim::data::nature_from_id("serious").unwrap(), [0; 6])[5]
}

/// The player's choice and the scores of action `a` plain and with Mega Evolution, with the true sets.
fn mega_case(t0: &str, t1: &str, name: &str, a: usize) -> (usize, Option<f64>, Option<f64>) {
    let (b, truth) = first_turn(t0, t1);
    assert!(legal(&b, ReqKind::Turn).mask[a] && legal(&b, ReqKind::Turn).mask[a + 4], "both versions legal");
    let mut p = by_name(name).unwrap();
    let pick = env::builtin::choose(p.as_mut(), &b, Some(truth), ReqKind::Turn, &mut Rng::new(5));
    let (cfg, _, _) = lookahead_config(name).unwrap();
    let mut la = LookaheadPlayer::new(cfg);
    let v = env::sets::from_truth(&b, &truth);
    let an = v.read(|| la.analyse(&v.b, ReqKind::Turn, 11)).unwrap();
    // (deeper than one turn, only the best few have a score)
    let score = |x: usize| an.actions.iter().position(|&y| y == x).and_then(|i| an.scores[i]);
    (pick, score(a), score(a + 4))
}

fn learns(sp: &str, mv: &str) -> bool {
    obs::can_learn(cg_engine::sim::data::SpeciesId::from_id(sp).unwrap(), cg_engine::sim::data::MoveId::from_id(mv).unwrap())
}

/// Garchomp outspeeds Weavile and knocks it out with Brick Break; Mega Garchomp is slower and Weavile's Ice
/// Punch knocks it out first: the plain move.
#[test]
fn keeps_the_mega_when_the_base_form_is_faster() {
    assert!(learns("garchomp", "brickbreak") && learns("weavile", "icepunch"));
    // our Speed points move both forms; Weavile (Adamant, full Attack) sits between them
    let w = players::view::build_stats(cg_engine::sim::data::SpeciesId::from_id("weavile").unwrap(), cg_engine::sim::data::nature_from_id("adamant").unwrap(), [0; 6])[5];
    let p = (0..=32u16).find(|&p| speed("garchompmega") + p < w && w < speed("garchomp") + p).expect("Speed points") as u8;
    let t0 = team_json(set_json("Garchomp", "Garchompite", "Rough Skin", &["Brick Break", "Earthquake"], "Serious", p), "Snorlax");
    let t1 = team_json(set_json_atk("Weavile", "", "Pressure", &["Ice Punch"], "Adamant", 32, 0), "Goodra-Hisui");
    for name in ["lookahead@depth=1,oracle=1", "lookahead@oracle=1"] {
        let (pick, plain, mega) = mega_case(&t0, &t1, name, 0);
        println!("{}: pick {} plain {:?} mega {:?}", name, pick, plain, mega);
        // the opponents' sets here hold one move each: the search completes them from the shipped table's
        // builds, so the scores follow the pool
        assert!(plain.unwrap() > mega.unwrap_or(f64::NEG_INFINITY) + 4.0, "{}: plain {:?} mega {:?}", name, plain, mega);
        assert_eq!(pick, 0, "{}: Brick Break without Mega Evolution", name);
    }
    // the former rule had only the Mega move
    let (pick, _, _) = mega_case(&t0, &t1, "lookahead@depth=1,oracle=1,megaonly=1", 0);
    assert!(pick >= 4, "{}", pick);
}

/// Mega Gengar outspeeds Weavile and knocks it out with Focus Blast; Gengar is slower and Weavile's Knock
/// Off knocks it out first: the Mega move.
#[test]
fn mega_evolves_when_the_mega_is_faster() {
    assert!(learns("gengar", "focusblast") && learns("weavile", "knockoff"));
    let (lo, hi) = (speed("gengar"), speed("gengarmega"));
    let (nature, p) = speed_between("weavile", lo, hi);
    let t0 = team_json(set_json("Gengar", "Gengarite", "Cursed Body", &["Focus Blast", "Sludge Bomb"], "Serious", 0), "Snorlax");
    let t1 = team_json(set_json("Weavile", "", "Pressure", &["Knock Off"], nature, p), "Goodra-Hisui");
    for name in ["lookahead@depth=1,oracle=1", "lookahead@oracle=1"] {
        let (pick, plain, mega) = mega_case(&t0, &t1, name, 0);
        println!("{}: pick {} plain {:?} mega {:?}", name, pick, plain, mega);
        assert!(mega.unwrap() > plain.unwrap_or(f64::NEG_INFINITY) + 2.0, "{}: plain {:?} mega {:?}", name, plain, mega);
        assert_eq!(pick, 4, "{}: Focus Blast with Mega Evolution", name);
    }
}

/// Our candidates: every legal action, a move both plain and with Mega Evolution where both are legal, the
/// Mega ones first; `megaonly=1`: the Mega variants only while Mega Evolution is offered.
#[test]
fn candidates_hold_both_versions() {
    let bs = battles(60, 97);
    let mut with_mega = 0;
    for (i, (b, k)) in bs.iter().enumerate() {
        let l = legal(b, *k);
        if l.count() < 2 {
            continue;
        }
        let mut p = LookaheadPlayer::new(la1());
        let Ok(an) = p.analyse(b, *k, i as u64) else { continue };
        let mut got = an.actions.clone();
        got.sort();
        let want: Vec<usize> = (0..11).filter(|&a| l.mask[a]).collect();
        assert_eq!(got, want, "decision {}", i);
        let mega = (4..8).any(|a| l.mask[a]);
        if mega {
            with_mega += 1;
            let first_plain = an.actions.iter().position(|&a| a < 4);
            let last_mega = an.actions.iter().rposition(|&a| (4..8).contains(&a));
            assert!(first_plain.map_or(true, |f| last_mega.unwrap() < f), "Mega variants first: {:?}", an.actions);
        }
        let mut q = LookaheadPlayer::new(Config::parse("lookahead@depth=1,worlds=1,megaonly=1").unwrap());
        let old = q.analyse(b, *k, i as u64).unwrap();
        let want_old: Vec<usize> = want.iter().copied().filter(|&a| !(mega && a < 4)).collect();
        let mut got_old = old.actions.clone();
        got_old.sort();
        assert_eq!(got_old, want_old, "decision {}", i);
        if !mega {
            // nothing changes without a Mega to offer
            assert_eq!((an.actions.clone(), format!("{:?}", an.scores)), (old.actions.clone(), format!("{:?}", old.scores)));
        }
    }
    assert!(with_mega > 20, "{}", with_mega);
    assert!(Config::parse("lookahead@megaonly=2").is_none());
    assert!(env::builtin::unknown_name("lookahead@megaonly=x").contains("megaonly=x: need a whole number 0..1"));
}

// ---- worlds: possible threes, weights, stable draws (`env::worlds`)

use env::worlds::{completions, entered, Rates};

/// Seat 0's turn and replace Battles of `games` games (tower against max_damage), each with seat 0's record
/// up to it.
fn battles_kept(games: u64, seed: u64) -> Vec<(Battle, ReqKind, Vec<battle::Input>)> {
    let cfg = EnvConfig { games: 1, seed, team_mode: TeamMode::AsGiven, max_steps: 1000, checks: false, keep_records: true, auto_locked: true, replace_before_rows: true, pickers: [env::Picker::Manual; 2] };
    let mut env = BatchEnv::new(Arc::new(common::pool()), cfg);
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
                if seat == 0 {
                    out.push((b, rk, env.slot(0).seats.records[0].clone()));
                }
                ps[seat].choose_move(&b, rk, &mut rng) as u16
            }
        };
        env.legal_actions(0, &mut lg);
        env.act(&[if lg.contains(&act) { act } else { lg[0] }]).unwrap();
    }
    out
}

fn six_shown(b: &Battle) -> bool {
    b.sides[1].team.iter().all(|m| m.preview.or(m.species).is_some())
}

/// 10, 4 and 1 possible threes after one, two and three have entered; at least one world each; the
/// weights sum to 1.
#[test]
fn a_world_per_possible_three() {
    let table = env::sets::default_builds();
    let bs = battles(30, 101);
    let mut by_entered = [0usize; 4];
    for (i, (b, _)) in bs.iter().enumerate() {
        if !six_shown(b) {
            continue;
        }
        let e = entered(b).len();
        assert!((1..=3).contains(&e), "{}", e);
        let cs = completions(b, None);
        assert_eq!(cs.len(), [0, 10, 4, 1][e], "after {} entered", e);
        for c in &cs {
            assert_eq!(c.slots.len(), 3);
            assert_eq!(&c.slots[..e], &entered(b)[..], "those entered first, the lead first");
            assert!(c.slots[e..].windows(2).all(|w| w[0] < w[1]), "unseen ones ascending");
            assert!((c.weight - 1.0 / cs.len() as f64).abs() < 1e-12, "all equal without rates");
        }
        let w = opponent_worlds(b, 2, &table, 5, None, i as u64);
        assert!(w.len() >= cs.len() && w.len() <= 5.max(cs.len()), "{} worlds for {} threes", w.len(), cs.len());
        for c in 0..cs.len() {
            assert!(w.iter().any(|x| x.completion == c), "a world for three {}", c);
        }
        assert!((w.iter().map(|x| x.weight).sum::<f64>() - 1.0).abs() < 1e-9);
        // `worlds` is a total: 20 worlds for 10 threes, 2 each
        let w20 = opponent_worlds(b, 2, &table, 20, None, i as u64);
        if w20.iter().any(|x| x.members.iter().any(|m| !m.given)) {
            assert_eq!(w20.len(), 20.max(cs.len()));
        }
        by_entered[e] += 1;
    }
    println!("decisions by Pokemon entered: {:?}", by_entered);
    assert!(by_entered[1] >= 5 && by_entered[2] >= 5 && by_entered[3] >= 5, "{:?}", by_entered);
}

/// With a brings file a three weighs the product of rate (brought) and 1 - rate (left out) over the unseen
/// members, normalised; a species not in the file has 0.5. A heavier three gets at least as many worlds.
#[test]
fn bring_rates_weight_the_threes() {
    let table = env::sets::default_builds();
    let bs = battles(10, 103);
    let (b, _) = bs.iter().find(|(b, _)| six_shown(b) && entered(b).len() == 1).expect("a first-turn Battle");
    let opp = &b.sides[1];
    let unseen: Vec<u8> = (0..6u8).filter(|i| !entered(b).contains(i)).collect();
    let sp = |i: u8| opp.team[i as usize].species.or(opp.team[i as usize].preview).unwrap();
    // rates for three of the five unseen; the other two have 0.5
    let given = [(unseen[0], 0.9), (unseen[2], 0.15), (unseen[4], 0.7)];
    let text = format!("{{{}}}", given.iter().map(|(i, r)| format!("\"{}\": {}", sp(*i).id(), r)).collect::<Vec<_>>().join(", "));
    let r = Rates::from_json(&text).unwrap();
    let rate = |i: u8| given.iter().find(|(j, _)| *j == i).map_or(0.5, |x| x.1);
    let cs = completions(b, Some(&r));
    assert_eq!(cs.len(), 10);
    let raw: Vec<f64> = cs.iter().map(|c| unseen.iter().map(|&i| if c.slots.contains(&i) { rate(i) } else { 1.0 - rate(i) }).product()).collect();
    let total: f64 = raw.iter().sum();
    for (c, x) in cs.iter().zip(&raw) {
        assert!((c.weight - x / total).abs() < 1e-12, "{:?}: {} want {}", c.slots, c.weight, x / total);
    }
    assert!((cs.iter().map(|c| c.weight).sum::<f64>() - 1.0).abs() < 1e-12);
    // 30 worlds shared by weight; a world weighs its three's weight over that three's worlds (with
    // `theirmega` off: its default 0.3 moves the weights of threes without exactly one Mega
    // Stone holder after the draws, which are the same)
    let off = env::worlds::Checks { theirmega: 1.0, ..env::worlds::Checks::default() };
    let w = env::lookahead::opponent_worlds_with(b, 2, &table, 30, Some(&r), 5, off);
    let dflt = opponent_worlds(b, 2, &table, 30, Some(&r), 5);
    assert_eq!(dflt.iter().map(|x| (x.id(), format!("{:?}", x.members))).collect::<Vec<_>>(), w.iter().map(|x| (x.id(), format!("{:?}", x.members))).collect::<Vec<_>>());
    assert_eq!(w.len(), 30);
    let count = |c: usize| w.iter().filter(|x| x.completion == c).count();
    for x in &w {
        assert!((x.weight - cs[x.completion].weight / count(x.completion) as f64).abs() < 1e-12);
    }
    for a in 0..cs.len() {
        for c in 0..cs.len() {
            if cs[a].weight > cs[c].weight {
                assert!(count(a) >= count(c), "three {} weighs more but has fewer worlds", a);
            }
        }
    }
    // a bad file is refused; the option needs worlds
    assert!(Rates::from_json(r#"{"garchomp": 1.5}"#).unwrap_err().contains("between 0 and 1"));
    assert!(Rates::from_json(r#"{"nosuchmon": 0.5}"#).unwrap_err().contains("unknown species"));
    let dir = std::env::temp_dir().join(format!("cg-lookahead-brings-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("brings.json");
    std::fs::write(&path, &text).unwrap();
    let path = path.to_str().unwrap().replace('\\', "/");
    assert_eq!(Config::parse(&format!("lookahead@brings={}", path)).unwrap().brings.as_deref(), Some(path.as_str()));
    assert!(env::builtin::unknown_name(&format!("lookahead@worlds=1,brings={}", path)).contains("worlds=2 or more"));
    assert!(env::builtin::unknown_name(&format!("lookahead@oracle=1,brings={}", path)).contains("worlds=2 or more"));
    let mut p = by_name(&format!("lookahead@depth=1,brings={}", path)).unwrap();
    let k = ReqKind::Turn;
    assert!(legal(b, k).mask[p.choose_move(b, k, &mut Rng::new(1))]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// What the opponent has revealed, for comparing two Battles of one battle. Their preview too: both seats'
/// Battles of a game share its key (one tag), and two opponents leading the same species from the same preview
/// index with nothing else revealed would otherwise compare equal across seats (this happens on the
/// shipped pool).
fn reveals(b: &Battle) -> String {
    let t: Vec<_> = b.sides[1].team.iter().map(|m| (m.seen, m.was_lead, m.moves, m.item, m.ability, m.base_ability, m.form, m.species, m.preview)).collect();
    // the evidence facts too (`battle::facts`: a turn without a Leftovers row, a hit without Life Orb's): new
    // evidence that may exclude a build, as a reveal does
    format!("{:?} {} {:?}", t, env::from_battle::items_may_move(b), b.facts.mons)
}

/// The same Battle gives the same worlds; a later Battle of the same battle with nothing more revealed and
/// no new evidence fact (other HP, turns, field) gives the same builds under the same ids; the key is the
/// battle's. Turn-order and damage facts (new evidence most turns) are left out here.
#[test]
fn worlds_stay_through_a_battle() {
    let table = env::sets::default_builds();
    // the damage facts are new evidence most turns too
    let no_speed = env::worlds::Checks { speed: false, speedfix: false, damage: false, ..env::worlds::Checks::default() };
    let opponent_worlds = |b: &Battle, fill, table: &env::sets::BuildTable, n, rates, key| env::lookahead::opponent_worlds_with(b, fill, table, n, rates, key, no_speed);
    // 24 games: the evidence facts count as new evidence, so fewer turns keep their worlds and more
    // games are needed
    let bs = battles(24, 113);
    let (mut same_turn, mut later, mut games) = (0, 0, 1);
    for (i, (b, _)) in bs.iter().enumerate() {
        assert_ne!(b.key, 0);
        let key = b.key ^ 0x5eed;
        let w = opponent_worlds(b, 2, &table, 5, None, key);
        assert_eq!(format!("{:?}", w), format!("{:?}", opponent_worlds(&{ *b }, 2, &table, 5, None, key)));
        if i > 0 && bs[i - 1].0.key != b.key {
            games += 1;
            assert!(bs[..i].iter().all(|(x, _)| x.key != b.key), "a new battle, a new key");
        }
        for (c, _) in bs[i + 1..].iter().take_while(|(c, _)| c.key == b.key) {
            if reveals(c) != reveals(b) {
                continue;
            }
            let v = opponent_worlds(c, 2, &table, 5, None, key);
            let ids = |w: &[env::worlds::World]| w.iter().map(|x| (x.id(), format!("{:?}", x.guesses()))).collect::<Vec<_>>();
            assert_eq!(ids(&w), ids(&v), "turn {} and turn {}", b.turn, c.turn);
            if c.turn > b.turn {
                later += 1;
            } else {
                same_turn += 1;
            }
        }
    }
    println!("{} games, pairs compared: {} later turns, {} same turn", games, later, same_turn);
    assert!(games >= 10 && later >= 20, "{} games, {} later", games, later);
}

/// A move revealed that one Pokemon's drawn build lacks replaces that build only (by the next best one that
/// has it) and raises the world's redraw count; worlds without that Pokemon keep their id and builds.
/// Every check is on, turn order included: when the reveal also changes how that Pokemon's speed facts are
/// used (no build with the move passes them: they are dropped, or a build is repaired), the count may fall, and
/// only the count is not checked; when the build drawn had been reached past candidates excluded for another
/// kind, only those passed over for a move are checked to rise (the count, and so the id, may not).
#[test]
fn a_reveal_replaces_only_the_build_it_contradicts() {
    let table = env::sets::default_builds();
    let bs = battles(20, 127);
    let (mut checked, mut dropped, mut speed_changed, mut other_kinds) = (0, 0, 0, 0);
    for (i, (b, _)) in bs.iter().enumerate() {
        if !six_shown(b) || entered(b).len() != 1 {
            continue;
        }
        let key = i as u64;
        let free = env::from_battle::items_may_move(b);
        let w0 = opponent_worlds(b, 2, &table, 5, None, key);
        // the Pokemon drawn last in a world (the highest preview index): Item Clause cannot pass its change on
        let Some((world, m)) = w0.iter().filter_map(|x| x.members.iter().max_by_key(|m| m.slot).filter(|m| !m.given).map(|m| (x, m))).next() else { continue };
        let mon = &b.sides[1].team[m.slot as usize];
        let sp = mon.species.or(mon.preview).unwrap();
        let free_slot = mon.moves.iter().position(|x| x.is_none()).unwrap();
        let reveal = table.get(sp).iter().filter(|c| env::lookahead::agrees(mon, &c.spec, free)).flat_map(|c| c.spec.moves[..c.spec.nmoves as usize].to_vec()).find(|mv| !m.guess.moves.contains(mv) && !["trick", "switcheroo", "thief", "covet", "bestow"].contains(&mv.id()));
        let Some(mv) = reveal else { continue };
        let mut b2 = *b;
        b2.sides[1].team[m.slot as usize].moves[free_slot] = Some(mv);
        let w1 = opponent_worlds(&b2, 2, &table, 5, None, key);
        assert_eq!(w0.len(), w1.len());
        let after = w1.iter().find(|x| x.three == world.three && x.draw == world.draw).expect("the same world");
        // the build drawn had been reached past candidates excluded for another kind (an entry row, an item
        // shown...): the replacement is drawn again from its stratum, so those may no longer lie on its way
        // and the count may fall or stay (then the id too); the candidates passed over for a move still rise
        // (met on the shipped pool: 4 passed over for `entry`, then 1 for the move)
        let other = m.reasons.iter().skip(1).any(|&r| r > 0);
        // with the revealed move no build may fit every fact any more: then a fact is dropped (`dropped`
        // rises), the draw runs over other candidates and the count may stay (met on the shipped pool)
        let facts_dropped = after.members.iter().find(|y| y.slot == m.slot).map_or(false, |y| y.dropped != m.dropped);
        assert!(other || facts_dropped || after.id() != world.id(), "a replaced build changes the id: {}", world.id());
        let new_item = after.members.iter().find(|y| y.slot == m.slot).and_then(|y| y.guess.item).filter(|x| !x.is_none());
        // Item Clause left nothing (every build left holds an item another has): those passed over for it
        // alone count again, so the count may fall. The drawn build's item is then replaced (`replaced`,
        // `clause=1`); once items may have changed hands the rule is dropped.
        let y = after.members.iter().find(|y| y.slot == m.slot).unwrap();
        // The same holds when it was the build drawn before the reveal whose item was replaced (met on the
        // shipped pool: 3 passed over for `speed` and the item replaced, then none passed over).
        let clause_dropped = facts_dropped || m.replaced.is_some() || y.replaced.is_some() || new_item.map_or(false, |it| after.members.iter().any(|y| y.slot != m.slot && y.guess.item == Some(it)));
        let speed = y.speed_dropped != m.speed_dropped || y.repaired.is_some() != m.repaired.is_some();
        if clause_dropped {
            dropped += 1;
        } else if speed {
            speed_changed += 1;
        } else if other {
            // a draw that met `CHAIN` excluded candidates in a row ends by count among those that pass:
            // then the candidates passed over are the same and the build drawn holds the move
            assert!(y.reasons[0] > m.reasons[0] || (y.reasons[0] == m.reasons[0] && y.guess.moves.contains(&mv)), "{} then {}: passed over for a move (battle {}, slot {}, revealed {}; reasons {:?} then {:?})", world.id(), after.id(), i, m.slot, mv.id(), m.reasons, y.reasons);
            other_kinds += 1;
        } else {
            let why = |w: &env::worlds::World| w.members.iter().map(|x| format!("slot {} passed {} {:?} replaced {:?} given {}", x.slot, x.passed_over, x.reasons, x.replaced.as_ref().map(|r| r.0.id()), x.given)).collect::<Vec<_>>().join("; ");
            assert!(after.redraws() > world.redraws() || (after.redraws() == world.redraws() && y.guess.moves.contains(&mv)), "{} then {}: before [{}] after [{}] (revealed {} for slot {})", world.id(), after.id(), why(world), why(after), mv.id(), m.slot);
        }
        for (x, y) in world.members.iter().zip(&after.members) {
            if x.slot == m.slot {
                assert!(y.guess.moves.contains(&mv) && !y.given, "the replacement has the move");
                assert!(clause_dropped || speed || y.reasons[0] == x.reasons[0] || (y.reasons[0] > x.reasons[0] && (other || y.passed_over > x.passed_over)), "passed over for a move");
            } else {
                assert_eq!(format!("{:?}", x.guess), format!("{:?}", y.guess), "another Pokemon's build changed");
            }
        }
        for (x, y) in w0.iter().zip(&w1) {
            if !x.members.iter().any(|z| z.slot == m.slot) {
                assert_eq!((x.id(), format!("{:?}", x.guesses())), (y.id(), format!("{:?}", y.guesses())));
            }
        }
        checked += 1;
    }
    println!("{} reveals checked, {} with Item Clause dropped or the item replaced, {} with the speed facts' use changed, {} passed over for other kinds before", checked, dropped, speed_changed, other_kinds);
    assert!(checked - dropped - speed_changed - other_kinds >= 5, "{} {} {} {}", checked, dropped, speed_changed, other_kinds);
}

/// A Battle rebuilt from its whole message list (a restart) has the same key and gives the same worlds and
/// the same choice.
#[test]
fn a_restart_gives_the_same_worlds() {
    let table = env::sets::default_builds();
    let ks = battles_kept(3, 131);
    let mut n = 0;
    for (i, (b, k, rec)) in ks.iter().enumerate().step_by(3) {
        let r = battle::Builder::rebuild(rec).battle;
        assert_eq!(r, *b, "decision {}", i);
        let key = r.key ^ 3;
        assert_eq!(format!("{:?}", opponent_worlds(b, 2, &table, 5, None, key)), format!("{:?}", opponent_worlds(&r, 2, &table, 5, None, key)));
        let x = by_name("lookahead@depth=1").unwrap().choose_move(b, *k, &mut Rng::new(i as u64));
        let y = by_name("lookahead@depth=1").unwrap().choose_move(&r, *k, &mut Rng::new(i as u64));
        assert_eq!(x, y);
        n += 1;
    }
    assert!(n >= 5);
}

/// With `unseen=1` the opponent in the search may switch to a member of its world that has not entered (one
/// world: never).
#[test]
fn the_opponent_may_switch_to_an_unseen_member() {
    use cg_engine::sim::Choice;
    // seed 167: on the shipped pool some seeds' games (157's) never leave a shown member
    // of theirs alive on the bench at these decisions, so no switch to one can be searched; 167's leave 10
    let bs = battles(20, 167);
    let (mut unseen, mut single) = (0, 0);
    for (i, (b, k)) in bs.iter().enumerate() {
        if *k != ReqKind::Turn || entered(b).len() >= 3 || legal(b, *k).count() < 2 {
            continue;
        }
        let Ok(an) = LookaheadPlayer::new(Config::parse("lookahead@depth=1,unseen=1").unwrap()).analyse(b, *k, i as u64) else { continue };
        assert!(an.runs.len() >= completions(b, None).len());
        for r in &an.runs {
            for c in r.theirs.iter().flatten() {
                if let Choice::Switch(s) = c {
                    unseen += !r.members[*s as usize].shown as usize;
                }
            }
        }
        let one = LookaheadPlayer::new(la1()).analyse(b, *k, i as u64).unwrap();
        for c in one.theirs.iter().flatten() {
            if let Choice::Switch(s) = c {
                assert!(one.runs[0].members[*s as usize].shown, "one world: no switch to an unseen member");
                single += 1;
            }
        }
    }
    println!("switches to unseen members {}, shown switches with one world {}", unseen, single);
    assert!(unseen > 20 && single > 0);
}

/// After a searched decision `search_notes` is valid JSON with every world, our actions with their orders
/// and the choice; none after a single legal action, and none from other players.
#[test]
fn search_notes_are_valid_json() {
    let bs = battles(6, 139);
    let mut searched = 0;
    for (i, (b, k)) in bs.iter().enumerate() {
        let mut p = by_name("lookahead").unwrap();
        let a = p.choose_move(b, *k, &mut Rng::new(i as u64));
        let notes = p.search_notes();
        if legal(b, *k).count() < 2 {
            assert!(notes.is_none());
            continue;
        }
        let Some(n) = notes else { continue };
        let text = n.to_string();
        // no value NaN or infinite (a name may hold "inf": Infestation, Infiltrator)
        assert!(["NaN", "inf", "-inf"].iter().all(|v| [":", ",", "["].iter().all(|p| !text.contains(&format!("{}{}", p, v)))), "{}", text);
        let j = battle::json::Json::parse(&text).unwrap();
        assert_eq!(j.get("chosen").and_then(|x| x.as_i64()), Some(a as i64));
        let worlds = j.get("worlds").and_then(|x| x.as_arr()).unwrap();
        assert_eq!(j.get("world_count").and_then(|x| x.as_i64()), Some(worlds.len() as i64));
        let wsum: f64 = worlds.iter().map(|w| w.get("weight").and_then(|x| x.as_f64()).unwrap()).sum();
        assert!(worlds.len() >= 1 && wsum <= 1.0 + 1e-9);
        let acts = j.get("actions").and_then(|x| x.as_arr()).unwrap();
        for w in worlds {
            assert_eq!(w.get("three").and_then(|x| x.as_arr()).unwrap().len(), 3);
            assert_eq!(w.get("matrix").and_then(|x| x.as_arr()).unwrap().len(), acts.len());
            assert_eq!(w.get("scores").and_then(|x| x.as_arr()).unwrap().len(), acts.len());
            let id = w.get("id").and_then(|x| x.as_str()).unwrap();
            assert!(id.starts_with('c') && id.contains("-d") && id.contains("-r"), "{}", id);
        }
        for x in acts {
            let a = x.get("action").and_then(|x| x.as_i64()).unwrap() as usize;
            let want = battle::order_for(b, &legal(b, *k), a).unwrap().to_json().to_string();
            assert_eq!(x.get("order").unwrap().to_string(), want);
        }
        assert!(j.get("ms").and_then(|x| x.as_f64()).unwrap() >= 0.0 && j.get("steps").and_then(|x| x.as_f64()).unwrap() > 0.0);
        // the table it drew from, and per opposing Pokemon its item shares across the worlds and in the table
        let t = j.get("table").unwrap();
        assert_eq!(t.get("from").and_then(|x| x.as_str()), Some("shipped"));
        // the shipped pool: 780 undated teams, 1398 dated `pcsa-ladder` teams of 4-18 Dec 2026 and 26 dated
        // op.gg teams of 2-7 Dec; its ladder teams' 1479 battles brought 4108 members, each seen at
        // `seenweight` 5
        let num = |t: &battle::json::Json, k: &str| t.get(k).and_then(|x| x.as_f64());
        let text = |t: &battle::json::Json, k: &str| t.get(k).and_then(|x| x.as_str()).map(str::to_string);
        assert_eq!((num(t, "teams"), num(t, "dated")), (Some(2204.0), Some(1424.0)));
        assert_eq!((num(t, "seenweight"), num(t, "seen")), (Some(5.0), Some(4108.0)));
        assert_eq!((text(t, "first").as_deref(), text(t, "last").as_deref()), (Some("2026-12-02"), Some("2026-12-18")));
        assert!(t.get("filter").is_none());
        if searched == 0 {
            // recent=1424: the table of the dated teams alone (every ladder team, so every sighting);
            // seenweight=0: no sighting counted
            let mut r = by_name("lookahead@recent=1424").unwrap();
            r.choose_move(b, *k, &mut Rng::new(i as u64));
            let rn = battle::json::Json::parse(&r.search_notes().unwrap().to_string()).unwrap();
            let rt = rn.get("table").unwrap();
            assert_eq!((num(rt, "teams"), num(rt, "dated"), num(rt, "seen")), (Some(1424.0), Some(1424.0), Some(4108.0)));
            assert_eq!((text(rt, "first").as_deref(), text(rt, "last").as_deref(), text(rt, "filter").as_deref()), (Some("2026-12-02"), Some("2026-12-18"), Some("recent=1424")));
            let mut r = by_name("lookahead@seenweight=0").unwrap();
            r.choose_move(b, *k, &mut Rng::new(i as u64));
            let rn = battle::json::Json::parse(&r.search_notes().unwrap().to_string()).unwrap();
            let rt = rn.get("table").unwrap();
            assert_eq!((num(rt, "teams"), num(rt, "seenweight"), num(rt, "seen")), (Some(2204.0), Some(0.0), Some(0.0)));
        }
        let shares = j.get("item_shares").and_then(|x| x.as_arr()).unwrap();
        assert!(!shares.is_empty());
        for s in shares {
            let items = s.get("items").and_then(|x| x.as_arr()).unwrap();
            let col = |k: usize| items.iter().map(|r| r.as_arr().unwrap()[k].as_f64().unwrap()).sum::<f64>();
            assert!((col(1) - 1.0).abs() < 0.01 && (col(2) - 1.0).abs() < 0.01, "{}", s.to_string());
            assert!(s.get("mon").and_then(|x| x.as_str()).is_some() && s.get("slot").and_then(|x| x.as_i64()).is_some());
        }
        searched += 1;
    }
    assert!(searched > 20, "{}", searched);
    let (b, k) = &bs[3];
    let mut t = by_name("tower").unwrap();
    t.choose_move(b, *k, &mut Rng::new(1));
    assert!(t.search_notes().is_none());
}

/// `unseen=0`: with worlds, the opponent in the search never switches at a turn choice to a member that has
/// not entered; the worlds themselves are the same as with `unseen=1`.
#[test]
fn unseen_0_keeps_the_opponent_to_those_entered() {
    use cg_engine::sim::Choice;
    assert!(!Config::parse("lookahead").unwrap().unseen && Config::parse("lookahead@unseen=1").unwrap().unseen);
    assert!(env::builtin::unknown_name("lookahead@unseen=2").contains("unseen=2: need a whole number 0..1"));
    // seed 167: on the shipped pool some seeds' games (157's) never leave a shown member
    // of theirs alive on the bench at these decisions, so no switch to one can be searched; 167's leave 10
    let bs = battles(20, 167);
    let (mut shown_switches, mut searched) = (0, 0);
    for (i, (b, k)) in bs.iter().enumerate() {
        if *k != ReqKind::Turn || entered(b).len() >= 3 || legal(b, *k).count() < 2 {
            continue;
        }
        let Ok(an) = LookaheadPlayer::new(Config::parse("lookahead@depth=1,unseen=0").unwrap()).analyse(b, *k, i as u64) else { continue };
        let all = LookaheadPlayer::new(Config::parse("lookahead@depth=1,unseen=1").unwrap()).analyse(b, *k, i as u64).unwrap();
        assert_eq!(an.runs.iter().map(|r| (r.id.clone(), format!("{:?}", r.members))).collect::<Vec<_>>(), all.runs.iter().map(|r| (r.id.clone(), format!("{:?}", r.members))).collect::<Vec<_>>());
        for r in &an.runs {
            for c in r.theirs.iter().flatten() {
                if let Choice::Switch(s) = c {
                    assert!(r.members[*s as usize].shown, "a switch to an unseen member at a turn choice");
                    shown_switches += 1;
                }
            }
        }
        searched += 1;
    }
    assert!(searched > 20 && shown_switches > 0, "{} {}", searched, shown_switches);
}

// ---- team preview options

/// Team preview Battles of both seats over `games` games (tower against max_damage).
fn previews(games: u64, seed: u64) -> Vec<Battle> {
    let cfg = EnvConfig { games: 1, seed, team_mode: TeamMode::AsGiven, max_steps: 1000, checks: false, keep_records: false, auto_locked: true, replace_before_rows: true, pickers: [env::Picker::Manual; 2] };
    let mut env = BatchEnv::new(Arc::new(common::pool()), cfg);
    let mut ps = [by_name("tower").unwrap(), by_name("max_damage").unwrap()];
    let mut out = vec![];
    let mut rng = Rng::new(seed);
    let mut lg = Vec::new();
    while env.games_done < games {
        let p = env.pending(0);
        let seat = p.seat as usize;
        let b = *env.battle(0, seat);
        let act = match p.kind {
            RequestKind::Preview => {
                out.push(b);
                preview_action(ps[seat].teampreview(&b, &mut rng)).unwrap()
            }
            k => ps[seat].choose_move(&b, if k == RequestKind::Replace { ReqKind::Replace } else { ReqKind::Turn }, &mut rng) as u16,
        };
        env.legal_actions(0, &mut lg);
        env.act(&[if lg.contains(&act) { act } else { lg[0] }]).unwrap();
    }
    out
}

fn stone_holder(b: &Battle, i: u8) -> bool {
    let s = &b.sets[i as usize];
    s.item.map_or(false, |it| it.data().mega_stone.iter().any(|(from, _)| *from == s.species))
}

fn picks(name: &str, b: &Battle) -> [u8; 3] {
    by_name(name).unwrap().teampreview(b, &mut Rng::new(1))
}

/// `onemega=1` brings exactly one Mega Stone holder when the team has one (and two others), and changes
/// nothing for a team without; also on max damage's picks when no opposing preview is shown.
#[test]
fn onemega_brings_one_stone_holder() {
    let (mut with, mut without, mut changed) = (0, 0, 0);
    for b in previews(40, 151) {
        let no_preview = {
            let mut x = b;
            for m in x.sides[1].team.iter_mut() {
                m.preview = None;
                m.species = None;
            }
            x
        };
        for bt in [b, no_preview] {
            let plain = picks("lookahead", &bt);
            let one = picks("lookahead@onemega=1", &bt);
            let holders = (0..b.n_own).filter(|&i| stone_holder(&bt, i)).count();
            if holders >= 1 && b.n_own as usize - holders >= 2 {
                assert_eq!(one.iter().filter(|&&i| stone_holder(&bt, i)).count(), 1, "{:?} {:?}", one, plain);
                with += 1;
                changed += (one != plain) as usize;
            } else {
                assert_eq!(one, plain, "no rule without a stone holder");
                without += (holders == 0 && bt == b) as usize;
            }
            let mut s = one;
            s.sort();
            assert!(s[0] < s[1] && s[1] < s[2] && (s[2] as usize) < b.n_own as usize);
        }
    }
    println!("previews with a stone holder {}, changed {}, teams without {}", with, changed, without);
    assert!(with > 40 && changed > 0, "{} {}", with, changed);
}

/// `lead=` puts the named Pokemon first when it is among the three and changes nothing else; several: the
/// first listed that is present; a species not among the three changes nothing; an unknown id is refused.
#[test]
fn lead_puts_the_named_pokemon_first() {
    let bs = previews(20, 157);
    for b in &bs {
        let plain = picks("lookahead", b);
        let sp = |i: u8| b.sets[i as usize].species.id();
        let same_three = |x: [u8; 3]| {
            let (mut a, mut c) = (x, plain);
            a.sort();
            c.sort();
            a == c
        };
        let second = picks(&format!("lookahead@lead={}", sp(plain[1])), b);
        assert!(same_three(second) && second[0] == plain[1], "{:?} {:?}", second, plain);
        let out = (0..b.n_own).find(|i| !plain.contains(i)).unwrap();
        assert_eq!(picks(&format!("lookahead@lead={}", sp(out)), b), plain, "not among the three: no change");
        let several = picks(&format!("lookahead@lead={}+{}+{}", sp(out), sp(plain[2]), sp(plain[1])), b);
        assert!(same_three(several) && several[0] == plain[2], "the first listed that is present leads");
    }
    assert_eq!(Config::parse("lookahead@lead=garchomp+gholdengo").unwrap().lead.len(), 2);
    for bad in ["lookahead@lead=nosuchmon", "lookahead@lead=garchomp+nosuchmon", "lookahead@lead=", "lookahead@onemega=2"] {
        assert!(by_name(bad).is_none(), "{}", bad);
    }
    assert!(env::builtin::unknown_name("lookahead@lead=nosuchmon").contains("lead=nosuchmon: need species ids joined by +"));
}

/// `seenweight` weights the live sightings of the pool's `pcsa-ladder` teams in the table, and
/// the notes' `table` reports it with the sightings counted; with `builds=` the file is the table and the
/// option is ignored (null).
#[test]
fn seenweight_in_the_table_and_its_notes() {
    // the default: a sighting counts 5 pool sets (`seenweight=1` counts it as one)
    assert_eq!(Config::check("lookahead").unwrap().seenweight, env::lookahead::SEENWEIGHT_DEFAULT);
    assert_eq!(env::lookahead::SEENWEIGHT_DEFAULT, 5.0);
    assert_eq!(Config::check("lookahead@seenweight=1").unwrap().seenweight, 1.0);
    assert_eq!(Config::check("lookahead@seenweight=5").unwrap().seenweight, 5.0);
    assert_eq!(Config::check("lookahead@seenweight=0").unwrap().seenweight, 0.0);
    for bad in ["-1", "x", "1001"] {
        assert!(Config::check(&format!("lookahead@seenweight={}", bad)).is_err(), "{}", bad);
    }
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/seen_teams_o.json");
    let pool = TeamPool::read(&std::fs::read_to_string(path).unwrap()).unwrap();
    let f = env::teams::DateFilter::default();
    let bs = battles(6, 139);
    let num = |t: &battle::json::Json, k: &str| t.get(k).and_then(|x| x.as_f64());
    let mut checked = 0;
    for (i, (b, k)) in bs.iter().enumerate() {
        if legal(b, *k).count() < 2 {
            continue;
        }
        for w in [0.0, 1.0, 5.0] {
            let mut p = by_name(&format!("lookahead@seenweight={}", w)).unwrap();
            p.use_pool_sets(&pool.teams, &pool.dates, &pool.sets);
            p.choose_move(b, *k, &mut Rng::new(i as u64));
            let Some(n) = p.search_notes() else { continue };
            let j = battle::json::Json::parse(&n.to_string()).unwrap();
            let t = j.get("table").unwrap();
            let want = env::sets::BuildTable::of_pool(&pool.teams, &pool.dates, &pool.sets, &f, w).info.seen as f64;
            assert_eq!(t.get("from").and_then(|x| x.as_str()), Some("pool"));
            assert_eq!((num(t, "seenweight"), num(t, "seen"), num(t, "teams")), (Some(w), Some(want), Some(151.0)));
            checked += 1;
        }
        // a builds file: the table as the file gives it, seenweight ignored
        let mut q = by_name(&format!("lookahead@worlds=4,seenweight=5,builds={}", path)).unwrap();
        q.use_pool_sets(&pool.teams, &pool.dates, &pool.sets);
        q.choose_move(b, *k, &mut Rng::new(i as u64));
        if let Some(n) = q.search_notes() {
            let j = battle::json::Json::parse(&n.to_string()).unwrap();
            let t = j.get("table").unwrap();
            assert_eq!(t.get("from").and_then(|x| x.as_str()), Some("builds"));
            assert!(t.get("seenweight").unwrap().is_null());
            assert_eq!(num(t, "seen"), Some(0.0));
        }
        if checked >= 6 {
            break;
        }
    }
    assert!(checked >= 6, "{}", checked);
}
