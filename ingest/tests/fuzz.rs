//! No panic on any input: engine games on made-up teams are written as lines, then cut, shuffled, thinned,
//! doubled and relabelled at random, and read by the picks, the Follower (plain and mirrored) and the builder
//! at every decision. Every panic is caught and counted; there must be none.

use cg_engine::sim::data::*;
use cg_engine::sim::doubles::PosChoice;
use cg_engine::sim::log::Row;
use cg_engine::sim::outcome::Seeded;
use cg_engine::sim::state::{State, MAX_ACTIVE};
use cg_engine::sim::MonSpec;
use ingest::build::build;
use ingest::follow::Follower;
use ingest::label::legal;
use ingest::line::{parse, Line};
use ingest::picks;
use ingest::write::{HpMode, Writer};
use std::panic::{catch_unwind, AssertUnwindSafe};

/// A small seeded source.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }
}

fn spec(sp: &str, ab: &str, item: &str, moves: [&str; 4]) -> MonSpec {
    let mut m = [MoveId::NONE; 4];
    for (i, x) in moves.iter().enumerate() {
        m[i] = MoveId::from_id(x).unwrap_or_else(|| panic!("move {}", x));
    }
    MonSpec {
        species: SpeciesId::from_id(sp).unwrap_or_else(|| panic!("species {}", sp)),
        ability: AbilityId::from_id(ab).unwrap_or_else(|| panic!("ability {}", ab)),
        item: if item.is_empty() { ItemId::NONE } else { ItemId::from_id(item).unwrap_or_else(|| panic!("item {}", item)) },
        moves: m,
        nmoves: 4,
        nature: nature_from_id("serious").unwrap(),
        evs: [0; 6],
        gender: 1,
    }
}

fn teams() -> [Vec<MonSpec>; 2] {
    let a = vec![
        spec("garchomp", "roughskin", "lifeorb", ["earthquake", "dragonclaw", "rockslide", "protect"]),
        spec("gholdengo", "goodasgold", "sitrusberry", ["makeitrain", "shadowball", "nastyplot", "protect"]),
        spec("pelipper", "drizzle", "focussash", ["hurricane", "weatherball", "tailwind", "wideguard"]),
        spec("grimmsnarl", "prankster", "lightclay", ["reflect", "lightscreen", "spiritbreak", "partingshot"]),
        spec("charizard", "blaze", "charizarditey", ["heatwave", "weatherball", "solarbeam", "protect"]),
        spec("archaludon", "stamina", "leftovers", ["electroshot", "dragonpulse", "flashcannon", "protect"]),
    ];
    let b = vec![
        spec("arcaninehisui", "rockhead", "focussash", ["flareblitz", "protect", "extremespeed", "headsmash"]),
        spec("staraptor", "intimidate", "staraptite", ["closecombat", "protect", "bravebird", "tailwind"]),
        spec("primarina", "liquidvoice", "leftovers", ["hypervoice", "moonblast", "protect", "calmmind"]),
        spec("rillaboom", "grassysurge", "miracleseed", ["grassyglide", "fakeout", "woodhammer", "highhorsepower"]),
        spec("incineroar", "intimidate", "sitrusberry", ["fakeout", "partingshot", "flareblitz", "knockoff"]),
        spec("kingambit", "defiant", "leftovers", ["kowtowcleave", "suckerpunch", "protect", "swordsdance"]),
    ];
    [a, b]
}

/// An engine game with random legal choices, written as lines with HP as a percent.
fn game(seed: u64, picks: [[u8; 4]; 2]) -> Vec<String> {
    let t = teams();
    let tm = [t[0].as_slice(), t[1].as_slice()];
    let mut o = Seeded::new(seed);
    let mut rng = Lcg(seed ^ 0x2545_f491_4f6c_dd1d);
    let mut rows: Vec<Row> = Vec::new();
    let Ok(mut st) = State::start_doubles(tm, picks, &mut o, Some(&mut rows)) else { return vec![] };
    let mut w = Writer::new(tm, picks, HpMode::Public);
    let mut out: Vec<String> = w.start(&st, &rows).iter().map(|l| l.to_string()).collect();
    for _ in 0..60 {
        if st.ended {
            break;
        }
        let opts = st.doubles_options();
        let mut chosen: [Option<[PosChoice; MAX_ACTIVE]>; 2] = [None; 2];
        let mut any = false;
        for side in 0..2 {
            if !matches!(opts[side].kind, cg_engine::sim::options::Kind::Turn | cg_engine::sim::options::Kind::Replace) {
                continue;
            }
            let mut cs = [PosChoice::Pass; MAX_ACTIVE];
            for (pos, c) in cs.iter_mut().enumerate() {
                let l = legal(&opts[side].pos[pos]);
                if !l.is_empty() {
                    *c = l[rng.below(l.len())];
                }
            }
            chosen[side] = Some(cs);
            any = true;
        }
        if !any {
            break;
        }
        rows.clear();
        if st.step_doubles(chosen, &mut o, Some(&mut rows)).is_err() {
            break;
        }
        out.extend(w.step(&chosen, &rows, &st).iter().map(|l| l.to_string()));
    }
    out
}

/// A line's position letters and numbers changed at random.
fn garble(t: &str, rng: &mut Lcg) -> String {
    let mut b: Vec<u8> = t.as_bytes().to_vec();
    for _ in 0..1 + rng.below(3) {
        if b.is_empty() {
            break;
        }
        let i = rng.below(b.len());
        b[i] = match b[i] {
            b'a' => b'b',
            b'b' => b'a',
            b'1' => b'2',
            b'2' => b'1',
            b'0'..=b'9' => b'0' + rng.below(10) as u8,
            b'|' => b'|',
            c if c.is_ascii_alphabetic() => b'a' + rng.below(26) as u8,
            c => c,
        };
    }
    String::from_utf8(b).unwrap_or_default()
}

/// One input read through every public path; a panic is caught and returned.
fn read_all(text: &[String], given: [[u8; 4]; 2], mirror: [bool; 2]) -> Result<(), String> {
    let t = teams();
    let lines: Vec<Line> = text.iter().filter_map(|x| parse(x).ok()).collect();
    catch_unwind(AssertUnwindSafe(|| {
        let _ = picks::rosters(&lines);
        let _ = picks::refusal(&lines);
        let inferred = picks::infer(&lines);
        let _ = picks::with_true(&lines, &given);
        let mut tries: Vec<([[u8; 4]; 2], [bool; 2])> = vec![(given, mirror), ([[0, 0, 9, 1], [5, 4, 3, 2]], [true, true])];
        if let Ok(p) = inferred {
            tries.push(([p[0].order, p[1].order], [p[0].mirror, p[1].mirror]));
        }
        for (order, m) in tries {
            let mut f = Follower::new_mirrored(order, m);
            for l in &lines {
                if f.feed(l).is_err() {
                    break;
                }
            }
            let _ = f.finish();
            for s in f.take_steps() {
                if let (Some(d), Some(r)) = (&s.decision, &s.record) {
                    if let Ok(b) = build(r, [&t[0], &t[1]], &order, d, &NO_OVERRIDES) {
                        let _ = b.state.doubles_options();
                    }
                }
            }
        }
    }))
    .map_err(|e| e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default())
}

#[test]
fn no_input_makes_the_reader_or_the_builder_panic() {
    let mut rng = Lcg(7);
    let mut panics: Vec<String> = Vec::new();
    let mut inputs = 0usize;
    for g in 0..8u64 {
        let mut p = [[0u8; 4]; 2];
        for side in p.iter_mut() {
            let mut r: [u8; 6] = [0, 1, 2, 3, 4, 5];
            for k in 0..4 {
                let j = k + rng.below(6 - k);
                r.swap(k, j);
            }
            side.copy_from_slice(&r[..4]);
        }
        let base = game(1000 + g, p);
        assert!(base.len() > 20, "the game wrote {} lines", base.len());
        let mirror = [p[0][0] > p[0][1], p[1][0] > p[1][1]];
        let mut cases: Vec<Vec<String>> = vec![base.clone()];
        for _ in 0..12 {
            // cut
            cases.push(base[..rng.below(base.len())].to_vec());
            // shuffled at a few places
            let mut s = base.clone();
            for _ in 0..1 + rng.below(6) {
                let (i, j) = (rng.below(s.len()), rng.below(s.len()));
                s.swap(i, j);
            }
            cases.push(s);
            // lines left out and lines doubled
            let mut s: Vec<String> = Vec::new();
            for x in &base {
                match rng.below(20) {
                    0 => {}
                    1 => {
                        s.push(x.clone());
                        s.push(x.clone());
                    }
                    _ => s.push(x.clone()),
                }
            }
            cases.push(s);
            // characters changed
            let mut s = base.clone();
            for _ in 0..1 + rng.below(8) {
                let i = rng.below(s.len());
                s[i] = garble(&s[i], &mut rng);
            }
            cases.push(s);
            // the tail of another place
            let k = rng.below(base.len());
            let mut s = base[k..].to_vec();
            s.extend(base[..k].iter().cloned());
            cases.push(s);
        }
        // a panic is counted here, not printed
        let hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        for c in &cases {
            inputs += 1;
            if let Err(e) = read_all(c, p, mirror) {
                panics.push(e);
            }
        }
        std::panic::set_hook(hook);
    }
    panics.sort();
    panics.dedup();
    assert!(inputs > 400);
    assert!(panics.is_empty(), "{} kinds of panic over {} inputs: {:#?}", panics.len(), inputs, &panics[..panics.len().min(10)]);
}
