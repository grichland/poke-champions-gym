//! Damage facts: the HP that one damaging hit between the two active Pokemon took, with the context the
//! game computed it in.
//!
//! The facts are kept per opposing team preview index (`DamageFacts::mons`, the newest `DAMAGE_SLOTS` of
//! each) and are tested against each candidate build by `env::damage`, which runs the engine's damage
//! calculation over the whole roll range.
//!
//! A hit is read from a `move` row of one active Pokemon aimed at the other to the next action row. Called
//! moves, Struggle, status moves, future moves and one-hit KO moves are not read. The hit's HP row is the
//! first HP row after the move row; it must be the target's, and only the hit's own rows (critical hit,
//! effectiveness, hit count) may come before it. For a multi-hit move it shows the first hit. HP is as
//! the game shows it: ours in HP points, theirs in percent.
//!
//! The context is a snapshot taken at the move row: both forms, types, stat stages, abilities and items as
//! shown, status, HP, the volatiles that matter (`dv`: grounding, Charge, Flash Fire, a Glaive Rush not
//! yet ended, a Roost this turn, a two-turn move's charge), the weather (none under a shown Cloud Nine or
//! Air Lock), the terrain, Gravity, Wonder Room, Magic Room and the screens on the target's side (Reflect,
//! Light Screen, Aurora Veil). A critical hit, whose row comes after the hit's HP row, is marked
//! (`df::CRIT`). The HP taken is only a lower bound (`df::CAPPED`) when the target fainted or endured the
//! hit (a Focus Sash or Sturdy row, `endure`, `endured_hit`).
//!
//! Nothing is read in these cases:
//! - The log is not clean. Like every fact, a damage fact is pending until the next commit point.
//! - An Illusion is possible (on a fainted Pokemon or not) or ended during the hit.
//! - Either active Pokemon is transformed, had its ability changed in its stay, has Gastro Acid on it, or
//!   has types set by a row (Soak, Burn Up).
//! - Either has a status that a silent Natural Cure may have ended (`MonState::status_maybe_cured`).
//! - The target has a Substitute, the move showed no effect (immune), or a cause row right after the HP
//!   row gives it to another source (Leech Seed).
//! - Magic Room began during the hit, or any other row came before the hit's HP row.
//! - The `Battle` is a provisional copy.

use crate::event::{Event, Hp, HpDir, Mon, Side, StartEnd};
use crate::state::*;
use cg_engine::sim::data::*;

/// The number of damage facts kept per opposing Pokemon. A newer fact replaces the oldest.
pub const DAMAGE_SLOTS: usize = 4;

/// Bits of `DSide::vols`: the volatile conditions of an active Pokemon that bear on damage.
pub mod dv {
    /// Magnet Rise is on it (not grounded).
    pub const MAGNETRISE: u8 = 1 << 0;
    /// Smack Down is on it (grounded).
    pub const SMACKDOWN: u8 = 1 << 1;
    /// Ingrain is on it (grounded).
    pub const INGRAIN: u8 = 1 << 2;
    /// Charge is on it.
    pub const CHARGE: u8 = 1 << 3;
    /// Its Flash Fire boost is active.
    pub const FLASHFIRE: u8 = 1 << 4;
    /// Its last move was Glaive Rush (it takes double damage until it moves again).
    pub const GLAIVE: u8 = 1 << 5;
    /// It used Roost this turn (no Flying type until the turn's end).
    pub const ROOST: u8 = 1 << 6;
    /// It is charging a two-turn move (Dig, Dive, Fly: some moves hit it for double damage).
    pub const AWAY: u8 = 1 << 7;
}

/// Bits of `DamageFact::flags`.
pub mod df {
    /// The hit was a critical hit (`env::damage` gives it no verdict).
    pub const CRIT: u8 = 1 << 0;
    /// The HP taken is a lower bound: the target fainted or endured the hit.
    pub const CAPPED: u8 = 1 << 1;
    /// Gravity was up.
    pub const GRAVITY: u8 = 1 << 2;
    /// Wonder Room was up.
    pub const WONDER_ROOM: u8 = 1 << 3;
    /// Magic Room was up.
    pub const MAGIC_ROOM: u8 = 1 << 4;
}

/// One side's active Pokemon as the hit found it, taken at the move row.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct DSide {
    /// Its current form (the species when it has taken no other form).
    pub form: SpeciesId,
    pub types: [Type; 2],
    /// Its stat stages.
    pub boosts: [i8; N_BOOSTS],
    /// Its ability as shown at that moment (ours is always known), `None` while not known.
    pub ability: Option<AbilityId>,
    pub item: ItemState,
    pub status: Status,
    /// Its HP at the move row in percent of its maximum, rounded down (1 to 100 when above 0, else 0).
    pub hp: u8,
    /// `dv` bits.
    pub vols: u8,
}

/// One damaging hit between the two active Pokemon.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct DamageFact {
    /// The turn of the hit.
    pub turn: u16,
    pub mv: MoveId,
    /// Their Pokemon hit ours when true; ours hit theirs when false.
    pub by_them: bool,
    /// Our Pokemon's team slot.
    pub own_slot: u8,
    pub own: DSide,
    pub opp: DSide,
    /// The weather in effect (`Cond::NONE` under a shown Cloud Nine or Air Lock).
    pub weather: Cond,
    /// The terrain up, or `Cond::NONE`.
    pub terrain: Cond,
    /// The screens on the target's side: bit 0 Reflect, bit 1 Light Screen, bit 2 Aurora Veil.
    pub screens: u8,
    /// `df` bits.
    pub flags: u8,
    /// The target's HP before the hit: ours in HP points, theirs in percent.
    pub before: u16,
    /// The target's HP after the hit, in the same unit.
    pub after: u16,
}

/// A hit being read: the rows from its `move` row to the next action row.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Watch {
    /// Their Pokemon's preview index.
    pub slot: u8,
    /// The fact as read so far.
    pub fact: DamageFact,
    /// The target's first HP row has come.
    pub landed: bool,
    /// That HP row was the last event (a cause row right after it names another source).
    pub just: bool,
    /// The hit is not read.
    pub off: bool,
}

/// The damage-fact state of a `Battle`.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct DamageFacts {
    /// The facts recorded, per opposing preview index, oldest first.
    pub mons: [[Option<DamageFact>; DAMAGE_SLOTS]; 6],
    /// The facts read since the last commit point, with their preview index: index 0 holds the last hit
    /// by ours, index 1 the last hit by theirs.
    pub pend: [Option<(u8, DamageFact)>; 2],
    /// The hit being read, if any.
    pub watch: Option<Watch>,
}

impl DamageFacts {
    /// The facts of opposing preview index `i`, oldest first.
    pub fn of(&self, i: usize) -> impl Iterator<Item = &DamageFact> {
        self.mons[i % 6].iter().flatten()
    }
    /// The number of facts of opposing preview index `i`.
    pub fn count(&self, i: usize) -> usize {
        self.of(i).count()
    }
    /// Adds a fact for preview index `i`, dropping the oldest when all `DAMAGE_SLOTS` are full.
    fn push(&mut self, i: usize, f: DamageFact) {
        let s = &mut self.mons[i % 6];
        if s.iter().all(|x| x.is_some()) {
            s.rotate_left(1);
            s[DAMAGE_SLOTS - 1] = None;
        }
        if let Some(x) = s.iter_mut().find(|x| x.is_none()) {
            *x = Some(f);
        }
    }
}

/// The team slot of the Pokemon an event names, by its species.
fn who_of(b: &Battle, m: &Mon) -> Option<Who> {
    let sp = SpeciesId::from_id(&m.mon)?;
    let team = &b.side(m.side).team;
    (0..6).find(|&i| team[i].species == Some(sp)).map(|i| Who { side: m.side, slot: i as u8 })
}

/// Whether the active Pokemon has volatile condition `c`.
fn has_vol(a: &Active, c: Cond) -> bool {
    a.vols.iter().flatten().any(|v| v.cond == c)
}

/// The weather in effect as far as the `Battle` shows: `Cond::NONE` while an active Pokemon has a shown
/// weather-suppressing ability (Cloud Nine, Air Lock) that Gastro Acid has not turned off.
fn weather_now(b: &Battle) -> Cond {
    let w = b.field.weather.map_or(Cond::NONE, |t| t.cond);
    for s in [Side::Own, Side::Opp] {
        if let Some(a) = b.active(s).and_then(|w| b.mon(w).ability) {
            if a.data().suppress_weather && !has_vol(&b.side(s).active, conds::GASTROACID) {
                return Cond::NONE;
            }
        }
    }
    w
}

/// The snapshot of the active Pokemon `w`.
fn side_of(b: &Battle, w: Who) -> DSide {
    let m = b.mon(w);
    let a = &b.side(w.side).active;
    let form = m.form.or(m.species).unwrap_or_default();
    let mut vols = 0;
    for (c, bit) in [(conds::MAGNETRISE, dv::MAGNETRISE), (conds::SMACKDOWN, dv::SMACKDOWN), (conds::INGRAIN, dv::INGRAIN), (conds::CHARGE, dv::CHARGE), (conds::FLASHFIRE, dv::FLASHFIRE)] {
        if has_vol(a, c) {
            vols |= bit;
        }
    }
    if a.last_move == Some(moves::GLAIVERUSH) {
        vols |= dv::GLAIVE;
    }
    if matches!(a.lock, Lock::Charging { .. }) {
        vols |= dv::AWAY;
    }
    let now = &b.side(w.side).now;
    if now.mon == Some(w.slot) && now.mv == Some(moves::ROOST) {
        vols |= dv::ROOST;
    }
    DSide {
        form,
        types: b.types(w).unwrap_or(form.data().types),
        boosts: a.boosts,
        ability: m.ability,
        item: m.item,
        status: m.status,
        hp: if m.hp > 0.0 { (m.hp.floor() as u8).clamp(1, 100) } else { 0 },
        vols,
    }
}

/// The hit a `move` row opens, with its context, or `None` when the hit is not read.
fn open(b: &Battle, who: &Mon, mv: &str, called: bool) -> Option<Watch> {
    let user = who_of(b, who)?;
    if called || b.active(user.side) != Some(user) || b.incomplete || crate::speed::illusion_possible(b) {
        return None;
    }
    let target = b.active(user.side.other())?;
    let mv = MoveId::from_id(mv)?;
    let d = mv.data();
    if mv == moves::STRUGGLE || d.category == Category::Status || d.flags & flag::FUTUREMOVE != 0 || d.ohko != Ohko::No {
        return None;
    }
    // Types set by a row (Soak, Burn Up) are not read: the `Battle` keeps a Soak through a Mega Evolution,
    // which the game undoes.
    for s in [Side::Own, Side::Opp] {
        let a = &b.side(s).active;
        if a.transformed.is_some() || a.ability_turn.is_some() || has_vol(a, conds::GASTROACID) || a.types.is_some() || a.added_type.is_some() {
            return None;
        }
    }
    if has_vol(&b.side(target.side).active, conds::SUBSTITUTE) {
        return None;
    }
    // A status that a silent Natural Cure may have ended is not known, and status bears on damage (burn,
    // Guts, Facade, Hex).
    if b.mon(user).status_maybe_cured || b.mon(target).status_maybe_cured {
        return None;
    }
    let (own, opp) = if user.side == Side::Own { (user, target) } else { (target, user) };
    let ts = &b.side(target.side).conds;
    let screens = (ts[0].is_some() as u8) | ((ts[1].is_some() as u8) << 1) | ((ts[2].is_some() as u8) << 2);
    let mut flags = 0;
    if b.field.rooms[R_GRAVITY].is_some() {
        flags |= df::GRAVITY;
    }
    if b.field.rooms[2].is_some() {
        flags |= df::WONDER_ROOM;
    }
    if b.field.rooms[R_MAGICROOM].is_some() {
        flags |= df::MAGIC_ROOM;
    }
    let fact = DamageFact {
        turn: b.turn,
        mv,
        by_them: user.side == Side::Opp,
        own_slot: own.slot,
        own: side_of(b, own),
        opp: side_of(b, opp),
        weather: weather_now(b),
        terrain: b.field.terrain.map_or(Cond::NONE, |t| t.cond),
        screens,
        flags,
        before: 0,
        after: 0,
    };
    Some(Watch { slot: opp.slot, fact, landed: false, just: false, off: false })
}

/// Closes the hit's window: the fact becomes pending if the hit landed and nothing turned it off.
fn close(b: &mut Battle) {
    let Some(w) = b.damage.watch.take() else { return };
    if !w.landed || w.off || crate::speed::illusion_possible(b) {
        return;
    }
    let k = w.fact.by_them as usize;
    b.damage.pend[k] = Some((w.slot, w.fact));
}

/// Updates the hit window after the `Builder` applied event `e`. `facts::after_event` calls it before its
/// commit at a `turn` event.
pub fn after_event(b: &mut Battle, e: &Event) {
    if let Some(mut w) = b.damage.watch {
        let target = if w.fact.by_them { Side::Own } else { Side::Opp };
        let is_target = |m: &Mon| m.side == target && who_of(b, m).map_or(false, |x| Some(x) == b.active(target));
        match e {
            Event::Move { .. } | Event::Prepare { .. } | Event::Cant { .. } | Event::Turn { .. } | Event::End { .. } | Event::Enter { .. } | Event::Withdraw { .. } => close(b),
            _ => {
                let just = std::mem::replace(&mut w.just, false);
                match e {
                    // The HP row before this one was another source's (Leech Seed, a status, recoil).
                    Event::Cause { who, .. } if just && who.as_ref().map_or(true, |m| is_target(m)) => w.off = true,
                    Event::Crit => w.fact.flags |= df::CRIT,
                    Event::Result { how: crate::event::Eff::Immune, .. } if !w.landed => w.off = true,
                    Event::Result { .. } | Event::Hits { .. } if !w.landed => {}
                    Event::Hp { who, dir: HpDir::Lost, hp } if !w.landed && is_target(who) => {
                        w.landed = true;
                        w.just = true;
                        let (before, after) = match *hp {
                            Hp::Own { before, after } => (before.max(0), after.max(0)),
                            Hp::Opp { before_pct, after_pct } => (before_pct.round().max(0.0) as i32, after_pct.round().max(0.0) as i32),
                        };
                        w.fact.before = before.min(u16::MAX as i32) as u16;
                        w.fact.after = after.min(u16::MAX as i32) as u16;
                        if after <= 0 {
                            w.fact.flags |= df::CAPPED;
                        }
                        if w.fact.before <= w.fact.after {
                            w.off = true;
                        }
                    }
                    // Any other row before the hit's HP row: the hit is not read (Disguise, a Berry, a Gem).
                    _ if !w.landed => w.off = true,
                    // The target endured the hit: the HP taken is a lower bound.
                    Event::Item { who: Some(m), item, .. } if is_target(m) && item == "focussash" => w.fact.flags |= df::CAPPED,
                    Event::Ability { who, ability } if is_target(who) && ability == "sturdy" => w.fact.flags |= df::CAPPED,
                    Event::VolatileHit { effect, .. } if effect == "endured_hit" => w.fact.flags |= df::CAPPED,
                    Event::Volatile { effect, .. } if effect == "endure" => w.fact.flags |= df::CAPPED,
                    Event::VolatileEnd { effect, .. } if effect == "illusion" => w.off = true,
                    Event::Field { effect, what: StartEnd::Start } if effect == "magicroom" => w.off = true,
                    _ => {}
                }
                b.damage.watch = Some(w);
            }
        }
    }
    if let Event::Move { who, mv, called_by, .. } = e {
        b.damage.watch = open(b, who, mv, called_by.is_some());
    }
}

/// A commit point (called from `facts::commit`): pending facts are recorded if `clean` (the battle's log
/// has no gap, unread row or anomaly), otherwise dropped.
pub fn commit(b: &mut Battle, clean: bool) {
    let pend = std::mem::take(&mut b.damage.pend);
    if !clean {
        return;
    }
    for (i, f) in pend.into_iter().flatten() {
        b.damage.push(i as usize, f);
    }
}
