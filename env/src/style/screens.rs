//! The `pilot_screens` playbook: its rules, checked in order (numbers in the comments are the
//! playbook's rule numbers), its rule names (`RULES`) and its hooks for team preview and the common
//! core. The sweeper part is `sweeper::sweeper`.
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


pub(super) fn screens(c: &mut Ctx) -> Pick {
    let k = c.k;
    let b = c.b;
    let dur = if own_item(c) == Some("lightclay") { 8 } else { 5 };
    let up = |id: &str| turns_left(b, Side::Own, id, 5).is_some();
    // 5: Taunt or Encore their setup or screens user
    let foe_support = k.foe_status.iter().any(|&m| is_setup(m) || lists::is(m, class::SCREEN) || lists::is(m, class::HAZARD) || lists::is(m, class::RECOVERY));
    if foe_support {
        if let Some(i) = c.find(&["taunt"]) {
            return Some((c.act(i), "taunt", 0.0));
        }
    }
    if matches!(foe_last(b), Some(Some((_, true)))) {
        if let Some(i) = c.find(&["encore"]) {
            return Some((c.act(i), "encore", 0.0));
        }
    }
    // 1: the screen against their best category first, then the other (C3: not while one is up)
    if !k.ko_first() {
        if let Some(i) = screen_pick(c) {
            return Some((c.act(i), "screen", 0.0));
        }
    }
    // 2: both up (or all we have), with three or more turns left: leave for the sweeper
    let screen_moves: Vec<&'static str> = k.opts.iter().filter(|o| lists::is(o.mv, class::SCREEN)).map(|o| o.mv.data().id).collect();
    let any_up = up("reflect") || up("lightscreen") || up("auroraveil");
    let left_turns = ["reflect", "lightscreen", "auroraveil"].iter().filter_map(|id| turns_left(b, Side::Own, id, dur)).max().unwrap_or(0);
    let all_up = !screen_moves.is_empty() && screen_moves.iter().all(|id| up(id) || (*id != "auroraveil" && up("auroraveil")));
    if any_up && all_up && left_turns >= 3 {
        if ok_pivot(c) {
            if let Some(i) = c.find(&["partingshot", "uturn", "voltswitch", "flipturn", "healingwish", "memento"]) {
                return Some((c.act(i), "leave", left_turns as f32));
            }
        }
    }
    // 3: a sweeper follows the sweeper's rules, the screens counted in its safety check
    super::sweeper::sweeper(c)
}

/// Rule names, counted by `Fired` (CORE comes first; at most 24 here).
/// The screen to set now: against their best attacking category first, then the other.
fn screen_pick(c: &mut Ctx) -> Option<usize> {
    let phys = match c.k.best_foe {
        Some(j) => c.k.foes[j].physical,
        None => foe_physical(c),
    };
    let order: [&str; 3] = if phys { ["auroraveil", "reflect", "lightscreen"] } else { ["auroraveil", "lightscreen", "reflect"] };
    order.iter().find_map(|id| c.find(&[*id]))
}

/// Before the common core: a screen still to set goes up first, unless they likely KO us before it
/// does.
pub(super) fn early(c: &mut Ctx) -> Pick {
    let i = screen_pick(c)?;
    if c.k.ko_before(c.k.opts[i].prio) >= LIKELY {
        return None;
    }
    Some((c.act(i), "screen", 1.0))
}

/// Rule names, counted by `Fired` (CORE comes first; at most 24 here).
pub const RULES: &[&str] = &["taunt", "encore", "screen", "leave", "setup", "setup again", "revenge sub", "revenge speed", "boosted attack", "setup refused", "matchup switch", "pressure"];

/// Preview weights: (role, opener bonus, mean matchup).
pub const PREVIEW_WEIGHTS: (f32, f32, f32) = (1.0, 1.0, 0.25);

pub(super) fn role(b: &Battle, i: usize) -> f32 {
    let mut s = 0.0;
    if has(b, i, |m| lists::is(m, class::SCREEN)) {
        s += 3.0;
        if item(b, i) == "lightclay" {
            s += 1.0;
        }
        if ability(b, i) == "prankster" {
            s += 1.0;
        }
    }
    s += super::sweeper::role(b, i);
    if id_in(b, i, &PIVOTS) {
        s += 1.0;
    }
    s
}

/// Lead with the screen setter.
pub(super) fn opener(b: &Battle, i: usize) -> bool {
    has(b, i, |m| lists::is(m, class::SCREEN))
}

/// The screen setter leads.
pub(super) fn lead_ok(b: &Battle, i: usize) -> bool {
    opener(b, i)
}

pub(super) fn entry_bonus(b: &Battle, est: &mut Estimator, foe: Who, slot: u8) -> f32 {
    if set_has(b, slot, is_setup) && screens_on(b) && their_ko(b, est, foe, Who { side: Side::Own, slot }) < POSSIBLE {
        0.5
    } else {
        0.0
    }
}

/// Unsafe setup (3, as sweeper 1, 5).
pub(super) fn denied(c: &mut Ctx, i: usize) -> bool {
    let o = c.k.opts[i];
    o.status && is_setup(o.mv) && setup_denied(c, i)
}
