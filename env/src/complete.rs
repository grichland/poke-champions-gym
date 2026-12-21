//! Complete opposing builds in `lookahead`'s worlds: every opposing Pokemon has a complete build in
//! every world, at every point of the game: four moves (fewer only when its species has fewer legal
//! moves to learn: Ditto), an item, an ability, a nature and stat points within the ruleset's
//! limits (at most 32 per stat, 66 in all), and nothing in it contradicts what the battle revealed.
//!
//! A world member's build comes one of four ways (`BuildKind`, in `notes.search` as `build`):
//! - `given`: the caller supplied it (`oracle=1`, `sets=pool`: `players::view::opp_build`);
//! - `exact`: a build of the table that agrees with every reveal (`worlds::excluded`);
//! - `matched` (`movefix`, default on): no build of the table agrees with the revealed moves, so
//!   the builds that agree by function are used (`match_moves`): a damaging move stands for any
//!   damaging move of its type (Heat Wave for Flamethrower), a non-damaging move for any
//!   non-damaging move (Encore for Roost); each revealed move takes the place of its own distinct
//!   build move of that function (a revealed move the build holds keeps its own slot), the rest of
//!   the build kept (item, ability, nature, points, its other moves). Such a build must still agree
//!   with the revealed item, ability and Mega Stone, and then passes the evidence, speed and Item
//!   Clause steps as a table build does;
//! - `generated`: neither (a species the table lacks, or none of its builds agrees even by
//!   function): the fill builds one (`fill_build`, below).
//!
//! A build that is still short of something (a builds file's set with three moves or no item, a
//! caller's build) is topped up by the same fill, keeping all it has (`Member::topped`).
//!
//! The fill (`fill_build`), deterministic: moves: those it holds or revealed, then, while short of
//! four, the first fitting move of: the table's moves of the species by count, the species'
//! placeholders (`lookahead::placeholder_moves`: a STAB move per type, the coverage move with
//! `fill` 2), the table's moves of every species by count, every legal move it can learn (strongest
//! first). Fitting: legal for it (learnset and ruleset), and in a first pass also a damaging move
//! of a type none of its damaging moves has and of its attacking category (the moves' majority,
//! else its higher base attack stat), and no setup move that only raises the attacking stat it does
//! not use; a second pass drops those preferences. Its category (`Role`): physical or special by
//! the majority of its damaging moves (a tie by its higher base attack stat), support without one;
//! fixed-damage and counter moves, Body Press and Foul Play do not count (`NOT_ATTACKING`). Item:
//! the Mega Stone when it Mega Evolved, else the item revealed, else the first of the species'
//! items in the table by count, then for an attacker Life Orb, Focus Sash, Sitrus Berry, Leftovers
//! (support: Leftovers, Sitrus Berry, Rocky Helmet, Focus Sash), then every legal item: never a
//! Mega Stone, a Choice item or Assault Vest only with four damaging moves, not an item another of
//! theirs is known to hold or was given before in the world (Item Clause; dropped when nothing else
//! is left), and agreeing with the evidence facts in use (dropped when nothing does). Ability: the
//! one revealed, else the species' in the table by count, then the species' own in order; the first
//! that, with the item, agrees with the facts. Nature and points: the species' most common in the
//! table among spreads of the same category (a spread's category by its points: `spread_role`),
//! else by category and base Speed (70 or more: fast): physical Adamant 2/32/0/0/0/32 (slow:
//! 32/32/0/0/2/0), special Modest 2/0/0/32/0/32 (slow: 32/0/0/32/2/0), support Impish or Bold
//! 32/0/32/0/2/0 when its base Defense is at least its Sp. Def, else Careful or Calm 32/0/2/0/32/0
//! (the minus on its lower base attack stat). Speed facts it contradicts are repaired as `speedfix`
//! does (when on), else dropped.
//!
//! `problems` checks a member's build as the engine will play it (`from_battle::opp_spec`): every
//! world `lookahead` builds is checked, a failure counted (`builds_incomplete`) and, in debug
//! builds, asserted.

use crate::from_battle::{abilities_of, mega_form_ability, opp_spec, OppGuess, POINTS_STAT, POINTS_TOTAL};
use crate::sets::BuildTable;
use crate::speedfix::{repair_with, repaired, speed_excluded, speed_fails, Repair};
use crate::worlds::excluded;
use battle::speed::SpeedFact;
use battle::{ItemState, MonState};
use cg_engine::sim::data::*;
use cg_engine::sim::MonSpec;
use std::sync::OnceLock;

/// How a world member's build was made (see the header).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum BuildKind {
    /// supplied by the caller
    Given,
    /// a build of the table that agrees with every reveal
    #[default]
    Exact,
    /// a table build with its moves matched by function
    Matched,
    /// built by the fill
    Generated,
}

impl BuildKind {
    /// Every kind, in order.
    pub const ALL: [BuildKind; 4] = [BuildKind::Given, BuildKind::Exact, BuildKind::Matched, BuildKind::Generated];
    /// The kind's name in `notes.search`.
    pub fn name(self) -> &'static str {
        match self {
            BuildKind::Given => "given",
            BuildKind::Exact => "exact",
            BuildKind::Matched => "matched",
            BuildKind::Generated => "generated",
        }
    }
}

/// A move's function: a damaging move its type, a non-damaging move None.
pub fn function(mv: MoveId) -> Option<Type> {
    let d = mv.data();
    (d.category != Category::Status).then_some(d.ty)
}

/// The moves opposing Pokemon `m` revealed, once each, in slot order (Struggle left out).
pub fn revealed_moves(m: &MonState) -> Vec<MoveId> {
    let mut v: Vec<MoveId> = Vec::with_capacity(4);
    for &x in m.moves.iter().flatten() {
        if x != moves::STRUGGLE && !x.is_none() && !v.contains(&x) {
            v.push(x);
        }
    }
    v
}

/// Build `c` with the revealed moves put in by function, and the swaps (the build's move, the
/// revealed one in its place), in revealed order; None when a revealed move finds no distinct move
/// of its function. A revealed move the build holds keeps its slot; the others take the first free
/// slot of their function.
pub fn match_moves(revealed: &[MoveId], c: &MonSpec) -> Option<(MonSpec, Vec<(MoveId, MoveId)>)> {
    let n = (c.nmoves as usize).min(4);
    let mut mv = c.moves;
    let mut used = [false; 4];
    let mut left: Vec<MoveId> = Vec::new();
    for &r in revealed {
        match mv[..n].iter().position(|x| *x == r) {
            Some(k) => used[k] = true,
            None => left.push(r),
        }
    }
    let mut swaps = Vec::with_capacity(left.len());
    for r in left {
        let f = function(r);
        let k = (0..n).find(|&k| !used[k] && function(mv[k]) == f)?;
        swaps.push((mv[k], r));
        mv[k] = r;
        used[k] = true;
    }
    Some((MonSpec { moves: mv, ..*c }, swaps))
}

fn rules() -> Option<&'static crate::ruleset::Ruleset> {
    static R: OnceLock<Option<crate::ruleset::Ruleset>> = OnceLock::new();
    R.get_or_init(|| crate::ruleset::Ruleset::load(crate::ruleset::DEFAULT_SINGLES).ok()).as_ref()
}

/// `mv` is a legal move for `sp`: in its learnset and the ruleset's (Reg M-D singles).
pub fn move_legal(sp: SpeciesId, mv: MoveId) -> bool {
    if mv.is_none() || mv == moves::STRUGGLE || !obs::can_learn(sp, mv) {
        return false;
    }
    rules().map_or(true, |r| r.moves.has(mv.0 as usize) && r.learnsets.get(sp.0 as usize).and_then(|l| l.as_ref()).map_or(true, |l| l.has(mv.0 as usize)))
}

/// `it` is an item `sp` may hold: legal in the ruleset, a Mega Stone only its own.
pub fn item_legal(sp: SpeciesId, it: ItemId) -> bool {
    if it.is_none() {
        return false;
    }
    let stones = it.data().mega_stone;
    (stones.is_empty() || stones.iter().any(|(from, _)| *from == sp)) && rules().map_or(true, |r| r.items.has(it.0 as usize))
}

/// The legal moves of each species, damaging first, strongest first, then by id.
fn learnable(sp: SpeciesId) -> &'static [MoveId] {
    static T: OnceLock<Vec<Vec<MoveId>>> = OnceLock::new();
    let t = T.get_or_init(|| {
        (0..SPECIES.len())
            .map(|s| {
                let sp = SpeciesId(s as u16);
                let mut v: Vec<MoveId> = (1..MOVES.len()).map(|i| MoveId(i as u16)).filter(|&m| move_legal(sp, m)).collect();
                v.sort_by_key(|m| (m.data().category == Category::Status, std::cmp::Reverse(m.data().base_power), m.0));
                v
            })
            .collect()
    });
    t.get(sp.0 as usize).map_or(&[], |v| &v[..])
}

/// How many moves a complete build of `sp` holds: four, or fewer when it has fewer legal moves
/// (revealed moves it cannot learn count too).
pub fn moves_wanted(sp: SpeciesId, revealed: &[MoveId]) -> usize {
    let l = learnable(sp);
    (l.len() + revealed.iter().filter(|r| !l.contains(r)).count()).min(4)
}

/// A build's attacking category.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// mostly Attack-based damaging moves
    Physical,
    /// mostly Sp. Atk-based damaging moves
    Special,
    /// no damaging move that counts
    Support,
}

/// Damaging moves whose damage does not come from the user's attacking stat: a fixed amount or a
/// share of HP (Seismic Toss, Night Shade, Super Fang, Ruination, Endeavor, Final Gambit), the
/// damage taken returned (Counter, Mirror Coat, Metal Burst, Comeuppance), or another stat: the
/// user's Defense (Body Press) or the target's Attack (Foul Play), a bulky build's moves.
pub const NOT_ATTACKING: [&str; 12] = ["seismictoss", "nightshade", "superfang", "ruination", "endeavor", "finalgambit", "counter", "mirrorcoat", "metalburst", "comeuppance", "bodypress", "foulplay"];

/// The category of a build of `sp` with `moves`: the majority of its damaging moves, a tie by its
/// higher base attack stat (Attack on a tie), support without one. The moves of `NOT_ATTACKING` do
/// not count: a Seismic Toss, Counter, Body Press or Foul Play set with no other damaging move is
/// support, and gets a bulky spread.
pub fn role(sp: SpeciesId, moves: &[MoveId]) -> Role {
    let (mut p, mut s) = (0, 0);
    for m in moves {
        if NOT_ATTACKING.contains(&m.id()) {
            continue;
        }
        match m.data().category {
            Category::Physical => p += 1,
            Category::Special => s += 1,
            _ => {}
        }
    }
    let b = sp.data().base_stats;
    if p + s == 0 {
        Role::Support
    } else if p > s || (p == s && b[1] >= b[3]) {
        Role::Physical
    } else {
        Role::Special
    }
}

/// The category a spread serves, judged by its points rather than its own build's moves (so a Body
/// Press set's bulky spread cannot stand for an attacker's): more Attack than Special Attack points
/// physical, more Special Attack special; equal (none in either, mostly) by the nature's plus stat
/// (Attack physical, Special Attack special), else support.
pub fn spread_role(nature: u8, points: &[u8; 6]) -> Role {
    let (atk, spa) = (points[1], points[3]);
    if atk != spa {
        return if atk > spa { Role::Physical } else { Role::Special };
    }
    match NATURES.get(nature as usize).and_then(|n| n.plus) {
        Some(Stat::Atk) => Role::Physical,
        Some(Stat::Spa) => Role::Special,
        _ => Role::Support,
    }
}

/// What the fill takes from a table for one species: its moves, items and abilities by count (ties:
/// first seen), its spreads (category, nature, points) by count.
#[derive(Clone, Debug, Default)]
pub struct SpeciesPrior {
    /// the species' moves by count
    pub moves: Vec<MoveId>,
    /// the species' items by count
    pub items: Vec<ItemId>,
    /// the species' abilities by count
    pub abilities: Vec<AbilityId>,
    /// the species' spreads (category, nature, points) by count
    pub spreads: Vec<(Role, u8, [u8; 6])>,
}

/// What the fill takes from a table: per species (`SpeciesPrior`), and every species' moves by
/// count.
#[derive(Clone, Debug, Default)]
pub struct Prior {
    /// per species id
    pub by: Vec<SpeciesPrior>,
    /// every species' moves by count
    pub moves: Vec<MoveId>,
}

fn tally<T: PartialEq + Copy>(v: &mut Vec<(T, u64)>, x: T, n: u64) {
    match v.iter_mut().find(|e| e.0 == x) {
        Some(e) => e.1 += n,
        None => v.push((x, n)),
    }
}

fn ranked<T: Copy>(mut v: Vec<(T, u64)>) -> Vec<T> {
    // stable: ties keep the order first seen
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v.into_iter().map(|x| x.0).collect()
}

impl Prior {
    /// The prior of a build table.
    pub fn of(t: &BuildTable) -> Prior {
        let mut all: Vec<(MoveId, u64)> = Vec::new();
        let by = t
            .by
            .iter()
            .map(|cands| {
                let (mut mv, mut it, mut ab, mut sr) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
                for c in cands {
                    let n = c.count as u64;
                    let moves = &c.spec.moves[..(c.spec.nmoves as usize).min(4)];
                    for &m in moves {
                        tally(&mut mv, m, n);
                        tally(&mut all, m, n);
                    }
                    tally(&mut it, c.spec.item, n);
                    tally(&mut ab, c.spec.ability, n);
                    tally(&mut sr, (spread_role(c.spec.nature, &c.spec.evs), c.spec.nature, c.spec.evs), n);
                }
                SpeciesPrior { moves: ranked(mv), items: ranked(it), abilities: ranked(ab), spreads: ranked(sr) }
            })
            .collect();
        Prior { by, moves: ranked(all) }
    }
    fn species(&self, sp: SpeciesId) -> Option<&SpeciesPrior> {
        self.by.get(sp.0 as usize)
    }
}

/// The nature and points by category and base Speed (see the header).
pub fn default_spread(sp: SpeciesId, r: Role) -> (u8, [u8; 6]) {
    let b = sp.data().base_stats;
    let nat = |n: &str| nature_from_id(n).unwrap_or(0);
    let fast = b[5] >= 70;
    match r {
        Role::Physical => (nat("adamant"), if fast { [2, 32, 0, 0, 0, 32] } else { [32, 32, 0, 0, 2, 0] }),
        Role::Special => (nat("modest"), if fast { [2, 0, 0, 32, 0, 32] } else { [32, 0, 0, 32, 2, 0] }),
        Role::Support => {
            let phys = b[1] >= b[3];
            if b[2] >= b[4] {
                (nat(if phys { "impish" } else { "bold" }), [32, 0, 32, 0, 2, 0])
            } else {
                (nat(if phys { "careful" } else { "calm" }), [32, 0, 2, 0, 32, 0])
            }
        }
    }
}

/// What the fill reads besides the Pokemon: the table's prior, the `fill` option, the evidence
/// facts in use, its speed facts, whether `speedfix` (and `speedhp`) is on, whether items may have
/// changed hands, and the items it may never be given (another of theirs is known to have had them:
/// `worlds::hard_items`).
pub struct Ctx<'a> {
    /// the table's prior
    pub prior: &'a Prior,
    /// the `fill` option (2 adds the coverage placeholder move)
    pub fill: u8,
    /// the evidence facts in use (a bit set)
    pub facts: u32,
    /// the speed facts of the battle so far
    pub speed: &'a [SpeedFact],
    /// repair the nature and points to the speed facts
    pub speedfix: bool,
    /// the points a speed repair frees go to HP (`worlds::Checks::speedhp`)
    pub speedhp: bool,
    /// items may have changed hands (Trick, Switcheroo and the like)
    pub free: bool,
    /// items it may never be given
    pub hard: &'a [ItemId],
}

/// The fill's result: the build, its speed repair (when it chose the nature and points and they
/// contradicted a speed fact), the speed facts dropped.
#[derive(Clone, Debug)]
pub struct Filled {
    /// the completed build
    pub guess: OppGuess,
    /// the speed repair made, if any
    pub repaired: Option<Repair>,
    /// speed facts dropped
    pub speed_dropped: u8,
}

/// The category the fill prefers for `sp` with `moves` (support: by its higher base attack stat).
fn prefers(sp: SpeciesId, moves: &[MoveId]) -> Role {
    match role(sp, moves) {
        Role::Support => {
            let b = sp.data().base_stats;
            if b[1] >= b[3] {
                Role::Physical
            } else {
                Role::Special
            }
        }
        r => r,
    }
}

/// A move fits the build in the first pass (see the header).
fn fits(sp: SpeciesId, x: MoveId, have: &[MoveId]) -> bool {
    let d = x.data();
    let pref = prefers(sp, have);
    match function(x) {
        Some(t) => {
            let cat = if pref == Role::Physical { Category::Physical } else { Category::Special };
            d.category == cat && !have.iter().any(|y| function(*y) == Some(t))
        }
        None => match d.boosts.filter(|_| d.target == Target::Self_) {
            Some(b) if pref == Role::Special && b[0] > 0 && b[2] <= 0 => false,
            Some(b) if pref == Role::Physical && b[2] > 0 && b[0] <= 0 => false,
            _ => true,
        },
    }
}

/// `mv` filled to `want` moves (see the header).
fn fill_moves(sp: SpeciesId, mv: &mut Vec<MoveId>, want: usize, cx: &Ctx) {
    if mv.len() >= want {
        return;
    }
    let none: &[MoveId] = &[];
    let own = cx.prior.species(sp).map_or(none, |p| &p.moves[..]);
    let placeholders = crate::lookahead::placeholder_moves(sp, mv, cx.fill == 2);
    let ph = &placeholders[mv.len().min(placeholders.len())..];
    for strict in [true, false] {
        for &x in own.iter().chain(ph).chain(&cx.prior.moves).chain(learnable(sp)) {
            if mv.len() >= want {
                return;
            }
            if mv.contains(&x) || !move_legal(sp, x) || (strict && !fits(sp, x, mv)) {
                continue;
            }
            mv.push(x);
        }
    }
}

/// The items the fill tries, in order (see the header).
fn item_order(sp: SpeciesId, moves: &[MoveId], prior: Option<&SpeciesPrior>) -> Vec<ItemId> {
    item_order_split(sp, moves, prior).0
}

/// `item_order`, and how many of its first items are the species' in the table or the generic ones.
fn item_order_split(sp: SpeciesId, moves: &[MoveId], prior: Option<&SpeciesPrior>) -> (Vec<ItemId>, usize) {
    let all_damaging = moves.len() >= 4 && moves.iter().all(|m| function(*m).is_some());
    let generic: &[ItemId] = match role(sp, moves) {
        Role::Support => &[items::LEFTOVERS, items::SITRUSBERRY, items::ROCKYHELMET, items::FOCUSSASH],
        _ => &[items::LIFEORB, items::FOCUSSASH, items::SITRUSBERRY, items::LEFTOVERS],
    };
    // every item the ruleset allows that is no Mega Stone, made once
    static REST: OnceLock<Vec<ItemId>> = OnceLock::new();
    let rest = REST.get_or_init(|| (1..ITEMS.len()).map(|i| ItemId(i as u16)).filter(|x| x.data().mega_stone.is_empty() && rules().map_or(true, |r| r.items.has(x.0 as usize))).collect());
    let none: &[ItemId] = &[];
    let own = prior.map_or(none, |p| &p.items[..]);
    let mut v: Vec<ItemId> = Vec::new();
    let mut preferred = 0;
    for (k, x) in own.iter().chain(generic).chain(rest).copied().enumerate() {
        let d = x.data();
        if v.contains(&x) || !item_legal(sp, x) || !d.mega_stone.is_empty() || ((d.is_choice || x == items::ASSAULTVEST) && !all_damaging) {
            continue;
        }
        v.push(x);
        if k < own.len() + generic.len() {
            preferred = v.len();
        }
    }
    (v, preferred)
}

/// The ability opposing Pokemon `m` showed, as `worlds::excluded` reads it (not a Mega form's own).
fn shown_ability(m: &MonState) -> Option<AbilityId> {
    m.base_ability.or(m.ability).filter(|a| !mega_form_ability(m, *a))
}

/// The item opposing Pokemon `m` is known to have brought: its Mega Stone when it Mega Evolved,
/// else the item shown or lost.
fn known_item(m: &MonState) -> Option<ItemId> {
    if let Some(st) = m.form.filter(|f| f.data().is_mega).and_then(|f| f.data().mega_stone) {
        return Some(st);
    }
    match m.item {
        ItemState::Held(i) | ItemState::Gone(Some(i)) if !i.is_none() => Some(i),
        _ => None,
    }
}

/// Opposing Pokemon `m`'s build completed from `seed` (see the header): what `seed` holds is kept
/// (its moves, item, ability, nature and points), what it lacks is filled; `taken`: items another
/// of theirs holds or was given before in the world (Item Clause).
pub fn fill_build(m: &MonState, seed: &OppGuess, taken: &[ItemId], cx: &Ctx) -> Filled {
    let Some(sp) = m.species.or(m.preview) else { return Filled { guess: seed.clone(), repaired: None, speed_dropped: 0 } };
    let prior = cx.prior.species(sp).filter(|p| !p.moves.is_empty());
    let revealed = revealed_moves(m);
    // moves: the seed's, every revealed one, then the fill
    let mut mv: Vec<MoveId> = Vec::with_capacity(4);
    // what the seed holds that the rules refuse (a hand-made builds file) is left out and filled
    // again
    for &x in seed.moves.iter().filter(|x| revealed.contains(x) || move_legal(sp, **x)).chain(&revealed) {
        if !x.is_none() && x != moves::STRUGGLE && !mv.contains(&x) {
            mv.push(x);
        }
    }
    while mv.len() > 4 {
        // revealed moves win over guessed ones
        match mv.iter().rposition(|x| !revealed.contains(x)) {
            Some(k) => mv.remove(k),
            None => mv.pop().unwrap(),
        };
    }
    fill_moves(sp, &mut mv, moves_wanted(sp, &revealed), cx);
    let mut moves4 = [MoveId::NONE; 4];
    for (k, &x) in mv.iter().enumerate() {
        moves4[k] = x;
    }
    // item and ability: the first pair that agrees with the reveals and facts, Item Clause kept
    let seed_item = seed.item.filter(|i| !i.is_none() && (known_item(m) == Some(*i) || item_legal(sp, *i)));
    let items: Vec<ItemId> = match seed_item.or_else(|| known_item(m)) {
        Some(i) => vec![i],
        None => item_order(sp, &mv, prior),
    };
    let own: Vec<AbilityId> = sp.data().abilities.iter().copied().filter(|a| a.0 != 0).collect();
    let seed_ability = seed.ability.filter(|a| a.0 != 0 && (own.contains(a) || abilities_of(sp, items.first().copied()).contains(a)));
    let abilities: Vec<AbilityId> = match seed_ability.or_else(|| shown_ability(m).filter(|a| abilities_of(sp, None).contains(a))) {
        Some(a) => vec![a],
        None => {
            let mut v: Vec<AbilityId> = prior.map_or(Vec::new(), |p| p.abilities.iter().copied().filter(|a| own.contains(a)).collect());
            for &a in &own {
                if !v.contains(&a) {
                    v.push(a);
                }
            }
            if v.is_empty() {
                v.push(sp.data().abilities[0]);
            }
            v
        }
    };
    let legal_points = |p: &[u8; 6]| p.iter().all(|&x| x <= POINTS_STAT) && p.iter().map(|&x| x as u16).sum::<u16>() <= POINTS_TOTAL;
    let (nature, points, chosen) = match (seed.nature, seed.points) {
        (Some(n), Some(p)) if (n as usize) < NATURES.len() && legal_points(&p) => (n, p, false),
        _ => {
            let r = role(sp, &mv);
            match prior.and_then(|p| p.spreads.iter().find(|s| s.0 == r)) {
                Some(&(_, n, p)) => (n, p, true),
                None => {
                    let (n, p) = default_spread(sp, r);
                    (n, p, true)
                }
            }
        }
    };
    let spec = |item: ItemId, ability: AbilityId| MonSpec { species: sp, item, ability, moves: moves4, nmoves: mv.len() as u8, nature, evs: points, gender: 1 };
    let mut pick: Option<(ItemId, AbilityId)> = None;
    'tiers: for (facts, clause) in [(cx.facts, true), (cx.facts, false), (0, true), (0, false)] {
        for &it in &items {
            if (clause && taken.contains(&it)) || (cx.hard.contains(&it) && known_item(m) != Some(it)) {
                continue;
            }
            for &ab in &abilities {
                if excluded(m, facts, &spec(it, ab), cx.free).is_none() {
                    pick = Some((it, ab));
                    break 'tiers;
                }
            }
        }
    }
    let (item, ability) = pick.unwrap_or((items.first().copied().unwrap_or(items::LEFTOVERS), abilities[0]));
    let mut s = spec(item, ability);
    let (mut fix, mut speed_dropped) = (None, 0);
    if chosen && !cx.speed.is_empty() && speed_fails(cx.speed, &s, cx.free) {
        match repair_with(&s, cx.speed, cx.speedhp).filter(|_| cx.speedfix) {
            Some(r) => {
                s = repaired(&s, &r);
                fix = Some(r);
            }
            None => speed_dropped = cx.speed.len() as u8,
        }
    }
    let guess = OppGuess { slot: seed.slot, moves: mv, item: Some(s.item), ability: Some(s.ability), nature: Some(s.nature), points: Some(s.evs), gender: seed.gender };
    Filled { guess, repaired: fix, speed_dropped }
}

/// Build `c` of opposing Pokemon `m` with its item replaced (`worlds::Checks::clause`): every build
/// of the table that passes the checks holds an item it may not hold (another of theirs had it, or
/// a teammate drew it before in the world). The item: the first of the fill's order (the species'
/// items in the table by count, then the generic ones, then every legal item; never a Mega Stone, a
/// Choice item or Assault Vest only with four damaging moves) that is not in `hard` (never) nor in
/// `soft` (drawn before in its world) and agrees with the reveals, the evidence facts in use and
/// its speed facts (`cx.speed`; only among the species' and the generic items); then without the
/// speed facts, then without the evidence facts, then without `soft` (any item that agrees with the
/// reveals); else `c` unchanged. The ability is kept when the species has it (not a Mega form's
/// own), else the one shown, else the species' in the table by count, then its own in order; moves,
/// nature and points are kept (the caller repairs them to the speed facts, or drops those).
pub fn rehome(m: &MonState, c: &MonSpec, hard: &[ItemId], soft: &[ItemId], cx: &Ctx) -> MonSpec {
    let sp = c.species;
    let prior = cx.prior.species(sp).filter(|p| !p.moves.is_empty());
    let (items, preferred) = item_order_split(sp, &c.moves[..(c.nmoves as usize).min(4)], prior);
    let own: Vec<AbilityId> = sp.data().abilities.iter().copied().filter(|a| a.0 != 0).collect();
    let mut abilities: Vec<AbilityId> = Vec::new();
    let firsts = [Some(c.ability), shown_ability(m)];
    let table = prior.map_or(&[][..], |p| &p.abilities[..]);
    for a in firsts.into_iter().flatten().chain(table.iter().copied()).chain(own.iter().copied()) {
        if own.contains(&a) && !abilities.contains(&a) {
            abilities.push(a);
        }
    }
    if abilities.is_empty() {
        abilities.push(c.ability);
    }
    // the speed facts are asked of the species' and the generic items only: an item far down the
    // list (a Quick Claw, which no turn order contradicts) is no better a guess for passing them;
    // the caller repairs the nature and points or drops the speed facts instead
    for (facts, speed, keep_soft) in [(cx.facts, true, true), (cx.facts, false, true), (0, false, true), (cx.facts, true, false), (0, false, false)] {
        for &it in items.iter().take(if speed { preferred } else { items.len() }) {
            if hard.contains(&it) || (keep_soft && soft.contains(&it)) {
                continue;
            }
            for &ab in &abilities {
                let s = MonSpec { item: it, ability: ab, ..*c };
                if excluded(m, facts, &s, cx.free).is_none() && (!speed || speed_excluded(cx.speed, &s, cx.free).is_none()) {
                    return s;
                }
            }
        }
    }
    // no item but `hard` agrees with the reveals (the last pass asks only them): the build as it
    // was, the battle's word first; the caller sees the item unchanged and records no replacement
    *c
}

/// What keeps the build guess `g` of opposing Pokemon `m` from being complete, as the engine will
/// play it (`from_battle::opp_spec`, `free`: items may have changed hands): a guess the reveals
/// overrule or the rules refuse, fewer moves than `moves_wanted`, a move it cannot have, no item or
/// one it may not hold, an ability not its own, no nature or points given, points beyond the
/// limits. Empty: complete.
pub fn problems(m: &MonState, g: &OppGuess, free: bool) -> Vec<String> {
    let mut rej = Vec::new();
    let s = match opp_spec(m, g, &mut rej, false, free) {
        Ok(s) => s,
        Err(e) => return vec![e],
    };
    let sp = s.species;
    let revealed = revealed_moves(m);
    // a revealed move its species cannot learn (an Illusion user's, shown under the disguise's
    // name) is dropped from the guess and put back by `opp_spec`: the battle's word, not a fault of
    // the build
    let odd: Vec<&str> = revealed.iter().filter(|x| !obs::can_learn(sp, **x)).map(|x| x.id()).collect();
    let mut out: Vec<String> = rej.into_iter().filter(|r| !(r.field == "moves" && odd.iter().any(|x| r.reason.starts_with(&format!("{} ", x)) || r.reason.ends_with(&format!(" {}", x))))).map(|r| format!("{} {}: {}", r.mon, r.field, r.reason)).collect();
    let mv = &s.moves[..(s.nmoves as usize).min(4)];
    let want = moves_wanted(sp, &revealed);
    if mv.len() != want {
        out.push(format!("{}: {} moves, a complete build has {}", sp.id(), mv.len(), want));
    }
    for (k, x) in mv.iter().enumerate() {
        if mv[..k].contains(x) {
            out.push(format!("{}: {} twice", sp.id(), x.id()));
        } else if !revealed.contains(x) && !move_legal(sp, *x) {
            out.push(format!("{}: {} is not a legal move of it", sp.id(), x.id()));
        }
    }
    let shown = known_item(m);
    if s.item.is_none() {
        out.push(format!("{}: no item", sp.id()));
    } else if shown != Some(s.item) && !item_legal(sp, s.item) {
        out.push(format!("{}: {} is not an item it may hold", sp.id(), s.item.id()));
    }
    if s.ability.0 == 0 || !(sp.data().abilities.contains(&s.ability) || abilities_of(sp, Some(s.item)).contains(&s.ability)) {
        out.push(format!("{}: ability {} is not its own", sp.id(), s.ability.id()));
    }
    if g.nature.is_none() || g.points.is_none() {
        out.push(format!("{}: no nature or points given", sp.id()));
    }
    if s.evs.iter().any(|&p| p > POINTS_STAT) || s.evs.iter().map(|&p| p as u16).sum::<u16>() > POINTS_TOTAL {
        out.push(format!("{}: points {:?} beyond the limits", sp.id(), s.evs));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mv(x: &str) -> MoveId {
        MoveId::from_id(x).unwrap()
    }

    fn spec(sp: &str, moves: &[&str]) -> MonSpec {
        let mut m = [MoveId::NONE; 4];
        for (i, x) in moves.iter().enumerate() {
            m[i] = mv(x);
        }
        MonSpec { species: SpeciesId::from_id(sp).unwrap(), item: items::LEFTOVERS, ability: AbilityId(1), moves: m, nmoves: moves.len() as u8, nature: 0, evs: [0; 6], gender: 1 }
    }

    #[test]
    fn moves_match_by_function() {
        let c = spec("charizard", &["airslash", "flamethrower", "solarbeam", "weatherball"]);
        // Heat Wave takes the Fire attack's slot; Air Slash keeps its own; Solar Beam stays
        let (s, sw) = match_moves(&[mv("airslash"), mv("heatwave")], &c).unwrap();
        assert_eq!(&s.moves, &[mv("airslash"), mv("heatwave"), mv("solarbeam"), mv("weatherball")]);
        assert_eq!(sw, vec![(mv("flamethrower"), mv("heatwave"))]);
        // a Rock attack it has none of
        assert!(match_moves(&[mv("airslash"), mv("ancientpower"), mv("heatwave")], &c).is_none());
        // every non-damaging move stands for every other
        let c = spec("charizard", &["ancientpower", "flamethrower", "protect", "willowisp"]);
        let (s, sw) = match_moves(&[mv("roost"), mv("encore")], &c).unwrap();
        assert_eq!(&s.moves, &[mv("ancientpower"), mv("flamethrower"), mv("roost"), mv("encore")]);
        assert_eq!(sw.len(), 2);
        // two revealed Fire attacks need two
        assert!(match_moves(&[mv("heatwave"), mv("fireblast")], &c).is_none());
    }

    #[test]
    fn ditto_has_one_move() {
        let d = SpeciesId::from_id("ditto").unwrap();
        assert_eq!(moves_wanted(d, &[]), 1);
        assert_eq!(moves_wanted(SpeciesId::from_id("garchomp").unwrap(), &[]), 4);
    }

    /// Fixed-damage and counter moves, Body Press and Foul Play give no attacking category, so
    /// those sets are support and take a bulky spread; a table's spreads are classed by their
    /// points, not by their own build's moves.
    #[test]
    fn bulky_sets_are_support() {
        let r = |sp: &str, m: &[&str]| role(SpeciesId::from_id(sp).unwrap(), &m.iter().map(|x| mv(x)).collect::<Vec<_>>());
        assert_eq!(r("corviknight", &["bodypress", "irondefense", "roost", "uturn"]), Role::Physical, "U-turn is an attack");
        assert_eq!(r("corviknight", &["bodypress", "irondefense", "roost", "taunt"]), Role::Support);
        assert_eq!(r("skarmory", &["nightshade", "roost", "toxic", "protect"]), Role::Support);
        assert_eq!(r("grimmsnarl", &["foulplay", "spiritbreak", "thunderwave", "reflect"]), Role::Physical, "Spirit Break counts");
        assert_eq!(r("sableye", &["foulplay", "recover", "willowisp", "encore"]), Role::Support);
        assert_eq!(r("garchomp", &["earthquake", "endeavor", "counter", "swordsdance"]), Role::Physical);
        assert_eq!(r("garchomp", &["metalburst", "endeavor", "counter", "protect"]), Role::Support);
        // the support spread: Impish or Bold by base Defense, 32 HP and 32 in the better defence
        let (n, p) = default_spread(SpeciesId::from_id("corviknight").unwrap(), Role::Support);
        assert_eq!((NATURES[n as usize].id, p), ("impish", [32, 0, 32, 0, 2, 0]));
        // spreads by their points: Body Press's Impish 32 HP / 32 Def is support, whatever its
        // moves
        let n = |x: &str| nature_from_id(x).unwrap();
        assert_eq!(spread_role(n("impish"), &[32, 0, 32, 0, 2, 0]), Role::Support);
        assert_eq!(spread_role(n("adamant"), &[2, 32, 0, 0, 0, 32]), Role::Physical);
        assert_eq!(spread_role(n("modest"), &[32, 0, 0, 32, 2, 0]), Role::Special);
        assert_eq!(spread_role(n("brave"), &[32, 0, 32, 0, 2, 0]), Role::Physical, "no points either way: the nature");
        assert_eq!(spread_role(n("bold"), &[32, 0, 32, 0, 2, 0]), Role::Support);
        let t = BuildTable::from_json(r#"{"Corviknight":[
            {"count":5,"item":"Leftovers","ability":"Pressure","moves":["Brave Bird","U-turn","Roost","Bulk Up"],"nature":"Adamant","evs":{"hp":2,"atk":32,"spe":32}},
            {"count":2,"item":"Rocky Helmet","ability":"Pressure","moves":["Body Press","Iron Defense","Roost","U-turn"],"nature":"Impish","evs":{"hp":32,"def":32,"spd":2}}]}"#).unwrap();
        let corv = SpeciesId::from_id("corviknight").unwrap();
        let sp = &Prior::of(&t).by[corv.0 as usize].spreads;
        assert_eq!(sp[0], (Role::Physical, n("adamant"), [2, 32, 0, 0, 0, 32]));
        assert_eq!(sp[1], (Role::Support, n("impish"), [32, 0, 32, 0, 2, 0]), "before: physical, by its U-turn and Body Press");
        // a Body Press set the fill completes takes the bulky one
        let set = [mv("bodypress"), mv("irondefense"), mv("roost"), mv("taunt")];
        assert_eq!(sp.iter().find(|s| s.0 == role(corv, &set)).map(|s| s.1), Some(n("impish")));
    }

    #[test]
    fn spreads_are_legal() {
        for s in 1..SPECIES.len() {
            for r in [Role::Physical, Role::Special, Role::Support] {
                let (_, p) = default_spread(SpeciesId(s as u16), r);
                assert!(p.iter().all(|&x| x <= POINTS_STAT) && p.iter().map(|&x| x as u16).sum::<u16>() <= POINTS_TOTAL);
            }
        }
    }
}
