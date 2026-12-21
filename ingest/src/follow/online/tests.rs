//! The online reading on made-up lines.

use super::*;
use crate::line::parse;

const P1: [&str; 6] = ["Garchomp", "Kingambit", "Gholdengo", "Pawmot", "Dondozo", "Tatsugiri"];
const P2: [&str; 6] = ["Incineroar", "Sinistcha", "Dragonite", "Talonflame", "Pelipper", "Gengar"];

fn header() -> Vec<String> {
    let mut t = Vec::new();
    for (i, roster) in [P1, P2].iter().enumerate() {
        for sp in roster {
            t.push(format!("|poke|p{}|{}, L50|", i + 1, sp));
        }
    }
    t.push("|start".into());
    t
}

fn sw(side: usize, pos: usize, sp: &str) -> String {
    format!("|switch|p{}{}: {}|{}, L50|100/100", side + 1, ["a", "b"][pos], sp, sp)
}

/// Header, the leads given (as played, positions a then b), then the body.
fn game(leads: [[&str; 2]; 2], body: &[&str]) -> Vec<Line> {
    let mut t = header();
    for side in 0..2 {
        for pos in 0..2 {
            t.push(sw(side, pos, leads[side][pos]));
        }
    }
    t.push("|turn|1".into());
    t.extend(body.iter().map(|x| x.to_string()));
    t.iter().map(|x| parse(x).unwrap_or_else(|e| panic!("{}: {}", x, e))).collect()
}

/// The offline reading with the true picks (as played), mirrored as `picks::with_true` says: the steps with no
/// look-ahead.
fn offline(lines: &[Line], played: [[u8; BROUGHT]; 2]) -> Vec<Step> {
    let pk = crate::picks::with_true(lines, &played).unwrap();
    let mut f = Follower::new_mirrored([pk[0].order, pk[1].order], [pk[0].mirror, pk[1].mirror]);
    for l in lines {
        f.feed(l).unwrap();
    }
    f.finish().unwrap();
    f.take_steps_unsettled()
}

/// The online reading of `seat`, with a request at each of the offline reader's points (a replace `after` its
/// blank line when asked); the decisions made, as they stand at the end, with their records.
fn online(lines: &[Line], played: [[u8; BROUGHT]; 2], seat: usize, after: bool) -> (Follower, Vec<(Decision, DBattle)>) {
    let points = request_points(&offline(lines, played), seat);
    let mut f = Follower::online(OnlineSide { side: seat as u8, brought: played[seat] });
    f.keep_records();
    let place = |p: &RequestPoint| p.at_line + (after && p.kind != Kind::Turn && matches!(lines.get(p.at_line), Some(Line::Blank))) as usize;
    for i in 0..=lines.len() {
        for p in points.iter().filter(|p| place(p) == i) {
            let o = f.open(p.kind).unwrap_or_else(|e| panic!("request at {}: {:?}", i, e));
            assert_eq!((o.kind, o.at_line), (p.kind, p.at_line));
        }
        if let Some(l) = lines.get(i) {
            f.feed(l).unwrap();
        }
    }
    f.finish_online(None).unwrap();
    let r = f.take_records();
    (f, r)
}

/// Their party order set to the other record's, in it and in every record it holds (the members not seen are
/// not known online).
fn same_but_order(mut a: DBattle, b: &DBattle, th: usize) -> bool {
    fn set(x: &mut DBattle, y: &DBattle, th: usize) {
        use std::sync::Arc;
        x.sides[th].t.order = y.sides[th].t.order.clone();
        if let (Some(p), Some(q)) = (x.t.speed_rec.as_mut(), y.t.speed_rec.as_ref()) {
            set(Arc::make_mut(p), q, th);
        }
        for s in 0..2 {
            for (m, n) in x.sides[s].mons.iter_mut().zip(&y.sides[s].mons) {
                if let (Some(p), Some(q)) = (m.t.speed_in.as_mut(), n.t.speed_in.as_ref()) {
                    set(Arc::make_mut(p), q, th);
                }
            }
        }
        for (p, q) in x.starts.iter_mut().zip(&y.starts) {
            set(Arc::make_mut(&mut p.1), &q.1, th);
        }
    }
    set(&mut a, b, th);
    a == *b
}

fn check_equal(lines: &[Line], played: [[u8; BROUGHT]; 2], after: bool) {
    let off = offline(lines, played);
    let off: Vec<(&Decision, &DBattle)> = off.iter().filter_map(|s| Some((s.decision.as_ref()?, s.record.as_ref()?))).collect();
    for seat in 0..2 {
        let (_, on) = online(lines, played, seat, after);
        assert_eq!(on.len(), off.len(), "seat {}", seat);
        for (k, ((d, r), (od, or))) in on.into_iter().zip(off.iter()).enumerate() {
            assert_eq!(d, **od, "seat {} decision {}", seat, k);
            assert!(same_but_order(r, or, 1 - seat), "seat {} decision {}", seat, k);
        }
    }
}

#[test]
fn their_leads_against_roster_order_are_read_mirrored() {
    // p2 leads Sinistcha (1) at a and Incineroar (0) at b
    let lines = game([["Garchomp", "Kingambit"], ["Sinistcha", "Incineroar"]], &["|", "|move|p2b: Incineroar|Fake Out|p1a: Garchomp", "|-damage|p1a: Garchomp|90/100", "|", "|upkeep", "|turn|2"]);
    let played = [[0, 1, 4, 5], [1, 0, 2, 3]];
    let (f, recs) = online(&lines, played, 0, false);
    assert_eq!(f.their_mirror(), Some(true));
    assert_eq!(f.own_mirror(), Some(false));
    // in the game's orientation: Incineroar stands at a
    assert_eq!(recs[0].1.sides[1].at, [Some(0), Some(1)]);
    assert!(recs[0].1.mirror[1]);
    check_equal(&lines, played, false);
    // our own leads against roster order: mirrored from the picks given
    let (g, _) = online(&lines, played, 1, false);
    assert_eq!((g.own_mirror(), g.their_mirror()), (Some(true), Some(false)));
}

#[test]
fn their_members_bind_as_they_come_out_and_a_fifth_is_unplaced() {
    let mut f = Follower::online(OnlineSide { side: 0, brought: [0, 1, 4, 5] });
    let lines = game(
        [["Garchomp", "Kingambit"], ["Incineroar", "Sinistcha"]],
        &["|", "|switch|p2a: Dragonite|Dragonite, L50|100/100", "|switch|p2b: Talonflame|Talonflame, L50|100/100", "|", "|upkeep", "|turn|2", "|", "|switch|p2a: Pelipper|Pelipper, L50|100/100"],
    );
    let mut stop = None;
    for l in &lines {
        if let Err(s) = f.feed(l) {
            stop = Some(s);
            break;
        }
    }
    assert_eq!(f.picks()[1], [0, 1, 2, 3]);
    match stop {
        Some(Stop::Unplaced { why, .. }) => assert!(why.contains("a fifth member of p2"), "{}", why),
        x => panic!("{:?}", x),
    }
    // their order: the leads, the others in roster order, the swaps of the switches
    assert_eq!(f.battle.sides[1].t.order, vec![2, 3, 0, 1]);
}

#[test]
fn a_turn_is_opened_after_its_line_and_not_elsewhere() {
    let lines = game([["Garchomp", "Kingambit"], ["Incineroar", "Sinistcha"]], &["|", "|move|p1a: Garchomp|Protect|p1a: Garchomp", "|", "|upkeep", "|turn|2"]);
    let mut f = Follower::online(OnlineSide { side: 0, brought: [0, 1, 4, 5] });
    // before the first turn line
    for l in &lines[..17] {
        f.feed(l).unwrap();
    }
    assert_eq!(f.open(Kind::Turn), Err(OpenError::Mismatch));
    f.feed(&lines[17]).unwrap();
    let o = f.open(Kind::Turn).unwrap();
    assert_eq!((o.kind, o.turn, o.asked_ours, o.at_line), (Kind::Turn, 1, true, 18));
    assert_eq!(f.lines_fed(), 18);
    assert!(f.record().is_some());
    // the blank that opens the turn's lines changes nothing; a move line does
    f.feed(&lines[18]).unwrap();
    assert!(f.open(Kind::Turn).is_ok());
    f.feed(&lines[19]).unwrap();
    assert_eq!(f.open(Kind::Turn), Err(OpenError::Mismatch));
    // a replace with nothing to replace
    assert_eq!(f.open(Kind::EndReplace), Err(OpenError::Mismatch));
}

const END_REPLACE: [&str; 9] = [
    "|",
    "|move|p2a: Incineroar|Flare Blitz|p1a: Garchomp",
    "|-damage|p1a: Garchomp|0 fnt",
    "|faint|p1a: Garchomp",
    "|",
    "|upkeep",
    "|",
    "|switch|p1a: Dondozo|Dondozo, L50|100/100",
    "|turn|2",
];

#[test]
fn an_end_of_turn_replace_is_one_decision_before_or_after_its_blank() {
    let lines = game([["Garchomp", "Kingambit"], ["Incineroar", "Sinistcha"]], &END_REPLACE);
    let played = [[0, 1, 4, 5], [0, 1, 2, 3]];
    let pts = request_points(&offline(&lines, played), 0);
    let rep: Vec<&RequestPoint> = pts.iter().filter(|p| p.kind == Kind::EndReplace).collect();
    // asked before the blank that opens the replace step
    assert_eq!(rep.len(), 1);
    assert_eq!(rep[0].at_line, 24);
    assert!(matches!(lines[24], Line::Blank));
    check_equal(&lines, played, false);
    check_equal(&lines, played, true);
    // the other seat is not asked: its reading makes the same decision from the blank and the switch
    assert!(request_points(&offline(&lines, played), 1).iter().all(|p| p.kind == Kind::Turn));
}

#[test]
fn a_replace_asked_before_its_lines_is_a_mismatch() {
    let lines = game([["Garchomp", "Kingambit"], ["Incineroar", "Sinistcha"]], &END_REPLACE);
    let mut f = Follower::online(OnlineSide { side: 0, brought: [0, 1, 4, 5] });
    for l in &lines[..20] {
        f.feed(l).unwrap();
    }
    // the move line is read, the faint is not
    assert_eq!(f.open(Kind::EndReplace), Err(OpenError::Mismatch));
    for l in &lines[20..24] {
        f.feed(l).unwrap();
    }
    // asked as a replace in the middle of the turn: opened as the lines show it
    let o = f.open(Kind::MidReplace).unwrap();
    assert_eq!((o.kind, o.agrees_with_hint), (Kind::EndReplace, false));
    // asked again with no line between: the same decision
    assert_eq!(f.open(Kind::EndReplace).unwrap().at_line, o.at_line);
}

#[test]
fn their_unseen_members_stand_on_the_bench() {
    // both their leads faint while no other member of theirs was seen: the game goes on and they are asked
    let body = [
        "|",
        "|move|p1a: Garchomp|Rock Slide|p2a: Incineroar|[spread] p2a,p2b",
        "|-damage|p2a: Incineroar|0 fnt",
        "|-damage|p2b: Sinistcha|0 fnt",
        "|faint|p2a: Incineroar",
        "|faint|p2b: Sinistcha",
        "|",
        "|upkeep",
    ];
    let lines = game([["Garchomp", "Kingambit"], ["Incineroar", "Sinistcha"]], &body);
    let mut f = Follower::online(OnlineSide { side: 0, brought: [0, 1, 4, 5] });
    f.keep_records();
    for l in &lines {
        f.feed(l).unwrap();
    }
    assert_eq!(f.picks()[1], [0, 1, UNSEEN, UNSEEN]);
    assert!(!f.battle.ended);
    f.finish_online(None).unwrap();
    let recs = f.take_records();
    let rep = recs.iter().find(|(d, _)| d.kind == Kind::EndReplace).expect("their replace");
    assert_eq!(rep.0.asked, [false, true]);
    // and read on: the same decisions as the offline reading
    let mut all: Vec<&str> = body.to_vec();
    all.extend(["|", "|switch|p2a: Dragonite|Dragonite, L50|100/100", "|switch|p2b: Talonflame|Talonflame, L50|100/100", "|turn|2"]);
    let lines = game([["Garchomp", "Kingambit"], ["Incineroar", "Sinistcha"]], &all);
    check_equal(&lines, [[0, 1, 4, 5], [0, 1, 2, 3]], false);
}

#[test]
fn a_mid_turn_replace_after_a_pivot_move() {
    let body = [
        "|",
        "|move|p1a: Garchomp|U-turn|p2a: Incineroar",
        "|-damage|p2a: Incineroar|85/100",
        "|",
        "|switch|p1a: Dondozo|Dondozo, L50|100/100",
        "|move|p2b: Sinistcha|Shadow Ball|p1b: Kingambit",
        "|-damage|p1b: Kingambit|80/100",
        "|",
        "|upkeep",
        "|turn|2",
    ];
    let lines = game([["Garchomp", "Kingambit"], ["Incineroar", "Sinistcha"]], &body);
    let played = [[0, 1, 4, 5], [0, 1, 2, 3]];
    let pts = request_points(&offline(&lines, played), 0);
    assert!(pts.iter().any(|p| p.kind == Kind::MidReplace));
    check_equal(&lines, played, false);
    check_equal(&lines, played, true);
}

#[test]
fn the_end_with_a_turn_never_played_and_the_result_line() {
    let lines = game([["Garchomp", "Kingambit"], ["Incineroar", "Sinistcha"]], &[]);
    let mut f = Follower::online(OnlineSide { side: 1, brought: [0, 1, 2, 3] });
    f.keep_records();
    for l in &lines {
        f.feed(l).unwrap();
    }
    assert!(f.open(Kind::Turn).is_ok());
    assert_eq!(f.result(), None);
    f.finish_online(Some(Winner::Side(1))).unwrap();
    assert_eq!(f.result(), Some(Winner::Side(1)));
    assert_eq!(f.battle.winner, Some(1));
    let recs = f.take_records();
    assert_eq!(recs.len(), 1);
    assert!(!recs[0].0.played);
    // the offline reading of the same lines with the result line agrees
    let mut all = lines.clone();
    all.push(parse("|win|p2").unwrap());
    let off = offline(&all, [[0, 1, 4, 5], [0, 1, 2, 3]]);
    assert_eq!(off.iter().filter_map(|s| s.decision.as_ref()).cloned().collect::<Vec<_>>(), vec![recs[0].0.clone()]);
}

#[test]
fn each_result_at_the_end_is_read_as_its_line() {
    let lines = game([["Garchomp", "Kingambit"], ["Incineroar", "Sinistcha"]], &[]);
    let played = [[0, 1, 4, 5], [0, 1, 2, 3]];
    for (result, line, ended, winner) in [
        (Winner::Side(0), Some("|win|p1"), true, Some(0)),
        (Winner::Side(1), Some("|win|p2"), true, Some(1)),
        (Winner::Tie, Some("|tie"), true, None),
        (Winner::None, None, false, None),
    ] {
        let mut f = Follower::online(OnlineSide { side: 0, brought: played[0] });
        f.keep_records();
        for l in &lines {
            f.feed(l).unwrap();
        }
        f.finish_online(Some(result)).unwrap();
        assert_eq!(f.result(), Some(result));
        assert_eq!((f.battle.ended, f.battle.winner), (ended, winner), "{:?}", result);
        // the same as the offline reading of the lines with that result line (none for no result)
        let mut all = lines.clone();
        all.extend(line.map(|x| parse(x).unwrap()));
        let off = offline(&all, played);
        let decs: Vec<Decision> = off.iter().filter_map(|s| s.decision.clone()).collect();
        let on: Vec<Decision> = f.take_records().into_iter().map(|x| x.0).collect();
        assert_eq!(on, decs, "{:?}", result);
        // a result line closes the turn as never played; with none the turn is still owed
        assert_eq!(on[0].played, false, "{:?}", result);
    }
    // no result given at all reads as an unknown result
    let mut f = Follower::online(OnlineSide { side: 0, brought: played[0] });
    for l in &lines {
        f.feed(l).unwrap();
    }
    f.finish_online(None).unwrap();
    assert_eq!(f.result(), Some(Winner::None));
    assert!(!f.battle.ended);
}

#[test]
fn a_panic_inside_a_reading_step_stops_the_reader() {
    let mut f = Follower::online(OnlineSide { side: 0, brought: [0, 1, 4, 5] });
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let r: Result<(), Stop> = f.read_guarded(|_| panic!("made up"));
    std::panic::set_hook(hook);
    match r {
        Err(Stop::Unplaced { why, .. }) => assert_eq!(why, "an internal error of the reader"),
        x => panic!("{:?}", x),
    }
    assert!(f.stopped().is_some());
    assert!(f.read_guarded(|g| g.feed(&Line::Blank)).is_err());
}

#[test]
fn our_hp_on_another_scale_is_counted_and_read_on_the_first() {
    let lines = game([["Garchomp", "Kingambit"], ["Incineroar", "Sinistcha"]], &["|", "|move|p2a: Incineroar|Flare Blitz|p1a: Garchomp", "|-damage|p1a: Garchomp|150/183", "|-damage|p2a: Incineroar|90/100"]);
    let mut f = Follower::online(OnlineSide { side: 0, brought: [0, 1, 4, 5] });
    for l in &lines {
        f.feed(l).unwrap();
    }
    // the leads were shown out of 100, then Garchomp out of its maximum: read as the percent it shows
    assert_eq!(f.own_hp_scale_changes(), 1);
    assert_eq!(f.battle.sides[0].mons[0].hp, Some((81, 100)));
    assert_eq!(f.their_hp_not_percent(), 0);
}

#[test]
fn our_first_exact_scale_stays_and_their_hp_out_of_another_maximum_is_counted() {
    let mut t = header();
    t.push("|switch|p1a: Garchomp|Garchomp, L50|183/183".into());
    t.push("|switch|p1b: Kingambit|Kingambit, L50|175/175".into());
    t.push(sw(1, 0, "Incineroar"));
    t.push(sw(1, 1, "Sinistcha"));
    t.push("|turn|1".into());
    for x in ["|", "|move|p2a: Incineroar|Flare Blitz|p1b: Kingambit", "|-damage|p1b: Kingambit|50/100", "|-damage|p2a: Incineroar|55/200|[from] Recoil", "|-damage|p1b: Kingambit|80/175"] {
        t.push(x.into());
    }
    let lines: Vec<Line> = t.iter().map(|x| parse(x).unwrap()).collect();
    let mut f = Follower::online(OnlineSide { side: 0, brought: [0, 1, 4, 5] });
    for l in &lines[..lines.len() - 1] {
        f.feed(l).unwrap();
    }
    // a percent after the exact scale: the fill of that percent for the first maximum, never 50 out of 100
    assert_eq!(f.own_hp_scale_changes(), 1);
    assert_eq!(f.battle.sides[0].mons[1].hp, Some((crate::hp::fill(50, None, 175), 175)));
    assert_eq!(f.battle.sides[0].mons[1].hp, Some((88, 175)));
    // theirs out of 200: counted, kept as shown
    assert_eq!(f.their_hp_not_percent(), 1);
    assert_eq!(f.battle.sides[1].mons[0].hp, Some((55, 200)));
    // back on the first scale: nothing more is counted
    f.feed(lines.last().unwrap()).unwrap();
    assert_eq!(f.own_hp_scale_changes(), 1);
    assert_eq!(f.battle.sides[0].mons[1].hp, Some((80, 175)));
}

#[test]
fn a_sleep_ended_by_a_later_line_is_left_to_the_fill_online() {
    let body = [
        "|",
        "|move|p2b: Sinistcha|Spore|p1a: Garchomp",
        "|-status|p1a: Garchomp|slp",
        "|",
        "|upkeep",
        "|turn|2",
        "|",
        "|cant|p1a: Garchomp|slp",
        "|",
        "|upkeep",
        "|turn|3",
        "|",
        "|-curestatus|p1a: Garchomp|slp|[msg]",
        "|move|p1a: Garchomp|Protect|p1a: Garchomp",
        "|-singleturn|p1a: Garchomp|Protect",
        "|",
        "|upkeep",
        "|turn|4",
    ];
    let lines = game([["Garchomp", "Kingambit"], ["Incineroar", "Sinistcha"]], &body);
    let played = [[0, 1, 4, 5], [0, 1, 2, 3]];
    check_equal(&lines, played, false);
    // the offline reader learns from the wake line how the sleep ended; online the record at the turn it slept
    // has no such entry, so the builder takes the smallest number of turns the lines so far leave
    let raw = offline(&lines, played);
    let mut set = raw.clone();
    let mut f = Follower::new(played);
    for l in &lines {
        f.feed(l).unwrap();
    }
    f.finish().unwrap();
    track::settle_steps(&mut set, &f.battle);
    let at_turn = |steps: &[Step], n: u32| steps.iter().find(|s| s.decision.as_ref().map_or(false, |d| d.kind == Kind::Turn && d.turn == n)).and_then(|s| s.record.clone()).unwrap();
    assert!(!at_turn(&set, 2).sides[0].mons[0].t.wakes.is_empty());
    let (_, on) = online(&lines, played, 1, false);
    let rec = &on.iter().find(|(d, _)| d.kind == Kind::Turn && d.turn == 2).unwrap().1;
    assert_eq!(rec.sides[0].mons[0].status, cg_engine::sim::data::Status::Slp);
    assert!(rec.sides[0].mons[0].t.wakes.is_empty());
    assert!(rec.t.drawn.is_empty());
}

#[test]
fn a_turn_asked_twice_is_the_same_decision() {
    let lines = game([["Garchomp", "Kingambit"], ["Incineroar", "Sinistcha"]], &["|", "|move|p1a: Garchomp|Protect|p1a: Garchomp", "|", "|upkeep", "|turn|2"]);
    let mut f = Follower::online(OnlineSide { side: 1, brought: [0, 1, 2, 3] });
    for l in &lines[..18] {
        f.feed(l).unwrap();
    }
    let a = f.open(Kind::Turn).unwrap();
    assert_eq!(f.open(Kind::Turn).unwrap(), a);
    assert_eq!(f.their_mirror(), Some(false));
    // a replace asked at a turn is not one
    assert_eq!(f.open(Kind::MidReplace), Err(OpenError::Mismatch));
}

#[test]
fn the_contract_header_and_hp_forms_are_read() {
    // the header as the session writes it, then lines as a controller sends them: our HP whole numbers out of
    // the set's maximum, theirs a percent with no colour letter
    let mut t: Vec<String> = Vec::new();
    for sp in P1 {
        t.push(format!("|poke|p1|{}, L50, M|", sp));
    }
    for sp in P2 {
        t.push(format!("|poke|p2|{}, L50|", sp));
    }
    t.extend(["|teampreview|4".to_string(), "|start|".to_string()]);
    t.push("|switch|p1a: Garchomp|Garchomp, L50, M|183/183".into());
    t.push("|switch|p1b: Kingambit|Kingambit, L50, M|175/175".into());
    t.push("|switch|p2a: Incineroar|Incineroar, L50|100/100".into());
    t.push("|switch|p2b: Sinistcha|Sinistcha, L50|100/100".into());
    t.push("|turn|1".into());
    for x in ["|", "|move|p2a: Incineroar|Flare Blitz|p1b: Kingambit", "|-damage|p1b: Kingambit|150/175", "|-damage|p2a: Incineroar|20/100|[from] Recoil", "|", "|upkeep|", "|turn|2"] {
        t.push(x.into());
    }
    let lines: Vec<Line> = t.iter().map(|x| parse(x).unwrap_or_else(|e| panic!("{}: {}", x, e))).collect();
    let mut f = Follower::online(OnlineSide { side: 0, brought: [0, 1, 4, 5] });
    for l in &lines {
        f.feed(l).unwrap();
    }
    f.open(Kind::Turn).unwrap();
    let rec = f.record().unwrap();
    assert_eq!(rec.turn, 2);
    assert_eq!(rec.sides[0].mons[1].hp, Some((150, 175)));
    assert_eq!(rec.sides[1].mons[0].hp, Some((20, 100)));
    assert_eq!(rec.sides[1].mons[0].hp_color, None);
    assert_eq!(f.own_hp_scale_changes(), 0);
    assert_eq!(f.their_hp_not_percent(), 0);
}

/// Our lead at `game_pos` (as the game shows it) used Outrage in turn 1; the reader opened turn 2.
fn opened_after_a_rampage(leads: [&str; 2], brought: [u8; BROUGHT], game_pos: usize) -> Follower {
    let user = format!("p1{}: {}", ["a", "b"][game_pos], leads[game_pos]);
    let body = ["|".to_string(), format!("|move|{}|Outrage|p2a: Incineroar", user), "|-damage|p2a: Incineroar|60/100".into(), "|".into(), "|upkeep".into(), "|turn|2".into()];
    let body: Vec<&str> = body.iter().map(|s| s.as_str()).collect();
    let lines = game([leads, ["Incineroar", "Sinistcha"]], &body);
    let mut f = Follower::online(OnlineSide { side: 0, brought });
    f.keep_records();
    for l in &lines {
        f.feed(l).unwrap();
    }
    f.open(Kind::Turn).unwrap();
    f
}

/// The rampage lock of roster member `r` of ours in the record, and the number of uses it is believed to last.
fn believed(rec: &DBattle, r: usize) -> (VolRecord, i8) {
    let v = *rec.sides[0].mons[r].volatiles.iter().find(|v| v.c == conds::LOCKEDMOVE).expect("a lock");
    let n = rec.t.drawn.iter().find(|x| x.0 == v.ep).map_or_else(|| track::least_of(&v).unwrap(), |x| x.1);
    (v, n)
}

#[test]
fn an_offer_with_no_lock_ends_the_lock_the_record_believes() {
    let mut f = opened_after_a_rampage(["Garchomp", "Kingambit"], [0, 1, 4, 5], 0);
    let before = f.record().unwrap().clone();
    let (v, n) = believed(&before, 0);
    assert!(v.n < n, "the record believes the lock on");
    f.offer_locks([Some(false), None]);
    let rec = f.record().unwrap().clone();
    assert_eq!(believed(&rec, 0).1, v.n);
    assert_eq!(rec.t.drawn.iter().find(|x| x.0 == v.ep), Some(&(v.ep, v.n, false)));
    assert_eq!((f.locks_ended_by_offer(), f.lock_not_believed()), (1, 0));
    // nothing else of the record changed, and the kept record is the one read
    let mut back = rec.clone();
    back.t.drawn = before.t.drawn.clone();
    assert_eq!(back, before);
    assert_eq!(f.take_records().last().map(|x| x.1.clone()), Some(rec));
}

#[test]
fn an_offer_of_a_lock_where_none_is_believed_is_counted_and_changes_nothing() {
    let mut f = opened_after_a_rampage(["Garchomp", "Kingambit"], [0, 1, 4, 5], 0);
    let before = f.record().unwrap().clone();
    // Kingambit at b used no move: no lock believed
    f.offer_locks([Some(true), Some(true)]);
    assert_eq!((f.locks_ended_by_offer(), f.lock_not_believed()), (0, 1));
    assert_eq!(f.record(), Some(&before));
    // no offer leaves the belief
    f.offer_locks([None, None]);
    assert_eq!(f.record(), Some(&before));
    assert_eq!(f.lock_not_believed(), 1);
}

#[test]
fn an_offer_is_read_at_the_position_the_game_shows() {
    // our leads stood against roster order: Kingambit at a, Garchomp at b as the game shows them
    let mut f = opened_after_a_rampage(["Kingambit", "Garchomp"], [1, 0, 4, 5], 1);
    assert_eq!(f.own_mirror(), Some(true));
    let before = f.record().unwrap().clone();
    // position a of the game holds no lock: nothing to end there
    f.offer_locks([Some(false), None]);
    assert_eq!(f.record(), Some(&before));
    f.offer_locks([None, Some(false)]);
    let (v, n) = believed(f.record().unwrap(), 0);
    assert_eq!((n, f.locks_ended_by_offer()), (v.n, 1));
}

#[test]
fn an_offer_with_no_opened_decision_or_offline_changes_nothing() {
    let mut f = Follower::new([[0, 1, 4, 5], [0, 1, 2, 3]]);
    f.offer_locks([Some(false), Some(true)]);
    assert_eq!((f.locks_ended_by_offer(), f.lock_not_believed()), (0, 0));
    let mut g = Follower::online(OnlineSide { side: 0, brought: [0, 1, 4, 5] });
    g.offer_locks([Some(true), Some(true)]);
    assert_eq!((g.lock_not_believed(), g.record()), (0, None));
}

#[test]
fn a_free_offer_where_a_recharge_is_believed_is_counted_and_changes_nothing() {
    let body = ["|", "|move|p1a: Garchomp|Hyper Beam|p2a: Incineroar", "|-damage|p2a: Incineroar|30/100", "|-mustrecharge|p1a: Garchomp", "|", "|upkeep", "|turn|2"];
    let lines = game([["Garchomp", "Kingambit"], ["Incineroar", "Sinistcha"]], &body);
    let mut f = Follower::online(OnlineSide { side: 0, brought: [0, 1, 4, 5] });
    f.keep_records();
    for l in &lines {
        f.feed(l).unwrap();
    }
    f.open(Kind::Turn).unwrap();
    let before = f.record().unwrap().clone();
    assert!(before.sides[0].mons[0].volatiles.iter().any(|v| v.c == conds::MUSTRECHARGE));
    f.offer_locks([Some(false), Some(false)]);
    assert_eq!((f.other_lock_not_offered(), f.locks_ended_by_offer(), f.lock_not_believed()), (1, 0, 0));
    assert_eq!(f.record(), Some(&before));
    // the recharge offered as a lock agrees
    f.offer_locks([Some(true), None]);
    assert_eq!((f.other_lock_not_offered(), f.lock_not_believed()), (1, 0));
    // the kept record is the one read
    assert_eq!(f.take_records().last().map(|x| x.1.clone()), Some(before));
}

#[test]
fn an_offer_of_a_lock_the_fill_ended_keeps_it_on_one_use_more() {
    // a rampage used twice while confused: the fill takes its smallest length, two, and ends it
    let body = [
        "|",
        "|move|p2a: Incineroar|Confuse Ray|p1a: Garchomp",
        "|-start|p1a: Garchomp|confusion",
        "|-activate|p1a: Garchomp|confusion",
        "|move|p1a: Garchomp|Outrage|p2a: Incineroar",
        "|-damage|p2a: Incineroar|60/100",
        "|",
        "|upkeep",
        "|turn|2",
        "|",
        "|-activate|p1a: Garchomp|confusion",
        "|move|p1a: Garchomp|Outrage|p2a: Incineroar|[from] lockedmove",
        "|-damage|p2a: Incineroar|20/100",
        "|",
        "|upkeep",
        "|turn|3",
    ];
    let lines = game([["Garchomp", "Kingambit"], ["Incineroar", "Sinistcha"]], &body);
    let mut f = Follower::online(OnlineSide { side: 0, brought: [0, 1, 4, 5] });
    f.keep_records();
    for l in &lines {
        f.feed(l).unwrap();
    }
    f.open(Kind::Turn).unwrap();
    let before = f.record().unwrap().clone();
    let (v, n) = believed(&before, 0);
    assert_eq!((v.n, n), (2, 2), "the fill ended it");
    f.offer_locks([Some(true), None]);
    let rec = f.record().unwrap().clone();
    assert_eq!(rec.t.drawn.iter().find(|x| x.0 == v.ep), Some(&(v.ep, 3, true)));
    assert_eq!((f.locks_kept_by_offer(), f.locks_ended_by_offer(), f.lock_not_believed()), (1, 0, 0));
    let mut back = rec.clone();
    back.t.drawn = before.t.drawn.clone();
    assert_eq!(back, before);
    assert_eq!(f.take_records().last().map(|x| x.1.clone()), Some(rec));
}
