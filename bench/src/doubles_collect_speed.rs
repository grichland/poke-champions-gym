//! Measures the collection speed of the per-seat doubles environment with no network, stepped as a
//! training collector steps it. Each step calls `observe_open` for every game's pending seat into reused
//! arrays, draws one uniformly random legal pair per game from the observed `pair_mask`, calls `act`, then
//! reads `results()`. The draw is counter based (seeded by seed, game and step), so it is the same for any
//! thread count. Environment counters are read once before and once after the counted part.
//! Team preview is answered by the random picker, the default of `DoublesEnv(per_seat=True)` in Python.
//!
//! Usage: doubles_collect_speed [--games-in-flight 512] [--threads 8] [--seed 1] [--seconds 20] [--warmup 3]
//!        [--steps K [--warmup-steps K]] [--teams python/champions_gym/data/teams_doubles.json]
//!        [--ruleset NAME|PATH|none] [--max-steps 1000] [--table] [--out FILE] [--sweep [--max-minutes 9]]
//! A cell is one measurement at one number of games in flight (N) and one thread count. Each cell prints
//! one `key=value` line (`--out` appends it to FILE); `--table` adds a markdown row.
//! `--steps` stops after K counted steps in place of `--seconds`; its warmup is `--warmup-steps` (default 0).
//! `--sweep` runs N = 256, 512, 1024, 2048 at 1, 8 and 16 threads, then N = 512 at 4 and 24 threads, and
//! prints each row as it finishes. It stops before a cell that would pass `--max-minutes` and ends with the
//! finished rows as a table. The exit code is 1 if a game had an engine problem, a draw was illegal or a
//! call failed.
//!
//! Timing: each section boundary reads the clock once and the next section starts at that reading, so the
//! sections (observe, draw, act, results) tile the loop by construction and their shares add up to one.
//! This does not check that the split is right. `seconds` is a separate clock reading taken after the loop
//! ends, so `share_outside` holds only what falls after the last section (the loop exit, a failed call).
//! The draw runs serially on the calling thread at every thread count. `us_draw` is therefore the cost of
//! this tool, not of the environment, and at high thread counts it caps the scaling that the
//! games-per-second figures show.
//!
//! The CPU load figures are read from the Windows system and process times and are 0 on other platforms.

use env::doubles::open::DOpenBufs;
use env::doubles::{DConfig, DCounters, DoublesEnv, N_PAIRS};
use env::ruleset::{GameType, Ruleset, DEFAULT_DOUBLES};
use env::teams::{read_file, TeamPool};
use std::io::Write;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The Windows `FILETIME` layout: a 64-bit count of 100 ns intervals in two halves.
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct FileTime {
    lo: u32,
    hi: u32,
}

impl FileTime {
    /// Returns the value as one 64-bit count of 100 ns intervals.
    fn v(self) -> u64 {
        ((self.hi as u64) << 32) | self.lo as u64
    }
}

/// The Windows `PROCESS_MEMORY_COUNTERS` layout. `cb` is the size of the structure and the other sizes
/// are in bytes.
#[repr(C)]
#[derive(Default)]
struct MemCounters {
    cb: u32,
    faults: u32,
    peak_ws: usize,
    ws: usize,
    peak_paged: usize,
    paged: usize,
    peak_nonpaged: usize,
    nonpaged: usize,
    pagefile: usize,
    peak_pagefile: usize,
}

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn GetSystemTimes(idle: *mut FileTime, kernel: *mut FileTime, user: *mut FileTime) -> i32;
    fn GetProcessTimes(p: isize, c: *mut FileTime, e: *mut FileTime, k: *mut FileTime, u: *mut FileTime) -> i32;
    fn GetCurrentProcess() -> isize;
    fn K32GetProcessMemoryInfo(p: isize, c: *mut MemCounters, cb: u32) -> i32;
}

/// Returns (machine busy time, machine total time, this process's CPU time), each summed over all cores
/// and in 100 ns units. The kernel time that `GetSystemTimes` reports includes the idle time, so the total
/// is kernel plus user and the busy time is the total less the idle time.
#[cfg(windows)]
fn cpu() -> (u64, u64, u64) {
    let (mut i, mut k, mut u) = (FileTime::default(), FileTime::default(), FileTime::default());
    let (mut c, mut e, mut pk, mut pu) = (FileTime::default(), FileTime::default(), FileTime::default(), FileTime::default());
    // SAFETY: every pointer is to a live, writable `FileTime`, which has the layout of `FILETIME`, and
    // the pseudo handle of the current process is always valid.
    unsafe {
        GetSystemTimes(&mut i, &mut k, &mut u);
        GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut pk, &mut pu);
    }
    let total = k.v() + u.v();
    (total - i.v(), total, pk.v() + pu.v())
}

/// CPU times are not read on this platform: all three figures are 0.
#[cfg(not(windows))]
fn cpu() -> (u64, u64, u64) {
    (0, 0, 0)
}

/// Returns this process's working set now and at its peak, in bytes.
#[cfg(windows)]
fn memory() -> (usize, usize) {
    let mut m = MemCounters { cb: std::mem::size_of::<MemCounters>() as u32, ..MemCounters::default() };
    // SAFETY: `m` is a live, writable `MemCounters`, which has the layout of `PROCESS_MEMORY_COUNTERS`,
    // and the size passed is its own size.
    unsafe {
        K32GetProcessMemoryInfo(GetCurrentProcess(), &mut m, m.cb);
    }
    (m.ws, m.peak_ws)
}

/// Returns this process's resident set now and at its peak, in bytes, read from `/proc/self/status`
/// (0 where that file or a field is missing).
#[cfg(not(windows))]
fn memory() -> (usize, usize) {
    let text = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let kb = |key: &str| text.lines().find(|l| l.starts_with(key)).and_then(|l| l.split_whitespace().nth(1)).and_then(|x| x.parse::<usize>().ok()).unwrap_or(0) * 1024;
    (kb("VmRSS:"), kb("VmHWM:"))
}

/// Returns the busy share of the machine's CPU time (0 to 1) over half a second in which this process
/// sleeps.
fn load_now() -> f64 {
    let (b0, a0, _) = cpu();
    std::thread::sleep(Duration::from_millis(500));
    let (b1, a1, _) = cpu();
    if a1 > a0 {
        (b1 - b0) as f64 / (a1 - a0) as f64
    } else {
        0.0
    }
}

/// Returns the SplitMix64 output for the state `x`: a fixed mixing of `x` into 64 well-spread bits.
fn splitmix(x: u64) -> u64 {
    let mut z = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Writes one uniformly random legal pair per game into `acts`, chosen from the game's observed pair mask
/// (`N_PAIRS` bytes per game, nonzero = legal). The draw of game g at step s uses
/// `splitmix(splitmix(splitmix(seed) ^ g) ^ s)`. Returns the number of games with no legal pair; such a
/// game gets pair 0 and counts as an illegal draw.
fn draw(masks: &[u8], seed: u64, step: u64, acts: &mut [u16]) -> u64 {
    let base = splitmix(seed);
    let mut illegal = 0;
    for (g, a) in acts.iter_mut().enumerate() {
        let m = &masks[g * N_PAIRS..(g + 1) * N_PAIRS];
        let k = m.iter().filter(|x| **x != 0).count() as u64;
        if k == 0 {
            illegal += 1;
            *a = 0;
            continue;
        }
        let h = splitmix(splitmix(base ^ g as u64) ^ step);
        let mut pick = ((h >> 32) * k) >> 32;
        for (i, x) in m.iter().enumerate() {
            if *x != 0 {
                if pick == 0 {
                    *a = i as u16;
                    break;
                }
                pick -= 1;
            }
        }
    }
    illegal
}

/// Returns the bytes that one game's open observation writes: the eleven observation arrays and the
/// per-game batch entries.
fn obs_bytes() -> usize {
    let b = DOpenBufs::new(1);
    std::mem::size_of_val(&b.rows[..])
        + std::mem::size_of_val(&b.row_ids[..])
        + std::mem::size_of_val(&b.field[..])
        + std::mem::size_of_val(&b.positions[..])
        + std::mem::size_of_val(&b.pos_rows[..])
        + std::mem::size_of_val(&b.last[..])
        + std::mem::size_of_val(&b.last_ids[..])
        + std::mem::size_of_val(&b.context[..])
        + std::mem::size_of_val(&b.actions[..])
        + std::mem::size_of_val(&b.action_ids[..])
        + std::mem::size_of_val(&b.pair_mask[..])
        + std::mem::size_of_val(&b.seat[..])
        + std::mem::size_of_val(&b.kind[..])
        + std::mem::size_of_val(&b.slot[..])
        + std::mem::size_of_val(&b.episode[..])
        + std::mem::size_of_val(&b.decision[..])
        + std::mem::size_of_val(&b.turn[..])
        + std::mem::size_of_val(&b.pending[..])
        + std::mem::size_of_val(&b.has_decision[..])
}

/// The settings of one measurement: `n` games in flight on `threads` threads. The counted part lasts
/// `seconds` after `warmup` seconds, or `steps` steps after `warmup_steps` steps when `steps` is set.
#[derive(Clone, Copy)]
struct Cell {
    n: usize,
    threads: usize,
    seed: u64,
    max_steps: u32,
    seconds: f64,
    warmup: f64,
    steps: Option<u64>,
    warmup_steps: u64,
}

/// The figures of the counted part of one cell. `wall` is in seconds, `t` holds the seconds spent in each
/// of `SECTIONS`, and `load_start`, `busy` and `mine` are shares of the machine's CPU time (0 to 1).
#[derive(Default)]
struct Row {
    n: usize,
    threads: usize,
    wall: f64,
    steps: u64,
    finished: u64,
    games_counter: u64,
    /// The environment's count of every game that ended, including the unasked ones (games that ended
    /// before their first asked decision).
    games_all: u64,
    asked: u64,
    seen: u64,
    turns: u64,
    truncated: u64,
    unasked: u64,
    problems: u64,
    refusals: u64,
    illegal: u64,
    t: [f64; 4],
    bytes: u64,
    ws: usize,
    peak_ws: usize,
    cpus: usize,
    load_start: f64,
    busy: f64,
    mine: f64,
    error: Option<String>,
}

/// The timed sections of one step, in the order they run.
const SECTIONS: [&str; 4] = ["observe", "draw", "act", "results"];

/// Returns the total number of engine problems the counters hold.
fn problems(c: &DCounters) -> u64 {
    c.problems.counts.values().sum()
}

/// Runs one cell and returns its row, or None when the deadline `stop` passes first (the row is not
/// finished). A failed environment call ends the cell and is reported in the row's `error`.
fn run_cell(pool: &Arc<TeamPool>, c: Cell, stop: Option<Instant>) -> Option<Row> {
    let mut row = Row { n: c.n, threads: c.threads, cpus: std::thread::available_parallelism().map_or(0, |x| x.get()), ..Row::default() };
    row.load_start = load_now();
    let cfg = DConfig { games: c.n, seed: c.seed, max_steps: c.max_steps, stop_on_unimplemented: true };
    let mut env = match DoublesEnv::new_per_seat(pool.clone(), cfg, ["random", "random"]) {
        Ok(e) => e,
        Err(e) => {
            row.error = Some(e);
            return Some(row);
        }
    };
    env.set_threads(c.threads);
    let mut bufs = DOpenBufs::new(c.n);
    let mut acts = vec![0u16; c.n];
    let per_obs = obs_bytes() as u64;
    let mut step = 0u64;
    // Warmup: the same steps as the counted loop below, not counted.
    let w0 = Instant::now();
    loop {
        let done = match c.steps {
            Some(_) => step >= c.warmup_steps,
            None => w0.elapsed().as_secs_f64() >= c.warmup,
        };
        if done {
            break;
        }
        if stop.is_some_and(|s| Instant::now() >= s) {
            return None;
        }
        if let Err(e) = env.observe_open(None, bufs.batch(), Some(c.threads)) {
            row.error = Some(e);
            return Some(row);
        }
        row.illegal += draw(&bufs.pair_mask, c.seed, step, &mut acts);
        if let Err(e) = env.act(&acts) {
            row.error = Some(e);
            return Some(row);
        }
        step += 1;
    }
    let before = env.counters.clone();
    let done0 = env.games_done;
    let (b0, a0, p0) = cpu();
    let start = Instant::now();
    let mut clock = start;
    let lap = |acc: &mut f64, clock: &mut Instant| {
        let now = Instant::now();
        *acc += (now - *clock).as_secs_f64();
        *clock = now;
    };
    let mut t = [0.0f64; 4];
    loop {
        let done = match c.steps {
            Some(k) => row.steps >= k,
            None => (clock - start).as_secs_f64() >= c.seconds,
        };
        if done {
            break;
        }
        if stop.is_some_and(|s| clock >= s) {
            return None;
        }
        if let Err(e) = env.observe_open(None, bufs.batch(), Some(c.threads)) {
            row.error = Some(e);
            break;
        }
        lap(&mut t[0], &mut clock);
        row.seen += bufs.has_decision.iter().map(|x| *x as u64).sum::<u64>();
        row.illegal += draw(&bufs.pair_mask, c.seed, step, &mut acts);
        lap(&mut t[1], &mut clock);
        if let Err(e) = env.act(&acts) {
            row.error = Some(e);
            break;
        }
        lap(&mut t[2], &mut clock);
        for r in env.results().iter().filter(|r| r.done) {
            row.finished += 1;
            row.turns += r.turns as u64;
            row.truncated += r.truncated as u64;
        }
        lap(&mut t[3], &mut clock);
        step += 1;
        row.steps += 1;
    }
    row.wall = start.elapsed().as_secs_f64();
    let (b1, a1, p1) = cpu();
    let after = &env.counters;
    row.t = t;
    row.asked = after.asked - before.asked;
    row.games_counter = env.games_done - done0;
    row.unasked = after.unasked - before.unasked;
    row.problems = problems(after) - problems(&before);
    row.refusals = after.refusals - before.refusals;
    row.bytes = per_obs * c.n as u64 * row.steps;
    (row.ws, row.peak_ws) = memory();
    if a1 > a0 {
        row.busy = (b1 - b0) as f64 / (a1 - a0) as f64;
        row.mine = (p1 - p0) as f64 / (a1 - a0) as f64;
    }
    row.games_all = after.games - before.games;
    Some(row)
}

/// Returns `a / b`, or 0 when `b` is not positive.
fn ratio(a: f64, b: f64) -> f64 {
    if b > 0.0 {
        a / b
    } else {
        0.0
    }
}

/// Formats a row as one `key=value` line. `us_*` are microseconds per asked decision and `share_*` are
/// shares of the wall time.
fn line(r: &Row, seed: u64) -> String {
    let d = r.asked as f64;
    let gps = ratio(r.finished as f64, r.wall);
    let mut s = format!(
        "tool=doubles_collect_speed n={} threads={} seed={} seconds={:.3} steps={} games={} games_counter={} games_all={} asked={} seen={} asked_per_game={:.2} decisions_per_s={:.0} games_per_s={:.1} s_per_9000_games={:.2} turns_mean={:.2} truncated={} unasked={} problems={} refusals={} illegal={}",
        r.n,
        r.threads,
        seed,
        r.wall,
        r.steps,
        r.finished,
        r.games_counter,
        r.games_all,
        r.asked,
        r.seen,
        ratio(d, r.finished as f64),
        ratio(d, r.wall),
        gps,
        ratio(9000.0, gps),
        ratio(r.turns as f64, r.finished as f64),
        r.truncated,
        r.unasked,
        r.problems,
        r.refusals,
        r.illegal,
    );
    for (i, name) in SECTIONS.iter().enumerate() {
        s += &format!(" us_{}={:.3}", name, ratio(r.t[i] * 1e6, d));
    }
    for (i, name) in SECTIONS.iter().enumerate() {
        s += &format!(" share_{}={:.4}", name, ratio(r.t[i], r.wall));
    }
    s += &format!(
        " share_outside={:.4} bytes_per_step={} bytes_per_decision={:.0} ws_mb={:.1} peak_ws_mb={:.1} cpus={} load_start={:.3} cpu_busy={:.3} cpu_this_process={:.3} cpu_other_load={:.3}",
        ratio(r.wall - r.t.iter().sum::<f64>(), r.wall).max(0.0),
        if r.steps > 0 { r.bytes / r.steps } else { 0 },
        ratio(r.bytes as f64, d),
        r.ws as f64 / 1048576.0,
        r.peak_ws as f64 / 1048576.0,
        r.cpus,
        r.load_start,
        r.busy,
        r.mine,
        (r.busy - r.mine).max(0.0),
    );
    if let Some(e) = &r.error {
        s += &format!(" error={:?}", e);
    }
    s
}

/// The header of the markdown table whose rows `table_row` formats.
const HEADER: &str = "| N | T | steps | games | asked | asked/game | decisions/s | games/s | s per 9,000 games | turns | truncated | unasked | problems | us observe | us draw | us act | us results | % observe | % draw | % act | % results | % outside | MB/step | bytes/decision | peak WS MB | cpus | load start |\n|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|";

/// Formats a row as one line of the markdown table under `HEADER`.
fn table_row(r: &Row) -> String {
    let d = r.asked as f64;
    let gps = ratio(r.finished as f64, r.wall);
    let us = |i: usize| ratio(r.t[i] * 1e6, d);
    let pc = |x: f64| 100.0 * ratio(x, r.wall);
    format!(
        "| {} | {} | {} | {} | {} | {:.2} | {:.0} | {:.1} | {:.2} | {:.2} | {} | {} | {} | {:.2} | {:.2} | {:.2} | {:.2} | {:.1} | {:.1} | {:.1} | {:.1} | {:.2} | {:.1} | {:.0} | {:.0} | {} | {:.2} |",
        r.n,
        r.threads,
        r.steps,
        r.finished,
        r.asked,
        ratio(d, r.finished as f64),
        ratio(d, r.wall),
        gps,
        ratio(9000.0, gps),
        ratio(r.turns as f64, r.finished as f64),
        r.truncated,
        r.unasked,
        r.problems,
        us(0),
        us(1),
        us(2),
        us(3),
        pc(r.t[0]),
        pc(r.t[1]),
        pc(r.t[2]),
        pc(r.t[3]),
        pc(r.wall - r.t.iter().sum::<f64>()).max(0.0),
        ratio(r.bytes as f64, r.steps as f64) / 1048576.0,
        ratio(r.bytes as f64, d),
        r.peak_ws as f64 / 1048576.0,
        r.cpus,
        r.load_start,
    )
}

fn main() {
    let v: Vec<String> = std::env::args().collect();
    let get = |k: &str| v.iter().position(|a| a == k).and_then(|i| v.get(i + 1)).cloned();
    let has = |k: &str| v.iter().any(|a| a == k);
    if has("--help") || has("-h") {
        println!("{}", include_str!("doubles_collect_speed.rs").lines().take_while(|l| l.starts_with("//!")).map(|l| l.trim_start_matches("//!").trim_start()).collect::<Vec<_>>().join("\n"));
        return;
    }
    let num = |k: &str, d: f64| get(k).map_or(d, |x| x.parse().unwrap_or_else(|_| panic!("{}: a number", k)));
    let cell = Cell {
        n: num("--games-in-flight", 512.0) as usize,
        threads: num("--threads", 8.0) as usize,
        seed: get("--seed").map_or(1, |x| x.parse().expect("--seed")),
        max_steps: num("--max-steps", 1000.0) as u32,
        seconds: num("--seconds", 20.0),
        warmup: num("--warmup", 3.0),
        steps: get("--steps").map(|x| x.parse().expect("--steps")),
        warmup_steps: get("--warmup-steps").map_or(0, |x| x.parse().expect("--warmup-steps")),
    };
    assert!(cell.n >= 1, "--games-in-flight: at least 1");
    let teams = get("--teams").unwrap_or_else(|| "python/champions_gym/data/teams_doubles.json".into());
    let rs = match get("--ruleset").as_deref().unwrap_or(DEFAULT_DOUBLES) {
        "none" => None,
        name => {
            let r = Ruleset::load(name).unwrap_or_else(|e| panic!("{}", e));
            r.require(GameType::Doubles).unwrap_or_else(|e| panic!("{}", e));
            Some(Arc::new(r))
        }
    };
    let text = read_file(&teams).unwrap_or_else(|e| panic!("{}", e));
    let pool = TeamPool::read_under(&text, rs).unwrap_or_else(|e| panic!("{}", e));
    if !pool.errors.is_empty() {
        eprintln!("warning: {}: {}", teams, pool.dropped_message());
    }
    let pool = Arc::new(pool.at_least_two().unwrap_or_else(|e| panic!("{}", e)));
    let table = has("--table");
    let out = get("--out");
    let emit = |s: &str| {
        println!("{}", s);
        if let Some(f) = &out {
            let mut fh = std::fs::OpenOptions::new().create(true).append(true).open(f).expect("--out");
            writeln!(fh, "{}", s).expect("--out");
        }
    };
    let mut bad = false;
    if !has("--sweep") {
        let r = run_cell(&pool, cell, None).expect("a cell without a deadline finishes");
        bad |= r.problems > 0 || r.illegal > 0 || r.error.is_some();
        emit(&line(&r, cell.seed));
        if table {
            println!("{}\n{}", HEADER, table_row(&r));
        }
        std::process::exit(bad as i32);
    }
    let max = num("--max-minutes", 9.0) * 60.0;
    let t0 = Instant::now();
    let stop = t0 + Duration::from_secs_f64(max);
    let mut cells: Vec<(usize, usize)> = [256, 512, 1024, 2048].iter().flat_map(|&n| [1, 8, 16].map(|t| (n, t))).collect();
    cells.extend([(512, 4), (512, 24)]);
    let mut rows = Vec::new();
    let mut header = false;
    for (i, &(n, t)) in cells.iter().enumerate() {
        // The time a cell needs: half a second of load reading, the warmup and the counted part, with a
        // 5 s margin for building the games.
        let need = 0.5 + cell.warmup + cell.seconds + 5.0;
        if cell.steps.is_none() && t0.elapsed().as_secs_f64() + need > max {
            println!("stopped before cell {} of {} (--max-minutes {})", i + 1, cells.len(), max / 60.0);
            break;
        }
        let Some(r) = run_cell(&pool, Cell { n, threads: t, ..cell }, Some(stop)) else {
            println!("stopped inside cell {} of {} (--max-minutes {}); not counted", i + 1, cells.len(), max / 60.0);
            break;
        };
        bad |= r.problems > 0 || r.illegal > 0 || r.error.is_some();
        emit(&line(&r, cell.seed));
        if table {
            if !header {
                println!("{}", HEADER);
                header = true;
            }
            println!("{}", table_row(&r));
        }
        rows.push(r);
    }
    println!("finished {} of {} cells in {:.0} s", rows.len(), cells.len(), t0.elapsed().as_secs_f64());
    println!("{}", HEADER);
    for r in &rows {
        println!("{}", table_row(r));
    }
    std::process::exit(bad as i32);
}
