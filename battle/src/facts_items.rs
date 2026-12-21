//! Item-effect evidence: fact bits recorded when an opposing Pokemon's item would certainly have written
//! its row at some moment, and the row did not come. Each fact rules out candidate builds that hold the
//! item. The bits follow the entry-announcement bits in the `facts` word of each opposing Pokemon.
//!
//! - `F_LEFTOVERS`: an opposing Pokemon stayed on the field from its last action row (or the turn's
//!   start) through the turn's end, its HP was shown below full at every point since then, and no
//!   `Held Item: Leftovers` row came. Leftovers heals in the residual step, and only below full HP
//!   (`heal`, engine `status.rs`). Not recorded for a Pokemon whose HP since its last entry is unknown (a
//!   silent Regenerator heal), that fainted, left or entered in the turn after that point, that is under
//!   Heal Block or Magic Room, that has shown Klutz, or that had an ability change or Transform in its
//!   stay.
//! - `F_LIFE_ORB` / `F_LIFE_ORB_SF`: its damaging move (not a status move, a called move, Struggle or a
//!   future move) took HP from our Pokemon with its first row, and no `Held Item: Life Orb` row came
//!   before the next action row (`AfterMoveSecondarySelf`, engine `moves.rs` and `items.rs`). The `_SF`
//!   bit is recorded instead when the move has secondary effects, because Sheer Force removes them
//!   together with the recoil. Not recorded when the user fainted, a Red Card row came, Magic Room is
//!   up, or the user had an ability change or Transform in its stay.
//! - `F_ROCKY_HELMET`: our contact move (by the move's flag; not with our Long Reach or Magic Guard, not
//!   a called move or Struggle) took HP from it with its first row, and no `Held Item: Rocky Helmet` row
//!   came before the next action row (`DamagingHit`, engine `items.rs`). Not recorded when either
//!   Pokemon fainted in the move, Magic Room is up, or the target had an ability change or Transform in
//!   its stay.
//! - `F_SITRUS`: an opposing Pokemon stayed on the field from one action row (or the turn's start) to
//!   the next action row or the turn's end, its HP is known and shown at 48% or less and above 0 at that
//!   end, and no Sitrus Berry row came. The engine eats the berry at the update after any HP change that
//!   leaves the holder at half or less (`item_update`, engine `items.rs`), and the berry's row comes
//!   before the next action row: after the move's other rows, before a pivot's withdrawal. The 48%
//!   threshold leaves a margin for the rounding of the shown percent. Not recorded for a Pokemon that
//!   left, fainted or entered in that span; with our Unnerve or As One on the field at any point of it
//!   (`onFoeTryEatItem`); under Heal Block, Embargo or Magic Room (the berry's `TryHeal`, an item that
//!   does not act); or after an ability change or Transform in its stay. It is also not recorded for the
//!   rest of a stay in which the Pokemon was at 48% or less (or its HP was not known) while one of those
//!   held, because it is not verified whether the game eats the berry as soon as the block ends.
//! - `F_SASH`: our damaging move (not a called move, Struggle or a future move) took an opposing Pokemon
//!   that was surely at full HP (no HP-lost row of it in the battle so far) to 0 with its first row, it
//!   fainted, and no Focus Sash row came. A holder at full HP survives a move's hit with 1 HP
//!   (`onDamage`), and for a multi-hit move the first hit is the one the sash stops. The rows allowed
//!   before that first HP row are a critical hit, the effectiveness, the hit count, and our own ability
//!   and type rows (Protean, Libero). Not recorded under Magic Room or Embargo, or after an ability
//!   change or Transform in its stay.
//!
//! Every fact is pending until the commit point of the `facts` framework, like the other facts: it is
//! kept only while the battle has had no gap, unread row or anomaly. None is recorded while the opposing
//! item is shown, or from a watch or move during which an Illusion was possible (`facts::quiet`) or
//! ended.

use crate::event::{Event, Mon, Side, StartEnd};
use crate::facts::{quiet, ENTRY};
use crate::state::*;
use cg_engine::sim::data::*;

/// The index of the first item fact bit: the bits below it belong to the entry announcements.
pub const BIT0: usize = 1 + ENTRY.len();
/// Fact bit: no Leftovers recovery at the end of a turn spent below full HP.
pub const F_LEFTOVERS: u32 = 1 << BIT0;
/// Fact bit: no Life Orb recoil after a damaging move without secondary effects.
pub const F_LIFE_ORB: u32 = 1 << (BIT0 + 1);
/// Fact bit: no Life Orb recoil after a damaging move with secondary effects. A Life Orb with Sheer
/// Force remains possible.
pub const F_LIFE_ORB_SF: u32 = 1 << (BIT0 + 2);
/// Fact bit: no Rocky Helmet row after our contact move took HP from it.
pub const F_ROCKY_HELMET: u32 = 1 << (BIT0 + 3);
/// Fact bit: no Sitrus Berry eaten while on the field at half HP or less.
pub const F_SITRUS: u32 = 1 << (BIT0 + 4);
/// Fact bit: no Focus Sash row when our move's first hit took it from full HP to 0.
pub const F_SASH: u32 = 1 << (BIT0 + 5);
/// The names of the item facts, in bit order from `BIT0`.
pub const NAMES: [&str; 6] = ["leftovers", "life_orb", "life_orb_sf", "rocky_helmet", "sitrus_berry", "focus_sash"];
/// The mask of every item fact bit.
pub const MASK: u32 = F_LEFTOVERS | F_LIFE_ORB | F_LIFE_ORB_SF | F_ROCKY_HELMET | F_SITRUS | F_SASH;
/// The HP percent (0..=100) at or below which a Sitrus Berry is surely eaten: half, less a margin for
/// the rounding of the shown percent.
pub const SITRUS_PCT: f32 = 48.0;

/// The end-of-turn (Leftovers) watch of the opposing Pokemon on the field.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Res {
    /// The preview index of the watched Pokemon.
    pub slot: u8,
    /// It has been on the field since an action row or the turn's start.
    pub armed: bool,
    /// The highest HP percent shown since then; `None` while its HP is not known.
    pub max: Option<f32>,
    /// Something in the watch makes the missing row prove nothing: no fact is recorded.
    pub off: bool,
}

/// The Life Orb or Rocky Helmet watch of a move being read, from its `move` row to the next action row.
/// An opposing user is watched for Life Orb, an opposing target of our move for Rocky Helmet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    /// The Pokemon that used the move.
    pub user: Who,
    /// The active Pokemon of the other side.
    pub target: Who,
    /// The move.
    pub mv: MoveId,
    /// Only rows of the hit itself have come since the move row.
    pub clean: bool,
    /// Its first row took HP from the target.
    pub landed: bool,
    /// The item's row came.
    pub shown: bool,
    /// Something in the move makes the missing row prove nothing: no fact is recorded.
    pub off: bool,
}

/// The Sitrus Berry watch of the opposing Pokemon on the field, from an action row (or the turn's start)
/// to the next.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Pinch {
    /// The preview index of the watched Pokemon.
    pub slot: u8,
    /// The berry could not be eaten, or the rows may be another Pokemon's, at some point of the watch:
    /// no fact is recorded.
    pub off: bool,
}

/// The Focus Sash watch of our damaging move into an opposing Pokemon surely at full HP, from its `move`
/// row to the next action row.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct SashHit {
    /// The preview index of the target.
    pub slot: u8,
    /// Only rows of the hit itself, or our own ability and type rows, have come since the move row.
    pub clean: bool,
    /// Its first HP row took the target from full to 0, and nothing about its item was blocked then.
    pub ko: bool,
    /// The Focus Sash's row came.
    pub shown: bool,
    /// Something in the move makes the missing row prove nothing, or the fact is already decided.
    pub off: bool,
}

/// The state of the item-fact watches, kept in the Battle between events.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct ItemFacts {
    /// The open end-of-turn (Leftovers) watch.
    pub res: Option<Res>,
    /// The open Life Orb or Rocky Helmet watch.
    pub hit: Option<Hit>,
    /// Per opposing preview index: its HP is known since its last entry.
    pub hp_known: [bool; 6],
    /// The open Sitrus Berry watch.
    pub pinch: Option<Pinch>,
    /// The open Focus Sash watch.
    pub sash: Option<SashHit>,
    /// Per opposing preview index: an HP-lost row of it came in the battle, so it is not surely at full
    /// HP.
    pub hurt: [bool; 6],
    /// Per opposing preview index: in this stay it was at half HP or less while its berry could not be
    /// eaten (our Unnerve, Heal Block, Embargo, Magic Room). No Sitrus Berry fact is recorded until it
    /// enters again.
    pub stale: [bool; 6],
}

/// Resolves an event's Pokemon to its side and team slot by its species as brought.
fn who_of(b: &Battle, m: &Mon) -> Option<Who> {
    let sp = SpeciesId::from_id(&m.mon)?;
    let team = &b.side(m.side).team;
    (0..6).find(|&i| team[i].species == Some(sp)).map(|i| Who { side: m.side, slot: i as u8 })
}

/// Returns whether nothing can be read about the item of `w`: its item is already shown, it has shown
/// Klutz, it is not the active Pokemon, it had an ability change or Transform in its stay, or Magic Room
/// is up.
fn blocked(b: &Battle, w: Who) -> bool {
    let m = b.mon(w);
    let a = &b.side(w.side).active;
    m.item != ItemState::Unknown
        || m.ability == Some(abilities::KLUTZ)
        || a.slot != Some(w.slot)
        || a.ability_turn.is_some()
        || a.transformed.is_some()
        || b.field.rooms[R_MAGICROOM].is_some()
}

/// Returns whether `w` is on the field with the volatile condition `c`.
fn has_vol(b: &Battle, w: Who, c: Cond) -> bool {
    let a = &b.side(w.side).active;
    a.slot == Some(w.slot) && a.vols.iter().flatten().any(|v| v.cond == c)
}

/// Records the fact `bit` as pending for the opposing Pokemon at `slot`, unless `facts::quiet` holds
/// (the battle's record is incomplete or an Illusion is possible).
fn pend(b: &mut Battle, slot: u8, bit: u32) {
    if !quiet(b) {
        b.facts.pend[slot as usize] |= bit;
    }
}

/// Starts an end-of-turn watch on the opposing Pokemon on the field. `armed` is true when the watch
/// starts at an action row or the turn's start, false when it starts at the Pokemon's entry.
fn watch(b: &Battle, armed: bool) -> Option<Res> {
    let w = b.active(Side::Opp)?;
    let known = b.facts.items.hp_known[w.slot as usize] && !b.mon(w).hp_estimated;
    // Magic Room or Heal Block at any point of the watch may have stopped the recovery, and with an
    // Illusion possible at any point the rows may be another Pokemon's.
    let off = b.field.rooms[R_MAGICROOM].is_some() || has_vol(b, w, conds::HEALBLOCK) || quiet(b);
    Some(Res { slot: w.slot, armed, max: known.then_some(b.mon(w).hp), off })
}

/// Closes the end-of-turn watch when the turn ends and records `F_LEFTOVERS` if it holds.
fn end_turn(b: &mut Battle) {
    let Some(r) = b.facts.items.res.take() else { return };
    let w = Who { side: Side::Opp, slot: r.slot };
    if !r.armed || r.off || b.active(Side::Opp) != Some(w) || b.mon(w).fainted || blocked(b, w) || has_vol(b, w, conds::HEALBLOCK) {
        return;
    }
    if r.max.map_or(false, |x| x < 100.0) {
        pend(b, r.slot, F_LEFTOVERS);
    }
}

/// Closes the move watch at the next action row and records its Life Orb or Rocky Helmet fact if it
/// holds.
fn close(b: &mut Battle) {
    let Some(h) = b.facts.items.hit.take() else { return };
    if !h.landed || h.shown || h.off {
        return;
    }
    let (opp, bit) = if h.user.side == Side::Opp {
        (h.user, if h.mv.data().secondaries.is_empty() || h.mv == moves::ELECTROSHOT { F_LIFE_ORB } else { F_LIFE_ORB_SF })
    } else {
        (h.target, F_ROCKY_HELMET)
    };
    if blocked(b, opp) {
        return;
    }
    pend(b, opp.slot, bit);
}

/// Returns the move watch that a `move` row opens, if any. `called` marks a move called by another move.
fn open(b: &Battle, who: &Mon, mv: &str, called: bool) -> Option<Hit> {
    let user = who_of(b, who)?;
    if called || b.active(user.side) != Some(user) || quiet(b) {
        return None;
    }
    let mv = MoveId::from_id(mv)?;
    let target = b.active(user.side.other())?;
    if mv == moves::STRUGGLE {
        return None;
    }
    let d = mv.data();
    let ok = if user.side == Side::Opp {
        d.category != Category::Status && d.target != Target::Self_ && d.flags & flag::FUTUREMOVE == 0 && !blocked(b, user)
    } else {
        let ab = b.mon(user).ability;
        d.category != Category::Status && d.flags & flag::CONTACT != 0 && ab != Some(abilities::LONGREACH) && ab != Some(abilities::MAGICGUARD) && !blocked(b, target)
    };
    ok.then_some(Hit { user, target, mv, clean: true, landed: false, shown: false, off: false })
}

/// Returns whether our Pokemon on the field stops the opposing side from eating berries (Unnerve, As
/// One).
fn our_unnerve(b: &Battle) -> bool {
    b.active(Side::Own).and_then(|w| b.mon(w).ability).map_or(false, |a| a == abilities::UNNERVE || a == abilities::ASONEGLASTRIER || a == abilities::ASONESPECTRIER)
}

/// Returns whether `w` is under Embargo. The condition is matched by its Showdown id because the
/// generated data of the regulation has no Embargo constant.
fn embargoed(b: &Battle, w: Who) -> bool {
    let a = &b.side(w.side).active;
    a.slot == Some(w.slot) && a.vols.iter().flatten().any(|v| v.cond.0 != 0 && v.cond.id() == "embargo")
}

/// Starts a Sitrus Berry watch on the opposing Pokemon on the field.
fn pinch_watch(b: &Battle) -> Option<Pinch> {
    let w = b.active(Side::Opp)?;
    let off = b.field.rooms[R_MAGICROOM].is_some() || has_vol(b, w, conds::HEALBLOCK) || embargoed(b, w) || our_unnerve(b) || quiet(b);
    Some(Pinch { slot: w.slot, off })
}

/// Closes the Sitrus Berry watch at an action row or the turn's end and records `F_SITRUS` if it holds.
fn pinch_close(b: &mut Battle) {
    let Some(p) = b.facts.items.pinch.take() else { return };
    let w = Who { side: Side::Opp, slot: p.slot };
    let i = p.slot as usize;
    let m = b.mon(w);
    let low = m.hp > 0.0 && m.hp <= SITRUS_PCT;
    let known = b.facts.items.hp_known[i] && !m.hp_estimated;
    if p.off || b.active(Side::Opp) != Some(w) || m.fainted || blocked(b, w) || has_vol(b, w, conds::HEALBLOCK) || embargoed(b, w) || our_unnerve(b) {
        // At half HP or less (or with its HP not known) while the berry could not be eaten: it is not
        // verified whether the game eats it as soon as it can, so nothing more is read in this stay.
        if low || !known {
            b.facts.items.stale[i] = true;
        }
        return;
    }
    if known && low && !b.facts.items.stale[i] {
        pend(b, p.slot, F_SITRUS);
    }
}

/// Returns the Focus Sash watch that our `move` row opens: when the move is damaging and its target is
/// surely at full HP.
fn sash_open(b: &Battle, who: &Mon, mv: &str, called: bool) -> Option<SashHit> {
    let user = who_of(b, who)?;
    if user.side != Side::Own || called || b.active(Side::Own) != Some(user) || quiet(b) {
        return None;
    }
    let mv = MoveId::from_id(mv)?;
    let target = b.active(Side::Opp)?;
    let d = mv.data();
    if mv == moves::STRUGGLE || d.category == Category::Status || d.flags & flag::FUTUREMOVE != 0 || b.facts.items.hurt[target.slot as usize] || blocked(b, target) || embargoed(b, target) {
        return None;
    }
    Some(SashHit { slot: target.slot, clean: true, ko: false, shown: false, off: false })
}

/// Advances the Focus Sash watch by the event `e` and records `F_SASH` when the target faints without a
/// Focus Sash row.
fn sash_event(b: &mut Battle, e: &Event) {
    let Some(mut h) = b.facts.items.sash else { return };
    let t = Who { side: Side::Opp, slot: h.slot };
    match e {
        Event::Move { .. } | Event::Prepare { .. } | Event::Cant { .. } | Event::Turn { .. } | Event::End { .. } | Event::Enter { .. } | Event::Withdraw { .. } => {
            b.facts.items.sash = None;
            return;
        }
        Event::Crit | Event::Result { .. } | Event::Hits { .. } => {}
        Event::Ability { who, .. } | Event::Types { who, .. } if who.side == Side::Own => {}
        Event::Hp { who, dir: crate::event::HpDir::Lost, hp: crate::event::Hp::Opp { before_pct, after_pct } } if h.clean && who_of(b, who) == Some(t) => {
            h.clean = false;
            h.ko = *before_pct >= 100.0 && *after_pct <= 0.0 && !h.off;
        }
        Event::Item { who: Some(m), item, .. } if who_of(b, m) == Some(t) => {
            h.clean = false;
            if ItemId::from_id(item) == Some(items::FOCUSSASH) {
                h.shown = true;
            }
        }
        Event::Faint { who } if who_of(b, who) == Some(t) => {
            if h.ko && !h.shown && !h.off {
                pend(b, h.slot, F_SASH);
            }
            h.off = true;
        }
        Event::AbilityChange { .. } | Event::Transform { .. } => h.off = true,
        Event::VolatileEnd { effect, .. } if effect == "illusion" => h.off = true,
        Event::Field { effect, what: StartEnd::Start } if effect == "magicroom" => h.off = true,
        _ => h.clean = false,
    }
    b.facts.items.sash = Some(h);
}

/// Advances every item watch by the event `e`. The Builder calls it after it has applied `e` to the
/// Battle, and before the `facts` framework commits pending facts at a `turn` event.
pub fn after_event(b: &mut Battle, e: &Event) {
    // The Life Orb and Rocky Helmet watch.
    if let Some(mut h) = b.facts.items.hit {
        match e {
            Event::Move { .. } | Event::Prepare { .. } | Event::Cant { .. } | Event::Turn { .. } | Event::End { .. } | Event::Enter { .. } | Event::Withdraw { .. } => {
                close(b);
            }
            _ => {
                match e {
                    // No effect on the target: an HP row that follows has another source (Leech Seed).
                    Event::Result { how: crate::event::Eff::Immune, .. } if h.clean => {
                        h.off = true;
                        h.clean = false;
                    }
                    Event::Crit | Event::Result { .. } | Event::Hits { .. } => {}
                    Event::Hp { who, dir: crate::event::HpDir::Lost, .. } if h.clean && who_of(b, who) == Some(h.target) => {
                        h.landed = true;
                        h.clean = false;
                    }
                    _ => h.clean = false,
                }
                match e {
                    Event::Item { who, item, .. } => {
                        let holder = if h.user.side == Side::Opp { h.user } else { h.target };
                        let it = ItemId::from_id(item);
                        let named = who.as_ref().and_then(|m| who_of(b, m));
                        if named == Some(holder) && it == Some(if holder == h.user { items::LIFEORB } else { items::ROCKYHELMET }) {
                            h.shown = true;
                        }
                        if it == Some(items::REDCARD) {
                            h.off = true;
                        }
                    }
                    Event::Faint { who } => {
                        let w = who_of(b, who);
                        if w == Some(h.user) || (h.user.side == Side::Own && w == Some(h.target)) {
                            h.off = true;
                        }
                    }
                    Event::AbilityChange { .. } | Event::Transform { .. } => h.off = true,
                    Event::VolatileEnd { effect, .. } if effect == "illusion" => h.off = true,
                    Event::Field { effect, what: StartEnd::Start } if effect == "magicroom" => h.off = true,
                    _ => {}
                }
                b.facts.items.hit = Some(h);
            }
        }
    }
    // The end-of-turn watch.
    match e {
        Event::Turn { .. } => {
            end_turn(b);
            b.facts.items.res = watch(b, true);
        }
        Event::Move { .. } | Event::Prepare { .. } | Event::Cant { .. } => {
            b.facts.items.res = watch(b, true);
        }
        Event::Enter { who, .. } if who.side == Side::Opp => {
            if let Some(w) = who_of(b, who) {
                // The first entry is at full HP; a returning Pokemon may have healed silently
                // (Regenerator).
                b.facts.items.hp_known[w.slot as usize] = b.mon(w).entries <= 1;
                b.facts.items.stale[w.slot as usize] = false;
            }
            b.facts.items.res = watch(b, false);
        }
        _ => {
            if let Some(mut r) = b.facts.items.res {
                let w = Who { side: Side::Opp, slot: r.slot };
                match e {
                    Event::Hp { who, hp: crate::event::Hp::Opp { before_pct, after_pct }, .. } if who_of(b, who) == Some(w) => {
                        let (x, y) = (*before_pct as f32, *after_pct as f32);
                        r.max = Some(r.max.unwrap_or(x).max(x).max(y));
                    }
                    Event::Withdraw { who, .. } | Event::Faint { who } if who_of(b, who) == Some(w) => r.off = true,
                    Event::Item { who: Some(m), item, .. } if who_of(b, m) == Some(w) && ItemId::from_id(item) == Some(items::LEFTOVERS) => r.off = true,
                    Event::Volatile { who, effect, .. } if who_of(b, who) == Some(w) && effect == "healblock" => r.off = true,
                    Event::AbilityChange { .. } | Event::Transform { .. } => r.off = true,
                    Event::VolatileEnd { effect, .. } if effect == "illusion" => r.off = true,
                    Event::Field { effect, .. } if effect == "magicroom" => r.off = true,
                    _ => {}
                }
                b.facts.items.res = Some(r);
            }
        }
    }
    // The Sitrus Berry watch: closed at an action row or the turn's end, then started anew.
    match e {
        Event::Move { .. } | Event::Prepare { .. } | Event::Cant { .. } | Event::Turn { .. } | Event::End { .. } => {
            pinch_close(b);
            b.facts.items.pinch = pinch_watch(b);
        }
        _ => {
            if let Some(mut p) = b.facts.items.pinch {
                let w = Who { side: Side::Opp, slot: p.slot };
                match e {
                    Event::Withdraw { who, .. } | Event::Faint { who } if who_of(b, who) == Some(w) => p.off = true,
                    // Another opposing Pokemon entered (a forced switch); ours entering may have
                    // Unnerve.
                    Event::Enter { who, .. } if who.side == Side::Opp => p.off = true,
                    Event::Enter { .. } => p.off |= our_unnerve(b),
                    Event::Volatile { who, effect, .. } if who_of(b, who) == Some(w) && (effect == "healblock" || effect == "embargo") => p.off = true,
                    Event::AbilityChange { .. } | Event::Transform { .. } => p.off = true,
                    Event::VolatileEnd { effect, .. } if effect == "illusion" => p.off = true,
                    Event::Field { effect, .. } if effect == "magicroom" => p.off = true,
                    _ => {}
                }
                b.facts.items.pinch = Some(p);
            }
        }
    }
    sash_event(b, e);
    // An HP row of an opposing Pokemon makes its HP known; after a loss it is no longer surely at full
    // HP.
    if let Event::Hp { who, dir, .. } = e {
        if let Some(w) = who_of(b, who).filter(|w| w.side == Side::Opp) {
            b.facts.items.hp_known[w.slot as usize] = true;
            if *dir == crate::event::HpDir::Lost {
                b.facts.items.hurt[w.slot as usize] = true;
            }
        }
    }
    // A `move` row opens the new move watches.
    if let Event::Move { who, mv, called_by, .. } = e {
        b.facts.items.hit = open(b, who, mv, called_by.is_some());
        b.facts.items.sash = sash_open(b, who, mv, called_by.is_some());
    }
}
