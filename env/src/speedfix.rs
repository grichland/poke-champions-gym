//! The speed check of a candidate build (`battle::speed` facts) and the speed repair: when every
//! build of the table that passes the other checks is too fast or too slow for the turn order seen,
//! the nearest nature and Speed points that fit every fact of that Pokemon, item, ability and moves
//! kept.
//!
//! Repair order, cheapest first: the same nature with the smallest change of Speed points; then
//! another nature (one that keeps the plus stat first, then one with its minus on an attacking stat
//! the moves do not use), then the smallest change of points, ties by nature index. Points for more
//! Speed beyond the total of 66 come from stats the moves do not use, in a fixed order: the unused
//! attacking stat, then HP, Def, SpD. Never inverted from a formula: every nature and point count
//! is tried with `battle::speed`.
//!
//! With `hp` (`worlds::Checks::speedhp`), points a repair frees (fewer Speed points than the build
//! had) go to HP, then Def, then SpD (at most 32 each), so the build keeps its total. With the
//! Scarf fallback (`scarf_repair`, `worlds::Checks::scarf`): when no nature and points fit, the
//! build holding a Choice Scarf instead of its item, then repaired the same way, before the speed
//! facts are dropped (the caller decides when a Scarf may be given: its item not shown, Item
//! Clause, a species the table shows with a Choice item).

use crate::from_battle::{POINTS_STAT, POINTS_TOTAL};
use battle::speed::{cand_range, contradicts, tied, SpeedFact};
use cg_engine::sim::data::*;
use cg_engine::sim::MonSpec;

/// Stat indices of `MonSpec::evs` (hp, atk, def, spa, spd, spe).
const HP: usize = 0;
const ATK: usize = 1;
const DEF: usize = 2;
const SPA: usize = 3;
const SPD: usize = 4;
const SPE: usize = 5;

/// The first fact of `facts` build `c` contradicts (None: it passes them all, or items may have
/// changed hands, `free`).
pub fn speed_excluded<'a>(facts: impl IntoIterator<Item = &'a SpeedFact>, c: &MonSpec, free: bool) -> Option<&'a SpeedFact> {
    if free {
        return None;
    }
    facts.into_iter().find(|f| contradicts(f, cand_range(f, c.nature, c.evs[SPE], c.ability, c.item)))
}

/// Speed ties: a build whose speed equals ours in a fact explains that turn's order only by the
/// engine's coin (`battle::speed::tied`), so it is half as likely per such fact: its share of the
/// draws is multiplied by `TIE` per tied fact (`worlds`, beside the damage factor). A tie never
/// contradicts alone, so without a further rule a 0-Speed build tied with ours would survive any
/// number of "they moved first" turns: when every candidate has `TIE_RUN` or more ties all won, or
/// all lost (`tie_struck`), the ties count as a contradiction and `speedfix` repairs the Speed (a
/// repair is never tie-struck itself).
pub const TIE: f64 = 0.5;
/// Ties in one direction (and none in the other) that make a build tie-struck.
pub const TIE_RUN: u32 = 3;

/// The facts of `facts` build `c` explains only by a speed tie: (won, they moved first; lost,
/// second); none while items may have changed hands (`free`).
pub fn ties<'a>(facts: impl IntoIterator<Item = &'a SpeedFact>, c: &MonSpec, free: bool) -> (u32, u32) {
    if free {
        return (0, 0);
    }
    ties_with(facts, c.nature, c.evs[SPE], c.ability, c.item)
}

fn ties_with<'a>(facts: impl IntoIterator<Item = &'a SpeedFact>, nature: u8, spe: u8, ability: AbilityId, item: ItemId) -> (u32, u32) {
    let (mut won, mut lost) = (0, 0);
    for f in facts {
        if tied(f, cand_range(f, nature, spe, ability, item)) {
            if f.first {
                won += 1;
            } else {
                lost += 1;
            }
        }
    }
    (won, lost)
}

fn struck((won, lost): (u32, u32)) -> bool {
    (won >= TIE_RUN && lost == 0) || (lost >= TIE_RUN && won == 0)
}

/// `TIE_RUN` or more ties of build `c` all in one direction (see `TIE`).
pub fn tie_struck<'a>(facts: impl IntoIterator<Item = &'a SpeedFact>, c: &MonSpec, free: bool) -> bool {
    struck(ties(facts, c, free))
}

/// What the repair must fix: a contradicted fact (`speed_excluded`), or ties that are a
/// contradiction together (`tie_struck`).
pub fn speed_fails(facts: &[SpeedFact], c: &MonSpec, free: bool) -> bool {
    speed_excluded(facts, c, free).is_some() || tie_struck(facts, c, free)
}

/// The draw factor of build `c` for its ties (`TIE` per tied fact).
pub fn tie_factor(facts: &[SpeedFact], c: &MonSpec, free: bool) -> f64 {
    let (won, lost) = ties(facts, c, free);
    TIE.powi((won + lost) as i32)
}

/// A repaired build: nature and points before and after, and the stat that gave points (if any);
/// its item before and after (the same unless the Scarf fallback gave it a Choice Scarf).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Repair {
    /// the nature and points before the repair
    pub nature_before: u8,
    pub points_before: [u8; 6],
    /// the nature and points after it
    pub nature: u8,
    pub points: [u8; 6],
    /// the stat index points were taken from first
    pub donor: Option<usize>,
    /// the item before and after the repair
    pub item_before: ItemId,
    pub item: ItemId,
}

impl Repair {
    /// The Scarf fallback gave it another item.
    pub fn item_changed(&self) -> bool {
        self.item != self.item_before
    }
}

/// The attacking stats (Atk, SpA, Def for Body Press) the build's moves use.
fn used_stats(c: &MonSpec) -> [bool; 6] {
    let mut u = [false; 6];
    for m in &c.moves[..(c.nmoves as usize).min(4)] {
        let d = m.data();
        let stat = match d.override_offensive_stat {
            Some(Stat::Def) => Some(DEF),
            Some(Stat::Spa) => Some(SPA),
            Some(Stat::Atk) => Some(ATK),
            _ => match d.category {
                Category::Physical if !d.offensive_pokemon_target => Some(ATK),
                Category::Special => Some(SPA),
                _ => None,
            },
        };
        if let Some(s) = stat {
            u[s] = true;
        }
    }
    u
}

fn stat_index(s: Option<Stat>) -> Option<usize> {
    s.map(|s| match s {
        Stat::Hp => HP,
        Stat::Atk => ATK,
        Stat::Def => DEF,
        Stat::Spa => SPA,
        Stat::Spd => SPD,
        Stat::Spe => SPE,
    })
}

/// `c`'s points with `spe` Speed points, the excess over the total taken from donors; None when the
/// donors cannot cover it. `hp`: the points fewer Speed points free go to HP, then Def, then SpD
/// (32 at most each).
fn with_speed(c: &MonSpec, spe: u8, donors: &[usize], hp: bool) -> Option<([u8; 6], Option<usize>)> {
    let mut p = c.evs;
    p[SPE] = spe;
    if hp && spe < c.evs[SPE] {
        let mut free = c.evs[SPE] - spe;
        for s in [HP, DEF, SPD] {
            let add = free.min(POINTS_STAT.saturating_sub(p[s]));
            p[s] += add;
            free -= add;
        }
    }
    let total: u16 = p.iter().map(|&x| x as u16).sum();
    let mut excess = total.saturating_sub(POINTS_TOTAL);
    let mut first = None;
    for &d in donors {
        if excess == 0 {
            break;
        }
        let take = excess.min(p[d] as u16);
        if take > 0 {
            p[d] -= take as u8;
            excess -= take;
            first.get_or_insert(d);
        }
    }
    (excess == 0 && p.iter().all(|&x| x <= POINTS_STAT)).then_some((p, first))
}

/// The cheapest nature and Speed points (see the header) with which `c` fits every fact of `facts`;
/// None when none does (the facts need an item or ability, or contradict each other). The item,
/// ability and moves are kept.
pub fn repair(c: &MonSpec, facts: &[SpeedFact]) -> Option<Repair> {
    repair_with(c, facts, false)
}

/// `repair`, with the freed points put into HP when `hp` (see the header).
pub fn repair_with(c: &MonSpec, facts: &[SpeedFact], hp: bool) -> Option<Repair> {
    if facts.is_empty() {
        return None;
    }
    let used = used_stats(c);
    let unused_attack: Vec<usize> = [ATK, SPA].into_iter().filter(|&s| !used[s]).collect();
    let mut donors = unused_attack.clone();
    for s in [HP, DEF, SPD] {
        if !used[s] && !donors.contains(&s) {
            donors.push(s);
        }
    }
    let old = &NATURES[c.nature as usize % NATURES.len()];
    let old_effect = (old.plus, old.minus);
    // (nature changed, preference rank, change of points, nature index, points)
    let mut best: Option<((bool, u8, u8, u8, u8), Repair)> = None;
    for n in 0..NATURES.len() as u8 {
        let nd = &NATURES[n as usize];
        let changed = n != c.nature;
        // another nature with the same effect is the same build
        if changed && (nd.plus, nd.minus) == old_effect {
            continue;
        }
        let keeps_plus = old.plus.is_some() && nd.plus == old.plus;
        let minus_unused = stat_index(nd.minus).map_or(false, |m| unused_attack.contains(&m));
        let rank = if changed { (!keeps_plus) as u8 * 2 + (!minus_unused) as u8 } else { 0 };
        for spe in 0..=POINTS_STAT {
            let key = (changed, rank, (spe as i16 - c.evs[SPE] as i16).unsigned_abs() as u8, n, spe);
            if best.as_ref().map_or(false, |(k, _)| *k <= key) {
                continue;
            }
            let Some((points, donor)) = with_speed(c, spe, &donors, hp) else { continue };
            let fits = facts.iter().all(|f| !contradicts(f, cand_range(f, n, spe, c.ability, c.item))) && !struck(ties_with(facts, n, spe, c.ability, c.item));
            if fits {
                best = Some((key, Repair { nature_before: c.nature, points_before: c.evs, nature: n, points, donor, item_before: c.item, item: c.item }));
            }
        }
    }
    best.map(|(_, r)| r)
}

/// `c` with a repair applied.
pub fn repaired(c: &MonSpec, r: &Repair) -> MonSpec {
    MonSpec { nature: r.nature, evs: r.points, item: r.item, ..*c }
}

/// The Scarf fallback (see the header): `c` holding a Choice Scarf, its nature and points kept when
/// that fits every fact, else repaired (`repair_with`); None when nothing fits. The caller has
/// checked that it may hold one.
pub fn scarf_repair(c: &MonSpec, facts: &[SpeedFact], hp: bool) -> Option<Repair> {
    if facts.is_empty() || c.item == items::CHOICESCARF {
        return None;
    }
    let s = MonSpec { item: items::CHOICESCARF, ..*c };
    let mut r = if !speed_fails(facts, &s, false) {
        Repair { nature_before: c.nature, points_before: c.evs, nature: c.nature, points: c.evs, donor: None, item_before: c.item, item: s.item }
    } else {
        repair_with(&s, facts, hp)?
    };
    r.item_before = c.item;
    Some(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use battle::ItemState;

    fn chomp(nature: &str, evs: [u8; 6], moves: &[&str]) -> MonSpec {
        let mut mv = [MoveId::NONE; 4];
        for (i, m) in moves.iter().enumerate() {
            mv[i] = MoveId::from_id(m).unwrap();
        }
        MonSpec { species: SpeciesId::from_id("garchomp").unwrap(), ability: abilities::ROUGHSKIN, item: ItemId::NONE, moves: mv, nmoves: moves.len() as u8, nature: nature_from_id(nature).unwrap(), evs, gender: 1 }
    }

    fn fact(first: bool, ours: u16) -> SpeedFact {
        SpeedFact { ours, first, form: SpeciesId::from_id("garchomp").unwrap(), item: ItemState::Unknown, ..SpeedFact::default() }
    }

    #[test]
    fn check_both_ways() {
        let c = chomp("adamant", [2, 32, 0, 0, 0, 32], &["earthquake"]);
        // adamant 32 Speed points: 154
        assert!(speed_excluded(&[fact(true, 154)], &c, false).is_none());
        assert!(speed_excluded(&[fact(true, 155)], &c, false).is_some());
        assert!(speed_excluded(&[fact(false, 153)], &c, false).is_some());
        assert!(speed_excluded(&[fact(true, 155)], &c, true).is_none());
    }

    #[test]
    fn same_nature_smallest_change() {
        // adamant 0 Speed points: 122; they moved first against 130: 8 more points (130), from
        // nothing else
        let c = chomp("adamant", [0, 32, 0, 0, 0, 0], &["earthquake"]);
        let r = repair(&c, &[fact(true, 130)]).unwrap();
        assert_eq!((r.nature, r.points[SPE], r.donor), (c.nature, 8, None));
        assert_eq!(battle::speed::raw_speed(c.species, r.nature, r.points[SPE]), 130);
        // with 66 points in use the Speed points come from the unused attacking stat (SpA) first,
        // then HP
        let c = chomp("adamant", [2, 32, 0, 32, 0, 0], &["earthquake"]);
        let r = repair(&c, &[fact(true, 130)]).unwrap();
        assert_eq!((r.points, r.donor), ([2, 32, 0, 24, 0, 8], Some(SPA)));
    }

    #[test]
    fn freed_points_go_to_hp() {
        // adamant 32 Speed points (154); they moved second against 125: 3 points, 29 freed: HP 2 +
        // 29 = 31
        let c = chomp("adamant", [2, 32, 0, 0, 0, 32], &["earthquake"]);
        let r = repair_with(&c, &[fact(false, 125)], true).unwrap();
        assert_eq!(r.points, [31, 32, 0, 0, 0, 3]);
        // beyond 32 in HP the rest goes to Def, then SpD; the old rule leaves them unspent
        let c = chomp("adamant", [32, 32, 0, 0, 0, 2], &["earthquake"]);
        let r = repair_with(&c, &[fact(false, 110)], true).unwrap();
        assert!(r.points[SPE] < 2 && r.points[HP] == 32 && r.points[DEF] > 0, "{:?}", r);
        assert_eq!(r.points.iter().map(|&x| x as u16).sum::<u16>(), c.evs.iter().map(|&x| x as u16).sum::<u16>());
        let old = repair(&c, &[fact(false, 110)]).unwrap();
        assert_eq!((old.points[DEF], old.points[SPE]), (0, r.points[SPE]));
        assert!(!r.item_changed());
    }

    #[test]
    fn scarf_fallback() {
        // beyond any nature and points (154 at most): a Choice Scarf (adamant 32: 231) explains it
        let c = chomp("adamant", [2, 32, 0, 0, 0, 32], &["earthquake"]);
        assert!(repair(&c, &[fact(true, 200)]).is_none());
        let r = scarf_repair(&c, &[fact(true, 200)], true).unwrap();
        assert_eq!((r.item, r.item_before, r.nature, r.points), (items::CHOICESCARF, ItemId::NONE, c.nature, c.evs));
        assert!(r.item_changed());
        assert!(speed_excluded(&[fact(true, 200)], &repaired(&c, &r), false).is_none());
        // a Scarf and fewer points: slower than 150 with a Scarf needs at most 99 raw (adamant 0
        // points: 122)
        assert!(scarf_repair(&c, &[fact(false, 150)], true).is_none());
        // too fast even with a Scarf
        assert!(scarf_repair(&c, &[fact(true, 400)], true).is_none());
    }

    #[test]
    fn nature_change() {
        // adamant 32: 154; they moved second against 125: 3 points
        let c = chomp("adamant", [2, 32, 0, 0, 0, 32], &["earthquake"]);
        let r = repair(&c, &[fact(false, 125)]).unwrap();
        assert_eq!((r.nature, r.points[SPE]), (c.nature, 3));
        // below 122 (0 points) needs -Spe, keeping +Atk (brave), the points nearest 32 (12: 120)
        let r = repair(&c, &[fact(false, 120)]).unwrap();
        assert_eq!((NATURES[r.nature as usize].plus, NATURES[r.nature as usize].minus, r.points[SPE]), (Some(Stat::Atk), Some(Stat::Spe), 12));
        // faster than 32 points allow (154): +Spe, minus on SpA (unused)
        let c = chomp("adamant", [2, 32, 0, 0, 0, 0], &["earthquake"]);
        let r = repair(&c, &[fact(true, 160)]).unwrap();
        assert_eq!((NATURES[r.nature as usize].plus, NATURES[r.nature as usize].minus), (Some(Stat::Spe), Some(Stat::Spa)));
        assert_eq!(r.points[SPE], 24);
        // contradicting facts: none
        assert!(repair(&c, &[fact(true, 160), fact(false, 150)]).is_none());
        // beyond any build of it (a Scarf would explain it): none
        assert!(repair(&c, &[fact(true, 400)]).is_none());
    }

    /// Ties weigh, and a run of them one way is a contradiction the repair fixes, in both
    /// directions.
    #[test]
    fn speed_ties() {
        // adamant 32 Speed points: 154; adamant 0: 122 (Garchomp)
        let c = chomp("adamant", [2, 32, 0, 0, 0, 32], &["earthquake"]);
        let won = [fact(true, 154), fact(true, 154), fact(true, 154)];
        let lost = [fact(false, 154), fact(false, 154), fact(false, 154)];
        assert_eq!(ties(&won, &c, false), (3, 0));
        assert_eq!(ties(&lost, &c, false), (0, 3));
        assert_eq!(ties(&won, &c, true), (0, 0), "items free: no speed check");
        // a tie never contradicts alone, so the plain check passes the build whatever the count
        assert!(speed_excluded(&won, &c, false).is_none() && speed_excluded(&lost, &c, false).is_none());
        assert!(tie_struck(&won, &c, false) && tie_struck(&lost, &c, false));
        assert!(speed_fails(&won, &c, false) && speed_fails(&lost, &c, false));
        // two one way, or ties both ways (a true tie): weighed, not struck
        assert!(!tie_struck(&won[..2], &c, false));
        let mixed = [fact(true, 154), fact(true, 154), fact(true, 154), fact(false, 154)];
        assert!(!tie_struck(&mixed, &c, false));
        assert_eq!(tie_factor(&won[..2], &c, false), 0.25);
        assert_eq!(tie_factor(&mixed, &c, false), 0.0625);
        assert_eq!(tie_factor(&[fact(true, 150)], &c, false), 1.0, "faster: no tie");
        assert_eq!(tie_factor(&[fact(false, 160)], &c, false), 1.0, "slower: no tie");
        // the repair leaves the tie: won three, faster (no Speed point left: Jolly, its minus on
        // the unused Special Attack, points kept); lost three, one Speed point fewer
        let r = repair(&c, &won).unwrap();
        assert!(!tie_struck(&won, &repaired(&c, &r), false) && speed_excluded(&won, &repaired(&c, &r), false).is_none());
        assert_eq!((NATURES[r.nature as usize].id, r.points[SPE]), ("jolly", 32), "{:?}", r);
        let r = repair(&c, &lost).unwrap();
        assert_eq!((NATURES[r.nature as usize].id, r.points[SPE]), ("adamant", 31), "{:?}", r);
        // a 0-Speed build tied with ours, "they moved first" turn after turn
        let slow = chomp("adamant", [32, 32, 0, 0, 2, 0], &["earthquake"]);
        let first = [fact(true, 122), fact(true, 122), fact(true, 122), fact(true, 122)];
        assert!(speed_excluded(&first, &slow, false).is_none() && tie_struck(&first, &slow, false));
        let r = repair(&slow, &first).unwrap();
        assert_eq!(r.points[SPE], 1, "{:?}", r);
    }
}
