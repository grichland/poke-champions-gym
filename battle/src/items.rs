//! Item facts the builder needs beyond the generated tables.

use cg_engine::sim::data::*;

/// Legal items, other than Berries, that are used up when they act, as Showdown ids: the items whose
/// Pokemon Showdown handlers call `useItem`, and the Gems (`data/items.ts`).
pub const SPENT_NON_BERRIES: [&str; 13] = [
    "adrenalineorb", "ejectbutton", "electricseed", "focussash", "grassyseed", "mentalherb", "mirrorherb", "mistyseed", "normalgem", "psychicseed",
    "redcard", "weaknesspolicy", "whiteherb",
];

/// Items whose use raises the holder's stats, as Showdown ids. The boost rows that follow such an item's
/// row are caused by the item.
pub const BOOST_ITEMS: [&str; 3] = ["weaknesspolicy", "adrenalineorb", "mirrorherb"];

/// Returns whether an item is gone after a `Held Item` row (an `item` event with `what: activated`):
/// every Berry and every item of `SPENT_NON_BERRIES` (contracts/LIVE.md section 5, rule 7).
pub fn spent_when_activated(item: ItemId) -> bool {
    let d = item.data();
    d.is_berry || SPENT_NON_BERRIES.contains(&d.id)
}

/// Returns the Mega Stone that Mega Evolves `base` into `mega`, or `None` when no item does.
pub fn mega_stone_for(base: SpeciesId, mega: SpeciesId) -> Option<ItemId> {
    ITEMS.iter().position(|it| it.mega_stone.iter().any(|&(b, m)| b == base && m == mega)).map(|i| ItemId(i as u16))
}

/// Returns the Mega form that the held item `item` gives `species`, or `None` when it is not a Mega
/// Stone of that species.
pub fn mega_form(item: ItemId, species: SpeciesId) -> Option<SpeciesId> {
    item.data().mega_stone.iter().find(|&&(b, _)| b == species).map(|&(_, m)| m)
}
