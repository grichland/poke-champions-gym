//! The replay environment over sets written from engine games (and made-up changes of them for the cuts and
//! the games left out); the recorder of a per-seat slot; the columns of the open observation that read HP;
//! the silent panic hook.

use env::doubles::open::DOpenBufs;
use env::doubles::replays::*;
use env::doubles::{layout, DConfig, DCounters, DCtx, DSlot, N_PAIRS};
use env::ruleset::{Ruleset, DEFAULT_DOUBLES};
use env::teams::{mix, read_file, TeamPool};
use ingest::write::HpMode;
use obs::doubles::layout as ol;
use obs::doubles::open::{self as op, check, DOpen, OpenEntries, ACTION_COLS, LENS, POS_COLS, ROW, ROW_COLS, SLOT_COLS};
use players::Rng;
use std::sync::Arc;

fn repo(path: &str) -> String {
    format!("{}/../{}", env!("CARGO_MANIFEST_DIR"), path)
}

fn pool_text() -> String {
    read_file(&repo("python/champions_gym/data/teams_doubles.json")).expect("teams file")
}

fn pool_under(text: &str) -> Arc<TeamPool> {
    let rs = Ruleset::load(DEFAULT_DOUBLES).expect("the doubles ruleset");
    Arc::new(TeamPool::read_under(text, Some(Arc::new(rs))).expect("teams"))
}

/// One asked decision of an engine game: the pending seat's entries and the pair played.
#[derive(Clone, Debug)]
struct Eng {
    entries: OpenEntries,
    pair: u16,
}

struct EngGame {
    picks: [[u8; 4]; 2],
    decisions: Vec<Eng>,
}

/// Four distinct roster members: two leads, then two in the back, each pair ascending.
fn draw_picks(rng: &mut Rng) -> [u8; 4] {
    let mut r: [u8; 6] = [0, 1, 2, 3, 4, 5];
    for k in 0..4 {
        let j = k + rng.below(6 - k);
        r.swap(k, j);
    }
    [r[0].min(r[1]), r[0].max(r[1]), r[2].min(r[3]), r[2].max(r[3])]
}

/// `n` engine games with random legal pairs, recorded and written as set records.
fn engine_games(pool: &Arc<TeamPool>, n: usize, seed: u64, mode: HpMode, true_picks: bool) -> (Vec<Record>, Vec<EngGame>) {
    let cfg = DConfig { games: 1, seed, max_steps: 300, stop_on_unimplemented: true };
    let mut c = DCounters::default();
    let (mut recs, mut games) = (Vec::new(), Vec::new());
    let mut g = 0u64;
    while recs.len() < n {
        g += 1;
        assert!(g < 50 * n as u64 + 100, "too many engine games refused");
        let mut rng = Rng::new(mix(seed, g));
        let (a, b) = (rng.below(pool.teams.len()), rng.below(pool.teams.len()));
        let picks = [draw_picks(&mut rng), draw_picks(&mut rng)];
        let mut cx = DCtx { cfg: &cfg, pool, c: &mut c };
        let Ok(mut s) = DSlot::seat_with_recorder(&mut cx, 0, [pool.teams[a], pool.teams[b]], [a, b], picks, mix(seed, g), ["random", "random"]) else { continue };
        s.keep_end = true;
        let mut decisions = Vec::new();
        let res = loop {
            let seat = s.pending.seat as usize;
            let m = layout::pair_mask(&s.truth[seat]);
            let legal: Vec<u16> = (0..N_PAIRS).filter(|&p| m[p]).map(|p| p as u16).collect();
            let pair = legal[rng.below(legal.len())];
            let mut o = DOpen::default();
            let entries = s.observe_open(seat, &mut o);
            decisions.push(Eng { entries, pair });
            if let Some(r) = s.act_pair(&mut cx, pair) {
                break r;
            }
        };
        if res.truncated {
            continue;
        }
        let trace = s.trace.0.take().expect("a trace");
        let lines = trace_lines(&trace, [&pool.teams[a][..], &pool.teams[b][..]], picks, mode);
        recs.push(Record {
            lines,
            teams: [pool.file_index[a] as u32, pool.file_index[b] as u32],
            format: 0,
            series: -1,
            series_game: 0,
            rating: [-1, -1],
            winner: res.winner.map_or(-1, |w| w as i8),
            end: 0,
            held_out: false,
            true_picks: true_picks.then_some(picks),
        });
        games.push(EngGame { picks, decisions });
    }
    (recs, games)
}

/// One step of the environment: the pending batch, the other seat's, the labels, the results before the step.
#[derive(Clone, Debug, PartialEq)]
struct Frame {
    seat: Vec<u8>,
    kind: Vec<u8>,
    pending: DOpenBufs,
    labels: DReplayLabelBufs,
}

fn frame(r: &DReplays) -> Frame {
    let n = r.len();
    let (mut seat, mut kind) = (vec![0; n], vec![0; n]);
    r.pending(&mut seat, &mut kind);
    let mut pending = DOpenBufs::new(n);
    r.observe_open(None, pending.batch(), None).expect("observe");
    let mut labels = DReplayLabelBufs::new(n);
    r.labels(&mut labels.out()).expect("labels");
    Frame { seat, kind, pending, labels }
}

/// Every frame until no game has a decision left, with the results after each step.
fn run(r: &mut DReplays) -> (Vec<Frame>, Vec<Vec<RResult>>) {
    let (mut frames, mut results) = (Vec::new(), Vec::new());
    for _ in 0..2000 {
        let f = frame(r);
        let all_done = f.kind.iter().all(|&k| k == 255);
        frames.push(f);
        if all_done {
            return (frames, results);
        }
        r.step().expect("step");
        results.push(r.results().to_vec());
    }
    panic!("the games did not end");
}

fn replays(pool: &Arc<TeamPool>, recs: &[Record], threads: usize) -> DReplays {
    DReplays::with_pool(pool.clone(), recs, None, threads, MAX_REPLAY_BYTES).expect("replays")
}

// --------------------------------------------------------------------------------------------- read back

#[test]
fn engine_games_read_back_give_the_engines_decisions() {
    let pool = pool_under(&pool_text());
    let (recs, games) = engine_games(&pool, 20, 11, HpMode::Exact, true);
    let mut r = replays(&pool, &recs, 1);
    assert_eq!(r.len(), 20, "{:?}", r.report().left_out);
    for (g, e) in games.iter().enumerate() {
        for side in 0..2 {
            assert_eq!(r.replay(g).picks()[side].order, e.picks[side], "game {} side {}", g, side);
        }
    }
    let mut at = vec![0usize; r.len()];
    let (frames, _) = run(&mut r);
    for f in &frames {
        for g in 0..r.len() {
            if f.kind[g] == 255 {
                assert_eq!(at[g], games[g].decisions.len(), "game {}: decisions", g);
                continue;
            }
            let e = &games[g].decisions[at[g]].entries;
            let (_, mine) = f.pending.get(g);
            assert_eq!((mine.seat, mine.kind, mine.decision, mine.turn, mine.pending, mine.has_decision), (e.seat, e.kind, e.decision, e.turn, e.pending, e.has_decision), "game {} decision {}", g, at[g]);
            let p = games[g].decisions[at[g]].pair as usize;
            let (l, rr) = (p / 45, p % 45);
            let lab = &f.labels;
            assert!(lab.left_allowed[g * 45 + l] == 1 && lab.right_allowed[g * 45 + rr] == 1, "game {} decision {}: the true pair is not allowed", g, at[g]);
            assert!(lab.pair[g] == -1 || lab.pair[g] as usize == p, "game {} decision {}: pair", g, at[g]);
            at[g] += 1;
        }
    }
    let rep = r.report();
    assert!(rep.cut.is_empty() && rep.left_out.is_empty(), "{:?}", rep);
}

#[test]
fn a_finished_game_gives_kind_255_and_zeros_and_is_done_once() {
    let pool = pool_under(&pool_text());
    let (recs, _) = engine_games(&pool, 6, 12, HpMode::Public, false);
    let mut r = replays(&pool, &recs, 1);
    let (frames, results) = run(&mut r);
    let mut done = vec![0; r.len()];
    for rs in &results {
        for (g, x) in rs.iter().enumerate() {
            done[g] += x.done as usize;
        }
    }
    assert_eq!(done, vec![1; r.len()]);
    let last = frames.last().unwrap();
    for g in 0..r.len() {
        let (o, e) = last.pending.get(g);
        assert_eq!(e, OpenEntries { kind: 255, ..OpenEntries::default() });
        check(o.view(), &e).expect("the check of an ended game");
        assert_eq!(last.labels.pair[g], -1);
        assert!(last.labels.left_allowed[g * 45..(g + 1) * 45].iter().all(|x| *x == 0));
        assert_eq!(&last.labels.team[2 * g..2 * g + 2], &[0, 0]);
    }
    let before = r.results().to_vec();
    r.step().unwrap();
    assert!(r.results().iter().all(|x| !x.done));
    assert_eq!(frame(&r), *last);
    for (a, b) in before.iter().zip(r.results()) {
        assert_eq!((a.winner, a.turns, a.cut, a.episode), (b.winner, b.turns, b.cut, b.episode));
    }
    // one set of buffers reused for every frame, filled with a pattern first: every frame equals the fresh one
    r.reset().unwrap();
    let n = r.len();
    let (mut pending, mut labels) = (dirty_open(n), dirty_labels(n));
    for (k, f) in frames.iter().enumerate() {
        r.observe_open(None, pending.batch(), None).unwrap();
        r.labels(&mut labels.out()).unwrap();
        assert!(pending == f.pending, "frame {}: the observation keeps old values", k);
        assert!(labels == f.labels, "frame {}: the labels keep old values", k);
        if k + 1 < frames.len() {
            r.step().unwrap();
        }
    }
}

/// Open buffers holding a non-zero pattern everywhere.
fn dirty_open(n: usize) -> DOpenBufs {
    let mut b = DOpenBufs::new(n);
    for v in [&mut b.rows, &mut b.field, &mut b.positions, &mut b.last, &mut b.context, &mut b.actions] {
        v.fill(7.5);
    }
    for v in [&mut b.row_ids, &mut b.pos_rows, &mut b.last_ids, &mut b.action_ids, &mut b.slot] {
        v.fill(7);
    }
    for v in [&mut b.pair_mask, &mut b.seat, &mut b.kind, &mut b.pending, &mut b.has_decision] {
        v.fill(7);
    }
    b.episode.fill(7);
    b.decision.fill(7);
    b.turn.fill(7);
    b
}

/// Label buffers holding a non-zero pattern everywhere.
fn dirty_labels(n: usize) -> DReplayLabelBufs {
    let mut b = DReplayLabelBufs::new(n);
    for v in [&mut b.left_allowed, &mut b.right_allowed, &mut b.forfeit, &mut b.format, &mut b.series_game, &mut b.completed] {
        v.fill(7);
    }
    b.pair.fill(7);
    b.team.fill(7);
    b.outcome.fill(7);
    b.rating.fill(7);
    b
}

#[test]
fn the_other_seat_sees_the_pending_decision_and_its_own_mask() {
    let pool = pool_under(&pool_text());
    let (recs, _) = engine_games(&pool, 8, 13, HpMode::Exact, true);
    let mut r = replays(&pool, &recs, 1);
    let mut seen = 0;
    for _ in 0..400 {
        let n = r.len();
        let (mut seat, mut kind) = (vec![0; n], vec![0; n]);
        r.pending(&mut seat, &mut kind);
        if kind.iter().all(|&k| k == 255) {
            break;
        }
        let mut pend = DOpenBufs::new(n);
        r.observe_open(None, pend.batch(), None).unwrap();
        for s in 0..2u8 {
            let mut b = DOpenBufs::new(n);
            r.observe_open(Some(s), b.batch(), None).unwrap();
            for g in (0..n).filter(|&g| kind[g] != 255 && seat[g] != s) {
                let (o, e) = b.get(g);
                let (_, pe) = pend.get(g);
                check(o.view(), &e).expect("check");
                assert_eq!((e.seat, e.pending, e.kind, e.decision, e.turn), (s, 0, pe.kind, pe.decision, pe.turn));
                let m = r.pair_mask(g, s as usize).unwrap();
                assert!(o.pair_mask.as_flattened().iter().zip(m.iter()).all(|(a, b)| (*a == 1) == *b));
                assert_eq!(e.has_decision as usize, (m.iter().filter(|x| **x).count() >= 2) as usize);
                seen += 1;
            }
        }
        r.step().unwrap();
    }
    assert!(seen > 50, "{}", seen);
}

#[test]
fn any_thread_count_gives_the_same_batches_and_results() {
    let pool = pool_under(&pool_text());
    let (recs, _) = engine_games(&pool, 40, 14, HpMode::Public, false);
    let base = run(&mut replays(&pool, &recs, 1));
    for t in [2, 8] {
        assert!(run(&mut replays(&pool, &recs, t)) == base, "threads {}", t);
    }
    let (a, b) = (replays(&pool, &recs, 1), replays(&pool, &recs, 8));
    assert_eq!(a.report(), b.report());
}

#[test]
fn reset_gives_the_first_batch_again() {
    let pool = pool_under(&pool_text());
    let (recs, _) = engine_games(&pool, 10, 15, HpMode::Public, false);
    let mut r = replays(&pool, &recs, 2);
    let first = frame(&r);
    let rep0 = r.report();
    for _ in 0..5 {
        r.step().unwrap();
    }
    assert_ne!(frame(&r), first);
    r.reset().unwrap();
    assert_eq!(frame(&r), first);
    assert_eq!(r.report(), rep0);
    assert!(r.results().iter().all(|x| !x.done));
    assert_eq!(r.episodes(), (0..10).collect::<Vec<u64>>().as_slice());
}

#[test]
fn a_selection_gives_the_same_rows_for_the_same_games() {
    let pool = pool_under(&pool_text());
    let (recs, _) = engine_games(&pool, 12, 16, HpMode::Public, false);
    let all = run(&mut replays(&pool, &recs, 1)).0;
    let pick = [9usize, 2, 5];
    let mut r = DReplays::with_pool(pool.clone(), &recs, Some(&pick), 1, MAX_REPLAY_BYTES).unwrap();
    assert_eq!(r.episodes(), &[9, 2, 5]);
    let sub = run(&mut r).0;
    // the games are walked independently: frame k of a game is the same in both runs while the game lasts
    for (k, f) in sub.iter().enumerate() {
        for (i, &g) in pick.iter().enumerate() {
            let Some(a) = all.get(k) else { continue };
            let (oa, mut ea) = a.pending.get(g);
            let (ob, mut eb) = f.pending.get(i);
            assert_eq!(oa, ob, "frame {} game {}", k, g);
            if ea.kind != 255 {
                assert_eq!((ea.slot, eb.slot), (g as i32, i as i32));
            }
            ea.slot = 0;
            eb.slot = 0;
            assert_eq!(ea, eb);
            assert_eq!(a.labels.pair[g], f.labels.pair[i]);
        }
    }
    let e = DReplays::with_pool(pool.clone(), &recs, Some(&[1, 12]), 1, MAX_REPLAY_BYTES).err().unwrap();
    assert!(e.contains("index 12"), "{}", e);
    let e = DReplays::with_pool(pool.clone(), &recs, Some(&[3, 1, 3]), 1, MAX_REPLAY_BYTES).err().unwrap();
    assert!(e.contains("index 3") && e.contains("twice"), "{}", e);
}

// --------------------------------------------------------------------------------------------- cuts

/// The decisions (seat, decision, step) a game gives until it ends, and its last result.
fn walk_one(pool: &Arc<TeamPool>, rec: &Record) -> (Vec<(u8, i64, usize)>, RResult, DReplays) {
    let r = replays(pool, std::slice::from_ref(rec), 1);
    assert_eq!(r.len(), 1, "{:?}", r.report().left_out);
    walk_kept(r)
}

/// `walk_one` of a game the environment kept.
fn walk_kept(mut r: DReplays) -> (Vec<(u8, i64, usize)>, RResult, DReplays) {
    let mut out = Vec::new();
    let mut last = r.results()[0];
    loop {
        let f = frame(&r);
        if f.kind[0] == 255 {
            return (out, last, r);
        }
        out.push((f.seat[0], f.pending.decision[0], r.visit(0).unwrap().step));
        r.step().unwrap();
        last = r.results()[0];
    }
}

fn turn_line(lines: &[String], t: u32) -> usize {
    lines.iter().position(|l| *l == format!("|turn|{}", t)).expect("a turn line")
}

#[test]
fn an_unplaced_line_cuts_the_game_and_keeps_the_earlier_turns() {
    let pool = pool_under(&pool_text());
    let (recs, _) = engine_games(&pool, 30, 17, HpMode::Public, true);
    let rec = recs.iter().find(|r| r.lines.iter().any(|l| l == "|turn|4")).expect("a game of four turns").clone();
    let (full, _, _) = walk_one(&pool, &rec);
    let mut bad = rec.clone();
    let at = turn_line(&bad.lines, 3);
    bad.lines.insert(at + 2, "|-damage|p1: Markerchu|50/100".into());
    let (kept, res, r) = walk_one(&pool, &bad);
    assert!(res.done && res.cut, "{:?}", res);
    assert_eq!(res.winner, rec.winner);
    let cut = r.cut(0).expect("a cut").clone();
    assert_eq!((cut.cause, cut.turn), (CutCause::Unplaced, 3));
    let before: Vec<_> = full.iter().take_while(|d| d.2 < cut.step).cloned().collect();
    assert!(!before.is_empty());
    assert_eq!(kept, before);
    assert!(!format!("{:?} {:?}", r.report(), cut).contains("Markerchu"));
}

#[test]
fn a_label_miss_cuts_the_whole_step_and_keeps_the_earlier_ones() {
    let pool = pool_under(&pool_text());
    let (recs, _) = engine_games(&pool, 40, 18, HpMode::Exact, true);
    let mut done = 0;
    // a move line of turn 2 or later named as another move: what refuses it first is the reader (a line it
    // cannot place) or the label; the label cuts are the ones checked here
    'games: for rec in recs.iter().filter(|r| r.lines.iter().any(|l| l == "|turn|3")) {
        let r0 = replays(&pool, std::slice::from_ref(rec), 1);
        if r0.is_empty() {
            continue;
        }
        let (full, _, _) = walk_kept(r0);
        let from = turn_line(&rec.lines, 2);
        for i in (from..rec.lines.len()).filter(|&i| rec.lines[i].starts_with("|move|p1a: ") || rec.lines[i].starts_with("|move|p2a: ")) {
            for other in ["Nasty Plot", "Swords Dance", "Calm Mind", "Splash"] {
                let mut f: Vec<String> = rec.lines[i].split('|').map(str::to_string).collect();
                if f[3] == other {
                    continue;
                }
                f[3] = other.into();
                let mut bad = rec.clone();
                bad.lines[i] = f.join("|");
                let r = replays(&pool, std::slice::from_ref(&bad), 1);
                if r.is_empty() {
                    continue;
                }
                let (kept, res, r) = walk_kept(r);
                let Some(cut) = r.cut(0).cloned() else { continue };
                if !matches!(cut.cause, CutCause::Label(_)) {
                    continue;
                }
                assert!(res.cut && res.done);
                assert_eq!(res.winner, rec.winner);
                let before: Vec<_> = full.iter().take_while(|d| d.2 < cut.step).cloned().collect();
                assert_eq!(kept, before);
                assert!(full.iter().any(|d| d.2 == cut.step), "the cut step was an asked one");
                done += 1;
                continue 'games;
            }
        }
    }
    assert!(done >= 3, "{}", done);
}

#[test]
fn games_left_out_are_counted_by_reason() {
    let text = pool_text();
    // one team the ruleset cannot accept, after the others
    let bad_team = r#"[{"species":"Pikachu","ability":"Static","moves":["Thunderbolt"],"nature":"Serious","level":50}]"#;
    let text2 = format!("{},{}]", text.trim_end().trim_end_matches(']'), bad_team);
    let pool = pool_under(&text2);
    let refused = pool.file_count - 1;
    assert!(!pool.file_index.contains(&refused));
    let (recs, _) = engine_games(&pool, 4, 19, HpMode::Public, false);
    let ok = recs[0].clone();
    let mut games = vec![ok.clone()];
    // a Pokémon with Illusion on the roster
    let mut ill = ok.clone();
    let i = ill.lines.iter().position(|l| l.starts_with("|poke|p1|")).unwrap();
    ill.lines[i] = "|poke|p1|Zoroark, L50, M|".into();
    games.push(ill);
    // the teams of another game
    let mut mism = ok.clone();
    mism.teams = recs.iter().map(|r| r.teams).find(|t| *t != ok.teams && t[0] != ok.teams[0]).unwrap();
    games.push(mism);
    // the leads shown and then the result: no decision
    let mut none = ok.clone();
    let t1 = turn_line(&none.lines, 1);
    none.lines.truncate(t1);
    none.lines.push("|win|p1".into());
    games.push(none);
    // a team the ruleset refused
    let mut refd = ok.clone();
    refd.teams[1] = refused as u32;
    games.push(refd);
    // a team number outside the list
    let mut far = ok.clone();
    far.teams[0] = 100_000;
    games.push(far);
    // one lead of side 2 never shown
    let mut lead = ok.clone();
    let t1 = turn_line(&lead.lines, 1);
    let j = (0..t1).find(|&j| lead.lines[j].starts_with("|switch|p2b: ")).unwrap();
    lead.lines.remove(j);
    games.push(lead);
    // a line that does not parse
    let mut unp = ok.clone();
    unp.lines.insert(3, "not a line".into());
    games.push(unp);
    games.push(recs[1].clone());
    let r = DReplays::with_pool(pool.clone(), &games, None, 1, MAX_REPLAY_BYTES).unwrap();
    let rep = r.report();
    let lo = |l: Left| rep.left_out.get(&l).cloned().unwrap_or_default();
    assert_eq!(lo(Left::Illusion), vec![1]);
    assert_eq!(lo(Left::TeamMismatch), vec![2]);
    assert_eq!(lo(Left::NoDecision), vec![3]);
    assert_eq!(lo(Left::TeamRefused), vec![4]);
    assert_eq!(lo(Left::TeamNumber), vec![5]);
    assert_eq!(lo(Left::LeadsNotShown), vec![6]);
    assert_eq!(lo(Left::Unparsed), vec![7]);
    assert_eq!(r.len(), 2);
    assert_eq!(r.episodes(), &[0, 8]);
    assert_eq!((rep.games_read, rep.games_kept), (9, 2));
}

/// `lines` then `tail`.
fn ended(lines: &[String], tail: &[&str]) -> Vec<String> {
    let mut v = lines.to_vec();
    v.extend(tail.iter().map(|s| s.to_string()));
    v
}

/// The first switch line inside a turn after a move line of the same turn (a replace in the middle of a turn).
fn mid_switch(lines: &[String]) -> Option<usize> {
    let mut moved = false;
    for (i, l) in lines.iter().enumerate() {
        if l.starts_with("|turn|") || l == "|upkeep" {
            moved = false;
        } else if l.starts_with("|move|") {
            moved = true;
        } else if moved && l.starts_with("|switch|") {
            return Some(i);
        }
    }
    None
}

const FORFEIT: [&str; 2] = ["|", "|-message|Someone forfeited."];

#[test]
fn the_forfeit_counts_read_games_ended_by_a_forfeit_or_inactivity_only() {
    let pool = pool_under(&pool_text());
    let (recs, _) = engine_games(&pool, 60, 21, HpMode::Public, true);
    let base = recs.iter().find(|r| r.lines.iter().any(|l| l == "|turn|3")).expect("a game of three turns").clone();
    let t = turn_line(&base.lines, 3);
    // a forfeit after an empty turn, and a tie after an empty turn
    let forfeit = Record { lines: ended(&ended(&base.lines[..=t], &FORFEIT), &["|win|p2"]), winner: 1, end: 1, ..base.clone() };
    let tie = Record { lines: ended(&base.lines[..=t], &["|", "|tie"]), winner: -1, end: 3, ..base.clone() };
    // an inactivity loss while a Pokémon that left inside a turn waits for the one coming in
    let mid = recs
        .iter()
        .filter_map(|r| mid_switch(&r.lines).map(|i| Record { lines: ended(&ended(&r.lines[..i], &FORFEIT), &["|win|p1"]), winner: 0, end: 2, ..r.clone() }))
        .find(|m| {
            let x = replays(&pool, std::slice::from_ref(m), 1);
            x.len() == 1 && x.replay(0).step(x.replay(0).steps() - 1).and_then(|s| s.decision.as_ref()).map_or(false, |d| d.kind == ingest::follow::Kind::MidReplace && !d.played)
        })
        .expect("a game with a replace inside a turn");
    let r = replays(&pool, &[forfeit, tie, mid, base], 1);
    assert_eq!(r.len(), 4, "{:?}", r.report().left_out);
    let rep = r.report();
    // no action in the last step: the empty turn and the replace inside a turn; the tie is neither
    assert_eq!((rep.forfeit_no_action, rep.last_unplayed, rep.last_turn_empty, rep.winner_differs), (2, 2, 1, 0), "{:?}", rep);
}

#[test]
fn the_memory_limit_names_the_games_and_the_limit() {
    let pool = pool_under(&pool_text());
    let (recs, _) = engine_games(&pool, 4, 20, HpMode::Public, false);
    let e = DReplays::with_pool(pool.clone(), &recs, None, 1, 1000).err().expect("over the limit");
    assert!(e.contains("memory") && e.contains("games="), "{}", e);
    assert!(DReplays::with_pool(pool, &recs, None, 1, MAX_REPLAY_BYTES).is_ok());
}

// --------------------------------------------------------------------------------------------- records

const KEYS: [(&str, &str); 9] = [
    ("lines", r#"["|start","|-message|a \"quoted\" word","|-message|café éè"]"#),
    ("teams", "[3,7]"),
    ("format", "1"),
    ("series", "-1"),
    ("series_game", "0"),
    ("rating", "[1500,-1]"),
    ("winner", "0"),
    ("end", "1"),
    ("held_out", "0"),
];

/// A record from `KEYS`, `key` given `value` (None: left out).
fn record_text(key: &str, value: Option<&str>) -> String {
    let parts: Vec<String> = KEYS.iter().filter_map(|(k, v)| if *k == key { value.map(|x| format!("\"{}\":{}", k, x)) } else { Some(format!("\"{}\":{}", k, v)) }).collect();
    format!("{{{}}}", parts.join(","))
}

#[test]
fn a_record_is_read_key_by_key() {
    let r = parse_record(&record_text("", None)).unwrap();
    assert_eq!(r.lines[1], "|-message|a \"quoted\" word");
    assert_eq!(r.lines[2], "|-message|café éè");
    assert_eq!((r.teams, r.format, r.series, r.rating, r.winner, r.end, r.held_out), ([3, 7], 1, -1, [1500, -1], 0, 1, false));
    assert!(r.true_picks.is_none());
    for (v, want) in [("0", false), ("1", true), ("false", false), ("true", true)] {
        assert_eq!(parse_record(&record_text("held_out", Some(v))).unwrap().held_out, want);
    }
    for (key, _) in KEYS {
        let e = parse_record(&record_text(key, None)).err().unwrap_or_else(|| panic!("{} missing was read", key));
        assert!(e.contains(&format!("'{}'", key)), "{}: {}", key, e);
    }
    for (key, v) in [("format", "1.5"), ("series", "9007199254740993"), ("series", "9007199254740992"), ("held_out", "2"), ("teams", "[1]"), ("winner", "\"0\"")] {
        let e = parse_record(&record_text(key, Some(v))).err().unwrap_or_else(|| panic!("{} {} was read", key, v));
        assert!(e.contains(key), "{}: {}", key, e);
    }
    assert_eq!(parse_record(&record_text("series", Some("9007199254740991"))).unwrap().series, 9007199254740991);
}

#[test]
fn a_set_without_a_ruleset_runs_on_the_engines_own_tables() {
    let text = pool_text();
    let plain = Arc::new(TeamPool::read(&text).unwrap());
    let (recs, _) = engine_games(&plain, 8, 21, HpMode::Exact, true);
    let set = ReplaySetIn { teams_json: text.clone(), ruleset: None, games: recs.clone() };
    let mut a = DReplays::new(&set, None, 1).unwrap();
    assert_eq!(a.len(), recs.len());
    let (fa, _) = run(&mut a);
    assert!(a.report().cut.is_empty(), "{:?}", a.report().cut);
    // a ruleset whose tables give every move of these teams eight more PP
    let mut seen = std::collections::BTreeSet::new();
    let mut rows = Vec::new();
    for r in &recs {
        for t in r.teams {
            let k = plain.file_index.iter().position(|&f| f == t as usize).unwrap();
            for m in plain.teams[k].iter().flat_map(|s| s.moves[..s.nmoves as usize].to_vec()) {
                if seen.insert(m.0) {
                    let pp = m.data().max_pp;
                    rows.push(format!(r#"{{"table":"moves","key":"{}","field":"max_pp","id":{},"base":{},"value":{}}}"#, m.id(), m.0, pp, pp as u32 + 8));
                }
            }
        }
    }
    let base = env::ruleset::EMBEDDED.iter().find(|x| x.0 == DEFAULT_DOUBLES).unwrap().1;
    assert!(base.contains(r#""overrides": []"#));
    let changed = base.replacen(r#""overrides": []"#, &format!(r#""overrides": [{}]"#, rows.join(",")), 1);
    let path = format!("{}/replays-more-pp.json", env!("CARGO_TARGET_TMPDIR"));
    std::fs::write(&path, changed).unwrap();
    let set_rs = ReplaySetIn { ruleset: Some(path), ..set };
    let mut b = DReplays::new(&set_rs, None, 1).unwrap();
    let kept: Vec<usize> = b.episodes().iter().map(|&e| e as usize).collect();
    assert!(!kept.is_empty());
    let (fb, _) = run(&mut b);
    let differ = fa.iter().zip(&fb).any(|(x, y)| kept.iter().enumerate().any(|(i, &g)| x.pending.get(g).0 != y.pending.get(i).0));
    assert!(differ, "the ruleset's tables change no observation");
}

// --------------------------------------------------------------------------------------------- the recorder

#[test]
fn the_recorder_keeps_the_current_game_only_and_is_not_copied() {
    let pool = pool_under(&pool_text());
    let cfg = DConfig { games: 1, seed: 5, max_steps: 300, stop_on_unimplemented: true };
    let mut c = DCounters::default();
    let mut rng = Rng::new(77);
    let picks = [[0, 1, 2, 3], [1, 2, 4, 5]];
    let mut cx = DCtx { cfg: &cfg, pool: &pool, c: &mut c };
    let plain = DSlot::seat_with(&mut cx, 0, [pool.teams[0], pool.teams[1]], [0, 1], picks, 9, ["random", "random"]).unwrap();
    assert!(plain.trace.0.is_none());
    let mut s = DSlot::seat_with_recorder(&mut cx, 0, [pool.teams[0], pool.teams[1]], [0, 1], picks, 9, ["random", "random"]).unwrap();
    {
        let t = s.trace.0.as_ref().unwrap();
        assert_eq!(t.steps.len(), s.steps as usize);
        assert_eq!(t.steps.len() + 1, s.act_steps as usize);
        if s.steps == 0 {
            assert_eq!(t.start.1, s.act_rows);
        }
    }
    assert!(s.clone().trace.0.is_none());
    s.keep_end = true;
    let mut played: Vec<(u32, usize, u16)> = Vec::new();
    let mut want_at: Vec<(usize, usize, [cg_engine::sim::doubles::PosChoice; 2])> = Vec::new();
    loop {
        let seat = s.pending.seat as usize;
        let m = layout::pair_mask(&s.truth[seat]);
        let legal: Vec<u16> = (0..N_PAIRS).filter(|&p| m[p]).map(|p| p as u16).collect();
        let p = legal[rng.below(legal.len())];
        let (l, r) = layout::unpair(p);
        let t = s.truth[seat];
        played.push((s.steps, seat, p));
        let want = [layout::pos_choice(&t.pos[0], l).unwrap(), layout::pos_choice(&t.pos[1], r).unwrap()];
        want_at.push((s.steps as usize, seat, want));
        let ended = s.act_pair(&mut cx, p).is_some();
        let tr = s.trace.0.as_ref().unwrap();
        for (k, seat, w) in want_at.iter().filter(|x| x.0 < tr.steps.len()) {
            assert_eq!(tr.steps[*k].choices[*seat], Some(*w), "the pair played at step {}", k);
        }
        want_at.retain(|x| x.0 >= tr.steps.len());
        if ended {
            break;
        }
    }
    let t = s.trace.0.take().unwrap();
    assert_eq!(t.steps.len(), s.steps as usize);
    assert_eq!(t.steps.last().unwrap().after, s.state);
    assert!(!played.is_empty());
    // a slot that restarts: the trace holds the new game only
    let mut s2 = DSlot::seat_with_recorder(&mut cx, 0, [pool.teams[2], pool.teams[3]], [2, 3], picks, 10, ["random", "random"]).unwrap();
    let first_start = s2.trace.0.as_ref().unwrap().start.0;
    loop {
        let seat = s2.pending.seat as usize;
        let m = layout::pair_mask(&s2.truth[seat]);
        let p = (0..N_PAIRS).find(|&p| m[p]).unwrap() as u16;
        if s2.act_pair(&mut cx, p).is_some() {
            break;
        }
    }
    let t2 = s2.trace.0.as_ref().unwrap();
    assert_eq!(t2.steps.len(), s2.steps as usize);
    assert_ne!(t2.start.0, first_start);
}

// --------------------------------------------------------------------------------------------- HP columns

/// The moves whose power reads the user's or the target's HP (the base power arms of the engine's
/// `movefx.rs`: Eruption, Water Spout, Dragon Energy; Flail, Reversal; Hard Press, Crush Grip).
fn hp_power_move(id: i32) -> bool {
    use cg_engine::sim::data::moves;
    [moves::ERUPTION, moves::WATERSPOUT, moves::DRAGONENERGY, moves::FLAIL, moves::REVERSAL, moves::HARDPRESS, moves::CRUSHGRIP].iter().any(|m| obs::vocab::mv(Some(*m)) == id)
}

fn col(t: &[ol::Col], i: usize) -> &'static str {
    t.iter().find(|c| (c.offset..c.offset + c.size).contains(&i)).map_or("?", |c| c.name)
}

/// The column groups an HP change inside one percent bucket may reach.
const HP_COLUMNS: [&str; 8] = ["rows.hp", "positions.best_hit", "actions.damage", "actions.damage_max", "actions.switch_hit", "actions.switch_taken", "rows.moves.power", "actions.power"];

#[test]
fn an_hp_change_inside_a_percent_reaches_only_the_listed_columns() {
    let pool = pool_under(&pool_text());
    let cfg = DConfig { games: 1, seed: 3, max_steps: 300, stop_on_unimplemented: true };
    let mut c = DCounters::default();
    let mut found = std::collections::BTreeMap::<String, usize>::new();
    let mut tried = 0;
    for g in 0..30u64 {
        let mut rng = Rng::new(mix(99, g));
        let (a, b) = (rng.below(pool.teams.len()), rng.below(pool.teams.len()));
        let picks = [draw_picks(&mut rng), draw_picks(&mut rng)];
        let mut cx = DCtx { cfg: &cfg, pool: &pool, c: &mut c };
        let Ok(mut s) = DSlot::seat_with(&mut cx, 0, [pool.teams[a], pool.teams[b]], [a, b], picks, g, ["random", "random"]) else { continue };
        s.keep_end = true;
        loop {
            let seat = s.pending.seat as usize;
            let ovs = s.open_views.as_ref().unwrap();
            let opp = s.picks[1 - seat].unwrap();
            let kind = s.open_kind();
            for side in 0..2 {
                for slot in 0..4 {
                    let m = &s.state.sides[side].mons[slot];
                    if m.hp == 0 || m.maxhp < 3 {
                        continue;
                    }
                    let shown = ingest::hp::public(m.hp, m.maxhp);
                    let Some(h2) = (1..=m.maxhp).filter(|&h| h != m.hp).find(|&h| ingest::hp::public(h, m.maxhp) == shown) else { continue };
                    let mut s2 = s.state;
                    s2.sides[side].mons[slot].hp = h2;
                    let (mut v1, mut v2) = (ovs[seat], ovs[seat]);
                    v1.update(&s.state, opp, &[]);
                    v2.update(&s2, opp, &[]);
                    let (mut o1, mut o2) = (DOpen::default(), DOpen::default());
                    op::observe_open(&v1, &s.truth[seat], kind, &mut o1);
                    op::observe_open(&v2, &s.truth[seat], kind, &mut o2);
                    tried += 1;
                    let (a1, a2) = (o1.view(), o2.view());
                    for (i, (x, y)) in a1.rows.iter().zip(a2.rows).enumerate() {
                        if x.to_bits() != y.to_bits() {
                            let k = i % ROW;
                            let name = match col(ROW_COLS, k) {
                                "moves" => {
                                    let inner = (k - ol::R_MOVES) % ol::SLOT_W;
                                    let mv = a1.row_ids[(i / ROW) * op::ROW_IDS + 4 + (k - ol::R_MOVES) / ol::SLOT_W];
                                    let w = col(SLOT_COLS, inner);
                                    if w == "power" && !hp_power_move(mv) {
                                        "rows.moves.power (a move not on the list)".to_string()
                                    } else {
                                        format!("rows.moves.{}", w)
                                    }
                                }
                                n => format!("rows.{}", n),
                            };
                            *found.entry(name).or_default() += 1;
                        }
                    }
                    for (i, (x, y)) in a1.positions.iter().zip(a2.positions).enumerate() {
                        if x.to_bits() != y.to_bits() {
                            *found.entry(format!("positions.{}", col(POS_COLS, i % op::POS))).or_default() += 1;
                        }
                    }
                    for (i, (x, y)) in a1.actions.iter().zip(a2.actions).enumerate() {
                        if x.to_bits() != y.to_bits() {
                            let name = col(ACTION_COLS, i % op::ACTION);
                            let name = if name == "power" && !hp_power_move(a1.action_ids[i / op::ACTION]) { "power (a move not on the list)" } else { name };
                            *found.entry(format!("actions.{}", name)).or_default() += 1;
                        }
                    }
                    let other = [
                        ("field", a1.field != a2.field),
                        ("last", a1.last != a2.last),
                        ("context", a1.context != a2.context),
                        ("row_ids", a1.row_ids != a2.row_ids),
                        ("pos_rows", a1.pos_rows != a2.pos_rows),
                        ("last_ids", a1.last_ids != a2.last_ids),
                        ("action_ids", a1.action_ids != a2.action_ids),
                        ("pair_mask", a1.pair_mask != a2.pair_mask),
                    ];
                    for (n, d) in other {
                        if d {
                            *found.entry(n.to_string()).or_default() += 1;
                        }
                    }
                }
            }
            let m = layout::pair_mask(&s.truth[seat]);
            let legal: Vec<u16> = (0..N_PAIRS).filter(|&p| m[p]).map(|p| p as u16).collect();
            if s.act_pair(&mut cx, legal[rng.below(legal.len())]).is_some() {
                break;
            }
        }
    }
    assert!(tried > 1000, "{}", tried);
    let outside: Vec<_> = found.iter().filter(|(k, _)| !HP_COLUMNS.contains(&k.as_str())).collect();
    assert!(outside.is_empty(), "columns an HP change reached that the table lacks: {:?} (all: {:?})", outside, found);
    assert!(found.contains_key("rows.hp"), "{:?}", found);
    let _ = LENS;
}

// --------------------------------------------------------------------------------------------- the hook

const CHILD: &str = "CG_REPLAYS_SILENT_HOOK_CHILD";

#[test]
fn the_silent_hook_prints_one_word_and_no_payload() {
    if std::env::var(CHILD).is_ok() {
        silent_panics();
        let _ = std::panic::catch_unwind(|| panic!("|-message|marker 0x5EA7 text"));
        let t = std::thread::spawn(|| panic!("|move|p1a: marker 0x5EA7|Tackle"));
        let _ = t.join();
        return;
    }
    let exe = std::env::current_exe().unwrap();
    let out = std::process::Command::new(exe).args(["--exact", "the_silent_hook_prints_one_word_and_no_payload", "--nocapture", "--test-threads", "1"]).env(CHILD, "1").output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    let all = format!("{}{}", err, String::from_utf8_lossy(&out.stdout));
    assert!(!all.contains("0x5EA7"), "the payload was printed");
    assert_eq!(err.lines().filter(|l| l.trim() == PANIC_WORD).count(), 2, "one word per panic");
}
