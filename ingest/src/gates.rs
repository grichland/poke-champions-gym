//! The tape checks, shared by `ingest_tapes` and the integration test: every log line parses, parse then
//! print gives the same text, and the writer's `Exact` lines equal the tape's lines step by step, as `Line`s,
//! with the fixed exemptions. The engine replays each tape with its outcomes forced (`rig::doubles`); its rows
//! and States are the truth the writer works from.

use crate::line::{parse, Line, TagKind};
use crate::write::{Alt, HpMode, Inferred, Writer};
use cg_engine::sim::doubles::PosChoice;
use cg_engine::sim::log::Row;
use cg_engine::sim::state::State;
use cg_engine::sim::MonSpec;
use rig::doubles::{new_battle_rows, parse_pos_choice, read_tape, step_rows};
use rig::json::Json;
use std::collections::BTreeMap;
use std::path::Path;

/// A log cut at a decision.
pub mod cut;
/// The Follower's checks on one tape.
pub mod follower;
/// Engine games in public form, written and read back.
pub mod games;
/// The seat labels on the tapes.
pub mod labels;
/// The mirror check on Showdown's own text.
pub mod mirrored;
/// The online reading checked on the tapes.
pub mod online;
/// The printed sections shared by the gate tools.
pub mod report;
/// The builder's checks on one tape.
pub mod state;
use follower::{EngStep, FollowCounts, TapeIn};
use state::StateCounts;

/// `-activate` effects the engine writes no row for (their line cannot be written from rows).
pub const EXEMPT_ACTIVATE: &[&str] = &[];
/// `-singleturn` effects the engine writes no row for.
pub const EXEMPT_SINGLETURN: &[&str] = &[];

/// Exemption name: the `[spread]` target list, dropped from both sides.
pub const EXEMPT_SPREAD: &str = "[spread] target list (dropped from both sides)";
/// Exemption name: an HP row that changes no HP and comes from no move has no line.
pub const EXEMPT_HP_NO_LINE: &str = "Hp row that changes no HP, not from a move: no line (Disguise, Ice Face)";

/// Line counts of one kind in the writer comparison.
#[derive(Clone, Copy, Debug, Default)]
pub struct KindCount {
    /// Tape lines compared.
    pub compared: usize,
    /// Tape lines equal to the writer's.
    pub equal: usize,
    /// Tape lines the writer did not write.
    pub tape_only: usize,
    /// Writer lines the tape does not have.
    pub writer_only: usize,
}

/// The lines one inference rule of the writer gave: written, and equal to a tape line in the comparison.
#[derive(Clone, Copy, Debug, Default)]
pub struct RuleCount {
    /// Lines written by the rule.
    pub written: usize,
    /// Of those, lines equal to a tape line.
    pub matched: usize,
}

/// Every count of the tape gates, summed over tapes.
#[derive(Clone, Debug, Default)]
pub struct Counts {
    pub tapes: usize,
    pub records: usize,
    pub steps: usize,
    pub lines: usize,
    /// Lines by kind (the ignored kinds included).
    pub by_kind: BTreeMap<String, usize>,
    pub parse_errors: usize,
    /// Lines printed back, and those that differ, by kind.
    pub printed: BTreeMap<String, usize>,
    pub print_diff: BTreeMap<String, usize>,
    /// The writer comparison, by kind.
    pub c_kinds: BTreeMap<String, KindCount>,
    pub exempt: BTreeMap<String, usize>,
    /// The writer's lines from inference rules, by rule.
    pub inferred: BTreeMap<String, RuleCount>,
    pub steps_equal: usize,
    pub replay_errors: usize,
    /// The Follower's checks.
    pub follow: FollowCounts,
    /// The builder's checks.
    pub state: StateCounts,
    /// The mirror check on the tapes' own text.
    pub mirror: mirrored::MirrorCounts,
    /// The seat labels.
    pub labels: labels::LabelCounts,
    /// The reveal check against the true sheets.
    pub reveals: crate::reveal::check::RevealCounts,
    /// The online reading against the offline one.
    pub online: online::OnlineCounts,
    /// Examples by key (bounded).
    pub examples: BTreeMap<String, Vec<String>>,
}

impl Counts {
    /// Adds another run's counts, keeping at most `max_examples` examples per key.
    pub fn merge(&mut self, o: Counts, max_examples: usize) {
        self.tapes += o.tapes;
        self.records += o.records;
        self.steps += o.steps;
        self.lines += o.lines;
        self.parse_errors += o.parse_errors;
        self.steps_equal += o.steps_equal;
        self.replay_errors += o.replay_errors;
        for (k, v) in o.by_kind {
            *self.by_kind.entry(k).or_default() += v;
        }
        for (k, v) in o.printed {
            *self.printed.entry(k).or_default() += v;
        }
        for (k, v) in o.print_diff {
            *self.print_diff.entry(k).or_default() += v;
        }
        for (k, v) in o.exempt {
            *self.exempt.entry(k).or_default() += v;
        }
        for (k, v) in o.c_kinds {
            let e = self.c_kinds.entry(k).or_default();
            e.compared += v.compared;
            e.equal += v.equal;
            e.tape_only += v.tape_only;
            e.writer_only += v.writer_only;
        }
        for (k, v) in o.inferred {
            let e = self.inferred.entry(k).or_default();
            e.written += v.written;
            e.matched += v.matched;
        }
        self.follow.merge(o.follow);
        self.state.merge(o.state);
        self.mirror.merge(o.mirror);
        self.labels.merge(o.labels);
        self.reveals.merge(o.reveals, max_examples);
        self.online.merge(o.online);
        for (k, v) in o.examples {
            let e = self.examples.entry(k).or_default();
            for x in v {
                if e.len() < max_examples {
                    e.push(x);
                }
            }
        }
    }

    /// Writer lines and tape lines that did not match, over every kind.
    pub fn c_mismatches(&self) -> usize {
        self.c_kinds.values().map(|c| c.tape_only + c.writer_only).sum()
    }

    /// Lines whose printed form differs from the tape's text.
    pub fn print_diffs(&self) -> usize {
        self.print_diff.values().sum()
    }

    fn example(&mut self, key: String, text: String, max: usize) {
        let e = self.examples.entry(key).or_default();
        if e.len() < max {
            e.push(text);
        }
    }

    fn replay_error(&mut self, text: String, max: usize) {
        self.replay_errors += 1;
        self.example("replay error".into(), text, max);
    }
}

fn log_lines(rec: &Json) -> Vec<String> {
    let Some(a) = rec.get("log").and_then(Json::as_arr) else { return vec![] };
    a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect()
}

/// Parse and print back one record's log.
fn check_lines(lines: &[String], c: &mut Counts, max: usize) {
    for text in lines {
        c.lines += 1;
        match parse(text) {
            Err(e) => {
                c.parse_errors += 1;
                *c.by_kind.entry("(parse error)".into()).or_default() += 1;
                c.example("parse error".into(), format!("{}  <- {}", text, e), max);
            }
            Ok(l) => {
                *c.by_kind.entry(l.kind().to_string()).or_default() += 1;
                if l.is_ignored() {
                    continue;
                }
                *c.printed.entry(l.kind().to_string()).or_default() += 1;
                let back = l.to_string();
                if &back != text {
                    *c.print_diff.entry(l.kind().to_string()).or_default() += 1;
                    c.example(format!("print {}", l.kind()), format!("{}\n  printed {}", text, back), max);
                }
            }
        }
    }
}

/// The tape's lines as the reader sees them, with the exemptions applied.
fn tape_side(lines: &[String], c: &mut Counts) -> Vec<Line> {
    let mut out = Vec::new();
    for text in lines {
        let Ok(mut l) = parse(text) else { continue };
        if l.is_ignored() {
            continue;
        }
        if let Line::Activate(e) = &l {
            if EXEMPT_ACTIVATE.contains(&e.effect.as_str()) {
                *c.exempt.entry(format!("-activate {}", e.effect)).or_default() += 1;
                continue;
            }
        }
        if let Line::SingleTurn(e) = &l {
            if EXEMPT_SINGLETURN.contains(&e.effect.as_str()) {
                *c.exempt.entry(format!("-singleturn {}", e.effect)).or_default() += 1;
                continue;
            }
        }
        if let Some(t) = l.tags_mut() {
            if t.has(&TagKind::Spread) {
                *c.exempt.entry(EXEMPT_SPREAD.into()).or_default() += 1;
                t.remove(&TagKind::Spread);
            }
        }
        out.push(l);
    }
    out
}

/// A writer line as compared: the `[spread]` list dropped.
fn writer_line(mut l: Line) -> Line {
    if let Some(t) = l.tags_mut() {
        t.remove(&TagKind::Spread);
    }
    l
}

fn writer_side(lines: Vec<Line>) -> Vec<Line> {
    lines.into_iter().filter(|l| !l.is_ignored()).map(writer_line).collect()
}

/// The random picks: a writer line Showdown chose at random among equal choices takes the tape's choice
/// when the writer's line is unmatched and an unmatched tape line in the same gap of the matching (between
/// the matched lines around it) is one of the other choices (counted by name).
fn random_picks(a: &[Line], b: &mut [Line], alts: &[Alt], c: &mut Counts) {
    for alt in alts {
        let pairs = lcs(a, b);
        let mut used_a = vec![false; a.len()];
        let mut used_b = vec![false; b.len()];
        for &(i, j) in &pairs {
            used_a[i] = true;
            used_b[j] = true;
        }
        let Some(k) = (0..b.len()).find(|&k| !used_b[k] && b[k] == alt.line) else { continue };
        let lo = pairs.iter().filter(|p| p.1 < k).map(|p| p.0 + 1).max().unwrap_or(0);
        let hi = pairs.iter().filter(|p| p.1 > k).map(|p| p.0).min().unwrap_or(a.len());
        let found = alt.others.iter().find(|o| (lo..hi).any(|j| !used_a[j] && a[j] == **o));
        if let Some(o) = found {
            b[k] = o.clone();
            *c.exempt.entry(alt.why.into()).or_default() += 1;
        }
    }
}

/// The longest common subsequence of two line lists, as matched index pairs in order.
fn lcs(a: &[Line], b: &[Line]) -> Vec<(usize, usize)> {
    let (n, m) = (a.len(), b.len());
    let mut t = vec![0u32; (n + 1) * (m + 1)];
    let at = |i: usize, j: usize| i * (m + 1) + j;
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            t[at(i, j)] = if a[i] == b[j] { t[at(i + 1, j + 1)] + 1 } else { t[at(i + 1, j)].max(t[at(i, j + 1)]) };
        }
    }
    let mut pairs = vec![];
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if a[i] == b[j] {
            pairs.push((i, j));
            i += 1;
            j += 1;
        } else if t[at(i + 1, j)] >= t[at(i, j + 1)] {
            i += 1;
        } else {
            j += 1;
        }
    }
    pairs
}

/// Counts the lines each inference rule gave, and how many of them equal a matched tape line.
fn count_inferred(b: &[Line], mb: &[bool], inferred: &[Inferred], c: &mut Counts) {
    let mut claimed: BTreeMap<&str, Vec<bool>> = BTreeMap::new();
    for x in inferred {
        let line = writer_line(x.line.clone());
        if line.is_ignored() {
            continue;
        }
        let e = c.inferred.entry(x.rule.to_string()).or_default();
        e.written += 1;
        let taken = claimed.entry(x.rule).or_insert_with(|| vec![false; b.len()]);
        if let Some(k) = (0..b.len()).find(|&k| mb[k] && !taken[k] && b[k] == line) {
            taken[k] = true;
            e.matched += 1;
        }
    }
}

/// The writer's lines of one step compared with the tape's.
struct Step<'a> {
    tape: &'a [String],
    written: Vec<Line>,
    alts: &'a [Alt],
    inferred: &'a [Inferred],
    rows: &'a [Row],
    label: &'a str,
}

fn compare(s: Step, c: &mut Counts, max: usize) {
    let a = tape_side(s.tape, c);
    let mut b = writer_side(s.written);
    random_picks(&a, &mut b, s.alts, c);
    let (mut ma, mut mb) = (vec![false; a.len()], vec![false; b.len()]);
    for (i, j) in lcs(&a, &b) {
        ma[i] = true;
        mb[j] = true;
    }
    count_inferred(&b, &mb, s.inferred, c);
    let mut first: Option<String> = None;
    for (l, ok) in a.iter().zip(&ma) {
        let e = c.c_kinds.entry(l.kind().to_string()).or_default();
        e.compared += 1;
        if *ok {
            e.equal += 1;
        } else {
            e.tape_only += 1;
            first.get_or_insert(format!("tape_only {}", l.kind()));
        }
    }
    for (l, ok) in b.iter().zip(&mb) {
        if !*ok {
            c.c_kinds.entry(l.kind().to_string()).or_default().writer_only += 1;
            first.get_or_insert(format!("writer_only {}", l.kind()));
        }
    }
    c.steps += 1;
    // INGEST_DUMP=<text>: every step whose label holds the text is kept as an example
    let dump = std::env::var("INGEST_DUMP").map_or(false, |d| !d.is_empty() && s.label.contains(&d));
    if dump && first.is_none() {
        first = Some("dump".into());
    }
    match first {
        None => c.steps_equal += 1,
        Some(ref key) if key == "dump" => {
            c.steps_equal += 1;
            let mut text = format!("{}\n", s.label);
            for l in &a {
                text += &format!("    T {}\n", l);
            }
            for r in s.rows {
                text += &format!("    R {:?}\n", r);
            }
            c.example("dump".into(), text, usize::MAX);
        }
        Some(key) => {
            if c.examples.get(&key).map_or(0, |v| v.len()) < max {
                let mut text = format!("{}\n", s.label);
                for (l, ok) in a.iter().zip(&ma) {
                    text += &format!("  {} T {}\n", if *ok { " " } else { "!" }, l);
                }
                for (l, ok) in b.iter().zip(&mb) {
                    text += &format!("  {} W {}\n", if *ok { " " } else { "!" }, l);
                }
                for r in s.rows {
                    text += &format!("    R {:?}\n", r);
                }
                c.example(key, text, max);
            }
        }
    }
}

/// The step's choices per side and position (the sides not asked are `None`), read as `rig` reads them: a
/// list of choice strings or one comma-separated string. A choice that does not parse is an error.
fn choices_of(v: &Json) -> Result<[Option<[PosChoice; 2]>; 2], String> {
    let mut out = [None; 2];
    for (i, sid) in ["p1", "p2"].iter().enumerate() {
        let Some(x) = v.get(sid) else { continue };
        let not_text = || format!("{}: a choice that is not text", sid);
        let text = |c: &Json| c.as_str().map(str::to_string).ok_or_else(not_text);
        let list: Vec<String> = match x {
            Json::Arr(a) => a.iter().map(text).collect::<Result<_, _>>()?,
            Json::Str(s) => s.split(',').map(|c| c.trim().to_string()).collect(),
            _ => return Err(format!("{}: bad choices", sid)),
        };
        let mut cs = [PosChoice::Pass; 2];
        for (k, c) in list.iter().enumerate().take(2) {
            cs[k] = parse_pos_choice(c).map_err(|e| format!("{}: {}", sid, e))?;
        }
        out[i] = Some(cs);
    }
    Ok(out)
}

fn teams_of(req: &Json) -> Result<([Vec<MonSpec>; 2], [[u8; 4]; 2]), String> {
    let teams = req.get("teams").ok_or("no teams")?;
    let picks = req.get("picks").ok_or("no picks")?;
    let mut specs: [Vec<MonSpec>; 2] = [vec![], vec![]];
    let mut pk = [[0u8; 4]; 2];
    for (i, sid) in ["p1", "p2"].iter().enumerate() {
        for set in teams.get(sid).and_then(Json::as_arr).ok_or("bad teams")? {
            specs[i].push(rig::newsim::mon_spec(set)?);
        }
        let a = picks.get(sid).and_then(Json::as_arr).ok_or("bad picks")?;
        if a.len() != 4 {
            return Err(format!("{}: {} picks, not 4", sid, a.len()));
        }
        for (k, x) in a.iter().enumerate() {
            let n = x.as_i64().filter(|&n| n >= 0 && (n as usize) < specs[i].len());
            pk[i][k] = n.ok_or_else(|| format!("{}: bad pick {:?}", sid, x))? as u8;
        }
    }
    Ok((specs, pk))
}

/// The checks on one tape file: lines, writer, and the Follower's.
pub fn run_tape(path: &Path, max: usize) -> Counts {
    let mut c = Counts { tapes: 1, ..Default::default() };
    let recs = read_tape(path);
    let name = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let set = path.parent().and_then(|p| p.file_name()).map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    for r in &recs {
        c.records += 1;
        check_lines(&log_lines(r), &mut c, max);
    }
    let Some(first) = recs.first() else {
        c.replay_error(format!("{}/{}: no records", set, name), max);
        return c;
    };
    let req = first.get("request").cloned().unwrap_or(Json::Null);
    let (teams, picks) = match teams_of(&req) {
        Ok(x) => x,
        Err(e) => {
            c.replay_error(format!("{}/{}: {}", set, name, e), max);
            return c;
        }
    };
    let mut rows: Vec<Row> = Vec::new();
    let mut st: State = match new_battle_rows(&req, first.get("events"), Some(&mut rows)) {
        Ok(s) => s,
        Err(e) => {
            c.replay_error(format!("{}/{}: {}", set, name, e), max);
            return c;
        }
    };
    let start = st;
    let start_rows = rows.clone();
    let mut eng: Vec<EngStep> = Vec::new();
    let mut step_recs: Vec<&Json> = Vec::new();
    let mut logs: Vec<Vec<String>> = vec![log_lines(first)];
    let mut w = Writer::new([&teams[0], &teams[1]], picks, HpMode::Exact);
    let lines = w.start(&st, &rows);
    let (tape, label) = (log_lines(first), format!("{}/{} new", set, name));
    let s = Step { tape: &tape, written: lines, alts: &w.alts, inferred: &w.inferred, rows: &rows, label: &label };
    compare(s, &mut c, max);
    for r in &recs[1..] {
        if r.get("type").and_then(Json::as_str) != Some("step") {
            continue;
        }
        let label = format!("{}/{} step {}", set, name, r.get("step").and_then(Json::as_i64).unwrap_or(-1));
        let choices = r.get("choices").cloned().unwrap_or_else(Json::obj);
        let events = r.get("events").cloned().unwrap_or(Json::Arr(vec![]));
        let chosen = match choices_of(&choices) {
            Ok(x) => x,
            Err(e) => {
                c.replay_error(format!("{}: {}", label, e), max);
                return c;
            }
        };
        rows.clear();
        let before = st;
        if let Err(e) = step_rows(&mut st, &choices, &events, Some(&mut rows)) {
            c.replay_error(format!("{}: {}", label, e), max);
            return c;
        }
        let lines = w.step(&chosen, &rows, &st);
        let tape = log_lines(r);
        eng.push(EngStep { rows: rows.clone(), before, after: st, chosen });
        step_recs.push(r);
        logs.push(tape.clone());
        let s = Step { tape: &tape, written: lines, alts: &w.alts, inferred: &w.inferred, rows: &rows, label: &label };
        compare(s, &mut c, max);
    }
    *c.exempt.entry(EXEMPT_HP_NO_LINE.into()).or_default() += w.counts.hp_no_line;
    let capped = recs.last().filter(|r| r.get("type").and_then(Json::as_str) == Some("end")).and_then(|r| r.get("capped")).map_or(false, |x| matches!(x, Json::Bool(true)));
    let mut found: Vec<(String, String)> = Vec::new();
    let mut ex = |k: String, t: String| found.push((k, t));
    let tin = TapeIn { label: &format!("{}/{}", set, name), logs: &logs, teams: &teams, picks, mirror: [false; 2], start: &start, start_rows: &start_rows, steps: &eng, capped, public: false, play: true, recs: &step_recs };
    if let Some(fsteps) = follower::check(&tin, &mut c.follow, &mut ex) {
        let read: Vec<Line> = logs.iter().flatten().filter_map(|x| parse(x).ok()).collect();
        c.reveals = crate::reveal::check::game(&fsteps, &read, [&teams[0], &teams[1]], &picks, &format!("{}/{}", set, name), max);
        state::check(&tin, &fsteps, &mut c.state, &mut ex);
        mirrored::check(&tin, &fsteps, &mut c.mirror, &mut ex);
        labels::check(&tin, &fsteps, &mut c.labels, &mut ex);
        online::check(&tin, &mut c.online, &mut ex);
        // the same log read again
        let mut again = follower::FollowCounts::default();
        let mut quiet = |_: String, _: String| {};
        let second = follower::check(&tin, &mut again, &mut quiet);
        state::repeat(&tin, &fsteps, second.as_deref(), &mut c.state, &mut ex);
    }
    for (k, t) in found {
        c.example(k, t, max);
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &[&str]) -> Vec<Line> {
        text.iter().map(|t| parse(t).unwrap()).collect()
    }

    const X: &str = "|-damage|p2a: Kingambit|100/175";
    const Y: &str = "|-damage|p2b: Dondozo|150/225";
    const MINE: &str = "|-activate|p1a: Hatterene|ability: Forewarn|Psychic|[of] p2a: Kingambit";
    const THEIRS: &str = "|-activate|p1a: Hatterene|ability: Forewarn|Sucker Punch|[of] p2a: Kingambit";

    fn alt() -> Alt {
        Alt { line: parse(MINE).unwrap(), others: lines(&[THEIRS]), why: crate::write::ALT_FOREWARN }
    }

    #[test]
    fn a_random_pick_is_taken_in_its_own_place_only() {
        let mut c = Counts::default();
        let mut b = lines(&[X, MINE, Y]);
        random_picks(&lines(&[X, THEIRS, Y]), &mut b, &[alt()], &mut c);
        assert_eq!(b, lines(&[X, THEIRS, Y]));
        assert_eq!(c.exempt.get(crate::write::ALT_FOREWARN), Some(&1));
        // the tape's other choice stands somewhere else: not taken
        let mut c = Counts::default();
        let mut b = lines(&[X, MINE, Y]);
        random_picks(&lines(&[THEIRS, X, Y]), &mut b, &[alt()], &mut c);
        assert_eq!(b, lines(&[X, MINE, Y]));
        assert!(c.exempt.is_empty());
        // the writer's own choice is on the tape: nothing to take
        let mut b = lines(&[X, MINE, Y]);
        random_picks(&lines(&[X, MINE, Y]), &mut b, &[alt()], &mut c);
        assert_eq!(b, lines(&[X, MINE, Y]));
        assert!(c.exempt.is_empty());
    }

    #[test]
    fn choices_are_read_strictly() {
        let v = |t: &str| Json::parse(t).unwrap();
        let ok = choices_of(&v(r#"{"p1": ["move 1 1", "switch 3"], "p2": "move 2 -1 mega, pass"}"#)).unwrap();
        assert_eq!(ok[0], Some([PosChoice::Move { index: 1, mega: false, target: 1 }, PosChoice::Switch(3)]));
        assert_eq!(ok[1], Some([PosChoice::Move { index: 2, mega: true, target: -1 }, PosChoice::Pass]));
        assert_eq!(choices_of(&v(r#"{"p2": ["pass", "pass"]}"#)).unwrap()[0], None);
        assert!(choices_of(&v(r#"{"p1": ["move 1 1", "jump"]}"#)).is_err());
        assert!(choices_of(&v(r#"{"p1": ["move 1 1", 3]}"#)).is_err());
        assert!(choices_of(&v(r#"{"p1": 3}"#)).is_err());
    }
}
