//! The doubles live session core: a battle driven message by message (preview, lines, requests, refusals,
//! retries, repeats, fallbacks, a restart, the end), a mirrored side, cut battles, the masks of the two stand-in
//! boards and the shape of every reply. Battles and teams are made up.

use battle::json::Json;
use env::doubles::live::board::{cg_order, TestOfferBoard, TruthBoard};
use env::doubles::live::message::read_json;
use env::doubles::live::reply::{check_reply, ReplyKind};
use env::doubles::live::session::{episode_of, header, LiveConfig, LiveCore, MaskSource, PlayerAnswer, Step};
use env::ruleset::{Ruleset, DEFAULT_DOUBLES};
use env::teams::{mon_spec, Json as SetJson};
use players::doubles::layout::{move_action, pair, unpair, N_PAIRS, PASS, SWITCH0};

const TEAM: &str = r#"[
 {"species":"incineroar","item":"sitrusberry","ability":"intimidate","moves":["fakeout","flareblitz","throatchop","partingshot"],"nature":"impish","points":{"hp":32,"atk":0,"def":32,"spa":0,"spd":2,"spe":0},"stats":{"hp":202,"atk":135,"def":156,"spa":90,"spd":112,"spe":80},"gender":"M"},
 {"species":"rillaboom","item":"miracleseed","ability":"grassysurge","moves":["grassyglide","fakeout","woodhammer","highhorsepower"],"nature":"adamant","points":{"hp":32,"atk":32,"def":0,"spa":0,"spd":2,"spe":0},"stats":{"hp":207,"atk":194,"def":110,"spa":72,"spd":92,"spe":105},"gender":"M"},
 {"species":"sinistcha","item":"kasibberry","ability":"hospitality","moves":["matchagotcha","lifedew","ragepowder","shadowball"],"nature":"bold","points":{"hp":29,"atk":0,"def":14,"spa":0,"spd":23,"spe":0},"stats":{"hp":175,"atk":72,"def":154,"spa":141,"spd":123,"spe":90}},
 {"species":"whimsicott","item":"focussash","ability":"prankster","moves":["moonblast","tailwind","encore","protect"],"nature":"timid","points":{"hp":2,"atk":0,"def":0,"spa":32,"spd":0,"spe":32},"stats":{"hp":137,"atk":78,"def":105,"spa":129,"spd":95,"spe":184},"gender":"M"},
 {"species":"kingambit","item":"lifeorb","ability":"defiant","moves":["kowtowcleave","suckerpunch","swordsdance","protect"],"nature":"adamant","points":{"hp":32,"atk":32,"def":0,"spa":0,"spd":2,"spe":0},"stats":{"hp":207,"atk":205,"def":140,"spa":72,"spd":107,"spe":70},"gender":"F"},
 {"species":"gengar","item":"gengarite","ability":"cursedbody","moves":["protect","perishsong","shadowball","sludgebomb"],"nature":"modest","points":{"hp":2,"atk":0,"def":0,"spa":32,"spd":0,"spe":32},"stats":{"hp":137,"atk":76,"def":80,"spa":200,"spd":95,"spe":162},"gender":"F"}]"#;

const THEIRS: &str = r#"[
 {"species":"garchomp","item":"yacheberry","ability":"roughskin","moves":["earthquake","rockslide","dragonclaw","protect"],"nature":"jolly","evs":{"hp":2,"atk":32,"spe":32},"gender":"M"},
 {"species":"ninetalesalola","item":"lightclay","ability":"snowwarning","moves":["moonblast","blizzard","auroraveil","protect"],"nature":"timid","evs":{"hp":2,"spa":32,"spe":32},"gender":"F"},
 {"species":"excadrill","item":"focussash","ability":"moldbreaker","moves":["highhorsepower","ironhead","rockslide","protect"],"nature":"adamant","evs":{"hp":2,"atk":32,"spe":32},"gender":"M"},
 {"species":"corviknight","item":"leftovers","ability":"mirrorarmor","moves":["bravebird","bulkup","roost","tailwind"],"nature":"impish","evs":{"hp":32,"def":32,"spd":2},"gender":"M"},
 {"species":"arcaninehisui","item":"charcoal","ability":"intimidate","moves":["flareblitz","rockslide","extremespeed","protect"],"nature":"adamant","evs":{"hp":2,"atk":32,"spe":32},"gender":"M"},
 {"species":"glimmora","item":"sitrusberry","ability":"toxicdebris","moves":["meteorbeam","sludgebomb","earthpower","spikyshield"],"nature":"modest","evs":{"hp":2,"spa":32,"spe":32},"gender":"F"}]"#;

const PREVIEW: &str = r#"["garchomp","ninetalesalola","excadrill","corviknight","arcaninehisui","glimmora"]"#;

fn j(t: &str) -> Json {
    read_json(t).unwrap_or_else(|e| panic!("{} in {}", e, t))
}

fn start(tag: &str, seat: u8, team: &str, preview: &str, picks: Option<[u8; 4]>) -> Json {
    let p = picks.map_or(String::new(), |p| format!(r#","picks":[{},{},{},{}]"#, p[0], p[1], p[2], p[3]));
    j(&format!(r#"{{"v":"0.1","battle":"{}","type":"battle_start","seat":{},"own_team":{},"opp_preview":{}{}}}"#, tag, seat, team, preview, p))
}

fn lines(tag: &str, ls: &[&str]) -> Json {
    let q: Vec<String> = ls.iter().map(|l| format!("{:?}", l)).collect();
    j(&format!(r#"{{"v":"0.1","battle":"{}","type":"lines","lines":[{}]}}"#, tag, q.join(",")))
}

fn preview(tag: &str) -> Json {
    j(&format!(r#"{{"v":"0.1","battle":"{}","type":"preview_request","deadline_ms":45000}}"#, tag))
}

fn end(tag: &str, result: &str) -> Json {
    j(&format!(r#"{{"v":"0.1","battle":"{}","type":"battle_end","result":"{}"}}"#, tag, result))
}

fn status() -> Json {
    j(r#"{"v":"0.1","type":"status"}"#)
}

/// `pos(mon, moves, switches, mega, locked, pass)` of an offer.
fn pos(mon: Option<&str>, moves: &[&str], switches: &[&str], mega: bool, locked: bool, pass: bool) -> String {
    let q = |v: &[&str]| v.iter().map(|x| format!("{:?}", x)).collect::<Vec<_>>().join(",");
    format!(
        r#"{{"mon":{},"moves":[{}],"switches":[{}],"mega":{},"locked":{},"pass":{}}}"#,
        mon.map_or("null".into(), |m| format!("{:?}", m)),
        q(moves),
        q(switches),
        mega,
        locked,
        pass
    )
}

fn request(tag: &str, seq: i64, kind: &str, when: &str, offer: Option<[String; 2]>, extra: &str) -> Json {
    let o = offer.map_or(String::new(), |[a, b]| format!(r#","offer":{{"positions":[{},{}]}}"#, a, b));
    j(&format!(r#"{{"v":"0.1","battle":"{}","type":"decision_request","seq":{},"kind":"{}","when":"{}"{}{}}}"#, tag, seq, kind, when, o, extra))
}

const INC: [&str; 4] = ["fakeout", "flareblitz", "throatchop", "partingshot"];
const RIL: [&str; 4] = ["grassyglide", "fakeout", "woodhammer", "highhorsepower"];

/// The lines of the first turn of b-0001 (our seat p1, leads Incineroar and Rillaboom).
const LEADS_P1: [&str; 6] = [
    "|switch|p1a: Incineroar|Incineroar, L50, M|202/202",
    "|switch|p1b: Rillaboom|Rillaboom, L50, M|207/207",
    "|switch|p2a: Garchomp|Garchomp, L50, M|100/100",
    "|switch|p2b: Ninetales-Alola|Ninetales-Alola, L50, F|100/100",
    "|",
    "|turn|1",
];

fn turn_offer() -> [String; 2] {
    [pos(Some("incineroar"), &INC, &["sinistcha", "gengar"], false, false, false), pos(Some("rillaboom"), &RIL, &["sinistcha", "gengar"], false, false, false)]
}

fn core(board: &str, seed: u64) -> LiveCore {
    let mut cfg = LiveConfig::new(DEFAULT_DOUBLES);
    cfg.seed = seed;
    cfg.player = "test".into();
    let b: Box<dyn env::doubles::live::board::Versioner> = match board {
        "truth" => Box::new(truth(0, [[0, 1, 2, 5], [0, 1, 2, 3]])),
        _ => Box::new(TestOfferBoard),
    };
    LiveCore::new(cfg, b).unwrap()
}

/// The true sheets: ours from `TEAM` (points as stat points), theirs from `THEIRS`; `four` as played, ours
/// first.
fn truth(seat: usize, four: [[u8; 4]; 2]) -> TruthBoard {
    let ours: Vec<_> = j(TEAM)
        .as_arr()
        .unwrap()
        .iter()
        .map(|s| {
            let mut s = s.clone();
            let p = s.get("points").unwrap().clone();
            s.set("evs", p);
            mon_spec(&SetJson::parse(&s.to_string()).unwrap()).unwrap()
        })
        .collect();
    let theirs: Vec<_> = SetJson::parse(THEIRS).unwrap().as_arr().unwrap().iter().map(|s| mon_spec(s).unwrap()).collect();
    let mut teams = [ours, theirs];
    let mut order = [cg_order(four[0]), cg_order(four[1])];
    if seat == 1 {
        teams.swap(0, 1);
        order.swap(0, 1);
    }
    let ov = Ruleset::load(DEFAULT_DOUBLES).unwrap().overrides;
    TruthBoard { teams, order, overrides: ov }
}

fn core_on(board: TruthBoard, seed: u64) -> LiveCore {
    let mut cfg = LiveConfig::new(DEFAULT_DOUBLES);
    cfg.seed = seed;
    cfg.player = "test".into();
    LiveCore::new(cfg, Box::new(board)).unwrap()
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

fn kind_of(r: &Json) -> ReplyKind {
    check_reply(r).unwrap()
}

fn note<'a>(r: &'a Json, k: &str) -> Option<&'a Json> {
    r.get("notes").and_then(|n| n.get(k))
}

fn orders(r: &Json) -> String {
    r.get("orders").map_or("none".into(), |o| o.to_string())
}

fn legal(open: &env::doubles::live::session::Open) -> Vec<u16> {
    (0..N_PAIRS as u16).filter(|&p| open.mask[p as usize] == 1).collect()
}

/// A battle on its way to its first turn request: start (picks given), preview, the leads' lines.
fn to_turn_one(c: &mut LiveCore, tag: &str) {
    assert!(matches!(c.handle(&start(tag, 0, TEAM, PREVIEW, Some([0, 1, 2, 5]))), Step::None));
    let r = reply(c.handle(&preview(tag)));
    assert_eq!(r.get("picks").unwrap().to_string(), "[0,1,2,5]");
    assert_eq!(note(&r, "given").and_then(|x| x.as_bool()), Some(true));
    assert!(matches!(c.handle(&lines(tag, &LEADS_P1)), Step::None));
}

fn ask(s: Step) -> Box<env::doubles::live::session::Open> {
    match s {
        Step::Ask(o) => o,
        s => panic!("not an ask: {:?}", s),
    }
}

#[test]
fn a_turn_is_asked_answered_repeated_refused_and_retried() {
    let mut c = core("offer", 7);
    to_turn_one(&mut c, "b-1");
    let ev = c.take_events();
    assert_eq!(ev[0].get("hook").and_then(|h| h.as_str()), Some("new_battle"));
    assert!(ev.iter().any(|e| e.get("hook").and_then(|h| h.as_str()) == Some("observe_picks")));

    let o = ask(c.handle(&request("b-1", 1, "turn", "turn_start", Some(turn_offer()), "")));
    assert_eq!((o.seq, o.kind, o.turn, o.seat, o.own_four, o.own_mirror), (1, 1, 1, 0, [0, 1, 2, 5], false));
    assert_eq!(o.mask_source, MaskSource::Offer);
    // ten singles a position (four moves at either foe, two switches), less the pairs switching in one Pokémon
    let l = legal(&o);
    assert_eq!(l.len(), 98);
    assert!(l.iter().all(|&p| {
        let (a, b) = unpair(p);
        a != PASS && b != PASS && !(a >= SWITCH0 && a == b)
    }));
    assert!(c.open_request().is_some());

    let fake_left = move_action(0, 1, false);
    let hammer_right = move_action(2, 2, false);
    let glide_left = move_action(0, 1, false);
    let first = pair(fake_left, hammer_right);
    let second = pair(fake_left, glide_left);
    let r = reply(c.answer(1, PlayerAnswer { pair: first, ranking: vec![first, second], notes: Some(j(r#"{"v":0.25}"#)) }));
    assert_eq!(kind_of(&r), ReplyKind::Orders);
    assert_eq!(
        orders(&r),
        r#"[{"kind":"move","mega":false,"move":"fakeout","target":{"pos":0,"side":"opp"}},{"kind":"move","mega":false,"move":"woodhammer","target":{"pos":1,"side":"opp"}}]"#
    );
    assert_eq!(note(&r, "pair").and_then(|x| x.as_i64()), Some(first as i64));
    assert_eq!(note(&r, "legal").and_then(|x| x.as_i64()), Some(98));
    assert_eq!(note(&r, "mask_source").and_then(|x| x.as_str()), Some("offer"));
    assert_eq!(note(&r, "model").map(|m| m.to_string()), Some(r#"{"v":0.25}"#.into()));
    assert!(c.open_request().is_none());

    // the same seq again: the same orders, marked repeated; an older seq: no reply
    let again = reply(c.handle(&request("b-1", 1, "turn", "turn_start", Some(turn_offer()), "")));
    assert_eq!(orders(&again), orders(&r));
    assert_eq!(note(&again, "repeated").and_then(|x| x.as_bool()), Some(true));
    assert!(matches!(c.handle(&request("b-1", 0, "turn", "turn_start", None, "")), Step::None));

    // the game refuses Rillaboom's move: the player's next pair without it
    let refused = r#","refused":{"orders":[{"kind":"move","move":"fakeout","target":{"side":"opp","pos":0}},{"kind":"move","move":"woodhammer","target":{"side":"opp","pos":1}}],"position":1}"#;
    let r2 = reply(c.handle(&request("b-1", 2, "turn", "turn_start", None, refused)));
    assert_eq!(note(&r2, "pair").and_then(|x| x.as_i64()), Some(second as i64));
    assert_eq!(note(&r2, "refusals").and_then(|x| x.as_i64()), Some(1));
    let (pairs, removed, _) = c.refusal_memory();
    assert_eq!(pairs, vec![first]);
    assert_eq!(removed[1], vec![hammer_right]);

    // a retry: the last reply under the new seq
    let r3 = reply(c.handle(&request("b-1", 3, "turn", "turn_start", None, r#","retry":true"#)));
    assert_eq!(r3.get("seq").and_then(|x| x.as_i64()), Some(3));
    assert_eq!(orders(&r3), orders(&r2));

    // the second refusal, of a pair the ranking does not go past: the player is asked again
    let refused2 = r#","refused":{"orders":[{"kind":"move","move":"fakeout","target":{"side":"opp","pos":0}},{"kind":"move","move":"grassyglide","target":{"side":"opp","pos":0}}]}"#;
    let o4 = ask(c.handle(&request("b-1", 4, "turn", "turn_start", None, refused2)));
    assert_eq!(o4.refused, vec![first.min(second), first.max(second)]);
    let l4 = legal(&o4);
    assert_eq!(l4.len(), 98 - 10 - 1);
    // an answer outside the mask with nothing ranked: a seeded last-resort pair of the mask
    let r4 = reply(c.answer(4, PlayerAnswer { pair: first, ranking: vec![], notes: None }));
    assert_eq!(note(&r4, "last_resort").and_then(|x| x.as_bool()), Some(true));
    assert!(l4.contains(&(note(&r4, "pair").and_then(|x| x.as_i64()).unwrap() as u16)));
    assert!(c.anomalies().iter().any(|a| a.0 == "python"));

    // status mid-battle, then the end
    let s = reply(c.handle(&status()));
    assert_eq!(kind_of(&s), ReplyKind::Status);
    let st = s.get("status").unwrap();
    assert_eq!(st.get("battle").and_then(|x| x.as_str()), Some("b-1"));
    assert!(st.get("open_request").unwrap().is_null());
    assert_eq!(st.get("reader").and_then(|r| r.get("turn")).and_then(|x| x.as_i64()), Some(1));
    assert!(matches!(c.handle(&end("b-1", "win")), Step::None));
    let st = reply(c.handle(&status()));
    let st = st.get("status").unwrap();
    assert_eq!(st.get("ended").and_then(|x| x.as_bool()), Some(true));
    assert_eq!(st.get("reader").and_then(|r| r.get("result")).and_then(|x| x.as_str()), Some("p1"));
    let ev = c.take_events();
    assert_eq!(ev.last().and_then(|e| e.get("result")).and_then(|x| x.as_str()), Some("win"));
    assert!(ev.iter().filter(|e| e.get("hook").and_then(|h| h.as_str()) == Some("observe")).count() >= 1);
}

#[test]
fn a_mirrored_side_is_answered_in_the_game_letters() {
    // seat p2, the leads stand against roster order: game a is Rillaboom (roster 1), b is Incineroar (roster 0)
    // the true sheets, so that an ally is a target the mask holds
    let mut c = core_on(truth(1, [[1, 0, 5, 2], [0, 1, 2, 3]]), 7);
    assert!(matches!(c.handle(&start("b-2", 1, TEAM, PREVIEW, Some([1, 0, 5, 2]))), Step::None));
    let r = reply(c.handle(&preview("b-2")));
    assert_eq!(r.get("picks").unwrap().to_string(), "[1,0,5,2]");
    let ls = [
        "|switch|p1a: Garchomp|Garchomp, L50, M|100/100",
        "|switch|p1b: Ninetales-Alola|Ninetales-Alola, L50, F|100/100",
        "|switch|p2a: Rillaboom|Rillaboom, L50, M|207/207",
        "|switch|p2b: Incineroar|Incineroar, L50, M|202/202",
        "|",
        "|turn|1",
    ];
    assert!(matches!(c.handle(&lines("b-2", &ls)), Step::None));
    let offer = [pos(Some("rillaboom"), &RIL, &["sinistcha", "gengar"], false, false, false), pos(Some("incineroar"), &INC, &["sinistcha", "gengar"], false, false, false)];
    let o = ask(c.handle(&request("b-2", 1, "turn", "turn_start", Some(offer), "")));
    assert!(o.own_mirror);
    assert_eq!(o.mask_source, MaskSource::Offer);
    assert!(c.anomalies().is_empty(), "{:?}", c.anomalies());
    let l = legal(&o);
    assert!(l.contains(&pair(move_action(1, -2, false), move_action(1, 1, false))));
    // CG's left is Incineroar: Fake Out at their game a; CG's right is Rillaboom: Grassy Glide at their game b,
    // then the ally targets
    let p = pair(move_action(0, 1, false), move_action(0, 2, false));
    let r = reply(c.answer(1, PlayerAnswer { pair: p, ranking: vec![], notes: None }));
    assert_eq!(
        orders(&r),
        r#"[{"kind":"move","mega":false,"move":"grassyglide","target":{"pos":1,"side":"opp"}},{"kind":"move","mega":false,"move":"fakeout","target":{"pos":0,"side":"opp"}}]"#
    );
    // a refusal naming the game's position 0 (Rillaboom) removes CG's right single
    let refused = r#","refused":{"orders":[{"kind":"move","move":"grassyglide","target":{"side":"opp","pos":1}},{"kind":"move","move":"fakeout","target":{"side":"opp","pos":0}}],"position":0}"#;
    let o2 = ask(c.handle(&request("b-2", 2, "turn", "turn_start", None, refused)));
    assert_eq!(o2.refused, vec![p]);
    let (_, removed, _) = c.refusal_memory();
    assert_eq!(removed, [vec![], vec![move_action(0, 2, false)]]);
    // an ally target: CG's left (Incineroar) at its ally (CG's right, the game's a)
    let q = pair(move_action(1, -2, false), move_action(1, 1, false));
    let r2 = reply(c.answer(2, PlayerAnswer { pair: q, ranking: vec![], notes: None }));
    assert_eq!(note(&r2, "pair").and_then(|x| x.as_i64()), Some(q as i64));
    assert_eq!(
        orders(&r2),
        r#"[{"kind":"move","mega":false,"move":"fakeout","target":{"pos":0,"side":"opp"}},{"kind":"move","mega":false,"move":"flareblitz","target":{"pos":0,"side":"own"}}]"#
    );
}

#[test]
fn a_replace_with_one_choice_is_answered_without_the_player() {
    let mut c = core("offer", 3);
    to_turn_one(&mut c, "b-3");
    let _ = ask(c.handle(&request("b-3", 1, "turn", "turn_start", Some(turn_offer()), "")));
    let p = pair(move_action(0, 1, false), move_action(2, 2, false));
    let _ = reply(c.answer(1, PlayerAnswer { pair: p, ranking: vec![], notes: None }));
    let ls = [
        "|",
        "|move|p1a: Incineroar|Fake Out|p2a: Garchomp",
        "|-damage|p2a: Garchomp|88/100",
        "|cant|p2a: Garchomp|flinch",
        "|move|p2b: Ninetales-Alola|Moonblast|p1b: Rillaboom",
        "|-damage|p1b: Rillaboom|0 fnt",
        "|faint|p1b: Rillaboom",
        "|",
        "|upkeep",
    ];
    assert!(matches!(c.handle(&lines("b-3", &ls)), Step::None));
    assert!(c.corrections().is_empty(), "{:?}", c.corrections());
    let one = [pos(Some("incineroar"), &[], &[], false, false, true), pos(None, &[], &["gengar"], false, false, false)];
    let r = reply(c.handle(&request("b-3", 2, "replace", "end_of_turn", Some(one), "")));
    assert_eq!(note(&r, "single").and_then(|x| x.as_bool()), Some(true));
    assert_eq!(note(&r, "kind").and_then(|x| x.as_str()), Some("replace"));
    assert_eq!(orders(&r), r#"[{"kind":"pass"},{"kind":"switch","mon":"gengar"}]"#);
    // two choices: the player is asked, with only replace pairs in the mask
    let mut c2 = core("offer", 3);
    to_turn_one(&mut c2, "b-3");
    let _ = ask(c2.handle(&request("b-3", 1, "turn", "turn_start", Some(turn_offer()), "")));
    let _ = reply(c2.answer(1, PlayerAnswer { pair: p, ranking: vec![], notes: None }));
    let _ = c2.handle(&lines("b-3", &ls));
    let two = [pos(Some("incineroar"), &[], &[], false, false, true), pos(None, &[], &["sinistcha", "gengar"], false, false, false)];
    let o = ask(c2.handle(&request("b-3", 2, "replace", "end_of_turn", Some(two), "")));
    assert_eq!(o.kind, 2);
    assert_eq!(legal(&o), vec![pair(PASS, SWITCH0 + 2), pair(PASS, SWITCH0 + 3)]);
}

#[test]
fn the_true_sheets_give_the_mask_with_no_offer() {
    let mut c = core("truth", 11);
    to_turn_one(&mut c, "b-4");
    let o = ask(c.handle(&request("b-4", 1, "turn", "turn_start", None, "")));
    assert_eq!(o.mask_source, MaskSource::Derived);
    let l = legal(&o);
    assert!(!l.is_empty());
    // every pair holds a move or a switch of the board; Fake Out at Garchomp is among them
    assert!(l.contains(&pair(move_action(0, 1, false), move_action(1, 1, false))));
    // the offer cuts the same board: no switch offered, no switch in the mask
    let mut c = core("truth", 11);
    to_turn_one(&mut c, "b-4");
    let offer = [pos(Some("incineroar"), &INC, &[], false, false, false), pos(Some("rillaboom"), &RIL, &[], false, false, false)];
    let o2 = ask(c.handle(&request("b-4", 1, "turn", "turn_start", Some(offer), "")));
    assert_eq!(o2.mask_source, MaskSource::Offer);
    let l2 = legal(&o2);
    assert!(!l2.is_empty() && l2.len() < l.len());
    assert!(l2.iter().all(|&p| l.contains(&p)));
    assert!(l2.iter().all(|&p| {
        let (a, b) = unpair(p);
        a < SWITCH0 && b < SWITCH0
    }));
}

#[test]
fn a_locked_position_answers_forced() {
    let mut c = core("offer", 5);
    to_turn_one(&mut c, "b-5");
    let offer = [pos(Some("incineroar"), &INC, &["sinistcha", "gengar"], false, false, false), pos(Some("rillaboom"), &[], &[], false, true, false)];
    let o = ask(c.handle(&request("b-5", 1, "turn", "turn_start", Some(offer), "")));
    let l = legal(&o);
    assert_eq!(l.len(), 10);
    let r = reply(c.answer(1, PlayerAnswer { pair: l[0], ranking: vec![], notes: None }));
    let or = r.get("orders").unwrap().as_arr().unwrap();
    assert_eq!(or[1].get("kind").and_then(|k| k.as_str()), Some("forced"));
}

#[test]
fn cut_battles_get_no_orders() {
    // an own set with no nature
    let partial = TEAM.replacen(r#""nature":"impish","#, "", 1);
    let mut c = core("offer", 1);
    assert!(matches!(c.handle(&start("c-1", 0, &partial, PREVIEW, None)), Step::None));
    let r = reply(c.handle(&preview("c-1")));
    assert_eq!(kind_of(&r), ReplyKind::Cut);
    assert!(r.get("picks").is_none());
    let r = reply(c.handle(&request("c-1", 1, "turn", "turn_start", Some(turn_offer()), "")));
    assert_eq!(kind_of(&r), ReplyKind::Cut);
    let s = reply(c.handle(&status()));
    assert_eq!(s.get("status").and_then(|s| s.get("cut")).and_then(|c| c.get("why")).and_then(|w| w.as_str()), Some("own_team_incomplete"));

    // an unread preview entry
    let mut c = core("offer", 1);
    let _ = c.handle(&start("c-2", 0, TEAM, r#"["garchomp",null,"excadrill","corviknight","arcaninehisui","glimmora"]"#, None));
    let s = reply(c.handle(&status()));
    assert_eq!(s.get("status").and_then(|s| s.get("cut")).and_then(|c| c.get("why")).and_then(|w| w.as_str()), Some("preview_incomplete"));

    // Illusion in their preview
    let mut c = core("offer", 1);
    let _ = c.handle(&start("c-3", 0, TEAM, r#"["garchomp","zoroark","excadrill","corviknight","arcaninehisui","glimmora"]"#, Some([0, 1, 2, 5])));
    let r = reply(c.handle(&request("c-3", 1, "turn", "turn_start", None, "")));
    assert_eq!(kind_of(&r), ReplyKind::Cut);
    let s = reply(c.handle(&status()));
    let st = s.get("status").unwrap();
    assert_eq!(st.get("cut").and_then(|c| c.get("why")).and_then(|w| w.as_str()), Some("refused:illusion"));
    assert_eq!(st.get("reader").and_then(|r| r.get("refused")).and_then(|w| w.as_str()), Some("illusion"));

    // a showteam line mid-battle: the request after it is cut
    let mut c = core("offer", 1);
    to_turn_one(&mut c, "c-4");
    let _ = c.handle(&lines("c-4", &["|showteam|p2|Garchomp||yacheberry|roughskin|earthquake|||||||"]));
    let r = reply(c.handle(&request("c-4", 1, "turn", "turn_start", Some(turn_offer()), "")));
    assert_eq!(kind_of(&r), ReplyKind::Cut);
    assert_eq!(note(&r, "turn").and_then(|x| x.as_i64()), Some(1));
    let s = reply(c.handle(&status()));
    assert_eq!(s.get("status").and_then(|s| s.get("cut")).and_then(|c| c.get("why")).and_then(|w| w.as_str()), Some("showteam"));

    // a line the reader cannot place: their side shows a Pokémon not in their preview
    let mut c = core("offer", 1);
    to_turn_one(&mut c, "c-5");
    let _ = c.handle(&lines("c-5", &["|", "|switch|p2a: Pikachu|Pikachu, L50, M|100/100", "|", "|upkeep", "|turn|2"]));
    let r = reply(c.handle(&request("c-5", 1, "turn", "turn_start", Some(turn_offer()), "")));
    assert_eq!(kind_of(&r), ReplyKind::Cut);
    let s = reply(c.handle(&status()));
    let st = s.get("status").unwrap();
    assert_eq!(st.get("cut").and_then(|c| c.get("why")).and_then(|w| w.as_str()), Some("unplaced"));
    assert_eq!(st.get("reader").and_then(|r| r.get("unplaced")).and_then(|x| x.as_i64()), Some(1));
}

#[test]
fn errors_are_replies() {
    let mut c = core("offer", 1);
    let e = reply(c.handle_text("{not json"));
    assert_eq!(kind_of(&e), ReplyKind::Error);
    // a message for a battle not held
    let e = reply(c.handle(&preview("nope")));
    assert_eq!(e.get("error").and_then(|x| x.get("code")).and_then(|x| x.as_str()), Some("no_battle"));
    // an answer to no open request is nothing
    assert!(matches!(c.answer(9, PlayerAnswer::default()), Step::None));
    let s = reply(c.handle(&status()));
    assert!(s.get("status").and_then(|s| s.get("battle")).unwrap().is_null());
}

#[test]
fn the_random_picker_is_seeded_and_answers_in_roster_order() {
    let run = |seed: u64, tag: &str| {
        let mut c = core("offer", seed);
        let _ = c.handle(&start(tag, 0, TEAM, PREVIEW, None));
        reply(c.handle(&preview(tag)))
    };
    let a = run(5, "p-1");
    assert_eq!(kind_of(&a), ReplyKind::Picks);
    assert_eq!(a.to_string(), run(5, "p-1").to_string());
    let p: Vec<i64> = a.get("picks").unwrap().as_arr().unwrap().iter().map(|x| x.as_i64().unwrap()).collect();
    assert!(p[0] < p[1] && p[2] < p[3]);
    let seen: std::collections::BTreeSet<String> = (0..20).map(|s| run(s, "p-1").get("picks").unwrap().to_string()).collect();
    assert!(seen.len() > 1);
    assert_ne!(episode_of(5, "p-1"), episode_of(5, "p-2"));
    // another picker name is asked of the caller
    let mut cfg = LiveConfig::new(DEFAULT_DOUBLES);
    cfg.picker = "mine".into();
    let mut c = LiveCore::new(cfg, Box::new(TestOfferBoard)).unwrap();
    let _ = c.handle(&start("p-3", 0, TEAM, PREVIEW, None));
    match c.handle(&preview("p-3")) {
        Step::AskPicks { battle, .. } => assert_eq!(battle, "p-3"),
        s => panic!("{:?}", s),
    }
    let r = reply(c.answer_picks([5, 2, 4, 0], Json::Null));
    assert_eq!(r.get("picks").unwrap().to_string(), "[2,5,0,4]");
}

#[test]
fn a_fallback_closes_the_open_request_and_a_restart_replays() {
    let mut c = core("offer", 9);
    to_turn_one(&mut c, "b-6");
    let _ = ask(c.handle(&request("b-6", 1, "turn", "turn_start", Some(turn_offer()), "")));
    let _ = c.take_events();
    let fb = j(r#"{"v":"0.1","battle":"b-6","type":"lines","lines":["|"],"fallback":{"seq":1,"orders":[{"kind":"move","move":"fakeout","target":{"side":"opp","pos":0}},{"kind":"move","move":"woodhammer","target":{"side":"opp","pos":1}}],"reason":"timeout"}}"#);
    assert!(matches!(c.handle(&fb), Step::None));
    assert!(c.open_request().is_none());
    let ev = c.take_events();
    let ob = ev.iter().find(|e| e.get("how").and_then(|h| h.as_str()) == Some("fallback")).expect("an observe of the fallback");
    assert_eq!(ob.get("pair").and_then(|x| x.as_i64()), Some(pair(move_action(0, 1, false), move_action(2, 2, false)) as i64));
    // the lines then show another move of ours than the one recorded: a correction
    let _ = c.handle(&lines("b-6", &["|move|p1a: Incineroar|Flare Blitz|p2a: Garchomp", "|-damage|p2a: Garchomp|50/100"]));
    assert_eq!(c.corrections().len(), 1);

    // a restart: the same battle again, the preview and the first request replayed with what was played
    let _ = c.handle(&start("b-6", 0, TEAM, PREVIEW, None));
    assert_eq!(c.restarts(), 1);
    let ev = c.take_events();
    assert_eq!(ev[0].get("resend").and_then(|x| x.as_bool()), Some(true));
    let r = reply(c.handle(&j(r#"{"v":"0.1","battle":"b-6","type":"preview_request","replay":true,"played":{"picks":[0,1,2,5]}}"#)));
    assert_eq!(r.get("picks").unwrap().to_string(), "[0,1,2,5]");
    let _ = c.handle(&lines("b-6", &LEADS_P1));
    let played = r#","replay":true,"played":{"orders":[{"kind":"move","move":"fakeout","target":{"side":"opp","pos":0},"mega":false},{"kind":"move","move":"woodhammer","target":{"side":"opp","pos":1},"mega":false}]}"#;
    let r = reply(c.handle(&request("b-6", 1, "turn", "turn_start", Some(turn_offer()), played)));
    assert_eq!(note(&r, "replayed").and_then(|x| x.as_bool()), Some(true), "{} {:?}", r.to_string(), c.anomalies());
    assert_eq!(note(&r, "pair").and_then(|x| x.as_i64()), None);
    assert!(r.get("orders").is_some());
}

#[test]
fn picks_are_read_from_the_lines_when_none_came() {
    let mut c = core("offer", 2);
    let _ = c.handle(&start("b-7", 0, TEAM, PREVIEW, None));
    let _ = c.handle(&lines("b-7", &LEADS_P1));
    let o = ask(c.handle(&request("b-7", 1, "turn", "turn_start", Some(turn_offer()), "")));
    assert_eq!(&o.own_four[..2], &[0, 1]);
    assert!(c.corrections().iter().any(|x| x.1.contains("picks")));
}

#[test]
fn the_same_messages_give_the_same_replies_and_the_log_holds_them() {
    let dir = std::env::temp_dir().join(format!("cg-live-session-{}", std::process::id()));
    let run = |log: bool| {
        let mut cfg = LiveConfig::new(DEFAULT_DOUBLES);
        cfg.seed = 4;
        if log {
            cfg.log_dir = Some(dir.clone());
        }
        let mut c = LiveCore::new(cfg, Box::new(TestOfferBoard)).unwrap();
        let mut out = Vec::new();
        let _ = c.handle(&start("b-8", 0, TEAM, PREVIEW, None));
        out.push(reply(c.handle(&preview("b-8"))).to_string());
        // the runner brought another four than CG's picks: the reader starts again on them
        let mut m = lines("b-8", &LEADS_P1);
        m.set("fallback", j(r#"{"picks":[0,1,2,5],"reason":"runner chose"}"#));
        let _ = c.handle(&m);
        assert!(c.anomalies().is_empty(), "{:?}", c.anomalies());
        let o = ask(c.handle(&request("b-8", 1, "turn", "turn_start", Some(turn_offer()), "")));
        // an answer of no pair: the seeded last resort
        out.push(reply(c.answer(o.seq, PlayerAnswer { pair: N_PAIRS as u16, ranking: vec![], notes: None })).to_string());
        let _ = c.handle(&end("b-8", "loss"));
        out
    };
    let a = run(true);
    assert_eq!(a, run(false));
    let text = std::fs::read_to_string(dir.join("b-8.jsonl")).unwrap();
    assert!(text.lines().count() >= 6);
    assert!(text.lines().all(|l| read_json(l).is_ok()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_header_is_six_pokes_a_side() {
    use env::doubles::live::message::{parse_text, Body, Tables};
    let Body::BattleStart { own_team: team, .. } = parse_text(&start("h", 0, TEAM, PREVIEW, None).to_string(), &Tables).unwrap().body else { panic!() };
    let h = header(0, &team, &[Some("garchomp".into()), Some("ninetalesalola".into()), None, None, None, None]);
    assert_eq!(h.len(), 14);
    assert_eq!(h[0], "|poke|p1|Incineroar, L50, M|");
    assert_eq!(h[7], "|poke|p2|Ninetales-Alola, L50|");
    assert_eq!(&h[12..], &["|teampreview|4".to_string(), "|start".to_string()]);
}

#[test]
fn hp_in_another_form_is_counted_and_a_stale_seq_is_noted() {
    let mut c = core("offer", 3);
    to_turn_one(&mut c, "b-hp");
    let o = ask(c.handle(&request("b-hp", 4, "turn", "turn_start", Some(turn_offer()), "")));
    let p = legal(&o)[0];
    let _ = reply(c.answer(4, PlayerAnswer { pair: p, ranking: vec![], notes: None }));
    // an older seq: no reply, counted
    assert!(matches!(c.handle(&request("b-hp", 2, "turn", "turn_start", Some(turn_offer()), "")), Step::None));
    assert!(matches!(
        c.handle(&lines(
            "b-hp",
            &[
                "|",
                "|move|p1a: Incineroar|Fake Out|p2a: Garchomp",
                "|-damage|p2a: Garchomp|900/1000",
                "|cant|p2a: Garchomp|flinch",
                "|move|p1b: Rillaboom|Wood Hammer|p2b: Ninetales-Alola",
                "|-damage|p2b: Ninetales-Alola|40/100",
                "|-damage|p1b: Rillaboom|90/100|[from] Recoil",
                "|",
                "|upkeep",
                "|turn|2",
            ]
        )),
        Step::None
    ));
    // ours as a percent is counted; theirs out of 1000 is an anomaly
    assert_eq!(c.hp_counts(), (1, 1));
    assert!(c.anomalies().iter().any(|(src, _, w)| src == "session" && w.starts_with("their_hp_scale")));
    let st = c.status(None);
    println!("cut after the scale line: {}", st.get("status").unwrap().get("cut").unwrap().to_string());
    let o = ask(c.handle(&request("b-hp", 6, "turn", "turn_start", Some(turn_offer()), "")));
    let p = legal(&o)[0];
    let r = reply(c.answer(6, PlayerAnswer { pair: p, ranking: vec![], notes: None }));
    assert_eq!(note(&r, "stale").and_then(|x| x.as_i64()), Some(1));
}

#[test]
fn a_recharging_position_is_forced_with_no_move() {
    let mut c = core("truth", 11);
    to_turn_one(&mut c, "b-rc");
    let ls = ["|", "|-mustrecharge|p1a: Incineroar", "|", "|upkeep", "|turn|2"];
    assert!(matches!(c.handle(&lines("b-rc", &ls)), Step::None));
    let o = ask(c.handle(&request("b-rc", 1, "turn", "turn_start", None, "")));
    let p = legal(&o)[0];
    let r = reply(c.answer(1, PlayerAnswer { pair: p, ranking: vec![], notes: None }));
    // the left position's only choice is the forced one, written with no move: a recharge is no move of the set
    assert_eq!(unpair(p).0, 2, "{}", r.to_string());
    let o0 = r.get("orders").unwrap().as_arr().unwrap()[0].to_string();
    assert_eq!(o0, r#"{"kind":"forced"}"#);
}

#[test]
fn a_replayed_reply_with_no_orders_carries_the_running_counts() {
    let mut c = core("truth", 12);
    assert!(matches!(c.handle(&start("b-rp", 0, TEAM, PREVIEW, Some([0, 1, 2, 5]))), Step::None));
    let _ = reply(c.handle(&preview("b-rp")));
    let mut ls = vec!["|gametype|doubles", "|gen|9"];
    ls.extend(LEADS_P1);
    assert!(matches!(c.handle(&lines("b-rp", &ls)), Step::None));
    let r = reply(c.handle(&request("b-rp", 1, "turn", "turn_start", None, r#","replay":true"#)));
    assert!(r.get("orders").is_none());
    assert_eq!(r.get("replayed").and_then(|x| x.as_bool()), Some(true));
    assert_eq!(note(&r, "replayed").and_then(|x| x.as_bool()), Some(true));
    assert_eq!(note(&r, "header_lines").and_then(|x| x.as_i64()), Some(2));
    // counts at 0 are left out, as on an orders reply
    assert!(note(&r, "stale").is_none() && note(&r, "structure_missing").is_none());
}
