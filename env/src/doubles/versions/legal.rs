//! What a build may hold under a named ruleset: moves and items by species, the moves a species can
//! learn in it, how many moves a complete build holds, and every fault of a guessed build against
//! the record and the ruleset (`problems_shown`). Every limit is read from the ruleset; none is a
//! constant here.

use crate::from_battle::abilities_of;
use crate::ruleset::Ruleset;
use cg_engine::sim::data::*;
use cg_engine::sim::MonSpec;
use ingest::follow::{species_named, MonRecord};
use ingest::reveal::{mega_stone_of, shown_item};
use ingest::write::details_name;
use std::sync::OnceLock;

/// `mv` is a legal move for `sp` in `rs`: in its learnset and the ruleset's.
pub fn move_legal_in(rs: &Ruleset, sp: SpeciesId, mv: MoveId) -> bool {
    if mv.is_none() || mv == moves::STRUGGLE || !obs::can_learn(sp, mv) {
        return false;
    }
    rs.moves.has(mv.0 as usize) && rs.learnsets.get(sp.0 as usize).and_then(|l| l.as_ref()).map_or(true, |l| l.has(mv.0 as usize))
}

/// `it` is an item `sp` may hold in `rs`: what the ruleset's own team check allows
/// (`Ruleset::item_allowed`), so another species' Mega Stone as the ruleset says.
pub fn item_legal_in(rs: &Ruleset, sp: SpeciesId, it: ItemId) -> bool {
    !it.is_none() && rs.item_allowed(sp, it)
}

/// The legal moves of `sp` in `rs`: damaging first, strongest first, then by id.
pub fn learnable(rs: &Ruleset, sp: SpeciesId) -> Vec<MoveId> {
    let mut v: Vec<MoveId> = (1..MOVES.len()).map(|i| MoveId(i as u16)).filter(|&m| move_legal_in(rs, sp, m)).collect();
    v.sort_by_key(|m| (m.data().category == Category::Status, std::cmp::Reverse(m.data().base_power), m.0));
    v
}

/// The most moves a build holds in `rs` (and the engine's four).
pub fn max_moves(rs: &Ruleset) -> usize {
    rs.max_moves.clamp(1, 4)
}

/// The items `sp` must hold one of in `rs` (empty: no such rule).
pub fn required_items(rs: &Ruleset, sp: SpeciesId) -> Vec<ItemId> {
    match rs.required_item.iter().find(|x| x.0 == sp) {
        Some((_, b)) => (1..ITEMS.len()).filter(|&i| b.has(i)).map(|i| ItemId(i as u16)).collect(),
        None => Vec::new(),
    }
}

/// A ruleset with its learnable moves made once per species.
pub struct Legal<'a> {
    /// the ruleset
    pub rs: &'a Ruleset,
    learn: Vec<OnceLock<Vec<MoveId>>>,
}

impl<'a> Legal<'a> {
    /// The ruleset with no learnable moves made yet.
    pub fn new(rs: &'a Ruleset) -> Legal<'a> {
        Legal { rs, learn: (0..SPECIES.len()).map(|_| OnceLock::new()).collect() }
    }

    /// The legal moves of `sp`, as `learnable` orders them, made on first use.
    pub fn learnable(&self, sp: SpeciesId) -> &[MoveId] {
        match self.learn.get(sp.0 as usize) {
            Some(c) => c.get_or_init(|| learnable(self.rs, sp)),
            None => &[],
        }
    }

    /// How many moves a complete build of `sp` holds: the ruleset's most, or fewer when it has
    /// fewer legal moves (shown moves it cannot learn count too).
    pub fn moves_wanted(&self, sp: SpeciesId, shown: &[MoveId]) -> usize {
        let l = self.learnable(sp);
        (l.len() + shown.iter().filter(|r| !l.contains(r)).count()).min(max_moves(self.rs))
    }

    /// Every fault of build `c` for record member `m`: what the record showed that it contradicts
    /// (species, moves, the Mega Stone, the item unless `free`, the base ability, gender), then
    /// what the ruleset refuses (moves not legal, too few or too many, a move twice when the
    /// ruleset forbids it, an item it may not hold or none, an item it must hold, an ability not
    /// its own, stat points beyond the limits). Shown moves and items are the record's word and are
    /// not judged by the ruleset. Empty: none.
    pub fn problems_shown(&self, m: &MonRecord, c: &MonSpec, free: bool) -> Vec<String> {
        let rs = self.rs;
        let mut out = Vec::new();
        let sp = c.species;
        if sp != m.species && species_named(details_name(sp)) != Some(m.species) {
            out.push(format!("{}: not the roster's species", sp.id()));
        }
        let n = c.nmoves as usize;
        if n == 0 || n > max_moves(rs) {
            out.push(format!("{}: {} moves", sp.id(), n));
        }
        let mv = &c.moves[..n.min(4)];
        if let Some(x) = m.shown.moves.iter().find(|x| !mv.contains(x)) {
            out.push(format!("{}: shown move {} not held", sp.id(), x.id()));
        }
        let want = self.moves_wanted(sp, &m.shown.moves);
        if mv.len() < want {
            out.push(format!("{}: {} moves, a complete build has {}", sp.id(), mv.len(), want));
        }
        for (k, x) in mv.iter().enumerate() {
            if mv[..k].contains(x) {
                if !rs.duplicate_moves {
                    out.push(format!("{}: {} twice", sp.id(), x.id()));
                }
            } else if !m.shown.moves.contains(x) && !move_legal_in(rs, sp, *x) {
                out.push(format!("{}: {} is not a legal move of it", sp.id(), x.id()));
            }
        }
        let stone = mega_stone_of(m);
        if stone.map_or(false, |s| s != c.item) {
            out.push(format!("{}: not the stone of the Mega form shown", sp.id()));
        }
        let shown = shown_item(m);
        if stone.is_none() && !free && shown.map_or(false, |i| i != c.item) {
            out.push(format!("{}: not the item shown", sp.id()));
        }
        if c.item.is_none() {
            out.push(format!("{}: no item", sp.id()));
        } else if shown != Some(c.item) && stone != Some(c.item) && !item_legal_in(rs, sp, c.item) {
            out.push(format!("{}: {} is not an item it may hold", sp.id(), c.item.id()));
        }
        let req = required_items(rs, sp);
        if !req.is_empty() && !req.contains(&c.item) {
            out.push(format!("{}: does not hold an item it must hold", sp.id()));
        }
        if m.shown.ability.map_or(false, |a| a != c.ability) {
            out.push(format!("{}: not the base ability shown", sp.id()));
        }
        if c.ability.0 == 0 || !(sp.data().abilities.contains(&c.ability) || abilities_of(sp, Some(c.item)).contains(&c.ability)) {
            out.push(format!("{}: ability {} is not its own", sp.id(), c.ability.id()));
        }
        if m.shown.gender.map_or(false, |g| g != c.gender) {
            out.push(format!("{}: not the gender shown", sp.id()));
        }
        if !points_ok(rs, &c.evs) {
            out.push(format!("{}: points {:?} beyond the limits", sp.id(), c.evs));
        }
        out
    }
}

/// Stat points within the ruleset's limits, per stat and in all.
pub fn points_ok(rs: &Ruleset, evs: &[u8; 6]) -> bool {
    let per = rs.stat_per_stat.map_or(true, |l| evs.iter().all(|&p| p as f64 <= l));
    let total = rs.stat_total.map_or(true, |l| evs.iter().map(|&p| p as f64).sum::<f64>() <= l);
    per && total
}
