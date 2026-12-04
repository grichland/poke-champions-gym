//! The gate of `lookahead`'s evidence checks (`battle::facts`, `env::worlds::excluded`): N games between two
//! named Players on the engine; at every turn or replace decision of each seat, the opponent's true sets
//! (known in simulation) are tested against the facts in the Battle that seat sees. A check may be on by
//! default only if it never excludes the true build.
//!
//! Usage: evidence_gate --a tower --b max_damage --games 2000 [--seed 1] [--threads 8] [--cap 600]
//!        [--teams python/champions_gym/data/teams.json] [--out FILE.jsonl] [--dump DIR]
//! Per fact kind (`choice_lock`, and each entry announcement): facts recorded (distinct per battle and
//! seat), member-decisions with the fact, the share of the table's candidates that pass the reveals and the
//! fact excludes (distinct builds, and weighted by count), and true builds excluded (must be 0); `speed`
//! (`battle::speed`, the last kind) counts turn-order facts the same way, a member-decision holding all its
//! speed facts at once. Also true
//! builds a reveal excludes (not this gate's checks; reported to see the Battle is sound). `--dump` writes
//! the seat's record of the first few deletions per kind.

use battle::facts::{fact_name, N_FACTS};
use battle::json::Json;
use battle::{Input, ReqKind};
use env::batch::preview_action;
use env::builtin::by_name;
use env::teams::{mix, TeamMode, TeamPool};
use env::speedfix::speed_excluded;
use env::worlds::{evidence, excluded, fact_excludes};
use env::{BatchEnv, EnvConfig, RequestKind, Rule};
use players::Rng;
use std::io::Write;
use std::sync::Arc;
use std::time::Instant;

struct Args {
    a: String,
    b: String,
    games: usize,
    seed: u64,
    threads: usize,
    cap: f64,
    teams: String,
    out: Option<String>,
    dump: Option<String>,
}

fn args() -> Args {
    let v: Vec<String> = std::env::args().collect();
    let get = |k: &str| v.iter().position(|a| a == k).and_then(|i| v.get(i + 1)).cloned();
    Args {
        a: get("--a").unwrap_or_else(|| "tower".into()),
        b: get("--b").unwrap_or_else(|| "max_damage".into()),
        games: get("--games").and_then(|x| x.parse().ok()).unwrap_or(1000),
        seed: get("--seed").and_then(|x| x.parse().ok()).unwrap_or(1),
        threads: get("--threads").and_then(|x| x.parse().ok()).unwrap_or(1).max(1),
        cap: get("--cap").and_then(|x| x.parse().ok()).unwrap_or(600.0),
        teams: get("--teams").unwrap_or_else(|| "python/champions_gym/data/teams.json".into()),
        out: get("--out"),
        dump: get("--dump"),
    }
}

#[derive(Default, Clone)]
struct Kind {
    /// distinct facts per battle and seat
    recorded: u64,
    /// member-decisions with the fact
    held: u64,
    /// sums over those of the share of open candidates it excludes (distinct, by count)
    share: f64,
    share_w: f64,
    /// true builds it excluded
    deleted: u64,
    examples: Vec<String>,
}

#[derive(Default)]
struct Out {
    games: u64,
    decisions: u64,
    /// member-decisions with a species and an open candidate
    members: u64,
    kinds: Vec<Kind>,
    /// all facts together: shares over every member-decision
    all_share: f64,
    all_share_w: f64,
    /// true builds a reveal excluded, and those with no Illusion user on their team
    reveal_deleted: u64,
    reveal_no_illusion: u64,
    /// by kind: move, item, mega_stone, ability
    reveal_by: [u64; 4],
    reveal_examples: Vec<String>,
    errors: Vec<String>,
    dumps: Vec<(String, String)>,
    capped: bool,
}

fn record_json(r: &[Input]) -> Json {
    Json::Arr(
        r.iter()
            .map(|i| match i {
                Input::Msg(m) => m.to_json(),
                Input::Picks(p) => p.to_json(),
                Input::Order(o) => {
                    let mut j = Json::obj();
                    j.set("order", o.to_json());
                    j
                }
            })
            .collect(),
    )
}

fn run_thread(a: &Args, pool: Arc<TeamPool>, t: usize, n: usize, t0: Instant) -> Out {
    let mut out = Out { kinds: vec![Kind::default(); N_FACTS + 1], ..Out::default() };
    let table = env::sets::builds_for(&pool.teams);
    let seed = mix(a.seed, t as u64);
    for assign in 0..2usize {
        let names = if assign == 0 { [a.a.as_str(), a.b.as_str()] } else { [a.b.as_str(), a.a.as_str()] };
        let mut players = [by_name(names[0]).expect("player"), by_name(names[1]).expect("player")];
        for p in players.iter_mut() {
            p.use_pool(&pool.teams);
        }
        let cfg = EnvConfig { games: 1, seed, team_mode: TeamMode::AsGiven, max_steps: 1000, checks: false, keep_records: a.dump.is_some(), auto_locked: true, replace_before_rows: true, pickers: [env::Picker::Manual; 2] };
        let mut env = BatchEnv::with_rule(pool.clone(), cfg, Rule::Battle);
        let mut done = 0usize;
        let mut rngs = [Rng::new(mix(seed, 1)), Rng::new(mix(seed, 2))];
        let mut legal = Vec::new();
        // per seat: facts at its last decision
        let mut last = [[0u32; 6]; 2];
        let mut last_speed = [0usize; 2];
        while done < n {
            if t0.elapsed().as_secs_f64() > a.cap {
                out.capped = true;
                break;
            }
            let p = env.pending(0);
            let seat = p.seat as usize;
            let ep = env.slot(0).episode;
            if p.kind == RequestKind::Preview && seat == 0 {
                rngs = [Rng::new(mix(mix(seed, ep), 1)), Rng::new(mix(mix(seed, ep), 2))];
            }
            let b = *env.battle(0, seat);
            let act = match p.kind {
                RequestKind::Preview => preview_action(players[seat].teampreview(&b, &mut rngs[seat])).unwrap_or(0),
                k => {
                    out.decisions += 1;
                    let truth = env.slot(0).rosters[1 - seat];
                    let free = env::from_battle::items_may_move(&b);
                    last[seat] = b.facts.mons;
                    last_speed[seat] = (0..6).map(|i| b.speed.count(i)).sum();
                    for i in 0..6 {
                        let m = &b.sides[1].team[i];
                        let tr = &truth[i];
                        let facts = b.facts.mons[i];
                        let ctx = || format!("thread {} assign {} episode {} seat {} turn {} {} (true item {}, ability {})", t, assign, ep, seat, b.turn, tr.species.id(), tr.item.id(), tr.ability.id());
                        if let (Some(e), true) = (excluded(m, 0, tr, free), m.species.is_some()) {
                            out.reveal_deleted += 1;
                            out.reveal_by[env::worlds::EXCLUSIONS.iter().position(|x| x.0 == e).unwrap().min(3)] += 1;
                            let illusion = truth.iter().any(|x| x.ability == cg_engine::sim::data::abilities::ILLUSION);
                            out.reveal_no_illusion += !illusion as u64;
                            if out.reveal_examples.len() < 5 && !illusion {
                                out.reveal_examples.push(format!("{}: {:?}", ctx(), excluded(m, 0, tr, free)));
                                if let (Some(_), Some(r)) = (&a.dump, env.slot(0).seats.records.get(seat)) {
                                    out.dumps.push((format!("reveal-t{}-a{}-e{}-s{}", t, assign, ep, seat), record_json(r).to_string()));
                                }
                            }
                        }
                        for bit in 0..N_FACTS {
                            if facts & (1 << bit) != 0 && fact_excludes(bit, tr, free) {
                                let kd = &mut out.kinds[bit];
                                kd.deleted += 1;
                                if kd.examples.len() < 5 {
                                    kd.examples.push(ctx());
                                }
                                if let (Some(_), true) = (&a.dump, kd.examples.len() <= 2 && kd.deleted <= 2) {
                                    if let Some(r) = env.slot(0).seats.records.get(seat) {
                                        out.dumps.push((format!("{}-t{}-a{}-e{}-s{}", fact_name(bit).replace(':', "_"), t, assign, ep, seat), record_json(r).to_string()));
                                    }
                                }
                            }
                        }
                        let sf: Vec<_> = b.speed.of(i).copied().collect();
                        if speed_excluded(&sf, tr, free).is_some() {
                            let kd = &mut out.kinds[N_FACTS];
                            kd.deleted += 1;
                            if kd.examples.len() < 5 {
                                kd.examples.push(format!("{}: {:?}", ctx(), speed_excluded(&sf, tr, free)));
                            }
                            if let (Some(_), true) = (&a.dump, kd.deleted <= 2) {
                                if let Some(r) = env.slot(0).seats.records.get(seat) {
                                    out.dumps.push((format!("speed-t{}-a{}-e{}-s{}", t, assign, ep, seat), record_json(r).to_string()));
                                }
                            }
                        }
                        // power: the table's candidates that pass the reveals, and those the facts exclude
                        let Some(sp) = m.species.or(m.preview) else { continue };
                        let cands = table.get(sp);
                        let open: Vec<_> = cands.iter().filter(|c| excluded(m, 0, &c.spec, free).is_none()).collect();
                        if open.is_empty() {
                            continue;
                        }
                        out.members += 1;
                        let (n0, w0) = (open.len() as f64, open.iter().map(|c| c.count as f64).sum::<f64>());
                        let share = |mask: u32| {
                            let x: Vec<_> = open.iter().filter(|c| evidence(mask, &c.spec, free).is_some()).collect();
                            (x.len() as f64 / n0, x.iter().map(|c| c.count as f64).sum::<f64>() / w0)
                        };
                        if facts != 0 {
                            let (s, w) = share(facts);
                            out.all_share += s;
                            out.all_share_w += w;
                        }
                        for bit in 0..N_FACTS {
                            if facts & (1 << bit) != 0 {
                                let (s, w) = share(1 << bit);
                                let kd = &mut out.kinds[bit];
                                kd.held += 1;
                                kd.share += s;
                                kd.share_w += w;
                            }
                        }
                        if !sf.is_empty() {
                            let x: Vec<_> = open.iter().filter(|c| speed_excluded(&sf, &c.spec, free).is_some()).collect();
                            let kd = &mut out.kinds[N_FACTS];
                            kd.held += 1;
                            kd.share += x.len() as f64 / n0;
                            kd.share_w += x.iter().map(|c| c.count as f64).sum::<f64>() / w0;
                        }
                    }
                    let rk = if k == RequestKind::Replace { ReqKind::Replace } else { ReqKind::Turn };
                    let truth = if players[seat].wants_truth() { env::builtin::slot_truth(env.slot(0), seat) } else { None };
                    env::builtin::choose(players[seat].as_mut(), &b, truth, rk, &mut rngs[seat]) as u16
                }
            };
            env.legal_actions(0, &mut legal);
            let act = if legal.contains(&act) { act } else { legal[0] };
            if let Err(e) = env.act(&[act]) {
                out.errors.push(format!("thread {} assign {} ep {}: {}", t, assign, ep, e));
                break;
            }
            if env.results()[0].done {
                done += 1;
                out.games += 1;
                for s in 0..2 {
                    for f in last[s] {
                        for bit in 0..N_FACTS {
                            if f & (1 << bit) != 0 {
                                out.kinds[bit].recorded += 1;
                            }
                        }
                    }
                }
                last = [[0; 6]; 2];
                out.kinds[N_FACTS].recorded += (last_speed[0] + last_speed[1]) as u64;
                last_speed = [0; 2];
            }
        }
    }
    out
}

fn main() {
    let a = args();
    let pool = Arc::new(TeamPool::open(&a.teams).expect("teams"));
    if let Some(n) = [&a.a, &a.b].into_iter().find(|n| by_name(n).is_none()) {
        eprintln!("{}", env::builtin::unknown_name(n));
        std::process::exit(2);
    }
    let per = a.games / 2;
    let t0 = Instant::now();
    let shares: Vec<usize> = (0..a.threads).map(|t| per / a.threads + (t < per % a.threads) as usize).collect();
    let outs: Vec<Out> = std::thread::scope(|sc| {
        let hs: Vec<_> = shares
            .iter()
            .enumerate()
            .map(|(t, &n)| {
                let pool = pool.clone();
                let a = &a;
                sc.spawn(move || run_thread(a, pool, t, n, t0))
            })
            .collect();
        hs.into_iter().map(|h| h.join().expect("thread")).collect()
    });
    let mut all = Out { kinds: vec![Kind::default(); N_FACTS + 1], ..Out::default() };
    for o in outs {
        all.games += o.games;
        all.decisions += o.decisions;
        all.members += o.members;
        all.all_share += o.all_share;
        all.all_share_w += o.all_share_w;
        all.reveal_deleted += o.reveal_deleted;
        all.reveal_no_illusion += o.reveal_no_illusion;
        for k in 0..4 {
            all.reveal_by[k] += o.reveal_by[k];
        }
        all.reveal_examples.extend(o.reveal_examples);
        all.errors.extend(o.errors);
        all.dumps.extend(o.dumps);
        all.capped |= o.capped;
        for (k, x) in o.kinds.into_iter().enumerate() {
            let y = &mut all.kinds[k];
            y.recorded += x.recorded;
            y.held += x.held;
            y.share += x.share;
            y.share_w += x.share_w;
            y.deleted += x.deleted;
            y.examples.extend(x.examples);
        }
    }
    let r4 = |x: f64| (x * 10000.0).round() / 10000.0;
    let mut o = Json::obj();
    o.set("a", a.a.as_str());
    o.set("b", a.b.as_str());
    o.set("games", all.games as i64);
    o.set("seed", a.seed as i64);
    o.set("threads", a.threads as i64);
    o.set("decisions", all.decisions as i64);
    o.set("member_decisions", all.members as i64);
    o.set("share_all", r4(all.all_share / all.members.max(1) as f64));
    o.set("share_all_weighted", r4(all.all_share_w / all.members.max(1) as f64));
    o.set("reveal_deleted", all.reveal_deleted as i64);
    o.set("reveal_deleted_no_illusion", all.reveal_no_illusion as i64);
    let mut rb = Json::obj();
    for (k, name) in ["move", "item", "mega_stone", "ability"].iter().enumerate() {
        rb.set(name, all.reveal_by[k] as i64);
    }
    o.set("reveal_deleted_by_kind", rb);
    o.set("reveal_examples", Json::Arr(all.reveal_examples.iter().take(5).map(|s| Json::from(s.as_str())).collect()));
    let mut ks = Json::obj();
    for (k, x) in all.kinds.iter().enumerate() {
        let mut e = Json::obj();
        e.set("recorded", x.recorded as i64);
        e.set("held", x.held as i64);
        e.set("share", r4(x.share / x.held.max(1) as f64));
        e.set("share_weighted", r4(x.share_w / x.held.max(1) as f64));
        e.set("deleted", x.deleted as i64);
        e.set("examples", Json::Arr(x.examples.iter().take(5).map(|s| Json::from(s.as_str())).collect()));
        ks.set(&if k == N_FACTS { "speed".to_string() } else { fact_name(k) }, e);
    }
    o.set("kinds", ks);
    o.set("errors", Json::Arr(all.errors.iter().take(5).map(|s| Json::from(s.as_str())).collect()));
    o.set("capped", all.capped);
    o.set("seconds", r4(t0.elapsed().as_secs_f64()));
    let line = o.to_string();
    println!("{}", line);
    if let Some(p) = &a.out {
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(p).expect("out");
        writeln!(f, "{}", line).expect("write");
    }
    if let Some(d) = &a.dump {
        std::fs::create_dir_all(d).expect("dump dir");
        for (name, text) in &all.dumps {
            std::fs::write(format!("{}/{}.json", d, name), text).expect("dump");
        }
    }
}
