//! The doubles view puts an ability that changed HP on its holder. An absorbing ability (Water Absorb, Volt
//! Absorb, Dry Skin, Earth Eater) and Cheek Pouch write their heal on the holder with `of` the other Pokémon
//! (the move's user); Hospitality, Liquid Ooze, Rough Skin, Iron Barbs, Aftermath, Innards Out and Bad Dreams
//! write their row on the other Pokémon with `of` the holder. Each case has two tests: the holder is marked,
//! and the other Pokémon keeps what each seat knew of it.

use cg_engine::sim::data::*;
use cg_engine::sim::doubles::PosChoice;
use cg_engine::sim::log::{Fx, Row, Who};
use cg_engine::sim::outcome::{EffectRef, Key, Outcomes, Site};
use cg_engine::sim::state::State;
use cg_engine::sim::MonSpec;
use players::doubles::view::DView;

/// Accuracy always hits; no crits or chance effects; the lowest roll; ties go to the first.
struct Script;

impl Outcomes for Script {
    fn chance(&mut self, site: &Site, _: u32, _: u32) -> bool {
        matches!(site.key, Key::Accuracy | Key::Protect)
    }
    fn range(&mut self, _: &Site, lo: i32, _: i32) -> i32 {
        lo
    }
    fn sample(&mut self, _: &Site, values: &[i32]) -> i32 {
        values[0]
    }
    fn tie(&mut self, _: &Site, a: u8, _: u8) -> u8 {
        a
    }
    fn tie_effects(&mut self, _: &Site, _: EffectRef, _: EffectRef) -> bool {
        true
    }
    fn sample_str(&mut self, _: &Site, _: &[&'static str]) -> usize {
        0
    }
}

/// species, ability, item, moves
type Set<'a> = (&'a str, &'a str, &'a str, &'a [&'a str]);

fn spec(s: &Set) -> MonSpec {
    let mut m = [MoveId::NONE; 4];
    for (i, x) in s.3.iter().enumerate() {
        m[i] = MoveId::from_id(x).unwrap_or_else(|| panic!("move {}", x));
    }
    MonSpec {
        species: SpeciesId::from_id(s.0).unwrap_or_else(|| panic!("species {}", s.0)),
        ability: AbilityId::from_id(s.1).unwrap_or_else(|| panic!("ability {}", s.1)),
        item: if s.2.is_empty() { ItemId::NONE } else { ItemId::from_id(s.2).unwrap_or_else(|| panic!("item {}", s.2)) },
        moves: m,
        nmoves: s.3.len() as u8,
        nature: nature_from_id("serious").unwrap(),
        evs: [0; 6],
        gender: 1,
    }
}

/// Six sets: the ones given (brought in that order), then copies of the last.
fn roster(t: &[Set]) -> [MonSpec; 6] {
    std::array::from_fn(|i| spec(&t[i.min(t.len() - 1)]))
}

fn mv(index: u8, target: i8) -> PosChoice {
    PosChoice::Move { index, mega: false, target }
}

const WALL: Set = ("snorlax", "thickfat", "", &["bodyslam", "calmmind"]);
const PICKS: [u8; 4] = [0, 1, 2, 3];

fn ab(id: &str) -> AbilityId {
    AbilityId::from_id(id).unwrap_or_else(|| panic!("ability {}", id))
}

/// A game in progress with both seats' views.
struct Game {
    s: State,
    v: [DView; 2],
    rows: Vec<Row>,
}

impl Game {
    fn new(p0: &[MonSpec; 6], p1: &[MonSpec; 6]) -> Game {
        let mut rows = Vec::new();
        let s = State::start_doubles([&p0[..], &p1[..]], [PICKS, PICKS], &mut Script, Some(&mut rows)).unwrap();
        let mut v = [DView::preview(0, p0, p1), DView::preview(1, p1, p0)];
        for x in v.iter_mut() {
            x.start(&s, PICKS, PICKS, &rows);
        }
        Game { s, v, rows }
    }

    fn step(&mut self, a: [PosChoice; 2], b: [PosChoice; 2]) {
        self.rows.clear();
        self.s.step_doubles([Some(a), Some(b)], &mut Script, Some(&mut self.rows)).unwrap();
        for x in self.v.iter_mut() {
            x.update(&self.s, PICKS, &self.rows);
        }
    }

    /// The HP row `ability` caused: (on, before, after, of).
    fn hp_row(&self, ability: AbilityId) -> (Who, u16, u16, Option<Who>) {
        self.rows
            .iter()
            .find_map(|r| match *r {
                Row::Hp { p, before, after, cause: Fx::Ability(a), of } if a == ability => Some((p, before, after, of)),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no HP row of {:?}: {:?}", ability, self.rows))
    }

    /// The ability seat `seat` shows on `w` (side, roster index).
    fn shown(&self, seat: usize, w: Who) -> Option<AbilityId> {
        let rel = if w.0 as usize == seat { 0 } else { 1 };
        self.v[seat].sides[rel].mons[w.1 as usize].ability
    }
}

/// An HP row caused by `a`, held by `holder`; `other` is the Pokémon the row names besides it, whose own
/// ability is `other_ab`.
struct Case {
    g: Game,
    a: AbilityId,
    holder: Who,
    other: Who,
    other_ab: AbilityId,
}

impl Case {
    /// Checks the engine row: `row` is its (`p`, `of`), and it heals or takes HP.
    fn new(g: Game, ability: &str, holder: Who, other: Who, other_ab: &str, row: (Who, Who), heal: bool) -> Case {
        let a = ab(ability);
        let (p, before, after, o) = g.hp_row(a);
        assert_eq!((p, o), (row.0, Some(row.1)), "{}: the row's `p` and `of`", ability);
        assert_eq!(after > before, heal, "{}: {} -> {}", ability, before, after);
        Case { g, a, holder, other, other_ab: ab(other_ab) }
    }

    /// Both seats show the holder's ability.
    fn marks_the_holder(&self) {
        for seat in 0..2 {
            assert_eq!(self.g.shown(seat, self.holder), Some(self.a), "seat {} sees the holder's ability", seat);
        }
    }

    /// The other Pokémon's seat still shows its own ability; the foe's seat still knows nothing of it.
    fn leaves_the_other(&self) {
        for seat in 0..2 {
            let want = if self.other.0 as usize == seat { Some(self.other_ab) } else { None };
            assert_eq!(self.g.shown(seat, self.other), want, "seat {} keeps what it knew of the other Pokémon", seat);
        }
    }
}

/// Seat 0's left Pokémon holds `ability` (and `item`) at 100 HP; seat 1's left uses `attack` on it. The heal
/// is on the holder with `of` the attacker.
fn absorbs(ability: &str, item: &str, attack: &'static str) -> Case {
    let holder: Set = ("snorlax", ability, item, &["calmmind"]);
    let attacker: Set = ("snorlax", "thickfat", "", &[attack, "calmmind"]);
    let mut g = Game::new(&roster(&[holder, WALL]), &roster(&[attacker, WALL]));
    g.s.sides[0].mons[0].hp = 100;
    g.step([mv(0, 0), mv(1, 0)], [mv(0, 1), mv(1, 0)]);
    Case::new(g, ability, (0, 0), (1, 0), "thickfat", ((0, 0), (1, 0)), true)
}

#[test]
fn water_absorb_marks_the_holder() {
    absorbs("waterabsorb", "", "hydropump").marks_the_holder();
}

#[test]
fn water_absorb_leaves_the_attacker() {
    absorbs("waterabsorb", "", "hydropump").leaves_the_other();
}

#[test]
fn volt_absorb_marks_the_holder() {
    absorbs("voltabsorb", "", "thunderbolt").marks_the_holder();
}

#[test]
fn volt_absorb_leaves_the_attacker() {
    absorbs("voltabsorb", "", "thunderbolt").leaves_the_other();
}

#[test]
fn dry_skin_marks_the_holder() {
    absorbs("dryskin", "", "hydropump").marks_the_holder();
}

#[test]
fn dry_skin_leaves_the_attacker() {
    absorbs("dryskin", "", "hydropump").leaves_the_other();
}

#[test]
fn earth_eater_marks_the_holder() {
    absorbs("eartheater", "", "earthpower").marks_the_holder();
}

#[test]
fn earth_eater_leaves_the_attacker() {
    absorbs("eartheater", "", "earthpower").leaves_the_other();
}

// the berry is eaten during the attacker's move, so the heal's `of` is the attacker
#[test]
fn cheek_pouch_after_a_resist_berry_marks_the_holder() {
    absorbs("cheekpouch", "chopleberry", "aurasphere").marks_the_holder();
}

#[test]
fn cheek_pouch_after_a_resist_berry_leaves_the_attacker() {
    absorbs("cheekpouch", "chopleberry", "aurasphere").leaves_the_other();
}

/// Seat 1's left flings a berry at seat 0's Cheek Pouch holder, which eats it: `of` is the Fling user.
fn cheek_pouch_fling() -> Case {
    let holder: Set = ("snorlax", "cheekpouch", "", &["calmmind"]);
    let flinger: Set = ("snorlax", "thickfat", "chopleberry", &["fling", "calmmind"]);
    let mut g = Game::new(&roster(&[holder, WALL]), &roster(&[flinger, WALL]));
    g.s.sides[0].mons[0].hp = 100;
    g.step([mv(0, 0), mv(1, 0)], [mv(0, 1), mv(1, 0)]);
    Case::new(g, "cheekpouch", (0, 0), (1, 0), "thickfat", ((0, 0), (1, 0)), true)
}

#[test]
fn cheek_pouch_after_fling_marks_the_holder() {
    cheek_pouch_fling().marks_the_holder();
}

#[test]
fn cheek_pouch_after_fling_leaves_the_flinger() {
    cheek_pouch_fling().leaves_the_other();
}

/// Seat 0's Water Absorb holder is hit by its ally's Surf: `of` is the ally.
fn water_absorb_ally_surf() -> Case {
    let holder: Set = ("snorlax", "waterabsorb", "", &["calmmind"]);
    let surfer: Set = ("snorlax", "thickfat", "", &["surf", "calmmind"]);
    let mut g = Game::new(&roster(&[holder, surfer]), &roster(&[WALL]));
    g.s.sides[0].mons[0].hp = 100;
    g.step([mv(0, 0), mv(0, 0)], [mv(1, 0), mv(1, 0)]);
    Case::new(g, "waterabsorb", (0, 0), (0, 1), "thickfat", ((0, 0), (0, 1)), true)
}

#[test]
fn water_absorb_hit_by_its_allys_surf_marks_the_holder() {
    water_absorb_ally_surf().marks_the_holder();
}

#[test]
fn water_absorb_hit_by_its_allys_surf_leaves_the_surfer() {
    water_absorb_ally_surf().leaves_the_other();
}

/// The right Pokémon is called back for a Hospitality holder, which heals the damaged left one: the row is on
/// the ally, `of` the holder.
fn hospitality() -> Case {
    let host: Set = ("snorlax", "hospitality", "", &["calmmind"]);
    let mut g = Game::new(&roster(&[WALL, WALL, host]), &roster(&[WALL]));
    g.s.sides[0].mons[0].hp = 100;
    g.step([mv(1, 0), PosChoice::Switch(2)], [mv(1, 0), mv(1, 0)]);
    Case::new(g, "hospitality", (0, 2), (0, 0), "thickfat", ((0, 0), (0, 2)), true)
}

#[test]
fn hospitality_marks_the_holder() {
    hospitality().marks_the_holder();
}

#[test]
fn hospitality_leaves_the_healed_ally() {
    hospitality().leaves_the_other();
}

/// Seat 1's left Body Slams seat 0's left, which holds `ability` at `hp` HP (0 = full): the damage row is
/// on the attacker, `of` the holder.
fn contact(ability: &str, hp: u16) -> Case {
    let holder: Set = ("snorlax", ability, "", &["calmmind"]);
    let mut g = Game::new(&roster(&[holder, WALL]), &roster(&[WALL]));
    if hp > 0 {
        g.s.sides[0].mons[0].hp = hp;
    }
    g.step([mv(0, 0), mv(1, 0)], [mv(0, 1), mv(1, 0)]);
    Case::new(g, ability, (0, 0), (1, 0), "thickfat", ((1, 0), (0, 0)), false)
}

#[test]
fn rough_skin_marks_the_holder() {
    contact("roughskin", 0).marks_the_holder();
}

#[test]
fn rough_skin_leaves_the_attacker() {
    contact("roughskin", 0).leaves_the_other();
}

#[test]
fn iron_barbs_marks_the_holder() {
    contact("ironbarbs", 0).marks_the_holder();
}

#[test]
fn iron_barbs_leaves_the_attacker() {
    contact("ironbarbs", 0).leaves_the_other();
}

#[test]
fn aftermath_marks_the_holder() {
    contact("aftermath", 1).marks_the_holder();
}

#[test]
fn aftermath_leaves_the_attacker() {
    contact("aftermath", 1).leaves_the_other();
}

#[test]
fn innards_out_marks_the_holder() {
    contact("innardsout", 1).marks_the_holder();
}

#[test]
fn innards_out_leaves_the_attacker() {
    contact("innardsout", 1).leaves_the_other();
}

/// Seat 1's left Giga Drains seat 0's Liquid Ooze holder: the damage row is on the drainer, `of` the holder.
fn liquid_ooze() -> Case {
    let holder: Set = ("snorlax", "liquidooze", "", &["calmmind"]);
    let drainer: Set = ("snorlax", "thickfat", "", &["gigadrain", "calmmind"]);
    let mut g = Game::new(&roster(&[holder, WALL]), &roster(&[drainer, WALL]));
    g.step([mv(0, 0), mv(1, 0)], [mv(0, 1), mv(1, 0)]);
    Case::new(g, "liquidooze", (0, 0), (1, 0), "thickfat", ((1, 0), (0, 0)), false)
}

#[test]
fn liquid_ooze_marks_the_holder() {
    liquid_ooze().marks_the_holder();
}

#[test]
fn liquid_ooze_leaves_the_drainer() {
    liquid_ooze().leaves_the_other();
}

/// Seat 0's Bad Dreams holder puts seat 1's left to sleep: at the end of the turn the damage row is on the
/// sleeper, `of` the holder.
fn bad_dreams() -> Case {
    let holder: Set = ("snorlax", "baddreams", "", &["spore", "calmmind"]);
    let mut g = Game::new(&roster(&[holder, WALL]), &roster(&[WALL]));
    g.step([mv(0, 1), mv(1, 0)], [mv(1, 0), mv(1, 0)]);
    Case::new(g, "baddreams", (0, 0), (1, 0), "thickfat", ((1, 0), (0, 0)), false)
}

#[test]
fn bad_dreams_marks_the_holder() {
    bad_dreams().marks_the_holder();
}

#[test]
fn bad_dreams_leaves_the_sleeper() {
    bad_dreams().leaves_the_other();
}
