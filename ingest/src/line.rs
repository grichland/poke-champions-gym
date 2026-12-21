//! Showdown protocol lines: the typed `Line`, `parse`, and printing back to text (`Display`).
//!
//! A line is `|kind|arg|arg|...|[tag]value|...`: the positional arguments come first, then the tags. Kinds
//! the reader does not need are `Line::Ignored` (their text is not kept); a line that does not start with `|`
//! continues the message before it and is ignored too. The empty line and `|` are the blank marker.

use cg_engine::sim::data::Status;
use std::fmt;

/// Kinds read for nothing (or, for `teamsize` and `teampreview`, for their numbers only). `c:` is a chat line
/// with a timestamp. A reader that needs the players' names (to map `win` or a `-message` to a side) reads the
/// `player` lines with `player_line`.
pub const IGNORED_KINDS: [&str; 22] = [
    "t:", "inactive", "inactiveoff", "j", "l", "n", "c", "c:", "raw", "html", "uhtml", "rated", "badge", "rule",
    "gametype", "gen", "tier", "player", "teamsize", "teampreview", "-hint", "-anim",
];

/// The side and the player's name of a `|player|p1|Name|...` line; `None` for any other line. The name is
/// only lent out, never kept in a `Line`.
pub fn player_line(text: &str) -> Option<(u8, &str)> {
    let mut parts = text.strip_prefix("|player|")?.split('|');
    let side = match side_pos(parts.next()?)? {
        (side, None) => side,
        _ => return None,
    };
    Some((side, parts.next().unwrap_or("")))
}

/// What a `-message` line says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MessageKind {
    /// `Name forfeited.`
    Forfeit,
    /// `Name lost due to inactivity.`
    Inactive,
    Other,
}

impl MessageKind {
    const FORFEIT: &'static str = " forfeited.";
    const INACTIVE: &'static str = " lost due to inactivity.";

    /// The kind of a `-message` text: a forfeit, a loss by inactivity, or other.
    pub fn of(text: &str) -> MessageKind {
        if text.ends_with(Self::FORFEIT) {
            MessageKind::Forfeit
        } else if text.ends_with(Self::INACTIVE) {
            MessageKind::Inactive
        } else {
            MessageKind::Other
        }
    }
}

/// The kind name of a line that does not start with `|` (it continues the message before it).
pub const CONTINUATION: &str = "(continued)";

// --------------------------------------------------------------------------------------------- parts

/// A Pokémon: `p1a: Name` (side, position, name) or `p1: Name` (no position).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Ident {
    /// 0 for p1, 1 for p2
    pub side: u8,
    /// 0 for a, 1 for b
    pub pos: Option<u8>,
    pub name: String,
}

impl Ident {
    /// An ident from its parts.
    pub fn new(side: u8, pos: Option<u8>, name: &str) -> Ident {
        Ident { side, pos, name: name.to_string() }
    }

    /// Reads `p1a: Name` or `p1: Name`.
    pub fn parse(s: &str) -> Option<Ident> {
        let (head, name) = s.split_once(": ")?;
        let (side, pos) = side_pos(head)?;
        Some(Ident { side, pos, name: name.to_string() })
    }
}

/// `p1`, `p2b`: the side and the position.
fn side_pos(head: &str) -> Option<(u8, Option<u8>)> {
    let b = head.as_bytes();
    if b.len() < 2 || b[0] != b'p' || !(b'1'..=b'4').contains(&b[1]) {
        return None;
    }
    let side = b[1] - b'1';
    match b.len() {
        2 => Some((side, None)),
        3 if (b'a'..=b'c').contains(&b[2]) => Some((side, Some(b[2] - b'a'))),
        _ => None,
    }
}

fn pos_letter(pos: u8) -> char {
    (b'a' + pos) as char
}

impl fmt::Display for Ident {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.pos {
            Some(p) => write!(f, "p{}{}: {}", self.side + 1, pos_letter(p), self.name),
            None => write!(f, "p{}: {}", self.side + 1, self.name),
        }
    }
}

/// A position without a name (`p2a`), as in the `[spread]` list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Slot {
    pub side: u8,
    pub pos: u8,
}

impl Slot {
    /// Reads `p2a` (a position is required).
    pub fn parse(s: &str) -> Option<Slot> {
        match side_pos(s)? {
            (side, Some(pos)) => Some(Slot { side, pos }),
            _ => None,
        }
    }
}

impl fmt::Display for Slot {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "p{}{}", self.side + 1, pos_letter(self.pos))
    }
}

/// A side as `-sidestart` and `-sideend` name it (`p1: Name`). The player's name is not kept; it prints as
/// the side's own id (`p1: p1`, the tapes' form), so a replay's line with a player's name does not print back
/// to its own text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SideRef(pub u8);

impl SideRef {
    /// Reads `p1: Name` or `p1`.
    pub fn parse(s: &str) -> Option<SideRef> {
        let head = s.split_once(": ").map_or(s, |(h, _)| h);
        match side_pos(head)? {
            (side, None) => Some(SideRef(side)),
            _ => None,
        }
    }
}

impl fmt::Display for SideRef {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "p{}: p{}", self.0 + 1, self.0 + 1)
    }
}

/// `Species, L50, F, shiny, tera:Type`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct Details {
    pub species: String,
    /// Absent at level 100.
    pub level: Option<u8>,
    /// 'M' or 'F'; absent when genderless
    pub gender: Option<char>,
    pub shiny: bool,
    pub tera: Option<String>,
    /// Parts not understood, kept in order.
    pub extra: Vec<String>,
}

impl Details {
    /// Reads a details field (`Garchomp, L50, F`).
    pub fn parse(s: &str) -> Option<Details> {
        let mut it = s.split(", ");
        let species = it.next()?.to_string();
        if species.is_empty() {
            return None;
        }
        let mut d = Details { species, ..Default::default() };
        for p in it {
            if let Some(l) = p.strip_prefix('L').and_then(|x| x.parse::<u8>().ok()) {
                d.level = Some(l);
            } else if p == "M" || p == "F" {
                d.gender = p.chars().next();
            } else if p == "shiny" {
                d.shiny = true;
            } else if let Some(t) = p.strip_prefix("tera:") {
                d.tera = Some(t.to_string());
            } else {
                d.extra.push(p.to_string());
            }
        }
        Some(d)
    }
}

impl fmt::Display for Details {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}", self.species)?;
        if let Some(l) = self.level {
            write!(f, ", L{}", l)?;
        }
        if let Some(g) = self.gender {
            write!(f, ", {}", g)?;
        }
        if self.shiny {
            write!(f, ", shiny")?;
        }
        if let Some(t) = &self.tera {
            write!(f, ", tera:{}", t)?;
        }
        for x in &self.extra {
            write!(f, ", {}", x)?;
        }
        Ok(())
    }
}

/// The HP part of an HP field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hp {
    /// `0 fnt`
    Fainted,
    /// `hp/max`, with the colour letter a public log adds at 20 and 50 (`20/100y`)
    Value { hp: u16, max: u16, color: Option<char> },
}

/// An HP field: the HP and the status word after it (`157/157 brn`, `20/100y par`, `0 fnt`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HpStatus {
    pub hp: Hp,
    pub status: Status,
}

/// The status a status word names (`brn`, `par`, `slp`, `frz`, `psn`, `tox`).
pub fn status_from_word(w: &str) -> Option<Status> {
    Some(match w {
        "brn" => Status::Brn,
        "par" => Status::Par,
        "slp" => Status::Slp,
        "frz" => Status::Frz,
        "psn" => Status::Psn,
        "tox" => Status::Tox,
        _ => return None,
    })
}

impl HpStatus {
    /// Reads an HP field with its status word.
    pub fn parse(s: &str) -> Option<HpStatus> {
        if s == "0 fnt" {
            return Some(HpStatus { hp: Hp::Fainted, status: Status::None });
        }
        let (num, status) = match s.split_once(' ') {
            Some((n, w)) => (n, status_from_word(w)?),
            None => (s, Status::None),
        };
        let (hp, max) = num.split_once('/')?;
        let hp: u16 = hp.parse().ok()?;
        let (max, color) = match max.chars().last() {
            Some(c @ ('y' | 'r' | 'g')) => (&max[..max.len() - 1], Some(c)),
            _ => (max, None),
        };
        if max.is_empty() || !max.bytes().all(|b| b.is_ascii_digit()) || (hp.to_string() != num.split('/').next()?) {
            return None;
        }
        let max: u16 = max.parse().ok()?;
        Some(HpStatus { hp: Hp::Value { hp, max, color }, status })
    }
}

impl fmt::Display for HpStatus {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.hp {
            Hp::Fainted => return write!(f, "0 fnt"),
            Hp::Value { hp, max, color } => {
                write!(f, "{}/{}", hp, max)?;
                if let Some(c) = color {
                    write!(f, "{}", c)?;
                }
            }
        }
        if self.status != Status::None {
            write!(f, " {}", self.status.id())?;
        }
        Ok(())
    }
}

/// A tag's name.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TagKind {
    From,
    Of,
    Spread,
    Still,
    Miss,
    NoTarget,
    Silent,
    Upkeep,
    Anim,
    Msg,
    Eat,
    Weaken,
    Move,
    Wisher,
    PartiallyTrapped,
    Fatigue,
    Consumed,
    Damage,
    Broken,
    Ability,
    Premajor,
    Ohko,
    Weak,
    Other(String),
}

const TAG_NAMES: [(&str, TagKind); 23] = [
    ("from", TagKind::From),
    ("of", TagKind::Of),
    ("spread", TagKind::Spread),
    ("still", TagKind::Still),
    ("miss", TagKind::Miss),
    ("notarget", TagKind::NoTarget),
    ("silent", TagKind::Silent),
    ("upkeep", TagKind::Upkeep),
    ("anim", TagKind::Anim),
    ("msg", TagKind::Msg),
    ("eat", TagKind::Eat),
    ("weaken", TagKind::Weaken),
    ("move", TagKind::Move),
    ("wisher", TagKind::Wisher),
    ("partiallytrapped", TagKind::PartiallyTrapped),
    ("fatigue", TagKind::Fatigue),
    ("consumed", TagKind::Consumed),
    ("damage", TagKind::Damage),
    ("broken", TagKind::Broken),
    ("ability", TagKind::Ability),
    ("premajor", TagKind::Premajor),
    ("ohko", TagKind::Ohko),
    ("weak", TagKind::Weak),
];

impl TagKind {
    /// The tag's name as written between the brackets.
    pub fn name(&self) -> &str {
        match self {
            TagKind::Other(s) => s,
            k => TAG_NAMES.iter().find(|(_, x)| x == k).map(|(n, _)| *n).unwrap_or(""),
        }
    }
    fn of_name(n: &str) -> TagKind {
        TAG_NAMES.iter().find(|(x, _)| *x == n).map(|(_, k)| k.clone()).unwrap_or_else(|| TagKind::Other(n.to_string()))
    }
}

/// `[kind]value`; the value keeps its text as written (Showdown writes `[from] item: X` with a space and
/// `[from]lockedmove` without one).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Tag {
    pub kind: TagKind,
    pub value: String,
}

impl Tag {
    /// A tag with its value as written.
    pub fn new(kind: TagKind, value: &str) -> Tag {
        Tag { kind, value: value.to_string() }
    }
    /// A tag with a value written after a space (`[of] p1a: X`), or none for an empty value.
    pub fn spaced(kind: TagKind, value: &str) -> Tag {
        Tag { kind, value: if value.is_empty() { String::new() } else { format!(" {}", value) } }
    }
    /// A tag with no value.
    pub fn flag(kind: TagKind) -> Tag {
        Tag { kind, value: String::new() }
    }
    fn parse(s: &str) -> Option<Tag> {
        let rest = s.strip_prefix('[')?;
        let (name, value) = rest.split_once(']')?;
        Some(Tag { kind: TagKind::of_name(name), value: value.to_string() })
    }
}

impl fmt::Display for Tag {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "[{}]{}", self.kind.name(), self.value)
    }
}

/// A line's tags, in order.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct Tags(pub Vec<Tag>);

impl Tags {
    /// No tags.
    pub fn none() -> Tags {
        Tags(Vec::new())
    }
    /// Whether a tag of this kind is present.
    pub fn has(&self, k: &TagKind) -> bool {
        self.0.iter().any(|t| &t.kind == k)
    }
    /// The value of the first tag of this kind, trimmed.
    pub fn get(&self, k: &TagKind) -> Option<&str> {
        self.0.iter().find(|t| &t.kind == k).map(|t| t.value.trim())
    }
    /// The `[from]` value, trimmed.
    pub fn from(&self) -> Option<&str> {
        self.get(&TagKind::From)
    }
    /// The `[of]` Pokémon.
    pub fn of(&self) -> Option<Ident> {
        self.get(&TagKind::Of).and_then(Ident::parse)
    }
    /// The `[spread]` list (positions), when the line has one.
    pub fn spread(&self) -> Option<Vec<Slot>> {
        let v = self.get(&TagKind::Spread)?;
        Some(v.split(',').filter_map(|x| Slot::parse(x.trim())).collect())
    }
    /// Appends a tag.
    pub fn push(&mut self, t: Tag) {
        self.0.push(t);
    }
    /// Drops every tag of this kind.
    pub fn remove(&mut self, k: &TagKind) {
        self.0.retain(|t| &t.kind != k);
    }
    /// Whether there is no tag.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

// --------------------------------------------------------------------------------------------- lines

/// What a move line names as its target.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum MoveTarget {
    /// An empty field (`[still]` moves).
    None,
    /// A Pokémon.
    Who(Ident),
    /// The text `null` (a move with no target left).
    Null,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
/// How a Pokémon came in: `switch`, `drag` or `replace`.
pub enum SwitchKind {
    Switch,
    Drag,
    /// Illusion ending (no HP field)
    Replace,
}

/// `-damage`, `-heal`, `-sethp`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct HpLine {
    pub who: Ident,
    pub hp: HpStatus,
    pub tags: Tags,
}

/// `-boost`, `-unboost`, `-setboost`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct BoostLine {
    pub who: Ident,
    pub stat: String,
    pub n: i32,
    pub tags: Tags,
}

/// A Pokémon, an effect and more arguments: `-start`, `-end`, `-activate`, `-ability`, `-fail`, `-immune`,
/// `-block`, `cant` and the like.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EffectLine {
    pub who: Ident,
    pub effect: String,
    pub args: Vec<String>,
    pub tags: Tags,
}

/// A Pokémon and its tags.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct WhoLine {
    pub who: Ident,
    pub tags: Tags,
}

/// A field-wide effect: `-weather`, `-fieldstart`, `-fieldend`, `-fieldactivate`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FieldLine {
    pub effect: String,
    pub tags: Tags,
}

/// `-sidestart`, `-sideend`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SideLine {
    pub side: SideRef,
    pub effect: String,
    pub tags: Tags,
}

/// One protocol line.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Line {
    /// `|` or an empty line: the step marker
    Blank,
    /// A kind of `IGNORED_KINDS` (or a continuation line); nothing of it is kept.
    Ignored { kind: String },
    TeamSize { side: u8, n: u8 },
    TeamPreview { n: Option<u8> },
    Start,
    ClearPoke,
    /// `|poke|p1|Details|item`: one roster member at team preview
    Poke { side: u8, details: Details, item: String },
    /// An open team sheet, kept as text.
    ShowTeam { side: u8, text: String },
    Turn(u32),
    Upkeep,
    /// The winner as the log names it (a player's name, or `p1` on the tapes).
    Win(String),
    Tie,
    /// The text is kept to print back; the player a forfeit or an inactivity names is the text before the
    /// fixed ending (`Line::message_player`).
    Message { kind: MessageKind, text: String },
    Switch { kind: SwitchKind, who: Ident, details: Details, hp: Option<HpStatus>, tags: Tags },
    DetailsChange { who: Ident, details: Details, tags: Tags },
    FormeChange { who: Ident, species: String, args: Vec<String>, tags: Tags },
    Mega { who: Ident, species: String, stone: String, tags: Tags },
    Swap { who: Ident, pos: u8, tags: Tags },
    Move { user: Ident, mv: String, target: MoveTarget, tags: Tags },
    Cant { who: Ident, reason: String, args: Vec<String>, tags: Tags },
    Faint(WhoLine),
    Damage(HpLine),
    Heal(HpLine),
    SetHp(HpLine),
    Status { who: Ident, status: Status, tags: Tags },
    CureStatus { who: Ident, status: Status, tags: Tags },
    CureTeam(WhoLine),
    Boost(BoostLine),
    Unboost(BoostLine),
    SetBoost(BoostLine),
    SwapBoost { who: Ident, other: Ident, args: Vec<String>, tags: Tags },
    CopyBoost { who: Ident, other: Ident, tags: Tags },
    InvertBoost(WhoLine),
    ClearBoost(WhoLine),
    ClearAllBoost { tags: Tags },
    ClearNegativeBoost(WhoLine),
    EffectStart(EffectLine),
    EffectEnd(EffectLine),
    Activate(EffectLine),
    SingleTurn(EffectLine),
    SingleMove(EffectLine),
    Prepare(EffectLine),
    MustRecharge(WhoLine),
    HitCount { who: Ident, n: u8, tags: Tags },
    Item(EffectLine),
    EndItem(EffectLine),
    Ability(EffectLine),
    EndAbility { who: Ident, args: Vec<String>, tags: Tags },
    Transform { who: Ident, into: Ident, tags: Tags },
    Weather(FieldLine),
    FieldStart(FieldLine),
    FieldEnd(FieldLine),
    FieldActivate(FieldLine),
    SideStart(SideLine),
    SideEnd(SideLine),
    SwapSideConditions { tags: Tags },
    Crit(WhoLine),
    SuperEffective { who: Ident, args: Vec<String>, tags: Tags },
    Resisted { who: Ident, args: Vec<String>, tags: Tags },
    Immune { who: Ident, args: Vec<String>, tags: Tags },
    Miss { who: Ident, target: Option<Ident>, tags: Tags },
    Fail { who: Ident, args: Vec<String>, tags: Tags },
    Block(EffectLine),
    NoTarget { who: Option<Ident>, tags: Tags },
    Ohko { tags: Tags },
    ZPower(WhoLine),
    ZBroken(WhoLine),
}

/// A line split into its kind, positional arguments and tags.
struct Raw<'a> {
    kind: &'a str,
    args: Vec<&'a str>,
    tags: Tags,
}

fn split(text: &str) -> Result<Raw<'_>, String> {
    let mut parts = text.split('|');
    parts.next();
    let kind = parts.next().unwrap_or("");
    let mut args = Vec::new();
    let mut tags = Tags::none();
    for (i, p) in parts.enumerate() {
        if p.starts_with('[') {
            tags.push(Tag::parse(p).ok_or_else(|| format!("bad tag at field {}", i + 1))?);
        } else if !tags.is_empty() {
            return Err(format!("an argument after a tag at field {}", i + 1));
        } else {
            args.push(p);
        }
    }
    Ok(Raw { kind, args, tags })
}

impl<'a> Raw<'a> {
    fn arg(&self, i: usize) -> Result<&'a str, String> {
        self.args.get(i).copied().ok_or_else(|| format!("{}: argument {} missing", self.kind, i + 1))
    }
    fn who(&self, i: usize) -> Result<Ident, String> {
        let a = self.arg(i)?;
        Ident::parse(a).ok_or_else(|| self.bad("ident", i))
    }
    /// An error that names the kind and the argument, never the text.
    fn bad(&self, what: &str, i: usize) -> String {
        format!("{}: bad {} at argument {}", self.kind, what, i + 1)
    }
    fn rest(&self, from: usize) -> Vec<String> {
        self.args.iter().skip(from).map(|s| s.to_string()).collect()
    }
    fn at_most(&self, n: usize) -> Result<(), String> {
        if self.args.len() > n {
            return Err(format!("{}: {} arguments, at most {}", self.kind, self.args.len(), n));
        }
        Ok(())
    }
    /// No argument but empty ones (`|start|`, `|upkeep|` as a controller writes them).
    fn only_empty(&self) -> Result<(), String> {
        match self.args.iter().position(|a| !a.is_empty()) {
            Some(i) => Err(format!("{}: an argument at {}, none allowed", self.kind, i + 1)),
            None => Ok(()),
        }
    }
    fn who_line(&self) -> Result<WhoLine, String> {
        self.at_most(1)?;
        Ok(WhoLine { who: self.who(0)?, tags: self.tags.clone() })
    }
    fn effect_line(&self) -> Result<EffectLine, String> {
        Ok(EffectLine { who: self.who(0)?, effect: self.arg(1)?.to_string(), args: self.rest(2), tags: self.tags.clone() })
    }
    fn hp_line(&self) -> Result<HpLine, String> {
        self.at_most(2)?;
        let h = self.arg(1)?;
        Ok(HpLine { who: self.who(0)?, hp: HpStatus::parse(h).ok_or_else(|| self.bad("HP", 1))?, tags: self.tags.clone() })
    }
    fn boost_line(&self) -> Result<BoostLine, String> {
        self.at_most(3)?;
        let n = self.arg(2)?;
        Ok(BoostLine {
            who: self.who(0)?,
            stat: self.arg(1)?.to_string(),
            n: n.parse().map_err(|_| self.bad("number", 2))?,
            tags: self.tags.clone(),
        })
    }
    fn field_line(&self) -> Result<FieldLine, String> {
        self.at_most(1)?;
        Ok(FieldLine { effect: self.arg(0)?.to_string(), tags: self.tags.clone() })
    }
    fn side_line(&self) -> Result<SideLine, String> {
        self.at_most(2)?;
        let s = self.arg(0)?;
        Ok(SideLine { side: SideRef::parse(s).ok_or_else(|| self.bad("side", 0))?, effect: self.arg(1)?.to_string(), tags: self.tags.clone() })
    }
    fn side_id(&self, i: usize) -> Result<u8, String> {
        let s = self.arg(i)?;
        match side_pos(s) {
            Some((side, None)) => Ok(side),
            _ => Err(self.bad("side", i)),
        }
    }
    fn details(&self, i: usize) -> Result<Details, String> {
        let s = self.arg(i)?;
        Details::parse(s).ok_or_else(|| self.bad("details", i))
    }
    fn number<T: std::str::FromStr>(&self, i: usize) -> Result<T, String> {
        let s = self.arg(i)?;
        s.parse().map_err(|_| self.bad("number", i))
    }
    fn status(&self, i: usize) -> Result<Status, String> {
        let s = self.arg(i)?;
        status_from_word(s).ok_or_else(|| self.bad("status", i))
    }
}

/// Parses one protocol line.
pub fn parse(text: &str) -> Result<Line, String> {
    let text = text.strip_suffix('\r').unwrap_or(text);
    if text.is_empty() || text == "|" {
        return Ok(Line::Blank);
    }
    if !text.starts_with('|') {
        return Ok(Line::Ignored { kind: CONTINUATION.to_string() });
    }
    let kind = text[1..].split('|').next().unwrap_or("");
    if kind == "teamsize" || kind == "teampreview" {
        let r = split(text)?;
        return Ok(if kind == "teamsize" {
            Line::TeamSize { side: r.side_id(0)?, n: r.number(1)? }
        } else {
            Line::TeamPreview { n: if r.args.is_empty() { None } else { Some(r.number(0)?) } }
        });
    }
    if IGNORED_KINDS.contains(&kind) {
        return Ok(Line::Ignored { kind: kind.to_string() });
    }
    let r = split(text)?;
    let t = || r.tags.clone();
    let line = match r.kind {
        "start" => {
            r.only_empty()?;
            Line::Start
        }
        "clearpoke" => {
            r.at_most(0)?;
            Line::ClearPoke
        }
        "poke" => {
            r.at_most(3)?;
            Line::Poke { side: r.side_id(0)?, details: r.details(1)?, item: r.args.get(2).unwrap_or(&"").to_string() }
        }
        "showteam" => Line::ShowTeam { side: r.side_id(0)?, text: r.rest(1).join("|") },
        "turn" => {
            r.at_most(1)?;
            Line::Turn(r.number(0)?)
        }
        "upkeep" => {
            r.only_empty()?;
            Line::Upkeep
        }
        "win" => Line::Win(r.rest(0).join("|")),
        "tie" => Line::Tie,
        "-message" => {
            let text = r.rest(0).join("|");
            Line::Message { kind: MessageKind::of(&text), text }
        }
        "switch" | "drag" | "replace" => {
            let kind = match r.kind {
                "switch" => SwitchKind::Switch,
                "drag" => SwitchKind::Drag,
                _ => SwitchKind::Replace,
            };
            r.at_most(3)?;
            let hp = match r.args.get(2) {
                Some(h) => Some(HpStatus::parse(h).ok_or_else(|| r.bad("HP", 2))?),
                None => None,
            };
            Line::Switch { kind, who: r.who(0)?, details: r.details(1)?, hp, tags: t() }
        }
        "detailschange" => {
            r.at_most(2)?;
            Line::DetailsChange { who: r.who(0)?, details: r.details(1)?, tags: t() }
        }
        "-formechange" => Line::FormeChange { who: r.who(0)?, species: r.arg(1)?.to_string(), args: r.rest(2), tags: t() },
        "-mega" => {
            r.at_most(3)?;
            Line::Mega { who: r.who(0)?, species: r.arg(1)?.to_string(), stone: r.arg(2)?.to_string(), tags: t() }
        }
        "swap" => {
            r.at_most(2)?;
            Line::Swap { who: r.who(0)?, pos: r.number(1)?, tags: t() }
        }
        "move" => {
            r.at_most(3)?;
            let target = match r.args.get(2).copied().unwrap_or("") {
                "" => MoveTarget::None,
                "null" => MoveTarget::Null,
                s => MoveTarget::Who(Ident::parse(s).ok_or_else(|| r.bad("target", 2))?),
            };
            Line::Move { user: r.who(0)?, mv: r.arg(1)?.to_string(), target, tags: t() }
        }
        "cant" => Line::Cant { who: r.who(0)?, reason: r.arg(1)?.to_string(), args: r.rest(2), tags: t() },
        "faint" => Line::Faint(r.who_line()?),
        "-damage" => Line::Damage(r.hp_line()?),
        "-heal" => Line::Heal(r.hp_line()?),
        "-sethp" => Line::SetHp(r.hp_line()?),
        "-status" => {
            r.at_most(2)?;
            Line::Status { who: r.who(0)?, status: r.status(1)?, tags: t() }
        }
        "-curestatus" => {
            r.at_most(2)?;
            Line::CureStatus { who: r.who(0)?, status: r.status(1)?, tags: t() }
        }
        "-cureteam" => Line::CureTeam(r.who_line()?),
        "-boost" => Line::Boost(r.boost_line()?),
        "-unboost" => Line::Unboost(r.boost_line()?),
        "-setboost" => Line::SetBoost(r.boost_line()?),
        "-swapboost" => Line::SwapBoost { who: r.who(0)?, other: r.who(1)?, args: r.rest(2), tags: t() },
        "-copyboost" => {
            r.at_most(2)?;
            Line::CopyBoost { who: r.who(0)?, other: r.who(1)?, tags: t() }
        }
        "-invertboost" => Line::InvertBoost(r.who_line()?),
        "-clearboost" => Line::ClearBoost(r.who_line()?),
        "-clearallboost" => {
            r.at_most(0)?;
            Line::ClearAllBoost { tags: t() }
        }
        "-clearnegativeboost" => Line::ClearNegativeBoost(r.who_line()?),
        "-start" => Line::EffectStart(r.effect_line()?),
        "-end" => Line::EffectEnd(r.effect_line()?),
        "-activate" => Line::Activate(r.effect_line()?),
        "-singleturn" => Line::SingleTurn(r.effect_line()?),
        "-singlemove" => Line::SingleMove(r.effect_line()?),
        "-prepare" => Line::Prepare(r.effect_line()?),
        "-mustrecharge" => Line::MustRecharge(r.who_line()?),
        "-hitcount" => {
            r.at_most(2)?;
            Line::HitCount { who: r.who(0)?, n: r.number(1)?, tags: t() }
        }
        "-item" => Line::Item(r.effect_line()?),
        "-enditem" => Line::EndItem(r.effect_line()?),
        "-ability" => Line::Ability(r.effect_line()?),
        "-endability" => Line::EndAbility { who: r.who(0)?, args: r.rest(1), tags: t() },
        "-transform" => {
            r.at_most(2)?;
            Line::Transform { who: r.who(0)?, into: r.who(1)?, tags: t() }
        }
        "-weather" => Line::Weather(r.field_line()?),
        "-fieldstart" => Line::FieldStart(r.field_line()?),
        "-fieldend" => Line::FieldEnd(r.field_line()?),
        "-fieldactivate" => Line::FieldActivate(r.field_line()?),
        "-sidestart" => Line::SideStart(r.side_line()?),
        "-sideend" => Line::SideEnd(r.side_line()?),
        "-swapsideconditions" => {
            r.at_most(0)?;
            Line::SwapSideConditions { tags: t() }
        }
        "-crit" => Line::Crit(r.who_line()?),
        "-supereffective" => Line::SuperEffective { who: r.who(0)?, args: r.rest(1), tags: t() },
        "-resisted" => Line::Resisted { who: r.who(0)?, args: r.rest(1), tags: t() },
        "-immune" => Line::Immune { who: r.who(0)?, args: r.rest(1), tags: t() },
        "-miss" => {
            r.at_most(2)?;
            let target = match r.args.get(1) {
                Some(s) => Some(Ident::parse(s).ok_or_else(|| r.bad("target", 1))?),
                None => None,
            };
            Line::Miss { who: r.who(0)?, target, tags: t() }
        }
        "-fail" => Line::Fail { who: r.who(0)?, args: r.rest(1), tags: t() },
        "-block" => Line::Block(r.effect_line()?),
        "-notarget" => {
            r.at_most(1)?;
            let who = match r.args.first() {
                Some(s) if !s.is_empty() => Some(Ident::parse(s).ok_or_else(|| r.bad("ident", 0))?),
                _ => None,
            };
            Line::NoTarget { who, tags: t() }
        }
        "-ohko" => {
            r.at_most(0)?;
            Line::Ohko { tags: t() }
        }
        "-zpower" => Line::ZPower(r.who_line()?),
        "-zbroken" => Line::ZBroken(r.who_line()?),
        _ => return Err("unknown kind".to_string()),
    };
    Ok(line)
}

impl Line {
    /// The protocol kind (`move`, `-damage`, `` for the blank marker).
    pub fn kind(&self) -> &str {
        match self {
            Line::Blank => "",
            Line::Ignored { kind } => kind,
            Line::TeamSize { .. } => "teamsize",
            Line::TeamPreview { .. } => "teampreview",
            Line::Start => "start",
            Line::ClearPoke => "clearpoke",
            Line::Poke { .. } => "poke",
            Line::ShowTeam { .. } => "showteam",
            Line::Turn(_) => "turn",
            Line::Upkeep => "upkeep",
            Line::Win(_) => "win",
            Line::Tie => "tie",
            Line::Message { .. } => "-message",
            Line::Switch { kind: SwitchKind::Switch, .. } => "switch",
            Line::Switch { kind: SwitchKind::Drag, .. } => "drag",
            Line::Switch { kind: SwitchKind::Replace, .. } => "replace",
            Line::DetailsChange { .. } => "detailschange",
            Line::FormeChange { .. } => "-formechange",
            Line::Mega { .. } => "-mega",
            Line::Swap { .. } => "swap",
            Line::Move { .. } => "move",
            Line::Cant { .. } => "cant",
            Line::Faint(_) => "faint",
            Line::Damage(_) => "-damage",
            Line::Heal(_) => "-heal",
            Line::SetHp(_) => "-sethp",
            Line::Status { .. } => "-status",
            Line::CureStatus { .. } => "-curestatus",
            Line::CureTeam(_) => "-cureteam",
            Line::Boost(_) => "-boost",
            Line::Unboost(_) => "-unboost",
            Line::SetBoost(_) => "-setboost",
            Line::SwapBoost { .. } => "-swapboost",
            Line::CopyBoost { .. } => "-copyboost",
            Line::InvertBoost(_) => "-invertboost",
            Line::ClearBoost(_) => "-clearboost",
            Line::ClearAllBoost { .. } => "-clearallboost",
            Line::ClearNegativeBoost(_) => "-clearnegativeboost",
            Line::EffectStart(_) => "-start",
            Line::EffectEnd(_) => "-end",
            Line::Activate(_) => "-activate",
            Line::SingleTurn(_) => "-singleturn",
            Line::SingleMove(_) => "-singlemove",
            Line::Prepare(_) => "-prepare",
            Line::MustRecharge(_) => "-mustrecharge",
            Line::HitCount { .. } => "-hitcount",
            Line::Item(_) => "-item",
            Line::EndItem(_) => "-enditem",
            Line::Ability(_) => "-ability",
            Line::EndAbility { .. } => "-endability",
            Line::Transform { .. } => "-transform",
            Line::Weather(_) => "-weather",
            Line::FieldStart(_) => "-fieldstart",
            Line::FieldEnd(_) => "-fieldend",
            Line::FieldActivate(_) => "-fieldactivate",
            Line::SideStart(_) => "-sidestart",
            Line::SideEnd(_) => "-sideend",
            Line::SwapSideConditions { .. } => "-swapsideconditions",
            Line::Crit(_) => "-crit",
            Line::SuperEffective { .. } => "-supereffective",
            Line::Resisted { .. } => "-resisted",
            Line::Immune { .. } => "-immune",
            Line::Miss { .. } => "-miss",
            Line::Fail { .. } => "-fail",
            Line::Block(_) => "-block",
            Line::NoTarget { .. } => "-notarget",
            Line::Ohko { .. } => "-ohko",
            Line::ZPower(_) => "-zpower",
            Line::ZBroken(_) => "-zbroken",
        }
    }

    /// The player a forfeit or an inactivity `-message` names.
    pub fn message_player(&self) -> Option<&str> {
        match self {
            Line::Message { kind: MessageKind::Forfeit, text } => text.strip_suffix(MessageKind::FORFEIT),
            Line::Message { kind: MessageKind::Inactive, text } => text.strip_suffix(MessageKind::INACTIVE),
            _ => None,
        }
    }

    /// A kind the comparisons leave out: `IGNORED_KINDS` and continuation lines.
    pub fn is_ignored(&self) -> bool {
        matches!(self, Line::Ignored { .. } | Line::TeamSize { .. } | Line::TeamPreview { .. })
    }

    /// The line's tags (none for kinds without tags).
    pub fn tags(&self) -> Option<&Tags> {
        Some(match self {
            Line::Switch { tags, .. }
            | Line::DetailsChange { tags, .. }
            | Line::FormeChange { tags, .. }
            | Line::Mega { tags, .. }
            | Line::Swap { tags, .. }
            | Line::Move { tags, .. }
            | Line::Cant { tags, .. }
            | Line::Status { tags, .. }
            | Line::CureStatus { tags, .. }
            | Line::SwapBoost { tags, .. }
            | Line::CopyBoost { tags, .. }
            | Line::ClearAllBoost { tags }
            | Line::HitCount { tags, .. }
            | Line::EndAbility { tags, .. }
            | Line::Transform { tags, .. }
            | Line::SwapSideConditions { tags }
            | Line::SuperEffective { tags, .. }
            | Line::Resisted { tags, .. }
            | Line::Immune { tags, .. }
            | Line::Miss { tags, .. }
            | Line::Fail { tags, .. }
            | Line::NoTarget { tags, .. }
            | Line::Ohko { tags } => tags,
            Line::Faint(w) | Line::CureTeam(w) | Line::InvertBoost(w) | Line::ClearBoost(w) | Line::ClearNegativeBoost(w) | Line::MustRecharge(w) | Line::Crit(w) | Line::ZPower(w) | Line::ZBroken(w) => &w.tags,
            Line::Damage(h) | Line::Heal(h) | Line::SetHp(h) => &h.tags,
            Line::Boost(b) | Line::Unboost(b) | Line::SetBoost(b) => &b.tags,
            Line::EffectStart(e) | Line::EffectEnd(e) | Line::Activate(e) | Line::SingleTurn(e) | Line::SingleMove(e) | Line::Prepare(e) | Line::Item(e) | Line::EndItem(e) | Line::Ability(e) | Line::Block(e) => &e.tags,
            Line::Weather(f) | Line::FieldStart(f) | Line::FieldEnd(f) | Line::FieldActivate(f) => &f.tags,
            Line::SideStart(s) | Line::SideEnd(s) => &s.tags,
            _ => return None,
        })
    }

    /// The line's tags, to change.
    pub fn tags_mut(&mut self) -> Option<&mut Tags> {
        Some(match self {
            Line::Switch { tags, .. }
            | Line::DetailsChange { tags, .. }
            | Line::FormeChange { tags, .. }
            | Line::Mega { tags, .. }
            | Line::Swap { tags, .. }
            | Line::Move { tags, .. }
            | Line::Cant { tags, .. }
            | Line::Status { tags, .. }
            | Line::CureStatus { tags, .. }
            | Line::SwapBoost { tags, .. }
            | Line::CopyBoost { tags, .. }
            | Line::ClearAllBoost { tags }
            | Line::HitCount { tags, .. }
            | Line::EndAbility { tags, .. }
            | Line::Transform { tags, .. }
            | Line::SwapSideConditions { tags }
            | Line::SuperEffective { tags, .. }
            | Line::Resisted { tags, .. }
            | Line::Immune { tags, .. }
            | Line::Miss { tags, .. }
            | Line::Fail { tags, .. }
            | Line::NoTarget { tags, .. }
            | Line::Ohko { tags } => tags,
            Line::Faint(w) | Line::CureTeam(w) | Line::InvertBoost(w) | Line::ClearBoost(w) | Line::ClearNegativeBoost(w) | Line::MustRecharge(w) | Line::Crit(w) | Line::ZPower(w) | Line::ZBroken(w) => &mut w.tags,
            Line::Damage(h) | Line::Heal(h) | Line::SetHp(h) => &mut h.tags,
            Line::Boost(b) | Line::Unboost(b) | Line::SetBoost(b) => &mut b.tags,
            Line::EffectStart(e) | Line::EffectEnd(e) | Line::Activate(e) | Line::SingleTurn(e) | Line::SingleMove(e) | Line::Prepare(e) | Line::Item(e) | Line::EndItem(e) | Line::Ability(e) | Line::Block(e) => &mut e.tags,
            Line::Weather(f) | Line::FieldStart(f) | Line::FieldEnd(f) | Line::FieldActivate(f) => &mut f.tags,
            Line::SideStart(s) | Line::SideEnd(s) => &mut s.tags,
            _ => return None,
        })
    }

    /// The line with positions a and b exchanged for the sides `swap` names: every ident, every target, every
    /// argument written as an ident, the `[of]` tag and the `[spread]` list. Names and every other field are
    /// kept.
    pub fn mirrored(&self, swap: [bool; 2]) -> Line {
        let mut l = self.clone();
        if !(swap[0] || swap[1]) {
            return l;
        }
        let id = |i: &mut Ident| mirror_ident(i, swap);
        let args = |a: &mut Vec<String>| {
            for x in a.iter_mut() {
                if let Some(m) = mirror_ident_text(x, swap) {
                    *x = m;
                }
            }
        };
        match &mut l {
            Line::Switch { who, .. }
            | Line::DetailsChange { who, .. }
            | Line::Mega { who, .. }
            | Line::Status { who, .. }
            | Line::CureStatus { who, .. }
            | Line::HitCount { who, .. } => id(who),
            Line::Swap { who, pos, .. } => {
                if (who.side as usize) < 2 && swap[who.side as usize] && *pos < 2 {
                    *pos = 1 - *pos;
                }
                id(who)
            }
            Line::Move { user, target, .. } => {
                id(user);
                if let MoveTarget::Who(t) = target {
                    id(t);
                }
            }
            Line::FormeChange { who, args: a, .. }
            | Line::Cant { who, args: a, .. }
            | Line::EndAbility { who, args: a, .. }
            | Line::SuperEffective { who, args: a, .. }
            | Line::Resisted { who, args: a, .. }
            | Line::Immune { who, args: a, .. }
            | Line::Fail { who, args: a, .. } => {
                id(who);
                args(a);
            }
            Line::SwapBoost { who, other, args: a, .. } => {
                id(who);
                id(other);
                args(a);
            }
            Line::CopyBoost { who, other, .. } | Line::Transform { who, into: other, .. } => {
                id(who);
                id(other);
            }
            Line::Miss { who, target, .. } => {
                id(who);
                if let Some(t) = target {
                    id(t);
                }
            }
            Line::NoTarget { who, .. } => {
                if let Some(w) = who {
                    id(w);
                }
            }
            Line::Faint(w) | Line::CureTeam(w) | Line::InvertBoost(w) | Line::ClearBoost(w) | Line::ClearNegativeBoost(w) | Line::MustRecharge(w) | Line::Crit(w) | Line::ZPower(w) | Line::ZBroken(w) => id(&mut w.who),
            Line::Damage(h) | Line::Heal(h) | Line::SetHp(h) => id(&mut h.who),
            Line::Boost(b) | Line::Unboost(b) | Line::SetBoost(b) => id(&mut b.who),
            Line::EffectStart(e) | Line::EffectEnd(e) | Line::Activate(e) | Line::SingleTurn(e) | Line::SingleMove(e) | Line::Prepare(e) | Line::Item(e) | Line::EndItem(e) | Line::Ability(e) | Line::Block(e) => {
                id(&mut e.who);
                if let Some(m) = mirror_ident_text(&e.effect, swap) {
                    e.effect = m;
                }
                args(&mut e.args);
            }
            _ => {}
        }
        if let Some(tags) = l.tags_mut() {
            for t in tags.0.iter_mut() {
                match t.kind {
                    TagKind::Spread => t.value = mirror_spread(&t.value, swap),
                    _ => {
                        let lead = t.value.len() - t.value.trim_start().len();
                        if let Some(m) = mirror_ident_text(&t.value[lead..], swap) {
                            t.value = format!("{}{}", &t.value[..lead], m);
                        }
                    }
                }
            }
        }
        l
    }
}

fn mirror_ident(i: &mut Ident, swap: [bool; 2]) {
    if (i.side as usize) < 2 && swap[i.side as usize] {
        if let Some(p) = i.pos.filter(|&p| p < 2) {
            i.pos = Some(1 - p);
        }
    }
}

/// A text that is an ident (`p1a: Name`), mirrored; None for any other text.
fn mirror_ident_text(s: &str, swap: [bool; 2]) -> Option<String> {
    let mut i = Ident::parse(s)?;
    i.pos?;
    mirror_ident(&mut i, swap);
    Some(i.to_string())
}

/// A `[spread]` list (`p2a,p2b`) with the positions of the sides `swap` names exchanged; any other entry kept.
fn mirror_spread(v: &str, swap: [bool; 2]) -> String {
    v.split(',')
        .map(|x| {
            let lead = x.len() - x.trim_start().len();
            match Slot::parse(x.trim()) {
                Some(mut s) if (s.side as usize) < 2 && swap[s.side as usize] && s.pos < 2 => {
                    s.pos = 1 - s.pos;
                    format!("{}{}{}", &x[..lead], s, &x[lead + x.trim().len()..])
                }
                _ => x.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// Writes `|kind|args...|tags...`.
fn put(f: &mut fmt::Formatter, kind: &str, args: &[&dyn fmt::Display], tags: &Tags) -> fmt::Result {
    write!(f, "|{}", kind)?;
    for a in args {
        write!(f, "|{}", a)?;
    }
    for t in &tags.0 {
        write!(f, "|{}", t)?;
    }
    Ok(())
}

fn put_rest(f: &mut fmt::Formatter, kind: &str, args: &[&dyn fmt::Display], rest: &[String], tags: &Tags) -> fmt::Result {
    let mut all: Vec<&dyn fmt::Display> = args.to_vec();
    for r in rest {
        all.push(r);
    }
    put(f, kind, &all, tags)
}

impl fmt::Display for MoveTarget {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            MoveTarget::None => Ok(()),
            MoveTarget::Who(w) => write!(f, "{}", w),
            MoveTarget::Null => write!(f, "null"),
        }
    }
}

struct SideId(u8);

impl fmt::Display for SideId {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "p{}", self.0 + 1)
    }
}

impl fmt::Display for Line {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let none = Tags::none();
        let k = self.kind();
        match self {
            Line::Blank => write!(f, "|"),
            Line::Ignored { kind } => write!(f, "|{}", kind),
            Line::TeamSize { side, n } => put(f, k, &[&SideId(*side), n], &none),
            Line::TeamPreview { n: Some(n) } => put(f, k, &[n], &none),
            Line::TeamPreview { n: None } | Line::Start | Line::ClearPoke | Line::Upkeep | Line::Tie => put(f, k, &[], &none),
            Line::Poke { side, details, item } => put(f, k, &[&SideId(*side), details, item], &none),
            Line::ShowTeam { side, text } => put(f, k, &[&SideId(*side), text], &none),
            Line::Turn(n) => put(f, k, &[n], &none),
            Line::Win(s) | Line::Message { text: s, .. } => put(f, k, &[s], &none),
            Line::Switch { who, details, hp, tags, .. } => match hp {
                Some(h) => put(f, k, &[who, details, h], tags),
                None => put(f, k, &[who, details], tags),
            },
            Line::DetailsChange { who, details, tags } => put(f, k, &[who, details], tags),
            Line::FormeChange { who, species, args, tags } => put_rest(f, k, &[who, species], args, tags),
            Line::Mega { who, species, stone, tags } => put(f, k, &[who, species, stone], tags),
            Line::Swap { who, pos, tags } => put(f, k, &[who, pos], tags),
            Line::Move { user, mv, target, tags } => put(f, k, &[user, mv, target], tags),
            Line::Cant { who, reason, args, tags } => put_rest(f, k, &[who, reason], args, tags),
            Line::Faint(w) | Line::CureTeam(w) | Line::InvertBoost(w) | Line::ClearBoost(w) | Line::ClearNegativeBoost(w) | Line::MustRecharge(w) | Line::Crit(w) | Line::ZPower(w) | Line::ZBroken(w) => put(f, k, &[&w.who], &w.tags),
            Line::Damage(h) | Line::Heal(h) | Line::SetHp(h) => put(f, k, &[&h.who, &h.hp], &h.tags),
            Line::Status { who, status, tags } | Line::CureStatus { who, status, tags } => put(f, k, &[who, &status.id()], tags),
            Line::Boost(b) | Line::Unboost(b) | Line::SetBoost(b) => put(f, k, &[&b.who, &b.stat, &b.n], &b.tags),
            Line::SwapBoost { who, other, args, tags } => put_rest(f, k, &[who, other], args, tags),
            Line::CopyBoost { who, other, tags } => put(f, k, &[who, other], tags),
            Line::ClearAllBoost { tags } | Line::SwapSideConditions { tags } | Line::Ohko { tags } => put(f, k, &[], tags),
            Line::EffectStart(e) | Line::EffectEnd(e) | Line::Activate(e) | Line::SingleTurn(e) | Line::SingleMove(e) | Line::Prepare(e) | Line::Item(e) | Line::EndItem(e) | Line::Ability(e) | Line::Block(e) => {
                put_rest(f, k, &[&e.who, &e.effect], &e.args, &e.tags)
            }
            Line::HitCount { who, n, tags } => put(f, k, &[who, n], tags),
            Line::EndAbility { who, args, tags } => put_rest(f, k, &[who], args, tags),
            Line::Transform { who, into, tags } => put(f, k, &[who, into], tags),
            Line::Weather(x) | Line::FieldStart(x) | Line::FieldEnd(x) | Line::FieldActivate(x) => put(f, k, &[&x.effect], &x.tags),
            Line::SideStart(s) | Line::SideEnd(s) => put(f, k, &[&s.side, &s.effect], &s.tags),
            Line::SuperEffective { who, args, tags } | Line::Resisted { who, args, tags } | Line::Immune { who, args, tags } | Line::Fail { who, args, tags } => put_rest(f, k, &[who], args, tags),
            Line::Miss { who, target, tags } => match target {
                Some(t) => put(f, k, &[who, t], tags),
                None => put(f, k, &[who], tags),
            },
            Line::NoTarget { who, tags } => match who {
                Some(w) => put(f, k, &[w], tags),
                None => put(f, k, &[], tags),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One made-up line per kind with a variant: it parses to that kind and prints back as written.
    const KINDS: [(&str, &str); 71] = [
        ("", "|"),
        ("teamsize", "|teamsize|p1|4"),
        ("teampreview", "|teampreview|4"),
        ("start", "|start"),
        ("clearpoke", "|clearpoke"),
        ("poke", "|poke|p2|Kingambit, L50, F|"),
        ("showteam", "|showteam|p1|Garchomp||Life Orb|RoughSkin|Earthquake|||||||"),
        ("turn", "|turn|12"),
        ("upkeep", "|upkeep"),
        ("win", "|win|p2"),
        ("tie", "|tie"),
        ("-message", "|-message|Somebody forfeited."),
        ("switch", "|switch|p1a: Garchomp|Garchomp, L50, M|183/183"),
        ("drag", "|drag|p2b: Dondozo|Dondozo, L50, F|100/100"),
        ("replace", "|replace|p1b: Zoroark|Zoroark, L50, M"),
        ("detailschange", "|detailschange|p1a: Gardevoir|Gardevoir-Mega, L50, F"),
        ("-formechange", "|-formechange|p2a: Aegislash|Aegislash-Blade||[from] ability: Stance Change"),
        ("-mega", "|-mega|p1a: Gardevoir|Gardevoir|Gardevoirite"),
        ("swap", "|swap|p2a: Farigiraf|1|[from] move: Ally Switch"),
        ("move", "|move|p1a: Garchomp|Earthquake|p2a: Kingambit|[spread] p1b,p2a,p2b"),
        ("cant", "|cant|p2b: Kingambit|flinch"),
        ("faint", "|faint|p2a: Gholdengo"),
        ("-damage", "|-damage|p1b: Incineroar|86/170|[from] Recoil"),
        ("-heal", "|-heal|p2b: Kingambit|100/100|[from] item: Leftovers"),
        ("-sethp", "|-sethp|p1a: Garchomp|50/100g|[from] move: Pain Split|[silent]"),
        ("-status", "|-status|p2a: Gholdengo|brn"),
        ("-curestatus", "|-curestatus|p1a: Starmie|brn|[from] ability: Natural Cure|[silent]"),
        ("-cureteam", "|-cureteam|p1a: Sinistcha|[from] move: Aromatherapy"),
        ("-boost", "|-boost|p2b: Kingambit|atk|2"),
        ("-unboost", "|-unboost|p2a: Gholdengo|spa|2"),
        ("-setboost", "|-setboost|p1a: Azumarill|atk|6|[from] move: Belly Drum"),
        ("-swapboost", "|-swapboost|p1a: Espeon|p2a: Dondozo|def, spd|[from] move: Guard Swap"),
        ("-invertboost", "|-invertboost|p2a: Dondozo|[from] move: Topsy-Turvy"),
        ("-clearboost", "|-clearboost|p2a: Dondozo"),
        ("-clearallboost", "|-clearallboost"),
        ("-clearnegativeboost", "|-clearnegativeboost|p1b: Maushold|[silent]"),
        ("-copyboost", "|-copyboost|p1a: Ditto|p2a: Dondozo|[from] move: Psych Up"),
        ("-start", "|-start|p2b: Gengar|typeadd|Ghost|[silent]"),
        ("-end", "|-end|p1b: Ampharos|Thunder Cage|[partiallytrapped]|[silent]"),
        ("-activate", "|-activate|p2a: Gardevoir|Skill Swap|Parental Bond|Pixilate|[of] p1a: Kangaskhan"),
        ("-singleturn", "|-singleturn|p1a: Garchomp|Protect"),
        ("-singlemove", "|-singlemove|p1b: Gengar|Destiny Bond"),
        ("-prepare", "|-prepare|p1a: Sinistcha|Solar Beam"),
        ("-mustrecharge", "|-mustrecharge|p2a: Regigigas"),
        ("-hitcount", "|-hitcount|p1: Manectric|2"),
        ("-item", "|-item|p1a: Gholdengo|Air Balloon"),
        ("-enditem", "|-enditem|p2b: Politoed|Eject Button"),
        ("-ability", "|-ability|p1b: Incineroar|Intimidate|boost"),
        ("-endability", "|-endability|p2a: Weezing|[from] move: Gastro Acid"),
        ("-transform", "|-transform|p1a: Ditto|p2a: Swampert|[from] ability: Imposter"),
        ("-weather", "|-weather|RainDance|[upkeep]"),
        ("-fieldstart", "|-fieldstart|move: Psychic Terrain|[from] ability: Psychic Surge|[of] p1b: Indeedee"),
        ("-fieldend", "|-fieldend|move: Gravity"),
        ("-fieldactivate", "|-fieldactivate|move: Perish Song"),
        ("-sidestart", "|-sidestart|p2: p2|Safeguard"),
        ("-sideend", "|-sideend|p1: p1|Spikes|[from] move: Defog|[of] p2a: Corviknight"),
        ("-swapsideconditions", "|-swapsideconditions"),
        ("-crit", "|-crit|p1a: Alakazam"),
        ("-supereffective", "|-supereffective|p1b: Incineroar|1"),
        ("-resisted", "|-resisted|p2a: Dragapult|2"),
        ("-immune", "|-immune|p1a: Garchomp|[from] ability: Levitate"),
        ("-miss", "|-miss|p1a: Alakazam|p2a: Dragapult"),
        ("-fail", "|-fail|p1a: Sceptile|move: Shed Tail|[weak]"),
        ("-block", "|-block|p2b: Tsareena|ability: Flower Veil|[of] p2a: Florges"),
        ("-notarget", "|-notarget|p1a: Clefable"),
        ("-ohko", "|-ohko"),
        ("-zpower", "|-zpower|p1a: Pikachu"),
        ("-zbroken", "|-zbroken|p2a: Dondozo"),
        ("move", "|move|p1a: Clefable|Stored Power|p1: Garchomp|[notarget]"),
        ("move", "|move|p2b: Golisopod|Sucker Punch||[still]"),
        ("move", "|move|p1a: Clefable|Stealth Rock|null|[from] ability: Magic Bounce|[notarget]"),
    ];

    #[test]
    fn every_kind_parses_and_prints_back() {
        for (kind, text) in KINDS {
            let l = parse(text).unwrap_or_else(|e| panic!("{}: {}", text, e));
            assert_eq!(l.kind(), kind, "{}", text);
            if kind != "teamsize" && kind != "teampreview" {
                assert_eq!(l.to_string(), text);
            }
        }
    }

    #[test]
    fn ignored_kinds_and_continuations() {
        // teamsize and teampreview are read for their numbers
        for k in IGNORED_KINDS.iter().filter(|k| **k != "teamsize" && **k != "teampreview") {
            let l = parse(&format!("|{}|something|else", k)).unwrap();
            assert!(l.is_ignored(), "{}", k);
        }
        assert_eq!(parse("|j|☆somebody").unwrap(), Line::Ignored { kind: "j".into() });
        // a chat line with a timestamp, its text holding a bar
        assert_eq!(parse("|c:|1000000000|☆somebody|hello | there").unwrap(), Line::Ignored { kind: "c:".into() });
        assert_eq!(parse("a line that continues a message").unwrap(), Line::Ignored { kind: CONTINUATION.into() });
        assert_eq!(parse("").unwrap(), Line::Blank);
        assert_eq!(parse("|\r").unwrap(), Line::Blank);
        assert_eq!(parse("|teamsize|p2|4").unwrap(), Line::TeamSize { side: 1, n: 4 });
        assert_eq!(parse("|teampreview").unwrap(), Line::TeamPreview { n: None });
        assert!(parse("|nosuchkind|x").is_err());
    }

    #[test]
    fn messages_and_players() {
        let cases = [
            ("|-message|Player One forfeited.", MessageKind::Forfeit, Some("Player One")),
            ("|-message|Player Two lost due to inactivity.", MessageKind::Inactive, Some("Player Two")),
            ("|-message|Something else happened.", MessageKind::Other, None),
        ];
        for (text, kind, player) in cases {
            let l = parse(text).unwrap();
            assert!(matches!(&l, Line::Message { kind: k, .. } if *k == kind), "{}", text);
            assert_eq!(l.message_player(), player);
            assert_eq!(l.to_string(), text);
        }
        assert_eq!(player_line("|player|p2|Player Two|1|1500"), Some((1, "Player Two")));
        assert_eq!(player_line("|player|p1|"), Some((0, "")));
        assert_eq!(player_line("|player|p1a|Player One"), None);
        assert_eq!(player_line("|win|Player One"), None);
        assert!(parse("|player|p1|Player One|1").unwrap().is_ignored());
    }

    #[test]
    fn hp_forms() {
        let v = |hp, max, color| Hp::Value { hp, max, color };
        let cases = [
            ("183/183", v(183, 183, None), Status::None),
            ("56/100", v(56, 100, None), Status::None),
            ("20/100y", v(20, 100, Some('y')), Status::None),
            ("20/100r par", v(20, 100, Some('r')), Status::Par),
            ("50/100g", v(50, 100, Some('g')), Status::None),
            ("79/187 brn", v(79, 187, None), Status::Brn),
            ("119/144 psn", v(119, 144, None), Status::Psn),
            ("1/100 tox", v(1, 100, None), Status::Tox),
            ("0 fnt", Hp::Fainted, Status::None),
        ];
        for (s, hp, status) in cases {
            let h = HpStatus::parse(s).unwrap_or_else(|| panic!("{}", s));
            assert_eq!(h, HpStatus { hp, status }, "{}", s);
            assert_eq!(h.to_string(), s);
        }
        for bad in ["183", "x/183", "18/", "18/1o0", "18/100 xyz", "018/100"] {
            assert!(HpStatus::parse(bad).is_none(), "{}", bad);
        }
    }

    #[test]
    fn idents_and_sides() {
        assert_eq!(Ident::parse("p2b: Mr. Mime"), Some(Ident::new(1, Some(1), "Mr. Mime")));
        assert_eq!(Ident::parse("p1: Manectric"), Some(Ident::new(0, None, "Manectric")));
        assert_eq!(Ident::parse("p3a: X").map(|i| i.side), Some(2));
        assert!(Ident::parse("q1a: X").is_none());
        assert!(Ident::parse("p1a X").is_none());
        // a side named after its player: the name is dropped and the side prints as its own id
        let l = parse("|-sidestart|p1: Some Player|move: Tailwind").unwrap();
        assert_eq!(l, Line::SideStart(SideLine { side: SideRef(0), effect: "move: Tailwind".into(), tags: Tags::none() }));
        assert_eq!(l.to_string(), "|-sidestart|p1: p1|move: Tailwind");
        assert!(!format!("{:?}", l).contains("Some Player"));
    }

    #[test]
    fn tags_are_kept_as_written() {
        let l = parse("|move|p2a: Dondozo|Thrash|p2b: Dondozo|[from]lockedmove|[miss]|[zeffect]|[anim] Shell Side Arm Physical").unwrap();
        let t = l.tags().unwrap();
        assert_eq!(t.get(&TagKind::From), Some("lockedmove"));
        assert!(t.has(&TagKind::Miss));
        assert!(t.has(&TagKind::Other("zeffect".into())));
        assert_eq!(t.get(&TagKind::Anim), Some("Shell Side Arm Physical"));
        assert_eq!(l.to_string(), "|move|p2a: Dondozo|Thrash|p2b: Dondozo|[from]lockedmove|[miss]|[zeffect]|[anim] Shell Side Arm Physical");
        let l = parse("|-damage|p2b: Kingambit|154/175|[from] ability: Rough Skin|[of] p1a: Garchomp").unwrap();
        assert_eq!(l.tags().unwrap().from(), Some("ability: Rough Skin"));
        assert_eq!(l.tags().unwrap().of(), Some(Ident::new(0, Some(0), "Garchomp")));
        let l = parse("|move|p1a: Garchomp|Earthquake|p2a: Kingambit|[spread] p1b,p2a,p2b").unwrap();
        let spread = l.tags().unwrap().spread().unwrap();
        assert_eq!(spread, vec![Slot { side: 0, pos: 1 }, Slot { side: 1, pos: 0 }, Slot { side: 1, pos: 1 }]);
        // an argument after a tag is an error
        assert!(parse("|-damage|p1a: Garchomp|[silent]|50/100").is_err());
    }

    #[test]
    fn errors_never_quote_the_line() {
        const M: &str = "SECRETMARK";
        let cases = [
            format!("|-damage|p1a: Garchomp|{}", M),
            format!("|-heal|p1a: Garchomp|1/2/3{}", M),
            format!("|switch|p1a: Garchomp|Garchomp, L50|{}", M),
            format!("|switch|p1a: Garchomp|, {}|100/100", M),
            format!("|move|{}|Protect", M),
            format!("|move|p1a: Garchomp|Protect|{}", M),
            format!("|-miss|p1a: Garchomp|{}", M),
            format!("|-notarget|{}", M),
            format!("|-status|p1a: Mew|{}", M),
            format!("|-boost|p1a: Mew|atk|{}", M),
            format!("|-hitcount|p1a: Mew|{}", M),
            format!("|turn|{}", M),
            format!("|swap|p1a: Mew|{}", M),
            format!("|-sidestart|{}|move: Tailwind", M),
            format!("|poke|{}|Mew, L50|", M),
            format!("|poke|p1|, {}|", M),
            format!("|teamsize|{}|4", M),
            format!("|teamsize|p1|{}", M),
            format!("|teampreview|{}", M),
            format!("|move|p1a: Mew|Protect|[{}", M),
            format!("|move|p1a: Mew|Protect|[still]|{}", M),
            format!("|{}|p1a: Mew", M),
            format!("|turn|3|{}", M),
            format!("|upkeep|{}", M),
        ];
        for c in &cases {
            let e = parse(c).expect_err(c);
            assert!(!e.contains(M), "{} gave {}", c, e);
        }
    }

    #[test]
    fn only_start_and_upkeep_allow_empty_arguments() {
        assert_eq!(parse("|start|").unwrap(), Line::Start);
        assert_eq!(parse("|upkeep|").unwrap(), Line::Upkeep);
        for bad in [
            "|move|p1a: Garchomp|Protect|p1a: Garchomp||",
            "|-damage|p1a: Garchomp|50/100||",
            "|turn|3|",
            "|clearpoke|",
            "|-ohko|",
            "|faint|p1a: Garchomp|",
        ] {
            assert!(parse(bad).is_err(), "{}", bad);
        }
    }

    #[test]
    fn details() {
        let d = Details::parse("Tatsugiri-Curly-Mega, L50, F, shiny, tera:Water, extra").unwrap();
        assert_eq!(d.species, "Tatsugiri-Curly-Mega");
        assert_eq!((d.level, d.gender, d.shiny, d.tera.as_deref()), (Some(50), Some('F'), true, Some("Water")));
        assert_eq!(d.extra, vec!["extra".to_string()]);
        assert_eq!(d.to_string(), "Tatsugiri-Curly-Mega, L50, F, shiny, tera:Water, extra");
        assert_eq!(Details::parse("Regieleki, L50").unwrap().gender, None);
    }
}
