//! The doubles view of an opposing Illusion user (players/src/doubles/view.rs), played through the engine
//! with scripted outcomes and fed the rows of each step as the environment does: shown as the Pokémon it
//! imitates (Showdown's onBeforeSwitchIn: the last unfainted one after it in the party), and found out for
//! good when that Pokémon comes in, even when it faints at once and is replaced before the next turn
//! (Showdown keeps `pokemon.illusion` then: only a damaging hit or the ability ending clears it).

use cg_engine::sim::data::*;
use cg_engine::sim::doubles::PosChoice;
use cg_engine::sim::log::Row;
use cg_engine::sim::outcome::{EffectRef, Key, Outcomes, Site};
use cg_engine::sim::state::State;
use cg_engine::sim::{Kind, MonSpec};
use players::doubles::view::{disguised_as, DView};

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

/// species, ability, moves
type Set<'a> = (&'a str, &'a str, &'a [&'a str]);

fn spec(s: &Set) -> MonSpec {
    let mut m = [MoveId::NONE; 4];
    for (i, x) in s.2.iter().enumerate() {
        m[i] = MoveId::from_id(x).unwrap_or_else(|| panic!("move {}", x));
    }
    MonSpec {
        species: SpeciesId::from_id(s.0).unwrap_or_else(|| panic!("species {}", s.0)),
        ability: AbilityId::from_id(s.1).unwrap_or_else(|| panic!("ability {}", s.1)),
        item: ItemId::NONE,
        moves: m,
        nmoves: s.2.len() as u8,
        nature: nature_from_id("serious").unwrap(),
        evs: [0; 6],
        gender: 1,
    }
}

/// Six sets: the four given (brought in that order), then copies of the last.
fn roster(t: &[Set]) -> [MonSpec; 6] {
    std::array::from_fn(|i| spec(&t[i.min(t.len() - 1)]))
}

fn mv(index: u8, target: i8) -> PosChoice {
    PosChoice::Move { index, mega: false, target }
}

const WALL: Set = ("snorlax", "thickfat", &["bodyslam", "calmmind"]);
const ZOROARK: Set = ("zoroark", "illusion", &["calmmind"]);
const CLEFABLE: Set = ("clefable", "friendguard", &["calmmind"]);
const PICKS: [u8; 4] = [0, 1, 2, 3];

/// Seat 1's view of side 0, kept as the environment keeps it: the rows of each step, then the State.
struct Game {
    s: State,
    view: DView,
}

impl Game {
    fn new() -> Game {
        let (p0, p1) = (roster(&[WALL, WALL, ZOROARK, CLEFABLE]), roster(&[WALL, WALL, WALL, WALL]));
        let mut rows: Vec<Row> = Vec::new();
        let s = State::start_doubles([&p0[..], &p1[..]], [PICKS, PICKS], &mut Script, Some(&mut rows)).unwrap();
        let mut view = DView::preview(1, &p1, &p0);
        view.start(&s, PICKS, PICKS, &rows);
        Game { s, view }
    }

    fn step(&mut self, a: Option<[PosChoice; 2]>, b: Option<[PosChoice; 2]>) {
        let mut rows: Vec<Row> = Vec::new();
        self.s.step_doubles([a, b], &mut Script, Some(&mut rows)).unwrap();
        self.view.update(&self.s, PICKS, &rows);
    }

    /// the roster index seat 1 sees at side 0's position
    fn shown(&self, pos: usize) -> Option<usize> {
        self.view.sides[1].at(pos)
    }
}

#[test]
fn illusion_is_found_out_when_the_imitated_comes_in_and_faints_at_once() {
    let mut g = Game::new();
    // Zoroark comes in for the lead at position 0: disguised as Clefable, the last after it in the party
    g.step(Some([PosChoice::Switch(2), mv(1, 0)]), Some([mv(1, 0), mv(1, 0)]));
    assert!(g.s.sides[0].mons[2].illusion);
    assert_eq!(disguised_as(&g.s, 0, 2, &[]), Some(3));
    assert_eq!(g.shown(0), Some(3), "shown as Clefable");
    // Clefable itself comes in at position 1 and faints to the first attack: Zoroark is found out
    g.s.sides[0].mons[3].hp = 1;
    g.step(Some([mv(0, 0), PosChoice::Switch(3)]), Some([mv(0, 2), mv(1, 0)]));
    assert!(g.s.sides[0].mons[3].fainted);
    assert!(g.s.sides[0].mons[2].illusion, "the disguise itself still holds in the game");
    assert_eq!(g.shown(0), Some(2), "found out: shown as itself");
    // the replacement comes in; Zoroark stays found out
    let o = g.s.doubles_options()[0];
    assert_eq!(o.kind, Kind::Replace);
    g.step(Some([PosChoice::Pass, PosChoice::Switch(1)]), None);
    assert_eq!(g.shown(0), Some(2));
    assert_eq!(g.shown(1), Some(1));
}
