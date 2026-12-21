//! The battle state: one plain value (`Copy`), fixed-size arrays and ids only, so a battle forks for the
//! cost of a memory copy. Holds everything the rig snapshot needs and what the resolver needs mid-turn.

use super::data::*;

/// Sides in a battle.
pub const SIDES: usize = 2;
/// positions per side the arrays hold (1 in singles, 2 in doubles: `State::active_n`)
pub const MAX_ACTIVE: usize = 2;
/// brought Pokémon per side the arrays hold (3 in singles, 4 in doubles: `State::team_n`)
pub const MAX_TEAM: usize = 4;
/// brought Pokémon per side in singles
pub const SINGLES_TEAM: usize = 3;
/// an empty position (`Side::active`) or an unused entry of `Side::order`
pub const NO_SLOT: u8 = 0xFF;
/// volatile conditions the Pokémon at one position can hold at once (the most held at once in the
/// doubles tapes and the reference runs is 5)
pub const MAX_VOLATILES: usize = 10;
/// Side conditions one side can hold at once.
pub const MAX_SIDE_CONDS: usize = 12;
/// Slot conditions one position can hold at once.
pub const MAX_SLOT_CONDS: usize = 4;
/// Field conditions (pseudo-weathers) the field can hold at once.
pub const MAX_PSEUDO: usize = 5;
/// Actions the queue can hold.
pub const MAX_QUEUE: usize = 12;
/// Faints one step can queue.
pub const MAX_FAINTS: usize = 6;
/// Distinct unimplemented handlers kept by `Unimplemented`.
pub const MAX_UNIMPL: usize = 4;
/// Entries kept of pokemon.attackedBy.
pub const MAX_ATTACKS: usize = 4;
/// a Pokémon reference (side * 4 + slot) that is none
pub const NO_MON: u8 = 0xFF;
/// The battle level: every Pokémon battles at level 50.
pub const LEVEL: u8 = 50;

/// One move slot of a Pokémon.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MoveSlot {
    /// The move.
    pub id: MoveId,
    /// PP left.
    pub pp: u8,
    /// Maximum PP.
    pub max_pp: u8,
    /// set by DisableMove effects at the start of a decision (Showdown's moveSlot.disabled)
    pub disabled: bool,
    /// disabled as 'hidden' (Imprison): the request still offers the move
    pub disabled_hidden: bool,
    /// The move has been used since the Pokémon came in (Last Resort).
    pub used: bool,
}

/// A volatile condition on a side's active Pokémon. Fields beyond `id` and `duration` are the condition's
/// state as Showdown keeps it; each condition uses the ones it needs (see `conds.rs`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Volatile {
    /// The condition.
    pub id: Cond,
    /// Showdown's effectState.duration; 0 = none
    pub duration: i8,
    /// stall and Ally Switch counter
    pub counter: i16,
    /// Substitute HP; Counter and Mirror Coat damage
    pub hp: i16,
    /// the condition's move (Encore, Disable, locked and two-turn moves, partial trap source move)
    pub mv: MoveId,
    /// side * 4 + slot of the Pokémon that caused it, or NO_MON
    pub source: u8,
    /// lockedmove trueDuration, confusion time, Stockpile layers, bound divisor, Counter slot set
    pub data: i8,
    /// Stockpile Def gained; Focus Punch lost focus; Dragon Cheer Dragon type
    pub data2: i8,
    /// Stockpile SpD gained
    pub data3: i8,
    /// linked to the condition's counterpart on `source` (Showdown's linkedPokemon: trapped and trapper)
    pub linked: bool,
}

/// One entry of Showdown's pokemon.attackedBy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Attack {
    /// side * 4 + slot of the attacker
    pub source: u8,
    /// Damage dealt.
    pub damage: u16,
    /// damageValue was a number (a hit that dealt damage, 0 included)
    pub numeric: bool,
    /// The attack was this turn.
    pub this_turn: bool,
    /// the attacker's position when it attacked (the slot of getLastDamagedBy)
    pub pos: u8,
}

/// pokemon.moveThisTurnResult: undefined, null, false or true.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MoveResult {
    /// `undefined`: no move tried.
    #[default]
    Undefined,
    /// `null`.
    Null,
    /// `false`: the move failed.
    False,
    /// `true`: the move worked.
    True,
}

/// A side condition or a slot condition (Showdown's EffectState on side.sideConditions or slotConditions).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SideCond {
    /// The condition.
    pub id: Cond,
    /// Layers of a stacking hazard (Spikes, Toxic Spikes).
    pub layers: u8,
    /// Turns left; 0 = none or permanent.
    pub duration: i8,
    /// order of creation (Showdown's effectOrder), for hazards that tie
    pub order: u16,
    /// Wish: the HP it heals; Future Sight: the move
    pub data: i16,
    /// side * 4 + slot of the Pokémon that set it, or NO_MON
    pub source: u8,
    /// Wish: startingTurn; Future Sight: endingTurn
    pub turn: u16,
}

/// A weather, terrain or field condition on the field.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FieldCond {
    /// The condition (NONE: none).
    pub id: Cond,
    /// 0 = none or permanent
    pub duration: i8,
    /// a pseudo-weather's state has had its target set by one of its event handlers (Showdown sets
    /// effectState.target when a handler runs; until then the handler sorts with a condition's sub-order)
    pub targeted: bool,
}

/// One brought Pokémon: Showdown's Pokemon object, the fields the resolver reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mon {
    /// the form now
    pub species: SpeciesId,
    /// Showdown's baseSpecies: the form it returns to on switching (a Mega stays Mega)
    pub base_species: SpeciesId,
    /// as brought
    pub set_species: SpeciesId,
    /// the first `ntypes` entries are the types; Typeless is Showdown's "???"
    pub types: [Type; 2],
    /// How many entries of `types` are types (1 or 2).
    pub ntypes: u8,
    /// Forest's Curse and Trick-or-Treat; Typeless when none
    pub added_type: Type,
    /// The ability now.
    pub ability: AbilityId,
    /// The ability as brought (restored on switching out).
    pub base_ability: AbilityId,
    /// The item held (NONE: nothing).
    pub item: ItemId,
    /// Current HP.
    pub hp: u16,
    /// Max HP now.
    pub maxhp: u16,
    /// Max HP of the set's own form.
    pub base_maxhp: u16,
    /// atk, def, spa, spd, spe before stages (storedStats)
    pub stats: [u16; 5],
    /// stat points by stat (hp first) and nature, to recompute stats on a form change
    pub evs: [u8; 6],
    /// Nature index (alphabetical, as `NATURES`).
    pub nature: u8,
    /// Level (50).
    pub level: u8,
    /// Major status.
    pub status: Status,
    /// sleep or freeze counter (Showdown's statusState.time)
    pub status_time: i8,
    /// Toxic's counter (damage n/16).
    pub tox_stage: u8,
    /// Move slots; the first `nmoves` are used.
    pub moves: [MoveSlot; 4],
    /// the own move slots while `moves` holds borrowed ones (Transform, Mimic); PP lives in `moves`
    pub base_moves: [MoveSlot; 4],
    /// Transformed (pokemon.transformed).
    pub transformed: bool,
    /// How many move slots are used.
    pub nmoves: u8,
    /// atk, def, spa, spd, spe, accuracy, evasion
    pub boosts: [i8; 7],
    /// Fainted.
    pub fainted: bool,
    /// Its faint is queued and not yet run.
    pub faint_queued: bool,
    /// pokemon.isActive.
    pub is_active: bool,
    /// pokemon.isStarted: its switch-in effects have run.
    pub is_started: bool,
    /// pokemon.lastMove.
    pub last_move: MoveId,
    /// pokemon.lastMoveUsed.
    pub last_move_used: MoveId,
    /// lastMoveUsed.type after ModifyType (Conversion 2); Typeless: the move's own type
    pub last_move_used_type: Type,
    /// pokemon.moveThisTurn.
    pub move_this_turn: MoveId,
    /// pokemon.activeTurns.
    pub active_turns: u16,
    /// pokemon.activeMoveActions.
    pub active_move_actions: u16,
    /// Showdown's pokemon.speed: the action speed as last updated
    pub speed: i32,
    /// Weight in hectograms (the form's).
    pub weight_hg: u32,
    /// the form this Pokémon can Mega Evolve into now (Showdown's canMegaEvo)
    pub can_mega: Option<SpeciesId>,
    /// pokemon.switchFlag: it must switch out.
    pub switch_flag: bool,
    /// the move that set switch_flag (pivot moves), NONE for a faint replacement
    pub switch_flag_move: MoveId,
    /// pokemon.forceSwitchFlag: dragged out.
    pub force_switch_flag: bool,
    /// pokemon.moveThisTurnResult.
    pub move_this_turn_result: MoveResult,
    /// pokemon.moveLastTurnResult.
    pub move_last_turn_result: MoveResult,
    /// pokemon.statsRaisedThisTurn.
    pub stats_raised_this_turn: bool,
    /// pokemon.statsLoweredThisTurn.
    pub stats_lowered_this_turn: bool,
    /// Showdown's skipPursuit: the switch-out step already ran (pivot, Baton Pass, Shed Tail)
    pub skip_pursuit: bool,
    /// pokemon.attackedBy; the first `nattacked` are used.
    pub attacked: [Attack; MAX_ATTACKS],
    /// How many entries of `attacked` are used.
    pub nattacked: u8,
    /// pokemon.lastDamage.
    pub last_damage: u16,
    /// pokemon.hurtThisTurn (None: null).
    pub hurt_this_turn: Option<u16>,
    /// pokemon.timesAttacked (Rage Fist).
    pub times_attacked: u8,
    /// pokemon.newlySwitched.
    pub newly_switched: bool,
    /// pokemon.trapped.
    pub trapped: bool,
    /// the trap is an ability's (Shadow Tag, Arena Trap, Magnet Pull): the request still offers switches
    pub trap_hidden: bool,
    /// 0 none, 1 male, 2 female.
    pub gender: u8,
    /// abilityState.effectOrder
    pub ab_order: u16,
    /// abilityState flags (abilities.rs `abf`)
    pub ab_flags: u8,
    /// abilityState data of the ability (Supreme Overlord's fallen, Gorilla Tactics' move)
    pub ab_data: i16,
    /// once-per-battle ability flags kept on the Pokémon (abilities.rs `abb`)
    pub ab_battle: u8,
    /// Illusion's disguise is up (pokemon.illusion)
    pub illusion: bool,
    /// pokemon.beingCalledBack: switching out
    pub being_called_back: bool,
    /// pokemon.lastItem: the item last used or eaten (Recycle, Harvest, Pickup)
    pub last_item: ItemId,
    /// pokemon.ateBerry.
    pub ate_berry: bool,
    /// pokemon.usedItemThisTurn.
    pub used_item_this_turn: bool,
    /// itemState.effectOrder
    pub item_order: u16,
    /// lastMoveTargetLoc: 1 the foe's position, -1 its own, 0 none
    pub last_move_tloc: i8,
    /// a second abilityState counter (Cud Chew's)
    pub ab_count: i8,
}

impl Mon {
    /// The stage of boost index `i`.
    pub fn boost(&self, i: usize) -> i8 {
        self.boosts[i]
    }
    /// the base types (no added type, no Roost)
    pub fn has_type(&self, t: Type) -> bool {
        self.types[..self.ntypes as usize].contains(&t)
    }
    /// Sets the base types (at most two) and clears the added type.
    pub fn set_types(&mut self, t: &[Type]) {
        self.ntypes = t.len().min(2) as u8;
        self.types = [Type::Typeless; 2];
        self.types[..t.len().min(2)].copy_from_slice(&t[..t.len().min(2)]);
        self.added_type = Type::Typeless;
    }
    /// The entries of pokemon.attackedBy.
    pub fn attacks(&self) -> &[Attack] {
        &self.attacked[..self.nattacked as usize]
    }
    /// The move slots in use.
    pub fn moves(&self) -> &[MoveSlot] {
        &self.moves[..self.nmoves as usize]
    }
}

/// What a side is asked for (Showdown's request types).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Request {
    /// no decision (Showdown's wait)
    #[default]
    Wait,
    /// team preview
    TeamPreview,
    /// a normal turn
    Move,
    /// must switch (faint replacement, pivot)
    Switch,
}

/// What one position of a side holds besides the Pokémon standing there: that Pokémon's volatiles and
/// boost view (they go with it when it leaves) and the position's slot conditions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Position {
    /// Volatiles of the Pokémon standing here; the first `nvolatiles` are used.
    pub volatiles: [Volatile; MAX_VOLATILES],
    /// How many volatiles are held.
    pub nvolatiles: u8,
    /// slot conditions (Wish, Future Sight, Healing Wish, Revival Blessing)
    pub slot_conds: [SideCond; MAX_SLOT_CONDS],
    /// How many slot conditions are held.
    pub nslot_conds: u8,
    /// Opportunist's abilityState.boosts (None when it has no table)
    pub opp_boosts: Option<super::events::Boosts>,
    /// Mirror Herb's itemState.boosts: the foes' raised stages to copy (None when nothing is recorded)
    pub mirror_boosts: Option<super::events::Boosts>,
}

impl Position {
    /// The volatiles held.
    pub fn volatiles(&self) -> &[Volatile] {
        &self.volatiles[..self.nvolatiles as usize]
    }
    /// The index of volatile `c`.
    #[inline]
    pub fn vol_index(&self, c: Cond) -> Option<usize> {
        self.volatiles[..self.nvolatiles as usize].iter().position(|v| v.id == c)
    }
    /// Volatile `c` is held.
    #[inline]
    pub fn has_vol(&self, c: Cond) -> bool {
        self.vol_index(c).is_some()
    }
    /// Volatile `c`.
    pub fn vol(&self, c: Cond) -> Option<&Volatile> {
        self.vol_index(c).map(|i| &self.volatiles[i])
    }
    /// Volatile `c`, mutable.
    pub fn vol_mut(&mut self, c: Cond) -> Option<&mut Volatile> {
        self.vol_index(c).map(move |i| &mut self.volatiles[i])
    }
    /// deletes a volatile without its End handler (Showdown's `delete pokemon.volatiles[id]`)
    pub fn delete_vol(&mut self, c: Cond) -> bool {
        let Some(i) = self.vol_index(c) else { return false };
        let n = self.nvolatiles as usize;
        self.volatiles.copy_within(i + 1..n, i);
        self.volatiles[n - 1] = Volatile::default();
        self.nvolatiles -= 1;
        true
    }
    /// removes every volatile (no End handlers)
    pub fn clear_vols(&mut self) {
        self.nvolatiles = 0;
        self.volatiles = [Volatile::default(); MAX_VOLATILES];
    }
    /// The slot conditions held.
    pub fn slot_conds(&self) -> &[SideCond] {
        &self.slot_conds[..self.nslot_conds as usize]
    }
    /// Slot condition `c`.
    pub fn slot_cond(&self, c: Cond) -> Option<&SideCond> {
        self.slot_conds().iter().find(|x| x.id == c)
    }
    /// removes a slot condition without its End handler
    pub fn delete_slot_cond(&mut self, c: Cond) -> bool {
        let n = self.nslot_conds as usize;
        let Some(i) = self.slot_conds[..n].iter().position(|y| y.id == c) else { return false };
        self.slot_conds.copy_within(i + 1..n, i);
        self.slot_conds[n - 1] = SideCond::default();
        self.nslot_conds -= 1;
        true
    }
}

/// One side of the battle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Side {
    /// the brought Pokémon by team slot (the first `State::team_n` are used)
    pub mons: [Mon; MAX_TEAM],
    /// the team slot standing at each position (0 = left), or NO_SLOT; a fainted Pokémon keeps its
    /// position until it is replaced
    pub active: [u8; MAX_ACTIVE],
    /// What each position holds.
    pub pos: [Position; MAX_ACTIVE],
    /// side.pokemonLeft: brought Pokémon not fainted.
    pub pokemon_left: u8,
    /// side.totalFainted.
    pub total_fainted: u8,
    /// side.faintedThisTurn.
    pub fainted_this_turn: bool,
    /// side.faintedLastTurn.
    pub fainted_last_turn: bool,
    /// Side conditions; the first `nconds` are used.
    pub conds: [SideCond; MAX_SIDE_CONDS],
    /// How many side conditions are held.
    pub nconds: u8,
    /// The side's request now.
    pub request: Request,
    /// a Pokémon of this side has Mega Evolved (Showdown sets canMegaEvo false on the whole side)
    pub mega_spent: bool,
    /// what refused choices revealed for this request: the hidden trap (bit 0), a hidden disabled move
    /// (bit 1 + its position)
    pub revealed: u8,
    /// slots in Showdown's side.pokemon order (the actives first; a switch swaps two); the first
    /// `State::team_n` are used, the rest are NO_SLOT
    pub order: [u8; MAX_TEAM],
}

impl Default for Side {
    fn default() -> Side {
        Side {
            mons: [Mon::default(); MAX_TEAM],
            active: [NO_SLOT; MAX_ACTIVE],
            pos: [Position::default(); MAX_ACTIVE],
            pokemon_left: 0,
            total_fainted: 0,
            fainted_this_turn: false,
            fainted_last_turn: false,
            conds: [SideCond::default(); MAX_SIDE_CONDS],
            nconds: 0,
            request: Request::default(),
            mega_spent: false,
            revealed: 0,
            order: [NO_SLOT; MAX_TEAM],
        }
    }
}

impl Side {
    /// the team slot at position `pos`
    #[inline]
    pub fn slot_at(&self, pos: usize) -> Option<usize> {
        match self.active[pos] {
            NO_SLOT => None,
            s => Some(s as usize),
        }
    }
    /// the position team slot `slot` stands at
    #[inline]
    pub fn pos_of_slot(&self, slot: usize) -> Option<usize> {
        (0..MAX_ACTIVE).find(|&i| self.active[i] as usize == slot)
    }
    /// any position is occupied
    #[inline]
    pub fn any_active(&self) -> bool {
        self.active.iter().any(|&x| x != NO_SLOT)
    }
    /// The side conditions held.
    pub fn conds(&self) -> &[SideCond] {
        &self.conds[..self.nconds as usize]
    }
    /// any position holds a volatile
    #[inline]
    pub fn any_vols(&self) -> bool {
        self.pos.iter().any(|x| x.nvolatiles != 0)
    }
    /// any position holds a slot condition
    #[inline]
    pub fn any_slot_conds(&self) -> bool {
        self.pos.iter().any(|x| x.nslot_conds != 0)
    }
    /// The side has Mega Evolved this battle.
    pub fn mega_used(&self) -> bool {
        self.mons.iter().any(|m| m.species.data().is_mega) || self.mega_spent
    }
    /// singles: the slot at the side's one position, or slot 0 before any Pokémon is in
    #[inline]
    pub fn single_slot(&self) -> usize {
        self.slot_at(0).unwrap_or(0)
    }
    /// singles: the Pokémon at the side's one position (slot 0 before any is in)
    #[inline]
    pub fn single_mon(&self) -> &Mon {
        &self.mons[self.single_slot()]
    }
    /// singles: the Pokémon at the side's one position, mutable.
    #[inline]
    pub fn single_mon_mut(&mut self) -> &mut Mon {
        let s = self.single_slot();
        &mut self.mons[s]
    }
    /// singles: a Pokémon stands at the side's one position
    #[inline]
    pub fn single_occupied(&self) -> bool {
        self.active[0] != NO_SLOT
    }
    /// singles: what the side's one position holds
    #[inline]
    pub fn single_pos(&self) -> &Position {
        &self.pos[0]
    }
    /// singles: what the side's one position holds, mutable.
    #[inline]
    pub fn single_pos_mut(&mut self) -> &mut Position {
        &mut self.pos[0]
    }
}

/// Pokémon references in a fixed order (at most every position of both sides); `Copy`, so a caller can
/// change the State while it walks them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pks {
    v: [(usize, usize); SIDES * MAX_ACTIVE],
    n: u8,
}

impl Pks {
    /// Appends a Pokémon (it must not be full).
    #[inline]
    pub fn push(&mut self, p: (usize, usize)) {
        self.v[self.n as usize] = p;
        self.n += 1;
    }
    /// How many it holds.
    #[inline]
    pub fn len(&self) -> usize {
        self.n as usize
    }
    /// It holds none.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.n == 0
    }
    /// The references held.
    #[inline]
    pub fn as_slice(&self) -> &[(usize, usize)] {
        &self.v[..self.n as usize]
    }
    /// The references held, mutable.
    #[inline]
    pub fn as_mut_slice(&mut self) -> &mut [(usize, usize)] {
        &mut self.v[..self.n as usize]
    }
    /// Whether `p` is held.
    pub fn contains(&self, p: (usize, usize)) -> bool {
        self.as_slice().contains(&p)
    }
    /// The first reference.
    pub fn first(&self) -> Option<(usize, usize)> {
        self.as_slice().first().copied()
    }
    /// The references, by value.
    pub fn iter(&self) -> std::iter::Copied<std::slice::Iter<'_, (usize, usize)>> {
        self.as_slice().iter().copied()
    }
}

impl IntoIterator for Pks {
    type Item = (usize, usize);
    type IntoIter = std::iter::Take<std::array::IntoIter<(usize, usize), { SIDES * MAX_ACTIVE }>>;
    fn into_iter(self) -> Self::IntoIter {
        IntoIterator::into_iter(self.v).take(self.n as usize)
    }
}

/// The field: weather, terrain and field conditions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Field {
    /// The weather.
    pub weather: FieldCond,
    /// The terrain.
    pub terrain: FieldCond,
    /// Field conditions (Trick Room, Gravity, ...); the first `npseudo` are used.
    pub pseudo: [FieldCond; MAX_PSEUDO],
    /// How many field conditions are up.
    pub npseudo: u8,
}

/// The kind of a queued action (Showdown's action choices).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ActionKind {
    /// The battle's start.
    #[default]
    Start,
    /// A switch in the middle of a turn (a pivot or a replacement), run at once.
    InstaSwitch,
    /// The turn's beforeTurn step.
    BeforeTurn,
    /// The switch-in effects of a Pokémon that came in.
    RunSwitch,
    /// A switch.
    Switch,
    /// Mega Evolution.
    MegaEvo,
    /// A move.
    Move,
    /// The end of the turn.
    Residual,
    /// Counter, Mirror Coat: beforeTurnCallback (order 5)
    BeforeTurnMove,
    /// Focus Punch, Beak Blast, Chilly Reception: priorityChargeCallback (order 107)
    PriorityChargeMove,
    /// the choice after Revival Blessing (order 6): `target` is the fainted slot revived
    RevivalBlessing,
}

/// A queued action (Showdown's Action), sorted by order, priority, speed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Action {
    /// The action's kind.
    pub kind: ActionKind,
    /// Showdown's action order (lower first).
    pub order: u16,
    /// move priority in tenths (fractional priority is 0.1)
    pub priority: i16,
    /// The acting Pokémon's speed when the action was queued.
    pub speed: i32,
    /// Sub-order among equal order, priority and speed.
    pub sub_order: i16,
    /// the acting Pokémon: side and slot; side 0xFF = none
    pub side: u8,
    /// The acting Pokémon's team slot.
    pub slot: u8,
    /// switch target slot
    pub target: u8,
    /// position in the move list, or 0xFF for Struggle
    pub move_index: u8,
    /// The move.
    pub mv: MoveId,
    /// The Pokémon Mega Evolves with this move.
    pub mega: bool,
    /// the action's sourceEffect: the pivot move of an instaswitch, Round when prioritized
    pub source_effect: MoveId,
    /// fractionalPriority in tenths (Quick Draw, Mycelium Might, Stall)
    pub frac: i8,
    /// the action move's pranksterBoosted
    pub prankster: bool,
    /// targetLoc: 1 the foe's position, -1 the user's own
    pub tloc: i8,
    /// originalTarget: the Pokémon at `tloc` when the action was resolved (side * 4 + slot), or NO_MON
    pub orig_target: u8,
    /// Champions resolveAction: Curse by a user that was not a Ghost then targets the user
    pub curse_self: bool,
}

impl Action {
    /// The action belongs to a Pokémon (not a field action).
    pub fn has_pokemon(&self) -> bool {
        self.side != 0xFF
    }
}

/// The action queue (Showdown's battle.queue).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Queue {
    /// The actions; the first `len` are queued, next first.
    pub list: [Action; MAX_QUEUE],
    /// How many actions are queued.
    pub len: u8,
}

impl Queue {
    /// The queued actions, next first.
    pub fn as_slice(&self) -> &[Action] {
        &self.list[..self.len as usize]
    }
    /// The queued actions, mutable.
    pub fn as_mut_slice(&mut self) -> &mut [Action] {
        &mut self.list[..self.len as usize]
    }
    /// Appends an action; panics when the queue is full.
    pub fn push(&mut self, a: Action) {
        assert!((self.len as usize) < MAX_QUEUE, "action queue full");
        self.list[self.len as usize] = a;
        self.len += 1;
    }
    /// Inserts an action at index `i`.
    pub fn insert(&mut self, i: usize, a: Action) {
        assert!((self.len as usize) < MAX_QUEUE, "action queue full");
        let n = self.len as usize;
        self.list.copy_within(i..n, i + 1);
        self.list[i] = a;
        self.len += 1;
    }
    /// Takes the next action.
    pub fn shift(&mut self) -> Option<Action> {
        if self.len == 0 {
            return None;
        }
        let a = self.list[0];
        let n = self.len as usize;
        self.list.copy_within(1..n, 0);
        self.len -= 1;
        Some(a)
    }
    /// The next action.
    pub fn peek(&self) -> Option<&Action> {
        self.as_slice().first()
    }
    /// Removes the action at index `i`.
    pub fn remove(&mut self, i: usize) {
        let n = self.len as usize;
        self.list.copy_within(i + 1..n, i);
        self.len -= 1;
    }
    /// Empties the queue.
    pub fn clear(&mut self) {
        self.len = 0;
    }
}

/// What the battle met that the resolver does not play: an effect whose handler at a hook point has no
/// implementation, or move data the resolver does not apply. A battle with any of these is not exact.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Unimplemented {
    /// Unimplemented handlers met, counting repeats.
    pub count: u32,
    /// the first distinct entries: (effect kind 0 move, 1 ability, 2 item, 3 condition; id; hook)
    pub first: [(u8, u16, u8); MAX_UNIMPL],
    /// How many entries of `first` are used.
    pub nfirst: u8,
}

/// The battle's result.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Winner {
    /// Not decided.
    #[default]
    None,
    /// This side won.
    Side(u8),
    /// A tie.
    Tie,
}

/// A queued faint (Showdown's faintQueue entry).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FaintEntry {
    /// The fainting Pokémon's side.
    pub side: u8,
    /// Its team slot.
    pub slot: u8,
    /// the faint's source Pokémon (side * 4 + slot) or NO_MON, and whether its effect was a move
    pub source: u8,
    /// Its effect was a move.
    pub by_move: bool,
    /// the move was a future attack (Destiny Bond does not take its user)
    pub future: bool,
}

/// One battle: every field is a plain value, so the whole State is `Copy` (see the module header).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    /// positions per side: 1 singles, 2 doubles
    pub active_n: u8,
    /// brought Pokémon per side: 3 singles, 4 doubles
    pub team_n: u8,
    /// Both sides.
    pub sides: [Side; SIDES],
    /// The field.
    pub field: Field,
    /// The turn number (0 before turn 1).
    pub turn: u16,
    /// The battle is over.
    pub ended: bool,
    /// The result once ended.
    pub winner: Winner,
    /// battle.midTurn: the turn's actions are under way.
    pub mid_turn: bool,
    /// the battle-wide request state (Showdown's requestState)
    pub request: Request,
    /// The action queue.
    pub queue: Queue,
    /// Queued faints; the first `nfaints` are used.
    pub faint_queue: [FaintEntry; MAX_FAINTS],
    /// How many faints are queued.
    pub nfaints: u8,
    /// creation counter for conditions (effectOrder)
    pub effect_order: u16,
    /// What the battle met that the resolver does not play.
    pub unimpl: Unimplemented,
    /// no Pokémon of the battle has had an ability or item with handlers: lets the hook points skip
    /// their scan while no condition is in play either (false, the safe value, by default)
    pub no_holder_fx: bool,
    /// the events the abilities that can be in this battle have handlers for (each ability a Pokémon is
    /// given is added), so an event no ability can handle skips the ability checks
    pub ab_union: u128,
    /// the same for the items that can be in this battle
    pub it_union: u128,
    /// the move being executed (Showdown's activeMove), for hooks
    pub active_move: MoveId,
    /// battle.activePokemon (side * 4 + slot) or NO_MON
    pub active_pokemon: u8,
    /// battle.activeTarget (side * 4 + slot) or NO_MON
    pub active_target: u8,
    /// battle.lastMove: the last move that finished as an action (Copycat)
    pub last_move: MoveId,
    /// counter of ActiveMove uses
    pub active_uid: u32,
}

/// A singles State with nothing in it (`start` fills it).
impl Default for State {
    fn default() -> State {
        State {
            active_n: 1,
            team_n: SINGLES_TEAM as u8,
            sides: [Side::default(); SIDES],
            field: Field::default(),
            turn: 0,
            ended: false,
            winner: Winner::default(),
            mid_turn: false,
            request: Request::default(),
            queue: Queue::default(),
            faint_queue: [FaintEntry::default(); MAX_FAINTS],
            nfaints: 0,
            effect_order: 0,
            unimpl: Unimplemented::default(),
            no_holder_fx: false,
            ab_union: 0,
            it_union: 0,
            active_move: MoveId::default(),
            active_pokemon: 0,
            active_target: 0,
            last_move: MoveId::default(),
            active_uid: 0,
        }
    }
}

type Pk = (usize, usize);

impl State {
    /// The Pokémon of `side` at team slot `slot`.
    pub fn mon(&self, side: usize, slot: usize) -> &Mon {
        &self.sides[side].mons[slot]
    }
    /// The Pokémon of `side` at team slot `slot`, mutable.
    pub fn mon_mut(&mut self, side: usize, slot: usize) -> &mut Mon {
        &mut self.sides[side].mons[slot]
    }
    /// The turn under way still has its end to play: its Residual action is queued (a replace asked in
    /// the middle of a turn, not one at its end or before turn 1).
    pub fn turn_unfinished(&self) -> bool {
        self.queue.as_slice().iter().any(|a| a.kind == ActionKind::Residual)
    }
    /// the brought Pokémon of a side
    #[inline]
    pub fn team(&self, side: usize) -> &[Mon] {
        &self.sides[side].mons[..self.team_n as usize]
    }
    /// The brought Pokémon of a side, mutable.
    #[inline]
    pub fn team_mut(&mut self, side: usize) -> &mut [Mon] {
        let n = self.team_n as usize;
        &mut self.sides[side].mons[..n]
    }
    /// a side's slots in Showdown's side.pokemon order
    #[inline]
    pub fn order(&self, side: usize) -> &[u8] {
        &self.sides[side].order[..self.team_n as usize]
    }

    // ------------------------------------------------------------------------------------------ positions

    /// the position a Pokémon stands at (None when it is not in play)
    #[inline]
    pub fn pos_of(&self, p: Pk) -> Option<usize> {
        self.sides[p.0].pos_of_slot(p.1)
    }
    /// the Pokémon at a position
    #[inline]
    pub fn at(&self, side: usize, pos: usize) -> Option<Pk> {
        self.sides[side].slot_at(pos).map(|s| (side, s))
    }
    /// what the position of a Pokémon in play holds
    #[inline]
    pub fn position(&self, p: Pk) -> Option<&Position> {
        self.pos_of(p).map(|i| &self.sides[p.0].pos[i])
    }
    /// What the position of a Pokémon in play holds, mutable.
    #[inline]
    pub fn position_mut(&mut self, p: Pk) -> Option<&mut Position> {
        self.pos_of(p).map(move |i| &mut self.sides[p.0].pos[i])
    }
    /// the volatiles of a Pokémon in play (none when it is not)
    #[inline]
    pub fn vols(&self, p: Pk) -> &[Volatile] {
        match self.position(p) {
            Some(x) => x.volatiles(),
            None => &[],
        }
    }
    /// the Pokémon at a side's positions, left to right (fainted ones included)
    #[inline]
    pub fn actives(&self, side: usize) -> Pks {
        let mut out = Pks::default();
        let sd = &self.sides[side];
        for i in 0..MAX_ACTIVE {
            if let Some(s) = sd.slot_at(i) {
                out.push((side, s));
            }
        }
        out
    }
    /// the Pokémon at every position: side 0 left to right, then side 1
    #[inline]
    pub fn all_actives(&self) -> Pks {
        let mut out = Pks::default();
        for side in 0..SIDES {
            for p in self.actives(side) {
                out.push(p);
            }
        }
        out
    }
    /// pokemon.foes(all): the foe side's Pokémon in play (with HP left unless `all`)
    pub fn foes(&self, p: Pk, all: bool) -> Pks {
        self.side_allies(1 - p.0, all)
    }
    /// side.allies(all): a side's Pokémon in play (with HP left unless `all`), the Pokémon itself included
    pub fn side_allies(&self, side: usize, all: bool) -> Pks {
        let mut out = Pks::default();
        for q in self.actives(side) {
            if all || self.mon(q.0, q.1).hp > 0 {
                out.push(q);
            }
        }
        out
    }
    /// pokemon.allies(): the own side's other Pokémon in play with HP left
    pub fn allies(&self, p: Pk) -> Pks {
        let mut out = Pks::default();
        for q in self.side_allies(p.0, false) {
            if q != p {
                out.push(q);
            }
        }
        out
    }
    /// pokemon.isAdjacent with at most two positions per side: two different Pokémon, neither fainted
    pub fn adjacent(&self, a: Pk, b: Pk) -> bool {
        a != b && !self.mon(a.0, a.1).fainted && !self.mon(b.0, b.1).fainted
    }
    /// pokemon.adjacentFoes(): with at most two positions per side, every foe with HP left
    pub fn adjacent_foes(&self, p: Pk) -> Pks {
        self.foes(p, false)
    }
    /// pokemon.adjacentAllies()
    pub fn adjacent_allies(&self, p: Pk) -> Pks {
        let mut out = Pks::default();
        for q in self.side_allies(p.0, false) {
            if self.adjacent(p, q) {
                out.push(q);
            }
        }
        out
    }
    /// pokemon.getLocOf(target) from `user`: +1, +2 the foe's left and right positions, -1, -2 its own
    pub fn loc_of(&self, user: Pk, target: Pk) -> Option<i8> {
        let pos = self.pos_of(target)? as i8 + 1;
        Some(if target.0 == user.0 { -pos } else { pos })
    }
    /// pokemon.getAtLoc(loc) from `user` (None for 0, a position out of range or an empty one)
    pub fn at_loc(&self, user: Pk, loc: i8) -> Option<Pk> {
        if loc == 0 || loc.unsigned_abs() as usize > self.active_n as usize {
            return None;
        }
        let side = if loc < 0 { user.0 } else { 1 - user.0 };
        self.at(side, loc.unsigned_abs() as usize - 1)
    }

    // ------------------------------------------------------------------------------------------ singles

    /// singles: the Pokémon at a side's one position
    #[inline]
    pub fn single_active(&self, side: usize) -> Option<Pk> {
        self.at(side, 0)
    }
    /// singles: the Pokémon at a side's one position (slot 0 before any is in)
    #[inline]
    pub fn single_mon(&self, side: usize) -> &Mon {
        self.sides[side].single_mon()
    }
    /// singles: the Pokémon at a side's one position, mutable.
    #[inline]
    pub fn single_mon_mut(&mut self, side: usize) -> &mut Mon {
        self.sides[side].single_mon_mut()
    }
    /// singles: what a side's one position holds
    #[inline]
    pub fn single_pos(&self, side: usize) -> &Position {
        &self.sides[side].pos[0]
    }
    /// singles: what a side's one position holds, mutable.
    #[inline]
    pub fn single_pos_mut(&mut self, side: usize) -> &mut Position {
        &mut self.sides[side].pos[0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copy<T: Copy>() {}

    #[test]
    fn state_is_copy() {
        copy::<State>();
        println!("size_of::<State>() = {}", std::mem::size_of::<State>());
    }

    /// two positions a side: slots 0 and 2 on side 0, slot 1 alone at the right of side 1
    fn doubles() -> State {
        let mut s = State { active_n: 2, team_n: 4, ..State::default() };
        for side in 0..SIDES {
            for m in s.sides[side].mons.iter_mut() {
                m.hp = 10;
            }
        }
        s.sides[0].active = [0, 2];
        s.sides[1].active = [NO_SLOT, 1];
        s
    }

    #[test]
    fn positions_and_neighbours() {
        let s = doubles();
        assert_eq!(s.pos_of((0, 2)), Some(1));
        assert_eq!(s.pos_of((0, 1)), None);
        assert_eq!(s.at(1, 0), None);
        assert_eq!(s.at(1, 1), Some((1, 1)));
        assert_eq!(s.actives(0).as_slice(), &[(0, 0), (0, 2)]);
        assert_eq!(s.all_actives().as_slice(), &[(0, 0), (0, 2), (1, 1)]);
        assert_eq!(s.foes((1, 1), false).as_slice(), &[(0, 0), (0, 2)]);
        assert_eq!(s.allies((0, 0)).as_slice(), &[(0, 2)]);
        assert_eq!(s.adjacent_allies((0, 2)).as_slice(), &[(0, 0)]);
        assert_eq!(s.adjacent_foes((0, 0)).as_slice(), &[(1, 1)]);
        let mut f = s;
        f.sides[0].mons[2].hp = 0;
        f.sides[0].mons[2].fainted = true;
        assert_eq!(f.foes((1, 1), false).as_slice(), &[(0, 0)]);
        assert_eq!(f.foes((1, 1), true).as_slice(), &[(0, 0), (0, 2)]);
        assert!(f.allies((0, 0)).is_empty());
    }

    #[test]
    fn locations_follow_showdown() {
        let s = doubles();
        let user = (0, 0);
        assert_eq!(s.loc_of(user, (1, 1)), Some(2));
        assert_eq!(s.loc_of(user, (0, 2)), Some(-2));
        assert_eq!(s.loc_of(user, (0, 0)), Some(-1));
        assert_eq!(s.loc_of(user, (0, 1)), None);
        assert_eq!(s.at_loc(user, 2), Some((1, 1)));
        assert_eq!(s.at_loc(user, 1), None);
        assert_eq!(s.at_loc(user, -2), Some((0, 2)));
        assert_eq!(s.at_loc(user, 0), None);
        assert_eq!(s.at_loc(user, 3), None);
        for p in s.all_actives() {
            for q in s.all_actives() {
                assert_eq!(s.at_loc(p, s.loc_of(p, q).unwrap()), Some(q));
            }
        }
        // singles: +1 the foe, -1 the user
        let mut t = State::default();
        t.sides[0].active[0] = 1;
        t.sides[1].active[0] = 2;
        assert_eq!(t.loc_of((0, 1), (1, 2)), Some(1));
        assert_eq!(t.at_loc((0, 1), -1), Some((0, 1)));
        assert_eq!(t.at_loc((0, 1), 2), None);
        assert_eq!(t.single_active(1), Some((1, 2)));
    }
}
