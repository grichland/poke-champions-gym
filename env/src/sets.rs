//! What a player assumes about the opponent's unrevealed sets (an exception to `PROJECT.md` D4 and
//! D7 for these six players only): a usage table counted at run time from the team pool in use,
//! static per pool and species, with no belief updated from play. Per species: its moves by how
//! often the pool's sets carry them, and its most common build (item, ability, nature and stat
//! points).
//!
//! A pilot reads a `View`: its Battle with each opposing Pokémon's revealed moves filled to four
//! from the species' most common moves, and its unrevealed item and ability (and its stats) from
//! the common build. A revealed item or ability that differs from the common build drops the build
//! (CG's fixed rule then); a Mega form's own ability, shown since it Mega Evolved, is not the
//! brought one and drops nothing. Species the pool lacks keep `lookahead`'s placeholders. With the
//! oracle option the View is the Battle with the opponent's true brought sets (`obs::reveal`) and
//! their true stats.
//!
//! `BuildTable`: per species, the distinct sets of a pool or of a builds file with how often each
//! appears, static like the usage table; `lookahead@worlds=N` draws opposing builds from it. A date
//! filter (`teams::DateFilter`: `recent`, `since`) keeps the most recent teams or sightings only.

use battle::{Battle, ItemState};
use cg_engine::sim::calc::stat_from_points;
use cg_engine::sim::data::*;
use cg_engine::sim::options::MonSpec;
use players::OppTruth;
use std::sync::{Arc, Mutex, OnceLock};

/// A species' most common build in the pool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Build {
    /// the item
    pub item: ItemId,
    /// the ability
    pub ability: AbilityId,
    /// the nature, an index in the engine's nature table
    pub nature: u8,
    /// stat points (hp, atk, def, spa, spd, spe)
    pub evs: [u8; 6],
}

/// One species' usage in a pool.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct SpeciesUse {
    /// most common first (ties: first seen in the pool)
    pub moves: Vec<MoveId>,
    /// the most common build
    pub build: Option<Build>,
    /// sets of this species counted
    pub sets: u32,
}

/// Per species (by `SpeciesId` index), from one pool.
#[derive(Clone, Debug, Default)]
pub struct Usage {
    /// per species id; None for a species the pool lacks
    pub by: Vec<Option<SpeciesUse>>,
}

fn mode<T: PartialEq + Copy>(xs: &[T]) -> Option<T> {
    let mut best: Option<(T, usize)> = None;
    let mut seen: Vec<(T, usize)> = Vec::new();
    for &x in xs {
        match seen.iter_mut().find(|(y, _)| *y == x) {
            Some(e) => e.1 += 1,
            None => seen.push((x, 1)),
        }
    }
    for (x, n) in seen {
        if best.map_or(true, |(_, m)| n > m) {
            best = Some((x, n));
        }
    }
    best.map(|b| b.0)
}

impl Usage {
    /// The usage table of a pool's teams.
    pub fn of(teams: &[[MonSpec; 6]]) -> Usage {
        let mut moves: Vec<Vec<(MoveId, u32)>> = vec![Vec::new(); SPECIES.len()];
        let mut builds: Vec<Vec<Build>> = vec![Vec::new(); SPECIES.len()];
        for t in teams {
            for s in t.iter() {
                let i = s.species.0 as usize;
                if i >= SPECIES.len() || s.nmoves == 0 {
                    continue;
                }
                for &m in &s.moves[..(s.nmoves as usize).min(4)] {
                    match moves[i].iter_mut().find(|(x, _)| *x == m) {
                        Some(e) => e.1 += 1,
                        None => moves[i].push((m, 1)),
                    }
                }
                builds[i].push(Build { item: s.item, ability: s.ability, nature: s.nature, evs: s.evs });
            }
        }
        let by = (0..SPECIES.len())
            .map(|i| {
                if builds[i].is_empty() {
                    return None;
                }
                let mut mv = moves[i].clone();
                // stable: equal counts keep pool order
                mv.sort_by(|a, b| b.1.cmp(&a.1));
                Some(SpeciesUse { moves: mv.into_iter().map(|x| x.0).collect(), build: mode(&builds[i]), sets: builds[i].len() as u32 })
            })
            .collect();
        Usage { by }
    }
    /// The usage of a species, if the pool holds it.
    pub fn get(&self, sp: SpeciesId) -> Option<&SpeciesUse> {
        self.by.get(sp.0 as usize).and_then(|x| x.as_ref())
    }
}

/// The pool shipped with the package, for callers that give none.
pub fn default_usage() -> Arc<Usage> {
    static U: OnceLock<Arc<Usage>> = OnceLock::new();
    U.get_or_init(|| {
        let text = include_str!("../../python/champions_gym/data/teams.json");
        let teams = crate::teams::TeamPool::from_json(text).map(|p| p.teams).unwrap_or_default();
        Arc::new(Usage::of(&teams))
    })
    .clone()
}

/// One table per pool, shared by every pilot that reads it (pools are keyed by address, length and
/// their first and last sets).
pub fn usage_for(teams: &[[MonSpec; 6]]) -> Arc<Usage> {
    type Key = (usize, usize, Option<MonSpec>, Option<MonSpec>);
    static C: OnceLock<Mutex<Vec<(Key, Arc<Usage>)>>> = OnceLock::new();
    let key: Key = (teams.as_ptr() as usize, teams.len(), teams.first().map(|t| t[0]), teams.last().map(|t| t[5]));
    let c = C.get_or_init(|| Mutex::new(Vec::new()));
    let mut c = c.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, u)) = c.iter().find(|(k, _)| *k == key) {
        return u.clone();
    }
    let u = Arc::new(Usage::of(teams));
    if c.len() >= 16 {
        c.remove(0);
    }
    c.push((key, u.clone()));
    u
}

/// One candidate build of a species (item, ability, moves, nature, stat points) and how often it
/// was seen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cand {
    /// the build
    pub spec: MonSpec,
    /// how often it was seen (times `SCALE` when the table is scaled)
    pub count: u32,
}

/// Per species (by `SpeciesId` index), its distinct builds with counts, most common first (ties:
/// first seen). `lookahead@worlds=N` draws from it: from a builds file the caller gives, else from
/// the pool in use.
#[derive(Clone, Debug, Default)]
pub struct BuildTable {
    /// per species id, its builds, most common first
    pub by: Vec<Vec<Cand>>,
    /// what the fill of a complete build takes from the table (`complete::Prior`), made on first
    /// use
    prior: OnceLock<crate::complete::Prior>,
    /// what it was made from
    pub info: TableInfo,
}

/// What a build table was made from (the search notes' `table`): teams (a pool, or a builds file
/// that is a list of teams) or sightings (a builds file of species: a set's `count`, or its
/// `dates`), those kept by the date filter, how many of them are dated, and the date range.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TableInfo {
    /// "shipped" (the shipped pool), "pool" (the pool in use) or "builds" (a builds file)
    pub from: &'static str,
    /// counted in sightings (a builds file of species) rather than teams
    pub sightings: bool,
    /// teams or sightings counted (after the filter)
    pub n: u64,
    /// of those, dated
    pub dated: u64,
    /// the earliest and latest date among them
    pub first: Option<String>,
    pub last: Option<String>,
    /// the filter applied (`teams::DateFilter`)
    pub filter: crate::teams::DateFilter,
    /// live sightings counted on top of the teams (`BuildTable::of_pool`): per battle recorded on a
    /// `pcsa-ladder` team, each member brought (0 when none, or with `seenweight` 0)
    pub seen: u64,
    /// the counts are the weights times `SCALE` (some weight was not a whole number)
    pub scaled: bool,
}

/// The factor a table's weights are counted at when one is not a whole number (shares,
/// `seenweight`): counts are proportions only, so this keeps three decimals of each.
pub const SCALE: f64 = 1000.0;

/// The own count of a team that is not a ladder team and gives no `weight` (an undated plain team),
/// in a pool that also holds ladder teams, teams with a `weight` or build alternatives. Such a pool
/// records what was met in play, and its plain teams are a small prior beside that. In a pool of
/// plain teams only, every team counts 1.
pub const PLAIN_WEIGHT: f64 = 0.1;

impl TableInfo {
    fn of_teams(from: &'static str, dates: &[Option<String>], filter: &crate::teams::DateFilter) -> TableInfo {
        let d = crate::teams::DateInfo::of(dates);
        TableInfo { from, sightings: false, n: dates.len() as u64, dated: d.dated as u64, first: d.first, last: d.last, filter: filter.clone(), ..TableInfo::default() }
    }
}

/// One set of a builds file of species: its sightings, as (date, how many) groups (undated: None),
/// and the count each sighting adds (the set's `count` over its sightings).
struct Sighted {
    spec: MonSpec,
    groups: Vec<(Option<String>, u64)>,
    per: f64,
    count: u32,
}

/// The sightings of one set of a builds file and its count: `dates` (one per sighting; `count`,
/// when given, spread over them, else one each), or `first` and `last` with `count` (that many
/// sightings spread evenly over the days from first to last), or neither (`count` undated
/// sightings, default 1).
fn sightings(set: &crate::teams::Json, what: &str) -> Result<(Vec<(Option<String>, u64)>, f64, u32), String> {
    use crate::teams::{check_date, civil_from_days, days_from_civil, Json};
    let count = match set.get("count") {
        None => None,
        Some(Json::Num(x)) if *x >= 0.0 && x.fract() == 0.0 && *x <= u32::MAX as f64 => Some(*x as u32),
        Some(_) => return Err(format!("builds: {}: count is not a whole number", what)),
    };
    let date = |j: &Json, k: &str| -> Result<String, String> { j.as_str().ok_or_else(|| format!("builds: {}: {} is not a date", what, k)).and_then(|d| check_date(d).map_err(|e| format!("builds: {}: {}", what, e))) };
    let (first, last) = (set.get("first"), set.get("last"));
    match (set.get("dates"), first, last) {
        (Some(ds), None, None) => {
            let list = ds.as_arr().filter(|l| !l.is_empty()).ok_or_else(|| format!("builds: {}: dates is not a list of dates", what))?;
            let groups: Vec<(Option<String>, u64)> = list.iter().map(|d| date(d, "a date").map(|d| (Some(d), 1))).collect::<Result<_, _>>()?;
            let n = groups.len() as u32;
            let c = count.unwrap_or(n);
            Ok((groups, c as f64 / n as f64, c))
        }
        (None, Some(f), Some(l)) => {
            let (f, l) = (date(f, "first")?, date(l, "last")?);
            if f > l {
                return Err(format!("builds: {}: first {} is after last {}", what, f, l));
            }
            let c = count.unwrap_or(1) as u64;
            let day = |d: &str| days_from_civil(d[0..4].parse().unwrap(), d[5..7].parse().unwrap(), d[8..10].parse().unwrap());
            let (d0, d1) = (day(&f), day(&l));
            let span = (d1 - d0) as u128 + 1;
            let mut groups = Vec::new();
            for k in 0..span {
                let m = ((k + 1) * c as u128 / span - k * c as u128 / span) as u64;
                if m > 0 {
                    groups.push((Some(civil_from_days(d0 + k as i64)), m));
                }
            }
            Ok((groups, 1.0, c as u32))
        }
        (None, None, None) => {
            let c = count.unwrap_or(1);
            Ok((vec![(None, c as u64)], 1.0, c))
        }
        (Some(_), _, _) => Err(format!("builds: {}: dates together with first or last", what)),
        _ => Err(format!("builds: {}: first and last go together", what)),
    }
}

/// Two sets are one build when species, item, ability, nature, points and the moves (in any order)
/// agree.
fn same_build(a: &MonSpec, b: &MonSpec) -> bool {
    let mv = |s: &MonSpec| {
        let mut v: Vec<MoveId> = s.moves[..(s.nmoves as usize).min(4)].to_vec();
        v.sort();
        v
    };
    a.species == b.species && a.item == b.item && a.ability == b.ability && a.nature == b.nature && a.evs == b.evs && mv(a) == mv(b)
}

impl BuildTable {
    fn add(&mut self, s: &MonSpec, count: u32) {
        let i = s.species.0 as usize;
        if i >= SPECIES.len() || count == 0 || s.nmoves == 0 {
            return;
        }
        if self.by.len() < SPECIES.len() {
            self.by.resize(SPECIES.len(), Vec::new());
        }
        match self.by[i].iter_mut().find(|c| same_build(&c.spec, s)) {
            Some(c) => c.count += count,
            None => self.by[i].push(Cand { spec: *s, count }),
        }
    }
    fn sorted(mut self) -> BuildTable {
        for v in self.by.iter_mut() {
            // stable: equal counts keep the order first seen
            v.sort_by(|a, b| b.count.cmp(&a.count));
        }
        self
    }
    /// Each distinct set of a pool, counted by how often it appears.
    pub fn of(teams: &[[MonSpec; 6]]) -> BuildTable {
        let mut t = BuildTable::default();
        for team in teams {
            for s in team {
                t.add(s, 1);
            }
        }
        t.info = TableInfo::of_teams("pool", &vec![None; teams.len()], &crate::teams::DateFilter::default());
        t.sorted()
    }
    /// `of_dated` with what the teams hold beyond their sets (`players::TeamSets`, one per team; a
    /// team of plain sets counts as in `of_dated`): a member with build alternatives counts each at
    /// its share (the team still counts once), and a team met on the ladder by the live-play client
    /// (`ladder`) adds, per battle recorded in its `brings`, `seenweight` times each brought
    /// member's shares (a plain set: `seenweight` x 1). A team's `weight` (not given: 1 for a ladder
    /// team, `PLAIN_WEIGHT` for any other when the pool holds a team that is not plain) is its own
    /// count: its sets count that many times (op.gg teams at 3), sightings added on top; weight 0
    /// adds only its sightings. Members never brought add nothing beyond the team's own count. When
    /// every weight is a whole number the counts are the weights (a pool without alternatives or
    /// brings: exactly `of_dated`), else the weights times `SCALE`, rounded (at least 1).
    pub fn of_pool(teams: &[[MonSpec; 6]], dates: &[Option<String>], sets: &[players::TeamSets], filter: &crate::teams::DateFilter, seenweight: f64) -> BuildTable {
        let keep: Vec<usize> = if filter.is_none() { (0..teams.len()).collect() } else { filter.select(dates) };
        let plain_weight = if sets.iter().any(|s| !s.is_plain()) { PLAIN_WEIGHT } else { 1.0 };
        let mut rows: Vec<(MonSpec, f64)> = Vec::new();
        let mut seen = 0u64;
        let mut add = |s: &MonSpec, w: f64| {
            if w <= 0.0 || s.nmoves == 0 || s.species.0 as usize >= SPECIES.len() {
                return;
            }
            match rows.iter_mut().find(|c| same_build(&c.0, s)) {
                Some(c) => c.1 += w,
                None => rows.push((*s, w)),
            }
        };
        for &i in &keep {
            let ts = sets.get(i);
            for m in 0..6 {
                let plain = [(teams[i][m], 1.0)];
                let alts: &[(MonSpec, f64)] = match ts {
                    Some(t) if !t.members[m].is_empty() => &t.members[m],
                    _ => &plain,
                };
                let extra = match ts {
                    Some(t) if t.ladder && seenweight > 0.0 => t.brought[m] as f64 * seenweight,
                    _ => 0.0,
                };
                if extra > 0.0 {
                    seen += ts.map_or(0, |t| t.brought[m] as u64);
                }
                // the team's `weight` (None: 1) scales its own count, not its sightings
                let base = match ts {
                    Some(t) => t.weight.unwrap_or(if t.ladder { 1.0 } else { plain_weight }),
                    None => plain_weight,
                };
                for (s, share) in alts {
                    add(s, share * (base + extra));
                }
            }
        }
        let whole = rows.iter().all(|r| r.1.fract() == 0.0 && r.1 <= u32::MAX as f64);
        let mut t = BuildTable::default();
        for (s, w) in &rows {
            let c = if whole { *w as u32 } else { ((w * SCALE).round().min(u32::MAX as f64) as u32).max(1) };
            t.add(s, c);
        }
        let kept: Vec<Option<String>> = keep.iter().map(|&i| dates.get(i).cloned().flatten()).collect();
        t.info = TableInfo::of_teams("pool", &kept, filter);
        t.info.seen = seen;
        t.info.scaled = !whole;
        t.sorted()
    }
    /// `of_pool` weighed for one battle (`Weigh`: `lookahead` options `teammates`, `decay` and
    /// `opggweight`, and the accuracy audit's time split, env/tests/world_accuracy.rs). With every
    /// part of `w` off (`Weigh::default()`) the same counts as `of_pool`. Counts are the weights
    /// times `SCALE` (rounded, at least 1) unless every weight is a whole number. Not used by
    /// `lookahead` while its options are off.
    pub fn of_pool_weighed(teams: &[[MonSpec; 6]], dates: &[Option<String>], sets: &[players::TeamSets], filter: &crate::teams::DateFilter, seenweight: f64, w: &Weigh) -> BuildTable {
        let keep: Vec<usize> = if filter.is_none() { (0..teams.len()).collect() } else { filter.select(dates) };
        let plain_weight = if sets.iter().any(|s| !s.is_plain()) { PLAIN_WEIGHT } else { 1.0 };
        // per species, its rows in the order first met (the order `of_pool` keeps within a species)
        let mut rows: Vec<Vec<(MonSpec, f64)>> = vec![Vec::new(); SPECIES.len()];
        let mut seen = 0u64;
        let mut kept_dates: Vec<Option<String>> = Vec::new();
        let decay = |age: i64| if w.decay > 0.0 { (-(age.max(0) as f64) / w.decay).exp() } else { 1.0 };
        let ok_day = |d: Option<i64>| match w.before {
            None => true,
            Some(b) => d.map_or(false, |d| d < b),
        };
        for &i in &keep {
            let ts = sets.get(i);
            let tday = dates.get(i).cloned().flatten().and_then(|d| crate::teams::day_of(&d));
            let ladder = ts.map_or(false, |t| t.ladder);
            let weighted = ts.map_or(false, |t| t.weight.is_some()) && !ladder;
            // its sightings: (day, brought mask); the counts alone when the days were not read
            let sightings: Vec<(Option<i64>, u8)> = match ts {
                Some(t) if t.sightings.len() as u32 == t.battles => t.sightings.clone(),
                _ => Vec::new(),
            };
            let days: Vec<i64> = sightings.iter().filter_map(|s| s.0).collect();
            // the time split: a dated team only when it was met (or, never met, dated) before the
            // day
            if w.before.is_some() && (tday.is_some() || !days.is_empty()) {
                let first = days.iter().copied().min().or(tday);
                if !ok_day(first) {
                    continue;
                }
            }
            // its latest day known by the battle: its latest sighting kept, else its date
            let last = days.iter().copied().filter(|&d| ok_day(Some(d)) && w.day.map_or(true, |x| d <= x)).max().or(tday);
            let age_factor = match (w.day, last) {
                (Some(x), Some(l)) => decay(x - l),
                _ => 1.0,
            };
            let own = ts.and_then(|t| t.weight);
            let base = if weighted {
                w.opgg.unwrap_or_else(|| own.unwrap_or(1.0))
            } else if ladder {
                w.ladder.unwrap_or_else(|| own.unwrap_or(1.0))
            } else if own.is_none() {
                w.plain.unwrap_or(plain_weight)
            } else {
                own.unwrap_or(1.0)
            };
            let species: Vec<SpeciesId> = teams[i].iter().map(|s| s.species).collect();
            let shared_all = species.iter().filter(|sp| w.preview.contains(sp)).count();
            for m in 0..6 {
                let plain = [(teams[i][m], 1.0)];
                let alts: &[(MonSpec, f64)] = match ts {
                    Some(t) if !t.members[m].is_empty() => &t.members[m],
                    _ => &plain,
                };
                let mut extra = 0.0;
                if let Some(t) = ts.filter(|t| t.ladder && seenweight > 0.0) {
                    if sightings.is_empty() {
                        if w.before.is_none() {
                            let n = if w.seencap > 0 { t.brought[m].min(w.seencap as _) } else { t.brought[m] };
                            extra = n as f64 * seenweight;
                            seen += t.brought[m] as u64;
                        }
                    } else {
                        let mut each: Vec<f64> = Vec::new();
                        for s in sightings.iter().filter(|s| s.1 & (1 << m) != 0 && ok_day(s.0)) {
                            each.push(seenweight * match (w.day, s.0) {
                                (Some(x), Some(d)) => decay(x - d),
                                _ => 1.0,
                            });
                            seen += 1;
                        }
                        if w.seencap > 0 && each.len() > w.seencap as usize {
                            // the largest (with decay the most recent) first
                            each.sort_by(|a, b| b.total_cmp(a));
                            each.truncate(w.seencap as usize);
                        }
                        extra += each.iter().sum::<f64>();
                    }
                }
                let mate = if w.teammates > 0.0 && (ladder || weighted) {
                    let own = w.preview.contains(&species[m]) as usize;
                    1.0 + w.teammates * shared_all.saturating_sub(own) as f64
                } else {
                    1.0
                };
                let guessed = match (ts, w.guess) {
                    (Some(t), Some(g)) if t.ladder && !t.members[m].is_empty() && !t.item_seen[m] => g,
                    _ => 1.0,
                };
                let total = (base * age_factor + extra) * mate * guessed;
                for (sp, share) in alts {
                    let x = share * total;
                    if x <= 0.0 || sp.nmoves == 0 || sp.species.0 as usize >= SPECIES.len() {
                        continue;
                    }
                    let r = &mut rows[sp.species.0 as usize];
                    match r.iter_mut().find(|c| same_build(&c.0, sp)) {
                        Some(c) => c.1 += x,
                        None => r.push((*sp, x)),
                    }
                }
            }
            kept_dates.push(dates.get(i).cloned().flatten());
        }
        let whole = rows.iter().flatten().all(|r| r.1.fract() == 0.0 && r.1 <= u32::MAX as f64);
        let mut t = BuildTable::default();
        for (s, x) in rows.iter().flatten() {
            let c = if whole { *x as u32 } else { ((x * SCALE).round().min(u32::MAX as f64) as u32).max(1) };
            t.add(s, c);
        }
        t.info = TableInfo::of_teams("pool", &kept_dates, filter);
        t.info.seen = seen;
        t.info.scaled = !whole;
        let t = t.sorted();
        match &w.backoff {
            Some(bo) => t.backoff(bo),
            None => t,
        }
    }
    /// The table backed off to the parts of its builds (`Backoff`; `lookahead` option `backoff`).
    /// Per species, with its builds' shares P(t) and L (`Backoff::lambda`, or with `Backoff::k`
    /// above 0, N / (N + k), N the species' weight in teams): each build t weighs L P(t), and 1 - L
    /// goes to builds made from one with one part changed, a third each:
    /// - its item, to item i at P(t) Pi(i | species, t's attacking class): the species' count of i
    ///   among its builds of that class plus `alpha` times the share of i among all species' builds
    ///   of the class, over the species' builds of the class plus `alpha` (items it may hold only,
    ///   `complete::item_legal`);
    /// - its ability, to a of the species at P(t) (count + `alpha` / its abilities) / (builds +
    ///   `alpha`);
    /// - one of its moves (a quarter each), to a legal move m it lacks at P(t) Pm(m | species, the
    ///   three kept): (count of m + `alpha` times the share of all builds holding m) times, per
    ///   move o kept, (builds with m and o + 1) over (count of m x count of o / builds + 1),
    ///   normalised over the moves tried.
    /// Only the `items` items, `moves` moves per changed slot most likely (and the `fresh` most
    /// likely of the moves the species was never seen with) are made; the made builds of a species
    /// are kept by weight, at most `cap` (the table's own are all kept). The outcome that changes
    /// nothing (the same item, ability) falls back to t. Counts are weights times 10^6 (at least
    /// 1).
    pub fn backoff(&self, bo: &Backoff) -> BuildTable {
        use std::collections::HashMap;
        let unit = if self.info.scaled { SCALE } else { 1.0 };
        let class = |c: &MonSpec| -> usize {
            c.moves[..(c.nmoves as usize).min(4)].iter().fold(0usize, |k, m| match m.data().category {
                Category::Physical => k | 1,
                Category::Special => k | 2,
                _ => k,
            })
        };
        // all species: item counts per class, move counts, builds
        let mut g_item: [HashMap<u16, f64>; 4] = Default::default();
        let mut g_item_n = [0.0f64; 4];
        let mut g_move: HashMap<u16, f64> = HashMap::new();
        let mut g_n = 0.0f64;
        for v in &self.by {
            for c in v {
                let x = c.count as f64;
                let k = class(&c.spec);
                *g_item[k].entry(c.spec.item.0).or_default() += x;
                g_item_n[k] += x;
                for m in &c.spec.moves[..(c.spec.nmoves as usize).min(4)] {
                    *g_move.entry(m.0).or_default() += x;
                }
                g_n += x;
            }
        }
        // the moves by share of all builds, most used first (the candidates beyond the species'
        // own)
        let mut g_moves: Vec<(u16, f64)> = g_move.iter().map(|(k, v)| (*k, *v / g_n.max(1.0))).collect();
        g_moves.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap().then(a.0.cmp(&b.0)));
        let g_items_sorted: Vec<Vec<(u16, f64)>> = (0..4)
            .map(|k| {
                let mut v: Vec<(u16, f64)> = g_item[k].iter().map(|(i, x)| (*i, *x / g_item_n[k].max(1.0))).collect();
                v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap().then(a.0.cmp(&b.0)));
                v
            })
            .collect();
        let key = |c: &MonSpec| -> (u16, u16, u8, [u8; 6], [u16; 4]) {
            let mut mv = [0u16; 4];
            for (j, m) in c.moves[..(c.nmoves as usize).min(4)].iter().enumerate() {
                mv[j] = m.0;
            }
            mv.sort();
            (c.item.0, c.ability.0, c.nature, c.evs, mv)
        };
        let mut out = BuildTable { by: Vec::with_capacity(self.by.len()), prior: OnceLock::new(), info: self.info.clone() };
        for (si, v) in self.by.iter().enumerate() {
            if v.is_empty() {
                out.by.push(Vec::new());
                continue;
            }
            let sp = SpeciesId(si as u16);
            let n: f64 = v.iter().map(|c| c.count as f64).sum();
            let lambda = if bo.k > 0.0 { (n / unit) / (n / unit + bo.k) } else { bo.lambda };
            // `alpha` in counts
            let a = bo.alpha * unit;
            // the species' counts
            let mut s_item: [HashMap<u16, f64>; 4] = Default::default();
            let mut s_item_n = [0.0f64; 4];
            let mut s_ab: HashMap<u16, f64> = HashMap::new();
            let mut s_move: HashMap<u16, f64> = HashMap::new();
            let mut s_pair: HashMap<(u16, u16), f64> = HashMap::new();
            for c in v {
                let x = c.count as f64;
                let k = class(&c.spec);
                *s_item[k].entry(c.spec.item.0).or_default() += x;
                s_item_n[k] += x;
                *s_ab.entry(c.spec.ability.0).or_default() += x;
                let ms = &c.spec.moves[..(c.spec.nmoves as usize).min(4)];
                for (a, m) in ms.iter().enumerate() {
                    *s_move.entry(m.0).or_default() += x;
                    for o in &ms[a + 1..] {
                        let pk = if m.0 < o.0 { (m.0, o.0) } else { (o.0, m.0) };
                        *s_pair.entry(pk).or_default() += x;
                    }
                }
            }
            let abilities: Vec<AbilityId> = sp.data().abilities.iter().copied().filter(|a| a.0 != 0).collect();
            // the item model per class: (item, probability), most likely first
            let item_model: Vec<Vec<(ItemId, f64)>> = (0..4)
                .map(|k| {
                    let mut cand: Vec<u16> = s_item[k].keys().copied().collect();
                    cand.extend(g_items_sorted[k].iter().take(40).map(|x| x.0));
                    cand.sort();
                    cand.dedup();
                    let mut v: Vec<(ItemId, f64)> = cand
                        .into_iter()
                        .map(ItemId)
                        .filter(|&i| crate::complete::item_legal(sp, i))
                        .map(|i| {
                            let g = g_item[k].get(&i.0).copied().unwrap_or(0.0) / g_item_n[k].max(1.0);
                            (i, (s_item[k].get(&i.0).copied().unwrap_or(0.0) + a * g) / (s_item_n[k] + a).max(1e-12))
                        })
                        .collect();
                    let z: f64 = v.iter().map(|x| x.1).sum();
                    if z > 0.0 {
                        for x in v.iter_mut() {
                            x.1 /= z;
                        }
                    }
                    v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap().then(a.0 .0.cmp(&b.0 .0)));
                    v
                })
                .collect();
            let ab_model: Vec<(AbilityId, f64)> = {
                let na = abilities.len().max(1) as f64;
                let mut v: Vec<(AbilityId, f64)> = abilities.iter().map(|&x| (x, s_ab.get(&x.0).copied().unwrap_or(0.0) + a / na)).collect();
                let z: f64 = v.iter().map(|x| x.1).sum();
                for x in v.iter_mut() {
                    x.1 /= z.max(1e-12);
                }
                v
            };
            // moves tried: the species' own, then the most used of all builds it may learn
            let mut tried: Vec<u16> = s_move.keys().copied().collect();
            tried.extend(g_moves.iter().map(|x| x.0).filter(|&m| crate::complete::move_legal(sp, MoveId(m))).take(40));
            tried.sort();
            tried.dedup();
            tried.retain(|&m| crate::complete::move_legal(sp, MoveId(m)) || s_move.contains_key(&m));
            let gshare = |m: u16| g_move.get(&m).copied().unwrap_or(0.0) / g_n.max(1.0);
            let base_m: HashMap<u16, f64> = tried.iter().map(|&m| (m, s_move.get(&m).copied().unwrap_or(0.0) + a * gshare(m))).collect();
            // (build, weight): the table's at L P(t), then the made ones
            let mut rows: Vec<(MonSpec, f64)> = v.iter().map(|c| (c.spec, lambda * c.count as f64 / n)).collect();
            let mut at: HashMap<(u16, u16, u8, [u8; 6], [u16; 4]), usize> = HashMap::new();
            for (j, r) in rows.iter().enumerate() {
                at.entry(key(&r.0)).or_insert(j);
            }
            let own_n = rows.len();
            let mut add = |rows: &mut Vec<(MonSpec, f64)>, s: MonSpec, x: f64| {
                if x <= 0.0 {
                    return;
                }
                match at.get(&key(&s)) {
                    Some(&j) => rows[j].1 += x,
                    None => {
                        at.insert(key(&s), rows.len());
                        rows.push((s, x));
                    }
                }
            };
            let mu = (1.0 - lambda) / 3.0;
            for c in v {
                let pt = c.count as f64 / n;
                let k = class(&c.spec);
                // the item
                let im = &item_model[k];
                let mut left = 1.0;
                for &(i, p) in im.iter().take(bo.items) {
                    left -= p;
                    let s2 = MonSpec { item: i, ..c.spec };
                    add(&mut rows, s2, mu * pt * p);
                }
                // what the items not made would have taken stays with t
                if left > 0.0 {
                    add(&mut rows, c.spec, mu * pt * left);
                }
                // the ability
                if ab_model.is_empty() {
                    add(&mut rows, c.spec, mu * pt);
                }
                for &(a, p) in &ab_model {
                    add(&mut rows, MonSpec { ability: a, ..c.spec }, mu * pt * p);
                }
                // one move
                let nm = (c.spec.nmoves as usize).min(4);
                if nm == 0 {
                    add(&mut rows, c.spec, mu * pt);
                    continue;
                }
                let ms: Vec<MoveId> = c.spec.moves[..nm].to_vec();
                for j in 0..nm {
                    let kept: Vec<u16> = ms.iter().enumerate().filter(|(q, _)| *q != j).map(|(_, m)| m.0).collect();
                    let mut sc: Vec<(u16, f64)> = tried
                        .iter()
                        .filter(|m| !ms.iter().any(|x| x.0 == **m) || **m == ms[j].0)
                        .map(|&m| {
                            let nmv = s_move.get(&m).copied().unwrap_or(0.0);
                            let lift: f64 = kept
                                .iter()
                                .map(|&o| {
                                    let pk = if m < o { (m, o) } else { (o, m) };
                                    let no = s_move.get(&o).copied().unwrap_or(0.0);
                                    (s_pair.get(&pk).copied().unwrap_or(0.0) / unit + 1.0) / (nmv * no / n.max(1e-12) / unit + 1.0)
                                })
                                .product();
                            (m, base_m.get(&m).copied().unwrap_or(0.0) * lift)
                        })
                        .collect();
                    let z: f64 = sc.iter().map(|x| x.1).sum();
                    if !(z > 0.0) {
                        add(&mut rows, c.spec, mu * pt / nm as f64);
                        continue;
                    }
                    sc.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap().then(a.0.cmp(&b.0)));
                    // the `moves` most likely, and the `fresh` most likely of those the species was
                    // never seen with
                    let mut pick: Vec<(u16, f64)> = sc.iter().take(bo.moves).copied().collect();
                    pick.extend(sc.iter().skip(bo.moves).filter(|x| !s_move.contains_key(&x.0)).take(bo.fresh).copied());
                    let mut left = 1.0;
                    for &(m, x) in pick.iter() {
                        let p = x / z;
                        left -= p;
                        let mut s2 = c.spec;
                        s2.moves[j] = MoveId(m);
                        add(&mut rows, s2, mu * pt / nm as f64 * p);
                    }
                    if left > 0.0 {
                        add(&mut rows, c.spec, mu * pt / nm as f64 * left);
                    }
                }
            }
            // the made builds, by weight, at most `cap`
            let mut made: Vec<(MonSpec, f64)> = rows.split_off(own_n);
            made.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
            made.truncate(bo.cap);
            rows.extend(made);
            let mut cands: Vec<Cand> = rows.into_iter().map(|(s, x)| Cand { spec: s, count: ((x * 1e6).round().min(u32::MAX as f64) as u32).max(1) }).collect();
            cands.sort_by(|a, b| b.count.cmp(&a.count));
            out.by.push(cands);
        }
        out.info.scaled = true;
        out
    }
    /// `of` over the teams `filter` keeps (each team's date in `dates`, None undated).
    pub fn of_dated(teams: &[[MonSpec; 6]], dates: &[Option<String>], filter: &crate::teams::DateFilter) -> BuildTable {
        let keep: Vec<usize> = if filter.is_none() { (0..teams.len()).collect() } else { filter.select(dates) };
        let mut t = BuildTable::default();
        for &i in &keep {
            for s in &teams[i] {
                t.add(s, 1);
            }
        }
        let kept: Vec<Option<String>> = keep.iter().map(|&i| dates.get(i).cloned().flatten()).collect();
        t.info = TableInfo::of_teams("pool", &kept, filter);
        t.sorted()
    }
    /// A builds file: an object of species names, each a list of sets in teams.json's format with
    /// an optional `count` (default 1; the species may be left out of the set) and dates
    /// (`sightings`: `dates`, or `first` and `last`), or a plain teams.json (a list of teams, dated
    /// or not).
    pub fn from_json(text: &str) -> Result<BuildTable, String> {
        BuildTable::from_json_filtered(text, &crate::teams::DateFilter::default())
    }
    /// `from_json` keeping only the teams or sightings `filter` keeps (`teams::DateFilter`; for a
    /// file of species the N most recent sightings over the whole file, a set's count in proportion
    /// to its sightings kept, at least 1 when one is). Without a filter every count is as written.
    pub fn from_json_filtered(text: &str, filter: &crate::teams::DateFilter) -> Result<BuildTable, String> {
        use crate::teams::Json;
        let j = Json::parse(text)?;
        if let Json::Arr(_) = j {
            let p = crate::teams::TeamPool::read(text)?;
            if p.teams.is_empty() {
                return Err(format!("builds: a list but no valid team ({})", crate::teams::first_errors(&p.errors, 3)));
            }
            // a builds file of teams counts each team once, a member's alternatives at their
            // shares; its brings add nothing (lookahead's `seenweight` is for the pool, not for
            // builds=)
            let mut t = if p.sets.iter().all(|s| s.is_plain()) { BuildTable::of_dated(&p.teams, &p.dates, filter) } else { BuildTable::of_pool(&p.teams, &p.dates, &p.sets, filter, 0.0) };
            t.info.from = "builds";
            return Ok(t);
        }
        let Json::Obj(species) = j else { return Err("builds: need an object of species or a list of teams".into()) };
        let mut rows: Vec<Sighted> = Vec::new();
        for (name, list) in &species {
            let sets = list.as_arr().ok_or_else(|| format!("builds: {:?} is not a list of sets", name))?;
            for (k, set) in sets.iter().enumerate() {
                let Json::Obj(fields) = set else { return Err(format!("builds: {} set {}: not an object", name, k)) };
                let mut fields = fields.clone();
                let (groups, per, count) = sightings(set, &format!("{} set {}", name, k))?;
                fields.retain(|(f, _)| !matches!(f.as_str(), "count" | "dates" | "first" | "last"));
                if set.get("species").is_none() {
                    fields.push(("species".into(), Json::Str(name.clone())));
                }
                // gender does not matter to a build
                if set.get("gender").is_none() {
                    fields.push(("gender".into(), Json::Str("M".into())));
                }
                let spec = crate::teams::mon_spec(&Json::Obj(fields)).map_err(|e| format!("builds: {} set {}: {}", name, k, e))?;
                rows.push(Sighted { spec, groups, per, count });
            }
        }
        // the sightings kept, per row and group
        let mut kept: Vec<Vec<u64>> = rows.iter().map(|r| r.groups.iter().map(|g| g.1).collect()).collect();
        if !filter.is_none() {
            let mut all: Vec<(usize, usize)> = Vec::new();
            for (r, row) in rows.iter().enumerate() {
                for (g, grp) in row.groups.iter().enumerate() {
                    if filter.after(grp.0.as_deref()) {
                        all.push((r, g));
                    } else {
                        kept[r][g] = 0;
                    }
                }
            }
            if let Some(n) = filter.recent {
                // the latest first; stable, so ties keep file order; undated last
                all.sort_by(|a, b| rows[b.0].groups[b.1].0.cmp(&rows[a.0].groups[a.1].0));
                let mut left = n as u64;
                for (r, g) in all {
                    let m = kept[r][g].min(left);
                    kept[r][g] = m;
                    left -= m;
                }
            }
        }
        let mut t = BuildTable::default();
        let mut info = TableInfo { from: "builds", sightings: true, filter: filter.clone(), ..TableInfo::default() };
        for (r, row) in rows.iter().enumerate() {
            let m: u64 = kept[r].iter().sum();
            for (g, grp) in row.groups.iter().enumerate() {
                if kept[r][g] == 0 {
                    continue;
                }
                info.n += kept[r][g];
                if let Some(d) = &grp.0 {
                    info.dated += kept[r][g];
                    if info.first.as_ref().map_or(true, |f| d < f) {
                        info.first = Some(d.clone());
                    }
                    if info.last.as_ref().map_or(true, |l| d > l) {
                        info.last = Some(d.clone());
                    }
                }
            }
            let all_kept = m == row.groups.iter().map(|g| g.1).sum::<u64>();
            let count = if all_kept {
                row.count
            } else if m == 0 || row.count == 0 {
                0
            } else {
                ((m as f64 * row.per).round() as u32).max(1)
            };
            t.add(&row.spec, count);
        }
        t.info = info;
        Ok(t.sorted())
    }
    /// The table's moves, items, abilities and spreads by count, for the fill
    /// (`complete::fill_build`).
    pub fn prior(&self) -> &crate::complete::Prior {
        self.prior.get_or_init(|| crate::complete::Prior::of(self))
    }
    /// The builds of `sp`; for a form the table has none of, its base species' builds when the form
    /// has the same stats, types and abilities (`same_as_base`: Vivillon-Pokeball drawn from
    /// "Vivillon"), rather than leaving such a form to the fill.
    pub fn get(&self, sp: SpeciesId) -> &[Cand] {
        let own = self.by.get(sp.0 as usize).map_or(&[][..], |v| &v[..]);
        match same_as_base(sp) {
            Some(base) if own.is_empty() => self.by.get(base.0 as usize).map_or(&[], |v| &v[..]),
            _ => own,
        }
    }
}

/// The base species of form `sp` when the form differs from it in nothing a build or the battle
/// reads: the same base stats, types and abilities, not a Mega (Vivillon's patterns, Alcremie's
/// flavours, Mimikyu-Busted); None for a base species or another form.
pub fn same_as_base(sp: SpeciesId) -> Option<SpeciesId> {
    let d = sp.data();
    let base = d.base_species;
    if base == sp || base.0 == 0 || d.is_mega {
        return None;
    }
    let b = base.data();
    (b.base_stats == d.base_stats && b.types == d.types && b.abilities == d.abilities).then_some(base)
}

/// The shipped pool's build table, for callers that give no pool.
pub fn default_builds() -> Arc<BuildTable> {
    static B: OnceLock<Arc<BuildTable>> = OnceLock::new();
    B.get_or_init(|| {
        let text = include_str!("../../python/champions_gym/data/teams.json");
        let p = crate::teams::TeamPool::from_json(text).unwrap_or_default();
        let mut t = BuildTable::of_dated(&p.teams, &p.dates, &crate::teams::DateFilter::default());
        t.info.from = "shipped";
        Arc::new(t)
    })
    .clone()
}

/// The shipped pool's build table over the teams `filter` keeps (`default_builds` without one).
pub fn default_builds_filtered(filter: &crate::teams::DateFilter) -> Arc<BuildTable> {
    if filter.is_none() {
        return default_builds();
    }
    static C: OnceLock<Mutex<Vec<(crate::teams::DateFilter, Arc<BuildTable>)>>> = OnceLock::new();
    let c = C.get_or_init(|| Mutex::new(Vec::new()));
    let mut c = c.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, t)) = c.iter().find(|(k, _)| k == filter) {
        return t.clone();
    }
    let text = include_str!("../../python/champions_gym/data/teams.json");
    let p = crate::teams::TeamPool::from_json(text).unwrap_or_default();
    let mut t = BuildTable::of_dated(&p.teams, &p.dates, filter);
    t.info.from = "shipped";
    let t = Arc::new(t);
    if c.len() >= 16 {
        c.remove(0);
    }
    c.push((filter.clone(), t.clone()));
    t
}

/// The shipped pool, read once.
fn shipped_pool() -> &'static crate::teams::TeamPool {
    static P: OnceLock<crate::teams::TeamPool> = OnceLock::new();
    P.get_or_init(|| crate::teams::TeamPool::from_json(include_str!("../../python/champions_gym/data/teams.json")).unwrap_or_default())
}

/// The shipped pool's build table over the teams `filter` keeps, with its live sightings at
/// `seenweight` (`BuildTable::of_pool`); `default_builds_filtered` when every set of the shipped
/// pool is plain (no build alternatives).
pub fn default_builds_seen(filter: &crate::teams::DateFilter, seenweight: f64) -> Arc<BuildTable> {
    let p = shipped_pool();
    if p.sets.iter().all(|s| s.is_plain()) {
        return default_builds_filtered(filter);
    }
    static C: OnceLock<Mutex<Vec<((crate::teams::DateFilter, u64), Arc<BuildTable>)>>> = OnceLock::new();
    let c = C.get_or_init(|| Mutex::new(Vec::new()));
    let mut c = c.lock().unwrap_or_else(|e| e.into_inner());
    let key = (filter.clone(), seenweight.to_bits());
    if let Some((_, t)) = c.iter().find(|(k, _)| *k == key) {
        return t.clone();
    }
    let mut t = BuildTable::of_pool(&p.teams, &p.dates, &p.sets, filter, seenweight);
    t.info.from = "shipped";
    let t = Arc::new(t);
    if c.len() >= 16 {
        c.remove(0);
    }
    c.push((key, t.clone()));
    t
}

/// One battle's weighting of a pool's build table (`BuildTable::of_pool_weighed`). Every part off
/// by default: then the table is `of_pool`'s.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Weigh {
    /// the time split (the accuracy audit; not a `lookahead` option): only what is dated before
    /// this day (days from 1970-01-01): undated teams kept, a dated team only when one of its
    /// recorded battles (none recorded: its own date) is on an earlier day, and of its sightings
    /// only those of earlier days
    pub before: Option<i64>,
    /// the battle's day, which `decay` measures ages from (None: no decay)
    pub day: Option<i64>,
    /// `decay` D in days (0: off): a dated team's own count times exp(-age / D), its age the
    /// battle's day less its latest sighting by then (else its date); each sighting times exp(-its
    /// age / D)
    pub decay: f64,
    /// `seencap` C (0: no cap): per member of a ladder team, only its C largest sighting counts
    /// (with `decay` the C most recent); C at most when the sightings' days were not read
    pub seencap: u32,
    /// `teammates` W (0: off): a ladder or weighted (op.gg) team's counts for a member, its own and
    /// its sightings, times 1 + W x the species of the team other than the member's own that are in
    /// `preview`
    pub teammates: f64,
    /// the opponent's preview six (`teammates`)
    pub preview: Vec<SpeciesId>,
    /// `opggweight`: the own count of a team that gives a `weight` and is not a ladder team
    /// (op.gg's 3); None: its weight
    pub opgg: Option<f64>,
    /// `ladderweight`: the own count of a `pcsa-ladder` team (None: its weight, else 1)
    pub ladder: Option<f64>,
    /// `plainweight`: the own count of a team that is not a ladder team and gives no weight (None:
    /// `PLAIN_WEIGHT`, or 1 in a pool of plain teams only)
    pub plain: Option<f64>,
    /// `guessweight`: the factor on every count (its own and its sightings) of a ladder team's member
    /// written with build alternatives whose `confirmed` parts name no item: its item was never shown,
    /// so every alternative's item is a guess (None: 1)
    pub guess: Option<f64>,
    /// `backoff`: the table backed off to its builds' parts (`BuildTable::backoff`)
    pub backoff: Option<Backoff>,
}

/// `BuildTable::backoff`'s parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Backoff {
    /// the table's own builds' share (when `k` is 0)
    pub lambda: f64,
    /// above 0: L per species, N / (N + k), N its weight in teams
    pub k: f64,
    /// the weight of all species' shares in a species' item, ability and move models, in teams (a
    /// prior count: a species seen in few teams leans on it more)
    pub alpha: f64,
    /// items and moves made per build (and per slot)
    pub items: usize,
    pub moves: usize,
    /// moves made per slot beyond `moves` among those the species was never seen with
    pub fresh: usize,
    /// made builds kept per species
    pub cap: usize,
}

impl Default for Backoff {
    fn default() -> Self {
        Backoff { lambda: 0.8, k: 0.0, alpha: 1.0, items: 6, moves: 4, fresh: 0, cap: 120 }
    }
}

impl Weigh {
    /// Whether any part acts.
    pub fn is_off(&self) -> bool {
        self.before.is_none() && (self.decay <= 0.0 || self.day.is_none()) && self.seencap == 0 && self.teammates <= 0.0 && self.opgg.is_none() && self.ladder.is_none() && self.plain.is_none() && self.guess.is_none() && self.backoff.is_none()
    }
}

/// The shipped pool's table over the teams `filter` keeps, with live sightings at `seenweight`,
/// weighed by `w` (`BuildTable::of_pool_weighed`; not cached).
pub fn shipped_weighed(filter: &crate::teams::DateFilter, seenweight: f64, w: &Weigh) -> BuildTable {
    let p = shipped_pool();
    let mut t = BuildTable::of_pool_weighed(&p.teams, &p.dates, &p.sets, filter, seenweight, w);
    t.info.from = "shipped";
    t
}

/// A pool as `BuildTable::of_pool_weighed` reads it: teams, dates and what each team holds beyond
/// its sets.
pub type PoolCopy = (Vec<[MonSpec; 6]>, Vec<Option<String>>, Vec<players::TeamSets>);

/// One shared copy per pool (keyed as `builds_for_pool`; `sets` None: plain sets), for the tables
/// weighed per battle.
pub fn pool_copy(teams: &[[MonSpec; 6]], dates: &[Option<String>], sets: Option<&[players::TeamSets]>) -> Arc<PoolCopy> {
    type Key = (usize, Option<usize>, usize, Option<MonSpec>, Option<MonSpec>, Option<String>, Option<String>);
    static C: OnceLock<Mutex<Vec<(Key, Arc<PoolCopy>)>>> = OnceLock::new();
    let key: Key = (teams.as_ptr() as usize, sets.map(|s| s.as_ptr() as usize), teams.len(), teams.first().map(|t| t[0]), teams.last().map(|t| t[5]), dates.first().cloned().flatten(), dates.last().cloned().flatten());
    let c = C.get_or_init(|| Mutex::new(Vec::new()));
    let mut c = c.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, u)) = c.iter().find(|(k, _)| *k == key) {
        return u.clone();
    }
    let s = match sets {
        Some(s) => s.to_vec(),
        None => vec![players::TeamSets::default(); teams.len()],
    };
    let u = Arc::new((teams.to_vec(), dates.to_vec(), s));
    if c.len() >= 16 {
        c.remove(0);
    }
    c.push((key, u.clone()));
    u
}

/// `BuildTable::of_pool_weighed` of a shared pool copy (`pool_copy`; None: the shipped pool, as
/// `shipped_weighed`), cached per pool, filter, `seenweight` and weighing (its day included, so a
/// new day makes a new table). For weighings that do not depend on the battle (`teammates` off).
pub fn weighed_cached(pool: Option<&Arc<PoolCopy>>, filter: &crate::teams::DateFilter, seenweight: f64, w: &Weigh) -> Arc<BuildTable> {
    type Entry = (Option<Arc<PoolCopy>>, crate::teams::DateFilter, u64, Weigh, Arc<BuildTable>);
    static C: OnceLock<Mutex<Vec<Entry>>> = OnceLock::new();
    let c = C.get_or_init(|| Mutex::new(Vec::new()));
    let mut c = c.lock().unwrap_or_else(|e| e.into_inner());
    let same = |e: &Entry| match (&e.0, pool) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    } && e.1 == *filter && e.2 == seenweight.to_bits() && e.3 == *w;
    if let Some(e) = c.iter().find(|e| same(e)) {
        return e.4.clone();
    }
    let t = Arc::new(match pool {
        Some(p) => BuildTable::of_pool_weighed(&p.0, &p.1, &p.2, filter, seenweight, w),
        None => shipped_weighed(filter, seenweight, w),
    });
    if c.len() >= 16 {
        c.remove(0);
    }
    c.push((pool.cloned(), filter.clone(), seenweight.to_bits(), w.clone(), t.clone()));
    t
}

/// A pool's build table with what its teams hold beyond their sets (`BuildTable::of_pool`; `sets`
/// one per team), cached per pool, filter and `seenweight`; `builds_for_dated` when every team is
/// plain sets with no recorded brings.
pub fn builds_for_pool(teams: &[[MonSpec; 6]], dates: &[Option<String>], sets: &[players::TeamSets], filter: &crate::teams::DateFilter, seenweight: f64) -> Arc<BuildTable> {
    if sets.iter().all(|s| s.is_plain()) {
        return builds_for_dated(teams, dates, filter);
    }
    type Key = (usize, usize, usize, Option<MonSpec>, Option<MonSpec>, crate::teams::DateFilter, Option<String>, Option<String>, u64);
    static C: OnceLock<Mutex<Vec<(Key, Arc<BuildTable>)>>> = OnceLock::new();
    let key: Key = (teams.as_ptr() as usize, sets.as_ptr() as usize, teams.len(), teams.first().map(|t| t[0]), teams.last().map(|t| t[5]), filter.clone(), dates.first().cloned().flatten(), dates.last().cloned().flatten(), seenweight.to_bits());
    let c = C.get_or_init(|| Mutex::new(Vec::new()));
    let mut c = c.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, u)) = c.iter().find(|(k, _)| *k == key) {
        return u.clone();
    }
    let u = Arc::new(BuildTable::of_pool(teams, dates, sets, filter, seenweight));
    if c.len() >= 16 {
        c.remove(0);
    }
    c.push((key, u.clone()));
    u
}

/// One build table per pool (keyed as `usage_for`).
pub fn builds_for(teams: &[[MonSpec; 6]]) -> Arc<BuildTable> {
    type Key = (usize, usize, Option<MonSpec>, Option<MonSpec>);
    static C: OnceLock<Mutex<Vec<(Key, Arc<BuildTable>)>>> = OnceLock::new();
    let key: Key = (teams.as_ptr() as usize, teams.len(), teams.first().map(|t| t[0]), teams.last().map(|t| t[5]));
    let c = C.get_or_init(|| Mutex::new(Vec::new()));
    let mut c = c.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, u)) = c.iter().find(|(k, _)| *k == key) {
        return u.clone();
    }
    let u = Arc::new(BuildTable::of(teams));
    if c.len() >= 16 {
        c.remove(0);
    }
    c.push((key, u.clone()));
    u
}

/// `builds_for` with the pool's dates (None: undated) over the teams `filter` keeps; `builds_for`
/// itself when no team is dated and there is no filter.
pub fn builds_for_dated(teams: &[[MonSpec; 6]], dates: &[Option<String>], filter: &crate::teams::DateFilter) -> Arc<BuildTable> {
    if filter.is_none() && dates.iter().all(|d| d.is_none()) {
        return builds_for(teams);
    }
    type Key = (usize, usize, Option<MonSpec>, Option<MonSpec>, crate::teams::DateFilter, Option<String>, Option<String>);
    static C: OnceLock<Mutex<Vec<(Key, Arc<BuildTable>)>>> = OnceLock::new();
    let key: Key = (teams.as_ptr() as usize, teams.len(), teams.first().map(|t| t[0]), teams.last().map(|t| t[5]), filter.clone(), dates.first().cloned().flatten(), dates.last().cloned().flatten());
    let c = C.get_or_init(|| Mutex::new(Vec::new()));
    let mut c = c.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, u)) = c.iter().find(|(k, _)| *k == key) {
        return u.clone();
    }
    let u = Arc::new(BuildTable::of_dated(teams, dates, filter));
    if c.len() >= 16 {
        c.remove(0);
    }
    c.push((key, u.clone()));
    u
}

/// A builds file's table, read once per path.
pub fn builds_file(path: &str) -> Result<Arc<BuildTable>, String> {
    builds_file_filtered(path, &crate::teams::DateFilter::default())
}

/// A builds file's table over the teams or sightings `filter` keeps
/// (`BuildTable::from_json_filtered`), read once per path and filter. A table with no build is
/// refused.
pub fn builds_file_filtered(path: &str, filter: &crate::teams::DateFilter) -> Result<Arc<BuildTable>, String> {
    static C: OnceLock<Mutex<Vec<((String, crate::teams::DateFilter), Arc<BuildTable>)>>> = OnceLock::new();
    let c = C.get_or_init(|| Mutex::new(Vec::new()));
    let mut c = c.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, t)) = c.iter().find(|(k, _)| k.0 == path && &k.1 == filter) {
        return Ok(t.clone());
    }
    let text = crate::teams::read_file(path)?;
    let t = Arc::new(BuildTable::from_json_filtered(&text, filter).map_err(|e| format!("{}: {}", path, e))?);
    if t.by.iter().all(|v| v.is_empty()) {
        return Err(if filter.is_none() { format!("{}: no build in the file", path) } else { format!("{}: no build left after {}", path, filter.describe()) });
    }
    c.push(((path.to_string(), filter.clone()), t.clone()));
    Ok(t)
}

/// What a pilot reads: the Battle with the opponent's sets filled in, their stats by preview slot,
/// and the nature and points used (for the endgame search).
#[derive(Clone, Copy, Debug)]
pub struct View {
    /// the Battle with the opponent's sets filled in
    pub b: Battle,
    /// the opponent's stats by preview slot
    pub stats: [Option<[u16; 6]>; 6],
    /// the nature and points used by preview slot
    pub build: [Option<(u8, [u8; 6])>; 6],
    /// the opposing preview slots whose item the real Battle had not shown before the fill: a
    /// filled "no item" there was never lost (no Unburden)
    pub unshown: [bool; 6],
}

impl View {
    /// Runs `f` reading this View: the opponent's builds and filled items as
    /// `players::view::with_opp_fill`.
    pub fn read<R>(&self, f: impl FnOnce() -> R) -> R {
        players::view::with_opp_fill(self.build, self.unshown, f)
    }
}

fn stats_of(form: SpeciesId, nature: u8, evs: [u8; 6]) -> [u16; 6] {
    let base = form.data().base_stats;
    let st = [Stat::Hp, Stat::Atk, Stat::Def, Stat::Spa, Stat::Spd, Stat::Spe];
    let mut out = [0u16; 6];
    for i in 0..6 {
        out[i] = stat_from_points(base[i], evs[i], st[i], nature);
    }
    out
}

/// The form the opposing Pokémon is in (for its stats).
fn form_of(b: &Battle, slot: usize) -> Option<SpeciesId> {
    let m = &b.sides[1].team[slot];
    m.form.or(m.species).or(m.preview)
}

/// The plain Battle (`fixed`): nothing filled.
pub fn plain(b: &Battle) -> View {
    View { b: *b, stats: [None; 6], build: [None; 6], unshown: players::view::items_unshown(b) }
}

/// The Battle filled from the pool's usage table.
pub fn from_pool(b: &Battle, u: &Usage) -> View {
    let mut v = plain(b);
    for j in 0..6 {
        let m = &mut v.b.sides[1].team[j];
        let Some(sp) = m.species.or(m.preview) else { continue };
        let Some(su) = u.get(sp) else { continue };
        let mut n = m.moves.iter().flatten().count();
        for &mv in &su.moves {
            if n >= 4 {
                break;
            }
            if !m.moves.contains(&Some(mv)) {
                if let Some(e) = m.moves.iter().position(|x| x.is_none()) {
                    m.moves[e] = Some(mv);
                    n += 1;
                }
            }
        }
        let Some(bd) = su.build else { continue };
        let item_ok = match m.item {
            ItemState::Unknown => true,
            ItemState::Held(i) => i == bd.item,
            ItemState::Gone(Some(i)) => i == bd.item,
            ItemState::Gone(None) => bd.item.0 == 0,
        };
        // a Mega form's own ability is not the brought one (`from_battle::mega_form_ability`)
        let shown_ab = m.base_ability.or(m.ability).filter(|a| !crate::from_battle::mega_form_ability(m, *a));
        let ab_ok = shown_ab.map_or(true, |a| a == bd.ability);
        if !(item_ok && ab_ok) {
            continue;
        }
        if m.item == ItemState::Unknown {
            m.item = if bd.item.0 == 0 { ItemState::Gone(None) } else { ItemState::Held(bd.item) };
        }
        if m.ability.is_none() {
            m.ability = Some(bd.ability);
            m.base_ability = m.base_ability.or(Some(bd.ability));
        }
        v.build[j] = Some((bd.nature, bd.evs));
    }
    for j in 0..6 {
        if let (Some((n, e)), Some(f)) = (v.build[j], form_of(&v.b, j)) {
            v.stats[j] = Some(stats_of(f, n, e));
        }
    }
    v
}

/// The Battle with the opponent's true brought sets (the oracle option).
pub fn from_truth(b: &Battle, t: &OppTruth) -> View {
    let truth = obs::Truth { sets: &t.sets, brought: t.brought };
    let mut v = View { b: obs::reveal(b, &truth), stats: [None; 6], build: [None; 6], unshown: players::view::items_unshown(b) };
    for j in 0..6 {
        if t.brought[j] {
            v.build[j] = Some((t.sets[j].nature, t.sets[j].evs));
            if let Some(f) = form_of(&v.b, j) {
                v.stats[j] = Some(stats_of(f, t.sets[j].nature, t.sets[j].evs));
            }
        }
    }
    v
}

/// Any built-in Player reading a View instead of its Battle: `<name>@sets=pool` (unknowns from the
/// pool's usage table) and `<name>@oracle=1` (the opponent's true sets where the caller has them,
/// else `sets`). What may be chosen still comes from the real Battle: a choice it does not allow is
/// asked again on the real Battle.
pub struct Derived {
    /// the player asked
    pub inner: Box<dyn players::Player>,
    /// `sets=pool`: fill from the pool's usage table
    pub pool_sets: bool,
    /// `oracle=1`: the opponent's true sets where the caller has them
    pub oracle: bool,
    usage: Arc<Usage>,
}

impl Derived {
    /// `inner` with these options and the shipped pool's usage table.
    pub fn new(inner: Box<dyn players::Player>, pool_sets: bool, oracle: bool) -> Derived {
        Derived { inner, pool_sets, oracle, usage: default_usage() }
    }
    fn view(&self, b: &Battle, truth: Option<&OppTruth>) -> View {
        match truth {
            Some(t) if self.oracle => from_truth(b, t),
            _ if self.pool_sets => from_pool(b, &self.usage),
            _ => plain(b),
        }
    }
    fn choose(&mut self, b: &Battle, truth: Option<&OppTruth>, kind: battle::ReqKind, rng: &mut players::Rng) -> usize {
        let v = self.view(b, truth);
        let r0 = *rng;
        let inner = &mut self.inner;
        let a = v.read(|| inner.choose_move(&v.b, kind, rng));
        let l = battle::legal(b, kind);
        if l.count() == 0 || l.mask.get(a).copied().unwrap_or(false) {
            return a;
        }
        *rng = r0;
        self.inner.choose_move(b, kind, rng)
    }
}

impl players::Player for Derived {
    fn name(&self) -> &'static str {
        self.inner.name()
    }
    fn teampreview(&mut self, b: &Battle, rng: &mut players::Rng) -> [u8; 3] {
        let v = self.view(b, None);
        let inner = &mut self.inner;
        v.read(|| inner.teampreview(&v.b, rng))
    }
    fn choose_move(&mut self, b: &Battle, kind: battle::ReqKind, rng: &mut players::Rng) -> usize {
        self.choose(b, None, kind, rng)
    }
    fn fired(&self) -> Vec<(&'static str, u64)> {
        self.inner.fired()
    }
    fn use_pool(&mut self, teams: &[[MonSpec; 6]]) {
        if !teams.is_empty() {
            self.usage = usage_for(teams);
        }
        self.inner.use_pool(teams);
    }
    fn use_pool_sets(&mut self, teams: &[[MonSpec; 6]], dates: &[Option<String>], sets: &[players::TeamSets]) {
        if !teams.is_empty() {
            self.usage = usage_for(teams);
        }
        self.inner.use_pool_sets(teams, dates, sets);
    }
    fn use_pool_dated(&mut self, teams: &[[MonSpec; 6]], dates: &[Option<String>]) {
        if !teams.is_empty() {
            self.usage = usage_for(teams);
        }
        self.inner.use_pool_dated(teams, dates);
    }
    fn wants_truth(&self) -> bool {
        self.oracle
    }
    fn choose_move_truth(&mut self, b: &Battle, truth: &OppTruth, kind: battle::ReqKind, rng: &mut players::Rng) -> usize {
        self.choose(b, Some(truth), kind, rng)
    }
    fn search_notes(&mut self) -> Option<battle::json::Json> {
        self.inner.search_notes()
    }
}

/// Splits `sets=` and `oracle=` off a built-in name's options: (the name without them, pool sets,
/// oracle); None when one of them has a bad value; `Some((name, None, None))`-like when absent.
pub fn split_options(name: &str) -> Option<(String, Option<bool>, Option<bool>)> {
    let Some((head, opts)) = name.split_once('@') else { return Some((name.to_string(), None, None)) };
    let (mut sets, mut oracle) = (None, None);
    let mut rest: Vec<&str> = Vec::new();
    for kv in opts.split(',').filter(|s| !s.is_empty()) {
        match kv.split_once('=').map(|(k, v)| (k.trim(), v.trim())) {
            Some(("sets", v)) => {
                sets = Some(match v {
                    "pool" => true,
                    "fixed" => false,
                    _ => return None,
                })
            }
            Some(("oracle", v)) => {
                oracle = Some(match v {
                    "1" => true,
                    "0" => false,
                    _ => return None,
                })
            }
            _ => rest.push(kv),
        }
    }
    let n = if rest.is_empty() { head.to_string() } else { format!("{}@{}", head, rest.join(",")) };
    Some((n, sets, oracle))
}
