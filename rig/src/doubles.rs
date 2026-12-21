//! Doubles behind the contract (tools/rig/CONTRACT.md section 11): the battle from a tape's `new`
//! request, choices per position, the doubles options and snapshot, and the tape replay that compares
//! them with Showdown's.

use crate::json::Json;
use crate::newsim::{mon_spec, tape, SIDE_IDS};
use cg_engine::sim::data::{self as d, BOOST_IDS};
use cg_engine::sim::doubles::{PosChoice, PosKind, DOUBLES_TEAM};
use cg_engine::sim::outcome::{Forced, Recording};
use cg_engine::sim::state::{State, Winner, MAX_ACTIVE, SIDES};
use cg_engine::sim::log::Row;
use cg_engine::sim::{Kind, MonSpec};

/// A side's four picks (team indices) from a `new` request's `picks`.
fn picks4(picks: &Json, side: &str) -> Result<[u8; DOUBLES_TEAM], String> {
    let a = picks.get(side).and_then(Json::as_arr).ok_or_else(|| format!("no picks for {}", side))?;
    if a.len() != DOUBLES_TEAM {
        return Err(format!("bad picks for {}", side));
    }
    let mut p = [0u8; DOUBLES_TEAM];
    for (i, x) in a.iter().enumerate() {
        p[i] = x.as_i64().filter(|v| (0..6).contains(v)).ok_or_else(|| format!("bad picks for {}", side))? as u8;
    }
    Ok(p)
}

/// One position's choice string: `move N T [mega]`, `move <id> 0`, `switch S`, `pass`.
pub fn parse_pos_choice(c: &str) -> Result<PosChoice, String> {
    let parts: Vec<&str> = c.split_whitespace().collect();
    let bad = || format!("bad choice {}", c);
    match parts.as_slice() {
        ["pass"] => Ok(PosChoice::Pass),
        ["switch", n] => Ok(PosChoice::Switch(n.parse().map_err(|_| bad())?)),
        ["move", n, rest @ ..] => {
            let index = match n.parse::<u8>() {
                Ok(i) => i,
                Err(_) => cg_engine::sim::battle::STRUGGLE,
            };
            let mut target = 0i8;
            let mut mega = false;
            for r in rest {
                if *r == "mega" {
                    mega = true;
                } else {
                    target = r.trim_start_matches('+').parse().map_err(|_| bad())?;
                }
            }
            Ok(PosChoice::Move { index, mega, target })
        }
        _ => Err(bad()),
    }
}

/// A side's choice per position from a `step` request.
fn side_choices(v: &Json) -> Result<[PosChoice; MAX_ACTIVE], String> {
    let list: Vec<String> = match v {
        Json::Arr(a) => a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect(),
        Json::Str(s) => s.split(',').map(|x| x.trim().to_string()).collect(),
        _ => return Err("bad choices".into()),
    };
    let mut out = [PosChoice::Pass; MAX_ACTIVE];
    for (i, c) in list.iter().enumerate().take(MAX_ACTIVE) {
        out[i] = parse_pos_choice(c)?;
    }
    Ok(out)
}

/// A doubles battle from a `new` request, with its events forced from `force` when given.
pub fn new_battle(req: &Json, force: Option<&Json>) -> Result<State, String> {
    new_battle_rows(req, force, None)
}

/// `new_battle` that records the battle log's rows into `rows` when given.
pub fn new_battle_rows(req: &Json, force: Option<&Json>, rows: Option<&mut Vec<Row>>) -> Result<State, String> {
    let teams = req.get("teams").ok_or("new: no teams")?;
    let picks = req.get("picks").ok_or("new: no picks")?;
    let mut specs: [Vec<MonSpec>; 2] = [vec![], vec![]];
    let mut pk = [[0u8; DOUBLES_TEAM]; 2];
    for (i, sid) in SIDE_IDS.iter().enumerate() {
        let t = teams.get(sid).and_then(Json::as_arr).ok_or_else(|| format!("{} needs 6 sets", sid))?;
        for set in t {
            specs[i].push(mon_spec(set)?);
        }
        pk[i] = picks4(picks, sid)?;
    }
    let mut src = Recording::new(Forced::new(tape(force.unwrap_or(&Json::Arr(vec![])))?));
    let st = State::start_doubles([&specs[0], &specs[1]], pk, &mut src, rows)?;
    src.inner.finish().map_err(|e| format!("tape:{}", e))?;
    Ok(st)
}

/// One step with the choices of a `step` request and its events forced.
pub fn step(st: &mut State, choices: &Json, force: &Json) -> Result<(), String> {
    step_rows(st, choices, force, None)
}

/// `step` that records the battle log's rows into `rows` when given.
pub fn step_rows(st: &mut State, choices: &Json, force: &Json, rows: Option<&mut Vec<Row>>) -> Result<(), String> {
    let mut cs: [Option<[PosChoice; MAX_ACTIVE]>; SIDES] = [None; SIDES];
    for (i, sid) in SIDE_IDS.iter().enumerate() {
        if let Some(v) = choices.get(sid) {
            cs[i] = Some(side_choices(v)?);
        }
    }
    let mut src = Recording::new(Forced::new(tape(force)?));
    let mut next = *st;
    next.step_doubles(cs, &mut src, rows)?;
    *st = next;
    src.inner.finish().map_err(|e| format!("tape:{}", e))
}

// --------------------------------------------------------------------------------------------- export

fn ints(v: impl Iterator<Item = i64>) -> Json {
    Json::Arr(v.map(Json::from).collect())
}

/// Both sides' doubles options as the contract's JSON.
pub fn options_json(s: &State) -> Json {
    let mut out = Json::obj();
    for (i, o) in s.doubles_options().iter().enumerate() {
        let mut j = Json::obj();
        match o.kind {
            Kind::Wait => j.set("kind", "wait"),
            Kind::Done => j.set("kind", "done"),
            Kind::Turn | Kind::Replace => {
                j.set("kind", if o.kind == Kind::Turn { "turn" } else { "replace" });
                if o.kind == Kind::Replace {
                    j.set("need", o.need as i64);
                }
                let mut act = Vec::new();
                for pos in 0..s.active_n as usize {
                    let po = &o.pos[pos];
                    let mut p = Json::obj();
                    let sw = || ints((0..4).filter(|&k| po.switches[k]).map(|k| k as i64));
                    match po.kind {
                        PosKind::Pass => p.set("kind", "pass"),
                        PosKind::Switch => {
                            p.set("kind", "switch");
                            p.set("switches", sw());
                            if po.pass {
                                p.set("pass", true);
                            }
                        }
                        PosKind::Move => {
                            p.set("kind", "move");
                            let mut mv = Vec::new();
                            let mut tg = Vec::new();
                            if let Some(f) = po.forced {
                                mv.push(Json::from(f));
                                tg.push(ints([0i64].into_iter()));
                            } else if po.struggle {
                                mv.push(Json::from("struggle"));
                                tg.push(ints([0i64].into_iter()));
                            } else {
                                for k in 0..4 {
                                    if po.moves[k] {
                                        mv.push(Json::from(k as i64));
                                        tg.push(ints(po.target_list(k).into_iter().map(|x| x as i64)));
                                    }
                                }
                            }
                            p.set("moves", Json::Arr(mv));
                            p.set("targets", Json::Arr(tg));
                            p.set("mega", po.mega);
                            p.set("switches", sw());
                            p.set("trapped", po.trapped);
                            if po.hidden_switches.iter().any(|x| *x) || po.hidden_moves.iter().any(|x| *x) {
                                let mut h = Json::obj();
                                h.set("switches", ints((0..4).filter(|&k| po.hidden_switches[k]).map(|k| k as i64)));
                                h.set("moves", ints((0..4).filter(|&k| po.hidden_moves[k]).map(|k| k as i64)));
                                p.set("hidden", h);
                            }
                        }
                    }
                    act.push(p);
                }
                j.set("active", Json::Arr(act));
            }
        }
        out.set(SIDE_IDS[i], j);
    }
    out
}

/// The contract's doubles snapshot of a State.
pub fn snapshot(s: &State) -> Json {
    let mut o = crate::newsim::snapshot(s);
    let mut sides = Json::obj();
    for side in 0..SIDES {
        sides.set(SIDE_IDS[side], side_json(s, side));
    }
    o.set("sides", sides);
    o
}

fn side_json(s: &State, side: usize) -> Json {
    let sd = &s.sides[side];
    let mut o = Json::obj();
    let act: Vec<Json> = (0..s.active_n as usize).map(|i| sd.slot_at(i).map_or(Json::Null, |x| Json::from(x as i64))).collect();
    o.set("active", Json::Arr(act));
    o.set("megaUsed", sd.mega_used());
    let mut conds = Json::obj();
    for c in sd.conds() {
        let hazard = ["stealthrock", "spikes", "toxicspikes", "stickyweb"].contains(&c.id.id());
        let v = if hazard { c.layers.max(1) as i64 } else if c.duration > 0 { c.duration as i64 } else { c.layers.max(1) as i64 };
        conds.set(c.id.id(), v);
    }
    o.set("conditions", conds);
    let mut slots = Vec::new();
    for pos in 0..s.active_n as usize {
        let mut x = Json::obj();
        for c in sd.pos[pos].slot_conds() {
            if c.id == d::conds::WISH {
                let pending = s.queue.as_slice().iter().any(|a| a.kind == cg_engine::sim::state::ActionKind::Residual);
                let next = s.turn as i64 + if s.mid_turn && !pending { 1 } else { 0 };
                let mut w = Json::obj();
                w.set("left", c.turn as i64 + 3 - next);
                w.set("hp", c.data.max(1) as i64);
                x.set("wish", w);
            } else if c.id == d::conds::FUTUREMOVE {
                let mut f = Json::obj();
                // the condition has no duration (it ends by its turn count): Showdown shows none
                if c.duration > 0 {
                    f.set("left", c.duration as i64);
                }
                f.set("move", d::MoveId(c.data as u16).id());
                x.set("futuresight", f);
            } else {
                x.set(c.id.id(), if c.duration > 0 { c.duration as i64 } else { 1 });
            }
        }
        slots.push(x);
    }
    o.set("slotConditions", Json::Arr(slots));
    let mons: Vec<Json> = (0..s.team_n as usize).map(|i| crate::newsim::mon_json(s, side, i)).collect();
    o.set("pokemon", Json::Arr(mons));
    let _ = BOOST_IDS;
    let _ = Winner::None;
    o
}

// --------------------------------------------------------------------------------------------- compare

/// The first path where two JSON values differ, with both values (short).
pub fn first_diff(a: &Json, b: &Json, path: &str) -> Option<(String, String, String)> {
    let short = |j: &Json| {
        let s = j.to_string();
        if s.len() > 160 {
            format!("{}...", &s[..160])
        } else {
            s
        }
    };
    match (a, b) {
        (Json::Obj(x), Json::Obj(y)) => {
            let mut keys: Vec<&String> = x.keys().chain(y.keys()).collect();
            keys.sort();
            keys.dedup();
            for k in keys {
                let p = format!("{}.{}", path, k);
                match (x.get(k), y.get(k)) {
                    (Some(u), Some(v)) => {
                        if let Some(d) = first_diff(u, v, &p) {
                            return Some(d);
                        }
                    }
                    (u, v) => return Some((p, u.map_or("absent".into(), short), v.map_or("absent".into(), short))),
                }
            }
            None
        }
        (Json::Arr(x), Json::Arr(y)) => {
            if x.len() != y.len() {
                return Some((format!("{}.len", path), short(a), short(b)));
            }
            for (i, (u, v)) in x.iter().zip(y).enumerate() {
                if let Some(d) = first_diff(u, v, &format!("{}[{}]", path, i)) {
                    return Some(d);
                }
            }
            None
        }
        (Json::Num(x), Json::Num(y)) if x == y => None,
        _ if a.to_string() == b.to_string() => None,
        _ => Some((path.to_string(), short(a), short(b))),
    }
}

// --------------------------------------------------------------------------------------------- replay

/// Where a tape first differs from the engine.
pub struct Fail {
    /// The step that differs (`new` or the step number).
    pub step: String,
    /// A short cause: the kind and the path with indices folded, or the tape error's kind, key and
    /// move.
    pub key: String,
    /// What differs, in full.
    pub detail: String,
    /// The moves used in the failing step (Showdown's log).
    pub moves: Vec<String>,
}

/// The replay of one tape: steps identical, steps in all, the first difference, and (when asked) the engine's
/// rows of every identical step as ("new" or the step number, rows).
pub struct Replay {
    /// Steps identical.
    pub ok: usize,
    /// Steps in all.
    pub steps: usize,
    /// The first difference, if any.
    pub fail: Option<Fail>,
    /// The engine's rows of every identical step, when asked.
    pub rows: Vec<(String, Json)>,
}

fn path_key(kind: &str, path: &str) -> String {
    let mut out = String::new();
    let mut skip = false;
    for ch in path.chars() {
        if ch == '[' {
            out.push_str("[#]");
            skip = true;
        } else if ch == ']' {
            skip = false;
        } else if !skip {
            out.push(ch);
        }
    }
    format!("{}:{}", kind, out)
}

fn field(msg: &str, name: &str) -> Option<String> {
    let i = msg.find(&format!("{}:", name))?;
    let rest = &msg[i + name.len() + 1..];
    let end = rest.find(|c: char| c == ',' || c == '}' || c == ' ').unwrap_or(rest.len());
    Some(rest[..end].trim_matches('"').to_string())
}

fn error_key(msg: &str) -> String {
    let what = if msg.contains("missing event") {
        "missing"
    } else if msg.contains("unused event") {
        "unused"
    } else if msg.contains("does not match") {
        "mismatch"
    } else if msg.contains("impossible value") {
        "value"
    } else if msg.contains("does not fit") {
        "order"
    } else if msg.starts_with("tape:") {
        "tape"
    } else {
        let s: String = msg.chars().take(48).collect();
        return format!("error:{}", s);
    };
    // the engine's needed event (after "needed"), else the tape's
    let tail = msg.split("needed").nth(1).unwrap_or(msg);
    let named = if msg.contains("shuffle") {
        Some("shuffle".to_string())
    } else if msg.contains("insert") {
        Some("insert".to_string())
    } else {
        None
    };
    let key = field(tail, "key").or_else(|| field(msg, "key")).or(named).unwrap_or_default();
    let mv = field(tail, "move").or_else(|| field(tail, "effect")).or_else(|| field(tail, "what")).unwrap_or_default();
    format!("events:{} {} {}", what, key, mv)
}

fn moves_of(log: Option<&Json>) -> Vec<String> {
    let mut out = Vec::new();
    for l in log.and_then(Json::as_arr).into_iter().flatten() {
        let s = l.as_str().unwrap_or("");
        if let Some(rest) = s.strip_prefix("|move|") {
            if let Some(m) = rest.split('|').nth(1) {
                out.push(m.to_string());
            }
        }
    }
    out
}

/// The rows as JSON; an ally's Ability row naming the holder of the next row's block becomes that row's `of`.
fn rows_json(rows: &[Row]) -> Json {
    use cg_engine::sim::log::Fx;
    let mut out = Vec::new();
    let mut i = 0;
    while i < rows.len() {
        if let (Row::Ability { p: h, ab, of: Some(t) }, Some(Row::Blocked { p: Some(t2), by: Fx::Ability(ab2), .. })) = (rows[i], rows.get(i + 1)) {
            if t == *t2 && ab == *ab2 {
                let mut o = crate::newsim::row_json(&rows[i + 1]);
                o.set("of", Json::Arr(vec![Json::from(h.0 as i64), Json::from(h.1 as i64)]));
                out.push(o);
                i += 2;
                continue;
            }
        }
        out.push(crate::newsim::row_json(&rows[i]));
        i += 1;
    }
    Json::Arr(out)
}

/// Replays a tape (its records, decompressed) with every event forced and compares options, events and
/// snapshots step by step, up to the first difference. With `dump`, the first differing snapshots of engine
/// and tape go to stderr.
pub fn replay_tape(recs: &[Json], want_rows: bool, dump: bool) -> Replay {
    let n_steps = recs.iter().filter(|r| r.get("type").and_then(Json::as_str) == Some("step")).count();
    let mut out = Replay { ok: 0, steps: n_steps, fail: None, rows: vec![] };
    let options_after = |i: usize| -> Option<&Json> { recs.get(i + 1).and_then(|r| r.get("options")) };
    let Some(first) = recs.first() else { return out };
    let req = first.get("request").cloned().unwrap_or(Json::Null);
    let mut rows: Vec<Row> = Vec::new();
    // RIG_DUMP also prints the engine's rows of the first differing step
    let collect = want_rows || dump;
    let started = new_battle_rows(&req, first.get("events"), if collect { Some(&mut rows) } else { None });
    let mut st = match started {
        Ok(s) => s,
        Err(e) => {
            let key = if e.starts_with("tape:") { error_key(&e) } else { format!("new:{}", e.chars().take(48).collect::<String>()) };
            out.fail = Some(Fail { step: "new".into(), key, detail: e, moves: vec![] });
            return out;
        }
    };
    let check = |st: &State, i: usize, label: &str, moves: &[String]| -> Option<Fail> {
        if let Some(want) = recs[i].get("state") {
            let got = snapshot(st);
            if let Some((p, a, b)) = first_diff(&got, want, "state") {
                if dump {
                    eprintln!("ENGINE {}", got.to_string());
                    eprintln!("TAPE   {}", want.to_string());
                }
                let detail = format!("{} engine={} tape={}", p, a, b);
                return Some(Fail { step: label.into(), key: path_key("state", &p), detail, moves: moves.to_vec() });
            }
        }
        if let Some(want) = options_after(i) {
            if let Some((p, a, b)) = first_diff(&options_json(st), want, "options") {
                let detail = format!("{} engine={} tape={}", p, a, b);
                return Some(Fail { step: label.into(), key: path_key("options", &p), detail, moves: moves.to_vec() });
            }
        }
        None
    };
    if let Some(f) = check(&st, 0, "new", &[]) {
        out.fail = Some(f);
        return out;
    }
    if want_rows {
        out.rows.push(("new".into(), rows_json(&rows)));
    }
    for i in 1..recs.len() {
        let r = &recs[i];
        if r.get("type").and_then(Json::as_str) != Some("step") {
            continue;
        }
        let label = format!("{}", r.get("step").and_then(Json::as_i64).unwrap_or(i as i64 - 1));
        let moves = moves_of(r.get("log"));
        let choices = r.get("choices").cloned().unwrap_or_else(Json::obj);
        let events = r.get("events").cloned().unwrap_or(Json::Arr(vec![]));
        rows.clear();
        let res = step_rows(&mut st, &choices, &events, if collect { Some(&mut rows) } else { None });
        if dump && (res.is_err() || check(&st, i, &label, &moves).is_some()) {
            eprintln!("ROWS {}", rows_json(&rows).to_string());
        }
        if let Err(e) = res {
            let key = if e.starts_with("tape:") { error_key(&e) } else { format!("error:{}", e.chars().take(48).collect::<String>()) };
            out.fail = Some(Fail { step: label, key, detail: e, moves });
            return out;
        }
        if let Some(f) = check(&st, i, &label, &moves) {
            out.fail = Some(f);
            return out;
        }
        if want_rows {
            out.rows.push((label, rows_json(&rows)));
        }
        out.ok += 1;
    }
    out
}

/// The tape files (decompressed `.jsonl`) of a directory, sorted; none when it does not exist.
pub fn tape_files(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut files: Vec<_> = match std::fs::read_dir(dir) {
        Ok(d) => d.flatten().map(|e| e.path()).filter(|p| p.extension().map_or(false, |x| x == "jsonl")).collect(),
        Err(_) => vec![],
    };
    files.sort();
    files
}

/// A tape's records.
pub fn read_tape(path: &std::path::Path) -> Vec<Json> {
    let text = std::fs::read_to_string(path).expect("tape");
    text.lines().filter(|l| !l.trim().is_empty()).map(|l| Json::parse(l).expect("json")).collect()
}
