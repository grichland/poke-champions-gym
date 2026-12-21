//! Measures the speed of the doubles observation on `DoublesEnv`. N games are stepped with the choices of
//! the built-in player `--player`, for half of `--seconds` with the environment alone and for the other
//! half with every pending decision observed (`observe_batch`). The output line gives decisions per second
//! for both, for the observation alone, and the share of the loop's time that the observation takes.
//! `--dump g` instead prints game g's observation at its next `--decisions` decisions, column by column,
//! leaving out the columns that are all zero.
//!
//! Usage: doubles_obs_speed [--games 4096] [--threads 8] [--seed 1] [--seconds 10] [--player random]
//!        [--dump g --decisions 6] [--teams tools/rig/data/doubles/teams.json]
//! The values shown are the defaults.

use env::doubles::observe::DObsBufs;
use env::doubles::{describe, DConfig, DoublesEnv};
use env::teams::{mix, TeamPool};
use obs::doubles::layout::*;
use obs::doubles::DObs;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Prints the observation of game `g` at its pending decision: every row with its ids, the field, the
/// positions, the context and every legal action. Columns that are all zero are left out.
fn dump(e: &DoublesEnv, g: usize) {
    let mut o = Box::<DObs>::default();
    e.observe_game(g, &mut o);
    let s = e.slot(g);
    let p = s.pending;
    println!("== game {} decision {} seat {} {:?} position {} turn {}", g, s.decision, p.seat, p.kind, p.pos, s.views[p.seat as usize].turn);
    let show = |name: &str, t: &[Col], f: &[f32]| {
        let mut parts = Vec::new();
        for c in t {
            let v = &f[c.offset..c.offset + c.size];
            if v.iter().any(|x| *x != 0.0) {
                let txt: Vec<String> = v.iter().map(|x| if *x == 0.0 { "0".into() } else { format!("{:.3}", x) }).collect();
                parts.push(format!("{}=[{}]", c.name, txt.join(" ")));
            }
        }
        println!("  {} {}", name, parts.join(" "));
    };
    for r in 0..N_ROWS {
        let ids = &o.row_ids[r];
        let sp = obs::vocab::species_of(ids[1]).map_or("-", |x| x.id());
        println!(" row {:2} {} ids {:?} last_ids {:?}", r, sp, ids, o.last_ids[r]);
        show("    ", ROW_COLS, &o.rows[r]);
        show("    last", LAST_COLS, &o.last[r]);
    }
    show(" field", FIELD_COLS, &o.field);
    for q in 0..N_POS {
        show(&format!(" pos {} (row {})", q, o.pos_rows[q]), POS_COLS, &o.positions[q]);
    }
    show(" context", CONTEXT_COLS, &o.context);
    println!("  context_ids {:?}", o.context_ids);
    for a in 0..45 {
        if o.mask[a] == 1 {
            show(&format!(" action {:2} {:16} move {}", a, describe(p.kind, a as u16), o.action_ids[a]), ACTION_COLS, &o.actions[a]);
        }
    }
}

fn main() {
    let v: Vec<String> = std::env::args().collect();
    let get = |k: &str| v.iter().position(|a| a == k).and_then(|i| v.get(i + 1)).cloned();
    let games: usize = get("--games").map_or(4096, |x| x.parse().expect("--games"));
    let threads: usize = get("--threads").map_or(8, |x| x.parse().expect("--threads"));
    let seed: u64 = get("--seed").map_or(1, |x| x.parse().expect("--seed"));
    let secs: f64 = get("--seconds").map_or(10.0, |x| x.parse().expect("--seconds"));
    let player = get("--player").unwrap_or_else(|| "random".into());
    let teams = get("--teams").unwrap_or_else(|| "tools/rig/data/doubles/teams.json".into());
    let pool = Arc::new(TeamPool::open(&teams).unwrap_or_else(|e| panic!("{}", e)));
    let mut e = DoublesEnv::new(pool, DConfig { games, seed, max_steps: 300, stop_on_unimplemented: true });
    e.set_threads(threads);
    let mut acts = vec![0u16; games];
    if let Some(g) = get("--dump") {
        let g: usize = g.parse().expect("--dump");
        let n: usize = get("--decisions").map_or(6, |x| x.parse().expect("--decisions"));
        for i in 0..n {
            dump(&e, g);
            e.builtin_actions(&player, mix(seed, i as u64), &mut acts).unwrap();
            e.act(&acts).unwrap();
        }
        return;
    }
    let mut b = DObsBufs::new(games);
    // Steps the games for half of `--seconds` and returns (decisions, seconds, seconds spent observing).
    // It is called once without the observation and once with it.
    let mut run = |observe: bool, e: &mut DoublesEnv, step0: u64| -> (u64, f64, f64) {
        let t0 = Instant::now();
        let (mut decisions, mut obs_time, mut step) = (0u64, Duration::ZERO, step0);
        while t0.elapsed().as_secs_f64() < secs / 2.0 {
            if observe {
                let t = Instant::now();
                e.observe_batch(b.batch(), None).unwrap();
                obs_time += t.elapsed();
            }
            e.builtin_actions(&player, mix(seed, step), &mut acts).unwrap();
            e.act(&acts).unwrap();
            decisions += games as u64;
            step += 1;
        }
        (decisions, t0.elapsed().as_secs_f64(), obs_time.as_secs_f64())
    };
    let (d0, t0, _) = run(false, &mut e, 0);
    let (d1, t1, ob) = run(true, &mut e, 1 << 32);
    println!(
        "doubles observation: {} games, threads {}, player {}: env alone {:.0} decisions/s; with observation {:.0} decisions/s; observation alone {:.0} decisions/s ({:.1} us per decision per thread), {:.0}% of the loop",
        games,
        e.threads(),
        player,
        d0 as f64 / t0,
        d1 as f64 / t1,
        d1 as f64 / ob.max(1e-9),
        ob * 1e6 * e.threads() as f64 / d1 as f64,
        100.0 * ob / t1,
    );
}
