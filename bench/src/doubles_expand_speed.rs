//! Measures the time and memory of `expand` per call: tables of K x K pairs (K = 4, 8, 16) over 16 and 64
//! games, and depth 2 (3 x 3 inside every live cell of an 8 x 8 table), at each thread count of
//! `--threads`. Every game is first played four random decisions in. Every game at a turn decision then
//! gets K candidates a seat (its legal pairs in a seeded random order, repeated when it has fewer than K),
//! so each such game makes K x K cells.
//!
//! Each output line gives, per call: the number of cells; milliseconds for the copy, for the play and for
//! one seat's observation of every cell (`observe_open` into arrays allocated outside the timing), and the
//! same in microseconds per cell; bytes per cell as built (`size_of::<DSlot>()`, its boxed open views and
//! the heap of its rows) with the share of the closed views (`DSlot::views`) in it; the estimate
//! `cell_bytes` that the byte limit uses; and megabytes per call for the cells and for one seat's
//! observations. Each time is the median of the calls made in about `--seconds` (at least 3 and at most
//! 200 calls).
//!
//! Usage: doubles_expand_speed [--seconds 0.5] [--seed 1] [--teams python/champions_gym/data/teams_doubles.json]
//!        [--ruleset NAME|PATH|none] [--threads 1,16]
//! The values shown are the defaults. `--ruleset` defaults to the built-in doubles ruleset.

use env::doubles::cells::{cell_bytes, DCells};
use env::doubles::open::DOpenBufs;
use env::doubles::{layout, DConfig, DKind, DSlot, DoublesEnv, N_PAIRS};
use env::ruleset::{GameType, Ruleset, DEFAULT_DOUBLES};
use env::teams::{mix, read_file, TeamPool};
use obs::doubles::open::LENS;
use players::doubles::view::DView;
use players::Rng;
use std::mem::size_of;
use std::sync::Arc;
use std::time::Instant;

/// Returns the legal pair indices of `seat` in game `s`, in ascending order.
fn legal(s: &DSlot, seat: usize) -> Vec<u16> {
    let m = layout::pair_mask(&s.truth[seat]);
    (0..N_PAIRS as u16).filter(|&p| m[p as usize]).collect()
}

/// Returns `k` candidates: the legal pairs `l` in a random order, repeated from the start when there are
/// fewer than `k`.
fn cands(rng: &mut Rng, l: &[u16], k: usize) -> Vec<i32> {
    let mut v = l.to_vec();
    for i in (1..v.len()).rev() {
        v.swap(i, rng.below(i + 1));
    }
    (0..k).map(|i| v[i % v.len()] as i32).collect()
}

/// Returns the candidate tables of seat 0 and seat 1: a row of `k` candidates for every game (or cell)
/// that is not done and is at a turn decision, and a row of -1 for every other one.
fn table(slots: &[&DSlot], done: &[u8], k: usize, seed: u64) -> (Vec<i32>, Vec<i32>) {
    let n = slots.len();
    let (mut p0, mut p1) = (vec![-1i32; n * k], vec![-1i32; n * k]);
    for (g, s) in slots.iter().enumerate() {
        if done[g] != 0 || s.pending.kind != DKind::Turn {
            continue;
        }
        let mut rng = Rng::new(mix(seed, g as u64));
        p0[g * k..(g + 1) * k].copy_from_slice(&cands(&mut rng, &legal(s, 0), k));
        p1[g * k..(g + 1) * k].copy_from_slice(&cands(&mut rng, &legal(s, 1), k));
    }
    (p0, p1)
}

/// Returns the mean bytes per cell as built (the slot, its boxed open views and the heap of its rows) and
/// the share of that taken by one pair of views. Both are 0 for an empty table.
fn bytes(c: &DCells) -> (f64, f64) {
    if c.is_empty() {
        return (0.0, 0.0);
    }
    let mut total = 0usize;
    for k in 0..c.len() {
        let s = c.slot(k);
        total += size_of::<DSlot>() + s.open_views.as_ref().map_or(0, |_| size_of::<[DView; 2]>()) + (s.rows.capacity() + s.act_rows.capacity()) * size_of::<cg_engine::sim::Row>();
    }
    let per = total as f64 / c.len() as f64;
    (per, size_of::<[DView; 2]>() as f64 / per)
}

/// Sorts `v` and returns its median (the upper middle value for an even length).
fn median(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

/// The figures of one output line: the number of cells, the median milliseconds of the copy, the play and
/// one seat's observation, the bytes per cell (`per`) and the share of the closed views in it (`closed`).
struct Row {
    cells: usize,
    copy_ms: f64,
    play_ms: f64,
    obs_ms: f64,
    per: f64,
    closed: f64,
}

/// Calls `make` for about `seconds` (at least 3 and at most 200 calls) and times seat 0's observation of
/// each result. `make` builds a fresh table of cells and returns it with its copy and play times in
/// milliseconds.
fn measure(seconds: f64, make: &dyn Fn() -> (DCells, f64, f64)) -> Row {
    let (mut cp, mut pl, mut ob) = (Vec::new(), Vec::new(), Vec::new());
    let t0 = Instant::now();
    let mut last = None;
    while cp.len() < 3 || t0.elapsed().as_secs_f64() < seconds {
        let (c, copy, play) = make();
        let mut b = DOpenBufs::new(c.len());
        let t = Instant::now();
        c.observe_open(Some(0), b.batch(), None).expect("observe_open");
        ob.push(t.elapsed().as_secs_f64() * 1e3);
        cp.push(copy);
        pl.push(play);
        last = Some(c);
        if cp.len() >= 200 {
            break;
        }
    }
    let c = last.expect("a call");
    let (per, closed) = bytes(&c);
    Row { cells: c.len(), copy_ms: median(&mut cp), play_ms: median(&mut pl), obs_ms: median(&mut ob), per, closed }
}

/// Prints one `key=value` line for the table named `what`. The bytes of one seat's observation of a cell
/// are computed from the array lengths in `LENS` and the sizes of the per-cell batch entries.
fn print(what: &str, games: usize, threads: usize, r: &Row) {
    let us = |ms: f64| if r.cells == 0 { 0.0 } else { ms * 1e3 / r.cells as f64 };
    let obs_bytes: usize = LENS.iter().zip([4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 1]).map(|(l, b)| l * b).sum::<usize>() + 1 + 1 + 4 + 8 + 8 + 2 + 1 + 1;
    println!(
        "table={} games={} threads={} cells={} ms_copy={:.3} ms_play={:.3} ms_obs_one_seat={:.3} ms_call={:.3} us_cell_copy={:.2} us_cell_play={:.2} us_cell_obs={:.2} bytes_cell={:.0} closed_views_share={:.3} bytes_cell_estimate={} mb_cells={:.1} mb_obs_one_seat={:.1}",
        what,
        games,
        threads,
        r.cells,
        r.copy_ms,
        r.play_ms,
        r.obs_ms,
        r.copy_ms + r.play_ms + r.obs_ms,
        us(r.copy_ms),
        us(r.play_ms),
        us(r.obs_ms),
        r.per,
        r.closed,
        cell_bytes(),
        r.per * r.cells as f64 / (1 << 20) as f64,
        (obs_bytes * r.cells) as f64 / (1 << 20) as f64
    );
}

fn main() {
    let v: Vec<String> = std::env::args().collect();
    let get = |k: &str| v.iter().position(|a| a == k).and_then(|i| v.get(i + 1)).cloned();
    let seconds: f64 = get("--seconds").map_or(0.5, |x| x.parse().expect("--seconds"));
    let seed: u64 = get("--seed").map_or(1, |x| x.parse().expect("--seed"));
    let threads: Vec<usize> = get("--threads").unwrap_or_else(|| "1,16".into()).split(',').map(|x| x.parse().expect("--threads")).collect();
    let teams = get("--teams").unwrap_or_else(|| "python/champions_gym/data/teams_doubles.json".into());
    let given = get("--ruleset");
    let ruleset = given.clone().unwrap_or_else(|| DEFAULT_DOUBLES.into());
    // The first output line names a ruleset only when one was given, and says "default" otherwise.
    let shown = given.unwrap_or_else(|| "default".into());
    let rs = match ruleset.as_str() {
        "none" => None,
        n => {
            let r = Ruleset::load(n).unwrap_or_else(|e| panic!("{}", e));
            r.require(GameType::Doubles).unwrap_or_else(|e| panic!("{}", e));
            Some(Arc::new(r))
        }
    };
    let pool = TeamPool::read_under(&read_file(&teams).unwrap_or_else(|e| panic!("{}", e)), rs).unwrap_or_else(|e| panic!("{}", e));
    let pool = Arc::new(pool.at_least_two().unwrap_or_else(|e| panic!("{}", e)));
    println!("doubles_expand_speed {} ruleset {} seed {} size_of_DSlot={} size_of_open_views={} size_of_closed_views={} size_of_State={}", teams, shown, seed, size_of::<DSlot>(), size_of::<[DView; 2]>(), size_of::<[DView; 2]>(), size_of::<cg_engine::sim::state::State>());
    let t_all = Instant::now();
    for &games in &[16usize, 64] {
        let mut env = DoublesEnv::new_per_seat(pool.clone(), DConfig { games, seed, max_steps: 1000, stop_on_unimplemented: true }, ["random", "random"]).expect("an environment");
        // Play four decisions first, so that the tables are not all at turn 1.
        for call in 0..4u64 {
            let acts: Vec<u16> = (0..games)
                .map(|g| {
                    let s = env.slot(g);
                    let l = legal(s, s.pending.seat as usize);
                    l[Rng::new(mix(mix(seed, call), g as u64)).below(l.len())]
                })
                .collect();
            env.act(&acts).expect("act");
        }
        for &t in &threads {
            env.set_threads(t);
            let slots: Vec<&DSlot> = (0..games).map(|g| env.slot(g)).collect();
            let none = vec![0u8; games];
            for k in [4usize, 8, 16] {
                let (p0, p1) = table(&slots, &none, k, mix(seed, k as u64));
                let r = measure(seconds, &|| {
                    let c = env.expand(&p0, &p1, k, k, seed).expect("expand");
                    let (a, b) = c.made_in();
                    (c, a.as_secs_f64() * 1e3, b.as_secs_f64() * 1e3)
                });
                print(&format!("{}x{}", k, k), games, t, &r);
            }
            // Depth 2: a 3 x 3 table inside every live cell (at a turn decision) of an 8 x 8 table.
            let (p0, p1) = table(&slots, &none, 8, mix(seed, 8));
            let child = env.expand(&p0, &p1, 8, 8, seed).expect("expand");
            let cs: Vec<&DSlot> = (0..child.len()).map(|c| child.slot(c)).collect();
            let (q0, q1) = table(&cs, child.done(), 3, mix(seed, 3));
            let r = measure(seconds, &|| {
                let c = child.expand(&q0, &q1, 3, 3, seed ^ 2).expect("expand at depth 2");
                let (a, b) = c.made_in();
                (c, a.as_secs_f64() * 1e3, b.as_secs_f64() * 1e3)
            });
            print("3x3 in 8x8", games, t, &r);
        }
    }
    eprintln!("doubles_expand_speed: {:.1} s", t_all.elapsed().as_secs_f64());
}
