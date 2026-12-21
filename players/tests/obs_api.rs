//! The values the observation reads from the players crate: the estimate's real type, priority and
//! effectiveness, dex power, effective speed (Unburden, Slow Start, Protosynthesis), turn order, Mega
//! fighters and entry hazards.

mod common;
use battle::*;
use common::*;
use cg_engine::sim::calc::modify;
use cg_engine::sim::data::*;
use players::estimate::{dex_hits, dex_power};
use players::order::{frac_priority, pair_order, turn_order, Act};
use players::view::{build_stats, hazard_loss, mega_fighter, mega_form_now, neutral_stats, speed};
use players::*;

fn vs(team: Vec<SetMsg>, opp: &str) -> T {
    let mut pv = vec![opp];
    for p in PREVIEW {
        if p != opp && pv.len() < 6 {
            pv.push(p);
        }
    }
    T::new(fill(team), &pv)
}

fn mid(id: &str) -> MoveId {
    MoveId::from_id(id).unwrap_or_else(|| panic!("move {}", id))
}

fn hit(t: &T, mv: &str) -> Hit {
    let b = t.bt();
    Estimator::new(b).hit(b, t.own(), false, mid(mv), t.opp())
}

fn hit_back(t: &T, mv: &str) -> Hit {
    let b = t.bt();
    Estimator::new(b).hit(b, t.opp(), false, mid(mv), t.own())
}

fn sp(id: &str) -> SpeciesId {
    SpeciesId::from_id(id).unwrap_or_else(|| panic!("species {}", id))
}

fn own_speed(t: &T) -> u32 {
    let b = t.bt();
    speed(&Fighter::of(b, t.own(), false), &FieldView::of(b))
}

#[test]
fn hit_carries_real_type_priority_and_effectiveness() {
    // Pixilate: Hyper Voice is Fairy; Fairy on Garchomp (Dragon/Ground) x2
    let t = vs(vec![set("sylveon", None, "pixilate", &["hypervoice", "moonblast", "protect", "calmmind"])], "garchomp");
    let h = hit(&t, "hypervoice");
    assert_eq!(h.move_type, Type::Fairy);
    assert_eq!(h.priority, 0);
    assert_eq!(h.effectiveness, 2.0);
    assert!(h.mid > 0);
    // Weather Ball in sun is Fire
    let mut t = vs(vec![set("sylveon", None, "cutecharm", &["weatherball", "moonblast", "protect", "calmmind"])], "corviknight");
    t.e(&weather("sunnyday"));
    let h = hit(&t, "weatherball");
    assert_eq!(h.move_type, Type::Fire);
    // Fire on Corviknight (Steel/Flying): x2
    assert_eq!(h.effectiveness, 2.0);
    // type immunity: Earthquake on Corviknight; resisted: Iron Head on Corviknight
    let t = vs(vec![set("garchomp", None, "roughskin", &["earthquake", "ironhead", "protect", "rest"])], "corviknight");
    let h = hit(&t, "earthquake");
    assert_eq!((h.effectiveness, h.move_type), (0.0, Type::Ground));
    assert!(h.is_zero());
    assert!(h.accuracy > 0.99, "chance to hit is kept for an immune target: {}", h.accuracy);
    assert_eq!(hit(&t, "ironhead").effectiveness, 0.5);
    // ability immunity once revealed: Volt Absorb against Thunderbolt
    let mut t = vs(vec![set("rotomwash", None, "levitate", &["thunderbolt", "hydropump", "protect", "rest"])], "rotomwash");
    assert_eq!(hit(&t, "thunderbolt").effectiveness, 1.0);
    t.e(&ability("opp", "rotomwash", "voltabsorb"));
    assert_eq!(hit(&t, "thunderbolt").effectiveness, 0.0);
}

#[test]
fn status_moves_keep_type_priority_and_accuracy() {
    let t = vs(vec![set("liepard", None, "prankster", &["thunderwave", "knockoff", "protect", "uturn"])], "dragonite");
    let h = hit(&t, "thunderwave");
    assert_eq!(h.move_type, Type::Electric);
    assert_eq!(h.priority, 1);
    assert!((h.accuracy - 0.9).abs() < 1e-6, "{}", h.accuracy);
    assert_eq!((h.min, h.max, h.effectiveness), (0, 0, 0.0));
    assert_eq!(h.expected(), 0.0);
    // a damaging move of the same user keeps its priority
    assert_eq!(hit(&t, "knockoff").priority, 0);
}

#[test]
fn opposing_move_type_follows_their_revealed_ability() {
    let mut t = vs(vec![set("garchomp", None, "roughskin", &["earthquake", "dragonclaw", "protect", "rest"])], "dragonite");
    assert_eq!(hit_back(&t, "extremespeed").move_type, Type::Normal);
    assert_eq!(hit_back(&t, "extremespeed").priority, 2);
    t.e(&ability("opp", "dragonite", "aerilate"));
    let h = hit_back(&t, "extremespeed");
    assert_eq!(h.move_type, Type::Flying);
    assert_eq!(h.effectiveness, 1.0);
}

#[test]
fn dex_hits_and_power() {
    assert_eq!(dex_hits(mid("bodyslam")), (1.0, 1.0));
    assert_eq!(dex_hits(mid("bulletseed")), (2.0, 5.0));
    assert_eq!(dex_hits(mid("dualwingbeat")), (2.0, 2.0));
    assert_eq!(dex_hits(mid("tripleaxel")), (1.0, 6.0));
    assert_eq!(dex_hits(mid("populationbomb")), (1.0, 10.0));
    assert_eq!(dex_power(mid("bulletseed")), (50.0, 125.0));
    assert_eq!(dex_power(mid("tripleaxel")), (20.0, 120.0));
    assert_eq!(dex_power(mid("swordsdance")), (0.0, 0.0));
}

#[test]
fn unburden_doubles_speed_after_losing_the_item_this_stint() {
    let haw = || set("hawlucha", Some("sitrusberry"), "unburden", &["acrobatics", "closecombat", "protect", "swordsdance"]);
    let mut t = vs(vec![haw()], "garchomp");
    let s0 = own_speed(&t);
    t.e(&item("own", "hawlucha", "sitrusberry"));
    assert!(matches!(t.bt().mon(t.own()).item, ItemState::Gone(_)));
    assert_eq!(own_speed(&t), modify(s0, 8192));
    // gone on the way out: back in, no Unburden
    t.switch("own", "hawlucha", "snorlax");
    t.switch("own", "snorlax", "hawlucha");
    assert_eq!(own_speed(&t), s0);
    // no item from the start: no Unburden
    let t = vs(vec![set("hawlucha", None, "unburden", &["acrobatics", "closecombat", "protect", "swordsdance"])], "garchomp");
    assert_eq!(own_speed(&t), t.bt().sets[0].stats[5] as u32);
    // the opponent's, once its ability is shown
    let mut t = vs(vec![haw()], "hawlucha");
    let b = t.bt();
    let s_opp = speed(&Fighter::of(b, t.opp(), false), &FieldView::of(b));
    t.e(&ability("opp", "hawlucha", "unburden"));
    t.e(&item("opp", "hawlucha", "sitrusberry"));
    let b = t.bt();
    assert_eq!(speed(&Fighter::of(b, t.opp(), false), &FieldView::of(b)), modify(s_opp, 8192));
}

#[test]
fn slow_start_halves_speed_for_five_turns() {
    let mut t = vs(vec![set("garchomp", None, "slowstart", &["earthquake", "dragonclaw", "protect", "rest"])], "garchomp");
    let s = t.bt().sets[0].stats[5] as u32;
    for turn in 1..=5 {
        if turn > 1 {
            t.turn(turn);
        }
        assert_eq!(own_speed(&t), modify(s, 2048), "turn {}", turn);
    }
    t.turn(6);
    assert_eq!(own_speed(&t), s);
    // switched in on turn 6: halved through turn 11
    t.switch("own", "garchomp", "snorlax");
    t.switch("own", "snorlax", "garchomp");
    t.turn(11);
    assert_eq!(own_speed(&t), modify(s, 2048));
    t.turn(12);
    assert_eq!(own_speed(&t), s);
}

#[test]
fn protosynthesis_raises_speed_only_when_speed_is_the_stat() {
    let mut t = vs(vec![set("garchomp", None, "protosynthesis", &["earthquake", "dragonclaw", "protect", "rest"])], "dragonite");
    let s = own_speed(&t);
    t.e(r#"{"k":"volatile","side":"own","mon":"garchomp","effect":"protosynthesis","detail":0}"#);
    assert_eq!(own_speed(&t), s);
    let mut t = vs(vec![set("garchomp", None, "quarkdrive", &["earthquake", "dragonclaw", "protect", "rest"])], "dragonite");
    t.e(r#"{"k":"volatile","side":"own","mon":"garchomp","effect":"quarkdrive","detail":4}"#);
    assert_eq!(own_speed(&t), modify(s, 6144));
}

fn fighter(species: &str, spe: u16, ability: &str, item: Option<&str>) -> Fighter {
    let mut f = Fighter::species(sp(species), Side::Own);
    f.stats[5] = spe;
    f.ability = AbilityId::from_id(ability);
    f.item = item.map(|i| ItemId::from_id(i).unwrap());
    f
}

#[test]
fn turn_order_priority_speed_trick_room_ties() {
    let field = FieldView::default();
    let tr = FieldView { trick_room: true, ..field };
    let a = fighter("garchomp", 100, "roughskin", None);
    let b = Fighter { side: Side::Opp, ..fighter("dragonite", 90, "multiscale", None) };
    let tackle = [mid("bodyslam")];
    assert_eq!(turn_order(&field, &a, None, mid("bodyslam"), &b, None, &tackle), (true, false));
    assert_eq!(turn_order(&tr, &a, None, mid("bodyslam"), &b, None, &tackle), (false, true));
    // a priority move among theirs: ours is not first; last only if after every one of their moves
    let both = [mid("bodyslam"), mid("extremespeed")];
    assert_eq!(turn_order(&field, &a, None, mid("bodyslam"), &b, None, &both), (false, false));
    assert_eq!(turn_order(&field, &a, None, mid("bodyslam"), &b, None, &[mid("extremespeed")]), (false, true));
    assert_eq!(turn_order(&field, &a, None, mid("quickattack"), &b, None, &tackle), (true, false));
    // a tie: neither
    let c = Fighter { side: Side::Opp, ..fighter("dragonite", 100, "multiscale", None) };
    assert_eq!(turn_order(&field, &a, None, mid("bodyslam"), &c, None, &tackle), (false, false));
    // no moves of theirs: neither
    assert_eq!(turn_order(&field, &a, None, mid("bodyslam"), &b, None, &[]), (false, false));
    // Tailwind on our side doubles our speed
    let mut tw = field;
    tw.screens[0][3] = true;
    let slow = fighter("garchomp", 60, "roughskin", None);
    assert_eq!(turn_order(&tw, &slow, None, mid("bodyslam"), &b, None, &tackle), (true, false));
}

#[test]
fn turn_order_fractional_priority() {
    let field = FieldView::default();
    let fast = fighter("garchomp", 100, "roughskin", None);
    let slow = Fighter { side: Side::Opp, ..fighter("dragonite", 90, "multiscale", None) };
    let tackle = [mid("bodyslam")];
    // Quick Claw on the slower side: our "first" can no longer be sure
    let claw = Fighter { side: Side::Opp, ..fighter("dragonite", 90, "multiscale", Some("quickclaw")) };
    assert_eq!(frac_priority(&claw, mid("bodyslam")), (0, 1));
    assert_eq!(turn_order(&field, &fast, None, mid("bodyslam"), &claw, None, &tackle), (false, false));
    // on the faster side it changes nothing
    let fast_claw = fighter("garchomp", 100, "roughskin", Some("quickclaw"));
    assert_eq!(turn_order(&field, &fast_claw, None, mid("bodyslam"), &slow, None, &tackle), (true, false));
    // Quick Draw: damaging moves only
    let draw = Fighter { side: Side::Opp, ..fighter("slowbrogalar", 50, "quickdraw", None) };
    assert_eq!(turn_order(&field, &fast, None, mid("bodyslam"), &draw, None, &tackle), (false, false));
    assert_eq!(turn_order(&field, &fast, None, mid("bodyslam"), &draw, None, &[mid("calmmind")]), (true, false));
    // Stall: last within its priority even when faster
    let stall = fighter("sableye", 200, "stall", None);
    assert_eq!(frac_priority(&stall, mid("bodyslam")), (-1, -1));
    assert_eq!(turn_order(&field, &stall, None, mid("bodyslam"), &slow, None, &tackle), (false, true));
    // but not across priority levels
    assert_eq!(turn_order(&field, &stall, None, mid("quickattack"), &slow, None, &tackle), (true, false));
    // Mycelium Might: status moves only, and Quick Claw does not work for them
    let myc = fighter("garchomp", 200, "myceliummight", Some("quickclaw"));
    assert_eq!(frac_priority(&myc, mid("swordsdance")), (-1, -1));
    assert_eq!(frac_priority(&myc, mid("bodyslam")), (0, 1));
    assert_eq!(turn_order(&field, &myc, None, mid("swordsdance"), &slow, None, &tackle), (false, true));
    // the pair function directly
    assert_eq!(pair_order(&field, Act::plain(&fast, mid("bodyslam")), Act::plain(&slow, mid("bodyslam"))), (true, false));
}

#[test]
fn turn_order_with_mega_forms() {
    let field = FieldView::default();
    let me = fighter("garchomp", 100, "roughskin", None);
    let foe = Fighter { side: Side::Opp, ..fighter("dragonite", 90, "multiscale", None) };
    let foe_mega = Fighter { stats: { let mut s = foe.stats; s[5] = 110; s }, ..foe };
    let tackle = [mid("bodyslam")];
    // their Mega form is faster: both forms must agree
    assert_eq!(turn_order(&field, &me, None, mid("bodyslam"), &foe, Some(&foe_mega), &tackle), (false, false));
    // our Mega form outspeeds both
    let me_mega = Fighter { stats: { let mut s = me.stats; s[5] = 120; s }, ..me };
    assert_eq!(turn_order(&field, &me, Some(&me_mega), mid("bodyslam"), &foe, Some(&foe_mega), &tackle), (true, false));
    // the fractional priority comes from the form before Mega Evolving (Stall), priority from the Mega's ability
    let stall = fighter("sableye", 200, "stall", None);
    let stall_mega = Fighter { ability: AbilityId::from_id("magicbounce"), ..stall };
    assert_eq!(turn_order(&field, &stall, Some(&stall_mega), mid("bodyslam"), &foe, None, &tackle), (false, true));
    let prank = fighter("sableye", 10, "keeneye", None);
    let prank_mega = Fighter { ability: AbilityId::from_id("prankster"), ..prank };
    assert_eq!(turn_order(&field, &prank, Some(&prank_mega), mid("willowisp"), &foe, None, &tackle), (true, false));
    assert_eq!(turn_order(&field, &prank, None, mid("willowisp"), &foe, None, &tackle), (false, true));
}

#[test]
fn mega_fighters_ours_and_theirs() {
    let chomp = || set("garchomp", Some("garchompitez"), "roughskin", &["dragonclaw", "earthquake", "protect", "rest"]);
    let t = vs(vec![chomp()], "garchomp");
    let b = t.bt();
    let ours = Fighter::mega_now(b, t.own(), None, None).expect("own Mega");
    assert_eq!(ours, Fighter::own(b, 0, true));
    assert_eq!(ours.form.id(), "garchompmegaz");
    // theirs: item unknown, no Mega; with the true stone, the fixed rule's stats in the Mega form
    assert!(mega_form_now(b, t.opp(), None).is_none());
    assert!(Fighter::mega_now(b, t.opp(), None, None).is_none());
    let stone = ItemId::from_id("garchompitez").unwrap();
    let theirs = Fighter::mega_now(b, t.opp(), Some(stone), None).expect("their Mega");
    let mut want = neutral_stats(sp("garchompmegaz"));
    want[0] = neutral_stats(sp("garchomp"))[0];
    assert_eq!(theirs.stats, want);
    assert_eq!(theirs.ability, sp("garchompmegaz").data().abilities.first().copied());
    assert_eq!(theirs.types, sp("garchompmegaz").data().types);
    // with a nature and points
    let n = nature_from_id("jolly").unwrap();
    let pts = [2, 32, 0, 0, 0, 32];
    let m = Fighter::mega_now(b, t.opp(), Some(stone), Some((n, pts))).unwrap();
    assert_eq!(m.stats[1..], build_stats(sp("garchompmegaz"), n, pts)[1..]);
    // a stone of another species gives nothing
    assert!(mega_fighter(&Fighter::of(b, t.opp(), false), ItemId::from_id("abomasite").unwrap(), None).is_none());
    // their side Mega Evolved: no more
    let mut t = vs(vec![chomp()], "garchomp");
    t.e(r#"{"k":"mega","side":"opp","mon":"garchomp","form":"garchompmegaz"}"#);
    assert!(mega_form_now(t.bt(), t.opp(), Some(stone)).is_none());
    assert!(mega_form_now(t.bt(), t.own(), None).is_some());
}

#[test]
fn entry_hazard_loss() {
    let team = vec![
        set("garchomp", None, "roughskin", &["earthquake", "dragonclaw", "protect", "rest"]),
        set("charizard", None, "blaze", &["flamethrower", "airslash", "protect", "roost"]),
        set("clefable", None, "magicguard", &["moonblast", "protect", "calmmind", "moonlight"]),
    ];
    let mut t = vs(team, "dragonite");
    let b = t.bt();
    let field = FieldView::of(b);
    let f = |b: &Battle, slot: u8| Fighter::of(b, Who { side: Side::Own, slot }, false);
    assert_eq!(hazard_loss(b, &f(b, 0), &field), 0.0);
    t.e(&side_cond("own", "stealthrock"));
    t.e(&side_cond("own", "spikes"));
    t.e(&side_cond("own", "spikes"));
    let b = t.bt();
    let mx = |s: usize| b.sets[s].stats[0] as f64;
    // Garchomp: Rock resisted (Ground), Spikes 2 layers (4/24)
    let want = ((mx(0) / 16.0).floor() + (4.0 * mx(0) / 24.0).floor()) / mx(0);
    assert!((hazard_loss(b, &f(b, 0), &field) as f64 - want).abs() < 1e-6);
    // Charizard: Rock x4, flying so no Spikes
    let want = (mx(1) / 2.0).floor() / mx(1);
    assert!((hazard_loss(b, &f(b, 1), &field) as f64 - want).abs() < 1e-6);
    // Magic Guard: nothing
    assert_eq!(hazard_loss(b, &f(b, 2), &field), 0.0);
    // the opponent's side has none
    assert_eq!(hazard_loss(b, &Fighter::of(b, t.opp(), false), &field), 0.0);
}
