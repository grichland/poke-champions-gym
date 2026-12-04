//! What a player assumes about the opponent's unrevealed sets (the user's decision of 22 Nov, an
//! exception to D4/D7 for these six players only): a usage table counted at run time from the team pool in
//! use, static per pool and species, with no belief updated from play. Per species: its moves by how often
//! the pool's sets carry them, and its most common build (item, ability, nature and stat points).
//!
//! A pilot reads a `View`: its Battle with each opposing Pokémon's revealed moves filled to four from the
//! species' most common moves, and its unrevealed item and ability (and its stats) from the common build. A
//! revealed item or ability that differs from the common build drops the build (CG's fixed rule then); a
//! Mega form's own ability, shown since it Mega Evolved, is not the brought one and drops nothing.
//! Species the pool lacks keep `lookahead`'s placeholders. With the oracle option the View is the Battle
//! with the opponent's true brought sets (`obs::reveal`) and their true stats.
//!
//! `BuildTable`: per species, the distinct sets of a pool or of a builds file with how often each appears,
//! static like the usage table; `lookahead@worlds=N` draws opposing builds from it.

use battle::{Battle, ItemState};
use cg_engine::sim::calc::stat_from_points;
use cg_engine::sim::data::*;
use cg_engine::sim::options::MonSpec;
use players::OppTruth;
use std::sync::{Arc, Mutex, OnceLock};

/// A species' most common build in the pool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Build {
    pub item: ItemId,
    pub ability: AbilityId,
    pub nature: u8,
    pub evs: [u8; 6],
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct SpeciesUse {
    /// most common first (ties: first seen in the pool)
    pub moves: Vec<MoveId>,
    pub build: Option<Build>,
    /// sets of this species counted
    pub sets: u32,
}

/// Per species (by `SpeciesId` index), from one pool.
#[derive(Clone, Debug, Default)]
pub struct Usage {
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

/// One table per pool, shared by every pilot that reads it (pools are keyed by address, length and their
/// first and last sets).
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

/// One candidate build of a species (item, ability, moves, nature, stat points) and how often it was seen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cand {
    pub spec: MonSpec,
    pub count: u32,
}

/// Per species (by `SpeciesId` index), its distinct builds with counts, most common first (ties: first seen).
/// `lookahead@worlds=N` draws from it: from a builds file the caller gives, else from the pool in use.
#[derive(Clone, Debug, Default)]
pub struct BuildTable {
    pub by: Vec<Vec<Cand>>,
    /// what the fill of a complete build takes from the table (`complete::Prior`), made on first use
    prior: OnceLock<crate::complete::Prior>,
}

/// Two sets are one build when species, item, ability, nature, points and the moves (in any order) agree.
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
        t.sorted()
    }
    /// A builds file: an object of species names, each a list of sets in teams.json's format with an optional
    /// `count` (default 1; the species may be left out of the set), or a plain teams.json (a list of teams).
    pub fn from_json(text: &str) -> Result<BuildTable, String> {
        use crate::teams::Json;
        let j = Json::parse(text)?;
        if let Json::Arr(_) = j {
            let p = crate::teams::TeamPool::read(text)?;
            if p.teams.is_empty() {
                return Err(format!("builds: a list but no valid team ({})", crate::teams::first_errors(&p.errors, 3)));
            }
            return Ok(BuildTable::of(&p.teams));
        }
        let Json::Obj(species) = j else { return Err("builds: need an object of species or a list of teams".into()) };
        let mut t = BuildTable::default();
        for (name, list) in &species {
            let sets = list.as_arr().ok_or_else(|| format!("builds: {:?} is not a list of sets", name))?;
            for (k, set) in sets.iter().enumerate() {
                let Json::Obj(fields) = set else { return Err(format!("builds: {} set {}: not an object", name, k)) };
                let mut fields = fields.clone();
                let count = match set.get("count") {
                    None => 1,
                    Some(Json::Num(x)) if *x >= 0.0 && x.fract() == 0.0 && *x <= u32::MAX as f64 => *x as u32,
                    Some(_) => return Err(format!("builds: {} set {}: count is not a whole number", name, k)),
                };
                fields.retain(|(f, _)| f != "count");
                if set.get("species").is_none() {
                    fields.push(("species".into(), Json::Str(name.clone())));
                }
                // gender does not matter to a build
                if set.get("gender").is_none() {
                    fields.push(("gender".into(), Json::Str("M".into())));
                }
                let spec = crate::teams::mon_spec(&Json::Obj(fields)).map_err(|e| format!("builds: {} set {}: {}", name, k, e))?;
                t.add(&spec, count);
            }
        }
        Ok(t.sorted())
    }
    /// The table's moves, items, abilities and spreads by count, for the fill (`complete::fill_build`).
    pub fn prior(&self) -> &crate::complete::Prior {
        self.prior.get_or_init(|| crate::complete::Prior::of(self))
    }
    pub fn get(&self, sp: SpeciesId) -> &[Cand] {
        self.by.get(sp.0 as usize).map_or(&[], |v| &v[..])
    }
}

/// The shipped pool's build table, for callers that give no pool.
pub fn default_builds() -> Arc<BuildTable> {
    static B: OnceLock<Arc<BuildTable>> = OnceLock::new();
    B.get_or_init(|| {
        let text = include_str!("../../python/champions_gym/data/teams.json");
        let teams = crate::teams::TeamPool::from_json(text).map(|p| p.teams).unwrap_or_default();
        Arc::new(BuildTable::of(&teams))
    })
    .clone()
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

/// A builds file's table, read once per path.
pub fn builds_file(path: &str) -> Result<Arc<BuildTable>, String> {
    static C: OnceLock<Mutex<Vec<(String, Arc<BuildTable>)>>> = OnceLock::new();
    let c = C.get_or_init(|| Mutex::new(Vec::new()));
    let mut c = c.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, t)) = c.iter().find(|(k, _)| k == path) {
        return Ok(t.clone());
    }
    let text = crate::teams::read_file(path)?;
    let t = Arc::new(BuildTable::from_json(&text).map_err(|e| format!("{}: {}", path, e))?);
    if t.by.iter().all(|v| v.is_empty()) {
        return Err(format!("{}: no build in the file", path));
    }
    c.push((path.to_string(), t.clone()));
    Ok(t)
}

/// What a pilot reads: the Battle with the opponent's sets filled in, their stats by preview slot, and the
/// nature and points used (for the endgame search).
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub b: Battle,
    pub stats: [Option<[u16; 6]>; 6],
    pub build: [Option<(u8, [u8; 6])>; 6],
    /// the opposing preview slots whose item the real Battle had not shown before the fill: a filled "no
    /// item" there was never lost (no Unburden)
    pub unshown: [bool; 6],
}

impl View {
    /// Runs `f` reading this View: the opponent's builds and filled items as `players::view::with_opp_fill`.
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

/// Any built-in Player reading a View instead of its Battle: `<name>@sets=pool` (unknowns from the pool's
/// usage table) and `<name>@oracle=1` (the opponent's true sets where the caller has them, else `sets`).
/// What may be chosen still comes from the real Battle: a choice it does not allow is asked again on the
/// real Battle.
pub struct Derived {
    pub inner: Box<dyn players::Player>,
    pub pool_sets: bool,
    pub oracle: bool,
    usage: Arc<Usage>,
}

impl Derived {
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

/// Splits `sets=` and `oracle=` off a built-in name's options: (the name without them, pool sets, oracle);
/// None when one of them has a bad value; `Some((name, None, None))`-like when absent.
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
