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
//! D), `swW` (`seenweight` W), `opggW` (`opggweight` W); 14 Dec 2026: `covT`, `cfF` (`cover`, `coverfloor`), `chT`,
//! `cbB` (`choices`, `choicebeta`), `boL`, `bkK`, `baA`, `biN`, `bmN`, `bfN`, `bcN` (`backoff`: L, k, alpha,
//! items, moves, fresh, cap), `lwX`, `pwX` (`ladderweight`, `plainweight`), `fit` (the source weights fitted per
//! day, `CG_ACC_FIT`), `modelE` (the trained predictor's factor to the power E, `CG_ACC_MODEL`), `wN`. Phase 3: `mionlyE` (the
//! predictor's item over the table's, the item only), and `ev` rows in the export (`export_evidence`). A field
//! `ess` per decision: the worlds' effective sample size. `CG_ACC_EXPORT`: the rows the fit and the predictor
//! read (the pool's teams, per battle its six and lead, per seen member its truth and the day's sources'
//! counts of it, per decision what each member had shown). Battles `CG_ACC_FROM`..`CG_ACC_TO` of the sorted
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
    /// `ladderweight` (`lwX`) and `plainweight` (`pwX`)
    ladder: Option<f64>,
    plain: Option<f64>,
    /// `backoff` (`boL`, with `bkK`, `baA`, `biN`, `bmN`, `bcN`)
    backoff: Option<env::sets::Backoff>,
    /// the source weights fitted per day (`fit`: `CG_ACC_FIT`)
    fit: bool,
    /// the trained predictor's factor on the candidates, to this power (`modelE`: `CG_ACC_MODEL`)
    model: Option<f64>,
    /// `mratioE`: the predictor's probabilities over the table's own shares for the species (item, ability,
    /// each move's odds), to the power E: the table's marginals replaced by the predictor's
    mratio: Option<f64>,
    /// `mitemE`: `mratio` on the item and ability only
    mitem: bool,
    /// `mionlyE` (phase 3): `mratio` on the item only
    mionly: bool,
    /// `sharpE`: each candidate's count share to the power E (a control: the table sharpened, nothing learnt)
    sharp: Option<f64>,
}

fn bo(c: &mut Conf) -> &mut env::sets::Backoff {
    c.backoff.get_or_insert_with(env::sets::Backoff::default)
}

fn conf(name: &str) -> Conf {
    let mut c = Conf { name: name.to_string(), leaky: false, seenweight: 5.0, teammates: 0.0, decay: 0.0, opgg: None, checks: Checks::default(), worlds: None, ladder: None, plain: None, backoff: None, fit: false, model: None, mratio: None, mitem: false, mionly: false, sharp: None };
    for t in name.split('+') {
        let num = |p: &str| t[p.len()..].parse::<f64>().unwrap_or_else(|_| panic!("config token {:?}", t));
        match t {
            "base" => {}
            "leaky" => c.leaky = true,
            "arch" => c.checks.archetype = true,
            "lik" => c.checks.likelihood = true,
            "fit" => c.fit = true,
            _ if t.starts_with("cov") => c.checks.cover = num("cov"),
            _ if t.starts_with("cf") => c.checks.coverfloor = num("cf"),
            _ if t.starts_with("ch") => c.checks.choices = num("ch"),
            _ if t.starts_with("cb") => c.checks.choicebeta = num("cb"),
            _ if t.starts_with("bo") => bo(&mut c).lambda = num("bo"),
            _ if t.starts_with("bk") => bo(&mut c).k = num("bk"),
            _ if t.starts_with("ba") => bo(&mut c).alpha = num("ba"),
            _ if t.starts_with("bi") => bo(&mut c).items = num("bi") as usize,
            _ if t.starts_with("bm") => bo(&mut c).moves = num("bm") as usize,
            _ if t.starts_with("bc") => bo(&mut c).cap = num("bc") as usize,
            _ if t.starts_with("bf") => bo(&mut c).fresh = num("bf") as usize,
            _ if t.starts_with("lw") => c.ladder = Some(num("lw")),
            _ if t.starts_with("pw") => c.plain = Some(num("pw")),
            _ if t.starts_with("model") => c.model = Some(num("model")),
            _ if t.starts_with("mratio") => c.mratio = Some(num("mratio")),
            _ if t.starts_with("mionly") => {
                c.mratio = Some(num("mionly"));
                c.mitem = true;
                c.mionly = true;
            }
            _ if t.starts_with("mitem") => {
                c.mratio = Some(num("mitem"));
                c.mitem = true;
            }
            _ if t.starts_with("sharp") => c.sharp = Some(num("sharp")),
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
/// `ess`: per decision (n), the effective sample size of the worlds' weights (sum p: (sum w)^2 / sum w^2) and
/// that over the worlds' number (sum log score).
const FIELDS: [&str; 10] = ["item", "ability", "move", "brought", "item0_absent", "item0_excluded", "item0_undrawn", "move0_absent", "move0_other", "ess"];
const NF: usize = FIELDS.len();

/// The trained predictor's output for one opposing member at one decision (`CG_ACC_MODEL`): per item,
/// ability and move id its probability.
#[derive(Default)]
struct Pred {
    item: HashMap<u16, f64>,
    ability: HashMap<u16, f64>,
    moves: HashMap<u16, f64>,
}

fn read_model(path: &str) -> HashMap<(usize, usize, u8), Pred> {
    let mut out = HashMap::new();
    for line in std::fs::read_to_string(path).unwrap().lines() {
        let Ok(j) = Json::parse(line) else { continue };
        let num = |k: &str| j.get(k).and_then(|x| x.as_f64()).unwrap() as usize;
        let map = |k: &str| -> HashMap<u16, f64> {
            match j.get(k) {
                Some(Json::Obj(o)) => o.iter().filter_map(|(id, p)| Some((id.parse::<u16>().ok()?, p.as_f64()?))).collect(),
                _ => HashMap::new(),
            }
        };
        out.insert((num("b"), num("d"), num("s") as u8), Pred { item: map("item"), ability: map("ab"), moves: map("mv") });
    }
    out
}

/// The predictor's factor on build `c` (to the power `e`): its item's and ability's probabilities, and per
/// move its odds, each at least 0.001 (a field the predictor does not give: 1).
fn model_factor(p: &Pred, c: &cg_engine::sim::MonSpec, e: f64) -> f64 {
    model_factor_with(p, c, e, true)
}

/// `model_factor`, the moves left out unless `moves`.
fn model_factor_with(p: &Pred, c: &cg_engine::sim::MonSpec, e: f64, moves: bool) -> f64 {
    let fl = |x: f64| x.max(1e-3);
    let mut f = 1.0;
    if !p.item.is_empty() {
        f *= fl(p.item.get(&c.item.0).copied().unwrap_or(0.0));
    }
    if !p.ability.is_empty() {
        f *= fl(p.ability.get(&c.ability.0).copied().unwrap_or(0.0));
    }
    if moves && !p.moves.is_empty() {
        for m in &c.moves[..(c.nmoves as usize).min(4)] {
            let q = p.moves.get(&m.0).copied().unwrap_or(0.0).clamp(1e-3, 0.999);
            f *= q / (1.0 - q);
        }
    }
    f.powf(e)
}

/// The table's own shares for one species' candidates `cs` in the predictor's form (item, ability, each move's
/// share of the builds).
fn table_marginals(cs: &[env::sets::Cand]) -> Pred {
    let mut p = Pred::default();
    let n: f64 = cs.iter().map(|c| c.count as f64).sum();
    if n <= 0.0 {
        return p;
    }
    for c in cs {
        let x = c.count as f64 / n;
        *p.item.entry(c.spec.item.0).or_default() += x;
        *p.ability.entry(c.spec.ability.0).or_default() += x;
        for m in &c.spec.moves[..(c.spec.nmoves as usize).min(4)] {
            *p.moves.entry(m.0).or_default() += x;
        }
    }
    p
}

/// The source weights fitted per day (`CG_ACC_FIT`): day, ladder team, sighting, op.gg, plain, and the
/// shrinkage k (`backoff`'s per-species L; 0: none).
fn read_fit(path: &str) -> HashMap<i64, [f64; 5]> {
    let mut out = HashMap::new();
    for line in std::fs::read_to_string(path).unwrap().lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let f: Vec<f64> = line.split('\t').take(6).map(|x| x.trim().parse::<f64>().unwrap()).collect();
        out.insert(f[0] as i64, [f[1], f[2], f[3], f[4], f.get(5).copied().unwrap_or(0.0)]);
    }
    out
}

fn stage(turn: u16) -> usize {
    match turn {
        0..=3 => 0,
        4..=8 => 1,
        _ => 2,
    }
}

/// The day's tables of one source each (the time split before `day`), for the fit of the source weights:
/// ladder teams' own counts, their live sightings, op.gg teams, CG's plain teams; then the live mix.
fn source_tables(pool: &env::teams::TeamPool, day: Option<i64>) -> Vec<BuildTable> {
    let f = env::teams::DateFilter::default();
    let w = |l: f64, o: f64, p: f64| Weigh { before: day, ladder: Some(l), opgg: Some(o), plain: Some(p), ..Weigh::default() };
    vec![
        BuildTable::of_pool_weighed(&pool.teams, &pool.dates, &pool.sets, &f, 0.0, &w(1.0, 0.0, 0.0)),
        BuildTable::of_pool_weighed(&pool.teams, &pool.dates, &pool.sets, &f, 1.0, &w(0.0, 0.0, 0.0)),
        BuildTable::of_pool_weighed(&pool.teams, &pool.dates, &pool.sets, &f, 0.0, &w(0.0, 1.0, 0.0)),
        BuildTable::of_pool_weighed(&pool.teams, &pool.dates, &pool.sets, &f, 0.0, &w(0.0, 0.0, 1.0)),
        BuildTable::of_pool_weighed(&pool.teams, &pool.dates, &pool.sets, &f, 5.0, &Weigh { before: day, ..Weigh::default() }),
    ]
}

fn ids<T: Copy>(v: &[T], f: impl Fn(T) -> u16) -> String {
    v.iter().map(|x| f(*x).to_string()).collect::<Vec<_>>().join(",")
}

/// The pool's teams for the predictor: index, its first day met (or dated; -1 none), kind, and per member
/// species:item:ability:moves.
fn export_pool(e: &mut dyn Write, pool: &env::teams::TeamPool) {
    for (i, team) in pool.teams.iter().enumerate() {
        let ts = pool.sets.get(i);
        let tday = pool.dates.get(i).cloned().flatten().and_then(|d| env::teams::day_of(&d));
        let first = ts.and_then(|t| t.sightings.iter().filter_map(|s| s.0).min()).or(tday).unwrap_or(-1);
        let kind = match ts {
            Some(t) if t.ladder => "ladder",
            Some(t) if t.weight.is_some() => "opgg",
            _ => "plain",
        };
        let mons: Vec<String> = team.iter().map(|m| format!("{}:{}:{}:{}", m.species.0, m.item.0, m.ability.0, ids(&m.moves[..(m.nmoves as usize).min(4)], |x: MoveId| x.0))).collect();
        writeln!(e, "team\t{}\t{}\t{}\t{}", i, first, kind, mons.join(" ")).unwrap();
    }
}

/// Per seen member of a battle, its truth (for the predictor) and, per item, ability and move it showed, the
/// day's sources' counts of it and of the species (in teams), and its share among all species' builds of the
/// live mix (the fit of the source weights).
fn export_truth(e: &mut dyn Write, bi: usize, day: Option<i64>, end: &Battle, truth: &[Truth], seen_end: &[bool], tabs: &[BuildTable]) {
    let opp = &end.sides[1];
    let six: Vec<u16> = opp.team.iter().map(|m| m.preview.or(m.species).map_or(0, |s| s.0)).collect();
    let lead = opp.team.iter().position(|m| m.was_lead).map_or(-1, |x| x as i64);
    writeln!(e, "battle\t{}\t{}\t{}\t{}", bi, day.unwrap_or(-1), ids(&six, |x| x), lead).unwrap();
    let unit = |t: &BuildTable| if t.info.scaled { env::sets::SCALE } else { 1.0 };
    // the live mix over all species: item shares, move shares of builds
    let all = &tabs[4];
    let (mut gi, mut gm, mut gn): (HashMap<u16, f64>, HashMap<u16, f64>, f64) = (HashMap::new(), HashMap::new(), 0.0);
    for v in &all.by {
        for c in v {
            *gi.entry(c.spec.item.0).or_default() += c.count as f64;
            for m in &c.spec.moves[..(c.spec.nmoves as usize).min(4)] {
                *gm.entry(m.0).or_default() += c.count as f64;
            }
            gn += c.count as f64;
        }
    }
    for i in 0..6 {
        if !seen_end[i] {
            continue;
        }
        let m = &opp.team[i];
        let Some(sp) = m.species.or(m.preview) else { continue };
        let tr = &truth[i];
        writeln!(e, "truth\t{}\t{}\t{}\t{}\t{}\t{}\t{}", bi, day.unwrap_or(-1), i, sp.0, tr.item.map_or(0, |x| x.0), tr.ability.map_or(0, |x| x.0), ids(&tr.moves, |x: MoveId| x.0)).unwrap();
        let mut rows: Vec<(&str, u16)> = Vec::new();
        if let Some(it) = tr.item {
            rows.push(("item", it.0));
        }
        if let Some(ab) = tr.ability {
            rows.push(("ability", ab.0));
        }
        for mv in &tr.moves {
            rows.push(("move", mv.0));
        }
        let nab = sp.data().abilities.iter().filter(|a| a.0 != 0).count().max(1) as f64;
        for (field, x) in rows {
            let mut line = format!("obs\t{}\t{}\t{}\t{}\t{}\t{}", bi, day.unwrap_or(-1), i, field, sp.0, x);
            for t in tabs {
                let cs = t.get(sp);
                let u = unit(t);
                let n: f64 = cs.iter().map(|c| c.count as f64).sum::<f64>() / u;
                let hit: f64 = cs
                    .iter()
                    .filter(|c| match field {
                        "item" => c.spec.item.0 == x,
                        "ability" => c.spec.ability.0 == x,
                        _ => c.spec.moves[..(c.spec.nmoves as usize).min(4)].iter().any(|m| m.0 == x),
                    })
                    .map(|c| c.count as f64)
                    .sum::<f64>()
                    / u;
                line.push_str(&format!("\t{:.4}\t{:.4}", hit, n));
            }
            let g = match field {
                "item" => gi.get(&x).copied().unwrap_or(0.0) / gn.max(1.0),
                "ability" => 1.0 / nab,
                _ => gm.get(&x).copied().unwrap_or(0.0) / gn.max(1.0),
            };
            line.push_str(&format!("\t{:.6}", g));
            writeln!(e, "{}", line).unwrap();
        }
    }
}

/// One decision's rows for the predictor: per member seen by the end, what it had shown then.
fn export_decision(e: &mut dyn Write, bi: usize, di: usize, day: Option<i64>, b: &Battle, truth: &[Truth], seen_end: &[bool]) {
    let opp = &b.sides[1];
    for i in 0..6 {
        if !seen_end[i] {
            continue;
        }
        let m = &opp.team[i];
        let Some(sp) = m.species.or(m.preview) else { continue };
        let _ = truth;
        writeln!(e, "dec\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}", bi, di, day.unwrap_or(-1), b.turn, i, sp.0, m.seen as u8, shown_item(m).map_or(0, |x| x.0), shown_ability(m).map_or(0, |x| x.0), ids(&shown_moves(m), |x: MoveId| x.0)).unwrap();
    }
}

/// Phase 3 (build predictors): one decision's evidence per member seen by the end, as numbers a live decision
/// has (`ev` rows): our species on the field, its fact bits, Mega Evolved, HP percent, entries, the damage facts
/// against the time-split table's most common build (`ref`) and that build without its item, as mean ln of the
/// HP taken over the estimate's mid roll (their hits, our hits on it) and their counts, and the speed bounds:
/// the most ln(our speed / theirs with neutral nature and no points, in the fact's context) among the turns it
/// moved first, the least among those it moved second, their counts, and ln of its fastest raw speed over that
/// one (+Spe nature, 32 points).
fn export_evidence(e: &mut dyn Write, bi: usize, di: usize, b: &Battle, seen_end: &[bool], tab: &BuildTable) {
    let opp = &b.sides[1];
    let ours = b.active(Side::Own).map_or(0, |w| b.mon(w).form.or(b.mon(w).species).unwrap_or(b.sets[w.slot as usize].species).0);
    for i in 0..6 {
        if !seen_end[i] {
            continue;
        }
        let m = &opp.team[i];
        let Some(sp) = m.species.or(m.preview) else { continue };
        let mega = m.form.map_or(false, |f| f.data().is_mega) as u8;
        // damage
        let (mut dt, mut nt, mut du, mut nu, mut dt0, mut du0) = (0.0f64, 0u32, 0.0f64, 0u32, 0.0f64, 0.0f64);
        if let Some(c) = tab.get(sp).first() {
            let mut c0 = c.spec;
            c0.item = ItemId::NONE;
            for f in b.damage.of(i) {
                let (Some(r), r0) = (env::damage::range(b, f, i as u8, &c.spec), env::damage::range(b, f, i as u8, &c0)) else { continue };
                let obs = |r: (u32, u32, i64, Option<i64>)| -> Option<f64> {
                    let mid = (r.0 as f64 + r.1 as f64) / 2.0;
                    let o = r.3.map_or(r.2 as f64, |hi| (r.2 + hi) as f64 / 2.0);
                    (mid > 0.0 && o > 0.0).then(|| (o / mid).ln().clamp(-3.0, 3.0))
                };
                let Some(x) = obs(r) else { continue };
                let x0 = r0.and_then(obs).unwrap_or(x);
                if f.by_them {
                    dt += x;
                    dt0 += x0;
                    nt += 1;
                } else {
                    du += x;
                    du0 += x0;
                    nu += 1;
                }
            }
        }
        // speed
        let base = sp.data().base_stats[5] as f64;
        let raw0 = (base + 20.0).floor();
        let rmax = ((base + 52.0) * 1.1).floor();
        let (mut lo, mut hi, mut nlo, mut nhi) = (f64::NEG_INFINITY, f64::INFINITY, 0u32, 0u32);
        for f in b.speed.of_with(i, true) {
            let x = battle::speed::SpeedIn { raw: raw0 as u16, stage: f.stage, ability: AbilityId::NONE, item: ItemId::NONE, status: f.status, weather: f.weather, terrain: f.terrain, tailwind: f.flags & battle::speed::ff::TAILWIND != 0, slow_start: false, unburden: false, booster: false };
            let s0 = battle::speed::speed(&x).max(1) as f64;
            let r = (f.ours.max(1) as f64 / s0).ln();
            if f.first {
                lo = lo.max(r);
                nlo += 1;
            } else {
                hi = hi.min(r);
                nhi += 1;
            }
        }
        let num = |x: f64| if x.is_finite() { format!("{:.4}", x) } else { "nan".into() };
        let mean = |s: f64, n: u32| if n > 0 { format!("{:.4}", s / n as f64) } else { "nan".into() };
        writeln!(
            e,
            "ev\t{}\t{}\t{}\t{}\t{}\t{}\t{:.1}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.4}",
            bi, di, i, ours, b.facts.mons[i], mega, m.hp, m.entries, mean(dt, nt), mean(dt0, nt), nt, mean(du, nu), mean(du0, nu), nu, num(lo), num(hi), nlo, nhi, (rmax / raw0).ln()
        )
        .unwrap();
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
    let mut totals: Vec<[[Acc; 3]; NF]> = vec![[[Acc::default(); 3]; NF]; confs.len()];
    let fits = std::env::var("CG_ACC_FIT").ok().map(|p| read_fit(&p));
    let preds = std::env::var("CG_ACC_MODEL").ok().map(|p| read_model(&p));
    // the predictor's training rows and the sources' counts of the truth (`export`)
    let mut export: Option<Box<dyn Write>> = std::env::var("CG_ACC_EXPORT").ok().map(|p| Box::new(std::io::BufWriter::new(std::fs::OpenOptions::new().create(true).append(true).open(p).unwrap())) as Box<dyn Write>);
    if let Some(e) = export.as_mut() {
        if from == 0 {
            export_pool(e.as_mut(), &pool);
        }
    }
    let mut src_tables: HashMap<Option<i64>, Arc<Vec<BuildTable>>> = HashMap::new();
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
        let mut sums: Vec<[[Acc; 3]; NF]> = vec![[[Acc::default(); 3]; NF]; confs.len()];
        // the tables
        let mut tabs: Vec<Arc<BuildTable>> = Vec::with_capacity(confs.len());
        for (ci, c) in confs.iter().enumerate() {
            let mut w = Weigh { before: if c.leaky { None } else { day }, day: if c.decay > 0.0 { day } else { None }, decay: c.decay, teammates: c.teammates, preview: if c.teammates > 0.0 { preview.clone() } else { Vec::new() }, opgg: c.opgg, ladder: c.ladder, plain: c.plain, backoff: c.backoff };
            let mut sw = c.seenweight;
            if c.fit {
                // the weights fitted on the days before this one (none fitted: the live ones)
                if let Some(f) = day.and_then(|d| fits.as_ref().unwrap().get(&d)) {
                    w.ladder = Some(f[0]);
                    sw = f[1];
                    w.opgg = Some(f[2]);
                    w.plain = Some(f[3]);
                    if f[4] > 0.0 {
                        if let Some(b) = w.backoff.as_mut() {
                            b.k = f[4];
                        }
                    }
                }
            }
            let key = (ci, if c.teammates > 0.0 { Some(-(bi as i64) - 1) } else { day });
            let t0 = std::time::Instant::now();
            let t = tables.entry(key).or_insert_with(|| Arc::new(BuildTable::of_pool_weighed(&pool.teams, &pool.dates, &pool.sets, &env::teams::DateFilter::default(), sw, &w))).clone();
            table_us[ci] += t0.elapsed().as_micros();
            tabs.push(t);
        }
        tables.retain(|k, _| k.1.map_or(true, |d| d >= 0));
        if let Some(e) = export.as_mut() {
            let tabs = src_tables.entry(day).or_insert_with(|| Arc::new(source_tables(&pool, day))).clone();
            export_truth(e.as_mut(), bi, day, &end, &truth, &seen_end, &tabs);
        }
        // the decisions
        let mut bld = Builder::new();
        let mut di = 0usize;
        for (x, is_turn) in &ins {
            bld.apply(x);
            if !*is_turn {
                continue;
            }
            let b = &bld.battle;
            decisions += 1;
            di += 1;
            let st = stage(b.turn);
            let key = env::teams::mix(b.key, 0);
            if let Some(e) = export.as_mut() {
                export_decision(e.as_mut(), bi, di - 1, day, b, &truth, &seen_end);
                let st = src_tables.get(&day).unwrap().clone();
                export_evidence(e.as_mut(), bi, di - 1, b, &seen_end, &st[4]);
            }
            for (ci, c) in confs.iter().enumerate() {
                let t0 = std::time::Instant::now();
                let n_w = c.worlds.unwrap_or(n_worlds);
                let tab = &tabs[ci];
                let cands_of = |slot: u8| -> &[env::sets::Cand] { b.sides[1].team[slot as usize].species.or(b.sides[1].team[slot as usize].preview).map_or(&[][..], |sp| tab.get(sp)) };
                let ws = if let (Some(e), Some(pr)) = (c.model, preds.as_ref()) {
                    let f = |slot: u8, spec: &cg_engine::sim::MonSpec| pr.get(&(bi, di - 1, slot)).map_or(1.0, |p| model_factor(p, spec, e));
                    env::lookahead::opponent_worlds_scaled(b, 2, tab, n_w, rates.as_deref(), key, c.checks, Some(&f))
                } else if let (Some(e), Some(pr)) = (c.mratio, preds.as_ref()) {
                    let margs: Vec<Option<Pred>> = (0..6u8).map(|i| pr.get(&(bi, di - 1, i)).map(|_| table_marginals(cands_of(i)))).collect();
                    let f = |slot: u8, spec: &cg_engine::sim::MonSpec| match (pr.get(&(bi, di - 1, slot)), &margs[slot as usize]) {
                        (Some(p), Some(t)) if c.mionly => {
                            let fl = |x: Option<&f64>| x.copied().unwrap_or(0.0).max(1e-3);
                            if p.item.is_empty() || t.item.is_empty() { 1.0 } else { (fl(p.item.get(&spec.item.0)) / fl(t.item.get(&spec.item.0))).powf(e) }
                        }
                        (Some(p), Some(t)) => model_factor_with(p, spec, e, !c.mitem) / model_factor_with(t, spec, e, !c.mitem),
                        _ => 1.0,
                    };
                    env::lookahead::opponent_worlds_scaled(b, 2, tab, n_w, rates.as_deref(), key, c.checks, Some(&f))
                } else if let Some(e) = c.sharp {
                    let tot: Vec<f64> = (0..6u8).map(|i| cands_of(i).iter().map(|x| x.count as f64).sum()).collect();
                    let f = |slot: u8, spec: &cg_engine::sim::MonSpec| match cands_of(slot).iter().find(|x| x.spec == *spec) {
                        Some(x) => (x.count as f64 / tot[slot as usize]).powf(e),
                        None => 1.0,
                    };
                    env::lookahead::opponent_worlds_scaled(b, 2, tab, n_w, rates.as_deref(), key, c.checks, Some(&f))
                } else {
                    env::lookahead::opponent_worlds_with(b, 2, tab, n_w, rates.as_deref(), key, c.checks)
                };
                let free = env::from_battle::items_may_move(b);
                world_us[ci] += t0.elapsed().as_micros();
                let total: f64 = ws.iter().map(|w| w.weight).sum();
                if total <= 0.0 {
                    continue;
                }
                let sq: f64 = ws.iter().map(|w| w.weight * w.weight).sum();
                let ess = total * total / sq;
                let a = &mut sums[ci][9][st];
                a.n += 1;
                a.p += ess;
                a.log += ess / ws.len() as f64;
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
