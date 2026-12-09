//! `expand` and its cells (`env::doubles::cells`, interface D2 section 6.1): every cell equals the same turn
//! played by hand and the bare engine's replay (`expand_check`, the code behind `doubles_expand_check`), with
//! all four rows of the numbering table; the environment changes in nothing and plays on as a twin that
//! never expanded; every kind of stop occurs (built teams, an origin near the step cap, and an origin State
//! edited for a tie and for an effect the engine does not implement); the child's `act`; depth 2 against two
//! turns by hand; luck and thread counts; every error leaves everything as it was; finished cells observe
//! as zeros with kind 255.

#[path = "../../bench/src/expand_check.rs"]
mod expand_check;

use cg_engine::sim::state::Winner;
use cg_engine::sim::Kind;
use env::doubles::cells::{cell_bytes, cell_seed, DCells, KIND_FINISHED};
use env::doubles::open::DOpenBufs;
use env::doubles::{layout, DConfig, DKind, DSlot, DoublesEnv, N_PAIRS};
use env::ruleset::{Ruleset, DEFAULT_DOUBLES};
use env::teams::{mix, read_file, TeamPool};
use expand_check::{bare_cell, differs, hand_act, hand_cell, legal, run, table_row, text, BareStop, Opts, Report, AFTER, BOTH, CAP, END, MID, NEXT, WIN};
use obs::doubles::open::{check, DOpen, OpenEntries, KIND_ENDED};
use players::Rng;
use std::sync::Arc;

// ---------------------------------------------------------------------------------------------- pools

fn repo(path: &str) -> String {
    format!("{}/../{}", env!("CARGO_MANIFEST_DIR"), path)
}

fn file_pool(path: &str) -> Arc<TeamPool> {
    let rs = Ruleset::load(DEFAULT_DOUBLES).expect("the doubles ruleset");
    let text = read_file(&repo(path)).expect("teams file");
    Arc::new(TeamPool::read_under(&text, Some(Arc::new(rs))).expect("teams").at_least_two().expect("two teams"))
}

fn shipped() -> Arc<TeamPool> {
    file_pool("python/champions_gym/data/teams_doubles.json")
}

fn coverage() -> Arc<TeamPool> {
    file_pool("tools/rig/data/doubles/coverage_teams.json")
}

/// One set; an empty item is left out.
fn set(sp: &str, item: &str, ab: &str, mv: &[&str]) -> String {
    let moves: Vec<String> = mv.iter().map(|m| format!("{:?}", m)).collect();
    let item = if item.is_empty() { String::new() } else { format!(r#""item":"{}","#, item) };
    format!(r#"{{"species":"{}",{}"ability":"{}","moves":[{}],"nature":"Serious","gender":"M","level":50}}"#, sp, item, ab, moves.join(","))
}

/// Teams of six sets each, read without a ruleset.
fn built_pool(teams: &[Vec<String>]) -> Arc<TeamPool> {
    let text = format!("[{}]", teams.iter().map(|t| format!("[{}]", t.join(","))).collect::<Vec<_>>().join(","));
    let p = TeamPool::read(&text).expect("teams");
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    Arc::new(p)
}

fn six(f: impl Fn(usize) -> String) -> Vec<String> {
    (0..6).map(f).collect()
}

/// Pivots into Eject Button holders and Emergency Exit: replaces in the middle of a turn, for one seat and
/// for both, and replaces after replaces.
fn pivot_pool() -> Arc<TeamPool> {
    let sp = ["Scizor", "Rotom", "Pawmot", "Raichu", "Jolteon", "Scizor"];
    let pivots = six(|i| set(sp[i], "", "Pressure", &["U-turn", "Volt Switch", "Protect", "Body Slam"]));
    let eject = six(|i| set(["Snorlax", "Toxapex", "Corviknight", "Clefable", "Hippowdon", "Audino"][i], "Eject Button", "Pressure", &["Iron Defense", "Protect", "Body Slam", "Earthquake"]));
    let exit = six(|_| set("Golisopod", "", "Emergency Exit", &["Iron Defense", "Protect", "Liquidation", "First Impression"]));
    built_pool(&[pivots, eject, exit])
}

/// Locked moves and recharge on both sides: turns in which no seat has a choice.
fn lock_pool() -> Arc<TeamPool> {
    let lock = vec![
        set("Dragonite", "", "Inner Focus", &["Outrage", "Hyper Beam", "Fly"]),
        set("Salamence", "", "Moxie", &["Outrage", "Hyper Beam"]),
        set("Hydreigon", "", "Pressure", &["Outrage", "Giga Impact", "Dig"]),
        set("Tauros", "", "Intimidate", &["Thrash", "Hyper Beam"]),
        set("Garchomp", "", "Rough Skin", &["Outrage", "Giga Impact"]),
        set("Snorlax", "", "Thick Fat", &["Giga Impact", "Hyper Beam"]),
    ];
    built_pool(&[lock.clone(), lock])
}

// ---------------------------------------------------------------------------------------------- helpers

fn cfg(games: usize, seed: u64) -> DConfig {
    DConfig { games, seed, max_steps: 300, stop_on_unimplemented: true }
}

fn seat_env(pool: Arc<TeamPool>, c: DConfig, threads: usize) -> DoublesEnv {
    let mut e = DoublesEnv::new_per_seat(pool, c, ["random", "random"]).expect("a per-seat env");
    e.set_threads(threads);
    e
}

fn opts(games: usize, seed: u64) -> Opts {
    Opts { games, seed, threads: 4, k: 6, every: 1, max_steps: 300, slots: 16, pickers: ["random", "random"] }
}

/// A random legal pair for every game's pending seat.
fn random_acts(env: &DoublesEnv, seed: u64, call: u64) -> Vec<u16> {
    (0..env.len())
        .map(|g| {
            let s = env.slot(g);
            let l = legal(&s.truth[s.pending.seat as usize]);
            l[Rng::new(mix(mix(seed, call), g as u64)).below(l.len())]
        })
        .collect()
}

/// Debug text of everything `expand` must not change in an environment.
fn env_text(e: &DoublesEnv) -> String {
    let slots: Vec<String> = (0..e.len()).map(|g| format!("{:?}", e.slot(g))).collect();
    format!("{:?} {:?} {:?} {} {}", slots, e.counters, e.results(), e.games_done, e.decisions)
}

fn cells_text(c: &DCells) -> String {
    let slots: Vec<String> = (0..c.len()).map(|k| format!("{:?}", c.slot(k))).collect();
    format!("{:?} {:?} {:?} {:?} {:?}", slots, c.origin(), c.done(), c.winner(), c.counters().counters)
}

/// Rows of up to `k` legal pairs a seat (the first ones of a seeded shuffle) for the slots `pick` keeps, all
/// -1 elsewhere.
fn table(slots: &[&DSlot], k: usize, seed: u64, pick: impl Fn(usize, &DSlot) -> bool) -> (Vec<i32>, Vec<i32>) {
    let n = slots.len();
    let (mut p0, mut p1) = (vec![-1i32; n * k], vec![-1i32; n * k]);
    for (g, s) in slots.iter().enumerate() {
        if !pick(g, s) {
            continue;
        }
        let mut rng = Rng::new(mix(seed, g as u64));
        for (seat, p) in [&mut p0, &mut p1].into_iter().enumerate() {
            let mut l = legal(&s.truth[seat]);
            for i in (1..l.len()).rev() {
                l.swap(i, rng.below(i + 1));
            }
            for (c, x) in l.iter().take(k).enumerate() {
                p[g * k + c] = *x as i32;
            }
        }
    }
    (p0, p1)
}

fn env_slots(e: &DoublesEnv) -> Vec<&DSlot> {
    (0..e.len()).map(|g| e.slot(g)).collect()
}

fn cell_slots(c: &DCells) -> Vec<&DSlot> {
    (0..c.len()).map(|k| c.slot(k)).collect()
}

fn at_turn(_: usize, s: &DSlot) -> bool {
    s.pending.kind == DKind::Turn
}

/// Answers every cell's replaces with seeded random legal pairs until each is at a turn or finished.
fn answer_replaces(c: &mut DCells, seed: u64) {
    for round in 0..16u64 {
        let acts: Vec<i32> = (0..c.len())
            .map(|k| {
                let (seat, kind) = c.pending(k);
                if kind != DKind::Replace.code() {
                    return -1;
                }
                let l = legal(&c.slot(k).truth[seat as usize]);
                l[Rng::new(mix(mix(seed, round), k as u64)).below(l.len())] as i32
            })
            .collect();
        if acts.iter().all(|&a| a < 0) {
            return;
        }
        c.act(&acts).expect("answering replaces");
    }
}

fn check_report(r: &Report, what: &str) {
    let t = text(r, what);
    eprintln!("{}", t);
    assert!(r.clean(), "{}", t);
    assert!(r.cells > 0 && r.hand == r.cells && r.bare > 0 && r.bare_skipped == 0, "{}", t);
    assert!(r.observations > 0 && r.depth2_compared > 0 && r.hand_after > 0 && r.unchanged_checks > 0, "{}", t);
}

/// The check's verdict needs coverage as well as no mismatch: no cell, a cell not compared by hand, a cell
/// the bare engine could not replay, no bare replay at all, or a depth-2 cell not compared each fail it.
#[test]
fn the_report_fails_without_coverage() {
    let full = Report { cells: 4, hand: 4, bare: 4, depth2_cells: 2, depth2_compared: 2, ..Report::default() };
    assert!(full.clean(), "{:?}", full.must_be_zero());
    let broken = [
        Report::default(),
        Report { hand: 3, ..full.clone() },
        Report { bare_skipped: 1, ..full.clone() },
        Report { bare: 0, ..full.clone() },
        Report { depth2_compared: 1, ..full.clone() },
        Report { mismatches: 1, ..full.clone() },
    ];
    for r in broken {
        assert!(!r.clean(), "{:?}", r);
        assert!(r.must_be_zero().iter().any(|x| x.1 > 0));
    }
    // a run that expands nothing
    let r = run(&shipped(), &Opts { every: 100_000, ..opts(16, 3) });
    assert_eq!((r.cells, r.mismatches), (0, 0));
    assert!(!r.clean(), "{}", text(&r, "nothing expanded"));
}

// ---------------------------------------------------------------------------------------------- by hand

/// Cells against hand play and the bare engine over random play on the shipped pool: all four rows of the
/// numbering table, candidate lists with padding and repeats, single pairs alone and padded.
#[test]
fn cells_equal_hand_play_and_the_bare_engine_on_the_shipped_pool() {
    let r = run(&shipped(), &opts(320, 5));
    check_report(&r, "shipped pool");
    assert!(r.games >= 300);
    assert!(r.expanded.iter().all(|&n| n > 0), "every row of the numbering table: {:?}", r.expanded);
}

#[test]
fn cells_equal_hand_play_and_the_bare_engine_on_the_coverage_teams() {
    let r = run(&coverage(), &opts(320, 6));
    check_report(&r, "coverage teams");
    assert!(r.games >= 300);
    assert!(r.expanded.iter().all(|&n| n > 0), "every row of the numbering table: {:?}", r.expanded);
}

/// The hand path by itself on a few tables: a seat with one legal pair given alone and with padding gives the
/// same cells; the first row of the numbering table asks the cell's next decision as D+2.
#[test]
fn single_pairs_and_padding_give_the_same_cells() {
    let mut env = seat_env(coverage(), cfg(32, 8), 1);
    let (mut alone, mut padded, mut row1) = (0, 0, 0);
    for call in 0..300u64 {
        let n = env.len();
        for g in 0..n {
            let s = env.slot(g);
            if s.pending.kind != DKind::Turn {
                continue;
            }
            let other = 1 - s.pending.seat as usize;
            let lo = legal(&s.truth[other]);
            let mine = legal(&s.truth[s.pending.seat as usize]);
            let mut rows = [vec![-1i32; n], vec![-1i32; n]];
            rows[s.pending.seat as usize][g] = mine[call as usize % mine.len()] as i32;
            rows[other][g] = lo[0] as i32;
            let a = env.expand(&rows[0], &rows[1], 1, 1, call).unwrap();
            let mut wide = [vec![-1i32; n * 3], vec![-1i32; n * 3]];
            wide[s.pending.seat as usize][g * 3 + 2] = rows[s.pending.seat as usize][g];
            wide[other][g * 3 + 1] = rows[other][g];
            let b = env.expand(&wide[0], &wide[1], 3, 3, call).unwrap();
            assert_eq!((a.len(), b.len()), (1, 1));
            let want = if s.pending.seat == 0 { (g as i32, 2, 1) } else { (g as i32, 1, 2) };
            assert_eq!(b.origin()[0], want, "columns with padding counted");
            let pa = format!("{:?}", a.slot(0));
            assert_eq!(pa, format!("{:?}", b.slot(0)), "game {}: padding changes nothing", g);
            if lo.len() == 1 {
                alone += 1;
                padded += 1;
            }
            if table_row(s) == 0 && a.done()[0] == 0 {
                assert_eq!(a.slot(0).decision, s.decision + 2);
                row1 += 1;
            }
            break;
        }
        let acts = random_acts(&env, 8, call);
        env.act(&acts).unwrap();
    }
    assert!(alone > 0 && padded > 0 && row1 > 0, "{} {} {}", alone, padded, row1);
}

// ---------------------------------------------------------------------------------------------- nothing changes

/// `expand`, the child's `act` and the child's `expand` change nothing in the environment (slots, counters,
/// results, luck), which then plays on exactly as a twin that never expanded.
#[test]
fn expand_changes_nothing_and_the_environment_plays_on_as_its_twin() {
    let pool = shipped();
    let (mut a, mut b) = (seat_env(pool.clone(), cfg(24, 7), 4), seat_env(pool, cfg(24, 7), 1));
    let mut made = 0;
    for call in 0..60u64 {
        if call % 4 == 1 {
            let before = env_text(&a);
            let (p0, p1) = table(&env_slots(&a), 4, call, at_turn);
            let mut child = a.expand(&p0, &p1, 4, 4, call).unwrap();
            assert_eq!(env_text(&a), before, "call {}: expand", call);
            answer_replaces(&mut child, call);
            assert_eq!(env_text(&a), before, "call {}: the child's act", call);
            let (q0, q1) = table(&cell_slots(&child), 2, call, |_, s| s.pending.kind == DKind::Turn && !s.ended);
            let child_before = cells_text(&child);
            let gc = child.expand(&q0, &q1, 2, 2, call ^ 1).unwrap();
            assert_eq!(cells_text(&child), child_before, "call {}: the grandchild leaves the child", call);
            assert_eq!(env_text(&a), before, "call {}: the child's expand", call);
            made += child.len() + gc.len();
        }
        assert_eq!(env_text(&a), env_text(&b), "call {}: the twin", call);
        let acts = random_acts(&a, 3, call);
        a.act(&acts).unwrap();
        b.act(&acts).unwrap();
    }
    assert_eq!(env_text(&a), env_text(&b));
    assert!(made > 500, "{}", made);
}

/// A child outlives its environment: made from one twin, which then plays on and is dropped, it answers
/// `act`, `observe_open` and `expand` exactly as the same child of a twin left alone (on the shared worker
/// pool, which the child keeps).
#[test]
fn a_child_lives_on_after_its_environment_acts_and_is_dropped() {
    let pool = shipped();
    let (mut a, mut b) = (seat_env(pool.clone(), cfg(16, 23), 4), seat_env(pool, cfg(16, 23), 1));
    for call in 0..5u64 {
        let acts = random_acts(&a, 23, call);
        a.act(&acts).unwrap();
        b.act(&acts).unwrap();
    }
    let (p0, p1) = table(&env_slots(&a), 4, 5, at_turn);
    let mut ca = a.expand(&p0, &p1, 4, 4, 77).unwrap();
    let mut cb = b.expand(&p0, &p1, 4, 4, 77).unwrap();
    assert!(ca.len() >= 64, "{} cells", ca.len());
    for call in 5..25u64 {
        let acts = random_acts(&a, 23, call);
        a.act(&acts).unwrap();
    }
    drop(a);
    assert_eq!(cells_text(&ca), cells_text(&cb));
    let chunks = ca.counters().chunks;
    ca.act(&vec![-1; ca.len()]).unwrap();
    cb.act(&vec![-1; cb.len()]).unwrap();
    assert!(ca.counters().chunks > chunks, "the child runs chunks on the pool it kept");
    answer_replaces(&mut ca, 8);
    answer_replaces(&mut cb, 8);
    assert_eq!(cells_text(&ca), cells_text(&cb), "the child's act");
    for seat in [None, Some(0), Some(1)] {
        let (mut oa, mut ob) = (DOpenBufs::new(ca.len()), DOpenBufs::new(cb.len()));
        ca.observe_open(seat, oa.batch(), None).unwrap();
        cb.observe_open(seat, ob.batch(), None).unwrap();
        assert_eq!(oa, ob, "observe_open seat {:?}", seat);
    }
    let (q0, q1) = table(&cell_slots(&ca), 2, 6, |_, s| s.pending.kind == DKind::Turn && !s.ended);
    let ga = ca.expand(&q0, &q1, 2, 2, 78).unwrap();
    let gb = cb.expand(&q0, &q1, 2, 2, 78).unwrap();
    assert!(!ga.is_empty());
    assert_eq!(cells_text(&ga), cells_text(&gb), "the child's expand");
}

// ---------------------------------------------------------------------------------------------- stops

/// Every kind of stop on built teams: a winner, replaces at the end and in the middle of a turn, both seats
/// replacing, a replace after a replace (pivots into Eject Button and Emergency Exit), a turn nobody chooses
/// in (locked moves on both sides), the step cap (a short cap).
#[test]
fn every_kind_of_stop_occurs_on_built_teams() {
    let r = run(&pivot_pool(), &opts(200, 9));
    check_report(&r, "pivots");
    for k in [WIN, NEXT, END, MID, AFTER, BOTH] {
        assert!(r.stops[k] > 0, "stop {}: {:?}", expand_check::STOPS[k], r.stops);
    }
    let r = run(&lock_pool(), &opts(200, 10));
    check_report(&r, "locked moves");
    assert!(r.nobody_chose > 0, "a turn nobody chose in: {}", text(&r, "locked"));
    let r = run(&shipped(), &Opts { max_steps: 8, ..opts(100, 11) });
    check_report(&r, "a short step cap");
    assert!(r.stops[CAP] > 0, "{:?}", r.stops);
}

/// A game one step before the cap: its cells end truncated after one step, the cap counted from the game's
/// start.
#[test]
fn the_step_cap_counts_from_the_games_start() {
    let mut env = seat_env(shipped(), DConfig { max_steps: 6, ..cfg(16, 12) }, 1);
    let mut seen = 0;
    for call in 0..40u64 {
        let pick = |_: usize, s: &DSlot| s.pending.kind == DKind::Turn && s.steps == 5;
        let (p0, p1) = table(&env_slots(&env), 2, call, pick);
        let child = env.expand(&p0, &p1, 2, 2, call).unwrap();
        for c in 0..child.len() {
            let s = child.slot(c);
            assert_eq!(s.steps, 6);
            if !s.state.ended {
                assert_eq!((child.done()[c], child.winner()[c]), (1, -1), "a capped cell is finished, winner -1");
                assert_eq!(child.pending(c), (0, KIND_FINISHED));
                seen += 1;
            }
        }
        if child.len() > 0 {
            assert!(child.counters().counters.capped > 0 || seen == 0);
        }
        let acts = random_acts(&env, 12, call);
        env.act(&acts).unwrap();
    }
    assert!(seen > 0);
}

/// A tie and an engine problem in a cell, from origin States edited for them (no built team reaches turn 1,000
/// or an effect the engine does not implement): finished, winner -1, kind 255, the problem counted with an
/// example naming the cell.
#[test]
fn a_tie_and_a_problem_finish_a_cell() {
    let env = seat_env(shipped(), cfg(8, 13), 1);
    let g = (0..8).find(|&g| env.slot(g).pending.kind == DKind::Turn).unwrap();
    // the battle ends as a tie once turn 1,000 is over
    let mut s = env.slot(g).clone();
    s.state.turn = 1000;
    let base = DCells::from_slots(env.cells_ctx(), vec![s]).unwrap();
    let (p0, p1) = table(&cell_slots(&base), 6, 1, at_turn);
    let child = base.expand(&p0, &p1, 6, 6, 2).unwrap();
    let ties = (0..child.len()).filter(|&c| child.slot(c).state.winner == Winner::Tie).count();
    assert!(ties > 0);
    for c in (0..child.len()).filter(|&c| child.slot(c).state.winner == Winner::Tie) {
        assert_eq!((child.done()[c], child.winner()[c], child.pending(c)), (1, -1, (0, KIND_FINISHED)));
    }
    // an effect the engine reports as not implemented, noted before the cell's first step
    let mut s = env.slot(g).clone();
    s.state.unimpl.count += 1;
    let base = DCells::from_slots(env.cells_ctx(), vec![s]).unwrap();
    let child = base.expand(&p0, &p1, 6, 6, 2).unwrap();
    assert!(child.len() > 0);
    assert!(child.done().iter().all(|&d| d == 1) && child.winner().iter().all(|&w| w == -1));
    let c = &child.counters().counters;
    assert_eq!(c.unimplemented as usize, child.len());
    let ex: Vec<&String> = c.problems.examples.values().flatten().collect();
    assert!(!ex.is_empty() && ex.iter().all(|x| x.contains(" cell ") && !x.contains(" game ")), "{:?}", ex);
}

/// Both seats replacing: seat 0 is asked first, and seat 1's observation is the same whatever seat 0 answers.
#[test]
fn both_seats_replacing_seat_one_does_not_see_seat_zero() {
    let mut env = seat_env(pivot_pool(), cfg(32, 14), 1);
    let mut found = 0;
    for call in 0..400u64 {
        let (p0, p1) = table(&env_slots(&env), 3, call, at_turn);
        let mut a = env.expand(&p0, &p1, 3, 3, call).unwrap();
        let mut b = env.expand(&p0, &p1, 3, 3, call).unwrap();
        for c in 0..a.len() {
            let s = a.slot(c);
            if a.pending(c) != (0, DKind::Replace.code()) || s.truth[1].kind != Kind::Replace || legal(&s.truth[1]).len() < 2 {
                continue;
            }
            let l = legal(&s.truth[0]);
            assert!(l.len() >= 2);
            let mut acts = vec![-1i32; a.len()];
            acts[c] = l[0] as i32;
            a.act(&acts).unwrap();
            acts[c] = l[l.len() - 1] as i32;
            b.act(&acts).unwrap();
            assert_eq!(a.pending(c), (1, DKind::Replace.code()));
            assert_eq!(b.pending(c), (1, DKind::Replace.code()));
            let (mut oa, mut ob) = (DOpenBufs::new(a.len()), DOpenBufs::new(b.len()));
            a.observe_open(Some(1), oa.batch(), None).unwrap();
            b.observe_open(Some(1), ob.batch(), None).unwrap();
            assert_eq!(oa.get(c), ob.get(c), "seat 1's observation shows nothing of seat 0's answer");
            found += 1;
            break;
        }
        if found >= 3 {
            break;
        }
        let acts = random_acts(&env, 14, call);
        env.act(&acts).unwrap();
    }
    assert!(found > 0, "no cell with both seats replacing");
}

// ---------------------------------------------------------------------------------------------- act

/// The child's `act`: -1 leaves a cell as it is, a finished cell ignores any entry, an illegal or out-of-range
/// entry raises before any cell moves, answering replaces brings every cell to kind 1 or 255.
#[test]
fn the_childs_act() {
    let mut env = seat_env(pivot_pool(), cfg(16, 15), 1);
    let mut finished_seen = false;
    for call in 0..60u64 {
        let (p0, p1) = table(&env_slots(&env), 4, call, at_turn);
        let mut child = env.expand(&p0, &p1, 4, 4, call).unwrap();
        let n = child.len();
        let before = cells_text(&child);
        child.act(&vec![-1; n]).unwrap();
        assert_eq!(cells_text(&child), before, "all -1");
        // a finished cell ignores any entry
        let junk: Vec<i32> = (0..n).map(|c| if child.done()[c] != 0 { [99_999, -7, 0, 2024][c % 4] } else { -1 }).collect();
        child.act(&junk).unwrap();
        assert_eq!(cells_text(&child), before, "entries for finished cells");
        finished_seen |= child.done().iter().any(|&d| d != 0);
        // errors before any cell moves
        if let Some(c) = (0..n).find(|&c| child.done()[c] == 0) {
            let s = child.slot(c);
            let m = layout::pair_mask(&s.truth[s.pending.seat as usize]);
            let bad = (0..N_PAIRS as i32).find(|&p| !m[p as usize]).unwrap();
            let mut acts: Vec<i32> = (0..n).map(|k| if child.done()[k] == 0 { legal(&child.slot(k).truth[child.slot(k).pending.seat as usize])[0] as i32 } else { -1 }).collect();
            for v in [bad, 2025, -2, 65536 + legal(&s.truth[s.pending.seat as usize])[0] as i32] {
                acts[c] = v;
                let e = child.act(&acts).unwrap_err();
                assert!(e.contains(&format!("cell {}", c)), "{}", e);
                assert_eq!(cells_text(&child), before, "{}", e);
            }
            assert!(child.act(&acts[..n - 1]).is_err());
        }
        answer_replaces(&mut child, call);
        for c in 0..n {
            let k = child.pending(c).1;
            assert!(k == DKind::Turn.code() || k == KIND_FINISHED, "cell {} kind {}", c, k);
            assert_eq!(child.done()[c] != 0, k == KIND_FINISHED);
        }
        let acts = random_acts(&env, 15, call);
        env.act(&acts).unwrap();
    }
    assert!(finished_seen);
}

// ---------------------------------------------------------------------------------------------- depth 2

/// `child.expand` equals the same two turns played by hand; `origin.game` numbers the child's cells; a
/// finished cell or one at a replace raises with candidates and is skipped with all -1.
#[test]
fn depth_two_equals_two_turns_by_hand() {
    let pool = shipped();
    let mut env = seat_env(pool.clone(), cfg(16, 16), 1);
    let (mut compared, mut refused) = (0, 0);
    let c5 = *env.config();
    for call in 0..60u64 {
        let (p0, p1) = table(&env_slots(&env), 3, call, at_turn);
        let child = env.expand(&p0, &p1, 3, 3, call).unwrap();
        let (q0, q1) = table(&cell_slots(&child), 2, call ^ 9, |_, s| s.pending.kind == DKind::Turn && !s.ended);
        let gc = child.expand(&q0, &q1, 2, 2, call ^ 3).unwrap();
        for x in 0..gc.len() {
            let (c, i, j) = gc.origin()[x];
            let (c, i, j) = (c as usize, i as usize, j as usize);
            assert!(c < child.len());
            let (g, ci, cj) = child.origin()[c];
            let (g, ci, cj) = (g as usize, ci as usize, cj as usize);
            let (mut h1, r1) = hand_cell(env.slot(g), &c5, &pool, call, p0[g * 3 + ci] as u16, p1[g * 3 + cj] as u16);
            assert!(r1.is_none());
            h1.index = c;
            let (h2, r2) = hand_cell(&h1, &c5, &pool, call ^ 3, q0[c * 2 + i] as u16, q1[c * 2 + j] as u16);
            let d = differs(gc.slot(x), gc.done()[x] != 0, gc.winner()[x], &h2, r2);
            assert!(d.is_empty(), "grandchild {}: {:?}", x, d);
            compared += 1;
        }
        // a finished cell or one at a replace raises with candidates
        if let Some(c) = (0..child.len()).find(|&c| child.pending(c).1 != DKind::Turn.code()) {
            let (mut r0, mut r1) = (vec![-1i32; child.len()], vec![-1i32; child.len()]);
            assert!(child.expand(&r0, &r1, 1, 1, 0).unwrap().is_empty(), "all -1 skips every cell");
            r0[c] = 0;
            r1[c] = 0;
            let e = child.expand(&r0, &r1, 1, 1, 0).err().expect("a cell not at a turn");
            assert!(e.contains(&format!("cell {}", c)), "{}", e);
            refused += 1;
        }
        let acts = random_acts(&env, 16, call);
        env.act(&acts).unwrap();
    }
    assert!(compared > 100 && refused > 0, "{} {}", compared, refused);
}

// ---------------------------------------------------------------------------------------------- luck

/// `cell_seed` is `mix(mix(mix(seed, slot), episode), decision)`: fixed values worked out from the formula of
/// `mix` by hand, the chain through `mix`, and a change of any one argument changes it.
#[test]
fn cell_seed_is_the_stated_chain() {
    assert_eq!(cell_seed(1, 2, 3, 4), 0xb302_c4de_ceac_f700);
    assert_eq!(cell_seed(0xDEAD_BEEF, 7, 12_345_678_901, 42), 0x55b4_796e_fcd1_ef01);
    let mut rng = Rng::new(31);
    for _ in 0..200 {
        let a = [0u64; 4].map(|_| rng.next_u64());
        let base = cell_seed(a[0], a[1], a[2], a[3]);
        assert_eq!(base, mix(mix(mix(a[0], a[1]), a[2]), a[3]));
        for k in 0..4 {
            let mut b = a;
            b[k] ^= 1 << rng.below(64);
            assert_ne!(cell_seed(b[0], b[1], b[2], b[3]), base, "argument {} changed", k);
        }
        // the order matters: slot and decision swapped
        if a[1] != a[3] {
            assert_ne!(cell_seed(a[0], a[3], a[2], a[1]), base);
        }
    }
}

/// Two cells of one game with the same pairs are equal; another seed gives other outcomes; the same call
/// twice gives equal children; 1 and 8 threads give equal children over 512 cells and more, the pool used.
#[test]
fn luck_and_threads() {
    let pool = shipped();
    let mut env = seat_env(pool.clone(), cfg(64, 17), 1);
    for call in 0..3u64 {
        let acts = random_acts(&env, 17, call);
        env.act(&acts).unwrap();
    }
    // the same pair twice in seat 0's row
    let n = env.len();
    let (mut p0, mut p1) = (vec![-1i32; n * 2], vec![-1i32; n]);
    for g in 0..n {
        let s = env.slot(g);
        if s.pending.kind == DKind::Turn {
            let l = legal(&s.truth[0]);
            p0[g * 2] = l[l.len() / 2] as i32;
            p0[g * 2 + 1] = l[l.len() / 2] as i32;
            p1[g] = legal(&s.truth[1])[0] as i32;
        }
    }
    let child = env.expand(&p0, &p1, 2, 1, 5).unwrap();
    for c in (0..child.len()).step_by(2) {
        let mut a = child.slot(c).clone();
        a.index = c + 1;
        assert_eq!(format!("{:?}", a), format!("{:?}", child.slot(c + 1)), "cells {} and {}", c, c + 1);
    }
    // other seeds, other outcomes
    let (p0, p1) = table(&env_slots(&env), 4, 1, at_turn);
    let a = env.expand(&p0, &p1, 4, 4, 100).unwrap();
    let b = env.expand(&p0, &p1, 4, 4, 101).unwrap();
    assert_eq!(a.len(), b.len());
    assert!(a.len() >= 512, "{} cells", a.len());
    let differ = (0..a.len()).filter(|&c| a.slot(c).state != b.slot(c).state).count();
    assert!(differ > a.len() / 4, "{} of {} cells differ between seeds", differ, a.len());
    // the numbering does not depend on the seed: origins, and for a cell live under both seeds its slot,
    // episode and next asked decision (D+1, or D+2 in the first row of the table); where it stops and so
    // which seat is asked may differ
    assert_eq!(a.origin(), b.origin());
    let (mut oa, mut ob) = (DOpenBufs::new(a.len()), DOpenBufs::new(b.len()));
    a.observe_open(None, oa.batch(), None).unwrap();
    b.observe_open(None, ob.batch(), None).unwrap();
    let mut both_live = 0;
    for c in (0..a.len()).filter(|&c| a.done()[c] == 0 && b.done()[c] == 0) {
        let (ea, eb) = (oa.get(c).1, ob.get(c).1);
        assert_eq!((ea.slot, ea.episode, ea.decision), (eb.slot, eb.episode, eb.decision), "cell {}", c);
        assert_eq!((a.slot(c).index, a.slot(c).asked_in_game), (b.slot(c).index, b.slot(c).asked_in_game), "cell {}", c);
        both_live += 1;
    }
    assert!(both_live > a.len() / 2, "{} of {}", both_live, a.len());
    // the same call twice
    let a2 = env.expand(&p0, &p1, 4, 4, 100).unwrap();
    assert_eq!(cells_text(&a), cells_text(&a2));
    assert_eq!(a.counters().chunks, 0, "one thread");
    // 8 threads
    let mut env8 = seat_env(pool, cfg(64, 17), 8);
    for call in 0..3u64 {
        let acts = random_acts(&env8, 17, call);
        env8.act(&acts).unwrap();
    }
    let mut a8 = env8.expand(&p0, &p1, 4, 4, 100).unwrap();
    assert_eq!(cells_text(&a), cells_text(&a8), "1 and 8 threads");
    assert!(a8.counters().chunks > 0, "the pool ran chunks");
    let mut a1 = a2;
    answer_replaces(&mut a1, 7);
    answer_replaces(&mut a8, 7);
    assert_eq!(cells_text(&a1), cells_text(&a8), "the child's act at 1 and 8 threads");
    let (mut o1, mut o8) = (DOpenBufs::new(a1.len()), DOpenBufs::new(a8.len()));
    a1.observe_open(None, o1.batch(), None).unwrap();
    a8.observe_open(None, o8.batch(), None).unwrap();
    assert_eq!(o1, o8);
}

/// Two threads calling the shared pool at once take turns (the run lock): both children equal one made alone.
#[test]
fn children_on_two_threads_share_the_pool() {
    let env = seat_env(shipped(), cfg(64, 18), 4);
    let (p0, p1) = table(&env_slots(&env), 4, 2, at_turn);
    let alone = cells_text(&env.expand(&p0, &p1, 4, 4, 9).unwrap());
    let child = env.expand(&p0, &p1, 4, 4, 9).unwrap();
    std::thread::scope(|sc| {
        let h: Vec<_> = (0..2)
            .map(|_| {
                sc.spawn(|| {
                    let mut out = Vec::new();
                    for _ in 0..5 {
                        let c = env.expand(&p0, &p1, 4, 4, 9).unwrap();
                        let mut b = DOpenBufs::new(child.len());
                        child.observe_open(Some(0), b.batch(), None).unwrap();
                        out.push(cells_text(&c));
                    }
                    out
                })
            })
            .collect();
        for x in h {
            for t in x.join().unwrap() {
                assert_eq!(t, alone);
            }
        }
    });
}

// ---------------------------------------------------------------------------------------------- errors

/// Every refused call leaves the environment as it was; skipped games and empty children work.
#[test]
fn errors_change_nothing() {
    let pool = shipped();
    // a per-position environment
    let pp = DoublesEnv::new(pool.clone(), cfg(4, 1));
    assert!(pp.expand(&[0; 4], &[0; 4], 1, 1, 0).err().unwrap().contains("per_seat=True"));

    let mut env = seat_env(pool.clone(), cfg(16, 19), 1);
    let g = loop {
        if let Some(g) = (0..env.len()).find(|&g| env.slot(g).pending.kind == DKind::Replace) {
            break g;
        }
        let acts = random_acts(&env, 19, env.decisions);
        env.act(&acts).unwrap();
    };
    let n = env.len();
    let before = env_text(&env);
    let refused = |r: Result<DCells, String>, want: &str| {
        let e = r.err().expect("refused");
        assert!(e.contains(want), "{:?} in {:?}", want, e);
    };
    // a game at a replace: refused with candidates, skipped with all -1
    let (mut p0, mut p1) = table(&env_slots(&env), 2, 3, at_turn);
    let skipped = env.expand(&p0, &p1, 2, 2, 1).unwrap();
    assert!(skipped.origin().iter().all(|o| o.0 as usize != g));
    p0[g * 2] = legal(&env.slot(g).truth[0])[0] as i32;
    p1[g * 2] = legal(&env.slot(g).truth[1])[0] as i32;
    refused(env.expand(&p0, &p1, 2, 2, 1), &format!("game {} waits on a Replace", g));
    p1[g * 2] = -1;
    p1[g * 2 + 1] = -1;
    assert!(env.expand(&p0, &p1, 2, 2, 1).is_ok(), "all -1 on one side skips the game");
    // values and legality
    let t = (0..n).find(|&k| env.slot(k).pending.kind == DKind::Turn).unwrap();
    let (q0, q1) = table(&env_slots(&env), 2, 4, |k, _| k == t);
    for (v, want) in [(-2, "outside -1..2024"), (2025, "outside -1..2024"), (65536 + q0[t * 2], "outside -1..2024")] {
        let mut x = q0.clone();
        x[t * 2] = v;
        refused(env.expand(&x, &q1, 2, 2, 1), want);
        refused(env.expand(&x, &q1, 2, 2, 1), &format!("pairs0 game {} column 0", t));
    }
    for (v, want) in [(-2, "outside -1..2024"), (2025, "outside -1..2024"), (65536 + q1[t * 2], "outside -1..2024")] {
        let mut x = q1.clone();
        x[t * 2] = v;
        refused(env.expand(&q0, &x, 2, 2, 1), want);
        refused(env.expand(&q0, &x, 2, 2, 1), &format!("pairs1 game {} column 0", t));
    }
    let m = layout::pair_mask(&env.slot(t).truth[1]);
    let bad = (0..N_PAIRS as i32).find(|&p| !m[p as usize]).unwrap();
    let mut x = q1.clone();
    x[t * 2 + 1] = bad;
    refused(env.expand(&q0, &x, 2, 2, 1), &format!("pairs1 game {} column 1: pair {}", t, bad));
    // shapes
    refused(env.expand(&q0[1..], &q1, 2, 2, 1), "pairs0 has");
    refused(env.expand(&q0, &q1, 2, 3, 1), "pairs1 has");
    // the byte limit, at the boundary
    let one = env.expand(&q0, &q1, 2, 2, 1).unwrap();
    let c = one.len() as u64;
    assert!(c > 0);
    let per = cell_bytes() as u64;
    assert!(env.expand_limited(&q0, &q1, 2, 2, 1, c * per).is_ok(), "at the limit");
    refused(env.expand_limited(&q0, &q1, 2, 2, 1, c * per - 1), &format!("{} cells need about", c));
    // empty tables and empty children: every call works
    let empty = env.expand(&[], &[], 0, 0, 1).unwrap();
    assert!(empty.is_empty());
    let zero_k = env.expand(&vec![-1; n], &[], 1, 0, 1).unwrap();
    assert!(zero_k.is_empty());
    let mut deeper = empty.expand(&[], &[], 3, 0, 1).unwrap();
    assert!(deeper.is_empty() && deeper.origin().is_empty() && deeper.done().is_empty() && deeper.winner().is_empty());
    deeper.act(&[]).unwrap();
    let mut b = DOpenBufs::new(0);
    deeper.observe_open(None, b.batch(), None).unwrap();
    deeper.observe_open(Some(1), b.batch(), None).unwrap();
    assert!(deeper.expand_limited(&[], &[], 0, 0, 0, 0).unwrap().is_empty());
    assert_eq!(env_text(&env), before, "nothing changed");

    // an ended game (kept after its end) and a stuck game: refused with candidates, skipped with all -1
    let mut kept = seat_env(pool, cfg(8, 20), 1);
    kept.set_keep_end(true);
    let e = loop {
        if let Some(e) = (0..kept.len()).find(|&k| kept.slot(k).ended) {
            break e;
        }
        let acts = random_acts(&kept, 20, kept.decisions);
        kept.act(&acts).unwrap();
    };
    let before = env_text(&kept);
    let (mut p0, mut p1) = (vec![-1i32; kept.len()], vec![-1i32; kept.len()]);
    assert!(kept.expand(&p0, &p1, 1, 1, 0).unwrap().is_empty());
    p0[e] = 0;
    p1[e] = 0;
    refused(kept.expand(&p0, &p1, 1, 1, 0), &format!("game {} is finished", e));
    assert_eq!(env_text(&kept), before);

    let no_choice = six(|_| set("Garchomp", "", "Arena Trap", &["Iron Defense"]));
    let foes = six(|i| set(["Snorlax", "Toxapex", "Corviknight", "Clefable", "Hippowdon", "Garchomp"][i], "", "Pressure", &["Body Slam", "Protect", "Earthquake", "Iron Defense"]));
    let mut teams = vec![no_choice; 100];
    teams.push(foes);
    let stuck_pool = built_pool(&teams);
    let mut stuck = None;
    'seeds: for seed in 0..40u64 {
        let Ok(mut env) = DoublesEnv::new_per_seat(stuck_pool.clone(), DConfig { games: 1, seed, max_steps: 2, stop_on_unimplemented: true }, ["random", "random"]) else { continue };
        for call in 0..2000u64 {
            let acts = random_acts(&env, seed, call);
            if env.act(&acts).is_err() {
                stuck = Some(env);
                break 'seeds;
            }
        }
    }
    let env = stuck.expect("a stuck game");
    let before = env_text(&env);
    assert!(env.expand(&[-1], &[-1], 1, 1, 0).unwrap().is_empty());
    refused(env.expand(&[0], &[0], 1, 1, 0), "game 0 is stuck");
    assert_eq!(env_text(&env), before);
}

// ---------------------------------------------------------------------------------------------- observation

/// Finished cells observe as zeros with kind 255 for either seat, over a reused `out` that held other data;
/// `pending` gives (0, 255); every observation passes `check`; a live cell's `episode` is the origin's, its
/// `turn` not smaller and its `decision` greater, rising over its later stops.
#[test]
fn cell_observations() {
    let pool = pivot_pool();
    let mut env = seat_env(pool, cfg(16, 21), 1);
    let (mut finished, mut live) = (0, 0);
    for call in 0..40u64 {
        let (p0, p1) = table(&env_slots(&env), 4, call, at_turn);
        let mut child = env.expand(&p0, &p1, 4, 4, call).unwrap();
        let n = child.len();
        let mut last = vec![-1i64; n];
        for round in 0..6u64 {
            for seat in [0u8, 1] {
                let mut b = DOpenBufs::new(n);
                let mut held = DOpenBufs::new(n);
                child.observe_open(Some(1 - seat), held.batch(), None).unwrap();
                b = DOpenBufs { rows: vec![0.5; b.rows.len()], kind: vec![9; n], decision: vec![77; n], ..held.clone() };
                child.observe_open(Some(seat), b.batch(), None).unwrap();
                for c in 0..n {
                    let (o, e) = b.get(c);
                    check(o.view(), &e).unwrap_or_else(|m| panic!("cell {} seat {}: {}", c, seat, m));
                    if child.done()[c] != 0 {
                        assert_eq!(e, OpenEntries { kind: KIND_ENDED, ..OpenEntries::default() });
                        assert_eq!(o, DOpen::default());
                        assert_eq!(child.pending(c), (0, KIND_FINISHED));
                        finished += 1;
                        continue;
                    }
                    let og = env.slot(child.origin()[c].0 as usize);
                    assert_eq!((e.slot, e.episode), (c as i32, og.episode));
                    assert!(e.turn >= og.state.turn && e.decision > og.decision as i64);
                    assert!(e.decision >= last[c]);
                    live += 1;
                }
            }
            for c in 0..n {
                if child.done()[c] == 0 {
                    assert!(child.slot(c).decision as i64 > last[c] || round == 0 && last[c] < 0);
                    last[c] = child.slot(c).decision as i64;
                }
            }
            // every live cell answered once more (a replace or the next turn's decision)
            let acts: Vec<i32> = (0..n)
                .map(|c| {
                    if child.done()[c] != 0 {
                        return -1;
                    }
                    let s = child.slot(c);
                    let l = legal(&s.truth[s.pending.seat as usize]);
                    l[Rng::new(mix(mix(call, round), c as u64)).below(l.len())] as i32
                })
                .collect();
            child.act(&acts).unwrap();
        }
        let acts = random_acts(&env, 21, call);
        env.act(&acts).unwrap();
    }
    assert!(finished > 0 && live > 0, "{} {}", finished, live);
}

/// The bare replay and the hand path agree with each other on a cell's first step (the oracle itself).
#[test]
fn the_oracles_agree() {
    let pool = coverage();
    let mut env = seat_env(pool.clone(), cfg(16, 22), 1);
    let c5 = *env.config();
    let mut n = 0;
    for call in 0..60u64 {
        for g in 0..env.len() {
            let s = env.slot(g);
            if s.pending.kind != DKind::Turn {
                continue;
            }
            let (l0, l1) = (legal(&s.truth[0]), legal(&s.truth[1]));
            let (a, b) = (l0[call as usize % l0.len()], l1[g % l1.len()]);
            let (h, _) = hand_cell(s, &c5, &pool, call, a, b);
            let bare = bare_cell(s, call, a, b, c5.max_steps);
            if bare.stop != BareStop::Error {
                assert_eq!(h.state, bare.state);
                assert_eq!(h.act_rows, bare.rows);
                n += 1;
            }
        }
        let acts = random_acts(&env, 22, call);
        env.act(&acts).unwrap();
    }
    let _ = hand_act;
    assert!(n > 200);
}
