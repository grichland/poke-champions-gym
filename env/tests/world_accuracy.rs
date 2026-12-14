//! World accuracy (14 Dec 2026, bench/results/2026-12-14-world-accuracy.md): how much weight `lookahead`'s
//! worlds put on what the opponent turned out to hold. pcsa's live battles are replayed from its logs
//! (`<runs>/<run>/battle-<n>/cg-messages.jsonl`, as `world_quality.rs`'s `audit_pcsa_runs` reads them): once to
//! the end for what the battle revealed of each opposing member (brought, item, ability, moves; a Mega
//! Evolution counts as its stone), then again, building the worlds at every turn decision and scoring each
//! field not yet revealed there but revealed by the end: the worlds' weight (among those holding the member)
//! on the true item, on the true ability, on each move revealed later (one sample per move), and for each
//! preview member not yet seen, the weight of the worlds whose three hold it against whether it was brought
//! (battles whose three were all seen). Per sample: p, -ln max(p, 1e-3), p = 0, (p - y)^2 for brought.
//!
//! The table is built per battle with the time split (`sets::Weigh::before`: plain teams kept, a dated team
//! only when one of its recorded battles, or its date, is on an earlier day than the battle's, its sightings
//! of earlier days only), as are the options' tables; `leaky` uses the full pool. Configurations
//! (`CG_ACC_CONFIGS`, comma-separated; each a `+`-joined list of tokens): `base` (time split, the live
//! settings), `leaky`, `arch` (`archetype`), `lik` (`likelihood`), `tmW` (`teammates` W), `decD` (`decay`
//! D), `swW` (`seenweight` W), `opggW` (`opggweight` W). Battles `CG_ACC_FROM`..`CG_ACC_TO` of the sorted
//! list (to split the run); one line per battle, configuration, field and stage to `CG_ACC_OUT` (tab
//! separated: config, battle index, field, stage, n, sum p, sum log score, zeros, sum Brier), then per
//! configuration the decisions and microseconds building the worlds, and building tables. Run (ignored by
//! default, skipped without `CG_PCSA_RUNS`):
//!
//! ```text
//! source tools/build/env.sh
//! CG_PCSA_RUNS=.../pcsa/output/runs CG_ACC_BRINGS=.../pcsa/assets/sets/lookahead_brings.json \
//! CG_ACC_OUT=acc.tsv CG_ACC_FROM=0 CG_ACC_TO=200 cargo test --offline --release -p env --test world_accuracy \
//! -- --ignored --nocapture
//! ```

use battle::json::Json;
use battle::*;
use cg_engine::sim::data::*;
use env::sets::{BuildTable, Weigh};
use env::worlds::Checks;
use std::collections::HashMap;
use std::io::Write;
use std::sync::Arc;

/// One configuration: the table's weighting and the worlds' checks.
#[derive(Clone, Debug)]
struct Conf {
    name: String,
    leaky: bool,
    seenweight: f64,
    teammates: f64,
    decay: f64,
    opgg: Option<f64>,
    checks: Checks,
    /// worlds (`wN`; None: `CG_ACC_WORLDS`, else 16)
    worlds: Option<usize>,
}

fn conf(name: &str) -> Conf {
    let mut c = Conf { name: name.to_string(), leaky: false, seenweight: 5.0, teammates: 0.0, decay: 0.0, opgg: None, checks: Checks::default(), worlds: None };
    for t in name.split('+') {
        let num = |p: &str| t[p.len()..].parse::<f64>().unwrap_or_else(|_| panic!("config token {:?}", t));
        match t {
            "base" => {}
            "leaky" => c.leaky = true,
            "arch" => c.checks.archetype = true,
            "lik" => c.checks.likelihood = true,
            _ if t.starts_with("tm") => c.teammates = num("tm"),
            _ if t.starts_with("dec") => c.decay = num("dec"),
            _ if t.starts_with("sw") => c.seenweight = num("sw"),
            _ if t.starts_with("opgg") => c.opgg = Some(num("opgg")),
            _ if t.starts_with('w') => c.worlds = Some(num("w") as usize),
            _ => panic!("config token {:?}", t),
        }
    }
    c
}

/// What the battle revealed by its end about one opposing member.
#[derive(Clone, Debug, Default)]
struct Truth {
    item: Option<ItemId>,
    ability: Option<AbilityId>,
    moves: Vec<MoveId>,
}

fn shown_item(m: &MonState) -> Option<ItemId> {
    if let Some(stone) = m.form.filter(|f| f.data().is_mega).and_then(|f| f.data().mega_stone) {
        return Some(stone);
    }
    match m.item {
        ItemState::Held(i) | ItemState::Gone(Some(i)) => Some(i),
        _ => None,
    }
}

fn shown_ability(m: &MonState) -> Option<AbilityId> {
    m.base_ability.or(m.ability).filter(|a| !m.form.map_or(false, |f| f.data().is_mega && f.data().abilities.contains(a)))
}

fn shown_moves(m: &MonState) -> Vec<MoveId> {
    m.moves.iter().flatten().copied().filter(|x| *x != moves::STRUGGLE).collect()
}

/// The messages of one battle as Builder inputs, and whether each is a turn decision request.
fn inputs(path: &std::path::Path) -> Vec<(Input, bool)> {
    let mut out = Vec::new();
    for line in std::fs::read_to_string(path).unwrap().lines() {
        let Ok(e) = Json::parse(line) else { continue };
        let Some(m) = e.get("message") else { continue };
        match e.get("dir").and_then(|d| d.as_str()) {
            Some("received") => {
                if let Some(p) = m.get("picks") {
                    let mut o = Json::obj();
                    o.set("picks", p.clone());
                    if let Ok(p) = Picks::from_json(&o) {
                        out.push((Input::Picks(p), false));
                    }
                }
            }
            Some("sent") => {
                let Ok(msg) = Message::from_json(m) else { continue };
                let t = matches!(msg.body, Body::DecisionRequest { kind: ReqKind::Turn, .. });
                out.push((Input::Msg(msg), t));
            }
            _ => {}
        }
    }
    out
}

/// The battle's day (days from 1970-01-01): its battle_id.json (`YYYYMMDDTHHMMSS-...`), else the run folder's
/// name (`YYYYMMDD-...`).
fn battle_day(dir: &std::path::Path) -> Option<i64> {
    let ymd = |s: &str| -> Option<i64> {
        let d = s.get(0..8)?;
        Some(env::teams::days_from_civil(d[0..4].parse().ok()?, d[4..6].parse().ok()?, d[6..8].parse().ok()?))
    };
    if let Ok(t) = std::fs::read_to_string(dir.join("battle_id.json")) {
        if let Some(id) = Json::parse(&t).ok().and_then(|j| j.get("battle_id").and_then(|x| x.as_str()).map(|s| s.to_string())) {
            if let Some(d) = ymd(&id) {
                return Some(d);
            }
        }
    }
    ymd(&dir.parent()?.file_name()?.to_string_lossy())
}

/// Sums of one (configuration, battle, field, stage).
#[derive(Clone, Copy, Default)]
struct Acc {
    n: u64,
    p: f64,
    log: f64,
    zeros: u64,
    brier: f64,
}

impl Acc {
    fn add(&mut self, p: f64, brier: Option<f64>) {
        self.n += 1;
        self.p += p;
        self.log += -(p.max(1e-3)).ln();
        self.zeros += (p <= 0.0) as u64;
        self.brier += brier.unwrap_or(0.0);
    }
}

/// The fields scored, then why an item or move had p = 0: not in any build of the species' table, in some
/// but none that agrees with what was revealed at the decision, or in some that agree but drawn by no world.
const FIELDS: [&str; 9] = ["item", "ability", "move", "brought", "item0_absent", "item0_excluded", "item0_undrawn", "move0_absent", "move0_other"];

fn stage(turn: u16) -> usize {
    match turn {
        0..=3 => 0,
        4..=8 => 1,
        _ => 2,
    }
}

#[test]
#[ignore]
fn world_accuracy() {
    let Ok(root) = std::env::var("CG_PCSA_RUNS") else {
        println!("CG_PCSA_RUNS not set: nothing measured");
        return;
    };
    let rates = std::env::var("CG_ACC_BRINGS").ok().map(|p| env::worlds::rates_file(&p).unwrap());
    let confs: Vec<Conf> = std::env::var("CG_ACC_CONFIGS").unwrap_or_else(|_| "base,leaky".into()).split(',').filter(|s| !s.is_empty()).map(conf).collect();
    let n_worlds: usize = std::env::var("CG_ACC_WORLDS").ok().and_then(|x| x.parse().ok()).unwrap_or(16);
    let pool_text = std::fs::read_to_string(format!("{}/../python/champions_gym/data/teams.json", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let pool = env::teams::TeamPool::from_json(&pool_text).unwrap();
    let mut files: Vec<std::path::PathBuf> = Vec::new();
    for run in std::fs::read_dir(&root).unwrap().flatten() {
        for bat in std::fs::read_dir(run.path()).into_iter().flatten().flatten() {
            let f = bat.path().join("cg-messages.jsonl");
            if bat.file_name().to_string_lossy().starts_with("battle-") && f.exists() {
                files.push(f);
            }
        }
    }
    files.sort();
    let from: usize = std::env::var("CG_ACC_FROM").ok().and_then(|x| x.parse().ok()).unwrap_or(0);
    let to: usize = std::env::var("CG_ACC_TO").ok().and_then(|x| x.parse().ok()).unwrap_or(files.len()).min(files.len());
    let mut out: Box<dyn Write> = match std::env::var("CG_ACC_OUT") {
        Ok(p) => Box::new(std::fs::OpenOptions::new().create(true).append(true).open(p).unwrap()),
        Err(_) => Box::new(std::io::sink()),
    };
    // tables per (configuration, day), and per battle for `teammates`
    let mut tables: HashMap<(usize, Option<i64>), Arc<BuildTable>> = HashMap::new();
    let mut table_us = vec![0u128; confs.len()];
    let mut world_us = vec![0u128; confs.len()];
    let mut decisions = 0u64;
    let mut totals: Vec<[[Acc; 3]; 9]> = vec![[[Acc::default(); 3]; 9]; confs.len()];
    for (bi, path) in files.iter().enumerate().take(to).skip(from) {
        let ins = inputs(path);
        // the truth: replayed to the end
        let mut bld = Builder::new();
        for (x, _) in &ins {
            bld.apply(x);
        }
        let end = bld.battle;
        let free_end = env::from_battle::items_may_move(&end);
        let truth: Vec<Truth> = (0..6)
            .map(|i| {
                let m = &end.sides[1].team[i];
                Truth { item: if free_end { None } else { shown_item(m) }, ability: shown_ability(m), moves: shown_moves(m) }
            })
            .collect();
        let seen_end: Vec<bool> = (0..6).map(|i| end.sides[1].team[i].seen).collect();
        let three_known = seen_end.iter().filter(|&&s| s).count() == 3;
        let day = battle_day(path.parent().unwrap());
        let preview: Vec<SpeciesId> = end.sides[1].team.iter().filter_map(|m| m.preview.or(m.species)).collect();
        let mut sums: Vec<[[Acc; 3]; 9]> = vec![[[Acc::default(); 3]; 9]; confs.len()];
        // the tables
        let mut tabs: Vec<Arc<BuildTable>> = Vec::with_capacity(confs.len());
        for (ci, c) in confs.iter().enumerate() {
            let w = Weigh { before: if c.leaky { None } else { day }, day: if c.decay > 0.0 { day } else { None }, decay: c.decay, teammates: c.teammates, preview: if c.teammates > 0.0 { preview.clone() } else { Vec::new() }, opgg: c.opgg };
            let key = (ci, if c.teammates > 0.0 { Some(-(bi as i64) - 1) } else { day });
            let t0 = std::time::Instant::now();
            let t = tables.entry(key).or_insert_with(|| Arc::new(BuildTable::of_pool_weighed(&pool.teams, &pool.dates, &pool.sets, &env::teams::DateFilter::default(), c.seenweight, &w))).clone();
            table_us[ci] += t0.elapsed().as_micros();
            tabs.push(t);
        }
        tables.retain(|k, _| k.1.map_or(true, |d| d >= 0));
        // the decisions
        let mut bld = Builder::new();
        for (x, is_turn) in &ins {
            bld.apply(x);
            if !*is_turn {
                continue;
            }
            let b = &bld.battle;
            decisions += 1;
            let st = stage(b.turn);
            let key = env::teams::mix(b.key, 0);
            for (ci, c) in confs.iter().enumerate() {
                let t0 = std::time::Instant::now();
                let ws = env::lookahead::opponent_worlds_with(b, 2, &tabs[ci], c.worlds.unwrap_or(n_worlds), rates.as_deref(), key, c.checks);
                let free = env::from_battle::items_may_move(b);
                world_us[ci] += t0.elapsed().as_micros();
                let total: f64 = ws.iter().map(|w| w.weight).sum();
                if total <= 0.0 {
                    continue;
                }
                for i in 0..6usize {
                    let m = &b.sides[1].team[i];
                    let holding: Vec<(f64, &env::from_battle::OppGuess)> = ws.iter().filter_map(|w| w.members.iter().find(|x| x.slot as usize == i).map(|x| (w.weight, &x.guess))).collect();
                    let hw: f64 = holding.iter().map(|h| h.0).sum();
                    // brought: the preview members not yet seen
                    if three_known && !m.seen && (m.preview.is_some() || m.species.is_some()) {
                        let p = hw / total;
                        let y = seen_end[i];
                        let pt = if y { p } else { 1.0 - p };
                        sums[ci][3][st].add(pt, Some((p - y as u8 as f64).powi(2)));
                    }
                    if hw <= 0.0 || !seen_end[i] {
                        continue;
                    }
                    let tr = &truth[i];
                    if let Some(it) = tr.item.filter(|_| shown_item(m).is_none()) {
                        let p = holding.iter().filter(|h| h.1.item == Some(it)).map(|h| h.0).sum::<f64>() / hw;
                        sums[ci][0][st].add(p, None);
                        if p <= 0.0 {
                            let cs = m.species.or(m.preview).map_or(&[][..], |sp| tabs[ci].get(sp));
                            let with: Vec<_> = cs.iter().filter(|c| c.spec.item == it).collect();
                            let f = if with.is_empty() {
                                4
                            } else if with.iter().all(|c| env::worlds::excluded(m, 0, &c.spec, free).is_some()) {
                                5
                            } else {
                                6
                            };
                            sums[ci][f][st].add(0.0, None);
                        }
                    }
                    if let Some(ab) = tr.ability.filter(|_| shown_ability(m).is_none()) {
                        let p = holding.iter().filter(|h| h.1.ability == Some(ab)).map(|h| h.0).sum::<f64>() / hw;
                        sums[ci][1][st].add(p, None);
                    }
                    let now = shown_moves(m);
                    for mv in tr.moves.iter().filter(|x| !now.contains(x)) {
                        let p = holding.iter().filter(|h| h.1.moves.contains(mv)).map(|h| h.0).sum::<f64>() / hw;
                        sums[ci][2][st].add(p, None);
                        if p <= 0.0 {
                            let cs = m.species.or(m.preview).map_or(&[][..], |sp| tabs[ci].get(sp));
                            let absent = !cs.iter().any(|c| c.spec.moves[..c.spec.nmoves as usize].contains(mv));
                            sums[ci][if absent { 7 } else { 8 }][st].add(0.0, None);
                        }
                    }
                }
            }
        }
        for (ci, c) in confs.iter().enumerate() {
            for f in 0..FIELDS.len() {
                for s in 0..3 {
                    let a = sums[ci][f][s];
                    if a.n > 0 {
                        writeln!(out, "{}\t{}\t{}\t{}\t{}\t{:.6}\t{:.6}\t{}\t{:.6}", c.name, bi, FIELDS[f], s, a.n, a.p, a.log, a.zeros, a.brier).unwrap();
                        let t = &mut totals[ci][f][s];
                        t.n += a.n;
                        t.p += a.p;
                        t.log += a.log;
                        t.zeros += a.zeros;
                        t.brier += a.brier;
                    }
                }
            }
        }
    }
    for (ci, c) in confs.iter().enumerate() {
        writeln!(out, "#time\t{}\t{}\t{}\t{}\t{}", c.name, from, decisions, world_us[ci], table_us[ci]).unwrap();
        println!("{}: {} decisions, {:.2} ms per decision building the worlds, {} ms building tables", c.name, decisions, world_us[ci] as f64 / 1000.0 / decisions.max(1) as f64, table_us[ci] / 1000);
        for f in 0..FIELDS.len() {
            let mut a = Acc::default();
            for s in 0..3 {
                let t = totals[ci][f][s];
                a.n += t.n;
                a.p += t.p;
                a.log += t.log;
                a.zeros += t.zeros;
                a.brier += t.brier;
            }
            if a.n > 0 {
                println!("  {:8} n {:6}  mean p {:.3}  log {:.3}  p=0 {:.3}", FIELDS[f], a.n, a.p / a.n as f64, a.log / a.n as f64, a.zeros as f64 / a.n as f64);
            }
        }
    }
}

/// With every part of the weighting off, the weighed table is the plain table, count for count (the
/// options off change nothing).
#[test]
fn weighed_table_off_is_the_plain_table() {
    let text = std::fs::read_to_string(format!("{}/../python/champions_gym/data/teams.json", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let p = env::teams::TeamPool::from_json(&text).unwrap();
    let f = env::teams::DateFilter::default();
    for sw in [0.0, 1.0, 5.0] {
        let a = BuildTable::of_pool(&p.teams, &p.dates, &p.sets, &f, sw);
        let b = BuildTable::of_pool_weighed(&p.teams, &p.dates, &p.sets, &f, sw, &Weigh::default());
        assert_eq!(a.by, b.by, "seenweight {}", sw);
        assert_eq!(a.info, b.info);
    }
    // every recorded battle of the shipped pool's ladder teams has its day
    let n: usize = p.sets.iter().map(|s| s.sightings.len()).sum();
    assert!(n > 0 && p.sets.iter().all(|s| s.sightings.len() as u32 == s.battles && s.sightings.iter().all(|x| x.0.is_some())));
}
