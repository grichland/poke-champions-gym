//! The guessed side: `check_guess` field by field, `build_sheets` against `build` on full sheets, and the three
//! wrong guesses of `guess::check` on made-up line lists.

use cg_engine::sim::data::*;
use cg_engine::sim::MonSpec;
use ingest::build::build;
use ingest::diff::all_diffs;
use ingest::follow::{ability_named, item_named, move_named, species_named, DBattle, Follower, Step};
use ingest::guess::check::{self, variant, Alternatives, Plain, Variant};
use ingest::guess::{build_sheets, build_sheets_listed, check_guess, Field, Guess, Rejected, Sheet};
use ingest::line::parse;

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

/// A build: species, ability, item, moves and gender (0 none, 1 M, 2 F).
fn spec(sp: &str, a: &str, i: &str, ms: &[&str], gender: u8) -> MonSpec {
    let mut moves = [MoveId::NONE; 4];
    for (k, m) in ms.iter().enumerate() {
        moves[k] = mv(m);
    }
    let nature = nature_from_id("adamant").unwrap();
    MonSpec { species: species_named(sp).unwrap(), ability: ab(a), item: it(i), moves, nmoves: ms.len() as u8, nature, evs: [2, 32, 0, 0, 0, 32], gender }
}

fn sheet1() -> [MonSpec; 6] {
    [
        spec("Garchomp", "Rough Skin", "Life Orb", &["Dragon Claw", "Earthquake", "Protect", "Rock Slide"], 1),
        spec("Kingambit", "Defiant", "Black Glasses", &["Kowtow Cleave", "Sucker Punch", "Iron Head", "Protect"], 2),
        spec("Gholdengo", "Good as Gold", "Choice Specs", &["Make It Rain", "Shadow Ball", "Nasty Plot", "Protect"], 0),
        spec("Pawmot", "Iron Fist", "Focus Sash", &["Double Shock", "Close Combat", "Fake Out", "Protect"], 1),
        spec("Dondozo", "Oblivious", "Leftovers", &["Wave Crash", "Order Up", "Protect", "Earthquake"], 2),
        spec("Tatsugiri", "Storm Drain", "Mystic Water", &["Draco Meteor", "Muddy Water", "Protect", "Icy Wind"], 1),
    ]
}

fn sheet2() -> [MonSpec; 6] {
    [
        spec("Incineroar", "Blaze", "Sitrus Berry", &["Fake Out", "Flare Blitz", "Will-O-Wisp", "Parting Shot"], 1),
        spec("Sinistcha", "Heatproof", "Rocky Helmet", &["Matcha Gotcha", "Rage Powder", "Trick Room", "Protect"], 0),
        spec("Dragonite", "Inner Focus", "Choice Band", &["Extreme Speed", "Outrage", "Iron Head", "Fire Punch"], 2),
        spec("Talonflame", "Flame Body", "Sharp Beak", &["Brave Bird", "Tailwind", "Protect", "Will-O-Wisp"], 1),
        spec("Pelipper", "Keen Eye", "Damp Rock", &["Hurricane", "Scald", "Protect", "U-turn"], 2),
        spec("Gengar", "Cursed Body", "Spell Tag", &["Shadow Ball", "Sludge Bomb", "Protect", "Icy Wind"], 1),
    ]
}

/// The details of a sheet's member as its lines show it.
fn details(sp: &str, gender: u8) -> String {
    match gender {
        1 => format!("{}, L50, M", sp),
        2 => format!("{}, L50, F", sp),
        _ => format!("{}, L50", sp),
    }
}

fn head(rosters: [[&str; 6]; 2], genders: [[u8; 6]; 2]) -> Vec<String> {
    let mut t = Vec::new();
    for (i, roster) in rosters.iter().enumerate() {
        for (r, sp) in roster.iter().enumerate() {
            t.push(format!("|poke|p{}|{}|", i + 1, details(sp, genders[i][r])));
        }
    }
    t.push("|start".into());
    for side in 0..2 {
        for pos in 0..2 {
            let r = PICKS[side][pos] as usize;
            let sp = rosters[side][r];
            t.push(format!("|switch|p{}{}: {}|{}|100/100", side + 1, ["a", "b"][pos], sp, details(sp, genders[side][r])));
        }
    }
    t.push("|turn|1".into());
    t
}

fn genders(s: &[MonSpec; 6]) -> [u8; 6] {
    s.map(|b| b.gender)
}

/// The Follower's steps and its record after the whole log.
fn follow(rosters: [[&str; 6]; 2], g: [[u8; 6]; 2], body: &[&str]) -> (Vec<Step>, DBattle) {
    let mut f = Follower::new(PICKS);
    for t in head(rosters, g).iter().map(String::as_str).chain(body.iter().copied()) {
        let l = parse(t).unwrap_or_else(|e| panic!("{}: {}", t, e));
        f.feed(&l).unwrap_or_else(|e| panic!("{}: {:?}", t, e));
    }
    f.finish().unwrap();
    let b = f.battle.clone();
    (f.take_steps(), b)
}

fn read(body: &[&str]) -> DBattle {
    follow([P1, P2], [genders(&sheet1()), genders(&sheet2())], body).1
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

/// Two turns: Garchomp's Dragon Claw with its Life Orb recoil, Kingambit's Defiant, Incineroar's Fake Out.
fn body() -> Vec<&'static str> {
    let mut b = turn(
        1,
        &[
            "|move|p2a: Incineroar|Fake Out|p1b: Kingambit",
            "|-damage|p1b: Kingambit|90/100",
            "|cant|p1b: Kingambit|flinch",
            "|move|p1a: Garchomp|Dragon Claw|p2a: Incineroar",
            "|-damage|p2a: Incineroar|62/100",
            "|-damage|p1a: Garchomp|90/100|[from] item: Life Orb",
        ],
    );
    b.extend(turn(2, &["|move|p1a: Garchomp|Protect|p1a: Garchomp", "|-singleturn|p1a: Garchomp|Protect", "|move|p2b: Sinistcha|Rage Powder|p2b: Sinistcha", "|-singleturn|p2b: Sinistcha|move: Rage Powder"]));
    b
}

fn fields(v: &[Rejected]) -> Vec<(u8, Field)> {
    v.iter().map(|x| (x.roster, x.field)).collect()
}

// ------------------------------------------------------------------------------------------------- check_guess

#[test]
fn the_true_six_pass() {
    let b = read(&body());
    assert_eq!(b.mon(0, 0).shown.moves, vec![mv("Dragon Claw"), mv("Protect")]);
    assert_eq!(b.mon(0, 0).shown.item_cause, Some(it("Life Orb")));
    assert_eq!(b.mon(0, 0).shown.gender, Some(1));
    assert!(check_guess(&b, 0, &Guess { builds: sheet1() }, false).is_empty());
    assert!(check_guess(&b, 1, &Guess { builds: sheet2() }, false).is_empty());
}

#[test]
fn a_species_not_the_roster_s_is_rejected() {
    let b = read(&body());
    let mut g = Guess { builds: sheet1() };
    g.builds[2] = spec("Garchomp", "Rough Skin", "Leftovers", &["Earthquake"], 0);
    assert_eq!(fields(&check_guess(&b, 0, &g, false)), vec![(2, Field::Species)]);
    // a roster shorter than the guess: the members past it
    let mut short = b.clone();
    short.sides[0].mons.truncate(5);
    assert_eq!(fields(&check_guess(&short, 0, &Guess { builds: sheet1() }, false)), vec![(5, Field::Species)]);
}

#[test]
fn a_form_its_preview_line_shows_as_the_base_species_passes() {
    let rosters = [P1, ["Greninja", "Sinistcha", "Dragonite", "Talonflame", "Pelipper", "Gengar"]];
    let b = follow(rosters, [[0; 6]; 2], &[]).1;
    let mut g = Guess { builds: sheet2() };
    g.builds[0] = spec("Greninja-Bond", "Battle Bond", "Focus Sash", &["Water Shuriken", "Dark Pulse"], 0);
    g.builds.iter_mut().for_each(|x| x.gender = 0);
    assert!(check_guess(&b, 1, &g, false).is_empty());
}

#[test]
fn a_shown_move_missing_and_a_move_count_out_of_range_are_rejected() {
    let b = read(&body());
    let mut g = Guess { builds: sheet1() };
    g.builds[0].moves[0] = mv("Swords Dance");
    assert_eq!(fields(&check_guess(&b, 0, &g, false)), vec![(0, Field::Moves)]);
    let mut g = Guess { builds: sheet1() };
    g.builds[3].nmoves = 0;
    g.builds[4].nmoves = 5;
    assert_eq!(fields(&check_guess(&b, 0, &g, false)), vec![(3, Field::Moves), (4, Field::Moves)]);
    // a move not shown may be anything
    let mut g = Guess { builds: sheet1() };
    g.builds[0].moves[1] = mv("Swords Dance");
    assert!(check_guess(&b, 0, &g, false).is_empty());
}

#[test]
fn an_item_not_the_one_shown_is_rejected_unless_free() {
    let b = read(&body());
    let mut g = Guess { builds: sheet1() };
    g.builds[0].item = it("Leftovers");
    let r = check_guess(&b, 0, &g, false);
    assert_eq!(fields(&r), vec![(0, Field::Item)]);
    assert_eq!(r[0].reason, "not the item shown");
    // free: items may have changed hands, so only the item test is off
    assert!(check_guess(&b, 0, &g, true).is_empty());
    g.builds[0].moves[0] = mv("Swords Dance");
    assert_eq!(fields(&check_guess(&b, 0, &g, true)), vec![(0, Field::Moves)]);
    // an item never shown may be anything
    let mut g = Guess { builds: sheet1() };
    g.builds[4].item = it("Sitrus Berry");
    assert!(check_guess(&b, 0, &g, false).is_empty());
}

#[test]
fn an_ability_not_the_base_one_shown_is_rejected() {
    let mut body = body();
    body.extend(turn(3, &["|-ability|p2a: Incineroar|Intimidate|boost", "|-unboost|p1a: Garchomp|atk|1"]));
    let b = read(&body);
    assert_eq!(b.mon(1, 0).shown.ability, Some(ab("Intimidate")));
    let r = check_guess(&b, 1, &Guess { builds: sheet2() }, false);
    assert_eq!(fields(&r), vec![(0, Field::Ability)]);
    let mut g = Guess { builds: sheet2() };
    g.builds[0].ability = ab("Intimidate");
    assert!(check_guess(&b, 1, &g, false).is_empty());
}

#[test]
fn a_gender_not_the_one_shown_is_rejected() {
    let b = read(&body());
    let mut g = Guess { builds: sheet1() };
    g.builds[0].gender = 2;
    g.builds[2].gender = 1;
    assert_eq!(fields(&check_guess(&b, 0, &g, true)), vec![(0, Field::Gender), (2, Field::Gender)]);
    // a record with no preview line shows no gender
    let mut none = b.clone();
    none.sides[0].mons[0].shown.gender = None;
    let mut g = Guess { builds: sheet1() };
    g.builds[0].gender = 2;
    assert!(check_guess(&none, 0, &g, false).is_empty());
}

#[test]
fn a_shown_mega_form_needs_its_stone_whatever_free_says() {
    let rosters = [P1, ["Medicham", "Sinistcha", "Dragonite", "Talonflame", "Pelipper", "Gengar"]];
    let body = turn(1, &["|detailschange|p2a: Medicham|Medicham-Mega, L50", "|-mega|p2a: Medicham|Medicham|Medichamite"]);
    let b = follow(rosters, [[0; 6]; 2], &body).1;
    let mut g = Guess { builds: sheet2() };
    g.builds.iter_mut().for_each(|x| x.gender = 0);
    g.builds[0] = spec("Medicham", "Pure Power", "Medichamite", &["Fake Out", "Close Combat", "Zen Headbutt", "Bullet Punch"], 0);
    assert!(check_guess(&b, 1, &g, false).is_empty());
    g.builds[0].item = it("Leftovers");
    for free in [false, true] {
        let r = check_guess(&b, 1, &g, free);
        assert_eq!(fields(&r), vec![(0, Field::MegaStone)], "free {}", free);
    }
}

// ------------------------------------------------------------------------------------------------- build_sheets

/// Every step with a decision and its record.
fn decisions(steps: &[Step]) -> Vec<(&ingest::follow::Decision, &DBattle)> {
    steps.iter().filter_map(|s| Some((s.decision.as_ref()?, s.record.as_ref()?))).collect()
}

#[test]
fn full_sheets_and_the_true_six_as_a_guess_build_what_build_builds() {
    let (t0, t1) = (sheet1(), sheet2());
    let (steps, _) = follow([P1, P2], [genders(&t0), genders(&t1)], &body());
    let ds = decisions(&steps);
    assert!(ds.len() >= 3);
    let (g0, g1) = (Guess { builds: t0 }, Guess { builds: t1 });
    for (dec, rec) in ds {
        let want = build(rec, [&t0[..], &t1[..]], &PICKS, dec, &NO_OVERRIDES).expect("builds");
        let all = [
            [Sheet::Full(&t0), Sheet::Full(&t1)],
            [Sheet::Full(&t0), Sheet::Guess(&g1)],
            [Sheet::Guess(&g0), Sheet::Full(&t1)],
            [Sheet::Guess(&g0), Sheet::Guess(&g1)],
        ];
        for sheets in all {
            let (got, report) = build_sheets(rec, sheets, &PICKS, dec, &NO_OVERRIDES).expect("builds");
            assert!(report.rejected.is_empty());
            assert!(all_diffs(&got.state, &want.state).is_empty(), "turn {}", dec.turn);
            assert_eq!(got.state.doubles_options(), want.state.doubles_options());
            assert_eq!(got.fills, want.fills);
            assert_eq!(got.ranges, want.ranges);
        }
    }
}

#[test]
fn a_rejected_guess_gives_an_error_unless_the_list_is_asked_for() {
    let (t0, t1) = (sheet1(), sheet2());
    let (steps, _) = follow([P1, P2], [genders(&t0), genders(&t1)], &body());
    let (dec, rec) = *decisions(&steps).last().unwrap();
    let mut g = Guess { builds: t0 };
    g.builds[0].item = it("Leftovers");
    g.builds[0].gender = 2;
    let e = build_sheets(rec, [Sheet::Guess(&g), Sheet::Full(&t1)], &PICKS, dec, &NO_OVERRIDES).unwrap_err();
    assert!(e.starts_with("guess: p1 member 0 item"), "{}", e);
    assert!(e.contains("2 rejected in all"), "{}", e);
    let (got, report) = build_sheets_listed(rec, [Sheet::Guess(&g), Sheet::Full(&t1)], &PICKS, dec, &NO_OVERRIDES).unwrap();
    assert_eq!(fields(&report.rejected), vec![(0, Field::Item), (0, Field::Gender)]);
    // the builder reads the record's item state only: an item named by a cause tag alone leaves the guess's
    assert_eq!(got.state.sides[0].mons[0].item, it("Leftovers"));
    // an item the record holds is kept, not the guess's
    let mut held = rec.clone();
    held.sides[0].mons[0].item = ingest::follow::ItemState::Held(it("Life Orb"));
    let (got, _) = build_sheets_listed(&held, [Sheet::Guess(&g), Sheet::Full(&t1)], &PICKS, dec, &NO_OVERRIDES).unwrap();
    assert_eq!(got.state.sides[0].mons[0].item, it("Life Orb"));
    // a free item is not rejected: Knock Off among p2's four turns the item test off for p2's seat
    let mut movers = t1;
    movers[2].moves[2] = mv("Knock Off");
    let mut g = Guess { builds: t0 };
    g.builds[0].item = it("Leftovers");
    assert!(build_sheets(rec, [Sheet::Guess(&g), Sheet::Full(&movers)], &PICKS, dec, &NO_OVERRIDES).is_ok());
}

#[test]
fn a_guess_on_the_second_side_is_checked_with_free_read_from_the_first_side_s_seat() {
    let (t0, t1) = (sheet1(), sheet2());
    let mut body = body();
    body.extend(turn(
        3,
        &[
            "|move|p1a: Garchomp|Dragon Claw|p2a: Incineroar",
            "|-damage|p2a: Incineroar|30/100",
            "|-enditem|p2a: Incineroar|Sitrus Berry|[eat]",
            "|-heal|p2a: Incineroar|55/100|[from] item: Sitrus Berry",
        ],
    ));
    let (steps, _) = follow([P1, P2], [genders(&t0), genders(&t1)], &body);
    let (dec, rec) = *decisions(&steps).last().unwrap();
    assert!(!rec.items_moved);
    let mut g = Guess { builds: t1 };
    g.builds[0].item = it("Leftovers");
    let e = build_sheets(rec, [Sheet::Full(&t0), Sheet::Guess(&g)], &PICKS, dec, &NO_OVERRIDES).unwrap_err();
    assert!(e.starts_with("guess: p2 member 0 item"), "{}", e);
    let (_, report) = build_sheets_listed(rec, [Sheet::Full(&t0), Sheet::Guess(&g)], &PICKS, dec, &NO_OVERRIDES).unwrap();
    assert_eq!(fields(&report.rejected), vec![(0, Field::Item)]);
    // Knock Off among p1's four: the seat of p1 sees items free, so the guess of p2 passes
    let mut ours = t0;
    ours[1].moves[2] = mv("Knock Off");
    assert!(build_sheets(rec, [Sheet::Full(&ours), Sheet::Guess(&g)], &PICKS, dec, &NO_OVERRIDES).is_ok());
    // Knock Off in the guess's own four does not: free is read from the other side's sheet
    let mut movers = g;
    movers.builds[2].moves[2] = mv("Knock Off");
    let e = build_sheets(rec, [Sheet::Full(&t0), Sheet::Guess(&movers)], &PICKS, dec, &NO_OVERRIDES).unwrap_err();
    assert!(e.starts_with("guess: p2 member 0 item"), "{}", e);
    // a mover shown on p2's side (Knock Off that took nothing) is seen by p1's seat: free
    body.extend(turn(4, &["|move|p2a: Incineroar|Knock Off|p1a: Garchomp", "|-damage|p1a: Garchomp|70/100"]));
    let (steps, _) = follow([P1, P2], [genders(&t0), genders(&t1)], &body);
    let (dec, rec) = *decisions(&steps).last().unwrap();
    assert!(!rec.items_moved);
    let mut shown = g;
    shown.builds[0].moves[2] = mv("Knock Off");
    assert!(build_sheets(rec, [Sheet::Full(&t0), Sheet::Guess(&shown)], &PICKS, dec, &NO_OVERRIDES).is_ok());
}

#[test]
fn guesses_on_both_sides_are_checked() {
    let (t0, t1) = (sheet1(), sheet2());
    let (steps, _) = follow([P1, P2], [genders(&t0), genders(&t1)], &body());
    let (dec, rec) = *decisions(&steps).last().unwrap();
    let ok0 = Guess { builds: t0 };
    let mut bad1 = Guess { builds: t1 };
    bad1.builds[1].gender = 2;
    let e = build_sheets(rec, [Sheet::Guess(&ok0), Sheet::Guess(&bad1)], &PICKS, dec, &NO_OVERRIDES).unwrap_err();
    assert!(e.starts_with("guess: p2 member 1 gender"), "{}", e);
    let mut bad0 = ok0;
    bad0.builds[0].moves[0] = mv("Swords Dance");
    let (_, report) = build_sheets_listed(rec, [Sheet::Guess(&bad0), Sheet::Guess(&bad1)], &PICKS, dec, &NO_OVERRIDES).unwrap();
    assert_eq!(fields(&report.rejected), vec![(0, Field::Moves), (1, Field::Gender)]);
}

#[test]
fn the_listed_call_builds_a_rejected_guess_as_given() {
    let (t0, t1) = (sheet1(), sheet2());
    let mut body = body();
    body.extend(turn(3, &["|-ability|p2a: Incineroar|Intimidate|boost", "|-unboost|p1a: Garchomp|atk|1"]));
    let (steps, _) = follow([P1, P2], [genders(&t0), genders(&t1)], &body);
    let (dec, rec) = *decisions(&steps).last().unwrap();
    let g = Guess { builds: t1 };
    let e = build_sheets(rec, [Sheet::Full(&t0), Sheet::Guess(&g)], &PICKS, dec, &NO_OVERRIDES).unwrap_err();
    assert!(e.starts_with("guess: p2 member 0 ability"), "{}", e);
    // no repair: the State holds the guess's base ability, not the one shown
    let (got, report) = build_sheets_listed(rec, [Sheet::Full(&t0), Sheet::Guess(&g)], &PICKS, dec, &NO_OVERRIDES).unwrap();
    assert_eq!(fields(&report.rejected), vec![(0, Field::Ability)]);
    assert_eq!(got.state.sides[1].mons[0].base_ability, ab("Blaze"));
}

// ------------------------------------------------------------------------------------------------- the variants

#[test]
fn variant_c_replaces_the_item_and_the_ability_of_a_member_the_record_lacks() {
    let mut short = read(&body());
    short.sides[0].mons.truncate(5);
    let t = sheet1();
    let g = variant(Variant::C, &short, 0, &t, &Plain);
    assert_ne!(g.builds[5].item, t[5].item);
    assert_ne!(g.builds[5].ability, t[5].ability);
}

#[test]
fn variant_a_takes_a_neutral_nature_and_no_points_on_all_six() {
    let b = read(&body());
    let g = variant(Variant::A, &b, 1, &sheet2(), &Plain);
    let hardy = nature_from_id("hardy").unwrap();
    for (x, t) in g.builds.iter().zip(sheet2().iter()) {
        assert_eq!((x.nature, x.evs), (hardy, [0; 6]));
        assert_eq!((x.species, x.item, x.ability, x.moves), (t.species, t.item, t.ability, t.moves));
    }
    assert!(check_guess(&b, 1, &g, false).is_empty());
}

#[test]
fn variant_b_replaces_one_move_not_shown_and_keeps_the_shown_ones() {
    let b = read(&body());
    let t = sheet1();
    let g = variant(Variant::B, &b, 0, &t, &Plain);
    // Garchomp showed Dragon Claw and Protect: its second move is replaced
    assert_eq!(g.builds[0].moves[0], mv("Dragon Claw"));
    assert_ne!(g.builds[0].moves[1], t[0].moves[1]);
    assert_eq!(&g.builds[0].moves[2..], &t[0].moves[2..]);
    // a member that showed nothing: its first move, by one it does not have
    for r in 1..6 {
        assert_ne!(g.builds[r].moves[0], t[r].moves[0]);
        assert!(!t[r].moves.contains(&g.builds[r].moves[0]));
        assert_eq!(&g.builds[r].moves[1..], &t[r].moves[1..]);
    }
    assert!(check_guess(&b, 0, &g, false).is_empty());
}

#[test]
fn variant_c_replaces_items_and_abilities_not_shown() {
    let mut body = body();
    body.extend(turn(3, &["|-ability|p1b: Kingambit|Defiant|boost", "|-boost|p1b: Kingambit|atk|2"]));
    let b = read(&body);
    let t = sheet1();
    let g = variant(Variant::C, &b, 0, &t, &Plain);
    // Garchomp's Life Orb was shown; Kingambit's ability was shown
    assert_eq!(g.builds[0].item, t[0].item);
    assert_ne!(g.builds[0].ability, t[0].ability);
    assert_ne!(g.builds[1].item, t[1].item);
    assert_eq!(g.builds[1].ability, t[1].ability);
    // no item twice on the side
    let mut items: Vec<ItemId> = g.builds.iter().map(|x| x.item).collect();
    items.sort_by_key(|i| i.0);
    items.dedup();
    assert_eq!(items.len(), 6);
    // every other ability is one of its species
    for (x, s) in g.builds.iter().zip(t.iter()) {
        assert!(x.species.data().abilities.contains(&x.ability));
        assert_eq!(x.moves, s.moves);
    }
    assert!(check_guess(&b, 0, &g, false).is_empty());
}

#[test]
fn a_variant_s_fields_show_in_the_state_it_builds() {
    let (t0, t1) = (sheet1(), sheet2());
    let (steps, _) = follow([P1, P2], [genders(&t0), genders(&t1)], &body());
    let (dec, rec) = *decisions(&steps).last().unwrap();
    let full = build(rec, [&t0[..], &t1[..]], &PICKS, dec, &NO_OVERRIDES).unwrap().state;
    for v in Variant::ALL {
        let g = variant(v, rec, 1, &t1, &Plain);
        let (got, _) = build_sheets(rec, [Sheet::Full(&t0), Sheet::Guess(&g)], &PICKS, dec, &NO_OVERRIDES).unwrap();
        let diffs = all_diffs(&got.state, &full);
        assert!(!diffs.is_empty(), "variant {}", v.letter());
        // our own sheet is never touched
        assert!(diffs.iter().all(|d| !d.field.starts_with("mon.") || !d.at.starts_with("p1") || d.field == "mon.last_damage"), "{:?}", diffs);
        for (slot, &r) in PICKS[1].iter().enumerate() {
            let m = &got.state.sides[1].mons[slot];
            let x = &g.builds[r as usize];
            match v {
                Variant::A => assert_eq!((m.nature, m.evs), (x.nature, x.evs)),
                Variant::B => assert_eq!(m.base_moves.map(|s| s.id), x.moves),
                Variant::C => assert_eq!((m.item, m.base_ability), (x.item, x.ability)),
            }
        }
    }
}

#[test]
fn the_check_of_a_game_finds_no_plumbing_difference_and_no_miss() {
    let (t0, t1) = (sheet1(), sheet2());
    let (steps, _) = follow([P1, P2], [genders(&t0), genders(&t1)], &body());
    let c = check::game(&steps, [&t0[..], &t1[..]], &PICKS, &NO_OVERRIDES, &Plain, "game", 3);
    assert!(c.decisions >= 6, "{}", c.decisions);
    assert_eq!((c.plumbing(), c.misses(), c.not_built), (0, 0, 0));
    for (v, vc) in Variant::ALL.iter().zip(&c.variants) {
        assert_eq!(vc.compared, c.decisions, "variant {}", v.letter());
        assert!(!vc.paths.is_empty());
        assert!(vc.held.values().sum::<usize>() > 0);
    }
    assert!(c.variants[0].paths.contains_key("mon.evs, guessed side"));
    assert!(c.variants[1].paths.contains_key("mon.base_moves.id, guessed side"));
    assert!(c.variants[2].paths.contains_key("mon.item, guessed side"));
    let (out, bad) = check::report(&c, 5_000);
    assert_eq!(bad, 0);
    assert!(out[0].contains("(minimum 5000, below)"));
    assert!(out.iter().any(|l| l.starts_with("  A1 ")));
}

#[test]
fn the_report_says_ids_are_this_run_s_and_gives_one_place_of_each_path() {
    let (t0, t1) = (sheet1(), sheet2());
    let (steps, _) = follow([P1, P2], [genders(&t0), genders(&t1)], &body());
    let c = check::game(&steps, [&t0[..], &t1[..]], &PICKS, &NO_OVERRIDES, &Plain, "game", 3);
    let (out, _) = check::report(&c, 0);
    for (v, vc) in Variant::ALL.iter().zip(&c.variants) {
        let head = format!("GUESS variant {} differing paths", v.letter());
        let h = out.iter().position(|l| l.starts_with(&head)).unwrap();
        assert!(out[h].contains("ids number this run's paths in path order"), "{}", out[h]);
        let places = format!("GUESS variant {} one place of each differing path", v.letter());
        let p = out.iter().position(|l| l.starts_with(&places)).unwrap();
        assert_eq!(p, h + 1 + vc.paths.len());
        for (i, k) in vc.paths.keys().enumerate() {
            let id = format!("  {}{:<4} ", v.letter(), i + 1);
            assert!(out[h + 1 + i].starts_with(&id) && out[h + 1 + i].contains(k.as_str()));
            let place = &out[p + 1 + i];
            assert!(place.starts_with(&id) && place.contains("game decision ") && place.contains(" guessed ") && place.contains(" full "), "{}", place);
        }
    }
}

/// Alternatives that hand back the true build's own values: no field changes, so no path differs.
struct Same;

impl Alternatives for Same {
    fn moves(&self, b: &MonSpec) -> Vec<MoveId> {
        b.moves.to_vec()
    }
    fn items(&self, b: &MonSpec) -> Vec<ItemId> {
        vec![b.item]
    }
    fn abilities(&self, b: &MonSpec) -> Vec<AbilityId> {
        vec![b.ability]
    }
}

#[test]
fn a_variant_with_no_alternative_changes_nothing() {
    let (t0, t1) = (sheet1(), sheet2());
    let (steps, _) = follow([P1, P2], [genders(&t0), genders(&t1)], &body());
    let c = check::game(&steps, [&t0[..], &t1[..]], &PICKS, &NO_OVERRIDES, &Same, "game", 3);
    for v in [Variant::B, Variant::C] {
        let vc = &c.variants[v as usize];
        assert!(vc.paths.is_empty() && vc.changed.is_empty(), "variant {}", v.letter());
    }
}
