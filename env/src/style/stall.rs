//! The `pilot_stall` playbook: its rules, checked in order (numbers in the comments are the
//! playbook's rule numbers), its rule names (`RULES`) and its hooks for team preview and the common
//! core.
#![allow(unused_imports)]

use super::books::*;
use super::look::*;
use super::{turns_left, Ctx};
#[allow(unused_imports)]
use battle::{track::is_protect, Act, Battle, Side, Who, SIDE_CONDS};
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

/// 2: no status on a foe below this HP.
const STATUS_FOE_HP: f32 = 0.5;
/// 4: hazards only while their best hit takes under this share of our HP, and all three of theirs
/// are left.
const HAZARD_HIT: f32 = 0.3;
/// 8: no voluntary switch below this HP (it attacks or recovers instead).
const SWITCH_MIN_HP: f32 = 0.4;
/// 8: the switch-in taking least, less this times its matchup.
const SWITCH_M_WEIGHT: f32 = 0.3;
/// 9: share of an attack's damage counted against it per share of recoil; for it per share drained.
const RECOIL_COST: f32 = 1.0;
const DRAIN_GAIN: f32 = 0.5;
/// 9: an attack that lowers our Attack or Special Attack, when it does not KO.
const DROP_COST: f32 = 0.85;
/// 9: contact last: a non-contact attack this close to the best goes first.
const CONTACT_SHARE: f32 = 0.9;

/// Layers of one of their side's hazards.
fn layers(b: &Battle, id: &str) -> u8 {
    SIDE_CONDS.iter().position(|s| *s == id).and_then(|i| b.side(Side::Opp).conds[i]).map_or(0, |c| c.layers)
}

pub(super) fn stall(c: &mut Ctx) -> Pick {
    let k = c.k;
    let b = c.b;
    // 1: Wish, then Protect into it; recovery at 55% or less
    if b.track.sides[0].wish_turn == Some(b.turn.saturating_sub(1)) {
        if let Some(i) = protect(c) {
            return Some((c.act(i), "wish protect", k.hp));
        }
    }
    if k.hp <= 0.70 && !k.ko_first() {
        if let Some(i) = c.find(&["wish"]) {
            return Some((c.act(i), "wish", k.hp));
        }
    }
    if k.hp <= 0.55 && !k.ko_first() {
        if let Some(i) = recovery(c) {
            if heal_of(c, k.opts[i].mv) > k.t {
                return Some((c.act(i), "recover", k.hp));
            }
        }
    }
    // 2: status the target (not one nearly down)
    // (an Orb holder statuses itself; Toxic Boost and Flare Boost gain from it)
    let skip = matches!(foe_item(c), Some("lumberry" | "toxicorb" | "flameorb"))
        || matches!(foe_ability(c), Some("guts" | "synchronize" | "marvelscale" | "quickfeet" | "toxicboost" | "flareboost"))
        || matches!(k.pred, Pred::Switch(_));
    if foe_status(c) == Status::None && !skip && k.foe_hp >= STATUS_FOE_HP {
        if !matches!(foe_ability(c), Some("poisonheal" | "magicguard")) {
            if let Some(i) = c.find(&["toxic"]) {
                return Some((c.act(i), "status toxic", 0.0));
            }
        }
        if foe_physical(c) {
            if let Some(i) = c.find(&["willowisp"]) {
                return Some((c.act(i), "status willowisp", 0.0));
            }
        }
    }
    // 3: Protect stall on a poisoned, burned or seeded foe with Leftovers
    let chipped = matches!(foe_status(c), Status::Psn | Status::Tox | Status::Brn) || has_vol(b, Side::Opp, conds::LEECHSEED).is_some();
    if chipped && own_item(c) == Some("leftovers") && streak(c) == 0 {
        if let Some(i) = protect(c) {
            return Some((c.act(i), "protect stall", 0.0));
        }
    }
    // 4: hazards when not losing, their three all left and their hit small
    if !k.losing() && left(b, Side::Opp) >= 3 && k.t < HAZARD_HIT * k.hp {
        for (id, rule, cap) in [("stealthrock", "hazard stealthrock", 1), ("spikes", "hazard spikes", 3), ("toxicspikes", "hazard toxicspikes", 2)] {
            if layers(b, id) < cap {
                if let Some(i) = c.find(&[id]) {
                    return Some((c.act(i), rule, 0.0));
                }
            }
        }
    }
    // 5: phaze or Haze a boosted or Substituted foe we cannot KO
    let fa = &b.side(Side::Opp).active;
    let boosted = fa.boosts[0] > 0 || fa.boosts[2] > 0;
    let subbed = has_vol(b, Side::Opp, conds::SUBSTITUTE).is_some();
    let can_ko = c.best_ko().map_or(false, |i| k.opts[i].p_ko >= LIKELY);
    if (boosted || subbed) && !can_ko {
        if let Some(i) = c.find(&PHAZES) {
            return Some((c.act(i), "phaze", 0.0));
        }
        if boosted {
            if let Some(i) = c.find(&HAZES) {
                return Some((c.act(i), "haze", 0.0));
            }
        }
    }
    // 6: Pain Split
    if k.hp <= 0.5 && k.foe_hp >= 0.7 {
        if let Some(i) = c.find(&["painsplit"]) {
            return Some((c.act(i), "pain split", k.hp));
        }
    }
    // 7: Knock Off an item that matters (only items the Battle has shown)
    if matches!(foe_item(c), Some(x) if x == "leftovers" || x == "lifeorb" || x == "sitrusberry" || ItemId::from_id(x).map_or(false, |i| i.data().is_choice)) {
        if let Some(i) = c.find(&["knockoff"]) {
            return Some((c.act(i), "knock off", 0.0));
        }
    }
    // 8: switch to the wall that takes their likely move best (under 35%, not likely KOed, a better
    // matchup than ours), at most twice in a row, not from a Pokémon at low HP
    if k.m < 0.0 && b.track.sides[0].switch_run < 2 && k.hp >= SWITCH_MIN_HP {
        let key = |e: &Entry| e.taken - SWITCH_M_WEIGHT * e.m;
        let best = k
            .entries
            .iter()
            .filter(|e| e.ko < LIKELY && e.taken < 0.35 && e.m > k.m)
            .min_by(|x, y| key(x).partial_cmp(&key(y)).unwrap_or(std::cmp::Ordering::Equal).then(x.a.cmp(&y.a)));
        if let Some(e) = best {
            return Some((e.a, "switch wall", e.taken));
        }
    }
    // 9: attack
    attack(c).or_else(|| c.best_damage()).map(|i| (c.act(i), "attack", 0.0))
}

/// Rule 9's value of one attack: damage up to the KO, less the HP and stages it costs us; None for
/// self-KO moves and Focus Punch.
fn attack_value(c: &Ctx, i: usize) -> Option<f32> {
    let k = c.k;
    let o = &k.opts[i];
    let d = o.mv.data();
    if d.selfdestruct != SelfDestruct::No || matches!(d.id, "focuspunch" | "finalgambit" | "memento") {
        return None;
    }
    let dmg = o.exp.min(k.foe_hp);
    let mut v = dmg;
    let ratio = {
        let me = Fighter::own(c.b, k.me.slot as usize, o.mega);
        let foe = Fighter::opp(c.b, k.foe.slot as usize);
        foe.max_hp() as f32 / me.max_hp().max(1) as f32
    };
    if d.recoil.1 > 0 {
        v -= RECOIL_COST * dmg * ratio * d.recoil.0 as f32 / d.recoil.1 as f32;
    }
    if d.drain.1 > 0 {
        v += DRAIN_GAIN * dmg * ratio * d.drain.0 as f32 / d.drain.1 as f32;
    }
    let drops = d.self_boost.or(d.self_effect.and_then(|e| e.boosts)).map_or(false, |b| b[0] < 0 || b[2] < 0);
    if drops && o.p_ko < LIKELY {
        v *= DROP_COST;
    }
    if d.has_flag(flag::RECHARGE) || (d.has_flag(flag::CHARGE) && !(d.id == "solarbeam" && c.est.field.sun())) {
        v *= 0.5;
    }
    Some(v)
}

/// Rule 9: the best attack by `attack_value` (chip first); a non-contact one within 10% goes first
/// (contact last).
fn attack(c: &Ctx) -> Option<usize> {
    let k = c.k;
    let vals: Vec<(usize, f32)> = (0..k.opts.len()).filter(|&i| c.allowed(i) && !k.opts[i].status).filter_map(|i| attack_value(c, i).map(|v| (i, v))).collect();
    let cmp = |x: &&(usize, f32), y: &&(usize, f32)| x.1.partial_cmp(&y.1).unwrap_or(std::cmp::Ordering::Equal).then(y.0.cmp(&x.0));
    let &(bi, bv) = vals.iter().max_by(cmp)?;
    if bv <= 0.0 {
        return None;
    }
    if k.opts[bi].contact {
        if let Some(&(ai, _)) = vals.iter().filter(|x| !k.opts[x.0].contact && x.1 >= CONTACT_SHARE * bv).max_by(cmp) {
            return Some(ai);
        }
    }
    Some(bi)
}

/// Rule names, counted by `Fired` (CORE comes first; at most 24 here).
pub const RULES: &[&str] = &["wish", "wish protect", "recover", "status toxic", "status willowisp", "protect stall", "hazard stealthrock", "hazard spikes", "hazard toxicspikes",
    "phaze", "haze", "pain split", "knock off", "switch wall", "attack",];

/// Preview weights: (role, opener bonus, mean matchup).
pub const PREVIEW_WEIGHTS: (f32, f32, f32) = (1.0, 0.1, 3.0);

pub(super) fn role(b: &Battle, i: usize) -> f32 {
    let mut s = 0.0;
    if has(b, i, |m| lists::is(m, class::RECOVERY)) || ability(b, i) == "regenerator" {
        s += 3.0;
    }
    if matches!(item(b, i), "leftovers" | "blacksludge" | "rockyhelmet") {
        s += 1.0;
    }
    if has(b, i, |m| m.data().category == Category::Status && lists::is(m, class::INFLICT)) {
        s += 1.0;
    }
    if has(b, i, |m| lists::is(m, class::HAZARD)) {
        s += 1.0;
    }
    if id_in(b, i, &["roar", "whirlwind", "dragontail", "circlethrow", "haze", "clearsmog"]) {
        s += 1.0;
    }
    if defensive(b, i) {
        s += 1.0;
    }
    s
}

/// Lead with the hazard setter.
pub(super) fn opener(b: &Battle, i: usize) -> bool {
    has(b, i, |m| lists::is(m, class::HAZARD))
}

pub(super) fn lead_ok(_b: &Battle, _i: usize) -> bool {
    true
}

pub(super) fn entry_bonus(b: &Battle, _est: &mut Estimator, _foe: Who, slot: u8) -> f32 {
    if set_has(b, slot, |m| lists::is(m, class::RECOVERY)) || b.sets[slot as usize].ability.id() == "regenerator" {
        0.1
    } else {
        0.0
    }
}

/// Hazards while losing (4), recovery above 55% (Wish above 70%) (1).
pub(super) fn denied(c: &mut Ctx, i: usize) -> bool {
    let o = c.k.opts[i];
    let id = o.mv.data().id;
    if lists::is(o.mv, class::HAZARD) {
        return c.k.losing();
    }
    if lists::is(o.mv, class::RECOVERY) {
        return c.k.hp > if id == "wish" { 0.7 } else { 0.55 };
    }
    false
}
