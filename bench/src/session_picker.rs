//! Section PICKER: the session's preview answers. For each battle (two sides of six from the team files and the
//! set's sheets, seat by turns) and each picker (`random`, `tower`, `max_damage`): `battle_start` without
//! `picks` and a `preview_request`; the same request again; a restart with the request replayed, without and
//! with `played`; the same battle on a second session of the same seed; `battle_start` with `picks` as played.
//! Every picks reply is checked against the contract: four distinct indices below 6, the leads in roster order
//! and the bench in roster order (given picks as given), `notes` present. A built-in player's picks must equal
//! the environment's (`seat_picks`) on the same preview views and seed.

use crate::session_replay::set_json;
use battle::json::Json;
use cg_engine::sim::MonSpec;
use env::doubles::live::board::{cg_order, TestOfferBoard};
use env::doubles::live::picker::PICKERS;
use env::doubles::live::reply::{check_reply, ReplyKind};
use env::doubles::live::session::{episode_of, LiveConfig, LiveCore, Step};
use env::doubles::replays::read_set_dir;
use env::doubles::seat_picks;
use env::ruleset::{GameType, Ruleset, DEFAULT_DOUBLES};
use env::teams::{mix, TeamPool};
use ingest::follow::is_illusion_user;
use players::doubles::view::DView;
use players::Rng;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// The fewest battles of a whole run, per picker.
pub const MIN_BATTLES: usize = 5_000;

pub struct Args {
    pub teams: Vec<String>,
    pub set: Option<String>,
    pub games: usize,
    pub first: usize,
    pub seed: u64,
    pub threads: usize,
    pub ruleset: Option<String>,
    /// a deliberate break: `a` the leads as chosen (not in roster order), `b` the given picks ignored
    pub brk: Option<String>,
}

type Counts = BTreeMap<String, usize>;

fn add(c: &mut Counts, k: &str, n: usize) {
    *c.entry(k.to_string()).or_default() += n;
}

// must be 0
pub const NOT_FOUR: &str = "picks replies that are not four distinct indices below 6";
pub const LEADS_UNSORTED: &str = "picks replies whose leads are not in roster order";
pub const BENCH_UNSORTED: &str = "picks replies whose bench is not in roster order";
pub const GIVEN_BAD: &str = "given picks not answered as given or without notes.given";
pub const REPLAY_DIFF: &str = "replayed or repeated preview requests answered differently";
pub const SEED_DIFF: &str = "battles whose picks differ on a second session of the same seed and tag";
pub const NO_NOTES: &str = "picks replies with no notes";
pub const BAD_REPLY: &str = "replies not as the contract says, or not a picks reply";
pub const ENV_DIFF: &str = "built-in picks that differ from the environment's on the same views and seed";
pub const START_ERR: &str = "battle_start or preview_request answered with an error";
pub const PANICS: &str = "battles whose play panicked";
pub const CUT_BAD: &str = "battles cut at the header answered with picks or not as a cut reply";
const MUST_BE_0: [&str; 12] = [NOT_FOUR, LEADS_UNSORTED, BENCH_UNSORTED, GIVEN_BAD, REPLAY_DIFF, SEED_DIFF, NO_NOTES, BAD_REPLY, ENV_DIFF, START_ERR, PANICS, CUT_BAD];
// counted
const CUT_SIDES: &str = "draws with an Illusion user (cut at the header: no picks; drawn again), by picker";

fn msg(tag: &str, typ: &str) -> Json {
    let mut m = Json::obj();
    m.set("v", "0.1");
    m.set("battle", tag);
    m.set("type", typ);
    m
}

fn ints(v: &[u8]) -> Json {
    Json::Arr(v.iter().map(|&x| Json::from(x as i64)).collect())
}

fn start(tag: &str, seat: usize, own: &[MonSpec], opp: &[MonSpec], picks: Option<[u8; 4]>) -> Json {
    let mut m = msg(tag, "battle_start");
    m.set("seat", seat as i64);
    m.set("own_team", Json::Arr(own.iter().map(set_json).collect()));
    m.set("opp_preview", Json::Arr(opp.iter().map(|s| Json::from(s.species.id())).collect()));
    if let Some(p) = picks {
        m.set("picks", ints(&p));
    }
    m
}

fn preview(tag: &str, replay: bool, played: Option<[u8; 4]>) -> Json {
    let mut m = msg(tag, "preview_request");
    if replay {
        m.set("replay", true);
    }
    if let Some(p) = played {
        let mut o = Json::obj();
        o.set("picks", ints(&p));
        m.set("played", o);
    }
    m
}

fn reply(s: Step) -> Option<Json> {
    match s {
        Step::Reply(r) => Some(r),
        _ => None,
    }
}

/// Break a: the reply with its two leads swapped, as a picker that keeps the order it chose.
fn leads_as_chosen(r: Option<Json>, brk: &Option<String>) -> Option<Json> {
    let mut r = r?;
    if brk.as_deref() == Some("a") {
        if let Some(mut a) = r.get("picks").and_then(|p| p.as_arr()).cloned().filter(|a| a.len() == 4) {
            a.swap(0, 1);
            r.set("picks", Json::Arr(a));
        }
    }
    Some(r)
}

/// Break b: the reply to given picks answered with the session's own, as if `battle_start.picks` were ignored.
fn given_ignored(r: Option<Json>, own: [u8; 4], brk: &Option<String>) -> Option<Json> {
    let mut r = r?;
    if brk.as_deref() == Some("b") {
        r.set("picks", ints(&own));
        let mut n = r.get("notes").cloned().unwrap_or_else(Json::obj);
        n.set("given", false);
        r.set("notes", n);
    }
    Some(r)
}

/// One picks reply checked against the contract; its four when they can be read. `given`: the picks sent in
/// `battle_start` (answered as given, in their order).
pub fn check_picks(r: Option<&Json>, given: Option<[u8; 4]>, c: &mut Counts) -> Option<[u8; 4]> {
    let Some(r) = r else {
        add(c, BAD_REPLY, 1);
        return None;
    };
    if r.get("error").is_some() {
        add(c, START_ERR, 1);
        return None;
    }
    if !matches!(check_reply(r), Ok(ReplyKind::Picks)) {
        add(c, BAD_REPLY, 1);
    }
    let notes = r.get("notes");
    if notes.is_none() {
        add(c, NO_NOTES, 1);
    }
    let p: Vec<i64> = r.get("picks").and_then(|p| p.as_arr()).map_or_else(Vec::new, |a| a.iter().filter_map(|x| x.as_i64()).collect());
    let four = p.len() == 4 && p.iter().all(|&x| (0..6).contains(&x)) && (0..4).all(|i| !p[..i].contains(&p[i]));
    if !four {
        add(c, NOT_FOUR, 1);
        return None;
    }
    let p = [p[0] as u8, p[1] as u8, p[2] as u8, p[3] as u8];
    let given_note = notes.and_then(|n| n.get("given")).and_then(|g| g.as_bool());
    match given {
        Some(g) => {
            if p != g || given_note != Some(true) {
                add(c, GIVEN_BAD, 1);
            }
        }
        None => {
            if p[0] > p[1] {
                add(c, LEADS_UNSORTED, 1);
            }
            if p[2] > p[3] {
                add(c, BENCH_UNSORTED, 1);
            }
            if given_note == Some(true) {
                add(c, GIVEN_BAD, 1);
            }
        }
    }
    Some(p)
}

/// Four distinct roster indices in a seeded order (picks as a controller sends them, leads in any order).
fn drawn_four(rng: &mut Rng) -> [u8; 4] {
    let mut r: [u8; 6] = [0, 1, 2, 3, 4, 5];
    for k in 0..4 {
        let j = k + rng.below(6 - k);
        r.swap(k, j);
    }
    [r[0], r[1], r[2], r[3]]
}

/// The two sessions of a worker for one picker: the one every check runs on and a second of the same seed.
struct Cores {
    main: LiveCore,
    second: LiveCore,
}

fn cores(ruleset: &str, seed: u64) -> Result<Vec<Cores>, String> {
    let one = |p: &str| -> Result<LiveCore, String> {
        let mut cfg = LiveConfig::new(ruleset);
        cfg.seed = seed;
        cfg.picker = p.into();
        LiveCore::new(cfg, Box::new(TestOfferBoard))
    };
    PICKERS.iter().map(|p| Ok(Cores { main: one(p)?, second: one(p)? })).collect()
}

/// One battle for every picker.
fn battle(args: &Args, i: usize, teams: &[[MonSpec; 6]], cs: &mut [Cores], c: &mut Counts) {
    let mut rng = Rng::new(mix(mix(args.seed, 0x7069_636b), i as u64));
    let seat = i % 2;
    let tag = format!("pk-{}", i);
    // an Illusion user on a roster: the battle is cut at the header and its picks reply holds none; such a
    // draw is checked, counted apart and drawn again
    let mut cuts = 0;
    let (own, opp) = loop {
        let (a, b) = (rng.below(teams.len()), rng.below(teams.len()));
        let (own, opp) = (&teams[a], &teams[b]);
        if !own.iter().chain(opp.iter()).any(|s| is_illusion_user(s.species)) {
            break (own, opp);
        }
        cuts += 1;
        let cut_tag = format!("{}-cut{}", tag, cuts);
        for co in cs.iter_mut() {
            add(c, CUT_SIDES, 1);
            let _ = co.main.handle(&start(&cut_tag, seat, own, opp, None));
            let r = reply(co.main.handle(&preview(&cut_tag, false, None)));
            if !r.as_ref().map_or(false, |r| matches!(check_reply(r), Ok(ReplyKind::Cut)) && r.get("picks").is_none()) {
                add(c, CUT_BAD, 1);
            }
        }
    };
    let given = drawn_four(&mut rng);
    for (k, name) in PICKERS.iter().enumerate() {
        add(c, &format!("battles with picker {}", name), 1);
        let co = &mut cs[k];
        let first = reply(co.main.handle(&start(&tag, seat, own, opp, None))).filter(|r| r.get("error").is_some());
        if first.is_some() {
            add(c, START_ERR, 1);
            continue;
        }
        let r1 = leads_as_chosen(reply(co.main.handle(&preview(&tag, false, None))), &args.brk);
        let Some(p) = check_picks(r1.as_ref(), None, c) else { continue };
        if *name == "random" {
            for (j, &x) in p.iter().enumerate() {
                add(c, &format!("random: index {} as {}", x, if j < 2 { "lead" } else { "bench" }), 1);
            }
        } else {
            let views = [DView::preview(0, own_or(seat == 0, own, opp), own_or(seat == 0, opp, own)), DView::preview(1, own_or(seat == 1, own, opp), own_or(seat == 1, opp, own))];
            let names = [*name, *name];
            let e = seat_picks(names, &views, episode_of(args.seed, &tag))[seat];
            if cg_order(e) != p {
                add(c, ENV_DIFF, 1);
            }
        }
        // the same request again
        let r2 = leads_as_chosen(reply(co.main.handle(&preview(&tag, false, None))), &args.brk);
        if check_picks(r2.as_ref(), None, c) != Some(p) {
            add(c, REPLAY_DIFF, 1);
        }
        // a restart: replayed without played, then with played
        let _ = co.main.handle(&start(&tag, seat, own, opp, None));
        let r3 = leads_as_chosen(reply(co.main.handle(&preview(&tag, true, None))), &args.brk);
        if check_picks(r3.as_ref(), None, c) != Some(p) {
            add(c, REPLAY_DIFF, 1);
        }
        let _ = co.main.handle(&start(&tag, seat, own, opp, None));
        let r4 = reply(co.main.handle(&preview(&tag, true, Some(p))));
        if check_picks(r4.as_ref(), Some(p), c) != Some(p) {
            add(c, REPLAY_DIFF, 1);
        }
        // a second session of the same seed
        let _ = co.second.handle(&start(&tag, seat, own, opp, None));
        let r5 = leads_as_chosen(reply(co.second.handle(&preview(&tag, false, None))), &args.brk);
        if check_picks(r5.as_ref(), None, c) != Some(p) {
            add(c, SEED_DIFF, 1);
        }
        // picks given as played
        let s = reply(co.main.handle(&start(&tag, seat, own, opp, Some(given))));
        if s.as_ref().map_or(false, |r| r.get("error").is_some()) {
            add(c, START_ERR, 1);
            continue;
        }
        let r6 = given_ignored(reply(co.main.handle(&preview(&tag, false, None))), p, &args.brk);
        check_picks(r6.as_ref(), Some(given), c);
        add(c, &format!("given picks with the leads against roster order ({})", name), (given[0] > given[1]) as usize);
    }
}

fn own_or<'a>(yes: bool, a: &'a [MonSpec; 6], b: &'a [MonSpec; 6]) -> &'a [MonSpec; 6] {
    if yes {
        a
    } else {
        b
    }
}

/// The teams of the team files and the set, as the ruleset accepts them; the counts left out by source.
fn load(args: &Args, rs: &Arc<Ruleset>) -> Result<(Vec<[MonSpec; 6]>, Vec<(String, usize, usize)>), String> {
    let mut out = Vec::new();
    let mut by = Vec::new();
    for f in &args.teams {
        let name = Path::new(f).file_name().map_or(String::new(), |n| n.to_string_lossy().to_string());
        let text = std::fs::read_to_string(f).map_err(|_| format!("cannot read the team file {}", name))?;
        let p = TeamPool::read_under(&text, Some(rs.clone())).map_err(|e| format!("{}: {}", name, e))?;
        by.push((name, p.teams.len(), p.file_count - p.teams.len()));
        out.extend(p.teams.iter().copied());
    }
    if let Some(dir) = &args.set {
        let set = read_set_dir(Path::new(dir)).map_err(|e| format!("the set cannot be read: {}", e.split(':').next().unwrap_or("")))?;
        let p = TeamPool::read_under(&set.teams_json, Some(rs.clone())).map_err(|e| format!("the set's teams: {}", e))?;
        by.push(("<set>".into(), p.teams.len(), p.file_count - p.teams.len()));
        out.extend(p.teams.iter().copied());
    }
    Ok((out, by))
}

/// The section; returns the exit code.
pub fn run(args: &Args, t0: Instant, seconds: f64) -> i32 {
    if args.teams.is_empty() && args.set.is_none() {
        eprintln!("doubles_session_check: --section picker needs --teams or --set");
        return 2;
    }
    let rs_name = match (&args.ruleset, &args.set) {
        (Some(r), _) => r.clone(),
        (None, Some(dir)) => match read_set_dir(Path::new(dir)).ok().and_then(|s| s.ruleset) {
            Some(r) => r,
            None => {
                eprintln!("doubles_session_check: the set names no ruleset");
                return 2;
            }
        },
        (None, None) => DEFAULT_DOUBLES.to_string(),
    };
    let rs = match Ruleset::load(&rs_name).and_then(|r| r.require(GameType::Doubles).map(|_| r)) {
        Ok(r) => Arc::new(r),
        Err(e) => {
            eprintln!("doubles_session_check: the ruleset: {}", e);
            return 2;
        }
    };
    let (teams, by) = match load(args, &rs) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("doubles_session_check: {}", e);
            return 2;
        }
    };
    if teams.len() < 2 {
        eprintln!("doubles_session_check: fewer than two teams the ruleset accepts");
        return 2;
    }
    let (from, end) = (args.first, args.first + args.games);
    let next = AtomicUsize::new(from);
    let stopped = AtomicBool::new(false);
    let total: Mutex<Counts> = Mutex::new(Counts::new());
    let done: Mutex<Vec<usize>> = Mutex::new(Vec::new());
    let failed: Mutex<Option<String>> = Mutex::new(None);
    std::thread::scope(|s| {
        for _ in 0..args.threads.max(1) {
            s.spawn(|| {
                let mut cs = match cores(&rs_name, args.seed) {
                    Ok(x) => x,
                    Err(e) => {
                        *failed.lock().unwrap() = Some(e);
                        return;
                    }
                };
                let (mut mine, mut fin) = (Counts::new(), Vec::new());
                loop {
                    if t0.elapsed().as_secs_f64() >= seconds {
                        stopped.store(true, Ordering::Relaxed);
                        break;
                    }
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    if k >= end {
                        break;
                    }
                    let mut one = Counts::new();
                    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| battle(args, k, &teams, &mut cs, &mut one))).is_err() {
                        one = Counts::new();
                        add(&mut one, PANICS, 1);
                        cs = match cores(&rs_name, args.seed) {
                            Ok(x) => x,
                            Err(_) => break,
                        };
                    }
                    for (key, v) in one {
                        *mine.entry(key).or_default() += v;
                    }
                    fin.push(k);
                }
                let mut t = total.lock().unwrap();
                for (key, v) in mine {
                    *t.entry(key).or_default() += v;
                }
                done.lock().unwrap().extend(fin);
            });
        }
    });
    if let Some(e) = failed.into_inner().unwrap() {
        eprintln!("doubles_session_check: a session could not be made: {}", e);
        return 2;
    }
    let mut d = done.into_inner().unwrap();
    d.sort_unstable();
    let in_row = d.iter().enumerate().take_while(|(i, k)| **k == from + i).count();
    let c = total.into_inner().unwrap();
    let get = |k: &str| c.get(k).copied().unwrap_or(0);
    let which = match (&args.ruleset, &args.set) {
        (Some(_), _) => "the one given",
        (None, Some(_)) => "the set's",
        (None, None) => "the default doubles one",
    };
    println!("doubles_session_check section picker, ruleset {}, battles {}..{}, seed {}, threads {}", which, from, end, args.seed, args.threads);
    if let Some(b) = &args.brk {
        println!("  deliberate break {}: must fail", b);
    }
    for (name, kept, left) in &by {
        println!("  teams from {}: {} kept, {} the ruleset does not accept (not drawn)", name, kept, left);
    }
    println!("counted:");
    for name in PICKERS {
        let n = get(&format!("battles with picker {}", name));
        println!("  battles with picker {}: {} (minimum {} for a whole run)", name, n, MIN_BATTLES);
        println!("  given picks with the leads against roster order ({}): {}", name, get(&format!("given picks with the leads against roster order ({})", name)));
    }
    let rn = get("battles with picker random").max(1) as f64;
    let mut never = 0;
    for x in 0..6 {
        let (l, b) = (get(&format!("random: index {} as lead", x)), get(&format!("random: index {} as bench", x)));
        never += (l == 0) as usize + (b == 0) as usize;
        println!("  random: index {} as lead {:.3}, as bench {:.3}", x, l as f64 / rn, b as f64 / rn);
    }
    println!("  random: indices never a lead or never on the bench: {}", never);
    println!("  {}: {}", CUT_SIDES, get(CUT_SIDES));
    println!("  our side mirrored in the picks answered (leads against roster order): {}", get(LEADS_UNSORTED));
    println!("must be 0:");
    let mut fails: Vec<String> = Vec::new();
    for k in MUST_BE_0 {
        println!("  {}: {}", k, get(k));
        if get(k) > 0 {
            fails.push(k.to_string());
        }
    }
    let whole = from == 0 && end - from >= MIN_BATTLES;
    if whole {
        for name in PICKERS {
            if get(&format!("battles with picker {}", name)) < MIN_BATTLES {
                fails.push(format!("battles with picker {} below {}", name, MIN_BATTLES));
            }
        }
        if never > 0 {
            fails.push("a random index never a lead or never on the bench".into());
        }
    }
    println!("time {:.2} s", t0.elapsed().as_secs_f64());
    if stopped.load(Ordering::Relaxed) || in_row < end - from {
        println!("STOPPED after {} battles, next battle index {}: not a pass", in_row, from + in_row);
        return 2;
    }
    if fails.is_empty() {
        println!("PASS");
        0
    } else {
        println!("FAIL: {}", fails.join(", "));
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picks_reply(p: &[i64], given: Option<bool>, notes: bool) -> Json {
        let mut r = Json::obj();
        r.set("picks", Json::Arr(p.iter().map(|&x| Json::from(x)).collect()));
        if notes {
            let mut n = Json::obj();
            n.set("kind", "preview");
            if let Some(g) = given {
                n.set("given", g);
            }
            n.set("player", "random");
            n.set("anomalies", 0i64);
            n.set("corrections", 0i64);
            r.set("notes", n);
        }
        r
    }

    #[test]
    fn leads_as_chosen_are_counted() {
        let mut c = Counts::new();
        check_picks(Some(&picks_reply(&[4, 1, 0, 2], Some(false), true)), None, &mut c);
        assert_eq!(c.get(LEADS_UNSORTED), Some(&1));
        assert_eq!(c.get(BENCH_UNSORTED), None);
        check_picks(Some(&picks_reply(&[1, 4, 2, 0], Some(false), true)), None, &mut c);
        assert_eq!(c.get(BENCH_UNSORTED), Some(&1));
    }

    #[test]
    fn given_picks_ignored_are_counted() {
        let mut c = Counts::new();
        // the picker's own answer where the picks were given
        check_picks(Some(&picks_reply(&[1, 4, 0, 2], Some(false), true)), Some([4, 1, 2, 0]), &mut c);
        assert_eq!(c.get(GIVEN_BAD), Some(&1));
        let mut c = Counts::new();
        check_picks(Some(&picks_reply(&[4, 1, 2, 0], Some(true), true)), Some([4, 1, 2, 0]), &mut c);
        assert!(c.is_empty(), "{:?}", c);
    }

    #[test]
    fn bad_fours_and_missing_notes_are_counted() {
        let mut c = Counts::new();
        check_picks(Some(&picks_reply(&[1, 1, 0, 2], Some(false), true)), None, &mut c);
        check_picks(Some(&picks_reply(&[1, 6, 0, 2], Some(false), true)), None, &mut c);
        check_picks(Some(&picks_reply(&[1, 2, 0], Some(false), true)), None, &mut c);
        assert_eq!(c.get(NOT_FOUR), Some(&3));
        let mut c = Counts::new();
        check_picks(Some(&picks_reply(&[1, 2, 0, 3], None, false)), None, &mut c);
        assert_eq!(c.get(NO_NOTES), Some(&1));
    }

    #[test]
    fn a_session_answers_every_built_in_picker_in_roster_order() {
        let teams: Vec<[MonSpec; 6]> = {
            let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/rig/data/doubles/teams.json");
            let rs = Arc::new(Ruleset::load(DEFAULT_DOUBLES).unwrap());
            let text = std::fs::read_to_string(path).unwrap();
            TeamPool::read_under(&text, Some(rs)).unwrap().teams.into_iter().take(6).collect()
        };
        let mut cs = cores(DEFAULT_DOUBLES, 3).unwrap();
        let args = Args { teams: vec![], set: None, games: 8, first: 0, seed: 3, threads: 1, ruleset: None, brk: None };
        let mut c = Counts::new();
        for i in 0..8 {
            battle(&args, i, &teams, &mut cs, &mut c);
        }
        for k in MUST_BE_0 {
            assert_eq!(c.get(k), None, "{}: {:?}", k, c);
        }
        assert_eq!(c.get("battles with picker tower"), Some(&8));
    }
}
