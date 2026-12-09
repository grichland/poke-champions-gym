//! The `reader` section of `doubles_session_check`: games read line by line through the online reader as each
//! seat, with a request at every point the offline reader gives, compared with the offline reading by the
//! reader crate's own check (`ingest::gates::online`).
//!
//! `--source set`: the games of a clean set (`--set DIR`, games `--first-game` to `--first-game + --games`), our
//! four and theirs as played by the offline picks rule, the true sheets of the set. `--strip-colour` takes the
//! colour letter off every HP of 20 and 50 percent first, and also reads each game whole with and without the
//! letters: the records may differ only in the letter. `--marker` feeds a marker text in a forfeit message and
//! in a line the reader cannot place: no stop, record or count may hold it. A failing unit of the set is
//! printed as (source, game index, seat, kind), never with a line's text.
//!
//! `--source engine`: engine games on the team files (`--teams`, more than once), played with seeded random
//! legal choices on random picks, written with HP as a percent (`--hp public`), with the seat's own side exact
//! (`mixed`) or both (`both`), read through the online reader as each seat (`ingest::gates::games::run_online`).

use env::doubles::replays::{read_set_dir, Record};
use env::ruleset::{GameType, Ruleset};
use env::teams::TeamPool;
use ingest::follow::online::OnlineSide;
use ingest::follow::{Follower, Stop};
use ingest::gates::games::{run_online, GameIn};
use ingest::gates::online::{self, check_game, OnlineCounts};
use ingest::line::{parse, Line};
use ingest::picks;
use cg_engine::sim::MonSpec;
use players::Rng;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// The fewest unit reads and lines of a whole run on a set.
pub const MIN_SET_UNITS: usize = 1_500;
pub const MIN_SET_LINES: usize = 200_000;
/// The fewest engine games, turn decisions and replace decisions of each kind of a whole engine run.
pub const MIN_ENGINE_GAMES: usize = 1_500;
pub const MIN_ENGINE_TURNS: usize = 8_000;
pub const MIN_ENGINE_REPLACES: usize = 400;

/// The marker fed in the marker run (made up; no game holds it).
pub const MARKER: &str = "zq7MARKERq7z";

pub struct Args {
    pub source: String,
    pub set: Option<String>,
    pub teams: Vec<String>,
    pub first: usize,
    pub games: Option<usize>,
    pub seed: u64,
    pub threads: usize,
    pub hp: String,
    pub strip: bool,
    pub marker: bool,
    pub examples_file: Option<String>,
}

/// What one run counted, merged by adding.
#[derive(Default)]
struct Totals {
    c: OnlineCounts,
    extra: BTreeMap<String, usize>,
    /// (game index, kind, text): the text is printed only for engine games
    ex: Vec<(usize, String, String)>,
}

impl Totals {
    fn add(&mut self, k: &str, n: usize) {
        *self.extra.entry(k.to_string()).or_default() += n;
    }
    fn merge(&mut self, o: Totals) {
        self.c.merge(o.c);
        for (k, v) in o.extra {
            *self.extra.entry(k).or_default() += v;
        }
        self.ex.extend(o.ex);
    }
    fn get(&self, k: &str) -> usize {
        self.extra.get(k).copied().unwrap_or(0)
    }
}

// extra count names
const GAMES_READ: &str = "games read";
const UNPARSED: &str = "games with a line that does not parse";
const REFUSED: &str = "games the reader refuses (Illusion, Ally Switch), counted apart";
const NO_TEAM: &str = "games whose team number is not a team of the set";
const NO_PICKS: &str = "games whose picks could not be read";
const STRIP_LINES: &str = "HP of 20 or 50 percent whose colour letter was taken off";
const STRIP_RECORDS: &str = "records that differ only in a colour letter";
const STRIP_OUTSIDE: &str = "records that differ in more than a colour letter";
const STRIP_COUNT: &str = "reads whose number of decisions differs with the letters taken off";
const MARK_UNITS: &str = "marker reads";
const MARK_STOPS: &str = "marker reads stopped at the line the reader cannot place";
const MARK_LEAKS: &str = "stops, records or counts holding the marker";
const MARK_NOT_STOPPED: &str = "marker reads that did not stop at the line the reader cannot place";
const PANICS: &str = "games whose reading panicked";

fn sources(args: &Args) -> Result<(), String> {
    match args.source.as_str() {
        "set" if args.set.is_none() => Err("--source set needs --set".into()),
        "engine" if args.teams.is_empty() => Err("--source engine needs --teams".into()),
        "set" | "engine" => Ok(()),
        s => Err(format!("unknown source {} (set, engine)", s)),
    }
}

/// The colour letter taken off an HP of 20 or 50 percent (`20/100y` and `50/100g par`); the number taken off.
pub fn strip_colour(line: &str) -> (String, usize) {
    let mut n = 0;
    let parts: Vec<String> = line
        .split('|')
        .map(|f| {
            let (head, rest) = f.split_once(' ').map_or((f, None), |(a, b)| (a, Some(b)));
            let stripped = ["20/100", "50/100"].iter().find_map(|p| head.strip_prefix(p).filter(|c| matches!(*c, "g" | "y" | "r")).map(|_| *p));
            match stripped {
                Some(p) => {
                    n += 1;
                    match rest {
                        Some(r) => format!("{} {}", p, r),
                        None => p.to_string(),
                    }
                }
                None => f.to_string(),
            }
        })
        .collect();
    (parts.join("|"), n)
}

/// A record as text with every colour letter taken away (the HP shown, the HP before and after a hit).
fn colourless(b: &ingest::follow::DBattle) -> String {
    let mut x = format!("{:?}", b);
    for f in ["hp_color", "before_color", "after_color"] {
        for c in ['g', 'y', 'r'] {
            x = x.replace(&format!("{}: Some('{}')", f, c), &format!("{}: None", f));
        }
    }
    x
}

/// The first part two records differ in, in words (no values).
fn where_differs(a: &ingest::follow::DBattle, b: &ingest::follow::DBattle) -> String {
    for s in 0..2 {
        for (r, (m, n)) in a.sides[s].mons.iter().zip(&b.sides[s].mons).enumerate() {
            if m != n {
                let part = if m.t != n.t { format!("t {}", track_part(&format!("{:?}", m.t), &format!("{:?}", n.t))) } else if m.hp != n.hp { "hp".into() } else { "other".into() };
                return format!("sides[{}].mons[{}].{}", s, r, part);
            }
        }
    }
    if a.t != b.t {
        return format!("t {}", track_part(&format!("{:?}", a.t), &format!("{:?}", b.t)));
    }
    "elsewhere".into()
}

/// The name of the field of a Debug text where two texts first differ.
fn track_part(x: &str, y: &str) -> String {
    let i = x.bytes().zip(y.bytes()).position(|(p, q)| p != q).unwrap_or(0);
    let head = &x[..i];
    head.rsplit(|c: char| c == ',' || c == '{').find_map(|f| f.trim().split(':').next().filter(|k| !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).map(str::to_string)).unwrap_or_default()
}

/// The decisions' records of an offline read (no look-ahead).
fn offline_records(lines: &[Line], pk: &[picks::Picks; 2]) -> Option<Vec<ingest::follow::DBattle>> {
    let mut f = Follower::new_mirrored([pk[0].order, pk[1].order], [pk[0].mirror, pk[1].mirror]);
    for l in lines {
        f.feed(l).ok()?;
    }
    f.finish().ok()?;
    Some(f.take_steps_unsettled().into_iter().filter_map(|s| s.record).collect())
}

/// One game of the set.
fn set_game(i: usize, rec: &Record, pool: &TeamPool, inverse: &[usize], args: &Args, t: &mut Totals) {
    t.add(GAMES_READ, 1);
    let team = |k: u32| inverse.get(k as usize).copied().filter(|&x| x != usize::MAX);
    let (Some(a), Some(b)) = (team(rec.teams[0]), team(rec.teams[1])) else {
        t.add(NO_TEAM, 1);
        t.ex.push((i, "team not of the set".into(), String::new()));
        return;
    };
    let mut texts: Vec<String> = rec.lines.clone();
    let coloured: Vec<Line> = match texts.iter().map(|x| parse(x)).collect::<Result<Vec<_>, _>>() {
        Ok(v) => v,
        Err(_) => {
            t.add(UNPARSED, 1);
            t.ex.push((i, "line does not parse".into(), String::new()));
            return;
        }
    };
    if args.strip {
        let mut n = 0;
        for x in texts.iter_mut() {
            let (s, k) = strip_colour(x);
            n += k;
            *x = s;
        }
        t.add(STRIP_LINES, n);
    }
    let lines: Vec<Line> = match texts.iter().map(|x| parse(x)).collect::<Result<Vec<_>, _>>() {
        Ok(v) => v,
        Err(_) => {
            t.add(UNPARSED, 1);
            t.ex.push((i, "line does not parse".into(), String::new()));
            return;
        }
    };
    if picks::refusal(&lines).is_some() {
        t.add(REFUSED, 1);
        return;
    }
    let pk = match picks::infer(&lines) {
        Ok(p) => p,
        Err(_) => {
            t.add(NO_PICKS, 1);
            t.ex.push((i, "picks not read".into(), String::new()));
            return;
        }
    };
    let played = [pk[0].as_played(), pk[1].as_played()];
    let teams: [&[MonSpec]; 2] = [&pool.teams[a][..], &pool.teams[b][..]];
    let label = format!("set game {}", i);
    let mut found: Vec<(String, String)> = Vec::new();
    {
        let mut ex = |k: String, x: String| found.push((k, x));
        check_game(&label, &lines, played, teams, &[0, 1], &mut t.c, &mut ex);
    }
    // a set's example is its kind, game and seat only
    for (k, x) in found {
        let seat = x.split(" seat ").nth(1).and_then(|r| r.split(|c: char| !c.is_ascii_digit()).next()).map_or(String::new(), |s| format!("seat {}", s));
        t.ex.push((i, k, seat));
    }
    if args.strip {
        let (Some(x), Some(y)) = (offline_records(&coloured, &pk), offline_records(&lines, &pk)) else { return };
        if x.len() != y.len() {
            t.add(STRIP_COUNT, 1);
            t.ex.push((i, "decision count differs with the letters taken off".into(), String::new()));
            return;
        }
        for (p, q) in x.iter().zip(y.iter()) {
            if p == q {
                continue;
            }
            if colourless(p) == colourless(q) {
                t.add(STRIP_RECORDS, 1);
            } else {
                t.add(STRIP_OUTSIDE, 1);
                t.ex.push((i, format!("record differs in more than a colour letter: {}", where_differs(p, q)), String::new()));
            }
        }
    }
    if args.marker {
        marker_reads(i, &lines, played, t);
    }
}

/// The marker run of one game, as each seat: the marker in a forfeit message before the end (read), and in a
/// switch line bringing in a Pokémon of no roster right after the first `turn` line (the reader stops there).
fn marker_reads(i: usize, lines: &[Line], played: [[u8; 4]; 2], t: &mut Totals) {
    let Some(first_turn) = lines.iter().position(|l| matches!(l, Line::Turn(_))) else { return };
    let message = parse(&format!("|-message|{} forfeited.", MARKER)).expect("a message line");
    let bad = parse(&format!("|switch|p1a: {}|{}, L50|100/100", MARKER, MARKER)).expect("a switch line");
    for seat in 0..2u8 {
        for stop_run in [false, true] {
            t.add(MARK_UNITS, 1);
            let mut f = Follower::online(OnlineSide { side: seat, brought: played[seat as usize] });
            let mut stops: Vec<Stop> = Vec::new();
            for (k, l) in lines.iter().enumerate() {
                if matches!(l, Line::Win(_) | Line::Tie) {
                    if let Err(s) = f.read_guarded(|g| g.feed(&message)) {
                        stops.push(s);
                    }
                }
                if let Err(s) = f.read_guarded(|g| g.feed(l)) {
                    stops.push(s);
                    break;
                }
                if stop_run && k == first_turn {
                    match f.read_guarded(|g| g.feed(&bad)) {
                        Err(s) => {
                            t.add(MARK_STOPS, 1);
                            stops.push(s);
                        }
                        Ok(()) => t.add(MARK_NOT_STOPPED, 1),
                    }
                    break;
                }
            }
            let mut text: String = stops.iter().map(|s| format!("{:?} {}", s, stop_words(s))).collect();
            if let Some(r) = f.record() {
                text += &format!("{:?}", r);
            }
            text += &format!("{:?} {:?} {}", f.stopped(), f.decision(), f.lines_fed());
            if text.contains(MARKER) {
                t.add(MARK_LEAKS, 1);
                t.ex.push((i, "marker held by the reader".into(), format!("seat {}", seat)));
            }
        }
    }
}

fn stop_words(s: &Stop) -> String {
    match s {
        Stop::Refused(r) => r.text().to_string(),
        Stop::Unplaced { why, .. } => why.clone(),
    }
}

/// The teams of six of a team file; the count of those not loaded.
fn load_teams(path: &str) -> Result<(Vec<Vec<MonSpec>>, usize), String> {
    let name = Path::new(path).file_name().map_or(String::new(), |n| n.to_string_lossy().to_string());
    let text = std::fs::read_to_string(path).map_err(|_| format!("cannot read the team file {}", name))?;
    let json = rig::json::Json::parse(&text).map_err(|e| format!("{}: {}", name, e))?;
    let list = json.as_arr().ok_or_else(|| format!("{}: not a list of teams", name))?;
    let (mut ok, mut bad) = (Vec::new(), 0);
    for t in list {
        let sets: Option<Vec<_>> = t.as_arr().and_then(|a| a.iter().map(|s| rig::newsim::mon_spec(s).ok()).collect());
        match sets {
            Some(v) if v.len() == 6 => ok.push(v),
            _ => bad += 1,
        }
    }
    Ok((ok, bad))
}

/// Game `i` of an engine run: its two teams, picks and seed, from the run's seed alone (as `ingest_games`).
pub fn engine_game(seed: u64, i: usize, nteams: usize) -> (usize, usize, [[u8; 4]; 2], u64) {
    let mut rng = Rng::new(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (i as u64).wrapping_mul(0xd1b5_4a32_d192_ed03));
    let (a, b) = (rng.below(nteams), rng.below(nteams));
    let mut picks = [[0u8; 4]; 2];
    for p in picks.iter_mut() {
        let mut r: [u8; 6] = [0, 1, 2, 3, 4, 5];
        for k in 0..4 {
            let j = k + rng.below(6 - k);
            r.swap(k, j);
        }
        p.copy_from_slice(&r[..4]);
    }
    (a, b, picks, rng.next_u64())
}

/// Runs `f` on games `from..end` on `threads` threads until `seconds` pass; the games finished (always the first
/// ones) and whether the clock stopped the run.
fn run_games(from: usize, end: usize, threads: usize, t0: Instant, seconds: f64, f: &(dyn Fn(usize, &mut Totals) + Sync)) -> (Totals, usize, bool) {
    let next = AtomicUsize::new(from);
    let stopped = AtomicBool::new(false);
    let done: Mutex<Vec<usize>> = Mutex::new(Vec::new());
    let total = Mutex::new(Totals::default());
    std::thread::scope(|s| {
        for _ in 0..threads.max(1) {
            s.spawn(|| {
                let mut mine = Totals::default();
                let mut finished = Vec::new();
                loop {
                    if t0.elapsed().as_secs_f64() >= seconds {
                        stopped.store(true, Ordering::Relaxed);
                        break;
                    }
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    if k >= end {
                        break;
                    }
                    let mut one = Totals::default();
                    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(k, &mut one))).is_err() {
                        one = Totals::default();
                        one.add(PANICS, 1);
                        one.ex.push((k, "panic".into(), String::new()));
                    }
                    mine.merge(one);
                    finished.push(k);
                }
                total.lock().unwrap().merge(mine);
                done.lock().unwrap().extend(finished);
            });
        }
    });
    let mut d = done.into_inner().unwrap();
    d.sort_unstable();
    // the games finished in a row from the first: a game after a gap is not counted as done
    let in_row = d.iter().enumerate().take_while(|(i, k)| **k == from + i).count();
    let mut t = total.into_inner().unwrap();
    t.ex.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    (t, in_row, stopped.load(Ordering::Relaxed) || in_row < end - from)
}

/// The section; returns the exit code.
pub fn run(args: &Args, t0: Instant, seconds: f64) -> i32 {
    if let Err(e) = sources(args) {
        eprintln!("doubles_session_check: {}", e);
        return 2;
    }
    silence_panics();
    if args.source == "set" {
        run_set(args, t0, seconds)
    } else {
        run_engine(args, t0, seconds)
    }
}

fn silence_panics() {
    // a panic's text may hold a line of a game
    std::panic::set_hook(Box::new(|_| eprintln!("panic")));
}

fn run_set(args: &Args, t0: Instant, seconds: f64) -> i32 {
    let dir = args.set.as_deref().unwrap();
    let set = match read_set_dir(Path::new(dir)) {
        Ok(s) => s,
        Err(e) => {
            // the set's folder is never printed
            eprintln!("doubles_session_check: the set cannot be read: {}", e.split(':').next().unwrap_or(""));
            return 2;
        }
    };
    let rs = match &set.ruleset {
        None => None,
        Some(name) => match Ruleset::load(name).and_then(|r| r.require(GameType::Doubles).map(|_| r)) {
            Ok(r) => Some(Arc::new(r)),
            Err(e) => {
                eprintln!("doubles_session_check: the set's ruleset: {}", e);
                return 2;
            }
        },
    };
    let pool = match TeamPool::read_under(&set.teams_json, rs) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("doubles_session_check: the set's teams: {}", e);
            return 2;
        }
    };
    let mut inverse = vec![usize::MAX; pool.file_count];
    for (k, &f) in pool.file_index.iter().enumerate() {
        inverse[f] = k;
    }
    let n = set.games.len();
    let from = args.first.min(n);
    let end = args.games.map_or(n, |g| from.saturating_add(g).min(n));
    if from >= end {
        eprintln!("doubles_session_check: no game from {} (the set holds {})", from, n);
        return 2;
    }
    let f = |k: usize, t: &mut Totals| set_game(k, &set.games[k], &pool, &inverse, args, t);
    let (t, done, stopped) = run_games(from, end, args.threads, t0, seconds, &f);
    let mode = [(args.strip, "colour letters taken off"), (args.marker, "marker")].iter().filter(|x| x.0).map(|x| x.1).collect::<Vec<_>>().join(", ");
    println!("READER source set <set>: games {} to {} of {}; threads {}{}", from, end - 1, n, args.threads, if mode.is_empty() { String::new() } else { format!("; {}", mode) });
    println!("READER teams of the set {} accepted {}", pool.file_count, pool.teams.len());
    let mut bad = 0;
    for k in [GAMES_READ, REFUSED] {
        println!("READER {} {}", k, t.get(k));
    }
    for k in [UNPARSED, NO_TEAM, NO_PICKS, PANICS] {
        println!("READER {} {} (must be 0)", k, t.get(k));
        bad += t.get(k);
    }
    let (lines, rb, unclassed) = report(&t.c, "game");
    for l in lines {
        println!("{}", l);
    }
    bad += rb;
    if args.strip {
        println!("READER {} {}", STRIP_LINES, t.get(STRIP_LINES));
        println!("READER {} {} (counted)", STRIP_RECORDS, t.get(STRIP_RECORDS));
        for k in [STRIP_OUTSIDE, STRIP_COUNT] {
            println!("READER {} {} (must be 0)", k, t.get(k));
            bad += t.get(k);
        }
    }
    if args.marker {
        println!("READER {} {}; {} {}", MARK_UNITS, t.get(MARK_UNITS), MARK_STOPS, t.get(MARK_STOPS));
        for k in [MARK_LEAKS, MARK_NOT_STOPPED] {
            println!("READER {} {} (must be 0)", k, t.get(k));
            bad += t.get(k);
        }
    }
    let units = t.c.get(online::UNITS);
    let lines_fed = t.c.get(online::LINES);
    let whole = from == 0 && end == n;
    let met = units >= MIN_SET_UNITS && lines_fed >= MIN_SET_LINES;
    println!(
        "READER minimum of a whole run: unit reads {} lines {}: unit reads {} lines {}: {}",
        MIN_SET_UNITS,
        MIN_SET_LINES,
        units,
        lines_fed,
        if met { "met" } else if whole { "below" } else { "below (a part: the parts add up)" }
    );
    if whole && !met {
        bad += 1;
    }
    finish(&t, args, bad, unclassed, t0, stopped, done, from, false)
}

fn run_engine(args: &Args, t0: Instant, seconds: f64) -> i32 {
    let mut teams: Vec<Vec<MonSpec>> = Vec::new();
    let mut names = Vec::new();
    for p in &args.teams {
        match load_teams(p) {
            Ok((v, bad)) => {
                names.push(format!("{} ({} teams, {} not loaded)", Path::new(p).file_name().map_or(String::new(), |n| n.to_string_lossy().to_string()), v.len(), bad));
                teams.extend(v);
            }
            Err(e) => {
                eprintln!("doubles_session_check: {}", e);
                return 2;
            }
        }
    }
    if teams.is_empty() {
        eprintln!("doubles_session_check: no team of six");
        return 2;
    }
    let modes: Vec<bool> = match args.hp.as_str() {
        "public" => vec![false],
        "mixed" => vec![true],
        "both" => vec![false, true],
        h => {
            eprintln!("doubles_session_check: --hp takes public, mixed or both, not {}", h);
            return 2;
        }
    };
    let n = args.games.unwrap_or(2000);
    let (from, end) = (args.first, args.first + n);
    let set = "engine";
    let f = |k: usize, t: &mut Totals| {
        let (a, b, picks, gseed) = engine_game(args.seed, k, teams.len());
        let pair = [teams[a].clone(), teams[b].clone()];
        let g = GameIn { teams: &pair, picks, seed: gseed, number: k, set };
        for &mixed in &modes {
            let (c, found) = run_online(&g, mixed);
            t.c.merge(c);
            t.ex.extend(found.into_iter().map(|(x, y)| (k, x, y)));
        }
    };
    let (t, done, stopped) = run_games(from, end, args.threads, t0, seconds, &f);
    println!("READER source engine: team files {}; seed {}; games {} to {}; HP {}; threads {}", names.join(", "), args.seed, from, end - 1, args.hp, args.threads);
    let mut bad = 0;
    for (k, v) in t.c.n.iter().filter(|(k, _)| k.starts_with("games left out")) {
        println!("READER {} {}", k, v);
    }
    println!("READER {} {} (must be 0)", PANICS, t.get(PANICS));
    bad += t.get(PANICS);
    let (lines, rb, unclassed) = report(&t.c, "game");
    for l in lines {
        println!("{}", l);
    }
    bad += rb;
    let g = |k: &str| t.c.get(k);
    let whole = from == 0;
    let reads_per_game = modes.len();
    let games = done;
    let met = games >= MIN_ENGINE_GAMES && g(online::REQ_TURN) >= MIN_ENGINE_TURNS * reads_per_game && g(online::REQ_END) >= MIN_ENGINE_REPLACES && g(online::REQ_MID) >= MIN_ENGINE_REPLACES;
    println!(
        "READER minimum of a whole run: games {} turn requests {} per HP mode, end-of-turn replace {} mid-turn replace {}: games {} turn {} end-of-turn {} mid-turn {}: {}",
        MIN_ENGINE_GAMES,
        MIN_ENGINE_TURNS,
        MIN_ENGINE_REPLACES,
        MIN_ENGINE_REPLACES,
        games,
        g(online::REQ_TURN),
        g(online::REQ_END),
        g(online::REQ_MID),
        if met { "met" } else if whole { "below" } else { "below (a part: the parts add up)" }
    );
    if whole && !met && !stopped {
        bad += 1;
    }
    finish(&t, args, bad, unclassed, t0, stopped, done, from, true)
}

/// The reader crate's report lines, its must-be-0 total, and the part of that total from the look-ahead fields
/// with no class of the online reading yet (printed by the reader as unclassed).
fn report(c: &OnlineCounts, unit: &str) -> (Vec<String>, usize, usize) {
    let (mut lines, bad) = online::report_as(c, unit);
    let unclassed: usize = online::UNCLASSED.iter().map(|k| c.get(&format!("record {}", k)) + c.get(&format!("state {}", k))).sum::<usize>() + c.get(online::ORDER_UNSEEN);
    lines.push(format!("READER failures of the reader's report {}; of them in look-ahead fields with no class yet {}; without those {}", bad, unclassed, bad - unclassed.min(bad)));
    (lines, bad, unclassed)
}

#[allow(clippy::too_many_arguments)]
fn finish(t: &Totals, args: &Args, bad: usize, unclassed: usize, t0: Instant, stopped: bool, done: usize, from: usize, texts: bool) -> i32 {
    // the examples: kind and game for a set, with their text for engine games
    let mut per: BTreeMap<&str, usize> = BTreeMap::new();
    let mut shown = Vec::new();
    for (k, kind, text) in &t.ex {
        let n = per.entry(kind.as_str()).or_default();
        *n += 1;
        if *n <= 5 {
            shown.push(if texts { format!("=== {} (game {})\n{}", kind, k, text) } else { format!("  ({}, game {}, {}, {})", args.source, k, text, kind) });
        }
    }
    if !shown.is_empty() {
        match (&args.examples_file, texts) {
            (Some(p), _) => {
                let _ = std::fs::write(p, shown.join("\n") + "\n");
                println!("READER examples: {} kinds, written to the examples file", per.len());
            }
            (None, false) => {
                println!("READER failing units (source, game index, seat, kind):");
                for s in shown.iter().take(40) {
                    println!("{}", s);
                }
            }
            (None, true) => println!("READER examples: {} kinds (give --examples-file to keep them)", per.len()),
        }
    }
    println!("READER failures {} (must be 0); without the look-ahead fields the reader has not classed yet {}", bad, bad - unclassed.min(bad));
    println!("time {:.2} s", t0.elapsed().as_secs_f64());
    if stopped {
        println!("STOPPED after {} games, next game index {}: not a pass", done, from + done);
        return 2;
    }
    if bad == 0 {
        println!("PASS");
        0
    } else {
        println!("FAIL");
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_colour_letter_comes_off_at_20_and_50_only() {
        assert_eq!(strip_colour("|-damage|p2a: Garchomp|20/100y"), ("|-damage|p2a: Garchomp|20/100".into(), 1));
        assert_eq!(strip_colour("|-damage|p2a: Garchomp|50/100g par"), ("|-damage|p2a: Garchomp|50/100 par".into(), 1));
        assert_eq!(strip_colour("|-damage|p2a: Garchomp|21/100"), ("|-damage|p2a: Garchomp|21/100".into(), 0));
        assert_eq!(strip_colour("|move|p1a: Incineroar|Fake Out|p2a: Garchomp"), ("|move|p1a: Incineroar|Fake Out|p2a: Garchomp".into(), 0));
    }
}
