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
fn life_orb_facts_and_the_abilities_that_explain_them() {
    let (plain, sf) = (bit(F_LIFE_ORB), bit(F_LIFE_ORB_SF));
    let lo = |ab| build("garchomp", items::LIFEORB, ab);
    assert!(fact_excludes(plain, &lo(abilities::ROUGHSKIN), false));
    assert!(fact_excludes(sf, &lo(abilities::ROUGHSKIN), false));
    // Sheer Force removes the recoil only on a move with secondary effects
    assert!(fact_excludes(plain, &lo(abilities::SHEERFORCE), false));
    assert!(!fact_excludes(sf, &lo(abilities::SHEERFORCE), false));
    for ab in [abilities::MAGICGUARD, abilities::KLUTZ] {
        assert!(!fact_excludes(plain, &lo(ab), false) && !fact_excludes(sf, &lo(ab), false));
    }
    assert!(!fact_excludes(plain, &build("garchomp", items::CHOICEBAND, abilities::ROUGHSKIN), false));
    assert!(!fact_excludes(plain, &lo(abilities::ROUGHSKIN), true));
}

#[test]
fn rocky_helmet_fact_excludes_rocky_helmet_only() {
    let b = bit(F_ROCKY_HELMET);
    assert!(fact_excludes(b, &build("corviknight", items::ROCKYHELMET, abilities::PRESSURE), false));
    assert!(!fact_excludes(b, &build("corviknight", items::LEFTOVERS, abilities::PRESSURE), false));
    assert!(!fact_excludes(b, &build("lopunny", items::ROCKYHELMET, abilities::KLUTZ), false));
    assert!(!fact_excludes(b, &build("corviknight", items::ROCKYHELMET, abilities::PRESSURE), true));
}

#[test]
fn sitrus_and_sash_facts_exclude_their_item_only() {
    for (f, it) in [(F_SITRUS, items::SITRUSBERRY), (F_SASH, items::FOCUSSASH)] {
        let b = bit(f);
        assert!(fact_excludes(b, &build("garchomp", it, abilities::ROUGHSKIN), false));
        assert!(!fact_excludes(b, &build("garchomp", items::LIFEORB, abilities::ROUGHSKIN), false));
        assert!(!fact_excludes(b, &build("lopunny", it, abilities::KLUTZ), false), "Klutz explains it");
        assert!(!fact_excludes(b, &build("garchomp", it, abilities::ROUGHSKIN), true), "items may have moved");
    }
}

#[test]
fn item_facts_have_their_own_exclusion_kinds_before_item_clause() {
    let m = MonState::default();
    let c = build("corviknight", items::LEFTOVERS, abilities::PRESSURE);
    assert_eq!(excluded(&m, F_LEFTOVERS, &c, false), Some(Exclusion::Leftovers));
    assert_eq!(evidence(F_LIFE_ORB_SF, &build("garchomp", items::LIFEORB, abilities::ROUGHSKIN), false), Some(Exclusion::LifeOrb));
    assert_eq!(evidence(F_ROCKY_HELMET, &build("corviknight", items::ROCKYHELMET, abilities::PRESSURE), false), Some(Exclusion::RockyHelmet));
    assert_eq!(excluded(&m, MASK, &build("corviknight", items::AIRBALLOON, abilities::PRESSURE), false), None);
    assert_eq!(evidence(F_SITRUS, &build("corviknight", items::SITRUSBERRY, abilities::PRESSURE), false), Some(Exclusion::SitrusBerry));
    assert_eq!(evidence(F_SASH, &build("garchomp", items::FOCUSSASH, abilities::ROUGHSKIN), false), Some(Exclusion::FocusSash));
    let names: Vec<&str> = EXCLUSIONS.iter().map(|x| x.1).collect();
    let at = |n: &str| names.iter().position(|x| *x == n).unwrap();
    assert!(at("leftovers") < at("item_clause") && at("life_orb") < at("item_clause") && at("rocky_helmet") < at("item_clause"));
    assert!(at("sitrus_berry") < at("item_clause") && at("focus_sash") < at("item_clause"));
}

#[test]
fn switches_mask_their_facts() {
    let c = Config::parse("lookahead@leftovers=0").unwrap().checks;
    assert_eq!(c.mask() & F_LEFTOVERS, 0);
    assert_eq!(c.mask() & (F_LIFE_ORB | F_LIFE_ORB_SF | F_ROCKY_HELMET), (F_LIFE_ORB | F_LIFE_ORB_SF | F_ROCKY_HELMET) & Checks::default().mask());
    let c = Config::parse("lookahead@checks=0,life_orb=1").unwrap().checks;
    assert_eq!(c.mask() & MASK, F_LIFE_ORB | F_LIFE_ORB_SF);
    assert_eq!(Config::parse("lookahead@checks=0").unwrap().checks.mask(), 0);
    assert_eq!(Checks::ALL.mask() & MASK, MASK);
    assert!(Config::parse("lookahead@rocky_helmet=2").is_none());
    // berry and sash: inside checks, each its own switch; clause: a rule checks leaves
    let c = |n: &str| Config::parse(n).unwrap().checks;
    assert_eq!(c("lookahead").mask() & (F_SITRUS | F_SASH), F_SITRUS | F_SASH);
    assert_eq!(c("lookahead@berry=0").mask() & (F_SITRUS | F_SASH), F_SASH);
    assert_eq!(c("lookahead@sash=0").mask() & (F_SITRUS | F_SASH), F_SITRUS);
    assert_eq!(c("lookahead@checks=0,sash=1").mask(), F_SASH);
    assert!(c("lookahead@checks=0").clause);
    assert_eq!(c("lookahead@berry=0,sash=0,clause=0"), Checks { berry: false, sash: false, clause: false, ..Checks::ALL });
    // `Checks::DEV10`: without the Berry, Sash and Item Clause checks, the turn-order and damage evidence
    // and `theirmega`
    assert_eq!(c("lookahead@berry=0,sash=0,clause=0,speed_one=0,scarf=0,speedhp=0,damage=0,theirmega=1"), Checks::DEV10);
    assert!(Config::parse("lookahead@megaspent=0").is_none(), "no Mega Stone rule: a team may carry any number");
    assert!(Config::parse("lookahead@berry=2").is_none() && Config::parse("lookahead@clause=x").is_none());
}
