//! Item-effect evidence (`facts` bits after the entry announcements): an item that writes its row at a
//! moment the engine would certainly have written it, and the row did not come.
//!
//! - `F_LEFTOVERS`: an opposing Pokemon on the field from its last action row (or the turn's start)
//!   through the turn's end, its HP shown below full at every point since then (Leftovers heals in the
//!   residual step only below full: `heal`, engine `status.rs`), and no `Held Item: Leftovers` row. Not
//!   from: a Pokemon whose HP since its last entry is unknown (a silent Regenerator heal), that fainted,
//!   left or entered in the turn after that point, under Heal Block or Magic Room, with Klutz shown, an
//!   ability change or Transform in its stay.
//! - `F_LIFE_ORB` / `F_LIFE_ORB_SF`: its damaging move (not a status move, a called move, Struggle or a
//!   future move) took HP from ours with its first row, and no `Held Item: Life Orb` row came before the
//!   next action row (`AfterMoveSecondarySelf`, engine `moves.rs` and `items.rs`). `_SF` when the move has
//!   secondary effects (Sheer Force removes them and the recoil). Not from: a user that fainted, a Red
//!   Card row, Magic Room, an ability change or Transform in its stay.
//! - `F_ROCKY_HELMET`: our contact move (by the move's flag; not with our Long Reach or Magic Guard, not a
//!   called move or Struggle) took HP from it with its first row, and no `Held Item: Rocky Helmet` row
//!   came before the next action row (`DamagingHit`, engine `items.rs`). Not from: either Pokemon fainting
//!   in the move, Magic Room, an ability change or Transform in its stay.
//! - `F_SITRUS` (0.9.0.dev11): an opposing Pokemon on the field from one action row (or the turn's start)
//!   to the next action row or the turn's end, its HP known and shown at 48% or less and above 0 at that
//!   end, and no Sitrus Berry row: the engine eats it at the update after any HP change that leaves the
//!   holder at half or less (`item_update`, engine `items.rs`; the berry's row comes before the next action
//!   row: after the move's other rows, before a pivot's withdrawal), and 48% leaves a margin for the
//!   percent's rounding. Not from: a Pokemon that left, fainted or entered in that span, our Unnerve or As
//!   One on the field at any point of it (`onFoeTryEatItem`), Heal Block or Embargo on it or Magic Room
//!   (the berry's `TryHeal`, an item that does not act), an ability change or Transform in its stay; nor
//!   for the rest of a stay in which it was at 48% or less (or its HP not known) while one of those held:
//!   whether the game eats the berry as soon as the block ends is not verified.
//! - `F_SASH` (0.9.0.dev11): our damaging move (not a called move, Struggle or a future move) took an
//!   opposing Pokemon that was surely at full HP (no HP lost row of it in the battle so far) to 0 with its
//!   first row, it fainted, and no Focus Sash row came (`onDamage`: the holder at full HP survives a move's
//!   hit with 1 HP; a multi-hit move's first hit is the one it stops). Rows allowed before that first HP row:
//!   a critical hit, the effectiveness, the hit count, and our own ability and type rows (Protean, Libero).
//!   Not from: Magic Room, Embargo, an ability change or Transform in its stay.
//!
//! Every fact is pending until the framework's commit point, like the others (kept only while the battle
//! has had no gap, unread row or anomaly), and none is recorded while
//! the opposing item is shown, or from a watch or move during which an Illusion was possible
//! (`facts::quiet`) or ended.

use crate::event::{Event, Mon, Side, StartEnd};
use crate::facts::{quiet, ENTRY};
use crate::state::*;
use cg_engine::sim::data::*;

/// The first item fact bit.
pub const BIT0: usize = 1 + ENTRY.len();
/// No Leftovers recovery at the end of a turn below full HP.
pub const F_LEFTOVERS: u32 = 1 << BIT0;
/// No Life Orb recoil after a damaging move without secondary effects.
pub const F_LIFE_ORB: u32 = 1 << (BIT0 + 1);
/// No Life Orb recoil after a damaging move with secondary effects (Sheer Force explains it).
pub const F_LIFE_ORB_SF: u32 = 1 << (BIT0 + 2);
/// No Rocky Helmet row after our contact move took HP from it.
pub const F_ROCKY_HELMET: u32 = 1 << (BIT0 + 3);
/// No Sitrus Berry eaten while on the field at half HP or less.
pub const F_SITRUS: u32 = 1 << (BIT0 + 4);
/// No Focus Sash row when our move's first hit took it from full HP to 0.
pub const F_SASH: u32 = 1 << (BIT0 + 5);
/// Item fact names, in bit order.
pub const NAMES: [&str; 6] = ["leftovers", "life_orb", "life_orb_sf", "rocky_helmet", "sitrus_berry", "focus_sash"];
/// Every item fact bit.
pub const MASK: u32 = F_LEFTOVERS | F_LIFE_ORB | F_LIFE_ORB_SF | F_ROCKY_HELMET | F_SITRUS | F_SASH;
/// The HP percent at or below which a Sitrus Berry is surely eaten (half, less the percent's rounding).
pub const SITRUS_PCT: f32 = 48.0;

/// The end-of-turn watch of the opposing Pokemon on the field.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Res {
    pub slot: u8,
    /// on the field since an action row or the turn's start
    pub armed: bool,
    /// highest HP shown since then (None: not known yet)
    pub max: Option<f32>,
    pub off: bool,
}

/// A move being read: from its `move` row to the next action row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub user: Who,
    pub target: Who,
    pub mv: MoveId,
    /// only rows of the hit itself since the move row
    pub clean: bool,
    /// its first row took HP from the target
    pub landed: bool,
    /// the item's row came
    pub shown: bool,
    pub off: bool,
}

/// The Sitrus Berry watch of the opposing Pokemon on the field, from an action row (or the turn's start)
/// to the next.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Pinch {
    pub slot: u8,
    pub off: bool,
}

/// Our damaging move into an opposing Pokemon surely at full HP: from its `move` row to the next action row.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct SashHit {
    pub slot: u8,
    /// only rows of the hit itself (or our own ability and type rows) since the move row
    pub clean: bool,
    /// its first HP row took it from full to 0, nothing about its item blocked then
    pub ko: bool,
    /// the Focus Sash's row came
    pub shown: bool,
    pub off: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct ItemFacts {
    pub res: Option<Res>,
    pub hit: Option<Hit>,
    /// per opposing preview index: its HP is known since its last entry
    pub hp_known: [bool; 6],
    pub pinch: Option<Pinch>,
    pub sash: Option<SashHit>,
    /// per opposing preview index: an HP lost row of it came in the battle (not surely at full HP)
    pub hurt: [bool; 6],
    /// per opposing preview index: in this stay it was at half HP or less while its berry could not be
    /// eaten (our Unnerve, Heal Block, Embargo, Magic Room, ...): no Sitrus Berry fact until it enters again
    pub stale: [bool; 6],
}

fn who_of(b: &Battle, m: &Mon) -> Option<Who> {
    let sp = SpeciesId::from_id(&m.mon)?;
    let team = &b.side(m.side).team;
    (0..6).find(|&i| team[i].species == Some(sp)).map(|i| Who { side: m.side, slot: i as u8 })
}

/// Nothing about the Pokemon's own item can be read: its item shown, Klutz shown, an ability change or
/// Transform in its stay, Magic Room up.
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

fn has_vol(b: &Battle, w: Who, c: Cond) -> bool {
    let a = &b.side(w.side).active;
    a.slot == Some(w.slot) && a.vols.iter().flatten().any(|v| v.cond == c)
}

fn pend(b: &mut Battle, slot: u8, bit: u32) {
    if !quiet(b) {
        b.facts.pend[slot as usize] |= bit;
    }
}

/// A new watch on the opposing Pokemon on the field (`armed`: an action row or the turn's start).
fn watch(b: &Battle, armed: bool) -> Option<Res> {
    let w = b.active(Side::Opp)?;
    let known = b.facts.items.hp_known[w.slot as usize] && !b.mon(w).hp_estimated;
    // Magic Room or Heal Block up at any point of the watch: it may have stopped the recovery; an
    // Illusion possible at any point: the rows may be another's
    let off = b.field.rooms[R_MAGICROOM].is_some() || has_vol(b, w, conds::HEALBLOCK) || quiet(b);
    Some(Res { slot: w.slot, armed, max: known.then_some(b.mon(w).hp), off })
}

/// The turn ended: the watch's fact.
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

/// The move window closes: its fact.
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

/// A `move` row: the window it opens, if any.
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

/// Our Pokemon on the field stops the opposing berries (Unnerve, As One).
fn our_unnerve(b: &Battle) -> bool {
    b.active(Side::Own).and_then(|w| b.mon(w).ability).map_or(false, |a| a == abilities::UNNERVE || a == abilities::ASONEGLASTRIER || a == abilities::ASONESPECTRIER)
}

/// Embargo on `w` (no Embargo in Reg M-D's data: read by name).
fn embargoed(b: &Battle, w: Who) -> bool {
    let a = &b.side(w.side).active;
    a.slot == Some(w.slot) && a.vols.iter().flatten().any(|v| v.cond.0 != 0 && v.cond.id() == "embargo")
}

/// A new Sitrus Berry watch on the opposing Pokemon on the field.
fn pinch_watch(b: &Battle) -> Option<Pinch> {
    let w = b.active(Side::Opp)?;
    let off = b.field.rooms[R_MAGICROOM].is_some() || has_vol(b, w, conds::HEALBLOCK) || embargoed(b, w) || our_unnerve(b) || quiet(b);
    Some(Pinch { slot: w.slot, off })
}

/// The Sitrus Berry watch ends at an action row or the turn's end: its fact.
fn pinch_close(b: &mut Battle) {
    let Some(p) = b.facts.items.pinch.take() else { return };
    let w = Who { side: Side::Opp, slot: p.slot };
    let i = p.slot as usize;
    let m = b.mon(w);
    let low = m.hp > 0.0 && m.hp <= SITRUS_PCT;
    let known = b.facts.items.hp_known[i] && !m.hp_estimated;
    if p.off || b.active(Side::Opp) != Some(w) || m.fainted || blocked(b, w) || has_vol(b, w, conds::HEALBLOCK) || embargoed(b, w) || our_unnerve(b) {
        // at half HP or less (or not known) while the berry could not be eaten: whether the game eats it as
        // soon as it can is not verified, so nothing more is read in this stay
        if low || !known {
            b.facts.items.stale[i] = true;
        }
        return;
    }
    if known && low && !b.facts.items.stale[i] {
        pend(b, p.slot, F_SITRUS);
    }
}

/// Our `move` row: a Focus Sash watch when it may KO a Pokemon surely at full HP.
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

/// The Focus Sash watch during its move: `e` applied.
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

/// After the Builder applied `e` (before the framework's commit at a `turn` event).
pub fn after_event(b: &mut Battle, e: &Event) {
    // the move window
    if let Some(mut h) = b.facts.items.hit {
        match e {
            Event::Move { .. } | Event::Prepare { .. } | Event::Cant { .. } | Event::Turn { .. } | Event::End { .. } | Event::Enter { .. } | Event::Withdraw { .. } => {
                close(b);
            }
            _ => {
                match e {
                    // no effect on the target: an HP row that follows is another source's (Leech Seed)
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
    // the end-of-turn watch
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
                // the first entry is at full HP; a return may have healed silently (Regenerator)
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
    // the Sitrus Berry watch: closed at an action row or the turn's end, then a new one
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
                    // another of theirs entered (a drag); ours entering may have Unnerve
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
    // HP rows of opposing Pokemon make their HP known; a loss: not surely at full HP any more
    if let Event::Hp { who, dir, .. } = e {
        if let Some(w) = who_of(b, who).filter(|w| w.side == Side::Opp) {
            b.facts.items.hp_known[w.slot as usize] = true;
            if *dir == crate::event::HpDir::Lost {
                b.facts.items.hurt[w.slot as usize] = true;
            }
        }
    }
    // a new move window
    if let Event::Move { who, mv, called_by, .. } = e {
        b.facts.items.hit = open(b, who, mv, called_by.is_some());
        b.facts.items.sash = sash_open(b, who, mv, called_by.is_some());
    }
}
