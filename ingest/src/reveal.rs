//! What the log shows of a Pokémon's brought build, and the test that rules a build out by those reveals only.
//!
//! `Shown` is kept per Pokémon by the Follower (`MonRecord.shown`): its own moves, its base ability and an item
//! a cause tag named as its own. `excluded` says whether a build contradicts what was shown; `items_free` says
//! whether items may have changed hands, which switches the item test off. A reveal the log cannot attribute
//! surely is never kept, so a missed reveal can only keep more builds.

use crate::follow::{DBattle, ItemState, MonRecord};
use cg_engine::sim::data::*;
use cg_engine::sim::MonSpec;

/// The reveal check on games whose true sheets and picks are known.
pub mod check;

/// What the lines showed of one Pokémon's brought build.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    /// Its own moves shown, in order: none called, none while transformed, no Struggle.
    pub moves: Vec<MoveId>,
    /// Its base ability: the first shown before any change, copy, Transform or Mega Evolution.
    pub ability: Option<AbilityId>,
    /// An item a cause tag named as its holder's (Leftovers, Life Orb, Rocky Helmet, ...).
    pub item_cause: Option<ItemId>,
    /// Its gender as its preview line showed it (0 none, 1 M, 2 F); None before that line.
    pub gender: Option<u8>,
}

/// Why a build is ruled out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Miss {
    /// A move shown is not among its moves.
    Move,
    /// A Mega form shown, and the build does not hold its stone.
    MegaStone,
    /// The item shown is not its item (only while items cannot have changed hands).
    Item,
    /// The base ability shown is not its ability.
    Ability,
}

impl Miss {
    /// Every kind of miss, in report order.
    pub const ALL: [Miss; 4] = [Miss::Move, Miss::MegaStone, Miss::Item, Miss::Ability];

    /// The kind's name as printed.
    pub fn name(self) -> &'static str {
        match self {
            Miss::Move => "move",
            Miss::MegaStone => "mega stone",
            Miss::Item => "item",
            Miss::Ability => "ability",
        }
    }
}

/// Moves that move an item from one Pokémon to another or bring one back (by id).
pub const ITEM_MOVES: [&str; 8] = ["trick", "switcheroo", "thief", "covet", "bestow", "fling", "knockoff", "recycle"];
/// Abilities that move an item or bring one back (by id).
pub const ITEM_ABILITIES: [&str; 5] = ["pickpocket", "magician", "pickup", "harvest", "symbiosis"];

/// `-item` causes that keep the item where it was (the item is the line's Pokémon's own).
const ITEM_KEEPS: [&str; 1] = ["ability: Frisk"];
/// `-item` causes that move an item or bring one back.
const ITEM_GIVES: [&str; 10] = [
    "move: Trick",
    "move: Switcheroo",
    "move: Bestow",
    "move: Thief",
    "move: Covet",
    "move: Recycle",
    "ability: Pickpocket",
    "ability: Magician",
    "ability: Pickup",
    "ability: Harvest",
];
/// `-enditem` causes that use the line's Pokémon's own item up.
const ENDITEM_KEEPS: [&str; 2] = ["gem", "stealeat"];

/// What an item line's cause does to the item test.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemCause {
    /// The item stays with its holder.
    Keeps,
    /// Items may have changed hands.
    Moves,
    /// A cause not on the table: items may have changed hands, and the line is counted.
    Unlisted,
}

/// The table for `-item` (`item_line`) and `-enditem` lines, by their `[from]` cause.
pub fn item_cause(item_line: bool, from: Option<&str>) -> ItemCause {
    match (item_line, from) {
        (_, None) => ItemCause::Keeps,
        (true, Some(f)) if ITEM_KEEPS.contains(&f) => ItemCause::Keeps,
        (true, Some(f)) if ITEM_GIVES.contains(&f) => ItemCause::Moves,
        (false, Some(f)) if ENDITEM_KEEPS.contains(&f) => ItemCause::Keeps,
        (false, Some(f)) if f.starts_with("move: ") => ItemCause::Moves,
        _ => ItemCause::Unlisted,
    }
}

/// Whether a move moves items.
pub fn moves_items(m: MoveId) -> bool {
    ITEM_MOVES.contains(&m.id())
}

/// Whether an ability moves items.
pub fn ability_moves_items(a: AbilityId) -> bool {
    ITEM_ABILITIES.contains(&a.id())
}

/// The item the record shows as this Pokémon's: held or gone, else one a cause tag named.
pub fn shown_item(m: &MonRecord) -> Option<ItemId> {
    match m.item {
        ItemState::Held(i) | ItemState::Gone(i) => Some(i),
        ItemState::Unknown => m.shown.item_cause,
    }
}

/// The stone of the Mega form a Pokémon shows, if it shows one that needs a stone.
pub fn mega_stone_of(m: &MonRecord) -> Option<ItemId> {
    let d = m.form.data();
    if d.is_mega {
        d.mega_stone.filter(|s| !s.is_none())
    } else {
        None
    }
}

/// The first reveal of `m` that build `c` contradicts (moves, then the Mega Stone, then the item unless `free`,
/// then the base ability); none when it passes. A member never seen has no reveals and always passes.
pub fn excluded(m: &MonRecord, c: &MonSpec, free: bool) -> Option<Miss> {
    let mv = &c.moves[..(c.nmoves as usize).min(4)];
    if m.shown.moves.iter().any(|x| !mv.contains(x)) {
        return Some(Miss::Move);
    }
    if let Some(s) = mega_stone_of(m) {
        if c.item != s {
            return Some(Miss::MegaStone);
        }
    }
    if !free && shown_item(m).map_or(false, |i| i != c.item) {
        return Some(Miss::Item);
    }
    if m.shown.ability.map_or(false, |a| a != c.ability) {
        return Some(Miss::Ability);
    }
    None
}

/// Whether items may have changed hands at this record, for the seat of side `our_side` whose roster is `ours`
/// and whose brought four is `our_four` (roster indices): an item line that moves or returns an item was read,
/// or a mover is shown on the other side, or one is among our four.
pub fn items_free(rec: &DBattle, ours: &[MonSpec; 6], our_four: [u8; 4], our_side: usize) -> bool {
    if rec.items_moved {
        return true;
    }
    let theirs = rec.sides.get(1 - our_side.min(1)).map_or(&[][..], |s| &s.mons[..]);
    let shown = theirs.iter().any(|m| m.shown.moves.iter().any(|x| moves_items(*x)) || m.shown.ability.map_or(false, ability_moves_items));
    if shown {
        return true;
    }
    our_four.iter().filter_map(|&r| ours.get(r as usize)).any(|s| {
        ability_moves_items(s.ability) || s.moves[..(s.nmoves as usize).min(4)].iter().any(|x| moves_items(*x))
    })
}
