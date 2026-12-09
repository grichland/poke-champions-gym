//! The writer on small scripted doubles games: the engine plays them with fixed outcomes (every move hits, no
//! crits or chance effects, the lowest damage roll, ties to the first) and the lines are checked as text.

use cg_engine::sim::data::*;
use cg_engine::sim::doubles::PosChoice;
use cg_engine::sim::log::Row;
use cg_engine::sim::outcome::{EffectRef, Key, Outcomes, Site};
use cg_engine::sim::state::State;
use cg_engine::sim::MonSpec;
use ingest::line::{parse, Line};
use ingest::write::{HpMode, Writer};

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
        item: if s.2.is_empty() { ItemId::NONE } else { ItemId::from_id(s.2).unwrap() },
        moves: m,
        nmoves: s.3.len() as u8,
        nature: nature_from_id("serious").unwrap(),
        evs: [0; 6],
        gender: 1,
    }
}

/// A side of six from four sets (the last two are copies of the fourth); the four are brought, leads first.
fn team(t: &[Set; 4]) -> Vec<MonSpec> {
    let mut v: Vec<MonSpec> = t.iter().map(spec).collect();
    while v.len() < 6 {
        v.push(spec(&t[3]));
    }
    v
}

const fn mv(index: u8, target: i8) -> PosChoice {
    PosChoice::Move { index, mega: false, target }
}

/// A game and its writer, step by step.
struct Game {
    st: State,
    w: Writer,
}

impl Game {
    fn new(p1: &[Set; 4], p2: &[Set; 4], mode: HpMode) -> (Game, Vec<String>) {
        let (a, b) = (team(p1), team(p2));
        let picks = [[0, 1, 2, 3], [0, 1, 2, 3]];
        let mut rows: Vec<Row> = Vec::new();
        let st = State::start_doubles([&a, &b], picks, &mut Script, Some(&mut rows)).unwrap();
        let mut w = Writer::new([&a, &b], picks, mode);
        let lines = w.start(&st, &rows);
        (Game { st, w }, text(&lines))
    }

    fn step(&mut self, c: [Option<[PosChoice; 2]>; 2]) -> Vec<String> {
        let mut rows: Vec<Row> = Vec::new();
        self.st.step_doubles(c, &mut Script, Some(&mut rows)).unwrap();
        let lines = self.w.step(&c, &rows, &self.st);
        text(&lines)
    }
}

/// The lines as text; each must parse back to itself.
fn text(lines: &[Line]) -> Vec<String> {
    lines
        .iter()
        .map(|l| {
            let s = l.to_string();
            assert_eq!(parse(&s).as_ref(), Ok(l), "{}", s);
            s
        })
        .collect()
}

const P1: [Set; 4] = [
    ("garchomp", "roughskin", "", &["dragonclaw", "protect", "earthquake"]),
    ("incineroar", "intimidate", "", &["fakeout", "flareblitz"]),
    ("primarina", "torrent", "", &["moonblast"]),
    ("corviknight", "pressure", "", &["bravebird"]),
];
const P2: [Set; 4] = [
    ("gholdengo", "goodasgold", "", &["shadowball", "makeitrain"]),
    ("kingambit", "defiant", "leftovers", &["kowtowcleave", "suckerpunch"]),
    ("dragonite", "multiscale", "", &["extremespeed"]),
    ("dondozo", "unaware", "", &["wavecrash"]),
];

fn lines(x: &[&str]) -> Vec<String> {
    x.iter().map(|s| s.to_string()).collect()
}

const T1: [Option<[PosChoice; 2]>; 2] = [Some([mv(0, 1), mv(0, 2)]), Some([mv(0, 1), mv(0, 1)])];

#[test]
fn start_writes_the_preview_and_the_leads() {
    let (_, start) = Game::new(&P1, &P2, HpMode::Exact);
    let want = lines(&[
        "|clearpoke",
        "|poke|p1|Garchomp, L50, M|",
        "|poke|p1|Incineroar, L50, M|",
        "|poke|p1|Primarina, L50, M|",
        "|poke|p1|Corviknight, L50, M|",
        "|poke|p1|Corviknight, L50, M|",
        "|poke|p1|Corviknight, L50, M|",
        "|poke|p2|Gholdengo, L50, M|",
        "|poke|p2|Kingambit, L50, M|",
        "|poke|p2|Dragonite, L50, M|",
        "|poke|p2|Dondozo, L50, M|",
        "|poke|p2|Dondozo, L50, M|",
        "|poke|p2|Dondozo, L50, M|",
        "|teampreview|4",
        "|",
        "|teamsize|p1|4",
        "|teamsize|p2|4",
        "|start",
        "|switch|p1a: Garchomp|Garchomp, L50, M|183/183",
        "|switch|p1b: Incineroar|Incineroar, L50, M|170/170",
        "|switch|p2a: Gholdengo|Gholdengo, L50, M|162/162",
        "|switch|p2b: Kingambit|Kingambit, L50, M|175/175",
        "|-ability|p1b: Incineroar|Intimidate|boost",
        "|-unboost|p2a: Gholdengo|atk|1",
        "|-unboost|p2b: Kingambit|atk|1",
        "|-ability|p2b: Kingambit|Defiant|boost",
        "|-boost|p2b: Kingambit|atk|2",
        "|turn|1",
    ]);
    assert_eq!(start, want);
}

#[test]
fn a_turn_with_a_flinch_and_the_residual() {
    let (mut g, _) = Game::new(&P1, &P2, HpMode::Exact);
    let t1 = g.step(T1);
    let want = lines(&[
        "|",
        "|move|p1b: Incineroar|Fake Out|p2b: Kingambit",
        "|-resisted|p2b: Kingambit|1",
        "|-damage|p2b: Kingambit|166/175",
        "|move|p1a: Garchomp|Dragon Claw|p2a: Gholdengo",
        "|-resisted|p2a: Gholdengo|1",
        "|-damage|p2a: Gholdengo|127/162",
        "|move|p2a: Gholdengo|Shadow Ball|p1a: Garchomp",
        "|-damage|p1a: Garchomp|104/183",
        "|cant|p2b: Kingambit|flinch",
        "|",
        "|-heal|p2b: Kingambit|175/175|[from] item: Leftovers",
        "|upkeep",
        "|turn|2",
    ]);
    assert_eq!(t1, want);
}

/// Protect, a spread move (its `[spread]` list is not written: the gates drop it from both sides), a faint
/// with recoil after it, the end-of-turn replace, then an ability's damage with `[of]` and a spread move that
/// knocks out the user's ally.
#[test]
fn protect_spread_faint_and_replace() {
    let (mut g, _) = Game::new(&P1, &P2, HpMode::Exact);
    g.step(T1);
    let t2 = g.step([Some([mv(1, 0), mv(1, 1)]), Some([mv(1, 0), mv(0, 1)])]);
    let want = lines(&[
        "|",
        "|move|p1a: Garchomp|Protect|p1a: Garchomp",
        "|-singleturn|p1a: Garchomp|Protect",
        "|move|p2a: Gholdengo|Make It Rain|p1a: Garchomp",
        "|-activate|p1a: Garchomp|move: Protect",
        "|-resisted|p1b: Incineroar|1",
        "|-damage|p1b: Incineroar|128/170",
        "|-unboost|p2a: Gholdengo|spa|2",
        "|move|p1b: Incineroar|Flare Blitz|p2a: Gholdengo",
        "|-supereffective|p2a: Gholdengo|1",
        "|-damage|p2a: Gholdengo|0 fnt",
        "|faint|p2a: Gholdengo",
        "|-damage|p1b: Incineroar|86/170|[from] Recoil",
        "|move|p2b: Kingambit|Kowtow Cleave|p1a: Garchomp",
        "|-activate|p1a: Garchomp|move: Protect",
        "|",
        "|upkeep",
    ]);
    assert_eq!(t2, want);
    let r = g.step([None, Some([PosChoice::Switch(2), PosChoice::Pass])]);
    assert_eq!(r, lines(&["|", "|switch|p2a: Dragonite|Dragonite, L50, M|166/166", "|turn|3"]));
    let t3 = g.step([Some([mv(2, 0), mv(1, 2)]), Some([mv(0, 2), mv(1, 1)])]);
    let want = lines(&[
        "|",
        "|move|p2a: Dragonite|Extreme Speed|p1b: Incineroar",
        "|-damage|p1b: Incineroar|35/170",
        "|move|p2b: Kingambit|Sucker Punch|p1a: Garchomp",
        "|-damage|p1a: Garchomp|8/183",
        "|-damage|p2b: Kingambit|154/175|[from] ability: Rough Skin|[of] p1a: Garchomp",
        "|move|p1a: Garchomp|Earthquake|p2a: Dragonite",
        "|-immune|p2a: Dragonite",
        "|-supereffective|p1b: Incineroar|1",
        "|-supereffective|p2b: Kingambit|1",
        "|-damage|p1b: Incineroar|0 fnt",
        "|-damage|p2b: Kingambit|44/175",
        "|faint|p1b: Incineroar",
        "|",
        "|-heal|p2b: Kingambit|54/175|[from] item: Leftovers",
        "|upkeep",
    ]);
    assert_eq!(t3, want);
    assert!(g.w.alts.is_empty());
}

/// Public mode writes every HP in the percent form of a public log, both sides.
#[test]
fn public_mode_writes_percents() {
    let (mut g, start) = Game::new(&P1, &P2, HpMode::Public);
    assert!(start.contains(&"|switch|p1a: Garchomp|Garchomp, L50, M|100/100".to_string()));
    assert!(start.contains(&"|switch|p2b: Kingambit|Kingambit, L50, M|100/100".to_string()));
    let t1 = g.step(T1);
    let hp: Vec<&String> = t1.iter().filter(|l| l.starts_with("|-damage") || l.starts_with("|-heal")).collect();
    assert_eq!(
        hp,
        [
            "|-damage|p2b: Kingambit|94/100",
            "|-damage|p2a: Gholdengo|78/100",
            "|-damage|p1a: Garchomp|56/100",
            "|-heal|p2b: Kingambit|100/100|[from] item: Leftovers",
        ]
    );
}

/// The mixed mode writes one side's HP out of its maximum and the other's as a percent.
#[test]
fn mixed_mode_writes_own_exact_and_theirs_percent() {
    let (mut g, start) = Game::new(&P1, &P2, HpMode::Mixed(0));
    let (mut p, _) = Game::new(&P1, &P2, HpMode::Public);
    let (mut e, _) = Game::new(&P1, &P2, HpMode::Exact);
    assert!(start.contains(&"|switch|p2b: Kingambit|Kingambit, L50, M|100/100".to_string()));
    assert!(!start.contains(&"|switch|p1a: Garchomp|Garchomp, L50, M|100/100".to_string()));
    let (t1, pub1, ex1) = (g.step(T1), p.step(T1), e.step(T1));
    for (k, l) in t1.iter().enumerate() {
        let want = if l.contains("|p1") { &ex1[k] } else { &pub1[k] };
        assert_eq!(l, want);
    }
    assert!(t1.contains(&"|-damage|p2a: Gholdengo|78/100".to_string()));
}

/// Covet takes the target's item: the item leaves its holder silently before the user's "-item".
#[test]
fn covet_writes_the_silent_loss_of_the_stolen_item() {
    let p1: [Set; 4] = [("garchomp", "roughskin", "", &["covet"]), P1[1], P1[2], P1[3]];
    let (mut g, _) = Game::new(&p1, &P2, HpMode::Exact);
    let t1 = g.step([Some([mv(0, 2), mv(1, 1)]), Some([mv(0, 1), mv(1, 1)])]);
    let at = |s: &str| t1.iter().position(|x| x.starts_with(s));
    let lost = at("|-enditem|p2b: Kingambit|Leftovers|[silent]|[from] move: Covet").expect("silent loss");
    let got = at("|-item|p1a: Garchomp|Leftovers|[from] move: Covet").expect("item taken");
    assert!(lost < got, "{:?}", t1);
}

/// The screens a breaking move ends are part of the move: no step marker comes before their end.
#[test]
fn a_screen_broken_by_a_move_ends_inside_the_move() {
    let p1: [Set; 4] = [("garchomp", "roughskin", "", &["brickbreak", "protect"]), P1[1], P1[2], P1[3]];
    let p2: [Set; 4] = [("gholdengo", "goodasgold", "", &["reflect"]), P2[1], P2[2], P2[3]];
    let (mut g, _) = Game::new(&p1, &p2, HpMode::Exact);
    g.step([Some([mv(1, 0), mv(1, 1)]), Some([mv(0, 0), mv(1, 1)])]);
    let t2 = g.step([Some([mv(0, 2), mv(1, 1)]), Some([mv(0, 0), mv(1, 1)])]);
    let brick = t2.iter().position(|x| x.starts_with("|move|p1a: Garchomp|Brick Break")).expect("brick break");
    let end = t2.iter().position(|x| x.starts_with("|-sideend|p2")).expect("reflect ends");
    assert!(brick < end && !t2[brick..end].iter().any(|x| x == "|"), "{:?}", t2);
}
