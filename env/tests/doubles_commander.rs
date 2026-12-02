//! Commander on `DSlot` and `DoublesEnv`: the commanding Tatsugiri's position is never asked (the environment
//! passes for it), Dondozo is offered no switch, the observation's `commanding` and `commanded` volatile
//! columns show both sides of it to both seats, a move aimed at the commanding Tatsugiri is scored on Dondozo;
//! and games of the built-in players with Dondozo and Tatsugiri teams end without engine problems.

use cg_engine::sim::data::conds;
use cg_engine::sim::doubles::PosKind;
use env::doubles::layout::{move_action, N_TURN, PASS, SWITCH0};
use env::doubles::{DConfig, DCounters, DCtx, DKind, DSlot, DoublesEnv};
use env::teams::TeamPool;
use obs::doubles::layout::{ACTION, A_DMG, R_VOLS, VOL_NAMES};
use obs::doubles::{observe_doubles, DObs};
use std::sync::Arc;

/// A team of six from (species, ability, moves); the same filler fills the rest.
fn team(sets: &[(&str, &str, &[&str])]) -> String {
    let mut v: Vec<String> = sets
        .iter()
        .map(|(sp, ab, mv)| {
            let moves: Vec<String> = mv.iter().map(|m| format!("{:?}", m)).collect();
            format!(r#"{{"species":"{}","ability":"{}","moves":[{}],"nature":"Serious","gender":"M"}}"#, sp, ab, moves.join(","))
        })
        .collect();
    let fill = ["Toxapex", "Hippowdon", "Snorlax", "Clefable", "Corviknight", "Audino"];
    for sp in fill.iter().take(6 - v.len()) {
        v.push(format!(r#"{{"species":"{}","ability":"Pressure","moves":["Iron Defense"],"nature":"Serious","gender":"F"}}"#, sp));
    }
    format!("[{}]", v.join(","))
}

struct Game {
    slot: DSlot,
    pool: TeamPool,
    cfg: DConfig,
    c: DCounters,
}

impl Game {
    /// Both seats lead their first two and bring the next two.
    fn new(a: &str, b: &str, seed: u64) -> Game {
        let pool = TeamPool::read(&format!("[{},{}]", a, b)).expect("teams");
        assert!(pool.errors.is_empty(), "{:?}", pool.errors);
        let mut slot = DSlot::with_teams(0, [pool.teams[0], pool.teams[1]], [0, 1], seed);
        slot.keep_end = true;
        let mut g = Game { slot, pool, cfg: DConfig { games: 1, seed, max_steps: 200, stop_on_unimplemented: true }, c: DCounters::default() };
        g.act(0);
        g.act(0);
        g
    }

    fn act(&mut self, a: u16) -> bool {
        assert!(self.slot.mask[a as usize], "action {} outside the mask at {:?}", a, self.slot.pending);
        let mut cx = DCtx { cfg: &self.cfg, pool: &self.pool, c: &mut self.c };
        self.slot.act(&mut cx, a).is_some()
    }

    fn obs(&self) -> DObs {
        let s = &self.slot;
        let mut o = DObs::default();
        observe_doubles(&s.views[s.pending.seat as usize], &s.decision_view(), s.first_choice(), &mut o);
        o
    }
}

fn vol(name: &str) -> usize {
    R_VOLS + VOL_NAMES.iter().position(|v| *v == name).unwrap()
}

#[test]
fn the_commanding_position_is_passed_and_shown() {
    let mine = team(&[("Snorlax", "Thick Fat", &["Body Slam", "Iron Defense"]), ("Clefable", "Magic Guard", &["Iron Defense"])]);
    let theirs = team(&[("Tatsugiri", "Commander", &["Draco Meteor", "Protect"]), ("Dondozo", "Unaware", &["Order Up", "Protect"])]);
    let mut g = Game::new(&mine, &theirs, 3);
    let s = &g.slot.state;
    assert!(s.sides[1].pos[0].has_vol(conds::COMMANDING) && s.sides[1].pos[1].has_vol(conds::COMMANDED));
    for turn in 0..3 {
        // seat 0: both positions; Snorlax's Body Slam at the commanding Tatsugiri (+1) scores on Dondozo
        assert_eq!((g.slot.pending.seat, g.slot.pending.kind, g.slot.pending.pos), (0, DKind::Turn, 0));
        let o = g.obs();
        assert_eq!(o.rows[6][vol("commanding")], 1.0, "their Tatsugiri is commanding");
        assert_eq!(o.rows[7][vol("commanded")], 1.0, "their Dondozo is commanded");
        assert_eq!(o.rows[6][vol("commanded")] + o.rows[7][vol("commanding")], 0.0);
        let a = move_action(0, 1, false) as usize;
        assert!(g.slot.mask[a]);
        let f = &o.actions[a][..ACTION];
        assert_eq!(f[A_DMG], 0.0, "nothing on Tatsugiri");
        assert!(f[A_DMG + 1] > 0.0, "the hit goes to Dondozo");
        g.act(a as u16);
        let l = (0..N_TURN as u16).find(|&x| g.slot.mask[x as usize]).unwrap();
        g.act(l);
        // seat 1: only Dondozo is asked, with no switch
        assert_eq!((g.slot.pending.seat, g.slot.pending.pos), (1, 1), "turn {}: the commanding position is passed", turn);
        assert_eq!(g.slot.opts[1].pos[0].kind, PosKind::Pass);
        assert!((0..4).all(|k| !g.slot.mask[(SWITCH0 + k) as usize]) && !g.slot.mask[PASS as usize]);
        let o = g.obs();
        assert_eq!(o.rows[0][vol("commanding")], 1.0);
        assert_eq!(o.rows[1][vol("commanded")], 1.0);
        let done = g.act(move_action(0, 1, false));
        assert!(!done);
        let t = &g.slot.state.sides[1].mons[0];
        assert_eq!(t.hp, t.maxhp);
    }
    assert_eq!(g.c.engine_errors + g.c.panics + g.c.unimplemented, 0);
}

/// Four teams with Dondozo and each Tatsugiri form (plus a second Dondozo or Tatsugiri in the back).
fn pool() -> Arc<TeamPool> {
    let mon = |sp: &str, item: &str, ab: &str, mv: &[&str]| {
        let moves: Vec<String> = mv.iter().map(|m| format!("{:?}", m)).collect();
        format!(
            r#"{{"species":"{}","item":"{}","ability":"{}","moves":[{}],"nature":"Adamant","evs":{{"hp":32,"atk":32,"def":0,"spa":0,"spd":0,"spe":2}},"level":50,"gender":"M"}}"#,
            sp, item, ab, moves.join(",")
        )
    };
    let tatsu = |form: &str, item: &str| mon(form, item, "Commander", &["Draco Meteor", "Muddy Water", "Icy Wind", "Protect"]);
    let dozo = |item: &str| mon("Dondozo", item, "Unaware", &["Order Up", "Wave Crash", "Earthquake", "Protect"]);
    let others = [
        mon("Incineroar", "Sitrus Berry", "Intimidate", &["Fake Out", "Flare Blitz", "Parting Shot", "Knock Off"]),
        mon("Garchomp", "Focus Sash", "Rough Skin", &["Earthquake", "Dragon Claw", "Rock Slide", "Protect"]),
        mon("Whimsicott", "Focus Sash", "Prankster", &["Tailwind", "Moonblast", "Encore", "Protect"]),
        mon("Kingambit", "Leftovers", "Defiant", &["Kowtow Cleave", "Iron Head", "Sucker Punch", "Swords Dance"]),
        mon("Pelipper", "Leftovers", "Drizzle", &["Hurricane", "Weather Ball", "Tailwind", "Protect"]),
        mon("Talonflame", "Choice Scarf", "Gale Wings", &["Brave Bird", "Flare Blitz", "Will-O-Wisp", "Tailwind"]),
    ];
    let teams = [
        vec![tatsu("Tatsugiri", "Choice Scarf"), dozo("Leftovers"), others[0].clone(), others[1].clone(), others[2].clone(), others[3].clone()],
        vec![dozo("Sitrus Berry"), tatsu("Tatsugiri-Droopy", "Focus Sash"), others[4].clone(), dozo("Leftovers"), others[1].clone(), others[5].clone()],
        vec![tatsu("Tatsugiri-Stretchy", "Leftovers"), others[2].clone(), dozo("Leftovers"), tatsu("Tatsugiri", "Focus Sash"), others[0].clone(), others[3].clone()],
        vec![others[5].clone(), dozo("Leftovers"), tatsu("Tatsugiri-Droopy", "Sitrus Berry"), others[4].clone(), others[3].clone(), others[1].clone()],
    ];
    let text = format!("[{}]", teams.iter().map(|t| format!("[{}]", t.join(","))).collect::<Vec<_>>().join(","));
    let p = TeamPool::read(&text).expect("teams");
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    Arc::new(p)
}

#[test]
fn built_in_players_play_commander_teams_without_problems() {
    for (k, names) in [["random", "random"], ["tower", "max_damage"], ["max_damage", "tower"], ["tower", "tower"]].iter().enumerate() {
        let mut env = DoublesEnv::new(pool(), DConfig { games: 48, seed: 11 + k as u64, max_steps: 300, stop_on_unimplemented: true });
        env.set_threads(4);
        let mut out = vec![0u16; env.len()];
        let (mut inside, mut asked_inside) = (0u64, 0u64);
        for _ in 0..1500 {
            env.players_actions(names, |_, seat| seat as usize, 7, &mut out).unwrap();
            for g in 0..env.len() {
                let s = env.slot(g);
                let p = s.pending;
                if p.kind == DKind::Preview {
                    continue;
                }
                for side in 0..2 {
                    for pos in 0..2 {
                        if s.state.sides[side].pos[pos].has_vol(conds::COMMANDING) {
                            inside += 1;
                            if p.kind == DKind::Turn && p.seat as usize == side && p.pos as usize == pos {
                                asked_inside += 1;
                            }
                        }
                    }
                }
            }
            env.act(&out).unwrap();
        }
        let c = &env.counters;
        eprintln!("{:?}: games {} truncated {} capped {}, commanding seen {}", names, c.games, c.truncated, c.capped, inside);
        assert!(c.problems.counts.is_empty(), "{:?}: {:?} {:?}", names, c.problems.counts, c.problems.examples);
        assert_eq!(c.panics + c.engine_errors + c.unimplemented, 0);
        assert!(c.games > 100, "{:?}: {} games", names, c.games);
        assert!(inside > 1000, "Commander was in play");
        assert_eq!(asked_inside, 0, "a commanding position was asked");
    }
}
