//! Seat labels on hand-written decisions: on the State of a made-up game at its first turn, and on hand-made
//! options for replaces and forced positions.

use cg_engine::sim::battle::STRUGGLE;
use cg_engine::sim::data::*;
use cg_engine::sim::doubles::{DSideOptions, PosChoice, PosKind, PosOptions};
use cg_engine::sim::options::Kind as OptKind;
use cg_engine::sim::outcome::Seeded;
use cg_engine::sim::state::State;
use cg_engine::sim::MonSpec;
use ingest::follow::{Aim, Choice, Decision, Kind, Label, Why, BROUGHT};
use ingest::label::{asked, fits, legal, mask_of, move_of, seat_label, shows_one, Class, Ctx, Miss, SeatLabel, N_SINGLE};
use players::doubles::layout::{choice_action, pair, N_PAIRS, PASS, SWITCH0};

fn spec(species: &str, item: &str, moves: &[&str]) -> MonSpec {
    let mut m = [MoveId::NONE; 4];
    for (i, x) in moves.iter().enumerate() {
        m[i] = MoveId::from_id(x).unwrap();
    }
    MonSpec {
        species: SpeciesId::from_id(species).unwrap(),
        ability: AbilityId::from_id("pressure").unwrap(),
        item: if item.is_empty() { ItemId::NONE } else { ItemId::from_id(item).unwrap() },
        moves: m,
        nmoves: moves.len() as u8,
        nature: nature_from_id("serious").unwrap(),
        evs: [0; 6],
        gender: 1,
    }
}

/// Side 1: a Mega Garchomp holder at a and Incineroar at b; side 2 without a Mega stone.
fn start() -> State {
    let a = vec![
        spec("garchomp", "garchompite", &["dragonclaw", "earthquake", "protect"]),
        spec("incineroar", "", &["fakeout", "flareblitz", "partingshot"]),
        spec("primarina", "", &["moonblast"]),
        spec("corviknight", "", &["bravebird"]),
        spec("dondozo", "", &["wavecrash"]),
        spec("tatsugiri", "", &["dracometeor"]),
    ];
    let b = vec![
        spec("gholdengo", "", &["shadowball", "makeitrain"]),
        spec("kingambit", "", &["kowtowcleave", "suckerpunch"]),
        spec("dragonite", "", &["extremespeed"]),
        spec("sinistcha", "", &["matchagotcha"]),
        spec("talonflame", "", &["bravebird"]),
        spec("pelipper", "", &["hurricane"]),
    ];
    State::start_doubles([&a, &b], [[0, 1, 2, 3], [0, 1, 2, 3]], &mut Seeded::new(1), None).unwrap()
}

fn lab(choice: Choice, why: Why) -> Label {
    Label { choice, why }
}

fn dec(kind: Kind, side: usize, l: [Label; 2]) -> Decision {
    let any = lab(Choice::Any, Why::NeverPlayed);
    let mut labels = [[any; 2]; 2];
    labels[side] = l;
    Decision { kind, turn: 1, asked: [true, true], labels, played: true, at_line: 0 }
}

const PICKS: [u8; BROUGHT] = [0, 1, 2, 3];
const NONE: [bool; BROUGHT] = [false; BROUGHT];

fn label_of(st: &State, o: &DSideOptions, d: &Decision, completed: &[bool; BROUGHT]) -> Result<SeatLabel, Miss> {
    let m = mask_of(o);
    seat_label(d, &Ctx { state: st, side: 0, opts: o, mask: &m, picks: &PICKS, completed })
}

fn ones(s: &[bool; N_SINGLE]) -> Vec<usize> {
    (0..N_SINGLE).filter(|&a| s[a]).collect()
}

fn legal_singles(o: &DSideOptions) -> [Vec<usize>; 2] {
    let m = mask_of(o);
    let mut v = [vec![], vec![]];
    for a in 0..N_SINGLE {
        if (0..N_SINGLE).any(|r| m[a * N_SINGLE + r]) {
            v[0].push(a);
        }
        if (0..N_SINGLE).any(|l| m[l * N_SINGLE + a]) {
            v[1].push(a);
        }
    }
    v
}

#[test]
fn a_move_with_its_target_fixed_and_the_same_move_aimed_anywhere() {
    let st = start();
    let o = st.doubles_options()[0];
    let dc = MoveId::from_id("dragonclaw").unwrap();
    let fo = MoveId::from_id("fakeout").unwrap();
    let d = dec(Kind::Turn, 0, [lab(Choice::Move { mv: dc, aim: Aim::At(1), mega: false }, Why::Shown), lab(Choice::Move { mv: fo, aim: Aim::At(2), mega: false }, Why::Shown)]);
    let l = label_of(&st, &o, &d, &NONE).unwrap();
    let (lp, rp) = (choice_action(&o.pos[0], PosChoice::Move { index: 0, mega: false, target: 1 }), choice_action(&o.pos[1], PosChoice::Move { index: 0, mega: false, target: 2 }));
    assert_eq!(ones(&l.left), vec![lp as usize]);
    assert_eq!(ones(&l.right), vec![rp as usize]);
    assert_eq!(l.pair, Some(pair(lp, rp)));
    assert_eq!(l.class, Class::Full);
    assert_eq!(l.pos_known, [true, true]);
    // aimed anywhere: every legal target of the move, no pair
    let d = dec(Kind::Turn, 0, [lab(Choice::Move { mv: dc, aim: Aim::Any, mega: false }, Why::Redirected), lab(Choice::Move { mv: fo, aim: Aim::At(2), mega: false }, Why::Shown)]);
    let l = label_of(&st, &o, &d, &NONE).unwrap();
    assert_eq!(ones(&l.left).len(), o.pos[0].target_list(0).len());
    assert_eq!(l.pair, None);
    assert_eq!(l.class, Class::Part);
    // the rules that show the choice give one single
    for w in [Why::Shown, Why::NoTargetChoice, Why::Revived] {
        assert!(shows_one(w));
    }
    let eq = MoveId::from_id("earthquake").unwrap();
    let d = dec(Kind::Turn, 0, [lab(Choice::Move { mv: eq, aim: Aim::At(0), mega: false }, Why::NoTargetChoice), lab(Choice::Move { mv: fo, aim: Aim::At(1), mega: false }, Why::Shown)]);
    let l = label_of(&st, &o, &d, &NONE).unwrap();
    assert_eq!(ones(&l.left).len(), 1);
    assert!(l.pair.is_some());
}

#[test]
fn mega_evolution_seen_not_seen_and_either() {
    let st = start();
    let o = st.doubles_options()[0];
    assert!(o.pos[0].mega);
    let right = lab(Choice::AnyMove { mega: Some(false) }, Why::NotActed);
    let with = |mega| label_of(&st, &o, &dec(Kind::Turn, 0, [lab(Choice::AnyMove { mega }, Why::NotActed), right]), &NONE).unwrap();
    let l = with(Some(true));
    assert!(!ones(&l.left).is_empty() && ones(&l.left).iter().all(|&a| (20..40).contains(&a)));
    let l = with(Some(false));
    assert!(ones(&l.left).iter().all(|&a| a < 20));
    let l = with(None);
    let left = ones(&l.left);
    assert!(left.iter().any(|&a| a < 20) && left.iter().any(|&a| (20..40).contains(&a)));
    assert!(left.iter().all(|&a| a < 40));
}

#[test]
fn a_position_that_did_not_act_allows_every_move_and_no_switch() {
    let st = start();
    let o = st.doubles_options()[0];
    let na = lab(Choice::AnyMove { mega: Some(false) }, Why::NotActed);
    let l = label_of(&st, &o, &dec(Kind::Turn, 0, [na, na]), &NONE).unwrap();
    let legal = legal_singles(&o);
    assert_eq!(ones(&l.left), legal[0].iter().copied().filter(|&a| a < 20).collect::<Vec<_>>());
    assert_eq!(ones(&l.right), legal[1].iter().copied().filter(|&a| a < 20).collect::<Vec<_>>());
}

/// A replace: `switch_at` positions must switch, each to any of `slots`; the others pass.
fn replace(switch_at: &[usize], slots: &[usize], pass: bool) -> DSideOptions {
    let mut o = DSideOptions { kind: OptKind::Replace, need: switch_at.len() as u8, ..Default::default() };
    for p in 0..2 {
        if switch_at.contains(&p) {
            o.pos[p].kind = PosKind::Switch;
            for &s in slots {
                o.pos[p].switches[s] = true;
            }
            o.pos[p].pass = pass;
        } else {
            o.pos[p].kind = PosKind::Pass;
        }
    }
    o
}

#[test]
fn a_replace_takes_the_switch_shown_and_the_other_position_passes() {
    let st = start();
    let o = replace(&[0], &[2, 3], false);
    let d = dec(Kind::EndReplace, 0, [lab(Choice::Switch(3), Why::Shown), lab(Choice::Pass, Why::Shown)]);
    let l = label_of(&st, &o, &d, &NONE).unwrap();
    assert_eq!(ones(&l.left), vec![SWITCH0 as usize + 3]);
    assert_eq!(ones(&l.right), vec![PASS as usize]);
    assert_eq!(l.class, Class::Full);
    // Revival Blessing: the revived member, offered by the options
    let o = replace(&[1], &[0, 2], false);
    let d = dec(Kind::MidReplace, 0, [lab(Choice::Pass, Why::Shown), lab(Choice::Switch(0), Why::Revived)]);
    let l = label_of(&st, &o, &d, &NONE).unwrap();
    assert_eq!(ones(&l.right), vec![SWITCH0 as usize]);
}

#[test]
fn never_played_allows_every_legal_single_unless_a_member_was_never_seen() {
    let st = start();
    let o = st.doubles_options()[0];
    let np = lab(Choice::Any, Why::NeverPlayed);
    let d = Decision { played: false, ..dec(Kind::Turn, 0, [np, np]) };
    let l = label_of(&st, &o, &d, &NONE).unwrap();
    let legal = legal_singles(&o);
    assert_eq!([ones(&l.left), ones(&l.right)], legal);
    assert_eq!((l.pair, l.class, l.pos_unseen), (None, Class::Unseen, [true, true]));
    // the member at slot 3 was never seen: its switch is not allowed, so not every legal pair is
    let l = label_of(&st, &o, &d, &[false, false, false, true]).unwrap();
    assert!(!l.left[SWITCH0 as usize + 3] && !l.right[SWITCH0 as usize + 3]);
    assert!(l.left[SWITCH0 as usize + 2]);
    assert_eq!(l.class, Class::Part);
    assert!(!l.widened);
}

#[test]
fn a_member_never_seen_at_slot_2_or_3_is_left_out_widened_or_named() {
    let st = start();
    let o = st.doubles_options()[0];
    let any = lab(Choice::Any, Why::NeverPlayed);
    for s in [2usize, 3] {
        let mut comp = NONE;
        comp[s] = true;
        let l = label_of(&st, &o, &dec(Kind::Turn, 0, [any, any]), &comp).unwrap();
        assert!(!l.left[SWITCH0 as usize + s] && !l.right[SWITCH0 as usize + s]);
        assert!(l.left[SWITCH0 as usize + (5 - s)]);
    }
    // a replace whose only switch is the member never seen: every legal pair is allowed
    let o = replace(&[0], &[3], false);
    let comp = [false, false, false, true];
    let l = label_of(&st, &o, &dec(Kind::EndReplace, 0, [any, lab(Choice::Pass, Why::Shown)]), &comp).unwrap();
    assert!(l.widened);
    assert_eq!(l.class, Class::Unseen);
    assert_eq!(ones(&l.left), vec![SWITCH0 as usize + 3]);
    // a label naming it is a contradiction
    let d = dec(Kind::EndReplace, 0, [lab(Choice::Switch(PICKS[3]), Why::Shown), lab(Choice::Pass, Why::Shown)]);
    assert_eq!(label_of(&st, &o, &d, &comp), Err(Miss::NamesCompleted));
}

#[test]
fn singles_legal_alone_and_no_legal_pair() {
    let st = start();
    let o = st.doubles_options()[0];
    // Mega Evolution at both positions: both sides of one Mega
    let mut two = o;
    two.pos[1].mega = true;
    let m = lab(Choice::AnyMove { mega: Some(true) }, Why::NotActed);
    assert_eq!(label_of(&st, &two, &dec(Kind::Turn, 0, [m, m]), &NONE), Err(Miss::NoPair));
    // two switches to one slot in a replace
    let o2 = replace(&[0, 1], &[2, 3], false);
    let sw = lab(Choice::Switch(2), Why::Shown);
    assert_eq!(label_of(&st, &o2, &dec(Kind::EndReplace, 0, [sw, sw]), &NONE), Err(Miss::NoPair));
    // a label that fits no legal single
    let other = MoveId::from_id("hurricane").unwrap();
    let bad = lab(Choice::Move { mv: other, aim: Aim::Any, mega: false }, Why::Shown);
    let ok = lab(Choice::AnyMove { mega: None }, Why::NotActed);
    assert_eq!(label_of(&st, &o, &dec(Kind::Turn, 0, [bad, ok]), &NONE), Err(Miss::Left));
    assert_eq!(label_of(&st, &o, &dec(Kind::Turn, 0, [ok, bad]), &NONE), Err(Miss::Right));
}

#[test]
fn one_legal_pair_is_the_set_whatever_the_label() {
    let st = start();
    let forced = PosOptions { kind: PosKind::Move, struggle: true, ..Default::default() };
    let o = DSideOptions { kind: OptKind::Turn, need: 0, pos: [forced, PosOptions { kind: PosKind::Pass, ..Default::default() }] };
    let m = mask_of(&o);
    assert_eq!(m.iter().filter(|x| **x).count(), 1);
    assert!(!asked(&o, &m));
    let l = label_of(&st, &o, &dec(Kind::Turn, 0, [lab(Choice::Any, Why::Locked), lab(Choice::Pass, Why::Empty)]), &NONE).unwrap();
    assert_eq!(ones(&l.left), vec![choice_action(&forced, PosChoice::Move { index: STRUGGLE, mega: false, target: 0 }) as usize]);
    assert_eq!(ones(&l.right), vec![PASS as usize]);
    assert_eq!(l.class, Class::Unseen);
    assert!(asked(&st.doubles_options()[0], &mask_of(&st.doubles_options()[0])));
    let _ = N_PAIRS;
}

/// The gate's `fits` before it moved, kept for the comparison.
fn old_fits(l: &Label, c: PosChoice, s: &State, side: usize, pos: usize, po: &PosOptions, picks: &[u8; BROUGHT]) -> bool {
    match (l.choice, c) {
        (Choice::Any, _) => true,
        (Choice::Pass, PosChoice::Pass) => true,
        (Choice::Switch(r), PosChoice::Switch(slot)) => picks.get(slot as usize) == Some(&r),
        (Choice::AnyMove { mega }, PosChoice::Move { mega: m, .. }) => mega.map_or(true, |x| x == m),
        (Choice::Move { mv, aim, mega }, PosChoice::Move { index, mega: m, target }) => {
            m == mega
                && move_of(s, side, pos, po, index) == Some(mv)
                && match aim {
                    Aim::Any => true,
                    Aim::At(t) => t == target,
                }
        }
        _ => false,
    }
}

#[test]
fn the_moved_fits_equals_the_old_one_on_a_table() {
    let st = start();
    let o = st.doubles_options()[0];
    let picks = [4, 1, 0, 5];
    let mvs = ["dragonclaw", "earthquake", "protect", "fakeout", "hurricane"].map(|m| MoveId::from_id(m).unwrap());
    let mut labels = vec![
        lab(Choice::Any, Why::NeverPlayed),
        lab(Choice::Pass, Why::Empty),
        lab(Choice::Switch(0), Why::Shown),
        lab(Choice::Switch(5), Why::Shown),
        lab(Choice::AnyMove { mega: None }, Why::NotActed),
        lab(Choice::AnyMove { mega: Some(true) }, Why::NotActed),
        lab(Choice::AnyMove { mega: Some(false) }, Why::NotActed),
    ];
    for mv in mvs {
        for aim in [Aim::Any, Aim::At(1), Aim::At(-2), Aim::At(0)] {
            for mega in [false, true] {
                labels.push(lab(Choice::Move { mv, aim, mega }, Why::Shown));
            }
        }
    }
    let mut n = 0;
    for pos in 0..2 {
        let po = &o.pos[pos];
        let mut cs = legal(po);
        cs.push(PosChoice::Pass);
        cs.push(PosChoice::Switch(3));
        for l in &labels {
            for &c in &cs {
                assert_eq!(fits(l, c, &st, 0, pos, po, &picks), old_fits(l, c, &st, 0, pos, po, &picks), "{:?} {:?}", l, c);
                n += 1;
            }
        }
    }
    assert!(n > 500);
}
