//! A live battle session (contracts/LIVE.md sections 2 and 3): it takes the controller's messages in
//! order and produces the replies.
//!
//! The Battle is built by the same `Builder` as in training. The session adds the protocol: which request
//! is open, answers kept by `seq` (a retry or a restart gets the same answer), refusals, stale requests,
//! and an answer for every request even when the Battle allows nothing.
//!
//! The Player is outside the session. `Session::handle` returns `Step::Ask` when a Player must choose,
//! and `Session::answer` or `Session::answer_picks` turns its choice into the reply. Nothing here panics
//! or fails on input: a problem becomes a `Note` and, where the contract asks for one, an error reply.
//!
//! A `screen_messages` message makes a provisional copy of the Battle that answers requests until the
//! turn's log rows come; the Battle itself takes only log rows.
//!
//! A known answer is never asked for: the picks given in `battle_start.picks`, and the `played` order of
//! a request replayed after a restart (contracts/LIVE.md section 2, "Restart").

use crate::builder::{Builder, Input};
use crate::event::*;
use crate::json::Json;
use crate::legal::{legal, order_for, unshown_restriction, Legal};
use cg_engine::sim::data::MoveId;
use crate::state::*;
use std::collections::HashMap;

/// What the open request asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AskKind {
    /// The three Pokémon to bring, lead first.
    Preview,
    /// An action for the turn.
    Turn,
    /// A replacement for a Pokémon that left the field.
    Replace,
}

impl AskKind {
    /// Returns the contract's request kind. Team preview has none and maps to `ReqKind::Turn`.
    pub fn req(self) -> ReqKind {
        if self == AskKind::Replace {
            ReqKind::Replace
        } else {
            ReqKind::Turn
        }
    }
}

/// The request waiting for an answer. `seq` is -1 for team preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Open {
    /// The request's sequence number.
    pub seq: i64,
    /// What it asks for.
    pub kind: AskKind,
}

/// What the caller does after one message.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Nothing is sent back.
    None,
    /// This reply is sent to the controller now.
    Reply(Json),
    /// The Player must choose for the open request; the caller then calls `Session::answer` or
    /// `Session::answer_picks`.
    Ask(Open),
}

/// A request answered without asking the Player (replayed, `played`, given picks, or repeated from the
/// session's record): the Battle as it was at that request, before the answer was applied, and what was
/// played. A Player with memory uses it to take the step it would have taken when asked.
#[derive(Clone, Debug, PartialEq)]
pub struct Answered {
    /// The Battle at the request, before the answer was applied.
    pub battle: Battle,
    /// The request's sequence number; -1 for team preview.
    pub seq: i64,
    /// What the request asked for.
    pub kind: AskKind,
    /// The action (0..=10) played; `None` when it is unknown or not in the legal set.
    pub action: Option<usize>,
    /// At preview: the three brought, lead first; `None` when unknown.
    pub picks: Option<Vec<u8>>,
    /// How the answer is known: `"played"` (the controller reported what the game took), `"repeated"`
    /// (this session's earlier answer), `"given"` (picks of `battle_start`) or `"unknown"`.
    pub how: &'static str,
}

/// A protocol problem found by the session. The Builder's own anomalies are in `builder.anomalies`.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    /// The number of messages handled before it.
    pub at: usize,
    /// The problem, as English text.
    pub what: String,
}

/// One live battle at a time: the Battle's builder and the protocol state around it.
#[derive(Clone, Debug, Default)]
pub struct Session {
    /// The builder of the Battle; it takes log rows, requests, orders and fallbacks.
    pub builder: Builder,
    /// The battle tag of `battle_start`.
    pub tag: Option<String>,
    /// The request waiting for the Player's answer, if any.
    pub open: Option<Open>,
    /// The last answer per `seq` with the name of the Player that gave it, kept across a restart of the
    /// same battle.
    answers: HashMap<i64, (Order, String)>,
    /// The picks this session answered at team preview.
    picks: Option<Vec<u8>>,
    /// The three brought, from `battle_start.picks`.
    given: Option<Vec<u8>>,
    /// The last order sent; a retry with a new `seq` repeats it.
    last_order: Option<(Order, String)>,
    /// The highest `seq` seen since the last `battle_start`.
    high_seq: Option<i64>,
    /// The protocol problems found so far, oldest first.
    pub notes: Vec<Note>,
    /// The number of messages handled.
    pub messages: usize,
    /// How many times `battle_start` came again for the same battle.
    pub restarts: u32,
    /// The battle has ended (an `end` event or `battle_end`).
    pub ended: bool,
    /// The request the last message answered without asking the Player, if any.
    pub answered: Option<Answered>,
    /// The standing `screen_messages` copy (contracts/LIVE.md section 2); while it stands, requests are
    /// answered from its copy of the Battle.
    pub screen: Option<Screen>,
    /// The `screen_offer` moves of the open request that are outside the legal set because of a
    /// restriction the game's move list does not show, as (move, restriction). They are expected, not
    /// anomalies, and are listed in the reply's notes.
    pub offer_barred: Vec<(String, &'static str)>,
}

/// The copy of the Battle that a `screen_messages` message made: the Battle with the messages it could
/// take, then every request, answer and fallback since. It is dropped at the first log row after it.
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    /// The turn the messages belong to.
    pub turn: u32,
    /// The number of events taken; the others were reported as anomalies.
    pub taken: usize,
    /// The builder holding the provisional Battle.
    pub builder: Builder,
}

/// A request sent again after a restart (`replay`), with the answer the game took when known (`played`).
#[derive(Clone, Debug, Default)]
struct Replay {
    /// The request is a resend; the Player is not asked.
    replay: bool,
    /// The order the game took, when the controller knows it.
    played: Option<Order>,
}

/// Builds an error reply: `error` holds `what`, and `type` the message type `msg` unless it is empty.
fn error(msg: &str, what: impl Into<String>) -> Step {
    let mut o = Json::obj();
    o.set("error", what.into());
    if !msg.is_empty() {
        o.set("type", msg);
    }
    Step::Reply(o)
}

/// Returns whether the Pokémon `m` is on the field in the Battle, matched by its species or its form.
fn on_field(b: &Battle, m: &Mon) -> bool {
    let Some(sp) = cg_engine::sim::data::SpeciesId::from_id(&m.mon) else { return false };
    let side = b.side(m.side);
    b.active(m.side).map_or(false, |w| side.team[w.slot as usize].species == Some(sp) || side.team[w.slot as usize].form == Some(sp))
}

/// Returns the legal actions (0..=10) of a mask, in ascending order.
pub fn actions(l: &Legal) -> Vec<usize> {
    (0..N_ACTIONS).filter(|&a| l.mask[a]).collect()
}

impl Session {
    /// Returns a session with no battle; the first message it accepts is `battle_start`.
    pub fn new() -> Session {
        Session::default()
    }

    /// Records a protocol problem.
    fn note(&mut self, what: impl Into<String>) {
        self.notes.push(Note { at: self.messages, what: what.into() });
    }

    /// Returns the Battle that requests are answered from: the provisional copy while a
    /// `screen_messages` stands, else the Battle itself.
    pub fn battle(&self) -> &Battle {
        &self.current().battle
    }

    /// Returns the Builder that requests are answered from: `builder`, or the provisional copy of
    /// `screen`.
    pub fn current(&self) -> &Builder {
        self.screen.as_ref().map_or(&self.builder, |s| &s.builder)
    }

    /// Applies one input to the Battle, and to the provisional copy while it stands. A log row (any event
    /// but `refused`), a `turn` request, `battle_end` or `battle_start` drops the copy first.
    fn apply(&mut self, i: &Input) {
        if let Input::Msg(m) = i {
            let drop = match &m.body {
                Body::Events { events, .. } => events.iter().any(|e| !matches!(e, Event::Refused { .. })),
                Body::DecisionRequest { kind, .. } => *kind == ReqKind::Turn,
                Body::BattleEnd { .. } | Body::BattleStart { .. } => true,
                _ => false,
            };
            if drop {
                self.screen = None;
            }
        }
        self.builder.apply(i);
        if let Some(s) = self.screen.as_mut() {
            s.builder.apply(i);
        }
    }

    /// Handles `screen_messages`: makes a copy of the Battle with the events it can take, which answers
    /// requests until a log row comes. An event the copy cannot take is left out and reported; the Battle
    /// is not changed. The message is ignored, with a report, when the battle has ended, has not reached
    /// its first turn, or `turn` is not the Battle's turn.
    fn screen_messages(&mut self, msg: &Message, turn: u32, events: &[Event]) -> Step {
        // The Builder only checks the message's version here; the Battle does not take its events.
        self.builder.apply(&Input::Msg(msg.clone()));
        let now = self.builder.battle.turn as u32;
        if self.ended || turn != now || self.builder.battle.turn == START_TURN {
            let why = if self.ended { "the battle ended".to_string() } else { format!("the Battle is at turn {}", now) };
            self.builder.report(format!("screen_messages for turn {}: {}; ignored", turn, why));
            return Step::None;
        }
        let mut copy = self.builder.clone();
        copy.provisional = true;
        let mut taken = 0;
        for (i, e) in events.iter().enumerate() {
            let why = match e {
                Event::Turn { .. } | Event::End { .. } | Event::Refused { .. } | Event::Gap { .. } => Some(format!("{} is not a battle message", e.kind())),
                // The screen shows the faint of a Pokémon on the field only.
                Event::Faint { who } if !on_field(&copy.battle, who) => Some(format!("{} {} is not on the field", who.side.id(), who.mon)),
                _ => None,
            };
            let why = why.or_else(|| {
                let mut t = copy.clone();
                let n = t.anomalies.len();
                t.apply_event(e);
                if t.anomalies.len() > n {
                    Some(t.anomalies[n..].iter().map(|a| a.what.as_str()).collect::<Vec<_>>().join("; "))
                } else {
                    copy = t;
                    None
                }
            });
            match why {
                Some(w) => self.builder.report(format!("screen_messages turn {} event {} {}: {}; left out", turn, i, e.to_json().to_string(), w)),
                None => taken += 1,
            }
        }
        self.screen = Some(Screen { turn, taken, builder: copy });
        Step::None
    }

    /// Returns the legal set of the open turn or replace request; `None` at team preview or with no
    /// request open.
    pub fn legal(&self) -> Option<Legal> {
        match self.open {
            Some(o) if o.kind != AskKind::Preview => Some(legal(&self.current().battle, o.kind.req())),
            _ => None,
        }
    }

    /// Handles one message given as JSON text. Text that does not parse is counted as a message, noted
    /// and answered with an error reply.
    pub fn handle_text(&mut self, text: &str) -> Step {
        match Json::parse(text) {
            Ok(j) => self.handle(&j),
            Err(e) => {
                self.messages += 1;
                self.note(format!("bad JSON: {}", e));
                error("", format!("bad JSON: {}", e))
            }
        }
    }

    /// Handles one message of the controller and returns what to do next. `answered` is set when the
    /// message was a request answered without the Player, and cleared otherwise.
    pub fn handle(&mut self, j: &Json) -> Step {
        self.answered = None;
        let step = self.handle_inner(j);
        self.messages += 1;
        step
    }

    /// Checks the message's type and battle tag, reads it and passes it to its handler.
    fn handle_inner(&mut self, j: &Json) -> Step {
        let Some(ty) = j.get("type").and_then(|t| t.as_str()).map(str::to_string) else {
            self.note("message with no type");
            return error("", "message with no 'type'");
        };
        let tag = j.get("battle").and_then(|t| t.as_str()).map(str::to_string);
        if ty == "battle_start" {
            return self.start(j, tag);
        }
        if tag.is_some() && tag != self.tag {
            self.note(format!("{} for battle {:?} while the session holds {:?}", ty, tag, self.tag));
            return error(&ty, format!("message for battle {:?}; this session holds {:?} (send battle_start first)", tag.unwrap_or_default(), self.tag));
        }
        if self.tag.is_none() {
            self.note(format!("{} before battle_start", ty));
            return error(&ty, "no battle_start yet");
        }
        let msg = match Message::from_json(j) {
            Ok(m) => m,
            Err(e) if ty == "events" => return self.events_lenient(j, &e),
            Err(e) => {
                self.note(format!("{}: {}", ty, e));
                return error(&ty, e);
            }
        };
        match &msg.body {
            Body::PreviewRequest { .. } => self.preview(&msg, j),
            Body::Events { events, .. } => {
                if events.iter().any(|e| matches!(e, Event::End { .. })) {
                    self.ended = true;
                }
                self.apply(&Input::Msg(msg.clone()));
                Step::None
            }
            Body::BattleEnd { .. } => {
                self.apply(&Input::Msg(msg.clone()));
                self.ended = true;
                self.open = None;
                Step::None
            }
            Body::DecisionRequest { seq, kind, refused, retry, screen_offer, .. } => {
                let (replay, played) = Session::replay_of(j);
                let played = match played.map(|p| Order::from_json(&p)) {
                    Some(Ok(o)) => Some(o),
                    Some(Err(e)) => {
                        self.note(format!("seq {}: played: {}", seq, e));
                        None
                    }
                    None => None,
                };
                let r = Replay { replay, played };
                self.request(&msg, *seq, *kind, refused.is_some(), *retry, screen_offer.as_ref(), r)
            }
            Body::ScreenMessages { turn, events } => self.screen_messages(&msg, *turn, events),
            Body::BattleStart { .. } => Step::None,
        }
    }

    /// Handles `battle_start`. The same tag again is a restart: the Battle is rebuilt from the messages
    /// that follow and the answers already given are kept. Another tag starts a new battle and clears
    /// them.
    fn start(&mut self, j: &Json, tag: Option<String>) -> Step {
        let msg = match Message::from_json(j) {
            Ok(m) => m,
            Err(e) => {
                self.note(format!("battle_start: {}", e));
                return error("battle_start", e);
            }
        };
        let given = match Picks::field(j, "picks") {
            Ok(p) => p.map(|p| p.picks),
            Err(e) => {
                self.note(format!("battle_start picks: {}", e));
                None
            }
        };
        if tag.is_some() && tag == self.tag {
            // A restart: the controller sends the whole battle again, and the answers already given stay.
            self.restarts += 1;
        } else {
            if self.tag.is_some() && !self.ended {
                self.note(format!("battle {:?} replaced before its end", self.tag));
            }
            self.answers.clear();
            self.picks = None;
            self.given = None;
            self.last_order = None;
            self.restarts = 0;
        }
        self.tag = tag;
        self.builder = Builder::new();
        self.screen = None;
        self.open = None;
        self.high_seq = None;
        self.ended = false;
        self.apply(&Input::Msg(msg));
        self.given = None;
        if let Some(p) = given {
            let n = self.current().battle.n_own;
            if p.len() == 3 && p.iter().all(|&x| x < n) && p[0] != p[1] && p[0] != p[2] && p[1] != p[2] {
                self.apply(&Input::Picks(Picks { picks: p.clone() }));
                self.given = Some(p);
            } else {
                self.note(format!("battle_start picks {:?}: not three team indices; ignored", p));
            }
        }
        Step::None
    }

    /// Reads `replay` and `played` (the answer the game took) of a request sent again after a restart. A
    /// request with `played` is a replay whether or not it says so.
    fn replay_of(j: &Json) -> (bool, Option<Json>) {
        let played = j.get("played").filter(|x| !x.is_null()).cloned();
        let replay = played.is_some() || j.get("replay").and_then(|x| x.as_bool()).unwrap_or(false);
        (replay, played)
    }

    /// Handles `preview_request`: replies with the picks when they are known, else asks the Player. A
    /// replayed preview whose picks are unknown is answered without picks.
    fn preview(&mut self, msg: &Message, j: &Json) -> Step {
        self.apply(&Input::Msg(msg.clone()));
        self.open = None;
        let (replay, played) = Session::replay_of(j);
        let played = match played.as_ref().map(|p| Picks::field(p, "picks")) {
            Some(Ok(Some(p))) if p.picks.len() == 3 => Some(p.picks),
            Some(_) => {
                self.note("preview_request played: not three picks; ignored");
                None
            }
            None => None,
        };
        let mut notes = Json::obj();
        let played_known = self.given.is_none() && played.is_some();
        // What is known of the three brought: given at `battle_start`, played, or our earlier answer.
        let known = if let Some(p) = self.given.clone() {
            notes.set("given", true);
            Some(p)
        } else if let Some(p) = played {
            self.apply(&Input::Picks(Picks { picks: p.clone() }));
            Some(p)
        } else if let Some(p) = self.picks.clone() {
            self.apply(&Input::Picks(Picks { picks: p.clone() }));
            Some(p)
        } else {
            None
        };
        if replay {
            notes.set("replayed", true);
        }
        // The Battle as it was when the preview was asked: before any picks.
        let mut at = self.current().battle;
        at.picks = [None; 3];
        let how = if self.given.is_some() { "given" } else if played_known { "played" } else if known.is_some() { "repeated" } else { "unknown" };
        if known.is_some() || replay {
            self.answered = Some(Answered { battle: at, seq: -1, kind: AskKind::Preview, action: None, picks: known.clone(), how });
        }
        match known {
            Some(p) => {
                let mut o = Picks { picks: p }.to_json();
                if notes.as_obj().map_or(false, |x| !x.is_empty()) {
                    o.set("notes", notes);
                }
                Step::Reply(o)
            }
            // Replayed with the picks unknown: no Player is asked, and the picks come from the entries in
            // the log (contracts/LIVE.md section 5, rule 32).
            None if replay => {
                let mut o = Json::obj();
                o.set("replayed", true);
                Step::Reply(o)
            }
            None => {
                self.open = Some(Open { seq: -1, kind: AskKind::Preview });
                Step::Ask(Open { seq: -1, kind: AskKind::Preview })
            }
        }
    }

    /// Handles an `events` message that could not be read as a whole: the events that read are applied,
    /// and the reply lists the others under `dropped` with their index and the reason.
    fn events_lenient(&mut self, j: &Json, e: &str) -> Step {
        let evs = j.get("events").and_then(|x| x.as_arr()).cloned();
        let Some(evs) = evs else {
            self.note(format!("events: {}", e));
            return error("events", e);
        };
        let mut good = vec![];
        let mut bad = vec![];
        for (i, ev) in evs.iter().enumerate() {
            match Event::from_json(ev) {
                Ok(x) => good.push(x),
                Err(e2) => {
                    self.note(format!("event {}: {}", i, e2));
                    bad.push((i, e2));
                }
            }
        }
        // The fallback is applied if it reads; otherwise it is listed as dropped, without an index.
        let fallback = match Fallback::list(j.get("fallback").filter(|f| !f.is_null())) {
            Ok(x) => x,
            Err(e3) => {
                bad.push((usize::MAX, format!("fallback: {}", e3)));
                None
            }
        };
        if good.iter().any(|e| matches!(e, Event::End { .. })) {
            self.ended = true;
        }
        let v = j.get("v").and_then(|x| x.as_str()).unwrap_or(CONTRACT_VERSION).to_string();
        let m = Message { v, battle: self.tag.clone().unwrap_or_default(), body: Body::Events { events: good, fallback } };
        self.apply(&Input::Msg(m));
        let mut o = Json::obj();
        o.set("error", if bad.is_empty() { e.to_string() } else { format!("{} event(s) could not be read; the others were applied", bad.len()) });
        o.set("type", "events");
        o.set(
            "dropped",
            bad.iter()
                .map(|(i, w)| {
                    let mut x = Json::obj();
                    if *i != usize::MAX {
                        x.set("index", *i as i64);
                    }
                    x.set("why", w.as_str());
                    x
                })
                .collect::<Vec<_>>(),
        );
        Step::Reply(o)
    }

    /// Handles `decision_request`. A request older than the latest `seq` is answered with a stale error
    /// and not applied. A replayed request is answered with what the game took, else with this session's
    /// earlier answer, else recorded as unknown. A request seen before (the same `seq`, or a retry) gets
    /// the earlier order again while that order is still legal. Otherwise the Player is asked.
    #[allow(clippy::too_many_arguments)]
    fn request(&mut self, msg: &Message, seq: i64, kind: ReqKind, refused: bool, retry: bool, offer: Option<&Json>, r: Replay) -> Step {
        if let Some(h) = self.high_seq {
            if seq < h {
                // An older request: the controller ignores answers to it, so nothing is applied.
                self.note(format!("stale seq {} after {}", seq, h));
                let mut o = Json::obj();
                o.set("seq", seq);
                o.set("error", format!("stale seq {} (latest {})", seq, h));
                if let Some((a, _)) = self.answers.get(&seq) {
                    o.set("order", a.to_json());
                }
                return Step::Reply(o);
            }
        }
        let same = self.open.map_or(false, |o| o.seq == seq);
        self.high_seq = Some(seq);
        self.offer_barred.clear();
        let ask = if kind == ReqKind::Replace { AskKind::Replace } else { AskKind::Turn };
        self.apply(&Input::Msg(msg.clone()));
        self.open = Some(Open { seq, kind: ask });
        if let Some(so) = offer {
            self.check_offer(so);
        }
        if r.replay {
            // A request sent again after a restart: the Player is not asked. The answer is what the game
            // took, else what this session answered before, else unknown.
            let held = self.answers.get(&seq).cloned();
            let known = match (r.played, held) {
                (Some(o), held) => {
                    if let Some((a, _)) = held.filter(|(a, _)| *a != o) {
                        self.note(format!("seq {}: played {:?}, CG had answered {:?}", seq, o, a));
                    }
                    Some((o, "played".to_string(), false))
                }
                (None, Some((o, player))) => Some((o, player, true)),
                (None, None) => None,
            };
            if let Some((o, player, repeated)) = known {
                let l = legal(&self.current().battle, kind);
                let at = (0..N_ACTIONS).find(|&a| order_for(&self.current().battle, &l, a).as_ref() == Some(&o));
                let how = if repeated { "repeated" } else { "played" };
                self.answered = Some(Answered { battle: self.current().battle, seq, kind: ask, action: at, picks: None, how });
                if at.is_none() {
                    self.note(format!("seq {}: replayed {:?} is outside the legal set", seq, o));
                }
                let mut extra = vec![("replayed", Json::from(true))];
                if repeated {
                    extra.push(("repeated", Json::from(true)));
                }
                let reply = self.send(seq, o, at, &l, &player, extra);
                self.open = None;
                return Step::Reply(reply);
            }
            // The answer is unknown: it is recorded like a fallback without an order (contracts/LIVE.md
            // section 5, rule 31).
            self.answered = Some(Answered { battle: self.current().battle, seq, kind: ask, action: None, picks: None, how: "unknown" });
            let f = Fallback { seq: Some(seq), order: None, reason: Some("replayed".into()), picks: None };
            let m = Message { v: CONTRACT_VERSION.into(), battle: msg.battle.clone(), body: Body::Events { events: vec![], fallback: Some(vec![f]) } };
            self.apply(&Input::Msg(m));
            self.last_order = None;
            self.open = None;
            let mut o = Json::obj();
            o.set("seq", seq);
            o.set("replayed", true);
            return Step::Reply(o);
        }
        if !refused {
            // The same request again (a repeated send or a retry): the earlier order is sent again.
            let again = self.answers.get(&seq).cloned().or_else(|| if retry || same { self.last_order.clone() } else { None });
            if let Some((o, player)) = again {
                let l = legal(&self.current().battle, kind);
                let at = (0..N_ACTIONS).find(|&a| order_for(&self.current().battle, &l, a).as_ref() == Some(&o));
                if at.is_some() {
                    self.answered = Some(Answered { battle: self.current().battle, seq, kind: ask, action: at, picks: None, how: "repeated" });
                    return Step::Reply(self.send(seq, o, at, &l, &player, vec![("repeated", Json::from(true))]));
                }
                self.note(format!("seq {}: the earlier order {:?} is outside the legal set: asked again", seq, o));
            }
        }
        Step::Ask(Open { seq, kind: ask })
    }

    /// Notes where the `screen_offer` list of the game's screen disagrees with the legal set. The list is
    /// never used to choose. A move barred by a restriction the move list does not show goes to
    /// `offer_barred` instead of the notes.
    fn check_offer(&mut self, so: &Json) {
        let Some(o) = self.open else { return };
        let b = &self.current().battle;
        let l = legal(b, o.kind.req());
        let legal_moves: Vec<String> = (0..4).filter_map(|a| order_for(b, &l, a)).filter_map(|x| if let Order::Move { mv, .. } = x { Some(mv) } else { None }).collect();
        let legal_mons: Vec<String> = (8..N_ACTIONS).filter_map(|a| order_for(b, &l, a)).filter_map(|x| if let Order::Switch { mon } = x { Some(mon) } else { None }).collect();
        let mut out = vec![];
        let mut barred = vec![];
        if let Some(ms) = so.get("moves").and_then(|x| x.as_arr()) {
            for m in ms.iter().filter_map(|x| x.as_str()) {
                if !legal_moves.iter().any(|x| x == m) {
                    // Disable, Encore, Taunt, Torment, Imprison and a Choice lock are not shown on the
                    // move list.
                    let why = if o.kind == AskKind::Turn { MoveId::from_id(m).and_then(|mv| unshown_restriction(b, mv)) } else { None };
                    match why {
                        Some(r) => barred.push((m.to_string(), r)),
                        None => out.push(format!("screen_offer move {} not in the legal set", m)),
                    }
                }
            }
        }
        self.offer_barred = barred;
        for k in ["switches", "mons"] {
            if let Some(ms) = so.get(k).and_then(|x| x.as_arr()) {
                for m in ms.iter().filter_map(|x| x.as_str()) {
                    if !legal_mons.iter().any(|x| x == m) {
                        out.push(format!("screen_offer switch {} not in the legal set", m));
                    }
                }
            }
        }
        for w in out {
            self.note(w);
        }
    }

    /// Applies `order` as our choice, records it as the answer to `seq` and builds the reply. The
    /// reply's notes hold the action, the legal set, the Player's name, the request kind, the turn and
    /// the entries of `extra`.
    fn send(&mut self, seq: i64, order: Order, action: Option<usize>, l: &Legal, player: &str, extra: Vec<(&str, Json)>) -> Json {
        self.apply(&Input::Order(order.clone()));
        self.answers.insert(seq, (order.clone(), player.to_string()));
        self.last_order = Some((order.clone(), player.to_string()));
        let mut notes = Json::obj();
        match action {
            Some(a) => notes.set("action", a as i64),
            None => notes.set("action", Json::Null),
        }
        notes.set("legal", actions(l).into_iter().map(|a| Json::from(a as i64)).collect::<Vec<_>>());
        notes.set("player", player);
        notes.set("kind", self.open.map_or("turn", |o| o.kind.req().id()));
        notes.set("turn", self.current().battle.turn as i64);
        if let Some(s) = &self.screen {
            notes.set("screen_messages", s.taken as i64);
        }
        if !self.offer_barred.is_empty() {
            let b: Vec<Json> = self
                .offer_barred
                .iter()
                .map(|(m, r)| {
                    let mut x = Json::obj();
                    x.set("move", m.as_str());
                    x.set("by", *r);
                    x
                })
                .collect();
            notes.set("screen_offer_barred", b);
        }
        for (k, v) in extra {
            notes.set(k, v);
        }
        Answer { seq, order, notes: Some(notes) }.to_json()
    }

    /// Returns the reply for the open turn or replace request, given the Player's action (0..=10) and
    /// the Player's name. An action outside the legal set is replaced by the first legal one; with none
    /// legal, a last-resort order is sent. With no such request open, the result is an error object.
    pub fn answer(&mut self, action: i64, player: &str) -> Json {
        let Some(open) = self.open.filter(|o| o.kind != AskKind::Preview) else {
            self.note("answer with no open request");
            let mut o = Json::obj();
            o.set("error", "no open decision request");
            return o;
        };
        let b = &self.current().battle;
        let l = legal(b, open.kind.req());
        let ok = action >= 0 && (action as usize) < N_ACTIONS && l.mask[action as usize];
        let a = if ok {
            Some(action as usize)
        } else {
            let first = (0..N_ACTIONS).find(|&a| l.mask[a]);
            if first.is_some() {
                self.note(format!("seq {}: {} chose {} outside the legal set", open.seq, player, action));
            }
            first
        };
        match a.and_then(|a| order_for(&self.current().battle, &l, a).map(|o| (a, o))) {
            Some((a, o)) => {
                let extra = if ok { vec![] } else { vec![("replaced", Json::from(format!("{} chose {}", player, action)))] };
                self.send(open.seq, o, Some(a), &l, player, extra)
            }
            None => {
                let (o, why) = self.last_resort(open.kind);
                self.note(format!("seq {}: no legal action ({})", open.seq, why));
                self.send(open.seq, o, None, &l, player, vec![("last_resort", Json::from(true)), ("why", Json::from(why))])
            }
        }
    }

    /// Returns an order for a request at which the Battle allows nothing, with the reason as text. For a
    /// replacement, or with no Pokémon on the field, it is a switch: to a picked Pokémon not known to
    /// have fainted other than the active one, else to the active one, else to any picked Pokémon.
    /// Otherwise it is the active Pokémon's first move, else Struggle.
    fn last_resort(&self, kind: AskKind) -> (Order, String) {
        let b = &self.current().battle;
        let own = b.side(Side::Own);
        let active = own.active.slot.filter(|_| !own.active.out);
        let mon = |p: u8| own.team[p as usize].species.map(|s| Order::Switch { mon: s.id().to_string() });
        let alive: Vec<u8> = b.picks.iter().flatten().copied().filter(|&p| !own.team[p as usize].fainted).collect();
        if kind == AskKind::Replace || active.is_none() {
            if let Some(o) = alive.iter().copied().filter(|&p| Some(p) != own.active.slot).find_map(mon) {
                return (o, "switch to a Pokémon the Battle shows refused".into());
            }
            if let Some(o) = alive.iter().copied().find_map(mon) {
                return (o, "switch to the Pokémon the Battle holds as active".into());
            }
            if let Some(o) = b.picks.iter().flatten().copied().find_map(mon) {
                return (o, "switch to a Pokémon the Battle holds as fainted".into());
            }
        }
        if let Some(w) = b.active(Side::Own) {
            if let Some(m) = b.mon(w).moves.iter().flatten().next() {
                return (Order::Move { mv: m.id().to_string(), mega: false }, "the active Pokémon's first move".into());
            }
        }
        (Order::Move { mv: "struggle".into(), mega: false }, "nothing known: struggle".into())
    }

    /// Returns the reply to the open team preview, given the Player's three indices into `own_team`, lead
    /// first, and the Player's name. Picks that are not three distinct indices of the team are replaced
    /// by the first three.
    pub fn answer_picks(&mut self, picks: &[i64], player: &str) -> Json {
        if self.open.map(|o| o.kind) != Some(AskKind::Preview) {
            self.note("picks with no open preview request");
        }
        let n = self.current().battle.n_own.max(1) as i64;
        let mut p: Vec<u8> = picks.iter().filter(|&&x| (0..n).contains(&x)).map(|&x| x as u8).collect();
        let distinct = p.len() == 3 && p[0] != p[1] && p[0] != p[2] && p[1] != p[2];
        if !distinct || picks.len() != 3 {
            self.note(format!("{} gave picks {:?}: replaced by the first three", player, picks));
            p = (0..n.min(3) as u8).collect();
        }
        self.apply(&Input::Picks(Picks { picks: p.clone() }));
        self.picks = Some(p.clone());
        self.open = None;
        Picks { picks: p }.to_json()
    }
}
