//! `ingest_tapes [--threads N] [--limit N] [--first-tape K | --first-game K] [--max-seconds N] [--expect-tapes N] [--examples N]
//! [--examples-file FILE] DIR...`:
//! the line, writer and Follower checks over unpacked doubles tape folders (`target/doubles-<set>`): every line
//! parses, parse then print gives the same text, the writer's lines equal the tape's, step by step, and the
//! Follower reading the tape's lines gives the engine's rows, views, decisions and choices, and the picks. Prints the
//! counts and exits with 1 when a count that must be 0 is not, or when the tapes read are not the number
//! `--expect-tapes` gives; exits with 2 on bad arguments or a folder with no tapes. `--limit N` reads the first
//! N tapes of each folder and says so. `--first-tape K` (or `--first-game K`) reads a part of the tapes of all folders in order, from
//! the K-th (from 0), `--limit N` of them (all the rest without it): parts read this way add up to the whole run,
//! whose checks on the number of tapes, the play sample and the Shell Bell counts are judged on the sum.
//! `--max-seconds N` (540 when not given, at most 600) stops taking tapes after N seconds: the finished tapes
//! (always the first ones) are counted and printed, with the line `STOPPED after N units: not a pass`, and the
//! tool exits with 2. With
//! `INGEST_DUMP=<text>` set, every step whose label holds the text is written to the examples file as well (key
//! `dump`). The section ONLINE reads every followed tape line by line through the online reader as each seat,
//! with a request at every point the offline reader gives, and compares the records (`gates::online`).

use ingest::gates::report::{report_follow, report_state, PLAY_MIN_TAPES};
use ingest::gates::{run_tape, Counts, EXEMPT_ACTIVATE, EXEMPT_HP_NO_LINE, EXEMPT_SINGLETURN, EXEMPT_SPREAD};
use ingest::line::IGNORED_KINDS;
use ingest::write::{ALT_FOREWARN, ALT_SHELLSIDEARM, ALT_TRACE, INFERRED_RULES};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

const USAGE: &str =
    "usage: ingest_tapes [--threads N] [--limit N] [--first-tape K | --first-game K] [--max-seconds N] [--expect-tapes N] [--examples N] [--examples-file FILE] DIR...";

fn fail(msg: &str) -> ! {
    eprintln!("{}\n{}", msg, USAGE);
    std::process::exit(2);
}

/// The time cap of a run when none is given, and the most a run may be given.
const DEFAULT_SECONDS: u64 = 540;
const MAX_SECONDS: u64 = 600;

fn number(args: &[String], i: usize) -> usize {
    let flag = &args[i];
    let Some(v) = args.get(i + 1) else { fail(&format!("{} needs a number", flag)) };
    v.parse().unwrap_or_else(|_| fail(&format!("{} needs a number, not {:?}", flag, v)))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let mut limit: Option<usize> = None;
    let mut first: Option<usize> = None;
    let mut max_seconds = DEFAULT_SECONDS;
    let mut expect: Option<usize> = None;
    let mut max_ex = 3usize;
    let mut ex_file: Option<String> = None;
    let mut dirs = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--threads" => threads = number(&args, i),
            "--limit" => limit = Some(number(&args, i)),
            "--first-tape" | "--first-game" => first = Some(number(&args, i)),
            "--max-seconds" => max_seconds = number(&args, i) as u64,
            "--expect-tapes" => expect = Some(number(&args, i)),
            "--examples" => max_ex = number(&args, i),
            "--examples-file" => match args.get(i + 1) {
                Some(f) => ex_file = Some(f.clone()),
                None => fail("--examples-file needs a file"),
            },
            f if f.starts_with("--") => fail(&format!("unknown option {}", f)),
            d => {
                dirs.push(d.to_string());
                i += 1;
                continue;
            }
        }
        i += 2;
    }
    if dirs.is_empty() {
        fail("no tape folder given");
    }
    if max_seconds > MAX_SECONDS {
        fail(&format!("--max-seconds {} is above the cap of {}", max_seconds, MAX_SECONDS));
    }
    let mut files = Vec::new();
    let mut empty = Vec::new();
    for d in &dirs {
        let mut f = rig::doubles::tape_files(std::path::Path::new(d));
        if f.is_empty() {
            empty.push(d.clone());
            continue;
        }
        if let Some(n) = limit.filter(|&n| n < f.len() && first.is_none()) {
            println!("WARNING --limit {}: {} reads {} of its {} tapes", n, d, n, f.len());
            f.truncate(n);
        }
        files.extend(f);
    }
    if !empty.is_empty() {
        fail(&format!("no tapes in {} (missing, empty or not unpacked)", empty.join(", ")));
    }
    let in_folders = files.len();
    if let Some(k) = first {
        let end = limit.map_or(in_folders, |n| k.saturating_add(n).min(in_folders));
        if k >= end {
            fail(&format!("--first-tape {} leaves no tape of the {} in the folders", k, in_folders));
        }
        println!("PART tapes {} to {} of the {} in the folders, in folder order (the parts add up)", k, end - 1, in_folders);
        files = files[k..end].to_vec();
    }
    let start = std::time::Instant::now();
    let cap = Some(std::time::Duration::from_secs(max_seconds));
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let stopped = std::sync::atomic::AtomicBool::new(false);
    let total = Mutex::new(Counts::default());
    std::thread::scope(|s| {
        for _ in 0..threads.max(1) {
            s.spawn(|| {
                let mut mine = Counts::default();
                loop {
                    if cap.map_or(false, |c| start.elapsed() >= c) {
                        stopped.store(true, Ordering::Relaxed);
                        break;
                    }
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    let Some(f) = files.get(k) else { break };
                    mine.merge(run_tape(f, max_ex), max_ex);
                    done.fetch_add(1, Ordering::Relaxed);
                }
                total.lock().unwrap().merge(mine, max_ex);
            });
        }
    });
    let c = total.into_inner().unwrap();
    let part = first.is_some();
    report(&c);
    let shell_bell_ok = shell_bell(&c.follow, limit.is_some() || part);
    if let Some(p) = ex_file {
        let mut f = std::io::BufWriter::new(std::fs::File::create(&p).expect("examples file"));
        for (k, v) in &c.examples {
            for x in v {
                writeln!(f, "=== {}\n{}", k, neutral(x, &dirs)).unwrap();
            }
        }
    }
    let f = &c.follow;
    let mut bad = c.parse_errors + c.print_diffs() + c.c_mismatches() + c.replay_errors;
    bad += f.unplaced + f.row_mismatches() + f.boost_stages_differ + f.views_differ + f.choice_outside() + f.choice_not_one();
    bad += f.structure_mismatches() + f.pick_mismatches();
    bad += !shell_bell_ok as usize;
    bad += c.state.mismatches();
    bad += c.state.opt_mismatches() + c.state.oracle_mismatches();
    bad += c.state.play_mismatches() + (c.state.play_tapes < PLAY_MIN_TAPES && !part) as usize;
    bad += c.state.repeat_differ + c.state.snap_disagree;
    bad += c.mirror.mismatches() + c.mirror.completed_mismatches() + c.mirror.flag_differ;
    bad += c.labels.mismatches();
    let (reveals, failed) = ingest::reveal::check::report(&c.reveals, 0);
    for l in reveals {
        println!("{}", neutral(&l, &dirs));
    }
    bad += failed;
    let (online, failed) = ingest::gates::online::report(&c.online);
    for l in online {
        println!("{}", neutral(&l, &dirs));
    }
    bad += failed;
    if c.tapes == 0 {
        println!("no tapes were read");
        bad += 1;
    }
    if let Some(n) = expect {
        if part {
            let ok = in_folders == n;
            println!("tapes in the folders {} expected {}{}; this part read {}", in_folders, n, if ok { "" } else { " (must be equal)" }, c.tapes);
            bad += !ok as usize;
        } else {
            let ok = c.tapes == n;
            println!("tapes read {} expected {}{}", c.tapes, n, if ok { "" } else { " (must be equal)" });
            if !ok {
                bad += 1;
            }
        }
    }
    if part {
        println!("PART the number of tapes read, the play sample's minimum and the Shell Bell counts are judged on the sum of the parts");
    }
    if stopped.load(Ordering::Relaxed) {
        let n = done.load(Ordering::Relaxed);
        println!("STOPPED after {} units: not a pass (the next part starts at --first-tape {})", n, first.unwrap_or(0) + n);
        std::process::exit(2);
    }
    std::process::exit(if bad == 0 { 0 } else { 1 });
}

/// A text with each tape folder's name given as its number on the command line ("folder 1", ...): a
/// folder's name is chosen by whoever runs the tool and may carry any word.
fn neutral(text: &str, dirs: &[String]) -> String {
    let mut names: Vec<(String, usize)> = dirs
        .iter()
        .enumerate()
        .filter_map(|(i, d)| std::path::Path::new(d).file_name().map(|n| (n.to_string_lossy().to_string(), i + 1)))
        .collect();
    // the longest first: one folder's name may begin another's
    names.sort_by_key(|(n, _)| std::cmp::Reverse(n.len()));
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    'scan: while !rest.is_empty() {
        for (n, i) in &names {
            if rest.starts_with(n.as_str()) && rest[n.len()..].starts_with('/') {
                out += &format!("folder {}", i);
                rest = &rest[n.len()..];
                continue 'scan;
            }
        }
        let ch = rest.chars().next().unwrap_or(' ');
        out.push(ch);
        rest = &rest[ch.len_utf8()..];
    }
    out
}

fn report(c: &Counts) {
    let name = |k: &str| if k.is_empty() { "(blank)".to_string() } else { k.to_string() };
    println!("TAPES {} records {} lines {} steps {}", c.tapes, c.records, c.lines, c.steps);
    println!("PARSE lines by kind:");
    for (k, n) in &c.by_kind {
        let ignored = IGNORED_KINDS.contains(&k.as_str()) || k == ingest::line::CONTINUATION;
        let ign = if ignored { " (ignored)" } else { "" };
        println!("  {:24} {:8}{}", name(k), n, ign);
    }
    println!("PARSE parse errors {} (must be 0)", c.parse_errors);
    let printed: usize = c.printed.values().sum();
    println!("PRINT lines printed back {} differing {} (must be 0)", printed, c.print_diffs());
    for (k, n) in &c.print_diff {
        println!("  differ {:20} {}", k, n);
    }
    let fixed = [EXEMPT_SPREAD, EXEMPT_HP_NO_LINE, ALT_TRACE, ALT_FOREWARN, ALT_SHELLSIDEARM];
    println!("WRITER exemptions (fixed list, each with its count):");
    for k in fixed {
        println!("  exempt {:80} {}", k, c.exempt.get(k).copied().unwrap_or(0));
    }
    for k in ["-anim", "-hint"] {
        let n = c.by_kind.get(k).copied().unwrap_or(0);
        println!("  exempt {:80} {}", format!("{} (ignored kind, dropped from both sides)", k), n);
    }
    let (act, single) = (EXEMPT_ACTIVATE, EXEMPT_SINGLETURN);
    println!("  exempt -activate effects with no row {:?}; -singleturn effects with no row {:?}", act, single);
    for (k, n) in &c.exempt {
        if !fixed.contains(&k.as_str()) {
            println!("  exempt {:80} {}", k, n);
        }
    }
    println!("WRITER lines from inference rules (no row of their own): written, equal to a tape line");
    for k in INFERRED_RULES {
        let r = c.inferred.get(k).copied().unwrap_or_default();
        println!("  rule {:82} {:6} {:6}", k, r.written, r.matched);
    }
    println!("WRITER by kind: compared equal tape_only writer_only");
    let (mut cmp, mut eq) = (0, 0);
    for (k, v) in &c.c_kinds {
        cmp += v.compared;
        eq += v.equal;
        let mark = if v.tape_only + v.writer_only > 0 { "  <-" } else { "" };
        println!("  {:24} {:8} {:8} {:6} {:6}{}", name(k), v.compared, v.equal, v.tape_only, v.writer_only, mark);
    }
    println!(
        "WRITER lines compared {} equal {} mismatched {} (must be 0); steps {} equal {}; replay errors {} (must be 0)",
        cmp,
        eq,
        c.c_mismatches(),
        c.steps,
        c.steps_equal,
        c.replay_errors
    );
    report_follow(&c.follow);
    report_state(&c.state, true);
    report_mirror(&c.mirror);
    ingest::gates::labels::report(&c.labels);
}

fn report_mirror(m: &ingest::gates::mirrored::MirrorCounts) {
    println!("MIRROR tapes with a side whose leads stood against roster order {}; sides {}", m.tapes, m.sides);
    println!("MIRROR reads stopped {} build errors {} (must be 0); decisions {}", m.unplaced, m.build_errors, m.decisions);
    println!("MIRROR picks not read {} decisions with no record {} decisions past the end of a read {} (must be 0)", m.infer_failed, m.no_record, m.short);
    println!("MIRROR built State against the engine's relabelled, path by path with the state section's exemptions (must be 0):");
    for (k, n) in &m.snap_by_field {
        println!("  {:40} {}", k, n);
    }
    for (k, n) in m.snap_exempt.iter().filter(|e| e.0 != ingest::gates::state::RELATIVE_AFTER_SWAP) {
        println!("EXEMPTION (mirror state) {}: differing paths {}", k, n);
    }
    ingest::gates::report::zero_cases("EXEMPTION (mirror state)", &m.snap_exempt);
    ingest::gates::report::relative_lines("MIRROR", &m.snap_exempt, &m.snap_outside);
    for (k, n) in &m.snap_proposed {
        println!("MIRROR proposed, not exempt (still mismatches): {}: differing paths {}", k, n);
    }
    for (k, n) in &m.snap_outside {
        println!("MIRROR a fill outside its condition or bound (still mismatches): {}: differing paths {}", k, n);
    }
    println!(
        "MIRROR state mismatched paths {} (must be 0); of them beyond the plain read's at the same decision {} (must be 0); the rig's snapshot differing at {} decisions (the plain read's too at {}), disagreeing with the paths {} (must be 0)",
        m.snap_by_field.values().sum::<usize>(),
        m.not_in_plain,
        m.snap_differ,
        m.snap_plain_too,
        m.snap_disagree
    );
    let opt: usize = m.opt_by_field.values().sum();
    println!("MIRROR options against the engine's relabelled: differing parts {} (must be 0); of those the plain read differs too {}", opt, m.opt_plain_too);
    for (k, n) in &m.opt_by_field {
        println!("  {:40} {}", k, n);
    }
    let paths: usize = m.paths_vs_plain.values().sum();
    println!("MIRROR built from the mirrored read against the plain read's built State relabelled: differing paths {} (must be 0)", paths);
    for (k, n) in &m.paths_vs_plain {
        println!("  {:40} {}", k, n);
    }
    for (k, n) in m.vs_plain_exempt.iter().filter(|e| e.0 != ingest::gates::state::RELATIVE_AFTER_SWAP) {
        println!("EXEMPTION (mirror against the plain read) {}: differing paths {}", k, n);
    }
    if let Some(n) = m.vs_plain_exempt.get(ingest::gates::state::RELATIVE_AFTER_SWAP) {
        println!("MIRROR against the plain read, {}: equal paths {}", ingest::gates::state::RELATIVE_AFTER_SWAP, n);
    }
    println!("EXEMPTION (mirror options) {}: differing parts {}", ingest::gates::mirrored::TRAP_CONVENTION, m.trap_convention);
    println!("EXEMPTION (mirror options) {}: differing parts {}", ingest::gates::mirrored::IMPRISON_CONVENTION, m.imprison_convention);
    for (k, n) in &m.opt_exempt {
        println!("EXEMPTION (mirror options) {}: differing parts {}", k, n);
    }
    println!("MIRROR decisions where the plain read gave no built State to compare with {} (must be 0)", m.vs_plain_skipped);
    println!("MIRROR mismatches {} (must be 0)", m.mismatches());
    println!("MIRROR read with the mirror flag on the lines as played against the read of the relabelled lines: reads {} differing {} (must be 0)", m.flag_reads, m.flag_differ);
    println!(
        "MIRROR with members never seen completed in roster order: decisions {}; sides with a member the tape did not bring {}",
        m.completed_decisions, m.completed_sides_wrong_member
    );
    for (k, n) in &m.completed_opt_by_field {
        println!("  options {:32} {}", k, n);
    }
    println!("EXEMPTION (mirror, completed members) {}: differing parts {}", ingest::gates::mirrored::TRAP_CONVENTION, m.completed_trap_convention);
    println!("EXEMPTION (mirror, completed members) {}: differing parts {}", ingest::gates::mirrored::IMPRISON_CONVENTION, m.completed_imprison_convention);
    for (k, n) in &m.completed_opt_exempt {
        println!("EXEMPTION (mirror, completed members) {}: differing parts {}", k, n);
    }
    println!("MIRROR completed: options parts differing {} faint counts differing {} (must be 0)", m.completed_opt_by_field.values().sum::<usize>(), m.completed_faints_differ);
}

/// The fixed Shell Bell exemption with its counts: exactly the expected numbers on all the tapes, at most them
/// when only some are read.
fn shell_bell(f: &ingest::gates::follower::FollowCounts, limited: bool) -> bool {
    use ingest::gates::follower::{EXEMPT_SHELL_BELL, SHELL_BELL_ROWS, SHELL_BELL_VIEWS};
    let ok = if limited {
        f.shell_bell_rows <= SHELL_BELL_ROWS && f.shell_bell_views <= SHELL_BELL_VIEWS
    } else {
        f.shell_bell_rows == SHELL_BELL_ROWS && f.shell_bell_views == SHELL_BELL_VIEWS
    };
    let rule = if limited { "at most" } else { "exactly" };
    println!(
        "EXEMPTION {}: rows {} views {} (must be {} {} and {}{})",
        EXEMPT_SHELL_BELL,
        f.shell_bell_rows,
        f.shell_bell_views,
        rule,
        SHELL_BELL_ROWS,
        SHELL_BELL_VIEWS,
        if ok { "" } else { "; FAILS" }
    );
    ok
}
