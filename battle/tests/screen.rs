//! Tests of the `screen_messages` message (contracts/LIVE.md, section 2). Battle messages read on screen
//! before a replacement build a provisional copy of the Battle, and that copy answers the replace
//! request. The turn's log rows, which arrive after the answer, drop the copy, and the Battle is then
//! built exactly as it would be without the messages.

mod common;
use battle::json::Json;
use battle::live::{AskKind, Open, Session, Step};
use battle::*;
use common::*;

/// Our six sets; Azumarill leads and Steelix is its replacement in every test.
fn own_team() -> Vec<SetMsg> {
    vec![
        set("azumarill", Some("sitrusberry"), "hugepower", ["playrough", "aquajet", "bellydrum", "liquidation"], 207),
        set("steelix", Some("leftovers"), "sturdy", ["heavyslam", "earthquake", "stealthrock", "roar"], 182),
        set("charizard", Some("leftovers"), "blaze", ["flamethrower", "airslash", "roost", "weatherball"], 153),
        set("gholdengo", Some("choicescarf"), "goodasgold", ["makeitrain", "shadowball", "nastyplot", "recover"], 162),
        set("garchomp", Some("garchompitez"), "roughskin", ["earthquake", "outrage", "swordsdance", "fakeout"], 183),
        set("primarina", Some("leftovers"), "torrent", ["moonblast", "hypervoice", "hyperbeam", "solarbeam"], 155),
    ]
}

/// A message with `body`, as the JSON text a session reads.
fn m(body: Body) -> String {
    msg(body).to_json().to_string()
}

/// Parses JSON event rows.
fn evs(list: &[&str]) -> Vec<Event> {
    list.iter().map(|j| Event::from_json(&Json::parse(j).unwrap()).unwrap()).collect()
}

/// An `events` message (log rows) holding `list`.
fn events(list: &[&str]) -> String {
    m(Body::Events { events: evs(list), fallback: None })
}

/// A `screen_messages` message of `turn` holding `list`.
fn screen(turn: u32, list: &[&str]) -> String {
    m(Body::ScreenMessages { turn, events: evs(list) })
}

/// A `decision_request` message with sequence number `seq`.
fn request(seq: i64, kind: ReqKind) -> String {
    m(Body::DecisionRequest { seq, kind, deadline_ms: None, refused: None, retry: false, screen_offer: None })
}

/// The rows that open the battle: turn 1 and both leads.
const START: &[&str] = &[r#"{"k":"turn","n":1}"#, r#"{"k":"enter","side":"opp","mon":"golisopod"}"#, r#"{"k":"enter","side":"own","mon":"azumarill"}"#];

/// The screen messages of the worked example: Azumarill uses Play Rough and Golisopod's Gunk Shot knocks
/// it out. The messages report this before the replacement is chosen.
const SHOWN: &[&str] = &[
    r#"{"k":"move","side":"own","mon":"azumarill","move":"playrough"}"#,
    r#"{"k":"move","side":"opp","mon":"golisopod","move":"gunkshot"}"#,
    r#"{"k":"result","how":"super"}"#,
    r#"{"k":"faint","side":"own","mon":"azumarill"}"#,
];
/// The log rows of the same turn, which arrive after the replace request is answered.
const ROWS: &[&str] = &[
    r#"{"k":"move","side":"own","mon":"azumarill","move":"playrough"}"#,
    r#"{"k":"hp","side":"opp","mon":"golisopod","dir":"lost","before_pct":100,"after_pct":56}"#,
    r#"{"k":"move","side":"opp","mon":"golisopod","move":"gunkshot"}"#,
    r#"{"k":"result","how":"super"}"#,
    r#"{"k":"hp","side":"own","mon":"azumarill","dir":"lost","before":207,"after":0}"#,
    r#"{"k":"faint","side":"own","mon":"azumarill"}"#,
    r#"{"k":"enter","side":"own","mon":"steelix"}"#,
    r#"{"k":"turn","n":2}"#,
];

/// A session taken through the preview, the leads and our turn 1 choice.
fn opened(team: Vec<SetMsg>) -> Session {
    let mut s = Session::new();
    let preview = ["golisopod", "garchomp", "gengar", "corviknight", "rotomwash", "dragonite"].iter().map(|x| Some(x.to_string())).collect();
    assert_eq!(s.handle_text(&m(Body::BattleStart { own_team: team, opp_preview: preview })), Step::None);
    assert_eq!(s.handle_text(&m(Body::PreviewRequest { deadline_ms: None })), Step::Ask(Open { seq: -1, kind: AskKind::Preview }));
    s.answer_picks(&[0, 1, 2], "t");
    s.handle_text(&events(START));
    // Turn 1: we choose Play Rough (action 0).
    assert_eq!(s.handle_text(&request(1, ReqKind::Turn)), Step::Ask(Open { seq: 1, kind: AskKind::Turn }));
    s.answer(0, "t");
    s
}

/// Plays turn 1 with or without the screen messages, then answers the replace request with Steelix
/// (switch action 9). Returns the session and the reply.
fn turn_one(with_screen: bool) -> (Session, Json) {
    let mut s = opened(own_team());
    if with_screen {
        assert_eq!(s.handle_text(&screen(1, SHOWN)), Step::None);
    }
    assert_eq!(s.handle_text(&request(2, ReqKind::Replace)), Step::Ask(Open { seq: 2, kind: AskKind::Replace }));
    let a = s.answer(9, "t");
    (s, a)
}

/// The `notes` object of a reply.
fn notes_of(j: &Json) -> Json {
    j.get("notes").cloned().unwrap()
}

/// The worked example: the reply is the same with and without the screen messages, the copy alone
/// holds what the messages showed, and after the log rows the two sessions are equal.
#[test]
fn the_example_end_to_end() {
    let (mut s, a) = turn_one(true);
    let (mut base, b) = turn_one(false);
    assert_eq!(a.get("order"), b.get("order"));
    assert_eq!(Order::from_json(a.get("order").unwrap()).unwrap(), Order::Switch { mon: "steelix".into() });
    // The answer came from the copy: Azumarill has fainted, Gunk Shot is revealed, and the legal set is
    // the two Pokemon left.
    assert_eq!(notes_of(&a).get("screen_messages").and_then(|x| x.as_i64()), Some(4));
    assert!(notes_of(&b).get("screen_messages").is_none());
    let shown = s.battle();
    assert!(shown.sides[0].team[0].fainted && shown.sides[0].team[0].hp == 0.0);
    assert!(shown.sides[1].team[0].moves.contains(&cg_engine::sim::data::MoveId::from_id("gunkshot")));
    assert_eq!(shown.sides[1].now.eff, Some(Eff::Super));
    // The Battle itself took none of the messages.
    assert!(!s.builder.battle.sides[0].team[0].fainted);
    assert_eq!(s.builder.battle, base.builder.battle);
    // The rows after the answer drop the copy; the Battle equals the one built without the messages.
    s.handle_text(&events(ROWS));
    base.handle_text(&events(ROWS));
    assert!(s.screen.is_none());
    assert_eq!(s.battle(), base.battle());
    assert_eq!(s.builder, base.builder);
    assert_eq!(s.handle_text(&request(3, ReqKind::Turn)), base.handle_text(&request(3, ReqKind::Turn)));
    assert_eq!(s.builder.battle, base.builder.battle);
    assert!(s.builder.anomalies.is_empty() && s.notes.is_empty(), "{:?} {:?}", s.builder.anomalies, s.notes);
    assert!(base.builder.anomalies.is_empty());
}

#[test]
fn the_copy_is_dropped_by_a_row_of_the_turn_or_the_next_turn() {
    // The first log row of turn 1 alone drops the copy.
    let (mut s, _) = turn_one(true);
    assert!(s.screen.is_some());
    s.handle_text(&events(&ROWS[..1]));
    assert!(s.screen.is_none());
    assert_eq!(s.battle(), &s.builder.battle);
    // So does the `turn` event of turn 2 when the rows of turn 1 were never read.
    let (mut s, _) = turn_one(true);
    let (mut base, _) = turn_one(false);
    s.handle_text(&events(&[r#"{"k":"turn","n":2}"#]));
    base.handle_text(&events(&[r#"{"k":"turn","n":2}"#]));
    assert!(s.screen.is_none());
    assert_eq!(s.builder, base.builder);
    // A refusal (from the replacement screen) or a fallback without rows keeps the copy, and applies to
    // both the copy and the Battle.
    let (mut s, _) = turn_one(true);
    let f = r#"{"v":"0.10","battle":"b-test","type":"events","events":[{"k":"refused","order":{"kind":"switch","mon":"steelix"}}]}"#;
    s.handle_text(f);
    assert!(s.screen.is_some());
    assert_eq!(s.battle().refused, s.builder.battle.refused);
    assert!(s.battle().refused[9]);
    // A later message of the same turn replaces the earlier one.
    let mut s = opened(own_team());
    s.handle_text(&screen(1, &SHOWN[..1]));
    assert_eq!(s.screen.as_ref().unwrap().taken, 1);
    s.handle_text(&screen(1, SHOWN));
    assert_eq!(s.screen.as_ref().unwrap().taken, 4);
    assert!(s.battle().sides[0].team[0].fainted);
}

/// An event that conflicts with the Battle is skipped and recorded as an anomaly; the rest are taken.
#[test]
fn a_conflicting_message_is_left_out_and_reported() {
    let mut s = opened(own_team());
    let before = s.builder.clone();
    s.handle_text(&screen(
        1,
        &[
            SHOWN[0],
            // Three conflicts: Garchomp has not come in, Steelix is not on the field, and a `turn`
            // event is not a battle message.
            r#"{"k":"faint","side":"opp","mon":"garchomp"}"#,
            r#"{"k":"move","side":"own","mon":"steelix","move":"heavyslam"}"#,
            r#"{"k":"turn","n":2}"#,
            SHOWN[1],
        ],
    ));
    let sc = s.screen.as_ref().unwrap();
    assert_eq!(sc.taken, 2);
    let what: Vec<&str> = s.builder.anomalies.iter().map(|a| a.what.as_str()).collect();
    assert_eq!(what.len(), 3, "{:?}", what);
    assert!(what[0].contains("garchomp is not on the field"), "{:?}", what);
    assert!(what[1].contains("steelix is not active"), "{:?}", what);
    assert!(what[2].contains("turn is not a battle message"), "{:?}", what);
    // The Battle holds none of it, its anomaly counter included.
    assert_eq!(s.builder.battle, before.battle);
    assert!(!s.battle().sides[1].team[1].fainted);
    // A message for another turn is ignored and reported.
    let mut s = opened(own_team());
    s.handle_text(&screen(3, SHOWN));
    assert!(s.screen.is_none());
    assert!(s.builder.anomalies[0].what.contains("turn 3"), "{:?}", s.builder.anomalies);
}

/// A restart that replays the same messages rebuilds the same copy and the same anomalies.
#[test]
fn a_restart_replays_them_with_the_same_result() {
    let preview: Vec<Option<String>> = ["golisopod", "garchomp", "gengar", "corviknight", "rotomwash", "dragonite"].iter().map(|x| Some(x.to_string())).collect();
    let start = msg(Body::BattleStart { own_team: own_team(), opp_preview: preview }).to_json();
    let replayed = |seq: i64, kind: &str, played: &str| format!(r#"{{"v":"0.10","battle":"b-test","type":"decision_request","seq":{},"kind":"{}","replay":true,"played":{}}}"#, seq, kind, played);
    let (mut s, _) = turn_one(true);
    s.handle_text(&screen(1, &[SHOWN[0], r#"{"k":"faint","side":"opp","mon":"garchomp"}"#]));
    s.handle_text(&screen(1, SHOWN));
    let shown = *s.battle();
    let anomalies = s.builder.anomalies.clone();
    // The restart: the same messages in their places, with each answered request marked `replay` and
    // carrying what was played.
    let mut st = start.clone();
    st.set("picks", vec![Json::from(0i64), Json::from(1i64), Json::from(2i64)]);
    s.handle_text(&st.to_string());
    s.handle_text(&m(Body::PreviewRequest { deadline_ms: None }));
    s.handle_text(&events(START));
    s.handle_text(&replayed(1, "turn", r#"{"kind":"move","move":"playrough"}"#));
    s.handle_text(&screen(1, SHOWN));
    s.handle_text(&replayed(2, "replace", r#"{"kind":"switch","mon":"steelix"}"#));
    s.handle_text(&screen(1, &[SHOWN[0], r#"{"k":"faint","side":"opp","mon":"garchomp"}"#]));
    s.handle_text(&screen(1, SHOWN));
    assert_eq!(s.restarts, 1);
    assert_eq!(s.battle(), &shown);
    assert_eq!(s.builder.anomalies, anomalies);
    assert!(s.notes.is_empty(), "{:?}", s.notes);
    s.handle_text(&events(ROWS));
    let (mut base, _) = turn_one(false);
    base.handle_text(&events(ROWS));
    assert_eq!(s.builder.battle, base.builder.battle);
}
