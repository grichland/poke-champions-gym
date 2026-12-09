//! Every difference between two States, field by field over the whole `State`, by path.
//!
//! Entries past a live count (the queue, the faint queue, attackedBy, volatiles, side and slot conditions,
//! pseudo-weathers, the first unimplemented entries) are never read by the engine and are not compared; the
//! counts are. Volatiles and conditions are matched by id, and the order of their ids is a field of its own.
//! The effect orders (`ab_order`, `item_order`, a side or slot condition's `order`) are compared by rank over
//! all of them together; `State::effect_order` must not be below any live order.

use cg_engine::sim::data::{AbilityId, ItemId, MoveId, SpeciesId};
use cg_engine::sim::state::*;
use std::fmt::Debug;

/// One differing path: the field (indices left out, the key counts are kept by), where it is, and both values
/// (`a` the built State's, `b` the truth's).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diff {
    pub field: &'static str,
    pub at: String,
    pub a: String,
    pub b: String,
}

struct D<'x> {
    out: &'x mut Vec<Diff>,
}

impl D<'_> {
    fn f<T: PartialEq + Debug>(&mut self, field: &'static str, at: &str, a: &T, b: &T) {
        if a != b {
            self.out.push(Diff { field, at: at.to_string(), a: format!("{:?}", a), b: format!("{:?}", b) });
        }
    }
    /// An id compared as `f` does, shown by its name.
    fn n<T: PartialEq + Copy>(&mut self, field: &'static str, at: &str, a: T, b: T, name: fn(T) -> &'static str) {
        if a != b {
            self.out.push(Diff { field, at: at.to_string(), a: name(a).to_string(), b: name(b).to_string() });
        }
    }
}

fn side_name(s: usize) -> &'static str {
    ["p1", "p2"][s]
}

/// Every difference between `a` (built) and `b` (truth).
pub fn all_diffs(a: &State, b: &State) -> Vec<Diff> {
    let mut out = Vec::new();
    let mut d = D { out: &mut out };
    let State {
        active_n,
        team_n,
        sides,
        field,
        turn,
        ended,
        winner,
        mid_turn,
        request,
        queue,
        faint_queue,
        nfaints,
        effect_order: _,
        unimpl,
        no_holder_fx,
        ab_union,
        it_union,
        active_move,
        active_pokemon,
        active_target,
        last_move,
        active_uid,
    } = a;
    d.f("active_n", "", active_n, &b.active_n);
    d.f("team_n", "", team_n, &b.team_n);
    d.f("turn", "", turn, &b.turn);
    d.f("ended", "", ended, &b.ended);
    d.f("winner", "", winner, &b.winner);
    d.f("mid_turn", "", mid_turn, &b.mid_turn);
    d.f("request", "", request, &b.request);
    queue_diffs(&mut d, queue, &b.queue);
    d.f("nfaints", "", nfaints, &b.nfaints);
    let n = (*nfaints).min(b.nfaints) as usize;
    for i in 0..n {
        let FaintEntry { side, slot, source, by_move, future } = &faint_queue[i];
        let y = &b.faint_queue[i];
        let at = format!("faint {}", i);
        d.f("faint_queue.side", &at, side, &y.side);
        d.f("faint_queue.slot", &at, slot, &y.slot);
        d.f("faint_queue.source", &at, source, &y.source);
        d.f("faint_queue.by_move", &at, by_move, &y.by_move);
        d.f("faint_queue.future", &at, future, &y.future);
    }
    {
        let Unimplemented { count, first, nfirst } = unimpl;
        d.f("unimpl.count", "", count, &b.unimpl.count);
        d.f("unimpl.nfirst", "", nfirst, &b.unimpl.nfirst);
        let n = (*nfirst).min(b.unimpl.nfirst) as usize;
        d.f("unimpl.first", "", &&first[..n], &&b.unimpl.first[..n]);
    }
    d.f("no_holder_fx", "", no_holder_fx, &b.no_holder_fx);
    d.f("ab_union", "", ab_union, &b.ab_union);
    d.f("it_union", "", it_union, &b.it_union);
    d.f("active_move", "", active_move, &b.active_move);
    d.f("active_pokemon", "", active_pokemon, &b.active_pokemon);
    d.f("active_target", "", active_target, &b.active_target);
    d.f("last_move", "", last_move, &b.last_move);
    d.f("active_uid", "", active_uid, &b.active_uid);
    field_diffs(&mut d, field, &b.field);
    let tn = (*team_n).min(b.team_n) as usize;
    for s in 0..SIDES {
        side_diffs(&mut d, s, tn, &sides[s], &b.sides[s]);
    }
    order_diffs(&mut d, a, b);
    out
}

fn queue_diffs(d: &mut D, a: &Queue, b: &Queue) {
    d.f("queue.len", "", &a.len, &b.len);
    let n = a.len.min(b.len) as usize;
    for i in 0..n {
        let Action { kind, order, priority, speed, sub_order, side, slot, target, move_index, mv, mega, source_effect, frac, prankster, tloc, orig_target, curse_self } = &a.list[i];
        let y = &b.list[i];
        let at = format!("action {}", i);
        d.f("queue.kind", &at, kind, &y.kind);
        d.f("queue.order", &at, order, &y.order);
        d.f("queue.priority", &at, priority, &y.priority);
        d.f("queue.speed", &at, speed, &y.speed);
        d.f("queue.sub_order", &at, sub_order, &y.sub_order);
        d.f("queue.side", &at, side, &y.side);
        d.f("queue.slot", &at, slot, &y.slot);
        d.f("queue.target", &at, target, &y.target);
        d.f("queue.move_index", &at, move_index, &y.move_index);
        d.f("queue.mv", &at, mv, &y.mv);
        d.f("queue.mega", &at, mega, &y.mega);
        d.f("queue.source_effect", &at, source_effect, &y.source_effect);
        d.f("queue.frac", &at, frac, &y.frac);
        d.f("queue.prankster", &at, prankster, &y.prankster);
        d.f("queue.tloc", &at, tloc, &y.tloc);
        d.f("queue.orig_target", &at, orig_target, &y.orig_target);
        d.f("queue.curse_self", &at, curse_self, &y.curse_self);
    }
}

fn fcond(d: &mut D, key: [&'static str; 3], at: &str, a: &FieldCond, b: &FieldCond) {
    let FieldCond { id, duration, targeted } = a;
    d.f(key[0], at, id, &b.id);
    if *id == b.id {
        d.f(key[1], at, duration, &b.duration);
        d.f(key[2], at, targeted, &b.targeted);
    }
}

fn field_diffs(d: &mut D, a: &Field, b: &Field) {
    let Field { weather, terrain, pseudo, npseudo } = a;
    fcond(d, ["field.weather", "field.weather.duration", "field.weather.targeted"], "", weather, &b.weather);
    fcond(d, ["field.terrain", "field.terrain.duration", "field.terrain.targeted"], "", terrain, &b.terrain);
    let (x, y) = (&pseudo[..*npseudo as usize], &b.pseudo[..b.npseudo as usize]);
    ids_by_key(d, "field.pseudo", "", x.iter().map(|c| c.id).collect(), y.iter().map(|c| c.id).collect());
    for c in x {
        if let Some(o) = y.iter().find(|o| o.id == c.id) {
            let at = c.id.id().to_string();
            fcond(d, ["field.pseudo", "field.pseudo.duration", "field.pseudo.targeted"], &at, c, o);
        }
    }
}

/// Two lists of ids: the ids only one holds (field `key`) and, when both hold the same ids, their order
/// (field `key` + " order"; the key is given with it).
fn ids_by_key<T: PartialEq + Debug + Copy>(d: &mut D, key: &'static str, at: &str, a: Vec<T>, b: Vec<T>) {
    let only_a: Vec<T> = a.iter().filter(|x| !b.contains(x)).copied().collect();
    let only_b: Vec<T> = b.iter().filter(|x| !a.contains(x)).copied().collect();
    if !only_a.is_empty() || !only_b.is_empty() {
        d.out.push(Diff { field: key, at: at.to_string(), a: format!("{:?}", only_a), b: format!("{:?}", only_b) });
        return;
    }
    if a != b {
        let k: &'static str = match key {
            "field.pseudo" => "field.pseudo (order)",
            "side.conds" => "side.conds (order)",
            "pos.slot_conds" => "pos.slot_conds (order)",
            "pos.volatiles" => "pos.volatiles (order)",
            _ => "(order)",
        };
        d.out.push(Diff { field: k, at: at.to_string(), a: format!("{:?}", a), b: format!("{:?}", b) });
    }
}

fn scond(d: &mut D, pre: &str, at: &str, a: &SideCond, b: &SideCond) {
    let SideCond { id: _, layers, duration, order, data, source, turn } = a;
    let key = |k: &'static str, k2: &'static str| if pre == "side" { k } else { k2 };
    // a side condition's order is compared by rank (`order_diffs`); a slot condition's as it is
    if pre != "side" {
        d.f("pos.slot_conds.order", at, order, &b.order);
    }
    d.f(key("side.conds.layers", "pos.slot_conds.layers"), at, layers, &b.layers);
    d.f(key("side.conds.duration", "pos.slot_conds.duration"), at, duration, &b.duration);
    d.f(key("side.conds.data", "pos.slot_conds.data"), at, data, &b.data);
    d.f(key("side.conds.source", "pos.slot_conds.source"), at, source, &b.source);
    d.f(key("side.conds.turn", "pos.slot_conds.turn"), at, turn, &b.turn);
}

fn side_diffs(d: &mut D, s: usize, tn: usize, a: &Side, b: &Side) {
    let Side { mons, active, pos, pokemon_left, total_fainted, fainted_this_turn, fainted_last_turn, conds, nconds, request, mega_spent, revealed, order } = a;
    let at = side_name(s);
    d.f("side.active", at, active, &b.active);
    d.f("side.pokemon_left", at, pokemon_left, &b.pokemon_left);
    d.f("side.total_fainted", at, total_fainted, &b.total_fainted);
    d.f("side.fainted_this_turn", at, fainted_this_turn, &b.fainted_this_turn);
    d.f("side.fainted_last_turn", at, fainted_last_turn, &b.fainted_last_turn);
    d.f("side.request", at, request, &b.request);
    d.f("side.mega_spent", at, mega_spent, &b.mega_spent);
    d.f("side.revealed", at, revealed, &b.revealed);
    d.f("side.order", at, order, &b.order);
    let (x, y) = (&conds[..*nconds as usize], &b.conds[..b.nconds as usize]);
    ids_by_key(d, "side.conds", at, x.iter().map(|c| c.id).collect(), y.iter().map(|c| c.id).collect());
    for c in x {
        if let Some(o) = y.iter().find(|o| o.id == c.id) {
            scond(d, "side", &format!("{} {}", at, c.id.id()), c, o);
        }
    }
    for p in 0..MAX_ACTIVE {
        pos_diffs(d, &format!("{} pos {}", at, ["a", "b"][p]), &pos[p], &b.pos[p]);
    }
    for k in 0..tn {
        mon_diffs(d, &format!("{} slot {}", at, k), &mons[k], &b.mons[k]);
    }
}

fn pos_diffs(d: &mut D, at: &str, a: &Position, b: &Position) {
    let Position { volatiles, nvolatiles, slot_conds, nslot_conds, opp_boosts, mirror_boosts } = a;
    let (x, y) = (&volatiles[..*nvolatiles as usize], &b.volatiles[..b.nvolatiles as usize]);
    ids_by_key(d, "pos.volatiles", at, x.iter().map(|v| v.id).collect(), y.iter().map(|v| v.id).collect());
    for v in x {
        if let Some(o) = y.iter().find(|o| o.id == v.id) {
            let at = format!("{} {}", at, v.id.id());
            let Volatile { id: _, duration, counter, hp, mv, source, data, data2, data3, linked } = v;
            d.f("vol.duration", &at, duration, &o.duration);
            d.f("vol.counter", &at, counter, &o.counter);
            d.f("vol.hp", &at, hp, &o.hp);
            d.f("vol.mv", &at, mv, &o.mv);
            d.f("vol.source", &at, source, &o.source);
            d.f("vol.data", &at, data, &o.data);
            d.f("vol.data2", &at, data2, &o.data2);
            d.f("vol.data3", &at, data3, &o.data3);
            d.f("vol.linked", &at, linked, &o.linked);
        }
    }
    let (x, y) = (&slot_conds[..*nslot_conds as usize], &b.slot_conds[..b.nslot_conds as usize]);
    ids_by_key(d, "pos.slot_conds", at, x.iter().map(|c| c.id).collect(), y.iter().map(|c| c.id).collect());
    for c in x {
        if let Some(o) = y.iter().find(|o| o.id == c.id) {
            scond(d, "pos", &format!("{} {}", at, c.id.id()), c, o);
        }
    }
    d.f("pos.opp_boosts", at, opp_boosts, &b.opp_boosts);
    d.f("pos.mirror_boosts", at, mirror_boosts, &b.mirror_boosts);
}

fn slot_diffs(d: &mut D, keys: [&'static str; 6], at: &str, a: &[MoveSlot; 4], b: &[MoveSlot; 4]) {
    for i in 0..4 {
        let MoveSlot { id, pp, max_pp, disabled, disabled_hidden, used } = &a[i];
        let y = &b[i];
        let at = format!("{} move {}", at, i);
        d.n(keys[0], &at, *id, y.id, MoveId::id);
        d.f(keys[1], &at, pp, &y.pp);
        d.f(keys[2], &at, max_pp, &y.max_pp);
        d.f(keys[3], &at, disabled, &y.disabled);
        d.f(keys[4], &at, disabled_hidden, &y.disabled_hidden);
        d.f(keys[5], &at, used, &y.used);
    }
}

fn mon_diffs(d: &mut D, at: &str, a: &Mon, b: &Mon) {
    let Mon {
        species,
        base_species,
        set_species,
        types,
        ntypes,
        added_type,
        ability,
        base_ability,
        item,
        hp,
        maxhp,
        base_maxhp,
        stats,
        evs,
        nature,
        level,
        status,
        status_time,
        tox_stage,
        moves,
        base_moves,
        transformed,
        nmoves,
        boosts,
        fainted,
        faint_queued,
        is_active,
        is_started,
        last_move,
        last_move_used,
        last_move_used_type,
        move_this_turn,
        active_turns,
        active_move_actions,
        speed,
        weight_hg,
        can_mega,
        switch_flag,
        switch_flag_move,
        force_switch_flag,
        move_this_turn_result,
        move_last_turn_result,
        stats_raised_this_turn,
        stats_lowered_this_turn,
        skip_pursuit,
        attacked,
        nattacked,
        last_damage,
        hurt_this_turn,
        times_attacked,
        newly_switched,
        trapped,
        trap_hidden,
        gender,
        ab_order: _,
        ab_flags,
        ab_data,
        ab_battle,
        illusion,
        being_called_back,
        last_item,
        ate_berry,
        used_item_this_turn,
        item_order: _,
        last_move_tloc,
        ab_count,
    } = a;
    d.n("mon.species", at, *species, b.species, SpeciesId::id);
    d.n("mon.base_species", at, *base_species, b.base_species, SpeciesId::id);
    d.n("mon.set_species", at, *set_species, b.set_species, SpeciesId::id);
    d.f("mon.types", at, &&types[..*ntypes as usize], &&b.types[..b.ntypes as usize]);
    d.f("mon.added_type", at, added_type, &b.added_type);
    d.n("mon.ability", at, *ability, b.ability, AbilityId::id);
    d.n("mon.base_ability", at, *base_ability, b.base_ability, AbilityId::id);
    d.n("mon.item", at, *item, b.item, ItemId::id);
    d.f("mon.hp", at, hp, &b.hp);
    d.f("mon.maxhp", at, maxhp, &b.maxhp);
    d.f("mon.base_maxhp", at, base_maxhp, &b.base_maxhp);
    d.f("mon.stats", at, stats, &b.stats);
    d.f("mon.evs", at, evs, &b.evs);
    d.f("mon.nature", at, nature, &b.nature);
    d.f("mon.level", at, level, &b.level);
    d.f("mon.status", at, status, &b.status);
    d.f("mon.status_time", at, status_time, &b.status_time);
    d.f("mon.tox_stage", at, tox_stage, &b.tox_stage);
    slot_diffs(d, ["mon.moves.id", "mon.moves.pp", "mon.moves.max_pp", "mon.moves.disabled", "mon.moves.disabled_hidden", "mon.moves.used"], at, moves, &b.moves);
    let bk = ["mon.base_moves.id", "mon.base_moves.pp", "mon.base_moves.max_pp", "mon.base_moves.disabled", "mon.base_moves.disabled_hidden", "mon.base_moves.used"];
    slot_diffs(d, bk, at, base_moves, &b.base_moves);
    d.f("mon.transformed", at, transformed, &b.transformed);
    d.f("mon.nmoves", at, nmoves, &b.nmoves);
    d.f("mon.boosts", at, boosts, &b.boosts);
    d.f("mon.fainted", at, fainted, &b.fainted);
    d.f("mon.faint_queued", at, faint_queued, &b.faint_queued);
    d.f("mon.is_active", at, is_active, &b.is_active);
    d.f("mon.is_started", at, is_started, &b.is_started);
    d.f("mon.last_move", at, last_move, &b.last_move);
    d.f("mon.last_move_used", at, last_move_used, &b.last_move_used);
    d.f("mon.last_move_used_type", at, last_move_used_type, &b.last_move_used_type);
    d.f("mon.move_this_turn", at, move_this_turn, &b.move_this_turn);
    d.f("mon.active_turns", at, active_turns, &b.active_turns);
    d.f("mon.active_move_actions", at, active_move_actions, &b.active_move_actions);
    d.f("mon.speed", at, speed, &b.speed);
    d.f("mon.weight_hg", at, weight_hg, &b.weight_hg);
    d.f("mon.can_mega", at, can_mega, &b.can_mega);
    d.f("mon.switch_flag", at, switch_flag, &b.switch_flag);
    d.f("mon.switch_flag_move", at, switch_flag_move, &b.switch_flag_move);
    d.f("mon.force_switch_flag", at, force_switch_flag, &b.force_switch_flag);
    d.f("mon.move_this_turn_result", at, move_this_turn_result, &b.move_this_turn_result);
    d.f("mon.move_last_turn_result", at, move_last_turn_result, &b.move_last_turn_result);
    d.f("mon.stats_raised_this_turn", at, stats_raised_this_turn, &b.stats_raised_this_turn);
    d.f("mon.stats_lowered_this_turn", at, stats_lowered_this_turn, &b.stats_lowered_this_turn);
    d.f("mon.skip_pursuit", at, skip_pursuit, &b.skip_pursuit);
    d.f("mon.nattacked", at, nattacked, &b.nattacked);
    let n = (*nattacked).min(b.nattacked) as usize;
    for i in 0..n {
        let Attack { source, damage, numeric, this_turn, pos } = &attacked[i];
        let y = &b.attacked[i];
        let at = format!("{} attack {}", at, i);
        d.f("mon.attacked.source", &at, source, &y.source);
        d.f("mon.attacked.damage", &at, damage, &y.damage);
        d.f("mon.attacked.numeric", &at, numeric, &y.numeric);
        d.f("mon.attacked.this_turn", &at, this_turn, &y.this_turn);
        d.f("mon.attacked.pos", &at, pos, &y.pos);
    }
    d.f("mon.last_damage", at, last_damage, &b.last_damage);
    d.f("mon.hurt_this_turn", at, hurt_this_turn, &b.hurt_this_turn);
    d.f("mon.times_attacked", at, times_attacked, &b.times_attacked);
    d.f("mon.newly_switched", at, newly_switched, &b.newly_switched);
    d.f("mon.trapped", at, trapped, &b.trapped);
    d.f("mon.trap_hidden", at, trap_hidden, &b.trap_hidden);
    d.f("mon.gender", at, gender, &b.gender);
    d.f("mon.ab_flags", at, ab_flags, &b.ab_flags);
    d.f("mon.ab_data", at, ab_data, &b.ab_data);
    d.f("mon.ab_battle", at, ab_battle, &b.ab_battle);
    d.f("mon.illusion", at, illusion, &b.illusion);
    d.f("mon.being_called_back", at, being_called_back, &b.being_called_back);
    d.n("mon.last_item", at, *last_item, b.last_item, ItemId::id);
    d.f("mon.ate_berry", at, ate_berry, &b.ate_berry);
    d.f("mon.used_item_this_turn", at, used_item_this_turn, &b.used_item_this_turn);
    d.f("mon.last_move_tloc", at, last_move_tloc, &b.last_move_tloc);
    d.f("mon.ab_count", at, ab_count, &b.ab_count);
}

/// The effect orders of a State, each with its place: (field, where, value).
pub(crate) fn orders(s: &State) -> Vec<(&'static str, String, u16)> {
    let mut v = Vec::new();
    for side in 0..SIDES {
        let sd = &s.sides[side];
        for k in 0..s.team_n as usize {
            let at = format!("{} slot {}", side_name(side), k);
            v.push(("mon.ab_order", at.clone(), sd.mons[k].ab_order));
            v.push(("mon.item_order", at, sd.mons[k].item_order));
        }
        for c in sd.conds() {
            v.push(("side.conds.order", format!("{} {}", side_name(side), c.id.id()), c.order));
        }
    }
    v
}

/// Dense ranks of values (equal values share a rank).
fn ranks(v: &[u16]) -> Vec<usize> {
    let mut u: Vec<u16> = v.to_vec();
    u.sort_unstable();
    u.dedup();
    v.iter().map(|x| u.binary_search(x).unwrap()).collect()
}

/// The effect orders compared by rank: where both States hold the same places, each place's rank among all of
/// them; `State::effect_order` not below any live order.
fn order_diffs(d: &mut D, a: &State, b: &State) {
    let (x, y) = (orders(a), orders(b));
    let same = x.len() == y.len() && x.iter().zip(&y).all(|(p, q)| p.0 == q.0 && p.1 == q.1);
    if same {
        let rx = ranks(&x.iter().map(|e| e.2).collect::<Vec<_>>());
        let ry = ranks(&y.iter().map(|e| e.2).collect::<Vec<_>>());
        for i in 0..x.len() {
            if rx[i] != ry[i] {
                d.out.push(Diff { field: x[i].0, at: x[i].1.clone(), a: format!("rank {} ({})", rx[i], x[i].2), b: format!("rank {} ({})", ry[i], y[i].2) });
            }
        }
    }
    let slots = a.sides.iter().flat_map(|sd| sd.pos.iter().flat_map(|p| p.slot_conds().iter().map(|c| c.order)));
    let max = x.iter().map(|e| e.2).chain(slots).max().unwrap_or(0);
    if a.effect_order < max {
        d.out.push(Diff { field: "effect_order", at: String::new(), a: format!("{} below {}", a.effect_order, max), b: format!("{}", b.effect_order) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_states_have_no_diffs_and_dead_entries_are_not_read() {
        let mut a = State { active_n: 2, team_n: 4, ..State::default() };
        let mut b = a;
        assert!(all_diffs(&a, &b).is_empty());
        // a queue entry past the length is dead
        b.queue.list[3].speed = 7;
        assert!(all_diffs(&a, &b).is_empty());
        b.sides[1].mons[2].hp = 9;
        let d = all_diffs(&a, &b);
        assert_eq!(d.len(), 1);
        assert_eq!((d[0].field, d[0].at.as_str()), ("mon.hp", "p2 slot 2"));
        // orders: the same ranks are equal whatever the numbers
        a.sides[0].mons[0].ab_order = 3;
        a.sides[0].mons[1].ab_order = 9;
        a.effect_order = 9;
        let mut c = a;
        c.sides[0].mons[0].ab_order = 30;
        c.sides[0].mons[1].ab_order = 90;
        c.effect_order = 90;
        assert!(all_diffs(&a, &c).is_empty());
        c.sides[0].mons[1].ab_order = 1;
        assert!(all_diffs(&a, &c).iter().any(|x| x.field == "mon.ab_order"));
        // a slot condition's order is compared as it is, not by rank
        let mut w = a;
        w.sides[0].pos[0].slot_conds[0] = SideCond { id: cg_engine::sim::data::conds::WISH, order: 3, ..SideCond::default() };
        w.sides[0].pos[0].nslot_conds = 1;
        let mut w2 = w;
        w2.sides[0].pos[0].slot_conds[0].order = 4;
        assert!(all_diffs(&w, &w2).iter().any(|x| x.field == "pos.slot_conds.order"));
        // the counter below a live order
        let mut e = a;
        e.effect_order = 4;
        assert!(all_diffs(&e, &a).iter().any(|x| x.field == "effect_order"));
    }
}
