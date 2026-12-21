//! The guessed side's check on a followed game whose true sheets are known. At every asked decision the seat
//! asking guesses the other side:
//! - plumbing: the true six given as a guess build the same State and options as the full sheets, and the
//!   true six are never rejected;
//! - three wrong guesses (A: a neutral nature and no stat points; B: one move not shown replaced; C: an item
//!   and an ability not shown replaced) are compared with the full-sheet State. Every distinct differing path
//!   is listed with its count and one place where it differs (proposals for the variant's allowed list, which
//!   starts empty), and every changed build field the full-sheet State holds must show the guess's value there
//!   (a miss otherwise).

use super::{build_sheets, check_guess, Guess, Sheet};
use crate::build::build;
use crate::diff::all_diffs;
use crate::follow::track::AbNow;
use crate::follow::{self, DBattle, Step};
use crate::reveal::{items_free, mega_stone_of, shown_item};
use cg_engine::sim::data::*;
use cg_engine::sim::options::build_mon_under;
use cg_engine::sim::state::{Mon, State};
use cg_engine::sim::MonSpec;
use std::collections::BTreeMap;

/// Where a wrong guess takes its replacements from, each list in order of preference.
pub trait Alternatives {
    /// Moves to put in place of a move not shown.
    fn moves(&self, b: &MonSpec) -> Vec<MoveId>;
    /// Items to put in place of an item not shown.
    fn items(&self, b: &MonSpec) -> Vec<ItemId>;
    /// Abilities to put in place of an ability not shown: the species' own.
    fn abilities(&self, b: &MonSpec) -> Vec<AbilityId> {
        b.species.data().abilities.iter().copied().filter(|&a| a != AbilityId::NONE).collect()
    }
}

/// Fixed lists of common moves and held items (no legality is read here).
pub struct Plain;

const PLAIN_MOVES: [&str; 8] = ["protect", "substitute", "rest", "facade", "endure", "sleeptalk", "hyperbeam", "gigaimpact"];
const PLAIN_ITEMS: [&str; 12] = [
    "leftovers",
    "sitrusberry",
    "lumberry",
    "focussash",
    "mentalherb",
    "whiteherb",
    "shellbell",
    "expertbelt",
    "quickclaw",
    "kingsrock",
    "brightpowder",
    "scopelens",
];

impl Alternatives for Plain {
    fn moves(&self, _: &MonSpec) -> Vec<MoveId> {
        PLAIN_MOVES.iter().filter_map(|m| MoveId::from_id(m)).collect()
    }
    fn items(&self, _: &MonSpec) -> Vec<ItemId> {
        PLAIN_ITEMS.iter().filter_map(|i| ItemId::from_id(i)).collect()
    }
}

/// The three wrong guesses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Variant {
    /// All six builds with a neutral nature and no stat points.
    A,
    /// For each member one move not shown replaced by another.
    B,
    /// For each member an item not shown and an ability not shown replaced by others.
    C,
}

impl Variant {
    /// Every variant, in report order.
    pub const ALL: [Variant; 3] = [Variant::A, Variant::B, Variant::C];

    /// The variant's letter.
    pub fn letter(self) -> &'static str {
        match self {
            Variant::A => "A",
            Variant::B => "B",
            Variant::C => "C",
        }
    }

    /// What the variant changes, as printed.
    pub fn text(self) -> &'static str {
        match self {
            Variant::A => "a neutral nature and no stat points",
            Variant::B => "one move not shown replaced",
            Variant::C => "an item and an ability not shown replaced",
        }
    }
}

/// The wrong guess `v` of side `side` at record `rec`, from its true six `t`. Fields the record shows are kept.
pub fn variant(v: Variant, rec: &DBattle, side: usize, t: &[MonSpec; 6], alt: &dyn Alternatives) -> Guess {
    let mut g = Guess { builds: *t };
    let mons = rec.sides.get(side).map_or(&[][..], |s| &s.mons[..]);
    let neutral = nature_from_id("hardy").unwrap_or(0);
    // items held on the side, so that no replacement doubles one
    let mut taken: Vec<ItemId> = t.iter().map(|b| b.item).collect();
    for (r, b) in g.builds.iter_mut().enumerate() {
        let m = mons.get(r);
        match v {
            Variant::A => {
                b.nature = neutral;
                b.evs = [0; 6];
            }
            Variant::B => {
                let n = (b.nmoves as usize).min(4);
                let shown = |x: MoveId| m.map_or(false, |m| m.shown.moves.contains(&x));
                let Some(i) = (0..n).find(|&i| !shown(b.moves[i])) else { continue };
                if let Some(x) = alt.moves(b).into_iter().find(|x| !b.moves[..n].contains(x)) {
                    b.moves[i] = x;
                }
            }
            Variant::C => {
                let item_shown = m.map_or(false, |m| shown_item(m).is_some() || mega_stone_of(m).is_some());
                if !item_shown {
                    if let Some(x) = alt.items(b).into_iter().find(|x| *x != b.item && !taken.contains(x)) {
                        b.item = x;
                        taken.push(x);
                    }
                }
                // a member the record lacks showed nothing
                if m.map_or(true, |m| m.shown.ability.is_none()) {
                    if let Some(x) = alt.abilities(b).into_iter().find(|x| *x != b.ability) {
                        b.ability = x;
                    }
                }
            }
        }
    }
    g
}

/// One wrong guess's counts.
#[derive(Clone, Debug, Default)]
pub struct VariantCounts {
    /// Decisions (and observer) compared.
    pub compared: usize,
    /// Guesses that `check_guess` rejected (must be 0: a variant keeps what the record shows).
    pub rejected: usize,
    /// Guesses the builder refused (must be 0).
    pub not_built: usize,
    /// Differing paths (field and side), with their counts.
    pub paths: BTreeMap<String, usize>,
    /// One place of each differing path: the first by text of (decision, where in the State, guessed State's
    /// value, full-sheet State's value).
    pub first: BTreeMap<String, String>,
    /// Changed build fields of brought members, by field.
    pub changed: BTreeMap<&'static str, usize>,
    /// Of them, those the full-sheet State holds.
    pub held: BTreeMap<&'static str, usize>,
    /// Of those, the guessed State does not show the guess's value (must be 0).
    pub misses: BTreeMap<&'static str, usize>,
}

impl VariantCounts {
    fn merge(&mut self, o: VariantCounts) {
        self.compared += o.compared;
        self.rejected += o.rejected;
        self.not_built += o.not_built;
        for (k, v) in o.paths {
            *self.paths.entry(k).or_default() += v;
        }
        for (k, v) in o.first {
            keep_first(&mut self.first, k, v);
        }
        for (k, v) in o.changed {
            *self.changed.entry(k).or_default() += v;
        }
        for (k, v) in o.held {
            *self.held.entry(k).or_default() += v;
        }
        for (k, v) in o.misses {
            *self.misses.entry(k).or_default() += v;
        }
    }
}

#[derive(Clone, Debug, Default)]
/// The counts of the guess check, summed over games.
pub struct GuessCounts {
    pub games: usize,
    /// Asked decisions of one seat (decision and observer).
    pub decisions: usize,
    /// Of them, the full-sheet build failed (reported; nothing compared).
    pub not_built: usize,
    /// plumbing: differing paths of the true six as a guess against the full sheets (must be 0)
    pub plumbing_paths: BTreeMap<String, usize>,
    /// plumbing: one built and the other not, or two different errors (must be 0)
    pub plumbing_results: usize,
    /// plumbing: the true six rejected, by field (must be 0)
    pub rejected: BTreeMap<&'static str, usize>,
    pub variants: [VariantCounts; 3],
    /// Failing units, a few per kind.
    pub examples: BTreeMap<String, Vec<String>>,
}

impl GuessCounts {
    /// Adds another tally's counts, keeping at most `max_ex` examples per key.
    pub fn merge(&mut self, o: GuessCounts, max_ex: usize) {
        self.games += o.games;
        self.decisions += o.decisions;
        self.not_built += o.not_built;
        self.plumbing_results += o.plumbing_results;
        for (k, v) in o.plumbing_paths {
            *self.plumbing_paths.entry(k).or_default() += v;
        }
        for (k, v) in o.rejected {
            *self.rejected.entry(k).or_default() += v;
        }
        for (a, b) in self.variants.iter_mut().zip(o.variants) {
            a.merge(b);
        }
        // the first examples by text, whatever the order of merging
        for (k, v) in o.examples {
            let e = self.examples.entry(k).or_default();
            e.extend(v);
            e.sort();
            e.truncate(max_ex);
        }
    }

    /// The plumbing counts: differing paths, results differing and non-empty rejected lists.
    pub fn plumbing(&self) -> usize {
        self.plumbing_paths.values().sum::<usize>() + self.plumbing_results + self.rejected.values().sum::<usize>()
    }

    /// The misses of the wrong guesses, and guesses rejected or not built.
    pub fn misses(&self) -> usize {
        self.variants.iter().map(|v| v.misses.values().sum::<usize>() + v.rejected + v.not_built).sum()
    }

    /// The counts that must be 0 (the variants' differing paths are proposals and not among them).
    pub fn failures(&self) -> usize {
        self.plumbing() + self.misses()
    }

    fn example(&mut self, key: String, text: String, max_ex: usize) {
        let e = self.examples.entry(key).or_default();
        if e.len() < max_ex {
            e.push(text);
        }
    }
}

/// Keeps the first by text of the places of path `k`, whatever the order of merging.
fn keep_first(m: &mut BTreeMap<String, String>, k: String, v: String) {
    match m.get(&k) {
        Some(x) if *x <= v => {}
        _ => {
            m.insert(k, v);
        }
    }
}

/// Two values of a place, each cut to a readable length around where they first differ.
fn cut(a: &str, b: &str) -> (String, String) {
    const BEFORE: usize = 30;
    const MAX: usize = 90;
    let at = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count();
    let from = at.saturating_sub(BEFORE);
    let one = |s: &str| {
        let n = s.chars().count();
        let mut t: String = s.chars().skip(from).take(MAX).collect();
        if from > 0 {
            t.insert_str(0, "...");
        }
        if from + MAX < n {
            t.push_str("...");
        }
        t
    };
    (one(a), one(b))
}

/// A differing path: the field, with the side it is on as seen from the guess (none for the battle's own).
fn path(field: &str, at: &str, guessed: usize) -> String {
    let side = |s: usize| format!("p{}", s + 1);
    if at.starts_with(&side(guessed)) {
        format!("{}, guessed side", field)
    } else if at.starts_with(&side(1 - guessed)) {
        format!("{}, own side", field)
    } else {
        field.to_string()
    }
}

/// Every differing path of `a` against `b`, with the options per side: (path, where, `a`'s value, `b`'s value).
fn paths(a: &State, b: &State, guessed: usize) -> Vec<(String, String, String, String)> {
    let mut v: Vec<_> = all_diffs(a, b).into_iter().map(|d| (path(d.field, &d.at, guessed), d.at, d.a, d.b)).collect();
    let (x, y) = (a.doubles_options(), b.doubles_options());
    for s in 0..2 {
        if x[s] != y[s] {
            let at = format!("p{}", s + 1);
            v.push((path("options", &at, guessed), at, format!("{:?}", x[s]), format!("{:?}", y[s])));
        }
    }
    v
}

/// Changed build fields of the brought members: (field, changed, held by the full-sheet State, shown by the
/// guessed State). A field is held where the full-sheet State shows the true build's value and the record
/// gives no other source for it (a Mega or lasting form's ability, an ability shown on the field, a
/// Transform's moves).
fn fields(v: Variant, rec: &DBattle, full: &State, got: &State, side: usize, picks: &[u8; 4], t: &[MonSpec; 6], g: &Guess, ov: &Overrides) -> Vec<(&'static str, bool, bool, bool, usize)> {
    let mut out = Vec::new();
    let n = (full.team_n as usize).min(4);
    for slot in 0..n {
        let r = picks[slot] as usize;
        let (Some(tb), Some(gb), Some(mr)) = (t.get(r), g.builds.get(r), rec.sides[side].mons.get(r)) else { continue };
        let form = mr.mega || mr.t.base_form.is_some();
        // an ability on the field that is not its own sheet's
        let own = AbNow::Sheet((side as u8, r as u8));
        let on_field = mr.transformed.is_some() || mr.t.ab_now.map_or(false, |a| a != own);
        let (fm, gm): (&Mon, &Mon) = (&full.sides[side].mons[slot], &got.sides[side].mons[slot]);
        let mut add = |name: &'static str, changed: bool, held: bool, shows: bool| out.push((name, changed, held, shows, r));
        match v {
            Variant::A => {
                add("nature", tb.nature != gb.nature, fm.nature == tb.nature, gm.nature == gb.nature);
                add("stat points", tb.evs != gb.evs, fm.evs == tb.evs, gm.evs == gb.evs);
                let maxhp = |b: &MonSpec| build_mon_under(b, ov).maxhp;
                add("maxhp", maxhp(tb) != maxhp(gb), fm.maxhp == maxhp(tb), gm.maxhp == maxhp(gb));
                // the stats of the form it stands in now; a Transform copies its target's
                let stats = |b: &MonSpec| build_mon_under(&MonSpec { species: fm.species, ..*b }, ov).stats;
                add("stats", stats(tb) != stats(gb), mr.transformed.is_none() && fm.stats == stats(tb), gm.stats == stats(gb));
            }
            Variant::B => {
                for i in 0..(tb.nmoves as usize).min(4) {
                    let (x, y) = (tb.moves[i], gb.moves[i]);
                    add("move id", x != y, fm.base_moves[i].id == x, gm.base_moves[i].id == y);
                    add("move id in use", x != y, mr.transformed.is_none() && fm.moves[i].id == x, gm.moves[i].id == y);
                }
            }
            Variant::C => {
                add("item", tb.item != gb.item, fm.item == tb.item, gm.item == gb.item);
                add("ability", tb.ability != gb.ability, !form && !on_field && fm.ability == tb.ability, gm.ability == gb.ability);
                add("base ability", tb.ability != gb.ability, !form && fm.base_ability == tb.ability, gm.base_ability == gb.ability);
            }
        }
    }
    out
}

/// What a missed field holds in the full-sheet State and the guessed State, and the guess's value.
fn detail(name: &str, fm: &Mon, gm: &Mon, gb: &MonSpec) -> String {
    let ab = |a: AbilityId| a.data().name;
    let mv = |m: &[cg_engine::sim::state::MoveSlot; 4]| m.iter().map(|s| s.id.data().name).collect::<Vec<_>>().join(", ");
    let guess_moves = gb.moves.iter().map(|m| m.data().name).collect::<Vec<_>>().join(", ");
    match name {
        "ability" => format!("full {} guessed {} guess {}", ab(fm.ability), ab(gm.ability), ab(gb.ability)),
        "base ability" => format!("full {} guessed {} guess {}", ab(fm.base_ability), ab(gm.base_ability), ab(gb.ability)),
        "item" => format!("full {} guessed {} guess {}", fm.item.data().name, gm.item.data().name, gb.item.data().name),
        "move id" => format!("full {} guessed {} guess {}", mv(&fm.base_moves), mv(&gm.base_moves), guess_moves),
        "move id in use" => format!("full {} guessed {} guess {}", mv(&fm.moves), mv(&gm.moves), guess_moves),
        _ => format!("full {:?} {:?} {:?} guessed {:?} {:?} {:?}", fm.stats, fm.maxhp, fm.nature, gm.stats, gm.maxhp, gm.nature),
    }
}

/// The check of one followed game: `steps` as the Follower gave them, `teams` the true rosters of six in roster
/// order, `picks` the picks the steps were read with (roster index by brought slot).
pub fn game(steps: &[Step], teams: [&[MonSpec]; 2], picks: &follow::Picks, ov: &Overrides, alt: &dyn Alternatives, label: &str, max_ex: usize) -> GuessCounts {
    let mut c = GuessCounts { games: 1, ..Default::default() };
    let six = |v: &[MonSpec]| -> Option<[MonSpec; 6]> { v.try_into().ok() };
    let (Some(t0), Some(t1)) = (six(teams[0]), six(teams[1])) else { return c };
    let sheets = [t0, t1];
    for (k, s) in steps.iter().enumerate() {
        let (Some(dec), Some(rec)) = (&s.decision, &s.record) else { continue };
        let full = build(rec, [&sheets[0][..], &sheets[1][..]], picks, dec, ov).map(|b| b.state);
        for obs in 0..2 {
            if !dec.asked[obs] {
                continue;
            }
            c.decisions += 1;
            let other = 1 - obs;
            let at = format!("{} decision {} observer p{}", label, k, obs + 1);
            let free = items_free(rec, &sheets[obs], picks[obs], obs);
            let truth = Guess { builds: sheets[other] };
            let rej = check_guess(rec, other, &truth, free);
            for x in &rej {
                *c.rejected.entry(x.field.name()).or_default() += 1;
                let sp = sheets[other][x.roster as usize].species.data().name;
                c.example(format!("plumbing rejected {}", x.field.name()), format!("{} member p{} {} ({}): {}", at, other + 1, x.roster, sp, x.reason), max_ex);
            }
            let with = |g: &Guess| {
                let mut sh = [Sheet::Full(&sheets[0]), Sheet::Full(&sheets[1])];
                sh[other] = Sheet::Guess(g);
                build_sheets(rec, sh, picks, dec, ov).map(|b| b.0.state)
            };
            let plumb = with(&truth);
            let full = match (&full, plumb) {
                (Ok(f), Ok(p)) => {
                    for (x, ..) in paths(&p, f, other) {
                        c.example(format!("plumbing path {}", x), at.clone(), max_ex);
                        *c.plumbing_paths.entry(x).or_default() += 1;
                    }
                    f
                }
                (Err(a), Err(b)) => {
                    c.not_built += 1;
                    if *a != b && rej.is_empty() {
                        c.plumbing_results += 1;
                        c.example("plumbing results differ".into(), at.clone(), max_ex);
                    }
                    continue;
                }
                (Ok(_), Err(_)) | (Err(_), Ok(_)) => {
                    c.not_built += full.is_err() as usize;
                    if rej.is_empty() {
                        c.plumbing_results += 1;
                        c.example("plumbing results differ".into(), at.clone(), max_ex);
                    }
                    continue;
                }
            };
            for (vi, v) in Variant::ALL.into_iter().enumerate() {
                let g = variant(v, rec, other, &sheets[other], alt);
                if let Some(x) = check_guess(rec, other, &g, free).first() {
                    c.variants[vi].rejected += 1;
                    c.example(format!("variant {} rejected", v.letter()), format!("{} member p{} {}: {}", at, other + 1, x.roster, x.reason), max_ex);
                    continue;
                }
                let got = match with(&g) {
                    Ok(s) => s,
                    Err(e) => {
                        c.variants[vi].not_built += 1;
                        let class = e.split(':').next().unwrap_or("").to_string();
                        c.example(format!("variant {} not built", v.letter()), format!("{}: {}", at, class), max_ex);
                        continue;
                    }
                };
                let vc = &mut c.variants[vi];
                vc.compared += 1;
                for (x, place, a, b) in paths(&got, full, other) {
                    let (a, b) = cut(&a, &b);
                    let first = format!("{}; {}; guessed {} full {}", at, place, a, b);
                    keep_first(&mut vc.first, x.clone(), first);
                    *vc.paths.entry(x).or_default() += 1;
                }
                let mut missed = Vec::new();
                for (name, changed, held, shows, r) in fields(v, rec, full, &got, other, &picks[other], &sheets[other], &g, ov) {
                    if !changed {
                        continue;
                    }
                    *vc.changed.entry(name).or_default() += 1;
                    if !held {
                        continue;
                    }
                    *vc.held.entry(name).or_default() += 1;
                    if !shows {
                        *vc.misses.entry(name).or_default() += 1;
                        missed.push((name, r));
                    }
                }
                for (name, r) in missed {
                    let sp = sheets[other][r].species.data().name;
                    let slot = picks[other].iter().position(|&x| x as usize == r).unwrap_or(0);
                    let d = detail(name, &full.sides[other].mons[slot], &got.sides[other].mons[slot], &g.builds[r]);
                    c.example(format!("variant {} miss {}", v.letter(), name), format!("{} member p{} {} ({}): {}", at, other + 1, r, sp, d), max_ex);
                }
            }
        }
    }
    c
}

/// The section's lines (to print) and its count that must be 0 (plumbing, misses, variants rejected or not
/// built). `min_decisions` is the run's minimum of decisions (0: none); it is printed, not counted.
pub fn report(c: &GuessCounts, min_decisions: usize) -> (Vec<String>, usize) {
    let mut out = Vec::new();
    out.push(format!(
        "GUESS games {}; asked decisions of one seat {} (minimum {}{}); not built from the full sheets {} (reported)",
        c.games,
        c.decisions,
        min_decisions,
        if c.decisions >= min_decisions { "" } else { ", below" },
        c.not_built
    ));
    let paths: usize = c.plumbing_paths.values().sum();
    let rejected: usize = c.rejected.values().sum();
    out.push(format!(
        "GUESS plumbing, the true six as the guess: differing paths {} build results differing {} rejected fields {} (must be 0)",
        paths, c.plumbing_results, rejected
    ));
    for (k, n) in &c.plumbing_paths {
        out.push(format!("  path {:60} {}", k, n));
    }
    for (k, n) in &c.rejected {
        out.push(format!("  rejected {:56} {}", k, n));
    }
    for (v, vc) in Variant::ALL.iter().zip(&c.variants) {
        let misses: usize = vc.misses.values().sum();
        out.push(format!(
            "GUESS variant {} ({}): compared {} rejected {} not built {} (must be 0); misses {} (must be 0)",
            v.letter(),
            v.text(),
            vc.compared,
            vc.rejected,
            vc.not_built,
            misses
        ));
        out.push(format!("GUESS variant {} changed build fields of brought members, held by the full-sheet State, missed:", v.letter()));
        for (k, n) in &vc.changed {
            let held = vc.held.get(k).copied().unwrap_or(0);
            let miss = vc.misses.get(k).copied().unwrap_or(0);
            out.push(format!("  {:30} {:10} {:10} {:10}", k, n, held, miss));
        }
        let total: usize = vc.paths.values().sum();
        out.push(format!(
            "GUESS variant {} differing paths {} in {} distinct (proposals for its allowed list, which is empty; ids number this run's paths in path order, so an id names a path only with this run's list):",
            v.letter(),
            total,
            vc.paths.len()
        ));
        for (i, (k, n)) in vc.paths.iter().enumerate() {
            out.push(format!("  {}{:<4} {:60} {}", v.letter(), i + 1, k, n));
        }
        out.push(format!("GUESS variant {} one place of each differing path (decision; where; guessed State, full-sheet State):", v.letter()));
        for (i, k) in vc.paths.keys().enumerate() {
            let x = vc.first.get(k).map_or("", String::as_str);
            out.push(format!("  {}{:<4} {}", v.letter(), i + 1, x));
        }
    }
    for (k, v) in &c.examples {
        for x in v {
            out.push(format!("GUESS example {}: {}", k, x));
        }
    }
    let bad = c.failures();
    out.push(format!("GUESS failures {} (must be 0; the variants' differing paths are not counted here)", bad));
    (out, bad)
}
