//! The doubles live message layer: `live_spec`, the controller's messages (every type, every error code, the
//! order grammar, the fallback forms, fields the contract does not name) and the shape of CG's replies, a cut
//! battle's included. Battles and teams are made up.

use battle::json::Json;
use env::doubles::live::message::{four_picks, is_header, line_kind, parse_text, Body, Code, Fallback, Gender, Kind, Known, Order, Outcome, Tables, Target, TargetSide, When};
use env::doubles::live::reply::{check_order, check_reply, check_reply_text, shape_of, ReplyKind};
use env::doubles::live::spec::{self, kid, live_spec, Kid, CONTRACT, ERRORS, SHAPES, TYPES};
use env::ruleset::{Ruleset, DEFAULT_DOUBLES};

fn set(species: &str, moves: &str) -> String {
    format!(
        r#"{{"species":"{}","item":"sitrusberry","ability":"intimidate","moves":[{}],"nature":"adamant","points":{{"hp":2,"atk":32,"def":0,"spa":0,"spd":0,"spe":32}},"stats":{{"hp":160,"atk":150,"def":100,"spa":80,"spd":90,"spe":140}}}}"#,
        species, moves
    )
}

const SPECIES: [&str; 6] = ["incineroar", "rillaboom", "garchomp", "gengar", "kingambit", "whimsicott"];

fn team() -> String {
    let sets: Vec<String> = SPECIES.iter().map(|s| set(s, r#""protect","fakeout""#)).collect();
    format!("[{}]", sets.join(","))
}

fn start(extra: &str) -> String {
    format!(r#"{{"v":"0.1","battle":"b-1","type":"battle_start","seat":1,"own_team":{},"opp_preview":["glimmora","excadrill","corviknight","sinistcha","arcaninehisui","ninetalesalola"]{}}}"#, team(), extra)
}

fn code(text: &str) -> (Code, String) {
    let e = parse_text(text, &Tables).expect_err(text);
    (e.code, e.message)
}

fn ok(text: &str) -> Body {
    parse_text(text, &Tables).unwrap_or_else(|e| panic!("{:?} for {}", e, text)).body
}

#[test]
fn live_spec_lists_the_contract() {
    let s = live_spec();
    assert_eq!(s.contract, "0.1");
    assert_eq!(s.types.len(), 6);
    assert_eq!(s.errors.len(), 9);
    assert_eq!(s.unsupported, &["events", "screen_messages"]);
    assert_eq!(s.hash(), live_spec().hash());
    let j = s.to_json();
    assert_eq!(j.get("hash").and_then(|h| h.as_str()).map(str::len), Some(16));
    assert_eq!(j.get("types").and_then(|t| t.as_arr()).map(Vec::len), Some(6));
    for (i, c) in Code::ALL.iter().enumerate() {
        assert_eq!(c.id(), ERRORS[i]);
        assert_eq!(Code::from_id(ERRORS[i]), Some(*c));
    }
    // every message type has a shape; every shape a field holds exists; no field twice in a shape
    for t in TYPES {
        assert!(spec::shape(t).is_some(), "{}", t);
    }
    for sh in SHAPES {
        for (i, (f, k)) in sh.fields.iter().enumerate() {
            assert!(!sh.fields[..i].iter().any(|x| x.0 == *f), "{}.{} twice", sh.name, f);
            if let Kid::Obj(x) | Kid::List(x) | Kid::OneOrList(x) = k {
                assert!(spec::shape(x).is_some(), "{}.{} holds {}", sh.name, f, x);
            }
        }
    }
    assert_eq!(kid("decision_request", "offer"), Some(Kid::Obj("offer")));
    assert_eq!(kid("decision_request", "order"), None);
}

#[test]
fn every_message_type_reads() {
    match ok(&start(r#","picks":[3,0,1,4]"#)) {
        Body::BattleStart { seat, own_team, opp_preview, picks, picks_ignored } => {
            assert_eq!(seat, 1);
            assert_eq!(own_team.len(), 6);
            assert!(own_team.iter().all(|s| s.full()));
            assert_eq!(opp_preview[0].as_deref(), Some("glimmora"));
            assert_eq!(picks, Some([3, 0, 1, 4]));
            assert!(!picks_ignored);
        }
        b => panic!("{:?}", b),
    }
    match ok(r#"{"v":"0.1","battle":"b-1","type":"preview_request","deadline_ms":45000}"#) {
        Body::PreviewRequest { deadline_ms: Some(45000), replay: false, played: None } => {}
        b => panic!("{:?}", b),
    }
    match ok(r#"{"v":"0.1","battle":"b-1","type":"preview_request","replay":true,"played":{"picks":[0,1,2,3]}}"#) {
        Body::PreviewRequest { replay: true, played: Some([0, 1, 2, 3]), .. } => {}
        b => panic!("{:?}", b),
    }
    match ok(r#"{"v":"0.1","battle":"b-1","type":"lines","lines":["|","|turn|1"]}"#) {
        Body::Lines { lines, fallback, fallback_list: false } => {
            assert_eq!(lines.len(), 2);
            assert!(fallback.is_empty());
        }
        b => panic!("{:?}", b),
    }
    match ok(r#"{"v":"0.1","battle":"b-1","type":"decision_request","seq":3,"kind":"replace","when":"mid_turn","deadline_ms":9000,
        "offer":{"positions":[{"mon":"gengar","moves":[],"switches":["garchomp"],"mega":false,"locked":false,"pass":false},
                              {"mon":null,"moves":[],"switches":[],"mega":false,"locked":false,"pass":true}]}}"#)
    {
        Body::DecisionRequest(r) => {
            assert_eq!((r.seq, r.kind, r.when, r.deadline_ms), (3, Kind::Replace, When::MidTurn, Some(9000)));
            let o = r.offer.unwrap();
            assert_eq!(o[0].switches, vec!["garchomp".to_string()]);
            assert_eq!(o[1].mon, None);
            assert!(o[1].pass);
        }
        b => panic!("{:?}", b),
    }
    match ok(r#"{"v":"0.1","battle":"b-1","type":"decision_request","seq":4,"kind":"turn"}"#) {
        Body::DecisionRequest(r) => assert_eq!(r.when, When::TurnStart),
        b => panic!("{:?}", b),
    }
    for (w, o) in [("win", Outcome::Win), ("loss", Outcome::Loss), ("tie", Outcome::Tie), ("forfeit", Outcome::Forfeit), ("unknown", Outcome::Unknown)] {
        assert_eq!(ok(&format!(r#"{{"v":"0.1","battle":"b-1","type":"battle_end","result":"{}"}}"#, w)), Body::BattleEnd { result: o });
    }
    let m = parse_text(r#"{"type":"status"}"#, &Tables).unwrap();
    assert_eq!((m.battle, m.body), (None, Body::Status));
    let m = parse_text(r#"{"v":"0.1","type":"status","battle":"b-9"}"#, &Tables).unwrap();
    assert_eq!(m.battle.as_deref(), Some("b-9"));
    assert_eq!(m.type_name(), "status");
}

#[test]
fn every_error_code() {
    assert_eq!(code(r#"{"v":"0.1","battle":"b-1","type":"lines","lines":["#).0, Code::BadJson);
    assert_eq!(code("[1,2]").0, Code::BadJson);
    assert_eq!(code(r#"{"v":"0.1","battle":"b-1"}"#).0, Code::BadType);
    assert_eq!(code(r#"{"v":"0.1","battle":"b-1","type":"hello"}"#).0, Code::BadType);
    assert_eq!(code(r#"{"v":"0.10","battle":"b-1","type":"status"}"#).0, Code::BadVersion);
    assert_eq!(code(r#"{"v":1,"battle":"b-1","type":"status"}"#).0, Code::BadVersion);
    assert_eq!(code(r#"{"v":"0.1","type":"lines","lines":[]}"#).0, Code::NoBattle);
    assert_eq!(code(r#"{"v":"0.1","battle":"","type":"lines","lines":[]}"#).0, Code::NoBattle);
    assert_eq!(code(r#"{"v":"0.1","battle":"b-1","type":"decision_request","seq":8,"kind":"replace"}"#), (Code::BadField, "when".into()));
    assert_eq!(code(r#"{"v":"0.1","battle":"b-1","type":"decision_request","seq":8,"kind":"turn","when":"mid_turn"}"#), (Code::BadField, "when".into()));
    // a field the contract does not name (see `unknown_fields_are_refused`)
    assert_eq!(code(r#"{"v":"0.1","battle":"b-1","type":"lines","lines":[],"extra":1}"#), (Code::BadField, "extra".into()));
    assert_eq!(code(r#"{"v":"0.1","battle":"b-1","type":"lines","lines":[],"fallback":{"picks":[0,1,1,5]}}"#), (Code::BadPicks, "fallback.picks".into()));
    assert_eq!(code(r#"{"v":"0.1","battle":"b-1","type":"preview_request","replay":true,"played":{"picks":[0,1,2,6]}}"#).0, Code::BadPicks);
    assert_eq!(code(r#"{"v":"0.1","battle":"b-1","type":"lines","lines":["|",7]}"#), (Code::BadLines, "lines[1]".into()));
    assert_eq!(code(r#"{"v":"0.1","battle":"b-1","type":"lines","lines":"|"}"#).0, Code::BadLines);
    assert_eq!(code(r#"{"v":"0.1","battle":"b-1","type":"events","events":[]}"#).0, Code::Unsupported);
    assert_eq!(code(r#"{"v":"0.1","battle":"b-1","type":"screen_messages","turn":1,"events":[]}"#).0, Code::Unsupported);
    let bad_move = start("").replacen(r#""protect""#, r#""notamove""#, 1);
    assert_eq!(code(&bad_move), (Code::Ruleset, "own_team[0].moves[0]".into()));
    let bad_preview = start("").replace("glimmora", "notamon");
    assert_eq!(code(&bad_preview), (Code::Ruleset, "opp_preview[0]".into()));
    // the error reply is a reply of the contract
    let e = parse_text("{", &Tables).unwrap_err();
    assert_eq!(check_reply_text(&e.to_json().to_string()), Ok(ReplyKind::Error));
}

#[test]
fn battle_start_leaves_session_matters_to_the_session() {
    match ok(&start(r#","picks":[0,0,1,2]"#)) {
        Body::BattleStart { picks: None, picks_ignored: true, .. } => {}
        b => panic!("{:?}", b),
    }
    let no_nature = start("").replacen(r#""nature":"adamant","#, "", 1);
    match ok(&no_nature) {
        Body::BattleStart { own_team, .. } => assert!(!own_team[0].full() && own_team[1].full()),
        b => panic!("{:?}", b),
    }
    let unread = start("").replace(r#""glimmora""#, "null");
    match ok(&unread) {
        Body::BattleStart { opp_preview, .. } => assert_eq!(opp_preview[0], None),
        b => panic!("{:?}", b),
    }
    let gendered = start("").replacen(r#""ability":"intimidate","#, r#""ability":"intimidate","gender":"F","#, 1);
    match ok(&gendered) {
        Body::BattleStart { own_team, .. } => assert_eq!(own_team[0].gender, Some(Gender::F)),
        b => panic!("{:?}", b),
    }
    assert_eq!(code(&start("").replacen(r#""ability":"intimidate","#, r#""ability":"intimidate","gender":"X","#, 1)), (Code::BadField, "own_team[0].gender".into()));
    let five = start("").replacen(&format!("{},", set("incineroar", r#""protect","fakeout""#)), "", 1);
    assert_eq!(code(&five), (Code::BadField, "own_team".into()));
    let twice = start("").replacen(r#""species":"rillaboom""#, r#""species":"incineroar""#, 1);
    assert_eq!(code(&twice), (Code::BadField, "own_team[1].species".into()));
    assert_eq!(code(&start("").replacen(r#""seat":1"#, r#""seat":2"#, 1)), (Code::BadField, "seat".into()));
    assert_eq!(four_picks(&Json::parse("[5,4,3,2]").unwrap()), Some([5, 4, 3, 2]));
    assert_eq!(four_picks(&Json::parse("[5,4,3]").unwrap()), None);
}

fn order(text: &str) -> Result<Order, String> {
    Order::read(&Json::parse(text).unwrap(), "order").map_err(|e| e.message)
}

#[test]
fn the_order_grammar() {
    assert_eq!(
        order(r#"{"kind":"move","move":"earthquake","target":{"side":"opp","pos":1},"mega":true}"#),
        Ok(Order::Move { mv: "earthquake".into(), target: Some(Target { side: TargetSide::Opp, pos: 1 }), mega: true })
    );
    assert_eq!(order(r#"{"kind":"move","move":"protect"}"#), Ok(Order::Move { mv: "protect".into(), target: None, mega: false }));
    assert_eq!(order(r#"{"kind":"switch","mon":"garchomp"}"#), Ok(Order::Switch { mon: "garchomp".into() }));
    assert_eq!(order(r#"{"kind":"forced"}"#), Ok(Order::Forced { mv: None }));
    assert_eq!(order(r#"{"kind":"forced","move":"outrage"}"#), Ok(Order::Forced { mv: Some("outrage".into()) }));
    assert_eq!(order(r#"{"kind":"pass"}"#), Ok(Order::Pass));
    let forms: Vec<&str> = [
        r#"{"kind":"move","move":"a","target":{"side":"own","pos":0}}"#,
        r#"{"kind":"move","move":"a"}"#,
        r#"{"kind":"switch","mon":"b"}"#,
        r#"{"kind":"forced"}"#,
        r#"{"kind":"forced","move":"c"}"#,
        r#"{"kind":"pass"}"#,
    ]
    .iter()
    .map(|t| order(t).unwrap().form())
    .collect();
    assert_eq!(forms, spec::ORDER_FORMS.to_vec());
    assert_eq!(order(r#"{"kind":"move","move":"a","target":{"side":"opp","pos":2}}"#), Err("order.target.pos".into()));
    assert_eq!(order(r#"{"kind":"move","move":"a","target":{"side":"foe","pos":0}}"#), Err("order.target.side".into()));
    assert_eq!(order(r#"{"kind":"attack","move":"a"}"#), Err("order.kind".into()));
    assert_eq!(order(r#"{"kind":"switch","mon":"b","mega":false}"#), Err("order.mega".into()));
    assert_eq!(order(r#"{"kind":"pass","move":"a"}"#), Err("order.move".into()));
    assert_eq!(order(r#"{"kind":"switch"}"#), Err("order.mon".into()));
    // a field no order has is refused, when read and in CG's own order
    assert_eq!(order(r#"{"kind":"move","move":"a","order":1}"#), Err("order.order".into()));
    assert_eq!(check_order(&Json::parse(r#"{"kind":"move","move":"a","mega":false,"order":1}"#).unwrap()), Err("order.order".into()));
    // CG writes `mega` on every move; what it writes reads back the same
    for t in [r#"{"kind":"move","move":"a","target":{"side":"own","pos":1}}"#, r#"{"kind":"forced","move":"c"}"#, r#"{"kind":"pass"}"#] {
        let o = order(t).unwrap();
        let j = o.to_json();
        assert!(check_order(&j).is_ok(), "{}", j.to_string());
        assert_eq!(Order::read(&j, "order").unwrap(), o);
    }
    assert_eq!(check_order(&Json::parse(r#"{"kind":"move","move":"a"}"#).unwrap()), Err("order.mega".into()));
}

#[test]
fn the_fallback_forms() {
    let lines = |f: &str| ok(&format!(r#"{{"v":"0.1","battle":"b-1","type":"lines","lines":[],"fallback":{}}}"#, f));
    match lines(r#"{"seq":2,"orders":[{"kind":"pass"},{"kind":"switch","mon":"gengar"}],"reason":"timeout"}"#) {
        Body::Lines { fallback, fallback_list: false, .. } => {
            assert_eq!(fallback.len(), 1);
            assert_eq!(fallback[0].form(), "orders");
            assert!(matches!(&fallback[0], Fallback::Orders { seq: 2, reason: Some(_), .. }));
        }
        b => panic!("{:?}", b),
    }
    match lines(r#"[{"picks":[0,1,2,3],"reason":"x"},{"seq":1},{"seq":1,"orders":[{"kind":"pass"},{"kind":"pass"}]}]"#) {
        Body::Lines { fallback, fallback_list: true, .. } => {
            let forms: Vec<&str> = fallback.iter().map(Fallback::form).collect();
            assert_eq!(forms, vec!["picks", "no orders", "orders"]);
        }
        b => panic!("{:?}", b),
    }
    for (f, want) in [
        (r#"{"picks":[0,1,2,3],"seq":4}"#, "fallback.seq"),
        (r#"{"reason":"x"}"#, "fallback.seq"),
        (r#"{"seq":1,"orders":[{"kind":"pass"}]}"#, "fallback.orders"),
        (r#"[{"seq":1},{"seq":"x"}]"#, "fallback[1].seq"),
    ] {
        let e = parse_text(&format!(r#"{{"v":"0.1","battle":"b-1","type":"lines","lines":[],"fallback":{}}}"#, f), &Tables).unwrap_err();
        assert_eq!((e.code, e.message.as_str()), (Code::BadField, want), "{}", f);
    }
    // a renamed `orders` is a field the contract does not name, never the form with no orders
    assert_eq!(code(r#"{"v":"0.1","battle":"b-1","type":"lines","lines":[],"fallback":{"seq":1,"order":[{"kind":"pass"},{"kind":"pass"}]}}"#), (Code::BadField, "fallback.order".into()));
}

#[test]
fn requests_refused_retry_and_replay() {
    let req = |extra: &str| format!(r#"{{"v":"0.1","battle":"b-1","type":"decision_request","seq":5,"kind":"turn","when":"turn_start"{}}}"#, extra);
    match ok(&req(r#","refused":{"orders":[{"kind":"forced"},{"kind":"switch","mon":"gengar"}],"position":1}"#)) {
        Body::DecisionRequest(r) => {
            let x = r.refused.unwrap();
            assert_eq!(x.position, Some(1));
            assert_eq!(x.orders[1], Order::Switch { mon: "gengar".into() });
        }
        b => panic!("{:?}", b),
    }
    match ok(&req(r#","replay":true,"played":{"orders":[{"kind":"pass"},{"kind":"move","move":"protect","mega":false}]}"#)) {
        Body::DecisionRequest(r) => assert!(r.replay && r.played.is_some()),
        b => panic!("{:?}", b),
    }
    match ok(&req(r#","retry":true"#)) {
        Body::DecisionRequest(r) => assert!(r.retry && r.refused.is_none()),
        b => panic!("{:?}", b),
    }
    for (extra, want) in [
        (r#","retry":true,"refused":{"orders":[{"kind":"pass"},{"kind":"pass"}]}"#, "retry"),
        (r#","played":{"orders":[{"kind":"pass"},{"kind":"pass"}]}"#, "played"),
        (r#","replay":true,"played":{"picks":[0,1,2,3]}"#, "played.picks"),
        (r#","refused":{"orders":[{"kind":"pass"},{"kind":"pass"}],"position":2}"#, "refused.position"),
        (r#","offer":{"positions":[{"mon":"gengar","moves":[],"switches":[],"mega":false,"locked":false,"pass":false}]}"#, "offer.positions"),
        (r#","offer":{"positions":[{"mon":"gengar","moves":[],"switches":[],"mega":false,"locked":false},{"mon":null,"moves":[],"switches":[],"mega":false,"locked":false,"pass":true}]}"#, "offer.positions[0].pass"),
        (r#","deadline_ms":-1"#, "deadline_ms"),
    ] {
        let e = parse_text(&req(extra), &Tables).unwrap_err();
        assert_eq!((e.code, e.message.as_str()), (Code::BadField, want), "{}", extra);
    }
}

#[test]
fn a_ruleset_knows_less_than_the_tables() {
    let r = Ruleset::load(DEFAULT_DOUBLES).unwrap();
    let known: &dyn Known = &r;
    assert!(!known.species("notamon") && !Tables.species("notamon"));
    assert!(Tables.species("garchompmega"));
    // a battle-only form is not a team species
    assert!(!known.species("garchompmega"));
    assert!(known.nature("adamant") && !known.nature("bravest"));
}

#[test]
fn line_kinds_and_the_header() {
    assert_eq!(line_kind("|"), "");
    assert_eq!(line_kind("|turn|3"), "turn");
    assert_eq!(line_kind("|-damage|p2a: Garchomp|50/100"), "-damage");
    for h in ["|poke|p1|Garchomp, L50, M|", "|t:|100", "|gametype|doubles", "|j|someone", "|-anim|x"] {
        assert!(is_header(h), "{}", h);
    }
    for l in ["|", "|switch|p1a: Garchomp|Garchomp, L50|100/100", "|showteam|p1|x", "|-message|x", "|upkeep"] {
        assert!(!is_header(l), "{}", l);
    }
}

#[test]
fn reply_shapes() {
    let n = r#""notes":{"anomalies":0,"corrections":0}"#;
    let kind = |t: &str| check_reply_text(t);
    assert_eq!(kind("null"), Ok(ReplyKind::Stale));
    assert_eq!(kind(&format!(r#"{{"picks":[1,4,0,2],{}}}"#, n)), Ok(ReplyKind::Picks));
    assert_eq!(kind(&format!(r#"{{"seq":3,"orders":[{{"kind":"pass"}},{{"kind":"forced"}}],{}}}"#, n)), Ok(ReplyKind::Orders));
    assert_eq!(kind(&format!(r#"{{"seq":3,"replayed":true,{}}}"#, n)), Ok(ReplyKind::Replayed));
    assert_eq!(kind(r#"{"seq":3,"notes":{"last_resort":true,"anomalies":1,"corrections":0}}"#), Ok(ReplyKind::LastResort));
    assert_eq!(kind(r#"{"seq":3,"notes":{"cut":true,"anomalies":1,"corrections":0}}"#), Ok(ReplyKind::Cut));
    assert_eq!(kind(r#"{"error":{"code":"unsupported"}}"#), Ok(ReplyKind::Error));
    for (t, why) in [
        (format!(r#"{{"picks":[4,1,0,2],{}}}"#, n), "picks out of roster order"),
        (r#"{"picks":[4,1,0,2],"notes":{"given":false,"anomalies":0,"corrections":0}}"#.into(), "given false"),
        (format!(r#"{{"picks":[1,1,0,2],{}}}"#, n), "a pick twice"),
        (r#"{"picks":[1,4,0,2]}"#.into(), "no notes"),
        (r#"{"picks":[1,4,0,2],"notes":{"anomalies":0}}"#.into(), "no corrections count"),
        (format!(r#"{{"seq":3,"orders":[{{"kind":"move","move":"protect"}},{{"kind":"pass"}}],{}}}"#, n), "a move without mega"),
        (format!(r#"{{"seq":3,"orders":[{{"kind":"pass"}}],{}}}"#, n), "one order"),
        (format!(r#"{{"seq":3,"order":[{{"kind":"pass"}},{{"kind":"pass"}}],{}}}"#, n), "a renamed field"),
        (format!(r#"{{"seq":3,{}}}"#, n), "no orders and not a last resort"),
        (format!(r#"{{"seq":3,"replayed":true,"orders":[{{"kind":"pass"}},{{"kind":"pass"}}],{}}}"#, n), "replayed with orders"),
        (r#"{"seq":3,"orders":[{"kind":"pass"},{"kind":"pass"}],"notes":{"pair":2025,"anomalies":0,"corrections":0}}"#.into(), "pair out of range"),
        (r#"{"seq":3,"orders":[{"kind":"pass"},{"kind":"pass"}],"notes":{"kind":"lead","anomalies":0,"corrections":0}}"#.into(), "a notes kind"),
        (r#"{"seq":3,"orders":[{"kind":"pass"},{"kind":"pass"}],"notes":{"build":"x","anomalies":0,"corrections":0}}"#.into(), "a note the contract does not name"),
        (r#"{"error":{"code":"bad_thing","message":"x"}}"#.into(), "an error code"),
        (r#"{"hello":1}"#.into(), "no kind"),
        ("[]".into(), "a list"),
    ] {
        assert!(kind(&t).is_err(), "{}: {}", why, t);
    }
    // the size caps
    let long = "x".repeat(2100);
    assert!(kind(&format!(r#"{{"seq":3,"orders":[{{"kind":"pass"}},{{"kind":"pass"}}],"notes":{{"player":"{}","anomalies":0,"corrections":0}}}}"#, long)).is_err());
    assert!(kind(&format!(r#"{{"seq":3,"orders":[{{"kind":"pass"}},{{"kind":"pass"}}],"notes":{{"model":"{}","anomalies":0,"corrections":0}}}}"#, long)).is_ok());
    let huge = "x".repeat(17 * 1024);
    assert!(kind(&format!(r#"{{"seq":3,"orders":[{{"kind":"pass"}},{{"kind":"pass"}}],"notes":{{"model":"{}","anomalies":0,"corrections":0}}}}"#, huge)).is_err());
}

#[test]
fn status_reply_shape() {
    let good = r#"{"status":{"battle":"b-1","held":true,"ended":false,"restarts":0,"messages":3,"lines":20,"open_request":{"seq":2,"kind":"replace"},"cut":{"turn":4,"why":"unplaced"},
        "reader":{"lines":18,"unplaced":1,"unparsed":0,"refused":null,"turn":4,"their_mirror":null,"result":"none"},
        "anomalies":[{"source":"reader","at":2,"what":"unplaced"}],"corrections":[],"player":"random","player_status":{"x":1},"contract":"0.1","version":"0.1.0"}}"#;
    assert_eq!(check_reply_text(good), Ok(ReplyKind::Status));
    for (from, to) in [
        (r#""contract":"0.1""#, r#""contract":"0.2""#),
        (r#""why":"unplaced""#, r#""why":"lost""#),
        (r#""source":"reader""#, r#""source":"phone""#),
        (r#""result":"none""#, r#""result":"win""#),
        (r#""refused":null"#, r#""refused":"mimic""#),
        (r#""their_mirror":null"#, r#""their_mirror":0"#),
        (r#""kind":"replace""#, r#""kind":"preview""#),
        (r#""held":true,"#, ""),
        (r#""player":"random","#, r#""player":"random","extra":1,"#),
    ] {
        let t = good.replacen(from, to, 1);
        assert!(check_reply_text(&t).is_err(), "{} -> {}", from, to);
    }
    assert_eq!(CONTRACT, "0.1");
}

#[test]
fn deep_nesting_is_bad_json_and_never_overflows() {
    for depth in [65, 5_000, 100_000] {
        for (open, close) in [("[", "]"), (r#"{"a":"#, "}")] {
            let t = format!("{}1{}", open.repeat(depth), close.repeat(depth));
            let (c, m) = code(&t);
            assert_eq!(c, Code::BadJson, "{}", depth);
            assert!(m.contains("deeper"), "{}", m);
            assert!(check_reply_text(&t).is_err());
        }
    }
    // the limit itself is read (and then is not an object)
    let t = format!("{}1{}", "[".repeat(spec::MAX_DEPTH), "]".repeat(spec::MAX_DEPTH));
    assert_eq!(code(&t), (Code::BadJson, "not an object".into()));
    // brackets inside a string do not count
    let t = format!(r#"{{"v":"0.1","battle":"b-1","type":"lines","lines":["{}"]}}"#, "[".repeat(200));
    assert!(matches!(ok(&t), Body::Lines { .. }));
}

#[test]
fn numbers_and_strings_are_strict_json() {
    let req = |seq: &str, extra: &str| format!(r#"{{"v":"0.1","battle":"b-1","type":"decision_request","seq":{},"kind":"turn"{}}}"#, seq, extra);
    // a number not held exactly is no whole number
    for s in ["1e30", "18446744073709551616", "9007199254740992", "1.5"] {
        assert_eq!(code(&req(s, "")), (Code::BadField, "seq".into()), "{}", s);
    }
    assert_eq!(code(&req("1", r#","deadline_ms":1e300"#)), (Code::BadField, "deadline_ms".into()));
    assert_eq!(code(&r#"{"v":"0.1","battle":"b-1","type":"lines","lines":[],"fallback":{"seq":1e30}}"#), (Code::BadField, "fallback.seq".into()));
    match ok(&req("9007199254740991", r#","deadline_ms":1.2e4"#)) {
        Body::DecisionRequest(r) => assert_eq!((r.seq, r.deadline_ms), (9_007_199_254_740_991, Some(12000))),
        b => panic!("{:?}", b),
    }
    assert!(matches!(ok(&req("-0", "")), Body::DecisionRequest(_)));
    // numbers JSON does not have, and a raw control character in a string
    for s in ["+3", "03", "3.", ".5e1", "1e", "1e+", "-", "--1", "1.e5", "0x10"] {
        assert_eq!(code(&req(s, "")).0, Code::BadJson, "{}", s);
    }
    assert_eq!(code("{\"v\":\"0.1\",\"battle\":\"b-1\",\"type\":\"lines\",\"lines\":[\"|turn\n|1\"]}").0, Code::BadJson);
    assert_eq!(code("{\"v\":\"0.1\",\"battle\":\"b-1\",\"type\":\"lines\",\"lines\":[\"|turn\t|1\"]}").0, Code::BadJson);
    // an escaped one is fine
    assert!(matches!(ok(r#"{"v":"0.1","battle":"b-1","type":"lines","lines":["|-message|a\nb"]}"#), Body::Lines { .. }));
    // replies: counts and seq the same way
    let n = |c: &str| format!(r#"{{"seq":3,"orders":[{{"kind":"pass"}},{{"kind":"pass"}}],"notes":{{"anomalies":{},"corrections":0}}}}"#, c);
    assert_eq!(check_reply_text(&n("0")), Ok(ReplyKind::Orders));
    for c in ["1e30", "18446744073709551616", "+1", "01"] {
        assert!(check_reply_text(&n(c)).is_err(), "{}", c);
    }
}

#[test]
fn required_fields_and_order_forms() {
    // a decision_request needs its seq
    assert_eq!(code(r#"{"v":"0.1","battle":"b-1","type":"decision_request","kind":"turn"}"#), (Code::BadField, "seq".into()));
    assert_eq!(code(r#"{"v":"0.1","battle":"b-1","type":"decision_request","seq":null,"kind":"turn"}"#), (Code::BadField, "seq".into()));
    // a target needs its pos and its side
    assert_eq!(order(r#"{"kind":"move","move":"a","target":{"side":"opp"}}"#), Err("order.target.pos".into()));
    assert_eq!(order(r#"{"kind":"move","move":"a","target":{"pos":0}}"#), Err("order.target.side".into()));
    // forced takes no mega, target or mon; a move no mon; a switch no move
    for (t, want) in [
        (r#"{"kind":"forced","mega":true}"#, "order.mega"),
        (r#"{"kind":"forced","mega":false}"#, "order.mega"),
        (r#"{"kind":"forced","move":"a","target":{"side":"opp","pos":0}}"#, "order.target"),
        (r#"{"kind":"forced","mon":"b"}"#, "order.mon"),
        (r#"{"kind":"move","move":"a","mon":"b"}"#, "order.mon"),
        (r#"{"kind":"switch","mon":"b","move":"a"}"#, "order.move"),
        (r#"{"kind":"pass","mega":false}"#, "order.mega"),
    ] {
        assert_eq!(order(t), Err(want.into()), "{}", t);
    }
    // the same inside a message
    let e = parse_text(r#"{"v":"0.1","battle":"b-1","type":"decision_request","seq":5,"kind":"turn","refused":{"orders":[{"kind":"forced","mega":true},{"kind":"pass"}]}}"#, &Tables).unwrap_err();
    assert_eq!((e.code, e.message.as_str()), (Code::BadField, "refused.orders[0].mega"));
    // a species twice in opp_preview, also when written differently
    let twice = start("").replace(r#""excadrill""#, r#""glimmora""#);
    assert_eq!(code(&twice), (Code::BadField, "opp_preview[1]".into()));
    let twice = start("").replace(r#""excadrill""#, r#""Glimmora""#);
    assert_eq!(code(&twice), (Code::BadField, "opp_preview[1]".into()));
    // two unread entries are not a species twice
    let unread = start("").replace(r#""glimmora""#, "null").replace(r#""excadrill""#, "null");
    assert!(matches!(ok(&unread), Body::BattleStart { .. }));
    // a stat out of range
    let big = start("").replacen(r#""spe":140"#, r#""spe":10000"#, 1);
    assert_eq!(code(&big), (Code::BadField, "own_team[0].stats.spe".into()));
}

#[test]
fn reply_note_words() {
    let r = |k: &str, v: &str| check_reply_text(&format!(r#"{{"seq":3,"orders":[{{"kind":"pass"}},{{"kind":"pass"}}],"notes":{{"{}":{},"anomalies":0,"corrections":0}}}}"#, k, v));
    assert_eq!(r("mask_source", r#""offer""#), Ok(ReplyKind::Orders));
    assert_eq!(r("mask_source", r#""derived""#), Ok(ReplyKind::Orders));
    assert_eq!(r("mask_source", r#""screen""#), Err("notes.mask_source".into()));
    assert_eq!(r("mask_source", "1"), Err("notes.mask_source".into()));
    assert_eq!(r("kind", r#""replace""#), Ok(ReplyKind::Orders));
    assert_eq!(r("kind", r#""lead""#), Err("notes.kind".into()));
    assert_eq!(r("player", r#""""#), Err("notes.player".into()));
    assert_eq!(r("single", "1"), Err("notes.single".into()));
    assert_eq!(r("pair", "2024"), Ok(ReplyKind::Orders));
    assert_eq!(r("legal", "2025"), Ok(ReplyKind::Orders));
    assert_eq!(r("legal", "2026"), Err("notes.legal".into()));
    assert_eq!(r("refusals", "-1"), Err("notes.refusals".into()));
}

#[test]
fn the_hash_covers_every_part() {
    let c = live_spec().canonical();
    for t in TYPES.iter().chain(spec::UNSUPPORTED.iter()).chain(ERRORS.iter()) {
        assert!(c.contains(t), "{}", t);
    }
    // every shape with every field, in order
    for sh in SHAPES {
        let line = c.lines().find(|l| l.starts_with(&format!("shape {} ", sh.name))).unwrap_or_else(|| panic!("shape {}", sh.name));
        let fields: Vec<&str> = line.split(' ').nth(2).unwrap().split(',').map(|f| f.split(':').next().unwrap()).collect();
        assert_eq!(fields, sh.fields.iter().map(|f| f.0).collect::<Vec<_>>(), "{}", sh.name);
    }
    for (sh, f, ws) in spec::VALUES {
        assert!(c.contains(&format!("values {}.{} {}\n", sh, f, ws.join(","))), "{}.{}", sh, f);
    }
    let lists: [(&str, &[&str]); 9] = [
        ("fallback_forms", &spec::FALLBACK_FORMS),
        ("order_forms", &spec::ORDER_FORMS),
        ("replies", &spec::REPLY_KINDS),
        ("cut_why", &spec::CUT_WHY),
        ("refused", &spec::REFUSED_WORDS),
        ("reader_results", &spec::READER_RESULTS),
        ("sources", &spec::SOURCES),
        ("header", &spec::HEADER_KINDS),
        ("cut_without", &spec::CUT_WITHOUT),
    ];
    for (name, l) in lists {
        assert!(c.contains(&format!("\n{} {}\n", name, l.join(","))), "{}", name);
    }
    for part in [
        format!("depth {}", spec::MAX_DEPTH),
        format!("int {}", spec::INT_MAX),
        format!("stat 0..{}", spec::STAT_MAX),
        format!("notes {}", spec::NOTES_CAP),
        format!("model {}", spec::MODEL_CAP),
        format!("refused_kind {}", spec::REFUSED_KIND),
        format!("picks {}", spec::PICKS),
        "unknown_fields message refused reply refused".to_string(),
        "cut_reply last_resort never".to_string(),
    ] {
        assert!(c.contains(&part), "{}", part);
    }
    // a change of any text changes the hash
    assert_ne!(spec::fnv1a(c.as_bytes()), spec::fnv1a(c.replacen("-anim", "-anin", 1).as_bytes()));
    assert_eq!(live_spec().hash(), spec::fnv1a(c.as_bytes()));
}

#[test]
fn the_contract_states_the_hash() {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../contracts/LIVE-DOUBLES.md")).unwrap();
    let at = text.find(spec::HASH_SENTENCE).expect("the contract states the hash");
    let stated = &text[at + spec::HASH_SENTENCE.len()..][..16];
    assert_eq!(stated, format!("{:016x}", live_spec().hash()));
}

#[test]
fn unknown_fields_are_refused() {
    // top level, on every type, whatever the value (null too)
    assert_eq!(code(r#"{"type":"status","client":{"seq":"x"}}"#), (Code::BadField, "client".into()));
    assert_eq!(code(r#"{"v":"0.1","battle":"b-1","type":"battle_end","result":"win","screen":null}"#), (Code::BadField, "screen".into()));
    assert_eq!(code(&start(r#","source":"phone""#)), (Code::BadField, "source".into()));
    assert_eq!(code(r#"{"v":"0.1","battle":"b-1","type":"preview_request","page":1}"#), (Code::BadField, "page".into()));
    assert_eq!(code(r#"{"v":"0.1","battle":"b-1","type":"decision_request","seq":1,"kind":"turn","taps":2}"#), (Code::BadField, "taps".into()));
    // a set and its points and stats
    let t = start("").replacen(r#""ability":"intimidate","#, r#""ability":"intimidate","nickname":"Blaze","#, 1);
    assert_eq!(code(&t), (Code::BadField, "own_team[0].nickname".into()));
    assert_eq!(code(&start("").replacen(r#""spe":32}"#, r#""spe":32,"total":66}"#, 1)), (Code::BadField, "own_team[0].points.total".into()));
    assert_eq!(code(&start("").replacen(r#""spe":140}"#, r#""spe":140,"acc":1}"#, 1)), (Code::BadField, "own_team[0].stats.acc".into()));
    // the offer and its positions
    let req = |extra: &str| format!(r#"{{"v":"0.1","battle":"b-1","type":"decision_request","seq":5,"kind":"turn","when":"turn_start"{}}}"#, extra);
    let pos = r#"{"mon":"gengar","moves":["protect"],"switches":[],"mega":true,"locked":false,"pass":false}"#;
    let timer = r#"{"mon":"incineroar","moves":["fakeout"],"switches":[],"mega":false,"locked":false,"pass":false,"timer":31}"#;
    assert_eq!(code(&req(&format!(r#","offer":{{"positions":[{},{}]}}"#, pos, timer))), (Code::BadField, "offer.positions[1].timer".into()));
    assert_eq!(code(&req(&format!(r#","offer":{{"positions":[{},{}],"page":2}}"#, pos, pos))), (Code::BadField, "offer.page".into()));
    // an order and its target in a fallback, an entry of a fallback list
    let lines = |f: &str| format!(r#"{{"v":"0.1","battle":"b-1","type":"lines","lines":[],"fallback":{}}}"#, f);
    assert_eq!(code(&lines(r#"{"seq":1,"orders":[{"kind":"move","move":"fakeout","target":{"side":"opp","pos":0,"slot":3}},{"kind":"pass"}]}"#)), (Code::BadField, "fallback.orders[0].target.slot".into()));
    assert_eq!(code(&lines(r#"{"seq":1,"orders":[{"kind":"pass"},{"kind":"pass","tap":1}]}"#)), (Code::BadField, "fallback.orders[1].tap".into()));
    assert_eq!(code(&lines(r#"{"seq":1,"orders":[{"kind":"pass","tap":null},{"kind":"pass"}]}"#)), (Code::BadField, "fallback.orders[0].tap".into()));
    assert_eq!(code(&lines(r#"[{"seq":1},{"picks":[0,1,2,3],"by":"runner"}]"#)), (Code::BadField, "fallback[1].by".into()));
    // refused and its orders, played on both request types
    assert_eq!(code(&req(r#","refused":{"orders":[{"kind":"forced","why":"lock"},{"kind":"pass"}]}"#)), (Code::BadField, "refused.orders[0].why".into()));
    assert_eq!(code(&req(r#","refused":{"orders":[{"kind":"pass"},{"kind":"pass"}],"text":"cannot"}"#)), (Code::BadField, "refused.text".into()));
    assert_eq!(code(&req(r#","replay":true,"played":{"orders":[{"kind":"pass"},{"kind":"switch","mon":"gengar","slot":1}]}"#)), (Code::BadField, "played.orders[1].slot".into()));
    assert_eq!(code(&req(r#","replay":true,"played":{"orders":[{"kind":"pass"},{"kind":"pass"}],"at":4}"#)), (Code::BadField, "played.at".into()));
    assert_eq!(code(r#"{"v":"0.1","battle":"b-1","type":"preview_request","replay":true,"played":{"picks":[0,1,2,3],"shown":true}}"#), (Code::BadField, "played.shown".into()));
    // the same messages without the field are read
    assert!(matches!(ok(&req(&format!(r#","offer":{{"positions":[{},{}]}}"#, pos, pos))), Body::DecisionRequest(_)));
    assert!(matches!(ok(&req(r#","refused":{"orders":[{"kind":"forced"},{"kind":"pass"}],"position":1}"#)), Body::DecisionRequest(_)));
}

#[test]
fn an_unknown_field_and_the_other_errors() {
    // the codes before the fields still come first
    assert_eq!(code(r#"{"v":"0.1","battle":"b-1","type":"hello","extra":1}"#).0, Code::BadType);
    assert_eq!(code(r#"{"v":"0.2","battle":"b-1","type":"status","extra":1}"#).0, Code::BadVersion);
    assert_eq!(code(r#"{"v":"0.1","type":"lines","lines":[],"extra":1}"#).0, Code::NoBattle);
    assert_eq!(code(r#"{"v":"0.1","battle":"b-1","type":"events","events":[],"extra":1}"#).0, Code::Unsupported);
    assert_eq!(code(r#"{"v":"0.1","battle":"b-1","type":"lines","lines":[],"extra":1"#).0, Code::BadJson);
    // the top level is checked before the fields it holds
    assert_eq!(code(r#"{"v":"0.1","battle":"b-1","type":"decision_request","kind":"turn","extra":1}"#), (Code::BadField, "extra".into()));
    assert_eq!(code(r#"{"v":"0.1","battle":"b-1","type":"lines","lines":[3],"extra":1}"#), (Code::BadField, "extra".into()));
    // a known field in the wrong kind of order is still named as that field
    assert_eq!(code(r#"{"v":"0.1","battle":"b-1","type":"lines","lines":[],"fallback":{"seq":1,"orders":[{"kind":"pass","move":"a"},{"kind":"pass"}]}}"#), (Code::BadField, "fallback.orders[0].move".into()));
}

#[test]
fn cut_replies() {
    let n = |extra: &str| format!(r#""notes":{{"cut":true{},"anomalies":2,"corrections":0}}"#, extra);
    let to_request = format!(r#"{{"seq":9,{}}}"#, n(r#","kind":"turn","turn":4"#));
    let to_preview = format!(r#"{{{}}}"#, n(r#","kind":"preview""#));
    assert_eq!(check_reply_text(&to_request), Ok(ReplyKind::Cut));
    assert_eq!(check_reply_text(&to_preview), Ok(ReplyKind::Cut));
    assert_eq!(ReplyKind::Cut.id(), "cut");
    assert_eq!(check_reply_text(&format!(r#"{{"seq":9,{}}}"#, n(r#","last_resort":false"#))), Ok(ReplyKind::Cut));
    // a cut reply to a replayed request holds the note `replayed`, not the field
    assert_eq!(check_reply_text(&format!(r#"{{"seq":9,{}}}"#, n(r#","replayed":true"#))), Ok(ReplyKind::Cut));
    assert_eq!(check_reply_text(&format!(r#"{{{}}}"#, n(r#","kind":"preview","replayed":true"#))), Ok(ReplyKind::Cut));
    // the shape is that of the answer it stands for
    let j = Json::parse(&to_request).unwrap();
    assert_eq!(shape_of(&j, check_reply(&j).unwrap()), Some("reply_orders"));
    let j = Json::parse(&to_preview).unwrap();
    assert_eq!(shape_of(&j, check_reply(&j).unwrap()), Some("reply_picks"));
    // no orders, no picks, no pair, not replayed, never a last resort
    for (t, want) in [
        (format!(r#"{{"seq":9,"orders":[{{"kind":"pass"}},{{"kind":"pass"}}],{}}}"#, n("")), "orders"),
        (format!(r#"{{"seq":9,"orders":null,{}}}"#, n("")), "orders"),
        (format!(r#"{{"picks":[0,1,2,3],{}}}"#, n("")), "picks"),
        (format!(r#"{{"seq":9,"picks":[0,1,2,3],{}}}"#, n("")), "picks"),
        (format!(r#"{{"orders":[{{"kind":"pass"}},{{"kind":"pass"}}],{}}}"#, n("")), "orders"),
        (format!(r#"{{"seq":9,"replayed":true,{}}}"#, n("")), "replayed"),
        (format!(r#"{{"seq":9,"replayed":true,{}}}"#, n(r#","replayed":true"#)), "replayed"),
        (format!(r#"{{"seq":9,{}}}"#, n(r#","pair":44"#)), "notes.pair"),
        (format!(r#"{{"seq":9,{}}}"#, n(r#","last_resort":true"#)), "notes.last_resort"),
        (format!(r#"{{{}}}"#, n(r#","last_resort":true"#)), "notes.last_resort"),
        (format!(r#"{{"seq":"9",{}}}"#, n("")), "seq"),
        (format!(r#"{{"seq":9,"why":"x",{}}}"#, n("")), "why"),
        (r#"{"seq":9,"notes":{"cut":true}}"#.to_string(), "notes.anomalies"),
    ] {
        assert_eq!(check_reply_text(&t), Err(want.to_string()), "{}", t);
    }
    // `cut` false is a reply of its own kind
    assert_eq!(check_reply_text(r#"{"seq":3,"orders":[{"kind":"pass"},{"kind":"pass"}],"notes":{"cut":false,"anomalies":0,"corrections":0}}"#), Ok(ReplyKind::Orders));
    assert!(check_reply_text(r#"{"seq":3,"notes":{"cut":false,"anomalies":0,"corrections":0}}"#).is_err());
    assert_eq!(spec::CUT_WITHOUT, ["orders", "picks", "replayed", "notes.pair"]);
}

#[test]
fn replies_stay_strict() {
    let n = r#""notes":{"anomalies":0,"corrections":0}"#;
    for t in [
        format!(r#"{{"seq":3,"orders":[{{"kind":"pass"}},{{"kind":"pass"}}],{},"extra":1}}"#, n),
        format!(r#"{{"seq":3,"orders":[{{"kind":"pass","tap":1}},{{"kind":"pass"}}],{}}}"#, n),
        format!(r#"{{"seq":3,"orders":[{{"kind":"move","move":"a","mega":false,"target":{{"side":"opp","pos":0,"slot":1}}}},{{"kind":"pass"}}],{}}}"#, n),
        format!(r#"{{"picks":[0,1,2,3],{},"extra":1}}"#, n),
        r#"{"seq":3,"orders":[{"kind":"pass"},{"kind":"pass"}],"notes":{"anomalies":0,"corrections":0,"build":1}}"#.to_string(),
        r#"{"error":{"code":"bad_field","message":"x","hint":"y"}}"#.to_string(),
        r#"{"error":{"code":"bad_field"},"extra":1}"#.to_string(),
    ] {
        assert!(check_reply_text(&t).is_err(), "{}", t);
    }
    assert_eq!(check_order(&Json::parse(r#"{"kind":"move","move":"a","mega":false,"target":{"side":"opp","pos":0,"slot":1}}"#).unwrap()), Err("order.target.slot".into()));
    assert_eq!(check_order(&Json::parse(r#"{"kind":"pass","tap":1}"#).unwrap()), Err("order.tap".into()));
}
