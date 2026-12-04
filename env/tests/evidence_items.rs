//! Item-effect checks per candidate build (`env::worlds::fact_excludes` on `battle::facts_items` bits): the
//! build that holds the item is excluded, one whose ability explains the silence passes, and every build
//! passes while items may have changed hands.

use battle::facts_items::*;
use battle::MonState;
use cg_engine::sim::data::*;
use cg_engine::sim::MonSpec;
use env::lookahead::Config;
use env::worlds::{evidence, excluded, fact_excludes, Checks, Exclusion, EXCLUSIONS};

fn build(species: &str, item: ItemId, ability: AbilityId) -> MonSpec {
    MonSpec { species: SpeciesId::from_id(species).unwrap(), item, ability, ..MonSpec::default() }
}

fn bit(f: u32) -> usize {
    f.trailing_zeros() as usize
}

#[test]
fn leftovers_fact_excludes_leftovers_only() {
    let b = bit(F_LEFTOVERS);
    assert!(fact_excludes(b, &build("corviknight", items::LEFTOVERS, abilities::PRESSURE), false));
    assert!(!fact_excludes(b, &build("corviknight", items::ROCKYHELMET, abilities::PRESSURE), false));
    assert!(!fact_excludes(b, &build("lopunny", items::LEFTOVERS, abilities::KLUTZ), false), "Klutz explains it");
    assert!(!fact_excludes(b, &build("corviknight", items::LEFTOVERS, abilities::PRESSURE), true), "items may have moved");
}

#[test]
fn item_facts_have_their_own_exclusion_kinds_before_item_clause() {
    let m = MonState::default();
    let c = build("corviknight", items::LEFTOVERS, abilities::PRESSURE);
    assert_eq!(excluded(&m, F_LEFTOVERS, &c, false), Some(Exclusion::Leftovers));
    assert_eq!(evidence(F_LEFTOVERS, &c, false), Some(Exclusion::Leftovers));
    assert_eq!(excluded(&m, MASK, &build("corviknight", items::SITRUSBERRY, abilities::PRESSURE), false), None);
    let names: Vec<&str> = EXCLUSIONS.iter().map(|x| x.1).collect();
    let at = |n: &str| names.iter().position(|x| *x == n).unwrap();
    assert!(at("leftovers") < at("item_clause"));
}

#[test]
fn switches_mask_their_facts() {
    let c = Config::parse("lookahead@leftovers=0").unwrap().checks;
    assert_eq!(c.mask() & F_LEFTOVERS, 0);
    assert_eq!(c.mask() & !MASK, Checks::default().mask() & !MASK);
    let c = Config::parse("lookahead@checks=0,leftovers=1").unwrap().checks;
    assert_eq!(c.mask() & MASK, F_LEFTOVERS);
    assert_eq!(Config::parse("lookahead@checks=0").unwrap().checks.mask(), 0);
    assert_eq!(Checks::ALL.mask() & MASK, MASK);
    assert!(Config::parse("lookahead@leftovers=2").is_none());
}
