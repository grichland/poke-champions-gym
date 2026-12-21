//! Turn order as evidence of speed. This module holds the engine's effective-speed chain as integer
//! arithmetic (shared by our own Pokemon and a candidate build of the opponent's), the facts a
//! turn's order gives about an opposing Pokemon's speed, and the interval a candidate build's speed
//! can take in a fact's context.
//!
//! A fact is one turn in which both sides' first action was a move of the same priority. A snapshot
//! is taken at the turn's first `move` row, after the turn's switches and Mega Evolutions and
//! before any move: this is the state the engine sorted the moves with. The snapshot is kept at the
//! next `turn` event when the battle has had no gap, unread row or anomaly.
//!
//! Nothing is recorded when the order may come from something other than speed (see `silent_move`,
//! `own_speed`, `before_event` and the other hooks the `Builder` calls):
//! - a called move, a move outside the plain move action, or a move whose priority depends on the
//!   state;
//! - different priorities on the two sides;
//! - a Quick Claw or Quick Draw row, or Encore starting in the turn;
//! - an order-changing ability or item of ours;
//! - Trick Room, Transform or Speed Swap;
//! - an opposing Pokemon that may have Illusion, fainted or not;
//! - a Mega Evolution that turn from an order-changing ability (ours, or theirs when shown),
//!   because the order was fixed with the ability held before the Mega Evolution;
//! - an opposing status that a silent Natural Cure may have ended (`MonState::status_maybe_cured`).
//!
//! One-sided facts (`SpeedFacts::ones`, flag `ff::ONE_SIDED`) come from a turn in which their first
//! action was a plain move and our active, whose recorded choice was a plain move of the same
//! priority (`plain_own`), was stopped before it acted: it fainted in their move's rows, or a
//! `cant` row came for it after their move row (flinch, full paralysis, sleep, freeze, infatuation:
//! rows the engine writes at the action's place in the order). They were faster. The silences above
//! apply, and no one-sided fact is recorded when a row of ours corrected our recorded choice in the
//! turn (contracts/LIVE.md section 5, rule 31). A stopped turn shows no move of ours, so rule 31
//! cannot put a mis-recorded choice right. The fact therefore needs every move of ours to have at
//! least their move's priority (`no_slower_move`): whatever we chose either moved first (its row
//! would show it) or tied their priority. The opposite case (we knocked them out before they acted)
//! gives nothing, because their choice is not known. One-sided facts are stored apart from the
//! two-sided ones (`ONE_SLOTS` per Pokemon), so a caller that leaves them out reads only the
//! two-sided facts.

use crate::event::{Event, Side};
use crate::state::*;
use cg_engine::sim::calc::{apply_stage, chain, modify, stat_from_points};
use cg_engine::sim::data::*;

/// Everything that acts on one Pokemon's speed, as the engine reads it. Input of `speed`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpeedIn {
    /// The Speed stat before any modifier (from the form, nature and Speed points).
    pub raw: u16,
    /// The Speed stat stage, -6..=6.
    pub stage: i8,
    /// Its ability, or NONE when the ability is suppressed (Gastro Acid, Neutralizing Gas).
    pub ability: AbilityId,
    /// Its item when the item acts (held, no Klutz, no Magic Room), else NONE.
    pub item: ItemId,
    /// Its non-volatile status.
    pub status: Status,
    /// The weather in effect (NONE under Cloud Nine or Air Lock).
    pub weather: Cond,
    /// The terrain in effect, or NONE.
    pub terrain: Cond,
    /// Tailwind is up on its side.
    pub tailwind: bool,
    /// Slow Start's counter is running.
    pub slow_start: bool,
    /// It has Unburden's volatile and holds no item.
    pub unburden: bool,
    /// Protosynthesis or Quark Drive is boosting its Speed.
    pub booster: bool,
}

/// Returns the effective speed of `x`, as the engine's `getStat('spe')` computes it: the stat stage
/// is applied first, then one chained 4096-based modifier (abilities, item, volatiles, Tailwind),
/// then the paralysis halving (skipped with Quick Feet). The result is capped at 10000. Trick
/// Room's reversal of the order is left to the caller.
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

/// Returns the Speed stat of `form` with the given nature and Speed points.
pub fn raw_speed(form: SpeciesId, nature: u8, points: u8) -> u16 {
    stat_from_points(form.data().base_stats[5], points, Stat::Spe, nature)
}

/// Abilities that change the turn order or a move's priority, or that give a speed the Battle
/// cannot follow. A candidate build with one of them passes every fact (`cand_range` returns None);
/// when our own active has one, or has Slow Start, the turn gives no fact. Neutralizing Gas, Cloud
/// Nine and Air Lock are listed because they change the other side's speed.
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

/// Bit flags of `SpeedFact::flags`.
pub mod ff {
    /// Tailwind was up on their side.
    pub const TAILWIND: u8 = 1 << 0;
    /// Their ability was suppressed (Gastro Acid, our Neutralizing Gas).
    pub const ABILITY_OFF: u8 = 1 << 1;
    /// Magic Room was up, so no item acted.
    pub const MAGIC_ROOM: u8 = 1 << 2;
    /// The fact is one-sided: our active was stopped before acting.
    pub const ONE_SIDED: u8 = 1 << 3;
}

/// One turn's order: whether the opposing active moved first or second, our effective speed at that
/// moment, and the context that acted on their speed at that moment.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct SpeedFact {
    /// The turn the fact comes from.
    pub turn: u16,
    /// Our active's effective speed.
    pub ours: u16,
    /// They moved first.
    pub first: bool,
    /// Their form at that moment.
    pub form: SpeciesId,
    /// Their ability as shown at that moment (None: not known).
    pub ability: Option<AbilityId>,
    /// Their Speed stat stage, -6..=6.
    pub stage: i8,
    /// Their non-volatile status.
    pub status: Status,
    /// Their item as far as the Battle knew it.
    pub item: ItemState,
    /// The weather in effect (NONE under a known Cloud Nine or Air Lock).
    pub weather: Cond,
    /// The terrain in effect, or NONE.
    pub terrain: Cond,
    /// `ff` bits.
    pub flags: u8,
}

/// Two-sided facts kept per opposing Pokemon; the oldest is dropped for a newer one.
pub const SPEED_SLOTS: usize = 4;
/// One-sided facts kept per opposing Pokemon; the oldest is dropped for a newer one.
pub const ONE_SLOTS: usize = 2;

/// `cant` reasons the engine writes at the stopped Pokemon's place in the turn order. Such a row
/// for our active after their move row shows that ours was slower (a one-sided fact).
pub const STOP_REASONS: [&str; 5] = ["flinch", "par", "slp", "frz", "attract"];

/// The first action a side took in the turn under way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum First {
    /// The side has not acted yet.
    #[default]
    None,
    /// A move row that may count towards a fact: its move and the `priority` the row showed.
    Move(MoveId, Option<i32>),
    /// Anything else (a switch, `cant`, a charge, a confusion self-hit, a called or special move).
    Other,
}

/// What the turn under way has shown so far about its order.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Pending {
    /// The turn number.
    pub turn: u16,
    /// Per side (own, opp): its first action row.
    pub first: [First; 2],
    /// The snapshot taken at the turn's first move row: their preview index and the fact, whose
    /// `first` says whether that move was theirs.
    pub snap: Option<(u8, SpeedFact)>,
    /// The turn gives no fact.
    pub dead: bool,
    /// Our active was stopped before acting, after their first (move) row: it fainted in their
    /// move's rows or could not move (`STOP_REASONS`). A one-sided fact may follow at the turn's
    /// end.
    pub held: bool,
    /// A row of ours corrected our recorded choice this turn (contracts/LIVE.md section 5, rule
    /// 31), so the turn gives no one-sided fact.
    pub corrected: bool,
}

/// The speed facts of one battle, per opposing Pokemon, and the state of the turn under way.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct SpeedFacts {
    /// Per opposing preview index, the two-sided facts, oldest first.
    pub mons: [[Option<SpeedFact>; SPEED_SLOTS]; 6],
    /// Per preview index (one bit each): a two-sided fact was dropped for a newer one.
    pub overflow: u8,
    /// Speed Swap was used: nothing more is recorded for the rest of the battle.
    pub swapped: bool,
    /// The turn under way.
    pub pend: Pending,
    /// Per opposing preview index, the one-sided facts (`ff::ONE_SIDED`), oldest first.
    pub ones: [[Option<SpeedFact>; ONE_SLOTS]; 6],
}

impl SpeedFacts {
    /// Iterates over the two-sided facts of preview index `i`, oldest first.
    pub fn of(&self, i: usize) -> impl Iterator<Item = &SpeedFact> {
        self.mons[i % 6].iter().flatten()
    }
    /// Returns the number of two-sided facts of preview index `i`.
    pub fn count(&self, i: usize) -> usize {
        self.of(i).count()
    }
    /// Iterates over the one-sided facts of preview index `i`, oldest first.
    pub fn ones_of(&self, i: usize) -> impl Iterator<Item = &SpeedFact> {
        self.ones[i % 6].iter().flatten()
    }
    /// Iterates over the two-sided facts of preview index `i`, followed by the one-sided ones when
    /// `one`.
    pub fn of_with(&self, i: usize, one: bool) -> impl Iterator<Item = &SpeedFact> {
        self.of(i).chain(self.ones[i % 6].iter().flatten().filter(move |_| one))
    }
    /// Appends a one-sided fact, dropping the oldest when the slots are full.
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
    /// Appends a two-sided fact; when the slots are full the oldest is dropped and `overflow` is
    /// marked.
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

/// Returns whether `mv` is a move whose place in the turn may not come from speed and table
/// priority alone: it has an extra action at the start of the turn (Counter, Focus Punch and
/// similar moves), its priority is set by the state (Grassy Glide), or it changes the queue (Round,
/// Instruct).
pub fn silent_move(mv: MoveId) -> bool {
    let h = mv.data().handlers;
    mv == moves::ROUND || mv == moves::INSTRUCT || h.contains(&"beforeTurnCallback") || h.contains(&"priorityChargeCallback") || h.contains(&"onModifyPriority")
}

/// Returns whether ability `ab` on the active of `side` is in effect: it cannot be suppressed, or
/// neither Gastro Acid nor the other side's Neutralizing Gas suppresses it.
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
    // The other side's Neutralizing Gas suppresses it when that ability is shown and is itself in
    // effect.
    let o = side.other();
    let gas = b.active(o).and_then(|w| b.mon(w).ability) == Some(abilities::NEUTRALIZINGGAS) && !vol(o, conds::GASTROACID) && b.side(o).active.transformed.is_none();
    !gas
}

/// Returns the weather in effect as far as the Battle shows: NONE while a shown Cloud Nine or Air
/// Lock is in effect.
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

/// Returns our active Pokemon's effective speed when the Battle gives it exactly and nothing of
/// ours other than speed can change the order. Returns None with an order-changing ability or item
/// (`PASS_ABILITIES`, Slow Start, Quick Claw), Unburden without its item, Transform, a fainted
/// active, a form whose stats need a nature and points that are not known, or an ability or item
/// that is not known.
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

/// Returns the opposing active's context now: its preview index and a fact with `ours` and `first`
/// left unset. Returns None when there is no opposing active, its form is not known, or its status
/// is not certain.
pub fn their_context(b: &Battle) -> Option<(u8, SpeedFact)> {
    let w = b.active(Side::Opp)?;
    let m = b.mon(w);
    // A silent Natural Cure may have ended its status, so its speed is not known.
    if m.status_maybe_cured {
        return None;
    }
    let a = &b.sides[1].active;
    let form = m.form.or(m.species)?;
    let mut flags = 0;
    if b.sides[1].conds[3].is_some() {
        flags |= ff::TAILWIND;
    }
    // Asked with NONE: the flag is set when any suppressible ability it could have is suppressed
    // (Gastro Acid, our Neutralizing Gas).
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

/// Returns whether any opposing Pokemon may have Illusion: its species can have it and no other
/// ability was shown (an unseen preview entry may be one). Fainted Pokemon count too, because what
/// a disguise showed (an item, moves) stays recorded on the Pokemon whose appearance it took.
pub fn illusion_possible(b: &Battle) -> bool {
    b.sides[1].team.iter().any(may_be_illusion)
}

/// Returns whether `m` may have Illusion: its species can have it and no other ability of its
/// species was shown. A shown ability its species cannot have does not rule Illusion out, because
/// it came from a disguise (for example a Regenerator heal read at the disguise's entry).
pub(crate) fn may_be_illusion(m: &MonState) -> bool {
    match m.species.or(m.preview) {
        Some(sp) => {
            let abs = &sp.data().abilities;
            abs.contains(&abilities::ILLUSION) && m.base_ability.map_or(true, |a| a == abilities::ILLUSION || !abs.contains(&a))
        }
        None => m.base_ability.map_or(true, |a| a == abilities::ILLUSION) && !m.seen,
    }
}

/// Returns whether no fact can come from the state now: Trick Room is up, either active is
/// transformed, Speed Swap was used, Illusion is possible, or the log is not clean (a gap, an
/// unread row, an anomaly).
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

/// Handles a `move` row of side `side`, before the row's effects are applied (called from
/// `Builder::mv`). `called` says the move was called by another move or an ability, `priority` is
/// the priority the row showed, and `choice_unknown` says our order this turn is not known. The
/// first plain move row of the turn takes the snapshot; the other side's first move row must have
/// the same priority.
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
        // The first move of the turn: the state now is the one the engine sorted the moves with.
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

/// Handles any other action row of side `side` (a switch in, `cant`, a charge, a confusion
/// self-hit): when it is the side's first action, the turn gives no fact.
pub fn on_action(b: &mut Battle, side: Side) {
    let s = side.idx();
    if b.speed.pend.first[s] == First::None {
        b.speed.pend.first[s] = First::Other;
        b.speed.pend.dead = true;
    }
}

/// Records that our active was stopped before acting (a `cant` row of `STOP_REASONS`, or it fainted
/// in their move's rows). After their first move row a one-sided fact may follow, provided our
/// moves pass `no_slower_move`; otherwise the stop counts as our first action and the turn gives no
/// fact.
fn stopped(b: &mut Battle) {
    let p = &mut b.speed.pend;
    if p.first[0] != First::None {
        return;
    }
    p.first[0] = First::Other;
    let theirs = p.first[1];
    // Held only when no move our stopped Pokemon has could have been ordered after theirs by
    // priority.
    let held = matches!(theirs, First::Move(m, _) if no_slower_move(b, m));
    if held {
        b.speed.pend.held = true;
    } else {
        b.speed.pend.dead = true;
    }
}

/// Records that a row of ours corrected our recorded choice (contracts/LIVE.md section 5, rule 31):
/// the turn gives no one-sided fact.
pub fn on_correction(b: &mut Battle) {
    b.speed.pend.corrected = true;
}

/// Returns whether our recorded choice `mv` would have moved in the same priority bracket as their
/// move `theirs`: it is a plain move (not a `silent_move`) of the same table priority.
pub fn plain_own(mv: Option<MoveId>, theirs: MoveId) -> bool {
    mv.map_or(false, |m| !m.is_none() && !silent_move(m) && m.data().priority == theirs.data().priority)
}

/// Returns whether no move our active has could have been ordered after their move `theirs` for a
/// reason other than speed: none has a lower table priority and none is a `silent_move`. A stopped
/// turn shows no move of ours, so no row can put a mis-recorded choice right (contracts/LIVE.md
/// section 5, rule 31). With this guarantee, whatever we chose either moved first (and its row
/// would show it) or tied their move's priority, so the order came from speed. Returns false when
/// we have no active or its set lists no move.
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

/// Silences the turn under way: a row showed that its order may not come from speed (Quick Claw,
/// Quick Draw, Encore starting, a Mega Evolution from an order-changing ability).
pub fn on_order_row(b: &mut Battle) {
    b.speed.pend.dead = true;
}

/// Reads event `e` before the Builder applies it: switches, charges and `cant` rows as first
/// actions, our active being stopped before it acts, Quick Claw and Quick Draw rows, Encore
/// starting, and Mega Evolutions from an order-changing ability.
pub fn before_event(b: &mut Battle, e: &Event) {
    match e {
        // A lead's entry (also written under turn 1) is not an action: an entry counts only when
        // the side already had an active.
        Event::Enter { who, .. } if b.side(who.side).active.slot.is_some() => on_action(b, who.side),
        Event::Prepare { who, .. } | Event::Withdraw { who, pivot: false } => on_action(b, who.side),
        Event::Cant { who: Some(m), reason } if m.side == Side::Own && STOP_REASONS.contains(&reason.as_str()) => stopped(b),
        Event::Cant { who: Some(m), .. } => on_action(b, m.side),
        // Our active fainted in their move's rows before it acted.
        Event::Faint { who } if who.side == Side::Own && b.active(Side::Own).map_or(false, |w| b.mon(w).species.map_or(false, |sp| sp.id() == who.mon)) => {
            let theirs = matches!(b.ctx.last_move, Some((u, ..)) if u.side == Side::Opp) && !b.ctx.residual && !b.ctx.delayed;
            if theirs {
                stopped(b);
            }
        }
        Event::Item { item, .. } if item == "quickclaw" => on_order_row(b),
        Event::Ability { ability, .. } if ability == "quickdraw" => on_order_row(b),
        // Encore replaces a queued move mid-turn, and the new move's priority and place are set
        // again.
        Event::Volatile { effect, .. } if effect == "encore" => on_order_row(b),
        // A Mega Evolution this turn: the order was fixed with the ability held before it (Stall,
        // Prankster, Gale Wings and so on). When that ability (ours, or theirs when shown) changes
        // the order, the turn is silenced.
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

/// Handles a `turn` event for turn `n`, before the Builder moves to it. The fact of the turn that
/// ended is kept when both sides' first action was a plain move, nothing silenced the turn and the
/// battle is clean; a one-sided fact is kept under the conditions in the module documentation. The
/// pending state is then reset for turn `n`.
pub fn at_turn(b: &mut Battle, n: u16) {
    let p = b.speed.pend;
    let both = matches!(p.first, [First::Move(..), First::Move(..)]);
    let clean = !b.incomplete && b.gaps == 0 && b.unread == 0 && b.anomalies == 0;
    if let (Some((i, f)), true, true, false, true) = (p.snap, both, clean, p.dead, n > p.turn) {
        b.speed.push(i as usize, f);
    }
    // One-sided fact: their plain move came first and our active was stopped before acting.
    if let (Some((i, mut f)), [First::Other, First::Move(theirs, _)], true, false, true, true, false) = (p.snap, p.first, clean, p.dead, n > p.turn, p.held, p.corrected) {
        if f.first && b.ctx.own_switch.is_none() && plain_own(b.ctx.own_choice, theirs) {
            f.flags |= ff::ONE_SIDED;
            b.speed.push_one(i as usize, f);
        }
    }
    b.speed.pend = Pending { turn: n, ..Pending::default() };
}

/// Returns the closed interval `(lo, hi)` of the effective speed a candidate build has in the
/// context of fact `f`. The candidate is given by its nature, Speed points, the ability it was
/// brought with and its item. Returns None when the candidate passes whatever the order: it has an
/// ability or item that changes the order or gives a speed the context does not fix
/// (`PASS_ABILITIES`, Quick Claw). Uncertain modifiers are taken both ways, which widens the
/// interval: Unburden after its item went, Slow Start, and Quick Feet (a status may have ended
/// before the move).
pub fn cand_range(f: &SpeedFact, nature: u8, points: u8, ability: AbilityId, item: ItemId) -> Option<(u32, u32)> {
    // The ability it had at the fact: the one shown, else a Mega form's own ability, else the
    // build's.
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

/// Returns whether the order of fact `f` rules out a candidate with speed interval `range`: they
/// moved first while surely slower than us, or second while surely faster. A possible speed tie
/// never rules a candidate out.
pub fn contradicts(f: &SpeedFact, range: Option<(u32, u32)>) -> bool {
    match range {
        None => false,
        Some((lo, hi)) => {
            let ours = f.ours as u32;
            (f.first && hi < ours) || (!f.first && lo > ours)
        }
    }
}

/// Returns whether the order of fact `f` is explained, for a candidate with speed interval `range`,
/// only by a speed tie it won (they moved first while at best as fast as us) or lost (they moved
/// second while at best as slow). Such a fact is not a contradiction (`contradicts`), but it needed
/// the engine's random tie-break to fall one way; `env::speedfix::ties` counts these.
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

    /// A `SpeedIn` with raw speed `raw` and no modifier.
    fn base(raw: u16) -> SpeedIn {
        SpeedIn { raw, stage: 0, ability: AbilityId::NONE, item: ItemId::NONE, status: Status::None, weather: Cond::NONE, terrain: Cond::NONE, tailwind: false, slow_start: false, unburden: false, booster: false }
    }

    /// `speed` applies each modifier of the chain, with the engine's rounding and the 10000 cap.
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

    /// A fact against a Garchomp with no modifier in its context.
    fn fact(first: bool, ours: u16) -> SpeedFact {
        SpeedFact { ours, first, form: SpeciesId::from_id("garchomp").unwrap(), ..SpeedFact::default() }
    }

    /// `cand_range`, `contradicts` and `tied` on plain builds, items that do or do not act, and
    /// builds that pass.
    #[test]
    fn order() {
        let serious = nature_from_id("serious").unwrap();
        let jolly = nature_from_id("jolly").unwrap();
        // Garchomp has base Speed 102: 122 with a neutral nature and 0 points, 169 with Jolly and
        // 32.
        assert_eq!(raw_speed(SpeciesId::from_id("garchomp").unwrap(), serious, 0), 122);
        assert_eq!(raw_speed(SpeciesId::from_id("garchomp").unwrap(), jolly, 32), 169);
        let slow = cand_range(&fact(true, 150), serious, 0, abilities::ROUGHSKIN, ItemId::NONE);
        let fast = cand_range(&fact(true, 150), jolly, 32, abilities::ROUGHSKIN, ItemId::NONE);
        assert_eq!(slow, Some((122, 122)));
        // They moved first: the slow build is ruled out and the fast one stays.
        assert!(contradicts(&fact(true, 150), slow));
        assert!(!contradicts(&fact(true, 150), fast));
        // They moved second: the fast build is ruled out.
        assert!(contradicts(&fact(false, 150), fast));
        assert!(!contradicts(&fact(false, 150), slow));
        // A tie rules nothing out but is reported as a tie, whichever side moved first; a build
        // that is strictly faster or slower is not a tie.
        assert!(!contradicts(&fact(true, 122), slow) && !contradicts(&fact(false, 122), slow));
        assert!(tied(&fact(true, 122), slow) && tied(&fact(false, 122), slow));
        assert!(!tied(&fact(true, 150), fast) && !tied(&fact(false, 150), slow) && !tied(&fact(true, 150), slow));
        // A Choice Scarf makes the slow build fast enough; under Magic Room, or once it is gone, it
        // does not act.
        let scarf = cand_range(&fact(true, 150), serious, 0, abilities::ROUGHSKIN, items::CHOICESCARF);
        assert_eq!(scarf, Some((183, 183)));
        let room = SpeedFact { flags: ff::MAGIC_ROOM, ..fact(true, 150) };
        assert_eq!(cand_range(&room, serious, 0, abilities::ROUGHSKIN, items::CHOICESCARF), Some((122, 122)));
        let gone = SpeedFact { item: ItemState::Gone(Some(items::CHOICESCARF)), ..fact(true, 150) };
        assert_eq!(cand_range(&gone, serious, 0, abilities::ROUGHSKIN, items::CHOICESCARF), Some((122, 122)));
        // A build with an order-changing ability or Quick Claw passes.
        assert_eq!(cand_range(&fact(true, 150), serious, 0, abilities::PRANKSTER, ItemId::NONE), None);
        assert_eq!(cand_range(&fact(true, 150), serious, 0, abilities::ROUGHSKIN, items::QUICKCLAW), None);
    }

    /// Modifiers that may or may not apply widen the interval; a suppressed ability does not act.
    #[test]
    fn uncertain_both_ways() {
        let serious = nature_from_id("serious").unwrap();
        // Unburden after its item went: the interval covers the speed with and without the
        // doubling.
        let f = SpeedFact { item: ItemState::Gone(None), ..fact(true, 200) };
        assert_eq!(cand_range(&f, serious, 0, abilities::UNBURDEN, ItemId::NONE), Some((122, 244)));
        // Quick Feet with paralysis shown: the interval covers no status (x1) and a status (x1.5).
        let f = SpeedFact { status: Status::Par, ..fact(true, 200) };
        assert_eq!(cand_range(&f, serious, 0, abilities::QUICKFEET, ItemId::NONE), Some((122, 183)));
        // A suppressed weather ability does nothing; a Mega form's own ability replaces the
        // build's.
        let f = SpeedFact { weather: conds::RAINDANCE, flags: ff::ABILITY_OFF, ..fact(true, 200) };
        assert_eq!(cand_range(&f, serious, 0, abilities::SWIFTSWIM, ItemId::NONE), Some((122, 122)));
        let sw = SpeciesId::from_id("swampertmega").unwrap();
        let f = SpeedFact { form: sw, weather: conds::RAINDANCE, ..fact(true, 200) };
        let raw = raw_speed(sw, serious, 0) as u32;
        assert_eq!(cand_range(&f, serious, 0, abilities::TORRENT, items::SWAMPERTITE), Some((raw * 2, raw * 2)));
    }
}
