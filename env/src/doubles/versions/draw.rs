//! Versions of the hidden side: its four with their weights, then all six builds drawn from the
//! table, stratified over the versions as the singles worlds draw them, a pure function of the
//! record, the tables, the options and a per-battle key.
//!
//! - Fours and weights: `fours::Fours::candidates`.
//! - Allocation: `worlds::allocate` over the candidate fours, `max(V, n)` versions in all: one per
//!   four, the rest by weight among the open fours (some member has a build that passes the
//!   reveals); with no four open, one per four.
//! - Per roster index, the table's builds of its species; when none passes the reveal test and
//!   `fix` is on, those that agree by function with the shown moves (`complete::match_moves`). One
//!   `worlds::Strata` per roster index over all versions; a version's build is its draw, passing
//!   over builds the reveals exclude or Item Clause refuses (the chain of redraws of
//!   `Strata::draw`). Members are drawn in roster order.
//! - Item Clause: the ruleset's limit of copies of one item. Items shown on the other members
//!   (unless items may have changed hands; a shown Mega form's stone always) and items drawn by
//!   lower indices count. A build over the limit is passed over, unless that leaves none: then it
//!   is drawn with its item replaced (`fill::rehome`), or kept and the version marked
//!   `clause_broken`.
//! - No build passes: the fill (`fill::fill`). A table build short of something is completed by it
//!   before the reveal test, all it holds kept, from the prior and the ruleset only (not the
//!   record).
//! - Version weight: its four's weight over the four's count of versions, renormalised once.

use super::fill::{fill, gender_of, rehome, FillCtx};
use super::fours::{Brings, Four, FourOpts, Fours, Rule};
use super::legal::{points_ok, Legal};
use crate::complete::{match_moves, BuildKind};
use crate::ruleset::Ruleset;
use crate::sets::{BuildTable, Cand};
use crate::teams::mix;
use crate::worlds::{allocate, Strata};
use cg_engine::sim::data::*;
use cg_engine::sim::MonSpec;
use ingest::follow::MonRecord;
use ingest::reveal::{excluded, mega_stone_of, shown_item, Miss};

/// Why a build was passed over: the reveal kinds, then Item Clause.
pub const KINDS: [&str; 5] = ["move", "mega stone", "item", "ability", "item clause"];
/// The index of Item Clause in `KINDS`.
pub const CLAUSE: usize = 4;

/// The index in `KINDS` of a reveal kind.
pub fn kind_index(m: Miss) -> usize {
    match m {
        Miss::Move => 0,
        Miss::MegaStone => 1,
        Miss::Item => 2,
        Miss::Ability => 3,
    }
}

/// What the draws read of one decision: the hidden side's roster species and records (six each, by
/// roster index), the members seen and the two leads (roster indices), whether items may have
/// changed hands, and the ruleset.
#[derive(Clone, Copy)]
pub struct VersionsIn<'a> {
    /// the hidden side's species by roster index
    pub roster: [SpeciesId; 6],
    /// the hidden side's records by roster index
    pub mons: &'a [MonRecord],
    /// the members seen (roster indices)
    pub seen: &'a [u8],
    /// the two leads (roster indices)
    pub leads: [u8; 2],
    /// items may have changed hands
    pub free: bool,
    /// the ruleset the builds obey
    pub ruleset: &'a Ruleset,
}

/// The options of the version draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opts {
    /// versions wanted; at least one per candidate four is made
    pub versions: usize,
    /// how each four is weighed (`fours::Rule`)
    pub four: Rule,
    /// weigh each four by the shown leads
    pub lead: bool,
    /// Item Clause
    pub clause: bool,
    /// builds that agree by function with the shown moves when none of the table agrees
    pub fix: bool,
}

impl Default for Opts {
    fn default() -> Opts {
        Opts { versions: 8, four: Rule::Product, lead: true, clause: true, fix: true }
    }
}

/// One guessed version of the hidden side.
#[derive(Clone, Debug, PartialEq)]
pub struct Version {
    /// the four it brought
    pub four: Four,
    /// its number among the versions of its four
    pub draw: u32,
    /// its weight; the weights of all versions sum to 1
    pub weight: f64,
    /// by roster index
    pub builds: [MonSpec; 6],
    /// how each build was made, by roster index
    pub kinds: [BuildKind; 6],
    /// builds passed over by the draw, per roster index, by kind (`KINDS`)
    pub passed_over: [[u32; 5]; 6],
    /// builds agreeing by function: roster index and the swaps (the build's move, the shown one in
    /// its place)
    pub matched: Vec<(u8, Vec<(MoveId, MoveId)>)>,
    /// the item a drawn build held before Item Clause replaced it
    pub replaced: [Option<ItemId>; 6],
    /// a drawn build short of something, completed by the fill
    pub topped: [bool; 6],
    /// a build over Item Clause's limit kept: nothing else was left
    pub clause_broken: bool,
    /// the draw's chain met no passing build within its steps, so the builds that pass shared its
    /// last point (`Strata::draw`): such a build can change when another build is excluded
    pub shared: [bool; 6],
}

impl Version {
    /// Builds passed over in all six.
    pub fn redraws(&self) -> u32 {
        self.passed_over.iter().flatten().sum()
    }

    /// `c0134-d1-r2`: the four's roster indices, the draw number and the redraws; `-m` and four hex
    /// digits of the swaps when a build agreeing by function was used.
    pub fn id(&self) -> String {
        let f = self.four.0;
        let mut id = format!("c{}{}{}{}-d{}-r{}", f[0], f[1], f[2], f[3], self.draw, self.redraws());
        if !self.matched.is_empty() {
            let h = self.matched.iter().fold(0u64, |h, (i, sw)| sw.iter().fold(mix(h, *i as u64), |h, &(a, b)| mix(h, ((a.0 as u64) << 16) | b.0 as u64)));
            id.push_str(&format!("-m{:04x}", h & 0xffff));
        }
        id
    }
}

/// A number of a version's id text.
pub fn version_hash(id: &str) -> u64 {
    id.bytes().fold(0x7665_7273, |h, b| mix(h, b as u64))
}

/// One roster index's candidates, one per build of the table in the table's order: the build itself
/// (a build short of something completed by the fill first, all it holds kept), or, when none
/// passes the reveals and `fix` is on, the build with the shown moves put in by function where that
/// passes; per candidate its swaps, whether it was completed, and the first reveal it contradicts.
/// Keeping every build of the table in place keeps the strata the same while reveals grow.
struct SlotCands {
    cands: Vec<Cand>,
    swaps: Vec<Vec<(MoveId, MoveId)>>,
    topped: Vec<bool>,
    why: Vec<Option<Miss>>,
}

/// A build short of something: fewer moves than a complete build holds, no item, or points beyond
/// the limits.
fn short(cx: &FillCtx, m: &MonRecord, c: &MonSpec) -> bool {
    (c.nmoves as usize) < cx.legal.moves_wanted(c.species, &m.shown.moves) || c.item.is_none() || !points_ok(cx.legal.rs, &c.evs)
}

fn slot_cands(cx: &FillCtx, m: &MonRecord, sp: SpeciesId, all: &[Cand], fix: bool) -> SlotCands {
    let free = cx.free;
    let mut cands = all.to_vec();
    let mut topped = vec![false; all.len()];
    // completed without the record, so a candidate stays the same as the record grows
    let blank = MonRecord { species: m.species, ..MonRecord::default() };
    for (c, t) in cands.iter_mut().zip(topped.iter_mut()) {
        if short(cx, &blank, &c.spec) {
            c.spec = fill(cx, &blank, sp, Some(&c.spec), &|_| false);
            *t = true;
        }
    }
    let why: Vec<Option<Miss>> = cands.iter().map(|c| excluded(m, &c.spec, free)).collect();
    let mut out = SlotCands { cands, swaps: vec![Vec::new(); all.len()], topped, why };
    if all.is_empty() || !fix || out.why.iter().any(|w| w.is_none()) {
        return out;
    }
    for k in 0..all.len() {
        if let Some((s, sw)) = match_moves(&m.shown.moves, &out.cands[k].spec) {
            if excluded(m, &s, free).is_none() {
                out.cands[k].spec = s;
                out.swaps[k] = sw;
                out.why[k] = None;
            }
        }
    }
    out
}

/// The items a member shows (held or gone, and one named by a cause tag), each once.
pub fn shown_items(m: &MonRecord) -> Vec<ItemId> {
    let mut v: Vec<ItemId> = Vec::new();
    for it in [shown_item(m), m.shown.item_cause].into_iter().flatten() {
        if !it.is_none() && !v.contains(&it) {
            v.push(it);
        }
    }
    v
}

/// The items Item Clause counts as shown on a member: those the record shows (none while items may
/// have changed hands) and the stone of a Mega form it shows (always: such a stone never leaves its
/// holder).
pub fn clause_items(m: &MonRecord, free: bool) -> Vec<ItemId> {
    let mut v = if free { Vec::new() } else { shown_items(m) };
    if let Some(s) = mega_stone_of(m) {
        if !v.contains(&s) {
            v.push(s);
        }
    }
    v
}

/// The versions of one decision (see the header). Errors: not six records, two members of one
/// species, fewer than two distinct leads, more than four members seen.
pub fn versions(inp: &VersionsIn, table: &BuildTable, brings: Option<&Brings>, opts: &Opts, key: u64) -> Result<Vec<Version>, String> {
    if inp.mons.len() != 6 {
        return Err(format!("the hidden side has {} records, not six", inp.mons.len()));
    }
    let fours = Fours::new(&inp.roster, brings)?.candidates(inp.seen, &inp.leads, &FourOpts { four: opts.four, lead: opts.lead })?;
    let n = fours.len();
    let free = inp.free;
    let legal = Legal::new(inp.ruleset);
    let prior = table.prior();
    let cx = FillCtx { legal: &legal, prior, free };
    let slots: Vec<SlotCands> = (0..6).map(|i| slot_cands(&cx, &inp.mons[i], inp.roster[i], table.get(inp.roster[i]), opts.fix)).collect();
    let any_open = slots.iter().any(|s| s.why.iter().any(|w| w.is_none()));
    let weights: Vec<f64> = fours.iter().map(|x| x.1).collect();
    let per = allocate(&weights, &vec![any_open; n], opts.versions.max(n));
    let seq: Vec<(usize, u32)> = per.iter().enumerate().flat_map(|(f, &k)| (0..k as u32).map(move |j| (f, j))).collect();
    let holds: Vec<(bool, f64, u64)> = seq.iter().map(|&(f, j)| (true, weights[f] / per[f] as f64, mix(fours[f].0.mask() as u64, j as u64))).collect();
    // the strata are laid out over the table's builds as written (items and counts), so that
    // completing or matching a build as reveals grow never moves them
    let strata: Vec<Strata> = (0..6u8)
        .map(|i| {
            let cs = table.get(inp.roster[i as usize]);
            Strata::new(cs, &holds, key, i, &vec![1.0; cs.len()], false)
        })
        .collect();
    let limit = if opts.clause { inp.ruleset.item_clause } else { 0 };
    // items shown on each member, counted against the others' (`clause_items`)
    let shown: Vec<Vec<ItemId>> = inp.mons.iter().map(|m| clause_items(m, free)).collect();
    let mut out: Vec<Version> = Vec::with_capacity(seq.len());
    for (g, &(f, j)) in seq.iter().enumerate() {
        let mut v = Version {
            four: fours[f].0,
            draw: j,
            weight: holds[g].1,
            builds: [MonSpec::default(); 6],
            kinds: [BuildKind::Generated; 6],
            passed_over: [[0; 5]; 6],
            matched: Vec::new(),
            replaced: [None; 6],
            topped: [false; 6],
            clause_broken: false,
            shared: [false; 6],
        };
        let mut drawn: Vec<ItemId> = Vec::with_capacity(6);
        for i in 0..6usize {
            let m = &inp.mons[i];
            let sp = inp.roster[i];
            let sc = &slots[i];
            let count = |it: ItemId| shown.iter().enumerate().filter(|(o, _)| *o != i).filter(|(_, s)| s.contains(&it)).count() + drawn.iter().filter(|&&x| x == it).count();
            let over = |it: ItemId| limit > 0 && !it.is_none() && count(it) + 1 > limit;
            let use_clause = (0..sc.cands.len()).any(|k| sc.why[k].is_none() && !over(sc.cands[k].spec.item));
            let bad = |k: usize| sc.why[k].is_some() || (use_clause && over(sc.cands[k].spec.item));
            let pick = strata[i].draw(g, &sc.cands, &bad);
            // a chain stops at the first passing build it meets: drawn again with that build
            // excluded, its chain goes on past it; when it does not meet it, the first draw ended
            // at the shared last point
            if let Some((k, _)) = &pick {
                let without = |x: usize| x == *k || bad(x);
                v.shared[i] = strata[i].draw(g, &sc.cands, &without).map_or(false, |(_, p)| !p.contains(k));
            }
            let mut po = [0u32; 5];
            let passed: Vec<usize> = match &pick {
                Some((_, p)) => p.clone(),
                None => (0..sc.cands.len()).collect(),
            };
            for k in passed {
                po[sc.why[k].map_or(CLAUSE, kind_index)] += 1;
            }
            v.passed_over[i] = po;
            let mut b = match pick {
                Some((k, _)) => {
                    let mut s = sc.cands[k].spec;
                    s.gender = gender_of(m, sp, s.gender);
                    v.kinds[i] = if sc.swaps[k].is_empty() { BuildKind::Exact } else { BuildKind::Matched };
                    if !sc.swaps[k].is_empty() {
                        v.matched.push((i as u8, sc.swaps[k].clone()));
                    }
                    v.topped[i] = sc.topped[k];
                    s
                }
                None => fill(&cx, m, sp, None, &over),
            };
            if over(b.item) {
                match rehome(&cx, m, &b, &over) {
                    Some(it) => {
                        v.replaced[i] = Some(b.item);
                        b.item = it;
                    }
                    None => v.clause_broken = true,
                }
            }
            debug_assert!(legal.problems_shown(m, &b, free).is_empty(), "an incomplete build in a version: {:?} {:?}", b, legal.problems_shown(m, &b, free));
            if !b.item.is_none() {
                drawn.push(b.item);
            }
            v.builds[i] = b;
        }
        out.push(v);
    }
    let total: f64 = out.iter().map(|v| v.weight).sum();
    let k = out.len() as f64;
    for v in &mut out {
        v.weight = if total > 0.0 && total.is_finite() { v.weight / total } else { 1.0 / k };
    }
    Ok(out)
}

/// Whether build `b` of roster index `i` breaks Item Clause in a version whose lower indices hold
/// `lower`, against the items shown on the other members of `mons` (`clause_items`); `limit` 0: no
/// clause.
pub fn breaks_clause(limit: usize, mons: &[MonRecord], free: bool, lower: &[MonSpec], i: usize, b: &MonSpec) -> bool {
    if limit == 0 || b.item.is_none() {
        return false;
    }
    let shown = mons.iter().enumerate().filter(|(o, m)| *o != i && clause_items(m, free).contains(&b.item)).count();
    shown + lower.iter().filter(|x| x.item == b.item).count() + 1 > limit
}

/// The stability claim between two decisions of one battle with the same members seen, versions
/// matched by (four, draw number): member counts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stability {
    /// (four, draw) pairs present at both
    pub pairs: usize,
    /// members compared in those pairs
    pub members: usize,
    /// members for which the claim holds: the lower indices unchanged, the earlier build neither
    /// excluded by the later record (as drawn, before Item Clause replaced its item) nor over Item
    /// Clause then, and `free` the same at both
    pub claimed: usize,
    /// of those, the build changed (must be 0)
    pub broken: usize,
    /// the claim's other parts hold, `free` turned on between the two, and the build changed
    /// (reported)
    pub free_changed: usize,
    /// versions of the earlier decision with no match at the later (must be 0)
    pub unmatched: usize,
    /// decision pairs not compared: the allocation differs, because every build of every member
    /// became excluded (no four is open any more) or one passes again
    pub layout_changed: usize,
    /// members not claimed because a draw at either decision ended at its chain's shared last point
    /// (`Version::shared`), and of them those that changed (reported)
    pub shared: usize,
    pub shared_changed: usize,
}

impl Stability {
    /// Adds another comparison's counts to these.
    pub fn merge(&mut self, o: &Stability) {
        self.pairs += o.pairs;
        self.members += o.members;
        self.claimed += o.claimed;
        self.broken += o.broken;
        self.free_changed += o.free_changed;
        self.unmatched += o.unmatched;
        self.layout_changed += o.layout_changed;
        self.shared += o.shared;
        self.shared_changed += o.shared_changed;
    }
}

/// The claim between `before` and `after` (versions of two decisions with the same members seen),
/// the later record's members `mons_after`, `free` at each, and the clause limit in use. Also, for
/// the caller's examples, the members (four, draw, roster index) whose build broke the claim, and
/// those that changed because `free` turned on.
pub fn stability(before: &[Version], after: &[Version], mons_after: &[MonRecord], free: [bool; 2], limit: usize) -> (Stability, Vec<(Four, u32, usize)>, Vec<(Four, u32, usize)>) {
    let mut s = Stability::default();
    let (mut bad, mut by_free) = (Vec::new(), Vec::new());
    let layout = |vs: &[Version]| vs.iter().map(|v| (v.four, v.draw)).collect::<Vec<_>>();
    if layout(before) != layout(after) {
        s.layout_changed += 1;
        return (s, bad, by_free);
    }
    for v in before {
        let Some(w) = after.iter().find(|w| w.four == v.four && w.draw == v.draw) else {
            s.unmatched += 1;
            continue;
        };
        s.pairs += 1;
        for i in 0..6 {
            s.members += 1;
            let lower_same = v.builds[..i] == w.builds[..i];
            let b = &v.builds[i];
            // the build as drawn, before Item Clause replaced its item, is what the reveals test
            let drawn = MonSpec { item: v.replaced[i].unwrap_or(b.item), ..*b };
            let fits = excluded(&mons_after[i], &drawn, free[1]).is_none() && !breaks_clause(limit, mons_after, free[1], &w.builds[..i], i, b);
            if !(lower_same && fits) {
                continue;
            }
            let changed = w.builds[i] != *b;
            if v.shared[i] || w.shared[i] {
                s.shared += 1;
                s.shared_changed += changed as usize;
                continue;
            }
            if free[0] == free[1] {
                s.claimed += 1;
                if changed {
                    s.broken += 1;
                    bad.push((v.four, v.draw, i));
                }
            } else if changed {
                s.free_changed += 1;
                by_free.push((v.four, v.draw, i));
            }
        }
    }
    (s, bad, by_free)
}

/// For two decisions whose members seen differ: (four, draw) pairs present at both, and of them
/// those with the same six builds.
pub fn same_six(before: &[Version], after: &[Version]) -> (usize, usize) {
    let (mut pairs, mut same) = (0, 0);
    for v in before {
        if let Some(w) = after.iter().find(|w| w.four == v.four && w.draw == v.draw) {
            pairs += 1;
            same += (w.builds == v.builds) as usize;
        }
    }
    (pairs, same)
}
