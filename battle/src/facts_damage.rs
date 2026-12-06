//! Damage facts (0.9.0.dev13): the HP one damaging hit between the two actives took, with the context the
//! game computed it in, kept per opposing preview index (`DamageFacts::mons`, the newest `DAMAGE_SLOTS`) and
//! tested per candidate build by `env::damage` with CG's damage calculation over the whole roll range.
//!
//! A hit is read from a `move` row of one active aimed at the other (not a called move, Struggle, a status
//! or future move, a one-hit KO move) to the next action row: its first HP row is the target's, and only the
//! hit's own rows (critical hit, effectiveness, hit count) came before it; the HP it shows is the first hit
//! of a multi-hit move. HP as the game shows it: ours exact, theirs in percent. The context is snapshot at the
//! move row: both forms, types, stat stages, abilities and items as shown, status, HP, the grounding,
//! Charge and Flash Fire volatiles, a Glaive Rush not yet ended, a Roost this turn, a two-turn move's charge
//! (`dv`), weather (none under a shown Cloud Nine or Air Lock), terrain, Gravity,
//! Wonder Room, Magic Room and the screens on the target's side (Reflect, Light Screen, Aurora Veil). A
//! critical hit (its row comes after the hit's) is marked; the HP taken is only a lower bound (`df::CAPPED`)
//! when the target fainted or endured (a Focus Sash or Sturdy row, `endured_hit`).
//!
//! Nothing is read: from a log that is not clean (pending until the next commit point, like every fact),
//! while an Illusion is possible (fainted or not) or ended in the hit, with either active transformed, an
//! ability changed in its stay or Gastro Acid on it, a status a silent Natural Cure may have ended
//! (`MonState::status_maybe_cured`), types set by a row (Soak, Burn Up), a Substitute on the
//! target, a move that showed no effect (immune), an HP row a cause row right after gives to another source
//! (Leech Seed), from a provisional copy.

use crate::event::{Event, Hp, HpDir, Mon, Side, StartEnd};
use crate::state::*;
use cg_engine::sim::data::*;

/// Facts kept per opposing Pokemon (the newest).
pub const DAMAGE_SLOTS: usize = 4;

/// `DSide::vols` bits.
pub mod dv {
    pub const MAGNETRISE: u8 = 1 << 0;
    pub const SMACKDOWN: u8 = 1 << 1;
    pub const INGRAIN: u8 = 1 << 2;
    pub const CHARGE: u8 = 1 << 3;
    pub const FLASHFIRE: u8 = 1 << 4;
    /// its last move was Glaive Rush (it takes double damage until it moves again)
    pub const GLAIVE: u8 = 1 << 5;
    /// it used Roost this turn (no Flying type until the turn's end)
    pub const ROOST: u8 = 1 << 6;
    /// charging a two-turn move (Dig, Dive, Fly: some moves hit it for double)
    pub const AWAY: u8 = 1 << 7;
}

/// `DamageFact::flags` bits.
pub mod df {
    /// a critical hit (`env::damage` gives it no verdict)
    pub const CRIT: u8 = 1 << 0;
    /// the HP taken is a lower bound: the target fainted or endured
    pub const CAPPED: u8 = 1 << 1;
    pub const GRAVITY: u8 = 1 << 2;
    pub const WONDER_ROOM: u8 = 1 << 3;
    pub const MAGIC_ROOM: u8 = 1 << 4;
}

/// One side's active Pokemon as the hit found it.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct DSide {
    pub form: SpeciesId,
    pub types: [Type; 2],
    pub boosts: [i8; N_BOOSTS],
    /// its ability as shown then (ours: always), None while not known
    pub ability: Option<AbilityId>,
    pub item: ItemState,
    pub status: Status,
    /// percent of its max HP at the move row, rounded down (1 when above 0)
    pub hp: u8,
    /// `dv` bits
    pub vols: u8,
}

/// One damaging hit between the two actives.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct DamageFact {
    pub turn: u16,
    pub mv: MoveId,
    /// their Pokemon hit ours (else ours hit theirs)
    pub by_them: bool,
    /// our team slot
    pub own_slot: u8,
    pub own: DSide,
    pub opp: DSide,
    /// the weather in effect (NONE under a shown Cloud Nine or Air Lock)
    pub weather: Cond,
    pub terrain: Cond,
    /// the target's side: bit 0 Reflect, 1 Light Screen, 2 Aurora Veil
    pub screens: u8,
    /// `df` bits
    pub flags: u8,
    /// the target's HP before and after the hit: ours exact, theirs in percent
    pub before: u16,
    pub after: u16,
}

/// A hit being read: from its `move` row to the next action row.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Watch {
    /// their preview index
    pub slot: u8,
    pub fact: DamageFact,
    /// the target's first HP row came
    pub landed: bool,
    /// that row was the last event (a cause row right after it names another source)
    pub just: bool,
    pub off: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct DamageFacts {
    /// per opposing preview index, oldest first
    pub mons: [[Option<DamageFact>; DAMAGE_SLOTS]; 6],
    /// facts read since the last commit point (at most one per side and turn; two kept)
    pub pend: [Option<(u8, DamageFact)>; 2],
    pub watch: Option<Watch>,
}

impl DamageFacts {
    /// The facts of preview index `i`.
    pub fn of(&self, i: usize) -> impl Iterator<Item = &DamageFact> {
        self.mons[i % 6].iter().flatten()
    }
    pub fn count(&self, i: usize) -> usize {
        self.of(i).count()
    }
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

fn who_of(b: &Battle, m: &Mon) -> Option<Who> {
    let sp = SpeciesId::from_id(&m.mon)?;
    let team = &b.side(m.side).team;
    (0..6).find(|&i| team[i].species == Some(sp)).map(|i| Who { side: m.side, slot: i as u8 })
}

fn has_vol(a: &Active, c: Cond) -> bool {
    a.vols.iter().flatten().any(|v| v.cond == c)
}

/// The weather in effect as far as the Battle shows: none while a shown Cloud Nine or Air Lock acts.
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

/// A `move` row: the hit it opens, if any.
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
    // types set by a row (Soak, Burn Up, ...) are not read: the Battle keeps a Soak through a Mega Evolution
    // the game undoes
    for s in [Side::Own, Side::Opp] {
        let a = &b.side(s).active;
        if a.transformed.is_some() || a.ability_turn.is_some() || has_vol(a, conds::GASTROACID) || a.types.is_some() || a.added_type.is_some() {
            return None;
        }
    }
    if has_vol(&b.side(target.side).active, conds::SUBSTITUTE) {
        return None;
    }
    // a status a silent Natural Cure may have ended (burn, Guts, Facade, Hex): not known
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

/// The hit's window closes: a fact pending when it landed and nothing turned it off.
fn close(b: &mut Battle) {
    let Some(w) = b.damage.watch.take() else { return };
    if !w.landed || w.off || crate::speed::illusion_possible(b) {
        return;
    }
    let k = w.fact.by_them as usize;
    b.damage.pend[k] = Some((w.slot, w.fact));
}

/// After the Builder applied `e` (before the commit at a `turn` event): the hit window.
pub fn after_event(b: &mut Battle, e: &Event) {
    if let Some(mut w) = b.damage.watch {
        let target = if w.fact.by_them { Side::Own } else { Side::Opp };
        let is_target = |m: &Mon| m.side == target && who_of(b, m).map_or(false, |x| Some(x) == b.active(target));
        match e {
            Event::Move { .. } | Event::Prepare { .. } | Event::Cant { .. } | Event::Turn { .. } | Event::End { .. } | Event::Enter { .. } | Event::Withdraw { .. } => close(b),
            _ => {
                let just = std::mem::replace(&mut w.just, false);
                match e {
                    // the HP row before it was another source's (Leech Seed, a status, recoil)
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
                    // any other row before the hit's HP row: the hit is not read (Disguise, a Berry, a Gem, ...)
                    _ if !w.landed => w.off = true,
                    // endured: the HP taken is a lower bound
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

/// A commit point (`facts::commit`): pending facts kept while the battle's log is clean, else dropped.
pub fn commit(b: &mut Battle, clean: bool) {
    let pend = std::mem::take(&mut b.damage.pend);
    if !clean {
        return;
    }
    for (i, f) in pend.into_iter().flatten() {
        b.damage.push(i as usize, f);
    }
}
