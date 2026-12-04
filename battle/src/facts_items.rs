//! Item-effect evidence (`facts` bits after the entry announcements): an item that writes its row at a
//! moment the engine would certainly have written it, and the row did not come.
//!
//! - `F_LEFTOVERS`: an opposing Pokemon on the field from its last action row (or the turn's start)
//!   through the turn's end, its HP shown below full at every point since then (Leftovers heals in the
//!   residual step only below full: `heal`, engine `status.rs`), and no `Held Item: Leftovers` row. Not
//!   from: a Pokemon whose HP since its last entry is unknown (a silent Regenerator heal), that fainted,
//!   left or entered in the turn after that point, under Heal Block or Magic Room, with Klutz shown, an
//!   ability change or Transform in its stay.
//!
//! Every fact is pending until the framework's commit point, like the others, and none is recorded while
//! the opposing item is shown or while an Illusion is possible (`facts::quiet`).

use crate::event::{Event, Mon, Side};
use crate::facts::{quiet, ENTRY};
use crate::state::*;
use cg_engine::sim::data::*;

/// The first item fact bit.
pub const BIT0: usize = 1 + ENTRY.len();
/// No Leftovers recovery at the end of a turn below full HP.
pub const F_LEFTOVERS: u32 = 1 << BIT0;
/// Item fact names, in bit order.
pub const NAMES: [&str; 1] = ["leftovers"];
/// Every item fact bit.
pub const MASK: u32 = F_LEFTOVERS;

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

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct ItemFacts {
    pub res: Option<Res>,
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
    // Magic Room or Heal Block up at any point of the watch: it may have stopped the recovery
    let off = b.field.rooms[R_MAGICROOM].is_some() || has_vol(b, w, conds::HEALBLOCK);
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

/// After the Builder applied `e` (before the framework's commit at a `turn` event).
pub fn after_event(b: &mut Battle, e: &Event) {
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
}
