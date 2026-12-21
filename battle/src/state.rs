//! The Battle: everything one player knows about a battle in progress (PROJECT.md "Terms"), and the
//! types it is made of. A Battle is a plain `Copy` value with no heap data, so it can be
//! snapshotted, compared and resumed from itself. Something that is not known is `None` or
//! `ItemState::Unknown`, never a default that could be mistaken for a fact. The `Builder` fills a
//! Battle from events; this module only defines the data and a few read helpers.

use crate::event::{Eff, Side};
use cg_engine::sim::data::*;

/// Volatile slots kept for each active Pokémon.
pub const MAX_VOLS: usize = 10;
/// Number of stat stages kept: atk, def, spa, spd, spe, accuracy, evasion (the order of
/// `BOOST_IDS`).
pub const N_BOOSTS: usize = 7;
/// Turn number before the first `turn` event (leads, entry abilities, weather set at the start).
pub const START_TURN: u16 = 0;

/// A Pokémon named by side and team index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Who {
    /// The side it belongs to.
    pub side: Side,
    /// Its team index: for our side the index into `battle_start.own_team`, for the opponent's the
    /// position at team preview.
    pub slot: u8,
}

/// What is known about a Pokémon's held item.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ItemState {
    /// Nothing is known.
    #[default]
    Unknown,
    /// The item is held and known (ours from the set; the opponent's once shown).
    Held(ItemId),
    /// It holds no item now. `Some` names the item that was used up or removed, when that is known.
    Gone(Option<ItemId>),
}

/// One of our own sets from `battle_start`, with names resolved to ids.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct OwnSet {
    /// The species as brought.
    pub species: SpeciesId,
    /// The held item, when the set has one.
    pub item: Option<ItemId>,
    /// The ability.
    pub ability: AbilityId,
    /// The moves, in the set's order.
    pub moves: [Option<MoveId>; 4],
    /// The nature, when the set gives it.
    pub nature: Option<u8>,
    /// The stat points in the order hp, atk, def, spa, spd, spe, when the set gives them.
    pub points: Option<[u8; 6]>,
    /// The stats hp, atk, def, spa, spd, spe as the game shows them; 0 when not given.
    pub stats: [u16; 6],
}

/// One Pokémon. Our own Pokémon have every field filled from the set; the opponent's hold only what
/// was shown.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct MonState {
    /// The species id as brought (the name the contract uses). For the opponent it is known once
    /// the Pokémon is seen or matched to the preview.
    pub species: Option<SpeciesId>,
    /// The species shown at team preview (opponent only).
    pub preview: Option<SpeciesId>,
    /// The current form (a Mega form, Mimikyu with its Disguise busted, ...); None while unseen.
    pub form: Option<SpeciesId>,
    /// It has been on the field.
    pub seen: bool,
    /// Percent of maximum HP, 0..=100.
    pub hp: f32,
    /// It has fainted.
    pub fainted: bool,
    /// Its non-volatile status.
    pub status: Status,
    /// The turn the status began.
    pub status_start: u16,
    /// For sleep, the `cant slp` rows seen; for bad poison, the poison damage rows since it
    /// entered.
    pub status_count: u8,
    /// What is known about its item.
    pub item: ItemState,
    /// Its current ability, when known.
    pub ability: Option<AbilityId>,
    /// The ability it was brought with, when known (ours: the set's; the opponent's: the first one
    /// shown, or the `from` of an ability change).
    pub base_ability: Option<AbilityId>,
    /// Ours: the set's moves. The opponent's: the moves seen, in order of first use.
    pub moves: [Option<MoveId>; 4],
    /// PP spent per move slot, counted from `move` events.
    pub pp_used: [u8; 4],
    /// It has Mega Evolved.
    pub mega: bool,
    /// The number of times it entered the field.
    pub entries: u8,
    /// It was its side's lead.
    pub was_lead: bool,
    /// The largest single HP loss an opposing move caused it, in percent of maximum HP.
    pub biggest_hit: f32,
    /// A locked move went on while it was confused, so a silent end of the lock may have been
    /// missed and its PP count may be off.
    pub pp_uncertain: bool,
    /// `hp` is the Battle's estimate after a silent heal (the opponent's Regenerator), until the
    /// next HP row.
    pub hp_estimated: bool,
    /// It left the field with a status while it may have Natural Cure (its species can have it and
    /// no other ability was shown), which cures silently. `status` may be gone, until a status or
    /// cure row settles it.
    pub status_maybe_cured: bool,
}

/// The extra value a volatile condition carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum VolDetail {
    /// No extra value.
    #[default]
    None,
    /// A move (for example the move Disable or Encore applies to).
    Move(MoveId),
    /// A number the row showed.
    Num(i16),
}

/// A volatile condition on an active Pokémon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Vol {
    /// The condition.
    pub cond: Cond,
    /// The turn it began (the Battle counts turns from the start row).
    pub start: u16,
    /// Its extra value, when it has one.
    pub detail: VolDetail,
    /// The opposing active when it began (partial traps and Octolock last while that Pokémon stays
    /// in).
    pub by: Option<Who>,
    /// It is a partial trap whose user has left the field since: it ends at the end of the turn.
    pub orphan: bool,
    /// The turn at whose end an orphaned partial trap ends silently.
    pub ends: u16,
    /// The turn a partial trap's damage row last came.
    pub hit: u16,
    /// It may have ended without a row (an opposing Charge when its holder could not move: the move
    /// it could not use is not shown).
    pub maybe_gone: bool,
}

/// A move effect that removes all choice for the next turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Lock {
    /// No lock.
    #[default]
    None,
    /// Outrage-like moves and Uproar: `uses` so far and the `last` turn it was used.
    Locked { mv: MoveId, uses: u8, last: u16 },
    /// The charging turn of a two-turn move. The move may be unknown until it is released.
    Charging { mv: Option<MoveId>, turn: u16, pp_counted: bool },
    /// It must recharge after a move used on `turn`.
    Recharge { turn: u16 },
}

/// The state of the Pokémon on the field for one side. Cleared when it leaves.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Active {
    /// The team index of the Pokémon on the field (or of the one that just left or fainted, until
    /// it is replaced).
    pub slot: Option<u8>,
    /// It was withdrawn or fainted and is not yet replaced.
    pub out: bool,
    /// Its stat stages, -6..=6, in the order of `N_BOOSTS`.
    pub boosts: [i8; N_BOOSTS],
    /// Its volatile conditions.
    pub vols: [Option<Vol>; MAX_VOLS],
    /// Its types as set by a `types` row.
    pub types: Option<[Type; 2]>,
    /// A third type added by a `types` row with `add`.
    pub added_type: Option<Type>,
    /// The turn it entered the field.
    pub entered: u16,
    /// Move actions since it entered (`move` and `cant` rows); Fake Out and First Impression read
    /// it.
    pub move_actions: u8,
    /// The last move it used (Torment, Encore, Disable and Gigaton Hammer read it).
    pub last_move: Option<MoveId>,
    /// The move a Choice item or Gorilla Tactics locked it into.
    pub choice_lock: Option<MoveId>,
    /// A lock that removes its choice next turn.
    pub lock: Lock,
    /// The species it transformed into.
    pub transformed: Option<SpeciesId>,
    /// Its moves while transformed (ours: the target's moves as far as known; the opponent's: our
    /// moves).
    pub t_moves: [Option<MoveId>; 4],
    /// PP spent per move slot while transformed.
    pub t_pp_used: [u8; 4],
    /// The game refused a switch while this opposing Pokémon was on the field: it traps by
    /// something not shown (Shadow Tag, Arena Trap, Magnet Pull).
    pub trapped_by: Option<Who>,
    /// Our own Illusion user entered disguised (another brought Pokémon of ours had not fainted)
    /// and no `-end illusion` row has come since (own side only).
    pub illusion: bool,
    /// The turn an `ability_change` row gave it its current ability while on the field (Skill Swap,
    /// Role Play, Trace, Entrainment, Doodle, ...). An ability that starts then starts its counters
    /// then (Slow Start).
    pub ability_turn: Option<u16>,
    /// Per move slot (the copied moves while transformed): PP was taken from it since it entered
    /// (or transformed). This mirrors the engine's `MoveSlot.used`, which Last Resort reads in
    /// Pokémon Champions.
    pub used: [bool; 4],
}

/// A weather, terrain or room in effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timed {
    /// The condition.
    pub cond: Cond,
    /// The turn it began.
    pub start: u16,
    /// The Pokémon that set it (contracts/LIVE.md section 5, rule 3), when an `ability` or `move`
    /// row came before it.
    pub by: Option<Who>,
    /// The setter's item when it began: Unknown with no setter, or while that item is not shown.
    pub item: ItemState,
}

/// Side conditions the Battle tracks, in the order of `SideState::conds`.
pub const SIDE_CONDS: [&str; 10] =
    ["reflect", "lightscreen", "auroraveil", "tailwind", "safeguard", "spikes", "toxicspikes", "stealthrock", "stickyweb", "quickguard"];
/// Rooms and other field effects, in the order of `Field::rooms`.
pub const ROOMS: [&str; 5] = ["trickroom", "magicroom", "wonderroom", "gravity", "fairylock"];
/// Index of Magic Room in `ROOMS`.
pub const R_MAGICROOM: usize = 1;
/// Index of Gravity in `ROOMS`.
pub const R_GRAVITY: usize = 3;
/// Index of Fairy Lock in `ROOMS`.
pub const R_FAIRYLOCK: usize = 4;

/// A side condition in effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SideCond {
    /// The turn it began.
    pub start: u16,
    /// Its layers (Spikes, Toxic Spikes); 1 for a condition without layers.
    pub layers: u8,
    /// The Pokémon that set it, when known.
    pub by: Option<Who>,
    /// The setter's item when it began (as `Timed::item`).
    pub item: ItemState,
}

/// The kind of action a side took in a turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Act {
    /// No action.
    #[default]
    None,
    /// A move.
    Move,
    /// A switch by choice.
    Switch,
    /// A move that switched its user out (U-turn, Parting Shot, ...).
    Pivot,
    /// It could not move.
    Cant,
}

/// Why a Pokémon could not move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CantReason {
    /// A non-volatile status (sleep, freeze, paralysis).
    Status(Status),
    /// A volatile or field condition.
    Cond(Cond),
    /// A move, named by the row.
    Move(MoveId),
    /// Any other reason.
    Other,
}

/// What one side did in one turn.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct TurnRecord {
    /// The kind of action.
    pub act: Act,
    /// The Pokémon that acted (team index).
    pub mon: Option<u8>,
    /// The move it used.
    pub mv: Option<MoveId>,
    /// The move that move called (Sleep Talk, Copycat).
    pub called: Option<MoveId>,
    /// 1 when this side acted first in the turn, 2 when second, 0 when it did not act.
    pub order: u8,
    /// The effectiveness the move's result row showed.
    pub eff: Option<Eff>,
    /// The hit count a `hits` row showed for the move.
    pub hits: u8,
    /// A critical hit row came for the move. Nothing that reads the Battle uses it yet.
    pub crit: bool,
    /// The move failed.
    pub failed: bool,
    /// The move missed.
    pub missed: bool,
    /// The target protected itself from the move.
    pub protected: bool,
    /// The HP percent the move took from the opposing Pokémon (contracts/LIVE.md section 5, rule
    /// 2).
    pub damage: f32,
    /// The team index switched to (Switch, Pivot) or dragged in.
    pub to: Option<u8>,
    /// The active was dragged out.
    pub dragged: bool,
    /// Why it could not move, for `Act::Cant`.
    pub cant: Option<CantReason>,
    /// It hurt itself in its confusion.
    pub confusion_hit: bool,
}

/// One side of the battle.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct SideState {
    /// Its Pokémon by team index (see `Who::slot`).
    pub team: [MonState; 6],
    /// The Pokémon on the field.
    pub active: Active,
    /// The side has used its Mega Evolution.
    pub mega_used: bool,
    /// Its side conditions, in the order of `SIDE_CONDS`.
    pub conds: [Option<SideCond>; SIDE_CONDS.len()],
    /// What this side did in the last completed turn.
    pub last: TurnRecord,
    /// What this side has done in the turn under way.
    pub now: TurnRecord,
}

/// The result of a battle, as the `battle_end` message gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// We won.
    Win,
    /// We lost.
    Loss,
    /// The battle was a tie.
    Tie,
    /// The opponent forfeited.
    Forfeit,
    /// The result could not be read.
    Unknown,
}

impl Outcome {
    /// Parses the `result` value of a `battle_end` message; None for any other string.
    pub fn from_id(s: &str) -> Option<Outcome> {
        Some(match s {
            "win" => Outcome::Win,
            "loss" => Outcome::Loss,
            "tie" => Outcome::Tie,
            "forfeit" => Outcome::Forfeit,
            "unknown" => Outcome::Unknown,
            _ => return None,
        })
    }
}

/// The field effects that belong to neither side.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Field {
    /// The weather, when one is up.
    pub weather: Option<Timed>,
    /// The terrain, when one is up.
    pub terrain: Option<Timed>,
    /// The rooms and other field effects, in the order of `ROOMS`.
    pub rooms: [Option<Timed>; ROOMS.len()],
}

/// Linking state for the rules of contracts/LIVE.md section 5, which tie a row to the rows around
/// it. It is part of the Battle so that a Battle can resume from itself.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Ctx {
    /// The most recent `move` this turn: its user, the move, and the Pokémon it was used on.
    pub last_move: Option<(Who, MoveId, Option<Who>)>,
    /// The Pokémon of the most recent `move` or `ability` row (rules 3 and 4).
    pub last_actor: Option<Who>,
    /// The kind of the previous event (a `K_*` code of `builder.rs`).
    pub prev: u8,
    /// The last HP change: who, the loss, the side of the move it was put on, and the values
    /// before.
    pub last_hp: Option<HpLink>,
    /// The HP change a cause row took off its move, kept until the row after shows whose it was.
    pub undone: Option<HpLink>,
    /// The Pokémon the last cause row named.
    pub cause_who: Option<Who>,
    /// Per side, a `withdraw` waiting for its `enter`: the slot and the pivot flag.
    pub withdrawn: [Option<(u8, bool)>; 2],
    /// Per side, the state passed by Baton Pass (true) or Shed Tail (false) to the next Pokémon in.
    pub passed: [Option<(Active, bool)>; 2],
    /// The sides that acted so far this turn.
    pub acted: u8,
    /// The last Pokémon a row named (a nameless confusion self-hit belongs to it).
    pub last_named: Option<Who>,
    /// The last `mega_stone` row: its holder and the stone (rule 13).
    pub last_stone: Option<(Who, ItemId)>,
    /// The last `ability` row: its holder and the ability (a Magic Bounce or Dancer row comes
    /// before the move it uses).
    pub last_ability: Option<(Who, AbilityId)>,
    /// Per side, a switching move (Parting Shot) its active reflected with Magic Bounce this turn,
    /// with that active's slot: the reflecting Pokémon is the move's user and switches out when it
    /// works. Cleared by `turn` and by the side's next `enter`.
    pub bounced: [Option<(u8, MoveId)>; 2],
    /// The Pokémon of the last `received` item row (an exchange writes two rows).
    pub received: Option<Who>,
    /// This turn's end has passed: a fainted Pokémon was replaced.
    pub post_residual: bool,
    /// Per side, the Pokémon that entered last and what the Battle held for it before (Illusion).
    pub entering: [Option<(u8, MonState)>; 2],
    /// `last_move` is a delayed attack landing (Future Sight): its user did not move now.
    pub delayed: bool,
    /// A row only the end of the turn writes was seen this turn (residual damage or healing, an end
    /// row).
    pub residual: bool,
    /// The move of our own last order (our answer to the request; `Input::Order`).
    pub own_choice: Option<MoveId>,
    /// The team slot our last switch order this turn named (a replace request that comes before the
    /// rows showing it replaces that Pokémon).
    pub own_switch: Option<u8>,
    /// No log row has come since our last answer to a `turn` request: a `replace` request now comes
    /// before the rows of its turn (rule 18).
    pub unread: bool,
    /// While `unread`: the team slot our answer to the open replace request names (None for a
    /// revival).
    pub replace_answer: Option<u8>,
    /// While `unread`: the team slot an earlier replacement of this turn brought in, which is the
    /// one on the field at a new replace request.
    pub sent_in: Option<u8>,
}

/// One HP change and what is needed to take it off the move it was put on (`Ctx::last_hp`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HpLink {
    /// The Pokémon whose HP changed.
    pub who: Who,
    /// The HP lost, in percent of maximum HP (0 for a gain).
    pub loss: f32,
    /// The side whose move the loss was put on, if any.
    pub move_side: Option<Side>,
    /// The Pokémon's `biggest_hit` before the change.
    pub prev_biggest: f32,
}

/// Action count: 4 moves, 4 moves with Mega Evolution, 3 switches.
pub const N_ACTIONS: usize = 11;

/// Everything one player knows about a battle. See the module documentation.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Battle {
    /// A `battle_start` was applied.
    pub started: bool,
    /// The current turn number; `START_TURN` before the first `turn` event.
    pub turn: u16,
    /// Our sets, by team index.
    pub sets: [OwnSet; 6],
    /// The number of Pokémon in our team (at most 6).
    pub n_own: u8,
    /// The team indices we brought, lead first.
    pub picks: [Option<u8>; 3],
    /// The two sides: index 0 is ours, 1 the opponent's.
    pub sides: [SideState; 2],
    /// Weather, terrain and rooms.
    pub field: Field,
    /// The actions the game refused for the current request (cleared by `turn` and by our own
    /// `enter`).
    pub refused: [bool; N_ACTIONS],
    /// The number of `unread` events: rows the sender could not map.
    pub unread: u16,
    /// The number of `gap` events: rows not read.
    pub gaps: u16,
    /// The Battle is incomplete: set from the first `gap` event on.
    pub incomplete: bool,
    /// The number of anomalies the Builder met (events that contradict the Battle).
    pub anomalies: u16,
    /// The result, once the battle has ended.
    pub result: Option<Outcome>,
    /// Linking state between rows.
    pub ctx: Ctx,
    /// Running counters for the observation.
    pub track: crate::track::Track,
    /// A number for this battle derived from the tag of its `battle_start` (`tag_key`). It is the
    /// same in a Battle rebuilt from the same messages; players seed from it the guesses that must
    /// stay fixed through a battle.
    pub key: u64,
    /// Evidence facts about the opponent's builds (`facts.rs`).
    pub facts: crate::facts::Facts,
    /// Turn order as evidence of speed (`speed.rs`).
    pub speed: crate::speed::SpeedFacts,
    /// Damaging hits between the actives (`facts_damage.rs`).
    pub damage: crate::facts_damage::DamageFacts,
}

/// Returns the key of a battle tag (`Battle::key`): the 64-bit FNV-1a hash of its bytes.
pub fn tag_key(tag: &str) -> u64 {
    tag.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}

impl Battle {
    /// Records that `w` holds `item`: every weather, terrain, room and side condition now up that
    /// `w` set while its item was not known takes `item` as the setter's item.
    pub fn setter_item_shown(&mut self, w: Who, item: ItemState) {
        let f = &mut self.field;
        let timed = f.weather.iter_mut().chain(f.terrain.iter_mut()).chain(f.rooms.iter_mut().flatten()).map(|t| (t.by, &mut t.item));
        let sides = self.sides.iter_mut().flat_map(|s| s.conds.iter_mut().flatten()).map(|c| (c.by, &mut c.item));
        for (by, it) in timed.chain(sides) {
            if by == Some(w) && *it == ItemState::Unknown {
                *it = item;
            }
        }
    }
    /// Returns the state of side `s`.
    pub fn side(&self, s: Side) -> &SideState {
        &self.sides[s.idx()]
    }
    /// Returns the state of side `s`, mutably.
    pub fn side_mut(&mut self, s: Side) -> &mut SideState {
        &mut self.sides[s.idx()]
    }
    /// Returns the Pokémon `w`.
    pub fn mon(&self, w: Who) -> &MonState {
        &self.sides[w.side.idx()].team[w.slot as usize]
    }
    /// Returns the Pokémon `w`, mutably.
    pub fn mon_mut(&mut self, w: Who) -> &mut MonState {
        &mut self.sides[w.side.idx()].team[w.slot as usize]
    }
    /// Returns the Pokémon on the field for side `s`: None before the lead enters, and after the
    /// active left or fainted until its replacement enters.
    pub fn active(&self, s: Side) -> Option<Who> {
        let a = &self.side(s).active;
        match a.slot {
            Some(slot) if !a.out => Some(Who { side: s, slot }),
            _ => None,
        }
    }
    /// Returns the current types of `w`: for the active, the types a `types` row set, else those of
    /// the species it transformed into; otherwise its form's types. None while its form is not
    /// known.
    pub fn types(&self, w: Who) -> Option<[Type; 2]> {
        let a = &self.side(w.side).active;
        if a.slot == Some(w.slot) {
            if let Some(t) = a.types {
                return Some(t);
            }
            if let Some(sp) = a.transformed {
                return Some(sp.data().types);
            }
        }
        self.mon(w).form.map(|f| f.data().types)
    }
    /// Returns the turns elapsed at the current turn since an effect that began on turn `start`.
    pub fn elapsed(&self, start: u16) -> u16 {
        self.turn.saturating_sub(start)
    }
    /// Returns the PP left per move slot of `w`, using its copied moves while it is transformed.
    /// For our Pokémon the values are exact if no row was lost; for the opponent's they cover the
    /// moves seen and assume each move's maximum PP.
    pub fn pp_left(&self, w: Who) -> [Option<u8>; 4] {
        let m = self.mon(w);
        let a = &self.side(w.side).active;
        let (moves, used, transformed) = if a.slot == Some(w.slot) && !a.out && a.transformed.is_some() {
            (a.t_moves, a.t_pp_used, true)
        } else {
            (m.moves, m.pp_used, false)
        };
        let mut out = [None; 4];
        for i in 0..4 {
            if let Some(mv) = moves[i] {
                // Transform copies a move with 5 PP, or with 1 when the move's maximum is 1.
                let max = if transformed { if mv.data().max_pp == 1 { 1 } else { 5 } } else { mv.data().max_pp };
                out[i] = Some(max.saturating_sub(used[i]));
            }
        }
        out
    }
}
