//! Checks of the guessed versions of a hidden doubles side.
//!
//! Usage: `doubles_versions_check --section {guess|reveals|draw|fours|slots|figures|all}
//! --source {engine|set} [--games N] [--seed S] [--teams FILE ...] [--set DIR] [--builds FILE]
//! [--brings FILE] [--versions 8,16,32] [--threads T] [--max-seconds 540] [--ruleset NAME|FILE]
//! [--examples N]`
//!
//! With `--source engine` the checks run on engine games: random legal games on the team files
//! given, each written as a public log, read back and followed, with the true sheets and the true
//! four kept for comparison. A "version" is one guess of the hidden side (its four and six builds)
//! with a weight; V is the number of versions asked for (`--versions`).
//!
//! - REVEALS: at every asked decision the true build of each member of the other side passes the
//!   reveal test, and every item the record gives a member is its true item while no item has moved
//!   (`ingest::reveal::check`).
//! - GUESS: the true six given as the guess build the same State as the full sheets. Three wrong
//!   guesses, with alternatives legal under the ruleset, differ from the full-sheet State only on
//!   their approved paths and show every changed build field (`ingest::guess::check`).
//! - DRAW: the versions at every decision and every V. The checks are determinism (a record rebuilt
//!   from the lines gives the same versions), stability between decisions with the same members
//!   seen, Item Clause, the guessed side's checks, the ruleset's faults, the weights (each version's
//!   weight is its four's weight over the four's number of versions), the allocation of versions to
//!   fours, a different key giving a different draw, the items the fill may not give, and soundness
//!   (no drawn build that the reveals exclude). Two runs at different thread counts print the same
//!   lines apart from the threads line, because every game depends only on the seed and the game's
//!   number. A shown Mega Stone that counts toward Item Clause while items may have changed hands
//!   occurs on a clean set and not on engine games, so only the set run and the unit tests can show
//!   Item Clause failing.
//! - FOURS, SLOTS and FIGURES, `--section all`, and REVEALS and DRAW on a clean set
//!   (`--source set`) are in the module `more`.
//!
//! Exit 0 when every count that must be 0 is 0 and every unit count reaches its minimum, 1
//! otherwise, and 2 on bad arguments, a section or source that is not built, or a run stopped by
//! `--max-seconds` (checked between games; at most 600).

use cg_engine::sim::data::*;
use cg_engine::sim::doubles::{PosChoice, PosKind};
use cg_engine::sim::log::Row;
use cg_engine::sim::options::Kind as OptKind;
use cg_engine::sim::state::{State, MAX_ACTIVE};
use cg_engine::sim::{MonSpec, Seeded};
use env::complete::BuildKind;
use env::doubles::versions::draw::{clause_items, same_six, shown_items, stability, versions, Opts, Stability, Version, VersionsIn};
use env::doubles::versions::fours::{Brings, FourOpts, Fours};
use env::doubles::versions::legal::{item_legal_in, Legal};
use env::ruleset::{Ruleset, DEFAULT_DOUBLES};
use env::sets::BuildTable;
use env::teams::mix;
use ingest::follow::{is_illusion_user, Follower, Step};
use ingest::guess::check::{Alternatives, GuessCounts, Variant};
use ingest::guess::{check_guess, Guess};
use ingest::line::{parse, Line};
use ingest::picks::{infer_given, refusal, Picks};
use ingest::reveal::check::RevealCounts;
use ingest::reveal::{excluded, items_free, mega_stone_of, ITEM_ABILITIES, ITEM_MOVES};
use ingest::write::{HpMode, Writer};
use players::doubles::layout::{pos_choice, pos_mask};
use players::Rng;
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[path = "doubles_versions_check/more.rs"]
mod more;

/// The usage line printed with every argument error.
const USAGE: &str = "usage: doubles_versions_check --section {guess|reveals|draw|fours|slots|figures|all} --source {engine|set} [--games N] [--seed S] [--teams FILE]... [--set DIR] [--builds FILE] [--brings FILE] [--versions 8,16,32] [--threads T] [--max-seconds 540] [--ruleset NAME|FILE] [--examples N]";

/// Steps of one engine game before it is cut.
const STEP_CAP: usize = 400;
/// Games that REVEALS needs for a pass.
const REVEALS_MIN_GAMES: usize = 500;
/// Asked decisions of one seat that GUESS needs for a pass.
const GUESS_MIN_DECISIONS: usize = 5_000;
/// Asked decisions of one seat that DRAW needs for a pass at `v` versions.
fn draw_minimum(v: usize) -> usize {
    match v {
        0..=8 => 5_000,
        9..=16 => 2_500,
        _ => 1_000,
    }
}

/// The approved lists of the wrong guesses. Per variant: the State paths that may differ on the
/// guessed side (or on no side), and those that may differ on the observer's own side.
const ALLOWED: [(Variant, &[&str], &[&str]); 3] = [
    (
        Variant::A,
        &["mon.attacked.damage", "mon.base_maxhp", "mon.evs", "mon.hp", "mon.hurt_this_turn", "mon.last_damage", "mon.maxhp", "mon.nature", "mon.speed", "mon.stats", "pos.slot_conds.data", "vol.hp"],
        &["mon.last_damage", "mon.speed", "mon.stats"],
    ),
    (
        Variant::B,
        &[
            "ab_union",
            "mon.base_moves.id",
            "mon.base_moves.max_pp",
            "mon.base_moves.pp",
            "mon.moves.disabled",
            "mon.moves.disabled_hidden",
            "mon.moves.id",
            "mon.moves.max_pp",
            "mon.moves.pp",
            "mon.moves.used",
            "options",
        ],
        &["mon.moves.disabled", "mon.moves.disabled_hidden", "options", "mon.moves.id", "mon.moves.pp", "mon.moves.used"],
    ),
    (
        Variant::C,
        &[
            "ab_union",
            "active_uid",
            "field.terrain.duration",
            "field.weather.duration",
            "it_union",
            "no_holder_fx",
            "mon.ab_count",
            "mon.ab_data",
            "mon.ab_flags",
            "mon.ab_order",
            "mon.ability",
            "mon.base_ability",
            "mon.can_mega",
            "mon.item",
            "mon.item_order",
            "mon.last_move_tloc",
            "mon.last_move_used_type",
            "mon.moves.disabled",
            "mon.moves.disabled_hidden",
            "mon.moves.pp",
            "mon.moves.used",
            "mon.speed",
            "mon.status_time",
            "mon.trap_hidden",
            "mon.trapped",
            "options",
            "pos.volatiles",
            "side.conds.duration",
            "side.conds.order",
            "vol.data",
        ],
        &["mon.ab_order", "mon.ability", "mon.base_moves.pp", "mon.item_order", "mon.last_move_tloc", "mon.moves.pp", "mon.speed", "options", "pos.volatiles", "side.conds.order", "vol.data"],
    ),
];

/// Whether a differing path of the guess check (`field, guessed side`, `field, own side` or
/// `field`) is on the variant's approved list.
fn allowed(v: Variant, path: &str) -> bool {
    let (_, guessed, own) = ALLOWED.iter().find(|x| x.0 == v).expect("every variant has a list");
    match path.strip_suffix(", own side") {
        Some(f) => own.contains(&f),
        None => guessed.contains(&path.strip_suffix(", guessed side").unwrap_or(path)),
    }
}

/// Prints `msg` and the usage line to stderr and exits with code 2.
fn fail(msg: &str) -> ! {
    eprintln!("{}\n{}", msg, USAGE);
    std::process::exit(2);
}

/// The section to run. `--section all` has no variant: `more::all` runs it before the arguments are
/// parsed here.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Guess,
    Reveals,
    Draw,
    Fours,
    Slots,
    Figures,
}

/// The parsed command line.
struct Args {
    section: Section,
    /// The set folder of `--source set`; None for `--source engine`.
    set: Option<String>,
    /// FOURS: the reference file of `check_fours.py` (`--reference`).
    reference: Option<String>,
    /// Engine games to play (default 1000).
    games: usize,
    seed: u64,
    /// Team files; each is a JSON list of teams.
    teams: Vec<String>,
    /// The builds table file (`--builds`).
    builds: Option<String>,
    /// The bring counts file (`--brings`).
    brings: Option<String>,
    /// The values of V to check, each above 0 (default 8, 16, 32).
    versions: Vec<usize>,
    threads: usize,
    /// Time limit of the run in seconds, at most 600 (default 540).
    max_seconds: u64,
    /// A built-in ruleset name or a ruleset file (default: the built-in doubles ruleset).
    ruleset: String,
    /// Examples kept and printed per kind of finding (default 3).
    examples: usize,
}

/// Parses the command line. A bad argument, or a section or source that is not built, exits with
/// code 2.
fn args() -> Args {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mut section: Option<String> = None;
    let mut source: Option<String> = None;
    let mut out = Args {
        section: Section::Draw,
        set: None,
        reference: None,
        games: 1_000,
        seed: 1,
        teams: Vec::new(),
        builds: None,
        brings: None,
        versions: vec![8, 16, 32],
        threads: std::thread::available_parallelism().map_or(4, |n| n.get()),
        max_seconds: 540,
        ruleset: DEFAULT_DOUBLES.to_string(),
        examples: 3,
    };
    let mut set: Option<String> = None;
    let mut i = 0;
    while i < a.len() {
        let flag = a[i].as_str();
        let Some(v) = a.get(i + 1).cloned() else { fail(&format!("{} needs a value", flag)) };
        let num = |v: &str| -> u64 { v.parse().unwrap_or_else(|_| fail(&format!("{} needs a number, not {:?}", flag, v))) };
        match flag {
            "--section" => section = Some(v),
            "--source" => source = Some(v),
            "--games" => out.games = num(&v) as usize,
            "--seed" => out.seed = num(&v),
            "--teams" => out.teams.push(v),
            "--set" => set = Some(v),
            "--builds" => out.builds = Some(v),
            "--brings" => out.brings = Some(v),
            "--versions" => out.versions = v.split(',').map(|x| num(x.trim()) as usize).collect(),
            "--threads" => out.threads = num(&v).max(1) as usize,
            "--max-seconds" => out.max_seconds = num(&v),
            "--ruleset" => out.ruleset = v,
            "--examples" => out.examples = num(&v) as usize,
            "--reference" => out.reference = Some(v),
            _ => fail(&format!("unknown argument {}", flag)),
        }
        i += 2;
    }
    let Some(section) = section else { fail("no --section given") };
    out.section = match section.as_str() {
        "guess" => Section::Guess,
        "reveals" => Section::Reveals,
        "draw" => Section::Draw,
        "fours" => Section::Fours,
        "slots" => Section::Slots,
        "figures" => Section::Figures,
        "all" => {
            println!("SECTION {}: not built yet", section.to_uppercase());
            std::process::exit(2);
        }
        s => fail(&format!("unknown section {}", s)),
    };
    match source.as_deref() {
        Some("engine") => {}
        Some("set") => {
            let Some(dir) = set else { fail("--source set needs --set DIR") };
            if out.section == Section::Guess {
                fail("--section guess runs on engine games only");
            }
            out.set = Some(dir);
        }
        Some(s) => fail(&format!("unknown source {}", s)),
        None => fail("no --source given"),
    }
    if out.teams.is_empty() && out.set.is_none() {
        fail("--source engine needs --teams FILE");
    }
    if matches!(out.section, Section::Fours | Section::Slots | Section::Figures) && (out.builds.is_none() || out.brings.is_none()) {
        fail("--section fours, slots and figures need --builds FILE and --brings FILE");
    }
    if out.max_seconds > 600 {
        fail("--max-seconds is at most 600");
    }
    if out.section == Section::Draw && (out.builds.is_none() || out.brings.is_none()) {
        fail("--section draw needs --builds FILE and --brings FILE");
    }
    if out.versions.is_empty() || out.versions.contains(&0) {
        fail("--versions needs numbers above 0");
    }
    out
}

/// Reads the teams of six from the team files (each a list of teams, each team a list of sets).
/// Returns them with the number of entries that are not a team of six readable sets.
fn load(paths: &[String]) -> (Vec<Vec<MonSpec>>, usize) {
    let (mut ok, mut bad) = (Vec::new(), 0);
    for path in paths {
        let text = std::fs::read_to_string(path).unwrap_or_else(|e| fail(&format!("{}: {}", path, e)));
        let json = rig::json::Json::parse(&text).unwrap_or_else(|e| fail(&format!("{}: {}", path, e)));
        let Some(list) = json.as_arr() else { fail(&format!("{}: not a list of teams", path)) };
        for t in list {
            let sets: Option<Vec<_>> = t.as_arr().and_then(|a| a.iter().map(|s| rig::newsim::mon_spec(s).ok()).collect());
            match sets {
                Some(v) if v.len() == 6 => ok.push(v),
                _ => bad += 1,
            }
        }
    }
    (ok, bad)
}

/// Game `k`'s two team indices, picks (roster indices in brought order, leads first) and game
/// seed. They depend only on the run's seed and `k`.
fn game_of(seed: u64, k: usize, nteams: usize) -> (usize, usize, [[u8; 4]; 2], u64) {
    let mut rng = Rng::new(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (k as u64).wrapping_mul(0xd1b5_4a32_d192_ed03));
    let (a, b) = (rng.below(nteams), rng.below(nteams));
    let mut picks = [[0u8; 4]; 2];
    for p in picks.iter_mut() {
        let mut r: [u8; 6] = [0, 1, 2, 3, 4, 5];
        for i in 0..4 {
            let j = i + rng.below(6 - i);
            r.swap(i, j);
        }
        p.copy_from_slice(&r[..4]);
    }
    (a, b, picks, rng.next_u64())
}

/// Uniform random legal choices for the sides asked, drawn for the left position first. None when
/// a position has no legal choice.
fn random_choices(st: &State, asked: [bool; 2], rng: &mut Rng) -> Option<[Option<[PosChoice; MAX_ACTIVE]>; 2]> {
    let opts = st.doubles_options();
    let mut out = [None; 2];
    for side in 0..2 {
        if !asked[side] {
            continue;
        }
        let o = &opts[side];
        let mut cs = [PosChoice::Pass; MAX_ACTIVE];
        for pos in 0..MAX_ACTIVE {
            let later = (pos + 1..MAX_ACTIVE).filter(|&p| o.pos[p].kind == PosKind::Switch).count();
            let m = pos_mask(&o.pos[pos], o.kind, o.need, &cs[..pos], later);
            let legal: Vec<u16> = (0..m.len()).filter(|&a| m[a]).map(|a| a as u16).collect();
            if legal.is_empty() {
                return None;
            }
            cs[pos] = pos_choice(&o.pos[pos], legal[rng.below(legal.len())])?;
        }
        out[side] = Some(cs);
    }
    Some(out)
}

/// One engine game read back: its lines, the picks read from them and the Follower's steps.
struct Game {
    lines: Vec<Line>,
    read: [Picks; 2],
    steps: Vec<Step>,
}

/// Plays one game with uniform random legal choices, writes it as a public log, reads it back and
/// follows it. Err gives the reason the game is left out of the counts.
fn play(teams: [&[MonSpec]; 2], picks: [[u8; 4]; 2], seed: u64) -> Result<Game, String> {
    if teams.iter().any(|t| t.iter().any(|s| is_illusion_user(s.species))) {
        return Err("an Illusion user on a roster (refused by the reader)".into());
    }
    let mut o = Seeded::new(seed);
    let mut rng = Rng::new(seed ^ 0x5851_f42d_4c95_7f2d);
    let mut rows: Vec<Row> = Vec::new();
    let mut st = State::start_doubles(teams, picks, &mut o, Some(&mut rows)).map_err(|_| "the engine refused the start".to_string())?;
    let mut w = Writer::new(teams, picks, HpMode::Public);
    let mut text: Vec<String> = w.start(&st, &rows).iter().map(|l| l.to_string()).collect();
    let mut n = 0;
    while !st.ended {
        let opts = st.doubles_options();
        let asked = [0, 1].map(|i| matches!(opts[i].kind, OptKind::Turn | OptKind::Replace));
        if n >= STEP_CAP {
            break;
        }
        let chosen = random_choices(&st, asked, &mut rng).ok_or_else(|| "a position with no legal choice".to_string())?;
        rows.clear();
        st.step_doubles(chosen, &mut o, Some(&mut rows)).map_err(|_| "the engine refused a step".to_string())?;
        text.extend(w.step(&chosen, &rows, &st).iter().map(|l| l.to_string()));
        n += 1;
    }
    let mut lines = Vec::with_capacity(text.len());
    for t in &text {
        lines.push(parse(t).map_err(|_| "a written line does not parse".to_string())?);
    }
    if let Some(r) = refusal(&lines) {
        return Err(format!("refused by the reader: {}", r.text()));
    }
    let read = infer_given(&lines, Some(&picks)).map_err(|r| format!("picks not read: {}", r.text()))?;
    let steps = follow(&lines, &read)?;
    Ok(Game { lines, read, steps })
}

/// Runs the Follower over the lines as played, with the picks read, and returns its steps.
fn follow(lines: &[Line], read: &[Picks; 2]) -> Result<Vec<Step>, String> {
    let mut f = Follower::new_mirrored([read[0].order, read[1].order], [read[0].mirror, read[1].mirror]);
    for l in lines {
        f.feed(l).map_err(|s| format!("the Follower stopped: {:?}", std::mem::discriminant(&s)))?;
    }
    f.finish().map_err(|_| "the Follower stopped at the end".to_string())?;
    Ok(f.take_steps())
}

/// Alternatives legal under the ruleset for the wrong guesses: learnable moves, legal items other
/// than Mega Stones, and the species' abilities that the ruleset allows.
struct RuleAlt<'a> {
    legal: &'a Legal<'a>,
}

impl Alternatives for RuleAlt<'_> {
    fn moves(&self, b: &MonSpec) -> Vec<MoveId> {
        self.legal.learnable(b.species).to_vec()
    }
    fn items(&self, b: &MonSpec) -> Vec<ItemId> {
        (1..ITEMS.len()).map(|i| ItemId(i as u16)).filter(|&i| item_legal_in(self.legal.rs, b.species, i) && i.data().mega_stone.is_empty()).collect()
    }
    fn abilities(&self, b: &MonSpec) -> Vec<AbilityId> {
        b.species.data().abilities.iter().copied().filter(|a| a.0 != 0 && self.legal.rs.abilities.has(a.0 as usize)).collect()
    }
}

/// DRAW's counts at one V.
#[derive(Clone, Debug, Default)]
struct DrawV {
    /// Asked decisions of one seat.
    decisions: usize,
    /// Versions drawn over those decisions.
    versions: usize,
    /// Decisions at which the draw refused, by its error text.
    errors: BTreeMap<String, usize>,
    /// Decisions whose versions differ on the record rebuilt from the lines.
    nondeterministic: usize,
    /// The stability counts between an observer's successive decisions with the same members seen.
    stab: Stability,
    /// Builds that changed after items became free, by roster index.
    free_by_member: [usize; 6],
    /// The same builds, by the reason items may have changed hands (`free_cause`).
    free_by_cause: BTreeMap<&'static str, usize>,
    /// Between decisions whose members seen differ: (four, draw) pairs present at both.
    e_pairs: usize,
    /// Of those pairs, the ones with the same six builds.
    e_same: usize,
    /// Versions with an item on more holders than Item Clause allows, the record not showing it on
    /// all of them.
    clause_twice: usize,
    /// The same, with the record showing the item on every holder.
    clause_shown: usize,
    /// Versions that keep a build over Item Clause's limit because nothing else was left.
    clause_broken: usize,
    /// Versions that the guessed side's check rejects.
    rejected: usize,
    /// Builds with a fault against the record or the ruleset, by kind.
    problems: BTreeMap<String, usize>,
    /// Decisions whose weights are not all positive or do not sum to 1 within 1e-12.
    weight_bad: usize,
    /// Versions whose weight times their four's number of versions is not the four's weight.
    weight_four_bad: usize,
    /// Candidate fours with no version.
    four_missing: usize,
    /// Decisions whose allocation of versions to fours is not the largest-remainder one.
    alloc_bad: usize,
    /// Decisions drawn again under another key.
    other_key: usize,
    /// Of those decisions, the ones whose builds differ under the other key.
    other_key_differ: usize,
    /// Builds that the fill or Item Clause gave an item it may not give: a Choice item or Assault
    /// Vest without four damaging moves, or a Mega Stone that is not shown.
    fill_item_bad: usize,
    /// Builds checked by the ruleset's own team check.
    team_checked: usize,
    /// Problems of that check that are not about what the record shows, by kind.
    team_refused: BTreeMap<String, usize>,
    /// Problems of that check about a move or item the record shows on the member.
    team_shown: usize,
    /// Drawn builds that the reveals exclude, by the excluding reveal.
    unsound: BTreeMap<&'static str, usize>,
    /// Builds by how they were made (`BuildKind`).
    kinds: BTreeMap<&'static str, usize>,
    /// Builds completed by the fill.
    topped: usize,
    /// Builds whose item Item Clause replaced.
    replaced: usize,
}

impl DrawV {
    /// Adds the counts of `o`.
    fn merge(&mut self, o: &DrawV) {
        self.decisions += o.decisions;
        self.versions += o.versions;
        for (k, v) in &o.errors {
            *self.errors.entry(k.clone()).or_default() += v;
        }
        self.nondeterministic += o.nondeterministic;
        self.stab.merge(&o.stab);
        for i in 0..6 {
            self.free_by_member[i] += o.free_by_member[i];
        }
        for (k, v) in &o.free_by_cause {
            *self.free_by_cause.entry(k).or_default() += v;
        }
        self.e_pairs += o.e_pairs;
        self.e_same += o.e_same;
        self.clause_twice += o.clause_twice;
        self.clause_shown += o.clause_shown;
        self.clause_broken += o.clause_broken;
        self.rejected += o.rejected;
        for (k, v) in &o.problems {
            *self.problems.entry(k.clone()).or_default() += v;
        }
        self.weight_bad += o.weight_bad;
        self.weight_four_bad += o.weight_four_bad;
        self.four_missing += o.four_missing;
        self.alloc_bad += o.alloc_bad;
        self.other_key += o.other_key;
        self.other_key_differ += o.other_key_differ;
        self.fill_item_bad += o.fill_item_bad;
        self.team_checked += o.team_checked;
        for (k, v) in &o.team_refused {
            *self.team_refused.entry(k.clone()).or_default() += v;
        }
        self.team_shown += o.team_shown;
        for (k, v) in &o.unsound {
            *self.unsound.entry(k).or_default() += v;
        }
        for (k, v) in &o.kinds {
            *self.kinds.entry(k).or_default() += v;
        }
        self.topped += o.topped;
        self.replaced += o.replaced;
    }

    /// The sum of the counts that must be 0, plus 1 when decisions were drawn again under another
    /// key and none of them gave other builds.
    fn failures(&self) -> usize {
        self.errors.values().sum::<usize>()
            + self.nondeterministic
            + self.stab.broken
            + self.stab.unmatched
            + self.clause_twice
            + self.rejected
            + self.problems.values().sum::<usize>()
            + self.weight_bad
            + self.weight_four_bad
            + self.four_missing
            + self.alloc_bad
            + self.fill_item_bad
            + self.team_refused.values().sum::<usize>()
            + (self.other_key > 0 && self.other_key_differ == 0) as usize
            + self.unsound.values().sum::<usize>()
    }
}

/// Everything one run counts.
#[derive(Default)]
struct Counts {
    /// Games started, including those left out.
    games: usize,
    /// Games left out, by reason.
    left: BTreeMap<String, usize>,
    reveals: RevealCounts,
    /// Members of the other side (one per decision, observer and member) by what the record shows of
    /// them.
    reveal_kinds: BTreeMap<&'static str, usize>,
    guess: GuessCounts,
    /// DRAW's counts, one entry per value of V, in the order of `--versions`.
    draw: Vec<DrawV>,
    /// Example texts by kind of finding, at most `--examples` each.
    examples: BTreeMap<String, Vec<String>>,
}

impl Counts {
    /// Keeps `text` as an example of `key` unless `max` are already kept.
    fn example(&mut self, key: &str, text: String, max: usize) {
        let e = self.examples.entry(key.to_string()).or_default();
        if e.len() < max {
            e.push(text);
        }
    }
    /// Adds the counts of `o`. The examples of each kind are sorted and cut to `max`.
    fn merge(&mut self, o: Counts, max: usize) {
        self.games += o.games;
        for (k, v) in o.left {
            *self.left.entry(k).or_default() += v;
        }
        self.reveals.merge(o.reveals, max);
        for (k, v) in o.reveal_kinds {
            *self.reveal_kinds.entry(k).or_default() += v;
        }
        self.guess.merge(o.guess, max);
        if self.draw.len() < o.draw.len() {
            self.draw.resize(o.draw.len(), DrawV::default());
        }
        for (a, b) in self.draw.iter_mut().zip(&o.draw) {
            a.merge(b);
        }
        for (k, v) in o.examples {
            let e = self.examples.entry(k).or_default();
            e.extend(v);
            e.sort();
            e.truncate(max);
        }
    }
}

/// What DRAW reads besides the game.
struct DrawCtx<'a> {
    table: &'a BuildTable,
    brings: &'a Brings,
    legal: &'a Legal<'a>,
    /// The values of V to draw at.
    vs: &'a [usize],
    /// The run's seed; the draw key of a decision is mixed from it, the game number and the observer.
    seed: u64,
    /// Examples kept per kind of finding.
    max: usize,
}

/// The reason items may have changed hands at a record, for the observer `obs`.
fn free_cause(rec: &ingest::follow::DBattle, obs: usize) -> &'static str {
    if rec.items_moved {
        return "an item line moved an item";
    }
    let theirs = &rec.sides[1 - obs].mons;
    if theirs.iter().any(|m| m.shown.moves.iter().any(|x| ITEM_MOVES.contains(&x.id())) || m.shown.ability.map_or(false, |a| ITEM_ABILITIES.contains(&a.id()))) {
        return "an item mover shown on their side";
    }
    "an item mover in our own four"
}

/// A build as the JSON of a Showdown set, for the ruleset's own team check.
fn set_json(b: &MonSpec) -> String {
    let moves: Vec<String> = b.moves[..(b.nmoves as usize).min(4)].iter().map(|m| format!("\"{}\"", m.id())).collect();
    let evs: Vec<String> = ["hp", "atk", "def", "spa", "spd", "spe"].iter().zip(b.evs).map(|(k, v)| format!("\"{}\":{}", k, v)).collect();
    let nature = NATURES.get(b.nature as usize).map_or("", |n| n.id);
    format!(r#"{{"species":"{}","item":"{}","ability":"{}","moves":[{}],"nature":"{}","evs":{{{}}}}}"#, b.species.id(), b.item.id(), b.ability.id(), moves.join(","), nature, evs.join(","))
}

/// The fields of a build that the team check reads; the key of its result cache.
type BuildKey = (SpeciesId, ItemId, AbilityId, [MoveId; 4], u8, u8, [u8; 6]);

/// What the ruleset's own team check refuses in one build, as (kind, message) pairs. Warnings and
/// the team size problem are left out. Results are cached per build.
fn team_problems(rs: &Ruleset, b: &MonSpec, cache: &mut HashMap<BuildKey, Vec<(&'static str, String)>>) -> Vec<(&'static str, String)> {
    let key = (b.species, b.item, b.ability, b.moves, b.nmoves, b.nature, b.evs);
    cache
        .entry(key)
        .or_insert_with(|| match env::teams::Json::parse(&format!("[{}]", set_json(b))) {
            Ok(j) => rs.check_team(&j).into_iter().filter(|p| !p.is_warning() && p.kind != "team size").map(|p| (p.kind, p.msg)).collect(),
            Err(e) => vec![("set", e)],
        })
        .clone()
}

/// Whether a problem of the team check is about a move or item that the record shows on the
/// member. Such a problem is the record's word and is not a fault of the draw, as in
/// `Legal::problems_shown`.
fn on_shown(m: &ingest::follow::MonRecord, kind: &str, what: &str) -> bool {
    let last = what.rsplit(' ').next().unwrap_or("");
    match kind {
        "move not legal" | "move not learnable" => m.shown.moves.iter().any(|x| x.id() == last),
        "item not legal" => shown_items(m).iter().chain(mega_stone_of(m).iter()).any(|x| x.id() == last),
        _ => false,
    }
}

/// Runs DRAW's checks on game `k`: for each observer and asked decision, draws the versions at
/// every V and adds to `c.draw`.
fn draw_game(g: &Game, sheets: &[[MonSpec; 6]; 2], picks: &[[u8; 4]; 2], k: usize, cx: &DrawCtx, c: &mut Counts) {
    let again = follow(&g.lines, &g.read).ok();
    let opts = |v: usize| Opts { versions: v, ..Opts::default() };
    let limit = cx.legal.rs.item_clause;
    // Per observer: the previous decision's members seen, its `free` flag and its versions per V.
    let mut prev: [Option<(Vec<u8>, bool, Vec<Vec<Version>>)>; 2] = [None, None];
    let mut ex: Vec<(&'static str, String)> = Vec::new();
    let mut team_cache: HashMap<BuildKey, Vec<(&'static str, String)>> = HashMap::new();
    for (d, s) in g.steps.iter().enumerate() {
        let (Some(dec), Some(rec)) = (&s.decision, &s.record) else { continue };
        let rec2 = again.as_ref().and_then(|a| a.get(d)).and_then(|x| x.record.as_ref());
        for obs in 0..2 {
            if !dec.asked[obs] {
                continue;
            }
            let other = 1 - obs;
            let mons = &rec.sides[other].mons;
            let unit = |what: &str, i: Option<usize>| format!("engine game {} decision {} observer p{}{} kind {}", k, d, obs + 1, i.map_or(String::new(), |i| format!(" member {}", i)), what);
            if mons.len() != 6 {
                *c.draw[0].errors.entry("a hidden side not of six".into()).or_default() += 1;
                continue;
            }
            let roster: [SpeciesId; 6] = std::array::from_fn(|i| mons[i].species);
            let seen: Vec<u8> = (0..6u8).filter(|&i| mons[i as usize].seen).collect();
            let leads = g.read[other].leads;
            let free = items_free(rec, &sheets[obs], picks[obs], obs);
            let key = mix(cx.seed, (k * 2 + obs) as u64);
            let inp = VersionsIn { roster, mons, seen: &seen, leads, free, ruleset: cx.legal.rs };
            let mut now: Vec<Vec<Version>> = Vec::with_capacity(cx.vs.len());
            for (vi, &v) in cx.vs.iter().enumerate() {
                let dv = &mut c.draw[vi];
                dv.decisions += 1;
                let out = match versions(&inp, cx.table, Some(cx.brings), &opts(v), key) {
                    Ok(x) => x,
                    Err(e) => {
                        *dv.errors.entry(e.clone()).or_default() += 1;
                        let u = unit("versions refused", None);
                        ex.push(("versions refused", format!("{}: {}", u, e)));
                        now.push(Vec::new());
                        continue;
                    }
                };
                dv.versions += out.len();
                // Determinism: the same call on the record rebuilt from the lines gives the same
                // versions, weights compared bit for bit.
                let same = rec2.map_or(false, |r2| {
                    let m2 = &r2.sides[other].mons;
                    let inp2 = VersionsIn { mons: m2, free: items_free(r2, &sheets[obs], picks[obs], obs), ..inp };
                    versions(&inp2, cx.table, Some(cx.brings), &opts(v), key).map_or(false, |o2| format!("{:?}", o2) == format!("{:?}", out) && o2.iter().zip(&out).all(|(a, b)| a.weight.to_bits() == b.weight.to_bits()))
                });
                if !same {
                    dv.nondeterministic += 1;
                    ex.push(("not deterministic", unit("not deterministic", None)));
                }
                // Weights and the allocation of versions to the candidate fours.
                let fours = Fours::new(&roster, Some(cx.brings)).and_then(|f| f.candidates(&seen, &leads, &FourOpts::default())).unwrap_or_default();
                let sum: f64 = out.iter().map(|x| x.weight).sum();
                if out.iter().any(|x| !(x.weight > 0.0)) || (sum - 1.0).abs() > 1e-12 {
                    dv.weight_bad += 1;
                    ex.push(("weights", unit("weights", None)));
                }
                let n = fours.len();
                let total = v.max(n);
                // Open: in some version, some member holds a build drawn from the table (exact or
                // matched).
                let is_open = out.iter().any(|x| x.kinds.iter().any(|k| matches!(k, BuildKind::Exact | BuildKind::Matched)));
                let want = by_largest_remainder(&fours.iter().map(|x| x.1).collect::<Vec<_>>(), is_open, total);
                let mut bad_alloc = out.len() != want.iter().sum::<usize>();
                for ((f, w), &k) in fours.iter().zip(&want) {
                    let got = out.iter().filter(|x| x.four == *f).count();
                    if got == 0 {
                        dv.four_missing += 1;
                        ex.push(("a four with no version", unit("a four with no version", None)));
                    }
                    bad_alloc |= got != k;
                    for x in out.iter().filter(|x| x.four == *f) {
                        if !((x.weight * got as f64 - w).abs() <= 1e-12 * w) {
                            dv.weight_four_bad += 1;
                            ex.push(("weight of a version", unit("weight of a version", None)));
                        }
                    }
                }
                if bad_alloc {
                    dv.alloc_bad += 1;
                    ex.push(("allocation", unit("allocation", None)));
                }
                // Another key must give other builds somewhere in the run.
                if let Ok(o2) = versions(&inp, cx.table, Some(cx.brings), &opts(v), mix(key, 1)) {
                    dv.other_key += 1;
                    dv.other_key_differ += (o2.iter().map(|x| x.builds).collect::<Vec<_>>() != out.iter().map(|x| x.builds).collect::<Vec<_>>()) as usize;
                }
                for x in &out {
                    if x.clause_broken {
                        dv.clause_broken += 1;
                    }
                    // Item Clause: no item on more holders than the limit, unless the record shows it
                    // on all of them.
                    if limit > 0 {
                        for i in 0..6 {
                            let it = x.builds[i].item;
                            if it.is_none() || (0..i).any(|j| x.builds[j].item == it) {
                                continue;
                            }
                            let holders: Vec<usize> = (0..6).filter(|&j| x.builds[j].item == it).collect();
                            if holders.len() > limit {
                                if holders.iter().all(|&j| clause_items(&mons[j], false).contains(&it)) {
                                    dv.clause_shown += 1;
                                } else {
                                    dv.clause_twice += 1;
                                    ex.push(("item clause", unit("item clause", Some(i))));
                                }
                            }
                        }
                    }
                    let rej = check_guess(rec, other, &Guess { builds: x.builds }, free);
                    if let Some(r) = rej.first() {
                        dv.rejected += 1;
                        ex.push(("rejected", format!("{} field {}", unit("rejected", Some(r.roster as usize)), r.field.name())));
                    }
                    for i in 0..6 {
                        let b = &x.builds[i];
                        if (x.kinds[i] == BuildKind::Generated || x.replaced[i].is_some()) && !shown_items(&mons[i]).contains(&b.item) {
                            let damaging = b.nmoves >= 4 && b.moves[..4].iter().all(|m| m.data().category != Category::Status);
                            let choice = (b.item.data().is_choice || b.item == items::ASSAULTVEST) && !damaging;
                            let stone = !b.item.data().mega_stone.is_empty() && mega_stone_of(&mons[i]) != Some(b.item);
                            if choice || stone {
                                dv.fill_item_bad += 1;
                                ex.push(("item the fill may not give", unit("item the fill may not give", Some(i))));
                            }
                        }
                        *dv.kinds.entry(x.kinds[i].name()).or_default() += 1;
                        dv.topped += x.topped[i] as usize;
                        dv.replaced += x.replaced[i].is_some() as usize;
                        if let Some(p) = cx.legal.problems_shown(&mons[i], &x.builds[i], free).first() {
                            let kind = p.split_once(": ").map_or(p.as_str(), |x| x.1).to_string();
                            ex.push(("ruleset fault", format!("{}: {}", unit("ruleset fault", Some(i)), kind)));
                            *dv.problems.entry(kind).or_default() += 1;
                        }
                        // The ruleset's own team check on the build.
                        dv.team_checked += 1;
                        for (kind, what) in team_problems(cx.legal.rs, &x.builds[i], &mut team_cache) {
                            if on_shown(&mons[i], kind, &what) {
                                dv.team_shown += 1;
                            } else {
                                *dv.team_refused.entry(kind.to_string()).or_default() += 1;
                                ex.push(("team check", unit(&format!("team check refuses: {}", kind), Some(i))));
                            }
                        }
                        if let Some(e) = excluded(&mons[i], &x.builds[i], free) {
                            *dv.unsound.entry(e.name()).or_default() += 1;
                            ex.push(("drawn build excluded", unit(&format!("drawn build excluded by {}", e.name()), Some(i))));
                        }
                    }
                }
                now.push(out);
            }
            // Stability against this observer's previous decision.
            if let Some((pseen, pfree, pv)) = &prev[obs] {
                for vi in 0..cx.vs.len() {
                    let (a, b) = (&pv[vi], &now[vi]);
                    if a.is_empty() || b.is_empty() {
                        continue;
                    }
                    let dv = &mut c.draw[vi];
                    if *pseen == seen {
                        let (st, bad, by_free) = stability(a, b, mons, [*pfree, free], limit);
                        dv.stab.merge(&st);
                        for (_, _, i) in &by_free {
                            dv.free_by_member[*i] += 1;
                        }
                        if !by_free.is_empty() {
                            *dv.free_by_cause.entry(free_cause(rec, obs)).or_default() += by_free.len();
                        }
                        for (_, _, i) in bad {
                            ex.push(("stability", unit("stability", Some(i))));
                        }
                    } else {
                        let (p, s) = same_six(a, b);
                        dv.e_pairs += p;
                        dv.e_same += s;
                    }
                }
            }
            prev[obs] = Some((seen, free, now));
        }
    }
    for (key, text) in ex {
        c.example(key, text, cx.max);
    }
}

/// Counts the members of the other side at each asked decision by what the record shows of them.
fn reveal_kinds(steps: &[Step], c: &mut Counts) {
    for s in steps {
        let (Some(dec), Some(rec)) = (&s.decision, &s.record) else { continue };
        for obs in 0..2 {
            if !dec.asked[obs] {
                continue;
            }
            for m in &rec.sides[1 - obs].mons {
                let mut add = |k: &'static str, on: bool| *c.reveal_kinds.entry(k).or_default() += on as usize;
                add("members", true);
                add("with a move shown", !m.shown.moves.is_empty());
                add("with the base ability shown", m.shown.ability.is_some());
                add("with an item named by a cause tag", m.shown.item_cause.is_some());
                add("with an item held or gone", !matches!(m.item, ingest::follow::ItemState::Unknown));
                add("in a Mega form", m.form.data().is_mega);
                add("transformed", m.transformed.is_some());
            }
        }
    }
}

/// Runs REVEALS, GUESS or DRAW on engine games over `--threads` workers, each taking the next game
/// number; every other section and source goes to the module `more`.
fn main() {
    if let Some(code) = more::all() {
        std::process::exit(code);
    }
    let a = args();
    if a.set.is_some() || matches!(a.section, Section::Fours | Section::Slots | Section::Figures) {
        std::process::exit(more::main(&a));
    }
    let start = Instant::now();
    let rs = Ruleset::load(&a.ruleset).unwrap_or_else(|e| fail(&format!("ruleset: {}", e)));
    let legal = Legal::new(&rs);
    let (teams, bad_teams) = load(&a.teams);
    if teams.is_empty() {
        fail("no team of six sets in the team files");
    }
    let read = |p: &Option<String>| p.as_ref().map(|p| std::fs::read_to_string(p).unwrap_or_else(|e| fail(&format!("{}: {}", p, e))));
    let table = match read(&a.builds) {
        Some(t) => BuildTable::from_json(&t).unwrap_or_else(|e| fail(&format!("builds: {}", e))),
        None => BuildTable::default(),
    };
    let brings = match read(&a.brings) {
        Some(t) => Brings::from_json(&t).unwrap_or_else(|e| fail(&e)),
        None => Brings::default(),
    };
    let alt = RuleAlt { legal: &legal };
    let ov = &NO_OVERRIDES;
    let cap = Duration::from_secs(a.max_seconds);
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let stopped = AtomicBool::new(false);
    let total = Mutex::new(Counts { draw: vec![DrawV::default(); a.versions.len()], ..Counts::default() });
    std::thread::scope(|s| {
        for _ in 0..a.threads {
            s.spawn(|| {
                let mut mine = Counts { draw: vec![DrawV::default(); a.versions.len()], ..Counts::default() };
                let cx = DrawCtx { table: &table, brings: &brings, legal: &legal, vs: &a.versions, seed: a.seed, max: a.examples };
                loop {
                    if start.elapsed() >= cap {
                        stopped.store(true, Ordering::Relaxed);
                        break;
                    }
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    if k >= a.games {
                        break;
                    }
                    let (ta, tb, picks, gseed) = game_of(a.seed, k, teams.len());
                    let pair: [&[MonSpec]; 2] = [&teams[ta], &teams[tb]];
                    let sheets: [[MonSpec; 6]; 2] = [teams[ta][..].try_into().unwrap(), teams[tb][..].try_into().unwrap()];
                    mine.games += 1;
                    match play(pair, picks, gseed) {
                        Err(why) => *mine.left.entry(why).or_default() += 1,
                        Ok(g) => {
                            let label = format!("engine game {}", k);
                            match a.section {
                                Section::Reveals => {
                                    mine.reveals.merge(ingest::reveal::check::game(&g.steps, &g.lines, pair, &picks, &label, a.examples), a.examples);
                                    reveal_kinds(&g.steps, &mut mine);
                                }
                                Section::Guess => {
                                    let order = [g.read[0].order, g.read[1].order];
                                    mine.guess.merge(ingest::guess::check::game(&g.steps, pair, &order, ov, &alt, &label, a.examples), a.examples);
                                }
                                Section::Draw => draw_game(&g, &sheets, &picks, k, &cx, &mut mine),
                                _ => unreachable!("run by the module more"),
                            }
                        }
                    }
                    done.fetch_add(1, Ordering::Relaxed);
                }
                total.lock().unwrap().merge(mine, a.examples);
            });
        }
    });
    let c = total.into_inner().unwrap();
    let secs = start.elapsed().as_secs_f64();
    let names: Vec<String> = a.teams.iter().map(|p| std::path::Path::new(p).file_name().map_or(p.clone(), |n| n.to_string_lossy().to_string())).collect();
    println!("SOURCE engine games {} seed {} threads {} team files {} teams of six {} not loaded {}", a.games, a.seed, a.threads, names.join(", "), teams.len(), bad_teams);
    println!("GAMES played {} left out {}", c.games, c.left.values().sum::<usize>());
    for (k, n) in &c.left {
        println!("  {:70} {}", k, n);
    }
    let mut bad = 0usize;
    match a.section {
        Section::Reveals => {
            let (lines, failed) = ingest::reveal::check::report(&c.reveals, REVEALS_MIN_GAMES);
            for l in lines {
                println!("{}", l);
            }
            println!("REVEALS members of the other side (decision, observer, member) by what the record shows:");
            for (k, n) in &c.reveal_kinds {
                println!("  {:60} {}", k, n);
            }
            let below: Vec<&str> = ingest::reveal::check::COVERAGE.iter().filter(|(k, min)| c.reveals.coverage.get(k).copied().unwrap_or(0) < *min).map(|x| x.0).collect();
            println!("REVEALS coverage units below their minimum {} (a coverage team is the answer; not a pass)", below.len());
            let games_short = (c.reveals.games < REVEALS_MIN_GAMES) as usize;
            bad += failed + below.len() + games_short;
        }
        Section::Guess => bad += report_guess(&c.guess),
        Section::Draw => bad += report_draw(&c, &a.versions, &table, &brings, &tables_name(&a.builds, &a.brings)),
        _ => unreachable!("run by the module more"),
    }
    for (k, v) in &c.examples {
        for x in v {
            println!("EXAMPLE {}: {}", k, x);
        }
    }
    println!("TIME {:.1} seconds", secs);
    if stopped.load(Ordering::Relaxed) {
        println!("STOPPED after {} games: not a pass", done.load(Ordering::Relaxed));
        std::process::exit(2);
    }
    println!("RESULT {} (counts that must be 0 or units below a minimum: {})", if bad == 0 { "pass" } else { "FAIL" }, bad);
    std::process::exit(if bad == 0 { 0 } else { 1 });
}

/// Prints GUESS's lines and returns the count that must be 0: plumbing differences, misses, paths
/// outside the approved lists, and 1 when the decisions are below their minimum.
fn report_guess(c: &GuessCounts) -> usize {
    println!(
        "GUESS games {}; asked decisions of one seat {} (minimum {}{}); not built from the full sheets {} (reported)",
        c.games,
        c.decisions,
        GUESS_MIN_DECISIONS,
        if c.decisions >= GUESS_MIN_DECISIONS { "" } else { ", below" },
        c.not_built
    );
    let paths: usize = c.plumbing_paths.values().sum();
    let rejected: usize = c.rejected.values().sum();
    println!("GUESS plumbing (the true six as the guess): differing paths {} build results differing {} rejected fields {} (must be 0)", paths, c.plumbing_results, rejected);
    for (k, n) in &c.plumbing_paths {
        println!("  path {:55} {}", k, n);
    }
    for (k, n) in &c.rejected {
        println!("  rejected {:51} {}", k, n);
    }
    let mut outside = 0usize;
    for (v, vc) in Variant::ALL.iter().zip(&c.variants) {
        let misses: usize = vc.misses.values().sum();
        println!(
            "GUESS variant {} ({}): compared {} rejected {} not built {} misses {} (must be 0)",
            v.letter(),
            v.text(),
            vc.compared,
            vc.rejected,
            vc.not_built,
            misses
        );
        println!("GUESS variant {} changed build fields of brought members: changed, held by the full-sheet State, missed", v.letter());
        for (k, n) in &vc.changed {
            println!("  {:30} {:10} {:10} {:10}", k, n, vc.held.get(k).copied().unwrap_or(0), vc.misses.get(k).copied().unwrap_or(0));
        }
        let out: Vec<(&String, &usize)> = vc.paths.iter().filter(|(p, _)| !allowed(*v, p)).collect();
        let on: usize = vc.paths.iter().filter(|(p, _)| allowed(*v, p)).map(|x| x.1).sum();
        println!("GUESS variant {} differing paths on the approved list {} (reported, by path):", v.letter(), on);
        for (p, n) in vc.paths.iter().filter(|(p, _)| allowed(*v, p)) {
            println!("  {:60} {}", p, n);
        }
        println!("GUESS variant {} differing paths outside the approved list {} (must be 0), each with one place:", v.letter(), out.len());
        for (p, n) in &out {
            println!("  {:60} {}  at {}", p, n, vc.first.get(*p).map_or("", String::as_str));
        }
        outside += out.len();
    }
    for (k, v) in &c.examples {
        for x in v {
            println!("GUESS example {}: {}", k, x);
        }
    }
    let failed = c.failures() + outside + (c.decisions < GUESS_MIN_DECISIONS) as usize;
    println!("GUESS failures {} (must be 0)", failed);
    failed
}

/// The number of versions per four by the rule of the draw (largest remainder). Every four gets
/// one. When `open`, the rest of `total` is shared in proportion to the weights `w`: the floors
/// first, then one more to the largest fractional parts, ties to the lower index.
fn by_largest_remainder(w: &[f64], open: bool, total: usize) -> Vec<usize> {
    let n = w.len();
    let mut out = vec![1usize; n];
    let extra = total.saturating_sub(n);
    let w_open: f64 = w.iter().sum();
    if !open || extra == 0 || !(w_open > 0.0) {
        return out;
    }
    let q: Vec<f64> = w.iter().map(|x| extra as f64 * x / w_open).collect();
    let mut left = extra;
    for i in 0..n {
        out[i] += q[i].floor() as usize;
        left -= q[i].floor() as usize;
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| (q[b] - q[b].floor()).total_cmp(&(q[a] - q[a].floor())).then(a.cmp(&b)));
    for &i in order.iter().take(left) {
        out[i] += 1;
    }
    out
}

/// The name the report gives the tables: the folder that holds the builds file (and the folder of
/// the counts file when it is another one), never a full path.
fn tables_name(builds: &Option<String>, brings: &Option<String>) -> String {
    let folder = |p: &Option<String>| p.as_ref().map(|p| std::path::Path::new(p).parent().and_then(|d| d.file_name()).map_or("(the working folder)".to_string(), |n| n.to_string_lossy().to_string()));
    match (folder(builds), folder(brings)) {
        (None, None) => "none".into(),
        (Some(a), Some(b)) if a != b => format!("{} (counts from {})", a, b),
        (Some(a), _) => a,
        (None, Some(b)) => format!("no builds file (counts from {})", b),
    }
}

/// Prints DRAW's lines and returns the count that must be 0, including 1 per V whose decisions
/// are below the minimum.
fn report_draw(c: &Counts, vs: &[usize], table: &BuildTable, brings: &Brings, name: &str) -> usize {
    let species = table.by.iter().filter(|x| !x.is_empty()).count();
    let builds: usize = table.by.iter().map(|x| x.len()).sum();
    let counted = (0..SPECIES.len()).filter(|&i| brings.species(SpeciesId(i as u16)).is_some()).count();
    println!("DRAW tables: {}; builds {} over {} species; counts for {} species", name, builds, species, counted);
    let mut bad = 0usize;
    for (vi, &v) in vs.iter().enumerate() {
        let d = &c.draw[vi];
        let min = draw_minimum(v);
        let short = d.decisions < min;
        println!("DRAW V {}: asked decisions of one seat {} (minimum {}{}); versions {}", v, d.decisions, min, if short { ", below" } else { "" }, d.versions);
        println!("DRAW V {} versions refused {} (must be 0)", v, d.errors.values().sum::<usize>());
        for (k, n) in &d.errors {
            println!("  {:70} {}", k, n);
        }
        println!("DRAW V {} determinism: decisions whose versions differ on the record rebuilt from the lines {} (must be 0)", v, d.nondeterministic);
        let s = &d.stab;
        println!(
            "DRAW V {} stability, same members seen: (four, draw) pairs {} members {} claimed {} changed while claimed {} (must be 0); pairs with no match {} (must be 0); decision pairs whose allocation changed {} (not compared, reported)",
            v, s.pairs, s.members, s.claimed, s.broken, s.unmatched, s.layout_changed
        );
        println!("DRAW V {} stability: not claimed because a draw ended at its chain's shared last point {} of them changed {} (reported)", v, s.shared, s.shared_changed);
        println!("DRAW V {} stability: changed after items became free {} (reported, not failures); by member {:?}", v, s.free_changed, d.free_by_member);
        for (k, n) in &d.free_by_cause {
            println!("  {:60} {}", k, n);
        }
        let share = if d.e_pairs > 0 { d.e_same as f64 / d.e_pairs as f64 } else { 0.0 };
        println!("DRAW V {} members seen changed: (four, draw) pairs {} with the same six builds {} ({:.3}, reported)", v, d.e_pairs, d.e_same, share);
        println!(
            "DRAW V {} Item Clause: versions with an item beyond the limit {} (must be 0); the same with the record showing it on every holder {} (reported); versions keeping a build over the limit {} (reported); items replaced {} (reported)",
            v, d.clause_twice, d.clause_shown, d.clause_broken, d.replaced
        );
        println!("DRAW V {} versions the guessed side's check rejects {} (must be 0)", v, d.rejected);
        println!("DRAW V {} builds with a fault against the record or the ruleset {} (must be 0)", v, d.problems.values().sum::<usize>());
        for (k, n) in &d.problems {
            println!("  {:70} {}", k, n);
        }
        println!("DRAW V {} weights not positive or not summing to 1 within 1e-12 {} (must be 0); candidate fours with no version {} (must be 0)", v, d.weight_bad, d.four_missing);
        println!("DRAW V {} versions whose weight times their four's count is not the four's weight within 1e-12 {} (must be 0)", v, d.weight_four_bad);
        println!("DRAW V {} allocation not by the largest-remainder rule {} (must be 0)", v, d.alloc_bad);
        println!(
            "DRAW V {} another key: decisions drawn again {} of them with other builds {} (at least one must differ{})",
            v,
            d.other_key,
            d.other_key_differ,
            if d.other_key > 0 && d.other_key_differ == 0 { ", none did" } else { "" }
        );
        println!("DRAW V {} builds the fill or Item Clause gave a Choice item or Assault Vest without four damaging moves, or a Mega Stone not shown {} (must be 0)", v, d.fill_item_bad);
        println!(
            "DRAW V {} the ruleset's own team check: builds checked {}; refused {} (must be 0); problems on a move or item the record shows {} (reported, the record's word)",
            v,
            d.team_checked,
            d.team_refused.values().sum::<usize>(),
            d.team_shown
        );
        for (k, n) in &d.team_refused {
            println!("  {:70} {}", k, n);
        }
        println!("DRAW V {} soundness: drawn builds the reveals exclude {} (must be 0)", v, d.unsound.values().sum::<usize>());
        for (k, n) in &d.unsound {
            println!("  {:70} {}", k, n);
        }
        println!("DRAW V {} builds by how they were made (reported); completed by the fill {}:", v, d.topped);
        for k in BuildKind::ALL {
            println!("  {:20} {}", k.name(), d.kinds.get(k.name()).copied().unwrap_or(0));
        }
        let f = d.failures() + short as usize;
        println!("DRAW V {} failures {} (must be 0)", v, f);
        bad += f;
    }
    bad
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A path is looked up in the guessed-side list or the own-side list by its suffix.
    #[test]
    fn allowed_lists_by_side() {
        assert!(allowed(Variant::A, "mon.stats, guessed side"));
        assert!(allowed(Variant::A, "mon.stats, own side"));
        assert!(!allowed(Variant::A, "mon.hp, own side"));
        assert!(allowed(Variant::A, "mon.hp, guessed side"));
        assert!(allowed(Variant::C, "active_uid"));
        assert!(!allowed(Variant::B, "mon.item, guessed side"));
        assert!(allowed(Variant::B, "options, own side"));
        assert!(!allowed(Variant::C, "mon.item, own side"));
    }

    /// The allocation is by largest remainder when open and one version per four otherwise.
    #[test]
    fn the_allocation_rule() {
        let w = [0.40, 0.25, 0.15, 0.10, 0.06, 0.04];
        assert_eq!(by_largest_remainder(&w, true, 8), vec![2, 2, 1, 1, 1, 1]);
        assert_eq!(by_largest_remainder(&w, true, 32), vec![11, 7, 5, 4, 3, 2]);
        assert_eq!(by_largest_remainder(&w, false, 32), vec![1; 6]);
        assert_eq!(by_largest_remainder(&[0.5, 0.5], true, 3), vec![2, 1]);
    }

    #[test]
    fn minimums_by_v() {
        assert_eq!(draw_minimum(8), 5_000);
        assert_eq!(draw_minimum(16), 2_500);
        assert_eq!(draw_minimum(32), 1_000);
    }

    /// `game_of` is a pure function of its arguments and picks four distinct roster indices.
    #[test]
    fn games_depend_on_the_seed_and_number_only() {
        assert_eq!(game_of(1, 7, 50), game_of(1, 7, 50));
        let (_, _, p, _) = game_of(3, 11, 50);
        for side in p {
            let mut s = side.to_vec();
            s.sort();
            s.dedup();
            assert_eq!(s.len(), 4);
            assert!(side.iter().all(|&x| x < 6));
        }
    }
}
