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
//! in public mode the shares of a Pokémon's current HP inside the bound its shown percent allows, the HP and
//! the HP-dependent move powers inside a fixed tolerance), the open check on both batches, the labels against the
//! pair played, and a second read of the same set. With `--lead-order random` a side whose leads stood
//! against roster order is read mirrored, and the engine's observation is relabelled before the comparison;
//! games with a member that never came out are skipped there. Games with an Illusion user (the reader refuses
//! them) are skipped.
//!
//! Every compared observation is classed by how the read State differs from the engine's (relabelled into
//! the read's frame), by the reader's own State comparison with its named exemptions: equal; HP only (HP as
//! a percent: every path an HP value the shown percent explains); named fills only; other. Mismatches and
//! decision-structure differences fail in the equal and the other class; in the HP-only class the
//! observation mismatches are counted as caused by HP the log does not show; in the named class they are
//! counted under the names. A cut fails unless its point is in the named class. Exit 1 when a count that
//! must be 0 is not; 2 on bad arguments or a stopped run.

use cg_engine::sim::data::Overrides;
use cg_engine::sim::state::State;
use env::doubles::open::DOpenBufs;
use env::doubles::replays::{silent_panics, trace_lines, DReplayLabelBufs, DReplays, Record, MAX_REPLAY_BYTES};
use env::doubles::{layout, DConfig, DCounters, DCtx, DSlot, N_PAIRS};
use env::pool::{Chunks, Pool, Shards};
use env::ruleset::{GameType, Ruleset, DEFAULT_DOUBLES};
use env::teams::{mix, read_file, TeamPool};
use ingest::build::{build, Built, Fill, DAMAGE_PERCENT, EXEMPT_TABLE, FILL_RULES, GATE_CASES, HP_PERCENT};
use ingest::diff::{all_diffs, Diff};
use ingest::follow::{is_illusion_user, Kind};
use ingest::game::{Cut, Replay};
use ingest::gates::state::{classify, percent_damage, public_hp, StateCounts};
use ingest::hp;
use ingest::line::Hp;
use ingest::mirror::Relabel;
use ingest::write::HpMode;
use obs::doubles::layout::{self as ol, Col};
use obs::doubles::open::{check, DOpen, OpenEntries, ACTION, ACTION_COLS, ARRAYS, FIELD_COLS, LAST, LAST_COLS, N_ACT, POS, POS_COLS, ROW, ROW_COLS, SLOT_COLS};
use players::Rng;
use std::collections::{BTreeMap, BTreeSet};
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
    /// the engine's State at the decision
    state: Box<State>,
}

struct EngGame {
    number: usize,
    record: Record,
    /// the engine's picks: team slot k of side s is roster member `picks[s][k]`
    picks: [[u8; 4]; 2],
    /// a side whose leads stood against roster order
    mirror: [bool; 2],
    decisions: Vec<EngDec>,
    /// the engine's State before each step, then after the last (read step k stands at `states[k - 1]`)
    states: Vec<State>,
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
    let states: Vec<State> = std::iter::once(trace.start.0).chain(trace.steps.iter().map(|t| t.after)).collect();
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
    Ok(EngGame { number: i, record, picks, mirror: [picks[0][0] > picks[0][1], picks[1][0] > picks[1][1]], decisions, states })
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

/// Columns compared inside a fixed tolerance in public mode, and the tolerance.
fn tolerance(name: &str, mv: i32) -> Option<(&'static str, f32, f32)> {
    match name {
        "rows.hp" => Some(("rows.hp", 0.01, 0.0)),
        "rows.moves.power" if hp_power_move(mv).is_some() => Some(("rows.moves.power", 0.02, 0.03)),
        "actions.power" if hp_power_move(mv).is_some() => Some(("actions.power", 0.02, 0.03)),
        _ => None,
    }
}

/// The fixed tolerance, printed beside the HP bound's count.
fn old_fixed(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.02 + 0.03 * a.max(b)
}

/// The columns that are a share of one Pokémon's current HP, and their upper clip.
fn share_clip(name: &str) -> Option<f32> {
    let (t, n) = match name {
        "positions.best_hit" => (POS_COLS, "best_hit"),
        "actions.damage" => (ACTION_COLS, "damage"),
        "actions.damage_max" => (ACTION_COLS, "damage_max"),
        "actions.switch_hit" => (ACTION_COLS, "switch_hit"),
        "actions.switch_taken" => (ACTION_COLS, "switch_taken"),
        _ => return None,
    };
    t.iter().find(|c| c.name == n).map(|c| c.hi)
}

/// The row (0..6 the observing seat's, 6..12 the other's) of the Pokémon whose current HP element `i` of
/// array `k` divides by, read from observation `d` as `obs/src/doubles/mod.rs` fills it: `best_hit` of
/// position p over the opposing left, right (`Ctx::positions`); `damage`, `damage_max` over the foe left,
/// foe right and the ally of the action's position; `switch_hit` over the foe left, right; `switch_taken`
/// over the incoming Pokémon (`Ctx::actions`). Each column names one Pokémon.
fn share_row(d: &DOpen, k: usize, i: usize) -> Option<usize> {
    let row_at = |p: usize| usize::try_from(d.pos_rows[p]).ok();
    match k {
        3 => {
            let (p, c) = (i / POS, i % POS);
            let j = (c - col(POS_COLS, "best_hit").0) % 2;
            row_at(if p < 2 { 2 + j } else { j })
        }
        8 => {
            let (p, a, c) = (i / (N_ACT * ACTION), (i / ACTION) % N_ACT, i % ACTION);
            let g = group(ACTION_COLS, c);
            let j = c - col(ACTION_COLS, g).0;
            match g {
                "damage" | "damage_max" => row_at(if j < 2 { 2 + j } else { 1 - p }),
                "switch_hit" => row_at(2 + j),
                "switch_taken" => {
                    let s = a.checked_sub(40)?;
                    let (bs, _) = col(ROW_COLS, "brought_slot");
                    (0..6).find(|&r| d.rows[r][bs + s] == 1.0)
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// The HP values of the engine's Pokémon at `row` (relative to seat `w`) that print the percent it shows,
/// by the reader's own rule (`ingest::hp`); None when it has fainted.
fn shown_span(state: &cg_engine::sim::state::State, picks: &[[u8; 4]; 2], w: usize, row: usize) -> Option<(u16, u16)> {
    let side = if row < 6 { w } else { 1 - w };
    let slot = picks[side].iter().position(|&x| x as usize == row % 6)?;
    let m = &state.sides[side].mons[slot];
    match hp::public(m.hp, m.maxhp) {
        Hp::Value { hp: v, color, .. } => hp::values(v, color, m.maxhp),
        Hp::Fainted => None,
    }
}

/// Two values of a share of one Pokémon's current HP agree when the HP values that show its percent,
/// `lo..=hi`, explain the gap: the larger at most the smaller times `hi / lo` plus 0.005, or one of them at
/// the column's clip and the other times `hi / lo` reaching it.
fn inside_hp_bound(a: f32, b: f32, lo: u16, hi: u16, clip: f32) -> bool {
    let r = hi as f64 / lo.max(1) as f64;
    let (a, b, clip) = (a as f64, b as f64, clip as f64);
    let (mn, mx) = (a.min(b), a.max(b));
    mx <= mn * r + 0.005 || ((a == clip || b == clip) && mn * r >= clip)
}

/// The name of an observation array in the exempt table's columns: the table's `mask` is the array `pair_mask`.
fn table_col(name: &str) -> &str {
    if name == "pair_mask" {
        "mask"
    } else {
        name
    }
}

/// The fill rules whose exempt columns hold the element, for the Pokémon it is about.
fn exempt_by(e: &Elem, fills: &[Fill], seat: usize, state: &State, order: &[[u8; 4]; 2]) -> Option<&'static str> {
    for f in fills {
        let Some(x) = EXEMPT_TABLE.iter().find(|x| x.rule == f.rule) else { continue };
        if !x.columns.contains(&table_col(&e.name)) {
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

// --------------------------------------------------------------------------------------------- State classes

/// How the read State differs from the engine's, by the reader's own State comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cls {
    /// no path differs
    Equal = 0,
    /// every path an HP value the shown percent explains (HP as a percent only)
    Hp = 1,
    /// every path exempt by name in the reader's comparison
    Named = 2,
    /// anything else
    Other = 3,
}

const CLASSES: [(Cls, &str); 4] = [(Cls::Equal, "equal"), (Cls::Hp, "HP only"), (Cls::Named, "named fills only"), (Cls::Other, "other")];

/// The class of one read State, with what the summary needs of it.
#[derive(Clone, Debug)]
struct SClass {
    cls: Cls,
    /// named fills only: the reader's names
    names: Vec<String>,
    /// HP only: damage amounts among the paths, and damage amounts with no HP value
    damage: bool,
    damage_only: bool,
    /// other: the fields of the paths left
    fields: Vec<&'static str>,
    /// HP values outside what the shown percent and its fill explain (paths)
    hp_outside: u64,
    /// other: the paths left
    rest: Vec<Diff>,
}

impl SClass {
    fn of(cls: Cls) -> SClass {
        SClass { cls, names: Vec::new(), damage: false, damage_only: false, fields: Vec::new(), hp_outside: 0, rest: Vec::new() }
    }

    /// No State to compare: the other class, the reason as its field.
    fn no_state(why: &'static str) -> SClass {
        SClass { fields: vec![why], ..SClass::of(Cls::Other) }
    }
}

/// The id of a rule of the reader's tables from its text (the text itself for a name outside them).
fn rule_id(text: &str) -> &str {
    FILL_RULES.iter().chain(GATE_CASES).find(|r| r.1 == text).map_or(text, |r| r.0)
}

/// The read State (`built`) against the engine's (in the read's frame) as `ingest_games` compares them: every
/// path, then with HP as a percent the reader's rules for the HP and the damage amounts a percent log shows,
/// then its exemptions by name (`classify`, with the queue rule at a replace in the middle of a turn).
fn state_class(built: &Built, eng: &State, public: bool, mid: bool) -> SClass {
    let raw = all_diffs(&built.state, eng);
    if raw.is_empty() {
        return SClass::of(Cls::Equal);
    }
    let mut s = SClass::of(Cls::Other);
    let mut sc = StateCounts::default();
    let mut names: BTreeMap<String, usize> = BTreeMap::new();
    let raw = if public {
        let hp_at: Vec<String> = raw.iter().filter(|d| d.field == "mon.hp").map(|d| d.at.clone()).collect();
        let out = public_hp(&built.state, eng, raw, &mut sc);
        // the percent rule puts a path of its own at each HP it does not explain
        let outside: Vec<String> = out.iter().filter(|d| d.field != "mon.hp" && d.field.starts_with("mon.hp")).map(|d| d.at.clone()).collect();
        s.hp_outside = outside.len() as u64;
        let inside = hp_at.iter().filter(|a| !outside.contains(a)).count();
        if inside > 0 {
            names.insert(HP_PERCENT.to_string(), inside);
        }
        percent_damage(built, eng, out, &mut sc, &mut |_: String, _: String| {}, "")
    } else {
        raw
    };
    let (mut exempt, mut proposed, mut outside) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
    let rest = classify(raw, &built.fills, &mut exempt, &mut proposed, &mut outside, mid.then_some(eng), &built.state, eng);
    for (k, n) in sc.exempt.into_iter().chain(exempt) {
        if n > 0 {
            *names.entry(rule_id(&k).to_string()).or_default() += n;
        }
    }
    if !rest.is_empty() || names.is_empty() {
        let f: BTreeSet<&'static str> = rest.iter().map(|d| d.field).collect();
        s.fields = if f.is_empty() { vec!["paths left with no name"] } else { f.into_iter().collect() };
        s.rest = rest;
        return s;
    }
    if public && names.keys().all(|k| k.as_str() == HP_PERCENT || k.as_str() == DAMAGE_PERCENT) {
        let damage = names.contains_key(DAMAGE_PERCENT);
        return SClass { damage, damage_only: damage && !names.contains_key(HP_PERCENT), ..SClass::of(Cls::Hp) };
    }
    SClass { names: names.into_keys().collect(), ..SClass::of(Cls::Named) }
}

/// Two sides of four, the first two of each on the field.
fn st4() -> State {
    let mut s = State { active_n: 2, team_n: 4, ..State::default() };
    for sd in s.sides.iter_mut() {
        sd.active = [0, 1];
    }
    s
}

fn built_of(state: State, fills: Vec<Fill>) -> Built {
    Built { state, fills, ranges: Vec::new() }
}

/// The engine's State with side 2's first Pokémon at 151 of 200 HP (75%: 150 and 151 show it, the fill is
/// 150), and the read State with it at `read_hp`.
fn hp_pair(read_hp: u16) -> (Built, State) {
    let mut eng = st4();
    eng.sides[1].mons[0].hp = 151;
    eng.sides[1].mons[0].maxhp = 200;
    let mut read = eng;
    read.sides[1].mons[0].hp = read_hp;
    (built_of(read, Vec::new()), eng)
}

/// The read State with a hidden target location at a Pokémon off the field, the fill that names it, and
/// with `other` a status that differs too.
fn fill_pair(other: bool) -> (Built, State) {
    let mut eng = st4();
    eng.sides[0].mons[2].last_move_tloc = 1;
    let mut read = eng;
    read.sides[0].mons[2].last_move_tloc = -1;
    if other {
        read.sides[0].mons[3].status = cg_engine::sim::data::Status::Brn;
    }
    (built_of(read, vec![Fill::new(ingest::build::TLOC_NOT_SHOWN, 0, 2)]), eng)
}

/// Made-up State pairs of known class put through the classing before a run: the ones it gets wrong.
fn class_faults() -> u64 {
    let s = st4();
    let eq = built_of(s, Vec::new());
    let (hp_in, hp_eng) = hp_pair(150);
    let (hp_out, hp_eng2) = hp_pair(140);
    let (named, named_eng) = fill_pair(false);
    let (other, other_eng) = fill_pair(true);
    let cases: [(&Built, &State, bool, Cls); 8] = [
        (&eq, &s, false, Cls::Equal),
        (&eq, &s, true, Cls::Equal),
        (&hp_in, &hp_eng, true, Cls::Hp),
        (&hp_in, &hp_eng, false, Cls::Other),
        (&hp_out, &hp_eng2, true, Cls::Other),
        (&named, &named_eng, false, Cls::Named),
        (&named, &named_eng, true, Cls::Named),
        (&other, &other_eng, false, Cls::Other),
    ];
    cases.iter().filter(|(b, e, public, want)| state_class(b, e, *public, false).cls != *want).count() as u64
}

/// The State the reader builds at a step of a game (with the values each fill rule set and the damage
/// ranges), as the replay environment builds it.
fn read_built(rp: &Replay, step: usize, ov: &Overrides) -> Result<Built, String> {
    let s = rp.step(step).filter(|_| step >= 1).ok_or("no step")?;
    let (Some(d), Some(rec)) = (&s.decision, &s.record) else { return Err("no decision".into()) };
    let order = [rp.picks()[0].order, rp.picks()[1].order];
    build(rec, [&rp.sheets()[0][..], &rp.sheets()[1][..]], &order, d, ov)
}

/// The class of the point where a game was cut: the State the reader builds at the cut step against the
/// engine's at the same step.
fn cut_class(rp: &Replay, cut: &Cut, e: &EngGame, public: bool, ov: &Overrides) -> SClass {
    step_class(rp, cut.step, e, public, ov)
}

/// The class of a read step: the State the reader builds there against the engine's at the same step.
fn step_class(rp: &Replay, step: usize, e: &EngGame, public: bool, ov: &Overrides) -> SClass {
    let Some(eng) = step.checked_sub(1).and_then(|k| e.states.get(k)) else { return SClass::no_state("no engine State at the step") };
    let Ok(built) = read_built(rp, step, ov) else { return SClass::no_state("no State read at the step") };
    let eng = Relabel::new(&e.picks, rp.picks()).state(eng);
    let mid = rp.step(step).and_then(|s| s.decision.as_ref()).map_or(false, |d| d.kind == Kind::MidReplace);
    state_class(&built, &eng, public, mid)
}

/// The counts of one class.
#[derive(Clone, Debug, Default)]
struct ClassCounts {
    observations: u64,
    /// observations with an observation mismatch or a decision-structure difference
    differing: u64,
    /// observation mismatches by column
    mismatches: BTreeMap<String, u64>,
    /// HP only: the mismatches of action columns by the action's move
    moves: BTreeMap<String, u64>,
    /// share columns inside the HP bound
    bound: BTreeMap<String, u64>,
    /// decision-structure differences by kind
    structure: BTreeMap<String, u64>,
    /// games cut at a point of this class, by cause
    cuts: BTreeMap<String, u64>,
    /// equal: mismatches the HP bound, a tolerance or an exempt column would have passed
    passed_before: u64,
    /// HP only: observations whose State differs in damage amounts too, and in damage amounts only
    damage: u64,
    damage_only: u64,
    /// HP only: mismatches in a column that does not read HP (failed), by column
    not_hp: BTreeMap<String, u64>,
    /// other: elements inside the fixed public tolerance (failed with the rest), by group
    tolerated: BTreeMap<String, u64>,
    /// other: observations with no element and no structure that differs (failed: the State differs)
    state_only: u64,
}

impl ClassCounts {
    fn add(&mut self, o: &ClassCounts) {
        self.observations += o.observations;
        self.differing += o.differing;
        self.passed_before += o.passed_before;
        self.damage += o.damage;
        self.damage_only += o.damage_only;
        self.state_only += o.state_only;
        for (a, b) in [(&mut self.mismatches, &o.mismatches), (&mut self.moves, &o.moves), (&mut self.bound, &o.bound), (&mut self.structure, &o.structure), (&mut self.cuts, &o.cuts), (&mut self.not_hp, &o.not_hp), (&mut self.tolerated, &o.tolerated)] {
            for (k, v) in b {
                *a.entry(k.clone()).or_default() += v;
            }
        }
    }

    fn mismatch_sum(&self) -> u64 {
        self.mismatches.values().sum()
    }

    fn structure_sum(&self) -> u64 {
        self.structure.values().sum()
    }

    fn cut_sum(&self) -> u64 {
        self.cuts.values().sum()
    }

    fn not_hp_sum(&self) -> u64 {
        self.not_hp.values().sum()
    }
}

/// A State field of the other class: observations (and cut points) where it differs, all of which fail, those
/// with an observation or structure difference too, and the first game of each.
#[derive(Clone, Debug, Default)]
struct FieldCount {
    seen: u64,
    differing: u64,
    first: Option<usize>,
    first_differing: Option<usize>,
}

fn first(x: &mut Option<usize>, g: usize) {
    *x = Some(x.map_or(g, |f| f.min(g)));
}

#[derive(Default)]
struct Counts {
    games: usize,
    skipped: BTreeMap<Skip, usize>,
    completed_skipped: usize,
    in_set: usize,
    engine_decisions: u64,
    replay_decisions: u64,
    /// engine decisions not read in a game that was not cut
    missing: u64,
    /// decisions the reader asks and the engine did not (each counted under the class of its step)
    extra: u64,
    /// by class, and the named class by its names
    cls: [ClassCounts; 4],
    named: BTreeMap<String, ClassCounts>,
    other_fields: BTreeMap<&'static str, FieldCount>,
    /// HP values the shown percent and its fill do not explain (paths, per decision)
    hp_outside: u64,
    tolerated: BTreeMap<String, u64>,
    tolerated_moves: BTreeMap<String, u64>,
    /// share columns inside the HP bound, and of those the ones the fixed tolerance also passes
    hp_bound: BTreeMap<String, (u64, u64)>,
    /// in the other class: share columns outside the HP bound, and those with no bound (no Pokémon, or fainted)
    share_outside: BTreeMap<String, u64>,
    share_outside_moves: BTreeMap<String, u64>,
    hp_no_span: BTreeMap<String, u64>,
    /// in the other class: elements in a fill's exempt columns, by rule and column
    exempt: BTreeMap<String, u64>,
    open_check: u64,
    engine_check: u64,
    /// cuts no class can be given to (before the first decision)
    cuts_unclassed: BTreeMap<String, usize>,
    left_out: BTreeMap<String, usize>,
    left_by_design: BTreeMap<String, usize>,
    classes: [u64; 3],
    widened: u64,
    reread: u64,
    state_examples: usize,
    relabel_faults: u64,
    relabel_pair_faults: u64,
    /// the State the tool rebuilds for the damage ranges differs from the replay environment's
    rebuild_faults: u64,
    /// decisions whose engine State is not the one at the read step (printed)
    step_map: u64,
    sides_mirrored: usize,
    /// made-up State pairs the classing puts in the wrong class (checked before the run)
    class_faults: u64,
    examples: Vec<String>,
}

impl Counts {
    fn example(&mut self, max: usize, text: String) {
        if self.examples.len() < max {
            self.examples.push(text);
        }
    }

    /// Compared observations that no class counted: two per decision the engine asked.
    fn unclassed(&self) -> u64 {
        let classed: u64 = self.cls.iter().map(|x| x.observations).sum();
        (2 * (self.replay_decisions - self.extra)).abs_diff(classed)
    }

    /// Every count that must be 0, summed. HP values outside their span are left out: each is also in the
    /// other class, so the run fails on them there and on their own line.
    fn must(&self) -> u64 {
        let (eq, hp, oth) = (&self.cls[Cls::Equal as usize], &self.cls[Cls::Hp as usize], &self.cls[Cls::Other as usize]);
        self.skipped.get(&Skip::Capped).copied().unwrap_or(0) as u64
            + self.missing
            + eq.mismatch_sum()
            + eq.structure_sum()
            + eq.cut_sum()
            + hp.not_hp_sum()
            + hp.structure_sum()
            + hp.cut_sum()
            + oth.mismatch_sum()
            + oth.structure_sum()
            + oth.cut_sum()
            + oth.state_only
            + self.class_faults
            + self.open_check
            + self.engine_check
            + self.cuts_unclassed.values().sum::<usize>() as u64
            + self.left_out.values().sum::<usize>() as u64
            + self.reread
            + self.relabel_faults
            + self.relabel_pair_faults
            + self.rebuild_faults
    }

    /// The sum, HP values outside their span, and every compared observation in a class.
    fn passes(&self) -> bool {
        self.must() == 0 && self.hp_outside == 0 && self.unclassed() == 0
    }
}

/// The engine's side of a decision: its State and picks (the HP bound of the share columns).
struct EngAt<'a> {
    state: &'a cg_engine::sim::state::State,
    picks: &'a [[u8; 4]; 2],
}

/// What the comparison made of one element that differs.
#[derive(Clone, Debug, PartialEq)]
enum Verdict {
    /// a share of a Pokémon's current HP inside the bound its shown percent allows; whether the old fixed
    /// tolerance passes it too
    Bound(bool),
    /// inside the fixed public tolerance: the group, and the move of a power column
    Tol(&'static str, Option<&'static str>),
    /// in an exempt column of a fill at the Pokémon it is about
    Exempt(&'static str),
    /// a mismatch; for a share column, the HP bound it fell outside (None inside: no bound)
    Miss(Option<Option<(u16, u16)>>),
}

/// One element of an observation that differs.
#[derive(Clone, Debug)]
struct Out {
    /// the column group (`rows.moves.power`, `actions.damage`, `pair_mask`, ...)
    col: String,
    /// the group with the move for a power column of an HP-dependent move
    name: String,
    /// the move of an action column (`none` when the action has none)
    action_move: Option<String>,
    /// a power column of a move whose power reads HP
    hp_power: bool,
    verdict: Verdict,
    example: String,
}

/// The columns that read HP (the public rows of the exempt table): `rows.hp`, the five share columns and
/// the power of a move whose power reads HP.
fn reads_hp(out: &Out) -> bool {
    out.col == "rows.hp" || share_clip(&out.col).is_some() || out.hp_power
}

/// Compares one replay observation with the engine's (relabelled): every element that differs, with what
/// the public tolerances and the fills' exempt columns make of it.
#[allow(clippy::too_many_arguments)]
fn compare(o: &Opts, eng: &DOpen, mine: &DOpen, seat: usize, fills: &[Fill], state: &State, order: &[[u8; 4]; 2], at: &EngAt, what: &str) -> Vec<Out> {
    let mut outs = Vec::new();
    let (a, b) = (eng.view(), mine.view());
    let fl = || fills.iter().map(|f| format!("{} p{} {} {:?}", f.rule, f.side + 1, f.at, f.mv)).collect::<Vec<String>>().join(", ");
    let floats: [(usize, &[f32], &[f32]); 6] = [(0, a.rows, b.rows), (2, a.field, b.field), (3, a.positions, b.positions), (5, a.last, b.last), (7, a.context, b.context), (8, a.actions, b.actions)];
    for (k, x, y) in floats {
        for (i, (u, v)) in x.iter().zip(y).enumerate() {
            if u.to_bits() == v.to_bits() {
                continue;
            }
            let e = elem(mine, k, i);
            let action_move = (k == 8).then(|| if e.mv > 0 { cg_engine::sim::data::MoveId(e.mv as u16).id().to_string() } else { "none".to_string() });
            // a share column outside its HP bound: Some(the bound), or Some(None) when it has none
            let mut outside: Option<Option<(u16, u16)>> = None;
            let mut verdict = None;
            if o.hp == Cfg::Public {
                if let Some(clip) = share_clip(&e.name) {
                    match share_row(eng, k, i).and_then(|r| shown_span(at.state, at.picks, seat, r)) {
                        Some((lo, hi)) if inside_hp_bound(*u, *v, lo, hi, clip) => verdict = Some(Verdict::Bound(old_fixed(*u, *v))),
                        span => outside = Some(span),
                    }
                } else if let Some((g, abs, rel)) = tolerance(&e.name, e.mv) {
                    if (u - v).abs() <= abs + rel * u.max(*v) {
                        verdict = Some(Verdict::Tol(g, hp_power_move(e.mv).filter(|_| g.ends_with("power"))));
                    }
                }
            }
            let verdict = verdict.or_else(|| exempt_by(&e, fills, seat, state, order).map(Verdict::Exempt)).unwrap_or(Verdict::Miss(outside));
            let hp_power = hp_power_move(e.mv).filter(|_| e.name.ends_with("power"));
            let name = match hp_power {
                Some(n) => format!("{} ({})", e.name, n),
                None => e.name.clone(),
            };
            let bound = match outside {
                Some(Some((lo, hi))) => format!(" (outside the HP bound, HP {} to {}, move {})", lo, hi, action_move.as_deref().unwrap_or("none")),
                Some(None) => " (no HP bound)".to_string(),
                None => String::new(),
            };
            let example = format!("{}: {} element {} {:?} {:?}: engine {} replay {}{}; fills [{}]", what, name, i, e.row, e.pos, u, v, bound, fl());
            outs.push(Out { col: e.name, name, action_move, hp_power: hp_power.is_some(), verdict, example });
        }
    }
    let ints: [(usize, &[i32], &[i32]); 4] = [(1, a.row_ids, b.row_ids), (4, a.pos_rows, b.pos_rows), (6, a.last_ids, b.last_ids), (9, a.action_ids, b.action_ids)];
    for (k, x, y) in ints {
        for (i, (u, v)) in x.iter().zip(y).enumerate() {
            if u != v {
                let e = elem(mine, k, i);
                let action_move = (k == 9).then(|| if *u > 0 { cg_engine::sim::data::MoveId(*u as u16).id().to_string() } else { "none".to_string() });
                let example = format!("{}: {} element {}: engine {} replay {}", what, e.name, i, u, v);
                outs.push(Out { col: e.name.clone(), name: e.name, action_move, hp_power: false, verdict: Verdict::Miss(None), example });
            }
        }
    }
    // the pair mask is the seat's: a fill at either of its positions whose exempt columns name it
    for (i, (u, v)) in a.pair_mask.iter().zip(b.pair_mask).enumerate() {
        if u != v {
            let at = |p: usize| Elem { name: "pair_mask".into(), row: None, pos: Some((0, p)), mv: 0 };
            let rule = exempt_by(&at(0), fills, seat, state, order).or_else(|| exempt_by(&at(1), fills, seat, state, order));
            let example = format!("{}: pair_mask element {}: engine {} replay {}; fills [{}]", what, i, u, v, fl());
            outs.push(Out { col: "pair_mask".into(), name: "pair_mask".into(), action_move: None, hp_power: false, verdict: rule.map_or(Verdict::Miss(None), Verdict::Exempt), example });
        }
    }
    outs
}

/// Counts one compared observation under the class of its read State: its elements that differ and its
/// decision-structure differences.
fn tally(c: &mut Counts, o: &Opts, s: &SClass, outs: &[Out], structure: &[String], game: usize) {
    let hp = s.cls == Cls::Hp;
    let mut cc = ClassCounts { observations: 1, damage: (hp && s.damage) as u64, damage_only: (hp && s.damage_only) as u64, ..ClassCounts::default() };
    for out in outs {
        match (s.cls, &out.verdict) {
            // the States are equal: every element that differs fails
            (Cls::Equal, v) => {
                *cc.mismatches.entry(out.name.clone()).or_default() += 1;
                cc.passed_before += !matches!(v, Verdict::Miss(_)) as u64;
                if cc.mismatches[&out.name] <= 3 {
                    c.example(o.examples, out.example.clone());
                }
            }
            // the State differs outside every class that explains it: every element that differs fails, also
            // inside the HP bound, a tolerance or a fill's exempt columns (each counted there too)
            (Cls::Other, v) => {
                *cc.mismatches.entry(out.name.clone()).or_default() += 1;
                match v {
                    Verdict::Bound(_) => *cc.bound.entry(out.col.clone()).or_default() += 1,
                    Verdict::Tol(g, _) => *cc.tolerated.entry(g.to_string()).or_default() += 1,
                    Verdict::Exempt(rule) => *c.exempt.entry(format!("{} {}", rule, out.col)).or_default() += 1,
                    Verdict::Miss(Some(Some(_))) => {
                        *c.share_outside.entry(out.col.clone()).or_default() += 1;
                        if let Some(m) = &out.action_move {
                            *c.share_outside_moves.entry(m.clone()).or_default() += 1;
                        }
                    }
                    Verdict::Miss(Some(None)) => *c.hp_no_span.entry(out.col.clone()).or_default() += 1,
                    Verdict::Miss(None) => {}
                }
                if cc.mismatches[&out.name] <= 3 {
                    c.example(o.examples, out.example.clone());
                }
            }
            (_, Verdict::Bound(old)) => {
                let x = c.hp_bound.entry(out.col.clone()).or_default();
                x.0 += 1;
                x.1 += *old as u64;
                *cc.bound.entry(out.col.clone()).or_default() += 1;
            }
            (_, Verdict::Tol(g, mv)) => {
                *c.tolerated.entry(g.to_string()).or_default() += 1;
                if let Some(m) = mv {
                    *c.tolerated_moves.entry(m.to_string()).or_default() += 1;
                }
            }
            // caused by HP the log does not show, in a column that reads HP; any other column fails
            (Cls::Hp, _) if reads_hp(out) => {
                *cc.mismatches.entry(out.col.clone()).or_default() += 1;
                if let Some(m) = &out.action_move {
                    *cc.moves.entry(m.clone()).or_default() += 1;
                }
            }
            (Cls::Hp, _) => {
                *cc.not_hp.entry(out.name.clone()).or_default() += 1;
                if cc.not_hp[&out.name] <= 3 {
                    c.example(o.examples, out.example.clone());
                }
            }
            (Cls::Named, _) => *cc.mismatches.entry(out.name.clone()).or_default() += 1,
        }
    }
    for x in structure {
        *cc.structure.entry(x.clone()).or_default() += 1;
    }
    cc.differing = (!cc.mismatches.is_empty() || !cc.not_hp.is_empty() || !cc.structure.is_empty()) as u64;
    if s.cls == Cls::Other {
        // the observation fails whether or not anything in it differs
        cc.state_only = (cc.differing == 0) as u64;
        for &f in &s.fields {
            let x = c.other_fields.entry(f).or_default();
            x.seen += 1;
            first(&mut x.first, game);
            if cc.differing > 0 {
                x.differing += 1;
                first(&mut x.first_differing, game);
            }
        }
    }
    for n in &s.names {
        c.named.entry(n.clone()).or_default().add(&cc);
    }
    c.cls[s.cls as usize].add(&cc);
}

/// Counts a cut game under the class of its cut point, with the engine decisions it left unread.
fn tally_cut(c: &mut Counts, s: &SClass, cause: String, unread: u64, game: usize) {
    let mut cc = ClassCounts::default();
    cc.cuts.insert(cause, 1);
    if unread > 0 {
        cc.structure.insert("engine decisions after the cut".into(), unread);
    }
    tally_point(c, s, cc, game);
}

/// Counts a decision the reader asks and the engine did not, under the class of its step.
fn tally_extra(c: &mut Counts, s: &SClass, game: usize) {
    let mut cc = ClassCounts::default();
    cc.structure.insert("a decision the engine did not ask".into(), 1);
    tally_point(c, s, cc, game);
}

/// Counts a failing point that is not an observation (a cut, an extra decision) under its class.
fn tally_point(c: &mut Counts, s: &SClass, cc: ClassCounts, game: usize) {
    if s.cls == Cls::Other {
        for &f in &s.fields {
            let x = c.other_fields.entry(f).or_default();
            x.seen += 1;
            x.differing += 1;
            first(&mut x.first, game);
            first(&mut x.first_differing, game);
        }
    }
    for n in &s.names {
        c.named.entry(n.clone()).or_default().add(&cc);
    }
    c.cls[s.cls as usize].add(&cc);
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
        *c.cuts_unclassed.entry(format!("{:?} before the first decision", cause)).or_default() += n;
    }
    let ov = pool.overrides();
    let public = o.hp == Cfg::Public;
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
    let mut unread = vec![0u64; n];
    loop {
        r.pending(&mut seat, &mut kind);
        for (s, b) in bufs.iter_mut().enumerate() {
            r.observe_open(Some(s as u8), b.batch(), None).unwrap_or_else(|e| fail(&e));
        }
        hashes.push([bufs[0].hash(), bufs[1].hash()]);
        r.labels(&mut labels.out()).unwrap_or_else(|e| fail(&e));
        if kind.iter().all(|&k| k == 255) {
            for g in (0..n).filter(|&g| !skip[g]) {
                unread[g] = (eg[g].decisions.len() - at[g].min(eg[g].decisions.len())) as u64;
            }
            break;
        }
        for g in (0..n).filter(|&g| kind[g] != 255 && !skip[g]) {
            c.replay_decisions += 1;
            let e = &eg[g];
            let Some(d) = e.decisions.get(at[g]) else {
                // classed by the read step against the engine's State at that step
                c.extra += 1;
                let step = r.visit(g).map_or(0, |v| v.step);
                let sc = step_class(r.replay(g), step, e, public, ov);
                tally_extra(c, &sc, e.number);
                c.example(o.examples, format!("game {}: a decision the engine did not ask at step {} (class {:?}, names {:?}, fields {:?})", e.number, step, sc.cls, sc.names, sc.fields));
                continue;
            };
            let k = at[g];
            at[g] += 1;
            let v = r.visit(g).expect("a pending visit");
            let rp = r.replay(g);
            let order = [rp.picks()[0].order, rp.picks()[1].order];
            let p = seat[g] as usize;
            let what = format!("game {} decision {}", e.number, k);
            // the read State against the engine's, relabelled into the read's frame
            let eng_state = Relabel::new(&e.picks, rp.picks()).state(&d.state);
            c.step_map += e.states.get(v.step.wrapping_sub(1)).map_or(true, |s| *s != *d.state) as u64;
            let plain = || Built { state: *v.state, fills: v.fills.clone(), ranges: Vec::new() };
            let built = if public {
                match read_built(rp, v.step, ov) {
                    Ok(b) if b.state == *v.state && b.fills == v.fills => b,
                    _ => {
                        c.rebuild_faults += 1;
                        plain()
                    }
                }
            } else {
                plain()
            };
            let sc = state_class(&built, &eng_state, public, v.kind == Kind::MidReplace);
            c.hp_outside += sc.hp_outside;
            // the labels against the pair played (relabelled for a mirrored side): the decision's structure
            let mut dec_structure: Vec<String> = Vec::new();
            let ps = ee_seat(&d.obs[0].1);
            let truth = relabel_pair(d.pair, e.mirror[ps], e.mirror[1 - ps]) as usize;
            let (l, rr) = (truth / 45, truth % 45);
            let la = &labels.left_allowed[g * 45..(g + 1) * 45];
            let ra = &labels.right_allowed[g * 45..(g + 1) * 45];
            let mask = v.mask[p.min(1)];
            if !(la[l] == 1 && ra[rr] == 1 && mask[truth]) {
                dec_structure.push("pair played outside the allowed pairs".into());
                c.example(o.examples, format!("{}: the pair played is not allowed", what));
            }
            if labels.pair[g] != -1 && labels.pair[g] as usize != truth {
                dec_structure.push("label pair different from the pair played".into());
                c.example(o.examples, format!("{}: the label's pair differs from the pair played", what));
            }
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
                // the decision's own structure is counted once, with the pending seat's observation
                let mut structure: Vec<String> = if w == p { dec_structure.clone() } else { Vec::new() };
                for (name, ok) in fields {
                    if !ok {
                        structure.push(name.to_string());
                        c.example(o.examples, format!("{}: seat {} {} differs (engine {:?}, replay {:?})", what, w, name, ee, me));
                    }
                }
                let eng = relabel_obs(eo, e.mirror[w], e.mirror[1 - w]);
                if !same_obs(&relabel_obs(&eng, e.mirror[w], e.mirror[1 - w]), eo) {
                    c.relabel_faults += 1;
                }
                let at = EngAt { state: &d.state, picks: &e.picks };
                let outs = compare(o, &eng, &mine, w, &v.fills, &v.state, &order, &at, &format!("{} seat {}", what, w));
                let differing = c.cls[Cls::Other as usize].differing;
                tally(c, o, &sc, &outs, &structure, e.number);
                if sc.cls == Cls::Other && c.cls[Cls::Other as usize].differing > differing && o.examples > 0 && c.state_examples < o.examples {
                    c.state_examples += 1;
                    let ds: Vec<String> = sc.rest.iter().take(12).map(|x| format!("{} {} built {} engine {}", x.field, x.at, x.a, x.b)).collect();
                    c.example(usize::MAX, format!("{} turn {}: read State against the engine's, paths left: [{}]", what, ee.turn, ds.join("; ")));
                }
            }
        }
        r.step().unwrap_or_else(|e| fail(&e));
    }
    let rep = r.report();
    // each cut classed by its point; the engine decisions a game left unread go with its cut
    for g in 0..n {
        match r.cut(g) {
            Some(cut) => {
                let sc = cut_class(r.replay(g), cut, eg[g], public, ov);
                tally_cut(c, &sc, format!("{:?}", cut.cause), unread[g], eg[g].number);
                c.example(o.examples, format!("game {}: cut {:?} at step {} turn {} (class {:?}, names {:?}, fields {:?})", eg[g].number, cut.cause, cut.step, cut.turn, sc.cls, sc.names, sc.fields));
            }
            None => c.missing += unread[g],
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
    let mut c = Counts { relabel_pair_faults: relabel_pair_faults(), class_faults: class_faults(), ..Counts::default() };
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
    println!("decisions: engine {}, replay {}; engine decisions not read in a game not cut {} (must be 0); decisions the engine did not ask {} (classed below)", c.engine_decisions, c.replay_decisions, c.missing, c.extra);
    println!("observations classed by how the read State differs from the engine's (the reader's State comparison, sides in the read's frame):");
    let public = o.hp == Cfg::Public;
    for (cls, label) in CLASSES {
        let x = &c.cls[cls as usize];
        let gate = match cls {
            Cls::Equal | Cls::Other => " (must be 0)",
            Cls::Hp => " (not failed)",
            Cls::Named => " (counted under the names, not failed)",
        };
        if cls == Cls::Hp && !public {
            println!("  {}: none in an exact-HP run", label);
            continue;
        }
        if cls == Cls::Other {
            println!("  {}: observations {} (each fails), with an observation or structure difference {}, with the State only {}", label, x.observations, x.differing, x.state_only);
        } else {
            println!("  {}: observations {}, with a difference {}", label, x.observations, x.differing);
        }
        match cls {
            Cls::Hp => {
                println!("    share columns inside the HP bound: {}", show(&x.bound));
                println!("    caused by HP the log does not show, in the columns that read HP, by column{}: {}", gate, show(&x.mismatches));
                println!("    of the action columns, by move: {}", show(&x.moves));
                println!("    mismatches in a column that does not read HP, by column (must be 0): {}", show(&x.not_hp));
                println!("    observations whose State differs in damage amounts too {}, in damage amounts and no HP value {}", x.damage, x.damage_only);
                println!("    decision-structure differences (must be 0): {}; cuts by cause (must be 0): {}", show(&x.structure), show(&x.cuts));
            }
            Cls::Other => {
                println!("    elements that differ by column, each failing (must be 0): {}", show(&x.mismatches));
                println!("    of them inside the HP bound: {}; inside the fixed public tolerance: {}; in a fill's exempt columns: see below", show(&x.bound), show(&x.tolerated));
                println!("    decision-structure differences (must be 0): {}; cuts by cause (must be 0): {}", show(&x.structure), show(&x.cuts));
            }
            _ => {
                println!("    observation mismatches by column{}: {}", gate, show(&x.mismatches));
                println!("    decision-structure differences{}: {}; cuts by cause{}: {}", gate, show(&x.structure), gate, show(&x.cuts));
            }
        }
        if cls == Cls::Equal {
            println!("    of the mismatches, passed before by the HP bound, a tolerance or an exempt column: {}", x.passed_before);
        }
        if cls == Cls::Named {
            println!("    by name (an observation or cut with several names counts under each):");
            for (names, y) in &c.named {
                println!("      {}: observations {}, with a difference {}; mismatches by column: {}; decision-structure differences: {}; cuts by cause: {}", names, y.observations, y.differing, show(&y.mismatches), show(&y.structure), show(&y.cuts));
            }
        }
        if cls == Cls::Other {
            let mut fs: Vec<(&&str, &FieldCount)> = c.other_fields.iter().collect();
            fs.sort_by(|a, b| b.1.differing.cmp(&a.1.differing).then(b.1.seen.cmp(&a.1.seen)).then(a.0.cmp(b.0)));
            println!("    State fields that differ (observations and cut points, all failing; with an observation or structure difference; first game):");
            for (f, n) in fs {
                let g = |x: Option<usize>| x.map_or("-".to_string(), |v| v.to_string());
                println!("      {} {} (with a difference {}); first in game {} (with a difference {})", f, n.seen, n.differing, g(n.first), g(n.first_differing));
            }
        }
    }
    if public {
        println!("HP values the shown percent and its fill do not explain, paths by decision (must be 0; their observations are in the other class, so not added to the failing sum): {}", c.hp_outside);
    }
    let bound: BTreeMap<&String, String> = c.hp_bound.iter().map(|(k, (n, old))| (k, format!("{} (old fixed tolerance also {})", n, old))).collect();
    println!("compared inside the HP bound (HP-only and named classes): {}", show(&bound));
    println!("in the other class, share columns outside the HP bound: {}; with no HP bound: {}", show(&c.share_outside), show(&c.hp_no_span));
    println!("  action share columns outside the HP bound by move: {}", show(&c.share_outside_moves));
    println!("compared inside the fixed public tolerance (HP-only and named classes): {}; by move: {}", show(&c.tolerated), show(&c.tolerated_moves));
    println!("in the other class, elements in a fill's exempt columns by rule and column (failing, counted above): {}", show(&c.exempt));
    let total: u64 = c.cls.iter().map(|x| x.observations).sum();
    let share = |k: Cls| if total == 0 { 0.0 } else { 100.0 * c.cls[k as usize].observations as f64 / total as f64 };
    println!(
        "observations by class: equal {:.1}%, HP only {:.1}%, named fills only {:.1}%, other {:.1}%; compared observations no class counted {} (must be 0)",
        share(Cls::Equal),
        share(Cls::Hp),
        share(Cls::Named),
        share(Cls::Other),
        c.unclassed()
    );
    println!("the State classes on made-up States: classed wrong {} (must be 0)", c.class_faults);
    println!("open check failures: replay {}, engine {} (must be 0)", c.open_check, c.engine_check);
    println!(
        "cuts with no class, by cause (must be 0): {}; games left out by reason (must be 0): {}; left out by design: {}",
        show(&c.cuts_unclassed),
        show(&c.left_out),
        show(&c.left_by_design)
    );
    println!("label classes: full {}, part {}, unseen {} (of which widened {})", c.classes[0], c.classes[1], c.classes[2], c.widened);
    println!("second read: batch hash differences {} (must be 0)", c.reread);
    println!("relabelling done twice: observations not given back {}, pairs not given back {} (must be 0)", c.relabel_faults, c.relabel_pair_faults);
    println!("the State rebuilt for the damage ranges differs from the replay environment's {} (must be 0)", c.rebuild_faults);
    println!("decisions whose engine State is not the engine's at the read step {}", c.step_map);
    for e in &c.examples {
        println!("  example: {}", e);
    }
    println!("seconds {:.1}", secs);
    let must = c.must();
    if stopped {
        println!("stopped after {} of {} games: not a pass", c.games, o.games);
        std::process::exit(2);
    }
    let fails = |k: Cls| {
        let x = &c.cls[k as usize];
        x.mismatch_sum() + x.structure_sum() + x.cut_sum()
    };
    let (hp, oth) = (&c.cls[Cls::Hp as usize], &c.cls[Cls::Other as usize]);
    let mut last = if c.passes() {
        "PASS".to_string()
    } else {
        format!(
            "FAIL: {} counts that must be 0 (equal class {}, HP-only {}, other class {} of which observations with the State only {}); HP outside the shown span {} (also in the other class); observations no class counted {}",
            must,
            fails(Cls::Equal),
            hp.not_hp_sum() + hp.structure_sum() + hp.cut_sum(),
            fails(Cls::Other) + oth.state_only,
            oth.state_only,
            c.hp_outside,
            c.unclassed()
        )
    };
    if o.random_leads && c.completed_skipped * 2 > c.in_set {
        last.push_str(&format!("; more than half the games skipped for a completed side ({} of {})", c.completed_skipped, c.in_set));
    }
    println!("{}", last);
    if !c.passes() {
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_healthy_target_bounds_near_one() {
        // 80% of 250 HP: 200 to 202 show it
        let (lo, hi) = hp::values(80, None, 250).unwrap();
        assert_eq!((lo, hi), (200, 202));
        assert!(inside_hp_bound(0.500, 0.509, lo, hi, 2.0));
        assert!(inside_hp_bound(0.509, 0.500, lo, hi, 2.0));
        // the fixed tolerance passes this one; the bound does not
        assert!(old_fixed(0.50, 0.53));
        assert!(!inside_hp_bound(0.50, 0.53, lo, hi, 2.0));
        // full HP is exact: only the 0.005 is left
        let (lo, hi) = hp::values(100, None, 250).unwrap();
        assert_eq!(lo, hi);
        assert!(inside_hp_bound(0.500, 0.5049, lo, hi, 2.0));
        assert!(!inside_hp_bound(0.500, 0.506, lo, hi, 2.0));
    }

    #[test]
    fn a_target_at_one_to_three_hp() {
        let (lo, hi) = hp::values(1, None, 200).unwrap();
        assert_eq!((lo, hi), (1, 3));
        assert!(inside_hp_bound(0.4, 1.2, lo, hi, 2.0));
        assert!(!inside_hp_bound(0.4, 1.3, lo, hi, 2.0));
    }

    #[test]
    fn a_value_at_the_clip() {
        let (lo, hi) = (1, 3);
        assert!(inside_hp_bound(2.0, 0.7, lo, hi, 2.0));
        assert!(inside_hp_bound(0.7, 2.0, lo, hi, 2.0));
        assert!(!inside_hp_bound(2.0, 0.6, lo, hi, 2.0));
    }

    #[test]
    fn a_value_outside() {
        let (lo, hi) = hp::values(50, Some('g'), 300).unwrap();
        assert_eq!((lo, hi), (151, 152));
        assert!(!inside_hp_bound(0.30, 0.32, lo, hi, 2.0));
        assert!(!inside_hp_bound(0.0, 0.01, lo, hi, 2.0));
    }

    #[test]
    fn each_share_column_names_its_pokemon() {
        let mut d = DOpen::default();
        d.pos_rows = [0, 1, 7, 9];
        let (bs, _) = col(ROW_COLS, "brought_slot");
        d.rows[4][bs + 2] = 1.0;
        let best = col(POS_COLS, "best_hit").0;
        // position 0 on the opposing right (expected, then most); position 2 on the opposing left
        assert_eq!(share_row(&d, 3, best + 1), Some(9));
        assert_eq!(share_row(&d, 3, best + 3), Some(9));
        assert_eq!(share_row(&d, 3, 2 * POS + best), Some(0));
        let at = |p: usize, a: usize, name: &str, j: usize| p * N_ACT * ACTION + a * ACTION + col(ACTION_COLS, name).0 + j;
        assert_eq!(share_row(&d, 8, at(1, 0, "damage", 0)), Some(7));
        assert_eq!(share_row(&d, 8, at(1, 0, "damage_max", 2)), Some(0));
        assert_eq!(share_row(&d, 8, at(0, 0, "damage", 2)), Some(1));
        assert_eq!(share_row(&d, 8, at(0, 42, "switch_hit", 1)), Some(9));
        assert_eq!(share_row(&d, 8, at(0, 42, "switch_taken", 0)), Some(4));
        assert_eq!(share_row(&d, 8, at(0, 41, "switch_taken", 0)), None);
        d.pos_rows[3] = -1;
        assert_eq!(share_row(&d, 8, at(0, 42, "switch_hit", 1)), None);
    }

    #[test]
    fn the_span_is_of_the_engines_pokemon() {
        let mut s = cg_engine::sim::state::State::default();
        // roster member 1 of side 2 brought in team slot 2
        let picks = [[0, 1, 2, 3], [4, 3, 1, 0]];
        s.sides[1].mons[2].hp = 5;
        s.sides[1].mons[2].maxhp = 200;
        assert_eq!(shown_span(&s, &picks, 0, 7), Some((4, 5)));
        assert_eq!(shown_span(&s, &picks, 1, 1), Some((4, 5)));
        assert_eq!(shown_span(&s, &picks, 0, 8), None);
        s.sides[1].mons[2].hp = 0;
        assert_eq!(shown_span(&s, &picks, 0, 7), None);
    }

    fn opts(hp: Cfg) -> Opts {
        Opts { games: 0, seed: 1, threads: 1, teams: String::new(), ruleset: None, hp, true_picks: true, random_leads: false, max_steps: 0, max_seconds: 0.0, write_set: None, examples: 0 }
    }

    #[test]
    fn compare_bounds_the_shares_in_public_mode_only() {
        // the foe left is roster member 2 (team slot 0), the foe right roster member 0 (team slot 1)
        let picks = [[0, 1, 2, 3], [2, 0, 1, 3]];
        let mut s = cg_engine::sim::state::State::default();
        let mut set = |side: usize, slot: usize, hp: u16, maxhp: u16| {
            s.sides[side].mons[slot].hp = hp;
            s.sides[side].mons[slot].maxhp = maxhp;
        };
        // seen from seat 0: the foe left at full HP (exact), the foe right at 80% (200 to 202)
        set(1, 0, 250, 250);
        set(1, 1, 200, 250);
        // seen from seat 1 the same rows are side 0's: roster member 2 at 1% (1 to 3), member 0 at 80%
        set(0, 2, 1, 200);
        set(0, 0, 200, 250);
        let mut eng = DOpen::default();
        eng.pos_rows = [0, 1, 8, 6];
        let d = col(ACTION_COLS, "damage").0;
        eng.actions[0][0][d] = 0.5;
        eng.actions[0][0][d + 1] = 0.5;
        let mut mine = eng.clone();
        // 10% more on the foe left, a value inside the shown percent on the foe right
        mine.actions[0][0][d] = 0.55;
        mine.actions[0][0][d + 1] = 0.504;
        let outs = |hp: Cfg, seat: usize, fills: &[Fill]| {
            let at = EngAt { state: &s, picks: &picks };
            compare(&opts(hp), &eng, &mine, seat, fills, &s, &picks, &at, "test")
        };
        let verdicts = |o: &[Out]| o.iter().map(|x| x.verdict.clone()).collect::<Vec<Verdict>>();
        let count = |cls: Cls, o: &[Out]| {
            let mut c = Counts::default();
            tally(&mut c, &opts(Cfg::Public), &SClass::of(cls), o, &[], 0);
            c
        };

        // seat 0: the foe left at full HP leaves no room; the foe right is inside its bound
        let o = outs(Cfg::Public, 0, &[]);
        assert_eq!(verdicts(&o), vec![Verdict::Miss(Some(Some((250, 250)))), Verdict::Bound(true)]);
        // where a class explains the State, the bound passes its element
        let c = count(Cls::Named, &o);
        assert_eq!(c.cls[Cls::Named as usize].mismatches.get("actions.damage"), Some(&1));
        assert_eq!(c.hp_bound.get("actions.damage"), Some(&(1, 1)));
        // in the other class both fail, each counted by what passed it before
        let c = count(Cls::Other, &o);
        let x = &c.cls[Cls::Other as usize];
        assert_eq!((x.mismatches.get("actions.damage"), x.bound.get("actions.damage")), (Some(&2), Some(&1)));
        assert_eq!(c.share_outside.get("actions.damage"), Some(&1));
        assert!(c.hp_no_span.is_empty() && c.hp_bound.is_empty());
        assert_eq!(c.must(), 2);

        // exact mode applies no bound
        assert_eq!(verdicts(&outs(Cfg::Exact, 0, &[])), vec![Verdict::Miss(None), Verdict::Miss(None)]);

        // the other seat reads the other side's Pokémon: 1 to 3 HP explains the 10%
        let o = outs(Cfg::Public, 1, &[]);
        assert_eq!(verdicts(&o), vec![Verdict::Bound(false), Verdict::Bound(true)]);
        assert_eq!(count(Cls::Named, &o).hp_bound.get("actions.damage"), Some(&(2, 1)));

        // the bound comes first: inside it the bound, outside it the fill's exemption
        let fill = Fill { rule: ingest::build::TLOC_NOT_SHOWN, side: 0, at: 0, mv: None, bound: (0, 0), cap: 0 };
        let o = outs(Cfg::Public, 0, &[fill]);
        assert_eq!(verdicts(&o), vec![Verdict::Exempt(ingest::build::TLOC_NOT_SHOWN), Verdict::Bound(true)]);
        // in the other class an element in a fill's exempt columns fails too
        let c = count(Cls::Other, &o);
        assert_eq!((c.exempt.get("tloc_not_shown actions.damage"), c.share_outside.is_empty(), c.must()), (Some(&1), true, 2));
    }

    // ----------------------------------------------------------------------------------------- State classes

    // the made-up States (`st4`, `hp_pair`, `fill_pair`) are the run's own, shared with its self-check
    fn built(state: State, fills: Vec<Fill>) -> Built {
        built_of(state, fills)
    }

    #[test]
    fn equal_states_are_the_equal_class() {
        let s = st4();
        assert_eq!(state_class(&built(s, Vec::new()), &s, true, false).cls, Cls::Equal);
        assert_eq!(state_class(&built(s, Vec::new()), &s, false, false).cls, Cls::Equal);
    }

    #[test]
    fn an_hp_inside_the_shown_span_is_the_hp_class_in_public_runs_only() {
        let (b, eng) = hp_pair(150);
        let s = state_class(&b, &eng, true, false);
        assert_eq!((s.cls, s.hp_outside, s.damage), (Cls::Hp, 0, false));
        // exact runs have no HP class: the HP is a path left
        let s = state_class(&b, &eng, false, false);
        assert_eq!((s.cls, s.fields.clone()), (Cls::Other, vec!["mon.hp"]));
    }

    #[test]
    fn an_hp_outside_the_shown_span_is_the_other_class_and_its_own_count() {
        // 140 of 200 shows 70%
        let (b, eng) = hp_pair(140);
        let s = state_class(&b, &eng, true, false);
        assert_eq!((s.cls, s.hp_outside), (Cls::Other, 1));
        // inside the span but not the fill: the reader's rule does not explain it either
        let (b, eng) = hp_pair(151);
        let mut eng2 = eng;
        eng2.sides[1].mons[0].hp = 150;
        let s = state_class(&b, &eng2, true, false);
        assert_eq!((s.cls, s.hp_outside), (Cls::Other, 1));
    }

    #[test]
    fn a_named_fills_path_alone_is_the_named_class() {
        let (b, eng) = fill_pair(false);
        for public in [false, true] {
            let s = state_class(&b, &eng, public, false);
            assert_eq!((s.cls, s.names.join(" + ")), (Cls::Named, "tloc_not_shown".to_string()));
        }
        // with an HP inside its span as well: named, the HP rule among the names
        let (mut b, mut eng) = fill_pair(false);
        eng.sides[1].mons[0].hp = 151;
        eng.sides[1].mons[0].maxhp = 200;
        b.state.sides[1].mons[0].hp = 150;
        b.state.sides[1].mons[0].maxhp = 200;
        let s = state_class(&b, &eng, true, false);
        assert_eq!((s.cls, s.names.join(" + ")), (Cls::Named, "hp_percent + tloc_not_shown".to_string()));
    }

    #[test]
    fn a_named_fills_path_with_one_other_path_is_the_other_class() {
        let (b, eng) = fill_pair(true);
        let s = state_class(&b, &eng, false, false);
        assert_eq!((s.cls, s.fields.clone()), (Cls::Other, vec!["mon.status"]));
        assert_eq!(s.rest.len(), 1);
        // the fill's path is the reader's exemption, not left
        let (b, eng) = fill_pair(false);
        let mut b2 = b.clone();
        b2.fills.clear();
        assert_eq!(state_class(&b2, &eng, false, false).fields, vec!["mon.last_move_tloc"]);
    }

    #[test]
    fn a_mirrored_side_is_classed_on_the_engine_state_relabelled() {
        use ingest::build::TLOC_NOT_SHOWN;
        use ingest::picks::Picks;
        // side 1's leads stood against roster order: the read numbers them in roster order and exchanges a and b
        let engine = [[1, 0, 2, 3], [0, 1, 2, 3]];
        let read = [
            Picks { order: [0, 1, 2, 3], mirror: true, completed: [false; 4], leads: [1, 0], seen: 4 },
            Picks { order: [0, 1, 2, 3], mirror: false, completed: [false; 4], leads: [0, 1], seen: 4 },
        ];
        let rl = Relabel::new(&engine, &read);
        assert!(!rl.is_identity());
        let mut eng = st4();
        eng.sides[0].mons[0].hp = 10;
        eng.sides[0].mons[0].maxhp = 100;
        eng.sides[0].mons[1].hp = 90;
        eng.sides[0].mons[1].maxhp = 100;
        let mut mine = rl.state(&eng);
        assert_eq!(state_class(&built(mine, Vec::new()), &rl.state(&eng), false, false).cls, Cls::Equal);
        // compared unrelabelled the same States differ
        assert_eq!(state_class(&built(mine, Vec::new()), &eng, false, false).cls, Cls::Other);
        // a fill in the read's frame names its path there
        mine.sides[0].mons[0].last_move_tloc = -2;
        let s = state_class(&built(mine, vec![Fill::new(TLOC_NOT_SHOWN, 0, 0)]), &rl.state(&eng), false, false);
        assert_eq!((s.cls, s.names.join(" + ")), (Cls::Named, "tloc_not_shown".to_string()));
    }

    /// One observation through the comparison: the read State classed against the engine's, the two
    /// observations compared (one element of `actions.effectiveness` differs), counted with `structure`.
    fn through(b: &Built, eng_state: &State, public: bool, structure: &[String]) -> Counts {
        through_col(b, eng_state, public, structure, "effectiveness", 0)
    }

    /// As `through`, with the element in action column `column` of an action whose move id is `mv`.
    fn through_col(b: &Built, eng_state: &State, public: bool, structure: &[String], column: &str, mv: i32) -> Counts {
        let o = opts(if public { Cfg::Public } else { Cfg::Exact });
        let sc = state_class(b, eng_state, public, false);
        let picks = [[0, 1, 2, 3], [0, 1, 2, 3]];
        let mut eng = DOpen::default();
        eng.action_ids[0][0] = mv;
        let mut mine = eng.clone();
        mine.actions[0][0][col(ACTION_COLS, column).0] = 0.5;
        let at = EngAt { state: eng_state, picks: &picks };
        let outs = compare(&o, &eng, &mine, 0, &b.fills, &b.state, &picks, &at, "test");
        let mut c = Counts::default();
        tally(&mut c, &o, &sc, &outs, structure, 7);
        c
    }

    #[test]
    fn through_the_comparison_the_equal_class_fails_every_difference() {
        let s = st4();
        let c = through(&built(s, Vec::new()), &s, true, &[]);
        let x = &c.cls[Cls::Equal as usize];
        assert_eq!((x.observations, x.differing, x.mismatches.get("actions.effectiveness")), (1, 1, Some(&1)));
        assert_eq!(c.must(), 1);
        // an element inside a public tolerance fails too where the States are equal
        let o = opts(Cfg::Public);
        let eng = DOpen::default();
        let mut mine = eng.clone();
        mine.rows[0][col(ROW_COLS, "hp").0] = 0.005;
        let picks = [[0, 1, 2, 3], [0, 1, 2, 3]];
        let outs = compare(&o, &eng, &mine, 0, &[], &s, &picks, &EngAt { state: &s, picks: &picks }, "test");
        assert_eq!(outs[0].verdict, Verdict::Tol("rows.hp", None));
        let mut c = Counts::default();
        tally(&mut c, &o, &SClass::of(Cls::Equal), &outs, &[], 0);
        assert_eq!((c.cls[0].passed_before, c.must()), (1, 1));
    }

    #[test]
    fn through_the_comparison_the_hp_class_counts_its_mismatches_as_caused_by_hp() {
        let (b, eng) = hp_pair(150);
        // a column that reads HP: caused by HP, not failed
        let c = through_col(&b, &eng, true, &[], "damage", 0);
        let x = &c.cls[Cls::Hp as usize];
        assert_eq!((x.observations, x.mismatches.get("actions.damage"), x.moves.get("none")), (1, Some(&1), Some(&1)));
        assert_eq!(c.must(), 0);
        // a decision-structure difference is not explained by HP
        let c = through_col(&b, &eng, true, &["pending".to_string()], "damage", 0);
        assert_eq!(c.must(), 1);
    }

    #[test]
    fn the_hp_class_fails_a_mismatch_in_a_column_that_does_not_read_hp() {
        let (b, eng) = hp_pair(150);
        let c = through(&b, &eng, true, &[]);
        let x = &c.cls[Cls::Hp as usize];
        assert_eq!((x.observations, x.differing, x.not_hp.get("actions.effectiveness"), x.mismatch_sum()), (1, 1, Some(&1), 0));
        assert_eq!(c.must(), 1);
        // the power of a move whose power reads HP is a column that reads HP; of another move it is not
        let eruption = obs::vocab::mv(Some(cg_engine::sim::data::moves::ERUPTION));
        let c = through_col(&b, &eng, true, &[], "power", eruption);
        assert_eq!((c.cls[Cls::Hp as usize].mismatch_sum(), c.must()), (1, 0));
        let c = through_col(&b, &eng, true, &[], "power", 0);
        assert_eq!((c.cls[Cls::Hp as usize].not_hp.get("actions.power"), c.must()), (Some(&1), 1));
    }

    #[test]
    fn through_the_comparison_the_named_class_counts_under_the_names() {
        let (b, eng) = fill_pair(false);
        let mut c = through(&b, &eng, false, &["has_decision".to_string()]);
        let y = &c.named["tloc_not_shown"];
        assert_eq!((y.observations, y.mismatches.get("actions.effectiveness"), y.structure.get("has_decision")), (1, Some(&1), Some(&1)));
        assert_eq!(c.cls[Cls::Named as usize].mismatch_sum(), 1);
        // a cut at such a point is counted there too
        let sc = state_class(&b, &eng, false, false);
        tally_cut(&mut c, &sc, "Label".into(), 3, 7);
        assert_eq!(c.named["tloc_not_shown"].cuts.get("Label"), Some(&1));
        assert_eq!(c.must(), 0);
    }

    #[test]
    fn through_the_comparison_the_other_class_fails_and_lists_its_fields() {
        let (b, eng) = fill_pair(true);
        let mut c = through(&b, &eng, false, &[]);
        let x = &c.cls[Cls::Other as usize];
        assert_eq!((x.observations, x.mismatches.get("actions.effectiveness")), (1, Some(&1)));
        let f = &c.other_fields["mon.status"];
        assert_eq!((f.seen, f.differing, f.first_differing), (1, 1, Some(7)));
        assert_eq!(c.must(), 1);
        // a cut at such a point fails with the decisions it left unread
        let sc = state_class(&b, &eng, false, false);
        tally_cut(&mut c, &sc, "Label".into(), 2, 9);
        assert_eq!(c.must(), 4);
        // an observation of the other class with no element and no structure that differs fails too
        let (b, eng) = fill_pair(true);
        let mut c = Counts::default();
        tally(&mut c, &opts(Cfg::Exact), &state_class(&b, &eng, false, false), &[], &[], 3);
        let x = &c.cls[Cls::Other as usize];
        assert_eq!((x.observations, x.differing, x.state_only, c.must()), (1, 0, 1, 1));
        let f = &c.other_fields["mon.status"];
        assert_eq!((f.seen, f.differing, f.first, f.first_differing), (1, 0, Some(3), None));
    }

    #[test]
    fn an_hp_outside_its_span_fails_on_its_own_line_and_once_in_the_sum() {
        let (b, eng) = hp_pair(140);
        let mut c = through(&b, &eng, true, &[]);
        c.hp_outside += state_class(&b, &eng, true, false).hp_outside;
        // the observation fails in the other class; the HP path is not added to the sum again
        assert_eq!((c.cls[Cls::Other as usize].observations, c.hp_outside, c.must()), (1, 1, 1));
        assert!(!c.passes());
        let c = Counts { hp_outside: 1, ..Counts::default() };
        assert_eq!((c.must(), c.passes()), (0, false));
    }

    #[test]
    fn the_made_up_states_are_classed_right_before_a_run() {
        assert_eq!(class_faults(), 0);
    }

    #[test]
    fn every_compared_observation_is_in_a_class() {
        let s = st4();
        let mut c = Counts { replay_decisions: 2, extra: 1, ..Counts::default() };
        tally(&mut c, &opts(Cfg::Exact), &state_class(&built(s, Vec::new()), &s, false, false), &[], &[], 0);
        assert_eq!((c.unclassed(), c.passes()), (1, false));
        tally(&mut c, &opts(Cfg::Exact), &state_class(&built(s, Vec::new()), &s, false, false), &[], &[], 0);
        assert_eq!((c.unclassed(), c.passes()), (0, true));
    }

    #[test]
    fn the_pair_mask_is_the_exempt_tables_mask() {
        use ingest::build::LOCK_STOPPED;
        let s = st4();
        let picks = [[0, 1, 2, 3], [0, 1, 2, 3]];
        let eng = DOpen::default();
        let mut mine = eng.clone();
        mine.pair_mask[0][0] = 1;
        let at = EngAt { state: &s, picks: &picks };
        let outs = compare(&opts(Cfg::Exact), &eng, &mine, 0, &[Fill::new(LOCK_STOPPED, 0, 1)], &s, &picks, &at, "test");
        assert_eq!(outs[0].verdict, Verdict::Exempt(LOCK_STOPPED));
        // a lock on the other side does not reach this seat's pair mask
        let outs = compare(&opts(Cfg::Exact), &eng, &mine, 0, &[Fill::new(LOCK_STOPPED, 1, 1)], &s, &picks, &at, "test");
        assert_eq!(outs[0].verdict, Verdict::Miss(None));
    }
}
