//! The reveals the Follower keeps (`MonRecord.shown`, `DBattle.items_moved`, `DBattle.unlisted_item_lines`)
//! and the reveal test `excluded`, on made-up line lists.

use cg_engine::sim::data::*;
use cg_engine::sim::MonSpec;
use ingest::follow::{ability_named, item_named, move_named, species_named, DBattle, Follower, ItemState, MonRecord};
use ingest::line::parse;
use ingest::reveal::{check, excluded, items_free, Miss};

const P1: [&str; 6] = ["Garchomp", "Kingambit", "Gholdengo", "Pawmot", "Dondozo", "Tatsugiri"];
const P2: [&str; 6] = ["Incineroar", "Sinistcha", "Dragonite", "Talonflame", "Pelipper", "Gengar"];
/// p1 leads Garchomp and Kingambit with Dondozo and Tatsugiri behind; p2 leads Incineroar and Sinistcha with
/// Dragonite and Talonflame behind.
const PICKS: [[u8; 4]; 2] = [[0, 1, 4, 5], [0, 1, 2, 3]];

fn mv(n: &str) -> MoveId {
    move_named(n).unwrap_or_else(|| panic!("no move {}", n))
}
fn it(n: &str) -> ItemId {
    item_named(n).unwrap_or_else(|| panic!("no item {}", n))
}
fn ab(n: &str) -> AbilityId {
    ability_named(n).unwrap_or_else(|| panic!("no ability {}", n))
}

/// A build: species, ability, item and moves.
fn spec(sp: &str, a: &str, i: &str, ms: &[&str]) -> MonSpec {
    let mut moves = [MoveId::NONE; 4];
    for (k, m) in ms.iter().enumerate() {
        moves[k] = mv(m);
    }
    MonSpec { species: species_named(sp).unwrap(), ability: ab(a), item: it(i), moves, nmoves: ms.len() as u8, nature: 0, evs: [0; 6], gender: 0 }
}

fn head(rosters: [[&str; 6]; 2], picks: &[[u8; 4]; 2], sheets: &[&str]) -> Vec<String> {
    let mut t = Vec::new();
    for (i, roster) in rosters.iter().enumerate() {
        for sp in roster {
            t.push(format!("|poke|p{}|{}, L50|", i + 1, sp));
        }
    }
    t.extend(sheets.iter().map(|s| s.to_string()));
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

/// The record after the whole log, on the given rosters.
fn read_with(rosters: [[&str; 6]; 2], sheets: &[&str], body: &[&str]) -> DBattle {
    let mut f = Follower::new(PICKS);
    for t in head(rosters, &PICKS, sheets).iter().map(String::as_str).chain(body.iter().copied()) {
        let l = parse(t).unwrap_or_else(|e| panic!("{}: {}", t, e));
        f.feed(&l).unwrap_or_else(|e| panic!("{}: {:?}", t, e));
    }
    f.finish().unwrap();
    f.battle
}

fn read(body: &[&str]) -> DBattle {
    read_with([P1, P2], &[], body)
}

fn mon(b: &DBattle, side: usize, r: usize) -> &MonRecord {
    b.mon(side, r)
}

/// A turn's lines closed by its end.
fn turn(n: u32, lines: &[&'static str]) -> Vec<&'static str> {
    let mut v = vec!["|"];
    v.extend_from_slice(lines);
    v.push("|");
    v.push("|upkeep");
    v.push(Box::leak(format!("|turn|{}", n + 1).into_boxed_str()));
    v
}

// ------------------------------------------------------------------------------------------------- moves

#[test]
fn own_moves_are_shown_once_and_struggle_never() {
    let mut body = turn(1, &["|move|p1a: Garchomp|Dragon Claw|p2a: Incineroar", "|-damage|p2a: Incineroar|60/100"]);
    body.extend(turn(2, &["|move|p1a: Garchomp|Dragon Claw|p2a: Incineroar", "|-damage|p2a: Incineroar|20/100"]));
    body.extend(turn(3, &["|move|p1a: Garchomp|Struggle|p2a: Incineroar", "|-damage|p2a: Incineroar|10/100"]));
    let b = read(&body);
    assert_eq!(mon(&b, 0, 0).shown.moves, vec![mv("Dragon Claw")]);
    let c = spec("Garchomp", "Rough Skin", "Life Orb", &["Dragon Claw", "Earthquake", "Protect", "Rock Slide"]);
    assert_eq!(excluded(mon(&b, 0, 0), &c, false), None);
    let without = spec("Garchomp", "Rough Skin", "Life Orb", &["Earthquake", "Protect", "Rock Slide", "Swords Dance"]);
    assert_eq!(excluded(mon(&b, 0, 0), &without, false), Some(Miss::Move));
}

/// A called move is not a reveal (only the caller is).
#[test]
fn a_called_move_is_not_shown() {
    let body = turn(
        1,
        &[
            "|move|p1a: Garchomp|Copycat|p1a: Garchomp",
            "|move|p1a: Garchomp|Fake Out|p2a: Incineroar|[from] move: Copycat",
            "|-damage|p2a: Incineroar|90/100",
        ],
    );
    let b = read(&body);
    assert_eq!(mon(&b, 0, 0).shown.moves, vec![mv("Copycat")]);
    let c = spec("Garchomp", "Rough Skin", "Life Orb", &["Copycat", "Earthquake", "Protect", "Rock Slide"]);
    assert_eq!(excluded(mon(&b, 0, 0), &c, false), None);
}

/// Moves used while transformed are the target's.
#[test]
fn moves_after_transform_are_not_shown() {
    let rosters = [P1, ["Ditto", "Sinistcha", "Dragonite", "Talonflame", "Pelipper", "Gengar"]];
    let mut body = turn(1, &["|move|p2a: Ditto|Transform|p1a: Garchomp", "|-transform|p2a: Ditto|p1a: Garchomp"]);
    body.extend(turn(2, &["|move|p2a: Ditto|Dragon Claw|p1b: Kingambit", "|-damage|p1b: Kingambit|80/100"]));
    let b = read_with(rosters, &[], &body);
    assert_eq!(mon(&b, 1, 0).shown.moves, vec![mv("Transform")]);
    let c = spec("Ditto", "Imposter", "Choice Scarf", &["Transform"]);
    assert_eq!(excluded(mon(&b, 1, 0), &c, false), None);
}

/// Sleep Talk's called move is not shown.
#[test]
fn sleep_talk_calls_are_not_shown() {
    let mut body = turn(1, &["|move|p2a: Incineroar|Spore|p1a: Garchomp", "|-status|p1a: Garchomp|slp"]);
    body.extend(turn(
        2,
        &[
            "|cant|p1a: Garchomp|slp",
            "|move|p1a: Garchomp|Sleep Talk|p1a: Garchomp",
            "|move|p1a: Garchomp|Dragon Claw|p2a: Incineroar|[from] move: Sleep Talk",
            "|-damage|p2a: Incineroar|70/100",
        ],
    ));
    let b = read(&body);
    assert_eq!(mon(&b, 0, 0).shown.moves, vec![mv("Sleep Talk")]);
    let c = spec("Garchomp", "Rough Skin", "Life Orb", &["Sleep Talk", "Earthquake", "Rest", "Rock Slide"]);
    assert_eq!(excluded(mon(&b, 0, 0), &c, false), None);
}

/// A charging move called by Copycat is not shown by its charge or by its second line.
#[test]
fn a_called_charging_move_is_not_shown() {
    let mut body = turn(
        1,
        &[
            "|move|p1a: Garchomp|Copycat|p1a: Garchomp",
            "|move|p1a: Garchomp|Solar Beam||[from] move: Copycat|[still]",
            "|-prepare|p1a: Garchomp|Solar Beam",
        ],
    );
    body.extend(turn(2, &["|move|p1a: Garchomp|Solar Beam|p2a: Incineroar", "|-damage|p2a: Incineroar|70/100"]));
    let b = read(&body);
    assert_eq!(mon(&b, 0, 0).shown.moves, vec![mv("Copycat")]);
}

#[test]
fn an_own_charging_move_is_shown() {
    let mut body = turn(1, &["|move|p1a: Garchomp|Solar Beam||[still]", "|-prepare|p1a: Garchomp|Solar Beam"]);
    body.extend(turn(2, &["|move|p1a: Garchomp|Solar Beam|p2a: Incineroar", "|-damage|p2a: Incineroar|70/100"]));
    let b = read(&body);
    assert_eq!(mon(&b, 0, 0).shown.moves, vec![mv("Solar Beam")]);
}

/// The `cant` line of a Pokémon's own asked choice names its own move.
#[test]
fn a_cant_line_of_its_own_choice_shows_the_move() {
    let body = turn(1, &["|move|p1a: Garchomp|Taunt|p2a: Incineroar", "|-start|p2a: Incineroar|move: Taunt", "|cant|p2a: Incineroar|move: Taunt|Parting Shot"]);
    let b = read(&body);
    assert_eq!(mon(&b, 1, 0).shown.moves, vec![mv("Parting Shot")]);
}

/// A `cant` line after another's dance move this turn may be Dancer's copy.
#[test]
fn a_cant_line_after_a_dance_move_shows_nothing() {
    let body = turn(
        1,
        &[
            "|move|p1a: Garchomp|Swords Dance|p1a: Garchomp",
            "|-boost|p1a: Garchomp|atk|2",
            "|cant|p2a: Incineroar|move: Taunt|Swords Dance",
        ],
    );
    let b = read(&body);
    assert!(mon(&b, 1, 0).shown.moves.is_empty());
    let c = spec("Incineroar", "Intimidate", "Sitrus Berry", &["Fake Out", "Parting Shot", "Flare Blitz", "Knock Off"]);
    assert_eq!(excluded(mon(&b, 1, 0), &c, false), None);
}

/// A taunted Transform user's `cant` line names the target's move.
#[test]
fn a_transformed_cant_line_shows_nothing() {
    let rosters = [P1, ["Ditto", "Sinistcha", "Dragonite", "Talonflame", "Pelipper", "Gengar"]];
    let mut body = turn(1, &["|move|p2a: Ditto|Transform|p1a: Garchomp", "|-transform|p2a: Ditto|p1a: Garchomp"]);
    body.extend(turn(
        2,
        &["|move|p1b: Kingambit|Taunt|p2a: Ditto", "|-start|p2a: Ditto|move: Taunt", "|cant|p2a: Ditto|move: Taunt|Swords Dance"],
    ));
    let b = read_with(rosters, &[], &body);
    assert_eq!(mon(&b, 1, 0).shown.moves, vec![mv("Transform")]);
    assert_eq!(excluded(mon(&b, 1, 0), &spec("Ditto", "Imposter", "Choice Scarf", &["Transform"]), false), None);
}

/// A `cant` line with another Pokémon's `[of]` (Armor Tail) stops that one's move: nothing is shown.
#[test]
fn a_cant_line_of_another_shows_nothing() {
    let body = turn(1, &["|cant|p2a: Incineroar|ability: Armor Tail|Fake Out|[of] p1b: Kingambit"]);
    let b = read(&body);
    assert!(mon(&b, 1, 0).shown.moves.is_empty());
}

// ------------------------------------------------------------------------------------------------- items

#[test]
fn items_named_by_a_cause_go_to_their_holder() {
    let body = turn(
        1,
        &[
            "|move|p2a: Incineroar|Flare Blitz|p1a: Garchomp",
            "|-damage|p1a: Garchomp|50/100",
            "|-damage|p2a: Incineroar|85/100|[from] item: Rocky Helmet|[of] p1a: Garchomp",
            "|move|p1b: Kingambit|Kowtow Cleave|p2b: Sinistcha",
            "|-damage|p2b: Sinistcha|60/100",
            "|-damage|p1b: Kingambit|90/100|[from] item: Life Orb",
            "|",
            "|-heal|p2b: Sinistcha|66/100|[from] item: Leftovers",
            "|-status|p2a: Incineroar|brn|[from] item: Flame Orb",
            "|upkeep",
            "|turn|2",
        ],
    );
    let b = read(&body);
    assert_eq!(mon(&b, 0, 0).shown.item_cause, Some(it("Rocky Helmet")));
    assert_eq!(mon(&b, 1, 0).shown.item_cause, Some(it("Flame Orb")));
    assert_eq!(mon(&b, 0, 1).shown.item_cause, Some(it("Life Orb")));
    assert_eq!(mon(&b, 1, 1).shown.item_cause, Some(it("Leftovers")));
    assert!(!b.items_moved);
    let c = spec("Sinistcha", "Hospitality", "Sitrus Berry", &["Matcha Gotcha", "Rage Powder", "Trick Room", "Protect"]);
    assert_eq!(excluded(mon(&b, 1, 1), &c, false), Some(Miss::Item));
    assert_eq!(excluded(mon(&b, 1, 1), &c, true), None);
}

/// Shell Bell's `[of]` names the Pokémon hit; the holder is the line's own.
#[test]
fn shell_bell_is_its_user_s() {
    let body = turn(
        1,
        &[
            "|move|p1a: Garchomp|Dragon Claw|p2a: Incineroar",
            "|-damage|p2a: Incineroar|60/100",
            "|-heal|p1a: Garchomp|100/100|[from] item: Shell Bell|[of] p2a: Incineroar",
        ],
    );
    let b = read(&body);
    assert_eq!(mon(&b, 0, 0).shown.item_cause, Some(it("Shell Bell")));
    assert_eq!(mon(&b, 1, 0).shown.item_cause, None);
}

#[test]
fn a_berry_named_by_a_cause_is_not_attributed() {
    let body = turn(
        1,
        &[
            "|move|p1a: Garchomp|Dragon Claw|p2a: Incineroar",
            "|-damage|p2a: Incineroar|40/100",
            "|-heal|p2a: Incineroar|65/100|[from] item: Sitrus Berry",
        ],
    );
    let b = read(&body);
    assert_eq!(mon(&b, 1, 0).shown.item_cause, None);
}

#[test]
fn boosts_and_status_items_are_their_own() {
    let body = turn(
        1,
        &[
            "|move|p1a: Garchomp|Dragon Claw|p2a: Incineroar",
            "|-damage|p2a: Incineroar|40/100",
            "|-enditem|p2a: Incineroar|Weakness Policy",
            "|-boost|p2a: Incineroar|atk|2|[from] item: Weakness Policy",
        ],
    );
    let b = read(&body);
    assert_eq!(mon(&b, 1, 0).item, ItemState::Gone(it("Weakness Policy")));
    assert_eq!(mon(&b, 1, 0).shown.item_cause, Some(it("Weakness Policy")));
    assert!(!b.items_moved);
}

/// After an item moved, the item test is off and the receiver passes.
#[test]
fn trick_turns_the_item_test_off() {
    let body = turn(
        1,
        &[
            "|move|p1a: Garchomp|Trick|p2a: Incineroar",
            "|-activate|p1a: Garchomp|move: Trick|[of] p2a: Incineroar",
            "|-item|p2a: Incineroar|Choice Scarf|[from] move: Trick",
            "|-item|p1a: Garchomp|Sitrus Berry|[from] move: Trick",
        ],
    );
    let b = read(&body);
    assert!(b.items_moved);
    let inc = spec("Incineroar", "Intimidate", "Sitrus Berry", &["Fake Out", "Parting Shot", "Flare Blitz", "Knock Off"]);
    assert_eq!(mon(&b, 1, 0).item, ItemState::Held(it("Choice Scarf")));
    assert_eq!(excluded(mon(&b, 1, 0), &inc, false), Some(Miss::Item));
    assert_eq!(excluded(mon(&b, 1, 0), &inc, true), None);
    let ours = [spec("Garchomp", "Rough Skin", "Choice Scarf", &["Trick", "Earthquake", "Dragon Claw", "Rock Slide"]); 6];
    assert!(items_free(&b, &ours, PICKS[0], 0));
}

/// A Trick called by Copycat raises the flag from its `-item` line's cause, though Trick is
/// not among the receiver's shown moves.
#[test]
fn a_called_trick_turns_the_item_test_off() {
    let body = turn(
        1,
        &[
            "|move|p1a: Garchomp|Copycat|p1a: Garchomp",
            "|move|p1a: Garchomp|Trick|p2a: Incineroar|[from] move: Copycat",
            "|-activate|p1a: Garchomp|move: Trick|[of] p2a: Incineroar",
            "|-item|p2a: Incineroar|Choice Scarf|[from] move: Trick",
            "|-item|p1a: Garchomp|Sitrus Berry|[from] move: Trick",
        ],
    );
    let b = read(&body);
    assert_eq!(mon(&b, 0, 0).shown.moves, vec![mv("Copycat")]);
    assert!(b.items_moved);
    // the receiver's true build, seen by the other seat whose sheet has no mover
    let chomp = spec("Garchomp", "Rough Skin", "Choice Scarf", &["Copycat", "Earthquake", "Dragon Claw", "Rock Slide"]);
    let ours = [spec("Incineroar", "Intimidate", "Sitrus Berry", &["Fake Out", "Parting Shot", "Flare Blitz", "Protect"]); 6];
    let free = items_free(&b, &ours, PICKS[1], 1);
    assert!(free);
    assert_eq!(excluded(mon(&b, 0, 0), &chomp, free), None);
}

/// Pickpocket and Magician take an item; Symbiosis passes one on.
#[test]
fn takers_and_symbiosis_turn_the_item_test_off() {
    for cause in ["ability: Pickpocket", "ability: Magician"] {
        let l: &'static str = Box::leak(format!("|-item|p2a: Incineroar|Life Orb|[from] {}|[of] p1a: Garchomp", cause).into_boxed_str());
        let body = turn(1, &["|move|p1a: Garchomp|Dragon Claw|p2a: Incineroar", "|-damage|p2a: Incineroar|60/100", l]);
        let b = read(&body);
        assert!(b.items_moved, "{}", cause);
        assert!(b.unlisted_item_lines.is_empty());
    }
    let body = turn(
        1,
        &[
            "|move|p1a: Garchomp|Dragon Claw|p2a: Incineroar",
            "|-damage|p2a: Incineroar|40/100",
            "|-enditem|p2a: Incineroar|Sitrus Berry|[eat]",
            "|-heal|p2a: Incineroar|65/100|[from] item: Sitrus Berry",
            "|-activate|p2b: Sinistcha|ability: Symbiosis|Leftovers|[of] p2a: Incineroar",
        ],
    );
    let b = read(&body);
    assert!(b.items_moved);
    assert_eq!(mon(&b, 1, 0).item, ItemState::Held(it("Leftovers")));
    assert_eq!(mon(&b, 1, 1).item, ItemState::Gone(it("Leftovers")));
}

/// An item line whose cause is not on the table is counted and turns the test off.
#[test]
fn an_unlisted_item_cause_is_counted() {
    let body = turn(
        1,
        &[
            "|-item|p2a: Incineroar|Leftovers|[from] ability: Ball Fetch",
            "|-enditem|p2b: Sinistcha|Leftovers|[from] ability: Ball Fetch",
            "|-enditem|p1a: Garchomp|Leftovers|[from] ability: Ball Fetch",
        ],
    );
    let b = read(&body);
    assert!(b.items_moved);
    assert_eq!(b.unlisted_item_lines, vec![("-item ability: Ball Fetch".to_string(), 1), ("-enditem ability: Ball Fetch".to_string(), 2)]);
}

/// The check counts an unlisted item line read after the last decision's record (the game's last turn).
#[test]
fn the_check_counts_unlisted_item_lines_of_the_last_turn() {
    let mut text = head([P1, P2], &PICKS, &[]);
    for l in ["|", "|-item|p2a: Incineroar|Leftovers|[from] ability: Ball Fetch", "|move|p1a: Garchomp|Dragon Claw|p2a: Incineroar", "|-damage|p2a: Incineroar|60/100", "|win|p1"] {
        text.push(l.to_string());
    }
    let lines: Vec<_> = text.iter().map(|t| parse(t).unwrap_or_else(|e| panic!("{}: {}", t, e))).collect();
    let mut f = Follower::new(PICKS);
    for l in &lines {
        f.feed(l).unwrap_or_else(|e| panic!("{:?}: {:?}", l, e));
    }
    f.finish().unwrap();
    let steps = f.take_steps();
    assert!(steps.iter().any(|s| s.record.is_some()));
    let t0 = P1.map(|s| spec(s, "Pressure", "Life Orb", &["Dragon Claw", "Protect"]));
    let t1 = P2.map(|s| spec(s, "Pressure", "Leftovers", &["Protect"]));
    let c = check::game(&steps, &lines, [&t0[..], &t1[..]], &PICKS, "game", 3);
    assert_eq!(c.unlisted.get("-item ability: Ball Fetch"), Some(&1));
    let (out, bad) = check::report(&c, 0);
    assert_eq!(bad, 0);
    assert!(out.iter().any(|l| l.starts_with("REVEALS item lines whose cause is not on the reader's table 1")));
}

#[test]
fn listed_item_lines_that_keep_items_leave_the_test_on() {
    let body = turn(
        1,
        &[
            "|-item|p2a: Incineroar|Choice Scarf|[from] ability: Frisk|[of] p1a: Garchomp",
            "|move|p1a: Garchomp|Dragon Claw|p2b: Sinistcha",
            "|-damage|p2b: Sinistcha|40/100",
            "|-enditem|p2b: Sinistcha|Sitrus Berry|[eat]",
            "|-enditem|p1b: Kingambit|Normal Gem|[from] gem|[move] Extreme Speed",
        ],
    );
    let b = read(&body);
    assert!(!b.items_moved);
    assert!(b.unlisted_item_lines.is_empty());
    assert_eq!(mon(&b, 1, 0).item, ItemState::Held(it("Choice Scarf")));
}

#[test]
fn knock_off_turns_the_item_test_off() {
    let body = turn(
        1,
        &[
            "|move|p2a: Incineroar|Knock Off|p1a: Garchomp",
            "|-damage|p1a: Garchomp|60/100",
            "|-enditem|p1a: Garchomp|Life Orb|[from] move: Knock Off|[of] p2a: Incineroar",
        ],
    );
    let b = read(&body);
    assert!(b.items_moved);
    assert_eq!(mon(&b, 0, 0).item, ItemState::Gone(it("Life Orb")));
}

// ------------------------------------------------------------------------------------------------- abilities

#[test]
fn an_announced_ability_is_the_base_one() {
    let body = turn(1, &["|-ability|p2a: Incineroar|Intimidate|boost", "|-unboost|p1a: Garchomp|atk|1"]);
    let b = read(&body);
    assert_eq!(mon(&b, 1, 0).shown.ability, Some(ab("Intimidate")));
    let c = spec("Incineroar", "Blaze", "Sitrus Berry", &["Fake Out", "Parting Shot", "Flare Blitz", "Knock Off"]);
    assert_eq!(excluded(mon(&b, 1, 0), &c, false), Some(Miss::Ability));
}

/// A Trace copy: its own ability is Trace, never the copied one.
#[test]
fn a_traced_ability_is_not_the_base_one() {
    let rosters = [["Gardevoir", "Kingambit", "Gholdengo", "Pawmot", "Dondozo", "Tatsugiri"], P2];
    let body = turn(1, &["|-ability|p1a: Gardevoir|Intimidate|Trace|[from] ability: Trace|[of] p2a: Incineroar", "|-ability|p1a: Gardevoir|Intimidate|boost"]);
    let b = read_with(rosters, &[], &body);
    assert_eq!(mon(&b, 0, 0).shown.ability, Some(ab("Trace")));
}

/// A change by a move: the ability before it is the base one, the new one never.
#[test]
fn a_changed_ability_keeps_the_one_before() {
    let body = turn(1, &["|move|p1a: Garchomp|Entrainment|p2a: Incineroar", "|-ability|p2a: Incineroar|Rough Skin|Intimidate|[from] move: Entrainment|[of] p1a: Garchomp"]);
    let b = read(&body);
    assert_eq!(mon(&b, 1, 0).shown.ability, Some(ab("Intimidate")));
    // a copy by a move whose line names no ability before: nothing, now or later in the same stay
    let body = turn(
        1,
        &["|move|p2a: Incineroar|Role Play|p1a: Garchomp", "|-ability|p2a: Incineroar|Rough Skin|[from] move: Role Play|[of] p1a: Garchomp", "|-ability|p2a: Incineroar|Rough Skin"],
    );
    let b = read(&body);
    assert_eq!(mon(&b, 1, 0).shown.ability, None);
}

/// p1 leads Incineroar; p2 leads Gyarados (Intimidate or Moxie), so a swapped ability is one its species can have.
const SWAP1: [&str; 6] = ["Incineroar", "Kingambit", "Gholdengo", "Pawmot", "Dondozo", "Tatsugiri"];
const SWAP2: [&str; 6] = ["Gyarados", "Sinistcha", "Dragonite", "Talonflame", "Pelipper", "Gengar"];

fn gyarados(a: &str) -> MonSpec {
    spec("Gyarados", a, "Sitrus Berry", &["Waterfall", "Dragon Dance", "Protect", "Ice Fang"])
}

/// After Skill Swap the swapped ability shown again is not the base one, though its species can have it.
#[test]
fn an_ability_shown_again_after_skill_swap_is_not_the_base_one() {
    let body = turn(1, &["|move|p1a: Incineroar|Skill Swap|p2a: Gyarados", "|-activate|p1a: Incineroar|Skill Swap|Moxie|Intimidate|[of] p2a: Gyarados"]);
    let mut body = body;
    body.extend(turn(2, &["|-ability|p2a: Gyarados|Intimidate|boost", "|-unboost|p1a: Incineroar|atk|1"]));
    let b = read_with([SWAP1, SWAP2], &[], &body);
    assert_eq!(mon(&b, 1, 0).shown.ability, None);
    assert_eq!(excluded(mon(&b, 1, 0), &gyarados("Moxie"), false), None);
}

/// After a copy by a move whose line names no ability before, the copy shown again is not the base one.
#[test]
fn an_ability_shown_again_after_a_copy_by_a_move_is_not_the_base_one() {
    let body = turn(
        1,
        &["|move|p1a: Incineroar|Entrainment|p2a: Gyarados", "|-ability|p2a: Gyarados|Intimidate|[from] move: Entrainment", "|-ability|p2a: Gyarados|Intimidate|boost", "|-unboost|p1a: Incineroar|atk|1"],
    );
    let b = read_with([SWAP1, SWAP2], &[], &body);
    assert_eq!(mon(&b, 1, 0).shown.ability, None);
    assert_eq!(excluded(mon(&b, 1, 0), &gyarados("Moxie"), false), None);
}

/// An ability its species cannot have is never taken as its base one (a change the reader did not see).
#[test]
fn an_ability_its_species_cannot_have_is_not_the_base_one() {
    let body = turn(1, &["|-ability|p2a: Incineroar|Rough Skin"]);
    let b = read(&body);
    assert_eq!(mon(&b, 1, 0).shown.ability, None);
    let c = spec("Incineroar", "Intimidate", "Sitrus Berry", &["Fake Out", "Parting Shot", "Flare Blitz", "Knock Off"]);
    assert_eq!(excluded(mon(&b, 1, 0), &c, false), None);
}

/// Mummy and Lingering Aroma name the ability they replace: that one is the base, the new one never.
#[test]
fn a_spread_ability_keeps_the_one_before() {
    for holder in ["Mummy", "Lingering Aroma"] {
        let first: &'static str = Box::leak(format!("|-activate|p2a: Incineroar|ability: {}|p1a: Garchomp|[ability] Rough Skin", holder).into_boxed_str());
        let again: &'static str = Box::leak(format!("|-activate|p1a: Garchomp|ability: {}|p2b: Sinistcha|[ability] Hospitality", holder).into_boxed_str());
        let mut body = turn(1, &["|move|p1a: Garchomp|Dragon Claw|p2a: Incineroar", "|-damage|p2a: Incineroar|60/100", first]);
        body.extend(turn(2, &["|move|p2b: Sinistcha|Matcha Gotcha|p1a: Garchomp", "|-damage|p1a: Garchomp|80/100", again]));
        let b = read(&body);
        assert_eq!(mon(&b, 0, 0).shown.ability, Some(ab("Rough Skin")), "{}", holder);
        assert_eq!(mon(&b, 1, 1).shown.ability, Some(ab("Hospitality")), "{}", holder);
        let chomp = spec("Garchomp", "Rough Skin", "Life Orb", &["Dragon Claw", "Earthquake", "Protect", "Rock Slide"]);
        assert_eq!(excluded(mon(&b, 0, 0), &chomp, false), None, "{}", holder);
    }
}

/// A Mega form's own ability is not its base ability, also after it comes in again.
#[test]
fn a_mega_form_ability_is_not_the_base_one() {
    let rosters = [P1, ["Medicham", "Sinistcha", "Dragonite", "Talonflame", "Pelipper", "Gengar"]];
    let mut body = turn(
        1,
        &["|detailschange|p2a: Medicham|Medicham-Mega, L50", "|-mega|p2a: Medicham|Medicham|Medichamite", "|-ability|p2a: Medicham|Pure Power"],
    );
    body.extend(turn(2, &["|switch|p2a: Dragonite|Dragonite, L50|100/100"]));
    body.extend(turn(3, &["|switch|p2a: Medicham|Medicham-Mega, L50|100/100", "|-ability|p2a: Medicham|Pure Power"]));
    let b = read_with(rosters, &[], &body);
    assert!(mon(&b, 1, 0).mega);
    assert_eq!(mon(&b, 1, 0).shown.ability, None);
    let c = spec("Medicham", "Telepathy", "Medichamite", &["Fake Out", "Close Combat", "Zen Headbutt", "Bullet Punch"]);
    assert_eq!(excluded(mon(&b, 1, 0), &c, false), None);
}

/// The Mega Stone test compares with the stone of the form, whatever `free` says.
#[test]
fn the_mega_stone_rule_reads_the_form() {
    let rosters = [P1, ["Medicham", "Sinistcha", "Dragonite", "Talonflame", "Pelipper", "Gengar"]];
    let body = turn(1, &["|detailschange|p2a: Medicham|Medicham-Mega, L50", "|-mega|p2a: Medicham|Medicham|Medichamite"]);
    let mut b = read_with(rosters, &[], &body);
    let stone = spec("Medicham", "Pure Power", "Medichamite", &["Fake Out", "Close Combat", "Zen Headbutt", "Bullet Punch"]);
    let other = spec("Medicham", "Pure Power", "Leftovers", &["Fake Out", "Close Combat", "Zen Headbutt", "Bullet Punch"]);
    assert_eq!(excluded(mon(&b, 1, 0), &stone, false), None);
    assert_eq!(excluded(mon(&b, 1, 0), &other, true), Some(Miss::MegaStone));
    // the stone read from the form, not from the item the record holds
    b.sides[1].mons[0].item = ItemState::Unknown;
    assert_eq!(excluded(mon(&b, 1, 0), &other, true), Some(Miss::MegaStone));
    assert_eq!(excluded(mon(&b, 1, 0), &stone, true), None);
}

// ------------------------------------------------------------------------------------------------- the test

#[test]
fn the_first_rejection_wins_and_an_unseen_member_passes() {
    let mut m = MonRecord { species: species_named("Garchomp").unwrap(), form: species_named("Garchomp").unwrap(), ..Default::default() };
    let c = spec("Garchomp", "Rough Skin", "Life Orb", &["Dragon Claw", "Earthquake", "Protect", "Rock Slide"]);
    assert_eq!(excluded(&m, &c, false), None);
    m.shown.ability = Some(ab("Sand Veil"));
    assert_eq!(excluded(&m, &c, false), Some(Miss::Ability));
    m.shown.item_cause = Some(it("Leftovers"));
    assert_eq!(excluded(&m, &c, false), Some(Miss::Item));
    assert_eq!(excluded(&m, &c, true), Some(Miss::Ability));
    // the record's item comes before the cause tag's
    m.item = ItemState::Gone(it("Life Orb"));
    assert_eq!(excluded(&m, &c, false), Some(Miss::Ability));
    m.shown.moves.push(mv("Swords Dance"));
    assert_eq!(excluded(&m, &c, false), Some(Miss::Move));
}

#[test]
fn items_free_reads_the_flag_their_movers_and_our_four() {
    let b = read(&turn(1, &["|move|p1a: Garchomp|Dragon Claw|p2a: Incineroar", "|-damage|p2a: Incineroar|60/100"]));
    let plain = spec("Garchomp", "Rough Skin", "Life Orb", &["Dragon Claw", "Earthquake", "Protect", "Rock Slide"]);
    let mut ours = [plain; 6];
    assert!(!items_free(&b, &ours, PICKS[1], 1));
    // a mover on our sheet but not among our four
    ours[5] = spec("Garchomp", "Rough Skin", "Life Orb", &["Knock Off", "Earthquake", "Protect", "Rock Slide"]);
    assert!(!items_free(&b, &ours, PICKS[1], 1));
    // among our four
    assert!(items_free(&b, &ours, [0, 1, 2, 5], 1));
    // an item ability shown on their side
    let mut b2 = b.clone();
    b2.sides[0].mons[0].shown.ability = Some(ab("Pickpocket"));
    assert!(items_free(&b2, &[plain; 6], PICKS[1], 1));
    // an item move shown on their side
    let mut b3 = b.clone();
    b3.sides[0].mons[1].shown.moves.push(mv("Knock Off"));
    assert!(items_free(&b3, &[plain; 6], PICKS[1], 1));
    // the flag
    let mut b4 = b;
    b4.items_moved = true;
    assert!(items_free(&b4, &[plain; 6], PICKS[1], 1));
}

/// An open team sheet line is never read: the record is the same without it.
#[test]
fn a_showteam_line_is_not_read() {
    let body = turn(1, &["|move|p1a: Garchomp|Dragon Claw|p2a: Incineroar", "|-damage|p2a: Incineroar|60/100"]);
    let sheet = "|showteam|p2|Incineroar||Sitrus Berry|Intimidate|FakeOut,PartingShot,FlareBlitz,KnockOff||||||";
    let with = read_with([P1, P2], &[sheet], &body);
    let without = read_with([P1, P2], &[], &body);
    assert_eq!(format!("{:?}", with), format!("{:?}", without));
}
