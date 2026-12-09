//! A game of a clean set as asked decisions: made-up teams played by the engine, written as lines and read
//! back through `Replay`.

use cg_engine::sim::data::*;
use cg_engine::sim::doubles::{PosChoice, PosKind};
use cg_engine::sim::log::Row;
use cg_engine::sim::options::Kind as OptKind;
use cg_engine::sim::outcome::Seeded;
use cg_engine::sim::state::State;
use cg_engine::sim::MonSpec;
use ingest::follow::{Kind, Why};
use ingest::game::{Cut, CutCause, Left, OpenKindCode, Record, Replay, Visit};
use ingest::label::{Class, N_SINGLE};
use ingest::write::{HpMode, Writer};
use players::doubles::layout::SWITCH0;

const SD: u8 = 0; // Swords Dance
const GAMBIT: u8 = 1; // Final Gambit
const UTURN: u8 = 2;
const BEAM: u8 = 3; // Hyper Beam

fn spec(species: &str) -> MonSpec {
    let mut m = [MoveId::NONE; 4];
    for (i, x) in ["swordsdance", "finalgambit", "uturn", "hyperbeam"].iter().enumerate() {
        m[i] = MoveId::from_id(x).unwrap();
    }
    MonSpec {
        species: SpeciesId::from_id(species).unwrap(),
        ability: AbilityId::from_id("pressure").unwrap(),
        item: ItemId::NONE,
        moves: m,
        nmoves: 4,
        nature: nature_from_id("serious").unwrap(),
        evs: [0; 6],
        gender: 1,
    }
}

fn sheets() -> [[MonSpec; 6]; 2] {
    [
        ["garchomp", "kingambit", "primarina", "corviknight", "dondozo", "talonflame"].map(spec),
        ["incineroar", "dragonite", "pelipper", "tyranitar", "arcanine", "rillaboom"].map(spec),
    ]
}

fn mv(index: u8, target: i8) -> PosChoice {
    PosChoice::Move { index, mega: false, target }
}

/// An engine game written as lines; replaces are answered with the first free switch.
struct G {
    t: [[MonSpec; 6]; 2],
    picks: [[u8; 4]; 2],
    st: State,
    w: Writer,
    rng: Seeded,
    lines: Vec<String>,
    /// a replace sends in the last free member first
    last_first: bool,
}

impl G {
    fn new(picks: [[u8; 4]; 2], seed: u64) -> G {
        let t = sheets();
        let mut rows: Vec<Row> = Vec::new();
        let mut rng = Seeded::new(seed);
        let st = State::start_doubles([&t[0], &t[1]], picks, &mut rng, Some(&mut rows)).unwrap();
        let mut w = Writer::new([&t[0], &t[1]], picks, HpMode::Public);
        let lines = w.start(&st, &rows).iter().map(|l| l.to_string()).collect();
        G { t, picks, st, w, rng, lines, last_first: false }
    }

    fn step(&mut self, c: [Option<[PosChoice; 2]>; 2]) {
        let mut rows: Vec<Row> = Vec::new();
        self.st.step_doubles(c, &mut self.rng, Some(&mut rows)).unwrap();
        self.lines.extend(self.w.step(&c, &rows, &self.st).iter().map(|l| l.to_string()));
    }

    /// One turn (positions that cannot move pass), then any replaces.
    fn turn(&mut self, c: [[PosChoice; 2]; 2]) {
        let o = self.st.doubles_options();
        let mut cs = [None; 2];
        for side in 0..2 {
            if o[side].kind == OptKind::Turn {
                let mut x = c[side];
                for p in 0..2 {
                    if o[side].pos[p].kind != PosKind::Move {
                        x[p] = PosChoice::Pass;
                    } else if o[side].pos[p].struggle || o[side].pos[p].forced.is_some() {
                        x[p] = mv(ingest_struggle(), 0);
                    }
                }
                cs[side] = Some(x);
            }
        }
        self.step(cs);
        self.replaces();
    }

    fn replaces(&mut self) {
        while !self.st.ended {
            let o = self.st.doubles_options();
            if !o.iter().any(|s| s.kind == OptKind::Replace) {
                return;
            }
            let mut cs = [None; 2];
            for side in 0..2 {
                if o[side].kind != OptKind::Replace {
                    continue;
                }
                let mut used = vec![];
                let mut x = [PosChoice::Pass; 2];
                let mut need = o[side].need;
                for p in 0..2 {
                    if o[side].pos[p].kind == PosKind::Switch && need > 0 {
                        let free = |s: &usize| o[side].pos[p].switches[*s] && !used.contains(s);
                        let pick = if self.last_first { (0..4).rev().find(free) } else { (0..4).find(free) };
                        if let Some(s) = pick {
                            used.push(s);
                            x[p] = PosChoice::Switch(s as u8);
                            need -= 1;
                        }
                    }
                }
                cs[side] = Some(x);
            }
            self.step(cs);
        }
    }

    fn record(&self) -> Record {
        Record { lines: self.lines.clone(), ..Default::default() }
    }

    fn open(&self, rec: &Record) -> Result<Replay, Left> {
        Replay::open(rec, [&self.t[0], &self.t[1]], &NO_OVERRIDES)
    }
}

fn ingest_struggle() -> u8 {
    cg_engine::sim::battle::STRUGGLE
}

const SDS: [PosChoice; 2] = [PosChoice::Move { index: SD, mega: false, target: 0 }; 2];

/// Every step of a replay visited in order: the visits, and the cut that ended the walk.
fn walk(r: &Replay) -> (Vec<(u64, Visit)>, Option<Cut>) {
    let mut w = r.walker();
    let mut out = vec![];
    while let Some(v) = w.next(&NO_OVERRIDES) {
        match v {
            Ok(v) => out.push((w.asked_so_far(), v)),
            Err(c) => return (out, Some(c)),
        }
    }
    (out, None)
}

fn ones(s: &[bool; N_SINGLE]) -> usize {
    s.iter().filter(|x| **x).count()
}

#[test]
fn turn_one_asks_both_seats_numbered_0_and_1_seat_0_first() {
    let mut g = G::new([[0, 1, 2, 3], [0, 1, 2, 3]], 1);
    g.turn([SDS, SDS]);
    g.turn([SDS, SDS]);
    let r = g.open(&g.record()).unwrap();
    let (v, cut) = walk(&r);
    assert!(cut.is_none());
    assert_eq!(v[0].0, 0);
    assert_eq!(v[0].1.asked.iter().map(|a| a.seat).collect::<Vec<_>>(), vec![0, 1]);
    assert_eq!(v[0].1.asked[0].open_kind, OpenKindCode::Turn);
    assert_eq!(v[1].0, 2);
}

/// Games with Hyper Beam until one gives the wanted shape at its second turn.
fn beams(both: bool) -> (G, Replay) {
    for seed in 0..60 {
        let mut g = G::new([[0, 1, 2, 3], [0, 1, 2, 3]], seed);
        let side2 = [mv(BEAM, 1), mv(BEAM, 2)];
        let side1 = if both { [mv(BEAM, 1), mv(BEAM, 2)] } else { SDS };
        g.turn([side1, side2]);
        let one = |s: usize| players::doubles::layout::pair_mask(&g.st.doubles_options()[s]).iter().filter(|x| **x).count() == 1;
        if g.st.ended || !one(1) || one(0) == !both {
            continue;
        }
        g.turn([SDS, SDS]);
        g.turn([SDS, SDS]);
        let r = g.open(&g.record()).unwrap();
        return (g, r);
    }
    panic!("no seed gave the shape");
}

#[test]
fn a_seat_with_one_legal_pair_is_filled_and_its_label_checked() {
    let (_, r) = beams(false);
    let (v, cut) = walk(&r);
    assert!(cut.is_none());
    let second = &v[1].1;
    assert_eq!(second.asked.iter().map(|a| a.seat).collect::<Vec<_>>(), vec![0]);
    assert_eq!(v[1].0, 2);
    assert_eq!(v[2].0, 3);
}

#[test]
fn a_turn_nobody_chooses_in_asks_no_one_and_numbers_nothing() {
    let (_, r) = beams(true);
    let (v, cut) = walk(&r);
    assert!(cut.is_none());
    assert!(v[1].1.asked.is_empty());
    assert_eq!(v[2].0, 2);
    assert_eq!(v[2].1.asked.len(), 2);
}

#[test]
fn replaces_at_the_end_and_in_the_middle_of_a_turn() {
    // Final Gambit faints its user: a replace at the end of the turn, for that side only (the foe it hits
    // has more HP than the user)
    let mut g = G::new([[1, 2, 0, 3], [0, 1, 2, 3]], 3);
    g.turn([[mv(SD, 0), mv(GAMBIT, 2)], SDS]);
    g.turn([SDS, SDS]);
    let r = g.open(&g.record()).unwrap();
    let (v, cut) = walk(&r);
    assert!(cut.is_none());
    let rep = v.iter().find(|x| x.1.kind == Kind::EndReplace).expect("a replace at the end");
    assert_eq!(rep.1.asked.iter().map(|a| (a.seat, a.open_kind)).collect::<Vec<_>>(), vec![(0, OpenKindCode::ReplaceEnd)]);
    // U-turn: a replace in the middle of the turn, asked of the side that pivoted
    let mut g = G::new([[0, 1, 2, 3], [0, 1, 2, 3]], 4);
    g.turn([[mv(UTURN, 1), mv(SD, 0)], SDS]);
    g.turn([SDS, SDS]);
    let r = g.open(&g.record()).unwrap();
    let (v, cut) = walk(&r);
    assert!(cut.is_none());
    let rep = v.iter().find(|x| x.1.kind == Kind::MidReplace).expect("a replace in the middle");
    assert_eq!(rep.1.asked.iter().map(|a| (a.seat, a.open_kind)).collect::<Vec<_>>(), vec![(0, OpenKindCode::ReplaceMid)]);
    // both sides faint at once: one replace step asks seat 0 then seat 1, numbered one after the other
    let mut g = G::new([[0, 1, 2, 3], [0, 1, 2, 3]], 5);
    g.turn([[mv(GAMBIT, 1), mv(SD, 0)], [mv(GAMBIT, 2), mv(SD, 0)]]);
    g.turn([SDS, SDS]);
    let r = g.open(&g.record()).unwrap();
    let (v, _) = walk(&r);
    let rep = v.iter().find(|x| x.1.kind == Kind::EndReplace && x.1.asked.len() == 2).expect("a replace asking both");
    assert_eq!(rep.1.asked.iter().map(|a| a.seat).collect::<Vec<_>>(), vec![0, 1]);
    let next = v.iter().find(|x| x.1.step == rep.1.step + 1).unwrap();
    assert_eq!(next.0, rep.0 + 2);
}

#[test]
fn a_side_that_stood_the_other_way_round_is_read_mirrored() {
    let mut g = G::new([[1, 0, 2, 3], [0, 1, 2, 3]], 6);
    g.turn([[mv(UTURN, 1), mv(SD, 0)], SDS]);
    g.turn([SDS, SDS]);
    let r = g.open(&g.record()).unwrap();
    assert!(r.picks()[0].mirror && !r.picks()[1].mirror);
    assert_eq!(r.picks()[0].order, [0, 1, 2, 3]);
    let (v, cut) = walk(&r);
    assert!(cut.is_none());
    // the engine's position a (roster 1) is the game's position b: U-turn there is the right position's single
    let first = &v[0].1.asked[0].label;
    let ut = players::doubles::layout::move_action(UTURN, 1, false) as usize;
    assert!(first.right[ut] && ones(&first.right) == 1, "the pivot is read at position b");
    assert_eq!(ones(&first.left), 1);
}

#[test]
fn a_member_never_seen_at_slot_2_and_at_slot_3() {
    // side 1 brought roster 0, 1, 2, 4 and sends in 4: the member never seen is completed at slot 2
    let mut g = G::new([[0, 1, 2, 4], [0, 1, 2, 3]], 7);
    g.last_first = true;
    g.turn([[mv(UTURN, 1), mv(SD, 0)], SDS]);
    let mut g2 = G::new([[0, 1, 2, 3], [0, 1, 2, 3]], 7);
    g2.turn([[mv(UTURN, 1), mv(SD, 0)], SDS]);
    for (g, slot) in [(&mut g, 2usize), (&mut g2, 3usize)] {
        // the pivot sent in the first free member; play on so that it came out
        g.turn([SDS, SDS]);
        let r = g.open(&g.record()).unwrap();
        let p = r.picks()[0];
        let mut want = [false; 4];
        want[slot] = true;
        assert_eq!(p.completed, want, "{:?}", p);
        assert!(p.order[2] < p.order[3]);
        let (v, cut) = walk(&r);
        assert!(cut.is_none());
        let last = v.iter().rev().find(|x| x.1.kind == Kind::Turn && x.1.played && !x.1.asked.is_empty()).unwrap();
        let l = &last.1.asked[0].label;
        assert!(!l.left[SWITCH0 as usize + slot] && !l.right[SWITCH0 as usize + slot]);
        assert!(r.completed()[0]);
    }
}

#[test]
fn the_log_ends_before_its_last_turn_is_played() {
    let mut g = G::new([[0, 1, 2, 3], [0, 1, 2, 3]], 8);
    g.turn([SDS, SDS]);
    let r = g.open(&g.record()).unwrap();
    let (v, _) = walk(&r);
    let last = &v.last().unwrap().1;
    assert!(!last.played);
    // every legal pair, but for the switches to a member never seen
    assert!(last.asked.iter().all(|a| a.label.pair.is_none() && a.label.class == if r.completed()[a.seat as usize] { Class::Part } else { Class::Unseen }));
    assert!(!r.read_to_end());
}

/// The lines up to and with the last `turn` line, then `tail`.
fn cut_at_last_turn(lines: &[String], tail: &[&str]) -> Vec<String> {
    let t = lines.iter().rposition(|l| l.starts_with("|turn|")).unwrap();
    let mut v = lines[..=t].to_vec();
    v.extend(tail.iter().map(|s| s.to_string()));
    v
}

#[test]
fn a_forfeit_or_a_tie_after_an_empty_turn_leaves_the_last_turn_never_played() {
    let mut g = G::new([[0, 1, 2, 3], [0, 1, 2, 3]], 9);
    g.turn([SDS, SDS]);
    g.turn([SDS, SDS]);
    for (tail, winner) in [(&["|", "|-message|Someone forfeited.", "|win|p2"][..], 1i8), (&["|", "|tie"][..], -1)] {
        let rec = Record { lines: cut_at_last_turn(&g.lines, tail), ..Default::default() };
        let r = g.open(&rec).unwrap();
        assert!(r.read_to_end() && r.last_turn_empty());
        assert_eq!(r.read_result(), Some(winner));
        let (v, cut) = walk(&r);
        assert!(cut.is_none());
        let last = &v.last().unwrap().1;
        assert_eq!(last.kind, Kind::Turn);
        assert!(!last.played);
        let d = r.step(r.steps() - 1).unwrap().decision.as_ref().unwrap();
        assert!(d.labels.iter().flatten().all(|l| l.why == Why::NeverPlayed));
        assert!(last.asked.iter().all(|a| a.label.pair.is_none() && a.label.class == if r.completed()[a.seat as usize] { Class::Part } else { Class::Unseen }));
    }
}

#[test]
fn a_forfeit_with_a_replace_owed_keeps_the_replace_unplayed() {
    let mut g = G::new([[0, 1, 2, 3], [0, 1, 2, 3]], 10);
    g.turn([SDS, SDS]);
    let before = g.lines.len();
    g.turn([[mv(GAMBIT, 1), mv(SD, 0)], SDS]);
    // the turn's lines up to its end, before the replace's switch
    let upkeep = before + g.lines[before..].iter().position(|l| l == "|upkeep").expect("upkeep");
    let mut lines = g.lines[..=upkeep].to_vec();
    lines.extend(["|", "|-message|Someone forfeited.", "|win|p2"].map(String::from));
    let r = g.open(&Record { lines, ..Default::default() }).unwrap();
    assert!(r.owed_at_end());
    let (v, cut) = walk(&r);
    assert!(cut.is_none());
    let last = &v.last().unwrap().1;
    assert_eq!(last.kind, Kind::EndReplace);
    assert!(!last.played);
    assert!(!r.last_step_acted());
}

#[test]
fn a_forfeit_inside_a_turn_leaves_the_replace_unplayed_and_the_last_step_without_action() {
    let mut g = G::new([[0, 1, 2, 3], [0, 1, 2, 3]], 4);
    let before = g.lines.len();
    g.turn([[mv(UTURN, 1), mv(SD, 0)], SDS]);
    g.turn([SDS, SDS]);
    // the turn's lines up to the pivot's replacement coming in
    let uturn = before + g.lines[before..].iter().position(|l| l.starts_with("|move|p1") && l.contains("|U-turn|")).expect("U-turn");
    let sw = uturn + g.lines[uturn..].iter().position(|l| l.starts_with("|switch|p1")).expect("the replacement");
    let mut lines = g.lines[..sw].to_vec();
    lines.extend(["|", "|-message|Someone forfeited.", "|win|p2"].map(String::from));
    let r = g.open(&Record { lines, ..Default::default() }).unwrap();
    assert!(r.read_to_end());
    let (v, cut) = walk(&r);
    assert!(cut.is_none());
    let last = &v.last().unwrap().1;
    assert_eq!(last.kind, Kind::MidReplace);
    assert!(!last.played);
    assert!(!r.last_step_acted());
    // a forfeit after a turn played to its end: the last step acted
    let upkeep = g.lines.iter().rposition(|l| l == "|upkeep").expect("upkeep");
    let mut lines = g.lines[..=upkeep].to_vec();
    lines.extend(["|", "|-message|Someone forfeited.", "|win|p2"].map(String::from));
    let played = g.open(&Record { lines, ..Default::default() }).unwrap();
    assert!(played.read_to_end());
    assert!(played.last_step_acted());
}

#[test]
fn an_unplaced_line_keeps_the_turns_before_it_and_shows_no_text() {
    let mut g = G::new([[0, 1, 2, 3], [0, 1, 2, 3]], 11);
    for _ in 0..3 {
        g.turn([SDS, SDS]);
    }
    let t2 = g.lines.iter().position(|l| l == "|turn|2").unwrap();
    let mut lines = g.lines.clone();
    lines.insert(t2 + 2, "|-damage|p1: Markerchu|50/100".into());
    let r = g.open(&Record { lines, ..Default::default() }).unwrap();
    let c = r.follower_cut().expect("a cut").clone();
    assert_eq!((c.cause, c.turn), (CutCause::Unplaced, 2));
    assert!(!format!("{:?}", c).contains("Markerchu"));
    assert!((1..r.steps()).all(|k| r.step(k).unwrap().decision.as_ref().unwrap().turn < 2));
    let (v, end) = walk(&r);
    assert_eq!(v.len(), r.steps() - 1);
    assert_eq!(end, Some(c));
}

#[test]
fn a_label_miss_drops_its_step_and_keeps_the_earlier_ones() {
    let mut g = G::new([[0, 1, 2, 3], [0, 1, 2, 3]], 12);
    for _ in 0..3 {
        g.turn([SDS, SDS]);
    }
    // the second side's first move of turn 2 named as a move it does not have
    let t2 = g.lines.iter().position(|l| l == "|turn|2").unwrap();
    let k = t2 + g.lines[t2..].iter().position(|l| l.starts_with("|move|p2a: ")).unwrap();
    let mut lines = g.lines.clone();
    lines[k] = lines[k].replace("Swords Dance", "Nasty Plot");
    let r = g.open(&Record { lines, ..Default::default() }).unwrap();
    let (v, cut) = walk(&r);
    let cut = cut.expect("a cut");
    assert!(matches!(cut.cause, CutCause::Label(_) | CutCause::Build), "{:?}", cut);
    assert_eq!(cut.turn, 2);
    assert_eq!(v.len(), cut.step - 1);
    assert!(v.iter().all(|x| x.1.turn < 2));
}

#[test]
fn games_refused_each_with_its_reason() {
    let mut g = G::new([[0, 1, 2, 3], [0, 1, 2, 3]], 13);
    g.turn([SDS, SDS]);
    let lines = g.lines.clone();
    let start = lines.iter().position(|l| l == "|start").unwrap();
    // no turn at all: nothing asked
    let mut none = lines[..=start + 4].to_vec();
    none.push("|win|p1".into());
    assert_eq!(g.open(&Record { lines: none, ..Default::default() }).err(), Some(Left::NoDecision));
    // a line the reader cannot place before the first decision
    let mut early = lines.clone();
    early.insert(start + 1, "|move|p1a: Markerchu|Swords Dance|p1a: Markerchu".into());
    assert_eq!(g.open(&Record { lines: early, ..Default::default() }).err(), Some(Left::CutBeforeFirst));
    // another roster than the sheets'
    let t = sheets();
    let other = [t[1], t[0]];
    assert_eq!(Replay::open(&g.record(), [&other[0], &other[1]], &NO_OVERRIDES).err(), Some(Left::TeamMismatch));
    // an Illusion user on a roster
    let mut ill = lines.clone();
    let k = ill.iter().position(|l| l.starts_with("|poke|p2|Rillaboom")).unwrap();
    ill[k] = "|poke|p2|Zoroark, L50, M|".into();
    assert_eq!(g.open(&Record { lines: ill, ..Default::default() }).err(), Some(Left::Illusion));
    // one lead shown
    let mut one = lines.clone();
    let k = one.iter().position(|l| l.starts_with("|switch|p1b: ")).unwrap();
    one.remove(k);
    assert_eq!(g.open(&Record { lines: one, ..Default::default() }).err(), Some(Left::LeadsNotShown));
    // a line that is not a protocol line
    let mut bad = lines;
    bad.push("not a line".into());
    assert_eq!(g.open(&Record { lines: bad, ..Default::default() }).err(), Some(Left::Unparsed));
}

#[test]
fn the_same_record_twice_gives_equal_visits() {
    let mut g = G::new([[1, 0, 2, 3], [0, 1, 2, 3]], 14);
    g.turn([[mv(UTURN, 1), mv(SD, 0)], SDS]);
    g.turn([SDS, SDS]);
    let rec = g.record();
    let text = |r: &Replay| walk(r).0.iter().map(|(n, v)| format!("{} {:?} {:?} {:?}", n, v.state, v.asked, v.fills)).collect::<Vec<_>>();
    let (a, b) = (g.open(&rec).unwrap(), g.open(&rec).unwrap());
    assert_eq!(text(&a), text(&b));
    assert!(a.approx_bytes() > 0);
    let _ = g.picks;
}

#[test]
fn a_failure_at_the_last_step_of_a_game_read_to_its_end_is_a_cut() {
    let mut g = G::new([[0, 1, 2, 3], [0, 1, 2, 3]], 15);
    let mut n = 0;
    while !g.st.ended && n < 10 {
        g.turn([[mv(GAMBIT, 1), mv(GAMBIT, 2)], SDS]);
        n += 1;
    }
    assert!(g.st.ended);
    let r = g.open(&g.record()).unwrap();
    assert!(r.read_to_end());
    let (_, cut) = walk(&r);
    assert!(cut.is_none());
    // the second side's last move named as one it does not have
    let t = g.lines.iter().rposition(|l| l.starts_with("|turn|")).unwrap();
    let k = t + g.lines[t..].iter().position(|l| l.starts_with("|move|p2")).expect("a move of the second side in the last turn");
    let mut lines = g.lines.clone();
    lines[k] = lines[k].replace("Swords Dance", "Nasty Plot");
    let r = g.open(&Record { lines, ..Default::default() }).unwrap();
    assert!(r.read_to_end());
    let (_, cut) = walk(&r);
    let cut = cut.expect("a cut");
    assert_eq!(cut.step, r.steps() - 1);
    assert!(matches!(cut.cause, CutCause::Label(_) | CutCause::Build), "{:?}", cut);
}

#[test]
fn the_one_turn_check_skips_a_replace_in_the_middle_of_a_turn() {
    use ingest::turn::{one_turn, Outcome, Skip};
    let mut g = G::new([[0, 1, 2, 3], [0, 1, 2, 3]], 4);
    g.turn([[mv(UTURN, 1), mv(SD, 0)], SDS]);
    g.turn([SDS, SDS]);
    let r = g.open(&g.record()).unwrap();
    let rows = one_turn(&r, &NO_OVERRIDES, 4, 0, 0);
    let mid = rows.iter().find(|x| x.kind == Kind::MidReplace).expect("a replace in the middle");
    assert_eq!(mid.outcome, Outcome::Skipped(Skip::MidOrigin));
    assert_eq!(rows.len(), r.steps() - 1);
}
