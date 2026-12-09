//! Turn order against speed: the engine's effective-speed chain as integer arithmetic (shared by our own
//! Pokemon and a candidate build of theirs), the facts a turn's order gives about an opposing Pokemon's
//! speed, and the interval a candidate build's speed can take in a fact's context.
//!
//! A fact is one turn where both sides' first action was a move of the same priority: a snapshot is taken
//! at the turn's first `move` row (after the turn's switches and Mega Evolutions, before any move: the
//! state the engine sorted the moves with), and is kept at the next `turn` event when the battle has had no
//! gap, unread row or anomaly. Nothing is recorded when the order may come from something else than speed
//! (see `silent_move`, `own_speed` and `Builder`'s hooks): a called move, a move outside the plain move
//! action or with a priority that depends on the state, different priorities, a Quick Claw or Quick Draw
//! row, Encore starting in the turn, an order-changing ability or item of ours, Trick Room, Transform,
//! Speed Swap, or an opposing Pokemon that may have Illusion (fainted or not); from 0.9.0.dev13 also a
//! Mega Evolution that turn from an order-changing ability (ours, or theirs when shown: the order was fixed
//! with it) and an opposing status a silent Natural Cure may have ended (`MonState::status_maybe_cured`).
//!
//! One-sided facts (0.9.0.dev13, `SpeedFacts::ones`, flag `ff::ONE_SIDED`): their first action of the turn
//! was a plain move and our active, whose recorded choice was a plain move of the same priority (`plain_own`),
//! was stopped before it acted: it fainted in their move's rows, or a `cant` row came for it after their move
//! row (flinch, full paralysis, sleep, freeze, infatuation: rows the engine writes at the action's place in
//! the order). They were faster. The same silences as above, and none when a row of ours corrected our
//! recorded choice in the turn (rule 31). A stopped turn shows no move of ours, so rule 31 cannot put a mis-recorded choice right:
//! the fact needs every move of ours to have at least their move's priority (`no_slower_move`), so whatever
//! we chose either moved first (its row would show it) or tied. The other way ("we KO'd them first") gives nothing: their choice is
//! not known. Kept apart from the two-sided facts (`ONE_SLOTS` per Pokemon), so a caller that leaves them out
//! reads exactly the facts of before.

use crate::event::{Event, Side};
use crate::state::*;
use cg_engine::sim::calc::{apply_stage, chain, modify, stat_from_points};
use cg_engine::sim::data::*;

/// What acts on one Pokemon's speed, as the engine reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpeedIn {
    /// the stat (form, nature, points)
    pub raw: u16,
    pub stage: i8,
    /// its ability, NONE when suppressed (Gastro Acid, Neutralizing Gas)
    pub ability: AbilityId,
    /// its item when the item acts (held, no Klutz, no Magic Room), else NONE
    pub item: ItemId,
    pub status: Status,
    /// the weather in effect (NONE under Cloud Nine or Air Lock)
    pub weather: Cond,
    pub terrain: Cond,
    /// Tailwind on its side
    pub tailwind: bool,
    /// Slow Start's counter is running
    pub slow_start: bool,
    /// Unburden's volatile, and no item
    pub unburden: bool,
    /// Protosynthesis or Quark Drive on Speed
    pub booster: bool,
}

/// getStat('spe'): the stage, one chained modifier (abilities, item, volatiles, Tailwind), paralysis last
/// (unless Quick Feet), at most 10000. Trick Room's negation is the caller's.
pub fn speed(x: &SpeedIn) -> u32 {
    let mut s = apply_stage(x.raw as u32, x.stage);
    let mut m = 4096u32;
    let a = x.ability;
    let doubled = (a == abilities::SWIFTSWIM && (x.weather == conds::RAINDANCE || x.weather == conds::PRIMORDIALSEA))
        || (a == abilities::CHLOROPHYLL && (x.weather == conds::SUNNYDAY || x.weather == conds::DESOLATELAND))
        || (a == abilities::SANDRUSH && x.weather == conds::SANDSTORM)
        || (a == abilities::SLUSHRUSH && (x.weather == conds::HAIL || x.weather == conds::SNOWSCAPE))
        || (a == abilities::SURGESURFER && x.terrain == conds::ELECTRICTERRAIN);
    if doubled {
        m = chain(m, 8192);
    } else if a == abilities::QUICKFEET && x.status != Status::None {
        m = chain(m, 6144);
    } else if a == abilities::SLOWSTART && x.slow_start {
        m = chain(m, 2048);
    }
    if x.item == items::CHOICESCARF {
        m = chain(m, 6144);
    } else if x.item == items::IRONBALL {
        m = chain(m, 2048);
    }
    if x.booster && (a == abilities::PROTOSYNTHESIS || a == abilities::QUARKDRIVE) {
        m = chain(m, 6144);
    }
    if x.unburden && a == abilities::UNBURDEN {
        m = chain(m, 8192);
    }
    if x.tailwind {
        m = chain(m, 8192);
    }
    s = modify(s, m);
    if x.status == Status::Par && a != abilities::QUICKFEET {
        s = s * 50 / 100;
    }
    s.min(10000)
}

/// The Speed stat of `form` with a nature and Speed points.
pub fn raw_speed(form: SpeciesId, nature: u8, points: u8) -> u16 {
    stat_from_points(form.data().base_stats[5], points, Stat::Spe, nature)
}

/// Abilities that change the order or priority, or a speed the Battle cannot follow: a candidate with one
/// passes; ours gives no fact (nor our Slow Start). Neutralizing Gas, Cloud Nine and Air Lock change the other side's speed.
pub const PASS_ABILITIES: [AbilityId; 11] = [
    abilities::STALL,
    abilities::MYCELIUMMIGHT,
    abilities::QUICKDRAW,
    abilities::PRANKSTER,
    abilities::GALEWINGS,
    abilities::TRIAGE,
    abilities::PROTOSYNTHESIS,
    abilities::QUARKDRIVE,
    abilities::NEUTRALIZINGGAS,
    abilities::CLOUDNINE,
    abilities::AIRLOCK,
];

/// Fact flags.
pub mod ff {
    /// Tailwind on their side
    pub const TAILWIND: u8 = 1 << 0;
    /// their ability is suppressed (Gastro Acid, our Neutralizing Gas)
    pub const ABILITY_OFF: u8 = 1 << 1;
    pub const MAGIC_ROOM: u8 = 1 << 2;
    /// a one-sided fact: our active was stopped before acting (0.9.0.dev13)
    pub const ONE_SIDED: u8 = 1 << 3;
}

/// One turn's order: they moved first or second, against our speed then, in their context then.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct SpeedFact {
    pub turn: u16,
    /// our effective speed
    pub ours: u16,
    /// they moved first
    pub first: bool,
    /// their form
    pub form: SpeciesId,
    /// their ability as shown then (None: not known)
    pub ability: Option<AbilityId>,
    pub stage: i8,
    pub status: Status,
    pub item: ItemState,
    /// the weather in effect (NONE under a known Cloud Nine or Air Lock)
    pub weather: Cond,
    pub terrain: Cond,
    /// `ff` bits
    pub flags: u8,
}

/// Facts kept per opposing Pokemon.
pub const SPEED_SLOTS: usize = 4;
/// One-sided facts kept per opposing Pokemon (the newest).
pub const ONE_SLOTS: usize = 2;

/// `cant` reasons the engine writes at the stopped Pokemon's place in the order: after their move row, ours
/// was slower (a one-sided fact).
pub const STOP_REASONS: [&str; 5] = ["flinch", "par", "slp", "frz", "attract"];

/// The kinds of first action a side can take in a turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum First {
    #[default]
    None,
    /// a move row that may count: its move and the `priority` the row showed
    Move(MoveId, Option<i32>),
    /// anything else (a switch, `cant`, a charge, a confusion self-hit, a called or special move)
    Other,
}

/// The turn under way.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Pending {
    pub turn: u16,
    /// per side (own, opp): its first action row
    pub first: [First; 2],
    /// the snapshot at the first move row: their preview index and the fact (its `first` set at the end)
    pub snap: Option<(u8, SpeedFact)>,
    /// the turn gives no fact
    pub dead: bool,
    /// our active was stopped before acting, after their first (move) row: it fainted in their move's rows or
    /// could not move (`STOP_REASONS`): a one-sided fact at the turn's end
    pub held: bool,
    /// a row of ours corrected our recorded choice this turn (rule 31): no one-sided fact
    pub corrected: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct SpeedFacts {
    /// per opposing preview index, oldest first
    pub mons: [[Option<SpeedFact>; SPEED_SLOTS]; 6],
    /// per preview index (bit): a fact was dropped for a newer one
    pub overflow: u8,
    /// Speed Swap was used: nothing more is recorded
    pub swapped: bool,
    pub pend: Pending,
    /// per opposing preview index, the one-sided facts (`ff::ONE_SIDED`), oldest first
    pub ones: [[Option<SpeedFact>; ONE_SLOTS]; 6],
}

impl SpeedFacts {
    /// The facts of preview index `i`.
    pub fn of(&self, i: usize) -> impl Iterator<Item = &SpeedFact> {
        self.mons[i % 6].iter().flatten()
    }
    pub fn count(&self, i: usize) -> usize {
        self.of(i).count()
    }
    /// The one-sided facts of preview index `i`.
    pub fn ones_of(&self, i: usize) -> impl Iterator<Item = &SpeedFact> {
        self.ones[i % 6].iter().flatten()
    }
    /// The facts of preview index `i`, with the one-sided ones when `one`.
    pub fn of_with(&self, i: usize, one: bool) -> impl Iterator<Item = &SpeedFact> {
        self.of(i).chain(self.ones[i % 6].iter().flatten().filter(move |_| one))
    }
    fn push_one(&mut self, i: usize, f: SpeedFact) {
        let s = &mut self.ones[i];
        if s.iter().all(|x| x.is_some()) {
            s.rotate_left(1);
            s[ONE_SLOTS - 1] = None;
        }
        if let Some(x) = s.iter_mut().find(|x| x.is_none()) {
            *x = Some(f);
        }
    }
    fn push(&mut self, i: usize, f: SpeedFact) {
        let s = &mut self.mons[i];
        if s.iter().all(|x| x.is_some()) {
            s.rotate_left(1);
            s[SPEED_SLOTS - 1] = None;
            self.overflow |= 1 << i;
        }
        if let Some(x) = s.iter_mut().find(|x| x.is_none()) {
            *x = Some(f);
        }
    }
}

/// A move whose place in the turn may not come from speed and priority alone: an extra action at turn
/// start (Counter, Focus Punch, ...), a priority set by the state (Grassy Glide), or a queue jump.
pub fn silent_move(mv: MoveId) -> bool {
    let h = mv.data().handlers;
    mv == moves::ROUND || mv == moves::INSTRUCT || h.contains(&"beforeTurnCallback") || h.contains(&"priorityChargeCallback") || h.contains(&"onModifyPriority")
}

fn ability_acting(b: &Battle, side: Side, ab: AbilityId) -> bool {
    if ab.data().flags & aflag::CANTSUPPRESS != 0 {
        return true;
    }
    let vol = |s: Side, c: Cond| b.side(s).active.vols.iter().flatten().any(|v| v.cond == c);
    if vol(side, conds::GASTROACID) {
        return false;
    }
    if ab == abilities::NEUTRALIZINGGAS {
        return true;
    }
    // the other side's Neutralizing Gas, when shown and not suppressed
    let o = side.other();
    let gas = b.active(o).and_then(|w| b.mon(w).ability) == Some(abilities::NEUTRALIZINGGAS) && !vol(o, conds::GASTROACID) && b.side(o).active.transformed.is_none();
    !gas
}

/// The weather in effect as far as the Battle shows: none while a shown Cloud Nine or Air Lock acts.
fn weather_now(b: &Battle) -> Cond {
    let w = b.field.weather.map_or(Cond::NONE, |t| t.cond);
    for s in [Side::Own, Side::Opp] {
        if let Some(a) = b.active(s).and_then(|w| b.mon(w).ability) {
            if a.data().suppress_weather && ability_acting(b, s, a) {
                return Cond::NONE;
            }
        }
    }
    w
}

/// Our active Pokemon's effective speed, when the Battle gives it exactly and nothing of ours can change
/// the order other than speed: None with an order-changing ability or item (`PASS_ABILITIES`, Quick
/// Claw), Unburden without its item, Transform, a form whose stats need a nature and points not known, or
/// an item not known.
pub fn own_speed(b: &Battle) -> Option<u32> {
    let w = b.active(Side::Own)?;
    let m = b.mon(w);
    let set = &b.sets[w.slot as usize];
    let a = &b.sides[0].active;
    if a.transformed.is_some() || m.fainted {
        return None;
    }
    let form = m.form.unwrap_or(set.species);
    let raw = if form == set.species && set.stats[5] != 0 {
        set.stats[5]
    } else {
        raw_speed(form, set.nature?, set.points?[5])
    };
    let ab = m.ability?;
    if PASS_ABILITIES.contains(&ab) || ab == abilities::SLOWSTART {
        return None;
    }
    let held = match m.item {
        ItemState::Held(i) => i,
        ItemState::Gone(_) => ItemId::NONE,
        ItemState::Unknown => return None,
    };
    if held == items::QUICKCLAW || (ab == abilities::UNBURDEN && held.is_none()) {
        return None;
    }
    let acting = ability_acting(b, Side::Own, ab);
    let ability = if acting { ab } else { AbilityId::NONE };
    let klutz = ability == abilities::KLUTZ && !held.data().ignore_klutz;
    let item = if held.is_none() || klutz || b.field.rooms[R_MAGICROOM].is_some() { ItemId::NONE } else { held };
    let x = SpeedIn {
        raw,
        stage: a.boosts[4],
        ability,
        item,
        status: m.status,
        weather: weather_now(b),
        terrain: b.field.terrain.map_or(Cond::NONE, |t| t.cond),
        tailwind: b.sides[0].conds[3].is_some(),
        slow_start: false,
        unburden: false,
        booster: false,
    };
    Some(speed(&x))
}

/// The opposing active's context now (its preview index and the fact without `ours` and `first`).
pub fn their_context(b: &Battle) -> Option<(u8, SpeedFact)> {
    let w = b.active(Side::Opp)?;
    let m = b.mon(w);
    // a silent Natural Cure may have ended its status: its speed is not known (0.9.0.dev13)
    if m.status_maybe_cured {
        return None;
    }
    let a = &b.sides[1].active;
    let form = m.form.or(m.species)?;
    let mut flags = 0;
    if b.sides[1].conds[3].is_some() {
        flags |= ff::TAILWIND;
    }
    // suppressed for every ability it could have (Gastro Acid, our Neutralizing Gas)
    if !ability_acting(b, Side::Opp, AbilityId::NONE) {
        flags |= ff::ABILITY_OFF;
    }
    if b.field.rooms[R_MAGICROOM].is_some() {
        flags |= ff::MAGIC_ROOM;
    }
    let f = SpeedFact {
        turn: b.turn,
        ours: 0,
        first: false,
        form,
        ability: m.ability,
        stage: a.boosts[4],
        status: m.status,
        item: m.item,
        weather: weather_now(b),
        terrain: b.field.terrain.map_or(Cond::NONE, |t| t.cond),
        flags,
    };
    Some((w.slot, f))
}

/// An opposing Pokemon that may have Illusion: its species can and no other ability was shown (an unseen
/// preview entry may be one). Fainted ones count too: what a disguise showed (an item, moves) stays on the
/// Pokemon it wore.
pub fn illusion_possible(b: &Battle) -> bool {
    b.sides[1].team.iter().any(may_be_illusion)
}

/// Its species can have Illusion and no other ability of its species was shown: one it cannot have came
/// from a disguise (a Regenerator heal read at the disguise's entry).
pub(crate) fn may_be_illusion(m: &MonState) -> bool {
    match m.species.or(m.preview) {
        Some(sp) => {
            let abs = &sp.data().abilities;
            abs.contains(&abilities::ILLUSION) && m.base_ability.map_or(true, |a| a == abilities::ILLUSION || !abs.contains(&a))
        }
        None => m.base_ability.map_or(true, |a| a == abilities::ILLUSION) && !m.seen,
    }
}

/// No fact can come from the state now: Trick Room, either active transformed, Speed Swap seen, Illusion
/// possible, a log that is not clean.
fn quiet(b: &Battle) -> bool {
    b.field.rooms[0].is_some()
        || b.sides.iter().any(|s| s.active.transformed.is_some())
        || b.speed.swapped
        || b.incomplete
        || b.gaps != 0
        || b.unread != 0
        || b.anomalies != 0
        || illusion_possible(b)
}

/// A `move` row of side `side`, before its effects (`Builder::mv`): `called` by a move or an ability;
/// `priority` as the row showed it; `choice_unknown`: our order this turn is not known.
pub fn on_move(b: &mut Battle, side: Side, mv: MoveId, called: bool, priority: Option<i32>, choice_unknown: bool) {
    if mv == moves::SPEEDSWAP {
        b.speed.swapped = true;
    }
    let s = side.idx();
    if b.speed.pend.first[s] != First::None {
        return;
    }
    let table = mv.data().priority as i32;
    let plain = !called && !silent_move(mv) && priority.map_or(true, |p| p == table);
    if !plain {
        b.speed.pend.first[s] = First::Other;
        b.speed.pend.dead = true;
        return;
    }
    b.speed.pend.first[s] = First::Move(mv, priority);
    let o = 1 - s;
    match b.speed.pend.first[o] {
        // the first move of the turn: the state the engine sorted with
        First::None => {
            if b.speed.pend.dead || quiet(b) || choice_unknown {
                b.speed.pend.dead = true;
                return;
            }
            let snap = own_speed(b).and_then(|v| their_context(b).map(|(i, mut f)| {
                f.ours = v as u16;
                f.first = side == Side::Opp;
                (i, f)
            }));
            match snap {
                Some(x) => b.speed.pend.snap = Some(x),
                None => b.speed.pend.dead = true,
            }
        }
        First::Move(m0, _) => {
            if m0.data().priority as i32 != table {
                b.speed.pend.dead = true;
            }
        }
        First::Other => {}
    }
}

/// Any other action row of side `side` (a switch in, `cant`, a charge, a confusion self-hit): when it is
/// the side's first, the turn gives no fact.
pub fn on_action(b: &mut Battle, side: Side) {
    let s = side.idx();
    if b.speed.pend.first[s] == First::None {
        b.speed.pend.first[s] = First::Other;
        b.speed.pend.dead = true;
    }
}

/// Our active was stopped before acting (a `cant` row of `STOP_REASONS`, or it fainted in their move's
/// rows): after their first move row, a one-sided fact may follow; else it is our first action (no fact).
fn stopped(b: &mut Battle) {
    let p = &mut b.speed.pend;
    if p.first[0] != First::None {
        return;
    }
    p.first[0] = First::Other;
    let theirs = p.first[1];
    // our Pokemon as it was stopped: every move it has at most tied theirs
    let held = matches!(theirs, First::Move(m, _) if no_slower_move(b, m));
    if held {
        b.speed.pend.held = true;
    } else {
        b.speed.pend.dead = true;
    }
}

/// A row of ours corrected our recorded choice (rule 31): no one-sided fact this turn.
pub fn on_correction(b: &mut Battle) {
    b.speed.pend.corrected = true;
}

/// Our recorded choice `mv` could have moved in the same priority bracket as their move `theirs`: a plain
/// move (not one whose place may not come from speed, `silent_move`) of the same table priority.
pub fn plain_own(mv: Option<MoveId>, theirs: MoveId) -> bool {
    mv.map_or(false, |m| !m.is_none() && !silent_move(m) && m.data().priority == theirs.data().priority)
}

/// Every move our active has could at most have tied their move `theirs` for its place: none of lower table
/// priority, none whose place does not follow speed (`silent_move`). A stopped turn shows no move of ours, so
/// a row cannot put a mis-recorded choice right (rule 31); with this, whatever we chose either moved first
/// (and its row would show it) or tied their move's priority, so the order is speed's.
pub fn no_slower_move(b: &Battle, theirs: MoveId) -> bool {
    let Some(w) = b.active(Side::Own) else { return false };
    let p = theirs.data().priority;
    let set = &b.sets[w.slot as usize];
    let mut any = false;
    for m in set.moves.iter().flatten() {
        any = true;
        if m.data().priority < p || silent_move(*m) {
            return false;
        }
    }
    any
}

/// A Quick Claw or Quick Draw row: this turn's order may not be speed.
pub fn on_order_row(b: &mut Battle) {
    b.speed.pend.dead = true;
}

/// Before the Builder applies `e`: switches, charges and `cant` rows as first actions, Quick Claw and Quick
/// Draw rows, Encore starting.
pub fn before_event(b: &mut Battle, e: &Event) {
    match e {
        // a lead's entry (written under turn 1 too) is no action
        Event::Enter { who, .. } if b.side(who.side).active.slot.is_some() => on_action(b, who.side),
        Event::Prepare { who, .. } | Event::Withdraw { who, pivot: false } => on_action(b, who.side),
        Event::Cant { who: Some(m), reason } if m.side == Side::Own && STOP_REASONS.contains(&reason.as_str()) => stopped(b),
        Event::Cant { who: Some(m), .. } => on_action(b, m.side),
        // our active fainting in their move's rows before it acted
        Event::Faint { who } if who.side == Side::Own && b.active(Side::Own).map_or(false, |w| b.mon(w).species.map_or(false, |sp| sp.id() == who.mon)) => {
            let theirs = matches!(b.ctx.last_move, Some((u, ..)) if u.side == Side::Opp) && !b.ctx.residual && !b.ctx.delayed;
            if theirs {
                stopped(b);
            }
        }
        Event::Item { item, .. } if item == "quickclaw" => on_order_row(b),
        Event::Ability { ability, .. } if ability == "quickdraw" => on_order_row(b),
        // Encore replaces a queued move mid-turn: its priority and place are drawn again
        Event::Volatile { effect, .. } if effect == "encore" => on_order_row(b),
        // a Mega Evolution this turn: the order was fixed with the ability before it (Stall's place, Prankster,
        // Gale Wings, ...): ours, or theirs when shown, being an order changer silences the turn
        Event::Mega { who, .. } => {
            let w = b.active(who.side);
            let before = w.and_then(|w| b.mon(w).ability.or(b.mon(w).base_ability));
            if before.map_or(false, |a| PASS_ABILITIES.contains(&a) || a == abilities::SLOWSTART) {
                on_order_row(b);
            }
        }
        _ => {}
    }
}

/// A `turn` event for turn `n` (before the Builder moves to it): the last turn's fact is kept when both
/// sides moved, nothing silenced it and the battle is clean.
pub fn at_turn(b: &mut Battle, n: u16) {
    let p = b.speed.pend;
    let both = matches!(p.first, [First::Move(..), First::Move(..)]);
    let clean = !b.incomplete && b.gaps == 0 && b.unread == 0 && b.anomalies == 0;
    if let (Some((i, f)), true, true, false, true) = (p.snap, both, clean, p.dead, n > p.turn) {
        b.speed.push(i as usize, f);
    }
    // one-sided: their plain move first, ours stopped before acting
    if let (Some((i, mut f)), [First::Other, First::Move(theirs, _)], true, false, true, true, false) = (p.snap, p.first, clean, p.dead, n > p.turn, p.held, p.corrected) {
        if f.first && b.ctx.own_switch.is_none() && plain_own(b.ctx.own_choice, theirs) {
            f.flags |= ff::ONE_SIDED;
            b.speed.push_one(i as usize, f);
        }
    }
    b.speed.pend = Pending { turn: n, ..Pending::default() };
}

/// The interval of a candidate's speed in fact `f`'s context: (nature, Speed points, the ability it was
/// brought with, its item). None: it passes whatever the order (an ability or item that changes the order,
/// or a speed the context does not fix). Uncertain modifiers are taken both ways: Unburden after its item
/// went, Slow Start, Quick Feet (a status may have ended before the move).
pub fn cand_range(f: &SpeedFact, nature: u8, points: u8, ability: AbilityId, item: ItemId) -> Option<(u32, u32)> {
    // the ability it has now: shown, else a Mega form's own, else the build's
    let fd = f.form.data();
    let mega_ab = (fd.is_mega && fd.abilities[0].0 != 0).then_some(fd.abilities[0]);
    let ab = f.ability.or(mega_ab).unwrap_or(ability);
    if PASS_ABILITIES.contains(&ab) || PASS_ABILITIES.contains(&ability) || item == items::QUICKCLAW {
        return None;
    }
    let acting = f.flags & ff::ABILITY_OFF == 0 || ab.data().flags & aflag::CANTSUPPRESS != 0;
    let a = if acting { ab } else { AbilityId::NONE };
    let held = match f.item {
        ItemState::Unknown => item,
        ItemState::Held(i) => i,
        ItemState::Gone(_) => ItemId::NONE,
    };
    if held == items::QUICKCLAW {
        return None;
    }
    let klutz = a == abilities::KLUTZ && !held.data().ignore_klutz;
    let it = if held.is_none() || klutz || f.flags & ff::MAGIC_ROOM != 0 { ItemId::NONE } else { held };
    let x = SpeedIn {
        raw: raw_speed(f.form, nature, points),
        stage: f.stage,
        ability: a,
        item: it,
        status: f.status,
        weather: f.weather,
        terrain: f.terrain,
        tailwind: f.flags & ff::TAILWIND != 0,
        slow_start: false,
        unburden: false,
        booster: false,
    };
    let v = speed(&x);
    let (mut lo, mut hi) = (v, v);
    let mut also = |y: SpeedIn| {
        let s = speed(&y);
        lo = lo.min(s);
        hi = hi.max(s);
    };
    if a == abilities::UNBURDEN && matches!(f.item, ItemState::Gone(_)) {
        also(SpeedIn { unburden: true, ..x });
    }
    if a == abilities::SLOWSTART {
        also(SpeedIn { slow_start: true, ..x });
    }
    if a == abilities::QUICKFEET {
        also(SpeedIn { status: Status::None, ..x });
        also(SpeedIn { status: Status::Brn, ..x });
    }
    Some((lo, hi))
}

/// Whether the order of fact `f` rules out a candidate with this interval: they moved first while surely
/// slower, or second while surely faster (a tie never does).
pub fn contradicts(f: &SpeedFact, range: Option<(u32, u32)>) -> bool {
    match range {
        None => false,
        Some((lo, hi)) => {
            let ours = f.ours as u32;
            (f.first && hi < ours) || (!f.first && lo > ours)
        }
    }
}

/// Whether the order of fact `f` is explained, for a candidate with this interval, only by a speed tie it
/// won (they moved first while at best as fast) or lost (second while at best as slow): not a
/// contradiction (`contradicts`), but a coin the engine flipped (fix18, 9 Dec 2026; `env::speedfix::ties`).
pub fn tied(f: &SpeedFact, range: Option<(u32, u32)>) -> bool {
    match range {
        None => false,
        Some((lo, hi)) => {
            let ours = f.ours as u32;
            (f.first && hi == ours) || (!f.first && lo == ours)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base(raw: u16) -> SpeedIn {
        SpeedIn { raw, stage: 0, ability: AbilityId::NONE, item: ItemId::NONE, status: Status::None, weather: Cond::NONE, terrain: Cond::NONE, tailwind: false, slow_start: false, unburden: false, booster: false }
    }

    #[test]
    fn chain() {
        assert_eq!(speed(&base(100)), 100);
        assert_eq!(speed(&SpeedIn { stage: 1, ..base(101) }), 151);
        assert_eq!(speed(&SpeedIn { stage: -1, ..base(101) }), 67);
        assert_eq!(speed(&SpeedIn { item: items::CHOICESCARF, ..base(101) }), 151);
        assert_eq!(speed(&SpeedIn { item: items::CHOICESCARF, tailwind: true, ..base(101) }), 303);
        assert_eq!(speed(&SpeedIn { status: Status::Par, ..base(101) }), 50);
        assert_eq!(speed(&SpeedIn { status: Status::Par, item: items::CHOICESCARF, ..base(101) }), 75);
        assert_eq!(speed(&SpeedIn { ability: abilities::QUICKFEET, status: Status::Par, ..base(101) }), 151);
        assert_eq!(speed(&SpeedIn { ability: abilities::SWIFTSWIM, weather: conds::RAINDANCE, ..base(101) }), 202);
        assert_eq!(speed(&SpeedIn { ability: abilities::SWIFTSWIM, weather: conds::SUNNYDAY, ..base(101) }), 101);
        assert_eq!(speed(&SpeedIn { ability: abilities::UNBURDEN, unburden: true, ..base(101) }), 202);
        assert_eq!(speed(&SpeedIn { stage: 6, item: items::CHOICESCARF, tailwind: true, ..base(2000) }), 10000);
    }

    fn fact(first: bool, ours: u16) -> SpeedFact {
        SpeedFact { ours, first, form: SpeciesId::from_id("garchomp").unwrap(), ..SpeedFact::default() }
    }

    #[test]
    fn order() {
        let serious = nature_from_id("serious").unwrap();
        let jolly = nature_from_id("jolly").unwrap();
        // Garchomp base 102: serious 0 points 122, jolly 32 points 169
        assert_eq!(raw_speed(SpeciesId::from_id("garchomp").unwrap(), serious, 0), 122);
        assert_eq!(raw_speed(SpeciesId::from_id("garchomp").unwrap(), jolly, 32), 169);
        let slow = cand_range(&fact(true, 150), serious, 0, abilities::ROUGHSKIN, ItemId::NONE);
        let fast = cand_range(&fact(true, 150), jolly, 32, abilities::ROUGHSKIN, ItemId::NONE);
        assert_eq!(slow, Some((122, 122)));
        // they moved first: the slow build is out, the fast one stays
        assert!(contradicts(&fact(true, 150), slow));
        assert!(!contradicts(&fact(true, 150), fast));
        // they moved second: the fast one is out
        assert!(contradicts(&fact(false, 150), fast));
        assert!(!contradicts(&fact(false, 150), slow));
        // a tie excludes nothing, but it is one (either way); a faster or slower build is none
        assert!(!contradicts(&fact(true, 122), slow) && !contradicts(&fact(false, 122), slow));
        assert!(tied(&fact(true, 122), slow) && tied(&fact(false, 122), slow));
        assert!(!tied(&fact(true, 150), fast) && !tied(&fact(false, 150), slow) && !tied(&fact(true, 150), slow));
        // a Scarf makes the slow build fast enough; under Klutz or Magic Room it does not act
        let scarf = cand_range(&fact(true, 150), serious, 0, abilities::ROUGHSKIN, items::CHOICESCARF);
        assert_eq!(scarf, Some((183, 183)));
        let room = SpeedFact { flags: ff::MAGIC_ROOM, ..fact(true, 150) };
        assert_eq!(cand_range(&room, serious, 0, abilities::ROUGHSKIN, items::CHOICESCARF), Some((122, 122)));
        let gone = SpeedFact { item: ItemState::Gone(Some(items::CHOICESCARF)), ..fact(true, 150) };
        assert_eq!(cand_range(&gone, serious, 0, abilities::ROUGHSKIN, items::CHOICESCARF), Some((122, 122)));
        // an order-changing ability or Quick Claw passes
        assert_eq!(cand_range(&fact(true, 150), serious, 0, abilities::PRANKSTER, ItemId::NONE), None);
        assert_eq!(cand_range(&fact(true, 150), serious, 0, abilities::ROUGHSKIN, items::QUICKCLAW), None);
    }

    #[test]
    fn uncertain_both_ways() {
        let serious = nature_from_id("serious").unwrap();
        // Unburden after its item went: with and without the doubling
        let f = SpeedFact { item: ItemState::Gone(None), ..fact(true, 200) };
        assert_eq!(cand_range(&f, serious, 0, abilities::UNBURDEN, ItemId::NONE), Some((122, 244)));
        // Quick Feet with paralysis: halved, plain, or x1.5
        let f = SpeedFact { status: Status::Par, ..fact(true, 200) };
        assert_eq!(cand_range(&f, serious, 0, abilities::QUICKFEET, ItemId::NONE), Some((122, 183)));
        // a suppressed weather ability does nothing; a Mega form's own ability is used
        let f = SpeedFact { weather: conds::RAINDANCE, flags: ff::ABILITY_OFF, ..fact(true, 200) };
        assert_eq!(cand_range(&f, serious, 0, abilities::SWIFTSWIM, ItemId::NONE), Some((122, 122)));
        let sw = SpeciesId::from_id("swampertmega").unwrap();
        let f = SpeedFact { form: sw, weather: conds::RAINDANCE, ..fact(true, 200) };
        let raw = raw_speed(sw, serious, 0) as u32;
        assert_eq!(cand_range(&f, serious, 0, abilities::TORRENT, items::SWAMPERTITE), Some((raw * 2, raw * 2)));
    }
}
