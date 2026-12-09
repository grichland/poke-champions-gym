//! The sections FOURS, SLOTS and FIGURES, and the source `set` (a clean set read by the set reader) for
//! REVEALS, DRAW and the three. Engine games here are played through per-seat slots of `env::doubles` (their
//! own views and observations kept) and written with exact HP for both sides.

use super::*;
use env::doubles::open::DOpenBufs;
use env::doubles::replays::{read_set_dir, trace_lines};
use env::doubles::versions::fours::{Four, Rule};
use env::doubles::versions::slot::call::{assemble, cands_left, draw, orders, prepare, DVersions, Prepared, VersionTables, VersionsCall};
use env::doubles::versions::slot::compare::{column_name, differing, differing_columns, exempt_rule};
use env::doubles::versions::slot::{follow_steps, is_single_pair, replay};
use cg_engine::sim::options::build_mon_under;
use ingest::follow::track::AbNow;
use obs::doubles::layout::{R_MOVES, SLOT_W};
use players::doubles::layout::{N_TURN, SWITCH0};
use env::doubles::versions::slot::track::{kept_bytes, VersionCache, CACHE_BYTES};
use env::doubles::{layout, DConfig, DCounters, DCtx, DKind, DSlot, N_PAIRS};
use env::teams::TeamPool;
use ingest::build::EXEMPT_TABLE;
use obs::doubles::open::{check, DOpen, OpenEntries, ACTION, ARRAYS, ROW, ROW_IDS};
use players::doubles::view::DView;
use rig::json::Json;
use std::sync::Arc;

const SLOTS_MIN_ENGINE_GAMES: usize = 200;
const SLOTS_MIN_TURNS: usize = 1_000;
const SLOTS_MIN_REPLACES: usize = 100;
const SLOTS_MIN_SET_GAMES: usize = 500;
const FOURS_MIN_SET: usize = 1_500;
const FOURS_MIN_ENGINE: usize = 500;
const SET_REVEALS_MIN_GAMES: usize = 700;
/// Our seat's arrays that must not differ between versions (of `rows` and `row_ids`, our six rows only).
const SAME_ARRAYS: [&str; 7] = ["rows", "row_ids", "field", "pos_rows", "last", "last_ids", "context"];

/// One asked decision of an engine game as its own slot showed it.
struct EngDec {
    seat: u8,
    /// the decision's number among the reader's asked decisions of the seat
    k: usize,
    obs: Box<DOpen>,
    views: Box<[DView; 2]>,
    open_views: Box<[DView; 2]>,
    state: Box<State>,
    /// the engine steps traced before the decision, and the pair played
    at: usize,
    pair: u16,
}

/// One game, from either source.
struct Src {
    label: String,
    text: Vec<String>,
    lines: Vec<Line>,
    read: [Picks; 2],
    steps: Vec<Step>,
    sheets: [[MonSpec; 6]; 2],
    /// engine games: the picks as played (leads first, each pair ascending)
    picks: Option<[[u8; 4]; 2]>,
    eng: Vec<EngDec>,
}

/// One run's counts: must be 0 (`fail`), reported (`rep`), units, figures (`vals`); examples by kind.
#[derive(Default)]
struct Tally {
    games: usize,
    left: BTreeMap<String, usize>,
    fail: BTreeMap<String, usize>,
    rep: BTreeMap<String, f64>,
    units: BTreeMap<String, usize>,
    vals: BTreeMap<String, Vec<f64>>,
    ex: BTreeMap<String, Vec<String>>,
    reveals: RevealCounts,
    reveal_kinds: BTreeMap<&'static str, usize>,
    draw: Vec<DrawV>,
}

impl Tally {
    fn zero(&mut self, k: &str) {
        self.fail.entry(k.to_string()).or_default();
    }
    fn fail(&mut self, k: &str, unit: String, max: usize) {
        *self.fail.entry(k.to_string()).or_default() += 1;
        let e = self.ex.entry(k.to_string()).or_default();
        if e.len() < max {
            e.push(unit);
        }
    }
    fn rep(&mut self, k: impl Into<String>, x: f64) {
        *self.rep.entry(k.into()).or_default() += x;
    }
    fn unit(&mut self, k: &str) {
        *self.units.entry(k.to_string()).or_default() += 1;
    }
    fn val(&mut self, k: impl Into<String>, x: f64) {
        self.vals.entry(k.into()).or_default().push(x);
    }
    fn merge(&mut self, o: Tally, max: usize) {
        self.games += o.games;
        for (k, v) in o.left {
            *self.left.entry(k).or_default() += v;
        }
        for (k, v) in o.fail {
            *self.fail.entry(k).or_default() += v;
        }
        for (k, v) in o.rep {
            *self.rep.entry(k).or_default() += v;
        }
        for (k, v) in o.units {
            *self.units.entry(k).or_default() += v;
        }
        for (k, v) in o.vals {
            self.vals.entry(k).or_default().extend(v);
        }
        for (k, v) in o.ex {
            let e = self.ex.entry(k).or_default();
            e.extend(v);
            e.sort();
            e.truncate(max);
        }
        self.reveals.merge(o.reveals, max);
        for (k, v) in o.reveal_kinds {
            *self.reveal_kinds.entry(k).or_default() += v;
        }
        if self.draw.len() < o.draw.len() {
            self.draw.resize(o.draw.len(), DrawV::default());
        }
        for (a, b) in self.draw.iter_mut().zip(&o.draw) {
            a.merge(b);
        }
    }
}

fn head(e: &str) -> String {
    e.split(':').next().unwrap_or("").trim().to_string()
}

/// The reader's asked decisions of `seat` before step `step`.
fn asked_before(steps: &[Step], seat: usize, step: usize) -> usize {
    (1..step.min(steps.len())).filter(|&j| steps[j].decision.as_ref().is_some_and(|d| d.asked[seat])).count()
}

/// The reader's steps that ask `seat`, in order.
fn asked_steps(steps: &[Step], seat: usize) -> Vec<usize> {
    (1..steps.len()).filter(|&j| steps[j].decision.as_ref().is_some_and(|d| d.asked[seat])).collect()
}

fn bucket(turn: u32) -> &'static str {
    match turn {
        0..=1 => "1",
        2 => "2",
        3 => "3",
        4..=5 => "4-5",
        6..=8 => "6-8",
        _ => "9+",
    }
}

// --------------------------------------------------------------------------------------------- sources

/// Engine game `k`: random legal pairs through a per-seat slot, each asked decision kept, the game written
/// with exact HP and read back with the picks as played.
fn engine_src(teams: &[Vec<MonSpec>], seed: u64, k: usize) -> Result<Src, String> {
    let (ta, tb, p, gseed) = game_of(seed, k, teams.len());
    let picks = p.map(|x| [x[0].min(x[1]), x[0].max(x[1]), x[2].min(x[3]), x[2].max(x[3])]);
    let sheets: [[MonSpec; 6]; 2] = [teams[ta][..].try_into().unwrap(), teams[tb][..].try_into().unwrap()];
    if sheets.iter().any(|t| t.iter().any(|s| is_illusion_user(s.species))) {
        return Err("an Illusion user on a roster (refused by the reader)".into());
    }
    let cfg = DConfig { games: 1, seed: gseed, max_steps: STEP_CAP as u32, stop_on_unimplemented: true };
    let pool = TeamPool::default();
    let mut c = DCounters::default();
    let mut cx = DCtx { cfg: &cfg, pool: &pool, c: &mut c };
    let mut s = DSlot::seat_with_recorder(&mut cx, 0, sheets, [ta, tb], picks, gseed, ["random", "random"]).map_err(|_| "ended before any decision was asked".to_string())?;
    s.keep_end = true;
    let mut rng = Rng::new(gseed ^ 0x5851_f42d_4c95_7f2d);
    let mut eng = Vec::new();
    let mut at = Vec::new();
    let res = loop {
        let seat = s.pending.seat as usize;
        let m = layout::pair_mask(&s.truth[seat]);
        let legal: Vec<u16> = (0..N_PAIRS).filter(|&x| m[x]).map(|x| x as u16).collect();
        if legal.is_empty() {
            return Err("a seat with no legal pair".into());
        }
        let pair = legal[rng.below(legal.len())];
        let mut o = Box::<DOpen>::default();
        s.observe_open(seat, &mut o);
        let steps = s.trace.0.as_ref().map_or(0, |t| t.steps.len());
        let ov = s.open_views.as_ref().map(|b| (**b).clone()).ok_or("no open views")?;
        at.push(steps);
        eng.push(EngDec { seat: seat as u8, k: 0, obs: o, views: Box::new(s.views.clone()), open_views: Box::new(ov), state: Box::new(s.state.clone()), at: steps, pair });
        if let Some(r) = s.act_pair(&mut cx, pair) {
            break r;
        }
    };
    if res.truncated {
        return Err("truncated (the step cap or an engine problem)".into());
    }
    let trace = s.trace.0.take().ok_or("no trace")?;
    let text = trace_lines(&trace, [&sheets[0][..], &sheets[1][..]], picks, HpMode::Exact);
    let mut lines = Vec::with_capacity(text.len());
    for t in &text {
        lines.push(parse(t).map_err(|_| "a written line does not parse".to_string())?);
    }
    if let Some(r) = refusal(&lines) {
        return Err(format!("refused by the reader: {}", r.text()));
    }
    let read = infer_given(&lines, Some(&picks)).map_err(|r| format!("picks not read: {}", r.text()))?;
    let steps = follow(&lines, &read)?;
    for (e, &n) in eng.iter_mut().zip(&at) {
        e.k = asked_before(&steps, e.seat as usize, n + 1);
    }
    Ok(Src { label: format!("engine game {}", k), text, lines, read, steps, sheets, picks: Some(picks), eng })
}

/// The clean set read once: its games and its teams by index in the team list.
struct SetIn {
    games: Vec<ingest::game::Record>,
    teams: Vec<Option<[MonSpec; 6]>>,
    ruleset: Option<String>,
}

fn read_set(dir: &str) -> SetIn {
    let s = read_set_dir(std::path::Path::new(dir)).unwrap_or_else(|e| fail(&format!("set: {}", e)));
    let rs = match &s.ruleset {
        Some(name) => Some(Arc::new(Ruleset::load(name).unwrap_or_else(|e| fail(&format!("the set's ruleset: {}", e))))),
        None => None,
    };
    let pool = TeamPool::read_under(&s.teams_json, rs).unwrap_or_else(|e| fail(&format!("set teams: {}", e)));
    let mut teams = vec![None; pool.file_count];
    for (k, &f) in pool.file_index.iter().enumerate() {
        teams[f] = Some(pool.teams[k]);
    }
    SetIn { games: s.games, teams, ruleset: s.ruleset }
}

fn set_src(set: &SetIn, g: usize) -> Result<Src, String> {
    let r = &set.games[g];
    let team = |t: u32| set.teams.get(t as usize).copied().flatten().ok_or_else(|| "a team the set's ruleset refuses".to_string());
    let sheets = [team(r.teams[0])?, team(r.teams[1])?];
    let mut lines = Vec::with_capacity(r.lines.len());
    for t in &r.lines {
        lines.push(parse(t).map_err(|_| "a line that does not parse".to_string())?);
    }
    if let Some(x) = refusal(&lines) {
        return Err(format!("refused by the reader: {}", x.text()));
    }
    let read = ingest::picks::infer(&lines).map_err(|x| format!("picks not read: {}", x.text()))?;
    let steps = follow(&lines, &read)?;
    Ok(Src { label: format!("set game {}", g), text: r.lines.clone(), lines, read, steps, sheets, picks: None, eng: Vec::new() })
}

// --------------------------------------------------------------------------------------------- shared

struct Ctx<'a> {
    a: &'a Args,
    rs: &'a Ruleset,
    tables: &'a VersionTables,
    max: usize,
}

fn call<'a>(src: &'a Src, rs: &'a Ruleset, seat: usize, k: usize, v: usize, g: usize, seed: u64) -> VersionsCall<'a> {
    VersionsCall {
        lines: &src.text,
        seat: seat as u8,
        ruleset: rs,
        own_team: &src.sheets[seat],
        decision: Some(k),
        own_four: src.picks.map(|p| p[seat]),
        own_options: None,
        opts: Opts { versions: v, ..Opts::default() },
        episode: g as u64,
        key: mix(seed, (g * 2 + seat) as u64),
        threads: 1,
    }
}

/// The true four of a side when it is known (engine games; a set side with four seen).
fn true_four(src: &Src, side: usize) -> Option<Four> {
    let mut f = match src.picks {
        Some(p) => p[side],
        None if src.read[side].seen >= 4 => src.read[side].order,
        None => return None,
    };
    f.sort_unstable();
    Some(Four(f))
}

/// The version of the true builds: with the true four when it is known, else with `fallback`.
fn true_version(src: &Src, other: usize, fallback: Four) -> Version {
    Version {
        four: true_four(src, other).unwrap_or(fallback),
        draw: 0,
        weight: 1.0,
        builds: src.sheets[other],
        kinds: [BuildKind::Given; 6],
        passed_over: [[0; 5]; 6],
        matched: Vec::new(),
        replaced: [None; 6],
        topped: [false; 6],
        clause_broken: false,
        shared: [false; 6],
    }
}

fn observe(v: &DVersions, seat: Option<u8>) -> Result<DOpenBufs, String> {
    let mut b = DOpenBufs::new(v.len());
    v.observe_open(seat, b.batch(), None)?;
    Ok(b)
}

fn same_build(a: &MonSpec, b: &MonSpec) -> bool {
    let set = |m: &MonSpec| {
        let mut x: Vec<u16> = m.moves[..m.nmoves as usize].iter().map(|v| v.0).collect();
        x.sort_unstable();
        x
    };
    a.item == b.item && a.ability == b.ability && a.nature == b.nature && set(a) == set(b)
}

// --------------------------------------------------------------------------------------------- SLOTS

fn slots_game(src: &Src, g: usize, cx: &Ctx, t: &mut Tally) {
    t.unit(if src.picks.is_some() { "engine games" } else { "set games" });
    let cache = Mutex::new(VersionCache::new());
    let seed = cx.a.seed;
    let v = cx.a.versions[0];
    for seat in 0..2usize {
        let other = 1 - seat;
        for (k, &j) in asked_steps(&src.steps, seat).iter().enumerate() {
            let unit = |what: &str| format!("{} decision {} observer p{} kind {}", src.label, j, seat + 1, what);
            let c = call(src, cx.rs, seat, k, v, g, seed);
            let p = match prepare(&c) {
                Ok(p) => p,
                Err(e) => {
                    t.rep(format!("SLOTS decisions with no versions (the call refuses): {}", e), 1.0);
                    continue;
                }
            };
            t.zero("SLOTS versions refused by the draw");
            let list = match draw(&p, cx.rs, cx.tables, &c.opts, c.key) {
                Ok(l) if !l.is_empty() => l,
                Ok(_) => {
                    t.fail("SLOTS versions refused by the draw", unit("draw none"), cx.max);
                    continue;
                }
                Err(e) => {
                    t.fail("SLOTS versions refused by the draw", unit(&format!("draw {}", head(&e))), cx.max);
                    continue;
                }
            };
            let cands = cands_left(&p, &cx.tables.table);
            let tv = true_version(src, other, list[0].four);
            let mut all = vec![tv.clone()];
            all.extend(list.iter().cloned());
            t.zero("SLOTS (ii) no decision and not ended, or a version not made");
            t.zero(K_SINGLE_NOT_ONE);
            t.zero(K_SINGLE_ASKED);
            let b = match assemble(&c, &p, all.clone(), None, Some(&cache), cands) {
                Ok(b) => b,
                Err(e) if is_single_pair(&e) => {
                    single_pair_refused(src, &p, &tv, seat, k, t, &unit, cx);
                    continue;
                }
                Err(e) => {
                    let bad = (0..all.len()).find(|&r| assemble(&c, &p, vec![all[r].clone()], None, None, cands).is_err());
                    let what = bad.map_or("none alone".to_string(), |r| format!("{} version, four {:?}, seen {:?}", if r == 0 { "the true-sheet" } else { "a drawn" }, all[r].four.0, p.seen));
                    t.fail("SLOTS (ii) no decision and not ended, or a version not made", unit(&format!("assemble {}: {}", e.split(':').last().unwrap_or("").trim(), what)), cx.max);
                    let dk = src.steps[j].decision.as_ref().map_or("none".to_string(), |d| format!("{:?}", d.kind));
                    t.rep(format!("SLOTS (ii) versions not made, by cause and decision kind: {} at {}{}", e.split(':').last().unwrap_or("").trim(), dk, came_unseen(&p, other)), 1.0);
                    continue;
                }
            };
            t.unit(if b.cells.slot(0).pending.kind == DKind::Turn { "turn decisions" } else { "replace decisions" });
            *t.units.entry("versions".into()).or_default() += b.len();
            // (ix) a later decision is a miss; the same input again is all hits, observed as fresh
            t.zero("SLOTS (ix) stale hits (a later decision found kept)");
            t.zero("SLOTS (ix) a hit observed otherwise than the fresh replay");
            if b.cache.hits > 0 {
                t.fail("SLOTS (ix) stale hits (a later decision found kept)", unit("stale hit"), cx.max);
            }
            match assemble(&c, &p, all.clone(), None, Some(&cache), cands) {
                Ok(b2) => {
                    t.rep("SLOTS (ix) hits", b2.cache.hits as f64);
                    t.rep("SLOTS (ix) misses", (b.cache.misses + b2.cache.misses) as f64);
                    t.rep("SLOTS (ix) misses under another digest", (b.cache.digest_misses + b2.cache.digest_misses) as f64);
                    let same = [0u8, 1].iter().all(|&s| matches!((observe(&b, Some(s)), observe(&b2, Some(s))), (Ok(x), Ok(y)) if x == y));
                    if !same || b2.cache.hits as usize != b2.len() {
                        t.fail("SLOTS (ix) a hit observed otherwise than the fresh replay", unit("cache"), cx.max);
                    }
                }
                Err(e) => t.fail("SLOTS (ix) a hit observed otherwise than the fresh replay", unit(&format!("cache {}", head(&e))), cx.max),
            }
            // (iii) both seats' observations
            t.zero("SLOTS (iii) observations failing the open check");
            let mut ours = None;
            for s in 0..2u8 {
                match observe(&b, Some(s)) {
                    Ok(o) => {
                        for r in 0..b.len() {
                            let (x, en) = o.get(r);
                            if let Err(e) = check(x.view(), &en) {
                                t.fail("SLOTS (iii) observations failing the open check", unit(&format!("open check {}", head(&e))), cx.max);
                                let one = b.pair_set(r).iter().filter(|x| **x).count() == 1;
                                t.rep(format!("SLOTS (iii) open check failures by rule: {}{}", head(&e), if one && s as usize == seat { ", our seat with one legal pair" } else { "" }), 1.0);
                            }
                        }
                        if s as usize == seat {
                            ours = Some(o);
                        }
                    }
                    Err(e) => t.fail("SLOTS (iii) observations failing the open check", unit(&format!("observe {}", head(&e))), cx.max),
                }
            }
            // (viii) numbering
            t.zero("SLOTS (viii) asked_in_game not decision + 1");
            for r in 0..b.len() {
                let s = b.cells.slot(r);
                if s.asked_in_game != s.decision + 1 || s.decision != k as u64 {
                    let dk = src.steps[j].decision.as_ref().map_or("none".to_string(), |d| format!("{:?}", d.kind));
                    t.fail("SLOTS (viii) asked_in_game not decision + 1", unit(&format!("numbering: slot decision {} asked_in_game {} expected {} at a {} decision", s.decision, s.asked_in_game, k, dk)), cx.max);
                    if r == 0 {
                        let full: Vec<String> = asked_steps(&src.steps, seat).iter().take(k).rev().take(4).rev().map(|&x| src.steps[x].decision.as_ref().map_or("?".into(), |d| format!("{}{}", &format!("{:?}", d.kind)[..1], d.turn))).collect();
                        let cut: Vec<String> = b.replays[0].history.iter().rev().take(4).rev().map(|h| format!("{}{}", if h.entries.kind == 1 { "T" } else { "R" }, h.entries.turn)).collect();
                        t.rep(format!("SLOTS (viii) numbering differences, our earlier decisions (kind and turn) read whole: {} read cut: {}", full.join(" "), cut.join(" ")), 1.0);
                    }
                }
            }
            // (v) without the mask, then with the true-sheet version's pair mask given
            let doubt = pp_doubt(&p, &src.sheets[seat]);
            if let Some(o) = &ours {
                same_across(o, &b, &p, &doubt, cx.rs, "without the mask", t, &unit, cx.max);
            }
            for r in 1..b.len() {
                if b.masked[r] != b.masked[0] {
                    let ab: Vec<&str> = (0..6).filter(|&i| b.list[r].builds[i].ability != tv.builds[i].ability).map(|i| b.list[r].builds[i].ability.data().name).collect();
                    t.rep(format!("SLOTS (v) versions whose engine mask for our seat differs from the true-sheet version's, guessed abilities that differ: {}", if ab.is_empty() { "none".to_string() } else { ab.join(", ") }), 1.0);
                }
            }
            let given: [[u8; 45]; 45] = std::array::from_fn(|l| std::array::from_fn(|r| b.masked[0][l * 45 + r] as u8));
            let mut cm = c.clone();
            cm.own_options = Some(given);
            t.zero("SLOTS (v) with the mask: a pair offered outside the given mask");
            t.zero("SLOTS (v) with the mask: a State allowing every given pair offers another set");
            match assemble(&cm, &p, all.clone(), None, None, cands) {
                Ok(bm) => {
                    if let Ok(o) = observe(&bm, Some(seat as u8)) {
                        same_across(&o, &bm, &p, &doubt, cx.rs, "with the mask", t, &unit, cx.max);
                    }
                    for r in 0..bm.len() {
                        let own = layout::pair_mask(&bm.cells.slot(r).truth[seat]);
                        let set = &bm.masked[r];
                        if (0..N_PAIRS).any(|x| set[x] && given[x / 45][x % 45] == 0) {
                            t.fail("SLOTS (v) with the mask: a pair offered outside the given mask", unit("mask"), cx.max);
                        }
                        let allows_all = (0..N_PAIRS).all(|x| given[x / 45][x % 45] == 0 || own[x]);
                        if allows_all && (0..N_PAIRS).any(|x| set[x] != (given[x / 45][x % 45] != 0)) {
                            t.fail("SLOTS (v) with the mask: a State allowing every given pair offers another set", unit("mask"), cx.max);
                        }
                    }
                }
                Err(e) => t.fail("SLOTS (ii) no decision and not ended, or a version not made", unit(&format!("assemble with the mask {}", head(&e))), cx.max),
            }
            // (vi) the four twin
            twin(&c, &p, &b, seat, t, &unit, cx.max);
            // (i), (iv), (xi): the true builds in the engine game's own order
            if src.picks.is_some() {
                t.zero("SLOTS (i) a reader decision the engine did not ask");
                match src.eng.iter().find(|e| e.seat as usize == seat && e.k == k) {
                    Some(e) => engine_checks(&c, &p, &tv, e, src, seat, k, j, t, &unit, cx.max),
                    None => t.fail("SLOTS (i) a reader decision the engine did not ask", unit("decision"), cx.max),
                }
            }
            // (ii) a turn or the replaces; then the numbering after expand
            play(b, seat, k, t, &unit, cx.max, mix(seed, j as u64));
        }
    }
}

/// Members of `side` that came out in the lines read but are not seen in the decision's record: the kind of
/// their first switch line and how many lines before the end of the cut it stands.
fn came_unseen(p: &Prepared, side: usize) -> String {
    let Ok((came, _)) = ingest::picks::came_out(&p.lines) else { return ", the lines refused".into() };
    let root = |s: SpeciesId| s.data().mega_from.map_or(s.data().base_species, |m| m.data().base_species);
    let mut out = String::new();
    for &r in came[side].iter().filter(|r| !p.seen.contains(r)) {
        let at = p.lines.iter().position(|l| match l {
            Line::Switch { who, details, .. } => who.side as usize == side && ingest::follow::species_named(&details.species).is_some_and(|s| root(s) == root(p.roster[r as usize])),
            _ => false,
        });
        match at {
            Some(i) => out += &format!(", member {} came out by a {:?} line {} lines before the cut", r, match &p.lines[i] { Line::Switch { kind, .. } => *kind, _ => unreachable!() }, p.lines.len() - i),
            None => out += &format!(", member {} came out (line not found)", r),
        }
    }
    out
}

/// Our seat's PP points in doubt, by roster index and move slot: per use of the slot, one point for each foe
/// it was aimed at whose ability is read from their (guessed) sheet, and one when its target was not shown
/// with such a foe standing. A guessed Pressure holder can change that slot's PP by at most this much.
fn pp_doubt(p: &Prepared, own: &[MonSpec; 6]) -> [[u32; 4]; 6] {
    let other = 1 - p.seat;
    let guessed = |a: &AbNow| matches!(a, AbNow::Sheet((s, _)) if *s as usize == other);
    let mut d = [[0u32; 4]; 6];
    for (r, m) in p.record.sides[p.seat].mons.iter().enumerate().take(6) {
        let held = &own[r].moves[..(own[r].nmoves as usize).min(4)];
        for c in m.t.charges.iter().filter(|c| !c.transformed && c.restore.is_none()) {
            let Some(s) = held.iter().position(|x| *x == c.mv) else { continue };
            d[r][s] += c.against.iter().filter(|a| guessed(a)).count() as u32 + c.unseen.iter().any(guessed) as u32;
        }
    }
    d
}

/// (v): our seat's arrays that must not differ between versions, against the true-sheet version (row 0). Two
/// named exemptions, each counted: `pressure_guessed`, a PP share of our move slot differing by at most its
/// points in doubt (`pp_doubt`); `transform_guessed`, the moves and stats columns of our Pokémon transformed
/// into one of theirs. Everything else fails.
#[allow(clippy::too_many_arguments)]
fn same_across(o: &DOpenBufs, b: &DVersions, p: &Prepared, doubt: &[[u32; 4]; 6], rs: &Ruleset, run: &str, t: &mut Tally, unit: &dyn Fn(&str) -> String, max: usize) {
    let key = format!("SLOTS (v) {}: versions whose observation of our seat differs in an array that must not", run);
    t.zero(&key);
    let own = &b.cells.slot(0).rosters[b.ours as usize];
    let max_pp: [[u8; 4]; 6] = std::array::from_fn(|r| {
        let m = build_mon_under(&own[r], &rs.overrides);
        std::array::from_fn(|s| m.moves[s].max_pp)
    });
    let other = 1 - p.seat;
    let into_guessed = |r: usize| p.record.sides[p.seat].mons.get(r).and_then(|m| m.transformed).is_some_and(|(s, _)| s as usize == other);
    let (x0, e0) = o.get(0);
    let (v0, mut seen_p, mut seen_t) = (x0.view(), 0usize, 0usize);
    for r in 1..b.len() {
        let (x, e) = o.get(r);
        let v = x.view();
        let mut bad: Option<String> = None;
        let (mut pressure, mut transform) = (false, false);
        for (k, i) in differing(&x, &x0) {
            let name = ARRAYS[k].name;
            let ours = match name {
                "rows" => i < 6 * ROW,
                "row_ids" => i < 6 * ROW_IDS,
                _ => true,
            };
            if !(SAME_ARRAYS.contains(&name) && ours) {
                continue;
            }
            let col = column_name(k, i);
            let row = i / match name { "rows" => ROW, "row_ids" => ROW_IDS, _ => usize::MAX };
            // row_ids per row: species, form, item, ability, four moves, three possible abilities
            let id_col = if name == "row_ids" { ["species", "form", "item", "ability", "moves", "moves", "moves", "moves"].get(i % ROW_IDS).copied().unwrap_or("possible abilities") } else { "" };
            let mut w = if name == "row_ids" { format!("row_ids.{} of row {}", id_col, row) } else { format!("{} of row {}", col, row) };
            if col == "rows.moves" || col == "rows.stats" || id_col == "moves" {
                if into_guessed(row) {
                    transform = true;
                    continue;
                }
            }
            if col == "rows.moves" {
                let at = i % ROW - R_MOVES;
                let (s, field) = (at / SLOT_W, at % SLOT_W);
                if field == 1 {
                    let points = ((v.rows[i] - v0.rows[i]).abs() * max_pp[row][s] as f32).round() as u32;
                    if points >= 1 && points <= doubt[row][s] {
                        pressure = true;
                        continue;
                    }
                    w = format!("{} (slot {}, pp fraction, {} points, {} in doubt)", w, s, points, doubt[row][s]);
                } else {
                    w = format!("{} (slot {}, {})", w, s, if field == 0 { "known" } else { "other" });
                }
            }
            t.rep(format!("SLOTS (v) {}: our seat's arrays differing, by column: {}", run, w), 1.0);
            bad = Some(w);
            break;
        }
        if bad.is_none() && (e.seat, e.kind, e.turn, e.pending, e.episode, e.decision) != (e0.seat, e0.kind, e0.turn, e0.pending, e0.episode, e0.decision) {
            bad = Some("entries".into());
        }
        if let Some(w) = bad {
            t.fail(&key, unit(&format!("our seat's observation {}", w)), max);
        }
        seen_p += pressure as usize;
        seen_t += transform as usize;
        if x.pair_mask != x0.pair_mask {
            t.rep(format!("SLOTS (v) {}: versions whose pair_mask differs from the true-sheet version's", run), 1.0);
        }
    }
    t.rep(format!("SLOTS (v) {}: versions exempt as pressure_guessed (our PP within the points in doubt)", run), seen_p as f64);
    t.rep(format!("SLOTS (v) {}: versions exempt as transform_guessed (moves and stats of ours transformed into one of theirs)", run), seen_t as f64);
}

const K_SINGLE_NOT_ONE: &str = "SLOTS refused as single_pair while the true-sheet version's pair mask holds other than one pair";
const K_SINGLE_ASKED: &str = "SLOTS (i) refused as single_pair at a decision the engine asked";

/// A decision refused as `single_pair`: counted, and the true-sheet version's own pair mask must hold
/// exactly one pair there; on engine games the engine must not have asked it.
#[allow(clippy::too_many_arguments)]
fn single_pair_refused(src: &Src, p: &Prepared, tv: &Version, seat: usize, k: usize, t: &mut Tally, unit: &dyn Fn(&str) -> String, cx: &Ctx) {
    t.rep("SLOTS decisions refused as single_pair (not asked by the game)", 1.0);
    let count = (|| -> Result<usize, String> {
        let o = orders(p, std::slice::from_ref(tv))?;
        let steps = follow_steps(&p.lines, o[0].0, o[0].1)?;
        let mut s = [src.sheets[seat]; 2];
        s[1 - seat] = tv.builds;
        let r = replay(&steps, o[0].0, [&s[0], &s[1]], seat, &cx.rs.overrides)?;
        Ok(layout::pair_mask(&r.state.doubles_options()[seat]).iter().filter(|x| **x).count())
    })();
    match count {
        Ok(1) => t.rep("SLOTS decisions refused as single_pair, checked: the true-sheet version holds exactly one pair", 1.0),
        Ok(n) => t.fail(K_SINGLE_NOT_ONE, unit(&format!("single_pair refused, the true-sheet version holds {} pairs", n)), cx.max),
        Err(e) => t.fail(K_SINGLE_NOT_ONE, unit(&format!("single_pair refused, the true-sheet version not replayed: {}", head(&e))), cx.max),
    }
    if src.picks.is_some() && src.eng.iter().any(|e| e.seat as usize == seat && e.k == k) {
        t.fail(K_SINGLE_ASKED, unit("single_pair refused, asked by the engine"), cx.max);
    }
}

/// (vi): a drawn version and its twin with one unseen member of the four swapped for one outside it.
fn twin(c: &VersionsCall, p: &Prepared, b: &DVersions, seat: usize, t: &mut Tally, unit: &dyn Fn(&str) -> String, max: usize) {
    let k_ours = "SLOTS (vi) our seat's observation differs between a version and its four twin";
    let k_theirs = "SLOTS (vi) their seat's observation differs outside brought, brought_slot and the switch actions to a swapped slot";
    t.zero(k_ours);
    t.zero(k_theirs);
    let Some(v) = b.list.get(1) else { return };
    let f = v.four.0;
    let leads = p.their.leads;
    let Some(m) = f.iter().copied().find(|x| !p.seen.contains(x) && !leads.contains(x)) else { return };
    let Some(out) = (0..6u8).find(|x| !f.contains(x)) else { return };
    let mut g: Vec<u8> = f.iter().copied().filter(|&x| x != m).collect();
    g.push(out);
    g.sort_unstable();
    let mut w = v.clone();
    w.four = Four([g[0], g[1], g[2], g[3]]);
    let pair = match assemble(c, p, vec![v.clone(), w], None, None, [0; 6]) {
        Ok(x) => x,
        Err(e) => {
            t.fail(k_ours, unit(&format!("twin not made {}", head(&e))), max);
            return;
        }
    };
    t.unit("four twins");
    if let Ok(o) = observe(&pair, Some(seat as u8)) {
        let ((a, ea), (bb, eb)) = (o.get(0), o.get(1));
        if !differing(&a, &bb).is_empty() || (OpenEntries { slot: 0, ..ea }) != (OpenEntries { slot: 0, ..eb }) {
            t.fail(k_ours, unit(&format!("twin, our seat {}", differing_columns(&a, &bb).join(" "))), max);
        }
    }
    // their brought slots holding another member in the twin
    let other = 1 - seat;
    let (pa, pb) = (pair.cells.slot(0).picks[other], pair.cells.slot(1).picks[other]);
    let swapped: Vec<usize> = (0..4).filter(|&s| pa.map(|x| x[s]) != pb.map(|x| x[s])).collect();
    let to_swapped = |a: usize| a >= SWITCH0 as usize && a < SWITCH0 as usize + 4 && swapped.contains(&(a - SWITCH0 as usize));
    if let Ok(o) = observe(&pair, Some(other as u8)) {
        let (a, bb) = (o.get(0).0, o.get(1).0);
        let mut outside: Vec<String> = Vec::new();
        let mut allowed = 0usize;
        for (k, i) in differing(&a, &bb) {
            let col = column_name(k, i);
            let ok = match ARRAYS[k].name {
                "rows" => col == "rows.brought" || col == "rows.brought_slot",
                "actions" => col.starts_with("actions.switch_") && to_swapped((i / ACTION) % N_TURN),
                "pair_mask" => to_swapped(i / N_TURN) || to_swapped(i % N_TURN),
                _ => false,
            };
            if ok {
                allowed += 1;
            } else if !outside.contains(&col) {
                outside.push(col);
            }
        }
        t.rep("SLOTS (vi) their seat's values differing on the allowed columns (brought, brought_slot, switch actions to a swapped slot and their pairs)", allowed as f64);
        if !outside.is_empty() {
            t.fail(k_theirs, unit(&format!("twin, their seat {}", outside.join(" "))), max);
            for c in &outside {
                t.rep(format!("SLOTS (vi) their seat's columns differing outside the allowed ones, by column: {}", c), 1.0);
            }
        }
    }
}

/// The views equal up to an opposing HP percent within one point (counted by name).
fn views_equal(a: &DView, b: &DView, t: &mut Tally) -> bool {
    let mut x = a.clone();
    for (m, e) in x.sides[1].mons.iter_mut().zip(&b.sides[1].mons) {
        if m.hp_pct != e.hp_pct && (m.hp_pct - e.hp_pct).abs() <= 1.0 + 1e-3 {
            t.rep("SLOTS (iv) opposing HP percent within one point (hp_pct)", 1.0);
            m.hp_pct = e.hp_pct;
        }
    }
    x == *b
}

/// The name of the first field whose `Debug` text differs (the last field name before the first difference).
fn first_field(a: &DView, b: &DView) -> Option<String> {
    let (x, y) = (format!("{:?}", a), format!("{:?}", b));
    let at = x.bytes().zip(y.bytes()).position(|(p, q)| p != q)?;
    let before = &x[..at];
    let end = before.rfind(':')?;
    let start = before[..end].rfind(|c: char| !(c.is_alphanumeric() || c == '_')).map_or(0, |i| i + 1);
    Some(before[start..end].to_string())
}

/// The options parts a lock sets at its position, as the builder's exempt table names them.
const LOCK_PARTS: [&str; 5] = ["moves", "targets", "mega", "switches", "trapped"];

/// The options of the built State against the engine's, part by part at every position. A part a lock sets, at
/// a position whose lock is a fill whose exempt-table row lists `options`, is reported under that rule; every
/// other differing part is returned.
fn options_outside(a: &[cg_engine::sim::doubles::DSideOptions; 2], b: &[cg_engine::sim::doubles::DSideOptions; 2], fills: &[ingest::build::Fill], t: &mut Tally) -> Vec<String> {
    let mut out = Vec::new();
    for side in 0..2 {
        if a[side].kind != b[side].kind || a[side].need != b[side].need {
            out.push(format!("p{} kind", side + 1));
        }
        for pos in 0..2 {
            let (x, y) = (&a[side].pos[pos], &b[side].pos[pos]);
            let parts: [(&str, bool); 11] = [
                ("pos kind", x.kind == y.kind),
                ("moves", x.moves == y.moves),
                ("struggle", x.struggle == y.struggle),
                ("forced", x.forced == y.forced),
                ("targets", x.targets == y.targets),
                ("mega", x.mega == y.mega),
                ("switches", x.switches == y.switches),
                ("trapped", x.trapped == y.trapped),
                ("hidden switches", x.hidden_switches == y.hidden_switches),
                ("hidden moves", x.hidden_moves == y.hidden_moves),
                ("pass", x.pass == y.pass),
            ];
            let lock = fills.iter().find(|f| f.side as usize == side && f.at as usize == pos && EXEMPT_TABLE.iter().any(|e| e.rule == f.rule && e.fields.contains(&"options") && e.fields.contains(&"pos.volatiles")));
            for (k, ok) in parts {
                match (ok, lock) {
                    (true, _) => {}
                    (false, Some(f)) if LOCK_PARTS.contains(&k) => t.rep(format!("SLOTS (i) options parts differing on the builder's exempt table: {} {}", f.rule, k), 1.0),
                    (false, _) => out.push(format!("of p{} pos {} {}", side + 1, ["a", "b"][pos], k)),
                }
            }
        }
    }
    out
}

/// (i), (iv), (xi) on an engine game's decision.
#[allow(clippy::too_many_arguments)]
fn engine_checks(c: &VersionsCall, p: &Prepared, tv: &Version, e: &EngDec, src: &Src, seat: usize, k: usize, j: usize, t: &mut Tally, unit: &dyn Fn(&str) -> String, max: usize) {
    let kind = src.steps[j].decision.as_ref().map_or("none".to_string(), |d| format!("{:?}", d.kind));
    let k_state = "SLOTS (i) State fields differing from the engine's (outside the builder's exempt table)";
    let k_opts = "SLOTS (i) options differing from the engine's";
    let k_views = "SLOTS (iv) views differing from the engine game's own";
    let k_obs = "SLOTS (iv) observation columns differing from the engine's (outside the builder's exempt table)";
    let k_hist = "SLOTS (xi) history arrays differing from the engine's earlier observations (outside the builder's exempt table)";
    let k_len = "SLOTS (xi) history length wrong or the other seat's not empty";
    for key in [k_state, k_opts, k_views, k_obs, k_hist, k_len] {
        t.zero(key);
    }
    let pk = src.picks.expect("an engine game");
    let a = match assemble(c, p, vec![tv.clone()], Some(vec![(pk, [false; 2])]), None, [0; 6]) {
        Ok(a) => a,
        Err(x) => {
            t.fail(k_state, unit(&format!("true version not made {}", head(&x))), max);
            return;
        }
    };
    t.unit("true-sheet versions compared with the engine");
    let r = &a.replays[0];
    let sl = a.cells.slot(0);
    let mut seen_fields: Vec<&str> = Vec::new();
    for d in ingest::diff::all_diffs(&sl.state, &e.state) {
        if seen_fields.contains(&d.field) {
            continue;
        }
        seen_fields.push(d.field);
        match r.fills.iter().find(|f| EXEMPT_TABLE.iter().any(|x| x.rule == f.rule && x.fields.contains(&d.field))) {
            Some(f) => t.rep(format!("SLOTS (i) State fields differing on the builder's exempt table: {} {}", f.rule, d.field), 1.0),
            None => {
                t.fail(k_state, unit(&format!("state field {}", d.field)), max);
                t.rep(format!("SLOTS (i) State fields differing outside the exempt table, by field and decision kind: {} {}", d.field, kind), 1.0);
                // engine games only: each difference that is not a queue or attack record at a mid-turn replace
                let record = kind == "MidReplace" && (d.field.starts_with("queue.") || d.field.contains("attacked"));
                if src.picks.is_some() && !record {
                    t.rep(format!("SLOTS (i) outside the exempt table, not a queue or attack record at a mid-turn replace: {} decision {} seat {} {} {} at {} replay {} engine {} fills [{}]", src.label, k, seat, kind, d.field, d.at, d.a, d.b, rules(&r.fills)), 1.0);
                }
            }
        }
    }
    let (to, eo) = (sl.state.doubles_options(), e.state.doubles_options());
    let bad = options_outside(&to, &eo, &r.fills, t);
    if !bad.is_empty() {
        t.fail(k_opts, unit(&format!("options {}", bad.join(" "))), max);
    }
    let ov = sl.open_views.as_ref().expect("open views");
    let mut same = true;
    for w in 0..2 {
        same &= views_equal(&sl.views[w], &e.views[w], t);
        same &= views_equal(&ov[w], &e.open_views[w], t);
    }
    let rule_of = |field: &str| r.fills.iter().find(|f| EXEMPT_TABLE.iter().any(|x| x.rule == f.rule && x.fields.contains(&field))).map(|f| f.rule);
    let (tloc, pp) = (rule_of("mon.last_move_tloc"), rule_of("mon.moves.pp"));
    if !same && (tloc.is_some() || pp.is_some()) {
        let kept = |v: &DView| {
            let mut x = v.clone();
            for s in x.sides.iter_mut() {
                for m in s.mons.iter_mut() {
                    if tloc.is_some() {
                        m.kept_loc = 0;
                    }
                    if pp.is_some() {
                        m.pp = [0; 4];
                    }
                }
            }
            x
        };
        let mut rest = true;
        for w in 0..2 {
            rest &= views_equal(&kept(&sl.views[w]), &kept(&e.views[w]), t) && views_equal(&kept(&ov[w]), &kept(&e.open_views[w]), t);
        }
        if rest {
            t.rep(format!("SLOTS (iv) views differing only in the kept location or PP, on the builder's exempt table: {}", [tloc, pp].iter().flatten().copied().collect::<Vec<_>>().join(" ")), 1.0);
            same = true;
        }
    }
    if !same {
        let field = (0..2).find_map(|w| first_field(&sl.views[w], &e.views[w]).or_else(|| first_field(&ov[w], &e.open_views[w]))).unwrap_or_default();
        t.fail(k_views, unit(&format!("views {}", field)), max);
        t.rep(format!("SLOTS (iv) views differing, by the first differing field: {}", field), 1.0);
    }
    if let Ok(o) = observe(&a, Some(seat as u8)) {
        let (x, _) = o.get(0);
        for col in differing_columns(&x, &e.obs) {
            match exempt_rule(&r.fills, &col) {
                Some(rule) => t.rep(format!("SLOTS (iv) observation columns on the builder's exempt table: {} {}", rule, col), 1.0),
                None => {
                    t.fail(k_obs, unit(&format!("observation {}", col)), max);
                    t.rep(format!("SLOTS (iv) observation columns outside the exempt table, by column and decision kind: {} {} fills [{}]{}", col, kind, rules(&r.fills), game_of_engine(src)), 1.0);
                }
            }
        }
    }
    // (xi) the history against the engine's own earlier observations of our seat
    // the earlier decisions the engine asked of our seat (one with a single pair is neither asked nor kept)
    let h = a.history(seat as u8, 0, 15, None).unwrap_or_default();
    let other_empty = a.history(1 - seat as u8, 0, 15, None).map_or(false, |x| x.is_empty());
    let asked = src.eng.iter().filter(|y| y.seat as usize == seat && y.k < k).count();
    if h.len() != asked.min(15) || !other_empty {
        t.fail(k_len, unit("history length"), max);
    }
    for x in h {
        let Some(en) = src.eng.iter().find(|y| y.seat as usize == seat && y.k as u64 == x.decision) else {
            t.fail(k_hist, unit("history decision the engine did not ask"), max);
            continue;
        };
        t.unit("history entries compared");
        for col in differing_columns(&x.obs, &en.obs) {
            match exempt_rule(&x.fills, &col) {
                Some(rule) => t.rep(format!("SLOTS (xi) columns on the builder's exempt table: {} {}", rule, col), 1.0),
                None => {
                    t.fail(k_hist, unit(&format!("history {}", col)), max);
                    let hk = src.steps.get(x.step).and_then(|s| s.decision.as_ref()).map_or("none".to_string(), |d| format!("{:?}", d.kind));
                    t.rep(format!("SLOTS (xi) history columns outside the exempt table, by column and decision kind: {} {} fills [{}]{}", col, hk, rules(&x.fills), game_of_engine(src)), 1.0);
                }
            }
        }
    }
    cut_continue(&a, e, src, seat, t);
}

/// ", engine game N" on engine games; nothing on the set.
fn game_of_engine(src: &Src) -> String {
    if src.picks.is_some() {
        format!(", {}", src.label)
    } else {
        String::new()
    }
}

/// The distinct rules of a replay's fills, in order.
fn rules(fills: &[ingest::build::Fill]) -> String {
    let mut v: Vec<&str> = Vec::new();
    for f in fills {
        if !v.contains(&f.rule) {
            v.push(f.rule);
        }
    }
    v.join(" ")
}

/// (vii): the true-sheet version played one turn through `expand` with the pairs the engine game played,
/// against the engine's State at its next asked decision, by field (reported: the turn's luck differs).
fn cut_continue(a: &DVersions, e: &EngDec, src: &Src, seat: usize, t: &mut Tally) {
    let sl = a.cells.slot(0);
    if sl.pending.kind != DKind::Turn {
        return;
    }
    let pair_of = |s: usize| -> Option<i32> {
        if s == seat {
            return Some(e.pair as i32);
        }
        if let Some(o) = src.eng.iter().find(|x| x.at == e.at && x.seat as usize == s) {
            return Some(o.pair as i32);
        }
        let m = layout::pair_mask(&sl.truth[s]);
        let l: Vec<usize> = (0..N_PAIRS).filter(|&x| m[x]).collect();
        match l.len() {
            0 => Some(-1),
            1 => Some(l[0] as i32),
            _ => None,
        }
    };
    let (Some(p0), Some(p1)) = (pair_of(0), pair_of(1)) else {
        t.rep("SLOTS (vii) not continued: the other seat's pair is not known", 1.0);
        return;
    };
    let next = src.eng.iter().filter(|x| x.at > e.at).min_by_key(|x| x.at);
    match a.expand(&[p0], &[p1], 1, 1, e.at as u64) {
        Ok(child) => {
            t.unit("(vii) true-sheet versions continued one turn");
            match (child.done()[0] != 0, next) {
                (true, None) => t.rep("SLOTS (vii) both games ended", 1.0),
                (false, Some(n)) => {
                    let fields: std::collections::BTreeSet<&str> = ingest::diff::all_diffs(&child.slot(0).state, &n.state).iter().map(|x| x.field).collect();
                    t.val("SLOTS (vii) State fields differing from the engine's next State (count per continued version)", fields.len() as f64);
                    t.rep(if fields.is_empty() { "SLOTS (vii) next States equal" } else { "SLOTS (vii) next States differing" }, 1.0);
                    for f in fields {
                        t.rep(format!("SLOTS (vii) next State fields differing, by field: {}", f), 1.0);
                    }
                }
                _ => t.rep("SLOTS (vii) one game ended and the other did not", 1.0),
            }
        }
        Err(x) => t.rep(format!("SLOTS (vii) not continued: {}", head(&x)), 1.0),
    }
}

/// (ii) and the second half of (viii): a turn through `expand` (first legal pairs, then seeded random ones),
/// or replace rounds through `act`.
fn play(mut b: DVersions, seat: usize, k: usize, t: &mut Tally, unit: &dyn Fn(&str) -> String, max: usize, seed: u64) {
    let (k_panic, k_err, k_refused, k_num) = ("SLOTS (ii) panics", "SLOTS (ii) engine errors", "SLOTS (ii) calls refused", "SLOTS (viii) cell decision after expand not the table's");
    for key in [k_panic, k_err, k_refused, k_num] {
        t.zero(key);
    }
    let n = b.len();
    let count = |cc: &DCounters, t: &mut Tally| {
        for _ in 0..cc.panics {
            t.fail(k_panic, unit("panic"), max);
        }
        for _ in 0..cc.engine_errors {
            t.fail(k_err, unit("engine error"), max);
        }
        t.rep("SLOTS (ii) effects not implemented", cc.unimplemented as f64);
    };
    if b.cells.slot(0).pending.kind == DKind::Turn {
        for pass in 0..2u64 {
            let mut rng = Rng::new(mix(seed, pass));
            let mut pick = |m: &[bool; N_PAIRS]| -> i32 {
                let l: Vec<usize> = (0..N_PAIRS).filter(|&x| m[x]).collect();
                if l.is_empty() {
                    return -1;
                }
                (if pass == 0 { l[0] } else { l[rng.below(l.len())] }) as i32
            };
            let mut p = [vec![0i32; n], vec![0i32; n]];
            for r in 0..n {
                p[seat][r] = pick(&b.pair_set(r));
                p[1 - seat][r] = pick(&layout::pair_mask(&b.cells.slot(r).truth[1 - seat]));
            }
            match b.expand(&p[0], &p[1], 1, 1, seed) {
                Ok(child) => {
                    *t.units.entry("versions played one turn".into()).or_default() += n;
                    count(&child.counters().counters, t);
                    for c in 0..child.len().min(n) {
                        if child.done()[c] != 0 {
                            continue;
                        }
                        let o = b.cells.slot(c);
                        let more = o.pending.seat == 0 && layout::pair_mask(&o.truth[1]).iter().filter(|x| **x).count() >= 2;
                        if child.slot(c).decision != k as u64 + 1 + more as u64 {
                            t.fail(k_num, unit("numbering after expand"), max);
                        }
                    }
                }
                Err(e) => t.fail(k_refused, unit(&format!("expand {}", head(&e))), max),
            }
        }
    } else {
        for _ in 0..6 {
            let acts: Vec<i32> = (0..n)
                .map(|r| {
                    if b.cells.done()[r] != 0 || b.cells.pending(r).1 != 2 {
                        return -1;
                    }
                    let m = b.pair_set(r);
                    (0..N_PAIRS).find(|&x| m[x]).map_or(-1, |x| x as i32)
                })
                .collect();
            if acts.iter().all(|&x| x < 0) {
                break;
            }
            if let Err(e) = b.act(&acts) {
                t.fail(k_refused, unit(&format!("act {}", head(&e))), max);
                break;
            }
        }
        *t.units.entry("versions played their replaces".into()).or_default() += n;
        count(&b.cells.counters().counters, t);
    }
}

// --------------------------------------------------------------------------------------------- FOURS

fn binom(n: usize, k: usize) -> usize {
    (0..k).fold(1, |acc, i| acc * (n - i) / (i + 1))
}

/// The checks of one game's rosters at every decision of the observing side, and the rank of the true four.
fn fours_game(src: &Src, brings: &Brings, t: &mut Tally, max: usize) {
    let (k_count, k_sum, k_range, k_true, k_err) = (
        "FOURS candidates not C(6 - |E|, 4 - |E|)",
        "FOURS weights not summing to 1 within 1e-12",
        "FOURS weights outside (0, 1]",
        "FOURS true four of a fully seen side not a candidate",
        "FOURS candidates refused",
    );
    for key in [k_count, k_sum, k_range, k_true, k_err] {
        t.zero(key);
    }
    for side in 0..2usize {
        t.unit("rosters (sides)");
        let obs = 1 - side;
        let tf = true_four(src, side);
        for j in asked_steps(&src.steps, obs) {
            let unit = |w: &str| format!("{} decision {} observer p{} kind {}", src.label, j, obs + 1, w);
            let Some(rec) = src.steps[j].record.as_ref() else { continue };
            let mons = &rec.sides[side].mons;
            if mons.len() != 6 {
                t.fail(k_err, unit("a side not of six"), max);
                continue;
            }
            let roster: [SpeciesId; 6] = std::array::from_fn(|i| mons[i].species);
            let seen: Vec<u8> = (0..6u8).filter(|&i| mons[i as usize].seen).collect();
            let leads = src.read[side].leads;
            let e = seen.iter().chain(&leads).fold(0u8, |m, &i| m | 1 << i).count_ones() as usize;
            let turn = src.steps[j].decision.as_ref().map_or(0, |d| d.turn);
            t.unit("decisions");
            for (name, lead) in [("with the lead factor", true), ("without it", false)] {
                let got = match Fours::new(&roster, Some(brings)).and_then(|f| f.candidates(&seen, &leads, &FourOpts { four: Rule::Product, lead })) {
                    Ok(x) => x,
                    Err(x) => {
                        t.fail(k_err, unit(&format!("candidates {}", head(&x))), max);
                        continue;
                    }
                };
                if got.len() != binom(6 - e, 4 - e) {
                    t.fail(k_count, unit("count"), max);
                }
                let s: f64 = got.iter().map(|x| x.1).sum();
                if (s - 1.0).abs() > 1e-12 {
                    t.fail(k_sum, unit("sum"), max);
                }
                if got.iter().any(|x| !(x.1 > 0.0 && x.1 <= 1.0)) {
                    t.fail(k_range, unit("range"), max);
                }
                let Some(tf) = tf else { continue };
                let Some(pos) = got.iter().position(|x| x.0 == tf) else {
                    t.fail(k_true, unit("true four"), max);
                    continue;
                };
                let w = got[pos].1;
                let rank = 1 + got.iter().filter(|x| x.1 > w).count();
                for (lim, word) in [(1, "rank 1"), (2, "within 2"), (3, "within 3")] {
                    let hit = (rank <= lim) as u8 as f64;
                    t.val(format!("FOURS true four {}, {}, all", word, name), hit);
                    t.val(format!("FOURS true four {}, {}, |E| {}", word, name, e), hit);
                    t.val(format!("FOURS true four {}, {}, turn {}", word, name, bucket(turn)), hit);
                    if lead {
                        t.val(format!("FOURS true four {}, uniform reference, all", word), (lim as f64 / got.len() as f64).min(1.0));
                    }
                }
            }
        }
    }
}

/// A fraction `n/d` as f64; digits beyond f64's range are scaled.
fn frac(s: &str) -> f64 {
    let Some((n, d)) = s.split_once('/') else { return f64::NAN };
    if n.len() < 300 && d.len() < 300 {
        return n.parse::<f64>().unwrap_or(f64::NAN) / d.parse::<f64>().unwrap_or(f64::NAN);
    }
    let h = |x: &str| (x[..x.len().min(17)].parse::<f64>().unwrap_or(f64::NAN), x.len() as i32 - x.len().min(17) as i32);
    let ((a, ea), (b, eb)) = (h(n), h(d));
    a / b * 10f64.powi(ea - eb)
}

fn fracs(j: Option<&Json>) -> Vec<f64> {
    j.and_then(|x| x.as_arr()).map_or(Vec::new(), |a| a.iter().map(|x| x.as_str().map_or(f64::NAN, frac)).collect())
}

fn idx(j: Option<&Json>) -> Vec<u8> {
    j.and_then(|x| x.as_arr()).map_or(Vec::new(), |a| a.iter().map(|x| x.as_f64().map_or(255, |v| v as u8)).collect())
}

fn close(a: f64, b: f64) -> bool {
    a == b || (a - b).abs() <= 1e-12 * a.abs().max(b.abs())
}

const VARIANTS: [(&str, Rule, bool); 4] = [("product", Rule::Product, true), ("pair", Rule::Pair, true), ("product_no_lead", Rule::Product, false), ("pair_no_lead", Rule::Pair, false)];

/// One agreement unit of the reference comparison.
fn agree(t: &mut Tally, kind: &str, ok: bool, at: &str, max: usize) {
    let key = format!("FOURS reference disagreements: {}", kind);
    t.zero(&key);
    t.unit(&format!("reference units: {}", kind));
    if !ok {
        t.fail(&key, at.to_string(), max);
    }
}

/// One case (members seen, leads) of the reference against Rust under each variant it holds.
fn case(t: &mut Tally, f: &Fours, c: &Json, tf: Option<Four>, at: &str, max: usize) {
    let (seen, leads) = (idx(c.get("seen")), idx(c.get("leads")));
    if c.get("error").is_some() {
        let ok = VARIANTS.iter().all(|v| f.candidates(&seen, &leads, &FourOpts { four: v.1, lead: v.2 }).is_err());
        agree(t, "errors", ok, at, max);
        return;
    }
    let want: Vec<Vec<u8>> = c.get("candidates").and_then(|x| x.as_arr()).map_or(Vec::new(), |a| a.iter().map(|x| idx(Some(x))).collect());
    let e = seen.iter().chain(&leads).fold(0u8, |m, &i| m | 1u8.checked_shl(i as u32).unwrap_or(0)).count_ones() as usize;
    for (name, rule, lead) in VARIANTS {
        let Some(w) = c.get(name) else { continue };
        let w = fracs(Some(w));
        let got = match f.candidates(&seen, &leads, &FourOpts { four: rule, lead }) {
            Ok(g) => g,
            Err(_) => {
                agree(t, "errors", false, at, max);
                continue;
            }
        };
        let fours: Vec<Vec<u8>> = got.iter().map(|x| x.0 .0.to_vec()).collect();
        agree(t, "candidates", fours == want && e <= 4 && got.len() == binom(6 - e, 4 - e), at, max);
        let s: f64 = got.iter().map(|x| x.1).sum();
        agree(t, "sums", (s - 1.0).abs() <= 1e-12, at, max);
        for x in &got {
            agree(t, "range", x.1 > 0.0 && x.1 <= 1.0, at, max);
        }
        agree(t, "combined count", got.len() == w.len(), at, max);
        for (g, w) in got.iter().zip(&w) {
            agree(t, "combined", close(g.1, *w), at, max);
        }
        if let Some(tf) = tf {
            agree(t, "true four", got.iter().any(|x| x.0 == tf), at, max);
        }
    }
}

/// Rust against a reference file of `check_fours.py` written from the same counts file.
fn fours_reference(text: &str, brings: &Brings, t: &mut Tally, max: usize) {
    let mut lines = text.lines();
    let header = lines.next().and_then(|l| Json::parse(l).ok());
    let ok_head = header.as_ref().is_some_and(|h| {
        let fours: Vec<Vec<u8>> = h.get("fours").and_then(|x| x.as_arr()).map_or(Vec::new(), |a| a.iter().map(|x| idx(Some(x))).collect());
        let pairs: Vec<Vec<u8>> = h.get("lead_pairs").and_then(|x| x.as_arr()).map_or(Vec::new(), |a| a.iter().map(|x| idx(Some(x))).collect());
        h.get("format").and_then(|x| x.as_f64()) == Some(1.0)
            && fours == Four::all().iter().map(|f| f.0.to_vec()).collect::<Vec<_>>()
            && pairs == Four([0, 1, 2, 3]).pairs().map(|(a, b)| vec![a, b]).to_vec()
    });
    agree(t, "header", ok_head, "reference header", max);
    let mut made: Vec<Option<Fours>> = Vec::new();
    for (n, line) in lines.enumerate() {
        let Ok(j) = Json::parse(line) else {
            agree(t, "lines", false, &format!("reference line {}", n + 1), max);
            continue;
        };
        if let Some(s) = j.get("side") {
            t.unit("reference sides");
            let at = format!("reference side {}", s.as_f64().unwrap_or(-1.0));
            let r = j.get("roster").and_then(|x| x.as_f64()).map_or(usize::MAX, |x| x as usize);
            match (made.get(r), j.get("error")) {
                (Some(None), Some(_)) => agree(t, "errors", true, &at, max),
                (Some(Some(f)), None) => {
                    let tf = j.get("true_four").map(|x| {
                        let v = idx(Some(x));
                        Four([v[0], v[1], v[2], v[3]])
                    });
                    for c in j.get("cases").and_then(|x| x.as_arr()).map_or(&[][..], |v| &v[..]) {
                        case(t, f, c, tf, &at, max);
                    }
                }
                _ => agree(t, "errors", false, &at, max),
            }
            continue;
        }
        t.unit("reference rosters");
        let at = format!("reference roster {}", made.len());
        if j.get("roster").and_then(|x| x.as_f64()) != Some(made.len() as f64) {
            agree(t, "lines", false, &at, max);
        }
        let ids: Option<Vec<SpeciesId>> = j.get("species").and_then(|x| x.as_arr()).and_then(|a| a.iter().map(|x| x.as_str().and_then(|s| SpeciesId::from_id(&to_id(s)))).collect());
        let Some(ids) = ids else {
            agree(t, "species", false, &at, max);
            made.push(None);
            continue;
        };
        let built = <[SpeciesId; 6]>::try_from(ids).ok().map(|r| Fours::new(&r, Some(brings)));
        let f = match (built, j.get("error")) {
            (None, Some(_)) | (Some(Err(_)), Some(_)) => {
                agree(t, "errors", true, &at, max);
                None
            }
            (Some(Ok(f)), None) => Some(f),
            _ => {
                agree(t, "errors", false, &at, max);
                None
            }
        };
        if let Some(f) = &f {
            for (kind, rule) in [("product", Rule::Product), ("pair", Rule::Pair)] {
                let got: Vec<f64> = Four::all().iter().map(|&x| f.weight(x, rule)).collect();
                let total: f64 = got.iter().sum();
                let want = fracs(j.get(kind));
                agree(t, kind, want.len() == got.len(), &at, max);
                for (g, w) in got.iter().zip(want) {
                    agree(t, kind, close(g / total, w), &at, max);
                }
            }
            let lead = j.get("lead").and_then(|x| x.as_arr()).map_or(&[][..], |v| &v[..]);
            agree(t, "lead", lead.len() == 15, &at, max);
            for (four, ws) in Four::all().into_iter().zip(lead) {
                for (g, w) in f.leads_of(four).iter().zip(fracs(Some(ws))) {
                    agree(t, "lead", close(*g, w), &at, max);
                }
            }
            for c in j.get("cases").and_then(|x| x.as_arr()).map_or(&[][..], |v| &v[..]) {
                case(t, f, c, None, &at, max);
            }
        }
        made.push(f);
    }
}

// --------------------------------------------------------------------------------------------- FIGURES

fn figures_game(src: &Src, g: usize, cx: &Ctx, t: &mut Tally) {
    let table = &cx.tables.table;
    let engine = src.picks.is_some();
    for seat in 0..2usize {
        let other = 1 - seat;
        for (k, &j) in asked_steps(&src.steps, seat).iter().enumerate() {
            let turn = bucket(src.steps[j].decision.as_ref().map_or(0, |d| d.turn));
            let c0 = call(src, cx.rs, seat, k, 8, g, cx.a.seed);
            let t0 = Instant::now();
            let Ok(p) = prepare(&c0) else { continue };
            t.val("FIGURES 5 microseconds to read the log to the decision (once per decision, all versions)", t0.elapsed().as_secs_f64() * 1e6);
            t.unit("decisions");
            // 6: why items may have moved
            let rec = &p.record;
            t.val("FIGURES 6 share of decisions with items free", p.free as u8 as f64);
            if p.free {
                t.rep(format!("FIGURES 6 decisions with items free, raised by: {}", free_cause(rec, seat)), 1.0);
            }
            for (cause, n) in &rec.unlisted_item_lines {
                t.rep(format!("FIGURES 6 item lines not on the reader's table, by cause: {}", cause), *n as f64);
            }
            // 1: candidates left per seen member
            let mons = &rec.sides[other].mons;
            let left = cands_left(&p, table);
            for i in 0..6 {
                if mons[i].seen {
                    let shown = mons[i].shown.moves.len().min(4);
                    t.val(format!("FIGURES 1 candidates left per seen member, turn {}", turn), left[i] as f64);
                    t.val(format!("FIGURES 1 candidates left per seen member, moves shown {}", shown), left[i] as f64);
                    t.val("FIGURES 1 share of seen members with none left (the fill makes them)", (left[i] == 0) as u8 as f64);
                } else {
                    t.val("FIGURES 1 table builds of an unseen member's species", table.get(mons[i].species).len() as f64);
                }
            }
            // 2, 3, 4, 5 at each V
            let truth = &src.sheets[other];
            let tf = true_four(src, other);
            let label = if engine { " (upper bound, table holds the truth)" } else { "" };
            for &v in &cx.a.versions {
                let o = Opts { versions: v, ..Opts::default() };
                let t1 = Instant::now();
                let Ok(list) = draw(&p, cx.rs, cx.tables, &o, c0.key) else { continue };
                if list.is_empty() {
                    continue;
                }
                t.val(format!("FIGURES 5 microseconds per version to draw, V {}", v), t1.elapsed().as_secs_f64() * 1e6 / list.len() as f64);
                for i in 0..6 {
                    let hit = list.iter().any(|x| same_build(&x.builds[i], &truth[i])) as u8 as f64;
                    let in_table = table.get(mons[i].species).iter().any(|c| same_build(&c.spec, &truth[i]));
                    let sw = if mons[i].seen { "seen" } else { "unseen" };
                    t.val(format!("FIGURES 2 true build among the versions{}, V {}, all members", label, v), hit);
                    t.val(format!("FIGURES 2 true build among the versions{}, V {}, {} members", label, v, sw), hit);
                    t.val(format!("FIGURES 2 true build in the table (the upper bound){}, V {}", label, v), in_table as u8 as f64);
                    if in_table {
                        t.val(format!("FIGURES 2 true build among the versions{}, V {}, members whose true build is in the table", label, v), hit);
                    }
                }
                let six = list.iter().any(|x| (0..6).all(|i| same_build(&x.builds[i], &truth[i])));
                t.val(format!("FIGURES 2 all six matched by one version{}, V {}", label, v), six as u8 as f64);
                if let Some(tf) = tf {
                    t.val(format!("FIGURES 2 true four among the versions' fours, V {}", v), list.iter().any(|x| x.four == tf) as u8 as f64);
                    let mass: f64 = list.iter().filter(|x| x.four == tf).map(|x| x.weight).sum();
                    t.val(format!("FIGURES 3 weight of the true four's versions, V {}, turn {}", v, turn), mass);
                }
                // every fourth decision: the replay per version, fresh and found kept
                if k % 4 != 0 {
                    continue;
                }
                let cache = Mutex::new(VersionCache::new());
                let c = VersionsCall { opts: o, ..c0.clone() };
                let mut all = vec![true_version(src, other, list[0].four)];
                all.extend(list.iter().cloned());
                let t2 = Instant::now();
                let Ok(b) = assemble(&c, &p, all.clone(), None, Some(&cache), [0; 6]) else { continue };
                let fresh = t2.elapsed().as_secs_f64() * 1e6;
                let t3 = Instant::now();
                let _ = assemble(&c, &p, all, None, Some(&cache), [0; 6]);
                let kept = t3.elapsed().as_secs_f64() * 1e6;
                let n = b.len().max(1) as f64;
                let steps = b.replays.first().map_or(1, |r| r.steps.max(1)) as f64;
                t.val(format!("FIGURES 5 microseconds per version to replay and make the slot, V {}, without the kept replays", v), fresh / n);
                t.val(format!("FIGURES 5 microseconds per version and replayed step (one State built), V {}", v), fresh / n / steps);
                t.val(format!("FIGURES 5 microseconds per version to make the slot, V {}, replays found kept", v), kept / n);
                let hist: usize = b.replays.iter().map(|r| r.history.len()).sum();
                t.val(format!("FIGURES 5 bytes per version slot (slot, then kept history observations), V {}", v), (std::mem::size_of::<DSlot>() + hist / b.replays.len().max(1) * std::mem::size_of::<DOpen>()) as f64);
                let kept: usize = b.replays.iter().map(|r| kept_bytes(r)).sum();
                t.val(format!("FIGURES 5 bytes per kept replay (the estimate the cache counts against its cap of {} MiB), V {}", CACHE_BYTES >> 20, v), (kept / b.replays.len().max(1)) as f64);
                for r in 1..b.len() {
                    if b.masked[r] != b.masked[0] {
                        let ab: Vec<&str> = (0..6).filter(|&i| b.list[r].builds[i].ability != truth[i].ability).map(|i| b.list[r].builds[i].ability.data().name).collect();
                        t.rep(format!("FIGURES 4 versions whose engine mask for our seat differs from the true-sheet version's, V {}, guessed abilities that differ: {}", v, if ab.is_empty() { "none".to_string() } else { ab.join(", ") }), 1.0);
                    }
                }
                *t.units.entry(format!("FIGURES 4 versions compared, V {}", v)).or_default() += b.len().saturating_sub(1);
            }
        }
    }
}

// --------------------------------------------------------------------------------------------- main

fn print_tally(t: &Tally, title: &str) -> usize {
    for (k, n) in &t.units {
        println!("{} units: {} {}", title, k, n);
    }
    for (k, v) in &t.vals {
        let n = v.len() as f64;
        let mean = v.iter().sum::<f64>() / n.max(1.0);
        let var = v.iter().map(|x| (x - mean) * (x - mean)).sum::<f64>() / (n - 1.0).max(1.0);
        let mut s = v.clone();
        s.sort_by(|a, b| a.total_cmp(b));
        let p90 = s.get(((n * 0.9) as usize).min(s.len().saturating_sub(1))).copied().unwrap_or(0.0);
        println!("{}: mean {:.4} +- {:.4} (two standard errors) p90 {:.3} units {}", k, mean, 2.0 * (var / n.max(1.0)).sqrt(), p90, v.len());
    }
    for (k, v) in &t.rep {
        println!("{} {} (reported)", k, v);
    }
    let mut bad = 0;
    for (k, n) in &t.fail {
        println!("{} {} (must be 0)", k, n);
        bad += n;
    }
    for (k, v) in &t.ex {
        for x in v {
            println!("EXAMPLE {}: {}", k, x);
        }
    }
    bad
}

/// FOURS, SLOTS and FIGURES, and every section on the set; the process's exit code.
pub(super) fn main(a: &Args) -> i32 {
    let start = Instant::now();
    let cap = Duration::from_secs(a.max_seconds);
    let set = a.set.as_ref().map(|d| read_set(d));
    let ruleset = set.as_ref().and_then(|s| s.ruleset.clone()).unwrap_or_else(|| a.ruleset.clone());
    let rs = Ruleset::load(&ruleset).unwrap_or_else(|e| fail(&format!("ruleset: {}", e)));
    let legal = Legal::new(&rs);
    let read = |p: &Option<String>| p.as_ref().map(|p| std::fs::read_to_string(p).unwrap_or_else(|e| fail(&format!("{}: {}", p, e))));
    let (bt, bb) = (read(&a.builds), read(&a.brings));
    let tables = VersionTables::read(bt.as_deref(), bb.as_deref()).unwrap_or_else(|e| fail(&e));
    let brings = tables.brings.clone().unwrap_or_default();
    let cx = Ctx { a, rs: &rs, tables: &tables, max: a.examples };
    let (teams, bad_teams) = if set.is_none() { load(&a.teams) } else { (Vec::new(), 0) };
    if set.is_none() && teams.is_empty() {
        fail("no team of six sets in the team files");
    }
    let n = set.as_ref().map_or(a.games, |s| s.games.len().min(a.games));
    let held_only = a.section == Section::Figures && set.is_some();
    let f = |k: usize, t: &mut Tally| {
        if held_only && !set.as_ref().is_some_and(|s| s.games[k].held_out) {
            return;
        }
        t.games += 1;
        let src = match &set {
            Some(s) => set_src(s, k),
            None => engine_src(&teams, a.seed, k),
        };
        let src = match src {
            Ok(s) => s,
            Err(e) => {
                *t.left.entry(e).or_default() += 1;
                return;
            }
        };
        match a.section {
            Section::Slots => slots_game(&src, k, &cx, t),
            Section::Fours => fours_game(&src, &brings, t, a.examples),
            Section::Figures => figures_game(&src, k, &cx, t),
            Section::Reveals => {
                let pair: [&[MonSpec]; 2] = [&src.sheets[0], &src.sheets[1]];
                let picks = [src.read[0].order, src.read[1].order];
                t.reveals.merge(ingest::reveal::check::game(&src.steps, &src.lines, pair, &picks, &src.label, a.examples), a.examples);
                let mut c = Counts::default();
                reveal_kinds(&src.steps, &mut c);
                for (k, v) in c.reveal_kinds {
                    *t.reveal_kinds.entry(k).or_default() += v;
                }
            }
            Section::Draw => {
                let dcx = DrawCtx { table: &tables.table, brings: &brings, legal: &legal, vs: &a.versions, seed: a.seed, max: a.examples };
                let picks = [src.read[0].order, src.read[1].order];
                let gm = Game { lines: src.lines.clone(), read: src.read, steps: src.steps.clone() };
                let mut c = Counts { draw: vec![DrawV::default(); a.versions.len()], ..Counts::default() };
                draw_game(&gm, &src.sheets, &picks, k, &dcx, &mut c);
                for (x, y) in t.draw.iter_mut().zip(&c.draw) {
                    x.merge(y);
                }
                // the draw's examples name an engine game; here it is a game of the set
                for (k, v) in c.examples {
                    let e = t.ex.entry(k).or_default();
                    e.extend(v.into_iter().map(|x| x.replacen("engine game ", "set game ", 1)));
                    e.truncate(a.examples);
                }
            }
            Section::Guess => {}
        }
    };
    // the run, on `threads` threads, stopped between games at the cap
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let stopped = AtomicBool::new(false);
    let total = Mutex::new(Tally { draw: vec![DrawV::default(); a.versions.len()], ..Tally::default() });
    std::thread::scope(|s| {
        for _ in 0..a.threads.max(1) {
            s.spawn(|| {
                let mut mine = Tally { draw: vec![DrawV::default(); a.versions.len()], ..Tally::default() };
                loop {
                    if start.elapsed() >= cap {
                        stopped.store(true, Ordering::Relaxed);
                        break;
                    }
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    if k >= n {
                        break;
                    }
                    f(k, &mut mine);
                    done.fetch_add(1, Ordering::Relaxed);
                }
                total.lock().unwrap_or_else(|e| e.into_inner()).merge(mine, a.examples);
            });
        }
    });
    let t = total.into_inner().unwrap_or_else(|e| e.into_inner());
    let secs = start.elapsed().as_secs_f64();
    match &set {
        Some(s) => println!(
            "SOURCE set games {} of {} (held out {}) threads {} ruleset {}",
            n,
            s.games.len(),
            s.games.iter().filter(|g| g.held_out).count(),
            a.threads,
            if s.ruleset.is_some() { "the set's own" } else { "none named, the default" }
        ),
        None => println!("SOURCE engine games {} seed {} threads {} teams of six {} not loaded {} (written with exact HP)", a.games, a.seed, a.threads, teams.len(), bad_teams),
    }
    if a.builds.is_some() || a.brings.is_some() {
        println!("TABLES {}", tables_name(&a.builds, &a.brings));
    }
    println!("GAMES read {} left out {}", t.games, t.left.values().sum::<usize>());
    for (k, v) in &t.left {
        println!("  {:70} {}", k, v);
    }
    let mut bad = 0usize;
    match a.section {
        Section::Slots => {
            bad += print_tally(&t, "SLOTS");
            let u = |k: &str| t.units.get(k).copied().unwrap_or(0);
            let mins: Vec<(&str, usize)> = if set.is_some() {
                vec![("set games", SLOTS_MIN_SET_GAMES)]
            } else {
                vec![("engine games", SLOTS_MIN_ENGINE_GAMES), ("turn decisions", SLOTS_MIN_TURNS), ("replace decisions", SLOTS_MIN_REPLACES)]
            };
            for (k, m) in mins {
                println!("SLOTS {} {} (minimum {}{})", k, u(k), m, if u(k) < m { ", below" } else { "" });
                bad += (u(k) < m) as usize;
            }
        }
        Section::Fours => {
            match &a.reference {
                Some(r) => {
                    let text = std::fs::read_to_string(r).unwrap_or_else(|e| fail(&format!("reference: {}", e)));
                    let mut rt = Tally::default();
                    fours_reference(&text, &brings, &mut rt, a.examples);
                    bad += print_tally(&rt, "FOURS reference");
                }
                None => {
                    println!("FOURS reference: none given (--reference FILE, written by tools/showdown/check_fours.py from the same counts file): not a pass");
                    bad += 1;
                }
            }
            bad += print_tally(&t, "FOURS");
            let rosters = t.units.get("rosters (sides)").copied().unwrap_or(0);
            let m = if set.is_some() { FOURS_MIN_SET } else { FOURS_MIN_ENGINE };
            println!("FOURS rosters (sides) {} (minimum {}{})", rosters, m, if rosters < m { ", below" } else { "" });
            bad += (rosters < m) as usize;
        }
        Section::Figures => {
            println!("FIGURES (no threshold) on {}", if set.is_some() { "the held-out games" } else { "engine games" });
            print_tally(&t, "FIGURES");
        }
        Section::Reveals => {
            let (lines, failed) = ingest::reveal::check::report(&t.reveals, SET_REVEALS_MIN_GAMES);
            for l in lines {
                println!("{}", l);
            }
            println!("REVEALS members of the other side (decision, observer, member) by what the record shows:");
            for (k, n) in &t.reveal_kinds {
                println!("  {:60} {}", k, n);
            }
            let below: Vec<&str> = ingest::reveal::check::COVERAGE.iter().filter(|(k, min)| t.reveals.coverage.get(k).copied().unwrap_or(0) < *min).map(|x| x.0).collect();
            println!("REVEALS coverage units below their minimum {} (reported on the set: its games are not chosen)", below.len());
            let short = (t.reveals.games < SET_REVEALS_MIN_GAMES) as usize;
            println!("REVEALS set games read {} (minimum {}{})", t.reveals.games, SET_REVEALS_MIN_GAMES, if short == 1 { ", below" } else { "" });
            bad += failed + short;
            for (k, v) in &t.ex {
                for x in v {
                    println!("EXAMPLE {}: {}", k, x);
                }
            }
        }
        Section::Draw => {
            let c = Counts { draw: t.draw.clone(), ..Counts::default() };
            bad += report_draw(&c, &a.versions, &tables.table, &brings, &tables_name(&a.builds, &a.brings));
            for (k, v) in &t.ex {
                for x in v {
                    println!("EXAMPLE {}: {}", k, x);
                }
            }
        }
        Section::Guess => fail("GUESS runs on engine games only"),
    }
    println!("TIME {:.1} seconds", secs);
    if stopped.load(Ordering::Relaxed) {
        println!("STOPPED after {} games: not a pass", done.load(Ordering::Relaxed));
        return 2;
    }
    println!("RESULT {} (counts that must be 0 or units below a minimum: {})", if bad == 0 { "pass" } else { "FAIL" }, bad);
    (bad != 0) as i32
}

/// `--section all`: every section of the source in turn, each run as a child of this tool with the same
/// arguments and the time left; None when another section is asked. Exit: 2 when a section stopped or did not
/// run, else 1 when one failed, else 0.
pub(super) fn all() -> Option<i32> {
    let argv: Vec<String> = std::env::args().collect();
    let at = argv.iter().position(|x| x == "--section")?;
    if argv.get(at + 1).map(String::as_str) != Some("all") {
        return None;
    }
    let value = |flag: &str| argv.iter().position(|x| x == flag).and_then(|i| argv.get(i + 1)).cloned();
    let cap: u64 = value("--max-seconds").and_then(|s| s.parse().ok()).unwrap_or(540);
    if cap > 600 {
        fail("--max-seconds is at most 600");
    }
    let sections: &[&str] = match value("--source").as_deref() {
        Some("set") => &["reveals", "fours", "draw", "slots", "figures"],
        _ => &["guess", "reveals", "fours", "draw", "slots", "figures"],
    };
    let exe = std::env::current_exe().unwrap_or_else(|e| fail(&format!("this tool's path: {}", e)));
    let start = Instant::now();
    let mut worst = 0;
    for s in sections {
        let left = cap.saturating_sub(start.elapsed().as_secs());
        if left == 0 {
            println!("SECTION {}: not run, no time left: not a pass", s.to_uppercase());
            worst = 2;
            continue;
        }
        let mut args: Vec<String> = Vec::new();
        let mut i = 1;
        while i < argv.len() {
            match argv[i].as_str() {
                "--section" | "--max-seconds" => i += 2,
                x => {
                    args.push(x.to_string());
                    i += 1;
                }
            }
        }
        args.extend(["--section".to_string(), s.to_string(), "--max-seconds".to_string(), left.to_string()]);
        let mut c = std::process::Command::new(&exe);
        c.args(&args);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // no console window of its own
            c.creation_flags(0x0800_0000);
        }
        println!("== SECTION {}", s.to_uppercase());
        let code = match c.output() {
            Ok(o) => {
                print!("{}", String::from_utf8_lossy(&o.stdout));
                eprint!("{}", String::from_utf8_lossy(&o.stderr));
                o.status.code().unwrap_or(2)
            }
            Err(e) => {
                println!("SECTION {}: not run ({})", s.to_uppercase(), e);
                2
            }
        };
        println!("== SECTION {} exit {}", s.to_uppercase(), code);
        worst = if worst == 2 || code == 2 { 2 } else { worst.max(code.min(1)) };
    }
    println!("RESULT all sections: {}", match worst { 0 => "pass", 1 => "FAIL", _ => "STOPPED or not run: not a pass" });
    Some(worst)
}
