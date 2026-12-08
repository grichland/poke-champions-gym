//! The per-seat doubles mode (`DoublesEnv::new_per_seat`), written from the C1 design and interface D1
//! sections 1, 2 and 6: pair numbers; the pair mask against the engine's `accepts_doubles` at every seat
//! decision, with every kind of decision present (built teams where random play on the shipped pool does not
//! reach one); game-by-game identity with the per-position mode at 1 and 8 threads (`seat_check`, the
//! replay behind the `doubles_seat_check` tool); asking only seats with a choice, never a preview, decision
//! ids from 0 per game; snapshot, fork and restore; the built-in players and the preview pickers; unasked
//! games and a pool whose games never ask.

#[path = "../../bench/src/seat_check.rs"]
mod seat_check;

use cg_engine::sim::data::MoveId;
use cg_engine::sim::doubles::PosKind;
use env::doubles::observe::{DLabel, DObsBufs};
use env::doubles::{builtin_pair, layout, pair, seat_picks, unpair, DConfig, DKind, DoublesEnv, MAX_UNASKED_RUN, N_PAIRS, N_TURN};
use env::ruleset::{Ruleset, DEFAULT_DOUBLES, EMBEDDED};
use env::teams::{mix, read_file, TeamMode, TeamPool};
use obs::doubles::DObs;
use players::doubles::view::DView;
use players::doubles::{Decision, DoublesPlayer};
use players::Rng;
use seat_check::{Kinds, Opts, Report};
use std::sync::Arc;

// ---------------------------------------------------------------------------------------------- pools

fn repo(path: &str) -> String {
    format!("{}/../{}", env!("CARGO_MANIFEST_DIR"), path)
}

/// A teams file read under the built-in doubles ruleset, as `DoublesEnv` in Python reads it.
fn file_pool(path: &str) -> Arc<TeamPool> {
    let rs = Ruleset::load(DEFAULT_DOUBLES).expect("the doubles ruleset");
    let text = read_file(&repo(path)).expect("teams file");
    Arc::new(TeamPool::read_under(&text, Some(Arc::new(rs))).expect("teams").at_least_two().expect("two teams"))
}

fn shipped() -> Arc<TeamPool> {
    file_pool("python/champions_gym/data/teams_doubles.json")
}

/// One set; an empty item is left out.
fn set(sp: &str, item: &str, ab: &str, mv: &[&str]) -> String {
    let moves: Vec<String> = mv.iter().map(|m| format!("{:?}", m)).collect();
    let item = if item.is_empty() { String::new() } else { format!(r#""item":"{}","#, item) };
    format!(r#"{{"species":"{}",{}"ability":"{}","moves":[{}],"nature":"Serious","gender":"M","level":50}}"#, sp, item, ab, moves.join(","))
}

/// Teams of six sets each, read without a ruleset (no legality checks), battles under `rs`'s overrides.
fn built_pool(teams: &[Vec<String>], rs: Option<Ruleset>) -> Arc<TeamPool> {
    for t in teams {
        assert_eq!(t.len(), 6);
    }
    let text = format!("[{}]", teams.iter().map(|t| format!("[{}]", t.join(","))).collect::<Vec<_>>().join(","));
    let mut p = TeamPool::read(&text).expect("teams");
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    p.ruleset = rs.map(Arc::new);
    Arc::new(p)
}

fn six(f: impl Fn(usize) -> String) -> Vec<String> {
    (0..6).map(f).collect()
}

/// Bulky foes that hit back.
fn foes() -> Vec<String> {
    vec![
        set("Snorlax", "", "Thick Fat", &["Body Slam", "Protect", "Earthquake", "Iron Defense"]),
        set("Toxapex", "", "Regenerator", &["Protect", "Sludge Bomb", "Iron Defense", "Surf"]),
        set("Corviknight", "", "Pressure", &["Brave Bird", "Protect", "Iron Defense", "Body Press"]),
        set("Clefable", "", "Magic Guard", &["Moonblast", "Protect", "Calm Mind", "Flamethrower"]),
        set("Hippowdon", "", "Sand Stream", &["Earthquake", "Protect", "Rock Slide", "Iron Defense"]),
        set("Garchomp", "", "Rough Skin", &["Earthquake", "Dragon Claw", "Rock Slide", "Protect"]),
    ]
}

/// Locked moves (Outrage, Thrash, Fly, Dig) and recharge (Hyper Beam, Giga Impact).
fn lock_pool() -> Arc<TeamPool> {
    let lock = vec![
        set("Dragonite", "", "Inner Focus", &["Outrage", "Hyper Beam", "Fly", "Protect"]),
        set("Salamence", "", "Moxie", &["Outrage", "Hyper Beam", "Fly", "Dragon Claw"]),
        set("Hydreigon", "", "Pressure", &["Outrage", "Giga Impact", "Dig", "Protect"]),
        set("Tauros", "", "Intimidate", &["Thrash", "Hyper Beam", "Earthquake", "Protect"]),
        set("Garchomp", "", "Rough Skin", &["Outrage", "Dig", "Giga Impact", "Protect"]),
        set("Snorlax", "", "Thick Fat", &["Giga Impact", "Hyper Beam", "Body Slam", "Protect"]),
    ];
    built_pool(&[lock.clone(), foes(), lock], None)
}

/// The built-in doubles ruleset with Iron Defense's maximum PP set to 1.
fn one_pp_ruleset() -> Ruleset {
    let mv = MoveId::from_id("irondefense").unwrap();
    let text = EMBEDDED.iter().find(|x| x.0 == "regmd-doubles").unwrap().1;
    let ov = format!(r#""overrides": [{{"table": "moves", "id": {}, "key": "{}", "field": "max_pp", "base": {}, "value": 1}}],"#, mv.0, mv.id(), mv.data().max_pp);
    assert_eq!(text.matches("\"overrides\": [],").count(), 1);
    Ruleset::from_json(&text.replace("\"overrides\": [],", &ov)).expect("the PP ruleset")
}

/// Iron Defense with one PP and nothing else: Struggle from the second turn on, with and without
/// switches.
fn struggle_pool() -> Arc<TeamPool> {
    let sp = ["Snorlax", "Toxapex", "Corviknight", "Clefable", "Hippowdon", "Audino"];
    let a = six(|i| set(sp[i], "", "Pressure", &["Iron Defense"]));
    let b = six(|i| set(sp[5 - i], "", "Pressure", &["Iron Defense", "Body Slam"]));
    built_pool(&[a, b], Some(one_pp_ruleset()))
}

/// A hidden trap (Shadow Tag) and a hidden Imprison against ordinary teams.
fn hidden_pool() -> Arc<TeamPool> {
    let tag = six(|_| set("Gengar-Mega", "", "Shadow Tag", &["Shadow Ball", "Protect", "Sludge Bomb", "Thunderbolt"]));
    let imprison = six(|i| set(["Snorlax", "Clefable", "Audino", "Snorlax", "Clefable", "Audino"][i], "", "Pressure", &["Imprison", "Protect", "Body Slam", "Iron Defense"]));
    built_pool(&[tag, imprison, foes()], None)
}

/// Dondozo with each Tatsugiri form (as `doubles_commander.rs`).
fn commander_pool() -> Arc<TeamPool> {
    let tatsu = |form: &str, item: &str| set(form, item, "Commander", &["Draco Meteor", "Muddy Water", "Icy Wind", "Protect"]);
    let dozo = |item: &str| set("Dondozo", item, "Unaware", &["Order Up", "Wave Crash", "Earthquake", "Protect"]);
    let f = foes();
    built_pool(
        &[
            vec![tatsu("Tatsugiri", "Choice Scarf"), dozo("Leftovers"), f[0].clone(), f[1].clone(), f[2].clone(), f[3].clone()],
            vec![dozo("Sitrus Berry"), tatsu("Tatsugiri-Droopy", "Focus Sash"), f[4].clone(), dozo("Leftovers"), f[5].clone(), f[0].clone()],
            vec![tatsu("Tatsugiri-Stretchy", "Leftovers"), f[2].clone(), dozo("Leftovers"), tatsu("Tatsugiri", "Focus Sash"), f[1].clone(), f[3].clone()],
        ],
        None,
    )
}

/// Revival Blessing users against hard hitters.
fn revival_pool() -> Arc<TeamPool> {
    let pawmot = six(|_| set("Pawmot", "", "Volt Absorb", &["Revival Blessing", "Close Combat", "Protect", "Double Shock"]));
    let hitters = six(|i| set(["Garchomp", "Dragonite", "Hydreigon", "Salamence", "Tauros", "Snorlax"][i], "", "Pressure", &["Earthquake", "Rock Slide", "Close Combat", "Body Slam"]));
    built_pool(&[pawmot, hitters], None)
}

/// Pivots (U-turn, Volt Switch) into Eject Button holders and Emergency Exit: replaces in the middle of a
/// turn, for one seat and for both.
fn pivot_pool() -> Arc<TeamPool> {
    let sp = ["Scizor", "Rotom", "Pawmot", "Raichu", "Jolteon", "Scizor"];
    let pivots = six(|i| set(sp[i], "", "Pressure", &["U-turn", "Volt Switch", "Protect", "Body Slam"]));
    let eject = six(|i| set(["Snorlax", "Toxapex", "Corviknight", "Clefable", "Hippowdon", "Audino"][i], "Eject Button", "Pressure", &["Iron Defense", "Protect", "Body Slam", "Earthquake"]));
    let exit = six(|_| set("Golisopod", "", "Emergency Exit", &["Iron Defense", "Protect", "Liquidation", "First Impression"]));
    built_pool(&[pivots, eject, exit], None)
}

/// Six Arena Trap Garchomp with Iron Defense alone: two such teams have no choice at any step (each traps
/// the other; one move with no target).
fn no_choice_team() -> Vec<String> {
    six(|_| set("Garchomp", "", "Arena Trap", &["Iron Defense"]))
}

// ---------------------------------------------------------------------------------------------- helpers

fn cfg(games: usize, seed: u64) -> DConfig {
    DConfig { games, seed, max_steps: 300, stop_on_unimplemented: true }
}

fn seat_env(pool: Arc<TeamPool>, games: usize, seed: u64, threads: usize) -> DoublesEnv {
    let mut e = DoublesEnv::new_per_seat(pool, cfg(games, seed), ["random", "random"]).expect("a per-seat env");
    e.set_threads(threads);
    e
}

fn legal(m: &[bool; N_PAIRS]) -> Vec<u16> {
    (0..N_PAIRS as u16).filter(|&p| m[p as usize]).collect()
}

/// A random legal pair for every game, drawn from the test's own source.
fn random_pairs(env: &DoublesEnv, seed: u64, call: u64) -> Vec<u16> {
    (0..env.len())
        .map(|g| {
            let l = legal(&env.pair_mask(g));
            l[Rng::new(mix(mix(seed, call), g as u64)).below(l.len())]
        })
        .collect()
}

fn opts(games: usize, seed: u64, threads: usize) -> Opts {
    Opts { games, seed, threads, slots: games.min(64), max_steps: 300, stop_on_unimplemented: true, pickers: ["random", "random"] }
}

fn check(pool: Arc<TeamPool>, o: &Opts, what: &str) -> Report {
    let r = seat_check::run(pool, o).unwrap_or_else(|e| panic!("{}: {}", what, e));
    eprintln!("{}: games {} (unasked {}), compared {}, {:?}, problems {:?} {:?}", what, r.games, r.unasked, r.compared, r.kinds, r.problems, r.problem_msgs);
    assert!(r.clean(), "{}: {:?}\n{:#?}", what, r.must_be_zero(), r.first);
    assert_eq!(r.compared, r.asked_games, "{}: every asked game compared on both environments", what);
    assert!(r.kinds.pairs_checked >= 2025 * (r.kinds.asked + r.kinds.filled));
    r
}

/// The single actions a position has across a seat's legal pairs.
fn pos_actions(m: &[bool; N_PAIRS], pos: usize) -> Vec<u16> {
    let mut v: Vec<u16> = legal(m).into_iter().map(|p| if pos == 0 { unpair(p).0 } else { unpair(p).1 }).collect();
    v.sort();
    v.dedup();
    v
}

// ---------------------------------------------------------------------------------------------- tests

#[test]
fn pairs_number_left_times_45_plus_right() {
    assert_eq!(N_PAIRS, 2025);
    assert_eq!(N_TURN, 45);
    let mut seen = vec![false; N_PAIRS];
    for l in 0..45u16 {
        for r in 0..45u16 {
            let p = pair(l, r);
            assert_eq!(p, l * 45 + r);
            assert_eq!(unpair(p), (l, r));
            assert!(!seen[p as usize]);
            seen[p as usize] = true;
        }
    }
    assert!(seen.iter().all(|x| *x));
    assert_eq!((pair(44, 44), unpair(2024)), (2024, (44, 44)));
    assert_eq!(layout::pair(layout::PASS, layout::PASS), 2024);
}

#[test]
fn constructor_refuses_bad_arguments() {
    let e = DoublesEnv::new_per_seat(shipped(), cfg(2, 1), ["random", "nobody"]).err().expect("an unknown picker");
    assert!(e.contains("nobody"), "{}", e);
    let e = DoublesEnv::new_per_seat(shipped(), DConfig { max_steps: 0, ..cfg(2, 1) }, ["random", "random"]).err().expect("max_steps 0");
    assert!(e.contains("max_steps"), "{}", e);
    let env = DoublesEnv::new_per_seat(shipped(), cfg(2, 1), ["tower", "max_damage"]).unwrap();
    assert!(env.per_seat());
    assert_eq!(env.pickers(), Some(["tower", "max_damage"]));
    let per_pos = DoublesEnv::new(shipped(), cfg(2, 1));
    assert!(!per_pos.per_seat() && per_pos.pickers().is_none());
}

/// Random legal pairs on the shipped pool: a seat is asked only with two or more pairs, never at team
/// preview, always at position 0; decision ids count from 0 in each game; no refusal and no engine
/// problem; an illegal pair is refused before any game moves; no per-position observation.
#[test]
fn random_pairs_on_the_shipped_pool() {
    let games = 64;
    let mut env = seat_env(shipped(), games, 3, 4);
    let mut last: Vec<(u64, u64)> = (0..games).map(|g| (env.slot(g).draw_episode, env.slot(g).decision)).collect();
    for g in 0..games {
        assert_eq!(last[g].1, 0, "a game's first decision is 0");
    }
    let mut asked_turn = 0;
    let mut asked_replace = 0;
    for call in 0..600u64 {
        for g in 0..games {
            let s = env.slot(g);
            let p = env.pending(g);
            assert_ne!(p.kind, DKind::Preview, "a preview is pending");
            assert_eq!(p.pos, 0);
            assert!(legal(&env.pair_mask(g)).len() >= 2, "a seat asked with fewer than two pairs");
            assert!(!s.mask.iter().any(|x| *x), "the per-position mask is set in per-seat mode");
            let t = s.truth[p.seat as usize].kind;
            assert_eq!(p.kind, if t == cg_engine::sim::Kind::Replace { DKind::Replace } else { DKind::Turn });
            if p.kind == DKind::Turn {
                asked_turn += 1;
            } else {
                asked_replace += 1;
            }
            let id = (s.draw_episode, s.decision);
            if call > 0 {
                if id.0 == last[g].0 {
                    assert_eq!(id.1, last[g].1 + 1, "game {}: decision ids go up by one", g);
                } else {
                    assert_eq!(id.1, 0, "game {}: a new game starts at decision 0", g);
                    assert!(env.results()[g].done);
                }
            }
            last[g] = id;
        }
        let acts = random_pairs(&env, 3, call);
        if call % 2 == 0 {
            env.act(&acts).unwrap();
        } else {
            // labels: the decision id answered, the pair, nothing refused
            let want: Vec<_> = (0..games).map(|g| (env.slot(g).decision, env.pending(g))).collect();
            let mut labels = vec![DLabel::default(); games];
            env.act_labelled(&acts, &mut labels).unwrap();
            for g in 0..games {
                let l = &labels[g];
                assert_eq!((l.decision, l.seat, l.kind, l.pos, l.action, l.refused), (want[g].0, want[g].1.seat, want[g].1.kind, 0, acts[g], false));
            }
        }
    }
    let c = &env.counters;
    eprintln!("{:?}", c);
    assert!(c.games > 500 && asked_turn > 10_000 && asked_replace > 1000, "{:?}", c);
    assert_eq!(c.refusals, 0);
    assert_eq!(c.panics + c.unimplemented + c.engine_errors, 0, "{:?}", c.problems.counts);
    assert!(c.problems.counts.is_empty());

    // an illegal pair, or one out of range, is refused and no game moves
    let before: Vec<_> = (0..games).map(|g| (env.slot(g).state, env.slot(g).decision, env.slot(g).chosen)).collect();
    let counters = format!("{:?}", env.counters);
    let mut acts = random_pairs(&env, 4, 0);
    let outside = (0..N_PAIRS as u16).find(|&p| !env.pair_mask(7)[p as usize]).unwrap();
    acts[7] = outside;
    let e = env.act(&acts).unwrap_err();
    assert!(e.contains("game 7") && e.contains("seat"), "{}", e);
    acts[7] = N_PAIRS as u16;
    let e = env.act(&acts).unwrap_err();
    assert!(e.contains("game 7"), "{}", e);
    for g in 0..games {
        assert_eq!((env.slot(g).state, env.slot(g).decision, env.slot(g).chosen), before[g], "game {} moved", g);
    }
    assert_eq!(format!("{:?}", env.counters), counters);
    assert!(env.act(&acts[..games - 1]).is_err());

    // the per-position observation is refused
    let mut bufs = DObsBufs::new(games);
    assert!(env.observe_batch(bufs.batch(), None).is_err());
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| env.observe_game(0, &mut DObs::default())));
    assert!(r.is_err(), "observe_game in per-seat mode");
}

/// Identity with the per-position mode game by game, the mask against the engine at every seat decision,
/// on the shipped pool, the same at 1 and 8 threads.
#[test]
fn shipped_pool_matches_engine_and_per_position_at_1_and_8_threads() {
    let r1 = check(shipped(), &opts(500, 21, 1), "shipped, 1 thread");
    let r8 = check(shipped(), &opts(500, 21, 8), "shipped, 8 threads");
    assert_eq!(r1.counts(), r8.counts());
    assert_eq!(r1.problems, [0, 0, 0], "{:?}", r1.problem_msgs);
    assert!(r1.games >= 500 && r1.compared >= 500);
    assert!(r1.kinds.turn > 5000 && r1.kinds.replace_end > 500 && r1.kinds.replace_mid > 50 && r1.kinds.mega > 500, "{:?}", r1.kinds);
    assert!(r1.kinds.filled > 0 && r1.kinds.steps_unasked > 0);
}

/// Every kind of seat decision is checked pair by pair against the engine: turns, replaces at the end and
/// in the middle of a turn (both seats too), Revival Blessing, Mega, locked, recharging, Struggle,
/// Commander, a hidden trap and a hidden Imprison.
#[test]
fn every_kind_is_checked_against_the_engine() {
    let mut all = Kinds::default();
    let pools: Vec<(&str, Arc<TeamPool>)> = vec![
        ("lock", lock_pool()),
        ("struggle", struggle_pool()),
        ("hidden", hidden_pool()),
        ("commander", commander_pool()),
        ("revival", revival_pool()),
        ("pivot", pivot_pool()),
        ("coverage", file_pool("tools/rig/data/doubles/coverage_teams.json")),
    ];
    for (k, (name, pool)) in pools.into_iter().enumerate() {
        let r = check(pool, &opts(150, 40 + k as u64, 8), name);
        let k = &r.kinds;
        let add = [
            (&mut all.turn, k.turn),
            (&mut all.replace_end, k.replace_end),
            (&mut all.replace_mid, k.replace_mid),
            (&mut all.mid_both, k.mid_both),
            (&mut all.revival, k.revival),
            (&mut all.locked, k.locked),
            (&mut all.recharge, k.recharge),
            (&mut all.struggle, k.struggle),
            (&mut all.mega, k.mega),
            (&mut all.commander, k.commander),
            (&mut all.hidden_trap, k.hidden_trap),
            (&mut all.hidden_imprison, k.hidden_imprison),
            (&mut all.pairs_checked, k.pairs_checked),
            (&mut all.aliases, k.aliases),
        ];
        for (a, x) in add {
            *a += x;
        }
    }
    eprintln!("all: {:?}", all);
    let kinds = [
        ("turn", all.turn),
        ("replace at the end of a turn", all.replace_end),
        ("replace in the middle of a turn", all.replace_mid),
        ("both seats replacing in the middle of a turn", all.mid_both),
        ("Revival Blessing", all.revival),
        ("Mega offered", all.mega),
        ("locked", all.locked),
        ("recharging", all.recharge),
        ("Struggle", all.struggle),
        ("Commander", all.commander),
        ("hidden trap", all.hidden_trap),
        ("hidden Imprison", all.hidden_imprison),
        ("an alias of a forced position", all.aliases),
    ];
    for (what, n) in kinds {
        assert!(n > 0, "no seat decision with {} was checked", what);
    }
}

/// A player that must never be asked about a position with one legal action.
struct OnlyChoices;

impl DoublesPlayer for OnlyChoices {
    fn name(&self) -> &'static str {
        "only_choices"
    }
    fn choose(&mut self, _v: &DView, d: &Decision, _rng: &mut Rng) -> u16 {
        assert!(d.legal().nth(1).is_some(), "asked about a position with one legal action: {:?} pos {}", d.kind, d.pos);
        d.legal().last().unwrap()
    }
}

/// `builtin_pair` takes a position's only action itself (no Pokémon, locked, recharging, a forced
/// replace) and asks the player only where it has a choice; the pair is inside the mask.
#[test]
fn builtin_pair_asks_only_positions_with_a_choice() {
    let mut p = OnlyChoices;
    let (mut single, mut locked) = (0, 0);
    for (k, pool) in [lock_pool(), shipped(), commander_pool()].into_iter().enumerate() {
        let mut env = seat_env(pool, 32, 50 + k as u64, 1);
        for call in 0..400u64 {
            let mut acts = vec![0u16; env.len()];
            for (g, a) in acts.iter_mut().enumerate() {
                let s = env.slot(g);
                let m = env.pair_mask(g);
                for pos in 0..2 {
                    if pos_actions(&m, pos).len() == 1 {
                        single += 1;
                        let po = &s.truth[s.pending.seat as usize].pos[pos];
                        if po.kind == PosKind::Move && !po.struggle && po.forced.is_none() {
                            locked += 1;
                        }
                    }
                }
                *a = builtin_pair(&mut p, g, s, call);
                assert!(m[*a as usize], "pair {:?} outside the mask", unpair(*a));
            }
            env.act(&acts).unwrap();
        }
    }
    assert!(single > 1000 && locked > 0, "single {}, locked {}", single, locked);
}

/// The three built-in players answer inside the pair mask, the same for 1 and 8 threads, and play whole
/// games without engine problems.
#[test]
fn builtins_answer_inside_the_mask_and_threads_agree() {
    let names = ["tower", "max_damage", "random"];
    for (k, pool) in [shipped(), file_pool("tools/rig/data/doubles/coverage_teams.json"), commander_pool(), lock_pool()].into_iter().enumerate() {
        let run = |threads: usize| {
            let mut env = DoublesEnv::new_per_seat(pool.clone(), cfg(64, 60 + k as u64), ["tower", "max_damage"]).unwrap();
            env.set_threads(threads);
            let mut out = vec![0u16; env.len()];
            let mut trace = Vec::new();
            for call in 0..300u64 {
                env.players_actions(&names, |g, seat| (g + seat as usize) % 3, 70 + call, &mut out).unwrap();
                for g in 0..env.len() {
                    assert!(env.pair_mask(g)[out[g] as usize], "game {} pair {:?} outside the mask", g, unpair(out[g]));
                }
                trace.extend_from_slice(&out);
                env.act(&out).unwrap();
                for r in env.results() {
                    if r.done {
                        trace.push(r.winner.map_or(9, |w| w as u16));
                        trace.push(r.turns);
                    }
                }
            }
            let c = env.counters.clone();
            (trace, c)
        };
        let (t1, c1) = run(1);
        let (t8, c8) = run(8);
        assert_eq!(t1, t8, "pool {}: the players differ by thread count", k);
        assert_eq!((c1.games, c1.asked, c1.auto, c1.steps, c1.unasked), (c8.games, c8.asked, c8.auto, c8.steps, c8.unasked));
        assert!(c1.games > 100, "pool {}: {:?}", k, c1);
        assert_eq!(c1.refusals, 0);
        assert_eq!(c1.panics + c1.unimplemented + c1.engine_errors, 0, "pool {}: {:?}", k, c1.problems.counts);
    }
    // each player against itself on the shipped pool, whole games
    for name in names {
        let mut env = DoublesEnv::new_per_seat(shipped(), cfg(64, 80), [name, name]).unwrap();
        env.set_threads(8);
        let mut out = vec![0u16; env.len()];
        while env.counters.games < 300 {
            env.builtin_actions(name, 81, &mut out).unwrap();
            env.act(&out).unwrap();
        }
        let c = &env.counters;
        assert_eq!(c.panics + c.unimplemented + c.engine_errors, 0, "{}: {:?}", name, c.problems.counts);
        assert_eq!(c.refusals, 0);
    }
}

/// The preview picks of a game depend only on (seed, slot, episode): two environments of other sizes,
/// played differently, pick the same, and both equal `seat_picks` on the drawn teams' preview views.
#[test]
fn pickers_depend_only_on_seed_slot_and_episode() {
    let pool = shipped();
    for pickers in [["random", "random"], ["tower", "max_damage"], ["max_damage", "random"]] {
        let mut seen: std::collections::HashMap<(usize, u64), [Option<[u8; 4]>; 2]> = Default::default();
        let mut both = 0;
        for (games, play) in [(8usize, 1u64), (16, 2)] {
            let mut env = DoublesEnv::new_per_seat(pool.clone(), cfg(games, 9), pickers).unwrap();
            for call in 0..150u64 {
                for g in 0..games {
                    let s = env.slot(g);
                    if s.decision != 0 {
                        continue;
                    }
                    let key = (g, s.draw_episode);
                    if let Some(p) = seen.get(&key) {
                        assert_eq!(*p, s.picks, "{:?} game {} episode {}", pickers, g, s.draw_episode);
                        both += 1;
                    }
                    seen.insert(key, s.picks);
                    let seed = mix(mix(9, g as u64), s.draw_episode);
                    assert_eq!(s.episode_seed, seed);
                    let (_, teams) = pool.draw(&mut cg_engine::sim::outcome::Seeded::new(seed), TeamMode::AsGiven);
                    let views = [DView::preview(0, &teams[0], &teams[1]), DView::preview(1, &teams[1], &teams[0])];
                    let p = seat_picks(pickers, &views, seed);
                    assert_eq!(s.picks, [Some(p[0]), Some(p[1])]);
                }
                let acts = random_pairs(&env, play, call);
                env.act(&acts).unwrap();
            }
        }
        assert!(both > 8, "{:?}: {} games seen in both", pickers, both);
    }
}

/// Games with no choice at all end unasked: counted the same for any thread count.
#[test]
fn unasked_games_are_counted_the_same_for_any_thread_count() {
    let mut teams = vec![no_choice_team(); 3];
    teams.extend([foes(), foes()]);
    let pool = built_pool(&teams, None);
    let run = |threads: usize| {
        let mut env = DoublesEnv::new_per_seat(pool.clone(), DConfig { games: 64, seed: 5, max_steps: 12, stop_on_unimplemented: true }, ["random", "random"]).unwrap();
        env.set_threads(threads);
        let mut trace = Vec::new();
        for call in 0..300u64 {
            for g in 0..env.len() {
                assert!(legal(&env.pair_mask(g)).len() >= 2);
                trace.push(env.slot(g).episode);
            }
            let acts = random_pairs(&env, 6, call);
            env.act(&acts).unwrap();
        }
        let c = env.counters.clone();
        (trace, (c.games, c.unasked, c.asked, c.auto, c.steps, c.truncated, c.capped))
    };
    let (t1, c1) = run(1);
    let (t8, c8) = run(8);
    eprintln!("games, unasked, asked, auto, steps, truncated, capped: {:?}", c1);
    assert_eq!(t1, t8);
    assert_eq!(c1, c8);
    assert!(c1.1 > 50, "unasked games: {:?}", c1);
    // the no-choice games run to the step cap and count as games too
    assert!(c1.0 > c1.1 && c1.6 >= c1.1);
    // the replay check skips the same episodes; the per-position env plays them through
    let o = Opts { max_steps: 12, ..opts(200, 5, 8) };
    let r = check(pool.clone(), &o, "unasked");
    assert!(r.unasked > 20 && r.games == r.asked_games + r.unasked, "{:?}", r.counts());
    let r1 = check(pool, &Opts { threads: 1, ..o }, "unasked, 1 thread");
    assert_eq!(r.counts(), r1.counts());
}

/// A pool whose games never ask: refused at construction; a slot that meets 64 such games in a row inside
/// `act` is stuck and `act` says which game.
#[test]
fn a_pool_that_never_asks_is_refused_and_a_slot_gets_stuck() {
    let none = built_pool(&[no_choice_team(), no_choice_team()], None);
    let e = DoublesEnv::new_per_seat(none, DConfig { games: 2, seed: 1, max_steps: 3, stop_on_unimplemented: true }, ["random", "random"]).err().expect("a pool that never asks");
    assert!(e.contains(&MAX_UNASKED_RUN.to_string()), "{}", e);

    // one team with choices among many without: most games end unasked
    let mut teams = vec![no_choice_team(); 100];
    teams.push(foes());
    let pool = built_pool(&teams, None);
    let mut stuck = None;
    for seed in 0..40u64 {
        let Ok(mut env) = DoublesEnv::new_per_seat(pool.clone(), DConfig { games: 1, seed, max_steps: 2, stop_on_unimplemented: true }, ["random", "random"]) else { continue };
        for call in 0..2000u64 {
            let unasked = env.counters.unasked;
            let acts = random_pairs(&env, seed, call);
            match env.act(&acts) {
                Ok(()) => {}
                Err(e) => {
                    assert!(e.contains("game 0") && e.contains("stuck"), "{}", e);
                    assert!(env.slot(0).stuck);
                    assert!(env.counters.unasked >= unasked + MAX_UNASKED_RUN as u64, "the call's counts are merged");
                    // the env stays refused
                    assert!(env.act(&acts).unwrap_err().contains("stuck"));
                    stuck = Some(seed);
                    break;
                }
            }
        }
        if stuck.is_some() {
            break;
        }
    }
    assert!(stuck.is_some(), "no seed got a slot stuck");
}

// ---------------------------------------------------------------------------------------------- snapshots

/// Plays random pairs until some game's pending decision passes `want`; returns that game.
fn play_until(env: &mut DoublesEnv, seed: u64, calls: u64, want: impl Fn(&DoublesEnv, usize) -> bool) -> usize {
    for call in 0..calls {
        if let Some(g) = (0..env.len()).find(|&g| want(env, g)) {
            return g;
        }
        let acts = random_pairs(env, seed, call);
        env.act(&acts).unwrap();
    }
    panic!("no game reached the wanted decision");
}

/// Plays `a`'s game g and `b`'s game g on with the `random` built-in until the game ends: the same pairs,
/// states, pending decisions and pair masks all along, and the same result.
fn play_on_alike(a: &mut DoublesEnv, b: &mut DoublesEnv, g: usize, seed: u64) {
    let (mut oa, mut ob) = (vec![0u16; a.len()], vec![0u16; b.len()]);
    for call in 0..400u64 {
        let (sa, sb) = (a.slot(g), b.slot(g));
        assert_eq!(sa.state, sb.state, "call {}", call);
        assert_eq!((sa.pending, sa.decision, sa.chosen, sa.draw_episode), (sb.pending, sb.decision, sb.chosen, sb.draw_episode));
        assert_eq!(a.pair_mask(g), b.pair_mask(g));
        a.builtin_actions("random", seed, &mut oa).unwrap();
        b.builtin_actions("random", seed, &mut ob).unwrap();
        assert_eq!(oa[g], ob[g], "call {}: the random player differs after the restore", call);
        a.act(&oa).unwrap();
        b.act(&ob).unwrap();
        let (ra, rb) = (a.results()[g], b.results()[g]);
        assert_eq!(ra.done, rb.done);
        assert_eq!(a.slot(g).act_rows, b.slot(g).act_rows);
        if ra.done {
            assert_eq!((ra.winner, ra.turns, ra.truncated, ra.stop), (rb.winner, rb.turns, rb.truncated, rb.stop));
            // both slots restarted with their own next games at a first decision
            assert_eq!(b.slot(g).decision, 0);
            assert!(b.slot(g).fresh && b.pending(g).kind != DKind::Preview);
            return;
        }
    }
    panic!("the game did not end");
}

/// Saves game g of `a` and restores it into a fresh environment's slot g; checks the save and the restored
/// slot against the original, then plays both on alike.
fn round_trip(a: &mut DoublesEnv, pool: &Arc<TeamPool>, g: usize, seed: u64) {
    let save = a.save(g);
    let s = a.slot(g);
    assert!(save.per_seat());
    assert_eq!(save.pair_mask(), a.pair_mask(g));
    assert_eq!((save.pending(), save.decision(), save.draw_episode()), (s.pending, s.decision, s.draw_episode));
    assert_eq!((save.chosen(0), save.chosen(1)), (s.chosen[0], s.chosen[1]));
    let mut b = seat_env(pool.clone(), a.len(), a.config().seed, 1);
    b.restore(g, &save, None).unwrap();
    assert_eq!(b.pair_mask(g), a.pair_mask(g));
    assert_eq!(b.pending(g), a.pending(g));
    assert!(!b.slot(g).fresh);
    let e = b.restore(g, &save, None).unwrap_err();
    assert!(e.contains("being played"), "a second restore: {}", e);
    play_on_alike(a, &mut b, g, seed);
}

#[test]
fn snapshot_and_restore_at_seat_0_seat_1_a_replace_and_a_locked_position() {
    let pool = lock_pool();
    // at seat 0 of a turn
    let mut a = seat_env(pool.clone(), 16, 31, 1);
    let g = play_until(&mut a, 1, 50, |e, g| e.pending(g).seat == 0 && e.pending(g).kind == DKind::Turn && e.slot(g).state.turn > 1);
    round_trip(&mut a, &pool, g, 2);

    // at seat 1 of a turn, seat 0's pair already given: it is kept
    let mut a = seat_env(pool.clone(), 16, 32, 1);
    let g = play_until(&mut a, 3, 200, |e, g| e.pending(g).seat == 1 && e.pending(g).kind == DKind::Turn && e.slot(g).chosen[0][0].is_some());
    let kept = a.slot(g).chosen[0];
    assert_eq!(a.save(g).chosen(0), kept);
    round_trip(&mut a, &pool, g, 4);

    // at a replace
    let mut a = seat_env(pool.clone(), 16, 33, 1);
    let g = play_until(&mut a, 5, 400, |e, g| e.pending(g).kind == DKind::Replace);
    round_trip(&mut a, &pool, g, 6);

    // at a locked position: still its one action in every legal pair after the restore
    let mut a = seat_env(pool.clone(), 32, 34, 1);
    let locked_pos = |e: &DoublesEnv, g: usize| -> Option<usize> {
        let s = e.slot(g);
        let seat = s.pending.seat as usize;
        (0..2).find(|&pos| {
            let po = &s.truth[seat].pos[pos];
            po.kind == PosKind::Move && !po.struggle && po.forced.is_none() && s.state.sides[seat].slot_at(pos).is_some_and(|k| s.state.locked_move((seat, k)).is_some())
        })
    };
    let g = play_until(&mut a, 7, 600, |e, g| e.pending(g).kind == DKind::Turn && locked_pos(e, g).is_some());
    let pos = locked_pos(&a, g).unwrap();
    let only = pos_actions(&a.pair_mask(g), pos);
    assert_eq!(only.len(), 1, "a locked position has one action");
    assert_eq!(only[0] % 5, 2, "a locked move is its slot with no target");
    let save = a.save(g);
    assert_eq!(pos_actions(&save.pair_mask(), pos), only);
    let mut b = seat_env(pool.clone(), 32, 34, 1);
    b.restore(g, &save, None).unwrap();
    assert_eq!(pos_actions(&b.pair_mask(g), pos), only);
    play_on_alike(&mut a, &mut b, g, 8);
}

#[test]
fn restore_refusals_and_a_slot_that_just_restarted() {
    let pool = shipped();
    let mut a = seat_env(pool.clone(), 8, 41, 1);
    for call in 0..3 {
        let acts = random_pairs(&a, 1, call);
        a.act(&acts).unwrap();
    }
    let save = a.save(2);

    // across modes, both ways
    let mut per_pos = DoublesEnv::new(pool.clone(), cfg(8, 41));
    let e = per_pos.restore(0, &save, None).unwrap_err();
    assert!(e.contains("other settings"), "{}", e);
    let pos_save = DoublesEnv::new(pool.clone(), cfg(8, 41)).save(0);
    assert!(!pos_save.per_seat());
    let mut b = seat_env(pool.clone(), 8, 41, 1);
    let e = b.restore(3, &pos_save, None).unwrap_err();
    assert!(e.contains("other settings"), "{}", e);

    // into a fresh slot once; a second restore, or one into a slot acted on, is refused
    b.restore(3, &save, None).unwrap();
    assert!(b.restore(3, &save, None).unwrap_err().contains("being played"));
    let acts = random_pairs(&b, 2, 0);
    b.act(&acts).unwrap();
    let busy = (0..b.len()).find(|&g| !b.slot(g).fresh && g != 3).expect("a slot acted on");
    let e = b.restore(busy, &save, None).unwrap_err();
    assert!(e.contains("being played"), "a slot acted on: {}", e);

    // a slot whose game just ended and restarted inside `act` takes a restore
    let g = loop {
        if let Some(g) = (0..b.len()).find(|&g| b.results()[g].done && g != 3) {
            break g;
        }
        let acts = random_pairs(&b, 3, b.decisions);
        b.act(&acts).unwrap();
    };
    assert!(b.slot(g).fresh);
    b.restore(g, &save, None).unwrap();
    assert_eq!(b.pair_mask(g), save.pair_mask());
    assert_eq!(b.pending(g), save.pending());
    assert_ne!(b.pending(g).kind, DKind::Preview);

    // fork: the same decision with its own luck; it plays to its end without problems
    let fork = a.fork(5, 99);
    let mut c = seat_env(pool.clone(), 8, 41, 1);
    c.restore(5, &fork, None).unwrap();
    assert_eq!(c.pair_mask(5), a.pair_mask(5));
    assert_eq!(c.slot(5).state, a.slot(5).state);
    let mut reseeded = seat_env(pool.clone(), 8, 41, 1);
    reseeded.restore(5, &a.save(5), Some(99)).unwrap();
    let mut out = vec![0u16; 8];
    for call in 0..400u64 {
        c.builtin_actions("random", call, &mut out).unwrap();
        let mut o2 = vec![0u16; 8];
        reseeded.builtin_actions("random", call, &mut o2).unwrap();
        assert_eq!(out[5], o2[5]);
        c.act(&out).unwrap();
        reseeded.act(&o2).unwrap();
        assert_eq!(c.slot(5).state, reseeded.slot(5).state, "fork(g, seed) and restore with that seed agree");
        if c.results()[5].done {
            break;
        }
    }
    assert_eq!(c.counters.panics + c.counters.engine_errors + c.counters.unimplemented, 0);
}
