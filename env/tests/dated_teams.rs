//! Dated teams and builds, and a filter to the most recent (pcsa request N, 5 Dec 2026): a team in a teams
//! file may be an object `{"date", "source", "id", "team"}`, a set of a builds file may carry `dates` or
//! `first`/`last`; `recent=N` and `since=YYYY-MM-DD` keep the most recent. Without a filter every pool and
//! file reads as before.

use cg_engine::sim::data::*;
use env::builtin::by_name;
use env::ruleset::Ruleset;
use env::sets::BuildTable;
use env::teams::{check_date, DateFilter, DateInfo, Json, TeamPool};

fn shipped_text() -> String {
    std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../python/champions_gym/data/teams.json")).unwrap()
}

/// The shipped file's teams, one JSON list each (the file has one team per line).
fn team_lines() -> Vec<String> {
    shipped_text().lines().filter(|l| l.starts_with("[{")).map(|l| l.trim_end_matches(',').to_string()).collect()
}

fn dated(team: &str, date: &str, id: &str) -> String {
    format!(r#"{{"date": "{}", "source": "pcsa-ladder", "id": "{}", "team": {}}}"#, date, id, team)
}

fn sp(x: &str) -> SpeciesId {
    SpeciesId::from_id(x).unwrap()
}

/// Both team formats read alike: the same sets, the same build table, the same ruleset check.
#[test]
fn a_team_object_reads_as_its_list() {
    let t = team_lines();
    let plain = format!("[{}]", t[..20].join(","));
    let objects = format!("[{}]", t[..20].iter().enumerate().map(|(i, x)| dated(x, &format!("2026-12-{:02}", 1 + i % 5), &format!("b{}", i))).collect::<Vec<_>>().join(","));
    let mixed = format!("[{}]", t[..20].iter().enumerate().map(|(i, x)| if i % 2 == 0 { x.clone() } else { dated(x, "2026-12-05T01:34:08", "x") }).collect::<Vec<_>>().join(","));
    let a = TeamPool::read(&plain).unwrap();
    for text in [&objects, &mixed] {
        let b = TeamPool::read(text).unwrap();
        assert_eq!(a.teams, b.teams);
        assert_eq!(a.file_index, b.file_index);
        assert!(b.errors.is_empty(), "{:?}", b.errors);
        let ta = BuildTable::from_json(&plain).unwrap();
        let tb = BuildTable::from_json(text).unwrap();
        assert_eq!(format!("{:?}", ta.by), format!("{:?}", tb.by));
    }
    assert!(a.dates.iter().all(|d| d.is_none()));
    let b = TeamPool::read(&objects).unwrap();
    assert_eq!(b.dates[0].as_deref(), Some("2026-12-01"));
    let m = TeamPool::read(&mixed).unwrap();
    assert_eq!(m.dates[0], None);
    assert_eq!(m.dates[1].as_deref(), Some("2026-12-05T01:34:08"));
    assert_eq!(m.date_info(), DateInfo { dated: 10, undated: 10, first: Some("2026-12-05T01:34:08".into()), last: Some("2026-12-05T01:34:08".into()) });
    // the ruleset checks a team object as its sets
    let r = Ruleset::load("regmd-singles").unwrap();
    let ja = Json::parse(&plain).unwrap();
    let jb = Json::parse(&objects).unwrap();
    for (x, y) in ja.as_arr().unwrap().iter().zip(jb.as_arr().unwrap()) {
        assert_eq!(r.check_team(x), r.check_team(y));
    }
    let r = std::sync::Arc::new(r);
    let ra = TeamPool::read_under(&plain, Some(r.clone())).unwrap();
    let rb = TeamPool::read_under(&objects, Some(r)).unwrap();
    assert_eq!((ra.teams, ra.errors), (rb.teams, rb.errors));
}

/// A bad date or a team object without six sets is a team not accepted, with the reason.
#[test]
fn bad_team_objects_are_refused_with_a_reason() {
    let t = team_lines();
    let text = format!("[{},{},{},{}]", dated(&t[0], "2026-13-01", "a"), dated(&t[1], "05/12/2026", "b"), r#"{"date": "2026-12-05", "teem": []}"#, t[2]);
    let p = TeamPool::read(&text).unwrap();
    assert_eq!(p.file_index, vec![3]);
    assert!(p.errors[0].1.contains("ISO date"), "{:?}", p.errors);
    assert!(p.errors[1].1.contains("ISO date"), "{:?}", p.errors);
    assert!(p.errors[2].1.contains("not a list of sets"), "{:?}", p.errors);
    for good in ["2026-12-05", "2026-12-05T01:34", "2026-12-05 01:34:08", "2026-12-05T01:34:08.5Z", "2024-02-29T23:59:59+01:00"] {
        assert!(check_date(good).is_ok(), "{}", good);
    }
    for bad in ["2026-12-5", "2026-02-30", "2025-02-29", "2026-12-05T25:00", "2026-12-05Tnoon", "20261205"] {
        assert!(check_date(bad).is_err(), "{}", bad);
    }
    assert_eq!(check_date("2026-12-05 01:34").unwrap(), "2026-12-05T01:34");
}

/// `recent` keeps the N latest (ties in file order, undated last); `since` those on or after a day.
#[test]
fn the_filter_orders_by_date() {
    let d = |x: &str| if x.is_empty() { None } else { Some(x.to_string()) };
    let dates: Vec<Option<String>> = ["2026-12-01", "", "2026-12-03", "2026-12-03T10:00", "2026-12-02", "", "2026-12-03"].iter().map(|x| d(x)).collect();
    let f = |r: Option<usize>, s: Option<&str>| DateFilter::new(r, s).unwrap().select(&dates);
    assert_eq!(f(None, None), (0..7).collect::<Vec<_>>());
    // latest: 3 (a time on the 3rd), then 2 and 6 (the 3rd, file order), then 4, 0, then the undated 1, 5
    assert_eq!(f(Some(1), None), vec![3]);
    assert_eq!(f(Some(2), None), vec![2, 3]);
    assert_eq!(f(Some(3), None), vec![2, 3, 6]);
    assert_eq!(f(Some(5), None), vec![0, 2, 3, 4, 6]);
    assert_eq!(f(Some(6), None), vec![0, 1, 2, 3, 4, 6]);
    assert_eq!(f(Some(100), None), (0..7).collect::<Vec<_>>());
    assert_eq!(f(None, Some("2026-12-03")), vec![2, 3, 6]);
    assert_eq!(f(None, Some("2026-12-02")), vec![2, 3, 4, 6]);
    assert_eq!(f(Some(2), Some("2026-12-02")), vec![2, 3]);
    assert_eq!(f(None, Some("2027-01-01")), Vec::<usize>::new());
    assert!(DateFilter::new(Some(0), None).is_err());
    assert!(DateFilter::new(None, Some("2026-12-05T01:00")).is_err());
    assert_eq!(DateFilter::new(Some(500), Some("2026-12-01")).unwrap().describe(), "recent=500,since=2026-12-01");
}

/// A pool filtered keeps file order, file indices and the teams' dates; the rest are counted.
#[test]
fn a_pool_keeps_the_most_recent_teams() {
    let t = team_lines();
    let text = format!(
        "[{}]",
        [t[0].clone(), dated(&t[1], "2026-12-04", "a"), dated(&t[2], "2026-12-01", "b"), t[3].clone(), dated(&t[4], "2026-12-05", "c"), dated(&t[5], "2026-12-04", "d")].join(",")
    );
    let all = TeamPool::read(&text).unwrap();
    let mut p = TeamPool::read(&text).unwrap();
    p.filter(&DateFilter::new(Some(3), None).unwrap());
    assert_eq!(p.file_index, vec![1, 4, 5]);
    assert_eq!(p.teams, vec![all.teams[1], all.teams[4], all.teams[5]]);
    assert_eq!(p.dates, vec![Some("2026-12-04".into()), Some("2026-12-05".into()), Some("2026-12-04".into())]);
    assert_eq!(p.filtered, 3);
    let mut q = TeamPool::read(&text).unwrap();
    q.filter(&DateFilter::new(None, Some("2026-12-02")).unwrap());
    assert_eq!(q.file_index, vec![1, 4, 5]);
    let mut r = TeamPool::read(&text).unwrap();
    r.filter(&DateFilter::new(Some(5), None).unwrap());
    assert_eq!(r.file_index, vec![0, 1, 2, 4, 5], "undated last: the first undated in file order is kept");
    // no filter: as read
    let mut n = TeamPool::read(&text).unwrap();
    n.filter(&DateFilter::default());
    assert_eq!((n.teams, n.file_index, n.filtered), (all.teams.clone(), all.file_index.clone(), 0));
    // a pool's build table over the most recent teams
    let tb = BuildTable::of_dated(&all.teams, &all.dates, &DateFilter::new(Some(3), None).unwrap());
    let want = BuildTable::of(&[all.teams[1], all.teams[4], all.teams[5]]);
    assert_eq!(format!("{:?}", tb.by), format!("{:?}", want.by));
    assert_eq!((tb.info.n, tb.info.dated, tb.info.first.as_deref(), tb.info.last.as_deref()), (3, 3, Some("2026-12-04"), Some("2026-12-05")));
}

/// The shipped pool (0.9.0.dev21): its 869 undated teams (plain lists, as before), then 990 dated pcsa-ladder
/// teams in pcsa's O format (members with build alternatives, `brings`; dated 4 to 14
/// Dec 2026, not in date order), then 26 dated op.gg teams (`weight` 3) of 2 to 7 Dec, latest first: 1016
/// dated, 62 of 14 Dec, 141 of 13 Dec, 124 of 12 Dec, 97 of 11 Dec, 41 of 10 Dec, 87 of 9 Dec, 54 of 8 Dec, 98
/// of 7 Dec, 145 of 6 Dec, 110 of 5 Dec, 55 of 4 Dec, one each of 3 and 2 Dec. Without a filter its plain
/// table (`default_builds`: a team's likeliest builds, no weights or sightings) is that of its teams;
/// `recent=1016` and `since=2026-12-02` keep exactly the dated teams; undated teams come last, in file order.
/// (0.9.0.dev20's pool (1,550 teams): 869, 655 ladder teams of 4-11 Dec and the 26 op.gg teams, 681 dated;
/// 0.9.0.dev17's pool (1,385 teams): 869, 490 ladder teams of 4-9 Dec and the 26 op.gg teams, 516 dated;
/// 0.9.0.dev15's: 874, 352 ladder teams of 4-7 Dec and the 26 op.gg teams, 378 dated; 0.9.0.dev13's: 874 and
/// 153 plain ladder teams of 4-5 Dec.)
#[test]
fn the_shipped_pool_mixes_undated_and_dated_teams() {
    let p = TeamPool::from_json(&shipped_text()).unwrap();
    assert_eq!((p.teams.len(), p.file_count), (1885, 1885));
    assert!(p.dates[..869].iter().all(|d| d.is_none()) && p.dates[869..].iter().all(|d| d.is_some()));
    let days = |r: std::ops::Range<usize>| p.dates[r].iter().map(|d| d.clone().unwrap()).collect::<std::collections::BTreeSet<String>>();
    let one = |d: &str| [format!("2026-12-{}", d)].into();
    assert_eq!(days(869..901), one("04"));
    assert_eq!(days(901..902), one("09"));
    assert_eq!(days(932..1027), one("05"));
    assert_eq!(days(1093..1132), one("06"));
    assert_eq!(days(1198..1260), one("07"));
    assert_eq!(days(1298..1304), one("08"));
    assert_eq!(days(1338..1404), one("09"));
    assert_eq!(days(869..1859), ["04", "05", "06", "07", "08", "09", "10", "11", "12", "13", "14"].iter().map(|d| format!("2026-12-{}", d)).collect());
    assert_eq!(days(1859..1872), one("07"));
    assert_eq!(days(1859..1885), ["02", "03", "04", "05", "06", "07"].iter().map(|d| format!("2026-12-{}", d)).collect());
    assert!(p.sources[..869].iter().all(|s| s.is_none()));
    assert!(p.sources[869..1859].iter().all(|s| s.as_deref() == Some("pcsa-ladder")) && p.sources[1859..].iter().all(|s| s.as_deref() == Some("opgg")));
    let w: Vec<Option<f64>> = p.sets.iter().map(|s| s.weight).collect();
    assert!(w[..1859].iter().all(|x| x.is_none()) && w[1859..].iter().all(|x| *x == Some(3.0)));
    // the ladder teams: alternatives and brings (987 with at least one battle, 1041 battles in all; 652 and 673 on
    // 0.9.0.dev20's pool, 487 and 500 on 0.9.0.dev17's); the rest plain
    assert!(p.sets[..869].iter().all(|s| s.is_plain()) && p.sets[869..1859].iter().all(|s| s.ladder && !s.is_plain()));
    assert_eq!((p.sets[869..1859].iter().filter(|s| s.battles > 0).count(), p.sets.iter().map(|s| s.battles).sum::<u32>()), (987, 1041));
    assert!(p.sets[1859..].iter().all(|s| !s.ladder && s.battles == 0 && s.members.iter().all(|m| m.is_empty())));
    assert_eq!(team_lines().len(), 869, "the undated teams, one plain list per line");
    let t = env::sets::default_builds();
    assert_eq!(format!("{:?}", t.by), format!("{:?}", BuildTable::of(&p.teams).by));
    assert_eq!((t.info.from, t.info.n, t.info.dated), ("shipped", 1885, 1016));
    assert_eq!((t.info.first.as_deref(), t.info.last.as_deref()), (Some("2026-12-02"), Some("2026-12-14")));
    for f in [DateFilter::new(Some(1016), None).unwrap(), DateFilter::new(None, Some("2026-12-02")).unwrap(), DateFilter::new(Some(1100), Some("2026-12-01")).unwrap()] {
        let r = env::sets::default_builds_filtered(&f);
        assert_eq!(format!("{:?}", r.by), format!("{:?}", BuildTable::of(&p.teams[869..]).by), "{}", f.describe());
        assert_eq!((r.info.n, r.info.dated), (1016, 1016));
    }
    // the latest first: the 62 of 14 Dec and the 141 of 13 Dec, in file order, then 12 Dec's and the rest (on
    // 0.9.0.dev20's pool: recent=124, the 82 of 11 Dec and the 42 of 10 Dec, [1161, 1197, 1297, 1337] and
    // 1404..1524; on 0.9.0.dev17's: recent=100, the 43 of 9 Dec and the 57 of 8 Dec, [901] and 1260..1359)
    let r = env::sets::default_builds_filtered(&DateFilter::new(Some(203), None).unwrap());
    let kept: Vec<_> = [1079, 1332, 1416, 1465, 1485, 1487, 1518, 1526, 1546, 1583, 1612, 1661].iter().map(|&i| p.teams[i]).chain(p.teams[1668..1859].iter().copied()).collect();
    assert_eq!(format!("{:?}", r.by), format!("{:?}", BuildTable::of(&kept).by));
    assert_eq!((r.info.n, r.info.dated, r.info.first.as_deref()), (203, 203, Some("2026-12-13")));
    let r = env::sets::default_builds_filtered(&DateFilter::new(Some(1018), None).unwrap());
    let kept: Vec<_> = p.teams[..2].iter().chain(&p.teams[869..]).copied().collect();
    assert_eq!(format!("{:?}", r.by), format!("{:?}", BuildTable::of(&kept).by));
    assert_eq!((r.info.n, r.info.dated), (1018, 1016));
}

fn garchomp(item: &str, extra: &str) -> String {
    format!(r#"{{"item":"{}","ability":"Rough Skin","moves":["Earthquake","Dragon Claw","Stone Edge","Fire Fang"],"nature":"Jolly","evs":{{"atk":32,"spe":32,"hp":2}}{}}}"#, item, extra)
}

fn counts(t: &BuildTable, s: &str) -> Vec<(&'static str, u32)> {
    let mut v: Vec<(&'static str, u32)> = t.get(sp(s)).iter().map(|c| (c.spec.item.id(), c.count)).collect();
    v.sort();
    v
}

/// A builds file's sets with dates: `dates` give the count (or spread a given one), `first`/`last` spread a
/// count over the days; filters keep the most recent sightings over the whole file.
#[test]
fn builds_file_sightings_and_filters() {
    let text = format!(
        r#"{{"Garchomp": [{}, {}, {}, {}], "Glimmora": [{}]}}"#,
        garchomp("Choice Scarf", r#","dates":["2026-12-01","2026-12-03","2026-12-05"]"#),
        garchomp("Life Orb", r#","count":10,"dates":["2026-12-04","2026-12-05"]"#),
        garchomp("Focus Sash", r#","count":4,"first":"2026-11-01","last":"2026-11-04""#),
        garchomp("Rocky Helmet", r#","count":7"#),
        r#"{"item":"Focus Sash","ability":"Toxic Debris","moves":["Power Gem"],"nature":"Timid","dates":["2026-12-02"]}"#,
    );
    let t = BuildTable::from_json(&text).unwrap();
    assert_eq!(counts(&t, "garchomp"), vec![("choicescarf", 3), ("focussash", 4), ("lifeorb", 10), ("rockyhelmet", 7)]);
    assert_eq!(counts(&t, "glimmora"), vec![("focussash", 1)]);
    // sightings: 3 + 2 + 4 + 7 undated + 1
    assert_eq!((t.info.sightings, t.info.n, t.info.dated, t.info.first.as_deref(), t.info.last.as_deref()), (true, 17, 10, Some("2026-11-01"), Some("2026-12-05")));
    let f = |r: Option<usize>, s: Option<&str>| BuildTable::from_json_filtered(&text, &DateFilter::new(r, s).unwrap()).unwrap();
    // the 3 latest: the 5th (Scarf, Life Orb: file order), then the 4th (Life Orb)
    let r3 = f(Some(3), None);
    assert_eq!(counts(&r3, "garchomp"), vec![("choicescarf", 1), ("lifeorb", 10)]);
    assert!(counts(&r3, "glimmora").is_empty());
    assert_eq!((r3.info.n, r3.info.first.as_deref()), (3, Some("2026-12-04")));
    // one Life Orb sighting of two weighs half its count
    let r2 = f(Some(2), None);
    assert_eq!(counts(&r2, "garchomp"), vec![("choicescarf", 1), ("lifeorb", 5)]);
    // since the 3rd: Scarf twice, Life Orb both
    assert_eq!(counts(&f(None, Some("2026-12-03")), "garchomp"), vec![("choicescarf", 2), ("lifeorb", 10)]);
    // first/last: one sighting a day from the 1st to the 4th of November
    assert_eq!(counts(&f(None, Some("2026-11-03")), "garchomp"), vec![("choicescarf", 3), ("focussash", 2), ("lifeorb", 10)]);
    // undated sightings come last
    let all_dated = f(Some(10), None);
    assert!(counts(&all_dated, "garchomp").iter().all(|x| x.0 != "rockyhelmet"));
    assert_eq!(counts(&f(Some(12), None), "garchomp"), vec![("choicescarf", 3), ("focussash", 4), ("lifeorb", 10), ("rockyhelmet", 2)]);
    // no filter: as written, and a file without dates reads as before
    assert_eq!(format!("{:?}", f(None, None).by), format!("{:?}", t.by));
    let plain = format!(r#"{{"Garchomp": [{}, {}]}}"#, garchomp("Choice Scarf", r#","count":5"#), garchomp("Life Orb", ""));
    assert_eq!(counts(&BuildTable::from_json(&plain).unwrap(), "garchomp"), vec![("choicescarf", 5), ("lifeorb", 1)]);
    // bad dates are refused
    for bad in [r#","dates":[]"#, r#","dates":["2026-12-32"]"#, r#","first":"2026-12-02","last":"2026-12-01""#, r#","first":"2026-12-02""#, r#","dates":["2026-12-01"],"first":"2026-12-01","last":"2026-12-02""#] {
        let e = BuildTable::from_json(&format!(r#"{{"Garchomp": [{}]}}"#, garchomp("Choice Scarf", bad))).unwrap_err();
        assert!(e.contains("Garchomp set 0"), "{}: {}", bad, e);
    }
}

/// pcsa's file: large counts (live sightings counted five times) read as written; `first`/`last` with a
/// large count over a long span spreads without listing each sighting.
#[test]
fn large_counts_read_as_written() {
    let text = format!(r#"{{"Garchomp": [{}, {}]}}"#, garchomp("Choice Scarf", r#","count":4000000000"#), garchomp("Life Orb", r#","count":3000000000,"first":"2000-01-01","last":"2026-12-05""#));
    let t = BuildTable::from_json(&text).unwrap();
    assert_eq!(counts(&t, "garchomp"), vec![("choicescarf", 4_000_000_000), ("lifeorb", 3_000_000_000)]);
    let s = BuildTable::from_json_filtered(&text, &DateFilter::new(None, Some("2026-01-01")).unwrap()).unwrap();
    let lo = counts(&s, "garchomp")[0].1 as f64;
    // about 339 of 9836 days
    assert!((lo / 3e9 - 339.0 / 9836.0).abs() < 1e-3, "{}", lo);
}

/// `lookahead@recent=N` and `since=`: on the shipped pool, the pool in use and a builds file; a builds file
/// the filter empties is refused; the search notes name the table.
#[test]
fn lookahead_takes_the_filter() {
    use env::lookahead::Config;
    let c = Config::parse("lookahead@recent=500,since=2026-12-01").unwrap();
    assert_eq!(c.filter, DateFilter::new(Some(500), Some("2026-12-01")).unwrap());
    assert!(env::builtin::unknown_name("lookahead@recent=0").contains("recent"));
    assert!(env::builtin::unknown_name("lookahead@since=yesterday").contains("YYYY-MM-DD"));
    let dir = std::env::temp_dir().join(format!("cg-dated-builds-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("b.json");
    std::fs::write(&path, format!(r#"{{"Garchomp": [{}, {}]}}"#, garchomp("Choice Scarf", r#","dates":["2026-12-04"]"#), garchomp("Life Orb", r#","count":5"#))).unwrap();
    let p = path.to_str().unwrap().replace('\\', "/");
    assert!(by_name(&format!("lookahead@builds={},recent=1", p)).is_some());
    assert!(by_name(&format!("lookahead@since=2026-12-01,builds={}", p)).is_some());
    let e = env::builtin::unknown_name(&format!("lookahead@builds={},since=2026-12-05", p));
    assert!(e.contains("no build left after since=2026-12-05"), "{}", e);
    let t = env::sets::builds_file_filtered(&p, &DateFilter::new(Some(1), None).unwrap()).unwrap();
    assert_eq!(counts(&t, "garchomp"), vec![("choicescarf", 1)]);
    let _ = std::fs::remove_dir_all(&dir);
}
