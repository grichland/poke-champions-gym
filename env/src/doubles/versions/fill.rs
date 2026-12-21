//! The fill: a complete build for a member when no build of the table passes, or the completion of
//! a table build short of something, from what the record showed, the table's prior and the ruleset
//! only.
//!
//! - Moves: those kept (a table build's) in their order, then the shown ones, the species' moves in
//!   the table by count and every legal move (damaging first, strongest first, then by id), legal
//!   and not held, up to the number a complete build holds; the moves added stand in that order of
//!   preference whatever order the shown ones came in (so a build does not change when a move it
//!   holds is shown).
//! - Item: the one kept, else the stone of a Mega form shown, else the item shown (unless items may
//!   have changed hands), else the first of: the items the species must hold (when the ruleset
//!   names some, only those), the species' items in the table by count, then by category (support:
//!   Leftovers, Sitrus Berry, Rocky Helmet, Focus Sash; otherwise Life Orb, Focus Sash, Sitrus
//!   Berry, Leftovers), then every legal item; each legal for it, no Mega Stone, no Choice item or
//!   Assault Vest unless all four moves deal damage.
//! - Ability: the one kept, else the base ability shown, else the species' in the table by count
//!   that it may have with the item, else its first.
//! - Nature and points: those kept, else the species' most common in the table for the category of
//!   its moves, within the ruleset's limits, else the default by category and base Speed, cut to
//!   those limits.
//! - The first item and ability that pass the reveal test are taken, first among the items the
//!   caller does not count as taken (Item Clause), then among all; if none, the first ones.

use super::legal::{item_legal_in, points_ok, required_items, Legal};
use crate::complete::{default_spread, function, role, Prior, Role};
use crate::from_battle::abilities_of;
use crate::ruleset::Ruleset;
use cg_engine::sim::data::*;
use cg_engine::sim::MonSpec;
use ingest::follow::MonRecord;
use ingest::reveal::{excluded, mega_stone_of, shown_item};

/// What the fill reads besides the member.
pub struct FillCtx<'a> {
    /// the ruleset's legal moves and items
    pub legal: &'a Legal<'a>,
    /// the table's prior
    pub prior: &'a Prior,
    /// items may have changed hands (the item test is off)
    pub free: bool,
}

/// The gender a build of `sp` takes: the one shown, else the species' own when it has one, else
/// `or`.
pub fn gender_of(m: &MonRecord, sp: SpeciesId, or: u8) -> u8 {
    if let Some(g) = m.shown.gender {
        return g;
    }
    match sp.data().gender {
        "M" => 1,
        "F" => 2,
        "N" => 0,
        _ => or,
    }
}

/// The items the fill would give a build of `sp` with `moves`, in its order (see the header), none
/// shown.
pub fn item_order(cx: &FillCtx, sp: SpeciesId, moves: &[MoveId]) -> Vec<ItemId> {
    let rs = cx.legal.rs;
    let req = required_items(rs, sp);
    if !req.is_empty() {
        return req;
    }
    let all_damaging = moves.len() >= 4 && moves.iter().all(|m| function(*m).is_some());
    let generic: &[ItemId] = match role(sp, moves) {
        Role::Support => &[items::LEFTOVERS, items::SITRUSBERRY, items::ROCKYHELMET, items::FOCUSSASH],
        _ => &[items::LIFEORB, items::FOCUSSASH, items::SITRUSBERRY, items::LEFTOVERS],
    };
    let own: &[ItemId] = cx.prior.by.get(sp.0 as usize).map_or(&[], |p| &p.items[..]);
    let rest = (1..ITEMS.len()).map(|i| ItemId(i as u16));
    let mut v: Vec<ItemId> = Vec::new();
    for x in own.iter().chain(generic).copied().chain(rest) {
        let d = x.data();
        if v.contains(&x) || !item_legal_in(rs, sp, x) || !d.mega_stone.is_empty() || ((d.is_choice || x == items::ASSAULTVEST) && !all_damaging) {
            continue;
        }
        v.push(x);
    }
    v
}

/// The moves of a complete build: `keep` first, then the shown ones, the table's and the legal
/// ones.
fn moves_of(cx: &FillCtx, m: &MonRecord, sp: SpeciesId, keep: &[MoveId]) -> Vec<MoveId> {
    let want = cx.legal.moves_wanted(sp, &m.shown.moves);
    let mut v: Vec<MoveId> = Vec::with_capacity(4);
    let mut kept = 0;
    for (k, &x) in keep.iter().chain(&m.shown.moves).enumerate() {
        if v.len() < 4 && !x.is_none() && !v.contains(&x) {
            v.push(x);
            kept += (k < keep.len()) as usize;
        }
    }
    let rs = cx.legal.rs;
    let own: &[MoveId] = cx.prior.by.get(sp.0 as usize).map_or(&[], |p| &p.moves[..]);
    let legal = cx.legal.learnable(sp);
    let pref: Vec<MoveId> = own.iter().copied().filter(|&x| super::legal::move_legal_in(rs, sp, x)).chain(legal.iter().copied()).collect();
    for &x in &pref {
        if v.len() >= want {
            break;
        }
        if !v.contains(&x) {
            v.push(x);
        }
    }
    // the moves added in one order, whatever order the shown ones came in
    v[kept..].sort_by_key(|x| (pref.iter().position(|p| p == x).unwrap_or(usize::MAX), x.0));
    v
}

/// The abilities a build of `sp` holding `item` may take, in the fill's order.
fn ability_order(cx: &FillCtx, m: &MonRecord, sp: SpeciesId, item: ItemId, keep: Option<AbilityId>) -> Vec<AbilityId> {
    if let Some(a) = keep.or(m.shown.ability) {
        return vec![a];
    }
    let mut v: Vec<AbilityId> = Vec::new();
    let may = abilities_of(sp, Some(item));
    let own: &[AbilityId] = cx.prior.by.get(sp.0 as usize).map_or(&[], |p| &p.abilities[..]);
    for &a in keep.iter().chain(own.iter().filter(|a| may.contains(a))).chain(sp.data().abilities.iter()) {
        if a.0 != 0 && !v.contains(&a) {
            v.push(a);
        }
    }
    v
}

/// The fill for member `m` of species `sp`. `keep`: a table build to complete (all it holds kept),
/// or None for a build made from nothing. `taken`: an item that Item Clause counts as taken.
pub fn fill(cx: &FillCtx, m: &MonRecord, sp: SpeciesId, keep: Option<&MonSpec>, taken: &dyn Fn(ItemId) -> bool) -> MonSpec {
    let kept_moves: &[MoveId] = keep.map_or(&[], |k| &k.moves[..(k.nmoves as usize).min(4)]);
    let mv = moves_of(cx, m, sp, kept_moves);
    let mut moves = [MoveId::NONE; 4];
    for (i, x) in mv.iter().enumerate() {
        moves[i] = *x;
    }
    // a kept item stays (a build is completed, never repaired); while items may have changed hands
    // the item shown may be another's: the reveal test does not read it, and neither does the fill
    let fixed = keep.map(|k| k.item).filter(|i| !i.is_none()).or_else(|| mega_stone_of(m)).or_else(|| shown_item(m).filter(|_| !cx.free));
    let items: Vec<ItemId> = match fixed {
        Some(i) => vec![i],
        None => item_order(cx, sp, &mv),
    };
    let r = role(sp, &mv);
    let (nature, evs) = match keep {
        Some(k) if points_ok(cx.legal.rs, &k.evs) => (k.nature, k.evs),
        _ => cx
            .prior
            .by
            .get(sp.0 as usize)
            .and_then(|p| p.spreads.iter().find(|s| s.0 == r && points_ok(cx.legal.rs, &s.2)))
            .map_or_else(|| default_spread(sp, r), |s| (s.1, s.2)),
    };
    let evs = within_limits(cx.legal.rs, evs);
    let keep_ab = keep.map(|k| k.ability).filter(|a| a.0 != 0);
    let spec = |item: ItemId, ability: AbilityId| MonSpec { species: sp, item, ability, moves, nmoves: mv.len() as u8, nature, evs, gender: gender_of(m, sp, keep.map_or(1, |k| k.gender)) };
    for clause in [true, false] {
        for &it in &items {
            if clause && taken(it) {
                continue;
            }
            for ab in ability_order(cx, m, sp, it, keep_ab) {
                let s = spec(it, ab);
                if excluded(m, &s, cx.free).is_none() {
                    return s;
                }
            }
        }
    }
    let it = items.first().copied().unwrap_or(ItemId::NONE);
    let ab = ability_order(cx, m, sp, it, keep_ab).first().copied().unwrap_or(AbilityId::NONE);
    spec(it, ab)
}

/// `evs` brought within the ruleset's point limits: each stat cut to the per-stat limit, then the
/// largest (the first of equals) cut by one until the total fits. Points within the limits are
/// returned as they are.
pub fn within_limits(rs: &Ruleset, mut evs: [u8; 6]) -> [u8; 6] {
    if let Some(l) = rs.stat_per_stat {
        let l = l.clamp(0.0, 255.0).floor() as u8;
        for p in &mut evs {
            *p = (*p).min(l);
        }
    }
    if let Some(l) = rs.stat_total {
        while evs.iter().map(|&p| p as f64).sum::<f64>() > l {
            let k = (0..6).max_by_key(|&k| (evs[k], std::cmp::Reverse(k))).unwrap_or(0);
            if evs[k] == 0 {
                break;
            }
            evs[k] -= 1;
        }
    }
    evs
}

/// The fill's replacement item for a drawn build whose item Item Clause refuses: the first of the
/// fill's order (the item a reveal fixes excepted) that is not taken and with which the build
/// passes the reveal test; None when there is none.
pub fn rehome(cx: &FillCtx, m: &MonRecord, c: &MonSpec, taken: &dyn Fn(ItemId) -> bool) -> Option<ItemId> {
    let mv = &c.moves[..(c.nmoves as usize).min(4)];
    let own = |it: ItemId| c.species.data().abilities.contains(&c.ability) || abilities_of(c.species, Some(it)).contains(&c.ability);
    item_order(cx, c.species, mv).into_iter().find(|&it| it != c.item && !taken(it) && own(it) && excluded(m, &MonSpec { item: it, ..*c }, cx.free).is_none())
}
