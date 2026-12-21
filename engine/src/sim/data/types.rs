//! Types of the generated tables (`generated.rs`). Ids are dense indices into the tables; index 0 of the
//! move, item, ability and condition tables is "none".

/// A species or form: an index into `SPECIES`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct SpeciesId(pub u16);
/// A move: an index into `MOVES` (0: none).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct MoveId(pub u16);
/// An item: an index into `ITEMS` (0: none).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct ItemId(pub u16);
/// An ability: an index into `ABILITIES` (0: none).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct AbilityId(pub u16);
/// A condition: status, volatile, side, slot or field condition, weather or terrain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct Cond(pub u16);

impl MoveId {
    /// No move.
    pub const NONE: MoveId = MoveId(0);
    /// Whether this is [`MoveId::NONE`].
    pub fn is_none(self) -> bool {
        self.0 == 0
    }
}
impl ItemId {
    /// No item.
    pub const NONE: ItemId = ItemId(0);
    /// Whether this is [`ItemId::NONE`].
    pub fn is_none(self) -> bool {
        self.0 == 0
    }
}
impl AbilityId {
    /// No ability.
    pub const NONE: AbilityId = AbilityId(0);
}
impl Cond {
    /// No condition.
    pub const NONE: Cond = Cond(0);
    /// Whether this is [`Cond::NONE`].
    pub fn is_none(self) -> bool {
        self.0 == 0
    }
}

/// A Pokémon or move type, in Showdown's type-chart order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
#[repr(u8)]
pub enum Type {
    Bug,
    Dark,
    Dragon,
    Electric,
    Fairy,
    Fighting,
    Fire,
    Flying,
    Ghost,
    Grass,
    Ground,
    Ice,
    Normal,
    Poison,
    Psychic,
    Rock,
    Steel,
    Water,
    Stellar,
    /// Showdown's "???": no type (Struggle, a Pokémon with no second type)
    #[default]
    Typeless,
}

/// Showdown ids of the types, in [`Type`] order.
pub const TYPE_IDS: [&str; 20] = [
    "bug", "dark", "dragon", "electric", "fairy", "fighting", "fire", "flying", "ghost", "grass", "ground", "ice",
    "normal", "poison", "psychic", "rock", "steel", "water", "stellar", "???",
];

impl Type {
    /// Its Showdown id ("???" for Typeless).
    pub fn id(self) -> &'static str {
        TYPE_IDS[self as usize]
    }
    /// One of the eighteen types (not Stellar or Typeless).
    pub fn is_real(self) -> bool {
        (self as u8) < 18
    }
}

/// TYPE_CHART value for "does not affect".
pub const IMMUNE: i8 = 3;

/// A move's damage category.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Physical,
    Special,
    Status,
}

/// A move's target, as Showdown's `target` names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Normal,
    Self_,
    AllAdjacent,
    AdjacentAlly,
    Allies,
    AllAdjacentFoes,
    AdjacentAllyOrSelf,
    All,
    Any,
    AllySide,
    Scripted,
    AllyTeam,
    RandomNormal,
    FoeSide,
    AdjacentFoe,
}

/// A major status condition (None: healthy).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[repr(u8)]
pub enum Status {
    #[default]
    None,
    Brn,
    Par,
    Slp,
    Frz,
    Psn,
    Tox,
}

impl Status {
    /// Its Showdown id ("" for none).
    pub fn id(self) -> &'static str {
        ["", "brn", "par", "slp", "frz", "psn", "tox"][self as usize]
    }
}

/// A stat, in Showdown's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum Stat {
    Hp,
    Atk,
    Def,
    Spa,
    Spd,
    Spe,
}

/// Showdown ids of the stats, in [`Stat`] order.
pub const STAT_IDS: [&str; 6] = ["hp", "atk", "def", "spa", "spd", "spe"];
/// Boost order: atk, def, spa, spd, spe, accuracy, evasion.
pub const BOOST_IDS: [&str; 7] = ["atk", "def", "spa", "spd", "spe", "accuracy", "evasion"];
/// Index of accuracy in a boost table.
pub const B_ACC: usize = 5;
/// Index of evasion in a boost table.
pub const B_EVA: usize = 6;

impl Stat {
    /// Its Showdown id.
    pub fn id(self) -> &'static str {
        STAT_IDS[self as usize]
    }
    /// index into a boost table (Hp has none)
    pub fn boost_index(self) -> usize {
        self as usize - 1
    }
}

/// Never misses (Showdown's `accuracy: true`).
pub const ACC_ALWAYS: u8 = 255;

/// A move's fixed damage (Showdown's `damage`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FixedDamage {
    None,
    Level,
    Value(u16),
}

/// Whether a move is a one-hit KO move (Showdown's `ohko`; `Type`: fails on holders of that type).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ohko {
    No,
    Yes,
    Type(Type),
}

/// A move's user switch-out (Showdown's `selfSwitch`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelfSwitch {
    No,
    Yes,
    CopyVolatile,
    ShedTail,
}

/// Whether the user faints (Showdown's `selfdestruct`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelfDestruct {
    No,
    Always,
    IfHit,
}

/// A secondary effect or a move's `self` effect.
#[derive(Clone, Copy, Debug)]
pub struct HitEffect {
    /// None: always happens
    pub chance: Option<u8>,
    /// Stage changes on the target.
    pub boosts: Option<[i8; 7]>,
    /// Major status on the target.
    pub status: Status,
    /// Volatile condition on the target.
    pub volatile_status: Cond,
    /// Side condition set.
    pub side_condition: Cond,
    /// Field condition set.
    pub pseudo_weather: Cond,
    /// a secondary's own `self` effect
    pub self_boosts: Option<[i8; 7]>,
    /// Volatile condition on the user.
    pub self_volatile: Cond,
    /// has an `onHit` function in Showdown
    pub has_handler: bool,
}

/// One row of the move table: Showdown's move data as Rust fields.
#[derive(Debug)]
pub struct MoveData {
    /// Showdown id.
    pub id: &'static str,
    /// Display name.
    pub name: &'static str,
    /// Showdown's move number.
    pub num: i16,
    /// Type.
    pub ty: Type,
    /// Damage category.
    pub category: Category,
    /// Base power (0 for status moves and moves with their own power rule).
    pub base_power: u16,
    /// 1..=100, or ACC_ALWAYS
    pub accuracy: u8,
    /// Priority bracket.
    pub priority: i8,
    /// Base PP.
    pub pp: u8,
    /// PP with PP Ups (the table's; a ruleset may change it, see `Overrides`).
    pub max_pp: u8,
    /// PP Ups do not apply.
    pub no_pp_boosts: bool,
    /// Target.
    pub target: Target,
    /// Showdown move flags, as bits of `flag`.
    pub flags: u64,
    /// Critical-hit stage (Showdown's `critRatio`; 0 = not given).
    pub crit_ratio: u8,
    /// Always (true) or never (false) a critical hit.
    pub will_crit: Option<bool>,
    /// (min, max) hits; (0, 0) when not multi-hit
    pub multihit: (u8, u8),
    /// Showdown's `multihitType: 'parentalbond'`.
    pub multihit_parental_bond: bool,
    /// Share of damage dealt healed, as (num, den); (0, 0) none.
    pub drain: (u8, u8),
    /// Share of damage dealt taken as recoil, as (num, den); (0, 0) none.
    pub recoil: (u8, u8),
    /// Share of max HP healed, as (num, den); (0, 0) none.
    pub heal: (u8, u8),
    /// Fixed damage.
    pub damage: FixedDamage,
    /// One-hit KO kind.
    pub ohko: Ohko,
    /// Secondary effects.
    pub secondaries: &'static [HitEffect],
    /// Showdown's `self` effect.
    pub self_effect: Option<HitEffect>,
    /// Showdown's `selfBoost`: stage changes on the user after the hit.
    pub self_boost: Option<[i8; 7]>,
    /// Stage changes on the target (status moves).
    pub boosts: Option<[i8; 7]>,
    /// Major status inflicted (status moves).
    pub status: Status,
    /// Volatile condition inflicted.
    pub volatile_status: Cond,
    /// Side condition set.
    pub side_condition: Cond,
    /// Slot condition set.
    pub slot_condition: Cond,
    /// Weather set.
    pub weather: Cond,
    /// Terrain set.
    pub terrain: Cond,
    /// Field condition set.
    pub pseudo_weather: Cond,
    /// the move's own condition (Protect's volatile, Reflect's side condition, ...)
    pub condition: Cond,
    /// The user switches out.
    pub self_switch: SelfSwitch,
    /// The target is forced out (Roar, Dragon Tail).
    pub force_switch: bool,
    /// The user faints.
    pub selfdestruct: SelfDestruct,
    /// Showdown's `ignoreImmunity`.
    pub ignore_immunity: bool,
    /// Showdown's `ignoreAbility` (ignores the target's ability).
    pub ignore_ability: bool,
    /// Showdown's `ignoreAccuracy`.
    pub ignore_accuracy: bool,
    /// Showdown's `ignoreEvasion`.
    pub ignore_evasion: bool,
    /// Showdown's `ignoreOffensive`.
    pub ignore_offensive: bool,
    /// Showdown's `ignoreDefensive`.
    pub ignore_defensive: bool,
    /// Showdown's `ignoreNegativeOffensive`.
    pub ignore_negative_offensive: bool,
    /// Showdown's `ignorePositiveDefensive`.
    pub ignore_positive_defensive: bool,
    /// Showdown's `overrideOffensiveStat` (Body Press: Def).
    pub override_offensive_stat: Option<Stat>,
    /// Showdown's `overrideDefensiveStat` (Psyshock: Def).
    pub override_defensive_stat: Option<Stat>,
    /// Foul Play: the target's attack
    pub offensive_pokemon_target: bool,
    /// Showdown's `overrideDefensivePokemon: 'source'`.
    pub defensive_pokemon_source: bool,
    /// Showdown's `breaksProtect`.
    pub breaks_protect: bool,
    /// Showdown's `stealsBoosts` (Spectral Thief).
    pub steals_boosts: bool,
    /// Showdown's `thawsTarget`.
    pub thaws_target: bool,
    /// Each hit checks accuracy (Triple Axel, Population Bomb).
    pub multiaccuracy: bool,
    /// Usable while asleep (Sleep Talk, Snore).
    pub sleep_usable: bool,
    /// Showdown's `tracksTarget`.
    pub tracks_target: bool,
    /// Showdown's `smartTarget` (Dragon Darts).
    pub smart_target: bool,
    /// Showdown's `forceSTAB`.
    pub force_stab: bool,
    /// Crash damage on a miss (High Jump Kick).
    pub has_crash_damage: bool,
    /// A protecting move whose success chance falls when repeated.
    pub stalling_move: bool,
    /// Calls another move (Showdown's `callsMove`).
    pub calls_move: bool,
    /// Struggle's recoil (a quarter of max HP).
    pub struggle_recoil: bool,
    /// Mind Blown or Chloroblast recoil (half of max HP).
    pub mind_blown_recoil: bool,
    /// Curse's target when the user is not a Ghost type.
    pub non_ghost_target: Option<Target>,
    /// in 4096ths; 0 = default
    pub crit_modifier: u16,
    /// Showdown handler names (functions or constants) on the move itself
    pub handlers: &'static [&'static str],
    /// the move or one of its secondary/self effects has a function in Showdown
    pub has_handlers: bool,
}

impl MoveData {
    /// Whether flag bit `f` is set.
    pub fn has_flag(&self, f: u64) -> bool {
        self.flags & f != 0
    }
    /// Whether the move never misses (`accuracy: true`).
    pub fn never_misses(&self) -> bool {
        self.accuracy == ACC_ALWAYS
    }
}

/// One row of the species table (forms and Mega forms are their own rows).
#[derive(Debug)]
pub struct SpeciesData {
    /// Showdown id.
    pub id: &'static str,
    /// Display name.
    pub name: &'static str,
    /// The base species of a form (itself for a base species).
    pub base_species: SpeciesId,
    /// Showdown's form name ("" for a base species).
    pub forme: &'static str,
    /// second type Typeless when single-typed
    pub types: [Type; 2],
    /// hp, atk, def, spa, spd, spe
    pub base_stats: [u16; 6],
    /// slots 0, 1, H, S
    pub abilities: [AbilityId; 4],
    /// Weight in hectograms.
    pub weight_hg: u32,
    /// "M", "F", "N" or "" (random)
    pub gender: &'static str,
    /// A Mega form.
    pub is_mega: bool,
    /// The form a Mega form Mega Evolves from.
    pub mega_from: Option<SpeciesId>,
    /// The stone a Mega form needs.
    pub mega_stone: Option<ItemId>,
    /// Showdown's `maxHP` (a fixed max HP, Shedinja's 1); 0 when not given.
    pub max_hp: u16,
}

/// One row of the item table.
#[derive(Debug)]
pub struct ItemData {
    /// Showdown id.
    pub id: &'static str,
    /// Display name.
    pub name: &'static str,
    /// Showdown's item number.
    pub num: i16,
    /// (species, Mega form) pairs this stone Mega Evolves
    pub mega_stone: &'static [(SpeciesId, SpeciesId)],
    /// A Berry.
    pub is_berry: bool,
    /// A Choice item.
    pub is_choice: bool,
    /// Works under Klutz (Showdown's `ignoreKlutz`).
    pub ignore_klutz: bool,
    /// Fling's base power with this item (0: cannot be flung).
    pub fling_power: u16,
    /// Showdown handler names on the item.
    pub handlers: &'static [&'static str],
    /// ordering numbers of the handlers (onResidualOrder, ...)
    pub nums: &'static [(&'static str, f32)],
}

/// Ability flags (bits of `AbilityData::flags`), named as Showdown's ability flags.
pub mod aflag {
    /// `breakable`: ignored by Mold Breaker and the like.
    pub const BREAKABLE: u16 = 1 << 0;
    /// `cantsuppress`: cannot be suppressed.
    pub const CANTSUPPRESS: u16 = 1 << 1;
    /// `failroleplay`: Role Play fails.
    pub const FAILROLEPLAY: u16 = 1 << 2;
    /// `failskillswap`: Skill Swap fails.
    pub const FAILSKILLSWAP: u16 = 1 << 3;
    /// `noentrain`: Entrainment fails.
    pub const NOENTRAIN: u16 = 1 << 4;
    /// `noreceiver`: Receiver and Power of Alchemy cannot copy it.
    pub const NORECEIVER: u16 = 1 << 5;
    /// `notrace`: Trace cannot copy it.
    pub const NOTRACE: u16 = 1 << 6;
    /// `notransform`: does not work while transformed.
    pub const NOTRANSFORM: u16 = 1 << 7;
}

/// One row of the ability table.
#[derive(Debug)]
pub struct AbilityData {
    /// Showdown id.
    pub id: &'static str,
    /// Display name.
    pub name: &'static str,
    /// Showdown's ability number.
    pub num: i16,
    /// [`aflag`] bits.
    pub flags: u16,
    /// Suppresses weather (Cloud Nine, Air Lock).
    pub suppress_weather: bool,
    /// Showdown handler names on the ability.
    pub handlers: &'static [&'static str],
    /// Ordering numbers of the handlers (onResidualOrder, ...).
    pub nums: &'static [(&'static str, f32)],
}

/// How the legal data uses a condition (bits of ConditionData::kind).
pub mod ckind {
    /// A major status.
    pub const STATUS: u8 = 1 << 0;
    /// A volatile condition.
    pub const VOLATILE: u8 = 1 << 1;
    /// A side condition.
    pub const SIDE: u8 = 1 << 2;
    /// A slot condition.
    pub const SLOT: u8 = 1 << 3;
    /// A field condition (pseudo-weather).
    pub const FIELD: u8 = 1 << 4;
    /// A weather.
    pub const WEATHER: u8 = 1 << 5;
    /// A terrain.
    pub const TERRAIN: u8 = 1 << 6;
}

/// One row of the condition table.
#[derive(Debug)]
pub struct ConditionData {
    /// Showdown id.
    pub id: &'static str,
    /// [`ckind`] bits.
    pub kind: u8,
    /// Showdown's `effectType` ("" when not a Showdown condition).
    pub effect_type: &'static str,
    /// Default duration in turns (0: none).
    pub duration: u8,
    /// not passed by Baton Pass (Showdown's noCopy)
    pub no_copy: bool,
    /// Showdown handler names on the condition.
    pub handlers: &'static [&'static str],
    /// Ordering numbers of the handlers (onResidualOrder, ...).
    pub nums: &'static [(&'static str, f32)],
}

/// One row of the nature table.
#[derive(Debug)]
pub struct NatureData {
    /// Showdown id.
    pub id: &'static str,
    /// Display name.
    pub name: &'static str,
    /// The stat raised by 10% (None for a neutral nature).
    pub plus: Option<Stat>,
    /// The stat lowered by 10% (None for a neutral nature).
    pub minus: Option<Stat>,
}
