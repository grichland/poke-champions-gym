//! The State builder on made-up lines: each test follows a short log and checks the State built at
//! a decision.

use super::*;
use crate::follow::{ability_named, item_named, move_named, species_named, Follower, Step};
use crate::line::parse;
use cg_engine::sim::abilities::{abb, abf};

const P1: [&str; 6] = ["Garchomp", "Kingambit", "Gholdengo", "Pawmot", "Dondozo", "Tatsugiri"];
const P2: [&str; 6] = ["Incineroar", "Sinistcha", "Dragonite", "Talonflame", "Pelipper", "Gengar"];
const PICKS: Picks = [[0, 1, 4, 5], [0, 1, 2, 3]];

fn spec(sp: &str, ability: &str, item: &str, mvs: [&str; 4]) -> MonSpec {
    let mut moves = [MoveId::NONE; 4];
    for (i, m) in mvs.iter().enumerate() {
        moves[i] = move_named(m).unwrap_or_else(|| panic!("move {}", m));
    }
    MonSpec {
        species: species_named(sp).unwrap(),
        ability: ability_named(ability).unwrap(),
        item: item_named(item).unwrap_or(ItemId::NONE),
        moves,
        nmoves: 4,
        nature: 0,
        evs: [0; 6],
        gender: 0,
    }
}

/// The two sheets: every member with four ordinary moves; Incineroar has Pressure.
fn sheets() -> [Vec<MonSpec>; 2] {
    let common = ["Earthquake", "Copycat", "Substitute", "U-turn"];
    let p1 = P1.iter().map(|s| spec(s, "Inner Focus", "", common)).collect();
    let mut p2: Vec<MonSpec> = P2.iter().map(|s| spec(s, "Inner Focus", "", ["Dark Pulse", "Spore", "Protect", "Knock Off"])).collect();
    p2[0].ability = abilities::PRESSURE;
    [p1, p2]
}

fn follow(body: &[&str]) -> Vec<Step> {
    follow_rosters([P1, P2], body)
}

fn follow_rosters(rosters: [[&str; 6]; 2], body: &[&str]) -> Vec<Step> {
    let mut t: Vec<String> = Vec::new();
    for (i, roster) in rosters.iter().enumerate() {
        for sp in roster {
            t.push(format!("|poke|p{}|{}, L50|", i + 1, sp));
        }
    }
    t.push("|start".into());
    for side in 0..2 {
        for pos in 0..2 {
            let sp = rosters[side][PICKS[side][pos] as usize];
            t.push(format!("|switch|p{}{}: {}|{}, L50|100/100", side + 1, ["a", "b"][pos], sp, sp));
        }
    }
    t.push("|turn|1".into());
    let mut f = Follower::new(PICKS);
    for x in t.iter().map(String::as_str).chain(body.iter().copied()) {
        let l = parse(x).unwrap_or_else(|e| panic!("{}: {}", x, e));
        f.feed(&l).unwrap_or_else(|e| panic!("{}: {:?}", x, e));
    }
    f.finish().unwrap();
    f.take_steps()
}

/// The State built at step `k`'s decision.
fn built(s: &[Step], k: usize) -> Built {
    let t = sheets();
    build(s[k].record.as_ref().unwrap(), [&t[0], &t[1]], &PICKS, s[k].decision.as_ref().unwrap(), &NO_OVERRIDES).unwrap()
}

fn pp(st: &State, side: usize, slot: usize, mv: &str) -> (u8, u8) {
    let m = &st.sides[side].mons[slot];
    let ms = m.moves.iter().find(|x| x.id == move_named(mv).unwrap()).unwrap();
    (ms.pp, ms.max_pp)
}

#[test]
fn pp_counts_pressure_on_each_foe_aimed_at_and_charges_a_called_moves_pressure_to_the_caller() {
    let s = follow(&[
        "|",
        "|move|p1a: Garchomp|Earthquake|p2a: Incineroar|[spread] p1b,p2a,p2b",
        "|-damage|p1b: Kingambit|90/100",
        "|-damage|p2a: Incineroar|90/100",
        "|-damage|p2b: Sinistcha|90/100",
        "|move|p1b: Kingambit|Copycat|p1b: Kingambit",
        "|move|p1b: Kingambit|Dark Pulse|p2a: Incineroar|[from] move: Copycat",
        "|-damage|p2a: Incineroar|80/100",
        "|",
        "|upkeep",
        "|turn|2",
    ]);
    let b = built(&s, 2);
    // Earthquake: one for the use, one for Incineroar's Pressure (an ally's Pressure would not count)
    let (now, max) = pp(&b.state, 0, 0, "Earthquake");
    assert_eq!(max - now, 2);
    // Copycat: one for the use, one for the called Dark Pulse aimed at Incineroar; Dark Pulse is not charged
    let (now, max) = pp(&b.state, 0, 1, "Copycat");
    assert_eq!(max - now, 2);
    assert!(b.state.sides[0].mons[1].moves.iter().all(|m| m.id != move_named("Dark Pulse").unwrap()));
    // the base moves keep their PP; the slots used are marked
    let m = &b.state.sides[0].mons[0];
    assert_eq!(m.base_moves[0].pp, m.base_moves[0].max_pp);
    assert!(m.moves[0].used);
}

#[test]
fn sleep_turns_are_exact_when_a_later_wake_line_settles_them() {
    let s = follow(&[
        "|",
        "|move|p2a: Incineroar|Spore|p1a: Garchomp",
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
        "|move|p1a: Garchomp|Earthquake|p2a: Incineroar|[spread] p1b,p2a,p2b",
        "|",
        "|upkeep",
        "|turn|4",
    ]);
    // woke on the second attempt: two attempts left at turn 2, one at turn 3
    let b2 = built(&s, 2);
    assert_eq!(b2.state.sides[0].mons[0].status, Status::Slp);
    assert_eq!(b2.state.sides[0].mons[0].status_time, 2);
    assert!(b2.fills.iter().all(|f| f.rule != SLEEP_LEAST));
    assert_eq!(built(&s, 3).state.sides[0].mons[0].status_time, 1);
}

#[test]
fn sleep_turns_with_no_wake_line_take_the_smallest_number_not_ruled_out() {
    let s = follow(&[
        "|",
        "|move|p2a: Incineroar|Spore|p1a: Garchomp",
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
        "|cant|p1a: Garchomp|slp",
        "|",
        "|upkeep",
        "|turn|4",
    ]);
    // no attempt yet: the least draw is 2; after one attempt: 1 (a draw of 2 not ruled out); after two: 1 (a
    // draw of 3 is the only one left)
    for (k, want) in [(2, 2), (3, 1), (4, 1)] {
        let b = built(&s, k);
        assert_eq!(b.state.sides[0].mons[0].status_time, want, "step {}", k);
        assert!(b.fills.iter().any(|f| f.rule == SLEEP_LEAST && f.side == 0 && f.at == 0));
    }
}

#[test]
fn a_substitute_is_full_when_made_and_its_hp_is_not_followed_after_a_hit() {
    let s = follow(&[
        "|",
        "|move|p1a: Garchomp|Substitute|p1a: Garchomp",
        "|-start|p1a: Garchomp|Substitute",
        "|-damage|p1a: Garchomp|75/100",
        "|",
        "|upkeep",
        "|turn|2",
        "|",
        "|move|p2a: Incineroar|Dark Pulse|p1a: Garchomp",
        "|-activate|p1a: Garchomp|move: Substitute|[damage]",
        "|",
        "|upkeep",
        "|turn|3",
    ]);
    let b = built(&s, 2);
    let maxhp = b.state.sides[0].mons[0].maxhp;
    let v = b.state.vols((0, 0)).iter().find(|v| v.id == conds::SUBSTITUTE).copied().unwrap();
    // the engine keeps a substitute's HP in half points
    assert_eq!(v.hp as u16, 2 * (maxhp / 4));
    assert!(b.fills.iter().all(|f| f.rule != SUB_HIT));
    let b = built(&s, 3);
    assert!(b.fills.iter().any(|f| f.rule == SUB_HIT && f.side == 0 && f.at == 0));
}

#[test]
fn the_three_decision_kinds_set_mid_turn_and_the_queue_as_the_engine_does() {
    let s = follow(&[
        "|",
        "|move|p1a: Garchomp|U-turn|p2a: Incineroar",
        "|-damage|p2a: Incineroar|80/100",
        "|",
        "|switch|p1a: Dondozo|Dondozo, L50|100/100|[from] U-turn",
        "|move|p2b: Sinistcha|Dark Pulse|p1b: Kingambit",
        "|-damage|p1b: Kingambit|0 fnt",
        "|faint|p1b: Kingambit",
        "|",
        "|upkeep",
        "|",
        "|switch|p1b: Garchomp|Garchomp, L50|100/100",
        "|turn|2",
    ]);
    let kinds: Vec<Kind> = s.iter().filter_map(|x| x.decision.as_ref()).map(|d| d.kind).collect();
    assert_eq!(kinds, [Kind::Turn, Kind::MidReplace, Kind::EndReplace, Kind::Turn]);
    let turn = built(&s, 1).state;
    assert!(!turn.mid_turn && turn.queue.len == 0);
    let mid = built(&s, 2).state;
    // the Pokémon that had not acted stay queued before the Residual action, the move shown later with them
    let q = mid.queue.as_slice();
    assert!(mid.mid_turn && q.last().map_or(false, |a| a.kind == ActionKind::Residual));
    assert!(q.iter().any(|a| (a.side, a.slot, a.mv) == (1, 1, move_named("Dark Pulse").unwrap())));
    assert!(q.iter().any(|a| (a.side, a.slot, a.kind) == (1, 0, ActionKind::Move)));
    let end = built(&s, 3).state;
    assert!(end.mid_turn && end.queue.len == 0);
    assert_eq!(end.request, Request::Switch);
}

#[test]
fn faint_counts_and_the_party_order_follow_the_log() {
    let s = follow(&[
        "|",
        "|move|p2a: Incineroar|Knock Off|p1b: Kingambit",
        "|-damage|p1b: Kingambit|0 fnt",
        "|faint|p1b: Kingambit",
        "|",
        "|upkeep",
        "|",
        "|switch|p1b: Tatsugiri|Tatsugiri, L50|100/100",
        "|turn|2",
    ]);
    let st = built(&s, 3).state;
    let sd = &st.sides[0];
    assert_eq!(sd.total_fainted, 1);
    assert_eq!(sd.pokemon_left, 3);
    assert!(sd.fainted_last_turn && !sd.fainted_this_turn);
    // Tatsugiri (brought slot 3) took Kingambit's place in the party order
    assert_eq!(&sd.order[..4], &[0, 3, 2, 1]);
    assert!(sd.mons[1].faint_queued && sd.mons[1].fainted);
}

/// The State built at step `k`'s decision from sheets changed by `f`.
fn built_with(s: &[Step], k: usize, f: impl Fn(&mut [Vec<MonSpec>; 2])) -> Built {
    let mut t = sheets();
    f(&mut t);
    build(s[k].record.as_ref().unwrap(), [&t[0], &t[1]], &PICKS, s[k].decision.as_ref().unwrap(), &NO_OVERRIDES).unwrap()
}

fn ab(n: &str) -> AbilityId {
    ability_named(n).unwrap()
}

fn it(n: &str) -> ItemId {
    item_named(n).unwrap()
}

fn mv(n: &str) -> MoveId {
    move_named(n).unwrap()
}

#[test]
fn skill_swap_and_trace_change_abilities_that_return_on_switching() {
    let s = follow(&[
        "|",
        "|move|p1a: Garchomp|Skill Swap|p2a: Incineroar",
        "|-activate|p1a: Garchomp|Skill Swap|Pressure|Inner Focus|[of] p2a: Incineroar",
        "|",
        "|upkeep",
        "|turn|2",
        "|",
        "|switch|p1a: Dondozo|Dondozo, L50|100/100",
        "|-ability|p1a: Dondozo|Unnerve|Trace|[from] ability: Trace|[of] p2b: Sinistcha",
        "|",
        "|upkeep",
        "|turn|3",
    ]);
    let sheets = |t: &mut [Vec<MonSpec>; 2]| {
        t[0][4].ability = ab("Trace");
        t[1][1].ability = ab("Unnerve");
    };
    let st = built_with(&s, 2, sheets).state;
    assert_eq!(st.sides[0].mons[0].ability, abilities::PRESSURE);
    assert_eq!(st.sides[1].mons[0].ability, ab("Inner Focus"));
    assert_eq!(st.sides[1].mons[0].base_ability, abilities::PRESSURE);
    let st = built_with(&s, 3, sheets).state;
    // Garchomp left: its own ability again; Dondozo holds what it traced, Trace no longer looking
    assert_eq!(st.sides[0].mons[0].ability, ab("Inner Focus"));
    let d = &st.sides[0].mons[2];
    assert_eq!((d.ability, d.base_ability), (ab("Unnerve"), ab("Trace")));
    assert_eq!(d.ab_flags & abf::SEEK, 0);
}

#[test]
fn shown_abilities_set_their_bits_and_air_lock_ends_on_leaving() {
    let s = follow(&[
        "|",
        "|-ability|p2a: Incineroar|Unnerve",
        "|-ability|p1b: Kingambit|Air Lock",
        "|",
        "|upkeep",
        "|turn|2",
        "|",
        "|switch|p1b: Tatsugiri|Tatsugiri, L50|100/100",
        "|",
        "|upkeep",
        "|turn|3",
    ]);
    let sheets = |t: &mut [Vec<MonSpec>; 2]| {
        t[1][0].ability = ab("Unnerve");
        t[0][1].ability = ab("Air Lock");
    };
    let st = built_with(&s, 2, sheets).state;
    assert_ne!(st.sides[1].mons[0].ab_flags & abf::UNNERVED, 0);
    assert_eq!(st.sides[0].mons[1].ab_flags & abf::ENDING, 0);
    let st = built_with(&s, 3, sheets).state;
    assert_ne!(st.sides[0].mons[1].ab_flags & abf::ENDING, 0);
}

#[test]
fn gorilla_tactics_keeps_the_first_move_used() {
    let s = follow(&[
        "|",
        "|move|p1a: Garchomp|U-turn|p2b: Sinistcha",
        "|-damage|p2b: Sinistcha|90/100",
        "|",
        "|upkeep",
        "|turn|2",
    ]);
    let st = built_with(&s, 2, |t| t[0][0].ability = ab("Gorilla Tactics")).state;
    assert_eq!(st.sides[0].mons[0].ab_data, mv("U-turn").0 as i16);
}

#[test]
fn type_lines_set_the_types_and_switching_out_ends_them() {
    let s = follow(&[
        "|",
        "|move|p2a: Incineroar|Trick-or-Treat|p1a: Garchomp",
        "|-start|p1a: Garchomp|typeadd|Ghost|[from] move: Trick-or-Treat",
        "|move|p2b: Sinistcha|Soak|p1b: Kingambit",
        "|-start|p1b: Kingambit|typechange|Water",
        "|",
        "|upkeep",
        "|turn|2",
        "|",
        "|switch|p1b: Tatsugiri|Tatsugiri, L50|100/100",
        "|",
        "|upkeep",
        "|turn|3",
    ]);
    let st = built(&s, 2).state;
    assert_eq!(st.sides[0].mons[0].added_type, Type::Ghost);
    let k = &st.sides[0].mons[1];
    assert_eq!((k.types[0], k.ntypes), (Type::Water, 1));
    let k = &built(&s, 3).state.sides[0].mons[1];
    assert_eq!(k.types, species_named("Kingambit").unwrap().data().types);
}

#[test]
fn transform_copies_the_target_with_five_pp_and_keeps_the_own_slots_as_they_were() {
    let s = follow(&[
        "|",
        "|move|p1a: Garchomp|Earthquake|p2a: Incineroar|[spread] p1b,p2a,p2b",
        "|-damage|p2a: Incineroar|90/100",
        "|",
        "|upkeep",
        "|turn|2",
        "|",
        "|move|p1a: Garchomp|Transform|p2a: Incineroar",
        "|-transform|p1a: Garchomp|p2a: Incineroar",
        "|",
        "|upkeep",
        "|turn|3",
    ]);
    let st = built(&s, 3).state;
    let g = &st.sides[0].mons[0];
    assert!(g.transformed);
    assert_eq!(g.species, species_named("Incineroar").unwrap());
    assert_eq!(g.moves[0].id, mv("Dark Pulse"));
    assert!(g.moves[..4].iter().all(|m| m.pp <= 5 && m.max_pp <= 5));
    // the own slots as they were when it transformed: Earthquake paid for Incineroar's Pressure
    assert_eq!(g.base_moves[0].id, mv("Earthquake"));
    assert_eq!(g.base_moves[0].max_pp - g.base_moves[0].pp, 2);
    assert!(g.base_moves[0].used);
}

#[test]
fn guard_split_averages_in_order_and_ends_for_the_one_that_leaves() {
    let split = ["|move|p1a: Garchomp|Guard Split|p2a: Incineroar", "|-activate|p1a: Garchomp|move: Guard Split|[of] p2a: Incineroar"];
    let s = follow(&[
        "|",
        split[0],
        split[1],
        "|",
        "|upkeep",
        "|turn|2",
        "|",
        split[0],
        split[1],
        "|",
        "|upkeep",
        "|turn|3",
        "|",
        "|switch|p2a: Dragonite|Dragonite, L50|100/100",
        "|",
        "|upkeep",
        "|turn|4",
    ]);
    let own = built(&s, 1).state;
    let (g, i) = (own.sides[0].mons[0].stats, own.sides[1].mons[0].stats);
    let avg = |k: usize| (g[k] + i[k]) / 2;
    let st = built(&s, 3).state;
    assert_eq!((st.sides[0].mons[0].stats[1], st.sides[0].mons[0].stats[3]), (avg(1), avg(3)));
    assert_eq!((st.sides[1].mons[0].stats[1], st.sides[1].mons[0].stats[3]), (avg(1), avg(3)));
    // a second split of the two averaged stats changes nothing; Incineroar left with its own stats
    let st = built(&s, 4).state;
    assert_eq!((st.sides[0].mons[0].stats[1], st.sides[0].mons[0].stats[3]), (avg(1), avg(3)));
    assert_eq!(st.sides[1].mons[0].stats, i);
}

#[test]
fn speed_swap_swaps_the_two_speeds_and_ends_for_the_one_that_leaves() {
    let swap = ["|move|p1a: Garchomp|Speed Swap|p2a: Incineroar", "|-activate|p1a: Garchomp|move: Speed Swap|[of] p2a: Incineroar"];
    let s = follow(&[
        "|",
        swap[0],
        swap[1],
        "|",
        "|upkeep",
        "|turn|2",
        "|",
        swap[0],
        swap[1],
        "|",
        "|upkeep",
        "|turn|3",
        "|",
        "|switch|p2a: Dragonite|Dragonite, L50|100/100",
        "|",
        "|upkeep",
        "|turn|4",
    ]);
    let own = built(&s, 1).state;
    let (g, i) = (own.sides[0].mons[0].stats, own.sides[1].mons[0].stats);
    assert_ne!(g[4], i[4]);
    let st = built(&s, 2).state;
    assert_eq!((st.sides[0].mons[0].stats[4], st.sides[1].mons[0].stats[4]), (i[4], g[4]));
    assert_eq!(st.sides[0].mons[0].stats[..4], g[..4]);
    // a second swap gives each its own speed back; Incineroar left with its own stats
    let st = built(&s, 3).state;
    assert_eq!(st.sides[0].mons[0].stats[4], g[4]);
    let st = built(&s, 4).state;
    assert_eq!(st.sides[1].mons[0].stats, i);
}

#[test]
fn an_item_swap_stopped_by_armor_tail_leaves_both_items_and_their_orders() {
    let game = |used: bool| {
        let mut body = vec!["|"];
        if used {
            body.extend_from_slice(&["|move|p1a: Garchomp|Switcheroo||[still]", "|cant|p2a: Incineroar|ability: Armor Tail|Switcheroo|[of] p1a: Garchomp"]);
        }
        body.extend_from_slice(&["|", "|upkeep", "|turn|2"]);
        follow(&body)
    };
    // the user's own item swappable, then one no swap can take (a swap that went on would have failed: the
    // hidden-target fill would apply)
    for own in ["Choice Scarf", "Garchompite"] {
        let items = |t: &mut [Vec<MonSpec>; 2]| {
            t[0][0].item = it(own);
            t[1][0].item = it("Sitrus Berry");
        };
        let used = built_with(&game(true), 2, items);
        assert!(used.fills.iter().all(|f| f.rule != TRICK_UNSEEN), "{}", own);
        let (st, plain) = (used.state, built_with(&game(false), 2, items).state);
        assert!(!st.sides[0].mons[0].item.is_none());
        for (side, slot) in [(0, 0), (1, 0)] {
            let (a, b) = (&st.sides[side].mons[slot], &plain.sides[side].mons[slot]);
            assert_eq!((a.item, a.item_order), (b.item, b.item_order), "{}", own);
        }
    }
}

#[test]
fn guard_split_ends_for_a_pokemon_whose_form_changes() {
    let game = |split: bool| {
        let mut body = vec!["|"];
        if split {
            body.extend_from_slice(&["|move|p1a: Garchomp|Guard Split|p2a: Incineroar", "|-activate|p1a: Garchomp|move: Guard Split|[of] p2a: Incineroar"]);
        }
        body.extend_from_slice(&["|", "|upkeep", "|turn|2", "|", "|-formechange|p1a: Garchomp|Garchomp-Mega|", "|", "|upkeep", "|turn|3"]);
        follow(&body)
    };
    let own = built(&game(false), 1).state;
    let i = own.sides[1].mons[0].stats;
    let avg = |k: usize| (own.sides[0].mons[0].stats[k] + i[k]) / 2;
    let st = built(&game(true), 3).state;
    // the new form's own stats, as with no split; Incineroar keeps the averages
    assert_eq!(st.sides[0].mons[0].stats, built(&game(false), 3).state.sides[0].mons[0].stats);
    assert_eq!((st.sides[1].mons[0].stats[1], st.sides[1].mons[0].stats[3]), (avg(1), avg(3)));
}

#[test]
fn the_toxic_counter_ticks_with_each_residual_damage() {
    let s = follow(&[
        "|",
        "|move|p2a: Incineroar|Toxic|p1a: Garchomp",
        "|-status|p1a: Garchomp|tox",
        "|",
        "|-damage|p1a: Garchomp|94/100 tox|[from] psn",
        "|upkeep",
        "|turn|2",
        "|",
        "|",
        "|-damage|p1a: Garchomp|82/100 tox|[from] psn",
        "|upkeep",
        "|turn|3",
    ]);
    assert_eq!(built(&s, 2).state.sides[0].mons[0].tox_stage, 1);
    assert_eq!(built(&s, 3).state.sides[0].mons[0].tox_stage, 2);
}

#[test]
fn sleep_turns_stay_on_a_pokemon_that_fainted_asleep() {
    let s = follow(&[
        "|",
        "|move|p2a: Incineroar|Spore|p1a: Garchomp",
        "|-status|p1a: Garchomp|slp",
        "|",
        "|upkeep",
        "|turn|2",
        "|",
        "|move|p2a: Incineroar|Dark Pulse|p1a: Garchomp",
        "|-damage|p1a: Garchomp|0 fnt",
        "|faint|p1a: Garchomp",
        "|",
        "|upkeep",
        "|",
        "|switch|p1a: Dondozo|Dondozo, L50|100/100",
        "|turn|3",
    ]);
    let k = s.iter().position(|x| x.decision.as_ref().map_or(false, |d| d.kind == Kind::EndReplace)).unwrap();
    let g = &built(&s, k + 1).state.sides[0].mons[0];
    assert_eq!(g.status, Status::None);
    assert_eq!(g.status_time, 2);
}

#[test]
fn early_bird_counts_two_for_each_attempt_asleep() {
    let s = follow(&[
        "|",
        "|move|p2a: Incineroar|Spore|p1a: Garchomp",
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
        "|move|p1a: Garchomp|U-turn|p2b: Sinistcha",
        "|",
        "|upkeep",
        "|turn|4",
    ]);
    // woke on the second attempt with two counted each: the sleep began with three
    let early = |t: &mut [Vec<MonSpec>; 2]| t[0][0].ability = ab("Early Bird");
    assert_eq!(built_with(&s, 2, early).state.sides[0].mons[0].status_time, 3);
    assert_eq!(built_with(&s, 3, early).state.sides[0].mons[0].status_time, 1);
}

#[test]
fn a_sleep_cured_by_an_ability_or_uproar_is_not_a_wake() {
    for cure in [["|-activate|p1a: Garchomp|ability: Hydration", "|-curestatus|p1a: Garchomp|slp|[msg]"], ["|move|p2b: Sinistcha|Uproar|p2a: Incineroar", "|-curestatus|p1a: Garchomp|slp|[msg]"]] {
        let s = follow(&[
            "|",
            "|move|p2a: Incineroar|Spore|p1a: Garchomp",
            "|-status|p1a: Garchomp|slp",
            "|",
            "|upkeep",
            "|turn|2",
            "|",
            cure[0],
            cure[1],
            "|",
            "|upkeep",
            "|turn|3",
        ]);
        let b = built(&s, 2);
        assert_eq!(b.state.sides[0].mons[0].status_time, 2);
        assert!(b.fills.iter().any(|f| f.rule == SLEEP_LEAST));
    }
}

#[test]
fn item_lines_set_last_item_and_ate_berry_as_the_engine_does() {
    let s = follow(&[
        "|",
        "|move|p1a: Garchomp|U-turn|p2a: Incineroar",
        "|-enditem|p2a: Incineroar|Air Balloon",
        "|move|p1b: Kingambit|Bug Bite|p2b: Sinistcha",
        "|-enditem|p2b: Sinistcha|Sitrus Berry|[from] stealeat|[move] Bug Bite|[of] p1b: Kingambit",
        "|",
        "|upkeep",
        "|turn|2",
    ]);
    let sheets = |t: &mut [Vec<MonSpec>; 2]| {
        t[1][0].item = it("Air Balloon");
        t[1][1].item = it("Sitrus Berry");
    };
    let st = built_with(&s, 2, sheets).state;
    // a popped balloon is no item used; a berry stolen and eaten is the thief's
    let i = &st.sides[1].mons[0];
    assert_eq!((i.item, i.last_item), (ItemId::NONE, ItemId::NONE));
    assert!(st.sides[0].mons[1].ate_berry && !st.sides[1].mons[1].ate_berry);
    assert_eq!(st.sides[1].mons[1].item, ItemId::NONE);
}

#[test]
fn harvest_takes_the_berry_back_and_clears_last_item() {
    let s = follow(&[
        "|",
        "|move|p1a: Garchomp|U-turn|p2b: Sinistcha",
        "|-damage|p2b: Sinistcha|40/100",
        "|-enditem|p2b: Sinistcha|Sitrus Berry|[eat]",
        "|-heal|p2b: Sinistcha|65/100|[from] item: Sitrus Berry",
        "|",
        "|upkeep",
        "|turn|2",
        "|",
        "|",
        "|-item|p2b: Sinistcha|Sitrus Berry|[from] ability: Harvest",
        "|upkeep",
        "|turn|3",
    ]);
    let sheets = |t: &mut [Vec<MonSpec>; 2]| {
        t[1][1].item = it("Sitrus Berry");
        t[1][1].ability = ab("Harvest");
    };
    let m = built_with(&s, 2, sheets).state.sides[1].mons[1];
    assert_eq!((m.item, m.last_item, m.ate_berry), (ItemId::NONE, it("Sitrus Berry"), true));
    let m = built_with(&s, 3, sheets).state.sides[1].mons[1];
    assert_eq!((m.item, m.last_item), (it("Sitrus Berry"), ItemId::NONE));
    assert_ne!(m.item_order, 0);
}

#[test]
fn symbiosis_passes_the_item_to_the_ally_with_a_new_order() {
    let s = follow(&[
        "|",
        "|move|p1a: Garchomp|U-turn|p2b: Sinistcha",
        "|-enditem|p1a: Garchomp|Sitrus Berry|[eat]",
        "|-activate|p1b: Kingambit|ability: Symbiosis|Choice Scarf|[of] p1a: Garchomp",
        "|",
        "|upkeep",
        "|turn|2",
    ]);
    let sheets = |t: &mut [Vec<MonSpec>; 2]| {
        t[0][0].item = it("Sitrus Berry");
        t[0][1].item = it("Choice Scarf");
        t[0][1].ability = ab("Symbiosis");
    };
    let st = built_with(&s, 2, sheets).state;
    let (g, k) = (&st.sides[0].mons[0], &st.sides[0].mons[1]);
    assert_eq!((g.item, k.item, k.item_order), (it("Choice Scarf"), ItemId::NONE, 0));
    let top = st.sides.iter().flat_map(|sd| sd.mons[..4].iter().flat_map(|m| [m.ab_order, m.item_order])).max().unwrap();
    assert_eq!(g.item_order, top);
}

#[test]
fn leppa_berry_gives_ten_pp_back_to_the_move_named() {
    let eq = "|move|p1a: Garchomp|Earthquake|p2a: Incineroar|[spread] p1b,p2a,p2b";
    let s = follow(&[
        "|",
        eq,
        "|",
        "|upkeep",
        "|turn|2",
        "|",
        eq,
        "|-enditem|p1a: Garchomp|Leppa Berry|[eat]",
        "|-activate|p1a: Garchomp|item: Leppa Berry|Earthquake|[consumed]",
        "|",
        "|upkeep",
        "|turn|3",
    ]);
    let st = built_with(&s, 3, |t| t[0][0].item = it("Leppa Berry")).state;
    let (now, max) = pp(&st, 0, 0, "Earthquake");
    assert_eq!(now, (max - 4 + 10).min(max));
}

#[test]
fn pressure_on_a_hidden_target_is_taken_only_when_every_foe_standing_has_it() {
    let s = follow(&["|", "|move|p1a: Garchomp|U-turn||[still]", "|-fail|p1a: Garchomp", "|", "|upkeep", "|turn|2"]);
    // one foe with Pressure: no point more, a fill
    let b = built(&s, 2);
    let (now, max) = pp(&b.state, 0, 0, "U-turn");
    assert_eq!(max - now, 1);
    assert!(b.fills.iter().any(|f| f.rule == PRESSURE_UNSEEN && f.side == 0 && f.at == 0));
    // both foes with it: a point more (the ally could still have been the target: a fill)
    let b = built_with(&s, 2, |t| t[1][1].ability = abilities::PRESSURE);
    let (now, max) = pp(&b.state, 0, 0, "U-turn");
    assert_eq!(max - now, 2);
    assert!(b.fills.iter().any(|f| f.rule == PRESSURE_UNSEEN));
}

#[test]
fn a_pressure_holder_under_gastro_acid_takes_no_point() {
    let s = follow(&[
        "|",
        "|move|p1b: Kingambit|Gastro Acid|p2a: Incineroar",
        "|-start|p2a: Incineroar|Gastro Acid",
        "|",
        "|upkeep",
        "|turn|2",
        "|",
        "|move|p1a: Garchomp|U-turn|p2a: Incineroar",
        "|-damage|p2a: Incineroar|80/100",
        "|move|p1b: Kingambit|U-turn||[still]",
        "|-fail|p1b: Kingambit",
        "|",
        "|upkeep",
        "|turn|3",
    ]);
    let b = built_with(&s, 3, |t| t[0][1].moves[1] = mv("Gastro Acid"));
    // the use only: Incineroar's Pressure is suppressed, at the shown target and the hidden one alike
    let (now, max) = pp(&b.state, 0, 0, "U-turn");
    assert_eq!(max - now, 1);
    let (now, max) = pp(&b.state, 0, 1, "U-turn");
    assert_eq!(max - now, 1);
    assert!(b.fills.iter().all(|f| f.rule != PRESSURE_UNSEEN));
}

#[test]
fn a_move_with_no_target_pays_no_pressure() {
    let s = follow(&["|", "|move|p1a: Garchomp|U-turn|p2: Incineroar|[notarget]", "|-fail|p1a: Garchomp", "|", "|upkeep", "|turn|2"]);
    let b = built(&s, 2);
    let (now, max) = pp(&b.state, 0, 0, "U-turn");
    assert_eq!(max - now, 1);
    assert!(b.fills.iter().all(|f| f.rule != PRESSURE_UNSEEN));
}

#[test]
fn a_choice_lock_failure_takes_no_pp() {
    let s = follow(&[
        "|",
        "|move|p1a: Garchomp|Substitute|p1a: Garchomp",
        "|-start|p1a: Garchomp|Substitute",
        "|-damage|p1a: Garchomp|75/100",
        "|",
        "|upkeep",
        "|turn|2",
        "|",
        "|move|p1a: Garchomp|U-turn||[still]",
        "|-fail|p1a: Garchomp",
        "|",
        "|upkeep",
        "|turn|3",
    ]);
    let st = built_with(&s, 3, |t| t[0][0].item = it("Choice Scarf")).state;
    let (now, max) = pp(&st, 0, 0, "U-turn");
    assert_eq!(now, max);
    assert!(!st.sides[0].mons[0].moves[3].used);
    // with no Choice item the move was used
    let st = built(&s, 3).state;
    assert!(st.sides[0].mons[0].moves[3].used);
}

#[test]
fn dragon_darts_pays_pressure_on_the_target_and_its_ally() {
    let s = follow(&["|", "|move|p1a: Garchomp|Dragon Darts|p2b: Sinistcha", "|-damage|p2b: Sinistcha|80/100", "|", "|upkeep", "|turn|2"]);
    let st = built_with(&s, 2, |t| t[0][0].moves[3] = mv("Dragon Darts")).state;
    let (now, max) = pp(&st, 0, 0, "Dragon Darts");
    assert_eq!(max - now, 2);
}

#[test]
fn a_move_at_one_foe_that_went_at_both_pays_pressure_for_each_foe_standing() {
    let line = |spread: &str| format!("|move|p1a: Garchomp|Expanding Force|p2b: Sinistcha{}", spread);
    let (one, both) = (line(""), line("|[spread] p2a,p2b"));
    let game = |l: &str| follow(&["|", l, "|-damage|p2a: Incineroar|80/100", "|-damage|p2b: Sinistcha|80/100", "|", "|upkeep", "|turn|2"]);
    let force = |t: &mut [Vec<MonSpec>; 2]| t[0][0].moves[3] = mv("Expanding Force");
    // at both foes: one for the use and one for Incineroar's Pressure
    let st = built_with(&game(&both), 2, force).state;
    let (now, max) = pp(&st, 0, 0, "Expanding Force");
    assert_eq!(max - now, 2);
    // at Sinistcha alone: no Pressure
    let st = built_with(&game(&one), 2, force).state;
    let (now, max) = pp(&st, 0, 0, "Expanding Force");
    assert_eq!(max - now, 1);
}

#[test]
fn expanding_force_in_psychic_terrain_pays_pressure_on_both_foes_with_no_spread_tag() {
    let game = |terrain: bool| {
        let mut body = vec!["|"];
        if terrain {
            body.push("|-fieldstart|move: Psychic Terrain");
        }
        body.extend_from_slice(&["|move|p1a: Garchomp|Expanding Force|p2b: Sinistcha", "|-damage|p2b: Sinistcha|80/100", "|", "|upkeep", "|turn|2"]);
        follow(&body)
    };
    let force = |t: &mut [Vec<MonSpec>; 2]| t[0][0].moves[3] = mv("Expanding Force");
    let st = built_with(&game(true), 2, force).state;
    let (now, max) = pp(&st, 0, 0, "Expanding Force");
    assert_eq!(max - now, 2);
    let st = built_with(&game(false), 2, force).state;
    let (now, max) = pp(&st, 0, 0, "Expanding Force");
    assert_eq!(max - now, 1);
}

#[test]
fn a_mega_draws_one_ability_order_and_a_guard_draws_one() {
    let s = follow(&[
        "|",
        "|detailschange|p1a: Garchomp|Garchomp-Mega, L50",
        "|-mega|p1a: Garchomp|Garchomp|Garchompite",
        "|move|p1b: Kingambit|Wide Guard|p1b: Kingambit",
        "|-singleturn|p1b: Kingambit|Wide Guard",
        "|",
        "|upkeep",
        "|turn|2",
    ]);
    // four Pokémon came in with an ability and an item each: orders 1 to 8; the Mega 9; Wide Guard 10
    let rec = s[2].record.as_ref().unwrap();
    assert_eq!(rec.sides[0].mons[0].t.ab_order, 9);
    assert_eq!(rec.t.order, 10);
}

#[test]
fn an_item_gone_draws_no_order_on_switching_in() {
    let s = follow(&[
        "|",
        "|move|p2a: Incineroar|Knock Off|p1b: Kingambit",
        "|-enditem|p1b: Kingambit|Leftovers|[from] move: Knock Off|[of] p2a: Incineroar",
        "|",
        "|upkeep",
        "|turn|2",
        "|",
        "|switch|p1b: Tatsugiri|Tatsugiri, L50|100/100",
        "|",
        "|upkeep",
        "|turn|3",
        "|",
        "|switch|p1b: Kingambit|Kingambit, L50|100/100",
        "|",
        "|upkeep",
        "|turn|4",
    ]);
    let rec = s[4].record.as_ref().unwrap();
    // Tatsugiri 9 and 10; Kingambit's ability 11 and no item order
    assert_eq!(rec.t.order, 11);
    assert_eq!(rec.sides[0].mons[1].t.item_order, 0);
}

#[test]
fn a_failed_trick_with_its_target_hidden_puts_the_foes_item_back_with_no_order() {
    let s = follow(&["|", "|move|p1a: Garchomp|Trick||[still]", "|-fail|p1a: Garchomp", "|", "|upkeep", "|turn|2"]);
    let sheets = |t: &mut [Vec<MonSpec>; 2]| {
        t[0][0].item = it("Garchompite");
        t[1][0].item = it("Leftovers");
    };
    let b = built_with(&s, 2, sheets);
    // the user's stone stays held; the one foe whose item could be taken has it back with no order
    assert_ne!(b.state.sides[0].mons[0].item_order, 0);
    assert_eq!(b.state.sides[1].mons[0].item, it("Leftovers"));
    assert_eq!(b.state.sides[1].mons[0].item_order, 0);
    assert!(b.fills.iter().any(|f| f.rule == TRICK_UNSEEN && f.side == 1 && f.at == 0));
}

#[test]
fn a_hidden_location_used_again_by_a_locked_line_that_does_not_show_it_is_past_the_exemption() {
    let s = follow(&[
        "|",
        "|move|p1a: Garchomp|Solar Beam||[still]",
        "|-prepare|p1a: Garchomp|Solar Beam",
        "|",
        "|upkeep",
        "|turn|2",
        "|",
        "|move|p1a: Garchomp|Solar Beam||[from] lockedmove|[notarget]",
        "|-notarget|p1a: Garchomp",
        "|",
        "|upkeep",
        "|turn|3",
    ]);
    let t = |k: usize| built_with(&s, k, |t| t[0][0].moves[3] = mv("Solar Beam")).fills;
    // while charging: the hidden location of the choice
    assert!(t(2).iter().any(|f| f.rule == TLOC_NOT_SHOWN && f.side == 0 && f.at == 0));
    // after the second line, which named no target: kept, no longer under the exemption
    let after = t(3);
    assert!(after.iter().any(|f| f.rule == TLOC_KEPT && f.side == 0 && f.at == 0));
    assert!(after.iter().all(|f| f.rule != TLOC_NOT_SHOWN));
}

#[test]
fn a_two_turn_moves_hidden_location_is_settled_by_its_second_line() {
    let s = follow(&[
        "|",
        "|move|p1a: Garchomp|Solar Beam||[still]",
        "|-prepare|p1a: Garchomp|Solar Beam",
        "|",
        "|upkeep",
        "|turn|2",
        "|",
        "|move|p1a: Garchomp|Solar Beam|p2b: Sinistcha|[from] lockedmove",
        "|-damage|p2b: Sinistcha|60/100",
        "|",
        "|upkeep",
        "|turn|3",
    ]);
    let b = built_with(&s, 2, |t| t[0][0].moves[3] = mv("Solar Beam"));
    assert_eq!(b.state.sides[0].mons[0].last_move_tloc, 2);
    assert!(b.fills.iter().all(|f| f.rule != TLOC_NOT_SHOWN));
}

#[test]
fn supersweet_syrup_is_spent_for_the_battle_and_supreme_overlord_counts_the_fallen() {
    let s = follow(&[
        "|",
        "|-ability|p2a: Incineroar|Supersweet Syrup",
        "|move|p2b: Sinistcha|Dark Pulse|p1a: Garchomp",
        "|-damage|p1a: Garchomp|0 fnt",
        "|faint|p1a: Garchomp",
        "|",
        "|upkeep",
        "|",
        "|switch|p1a: Dondozo|Dondozo, L50|100/100",
        "|turn|2",
        "|",
        "|switch|p1b: Tatsugiri|Tatsugiri, L50|100/100",
        "|",
        "|upkeep",
        "|turn|3",
        "|",
        "|switch|p1b: Kingambit|Kingambit, L50|100/100",
        "|-activate|p1b: Kingambit|ability: Supreme Overlord",
        "|",
        "|upkeep",
        "|turn|4",
    ]);
    let sheets = |t: &mut [Vec<MonSpec>; 2]| {
        t[1][0].ability = ab("Supersweet Syrup");
        t[0][1].ability = ab("Supreme Overlord");
    };
    let n = s.len() - 1;
    let st = built_with(&s, n, sheets).state;
    assert_ne!(st.sides[1].mons[0].ab_battle & abb::SYRUP, 0);
    assert_eq!(st.sides[0].mons[1].ab_data, 1);
}

#[test]
fn berserk_keeps_waiting_on_a_holder_the_hit_knocked_out_and_not_on_one_left_standing() {
    let s = follow(&[
        "|",
        "|move|p1a: Garchomp|U-turn|p2b: Sinistcha",
        "|-damage|p2b: Sinistcha|40/100",
        "|",
        "|switch|p1a: Dondozo|Dondozo, L50|100/100|[from] U-turn",
        "|move|p1b: Kingambit|U-turn|p2a: Incineroar",
        "|-damage|p2a: Incineroar|0 fnt",
        "|faint|p2a: Incineroar",
        "|",
        "|switch|p1b: Garchomp|Garchomp, L50|100/100|[from] U-turn",
        "|",
        "|upkeep",
        "|",
        "|switch|p2a: Dragonite|Dragonite, L50|100/100",
        "|turn|2",
    ]);
    let sheets = |t: &mut [Vec<MonSpec>; 2]| {
        t[1][0].ability = ab("Berserk");
        t[1][1].ability = ab("Berserk");
    };
    let k = s.iter().position(|x| x.decision.as_ref().map_or(false, |d| d.kind == Kind::EndReplace)).unwrap();
    let st = built_with(&s, k, sheets).state;
    assert_ne!(st.sides[1].mons[0].ab_flags & abf::PENDING, 0);
    assert_eq!(st.sides[1].mons[1].ab_flags & abf::PENDING, 0);
}

#[test]
fn baton_pass_hands_the_boosts_on() {
    let s = follow(&[
        "|",
        "|move|p1a: Garchomp|Swords Dance|p1a: Garchomp",
        "|-boost|p1a: Garchomp|atk|2",
        "|",
        "|upkeep",
        "|turn|2",
        "|",
        "|move|p1a: Garchomp|Baton Pass|p1a: Garchomp",
        "|",
        "|switch|p1a: Dondozo|Dondozo, L50|100/100|[from] Baton Pass",
        "|",
        "|upkeep",
        "|turn|3",
    ]);
    let st = built(&s, s.len() - 1).state;
    assert_eq!(st.sides[0].mons[2].boosts[0], 2);
    assert_eq!(st.sides[0].mons[0].boosts[0], 0);
}

#[test]
fn a_substitute_handed_on_by_shed_tail_has_its_makers_hp() {
    let s = follow(&[
        "|",
        "|move|p1a: Garchomp|Shed Tail|p1a: Garchomp",
        "|-start|p1a: Garchomp|Substitute|[from] move: Shed Tail",
        "|-damage|p1a: Garchomp|50/100",
        "|",
        "|switch|p1a: Dondozo|Dondozo, L50|100/100|[from] Shed Tail",
        "|",
        "|upkeep",
        "|turn|2",
    ]);
    let st = built(&s, s.len() - 1).state;
    let (g, d) = (st.sides[0].mons[0].maxhp, st.sides[0].mons[2].maxhp);
    assert_ne!(g / 4, d / 4);
    let p = &st.sides[0].pos[0];
    let sub = p.volatiles[..p.nvolatiles as usize].iter().find(|v| v.id == conds::SUBSTITUTE).expect("the Substitute handed on");
    assert_eq!(sub.hp, 2 * (g / 4) as i16);
}

#[test]
fn reflect_type_copies_the_targets_types() {
    let s = follow(&[
        "|",
        "|move|p2a: Incineroar|Reflect Type|p1a: Garchomp",
        "|-start|p2a: Incineroar|typechange|[from] move: Reflect Type|[of] p1a: Garchomp",
        "|",
        "|upkeep",
        "|turn|2",
    ]);
    let i = &built(&s, 2).state.sides[1].mons[0];
    assert_eq!(i.types, species_named("Garchomp").unwrap().data().types);
}

#[test]
fn a_flung_berry_is_eaten_by_its_target() {
    let s = follow(&[
        "|",
        "|move|p1a: Garchomp|Fling|p2a: Incineroar",
        "|-enditem|p1a: Garchomp|Sitrus Berry|[from] move: Fling",
        "|-damage|p2a: Incineroar|80/100",
        "|",
        "|upkeep",
        "|turn|2",
    ]);
    let st = built_with(&s, 2, |t| t[0][0].item = it("Sitrus Berry")).state;
    let (g, i) = (&st.sides[0].mons[0], &st.sides[1].mons[0]);
    assert_eq!((g.item, g.last_item, g.ate_berry), (ItemId::NONE, it("Sitrus Berry"), false));
    assert!(i.ate_berry);
}

#[test]
fn a_fainted_pokemon_keeps_its_status_until_its_side_can_replace_it() {
    let s = follow(&[
        "|",
        "|move|p2a: Incineroar|Toxic|p1a: Garchomp",
        "|-status|p1a: Garchomp|tox",
        "|move|p2b: Sinistcha|U-turn|p1a: Garchomp",
        "|-damage|p1a: Garchomp|0 fnt",
        "|faint|p1a: Garchomp",
        "|",
        "|switch|p2b: Dragonite|Dragonite, L50|100/100|[from] U-turn",
        "|",
        "|upkeep",
        "|",
        "|switch|p1a: Dondozo|Dondozo, L50|100/100",
        "|turn|2",
    ]);
    let kinds: Vec<Kind> = s.iter().filter_map(|x| x.decision.as_ref()).map(|d| d.kind).collect();
    let mid = kinds.iter().position(|&k| k == Kind::MidReplace).unwrap() + (s.len() - kinds.len());
    let end = kinds.iter().position(|&k| k == Kind::EndReplace).unwrap() + (s.len() - kinds.len());
    assert_eq!(built(&s, mid).state.sides[0].mons[0].status, Status::Tox);
    assert_eq!(built(&s, end).state.sides[0].mons[0].status, Status::None);
}

#[test]
fn a_pivot_user_is_flagged_at_the_mid_turn_replace_and_a_fainted_one_is_not() {
    let s = follow(&[
        "|",
        "|move|p2a: Incineroar|Dark Pulse|p1b: Kingambit",
        "|-damage|p1b: Kingambit|0 fnt",
        "|faint|p1b: Kingambit",
        "|move|p1a: Garchomp|U-turn|p2a: Incineroar",
        "|-damage|p2a: Incineroar|80/100",
        "|",
        "|switch|p1a: Dondozo|Dondozo, L50|100/100|[from] U-turn",
        "|",
        "|upkeep",
        "|",
        "|switch|p1b: Tatsugiri|Tatsugiri, L50|100/100",
        "|turn|2",
    ]);
    let b = built(&s, 2);
    assert_eq!(s[2].decision.as_ref().unwrap().kind, Kind::MidReplace);
    let sd = &b.state.sides[0];
    assert!(sd.mons[0].switch_flag && sd.mons[0].skip_pursuit);
    assert_eq!(sd.mons[0].switch_flag_move, moves::UTURN);
    // a Pokémon that fainted is flagged only at the turn's end
    assert!(!sd.mons[1].switch_flag);
    let b = built(&s, 3);
    assert_eq!(s[3].decision.as_ref().unwrap().kind, Kind::EndReplace);
    assert!(b.state.sides[0].mons[1].switch_flag);
}

#[test]
fn emergency_exit_in_the_residual_flags_its_pokemon_at_the_end_of_turn_replace() {
    let s = follow(&[
        "|",
        "|move|p1b: Kingambit|Will-O-Wisp|p2a: Incineroar",
        "|-status|p2a: Incineroar|brn",
        "|move|p1a: Garchomp|Earthquake|p2a: Incineroar",
        "|-damage|p2a: Incineroar|55/100 brn",
        "|",
        "|-damage|p2a: Incineroar|49/100 brn|[from] brn",
        "|upkeep",
        "|-activate|p2a: Incineroar|ability: Emergency Exit",
        "|",
        "|switch|p2a: Dragonite|Dragonite, L50|100/100",
        "|turn|2",
    ]);
    assert_eq!(s[2].decision.as_ref().unwrap().kind, Kind::EndReplace);
    let m = &built(&s, 2).state.sides[1].mons[0];
    assert!(m.switch_flag && m.skip_pursuit);
    assert_eq!(m.switch_flag_move, MoveId::NONE);
}

#[test]
fn wish_stays_on_the_position_until_the_next_turns_residual() {
    let s = follow(&[
        "|",
        "|move|p1a: Garchomp|Wish|p1a: Garchomp",
        "|",
        "|upkeep",
        "|turn|2",
        "|",
        "|upkeep",
        "|turn|3",
    ]);
    let b = built(&s, 2);
    let w = *b.state.sides[0].pos[0].slot_cond(conds::WISH).unwrap();
    assert_eq!((w.data as u16, w.source, w.turn), ((b.state.sides[0].mons[0].maxhp / 2).max(1), 0, 0));
    assert!(built(&s, 3).state.sides[0].pos[0].slot_cond(conds::WISH).is_none());
}

#[test]
fn a_failed_wish_sets_nothing() {
    let s = follow(&["|", "|move|p1a: Garchomp|Wish|p1a: Garchomp", "|-fail|p1a: Garchomp", "|", "|upkeep", "|turn|2"]);
    assert!(built(&s, 2).state.sides[0].pos[0].slot_conds().is_empty());
}

#[test]
fn weather_set_after_the_residual_keeps_its_whole_length_for_the_next_turn() {
    let s = follow(&[
        "|",
        "|move|p2a: Incineroar|Dark Pulse|p1a: Garchomp",
        "|-damage|p1a: Garchomp|0 fnt",
        "|faint|p1a: Garchomp",
        "|",
        "|upkeep",
        "|",
        "|switch|p1a: Dondozo|Dondozo, L50|100/100",
        "|-weather|RainDance|[from] ability: Drizzle|[of] p1a: Dondozo",
        "|turn|2",
    ]);
    let b = built(&s, 3);
    assert_eq!(s[3].decision.as_ref().unwrap().kind, Kind::Turn);
    assert_eq!((b.state.field.weather.id, b.state.field.weather.duration), (conds::RAINDANCE, 5));
}

#[test]
fn turn_start_flags_at_a_replace_are_those_of_the_turn_start() {
    let s = follow(&[
        "|",
        "|move|p1a: Garchomp|Taunt|p2a: Incineroar",
        "|-start|p2a: Incineroar|move: Taunt",
        "|move|p2a: Incineroar|Dark Pulse|p1b: Kingambit",
        "|-damage|p1b: Kingambit|0 fnt",
        "|faint|p1b: Kingambit",
        "|",
        "|upkeep",
        "|",
        "|switch|p1b: Dondozo|Dondozo, L50|100/100",
        "|turn|2",
    ]);
    let protect = |b: &Built| b.state.sides[1].mons[0].moves[2].disabled;
    // the replace keeps the flags set before the Taunt; the next turn start sets them again
    assert!(!protect(&built(&s, 2)));
    assert!(protect(&built(&s, 3)));
}

#[test]
fn stone_axe_rocks_are_caused_by_the_pokemon_hit() {
    let s = follow(&[
        "|",
        "|move|p1a: Garchomp|Stone Axe|p2b: Sinistcha",
        "|-damage|p2b: Sinistcha|60/100",
        "|-sidestart|p2: p2|Stealth Rock",
        "|",
        "|upkeep",
        "|turn|2",
    ]);
    let b = built(&s, 2);
    let c = b.state.sides[1].conds().iter().find(|c| c.id == conds::STEALTHROCK).copied().unwrap();
    assert_eq!(c.source, 4 + 1);
}

#[test]
fn a_locked_pokemon_that_chooses_a_switch_ended_its_lock_on_its_last_use() {
    let s = follow(&[
        "|",
        "|move|p1a: Garchomp|Outrage|p2a: Incineroar",
        "|-damage|p2a: Incineroar|70/100",
        "|",
        "|upkeep",
        "|turn|2",
        "|",
        "|move|p1a: Garchomp|Outrage|p2a: Incineroar|[from] lockedmove",
        "|-damage|p2a: Incineroar|40/100",
        "|",
        "|upkeep",
        "|turn|3",
        "|",
        "|switch|p1a: Dondozo|Dondozo, L50|100/100",
        "|",
        "|upkeep",
        "|turn|4",
    ]);
    // the turn-three decision: the lock was two uses long, so it is gone
    assert!(built(&s, 3).state.vols((0, 0)).iter().all(|v| v.id != conds::LOCKEDMOVE));
}

#[test]
fn a_choice_item_locks_the_first_move_used_and_protect_counts_its_stall() {
    let s = follow(&[
        "|",
        "|move|p2a: Incineroar|Protect|p2a: Incineroar",
        "|-singleturn|p2a: Incineroar|Protect",
        "|move|p1a: Garchomp|Earthquake|p1a: Garchomp|[spread] p2a,p2b",
        "|-activate|p2a: Incineroar|move: Protect",
        "|-damage|p2b: Sinistcha|60/100",
        "|",
        "|upkeep",
        "|turn|2",
    ]);
    let b = built_with(&s, 2, |t| t[0][0].item = it("Choice Scarf"));
    let lock = b.state.vols((0, 0)).iter().find(|v| v.id == conds::CHOICELOCK).copied().unwrap();
    assert_eq!(lock.mv, mv("Earthquake"));
    // with no Choice item there is no lock
    assert!(built(&s, 2).state.vols((0, 0)).iter().all(|v| v.id != conds::CHOICELOCK));
    let stall = built(&s, 2).state.vols((1, 0)).iter().find(|v| v.id == conds::STALL).copied().unwrap();
    assert_eq!((stall.counter, stall.duration), (3, 1));
}

#[test]
fn confusion_takes_its_turns_left_from_the_end_line_that_follows() {
    let s = follow(&[
        "|",
        "|move|p2a: Incineroar|Confuse Ray|p1a: Garchomp",
        "|-start|p1a: Garchomp|confusion",
        "|",
        "|upkeep",
        "|turn|2",
        "|",
        "|-activate|p1a: Garchomp|confusion",
        "|move|p1a: Garchomp|Earthquake|p1a: Garchomp|[spread] p2a,p2b",
        "|-damage|p2a: Incineroar|60/100",
        "|-damage|p2b: Sinistcha|60/100",
        "|",
        "|upkeep",
        "|turn|3",
        "|",
        "|-end|p1a: Garchomp|confusion",
        "|move|p1a: Garchomp|Earthquake|p1a: Garchomp|[spread] p2a,p2b",
        "|-damage|p2a: Incineroar|20/100",
        "|-damage|p2b: Sinistcha|20/100",
        "|",
        "|upkeep",
        "|turn|4",
    ]);
    let data = |k: usize| built(&s, k).state.vols((0, 0)).iter().find(|v| v.id == conds::CONFUSION).map(|v| v.data);
    // two checks before it ended: two left at the turn-two decision, one at the turn-three decision
    assert_eq!(data(2), Some(2));
    assert_eq!(data(3), Some(1));
    assert!(built(&s, 2).fills.iter().all(|f| f.rule != DRAWN_LEAST));
}

/// The step of turn `n`'s decision.
fn turn_step(s: &[Step], n: u32) -> usize {
    s.iter().position(|x| x.decision.as_ref().map_or(false, |d| d.kind == Kind::Turn && d.turn == n)).unwrap()
}

#[test]
fn move_results_follow_their_fail_and_block_lines() {
    let s = follow(&[
        "|",
        "|move|p1a: Garchomp|Substitute|p1a: Garchomp",
        "|-fail|p1a: Garchomp|move: Substitute",
        "|move|p1b: Kingambit|Teatime|p1b: Kingambit",
        "|-fail|p1b: Kingambit|move: Teatime",
        "|move|p2a: Incineroar|Rest|p2a: Incineroar",
        "|-fail|p2a: Incineroar|heal",
        "|move|p2b: Sinistcha|Spore|p1a: Garchomp",
        "|-activate|p1a: Garchomp|move: Safeguard",
        "|",
        "|upkeep",
        "|turn|2",
    ]);
    let st = built(&s, turn_step(&s, 2)).state;
    let last = |side: usize, slot: usize| st.sides[side].mons[slot].move_last_turn_result;
    // Substitute's own fail line is a failure; Teatime's leaves no result; Rest at full HP fails
    assert_eq!((last(0, 0), last(0, 1), last(1, 0)), (MoveResult::False, MoveResult::Null, MoveResult::False));
    // a status move kept off its only target by Safeguard fails and leaves no hit entry
    assert_eq!(last(1, 1), MoveResult::False);
    assert_eq!(st.sides[0].mons[0].nattacked, 0);
}

#[test]
fn hit_entries_count_each_dart_skip_capped_boosts_and_a_bounced_move() {
    let s = follow(&[
        "|",
        "|move|p1a: Garchomp|Dragon Darts|p2a: Incineroar",
        "|-damage|p2a: Incineroar|80/100",
        "|-anim|p1a: Garchomp|Dragon Darts|p2a: Incineroar",
        "|-damage|p2a: Incineroar|70/100",
        "|move|p2b: Sinistcha|Decorate|p2a: Incineroar",
        "|-boost|p2a: Incineroar|atk|0",
        "|-boost|p2a: Incineroar|spa|0",
        "|move|p2a: Incineroar|Taunt|p1b: Kingambit",
        "|move|p1b: Kingambit|Taunt|p2a: Incineroar|[from] ability: Magic Bounce",
        "|-start|p2a: Incineroar|move: Taunt",
        "|",
        "|upkeep",
        "|turn|2",
    ]);
    let st = built(&s, turn_step(&s, 2)).state;
    let inc = &st.sides[1].mons[0];
    // two darts on one target: one entry, two hits; Decorate at the limit adds none; the bounced Taunt one
    assert_eq!(inc.times_attacked, 2);
    assert_eq!(inc.nattacked, 2);
    assert_eq!((inc.attacked[0].source, inc.attacked[0].numeric), (0, true));
    assert_eq!((inc.attacked[1].source, inc.attacked[1].numeric), (1, false));
    assert_eq!(st.sides[1].mons[1].move_last_turn_result, MoveResult::False);
    // the Pokémon that bounced the move was not hit by it; the move fails for its user
    assert_eq!(st.sides[0].mons[1].nattacked, 0);
    assert_eq!(inc.move_last_turn_result, MoveResult::False);
}

#[test]
fn a_foreseen_hit_writes_an_entry_and_its_users_damage_and_stays_the_active_move() {
    let s = follow(&[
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
        "|-end|p2a: Incineroar|move: Future Sight",
        "|-damage|p2a: Incineroar|60/100",
        "|",
        "|upkeep",
        "|turn|4",
    ]);
    let st = built(&s, turn_step(&s, 4)).state;
    let inc = &st.sides[1].mons[0];
    assert_eq!((inc.nattacked, inc.times_attacked, inc.attacked[0].source), (1, 1, 0));
    assert!(st.sides[0].mons[0].last_damage > 0);
    assert_eq!((st.active_pokemon, st.active_target), (0, 4));
}

#[test]
fn stat_drop_marks_stay_through_a_faint_and_a_moves_hp_cost_is_no_hurt() {
    let s = follow(&[
        "|",
        "|move|p1a: Garchomp|Substitute|p1a: Garchomp",
        "|-start|p1a: Garchomp|Substitute",
        "|-damage|p1a: Garchomp|75/100",
        "|move|p2a: Incineroar|Snarl|p1b: Kingambit",
        "|-damage|p1b: Kingambit|10/100",
        "|-unboost|p1b: Kingambit|spa|1",
        "|move|p2b: Sinistcha|Shadow Ball|p1b: Kingambit",
        "|-damage|p1b: Kingambit|0 fnt",
        "|faint|p1b: Kingambit",
        "|",
        "|upkeep",
        "|",
        "|switch|p1b: Dondozo|Dondozo, L50|100/100",
        "|turn|2",
    ]);
    let k = s.iter().position(|x| x.decision.as_ref().map_or(false, |d| d.kind == Kind::EndReplace)).unwrap();
    let st = built(&s, k).state;
    assert!(st.sides[0].mons[1].stats_lowered_this_turn);
    assert_eq!(st.sides[0].mons[0].hurt_this_turn, None);
}

#[test]
fn used_type_and_target_location_of_moves_with_no_target_choice() {
    let s = follow(&[
        "|",
        "|move|p1a: Garchomp|Curse|p1a: Garchomp",
        "|-unboost|p1a: Garchomp|spe|1",
        "|-boost|p1a: Garchomp|atk|1",
        "|-boost|p1a: Garchomp|def|1",
        "|move|p1b: Kingambit|Struggle|p2a: Incineroar",
        "|-damage|p2a: Incineroar|90/100",
        "|-damage|p1b: Kingambit|80/100|[from] Recoil",
        "|",
        "|upkeep",
        "|turn|2",
    ]);
    let st = built(&s, turn_step(&s, 2)).state;
    // Curse by a Pokémon that is not a Ghost is aimed at itself: its own location
    assert_eq!(st.sides[0].mons[0].last_move_tloc, -1);
    assert_eq!(st.sides[0].mons[1].last_move_used_type, Type::Typeless);
}

#[test]
fn an_instructed_move_is_a_move_action_of_its_own_even_when_it_cannot_be_used() {
    let s = follow(&[
        "|",
        "|move|p1a: Garchomp|Earthquake|p2a: Incineroar|[spread] p1b,p2a,p2b",
        "|-damage|p1b: Kingambit|90/100",
        "|-damage|p2a: Incineroar|90/100",
        "|-damage|p2b: Sinistcha|90/100",
        "|move|p1b: Kingambit|Instruct|p1a: Garchomp",
        "|-singleturn|p1a: Garchomp|move: Instruct|[of] p1b: Kingambit",
        "|cant|p1a: Garchomp|move: Taunt|Earthquake",
        "|",
        "|upkeep",
        "|turn|2",
    ]);
    let st = built(&s, turn_step(&s, 2)).state;
    assert_eq!((st.sides[0].mons[0].active_move_actions, st.sides[0].mons[1].active_move_actions), (2, 1));
}

#[test]
fn a_lock_blocked_on_its_first_turn_ends_with_no_line() {
    let s = follow(&[
        "|",
        "|move|p2a: Incineroar|Protect|p2a: Incineroar",
        "|-singleturn|p2a: Incineroar|Protect",
        "|move|p1a: Garchomp|Outrage|p2a: Incineroar",
        "|-activate|p2a: Incineroar|move: Protect",
        "|",
        "|upkeep",
        "|turn|2",
    ]);
    assert!(built(&s, turn_step(&s, 2)).state.vols((0, 0)).iter().all(|v| v.id != conds::LOCKEDMOVE));
}

#[test]
fn commanders_two_conditions_stay_with_no_line_after_the_first() {
    let s = follow(&[
        "|",
        "|switch|p1a: Tatsugiri|Tatsugiri, L50|100/100",
        "|switch|p1b: Dondozo|Dondozo, L50|100/100",
        "|-activate|p1a: Tatsugiri|ability: Commander|[of] p1b: Dondozo",
        "|",
        "|upkeep",
        "|turn|2",
        "|",
        "|upkeep",
        "|turn|3",
    ]);
    for n in [2, 3] {
        let st = built(&s, turn_step(&s, n)).state;
        assert!(st.vols((0, 3)).iter().any(|v| v.id == conds::COMMANDING));
        assert!(st.vols((0, 2)).iter().any(|v| v.id == conds::COMMANDED));
    }
}

#[test]
fn revival_blessing_brings_back_the_fallen_with_its_knock_out_hit_kept() {
    let s = follow(&[
        "|",
        "|move|p2a: Incineroar|Flare Blitz|p1b: Kingambit",
        "|-damage|p1b: Kingambit|0 fnt",
        "|faint|p1b: Kingambit",
        "|",
        "|upkeep",
        "|",
        "|switch|p1b: Dondozo|Dondozo, L50|100/100",
        "|turn|2",
        "|",
        "|move|p1a: Garchomp|Revival Blessing|p1a: Garchomp",
        "|",
        "|-heal|p1: Kingambit|50/100|[from] move: Revival Blessing",
        "|",
        "|upkeep",
        "|turn|3",
    ]);
    let st = built(&s, turn_step(&s, 3)).state;
    let k = &st.sides[0].mons[1];
    assert!(!k.fainted && k.hp > 0);
    assert_eq!((k.nattacked, k.attacked[0].source, k.times_attacked), (1, 4, 1));
}

#[test]
fn heals_on_the_side_absorbing_abilities_and_a_broken_substitute() {
    let s = follow(&[
        "|",
        "|move|p2b: Sinistcha|Life Dew||[still]|[spread] p2a,p2b",
        "|-heal|p2a: Incineroar|100/100",
        "|-fail|p2b: Sinistcha|heal",
        "|move|p1a: Garchomp|Substitute|p1a: Garchomp",
        "|-start|p1a: Garchomp|Substitute",
        "|-damage|p1a: Garchomp|75/100",
        "|move|p2a: Incineroar|Flare Blitz|p1a: Garchomp",
        "|-end|p1a: Garchomp|Substitute",
        "|move|p1b: Kingambit|Flamethrower|p2a: Incineroar",
        "|-start|p2a: Incineroar|ability: Flash Fire",
        "|",
        "|upkeep",
        "|turn|2",
    ]);
    let st = built(&s, turn_step(&s, 2)).state;
    // the heal on the ally is a hit with no damage and a success, though the user's own heal failed
    let inc = &st.sides[1].mons[0];
    assert_eq!((inc.nattacked, inc.attacked[0].source, inc.attacked[0].numeric), (1, 5, false));
    assert_eq!(st.sides[1].mons[1].move_last_turn_result, MoveResult::True);
    // a Substitute not hit before took all its HP: a quarter of the maximum
    assert_eq!(inc.last_damage, st.sides[0].mons[0].maxhp / 4);
    // Flash Fire took the Fire move in: a failure and no entry
    assert_eq!(st.sides[0].mons[1].move_last_turn_result, MoveResult::False);
}

#[test]
fn a_damage_amount_in_a_percent_log_follows_the_filled_hp() {
    use crate::follow::track::Dealt;
    let d = |before: u16, after: u16, max: u16| Dealt { of: (1, 0), before, before_color: None, after, after_color: None, max };
    // 100% to 60% of 200: 200 less the fill of 60% (120..=121), within 79..=80
    assert_eq!(amount(&d(100, 60, 100), 200), (80, Some((79, 80))));
    // a hit that moved no shown percent took one HP at least
    assert_eq!(amount(&d(60, 60, 100), 200), (1, Some((1, 1))));
    // exact HP and a hit a line showed took nothing
    assert_eq!(amount(&d(200, 150, 200), 200), (50, None));
    assert_eq!(amount(&Dealt::default(), 200), (0, None));
    assert_eq!(hp_after(&d(100, 60, 100), 200), (120, Some((120, 121))));
}

#[test]
fn an_unmoved_damage_line_in_a_percent_log_is_a_hit_of_one_at_least() {
    let s = follow(&[
        "|",
        "|move|p1a: Garchomp|Dragon Claw|p2a: Incineroar",
        "|-damage|p2a: Incineroar|100/100",
        "|",
        "|upkeep",
        "|turn|2",
    ]);
    let b = built(&s, turn_step(&s, 2));
    let inc = &b.state.sides[1].mons[0];
    assert_eq!(inc.nattacked, 1);
    assert!(inc.attacked[0].damage >= 1);
    assert!(b.state.sides[0].mons[0].last_damage >= 1);
    assert!(b.ranges.iter().any(|r| r.field == "mon.attacked.damage" && (r.side, r.slot, r.lo) == (1, 0, 1)));
}

#[test]
fn a_hidden_location_is_the_first_foe_standing_when_it_was_hidden() {
    let s = follow(&[
        "|",
        "|move|p1b: Kingambit|Kowtow Cleave|p2a: Incineroar",
        "|-damage|p2a: Incineroar|0 fnt",
        "|faint|p2a: Incineroar",
        "|move|p1a: Garchomp|Solar Beam||[still]",
        "|-prepare|p1a: Garchomp|Solar Beam",
        "|",
        "|upkeep",
        "|",
        "|switch|p2a: Dragonite|Dragonite, L50|100/100",
        "|turn|2",
    ]);
    let k = s.iter().position(|x| x.decision.as_ref().map_or(false, |d| d.kind == Kind::EndReplace)).unwrap();
    for at in [k, turn_step(&s, 2)] {
        let b = built_with(&s, at, |t| t[0][0].moves[3] = mv("Solar Beam"));
        assert_eq!(b.state.sides[0].mons[0].last_move_tloc, 2);
        assert!(b.fills.iter().any(|f| f.rule == TLOC_NOT_SHOWN && (f.side, f.at) == (0, 0)));
    }
}

#[test]
fn a_drawn_location_is_shown_by_the_line_when_the_users_sheet_keeps_its_target() {
    let s = follow(&[
        "|",
        "|move|p1a: Garchomp|Outrage|p2b: Sinistcha",
        "|-damage|p2b: Sinistcha|60/100",
        "|",
        "|upkeep",
        "|turn|2",
    ]);
    let k = turn_step(&s, 2);
    // no Pokémon keeps its target: the engine takes the first foe standing
    let b = built_with(&s, k, |t| t[0][0].moves[3] = mv("Outrage"));
    assert_eq!(b.state.sides[0].mons[0].last_move_tloc, 1);
    assert!(b.fills.iter().all(|f| f.rule != TLOC_DRAWN));
    // Stalwart on the user's sheet: the engine drew the location and the line named the Pokémon there
    let b = built_with(&s, k, |t| {
        t[0][0].moves[3] = mv("Outrage");
        t[0][0].ability = abilities::STALWART;
    });
    assert_eq!(b.state.sides[0].mons[0].last_move_tloc, 2);
    assert!(b.fills.iter().all(|f| f.rule != TLOC_DRAWN));
    // Stalwart on a foe's sheet: drawn and not shown
    let b = built_with(&s, k, |t| {
        t[0][0].moves[3] = mv("Outrage");
        t[1][1].ability = abilities::STALWART;
    });
    assert!(b.fills.iter().any(|f| f.rule == TLOC_DRAWN && (f.side, f.at) == (0, 0)));
}

#[test]
fn a_drawn_location_the_next_locked_line_shows_settles_the_decision_before_it() {
    let s = follow(&[
        "|",
        // Sinistcha leaves before the rampage: the line names the Pokémon a new draw gave
        "|switch|p2b: Dragonite|Dragonite, L50|100/100",
        "|move|p1a: Garchomp|Outrage|p2b: Dragonite",
        "|-damage|p2b: Dragonite|60/100",
        "|",
        "|upkeep",
        "|turn|2",
        "|",
        // both foes stood since the turn began: the locked use hits the Pokémon at the location kept
        "|move|p1a: Garchomp|Outrage|p2b: Dragonite|[from] lockedmove",
        "|-damage|p2b: Dragonite|20/100",
        "|",
        "|upkeep",
        "|turn|3",
    ]);
    // the decision between the two lines: the later line settles the location drawn
    let b = built_with(&s, turn_step(&s, 2), |t| {
        t[0][0].moves[3] = mv("Outrage");
        t[0][0].ability = abilities::STALWART;
    });
    assert_eq!(b.state.sides[0].mons[0].last_move_tloc, 2);
    assert!(b.fills.iter().all(|f| f.rule != TLOC_DRAWN));
    // no Pokémon keeps its target: the later line settles nothing, the first foe is taken
    let b = built_with(&s, turn_step(&s, 2), |t| t[0][0].moves[3] = mv("Outrage"));
    assert_eq!(b.state.sides[0].mons[0].last_move_tloc, 1);
}

#[test]
fn a_charge_under_a_foes_rage_powder_is_caused_by_the_redirector_unless_the_sheet_is_immune() {
    let s = follow(&[
        "|",
        "|move|p2b: Sinistcha|Rage Powder|p2b: Sinistcha",
        "|-singleturn|p2b: Sinistcha|move: Rage Powder",
        "|move|p1a: Garchomp|Solar Beam||[still]",
        "|-prepare|p1a: Garchomp|Solar Beam",
        "|",
        "|upkeep",
        "|turn|2",
    ]);
    let source = |b: &Built| {
        let x = &b.state.sides[0].pos[0];
        x.volatiles[..x.nvolatiles as usize].iter().find(|v| v.id == conds::TWOTURNMOVE).map(|v| v.source)
    };
    let b = built_with(&s, turn_step(&s, 2), |t| t[0][0].moves[3] = mv("Solar Beam"));
    assert_eq!(source(&b), Some(5));
    // Overcoat keeps the powder off: the move is not taken
    let b = built_with(&s, turn_step(&s, 2), |t| {
        t[0][0].moves[3] = mv("Solar Beam");
        t[0][0].ability = abilities::OVERCOAT;
    });
    assert_ne!(source(&b), Some(5));
}

#[test]
fn a_commanding_tatsugiri_is_never_the_drawn_location() {
    let s = follow(&[
        "|",
        "|switch|p1a: Tatsugiri|Tatsugiri, L50|100/100",
        "|switch|p1b: Dondozo|Dondozo, L50|100/100",
        "|-activate|p1a: Tatsugiri|ability: Commander|[of] p1b: Dondozo",
        "|",
        "|upkeep",
        "|turn|2",
        "|",
        "|move|p2a: Incineroar|Outrage|p1b: Dondozo",
        "|-damage|p1b: Dondozo|80/100",
        "|",
        "|upkeep",
        "|turn|3",
    ]);
    // Stalwart on the user's sheet: the engine drew among the foes that are not commanding, the one Dondozo
    let b = built_with(&s, turn_step(&s, 3), |t| {
        t[1][0].moves[3] = mv("Outrage");
        t[1][0].ability = abilities::STALWART;
    });
    assert_eq!(b.state.sides[1].mons[0].last_move_tloc, 2);
    assert!(b.fills.iter().all(|f| f.rule != TLOC_DRAWN));
}

#[test]
fn a_use_stopped_by_the_choice_lock_makes_no_active_move() {
    let body = [
        "|",
        "|move|p1a: Garchomp|Earthquake|p2a: Incineroar|[spread] p1b,p2a,p2b",
        "|-damage|p1b: Kingambit|90/100",
        "|-damage|p2a: Incineroar|90/100",
        "|-damage|p2b: Sinistcha|90/100",
        "|",
        "|upkeep",
        "|turn|2",
        "|",
        "|move|p1a: Garchomp|Substitute||[still]",
        "|-fail|p1a: Garchomp",
        "|",
        "|upkeep",
        "|turn|3",
    ];
    let s = follow(&body);
    let k = s.len() - 1;
    let plain = built(&s, k).state.active_uid;
    let scarf = built_with(&s, k, |t| t[0][0].item = it("Choice Scarf")).state.active_uid;
    assert_eq!(plain, scarf + 1);
    // and took no PP
    let held = pp(&built_with(&s, k, |t| t[0][0].item = it("Choice Scarf")).state, 0, 0, "Substitute").0;
    assert_eq!(held, pp(&built(&s, k).state, 0, 0, "Substitute").0 + 1);
}

#[test]
fn a_flinch_a_later_line_shows_is_on_at_a_replace_in_the_middle_of_the_turn() {
    let body = |cant: bool| {
        let mut v = vec![
            "|",
            "|move|p2a: Incineroar|Dark Pulse|p1a: Garchomp",
            "|-damage|p1a: Garchomp|80/100",
            "|move|p1b: Kingambit|U-turn|p2b: Sinistcha",
            "|-damage|p2b: Sinistcha|80/100",
            "|",
            "|switch|p1b: Dondozo|Dondozo, L50|100/100|[from] U-turn",
        ];
        if cant {
            v.push("|cant|p1a: Garchomp|flinch");
        }
        v.extend(["|", "|upkeep", "|turn|2"]);
        follow(&v)
    };
    let flinch = |s: &[Step]| {
        let st = built_with(s, 2, |t| t[0][0].ability = ab("Rough Skin")).state;
        assert!(st.mid_turn);
        let x = &st.sides[0].pos[0];
        x.volatiles[..x.nvolatiles as usize].iter().find(|v| v.id == conds::FLINCH).map(|v| v.source)
    };
    assert_eq!(flinch(&body(true)), Some(4));
    assert_eq!(flinch(&body(false)), None);
}

#[test]
fn a_pivot_users_flag_stays_when_it_fell_after_its_hit() {
    let s = follow(&[
        "|",
        "|move|p1a: Garchomp|U-turn|p2a: Incineroar",
        "|-damage|p2a: Incineroar|80/100",
        "|-damage|p1a: Garchomp|0 fnt|[from] item: Rocky Helmet|[of] p2a: Incineroar",
        "|faint|p1a: Garchomp",
        "|",
        "|upkeep",
        "|",
        "|switch|p1a: Dondozo|Dondozo, L50|100/100",
        "|turn|2",
    ]);
    let st = built(&s, 2).state;
    assert_eq!(st.request, Request::Switch);
    assert!(st.sides[0].mons[0].switch_flag);
    assert_eq!(st.sides[0].mons[0].switch_flag_move, moves::UTURN);
}

#[test]
fn a_pokemon_off_the_field_keeps_the_flags_of_its_last_turn_start() {
    let s = follow(&[
        "|",
        "|move|p1a: Garchomp|Earthquake|p2a: Incineroar|[spread] p2a,p2b,p1b",
        "|-damage|p2a: Incineroar|80/100",
        "|-damage|p2b: Sinistcha|80/100",
        "|-damage|p1b: Kingambit|80/100",
        "|move|p2a: Incineroar|Encore|p1a: Garchomp",
        "|-start|p1a: Garchomp|Encore",
        "|",
        "|upkeep",
        "|turn|2",
        "|",
        "|switch|p1a: Dondozo|Dondozo, L50|100/100",
        "|",
        "|upkeep",
        "|turn|3",
    ]);
    let b = built_with(&s, 3, |t| t[1][0].moves[0] = mv("Encore"));
    let m = &b.state.sides[0].mons[0];
    assert!(b.state.sides[0].pos_of_slot(0).is_none());
    assert!(!m.moves[0].disabled);
    assert!(m.moves[1].disabled && m.moves[2].disabled && m.moves[3].disabled);
}

#[test]
fn every_fill_rule_the_builder_gives_is_listed_once_with_a_text() {
    let given = [TLOC_NOT_SHOWN, TLOC_DRAWN, TLOC_KEPT, STALE_FLAGS, PRESSURE_UNSEEN, SUB_DEALT, TRICK_UNSEEN, SUB_HIT, TWO_TURN_HIDDEN, DRAWN_LEAST, SLEEP_LEAST, DAMAGE_PERCENT, STATUS_BLOCK_UNSEEN, MID_QUEUE];
    for r in given {
        assert!(FILL_RULES.iter().any(|x| x.0 == r), "{}", r);
        assert_ne!(fill_text(r), r);
    }
    // every `Fill::new` and every fill named in this file's source is a constant of that list
    let src = include_str!("../build.rs");
    for (i, _) in src.match_indices("Fill::new(") {
        let name: String = src[i + 10..].chars().take_while(|c| c.is_ascii_uppercase() || *c == '_').collect();
        if !name.is_empty() {
            assert!(given.iter().any(|g| *g == fill_id(&name)), "{}", name);
        }
    }
    for (k, a) in FILL_RULES.iter().enumerate() {
        assert!(!a.0.is_empty() && !a.1.is_empty());
        assert!(FILL_RULES[..k].iter().all(|b| b.0 != a.0 && b.1 != a.1), "{}", a.0);
        assert!(a.0.bytes().all(|c| c.is_ascii_lowercase() || c == b'_'), "{}", a.0);
    }
    assert!(!crate::VERSION.is_empty());
    assert_eq!(crate::FILL_RULES.len(), FILL_RULES.len());
    // the built fills of a game carry ids of the list
    let s = follow(&["|", "|move|p1a: Garchomp|Substitute|p1a: Garchomp", "|-start|p1a: Garchomp|Substitute", "|-damage|p1a: Garchomp|75/100", "|", "|upkeep", "|turn|2"]);
    for k in 1..s.len() {
        for f in built(&s, k).fills {
            assert!(FILL_RULES.iter().any(|x| x.0 == f.rule), "{}", f.rule);
        }
    }
}

/// The id a constant of this module names.
fn fill_id(name: &str) -> &'static str {
    match name {
        "TLOC_NOT_SHOWN" => TLOC_NOT_SHOWN,
        "TLOC_DRAWN" => TLOC_DRAWN,
        "TLOC_KEPT" => TLOC_KEPT,
        "STALE_FLAGS" => STALE_FLAGS,
        "PRESSURE_UNSEEN" => PRESSURE_UNSEEN,
        "SUB_DEALT" => SUB_DEALT,
        "TRICK_UNSEEN" => TRICK_UNSEEN,
        "SUB_HIT" => SUB_HIT,
        "TWO_TURN_HIDDEN" => TWO_TURN_HIDDEN,
        "DRAWN_LEAST" => DRAWN_LEAST,
        "SLEEP_LEAST" => SLEEP_LEAST,
        "STATUS_BLOCK_UNSEEN" => STATUS_BLOCK_UNSEEN,
        "DAMAGE_PERCENT" => DAMAGE_PERCENT,
        "MID_QUEUE" => MID_QUEUE,
        _ => "",
    }
}

#[test]
fn the_exempt_table_has_a_row_for_every_rule_with_its_columns() {
    for (id, _) in FILL_RULES {
        let rows: Vec<&Exempt> = EXEMPT_TABLE.iter().filter(|e| e.rule == *id).collect();
        assert_eq!(rows.len(), 1, "{}", id);
        assert!(!rows[0].fields.is_empty() && !rows[0].how.is_empty(), "{}", id);
    }
    // the hidden target locations reach the locked row of actions only
    for id in [TLOC_NOT_SHOWN, TLOC_DRAWN, TLOC_KEPT, TWO_TURN_HIDDEN] {
        let e = EXEMPT_TABLE.iter().find(|e| e.rule == id).unwrap();
        assert!(e.columns.iter().all(|c| c.starts_with("actions.")), "{}", id);
    }
    for id in [STALE_FLAGS, TRICK_UNSEEN, SUB_HIT, SUB_DEALT, DRAWN_LEAST, SLEEP_LEAST, DAMAGE_PERCENT] {
        assert!(EXEMPT_TABLE.iter().find(|e| e.rule == id).unwrap().columns.is_empty(), "{}", id);
    }
    // every row is a rule of the list or a case the gates name inside one, each case with its own row
    for e in EXEMPT_TABLE {
        assert!(FILL_RULES.iter().chain(GATE_CASES).any(|x| x.0 == e.rule), "{}", e.rule);
    }
    for (id, text) in GATE_CASES {
        assert_eq!(EXEMPT_TABLE.iter().filter(|e| e.rule == *id).count(), 1, "{}", id);
        assert!(FILL_RULES.iter().all(|x| x.0 != *id && x.1 != *text), "{}", id);
        assert_eq!(fill_text(id), *text);
    }
}

#[test]
#[should_panic(expected = "a fill rule not in the list")]
fn a_fill_with_a_rule_not_in_the_list_is_refused_in_every_build() {
    let _ = Fill::new("no_such_rule", 0, 0);
}

#[test]
fn a_pp_fill_carries_its_doubt_for_the_rest_of_the_game() {
    // a foe with Pressure and one without, the target hidden: no point more taken, the PP may be one above
    let mut c = crate::follow::track::Charge { mv: moves::EARTHQUAKE, base: 1, unseen: vec![AbNow::Is(abilities::PRESSURE), AbNow::Is(abilities::INTIMIDATE)], ..Default::default() };
    let t = sheets();
    let mut slots = [MoveSlot::default(); 4];
    slots[0] = MoveSlot { id: moves::EARTHQUAKE, pp: 16, max_pp: 16, ..Default::default() };
    let mut fills = Vec::new();
    // a charge of an earlier stay still gives the fill
    pay(&mut slots, &c, false, [&t[0], &t[1]], 0, 0, 0, &mut fills);
    assert_eq!(slots[0].pp, 15);
    assert_eq!(fills.len(), 1);
    assert_eq!((fills[0].mv, fills[0].bound), (Some(0), (1, 0)));
    // both foes with Pressure and the ally a possible target: a point more taken, the PP may be one below
    c.unseen = vec![AbNow::Is(abilities::PRESSURE), AbNow::Is(abilities::PRESSURE), AbNow::Is(AbilityId::NONE)];
    pay(&mut slots, &c, true, [&t[0], &t[1]], 0, 0, 0, &mut fills);
    assert_eq!(slots[0].pp, 13);
    assert_eq!(fills[1].bound, (0, 1));
}

#[test]
fn a_build_error_starts_with_its_class_word() {
    let s = follow(&["|", "|move|p1a: Garchomp|Earthquake|p2a: Incineroar|[spread] p2a,p2b", "|", "|upkeep", "|turn|2"]);
    let t = sheets();
    let (rec, dec) = (s[1].record.as_ref().unwrap(), s[1].decision.as_ref().unwrap());
    let class = |e: String| e.split(':').next().unwrap_or("").to_string();
    // a sheet of five
    let short = &t[1][..5];
    let e = build(rec, [&t[0], short], &PICKS, dec, &NO_OVERRIDES).unwrap_err();
    assert!(ERR_CLASSES.contains(&class(e.clone()).as_str()), "{}", e);
    // picks that leave out a Pokémon on the field
    let e = build(rec, [&t[0], &t[1]], &[[2, 3, 4, 5], [0, 1, 2, 3]], dec, &NO_OVERRIDES).unwrap_err();
    assert_eq!(class(e.clone()), ERR_PICKS, "{}", e);
    // a record that holds another roster
    let mut r = rec.clone();
    r.sides[0].mons.pop();
    let e = build(&r, [&t[0], &t[1]], &PICKS, dec, &NO_OVERRIDES).unwrap_err();
    assert_eq!(class(e.clone()), ERR_ROSTER, "{}", e);
    for e in [e] {
        assert!(!e.contains("Garchomp") && !e.contains("Earthquake"));
    }
}

/// Garchomp with Encore (eight PP at most) and both foes with Pressure.
fn encore_sheets(t: &mut [Vec<MonSpec>; 2]) {
    t[0][0].moves[3] = mv("Encore");
    t[1][1].ability = abilities::PRESSURE;
}

/// Turns of Garchomp's Encore: `None` with the target hidden, `Some(pos)` at that foe position.
fn encore_turns(uses: &[Option<&str>]) -> Vec<Step> {
    let mut v: Vec<String> = Vec::new();
    for (k, u) in uses.iter().enumerate() {
        v.push("|".into());
        match u {
            None => {
                v.push("|move|p1a: Garchomp|Encore||[still]".into());
                v.push("|-fail|p1a: Garchomp".into());
            }
            Some(p) => {
                let name = if *p == "a" { "Incineroar" } else { "Sinistcha" };
                v.push(format!("|move|p1a: Garchomp|Encore|p2{}: {}", p, name));
                v.push(format!("|-fail|p2{}: {}", p, name));
            }
        }
        v.push("|".into());
        v.push("|upkeep".into());
        v.push(format!("|turn|{}", k + 2));
    }
    let body: Vec<&str> = v.iter().map(String::as_str).collect();
    follow(&body)
}

#[test]
fn a_later_use_gives_back_a_pressure_point_taken_on_a_hidden_target() {
    // one hidden use (every foe with Pressure, the ally a possible target), three at a foe with Pressure, then
    // one more use: with the point taken the slot would have had no PP left for it
    let s = encore_turns(&[None, Some("b"), Some("b"), Some("b"), Some("b")]);
    for (turn, left) in [(2, 7), (5, 1)] {
        let b = built_with(&s, turn_step(&s, turn), encore_sheets);
        let (now, max) = pp(&b.state, 0, 0, "Encore");
        assert_eq!((max, now), (8, left), "turn {}", turn);
        // settled: the only point the fill took had to be given back
        assert!(b.fills.iter().all(|f| f.rule != PRESSURE_UNSEEN), "turn {}", turn);
    }
    // no later use rules it out: the point stays taken, a fill that may be one below
    let s = encore_turns(&[None, Some("b")]);
    let b = built_with(&s, turn_step(&s, 3), encore_sheets);
    assert_eq!(pp(&b.state, 0, 0, "Encore").0, 8 - 2 - 2);
    assert!(b.fills.iter().any(|f| f.rule == PRESSURE_UNSEEN && f.bound == (0, 1)));
}

#[test]
fn a_point_given_back_among_several_that_could_have_been_is_a_fill_that_may_be_one_above() {
    // two hidden uses, two at a foe with Pressure, then a use that needs one of the two points back
    let s = encore_turns(&[None, None, Some("b"), Some("b"), Some("b")]);
    let b = built_with(&s, turn_step(&s, 6), encore_sheets);
    let (now, _) = pp(&b.state, 0, 0, "Encore");
    // 8 less 2 (the first hidden use) less 1 (the second, given back) less 2 and 2 and 2, at least 0
    assert_eq!(now, 0);
    let b = built_with(&s, turn_step(&s, 5), encore_sheets);
    assert_eq!(pp(&b.state, 0, 0, "Encore").0, 1);
    let bounds: Vec<(u8, u8)> = b.fills.iter().filter(|f| f.rule == PRESSURE_UNSEEN).map(|f| f.bound).collect();
    assert_eq!(bounds, [(0, 1), (1, 0)]);
}

#[cfg(feature = "harness")]
#[test]
fn a_drawn_location_hidden_by_a_commanding_pokemon_is_its_own_case_for_a_stalwart_lock() {
    use crate::gates::state::classify;
    // Incineroar with Stalwart and Outrage: drawn at the turn's start between Garchomp and Kingambit; both
    // leave for Tatsugiri and Dondozo, Tatsugiri commands, and the line names Dondozo
    let s = follow(&[
        "|",
        "|switch|p1a: Tatsugiri|Tatsugiri, L50|100/100",
        "|switch|p1b: Dondozo|Dondozo, L50|100/100",
        "|-activate|p1a: Tatsugiri|ability: Commander|[of] p1b: Dondozo",
        "|move|p2a: Incineroar|Outrage|p1b: Dondozo",
        "|-damage|p1b: Dondozo|80/100",
        "|",
        "|upkeep",
        "|turn|2",
    ]);
    let sheet = |t: &mut [Vec<MonSpec>; 2]| {
        t[1][0].ability = ab("Stalwart");
        t[1][0].moves[0] = mv("Outrage");
    };
    let b = built_with(&s, turn_step(&s, 2), sheet);
    let f = b.fills.iter().find(|f| f.rule == TLOC_DRAWN && f.side == 1 && f.at == 0).expect("a drawn location's fill");
    assert_eq!(f.cap, 1);
    // the engine stored the other location: under the lock both States read it, its own case
    let mut truth = b.state;
    let m = &mut truth.sides[1].mons[0];
    m.last_move_tloc = if m.last_move_tloc == 1 { 2 } else { 1 };
    let (mut ex, mut pr, mut out) = (std::collections::BTreeMap::new(), std::collections::BTreeMap::new(), std::collections::BTreeMap::new());
    let left = classify(crate::diff::all_diffs(&b.state, &truth), &b.fills, &mut ex, &mut pr, &mut out, None, &b.state, &truth);
    assert!(left.is_empty(), "{:?}", left);
    assert_eq!(ex.get(fill_text(COMMANDING_DRAW)), Some(&1));
    assert!(pr.is_empty());
    // with no commanding Pokémon the same difference stays proposed
    let mut plain = b.fills.clone();
    for f in plain.iter_mut().filter(|f| f.rule == TLOC_DRAWN) {
        f.cap = 0;
    }
    let (mut ex, mut pr) = (std::collections::BTreeMap::new(), std::collections::BTreeMap::new());
    let left = classify(crate::diff::all_diffs(&b.state, &truth), &plain, &mut ex, &mut pr, &mut out, None, &b.state, &truth);
    assert_eq!(left.len(), 1);
    assert_eq!(pr.values().sum::<usize>(), 1);
}

#[test]
fn curse_takes_its_target_location_by_the_types_at_the_turns_start() {
    let soak = ["|move|p1a: Garchomp|Soak|p2b: Sinistcha", "|-start|p2b: Sinistcha|typechange|Water"];
    let curse = ["|move|p2b: Sinistcha|Curse|p2b: Sinistcha", "|-unboost|p2b: Sinistcha|spe|1", "|-boost|p2b: Sinistcha|atk|1", "|-boost|p2b: Sinistcha|def|1"];
    let end = |n: &'static str| ["|", "|upkeep", n];
    let sheets_of = |t: &mut [Vec<MonSpec>; 2]| {
        t[0][0].moves[0] = mv("Soak");
        t[1][1].moves[0] = mv("Curse");
    };
    // made a Water type in the turn before: not a Ghost when the turn's actions were resolved, so its own location
    let mut body = vec!["|"];
    body.extend_from_slice(&soak);
    body.extend_from_slice(&end("|turn|2"));
    body.push("|");
    body.extend_from_slice(&curse);
    body.extend_from_slice(&end("|turn|3"));
    let s = follow(&body);
    assert_eq!(built_with(&s, turn_step(&s, 3), sheets_of).state.sides[1].mons[1].last_move_tloc, -2);
    // made a Water type in the same turn before its Curse: a Ghost when the actions were resolved, so a foe's
    let mut body = vec!["|"];
    body.extend_from_slice(&soak);
    body.extend_from_slice(&curse);
    body.extend_from_slice(&end("|turn|2"));
    let s = follow(&body);
    assert!(built_with(&s, turn_step(&s, 2), sheets_of).state.sides[1].mons[1].last_move_tloc > 0);
}

#[test]
fn symbiosis_puts_its_item_back_with_no_order_when_the_ally_used_one_at_no_hp() {
    let s = follow(&[
        "|",
        "|move|p1a: Garchomp|Explosion|p2a: Incineroar",
        "|-immune|p2b: Sinistcha",
        "|-enditem|p1a: Garchomp|Normal Gem|[from] gem|[move] Explosion",
        "|-damage|p2a: Incineroar|40/100",
        "|-damage|p1b: Kingambit|70/100",
        "|faint|p1a: Garchomp",
        "|",
        "|upkeep",
        "|",
        "|switch|p1a: Dondozo|Dondozo, L50|100/100",
        "|turn|2",
    ]);
    let k = turn_step(&s, 2);
    let with = |ab: &'static str| {
        built_with(&s, k, move |t| {
            t[0][0].moves[0] = mv("Explosion");
            t[0][0].item = it("Normal Gem");
            t[0][1].item = it("Leftovers");
            t[0][1].ability = self::ab(ab);
        })
        .state
    };
    // Symbiosis took the Leftovers and could not give them: they are back with no order
    let st = with("Symbiosis");
    assert_eq!((st.sides[0].mons[1].item, st.sides[0].mons[1].item_order), (it("Leftovers"), 0));
    assert_ne!(with("Inner Focus").sides[0].mons[1].item_order, 0);
}

#[test]
fn symbiosis_answers_a_popped_air_balloon_on_a_fainted_ally() {
    let s = follow(&[
        "|",
        "|move|p2a: Incineroar|Knock Off|p1b: Kingambit",
        "|-damage|p1b: Kingambit|0 fnt",
        "|-enditem|p1b: Kingambit|Air Balloon",
        "|faint|p1b: Kingambit",
        "|",
        "|upkeep",
        "|",
        "|switch|p1b: Dondozo|Dondozo, L50|100/100",
        "|turn|2",
    ]);
    let k = turn_step(&s, 2);
    let with = |ab: &'static str| {
        built_with(&s, k, move |t| {
            t[0][1].item = it("Air Balloon");
            t[0][0].item = it("Leftovers");
            t[0][0].ability = self::ab(ab);
        })
        .state
    };
    assert_eq!(with("Symbiosis").sides[0].mons[0].item_order, 0);
    assert_ne!(with("Inner Focus").sides[0].mons[0].item_order, 0);
}

#[test]
fn trace_given_by_a_line_starts_looking() {
    let s = follow(&[
        "|",
        "|move|p1a: Garchomp|Skill Swap|p2a: Incineroar",
        "|-activate|p1a: Garchomp|Skill Swap|Trace|Inner Focus|[of] p2a: Incineroar",
        "|",
        "|upkeep",
        "|turn|2",
    ]);
    let st = built_with(&s, turn_step(&s, 2), |t| t[1][0].ability = ab("Trace")).state;
    let g = &st.sides[0].mons[0];
    assert_eq!((g.ability, g.ab_flags & abf::SEEK), (ab("Trace"), abf::SEEK));
    // Incineroar's Trace was swapped away: nothing looks there
    assert_eq!(st.sides[1].mons[0].ab_flags & abf::SEEK, 0);
}

#[test]
fn symbiosis_keeps_a_mega_stone_its_holder_can_use() {
    let s = follow(&[
        "|",
        "|move|p2a: Incineroar|Knock Off|p1b: Kingambit",
        "|-damage|p1b: Kingambit|0 fnt",
        "|-enditem|p1b: Kingambit|Air Balloon",
        "|faint|p1b: Kingambit",
        "|",
        "|upkeep",
        "|",
        "|switch|p1b: Dondozo|Dondozo, L50|100/100",
        "|turn|2",
    ]);
    let k = turn_step(&s, 2);
    let with = |item: &'static str| {
        built_with(&s, k, move |t| {
            t[0][1].item = it("Air Balloon");
            t[0][0].item = it(item);
            t[0][0].ability = ab("Symbiosis");
        })
        .state
    };
    // Garchomp's own Mega Stone cannot be taken: nothing is put back
    assert_ne!(with("Garchompite").sides[0].mons[0].item_order, 0);
    assert_eq!(with("Leftovers").sides[0].mons[0].item_order, 0);
}

#[test]
fn a_fainted_mega_with_trace_keeps_looking() {
    let p1 = ["Alakazam", "Kingambit", "Gholdengo", "Pawmot", "Dondozo", "Tatsugiri"];
    let mut t: Vec<String> = Vec::new();
    for (i, roster) in [p1, P2].iter().enumerate() {
        for sp in roster {
            t.push(format!("|poke|p{}|{}, L50|", i + 1, sp));
        }
    }
    t.push("|start".into());
    for side in 0..2 {
        for pos in 0..2 {
            let sp = [p1, P2][side][PICKS[side][pos] as usize];
            t.push(format!("|switch|p{}{}: {}|{}, L50|100/100", side + 1, ["a", "b"][pos], sp, sp));
        }
    }
    t.push("|turn|1".into());
    let body = [
        "|",
        "|detailschange|p1a: Alakazam|Alakazam-Mega, L50",
        "|-mega|p1a: Alakazam|Alakazam|Alakazite",
        "|move|p2a: Incineroar|Knock Off|p1a: Alakazam",
        "|-damage|p1a: Alakazam|0 fnt",
        "|faint|p1a: Alakazam",
        "|",
        "|upkeep",
        "|",
        "|switch|p1a: Dondozo|Dondozo, L50|100/100",
        "|turn|2",
    ];
    let mut f = Follower::new(PICKS);
    for x in t.iter().map(String::as_str).chain(body.iter().copied()) {
        f.feed(&parse(x).unwrap()).unwrap();
    }
    f.finish().unwrap();
    let s = f.take_steps();
    let mut sh = sheets();
    sh[0][0] = spec("Alakazam", "Inner Focus", "Alakazite", ["Psychic", "Protect", "Substitute", "Earthquake"]);
    // the foes' abilities cannot be traced: Trace keeps looking
    sh[1][0].ability = ab("Trace");
    sh[1][1].ability = ab("Trace");
    let k = turn_step(&s, 2);
    let st = build(s[k].record.as_ref().unwrap(), [&sh[0], &sh[1]], &PICKS, s[k].decision.as_ref().unwrap(), &NO_OVERRIDES).unwrap().state;
    let m = &st.sides[0].mons[0];
    assert!(m.fainted);
    assert_eq!((m.ability, m.ab_flags & abf::SEEK), (ab("Trace"), abf::SEEK));
}

#[test]
fn a_status_move_with_no_target_shown_failing_on_its_user_beside_a_substitute_is_a_named_fill() {
    let s = follow(&[
        "|",
        "|move|p1a: Garchomp|Substitute|p1a: Garchomp",
        "|-start|p1a: Garchomp|Substitute",
        "|-damage|p1a: Garchomp|75/100",
        "|",
        "|upkeep",
        "|turn|2",
        "|",
        "|move|p2b: Sinistcha|Spore||[still]",
        "|-fail|p2b: Sinistcha",
        "|",
        "|upkeep",
        "|turn|3",
    ]);
    let b = built(&s, 3);
    assert_eq!(b.state.sides[1].mons[1].move_last_turn_result, MoveResult::True);
    assert!(b.fills.iter().any(|f| f.rule == STATUS_BLOCK_UNSEEN && f.side == 1 && f.at == 1));
    assert!(built(&s, 2).fills.iter().all(|f| f.rule != STATUS_BLOCK_UNSEEN));
}

#[test]
fn the_queue_at_a_mid_turn_replace_holds_the_later_movers_and_a_cut_there_ends_the_move() {
    let body = [
        "|",
        "|move|p1a: Garchomp|U-turn|p2a: Incineroar",
        "|-damage|p2a: Incineroar|80/100",
        "|",
        "|switch|p1a: Dondozo|Dondozo, L50|100/100|[from] U-turn",
        "|move|p2b: Sinistcha|Matcha Gotcha|p1b: Kingambit|[spread] p1a,p1b",
        "|-damage|p1a: Dondozo|90/100",
        "|-damage|p1b: Kingambit|90/100",
        "|move|p2a: Incineroar|Knock Off|p1b: Kingambit",
        "|-damage|p1b: Kingambit|70/100",
        "|move|p1b: Kingambit|Kowtow Cleave|p2b: Sinistcha",
        "|-damage|p2b: Sinistcha|60/100",
        "|",
        "|upkeep",
        "|turn|2",
    ];
    let whole = follow(&body);
    let k = whole.iter().position(|x| x.decision.as_ref().map_or(false, |d| d.kind == Kind::MidReplace)).unwrap();
    let b = built(&whole, k);
    assert!(b.fills.iter().all(|f| f.rule != MID_QUEUE));
    let q = b.state.queue.as_slice();
    let moves: Vec<(u8, u8, MoveId)> = q.iter().filter(|a| a.kind == ActionKind::Move).map(|a| (a.side, a.slot, a.mv)).collect();
    assert_eq!(moves.len(), 3);
    for (side, slot, mv) in [(1, 1, "Matcha Gotcha"), (1, 0, "Knock Off"), (0, 1, "Kowtow Cleave")] {
        assert!(moves.contains(&(side, slot, move_named(mv).unwrap())), "{}", mv);
    }
    assert!(q.windows(2).all(|w| w[1].kind == ActionKind::Residual || (w[0].priority, w[0].speed) >= (w[1].priority, w[1].speed)));
    // the priority in tenths as the engine resolves it: these moves have none
    assert!(q.iter().filter(|a| a.kind == ActionKind::Move).all(|a| a.priority == a.mv.data().priority as i16 * 10));
    assert_eq!(q.last().map(|a| a.kind), Some(ActionKind::Residual));
    // a log cut at the replace: the move before it is over, the same Pokémon queued with their moves unknown
    let cut = follow(&body[..4]);
    assert_eq!(cut.iter().filter(|x| x.decision.is_some()).count(), whole.iter().take(k + 1).filter(|x| x.decision.is_some()).count());
    let c = built(&cut, k);
    assert!(c.fills.iter().all(|f| f.rule != MID_QUEUE));
    let mut cq: Vec<(u8, u8)> = c.state.queue.as_slice().iter().filter(|a| a.kind == ActionKind::Move).map(|a| (a.side, a.slot)).collect();
    let mut wq: Vec<(u8, u8)> = moves.iter().map(|x| (x.0, x.1)).collect();
    cq.sort();
    wq.sort();
    assert_eq!(cq, wq);
    let (cm, wm) = (&c.state.sides[1].mons[0], &b.state.sides[1].mons[0]);
    assert_eq!((cm.nattacked, cm.times_attacked), (wm.nattacked, wm.times_attacked));
    assert!(cm.nattacked > 0);
}

#[test]
fn a_pokemon_the_replace_asking_move_knocked_out_stays_queued_even_at_the_same_speed() {
    // the same species on both sides: the user and the one it knocks out tie in priority and speed
    let p2 = ["Garchomp", "Sinistcha", "Dragonite", "Talonflame", "Pelipper", "Gengar"];
    let s = follow_rosters(
        [P1, p2],
        &[
            "|",
            "|move|p1a: Garchomp|U-turn|p2a: Garchomp",
            "|-damage|p2a: Garchomp|0 fnt",
            "|faint|p2a: Garchomp",
            "|",
            "|switch|p1a: Dondozo|Dondozo, L50|100/100|[from] U-turn",
            "|move|p2b: Sinistcha|Matcha Gotcha|p1b: Kingambit|[spread] p1a,p1b",
            "|-damage|p1a: Dondozo|90/100",
            "|-damage|p1b: Kingambit|90/100",
            "|move|p1b: Kingambit|Kowtow Cleave|p2b: Sinistcha",
            "|-damage|p2b: Sinistcha|60/100",
            "|",
            "|upkeep",
            "|",
            "|switch|p2a: Dragonite|Dragonite, L50|100/100",
            "|turn|2",
        ],
    );
    let k = s.iter().position(|x| x.decision.as_ref().map_or(false, |d| d.kind == Kind::MidReplace)).unwrap();
    let mut t = sheets();
    t[1][0] = t[0][0];
    let b = build(s[k].record.as_ref().unwrap(), [&t[0], &t[1]], &PICKS, s[k].decision.as_ref().unwrap(), &NO_OVERRIDES).unwrap();
    let q = b.state.queue.as_slice();
    let user = q.iter().find(|a| a.kind == ActionKind::Move && (a.side, a.slot) == (0, 1)).copied();
    // the knocked-out one: still queued, its move not shown, at the user's priority and speed
    let ko = q.iter().find(|a| a.kind == ActionKind::Move && (a.side, a.slot) == (1, 0)).copied().expect("the knocked-out one's action");
    assert!(ko.mv.is_none());
    assert_eq!(b.state.sides[0].mons[0].stats[4], b.state.sides[1].mons[0].stats[4]);
    assert!(user.is_some());
    assert_eq!(q.iter().filter(|a| a.kind == ActionKind::Move).count(), 3);
}
