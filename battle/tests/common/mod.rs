//! Shared fixtures for the `battle` integration tests: a fixed own team and opposing preview, a
//! `Builder` wrapper that is fed one JSON event at a time, and helpers that format common event
//! rows.
#![allow(dead_code)]

use battle::*;

/// Builds an own-team set with no nature and no stat points. `hp` is the maximum HP; the other five
/// stats are 100.
pub fn set(species: &str, item: Option<&str>, ability: &str, moves: [&str; 4], hp: i32) -> SetMsg {
    SetMsg {
        species: species.into(),
        item: item.map(Into::into),
        ability: ability.into(),
        moves: moves.iter().map(|m| m.to_string()).collect(),
        nature: None,
        points: None,
        stats: [hp, 100, 100, 100, 100, 100],
    }
}

/// Returns the own team, in team-select order, that most tests use.
pub fn team() -> Vec<SetMsg> {
    vec![
        set("gholdengo", Some("choicescarf"), "goodasgold", ["makeitrain", "shadowball", "nastyplot", "recover"], 162),
        set("garchomp", Some("garchompitez"), "roughskin", ["earthquake", "outrage", "swordsdance", "fakeout"], 183),
        set("golisopod", Some("golisopite"), "emergencyexit", ["firstimpression", "liquidation", "knockoff", "uturn"], 150),
        set("primarina", Some("leftovers"), "torrent", ["moonblast", "hypervoice", "hyperbeam", "solarbeam"], 155),
        set("mamoswine", Some("shedshell"), "thickfat", ["earthquake", "iceshard", "gigatonhammer", "rest"], 185),
        set("cinderace", Some("leppaberry"), "blaze", ["pyroball", "uturn", "sleeptalk", "protect"], 155),
    ]
}

/// Returns the opposing team preview: six species ids, all readable.
pub fn preview() -> Vec<Option<String>> {
    ["garchomp", "gengar", "corviknight", "rotomwash", "dragonite", "ditto"].iter().map(|s| Some(s.to_string())).collect()
}

/// Wraps `body` in a message of the current contract version for the battle id `b-test`.
pub fn msg(body: Body) -> Message {
    Message { v: CONTRACT_VERSION.into(), battle: "b-test".into(), body }
}

/// A `Builder` together with the record of every input applied to it, so that a test can also check
/// `Builder::rebuild` against the same inputs.
pub struct T {
    /// The builder under test.
    pub b: Builder,
    /// Every input applied so far, in order.
    pub rec: Vec<Input>,
}

impl T {
    /// Starts a battle with `team()`: `battle_start`, the picks (team-select indices), then each
    /// lead entering.
    pub fn with_picks(picks: [u8; 3], own_lead: &str, opp_lead: &str) -> T {
        T::from_team(team(), picks, own_lead, opp_lead)
    }
    /// Starts a battle with `own_team` against `preview()`: `battle_start`, the picks (team-select
    /// indices), then our lead and theirs entering.
    pub fn from_team(own_team: Vec<SetMsg>, picks: [u8; 3], own_lead: &str, opp_lead: &str) -> T {
        let mut t = T { b: Builder::new(), rec: vec![] };
        t.input(Input::Msg(msg(Body::BattleStart { own_team, opp_preview: preview() })));
        t.input(Input::Picks(Picks { picks: picks.to_vec() }));
        t.e(&format!(r#"{{"k":"enter","side":"own","mon":"{}"}}"#, own_lead));
        t.e(&format!(r#"{{"k":"enter","side":"opp","mon":"{}"}}"#, opp_lead));
        t
    }
    /// Starts a battle with `team()` and `own_lead` in front; the two lowest remaining team-select
    /// indices fill the other picks. A name that is not one of the first five team members leads
    /// with the sixth.
    pub fn new(own_lead: &str, opp_lead: &str) -> T {
        let picks = match own_lead {
            "gholdengo" => [0, 1, 2],
            "garchomp" => [1, 0, 2],
            "golisopod" => [2, 0, 1],
            "primarina" => [3, 0, 1],
            "mamoswine" => [4, 0, 1],
            _ => [5, 0, 1],
        };
        T::with_picks(picks, own_lead, opp_lead)
    }
    /// Applies one input to the builder and records it.
    pub fn input(&mut self, i: Input) {
        self.b.apply(&i);
        self.rec.push(i);
    }
    /// Applies one event, given as JSON text, in its own `events` message. Panics if the text is
    /// not a valid event.
    pub fn e(&mut self, json: &str) {
        let ev = Event::from_json(&json::Json::parse(json).expect("json")).expect("event");
        self.input(Input::Msg(msg(Body::Events { events: vec![ev], fallback: None })));
    }
    /// Applies each event of `list` with `e`, in order.
    pub fn es(&mut self, list: &[&str]) {
        for j in list {
            self.e(j);
        }
    }
    /// Applies a `turn` event for turn `n`.
    pub fn turn(&mut self, n: u32) {
        self.e(&format!(r#"{{"k":"turn","n":{}}}"#, n));
    }
    /// Returns the Battle built so far.
    pub fn bt(&self) -> &Battle {
        &self.b.battle
    }
    /// Returns the legal orders for a turn request in the current Battle.
    pub fn legal(&self) -> Legal {
        legal(&self.b.battle, ReqKind::Turn)
    }
    /// Returns the text of every anomaly the builder has recorded.
    pub fn anomalies(&self) -> Vec<String> {
        self.b.anomalies.iter().map(|a| a.what.clone()).collect()
    }
    /// Asserts that the builder has recorded no anomaly.
    pub fn assert_clean(&self) {
        assert!(self.b.anomalies.is_empty(), "anomalies: {:?}", self.anomalies());
    }
    /// Returns our Pokemon at team-select index `slot`.
    pub fn own(&self, slot: u8) -> &MonState {
        self.bt().mon(Who { side: Side::Own, slot })
    }
    /// Returns the opposing Pokemon at preview index `slot`.
    pub fn opp(&self, slot: u8) -> &MonState {
        self.bt().mon(Who { side: Side::Opp, slot })
    }
    /// Returns the state of our active position.
    pub fn own_active(&self) -> &Active {
        &self.bt().side(Side::Own).active
    }
    /// Returns the state of the opposing active position.
    pub fn opp_active(&self) -> &Active {
        &self.bt().side(Side::Opp).active
    }
}

/// Formats a `move` event.
pub fn mv(side: &str, mon: &str, m: &str) -> String {
    format!(r#"{{"k":"move","side":"{}","mon":"{}","move":"{}"}}"#, side, mon, m)
}
/// Formats an `hp` event for our side, in HP points. The direction follows from `before` and
/// `after`.
pub fn hp_own(mon: &str, before: i32, after: i32) -> String {
    let dir = if after < before { "lost" } else { "restored" };
    format!(r#"{{"k":"hp","side":"own","mon":"{}","dir":"{}","before":{},"after":{}}}"#, mon, dir, before, after)
}
/// Formats an `hp` event for the opposing side, in percent. The direction follows from `before` and
/// `after`.
pub fn hp_opp(mon: &str, before: i32, after: i32) -> String {
    let dir = if after < before { "lost" } else { "restored" };
    format!(r#"{{"k":"hp","side":"opp","mon":"{}","dir":"{}","before_pct":{},"after_pct":{}}}"#, mon, dir, before, after)
}
/// Formats a `volatile` event that starts `effect` on `mon`.
pub fn vol(side: &str, mon: &str, effect: &str) -> String {
    format!(r#"{{"k":"volatile","side":"{}","mon":"{}","effect":"{}"}}"#, side, mon, effect)
}
