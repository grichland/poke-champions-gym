//! The open observation's twin check (`open_twin`, the code behind the `doubles_open_twin` tool) on a small
//! number of games: no mismatch and no check failure on the shipped pool and the coverage teams, every
//! decision kind compared for every twin variant, the other seat's answers with each kind of pair, choices
//! still queued compared, and the same report at 1 and 4 threads. Both seats are asked in the middle of a
//! turn only when both sides must replace at once, which random play on the shipped pool almost never
//! reaches: built pivot teams compare the other seat's choice there. A view that marks a member of the other
//! side brought before it has entered is a mismatch; a game played as it is shows none.

#[path = "../../bench/src/open_twin.rs"]
mod open_twin;

use cg_engine::sim::outcome::Seeded;
use env::doubles::{seat_picks, DConfig, DCounters, DCtx, DSlot, N_PAIRS};
use env::ruleset::{Ruleset, DEFAULT_DOUBLES};
use env::teams::{mix, read_file, TeamMode, TeamPool};
use open_twin::{check_seen, entered, run, text, Opts, Report, SEEN_OBS, SEEN_VIEW};
use players::doubles::view::DView;
use players::Rng;
use std::sync::Arc;

fn pool(path: &str) -> TeamPool {
    let rs = Ruleset::load(DEFAULT_DOUBLES).expect("the doubles ruleset");
    let text = read_file(&format!("{}/../{}", env!("CARGO_MANIFEST_DIR"), path)).expect("teams file");
    TeamPool::read_under(&text, Some(Arc::new(rs))).expect("teams").at_least_two().expect("two teams")
}

fn opts(games: usize, seed: u64, threads: usize) -> Opts {
    Opts { games, seed, threads, max_steps: 300, pickers: ["random", "random"] }
}

#[test]
fn twins_see_the_same_on_the_shipped_pool() {
    let p = pool("python/champions_gym/data/teams_doubles.json");
    let r = run(&p, &opts(400, 5, 4));
    let t = text(&r, "shipped pool");
    eprintln!("{}", t);
    assert!(r.clean(), "{}", t);
    assert_eq!(r.games, 400);
    for v in 0..3 {
        assert!(r.accepted[v] > 300, "variant {}: {}", v, t);
        assert!(r.compared[v].iter().all(|&n| n > 0), "variant {}: every decision kind compared: {}", v, t);
        assert!(r.compared_not_pending[v] > 0, "{}", t);
    }
    assert!(r.other_seat[0] > 0 && r.other_seat[1] > 0, "{}", t);
    assert!(r.other_seat_with.iter().all(|&n| n > 0), "a Mega pair, a switch pair, a target pair: {}", t);
    assert!(r.queued_compared[2] > 0, "choices still queued compared at a replace in the middle of a turn: {}", t);
    assert!(r.queue_edits.iter().all(|&n| n > 0), "queued moves edited: {}", t);
    let stopped: u64 = r.stopped.values().sum();
    assert_eq!(stopped, r.accepted.iter().sum::<u64>(), "every pair is accounted for: {}", t);
    assert_eq!(r, run(&p, &opts(400, 5, 1)), "the same report at 1 and 4 threads");
}

#[test]
fn twins_see_the_same_on_the_coverage_teams() {
    let p = pool("tools/rig/data/doubles/coverage_teams.json");
    let r = run(&p, &opts(300, 6, 4));
    let t = text(&r, "coverage teams");
    eprintln!("{}", t);
    assert!(r.clean(), "{}", t);
    for v in 0..3 {
        assert!(r.accepted[v] > 200 && r.compared[v][0] > 0 && r.compared[v][1] > 0, "variant {}: {}", v, t);
    }
}

/// One set, read without a ruleset.
fn set(sp: &str, item: &str, ab: &str, mv: &[&str]) -> String {
    let moves: Vec<String> = mv.iter().map(|m| format!("{:?}", m)).collect();
    let item = if item.is_empty() { String::new() } else { format!(r#""item":"{}","#, item) };
    format!(r#"{{"species":"{}",{}"ability":"{}","moves":[{}],"nature":"Serious","gender":"M","level":50}}"#, sp, item, ab, moves.join(","))
}

#[test]
fn the_other_seats_choice_at_a_replace_in_the_middle_of_a_turn() {
    // both sides pivot into Eject Button holders, so both seats are asked in the middle of a turn
    let pivot = |sp: &str| set(sp, "Eject Button", "Pressure", &["U-turn", "Volt Switch", "Protect", "Body Slam"]);
    let sp = ["Scizor", "Rotom", "Pawmot", "Raichu", "Jolteon", "Snorlax"];
    let team = |k: usize| format!("[{}]", (0..6).map(|i| pivot(sp[(i + k) % 6])).collect::<Vec<_>>().join(","));
    let json = format!("[{},{},{}]", team(0), team(2), team(4));
    let p = TeamPool::read(&json).expect("teams");
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    let r = run(&p.at_least_two().expect("two teams"), &opts(300, 7, 4));
    let t = text(&r, "pivots and Eject Button");
    eprintln!("{}", t);
    assert!(r.clean(), "{}", t);
    assert!(r.other_seat[2] > 0, "the other seat's choice at a replace in the middle of a turn: {}", t);
}

/// Game `g` of the shipped pool at its first decision, drawn as the twin check draws it, with its picks.
fn first_decision(p: &TeamPool, cfg: &DConfig, g: usize) -> Option<(DSlot, [[u8; 4]; 2])> {
    let seed = mix(mix(cfg.seed, g as u64), 0);
    let (ids, teams) = p.draw(&mut Seeded::new(seed), TeamMode::AsGiven);
    let views = [DView::preview(0, &teams[0], &teams[1]), DView::preview(1, &teams[1], &teams[0])];
    let picks = seat_picks(["random", "random"], &views, seed);
    let mut c = DCounters::default();
    let mut cxx = DCtx { cfg, pool: p, c: &mut c };
    let mut s = DSlot::seat_with(&mut cxx, g, teams, ids, picks, seed, ["random", "random"]).ok()?;
    s.keep_end = true;
    Some((s, picks))
}

#[test]
fn a_member_marked_brought_before_it_entered_is_a_mismatch() {
    let p = pool("python/champions_gym/data/teams_doubles.json");
    let cfg = DConfig { games: 1, seed: 11, max_steps: 300, stop_on_unimplemented: true };
    let (mut s, picks) = (0..50).find_map(|g| first_decision(&p, &cfg, g)).expect("a game with a decision");
    let mut rec = [0u8; 2];
    entered(&mut rec, &s.act_rows, &picks);
    let mut rep = Report::default();
    check_seen(&s, rec, &mut rep, "as played");
    assert_eq!(rep.mismatches, 0, "{:?}", rep.first);
    // seat 0's view marks a member side 1 brought that has not entered
    let r = picks[1].iter().copied().chain(0..6).find(|&r| rec[1] & 1 << r == 0).expect("a member not entered") as usize;
    s.open_views.as_mut().expect("open views")[0].sides[1].mons[r].brought = true;
    let mut rep = Report::default();
    check_seen(&s, rec, &mut rep, "doctored");
    assert!(!rep.clean(), "{:?}", rep);
    assert_eq!(rep.mismatch_kinds.get(SEEN_VIEW), Some(&1), "{:?}", rep.mismatch_kinds);
    assert_eq!(rep.mismatch_kinds.get(SEEN_OBS), Some(&1), "{:?}", rep.mismatch_kinds);
    assert_eq!(rep.mismatches, 2, "{:?}", rep.first);
    assert!(rep.first.iter().all(|f| f.contains("seat 0")), "{:?}", rep.first);
}

#[test]
fn games_played_as_they_are_show_only_members_that_entered() {
    let p = pool("python/champions_gym/data/teams_doubles.json");
    let cfg = DConfig { games: 1, seed: 12, max_steps: 300, stop_on_unimplemented: true };
    let mut rep = Report::default();
    let mut most = 0;
    for g in 0..20 {
        let Some((mut s, picks)) = first_decision(&p, &cfg, g) else { continue };
        let mut rec = [0u8; 2];
        entered(&mut rec, &s.act_rows, &picks);
        let mut rng = Rng::new(mix(cfg.seed, g as u64));
        loop {
            check_seen(&s, rec, &mut rep, &format!("game {} decision {}", g, s.decision));
            let pm = s.pair_mask();
            let legal: Vec<u16> = (0..N_PAIRS as u16).filter(|&q| pm[q as usize]).collect();
            let mut c = DCounters::default();
            let mut cxx = DCtx { cfg: &cfg, pool: &p, c: &mut c };
            let done = s.act_pair(&mut cxx, legal[rng.below(legal.len())]).is_some();
            entered(&mut rec, &s.act_rows, &picks);
            most = most.max(rec[0].count_ones()).max(rec[1].count_ones());
            if done {
                break;
            }
        }
    }
    assert_eq!(rep.mismatches, 0, "{:?}", rep.first);
    assert!(rep.clean(), "{:?}", rep.first);
    assert!(rep.seen_views > 100 && rep.seen_observations == rep.seen_views, "{:?}", rep);
    assert_eq!(most, 4, "some side showed all four");
}
