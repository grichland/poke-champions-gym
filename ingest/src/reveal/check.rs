//! The reveal check of a followed game whose true sheets and picks are known: at every asked decision, for the
//! seat asking and each member of the other side, the true build must pass `excluded`; every item the record
//! gives a Pokémon of the other side is compared with its true item; and the units that show the check was
//! reached (Mega Evolutions, called moves, item lines by cause, ...) are counted from the lines.

use super::{excluded, item_cause, items_free, ItemCause, Miss};
use crate::follow::{ItemState, MonRecord, Step};
use crate::line::{Line, TagKind};
use cg_engine::sim::data::*;
use cg_engine::sim::MonSpec;
use std::collections::BTreeMap;

/// The coverage units with their minimums (a unit below its minimum is answered by a coverage team).
pub const COVERAGE: [(&str, usize); 18] = [
    ("Mega Evolutions", 50),
    ("decisions with items free", 100),
    ("transformed Pokémon", 5),
    ("called moves (Sleep Talk, Copycat, Metronome, Me First, Dancer)", 50),
    ("cant lines that name a move", 20),
    ("ability changes", 20),
    ("Shell Bell heals", 20),
    ("Pickpocket item lines", 5),
    ("Magician item lines", 5),
    ("Pickup item lines", 5),
    ("Harvest item lines", 5),
    ("Symbiosis gifts", 5),
    ("item moves called by another move", 5),
    ("Knock Off item lines", 20),
    ("Thief or Covet item lines", 5),
    ("Fling item lines", 5),
    ("Recycle item lines", 5),
    ("Rocky Helmet damage", 20),
];

const CALLERS: [&str; 5] = ["move: Sleep Talk", "move: Copycat", "move: Metronome", "move: Me First", "ability: Dancer"];
const TAKERS: [&str; 5] = ["move: Trick", "move: Switcheroo", "move: Bestow", "move: Thief", "move: Covet"];

#[derive(Clone, Debug, Default)]
/// The counts of the reveal check, summed over games.
pub struct RevealCounts {
    pub games: usize,
    /// Games not checked: a roster not of six, or no step.
    pub games_skipped: usize,
    /// Asked decisions of one seat (decision and observer).
    pub decisions: usize,
    /// Members of the other side checked at those decisions (decision, observer, member).
    pub members: usize,
    /// Members not checked: the record's species is not the sheet's (must be 0).
    pub species_differ: usize,
    /// true builds excluded, by kind (must be 0)
    pub excluded: BTreeMap<Miss, usize>,
    /// Items the record gives a Pokémon of the other side, checked against its true item.
    pub items_checked: usize,
    /// Of them not its true item while no item line moved an item, by where the record has it (must be 0).
    pub items_wrong: BTreeMap<String, usize>,
    /// Of them not its true item after an item line moved an item (reported).
    pub items_wrong_moved: BTreeMap<String, usize>,
    /// Item lines whose cause is not on the reader's table, by kind and cause (each a finding).
    pub unlisted: BTreeMap<String, usize>,
    /// Item lines by kind and cause (reported).
    pub item_causes: BTreeMap<String, usize>,
    pub coverage: BTreeMap<&'static str, usize>,
    /// The failing units, a few per kind.
    pub examples: BTreeMap<String, Vec<String>>,
}

impl RevealCounts {
    /// Adds another tally's counts, keeping at most `max_ex` examples per key.
    pub fn merge(&mut self, o: RevealCounts, max_ex: usize) {
        self.games += o.games;
        self.games_skipped += o.games_skipped;
        self.decisions += o.decisions;
        self.members += o.members;
        self.species_differ += o.species_differ;
        self.items_checked += o.items_checked;
        for (k, v) in o.excluded {
            *self.excluded.entry(k).or_default() += v;
        }
        for (k, v) in o.items_wrong {
            *self.items_wrong.entry(k).or_default() += v;
        }
        for (k, v) in o.items_wrong_moved {
            *self.items_wrong_moved.entry(k).or_default() += v;
        }
        for (k, v) in o.unlisted {
            *self.unlisted.entry(k).or_default() += v;
        }
        for (k, v) in o.item_causes {
            *self.item_causes.entry(k).or_default() += v;
        }
        for (k, v) in o.coverage {
            *self.coverage.entry(k).or_default() += v;
        }
        // the first examples by text, whatever the order of merging
        for (k, v) in o.examples {
            let e = self.examples.entry(k).or_default();
            e.extend(v);
            e.sort();
            e.truncate(max_ex);
        }
    }

    /// True builds excluded, items given to a Pokémon that does not hold them, and members left unchecked
    /// because the record's species is not the sheet's: must be 0.
    pub fn failures(&self) -> usize {
        self.excluded.values().sum::<usize>() + self.items_wrong.values().sum::<usize>() + self.species_differ
    }

    fn example(&mut self, key: String, text: String, max_ex: usize) {
        let e = self.examples.entry(key).or_default();
        if e.len() < max_ex {
            e.push(text);
        }
    }
}

fn names(ms: &[MoveId]) -> String {
    ms.iter().map(|m| m.data().name).collect::<Vec<_>>().join(", ")
}

/// What a failing member shows and what its build holds, for the kind it failed on.
fn detail(m: &MonRecord, c: &MonSpec, k: Miss) -> String {
    let mv = &c.moves[..(c.nmoves as usize).min(4)];
    match k {
        Miss::Move => {
            let out: Vec<MoveId> = m.shown.moves.iter().copied().filter(|x| !mv.contains(x)).collect();
            format!("shown moves not in the build: {}; build moves {}", names(&out), names(mv))
        }
        Miss::MegaStone => format!("form {} build item {}", m.form.data().name, c.item.data().name),
        Miss::Item => format!("record item {:?} cause item {:?}; build item {}", m.item, m.shown.item_cause.map(|i| i.data().name), c.item.data().name),
        Miss::Ability => format!("shown ability {:?}; build ability {}", m.shown.ability.map(|a| a.data().name), c.ability.data().name),
    }
}

/// The reveal check of one followed game: `steps` as the Follower gave them, `lines` the game's lines,
/// `teams` the true rosters of six in roster order, `picks` the true brought members (roster indices).
pub fn game(steps: &[Step], lines: &[Line], teams: [&[MonSpec]; 2], picks: &[[u8; 4]; 2], label: &str, max_ex: usize) -> RevealCounts {
    let mut c = RevealCounts { games: 1, ..Default::default() };
    let six = |v: &[MonSpec]| -> Option<[MonSpec; 6]> { v.try_into().ok() };
    let (Some(t0), Some(t1)) = (six(teams[0]), six(teams[1])) else {
        c.games_skipped += 1;
        return c;
    };
    let sheets = [t0, t1];
    coverage(lines, &mut c);
    for (k, s) in steps.iter().enumerate() {
        let (Some(dec), Some(rec)) = (&s.decision, &s.record) else { continue };
        for obs in 0..2 {
            if !dec.asked[obs] {
                continue;
            }
            let other = 1 - obs;
            let free = items_free(rec, &sheets[obs], picks[obs], obs);
            c.decisions += 1;
            *c.coverage.entry("decisions with items free").or_default() += free as usize;
            for (r, m) in rec.sides[other].mons.iter().enumerate() {
                let Some(t) = sheets[other].get(r) else { continue };
                // a form shown at preview as its base species (a sheet's Greninja-Bond is a Greninja there)
                let base = |s: SpeciesId| s.data().base_species;
                if m.species != t.species && base(m.species) != base(t.species) {
                    c.species_differ += 1;
                    c.example("species differ".into(), format!("{} decision {} p{} member {}", label, k, other + 1, r), max_ex);
                    continue;
                }
                c.members += 1;
                if let Some(kind) = excluded(m, t, free) {
                    *c.excluded.entry(kind).or_default() += 1;
                    let text = format!("{} decision {} observer p{} member p{} {} ({}): {}", label, k, obs + 1, other + 1, r, m.species.data().name, detail(m, t, kind));
                    c.example(format!("excluded {}", kind.name()), text, max_ex);
                }
                // every item the record gives it, against its true item
                let mut given: Vec<(&str, ItemId)> = Vec::new();
                match m.item {
                    ItemState::Held(i) => given.push(("held", i)),
                    ItemState::Gone(i) => given.push(("gone", i)),
                    ItemState::Unknown => {}
                }
                if let Some(i) = m.shown.item_cause {
                    given.push(("cause tag", i));
                }
                for (src, i) in given {
                    c.items_checked += 1;
                    if i == t.item {
                        continue;
                    }
                    let key = format!("{} {}", src, i.data().name);
                    if rec.items_moved {
                        *c.items_wrong_moved.entry(key).or_default() += 1;
                    } else {
                        let text = format!("{} decision {} observer p{} member p{} {} ({}): {} {}; build item {}", label, k, obs + 1, other + 1, r, m.species.data().name, src, i.data().name, t.item.data().name);
                        c.example(format!("item given wrongly {}", src), text, max_ex);
                        *c.items_wrong.entry(key).or_default() += 1;
                    }
                }
            }
        }
    }
    if steps.iter().all(|s| s.record.is_none()) {
        c.games_skipped += 1;
    }
    c
}

/// The units the lines reach, and the item lines by cause.
fn coverage(lines: &[Line], c: &mut RevealCounts) {
    let add = |c: &mut RevealCounts, k: &'static str| *c.coverage.entry(k).or_default() += 1;
    // the last move line: its user and whether another move or ability called it
    let mut last: Option<(crate::line::Ident, bool)> = None;
    for l in lines {
        match l {
            Line::Mega { .. } => add(c, "Mega Evolutions"),
            Line::Transform { .. } => add(c, "transformed Pokémon"),
            Line::Move { user, tags, .. } => {
                let called = tags.from().map_or(false, |f| CALLERS.contains(&f));
                if called {
                    add(c, "called moves (Sleep Talk, Copycat, Metronome, Me First, Dancer)");
                }
                last = Some((user.clone(), called));
            }
            Line::Cant { args, .. } if args.first().map_or(false, |a| !a.is_empty()) => add(c, "cant lines that name a move"),
            Line::Ability(e) => {
                let from = e.args.first().filter(|a| a.as_str() != "boost" && !a.is_empty()).is_some();
                if from || e.tags.from().is_some() {
                    add(c, "ability changes");
                }
            }
            Line::Activate(e) if e.effect == "Skill Swap" || e.effect == "move: Skill Swap" => add(c, "ability changes"),
            Line::Activate(e) if e.effect == "ability: Symbiosis" => {
                add(c, "Symbiosis gifts");
                *c.item_causes.entry("-activate ability: Symbiosis".into()).or_default() += 1;
            }
            Line::Heal(h) if h.tags.from() == Some("item: Shell Bell") => add(c, "Shell Bell heals"),
            Line::Damage(h) if h.tags.from() == Some("item: Rocky Helmet") => add(c, "Rocky Helmet damage"),
            Line::Item(e) | Line::EndItem(e) => {
                let kind = if matches!(l, Line::Item(_)) { "-item" } else { "-enditem" };
                let from = e.tags.from();
                let cause = match from {
                    Some(f) => f.to_string(),
                    None if e.tags.has(&TagKind::Eat) => "(eaten)".into(),
                    None => "(none)".into(),
                };
                *c.item_causes.entry(format!("{} {}", kind, cause)).or_default() += 1;
                // the reader's table, over every line of the game (the last lines come after the last record)
                if item_cause(kind == "-item", from) == ItemCause::Unlisted {
                    *c.unlisted.entry(format!("{} {}", kind, from.unwrap_or(""))).or_default() += 1;
                }
                match (kind, from) {
                    ("-item", Some("ability: Pickpocket")) => add(c, "Pickpocket item lines"),
                    ("-item", Some("ability: Magician")) => add(c, "Magician item lines"),
                    ("-item", Some("ability: Pickup")) => add(c, "Pickup item lines"),
                    ("-item", Some("ability: Harvest")) => add(c, "Harvest item lines"),
                    ("-item", Some("move: Recycle")) => add(c, "Recycle item lines"),
                    ("-enditem", Some("move: Knock Off")) => add(c, "Knock Off item lines"),
                    ("-enditem", Some("move: Fling")) => add(c, "Fling item lines"),
                    _ => {}
                }
                if kind == "-item" && matches!(from, Some("move: Thief" | "move: Covet")) {
                    add(c, "Thief or Covet item lines");
                }
                // the receiving line of a move that moves items, whose move line was called
                if kind == "-item" && from.map_or(false, |f| TAKERS.contains(&f)) && last.as_ref().map_or(false, |x| x.1) {
                    add(c, "item moves called by another move");
                }
            }
            _ => {}
        }
    }
}

/// The section's lines (to print) and its count that must be 0. `min_games` is the run's minimum of games
/// (0: none).
pub fn report(c: &RevealCounts, min_games: usize) -> (Vec<String>, usize) {
    let mut out = Vec::new();
    let games_ok = c.games >= min_games;
    out.push(format!(
        "REVEALS games {} (minimum {}{}) not checked {}; asked decisions of one seat {}; members of the other side checked {}; members whose record species is not the sheet's {} (must be 0)",
        c.games,
        min_games,
        if games_ok { "" } else { ", below" },
        c.games_skipped,
        c.decisions,
        c.members,
        c.species_differ
    ));
    let total: usize = c.excluded.values().sum();
    out.push(format!("REVEALS true builds excluded {} (must be 0), by kind:", total));
    for k in Miss::ALL {
        out.push(format!("  {:40} {}", k.name(), c.excluded.get(&k).copied().unwrap_or(0)));
    }
    let wrong: usize = c.items_wrong.values().sum();
    let moved: usize = c.items_wrong_moved.values().sum();
    out.push(format!(
        "REVEALS items the record gives a Pokémon of the other side {}; not its true item with no item moved {} (must be 0); after an item moved {} (reported)",
        c.items_checked, wrong, moved
    ));
    for (k, n) in &c.items_wrong {
        out.push(format!("  wrong {:60} {}", k, n));
    }
    for (k, n) in &c.items_wrong_moved {
        out.push(format!("  after a move {:53} {}", k, n));
    }
    let unlisted: usize = c.unlisted.values().sum();
    out.push(format!("REVEALS item lines whose cause is not on the reader's table {} (each a finding)", unlisted));
    for (k, n) in &c.unlisted {
        out.push(format!("  {:60} {}", k, n));
    }
    out.push("REVEALS item lines by kind and cause:".into());
    for (k, n) in &c.item_causes {
        out.push(format!("  {:60} {}", k, n));
    }
    out.push("REVEALS coverage units against their minimums:".into());
    for (k, min) in COVERAGE {
        let n = c.coverage.get(k).copied().unwrap_or(0);
        out.push(format!("  {:70} {:8} minimum {:4}{}", k, n, min, if n < min { "  below" } else { "" }));
    }
    for (k, v) in &c.examples {
        for x in v {
            out.push(format!("REVEALS example {}: {}", k, x));
        }
    }
    let bad = c.failures();
    out.push(format!("REVEALS failures {} (must be 0)", bad));
    (out, bad)
}
