//! The guessed versions of one decision as per-seat games (`versions_for`): the log read, the
//! decision of our seat chosen, the hidden side's versions drawn (`draw::versions`), each replayed
//! with its own picks and made a slot, and the slots made cells (`DCells::from_slots`). `DVersions`
//! plays them as a child of `expand` does, with two rules of its own while a version still waits on
//! its first decision: a turn is played through `expand` only (`act` is refused), and our seat's
//! pairs are those of its masked set. A decision where our seat has exactly one pair is refused
//! with the named reason `single_pair` (the game plays that pair). With a given mask that refusal
//! is the mask's alone: where the mask holds two or more pairs, a version leaving our seat one is
//! dropped and counted (`versions_dropped_single_pair`), and the call is refused only when none is
//! left (`no_version_left`).

use super::track::{digest, CacheCounts, VersionCache};
use super::{follow_steps, from_version, is_single_pair, is_version_one_pair, masked_pairs, replay, single_pair_error, Replayed, VersionParts};
use crate::complete::BuildKind;
use crate::doubles::cells::{DCells, DCellsCtx};
use crate::doubles::open::DOpenBatch;
use crate::doubles::versions::draw::{versions, Opts, Version, VersionsIn};
use crate::doubles::versions::fours::{Brings, Four, Rule};
use crate::doubles::{describe, unpair, DConfig, DCounters, DCtx, DKind, DSlot, N_PAIRS};
use crate::ruleset::Ruleset;
use crate::sets::BuildTable;
use crate::teams::{mix, TeamPool};
use cg_engine::sim::data::SpeciesId;
use cg_engine::sim::MonSpec;
use ingest::follow::{self, DBattle, Step};
use ingest::guess::{check_guess, Guess};
use ingest::line::{parse, Line};
use ingest::picks::{infer, refusal, rosters, with_true, Picks, WithTrueError};
use ingest::reveal::{excluded, items_free};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// The most earlier decisions `history` gives.
pub const HISTORY_MAX: usize = 15;

/// The tables a call reads (none: every rate 0.5, every build the fill's), and the finished replays
/// kept.
#[derive(Default)]
pub struct VersionTables {
    /// the builds table
    pub table: BuildTable,
    /// the counts file of brings and leads
    pub brings: Option<Brings>,
    /// the finished replays kept
    pub cache: Mutex<VersionCache>,
}

impl VersionTables {
    /// From the texts of a builds file and a counts file.
    pub fn read(builds: Option<&str>, brings: Option<&str>) -> Result<VersionTables, String> {
        let table = match builds {
            Some(t) => BuildTable::from_json(t).map_err(|e| format!("builds: {}", e))?,
            None => BuildTable::default(),
        };
        let brings = match brings {
            Some(t) => Some(Brings::from_json(t).map_err(|e| format!("brings: {}", e))?),
            None => None,
        };
        Ok(VersionTables { table, brings, cache: Mutex::new(VersionCache::new()) })
    }
}

/// The options of the one name: `four=product|pair`, `lead=0|1`, `clause=0|1`, `fix=0|1`,
/// `versions=N`, separated by commas or spaces. `versions` is the argument's setting; given in both
/// and different is an error.
pub fn parse_options(text: &str, versions: Option<usize>) -> Result<Opts, String> {
    let mut o = Opts::default();
    let mut v_opt: Option<usize> = None;
    for part in text.split(|c: char| c == ',' || c.is_whitespace()).filter(|p| !p.is_empty()) {
        let (k, v) = part.split_once('=').ok_or_else(|| format!("options: '{}' is not name=value", part))?;
        let flag = |v: &str| match v {
            "0" => Ok(false),
            "1" => Ok(true),
            _ => Err(format!("options: {}={} (0 or 1)", k, v)),
        };
        match k {
            "four" => {
                o.four = match v {
                    "product" => Rule::Product,
                    "pair" => Rule::Pair,
                    _ => return Err(format!("options: four={} (product or pair)", v)),
                }
            }
            "lead" => o.lead = flag(v)?,
            "clause" => o.clause = flag(v)?,
            "fix" => o.fix = flag(v)?,
            "versions" => v_opt = Some(v.parse().map_err(|_| format!("options: versions={} is not a number", v))?),
            _ => return Err(format!("options: unknown name '{}'", k)),
        }
    }
    o.versions = match (versions, v_opt) {
        (Some(a), Some(b)) if a != b => return Err(format!("options: versions={} and the argument versions={} differ", b, a)),
        (Some(a), _) | (None, Some(a)) => a,
        (None, None) => o.versions,
    };
    if o.versions == 0 {
        return Err("versions: 0 (at least 1)".into());
    }
    Ok(o)
}

/// One call's inputs.
#[derive(Clone)]
pub struct VersionsCall<'a> {
    /// Showdown lines up to the line that settles the decision of `seat`
    pub lines: &'a [String],
    /// our seat, 0 or 1
    pub seat: u8,
    /// the ruleset of the battle
    pub ruleset: &'a Ruleset,
    /// our six sets, exact
    pub own_team: &'a [MonSpec; 6],
    /// which of the seat's asked decisions, counted from 0 (None: the last)
    pub decision: Option<usize>,
    /// our four as roster indices (None: read from the log)
    pub own_four: Option<[u8; 4]>,
    /// the game's own pair mask for our seat
    pub own_options: Option<[[u8; 45]; 45]>,
    /// the draw options
    pub opts: Opts,
    /// the episode number the slots carry
    pub episode: u64,
    /// the per-battle key of the draw
    pub key: u64,
    /// worker threads for the cells
    pub threads: usize,
}

/// The log read to the decision: what the draws and the replays read.
#[derive(Clone, Debug)]
pub struct Prepared {
    /// the lines read
    pub lines: Vec<Line>,
    /// our seat
    pub seat: usize,
    /// our four as roster indices
    pub our_four: [u8; 4],
    /// the hidden side's picks as read (leads, seen)
    pub their: Picks,
    /// the hidden side's species by roster index
    pub roster: [SpeciesId; 6],
    /// the record at the decision
    pub record: DBattle,
    /// the hidden side's members seen (roster indices)
    pub seen: Vec<u8>,
    /// items may have changed hands
    pub free: bool,
}

fn root(s: SpeciesId) -> SpeciesId {
    let d = s.data();
    d.mega_from.map_or(d.base_species, |m| m.data().base_species)
}

fn picks_err(e: WithTrueError) -> String {
    match e {
        WithTrueError::Refused(r) => format!("the log is refused: {}", r.text()),
        WithTrueError::NotAmongTrue => "a member that came out is not among the four given".into(),
    }
}

/// The picks of both sides with our four and the hidden side's `four`.
fn picks_with(lines: &[Line], seat: usize, ours: [u8; 4], four: [u8; 4]) -> Result<[Picks; 2], String> {
    let mut t = [[0u8; 4]; 2];
    t[seat] = ours;
    t[1 - seat] = four;
    with_true(lines, &t).map_err(picks_err)
}

/// Reads the log up to the chosen decision (errors name where).
pub fn prepare(call: &VersionsCall) -> Result<Prepared, String> {
    let seat = call.seat as usize;
    if seat > 1 {
        return Err(format!("seat {} (0 or 1)", call.seat));
    }
    if let Some(f) = call.own_four {
        if let Some(&x) = f.iter().find(|&&x| x > 5) {
            return Err(format!("own_four: {} is not a roster index (0 to 5)", x));
        }
        if (1..4).any(|i| f[..i].contains(&f[i])) {
            return Err(format!("own_four: {:?} repeats a member", f));
        }
    }
    let mut lines = Vec::with_capacity(call.lines.len());
    for (i, t) in call.lines.iter().enumerate() {
        if !t.starts_with('|') {
            return Err(format!("lines: line {} is not a protocol line", i));
        }
        lines.push(parse(t).map_err(|_| format!("lines: line {} does not parse", i))?);
    }
    prepare_lines(call, lines)
}

fn prepare_lines(call: &VersionsCall, lines: Vec<Line>) -> Result<Prepared, String> {
    let seat = call.seat as usize;
    let other = 1 - seat;
    if let Some(r) = refusal(&lines) {
        return Err(format!("the log is refused: {}", r.text()));
    }
    let ro = rosters(&lines).map_err(|r| format!("the log is refused: {}", r.text()))?;
    for side in 0..2 {
        if ro[side].len() != 6 {
            return Err(format!("roster: side {} shows {} members, not six", side + 1, ro[side].len()));
        }
        for i in 0..6 {
            if (0..i).any(|j| root(ro[side][j]) == root(ro[side][i])) {
                return Err(format!("roster: side {} holds two members of one species", side + 1));
            }
        }
    }
    for (i, s) in call.own_team.iter().enumerate() {
        if s.nmoves == 0 {
            return Err(format!("own_team: member {} is not a full set", i));
        }
        if root(s.species) != root(ro[seat][i]) {
            return Err(format!("own_team: member {} ({}) is not the log's member {} ({})", i, s.species.data().name, i, ro[seat][i].data().name));
        }
    }
    let read = infer(&lines).map_err(|r| format!("the log is refused: {}", r.text()))?;
    if read[other].leads[0] == read[other].leads[1] || read[seat].leads[0] == read[seat].leads[1] {
        return Err("fewer than two leads shown: no versions before both leads are out".into());
    }
    let our_four = call.own_four.unwrap_or(read[seat].order);
    let base = picks_with(&lines, seat, our_four, read[other].order).map_err(|e| format!("own_four: {}", e))?;
    let order = [base[0].order, base[1].order];
    let steps = follow_steps(&lines, order, [base[0].mirror, base[1].mirror])?;
    let asked: Vec<usize> = (1..steps.len()).filter(|&j| steps[j].decision.as_ref().is_some_and(|d| d.asked[seat])).collect();
    if let Some(k) = call.decision {
        let &t = asked.get(k).ok_or_else(|| format!("decision: {} asked, the seat was asked {} times", k, asked.len()))?;
        if t + 1 < steps.len() {
            let at = steps[t].decision.as_ref().expect("asked").at_line;
            let cut: Vec<Line> = lines[..at.min(lines.len())].to_vec();
            return prepare_lines(&VersionsCall { decision: None, ..call.clone() }, cut);
        }
    }
    let last = steps.len().checked_sub(1).filter(|&l| l >= 1).ok_or("no decision in the log")?;
    if asked.last() != Some(&last) {
        return Err("the last decision does not ask the seat".into());
    }
    let record = steps[last].record.clone().ok_or("the last step has no record")?;
    let mons = &record.sides[other].mons;
    if mons.len() != 6 {
        return Err(format!("the hidden side has {} records, not six", mons.len()));
    }
    let roster: [SpeciesId; 6] = std::array::from_fn(|i| mons[i].species);
    let seen: Vec<u8> = (0..6u8).filter(|&i| mons[i as usize].seen).collect();
    let free = items_free(&record, call.own_team, our_four, seat);
    Ok(Prepared { lines, seat, our_four, their: read[other], roster, record, seen, free })
}

/// The version draws of a prepared decision.
pub fn draw(p: &Prepared, rs: &Ruleset, tables: &VersionTables, opts: &Opts, key: u64) -> Result<Vec<Version>, String> {
    let inp = VersionsIn { roster: p.roster, mons: &p.record.sides[1 - p.seat].mons, seen: &p.seen, leads: p.their.leads, free: p.free, ruleset: rs };
    versions(&inp, &tables.table, tables.brings.as_ref(), opts, key)
}

/// Table builds of each hidden member that pass the reveals.
pub fn cands_left(p: &Prepared, table: &BuildTable) -> [i32; 6] {
    let mons = &p.record.sides[1 - p.seat].mons;
    std::array::from_fn(|i| table.get(p.roster[i]).iter().filter(|c| excluded(&mons[i], &c.spec, p.free).is_none()).count() as i32)
}

/// The versions of one decision as games: drawn, replayed, made slots and cells (module doc). A
/// given mask with exactly one pair is refused as `single_pair` before anything is drawn.
pub fn versions_for(call: &VersionsCall, tables: &VersionTables) -> Result<DVersions, String> {
    // a shortcut only: `from_version` refuses the same per version; this skips the draw and names
    // no version
    if call.own_options.is_some_and(|m| m.iter().flatten().filter(|x| **x != 0).count() == 1) {
        return Err(single_pair_error());
    }
    let p = prepare(call)?;
    let list = draw(&p, call.ruleset, tables, &call.opts, call.key)?;
    assemble(call, &p, list, None, Some(&tables.cache), cands_left(&p, &tables.table))
}

/// Each version's brought order and mirror, from its four.
pub fn orders(p: &Prepared, list: &[Version]) -> Result<Vec<(follow::Picks, [bool; 2])>, String> {
    list.iter()
        .map(|v| {
            let pk = picks_with(&p.lines, p.seat, p.our_four, v.four.0)?;
            Ok(([pk[0].order, pk[1].order], [pk[0].mirror, pk[1].mirror]))
        })
        .collect()
}

/// `versions_for` from a prepared decision and a list of versions (the tools give their own, such
/// as the true sheet); `order_of` replaces each version's brought order and mirror (None: from its
/// four).
pub fn assemble(call: &VersionsCall, p: &Prepared, list: Vec<Version>, order_of: Option<Vec<(follow::Picks, [bool; 2])>>, cache: Option<&Mutex<VersionCache>>, cands: [i32; 6]) -> Result<DVersions, String> {
    let seat = p.seat;
    let ov = &call.ruleset.overrides;
    let order_of = match order_of {
        Some(o) if o.len() == list.len() => o,
        Some(_) => return Err("one order per version".into()),
        None => orders(p, &list)?,
    };
    let n = list.len();
    let nlines = p.lines.len();
    let battle = (call.key, seat);
    let sheets_of = |v: &Version| -> [[MonSpec; 6]; 2] {
        let mut s = [*call.own_team, *call.own_team];
        s[1 - seat] = v.builds;
        s
    };
    let digests: Vec<u64> = (0..n).map(|g| {
        let s = sheets_of(&list[g]);
        digest(call.key, seat, [&s[0], &s[1]], &order_of[g].0, order_of[g].1, ov)
    }).collect();
    let mut done: Vec<Option<Arc<Replayed>>> = vec![None; n];
    let before = cache.map(|c| c.lock().unwrap_or_else(|e| e.into_inner()).counts).unwrap_or_default();
    if let Some(c) = cache {
        let mut c = c.lock().unwrap_or_else(|e| e.into_inner());
        for g in 0..n {
            done[g] = c.get(battle, digests[g], nlines);
        }
    }
    // the reader's steps once per brought order (they do not read the builds)
    let mut steps_of: HashMap<(follow::Picks, [bool; 2]), Arc<Vec<Step>>> = HashMap::new();
    for g in 0..n {
        if done[g].is_none() && !steps_of.contains_key(&order_of[g]) {
            let s = follow_steps(&p.lines, order_of[g].0, order_of[g].1).map_err(|e| format!("version {}: {}", g, e))?;
            steps_of.insert(order_of[g], Arc::new(s));
        }
    }
    let todo: Vec<usize> = (0..n).filter(|&g| done[g].is_none()).collect();
    let out: Vec<Mutex<Option<Result<Replayed, String>>>> = (0..todo.len()).map(|_| Mutex::new(None)).collect();
    let next = AtomicUsize::new(0);
    let work = || loop {
        let k = next.fetch_add(1, Ordering::Relaxed);
        if k >= todo.len() {
            break;
        }
        let g = todo[k];
        let s = sheets_of(&list[g]);
        let r = replay(&steps_of[&order_of[g]], order_of[g].0, [&s[0], &s[1]], seat, ov);
        *out[k].lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
    };
    let threads = call.threads.clamp(1, todo.len().max(1));
    if threads > 1 {
        std::thread::scope(|sc| {
            for _ in 0..threads {
                sc.spawn(work);
            }
        });
    } else {
        work();
    }
    for (k, &g) in todo.iter().enumerate() {
        let r = out[k].lock().unwrap_or_else(|e| e.into_inner()).take().expect("replayed");
        let r = Arc::new(r.map_err(|e| format!("version {}: {}", g, e))?);
        if let Some(c) = cache {
            c.lock().unwrap_or_else(|e| e.into_inner()).put(battle, digests[g], nlines, r.clone());
        }
        done[g] = Some(r);
    }
    let after = cache.map(|c| c.lock().unwrap_or_else(|e| e.into_inner()).counts).unwrap_or_default();
    let all_replays: Vec<Arc<Replayed>> = done.into_iter().map(|r| r.expect("every version replayed")).collect();
    let cfg = DConfig::default();
    let pool = Arc::new(TeamPool::default());
    let mut counters = DCounters::default();
    let mut slots: Vec<DSlot> = Vec::with_capacity(n);
    let mut masked = Vec::with_capacity(n);
    let mut lost = Vec::with_capacity(n);
    let mut kept: Vec<usize> = Vec::with_capacity(n);
    let mut dropped = 0u32;
    for g in 0..n {
        let replays = &all_replays;
        let r = &replays[g];
        let s = sheets_of(&list[g]);
        let parts = VersionParts {
            state: r.state,
            rosters: s,
            team_ids: [0, 1],
            picks: order_of[g].0,
            views: r.views,
            open_views: r.open_views,
            ours: seat as u8,
            kind: r.kind,
            ours_mask: call.own_options,
            rows: r.rows.clone(),
            episode: call.episode,
            episode_seed: mix(call.key, call.episode),
            decision: r.decision,
            steps: r.steps,
        };
        let mut cx = DCtx { cfg: &cfg, pool: &pool, c: &mut counters };
        let slot = match from_version(&mut cx, parts) {
            Ok(s) => s,
            // the given mask holds more: this version contradicts the game, so it is left out
            Err(e) if is_version_one_pair(&e) => {
                dropped += 1;
                continue;
            }
            Err(e) if is_single_pair(&e) => return Err(format!("{} (version {})", single_pair_error(), g)),
            Err(e) => return Err(format!("version {}: {}", g, e)),
        };
        kept.push(g);
        let own = crate::doubles::layout::pair_mask(&slot.truth[seat]);
        let m = match &call.own_options {
            Some(om) => masked_pairs(&slot.truth[seat], om),
            None => own,
        };
        lost.push(match &call.own_options {
            Some(om) => (0..N_PAIRS).filter(|&k| om[k / 45][k % 45] != 0 && !own[k]).count() as u32,
            None => 0,
        });
        masked.push(Box::new(m));
        slots.push(slot);
    }
    if slots.is_empty() && dropped > 0 {
        return Err(format!("{}: every drawn version leaves our seat one pair where the given mask holds more ({} dropped)", NO_VERSION_LEFT, dropped));
    }
    let list: Vec<Version> = kept.iter().map(|&g| list[g].clone()).collect();
    let replays: Vec<Arc<Replayed>> = kept.iter().map(|&g| all_replays[g].clone()).collect();
    let n = list.len();
    let ctx = DCellsCtx { cfg, pool, workers: None, threads: 1 };
    let cells = DCells::from_slots(ctx, slots)?;
    let mons = &p.record.sides[1 - seat].mons;
    let mut rejected: Vec<(u8, &'static str, &'static str)> = Vec::new();
    for v in &list {
        for r in check_guess(&p.record, 1 - seat, &Guess { builds: v.builds }, p.free) {
            let x = (r.roster, r.field.name(), r.reason);
            if !rejected.contains(&x) {
                rejected.push(x);
            }
        }
    }
    let _ = mons;
    let ids: Vec<String> = list.iter().map(|v| v.id()).collect();
    Ok(DVersions {
        cells,
        ours: seat as u8,
        at_origin: vec![true; n],
        masked,
        lost,
        given: call.own_options.is_some(),
        weights: list.iter().map(|v| v.weight as f32).collect(),
        version_hash: ids.iter().map(|i| crate::doubles::versions::draw::version_hash(i)).collect(),
        ids,
        their_four: list.iter().map(|v| v.four.0.map(|x| x as i32)).collect(),
        their_seen: (0..n).map(|_| std::array::from_fn(|i| p.seen.contains(&(i as u8)) as u8)).collect(),
        build_kind: list.iter().map(|v| v.kinds.map(kind_code)).collect(),
        evidence: list.iter().map(|v| v.passed_over.map(|k| [k[0], k[2], k[1], k[3], k[4]].map(|x| x as i32))).collect(),
        cands_left: cands,
        rejected,
        cache: CacheCounts { hits: after.hits - before.hits, misses: after.misses - before.misses, digest_misses: after.digest_misses - before.digest_misses },
        free: p.free,
        replays,
        list,
        versions_dropped_single_pair: dropped,
    })
}

/// The named reason of a call whose drawn versions were all dropped (each left our seat one pair).
pub const NO_VERSION_LEFT: &str = "no_version_left";

/// The `build_kind` code: given 0, exact 1, matched 2, generated 3.
pub fn kind_code(k: BuildKind) -> u8 {
    BuildKind::ALL.iter().position(|x| *x == k).unwrap_or(3) as u8
}

/// The versions of one decision as cells, with their arrays.
pub struct DVersions {
    /// one cell per version
    pub cells: DCells,
    /// the versions, in cell order
    pub list: Vec<Version>,
    /// our seat
    pub ours: u8,
    /// a version not yet acted on waits on its first decision
    pub at_origin: Vec<bool>,
    /// our seat's pairs at the first decision: the State's legal pairs, and the given mask's
    pub masked: Vec<Box<[bool; N_PAIRS]>>,
    /// pairs the given mask allows and the version's State refuses
    pub lost: Vec<u32>,
    /// a pair mask was given for our seat
    pub given: bool,
    /// each version's weight
    pub weights: Vec<f32>,
    /// each version's id hashed (`draw::version_hash`)
    pub version_hash: Vec<u64>,
    /// each version's id (`Version::id`)
    pub ids: Vec<String>,
    /// each version's four (roster indices)
    pub their_four: Vec<[i32; 4]>,
    /// per version and roster index, 1 when the member was seen
    pub their_seen: Vec<[u8; 6]>,
    /// per version and roster index, how the build was made (`kind_code`)
    pub build_kind: Vec<[u8; 6]>,
    /// builds passed over by kind: move, item, mega stone, ability, item clause
    pub evidence: Vec<[[i32; 5]; 6]>,
    /// table builds of each hidden member that pass the reveals (`cands_left`)
    pub cands_left: [i32; 6],
    /// (member, field, reason) the guessed side's check finds in any version
    pub rejected: Vec<(u8, &'static str, &'static str)>,
    /// the replay cache's counts for this call
    pub cache: CacheCounts,
    /// items may have changed hands
    pub free: bool,
    /// each version's replay
    pub replays: Vec<Arc<Replayed>>,
    /// drawn versions left out: one pair for our seat where the given mask holds two or more
    pub versions_dropped_single_pair: u32,
}

fn reborrow<'b>(o: &'b mut DOpenBatch<'_>) -> DOpenBatch<'b> {
    DOpenBatch {
        rows: &mut *o.rows,
        row_ids: &mut *o.row_ids,
        field: &mut *o.field,
        positions: &mut *o.positions,
        pos_rows: &mut *o.pos_rows,
        last: &mut *o.last,
        last_ids: &mut *o.last_ids,
        context: &mut *o.context,
        actions: &mut *o.actions,
        action_ids: &mut *o.action_ids,
        pair_mask: &mut *o.pair_mask,
        seat: &mut *o.seat,
        kind: &mut *o.kind,
        slot: &mut *o.slot,
        episode: &mut *o.episode,
        decision: &mut *o.decision,
        turn: &mut *o.turn,
        pending: &mut *o.pending,
        has_decision: &mut *o.has_decision,
    }
}

impl DVersions {
    /// The number of versions.
    pub fn len(&self) -> usize {
        self.cells.len()
    }

    /// Whether there are no versions.
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    /// Our seat's pairs of version `g` while it waits on its first decision; after, the State's
    /// own.
    pub fn pair_set(&self, g: usize) -> [bool; N_PAIRS] {
        if self.at_origin[g] && self.cells.done()[g] == 0 {
            *self.masked[g]
        } else {
            crate::doubles::layout::pair_mask(&self.cells.slot(g).truth[self.cells.slot(g).pending.seat as usize])
        }
    }

    /// `DCells::observe_open`, with our seat's `pair_mask` and `has_decision` read from its masked
    /// set while a version waits on its first decision.
    pub fn observe_open(&self, seat: Option<u8>, mut out: DOpenBatch<'_>, threads: Option<usize>) -> Result<(), String> {
        self.cells.observe_open(seat, reborrow(&mut out), threads)?;
        if !self.given {
            return Ok(());
        }
        for g in 0..self.len() {
            if !self.at_origin[g] || self.cells.done()[g] != 0 || out.seat[g] != self.ours {
                continue;
            }
            let pm = &mut out.pair_mask[g * N_PAIRS..(g + 1) * N_PAIRS];
            for (k, x) in pm.iter_mut().enumerate() {
                *x &= self.masked[g][k] as u8;
            }
            out.has_decision[g] = (pm.iter().filter(|x| **x != 0).count() >= 2) as u8;
        }
        Ok(())
    }

    /// `DCells::act`; refused for a version waiting on its first decision when that is a turn (a
    /// turn is played through `expand`) and for a pair outside our seat's masked set.
    pub fn act(&mut self, actions: &[i32]) -> Result<(), String> {
        if actions.len() != self.len() {
            return Err(format!("act: {} actions for {} versions", actions.len(), self.len()));
        }
        for (g, &a) in actions.iter().enumerate() {
            if a < 0 || self.cells.done()[g] != 0 || !self.at_origin[g] {
                continue;
            }
            if self.cells.slot(g).pending.kind == DKind::Turn {
                return Err(format!("act: version {} waits on a turn decision of our seat; a turn is played through expand", g));
            }
            if (a as usize) < N_PAIRS && !self.masked[g][a as usize] {
                let (l, r) = unpair(a as u16);
                return Err(format!("act: version {}: pair {} ({} / {}) is not offered to our seat", g, a, describe(DKind::Replace, l), describe(DKind::Replace, r)));
            }
        }
        self.cells.act(actions)?;
        for (g, &a) in actions.iter().enumerate() {
            if a >= 0 {
                self.at_origin[g] = false;
            }
        }
        Ok(())
    }

    /// `DCells::expand`, with our seat's pairs of a version waiting on its first decision inside
    /// its masked set.
    pub fn expand(&self, pairs0: &[i32], pairs1: &[i32], k0: usize, k1: usize, seed: u64) -> Result<DCells, String> {
        let ours = self.ours as usize;
        let (p, k) = if ours == 0 { (pairs0, k0) } else { (pairs1, k1) };
        let (q, kq) = if ours == 0 { (pairs1, k1) } else { (pairs0, k0) };
        for g in 0..self.len() {
            if !self.at_origin[g] || self.cells.done()[g] != 0 || p.len() < (g + 1) * k || q.len() < (g + 1) * kq {
                continue;
            }
            // a version whose row is all -1 on either side is skipped, as the cells skip it
            if !q[g * kq..(g + 1) * kq].iter().any(|&a| a >= 0) {
                continue;
            }
            for (i, &a) in p[g * k..(g + 1) * k].iter().enumerate() {
                if a >= 0 && (a as usize) < N_PAIRS && !self.masked[g][a as usize] {
                    let (l, r) = unpair(a as u16);
                    return Err(format!("expand: pairs{} version {} column {}: pair {} ({} / {}) is not offered to our seat", ours, g, i, a, describe(DKind::Turn, l), describe(DKind::Turn, r)));
                }
            }
        }
        self.cells.expand(pairs0, pairs1, k0, k1, seed)
    }

    /// Our seat's earlier asked decisions under version `row`'s builds, oldest first: those
    /// numbered below `below` (None: all), at most `min(depth, 15)`. The other seat has none.
    pub fn history(&self, seat: u8, row: usize, depth: usize, below: Option<i64>) -> Result<Vec<&super::HistEntry>, String> {
        if row >= self.len() {
            return Err(format!("history: row {} (the versions are {})", row, self.len()));
        }
        if seat > 1 {
            return Err(format!("history: seat {} (0 or 1)", seat));
        }
        if seat != self.ours {
            return Ok(Vec::new());
        }
        let h: Vec<&super::HistEntry> = self.replays[row].history.iter().filter(|e| below.map_or(true, |b| (e.decision as i64) < b)).collect();
        let keep = depth.min(HISTORY_MAX).min(h.len());
        Ok(h[h.len() - keep..].to_vec())
    }

    /// The four of version `g`.
    pub fn four(&self, g: usize) -> Four {
        self.list[g].four
    }
}
