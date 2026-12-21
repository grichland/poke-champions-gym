//! The style pilots and the `sets=` / `oracle=` options: names and options, legality with every check on
//! across pools and both replace orders, the same choices for any thread count, the truth read only with
//! `oracle=1`, and the core rules on constructed Battles.

#[path = "../../players/tests/common/mod.rs"]
mod pc;

use battle::*;
use cg_engine::sim::data::*;
use env::builtin::{by_name, choose, slot_truth};
use env::sets::{from_pool, from_truth, split_options, Usage, View};
use env::style::{books, look, Config, StylePilot};
use env::teams::{mix, TeamPool};
use env::{BatchEnv, EnvConfig, RequestKind, TeamMode};
use pc::*;
use players::view::{vf, Fighter};
use players::{OppTruth, Player, Rng};
use std::sync::Arc;

const PILOTS: [&str; 7] = ["pilot_stall", "pilot_pivot", "pilot_sweeper", "pilot_substitute", "pilot_status", "pilot_screens", "pilot_trickroom"];

fn repo(path: &str) -> String {
    format!("{}/../{}", env!("CARGO_MANIFEST_DIR"), path)
}
fn pool(path: &str) -> TeamPool {
    TeamPool::open(&repo(path)).expect("pool")
}

#[test]
fn names_and_options() {
    for n in PILOTS {
        assert!(env::builtin::NAMES.contains(&n));
        assert_eq!(by_name(n).unwrap().name(), n);
        let c = Config::parse(n).unwrap().1;
        assert_eq!(c, Config::default());
        assert!(c.pool_sets && !c.oracle && c.endgame == 2 && c.p_style == 0.9);
    }
    let (_, c) = Config::parse("pilot_stall@p_style=1.0,endgame=0,samples=2,seed=7,sets=fixed,oracle=1").unwrap();
    assert_eq!(c, Config { p_style: 1.0, endgame: 0, samples: 2, seed: 7, pool_sets: false, oracle: true });
    for bad in [
        "pilot_stall@p_style=2",
        "pilot_stall@endgame=3",
        "pilot_stall@samples=0",
        "pilot_stall@sets=foo",
        "pilot_stall@oracle=2",
        "pilot_stall@core=0",
        "pilot_stall@seed",
        "pilot_stalls",
        "tower@bogus=1",
        "tower@sets=maybe",
        "lookahead@oracle=yes",
        "lookahead@depth=7,sets=pool",
        "lookahead@worlds=3,sets=pool",
    ] {
        assert!(by_name(bad).is_none(), "{}", bad);
    }
    for good in ["tower@sets=pool", "tower@oracle=1", "pilot_hazard@sets=pool", "lookahead@depth=2,sets=pool", "lookahead@depth=2,oracle=1,samples=2", "max_damage@sets=fixed,oracle=0"] {
        assert!(by_name(good).is_some(), "{}", good);
    }
    assert_eq!(by_name("tower@sets=pool").unwrap().name(), "tower");
    assert_eq!(split_options("lookahead@depth=2,sets=pool,oracle=1"), Some(("lookahead@depth=2".into(), Some(true), Some(true))));
    assert_eq!(split_options("tower"), Some(("tower".into(), None, None)));
    assert!(!by_name("tower").unwrap().wants_truth() && by_name("tower@oracle=1").unwrap().wants_truth());
    assert!(by_name("pilot_pivot@oracle=1").unwrap().wants_truth() && !by_name("pilot_pivot").unwrap().wants_truth());
}

/// Plays `games` games of `a` against `b` (alternating seats) with every check on; returns the actions
/// taken (for comparisons) and asserts every choice legal and every counter zero.
fn play(a: &str, b: &str, pool: Arc<TeamPool>, games: u64, seed: u64, rbr: bool) -> Vec<u16> {
    let cfg = EnvConfig { games: 1, seed, team_mode: TeamMode::AsGiven, checks: true, keep_records: true, replace_before_rows: rbr, ..EnvConfig::default() };
    let mut env = BatchEnv::new(pool.clone(), cfg);
    let mut ps = [by_name(a).unwrap(), by_name(b).unwrap()];
    for p in ps.iter_mut() {
        p.use_pool(&pool.teams);
    }
    let mut rng = [Rng::new(mix(seed, 1)), Rng::new(mix(seed, 2))];
    let mut lg = Vec::new();
    let mut out = Vec::new();
    while env.games_done < games {
        let p = env.pending(0);
        let seat = p.seat as usize;
        let who = (seat + env.games_done as usize) % 2;
        let bt = *env.battle(0, seat);
        let act = match p.kind {
            RequestKind::Preview => env::batch::preview_action(ps[who].teampreview(&bt, &mut rng[who])).unwrap(),
            k => {
                let rk = if k == RequestKind::Replace { ReqKind::Replace } else { ReqKind::Turn };
                let truth = slot_truth(env.slot(0), seat);
                let a = choose(ps[who].as_mut(), &bt, truth, rk, &mut rng[who]) as u16;
                env.legal_actions(0, &mut lg);
                assert!(lg.contains(&a), "{} chose {} outside {:?}", if who == 0 { a } else { 0 }, a, lg);
                assert!(legal(&bt, rk).mask[a as usize]);
                a
            }
        };
        out.push(act);
        env.act(&[act]).expect("act");
    }
    let c = &env.counters;
    assert_eq!(c.errors, 0);
    assert_eq!(c.anomalies.unexplained(), 0, "{:?}", c.anomalies.counts);
    assert_eq!(c.agree.unexplained(), 0, "{:?}", c.agree.counts);
    assert_eq!(c.prior0.unexplained(), 0);
    assert_eq!(c.truth.unexplained(), 0);
    assert_eq!(c.hidden.unexplained(), 0);
    assert_eq!(c.rebuild_equal, c.rebuilt);
    out
}

#[test]
fn legal_with_every_check_across_pools_and_replace_orders() {
    let pools = ["tools/rig/data/teams.json", "bench/data/pools/pilot_stall.json", "bench/data/pools/pilot_sweeper.json", "bench/data/pools/pilot_screens.json", "bench/data/pools/pilot_trickroom.json", "bench/data/pools/traps.json"];
    for (k, path) in pools.iter().enumerate() {
        let p = Arc::new(pool(path));
        for (i, n) in PILOTS.iter().enumerate() {
            for rbr in [true, false] {
                let opp = ["tower", "max_damage", "lookahead@depth=1,worlds=1"][(i + k) % 3];
                play(n, opp, p.clone(), 12, 100 + (k * 10 + i) as u64, rbr);
            }
        }
        for n in ["pilot_stall@oracle=1,endgame=0", "pilot_pivot@sets=fixed", "tower@sets=pool", "lookahead@depth=1,oracle=1", "pilot_hazard@sets=pool,oracle=1", "disciplined@sets=pool", "endgame@oracle=1"] {
            for rbr in [true, false] {
                play(n, "tower", p.clone(), 8, 900 + k as u64, rbr);
            }
        }
    }
}

#[test]
fn plain_names_unchanged_by_the_wrapper() {
    // `sets=fixed,oracle=0` wraps nothing: the same games as the plain name
    let p = Arc::new(pool("tools/rig/data/teams.json"));
    // (lookahead with its worlds given: `sets=` alone would select one world)
    for n in ["tower", "pilot_hazard", "lookahead@depth=1,worlds=1"] {
        let a = play(n, "max_damage", p.clone(), 10, 41, true);
        let b = play(&format!("{}{}sets=fixed,oracle=0", n, if n.contains('@') { "," } else { "@" }), "max_damage", p.clone(), 10, 41, true);
        assert_eq!(a, b, "{}", n);
    }
    // a fixed-sets pilot reads its Battle only
    let a = play("pilot_status@sets=fixed", "tower", p.clone(), 10, 43, true);
    let b = play("pilot_status@sets=fixed", "tower", p, 10, 43, true);
    assert_eq!(a, b);
}

/// Each game's built-in action as `builtin_actions` computes it, on the worker pool.
fn batch_actions(env: &BatchEnv, name: &str, seed: u64) -> Vec<i32> {
    let mut out = vec![0i32; env.len()];
    let teams = &env.pool().teams;
    env.map_games(&mut out, || {
        let mut p = by_name(name).unwrap();
        p.use_pool(teams);
        p
    }, |p, g, s| {
        let seat = s.pending.seat as usize;
        let b = &s.seats.builders[seat].battle;
        let mut rng = Rng::new(mix(mix(seed, g as u64), s.decision));
        match s.pending.kind {
            RequestKind::Preview => env::batch::preview_action(p.teampreview(b, &mut rng)).map_or(-2, |a| a as i32),
            k => {
                let rk = if k == RequestKind::Replace { ReqKind::Replace } else { ReqKind::Turn };
                choose(p.as_mut(), b, slot_truth(s, seat), rk, &mut rng) as i32
            }
        }
    });
    out
}

#[test]
fn same_choices_for_any_thread_count() {
    let p = Arc::new(pool("tools/rig/data/teams.json"));
    for name in ["pilot_stall", "pilot_screens@oracle=1", "lookahead@sets=pool"] {
        let mut seqs = Vec::new();
        for threads in [1usize, 4] {
            let cfg = EnvConfig { games: 48, seed: 77, ..EnvConfig::default() };
            let mut env = BatchEnv::new(p.clone(), cfg);
            env.set_threads(threads);
            let mut all = Vec::new();
            for _ in 0..30 {
                let acts = batch_actions(&env, name, 5);
                let mut lg = Vec::new();
                let step: Vec<u16> = (0..env.len())
                    .map(|g| {
                        env.legal_actions(g, &mut lg);
                        let a = acts[g] as u16;
                        if env.pending(g).kind == RequestKind::Preview || lg.contains(&a) {
                            a
                        } else {
                            lg[0]
                        }
                    })
                    .collect();
                all.push(acts);
                env.act(&step).unwrap();
            }
            seqs.push(all);
        }
        assert_eq!(seqs[0], seqs[1], "{}", name);
    }
}

/// A pilot's choices on recorded Battles, with no truth, with the real truth and with another truth.
fn choices_with(name: &str) -> (Vec<usize>, Vec<usize>, Vec<usize>) {
    let p = Arc::new(pool("tools/rig/data/teams.json"));
    let cfg = EnvConfig { games: 1, seed: 3, ..EnvConfig::default() };
    let mut env = BatchEnv::new(p.clone(), cfg);
    let mut drive = by_name("tower").unwrap();
    let mut rng = Rng::new(9);
    let other = p.teams[17];
    let (mut a, mut b, mut c) = (Vec::new(), Vec::new(), Vec::new());
    let mut lg = Vec::new();
    while env.games_done < 30 {
        let pd = env.pending(0);
        let seat = pd.seat as usize;
        let bt = *env.battle(0, seat);
        let act = match pd.kind {
            RequestKind::Preview => env::batch::preview_action(drive.teampreview(&bt, &mut rng)).unwrap(),
            k => {
                let rk = if k == RequestKind::Replace { ReqKind::Replace } else { ReqKind::Turn };
                if let Some(t) = slot_truth(env.slot(0), seat) {
                    let fake = OppTruth { sets: other, brought: t.brought };
                    let mut x = by_name(name).unwrap();
                    a.push(x.choose_move(&bt, rk, &mut Rng::new(1)));
                    b.push(x.choose_move_truth(&bt, &t, rk, &mut Rng::new(1)));
                    c.push(x.choose_move_truth(&bt, &fake, rk, &mut Rng::new(1)));
                }
                env.legal_actions(0, &mut lg);
                let x = drive.choose_move(&bt, rk, &mut rng) as u16;
                if lg.contains(&x) {
                    x
                } else {
                    lg[0]
                }
            }
        };
        env.act(&[act]).unwrap();
    }
    (a, b, c)
}

#[test]
fn hidden_information_only_with_oracle() {
    // without the oracle the truth is never read: the same choices whatever it is
    for n in ["pilot_stall", "pilot_sweeper@sets=fixed", "tower", "lookahead@sets=pool"] {
        let (a, b, c) = choices_with(n);
        assert!(a.len() > 100);
        assert_eq!(a, b, "{}", n);
        assert_eq!(a, c, "{}", n);
    }
    // with it, the truth changes choices
    for n in ["pilot_status@oracle=1,endgame=0", "lookahead@oracle=1"] {
        let (a, b, c) = choices_with(n);
        assert_ne!(b, c, "{}", n);
        assert_ne!(a, b, "{}", n);
    }
}

#[test]
fn usage_table_counts_the_pool() {
    let p = pool("tools/rig/data/teams.json");
    let u = Usage::of(&p.teams);
    let sp = SpeciesId::from_id("garchomp").unwrap();
    let g = u.get(sp).expect("garchomp in the pool");
    let n = p.teams.iter().flat_map(|t| t.iter()).filter(|s| s.species == sp).count() as u32;
    assert_eq!(g.sets, n);
    // the first move is the most common one
    let count = |m: MoveId| p.teams.iter().flat_map(|t| t.iter()).filter(|s| s.species == sp && s.moves[..s.nmoves as usize].contains(&m)).count();
    assert!(g.moves.windows(2).all(|w| count(w[0]) >= count(w[1])));
    assert!(u.get(SpeciesId::from_id("ditto").unwrap()).map_or(true, |x| x.sets > 0));
}

// ---------- constructed Battles ----------

fn vs(team: Vec<SetMsg>, opp: &str) -> T {
    let mut pv = vec![opp];
    for p in PREVIEW {
        if p != opp && pv.len() < 6 {
            pv.push(p);
        }
    }
    T::new(fill(team), &pv)
}

/// A pilot with fixed sets and no endgame search, so a constructed Battle is read as it is.
fn pilot(kind: &str) -> StylePilot {
    StylePilot::by_name(&format!("{}@sets=fixed,endgame=0,p_style=1", kind)).unwrap()
}

fn rule_of(t: &T, kind: &str) -> (usize, &'static str) {
    let mut p = pilot(kind);
    p.audit = Some(Vec::new());
    let a = p.choose_move(t.bt(), ReqKind::Turn, &mut Rng::new(1));
    (a, p.audit.unwrap()[0].rule)
}

#[test]
fn c1_takes_a_free_ko() {
    // Earthquake does nothing to Corviknight; Dragon Claw finishes it
    let mut t = vs(vec![set("garchomp", None, "roughskin", &["earthquake", "dragonclaw", "swordsdance", "protect"])], "corviknight");
    t.e(&hp_opp("corviknight", 100.0, 5.0));
    t.turn(2);
    let (a, r) = rule_of(&t, "pilot_stall");
    assert_eq!(r, "c1 free ko");
    assert_eq!(t.bt().mon(t.own()).moves[a % 4].unwrap().id(), "dragonclaw");
}

#[test]
fn c2_switches_out_of_a_ko() {
    // a slow Pokémon at 60% facing a faster Garchomp's Earthquake switches to the Flying-type
    let team = vec![
        set("aggron", None, "sturdy", &["headsmash", "ironhead", "earthquake", "protect"]),
        set("corviknight", None, "pressure", &["bravebird", "roost", "uturn", "bodypress"]),
        set("snorlax", None, "thickfat", &["bodyslam", "crunch", "protect", "rest"]),
    ];
    let mut t = vs(team, "garchomp");
    t.e(&mv("opp", "garchomp", "earthquake"));
    t.e(&hp_own("aggron", 100, 60));
    t.turn(2);
    let k = {
        let b = t.bt();
        let l = t.legal();
        let mut est = players::Estimator::new(b);
        look::Look::new(b, &l, &players::Options::default(), &mut est, t.own(), t.opp())
    };
    assert!(k.ko_first(), "t_ko {} first {}", k.t_ko, k.first);
    let (a, r) = rule_of(&t, "pilot_pivot");
    assert_eq!(r, "c2 switch");
    assert_eq!(t.bt().picks[a - 8], Some(1));
}

#[test]
fn c3_drops_moves_that_do_nothing() {
    let dead = |t: &T| -> Vec<(&'static str, Option<&'static str>)> {
        let b = t.bt();
        let l = t.legal();
        let mut est = players::Estimator::new(b);
        let k = look::Look::new(b, &l, &players::Options::default(), &mut est, t.own(), t.opp());
        k.opts.iter().map(|o| (o.mv.data().id, o.dead)).collect()
    };
    let is_dead = |v: &[(&'static str, Option<&'static str>)], id: &str| v.iter().find(|x| x.0 == id).map(|x| x.1.is_some()).unwrap();
    // Toxic into Steel, Thunder Wave into Ground, Earthquake into Flying
    let t = vs(vec![set("clefable", None, "magicguard", &["toxic", "thunderwave", "moonblast", "softboiled"])], "corviknight");
    let v = dead(&t);
    assert!(is_dead(&v, "toxic"));
    assert!(!is_dead(&v, "moonblast"));
    assert!(is_dead(&v, "softboiled"), "recovery at full HP");
    let t = vs(vec![set("clefable", None, "magicguard", &["toxic", "thunderwave", "moonblast", "softboiled"])], "garchomp");
    assert!(is_dead(&dead(&t), "thunderwave"));
    let t = vs(vec![set("garchomp", None, "roughskin", &["earthquake", "dragonclaw", "stealthrock", "sandstorm"])], "corviknight");
    assert!(is_dead(&dead(&t), "earthquake"));
    // Substitute already up; Protect after Protect; weather already up; setup at +6; statused target
    let mut t = vs(vec![set("gengar", None, "cursedbody", &["substitute", "protect", "shadowball", "willowisp"])], "garchomp");
    t.e(&vol("own", "gengar", "substitute"));
    t.e(&status("opp", "garchomp", "brn"));
    let v = dead(&t);
    assert!(is_dead(&v, "substitute") && is_dead(&v, "willowisp") && !is_dead(&v, "shadowball"));
    let mut t = vs(vec![set("garchomp", None, "roughskin", &["earthquake", "dragonclaw", "swordsdance", "sandstorm"])], "gengar");
    t.e(&weather("sandstorm"));
    t.e(&boost("own", "garchomp", "atk", 6));
    let v = dead(&t);
    assert!(is_dead(&v, "sandstorm") && is_dead(&v, "swordsdance"));
}

#[test]
fn c4_never_protects_twice_in_a_row() {
    let mut t = vs(vec![set("toxapex", Some("leftovers"), "regenerator", &["protect", "toxic", "recover", "scald"])], "garchomp");
    t.e(&status("opp", "garchomp", "tox"));
    t.e(&mv("own", "toxapex", "protect"));
    t.e(&mv("opp", "garchomp", "earthquake"));
    t.turn(2);
    assert_eq!(t.bt().track.sides[0].stall_streak, 1);
    for kind in PILOTS {
        let mut p = pilot(kind);
        for s in 0..200 {
            let a = p.choose_move(t.bt(), ReqKind::Turn, &mut Rng::new(s));
            assert!(a >= 8 || t.bt().mon(t.own()).moves[a % 4].unwrap().id() != "protect", "{} seed {}", kind, s);
        }
    }
    // without a reason to Protect (C4), Protect is not chosen either
    let t = vs(vec![set("toxapex", None, "regenerator", &["protect", "toxic", "recover", "scald"])], "garchomp");
    for kind in PILOTS {
        let mut p = pilot(kind);
        for s in 0..100 {
            let a = p.choose_move(t.bt(), ReqKind::Turn, &mut Rng::new(s));
            assert!(a >= 8 || t.bt().mon(t.own()).moves[a % 4].unwrap().id() != "protect", "{} seed {}", kind, s);
        }
    }
    let _ = books::SETUP;
}

#[test]
fn pool_view_fills_unrevealed_sets_and_keeps_revealed_ones() {
    let p = pool("tools/rig/data/teams.json");
    let u = Usage::of(&p.teams);
    let mut t = vs(vec![set("clefable", None, "magicguard", &["toxic", "thunderwave", "moonblast", "softboiled"])], "garchomp");
    t.e(&mv("opp", "garchomp", "fireblast"));
    let v = from_pool(t.bt(), &u);
    let m = v.b.mon(t.opp());
    assert_eq!(m.moves[0].unwrap().id(), "fireblast");
    assert_eq!(m.moves.iter().flatten().count(), 4);
    assert!(v.stats[0].is_some() || m.item == ItemState::Unknown);
    // the real Battle is unchanged
    assert_eq!(t.bt().mon(t.opp()).moves.iter().flatten().count(), 1);
    // a revealed ability other than the common one drops the build
    let common = u.get(SpeciesId::from_id("garchomp").unwrap()).unwrap().build.unwrap().ability;
    let other = if common.id() == "roughskin" { "sandveil" } else { "roughskin" };
    t.e(&ability("opp", "garchomp", other));
    let v = from_pool(t.bt(), &u);
    assert!(v.build[0].is_none());
    assert_eq!(v.b.mon(t.opp()).ability.unwrap().id(), other);
}

/// A usage or truth fill of an itemless Unburden user writes "no item now" for an item the Battle never
/// showed: read through the View it is no lost item (speed not doubled); a loss the Battle shows still is.
#[test]
fn filled_no_item_is_not_an_unburden_loss() {
    let t0 = vs(vec![set("garchomp", None, "roughskin", &["earthquake", "dragonclaw", "swordsdance", "protect"])], "hawlucha");
    let mut sets = [cg_engine::sim::MonSpec::default(); 6];
    for (i, sp) in t0.bt().sides[1].team.iter().map(|m| m.preview.unwrap()).enumerate() {
        sets[i].species = sp;
        sets[i].ability = sp.data().abilities[0];
        sets[i].moves[0] = MoveId::from_id("protect").unwrap();
        sets[i].nmoves = 1;
    }
    sets[0].ability = AbilityId::from_id("unburden").unwrap();
    sets[0].moves = ["acrobatics", "closecombat", "swordsdance", "protect"].map(|x| MoveId::from_id(x).unwrap());
    sets[0].nmoves = 4;
    let u = Usage::of(&[sets]);
    let truth = OppTruth { sets, brought: [true, true, true, false, false, false] };
    let bits = vf::UNBURDEN | vf::UNBURDEN_MAYBE;
    let read = |v: &View, w: Who| v.read(|| Fighter::opp(&v.b, w.slot as usize).vols) & bits;
    let mut t = t0;
    let w = t.opp();
    for v in [from_pool(t.bt(), &u), from_truth(t.bt(), &truth)] {
        assert_eq!(v.b.mon(w).item, ItemState::Gone(None));
        // without the fill's mask the filled "no item" reads as a lost one
        assert_ne!(players::view::with_opp_builds(v.build, || Fighter::opp(&v.b, w.slot as usize).vols) & bits, 0);
        assert_eq!(read(&v, w), 0);
    }
    // a Sitrus Berry eaten on the field (the usage build no longer fits: Unburden shown): lost, doubled
    t.e(&ability("opp", "hawlucha", "unburden"));
    t.e(r#"{"k":"item","side":"opp","mon":"hawlucha","item":"sitrusberry","what":"used"}"#);
    for v in [from_pool(t.bt(), &u), from_truth(t.bt(), &truth)] {
        assert_eq!(read(&v, w), vf::UNBURDEN);
    }
}
