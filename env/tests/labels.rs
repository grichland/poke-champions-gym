//! Labels against what was actually played: own actions, the opposing choice as one of the 14 shared
//! actions on the truth's rows and move slots, opp_shown against the recorded events, the oracle's
//! opp_prior never ruling out the real choice, replace and locked cases, the truth of their three brought.

mod common;

use battle::{Body, Event, Input, ReqKind, Side, Who};
use env::batch::preview_action;
use env::observe::{ObsArrays, ROW_IDS_LEN};
use env::{BatchEnv, EnvConfig, RequestKind, TeamMode};
use obs::layout::*;
use obs::{vocab, N_ROWS, OPP_ACTIONS, THEIR_FIRST_ROW};
use players::{by_name, Rng};
use cg_engine::sim::data::MoveId;
use std::collections::HashMap;
use std::sync::Arc;

/// What was known at one decision.
#[derive(Clone)]
struct Stored {
    seat: usize,
    kind: RequestKind,
    action: u16,
    /// the truth's rows (all their brought in rows 3..6)
    truth_rows: [Option<Who>; N_ROWS],
    /// the observer's view of the opposing active
    opp_active: Option<Who>,
    /// own active's move slots (truth for this seat)
    own_moves: [Option<MoveId>; 4],
    /// the player's view of their rows 3..6: ids
    opp_ids: [[i32; ROWIDS_LEN]; 3],
    /// the oracle's opp_prior
    prior_truth: [f32; OPP_ACTIONS],
    /// the opposing seat's State team (the three brought) as (species, set moves), in pick order
    opp_state: Vec<(i32, Vec<i32>)>,
    opp_transformed: bool,
}

#[derive(Default, Debug)]
struct Tally {
    labels: u64,
    moves: u64,
    switches: u64,
    forced: u64,
    replace: u64,
    replace_both: u64,
    shown: u64,
    hidden: u64,
    mask_violations: HashMap<String, u64>,
    /// choices the oracle's opp_prior ruled out for a known reason (`labels::prior_miss_reason`)
    explained: u64,
    truth_checked: u64,
    /// observed move slots holding a called move (not the Pokémon's own)
    called_in_slot: u64,
    slot_checked: u64,
}

/// Every event a seat was emitted, delivered (its record) then held back (the live order): in both orders
/// this sequence only grows at its end.
fn all_events(recs: &[Input], held: &[Input]) -> Vec<Event> {
    let mut out = vec![];
    for i in recs.iter().chain(held) {
        if let Input::Msg(m) = i {
            if let Body::Events { events, .. } = &m.body {
                out.extend(events.iter().cloned());
            }
        }
    }
    out
}

fn play(a: &str, b: &str, games: u64, seed: u64, replace_before_rows: bool) -> Tally {
    let pool = Arc::new(common::pool());
    let n = 16;
    let cfg = EnvConfig { games: n, seed, team_mode: TeamMode::Stage3, max_steps: 1000, checks: false, keep_records: true, auto_locked: true, replace_before_rows, pickers: [env::Picker::Manual; 2] };
    let mut env = BatchEnv::new(pool, cfg);
    let mut ps: Vec<[Box<dyn players::Player>; 2]> = (0..n).map(|_| [by_name(a).unwrap(), by_name(b).unwrap()]).collect();
    let mut rng = Rng::new(seed);
    let mut stored: HashMap<(usize, u64), Stored> = HashMap::new();
    let mut t = Tally::default();
    let mut legal_v = Vec::new();
    let mut ob = ObsArrays::new(n);
    while env.games_done < games {
        env.observe_batch(ob.batch()).unwrap();
        let (ids, prior) = (&ob.row_ids, &ob.opp_prior);
        let mut acts = vec![0u16; n];
        let mut rec_len = vec![[0usize; 2]; n];
        for g in 0..n {
            let p = env.pending(g);
            let seat = p.seat as usize;
            let bt = env.battle(g, seat);
            let rk = if p.kind == RequestKind::Replace { ReqKind::Replace } else { ReqKind::Turn };
            let act = if p.kind == RequestKind::Preview { preview_action(ps[g][seat].teampreview(bt, &mut rng)).unwrap() } else { ps[g][seat].choose_move(bt, rk, &mut rng) as u16 };
            env.legal_actions(g, &mut legal_v);
            acts[g] = if legal_v.contains(&act) { act } else { legal_v[0] };
            if p.kind == RequestKind::Preview {
                continue;
            }
            let oa = &bt.side(Side::Own).active;
            // while transformed the Battle holds the copied moves in reveal order only (IN-4): not compared
            let own_moves = if oa.transformed.is_some() { [None; 4] } else { bt.active(Side::Own).map_or([None; 4], |w| bt.mon(w).moves) };
            let pr = &prior[g * OPP_ACTIONS..(g + 1) * OPP_ACTIONS];
            assert!(pr.iter().all(|x| (0.0..=1.0).contains(x)), "prior {:?}", pr);
            assert!(pr.iter().any(|x| *x > 0.0) && pr[11..].iter().all(|x| *x == 0.0), "prior {:?}", pr);
            let rws = obs::row_order(bt);
            // an empty row of theirs (a brought one not seen yet) is a certain switch when any is open
            if rk == ReqKind::Turn && bt.active(Side::Opp).map_or(false, |w| !bt.mon(w).fainted) && pr[9..11].iter().any(|x| *x > 0.0) {
                for r in 4..6 {
                    if rws[r].is_none() {
                        assert_eq!(pr[8 + r - THEIR_FIRST_ROW], 1.0, "empty row {} prior {:?}", r, pr);
                    }
                }
            }
            let truth = env.truth(g, seat).expect("truth");
            let mut prior_truth = [0f32; OPP_ACTIONS];
            obs::opp_prior_oracle(bt, &truth, rk, &mut prior_truth);
            let mut opp_ids = [[0; ROWIDS_LEN]; 3];
            for i in 0..3 {
                let at = g * ROW_IDS_LEN + (THEIR_FIRST_ROW + i) * ROWIDS_LEN;
                opp_ids[i].copy_from_slice(&ids[at..at + ROWIDS_LEN]);
            }
            let o = 1 - seat;
            let opp_state = env.slot(g).game.state.team(o).iter().map(|m| (vocab::species(Some(m.set_species)), (if m.transformed { &m.base_moves } else { &m.moves })[..m.nmoves as usize].iter().map(|x| vocab::mv(Some(x.id))).collect())).collect();
            let opp_transformed = bt.side(Side::Opp).active.transformed.is_some();
            let truth_rows = obs::row_order_with(bt, Some(&truth));
            stored.insert((g, ob.decision[g] as u64), Stored { seat, kind: p.kind, action: acts[g], truth_rows, opp_active: bt.active(Side::Opp), own_moves, opp_ids, prior_truth, opp_state, opp_transformed });
            let sl = env.slot(g);
            rec_len[g] = [all_events(&sl.seats.records[0], &sl.seats.held[0]).len(), all_events(&sl.seats.records[1], &sl.seats.held[1]).len()];
        }
        env.act(&acts).unwrap();
        for g in 0..n {
            let labs = env.labels()[g];
            let ended = env.results()[g].done;
            for seat in 0..2 {
                let l = labs[seat];
                if !l.valid {
                    continue;
                }
                t.labels += 1;
                let st = stored.get(&(g, l.decision)).expect("label for an unknown decision (preview has none)").clone();
                assert_eq!(st.seat, seat);
                assert_eq!(l.own_action as i64, st.action as i64, "own action");
                if l.refused {
                    assert_eq!(l.opp_action, -1);
                    continue;
                }
                assert!((0..14).contains(&l.opp_action), "{:?}", l);
                let o = 1 - seat;
                // truth: the rows of the truth order, never contradicted by what the observation showed, and
                // equal to the State's sets
                for i in 0..3 {
                    let w = st.truth_rows[THEIR_FIRST_ROW + i].expect("three brought rows with the truth");
                    assert_eq!(l.opp_true_slot[i], w.slot as i8, "row {} slot", 3 + i);
                    if !ended {
                        assert!(env.slot(g).picks[o].unwrap().contains(&w.slot));
                    }
                    let ids = &st.opp_ids[i];
                    if ids[F1_3] != 0 && !(i == 0 && st.opp_transformed) {
                        for j in 0..4 {
                            let shown = ids[F7_13 + j];
                            if shown != 0 && shown != l.opp_true_moves[i][j] {
                                // the Battle keeps a move called by a calling move (Copycat into Uproar) as revealed
                                let callers = ["copycat", "metronome", "sleeptalk", "assist", "mefirst", "mirrormove"];
                                let caller = ids[F7_13..F7_13 + 4].iter().any(|&x| x > 0 && callers.contains(&MoveId(x as u16).id()));
                                assert!(caller && !l.opp_true_moves[i].contains(&shown), "row {} slot {}: shown {} truth {:?}", 3 + i, j, MoveId(shown as u16).id(), l.opp_true_moves[i]);
                                t.called_in_slot += 1;
                            }
                        }
                    }
                    assert!(ids[F2_7] == 0 || ids[F2_7] == l.opp_true_ability[i] || ids[F1_3] == 0, "ability");
                    let mut truth: Vec<i32> = l.opp_true_moves[i].iter().copied().filter(|&x| x != 0).collect();
                    truth.sort();
                    let found = st.opp_state.iter().any(|(_, mv)| {
                        let mut m = mv.clone();
                        m.sort();
                        m == truth
                    });
                    assert!(found, "row {} truth moves {:?} not in the State's team {:?}", 3 + i, truth, st.opp_state);
                    t.truth_checked += 1;
                }
                if l.opp_prior[..].iter().all(|x| *x == 0.0) {
                    panic!("an all-zero opp_prior in a label");
                }
                // the choice is live in obs's opp_prior with the truth and in the player's (the label's)
                for (view, prior) in [("truth", &st.prior_truth), ("player", &l.opp_prior)] {
                    if prior[l.opp_action as usize] == 0.0 {
                        let class = if env::labels::prior_miss_reason(&l, prior).is_some() {
                            t.explained += 1;
                            "explained"
                        } else if l.opp_action < 4 { "move" } else if l.opp_action < 8 { "mega" } else { "switch" };
                        *t.mask_violations.entry(if class == "explained" { class.to_string() } else { format!("{}:{}", view, class) }).or_default() += 1;
                    }
                }
                // the other seat's decision of the same step, if it was asked
                let other = labs[o].valid.then(|| stored.get(&(g, labs[o].decision)).cloned()).flatten();
                if st.kind == RequestKind::Replace {
                    t.replace += 1;
                    match &other {
                        // both replace at the same moment: their replacement
                        // (in the live order the observation does not show it yet: entry 0)
                        Some(x) if x.kind == RequestKind::Replace && l.opp_action != 0 => {
                            t.replace_both += 1;
                            assert!((9..11).contains(&l.opp_action) && !replace_before_rows, "{:?}", l);
                        }
                        _ => assert_eq!((l.opp_action, l.opp_move, l.opp_forced), (0, 0, 0)),
                    }
                    continue;
                }
                if l.opp_forced == 1 {
                    t.forced += 1;
                    assert!(!labs[o].valid, "a forced opponent was asked");
                }
                let sl = env.slot(g);
                let all = if ended { all_events(&sl.last_records.as_ref().unwrap()[seat], &[]) } else { all_events(&sl.seats.records[seat], &sl.seats.held[seat]) };
                let mut evs = all[rec_len[g][seat].min(all.len())..].to_vec();
                // the labelled step's rows end with its turn: the act may go on through turns nobody is
                // asked for (a recharge against a forced Struggle), which are not this label's
                if let Some(i) = evs.iter().position(|e| matches!(e, Event::Turn { .. })) {
                    evs.truncate(i + 1);
                }
                if l.opp_action >= 8 {
                    t.switches += 1;
                    let r = THEIR_FIRST_ROW + (l.opp_action - 8) as usize;
                    let who = st.truth_rows[r].unwrap();
                    if let (Some(ob), false) = (&other, ended) {
                        // the other seat switched to its pick p: that team slot is the Pokémon of row r
                        let p = (ob.action - 8) as usize;
                        assert!(ob.action >= 8 && ob.action < 11);
                        assert_eq!(env.slot(g).picks[o].unwrap()[p], who.slot, "switch row");
                    }
                    let shown = evs.iter().any(|e| matches!(e, Event::Withdraw { who, .. } if who.side == Side::Opp) || matches!(e, Event::Enter { who, forced: false } if who.side == Side::Opp));
                    assert_eq!(l.opp_shown == 1, shown);
                } else if l.opp_move != 0 {
                    t.moves += 1;
                    let struggle = MoveId(l.opp_move as u16).id() == "struggle";
                    if let Some(ob) = &other {
                        // (an asked seat whose every move the State blocks struggles whatever it picks)
                        if ob.action < 8 && !struggle {
                            if let Some(mv) = ob.own_moves[(ob.action % 4) as usize] {
                                assert_eq!(l.opp_move, vocab::mv(Some(mv)), "move id: label {} own {:?} action {} opp_forced {}", MoveId(l.opp_move as u16).id(), ob.own_moves.map(|x| x.map(|m| m.id())), ob.action, l.opp_forced);
                            }
                        }
                    }
                    let id = MoveId(l.opp_move as u16).id();
                    let shown = evs.iter().any(|e| matches!(e, Event::Move { who, mv, called_by: None, .. } if who.side == Side::Opp && mv == id));
                    assert_eq!(l.opp_shown == 1, shown, "opp_shown for {}: {:?}; events {:?}", id, l, evs);
                    // the labelled slot is the move's slot in the truth's row 3 (Struggle: entry 0)
                    if struggle {
                        assert_eq!(l.opp_action, 0);
                    } else if !st.opp_transformed && st.opp_active.is_some() {
                        if l.opp_true_moves[0].contains(&l.opp_move) {
                            assert_eq!(l.opp_true_moves[0][(l.opp_action % 4) as usize], l.opp_move, "slot of {}", id);
                            t.slot_checked += 1;
                        } else {
                            // a move outside the set (a called move it is locked into): entry 0, as opp_prior
                            assert!(l.opp_forced == 1 && l.opp_action == 0, "{} outside the set: {:?}", id, l);
                        }
                    }
                }
                t.shown += l.opp_shown as u64;
                t.hidden += (l.opp_shown == 0 && l.opp_move != 0) as u64;
            }
        }
    }
    eprintln!("{} vs {}: {:?}", a, b, t);
    t
}

#[test]
fn labels_match_what_was_played() {
    for (a, b, seed, rbr) in [("tower", "max_damage", 3, true), ("random", "random", 4, true), ("tower", "max_damage", 3, false), ("random", "random", 4, false)] {
        let mut t = play(a, b, 300, seed, rbr);
        assert!(t.moves > 1000 && t.replace > 50, "{:?}", t);
        // tower and max damage almost never switch by choice
        assert!(a != "random" || t.switches > 50, "{:?}", t);
        assert!(t.slot_checked > 500, "{:?}", t);
        assert!(t.hidden > 0, "some choices stay hidden (faint or flinch first): {:?}", t);
        t.mask_violations.remove("explained");
        assert!(t.mask_violations.is_empty(), "an opp_prior 0 on the real choice: {:?}", t.mask_violations);
        assert!(t.truth_checked > 1000, "{:?}", t);
    }
}

#[test]
fn locked_opponents_are_forced() {
    let t = play("random", "random", 600, 9, true);
    assert!(t.forced > 0, "{:?}", t);
}
