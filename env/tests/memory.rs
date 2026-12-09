//! The memory bound of lookahead with a scorer (`memory_mb`, contracts/SCORER.md section 2.1 step 10),
//! measured by counting every allocation of this test binary: a kept leaf's bytes stay under `KEPT_BYTES`;
//! a decision's peak stays under the search's own estimate (`notes.search.budget.memory_estimated_mb`) and
//! under `memory_mb`, the levels that would not fit pruned or dropped and the first call's lowest-weight
//! worlds left out, noted and counted, the same cuts on any number of threads; a player that serves many games does not grow. The tests take turns (one lock):
//! the counts are the whole process's.

mod common;

use battle::{Battle, ReqKind};
use env::lookahead::{Config, LookaheadPlayer, KEPT_BYTES};
use env::scorer::{leaf, root_views_in, world_team, Material};
use players::Player;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;

/// The system allocator, counting the bytes allocated now and the most since `reset`.
struct Counting;

static NOW: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

fn grew(by: usize) {
    let now = NOW.fetch_add(by, Relaxed) + by;
    PEAK.fetch_max(now, Relaxed);
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = System.alloc(l);
        if !p.is_null() {
            grew(l.size());
        }
        p
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        let p = System.alloc_zeroed(l);
        if !p.is_null() {
            grew(l.size());
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        System.dealloc(p, l);
        NOW.fetch_sub(l.size(), Relaxed);
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        // counted as the allocator may do it: the new block beside the old one, then the old one freed
        let q = System.realloc(p, l, new);
        if !q.is_null() {
            grew(new);
            NOW.fetch_sub(l.size(), Relaxed);
        }
        q
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

/// One test at a time: the counts are the process's.
static ONE: Mutex<()> = Mutex::new(());

/// The bytes allocated now, the peak restarted from here.
fn reset() -> usize {
    let n = NOW.load(Relaxed);
    PEAK.store(n, Relaxed);
    n
}

fn peak() -> usize {
    PEAK.load(Relaxed)
}

const MB: f64 = 1048576.0;

/// Every turn and replace Battle (more than one legal action) of `games` games of tower against max damage.
fn battles(games: u64, seed: u64) -> Vec<(Battle, ReqKind)> {
    use env::batch::preview_action;
    use env::teams::TeamMode;
    use env::{BatchEnv, EnvConfig, Picker, RequestKind};
    let cfg = EnvConfig { games: 1, seed, team_mode: TeamMode::AsGiven, max_steps: 1000, checks: false, keep_records: false, auto_locked: true, replace_before_rows: true, pickers: [Picker::Manual; 2] };
    let mut env = BatchEnv::new(std::sync::Arc::new(common::pool()), cfg);
    let mut ps = [env::builtin::by_name("tower").unwrap(), env::builtin::by_name("max_damage").unwrap()];
    let mut out = vec![];
    let mut rng = players::Rng::new(seed);
    let mut lg = Vec::new();
    while env.games_done < games {
        let p = env.pending(0);
        let seat = p.seat as usize;
        let b = *env.battle(0, seat);
        let act = match p.kind {
            RequestKind::Preview => preview_action(ps[seat].teampreview(&b, &mut rng)).unwrap(),
            k => {
                let rk = if k == RequestKind::Replace { ReqKind::Replace } else { ReqKind::Turn };
                if seat == 0 && battle::legal(&b, rk).count() > 1 {
                    out.push((b, rk));
                }
                ps[seat].choose_move(&b, rk, &mut rng) as u16
            }
        };
        env.legal_actions(0, &mut lg);
        env.act(&[if lg.contains(&act) { act } else { lg[0] }]).unwrap();
    }
    out
}

fn mk(name: &str) -> LookaheadPlayer {
    LookaheadPlayer::with_scorer(Config::parse(name).unwrap(), Box::new(Material::default())).unwrap()
}

#[test]
fn the_option() {
    let d = Config::default();
    assert_eq!(d.memory_mb, env::lookahead::default_memory_mb());
    if std::env::var("CG_LOOKAHEAD_MEMORY_MB").is_err() {
        assert_eq!(d.memory_mb, env::lookahead::DEFAULT_MEMORY_MB);
    }
    assert_eq!(Config::parse("lookahead@memory_mb=0").unwrap().memory_mb, 0);
    assert_eq!(Config::parse("lookahead@memory_mb=1500").unwrap().memory_mb, 1500);
    for bad in ["memory_mb=-1", "memory_mb=x", "memory_mb=1048577"] {
        let e = Config::check(&format!("lookahead@{}", bad)).unwrap_err();
        assert!(e.contains("memory_mb"), "{}: {}", bad, e);
    }
}

/// A leaf kept for a deeper search (its State and our Views, boxed as the search keeps them) holds at most
/// `KEPT_BYTES`, over every leaf one step from the roots of a few games' decisions.
#[test]
fn a_kept_leaf() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let bs = battles(3, 41);
    let mut p = mk("lookahead@depth=1,worlds=1,budget_ms=0,threads=1");
    let (mut n, mut most, mut sum) = (0usize, 0usize, 0usize);
    for (k, (b, kind)) in bs.iter().enumerate() {
        let Ok(an) = p.analyse(b, *kind, k as u64) else { continue };
        let r = &an.runs[0];
        let guesses: Vec<_> = r.members.iter().map(|m| m.guess.clone()).collect();
        let (team, picks) = world_team(b, &guesses).unwrap();
        let root = root_views_in(b, *kind, &r.state, &team, picks, false);
        let bo = env::batch::battle_options(b, if *kind == ReqKind::Replace { cg_engine::sim::Kind::Replace } else { cg_engine::sim::Kind::Turn });
        let mut rows = Vec::new();
        for &a in &an.actions {
            let ca = env::batch::choice_of(&bo, a as u16);
            for (j, &c) in r.theirs.iter().enumerate() {
                let before = NOW.load(Relaxed);
                let Ok(x) = leaf(&root, &r.state, [ca, c], j as u64, &mut rows) else { continue };
                let kept = Box::new(x);
                let bytes = NOW.load(Relaxed) - before;
                drop(kept);
                n += 1;
                sum += bytes;
                most = most.max(bytes);
            }
        }
    }
    println!("kept leaves: {}, mean {} bytes, most {} (KEPT_BYTES {})", n, sum / n.max(1), most, KEPT_BYTES);
    assert!(n > 200, "{}", n);
    assert!(most <= KEPT_BYTES, "{} > {}", most, KEPT_BYTES);
}

/// Per decision: the peak allocated while it is searched beyond what was allocated before.
fn measured(p: &mut LookaheadPlayer, b: &Battle, kind: ReqKind, seed: u64) -> Option<(f64, env::lookahead::Analysis)> {
    let base = reset();
    let an = p.analyse(b, kind, seed).ok()?;
    let used = (peak() - base) as f64 / MB;
    Some((used, an))
}

/// Without a bound the search's estimated peak is above what it really took, in every decision of a few
/// games, for wide and deep trees on one and two threads (Material: no scorer's share).
#[test]
fn the_estimate_holds() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let bs = battles(3, 7);
    for name in [
        "lookahead@depth=2,worlds=6,budget_ms=0,threads=1,memory_mb=0",
        "lookahead@depth=3,worlds=6,budget_ms=0,threads=2,memory_mb=0,keeptheirs=14,mass=1,keepswitches=1",
        "lookahead@depth=3,worlds=1,budget_ms=0,threads=1,memory_mb=0,keepours=11,keeptheirs=14,mass=1",
    ] {
        let mut p = mk(name);
        let (mut n, mut worst, mut most) = (0usize, 0f64, 0f64);
        for (k, (b, kind)) in bs.iter().enumerate().step_by(2) {
            let Some((used, an)) = measured(&mut p, b, *kind, k as u64) else { continue };
            let sd = an.scored.as_ref().unwrap();
            let est = sd.budget.memory_estimated_mb;
            assert!(sd.budget.cut.is_none() && sd.budget.worlds_left_out == 0, "{}", name);
            // the fixed part (the worlds, their States, the Analysis) is not estimated: 2 MiB
            assert!(used <= est + 2.0, "{} decision {}: used {:.2} MiB, estimated {:.2} ({} positions)", name, k, used, est, sd.positions);
            n += 1;
            worst = worst.max(used / est.max(1e-9));
            most = most.max(used);
        }
        println!("{}: {} decisions, most {:.1} MiB, used / estimated at most {:.2}", name, n, most, worst);
        assert!(n >= 10, "{}", n);
    }
}

/// With a bound the peak stays under it: the levels that would not fit are pruned or dropped and the first
/// call's lowest-weight worlds left out, `notes.search.budget` says so (`cut_reason` "memory") and `scorer_memory`
/// counts it; the search still answers.
#[test]
fn the_bound_holds() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    // four games (three to 0.9.0.dev16: on 0.9.0.dev17's shipped pool they give the first bound 7 decisions)
    let bs = battles(4, 11);
    for (name, cap) in [
        ("lookahead@depth=4,worlds=8,budget_ms=0,threads=2,keeptheirs=14,mass=1,keepswitches=1,memory_mb=48", 48.0),
        ("lookahead@depth=3,worlds=24,budget_ms=0,threads=1,keepours=11,keeptheirs=14,mass=1,memory_mb=24", 24.0),
        ("lookahead@depth=2,worlds=64,samples=16,budget_ms=0,threads=2,memory_mb=96", 96.0),
    ] {
        let mut p = mk(name);
        let (mut n, mut cut, mut left, mut most) = (0usize, 0usize, 0usize, 0f64);
        for (k, (b, kind)) in bs.iter().enumerate().step_by(2) {
            let Some((used, an)) = measured(&mut p, b, *kind, k as u64) else { continue };
            let sd = an.scored.as_ref().unwrap();
            let bn = &sd.budget;
            // the fixed part (the worlds, their States, the Analysis) beside the bound: 2 MiB
            assert!(used <= cap + 2.0, "{} decision {}: used {:.2} MiB over {} ({:?})", name, k, used, cap, bn);
            assert!(bn.memory_estimated_mb <= cap, "{:?}", bn);
            assert!(sd.reached >= 1 && an.scores.iter().any(|s| s.is_some()));
            if bn.cut.is_some() || bn.worlds_left_out > 0 {
                assert_eq!(bn.cut_reason.as_deref(), Some("memory"), "{:?}", bn);
            }
            cut += bn.cut.is_some() as usize;
            left += (bn.worlds_left_out > 0) as usize;
            n += 1;
            most = most.max(used);
        }
        // a decision's notes say what the bound did
        let (b, kind) = &bs[0];
        p.choose_move(b, *kind, &mut players::Rng::new(1));
        let notes = p.search_notes().unwrap().to_string();
        for key in ["\"memory_mb\"", "\"memory_estimated_mb\"", "\"cut_reason\"", "\"worlds_left_out\"", "\"memory_over\""] {
            assert!(notes.contains(key), "{}: {}", key, notes);
        }
        let counted = p.fired().into_iter().find(|x| x.0 == "scorer_memory").unwrap().1;
        println!("{}: {} decisions, {} cut, {} with worlds left out, most {:.1} MiB, scorer_memory {}", name, n, cut, left, most, counted);
        assert!(n >= 8 && cut + left > 0 && counted > 0, "{} {} {} {}", n, cut, left, counted);
    }
}

/// A player serving many games in one process does not grow: what it holds after each game (its last
/// decision's notes, its counts, the scorer's timing, the requests kept for the scorer's history until
/// `forget`) stays the same size, for a wide search on two threads.
#[test]
fn a_player_does_not_grow() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    use battle::Battle as B;
    let mut p = LookaheadPlayer::with_scorer(Config::parse("lookahead@depth=3,worlds=8,budget_ms=0,threads=2,keepswitches=1").unwrap(), Box::new(Material { history: 15 })).unwrap();
    let mut rng = players::Rng::new(3);
    let mut after: Vec<f64> = Vec::new();
    let mut peaks: Vec<f64> = Vec::new();
    let base = NOW.load(Relaxed);
    for g in 0..12u64 {
        let bs: Vec<(B, ReqKind)> = battles(1, 500 + g);
        let start = reset();
        for (b, kind) in &bs {
            p.choose_move(b, *kind, &mut rng);
        }
        peaks.push((peak() - start) as f64 / MB);
        p.forget();
        drop(bs);
        after.push((NOW.load(Relaxed) as f64 - base as f64) / MB);
    }
    println!("held after each game (MiB): {:?}", after.iter().map(|x| (x * 100.0).round() / 100.0).collect::<Vec<_>>());
    println!("peak in each game (MiB): {:?}", peaks.iter().map(|x| (x * 10.0).round() / 10.0).collect::<Vec<_>>());
    // after the first games (the pool's threads, the tables) nothing grows
    let (first, last) = (after[3], after[after.len() - 1]);
    assert!(last - first < 0.5, "{:?}", after);
}

/// The first call leaves out the lowest-weight worlds (equal weights: the later world first) and keeps the
/// others in their order; a single world that still does not fit is searched all the same, flagged
/// `memory_over`.
#[test]
fn the_lightest_worlds_are_left_out() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    // three games (one until 0.9.0.dev13): on 0.9.0.dev13's shipped pool the first game of seed 13 is short (4
    // decisions, 1 with worlds left out); three give 18 decisions, 6 checked (the first game's among them)
    let bs = battles(3, 13);
    let mut all = mk("lookahead@depth=1,worlds=64,samples=4,budget_ms=0,threads=2,memory_mb=0");
    let mut cut = mk("lookahead@depth=1,worlds=64,samples=4,budget_ms=0,threads=2,memory_mb=48");
    let mut checked = 0;
    for (k, (b, kind)) in bs.iter().enumerate().step_by(2) {
        let (Ok(a), Ok(c)) = (all.analyse(b, *kind, k as u64), cut.analyse(b, *kind, k as u64)) else { continue };
        let bn = &c.scored.as_ref().unwrap().budget;
        assert_eq!(bn.worlds_left_out + c.runs.len(), a.runs.len(), "{:?}", bn);
        if bn.worlds_left_out == 0 {
            continue;
        }
        let mut order: Vec<usize> = (0..a.runs.len()).collect();
        order.sort_by(|&x, &y| a.runs[y].weight.partial_cmp(&a.runs[x].weight).unwrap().then(x.cmp(&y)));
        let mut want: Vec<usize> = order[..c.runs.len()].to_vec();
        want.sort();
        let want: Vec<&str> = want.iter().map(|&i| a.runs[i].id.as_str()).collect();
        let got: Vec<&str> = c.runs.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(got, want, "decision {}", k);
        assert_eq!(bn.cut_reason.as_deref(), Some("memory"));
        assert!(!bn.memory_over);
        checked += 1;
    }
    assert!(checked >= 3, "{}", checked);
    // one world too large for the bound
    let mut one = mk("lookahead@depth=2,worlds=1,samples=16,budget_ms=0,threads=1,memory_mb=1");
    let (b, kind) = &bs[0];
    let an = one.analyse(b, *kind, 1).unwrap();
    let bn = &an.scored.as_ref().unwrap().budget;
    assert!(bn.memory_over && an.runs.len() == 1 && an.scores.iter().any(|s| s.is_some()), "{:?}", bn);
}

/// A memory cut is decided by the level's size and by how many worlds are built at once (`at_once`:
/// min(threads, worlds) over the worlds, in the first call's fit and in every level's): the same decisions,
/// cuts, scores and steps on one thread and on three, for bounds that cut levels while they are built, unless
/// the estimate falls between the two. So a decision whose worlds left out differ between one thread and three
/// is not compared (one on the shipped pool of 0.9.0.dev15, bound 12, decision 8: 261 root positions on one
/// thread, 222 on three), nor one whose cut differs (one on the shipped pool of 0.9.0.dev17, bound 12,
/// decision 10, six worlds: 11.74 MiB fits level 2 on one thread, `dropped_level_3`; `dropped_level_2` on
/// three).
#[test]
fn memory_cuts_do_not_depend_on_threads() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let bs = battles(2, 17);
    let (mut cuts, mut left_out_differ, mut cut_differ) = (0, 0, 0);
    for cap in [12, 24, 48] {
        let name = |t: usize| format!("lookahead@depth=3,worlds=6,budget_ms=0,keeptheirs=14,mass=1,keepswitches=1,memory_mb={},threads={}", cap, t);
        let (mut p1, mut p3) = (mk(&name(1)), mk(&name(3)));
        for (k, (b, kind)) in bs.iter().enumerate().step_by(2) {
            let (Ok(a), Ok(c)) = (p1.analyse(b, *kind, k as u64), p3.analyse(b, *kind, k as u64)) else { continue };
            let (sa, sc) = (a.scored.as_ref().unwrap(), c.scored.as_ref().unwrap());
            if sa.budget.worlds_left_out != sc.budget.worlds_left_out {
                println!("bound {} decision {}: worlds left out {} on one thread, {} on three", cap, k, sa.budget.worlds_left_out, sc.budget.worlds_left_out);
                left_out_differ += 1;
                continue;
            }
            if sa.budget.cut != sc.budget.cut {
                println!("bound {} decision {}: cut {:?} on one thread, {:?} on three", cap, k, sa.budget.cut, sc.budget.cut);
                cut_differ += 1;
                continue;
            }
            let bits = |v: &[Option<f64>]| v.iter().map(|s| s.map(f64::to_bits)).collect::<Vec<_>>();
            assert_eq!(bits(&a.scores), bits(&c.scores), "bound {} decision {}", cap, k);
            assert_eq!((&sa.budget.cut, &sa.budget.cut_reason, sa.reached, &sa.level_positions, a.steps), (&sc.budget.cut, &sc.budget.cut_reason, sc.reached, &sc.level_positions, c.steps), "bound {} decision {}", cap, k);
            cuts += (sa.budget.cut_reason.as_deref() == Some("memory")) as usize;
        }
    }
    println!("memory cuts: {}, decisions with other worlds left out: {}, with another cut: {}", cuts, left_out_differ, cut_differ);
    assert!(cuts >= 5 && left_out_differ <= 1 && cut_differ <= 1, "{} {} {}", cuts, left_out_differ, cut_differ);
}
