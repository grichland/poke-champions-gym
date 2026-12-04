//! The speed check of a candidate build (`battle::speed` facts) and the speed repair: when every build of
//! the table that passes the other checks is too fast or too slow for the turn order seen, the nearest
//! nature and Speed points that fit every fact of that Pokemon, item, ability and moves kept.
//!
//! Repair order, cheapest first: the same nature with the smallest change of Speed points; then another
//! nature (one that keeps the plus stat first, then one with its minus on an attacking stat the moves do
//! not use), then the smallest change of points, ties by nature index. Points for more Speed beyond the
//! total of 66 come from stats the moves do not use, in a fixed order: the unused attacking stat, then HP,
//! Def, SpD. Never inverted from a formula: every nature and point count is tried with `battle::speed`.

use crate::from_battle::{POINTS_STAT, POINTS_TOTAL};
use battle::speed::{cand_range, contradicts, SpeedFact};
use cg_engine::sim::data::*;
use cg_engine::sim::MonSpec;

/// Stat indices of `MonSpec::evs` (hp, atk, def, spa, spd, spe).
const HP: usize = 0;
const ATK: usize = 1;
const DEF: usize = 2;
const SPA: usize = 3;
const SPD: usize = 4;
const SPE: usize = 5;

/// The first fact of `facts` build `c` contradicts (None: it passes them all, or items may have changed
/// hands, `free`).
pub fn speed_excluded<'a>(facts: impl IntoIterator<Item = &'a SpeedFact>, c: &MonSpec, free: bool) -> Option<&'a SpeedFact> {
    if free {
        return None;
    }
    facts.into_iter().find(|f| contradicts(f, cand_range(f, c.nature, c.evs[SPE], c.ability, c.item)))
}

/// A repaired build: nature and points before and after, and the stat that gave points (if any).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Repair {
    pub nature_before: u8,
    pub points_before: [u8; 6],
    pub nature: u8,
    pub points: [u8; 6],
    /// the stat index points were taken from first
    pub donor: Option<usize>,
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

/// `c`'s points with `spe` Speed points, the excess over the total taken from donors; None when the donors
/// cannot cover it.
fn with_speed(c: &MonSpec, spe: u8, donors: &[usize]) -> Option<([u8; 6], Option<usize>)> {
    let mut p = c.evs;
    p[SPE] = spe;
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

/// The cheapest nature and Speed points (see the header) with which `c` fits every fact of `facts`; None
/// when none does (the facts need an item or ability, or contradict each other). The item, ability and
/// moves are kept.
pub fn repair(c: &MonSpec, facts: &[SpeedFact]) -> Option<Repair> {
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
            let Some((points, donor)) = with_speed(c, spe, &donors) else { continue };
            let fits = facts.iter().all(|f| !contradicts(f, cand_range(f, n, spe, c.ability, c.item)));
            if fits {
                best = Some((key, Repair { nature_before: c.nature, points_before: c.evs, nature: n, points, donor }));
            }
        }
    }
    best.map(|(_, r)| r)
}

/// `c` with a repair applied.
pub fn repaired(c: &MonSpec, r: &Repair) -> MonSpec {
    MonSpec { nature: r.nature, evs: r.points, ..*c }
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
        // adamant 0 Speed points: 122; they moved first against 130: 8 more points (130), from nothing else
        let c = chomp("adamant", [0, 32, 0, 0, 0, 0], &["earthquake"]);
        let r = repair(&c, &[fact(true, 130)]).unwrap();
        assert_eq!((r.nature, r.points[SPE], r.donor), (c.nature, 8, None));
        assert_eq!(battle::speed::raw_speed(c.species, r.nature, r.points[SPE]), 130);
        // with 66 points in use the Speed points come from the unused attacking stat (SpA) first, then HP
        let c = chomp("adamant", [2, 32, 0, 32, 0, 0], &["earthquake"]);
        let r = repair(&c, &[fact(true, 130)]).unwrap();
        assert_eq!((r.points, r.donor), ([2, 32, 0, 24, 0, 8], Some(SPA)));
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
}
