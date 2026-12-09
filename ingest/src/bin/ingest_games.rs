//! `ingest_games --teams FILE [--games N] [--seed N] [--threads N] [--minutes N] [--max-seconds N]
//! [--first-game K] [--limit N] [--examples N] [--examples-file FILE] [--leads-in-roster-order]`: engine doubles games on a team file, played with seeded random legal choices on
//! random picks, written with HP as a percent, read back with picks inferred from the lines and mirroring,
//! followed and built at every decision, and compared with the engine's own game relabelled the same way.
//! Prints the counts and exits with 1 when a count that must be 0 is not; with 2 on bad arguments or a team
//! file with no team of six. The same seed gives the same output at any thread count, unless the wall-clock
//! cap (9 minutes by default) stops the run; it then says how many games finished. `--leads-in-roster-order`
//! picks the leads in roster order, so that no side is mirrored (to tell mirroring's differences apart).
//! `--first-game K --limit N` plays games K to K+N-1 of the run's numbering (each game depends on the seed and
//! its number only), so that parts add up to the whole run. `--max-seconds N` stops taking games after N
//! seconds: the finished games (always the first ones of the part) are counted and printed, with the line
//! `STOPPED after N units: not a pass`, and the tool exits with 2.
//!
//! `--online [--hp public|mixed]` runs the section ONLINE alone instead of the sections above: every game is
//! written with HP as a percent for both sides (`public`, the default) or once per seat with that seat's side
//! exact and the other a percent (`mixed`), read line by line through the online reader as each seat, and
//! compared with the offline reading as `ingest_tapes` does on the tapes.

use ingest::gates::games::{run_game, run_online, GameCounts, GameIn, LEFT_ENGINE, LEFT_PICKS, STEP_CAP};
use ingest::gates::online::OnlineCounts;
use ingest::gates::report::{report_follow, report_state};
use ingest::write::INFERRED_RULES;
use players::Rng;
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The fewest engine games the reveal check counts as a full run.
const REVEALS_MIN_GAMES: usize = 500;
/// The fewest asked decisions the guessed side's check counts as a full run (printed, not gated here).
const GUESS_MIN_DECISIONS: usize = 5_000;

const USAGE: &str =
    "usage: ingest_games --teams FILE [--games N] [--seed N] [--threads N] [--minutes N] [--max-seconds N] [--first-game K] [--limit N] [--examples N] [--examples-file FILE] [--leads-in-roster-order] [--online [--hp public|mixed]]";

fn fail(msg: &str) -> ! {
    eprintln!("{}\n{}", msg, USAGE);
    std::process::exit(2);
}

fn number(args: &[String], i: usize) -> u64 {
    let flag = &args[i];
    let Some(v) = args.get(i + 1) else { fail(&format!("{} needs a number", flag)) };
    v.parse().unwrap_or_else(|_| fail(&format!("{} needs a number, not {:?}", flag, v)))
}

/// The teams of six of a team file (a list of teams, each a list of sets); the others are counted.
fn load(path: &str) -> (Vec<Vec<cg_engine::sim::MonSpec>>, usize) {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| fail(&format!("{}: {}", path, e)));
    let json = rig::json::Json::parse(&text).unwrap_or_else(|e| fail(&format!("{}: {}", path, e)));
    let Some(list) = json.as_arr() else { fail(&format!("{}: not a list of teams", path)) };
    let (mut ok, mut bad) = (Vec::new(), 0);
    for t in list {
        let sets: Option<Vec<_>> = t.as_arr().and_then(|a| a.iter().map(|s| rig::newsim::mon_spec(s).ok()).collect());
        match sets {
            Some(v) if v.len() == 6 => ok.push(v),
            _ => bad += 1,
        }
    }
    (ok, bad)
}

/// Game `i`'s two teams, picks and seed, from the run's seed alone.
fn game_of(seed: u64, i: usize, nteams: usize, roster_leads: bool) -> (usize, usize, [[u8; 4]; 2], u64) {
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
        if roster_leads {
            p[..2].sort_unstable();
        }
    }
    (a, b, picks, rng.next_u64())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let (mut games, mut seed, mut minutes, mut max_ex) = (10_000usize, 1u64, 9u64, 3usize);
    let mut teams_path: Option<String> = None;
    let mut ex_file: Option<String> = None;
    let mut roster_leads = false;
    let (mut online, mut mixed) = (false, false);
    let (mut first, mut limit, mut max_seconds): (Option<usize>, Option<usize>, Option<u64>) = (None, None, None);
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--leads-in-roster-order" => {
                roster_leads = true;
                i += 1;
                continue;
            }
            "--online" => {
                online = true;
                i += 1;
                continue;
            }
            "--hp" => {
                mixed = match args.get(i + 1).map(String::as_str) {
                    Some("public") => false,
                    Some("mixed") => true,
                    _ => fail("--hp takes public or mixed"),
                }
            }
            "--threads" => threads = number(&args, i) as usize,
            "--games" => games = number(&args, i) as usize,
            "--seed" => seed = number(&args, i),
            "--minutes" => minutes = number(&args, i),
            "--max-seconds" => max_seconds = Some(number(&args, i)),
            "--first-game" => first = Some(number(&args, i) as usize),
            "--limit" => limit = Some(number(&args, i) as usize),
            "--examples" => max_ex = number(&args, i) as usize,
            "--teams" => teams_path = Some(args.get(i + 1).cloned().unwrap_or_else(|| fail("--teams needs a file"))),
            "--examples-file" => ex_file = Some(args.get(i + 1).cloned().unwrap_or_else(|| fail("--examples-file needs a file"))),
            f => fail(&format!("unknown argument {}", f)),
        }
        i += 2;
    }
    let Some(teams_path) = teams_path else { fail("no team file given") };
    let (teams, bad_teams) = load(&teams_path);
    if teams.is_empty() {
        fail(&format!("{}: no team of six sets", teams_path));
    }
    // the team file by its folder and name (two files of the same name stand in different folders)
    let tp = std::path::Path::new(&teams_path);
    let name = |p: Option<&std::path::Path>| p.and_then(|p| p.file_name()).map_or(String::new(), |s| s.to_string_lossy().to_string());
    let set = match name(tp.parent()) {
        d if d.is_empty() => name(Some(tp)),
        d => format!("{}/{}", d, name(Some(tp))),
    };
    let from = first.unwrap_or(0);
    let end = limit.map_or(games, |n| from.saturating_add(n).min(games));
    if from >= end {
        fail(&format!("no game from {} to {}", from, games));
    }
    let start = Instant::now();
    let cap = Duration::from_secs(minutes * 60);
    let seconds_cap = max_seconds.map(Duration::from_secs);
    if mixed && !online {
        fail("--hp is read with --online only");
    }
    if online {
        online_section(&teams, &set, seed, roster_leads, from, end, threads, cap, seconds_cap, mixed, ex_file.as_deref(), max_ex);
    }
    let next = AtomicUsize::new(from);
    let done = AtomicUsize::new(0);
    let stopped = AtomicBool::new(false);
    let stopped_seconds = AtomicBool::new(false);
    let total = Mutex::new(GameCounts::default());
    std::thread::scope(|s| {
        for _ in 0..threads.max(1) {
            s.spawn(|| {
                let mut mine = GameCounts::default();
                loop {
                    if seconds_cap.map_or(false, |c| start.elapsed() >= c) {
                        stopped_seconds.store(true, Ordering::Relaxed);
                        break;
                    }
                    if start.elapsed() >= cap {
                        stopped.store(true, Ordering::Relaxed);
                        break;
                    }
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    if k >= end {
                        break;
                    }
                    let (a, b, picks, gseed) = game_of(seed, k, teams.len(), roster_leads);
                    let pair = [teams[a].clone(), teams[b].clone()];
                    let g = GameIn { teams: &pair, picks, seed: gseed, number: k, set: &set };
                    mine.merge(run_game(&g, max_ex), max_ex);
                    done.fetch_add(1, Ordering::Relaxed);
                }
                total.lock().unwrap().merge(mine, max_ex);
            });
        }
    });
    let c = total.into_inner().unwrap();
    let stop = stopped.load(Ordering::Relaxed);
    println!("GAMES team file {} teams of six {} not loaded {}; seed {} threads {}", set, teams.len(), bad_teams, seed, threads);
    if roster_leads {
        println!("WARNING leads picked in roster order: no side is mirrored");
    }
    if first.is_some() || limit.is_some() {
        println!("PART games {} to {} of the run's {} (the parts add up)", from, end - 1, games);
    }
    if stop {
        println!("WARNING the wall-clock cap of {} minutes stopped the run: games finished {} of {}", minutes, c.games, games);
    }
    println!("GAMES played {} ended {} cut at {} steps {}; steps {}; met something the engine does not play {}", c.games, c.ended, STEP_CAP, c.capped, c.steps, c.unimplemented);
    println!("GAMES writer lines that do not parse {} printed back differently {} (must be 0)", c.parse_errors, c.print_diffs);
    println!("GAMES left out by reason:");
    for (k, n) in &c.left_out {
        println!("  {:50} {}", k, n);
    }
    println!(
        "PICKS sides read {} mirrored {} with a member never seen {}; members completed in roster order {} of them brought {} (not gated)",
        c.sides, c.sides_mirrored, c.sides_unseen, c.completed, c.completed_equal
    );
    report_follow(&c.follow);
    report_state(&c.state, false);
    let m = &c.mirror;
    println!(
        "COMPLETED the second count (the sections above read with the members each side brought given): members never seen completed in roster order: decisions {}; sides with a member the engine did not bring {}",
        m.completed_decisions, m.completed_sides_wrong_member
    );
    for (k, n) in &m.completed_opt_by_field {
        println!("  {:40} {}", k, n);
    }
    println!("EXEMPTION (completed members) {}: differing parts {}", ingest::gates::mirrored::TRAP_CONVENTION, m.completed_trap_convention);
    println!("EXEMPTION (completed members) {}: differing parts {}", ingest::gates::mirrored::IMPRISON_CONVENTION, m.completed_imprison_convention);
    for (k, n) in &m.completed_opt_exempt {
        println!("EXEMPTION (completed members) {}: differing parts {}", k, n);
    }
    println!("COMPLETED options parts differing {} faint counts differing {} (must be 0)", m.completed_opt_by_field.values().sum::<usize>(), m.completed_faints_differ);
    println!("MIRROR read with the mirror flag on the lines as played against the read of the relabelled lines: reads {} differing {} (must be 0)", m.flag_reads, m.flag_differ);
    println!(
        "SKIPPED the second count: picks not read {} decisions with no record {} decisions past the end of a read {} (must be 0); view HP decisions not checked {} (must be 0)",
        m.infer_failed, m.no_record, m.short, c.view_hp_skipped
    );
    // spec'd on the tapes only: printed here with no bound of its own
    println!(
        "EXEMPTION {}: rows {} views {} (no bound is set for engine games)",
        ingest::gates::follower::EXEMPT_SHELL_BELL,
        c.follow.shell_bell_rows,
        c.follow.shell_bell_views
    );
    println!("HP shown as a percent: Pokémon checked {} with no value of the build showing it (fill below the point) {} (must be 0)", c.state.hp_checked, c.state.hp_empty_fill);
    println!(
        "VIEW HP opposing Pokémon on the field checked {} showing other than the built HP rounded up {} (must be 0); showing more than the logged percent {}",
        c.view_hp_checked, c.view_hp_wrong, c.view_hp_above_log
    );
    println!("RULES the writer's inference rules: lines written, in steps whose rows read back equal to the engine's");
    for k in INFERRED_RULES {
        let (n, ok) = c.writer_rules.get(k).copied().unwrap_or_default();
        println!("  {:90} {:8} {:8}", k, n, ok);
    }
    println!("RULES the Follower's choice rules: see CHOICES by rule (right = positions less outside and not_one)");
    if let Some(p) = ex_file {
        let mut f = std::io::BufWriter::new(std::fs::File::create(&p).expect("examples file"));
        for (k, v) in &c.examples {
            for (n, x) in v {
                writeln!(f, "=== {} (game {})\n{}", k, n, x).unwrap();
            }
        }
    }
    // the reveal check: the true build is never excluded
    let (reveals, reveals_failed) = ingest::reveal::check::report(&c.reveals, REVEALS_MIN_GAMES);
    for l in reveals {
        println!("{}", l);
    }
    // the guessed side: plumbing and misses are counted; the variants' differing paths are proposals only
    let (guess, guess_failed) = ingest::guess::check::report(&c.guess, GUESS_MIN_DECISIONS);
    for l in guess {
        println!("{}", l);
    }
    let f = &c.follow;
    let mut bad = c.parse_errors + c.print_diffs;
    bad += f.unplaced + f.row_mismatches() + f.boost_stages_differ + f.views_differ + f.choice_outside() + f.choice_not_one();
    bad += f.structure_mismatches() + f.pick_mismatches();
    bad += c.state.mismatches() + c.state.opt_mismatches() + c.state.snap_disagree;
    bad += c.view_hp_wrong + c.state.hp_empty_fill;
    let left = |k: &str| c.left_out.get(k).copied().unwrap_or(0);
    bad += left(LEFT_ENGINE) + left(LEFT_PICKS) + c.mirror.completed_mismatches() + c.mirror.skipped() + c.view_hp_skipped;
    let summary = [
        ("rows", f.row_mismatches() + f.boost_stages_differ),
        ("views", f.views_differ),
        ("choices", f.choice_outside() + f.choice_not_one()),
        ("structure", f.structure_mismatches()),
        ("picks", f.pick_mismatches()),
        ("state", c.state.mismatches()),
        ("options", c.state.opt_mismatches()),
        ("view HP", c.view_hp_wrong),
        ("HP fill with no value of the build", c.state.hp_empty_fill),
        ("engine refused or picks not read", left(LEFT_ENGINE) + left(LEFT_PICKS)),
        ("completed", c.mirror.completed_mismatches()),
        ("skipped", c.mirror.skipped() + c.view_hp_skipped),
    ];
    let parts: Vec<String> = summary.iter().map(|(k, n)| format!("{} {}", k, n)).collect();
    println!("GAMES mismatches {} (must be 0): {}", bad, parts.join(", "));
    // the mirror flag read has its own line above
    let bad = bad + c.mirror.flag_differ;
    let bad = bad + reveals_failed;
    let bad = bad + guess_failed;
    for l in c.cut.report() {
        println!("{}", l);
    }
    println!("CUT failures {} (must be 0; one per field and decision; State paths behind them {})", c.cut.mismatches(), c.cut.mismatch_paths());
    let bad = bad + c.cut.mismatches();
    if stopped_seconds.load(Ordering::Relaxed) {
        let n = done.load(Ordering::Relaxed);
        println!("STOPPED after {} units: not a pass (the next part starts at --first-game {})", n, from + n);
        std::process::exit(2);
    }
    std::process::exit(if bad == 0 && !stop { 0 } else { 1 });
}

/// The section ONLINE alone: the games `from..end` read through the online reader; exits as the main run does.
#[allow(clippy::too_many_arguments)]
fn online_section(teams: &[Vec<cg_engine::sim::MonSpec>], set: &str, seed: u64, roster_leads: bool, from: usize, end: usize, threads: usize, cap: Duration, seconds_cap: Option<Duration>, mixed: bool, ex_file: Option<&str>, max_ex: usize) -> ! {
    let start = Instant::now();
    let next = AtomicUsize::new(from);
    let done = AtomicUsize::new(0);
    let stopped = AtomicBool::new(false);
    let stopped_seconds = AtomicBool::new(false);
    let total = Mutex::new((OnlineCounts::default(), Vec::<(usize, String, String)>::new()));
    std::thread::scope(|s| {
        for _ in 0..threads.max(1) {
            s.spawn(|| {
                let mut mine = OnlineCounts::default();
                let mut ex: Vec<(usize, String, String)> = Vec::new();
                loop {
                    if seconds_cap.map_or(false, |c| start.elapsed() >= c) {
                        stopped_seconds.store(true, Ordering::Relaxed);
                        break;
                    }
                    if start.elapsed() >= cap {
                        stopped.store(true, Ordering::Relaxed);
                        break;
                    }
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    if k >= end {
                        break;
                    }
                    let (a, b, picks, gseed) = game_of(seed, k, teams.len(), roster_leads);
                    let pair = [teams[a].clone(), teams[b].clone()];
                    let g = GameIn { teams: &pair, picks, seed: gseed, number: k, set };
                    let (c, found) = run_online(&g, mixed);
                    mine.merge(c);
                    ex.extend(found.into_iter().map(|(x, y)| (k, x, y)));
                    done.fetch_add(1, Ordering::Relaxed);
                }
                let mut t = total.lock().unwrap();
                t.0.merge(mine);
                t.1.extend(ex);
            });
        }
    });
    let (c, mut ex) = total.into_inner().unwrap();
    println!("GAMES team file {} teams of six {}; seed {} threads {}; HP {}", set, teams.len(), seed, threads, if mixed { "mixed (the seat's own side exact, the other a percent)" } else { "public (a percent for both sides)" });
    println!("GAMES numbered {} to {}", from, end - 1);
    for (k, n) in c.n.iter().filter(|(k, _)| k.starts_with("games left out")) {
        println!("ONLINE {} {}", k, n);
    }
    let (lines, bad) = ingest::gates::online::report_as(&c, "game");
    for l in lines {
        println!("{}", l);
    }
    if let Some(p) = ex_file {
        // the first examples of each kind, in game order
        ex.sort();
        let mut per: std::collections::BTreeMap<String, usize> = Default::default();
        let mut f = std::io::BufWriter::new(std::fs::File::create(p).expect("examples file"));
        for (k, kind, text) in ex {
            let n = per.entry(kind.clone()).or_default();
            *n += 1;
            if *n <= max_ex {
                writeln!(f, "=== {} (game {})
{}", kind, k, text).unwrap();
            }
        }
    }
    let stop = stopped.load(Ordering::Relaxed);
    if stop {
        println!("WARNING the wall-clock cap stopped the run: games finished {}", done.load(Ordering::Relaxed));
    }
    if stopped_seconds.load(Ordering::Relaxed) {
        let n = done.load(Ordering::Relaxed);
        println!("STOPPED after {} units: not a pass (the next part starts at --first-game {})", n, from + n);
        std::process::exit(2);
    }
    std::process::exit(if bad == 0 && !stop { 0 } else { 1 });
}
