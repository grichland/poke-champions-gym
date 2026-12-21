//! The controller's messages (`contracts/LIVE-DOUBLES.md` section 2), read whole with no session
//! state: a message is either read into `Message` or refused with one error code and the field it
//! names. A field the contract does not name, at any level, is `bad_field` naming its path. What
//! needs the session (a battle CG does not hold, a cut, an anomaly) is left to it:
//! `battle_start.picks` that are not four different indices are kept as `picks_ignored`, and a set
//! without nature or points is read and reported by `Set::full`.
//!
//! The types mirror the contract: a field or variant named as in the contract means what the
//! contract says it means.

use super::spec::{self, shape, CONTRACT, ERRORS, HEADER_KINDS, INT_MAX, MAX_DEPTH, MOVES_MAX, PICKS, STAT_MAX, TEAM, TYPES, UNSUPPORTED};
use crate::ruleset::Ruleset;
use battle::json::Json;
use cg_engine::sim::data::{nature_from_id, to_id, AbilityId, ItemId, MoveId, SpeciesId};

/// An error code of the contract (`contracts/LIVE-DOUBLES.md` section 7.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    BadJson,
    BadType,
    BadVersion,
    NoBattle,
    BadField,
    BadPicks,
    BadLines,
    Unsupported,
    Ruleset,
}

impl Code {
    /// Every code, in the order of `spec::ERRORS`.
    pub const ALL: [Code; 9] = [Code::BadJson, Code::BadType, Code::BadVersion, Code::NoBattle, Code::BadField, Code::BadPicks, Code::BadLines, Code::Unsupported, Code::Ruleset];
    /// The code's id as the contract writes it.
    pub fn id(self) -> &'static str {
        ERRORS[Code::ALL.iter().position(|c| *c == self).unwrap()]
    }
    /// The code with this id.
    pub fn from_id(s: &str) -> Option<Code> {
        ERRORS.iter().position(|e| *e == s).map(|i| Code::ALL[i])
    }
}

/// A message refused: the code and what it names (a field path, or a line index for `bad_lines`).
/// Holds no line text.
#[derive(Clone, Debug, PartialEq)]
pub struct MsgError {
    /// the error code
    pub code: Code,
    /// what the error names
    pub message: String,
}

impl MsgError {
    fn new(code: Code, message: impl Into<String>) -> MsgError {
        MsgError { code, message: message.into() }
    }
    /// The reply: `{"error":{"code","message"}}`.
    pub fn to_json(&self) -> Json {
        let mut e = Json::obj();
        e.set("code", self.code.id());
        e.set("message", self.message.as_str());
        let mut o = Json::obj();
        o.set("error", e);
        o
    }
}

type R<T> = Result<T, MsgError>;

fn bad(path: impl Into<String>) -> MsgError {
    MsgError::new(Code::BadField, path)
}

/// What the session's ruleset knows, for the `ruleset` error. `Tables` knows every id of the
/// engine's tables; a `Ruleset` knows what it allows on a team.
pub trait Known {
    /// Whether the species id is known.
    fn species(&self, id: &str) -> bool;
    /// Whether the move id is known.
    fn move_(&self, id: &str) -> bool;
    /// Whether the item id is known.
    fn item(&self, id: &str) -> bool;
    /// Whether the ability id is known.
    fn ability(&self, id: &str) -> bool;
    /// Whether the nature id is known.
    fn nature(&self, id: &str) -> bool {
        nature_from_id(id).is_some()
    }
}

/// The engine's tables.
#[derive(Clone, Copy, Debug, Default)]
pub struct Tables;

impl Known for Tables {
    fn species(&self, id: &str) -> bool {
        SpeciesId::from_id(id).is_some()
    }
    fn move_(&self, id: &str) -> bool {
        MoveId::from_id(id).is_some()
    }
    fn item(&self, id: &str) -> bool {
        ItemId::from_id(id).is_some()
    }
    fn ability(&self, id: &str) -> bool {
        AbilityId::from_id(id).is_some()
    }
}

impl Known for Ruleset {
    fn species(&self, id: &str) -> bool {
        SpeciesId::from_id(id).is_some_and(|s| self.team_species.has(s.0 as usize))
    }
    fn move_(&self, id: &str) -> bool {
        MoveId::from_id(id).is_some_and(|m| self.moves.has(m.0 as usize))
    }
    fn item(&self, id: &str) -> bool {
        ItemId::from_id(id).is_some_and(|i| self.items.has(i.0 as usize))
    }
    fn ability(&self, id: &str) -> bool {
        AbilityId::from_id(id).is_some_and(|a| self.abilities.has(a.0 as usize))
    }
}

/// A set's gender.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gender {
    M,
    F,
}

/// One set of `battle_start.own_team`. Ids are Showdown ids; stats and points are in the order hp,
/// atk, def, spa, spd, spe.
#[derive(Clone, Debug, PartialEq)]
pub struct Set {
    pub species: String,
    /// None: holds no item
    pub item: Option<String>,
    pub ability: String,
    pub moves: Vec<String>,
    pub nature: Option<String>,
    /// hp, atk, def, spa, spd, spe
    pub points: Option<[i32; 6]>,
    /// the stats as the game shows them (`stats.hp` is the max HP)
    pub stats: [i32; 6],
    pub gender: Option<Gender>,
}

impl Set {
    /// Nature and points present: a set the versions can be built from.
    pub fn full(&self) -> bool {
        self.nature.is_some() && self.points.is_some()
    }
}

/// The side a move targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetSide {
    /// our side (an ally)
    Own,
    /// the opposing side
    Opp,
}

/// A move's target: a side and the position letter of the game's line (0 for `a`, 1 for `b`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    pub side: TargetSide,
    pub pos: u8,
}

/// One position's order, in the game's positions.
#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    /// a move, its target when it has one, and whether the Pokemon Mega Evolves
    Move { mv: String, target: Option<Target>, mega: bool },
    /// a switch to the named species
    Switch { mon: String },
    /// no choice at this position; the move when known (ignored when read)
    Forced { mv: Option<String> },
    /// no action at this position
    Pass,
}

impl Order {
    /// One of `spec::ORDER_FORMS`.
    pub fn form(&self) -> &'static str {
        match self {
            Order::Move { target: Some(_), .. } => spec::ORDER_FORMS[0],
            Order::Move { target: None, .. } => spec::ORDER_FORMS[1],
            Order::Switch { .. } => spec::ORDER_FORMS[2],
            Order::Forced { mv: None } => spec::ORDER_FORMS[3],
            Order::Forced { mv: Some(_) } => spec::ORDER_FORMS[4],
            Order::Pass => spec::ORDER_FORMS[5],
        }
    }

    /// An order as a controller writes it (`mega` may be left out).
    pub fn read(j: &Json, path: &str) -> R<Order> {
        keys(j, "order", path)?;
        let kind = req_str(j, "kind", path)?;
        // a field of another kind of order is refused
        let only = |allowed: &[&str]| -> R<()> {
            for k in j.as_obj().unwrap().keys() {
                if !allowed.contains(&k.as_str()) && !j.get(k).unwrap().is_null() {
                    return Err(bad(format!("{}.{}", path, k)));
                }
            }
            Ok(())
        };
        match kind.as_str() {
            "move" => {
                only(&["kind", "move", "target", "mega"])?;
                let target = match opt(j, "target") {
                    None => None,
                    Some(t) => Some(read_target(t, &format!("{}.target", path))?),
                };
                Ok(Order::Move { mv: req_str(j, "move", path)?, target, mega: opt_bool(j, "mega", path)?.unwrap_or(false) })
            }
            "switch" => {
                only(&["kind", "mon"])?;
                Ok(Order::Switch { mon: req_str(j, "mon", path)? })
            }
            "forced" => {
                only(&["kind", "move"])?;
                Ok(Order::Forced { mv: opt_str(j, "move", path)? })
            }
            "pass" => {
                only(&["kind"])?;
                Ok(Order::Pass)
            }
            _ => Err(bad(format!("{}.kind", path))),
        }
    }

    /// The order as CG writes it: `mega` always on a move.
    pub fn to_json(&self) -> Json {
        let mut o = Json::obj();
        match self {
            Order::Move { mv, target, mega } => {
                o.set("kind", "move");
                o.set("move", mv.as_str());
                if let Some(t) = target {
                    let mut x = Json::obj();
                    x.set("side", if t.side == TargetSide::Own { "own" } else { "opp" });
                    x.set("pos", t.pos as i64);
                    o.set("target", x);
                }
                o.set("mega", *mega);
            }
            Order::Switch { mon } => {
                o.set("kind", "switch");
                o.set("mon", mon.as_str());
            }
            Order::Forced { mv } => {
                o.set("kind", "forced");
                if let Some(m) = mv {
                    o.set("move", m.as_str());
                }
            }
            Order::Pass => o.set("kind", "pass"),
        }
        o
    }
}

fn read_target(j: &Json, path: &str) -> R<Target> {
    keys(j, "target", path)?;
    let side = match req_str(j, "side", path)?.as_str() {
        "own" => TargetSide::Own,
        "opp" => TargetSide::Opp,
        _ => return Err(bad(format!("{}.side", path))),
    };
    Ok(Target { side, pos: pos01(j, "pos", path)?.ok_or_else(|| bad(format!("{}.pos", path)))? })
}

/// Two orders, position `a` then `b`.
fn two_orders(j: &Json, path: &str) -> R<[Order; 2]> {
    let a = j.as_arr().filter(|a| a.len() == 2).ok_or_else(|| bad(path))?;
    Ok([Order::read(&a[0], &format!("{}[0]", path))?, Order::read(&a[1], &format!("{}[1]", path))?])
}

/// What the controller did when CG could not answer, or when the game chose for us.
#[derive(Clone, Debug, PartialEq)]
pub enum Fallback {
    /// orders the controller sent for a decision request
    Orders { seq: i64, orders: [Order; 2], reason: Option<String> },
    /// a decision request answered with no orders
    NoOrders { seq: i64, reason: Option<String> },
    /// preview picks the controller made
    Picks { picks: [u8; 4], reason: Option<String> },
}

impl Fallback {
    /// One of the first three `spec::FALLBACK_FORMS`.
    pub fn form(&self) -> &'static str {
        match self {
            Fallback::Orders { .. } => spec::FALLBACK_FORMS[0],
            Fallback::NoOrders { .. } => spec::FALLBACK_FORMS[1],
            Fallback::Picks { .. } => spec::FALLBACK_FORMS[2],
        }
    }

    fn read(j: &Json, path: &str) -> R<Fallback> {
        keys(j, "fallback", path)?;
        let reason = opt_str(j, "reason", path)?;
        if let Some(p) = opt(j, "picks") {
            if opt(j, "seq").is_some() || opt(j, "orders").is_some() {
                return Err(bad(format!("{}.{}", path, if opt(j, "seq").is_some() { "seq" } else { "orders" })));
            }
            let picks = four_picks(p).ok_or_else(|| MsgError::new(Code::BadPicks, format!("{}.picks", path)))?;
            return Ok(Fallback::Picks { picks, reason });
        }
        let seq = req_int(j, "seq", path)?;
        match opt(j, "orders") {
            Some(o) => Ok(Fallback::Orders { seq, orders: two_orders(o, &format!("{}.orders", path))?, reason }),
            None => Ok(Fallback::NoOrders { seq, reason }),
        }
    }
}

/// One position of an `offer`, as the action screen showed it.
#[derive(Clone, Debug, PartialEq)]
pub struct Pos {
    /// None: an empty position
    pub mon: Option<String>,
    pub moves: Vec<String>,
    pub switches: Vec<String>,
    pub mega: bool,
    pub locked: bool,
    pub pass: bool,
}

/// `decision_request.refused`: the two orders tried, and the position the game named.
#[derive(Clone, Debug, PartialEq)]
pub struct Refused {
    pub orders: [Order; 2],
    pub position: Option<u8>,
}

/// The kind of a decision request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Turn,
    Replace,
}

/// When in the turn a decision request comes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    TurnStart,
    EndOfTurn,
    MidTurn,
}

impl When {
    /// The id as the contract writes it.
    pub fn id(self) -> &'static str {
        match self {
            When::TurnStart => "turn_start",
            When::EndOfTurn => "end_of_turn",
            When::MidTurn => "mid_turn",
        }
    }
}

/// `decision_request` (`contracts/LIVE-DOUBLES.md` section 2.4).
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub seq: i64,
    pub kind: Kind,
    pub when: When,
    pub deadline_ms: Option<i64>,
    /// position `a` then `b`, the game's
    pub offer: Option<[Pos; 2]>,
    pub refused: Option<Refused>,
    pub retry: bool,
    pub replay: bool,
    /// the orders the game took (a replayed request)
    pub played: Option<[Order; 2]>,
}

/// A battle's result as `battle_end` reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Win,
    Loss,
    Tie,
    Forfeit,
    Unknown,
}

/// A message's body, one variant per message type.
#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    BattleStart {
        seat: u8,
        own_team: Vec<Set>,
        /// None: unread
        opp_preview: Vec<Option<String>>,
        /// as played: the first at the game's left lead position
        picks: Option<[u8; 4]>,
        /// `picks` was sent and is not four different indices of `own_team`
        picks_ignored: bool,
    },
    PreviewRequest { deadline_ms: Option<i64>, replay: bool, played: Option<[u8; 4]> },
    /// `fallback` applies before the lines, in order; `fallback_list`: it came as a list
    Lines { lines: Vec<String>, fallback: Vec<Fallback>, fallback_list: bool },
    DecisionRequest(Request),
    BattleEnd { result: Outcome },
    Status,
}

/// A message from the controller. `battle` is None only for a `status` that names none.
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    /// the battle tag the message is about
    pub battle: Option<String>,
    /// what it says
    pub body: Body,
}

impl Message {
    /// The message type as the contract writes it.
    pub fn type_name(&self) -> &'static str {
        match self.body {
            Body::BattleStart { .. } => TYPES[0],
            Body::PreviewRequest { .. } => TYPES[1],
            Body::Lines { .. } => TYPES[2],
            Body::DecisionRequest(_) => TYPES[3],
            Body::BattleEnd { .. } => TYPES[4],
            Body::Status => TYPES[5],
        }
    }

}

/// A line's kind: the word after its first `|` (empty for the blank line `|`).
pub fn line_kind(line: &str) -> &str {
    let rest = line.strip_prefix('|').unwrap_or(line);
    rest.split('|').next().unwrap_or("")
}

/// A header line CG ignores in `lines` (and counts).
pub fn is_header(line: &str) -> bool {
    HEADER_KINDS.contains(&line_kind(line))
}

/// One message as JSON text.
pub fn parse_text(text: &str, known: &dyn Known) -> R<Message> {
    match read_json(text) {
        Ok(j) => parse(&j, known),
        Err(e) => Err(MsgError::new(Code::BadJson, e)),
    }
}

/// JSON text as the contract reads it: strict numbers, no raw control character in a string, nested
/// at most `MAX_DEPTH` deep. Checked in one flat pass before `Json::parse`, which is lenient and
/// recursive.
pub fn read_json(text: &str) -> Result<Json, String> {
    let b = text.as_bytes();
    let (mut i, mut depth) = (0, 0usize);
    while i < b.len() {
        match b[i] {
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    if b[i] < 0x20 {
                        return Err(format!("json: control character in a string at {}", i));
                    }
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                i += 1;
            }
            b'[' | b'{' => {
                depth += 1;
                if depth > MAX_DEPTH {
                    return Err(format!("json: nested deeper than {} at {}", MAX_DEPTH, i));
                }
                i += 1;
            }
            b']' | b'}' => {
                depth = depth.saturating_sub(1);
                i += 1;
            }
            b'-' | b'+' | b'.' | b'0'..=b'9' => {
                // the run `Json::parse` reads as one number
                let s = i;
                while i < b.len() && matches!(b[i], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') {
                    i += 1;
                }
                if !json_number(&b[s..i]) {
                    return Err(format!("json: bad number at {}", s));
                }
            }
            _ => i += 1,
        }
    }
    Json::parse(text)
}

/// `-?(0|[1-9][0-9]*)(.[0-9]+)?([eE][+-]?[0-9]+)?`
fn json_number(t: &[u8]) -> bool {
    let digits = |i: &mut usize| {
        let s = *i;
        while *i < t.len() && t[*i].is_ascii_digit() {
            *i += 1;
        }
        *i > s
    };
    let mut i = usize::from(t.first() == Some(&b'-'));
    match t.get(i) {
        Some(b'0') => i += 1,
        Some(b'1'..=b'9') => {
            digits(&mut i);
        }
        _ => return false,
    }
    if t.get(i) == Some(&b'.') {
        i += 1;
        if !digits(&mut i) {
            return false;
        }
    }
    if matches!(t.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(t.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        if !digits(&mut i) {
            return false;
        }
    }
    i == t.len()
}

/// A whole number held exactly (at most `INT_MAX` in size); None for anything else.
pub fn int(j: &Json) -> Option<i64> {
    j.as_f64().filter(|n| n.fract() == 0.0 && n.abs() <= INT_MAX as f64).map(|n| n as i64)
}

/// One message.
pub fn parse(j: &Json, known: &dyn Known) -> R<Message> {
    if j.as_obj().is_none() {
        return Err(MsgError::new(Code::BadJson, "not an object"));
    }
    if let Some(v) = j.get("v") {
        if v.as_str() != Some(CONTRACT) {
            return Err(MsgError::new(Code::BadVersion, "v"));
        }
    }
    let ty = j.get("type").and_then(|t| t.as_str()).ok_or_else(|| MsgError::new(Code::BadType, "type"))?;
    if UNSUPPORTED.contains(&ty) {
        return Err(MsgError::new(Code::Unsupported, ty));
    }
    if !TYPES.contains(&ty) {
        return Err(MsgError::new(Code::BadType, "type"));
    }
    let battle = match j.get("battle") {
        None | Some(Json::Null) if ty == "status" => None,
        None | Some(Json::Null) => return Err(MsgError::new(Code::NoBattle, "battle")),
        Some(Json::Str(s)) if s.is_empty() && ty != "status" => return Err(MsgError::new(Code::NoBattle, "battle")),
        Some(Json::Str(s)) => Some(s.clone()),
        Some(_) => return Err(bad("battle")),
    };
    keys(j, ty, "")?;
    let body = match ty {
        "battle_start" => battle_start(j, known)?,
        "preview_request" => Body::PreviewRequest {
            deadline_ms: deadline(j)?,
            replay: opt_bool(j, "replay", "")?.unwrap_or(false),
            played: match opt(j, "played") {
                None => None,
                Some(p) => {
                    keys(p, "played", "played")?;
                    if opt(p, "orders").is_some() {
                        return Err(bad("played.orders"));
                    }
                    let x = opt(p, "picks").ok_or_else(|| bad("played.picks"))?;
                    Some(four_picks(x).ok_or_else(|| MsgError::new(Code::BadPicks, "played.picks"))?)
                }
            },
        },
        "lines" => {
            let lines = match j.get("lines") {
                None | Some(Json::Null) => return Err(bad("lines")),
                Some(Json::Arr(a)) => {
                    let mut out = Vec::with_capacity(a.len());
                    for (i, x) in a.iter().enumerate() {
                        out.push(x.as_str().ok_or_else(|| MsgError::new(Code::BadLines, format!("lines[{}]", i)))?.to_string());
                    }
                    out
                }
                Some(_) => return Err(MsgError::new(Code::BadLines, "lines")),
            };
            let (fallback, fallback_list) = match opt(j, "fallback") {
                None => (vec![], false),
                Some(Json::Arr(a)) => (a.iter().enumerate().map(|(i, x)| Fallback::read(x, &format!("fallback[{}]", i))).collect::<R<Vec<_>>>()?, true),
                Some(x) => (vec![Fallback::read(x, "fallback")?], false),
            };
            Body::Lines { lines, fallback, fallback_list }
        }
        "decision_request" => Body::DecisionRequest(request(j)?),
        "battle_end" => Body::BattleEnd {
            result: match req_str(j, "result", "")?.as_str() {
                "win" => Outcome::Win,
                "loss" => Outcome::Loss,
                "tie" => Outcome::Tie,
                "forfeit" => Outcome::Forfeit,
                "unknown" => Outcome::Unknown,
                _ => return Err(bad("result")),
            },
        },
        _ => Body::Status,
    };
    Ok(Message { battle, body })
}

fn battle_start(j: &Json, known: &dyn Known) -> R<Body> {
    let seat = pos01(j, "seat", "")?.ok_or_else(|| bad("seat"))?;
    let team = j.get("own_team").and_then(|t| t.as_arr()).filter(|t| t.len() == TEAM).ok_or_else(|| bad("own_team"))?;
    let mut own_team = Vec::with_capacity(6);
    for (i, s) in team.iter().enumerate() {
        own_team.push(read_set(s, &format!("own_team[{}]", i))?);
    }
    for i in 0..TEAM {
        if own_team[..i].iter().any(|s| s.species == own_team[i].species) {
            return Err(bad(format!("own_team[{}].species", i)));
        }
    }
    let prev = j.get("opp_preview").and_then(|t| t.as_arr()).filter(|t| t.len() == TEAM).ok_or_else(|| bad("opp_preview"))?;
    let mut opp_preview: Vec<Option<String>> = Vec::with_capacity(6);
    for (i, x) in prev.iter().enumerate() {
        opp_preview.push(match x {
            Json::Null => None,
            Json::Str(s) => {
                let id = to_id(s);
                if opp_preview.iter().any(|p| p.as_deref() == Some(id.as_str())) {
                    return Err(bad(format!("opp_preview[{}]", i)));
                }
                Some(id)
            }
            _ => return Err(bad(format!("opp_preview[{}]", i))),
        });
    }
    // ids last: a message of the wrong shape is a field error before it is a ruleset one
    for (i, s) in own_team.iter().enumerate() {
        let p = |f: &str| MsgError::new(Code::Ruleset, format!("own_team[{}].{}", i, f));
        if !known.species(&s.species) {
            return Err(p("species"));
        }
        if s.item.as_deref().is_some_and(|x| !known.item(x)) {
            return Err(p("item"));
        }
        if !known.ability(&s.ability) {
            return Err(p("ability"));
        }
        if let Some(k) = s.moves.iter().position(|m| !known.move_(m)) {
            return Err(p(&format!("moves[{}]", k)));
        }
        if s.nature.as_deref().is_some_and(|x| !known.nature(x)) {
            return Err(p("nature"));
        }
    }
    if let Some(i) = opp_preview.iter().position(|x| x.as_deref().is_some_and(|s| !known.species(s))) {
        return Err(MsgError::new(Code::Ruleset, format!("opp_preview[{}]", i)));
    }
    let (picks, picks_ignored) = match opt(j, "picks") {
        None => (None, false),
        Some(p) => match four_picks(p) {
            Some(x) => (Some(x), false),
            None => (None, true),
        },
    };
    Ok(Body::BattleStart { seat, own_team, opp_preview, picks, picks_ignored })
}

fn read_set(j: &Json, path: &str) -> R<Set> {
    keys(j, "set", path)?;
    let id = |k: &str| -> R<String> { Ok(to_id(&req_str(j, k, path)?)) };
    let moves = j.get("moves").and_then(|m| m.as_arr()).filter(|m| (1..=MOVES_MAX).contains(&m.len())).ok_or_else(|| bad(format!("{}.moves", path)))?;
    let moves = moves.iter().enumerate().map(|(k, m)| m.as_str().map(to_id).ok_or_else(|| bad(format!("{}.moves[{}]", path, k)))).collect::<R<Vec<_>>>()?;
    let gender = match opt(j, "gender") {
        None => None,
        Some(Json::Str(g)) if g == "M" => Some(Gender::M),
        Some(Json::Str(g)) if g == "F" => Some(Gender::F),
        Some(_) => return Err(bad(format!("{}.gender", path))),
    };
    Ok(Set {
        species: id("species")?,
        item: opt_str(j, "item", path)?.map(|x| to_id(&x)).filter(|x| !x.is_empty()),
        ability: id("ability")?,
        moves,
        nature: opt_str(j, "nature", path)?.map(|x| to_id(&x)),
        points: match opt(j, "points") {
            None => None,
            Some(p) => Some(stats6(p, &format!("{}.points", path))?),
        },
        stats: stats6(j.get("stats").ok_or_else(|| bad(format!("{}.stats", path)))?, &format!("{}.stats", path))?,
        gender,
    })
}

fn stats6(j: &Json, path: &str) -> R<[i32; 6]> {
    keys(j, "stat_points", path)?;
    let mut out = [0; 6];
    for (i, (k, _)) in shape("stat_points").unwrap().fields.iter().enumerate() {
        out[i] = j.get(k).and_then(int).filter(|x| (0..=STAT_MAX).contains(x)).ok_or_else(|| bad(format!("{}.{}", path, k)))? as i32;
    }
    Ok(out)
}

fn request(j: &Json) -> R<Request> {
    let seq = req_int(j, "seq", "")?;
    let kind = match req_str(j, "kind", "")?.as_str() {
        "turn" => Kind::Turn,
        "replace" => Kind::Replace,
        _ => return Err(bad("kind")),
    };
    let when = match (kind, opt_str(j, "when", "")?.as_deref()) {
        (Kind::Turn, None | Some("turn_start")) => When::TurnStart,
        (Kind::Replace, Some("end_of_turn")) => When::EndOfTurn,
        (Kind::Replace, Some("mid_turn")) => When::MidTurn,
        _ => return Err(bad("when")),
    };
    let offer = match opt(j, "offer") {
        None => None,
        Some(o) => {
            keys(o, "offer", "offer")?;
            let ps = o.get("positions").and_then(|p| p.as_arr()).filter(|p| p.len() == 2).ok_or_else(|| bad("offer.positions"))?;
            Some([read_pos(&ps[0], "offer.positions[0]")?, read_pos(&ps[1], "offer.positions[1]")?])
        }
    };
    let refused = match opt(j, "refused") {
        None => None,
        Some(r) => {
            keys(r, "refused", "refused")?;
            let orders = two_orders(r.get("orders").unwrap_or(&Json::Null), "refused.orders")?;
            Some(Refused { orders, position: pos01(r, "position", "refused")? })
        }
    };
    let retry = opt_bool(j, "retry", "")?.unwrap_or(false);
    if retry && refused.is_some() {
        return Err(bad("retry"));
    }
    let replay = opt_bool(j, "replay", "")?.unwrap_or(false);
    let played = match opt(j, "played") {
        None => None,
        Some(_) if !replay => return Err(bad("played")),
        Some(p) => {
            keys(p, "played", "played")?;
            if opt(p, "picks").is_some() {
                return Err(bad("played.picks"));
            }
            Some(two_orders(p.get("orders").unwrap_or(&Json::Null), "played.orders")?)
        }
    };
    Ok(Request { seq, kind, when, deadline_ms: deadline(j)?, offer, refused, retry, replay, played })
}

fn read_pos(j: &Json, path: &str) -> R<Pos> {
    keys(j, "position", path)?;
    let words = |k: &str| -> R<Vec<String>> {
        let a = j.get(k).and_then(|x| x.as_arr()).ok_or_else(|| bad(format!("{}.{}", path, k)))?;
        a.iter().map(|x| x.as_str().map(to_id).ok_or_else(|| bad(format!("{}.{}", path, k)))).collect()
    };
    let flag = |k: &str| -> R<bool> { j.get(k).and_then(|x| x.as_bool()).ok_or_else(|| bad(format!("{}.{}", path, k))) };
    let mon = match j.get("mon") {
        Some(Json::Null) => None,
        Some(Json::Str(s)) => Some(to_id(s)),
        _ => return Err(bad(format!("{}.mon", path))),
    };
    Ok(Pos { mon, moves: words("moves")?, switches: words("switches")?, mega: flag("mega")?, locked: flag("locked")?, pass: flag("pass")? })
}

// ---------------------------------------------------------------- helpers

/// `j` must be an object holding only fields of shape `name`; else `bad_field` naming `path` or the
/// field.
fn keys(j: &Json, name: &str, path: &str) -> R<()> {
    let m = j.as_obj().ok_or_else(|| bad(if path.is_empty() { name } else { path }))?;
    let sh = shape(name).expect("a shape of the contract");
    match m.keys().find(|k| !sh.fields.iter().any(|f| f.0 == k.as_str())) {
        Some(k) => Err(bad(join(path, k))),
        None => Ok(()),
    }
}

fn join(path: &str, k: &str) -> String {
    if path.is_empty() {
        k.to_string()
    } else {
        format!("{}.{}", path, k)
    }
}

/// A field present and not null.
fn opt<'a>(j: &'a Json, k: &str) -> Option<&'a Json> {
    j.get(k).filter(|v| !v.is_null())
}

fn req_str(j: &Json, k: &str, path: &str) -> R<String> {
    opt(j, k).and_then(|x| x.as_str()).filter(|s| !s.is_empty()).map(str::to_string).ok_or_else(|| bad(join(path, k)))
}

fn opt_str(j: &Json, k: &str, path: &str) -> R<Option<String>> {
    match opt(j, k) {
        None => Ok(None),
        Some(x) => x.as_str().map(|s| Some(s.to_string())).ok_or_else(|| bad(join(path, k))),
    }
}

fn req_int(j: &Json, k: &str, path: &str) -> R<i64> {
    opt(j, k).and_then(int).ok_or_else(|| bad(join(path, k)))
}

fn opt_bool(j: &Json, k: &str, path: &str) -> R<Option<bool>> {
    match opt(j, k) {
        None => Ok(None),
        Some(x) => x.as_bool().map(Some).ok_or_else(|| bad(join(path, k))),
    }
}

/// 0 or 1, when present.
fn pos01(j: &Json, k: &str, path: &str) -> R<Option<u8>> {
    match opt(j, k) {
        None => Ok(None),
        Some(x) => match int(x) {
            Some(n @ 0..=1) => Ok(Some(n as u8)),
            _ => Err(bad(join(path, k))),
        },
    }
}

fn deadline(j: &Json) -> R<Option<i64>> {
    match opt(j, "deadline_ms") {
        None => Ok(None),
        Some(x) => int(x).filter(|n| *n >= 0).map(Some).ok_or_else(|| bad("deadline_ms")),
    }
}

/// Four different indices of a team of six.
pub fn four_picks(j: &Json) -> Option<[u8; 4]> {
    let a = j.as_arr().filter(|a| a.len() == PICKS)?;
    let mut out = [0u8; 4];
    for (i, x) in a.iter().enumerate() {
        let n = int(x).filter(|n| (0..TEAM as i64).contains(n))? as u8;
        if out[..i].contains(&n) {
            return None;
        }
        out[i] = n;
    }
    Some(out)
}
