//! Style-pilot audit: plays `--games` games of one style pilot against `--b` (alternating seats) and reports
//! how often each rule fired, plus checks of the conditions the rules promise: pivots by matchup bucket,
//! recovery HP, their KO chance after a setup move, moves that did nothing (read from the next turn's record:
//! failed, or no effect), Protect twice in a row. The audit is off in every other run (`StylePilot::audit`
//! is None). `--log FILE --log-games 5` also writes the first games as readable text (species and moves).
//!
//! Usage: pilots_audit --a pilot_stall --b tower --games 2000 --seed 1 --threads 4 [--teams FILE]
//!        [--out FILE.jsonl] [--log FILE.txt --log-games 5] [--label NAME]

use battle::json::Json;
use battle::{Act, Battle, Eff, ReqKind, Side};
use env::batch::preview_action;
use env::builtin::{by_name, choose, slot_truth};
use env::style::{Audit, StylePilot};
use env::teams::{mix, TeamPool};
use env::{BatchEnv, EnvConfig, RequestKind, TeamMode};
use players::{Player, Rng};
use std::collections::BTreeMap;
use std::io::Write;
use std::sync::Arc;

#[derive(Default)]
struct Out {
    games: u64,
    wins: u64,
    fired: BTreeMap<&'static str, u64>,
    /// pivot rules: matchup buckets
    pivot_m: BTreeMap<&'static str, [u64; 6]>,
    /// recovery rules: HP by tenths, and the highest HP seen
    recover_hp: BTreeMap<&'static str, ([u64; 10], f32)>,
    /// setup rules: their KO chance after the boost, by tenths, and the highest
    setup_tko: BTreeMap<&'static str, ([u64; 10], f32)>,
    /// moves chosen that did nothing next turn: (move, why) -> count, with examples
    nothing: BTreeMap<(String, &'static str), u64>,
    nothing_examples: Vec<String>,
    checked_moves: u64,
    protect_twice_audit: u64,
    protect_twice_seen: u64,
    /// games in which the pilot brought a member with role score 3 or more
    role_games: u64,
    log: Vec<String>,
}

const PIVOTS: &[&str] = &["pivot losing", "pivot even", "pivot predicted switch", "attack winning", "pivot dodge ground", "spread pivot", "parting shot"];
const RECOVERS: &[&str] = &["recover", "wish", "pain split"];
const SETUPS: &[&str] = &["setup", "setup again", "revenge speed", "sub setup"];

fn bucket_m(m: f32) -> usize {
    [-0.5, -0.25, 0.0, 0.25, 0.5].iter().filter(|&&x| m >= x).count()
}
fn tenth(x: f32) -> usize {
    ((x * 10.0) as usize).min(9)
}

fn species(b: &Battle, side: Side) -> String {
    b.active(side).and_then(|w| b.mon(w).form.or(b.mon(w).species)).map_or("-".into(), |s| s.data().name.to_string())
}
fn hp(b: &Battle, side: Side) -> f32 {
    b.active(side).map_or(0.0, |w| b.mon(w).hp)
}
fn did(b: &Battle, side: Side) -> String {
    let r = b.side(side).last;
    match (r.act, r.mv, r.to) {
        (Act::Move | Act::Pivot, Some(m), _) => {
            let mut s = m.data().name.to_string();
            // a damaging move's fail row can follow a KO: shown for status moves only
            if r.failed && m.data().category == cg_engine::sim::data::Category::Status {
                s += " (failed)";
            } else if r.eff == Some(Eff::Immune) {
                s += " (no effect)";
            } else if r.missed {
                s += " (missed)";
            }
            s
        }
        (Act::Switch, _, Some(t)) => format!("switch to {}", b.side(side).team[t as usize].species.or(b.side(side).team[t as usize].preview).map_or("?".into(), |s| s.data().name.to_string())),
        (Act::Cant, _, _) => "could not move".into(),
        _ => "-".into(),
    }
}
fn action_text(b: &Battle, a: usize, mv: Option<cg_engine::sim::data::MoveId>) -> String {
    if a >= 8 {
        let t = b.picks[a - 8].map(|s| b.sets[s as usize].species.data().name).unwrap_or("?");
        return format!("switch to {}", t);
    }
    let m = mv.map_or("?".to_string(), |m| m.data().name.to_string());
    if a >= 4 {
        format!("{} + Mega", m)
    } else {
        m
    }
}

struct Args {
    a: String,
    b: String,
    games: usize,
    seed: u64,
    threads: usize,
    teams: String,
    out: Option<String>,
    log: Option<String>,
    log_games: u64,
    label: String,
}

fn run_thread(a: &Args, pool: Arc<TeamPool>, t: usize, n: usize) -> Out {
    let mut out = Out::default();
    let seed = mix(a.seed, t as u64);
    let cfg = EnvConfig { games: 1, seed, team_mode: TeamMode::AsGiven, max_steps: 1000, checks: false, keep_records: false, auto_locked: true, replace_before_rows: true, pickers: [env::Picker::Manual; 2] };
    let mut env = BatchEnv::new(pool.clone(), cfg);
    let mut pilot = StylePilot::by_name(&a.a).expect("a style pilot");
    pilot.audit = Some(Vec::new());
    pilot.use_pool(&pool.teams);
    let mut opp = by_name(&a.b).expect("player b");
    opp.use_pool(&pool.teams);
    let mut rngs = [Rng::new(mix(seed, 1)), Rng::new(mix(seed, 2))];
    let mut legal = Vec::new();
    // the pilot's previous turn decision in this game: (turn, audit)
    let mut prev: Option<(u16, Audit, Option<u8>, f32)> = None;
    while (env.games_done as usize) < n {
        let p = env.pending(0);
        let seat = p.seat as usize;
        let ep = env.games_done;
        let pilot_seat = (ep % 2) as usize;
        let logging = t == 0 && ep < a.log_games;
        if p.kind == RequestKind::Preview && seat == 0 {
            rngs = [Rng::new(mix(mix(seed, ep), 1)), Rng::new(mix(mix(seed, ep), 2))];
            prev = None;
            if logging {
                out.log.push(format!("\n=== game {} (pilot in seat {}) ===", ep + 1, pilot_seat));
            }
        }
        let b = *env.battle(0, seat);
        let mine = seat == pilot_seat;
        let act = match p.kind {
            RequestKind::Preview => {
                let pk = if mine { pilot.teampreview(&b, &mut rngs[seat]) } else { opp.teampreview(&b, &mut rngs[seat]) };
                if mine && pk.iter().any(|&i| env::style::preview::role(pilot.kind, &b, i as usize) >= 3.0) {
                    out.role_games += 1;
                }
                if logging && mine {
                    let names: Vec<&str> = pk.iter().map(|&i| b.sets[i as usize].species.data().name).collect();
                    let theirs: Vec<&str> = b.sides[1].team.iter().filter_map(|m| m.preview).map(|s| s.data().name).collect();
                    out.log.push(format!("preview: theirs {} | brings {}", theirs.join(", "), names.join(", ")));
                }
                preview_action(pk).unwrap_or(0)
            }
            k => {
                let rk = if k == RequestKind::Replace { ReqKind::Replace } else { ReqKind::Turn };
                let truth = slot_truth(env.slot(0), seat);
                if mine {
                    // what our previous turn decision's move did
                    if let (Some((turn, au, foe_slot, foe_hp)), ReqKind::Turn) = (prev, rk) {
                        if b.turn == turn + 1 {
                            if let Some(mv) = au.mv.filter(|_| au.action < 8) {
                                let r = b.side(Side::Own).last;
                                if matches!(r.act, Act::Move | Act::Pivot) && r.mv == Some(mv) {
                                    out.checked_moves += 1;
                                    // a damaging move that failed while the target still lost HP or fell did something
                                    let damaging = mv.data().category != cg_engine::sim::data::Category::Status;
                                    let hurt = b.side(Side::Opp).active.slot != foe_slot || hp(&b, Side::Opp) < foe_hp || b.track.sides[1].faints_last > 0;
                                    let why = if damaging && hurt {
                                        None
                                    } else if r.failed {
                                        Some("failed")
                                    } else if r.eff == Some(Eff::Immune) {
                                        Some("no effect")
                                    } else {
                                        None
                                    };
                                    if let Some(w) = why {
                                        *out.nothing.entry((mv.id().to_string(), w)).or_default() += 1;
                                        if out.nothing_examples.len() < 400 {
                                            out.nothing_examples.push(format!("{} {} into {} turn {} (rule {}): {}", species(&b, Side::Own), mv.id(), species(&b, Side::Opp), turn, au.rule, w));
                                        }
                                    }
                                }
                            }
                        }
                    }
                    let act = choose(&mut pilot, &b, truth, rk, &mut rngs[seat]);
                    let au = *pilot.audit.as_ref().unwrap().last().unwrap();
                    pilot.audit.as_mut().unwrap().clear();
                    if let Some(mv) = au.mv.filter(|_| act < 8) {
                        if battle::track::is_protect(mv) {
                            if au.streak > 0 {
                                out.protect_twice_audit += 1;
                                eprintln!("protect twice: {} {} turn {} (rule {})", species(&b, Side::Own), mv.id(), b.turn, au.rule);
                            }
                            let r = b.side(Side::Own).last;
                            if rk == ReqKind::Turn && r.mv.map_or(false, battle::track::is_protect) && !r.failed && matches!(r.act, Act::Move) {
                                out.protect_twice_seen += 1;
                            }
                        }
                    }
                    if PIVOTS.contains(&au.rule) && !au.m.is_nan() {
                        out.pivot_m.entry(au.rule).or_insert([0; 6])[bucket_m(au.m)] += 1;
                    }
                    if RECOVERS.contains(&au.rule) && !au.hp.is_nan() {
                        let e = out.recover_hp.entry(au.rule).or_insert(([0; 10], 0.0));
                        e.0[tenth(au.hp)] += 1;
                        e.1 = e.1.max(au.hp);
                    }
                    if SETUPS.contains(&au.rule) {
                        let e = out.setup_tko.entry(au.rule).or_insert(([0; 10], 0.0));
                        e.0[tenth(au.x)] += 1;
                        e.1 = e.1.max(au.x);
                    }
                    if logging {
                        if rk == ReqKind::Turn && b.turn > 1 {
                            out.log.push(format!("  last turn: we {} | they {}", did(&b, Side::Own), did(&b, Side::Opp)));
                        }
                        out.log.push(format!(
                            "T{:<2} {} {:.0}% vs {} {:.0}%: {}  [{}]",
                            b.turn,
                            species(&b, Side::Own),
                            hp(&b, Side::Own),
                            species(&b, Side::Opp),
                            hp(&b, Side::Opp),
                            action_text(&b, act, au.mv),
                            au.rule
                        ));
                    }
                    prev = if rk == ReqKind::Turn { Some((b.turn, au, b.side(Side::Opp).active.slot, hp(&b, Side::Opp))) } else { prev };
                    act as u16
                } else {
                    choose(opp.as_mut(), &b, truth, rk, &mut rngs[seat]) as u16
                }
            }
        };
        env.legal_actions(0, &mut legal);
        let act = if legal.contains(&act) { act } else { legal[0] };
        env.act(&[act]).expect("act");
        let r = env.results()[0];
        if r.done {
            out.games += 1;
            if r.winner == Some(pilot_seat as u8) && !r.truncated {
                out.wins += 1;
            }
            if logging {
                out.log.push(format!("result: {} in {} turns", if r.winner == Some(pilot_seat as u8) { "pilot won" } else { "pilot lost" }, r.turns));
            }
        }
    }
    for (k, v) in pilot.fired() {
        *out.fired.entry(k).or_default() += v;
    }
    out
}

fn main() {
    let v: Vec<String> = std::env::args().collect();
    let get = |k: &str| v.iter().position(|a| a == k).and_then(|i| v.get(i + 1)).cloned();
    let a = Args {
        a: get("--a").unwrap_or_else(|| "pilot_stall".into()),
        b: get("--b").unwrap_or_else(|| "tower".into()),
        games: get("--games").and_then(|x| x.parse().ok()).unwrap_or(200),
        seed: get("--seed").and_then(|x| x.parse().ok()).unwrap_or(1),
        threads: get("--threads").and_then(|x| x.parse().ok()).unwrap_or(1).max(1),
        teams: get("--teams").unwrap_or_else(|| "tools/rig/data/teams.json".into()),
        out: get("--out"),
        log: get("--log"),
        log_games: get("--log-games").and_then(|x| x.parse().ok()).unwrap_or(0),
        label: get("--label").unwrap_or_default(),
    };
    if StylePilot::by_name(&a.a).is_none() || by_name(&a.b).is_none() {
        eprintln!("--a must be a style pilot and --b a built-in player");
        std::process::exit(2);
    }
    let pool = Arc::new(TeamPool::open(&a.teams).expect("teams"));
    let shares: Vec<usize> = (0..a.threads).map(|t| a.games / a.threads + (t < a.games % a.threads) as usize).collect();
    let outs: Vec<Out> = std::thread::scope(|sc| {
        let hs: Vec<_> = shares.iter().enumerate().map(|(t, &n)| {
            let pool = pool.clone();
            let a = &a;
            sc.spawn(move || run_thread(a, pool, t, n))
        }).collect();
        hs.into_iter().map(|h| h.join().expect("thread")).collect()
    });
    let mut all = Out::default();
    for o in outs {
        all.games += o.games;
        all.wins += o.wins;
        all.checked_moves += o.checked_moves;
        all.protect_twice_audit += o.protect_twice_audit;
        all.protect_twice_seen += o.protect_twice_seen;
        all.role_games += o.role_games;
        for (k, x) in o.fired {
            *all.fired.entry(k).or_default() += x;
        }
        for (k, x) in o.pivot_m {
            let e = all.pivot_m.entry(k).or_insert([0; 6]);
            for i in 0..6 {
                e[i] += x[i];
            }
        }
        for (src, dst) in [(o.recover_hp, &mut all.recover_hp), (o.setup_tko, &mut all.setup_tko)] {
            for (k, x) in src {
                let e = dst.entry(k).or_insert(([0; 10], 0.0));
                for i in 0..10 {
                    e.0[i] += x.0[i];
                }
                e.1 = e.1.max(x.1);
            }
        }
        for (k, x) in o.nothing {
            *all.nothing.entry(k).or_default() += x;
        }
        all.nothing_examples.extend(o.nothing_examples);
        all.log.extend(o.log);
    }
    let mut j = Json::obj();
    j.set("label", a.label.as_str());
    j.set("a", a.a.as_str());
    j.set("b", a.b.as_str());
    j.set("teams", std::path::Path::new(&a.teams).file_name().map_or(String::new(), |x| x.to_string_lossy().to_string()).as_str());
    j.set("seed", a.seed as i64);
    j.set("games", all.games as i64);
    j.set("a_win_rate", all.wins as f64 / all.games.max(1) as f64);
    let mut f = Json::obj();
    for (k, x) in &all.fired {
        f.set(k, *x as i64);
    }
    j.set("fired", f);
    let mut pm = Json::obj();
    for (k, x) in &all.pivot_m {
        pm.set(k, Json::Arr(x.iter().map(|&n| Json::from(n as i64)).collect()));
    }
    j.set("pivot_m_buckets", pm);
    for (name, src) in [("recover_hp_tenths", &all.recover_hp), ("setup_tko_tenths", &all.setup_tko)] {
        let mut o = Json::obj();
        for (k, x) in src {
            let mut e = Json::obj();
            e.set("tenths", Json::Arr(x.0.iter().map(|&n| Json::from(n as i64)).collect()));
            e.set("max", x.1 as f64);
            o.set(k, e);
        }
        j.set(name, o);
    }
    let mut nd = Json::obj();
    for ((m, w), x) in &all.nothing {
        nd.set(&format!("{} {}", m, w), *x as i64);
    }
    j.set("moves_checked_next_turn", all.checked_moves as i64);
    j.set("did_nothing", nd);
    j.set("did_nothing_examples", Json::Arr(all.nothing_examples.iter().take(400).map(|s| Json::from(s.as_str())).collect()));
    j.set("protect_twice_by_streak", all.protect_twice_audit as i64);
    j.set("protect_twice_by_record", all.protect_twice_seen as i64);
    j.set("role_user_brought", all.role_games as f64 / all.games.max(1) as f64);
    let line = j.to_string();
    println!("{}", line);
    if let Some(p) = &a.out {
        let mut fh = std::fs::OpenOptions::new().create(true).append(true).open(p).expect("open");
        writeln!(fh, "{}", line).unwrap();
    }
    if let Some(p) = &a.log {
        let mut fh = std::fs::File::create(p).expect("log");
        writeln!(fh, "{} vs {}, seed {}, teams {}", a.a, a.b, a.seed, std::path::Path::new(&a.teams).file_name().map_or("".into(), |x| x.to_string_lossy().to_string())).unwrap();
        writeln!(fh, "Each line: turn, our active and HP, theirs, our choice [the rule that chose it].").unwrap();
        for l in &all.log {
            writeln!(fh, "{}", l).unwrap();
        }
    }
}
