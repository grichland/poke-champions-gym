//! What the engine keeps of each Pokémon, each side and the battle that the lines show or let one count:
//! PP charged and the Pressure holders a charge was aimed at, moves used since it came in, its last move and
//! target location, its move actions, items used or eaten, faints, Showdown's party order and the move counter.
//! Nothing here depends on a build: a charge keeps the foes it was aimed at, and the builder counts Pressure
//! from the sheets.

use super::*;
use cg_engine::sim::abilities::{abb, abf};
use cg_engine::sim::state::{MoveResult, MAX_ATTACKS};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Why a move action's target location is not known from its line.
pub enum TlocUnknown {
    /// The log did not show it (`TLOC_NOT_SHOWN`).
    NotShown,
    /// The engine drew it among two foes (`TLOC_DRAWN`).
    Drawn,
}

/// A target location taken as the first foe, with the abilities on the sheets of the Pokémon standing then:
/// with Stalwart or Propeller Tail among them the engine draws it instead, giving `alt` (None: drawn among two).
/// A drawn location is also shown when the user keeps its target (Stalwart, Propeller Tail): its line names
/// the Pokémon at the location drawn (`shown`, when the line surely does), with the user's ability (`user`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TlocWatch {
    pub abs: Vec<AbNow>,
    pub alt: Option<i8>,
    pub shown: Option<i8>,
    pub user: Option<AbNow>,
    /// A line of the move left the location drawn unshown because a commanding Pokémon stood on the foe side.
    pub commanding: bool,
}

/// What a hit on a Substitute took: all of a Substitute not hit before (full when made), or not shown (with the
/// holder, whose Substitute's HP bounds it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SubDealt {
    Full((u8, u8)),
    Unknown((u8, u8)),
}

/// HP a hit took, as the lines show it: the Pokémon hit, and its HP before and after with the colour letters
/// of a percent log, in the record's scale (`max`; 0 for a hit a line showed took nothing). The builder turns
/// it into engine HP: the difference of the HP before and after, filled where the log shows a percent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Dealt {
    pub of: (u8, u8),
    pub before: u16,
    pub before_color: Option<char>,
    pub after: u16,
    pub after_color: Option<char>,
    pub max: u16,
}

/// A hit taken from a move (the engine's attackedBy entry).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hit {
    /// The attacker (side, roster index) and its position then.
    pub source: (u8, u8),
    pub pos: u8,
    /// HP lost to the last hit (none for a status move)
    pub damage: Dealt,
    pub numeric: bool,
    pub this_turn: bool,
}

/// One target of the running move: HP lost to its last hit, damage lines, the hit count shown, whether the
/// move did not land on it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Aimed {
    pub m: (u8, u8),
    pub dealt: Dealt,
    pub lines: u8,
    pub count: Option<u8>,
    pub off: bool,
    /// The move healed it (Pollen Puff on the ally).
    pub healed: bool,
}

/// What a move's lines have shown so far: targets hit, missed or immune, protected, a failure.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tally {
    pub user: (u8, u8),
    pub mv: MoveId,
    pub hits: u8,
    pub misses: u8,
    pub protected: u8,
    pub fail: bool,
    pub targets: Vec<Aimed>,
    /// A move action's own use (not a locked or called one).
    pub fresh: bool,
    /// A target took the hit with no HP line (a substitute, Disguise, Ice Face).
    pub touched: bool,
    /// The move failed in a handler that returns no failure (its own `-fail` line naming it: Teatime, Burn Up).
    pub null_fail: bool,
    /// A failure on the user read as a Substitute's block of the hidden target.
    pub sub_read: bool,
    /// The user's stall count was started or extended by this move.
    pub stalled: bool,
    /// Its line was tagged as a spread.
    pub spread: bool,
    /// Heal lines of the move on a target (Life Dew's on the ally).
    pub healed: u8,
    /// The Pokémon the move's own boost lines changed, and those only shown at their limit.
    pub boosted: Vec<(u8, u8)>,
    pub capped: Vec<(u8, u8)>,
    /// The Pokémon the move's lines named (a status move that landed on a target shows a line for it).
    pub named: Vec<(u8, u8)>,
    /// Targets a line showed the hit took nothing from (Disguise, Ice Face).
    pub nothing: Vec<(u8, u8)>,
    /// Targets whose Substitute took the hit.
    pub subbed: Vec<(u8, u8)>,
    /// The user lost HP to the move's cost after its hits (recoil, Life Orb, a crash): a faint from it comes
    /// after the move's result is set.
    pub cost_after: bool,
    /// The user's volatile count at the move's first hit: its own effects come before those of the hit.
    pub vols_at_hit: Option<usize>,
    /// Plain failures on the user of a move at every adjacent Pokémon: each may be one target's.
    pub fail_one: u8,
    /// The Pokémon the move's lines named other than for no effect (an end, a failure).
    pub started: Vec<(u8, u8)>,
    /// A target's Mirror Armor sent the drops back.
    pub mirror_armor: bool,
}

/// A spread move's plain failures on its user were its targets' own, and a line told of its effect on another
/// target: the move landed there.
fn partial(t: &Tally) -> bool {
    t.fail_one > 0 && (t.fail_one as usize) < t.targets.len() && t.targets.iter().any(|a| !a.off && t.started.contains(&a.m))
}

/// A rampage move: it locks its user in (Outrage).
pub fn rampage(mv: MoveId) -> bool {
    mv.data().self_effect.map_or(false, |s| s.volatile_status == conds::LOCKEDMOVE)
}

/// PP taken from a move slot by one use: `base` for the use itself, one more for each foe in `against` with
/// Pressure; a fixed loss (Spite) has no foes and marks nothing used.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Charge {
    pub mv: MoveId,
    pub base: u8,
    /// The abilities of the foes the use was aimed at, when it was made (the Pressure candidates).
    pub against: Vec<AbNow>,
    /// The abilities of the foes standing when the log did not show the target of a move that chooses one.
    pub unseen: Vec<AbNow>,
    /// A Leppa Berry's PP given back to the slot, with the eater's ability (Ripen doubles it).
    pub restore: Option<AbNow>,
    /// A move action with no target shown other than the first move since it came in, out of Magic Room: the
    /// item it held then; with a Choice item it failed before its PP was taken (the Choice lock).
    pub lock_fail: Option<ItemState>,
    /// The slot is marked used (a use, not a loss).
    pub marks_used: bool,
    /// The stint on the field it was made in (`MonTrack::entries`).
    pub entry: u32,
    /// Made while transformed (it charges the copied move).
    pub transformed: bool,
}

/// A Trick or Switcheroo whose target the log did not show: (Pokémon, its item order then) for the user and
/// for each Pokémon it could have been aimed at, and the effect order when it was used (an order above it was
/// made after it).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrickUnseen {
    pub user: ((u8, u8), u32),
    pub cands: Vec<((u8, u8), u32)>,
    pub at: u32,
}

/// An item used by a Pokémon with no HP left beside an ally that may have Symbiosis: the ally's item is taken
/// and put back with no order when the ability is Symbiosis. The ally, its item order then and its ability.
#[derive(Clone, Debug, PartialEq)]
pub struct SymbiosisBack {
    pub holder: (u8, u8),
    pub stamp: u32,
    pub ab: AbNow,
}

/// An ability as the record knows it: named, or the one on a Pokémon's sheet, which the builder reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AbNow {
    Is(AbilityId),
    Sheet((u8, u8)),
}

/// Types as a line set them: up to two types and the added type.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TypeSet {
    pub types: [Type; 2],
    pub n: u8,
    pub added: Type,
}

impl TypeSet {
    /// The types of a form, with no added type.
    pub fn of(sp: SpeciesId) -> TypeSet {
        let t = sp.data().types;
        TypeSet { types: t, n: if t[1] == Type::Typeless { 1 } else { 2 }, added: Type::Typeless }
    }
}

/// What the type of a move used depends on, at the time of the use: the user's ability, item, form and types,
/// the weather and terrain, Electrify on the user, Gravity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UsedCtx {
    pub ability: AbNow,
    pub item: ItemState,
    pub form: SpeciesId,
    pub types: TypeSet,
    pub weather: Option<Cond>,
    pub terrain: Option<Cond>,
    pub electrified: bool,
    pub gravity: bool,
    /// A Pokémon on the field whose ability stops the weather's effects (Cloud Nine, Air Lock) was shown.
    pub no_weather: bool,
}

/// What Transform copied from its target at the time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Xform {
    pub into: (u8, u8),
    pub form: SpeciesId,
    pub types: TypeSet,
    pub ability: AbNow,
    pub times_attacked: u8,
}

#[derive(Clone, Debug, Default, PartialEq)]
/// What the engine keeps of one Pokémon that the lines show or let one count.
pub struct MonTrack {
    pub charges: Vec<Charge>,
    /// The charges made after this record (filled in from the whole log).
    pub charges_later: Vec<Charge>,
    /// Its ability now, when a line changed or showed it since it came in (None: its own).
    pub ab_now: Option<AbNow>,
    /// Its ability changed since it came in (its ability state started again).
    pub ab_changed: bool,
    /// The changed ability it held when it last left the field.
    pub ab_gone: Option<AbNow>,
    /// Ability-state bits the lines show (`abf`), kept off the field until it comes in again.
    pub ab_flags: u8,
    /// Once-per-battle ability bits the lines show (`abb`).
    pub ab_battle: u8,
    /// The ability state's number the lines show (Supreme Overlord's fallen, Slow Start's turns left).
    pub ab_data: i16,
    /// Slow Start's count runs
    pub slow: bool,
    /// A move's damage whose after-hit step has not run for it (Berserk's check waits), with its ability then.
    pub pend: Option<AbNow>,
    /// The form it returns to on switching, when a lasting form change was shown.
    pub base_form: Option<SpeciesId>,
    /// Its types since it came in or changed form, when a line changed them.
    pub types: Option<TypeSet>,
    /// Transform's copy while it is transformed
    pub xform: Option<Xform>,
    /// The number of charges made before its last Transform, and the stint it was in (its own move slots were
    /// kept then).
    pub xform_charges: Option<usize>,
    pub xform_entry: u32,
    /// The toxic counter; the residual ticked it; the status came during this residual.
    pub tox: u8,
    pub tox_ticked: bool,
    pub status_late: bool,
    /// Its status when it fainted, kept while it stands fainted at its position.
    pub faint_status: Status,
    /// The sleep or freeze it fainted in: its turn count stays until a new status is set.
    pub faint_time: Status,
    /// Times it came in.
    pub entries: u32,
    /// Times its stats were set again from its form: each entry and each form change.
    pub stat_sets: u32,
    /// The record as it came in, when its speed was set then (a switch other than a drag) and not since.
    pub speed_in: Option<std::sync::Arc<DBattle>>,
    /// The move of its last move action that got past its checks, since it came in.
    pub last_move: Option<MoveId>,
    /// The last move it used (called ones too), since it came in, and what its type depended on then.
    pub last_used: Option<MoveId>,
    pub used_ctx: Option<UsedCtx>,
    /// The first move it used since it came in (a Choice item's lock).
    pub first_used: Option<MoveId>,
    /// Its move action this turn.
    pub this_turn: Option<MoveId>,
    /// The target location of its last move action (None: none yet, or not shown).
    pub tloc: Option<i8>,
    /// Its last move action's target location is unknown: not shown, or drawn at random.
    pub tloc_unknown: Option<TlocUnknown>,
    /// Its hidden target location was used again by a later locked or instructed move line.
    pub tloc_kept: bool,
    /// What makes its last move action's target location depend on the sheets.
    pub tloc_watch: TlocWatch,
    /// The location put in for a hidden one: the first foe standing when it was hidden, in the log's frame.
    pub tloc_fill: i8,
    /// A charging move called by another move: its locked turn fires at a foe drawn at the call.
    pub called_charge: bool,
    /// Each target location not shown is numbered; those a later locked line of the move settled, with the
    /// value (filled in from the whole log).
    pub tloc_ep: u32,
    pub tloc_settled: Vec<(u32, i8)>,
    /// The last move line settled a location (true: one not shown; false: one drawn), which a redirection
    /// after the line takes back.
    pub tloc_settled_now: Option<bool>,
    /// Move actions tried since it came in.
    pub actions: u16,
    /// Its action of this turn has begun.
    pub acted: bool,
    /// It revived a Pokémon with Revival Blessing since it came in (the move stays as its switch flag's move).
    pub revived: bool,
    /// Hit this turn by a move that always flinches (Fake Out), by this Pokémon: a flinch unless the build
    /// stops it (Inner Focus, Shield Dust).
    pub sure_flinch: Option<((u8, u8), u32)>,
    /// The first Pokémon that hurt it this turn with a move that can flinch, and the turn.
    pub flinch_hit: Option<((u8, u8), u32)>,
    /// A charging move fired this turn: its two-turn state stays until the turn's residual (the turn, its
    /// index among the volatiles, the state).
    pub fired: Option<(u32, usize, VolRecord)>,
    /// Revived at the position it fainted at, with no replace since: the engine keeps it there, not active.
    pub inactive: bool,
    /// Turns begun on the field since it came in.
    pub turns: u16,
    /// A turn has begun since it came in (the engine's newly switched, negated).
    pub settled: bool,
    /// It last left the field alive.
    pub called_back: bool,
    /// It fainted (and was not revived since).
    pub fainted_ever: bool,
    pub ate_berry: bool,
    /// Its substitute has taken a hit since it was made.
    pub sub_hit: bool,
    /// Times it fell asleep, its ability at each attempt to move in this sleep (Early Bird counts twice), the
    /// sleep came from Rest.
    pub sleep_ep: u32,
    pub sleep_tries: Vec<AbNow>,
    pub sleep_rest: bool,
    /// Rest's sleep was cured at once (a Lum Berry): the engine keeps Rest's three turns until the next status
    pub rest_cured: bool,
    /// A line showed it will survive the next hit at one HP (Endure, Sturdy, Focus Sash or Band).
    pub endure_next: bool,
    /// Its HP is exactly one: it survived a hit so.
    pub one_hp: bool,
    /// The Berry Cud Chew would eat again and its count (as the engine keeps them), and whether it was eaten in
    /// this turn's residual.
    pub cud: Option<(ItemId, i8, bool)>,
    /// Cud Chew showed it eats its Berry again (the next eat line)
    pub cud_eat: bool,
    /// Each sleep that ended with the wake line, with its attempts up to the waking one (filled in from the whole log).
    pub wakes: Vec<(u32, Vec<AbNow>)>,
    /// Attempts to move while frozen.
    pub frz_tries: u8,
    /// The item it last used or ate.
    pub last_item: Option<ItemId>,
    /// It used or ate an item, had a stat raised, had one lowered, this turn while on the field.
    pub used_item: bool,
    pub raised: bool,
    pub lowered: bool,
    /// The turn it fainted.
    pub faint_turn: Option<u32>,
    /// Its move's result this turn and last turn.
    pub this_result: MoveResult,
    pub last_result: MoveResult,
    /// That result came from a failure on the user read as a Substitute's block of a hidden target.
    pub this_sub_read: bool,
    pub last_sub_read: bool,
    /// Hits taken from moves while on the field (the last few, as the engine keeps them).
    pub attacked: Vec<Hit>,
    /// Hits taken since it came in (Rage Fist).
    pub times_attacked: u8,
    /// HP its last move took from a target
    pub last_damage: Dealt,
    /// Its last hit landed on a Substitute: the HP the Substitute lost is not shown.
    pub sub_dealt: Option<SubDealt>,
    /// Its HP after the last damage this turn (the HP after of that hit).
    pub hurt: Option<Dealt>,
    /// The engine's effect order of its ability and its item (its place in `BattleTrack::order`; 0 none).
    pub ab_order: u32,
    pub item_order: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
/// What the engine keeps of one side that the lines show or let one count.
pub struct SideTrack {
    /// Roster indexes in Showdown's party order (the actives first; a switch swaps two).
    pub order: Vec<u8>,
    /// A Pokémon of the side fainted this turn, and last turn.
    pub faint_this: bool,
    pub faint_last: bool,
    pub faints: u8,
    /// The effect order of each side condition.
    pub cond_orders: Vec<(Cond, u32)>,
    /// The Pokémon whose move set each side condition.
    pub cond_by: Vec<(Cond, Option<(u8, u8)>)>,
    /// The setter's item as the record showed it when each side condition started (an extending item counts then).
    pub cond_item: Vec<(Cond, ItemState)>,
}

/// A move action still queued at a replace in the middle of a turn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MidAct {
    /// Side and roster index.
    pub m: (u8, u8),
    /// Its position at the turn start.
    pub pos: u8,
    /// What the log shows of its choice.
    pub choice: crate::follow::Choice,
    /// A later line of the turn shows its action begin.
    pub acted: bool,
    /// Quick Claw or Quick Draw showed at the turn start
    pub quick: bool,
    /// The Pokémon at each position at the turn start, by side.
    pub at: [[Option<u8>; 2]; 2],
}

#[derive(Clone, Debug, Default, PartialEq)]
/// What the engine keeps of the battle as a whole that the lines show or let one count.
pub struct BattleTrack {
    /// Trick and Switcheroo with their target not shown: the user and the Pokémon standing it could have aimed
    /// at, each with its item order then (a failed swap puts the items back with no order)
    pub tricks: Vec<TrickUnseen>,
    /// Symbiosis tries that could not give the item (see `SymbiosisBack`)
    pub symbiosis_back: Vec<SymbiosisBack>,
    /// The line before was an ability's activation or Uproar (a sleep cured by it is not a wake).
    pub no_wake: bool,
    /// The engine's count of moves begun (each move action and each use of a move).
    pub uid: u32,
    /// The last move used that finished as an action's (Copycat's).
    pub last_move: Option<MoveId>,
    /// The Pokémon whose move action is running, and whether that action was an instructed one (its own
    /// action that follows is a new one).
    pub actor: Option<(u8, u8)>,
    pub actor_instructed: bool,
    /// The user and the target of the last foreseen attack that hit (the engine keeps them as the active Pokémon
    /// until the next move begins).
    pub future_hit: Option<((u8, u8), (u8, u8))>,
    /// The hit entry of a foreseen attack, written again after the faint it caused.
    pub future_entry: Option<((u8, u8), Hit)>,
    /// A move has begun in the game (before one, the engine's active target is still its first value).
    pub moved_once: bool,
    /// The engine's effect order counter (only ranks matter).
    pub order: u32,
    /// The outcome of the move running.
    pub tally: Option<Tally>,
    /// The Pokémon that set the weather and the terrain.
    pub weather_by: Option<(u8, u8)>,
    pub terrain_by: Option<(u8, u8)>,
    /// The setters' items as the record showed them when the weather and the terrain started.
    pub weather_item: ItemState,
    pub terrain_item: ItemState,
    /// Guard Split, Power Split and Speed Swap in order: the move, then the user and the target, each with its count
    /// of stat sets and its form then
    pub splits: Vec<(MoveId, ((u8, u8), u32, SpeciesId), ((u8, u8), u32, SpeciesId))>,
    /// The last volatile numbered.
    pub vol_ep: u32,
    /// The Pokémon whose charging move showed its first turn in the running move.
    pub charging: Option<(u8, u8)>,
    /// A move line with no target taken by an ability (Lightning Rod, Storm Drain) before its charge line: the
    /// user and the Pokémon that took it.
    pub charge_taken: Option<((u8, u8), (u8, u8))>,
    /// The Metronome item's state before the running move's use counted (a charge turn does not count).
    pub metronome_before: Option<((u8, u8), VolRecord)>,
    /// The record when the engine last set the speeds (a decision's choices, each move action, the residual).
    pub speed_rec: Option<std::sync::Arc<DBattle>>,
    /// At a replace in the middle of a turn: its number among the queues below.
    pub mid_id: Option<u32>,
    /// The move actions still queued at each replace in the middle of a turn, by its number; filled in once the
    /// turn is read (the record at the replace gets its own from the whole log).
    pub mid_queues: Vec<(u32, Vec<MidAct>)>,
    /// The drawn number of each volatile whose end was read: (its number, the number, whether it is only the
    /// smallest the log has not ruled out); filled in from the whole log.
    pub drawn: Vec<(u32, i8, bool)>,
    /// Each lock begun or extended by a use while its user was confused whose end no line shows: its number and
    /// why (`LOCK_NEXT_STOPPED`, `LOCK_GONE_FIRST`); filled in from the whole log.
    pub lock_open: Vec<(u32, u8)>,
    /// Each Pokémon that a later line shows flinched, with the turn; filled in from the whole log.
    pub flinched: Vec<((u8, u8), u32)>,
    /// Pokémon to leave the field in the middle of the turn, with the move that sends them (none for an item
    /// or an ability)
    pub leaving: Vec<((u8, u8), MoveId)>,
    /// Pokémon that fainted this turn after their pivot move set its switch flag, with the move (the flag's
    /// move stays on the fainted until it is replaced)
    pub fainted_pivots: Vec<((u8, u8), MoveId)>,
    /// The conditions on a position (Wish, Future Sight, Healing Wish, Revival Blessing), in the order set.
    pub slots: Vec<SlotRec>,
    /// The holder of Toxic Debris that just activated (the Toxic Spikes that follow are caused by it).
    pub debris: Option<(u8, u8)>,
    /// The rooms whose handlers ran on a Pokémon since they started (Gravity and Wonder Room run at each move).
    pub room_used: Vec<Cond>,
    /// At the turn's start: the Pokémon standing with HP at each position, and their abilities (the actions
    /// are resolved then).
    pub turn_alive: [[bool; 2]; 2],
    pub turn_abs: Vec<AbNow>,
    /// At the turn's start: the roster index standing with HP at each position.
    pub turn_at: [[Option<u8>; 2]; 2],
    /// At the turn's start: the position holds a commanding Tatsugiri (never a drawn target).
    pub turn_commanding: [[bool; 2]; 2],
    /// At the turn's start: the Pokémon standing that were Ghost types (a Curse's target is resolved then).
    pub turn_ghosts: Vec<(u8, u8)>,
}

/// A condition on a position: its side and position, the Pokémon that set it and the turn it was set in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlotRec {
    pub side: u8,
    pub pos: u8,
    pub c: Cond,
    pub src: (u8, u8),
    pub since: u32,
}

/// The condition a move sets on a position, and whether it is the target's position (else the user's).
pub fn slot_cond_of(mv: MoveId) -> Option<(Cond, bool)> {
    match mv {
        m if m == moves::WISH => Some((conds::WISH, false)),
        m if m == moves::HEALINGWISH => Some((conds::HEALINGWISH, false)),
        m if m == moves::REVIVALBLESSING => Some((conds::REVIVALBLESSING, false)),
        m if m == moves::FUTURESIGHT => Some((conds::FUTUREMOVE, true)),
        _ => None,
    }
}

impl Follower {
    pub(super) fn t_next_order(&mut self) -> u32 {
        self.battle.t.order += 1;
        self.battle.t.order
    }

    /// The ability of a Pokémon on the field starts again (a new ability, Mega Evolution, Transform).
    pub(super) fn t_new_ability(&mut self, m: (u8, u8)) {
        // a Pokémon that is not active (revived where it fainted) gets no order
        if self.rec(m).t.inactive {
            self.rec(m).t.ab_order = 0;
            return;
        }
        let o = self.t_next_order();
        self.rec(m).t.ab_order = o;
    }

    /// The ability of `m` now, as the record knows it.
    pub(super) fn t_ab_of(&self, m: (u8, u8)) -> AbNow {
        self.battle.sides[m.0 as usize].mons[m.1 as usize].t.ab_now.unwrap_or(self.t_own(m))
    }

    /// The ability of a foe a use is aimed at, as Pressure sees it: none while Gastro Acid suppresses it.
    pub(super) fn t_pressure_ab(&self, m: (u8, u8)) -> AbNow {
        if self.battle.sides[m.0 as usize].mons[m.1 as usize].volatiles.iter().any(|v| v.c == conds::GASTROACID) {
            return AbNow::Is(AbilityId::NONE);
        }
        self.t_ab_of(m)
    }

    /// The own ability of `m`: its Mega form's or a lasting form's (Disguise's and Ice Face's keep theirs),
    /// else its sheet's.
    pub(super) fn t_own(&self, m: (u8, u8)) -> AbNow {
        let r = &self.battle.sides[m.0 as usize].mons[m.1 as usize];
        let form = if r.mega { Some(r.t.base_form.unwrap_or(r.form)) } else { r.t.base_form };
        match form {
            Some(f) if r.mega || !matches!(f.id(), "mimikyubusted" | "eiscue" | "eiscuenoice") => AbNow::Is(f.data().abilities[0]),
            _ => AbNow::Sheet(m),
        }
    }

    /// `m`'s ability changed to `a`: its ability state starts again.
    pub(super) fn t_ab_change(&mut self, m: (u8, u8), a: AbNow) {
        let t = &mut self.rec(m).t;
        t.ab_now = Some(a);
        t.ab_changed = true;
        t.ab_flags = 0;
        t.ab_data = 0;
        t.cud = None;
        t.slow = false;
        t.pend = None;
        // Unburden's state ends with its ability, and a new Unburden starts none for an item lost before
        self.rec(m).volatiles.retain(|v| !(v.c == conds::UNBURDEN && v.if_ability == abilities::UNBURDEN));
        self.t_new_ability(m);
    }

    /// A line showed `m`'s ability.
    pub(super) fn t_ab_shown(&mut self, m: (u8, u8), a: AbilityId) {
        self.s_ability(m, a);
        let faints = self.battle.sides[m.0 as usize].t.faints;
        let t = &mut self.rec(m).t;
        let as_one = matches!(t.ab_now, Some(AbNow::Is(x)) if x == abilities::ASONEGLASTRIER || x == abilities::ASONESPECTRIER);
        match a {
            abilities::UNNERVE | abilities::ASONEGLASTRIER | abilities::ASONESPECTRIER => t.ab_flags |= abf::UNNERVED,
            abilities::SUPERSWEETSYRUP => t.ab_battle |= abb::SYRUP,
            abilities::BATTLEBOND => t.ab_battle |= abb::BOND,
            abilities::ZEROTOHERO => t.ab_battle |= abb::HERO,
            abilities::SUPREMEOVERLORD => t.ab_data = faints.min(5) as i16,
            abilities::DISGUISE => t.ab_flags |= abf::BUSTED,
            _ => {}
        }
        // As One shows Unnerve after itself
        if !(as_one && a == abilities::UNNERVE) {
            t.ab_now = Some(AbNow::Is(a));
        }
    }

    /// `m` came in (after its switch line): its ability state and its types start again.
    pub(super) fn t_entered(&mut self, m: (u8, u8)) {
        let r = self.rec(m);
        let tox = r.status == Status::Tox;
        let t = &mut r.t;
        t.ab_now = None;
        t.ab_changed = false;
        t.ab_gone = None;
        t.ab_flags = 0;
        t.ab_data = 0;
        t.cud = None;
        t.slow = false;
        t.pend = None;
        t.types = None;
        t.xform = None;
        t.faint_status = Status::None;
        if tox {
            t.tox = 0;
        }
    }

    /// `m` left the field or fainted there: its ability's end, its form and types back.
    pub(super) fn t_left(&mut self, m: (u8, u8)) {
        let t = &mut self.rec(m).t;
        t.revived = false;
        if matches!(t.ab_now, Some(AbNow::Is(x)) if x == abilities::AIRLOCK || x == abilities::CLOUDNINE) {
            t.ab_flags |= abf::ENDING;
        }
        t.ab_flags &= !abf::UNNERVED;
        if let Some(a) = t.ab_now.take() {
            t.ab_gone = Some(a);
        }
        t.types = None;
        t.xform = None;
        let r = self.rec(m);
        if let Some(b) = r.t.base_form {
            r.form = b;
        }
    }

    /// The types of `m` now, as the record knows them.
    pub(super) fn t_types_of(&self, m: (u8, u8)) -> TypeSet {
        let r = &self.battle.sides[m.0 as usize].mons[m.1 as usize];
        match (r.t.xform, r.t.types) {
            (_, Some(t)) => t,
            (Some(x), None) => x.types,
            (None, None) => TypeSet::of(r.form),
        }
    }

    /// A type change line: `typechange` with its types, or with none and the Pokémon whose types it copied
    /// (Reflect Type); `typeadd`.
    pub(super) fn t_typeline(&mut self, m: (u8, u8), kind: &str, arg: Option<&str>, of: Option<(u8, u8)>, from: Option<&str>) {
        let mut now = self.t_types_of(m);
        if kind == "typeadd" {
            if let Some(t) = arg.and_then(type_named) {
                now.added = t;
            }
        } else if let Some(list) = arg.filter(|a| !a.is_empty()) {
            let v: Vec<Type> = list.split('/').filter_map(type_named).take(2).collect();
            now = TypeSet { types: [v.first().copied().unwrap_or(Type::Typeless), v.get(1).copied().unwrap_or(Type::Typeless)], n: v.len() as u8, added: Type::Typeless };
        } else if let Some(o) = of {
            // Reflect Type: the other's types (no unknown type) and its added type
            let x = self.t_types_of(o);
            let v: Vec<Type> = x.types[..x.n as usize].iter().copied().filter(|t| *t != Type::Typeless).collect();
            let v = if v.is_empty() { vec![Type::Normal] } else { v };
            now = TypeSet { types: [v[0], v.get(1).copied().unwrap_or(Type::Typeless)], n: v.len().min(2) as u8, added: x.added };
        }
        if matches!(from, Some("ability: Protean" | "ability: Libero")) {
            self.rec(m).t.ab_flags |= abf::USED;
        }
        self.rec(m).t.types = Some(now);
    }

    /// `m` transformed into `into`.
    pub(super) fn t_transform(&mut self, m: (u8, u8), into: (u8, u8)) {
        let types = self.t_types_of(into);
        let ability = self.t_ab_of(into);
        let tr = &self.battle.sides[into.0 as usize].mons[into.1 as usize];
        let x = Xform { into, form: tr.form, types, ability, times_attacked: tr.t.times_attacked };
        let boosts = tr.boosts;
        let r = self.rec(m);
        r.boosts = boosts;
        r.t.xform = Some(x);
        r.t.xform_charges = Some(r.t.charges.len());
        r.t.xform_entry = r.t.entries;
        r.t.times_attacked = x.times_attacked;
        r.t.types = None;
        self.t_ab_change(m, ability);
    }

    /// A form shown: lasting (`detailschange`) or for the stay on the field (`-formechange`).
    pub(super) fn t_form(&mut self, m: (u8, u8), sp: SpeciesId, lasting: bool) {
        let r = self.rec(m);
        if sp.id() == "eiscuenoice" {
            r.t.ab_flags |= abf::BUSTED;
        } else if sp.id() == "eiscue" && root(r.form).id() == "eiscue" && r.form != sp {
            r.t.ab_flags &= !abf::BUSTED;
        }
        r.form = sp;
        r.t.types = None;
        // a new form sets the stats again (a Guard Split's averages are gone)
        r.t.stat_sets += 1;
        if lasting {
            r.t.base_form = Some(sp);
            // a lasting form takes its own ability, except Disguise's and Ice Face's (a Mega's comes with its
            // `-mega` line)
            if !sp.data().is_mega && !matches!(sp.id(), "mimikyubusted" | "eiscue" | "eiscuenoice") {
                let own = self.t_own(m);
                self.t_ab_change(m, own);
            }
        }
    }

    /// The toxic counter at the residual: a tick shown by its damage (or Poison Heal's heal).
    pub(super) fn t_tox_line(&mut self, m: (u8, u8)) {
        let r = self.rec(m);
        if r.status == Status::Tox && !r.t.tox_ticked {
            r.t.tox = r.t.tox.saturating_add(1).min(15);
            r.t.tox_ticked = true;
        }
    }

    /// The residual is over (`upkeep`): ticks with no line (Magic Guard), Slow Start's count, and the
    /// status of the fainted on a side that can send a replacement is gone.
    pub(super) fn t_upkeep(&mut self) {
        self.t_vol_residual();
        // Cud Chew's count goes down at each residual on the field, a Berry eaten in this one's excepted
        for side in 0..2 {
            for pos in 0..POSITIONS {
                let Some(r) = self.battle.alive_at(side, pos) else { continue };
                let t = &mut self.battle.sides[side].mons[r as usize].t;
                t.cud = match t.cud {
                    Some((i, c, false)) if c > 1 => Some((i, c - 1, false)),
                    Some((_, _, false)) => None,
                    Some((i, c, true)) => Some((i, c, false)),
                    None => None,
                };
            }
        }
        // Wish ends at the next turn's residual, Future Sight two turns on, Revival Blessing at its own
        let turn = self.battle.turn;
        self.battle.t.slots.retain(|x| match x.c {
            c if c == conds::WISH => turn <= x.since,
            c if c == conds::FUTUREMOVE => turn < x.since + 2,
            c if c == conds::REVIVALBLESSING => false,
            _ => true,
        });
        for side in 0..2 {
            let bench = self.bench(side) > 0;
            for pos in 0..POSITIONS {
                let Some(r) = self.battle.sides[side].at[pos] else { continue };
                let m = &mut self.battle.sides[side].mons[r as usize];
                if m.fainted {
                    if bench {
                        m.t.faint_status = Status::None;
                    }
                    continue;
                }
                if m.status == Status::Tox && !m.t.tox_ticked && !m.t.status_late {
                    m.t.tox = m.t.tox.saturating_add(1).min(15);
                }
                if m.t.slow && m.t.turns > 0 && m.t.ab_data > 0 {
                    m.t.ab_data -= 1;
                }
            }
        }
        for side in 0..2 {
            for m in self.battle.sides[side].mons.iter_mut() {
                m.t.tox_ticked = false;
                m.t.status_late = false;
            }
        }
    }

    /// The side's party order from the picks.
    pub(super) fn t_start(&mut self) {
        for side in 0..2 {
            if self.battle.sides[side].t.order.is_empty() {
                self.battle.sides[side].t.order = self.picks[side].to_vec();
            }
        }
    }

    /// A Pokémon comes in at a position, replacing `old` there.
    pub(super) fn t_switch_in(&mut self, side: usize, r: u8, old: Option<u8>) {
        self.t_start();
        self.t_end_move();
        if let Some(o) = old.filter(|&o| o != r) {
            if !self.online_swap(side, r, o) {
                let order = &mut self.battle.sides[side].t.order;
                if let (Some(i), Some(j)) = (order.iter().position(|&x| x == r), order.iter().position(|&x| x == o)) {
                    order.swap(i, j);
                }
            }
            let om = &mut self.battle.sides[side].mons[o as usize];
            if !om.fainted {
                om.t.called_back = true;
                t_leave(&mut om.t);
            }
            // the marks of stat changes this turn go with the switch, not the faint
            om.t.used_item = false;
            om.t.raised = false;
            om.t.lowered = false;
        }
        let ab = self.t_next_order();
        // an item order is drawn only for an item held
        let gone = matches!(self.battle.sides[side].mons[r as usize].item, ItemState::Gone(_));
        let it = if gone { 0 } else { self.t_next_order() };
        let t = &mut self.battle.sides[side].mons[r as usize].t;
        t.ab_order = ab;
        t.item_order = it;
        t.entries += 1;
        t.stat_sets += 1;
        t.actions = 0;
        t.turns = 0;
        t.called_back = false;
        // a revived Pokémon keeps what its knock-out move wrote after the faint (its hit entry)
        // the damage a foreseen attack dealt while it was away stays (the engine clears it on leaving only)
        if !t.fainted_ever {
            let dealt = t.last_damage;
            t_leave(t);
            t.last_damage = dealt;
        }
    }

    /// A foreseen attack hit `m`.
    pub(super) fn t_foreseen_hit(&mut self, m: (u8, u8), h: Hit) {
        let t = &mut self.rec(m).t;
        t_attacked(t, h);
        t.times_attacked = t.times_attacked.saturating_add(1);
        self.battle.t.future_entry = Some((m, h));
    }

    /// A Pokémon fainted.
    pub(super) fn t_faint(&mut self, m: (u8, u8)) {
        let turn = self.battle.turn;
        let sd = &mut self.battle.sides[m.0 as usize];
        sd.t.faint_this = true;
        sd.t.faints = sd.t.faints.saturating_add(1);
        let r = &mut sd.mons[m.1 as usize];
        r.t.fainted_ever = true;
        r.t.faint_turn = Some(turn);
        if r.status != Status::None {
            r.t.faint_status = r.status;
            r.t.faint_time = r.status;
        }
        // an item used this turn stays marked on the fainted until it is replaced
        let used = r.t.used_item;
        t_leave(&mut r.t);
        r.t.used_item = used;
        // a foreseen attack that knocked it out writes its entry after the faint
        if let Some((_, h)) = self.battle.t.future_entry.take().filter(|x| x.0 == m) {
            let t = &mut self.battle.sides[m.0 as usize].mons[m.1 as usize].t;
            t_attacked(t, h);
            t.times_attacked = 1;
        }
        // a user that fell during its own move's hits gets the move's result after the faint; with no target
        // left to hit, the faint comes after the result and clears it
        // (a status move that changed no stat of a target did nothing to it)
        let did = |t: &Tally, x: (u8, u8)| !(t.mv.data().category == Category::Status && t.capped.contains(&x) && !t.boosted.contains(&x));
        if self.battle.t.tally.as_ref().map_or(false, |t| t.user == m && !t.cost_after && (t.hits > 0 || t.targets.is_empty() || t.targets.iter().any(|a| !a.off && did(t, a.m)))) {
            self.t_settle_result();
        }
    }

    /// A move action begins for `m` unless one of its own is running.
    pub(super) fn t_action(&mut self, m: (u8, u8)) {
        if self.battle.t.actor == Some(m) && !self.battle.t.actor_instructed {
            return;
        }
        self.battle.t.actor = Some(m);
        self.battle.t.actor_instructed = false;
        self.turn_acts.push(m);
        self.t_speed_set();
        self.battle.t.uid += 1;
        self.battle.t.moved_once = true;
        self.battle.t.future_hit = None;
        self.rec(m).t.actions += 1;
        self.rec(m).t.acted = true;
        self.t_action_vols(m);
    }

    /// The engine sets every speed now: the record as it stands is kept for them.
    pub(super) fn t_speed_set(&mut self) {
        for sd in self.battle.sides.iter_mut() {
            sd.mons.iter_mut().for_each(|m| m.t.speed_in = None);
        }
        self.battle.t.speed_rec = Some(self.t_speed_now());
    }

    /// The record as it stands, for the speeds set now (with no older speeds of its own).
    pub(super) fn t_speed_now(&self) -> std::sync::Arc<DBattle> {
        let mut now = self.battle.clone();
        now.t.speed_rec = None;
        for sd in now.sides.iter_mut() {
            sd.mons.iter_mut().for_each(|m| m.t.speed_in = None);
        }
        std::sync::Arc::new(now)
    }

    /// A Pokémon's move action is still queued this turn (the engine's willMove).
    pub(super) fn t_will_move(&self, m: (u8, u8)) -> bool {
        let r = &self.battle.sides[m.0 as usize].mons[m.1 as usize];
        !r.t.acted && !self.residual && !self.upkeep && r.t.turns > 0 && r.commanding.is_none() && !r.fainted && self.battle.t.actor != Some(m)
    }

    /// `m` loses or swaps away the item it held (`before`: as the record had it): a Choice lock it has stays
    /// until the next turn start or move, the Metronome item's count until the next move.
    pub(super) fn t_item_lost(&mut self, m: (u8, u8), before: ItemState) {
        let turn = self.battle.turn;
        let held = match before {
            ItemState::Held(i) => i,
            ItemState::Gone(_) => return,
            ItemState::Unknown => ItemId::NONE,
        };
        for v in self.rec(m).volatiles.iter_mut().filter(|v| (v.c == conds::CHOICELOCK || v.c == conds::METRONOME) && v.lost.is_none()) {
            v.lost = Some((turn, held));
        }
    }

    /// A volatile starts on `m` (or starts again: each condition's own restart), caused by `src`. Its index.
    /// A volatile the engine set at the turn's start (a priority charge) and the log shows only later: placed
    /// before the entries made this turn.
    pub(super) fn t_vol_turn_start(&mut self, m: (u8, u8), c: Cond) {
        let i = self.t_vol_add(m, c, None);
        let turn = self.battle.turn;
        let r = self.rec(m);
        if let Some(j) = r.volatiles.iter().position(|v| v.since == turn && v.c != c).filter(|&j| j < i) {
            let v = r.volatiles.remove(i);
            r.volatiles.insert(j, v);
        }
    }

    pub(super) fn t_vol_add(&mut self, m: (u8, u8), c: Cond, src: Option<(u8, u8)>) -> usize {
        let turn = self.battle.turn;
        if let Some(i) = self.rec(m).volatiles.iter().position(|v| v.c == c) {
            let v = &mut self.rec(m).volatiles[i];
            match c {
                c if c == conds::STALL || c == conds::ALLYSWITCH => {
                    if v.counter < 729 {
                        v.counter *= 3;
                    }
                    v.dur = 2;
                }
                c if c == conds::LOCKEDMOVE => {
                    v.n += 1;
                    v.dur = 2;
                    let confused = self.rec(m).volatiles.iter().any(|x| x.c == conds::CONFUSION);
                    self.rec(m).volatiles[i].quiet = confused;
                }
                c if c == conds::HELPINGHAND => v.data += 1,
                _ => {}
            }
            return i;
        }
        let will = self.t_will_move(m);
        // its own move is the one running (not one bounced back at it by Magic Bounce)
        let acting = self.battle.t.actor == Some(m) && self.cur.map_or(true, |c| c.user == m);
        let turns = self.rec(m).t.turns;
        let last = self.rec(m).t.last_move.unwrap_or(MoveId::NONE);
        let cur = self.cur_mv_t();
        let ep = {
            self.battle.t.vol_ep += 1;
            self.battle.t.vol_ep
        };
        let mut v = VolRecord { c, since: turn, source: src.filter(|&s| s != m), dur: c.data().duration as i8, ep, ..Default::default() };
        match c {
            c if c == conds::ENCORE => {
                v.mv = last;
                if !will {
                    v.dur += 1;
                }
            }
            c if c == conds::TAUNT => {
                if turns > 0 && !will {
                    v.dur += 1;
                }
            }
            c if c == conds::DISABLE => {
                if will || acting {
                    v.dur -= 1;
                }
            }
            c if c == conds::HEALBLOCK => {
                if cur == Some(moves::PSYCHICNOISE) {
                    v.dur = 2;
                }
            }
            c if c == conds::CONFUSION => v.lo = if cur == Some(moves::AXEKICK) { 3 } else { 2 },
            c if c == conds::LOCKEDMOVE => {
                v.mv = cur.unwrap_or(MoveId::NONE);
                v.n = 1;
                v.lo = 2;
                v.quiet = self.rec(m).volatiles.iter().any(|x| x.c == conds::CONFUSION);
            }
            c if c == conds::PARTIALLYTRAPPED => {
                v.mv = cur.unwrap_or(MoveId::NONE);
                v.lo = 5;
            }
            c if c == conds::STALL || c == conds::ALLYSWITCH => v.counter = 3,
            c if c == conds::HELPINGHAND => v.data = 1,
            c if c == conds::LEECHSEED => {
                let by = src.unwrap_or(m);
                v.source = Some(by);
                v.data = self.pos_of(by).map_or(self.battle.log_pos(by.0 as usize, 0), |p| p as usize) as i8;
            }
            c if c == conds::DRAGONCHEER => v.data2 = self.t_types_of(m).types[..self.t_types_of(m).n as usize].contains(&Type::Dragon) as i8,
            _ => {}
        }
        self.rec(m).volatiles.push(v);
        self.rec(m).volatiles.len() - 1
    }

    /// A volatile of `m` ends; a drawn length not settled is the smallest the log has not ruled out.
    pub(super) fn t_vol_end(&mut self, m: (u8, u8), c: Cond) {
        let Some(i) = self.rec(m).volatiles.iter().position(|v| v.c == c) else { return };
        let v = self.rec(m).volatiles.remove(i);
        self.t_vol_least(&v);
    }

    /// A lock whose end no line shows, and why.
    pub(super) fn t_lock_open(&mut self, ep: u32, why: u8) {
        if !self.battle.t.lock_open.iter().any(|x| x.0 == ep) {
            self.battle.t.lock_open.push((ep, why));
        }
    }

    /// The next action of a Pokémon with a lock begun while confused was stopped (a hit in confusion, a `cant`
    /// line): the engine ends the lock with no line, whether or not it had a use left.
    pub(super) fn t_lock_stopped(&mut self, m: (u8, u8)) {
        let Some(v) = self.rec(m).volatiles.iter().find(|v| v.c == conds::LOCKEDMOVE).copied() else { return };
        if !v.quiet || self.battle.t.drawn.iter().any(|x| x.0 == v.ep) {
            return;
        }
        self.t_lock_open(v.ep, LOCK_NEXT_STOPPED);
        if let Some(n) = least_of(&v) {
            self.t_vol_drawn(v.ep, n, true);
        }
    }

    /// The drawn number of a volatile, settled.
    pub(super) fn t_vol_drawn(&mut self, ep: u32, n: i8, least: bool) {
        if !self.battle.t.drawn.iter().any(|x| x.0 == ep) {
            self.battle.t.drawn.push((ep, n, least));
        }
    }

    /// A volatile gone with its drawn number not shown: the smallest the log has not ruled out.
    fn t_vol_least(&mut self, v: &VolRecord) {
        if let Some(n) = least_of(v) {
            self.t_vol_drawn(v.ep, n, true);
        }
    }

    /// Every volatile of `m` is gone (it left the field or fainted).
    pub(super) fn t_vols_clear(&mut self, m: (u8, u8)) {
        let vs = std::mem::take(&mut self.rec(m).volatiles);
        for v in &vs {
            // a lock begun while confused, still open when its user goes before its next action
            if v.c == conds::LOCKEDMOVE && v.quiet && !self.battle.t.drawn.iter().any(|x| x.0 == v.ep) {
                self.t_lock_open(v.ep, LOCK_GONE_FIRST);
            }
            self.t_vol_least(v);
        }
        self.t_unlink(m, &vs);
    }

    /// The trap links end with a Pokémon's volatiles: a trapper frees those it trapped, and a trapper that
    /// traps no one on the field any more loses its own state.
    fn t_unlink(&mut self, m: (u8, u8), vs: &[VolRecord]) {
        let mut on = Vec::new();
        for s in 0..2 {
            for p in 0..POSITIONS {
                if let Some(r) = self.battle.alive_at(s, p) {
                    if (s as u8, r) != m {
                        on.push((s as u8, r));
                    }
                }
            }
        }
        let traps = |me: &Self, o: (u8, u8), by: (u8, u8)| me.battle.sides[o.0 as usize].mons[o.1 as usize].volatiles.iter().any(|x| x.c == conds::TRAPPED && x.source == Some(by));
        for v in vs {
            if v.c == conds::TRAPPER {
                for &o in &on {
                    if traps(self, o, m) {
                        self.rec(o).volatiles.retain(|x| x.c != conds::TRAPPED);
                    }
                }
            }
            if let (true, Some(s)) = (v.c == conds::TRAPPED, v.source) {
                if on.contains(&s) && !on.iter().any(|&o| traps(self, o, s)) {
                    self.rec(s).volatiles.retain(|x| x.c != conds::TRAPPER);
                }
            }
        }
    }

    /// The residual of each volatile with a duration: it counts down, and one with a fixed length ends at 0.
    fn t_vol_residual(&mut self) {
        for side in 0..2 {
            for pos in 0..POSITIONS {
                let Some(r) = self.battle.alive_at(side, pos) else { continue };
                let m = (side as u8, r);
                let slp = self.rec(m).status == Status::Slp;
                let mut gone = Vec::new();
                for v in self.rec(m).volatiles.iter_mut() {
                    v.res = v.res.saturating_add(1);
                    if v.c == conds::LOCKEDMOVE && slp {
                        gone.push(v.c);
                        continue;
                    }
                    if v.dur > 0 {
                        v.dur -= 1;
                        if v.dur == 0 && v.c != conds::PARTIALLYTRAPPED {
                            gone.push(v.c);
                        }
                    }
                }
                for c in gone {
                    // the two-turn state's end takes its move's own condition with it
                    if c == conds::TWOTURNMOVE {
                        self.t_two_turn_end(m);
                    }
                    self.t_vol_end(m, c);
                }
            }
        }
    }

    /// The volatiles a use of a move changes: a charged move fires (its two-turn state ends), a locked move
    /// goes on, and the Metronome item's count of the same move in a row.
    fn t_move_vols(&mut self, u: (u8, u8), mv: MoveId, locked: bool, target: Option<(u8, u8)>, bounce: bool) {
        // a Choice item locks the first move used (kept only when it holds one); in Magic Room the item does
        // nothing
        let room = self.battle.rooms.iter().any(|x| x.0 == conds::MAGICROOM);
        // a lock kept after its item was lost ends at the next move
        self.rec(u).volatiles.retain(|v| !(v.c == conds::CHOICELOCK && v.lost.is_some()));
        // a move bounced back by Magic Bounce locks nothing
        if mv != moves::STRUGGLE && !room && !bounce && !self.rec(u).volatiles.iter().any(|v| v.c == conds::CHOICELOCK) {
            let i = self.t_vol_add(u, conds::CHOICELOCK, None);
            let v = &mut self.rec(u).volatiles[i];
            v.mv = mv;
            v.if_item = items::CHOICEBAND;
        }
        // a free choice: a lock still kept ended on its last use (its length was its uses)
        if !locked && self.battle.t.actor == Some(u) && self.rec(u).t.acted {
            if let Some(v) = self.rec(u).volatiles.iter().find(|v| v.c == conds::LOCKEDMOVE).copied() {
                if !self.rec(u).volatiles.iter().any(|x| x.c == conds::TWOTURNMOVE) {
                    self.t_vol_drawn(v.ep, v.n, false);
                    self.rec(u).volatiles.retain(|x| x.c != conds::LOCKEDMOVE);
                }
            }
        }
        let two = self.rec(u).volatiles.iter().any(|v| v.c == conds::TWOTURNMOVE && v.mv == mv);
        if two {
            // the move fires at the location its first turn kept: the line names the Pokémon there when no
            // retarget or redirection could have moved it
            let foe = 1 - u.0;
            let held = |p: usize| self.battle.alive_at(foe as usize, p).map_or(false, |r| self.battle.sides[foe as usize].mons[r as usize].commanding.is_none());
            let sure = target.map_or(false, |t| t.0 == foe && !self.redirectors.contains(&t)) && (0..POSITIONS).all(held);
            let ep = self.rec(u).volatiles.iter().find(|v| v.c == conds::TWOTURNMOVE).map_or(0, |v| v.ep);
            let ally = target.map_or(false, |t| t.0 == u.0 && t != u);
            if let (true, Some(pos)) = (sure || ally, target.and_then(|t| self.pos_of(t))) {
                self.t_vol_drawn(ep, if ally { -(pos as i8 + 1) } else { pos as i8 + 1 }, false);
            }
            let turn = self.battle.turn;
            if let Some(i) = self.rec(u).volatiles.iter().position(|v| v.c == conds::TWOTURNMOVE) {
                let v = self.rec(u).volatiles[i];
                self.rec(u).t.fired = Some((turn, i, v));
            }
            self.t_two_turn_end(u);
        }
        // the Metronome item's count ends at a use while its item does not work (Magic Room) or is gone
        if self.battle.rooms.iter().any(|x| x.0 == conds::MAGICROOM) || matches!(self.rec(u).item, ItemState::Gone(_)) {
            self.rec(u).volatiles.retain(|v| v.c != conds::METRONOME);
        } else {
            self.rec(u).volatiles.retain(|v| !(v.c == conds::METRONOME && v.lost.is_some()));
        }
        if mv.data().calls_move {
            return;
        }
        let last_ok = self.rec(u).t.last_result == MoveResult::True;
        let charging = self.rec(u).volatiles.iter().any(|v| v.c == conds::TWOTURNMOVE) || two;
        let before = self.rec(u).volatiles.iter().find(|v| v.c == conds::METRONOME).copied();
        self.battle.t.metronome_before = before.map(|v| (u, v));
        if let Some(v) = self.rec(u).volatiles.iter_mut().find(|v| v.c == conds::METRONOME) {
            v.data = if v.mv == mv && last_ok {
                v.data.saturating_add(1)
            } else if charging {
                if v.mv != mv { 1 } else { v.data.saturating_add(1) }
            } else {
                0
            };
            v.mv = mv;
        }
    }

    /// A two-turn move's state ends (it fired, or the move was stopped), with its move's own condition.
    pub(super) fn t_two_turn_end(&mut self, u: (u8, u8)) {
        let Some(v) = self.rec(u).volatiles.iter().find(|v| v.c == conds::TWOTURNMOVE).copied() else { return };
        self.rec(u).volatiles.retain(|x| x.c != conds::TWOTURNMOVE && Some(x.c) != Cond::from_id(v.mv.id()));
    }

    /// A charging move's first turn (`-prepare`): its two-turn state and its move's own condition, caused by
    /// the Pokémon it is aimed at.
    pub(super) fn t_prepare(&mut self, u: (u8, u8), mv: MoveId) {
        let foe = 1 - u.0;
        let at = match self.rec(u).t.tloc {
            Some(x) if x > 0 => self.battle.alive_at(foe as usize, x as usize - 1).map(|r| (foe, r)),
            Some(x) if x < 0 => self.battle.alive_at(u.0 as usize, (-x) as usize - 1).map(|r| (u.0, r)),
            _ => None,
        };
        // an ability that took the move shows where it went; else a foe's Follow Me or Rage Powder of this turn
        // took it when the sheets allow (the builder reads them)
        let taken = self.battle.t.charge_taken.take().filter(|x| x.0 == u).map(|x| x.1);
        let redirect = self.redirectors.clone().into_iter().find(|&r| r.0 == foe && self.pos_of(r).is_some() && !self.rec(r).fainted);
        let powder = redirect.map_or(false, |r| self.rec(r).volatiles.iter().any(|v| v.c == conds::RAGEPOWDER));
        let src = taken.or(at).or(Some(u));
        // an ally that fainted stays the target; a foe that fainted does not
        let mut stood = [0usize, 1].map(|s| [0usize, 1].map(|p| if s == u.0 as usize { self.battle.sides[s].at[p] } else { self.battle.alive_at(s, p) }));
        // no foe standing: the engine aims at the foe in its first position, fainted or not
        if stood[foe as usize] == [None, None] {
            let x = self.battle.sides[foe as usize].at[self.battle.log_pos(foe as usize, 0)];
            stood[foe as usize] = [x, x];
        }
        let i = self.t_vol_add(u, conds::TWOTURNMOVE, src);
        self.rec(u).volatiles[i].mv = mv;
        self.rec(u).volatiles[i].stood = stood;
        if taken.is_none() {
            self.rec(u).volatiles[i].redirect = redirect.map(|r| (r, powder));
        }
        if let Some(c) = Cond::from_id(mv.id()) {
            self.t_vol_add(u, c, src);
        }
        self.battle.t.charging = Some(u);
    }

    /// Volatiles a move action ends as it begins (Destiny Bond, Glaive Rush).
    fn t_action_vols(&mut self, m: (u8, u8)) {
        self.rec(m).volatiles.retain(|v| v.c != conds::DESTINYBOND && v.c != conds::GLAIVERUSH);
    }

    fn cur_mv_t(&self) -> Option<MoveId> {
        self.cur.map(|c| c.mv)
    }

    /// The end of the actions (residual, a new turn).
    pub(super) fn t_no_actor(&mut self) {
        self.t_end_move();
        self.battle.t.actor = None;
    }

    /// Turn `n` begins: the engine's end of the turn before for each Pokémon at a position.
    pub(super) fn t_turn(&mut self, n: u32) {
        self.t_start();
        self.t_end_move();
        self.t_no_actor();
        for side in 0..2 {
            let sd = &mut self.battle.sides[side];
            for pos in 0..POSITIONS {
                let Some(r) = sd.at[pos] else { continue };
                let m = &mut sd.mons[r as usize];
                m.t.this_turn = None;
                m.t.acted = false;
                m.t.settled = true;
                m.t.last_result = m.t.this_result;
                m.t.this_result = MoveResult::Undefined;
                m.t.last_sub_read = m.t.this_sub_read;
                m.t.this_sub_read = false;
                if n != 1 {
                    m.t.used_item = false;
                    m.t.raised = false;
                    m.t.lowered = false;
                    m.t.hurt = None;
                }
                if !m.fainted {
                    m.t.turns += 1;
                }
                // a Choice lock on Transform ends at the turn start: the copied moves do not hold it
                if m.transformed.is_some() {
                    m.volatiles.retain(|v| !(v.c == conds::CHOICELOCK && v.mv == moves::TRANSFORM));
                }
            }
            sd.t.faint_last = std::mem::take(&mut sd.t.faint_this);
        }
        // the actions of the turn are resolved now
        let mut abs = Vec::new();
        let mut ghosts = Vec::new();
        for side in 0..2 {
            for pos in 0..POSITIONS {
                let a = self.battle.alive_at(side, pos);
                self.battle.t.turn_alive[side][pos] = a.is_some();
                self.battle.t.turn_at[side][pos] = a;
                self.battle.t.turn_commanding[side][pos] = a.map_or(false, |r| self.battle.sides[side].mons[r as usize].commanding.is_some());
                if let Some(r) = a {
                    abs.push(self.t_ab_of((side as u8, r)));
                    let ty = self.t_types_of((side as u8, r));
                    if ty.types[..ty.n as usize].contains(&Type::Ghost) {
                        ghosts.push((side as u8, r));
                    }
                }
            }
        }
        self.battle.t.turn_abs = abs;
        self.battle.t.turn_ghosts = ghosts;
        // attackedBy keeps the entries of attackers still in play
        let live: Vec<(u8, u8)> = (0..2).flat_map(|s| (0..POSITIONS).filter_map(move |p| Some((s, p)))).filter_map(|(s, p)| self.battle.alive_at(s, p).map(|r| (s as u8, r))).collect();
        for side in 0..2 {
            let sd = &mut self.battle.sides[side];
            for pos in 0..POSITIONS {
                let Some(r) = sd.at[pos] else { continue };
                let m = &mut sd.mons[r as usize];
                m.t.attacked.retain(|h| live.contains(&h.source));
                for h in m.t.attacked.iter_mut() {
                    h.this_turn = false;
                }
            }
        }
    }

    /// A single-target status move with its target not shown that a Pokémon it could reach stands behind a
    /// Substitute for: its plain failure on the user is the Substitute's block.
    fn t_sub_blocked(&self, user: (u8, u8), mv: MoveId) -> bool {
        let d = mv.data();
        let hidden = self.cur.map_or(false, |c| c.user == user && c.target.is_none()) && self.battle.t.tally.as_ref().map_or(false, |t| t.named.iter().all(|&x| x == user));
        if d.category != Category::Status || d.flags & flag::BYPASSSUB != 0 || !hidden {
            return false;
        }
        // Lock-On fails on its user's own lock before any target is tried
        if mv == moves::LOCKON && self.battle.sides[user.0 as usize].mons[user.1 as usize].volatiles.iter().any(|v| v.c == conds::LOCKON) {
            return false;
        }
        let (foes, ally) = match d.target {
            Target::Normal | Target::Any => (true, true),
            Target::AdjacentFoe => (true, false),
            Target::AdjacentAlly => (false, true),
            _ => return false,
        };
        let has_sub = |m: (u8, u8)| m != user && self.battle.sides[m.0 as usize].mons[m.1 as usize].volatiles.iter().any(|v| v.c == conds::SUBSTITUTE);
        // an instructed use goes at the location its line before showed: only the Pokémon there can block it
        let mt = &self.battle.sides[user.0 as usize].mons[user.1 as usize].t;
        if let (true, Some(x), None) = (self.battle.t.actor == Some(user) && self.battle.t.actor_instructed, mt.tloc, mt.tloc_unknown) {
            let (s, p) = if x > 0 { (1 - user.0, (x - 1) as usize) } else { (user.0, (-x - 1) as usize) };
            return p < POSITIONS && self.battle.alive_at(s as usize, p).map_or(false, |r| has_sub((s, r)));
        }
        let subbed = |s: u8| (0..POSITIONS).filter_map(|p| self.battle.alive_at(s as usize, p).map(|r| (s, r))).any(has_sub);
        (foes && subbed(1 - user.0)) || (ally && subbed(user.0))
    }

    /// The move result shown so far.
    fn t_settle_result(&mut self) {
        let Some(t) = self.battle.t.tally.clone() else { return };
        // a status move whose boosts were all at their limit did nothing to that Pokémon
        let status = t.mv.data().category == Category::Status && t.mv.data().boosts.is_some() && t.mv.data().volatile_status == Cond::NONE;
        let capped = |m: (u8, u8)| status && t.capped.contains(&m) && !t.boosted.contains(&m);
        // a target it landed on makes it a success; with none, a miss or failure on one makes it a failure
        let r = if (t.fail && !partial(&t)) || (t.targets.is_empty() && capped(t.user)) {
            MoveResult::False
        } else if t.null_fail {
            MoveResult::Null
        } else if t.hits > 0 || t.healed > 0 || t.targets.iter().any(|a| !a.off && !capped(a.m)) {
            MoveResult::True
        } else if t.mv.data().target == Target::Allies && t.started.contains(&t.user) && !capped(t.user) {
            // a move on the user and its ally that landed on the user (Howl with the ally immune)
            MoveResult::True
        } else if (t.misses > 0 && !field_wide(t.mv)) || t.targets.iter().any(|a| capped(a.m)) {
            // a move on the whole field (Perish Song) is not undone by one Pokémon kept out of it
            MoveResult::False
        } else if t.protected > 0 {
            MoveResult::Null
        } else {
            MoveResult::True
        };
        self.rec(t.user).t.this_result = r;
        self.rec(t.user).t.this_sub_read = t.sub_read && r == MoveResult::True;
    }

    /// Status lines that count sleep and freeze turns.
    pub(super) fn t_status(&mut self, l: &Line) -> Result<(), Stop> {
        if let Line::CureStatus { who, status: Status::Slp, .. } = l {
            let m = self.mon_of(who)?;
            // cured before Rest's heal (Lum Berry): Rest sets its turns after the cure; a cure after the heal
            // (Chesto Berry) clears them
            let unhealed = self.battle.t.tally.as_ref().map_or(false, |t| t.healed == 0);
            if unhealed && self.cur.map_or(false, |c| c.mv == moves::REST && c.user == m) {
                self.rec(m).t.rest_cured = true;
            }
        }
        match l {
            Line::Status { who, status, tags } => {
                let m = self.mon_of(who)?;
                let t = &mut self.rec(m).t;
                t.faint_time = Status::None;
                t.rest_cured = false;
                if *status == Status::Slp {
                    t.sleep_ep += 1;
                    t.sleep_tries.clear();
                    t.sleep_rest = tags.from() == Some("move: Rest");
                } else if *status == Status::Frz {
                    t.frz_tries = 0;
                }
            }
            Line::Cant { who, reason, .. } => {
                let m = self.mon_of(who)?;
                let ab = self.t_ab_of(m);
                if reason == "flinch" {
                    let turn = self.battle.turn;
                    self.battle.t.flinched.push((m, turn));
                }
                let t = &mut self.rec(m).t;
                match reason.as_str() {
                    "slp" => t.sleep_tries.push(ab),
                    "frz" => t.frz_tries = t.frz_tries.saturating_add(1),
                    _ => {}
                }
            }
            Line::CureStatus { who, status: Status::Slp, tags } if tags.has(&TagKind::Msg) && !self.battle.t.no_wake => {
                let m = self.mon_of(who)?;
                let ab = self.t_ab_of(m);
                let t = &mut self.rec(m).t;
                let mut tries = t.sleep_tries.clone();
                tries.push(ab);
                let w = (t.sleep_ep, tries);
                t.wakes.push(w);
            }
            _ => {}
        }
        Ok(())
    }

    /// A line that tells how the running move went.
    pub(super) fn t_outcome(&mut self, l: &Line) -> Result<(), Stop> {
        let Some(user) = self.battle.t.tally.as_ref().map(|t| t.user) else { return Ok(()) };
        if !matches!(l, Line::Move { .. }) {
            // a line that tells of no effect of the move (an end, a failure, the next action's start)
            let none = matches!(l, Line::EffectEnd(_) | Line::Activate(_) | Line::Miss { .. } | Line::Fail { .. } | Line::Immune { .. } | Line::Cant { .. } | Line::Block(_) | Line::Faint(_));
            for w in named(l) {
                let m = self.mon_of(&w)?;
                let t = self.battle.t.tally.as_mut().unwrap();
                t.named.push(m);
                if !none {
                    t.started.push(m);
                }
            }
        }
        // a hit on a Substitute: the user's last damage is what the Substitute lost
        let sub = match l {
            Line::Activate(e) if e.effect.ends_with("Substitute") && e.tags.has(&TagKind::Damage) => Some((&e.who, false)),
            Line::EffectEnd(e) if e.effect.ends_with("Substitute") => Some((&e.who, true)),
            _ => None,
        };
        if let Some((w, broke)) = sub {
            let m = self.mon_of(w)?;
            if m != user {
                let fresh = !self.rec(m).t.sub_hit;
                let t = &mut self.rec(user).t;
                t.last_damage = Dealt::default();
                t.sub_dealt = Some(if broke && fresh { SubDealt::Full(m) } else { SubDealt::Unknown(m) });
            }
        }
        let off = match l {
            Line::Miss { target, .. } => {
                self.battle.t.tally.as_mut().unwrap().misses += 1;
                match target {
                    Some(w) => Some(self.mon_of(w)?),
                    None => None,
                }
            }
            Line::Immune { who, tags, .. } if tags.from().is_none() || tags.from().map_or(false, |f| f.starts_with("ability: ")) => {
                let m = self.mon_of(who)?;
                if m == user {
                    return Ok(());
                }
                self.battle.t.tally.as_mut().unwrap().misses += 1;
                Some(m)
            }
            Line::Fail { who, args, tags } => {
                let m = self.mon_of(who)?;
                // Corrosive Gas on a Pokémon with no item to take: the hit landed and did nothing
                if m != user && args.first().map(String::as_str) == Some("move: Corrosive Gas") {
                    return Ok(());
                }
                // a drop sent back by Mirror Armor that the user's ability keeps off is no failure of the move
                if m == user && args.first().map(String::as_str) == Some("unboost") && tags.from().map_or(false, |f| f.starts_with("ability: ")) {
                    return Ok(());
                }
                // a drop kept off a Pokémon the move is not at (Intimidate given by Skill Swap) is not about the move
                let from_ability = args.first().map(String::as_str) == Some("unboost") && tags.from().map_or(false, |f| f.starts_with("ability: "));
                if m != user && from_ability && !self.battle.t.tally.as_ref().unwrap().targets.iter().any(|a| a.m == m) {
                    return Ok(());
                }
                // Parting Shot lands though the target's ability keeps its drop off (the drop is in its hit handler);
                // so does Strength Sap, whose heal still counts (with no heal it fails on its user)
                let parting = matches!(self.battle.t.tally.as_ref().unwrap().mv, moves::PARTINGSHOT | moves::STRENGTHSAP);
                if parting && m != user && args.first().map(String::as_str) == Some("unboost") && tags.from().map_or(false, |f| f.starts_with("ability: ")) {
                    return Ok(());
                }
                // a heal at full HP fails the move when the heal is the move's own data; a move that heals in
                // its own handler (Moonlight, Heal Pulse) does not fail
                let mv = self.battle.t.tally.as_ref().unwrap().mv;
                let why = args.first().map(String::as_str);
                // Doodle that changed no ability, and Ally Switch with no ally, fail with a line but are no failure
                // (NOT_FAIL)
                let soft = (why == Some("heal") && mv.data().heal.1 == 0 && mv != moves::REST) || (m == user && (mv == moves::DOODLE || (mv == moves::ALLYSWITCH && why.is_some())));
                // a status move stopped by a Substitute fails on its user with its target not shown, and the
                // move still counts as used with success
                let by_sub = m == user && why.is_none() && self.t_sub_blocked(user, mv);
                if by_sub {
                    self.battle.t.tally.as_mut().unwrap().sub_read = true;
                }
                let soft = soft || by_sub;
                // a move on its side's Pokémon fails on the user as on any of its targets (Life Dew)
                let one_of = mv.data().target == Target::Allies;
                if (m != user || one_of) && !soft {
                    self.battle.t.tally.as_mut().unwrap().misses += 1;
                }
                // a move that fails naming itself (Teatime, Burn Up) ends with no result; Substitute's fails
                if m == user && mv != moves::SUBSTITUTE && mv != moves::ALLYSWITCH && why.map_or(false, |w| w.strip_prefix("move: ").and_then(move_named) == Some(mv)) {
                    self.battle.t.tally.as_mut().unwrap().null_fail = true;
                } else if m == user && !soft && !one_of {
                    let t = self.battle.t.tally.as_mut().unwrap();
                    t.fail = true;
                    if why.is_none() && matches!(mv.data().target, Target::AllAdjacentFoes | Target::AllAdjacent) {
                        t.fail_one += 1;
                    }
                    // a protecting move that failed loses the stall count; Wide Guard and Quick Guard fail only
                    // with no one left to act, which keeps it
                    let mv = self.battle.t.tally.as_ref().unwrap().mv;
                    if mv.data().stalling_move && mv != moves::WIDEGUARD && mv != moves::QUICKGUARD {
                        self.rec(m).volatiles.retain(|v| v.c != conds::STALL);
                    }
                }
                Some(m)
            }
            Line::Activate(e) if PROTECTS.contains(&e.effect.as_str()) => {
                self.battle.t.tally.as_mut().unwrap().protected += 1;
                Some(self.mon_of(&e.who)?)
            }
            Line::Heal(h) if h.tags.from().is_none() => {
                let m = self.mon_of(&h.who)?;
                let t = self.battle.t.tally.as_mut().unwrap();
                t.healed += 1;
                if let Some(a) = t.targets.iter_mut().find(|a| a.m == m) {
                    a.healed = true;
                }
                self.t_settle_result();
                return Ok(());
            }
            Line::Boost(b) | Line::Unboost(b) if b.tags.from().is_none() => {
                let m = self.mon_of(&b.who)?;
                let t = self.battle.t.tally.as_mut().unwrap();
                if b.n == 0 { t.capped.push(m) } else { t.boosted.push(m) }
                self.t_settle_result();
                return Ok(());
            }
            // Psychic Terrain keeps a priority move off a grounded target; Telepathy keeps the ally's off
            Line::Activate(e) if e.effect == "move: Psychic Terrain" || e.effect == "ability: Telepathy" => {
                self.battle.t.tally.as_mut().unwrap().misses += 1;
                Some(self.mon_of(&e.who)?)
            }
            // a status move kept off its target (Safeguard, Misty Terrain, Aroma Veil): a miss on it
            Line::Activate(e) | Line::Block(e)
                if STATUS_GUARDS.contains(&e.effect.as_str())
                    && self.battle.t.tally.as_ref().unwrap().mv.data().category == Category::Status =>
            {
                let m = self.mon_of(&e.who)?;
                // Parting Shot lands though Flower Veil keeps its drop off (the drop is in its hit handler)
                let drop_only = e.effect == "ability: Flower Veil" && self.battle.t.tally.as_ref().unwrap().mv == moves::PARTINGSHOT;
                // Rest kept off its own user fails
                if m == user && self.battle.t.tally.as_ref().unwrap().mv == moves::REST {
                    self.battle.t.tally.as_mut().unwrap().fail = true;
                    self.t_settle_result();
                    return Ok(());
                }
                if m == user || drop_only {
                    return Ok(());
                }
                self.battle.t.tally.as_mut().unwrap().misses += 1;
                Some(m)
            }
            // Flash Fire taking a Fire move in: the target is immune
            Line::EffectStart(e) if e.effect == "ability: Flash Fire" => {
                let m = self.mon_of(&e.who)?;
                if m == user {
                    return Ok(());
                }
                self.battle.t.tally.as_mut().unwrap().misses += 1;
                Some(m)
            }
            // Mirror Armor sends the drops back: the target's stats are not changed, as at their limit
            Line::Ability(e) if e.effect == "Mirror Armor" => {
                let m = self.mon_of(&e.who)?;
                let t = self.battle.t.tally.as_mut().unwrap();
                if m != user && !t.boosted.contains(&m) {
                    t.capped.push(m);
                }
                if m != user {
                    t.mirror_armor = true;
                }
                return Ok(());
            }
            // an ability that takes the move in (Sap Sipper, Storm Drain, Water Absorb): the target is immune
            Line::Ability(e) if ABSORB_BOOST.contains(&e.effect.as_str()) && e.args.first().map(String::as_str) == Some("boost") => {
                let m = self.mon_of(&e.who)?;
                if m == user {
                    return Ok(());
                }
                self.battle.t.tally.as_mut().unwrap().misses += 1;
                Some(m)
            }
            Line::Heal(h) if h.tags.from().map_or(false, |f| ABSORB_HEAL.contains(&f)) => {
                let m = self.mon_of(&h.who)?;
                if m == user {
                    return Ok(());
                }
                self.battle.t.tally.as_mut().unwrap().misses += 1;
                Some(m)
            }
            Line::HitCount { who, n, .. } => {
                let m = self.mon_of(who)?;
                if let Some(a) = self.battle.t.tally.as_mut().unwrap().targets.iter_mut().find(|a| a.m == m) {
                    a.count = Some(*n);
                }
                return Ok(());
            }
            _ => return Ok(()),
        };
        if let Some(m) = off {
            // Expanding Force in Psychic Terrain goes at both foes, with no spread tag when one is kept off
            let psychic = self.battle.terrain.map_or(false, |x| x.0 == conds::PSYCHICTERRAIN);
            let t = self.battle.t.tally.as_mut().unwrap();
            let both = t.mv == moves::EXPANDINGFORCE && psychic && m.0 != user.0;
            let one = t.targets.len() == 1 && !t.spread && !both && !matches!(t.mv.data().target, Target::AllAdjacent | Target::AllAdjacentFoes);
            match t.targets.iter().position(|a| a.m == m) {
                Some(i) => t.targets[i].off = true,
                // a move at one target that went elsewhere (Dragon Darts on the other foe)
                None if one && m != user => t.targets[0].off = true,
                None => {}
            }
        }
        self.t_settle_result();
        Ok(())
    }

    /// The running move is over: an attackedBy entry on each target it landed on.
    pub(super) fn t_end_move(&mut self) {
        self.battle.t.charge_taken = None;
        let Some(mut t) = self.battle.t.tally.take() else { return };
        if partial(&t) {
            t.fail = false;
            let named = t.named.clone();
            t.targets.iter_mut().filter(|a| !named.contains(&a.m)).for_each(|a| a.off = true);
        }
        let landed = !t.fail && (t.hits > 0 || t.targets.iter().any(|a| !a.off));
        let standing = !self.rec(t.user).fainted && self.pos_of(t.user).is_some();
        // a charging move that fired at once (sun, Power Herb) keeps no two-turn state; a charge turn never
        // fails, so a failure after the charge line is the move fired at once
        let fired = t.hits > 0 || t.misses > 0 || t.protected > 0 || t.touched || !t.targets.is_empty() || t.fail;
        // a charging move's first turn ends its use with a null result
        if self.battle.t.charging.take() == Some(t.user) {
            if fired {
                self.t_two_turn_end(t.user);
            } else if !t.fail {
                self.rec(t.user).t.this_result = MoveResult::Null;
                // the charge turn stops the move before the Metronome item counts it
                if let Some((u, v)) = self.battle.t.metronome_before.take().filter(|x| x.0 == t.user) {
                    if let Some(x) = self.rec(u).volatiles.iter_mut().find(|x| x.c == conds::METRONOME) {
                        *x = v;
                    }
                }
            }
        }
        // a move that always flinches: each target it hurt flinches unless its build stops it
        if t.mv == moves::FAKEOUT || t.mv == moves::UPPERHAND {
            let turn = self.battle.turn;
            for a in t.targets.iter().filter(|a| !a.off && a.lines > 0) {
                if !self.rec(a.m).fainted {
                    self.rec(a.m).t.sure_flinch = Some((t.user, turn));
                }
            }
        }
        // Ally Switch starts or extends its count before it acts; a plain failure is its count's draw lost
        if t.mv == moves::ALLYSWITCH && standing {
            if t.fail {
                self.rec(t.user).volatiles.retain(|v| v.c != conds::ALLYSWITCH);
            } else {
                self.t_vol_add(t.user, conds::ALLYSWITCH, Some(t.user));
            }
        }
        // a guard already up on the side shows no line, and still starts or extends its user's stall count
        if (t.mv == moves::WIDEGUARD || t.mv == moves::QUICKGUARD) && !t.fail && !t.stalled && standing {
            self.t_vol_add(t.user, conds::STALL, None);
        }
        // a rampage move that landed starts or extends its lock; a locked use that did not land ends it
        let locked = self.rec(t.user).volatiles.iter().any(|v| v.c == conds::LOCKEDMOVE);
        if rampage(t.mv) && standing && (t.fresh || locked) {
            if landed {
                let n = self.rec(t.user).volatiles.len();
                let i = self.t_vol_add(t.user, conds::LOCKEDMOVE, None);
                self.rec(t.user).volatiles[i].mv = t.mv;
                // a new lock goes in ahead of what the hit started on the user (Cursed Body)
                if let Some(k) = t.vols_at_hit.filter(|&k| i == n && k < n) {
                    let v = self.rec(t.user).volatiles.remove(i);
                    self.rec(t.user).volatiles.insert(k, v);
                }
            } else if locked {
                // a locked use that did not land ends the lock; with no confusion line (its user was not
                // confused already) the lock had more than one more use left: the longest draw
                let confused = self.rec(t.user).volatiles.iter().any(|x| x.c == conds::CONFUSION);
                if let Some(v) = self.rec(t.user).volatiles.iter().find(|v| v.c == conds::LOCKEDMOVE).copied() {
                    if !confused {
                        self.t_vol_drawn(v.ep, 3, false);
                    } else if !t.fresh {
                        // this locked use shows the lock had one more use at least
                        let n = (v.n + 1).max(v.lo).min(3);
                        self.t_vol_drawn(v.ep, n, n < 3);
                    }
                }
                self.t_vol_end(t.user, conds::LOCKEDMOVE);
            }
        }
        // a pivot move that failed or missed every target sends no one out
        if t.mv.data().self_switch != SelfSwitch::No && (t.fail || (!t.targets.is_empty() && !landed)) {
            self.battle.t.leaving.retain(|x| *x != (t.user, t.mv));
        }
        // Parting Shot that dropped no stat (an ability kept the drops off, both at their limit) sends no one
        // out, unless Mirror Armor sent the drops back
        if t.mv == moves::PARTINGSHOT && landed && t.boosted.is_empty() && !t.mirror_armor {
            self.battle.t.leaving.retain(|x| *x != (t.user, t.mv));
        }
        // a failed move sets no condition on a position
        if let (true, Some((c, _))) = (t.fail, slot_cond_of(t.mv)) {
            let turn = self.battle.turn;
            self.battle.t.slots.retain(|x| !(x.c == c && x.src == t.user && x.since == turn));
        }
        if t.fail {
            return;
        }
        // the after-hit step ran for each target still standing that the move reached
        for a in t.targets.iter().filter(|a| !a.off) {
            let r = self.rec(a.m);
            if !r.fainted {
                r.t.pend = None;
            }
        }
        let d = t.mv.data();
        let damaging = d.category != Category::Status;
        let pos = self.pos_at_or_first(t.user);
        let turn_now = self.battle.turn;
        for a in &t.targets {
            // a target the move knocked out keeps this entry (the faint cleared the earlier ones)
            if a.off {
                continue;
            }
            // a damaging move that healed its target (Pollen Puff on the ally) leaves a hit with no damage
            if damaging && a.lines == 0 && a.healed {
                let mt = &mut self.rec(a.m).t;
                if mt.attacked.len() >= MAX_ATTACKS {
                    mt.attacked.remove(0);
                }
                mt.attacked.push(Hit { source: t.user, pos, damage: Dealt::default(), numeric: false, this_turn: true });
                continue;
            }
            // a damaging move that dealt nothing to a target with no line (a substitute, Disguise) is not told apart
            if damaging && a.lines == 0 {
                continue;
            }
            // a status move whose effect on a target shows a line did nothing where no effect line named it
            // (confusion on the confused; an end or the next action's start is no effect)
            let shows = d.volatile_status != Cond::NONE || d.status != Status::None || d.boosts.is_some();
            if !damaging && shows && !t.started.contains(&a.m) {
                continue;
            }
            // a status move whose stat changes were all at their limit on a target did not hit it
            if !damaging && d.boosts.is_some() && d.volatile_status == Cond::NONE && t.capped.contains(&a.m) && !t.boosted.contains(&a.m) {
                continue;
            }

            let mt = &mut self.rec(a.m).t;
            if mt.attacked.len() >= MAX_ATTACKS {
                mt.attacked.remove(0);
            }
            mt.attacked.push(Hit { source: t.user, pos, damage: if damaging { a.dealt } else { Dealt::default() }, numeric: damaging, this_turn: true });
            // a flinch already on keeps its first cause
            if damaging && d.secondaries.iter().any(|s| s.volatile_status == conds::FLINCH) && mt.flinch_hit.map_or(true, |x| x.1 != turn_now) {
                mt.flinch_hit = Some((t.user, turn_now));
            }
            if damaging {
                let n = a.count.unwrap_or(a.lines);
                mt.times_attacked = mt.times_attacked.saturating_add(n);
            }
        }
    }

    /// A hit from the running move: `m` lost `dealt` HP and is left with `hp`.
    pub(super) fn t_hit(&mut self, m: (u8, u8), dealt: Dealt) {
        let Some(user) = self.battle.t.tally.as_ref().map(|t| t.user) else { return };
        if m == user {
            return;
        }
        let n = self.rec(user).volatiles.len();
        let t = self.battle.t.tally.as_mut().unwrap();
        t.vols_at_hit.get_or_insert(n);
        t.hits += 1;
        match t.targets.iter_mut().find(|a| a.m == m) {
            Some(a) => {
                a.dealt = dealt;
                a.lines += 1;
            }
            None => t.targets.push(Aimed { m, dealt, lines: 1, ..Default::default() }),
        }
        self.t_settle_result();
        let t = &mut self.rec(user).t;
        t.last_damage = dealt;
        t.sub_dealt = None;
    }

    /// A move could not be used (a `cant` line).
    pub(super) fn t_cant(&mut self, m: (u8, u8), reason: &str) {
        self.t_end_move();
        // a move that could not be used ends a charging move's first turn and a recharge
        self.t_two_turn_end(m);
        if reason == "recharge" {
            self.rec(m).volatiles.retain(|v| v.c != conds::MUSTRECHARGE);
        }
        self.rec(m).t.this_result = if reason == "recharge" { MoveResult::Null } else { MoveResult::False };
        self.rec(m).t.this_sub_read = false;
    }

    /// The foes a move used by `u` at `target` is aimed at, as the engine lists its targets.
    fn t_against(&self, u: (u8, u8), mv: MoveId, target: Option<(u8, u8)>) -> Vec<(u8, u8)> {
        let d = mv.data();
        let foe = 1 - u.0 as usize;
        let alive_foes = || -> Vec<(u8, u8)> { (0..POSITIONS).filter_map(|p| self.battle.alive_at(foe, p)).map(|r| (foe as u8, r)).collect() };
        if d.has_flag(flag::MUSTPRESSURE) {
            return alive_foes();
        }
        // Expanding Force by a grounded user in Psychic Terrain is aimed at both foes
        let psychic = self.battle.terrain.map_or(false, |x| x.0 == conds::PSYCHICTERRAIN);
        if mv == moves::EXPANDINGFORCE && psychic && target.map_or(false, |t| t.0 as usize == foe) && self.grounded_shown(u) {
            return alive_foes();
        }
        match d.target {
            Target::FoeSide | Target::AllySide | Target::AllyTeam | Target::Allies | Target::Self_ | Target::AdjacentAlly | Target::AdjacentAllyOrSelf => vec![],
            Target::All | Target::AllAdjacent | Target::AllAdjacentFoes => alive_foes(),
            _ => {
                let mut v: Vec<(u8, u8)> = target.filter(|t| t.0 as usize == foe).into_iter().collect();
                // Dragon Darts splits over the target and its ally while both stand (not when drawn to a redirector)
                if let (true, Some(t)) = (d.smart_target, v.first().copied()) {
                    if !self.redirectors.contains(&t) {
                        v.extend((0..POSITIONS).filter_map(|p| self.battle.alive_at(foe, p)).filter(|&r| r != t.1).map(|r| (foe as u8, r)));
                    }
                }
                v
            }
        }
    }

    /// The Pokémon a move used by `u` at `target` lands on if nothing stops it.
    fn t_aimed(&self, u: (u8, u8), mv: MoveId, target: Option<(u8, u8)>) -> Vec<Aimed> {
        let all = |foes_only: bool| -> Vec<Aimed> {
            (0..2usize)
                .flat_map(|s| (0..POSITIONS).map(move |p| (s, p)))
                .filter_map(|(s, p)| self.battle.alive_at(s, p).map(|r| (s as u8, r)))
                .filter(|&m| m != u && (!foes_only || m.0 != u.0))
                .map(|m| Aimed { m, ..Default::default() })
                .collect()
        };
        match mv.data().target {
            Target::AllAdjacent => all(false),
            Target::AllAdjacentFoes => all(true),
            // a move on the user and its ally lands on the ally (the user is no target of its own)
            Target::Allies => all(false).into_iter().filter(|a| a.m.0 == u.0).collect(),
            // field moves land on no Pokémon
            Target::All | Target::FoeSide | Target::AllySide | Target::AllyTeam | Target::Self_ => vec![],
            _ => target.filter(|&t| t != u).map(|m| Aimed { m, ..Default::default() }).into_iter().collect(),
        }
    }

    /// A move line: `own` its user's action (or an instructed one), `from` its tag, `notarget` its `[notarget]` tag.
    #[allow(clippy::too_many_arguments)]
    /// `reused` a locked or instructed line that keeps the location of the action before it.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn t_move(&mut self, u: (u8, u8), mv: MoveId, from: Option<&str>, action: bool, target: Option<(u8, u8)>, (tloc, watch): (Result<i8, TlocUnknown>, TlocWatch), notarget: bool, reused: bool) {
        let locked = from == Some("lockedmove");
        let ability = from.map_or(false, |f| f.starts_with("ability: "));
        let dancer = from == Some("ability: Dancer");
        if action || locked {
            self.t_action(u);
        } else if dancer {
            // Dancer's move is a move action of its own
            self.battle.t.actor = Some(u);
            self.battle.t.uid += 1;
            self.rec(u).t.actions += 1;
        }
        // the use itself
        self.battle.t.uid += 1;
        self.battle.t.moved_once = true;
        self.battle.t.future_hit = None;
        let bounced = self.battle.t.tally.as_ref().map(|t| t.user).filter(|_| from == Some("ability: Magic Bounce"));
        // the bounced move did not hit the Pokémon that bounced it
        if let (Some(_), Some(t)) = (bounced, self.battle.t.tally.as_mut()) {
            t.targets.iter_mut().filter(|a| a.m == u).for_each(|a| a.off = true);
        }
        self.t_end_move();
        // a bounced move fails for the Pokémon that used it
        if let Some(b) = bounced {
            self.rec(b).t.this_result = MoveResult::False;
            self.rec(b).t.this_sub_read = false;
        }
        self.t_move_vols(u, mv, locked, target, from == Some("ability: Magic Bounce"));
        let targets = self.t_aimed(u, mv, target);
        // a move called by another (Copycat, Metronome) starts a lock as a chosen one does
        let called = from.map_or(false, |f| f.starts_with("move: "));
        self.battle.t.tally = Some(Tally { user: u, mv, targets, fresh: (action && !locked) || called, ..Default::default() });
        self.rec(u).t.this_result = MoveResult::True;
        self.rec(u).t.this_sub_read = false;
        self.rec(u).t.last_damage = Dealt::default();
        self.rec(u).t.sub_dealt = None;
        self.battle.t.last_move = Some(mv);
        let transformed = self.rec(u).transformed.is_some();
        let entry = self.rec(u).t.entries;
        // a line with no target (a charging turn) is aimed where the choice aimed it
        let foe = 1 - u.0;
        let aim = target.or_else(|| tloc.ok().filter(|&x| x > 0).and_then(|x| self.battle.alive_at(foe as usize, x as usize - 1)).map(|r| (foe, r)));
        // a move with no target (`[notarget]`) fails before Pressure is paid
        let against: Vec<AbNow> = if notarget { vec![] } else { self.t_against(u, mv, aim).into_iter().map(|f| self.t_pressure_ab(f)).collect() };
        // with no target shown, a move at one foe (chosen, or drawn as Counter's) may have met any foe standing
        let at_one = !matches!(
            mv.data().target,
            Target::FoeSide | Target::AllySide | Target::AllyTeam | Target::Allies | Target::Self_ | Target::AdjacentAlly | Target::AdjacentAllyOrSelf | Target::All | Target::AllAdjacent | Target::AllAdjacentFoes
        );
        let unseen: Vec<AbNow> = if aim.is_none() && at_one && !notarget && !mv.data().has_flag(flag::MUSTPRESSURE) {
            let mut v: Vec<AbNow> = (0..POSITIONS).filter_map(|p| self.battle.alive_at(foe as usize, p)).map(|r| self.t_pressure_ab((foe, r))).collect();
            // a move that may be aimed at the ally standing beside it: the ally pays no Pressure
            let ally = (0..POSITIONS).filter_map(|p| self.battle.alive_at(u.0 as usize, p)).any(|r| r != u.1);
            if ally && matches!(mv.data().target, Target::Normal | Target::Any) {
                v.push(AbNow::Is(AbilityId::NONE));
            }
            v
        } else {
            vec![]
        };
        // a locked line names the target at the location kept from the line before it, when no retarget or
        // redirection could have moved it: both foe positions held by Pokémon that can be hit (none commanding),
        // the target not drawing moves
        let held = |p: usize| self.battle.alive_at(foe as usize, p).map_or(false, |r| self.battle.sides[foe as usize].mons[r as usize].commanding.is_none());
        let sure = target.map_or(false, |t| t.0 == foe && !self.redirectors.contains(&t)) && (0..POSITIONS).all(held);
        self.rec(u).t.tloc_settled_now = None;
        if action || locked {
            let fill = self.t_first_foe(u);
            let again = locked || reused;
            let t = &mut self.rec(u).t;
            t.last_move = Some(mv);
            t.this_turn = Some(mv);
            let open = t.tloc.is_none() && t.tloc_unknown == Some(TlocUnknown::NotShown);
            // a location drawn at one random foe that no line has shown yet
            let random = mv.data().target == Target::RandomNormal;
            let drawn_open = random && t.tloc.is_none() && t.tloc_unknown == Some(TlocUnknown::Drawn) && t.tloc_watch.shown.is_none();
            // the same taken as the first foe, drawn because a Pokémon that keeps its target may stand
            let watched = random && t.tloc.is_some() && t.tloc_unknown.is_none() && !t.tloc_watch.abs.is_empty() && t.tloc_watch.shown.is_none();
            // a later locked or instructed line that names its target surely settles the hidden location; a drawn
            // one only for a user that keeps its target (the builder reads that from the sheet)
            match tloc {
                Ok(x) if again && open && sure => {
                    t.tloc_settled.push((t.tloc_ep, x));
                    t.tloc_settled_now = Some(true);
                }
                Ok(x) if again && drawn_open => {
                    t.tloc_settled.push((t.tloc_ep, x));
                    t.tloc_settled_now = Some(false);
                }
                Err(TlocUnknown::Drawn) if again && drawn_open => {
                    if let Some(v) = watch.shown {
                        t.tloc_settled.push((t.tloc_ep, v));
                        t.tloc_settled_now = Some(false);
                    }
                }
                Ok(_) if again && watched => {
                    if let Some(v) = watch.shown {
                        t.tloc_settled.push((t.tloc_ep, v));
                        t.tloc_settled_now = Some(false);
                    }
                }
                Err(TlocUnknown::NotShown) if !(again && open) => t.tloc_ep += 1,
                // a new drawn location: its own key for what a later line settles
                Err(TlocUnknown::Drawn) if !again => t.tloc_ep += 1,
                Ok(_) if !again && random && !watch.abs.is_empty() => t.tloc_ep += 1,
                _ => {}
            }
            // a location newly hidden is filled by the fixed rule; one kept by a later line keeps its fill
            if tloc.is_err() && !(again && t.tloc.is_none() && t.tloc_unknown.is_some()) {
                t.tloc_fill = fill;
            }
            t.tloc = tloc.ok();
            t.tloc_unknown = tloc.err();
            t.tloc_watch = watch;
            t.called_charge = false;
        } else if from.map_or(false, |f| f.starts_with("move: ")) && mv.data().has_flag(flag::CHARGE) {
            self.rec(u).t.called_charge = true;
        }
        self.rec(u).t.last_used = Some(mv);
        let ctx = self.t_used_ctx(u);
        self.rec(u).t.used_ctx = Some(ctx);
        if (mv == moves::TRICK || mv == moves::SWITCHEROO) && target.is_none() && !notarget {
            let stamp = |s: &Self, x: (u8, u8)| (x, s.battle.sides[x.0 as usize].mons[x.1 as usize].t.item_order);
            let cands = (0..2u8)
                .flat_map(|side| (0..POSITIONS).filter_map(move |p| Some((side, p))))
                .filter_map(|(side, p)| self.battle.alive_at(side as usize, p).map(|r| (side, r)))
                .filter(|&x| x != u)
                .map(|x| stamp(self, x))
                .collect();
            let user = stamp(self, u);
            self.battle.t.tricks.push(TrickUnseen { user, cands, at: self.battle.t.order });
        }
        let magic_room = self.battle.rooms.iter().any(|r| r.0 == conds::MAGICROOM);
        let lock_fail = match self.rec(u).t.first_used {
            Some(f) if action && target.is_none() && f != mv && !magic_room => Some(self.rec(u).item),
            _ => None,
        };
        if self.rec(u).t.first_used.is_none() {
            self.rec(u).t.first_used = Some(mv);
        }
        // an instructed use under its user's lock pays no PP (a locked move never does)
        if action && mv != moves::STRUGGLE && !locked {
            self.rec(u).t.charges.push(Charge { mv, base: 1, against, unseen, marks_used: true, entry, transformed, restore: None, lock_fail });
        } else if !locked && !ability && !action {
            // a called move: Pressure is paid from the caller's slot
            if let Some(caller) = from.and_then(|f| f.strip_prefix("move: ")).and_then(move_named) {
                if !against.is_empty() || !unseen.is_empty() {
                    self.rec(u).t.charges.push(Charge { mv: caller, base: 0, against, unseen, marks_used: true, entry, transformed, restore: None, lock_fail: None });
                }
            }
        }
    }

    /// The target location a move line leaves in the engine: the turn choice's aim when the line made one; a
    /// locked or instructed move keeps the one before, or (unknown before) takes the shown target's location.
    pub(super) fn t_tloc(&self, u: (u8, u8), mv: MoveId, t: Option<(u8, u8)>, choice: Option<(u8, u8)>) -> (Result<i8, TlocUnknown>, TlocWatch) {
        // a move used asleep (after its cant line) is a fresh use: its line shows the location
        let asleep = self.battle.sides[u.0 as usize].mons[u.1 as usize].status == Status::Slp && (mv == moves::SNORE || mv == moves::SLEEPTALK);
        let mut open = asleep;
        if let Some((side, pos)) = choice {
            match self.ask.label[side as usize][pos as usize] {
                Some(Label { choice: Choice::Move { aim: Aim::At(0), .. }, .. }) if !chooses_target(mv.data().target) || mv == moves::CURSE => {
                    let (r, w) = self.t_queue_loc(u, mv);
                    return self.t_drawn_shown(u, mv, t, r, w);
                }
                Some(Label { choice: Choice::Move { aim: Aim::At(x), .. }, .. }) => return (Ok(x), TlocWatch::default()),
                // a choice the log leaves open (a move used asleep after its cant line): the line shows the
                // location where it surely names the target
                Some(Label { choice: Choice::AnyMove { .. }, why: Why::NotActed }) => open = true,
                _ => return (Err(TlocUnknown::NotShown), TlocWatch::default()),
            }
        }
        let mt = &self.battle.sides[u.0 as usize].mons[u.1 as usize].t;
        // a locked or instructed move keeps the location, and what made it uncertain
        match mt.tloc {
            Some(x) if !mt.called_charge && !open => return self.t_drawn_shown(u, mv, t, Ok(x), mt.tloc_watch.clone()),
            _ => {}
        }
        // a two-turn move fires at the location chosen (or drawn at the call): the line names the Pokémon there
        // when no retarget or redirection could have moved it
        let why = if mt.called_charge { TlocUnknown::Drawn } else { mt.tloc_unknown.unwrap_or(TlocUnknown::NotShown) };
        if !chooses_target(mv.data().target) {
            // a drawn location kept by a locked line: the line names the Pokémon there when the user keeps its target
            let w = if why == TlocUnknown::Drawn && !mt.called_charge { mt.tloc_watch.clone() } else { TlocWatch::default() };
            return self.t_drawn_shown(u, mv, t, Err(why), w);
        }
        let (Some(t), Some(pos)) = (t, t.and_then(|t| self.pos_of(t))) else { return (Err(why), TlocWatch::default()) };
        let foe = 1 - u.0;
        let held = |p: usize| self.battle.alive_at(foe as usize, p).map_or(false, |r| self.battle.sides[foe as usize].mons[r as usize].commanding.is_none());
        let sure = (t.0 == foe && !self.redirectors.contains(&t) && (0..POSITIONS).all(held)) || (t.0 == u.0 && t != u);
        if !sure {
            return (Err(why), TlocWatch::default());
        }
        let loc = pos as i8 + 1;
        (Ok(if t.0 == u.0 { -loc } else { loc }), TlocWatch::default())
    }

    /// A location drawn among two foes, with what the line shows of it: a user that keeps its target (Stalwart,
    /// Propeller Tail) hits the Pokémon at the location drawn with a move at one random foe, so a line that surely
    /// names a foe shows it (a spread move's line does not). Known from the user's ability, or left to its sheet
    /// with the location shown.
    fn t_drawn_shown(&self, u: (u8, u8), mv: MoveId, t: Option<(u8, u8)>, r: Result<i8, TlocUnknown>, mut w: TlocWatch) -> (Result<i8, TlocUnknown>, TlocWatch) {
        let drawn_two = r == Err(TlocUnknown::Drawn) || (r.is_ok() && !w.abs.is_empty() && w.alt.is_none());
        if !drawn_two || mv.data().target != Target::RandomNormal {
            return (r, w);
        }
        let foe = 1 - u.0;
        // the Pokémon at the location drawn when the action was resolved is the one hit: each foe position still
        // holds the Pokémon of the turn's start, which can be hit
        let held = |p: usize| {
            let x = self.battle.alive_at(foe as usize, p);
            x.is_some() && x == self.battle.t.turn_at[foe as usize][p] && x.map_or(false, |x| self.battle.sides[foe as usize].mons[x as usize].commanding.is_none())
        };
        let shown = t.filter(|&t| t.0 == foe && !self.redirectors.contains(&t) && (0..POSITIONS).all(held)).and_then(|t| self.pos_of(t)).map(|p| p as i8 + 1);
        let commanding = (0..POSITIONS).any(|p| self.battle.alive_at(foe as usize, p).map_or(false, |x| self.battle.sides[foe as usize].mons[x as usize].commanding.is_some()));
        let a = self.t_ab_of(u);
        w.commanding |= commanding && shown.is_none() && w.shown.is_none();
        w.shown = shown.or(w.shown);
        w.user = Some(a);
        let keeps = matches!(a, AbNow::Is(x) if x == abilities::STALWART || x == abilities::PROPELLERTAIL);
        match (r, w.shown) {
            (Err(TlocUnknown::Drawn), Some(v)) if keeps => (Ok(v), TlocWatch::default()),
            _ => (r, w),
        }
    }

    /// The target location the engine gives a move action with no target choice as it resolves the turn's
    /// actions: a move whose target is drawn again at its use keeps the first foe standing (the user's own with
    /// none, or for a move on its side), unless a Pokémon with Stalwart or Propeller Tail stands; a move on
    /// itself or the field the user's own, on the ally the ally's; else a foe drawn at random (known when one
    /// stands). With Curse the user's own unless it is a Ghost. The abilities to watch for come back with it.
    fn t_queue_loc(&self, u: (u8, u8), mv: MoveId) -> (Result<i8, TlocUnknown>, TlocWatch) {
        let Some(pos) = self.pos_of(u) else { return (Err(TlocUnknown::NotShown), TlocWatch::default()) };
        let own = -(pos as i8 + 1);
        let d = mv.data();
        let ty = self.t_types_of(u);
        // Curse goes by the types at the turn's start (before a Mega Evolution of this turn): Showdown sets its
        // target and location when the turn's actions are queued; its retarget at the move keeps the location
        let stood = self.battle.t.turn_at[u.0 as usize].contains(&Some(u.1));
        let ghost = if stood { self.battle.t.turn_ghosts.contains(&u) } else { ty.types[..ty.n as usize].contains(&Type::Ghost) };
        let mut tt = d.target;
        if mv == moves::CURSE && !ghost {
            tt = Target::Self_;
        }
        let foe = 1 - u.0 as usize;
        // the engine takes the foes in its own order of positions: the log's
        let foes: Vec<usize> = (0..POSITIONS).map(|p| self.battle.log_pos(foe, p)).filter(|&p| self.battle.t.turn_alive[foe][p]).collect();
        let tracks = |a: &AbNow| matches!(a, AbNow::Is(x) if *x == abilities::STALWART || *x == abilities::PROPELLERTAIL);
        let mut abs: Vec<AbNow> = self.battle.t.turn_abs.clone();
        // the abilities now of the Pokémon that stood at the turn's start (a Mega form chosen this turn); one
        // that came in since was not in play when the actions were resolved
        for side in 0..2 {
            for p in 0..POSITIONS {
                if let Some(r) = self.battle.alive_at(side, p).filter(|&r| self.battle.t.turn_at[side][p] == Some(r)) {
                    let a = self.t_ab_of((side as u8, r));
                    if !abs.contains(&a) {
                        abs.push(a);
                    }
                }
            }
        }
        // the engine's draw: the user's own for a move on itself or the field, the ally's for one on the ally,
        // else a foe at random (known when one stands)
        let drawn = match tt {
            Target::Self_ | Target::All | Target::AllySide | Target::AllyTeam | Target::AdjacentAllyOrSelf => Ok(own),
            Target::AdjacentAlly => Ok(-(1 - pos as i8 + 1)),
            _ => {
                // a commanding Tatsugiri is never drawn
                let open: Vec<usize> = foes.iter().copied().filter(|&p| !self.battle.t.turn_commanding[foe][p]).collect();
                match (foes.as_slice(), open.as_slice()) {
                    // with no foe standing, the foe's first position in the engine's order
                    ([], _) => Ok(self.battle.log_pos(foe, 0) as i8 + 1),
                    // only a commanding Tatsugiri: no target, no location
                    (_, []) => Ok(0),
                    (_, [p]) => Ok(*p as i8 + 1),
                    _ => Err(TlocUnknown::Drawn),
                }
            }
        };
        let redraws = matches!(tt, Target::RandomNormal | Target::AllAdjacent | Target::AllAdjacentFoes | Target::FoeSide | Target::Allies);
        if redraws && !d.tracks_target && !abs.iter().any(tracks) {
            let v = if tt == Target::Allies || foes.is_empty() { own } else { foes[0] as i8 + 1 };
            // with Stalwart or Propeller Tail on a sheet, the engine draws instead
            let watch = if drawn != Ok(v) { abs.into_iter().filter(|a| matches!(a, AbNow::Sheet(_))).collect() } else { vec![] };
            return (Ok(v), TlocWatch { abs: watch, alt: drawn.ok(), ..TlocWatch::default() });
        }
        (drawn, TlocWatch::default())
    }

    /// The position of `m`, or the log's first position of its side when it is off the field (as the engine
    /// keeps an attacker's place in a hit entry).
    pub(super) fn pos_at_or_first(&self, m: (u8, u8)) -> u8 {
        self.pos_of(m).map_or(self.battle.log_pos(m.0 as usize, 0), |p| p as usize) as u8
    }

    /// The location of the first foe of `u` standing, in the log's order of positions (the log's position a when
    /// none stands): the fixed rule for a location the log does not show.
    pub(super) fn t_first_foe(&self, u: (u8, u8)) -> i8 {
        let foe = 1 - u.0 as usize;
        let at = (0..POSITIONS).map(|p| self.battle.log_pos(foe, p)).find(|&p| self.battle.alive_at(foe, p).is_some());
        at.unwrap_or(self.battle.log_pos(foe, 0)) as i8 + 1
    }

    /// What the type of a move `u` uses now depends on.
    fn t_used_ctx(&self, u: (u8, u8)) -> UsedCtx {
        let r = &self.battle.sides[u.0 as usize].mons[u.1 as usize];
        let no_weather = (0..2).any(|s| {
            (0..POSITIONS).filter_map(|p| self.battle.alive_at(s, p)).any(|x| {
                matches!(self.t_ab_of((s as u8, x)), AbNow::Is(a) if a == abilities::CLOUDNINE || a == abilities::AIRLOCK)
            })
        });
        UsedCtx {
            ability: self.t_ab_of(u),
            item: r.item,
            form: r.form,
            types: self.t_types_of(u),
            weather: self.battle.weather.map(|w| w.0),
            terrain: self.battle.terrain.map(|w| w.0),
            electrified: r.volatiles.iter().any(|v| v.c == conds::ELECTRIFY),
            gravity: self.battle.rooms.iter().any(|x| x.0 == conds::GRAVITY),
            no_weather,
        }
    }

    /// A Leppa Berry eaten by `m`: PP back to the move named.
    pub(super) fn t_pp_back(&mut self, m: (u8, u8), mv: MoveId) {
        let entry = self.rec(m).t.entries;
        let transformed = self.rec(m).transformed.is_some();
        let ab = self.t_ab_of(m);
        self.rec(m).t.charges.push(Charge { mv, restore: Some(ab), entry, transformed, ..Default::default() });
    }

    /// A fixed PP loss (Spite).
    pub(super) fn t_pp_lost(&mut self, m: (u8, u8), mv: MoveId, n: u8) {
        let entry = self.rec(m).t.entries;
        let transformed = self.rec(m).transformed.is_some();
        self.rec(m).t.charges.push(Charge { mv, base: n, marks_used: false, entry, transformed, ..Default::default() });
    }
}

/// The Pokémon a line names: its subject, the one it is `[of]`, and Transform's target.
fn named(l: &Line) -> Vec<Ident> {
    let v: Vec<&Ident> = match l {
        // the confusion check opens the next Pokémon's action
        Line::Activate(e) if e.effect == "confusion" => vec![],
        Line::Damage(h) if h.tags.from() == Some("confusion") => vec![],
        Line::Damage(h) | Line::Heal(h) | Line::SetHp(h) => vec![&h.who],
        Line::Boost(b) | Line::Unboost(b) | Line::SetBoost(b) => vec![&b.who],
        Line::Status { who, .. } | Line::CureStatus { who, .. } | Line::Cant { who, .. } | Line::DetailsChange { who, .. } | Line::FormeChange { who, .. } => vec![who],
        Line::SwapBoost { who, other, .. } | Line::CopyBoost { who, other, .. } | Line::Transform { who, into: other, .. } => vec![who, other],
        Line::InvertBoost(w) | Line::ClearBoost(w) | Line::ClearNegativeBoost(w) | Line::Faint(w) | Line::MustRecharge(w) => vec![&w.who],
        Line::EffectStart(e) | Line::EffectEnd(e) | Line::Activate(e) | Line::SingleTurn(e) | Line::SingleMove(e) | Line::Item(e) | Line::EndItem(e) | Line::Ability(e) | Line::Block(e) => vec![&e.who],
        Line::EndAbility { who, .. } | Line::Immune { who, .. } | Line::Fail { who, .. } | Line::HitCount { who, .. } => vec![who],
        Line::Miss { target: Some(t), .. } => vec![t],
        _ => vec![],
    };
    let mut v: Vec<Ident> = v.into_iter().cloned().collect();
    v.extend(l.tags().and_then(|t| t.of()));
    v
}

/// Abilities that take a move in and raise a stat, and those that take it in and heal, as the lines name them.
const ABSORB_BOOST: [&str; 6] = ["Sap Sipper", "Storm Drain", "Lightning Rod", "Motor Drive", "Well-Baked Body", "Wind Rider"];
const STATUS_GUARDS: [&str; 7] = ["move: Safeguard", "move: Misty Terrain", "move: Electric Terrain", "ability: Aroma Veil", "ability: Sweet Veil", "ability: Flower Veil", "ability: Pastel Veil"];
const ABSORB_HEAL: [&str; 4] = ["ability: Water Absorb", "ability: Volt Absorb", "ability: Dry Skin", "ability: Earth Eater"];

/// The effects of the protecting moves as an `-activate` line names them.
const PROTECTS: [&str; 10] = ["move: Protect", "Protect", "move: Detect", "move: King's Shield", "move: Spiky Shield", "move: Baneful Bunker", "move: Silk Trap", "move: Burning Bulwark", "move: Wide Guard", "move: Quick Guard"];

/// What a Pokémon leaving the field (or coming in) loses.
/// A move on the whole field or a side, which the engine runs once rather than on each target.
fn field_wide(mv: MoveId) -> bool {
    matches!(mv.data().target, Target::All | Target::FoeSide | Target::AllySide | Target::AllyTeam)
}

/// An attackedBy entry, the oldest dropped when the list is full.
fn t_attacked(t: &mut MonTrack, h: Hit) {
    if t.attacked.len() >= MAX_ATTACKS {
        t.attacked.remove(0);
    }
    t.attacked.push(h);
}

fn t_leave(t: &mut MonTrack) {
    t.settled = false;
    t.sure_flinch = None;
    t.flinch_hit = None;
    t.fired = None;
    t.inactive = false;
    t.sub_hit = false;
    t.first_used = None;
    t.this_result = MoveResult::Undefined;
    t.last_result = MoveResult::Undefined;
    t.this_sub_read = false;
    t.last_sub_read = false;
    t.attacked.clear();
    t.times_attacked = 0;
    t.last_damage = Dealt::default();
    t.sub_dealt = None;
    t.hurt = None;
    t.last_move = None;
    t.last_used = None;
    t.used_ctx = None;
    t.called_charge = false;
    t.this_turn = None;
    t.used_item = false;
}

/// A lock begun or extended by a use while its user was confused, whose user's next action was a hit in
/// confusion or a `cant` line: no line shows whether it was still on.
pub const LOCK_NEXT_STOPPED: u8 = 1;
/// The same lock whose user fainted, was forced out or saw the game end before its next action.
pub const LOCK_GONE_FIRST: u8 = 2;

/// The smallest drawn number of a volatile the log has not ruled out, for those with a drawn number.
pub fn least_of(v: &VolRecord) -> Option<i8> {
    match v.c {
        c if c == conds::CONFUSION => Some(v.lo.max(v.n + 1)),
        // with no line possible at its last use's end (its user confused), it may have ended there
        c if c == conds::LOCKEDMOVE => Some(v.lo.max(v.n + !v.quiet as i8).min(3)),
        c if c == conds::PARTIALLYTRAPPED => Some(v.lo.max(v.res + 1).min(6)),
        _ => None,
    }
}

/// The reader looks ahead: every record learns how each sleep ended and which hidden target locations a later
/// locked line settled, from what has been read.
pub fn settle_steps(steps: &mut [Step], last: &DBattle) {
    let mut drawn = last.t.drawn.clone();
    let mut lock_open = last.t.lock_open.clone();
    for side in &last.sides {
        for m in &side.mons {
            for v in &m.volatiles {
                if let (false, Some(n)) = (drawn.iter().any(|x| x.0 == v.ep), least_of(v)) {
                    drawn.push((v.ep, n, true));
                    if v.c == conds::LOCKEDMOVE && v.quiet && !lock_open.iter().any(|x| x.0 == v.ep) {
                        lock_open.push((v.ep, LOCK_GONE_FIRST));
                    }
                }
            }
        }
    }
    let settle = |rec: &mut DBattle| {
        // a replace in the middle of a turn: its own queue, read from the rest of the turn
        if let Some(q) = rec.t.mid_id.and_then(|id| last.t.mid_queues.iter().find(|q| q.0 == id)) {
            rec.t.mid_queues.retain(|x| x.0 != q.0);
            rec.t.mid_queues.push(q.clone());
        }
        rec.t.drawn = drawn.clone();
        rec.t.lock_open = lock_open.clone();
        rec.t.flinched = last.t.flinched.clone();
        for side in 0..2 {
            for (r, m) in rec.sides[side].mons.iter_mut().enumerate() {
                if let Some(lm) = last.sides[side].mons.get(r) {
                    m.t.wakes = lm.t.wakes.clone();
                    m.t.tloc_settled = lm.t.tloc_settled.clone();
                    m.t.charges_later = lm.t.charges.get(m.t.charges.len()..).map_or_else(Vec::new, |c| c.to_vec());
                }
            }
        }
    };
    for s in steps.iter_mut() {
        let Some(rec) = s.record.as_mut() else { continue };
        settle(rec);
        for (_, a) in rec.starts.iter_mut() {
            settle(std::sync::Arc::make_mut(a));
        }
    }
}
