//! The `pilot_sweeper` playbook: its rules, checked in order (numbers in the comments are the
//! playbook's rule numbers), its rule names (`RULES`) and its hooks for team preview and the common
//! core. Its setup checks are shared with `pilot_screens` and the fallback filter.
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


/// Their best KO chance on us this turn after we use setup option `i` (the boost counts if we act
/// first).
pub(super) fn ko_after_setup(c: &mut Ctx, i: usize) -> f32 {
    let k = c.k;
    let o = k.opts[i];
    let cur = c.b.side(Side::Own).active.boosts;
    let add = boosts_of(o.mv, &cur);
    let first = k.we_first(o.prio) >= 0.5;
    let belly = o.mv.data().id == "bellydrum";
    let mut worst = 0.0f32;
    for j in 0..k.foes.len() {
        let f = k.foes[j];
        let (mult, hp) = if before(o.prio, f.prio, k.first) >= 0.5 && first {
            let s = if f.physical { 1 } else { 3 };
            (1.0 / stage_ratio(cur[s], add[s]), if belly { Some((k.hp - 0.5).max(0.0)) } else { None })
        } else {
            (1.0, None)
        };
        worst = worst.max(ko_chance(c.b, c.est, k.foe, false, f.mv, k.me, mult, hp));
    }
    worst
}

/// Their best expected hit on us this turn while we use setup option `i` (the defence boost counted
/// when we act first).
pub(super) fn taken_on_setup(c: &Ctx, i: usize) -> f32 {
    let k = c.k;
    let o = k.opts[i];
    let cur = c.b.side(Side::Own).active.boosts;
    let add = boosts_of(o.mv, &cur);
    let first = k.we_first(o.prio) >= 0.5;
    k.foes
        .iter()
        .map(|f| {
            let s = if f.physical { 1 } else { 3 };
            f.exp * if first { 1.0 / stage_ratio(cur[s], add[s]) } else { 1.0 }
        })
        .fold(0.0, f32::max)
}

/// Their best KO chance on us next turn, before our boosted attack, after taking their best hit
/// this turn (setup option `i`; the defence boost and Multiscale counted). 0 when we move first
/// next turn.
pub(super) fn ko_next_turn(c: &mut Ctx, i: usize) -> f32 {
    let k = c.k;
    let b = c.b;
    let o = k.opts[i];
    let cur = b.side(Side::Own).active.boosts;
    let add = boosts_of(o.mv, &cur);
    let field = c.est.field;
    let me = c.est.fighter(b, k.me, false);
    let ours = speed(&me, &field) as f32 * stage_ratio(cur[4], add[4]);
    let theirs = k.their_speed as f32;
    let we_faster = if field.trick_room { ours < theirs } else { ours > theirs };
    let first_next = if ours == theirs { 0.5 } else if we_faster { 1.0 } else { 0.0 };
    // our attack next turn: the highest priority among our damaging moves
    let our_prio = k.opts.iter().filter(|o| !o.status && o.dead.is_none()).map(|o| o.prio).max().unwrap_or(0);
    let def_mult = |f: &FoeMove| {
        let s = if f.physical { 1 } else { 3 };
        1.0 / stage_ratio(cur[s], add[s])
    };
    let multiscale = matches!(me.ab(), "multiscale" | "shadowshield") && k.hp >= 0.999;
    let mut hp = k.hp;
    if o.mv.data().id == "bellydrum" {
        hp -= 0.5;
    }
    // this turn's hit: their best expected damage (boost counted when we act first)
    let first_now = k.we_first(o.prio) >= 0.5;
    let taken = k.foes.iter().map(|f| f.exp * if first_now { def_mult(f) } else { 1.0 }).fold(0.0, f32::max);
    let hp_after = hp - taken;
    if hp_after <= 0.0 {
        return 1.0;
    }
    let mut worst = 0.0f32;
    for f in k.foes.clone() {
        let before_us = before(f.prio, our_prio, 1.0 - first_next);
        if before_us <= 0.0 {
            continue;
        }
        // Multiscale was spent on this turn's hit: their damage on the second hit is doubled from
        // what the estimate gives
        let m = def_mult(&f) * if multiscale { 2.0 } else { 1.0 };
        worst = worst.max(before_us * ko_chance(b, c.est, k.foe, false, f.mv, k.me, m, Some(hp_after)));
    }
    worst
}

/// Hits needed to take `hp` (fraction) with `exp` (fraction per hit), at most 6.
fn hits(exp: f32, hp: f32) -> f32 {
    if exp <= 0.01 {
        return 6.0;
    }
    (hp / exp).ceil().clamp(1.0, 6.0)
}

/// Turns our active needs to KO what they have left, with `extra` stages on our attacking stats:
/// each seen one by our best expected hit, each unseen one counted like their active.
pub(super) fn sweep_turns(c: &mut Ctx, extra: &[i8; 7]) -> f32 {
    let k = c.k;
    let b = c.b;
    let cur = b.side(Side::Own).active.boosts;
    let seen = their_seen(b, k.foe);
    let mut total = 0.0;
    let mut active = 0.0;
    for (n, &w) in seen.iter().enumerate() {
        let hp = (b.mon(w).hp / 100.0).clamp(0.01, 1.0);
        let mut best = 0.0f32;
        for o in k.opts.iter().filter(|o| !o.status && o.dead.is_none()) {
            let s = if o.mv.data().category == Category::Physical { 0 } else { 2 };
            let e = if n == 0 { o.exp } else { super::look::expected(b, c.est, k.me, o.mega, o.mv, w) };
            best = best.max(e * stage_ratio(cur[s], extra[s]));
        }
        let h = hits(best, hp);
        if n == 0 {
            active = h;
        }
        total += h;
    }
    let unseen = (left(b, Side::Opp) - seen.len() as i32).max(0);
    total + unseen as f32 * active.min(3.0)
}

/// Our best KO chance on `def` with `extra` stages added to our attacking stats.
pub(super) fn ko_with(c: &mut Ctx, def: Who, extra: &[i8; 7]) -> f32 {
    let k = c.k;
    let cur = c.b.side(Side::Own).active.boosts;
    let mut best = 0.0f32;
    for o in k.opts.iter().filter(|o| !o.status && o.dead.is_none()) {
        let s = if o.mv.data().category == Category::Physical { 0 } else { 2 };
        let m = stage_ratio(cur[s], extra[s]);
        best = best.max(ko_chance(c.b, c.est, k.me, o.mega, o.mv, def, m, None));
    }
    best
}

/// The opposing Pokémon left that we have seen, the active one first.
pub(super) fn their_seen(b: &Battle, foe: Who) -> Vec<Who> {
    let mut v = vec![foe];
    for j in 0..6u8 {
        let m = &b.sides[1].team[j as usize];
        if j != foe.slot && m.seen && !m.fainted {
            v.push(Who { side: Side::Opp, slot: j });
        }
    }
    v
}

/// A Pokémon they have shown that outspeeds us after `spe` more stages, or has a revealed priority
/// attack that may KO us.
pub(super) fn revenge_killer(c: &mut Ctx, spe: i8) -> Option<(Who, bool)> {
    let b = c.b;
    let k = c.k;
    let field = c.est.field;
    let me = c.est.fighter(b, k.me, false);
    let cur = b.side(Side::Own).active.boosts[4];
    let ours = (speed(&me, &field) as f32 * stage_ratio(cur, spe)) as u32;
    for w in their_seen(b, k.foe).into_iter().skip(1) {
        let f = Fighter::opp(b, w.slot as usize);
        let faster = if field.trick_room { speed(&f, &field) < ours } else { speed(&f, &field) > ours };
        let prio = b.mon(w).moves.iter().flatten().any(|&mv| mv.data().category != Category::Status && priority(&f, mv, &field) > 0 && ko_chance(b, c.est, w, false, mv, k.me, 1.0, None) >= POSSIBLE);
        if faster || prio {
            return Some((w, faster));
        }
    }
    None
}

/// The most of our max HP we take (their best expected hit) on a setup turn.
pub const SETUP_TAKEN: f32 = 0.4;

/// Why setup option `i` is unsafe now (rules 1, 2, 5), or their KO chance on us this turn after it.
pub(super) fn setup_check(c: &mut Ctx, i: usize) -> Result<f32, &'static str> {
    let k = c.k;
    let b = c.b;
    let o = k.opts[i];
    let id = o.mv.data().id;
    // never into a revealed phaze, Haze or Unaware without the KO
    let anti = k.foe_status.iter().any(|m| PHAZES.contains(&m.data().id) || HAZES.contains(&m.data().id)) || anti_setup(c);
    if anti {
        return Err("anti");
    }
    // 5: Shell Smash and Belly Drum only from full HP (or with a Sash), never into a priority KO
    if matches!(id, "shellsmash" | "bellydrum") {
        let sash = own_item(c) == Some("focussash");
        if !(k.hp >= 0.999 || (sash && id == "shellsmash")) {
            return Err("hp");
        }
        let after = if id == "shellsmash" { 1.5 } else { 1.0 };
        let hp = if id == "bellydrum" { Some((k.hp - 0.5).max(0.0)) } else { None };
        if k.foes.iter().any(|f| f.prio > 0 && ko_chance(b, c.est, k.foe, false, f.mv, k.me, after, hp) >= POSSIBLE) {
            return Err("priority");
        }
    }
    let t = ko_after_setup(c, i);
    if t >= POSSIBLE {
        return Err("ko now");
    }
    // the boost gets used: they cannot KO us next turn before our boosted attack either
    if ko_next_turn(c, i) >= POSSIBLE {
        return Err("ko next");
    }
    // keep HP for the sweep: the hit we take while boosting stays under `SETUP_TAKEN`
    if taken_on_setup(c, i) > SETUP_TAKEN {
        return Err("hit");
    }
    Ok(t)
}

pub(super) fn sweeper(c: &mut Ctx) -> Pick {
    let k = c.k;
    let b = c.b;
    let cur = b.side(Side::Own).active.boosts;
    let boosted = cur[0] > 0 || cur[2] > 0;
    let setups: Vec<usize> = (0..k.opts.len()).filter(|&i| c.allowed(i) && k.opts[i].status && is_setup(k.opts[i].mv)).collect();
    let mut best_setup: Option<(usize, f32)> = None;
    for &i in &setups {
        if let Ok(t) = setup_check(c, i) {
            if best_setup.map_or(true, |(_, x)| t < x) {
                best_setup = Some((i, t));
            }
        }
    }
    if let Some((i, t)) = best_setup {
        let add = boosts_of(k.opts[i].mv, &cur);
        // the boost must pay for its turn: fewer turns to KO what they have left
        let pays = 1.0 + sweep_turns(c, &add) < sweep_turns(c, &[0; 7]);
        if !boosted && pays {
            // 1: safe, and the foe is passive or our boosted next turn KOs it
            if foe_passive(c) || ko_with(c, k.foe, &add) >= LIKELY {
                return Some((c.act(i), "setup", t));
            }
        } else if boosted {
            // 4: a revenge-killer in their back line: Substitute first, or more Speed
            if let Some((_, faster)) = revenge_killer(c, 0) {
                if has_vol(b, Side::Own, conds::SUBSTITUTE).is_none() {
                    if let Some(s) = c.find(&["substitute"]) {
                        return Some((c.act(s), "revenge sub", t));
                    }
                }
                if faster && add[4] > 0 && revenge_killer(c, add[4]).map_or(true, |(_, f)| !f) {
                    return Some((c.act(i), "revenge speed", t));
                }
            }
            // 2: once more only if it turns a non-KO into a KO on what is left, or outspeeds a
            // faster threat
            let seen = their_seen(b, k.foe);
            let all_ko = seen.iter().all(|&w| ko_with(c, w, &[0; 7]) >= LIKELY) && k.first >= 1.0;
            if !all_ko {
                let gains = seen.iter().any(|&w| ko_with(c, w, &[0; 7]) < LIKELY && ko_with(c, w, &add) >= LIKELY);
                let speed_gain = add[4] > 0 && k.first < 1.0 && {
                    let me = c.est.fighter(b, k.me, false);
                    let ours = speed(&me, &c.est.field) as f32 * stage_ratio(cur[4], add[4]);
                    ours > k.their_speed as f32
                };
                if gains || speed_gain {
                    return Some((c.act(i), "setup again", t));
                }
            }
        }
    }
    // 3: boosted: the highest KO chance, ties to what also hits their remaining team best
    if boosted {
        let seen = their_seen(b, k.foe);
        let mut best: Option<(usize, (f32, f32))> = None;
        for i in 0..k.opts.len() {
            if !c.allowed(i) || k.opts[i].status {
                continue;
            }
            let o = k.opts[i];
            let rest: f32 = seen.iter().skip(1).map(|&w| super::look::expected(b, c.est, k.me, o.mega, o.mv, w)).sum();
            let key = (((o.p_ko * 20.0).round() / 20.0), rest + o.exp);
            if best.map_or(true, |(_, x)| key > x) {
                best = Some((i, key));
            }
        }
        if let Some((i, _)) = best {
            return Some((c.act(i), "boosted attack", k.opts[i].p_ko));
        }
    }
    // a setup move we do not use now: attack rather than leave it to the fallback
    if !setups.is_empty() {
        return c.best_ko().or_else(|| c.best_damage()).map(|i| (c.act(i), "setup refused", 0.0));
    }
    // 6: switch to a member that comes in safely and has the better matchup (the sweeper's way in)
    if !boosted {
        if let Some(e) = better_entry(c) {
            return Some((e.a, "matchup switch", e.m));
        }
    }
    // tempo: no hazard or other passive move from the team, attack (a status condition still goes
    // to tower)
    let inflict = (0..k.opts.len()).any(|i| c.allowed(i) && k.opts[i].status && lists::is(k.opts[i].mv, class::INFLICT));
    if !inflict {
        return c.best_damage().map(|i| (c.act(i), "pressure", 0.0));
    }
    None
}

/// Coming in takes under this share of max HP (the predicted hit plus hazards).
pub const ENTRY_TAKEN: f32 = 0.3;

/// The voluntary switch with the best matchup above ours (and above 0) that is not possibly KOed
/// and takes under `ENTRY_TAKEN` coming in.
pub(super) fn better_entry(c: &Ctx) -> Option<Entry> {
    let k = c.k;
    k.entries
        .iter()
        .filter(|e| e.ko < POSSIBLE && e.taken < ENTRY_TAKEN && e.m > 0.0 && e.m > k.m)
        .max_by(|x, y| x.m.partial_cmp(&y.m).unwrap_or(std::cmp::Ordering::Equal).then(y.a.cmp(&x.a)))
        .copied()
}

/// Rule names, counted by `Fired` (CORE comes first; at most 24 here).
pub const RULES: &[&str] = &["setup", "setup again", "revenge sub", "revenge speed", "boosted attack", "setup refused", "matchup switch", "pressure"];

/// Preview weights: (role, opener bonus, mean matchup).
pub const PREVIEW_WEIGHTS: (f32, f32, f32) = (1.0, 0.3, 0.25);

pub(super) fn role(b: &Battle, i: usize) -> f32 {
    if !has(b, i, is_setup) {
        return 0.0;
    }
    let mut s = 3.0;
    if matches!(ability(b, i), "multiscale" | "speedboost" | "moxie" | "unburden" | "magicguard") {
        s += 1.0;
    }
    if matches!(item(b, i), "lifeorb" | "lumberry" | "weaknesspolicy" | "whiteherb") {
        s += 1.0;
    }
    let f = Fighter::own(b, i, false);
    let field = FieldView::default();
    if has(b, i, |m| m.data().category != Category::Status && priority(&f, m, &field) > 0) {
        s += 1.0;
    }
    s
}

/// 6: open with an enabler (screens, hazards, Taunt or a pivot), not the sweeper.
pub(super) fn opener(b: &Battle, i: usize) -> bool {
    !has(b, i, is_setup) && (has(b, i, |m| lists::is(m, class::SCREEN) || lists::is(m, class::HAZARD)) || id_in(b, i, &["taunt"]) || id_in(b, i, &PIVOTS))
}

/// 6: the sweeper does not lead.
pub(super) fn lead_ok(b: &Battle, i: usize) -> bool {
    !has(b, i, is_setup)
}

pub(super) fn entry_bonus(b: &Battle, est: &mut Estimator, foe: Who, slot: u8) -> f32 {
    let x = Who { side: Side::Own, slot };
    if !set_has(b, slot, is_setup) || their_ko(b, est, foe, x) >= POSSIBLE {
        return 0.0;
    }
    // it can set up on the turn it comes in
    let hit = likely_moves(b, foe).into_iter().filter(|m| m.0.data().category != Category::Status).map(|m| super::look::expected(b, est, foe, false, m.0, x)).fold(0.0, f32::max);
    if hit < SETUP_TAKEN {
        0.5
    } else {
        0.0
    }
}

/// Unsafe setup (1, 5); Substitute outside the substitute playbook's conditions (4).
pub(super) fn denied(c: &mut Ctx, i: usize) -> bool {
    let o = c.k.opts[i];
    if o.status && is_setup(o.mv) {
        return setup_denied(c, i) || setup_check(c, i).is_err();
    }
    o.mv.data().id == "substitute" && !sub_ok(c)
}
