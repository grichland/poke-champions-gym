//! The `pilot_status` playbook: its rules, checked in order (numbers in the comments are the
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


pub(super) fn status(c: &mut Ctx) -> Pick {
    let k = c.k;
    let b = c.b;
    // 3: Pain Split or recovery at half HP or less against a healthier foe
    if k.hp <= 0.5 && k.foe_hp > k.hp && !k.ko_first() {
        if let Some(i) = c.find(&["painsplit"]) {
            return Some((c.act(i), "recover", k.hp));
        }
        if let Some(i) = recovery(c) {
            if heal_of(c, k.opts[i].mv) > k.t {
                return Some((c.act(i), "recover", k.hp));
            }
        }
    }
    // 1: the right status for the target (C3 has dropped what cannot work)
    // no status on a foe our attacks are about to finish
    let finish = k.foe_hp <= 0.4 || c.best_ko().is_some() || k.best_exp() >= 0.6 * k.foe_hp;
    // (an Orb holder statuses itself at the end of the turn)
    if foe_status(c) == Status::None && !matches!(foe_item(c), Some("lumberry" | "toxicorb" | "flameorb")) && !finish {
        let asleep = b.sides[1].team.iter().any(|m| m.status == Status::Slp && !m.fainted);
        let threat = k.t >= 0.3 || foe_setup_threat(c);
        let nuzzle_ok = para_lands(c);
        let infl = |o: &super::look::Opt| (o.status && lists::is(o.mv, class::INFLICT)) || (o.mv.data().id == "nuzzle" && nuzzle_ok);
        if threat && !asleep {
            if let Some(i) = c.find_by(|o| infl(o) && SLEEP[..3].contains(&o.mv.data().id)) {
                return Some((c.act(i), "status sleep", k.t));
            }
        }
        if foe_physical(c) {
            if let Some(i) = c.find(&["willowisp"]) {
                return Some((c.act(i), "status burn", 0.0));
            }
        }
        if k.first < 0.5 || foe_setup_threat(c) {
            if let Some(i) = c.find_by(|o| PARALYSIS.contains(&o.mv.data().id) && infl(o)) {
                return Some((c.act(i), "status paralysis", 0.0));
            }
        }
        let wall = k.t < 0.3 || k.foe_status.iter().any(|&m| lists::is(m, class::RECOVERY));
        if wall {
            if let Some(i) = c.find(&["toxic", "poisonpowder", "toxicthread"]) {
                return Some((c.act(i), "status poison", 0.0));
            }
        }
        if left(b, Side::Opp) >= 2 && !asleep {
            if let Some(i) = c.find(&["yawn"]) {
                return Some((c.act(i), "status yawn", 0.0));
            }
        }
    }
    // 2: already statused and not threatening: find a new target
    if foe_status(c) != Status::None && k.t < 0.35 && k.t_ko < POSSIBLE && ok_pivot(c) {
        if let Some(i) = c.find(&["voltswitch", "uturn", "flipturn"]) {
            return Some((c.act(i), "spread pivot", 0.0));
        }
    }
    // 5: Toxic Spikes on the first safe turn
    if !k.losing() {
        if let Some(i) = c.find(&["toxicspikes"]) {
            return Some((c.act(i), "toxic spikes", 0.0));
        }
    }
    // losing with nothing to inflict: hard switch to a clearly better matchup
    if k.m < LOSING && b.track.sides[0].switch_run < 2 {
        if let Some(e) = super::pivot::better_entry(c) {
            return Some((e.a, "switch losing", e.m));
        }
    }
    // 4: chip (Hex and Infernal Parade count double into a status)
    c.best_damage().map(|i| (c.act(i), "chip", 0.0))
}

/// Rule names, counted by `Fired` (CORE comes first; at most 24 here).
pub const RULES: &[&str] = &["status burn", "status paralysis", "status poison", "status yawn", "status sleep", "spread pivot", "recover", "toxic spikes", "chip", "switch losing"];

/// Paralysis can land on their active: not Electric, not Limber, no Safeguard or Misty Terrain, no
/// Substitute.
fn para_lands(c: &Ctx) -> bool {
    let f = Fighter::opp(c.b, c.k.foe.slot as usize);
    let field = &c.est.field;
    let grounded = players::view::grounded(&f, field);
    !(f.has_type(Type::Electric) || f.ab() == "limber" || f.status != Status::None || field.screens[1][4] || (grounded && field.terrain_is("mistyterrain")) || has_vol(c.b, Side::Opp, conds::SUBSTITUTE).is_some())
}

/// Preview weights: (role, opener bonus, mean matchup).
pub const PREVIEW_WEIGHTS: (f32, f32, f32) = (1.0, 0.0, 3.0);

const STATUS_MOVES: [&str; 7] = ["willowisp", "thunderwave", "toxic", "glare", "nuzzle", "yawn", "spore"];

pub(super) fn role(b: &Battle, i: usize) -> f32 {
    let mut s = 0.0;
    let n = b.sets[i].moves.iter().flatten().filter(|m| STATUS_MOVES.contains(&m.data().id)).count().min(2);
    s += 3.0 * n as f32;
    if id_in(b, i, &["toxicspikes"]) || ability(b, i) == "toxicdebris" {
        s += 2.0;
    }
    if has(b, i, |m| lists::is(m, class::RECOVERY)) || id_in(b, i, &["painsplit", "strengthsap"]) {
        s += 1.0;
    }
    if ability(b, i) == "regenerator" {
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

pub(super) fn entry_bonus(b: &Battle, _est: &mut Estimator, foe: Who, slot: u8) -> f32 {
    if b.mon(foe).status == Status::None && set_has(b, slot, |m| lists::is(m, class::INFLICT)) {
        0.3
    } else {
        0.0
    }
}

pub(super) fn denied(_c: &mut Ctx, _i: usize) -> bool {
    false
}
