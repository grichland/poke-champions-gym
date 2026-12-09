//! The scorer search's speed-ups and switch rules (contracts/SCORER.md 0.7): the worlds' positions built on
//! several threads give the very same search as one thread; the transposition cache (`cache`) changes no
//! score, only the positions asked; `keepswitches` keeps every opposing switch at a pruned position and
//! `keepourswitches` our switches below the root.

mod common;

use battle::{Battle, ReqKind};
use env::lookahead::{Config, LookaheadPlayer};
use env::scorer::{blended, Batch, Material, Scorer};
use std::sync::{Arc, Mutex};

/// Every turn and replace Battle (more than one legal action) of `games` games of tower against max damage,
/// with the request kind; and every request of the first seat in order (for the history).
fn battles(games: u64, seed: u64) -> Vec<(Battle, ReqKind, bool)> {
    use env::batch::preview_action;
    use env::teams::TeamMode;
    use env::{BatchEnv, EnvConfig, Picker, RequestKind};
    let cfg = EnvConfig { games: 1, seed, team_mode: TeamMode::AsGiven, max_steps: 1000, checks: false, keep_records: false, auto_locked: true, replace_before_rows: true, pickers: [Picker::Manual; 2] };
    let mut env = BatchEnv::new(Arc::new(common::pool()), cfg);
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
                if seat == 0 {
                    out.push((b, rk, battle::legal(&b, rk).count() > 1));
                }
                ps[seat].choose_move(&b, rk, &mut rng) as u16
            }
        };
        env.legal_actions(0, &mut lg);
        env.act(&[if lg.contains(&act) { act } else { lg[0] }]).unwrap();
    }
    out
}

fn mixh(h: u64, x: u64) -> u64 {
    (h ^ x).wrapping_mul(0x100000001b3).rotate_left(17)
}

/// Material (or switches at no odds: `no_switch_odds`; our odds by `ours`), keeping every batch and
/// hashing it: all its positions' fields and all arrays.
struct Rec {
    m: Material,
    h: Arc<Mutex<u64>>,
    seen: Arc<Mutex<Vec<Batch>>>,
    no_switch_odds: bool,
    ours: Option<fn(usize) -> f32>,
}

impl Scorer for Rec {
    fn scale(&self) -> (f64, f64) {
        (-1.0, 1.0)
    }
    fn history(&self) -> usize {
        self.m.history
    }
    fn score(&mut self, b: &Batch, values: &mut [f32], odds: &mut [f32]) -> Result<(), String> {
        let mut q = vec![0f32; b.len() * 14];
        self.score_with_ours(b, values, odds, &mut q).map(|_| ())
    }
    fn score_with_ours(&mut self, b: &Batch, values: &mut [f32], odds: &mut [f32], ours: &mut [f32]) -> Result<bool, String> {
        let mut h = *self.h.lock().unwrap();
        h = mixh(mixh(h, b.call as u64), b.offset as u64);
        for p in &b.positions {
            for x in [p.world as u64, p.root as u64, p.root_index as u64, p.ours as u64, p.theirs as u64, p.our_action as u64, p.their_action as u64, p.history as u64, p.after as u64, p.between as u64, p.prev as u64, p.level as u64, p.parent as u64] {
                h = mixh(h, x);
            }
        }
        let o = &b.obs;
        for x in o.rows.iter().chain(&o.field).chain(&o.last).chain(&o.opp_prior) {
            h = mixh(h, x.to_bits() as u64);
        }
        for x in o.row_ids.iter().chain(&o.last_ids).chain(&o.opp_preview) {
            h = mixh(h, *x as u64);
        }
        for x in o.mask.iter().chain(&o.opp_preview_seen).chain(&o.kind).chain(&o.seat) {
            h = mixh(h, *x as u64);
        }
        *self.h.lock().unwrap() = h;
        self.m.score(b, values, odds)?;
        if self.no_switch_odds {
            // the opponent's switches (entries 8..13) at no odds, their moves sharing all
            for i in 0..b.len() {
                let q = &mut odds[i * 14..(i + 1) * 14];
                q[8..].iter_mut().for_each(|x| *x = 0.0);
                let s: f32 = q.iter().sum();
                if s > 0.0 {
                    q.iter_mut().for_each(|x| *x /= s);
                }
            }
        }
        if let Some(f) = self.ours {
            for i in 0..b.len() {
                for a in 0..14 {
                    ours[i * 14 + a] = f(a);
                }
            }
        }
        // kept only when the caller holds the list (a test that drops it keeps no batches: their arrays are
        // gigabytes over a depth-4 test)
        if Arc::strong_count(&self.seen) > 1 {
            self.seen.lock().unwrap().push(b.clone());
        }
        Ok(self.ours.is_some())
    }
}

#[allow(clippy::type_complexity)]
fn player(name: &str, no_switch_odds: bool, ours: Option<fn(usize) -> f32>) -> (LookaheadPlayer, Arc<Mutex<u64>>, Arc<Mutex<Vec<Batch>>>) {
    let (h, seen) = (Arc::new(Mutex::new(0u64)), Arc::new(Mutex::new(Vec::new())));
    let s = Rec { m: Material { history: 2 }, h: h.clone(), seen: seen.clone(), no_switch_odds, ours };
    (LookaheadPlayer::with_scorer(Config::parse(name).unwrap(), Box::new(s)).unwrap(), h, seen)
}

/// Per decision: the actions, scores, every world's odds, matrix, scores, value and kept replies, the
/// steps, the positions per call and the pruning's counts; the batches' digest at the end.
fn run(name: &str, bs: &[(Battle, ReqKind, bool)], take: usize) -> (Vec<String>, u64) {
    let (mut p, h, _) = player(name, false, None);
    let mut out = Vec::new();
    for (k, (b, kind, many)) in bs.iter().enumerate() {
        p.record(b, *kind);
        if !*many || out.len() >= take {
            continue;
        }
        let an = p.analyse(b, *kind, 900 + k as u64).unwrap();
        let sd = an.scored.as_ref().unwrap();
        let bits = |v: &[Option<f64>]| v.iter().map(|s| s.map(f64::to_bits)).collect::<Vec<_>>();
        let worlds: Vec<String> = an.runs.iter().map(|r| format!("{:?} {:?} {:?} {:?} {:?}", r.odds.iter().map(|x| x.to_bits()).collect::<Vec<_>>(), r.matrix.iter().flatten().map(|x| x.to_bits()).collect::<Vec<_>>(), bits(&r.scores), r.value.map(f64::to_bits), r.kept)).collect();
        out.push(format!("{:?} {:?} {} {:?} {:?} {} {} {} {} {} {} {:?}", an.actions, bits(&an.scores), an.steps, sd.level_positions, sd.level_expanded, sd.replies_kept, sd.guard_added, sd.switches_added, sd.pruned_theirs, sd.pruned_ours, sd.ours_missing, worlds));
    }
    let d = *h.lock().unwrap();
    (out, d)
}

/// The worlds built side by side give the very search of one thread: every batch (positions and arrays),
/// score, matrix, count and step, at depth 2, 3 and 4 with no budget, for 2, 3 and 4 threads (as named,
/// with the cache, and with `keepswitches`). No memory bound either (`memory_mb=0`): the bound's fit counts
/// the worlds built at once, min(threads, worlds), so a level near it is cut on some thread counts and not on
/// others, by design (env/tests/memory.rs). On 0.9.0.dev17's shipped pool the default bound (4096 MiB) cut
/// depth 4's second decision with `keepswitches=1` on three threads (an estimated 3792 MiB) and not on one
/// (3499 MiB); without the bound every thread count gives the same digest.
#[test]
fn threads_give_the_same_search() {
    let bs = battles(6, 61);
    for (depth, take) in [(2u8, 10usize), (3, 8), (4, 4)] {
        for extra in ["", ",cache=1", ",keepswitches=1"] {
            let name = |t: usize| format!("lookahead@depth={},worlds=4,unseen=1,blend=0.5,budget_ms=0,previewscorer=0,memory_mb=0,threads={}{}", depth, t, extra);
            let one = run(&name(1), &bs, take);
            assert_eq!(one.0.len(), take);
            for t in [2usize, 3, 4] {
                let many = run(&name(t), &bs, take);
                assert_eq!(one.1, many.1, "depth {} threads {}{}: the batches differ", depth, t, extra);
                for (k, (a, b)) in one.0.iter().zip(&many.0).enumerate() {
                    assert_eq!(a, b, "depth {} threads {}{}: decision {}", depth, t, extra, k);
                }
            }
            println!("depth {}{}: {} decisions, digest {:#018x}, threads 2..4 the same", depth, extra, one.0.len(), one.1);
        }
    }
}

/// The transposition cache changes no score, matrix, odds, value, kept reply or choice, at depth 1 to 4:
/// only the positions asked (fewer, by at least its hits), and it finds positions again.
#[test]
fn the_cache_changes_only_the_positions() {
    let bs = battles(6, 67);
    let mut all_hits = 0usize;
    // depth 1 on 36 decisions (40 until 0.9.0.dev15; the six games on its shipped pool hold 38)
    for (depth, take) in [(1u8, 36usize), (2, 10), (3, 8), (4, 4)] {
        let name = |c: u8| format!("lookahead@depth={},worlds=3,unseen=1,blend=0.5,budget_ms=0,previewscorer=0,threads=2,cache={}", depth, c);
        let (mut off, _, _) = player(&name(0), false, None);
        let (mut on, _, _) = player(&name(1), false, None);
        let (mut n, mut pos0, mut pos1, mut hits) = (0usize, 0usize, 0usize, 0usize);
        for (k, (b, kind, many)) in bs.iter().enumerate() {
            off.record(b, *kind);
            on.record(b, *kind);
            if !*many || n >= take {
                continue;
            }
            let a = off.analyse(b, *kind, 300 + k as u64).unwrap();
            let c = on.analyse(b, *kind, 300 + k as u64).unwrap();
            let (sa, sc) = (a.scored.as_ref().unwrap(), c.scored.as_ref().unwrap());
            let bits = |v: &[Option<f64>]| v.iter().map(|s| s.map(f64::to_bits)).collect::<Vec<_>>();
            assert_eq!(bits(&a.scores), bits(&c.scores), "depth {} decision {}", depth, k);
            assert_eq!((&a.actions, &sa.kept, sa.reached, sa.calls), (&c.actions, &sc.kept, sc.reached, sc.calls));
            for (ra, rc) in a.runs.iter().zip(&c.runs) {
                assert_eq!(ra.matrix.iter().flatten().map(|x| x.to_bits()).collect::<Vec<_>>(), rc.matrix.iter().flatten().map(|x| x.to_bits()).collect::<Vec<_>>());
                assert_eq!(ra.odds.iter().map(|x| x.to_bits()).collect::<Vec<_>>(), rc.odds.iter().map(|x| x.to_bits()).collect::<Vec<_>>());
                assert_eq!((ra.value.map(f64::to_bits), &ra.kept), (rc.value.map(f64::to_bits), &rc.kept));
            }
            assert!(!sa.cache && sc.cache && sa.cache_hits == 0);
            assert!(sc.positions + sc.cache_hits <= sa.positions, "depth {} decision {}: {} + {} > {}", depth, k, sc.positions, sc.cache_hits, sa.positions);
            if depth == 1 {
                // nothing is searched further: every position found again is one not asked again
                assert_eq!(sc.positions + sc.cache_hits, sa.positions);
                assert_eq!((a.steps, sa.ended, sa.capped), (c.steps, sc.ended, sc.capped));
            }
            n += 1;
            pos0 += sa.positions;
            pos1 += sc.positions;
            hits += sc.cache_hits;
        }
        println!("depth {}: {} decisions, positions {} without the cache, {} with it ({} hits, {:.1}%)", depth, n, pos0, pos1, hits, 100.0 * (pos0 - pos1) as f64 / pos0.max(1) as f64);
        assert!(n == take && hits > 0);
        all_hits += hits;
        let f: std::collections::BTreeMap<_, _> = players::Player::fired(&on).into_iter().collect();
        assert_eq!(f["scorer_cache_hits"], hits as u64);
    }
    assert!(all_hits > 100);
    // the notes say so
    let (b, kind) = bs.iter().find(|x| x.2 && x.1 == ReqKind::Turn).map(|x| (x.0, x.1)).unwrap();
    let (mut p, _, _) = player("lookahead@depth=3,worlds=3,budget_ms=0,threads=2,cache=1", false, None);
    use players::Player;
    p.choose_move(&b, kind, &mut players::Rng::new(3));
    let n = p.search_notes().unwrap();
    let c = n.get("cache").unwrap();
    let int = |k: &str| c.get(k).and_then(|x| x.as_f64()).unwrap() as usize;
    let sc = n.get("scorer").unwrap();
    assert_eq!(int("positions_unique"), sc.get("positions").and_then(|x| x.as_f64()).unwrap() as usize);
    assert_eq!(int("positions_total"), int("positions_unique") + int("hits"));
    assert_eq!(c.get("on").map(|x| x.to_string()), Some("true".into()));
    assert_eq!(sc.get("threads").and_then(|x| x.as_f64()), Some(2.0));
}

/// `keepswitches=1` with the opponent's switches at no odds: at every pruned position every
/// switch of theirs is kept for every kept action of ours (at the root: exactly, by the notes; below it: by
/// the replies the batches hold), each kept reply taking its own odds in the blend; `keepswitches=0` prunes
/// them as moves (only the guard may keep one).
#[test]
fn every_opposing_switch_is_kept() {
    let bs = battles(3, 71);
    let mut seen_children = [0usize; 2];
    for ks in [1u8, 0] {
        // `cache=0`: every line's child in the batches (a position the cache shares holds the first line's
        // fields only); the cache keeps the same replies (`the_cache_changes_only_the_positions`)
        let (mut p, _, seen) = player(&format!("lookahead@depth=3,worlds=2,unseen=1,budget_ms=0,keeptheirs=2,cache=0,threads=2,keepswitches={}", ks), true, None);
        let (mut roots, mut groups, mut missing, mut switch_children, mut added) = (0usize, 0usize, 0usize, 0usize, 0usize);
        for (k, (b, kind, many)) in bs.iter().enumerate().filter(|x| x.1 .2).take(30) {
            let _ = many;
            seen.lock().unwrap().clear();
            let Ok(an) = p.analyse(b, *kind, k as u64) else { continue };
            let sd = an.scored.as_ref().unwrap();
            if sd.reached < 2 {
                continue;
            }
            added += sd.switches_added;
            for r in &an.runs {
                let switches: Vec<usize> = (0..r.theirs.len()).filter(|&j| matches!(r.theirs[j], Some(cg_engine::sim::Choice::Switch(_)))).collect();
                for (i, kj) in r.kept.iter().enumerate() {
                    let Some(js) = kj else { continue };
                    roots += 1;
                    if ks == 1 {
                        assert!(switches.iter().all(|j| js.contains(j)), "decision {}: switches {:?} not all in {:?}", k, switches, js);
                    }
                    // the score blends the kept replies, their odds renormalised over them
                    let row: Vec<f64> = js.iter().map(|&j| r.matrix[i][j]).collect();
                    let pk: Vec<f64> = js.iter().map(|&j| r.odds[j]).collect();
                    assert_eq!(r.scores[i].map(f64::to_bits), blended(&row, &pk, 0.8).map(f64::to_bits));
                }
            }
            // below the root: per position of ours searched further and per kept action of ours, the switch
            // entries (8..13) of the replies its children hold; each kept action holds every one the position's
            // children show (but where a kept reply's every line ended the game or was left out: under 1%)
            let batches = seen.lock().unwrap();
            let mut by_parent: std::collections::BTreeMap<i32, std::collections::BTreeMap<i8, std::collections::BTreeSet<i8>>> = Default::default();
            for bt in batches.iter().skip(1) {
                for q in bt.positions.iter().filter(|q| q.level >= 3 && !q.between) {
                    let e = by_parent.entry(q.parent).or_default().entry(q.our_action).or_default();
                    if q.their_action >= 8 {
                        e.insert(q.their_action);
                        switch_children += 1;
                    }
                }
            }
            for by_ours in by_parent.values() {
                let union: std::collections::BTreeSet<i8> = by_ours.values().flatten().copied().collect();
                for s in by_ours.values() {
                    groups += 1;
                    missing += (s.len() < union.len()) as usize;
                }
            }
        }
        println!("keepswitches={}: root actions {}, groups below the root {}, of them missing a switch {}, children after a switch {}, switches added {}", ks, roots, groups, missing, switch_children, added);
        assert!(roots > 40 && groups > 100, "{} {}", roots, groups);
        seen_children[ks as usize] = switch_children;
        if ks == 1 {
            assert!(added > 0);
            assert!(missing * 100 <= groups, "{} of {}", missing, groups);
        } else {
            assert_eq!(added, 0);
            assert!(missing * 20 > groups, "pruned as moves, the kept actions differ in their switches: {} of {}", missing, groups);
        }
    }
    assert!(seen_children[1] > 2 * seen_children[0], "{:?}", seen_children);
}

/// With `keepswitches=1` their moves are still pruned: at every pruned position, per kept action
/// of ours, the opposing replies kept that are not switches are at most `keeptheirs` + 1 (the guard's), at
/// the root (by the notes) and below it (by the batches); and the root does leave moves out.
#[test]
fn moves_are_still_pruned() {
    let bs = battles(3, 83);
    let (mut p, _, seen) = player("lookahead@depth=3,worlds=2,unseen=1,budget_ms=0,keeptheirs=2,cache=0,threads=2,keepswitches=1", false, None);
    let (mut roots, mut cut, mut groups, mut with_switch) = (0usize, 0usize, 0usize, 0usize);
    for (k, (b, kind, _)) in bs.iter().enumerate().filter(|x| x.1 .2).take(30) {
        seen.lock().unwrap().clear();
        let Ok(an) = p.analyse(b, *kind, k as u64) else { continue };
        if an.scored.as_ref().unwrap().reached < 2 {
            continue;
        }
        for r in &an.runs {
            let is_switch = |j: usize| matches!(r.theirs[j], Some(cg_engine::sim::Choice::Switch(_)));
            let moves = (0..r.theirs.len()).filter(|&j| !is_switch(j)).count();
            for js in r.kept.iter().flatten() {
                let kept_moves = js.iter().filter(|&&j| !is_switch(j)).count();
                assert!(kept_moves <= 3, "decision {}: {} moves kept of {:?}", k, kept_moves, js);
                roots += 1;
                cut += (kept_moves < moves) as usize;
            }
        }
        let batches = seen.lock().unwrap();
        let mut by: std::collections::BTreeMap<(i32, i8), (std::collections::BTreeSet<i16>, bool)> = Default::default();
        for bt in batches.iter().skip(1) {
            for q in bt.positions.iter().filter(|q| q.level >= 3 && !q.between) {
                let e = by.entry((q.parent, q.our_action)).or_default();
                if q.their_action >= 8 {
                    e.1 = true;
                } else {
                    e.0.insert(q.theirs);
                }
            }
        }
        for (moves, sw) in by.values() {
            assert!(moves.len() <= 3, "below the root: {} moves kept", moves.len());
            groups += 1;
            with_switch += *sw as usize;
        }
    }
    println!("root actions {} (moves left out at {}), groups below the root {} (with a switch {})", roots, cut, groups, with_switch);
    assert!(roots > 40 && cut * 2 > roots && groups > 100 && with_switch * 2 > groups, "{} {} {} {}", roots, cut, groups, with_switch);
}

/// `keepourswitches=1`: below the root our switches are kept besides our `keepours` best actions (by our
/// odds, here on moves only); 0 (the default) keeps the `keepours` best alone.
#[test]
fn our_switches_are_kept_when_asked() {
    let bs = battles(3, 73);
    // our odds rise with the move and are 0 on switches
    let ours: fn(usize) -> f32 = |a| if a < 8 { (a + 1) as f32 } else { 0.0 };
    for kos in [0u8, 1] {
        let (mut p, _, seen) = player(&format!("lookahead@depth=3,worlds=2,budget_ms=0,keepours=1,cache=0,threads=2,keepourswitches={}", kos), false, Some(ours));
        let (mut parents, mut with_switches, mut missing, mut added) = (0usize, 0usize, 0usize, 0usize);
        for (k, (b, kind, _)) in bs.iter().enumerate().filter(|x| x.1 .2).take(30) {
            seen.lock().unwrap().clear();
            let Ok(an) = p.analyse(b, *kind, k as u64) else { continue };
            added += an.scored.as_ref().unwrap().our_switches_added;
            let batches = seen.lock().unwrap();
            let mut by_parent: std::collections::BTreeMap<i32, std::collections::BTreeSet<i8>> = Default::default();
            for bt in batches.iter().skip(1) {
                for q in bt.positions.iter().filter(|q| q.level >= 2 && !q.between) {
                    by_parent.entry(q.parent).or_default().insert(q.our_action);
                }
            }
            for (c, bt) in batches.iter().enumerate().take(batches.len().saturating_sub(1)) {
                let _ = c;
                for (i, _) in bt.positions.iter().enumerate() {
                    let g = bt.offset as i32 + i as i32;
                    let Some(acts) = by_parent.get(&g) else { continue };
                    parents += 1;
                    let mask = &bt.obs.mask[i * 14..(i + 1) * 14];
                    let moves = acts.iter().filter(|&&a| a < 8).count();
                    assert!(moves <= 1, "keepours=1: {:?}", acts);
                    let legal_switches: Vec<i8> = (8..11).filter(|&a| mask[a as usize] == 1).collect();
                    let got: Vec<i8> = acts.iter().copied().filter(|&a| a >= 8).collect();
                    if kos == 0 {
                        assert!(got.is_empty() || moves == 0, "only the best is kept: {:?}", acts);
                    } else {
                        with_switches += !got.is_empty() as usize;
                        missing += (got.len() < legal_switches.len()) as usize;
                    }
                }
            }
        }
        println!("keepourswitches={}: parents {}, with switches kept {}, missing one {}, added {}", kos, parents, with_switches, missing, added);
        assert!(parents > 100, "{}", parents);
        if kos == 1 {
            assert!(added > 0 && with_switches * 2 > parents && missing * 50 <= parents, "{} {} {}", with_switches, missing, parents);
        } else {
            assert_eq!(added, 0);
        }
    }
}

#[test]
fn the_options() {
    let d = Config::default();
    assert_eq!((d.threads, d.cache, d.keepswitches, d.keepourswitches), (0, false, false, false));
    let c = Config::parse("lookahead@threads=3,cache=1,keepswitches=1,keepourswitches=1").unwrap();
    assert_eq!((c.threads, c.cache, c.keepswitches, c.keepourswitches), (3, true, true, true));
    for bad in ["threads=0", "threads=65", "cache=2", "keepswitches=x", "keepourswitches=2"] {
        let e = Config::check(&format!("lookahead@{}", bad)).unwrap_err();
        assert!(e.contains(bad.split('=').next().unwrap()), "{}: {}", bad, e);
    }
    // what the cache keeps per position (printed for the record)
    println!("bytes: State {}, Battle {}, Views {}", std::mem::size_of::<cg_engine::sim::state::State>(), std::mem::size_of::<Battle>(), std::mem::size_of::<env::views::Views>());
    let t = env::lookahead::default_threads();
    assert!((1..=8).contains(&t));
    let p = LookaheadPlayer::with_scorer(Config::parse("lookahead").unwrap(), Box::new(Material::default())).unwrap();
    assert_eq!(p.search_threads(), t);
}

/// What a scorer that reads more than the arrays checks of every batch (the rules of pcsa's
/// `network/scorer/batch.py`, written again here): one length for the arrays and the positions; each
/// position's world among the worlds; in call 1 exactly one root per world, a position of one kind (root,
/// history entry, between or leaf) and each `root_index` its world's root; from call 2 no root or history
/// entry and each `parent` among the earlier calls' positions; each `prev` an earlier between position of
/// the same world.
fn check_batch(b: &Batch) -> Result<(), String> {
    let n = b.len();
    let o = &b.obs;
    let lens = [o.seat.len(), o.kind.len(), o.decision.len(), o.mask.len() / 14, o.opp_prior.len() / 14, o.field.len() / obs::FIELD, o.rows.len() / env::observe::ROWS_LEN];
    if lens.iter().any(|&l| l != n) || o.mask.len() != n * 14 {
        return Err(format!("the arrays and positions differ in length: {} {:?}", n, lens));
    }
    let p = &b.positions;
    if p.iter().any(|x| x.world as usize >= b.worlds.len()) {
        return Err("a position's world is outside the worlds".into());
    }
    if b.call == 1 {
        let mut roots: Vec<u16> = p.iter().filter(|x| x.root).map(|x| x.world).collect();
        roots.sort();
        if roots != (0..b.worlds.len() as u16).collect::<Vec<_>>() {
            return Err("every world needs exactly one root".into());
        }
        if p.iter().any(|x| (x.root && x.history) || ((x.root || x.history) && x.between)) {
            return Err("a position is of one kind".into());
        }
        if p.iter().any(|x| (x.root_index as usize) >= n || !p[x.root_index as usize].root || p[x.root_index as usize].world != x.world) {
            return Err("a root_index is not its world's root".into());
        }
    } else {
        if p.iter().any(|x| x.root || x.history) {
            return Err(format!("call {} has a root or a history entry", b.call));
        }
        if p.iter().any(|x| x.parent < 0 || x.parent as u32 >= b.offset) {
            return Err(format!("call {} needs each position's parent among the earlier calls", b.call));
        }
    }
    for (i, x) in p.iter().enumerate() {
        if x.prev < -1 {
            return Err("a prev below -1".into());
        }
        if !x.root && !x.history && x.prev >= 0 {
            let q = x.prev as usize;
            if q >= i || !p[q].between || p[q].world != x.world {
                return Err(format!("row {}: a prev is not an earlier between position of its world", i));
            }
        }
    }
    Ok(())
}

/// With `cache=1` every batch keeps the invariants a scorer reading more than the arrays checks (no row
/// left behind, none out of place), at depth 2, 3 and 4; and a position shared by several lines has the same
/// window in each (its `between` chain and its parent), so its value is the same whatever the scorer reads
/// beside the arrays: here a scorer valuing a position by its `prev` and `parent` gives the scores of
/// `cache=0`.
#[test]
fn cached_batches_keep_the_invariants() {
    let bs = battles(3, 79);
    for depth in [2u8, 3, 4] {
        let take = if depth == 4 { 4 } else { 10 };
        let name = |c: u8| format!("lookahead@depth={},worlds=3,unseen=1,budget_ms=0,threads=2,cache={}", depth, c);
        let (mut on, _, seen) = player(&name(1), false, None);
        let (mut off, _, _) = player(&name(0), false, None);
        let (mut on_w, _, _) = LineScorer::player(&name(1));
        let (mut off_w, _, _) = LineScorer::player(&name(0));
        let (mut n, mut batches, mut hits) = (0usize, 0usize, 0usize);
        for (k, (b, kind, many)) in bs.iter().enumerate() {
            for p in [&mut on, &mut off, &mut on_w, &mut off_w] {
                p.record(b, *kind);
            }
            if !*many || n >= take {
                continue;
            }
            seen.lock().unwrap().clear();
            let a = on.analyse(b, *kind, 500 + k as u64).unwrap();
            hits += a.scored.as_ref().unwrap().cache_hits;
            for bt in seen.lock().unwrap().iter() {
                check_batch(bt).unwrap_or_else(|e| panic!("depth {} decision {} call {}: {}", depth, k, bt.call, e));
                batches += 1;
            }
            let c = off.analyse(b, *kind, 500 + k as u64).unwrap();
            assert_eq!(a.scores.iter().map(|s| s.map(f64::to_bits)).collect::<Vec<_>>(), c.scores.iter().map(|s| s.map(f64::to_bits)).collect::<Vec<_>>());
            // a scorer that reads the window: the same scores with and without the cache
            let (x, y) = (on_w.analyse(b, *kind, 500 + k as u64).unwrap(), off_w.analyse(b, *kind, 500 + k as u64).unwrap());
            assert_eq!(x.scores.iter().map(|s| s.map(f64::to_bits)).collect::<Vec<_>>(), y.scores.iter().map(|s| s.map(f64::to_bits)).collect::<Vec<_>>(), "depth {} decision {}: a window scorer", depth, k);
            n += 1;
        }
        println!("depth {}: {} decisions, {} batches checked, {} cache hits", depth, n, batches, hits);
        assert!(n == take && hits > 0);
    }
}

/// Material plus a term from what a window-reading scorer reads beside the arrays: the arrays of the
/// position's `between` chain (`prev` followed back) and its parent's value (kept from the decision's
/// earlier calls).
struct LineScorer {
    earlier: Vec<f32>,
}

impl LineScorer {
    #[allow(clippy::type_complexity)]
    fn player(name: &str) -> (LookaheadPlayer, (), ()) {
        (LookaheadPlayer::with_scorer(Config::parse(name).unwrap(), Box::new(LineScorer { earlier: Vec::new() })).unwrap(), (), ())
    }
}

impl Scorer for LineScorer {
    fn scale(&self) -> (f64, f64) {
        (-1.0, 1.0)
    }
    fn score(&mut self, b: &Batch, values: &mut [f32], odds: &mut [f32]) -> Result<(), String> {
        Material::default().score(b, values, odds)?;
        if b.call == 1 {
            self.earlier.clear();
        }
        let f = obs::FIELD;
        for i in 0..b.len() {
            let mut chain = 0f32;
            let mut at = b.positions[i].prev;
            while at >= 0 {
                let q = at as usize;
                chain += b.obs.field[q * f..(q + 1) * f].iter().sum::<f32>() + b.obs.rows[q * env::observe::ROWS_LEN] * 3.0;
                at = b.positions[q].prev;
            }
            let parent = usize::try_from(b.positions[i].parent).ok().and_then(|g| self.earlier.get(g)).copied().unwrap_or(0.0);
            values[i] = (values[i] + 1e-3 * chain + 0.1 * parent).clamp(-1.0, 1.0);
        }
        self.earlier.extend_from_slice(&values[..b.len()]);
        Ok(())
    }
}
