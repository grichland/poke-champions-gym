//! Weighted teams, build alternatives and brings: a team object may carry a draw `weight`, members with
//! build alternatives drawn jointly with six distinct items, and the battles it was seen in (`brings`,
//! for `Picker::Observed` and lookahead's `seenweight`). A file without them reads, draws and plays
//! exactly as a plain teams file.

use battle::json::Json as BJ;
use cg_engine::sim::outcome::Seeded;
use env::batch::{observed_picks, Picker};
use env::ruleset::Ruleset;
use env::sets::{BuildTable, SCALE};
use env::teams::{mix, Bring, DateFilter, TeamPool, COMBO_CAP, PLAIN_BUILDS};
use env::{BatchEnv, EnvConfig, TeamMode};
use std::sync::Arc;

const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/seen_teams_o.json");

fn shipped_text() -> String {
    std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../python/champions_gym/data/teams.json")).unwrap()
}

/// The shipped pool's teams, each a list of six set objects.
fn shipped() -> Vec<Vec<BJ>> {
    let j = BJ::parse(&shipped_text()).unwrap();
    j.as_arr()
        .unwrap()
        .iter()
        .map(|t| {
            let sets = if t.as_arr().is_some() { t } else { t.get("team").unwrap() };
            sets.as_arr().unwrap().clone()
        })
        .collect()
}

fn obj(pairs: Vec<(&str, BJ)>) -> BJ {
    let mut o = BJ::obj();
    for (k, v) in pairs {
        o.set(k, v);
    }
    o
}

fn with(s: &BJ, k: &str, v: BJ) -> BJ {
    let mut s = s.clone();
    s.set(k, v);
    s
}

fn team_obj(sets: Vec<BJ>, more: Vec<(&str, BJ)>) -> BJ {
    let mut o = obj(more);
    o.set("team", BJ::from(sets));
    o
}

fn text(teams: Vec<BJ>) -> String {
    BJ::from(teams).to_string()
}

/// A member with build alternatives: (set, share) pairs.
fn member(builds: Vec<(BJ, f64)>, confirmed: Option<BJ>) -> BJ {
    let sp = builds[0].0.get("species").unwrap().clone();
    let b: Vec<BJ> = builds.into_iter().map(|(s, sh)| with(&s, "share", BJ::from(sh))).collect();
    let mut m = obj(vec![("species", sp), ("builds", BJ::from(b))]);
    if let Some(c) = confirmed {
        m.set("confirmed", c);
    }
    m
}

fn seeded(i: u64) -> Seeded {
    Seeded::new(mix(0x0123, i))
}

/// Seat 0's team id over `n` draws.
fn first_counts(p: &TeamPool, n: u64) -> Vec<u64> {
    let mut c = vec![0u64; p.teams.len()];
    for i in 0..n {
        let d = p.draw_full(&mut seeded(i), TeamMode::AsGiven, 0);
        c[d.ids[0]] += 1;
    }
    c
}

#[test]
fn team_weights_draw_in_proportion() {
    let t = shipped();
    let w = [1.0, 2.0, 0.0, 5.0, 2.0];
    let teams: Vec<BJ> = (0..5).map(|i| team_obj(t[i].clone(), vec![("weight", BJ::from(w[i]))])).collect();
    let p = TeamPool::from_json(&text(teams.clone())).unwrap();
    assert!(p.weighted());
    assert_eq!(p.file_weights.as_deref(), Some(&w[..]));
    let n = 50_000;
    let c = first_counts(&p, n);
    for i in 0..5 {
        let want = w[i] / 10.0;
        let got = c[i] as f64 / n as f64;
        assert!((got - want).abs() < 0.01, "team {}: {} vs {}", i, got, want);
    }
    // weight 0: kept in the pool, never drawn by either seat
    assert_eq!(p.teams.len(), 5);
    for i in 0..5000 {
        let d = p.draw_full(&mut seeded(i), TeamMode::AsGiven, (i % 2) as usize);
        assert!(d.ids[0] != 2 && d.ids[1] != 2 && d.ids[0] != d.ids[1]);
    }
    // an explicit team_weights replaces the file's (no product): team 2 is drawn
    let mut q = TeamPool::from_json(&text(teams.clone())).unwrap();
    q.set_weights(&[1.0; 5], &[1.0; 5], true).unwrap();
    let c = first_counts(&q, n);
    for x in &c {
        assert!((*x as f64 / n as f64 - 0.2).abs() < 0.01, "{:?}", c);
    }
    // filters first: since keeps the dated teams 3 and 4, the weights apply to those
    let dated: Vec<BJ> = (0..5).map(|i| team_obj(t[i].clone(), vec![("weight", BJ::from(w[i])), ("date", BJ::from(if i >= 3 { "2026-12-05" } else { "2026-12-01" }))])).collect();
    let mut r = TeamPool::read(&text(dated.clone())).unwrap();
    r.filter(&DateFilter::new(None, Some("2026-12-04")).unwrap());
    let r = r.at_least_two().unwrap();
    assert_eq!(r.file_index, vec![3, 4]);
    let c = first_counts(&r, n);
    assert!((c[0] as f64 / n as f64 - 5.0 / 7.0).abs() < 0.01, "{:?}", c);
    // the teams kept all weigh 0: a clear error
    let zero: Vec<BJ> = (0..5).map(|i| team_obj(t[i].clone(), vec![("weight", BJ::from(if i < 3 { 1.0 } else { 0.0 })), ("date", BJ::from(if i >= 3 { "2026-12-05" } else { "2026-12-01" }))])).collect();
    let mut z = TeamPool::read(&text(zero)).unwrap();
    z.filter(&DateFilter::new(None, Some("2026-12-04")).unwrap());
    let e = z.clone().at_least_two().unwrap_err();
    assert!(e.contains("weight 0") && e.contains("since=2026-12-04"), "{}", e);
    // an explicit team_weights replaces them: the file's zero total is not checked, the draw follows it
    let mut z = z.at_least_two_with(false).unwrap();
    z.set_weights(&[1.0; 5], &[1.0; 5], true).unwrap();
    let c = first_counts(&z, 2000);
    assert!(c.iter().all(|&x| x > 800), "{:?}", c);
    // one team with a positive weight cannot make a game
    let one: Vec<BJ> = (0..3).map(|i| team_obj(t[i].clone(), vec![("weight", BJ::from(if i == 1 { 1.0 } else { 0.0 }))])).collect();
    let e = TeamPool::from_json(&text(one.clone())).unwrap_err();
    assert!(e.contains("only team 1"), "{}", e);
    let mut q = TeamPool::read(&text(one)).unwrap().at_least_two_with(false).unwrap();
    q.set_weights(&[1.0; 3], &[1.0; 3], true).unwrap();
    assert!(first_counts(&q, 600).iter().all(|&x| x > 100));
    // a bad weight is a team not accepted, with the reason
    let bad = vec![team_obj(t[0].clone(), vec![("weight", BJ::from(-1.0))]), team_obj(t[1].clone(), vec![("weight", BJ::from("x"))]), BJ::from(t[2].clone()), BJ::from(t[3].clone())];
    let p = TeamPool::read(&text(bad)).unwrap();
    assert_eq!(p.errors.len(), 2);
    assert!(p.errors.iter().all(|e| e.1.contains("weight")), "{:?}", p.errors);
}

/// Equal weights draw uniformly, exactly as a file without them (the same stream).
#[test]
fn equal_weights_and_no_new_fields_draw_as_before() {
    let t = shipped();
    let plain: Vec<BJ> = (0..40).map(|i| BJ::from(t[i].clone())).collect();
    let ones: Vec<BJ> = (0..40).map(|i| team_obj(t[i].clone(), vec![("weight", BJ::from(1.0))])).collect();
    let twos: Vec<BJ> = (0..40).map(|i| team_obj(t[i].clone(), vec![("weight", BJ::from(2.5))])).collect();
    // every member a single build of share 1: one combination, nothing drawn
    let single: Vec<BJ> = (0..40).map(|i| BJ::from(t[i].iter().map(|s| member(vec![(s.clone(), 1.0)], None)).collect::<Vec<_>>())).collect();
    let a = TeamPool::from_json(&text(plain)).unwrap();
    assert!(!a.weighted() && !a.has_alternatives() && a.file_weights.is_none());
    assert!(a.sets.iter().all(|s| s.is_plain()) && a.brings.iter().all(|b| b.is_empty()) && a.joints.iter().all(|j| j.is_none()));
    for other in [ones, twos, single] {
        let b = TeamPool::from_json(&text(other)).unwrap();
        assert!(!b.weighted());
        assert_eq!(a.teams, b.teams);
        for i in 0..2000 {
            let (mut r1, mut r2) = (seeded(i), seeded(i));
            let (x, y) = (a.draw_full(&mut r1, TeamMode::AsGiven, 0), b.draw_full(&mut r2, TeamMode::AsGiven, 0));
            assert_eq!((x.ids, x.teams), (y.ids, y.teams));
            assert_eq!(r1.next_u64(), r2.next_u64(), "the same stream after the draw");
            assert_eq!(x.builds, [PLAIN_BUILDS; 2]);
        }
    }
    // a pool of plain teams: nothing new, its table as of_dated, its pool table the plain one (the shipped
    // pool is weighted: its ladder teams at 5, op.gg's at 3)
    let f = DateFilter::default();
    let x = BuildTable::of_dated(&a.teams, &a.dates, &f);
    let y = BuildTable::of_pool(&a.teams, &a.dates, &a.sets, &f, 1.0);
    assert_eq!(format!("{:?}", x.by), format!("{:?}", y.by));
    assert_eq!((y.info.seen, y.info.scaled), (0, false));
    let z = env::sets::builds_for_pool(&a.teams, &a.dates, &a.sets, &f, 5.0);
    assert!(Arc::ptr_eq(&z, &env::sets::builds_for_dated(&a.teams, &a.dates, &f)));
    // the shipped pool is not plain: its ladder teams carry alternatives and brings, its
    // op.gg teams `weight` 3, so its pool table is not the plain one
    let s = TeamPool::from_json(&shipped_text()).unwrap();
    assert!(s.weighted() && s.has_alternatives() && !s.sets.iter().all(|x| x.is_plain()));
    assert!(!Arc::ptr_eq(&env::sets::default_builds_seen(&f, 1.0), &env::sets::default_builds()));
}

/// A team's `weight` in the build table: its sets count `weight` times, a ladder team's
/// sightings (`seenweight` per battle for each member brought) on top; weight 0 adds only its sightings. A
/// team that gives no weight and is not a ladder team counts `PLAIN_WEIGHT` beside teams that are not plain.
/// A team of weight 1 (or none) is plain sets; of weight 3, not.
#[test]
fn a_teams_weight_counts_its_sets() {
    let t = shipped();
    let br = BJ::parse(r#"[{"battle": "x", "brought": [0, 1, 2], "lead": 0}]"#).unwrap();
    let f = DateFilter::default();
    for (w1, sw) in [(1.0, 0.0), (0.0, 2.0), (5.0, 1.0), (0.0, 0.0)] {
        // team 0 at weight 3; team 1 met on the ladder once, at weight w1; team 2 plain (a game needs two
        // teams of positive weight)
        let a = team_obj(t[0].clone(), vec![("weight", BJ::from(3.0))]);
        let b = team_obj(t[1].clone(), vec![("date", BJ::from("2026-12-06")), ("source", BJ::from("pcsa-ladder")), ("id", BJ::from("w")), ("weight", BJ::from(w1)), ("brings", br.clone())]);
        let p = TeamPool::from_json(&text(vec![a, b, BJ::from(t[2].clone())])).unwrap();
        assert_eq!(p.sets.iter().map(|s| s.weight).collect::<Vec<_>>(), vec![Some(3.0), Some(w1), None]);
        let tb = BuildTable::of_pool(&p.teams, &p.dates, &p.sets, &f, sw);
        assert_eq!((tb.info.scaled, tb.info.seen), (true, if sw > 0.0 { 3 } else { 0 }));
        // per species: team 0's sets 3 times, team 1's w1 times plus sw for each of the three brought, team
        // 2's `PLAIN_WEIGHT` times (counts are the weights times `SCALE`)
        let mut want = std::collections::BTreeMap::<u16, f64>::new();
        for m in 0..6 {
            *want.entry(p.teams[0][m].species.0).or_default() += 3.0;
            *want.entry(p.teams[1][m].species.0).or_default() += w1 + if m < 3 { sw } else { 0.0 };
            *want.entry(p.teams[2][m].species.0).or_default() += env::sets::PLAIN_WEIGHT;
        }
        for (sp, total) in want {
            let got: u32 = tb.get(cg_engine::sim::data::SpeciesId(sp)).iter().map(|c| c.count).sum();
            assert_eq!(got as f64, (total * SCALE).round(), "species {} weight {} seenweight {}", sp, w1, sw);
        }
    }
    let plain = |w: f64| team_obj(t[2].clone(), vec![("weight", BJ::from(w))]);
    let p = TeamPool::from_json(&text(vec![plain(1.0), plain(3.0), BJ::from(t[3].clone())])).unwrap();
    assert_eq!(p.sets.iter().map(|s| s.is_plain()).collect::<Vec<_>>(), vec![true, false, true]);
}

/// The shipped pool's table at the default `seenweight` (5): a ladder team met in one battle
/// counts each member it brought at (1 + 5) x each build's share, each member it did not at its share
/// alone (counts the weights times `SCALE`, each build rounded); over the whole pool its 4108 brought
/// members are the table's `seen`.
#[test]
fn the_shipped_table_counts_a_sighting_five_times() {
    let w = env::lookahead::Config::default().seenweight;
    assert_eq!(w, env::lookahead::SEENWEIGHT_DEFAULT);
    assert_eq!(w, 5.0);
    let s = TeamPool::from_json(&shipped_text()).unwrap();
    let f = DateFilter::default();
    let i = (0..s.teams.len()).find(|&i| s.sets[i].ladder && s.sets[i].battles == 1).unwrap();
    let ts = &s.sets[i];
    let brought: Vec<usize> = (0..6).filter(|&m| ts.brought[m] > 0).collect();
    assert_eq!(brought.len(), 3, "team {}", i);
    let one = BuildTable::of_pool(&s.teams[i..=i], &s.dates[i..=i], &s.sets[i..=i], &f, w);
    assert!(one.info.scaled);
    assert_eq!(one.info.seen, 3);
    for m in 0..6 {
        let alts: Vec<_> = if ts.members[m].is_empty() { vec![(s.teams[i][m], 1.0)] } else { ts.members[m].clone() };
        let per = if brought.contains(&m) { 1.0 + w } else { 1.0 };
        let want: f64 = alts.iter().map(|(_, sh)| (sh * per * SCALE).round().max(1.0)).sum();
        let got: u32 = one.get(s.teams[i][m].species).iter().map(|c| c.count).sum();
        assert!((got as f64 - want).abs() <= alts.len() as f64, "team {} member {}: {} for {}", i, m, got, want);
        assert!((got as f64 - per * SCALE).abs() <= alts.len() as f64, "team {} member {}: {} for {} x SCALE", i, m, got, per);
    }
    // the shipped table at the default: every ladder team's sightings, as of_pool gives them
    let all = env::sets::default_builds_seen(&f, w);
    let mine = BuildTable::of_pool(&s.teams, &s.dates, &s.sets, &f, w);
    assert_eq!(format!("{:?}", all.by), format!("{:?}", mine.by));
    assert_eq!((all.info.n, all.info.seen, all.info.scaled), (2204, 4108, true));
}

/// Two members whose builds share items: the joint draw follows the product of shares over the combinations
/// with distinct items.
#[test]
fn joint_draws_follow_the_product_of_shares() {
    let t = shipped();
    let t0 = &t[0];
    let (i0, i1) = (t0[0].get("item").unwrap().clone(), t0[1].get("item").unwrap().clone());
    assert_ne!(i0.to_string(), i1.to_string());
    let m0 = member(vec![(t0[0].clone(), 0.5), (with(&t0[0], "item", i1.clone()), 0.5)], None);
    let m1 = member(vec![(t0[1].clone(), 8.0), (with(&t0[1], "item", i0.clone()), 2.0)], None);
    let mut sets = vec![m0, m1];
    sets.extend(t0[2..].iter().cloned());
    let p = TeamPool::from_json(&text(vec![team_obj(sets, vec![("id", BJ::from("alt"))]), BJ::from(t[1].clone())])).unwrap();
    assert!(p.has_alternatives());
    let j = p.joints[0].as_ref().unwrap();
    assert_eq!(j.n_combos, 2);
    let probs = j.probabilities().unwrap();
    // (0, 0): 0.5 x 0.8 = 0.4 and (1, 1): 0.5 x 0.2 = 0.1, of 0.5
    assert_eq!(probs.len(), 2);
    assert!((probs[0].1 - 0.8).abs() < 1e-12 && probs[0].0[..2] == [0, 0], "{:?}", probs);
    assert!((probs[1].1 - 0.2).abs() < 1e-12 && probs[1].0[..2] == [1, 1], "{:?}", probs);
    // the pool's team holds the most probable combination
    assert_eq!(p.teams[0], j.team(&probs[0].0));
    let n = 40_000;
    let mut ones = 0;
    for i in 0..n {
        let d = p.draw_full(&mut seeded(i), TeamMode::AsGiven, 0);
        let k = d.ids.iter().position(|&x| x == 0).unwrap();
        let b = d.builds[k];
        assert_eq!(&b[2..], &[-1, -1, -1, -1]);
        assert!(b[0] == b[1], "{:?}", b);
        ones += (b[0] == 1) as u64;
        assert_eq!(d.teams[k], j.team(&[b[0] as u8, b[1] as u8, 0, 0, 0, 0]));
        let items: Vec<_> = d.teams[k].iter().map(|m| m.item).filter(|x| !x.is_none()).collect();
        assert!(items.iter().enumerate().all(|(a, x)| !items[..a].contains(x)));
    }
    assert!((ones as f64 / n as f64 - 0.2).abs() < 0.01, "{}", ones);
}

/// Six members of six builds each with 36 distinct items: past the cap a game's builds are redrawn, the
/// same distribution (independent here except the one clash put in).
#[test]
fn past_the_cap_draws_are_redraws() {
    let t = shipped();
    let mut items: Vec<String> = Vec::new();
    for team in &t {
        for s in team {
            if let Some(i) = s.get("item").and_then(|x| x.as_str()) {
                if !i.is_empty() && !items.iter().any(|x| x == i) && !i.ends_with("ite") && !i.contains("Orb") {
                    items.push(i.to_string());
                }
            }
        }
    }
    assert!(items.len() >= 36, "{}", items.len());
    let shares = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
    let mut sets = Vec::new();
    for m in 0..6 {
        let mut b: Vec<(BJ, f64)> = (0..6).map(|k| (with(&t[0][m], "item", BJ::from(items[m * 6 + k].as_str())), shares[k])).collect();
        if m == 1 {
            // member 1's build 5 holds member 0's build 5's item
            b[5].0 = with(&t[0][1], "item", BJ::from(items[5].as_str()));
        }
        sets.push(member(b, None));
    }
    let p = TeamPool::from_json(&text(vec![BJ::from(sets), BJ::from(t[1].clone())])).unwrap();
    let j = p.joints[0].as_ref().unwrap();
    assert_eq!(j.n_combos, COMBO_CAP + 1);
    assert!(j.probabilities().is_none());
    let n = 30_000u64;
    let mut c = [[0u64; 6]; 6];
    for i in 0..n {
        let d = p.draw_full(&mut seeded(i), TeamMode::AsGiven, 0);
        let k = d.ids.iter().position(|&x| x == 0).unwrap();
        let b = d.builds[k];
        assert!(!(b[0] == 5 && b[1] == 5), "the clash is never drawn");
        for m in 0..6 {
            c[m][b[m] as usize] += 1;
        }
    }
    let s = 21.0;
    let clash = (6.0 / s) * (6.0 / s);
    for m in 2..6 {
        for k in 0..6 {
            let got = c[m][k] as f64 / n as f64;
            assert!((got - shares[k] / s).abs() < 0.012, "member {} build {}: {}", m, k, got);
        }
    }
    // member 0's build 5 given member 1 is not build 5: (6/21)(1 - 6/21) / (1 - clash)
    let want = (6.0 / s) * (1.0 - 6.0 / s) / (1.0 - clash);
    let got = c[0][5] as f64 / n as f64;
    assert!((got - want).abs() < 0.012, "{} vs {}", got, want);
}

#[test]
fn alternatives_are_checked() {
    let t = shipped();
    let t0 = &t[0];
    let first_move = t0[0].get("moves").unwrap().as_arr().unwrap()[0].clone();
    // the set's other moves: without the first
    let other = BJ::from(t0[0].get("moves").unwrap().as_arr().unwrap()[1..].to_vec());
    let teamwith = |m0: BJ| {
        let mut s = vec![m0];
        s.extend(t0[1..].iter().cloned());
        text(vec![team_obj(s, vec![]), BJ::from(t[1].clone()), BJ::from(t[2].clone())])
    };
    // confirmed parts every build holds: fine
    let ok = member(vec![(t0[0].clone(), 0.6), (with(&t0[0], "nature", BJ::from("Hardy")), 0.4)], Some(obj(vec![("moves", BJ::from(vec![first_move.clone()])), ("item", BJ::Null), ("ability", t0[0].get("ability").unwrap().clone())])));
    let p = TeamPool::read(&teamwith(ok)).unwrap();
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    // a confirmed move one build lacks: an error naming the build
    let bad = member(vec![(t0[0].clone(), 0.6), (with(&t0[0], "moves", other.clone()), 0.4)], Some(obj(vec![("moves", BJ::from(vec![first_move.clone()]))])));
    let p = TeamPool::read(&teamwith(bad.clone())).unwrap();
    assert_eq!(p.errors.len(), 1);
    assert!(p.errors[0].1.contains("build 1") && p.errors[0].1.contains("confirmed move"), "{:?}", p.errors);
    let r = Ruleset::load("regmd-singles").unwrap();
    let j = env::teams::Json::parse(&teamwith(bad)).unwrap();
    let probs = r.check_team(&j.as_arr().unwrap()[0]);
    assert!(probs.iter().any(|x| x.kind == "confirmed" && x.msg.contains("build 1")), "{:?}", probs);
    // a confirmed item one build lacks
    let bad_item = member(vec![(t0[0].clone(), 0.6), (with(&t0[0], "item", t0[1].get("item").unwrap().clone()), 0.4)], Some(obj(vec![("item", t0[0].get("item").unwrap().clone())])));
    let p = TeamPool::read(&teamwith(bad_item)).unwrap();
    assert!(p.errors[0].1.contains("confirmed item"), "{:?}", p.errors);
    // another species among the builds
    let wrong = member(vec![(t0[0].clone(), 0.5), (with(&t0[1], "species", t0[1].get("species").unwrap().clone()), 0.5)], None);
    let p = TeamPool::read(&teamwith(wrong)).unwrap();
    assert!(p.errors[0].1.contains("is not the member's"), "{:?}", p.errors);
    // an alternative illegal under the ruleset: caught by the check, the team not accepted under it
    let illegal = member(vec![(t0[0].clone(), 0.5), (with(&t0[0], "moves", BJ::from(vec![first_move.clone(), BJ::from("Spore")])), 0.5)], None);
    let txt = teamwith(illegal);
    let p = TeamPool::read(&txt).unwrap();
    assert!(p.errors.is_empty(), "the set format reads it: {:?}", p.errors);
    let j = env::teams::Json::parse(&txt).unwrap();
    let probs = r.check_team(&j.as_arr().unwrap()[0]);
    assert!(probs.iter().any(|x| !x.is_warning() && x.msg.contains("build 1:")), "{:?}", probs);
    let p = TeamPool::read_under(&txt, Some(Arc::new(r.clone()))).unwrap();
    assert_eq!(p.errors.iter().map(|e| e.0).collect::<Vec<_>>(), vec![0], "{:?}", p.errors);
    // shares: all 0 refused, a negative one refused, 0 among others kept and never drawn
    let zero = member(vec![(t0[0].clone(), 0.0), (with(&t0[0], "nature", BJ::from("Hardy")), 0.0)], None);
    assert!(TeamPool::read(&teamwith(zero)).unwrap().errors[0].1.contains("share 0"));
    let neg = member(vec![(t0[0].clone(), -1.0), (with(&t0[0], "nature", BJ::from("Hardy")), 1.0)], None);
    assert!(TeamPool::read(&teamwith(neg)).unwrap().errors[0].1.contains("share"));
    let some = member(vec![(t0[0].clone(), 0.0), (with(&t0[0], "nature", BJ::from("Hardy")), 3.0)], None);
    let p = TeamPool::from_json(&teamwith(some)).unwrap();
    assert_eq!(p.sets[0].members[0].iter().map(|x| x.1).collect::<Vec<_>>(), vec![0.0, 1.0]);
    for i in 0..500 {
        let d = p.draw_full(&mut seeded(i), TeamMode::AsGiven, 0);
        if let Some(k) = d.ids.iter().position(|&x| x == 0) {
            assert_eq!(d.builds[k][0], 1);
        }
    }
    // no combination of distinct items: rejected (both members' only builds hold the same item)
    let clash = member(vec![(with(&t0[0], "item", t0[1].get("item").unwrap().clone()), 1.0)], None);
    let p = TeamPool::read(&teamwith(clash.clone())).unwrap();
    assert!(p.errors[0].1.contains("six distinct items"), "{:?}", p.errors);
    let j = env::teams::Json::parse(&teamwith(clash)).unwrap();
    assert!(r.check_team(&j.as_arr().unwrap()[0]).iter().any(|x| x.kind == "item clause"));
    // at most 127 builds per member (a build's index is reported as an i8)
    let many = |n: usize| member((0..n).map(|_| (t0[0].clone(), 1.0)).collect(), None);
    let p = TeamPool::read(&teamwith(many(128))).unwrap();
    assert!(p.errors.len() == 1 && p.errors[0].1.contains("128 builds (at most 127)"), "{:?}", p.errors);
    let j = env::teams::Json::parse(&teamwith(many(300))).unwrap();
    assert!(r.check_team(&j.as_arr().unwrap()[0]).iter().any(|x| x.kind == "builds" && x.msg.contains("at most 127")));
    let p = TeamPool::from_json(&teamwith(many(127))).unwrap();
    assert!(p.errors.is_empty());
    let mut seen_hi = false;
    for i in 0..400 {
        let d = p.draw_full(&mut seeded(i), TeamMode::AsGiven, 0);
        if let Some(k) = d.ids.iter().position(|&x| x == 0) {
            assert!((0..127).contains(&d.builds[k][0]), "{:?}", d.builds[k]);
            seen_hi |= d.builds[k][0] > 100;
        }
    }
    assert!(seen_hi);
    // brings: slots 0..5, at most three, the lead among them
    for (b, why) in [(r#"[{"brought": [0, 6]}]"#, "slot 0..5"), (r#"[{"brought": [0, 1, 2, 3]}]"#, "at most 3"), (r#"[{"brought": [0, 1], "lead": 2}]"#, "not among"), (r#"[{"brought": [1, 1]}]"#, "twice")] {
        let tt = team_obj(t0.clone(), vec![("brings", BJ::parse(b).unwrap())]);
        let p = TeamPool::read(&text(vec![tt, BJ::from(t[1].clone())])).unwrap();
        assert!(p.errors.len() == 1 && p.errors[0].1.contains(why), "{} {:?}", b, p.errors);
    }
}

/// A real export from the live-play client (`seen_teams_o.json`): every team reads, draws are the same for any
/// thread count, and the reported builds are the members played.
#[test]
fn the_real_export_reads_and_draws_by_seed() {
    let text = std::fs::read_to_string(FIXTURE).unwrap();
    let p = TeamPool::read(&text).unwrap();
    assert!(p.errors.is_empty(), "{:?}", &p.errors[..p.errors.len().min(3)]);
    assert_eq!(p.teams.len(), 151);
    assert!(p.joints.iter().all(|j| j.is_some()));
    assert_eq!(p.brings.iter().filter(|b| !b.is_empty()).count(), 150);
    assert!(p.ids.iter().all(|x| x.is_some()) && p.sources.iter().all(|s| s.as_deref() == Some("pcsa-ladder")));
    // all enumerated
    assert!(p.joints.iter().all(|j| j.as_ref().unwrap().n_combos <= COMBO_CAP));
    let pool = Arc::new(p);
    let run = |threads: usize| {
        let cfg = EnvConfig { games: 12, seed: 77, max_steps: 400, pickers: [Picker::Observed(None), Picker::Random], ..Default::default() };
        let mut e = BatchEnv::new(pool.clone(), cfg);
        e.set_threads(threads);
        let mut rng = Seeded::new(5);
        let mut legal = Vec::new();
        let mut acts = vec![0u16; e.len()];
        let mut log = Vec::new();
        for _ in 0..400 {
            for g in 0..e.len() {
                let s = e.slot(g);
                log.push((s.team_ids, s.team_builds, s.picks));
                // the reported build is the member played
                for k in 0..2 {
                    let j = pool.joints[s.team_ids[k]].as_ref().unwrap();
                    for m in 0..6 {
                        assert_eq!(s.rosters[k][m], j.alts[m][s.team_builds[k][m] as usize]);
                    }
                }
                e.legal_actions(g, &mut legal);
                acts[g] = legal[rng.below(legal.len() as u32) as usize];
            }
            e.act(&acts).unwrap();
            for r in e.results() {
                if r.done {
                    log.push((r.team_ids, r.team_builds, [None, None]));
                }
            }
        }
        (log, e.games_done)
    };
    let (a, done) = run(1);
    let (b, _) = run(3);
    assert!(done > 10, "{}", done);
    assert_eq!(a, b);
}

#[test]
fn observed_picks_follow_the_brings() {
    let br = |b: &[u8], l: Option<u8>| Bring { battle: None, brought: b.to_vec(), lead: l };
    // three of four battles brought 0 1 2 (led by 0 twice, 1 once), one brought 3 4 5 led by 5
    let brings = vec![br(&[0, 1, 2], Some(0)), br(&[2, 1, 0], Some(1)), br(&[0, 2, 1], Some(0)), br(&[3, 4, 5], Some(5))];
    let n = 40_000;
    let (mut a, mut lead0, mut b) = (0, 0, 0);
    for i in 0..n {
        let mut rng = players::Rng::new(mix(9, i));
        let p = observed_picks(&brings, [3, 4, 5], &mut rng);
        let mut s = p.to_vec();
        s.sort();
        if s == [0, 1, 2] {
            a += 1;
            lead0 += (p[0] == 0) as u64;
        } else {
            assert_eq!(p, [5, 3, 4]);
            b += 1;
        }
    }
    assert!((a as f64 / n as f64 - 0.75).abs() < 0.01 && b > 0, "{} {}", a, b);
    assert!((lead0 as f64 / a as f64 - 2.0 / 3.0).abs() < 0.015, "{}", lead0);
    // fewer than three seen: completed from the fallback in its order; no lead: the fallback's among them
    let short = vec![br(&[5, 0], None)];
    let mut rng = players::Rng::new(1);
    assert_eq!(observed_picks(&short, [2, 0, 3], &mut rng), [2, 5, 0]);
    let mut rng = players::Rng::new(1);
    assert_eq!(observed_picks(&short, [0, 2, 3], &mut rng), [0, 5, 2]);
    // a full three, no lead recorded: the fallback's first pick among the three, else the first brought
    let nolead = vec![br(&[4, 1, 3], None)];
    assert_eq!(observed_picks(&nolead, [3, 0, 1], &mut players::Rng::new(1)), [3, 4, 1]);
    assert_eq!(observed_picks(&nolead, [0, 2, 5], &mut players::Rng::new(1)), [4, 1, 3]);
    // a null lead asks the fallback for that battle, never borrowing another battle's lead of the same three
    let mixed = vec![br(&[0, 1, 2], Some(1)), br(&[2, 1, 0], None)];
    let (mut one, mut two) = (0, 0);
    for i in 0..4000 {
        let p = observed_picks(&mixed, [2, 4, 5], &mut players::Rng::new(mix(11, i)));
        match p[0] {
            1 => one += 1,
            2 => two += 1,
            x => panic!("lead {}", x),
        }
    }
    assert!(one > 1700 && two > 1700, "{} {}", one, two);
    // nothing recorded: the fallback's picks exactly
    assert_eq!(observed_picks(&[], [1, 2, 3], &mut players::Rng::new(1)), [1, 2, 3]);
    assert_eq!(observed_picks(&[br(&[], None)], [1, 2, 3], &mut players::Rng::new(1)), [1, 2, 3]);
}

/// In a BatchEnv: a seat with `Picker::Observed` brings its team as recorded; without brings it picks as its
/// fallback would.
#[test]
fn observed_picker_in_the_environment() {
    let t = shipped();
    let brings = BJ::parse(r#"[{"battle": "x", "brought": [1, 2, 3], "lead": 2}]"#).unwrap();
    let teams: Vec<BJ> = (0..4).map(|i| if i == 0 { team_obj(t[0].clone(), vec![("brings", brings.clone())]) } else { BJ::from(t[i].clone()) }).collect();
    let pool = Arc::new(TeamPool::from_json(&text(teams)).unwrap());
    let mut seen = 0;
    for seed in 0..12 {
        let cfg = EnvConfig { games: 16, seed, pickers: [Picker::Observed(None); 2], ..Default::default() };
        let obs = BatchEnv::new(pool.clone(), cfg);
        let rnd = BatchEnv::new(pool.clone(), EnvConfig { pickers: [Picker::Random; 2], ..cfg });
        let tow = BatchEnv::new(pool.clone(), EnvConfig { pickers: [Picker::Observed(Some("tower")); 2], ..cfg });
        let tow_plain = BatchEnv::new(pool.clone(), EnvConfig { pickers: [Picker::Builtin("tower"); 2], ..cfg });
        for g in 0..16 {
            let (s, r) = (obs.slot(g), rnd.slot(g));
            assert_eq!(s.team_ids, r.team_ids);
            for k in 0..2 {
                if s.team_ids[k] == 0 {
                    assert_eq!(s.picks[k], Some([2, 1, 3]));
                    assert_eq!(tow.slot(g).picks[k], Some([2, 1, 3]));
                    seen += 1;
                } else {
                    assert_eq!(s.picks[k], r.picks[k]);
                    assert_eq!(tow.slot(g).picks[k], tow_plain.slot(g).picks[k]);
                }
            }
        }
    }
    assert!(seen > 20, "{}", seen);
}

/// lookahead's table from the real export: each team once (its builds at their shares), plus per recorded
/// battle `seenweight` x shares for each member brought.
#[test]
fn seenweight_counts_the_brought_members() {
    let text = std::fs::read_to_string(FIXTURE).unwrap();
    let p = TeamPool::read(&text).unwrap();
    let raw = BJ::parse(&text).unwrap();
    let f = DateFilter::default();
    for w in [0.0, 1.0, 5.0] {
        let t = BuildTable::of_pool(&p.teams, &p.dates, &p.sets, &f, w);
        assert!(t.info.scaled);
        // expected per species: the summed weight of its builds, counted independently from the file
        let mut want: std::collections::HashMap<String, f64> = Default::default();
        let mut seen = 0u64;
        for team in raw.as_arr().unwrap() {
            let mut brought = [0u64; 6];
            for b in team.get("brings").and_then(|x| x.as_arr()).map(|x| &x[..]).unwrap_or(&[]) {
                for s in b.get("brought").unwrap().as_arr().unwrap() {
                    brought[s.as_i64().unwrap() as usize] += 1;
                }
            }
            for (m, mem) in team.get("team").unwrap().as_arr().unwrap().iter().enumerate() {
                let sp = cg_engine::sim::data::to_id(mem.get("species").unwrap().as_str().unwrap());
                let extra = w * brought[m] as f64;
                if w > 0.0 {
                    seen += brought[m];
                }
                *want.entry(sp).or_default() += 1.0 + extra;
            }
        }
        assert_eq!(t.info.seen, seen);
        assert_eq!(t.info.n, 151);
        for (sp, total) in &want {
            let id = cg_engine::sim::data::SpeciesId::from_id(sp).unwrap();
            let c = t.get(id);
            let got: f64 = c.iter().map(|x| x.count as f64).sum::<f64>() / SCALE;
            assert!((got - total).abs() <= 0.0005 * c.len() as f64 + 1e-9, "{} w={}: {} vs {}", sp, w, got, total);
        }
    }
    assert_eq!(BuildTable::of_pool(&p.teams, &p.dates, &p.sets, &f, 0.0).info.seen, 0);
    let s1 = BuildTable::of_pool(&p.teams, &p.dates, &p.sets, &f, 1.0).info.seen;
    assert!(s1 > 400, "{}", s1);
    // one member's builds at their shares: the first team's first member, brought once
    let t5 = BuildTable::of_pool(&p.teams[..1], &p.dates[..1], &p.sets[..1], &f, 5.0);
    let m = &p.sets[0].members[0];
    let b = p.sets[0].brought[0] as f64;
    for (spec, share) in m {
        let c = t5.get(spec.species).iter().find(|x| x.spec == *spec).unwrap();
        assert_eq!(c.count, (share * (1.0 + 5.0 * b) * SCALE).round() as u32);
    }
    // a builds file of the same teams counts them once, its brings ignored
    let fb = BuildTable::from_json(&text).unwrap();
    let f0 = BuildTable::of_pool(&p.teams, &p.dates, &p.sets, &f, 0.0);
    assert_eq!(format!("{:?}", fb.by), format!("{:?}", f0.by));
    assert_eq!(fb.info.from, "builds");
}

/// `guessweight` (`sets::Weigh::guess`): a ladder member whose `confirmed` parts name no item counts
/// that factor times, its own count and its sightings; a member whose item a battle showed counts as
/// before, and so does everything with the option not given.
#[test]
fn guessweight_scales_members_whose_item_was_not_shown() {
    use env::sets::Weigh;
    let s = TeamPool::from_json(&shipped_text()).unwrap();
    let f = DateFilter::default();
    let i = (0..s.teams.len())
        .find(|&i| s.sets[i].ladder && (0..6).all(|m| !s.sets[i].members[m].is_empty()) && s.sets[i].item_seen.iter().any(|x| *x) && s.sets[i].item_seen.iter().any(|x| !*x))
        .expect("a ladder team with an item shown and one not shown");
    let table = |g: Option<f64>| BuildTable::of_pool_weighed(&s.teams[i..=i], &s.dates[i..=i], &s.sets[i..=i], &f, 5.0, &Weigh { guess: g, ..Weigh::default() });
    let count = |t: &BuildTable, m: usize| t.get(s.teams[i][m].species).iter().map(|c| c.count as f64).sum::<f64>();
    let (off, one, half, none) = (table(None), table(Some(1.0)), table(Some(0.5)), table(Some(0.0)));
    assert_eq!(format!("{:?}", off.by), format!("{:?}", one.by));
    for m in 0..6 {
        let builds = s.sets[i].members[m].len() as f64;
        if s.sets[i].item_seen[m] {
            assert_eq!(count(&half, m), count(&off, m), "member {}", m);
            assert_eq!(count(&none, m), count(&off, m), "member {}", m);
        } else {
            assert!((count(&half, m) - count(&off, m) / 2.0).abs() <= builds, "member {}: {} for half of {}", m, count(&half, m), count(&off, m));
            assert_eq!(count(&none, m), 0.0, "member {}", m);
        }
    }
    // the option is read, bounded, and makes the table one weighed per battle
    assert_eq!(env::lookahead::Config::parse("lookahead@guessweight=0.5").unwrap().guessweight, Some(0.5));
    assert!(env::lookahead::Config::parse("lookahead").unwrap().guessweight.is_none());
    assert!(env::builtin::unknown_name("lookahead@guessweight=2").contains("guessweight=2"));
}
