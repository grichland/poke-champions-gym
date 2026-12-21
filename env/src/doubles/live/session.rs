//! The doubles live session's core (`contracts/LIVE-DOUBLES.md`): it reads the controller's
//! messages, keeps the battle's lines and the online reader, answers preview and decision requests,
//! and asks its player through `Step::Ask`. It holds nothing but what its messages gave it, so the
//! same messages give the same replies.
//!
//! A request is opened in the reader, its mask is the reference board's options (`Versioner`) cut
//! to the offer, less what the game refused; a mask of one pair is answered without the player.
//! After a cut the battle's requests get replies with no orders. Errors are replies; nothing here
//! panics out of `handle` or `answer`.

use super::board::{self, cut_by_offer, forced_of, last_slot, offer_options, orders_of, pair_of, Forced, Frame, Reference, Versioner, VersionsInput};
use super::message::{self, parse, Body, Code, Fallback, Gender, Kind as MKind, Known, Message, MsgError, Order, Outcome, Pos, Refused, Request, Set, When};
use super::picker;
use super::spec::{fnv1a, CONTRACT, MODEL_CAP, REFUSED_KIND};
use crate::ruleset::{GameType, Ruleset};
use crate::teams::mix;
use battle::json::Json;
use cg_engine::sim::data::{to_id, SpeciesId};
use cg_engine::sim::doubles::DSideOptions;
use cg_engine::sim::state::Winner;
use ingest::follow::online::OnlineSide;
use ingest::follow::{is_illusion_user, Follower, Kind as DecKind, Refusal, Stop};
use ingest::line::{parse as parse_line, Details, Line};
use players::doubles::layout::{unpair, N_PAIRS, N_TURN, PASS, SWITCH0};
use players::Rng;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;

/// The most refusals of one decision before a last-resort pair.
pub const MAX_REFUSALS: usize = 32;

/// The words a reader stop or a header check cuts a battle with (`status.cut.why`).
pub const CUT_UNPLACED: &str = "unplaced";
/// See `CUT_UNPLACED`.
pub const CUT_UNPARSED: &str = "unparsed";
/// See `CUT_UNPLACED`.
pub const CUT_ILLUSION: &str = "refused:illusion";
/// See `CUT_UNPLACED`.
pub const CUT_ALLY_SWITCH: &str = "refused:ally_switch";
/// See `CUT_UNPLACED`.
pub const CUT_SHOWTEAM: &str = "showteam";
/// See `CUT_UNPLACED`.
pub const CUT_OWN_TEAM: &str = "own_team_incomplete";
/// See `CUT_UNPLACED`.
pub const CUT_PREVIEW: &str = "preview_incomplete";

/// The text the reader gives a panic caught while it reads.
const READER_PANIC: &str = "an internal error of the reader";

/// The settings of a `LiveCore`.
#[derive(Clone, Debug)]
pub struct LiveConfig {
    /// a ruleset name or path; no default
    pub ruleset: String,
    /// the session seed; each battle's seed mixes it with the battle tag (`episode_of`)
    pub seed: u64,
    /// the player's name, for the notes and the status
    pub player: String,
    /// `random`, `tower` or `max_damage` (answered here), or any other name: the caller answers the
    /// picks (`Step::AskPicks`)
    pub picker: String,
    /// the number of opponent versions the caller draws per request
    pub versions: usize,
    /// the most refusals of one decision before a last-resort pair
    pub max_refusals: usize,
    /// one record per battle, `<tag>.jsonl`
    pub log_dir: Option<PathBuf>,
}

impl LiveConfig {
    /// The default settings with this ruleset: seed 0, `random` player and picker, 8 versions.
    pub fn new(ruleset: &str) -> LiveConfig {
        LiveConfig { ruleset: ruleset.into(), seed: 0, player: "random".into(), picker: "random".into(), versions: 8, max_refusals: MAX_REFUSALS, log_dir: None }
    }
}

/// Where a request's mask came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaskSource {
    /// the board's options cut to the offer
    Offer,
    /// the board's options alone (no offer, or the cut left no pair)
    Derived,
}
impl MaskSource {
    /// The source's id in the notes.
    pub fn id(self) -> &'static str {
        match self {
            MaskSource::Offer => "offer",
            MaskSource::Derived => "derived",
        }
    }
}

/// A request the player is asked: its mask (1 = legal, CG's order), what the game refused so far,
/// and what the versions of the opponent are built from.
#[derive(Clone, Debug)]
pub struct Open {
    /// the request's sequence number
    pub seq: i64,
    /// 1 turn, 2 replace
    pub kind: u8,
    /// when in the turn the request comes
    pub when: When,
    /// the turn number
    pub turn: u32,
    /// our seat, 0 or 1
    pub seat: u8,
    /// the battle tag
    pub battle: String,
    /// the pair mask, 1 = legal
    pub mask: Box<[u8; N_PAIRS]>,
    /// where the mask came from
    pub mask_source: MaskSource,
    /// the pairs the game refused so far
    pub refused: Vec<u16>,
    /// the request is a retry of an earlier one
    pub retry: bool,
    /// as played: the first at the game's left lead position
    pub own_four: [u8; 4],
    /// our side is mirrored against CG's order
    pub own_mirror: bool,
    /// the battle's seed (`episode_of`)
    pub seed: u64,
    /// our asked decisions so far in this battle, this one included
    pub decision: u64,
    /// the request's deadline, when the controller gave one
    pub deadline_ms: Option<i64>,
    /// what the versions of the opponent are built from
    pub versions_input: Box<VersionsInput>,
}

/// The player's answer: `pair` (a value of 2025 or more: none given), its ranking, best first, and
/// its notes.
#[derive(Clone, Debug, Default)]
pub struct PlayerAnswer {
    /// the pair chosen
    pub pair: u16,
    /// every pair it ranked, best first
    pub ranking: Vec<u16>,
    /// the player's notes, copied into the reply
    pub notes: Option<Json>,
}

/// What the caller does next.
#[derive(Clone, Debug)]
pub enum Step {
    /// no reply (`null`)
    None,
    /// a reply to send
    Reply(Json),
    /// ask the player, then `answer`
    Ask(Box<Open>),
    /// ask the picker of this name, then `answer_picks`
    AskPicks { battle: String, seed: u64 },
}

/// The memory of one decision: its mask before refusals, the player's ranking, what the game
/// refused.
#[derive(Clone, Debug)]
struct Dec {
    seq: i64,
    kind: MKind,
    when: When,
    turn: u32,
    base: Box<[bool; N_PAIRS]>,
    source: MaskSource,
    frame: Frame,
    forced: Forced,
    ranking: Vec<u16>,
    refused: BTreeSet<u16>,
    removed: [BTreeSet<u16>; 2],
    tried: usize,
    last_reply: Option<Json>,
    /// the lines held when it was opened
    lines_at: usize,
    asked: bool,
    /// the request the player is being asked
    open: Option<Box<Open>>,
    /// what a request of this decision is made from (a refusal may ask again)
    input: Box<VersionsInput>,
    deadline_ms: Option<i64>,
    pair: Option<u16>,
}

struct Battle {
    tag: String,
    seat: u8,
    team: Vec<Set>,
    /// their six as the preview showed them
    opp: Vec<Option<String>>,
    given: Option<[u8; 4]>,
    picks_sent: Option<[u8; 4]>,
    /// our four as played, once known
    four: Option<[u8; 4]>,
    header: Vec<String>,
    lines: Vec<String>,
    fed: usize,
    reader: Option<Follower>,
    unplaced: usize,
    unparsed: usize,
    refused_word: Option<&'static str>,
    cut: Option<(u32, &'static str)>,
    ended: bool,
    result: &'static str,
    messages: usize,
    restarts: u32,
    last_seq: Option<i64>,
    answers: BTreeMap<i64, Json>,
    dec: Option<Dec>,
    /// a refused switch at CG's position, with their Pokémon on the field then
    trapped: [Option<(BTreeSet<u8>, u16)>; 2],
    decisions: u64,
    header_lines: usize,
    structure_missing: usize,
    lock_corrections: usize,
    stale: usize,
    /// HP lines of ours written as a percent, and of theirs out of a maximum other than 100
    own_hp_percent: usize,
    their_hp_scale: usize,
    /// HP lines of ours out of a maximum that is neither the sheet's nor 100
    own_hp_scale: usize,
    anomalies: Vec<(&'static str, usize, String)>,
    corrections: Vec<(usize, String)>,
    /// our choice as the game took it (played or a fallback), checked against the lines of its turn
    recorded: Option<[Order; 2]>,
    since_turn: Option<u32>,
    upkeep_seen: bool,
    blank_seen: bool,
    acted_checked: bool,
    log: Option<std::fs::File>,
}

/// The doubles live session: one battle at a time, driven by `handle` and the caller's answers.
pub struct LiveCore {
    cfg: LiveConfig,
    versioner: Box<dyn Versioner>,
    ruleset: Ruleset,
    b: Option<Battle>,
    /// hook calls for the caller to make: `{"hook", ...}`
    events: Vec<Json>,
}

fn n(v: usize) -> Json {
    Json::from(v as i64)
}

impl LiveCore {
    /// A session with these settings and reference board; refuses a ruleset that is not for
    /// doubles.
    pub fn new(cfg: LiveConfig, versioner: Box<dyn Versioner>) -> Result<LiveCore, String> {
        let ruleset = Ruleset::load(&cfg.ruleset)?;
        ruleset.require(GameType::Doubles)?;
        Ok(LiveCore { cfg, versioner, ruleset, b: None, events: Vec::new() })
    }

    /// The settings.
    pub fn config(&self) -> &LiveConfig {
        &self.cfg
    }

    /// The hook calls since the last call, in order.
    pub fn take_events(&mut self) -> Vec<Json> {
        std::mem::take(&mut self.events)
    }

    /// The lines held, header first.
    pub fn lines(&self) -> Vec<String> {
        self.b.as_ref().map_or_else(Vec::new, |b| b.header.iter().chain(&b.lines).cloned().collect())
    }

    /// The battle tag, once a battle started.
    pub fn tag(&self) -> Option<&str> {
        self.b.as_ref().map(|b| b.tag.as_str())
    }

    /// Whether the battle has ended.
    pub fn ended(&self) -> bool {
        self.b.as_ref().map_or(false, |b| b.ended)
    }

    /// How many times the battle was restarted (`battle_start` again for the same tag).
    pub fn restarts(&self) -> u32 {
        self.b.as_ref().map_or(0, |b| b.restarts)
    }

    /// The anomalies met, as `(source, message index, what)`.
    pub fn anomalies(&self) -> Vec<(String, usize, String)> {
        self.b.as_ref().map_or_else(Vec::new, |b| b.anomalies.iter().map(|(s, a, w)| (s.to_string(), *a, w.clone())).collect())
    }

    /// The corrections made to the record, as `(message index, what)`.
    pub fn corrections(&self) -> Vec<(usize, String)> {
        self.b.as_ref().map_or_else(Vec::new, |b| b.corrections.clone())
    }

    /// The request the player is asked now.
    pub fn open_request(&self) -> Option<&Open> {
        self.b.as_ref().and_then(|b| b.dec.as_ref()).and_then(|d| d.open.as_deref())
    }

    /// The refusal memory of the open decision: refused pairs, removed singles by CG's position,
    /// and the remembered switch traps by CG's position.
    pub fn refusal_memory(&self) -> (Vec<u16>, [Vec<u16>; 2], [Option<u16>; 2]) {
        let Some(b) = &self.b else { return (vec![], [vec![], vec![]], [None, None]) };
        let t = [b.trapped[0].as_ref().map(|x| x.1), b.trapped[1].as_ref().map(|x| x.1)];
        match &b.dec {
            Some(d) => (d.refused.iter().copied().collect(), [d.removed[0].iter().copied().collect(), d.removed[1].iter().copied().collect()], t),
            None => (vec![], [vec![], vec![]], t),
        }
    }

    /// One message. Never panics: an error is a reply.
    pub fn handle(&mut self, msg: &Json) -> Step {
        let r = catch_unwind(AssertUnwindSafe(|| self.handle_inner(msg)));
        let step = match r {
            Ok(s) => s,
            Err(_) => {
                self.anomaly("internal", "panic".into());
                match message::int(msg.get("seq").unwrap_or(&Json::Null)) {
                    Some(seq) if msg.get("type").and_then(|t| t.as_str()) == Some("decision_request") => Step::Reply(self.no_orders(seq, &[("last_resort", true)])),
                    _ => Step::None,
                }
            }
        };
        self.log_out(&step);
        step
    }

    /// One message as JSON text.
    pub fn handle_text(&mut self, text: &str) -> Step {
        match message::read_json(text) {
            Ok(j) => self.handle(&j),
            Err(e) => Step::Reply(MsgError { code: Code::BadJson, message: e }.to_json()),
        }
    }

    fn handle_inner(&mut self, msg: &Json) -> Step {
        let known: &dyn Known = &self.ruleset;
        let m = match parse(msg, known) {
            Ok(m) => m,
            Err(e) => {
                if let Some(b) = self.b.as_mut() {
                    b.messages += 1;
                }
                return Step::Reply(e.to_json());
            }
        };
        if let Body::Status = m.body {
            return Step::Reply(self.status(m.battle.as_deref()));
        }
        let tag = m.battle.clone().unwrap_or_default();
        if let Body::BattleStart { .. } = m.body {
            self.battle_start(&m);
            self.log_in(msg);
            return Step::None;
        }
        match &self.b {
            Some(b) if b.tag == tag => {}
            _ => return Step::Reply(MsgError { code: Code::NoBattle, message: "battle".into() }.to_json()),
        }
        self.log_in(msg);
        let b = self.b.as_mut().unwrap();
        b.messages += 1;
        match m.body {
            Body::PreviewRequest { replay, played, .. } => self.preview(replay, played),
            Body::Lines { lines, fallback, .. } => {
                for f in &fallback {
                    self.fallback(f);
                }
                for l in &lines {
                    self.line(l);
                }
                self.feed_pending();
                Step::None
            }
            Body::DecisionRequest(r) => self.request(r),
            Body::BattleEnd { result } => {
                self.battle_end(result);
                Step::None
            }
            _ => Step::None,
        }
    }

    // ------------------------------------------------------------------ battle start and preview

    fn battle_start(&mut self, m: &Message) {
        let Body::BattleStart { seat, own_team, opp_preview, picks, picks_ignored } = &m.body else { return };
        let tag = m.battle.clone().unwrap_or_default();
        let restarts = match &self.b {
            Some(b) if b.tag == tag => b.restarts + 1,
            _ => 0,
        };
        self.close_log();
        let mut b = Battle {
            tag,
            seat: *seat,
            team: own_team.clone(),
            opp: opp_preview.clone(),
            given: *picks,
            picks_sent: None,
            four: *picks,
            header: Vec::new(),
            lines: Vec::new(),
            fed: 0,
            reader: None,
            unplaced: 0,
            unparsed: 0,
            refused_word: None,
            cut: None,
            ended: false,
            result: "none",
            messages: 1,
            restarts,
            last_seq: None,
            answers: BTreeMap::new(),
            dec: None,
            trapped: [None, None],
            decisions: 0,
            header_lines: 0,
            structure_missing: 0,
            lock_corrections: 0,
            stale: 0,
            own_hp_percent: 0,
            their_hp_scale: 0,
            own_hp_scale: 0,
            anomalies: Vec::new(),
            corrections: Vec::new(),
            recorded: None,
            since_turn: None,
            upkeep_seen: false,
            blank_seen: false,
            acted_checked: true,
            log: None,
        };
        b.header = header(*seat, own_team, opp_preview);
        let illusion = |s: &str| SpeciesId::from_id(s).map_or(false, is_illusion_user);
        if own_team.iter().any(|s| illusion(&s.species)) || opp_preview.iter().flatten().any(|s| illusion(s)) {
            b.cut = Some((0, CUT_ILLUSION));
            b.refused_word = Some("illusion");
        } else if !own_team.iter().all(Set::full) {
            b.cut = Some((0, CUT_OWN_TEAM));
        } else if opp_preview.iter().any(Option::is_none) {
            b.cut = Some((0, CUT_PREVIEW));
        }
        self.b = Some(b);
        self.open_log();
        if *picks_ignored {
            self.anomaly("session", "picks_ignored".into());
        }
        let resend = restarts > 0;
        let mut e = Json::obj();
        e.set("hook", "new_battle");
        e.set("tag", self.b.as_ref().unwrap().tag.as_str());
        e.set("resend", resend);
        self.events.push(e);
        if picks.is_some() {
            self.start_reader();
        }
    }

    fn preview(&mut self, replay: bool, played: Option<[u8; 4]>) -> Step {
        let b = self.b.as_mut().unwrap();
        let notes_base = |given: Option<bool>| {
            let mut n = Json::obj();
            n.set("kind", "preview");
            if let Some(g) = given {
                n.set("given", g);
            }
            n
        };
        if b.cut.is_some() {
            let mut n = notes_base(None);
            n.set("cut", true);
            if replay {
                n.set("replayed", true);
            }
            return Step::Reply(self.picks_reply(None, n));
        }
        if let Some(p) = played.filter(|_| replay) {
            b.given = Some(p);
        }
        if let Some(p) = b.given {
            let n = notes_base(Some(true));
            if b.four.is_none() {
                b.four = Some(p);
            }
            b.picks_sent = Some(p);
            self.start_reader();
            let mut e = Json::obj();
            e.set("hook", "observe_picks");
            e.set("how", "given");
            self.events.push(e);
            return Step::Reply(self.picks_reply(Some(p), n));
        }
        if let Some(p) = b.picks_sent {
            let mut n = notes_base(Some(false));
            n.set("repeated", true);
            return Step::Reply(self.picks_reply(Some(p), n));
        }
        let seed = mix(episode_of(self.cfg.seed, &b.tag), 1);
        if self.cfg.picker == "random" {
            return self.picks_answered(picker::random_picks(seed));
        }
        if picker::is_builtin(&self.cfg.picker) {
            let episode = episode_of(self.cfg.seed, &b.tag);
            let got = picker::preview_view(b.seat, &b.team, &b.opp).ok().and_then(|v| picker::builtin_picks(&self.cfg.picker, &v, episode));
            if got.is_none() {
                self.anomaly("session", "picker_view".into());
            }
            return self.picks_answered(got.unwrap_or_else(|| picker::random_picks(seed)));
        }
        Step::AskPicks { battle: b.tag.clone(), seed }
    }

    /// The picker's four, in any order: answered with the leads in roster order, then the other
    /// two.
    pub fn answer_picks(&mut self, picks: [u8; 4], _notes: Json) -> Step {
        let step = self.picks_answered(picks);
        self.log_out(&step);
        step
    }

    fn picks_answered(&mut self, picks: [u8; 4]) -> Step {
        let Some(b) = self.b.as_mut() else { return Step::None };
        let ok = picks.iter().all(|&x| x < 6) && (0..4).all(|i| !picks[..i].contains(&picks[i]));
        let p = if ok { board::cg_order(picks) } else { board::cg_order(picker::random_picks(mix(episode_of(self.cfg.seed, &b.tag), 1))) };
        b.picks_sent = Some(p);
        b.four = Some(p);
        if !ok {
            self.anomaly("python", "picker gave no four distinct indices below 6".into());
        }
        self.start_reader();
        let mut n = Json::obj();
        n.set("kind", "preview");
        n.set("given", false);
        Step::Reply(self.picks_reply(Some(p), n))
    }

    fn picks_reply(&self, picks: Option<[u8; 4]>, mut notes: Json) -> Json {
        let b = self.b.as_ref().unwrap();
        notes.set("player", self.cfg.picker.as_str());
        notes.set("anomalies", n(b.anomalies.len()));
        notes.set("corrections", n(b.corrections.len()));
        if notes.get("cut").is_some() {
            if let Json::Obj(o) = &mut notes {
                o.remove("player");
            }
        }
        let mut o = Json::obj();
        if let Some(p) = picks {
            o.set("picks", Json::Arr(p.iter().map(|&x| Json::from(x as i64)).collect()));
        }
        o.set("notes", notes);
        o
    }

    // ------------------------------------------------------------------ lines and the reader

    /// The reader for our four, with the header and the lines held fed to it.
    fn start_reader(&mut self) {
        let b = self.b.as_mut().unwrap();
        if b.reader.is_some() || b.cut.is_some() {
            return;
        }
        let Some(four) = b.four else { return };
        let mut f = Follower::online(OnlineSide { side: b.seat, brought: four });
        for h in b.header.clone() {
            if let Ok(l) = parse_line(&h) {
                if let Err(s) = f.read_guarded(|g| g.feed(&l)) {
                    b.reader = Some(f);
                    self.stopped(s);
                    return;
                }
            }
        }
        b.reader = Some(f);
        self.feed_pending();
    }

    fn line(&mut self, text: &str) {
        let b = self.b.as_mut().unwrap();
        let kind = message::line_kind(text);
        if message::is_header(text) {
            b.header_lines += 1;
            return;
        }
        b.lines.push(text.to_string());
        if kind == REFUSED_KIND && b.cut.is_none() {
            let turn = b.reader.as_ref().map_or(0, |f| f.battle.turn);
            b.cut = Some((turn, CUT_SHOWTEAM));
            b.refused_word = Some("showteam");
            b.fed = b.lines.len();
        }
    }

    fn feed_pending(&mut self) {
        loop {
            let b = self.b.as_mut().unwrap();
            if b.cut.is_some() || b.reader.is_none() || b.fed >= b.lines.len() {
                return;
            }
            let text = b.lines[b.fed].clone();
            b.fed += 1;
            let l = match parse_line(&text) {
                Ok(l) => l,
                Err(_) => {
                    b.unparsed += 1;
                    let turn = b.reader.as_ref().map_or(0, |f| f.battle.turn);
                    b.cut = Some((turn, CUT_UNPARSED));
                    let at = b.fed - 1;
                    self.anomaly("reader", format!("unparsed line {}", at));
                    return;
                }
            };
            self.structure(&l);
            self.check_recorded(&l);
            self.check_hp(&l);
            let b = self.b.as_mut().unwrap();
            let f = b.reader.as_mut().unwrap();
            if let Err(s) = f.read_guarded(|g| g.feed(&l)) {
                self.stopped(s);
                return;
            }
        }
    }

    fn stopped(&mut self, s: Stop) {
        let b = self.b.as_mut().unwrap();
        let turn = b.reader.as_ref().map_or(0, |f| f.battle.turn);
        let at = b.fed.saturating_sub(1);
        match s {
            Stop::Refused(r) => {
                let (why, word) = match r {
                    Refusal::Illusion => (CUT_ILLUSION, "illusion"),
                    Refusal::AllySwitch => (CUT_ALLY_SWITCH, "ally_switch"),
                };
                b.cut = Some((turn, why));
                b.refused_word = Some(word);
                self.anomaly("reader", "refused".into());
            }
            Stop::Unplaced { why, .. } => {
                b.unplaced += 1;
                b.cut = Some((turn, CUT_UNPLACED));
                let src = if why == READER_PANIC { "internal" } else { "reader" };
                self.anomaly(src, format!("unplaced line {}", at));
            }
        }
    }

    /// Structure lines missing: a `turn` after the first with no `upkeep` since the last one, and
    /// an action line after a `turn` line with no blank line between (counted, never written in).
    fn structure(&mut self, l: &Line) {
        let b = self.b.as_mut().unwrap();
        match l {
            Line::Turn(t) => {
                if b.since_turn.is_some() && !b.upkeep_seen {
                    b.structure_missing += 1;
                }
                b.since_turn = Some(*t);
                b.upkeep_seen = false;
                b.blank_seen = false;
                b.acted_checked = false;
            }
            Line::Upkeep => b.upkeep_seen = true,
            Line::Blank => b.blank_seen = true,
            Line::Move { .. } | Line::Switch { .. } | Line::Cant { .. } if b.since_turn.is_some() && !b.acted_checked => {
                b.acted_checked = true;
                if !b.blank_seen {
                    b.structure_missing += 1;
                }
            }
            _ => {}
        }
    }

    /// HP written in another form than the contract's: ours as a percent (counted), theirs out of a
    /// maximum other than 100 (an anomaly, no cut).
    fn check_hp(&mut self, l: &Line) {
        let (who, hp, species) = match l {
            Line::Damage(h) | Line::Heal(h) | Line::SetHp(h) => (&h.who, &h.hp, None),
            Line::Switch { who, hp: Some(hp), details, .. } => (who, hp, Some(to_id(&details.species))),
            _ => return,
        };
        let ingest::line::Hp::Value { max, .. } = hp.hp else { return };
        let b = self.b.as_mut().unwrap();
        if who.side == b.seat {
            let name = species.unwrap_or_else(|| to_id(&who.name));
            let named: Vec<&Set> = b.team.iter().filter(|s| to_id(&s.species) == name).collect();
            let sets: Vec<&Set> = if named.is_empty() { b.team.iter().collect() } else { named };
            if sets.iter().any(|s| s.stats[0] == max as i32) {
                return;
            }
            if max == 100 {
                b.own_hp_percent += 1;
            } else {
                // neither the sheet's maximum nor a percent
                b.own_hp_scale += 1;
                let at = b.fed.saturating_sub(1);
                self.anomaly("session", format!("own_hp_scale line {}", at));
            }
        } else if max != 100 {
            b.their_hp_scale += 1;
            let at = b.fed.saturating_sub(1);
            self.anomaly("session", format!("their_hp_scale line {}", at));
        }
    }

    /// HP lines of ours written as a percent, and anomalies for theirs out of a maximum other than
    /// 100.
    pub fn hp_counts(&self) -> (usize, usize) {
        self.b.as_ref().map_or((0, 0), |b| (b.own_hp_percent, b.their_hp_scale))
    }

    /// HP lines of ours out of a maximum that is neither the sheet's nor 100 (each an anomaly).
    pub fn own_hp_scale(&self) -> usize {
        self.b.as_ref().map_or(0, |b| b.own_hp_scale)
    }

    /// Our recorded choice put right by the lines: a move of ours other than the one recorded, or a
    /// switch to another PokÃ©mon, at the position the order names.
    fn check_recorded(&mut self, l: &Line) {
        let b = self.b.as_mut().unwrap();
        let Some(rec) = b.recorded.clone() else { return };
        if matches!(l, Line::Turn(_) | Line::Upkeep) {
            b.recorded = None;
            return;
        }
        let at = b.messages.saturating_sub(1);
        let (who, what) = match l {
            Line::Move { user, mv, .. } if user.side == b.seat => (user, to_id(mv)),
            Line::Switch { who, details, .. } if who.side == b.seat => (who, to_id(&details.species)),
            _ => return,
        };
        let Some(p) = who.pos.filter(|&p| p < 2) else { return };
        let differs = match (&rec[p as usize], l) {
            (Order::Move { mv, .. }, Line::Move { .. }) => *mv != what,
            (Order::Switch { mon }, Line::Switch { .. }) => *mon != what && SpeciesId::from_id(mon).map_or(true, |s| to_id(ingest::write::base_name(s)) != what),
            (Order::Move { .. }, Line::Switch { .. }) | (Order::Switch { .. }, Line::Move { .. }) => true,
            _ => false,
        };
        if differs {
            b.corrections.push((at, "recorded choice differs from the lines".into()));
        }
        let mut r = rec;
        r[p as usize] = Order::Pass;
        b.recorded = Some(r);
    }

    /// Our four read from the lines when no picks came: the leads as they stood, then the members
    /// that came out, then the lowest roster indices left.
    fn picks_from_lines(&mut self) {
        let b = self.b.as_mut().unwrap();
        if b.four.is_some() {
            return;
        }
        let side = b.seat;
        let roster: Vec<String> = b.team.iter().map(|s| s.species.clone()).collect();
        let mut leads: [Option<u8>; 2] = [None, None];
        let mut came: Vec<u8> = Vec::new();
        for t in &b.lines {
            let Ok(Line::Switch { who, details, .. }) = parse_line(t) else { continue };
            if who.side != side {
                continue;
            }
            let id = to_id(&details.species);
            let Some(r) = roster.iter().position(|s| *s == id || SpeciesId::from_id(s).map_or(false, |x| to_id(ingest::write::base_name(x)) == id)) else { continue };
            let r = r as u8;
            if let Some(p) = who.pos.filter(|&p| p < 2) {
                if leads[p as usize].is_none() && !came.contains(&r) {
                    leads[p as usize] = Some(r);
                }
            }
            if !came.contains(&r) {
                came.push(r);
            }
        }
        let mut four: Vec<u8> = leads.iter().flatten().copied().collect();
        for r in came.into_iter().chain(0..6) {
            if four.len() < 4 && !four.contains(&r) {
                four.push(r);
            }
        }
        b.four = Some([four[0], four[1], four[2], four[3]]);
        let at = b.messages.saturating_sub(1);
        b.corrections.push((at, "picks read from the lines".into()));
        self.start_reader();
    }

    fn fallback(&mut self, f: &Fallback) {
        let b = self.b.as_mut().unwrap();
        match f {
            Fallback::Picks { picks, .. } => {
                if b.reader.is_none() || (b.lines.is_empty() && b.cut.is_none()) {
                    // no line read yet: the reader starts again on the four brought
                    let restart = b.reader.is_none() || b.four != Some(*picks);
                    b.four = Some(*picks);
                    b.picks_sent = Some(*picks);
                    if restart {
                        b.reader = None;
                        self.start_reader();
                    }
                } else if b.four != Some(*picks) {
                    self.anomaly("session", "picks_fallback_late".into());
                }
            }
            Fallback::Orders { seq, orders, .. } => self.close_by_fallback(*seq, Some(orders.clone())),
            Fallback::NoOrders { seq, .. } => self.close_by_fallback(*seq, None),
        }
    }

    fn close_by_fallback(&mut self, seq: i64, orders: Option<[Order; 2]>) {
        let b = self.b.as_mut().unwrap();
        let Some(d) = b.dec.as_ref().filter(|d| d.seq == seq || b.last_seq == Some(seq)) else { return };
        let pair = orders.as_ref().and_then(|o| pair_of(o, &b.team, &d.frame, &d.base));
        let (kind, when, turn) = (d.kind, d.when, d.turn);
        b.dec = None;
        // the stored answer goes with the request
        b.answers.remove(&seq);
        if orders.is_some() {
            b.recorded = orders;
        }
        self.observe(seq, kind, when, turn, pair, "fallback");
    }

    // ------------------------------------------------------------------ requests

    fn request(&mut self, r: Request) -> Step {
        let seq = r.seq;
        let b = self.b.as_mut().unwrap();
        // the latest seq again: the reply given before
        if let Some(prev) = b.answers.get(&seq).cloned().filter(|_| !r.replay && b.last_seq == Some(seq)) {
            let mut rep = prev;
            if let Some(n) = rep.get("notes").cloned() {
                let mut n = n;
                n.set("repeated", true);
                rep.set("notes", n);
            }
            let (kind, when, turn) = b.dec.as_ref().map_or((r.kind, r.when, 0), |d| (d.kind, d.when, d.turn));
            self.observe(seq, kind, when, turn, None, "repeated");
            return Step::Reply(rep);
        }
        if b.last_seq.map_or(false, |l| seq < l) {
            b.stale += 1;
            return Step::None;
        }
        b.last_seq = Some(seq);
        if b.cut.is_some() {
            let turn = b.cut.map_or(0, |c| c.0).max(b.reader.as_ref().map_or(0, |f| f.battle.turn));
            let mut n = Json::obj();
            n.set("cut", true);
            n.set("kind", if r.kind == MKind::Turn { "turn" } else { "replace" });
            n.set("turn", turn as i64);
            if r.replay {
                n.set("replayed", true);
            }
            let rep = self.with_counts(seq, None, n);
            self.store(seq, &rep);
            return Step::Reply(rep);
        }
        // a retry: the reply given before, under the new seq
        if r.retry {
            if let Some(last) = b.dec.as_ref().and_then(|d| d.last_reply.clone()) {
                let mut rep = last;
                rep.set("seq", seq);
                if let Some(d) = b.dec.as_mut() {
                    d.last_reply = Some(rep.clone());
                }
                self.store(seq, &rep);
                return Step::Reply(rep);
            }
        }
        // a refusal of the open decision (no line since it was opened); replayed, it goes to the
        // memory only
        let same = b.dec.as_ref().map_or(false, |d| d.lines_at == b.lines.len() && d.kind == r.kind);
        if let (Some(rf), true) = (&r.refused, same) {
            if r.replay {
                return self.replayed_refusal(seq, rf.clone());
            }
            return self.refusal(seq, rf.clone());
        }
        if b.dec.as_ref().map_or(false, |d| d.open.is_some() && d.lines_at == b.lines.len()) {
            // the old request is closed unanswered
            b.dec = None;
        }
        self.new_request(r)
    }

    fn new_request(&mut self, r: Request) -> Step {
        let seq = r.seq;
        if self.b.as_ref().unwrap().four.is_none() {
            self.picks_from_lines();
        }
        self.feed_pending();
        let b = self.b.as_mut().unwrap();
        if b.cut.is_some() {
            b.last_seq = None;
            return self.request(r);
        }
        let want = match (r.kind, r.when) {
            (MKind::Turn, _) => DecKind::Turn,
            (_, When::EndOfTurn) => DecKind::EndReplace,
            _ => DecKind::MidReplace,
        };
        let Some(f) = b.reader.as_mut() else { return self.early(seq, &r, "no_reader") };
        let opened = f.open(want);
        let o = match opened {
            Ok(o) => o,
            Err(ingest::follow::online::OpenError::Stopped(s)) => {
                self.stopped(s);
                let b = self.b.as_mut().unwrap();
                b.last_seq = None;
                return self.request(r);
            }
            Err(_) => return self.early(seq, &r, if r.kind == MKind::Replace { "early_replace" } else { "request_mismatch" }),
        };
        if !o.agrees_with_hint {
            self.anomaly("session", "when_disagrees".into());
        }
        let b = self.b.as_mut().unwrap();
        offer_locks(b.reader.as_mut().unwrap(), r.offer.as_ref());
        let f = b.reader.as_ref().unwrap();
        let (Some(rec), Some(dec)) = (f.record().cloned(), f.decision().cloned()) else { return self.early(seq, &r, "no_record") };
        let their_mirror = f.their_mirror();
        b.decisions += 1;
        let four = b.four.unwrap();
        let own_mirror = four[0] > four[1];
        let episode = episode_of(self.cfg.seed, &b.tag);
        let seat = b.seat as usize;
        // the offer in CG's order
        let offer = r.offer.clone().map(|o| if own_mirror { [o[1].clone(), o[0].clone()] } else { o });
        let input = VersionsInput {
            lines: b.header.iter().chain(&b.lines).cloned().collect(),
            seat: b.seat,
            own_team: b.team.clone(),
            own_four: four,
            own_mirror,
            episode,
            key: mix(episode, b.decisions),
            kind: o.kind,
            record: rec.clone(),
            decision: dec,
            their_mirror,
            offer: offer.clone(),
        };
        let mut fr = Frame::of(&input);
        if let Some(of) = &offer {
            let team = &self.b.as_ref().unwrap().team;
            let differs = (0..2).any(|p| match (&of[p].mon, fr.at[p].and_then(|x| team.get(x as usize))) {
                (Some(m), Some(s)) => !same_mon(m, &s.species),
                _ => false,
            });
            if differs {
                self.anomaly("session", "offer_mon_differs".into());
            }
        }
        // an offer of exactly one pair is answered with it, without the board's versions
        let one_pair = match &offer {
            Some(of) if !r.replay => {
                let team = &self.b.as_ref().unwrap().team;
                let mut oo = offer_options(of, o.kind, team, &fr);
                // a locked position plays its move's slot, as with the board
                for p in 0..2 {
                    if let (true, Some(_), Some(m)) = (of[p].locked, oo.pos[p].forced, last_slot(&rec, seat, team, &fr, p)) {
                        let po = &mut oo.pos[p];
                        po.forced = None;
                        po.moves = [false; 4];
                        po.moves[m as usize] = true;
                        po.targets[m as usize] = 0;
                    }
                }
                (board::mask_of(&oo).iter().filter(|x| **x).count() == 1).then_some(oo)
            }
            _ => None,
        };
        let reference: Result<Reference, String> = match one_pair {
            Some(oo) => Ok(Reference { opts: oo, state_turn: input.decision.turn, moves: [None, None] }),
            None => self.versioner.reference(&input),
        };
        let opts: DSideOptions = match reference {
            Ok(x) => {
                fr.moves = x.moves;
                x.opts
            }
            Err(_) => {
                self.anomaly("versions", "no reference board".into());
                match &offer {
                    // a replace has no targets: the offer gives its options; a replayed request's
                    // are only read
                    Some(of) if o.kind != DecKind::Turn || r.replay => offer_options(of, o.kind, &self.b.as_ref().unwrap().team, &fr),
                    // a replayed request is answered from what it carries
                    None if r.replay => DSideOptions::default(),
                    // a turn's targets need the board: no orders
                    _ => return Step::Reply(self.stored_no_orders(seq, if r.kind == MKind::Turn { "turn" } else { "replace" }, &[("last_resort", true)])),
                }
            }
        };
        let b = self.b.as_mut().unwrap();
        let (mut base, mut source) = (board::mask_of(&opts), MaskSource::Derived);
        let mut used = opts;
        if let Some(of) = &offer {
            let locked = [last_slot(&rec, seat, &b.team, &fr, 0), last_slot(&rec, seat, &b.team, &fr, 1)];
            let (cut, what) = cut_by_offer(&opts, of, &b.team, &fr, locked);
            for w in what {
                self.anomaly("session", w.into());
            }
            let m = board::mask_of(&cut);
            if m.iter().any(|x| *x) {
                base = m;
                source = MaskSource::Offer;
                used = cut;
            } else {
                self.anomaly("session", "offer_empty".into());
            }
        }
        let b = self.b.as_mut().unwrap();
        let forced = forced_of(&used, offer.as_ref(), &rec, seat, &fr);
        // a remembered switch trap holds while the same Pokémon of theirs stand
        let theirs = their_field(&rec, 1 - seat);
        for p in 0..2 {
            if b.trapped[p].as_ref().map_or(false, |t| t.0 != theirs) {
                b.trapped[p] = None;
            }
        }
        let mut d = Dec {
            seq,
            kind: r.kind,
            when: r.when,
            turn: dec_turn(&input),
            base,
            source,
            frame: fr,
            forced,
            ranking: Vec::new(),
            refused: BTreeSet::new(),
            removed: [BTreeSet::new(), BTreeSet::new()],
            tried: 0,
            last_reply: None,
            lines_at: b.lines.len(),
            asked: false,
            open: None,
            input: Box::new(input.clone()),
            deadline_ms: r.deadline_ms,
            pair: None,
        };
        // a trap holds switches at a turn; a replace's switches are not held by it
        for p in (0..2).filter(|_| r.kind == MKind::Turn) {
            if let Some((_, s)) = &b.trapped[p] {
                d.removed[p].insert(*s);
            }
        }
        b.dec = Some(d);
        if r.replay {
            return self.replayed(seq, &r);
        }
        if let Some(rf) = &r.refused {
            // a refusal of a request this session never answered: remembered, then answered as a
            // new one
            self.remember_refusal(rf);
        }
        let mask = self.mask_now();
        let legal: Vec<u16> = (0..N_PAIRS as u16).filter(|&p| mask[p as usize]).collect();
        if legal.is_empty() {
            return self.last_resort(seq, &[]);
        }
        if legal.len() == 1 {
            let p = legal[0];
            let (kind, when, turn) = self.dec_info();
            self.observe(seq, kind, when, turn, Some(p), "single");
            return self.orders_reply(seq, p, &[("single", true)], None);
        }
        let mut open = self.make_open(seq, &r, mask, input);
        open.retry = r.retry;
        let d = self.b.as_mut().unwrap().dec.as_mut().unwrap();
        d.asked = true;
        d.open = Some(Box::new(open.clone()));
        Step::Ask(Box::new(open))
    }

    fn dec_info(&self) -> (MKind, When, u32) {
        let d = self.b.as_ref().unwrap().dec.as_ref().unwrap();
        (d.kind, d.when, d.turn)
    }

    fn make_open(&self, seq: i64, r: &Request, mask: Box<[bool; N_PAIRS]>, input: VersionsInput) -> Open {
        let b = self.b.as_ref().unwrap();
        let d = b.dec.as_ref().unwrap();
        let mut m = Box::new([0u8; N_PAIRS]);
        for (x, y) in m.iter_mut().zip(mask.iter()) {
            *x = *y as u8;
        }
        Open {
            seq,
            kind: if d.kind == MKind::Turn { 1 } else { 2 },
            when: d.when,
            turn: d.turn,
            seat: b.seat,
            battle: b.tag.clone(),
            mask: m,
            mask_source: d.source,
            refused: d.refused.iter().copied().collect(),
            retry: false,
            own_four: input.own_four,
            own_mirror: input.own_mirror,
            seed: self.cfg.seed,
            decision: b.decisions,
            deadline_ms: r.deadline_ms,
            versions_input: Box::new(input),
        }
    }

    /// The mask now: the decision's mask less the refused pairs and the pairs holding a removed
    /// single.
    fn mask_now(&self) -> Box<[bool; N_PAIRS]> {
        let d = self.b.as_ref().unwrap().dec.as_ref().unwrap();
        let mut m = d.base.clone();
        for p in 0..N_PAIRS as u16 {
            if !m[p as usize] {
                continue;
            }
            let (l, r) = unpair(p);
            if d.refused.contains(&p) || d.removed[0].contains(&l) || d.removed[1].contains(&r) {
                m[p as usize] = false;
            }
        }
        m
    }

    /// A request answered with no player call (an early replace, a request the reader cannot open):
    /// an anomaly, then for a replace a seeded pair of the offer; no orders for a turn (its targets
    /// need the board) or with no offer.
    fn early(&mut self, seq: i64, r: &Request, what: &str) -> Step {
        self.anomaly("session", what.into());
        let b = self.b.as_ref().unwrap();
        let mut flags: Vec<(&str, bool)> = vec![("last_resort", true)];
        if what == "early_replace" {
            flags.push(("early_replace", true));
        }
        let kind = if r.kind == MKind::Turn { "turn" } else { "replace" };
        if r.kind == MKind::Turn {
            return Step::Reply(self.stored_no_orders(seq, kind, &flags));
        }
        let Some(four) = b.four else { return Step::Reply(self.stored_no_orders(seq, kind, &flags)) };
        let Some(of) = r.offer.clone() else { return Step::Reply(self.stored_no_orders(seq, kind, &flags)) };
        let own_mirror = four[0] > four[1];
        let of = if own_mirror { [of[1].clone(), of[0].clone()] } else { of };
        let at = b.reader.as_ref().and_then(|f| f.record().map(|x| x.sides[b.seat as usize].at)).unwrap_or([None, None]);
        let their_mirror = b.reader.as_ref().and_then(|f| f.their_mirror()).unwrap_or(false);
        let fr = Frame { own_mirror, their_mirror, order: board::cg_order(four), at, moves: [None, None] };
        let dk = match (r.kind, r.when) {
            (MKind::Turn, _) => DecKind::Turn,
            (_, When::EndOfTurn) => DecKind::EndReplace,
            _ => DecKind::MidReplace,
        };
        let opts = offer_options(&of, dk, &b.team, &fr);
        let mask = board::mask_of(&opts);
        let legal: Vec<u16> = (0..N_PAIRS as u16).filter(|&p| mask[p as usize]).collect();
        if legal.is_empty() {
            return Step::Reply(self.stored_no_orders(seq, kind, &flags));
        }
        let p = legal[Rng::new(self.resort_seed(seq)).below(legal.len())];
        let forced: Forced = [if of[0].locked { Some(None) } else { None }, if of[1].locked { Some(None) } else { None }];
        let orders = orders_of(p, &b.team, &fr, &forced);
        let mut nt = Json::obj();
        for (k, v) in &flags {
            nt.set(k, *v);
        }
        nt.set("mask_source", "offer");
        nt.set("kind", kind);
        let rep = self.with_counts(seq, Some(orders.clone()), nt);
        self.b.as_mut().unwrap().recorded = Some(orders);
        self.store(seq, &rep);
        Step::Reply(rep)
    }

    fn stored_no_orders(&mut self, seq: i64, kind: &str, flags: &[(&str, bool)]) -> Json {
        let mut nt = Json::obj();
        for (k, v) in flags {
            nt.set(k, *v);
        }
        nt.set("kind", kind);
        let rep = self.with_counts(seq, None, nt);
        self.store(seq, &rep);
        rep
    }

    fn resort_seed(&self, seq: i64) -> u64 {
        let b = self.b.as_ref().unwrap();
        mix(mix(episode_of(self.cfg.seed, &b.tag), 0x1_0000), seq as u64)
    }

    /// A replayed request: `played` is recorded and answered, a refusal is remembered; the player
    /// is not asked.
    fn replayed(&mut self, seq: i64, r: &Request) -> Step {
        let (kind, when, turn) = self.dec_info();
        if let Some(rf) = &r.refused {
            self.remember_refusal(rf);
            self.observe(seq, kind, when, turn, None, "played");
            return Step::Reply(self.replayed_no_orders(seq));
        }
        if let Some(pl) = &r.played {
            let b = self.b.as_ref().unwrap();
            let d = b.dec.as_ref().unwrap();
            match pair_of(pl, &b.team, &d.frame, &d.base) {
                Some(p) => {
                    let b = self.b.as_mut().unwrap();
                    b.recorded = Some(pl.clone());
                    self.observe(seq, kind, when, turn, Some(p), "played");
                    let d = self.b.as_ref().unwrap().dec.as_ref().unwrap();
                    let orders = orders_of(p, &self.b.as_ref().unwrap().team, &d.frame, &d.forced);
                    let mut nt = Json::obj();
                    nt.set("replayed", true);
                    let rep = self.with_counts(seq, Some(orders), nt);
                    let d = self.b.as_mut().unwrap().dec.as_mut().unwrap();
                    d.last_reply = Some(rep.clone());
                    d.pair = Some(p);
                    self.store(seq, &rep);
                    return Step::Reply(rep);
                }
                None => self.anomaly("session", "order_unreadable".into()),
            }
        }
        self.observe(seq, kind, when, turn, None, "played");
        Step::Reply(self.replayed_no_orders(seq))
    }

    fn replayed_no_orders(&mut self, seq: i64) -> Json {
        let mut nt = Json::obj();
        nt.set("replayed", true);
        // the running counts a restart brings, as on an orders reply
        let b = self.b.as_ref().unwrap();
        for (k, v) in [("lock_corrections", b.lock_corrections), ("header_lines", b.header_lines), ("structure_missing", b.structure_missing), ("stale", b.stale)] {
            if v > 0 {
                nt.set(k, v as i64);
            }
        }
        let mut rep = self.with_counts(seq, None, nt);
        rep.set("replayed", true);
        self.store(seq, &rep);
        rep
    }

    fn remember_refusal(&mut self, rf: &Refused) {
        let b = self.b.as_mut().unwrap();
        let seat = b.seat as usize;
        let theirs = b.reader.as_ref().and_then(|f| f.record()).map(|r| their_field(r, 1 - seat)).unwrap_or_default();
        let d = b.dec.as_mut().unwrap();
        let Some(p) = pair_of(&rf.orders, &b.team, &d.frame, &d.base) else {
            // the game refused our last reply all the same: it counts, and its pair leaves the mask
            d.tried += 1;
            if let Some(last) = d.pair {
                d.refused.insert(last);
            }
            self.anomaly("session", "order_unreadable".into());
            return;
        };
        d.refused.insert(p);
        d.tried += 1;
        if let Some(gp) = rf.position {
            let cgp = (gp as usize) ^ d.frame.own_mirror as usize;
            let (l, r) = unpair(p);
            let single = if cgp == 0 { l } else { r };
            // a pass or a forced move cannot be refused
            if single != PASS && !(single < SWITCH0 && d.forced[cgp].is_some()) {
                d.removed[cgp].insert(single);
                if (SWITCH0..PASS).contains(&single) && d.kind == MKind::Turn {
                    b.trapped[cgp] = Some((theirs, single));
                }
            }
        }
    }

    /// A refusal of the open decision: the next ranked pair, the player again, or a last-resort
    /// pair.
    fn refusal(&mut self, seq: i64, rf: Refused) -> Step {
        self.remember_refusal(&rf);
        let b = self.b.as_mut().unwrap();
        let d = b.dec.as_mut().unwrap();
        d.seq = seq;
        let tried = d.tried;
        if tried >= self.cfg.max_refusals {
            return self.last_resort(seq, &[]);
        }
        let mask = self.mask_now();
        let d = self.b.as_ref().unwrap().dec.as_ref().unwrap();
        if let Some(p) = d.ranking.iter().copied().find(|&p| (p as usize) < N_PAIRS && mask[p as usize]) {
            return self.orders_reply(seq, p, &[("replaced", true)], None);
        }
        if !mask.iter().any(|x| *x) {
            return self.last_resort(seq, &[]);
        }
        let input = (*d.input).clone();
        let r = Request { seq, kind: d.kind, when: d.when, deadline_ms: d.deadline_ms, offer: None, refused: Some(rf), retry: false, replay: false, played: None };
        let open = self.make_open(seq, &r, mask, input);
        let d = self.b.as_mut().unwrap().dec.as_mut().unwrap();
        d.asked = true;
        d.open = Some(Box::new(open.clone()));
        Step::Ask(Box::new(open))
    }

    /// The player's answer to the open request `seq`.
    pub fn answer(&mut self, seq: i64, a: PlayerAnswer) -> Step {
        let r = catch_unwind(AssertUnwindSafe(|| self.answer_inner(seq, a)));
        let step = r.unwrap_or_else(|_| {
            self.anomaly("internal", "panic".into());
            Step::Reply(self.no_orders(seq, &[("last_resort", true)]))
        });
        self.log_out(&step);
        step
    }

    fn answer_inner(&mut self, seq: i64, a: PlayerAnswer) -> Step {
        let Some(b) = self.b.as_mut() else { return Step::None };
        let Some(d) = b.dec.as_mut().filter(|d| d.open.as_ref().map_or(false, |o| o.seq == seq)) else { return Step::None };
        d.open = None;
        let mask = self.mask_now();
        let ok = |p: u16| (p as usize) < N_PAIRS && mask[p as usize];
        let d = self.b.as_mut().unwrap().dec.as_mut().unwrap();
        let mut ranking: Vec<u16> = a.ranking.iter().copied().filter(|&p| (p as usize) < N_PAIRS).collect();
        if ok(a.pair) && ranking.first() != Some(&a.pair) {
            ranking.retain(|&p| p != a.pair);
            ranking.insert(0, a.pair);
        }
        d.ranking = ranking;
        // after a refusal the player's pair stands in for the refused one
        let after_refusal: &[(&str, bool)] = if d.tried > 0 { &[("replaced", true)] } else { &[] };
        let model = a.notes.clone();
        if ok(a.pair) {
            return self.orders_reply(seq, a.pair, after_refusal, model);
        }
        let next = self.b.as_ref().unwrap().dec.as_ref().unwrap().ranking.iter().copied().find(|&p| ok(p));
        match next {
            Some(p) => self.orders_reply(seq, p, &[("replaced", true)], model),
            None => {
                // none given: the caller has recorded why
                if (a.pair as usize) < N_PAIRS || !a.ranking.is_empty() {
                    self.anomaly("python", "player gave no pair of the mask".into());
                }
                self.last_resort(seq, &[])
            }
        }
    }

    /// A seeded pair of the mask now, marked last resort; no orders when the mask is empty.
    fn last_resort(&mut self, seq: i64, extra: &[(&str, bool)]) -> Step {
        let mask = self.mask_now();
        let legal: Vec<u16> = (0..N_PAIRS as u16).filter(|&p| mask[p as usize]).collect();
        let mut flags: Vec<(&str, bool)> = vec![("last_resort", true)];
        flags.extend_from_slice(extra);
        if legal.is_empty() {
            let b = self.b.as_ref().unwrap();
            let d = b.dec.as_ref().unwrap();
            let mut nt = Json::obj();
            for (k, v) in &flags {
                nt.set(k, *v);
            }
            nt.set("kind", if d.kind == MKind::Turn { "turn" } else { "replace" });
            nt.set("turn", d.turn as i64);
            let rep = self.with_counts(seq, None, nt);
            self.store(seq, &rep);
            return Step::Reply(rep);
        }
        // the pairs whose singles stood least often in a refused pair (all of them before any
        // refusal)
        let d = self.b.as_ref().unwrap().dec.as_ref().unwrap();
        let mut seen = [[0u32; N_TURN]; 2];
        for &x in &d.refused {
            let (l, r) = unpair(x);
            seen[0][l as usize] += 1;
            seen[1][r as usize] += 1;
        }
        let score = |p: u16| {
            let (l, r) = unpair(p);
            seen[0][l as usize] + seen[1][r as usize]
        };
        let least = legal.iter().map(|&p| score(p)).min().unwrap_or(0);
        let pool: Vec<u16> = legal.into_iter().filter(|&p| score(p) == least).collect();
        let p = pool[Rng::new(self.resort_seed(seq)).below(pool.len())];
        self.orders_reply(seq, p, &flags, None)
    }

    /// A replayed request carrying a refusal of the open decision: the memory takes it, the player
    /// is not asked.
    fn replayed_refusal(&mut self, seq: i64, rf: Refused) -> Step {
        self.remember_refusal(&rf);
        let b = self.b.as_mut().unwrap();
        let d = b.dec.as_mut().unwrap();
        d.seq = seq;
        let (kind, when, turn) = (d.kind, d.when, d.turn);
        self.observe(seq, kind, when, turn, None, "played");
        Step::Reply(self.replayed_no_orders(seq))
    }

    fn orders_reply(&mut self, seq: i64, p: u16, flags: &[(&str, bool)], model: Option<Json>) -> Step {
        let mask = self.mask_now();
        let legal = mask.iter().filter(|x| **x).count();
        let b = self.b.as_ref().unwrap();
        let d = b.dec.as_ref().unwrap();
        let orders = orders_of(p, &b.team, &d.frame, &d.forced);
        let mut nt = Json::obj();
        nt.set("pair", p as i64);
        nt.set("legal", legal as i64);
        nt.set("player", self.cfg.player.as_str());
        nt.set("kind", if d.kind == MKind::Turn { "turn" } else { "replace" });
        nt.set("turn", d.turn as i64);
        nt.set("mask_source", d.source.id());
        if d.tried > 0 {
            nt.set("refusals", d.tried as i64);
        }
        for (k, v) in flags {
            nt.set(k, *v);
        }
        for (k, v) in [("lock_corrections", b.lock_corrections), ("header_lines", b.header_lines), ("structure_missing", b.structure_missing), ("stale", b.stale)] {
            if v > 0 {
                nt.set(k, v as i64);
            }
        }
        if let Some(m) = model.filter(|m| !m.is_null()) {
            if m.to_string().len() > MODEL_CAP {
                nt.set("model_cut", true);
            } else {
                nt.set("model", m);
            }
        }
        let rep = self.with_counts(seq, Some(orders.clone()), nt);
        let b = self.b.as_mut().unwrap();
        // the game takes our reply unless a fallback says otherwise
        b.recorded = Some(orders);
        let d = b.dec.as_mut().unwrap();
        d.last_reply = Some(rep.clone());
        d.pair = Some(p);
        self.store(seq, &rep);
        Step::Reply(rep)
    }

    fn no_orders(&mut self, seq: i64, flags: &[(&str, bool)]) -> Json {
        let mut nt = Json::obj();
        for (k, v) in flags {
            nt.set(k, *v);
        }
        if self.b.is_none() {
            let mut o = Json::obj();
            o.set("seq", seq);
            nt.set("anomalies", 0i64);
            nt.set("corrections", 0i64);
            o.set("notes", nt);
            return o;
        }
        self.with_counts(seq, None, nt)
    }

    /// A reply `{"seq", "orders"?, "notes"}` with the running counts in its notes.
    fn with_counts(&self, seq: i64, orders: Option<[Order; 2]>, mut notes: Json) -> Json {
        let b = self.b.as_ref().unwrap();
        notes.set("anomalies", n(b.anomalies.len()));
        notes.set("corrections", n(b.corrections.len()));
        let mut o = Json::obj();
        o.set("seq", seq);
        if let Some(or) = orders {
            o.set("orders", Json::Arr(or.iter().map(Order::to_json).collect()));
        }
        o.set("notes", notes);
        o
    }

    fn store(&mut self, seq: i64, rep: &Json) {
        if let Some(b) = self.b.as_mut() {
            b.answers.insert(seq, rep.clone());
        }
    }

    // ------------------------------------------------------------------ the end

    fn battle_end(&mut self, result: Outcome) {
        if self.b.as_ref().unwrap().four.is_none() {
            self.picks_from_lines();
        }
        self.feed_pending();
        let b = self.b.as_mut().unwrap();
        if let Some(d) = b.dec.take() {
            if d.open.is_some() || d.pair.is_none() {
                let (kind, when, turn) = (d.kind, d.when, d.turn);
                self.observe(d.seq, kind, when, turn, None, "unknown");
            }
        }
        let b = self.b.as_mut().unwrap();
        let seat = b.seat;
        let w = match result {
            Outcome::Win | Outcome::Forfeit => Winner::Side(seat),
            Outcome::Loss => Winner::Side(1 - seat),
            Outcome::Tie => Winner::Tie,
            Outcome::Unknown => Winner::None,
        };
        b.result = match w {
            Winner::Side(0) => "p1",
            Winner::Side(_) => "p2",
            Winner::Tie => "tie",
            Winner::None => "none",
        };
        b.ended = true;
        if b.cut.is_none() {
            if let Some(f) = b.reader.as_mut() {
                if let Err(s) = f.read_guarded(|g| g.finish_online(Some(w))) {
                    self.stopped(s);
                }
            }
        }
        let mut e = Json::obj();
        e.set("hook", "battle_end");
        e.set("result", match result {
            Outcome::Win => "win",
            Outcome::Loss => "loss",
            Outcome::Tie => "tie",
            Outcome::Forfeit => "forfeit",
            Outcome::Unknown => "unknown",
        });
        self.events.push(e);
        let b = self.b.as_mut().unwrap();
        let (own, theirs, own_scale) = (b.own_hp_percent, b.their_hp_scale, b.own_hp_scale);
        if let Some(f) = b.log.as_mut() {
            let mut o = Json::obj();
            o.set("own_hp_percent", n(own));
            o.set("their_hp_scale", n(theirs));
            o.set("own_hp_scale", n(own_scale));
            let _ = writeln!(f, "{}", o.to_string());
        }
        self.close_log();
    }

    // ------------------------------------------------------------------ status, anomalies, the
    // record

    /// `{"status": ...}` (`contracts/LIVE-DOUBLES.md` section 6.4).
    pub fn status(&self, battle: Option<&str>) -> Json {
        let mut s = Json::obj();
        let b = self.b.as_ref();
        s.set("battle", b.map_or(Json::Null, |b| Json::from(b.tag.as_str())));
        s.set("held", b.map_or(false, |b| battle.map_or(true, |t| t == b.tag)));
        s.set("ended", b.map_or(false, |b| b.ended));
        s.set("restarts", b.map_or(0, |b| b.restarts as i64));
        s.set("messages", n(b.map_or(0, |b| b.messages)));
        s.set("lines", n(b.map_or(0, |b| b.header.len() + b.lines.len())));
        let open = b.and_then(|b| b.dec.as_ref()).and_then(|d| d.open.as_ref().map(|o| (o.seq, d.kind)));
        s.set("open_request", match open {
            Some((seq, k)) => {
                let mut o = Json::obj();
                o.set("seq", seq);
                o.set("kind", if k == MKind::Turn { "turn" } else { "replace" });
                o
            }
            None => Json::Null,
        });
        s.set("cut", match b.and_then(|b| b.cut) {
            Some((t, w)) => {
                let mut o = Json::obj();
                o.set("turn", t as i64);
                o.set("why", w);
                o
            }
            None => Json::Null,
        });
        let f = b.and_then(|b| b.reader.as_ref());
        let mut r = Json::obj();
        r.set("lines", n(f.map_or(0, |f| f.lines_fed())));
        r.set("unplaced", n(b.map_or(0, |b| b.unplaced)));
        r.set("unparsed", n(b.map_or(0, |b| b.unparsed)));
        r.set("refused", b.and_then(|b| b.refused_word).map_or(Json::Null, Json::from));
        r.set("turn", f.map_or(0, |f| f.battle.turn as i64));
        r.set("their_mirror", f.and_then(|f| f.their_mirror()).map_or(Json::Null, Json::from));
        r.set("result", b.map_or("none", |b| b.result));
        s.set("reader", r);
        s.set(
            "anomalies",
            Json::Arr(b.map_or_else(Vec::new, |b| {
                b.anomalies
                    .iter()
                    .map(|(src, at, w)| {
                        let mut o = Json::obj();
                        o.set("source", *src);
                        o.set("at", n(*at));
                        o.set("what", w.as_str());
                        o
                    })
                    .collect()
            })),
        );
        s.set(
            "corrections",
            Json::Arr(b.map_or_else(Vec::new, |b| {
                b.corrections
                    .iter()
                    .map(|(at, w)| {
                        let mut o = Json::obj();
                        o.set("at", n(*at));
                        o.set("what", w.as_str());
                        o
                    })
                    .collect()
            })),
        );
        s.set("player", self.cfg.player.as_str());
        s.set("player_status", Json::Null);
        s.set("contract", CONTRACT);
        s.set("version", env!("CARGO_PKG_VERSION"));
        let mut o = Json::obj();
        o.set("status", s);
        o
    }

    fn anomaly(&mut self, source: &'static str, what: String) {
        if let Some(b) = self.b.as_mut() {
            let at = b.messages.saturating_sub(1);
            b.anomalies.push((source, at, what.clone()));
            if let Some(f) = b.log.as_mut() {
                let mut o = Json::obj();
                o.set("anomaly", source);
                o.set("at", n(at));
                o.set("what", what.as_str());
                let _ = writeln!(f, "{}", o.to_string());
            }
        }
    }

    /// An anomaly the caller met (`python`, `versions`).
    pub fn note_anomaly(&mut self, source: &str, what: &str) {
        let src = super::spec::SOURCES.iter().find(|s| **s == source).copied().unwrap_or("internal");
        self.anomaly(src, what.into());
    }

    fn observe(&mut self, seq: i64, kind: MKind, when: When, turn: u32, pair: Option<u16>, how: &str) {
        let mut e = Json::obj();
        e.set("hook", "observe");
        e.set("seq", seq);
        e.set("kind", if kind == MKind::Turn { 1i64 } else { 2 });
        e.set("when", when.id());
        e.set("turn", turn as i64);
        e.set("pair", pair.map_or(Json::Null, |p| Json::from(p as i64)));
        e.set("how", how);
        self.events.push(e);
    }

    fn open_log(&mut self) {
        let Some(dir) = self.cfg.log_dir.clone() else { return };
        let b = self.b.as_mut().unwrap();
        let name: String = b.tag.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
        let _ = std::fs::create_dir_all(&dir);
        b.log = std::fs::OpenOptions::new().create(true).append(true).open(dir.join(format!("{}.jsonl", name))).ok();
    }

    fn close_log(&mut self) {
        if let Some(b) = self.b.as_mut() {
            b.log = None;
        }
    }

    fn log_in(&mut self, msg: &Json) {
        if let Some(f) = self.b.as_mut().and_then(|b| b.log.as_mut()) {
            let mut o = Json::obj();
            o.set("in", msg.clone());
            let _ = writeln!(f, "{}", o.to_string());
        }
    }

    fn log_out(&mut self, s: &Step) {
        let Step::Reply(r) = s else { return };
        if let Some(f) = self.b.as_mut().and_then(|b| b.log.as_mut()) {
            let mut o = Json::obj();
            o.set("out", r.clone());
            let _ = writeln!(f, "{}", o.to_string());
        }
    }
}

/// The seed of a battle: the session's seed and a hash of its tag.
pub fn episode_of(seed: u64, tag: &str) -> u64 {
    mix(seed, fnv1a(tag.as_bytes()))
}

/// The turn of a request's decision.
fn dec_turn(input: &VersionsInput) -> u32 {
    input.decision.turn
}

/// Two species ids of one Pokémon: equal, or forms of one base species (a Mega Evolved one).
fn same_mon(a: &str, b: &str) -> bool {
    let base = |x: &str| SpeciesId::from_id(x).map(|s| to_id(ingest::write::base_name(s)));
    a == b || base(a).map_or(false, |x| Some(x) == base(b))
}

/// Their Pokémon on the field (roster indices).
fn their_field(rec: &ingest::follow::DBattle, side: usize) -> BTreeSet<u8> {
    rec.sides[side].at.iter().flatten().copied().filter(|&r| rec.sides[side].mons.get(r as usize).map_or(false, |m| !m.fainted)).collect()
}

/// The header CG writes from `battle_start`: six `poke` lines per side (ours with a gender when
/// given), the team preview line and the start line.
pub fn header(seat: u8, team: &[Set], opp: &[Option<String>]) -> Vec<String> {
    let mut out = Vec::new();
    for side in 0..2u8 {
        for k in 0..6 {
            let (sp, g) = if side == seat {
                let s = team.get(k);
                (s.map(|s| s.species.clone()), s.and_then(|s| s.gender))
            } else {
                (opp.get(k).cloned().flatten(), None)
            };
            let name = sp.as_deref().and_then(SpeciesId::from_id).map_or_else(|| sp.clone().unwrap_or_default(), |s| ingest::write::details_name(s).to_string());
            let gender = g.map(|g| if g == Gender::M { 'M' } else { 'F' });
            let d = Details { species: name, level: Some(50), gender, ..Default::default() };
            out.push(Line::Poke { side, details: d, item: String::new() }.to_string());
        }
    }
    out.push(Line::TeamPreview { n: Some(4) }.to_string());
    out.push(Line::Start.to_string());
    out
}

/// Where each request of `seat` stands in a whole game's lines (tools only; the offline reader):
/// `[{"kind", "when", "turn", "at_line", "asked"}]`. `asked` false: the game shows no action screen
/// there.
pub fn request_points(lines: &[String], seat: u8) -> Result<Json, String> {
    let ls: Vec<Line> = lines.iter().enumerate().map(|(i, t)| parse_line(t).map_err(|_| format!("line {} unparsed", i))).collect::<Result<_, _>>()?;
    let pk = ingest::picks::infer(&ls).map_err(|r| format!("refused: {:?}", r))?;
    let mut f = Follower::new_mirrored([pk[0].order, pk[1].order], [pk[0].mirror, pk[1].mirror]);
    for (i, l) in ls.iter().enumerate() {
        f.read_guarded(|g| g.feed(l)).map_err(|_| format!("line {} unplaced", i))?;
    }
    f.read_guarded(|g| g.finish()).map_err(|_| "the end unplaced".to_string())?;
    let steps = f.take_steps_unsettled();
    let pts = ingest::follow::online::request_points(&steps, (seat as usize).min(1));
    Ok(Json::Arr(
        pts.iter()
            .map(|p| {
                let mut o = Json::obj();
                o.set("kind", if p.kind == DecKind::Turn { "turn" } else { "replace" });
                o.set("when", match p.kind {
                    DecKind::Turn => "turn_start",
                    DecKind::EndReplace => "end_of_turn",
                    _ => "mid_turn",
                });
                o.set("turn", p.turn as i64);
                o.set("at_line", n(p.at_line));
                o.set("asked", !p.no_choice);
                o
            })
            .collect(),
    ))
}

/// Each side's four as played, read from a whole game's lines (`[[p1 four], [p2 four]]`, leads
/// first; tools only).
pub fn played_picks(lines: &[String]) -> Result<Json, String> {
    let ls: Vec<Line> = lines.iter().enumerate().map(|(i, t)| parse_line(t).map_err(|_| format!("line {} unparsed", i))).collect::<Result<_, _>>()?;
    let pk = ingest::picks::infer(&ls).map_err(|r| format!("refused: {:?}", r))?;
    Ok(Json::Arr(pk.iter().map(|p| Json::Arr(p.as_played().iter().map(|&x| Json::from(x as i64)).collect())).collect()))
}

/// The offer's lock flags handed to the reader before its record is read. The reader has no entry
/// point for this yet, so this does nothing.
fn offer_locks(_f: &mut Follower, _offer: Option<&[Pos; 2]>) {}
