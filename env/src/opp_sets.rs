//! The opponent's sets given by the caller (`opp_sets`), turned into the `obs::Truth` the oracle
//! fill reads.
//!
//! Indexed by THEIR TOKEN ROW in the truth order (index 0 = row 3 = their active; then the brought
//! ones seen, then the brought ones not seen, each in preview order, as `obs::row_order_with` with
//! the truth):
//! - `slot` [3] i8: preview slot 0..5 (all three -1: no sets for this game, the plain fill)
//! - `moves` [3, 4] i32: move vocab ids (0 empty), any order; revealed moves keep their slots
//! - `item` [3] i32: item vocab id (1 = no item, 0 = not given)
//! - `ability` [3] i32: ability vocab id (0 = not given)
//! - `nature` [3] u8: the engine's nature index 0..24 (`NATURES` order: adamant, bashful, bold,
//!   brave, calm, careful, docile, gentle, hardy, hasty, impish, jolly, lax, lonely, mild, modest,
//!   naive, naughty, quiet, quirky, rash, relaxed, sassy, serious, timid)
//! - `points` [3, 6] u8: stat points hp atk def spa spd spe, at most 32 each and 66 in all
//!
//! A revealed move is the Pokémon's own: the Battle keeps called moves (the move rows of Metronome,
//! Copycat, Assist-like callers, Magic Bounce, Dancer) out of a Pokémon's moves, Sleep Talk calls
//! the user's own, and Transform's copied moves are the active's, not the Pokémon's. Two
//! exceptions: Illusion (a move shown on a Pokémon that another of their preview Pokémon could have
//! used under its disguise: it can have Illusion and learn the move), and a Pokémon that revealed a
//! calling move (a called move it is locked into, Copycat into Uproar, shows later as its own).
//! Such a move binds nothing when the guess leaves it out, as `obs::reveal` drops a revealed move
//! outside the set: so the true sets give the oracle observation. Any other revealed move missing
//! from the given moves is a contradiction (counted).
//!
//! The rows the Battle shows (row 3 and the seen ones) must name the slot the Battle shows; the
//! others name brought Pokémon not seen yet, by slot, in any order. What the Battle revealed always
//! wins. A value that is not legal or contradicts what was shown falls back
//! (`from_battle::opp_spec`: revealed moves only, the item shown or none, the ability shown or the
//! species' first, Serious, no points); a row whose slot is wrong takes the Battle's slot (or, for
//! an unseen one, the first preview slot not seen and not named) with no guesses. Each fallback
//! counts one.

use crate::from_battle::{items_may_move, opp_spec, OppGuess, Rejected};
use battle::{Battle, Side};
use cg_engine::sim::data::{abilities, AbilityId, ItemId, MoveId, ABILITIES, ITEMS, MOVES};
use cg_engine::sim::MonSpec;
use obs::vocab;

/// The three rows of one game; the fields are those of the module documentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OppSet {
    pub slot: [i8; 3],
    pub moves: [[i32; 4]; 3],
    pub item: [i32; 3],
    pub ability: [i32; 3],
    pub nature: [u8; 3],
    pub points: [[u8; 6]; 3],
}

impl Default for OppSet {
    fn default() -> Self {
        OppSet { slot: [-1; 3], moves: [[0; 4]; 3], item: [0; 3], ability: [0; 3], nature: [0; 3], points: [[0; 6]; 3] }
    }
}

impl OppSet {
    /// No sets for this game (every slot negative).
    pub fn is_none(&self) -> bool {
        self.slot.iter().all(|&s| s < 0)
    }
}

/// `OppSet`s for N games as flat C-order arrays: slot [N,3], moves [N,3,4], item [N,3], ability
/// [N,3], nature [N,3], points [N,3,6]; each laid out as `OppSet`'s field of the same name.
#[derive(Clone, Copy, Debug)]
pub struct OppSets<'a> {
    pub slot: &'a [i8],
    pub moves: &'a [i32],
    pub item: &'a [i32],
    pub ability: &'a [i32],
    pub nature: &'a [u8],
    pub points: &'a [u8],
}

impl OppSets<'_> {
    /// Checks the lengths against `n` games.
    pub fn check(&self, n: usize) -> Result<(), String> {
        let lens = [("slot", self.slot.len(), 3), ("moves", self.moves.len(), 12), ("item", self.item.len(), 3), ("ability", self.ability.len(), 3), ("nature", self.nature.len(), 3), ("points", self.points.len(), 18)];
        for (name, len, per) in lens {
            if len != n * per {
                return Err(format!("opp_sets: {} has {} elements, need {} x {}", name, len, n, per));
            }
        }
        Ok(())
    }

    /// Game `g`'s rows.
    pub fn game(&self, g: usize) -> OppSet {
        let mut o = OppSet::default();
        for i in 0..3 {
            o.slot[i] = self.slot[g * 3 + i];
            o.item[i] = self.item[g * 3 + i];
            o.ability[i] = self.ability[g * 3 + i];
            o.nature[i] = self.nature[g * 3 + i];
            for j in 0..4 {
                o.moves[i][j] = self.moves[g * 12 + i * 4 + j];
            }
            for j in 0..6 {
                o.points[i][j] = self.points[g * 18 + i * 6 + j];
            }
        }
        o
    }
}

/// The opponent's six sets by preview slot (only the brought ones mean anything) and which were
/// brought.
#[derive(Clone, Copy, Debug)]
pub struct OwnedTruth {
    /// the six sets by preview slot
    pub sets: [MonSpec; 6],
    /// which preview slots were brought
    pub brought: [bool; 6],
}

impl OwnedTruth {
    /// The truth as the oracle fill reads it.
    pub fn truth(&self) -> obs::Truth<'_> {
        obs::Truth { sets: &self.sets, brought: self.brought }
    }
}

fn move_of(id: i32) -> Option<MoveId> {
    (id > 0 && (id as usize) < MOVES.len()).then(|| MoveId(id as u16))
}

/// An item vocab id as the item brought: Some(NONE) for 1, None for 0 or an id out of range.
fn item_of(id: i32) -> Option<ItemId> {
    match id {
        1 => Some(ItemId::NONE),
        i if i >= 2 && (i as usize) <= ITEMS.len() => Some(ItemId(i as u16 - 1)),
        _ => None,
    }
}

fn ability_of(id: i32) -> Option<AbilityId> {
    (id > 0 && (id as usize) < ABILITIES.len()).then(|| AbilityId(id as u16))
}

/// The truth from one game's `OppSet` against the Battle `b` of the seat observed, and the
/// fallbacks counted. None when the set is empty (`OppSet::is_none`) or the Battle has no opponent
/// preview yet.
pub fn truth_of(b: &Battle, set: &OppSet) -> (Option<OwnedTruth>, u32) {
    let (t, why) = truth_why(b, set);
    (t, why.len() as u32)
}

/// `truth_of` with each fallback described.
pub fn truth_why(b: &Battle, set: &OppSet) -> (Option<OwnedTruth>, Vec<String>) {
    let mut why: Vec<String> = Vec::new();
    if set.is_none() {
        return (None, why);
    }
    let team = &b.side(Side::Opp).team;
    if team.iter().all(|m| m.species.or(m.preview).is_none()) {
        return (None, why);
    }
    // the rows the Battle shows fix their slots
    let shown: Vec<u8> = obs::row_order(b)[obs::THEIR_FIRST_ROW..].iter().flatten().map(|w| w.slot).collect();
    let mut slots = [None::<u8>; 3];
    // whether row i's guesses are for the Pokémon in it
    let mut use_guess = [true; 3];
    for i in 0..3 {
        if let Some(&s) = shown.get(i) {
            if set.slot[i] != s as i8 {
                why.push(format!("row {}: slot {}, the Battle shows {}", i, set.slot[i], s));
                use_guess[i] = false;
            }
            slots[i] = Some(s);
        }
    }
    for i in shown.len()..3 {
        let s = set.slot[i];
        let ok = (0..6).contains(&s) && !team[s as usize].seen && team[s as usize].species.or(team[s as usize].preview).is_some() && !slots.contains(&Some(s as u8));
        if ok {
            slots[i] = Some(s as u8);
        } else {
            why.push(format!("row {}: slot {} is not a brought one not seen", i, set.slot[i]));
            use_guess[i] = false;
        }
    }
    // a row whose slot was wrong: the first preview slot not seen and not named
    for i in shown.len()..3 {
        if slots[i].is_none() {
            let free = (0..6u8).find(|&s| !team[s as usize].seen && team[s as usize].species.or(team[s as usize].preview).is_some() && !slots.contains(&Some(s)));
            slots[i] = free;
        }
    }
    let mut out = OwnedTruth { sets: [MonSpec::default(); 6], brought: [false; 6] };
    let mut rej: Vec<Rejected> = Vec::new();
    let moved = items_may_move(b);
    for i in 0..3 {
        let Some(s) = slots[i] else { continue };
        let m = &team[s as usize];
        let mut g = OppGuess { slot: s, ..OppGuess::default() };
        if use_guess[i] {
            for &id in &set.moves[i] {
                if id == 0 {
                    continue;
                }
                match move_of(id) {
                    Some(mv) => g.moves.push(mv),
                    None => why.push(format!("row {}: move id {}", i, id)),
                }
            }
            g.item = item_of(set.item[i]);
            if set.item[i] != 0 && g.item.is_none() {
                why.push(format!("row {}: item id {}", i, set.item[i]));
            }
            g.ability = ability_of(set.ability[i]);
            if set.ability[i] != 0 && g.ability.is_none() {
                why.push(format!("row {}: ability id {}", i, set.ability[i]));
            }
            g.nature = Some(set.nature[i]);
            g.points = Some(set.points[i]);
        }
        // a revealed move the guess leaves out that may not be this Pokémon's own (an Illusion
        // user's under its name, or a move it called) binds nothing (as `obs::reveal` drops it);
        // any other is checked by `opp_spec`
        let mut mm = *m;
        if use_guess[i] {
            let caller = m.moves.iter().flatten().any(|mv| CALLERS.contains(&mv.id()));
            for x in mm.moves.iter_mut() {
                if x.map_or(false, |mv| !g.moves.contains(&mv) && (caller || illusion_could_use(b, s, mv))) {
                    *x = None;
                }
            }
        }
        // the item shown may be another's: exchanged, or an Illusion user's under this Pokémon's
        // name
        let item_free = moved || illusion_possible(b, s);
        match opp_spec(&mm, &g, &mut rej, true, item_free) {
            Ok(spec) => {
                out.sets[s as usize] = spec;
                out.brought[s as usize] = true;
            }
            Err(e) => why.push(format!("row {}: {}", i, e)),
        }
    }
    why.extend(rej.into_iter().map(|r| format!("{} {}: {}", r.mon, r.field, r.reason)));
    (Some(out), why)
}

/// Moves that call another move (battle's `calls_moves`).
const CALLERS: [&str; 7] = ["sleeptalk", "copycat", "metronome", "assist", "mefirst", "mirrormove", "naturepower"];

/// Whether another of their preview Pokémon than `slot` can have Illusion and learn `mv`: the move
/// shown on `slot` may be that one's, used under the disguise.
fn illusion_could_use(b: &Battle, slot: u8, mv: MoveId) -> bool {
    illusion_users(b, slot).any(|sp| obs::can_learn(sp, mv))
}

/// Whether another of their preview Pokémon than `slot` can have Illusion.
fn illusion_possible(b: &Battle, slot: u8) -> bool {
    illusion_users(b, slot).next().is_some()
}

fn illusion_users(b: &Battle, slot: u8) -> impl Iterator<Item = cg_engine::sim::data::SpeciesId> + '_ {
    b.side(Side::Opp).team.iter().enumerate().filter(move |(k, _)| *k != slot as usize).filter_map(|(_, o)| o.species.or(o.preview)).filter(|sp| sp.data().abilities.contains(&abilities::ILLUSION))
}

/// The truth of their three brought as `opp_sets` rows, in the truth order of `b`: what the labels
/// give (`opp_true_*`), so that feeding it back gives the oracle observation. `sets` by preview
/// slot, `picks` the three brought.
pub fn true_rows(b: &Battle, sets: &[MonSpec; 6], picks: [u8; 3]) -> OppSet {
    let t = obs::Truth::of(sets, picks);
    let rows = obs::row_order_with(b, Some(&t));
    let mut o = OppSet::default();
    for (i, w) in rows[obs::THEIR_FIRST_ROW..].iter().enumerate() {
        let Some(w) = w else { continue };
        let s = w.slot as usize % 6;
        let spec = &sets[s];
        o.slot[i] = s as i8;
        o.moves[i] = true_moves(&b.side(Side::Opp).team[s].moves, spec);
        o.item[i] = vocab::item(battle::ItemState::Held(spec.item));
        o.ability[i] = vocab::ability(Some(spec.ability));
        o.nature[i] = spec.nature;
        o.points[i] = spec.evs;
    }
    o
}

/// A set's moves as the oracle shows them: revealed set moves in their slots, the other set moves
/// in set order in the empty slots (a revealed move outside the set, a called one, is not the
/// Pokémon's).
pub fn true_moves(revealed: &[Option<MoveId>; 4], spec: &MonSpec) -> [i32; 4] {
    let set = &spec.moves[..(spec.nmoves as usize).min(4)];
    let mut mv = revealed.map(|m| m.filter(|x| set.contains(x)));
    for &m in set {
        if !mv.contains(&Some(m)) {
            if let Some(e) = mv.iter_mut().find(|x| x.is_none()) {
                *e = Some(m);
            }
        }
    }
    mv.map(|m| vocab::mv(m))
}
