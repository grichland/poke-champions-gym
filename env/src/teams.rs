//! The team pool: a list of six-Pokémon teams in Showdown's set format
//! (python/champions_gym/data/teams.json; the rig pins its first 430 teams, before their spread
//! repair, in tools/rig/data/teams.json), read with a small JSON reader of our own. A team is a
//! list of six sets, or an object `{"date", "source", "id", "team"}` with the six under `team`
//! (`team_meta`); a list is undated. `DateFilter` keeps the most recent (`recent`) or those on or
//! after a day (`since`).
//!
//! A team object may also carry a draw `weight` (>= 0, default 1; the pool draws in proportion to
//! it after the date filter unless `set_weights` replaces it), members with build alternatives
//! (`{"species", "builds": [{set, "share"}], "confirmed"}`, drawn jointly per game with six
//! distinct items: `Joint`) and the battles it was seen in (`brings`: `Bring`). A file without them
//! reads and draws exactly as a file of plain teams.

use crate::ruleset::Ruleset;
use cg_engine::sim::data::{self as d, abilities, to_id, AbilityId, ItemId, MoveId, Overrides, SpeciesId, NO_OVERRIDES, STAGE3_MOVES};
use std::sync::Arc;
use cg_engine::sim::outcome::Seeded;
use cg_engine::sim::MonSpec;

/// A JSON value as the small reader gives it (object keys in file order).
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    /// The value of key `k` of an object (None for another value or a missing key).
    pub fn get(&self, k: &str) -> Option<&Json> {
        match self {
            Json::Obj(v) => v.iter().find(|(x, _)| x == k).map(|(_, j)| j),
            _ => None,
        }
    }
    /// The string, if a string.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }
    /// The elements, if an array.
    pub fn as_arr(&self) -> Option<&[Json]> {
        match self {
            Json::Arr(v) => Some(v),
            _ => None,
        }
    }
    /// The number, if a number.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Json::Num(n) => Some(*n),
            _ => None,
        }
    }

    /// Parses a whole JSON text (trailing data is an error).
    pub fn parse(text: &str) -> Result<Json, String> {
        let mut p = Parser { b: text.as_bytes(), i: 0 };
        let v = p.value()?;
        p.ws();
        if p.i != p.b.len() {
            return Err(format!("json: trailing data at {}", p.i));
        }
        Ok(v)
    }
}

struct Parser<'a> {
    b: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.i < self.b.len() && self.b[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }
    fn err<T>(&self, what: &str) -> Result<T, String> {
        Err(format!("json: {} at {}", what, self.i))
    }
    fn lit(&mut self, s: &str, v: Json) -> Result<Json, String> {
        if self.b[self.i..].starts_with(s.as_bytes()) {
            self.i += s.len();
            Ok(v)
        } else {
            self.err("bad literal")
        }
    }
    fn value(&mut self) -> Result<Json, String> {
        self.ws();
        match self.b.get(self.i) {
            None => self.err("unexpected end"),
            Some(b'n') => self.lit("null", Json::Null),
            Some(b't') => self.lit("true", Json::Bool(true)),
            Some(b'f') => self.lit("false", Json::Bool(false)),
            Some(b'"') => self.string().map(Json::Str),
            Some(b'[') => {
                self.i += 1;
                let mut v = Vec::new();
                self.ws();
                if self.b.get(self.i) == Some(&b']') {
                    self.i += 1;
                    return Ok(Json::Arr(v));
                }
                loop {
                    v.push(self.value()?);
                    self.ws();
                    match self.b.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(Json::Arr(v));
                        }
                        _ => return self.err("expected , or ]"),
                    }
                }
            }
            Some(b'{') => {
                self.i += 1;
                let mut v = Vec::new();
                self.ws();
                if self.b.get(self.i) == Some(&b'}') {
                    self.i += 1;
                    return Ok(Json::Obj(v));
                }
                loop {
                    self.ws();
                    if self.b.get(self.i) != Some(&b'"') {
                        return self.err("expected key");
                    }
                    let k = self.string()?;
                    self.ws();
                    if self.b.get(self.i) != Some(&b':') {
                        return self.err("expected :");
                    }
                    self.i += 1;
                    v.push((k, self.value()?));
                    self.ws();
                    match self.b.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(Json::Obj(v));
                        }
                        _ => return self.err("expected , or }"),
                    }
                }
            }
            Some(_) => {
                let s = self.i;
                while self.i < self.b.len() && matches!(self.b[self.i], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') {
                    self.i += 1;
                }
                std::str::from_utf8(&self.b[s..self.i])
                    .ok()
                    .and_then(|t| t.parse::<f64>().ok())
                    .map(Json::Num)
                    .ok_or_else(|| format!("json: bad number at {}", s))
            }
        }
    }
    fn string(&mut self) -> Result<String, String> {
        self.i += 1;
        let mut out: Vec<u8> = Vec::new();
        loop {
            let Some(&c) = self.b.get(self.i) else { return self.err("unterminated string") };
            self.i += 1;
            match c {
                b'"' => break,
                b'\\' => {
                    let Some(&e) = self.b.get(self.i) else { return self.err("bad escape") };
                    self.i += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b't' => out.push(b'\t'),
                        b'r' => out.push(b'\r'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'u' => {
                            let h = self.b.get(self.i..self.i + 4).and_then(|x| std::str::from_utf8(x).ok());
                            let cp = h.and_then(|x| u32::from_str_radix(x, 16).ok());
                            let Some(cp) = cp else { return self.err("bad \\u escape") };
                            self.i += 4;
                            let ch = char::from_u32(cp).unwrap_or('\u{FFFD}');
                            let mut buf = [0u8; 4];
                            out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                        }
                        x => out.push(x),
                    }
                }
                x => out.push(x),
            }
        }
        String::from_utf8(out).map_err(|_| "json: bad utf-8".into())
    }
}

/// An optional id field: None when absent or null, an error when not a string.
fn id_field(set: &Json, key: &str) -> Result<Option<String>, String> {
    match set.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Str(s)) => Ok(Some(to_id(s))),
        Some(_) => Err(format!("{} is not a string", key)),
    }
}

const STAT_KEYS: [&str; 6] = ["hp", "atk", "def", "spa", "spd", "spe"];

/// A Showdown set to a MonSpec. Unknown ids, wrong types and impossible values are errors; an
/// absent item, nature or stat point means none, neutral, 0; keys CG does not read (level, ivs,
/// name, ...) are ignored.
pub fn mon_spec(set: &Json) -> Result<MonSpec, String> {
    if !matches!(set, Json::Obj(_)) {
        return Err("set is not an object".into());
    }
    let sid = id_field(set, "species")?.unwrap_or_default();
    if sid.is_empty() {
        return Err("species missing".into());
    }
    let species = SpeciesId::from_id(&sid).ok_or_else(|| format!("unknown species {:?}", sid))?;
    let item = match id_field(set, "item")? {
        None => ItemId::NONE,
        Some(i) if i.is_empty() => ItemId::NONE,
        Some(i) => ItemId::from_id(&i).ok_or_else(|| format!("unknown item {:?}", i))?,
    };
    let aid = id_field(set, "ability")?.unwrap_or_default();
    if aid.is_empty() {
        return Err("ability missing".into());
    }
    let ability = AbilityId::from_id(&aid).ok_or_else(|| format!("unknown ability {:?}", aid))?;
    let list = match set.get("moves") {
        None | Some(Json::Null) => return Err("moves missing".into()),
        Some(Json::Arr(v)) => v.as_slice(),
        Some(_) => return Err("moves is not a list".into()),
    };
    let mut moves = [MoveId::NONE; 4];
    let mut n = 0;
    for m in list {
        // an empty or null entry is an empty slot (Showdown writes them)
        let id = match m {
            Json::Null => continue,
            Json::Str(s) => to_id(s),
            _ => return Err("a move is not a string".into()),
        };
        if id.is_empty() {
            continue;
        }
        if n >= 4 {
            return Err("more than four moves".into());
        }
        moves[n] = MoveId::from_id(&id).ok_or_else(|| format!("unknown move {:?}", id))?;
        n += 1;
    }
    if n == 0 {
        return Err("no moves".into());
    }
    let nid = id_field(set, "nature")?.unwrap_or_default();
    let nature = d::nature_from_id(if nid.is_empty() { "serious" } else { &nid }).ok_or_else(|| format!("unknown nature {:?}", nid))?;
    let mut evs = [0u8; 6];
    match set.get("evs") {
        None | Some(Json::Null) => {}
        Some(e @ Json::Obj(_)) => {
            for (i, k) in STAT_KEYS.iter().enumerate() {
                let v = match e.get(k) {
                    None | Some(Json::Null) => 0.0,
                    Some(Json::Num(x)) => *x,
                    Some(_) => return Err(format!("evs.{} is not a number", k)),
                };
                if !(0.0..=255.0).contains(&v) || v.fract() != 0.0 {
                    return Err(format!("evs.{} is {} (need a whole number 0..255)", k, v));
                }
                evs[i] = v as u8;
            }
        }
        Some(_) => return Err("evs is not an object".into()),
    }
    let g = match set.get("gender") {
        None | Some(Json::Null) => "",
        Some(Json::Str(s)) => s.as_str(),
        Some(_) => return Err("gender is not a string".into()),
    };
    let gender = match (g, species.data().gender) {
        // a species of one gender (or none) has it whatever the set says
        (_, "M") => 1,
        (_, "F") => 2,
        (_, "N") => 0,
        ("M", _) => 1,
        ("F", _) => 2,
        ("N", _) => return Err("gender N, but the species is male or female".into()),
        ("", _) => return Err("gender missing (the species can be M or F)".into()),
        (x, _) => return Err(format!("gender {:?} (need M or F)", x)),
    };
    Ok(MonSpec { species, ability, item, moves, nmoves: n as u8, nature, evs, gender })
}

/// A team of six sets, in file order.
pub type Team = [MonSpec; 6];

/// A team's sets: the team itself when it is a list, its `team` when it is an object
/// (`{"date", "source", "id", "team"}`); None otherwise.
pub fn team_sets(t: &Json) -> Option<&Json> {
    match t {
        Json::Arr(_) => Some(t),
        Json::Obj(_) => t.get("team").filter(|x| matches!(x, Json::Arr(_))),
        _ => None,
    }
}

/// Where a team in a teams file came from: its date (an ISO date, or a date-time, as `check_date`
/// gives it), source and id; all None for a team written as a plain list (undated: oldest).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TeamMeta {
    /// the team's date
    pub date: Option<String>,
    /// where it came from (for example `LADDER`)
    pub source: Option<String>,
    /// its id in its source
    pub id: Option<String>,
}

/// A team object's date, source and id (none for a list); an error for a date that is not an ISO
/// date or date-time, or a source or id that is not text.
pub fn team_meta(t: &Json) -> Result<TeamMeta, String> {
    if !matches!(t, Json::Obj(_)) {
        return Ok(TeamMeta::default());
    }
    let text = |k: &str| -> Result<Option<String>, String> {
        match t.get(k) {
            None | Some(Json::Null) => Ok(None),
            Some(Json::Str(s)) => Ok(Some(s.clone())),
            Some(_) => Err(format!("{} is not a string", k)),
        }
    };
    let date = text("date")?.map(|d| check_date(&d)).transpose()?;
    Ok(TeamMeta { date, source: text("source")?, id: text("id")? })
}

/// Days from 1970-01-01 of a proleptic Gregorian date.
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// The date (YYYY-MM-DD) `days` from 1970-01-01.
pub fn civil_from_days(days: i64) -> String {
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + (m <= 2) as i64;
    format!("{:04}-{:02}-{:02}", y, m, d)
}

/// An ISO date (`2026-12-05`) or date-time (`2026-12-05T01:34:08`, a space for the `T`, seconds,
/// fractions and a zone `Z` or `+01:00` allowed), as kept: the `T` form. Dates compare as written
/// (the day first, then the time).
pub fn check_date(s: &str) -> Result<String, String> {
    let bad = || format!("date {:?}: need an ISO date (YYYY-MM-DD) or date-time (YYYY-MM-DDTHH:MM[:SS])", s);
    let s = s.trim();
    let b = s.as_bytes();
    if b.len() < 10 || b[4] != b'-' || b[7] != b'-' || ![0, 1, 2, 3, 5, 6, 8, 9].iter().all(|&i| b[i].is_ascii_digit()) {
        return Err(bad());
    }
    let (y, m, d): (i64, u32, u32) = (s[0..4].parse().unwrap(), s[5..7].parse().unwrap(), s[8..10].parse().unwrap());
    if !(1..=12).contains(&m) || d == 0 || civil_from_days(days_from_civil(y, m, d)) != s[0..10] {
        return Err(bad());
    }
    if b.len() == 10 {
        return Ok(s.to_string());
    }
    let rest = &s[11..];
    let r = rest.as_bytes();
    let time_ok = (b[10] == b'T' || b[10] == b' ')
        && r.len() >= 5
        && r[0].is_ascii_digit()
        && r[1].is_ascii_digit()
        && r[2] == b':'
        && r[3].is_ascii_digit()
        && r[4].is_ascii_digit()
        && rest[0..2].parse::<u32>().map_or(false, |h| h < 24)
        && rest[3..5].parse::<u32>().map_or(false, |x| x < 60)
        && rest[5..].bytes().all(|c| c.is_ascii_digit() || matches!(c, b':' | b'.' | b'+' | b'-' | b'Z'));
    if !time_ok {
        return Err(bad());
    }
    Ok(format!("{}T{}", &s[0..10], rest))
}

/// A filter on dated teams or sightings: `recent` N keeps the N most recent (by date, the latest
/// first; ties keep file order; undated last), `since` a day keeps those dated on or after it
/// (undated ones are left out). Both: `since` first, then the N most recent of those.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct DateFilter {
    /// keep the N most recent
    pub recent: Option<usize>,
    /// keep those dated on or after this ISO date
    pub since: Option<String>,
}

impl DateFilter {
    /// Whether the filter keeps everything.
    pub fn is_none(&self) -> bool {
        self.recent.is_none() && self.since.is_none()
    }
    /// `recent` (a whole number, at least 1) and `since` (an ISO date) as given by a caller.
    pub fn new(recent: Option<usize>, since: Option<&str>) -> Result<DateFilter, String> {
        if recent == Some(0) {
            return Err("recent: need a whole number, at least 1".into());
        }
        let since = match since {
            None => None,
            Some(s) => {
                let d = check_date(s).map_err(|e| format!("since: {}", e))?;
                if d.len() != 10 {
                    return Err(format!("since: {:?}: need a day (YYYY-MM-DD)", s));
                }
                Some(d)
            }
        };
        Ok(DateFilter { recent, since })
    }
    /// Whether a date passes `since`.
    pub fn after(&self, date: Option<&str>) -> bool {
        match (&self.since, date) {
            (None, _) => true,
            (Some(_), None) => false,
            (Some(s), Some(d)) => &d[..10] >= s.as_str(),
        }
    }
    /// The indices of `dates` kept, ascending.
    pub fn select(&self, dates: &[Option<String>]) -> Vec<usize> {
        let mut keep: Vec<usize> = (0..dates.len()).filter(|&i| self.after(dates[i].as_deref())).collect();
        if let Some(n) = self.recent {
            // the latest first; stable, so ties keep file order; undated (None) last
            keep.sort_by(|&a, &b| dates[b].cmp(&dates[a]));
            keep.truncate(n);
            keep.sort();
        }
        keep
    }
    /// "recent=500,since=2026-12-01" for notes and messages; "" when none.
    pub fn describe(&self) -> String {
        let mut v = Vec::new();
        if let Some(n) = self.recent {
            v.push(format!("recent={}", n));
        }
        if let Some(s) = &self.since {
            v.push(format!("since={}", s));
        }
        v.join(",")
    }
}

/// How many of `dates` are dated and undated, and the first and last date.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DateInfo {
    /// dates given
    pub dated: usize,
    /// dates missing
    pub undated: usize,
    /// the earliest and latest date
    pub first: Option<String>,
    pub last: Option<String>,
}

impl DateInfo {
    /// The counts and range of `dates`.
    pub fn of(dates: &[Option<String>]) -> DateInfo {
        let mut i = DateInfo::default();
        for d in dates {
            match d {
                None => i.undated += 1,
                Some(d) => {
                    i.dated += 1;
                    if i.first.as_ref().map_or(true, |f| d < f) {
                        i.first = Some(d.clone());
                    }
                    if i.last.as_ref().map_or(true, |l| d > l) {
                        i.last = Some(d.clone());
                    }
                }
            }
        }
        i
    }
}

/// One team's sets, or why it cannot be used ("set 2 (Gyarados): unknown move ..."). A team is a
/// list of six sets, or an object with them under `team` (and `date`, `source`, `id`: `team_meta`).
pub fn read_team(t: &Json) -> Result<Team, String> {
    read_team_full(t).map(|x| x.team)
}

/// Combinations of build alternatives enumerated per team at most (`Joint`); past it a game's
/// builds are drawn by seeded redraws.
pub const COMBO_CAP: usize = 16384;
/// Redraws of a team past `COMBO_CAP` before its most probable combination found is taken.
pub const REDRAWS: usize = 10_000;
/// Builds a member may list at most (a build's index is reported as an `i8`, -1 a plain set).
pub const MAX_BUILDS: usize = 127;
/// Nodes the enumeration of a team's combinations visits at most (past it: redraws).
const COMBO_NODES: usize = 2_000_000;

/// A team whose members carry build alternatives: per member its alternatives (a plain set is one,
/// reported as index -1) and their shares normalised to sum 1 (a share of 0 is kept, never drawn).
/// A game draws the six jointly: each combination whose held items are distinct (no item never
/// clashes) is weighted by the product of its shares. Up to `COMBO_CAP` such combinations are
/// enumerated once, when the team is read, and a draw is one uniform over their cumulative weights;
/// past it a draw redraws the six independently by share until the items are distinct (the same
/// distribution), at most `REDRAWS` times, then takes the most probable combination found. A team
/// with a single combination draws nothing.
#[derive(Clone, Debug, Default)]
pub struct Joint {
    /// per member, its alternatives
    pub alts: [Vec<MonSpec>; 6],
    /// per member, its alternatives' shares, summing to 1
    pub shares: [Vec<f64>; 6],
    /// members written as a plain set
    pub plain: [bool; 6],
    combos: Vec<[u8; 6]>,
    cum: Vec<f64>,
    /// combinations with distinct items: all of them up to `COMBO_CAP`, else `COMBO_CAP + 1`
    /// (redraws)
    pub n_combos: usize,
    /// the most probable combination found (the pool's team holds it)
    pub best: [u8; 6],
}

fn items_clash(alts: &[Vec<MonSpec>; 6], pick: &[u8], m: usize, k: usize) -> bool {
    let it = alts[m][k].item;
    it != ItemId::NONE && (0..m).any(|j| alts[j][pick[j] as usize].item == it)
}

/// The depth-first enumeration of a team's combinations: members in order, alternatives with a
/// positive share only, a clashing item pruned.
struct Enum {
    pick: [u8; 6],
    combos: Vec<[u8; 6]>,
    cum: Vec<f64>,
    total: f64,
    nodes: usize,
    /// past `COMBO_CAP` combinations or `COMBO_NODES` nodes: no longer listed
    over: bool,
    /// the most probable combination found and its weight
    best: Option<(f64, [u8; 6])>,
}

impl Enum {
    fn walk(&mut self, j: &Joint, m: usize, w: f64) {
        // past the node budget, only until one combination is found
        if self.nodes > COMBO_NODES && self.best.is_some() {
            return;
        }
        self.nodes += 1;
        if self.nodes > COMBO_NODES {
            self.over = true;
        }
        if m == 6 {
            if self.best.map_or(true, |b| w > b.0) {
                self.best = Some((w, self.pick));
            }
            if !self.over {
                if self.combos.len() >= COMBO_CAP {
                    self.over = true;
                } else {
                    self.total += w;
                    self.combos.push(self.pick);
                    self.cum.push(self.total);
                }
            }
            return;
        }
        for k in 0..j.alts[m].len() {
            if j.shares[m][k] <= 0.0 || items_clash(&j.alts, &self.pick[..], m, k) {
                continue;
            }
            self.pick[m] = k as u8;
            self.walk(j, m + 1, w * j.shares[m][k]);
        }
    }
}

impl Joint {
    fn new(alts: [Vec<MonSpec>; 6], shares: [Vec<f64>; 6], plain: [bool; 6]) -> Result<Joint, String> {
        let mut j = Joint { alts, shares, plain, ..Joint::default() };
        let mut e = Enum { pick: [0; 6], combos: Vec::new(), cum: Vec::new(), total: 0.0, nodes: 0, over: false, best: None };
        e.walk(&j, 0, 1.0);
        let Some((_, best)) = e.best else { return Err("no combination of the builds holds six distinct items (Item Clause)".into()) };
        j.best = best;
        if e.over {
            j.n_combos = COMBO_CAP + 1;
        } else {
            j.n_combos = e.combos.len();
            j.combos = e.combos;
            j.cum = e.cum;
        }
        Ok(j)
    }

    /// The team of a combination.
    pub fn team(&self, c: &[u8; 6]) -> Team {
        std::array::from_fn(|m| self.alts[m][c[m] as usize])
    }

    /// The alternative index per member as reported (-1 for a plain set).
    pub fn report(&self, c: &[u8; 6]) -> [i8; 6] {
        std::array::from_fn(|m| if self.plain[m] { -1 } else { c[m] as i8 })
    }

    fn uniform(rng: &mut Seeded) -> f64 {
        (rng.next_u64() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
    }

    /// One game's combination, drawn with `rng` (nothing drawn when there is one combination).
    pub fn draw(&self, rng: &mut Seeded) -> [u8; 6] {
        if self.n_combos == 1 {
            return self.best;
        }
        if !self.combos.is_empty() {
            let x = Joint::uniform(rng) * self.cum.last().copied().unwrap_or(0.0);
            let i = self.cum.partition_point(|&c| c <= x).min(self.combos.len() - 1);
            return self.combos[i];
        }
        let mut pick = [0u8; 6];
        for _ in 0..REDRAWS {
            let mut ok = true;
            for m in 0..6 {
                let x = Joint::uniform(rng);
                let mut run = 0.0;
                let n = self.shares[m].len();
                // the last alternative with a positive share when x rounds onto the end
                let mut k = (0..n).rev().find(|&k| self.shares[m][k] > 0.0).unwrap_or(0);
                for (i, s) in self.shares[m].iter().enumerate() {
                    run += s;
                    if x < run && *s > 0.0 {
                        k = i;
                        break;
                    }
                }
                if items_clash(&self.alts, &pick[..], m, k) {
                    ok = false;
                    break;
                }
                pick[m] = k as u8;
            }
            if ok {
                return pick;
            }
        }
        self.best
    }

    /// The probability of each enumerated combination (None past `COMBO_CAP`).
    pub fn probabilities(&self) -> Option<Vec<([u8; 6], f64)>> {
        if self.combos.is_empty() {
            return None;
        }
        let t = *self.cum.last().unwrap();
        let mut prev = 0.0;
        Some(
            self.combos
                .iter()
                .zip(&self.cum)
                .map(|(c, &x)| {
                    let p = (x - prev) / t;
                    prev = x;
                    (*c, p)
                })
                .collect(),
        )
    }
}

/// One battle a team was seen in (`"brings"`): the members brought (slots 0..5 in the team's order,
/// up to three; fewer when not all were seen) and the lead (None: not known).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bring {
    /// the battle's id, when recorded
    pub battle: Option<String>,
    /// the members brought (team slots)
    pub brought: Vec<u8>,
    /// the lead (team slot)
    pub lead: Option<u8>,
}

/// Everything a team object may hold beyond its six sets.
#[derive(Clone, Debug, Default)]
pub struct ReadTeam {
    /// the six sets; with alternatives, the most probable combination
    pub team: Team,
    /// date, source and id
    pub meta: TeamMeta,
    /// the team's draw weight (`"weight"`; None: not given, 1)
    pub weight: Option<f64>,
    /// with build alternatives on any member
    pub joint: Option<Joint>,
    /// the battles it was seen in
    pub brings: Vec<Bring>,
    /// for a build table (`players::TeamSets`)
    pub sets: players::TeamSets,
}

fn slot_of(x: &Json, what: &str) -> Result<u8, String> {
    match x {
        Json::Num(v) if v.fract() == 0.0 && (0.0..=5.0).contains(v) => Ok(*v as u8),
        _ => Err(format!("{}: need a slot 0..5", what)),
    }
}

/// A team object's `brings`: a list of `{"battle", "brought": [slots], "lead": slot | null}`.
pub fn read_brings(t: &Json) -> Result<Vec<Bring>, String> {
    let list = match t.get("brings") {
        None | Some(Json::Null) => return Ok(Vec::new()),
        Some(Json::Arr(v)) => v,
        Some(_) => return Err("brings is not a list".into()),
    };
    let mut out = Vec::with_capacity(list.len());
    for (i, b) in list.iter().enumerate() {
        let what = format!("brings {}", i);
        if !matches!(b, Json::Obj(_)) {
            return Err(format!("{}: not an object", what));
        }
        let battle = match b.get("battle") {
            None | Some(Json::Null) => None,
            Some(Json::Str(s)) => Some(s.clone()),
            Some(_) => return Err(format!("{}: battle is not a string", what)),
        };
        let slots = b.get("brought").and_then(Json::as_arr).ok_or_else(|| format!("{}: brought is not a list of slots", what))?;
        if slots.len() > 3 {
            return Err(format!("{}: {} slots brought (at most 3)", what, slots.len()));
        }
        let mut brought = Vec::with_capacity(3);
        for x in slots {
            let s = slot_of(x, &format!("{} brought", what))?;
            if brought.contains(&s) {
                return Err(format!("{}: slot {} brought twice", what, s));
            }
            brought.push(s);
        }
        let lead = match b.get("lead") {
            None | Some(Json::Null) => None,
            Some(x) => Some(slot_of(x, &format!("{} lead", what))?),
        };
        if let Some(l) = lead {
            if !brought.contains(&l) {
                return Err(format!("{}: lead {} is not among the brought {:?}", what, l, brought));
            }
        }
        out.push(Bring { battle, brought, lead });
    }
    Ok(out)
}

/// A team object's `weight`: a finite number, at least 0 (None when absent).
pub fn team_weight(t: &Json) -> Result<Option<f64>, String> {
    match t.get("weight") {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Num(w)) if w.is_finite() && *w >= 0.0 => Ok(Some(*w)),
        Some(x) => Err(format!("weight {:?}: need a finite number, at least 0", x)),
    }
}

/// The parts of a member's `"confirmed"` ({"moves", "item", "ability"}) a build lacks, as text;
/// None when it holds them all. Ids compared as Showdown writes them.
pub fn confirmed_missing(confirmed: &Json, build: &Json) -> Result<Option<String>, String> {
    if matches!(confirmed, Json::Null) {
        return Ok(None);
    }
    if !matches!(confirmed, Json::Obj(_)) {
        return Err("confirmed is not an object".into());
    }
    let mut miss = Vec::new();
    let has: Vec<String> = build.get("moves").and_then(Json::as_arr).map_or(Vec::new(), |v| v.iter().filter_map(Json::as_str).map(to_id).collect());
    match confirmed.get("moves") {
        None | Some(Json::Null) => {}
        Some(Json::Arr(v)) => {
            for m in v {
                let id = m.as_str().map(to_id).ok_or("confirmed moves: a move is not a string")?;
                if !id.is_empty() && !has.contains(&id) {
                    miss.push(format!("move {}", id));
                }
            }
        }
        Some(_) => return Err("confirmed moves is not a list".into()),
    }
    for k in ["item", "ability"] {
        match confirmed.get(k) {
            None | Some(Json::Null) => {}
            Some(Json::Str(s)) => {
                let b = build.get(k).and_then(Json::as_str).map(to_id).unwrap_or_default();
                if to_id(s) != b {
                    miss.push(format!("{} {}", k, to_id(s)));
                }
            }
            Some(_) => return Err(format!("confirmed {} is not a string", k)),
        }
    }
    Ok(if miss.is_empty() { None } else { Some(miss.join(", ")) })
}

/// A member written with build alternatives: `{"species", "builds": [...], "confirmed"}`.
pub fn is_alternatives(member: &Json) -> bool {
    member.get("builds").is_some()
}

/// A member's builds as sets (each with the member's species when it names none) and their shares
/// as written (`share`, default 1), or why they cannot be used.
fn member_builds(member: &Json) -> Result<Vec<(MonSpec, f64)>, String> {
    let sid = id_field(member, "species")?.unwrap_or_default();
    let species = SpeciesId::from_id(&sid).ok_or_else(|| if sid.is_empty() { "species missing".to_string() } else { format!("unknown species {:?}", sid) })?;
    let builds = member.get("builds").and_then(Json::as_arr).filter(|v| !v.is_empty()).ok_or("builds is not a non-empty list of sets")?;
    if builds.len() > MAX_BUILDS {
        return Err(format!("{} builds (at most {})", builds.len(), MAX_BUILDS));
    }
    let confirmed = member.get("confirmed").unwrap_or(&Json::Null);
    let mut out = Vec::with_capacity(builds.len());
    for (k, b) in builds.iter().enumerate() {
        let Json::Obj(fields) = b else { return Err(format!("build {}: not an object", k)) };
        let share = match b.get("share") {
            None | Some(Json::Null) => 1.0,
            Some(Json::Num(x)) if x.is_finite() && *x >= 0.0 => *x,
            Some(x) => return Err(format!("build {}: share {:?} (need a finite number, at least 0)", k, x)),
        };
        let spec = if b.get("species").is_some() {
            mon_spec(b)
        } else {
            let mut f = fields.clone();
            f.push(("species".into(), Json::Str(sid.clone())));
            mon_spec(&Json::Obj(f))
        }
        .map_err(|e| format!("build {}: {}", k, e))?;
        if spec.species != species {
            return Err(format!("build {}: species {} is not the member's {}", k, spec.species.id(), species.id()));
        }
        if let Some(miss) = confirmed_missing(confirmed, b)? {
            return Err(format!("build {}: lacks the confirmed {}", k, miss));
        }
        out.push((spec, share));
    }
    let total: f64 = out.iter().map(|x| x.1).sum();
    if total <= 0.0 {
        return Err("every build has share 0".into());
    }
    for x in out.iter_mut() {
        x.1 /= total;
    }
    Ok(out)
}

/// One team in full: its sets (a member may be a plain set or carry build alternatives), its meta,
/// weight and brings; or why it cannot be used ("set 2 (Gyarados): build 1: unknown move ...").
pub fn read_team_full(t: &Json) -> Result<ReadTeam, String> {
    let meta = team_meta(t)?;
    let weight = if matches!(t, Json::Obj(_)) { team_weight(t)? } else { None };
    let brings = if matches!(t, Json::Obj(_)) { read_brings(t)? } else { Vec::new() };
    let sets = team_sets(t).and_then(Json::as_arr).ok_or("not a list of sets (or an object with one under \"team\")")?;
    if sets.len() != 6 {
        return Err(format!("{} sets, need 6", sets.len()));
    }
    let mut out = ReadTeam { meta, weight, brings, ..ReadTeam::default() };
    let mut alts: [Vec<MonSpec>; 6] = Default::default();
    let mut shares: [Vec<f64>; 6] = Default::default();
    let mut plain = [true; 6];
    for (i, s) in sets.iter().enumerate() {
        let name = s.get("species").and_then(Json::as_str).unwrap_or("?");
        if is_alternatives(s) {
            let b = member_builds(s).map_err(|e| format!("set {} ({}): {}", i, name, e))?;
            plain[i] = false;
            alts[i] = b.iter().map(|x| x.0).collect();
            shares[i] = b.iter().map(|x| x.1).collect();
            out.sets.members[i] = b;
            out.sets.item_seen[i] = s.get("confirmed").and_then(|c| c.get("item")).and_then(Json::as_str).is_some();
        } else {
            let m = mon_spec(s).map_err(|e| format!("set {} ({}): {}", i, name, e))?;
            alts[i] = vec![m];
            shares[i] = vec![1.0];
            out.team[i] = m;
        }
    }
    if plain.iter().any(|p| !p) {
        let j = Joint::new(alts, shares, plain)?;
        out.team = j.team(&j.best);
        out.joint = Some(j);
    }
    out.sets.ladder = out.meta.source.as_deref() == Some(LADDER);
    out.sets.weight = out.weight;
    out.sets.battles = out.brings.len() as u32;
    for b in &out.brings {
        for &s in &b.brought {
            out.sets.brought[s as usize] += 1;
        }
    }
    // each recorded battle's day, from the team's `battles` list by battle id (read only by the
    // per-battle weighting, `sets::Weigh`; a battle without a date there is undated)
    let days: Vec<(String, i64)> = match t.get("battles") {
        Some(Json::Arr(v)) => v.iter().filter_map(|x| Some((x.get("battle")?.as_str()?.to_string(), day_of(x.get("date")?.as_str()?)?))).collect(),
        _ => Vec::new(),
    };
    out.sets.sightings = out.brings.iter().map(|b| (b.battle.as_ref().and_then(|id| days.iter().find(|d| &d.0 == id).map(|d| d.1)), b.brought.iter().fold(0u8, |m, &s| m | 1 << s))).collect();
    Ok(out)
}

/// The day of an ISO date or date-time (its first ten characters) as days from 1970-01-01; None
/// when it is not one.
pub fn day_of(s: &str) -> Option<i64> {
    let d = check_date(s).ok()?;
    let (y, m, dd) = (d.get(0..4)?.parse().ok()?, d.get(5..7)?.parse().ok()?, d.get(8..10)?.parse().ok()?);
    Some(days_from_civil(y, m, dd))
}

/// The `source` of the teams the live-play client met on the ladder: their recorded brings count in
/// lookahead's build table (`lookahead@seenweight`).
pub const LADDER: &str = "pcsa-ladder";

/// How a battle's two teams are made from the pool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TeamMode {
    /// the sets as written
    AsGiven,
    /// the resolver's current scope: No Ability, no item, four distinct moves drawn from the
    /// stage-3 pool
    Stage3,
}

/// One seat's weighted draw over pool indices: the weights and their running sum.
#[derive(Clone, Debug)]
pub struct DrawTable {
    w: Vec<f64>,
    cum: Vec<f64>,
}

impl DrawTable {
    /// A table over these weights.
    pub fn new(w: Vec<f64>) -> DrawTable {
        let mut cum = Vec::with_capacity(w.len());
        let mut t = 0.0;
        for x in &w {
            t += x;
            cum.push(t);
        }
        DrawTable { w, cum }
    }

    fn support(&self) -> Vec<usize> {
        (0..self.w.len()).filter(|&i| self.w[i] > 0.0).collect()
    }

    /// Index i with probability w[i] / sum, drawn over the weights without `skip` (never returned).
    /// One 53-bit uniform and a binary search. Needs a positive weight outside `skip`.
    pub fn sample(&self, rng: &mut Seeded, skip: Option<usize>) -> usize {
        let total = *self.cum.last().unwrap_or(&0.0);
        let ws = skip.map_or(0.0, |k| self.w[k]);
        let u = (rng.next_u64() >> 11) as f64 * (1.0 / (1u64 << 53) as f64);
        let mut x = u * (total - ws);
        if let Some(k) = skip {
            let before = if k == 0 { 0.0 } else { self.cum[k - 1] };
            if x >= before {
                x += ws;
            }
        }
        let i = self.cum.partition_point(|&c| c <= x);
        if i < self.w.len() && self.w[i] > 0.0 && Some(i) != skip {
            return i;
        }
        // x rounded onto the end of the table: the last eligible index
        (0..self.w.len()).rev().find(|&j| self.w[j] > 0.0 && Some(j) != skip).expect("a positive weight")
    }
}

/// The team pool: the accepted teams of a teams file and how games draw from them.
#[derive(Clone, Debug, Default)]
pub struct TeamPool {
    /// the accepted teams; a pool index is an index into this
    pub teams: Vec<Team>,
    /// the index in the file of each accepted team
    pub file_index: Vec<usize>,
    /// the teams in the file that were not accepted: (index in the file, reason)
    pub errors: Vec<(usize, String)>,
    /// teams in the file, accepted or not
    pub file_count: usize,
    /// weighted draws: the first seat's table and the other's; None draws uniformly
    weights: Option<[DrawTable; 2]>,
    /// the ruleset the teams were checked against (None: only read)
    pub ruleset: Option<Arc<Ruleset>>,
    /// per accepted team, its date (None: undated, a plain list or an object without one)
    pub dates: Vec<Option<String>>,
    /// teams accepted but left out by a date filter (`filter`)
    pub filtered: usize,
    /// the date filter applied (none: every accepted team)
    pub date_filter: DateFilter,
    /// accepted teams with a warning of the ruleset check: (index in the file, warning)
    pub warnings: Vec<(usize, String)>,
    /// per accepted team, its `id` (None: a plain list, or an object without one)
    pub ids: Vec<Option<String>>,
    /// per accepted team, its `source`
    pub sources: Vec<Option<String>>,
    /// per accepted team, its build alternatives drawn jointly (None: six plain sets)
    pub joints: Vec<Option<Arc<Joint>>>,
    /// per accepted team, the battles it was seen in (`brings`; empty when none recorded)
    pub brings: Vec<Vec<Bring>>,
    /// per accepted team, what a build table counts beyond its sets (`players::TeamSets`)
    pub sets: Vec<players::TeamSets>,
    /// the teams' own `weight`s, one per team in the file (1 where not given); None when no team
    /// gives one
    pub file_weights: Option<Vec<f64>>,
    /// the draw tables come from `file_weights` (not from `set_weights`)
    weights_from_file: bool,
}

/// One game's two teams as drawn: pool indices, the teams, and per team the alternative drawn per
/// member (-1 for a plain set; `Joint::report`).
#[derive(Clone, Copy, Debug)]
pub struct Drawn {
    /// the pool indices
    pub ids: [usize; 2],
    /// the teams
    pub teams: [Team; 2],
    /// per team, the alternative drawn per member
    pub builds: [[i8; 6]; 2],
}

/// The alternative indices of a team of plain sets.
pub const PLAIN_BUILDS: [i8; 6] = [-1; 6];

/// The first `k` reasons, for a message.
pub fn first_errors(errors: &[(usize, String)], k: usize) -> String {
    let v: Vec<String> = errors.iter().take(k).map(|(i, e)| format!("team {}: {}", i, e)).collect();
    v.join("; ")
}

impl TeamPool {
    /// Reads a teams.json, keeping every team that is six valid sets and the reason for each one
    /// that is not. No minimum count (`from_json` needs two).
    pub fn read(text: &str) -> Result<TeamPool, String> {
        TeamPool::read_under(text, None)
    }

    /// `read`, with each readable team then checked against a ruleset (legality, learnsets,
    /// clauses, stat points); a team failing it is not accepted. Battles from this pool start under
    /// the ruleset's overrides.
    pub fn read_under(text: &str, ruleset: Option<Arc<Ruleset>>) -> Result<TeamPool, String> {
        let j = Json::parse(text)?;
        let list = j.as_arr().ok_or("teams: not a list")?;
        let mut p = TeamPool { file_count: list.len(), ..TeamPool::default() };
        let mut file_weights = vec![1.0; list.len()];
        let mut weighted = false;
        for (i, t) in list.iter().enumerate() {
            // the set format first (its reasons name the set), then the ruleset
            let full = match read_team_full(t) {
                Ok(x) => x,
                Err(e) => {
                    p.errors.push((i, e));
                    continue;
                }
            };
            if let Some(w) = full.weight {
                file_weights[i] = w;
                weighted = true;
            }
            let team = full.team;
            let date = full.meta.date.clone();
            if let Some(r) = &ruleset {
                let problems = r.check_team(t);
                let (warn, bad): (Vec<_>, Vec<_>) = problems.iter().partition(|x| x.is_warning());
                if !bad.is_empty() {
                    let v: Vec<String> = bad.iter().map(|x| format!("{}: {}", x.kind, x.msg)).collect();
                    p.errors.push((i, format!("ruleset {}: {}", r.name, v.join("; "))));
                    continue;
                }
                p.warnings.extend(warn.first().map(|w| (i, format!("{}: {}", w.kind, w.msg))));
            }
            p.teams.push(team);
            p.file_index.push(i);
            p.dates.push(date);
            p.ids.push(full.meta.id);
            p.sources.push(full.meta.source);
            p.joints.push(full.joint.map(Arc::new));
            p.brings.push(full.brings);
            p.sets.push(full.sets);
        }
        p.ruleset = ruleset;
        if weighted {
            p.file_weights = Some(file_weights);
        }
        p.apply_file_weights_quietly();
        Ok(p)
    }

    /// The file's weights as draw tables, when they are not all equal over the accepted teams
    /// (equal weights draw uniformly, as a file without them); errors (no positive weight, a single
    /// team) are left to `at_least_two`.
    fn apply_file_weights_quietly(&mut self) {
        let _ = self.apply_file_weights();
    }

    /// The file's own weights (`file_weights`) over the teams kept, unless `set_weights` replaced
    /// them.
    fn apply_file_weights(&mut self) -> Result<(), String> {
        if self.weights.is_some() && !self.weights_from_file {
            return Ok(());
        }
        self.weights = None;
        self.weights_from_file = false;
        let Some(w) = self.file_weights.clone() else { return Ok(()) };
        let kept: Vec<f64> = self.file_index.iter().map(|&f| w[f]).collect();
        if kept.is_empty() {
            return Ok(());
        }
        if kept.iter().all(|&x| x == kept[0]) && kept[0] > 0.0 {
            return Ok(());
        }
        let total: f64 = kept.iter().sum();
        if total <= 0.0 {
            let by = if self.date_filter.is_none() { String::new() } else { format!(" after {}", self.date_filter.describe()) };
            return Err(format!("weight: the {} teams kept{} all have weight 0; nothing can be drawn", kept.len(), by));
        }
        self.set_tables(&w, &w, true, "weight")?;
        self.weights_from_file = true;
        Ok(())
    }

    /// Keeps only the accepted teams `f` keeps (`DateFilter`; file order kept), the others counted
    /// in `filtered`. Before `set_weights` (weights stay one per team in the file); the file's own
    /// weights apply to the teams kept.
    pub fn filter(&mut self, f: &DateFilter) {
        if f.is_none() {
            return;
        }
        let keep = f.select(&self.dates);
        self.filtered += self.teams.len() - keep.len();
        self.date_filter = f.clone();
        self.teams = keep.iter().map(|&i| self.teams[i]).collect();
        self.file_index = keep.iter().map(|&i| self.file_index[i]).collect();
        self.dates = keep.iter().map(|&i| self.dates[i].clone()).collect();
        self.ids = keep.iter().map(|&i| self.ids[i].clone()).collect();
        self.sources = keep.iter().map(|&i| self.sources[i].clone()).collect();
        self.joints = keep.iter().map(|&i| self.joints[i].clone()).collect();
        self.brings = keep.iter().map(|&i| self.brings[i].clone()).collect();
        self.sets = keep.iter().map(|&i| self.sets[i].clone()).collect();
        if self.weights_from_file {
            self.weights = None;
        }
        self.apply_file_weights_quietly();
    }

    /// Whether any accepted team carries build alternatives.
    pub fn has_alternatives(&self) -> bool {
        self.joints.iter().any(|j| j.is_some())
    }

    /// The accepted teams' dates: how many are dated and the range.
    pub fn date_info(&self) -> DateInfo {
        DateInfo::of(&self.dates)
    }

    /// The table overrides battles from this pool start under.
    pub fn overrides(&self) -> &Overrides {
        self.ruleset.as_ref().map_or(&NO_OVERRIDES, |r| &r.overrides)
    }

    /// Reads a teams.json; teams that are not six valid sets are dropped and listed in `errors`.
    /// Needs at least two valid teams.
    pub fn from_json(text: &str) -> Result<TeamPool, String> {
        TeamPool::read(text)?.at_least_two()
    }

    /// `from_json`, refusing the file when any team is not accepted.
    pub fn from_json_strict(text: &str) -> Result<TeamPool, String> {
        let p = TeamPool::read(text)?;
        if !p.errors.is_empty() {
            return Err(p.dropped_message());
        }
        p.at_least_two()
    }

    /// Errs when fewer than two teams were accepted, or when the file's own weights (`weight`) over
    /// the teams kept cannot draw two different teams.
    pub fn at_least_two(self) -> Result<TeamPool, String> {
        self.at_least_two_with(true)
    }

    /// `at_least_two`; with `file_weights` false the file's own weights are not checked (nor
    /// applied): for a caller that replaces them with `set_weights` next (an explicit
    /// `team_weights`).
    pub fn at_least_two_with(mut self, file_weights: bool) -> Result<TeamPool, String> {
        if self.teams.len() >= 2 && file_weights {
            self.apply_file_weights()?;
        }
        if self.teams.len() < 2 {
            let why = if self.errors.is_empty() { String::new() } else { format!(" ({})", first_errors(&self.errors, 3)) };
            if self.filtered > 0 {
                return Err(format!("teams: need at least two teams, {} kept by {} of {} accepted ({} in the file){}", self.teams.len(), self.date_filter.describe(), self.teams.len() + self.filtered, self.file_count, why));
            }
            return Err(format!("teams: need at least two valid teams, {} of {} accepted{}", self.teams.len(), self.file_count, why));
        }
        Ok(self)
    }

    /// The pool of a teams file (`from_json` on its text).
    pub fn from_file(path: &str) -> Result<TeamPool, String> {
        TeamPool::from_json(&read_file(path)?)
    }

    /// `from_file` for command-line tools: one line on stderr when teams were dropped.
    pub fn open(path: &str) -> Result<TeamPool, String> {
        let p = TeamPool::from_file(path)?;
        if !p.errors.is_empty() {
            eprintln!("warning: {}: {}", path, p.dropped_message());
        }
        Ok(p)
    }

    /// "k of n teams not accepted: team i: reason; ..." with the first three reasons.
    pub fn dropped_message(&self) -> String {
        format!("{} of {} teams not accepted: {}", self.errors.len(), self.file_count, first_errors(&self.errors, 3))
    }

    /// Weighted draws. `first` holds the weights of the seat that draws first (the agent's),
    /// `other` those of the other seat; each has one weight per team in the file (weights of teams
    /// not accepted are ignored). The two teams of a game stay distinct: the other seat draws from
    /// its weights without the first seat's team. `same` says both are one sequence (for the
    /// messages).
    ///
    /// These weights replace the file's own (`weight` on a team object; `file_weights`), never
    /// multiply them.
    pub fn set_weights(&mut self, first: &[f64], other: &[f64], same: bool) -> Result<(), String> {
        self.set_tables(first, other, same, "team_weights")?;
        self.weights_from_file = false;
        Ok(())
    }

    fn set_tables(&mut self, first: &[f64], other: &[f64], same: bool, name: &str) -> Result<(), String> {
        let mut tables = Vec::with_capacity(2);
        for (k, w) in [first, other].iter().enumerate() {
            let who = if same { name.to_string() } else { format!("{}[{}]", name, k) };
            if w.len() != self.file_count {
                return Err(format!("{}: {} weights for {} teams in the file", who, w.len(), self.file_count));
            }
            if let Some(i) = w.iter().position(|x| !x.is_finite()) {
                return Err(format!("{}: the weight of team {} is {} (need a finite number)", who, i, w[i]));
            }
            if let Some(i) = w.iter().position(|x| *x < 0.0) {
                return Err(format!("{}: the weight of team {} is negative ({})", who, i, w[i]));
            }
            let t = DrawTable::new(self.file_index.iter().map(|&f| w[f]).collect());
            if t.support().is_empty() {
                return Err(format!("{}: no accepted team has a positive weight", who));
            }
            tables.push(t);
        }
        let (a, b) = (tables[0].support(), tables[1].support());
        if b.len() == 1 && a.contains(&b[0]) {
            let f = self.file_index[b[0]];
            return Err(if same {
                format!("{}: only team {} has a positive weight; a game needs two different teams", name, f)
            } else {
                format!("{}: the second seat can draw only team {}, which the first seat can draw too; a game needs two different teams", name, f)
            });
        }
        let t1 = tables.pop().unwrap();
        let t0 = tables.pop().unwrap();
        self.weights = Some([t0, t1]);
        Ok(())
    }

    /// Whether draws are weighted.
    pub fn weighted(&self) -> bool {
        self.weights.is_some()
    }

    /// Two distinct teams for one battle, drawn with `rng`, made per `mode`. Returns the pool
    /// indices too.
    pub fn draw(&self, rng: &mut Seeded, mode: TeamMode) -> ([usize; 2], [Team; 2]) {
        self.draw_for(rng, mode, 0)
    }

    /// `draw` where seat `first` draws first, from the first weights. Without weights the draw is
    /// uniform (seat 0 first) and `first` is not used.
    pub fn draw_for(&self, rng: &mut Seeded, mode: TeamMode, first: usize) -> ([usize; 2], [Team; 2]) {
        let d = self.draw_full(rng, mode, first);
        (d.ids, d.teams)
    }

    /// `draw_for` with the build alternative drawn per member (`Joint::draw`, from `rng` after the
    /// two teams, seat 0's team first; a team of plain sets or of a single combination draws
    /// nothing, so a pool without alternatives draws exactly as `draw_for`).
    pub fn draw_full(&self, rng: &mut Seeded, mode: TeamMode, first: usize) -> Drawn {
        let (a, b) = match &self.weights {
            None => {
                let n = self.teams.len() as u32;
                let a = rng.below(n) as usize;
                let mut b = rng.below(n - 1) as usize;
                if b >= a {
                    b += 1;
                }
                (a, b)
            }
            Some([w0, w1]) => {
                let x = w0.sample(rng, None);
                let y = w1.sample(rng, Some(x));
                if first == 0 {
                    (x, y)
                } else {
                    (y, x)
                }
            }
        };
        let mut out = [self.teams[a], self.teams[b]];
        let mut builds = [PLAIN_BUILDS; 2];
        for (k, id) in [a, b].into_iter().enumerate() {
            if let Some(j) = self.joints.get(id).and_then(|j| j.as_ref()) {
                let c = j.draw(rng);
                out[k] = j.team(&c);
                builds[k] = j.report(&c);
            }
        }
        if mode == TeamMode::Stage3 {
            for team in out.iter_mut() {
                for m in team.iter_mut() {
                    m.ability = abilities::NOABILITY;
                    m.item = ItemId::NONE;
                    let mv = distinct(rng, STAGE3_MOVES.len(), 4);
                    m.moves = [STAGE3_MOVES[mv[0]], STAGE3_MOVES[mv[1]], STAGE3_MOVES[mv[2]], STAGE3_MOVES[mv[3]]];
                    m.nmoves = 4;
                }
            }
        }
        Drawn { ids: [a, b], teams: out, builds }
    }
}

/// A teams file's text.
pub fn read_file(path: &str) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {}", path, e))
}

/// k distinct indices of 0..n (partial Fisher-Yates)
pub fn distinct(rng: &mut Seeded, n: usize, k: usize) -> [usize; 4] {
    debug_assert!(k <= 4 && k <= n);
    let mut out = [0usize; 4];
    for i in 0..k {
        // rejection over the few already drawn: fine for k <= 4
        loop {
            let x = rng.below(n as u32) as usize;
            if !out[..i].contains(&x) {
                out[i] = x;
                break;
            }
        }
    }
    out
}

/// SplitMix64 finaliser: derives independent seeds from a master seed.
pub fn mix(a: u64, b: u64) -> u64 {
    let mut z = a ^ b.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(0x632B_E59B_D9B4_E019);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}
