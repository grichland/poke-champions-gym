//! The replay environment's engine check: per-seat engine games with random legal pairs, recorded, written
//! as lines (HP exact or as a public percent), turned into a set, read by `DReplays` and compared with the
//! engine's own open observation at every asked decision, for the pending seat and the other seat.
//!
//! Usage: doubles_replay_check --games N --teams FILE [--seed 1] [--threads 1] [--ruleset NAME|PATH|none]
//!        [--hp exact|public] [--picks true|inferred] [--lead-order roster|random] [--max-steps 1000]
//!        [--max-seconds 0] [--write-set DIR] [--examples 0]
//!
//! Compared: the asked decisions (seat, kind, decision, turn, pending, has_decision), every array of the
//! open observation element by element (the builder's exempt columns skipped for the Pokémon a fill names;
//! in public mode the HP columns inside a tolerance), the open check on both batches, the labels against the
//! pair played, and a second read of the same set. With `--lead-order random` a side whose leads stood
//! against roster order is read mirrored, and the engine's observation is relabelled before the comparison;
//! games with a member that never came out are skipped there. Games with an Illusion user (the reader refuses
//! them) are skipped. Exit 1 when a count that must be 0 is not; 2 on bad arguments or a stopped run.

use env::doubles::open::DOpenBufs;
use env::doubles::replays::{silent_panics, trace_lines, DReplayLabelBufs, DReplays, Record, MAX_REPLAY_BYTES};
use env::doubles::{layout, DConfig, DCounters, DCtx, DSlot, N_PAIRS};
use env::pool::{Chunks, Pool, Shards};
use env::ruleset::{GameType, Ruleset, DEFAULT_DOUBLES};
use env::teams::{mix, read_file, TeamPool};
use ingest::build::{Fill, EXEMPT_TABLE};
use ingest::follow::is_illusion_user;
use ingest::write::HpMode;
use obs::doubles::layout::{self as ol, Col};
use obs::doubles::open::{check, DOpen, OpenEntries, ACTION, ACTION_COLS, ARRAYS, FIELD_COLS, LAST, LAST_COLS, N_ACT, POS, POS_COLS, ROW, ROW_COLS, SLOT_COLS};
use players::Rng;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

const USAGE: &str = "usage: doubles_replay_check --games N --teams FILE [--seed 1] [--threads 1] [--ruleset NAME|PATH|none] [--hp exact|public] [--picks true|inferred] [--lead-order roster|random] [--max-steps 1000] [--max-seconds 0] [--write-set DIR] [--examples 0]";

/// Engine games played, read and compared together.
const BATCH: usize = 128;

fn fail(msg: &str) -> ! {
    eprintln!("{}\n{}", msg, USAGE);
    std::process::exit(2);
}

// --------------------------------------------------------------------------------------------- the set writer

/// A JSON string as the clean set's writer gives it: quotes, backslashes and control characters escaped,
/// everything else raw.
fn json_str(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// One record of a set: the nine keys in the clean set's order, compact separators (`true_picks` is never
/// written).
pub fn write_record(rec: &Record) -> String {
    let mut s = String::from("{\"lines\":[");
    for (i, l) in rec.lines.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        json_str(l, &mut s);
    }
    s.push_str(&format!(
        "],\"teams\":[{},{}],\"format\":{},\"series\":{},\"series_game\":{},\"rating\":[{},{}],\"winner\":{},\"end\":{},\"held_out\":{}}}",
        rec.teams[0], rec.teams[1], rec.format, rec.series, rec.series_game, rec.rating[0], rec.rating[1], rec.winner, rec.end, rec.held_out as u8
    ));
    s
}

// --------------------------------------------------------------------------------------------- engine games

#[derive(Clone, Copy, PartialEq, Eq)]
enum Cfg {
    Exact,
    Public,
}

struct Opts {
    games: usize,
    seed: u64,
    threads: usize,
    teams: String,
    ruleset: Option<String>,
    hp: Cfg,
    true_picks: bool,
    random_leads: bool,
    max_steps: u32,
    max_seconds: f64,
    write_set: Option<String>,
    examples: usize,
}

/// An asked decision of an engine game: both seats' observations (the pending seat's first) and the pair.
struct EngDec {
    obs: [(Box<DOpen>, OpenEntries); 2],
    pair: u16,
    /// the engine's State at the decision (examples of a mismatch)
    state: Box<cg_engine::sim::state::State>,
}

struct EngGame {
    number: usize,
    record: Record,
    /// a side whose leads stood against roster order
    mirror: [bool; 2],
    decisions: Vec<EngDec>,
}

/// Why an engine game is not in the set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Skip {
    Illusion,
    Unasked,
    Capped,
    EngineStop,
}

fn draw_picks(rng: &mut Rng, random_leads: bool) -> [u8; 4] {
    let mut r: [u8; 6] = [0, 1, 2, 3, 4, 5];
    for k in 0..4 {
        let j = k + rng.below(6 - k);
        r.swap(k, j);
    }
    let (a, b) = if random_leads { (r[0], r[1]) } else { (r[0].min(r[1]), r[0].max(r[1])) };
    [a, b, r[2].min(r[3]), r[2].max(r[3])]
}

fn play(o: &Opts, pool: &TeamPool, cfg: &DConfig, i: usize) -> Result<EngGame, Skip> {
    let mut rng = Rng::new(mix(o.seed, i as u64));
    let (a, b) = (rng.below(pool.teams.len()), rng.below(pool.teams.len()));
    let picks = [draw_picks(&mut rng, o.random_leads), draw_picks(&mut rng, o.random_leads)];
    let teams = [pool.teams[a], pool.teams[b]];
    if teams.iter().flatten().any(|s| is_illusion_user(s.species)) {
        return Err(Skip::Illusion);
    }
    let mut c = DCounters::default();
    let mut cx = DCtx { cfg, pool, c: &mut c };
    let mut s = DSlot::seat_with_recorder(&mut cx, i, teams, [a, b], picks, mix(mix(o.seed, i as u64), 1), ["random", "random"]).map_err(|_| Skip::Unasked)?;
    s.keep_end = true;
    let mut decisions = Vec::new();
    let res = loop {
        let seat = s.pending.seat as usize;
        let m = layout::pair_mask(&s.truth[seat]);
        let legal: Vec<u16> = (0..N_PAIRS).filter(|&p| m[p]).map(|p| p as u16).collect();
        let pair = legal[rng.below(legal.len())];
        let obs = [seat, 1 - seat].map(|w| {
            let mut d = Box::<DOpen>::default();
            let e = s.observe_open(w, &mut d);
            (d, e)
        });
        decisions.push(EngDec { obs, pair, state: Box::new(s.state) });
        if let Some(r) = s.act_pair(&mut cx, pair) {
            break r;
        }
    };
    match res.stop {
        env::doubles::Stop::None => {}
        env::doubles::Stop::Cap => return Err(Skip::Capped),
        _ => return Err(Skip::EngineStop),
    }
    let trace = s.trace.0.take().expect("a trace");
    let mode = if o.hp == Cfg::Exact { HpMode::Exact } else { HpMode::Public };
    let lines = trace_lines(&trace, [&teams[0][..], &teams[1][..]], picks, mode);
    let record = Record {
        lines,
        teams: [pool.file_index[a] as u32, pool.file_index[b] as u32],
        format: 0,
        series: -1,
        series_game: 0,
        rating: [-1, -1],
        winner: res.winner.map_or(-1, |w| w as i8),
        end: 0,
        held_out: false,
        true_picks: o.true_picks.then_some(picks),
    };
    Ok(EngGame { number: i, record, mirror: [picks[0][0] > picks[0][1], picks[1][0] > picks[1][1]], decisions })
}

/// Games `a..b` played on the worker pool, in game order.
fn play_batch(o: &Opts, pool: &TeamPool, cfg: &DConfig, workers: Option<&Pool>, a: usize, b: usize) -> Vec<Result<EngGame, Skip>> {
    let n = b - a;
    let mut out: Vec<Option<Result<EngGame, Skip>>> = (0..n).map(|_| None).collect();
    match workers {
        None => {
            for (k, x) in out.iter_mut().enumerate() {
                *x = Some(play(o, pool, cfg, a + k));
            }
        }
        Some(w) => {
            let chunks = Chunks::new(n);
            let sh = Shards::new(&mut out);
            let job = |_: usize| {
                while let Some(k) = chunks.take() {
                    // each game is handed out once: its output is this worker's alone
                    let x = unsafe { sh.part(k, k + 1) };
                    x[0] = Some(play(o, pool, cfg, a + k));
                }
            };
            w.run(&job);
        }
    }
    out.into_iter().map(|x| x.expect("played")).collect()
}

// --------------------------------------------------------------------------------------------- relabelling

/// A single action of the observing side relabelled for mirrored sides (`own`, `foe`): own positions'
/// locations and the two lead slots exchange with `own`, the foes' locations with `foe`.
fn relabel_action(a: usize, own: bool, foe: bool) -> usize {
    if a < 40 {
        let (base, rest) = if a >= 20 { (20, a - 20) } else { (0, a) };
        let (slot, t) = (rest / 5, rest % 5);
        let loc = t as i8 - 2;
        let loc = match loc {
            -1 | -2 if own => -3 - loc,
            1 | 2 if foe => 3 - loc,
            l => l,
        };
        base + slot * 5 + (loc + 2) as usize
    } else if a < 42 && own {
        81 - a
    } else {
        a
    }
}

fn col(t: &[Col], name: &str) -> (usize, usize) {
    let c = t.iter().find(|c| c.name == name).unwrap_or_else(|| panic!("no column {}", name));
    (c.offset, c.size)
}

/// Exchanges elements `x` and `y` of each pair inside `v[at..]`.
fn swap_in<T>(v: &mut [T], at: usize, pairs: &[(usize, usize)]) {
    for &(x, y) in pairs {
        v.swap(at + x, at + y);
    }
}

/// The engine's observation of seat `o` relabelled into the frame of a read where `m[o]` (own) and `m[f]`
/// (foe) are mirrored sides.
fn relabel_obs(d: &DOpen, own: bool, foe: bool) -> DOpen {
    if !own && !foe {
        return d.clone();
    }
    let mut x = d.clone();
    // rows: on the field at left, right; own brought slots 0 and 1
    let (onf, _) = col(ROW_COLS, "on_field");
    let (bs, _) = col(ROW_COLS, "brought_slot");
    for r in 0..12 {
        let mirrored = if r < 6 { own } else { foe };
        if mirrored {
            let row = &mut x.rows[r];
            row.swap(onf + 1, onf + 2);
            if r < 6 {
                row.swap(bs, bs + 1);
            }
        }
    }
    // positions: own left, own right, foe left, foe right
    let pmap = |p: usize| -> usize {
        match p {
            0 | 1 if own => 1 - p,
            2 | 3 if foe => 5 - p,
            p => p,
        }
    };
    let (bef, _) = col(POS_COLS, "before");
    let (aft, _) = col(POS_COLS, "after");
    let (best, _) = col(POS_COLS, "best_hit");
    for p in 0..4 {
        let mut row = d.positions[p];
        for base in [bef, aft] {
            let old = row;
            for j in 0..4 {
                row[base + pmap(j)] = old[base + j];
            }
        }
        // best_hit: the opposing left and right of this position's side, expected then most
        let opp_mirrored = if p < 2 { foe } else { own };
        if opp_mirrored {
            swap_in(&mut row, best, &[(0, 1), (2, 3)]);
        }
        x.positions[pmap(p)] = row;
        x.pos_rows[pmap(p)] = d.pos_rows[p];
    }
    // actions and the pair mask: own position, single action, and the foe-indexed columns
    let foe_cols: Vec<(usize, Vec<(usize, usize)>)> = ["damage", "damage_max", "effectiveness", "switch_hit", "switch_taken", "switch_faster", "switch_slower"]
        .iter()
        .map(|n| (col(ACTION_COLS, n).0, vec![(0usize, 1usize)]))
        .collect();
    for p in 0..2 {
        let p2 = if own { 1 - p } else { p };
        for a in 0..N_ACT {
            let a2 = relabel_action(a, own, foe);
            let mut v = d.actions[p][a];
            if foe {
                for (at, pairs) in &foe_cols {
                    swap_in(&mut v, *at, pairs);
                }
            }
            x.actions[p2][a2] = v;
            x.action_ids[p2][a2] = d.action_ids[p][a];
        }
    }
    for l in 0..N_ACT {
        for r in 0..N_ACT {
            let (l2, r2) = (relabel_action(l, own, foe), relabel_action(r, own, foe));
            let (nl, nr) = if own { (r2, l2) } else { (l2, r2) };
            x.pair_mask[nl][nr] = d.pair_mask[l][r];
        }
    }
    x
}

/// Bitwise equality of two observations.
fn same_obs(a: &DOpen, b: &DOpen) -> bool {
    let (a, b) = (a.view(), b.view());
    let f = |x: &[f32], y: &[f32]| x.iter().zip(y).all(|(u, v)| u.to_bits() == v.to_bits());
    f(a.rows, b.rows) && f(a.field, b.field) && f(a.positions, b.positions) && f(a.last, b.last) && f(a.context, b.context) && f(a.actions, b.actions)
        && a.row_ids == b.row_ids && a.pos_rows == b.pos_rows && a.last_ids == b.last_ids && a.action_ids == b.action_ids && a.pair_mask == b.pair_mask
}

/// Pairs whose relabelling, done twice, does not give the pair back, over every pair and flag setting; with
/// no flag set the relabelling must leave every pair alone.
fn relabel_pair_faults() -> u64 {
    let mut n = 0;
    for p in 0..(45 * 45) as u16 {
        n += (relabel_pair(p, false, false) != p) as u64;
        for (own, foe) in [(true, false), (false, true), (true, true)] {
            n += (relabel_pair(relabel_pair(p, own, foe), own, foe) != p) as u64;
        }
    }
    n
}

/// A pair of the seat's side relabelled the same way.
fn relabel_pair(p: u16, own: bool, foe: bool) -> u16 {
    let (l, r) = ((p / 45) as usize, (p % 45) as usize);
    let (l2, r2) = (relabel_action(l, own, foe), relabel_action(r, own, foe));
    let (nl, nr) = if own { (r2, l2) } else { (l2, r2) };
    (nl * 45 + nr) as u16
}

// --------------------------------------------------------------------------------------------- comparison

/// The moves whose power reads the user's or the target's HP: the base power arms of the engine's
/// `engine/src/sim/movefx.rs` (Eruption, Water Spout and Dragon Energy at about line 1569; Flail and Reversal
/// at 1570; Hard Press and Crush Grip at 1611).
fn hp_power_move(id: i32) -> Option<&'static str> {
    use cg_engine::sim::data::moves;
    [moves::ERUPTION, moves::WATERSPOUT, moves::DRAGONENERGY, moves::FLAIL, moves::REVERSAL, moves::HARDPRESS, moves::CRUSHGRIP]
        .iter()
        .find(|m| obs::vocab::mv(Some(**m)) == id)
        .map(|m| m.id())
}

fn group(t: &[Col], c: usize) -> &'static str {
    t.iter().find(|x| (x.offset..x.offset + x.size).contains(&c)).map_or("?", |x| x.name)
}

/// An element of one observation: its array, column group and the Pokémon or position it is about.
struct Elem {
    name: String,
    /// rows: (relative side, roster index); positions: (relative side, position); actions: own position
    row: Option<(usize, usize)>,
    pos: Option<(usize, usize)>,
    /// the move the element is about (move power columns)
    mv: i32,
}

fn elem(o: &DOpen, k: usize, i: usize) -> Elem {
    let none = |name: String| Elem { name, row: None, pos: None, mv: 0 };
    match k {
        0 => {
            let (r, c) = (i / ROW, i % ROW);
            let g = group(ROW_COLS, c);
            let row = Some((r / 6, r % 6));
            if g == "moves" {
                let inner = (c - ol::R_MOVES) % ol::SLOT_W;
                let slot = (c - ol::R_MOVES) / ol::SLOT_W;
                let mv = o.row_ids[r][4 + slot];
                return Elem { name: format!("rows.moves.{}", group(SLOT_COLS, inner)), row, pos: None, mv };
            }
            Elem { name: format!("rows.{}", g), row, pos: None, mv: 0 }
        }
        2 => none(format!("field.{}", group(FIELD_COLS, i))),
        3 => {
            let (p, c) = (i / POS, i % POS);
            Elem { name: format!("positions.{}", group(POS_COLS, c)), row: None, pos: Some((p / 2, p % 2)), mv: 0 }
        }
        5 => none(format!("last.{}", group(LAST_COLS, i % LAST))),
        8 => {
            let (p, a, c) = (i / (N_ACT * ACTION), (i / ACTION) % N_ACT, i % ACTION);
            Elem { name: format!("actions.{}", group(ACTION_COLS, c)), row: None, pos: Some((0, p)), mv: o.action_ids[p][a] }
        }
        k => none(ARRAYS[k].name.to_string()),
    }
}

/// Columns compared inside a tolerance in public mode, and the tolerance.
fn tolerance(name: &str, mv: i32) -> Option<(&'static str, f32, f32)> {
    match name {
        "rows.hp" => Some(("rows.hp", 0.01, 0.0)),
        "positions.best_hit" => Some(("positions.best_hit", 0.02, 0.03)),
        "actions.damage" => Some(("actions.damage", 0.02, 0.03)),
        "actions.damage_max" => Some(("actions.damage_max", 0.02, 0.03)),
        "actions.switch_hit" => Some(("actions.switch_hit", 0.02, 0.03)),
        "actions.switch_taken" => Some(("actions.switch_taken", 0.02, 0.03)),
        "rows.moves.power" if hp_power_move(mv).is_some() => Some(("rows.moves.power", 0.02, 0.03)),
        "actions.power" if hp_power_move(mv).is_some() => Some(("actions.power", 0.02, 0.03)),
        _ => None,
    }
}

/// The fill rules whose exempt columns hold the element, for the Pokémon it is about.
fn exempt_by<'a>(e: &Elem, fills: &'a [Fill], seat: usize, state: &cg_engine::sim::state::State, order: &[[u8; 4]; 2]) -> Option<&'a str> {
    for f in fills {
        let Some(x) = EXEMPT_TABLE.iter().find(|x| x.rule == f.rule) else { continue };
        if !x.columns.contains(&e.name.as_str()) {
            continue;
        }
        let side = f.side as usize;
        let at = f.at as usize;
        let hit = if let Some((rel, roster)) = e.row {
            let abs = if rel == 0 { seat } else { 1 - seat };
            abs == side && order[side].get(at).map_or(false, |&r| r as usize == roster)
        } else if let Some((rel, pos)) = e.pos {
            let abs = if rel == 0 { seat } else { 1 - seat };
            abs == side && (state.sides[side].slot_at(pos) == Some(at) || pos == at)
        } else {
            false
        };
        if hit {
            return Some(f.rule);
        }
    }
    None
}

/// The State fields a percent HP leaves approximate: the HP and the damage taken.
const HP_FIELDS: [&str; 7] = ["mon.hp", "mon.maxhp", "mon.base_maxhp", "vol.hp", "mon.attacked.damage", "mon.last_damage", "mon.hurt_this_turn"];

#[derive(Default)]
struct Counts {
    games: usize,
    skipped: BTreeMap<Skip, usize>,
    completed_skipped: usize,
    in_set: usize,
    engine_decisions: u64,
    replay_decisions: u64,
    missing: u64,
    extra: u64,
    different: BTreeMap<&'static str, u64>,
    mismatches: BTreeMap<String, u64>,
    tolerated: BTreeMap<String, u64>,
    tolerated_moves: BTreeMap<String, u64>,
    exempt: BTreeMap<String, u64>,
    open_check: u64,
    engine_check: u64,
    pair_outside: u64,
    pair_differs: u64,
    cuts: BTreeMap<String, usize>,
    left_out: BTreeMap<String, usize>,
    left_by_design: BTreeMap<String, usize>,
    classes: [u64; 3],
    widened: u64,
    reread: u64,
    state_examples: usize,
    mismatch_games: std::collections::BTreeSet<usize>,
    mismatch_state_same: u64,
    mismatch_hp_only: u64,
    relabel_faults: u64,
    relabel_pair_faults: u64,
    mismatch_state_differs: u64,
    state_fields: std::collections::BTreeSet<&'static str>,
    sides_mirrored: usize,
    examples: Vec<String>,
}

impl Counts {
    fn example(&mut self, max: usize, text: String) {
        if self.examples.len() < max {
            self.examples.push(text);
        }
    }
}

/// Compares one replay observation with the engine's (relabelled); the mismatches are counted.
#[allow(clippy::too_many_arguments)]
fn compare(c: &mut Counts, o: &Opts, eng: &DOpen, mine: &DOpen, seat: usize, fills: &[Fill], state: &cg_engine::sim::state::State, order: &[[u8; 4]; 2], what: &str) {
    let (a, b) = (eng.view(), mine.view());
    let floats: [(usize, &[f32], &[f32]); 6] = [(0, a.rows, b.rows), (2, a.field, b.field), (3, a.positions, b.positions), (5, a.last, b.last), (7, a.context, b.context), (8, a.actions, b.actions)];
    for (k, x, y) in floats {
        for (i, (u, v)) in x.iter().zip(y).enumerate() {
            if u.to_bits() == v.to_bits() {
                continue;
            }
            let e = elem(mine, k, i);
            if o.hp == Cfg::Public {
                if let Some((g, abs, rel)) = tolerance(&e.name, e.mv) {
                    if (u - v).abs() <= abs + rel * u.max(*v) {
                        *c.tolerated.entry(g.to_string()).or_default() += 1;
                        if let Some(n) = hp_power_move(e.mv).filter(|_| g.ends_with("power")) {
                            *c.tolerated_moves.entry(n.to_string()).or_default() += 1;
                        }
                        continue;
                    }
                }
            }
            if let Some(rule) = exempt_by(&e, fills, seat, state, order) {
                *c.exempt.entry(format!("{} {}", rule, e.name)).or_default() += 1;
                continue;
            }
            let name = match hp_power_move(e.mv).filter(|_| e.name.ends_with("power")) {
                Some(n) => format!("{} ({})", e.name, n),
                None => e.name.clone(),
            };
            *c.mismatches.entry(name.clone()).or_default() += 1;
            if c.mismatches[&name] <= 3 {
                let fl: Vec<String> = fills.iter().map(|f| format!("{} p{} {} {:?}", f.rule, f.side + 1, f.at, f.mv)).collect();
                c.example(o.examples, format!("{}: {} element {} {:?} {:?}: engine {} replay {}; fills [{}]", what, name, i, e.row, e.pos, u, v, fl.join(", ")));
            }
        }
    }
    let ints: [(usize, &[i32], &[i32]); 4] = [(1, a.row_ids, b.row_ids), (4, a.pos_rows, b.pos_rows), (6, a.last_ids, b.last_ids), (9, a.action_ids, b.action_ids)];
    for (k, x, y) in ints {
        for (i, (u, v)) in x.iter().zip(y).enumerate() {
            if u != v {
                let e = elem(mine, k, i);
                *c.mismatches.entry(e.name.clone()).or_default() += 1;
                c.example(o.examples, format!("{}: {} element {}: engine {} replay {}", what, e.name, i, u, v));
            }
        }
    }
    for (i, (u, v)) in a.pair_mask.iter().zip(b.pair_mask).enumerate() {
        if u != v {
            *c.mismatches.entry("pair_mask".into()).or_default() += 1;
            c.example(o.examples, format!("{}: pair_mask element {}: engine {} replay {}", what, i, u, v));
        }
    }
}

/// Reads a batch's records and walks them in lockstep with the engine's decisions.
fn check_batch(c: &mut Counts, o: &Opts, pool: &Arc<TeamPool>, games: &[EngGame]) {
    let records: Vec<Record> = games.iter().map(|g| g.record.clone()).collect();
    let mut r = match DReplays::with_pool(pool.clone(), &records, None, o.threads, MAX_REPLAY_BYTES) {
        Ok(r) => r,
        Err(e) => fail(&format!("the replay environment: {}", e)),
    };
    let rep = r.report();
    for (l, eps) in &rep.left_out {
        // the reader refuses Illusion and Ally Switch by design
        if matches!(l, ingest::game::Left::Illusion | ingest::game::Left::AllySwitch) {
            *c.left_by_design.entry(format!("{:?}", l)).or_default() += eps.len();
            continue;
        }
        *c.left_out.entry(format!("{:?}", l)).or_default() += eps.len();
        for &e in eps {
            c.example(o.examples, format!("game {}: left out {:?}", games[e as usize].number, l));
        }
    }
    for (cause, n) in &rep.cut_before_first {
        *c.cuts.entry(format!("{:?} before the first decision", cause)).or_default() += n;
    }
    let n = r.len();
    let eg: Vec<&EngGame> = r.episodes().iter().map(|&e| &games[e as usize]).collect();
    let skip: Vec<bool> = (0..n).map(|g| o.random_leads && r.replay(g).completed().iter().any(|x| *x)).collect();
    c.completed_skipped += skip.iter().filter(|x| **x).count();
    for g in (0..n).filter(|&g| !skip[g]) {
        c.engine_decisions += eg[g].decisions.len() as u64;
        c.sides_mirrored += eg[g].mirror.iter().filter(|x| **x).count();
    }
    let mut at = vec![0usize; n];
    let mut hashes: Vec<[u64; 2]> = Vec::new();
    let (mut seat, mut kind) = (vec![0u8; n], vec![0u8; n]);
    let mut bufs = [DOpenBufs::new(n), DOpenBufs::new(n)];
    let mut labels = DReplayLabelBufs::new(n);
    loop {
        r.pending(&mut seat, &mut kind);
        for (s, b) in bufs.iter_mut().enumerate() {
            r.observe_open(Some(s as u8), b.batch(), None).unwrap_or_else(|e| fail(&e));
        }
        hashes.push([bufs[0].hash(), bufs[1].hash()]);
        r.labels(&mut labels.out()).unwrap_or_else(|e| fail(&e));
        if kind.iter().all(|&k| k == 255) {
            for g in (0..n).filter(|&g| !skip[g]) {
                c.missing += (eg[g].decisions.len() - at[g].min(eg[g].decisions.len())) as u64;
            }
            break;
        }
        for g in (0..n).filter(|&g| kind[g] != 255 && !skip[g]) {
            c.replay_decisions += 1;
            let e = &eg[g];
            let Some(d) = e.decisions.get(at[g]) else {
                c.extra += 1;
                continue;
            };
            let k = at[g];
            at[g] += 1;
            let v = r.visit(g).expect("a pending visit");
            let order = [r.replay(g).picks()[0].order, r.replay(g).picks()[1].order];
            let p = seat[g] as usize;
            let what = format!("game {} decision {}", e.number, k);
            for w in [p, 1 - p] {
                let (mine, me) = bufs[w].get(g);
                if check(mine.view(), &me).is_err() {
                    c.open_check += 1;
                    c.example(o.examples, format!("{}: the open check of seat {} fails", what, w));
                }
                // the engine's observations: its pending seat's first
                let (eo, ee) = &d.obs[if ee_seat(&d.obs[0].1) == w { 0 } else { 1 }];
                if check(eo.view(), ee).is_err() {
                    c.engine_check += 1;
                }
                let fields: [(&'static str, bool); 6] = [
                    ("seat", ee.seat == me.seat),
                    ("kind", ee.kind == me.kind),
                    ("decision", ee.decision == me.decision),
                    ("turn", ee.turn == me.turn),
                    ("pending", ee.pending == me.pending),
                    ("has_decision", ee.has_decision == me.has_decision),
                ];
                for (name, ok) in fields {
                    if !ok {
                        *c.different.entry(name).or_default() += 1;
                        c.example(o.examples, format!("{}: seat {} {} differs (engine {:?}, replay {:?})", what, w, name, ee, me));
                    }
                }
                let eng = relabel_obs(eo, e.mirror[w], e.mirror[1 - w]);
                if !same_obs(&relabel_obs(&eng, e.mirror[w], e.mirror[1 - w]), eo) {
                    c.relabel_faults += 1;
                }
                let before: u64 = c.mismatches.values().sum();
                compare(c, o, &eng, &mine, w, &v.fills, &v.state, &order, &format!("{} seat {}", what, w));
                let after: u64 = c.mismatches.values().sum();
                if after > before {
                    c.mismatch_games.insert(e.number);
                    // split by whether the read State already differs from the engine's (sides as played)
                    if !e.mirror.iter().any(|x| *x) {
                        let diffs = ingest::diff::all_diffs(&v.state, &d.state);
                        if diffs.is_empty() {
                            c.mismatch_state_same += after - before;
                        } else if diffs.iter().all(|x| HP_FIELDS.contains(&x.field)) {
                            c.mismatch_hp_only += after - before;
                        } else {
                            c.mismatch_state_differs += after - before;
                            for x in &diffs {
                                c.state_fields.insert(x.field);
                            }
                        }
                        if o.examples > 0 && c.state_examples < o.examples {
                            c.state_examples += 1;
                            let ds: Vec<String> = diffs.iter().take(12).map(|x| format!("{} {} built {} engine {}", x.field, x.at, x.a, x.b)).collect();
                            c.example(usize::MAX, format!("{} turn {}: read State against the engine's: [{}]", what, ee.turn, ds.join("; ")));
                        }
                    }
                }
            }
            // the labels against the pair played (relabelled for a mirrored side)
            let ps = ee_seat(&d.obs[0].1);
            let truth = relabel_pair(d.pair, e.mirror[ps], e.mirror[1 - ps]) as usize;
            let (l, rr) = (truth / 45, truth % 45);
            let la = &labels.left_allowed[g * 45..(g + 1) * 45];
            let ra = &labels.right_allowed[g * 45..(g + 1) * 45];
            let mask = v.mask[p.min(1)];
            if !(la[l] == 1 && ra[rr] == 1 && mask[truth]) {
                c.pair_outside += 1;
                c.example(o.examples, format!("{}: the pair played is not allowed", what));
            }
            if labels.pair[g] != -1 && labels.pair[g] as usize != truth {
                c.pair_differs += 1;
                c.example(o.examples, format!("{}: the label's pair differs from the pair played", what));
            }
        }
        r.step().unwrap_or_else(|e| fail(&e));
    }
    let rep = r.report();
    for (cause, n) in &rep.cut {
        *c.cuts.entry(format!("{:?}", cause)).or_default() += n;
    }
    for g in 0..n {
        if let Some(cut) = r.cut(g) {
            c.example(o.examples, format!("game {}: cut {:?} at step {} turn {}", eg[g].number, cut.cause, cut.step, cut.turn));
        }
    }
    for k in 0..3 {
        c.classes[k] += rep.classes[k];
    }
    c.widened += rep.widened;
    // the same set read a second time
    let mut r2 = DReplays::with_pool(pool.clone(), &records, None, o.threads, MAX_REPLAY_BYTES).unwrap_or_else(|e| fail(&e));
    let mut k = 0;
    loop {
        r2.pending(&mut seat, &mut kind);
        for (s, b) in bufs.iter_mut().enumerate() {
            r2.observe_open(Some(s as u8), b.batch(), None).unwrap_or_else(|e| fail(&e));
        }
        if hashes.get(k) != Some(&[bufs[0].hash(), bufs[1].hash()]) {
            c.reread += 1;
        }
        k += 1;
        if kind.iter().all(|&x| x == 255) {
            break;
        }
        r2.step().unwrap_or_else(|e| fail(&e));
    }
    c.reread += (hashes.len() != k) as u64;
}

fn ee_seat(e: &OpenEntries) -> usize {
    e.seat as usize
}

// --------------------------------------------------------------------------------------------- main

fn args() -> Opts {
    let v: Vec<String> = std::env::args().collect();
    let get = |k: &str| v.iter().position(|a| a == k).map(|i| v.get(i + 1).cloned().unwrap_or_else(|| fail(&format!("{} needs a value", k))));
    let num = |k: &str, d: u64| get(k).map_or(d, |x| x.parse().unwrap_or_else(|_| fail(&format!("{} needs a number, not {:?}", k, x))));
    let known = ["--games", "--teams", "--seed", "--threads", "--ruleset", "--hp", "--picks", "--lead-order", "--max-steps", "--max-seconds", "--write-set", "--examples"];
    for (i, a) in v.iter().enumerate().skip(1) {
        if a.starts_with("--") && !known.contains(&a.as_str()) {
            fail(&format!("unknown option {}", a));
        }
        if !a.starts_with("--") && !v[i - 1].starts_with("--") {
            fail(&format!("unexpected argument {:?}", a));
        }
    }
    let games = get("--games").unwrap_or_else(|| fail("--games is required")).parse().unwrap_or_else(|_| fail("--games needs a number"));
    let teams = get("--teams").unwrap_or_else(|| fail("--teams is required"));
    let pick = |k: &str, d: &str, a: &str, b: &str| -> bool {
        match get(k).unwrap_or_else(|| d.into()).as_str() {
            x if x == a => true,
            x if x == b => false,
            x => fail(&format!("{}: {:?} (one of {}, {})", k, x, a, b)),
        }
    };
    let threads = num("--threads", 1) as usize;
    if threads == 0 {
        fail("--threads: at least 1");
    }
    Opts {
        games,
        seed: num("--seed", 1),
        threads,
        teams,
        ruleset: match get("--ruleset") {
            None => Some(DEFAULT_DOUBLES.to_string()),
            Some(x) if x == "none" => None,
            Some(x) => Some(x),
        },
        hp: if pick("--hp", "exact", "exact", "public") { Cfg::Exact } else { Cfg::Public },
        true_picks: pick("--picks", "true", "true", "inferred"),
        random_leads: pick("--lead-order", "roster", "random", "roster"),
        max_steps: num("--max-steps", 1000) as u32,
        max_seconds: num("--max-seconds", 0) as f64,
        write_set: get("--write-set"),
        examples: num("--examples", 0) as usize,
    }
}

fn main() {
    silent_panics();
    let o = args();
    let t0 = Instant::now();
    let rs = o.ruleset.as_ref().map(|n| {
        let r = Ruleset::load(n).unwrap_or_else(|e| fail(&e));
        r.require(GameType::Doubles).unwrap_or_else(|e| fail(&e));
        Arc::new(r)
    });
    let text = read_file(&o.teams).unwrap_or_else(|e| fail(&e));
    let pool = Arc::new(TeamPool::read_under(&text, rs).unwrap_or_else(|e| fail(&e)));
    if pool.teams.len() < 2 {
        fail("the team file holds fewer than two teams the ruleset accepts");
    }
    let cfg = DConfig { games: 1, seed: o.seed, max_steps: o.max_steps, stop_on_unimplemented: true };
    let workers = (o.threads > 1).then(|| Pool::new(o.threads));
    let mut c = Counts { relabel_pair_faults: relabel_pair_faults(), ..Counts::default() };
    let mut set_lines: Vec<String> = Vec::new();
    let mut stopped = false;
    let mut a = 0;
    while a < o.games {
        if o.max_seconds > 0.0 && t0.elapsed().as_secs_f64() >= o.max_seconds {
            stopped = true;
            break;
        }
        let b = (a + BATCH).min(o.games);
        let played = play_batch(&o, &pool, &cfg, workers.as_ref(), a, b);
        let mut kept = Vec::new();
        for x in played {
            c.games += 1;
            match x {
                Ok(g) => kept.push(g),
                Err(s) => *c.skipped.entry(s).or_default() += 1,
            }
        }
        c.in_set += kept.len();
        if o.write_set.is_some() {
            set_lines.extend(kept.iter().map(|g| write_record(&Record { true_picks: None, ..g.record.clone() })));
        }
        check_batch(&mut c, &o, &pool, &kept);
        a = b;
    }
    if let Some(dir) = &o.write_set {
        let d = std::path::Path::new(dir);
        std::fs::create_dir_all(d).unwrap_or_else(|e| fail(&format!("{}: {}", dir, e)));
        let mut games = set_lines.join("\n");
        games.push('\n');
        std::fs::write(d.join("games.jsonl"), games).unwrap_or_else(|e| fail(&e.to_string()));
        std::fs::write(d.join("teams.json"), &text).unwrap_or_else(|e| fail(&e.to_string()));
        let mut m = String::from("{\"games\":");
        m.push_str(&set_lines.len().to_string());
        m.push_str(",\"ruleset\":");
        match &o.ruleset {
            Some(n) => json_str(n, &mut m),
            None => m.push_str("null"),
        }
        m.push_str(&format!(",\"teams\":{}}}\n", pool.file_count));
        std::fs::write(d.join("manifest.json"), m).unwrap_or_else(|e| fail(&e.to_string()));
    }
    report(&o, &c, stopped, t0.elapsed().as_secs_f64());
}

fn show<K: std::fmt::Display, V: std::fmt::Display>(m: &BTreeMap<K, V>) -> String {
    if m.is_empty() {
        return "none".into();
    }
    m.iter().map(|(k, v)| format!("{} {}", k, v)).collect::<Vec<_>>().join(", ")
}

fn report(o: &Opts, c: &Counts, stopped: bool, secs: f64) {
    let rs = match &o.ruleset {
        None => "none (the engine's own tables)",
        Some(n) if n == DEFAULT_DOUBLES => "the default doubles ruleset",
        Some(_) => "a ruleset given by name or path",
    };
    println!(
        "doubles_replay_check: games {} seed {} hp {} picks {} lead order {} max steps {}; ruleset: {}",
        o.games,
        o.seed,
        if o.hp == Cfg::Exact { "exact" } else { "public" },
        if o.true_picks { "true" } else { "inferred" },
        if o.random_leads { "random" } else { "roster" },
        o.max_steps,
        rs
    );
    let sk = |s: Skip| c.skipped.get(&s).copied().unwrap_or(0);
    println!("games played {}, in the set {}; skipped: Illusion user {}, ended before any decision {}, truncated by the cap {} (must be 0), engine stopped {}", c.games, c.in_set, sk(Skip::Illusion), sk(Skip::Unasked), sk(Skip::Capped), sk(Skip::EngineStop));
    println!("games with a completed side (skipped with random lead order) {}; sides read mirrored {}", c.completed_skipped, c.sides_mirrored);
    println!("decisions: engine {}, replay {}; missing {}, extra {} (must be 0)", c.engine_decisions, c.replay_decisions, c.missing, c.extra);
    println!("entries different by field (must be 0): {}", show(&c.different));
    println!("array mismatches by column (must be 0): {}", show(&c.mismatches));
    let fields: Vec<&str> = c.state_fields.iter().copied().collect();
    println!(
        "array mismatches in {} games; with sides as played: {} where the read State equals the engine's (must be 0), {} where it differs in HP only, {} where it differs otherwise (fields: {})",
        c.mismatch_games.len(),
        c.mismatch_state_same,
        c.mismatch_hp_only,
        c.mismatch_state_differs,
        if fields.is_empty() { "none".to_string() } else { fields.join(", ") }
    );
    println!("compared inside the public tolerance: {}; by move: {}", show(&c.tolerated), show(&c.tolerated_moves));
    println!("exempt elements skipped by rule and column: {}", show(&c.exempt));
    println!("open check failures: replay {}, engine {} (must be 0)", c.open_check, c.engine_check);
    println!("labels: pair played outside the allowed pairs {}, label pair different from the pair played {} (must be 0)", c.pair_outside, c.pair_differs);
    println!(
        "cuts by cause (must be 0): {}; games left out by reason (must be 0): {}; left out by design: {}",
        show(&c.cuts),
        show(&c.left_out),
        show(&c.left_by_design)
    );
    println!("label classes: full {}, part {}, unseen {} (of which widened {})", c.classes[0], c.classes[1], c.classes[2], c.widened);
    println!("second read: batch hash differences {} (must be 0)", c.reread);
    println!("relabelling done twice: observations not given back {}, pairs not given back {} (must be 0)", c.relabel_faults, c.relabel_pair_faults);
    for e in &c.examples {
        println!("  example: {}", e);
    }
    println!("seconds {:.1}", secs);
    let must: u64 = sk(Skip::Capped) as u64
        + c.missing
        + c.extra
        + c.different.values().sum::<u64>()
        + c.mismatches.values().sum::<u64>()
        + c.open_check
        + c.engine_check
        + c.pair_outside
        + c.pair_differs
        + c.cuts.values().sum::<usize>() as u64
        + c.left_out.values().sum::<usize>() as u64
        + c.reread
        + c.relabel_faults
        + c.relabel_pair_faults;
    if stopped {
        println!("stopped after {} of {} games: not a pass", c.games, o.games);
        std::process::exit(2);
    }
    let mut last = if must == 0 {
        "PASS".to_string()
    } else {
        format!("FAIL: {} counts that must be 0 ({} array mismatches where the read State differs from the engine's)", must, c.mismatch_state_differs)
    };
    if o.random_leads && c.completed_skipped * 2 > c.in_set {
        last.push_str(&format!("; more than half the games skipped for a completed side ({} of {})", c.completed_skipped, c.in_set));
    }
    println!("{}", last);
    if must != 0 {
        std::process::exit(1);
    }
}
