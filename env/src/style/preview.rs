//! Team preview: the three with the best hit-share score against their six (`hit_score`: our best
//! expected hit capped at 1, less 1.5 times theirs on us) plus each member's style role and opener
//! bonus; the lead is one the style allows, not hard countered by two or more of their six
//! (`players::matchup` below `HARD`).

use super::Kind;
use battle::{Battle, Side, Who};
use cg_engine::sim::data::*;
use players::estimate::Estimator;
use players::matchup::{matchup, HeuristicParams};
use players::threat::type_mult;

/// A matchup this low is a hard counter.
pub const HARD: f32 = -2.0;
/// Weight of each of their six the three answer.
pub const COVER: f32 = 0.5;
/// A role score this high counts as a full role.
pub const ROLE_SCALE: f32 = 6.0;

/// A style's (role, opener, mean matchup) weights.
fn weights(kind: Kind) -> (f32, f32, f32) {
    match kind {
        Kind::Stall => super::stall::PREVIEW_WEIGHTS,
        Kind::Pivot => super::pivot::PREVIEW_WEIGHTS,
        Kind::Sweeper => super::sweeper::PREVIEW_WEIGHTS,
        Kind::Substitute => super::substitute::PREVIEW_WEIGHTS,
        Kind::Status => super::status::PREVIEW_WEIGHTS,
        Kind::Screens => super::screens::PREVIEW_WEIGHTS,
        Kind::TrickRoom => super::trickroom::PREVIEW_WEIGHTS,
    }
}

pub(super) fn has(b: &Battle, i: usize, f: impl Fn(MoveId) -> bool) -> bool {
    b.sets[i].moves.iter().flatten().any(|&m| f(m))
}
pub(super) fn id_in(b: &Battle, i: usize, ids: &[&str]) -> bool {
    has(b, i, |m| ids.contains(&m.data().id))
}
pub(super) fn item(b: &Battle, i: usize) -> &'static str {
    b.sets[i].item.map_or("", |x| x.id())
}
pub(super) fn ability(b: &Battle, i: usize) -> &'static str {
    b.sets[i].ability.id()
}

/// Their six species as shown at preview.
pub(super) fn their_six(b: &Battle) -> Vec<SpeciesId> {
    b.sides[1].team.iter().filter_map(|m| m.preview.or(m.species)).collect()
}

pub(super) fn defensive(b: &Battle, i: usize) -> bool {
    let s = &b.sets[i];
    let nat = s.nature.and_then(|n| NATURES.get(n as usize)).and_then(|n| n.plus);
    let pts = s.points.unwrap_or([0; 6]);
    matches!(nat, Some(Stat::Def) | Some(Stat::Spd)) || (pts[0] >= 16 && (pts[2] >= 16 || pts[4] >= 16))
}

/// Their STAB types on our member are, on average, no better than neutral.
pub(super) fn good_typing(b: &Battle, i: usize) -> bool {
    let six = their_six(b);
    if six.is_empty() {
        return false;
    }
    let ours = b.sets[i].species.data().types;
    let mean: f32 = six.iter().map(|sp| sp.data().types.iter().filter(|t| t.is_real()).map(|&t| type_mult(t, &ours)).fold(0.0, f32::max)).sum::<f32>() / six.len() as f32;
    mean <= 1.0
}

/// The role score of own team member `i` for a style.
pub fn role(kind: Kind, b: &Battle, i: usize) -> f32 {
    super::books::hook!(kind, role(b, i))
}

/// Hit-share score of own member `i` against their six: per opponent, our best expected hit (the
/// Mega form when it holds its stone) capped at 1, less 1.5 times their best likely hit on us
/// capped at 1.
pub fn hit_score(b: &Battle, est: &mut Estimator, i: usize, opp: &[u8]) -> f32 {
    let me = Who { side: Side::Own, slot: i as u8 };
    let set = &b.sets[i];
    let mega = set.item.map_or(false, |it| battle::items::mega_form(it, set.species).is_some());
    let mut total = 0.0;
    for &j in opp {
        let them = Who { side: Side::Opp, slot: j };
        let ours = set.moves.iter().flatten().map(|&m| est.hit(b, me, mega, m, them).expected()).fold(0.0, f32::max).min(1.0);
        let theirs = super::look::likely_moves(b, them).into_iter().map(|(m, _)| est.hit(b, them, false, m, me).expected()).fold(0.0, f32::max).min(1.0);
        total += ours - 1.5 * theirs;
    }
    total
}

/// The preview uses the hit-share score for every style.
fn hit_mode(_kind: Kind) -> bool {
    true
}

/// The style's three picks (roster indices, lead first) from its Battle at team preview.
pub fn picks(kind: Kind, b: &Battle, est: &mut Estimator) -> [u8; 3] {
    let n = (b.n_own as usize).clamp(1, 6);
    let opp: Vec<u8> = (0..6u8).filter(|&j| b.sides[1].team[j as usize].preview.or(b.sides[1].team[j as usize].species).is_some()).collect();
    if n < 3 {
        return players::max_damage::preview_picks(b);
    }
    let p = HeuristicParams::default();
    let mut mu = [[0f32; 6]; 6];
    for i in 0..n {
        for &j in &opp {
            mu[i][j as usize] = matchup(b, est, Who { side: Side::Own, slot: i as u8 }, Who { side: Side::Opp, slot: j }, &p);
        }
    }
    let roles: Vec<f32> = (0..n).map(|i| role(kind, b, i)).collect();
    let (w_role, w_open, w_mean) = weights(kind);
    let value: Vec<f32> = (0..n).map(|i| w_role * roles[i] / ROLE_SCALE + if super::books::hook!(kind, opener(b, i)) { w_open } else { 0.0 }).collect();
    let answers = |set: &[usize]| -> (f32, f32) {
        if opp.is_empty() {
            return (0.0, 0.0);
        }
        let v: Vec<f32> = opp.iter().map(|&j| set.iter().map(|&i| mu[i][j as usize]).fold(f32::NEG_INFINITY, f32::max)).collect();
        (v.iter().copied().fold(f32::INFINITY, f32::min), v.iter().sum::<f32>() / v.len() as f32)
    };
    // the three: worst-case answer to their six (as lookahead's preview), plus the mean, plus their
    // roles
    let mut best: Option<(f32, [usize; 3])> = None;
    for x in 0..n {
        for y in x + 1..n {
            for z in y + 1..n {
                let set = [x, y, z];
                let (worst, mean) = answers(&set);
                let s = worst + w_mean * mean + set.iter().map(|&i| value[i]).sum::<f32>();
                if best.map_or(true, |(v, _)| s > v) {
                    best = Some((s, set));
                }
            }
        }
    }
    if hit_mode(kind) {
        let hs: Vec<f32> = (0..n).map(|i| hit_score(b, est, i, &opp)).collect();
        best = None;
        for x in 0..n {
            for y in x + 1..n {
                for z in y + 1..n {
                    let set = [x, y, z];
                    let s = set.iter().map(|&i| hs[i] + value[i]).sum::<f32>();
                    if best.map_or(true, |(v, _)| s > v) {
                        best = Some((s, set));
                    }
                }
            }
        }
        let (_, mut set) = best.expect("three of at least three");
        let hard = |i: usize| opp.iter().filter(|&&j| mu[i][j as usize] < HARD).count() >= 2;
        let lead_key = |i: usize| (super::books::hook!(kind, lead_ok(b, i)) as u8, !hard(i) as u8, value[i] + hs[i]);
        let mut li = 0;
        for k in 1..3 {
            if lead_key(set[k]).partial_cmp(&lead_key(set[li])) == Some(std::cmp::Ordering::Greater) {
                li = k;
            }
        }
        set.swap(0, li);
        return [set[0] as u8, set[1] as u8, set[2] as u8];
    }
    let (_, mut set) = best.expect("three of at least three");
    // the lead: one the style allows; not hard countered; the best role and worst-case matchup
    let hard = |i: usize| opp.iter().filter(|&&j| mu[i][j as usize] < HARD).count() >= 2;
    let lead_key = |i: usize| (super::books::hook!(kind, lead_ok(b, i)) as u8, !hard(i) as u8, value[i] + answers(&[i]).0 + w_mean * answers(&[i]).1);
    let mut li = 0;
    for k in 1..3 {
        if lead_key(set[k]).partial_cmp(&lead_key(set[li])) == Some(std::cmp::Ordering::Greater) {
            li = k;
        }
    }
    set.swap(0, li);
    [set[0] as u8, set[1] as u8, set[2] as u8]
}
