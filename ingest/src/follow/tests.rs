//! The Follower on made-up lines.

use super::*;

const P1: [&str; 6] = ["Garchomp", "Kingambit", "Gholdengo", "Pawmot", "Dondozo", "Tatsugiri"];
const P2: [&str; 6] = ["Incineroar", "Sinistcha", "Dragonite", "Talonflame", "Pelipper", "Gengar"];
/// p1 leads Garchomp and Kingambit with Dondozo and Tatsugiri behind; p2 leads Incineroar and Sinistcha.
const PICKS: Picks = [[0, 1, 4, 5], [0, 1, 2, 3]];

fn mv(name: &str) -> MoveId {
    move_named(name).unwrap_or_else(|| panic!("no move {}", name))
}

fn head(picks: &Picks) -> Vec<String> {
    head_of([P1, P2], picks)
}

fn head_of(rosters: [[&str; 6]; 2], picks: &Picks) -> Vec<String> {
    let mut t = Vec::new();
    for (i, roster) in rosters.iter().enumerate() {
        for sp in roster {
            t.push(format!("|poke|p{}|{}, L50|", i + 1, sp));
        }
    }
    t.push("|start".into());
    for side in 0..2 {
        for pos in 0..2 {
            let sp = rosters[side][picks[side][pos] as usize];
            t.push(format!("|switch|p{}{}: {}|{}, L50|100/100", side + 1, ["a", "b"][pos], sp, sp));
        }
    }
    t.push("|turn|1".into());
    t
}

/// The whole game read, with the steps it gave.
fn follow(picks: Picks, body: &[&str]) -> (Follower, Vec<Step>) {
    follow_rosters([P1, P2], picks, body)
}

fn follow_rosters(rosters: [[&str; 6]; 2], picks: Picks, body: &[&str]) -> (Follower, Vec<Step>) {
    let mut f = Follower::new(picks);
    for t in head_of(rosters, &picks).iter().map(String::as_str).chain(body.iter().copied()) {
        let l = parse(t).unwrap_or_else(|e| panic!("{}: {}", t, e));
        f.feed(&l).unwrap_or_else(|e| panic!("{}: {:?}", t, e));
    }
    f.finish().unwrap();
    let steps = f.take_steps();
    (f, steps)
}

fn dec(steps: &[Step], k: usize) -> &Decision {
    steps[k].decision.as_ref().expect("a decision")
}

fn label(steps: &[Step], k: usize, side: usize, pos: usize) -> Label {
    dec(steps, k).labels[side][pos]
}

fn at(mv_name: &str, loc: i8) -> Choice {
    Choice::Move { mv: mv(mv_name), aim: Aim::At(loc), mega: false }
}

fn any_at(mv_name: &str) -> Choice {
    Choice::Move { mv: mv(mv_name), aim: Aim::Any, mega: false }
}

#[test]
fn shown_moves_and_a_chosen_switch() {
    let (_, s) = follow(
        PICKS,
        &[
            "|",
            "|switch|p1a: Dondozo|Dondozo, L50|100/100",
            "|move|p2b: Sinistcha|Protect|p2b: Sinistcha",
            "|-singleturn|p2b: Sinistcha|Protect",
            "|move|p1b: Kingambit|Kowtow Cleave|p2a: Incineroar",
            "|-damage|p2a: Incineroar|50/100",
            "|move|p2a: Incineroar|Fake Out|p1b: Kingambit",
            "|-damage|p1b: Kingambit|90/100",
            "|",
            "|upkeep",
            "|turn|2",
        ],
    );
    let d = dec(&s, 1);
    assert_eq!((d.kind, d.turn, d.asked, d.played), (Kind::Turn, 1, [true, true], true));
    assert_eq!(label(&s, 1, 0, 0), Label::new(Choice::Switch(4), Why::Shown));
    assert_eq!(label(&s, 1, 0, 1), Label::new(at("Kowtow Cleave", 1), Why::Shown));
    assert_eq!(label(&s, 1, 1, 0), Label::new(at("Fake Out", 2), Why::Shown));
    assert_eq!(label(&s, 1, 1, 1), Label::new(at("Protect", 0), Why::NoTargetChoice));
    // the chosen switch replaced a living Pokémon: a Withdraw comes before its Enter
    let r = &s[1].rows;
    let w = r.iter().position(|x| matches!(x, Row::Withdraw { p: (0, 0), .. })).expect("withdraw");
    assert!(matches!(r[w + 1], Row::Enter { p: (0, 2), forced: false }));
}

#[test]
fn redirection_and_absorption_allow_every_target() {
    let (_, s) = follow(
        PICKS,
        &[
            "|",
            "|move|p2b: Sinistcha|Rage Powder|p2b: Sinistcha",
            "|-singleturn|p2b: Sinistcha|move: Rage Powder",
            "|move|p1a: Garchomp|Dragon Claw|p2b: Sinistcha",
            "|-damage|p2b: Sinistcha|60/100",
            "|move|p1b: Kingambit|Thunder Punch|p2a: Incineroar",
            "|-activate|p2a: Incineroar|ability: Lightning Rod",
            "|move|p2a: Incineroar|Knock Off|p1a: Garchomp",
            "|-damage|p1a: Garchomp|80/100",
            "|",
            "|upkeep",
            "|turn|2",
        ],
    );
    assert_eq!(label(&s, 1, 0, 0), Label::new(any_at("Dragon Claw"), Why::Redirected));
    assert_eq!(label(&s, 1, 0, 1), Label::new(any_at("Thunder Punch"), Why::Absorbed));
    assert_eq!(label(&s, 1, 1, 0), Label::new(at("Knock Off", 1), Why::Shown));
}

#[test]
fn an_emptied_foe_position_retargets_and_the_fainted_did_not_act() {
    let (_, s) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Dragon Claw|p2a: Incineroar",
            "|-damage|p2a: Incineroar|0 fnt",
            "|faint|p2a: Incineroar",
            "|move|p1b: Kingambit|Kowtow Cleave|p2b: Sinistcha",
            "|-damage|p2b: Sinistcha|50/100",
            "|move|p2b: Sinistcha|Pollen Puff|p1a: Garchomp",
            "|-damage|p1a: Garchomp|70/100",
            "|",
            "|upkeep",
            "|",
            "|switch|p2a: Dragonite|Dragonite, L50|100/100",
            "|turn|2",
        ],
    );
    assert_eq!(label(&s, 1, 0, 0), Label::new(at("Dragon Claw", 1), Why::Shown));
    assert_eq!(label(&s, 1, 0, 1), Label::new(any_at("Kowtow Cleave"), Why::Retargeted));
    // its ally's position is empty, but an aim at a fainted ally is not retargeted at a foe
    assert_eq!(label(&s, 1, 1, 1), Label::new(at("Pollen Puff", 1), Why::Shown));
    assert_eq!(label(&s, 1, 1, 0), Label::new(Choice::AnyMove { mega: Some(false) }, Why::NotActed));
    let d = dec(&s, 2);
    assert_eq!((d.kind, d.asked), (Kind::EndReplace, [false, true]));
    assert_eq!(label(&s, 2, 1, 0), Label::new(Choice::Switch(2), Why::Shown));
    assert_eq!(label(&s, 2, 1, 1), PASS);
}

#[test]
fn notarget_and_still_lines_name_no_target() {
    let (_, s) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Dragon Claw|p2: Incineroar|[notarget]",
            "|-fail|p1a: Garchomp",
            "|move|p1b: Kingambit|Sucker Punch||[still]",
            "|-fail|p1b: Kingambit",
            "|",
            "|upkeep",
            "|turn|2",
        ],
    );
    assert_eq!(label(&s, 1, 0, 0), Label::new(any_at("Dragon Claw"), Why::NoTarget));
    assert_eq!(label(&s, 1, 0, 1), Label::new(any_at("Sucker Punch"), Why::NoTarget));
}

#[test]
fn a_move_tagged_from_is_never_a_choice() {
    let (_, s) = follow(
        PICKS,
        &[
            "|",
            "|move|p2a: Incineroar|Taunt|p1a: Garchomp",
            "|move|p1a: Garchomp|Taunt|p2a: Incineroar|[from] ability: Magic Bounce",
            "|move|p1a: Garchomp|Sleep Talk|p1a: Garchomp",
            "|move|p1a: Garchomp|Dragon Claw|p2a: Incineroar|[from] move: Sleep Talk",
            "|-damage|p2a: Incineroar|60/100",
            "|move|p1b: Kingambit|Outrage|p2b: Sinistcha|[from] lockedmove",
            "|-damage|p2b: Sinistcha|60/100",
            "|move|p2b: Sinistcha|Spore|p1b: Kingambit",
            "|-status|p1b: Kingambit|slp",
            "|",
            "|upkeep",
            "|turn|2",
        ],
    );
    assert_eq!(label(&s, 1, 0, 0), Label::new(at("Sleep Talk", 0), Why::NoTargetChoice));
    assert_eq!(label(&s, 1, 0, 1), Label::new(Choice::Any, Why::Locked));
    assert_eq!(label(&s, 1, 1, 0), Label::new(at("Taunt", 1), Why::Shown));
    assert_eq!(label(&s, 1, 1, 1), Label::new(at("Spore", 2), Why::Shown));
    // only the called move is not the user's own
    let own: Vec<bool> = s[1].rows.iter().filter_map(|r| match r {
        Row::Move { p: (0, 0), called_by, .. } => Some(*called_by == Fx::None),
        _ => None,
    }).collect();
    assert_eq!(own, [false, true, false]);
}

#[test]
fn commander_passes_and_a_tatsugiri_going_in_first_did_not_act() {
    let picks: Picks = [[5, 0, 4, 1], [0, 1, 2, 3]];
    let (f, s) = follow(
        picks,
        &[
            "|",
            "|switch|p1b: Dondozo|Dondozo, L50|100/100",
            "|-activate|p1a: Tatsugiri|ability: Commander|[of] p1b: Dondozo",
            "|move|p2a: Incineroar|Fake Out|p1b: Dondozo",
            "|-damage|p1b: Dondozo|90/100",
            "|",
            "|upkeep",
            "|turn|2",
            "|",
            "|move|p1b: Dondozo|Order Up|p2a: Incineroar",
            "|-damage|p2a: Incineroar|40/100",
            "|",
            "|upkeep",
            "|turn|3",
        ],
    );
    assert_eq!(label(&s, 1, 0, 0), Label::new(Choice::Any, Why::Commander));
    assert_eq!(label(&s, 1, 0, 1), Label::new(Choice::Switch(4), Why::Shown));
    assert_eq!(label(&s, 2, 0, 0), Label::new(Choice::Pass, Why::Commander));
    // an aim at the commanding ally is not retargeted at a foe: the named foe is the aim
    assert_eq!(label(&s, 2, 0, 1), Label::new(at("Order Up", 1), Why::Shown));
    assert_eq!(f.battle.mon(0, 5).commanding, Some(4));
}

#[test]
fn replace_rounds_in_a_row_are_separate_decisions() {
    let (_, s) = follow(
        PICKS,
        &[
            "|",
            "|move|p1b: Kingambit|Stealth Rock|p2b: Sinistcha",
            "|-sidestart|p2: p2|move: Stealth Rock",
            "|move|p1a: Garchomp|Dragon Claw|p2a: Incineroar",
            "|-damage|p2a: Incineroar|0 fnt",
            "|faint|p2a: Incineroar",
            "|move|p2b: Sinistcha|Spore|p1a: Garchomp",
            "|-status|p1a: Garchomp|slp",
            "|",
            "|upkeep",
            "|",
            "|switch|p2a: Dragonite|Dragonite, L50|100/100",
            "|-damage|p2a: Dragonite|0 fnt|[from] Stealth Rock",
            "|faint|p2a: Dragonite",
            "|",
            "|switch|p2a: Talonflame|Talonflame, L50|100/100",
            "|turn|2",
        ],
    );
    let kinds: Vec<Kind> = s.iter().filter_map(|x| x.decision.as_ref()).map(|d| d.kind).collect();
    assert_eq!(kinds, [Kind::Turn, Kind::EndReplace, Kind::EndReplace, Kind::Turn]);
    assert_eq!(label(&s, 2, 1, 0), Label::new(Choice::Switch(2), Why::Shown));
    assert_eq!(label(&s, 3, 1, 0), Label::new(Choice::Switch(3), Why::Shown));
    assert_eq!(dec(&s, 3).asked, [false, true]);
    // the log ends at the turn line: that decision was asked and never played
    let last = dec(&s, 4);
    assert!(!last.played);
    assert_eq!(last.labels, [[Label::new(Choice::Any, Why::NeverPlayed); 2]; 2]);
}

#[test]
fn a_replace_owed_when_the_log_ends_is_kept_unplayed() {
    let (_, s) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Dragon Claw|p2a: Incineroar",
            "|-damage|p2a: Incineroar|0 fnt",
            "|faint|p2a: Incineroar",
            "|",
            "|upkeep",
        ],
    );
    assert_eq!(s.len(), 3);
    let d = dec(&s, 2);
    assert_eq!((d.kind, d.asked, d.played), (Kind::EndReplace, [false, true], false));
}

#[test]
fn perish_song_faints_after_upkeep_ask_a_replace_at_the_end_of_the_turn() {
    let (f, s) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Protect|p1a: Garchomp",
            "|-singleturn|p1a: Garchomp|Protect",
            "|",
            "|-start|p1b: Kingambit|perish0",
            "|-start|p2a: Incineroar|perish1",
            "|upkeep",
            "|faint|p1b: Kingambit",
            "|",
            "|switch|p1b: Dondozo|Dondozo, L50|100/100",
            "|turn|2",
        ],
    );
    let kinds: Vec<Kind> = s.iter().filter_map(|x| x.decision.as_ref()).map(|d| d.kind).collect();
    assert_eq!(kinds, [Kind::Turn, Kind::EndReplace, Kind::Turn]);
    assert_eq!(dec(&s, 2).asked, [true, false]);
    assert_eq!(label(&s, 2, 0, 1), Label::new(Choice::Switch(4), Why::Shown));
    assert_eq!(label(&s, 2, 0, 0), PASS);
    // the faint after upkeep belongs to the turn's step
    assert!(s[1].rows.iter().any(|r| matches!(r, Row::Faint { p: (0, 1) })));
    assert!(f.battle.mon(0, 1).fainted);
}

#[test]
fn a_faint_with_no_bench_left_asks_no_replace() {
    let (_, s) = follow(
        PICKS,
        &[
            "|",
            "|move|p2a: Incineroar|Flare Blitz|p1a: Garchomp",
            "|-damage|p1a: Garchomp|0 fnt",
            "|faint|p1a: Garchomp",
            "|",
            "|upkeep",
            "|",
            "|switch|p1a: Dondozo|Dondozo, L50|100/100",
            "|turn|2",
            "|",
            "|move|p2a: Incineroar|Flare Blitz|p1a: Dondozo",
            "|-damage|p1a: Dondozo|0 fnt",
            "|faint|p1a: Dondozo",
            "|",
            "|upkeep",
            "|",
            "|switch|p1a: Tatsugiri|Tatsugiri, L50|100/100",
            "|turn|3",
            "|",
            "|move|p2a: Incineroar|Flare Blitz|p1a: Tatsugiri",
            "|-damage|p1a: Tatsugiri|0 fnt",
            "|faint|p1a: Tatsugiri",
            "|",
            "|upkeep",
            "|turn|4",
            "|",
            "|move|p1b: Kingambit|Kowtow Cleave|p2a: Incineroar",
            "|-damage|p2a: Incineroar|50/100",
            "|",
            "|upkeep",
            "|turn|5",
        ],
    );
    let kinds: Vec<Kind> = s.iter().filter_map(|x| x.decision.as_ref()).map(|d| d.kind).collect();
    assert_eq!(kinds, [Kind::Turn, Kind::EndReplace, Kind::Turn, Kind::EndReplace, Kind::Turn, Kind::Turn, Kind::Turn]);
    // the third faint left no one to send: turn 4 follows at once, with the fainted position empty
    let d = dec(&s, 6);
    assert_eq!((d.kind, d.turn, d.asked, d.played), (Kind::Turn, 4, [true, true], true));
    assert_eq!(label(&s, 6, 0, 0), Label::new(Choice::Pass, Why::Empty));
    assert_eq!(label(&s, 6, 0, 1), Label::new(at("Kowtow Cleave", 1), Why::Shown));
    let d = dec(&s, 5);
    assert_eq!((d.kind, d.turn), (Kind::Turn, 3));
    assert_eq!(label(&s, 5, 1, 0), Label::new(at("Flare Blitz", 1), Why::Shown));
}

#[test]
fn revival_blessing_is_a_replace_whose_choice_is_the_revived() {
    let picks: Picks = [[3, 1, 0, 4], [0, 1, 2, 3]];
    let (f, s) = follow(
        picks,
        &[
            "|",
            "|move|p2a: Incineroar|Flare Blitz|p1b: Kingambit",
            "|-damage|p1b: Kingambit|0 fnt",
            "|faint|p1b: Kingambit",
            "|move|p1a: Pawmot|Nuzzle|p2a: Incineroar",
            "|-damage|p2a: Incineroar|90/100",
            "|",
            "|upkeep",
            "|",
            "|switch|p1b: Garchomp|Garchomp, L50|100/100",
            "|turn|2",
            "|",
            "|move|p1a: Pawmot|Revival Blessing|p1a: Pawmot",
            "|",
            "|-heal|p1: Kingambit|50/100|[from] move: Revival Blessing",
            "|move|p2b: Sinistcha|Spore|p1a: Pawmot",
            "|-status|p1a: Pawmot|slp",
            "|",
            "|upkeep",
            "|turn|3",
        ],
    );
    let d = dec(&s, 4);
    assert_eq!((d.kind, d.turn, d.asked), (Kind::MidReplace, 2, [true, false]));
    assert_eq!(label(&s, 4, 0, 0), Label::new(Choice::Switch(1), Why::Revived));
    assert_eq!(label(&s, 3, 0, 0), Label::new(at("Revival Blessing", 0), Why::NoTargetChoice));
    // the turn's moves after the replace still belong to the turn
    assert_eq!(label(&s, 3, 1, 1), Label::new(at("Spore", 1), Why::Shown));
    assert!(s[4].rows.iter().any(|r| matches!(r, Row::Revive { p: (0, 1) })));
    assert!(!f.battle.mon(0, 1).fainted);
}

#[test]
fn a_log_cut_at_a_revival_with_no_one_left_behind_keeps_its_replace() {
    let picks: Picks = [[3, 1, 0, 4], [0, 1, 2, 3]];
    let ko = |who: &'static str| -> [String; 3] {
        [format!("|move|p2a: Incineroar|Flare Blitz|p1b: {}", who), format!("|-damage|p1b: {}|0 fnt", who), format!("|faint|p1b: {}", who)]
    };
    let mut body: Vec<String> = vec!["|".into()];
    body.extend(ko("Kingambit"));
    body.extend(["|", "|upkeep", "|", "|switch|p1b: Garchomp|Garchomp, L50|100/100", "|turn|2", "|"].map(String::from));
    body.extend(ko("Garchomp"));
    body.extend(["|", "|upkeep", "|", "|switch|p1b: Dondozo|Dondozo, L50|100/100", "|turn|3", "|"].map(String::from));
    body.extend(ko("Dondozo"));
    body.extend(["|", "|upkeep", "|turn|4", "|", "|move|p1a: Pawmot|Revival Blessing|p1a: Pawmot", "|"].map(String::from));
    let body: Vec<&str> = body.iter().map(String::as_str).collect();
    let (_, s) = follow(picks, &body);
    let d = s.iter().rev().find_map(|x| x.decision.as_ref()).unwrap();
    assert_eq!((d.kind, d.turn, d.asked), (Kind::MidReplace, 4, [true, false]));
}

#[test]
fn a_revived_member_switched_back_into_its_empty_position_is_no_choice() {
    // p1: Pawmot and Kingambit lead, Garchomp and Dondozo behind
    let picks: Picks = [[3, 1, 0, 4], [0, 1, 2, 3]];
    let ko = |who: &'static str| -> [String; 3] {
        [format!("|move|p2a: Incineroar|Flare Blitz|p1b: {}", who), format!("|-damage|p1b: {}|0 fnt", who), format!("|faint|p1b: {}", who)]
    };
    let mut body: Vec<String> = vec!["|".into()];
    body.extend(ko("Kingambit"));
    body.extend(["|", "|upkeep", "|", "|switch|p1b: Garchomp|Garchomp, L50|100/100", "|turn|2", "|"].map(String::from));
    body.extend(ko("Garchomp"));
    body.extend(["|", "|upkeep", "|", "|switch|p1b: Dondozo|Dondozo, L50|100/100", "|turn|3", "|"].map(String::from));
    body.extend(ko("Dondozo"));
    // no one is left to send: Dondozo stays fallen at p1b
    body.extend(["|", "|upkeep", "|turn|4", "|"].map(String::from));
    body.extend(
        [
            "|move|p1a: Pawmot|Revival Blessing|p1a: Pawmot",
            "|",
            "|-heal|p1: Dondozo|50/100|[from] move: Revival Blessing",
            "|switch|p1b: Dondozo|Dondozo, L50|50/100",
            "|move|p2b: Sinistcha|Spore|p1a: Pawmot",
            "|-status|p1a: Pawmot|slp",
            "|",
            "|upkeep",
            "|turn|5",
        ]
        .map(String::from),
    );
    let body: Vec<&str> = body.iter().map(String::as_str).collect();
    let (f, s) = follow(picks, &body);
    let k = s.iter().position(|x| x.decision.as_ref().map_or(false, |d| d.kind == Kind::MidReplace)).expect("the revival's replace");
    let d = dec(&s, k);
    assert_eq!((d.turn, d.asked), (4, [true, false]));
    assert_eq!(label(&s, k, 0, 0), Label::new(Choice::Switch(4), Why::Revived));
    // the switch back is the revival's, not a choice made at p1b
    assert_eq!(label(&s, k, 0, 1), PASS);
    assert_eq!(f.battle.sides[0].at[1], Some(4));
    assert!(!f.battle.mon(0, 4).fainted);
}

#[test]
fn a_healing_wish_heal_line_cures_the_status() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p2a: Incineroar|Toxic|p1b: Kingambit",
            "|-status|p1b: Kingambit|tox",
            "|",
            "|upkeep",
            "|turn|2",
            "|",
            "|switch|p1b: Dondozo|Dondozo, L50|100/100",
            "|move|p1a: Garchomp|Healing Wish|p1a: Garchomp",
            "|faint|p1a: Garchomp",
            "|",
            "|upkeep",
            "|",
            "|switch|p1a: Kingambit|Kingambit, L50|100/100 tox",
            "|-heal|p1a: Kingambit|100/100|[from] move: Healing Wish",
            "|turn|3",
        ],
    );
    assert_eq!(f.battle.mon(0, 1).status, Status::None);
}

#[test]
fn parting_shot_that_drops_no_stat_sends_no_one_out() {
    let game = |drop: &[&'static str]| {
        let mut body = vec!["|", "|move|p1a: Garchomp|Parting Shot|p2a: Incineroar"];
        body.extend_from_slice(drop);
        body.extend_from_slice(&[
            "|move|p2a: Incineroar|Flare Blitz|p1b: Kingambit",
            "|-damage|p1b: Kingambit|0 fnt",
            "|faint|p1b: Kingambit",
            "|",
            "|upkeep",
            "|",
            "|switch|p1b: Dondozo|Dondozo, L50|100/100",
            "|turn|2",
        ]);
        let (_, s) = follow(PICKS, &body);
        let k = s.iter().position(|x| x.decision.as_ref().map_or(false, |d| d.kind == Kind::EndReplace)).expect("the replace");
        s[k].record.as_ref().expect("its record").t.leaving.clone()
    };
    // Clear Body keeps both drops off; both stats at their limit drop nothing either
    assert!(game(&["|-fail|p2a: Incineroar|unboost|[from] ability: Clear Body|[of] p2a: Incineroar"]).is_empty());
    assert!(game(&["|-unboost|p2a: Incineroar|atk|0", "|-unboost|p2a: Incineroar|spa|0"]).is_empty());
    // Mirror Armor sends the drops back: the user still leaves
    let back = game(&["|-ability|p2a: Incineroar|Mirror Armor", "|-unboost|p1a: Garchomp|atk|1", "|-unboost|p1a: Garchomp|spa|1"]);
    assert_eq!(back, vec![((0, 0), mv("Parting Shot"))]);
}

#[test]
fn a_pivot_replace_after_a_revival_flags_only_the_pivot_user() {
    let picks: Picks = [[3, 1, 0, 4], [0, 1, 2, 3]];
    let (_, s) = follow(
        picks,
        &[
            "|",
            "|move|p2a: Incineroar|Flare Blitz|p1b: Kingambit",
            "|-damage|p1b: Kingambit|0 fnt",
            "|faint|p1b: Kingambit",
            "|",
            "|upkeep",
            "|",
            "|switch|p1b: Garchomp|Garchomp, L50|100/100",
            "|turn|2",
            "|",
            "|move|p1a: Pawmot|Revival Blessing|p1a: Pawmot",
            "|",
            "|-heal|p1: Kingambit|50/100|[from] move: Revival Blessing",
            "|move|p1b: Garchomp|U-turn|p2a: Incineroar",
            "|-damage|p2a: Incineroar|70/100",
            "|",
            "|switch|p1b: Kingambit|Kingambit, L50|50/100|[from] U-turn",
            "|",
            "|upkeep",
            "|turn|3",
        ],
    );
    assert_eq!(dec(&s, 5).kind, Kind::MidReplace);
    let rec = s[5].record.as_ref().expect("the pivot replace record");
    assert_eq!(rec.t.leaving, vec![((0, 0), mv("U-turn"))]);
}

#[test]
fn a_pivot_replace_after_a_silent_way_out_line() {
    let (_, s) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|U-turn|p2a: Incineroar",
            "|-damage|p2a: Incineroar|80/100",
            "|",
            "|-heal|p1a: Garchomp|100/100|[from] ability: Regenerator|[silent]",
            "|switch|p1a: Dondozo|Dondozo, L50|100/100|[from] U-turn",
            "|move|p2a: Incineroar|Knock Off|p1a: Dondozo",
            "|-damage|p1a: Dondozo|90/100",
            "|",
            "|upkeep",
            "|turn|2",
        ],
    );
    let d = dec(&s, 2);
    assert_eq!((d.kind, d.asked), (Kind::MidReplace, [true, false]));
    assert_eq!(label(&s, 2, 0, 0), Label::new(Choice::Switch(4), Why::Shown));
    assert_eq!(label(&s, 1, 1, 0), Label::new(at("Knock Off", 1), Why::Shown));
    // a pivot's Withdraw names its move
    assert!(s[2].rows.iter().any(|r| matches!(r, Row::Withdraw { p: (0, 0), pivot: Some(_) })));
}

#[test]
fn a_drag_is_seen_and_no_ones_choice() {
    let (_, s) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Dragon Tail|p2a: Incineroar",
            "|-damage|p2a: Incineroar|80/100",
            "|drag|p2a: Dragonite|Dragonite, L50|100/100",
            "|",
            "|upkeep",
            "|turn|2",
        ],
    );
    assert!(s[1].rows.iter().any(|r| matches!(r, Row::Enter { p: (1, 2), forced: true })));
    assert_eq!(label(&s, 1, 1, 0), Label::new(Choice::AnyMove { mega: Some(false) }, Why::NotActed));
}

#[test]
fn encore_before_acting_and_its_move_from_the_record() {
    let (_, s) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Dragon Claw|p2a: Incineroar",
            "|-damage|p2a: Incineroar|80/100",
            "|",
            "|upkeep",
            "|turn|2",
            "|",
            "|move|p2a: Incineroar|Encore|p1a: Garchomp",
            "|-start|p1a: Garchomp|Encore",
            "|move|p1a: Garchomp|Dragon Claw|p2a: Incineroar",
            "|-damage|p2a: Incineroar|60/100",
            "|",
            "|upkeep",
            "|turn|3",
        ],
    );
    assert_eq!(label(&s, 2, 0, 0), Label::new(Choice::AnyMove { mega: Some(false) }, Why::Encored));
    assert_eq!(s[2].encore_filled, 1);
    let dc = mv("Dragon Claw");
    assert!(s[2].rows.iter().any(|r| matches!(*r, Row::Volatile { p: (0, 0), c, detail: Detail::Move(m), .. } if c == conds::ENCORE && m == dc)));
}

#[test]
fn moves_whose_line_does_not_name_the_aim() {
    let (_, s) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Dragon Darts|p2a: Incineroar",
            "|-damage|p2a: Incineroar|80/100",
            "|move|p1b: Kingambit|Expanding Force|p2a: Incineroar|[spread] p2a,p2b",
            "|-damage|p2a: Incineroar|70/100",
            "|-damage|p2b: Sinistcha|90/100",
            "|move|p2a: Incineroar|Curse|p1a: Garchomp",
            "|-start|p1a: Garchomp|Curse|[of] p2a: Incineroar",
            "|move|p2b: Sinistcha|Curse|p2b: Sinistcha",
            "|",
            "|upkeep",
            "|turn|2",
        ],
    );
    assert_eq!(label(&s, 1, 0, 0), Label::new(any_at("Dragon Darts"), Why::SmartTarget));
    assert_eq!(label(&s, 1, 0, 1), Label::new(any_at("Expanding Force"), Why::Spread));
    assert_eq!(label(&s, 1, 1, 0), Label::new(any_at("Curse"), Why::CurseAtAlly));
    assert_eq!(label(&s, 1, 1, 1), Label::new(at("Curse", 0), Why::NoTargetChoice));
}

#[test]
fn a_cant_line_names_the_move_or_another_pokemons() {
    let (_, s) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Sucker Punch||[still]",
            "|cant|p2a: Incineroar|ability: Armor Tail|Sucker Punch|[of] p1a: Garchomp",
            "|cant|p1b: Kingambit|move: Taunt|Swords Dance",
            "|move|p2a: Incineroar|Knock Off|p1b: Kingambit",
            "|-damage|p1b: Kingambit|80/100",
            "|cant|p2b: Sinistcha|par",
            "|",
            "|upkeep",
            "|turn|2",
        ],
    );
    assert_eq!(label(&s, 1, 0, 0), Label::new(any_at("Sucker Punch"), Why::NoTarget));
    assert_eq!(label(&s, 1, 0, 1), Label::new(at("Swords Dance", 0), Why::CantNamesMove));
    assert_eq!(label(&s, 1, 1, 0), Label::new(at("Knock Off", 2), Why::Shown));
    assert_eq!(label(&s, 1, 1, 1), Label::new(Choice::AnyMove { mega: Some(false) }, Why::NotActed));
}

#[test]
fn a_blocking_abilitys_cant_line_names_its_holder_with_or_without_of() {
    for of in ["", "|[of] p1a: Garchomp"] {
        let block = format!("|cant|p2a: Incineroar|ability: Armor Tail|Sucker Punch{}", of);
        let (_, s) = follow(
            PICKS,
            &[
                "|",
                "|move|p1a: Garchomp|Sucker Punch||[still]",
                &block,
                "|move|p2a: Incineroar|Knock Off|p1b: Kingambit",
                "|-damage|p1b: Kingambit|80/100",
                "|cant|p2b: Sinistcha|par",
                "|",
                "|upkeep",
                "|turn|2",
            ],
        );
        assert_eq!(label(&s, 1, 0, 0), Label::new(any_at("Sucker Punch"), Why::NoTarget), "{}", of);
        assert_eq!(label(&s, 1, 1, 0), Label::new(at("Knock Off", 2), Why::Shown), "{}", of);
        let rec = s[2].record.as_ref().expect("the turn 2 record");
        assert_eq!(rec.sides[1].mons[0].shown.moves, vec![mv("Knock Off")], "{}", of);
        assert_eq!(rec.sides[0].mons[0].shown.moves, vec![mv("Sucker Punch")], "{}", of);
        // the user's move failed; the holder's own move is its own result
        assert_eq!(rec.sides[0].mons[0].t.last_result, cg_engine::sim::state::MoveResult::False, "{}", of);
        assert_eq!(rec.sides[1].mons[0].t.last_result, cg_engine::sim::state::MoveResult::True, "{}", of);
    }
}

#[test]
fn mega_evolution_seen_marks_the_choice() {
    let (_, s) = follow(
        PICKS,
        &[
            "|",
            "|detailschange|p1a: Garchomp|Garchomp-Mega, L50",
            "|-mega|p1a: Garchomp|Garchomp|Garchompite",
            "|move|p1a: Garchomp|Dragon Claw|p2a: Incineroar",
            "|-damage|p2a: Incineroar|50/100",
            "|",
            "|upkeep",
            "|turn|2",
        ],
    );
    assert_eq!(label(&s, 1, 0, 0), Label::new(Choice::Move { mv: mv("Dragon Claw"), aim: Aim::At(1), mega: true }, Why::Shown));
    assert!(s[1].rows.iter().any(|r| matches!(r, Row::Mega { p: (0, 0), .. })));
}

#[test]
fn the_reader_refuses_illusion_and_ally_switch() {
    let mut f = Follower::new(PICKS);
    let zoroark = parse("|poke|p2|Zoroark-Hisui, L50|").unwrap();
    assert_eq!(f.feed(&zoroark), Err(Stop::Refused(Refusal::Illusion)));
    // after a stop every line is refused the same way
    assert_eq!(f.feed(&parse("|start").unwrap()), Err(Stop::Refused(Refusal::Illusion)));
    let mut f = Follower::new(PICKS);
    for t in head(&PICKS) {
        f.feed(&parse(&t).unwrap()).unwrap();
    }
    f.feed(&parse("|").unwrap()).unwrap();
    let swap = parse("|swap|p1b: Kingambit|0|[from] move: Ally Switch").unwrap();
    assert_eq!(f.feed(&swap), Err(Stop::Refused(Refusal::AllySwitch)));
    let mut f = Follower::new(PICKS);
    for t in head(&PICKS) {
        f.feed(&parse(&t).unwrap()).unwrap();
    }
    let replace = parse("|replace|p2a: Zoroark|Zoroark, L50").unwrap();
    assert_eq!(f.feed(&replace), Err(Stop::Refused(Refusal::Illusion)));
}

#[test]
fn a_spread_move_with_one_target_left_and_no_spread_tag() {
    let (f, s) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Dragon Claw|p2a: Incineroar",
            "|-damage|p2a: Incineroar|0 fnt",
            "|faint|p2a: Incineroar",
            "|move|p1b: Kingambit|Rock Slide|p2b: Sinistcha",
            "|-damage|p2b: Sinistcha|60/100",
            "|",
            "|upkeep",
            "|",
            "|switch|p2a: Dragonite|Dragonite, L50|100/100",
            "|turn|2",
        ],
    );
    // a spread move takes no chosen target, whatever the line names
    assert_eq!(label(&s, 1, 0, 1), Label::new(at("Rock Slide", 0), Why::NoTargetChoice));
    let rs = mv("Rock Slide");
    assert!(s[1].rows.iter().any(|r| matches!(*r, Row::Move { p: (0, 1), mv: m, target: Some((1, 1)), called_by: Fx::None, .. } if m == rs)));
    assert_eq!(f.battle.mon(0, 1).moves, vec![(rs, 1)]);
}

#[test]
fn a_log_cut_after_an_emergency_exit_at_the_residual_keeps_its_replace() {
    let p2 = ["Golisopod", "Sinistcha", "Dragonite", "Talonflame", "Pelipper", "Gengar"];
    let body = [
        "|",
        "|move|p1a: Garchomp|Dragon Claw|p2a: Golisopod",
        "|-damage|p2a: Golisopod|55/100",
        "|",
        "|-damage|p2a: Golisopod|45/100|[from] Sandstorm",
        "|upkeep",
        "|-activate|p2a: Golisopod|ability: Emergency Exit",
        "|",
        "|switch|p2a: Dragonite|Dragonite, L50|100/100",
        "|turn|2",
    ];
    for n in [7, body.len()] {
        let (_, s) = follow_rosters([P1, p2], PICKS, &body[..n]);
        let d = s.iter().filter_map(|x| x.decision.as_ref()).find(|d| d.kind == Kind::EndReplace).expect("the replace");
        assert_eq!((d.turn, d.asked), (1, [false, true]), "{}", n);
    }
}

#[test]
fn eject_button_and_emergency_exit_switch_with_no_tag() {
    let p2 = ["Golisopod", "Sinistcha", "Dragonite", "Talonflame", "Pelipper", "Gengar"];
    let (_, s) = follow_rosters(
        [P1, p2],
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Dragon Claw|p2a: Golisopod",
            "|-damage|p2a: Golisopod|40/100",
            "|-activate|p2a: Golisopod|ability: Emergency Exit",
            "|",
            "|switch|p2a: Dragonite|Dragonite, L50|100/100",
            "|move|p1b: Kingambit|Kowtow Cleave|p2b: Sinistcha",
            "|-damage|p2b: Sinistcha|70/100",
            "|-enditem|p2b: Sinistcha|Eject Button",
            "|",
            "|switch|p2b: Talonflame|Talonflame, L50|100/100",
            "|",
            "|upkeep",
            "|turn|2",
        ],
    );
    let kinds: Vec<Kind> = s.iter().filter_map(|x| x.decision.as_ref()).map(|d| d.kind).collect();
    assert_eq!(kinds, [Kind::Turn, Kind::MidReplace, Kind::MidReplace, Kind::Turn]);
    assert_eq!((dec(&s, 2).asked, dec(&s, 3).asked), ([false, true], [false, true]));
    assert_eq!(label(&s, 2, 1, 0), Label::new(Choice::Switch(2), Why::Shown));
    assert_eq!(label(&s, 3, 1, 1), Label::new(Choice::Switch(3), Why::Shown));
    // both left before acting; the moves after a replace still belong to the turn
    assert_eq!(label(&s, 1, 1, 0), Label::new(Choice::AnyMove { mega: Some(false) }, Why::NotActed));
    assert_eq!(label(&s, 1, 1, 1), Label::new(Choice::AnyMove { mega: Some(false) }, Why::NotActed));
    assert_eq!(label(&s, 1, 0, 1), Label::new(at("Kowtow Cleave", 2), Why::Shown));
    // an item's or ability's switch has no Withdraw row, as in the engine's rows
    for (k, inn) in [(2, (1, 2)), (3, (1, 3))] {
        let r = &s[k].rows;
        assert!(!r.iter().any(|x| matches!(x, Row::Withdraw { .. })));
        assert!(r.iter().any(|x| matches!(x, Row::Enter { p, forced: false } if *p == inn)));
    }
}

#[test]
fn a_mid_turn_replace_can_ask_both_sides() {
    let (_, s) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|U-turn|p2b: Sinistcha",
            "|-damage|p2b: Sinistcha|50/100",
            "|-enditem|p2b: Sinistcha|Eject Button",
            "|",
            "|switch|p1a: Dondozo|Dondozo, L50|100/100|[from] U-turn",
            "|switch|p2b: Dragonite|Dragonite, L50|100/100",
            "|move|p2a: Incineroar|Knock Off|p1a: Dondozo",
            "|-damage|p1a: Dondozo|90/100",
            "|",
            "|upkeep",
            "|turn|2",
        ],
    );
    let d = dec(&s, 2);
    assert_eq!((d.kind, d.asked), (Kind::MidReplace, [true, true]));
    assert_eq!(label(&s, 2, 0, 0), Label::new(Choice::Switch(4), Why::Shown));
    assert_eq!(label(&s, 2, 1, 1), Label::new(Choice::Switch(2), Why::Shown));
    assert_eq!(label(&s, 1, 0, 0), Label::new(at("U-turn", 2), Why::Shown));
    assert_eq!(label(&s, 1, 1, 0), Label::new(at("Knock Off", 1), Why::Shown));
}

#[test]
fn mega_evolution_with_the_move_not_seen() {
    let (_, s) = follow(
        PICKS,
        &[
            "|",
            "|detailschange|p1a: Garchomp|Garchomp-Mega, L50",
            "|-mega|p1a: Garchomp|Garchomp|Garchompite",
            "|move|p2a: Incineroar|Fake Out|p1a: Garchomp",
            "|-damage|p1a: Garchomp|90/100",
            "|cant|p1a: Garchomp|flinch",
            "|",
            "|upkeep",
            "|turn|2",
        ],
    );
    // any move, with Mega Evolution, and no switch
    assert_eq!(label(&s, 1, 0, 0), Label::new(Choice::AnyMove { mega: Some(true) }, Why::NotActed));
    assert!(s[1].rows.iter().any(|r| matches!(r, Row::Mega { p: (0, 0), .. })));
}

#[test]
fn a_charging_move_fired_at_once_and_its_second_turn() {
    let (_, s) = follow(
        PICKS,
        &[
            "|",
            // in sun the target shows only on the ignored animation line
            "|move|p1a: Garchomp|Solar Beam||[still]",
            "|-prepare|p1a: Garchomp|Solar Beam",
            "|-anim|p1a: Garchomp|Solar Beam|p2a: Incineroar",
            "|-damage|p2a: Incineroar|60/100",
            // the first turn's line, then the move at once with its target: the target is the choice's
            "|move|p1b: Kingambit|Solar Beam||[still]",
            "|-prepare|p1b: Kingambit|Solar Beam",
            "|move|p1b: Kingambit|Solar Beam|p2b: Sinistcha",
            "|-damage|p2b: Sinistcha|60/100",
            "|",
            "|upkeep",
            "|turn|2",
            "|",
            "|move|p1a: Garchomp|Solar Beam||[still]",
            "|-prepare|p1a: Garchomp|Solar Beam",
            "|",
            "|upkeep",
            "|turn|3",
            "|",
            "|move|p1a: Garchomp|Solar Beam|p2a: Incineroar|[from]lockedmove",
            "|-damage|p2a: Incineroar|20/100",
            "|",
            "|upkeep",
            "|turn|4",
        ],
    );
    assert_eq!(label(&s, 1, 0, 0), Label::new(any_at("Solar Beam"), Why::NoTarget));
    assert_eq!(label(&s, 1, 0, 1), Label::new(at("Solar Beam", 2), Why::Shown));
    assert_eq!(label(&s, 2, 0, 0), Label::new(any_at("Solar Beam"), Why::NoTarget));
    // the second turn is locked: the State fixes it
    assert_eq!(label(&s, 3, 0, 0), Label::new(Choice::Any, Why::Locked));
}

#[test]
fn round_follow_up_is_its_own_choice_and_instruct_is_not() {
    let (_, s) = follow(
        PICKS,
        &[
            "|",
            "|move|p2a: Incineroar|Knock Off|p1a: Garchomp",
            "|-damage|p1a: Garchomp|80/100",
            "|move|p1b: Kingambit|Round|p2a: Incineroar",
            "|-damage|p2a: Incineroar|80/100",
            // an ally's Round moved this one up
            "|move|p1a: Garchomp|Round|p2b: Sinistcha|[from] move: Round",
            "|-damage|p2b: Sinistcha|80/100",
            "|move|p2b: Sinistcha|Instruct|p2a: Incineroar",
            "|-singleturn|p2a: Incineroar|move: Instruct|[of] p2b: Sinistcha",
            "|move|p2a: Incineroar|Knock Off|p1b: Kingambit",
            "|-damage|p1b: Kingambit|80/100",
            "|",
            "|upkeep",
            "|turn|2",
            "|",
            "|move|p2b: Sinistcha|Instruct|p2a: Incineroar",
            "|-singleturn|p2a: Incineroar|move: Instruct|[of] p2b: Sinistcha",
            "|move|p2a: Incineroar|Knock Off|p1a: Garchomp",
            "|-damage|p1a: Garchomp|60/100",
            "|move|p2a: Incineroar|Fake Out|p1b: Kingambit",
            "|-damage|p1b: Kingambit|70/100",
            "|",
            "|upkeep",
            "|turn|3",
        ],
    );
    assert_eq!(label(&s, 1, 0, 0), Label::new(at("Round", 2), Why::Shown));
    assert_eq!(label(&s, 1, 0, 1), Label::new(at("Round", 1), Why::Shown));
    assert_eq!(label(&s, 1, 1, 1), Label::new(at("Instruct", -1), Why::Shown));
    // the instructed move is not a choice: its own came first
    assert_eq!(label(&s, 1, 1, 0), Label::new(at("Knock Off", 1), Why::Shown));
    // instructed before it acted: its choice is the move after
    assert_eq!(label(&s, 2, 1, 0), Label::new(at("Fake Out", 2), Why::Shown));
    // Round's follow-up is the user's own move; nothing else here was called
    let own: Vec<bool> = s[1].rows.iter().filter_map(|r| match r {
        Row::Move { called_by, .. } => Some(*called_by == Fx::None),
        _ => None,
    }).collect();
    assert_eq!(own, [true; 5]);
}

#[test]
fn a_hit_a_line_showed_took_nothing_is_a_hit_of_zero_and_an_unmoved_one_took_some() {
    let p2 = ["Incineroar", "Mimikyu", "Dragonite", "Talonflame", "Pelipper", "Gengar"];
    let (f, _) = follow_rosters(
        [P1, p2],
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Dragon Claw|p2b: Mimikyu",
            "|-activate|p2b: Mimikyu|ability: Disguise",
            "|-damage|p2b: Mimikyu|100/100",
            "|move|p1b: Kingambit|Kowtow Cleave|p2a: Incineroar",
            "|-damage|p2a: Incineroar|100/100",
            "|",
            "|upkeep",
            "|turn|2",
        ],
    );
    let t = |r: usize| &f.battle.mon(1, r).t;
    assert_eq!(t(1).attacked.last().map(|h| h.damage), Some(track::Dealt::default()));
    assert_eq!(t(1).hurt, None);
    let unmoved = track::Dealt { of: (1, 0), before: 100, before_color: None, after: 100, after_color: None, max: 100 };
    assert_eq!(t(0).attacked.last().map(|h| h.damage), Some(unmoved));
    assert_eq!(f.battle.mon(0, 1).t.last_damage, unmoved);
}

#[test]
fn a_hidden_location_takes_the_first_foe_in_the_logs_frame() {
    let fill = |mirror: [bool; 2]| {
        let mut f = Follower::new(PICKS);
        f.set_mirror(mirror);
        let body = ["|", "|move|p1a: Garchomp|Solar Beam||[still]", "|-prepare|p1a: Garchomp|Solar Beam", "|", "|upkeep", "|turn|2"];
        for t in head(&PICKS).iter().map(String::as_str).chain(body) {
            f.feed(&parse(t).unwrap()).unwrap();
        }
        f.finish().unwrap();
        f.battle.mon(0, 0).t.tloc_fill
    };
    assert_eq!(fill([false, false]), 1);
    // the foes read with a and b exchanged: the log's first foe stands at b
    assert_eq!(fill([false, true]), 2);
    assert_eq!(fill([true, false]), 1);
}

#[test]
fn a_spread_move_with_one_foe_immune_still_hits_the_other() {
    let p2 = ["Incineroar", "Gengar", "Dragonite", "Talonflame", "Pelipper", "Mimikyu"];
    let (f, _) = follow_rosters(
        [P1, p2],
        PICKS,
        &["|", "|move|p1a: Garchomp|Expanding Force|p2a: Incineroar|[spread] p2a", "|-immune|p2b: Gengar", "|-damage|p2a: Incineroar|50/100", "|", "|upkeep", "|turn|2"],
    );
    assert_eq!(f.battle.mon(1, 0).t.attacked.len(), 1);
    assert!(f.battle.mon(1, 1).t.attacked.is_empty());
}

#[test]
fn a_spread_status_move_did_not_hit_a_target_named_only_by_its_next_actions_start() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p2a: Incineroar|Confuse Ray|p1a: Garchomp",
            "|-start|p1a: Garchomp|confusion",
            "|",
            "|upkeep",
            "|turn|2",
            "|",
            "|move|p2a: Incineroar|Teeter Dance|p1a: Garchomp",
            "|-start|p1b: Kingambit|confusion",
            "|-start|p2b: Sinistcha|confusion",
            "|-end|p1a: Garchomp|confusion",
            "|move|p1a: Garchomp|Dragon Claw|p2a: Incineroar",
            "|-damage|p2a: Incineroar|80/100",
            "|",
            "|upkeep",
            "|turn|3",
        ],
    );
    // the confused Garchomp took nothing from Teeter Dance: only Confuse Ray's entry
    assert_eq!(f.battle.mon(0, 0).t.attacked.len(), 1);
    assert_eq!(f.battle.mon(0, 1).t.attacked.len(), 1);
}

#[test]
fn a_move_on_the_user_and_its_ally_lands_on_the_user_with_the_ally_immune() {
    use cg_engine::sim::state::MoveResult;
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Howl|p1a: Garchomp",
            "|-immune|p1b: Kingambit|[from] ability: Soundproof",
            "|-boost|p1a: Garchomp|atk|1",
            "|",
            "|upkeep",
            "|turn|2",
        ],
    );
    assert_eq!(f.battle.mon(0, 0).t.last_result, MoveResult::True);
}

#[test]
fn an_instructed_status_move_failing_at_its_shown_location_is_no_substitutes_block() {
    use cg_engine::sim::state::MoveResult;
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p1b: Kingambit|Substitute|p1b: Kingambit",
            "|-start|p1b: Kingambit|Substitute",
            "|-damage|p1b: Kingambit|75/100",
            "|move|p2b: Sinistcha|Trick-or-Treat|p1a: Garchomp",
            "|-start|p1a: Garchomp|typeadd|Ghost|[from] move: Trick-or-Treat",
            "|move|p2a: Incineroar|Instruct|p2b: Sinistcha",
            "|-singleturn|p2b: Sinistcha|move: Instruct|[of] p2a: Incineroar",
            "|move|p2b: Sinistcha|Trick-or-Treat||[still]",
            "|-fail|p2b: Sinistcha",
            "|",
            "|upkeep",
            "|turn|2",
        ],
    );
    assert_eq!(f.battle.mon(1, 1).t.last_result, MoveResult::False);
}

#[test]
fn rest_kept_off_its_user_and_lock_on_under_its_own_lock_fail() {
    use cg_engine::sim::state::MoveResult;
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p2a: Incineroar|Substitute|p2a: Incineroar",
            "|-start|p2a: Incineroar|Substitute",
            "|-damage|p2a: Incineroar|75/100",
            "|move|p1a: Garchomp|Lock-On|p2b: Sinistcha",
            "|-activate|p1a: Garchomp|move: Lock-On|[of] p2b: Sinistcha",
            "|",
            "|upkeep",
            "|turn|2",
            "|",
            "|move|p1a: Garchomp|Lock-On||[still]",
            "|-fail|p1a: Garchomp",
            "|move|p1b: Kingambit|Rest|p1b: Kingambit",
            "|-block|p1b: Kingambit|ability: Sweet Veil|[of] p1b: Kingambit",
            "|",
            "|upkeep",
            "|turn|3",
        ],
    );
    assert_eq!(f.battle.mon(0, 0).t.last_result, MoveResult::False);
    assert_eq!(f.battle.mon(0, 1).t.last_result, MoveResult::False);
}

#[test]
fn an_instructed_use_under_its_users_lock_pays_no_pp() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Outrage|p2a: Incineroar",
            "|-damage|p2a: Incineroar|70/100",
            "|move|p1b: Kingambit|Instruct|p1a: Garchomp",
            "|-singleturn|p1a: Garchomp|move: Instruct|[of] p1b: Kingambit",
            "|move|p1a: Garchomp|Outrage|p2a: Incineroar|[from] lockedmove",
            "|-damage|p2a: Incineroar|40/100",
            "|",
            "|upkeep",
            "|turn|2",
        ],
    );
    let paid: u32 = f.battle.mon(0, 0).t.charges.iter().filter(|c| c.mv == mv("Outrage")).map(|c| c.base as u32).sum();
    assert_eq!(paid, 1);
}

#[test]
fn a_foreseen_hit_leaves_the_after_hit_wait_only_on_a_target_it_knocked_out() {
    let body = |end: &'static str| {
        let mut v = vec![
            "|",
            "|move|p2a: Incineroar|Future Sight|p1a: Garchomp",
            "|-start|p2a: Incineroar|move: Future Sight",
            "|",
            "|upkeep",
            "|turn|2",
            "|",
            "|move|p2a: Incineroar|Protect|p2a: Incineroar",
            "|-singleturn|p2a: Incineroar|Protect",
            "|",
            "|upkeep",
            "|turn|3",
            "|",
            "|-end|p1a: Garchomp|move: Future Sight",
            end,
        ];
        if end.ends_with("fnt") {
            v.extend(["|faint|p1a: Garchomp", "|upkeep"]);
        } else {
            v.extend(["|upkeep", "|turn|4"]);
        }
        v
    };
    let (f, _) = follow(PICKS, &body("|-damage|p1a: Garchomp|0 fnt"));
    assert!(f.battle.mon(0, 0).t.pend.is_some());
    let (f, _) = follow(PICKS, &body("|-damage|p1a: Garchomp|40/100"));
    assert!(f.battle.mon(0, 0).t.pend.is_none());
}

#[test]
fn wide_guard_failing_with_no_one_left_to_act_keeps_the_stall_count() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Wide Guard|p1a: Garchomp",
            "|-singleturn|p1a: Garchomp|Wide Guard",
            "|move|p1b: Kingambit|Instruct|p1a: Garchomp",
            "|-singleturn|p1a: Garchomp|move: Instruct|[of] p1b: Kingambit",
            "|move|p1a: Garchomp|Wide Guard||[still]",
            "|-fail|p1a: Garchomp",
            "|",
            "|upkeep",
            "|turn|2",
        ],
    );
    assert!(f.battle.mon(0, 0).volatiles.iter().any(|v| v.c == conds::STALL));
}

#[test]
fn cud_chew_eating_a_flung_berry_again_keeps_the_held_item() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Dragon Claw|p2a: Incineroar",
            "|-damage|p2a: Incineroar|80/100",
            "|",
            "|-ability|p2a: Incineroar|Cud Chew",
            "|-enditem|p2a: Incineroar|Chople Berry|[eat]",
            "|upkeep",
            "|turn|2",
        ],
    );
    let m = f.battle.mon(1, 0);
    assert_eq!(m.item, ItemState::Unknown);
    assert_eq!(m.t.last_item, None);
    assert!(!m.t.used_item);
    assert!(m.t.ate_berry);
}

#[test]
fn a_move_used_asleep_keeps_the_location_its_line_names() {
    let (f, s) = follow(PICKS, &["|", "|move|p2b: Sinistcha|Rest|p2b: Sinistcha", "|-status|p2b: Sinistcha|slp|[from] move: Rest", "|", "|upkeep", "|turn|2", "|", "|cant|p2b: Sinistcha|slp", "|move|p2b: Sinistcha|Snore|p1b: Kingambit", "|-damage|p1b: Kingambit|90/100", "|", "|upkeep", "|turn|3"]);
    assert_eq!(label(&s, 2, 1, 1).why, Why::NotActed);
    assert_eq!(f.battle.mon(1, 1).t.tloc, Some(2));
}

#[test]
fn a_stolen_item_is_gone_from_the_pokemon_named_in_of() {
    let (f, _) = follow(PICKS, &["|", "|move|p1a: Garchomp|Covet|p2a: Incineroar", "|-damage|p2a: Incineroar|80/100", "|-item|p1a: Garchomp|Sitrus Berry|[from] move: Covet|[of] p2a: Incineroar", "|", "|upkeep", "|turn|2"]);
    assert!(matches!(f.battle.mon(1, 0).item, ItemState::Gone(_)));
    assert!(matches!(f.battle.mon(0, 0).item, ItemState::Held(_)));
}

#[test]
fn an_item_swapped_in_and_used_at_once_stays_gone() {
    let (f, _) = follow(
        PICKS,
        &["|", "|move|p1a: Garchomp|Trick|p2a: Incineroar", "|-activate|p1a: Garchomp|move: Trick|[of] p2a: Incineroar", "|-enditem|p2a: Incineroar|White Herb", "|-item|p2a: Incineroar|White Herb|[from] move: Trick", "|-item|p1a: Garchomp|Choice Scarf|[from] move: Trick", "|", "|upkeep", "|turn|2"],
    );
    assert!(matches!(f.battle.mon(1, 0).item, ItemState::Gone(_)));
    assert!(matches!(f.battle.mon(0, 0).item, ItemState::Held(_)));
}

#[test]
fn a_trap_links_its_trapper_and_ends_when_the_trapper_leaves() {
    let (f, _) = follow(
        PICKS,
        &["|", "|move|p1a: Garchomp|Block|p2a: Incineroar", "|-activate|p2a: Incineroar|trapped", "|", "|upkeep", "|turn|2"],
    );
    let has = |s: usize, r: usize, c: Cond| f.battle.mon(s, r).volatiles.iter().any(|v| v.c == c);
    assert!(has(1, 0, conds::TRAPPED) && has(0, 0, conds::TRAPPER));
    let (f, _) = follow(
        PICKS,
        &["|", "|move|p1a: Garchomp|Block|p2a: Incineroar", "|-activate|p2a: Incineroar|trapped", "|", "|upkeep", "|turn|2", "|", "|switch|p1a: Dondozo|Dondozo, L50|100/100", "|", "|upkeep", "|turn|3"],
    );
    assert!(!f.battle.mon(1, 0).volatiles.iter().any(|v| v.c == conds::TRAPPED));
}

#[test]
fn lock_on_minimize_and_a_silent_guard_keep_their_states() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Lock-On|p2a: Incineroar",
            "|-activate|p1a: Garchomp|move: Lock-On|[of] p2a: Incineroar",
            "|move|p2b: Sinistcha|Minimize|p2b: Sinistcha",
            "|-boost|p2b: Sinistcha|evasion|2",
            "|move|p1b: Kingambit|Wide Guard|p1b: Kingambit",
            "|-singleturn|p1b: Kingambit|Wide Guard",
            "|move|p2a: Incineroar|Wide Guard|p2a: Incineroar",
            "|-singleturn|p2a: Incineroar|Wide Guard",
            "|",
            "|upkeep",
            "|turn|2",
        ],
    );
    let has = |s: usize, r: usize, c: Cond| f.battle.mon(s, r).volatiles.iter().any(|v| v.c == c);
    assert!(has(0, 0, conds::LOCKON) && has(1, 1, conds::MINIMIZE));
    // a second guard on a side that has one shows no line and still counts for its user
    let (f, _) = follow(
        PICKS,
        &["|", "|move|p1a: Garchomp|Wide Guard|p1a: Garchomp", "|-singleturn|p1a: Garchomp|Wide Guard", "|move|p1b: Kingambit|Wide Guard|p1b: Kingambit", "|move|p2a: Incineroar|Fake Out|p1a: Garchomp", "|"],
    );
    assert!(f.battle.mon(0, 1).volatiles.iter().any(|v| v.c == conds::STALL));
}

#[test]
fn a_flinch_stays_to_the_turns_end_and_fake_out_marks_a_sure_one() {
    let (f, _) = follow(
        PICKS,
        &["|", "|move|p2a: Incineroar|Fake Out|p1a: Garchomp", "|-damage|p1a: Garchomp|90/100", "|cant|p1a: Garchomp|flinch", "|move|p2b: Sinistcha|Fake Out|p1b: Kingambit", "|-damage|p1b: Kingambit|90/100", "|"],
    );
    let v = f.battle.mon(0, 0).volatiles.iter().find(|v| v.c == conds::FLINCH).copied().expect("flinch");
    assert_eq!(v.source, Some((1, 0)));
    assert_eq!(f.battle.mon(0, 1).t.sure_flinch.map(|x| x.0), Some((1, 1)));
}

#[test]
fn a_tatsugiris_partner_keeps_its_state_when_the_tatsugiri_faints() {
    let picks: Picks = [[4, 5, 0, 1], [0, 1, 2, 3]];
    let (f, _) = follow(
        picks,
        &["|", "|-activate|p1b: Tatsugiri|ability: Commander|[of] p1a: Dondozo", "|", "|-damage|p1b: Tatsugiri|0 fnt|[from] psn", "|faint|p1b: Tatsugiri", "|upkeep"],
    );
    assert!(f.battle.mon(0, 4).volatiles.iter().any(|v| v.c == conds::COMMANDED));
}

#[test]
fn magic_room_starts_no_choice_lock() {
    let (f, _) = follow(
        PICKS,
        &["|", "|move|p1a: Garchomp|Magic Room|p1a: Garchomp", "|-fieldstart|move: Magic Room|[of] p1a: Garchomp", "|move|p2a: Incineroar|Taunt|p1b: Kingambit", "|-start|p1b: Kingambit|move: Taunt", "|", "|upkeep", "|turn|2"],
    );
    assert!(!f.battle.mon(1, 0).volatiles.iter().any(|v| v.c == conds::CHOICELOCK));
    assert!(f.battle.mon(0, 0).volatiles.iter().any(|v| v.c == conds::CHOICELOCK));
}

#[test]
fn a_charge_keeps_the_pokemon_that_stood_at_its_location() {
    let (f, _) = follow(PICKS, &["|", "|move|p1a: Garchomp|Fly||[still]", "|-prepare|p1a: Garchomp|Fly", "|"]);
    let v = f.battle.mon(0, 0).volatiles.iter().find(|v| v.c == conds::TWOTURNMOVE).copied().expect("charging");
    assert_eq!(v.stood[1], [Some(0), Some(1)]);
}

#[test]
fn a_pokemon_revived_where_it_fainted_stands_there_not_active() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Earthquake|p2a: Incineroar|[spread] p2a,p2b",
            "|-damage|p2a: Incineroar|0 fnt",
            "|-damage|p2b: Sinistcha|50/100",
            "|faint|p2a: Incineroar",
            "|move|p2b: Sinistcha|Revival Blessing|p2b: Sinistcha",
            "|",
            "|-heal|p2: Incineroar|50/100|[from] move: Revival Blessing",
        ],
    );
    assert!(f.battle.mon(1, 0).t.inactive);
    assert!(!f.battle.mon(1, 0).fainted);
}

fn vol(f: &Follower, side: usize, r: usize, c: Cond) -> Option<VolRecord> {
    f.battle.mon(side, r).volatiles.iter().find(|v| v.c == c).copied()
}

#[test]
fn a_choice_lock_on_transform_ends_at_the_next_turn_start() {
    let body = ["|", "|move|p1a: Garchomp|Transform|p2a: Incineroar", "|-transform|p1a: Garchomp|p2a: Incineroar", "|", "|upkeep"];
    let (f, _) = follow(PICKS, &body);
    assert_eq!(vol(&f, 0, 0, conds::CHOICELOCK).map(|v| v.mv), Some(moves::TRANSFORM));
    // the copied moves hold no Transform: the turn start ends the lock
    let (f, _) = follow(PICKS, &[&body[..], &["|turn|2"]].concat());
    assert_eq!(vol(&f, 0, 0, conds::CHOICELOCK), None);
    // a lock on a move of its own stays
    let (f, _) = follow(PICKS, &["|", "|move|p1a: Garchomp|Earthquake|p1a: Garchomp|[spread] p2a,p2b", "|", "|upkeep", "|turn|2"]);
    assert_eq!(vol(&f, 0, 0, conds::CHOICELOCK).map(|v| v.mv), Some(mv("Earthquake")));
}

#[test]
fn a_choice_lock_given_away_stays_marked_with_the_item_it_had() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p1b: Kingambit|Trick|p2a: Incineroar",
            "|-activate|p1b: Kingambit|move: Trick|[of] p2a: Incineroar",
            "|-item|p2a: Incineroar|Choice Scarf|[from] move: Trick",
            "|-enditem|p1b: Kingambit|Choice Scarf|[silent]|[from] move: Trick",
        ],
    );
    assert_eq!(vol(&f, 0, 1, conds::CHOICELOCK).and_then(|v| v.lost), Some((1, items::CHOICESCARF)));
}

#[test]
fn a_swap_starts_unburden_on_both_pokemon_that_gave_an_item() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p1b: Kingambit|Trick|p2a: Incineroar",
            "|-activate|p1b: Kingambit|move: Trick|[of] p2a: Incineroar",
            "|-item|p2a: Incineroar|Choice Scarf|[from] move: Trick",
            "|-item|p1b: Kingambit|Sitrus Berry|[from] move: Trick",
        ],
    );
    assert!(vol(&f, 0, 1, conds::UNBURDEN).is_some());
    assert!(vol(&f, 1, 0, conds::UNBURDEN).is_some());
}

#[test]
fn stockpile_counts_the_stages_its_layer_raised() {
    let (f, _) = follow(
        PICKS,
        &["|", "|move|p1a: Garchomp|Stockpile|p1a: Garchomp", "|-start|p1a: Garchomp|stockpile1", "|-boost|p1a: Garchomp|def|1", "|-boost|p1a: Garchomp|spd|0"],
    );
    let v = vol(&f, 0, 0, conds::STOCKPILE).expect("stockpile");
    assert_eq!((v.data, v.data2, v.data3), (1, -1, 0));
}

#[test]
fn expanding_force_in_psychic_terrain_hits_both_foes_whatever_its_aim() {
    let (f, s) = follow(
        PICKS,
        &[
            "|",
            "|-fieldstart|move: Psychic Terrain",
            "|move|p2b: Sinistcha|Protect|p2b: Sinistcha",
            "|-singleturn|p2b: Sinistcha|Protect",
            "|move|p1b: Kingambit|Expanding Force|p2a: Incineroar",
            "|-activate|p2b: Sinistcha|move: Protect",
            "|-damage|p2a: Incineroar|70/100",
            "|",
            "|upkeep",
            "|turn|2",
        ],
    );
    assert_eq!(label(&s, 1, 0, 1), Label::new(any_at("Expanding Force"), Why::Spread));
    assert_eq!(f.battle.mon(1, 0).t.attacked.len(), 1);
}

#[test]
fn parting_shot_lands_when_an_ability_keeps_its_drop_off() {
    let (f, _) = follow(
        PICKS,
        &["|", "|move|p2a: Incineroar|Parting Shot|p1a: Garchomp", "|-fail|p1a: Garchomp|unboost|[from] ability: Clear Body|[of] p1a: Garchomp", "|move|p2b: Sinistcha|Protect|p2b: Sinistcha", "|-singleturn|p2b: Sinistcha|Protect"],
    );
    assert_eq!(f.battle.mon(0, 0).t.attacked.len(), 1);
}

#[test]
fn strength_sap_lands_when_an_ability_keeps_its_drop_off_and_its_user_heals() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p2b: Sinistcha|Strength Sap|p1a: Garchomp",
            "|-fail|p1a: Garchomp|unboost|[from] ability: Clear Body|[of] p1a: Garchomp",
            "|-heal|p2b: Sinistcha|100/100",
            "|move|p2a: Incineroar|Protect|p2a: Incineroar",
            "|-singleturn|p2a: Incineroar|Protect",
        ],
    );
    assert_eq!(f.battle.mon(0, 0).t.attacked.len(), 1);
}

#[test]
fn a_drop_kept_off_a_pokemon_the_move_is_not_at_does_not_stop_the_move() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p2b: Sinistcha|Skill Swap|p2a: Incineroar",
            "|-activate|p2b: Sinistcha|Skill Swap|||[of] p2a: Incineroar",
            "|-ability|p2a: Incineroar|Intimidate|boost",
            "|-fail|p1b: Kingambit|unboost|Attack|[from] ability: Inner Focus|[of] p1b: Kingambit",
            "|-unboost|p1a: Garchomp|atk|1",
            "|move|p1a: Garchomp|Protect|p1a: Garchomp",
            "|-singleturn|p1a: Garchomp|Protect",
        ],
    );
    assert_eq!(f.battle.mon(1, 0).t.attacked.len(), 1);
}

#[test]
fn a_substitute_frees_its_maker_from_a_partial_trap() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p2a: Incineroar|Fire Spin|p1a: Garchomp",
            "|-damage|p1a: Garchomp|90/100",
            "|-activate|p1a: Garchomp|move: Fire Spin|[of] p2a: Incineroar",
            "|move|p1a: Garchomp|Substitute|p1a: Garchomp",
            "|-start|p1a: Garchomp|Substitute",
            "|-damage|p1a: Garchomp|65/100",
        ],
    );
    assert!(vol(&f, 0, 0, conds::PARTIALLYTRAPPED).is_none());
    assert!(vol(&f, 0, 0, conds::SUBSTITUTE).is_some());
}

#[test]
fn a_charge_that_fired_keeps_its_state_to_the_residual_and_its_turn_is_not_counted() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Earthquake|p2a: Incineroar|[spread] p2a,p2b",
            "|-damage|p2a: Incineroar|80/100",
            "|-damage|p2b: Sinistcha|80/100",
            "|",
            "|upkeep",
            "|turn|2",
            "|",
            "|move|p1a: Garchomp|Fly||[still]",
            "|-prepare|p1a: Garchomp|Fly",
            "|",
            "|upkeep",
            "|turn|3",
        ],
    );
    // the charge turn leaves the Metronome item's count on the move before
    assert_eq!(vol(&f, 0, 0, conds::METRONOME).map(|v| v.mv), Some(mv("Earthquake")));
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Fly||[still]",
            "|-prepare|p1a: Garchomp|Fly",
            "|",
            "|upkeep",
            "|turn|2",
            "|",
            "|move|p1a: Garchomp|Fly|p2a: Incineroar|[from] lockedmove",
            "|-damage|p2a: Incineroar|50/100",
        ],
    );
    assert!(vol(&f, 0, 0, conds::TWOTURNMOVE).is_none());
    assert_eq!(f.battle.mon(0, 0).t.fired.map(|x| (x.0, x.2.c)), Some((2, conds::TWOTURNMOVE)));
}

#[test]
fn doodle_that_changed_nothing_is_no_failure() {
    let (f, _) = follow(PICKS, &["|", "|move|p1a: Garchomp|Doodle||[still]", "|-fail|p1a: Garchomp", "|", "|upkeep", "|turn|2"]);
    assert_eq!(f.battle.mon(0, 0).t.last_result, cg_engine::sim::state::MoveResult::True);
}

#[test]
fn rest_cured_before_its_heal_is_marked() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Rest|p1a: Garchomp",
            "|-status|p1a: Garchomp|slp|[from] move: Rest",
            "|-enditem|p1a: Garchomp|Lum Berry|[eat]",
            "|-curestatus|p1a: Garchomp|slp|[msg]",
            "|-heal|p1a: Garchomp|100/100|[silent]",
        ],
    );
    assert!(f.battle.mon(0, 0).t.rest_cured);
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Rest|p1a: Garchomp",
            "|-status|p1a: Garchomp|slp|[from] move: Rest",
            "|-heal|p1a: Garchomp|100/100 slp|[silent]",
            "|-enditem|p1a: Garchomp|Chesto Berry|[eat]",
            "|-curestatus|p1a: Garchomp|slp|[msg]",
        ],
    );
    assert!(!f.battle.mon(0, 0).t.rest_cured);
}

#[test]
fn a_hit_survived_at_one_hp_leaves_exactly_one() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Endure|p1a: Garchomp",
            "|-singleturn|p1a: Garchomp|move: Endure",
            "|move|p2a: Incineroar|Dual Wingbeat|p1a: Garchomp",
            "|-activate|p1a: Garchomp|move: Endure",
            "|-damage|p1a: Garchomp|1/100",
            "|-activate|p1a: Garchomp|move: Endure",
            "|-damage|p1a: Garchomp|1/100",
            "|-hitcount|p1a: Garchomp|2",
            "|move|p2b: Sinistcha|Protect|p2b: Sinistcha",
            "|-singleturn|p2b: Sinistcha|Protect",
        ],
    );
    let h = f.battle.mon(0, 0).t.attacked.last().copied().expect("hit");
    assert_eq!((h.damage.before_color, h.damage.after_color), (Some('1'), Some('1')));
    assert_eq!(crate::build::amount(&h.damage, 300), (0, Some((0, 0))));
}

#[test]
fn a_choice_item_received_starts_the_lock_again() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p2a: Incineroar|Fake Out|p1a: Garchomp",
            "|-damage|p1a: Garchomp|90/100",
            "|move|p1b: Kingambit|Trick|p2a: Incineroar",
            "|-activate|p1b: Kingambit|move: Trick|[of] p2a: Incineroar",
            "|-item|p2a: Incineroar|Choice Scarf|[from] move: Trick",
            "|-enditem|p1b: Kingambit|Choice Scarf|[silent]|[from] move: Trick",
        ],
    );
    assert_eq!(f.battle.mon(1, 0).t.first_used, None);
    assert!(vol(&f, 1, 0, conds::CHOICELOCK).is_none());
}

#[test]
fn cud_chew_counts_down_to_its_second_eat() {
    let body = [
        "|",
        "|move|p2a: Incineroar|Knock Off|p1a: Garchomp",
        "|-damage|p1a: Garchomp|40/100",
        "|-enditem|p1a: Garchomp|Sitrus Berry|[eat]",
        "|-heal|p1a: Garchomp|65/100|[from] item: Sitrus Berry",
        "|",
        "|upkeep",
        "|turn|2",
    ];
    let (f, _) = follow(PICKS, &body);
    assert_eq!(f.battle.mon(0, 0).t.cud, Some((items::SITRUSBERRY, 1, false)));
    let mut more: Vec<&str> = body.to_vec();
    more.extend(["|", "|-ability|p1a: Garchomp|Cud Chew", "|-enditem|p1a: Garchomp|Sitrus Berry|[eat]", "|-heal|p1a: Garchomp|90/100|[from] item: Sitrus Berry", "|upkeep", "|turn|3"]);
    let (f, _) = follow(PICKS, &more);
    assert_eq!(f.battle.mon(0, 0).t.cud, None);
}

#[test]
fn an_instructed_move_stopped_by_confusion_is_an_action_of_its_own() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|-start|p2a: Incineroar|confusion",
            "|move|p2b: Sinistcha|Instruct|p2a: Incineroar",
            "|-singleturn|p2a: Incineroar|move: Instruct|[of] p2b: Sinistcha",
            "|-activate|p2a: Incineroar|confusion",
            "|-damage|p2a: Incineroar|90/100|[from] confusion",
        ],
    );
    assert_eq!(f.battle.mon(1, 0).t.actions, 1);
}

#[test]
fn ally_switch_keeps_a_count_that_its_plain_failure_ends() {
    let start = ["|", "|move|p1a: Garchomp|Ally Switch||[still]", "|-fail|p1a: Garchomp|move: Ally Switch", "|", "|upkeep", "|turn|2"];
    let (f, _) = follow(PICKS, &start);
    assert_eq!(vol(&f, 0, 0, conds::ALLYSWITCH).map(|v| v.counter), Some(3));
    assert_eq!(f.battle.mon(0, 0).t.last_result, cg_engine::sim::state::MoveResult::True);
    let mut body = start.to_vec();
    body.extend(["|", "|move|p1a: Garchomp|Ally Switch||[still]", "|-fail|p1a: Garchomp", "|", "|upkeep", "|turn|3"]);
    let (f, _) = follow(PICKS, &body);
    assert_eq!(vol(&f, 0, 0, conds::ALLYSWITCH), None);
}

#[test]
fn gravity_brings_a_flying_pokemon_down() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Fly||[still]",
            "|-prepare|p1a: Garchomp|Fly",
            "|move|p2a: Incineroar|Gravity|p2a: Incineroar",
            "|-fieldstart|move: Gravity",
            "|-singleturn|p1a: Garchomp|move: Gravity",
        ],
    );
    for c in [conds::FLY, conds::TWOTURNMOVE, conds::GRAVITY] {
        assert_eq!(vol(&f, 0, 0, c), None);
    }
}

#[test]
fn psych_up_copies_the_critical_hit_states() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p1b: Kingambit|Dragon Cheer|p1a: Garchomp",
            "|-start|p1a: Garchomp|move: Dragon Cheer",
            "|move|p2a: Incineroar|Psych Up|p1a: Garchomp",
            "|-copyboost|p2a: Incineroar|p1a: Garchomp|[from] move: Psych Up",
        ],
    );
    let theirs = vol(&f, 0, 0, conds::DRAGONCHEER).map(|v| v.data2);
    assert_eq!(theirs, Some(1));
    assert_eq!(vol(&f, 1, 0, conds::DRAGONCHEER).map(|v| v.data2), theirs);
}

#[test]
fn a_new_lock_goes_ahead_of_what_its_hit_started() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Outrage|p2a: Incineroar",
            "|-damage|p2a: Incineroar|50/100",
            "|-start|p1a: Garchomp|Disable|Outrage|[from] ability: Cursed Body|[of] p2a: Incineroar",
            "|",
            "|upkeep",
            "|turn|2",
        ],
    );
    let at = |c: Cond| f.battle.mon(0, 0).volatiles.iter().position(|v| v.c == c);
    assert!(at(conds::LOCKEDMOVE).unwrap() < at(conds::DISABLE).unwrap());
}

#[test]
fn the_metronome_count_stays_after_its_item_is_lost_until_the_next_move() {
    let start = [
        "|",
        "|move|p1a: Garchomp|Earthquake|p2a: Incineroar",
        "|-damage|p2a: Incineroar|50/100",
        "|move|p2a: Incineroar|Knock Off|p1a: Garchomp",
        "|-damage|p1a: Garchomp|80/100",
        "|-enditem|p1a: Garchomp|Metronome|[from] move: Knock Off|[of] p2a: Incineroar",
        "|",
        "|upkeep",
        "|turn|2",
    ];
    let (f, _) = follow(PICKS, &start);
    assert_eq!(vol(&f, 0, 0, conds::METRONOME).and_then(|v| v.lost).map(|x| x.1), Some(items::METRONOME));
    let mut body = start.to_vec();
    body.extend(["|", "|move|p1a: Garchomp|Earthquake|p2a: Incineroar", "|-damage|p2a: Incineroar|20/100"]);
    let (f, _) = follow(PICKS, &body);
    assert_eq!(vol(&f, 0, 0, conds::METRONOME), None);
}

#[test]
fn a_move_that_breaks_protection_ends_the_stall_count() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Protect|p1a: Garchomp",
            "|-singleturn|p1a: Garchomp|Protect",
            "|move|p2a: Incineroar|Feint|p1a: Garchomp",
            "|-activate|p1a: Garchomp|move: Feint",
            "|-damage|p1a: Garchomp|90/100",
        ],
    );
    assert_eq!(vol(&f, 0, 0, conds::PROTECT), None);
    assert_eq!(vol(&f, 0, 0, conds::STALL), None);
}

#[test]
fn baton_pass_hands_on_the_volatiles_that_copy() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p2a: Incineroar|Confuse Ray|p1a: Garchomp",
            "|-start|p1a: Garchomp|confusion",
            "|-activate|p1a: Garchomp|confusion",
            "|move|p1a: Garchomp|Baton Pass|p1a: Garchomp",
            "|switch|p1a: Dondozo|Dondozo, L50|100/100|[from] Baton Pass",
        ],
    );
    assert_eq!(vol(&f, 0, 4, conds::CONFUSION).and_then(|v| v.source), Some((1, 0)));
    assert_eq!(vol(&f, 0, 0, conds::CONFUSION), None);
}

#[test]
fn a_bounced_move_locks_nothing() {
    let (f, _) = follow(
        PICKS,
        &["|", "|move|p2a: Incineroar|Taunt|p1a: Garchomp", "|move|p1a: Garchomp|Taunt|p2a: Incineroar|[from] ability: Magic Bounce", "|-start|p2a: Incineroar|move: Taunt"],
    );
    assert_eq!(vol(&f, 0, 0, conds::CHOICELOCK), None);
}

#[test]
fn a_spread_move_that_failed_on_one_target_landed_on_the_other() {
    let lines = |both: bool| {
        let mut v = vec!["|", "|move|p1a: Garchomp|Sweet Scent||[still]", "|-fail|p1a: Garchomp"];
        v.push(if both { "|-fail|p1a: Garchomp" } else { "|-unboost|p2b: Sinistcha|evasion|2" });
        v.extend(["|", "|upkeep", "|turn|2"]);
        v
    };
    let (f, _) = follow(PICKS, &lines(false));
    assert_eq!(f.battle.mon(0, 0).t.last_result, cg_engine::sim::state::MoveResult::True);
    let (f, _) = follow(PICKS, &lines(true));
    assert_eq!(f.battle.mon(0, 0).t.last_result, cg_engine::sim::state::MoveResult::False);
}

#[test]
fn the_speeds_are_read_from_the_record_when_the_engine_set_them() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Trick Room|p1a: Garchomp",
            "|-fieldstart|move: Trick Room|[of] p1a: Garchomp",
            "|",
            "|-fieldend|move: Trick Room",
            "|upkeep",
            "|turn|2",
            "|",
            "|switch|p1b: Dondozo|Dondozo, L50|100/100",
        ],
    );
    // the residual set them with Trick Room still up; the choices of turn 2 set them again
    let room = |b: &DBattle| b.rooms.iter().any(|x| x.0 == conds::TRICKROOM);
    let dec = f.battle.t.speed_rec.as_deref().unwrap();
    assert!(!room(dec));
    assert!(f.battle.mon(0, 4).t.speed_in.as_deref().map_or(false, |b| b.mon(0, 4).position.is_some()));
}

#[test]
fn a_status_move_stopped_by_a_substitute_still_succeeds() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p2a: Incineroar|Substitute|p2a: Incineroar",
            "|-start|p2a: Incineroar|Substitute",
            "|-damage|p2a: Incineroar|75/100",
            "|move|p1a: Garchomp|Toxic||[still]",
            "|-fail|p1a: Garchomp",
            "|",
            "|upkeep",
            "|turn|2",
        ],
    );
    assert_eq!(f.battle.mon(0, 0).t.last_result, cg_engine::sim::state::MoveResult::True);
}

#[test]
fn a_guard_stands_on_its_side_until_the_residual() {
    let body = ["|", "|move|p1a: Garchomp|Wide Guard|p1a: Garchomp", "|-singleturn|p1a: Garchomp|Wide Guard"];
    let (f, _) = follow(PICKS, &body);
    assert!(f.battle.sides[0].conds.iter().any(|c| c.c == conds::WIDEGUARD));
    let all: Vec<&str> = body.iter().copied().chain(["|", "|upkeep", "|turn|2"]).collect();
    let (f, _) = follow(PICKS, &all);
    assert!(f.battle.sides[0].conds.is_empty());
}

#[test]
fn a_condition_keeps_the_item_its_setter_held_when_it_started() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p2a: Incineroar|Reflect|p2a: Incineroar",
            "|-sidestart|p2: p2|Reflect",
            "|move|p1a: Garchomp|Knock Off|p2a: Incineroar",
            "|-damage|p2a: Incineroar|80/100",
            "|-enditem|p2a: Incineroar|Light Clay|[from] move: Knock Off|[of] p1a: Garchomp",
        ],
    );
    assert_eq!(f.battle.sides[1].t.cond_item, vec![(conds::REFLECT, ItemState::Unknown)]);
    assert_eq!(f.battle.mon(1, 0).item, ItemState::Gone(items::LIGHTCLAY));
}

#[test]
fn a_flinch_is_caused_by_the_move_that_always_flinches() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p1b: Kingambit|Fake Out|p1a: Garchomp",
            "|-damage|p1a: Garchomp|90/100",
            "|move|p2a: Incineroar|Knock Off|p1a: Garchomp",
            "|-damage|p1a: Garchomp|70/100",
            "|cant|p1a: Garchomp|flinch",
        ],
    );
    let v = f.battle.mon(0, 0).volatiles.iter().find(|v| v.c == conds::FLINCH).copied().expect("a flinch");
    assert_eq!(v.source, Some((0, 1)));
}

#[test]
fn a_charge_fired_into_lightning_rod_keeps_its_location_unshown() {
    let (f, _) = follow_rosters(
        [P1, ["Incineroar", "Raichu", "Dragonite", "Talonflame", "Pelipper", "Gengar"]],
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Electro Shot||[still]",
            "|-prepare|p1a: Garchomp|Electro Shot",
            "|",
            "|upkeep",
            "|turn|2",
            "|",
            "|move|p1a: Garchomp|Electro Shot|p2b: Raichu|[from] lockedmove",
            "|-activate|p2b: Raichu|ability: Lightning Rod",
        ],
    );
    let ep = f.battle.mon(0, 0).t.fired.map(|x| x.2.ep).expect("a fired charge");
    assert!(!f.battle.t.drawn.iter().any(|d| d.0 == ep));
}

#[test]
fn a_charge_fired_into_lightning_rod_settles_no_hidden_location_of_its_user() {
    let (f, _) = follow_rosters(
        [P1, ["Incineroar", "Raichu", "Dragonite", "Talonflame", "Pelipper", "Gengar"]],
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Electro Shot||[still]",
            "|-prepare|p1a: Garchomp|Electro Shot",
            "|",
            "|upkeep",
            "|turn|2",
            "|",
            "|move|p1a: Garchomp|Electro Shot|p2b: Raichu|[from] lockedmove",
            "|-activate|p2b: Raichu|ability: Lightning Rod",
        ],
    );
    // the location stays hidden, used again by the line
    let t = &f.battle.mon(0, 0).t;
    assert!(t.tloc_settled.is_empty());
    assert_eq!((t.tloc, t.tloc_unknown, t.tloc_kept), (None, Some(crate::follow::track::TlocUnknown::NotShown), true));
}

#[test]
fn a_charge_taken_by_lightning_rod_before_its_charge_line_is_caused_by_the_taker() {
    let (f, _) = follow_rosters(
        [P1, ["Incineroar", "Raichu", "Dragonite", "Talonflame", "Pelipper", "Gengar"]],
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Electro Shot||[still]",
            "|-activate|p2b: Raichu|ability: Lightning Rod",
            "|-prepare|p1a: Garchomp|Electro Shot",
        ],
    );
    let v = f.battle.mon(0, 0).volatiles.iter().find(|v| v.c == conds::TWOTURNMOVE).copied().expect("a charge");
    assert_eq!((v.source, v.redirect), (Some((1, 1)), None));
}

#[test]
fn a_charge_with_a_foes_rage_powder_standing_keeps_that_foe_for_the_builder() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p2a: Incineroar|Rage Powder|p2a: Incineroar",
            "|-singleturn|p2a: Incineroar|move: Rage Powder",
            "|move|p1a: Garchomp|Solar Beam||[still]",
            "|-prepare|p1a: Garchomp|Solar Beam",
        ],
    );
    let v = f.battle.mon(0, 0).volatiles.iter().find(|v| v.c == conds::TWOTURNMOVE).copied().expect("a charge");
    assert_eq!(v.redirect, Some(((1, 0), true)));
    // with no redirector the charge keeps none
    let (f, _) = follow(PICKS, &["|", "|move|p1a: Garchomp|Solar Beam||[still]", "|-prepare|p1a: Garchomp|Solar Beam"]);
    let v = f.battle.mon(0, 0).volatiles.iter().find(|v| v.c == conds::TWOTURNMOVE).copied().expect("a charge");
    assert_eq!(v.redirect, None);
}

#[test]
fn a_lock_whose_user_was_confused_may_have_ended_with_no_line() {
    let (f, _) = follow(
        PICKS,
        &[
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
        ],
    );
    let v = f.battle.mon(0, 0).volatiles.iter().find(|v| v.c == conds::LOCKEDMOVE).copied().expect("a lock");
    assert!(v.quiet);
    // two uses seen: the shortest draw, two, is not ruled out
    assert_eq!(track::least_of(&v), Some(2));
    // unconfused, the missing fatigue line rules two out
    let v = VolRecord { quiet: false, ..v };
    assert_eq!(track::least_of(&v), Some(3));
}

#[test]
fn a_locked_use_that_did_not_land_with_no_confusion_had_the_longest_draw() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Outrage|p2a: Incineroar",
            "|-damage|p2a: Incineroar|60/100",
            "|",
            "|upkeep",
            "|turn|2",
            "|",
            "|move|p2a: Incineroar|Protect|p2a: Incineroar",
            "|-singleturn|p2a: Incineroar|Protect",
            "|move|p1a: Garchomp|Outrage|p2a: Incineroar|[from] lockedmove",
            "|-activate|p2a: Incineroar|move: Protect",
            "|",
            "|upkeep",
            "|turn|3",
        ],
    );
    assert!(!f.battle.mon(0, 0).volatiles.iter().any(|v| v.c == conds::LOCKEDMOVE));
    assert!(f.battle.t.drawn.iter().any(|d| d.1 == 3 && !d.2));
}

#[test]
fn a_flung_berry_that_missed_is_not_eaten() {
    let body = |hit: &'static [&'static str]| -> Vec<&'static str> {
        let mut v = vec!["|", "|move|p1a: Garchomp|Fling|p2a: Incineroar"];
        v.extend_from_slice(hit);
        v.push("|-enditem|p1a: Garchomp|Pecha Berry|[from] move: Fling");
        v
    };
    let (f, _) = follow(PICKS, &body(&["|-miss|p1a: Garchomp|p2a: Incineroar"]));
    assert!(!f.battle.mon(1, 0).t.ate_berry);
    let (f, _) = follow(PICKS, &body(&["|-damage|p2a: Incineroar|90/100"]));
    assert!(f.battle.mon(1, 0).t.ate_berry);
}

#[test]
fn drops_sent_back_by_mirror_armor_change_nothing_on_the_target() {
    use cg_engine::sim::state::MoveResult;
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Charm|p2a: Incineroar",
            "|-ability|p2a: Incineroar|Mirror Armor",
            "|-unboost|p1a: Garchomp|atk|2",
            "|move|p1b: Kingambit|Memento|p2b: Sinistcha",
            "|-ability|p2b: Sinistcha|Mirror Armor",
            "|-unboost|p1b: Kingambit|atk|2",
            "|-ability|p2b: Sinistcha|Mirror Armor",
            "|-unboost|p1b: Kingambit|spa|2",
            "|faint|p1b: Kingambit",
        ],
    );
    // a status move that changed no stat failed; the user that fell with it keeps no result
    assert_eq!(f.battle.mon(0, 0).t.this_result, MoveResult::False);
    assert_eq!(f.battle.mon(0, 1).t.this_result, MoveResult::Undefined);
    assert!(f.battle.mon(1, 0).t.attacked.is_empty());
}

#[test]
fn a_sent_back_drop_the_users_ability_keeps_off_is_no_failure() {
    use cg_engine::sim::state::MoveResult;
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Rock Tomb|p2a: Incineroar",
            "|-damage|p2a: Incineroar|81/100",
            "|-ability|p2a: Incineroar|Mirror Armor",
            "|-fail|p1a: Garchomp|unboost|[from] ability: Clear Body|[of] p1a: Garchomp",
            "|move|p2b: Sinistcha|Protect|p2b: Sinistcha",
            "|-singleturn|p2b: Sinistcha|Protect",
        ],
    );
    assert_eq!(f.battle.mon(0, 0).t.this_result, MoveResult::True);
    assert_eq!(f.battle.mon(1, 0).t.times_attacked, 1);
}

#[test]
fn hp_set_by_pain_split_and_struggles_recoil_leave_no_hurt_mark() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Pain Split|p2a: Incineroar",
            "|-sethp|p2a: Incineroar|73/100|[from] move: Pain Split|[silent]",
            "|-sethp|p1a: Garchomp|87/100|[from] move: Pain Split",
            "|move|p1b: Kingambit|Struggle|p2b: Sinistcha",
            "|-damage|p2b: Sinistcha|80/100",
            "|-damage|p1b: Kingambit|75/100|[from] recoil",
        ],
    );
    assert!(f.battle.mon(1, 0).t.hurt.is_none());
    assert!(f.battle.mon(0, 1).t.hurt.is_none());
    assert!(f.battle.mon(1, 1).t.hurt.is_some());
}

#[test]
fn a_forfeit_after_an_empty_turn_leaves_that_turn_never_played() {
    let body = ["|", "|move|p1a: Garchomp|Protect|p1a: Garchomp", "|-singleturn|p1a: Garchomp|Protect", "|", "|upkeep", "|turn|2"];
    for end in [vec!["|-message|Someone forfeited.", "|", "|win|p2"], vec!["|-message|Someone lost due to inactivity.", "|", "|win|p1"], vec!["|", "|tie"], vec!["|-message|Someone forfeited."]] {
        let mut b: Vec<&str> = body.to_vec();
        b.extend(end.iter().copied());
        let (f, s) = follow(PICKS, &b);
        assert_eq!(s.len(), 3, "{:?}", end);
        let last = dec(&s, 2);
        assert_eq!((last.kind, last.turn, last.played), (Kind::Turn, 2, false), "{:?}", end);
        assert_eq!(last.labels, [[Label::new(Choice::Any, Why::NeverPlayed); 2]; 2]);
        assert!(dec(&s, 1).played);
        // the result row is the only row of the step never played
        assert!(s[2].rows.iter().all(|r| matches!(r, Row::End { .. })));
        assert_eq!(f.battle.ended, end.iter().any(|x| x.starts_with("|win") || x.starts_with("|tie")));
    }
    // a turn that was played, then the result: the turn keeps its labels
    let mut b: Vec<&str> = body.to_vec();
    b.extend(["|", "|move|p1a: Garchomp|Protect|p1a: Garchomp", "|-singleturn|p1a: Garchomp|Protect", "|-message|Someone forfeited.", "|", "|win|p2"]);
    let (_, s) = follow(PICKS, &b);
    assert!(dec(&s, 2).played);
    assert_eq!(label(&s, 2, 0, 0).why, Why::NoTargetChoice);
}

#[test]
fn a_forfeit_with_a_replace_owed_keeps_the_replace_unplayed() {
    let (_, s) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Dragon Claw|p2a: Incineroar",
            "|-damage|p2a: Incineroar|0 fnt",
            "|faint|p2a: Incineroar",
            "|",
            "|upkeep",
            "|-message|Someone forfeited.",
            "|",
            "|win|p1",
        ],
    );
    assert_eq!(s.len(), 3);
    let d = dec(&s, 2);
    assert_eq!((d.kind, d.asked, d.played), (Kind::EndReplace, [false, true], false));
    assert_eq!(d.labels[1], [Label::new(Choice::Any, Why::NeverPlayed); 2]);
    // a result line after the upkeep with no side out of Pokémon: the replaces owed stand
    let picks: Picks = [[0, 1, 4, 5], [0, 1, 2, 3]];
    let mut b = vec!["|", "|move|p1a: Garchomp|Earthquake|p2a: Incineroar|[spread] p2a,p2b"];
    b.extend(["|-damage|p2a: Incineroar|0 fnt", "|-damage|p2b: Sinistcha|0 fnt", "|-damage|p1b: Kingambit|0 fnt", "|faint|p2a: Incineroar", "|faint|p2b: Sinistcha", "|faint|p1b: Kingambit", "|", "|upkeep", "|win|p1"]);
    let (f, s) = follow(picks, &b);
    assert!(!f.battle.sides[1].mons[2].fainted);
    assert_eq!(dec(&s, s.len() - 1).kind, Kind::EndReplace);
}

#[test]
fn a_last_faint_ends_the_game_with_no_replace() {
    // p2 brought two members only in this made-up game: both faint and the game ends
    let picks: Picks = [[0, 1, 4, 5], [0, 1, 2, 3]];
    let mut b = vec!["|", "|move|p1a: Garchomp|Earthquake|p2a: Incineroar|[spread] p2a,p2b"];
    b.extend(["|-damage|p2a: Incineroar|0 fnt", "|-damage|p2b: Sinistcha|0 fnt", "|faint|p2a: Incineroar", "|faint|p2b: Sinistcha", "|", "|upkeep", "|", "|switch|p2a: Dragonite|Dragonite, L50|100/100", "|switch|p2b: Talonflame|Talonflame, L50|100/100", "|turn|2"]);
    b.extend(["|", "|move|p1a: Garchomp|Earthquake|p2a: Dragonite|[spread] p2a,p2b", "|-damage|p2a: Dragonite|0 fnt", "|-damage|p2b: Talonflame|0 fnt", "|-damage|p1b: Kingambit|0 fnt", "|faint|p2a: Dragonite", "|faint|p2b: Talonflame", "|faint|p1b: Kingambit", "|", "|win|p1"]);
    let (_, s) = follow(picks, &b);
    let kinds: Vec<Kind> = s.iter().filter_map(|x| x.decision.as_ref()).map(|d| d.kind).collect();
    // p1's fainted Kingambit owes no replace: the game is over
    assert_eq!(kinds, [Kind::Turn, Kind::EndReplace, Kind::Turn]);
    assert!(s.iter().filter_map(|x| x.decision.as_ref()).all(|d| d.played));
}

/// The same log read as played with the mirror flag, and read after its position letters were exchanged.
fn both_reads(picks: Picks, mirror: [bool; 2], text: &[String]) -> (Vec<Step>, Vec<Step>) {
    let rl = crate::mirror::Relabel { perm: [[0, 1, 2, 3]; 2], swap: mirror };
    let mut a = Follower::new_mirrored(picks, mirror);
    let mut b = Follower::new(picks);
    b.set_mirror(mirror);
    for t in text {
        a.feed(&parse(t).unwrap()).unwrap();
        b.feed(&parse(&rl.line(t)).unwrap()).unwrap();
    }
    a.finish().unwrap();
    b.finish().unwrap();
    (a.take_steps(), b.take_steps())
}

#[test]
fn a_mirrored_read_of_the_lines_as_played_equals_the_read_of_the_relabelled_lines() {
    // p1 led Kingambit at a and Garchomp at b: the game's order has Garchomp (0) at a
    let picks: Picks = [[0, 1, 4, 5], [0, 1, 2, 3]];
    let mut text: Vec<String> = Vec::new();
    for (i, roster) in [P1, P2].iter().enumerate() {
        for sp in roster {
            text.push(format!("|poke|p{}|{}, L50|", i + 1, sp));
        }
    }
    text.extend(
        [
            "|start",
            "|switch|p1a: Kingambit|Kingambit, L50|100/100",
            "|switch|p1b: Garchomp|Garchomp, L50|100/100",
            "|switch|p2a: Incineroar|Incineroar, L50|100/100",
            "|switch|p2b: Sinistcha|Sinistcha, L50|100/100",
            "|turn|1",
            "|",
            "|move|p1b: Garchomp|Rock Slide|p2a: Incineroar|[spread] p2a,p2b",
            "|-damage|p2a: Incineroar|80/100",
            "|-damage|p2b: Sinistcha|70/100",
            "|move|p2a: Incineroar|Fake Out|p1a: Kingambit",
            "|-damage|p1a: Kingambit|90/100",
            "|-ability|p1a: Kingambit|Defiant|boost",
            "|-boost|p1a: Kingambit|atk|2|[from] ability: Defiant|[of] p2a: Incineroar",
            "|move|p2b: Sinistcha|Rage Powder|p2b: Sinistcha",
            "|-singleturn|p2b: Sinistcha|move: Rage Powder",
            "|",
            "|upkeep",
            "|turn|2",
            "|",
            "|switch|p1a: Dondozo|Dondozo, L50|100/100",
            "|move|p1b: Garchomp|Dragon Claw|p2b: Sinistcha",
            "|-damage|p2b: Sinistcha|20/100",
            "|move|p2a: Incineroar|Knock Off|p1b: Garchomp",
            "|-damage|p1b: Garchomp|60/100",
            "|",
            "|upkeep",
            "|turn|3",
        ]
        .iter()
        .map(|x| x.to_string()),
    );
    let (a, b) = both_reads(picks, [true, false], &text);
    assert_eq!(a, b);
    assert!(a.len() >= 3);
    // the choices come out in the game's order: Garchomp at a, Kingambit at b
    assert_eq!(a[1].decision.as_ref().unwrap().labels[1][0].choice, Choice::Move { mv: mv("Fake Out"), aim: Aim::At(2), mega: false });
    assert_eq!(a[2].decision.as_ref().unwrap().labels[0][1].choice, Choice::Switch(4));
    assert_eq!(a[2].record.as_ref().unwrap().sides[0].at, [Some(0), Some(1)]);
    assert!(a[2].record.as_ref().unwrap().mirror[0]);
    // with no flag set the reads are those of `new`
    let (c, d) = both_reads(picks, [false, false], &text[..text.len() - 9]);
    assert_eq!(c, d);
}

#[test]
fn a_mirrored_line_exchanges_positions_of_its_side_only() {
    let l = parse("|move|p1a: Garchomp|Rock Slide|p2b: Kingambit|[spread] p2a,p2b,p1b|[of] p1a: Garchomp").unwrap();
    assert_eq!(l.mirrored([true, false]).to_string(), "|move|p1b: Garchomp|Rock Slide|p2b: Kingambit|[spread] p2a,p2b,p1a|[of] p1b: Garchomp");
    assert_eq!(l.mirrored([false, true]).to_string(), "|move|p1a: Garchomp|Rock Slide|p2a: Kingambit|[spread] p2b,p2a,p1b|[of] p1a: Garchomp");
    assert_eq!(l.mirrored([false, false]), l);
    // a name that looks like a position is a name
    let n = parse("|-damage|p2a: p2a|50/100|[from] item: Rocky Helmet|[of] p1: p1b").unwrap();
    assert_eq!(n.mirrored([true, true]).to_string(), "|-damage|p2b: p2a|50/100|[from] item: Rocky Helmet|[of] p1: p1b");
    let t = parse("|-transform|p1a: Ditto|p2b: Gengar|[from] ability: Imposter").unwrap();
    assert_eq!(t.mirrored([true, true]).to_string(), "|-transform|p1b: Ditto|p2a: Gengar|[from] ability: Imposter");
    for x in ["|-activate|p1b: Indeedee|move: Ally Switch|p1a: Dondozo", "|-miss|p1a: Garchomp|p2b: Kingambit", "|faint|p1b: Garchomp"] {
        let m = parse(x).unwrap().mirrored([true, true]);
        assert_eq!(m.mirrored([true, true]).to_string(), x);
        assert_ne!(m.to_string(), x);
    }
}

#[test]
fn an_unplaced_line_names_its_kind_and_no_text() {
    let mut f = Follower::new(PICKS);
    for t in head(&PICKS) {
        f.feed(&parse(&t).unwrap()).unwrap();
    }
    f.feed(&parse("|").unwrap()).unwrap();
    let e = f.feed(&parse("|move|p1a: Garchomp|Secretmovename|p2a: Incineroar").unwrap()).unwrap_err();
    let Stop::Unplaced { turn, why } = e else { panic!("{:?}", e) };
    assert_eq!(turn, 1);
    assert!(why.ends_with("(move)"), "{}", why);
    assert!(!why.contains("Secret") && !why.contains("Garchomp") && !why.contains("Incineroar"), "{}", why);
    // a Pokémon the roster does not hold
    let mut f = Follower::new(PICKS);
    for t in head(&PICKS) {
        f.feed(&parse(&t).unwrap()).unwrap();
    }
    f.feed(&parse("|").unwrap()).unwrap();
    let e = f.feed(&parse("|switch|p1a: Mewtwonick|Mewtwo, L50|100/100").unwrap()).unwrap_err();
    let Stop::Unplaced { why, .. } = e else { panic!() };
    assert!(why.ends_with("(switch)") && !why.contains("Mewtwo"), "{}", why);
}

#[test]
fn a_rampage_lock_begun_while_confused_and_stopped_next_is_left_open() {
    let (f, s) = follow(
        PICKS,
        &[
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
            "|-damage|p2a: Incineroar|40/100",
            "|",
            "|upkeep",
            "|turn|3",
            "|",
            "|-activate|p1a: Garchomp|confusion",
            "|-damage|p1a: Garchomp|80/100|[from] confusion",
            "|",
            "|upkeep",
            "|turn|4",
            "|",
            "|move|p1a: Garchomp|Earthquake|p2a: Incineroar",
            "|-damage|p2a: Incineroar|10/100",
            "|",
            "|upkeep",
            "|turn|5",
        ],
    );
    let rec = s[3].record.as_ref().expect("the turn 3 record");
    let v = rec.mon(0, 0).volatiles.iter().find(|v| v.c == conds::LOCKEDMOVE).copied().expect("a lock");
    // the free move after the hit in confusion does not settle it: the lock ended with the hit either way
    assert_eq!(rec.t.lock_open, vec![(v.ep, track::LOCK_NEXT_STOPPED)]);
    assert_eq!(rec.t.drawn.iter().find(|d| d.0 == v.ep), Some(&(v.ep, 2, true)));
    assert_eq!(f.battle.t.lock_open, rec.t.lock_open);
}

#[test]
fn a_rampage_lock_begun_while_confused_whose_user_faints_first_is_left_open() {
    let (_, s) = follow(
        PICKS,
        &[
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
            "|-damage|p2a: Incineroar|40/100",
            "|",
            "|upkeep",
            "|turn|3",
            "|",
            "|move|p2a: Incineroar|Flare Blitz|p1a: Garchomp",
            "|-damage|p1a: Garchomp|0 fnt",
            "|faint|p1a: Garchomp",
            "|",
            "|upkeep",
        ],
    );
    let rec = s[3].record.as_ref().expect("the turn 3 record");
    let v = rec.mon(0, 0).volatiles.iter().find(|v| v.c == conds::LOCKEDMOVE).copied().expect("a lock");
    assert_eq!(rec.t.lock_open, vec![(v.ep, track::LOCK_GONE_FIRST)]);
}

#[test]
fn a_cant_line_of_an_instructed_move_is_no_choice() {
    let (_, s) = follow(
        PICKS,
        &[
            "|",
            "|move|p1b: Kingambit|Swords Dance|p1b: Kingambit",
            "|-boost|p1b: Kingambit|atk|2",
            "|move|p2a: Incineroar|Disable|p1b: Kingambit",
            "|-start|p1b: Kingambit|Disable|Swords Dance",
            "|",
            "|upkeep",
            "|turn|2",
            "|",
            "|move|p1a: Garchomp|Instruct|p1b: Kingambit",
            "|-singleturn|p1b: Kingambit|move: Instruct|[of] p1a: Garchomp",
            "|cant|p1b: Kingambit|Disable|Swords Dance",
            "|move|p1b: Kingambit|Sucker Punch|p2a: Incineroar",
            "|-damage|p2a: Incineroar|70/100",
            "|",
            "|upkeep",
            "|turn|3",
        ],
    );
    assert_eq!(label(&s, 2, 0, 1), Label::new(at("Sucker Punch", 1), Why::Shown));
}

#[test]
fn a_target_back_at_the_other_position_allows_either_aim() {
    let (_, s) = follow(
        PICKS,
        &[
            "|",
            "|switch|p2b: Dragonite|Dragonite, L50|100/100",
            "|move|p2a: Incineroar|U-turn|p2b: Dragonite",
            "|-damage|p2b: Dragonite|90/100",
            "|",
            "|switch|p2a: Sinistcha|Sinistcha, L50|100/100|[from] U-turn",
            "|move|p1a: Garchomp|Dragon Claw|p2a: Sinistcha",
            "|-damage|p2a: Sinistcha|50/100",
            "|",
            "|upkeep",
            "|turn|2",
        ],
    );
    // Sinistcha stood at b when the turn began: aimed there, Stalwart or Propeller Tail follow it to a
    assert_eq!(label(&s, 1, 0, 0), Label::new(any_at("Dragon Claw"), Why::Retargeted));
}

#[test]
fn a_foreseen_hit_keeps_its_user_past_an_endure_and_a_resist_berry() {
    let (_, s) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Future Sight|p2a: Incineroar",
            "|-start|p1a: Garchomp|move: Future Sight",
            "|",
            "|upkeep",
            "|turn|2",
            "|",
            "|upkeep",
            "|turn|3",
            "|",
            "|move|p2a: Incineroar|Endure|p2a: Incineroar",
            "|-singleturn|p2a: Incineroar|move: Endure",
            "|",
            "|-end|p2a: Incineroar|move: Future Sight",
            "|-enditem|p2a: Incineroar|Payapa Berry|[eat]",
            "|-enditem|p2a: Incineroar|Payapa Berry|[weaken]",
            "|-activate|p2a: Incineroar|move: Endure",
            "|-damage|p2a: Incineroar|1/100",
            "|upkeep",
            "|turn|4",
        ],
    );
    let hit = s[3].rows.iter().find(|r| matches!(r, Row::Hp { p: (1, 0), cause: Fx::Move(_), .. })).copied();
    assert!(matches!(hit, Some(Row::Hp { of: Some((0, 0)), .. })), "{:?}", hit);
}

#[test]
fn hazards_cleared_by_a_spin_name_no_pokemon_and_its_leech_seed_end_has_a_row() {
    let (_, s) = follow(
        PICKS,
        &[
            "|",
            "|move|p2a: Incineroar|Spikes|p1a: Garchomp",
            "|-sidestart|p1: p1|Spikes",
            "|move|p2b: Sinistcha|Leech Seed|p1a: Garchomp",
            "|-start|p1a: Garchomp|move: Leech Seed",
            "|",
            "|upkeep",
            "|turn|2",
            "|",
            "|move|p1a: Garchomp|Rapid Spin|p2a: Incineroar",
            "|-damage|p2a: Incineroar|90/100",
            "|-end|p1a: Garchomp|Leech Seed|[from] move: Rapid Spin|[of] p1a: Garchomp",
            "|-sideend|p1: p1|Spikes|[from] move: Rapid Spin|[of] p1a: Garchomp",
            "|",
            "|upkeep",
            "|turn|3",
        ],
    );
    let r = &s[2].rows;
    assert!(r.iter().any(|x| matches!(x, Row::Side { side: 0, what: SideWhat::End, p: None, .. })), "{:?}", r);
    assert!(r.iter().any(|x| matches!(x, Row::VolatileEnd { p: (0, 0), c, by: Fx::Move(_) } if *c == conds::LEECHSEED)), "{:?}", r);
}

#[test]
fn mental_herb_ending_attract_has_a_row_and_an_encored_focus_punch_names_no_other() {
    let (_, s) = follow(
        PICKS,
        &[
            "|",
            "|move|p2a: Incineroar|Attract|p1a: Garchomp",
            "|-start|p1a: Garchomp|Attract",
            "|-enditem|p1a: Garchomp|Mental Herb",
            "|-end|p1a: Garchomp|Attract|[from] item: Mental Herb",
            "|move|p2b: Sinistcha|Encore|p1b: Kingambit",
            "|-start|p1b: Kingambit|Encore",
            "|-singleturn|p1b: Kingambit|move: Focus Punch",
            "|",
            "|upkeep",
            "|turn|2",
        ],
    );
    let r = &s[1].rows;
    assert!(r.iter().any(|x| matches!(x, Row::VolatileEnd { p: (0, 0), c, by: Fx::Item(_) } if *c == conds::ATTRACT)), "{:?}", r);
    assert!(r.iter().any(|x| matches!(x, Row::Once { p: Some((0, 1)), fx: Fx::Cond(c), of: None } if *c == conds::FOCUSPUNCH)), "{:?}", r);
}

#[test]
fn a_choice_item_given_by_symbiosis_starts_with_no_lock() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Earthquake|p2a: Incineroar",
            "|-damage|p2a: Incineroar|80/100",
            "|-damage|p2b: Sinistcha|80/100",
            "|-damage|p1b: Kingambit|80/100",
            "|move|p2a: Incineroar|Teatime|p2a: Incineroar",
            "|-enditem|p2a: Incineroar|Sitrus Berry|[eat]",
            "|-activate|p2b: Sinistcha|ability: Symbiosis|Choice Band|[of] p2a: Incineroar",
            "|",
            "|upkeep",
            "|turn|2",
        ],
    );
    assert!(!f.battle.mon(1, 0).volatiles.iter().any(|v| v.c == conds::CHOICELOCK));
}

#[test]
fn a_disable_bounced_back_by_magic_bounce_keeps_its_whole_length() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p2a: Incineroar|Fake Out|p1a: Garchomp",
            "|-damage|p1a: Garchomp|90/100",
            "|",
            "|upkeep",
            "|turn|2",
            "|",
            "|move|p2a: Incineroar|Disable|p1b: Kingambit",
            "|move|p1b: Kingambit|Disable|p2a: Incineroar|[from] ability: Magic Bounce",
            "|-start|p2a: Incineroar|Disable|Disable",
            "|",
            "|upkeep",
            "|turn|3",
        ],
    );
    let v = f.battle.mon(1, 0).volatiles.iter().find(|v| v.c == conds::DISABLE).copied().expect("Disable");
    // the residual of turn 2 has passed: one turn less than its full length
    assert_eq!(v.dur, conds::DISABLE.data().duration as i8 - 1);
}

#[test]
fn a_rampage_move_called_by_another_move_starts_its_lock() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Copycat|p1a: Garchomp",
            "|move|p1a: Garchomp|Outrage|p2a: Incineroar|[from] move: Copycat",
            "|-damage|p2a: Incineroar|60/100",
            "|",
            "|upkeep",
            "|turn|2",
        ],
    );
    let v = f.battle.mon(0, 0).volatiles.iter().find(|v| v.c == conds::LOCKEDMOVE).copied().expect("a lock");
    assert_eq!((v.mv, v.n), (mv("Outrage"), 1));
}

#[test]
fn a_locked_use_that_misses_while_confused_shows_one_more_use_at_least() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Outrage|p2a: Incineroar",
            "|-damage|p2a: Incineroar|60/100",
            "|move|p2a: Incineroar|Confuse Ray|p1a: Garchomp",
            "|-start|p1a: Garchomp|confusion",
            "|",
            "|upkeep",
            "|turn|2",
            "|",
            "|-activate|p1a: Garchomp|confusion",
            "|move|p1a: Garchomp|Outrage|p2a: Incineroar|[from] lockedmove",
            "|-miss|p1a: Garchomp|p2a: Incineroar",
            "|",
            "|upkeep",
            "|turn|3",
        ],
    );
    assert!(!f.battle.mon(0, 0).volatiles.iter().any(|v| v.c == conds::LOCKEDMOVE));
    assert!(f.battle.t.drawn.iter().any(|d| (d.1, d.2) == (2, true)));
}

#[test]
fn smack_down_ends_a_bounce_being_charged() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p2a: Incineroar|Bounce||[still]",
            "|-prepare|p2a: Incineroar|Bounce",
            "|move|p1a: Garchomp|Smack Down|p2a: Incineroar",
            "|-damage|p2a: Incineroar|80/100",
            "|-start|p2a: Incineroar|Smack Down",
            "|",
            "|upkeep",
            "|turn|2",
        ],
    );
    let vols = &f.battle.mon(1, 0).volatiles;
    assert!(!vols.iter().any(|v| v.c == conds::TWOTURNMOVE));
    assert!(vols.iter().any(|v| v.c == conds::SMACKDOWN));
}

#[test]
fn a_charging_move_fired_at_once_that_breaks_a_substitute_keeps_no_charge() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Substitute|p1a: Garchomp",
            "|-start|p1a: Garchomp|Substitute",
            "|-damage|p1a: Garchomp|75/100",
            "|move|p2a: Incineroar|Solar Beam||[still]",
            "|-prepare|p2a: Incineroar|Solar Beam",
            "|-end|p1a: Garchomp|Substitute",
            "|",
            "|upkeep",
            "|turn|2",
        ],
    );
    assert!(!f.battle.mon(1, 0).volatiles.iter().any(|v| v.c == conds::TWOTURNMOVE));
}

#[test]
fn chilly_reception_keeps_its_state_from_the_turn_start() {
    let (_, s) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Confuse Ray|p2a: Incineroar",
            "|-start|p2a: Incineroar|confusion",
            "|-prepare|p2a: Incineroar|Chilly Reception|[premajor]",
            "|-activate|p2a: Incineroar|confusion",
            "|move|p2a: Incineroar|Chilly Reception|p2a: Incineroar",
            "|-weather|Snowscape",
            "|",
            "|switch|p2a: Dragonite|Dragonite, L50|100/100|[from] Chilly Reception",
            "|",
            "|upkeep",
            "|turn|2",
        ],
    );
    assert_eq!(dec(&s, 2).kind, Kind::MidReplace);
    let rec = s[2].record.as_ref().expect("the pivot replace record");
    let cs: Vec<Cond> = rec.mon(1, 0).volatiles.iter().map(|v| v.c).filter(|&c| c == conds::CHILLYRECEPTION || c == conds::CONFUSION).collect();
    assert_eq!(cs, vec![conds::CHILLYRECEPTION, conds::CONFUSION]);
}

#[test]
fn an_eject_button_knocked_off_sends_no_one_out() {
    let (_, s) = follow(
        PICKS,
        &[
            "|",
            "|move|p2a: Incineroar|Knock Off|p1b: Kingambit",
            "|-damage|p1b: Kingambit|65/100",
            "|-enditem|p1b: Kingambit|Eject Button|[from] move: Knock Off|[of] p2a: Incineroar",
            "|move|p2b: Sinistcha|Shadow Ball|p1a: Garchomp",
            "|-damage|p1a: Garchomp|0 fnt",
            "|faint|p1a: Garchomp",
            "|",
            "|upkeep",
            "|",
            "|switch|p1a: Dondozo|Dondozo, L50|100/100",
            "|turn|2",
        ],
    );
    assert_eq!(dec(&s, 2).kind, Kind::EndReplace);
    assert!(s[2].record.as_ref().expect("the replace record").t.leaving.is_empty());
}

#[test]
fn a_berry_flung_at_a_substitute_is_not_eaten() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Substitute|p1a: Garchomp",
            "|-start|p1a: Garchomp|Substitute",
            "|-damage|p1a: Garchomp|75/100",
            "|move|p2a: Incineroar|Fling|p1a: Garchomp",
            "|-activate|p1a: Garchomp|move: Substitute|[damage]",
            "|-enditem|p2a: Incineroar|Chople Berry|[from] move: Fling",
            "|move|p2b: Sinistcha|Fling|p1b: Kingambit",
            "|-damage|p1b: Kingambit|90/100",
            "|-enditem|p2b: Sinistcha|Pecha Berry|[from] move: Fling",
            "|",
            "|upkeep",
            "|turn|2",
        ],
    );
    assert!(!f.battle.mon(0, 0).t.ate_berry);
    assert!(f.battle.mon(0, 1).t.ate_berry);
}

#[test]
fn an_item_lost_before_unburden_was_given_starts_no_unburden() {
    let (f, _) = follow(
        PICKS,
        &[
            "|",
            "|move|p2a: Incineroar|Knock Off|p1a: Garchomp",
            "|-damage|p1a: Garchomp|80/100",
            "|-enditem|p1a: Garchomp|Choice Scarf|[from] move: Knock Off|[of] p2a: Incineroar",
            "|move|p2b: Sinistcha|Entrainment|p1a: Garchomp",
            "|-ability|p1a: Garchomp|Unburden|Rough Skin|[from] move: Entrainment|[of] p2b: Sinistcha",
            "|",
            "|upkeep",
            "|turn|2",
        ],
    );
    assert!(!f.battle.mon(0, 0).volatiles.iter().any(|v| v.c == conds::UNBURDEN));
}

#[test]
fn a_gem_used_keeps_its_state_to_the_turns_end() {
    let (_, s) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|U-turn|p2a: Incineroar",
            "|-enditem|p1a: Garchomp|Bug Gem|[from] gem",
            "|-damage|p2a: Incineroar|70/100",
            "|",
            "|switch|p1a: Dondozo|Dondozo, L50|100/100|[from] U-turn",
            "|",
            "|upkeep",
            "|turn|2",
        ],
    );
    assert_eq!(dec(&s, 2).kind, Kind::MidReplace);
    let rec = s[2].record.as_ref().expect("the pivot replace record");
    assert!(rec.mon(0, 0).volatiles.iter().any(|v| v.c == conds::GEM));
}

#[test]
fn a_protection_broken_by_the_users_ability_is_a_once_row_of_the_target() {
    let (f, s) = follow(
        PICKS,
        &[
            "|",
            "|move|p2b: Sinistcha|Protect|p2b: Sinistcha",
            "|-singleturn|p2b: Sinistcha|Protect",
            "|move|p1b: Kingambit|Iron Head|p2b: Sinistcha",
            "|-ability|p1b: Kingambit|Unseen Fist",
            "|-zbroken|p2b: Sinistcha",
            "|-damage|p2b: Sinistcha|90/100",
            "|",
            "|upkeep",
            "|turn|2",
        ],
    );
    let fist = ability_named("Unseen Fist").unwrap();
    let r = &s[1].rows;
    assert!(r.iter().any(|r| matches!(*r, Row::Ability { p: (0, 1), ab, .. } if ab == fist)));
    assert!(r.iter().any(|r| matches!(*r, Row::Once { p: Some((1, 1)), fx: Fx::Ability(ab), of: Some((0, 1)) } if ab == fist)));
    assert!(!r.iter().any(|r| matches!(*r, Row::Ability { p: (1, 1), .. })));
    assert_eq!(f.battle.mon(1, 1).ability, None);
}

#[test]
fn a_hidden_target_failure_read_as_a_substitutes_block_is_marked_for_last_turn() {
    let (f, s) = follow(
        PICKS,
        &[
            "|",
            "|move|p1a: Garchomp|Substitute|p1a: Garchomp",
            "|-start|p1a: Garchomp|Substitute",
            "|-damage|p1a: Garchomp|75/100",
            "|move|p2b: Sinistcha|Spore||[still]",
            "|-fail|p2b: Sinistcha",
            "|",
            "|upkeep",
            "|turn|2",
            "|",
            "|move|p2a: Incineroar|Spore||[still]",
            "|-fail|p2a: Incineroar|move: Spore",
            "|",
            "|upkeep",
            "|turn|3",
        ],
    );
    use cg_engine::sim::state::MoveResult;
    let rec = s[2].record.as_ref().expect("turn 2's record");
    assert_eq!(rec.turn, 2);
    assert!(rec.mon(1, 1).t.last_sub_read);
    assert_eq!(rec.mon(1, 1).t.last_result, MoveResult::True);
    // cleared at the next turn's end; a failure that names its move is no Substitute's block
    assert!(!f.battle.mon(1, 1).t.last_sub_read);
    assert!(!f.battle.mon(1, 0).t.last_sub_read);
}
