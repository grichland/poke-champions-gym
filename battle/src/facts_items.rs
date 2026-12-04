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
/// Item fact names, in bit order.
pub const NAMES: [&str; 4] = ["leftovers", "life_orb", "life_orb_sf", "rocky_helmet"];
/// Every item fact bit.
pub const MASK: u32 = F_LEFTOVERS | F_LIFE_ORB | F_LIFE_ORB_SF | F_ROCKY_HELMET;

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

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct ItemFacts {
    pub res: Option<Res>,
    pub hit: Option<Hit>,
    /// per opposing preview index: its HP is known since its last entry
    pub hp_known: [bool; 6],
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
    // HP rows of opposing Pokemon make their HP known
    if let Event::Hp { who, .. } = e {
        if let Some(w) = who_of(b, who).filter(|w| w.side == Side::Opp) {
            b.facts.items.hp_known[w.slot as usize] = true;
        }
    }
    // a new move window
    if let Event::Move { who, mv, called_by, .. } = e {
        b.facts.items.hit = open(b, who, mv, called_by.is_some());
    }
}
