//! The `pilot_pivot` playbook: its rules, checked in order (numbers in the comments are the
//! playbook's rule numbers), its rule names (`RULES`) and its hooks for team preview and the common
//! core.
#![allow(unused_imports)]

use super::books::*;
use super::look::*;
use super::{turns_left, Ctx};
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


pub(super) fn pivot(c: &mut Ctx) -> Pick {
    let k = c.k;
    let b = c.b;
    let hz = k.entries.iter().map(|e| e.hazard).fold(f32::INFINITY, f32::min);
    let pivots: Vec<usize> = (0..k.opts.len()).filter(|&i| c.allowed(i) && PIVOTS.contains(&id_of(c, i))).collect();
    // 8: no chaining into a side where every switch-in loses 25% or more
    let can_pivot = !pivots.is_empty() && ok_pivot(c);
    let blocked = !pivots.is_empty() && !can_pivot;
    // 6: into a likely Ground switch-in, U-turn or Flip Turn over Volt Switch
    let ground_in = matches!(k.pred, Pred::Switch(s) if Fighter::opp(b, s as usize).has_type(Type::Ground));
    let pick_pivot = |damaging: bool| -> Option<(usize, bool)> {
        let mut xs: Vec<usize> = pivots.iter().copied().filter(|&i| !damaging || !k.opts[i].status).collect();
        xs.sort_by(|&x, &y| k.opts[y].exp.partial_cmp(&k.opts[x].exp).unwrap_or(std::cmp::Ordering::Equal).then(x.cmp(&y)));
        let first = *xs.first()?;
        if ground_in && id_of(c, first) == "voltswitch" {
            if let Some(&alt) = xs.iter().find(|&&i| matches!(id_of(c, i), "uturn" | "flipturn")) {
                return Some((alt, true));
            }
        }
        Some((first, false))
    };
    // 7: Grassy Glide in Grassy Terrain to pick off
    if c.est.field.terrain_is("grassyterrain") {
        if let Some(i) = c.find(&["grassyglide"]) {
            if k.opts[i].p_ko >= POSSIBLE && k.opts[i].prio > 0 {
                return Some((c.act(i), "grassy glide", k.opts[i].p_ko));
            }
        }
    }
    // 1: losing, and the pivot acts before their likely KO or we survive it
    if k.m < LOSING && can_pivot {
        if let Some((i, dodged)) = pick_pivot(false) {
            let o = &k.opts[i];
            if k.we_first(o.prio) >= 0.5 || k.ko_before(o.prio) < LIKELY {
                return Some((c.act(i), if dodged { "pivot dodge ground" } else { "pivot losing" }, k.m));
            }
        }
    }
    // 4: Regenerator at 60% or less: hard switch to a safe switch-in
    let regen = b.mon(k.me).ability.map(|a| a.id()) == Some("regenerator");
    let can_ko = c.best_ko().map_or(false, |i| k.opts[i].p_ko >= LIKELY);
    if regen && k.hp <= 0.6 && !can_ko && b.track.sides[0].switch_run < 2 {
        if let Some(e) = k.entries.iter().filter(|e| e.ko < LIKELY && e.taken < 0.5 * (e.taken + e.hp_after) && e.m > LOSING).min_by(|x, y| x.taken.partial_cmp(&y.taken).unwrap()) {
            return Some((e.a, "regenerator switch", k.hp));
        }
    }
    // 5: Parting Shot against an attacker that would set up on the next switch-in
    if can_pivot && foe_setup_threat(c) {
        if let Some(i) = c.find(&["partingshot"]) {
            return Some((c.act(i), "parting shot", k.m));
        }
    }
    // 3: winning: attack, unless they are likely to switch to a counter
    if k.m > -LOSING {
        if let (Pred::Switch(_), true) = (k.pred, can_pivot) {
            if let Some((i, dodged)) = pick_pivot(false) {
                return Some((c.act(i), if dodged { "pivot dodge ground" } else { "pivot predicted switch" }, k.m));
            }
        }
        if let Some(i) = attack(c) {
            return Some((c.act(i), "attack winning", k.m));
        }
    }
    // 2: even: a pivot doing 70% or more of our best damage
    if k.m >= LOSING && k.m <= -LOSING && can_pivot {
        if let Some((i, dodged)) = pick_pivot(true) {
            if k.opts[i].exp >= 0.7 * k.best_exp() && k.best_exp() > 0.0 {
                return Some((c.act(i), if dodged { "pivot dodge ground" } else { "pivot even" }, k.m));
            }
        }
    }
    if blocked && k.m < -LOSING {
        return attack(c).map(|i| (c.act(i), "pivot blocked by hazards", hz));
    }
    // keeping the matchup: losing with no pivot, hard switch to a clearly better matchup
    if k.m < LOSING && b.track.sides[0].switch_run < 2 {
        if let Some(e) = better_entry(c) {
            return Some((e.a, "switch losing", e.m));
        }
    }
    // otherwise attack
    attack(c).map(|i| (c.act(i), if k.m < LOSING { "attack losing" } else { "attack even" }, k.m))
}

/// The switch-in with the best matchup when it is positive, half a point above ours, not likely
/// KOed and not paying 25% or more in hazards.
pub(super) fn better_entry<'a>(c: &Ctx<'a>) -> Option<&'a Entry> {
    let k = c.k;
    k.entries.iter().filter(|e| e.ko < LIKELY && e.hazard < 0.25 && e.m > 0.0 && e.m > k.m + 0.5).max_by(|x, y| x.m.partial_cmp(&y.m).unwrap_or(std::cmp::Ordering::Equal).then(y.a.cmp(&x.a)))
}

/// Our likely KO if there is a possible one, else the most damage; a pivot move only when nothing
/// else does damage (an attack is not a pivot away).
fn attack(c: &Ctx) -> Option<usize> {
    let k = c.k;
    let ids: Vec<usize> = (0..k.opts.len()).filter(|&i| c.allowed(i) && !k.opts[i].status && !PIVOTS.contains(&id_of(c, i))).collect();
    let key = |i: usize| (k.opts[i].p_ko >= POSSIBLE, if k.opts[i].p_ko >= POSSIBLE { k.opts[i].p_ko } else { 0.0 }, k.opts[i].exp);
    let best = ids.iter().copied().max_by(|&x, &y| key(x).partial_cmp(&key(y)).unwrap_or(std::cmp::Ordering::Equal).then(y.cmp(&x)));
    match best {
        Some(i) if k.opts[i].exp > 0.0 => Some(i),
        _ => c.best_ko().or_else(|| c.best_damage()),
    }
}

/// Rule names, counted by `Fired` (CORE comes first; at most 24 here).
pub const RULES: &[&str] = &["grassy glide", "pivot losing", "regenerator switch", "parting shot", "pivot predicted switch", "attack winning", "pivot even", "pivot dodge ground", "pivot blocked by hazards", "switch losing", "attack losing", "attack even"];

/// Preview weights: (role, opener bonus, mean matchup).
pub const PREVIEW_WEIGHTS: (f32, f32, f32) = (1.0, 0.0, 3.0);

pub(super) fn role(b: &Battle, i: usize) -> f32 {
    let mut s = 0.0;
    if id_in(b, i, &PIVOTS) {
        s += 3.0;
    }
    if ability(b, i) == "regenerator" {
        s += 2.0;
    }
    if ability(b, i) == "intimidate" {
        s += 1.0;
    }
    if matches!(item(b, i), "choicescarf" | "choiceband" | "choicespecs") {
        s += 1.0;
    }
    if good_typing(b, i) {
        s += 1.0;
    }
    s
}

pub(super) fn opener(_b: &Battle, _i: usize) -> bool {
    false
}

pub(super) fn lead_ok(_b: &Battle, _i: usize) -> bool {
    true
}

pub(super) fn entry_bonus(b: &Battle, _est: &mut Estimator, _foe: Who, slot: u8) -> f32 {
    if b.sets[slot as usize].ability.id() == "regenerator" {
        0.1
    } else {
        0.0
    }
}

pub(super) fn denied(_c: &mut Ctx, _i: usize) -> bool {
    false
}
