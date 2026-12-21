//! The `pilot_trickroom` playbook: its rules, checked in order (numbers in the comments are the
//! playbook's rule numbers), its rule names (`RULES`) and its hooks for team preview and the common
//! core. Under Trick Room `Look::first` already counts the slower side as first; Trick Room's own
//! -7 priority makes `Look::ko_before(prio)` their chance to KO the setter before it moves,
//! whatever the speeds; `room_left(b, "trickroom", 5)` counts its turns; Psychic Terrain already
//! stops their priority on a grounded target in the estimate (so in `foes` and `t_ko`).
//!
//! Speeds are compared without Trick Room: a member "gains" from it when more of their remaining
//! Pokémon (seen ones, the unseen preview ones weighted to fill their count) are faster than it
//! than slower.
#![allow(unused_imports)]

use super::books::*;
use super::look::*;
use super::{room_left, turns_left, Ctx};
#[allow(unused_imports)]
use battle::{track::is_protect, Act, Battle, Side, Who};
#[allow(unused_imports)]
use cg_engine::sim::data::*;
#[allow(unused_imports)]
use players::{estimate::priority, lists::{self, class}, pilots::foe_last, threat::left, view::{has_vol, speed, Fighter}};
#[allow(unused_imports)]
use super::preview::{ability, defensive, good_typing, has, id_in, item, their_six};
#[allow(unused_imports)]
use players::estimate::Estimator;
#[allow(unused_imports)]
use players::view::{neutral_stats, FieldView};

const TR: &str = "trickroom";
/// A damaging move this strong (base power, x1.5 with STAB) makes an attacker.
const STRONG: f32 = 90.0;
/// Preview role of a Trick Room setter: high enough that a team with one brings it (role weight 1).
const SETTER_ROLE: f32 = 18.0;

fn tr_up(b: &Battle) -> bool {
    b.field.rooms[0].is_some()
}
fn tr_left(b: &Battle) -> u16 {
    room_left(b, TR, 5).unwrap_or(0)
}
/// Who set the Trick Room that is up (their last move when the Battle did not say).
fn tr_by(b: &Battle) -> Option<Side> {
    let t = b.field.rooms[0]?;
    t.by.map(|w| w.side).or_else(|| if b.side(Side::Own).last.mv.map_or(false, |m| m.data().id == TR) { Some(Side::Own) } else { Some(Side::Opp) })
}

fn strong_move(mv: MoveId, types: &[Type]) -> bool {
    let d = mv.data();
    d.category != Category::Status && d.base_power as f32 * if types.contains(&d.ty) { 1.5 } else { 1.0 } >= STRONG
}
/// Our member has a strong attack.
fn attacker(b: &Battle, slot: u8) -> bool {
    let types = b.sets[slot as usize].species.data().types;
    b.sets[slot as usize].moves.iter().flatten().any(|&m| strong_move(m, &types))
}
fn knows_tr(b: &Battle, slot: u8) -> bool {
    set_has(b, slot, |m| m.data().id == TR)
}

/// Their remaining Pokémon with weights: seen ones 1, unseen preview ones sharing what is left of
/// their count.
fn their_rest(b: &Battle) -> Vec<(Who, f32)> {
    let mut v = Vec::new();
    let mut unseen = Vec::new();
    for j in 0..6u8 {
        let m = &b.sides[1].team[j as usize];
        let w = Who { side: Side::Opp, slot: j };
        if m.seen {
            if !m.fainted {
                v.push((w, 1.0));
            }
        } else if m.preview.or(m.species).is_some() {
            unseen.push(w);
        }
    }
    let missing = (left(b, Side::Opp) as usize).saturating_sub(v.len());
    if missing > 0 && !unseen.is_empty() {
        let w = (missing as f32 / unseen.len() as f32).min(1.0);
        v.extend(unseen.into_iter().map(|x| (x, w)));
    }
    v
}

/// Speed without Trick Room.
fn spe(b: &Battle, est: &mut Estimator, w: Who) -> u32 {
    let f = est.fighter(b, w, false);
    let mut field = est.field;
    field.trick_room = false;
    speed(&f, &field)
}

/// How many more of their remaining Pokémon Trick Room turns in our member's favour than against
/// it.
fn gain(b: &Battle, est: &mut Estimator, slot: u8, rest: &[(Who, f32)]) -> f32 {
    let me = spe(b, est, Who { side: Side::Own, slot });
    rest.iter().map(|&(w, x)| {
        let t = spe(b, est, w);
        if t > me {
            x
        } else if t < me {
            -x
        } else {
            0.0
        }
    }).sum()
}

/// Our members left (not fainted), with the active one.
fn ours_left(b: &Battle) -> Vec<u8> {
    (0..6u8).filter(|&s| b.picks.iter().flatten().any(|&p| p == s) || b.active(Side::Own).map_or(false, |w| w.slot == s)).filter(|&s| {
        let m = b.mon(Who { side: Side::Own, slot: s });
        !m.fainted && m.hp > 0.0
    }).collect()
}

/// Our team under Trick Room: (slow attackers left, the attackers' summed gain).
fn team_gain(b: &Battle, est: &mut Estimator) -> (usize, f32) {
    let rest = their_rest(b);
    let mut n = 0;
    let mut sum = 0.0;
    for s in ours_left(b) {
        if !attacker(b, s) {
            continue;
        }
        let g = gain(b, est, s, &rest);
        sum += g;
        if g > 0.0 {
            n += 1;
        }
    }
    (n, sum)
}

/// The Trick Room that is up works for us: ours, or theirs while our attackers gain from it.
fn tr_ours(b: &Battle, est: &mut Estimator) -> bool {
    tr_up(b) && (tr_by(b) == Some(Side::Own) || team_gain(b, est).1 > 0.0)
}

/// Trick Room is worth setting now (rule 6: some slow attacker left, and the attackers gain
/// overall).
fn worth_setting(b: &Battle, est: &mut Estimator) -> bool {
    let (n, g) = team_gain(b, est);
    n > 0 && g > 0.0
}

/// Their chance to KO our active one before an action of priority `prio` (rule 1, 5).
fn setter_risk(c: &mut Ctx, prio: i8) -> f32 {
    c.k.ko_before(prio)
}

fn tr_opt(c: &Ctx) -> Option<usize> {
    c.find(&[TR])
}

/// We set Trick Room earlier in this battle.
fn set_before(b: &Battle) -> bool {
    (0..6u8).any(|s| {
        let m = b.mon(Who { side: Side::Own, slot: s });
        (0..4).any(|i| m.moves[i].map_or(false, |mv| mv.data().id == TR) && m.pp_used[i] > 0)
    })
}

pub(super) fn trickroom(c: &mut Ctx) -> Pick {
    let k = c.k;
    let b = c.b;
    let me = k.me.slot;
    let up = tr_up(b);
    let left_t = tr_left(b);
    // 4: their Trick Room against us: cancel it with ours, Protect, or a safe switch out its turns
    if up && !tr_ours(b, c.est) && left_t >= 2 {
        if let Some(i) = tr_opt(c) {
            if k.ko_before(k.opts[i].prio) < LIKELY {
                return Some((c.act(i), "reverse tr", left_t as f32));
            }
        }
        if k.first < 0.5 {
            if streak(c) == 0 {
                if let Some(i) = protect(c) {
                    return Some((c.act(i), "stall their tr", left_t as f32));
                }
            }
            if k.m < 0.0 && b.track.sides[0].switch_run < 2 {
                if let Some(e) = k.entries.iter().filter(|e| e.ko < POSSIBLE && e.m > k.m + 0.25).max_by(|x, y| x.m.partial_cmp(&y.m).unwrap_or(std::cmp::Ordering::Equal)) {
                    return Some((e.a, "stall switch", e.m));
                }
            }
        }
        return None;
    }
    // 4: their revealed Trick Room not up yet and our team is faster: Taunt or Imprison it first
    let foe_tr = b.mon(k.foe).moves.iter().flatten().any(|m| m.data().id == TR);
    if !up && foe_tr && team_gain(b, c.est).1 < 0.0 && has_vol(b, Side::Opp, conds::TAUNT).is_none() {
        if let Some(i) = c.find(&["taunt"]) {
            if k.ko_before(k.opts[i].prio) < LIKELY {
                return Some((c.act(i), "taunt their tr", 0.0));
            }
        }
        if knows_tr(b, me) && has_vol(b, Side::Own, conds::IMPRISON).is_none() {
            if let Some(i) = c.find(&["imprison"]) {
                return Some((c.act(i), "imprison their tr", 0.0));
            }
        }
    }
    // 1, 3, 5, 6: set (or reset) Trick Room when the setter survives their move and slow attackers
    // gain
    if !up && worth_setting(b, c.est) {
        if let Some(i) = tr_opt(c) {
            let p = setter_risk(c, k.opts[i].prio);
            if p < LIKELY {
                return Some((c.act(i), if set_before(b) { "tr reset" } else { "set trick room" }, p));
            }
            if let Some(j) = protect(c) {
                return Some((c.act(j), "protect first", p));
            }
        }
        // the active one is no setter (or would fall first): a safe setter on the bench comes in
        let need = match tr_opt(c) {
            None => true,
            Some(i) => setter_risk(c, k.opts[i].prio) >= LIKELY,
        };
        if need && !set_before(b) && b.track.sides[0].switch_run < 1 {
            let cur_setter = knows_tr(b, me);
            if let Some(e) = k.entries.iter().filter(|e| knows_tr(b, e.slot) && e.ko < POSSIBLE && e.hp_after >= 0.5).max_by(|x, y| x.hp_after.partial_cmp(&y.hp_after).unwrap_or(std::cmp::Ordering::Equal)) {
                if cur_setter || k.losing() {
                    return Some((e.a, "pivot to setter", e.hp_after));
                }
            }
        }
    }
    // 2, 3: our Trick Room
    if up && tr_ours(b, c.est) {
        let rest = their_rest(b);
        let slow_me = attacker(b, me) && gain(b, c.est, me, &rest) > 0.0;
        if left_t <= 1 {
            // 3: last turn: a KO, else a slow attacker pivots out before it is outsped
            if let Some(i) = c.best_ko() {
                if k.we_first(k.opts[i].prio) >= 0.5 {
                    return Some((c.act(i), "tr last turn ko", k.opts[i].p_ko));
                }
            }
            if slow_me && k.t_ko >= POSSIBLE && ok_pivot(c) {
                if let Some(i) = c.find(&PIVOTS) {
                    return Some((c.act(i), "tr last turn pivot", k.t_ko));
                }
            }
            return None;
        }
        // 2: the setter (no slow attacker itself) pivots to a slow attacker
        if knows_tr(b, me) && !slow_me && ok_pivot(c) {
            let bench_slow = k.entries.iter().any(|e| attacker(b, e.slot) && e.ko < POSSIBLE && e.m > k.m);
            if bench_slow {
                if let Some(i) = c.find(&PIVOTS) {
                    return Some((c.act(i), "tr pivot out", k.m));
                }
            }
        }
        // 2: the setter's work is done: Healing Wish (or an explosion) gives a slow attacker a free
        // entry
        if knows_tr(b, me) && left_t >= 3 && (!slow_me || k.losing()) {
            let bench_slow = ours_left(b).into_iter().any(|s| s != me && attacker(b, s) && gain(b, c.est, s, &rest) > 0.0);
            if bench_slow && c.best_ko().map_or(true, |i| k.opts[i].p_ko < LIKELY) {
                if let Some(i) = c.find(&["healingwish", "lunardance", "memento", "mistyexplosion", "explosion", "selfdestruct"]) {
                    return Some((c.act(i), "tr sack setter", k.m));
                }
            }
        }
        // 2: we move first: the highest KO chance, else the most damage
        if k.first >= 0.5 {
            if let Some(i) = c.best_ko().or_else(|| c.best_damage()) {
                return Some((c.act(i), "tr attack", k.opts[i].p_ko));
            }
        } else if left_t >= 3 && k.m < 0.0 && b.track.sides[0].switch_run < 1 {
            // 2: a fast one losing under our room: bring in a slow attacker that takes the hit
            if let Some(e) = k.entries.iter().filter(|e| attacker(b, e.slot) && e.ko < POSSIBLE && e.m > 0.0).max_by(|x, y| x.m.partial_cmp(&y.m).unwrap_or(std::cmp::Ordering::Equal)) {
                return Some((e.a, "tr bring slow", e.m));
            }
        }
    }
    None
}

/// Rule names, counted by `Fired` (CORE comes first; at most 24 here).
pub const RULES: &[&str] = &[
    "set trick room",
    "tr reset",
    "protect first",
    "pivot to setter",
    "tr attack",
    "tr pivot out",
    "tr bring slow",
    "tr sack setter",
    "tr last turn ko",
    "tr last turn pivot",
    "stall their tr",
    "stall switch",
    "reverse tr",
    "taunt their tr",
    "imprison their tr",
];

/// Preview weights: (role, opener bonus, mean matchup).
pub const PREVIEW_WEIGHTS: (f32, f32, f32) = (1.0, 0.3, 0.25);

fn team_setter(b: &Battle) -> bool {
    (0..(b.n_own as usize).min(6)).any(|i| id_in(b, i, &[TR]))
}

/// Slow by preview: base Speed 60 or less, or slower than most of their six (neutral stats).
fn slow_at_preview(b: &Battle, i: usize) -> bool {
    let sp = b.sets[i].species;
    if sp.data().base_stats[5] <= 60 {
        return true;
    }
    let ours = Fighter::own(b, i, false).stats[5];
    let six = their_six(b);
    let faster = six.iter().filter(|s| neutral_stats(**s)[5] > ours).count();
    !six.is_empty() && faster * 2 > six.len()
}

fn priority_block(b: &Battle, i: usize) -> bool {
    matches!(ability(b, i), "psychicsurge" | "armortail" | "dazzling" | "queenlymajesty") || id_in(b, i, &["psychicterrain"])
}

pub(super) fn role(b: &Battle, i: usize) -> f32 {
    if !team_setter(b) {
        return 0.0;
    }
    let mut s = 0.0;
    if id_in(b, i, &[TR]) {
        s += SETTER_ROLE;
        let n = (b.n_own as usize).min(6);
        let terrain = (0..n).any(|j| priority_block(b, j));
        let bs = b.sets[i].species.data().base_stats;
        let bulky = defensive(b, i) || bs[0] as u32 + bs[2] as u32 + bs[4] as u32 >= 270;
        if bulky || matches!(item(b, i), "focussash" | "mentalherb") || terrain {
            s += 1.0;
        }
    }
    if attacker(b, i as u8) && slow_at_preview(b, i) {
        s += 1.0;
    }
    if priority_block(b, i) {
        s += 1.0;
    }
    s
}

/// Lead with the setter.
pub(super) fn opener(b: &Battle, i: usize) -> bool {
    id_in(b, i, &[TR])
}

pub(super) fn lead_ok(b: &Battle, i: usize) -> bool {
    id_in(b, i, &[TR])
}


/// A slow attacker coming into our Trick Room; a safe setter when it is not up and worth setting.
pub(super) fn entry_bonus(b: &Battle, est: &mut Estimator, foe: Who, slot: u8) -> f32 {
    let x = Who { side: Side::Own, slot };
    if tr_up(b) && tr_ours(b, est) && tr_left(b) >= 2 {
        if attacker(b, slot) && spe(b, est, x) < spe(b, est, foe) {
            return 0.4;
        }
        return 0.0;
    }
    if !tr_up(b) && knows_tr(b, slot) && worth_setting(b, est) && their_ko(b, est, foe, x) < LIKELY {
        return 0.4;
    }
    0.0
}

/// Trick Room that would end our room, set with nothing to gain (6) or into a likely KO (1); setup
/// under our room without a KO next turn (2).
pub(super) fn denied(c: &mut Ctx, i: usize) -> bool {
    let o = c.k.opts[i];
    let b = c.b;
    if o.mv.data().id == TR {
        if tr_up(b) {
            return tr_ours(b, c.est);
        }
        return !worth_setting(b, c.est) || setter_risk(c, o.prio) >= LIKELY;
    }
    if o.status && is_setup(o.mv) && tr_up(b) && tr_ours(b, c.est) {
        let add = boosts_of(o.mv, &b.side(Side::Own).active.boosts);
        return super::sweeper::ko_with(c, c.k.foe, &add) < LIKELY;
    }
    false
}
