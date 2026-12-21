//! The one-turn check of a game: at each step whose seats' pairs are all known, the engine plays those pairs
//! from the built State with seeded outcomes, many times, and what the next step shows must be among what the
//! samples gave: HP (the shown interval meets the samples' range), faints, status, boosts, form, positions,
//! the field and the kind of the next decision.

use crate::follow::{DBattle, Kind, BROUGHT};
use crate::game::{Cut, Replay, Visit};
use crate::hp;
use cg_engine::sim::data::{Cond, Overrides};
use cg_engine::sim::doubles::PosChoice;
use cg_engine::sim::options::Kind as OptKind;
use cg_engine::sim::outcome::Seeded;
use cg_engine::sim::state::{State, NO_SLOT};
use players::doubles::layout::{pos_choice, unpair, N_PAIRS};

/// Samples per tested step, unless the caller gives another number.
pub const SAMPLES: u32 = 64;

/// Why a step is not tested.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Skip {
    /// The last step: no next state.
    Last,
    /// A replace in the middle of a turn: the built State holds only the turn's end, not its moves to come.
    MidOrigin,
    /// The log ended before the decision was played.
    NotPlayed,
    /// An asked seat's pair is not fully known.
    PairUnknown,
    /// The step or the next one is cut.
    Cut,
}

/// Why a tested step is outside what the samples gave; the first that fails, in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Cause {
    EngineError,
    /// The kind of the next decision, or the sides it asks.
    Kind,
    Faint,
    Hp,
    /// Status, boosts, form, or who stands at a position.
    Condition,
    /// Weather, terrain, rooms and each side's conditions.
    Field,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
/// The one-turn check's result for one step.
pub enum Outcome {
    /// What the next step shows is among what the samples gave.
    Inside,
    /// Outside what the samples gave, by the first cause that fails.
    Failed(Cause),
    /// Not tested.
    Skipped(Skip),
}

impl Outcome {
    /// One number per outcome: 0 inside, 1 to 6 the causes in order, 10 to 14 the skips in order.
    pub fn code(self) -> u8 {
        match self {
            Outcome::Inside => 0,
            Outcome::Failed(c) => 1 + c as u8,
            Outcome::Skipped(s) => 10 + s as u8,
        }
    }
}

/// One step of a game in the check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TurnRow {
    pub step: u32,
    /// The game turn of the step.
    pub turn: u32,
    pub kind: Kind,
    pub outcome: Outcome,
    /// Pokémon whose shown HP allows no value of their build: not compared
    pub hp_no_interval: u16,
}

/// The SplitMix64 finaliser the environment derives seeds with.
pub fn mix(a: u64, b: u64) -> u64 {
    let mut z = a ^ b.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(0x632B_E59B_D9B4_E019);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// The engine HP values a shown HP allows for a maximum of `maxhp`: exact when the log shows HP out of the
/// maximum, else the percent's values; at 20 and 50 with no colour, the union of the two colours.
pub fn shown_interval(shown: (u16, u16), color: Option<char>, maxhp: u16) -> Option<(u16, u16)> {
    let (v, max) = shown;
    if v == 0 {
        return Some((0, 0));
    }
    if color == Some('1') {
        return Some((1, 1));
    }
    if max != 100 {
        return Some((v, v));
    }
    match (v, color) {
        (20, None) | (50, None) => {
            let (lo_c, hi_c) = if v == 20 { ('r', 'y') } else { ('y', 'g') };
            match (hp::values(v, Some(lo_c), maxhp), hp::values(v, Some(hi_c), maxhp)) {
                (Some(a), Some(b)) => Some((a.0.min(b.0), a.1.max(b.1))),
                (Some(a), None) | (None, Some(a)) => Some(a),
                (None, None) => None,
            }
        }
        _ => hp::values(v, color, maxhp),
    }
}

/// The kind of the decision the engine asks at a State and the sides it asks; None when the game ended.
pub fn engine_next(s: &State) -> Option<(Kind, [bool; 2])> {
    if s.ended {
        return None;
    }
    let o = s.doubles_options();
    let asked = [0, 1].map(|i| matches!(o[i].kind, OptKind::Turn | OptKind::Replace));
    let kind = if !s.mid_turn {
        Kind::Turn
    } else if s.queue.len == 0 {
        Kind::EndReplace
    } else {
        Kind::MidReplace
    };
    Some((kind, asked))
}

fn field_of(s: &State) -> (Cond, Cond, Vec<Cond>, [Vec<Cond>; 2]) {
    let mut rooms: Vec<Cond> = s.field.pseudo[..s.field.npseudo as usize].iter().map(|c| c.id).collect();
    rooms.sort_unstable();
    let side = |k: usize| {
        let mut v: Vec<Cond> = s.sides[k].conds[..s.sides[k].nconds as usize].iter().map(|c| c.id).collect();
        v.sort_unstable();
        v
    };
    (s.field.weather.id, s.field.terrain.id, rooms, [side(0), side(1)])
}

fn record_field(b: &DBattle) -> (Cond, Cond, Vec<Cond>, [Vec<Cond>; 2]) {
    let mut rooms: Vec<Cond> = b.rooms.iter().map(|r| r.0).collect();
    rooms.sort_unstable();
    let side = |k: usize| {
        let mut v: Vec<Cond> = b.sides[k].conds.iter().map(|c| c.c).collect();
        v.sort_unstable();
        v
    };
    (b.weather.map_or(Cond::NONE, |w| w.0), b.terrain.map_or(Cond::NONE, |t| t.0), rooms, [side(0), side(1)])
}

/// What the next step shows (`rec` the record at it, `next` its decision's kind and sides) against the samples
/// played from the step: the first cause that fails, and the Pokémon whose HP was not compared.
pub fn judge(rec: &DBattle, next: (Kind, [bool; 2]), order: &[[u8; BROUGHT]; 2], samples: &[State]) -> (Option<Cause>, u16) {
    let mut no_interval = 0u16;
    if !samples.iter().any(|s| engine_next(s) == Some(next)) {
        return (Some(Cause::Kind), 0);
    }
    let mut faint = false;
    let mut hp_out = false;
    let mut cond = false;
    for side in 0..2 {
        for slot in 0..BROUGHT {
            let Some(m) = rec.sides[side].mons.get(order[side][slot] as usize) else {
                cond = true;
                continue;
            };
            let at = |s: &State| s.sides[side].mons[slot];
            faint |= !samples.iter().any(|s| at(s).fainted == m.fainted);
            if let Some(shown) = m.hp {
                let maxhp = samples.first().map_or(0, |s| at(s).maxhp);
                match shown_interval(shown, m.hp_color, maxhp) {
                    None => no_interval += 1,
                    Some((lo, hi)) => {
                        let min = samples.iter().map(|s| at(s).hp).min().unwrap_or(0);
                        let max = samples.iter().map(|s| at(s).hp).max().unwrap_or(0);
                        hp_out |= hi < min || lo > max;
                    }
                }
            }
            cond |= !samples.iter().any(|s| at(s).status == m.status);
            cond |= !samples.iter().any(|s| at(s).boosts == m.boosts);
            cond |= !samples.iter().any(|s| at(s).species == m.form);
        }
        for pos in 0..2 {
            let shown = rec.sides[side].at[pos];
            let stood = |s: &State| {
                let k = s.sides[side].active[pos];
                (k != NO_SLOT).then(|| order[side].get(k as usize).copied()).flatten()
            };
            cond |= !samples.iter().any(|s| stood(s) == shown);
        }
    }
    let field = record_field(rec);
    let field_out = !samples.iter().any(|s| field_of(s) == field);
    let cause = if faint {
        Some(Cause::Faint)
    } else if hp_out {
        Some(Cause::Hp)
    } else if cond {
        Some(Cause::Condition)
    } else if field_out {
        Some(Cause::Field)
    } else {
        None
    };
    (cause, no_interval)
}

/// The engine choices of a step's known pairs: the asked seats' labelled pairs, a filled seat's one pair, and
/// nothing for a side not deciding. None when an asked seat's pair is not fully known.
pub fn known_choices(v: &Visit) -> Option<[Option<[PosChoice; 2]>; 2]> {
    let mut out = [None; 2];
    for seat in 0..2 {
        if !matches!(v.truth[seat].kind, OptKind::Turn | OptKind::Replace) {
            continue;
        }
        let p = match v.asked.iter().find(|a| a.seat as usize == seat) {
            Some(a) => a.label.pair?,
            None => (0..N_PAIRS).find(|&p| v.mask[seat][p])? as u16,
        };
        let (l, r) = unpair(p);
        let po = &v.truth[seat].pos;
        out[seat] = Some([pos_choice(&po[0], l)?, pos_choice(&po[1], r)?]);
    }
    Some(out)
}

/// The samples of a step: `samples` copies of the State played with the choices, each with its own seed.
pub fn play(state: &State, choices: [Option<[PosChoice; 2]>; 2], samples: u32, seed: u64, episode: u64, step: usize) -> Result<Vec<State>, String> {
    let mut out = Vec::with_capacity(samples as usize);
    for k in 0..samples as u64 {
        let mut s = *state;
        let mut rng = Seeded::new(mix(mix(seed, episode), step as u64 * 4096 + k));
        s.step_doubles(choices, &mut rng, None)?;
        out.push(s);
    }
    Ok(out)
}

/// The check over every kept step of a game, in step order; it stops at the first cut.
pub fn one_turn(r: &Replay, ov: &Overrides, samples: u32, seed: u64, episode: u64) -> Vec<TurnRow> {
    let mut out = Vec::new();
    let n = r.steps();
    let mut next: Option<Result<Visit, Cut>> = None;
    for j in 1..n {
        let Some(d) = r.step(j).and_then(|s| s.decision.as_ref()) else { break };
        let row = |outcome: Outcome, hp_no_interval: u16| TurnRow { step: j as u32, turn: d.turn, kind: d.kind, outcome, hp_no_interval };
        let v = match next.take().unwrap_or_else(|| r.visit(j, ov)) {
            Ok(v) => v,
            Err(_) => {
                out.push(row(Outcome::Skipped(Skip::Cut), 0));
                break;
            }
        };
        let skip = if j + 1 >= n {
            Some(Skip::Last)
        } else if d.kind == Kind::MidReplace {
            Some(Skip::MidOrigin)
        } else if !d.played {
            Some(Skip::NotPlayed)
        } else {
            None
        };
        if let Some(s) = skip {
            out.push(row(Outcome::Skipped(s), 0));
            continue;
        }
        let Some(choices) = known_choices(&v) else {
            out.push(row(Outcome::Skipped(Skip::PairUnknown), 0));
            continue;
        };
        let w = r.visit(j + 1, ov);
        let (Ok(wv), Some(ws)) = (&w, r.step(j + 1)) else {
            out.push(row(Outcome::Skipped(Skip::Cut), 0));
            break;
        };
        let (Some(nd), Some(rec)) = (&ws.decision, &ws.record) else {
            out.push(row(Outcome::Skipped(Skip::Cut), 0));
            break;
        };
        let _ = wv;
        let order = [r.picks()[0].order, r.picks()[1].order];
        match play(&v.state, choices, samples, seed, episode, j) {
            Err(_) => out.push(row(Outcome::Failed(Cause::EngineError), 0)),
            Ok(ss) => {
                let (cause, no) = judge(rec, (nd.kind, nd.asked), &order, &ss);
                out.push(row(cause.map_or(Outcome::Inside, Outcome::Failed), no));
            }
        }
        next = Some(w);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Record;
    use crate::write::{HpMode, Writer};
    use cg_engine::sim::data::*;
    use cg_engine::sim::log::Row;
    use cg_engine::sim::MonSpec;

    fn spec(species: &str, ability: &str, moves: &[&str]) -> MonSpec {
        let mut m = [MoveId::NONE; 4];
        for (i, x) in moves.iter().enumerate() {
            m[i] = MoveId::from_id(x).unwrap();
        }
        MonSpec {
            species: SpeciesId::from_id(species).unwrap(),
            ability: AbilityId::from_id(ability).unwrap(),
            item: ItemId::NONE,
            moves: m,
            nmoves: moves.len() as u8,
            nature: nature_from_id("serious").unwrap(),
            evs: [0; 6],
            gender: 1,
        }
    }

    fn sheet(names: [&str; 6]) -> [MonSpec; 6] {
        names.map(|n| spec(n, "pressure", &["swordsdance", "nastyplot", "protect"]))
    }

    #[allow(non_snake_case)]
    fn MOVE(i: u8) -> PosChoice {
        PosChoice::Move { index: i, mega: false, target: 0 }
    }

    /// An engine game of boosting moves only (no chance in it), written as lines with exact HP.
    fn game(turns: usize) -> (Replay, [[MonSpec; 6]; 2]) {
        let a = sheet(["garchomp", "kingambit", "gholdengo", "primarina", "dondozo", "tatsugiri"]);
        let b = sheet(["incineroar", "gengar", "dragonite", "sinistcha", "talonflame", "pelipper"]);
        let picks = [[0, 1, 2, 3], [0, 1, 2, 3]];
        let mut rows: Vec<Row> = Vec::new();
        let mut rng = Seeded::new(5);
        let mut st = State::start_doubles([&a, &b], picks, &mut rng, Some(&mut rows)).unwrap();
        let mut w = Writer::new([&a, &b], picks, HpMode::Exact);
        let mut lines: Vec<String> = w.start(&st, &rows).iter().map(|l| l.to_string()).collect();
        for t in 0..turns {
            let c = [Some([MOVE((t % 2) as u8), MOVE(0)]), Some([MOVE(1), MOVE(1)])];
            rows.clear();
            st.step_doubles(c, &mut rng, Some(&mut rows)).unwrap();
            lines.extend(w.step(&c, &rows, &st).iter().map(|l| l.to_string()));
        }
        let rec = Record { lines, true_picks: Some(picks), ..Default::default() };
        (Replay::open(&rec, [&a, &b], &NO_OVERRIDES).unwrap(), [a, b])
    }

    #[test]
    fn the_labelled_pairs_played_are_inside_and_the_last_step_is_skipped() {
        let (r, _) = game(3);
        let rows = one_turn(&r, &NO_OVERRIDES, 8, 0, 0);
        assert_eq!(rows.len(), r.steps() - 1);
        assert!(rows[..rows.len() - 1].iter().all(|x| x.outcome == Outcome::Inside), "{:?}", rows);
        // the last step, asked and never played, has no next state
        assert_eq!(rows.last().unwrap().outcome, Outcome::Skipped(Skip::Last));
        assert!(!r.step(r.steps() - 1).unwrap().decision.as_ref().unwrap().played);
        // the same seed gives the same rows
        assert_eq!(rows, one_turn(&r, &NO_OVERRIDES, 8, 0, 0));
    }

    /// The first step's samples, its order and the record and decision at the next step.
    fn first(r: &Replay) -> (Vec<State>, [[u8; 4]; 2], DBattle, (Kind, [bool; 2])) {
        let v = r.visit(1, &NO_OVERRIDES).unwrap();
        let ss = play(&v.state, known_choices(&v).unwrap(), 4, 0, 0, 1).unwrap();
        let s = r.step(2).unwrap();
        let d = s.decision.as_ref().unwrap();
        (ss, [r.picks()[0].order, r.picks()[1].order], s.record.clone().unwrap(), (d.kind, d.asked))
    }

    #[test]
    fn each_cause_is_found_in_its_order() {
        let (r, _) = game(2);
        let (ss, order, rec, next) = first(&r);
        assert_eq!(judge(&rec, next, &order, &ss), (None, 0));
        assert_eq!(judge(&rec, (Kind::EndReplace, [true, false]), &order, &ss).0, Some(Cause::Kind));
        let mut x = rec.clone();
        x.sides[0].mons[0].fainted = true;
        x.sides[0].mons[0].hp = Some((5, 5));
        assert_eq!(judge(&x, next, &order, &ss).0, Some(Cause::Faint));
        let mut x = rec.clone();
        let (h, m) = x.sides[1].mons[1].hp.unwrap();
        x.sides[1].mons[1].hp = Some((h - 1, m));
        assert_eq!(judge(&x, next, &order, &ss).0, Some(Cause::Hp));
        let mut x = rec.clone();
        x.sides[0].mons[1].boosts[0] = 6;
        assert_eq!(judge(&x, next, &order, &ss).0, Some(Cause::Condition));
        let mut x = rec.clone();
        x.sides[1].at = [Some(1), Some(0)];
        assert_eq!(judge(&x, next, &order, &ss).0, Some(Cause::Condition));
        let mut x = rec.clone();
        x.weather = Some((conds::RAINDANCE, 1));
        assert_eq!(judge(&x, next, &order, &ss).0, Some(Cause::Field));
        // an engine error: a switch to a slot that is not there
        let v = r.visit(1, &NO_OVERRIDES).unwrap();
        let bad = [Some([PosChoice::Switch(9), MOVE(0)]), Some([MOVE(1), MOVE(1)])];
        assert!(play(&v.state, bad, 1, 0, 0, 1).is_err());
    }

    #[test]
    fn hp_at_20_and_50_with_no_colour_is_the_whole_bucket() {
        for m in [101u16, 150, 211, 340] {
            for v in [20u16, 50] {
                let lo = (v as u32 * m as u32 + 99) / 100;
                let hi = ((v as u32 + 1) * m as u32 + 99) / 100 - 1;
                assert_eq!(shown_interval((v, 100), None, m), Some((lo as u16, hi as u16)), "max {} at {}", m, v);
            }
        }
        // a colour given narrows it
        assert_eq!(shown_interval((20, 100), Some('r'), 150), hp::values(20, Some('r'), 150));
        // neither colour gives a value: not compared, counted
        assert_eq!(shown_interval((20, 100), None, 3), None);
        let (r, _) = game(2);
        let (ss, order, mut rec, next) = first(&r);
        let mx = ss[0].sides[0].mons[2].maxhp;
        rec.sides[0].mons[order[0][2] as usize].hp = Some((20, 100));
        rec.sides[0].mons[order[0][2] as usize].hp_color = None;
        let (_, no) = judge(&rec, next, &order, &ss);
        assert_eq!(no as usize, (shown_interval((20, 100), None, mx).is_none()) as usize);
        // exact and fainted forms
        assert_eq!(shown_interval((0, 100), None, 150), Some((0, 0)));
        assert_eq!(shown_interval((77, 150), None, 150), Some((77, 77)));
    }

    #[test]
    fn a_step_with_a_pair_not_fully_known_is_skipped() {
        let (r, _) = game(2);
        let mut v = r.visit(1, &NO_OVERRIDES).unwrap();
        assert!(known_choices(&v).is_some());
        v.asked[0].label.pair = None;
        assert!(known_choices(&v).is_none());
        assert_eq!(Outcome::Skipped(Skip::MidOrigin).code(), 11);
        assert_eq!(Outcome::Failed(Cause::Field).code(), 6);
    }
}
