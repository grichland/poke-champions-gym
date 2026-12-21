//! The `pilot_substitute` playbook: its rules, checked in order (numbers in the comments are the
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

/// The Sub's HP as a share of our max HP (assumed intact: the Battle does not track it).
const SUB_HP: f32 = 0.25;
/// Rule 1: their break chance on a full Sub must stay under this.
const BREAK_MAX: f32 = 0.5;

/// 5: Infiltrator, or a revealed sound move or multi-hit attack that breaks it.
fn breaker(c: &Ctx) -> bool {
    foe_ability(c) == Some("infiltrator") || c.k.foes.iter().any(|f| f.revealed && (f.mv.data().has_flag(flag::SOUND) || (f.mv.data().multihit.1 > 1 && f.exp >= SUB_HP)))
}

/// Chance their best likely hit breaks a full Sub this turn (rolls, crits, hit counts).
fn p_break(c: &mut Ctx) -> f32 {
    let k = c.k;
    (0..k.foes.len()).map(|j| ko_chance(c.b, c.est, k.foe, false, k.foes[j].mv, k.me, 1.0, Some(SUB_HP))).fold(0.0, f32::max)
}

/// They are likely to use a status or setup move or switch: their last move was a status move, we
/// predict a switch, or they have revealed a status move that would work on us now. A Pokémon that
/// just came in is not passive by that alone.
fn passive(c: &Ctx) -> bool {
    if matches!(c.k.pred, Pred::Switch(_)) || matches!(foe_last(c.b), Some(Some((_, true)))) {
        return true;
    }
    let our = c.b.mon(c.k.me).status;
    let boosts = c.b.side(Side::Opp).active.boosts;
    c.k.foe_status.iter().any(|&m| {
        let d = m.data();
        (lists::is(m, class::INFLICT) && (d.status != Status::None || d.volatile_status == conds::YAWN || d.volatile_status == conds::LEECHSEED) && our == Status::None)
            || (is_setup(m) && boosts[..5].iter().all(|&x| x < 2))
    })
}

/// The Sub has a use: a setup or status move to use behind it, revealed status of theirs to block,
/// or Protect with Leftovers.
fn purpose(c: &Ctx) -> bool {
    let k = c.k;
    k.opts.iter().any(|o| o.dead.is_none() && o.status && (is_setup(o.mv) || (lists::is(o.mv, class::INFLICT) && o.mv.data().status != Status::None)))
        || !k.foe_status.is_empty()
        || (own_item(c) == Some("leftovers") && k.opts.iter().any(|o| is_protect(o.mv)))
}

/// 1: no Sub up, HP above 25%, a use for it, and their best expected hit under the Sub's 25% (and
/// unlikely to break it), or we are faster and they are passive.
fn sub_cond(c: &mut Ctx) -> bool {
    let k = c.k;
    if has_vol(c.b, Side::Own, conds::SUBSTITUTE).is_some() || k.hp <= 0.25 || !purpose(c) {
        return false;
    }
    let cheap = k.t < SUB_HP && p_break(c) < BREAK_MAX;
    cheap || (k.first >= 1.0 && passive(c))
}

pub(super) fn substitute(c: &mut Ctx) -> Pick {
    let k = c.k;
    let b = c.b;
    if has_vol(b, Side::Own, conds::SUBSTITUTE).is_none() {
        let Some(i) = c.find(&["substitute"]) else { return None };
        if !sub_cond(c) {
            return None;
        }
        // 5
        if breaker(c) {
            return c.best_ko().or_else(|| c.best_damage()).map(|i| (c.act(i), "no sub vs breaker", 0.0));
        }
        // 3: just broken: no re-Sub unless Leftovers keeps us above 25% and they are passive
        let last = b.side(Side::Own).last;
        let just_broken = last.act == Act::Move && last.mv == Some(moves::SUBSTITUTE);
        let lefties = own_item(c) == Some("leftovers") && k.hp - SUB_HP + 1.0 / 16.0 > 0.25 && passive(c);
        if just_broken && !lefties {
            return c.best_ko().or_else(|| c.best_damage()).map(|i| (c.act(i), "no re-sub", 0.0));
        }
        return Some((c.act(i), "sub up", k.t));
    }
    // 3: about to break: attack
    if k.t >= SUB_HP {
        if let Some(i) = c.best_ko().or_else(|| c.best_damage()) {
            return Some((c.act(i), "sub breaking", k.t));
        }
    }
    // 2: status through it
    if foe_status(c) == Status::None {
        if let Some(i) = c.find_by(|o| o.status && lists::is(o.mv, class::INFLICT) && o.mv.data().status != Status::None) {
            return Some((c.act(i), "sub status", 0.0));
        }
    }
    // 4: Sub plus Protect with Leftovers or poison
    let chip = matches!(foe_status(c), Status::Psn | Status::Tox | Status::Brn) || own_item(c) == Some("leftovers");
    if chip && streak(c) == 0 && b.side(Side::Own).last.mv.map_or(false, |m| !is_protect(m)) {
        if let Some(i) = protect(c) {
            return Some((c.act(i), "sub protect", 0.0));
        }
    }
    // 2: set up behind it
    if let Some(i) = c.find_by(|o| o.status && is_setup(o.mv)) {
        return Some((c.act(i), "sub setup", k.t));
    }
    c.best_ko().or_else(|| c.best_damage()).map(|i| (c.act(i), "sub attack", 0.0))
}

/// Rule names, counted by `Fired` (CORE comes first; at most 24 here).
pub const RULES: &[&str] = &["sub up", "sub breaking", "sub status", "sub protect", "sub setup", "sub attack", "no sub vs breaker", "no re-sub"];

/// Preview weights: (role, opener bonus, mean matchup). The role score carries the matchup (see
/// `role`).
pub const PREVIEW_WEIGHTS: (f32, f32, f32) = (6.0, 0.0, 0.0);

/// Weight of the defensive term in the preview score.
const DEF_W: f32 = 1.5;
/// Weight of the Substitute role score: a tie-breaker only.
const TIE_W: f32 = 0.05;

/// Our member against their six at preview: our best expected hit on each minus `DEF_W` times their
/// best placeholder hit on us, each capped at 1, Mega form when it holds its stone.
fn matchup_score(b: &Battle, i: usize) -> f32 {
    let field = FieldView::default();
    let me = Fighter::own(b, i, true);
    let moves = b.sets[i].moves;
    their_six(b)
        .into_iter()
        .map(|sp| {
            let foe = Fighter::species(sp, Side::Opp);
            let ours = players::max_damage::best_attack(&field, &me, &moves, &foe, None).min(1.0);
            let theirs = crate::lookahead::placeholder_moves(sp, &[], true).iter().map(|&mv| players::estimate::estimate(&field, &foe, mv, &me, None).expected()).fold(0.0, f32::max).min(1.0);
            ours - DEF_W * theirs
        })
        .sum()
}

/// Preview score: the matchup first; the Substitute role (Substitute +3, setup +2, Leftovers +1,
/// faster than half their six +1, no Infiltrator on their side +1) breaks near ties.
pub(super) fn role(b: &Battle, i: usize) -> f32 {
    matchup_score(b, i) + TIE_W * sub_role(b, i) / 8.0
}

fn sub_role(b: &Battle, i: usize) -> f32 {
    let mut s = 0.0;
    if id_in(b, i, &["substitute"]) {
        s += 3.0;
    }
    if has(b, i, is_setup) {
        s += 2.0;
    }
    if item(b, i) == "leftovers" {
        s += 1.0;
    }
    let six = their_six(b);
    let ours = b.sets[i].stats[5];
    let faster = six.iter().filter(|sp| neutral_stats(**sp)[5] < ours).count();
    if !six.is_empty() && faster * 2 >= six.len() {
        s += 1.0;
    }
    let infil = six.iter().any(|sp| sp.data().abilities.iter().any(|a| a.0 != 0 && a.id() == "infiltrator"));
    if !infil {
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

pub(super) fn entry_bonus(b: &Battle, est: &mut Estimator, foe: Who, slot: u8) -> f32 {
    if set_has(b, slot, |m| m == moves::SUBSTITUTE) && their_ko(b, est, foe, Who { side: Side::Own, slot }) < POSSIBLE {
        0.3
    } else {
        0.0
    }
}

/// Setup in the open when unsafe; Substitute outside rule 1's conditions or against a breaker (1,
/// 5).
pub(super) fn denied(c: &mut Ctx, i: usize) -> bool {
    let o = c.k.opts[i];
    if o.status && is_setup(o.mv) {
        if has_vol(c.b, Side::Own, conds::SUBSTITUTE).is_some() {
            return false;
        }
        return setup_denied(c, i);
    }
    o.mv.data().id == "substitute" && (!sub_cond(c) || breaker(c))
}
