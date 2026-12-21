//! Game data for the resolver: tables generated from Showdown's Champions mod
//! (`tools/data/gen_sim_data.js`), with lookups by id string both ways, the type chart, and the
//! table changes a ruleset makes (`overrides`).

pub mod generated;
pub mod overrides;
pub mod types;

pub use generated::{
    abilities, conds, flag, items, moves, species, ABILITIES, ABILITIES_BY_ID, CONDITIONS, ITEMS, ITEMS_BY_ID, MOVES, MOVES_BY_ID, NATURES,
    PLAIN_MOVES, SHOWDOWN_COMMIT, SPECIES, SPECIES_BY_ID, STAGE2_MOVES, STAGE3_MOVES, TYPE_CHART,
};
pub use overrides::{Overrides, NO_OVERRIDES};
pub use types::*;

/// Showdown's id: lower case letters and digits.
pub fn to_id(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// A table sorted by id (conditions, natures).
fn find<T>(table: &[T], id: &str, key: fn(&T) -> &'static str) -> Option<usize> {
    table.binary_search_by(|x| key(x).cmp(id)).ok()
}

/// A table in registry order (appended rows at the end) through its rows sorted by id.
fn find_by<T>(table: &[T], by_id: &[u16], id: &str, key: fn(&T) -> &'static str) -> Option<usize> {
    by_id.binary_search_by(|&i| key(&table[i as usize]).cmp(id)).ok().map(|k| by_id[k] as usize)
}

impl SpeciesId {
    /// The species with Showdown id `id` (None for an unknown id).
    pub fn from_id(id: &str) -> Option<SpeciesId> {
        find_by(&SPECIES, &SPECIES_BY_ID, id, |s| s.id).map(|i| SpeciesId(i as u16))
    }
    /// Its table row.
    pub fn data(self) -> &'static SpeciesData {
        &SPECIES[self.0 as usize]
    }
    /// Its Showdown id.
    pub fn id(self) -> &'static str {
        self.data().id
    }
}

impl MoveId {
    /// The move with Showdown id `id` (None for an unknown id).
    pub fn from_id(id: &str) -> Option<MoveId> {
        find_by(&MOVES, &MOVES_BY_ID, id, |m| m.id).map(|i| MoveId(i as u16))
    }
    /// Its table row.
    #[inline]
    pub fn data(self) -> &'static MoveData {
        &MOVES[self.0 as usize]
    }
    /// Its Showdown id.
    pub fn id(self) -> &'static str {
        self.data().id
    }
}

impl ItemId {
    /// The item with Showdown id `id` (None for an unknown id).
    pub fn from_id(id: &str) -> Option<ItemId> {
        find_by(&ITEMS, &ITEMS_BY_ID, id, |x| x.id).map(|i| ItemId(i as u16))
    }
    /// Its table row.
    pub fn data(self) -> &'static ItemData {
        &ITEMS[self.0 as usize]
    }
    /// Its Showdown id.
    pub fn id(self) -> &'static str {
        self.data().id
    }
}

impl AbilityId {
    /// The ability with Showdown id `id` (None for an unknown id).
    pub fn from_id(id: &str) -> Option<AbilityId> {
        find_by(&ABILITIES, &ABILITIES_BY_ID, id, |x| x.id).map(|i| AbilityId(i as u16))
    }
    /// Its table row.
    pub fn data(self) -> &'static AbilityData {
        &ABILITIES[self.0 as usize]
    }
    /// Its Showdown id.
    pub fn id(self) -> &'static str {
        self.data().id
    }
}

impl Cond {
    /// The condition with Showdown id `id` (None for an unknown id).
    pub fn from_id(id: &str) -> Option<Cond> {
        find(&CONDITIONS, id, |x| x.id).map(|i| Cond(i as u16))
    }
    /// Its table row.
    pub fn data(self) -> &'static ConditionData {
        &CONDITIONS[self.0 as usize]
    }
    /// Its Showdown id.
    pub fn id(self) -> &'static str {
        self.data().id
    }
}

/// The nature index (alphabetical, as `NATURES`) of a nature id.
pub fn nature_from_id(id: &str) -> Option<u8> {
    find(&NATURES, id, |n| n.id).map(|i| i as u8)
}

/// The type with Showdown id `id` ("fire", ...).
pub fn type_from_id(id: &str) -> Option<Type> {
    TYPE_IDS.iter().position(|t| *t == id).map(|i| ALL_TYPES[i])
}

/// Every type in `TYPE_IDS` order: the eighteen, then Stellar and Typeless.
pub const ALL_TYPES: [Type; 20] = [
    Type::Bug,
    Type::Dark,
    Type::Dragon,
    Type::Electric,
    Type::Fairy,
    Type::Fighting,
    Type::Fire,
    Type::Flying,
    Type::Ghost,
    Type::Grass,
    Type::Ground,
    Type::Ice,
    Type::Normal,
    Type::Poison,
    Type::Psychic,
    Type::Rock,
    Type::Steel,
    Type::Water,
    Type::Stellar,
    Type::Typeless,
];

/// Showdown's getEffectiveness for one defending type: 1, 0 or -1 (immunity is separate).
#[inline]
pub fn effectiveness(atk: Type, def: Type) -> i32 {
    if !atk.is_real() || !def.is_real() {
        return 0;
    }
    match TYPE_CHART[atk as usize][def as usize] {
        IMMUNE => 0,
        v => v as i32,
    }
}

/// Showdown's getImmunity for one defending type: false when the type does not affect it.
#[inline]
pub fn type_affects(atk: Type, def: Type) -> bool {
    !(atk.is_real() && def.is_real() && TYPE_CHART[atk as usize][def as usize] == IMMUNE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookups_both_ways() {
        for (i, m) in MOVES.iter().enumerate().skip(1) {
            assert_eq!(MoveId::from_id(m.id), Some(MoveId(i as u16)));
        }
        for (i, s) in SPECIES.iter().enumerate() {
            assert_eq!(SpeciesId::from_id(s.id).map(|x| x.0 as usize), Some(i));
        }
        assert_eq!(MoveId::from_id("earthquake").unwrap().id(), "earthquake");
        assert_eq!(moves::STRUGGLE.id(), "struggle");
        assert_eq!(ItemId::from_id("leftovers").unwrap().data().name, "Leftovers");
        assert_eq!(AbilityId::from_id("noability").unwrap().data().name, "No Ability");
        assert!(Cond::from_id("confusion").is_some());
        assert!(MoveId::from_id("notamove").is_none());
    }

    #[test]
    fn lookups_with_appended_rows() {
        // Rows in registry order with two rows appended after the sorted ones.
        struct Row(&'static str);
        let table = [Row(""), Row("bravebird"), Row("earthquake"), Row("tackle"), Row("aquajet"), Row("zapcannon"), Row("mudslap")];
        let mut by_id: Vec<u16> = (0..table.len() as u16).collect();
        by_id.sort_by_key(|&i| table[i as usize].0);
        for (i, r) in table.iter().enumerate() {
            assert_eq!(find_by(&table, &by_id, r.0, |r| r.0), Some(i));
        }
        assert_eq!(find_by(&table, &by_id, "surf", |r| r.0), None);
        // The plain binary search misses an appended row.
        assert_eq!(find(&table, "aquajet", |r| r.0), None);
    }

    #[test]
    fn by_id_indexes_sorted() {
        fn check<T>(table: &[T], by_id: &[u16], key: fn(&T) -> &'static str) {
            assert_eq!(table.len(), by_id.len());
            let mut seen = vec![false; table.len()];
            for &i in by_id {
                assert!(!std::mem::replace(&mut seen[i as usize], true));
            }
            assert!(by_id.windows(2).all(|w| key(&table[w[0] as usize]) < key(&table[w[1] as usize])));
        }
        check(&SPECIES, &SPECIES_BY_ID, |x| x.id);
        check(&MOVES, &MOVES_BY_ID, |x| x.id);
        check(&ITEMS, &ITEMS_BY_ID, |x| x.id);
        check(&ABILITIES, &ABILITIES_BY_ID, |x| x.id);
        assert!(CONDITIONS.windows(2).all(|w| w[0].id < w[1].id));
        assert!(NATURES.windows(2).all(|w| w[0].id < w[1].id));
    }

    #[test]
    fn type_chart() {
        assert_eq!(effectiveness(Type::Water, Type::Fire), 1);
        assert_eq!(effectiveness(Type::Fire, Type::Water), -1);
        assert!(!type_affects(Type::Normal, Type::Ghost));
        assert!(!type_affects(Type::Ground, Type::Flying));
        assert!(type_affects(Type::Typeless, Type::Ghost));
    }

    #[test]
    fn move_data() {
        let m = MoveId::from_id("bulletseed").unwrap().data();
        assert_eq!(m.multihit, (2, 5));
        let m = MoveId::from_id("aerialace").unwrap().data();
        assert!(m.never_misses());
        let m = MoveId::from_id("bravebird").unwrap().data();
        assert_eq!(m.recoil, (33, 100));
        assert_eq!(moves::STRUGGLE.data().max_pp, 1);
        let sp = SpeciesId::from_id("garchompmegaz").unwrap().data();
        assert!(sp.is_mega);
    }
}
