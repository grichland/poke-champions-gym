//! Cases of the doubles live session core: the offer's Mega and pass flags cut the board's options, a request
//! with no reference board, a refusal whose orders cannot be read, a turn request the reader cannot open, a
//! repeat after a fallback closed a request, our HP out of a maximum other than the sheet's, and an offer that
//! names another Pokémon than the one standing. Battles and teams are made up.

use battle::json::Json;
use cg_engine::sim::doubles::{DSideOptions, PosKind};
use cg_engine::sim::options::Kind as OptKind;
use env::doubles::live::board::{cut_by_offer, mask_of, Frame, Reference, TestOfferBoard, Versioner, VersionsInput};
use env::doubles::live::message::{read_json, Pos, Set};
use env::doubles::live::reply::check_reply;
use env::doubles::live::session::{LiveConfig, LiveCore, Open, PlayerAnswer, Step};
use env::ruleset::DEFAULT_DOUBLES;
use players::doubles::layout::{pair, unpair, MEGA0, N_PAIRS, PASS, SWITCH0};

const TEAM: &str = r#"[
 {"species":"incineroar","item":"sitrusberry","ability":"intimidate","moves":["fakeout","flareblitz","throatchop","partingshot"],"nature":"impish","points":{"hp":32,"atk":0,"def":32,"spa":0,"spd":2,"spe":0},"stats":{"hp":202,"atk":135,"def":156,"spa":90,"spd":112,"spe":80},"gender":"M"},
 {"species":"rillaboom","item":"miracleseed","ability":"grassysurge","moves":["grassyglide","fakeout","woodhammer","highhorsepower"],"nature":"adamant","points":{"hp":32,"atk":32,"def":0,"spa":0,"spd":2,"spe":0},"stats":{"hp":207,"atk":194,"def":110,"spa":72,"spd":92,"spe":105},"gender":"M"},
 {"species":"sinistcha","item":"kasibberry","ability":"hospitality","moves":["matchagotcha","lifedew","ragepowder","shadowball"],"nature":"bold","points":{"hp":29,"atk":0,"def":14,"spa":0,"spd":23,"spe":0},"stats":{"hp":175,"atk":72,"def":154,"spa":141,"spd":123,"spe":90}},
 {"species":"whimsicott","item":"focussash","ability":"prankster","moves":["moonblast","tailwind","encore","protect"],"nature":"timid","points":{"hp":2,"atk":0,"def":0,"spa":32,"spd":0,"spe":32},"stats":{"hp":137,"atk":78,"def":105,"spa":129,"spd":95,"spe":184},"gender":"M"},
 {"species":"kingambit","item":"lifeorb","ability":"defiant","moves":["kowtowcleave","suckerpunch","swordsdance","protect"],"nature":"adamant","points":{"hp":32,"atk":32,"def":0,"spa":0,"spd":2,"spe":0},"stats":{"hp":207,"atk":205,"def":140,"spa":72,"spd":107,"spe":70},"gender":"F"},
 {"species":"gengar","item":"gengarite","ability":"cursedbody","moves":["protect","perishsong","shadowball","sludgebomb"],"nature":"modest","points":{"hp":2,"atk":0,"def":0,"spa":32,"spd":0,"spe":32},"stats":{"hp":137,"atk":76,"def":80,"spa":200,"spd":95,"spe":162},"gender":"F"}]"#;

const PREVIEW: &str = r#"["garchomp","ninetalesalola","excadrill","corviknight","arcaninehisui","glimmora"]"#;
const INC: [&str; 4] = ["fakeout", "flareblitz", "throatchop", "partingshot"];
const RIL: [&str; 4] = ["grassyglide", "fakeout", "woodhammer", "highhorsepower"];
const LEADS: [&str; 6] = [
    "|switch|p1a: Incineroar|Incineroar, L50, M|202/202",
    "|switch|p1b: Rillaboom|Rillaboom, L50, M|207/207",
    "|switch|p2a: Garchomp|Garchomp, L50, M|100/100",
    "|switch|p2b: Ninetales-Alola|Ninetales-Alola, L50, F|100/100",
    "|",
    "|turn|1",
];

fn j(t: &str) -> Json {
    read_json(t).unwrap_or_else(|e| panic!("{} in {}", e, t))
}

fn start(tag: &str) -> Json {
    j(&format!(r#"{{"v":"0.1","battle":"{}","type":"battle_start","seat":0,"own_team":{},"opp_preview":{},"picks":[0,1,2,5]}}"#, tag, TEAM, PREVIEW))
}

fn preview(tag: &str) -> Json {
    j(&format!(r#"{{"v":"0.1","battle":"{}","type":"preview_request"}}"#, tag))
}

fn lines(tag: &str, ls: &[&str]) -> Json {
    let q: Vec<String> = ls.iter().map(|l| format!("{:?}", l)).collect();
    j(&format!(r#"{{"v":"0.1","battle":"{}","type":"lines","lines":[{}]}}"#, tag, q.join(",")))
}

fn pos(mon: Option<&str>, moves: &[&str], switches: &[&str]) -> String {
    let q = |v: &[&str]| v.iter().map(|x| format!("{:?}", x)).collect::<Vec<_>>().join(",");
    format!(r#"{{"mon":{},"moves":[{}],"switches":[{}],"mega":false,"locked":false,"pass":false}}"#, mon.map_or("null".into(), |m| format!("{:?}", m)), q(moves), q(switches))
}

fn turn_offer() -> [String; 2] {
    [pos(Some("incineroar"), &INC, &["sinistcha", "gengar"]), pos(Some("rillaboom"), &RIL, &["sinistcha", "gengar"])]
}

fn request(tag: &str, seq: i64, offer: &[String; 2], extra: &str) -> Json {
    j(&format!(r#"{{"v":"0.1","battle":"{}","type":"decision_request","seq":{},"kind":"turn","when":"turn_start","offer":{{"positions":[{},{}]}}{}}}"#, tag, seq, offer[0], offer[1], extra))
}

fn core_with(v: Box<dyn Versioner>, seed: u64, max_refusals: usize) -> LiveCore {
    let mut cfg = LiveConfig::new(DEFAULT_DOUBLES);
    cfg.seed = seed;
    cfg.player = "test".into();
    cfg.max_refusals = max_refusals;
    LiveCore::new(cfg, v).unwrap()
}

fn reply(s: Step) -> Json {
    match s {
        Step::Reply(r) => {
            check_reply(&r).unwrap_or_else(|e| panic!("{} in {}", e, r.to_string()));
            r
        }
        s => panic!("not a reply: {:?}", s),
    }
}

fn ask(s: Step) -> Box<Open> {
    match s {
        Step::Ask(o) => o,
        s => panic!("not an ask: {:?}", s),
    }
}

fn note<'a>(r: &'a Json, k: &str) -> Option<&'a Json> {
    r.get("notes").and_then(|n| n.get(k))
}

fn whats(c: &LiveCore) -> Vec<String> {
    c.anomalies().into_iter().map(|(s, _, w)| format!("{}:{}", s, w)).collect()
}

fn set(species: &str, moves: [&str; 4]) -> Set {
    Set { species: species.into(), item: None, ability: String::new(), moves: moves.iter().map(|m| m.to_string()).collect(), nature: Some("hardy".into()), points: Some([0; 6]), stats: [150; 6], gender: None }
}

fn offer_pos(mon: Option<&str>, moves: &[&str], switches: &[&str], mega: bool, pass: bool) -> Pos {
    Pos { mon: mon.map(Into::into), moves: moves.iter().map(|m| m.to_string()).collect(), switches: switches.iter().map(|m| m.to_string()).collect(), mega, locked: false, pass }
}

#[test]
fn the_offer_cuts_mega_actions_and_a_replace_pass() {
    let team = vec![set("gengar", ["protect", "perishsong", "shadowball", "sludgebomb"]), set("incineroar", INC), set("sinistcha", ["matchagotcha", "lifedew", "ragepowder", "shadowball"]), set("whimsicott", ["moonblast", "tailwind", "encore", "protect"])];
    let fr = Frame { own_mirror: false, their_mirror: false, order: [0, 1, 2, 3], at: [Some(0), Some(1)], moves: [None, None] };
    // a turn: the board lets the left Mega Evolve; the offer says no Mega
    let mut b = DSideOptions { kind: OptKind::Turn, ..Default::default() };
    for p in 0..2 {
        b.pos[p].kind = PosKind::Move;
        b.pos[p].moves = [true; 4];
        b.pos[p].targets = [0b1100; 4];
    }
    b.pos[0].mega = true;
    let gengar = ["protect", "perishsong", "shadowball", "sludgebomb"];
    let with = |mega: bool| [offer_pos(Some("gengar"), &gengar, &[], mega, false), offer_pos(Some("incineroar"), &INC, &[], false, false)];
    let megas = |o: &DSideOptions| mask_of(o).iter().enumerate().filter(|(p, x)| **x && (MEGA0..SWITCH0).contains(&unpair(*p as u16).0)).count();
    assert!(megas(&b) > 0);
    let (yes, _) = cut_by_offer(&b, &with(true), &team, &fr, [None, None]);
    assert!(yes.pos[0].mega && megas(&yes) > 0);
    let (no, _) = cut_by_offer(&b, &with(false), &team, &fr, [None, None]);
    assert!(!no.pos[0].mega);
    assert_eq!(megas(&no), 0, "a Mega action the offer does not show is in the mask");
    // a replace: the board lets the left pass; the offer shows switches and no pass
    let mut r = DSideOptions { kind: OptKind::Replace, need: 1, ..Default::default() };
    r.pos[0].kind = PosKind::Switch;
    r.pos[0].switches = [false, false, true, true];
    r.pos[0].pass = true;
    let rep = |pass: bool, switches: &[&str]| [offer_pos(None, &[], switches, false, pass), offer_pos(Some("incineroar"), &[], &[], false, true)];
    let passes = |o: &DSideOptions| mask_of(o).iter().enumerate().filter(|(p, x)| **x && unpair(*p as u16).0 == PASS).count();
    let (kept, _) = cut_by_offer(&r, &rep(true, &["sinistcha", "whimsicott"]), &team, &fr, [None, None]);
    assert!(kept.pos[0].pass);
    let (cut, _) = cut_by_offer(&r, &rep(false, &["sinistcha", "whimsicott"]), &team, &fr, [None, None]);
    assert!(!cut.pos[0].pass, "a pass the offer does not show stays");
    assert_eq!(passes(&cut), 0);
    // no other single left: the pass stays
    let (only, _) = cut_by_offer(&r, &rep(false, &[]), &team, &fr, [None, None]);
    assert!(only.pos[0].pass);
}

/// A board that is never there.
struct NoReference;

impl Versioner for NoReference {
    fn reference(&self, _: &VersionsInput) -> Result<Reference, String> {
        Err("none".into())
    }
    fn name(&self) -> &'static str {
        "none"
    }
}

#[test]
fn a_turn_with_no_reference_board_gets_no_orders() {
    let mut c = core_with(Box::new(NoReference), 1, 32);
    let _ = c.handle(&start("nb-1"));
    let _ = reply(c.handle(&preview("nb-1")));
    let _ = c.handle(&lines("nb-1", &LEADS));
    let r = reply(c.handle(&request("nb-1", 1, &turn_offer(), "")));
    assert!(r.get("orders").is_none(), "orders written with no reference board: {}", r.to_string());
    assert_eq!(note(&r, "last_resort").and_then(|x| x.as_bool()), Some(true));
    assert!(whats(&c).iter().any(|w| w.starts_with("versions:")), "{:?}", whats(&c));
}

#[test]
fn the_production_session_has_no_reference_board_yet() {
    let mut c = core_with(Box::new(env::doubles::live::board::NoBoard), 1, 32);
    let _ = c.handle(&start("nb-2"));
    let _ = reply(c.handle(&preview("nb-2")));
    let _ = c.handle(&lines("nb-2", &LEADS));
    let r = reply(c.handle(&request("nb-2", 1, &turn_offer(), "")));
    assert!(r.get("orders").is_none());
    assert_eq!(note(&r, "last_resort").and_then(|x| x.as_bool()), Some(true));
    // a replace has no targets: it is answered from the offer
    let faint = ["|", "|move|p2a: Garchomp|Earthquake|p1b: Rillaboom", "|-damage|p1b: Rillaboom|0 fnt", "|faint|p1b: Rillaboom", "|", "|upkeep"];
    let _ = c.handle(&lines("nb-2", &faint));
    let rep = [pos(Some("incineroar"), &[], &[]).replace(r#""pass":false"#, r#""pass":true"#), pos(None, &[], &["sinistcha", "gengar"])];
    let q = j(&format!(r#"{{"v":"0.1","battle":"nb-2","type":"decision_request","seq":2,"kind":"replace","when":"end_of_turn","offer":{{"positions":[{},{}]}}}}"#, rep[0], rep[1]));
    let o = ask(c.handle(&q));
    let legal: Vec<u16> = (0..N_PAIRS as u16).filter(|&p| o.mask[p as usize] == 1).collect();
    assert_eq!(legal, vec![pair(PASS, SWITCH0 + 2), pair(PASS, SWITCH0 + 3)]);
}

#[test]
fn a_refusal_whose_orders_cannot_be_read_still_counts() {
    let mut c = core_with(Box::new(TestOfferBoard), 4, 2);
    let _ = c.handle(&start("ur-1"));
    let _ = reply(c.handle(&preview("ur-1")));
    let _ = c.handle(&lines("ur-1", &LEADS));
    let o = ask(c.handle(&request("ur-1", 1, &turn_offer(), "")));
    let legal: Vec<u16> = (0..N_PAIRS as u16).filter(|&p| o.mask[p as usize] == 1).collect();
    let (p, q) = (legal[0], legal[1]);
    let r1 = reply(c.answer(1, PlayerAnswer { pair: p, ranking: vec![p, q], notes: None }));
    assert_eq!(note(&r1, "pair").and_then(|x| x.as_i64()), Some(p as i64));
    // the game refused, and the orders it names are not of our sheet
    let bad = r#","refused":{"orders":[{"kind":"move","move":"earthquake","target":{"side":"opp","pos":0}},{"kind":"pass"}]}"#;
    let r2 = reply(c.handle(&request("ur-1", 2, &turn_offer(), bad)));
    assert_ne!(note(&r2, "pair").and_then(|x| x.as_i64()), Some(p as i64), "the refused pair was given again");
    assert_eq!(note(&r2, "refusals").and_then(|x| x.as_i64()), Some(1));
    let r3 = reply(c.handle(&request("ur-1", 3, &turn_offer(), bad)));
    assert_eq!(note(&r3, "last_resort").and_then(|x| x.as_bool()), Some(true));
    assert_eq!(note(&r3, "refusals").and_then(|x| x.as_i64()), Some(2));
    assert_eq!(whats(&c).iter().filter(|w| w.as_str() == "session:order_unreadable").count(), 2);
}

#[test]
fn a_turn_request_the_reader_cannot_open_gets_no_orders() {
    // no line read yet
    let mut c = core_with(Box::new(TestOfferBoard), 2, 32);
    let _ = c.handle(&start("er-1"));
    let _ = reply(c.handle(&preview("er-1")));
    let r = reply(c.handle(&request("er-1", 1, &turn_offer(), "")));
    assert!(r.get("orders").is_none(), "orders with no position read: {}", r.to_string());
    assert_eq!(note(&r, "last_resort").and_then(|x| x.as_bool()), Some(true));
    // after the end
    let mut c = core_with(Box::new(TestOfferBoard), 2, 32);
    let _ = c.handle(&start("er-2"));
    let _ = reply(c.handle(&preview("er-2")));
    let _ = c.handle(&lines("er-2", &LEADS));
    let _ = c.handle(&j(r#"{"v":"0.1","battle":"er-2","type":"battle_end","result":"win"}"#));
    let r = reply(c.handle(&request("er-2", 1, &turn_offer(), "")));
    assert!(r.get("orders").is_none(), "orders after the end: {}", r.to_string());
}

#[test]
fn a_repeat_after_a_fallback_is_not_the_stored_reply() {
    let mut c = core_with(Box::new(TestOfferBoard), 3, 32);
    let _ = c.handle(&start("fb-1"));
    let _ = reply(c.handle(&preview("fb-1")));
    let _ = c.handle(&lines("fb-1", &LEADS));
    let o = ask(c.handle(&request("fb-1", 1, &turn_offer(), "")));
    let p = (0..N_PAIRS as u16).find(|&p| o.mask[p as usize] == 1).unwrap();
    let _ = reply(c.answer(1, PlayerAnswer { pair: p, ranking: vec![], notes: None }));
    let fb = j(r#"{"v":"0.1","battle":"fb-1","type":"lines","lines":[],"fallback":{"seq":1,"orders":[{"kind":"move","move":"fakeout","target":{"side":"opp","pos":0}},{"kind":"move","move":"woodhammer","target":{"side":"opp","pos":1}}],"reason":"timeout"}}"#);
    assert!(matches!(c.handle(&fb), Step::None));
    let again = c.handle(&request("fb-1", 1, &turn_offer(), ""));
    if let Step::Reply(r) = &again {
        assert_ne!(note(r, "repeated").and_then(|x| x.as_bool()), Some(true), "the stored answer was kept: {}", r.to_string());
    }
}

#[test]
fn our_hp_out_of_another_maximum_than_the_sheet_is_an_anomaly() {
    let mut c = core_with(Box::new(TestOfferBoard), 5, 32);
    let _ = c.handle(&start("hp-1"));
    let _ = reply(c.handle(&preview("hp-1")));
    let _ = c.handle(&lines("hp-1", &LEADS));
    assert!(whats(&c).is_empty(), "{:?}", whats(&c));
    let t1 = ["|", "|move|p2a: Garchomp|Dragon Claw|p1a: Incineroar", "|-damage|p1a: Incineroar|500/999", "|move|p2b: Ninetales-Alola|Moonblast|p1b: Rillaboom", "|-damage|p1b: Rillaboom|150/207", "|", "|upkeep", "|turn|2"];
    let _ = c.handle(&lines("hp-1", &t1));
    let _ = c.handle(&request("hp-1", 1, &turn_offer(), ""));
    let w = whats(&c);
    assert_eq!(w.iter().filter(|x| x.starts_with("session:own_hp_scale")).count(), 1, "{:?}", w);
    assert_eq!(c.hp_counts(), (0, 0));
}

#[test]
fn an_offer_naming_another_pokemon_is_an_anomaly() {
    let mut c = core_with(Box::new(TestOfferBoard), 6, 32);
    let _ = c.handle(&start("om-1"));
    let _ = reply(c.handle(&preview("om-1")));
    let _ = c.handle(&lines("om-1", &LEADS));
    let ok = c.handle(&request("om-1", 1, &turn_offer(), ""));
    assert!(matches!(ok, Step::Ask(_)));
    assert!(whats(&c).is_empty(), "{:?}", whats(&c));
    let mut c = core_with(Box::new(TestOfferBoard), 6, 32);
    let _ = c.handle(&start("om-2"));
    let _ = reply(c.handle(&preview("om-2")));
    let _ = c.handle(&lines("om-2", &LEADS));
    let wrong = [pos(Some("gengar"), &INC, &["sinistcha", "gengar"]), turn_offer()[1].clone()];
    let _ = c.handle(&request("om-2", 1, &wrong, ""));
    assert!(whats(&c).iter().any(|w| w == "session:offer_mon_differs"), "{:?}", whats(&c));
}
