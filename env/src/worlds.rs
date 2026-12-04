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
//!   in ascending preview index; ignored when it leaves nothing). When no build of the table agrees with the
//!   reveals and `Checks::movefix` is on, the candidates are those that agree by function with the revealed
//!   moves put in (`complete::match_moves`, keyed by the table build's content; `Member::movefix`, the id
//!   gains `-m`), the table's builds counted as passed over first. A Pokemon with no candidate left gets the
//!   fill's complete build (`complete::fill_build`, Item Clause in the same order); a build short of
//!   something is topped up by it (`Member::topped`). A reveal that excludes the build moves the
//!   world to the next best passing build and changes nothing else in it (unless Item Clause then frees or
//!   takes an item another member's draw depends on).
//! - A world's id: completion (its three preview indices, ascending), draw number and redraw count (the
//!   candidates with a better key excluded now, over its three), as `c013-d0-r2`.
//! - Evidence (`Checks`): the facts the Battle recorded about a Pokemon without a reveal
//!   (`battle::facts`) exclude builds too, each kind only when its check is on. When no candidate that
//!   passes the reveals passes every fact, facts are dropped one at a time in fact-bit order (`choice_lock`,
//!   then the entry announcements in `battle::facts::ENTRY` order) until one passes; `Member::dropped` names
//!   them.
//! - Speed (`Checks::speed`, `battle::speed`, `speedfix`): a build whose speed interval contradicts a turn's
//!   order is excluded. When every candidate passing the other checks fails it: with `speedfix`, each world
//!   takes the first candidate in its own order that passes the other checks (and Item Clause, then without)
//!   and can be repaired, with the nearest nature and Speed points that fit every speed fact
//!   (`Member::repaired`; the id gains `-s`); else, or when none can be repaired, the speed facts are
//!   dropped (`Member::speed_dropped`).
//!
//! To add a check: record its fact in `battle::facts` (a bit, the events that set it, where it stays
//! silent), give it an `Exclusion` kind and a `Checks` switch here, test it in `fact_excludes`, and add its
//! option in `lookahead::Config::check` (`battle::facts` header: the five steps); tests go in
//! `battle/tests/facts.rs` and `env/tests/evidence.rs`, the gate is `bench`'s `evidence_gate`.

use crate::complete::{fill_build, match_moves, problems, revealed_moves, BuildKind, Ctx};
use crate::from_battle::{items_may_move, mega_form_ability, OppGuess};
use crate::sets::{BuildTable, Cand};
use crate::speedfix::{repair, repaired, speed_excluded, Repair};
use battle::speed::SpeedFact;
use crate::teams::mix;
use battle::facts::{Shows, ENTRY, ENTRY_MASK, F_CHOICE_LOCK, N_FACTS};
use battle::facts_items::{F_LEFTOVERS, F_LIFE_ORB, F_LIFE_ORB_SF, F_ROCKY_HELMET};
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
    /// two different moves chosen in one stay, and the build holds a Choice item (without Klutz) or has
    /// Gorilla Tactics
    ChoiceLock,
    /// it entered without the row the build's ability or item writes on entry
    Entry,
    /// below full HP at the end of a turn without a Leftovers row, and the build holds Leftovers
    Leftovers,
    /// its damaging move hit without a Life Orb row, and the build holds Life Orb
    LifeOrb,
    /// our contact move hit it without a Rocky Helmet row, and the build holds Rocky Helmet
    RockyHelmet,
    /// a turn's order: it moved first while surely slower, or second while surely faster (`battle::speed`)
    Speed,
    /// another of theirs holds the item, or a build drawn before in the world does (evidence kinds go
    /// before this one)
    ItemClause,
}

/// The kinds of `Exclusion` in order, by the names the search notes use.
pub const EXCLUSIONS: [(Exclusion, &str); N_EXCLUSIONS] = [
    (Exclusion::Move, "move"),
    (Exclusion::Item, "item"),
    (Exclusion::MegaStone, "mega_stone"),
    (Exclusion::Ability, "ability"),
    (Exclusion::ChoiceLock, "choice_lock"),
    (Exclusion::Entry, "entry"),
    (Exclusion::Leftovers, "leftovers"),
    (Exclusion::LifeOrb, "life_orb"),
    (Exclusion::RockyHelmet, "rocky_helmet"),
    (Exclusion::Speed, "speed"),
    (Exclusion::ItemClause, "item_clause"),
];

/// The number of `Exclusion` kinds.
pub const N_EXCLUSIONS: usize = 11;

/// The evidence checks in use (`lookahead` options `checks`, `choice_lock`, `entry`, `leftovers`,
/// `life_orb`, `rocky_helmet`, `speed`, `speedfix`). `Default` is the kinds that deleted the true build
/// zero times in the gate (bench `evidence_gate`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Checks {
    pub choice_lock: bool,
    pub entry: bool,
    pub leftovers: bool,
    pub life_orb: bool,
    pub rocky_helmet: bool,
    /// turn order against speed
    pub speed: bool,
    /// the speed repair (`speedfix`), with `speed`
    pub speedfix: bool,
    /// no build agrees with the revealed moves: the builds that agree by function (`complete::match_moves`,
    /// option `movefix`); not an evidence check: `NONE` and `ALL` both keep it on, `checks=0` leaves it
    pub movefix: bool,
}

impl Checks {
    pub const NONE: Checks = Checks { choice_lock: false, entry: false, leftovers: false, life_orb: false, rocky_helmet: false, speed: false, speedfix: false, movefix: true };
    pub const ALL: Checks = Checks { choice_lock: true, entry: true, leftovers: true, life_orb: true, rocky_helmet: true, speed: true, speedfix: true, movefix: true };
    /// The fact bits these checks read.
    pub fn mask(self) -> u32 {
        (if self.choice_lock { F_CHOICE_LOCK } else { 0 })
            | (if self.entry { ENTRY_MASK } else { 0 })
            | (if self.leftovers { F_LEFTOVERS } else { 0 })
            | (if self.life_orb { F_LIFE_ORB | F_LIFE_ORB_SF } else { 0 })
            | (if self.rocky_helmet { F_ROCKY_HELMET } else { 0 })
    }
}

impl Default for Checks {
    fn default() -> Self {
        Checks::ALL
    }
}

/// Whether fact bit `bit` excludes build `c` by the engine's rules (a build whose ability or item explains
/// the observation passes): the Choice fact a Choice item without Klutz, or Gorilla Tactics; an entry fact
/// the build's ability when its species has it outside a Mega form, or the build's item without Klutz
/// (unless items may have changed hands, `free`).
pub fn fact_excludes(bit: usize, c: &MonSpec, free: bool) -> bool {
    let klutz = c.ability == abilities::KLUTZ;
    if bit == 0 {
        return (c.item.data().is_choice && !klutz) || c.ability == abilities::GORILLATACTICS;
    }
    if let Some(x) = item_fact_excludes(1 << bit, c, free) {
        return x;
    }
    match ENTRY.get(bit - 1).map(|x| x.shows) {
        Some(Shows::Ability(a)) => c.ability == a && c.species.data().abilities.contains(&a),
        Some(Shows::Item(i)) => !free && c.item == i && !klutz,
        None => false,
    }
}

/// The item-effect facts (`battle::facts_items`), None for another bit: the build holds the item, without
/// Klutz (Magic Room, Embargo-like effects and ability changes are left out when recording), unless items
/// may have changed hands (`free`); Life Orb also passes with Magic Guard, and after a move with secondary
/// effects with Sheer Force (engine `moves.rs` `suppressing_secondaries`).
fn item_fact_excludes(fact: u32, c: &MonSpec, free: bool) -> Option<bool> {
    let held = |i: ItemId| !free && c.item == i && c.ability != abilities::KLUTZ;
    Some(match fact {
        F_LEFTOVERS => held(items::LEFTOVERS),
        F_LIFE_ORB => held(items::LIFEORB) && c.ability != abilities::MAGICGUARD,
        F_LIFE_ORB_SF => held(items::LIFEORB) && c.ability != abilities::MAGICGUARD && c.ability != abilities::SHEERFORCE,
        F_ROCKY_HELMET => held(items::ROCKYHELMET),
        _ => return None,
    })
}

/// The first evidence fact in `facts` that build `c` cannot explain, as its kind.
pub fn evidence(facts: u32, c: &MonSpec, free: bool) -> Option<Exclusion> {
    let mut f = facts;
    while f != 0 {
        let bit = f.trailing_zeros() as usize;
        f &= f - 1;
        if fact_excludes(bit, c, free) {
            return Some(match 1u32 << bit {
                F_CHOICE_LOCK => Exclusion::ChoiceLock,
                F_LEFTOVERS => Exclusion::Leftovers,
                F_LIFE_ORB | F_LIFE_ORB_SF => Exclusion::LifeOrb,
                F_ROCKY_HELMET => Exclusion::RockyHelmet,
                _ => Exclusion::Entry,
            });
        }
    }
    None
}

/// The facts of `facts` used for a Pokemon whose candidates are `cands`: all of them, unless no candidate
/// that passes the reveals passes them all; then facts are dropped in bit order until one does. Returns
/// (used, dropped).
pub fn usable_facts(m: &MonState, facts: u32, cands: &[Cand], free: bool) -> (u32, u32) {
    if facts == 0 {
        return (0, 0);
    }
    let open: Vec<&MonSpec> = cands.iter().map(|c| &c.spec).filter(|c| excluded(m, 0, c, free).is_none()).collect();
    if open.is_empty() || open.iter().any(|c| evidence(facts, c, free).is_none()) {
        return (facts, 0);
    }
    let (mut used, mut dropped) = (facts, 0);
    for bit in 0..N_FACTS {
        if used & (1 << bit) == 0 {
            continue;
        }
        used &= !(1 << bit);
        dropped |= 1 << bit;
        if open.iter().any(|c| evidence(used, c, free).is_none()) {
            break;
        }
    }
    (used, dropped)
}

/// The first reveal of opposing Pokemon `m` that build `c` contradicts, then the first evidence fact of
/// `facts` (`battle::facts` bits, those in use) it cannot explain, or None when it passes: every move it
/// used, its Mega Stone when it Mega Evolved, the item shown or lost (unless items may have changed hands,
/// `free`), the ability shown (not a Mega form's own). Every check of a build is made here.
pub fn excluded(m: &MonState, facts: u32, c: &MonSpec, free: bool) -> Option<Exclusion> {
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
    evidence(facts, c, free)
}

/// `excluded`, then the speed facts `sp` (`battle::speed`, those in use): `Exclusion::Speed` when the build's
/// speed contradicts a turn's order.
pub fn excluded_with(m: &MonState, facts: u32, sp: &[SpeedFact], c: &MonSpec, free: bool) -> Option<Exclusion> {
    excluded(m, facts, c, free).or_else(|| speed_excluded(sp, c, free).map(|_| Exclusion::Speed))
}

/// How the speed facts of one opposing Pokemon are used in its draws.
#[derive(Clone, Debug, Default)]
pub struct SpeedUse {
    /// tested per candidate
    pub facts: Vec<SpeedFact>,
    /// no candidate passing the other checks passes them: per candidate index, its repair (`speedfix`)
    pub repairs: Option<Vec<Option<Repair>>>,
    /// facts dropped: no candidate passing the other checks passes or can be repaired
    pub dropped: u8,
}

/// The speed facts of preview index `i` and their use for candidates `cands` (`facts`: the evidence bits in
/// use): tested when one candidate passing the other checks passes them; else repaired (`speedfix`) when one
/// such candidate can be; else dropped.
pub fn speed_use(b: &Battle, i: usize, cands: &[Cand], facts: u32, checks: Checks, free: bool) -> SpeedUse {
    let sp: Vec<SpeedFact> = if checks.speed && !free { b.speed.of(i).copied().collect() } else { Vec::new() };
    let m = &b.sides[1].team[i];
    let open = |c: &Cand| excluded(m, facts, &c.spec, free).is_none();
    if sp.is_empty() || !cands.iter().any(open) || cands.iter().any(|c| open(c) && speed_excluded(&sp, &c.spec, free).is_none()) {
        return SpeedUse { facts: sp, ..SpeedUse::default() };
    }
    if checks.speedfix {
        let repairs: Vec<Option<Repair>> = cands.iter().map(|c| if open(c) { repair(&c.spec, &sp) } else { None }).collect();
        if repairs.iter().any(|r| r.is_some()) {
            return SpeedUse { facts: sp, repairs: Some(repairs), dropped: 0 };
        }
    }
    SpeedUse { facts: Vec::new(), repairs: None, dropped: sp.len() as u8 }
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
    /// the build was not drawn: the caller gave it, or no build of the table passes (the fill made it)
    pub given: bool,
    /// candidates with a better key that are excluded now
    pub passed_over: u32,
    /// those by kind, in `EXCLUSIONS` order
    pub reasons: [u32; N_EXCLUSIONS],
    /// evidence facts dropped because no candidate passing the reveals passed them all (fact bits)
    pub dropped: u32,
    /// the build drawn had its nature and Speed points repaired to fit the turn order (`speedfix`)
    pub repaired: Option<Repair>,
    /// speed facts dropped (none passes or can be repaired)
    pub speed_dropped: u8,
    /// how the build was made (`complete::BuildKind`: given, exact, matched by function, generated)
    pub build: BuildKind,
    /// matched by function (`movefix`): the build's moves replaced by the revealed ones, (out, in)
    pub movefix: Vec<(MoveId, MoveId)>,
    /// a build short of something (moves, item, nature or points) completed by the fill (`complete`)
    pub topped: bool,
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
    /// `c013-d0-r2`: the three, draw number and redraw count; `-s` and four hex digits of the repairs when
    /// a build was repaired (`speedfix`); `-m` and four hex digits of the moves swapped when a build was
    /// matched by function (`movefix`).
    pub fn id(&self) -> String {
        let mut id = format!("c{}-d{}-r{}", self.three, self.draw, self.redraws());
        let fixes: Vec<&Member> = self.members.iter().filter(|m| m.repaired.is_some()).collect();
        if !fixes.is_empty() {
            let h = fixes.iter().fold(0u64, |h, m| {
                let r = m.repaired.unwrap();
                r.points.iter().fold(mix(mix(h, m.slot as u64), r.nature as u64), |h, &p| mix(h, p as u64))
            });
            id.push_str(&format!("-s{:04x}", h & 0xffff));
        }
        let swaps: Vec<&Member> = self.members.iter().filter(|m| !m.movefix.is_empty()).collect();
        if !swaps.is_empty() {
            let h = swaps.iter().fold(0u64, |h, m| m.movefix.iter().fold(mix(h, m.slot as u64), |h, &(a, b)| mix(h, ((a.0 as u64) << 16) | b.0 as u64)));
            id.push_str(&format!("-m{:04x}", h & 0xffff));
        }
        id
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

/// The items the opposing Pokemon other than preview index `slot` are known to hold (Item Clause).
pub fn known_items(b: &Battle, slot: u8) -> Vec<ItemId> {
    (0..6u8)
        .filter(|&j| j != slot)
        .filter_map(|j| match b.sides[1].team[j as usize].item {
            ItemState::Held(i) | ItemState::Gone(Some(i)) if !i.is_none() => Some(i),
            _ => None,
        })
        .collect()
}

/// One preview index's candidates: the table's (`exact`), or, when none agrees with the reveals and
/// `movefix` is on, those that agree by function with the revealed moves put in (`matched`); per candidate
/// the hash its race key uses (the table build's content, so a build keeps its key once matched) and its
/// swaps; for matched candidates the table's builds passed over first, by kind.
struct SlotCands<'a> {
    cands: std::borrow::Cow<'a, [Cand]>,
    hashes: Vec<u64>,
    swaps: Vec<Vec<(MoveId, MoveId)>>,
    matched: bool,
    pre_passed: u32,
    pre_reasons: [u32; N_EXCLUSIONS],
}

impl<'a> SlotCands<'a> {
    fn new(m: &MonState, all: &'a [Cand], free: bool, movefix: bool) -> SlotCands<'a> {
        let exact = SlotCands { cands: std::borrow::Cow::Borrowed(all), hashes: all.iter().map(|c| content_hash(&c.spec)).collect(), swaps: vec![Vec::new(); all.len()], matched: false, pre_passed: 0, pre_reasons: [0; N_EXCLUSIONS] };
        if all.is_empty() || !movefix || all.iter().any(|c| excluded(m, 0, &c.spec, free).is_none()) {
            return exact;
        }
        let rev = revealed_moves(m);
        let (mut cands, mut hashes, mut swaps) = (Vec::new(), Vec::new(), Vec::new());
        let mut pre_reasons = [0u32; N_EXCLUSIONS];
        for c in all {
            if let Some(e) = excluded(m, 0, &c.spec, free) {
                pre_reasons[EXCLUSIONS.iter().position(|x| x.0 == e).unwrap()] += 1;
            }
            if let Some((s, sw)) = match_moves(&rev, &c.spec) {
                if excluded(m, 0, &s, free).is_none() {
                    cands.push(Cand { spec: s, count: c.count });
                    hashes.push(content_hash(&c.spec));
                    swaps.push(sw);
                }
            }
        }
        if cands.is_empty() {
            return exact;
        }
        SlotCands { cands: std::borrow::Cow::Owned(cands), hashes, swaps, matched: true, pre_passed: all.len() as u32, pre_reasons }
    }
}

/// The worlds of Battle `b` (see the header). `fill`: the `fill` option (placeholders) for builds the fill
/// makes (`complete::fill_build`); `given`: the caller gives its build (`players::view::opp_build`), kept
/// as `lookahead::base_guess` has it (completed when short of something); `checks`: the evidence used and
/// `movefix`. Every member's build is complete (`complete::problems`; asserted in debug builds).
#[allow(clippy::too_many_arguments)]
pub fn worlds(b: &Battle, table: &BuildTable, n: usize, rates: Option<&Rates>, key: u64, fill: u8, given: &dyn Fn(u8) -> bool, checks: Checks) -> Vec<World> {
    let opp = &b.sides[1];
    let free = items_may_move(b);
    let comps = completions(b, rates);
    let prior = table.prior();
    // candidates per preview index, best key first is drawn per world; none: the fill
    let slots: Vec<SlotCands> = (0..6u8)
        .map(|i| {
            let m = &opp.team[i as usize];
            let all: &[Cand] = match m.species.or(m.preview) {
                Some(sp) if !given(i) => table.get(sp),
                _ => &[],
            };
            SlotCands::new(m, all, free, checks.movefix)
        })
        .collect();
    let cands: Vec<&[Cand]> = slots.iter().map(|s| &s.cands[..]).collect();
    // the facts used per preview index, and those dropped
    let facts: Vec<(u32, u32)> = (0..6usize).map(|i| usable_facts(&opp.team[i], b.facts.mons[i] & checks.mask(), cands[i], free)).collect();
    let speed: Vec<SpeedUse> = (0..6usize).map(|i| speed_use(b, i, cands[i], facts[i].0, checks, free)).collect();
    let drawable = |i: u8| {
        let (u, cs) = (&speed[i as usize], cands[i as usize]);
        match &u.repairs {
            Some(r) => r.iter().any(|x| x.is_some()),
            None => cs.iter().any(|c| excluded_with(&opp.team[i as usize], facts[i as usize].0, &u.facts, &c.spec, free).is_none()),
        }
    };
    let open: Vec<bool> = comps.iter().map(|c| c.slots.iter().any(|&i| drawable(i))).collect();
    let weights: Vec<f64> = comps.iter().map(|c| c.weight).collect();
    let per = allocate(&weights, &open, n.max(comps.len()));
    // the speed facts the fill reads (all of them: it repairs or drops them itself)
    let speed_facts: Vec<Vec<SpeedFact>> = (0..6usize).map(|i| if checks.speed && !free { b.speed.of(i).copied().collect() } else { Vec::new() }).collect();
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
                let (used, dropped) = facts[slot as usize];
                let su = &speed[slot as usize];
                let sc = &slots[slot as usize];
                let taken = known_items(b, slot);
                let cx = Ctx { prior, fill, facts: used, speed: &speed_facts[slot as usize], speedfix: checks.speedfix, free };
                let is_given = given(slot);
                let mut mem = Member { slot, shown, guess: crate::lookahead::base_guess(b, slot, fill), given: true, passed_over: 0, reasons: [0; N_EXCLUSIONS], dropped, repaired: None, speed_dropped: su.dropped, build: if is_given { BuildKind::Given } else { BuildKind::Generated }, movefix: Vec::new(), topped: false };
                let cs = cands[slot as usize];
                let mut picked = false;
                if !cs.is_empty() {
                    let mut order: Vec<(f64, usize)> = cs.iter().enumerate().map(|(k, c)| (race_key(mix(mix(mix(key, mask), j as u64), mix(slot as u64, sc.hashes[k])), c.count), k)).collect();
                    order.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap().then(a.1.cmp(&b.1)));
                    // repairing: a candidate passing the other checks counts when it can be repaired
                    let speed_why = |k: usize| -> Option<Exclusion> {
                        match &su.repairs {
                            Some(r) => r[k].is_none().then_some(Exclusion::Speed),
                            None => speed_excluded(&su.facts, &cs[k].spec, free).map(|_| Exclusion::Speed),
                        }
                    };
                    let why_k = |k: usize, clause: bool| -> Option<Exclusion> {
                        let c = &cs[k];
                        excluded(m, used, &c.spec, free).or_else(|| speed_why(k)).or_else(|| (clause && !c.spec.item.is_none() && (taken.contains(&c.spec.item) || drawn.contains(&c.spec.item))).then_some(Exclusion::ItemClause))
                    };
                    let pick = order.iter().position(|&(_, k)| why_k(k, true).is_none()).map(|p| (p, true)).or_else(|| order.iter().position(|&(_, k)| why_k(k, false).is_none()).map(|p| (p, false)));
                    let (upto, clause) = pick.unwrap_or((order.len(), false));
                    mem.reasons = sc.pre_reasons;
                    for &(_, k) in &order[..upto] {
                        if let Some(e) = why_k(k, clause) {
                            mem.reasons[EXCLUSIONS.iter().position(|x| x.0 == e).unwrap()] += 1;
                        }
                    }
                    mem.passed_over = sc.pre_passed + upto as u32;
                    if let Some((p, _)) = pick {
                        let k = order[p].1;
                        let fix = su.repairs.as_ref().and_then(|r| r[k]);
                        let s = match &fix {
                            Some(r) => repaired(&cs[k].spec, r),
                            None => cs[k].spec,
                        };
                        mem.repaired = fix;
                        mem.given = false;
                        mem.build = if sc.matched { BuildKind::Matched } else { BuildKind::Exact };
                        mem.movefix = sc.swaps[k].clone();
                        mem.guess = OppGuess { slot, moves: s.moves[..s.nmoves as usize].to_vec(), item: Some(s.item), ability: Some(s.ability), nature: Some(s.nature), points: Some(s.evs), gender: None };
                        picked = true;
                    }
                }
                let mut clause_taken = taken.clone();
                clause_taken.extend(drawn.iter().copied());
                if !picked && !is_given {
                    // no build of the table: the fill makes one from what it revealed
                    let f = fill_build(m, &OppGuess { slot, ..OppGuess::default() }, &clause_taken, &cx);
                    mem.guess = f.guess;
                    mem.repaired = f.repaired;
                    mem.speed_dropped = mem.speed_dropped.max(f.speed_dropped);
                } else if !problems(m, &mem.guess, free).is_empty() {
                    // a drawn or given build short of something: completed, all it holds kept
                    let f = fill_build(m, &mem.guess, &clause_taken, &cx);
                    mem.guess = f.guess;
                    mem.topped = true;
                }
                debug_assert!(problems(m, &mem.guess, free).is_empty(), "an incomplete build in a world: {:?} {:?}", mem.guess, problems(m, &mem.guess, free));
                if let Some(it) = mem.guess.item.filter(|i| !i.is_none()) {
                    drawn.push(it);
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
