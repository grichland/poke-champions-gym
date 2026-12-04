//! `lookahead`'s worlds (`worlds` 2 or more): guesses of the opponent's hidden information, each a possible
//! completion of their three with one guessed build per Pokemon whose build is not given.
//!
//! - Completions: the Pokemon that have entered (the lead first, then the others shown) plus a choice among
//!   the unseen preview members (10 choices once only the lead is out, 4 after a second has entered, 1 after
//!   the third); unseen members take the State's team slots in ascending preview index.
//! - Weight of a completion: the product over the unseen preview members of rate(species) for those in it
//!   and 1 - rate for those left out, normalised (`Rates`, from a `brings` file; 0.5 for a species it
//!   lacks; all equal without a file).
//! - Worlds: max(`worlds`, completions); one per completion first, the rest shared by weight (largest
//!   remainder) among the completions with a build to draw. A world weighs its completion's weight over
//!   its completion's number of worlds.
//! - Builds: a pure function of the Battle and a per-battle key (`Battle::key` mixed with the player's
//!   seed), so nothing is kept between decisions. For world (completion, draw j) and each Pokemon whose
//!   build is not given, every candidate build of the table gets a fixed number u from a hash of (key,
//!   completion, j, preview index, the build's content); its race key is -ln(u) / count (the smallest wins,
//!   so a build wins in proportion to its count). The world takes the best-keyed build that passes
//!   `excluded` and Item Clause (no item another of theirs is known to hold or drawn before in this world,
//!   in ascending preview index; ignored when it leaves nothing). A reveal that excludes the build moves the
//!   world to the next best passing build and changes nothing else in it (unless Item Clause then frees or
//!   takes an item another member's draw depends on).
//! - A world's id: completion (its three preview indices, ascending), draw number and redraw count (the
//!   candidates with a better key excluded now, over its three), as `c013-d0-r2`.

use crate::from_battle::{items_may_move, mega_form_ability, OppGuess};
use crate::sets::{BuildTable, Cand};
use crate::teams::mix;
use battle::{Battle, ItemState, MonState};
use cg_engine::sim::data::*;
use cg_engine::sim::MonSpec;
use std::sync::{Arc, Mutex, OnceLock};

/// Why a candidate build is not used: a reveal it contradicts, or Item Clause.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exclusion {
    /// a move it used that the build lacks
    Move,
    /// the item shown or lost differs
    Item,
    /// it Mega Evolved and the build does not hold that Mega Stone
    MegaStone,
    /// the ability shown differs
    Ability,
    /// another of theirs holds the item, or a build drawn before in the world does
    ItemClause,
}

/// The kinds of `Exclusion` in order, by the names the search notes use.
pub const EXCLUSIONS: [(Exclusion, &str); 5] = [(Exclusion::Move, "move"), (Exclusion::Item, "item"), (Exclusion::MegaStone, "mega_stone"), (Exclusion::Ability, "ability"), (Exclusion::ItemClause, "item_clause")];

/// The first reveal of opposing Pokemon `m` that build `c` contradicts, or None when it passes: every move
/// it used, its Mega Stone when it Mega Evolved, the item shown or lost (unless items may have changed
/// hands, `free`), the ability shown (not a Mega form's own). Every check of a build is made here.
pub fn excluded(m: &MonState, c: &MonSpec, free: bool) -> Option<Exclusion> {
    let mv = &c.moves[..(c.nmoves as usize).min(4)];
    if m.moves.iter().flatten().any(|x| *x != moves::STRUGGLE && !mv.contains(x)) {
        return Some(Exclusion::Move);
    }
    if let Some(stone) = m.form.filter(|f| f.data().is_mega).and_then(|f| f.data().mega_stone) {
        if c.item != stone {
            return Some(Exclusion::MegaStone);
        }
    }
    let shown_item = match m.item {
        ItemState::Held(i) | ItemState::Gone(Some(i)) => Some(i),
        _ => None,
    };
    if !free && shown_item.map_or(false, |i| i != c.item) {
        return Some(Exclusion::Item);
    }
    let shown_ab = m.base_ability.or(m.ability).filter(|a| !mega_form_ability(m, *a));
    if shown_ab.map_or(false, |a| a != c.ability) {
        return Some(Exclusion::Ability);
    }
    None
}

/// Per species, the rate at which it is brought when shown at preview (a `brings` file).
#[derive(Clone, Debug, Default)]
pub struct Rates {
    pub by: Vec<Option<f64>>,
}

impl Rates {
    /// A JSON object of species id (or name) to a rate between 0 and 1.
    pub fn from_json(text: &str) -> Result<Rates, String> {
        use crate::teams::Json;
        let Json::Obj(fields) = Json::parse(text)? else { return Err("brings: need an object of species and rates".into()) };
        let mut by = vec![None; SPECIES.len()];
        for (name, v) in &fields {
            let id: String = name.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
            let sp = SpeciesId::from_id(&id).ok_or_else(|| format!("brings: unknown species {:?}", name))?;
            let r = v.as_f64().filter(|x| (0.0..=1.0).contains(x)).ok_or_else(|| format!("brings: {}: need a rate between 0 and 1", name))?;
            by[sp.0 as usize] = Some(r);
        }
        Ok(Rates { by })
    }
    /// The species' rate; 0.5 when the file lacks it.
    pub fn rate(&self, sp: SpeciesId) -> f64 {
        self.by.get(sp.0 as usize).copied().flatten().unwrap_or(0.5)
    }
}

/// A brings file's rates, read once per path.
pub fn rates_file(path: &str) -> Result<Arc<Rates>, String> {
    static C: OnceLock<Mutex<Vec<(String, Arc<Rates>)>>> = OnceLock::new();
    let c = C.get_or_init(|| Mutex::new(Vec::new()));
    let mut c = c.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, r)) = c.iter().find(|(k, _)| k == path) {
        return Ok(r.clone());
    }
    let text = crate::teams::read_file(path)?;
    let r = Arc::new(Rates::from_json(&text).map_err(|e| format!("{}: {}", path, e))?);
    c.push((path.to_string(), r.clone()));
    Ok(r)
}

/// One possible completion of their three.
#[derive(Clone, Debug, PartialEq)]
pub struct Completion {
    /// preview indices in the State's team order: those entered (lead first), then the chosen unseen ones
    /// ascending
    pub slots: Vec<u8>,
    /// how many of `slots` have entered
    pub entered: usize,
    pub weight: f64,
}

impl Completion {
    /// The three as a set: one bit per preview index.
    pub fn mask(&self) -> u64 {
        self.slots.iter().fold(0, |m, &s| m | 1 << s)
    }
    /// The three preview indices ascending, as digits.
    pub fn digits(&self) -> String {
        let mut s = self.slots.clone();
        s.sort();
        s.iter().map(|d| char::from(b'0' + d)).collect()
    }
}

/// The opponent's Pokemon that have entered: the lead first, then the others shown in preview order.
pub fn entered(b: &Battle) -> Vec<u8> {
    let opp = &b.sides[1];
    let mut v: Vec<u8> = Vec::with_capacity(3);
    if let Some(l) = (0..6u8).find(|&i| opp.team[i as usize].was_lead) {
        v.push(l);
    }
    for i in 0..6u8 {
        if opp.team[i as usize].seen && !v.contains(&i) {
            v.push(i);
        }
    }
    v.truncate(3);
    v
}

/// Every possible completion of their three, with its weight (`rates`: None, all equal). With fewer unseen
/// preview members than places left, the one completion holds them all.
pub fn completions(b: &Battle, rates: Option<&Rates>) -> Vec<Completion> {
    let opp = &b.sides[1];
    let e = entered(b);
    let unseen: Vec<u8> = (0..6u8).filter(|&i| !e.contains(&i) && !opp.team[i as usize].seen && (opp.team[i as usize].preview.is_some() || opp.team[i as usize].species.is_some())).collect();
    let k = 3usize.saturating_sub(e.len());
    let mut picks: Vec<Vec<u8>> = Vec::new();
    if unseen.len() <= k {
        picks.push(unseen.clone());
    } else {
        // the k-subsets of the unseen in lexicographic order
        let mut idx: Vec<usize> = (0..k).collect();
        loop {
            picks.push(idx.iter().map(|&i| unseen[i]).collect());
            let Some(p) = (0..k).rev().find(|&p| idx[p] < unseen.len() - k + p) else { break };
            idx[p] += 1;
            for q in p + 1..k {
                idx[q] = idx[q - 1] + 1;
            }
        }
    }
    let mut out: Vec<Completion> = picks
        .into_iter()
        .map(|chosen| {
            let w = match rates {
                Some(r) => unseen
                    .iter()
                    .map(|&i| {
                        let m = &opp.team[i as usize];
                        let x = m.species.or(m.preview).map_or(0.5, |sp| r.rate(sp));
                        if chosen.contains(&i) {
                            x
                        } else {
                            1.0 - x
                        }
                    })
                    .product(),
                None => 1.0,
            };
            let mut slots = e.clone();
            slots.extend(chosen);
            Completion { slots, entered: e.len(), weight: w }
        })
        .collect();
    let total: f64 = out.iter().map(|c| c.weight).sum();
    let n = out.len() as f64;
    for c in out.iter_mut() {
        // rates of 0 or 1 everywhere can leave nothing: all equal then
        c.weight = if total > 0.0 { c.weight / total } else { 1.0 / n };
    }
    out
}

/// Worlds per completion: one each, then `total` less that shared by weight by largest remainder (ties to
/// the lower index) among those `open` (with a build to draw); with none open, one each.
pub fn allocate(weights: &[f64], open: &[bool], total: usize) -> Vec<usize> {
    let mut n = vec![1usize; weights.len()];
    let extra = total.saturating_sub(weights.len());
    let w_open: f64 = weights.iter().zip(open).filter(|(_, o)| **o).map(|(w, _)| *w).sum();
    if extra == 0 || w_open <= 0.0 {
        return n;
    }
    let quota: Vec<f64> = weights.iter().zip(open).map(|(w, o)| if *o { extra as f64 * w / w_open } else { 0.0 }).collect();
    let mut given = 0;
    for (i, q) in quota.iter().enumerate() {
        let f = q.floor() as usize;
        n[i] += f;
        given += f;
    }
    let mut rest: Vec<usize> = (0..weights.len()).filter(|&i| open[i]).collect();
    rest.sort_by(|&a, &b| (quota[b] - quota[b].floor()).partial_cmp(&(quota[a] - quota[a].floor())).unwrap().then(a.cmp(&b)));
    for &i in rest.iter().take(extra.saturating_sub(given)) {
        n[i] += 1;
    }
    n
}

/// One opposing Pokemon of a world.
#[derive(Clone, Debug)]
pub struct Member {
    /// preview index
    pub slot: u8,
    /// it has entered
    pub shown: bool,
    pub guess: OppGuess,
    /// the build was not drawn: the caller gave it, or no build of the table passes (the fixed rule)
    pub given: bool,
    /// candidates with a better key that are excluded now
    pub passed_over: u32,
    /// those by kind, in `EXCLUSIONS` order
    pub reasons: [u32; 5],
}

/// One guess of the opponent's three.
#[derive(Clone, Debug)]
pub struct World {
    /// index into the completions
    pub completion: usize,
    /// the three preview indices ascending, as digits
    pub three: String,
    pub draw: u32,
    pub weight: f64,
    /// in the State's team order
    pub members: Vec<Member>,
}

impl World {
    /// Candidates passed over in all three.
    pub fn redraws(&self) -> u32 {
        self.members.iter().map(|m| m.passed_over).sum()
    }
    /// `c013-d0-r2`: the three, draw number and redraw count.
    pub fn id(&self) -> String {
        format!("c{}-d{}-r{}", self.three, self.draw, self.redraws())
    }
    pub fn guesses(&self) -> Vec<OppGuess> {
        self.members.iter().map(|m| m.guess.clone()).collect()
    }
}

/// A build's content, for its fixed number: species, item, ability, nature, points and the moves in any
/// order.
fn content_hash(s: &MonSpec) -> u64 {
    let mut mv: Vec<u16> = s.moves[..(s.nmoves as usize).min(4)].iter().map(|m| m.0).collect();
    mv.sort();
    let mut h = mix(s.species.0 as u64, ((s.item.0 as u64) << 16) | s.ability.0 as u64);
    h = mix(h, s.nature as u64);
    for (i, e) in s.evs.iter().enumerate() {
        h = mix(h, ((i as u64) << 8) | *e as u64);
    }
    for m in mv {
        h = mix(h, 0x1_0000 | m as u64);
    }
    h
}

/// The race key of a candidate (smaller wins): -ln(u) / count, u in (0, 1) from the hash.
fn race_key(h: u64, count: u32) -> f64 {
    let u = ((h >> 11) as f64 + 0.5) / (1u64 << 53) as f64;
    -u.ln() / count.max(1) as f64
}

/// The worlds of Battle `b` (see the header). `base`: the fixed guess of a preview index (its revealed
/// moves and placeholders); `given`: the caller gives its build (`players::view::opp_build`).
pub fn worlds(b: &Battle, table: &BuildTable, n: usize, rates: Option<&Rates>, key: u64, base: &dyn Fn(u8) -> OppGuess, given: &dyn Fn(u8) -> bool) -> Vec<World> {
    let opp = &b.sides[1];
    let free = items_may_move(b);
    let comps = completions(b, rates);
    // candidates per preview index, best key first is drawn per world; none: the fixed rule
    let cands: Vec<&[Cand]> = (0..6u8)
        .map(|i| {
            let m = &opp.team[i as usize];
            match m.species.or(m.preview) {
                Some(sp) if !given(i) => table.get(sp),
                _ => &[],
            }
        })
        .collect();
    let drawable = |i: u8| cands[i as usize].iter().any(|c| excluded(&opp.team[i as usize], &c.spec, free).is_none());
    let open: Vec<bool> = comps.iter().map(|c| c.slots.iter().any(|&i| drawable(i))).collect();
    let weights: Vec<f64> = comps.iter().map(|c| c.weight).collect();
    let per = allocate(&weights, &open, n.max(comps.len()));
    // items the other opposing Pokemon are known to hold
    let known = |slot: u8| -> Vec<ItemId> {
        (0..6u8)
            .filter(|&j| j != slot)
            .filter_map(|j| match opp.team[j as usize].item {
                ItemState::Held(i) | ItemState::Gone(Some(i)) if !i.is_none() => Some(i),
                _ => None,
            })
            .collect()
    };
    let mut out = Vec::with_capacity(per.iter().sum());
    for (ci, comp) in comps.iter().enumerate() {
        let mask = comp.mask();
        let mut by_index = comp.slots.clone();
        by_index.sort();
        for j in 0..per[ci] {
            let mut drawn: Vec<ItemId> = Vec::new();
            let mut members: Vec<Member> = Vec::with_capacity(3);
            for &slot in &by_index {
                let m = &opp.team[slot as usize];
                let shown = comp.slots.iter().position(|&s| s == slot).map_or(false, |p| p < comp.entered);
                let mut mem = Member { slot, shown, guess: base(slot), given: true, passed_over: 0, reasons: [0; 5] };
                let cs = cands[slot as usize];
                if !cs.is_empty() {
                    let mut order: Vec<(f64, usize)> = cs.iter().enumerate().map(|(k, c)| (race_key(mix(mix(mix(key, mask), j as u64), mix(slot as u64, content_hash(&c.spec))), c.count), k)).collect();
                    order.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap().then(a.1.cmp(&b.1)));
                    let taken = known(slot);
                    let why = |c: &Cand, clause: bool| -> Option<Exclusion> {
                        excluded(m, &c.spec, free).or_else(|| (clause && !c.spec.item.is_none() && (taken.contains(&c.spec.item) || drawn.contains(&c.spec.item))).then_some(Exclusion::ItemClause))
                    };
                    let pick = order.iter().position(|&(_, k)| why(&cs[k], true).is_none()).map(|p| (p, true)).or_else(|| order.iter().position(|&(_, k)| why(&cs[k], false).is_none()).map(|p| (p, false)));
                    let (upto, clause) = pick.unwrap_or((order.len(), false));
                    for &(_, k) in &order[..upto] {
                        if let Some(e) = why(&cs[k], clause) {
                            mem.reasons[EXCLUSIONS.iter().position(|x| x.0 == e).unwrap()] += 1;
                        }
                    }
                    mem.passed_over = upto as u32;
                    if let Some((p, _)) = pick {
                        let s = cs[order[p].1].spec;
                        if !s.item.is_none() {
                            drawn.push(s.item);
                        }
                        mem.given = false;
                        mem.guess = OppGuess { slot, moves: s.moves[..s.nmoves as usize].to_vec(), item: Some(s.item), ability: Some(s.ability), nature: Some(s.nature), points: Some(s.evs), gender: None };
                    }
                }
                members.push(mem);
            }
            // the State's team order
            members.sort_by_key(|x| comp.slots.iter().position(|&s| s == x.slot));
            out.push(World { completion: ci, three: comp.digits(), draw: j as u32, weight: comp.weight / per[ci] as f64, members });
        }
    }
    out
}
