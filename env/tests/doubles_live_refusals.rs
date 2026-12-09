//! The refusal loop and the trap memory of the doubles live session: a replayed refusal rebuilds the memory
//! without the player, a refused switch is remembered while their field stands (turn requests only), the
//! last-resort pair avoids the refused singles, and the offer's lock flag decides a forced order. Battles and
//! teams are made up.

use battle::json::Json;
use env::doubles::live::board::TestOfferBoard;
use env::doubles::live::message::read_json;
use env::doubles::live::reply::check_reply;
use env::doubles::live::session::{LiveConfig, LiveCore, Open, PlayerAnswer, Step};
use env::ruleset::DEFAULT_DOUBLES;
use players::doubles::layout::{move_action, pair, unpair, N_PAIRS, PASS, SWITCH0};

const INC_SET: &str = r#"{"species":"incineroar","item":"sitrusberry","ability":"intimidate","moves":["fakeout","flareblitz","throatchop","partingshot"],"nature":"impish","points":{"hp":32,"atk":0,"def":32,"spa":0,"spd":2,"spe":0},"stats":{"hp":202,"atk":135,"def":156,"spa":90,"spd":112,"spe":80},"gender":"M"}"#;
const RIL_SET: &str = r#"{"species":"rillaboom","item":"miracleseed","ability":"grassysurge","moves":["grassyglide","fakeout","woodhammer","highhorsepower"],"nature":"adamant","points":{"hp":32,"atk":32,"def":0,"spa":0,"spd":2,"spe":0},"stats":{"hp":207,"atk":194,"def":110,"spa":72,"spd":92,"spe":105},"gender":"M"}"#;
const CHOMP_SET: &str = r#"{"species":"garchomp","item":"yacheberry","ability":"roughskin","moves":["outrage","earthquake","rockslide","protect"],"nature":"jolly","points":{"hp":2,"atk":32,"def":0,"spa":0,"spd":0,"spe":32},"stats":{"hp":185,"atk":182,"def":115,"spa":90,"spd":105,"spe":169},"gender":"M"}"#;
const REST: &str = r#"
 {"species":"sinistcha","item":"kasibberry","ability":"hospitality","moves":["matchagotcha","lifedew","ragepowder","shadowball"],"nature":"bold","points":{"hp":29,"atk":0,"def":14,"spa":0,"spd":23,"spe":0},"stats":{"hp":175,"atk":72,"def":154,"spa":141,"spd":123,"spe":90}},
 {"species":"whimsicott","item":"focussash","ability":"prankster","moves":["moonblast","tailwind","encore","protect"],"nature":"timid","points":{"hp":2,"atk":0,"def":0,"spa":32,"spd":0,"spe":32},"stats":{"hp":137,"atk":78,"def":105,"spa":129,"spd":95,"spe":184},"gender":"M"},
 {"species":"kingambit","item":"lifeorb","ability":"defiant","moves":["kowtowcleave","suckerpunch","swordsdance","protect"],"nature":"adamant","points":{"hp":32,"atk":32,"def":0,"spa":0,"spd":2,"spe":0},"stats":{"hp":207,"atk":205,"def":140,"spa":72,"spd":107,"spe":70},"gender":"F"},
 {"species":"gengar","item":"gengarite","ability":"cursedbody","moves":["protect","perishsong","shadowball","sludgebomb"],"nature":"modest","points":{"hp":2,"atk":0,"def":0,"spa":32,"spd":0,"spe":32},"stats":{"hp":137,"atk":76,"def":80,"spa":200,"spd":95,"spe":162},"gender":"F"}"#;

const PREVIEW: &str = r#"["garchomp","ninetalesalola","excadrill","corviknight","arcaninehisui","glimmora"]"#;

const INC: [&str; 4] = ["fakeout", "flareblitz", "throatchop", "partingshot"];
const RIL: [&str; 4] = ["grassyglide", "fakeout", "woodhammer", "highhorsepower"];
const SIN: [&str; 4] = ["matchagotcha", "lifedew", "ragepowder", "shadowball"];
const CHOMP: [&str; 4] = ["outrage", "earthquake", "rockslide", "protect"];

/// Our team: Incineroar, the second Pokémon given, then Sinistcha, Whimsicott, Kingambit and Gengar.
fn team(second: &str) -> String {
    format!("[{},{},{}]", INC_SET, second, REST)
}

fn j(t: &str) -> Json {
    read_json(t).unwrap_or_else(|e| panic!("{} in {}", e, t))
}

fn start(tag: &str, team: &str) -> Json {
    j(&format!(r#"{{"v":"0.1","battle":"{}","type":"battle_start","seat":0,"own_team":{},"opp_preview":{},"picks":[0,1,2,5]}}"#, tag, team, PREVIEW))
}

fn preview(tag: &str, replay: bool) -> Json {
    let r = if replay { r#","replay":true"# } else { "" };
    j(&format!(r#"{{"v":"0.1","battle":"{}","type":"preview_request"{}}}"#, tag, r))
}

fn lines(tag: &str, ls: &[&str]) -> Json {
    let q: Vec<String> = ls.iter().map(|l| format!("{:?}", l)).collect();
    j(&format!(r#"{{"v":"0.1","battle":"{}","type":"lines","lines":[{}]}}"#, tag, q.join(",")))
}

fn pos(mon: Option<&str>, moves: &[&str], switches: &[&str], locked: bool, pass: bool) -> String {
    let q = |v: &[&str]| v.iter().map(|x| format!("{:?}", x)).collect::<Vec<_>>().join(",");
    format!(r#"{{"mon":{},"moves":[{}],"switches":[{}],"mega":false,"locked":{},"pass":{}}}"#, mon.map_or("null".into(), |m| format!("{:?}", m)), q(moves), q(switches), locked, pass)
}

fn request(tag: &str, seq: i64, kind: &str, when: &str, offer: &[String; 2], extra: &str) -> Json {
    j(&format!(
        r#"{{"v":"0.1","battle":"{}","type":"decision_request","seq":{},"kind":"{}","when":"{}","offer":{{"positions":[{},{}]}}{}}}"#,
        tag, seq, kind, when, offer[0], offer[1], extra
    ))
}

fn core(seed: u64, max_refusals: usize) -> LiveCore {
    let mut cfg = LiveConfig::new(DEFAULT_DOUBLES);
    cfg.seed = seed;
    cfg.player = "test".into();
    cfg.max_refusals = max_refusals;
    LiveCore::new(cfg, Box::new(TestOfferBoard)).unwrap()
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

fn legal(o: &Open) -> Vec<u16> {
    (0..N_PAIRS as u16).filter(|&p| o.mask[p as usize] == 1).collect()
}

const LEADS: [&str; 6] = [
    "|switch|p1a: Incineroar|Incineroar, L50, M|202/202",
    "|switch|p1b: Rillaboom|Rillaboom, L50, M|207/207",
    "|switch|p2a: Garchomp|Garchomp, L50, M|100/100",
    "|switch|p2b: Ninetales-Alola|Ninetales-Alola, L50, F|100/100",
    "|",
    "|turn|1",
];

fn turn_offer() -> [String; 2] {
    [pos(Some("incineroar"), &INC, &["sinistcha", "gengar"], false, false), pos(Some("rillaboom"), &RIL, &["sinistcha", "gengar"], false, false)]
}

/// The orders of a pair as a refusal names them (Fake Out at their a, Rillaboom switching to Gengar).
const REFUSED_SWITCH: &str = r#","refused":{"orders":[{"kind":"move","move":"fakeout","target":{"side":"opp","pos":0}},{"kind":"switch","mon":"gengar"}],"position":1}"#;

#[test]
fn a_replayed_refusal_rebuilds_the_memory_without_the_player() {
    let t = team(RIL_SET);
    let fake = move_action(0, 1, false);
    let to_gengar = SWITCH0 + 3;
    let glide_b = move_action(0, 2, false);
    let mut a = core(5, 32);
    assert!(matches!(a.handle(&start("r-1", &t)), Step::None));
    let _ = reply(a.handle(&preview("r-1", false)));
    let _ = a.handle(&lines("r-1", &LEADS));
    let o = ask(a.handle(&request("r-1", 1, "turn", "turn_start", &turn_offer(), "")));
    let first = pair(fake, to_gengar);
    assert!(legal(&o).contains(&first));
    let _ = reply(a.answer(1, PlayerAnswer { pair: first, ranking: vec![first, pair(fake, glide_b)], notes: None }));
    let r2 = reply(a.handle(&request("r-1", 2, "turn", "turn_start", &turn_offer(), REFUSED_SWITCH)));
    assert_eq!(note(&r2, "pair").and_then(|x| x.as_i64()), Some(pair(fake, glide_b) as i64));
    assert_eq!(note(&r2, "replaced").and_then(|x| x.as_bool()), Some(true));
    let mem = a.refusal_memory();
    assert_eq!(mem.0, vec![first]);
    assert_eq!(mem.1[1], vec![to_gengar]);

    // the session dropped: every message again, the requests marked replayed, the refused one without played
    let mut b = core(5, 32);
    let _ = b.handle(&start("r-1", &t));
    let _ = reply(b.handle(&preview("r-1", true)));
    let _ = b.handle(&lines("r-1", &LEADS));
    let r1 = reply(b.handle(&request("r-1", 1, "turn", "turn_start", &turn_offer(), r#","replay":true"#)));
    assert!(r1.get("orders").is_none());
    let replayed = format!(r#"{},"replay":true"#, REFUSED_SWITCH);
    let rb = reply(b.handle(&request("r-1", 2, "turn", "turn_start", &turn_offer(), &replayed)));
    assert!(rb.get("orders").is_none());
    assert_eq!(rb.get("replayed").and_then(|x| x.as_bool()), Some(true));
    assert_eq!(b.refusal_memory(), mem);
    assert!(b.anomalies().is_empty(), "{:?}", b.anomalies());
}

#[test]
fn a_refused_switch_is_remembered_at_turns_while_their_field_stands() {
    let t = team(RIL_SET);
    let fake = move_action(0, 1, false);
    let glide_b = move_action(0, 2, false);
    let to_gengar = SWITCH0 + 3;
    let mut c = core(6, 32);
    let _ = c.handle(&start("r-2", &t));
    let _ = reply(c.handle(&preview("r-2", false)));
    let _ = c.handle(&lines("r-2", &LEADS));
    let _ = ask(c.handle(&request("r-2", 1, "turn", "turn_start", &turn_offer(), "")));
    let played = pair(fake, glide_b);
    let _ = reply(c.answer(1, PlayerAnswer { pair: pair(fake, to_gengar), ranking: vec![pair(fake, to_gengar), played], notes: None }));
    let r = reply(c.handle(&request("r-2", 2, "turn", "turn_start", &turn_offer(), REFUSED_SWITCH)));
    assert_eq!(note(&r, "pair").and_then(|x| x.as_i64()), Some(played as i64));
    assert_eq!(c.refusal_memory().2[1], Some(to_gengar));
    let turn1 = [
        "|",
        "|move|p1a: Incineroar|Fake Out|p2a: Garchomp",
        "|-damage|p2a: Garchomp|88/100",
        "|cant|p2a: Garchomp|flinch",
        "|move|p1b: Rillaboom|Grassy Glide|p2b: Ninetales-Alola",
        "|-damage|p2b: Ninetales-Alola|70/100",
        "|move|p2b: Ninetales-Alola|Moonblast|p1a: Incineroar",
        "|-damage|p1a: Incineroar|150/202",
        "|",
        "|upkeep",
        "|turn|2",
    ];
    let _ = c.handle(&lines("r-2", &turn1));
    // the same foes: Rillaboom's switch to Gengar is not offered at the next turn
    let o = ask(c.handle(&request("r-2", 3, "turn", "turn_start", &turn_offer(), "")));
    let l = legal(&o);
    assert!(l.iter().all(|&p| unpair(p).1 != to_gengar), "the remembered switch is offered");
    assert!(l.iter().any(|&p| unpair(p).1 == SWITCH0 + 2));
    assert!(l.iter().any(|&p| unpair(p).0 == SWITCH0 + 3));
    let flare = move_action(1, 1, false);
    let _ = reply(c.answer(3, PlayerAnswer { pair: pair(flare, glide_b), ranking: vec![], notes: None }));
    let turn2 = [
        "|",
        "|move|p2b: Ninetales-Alola|Moonblast|p1b: Rillaboom",
        "|-damage|p1b: Rillaboom|0 fnt",
        "|faint|p1b: Rillaboom",
        "|move|p1a: Incineroar|Flare Blitz|p2a: Garchomp",
        "|-damage|p2a: Garchomp|30/100",
        "|-damage|p1a: Incineroar|120/202|[from] Recoil",
        "|",
        "|upkeep",
    ];
    let _ = c.handle(&lines("r-2", &turn2));
    // a replace is no trap: Gengar is offered to the fainted position
    let rep = [pos(Some("incineroar"), &[], &[], false, true), pos(None, &[], &["sinistcha", "gengar"], false, false)];
    let o = ask(c.handle(&request("r-2", 4, "replace", "end_of_turn", &rep, "")));
    assert_eq!(legal(&o), vec![pair(PASS, SWITCH0 + 2), pair(PASS, SWITCH0 + 3)]);
    let _ = reply(c.answer(4, PlayerAnswer { pair: pair(PASS, SWITCH0 + 2), ranking: vec![], notes: None }));
    let _ = c.handle(&lines("r-2", &["|switch|p1b: Sinistcha|Sinistcha, L50|175/175", "|turn|3"]));
    let t3 = [pos(Some("incineroar"), &INC, &["gengar"], false, false), pos(Some("sinistcha"), &SIN, &["gengar"], false, false)];
    let o = ask(c.handle(&request("r-2", 5, "turn", "turn_start", &t3, "")));
    assert!(legal(&o).iter().all(|&p| unpair(p).1 != to_gengar), "the memory ended while their field stood");
    let _ = reply(c.answer(5, PlayerAnswer { pair: pair(move_action(1, 1, false), move_action(3, 1, false)), ranking: vec![], notes: None }));
    let turn3 = [
        "|",
        "|switch|p2a: Excadrill|Excadrill, L50, M|100/100",
        "|move|p1a: Incineroar|Flare Blitz|p2a: Excadrill",
        "|-supereffective|p2a: Excadrill",
        "|-damage|p2a: Excadrill|20/100",
        "|-damage|p1a: Incineroar|90/202|[from] Recoil",
        "|move|p1b: Sinistcha|Shadow Ball|p2a: Excadrill",
        "|-damage|p2a: Excadrill|5/100",
        "|",
        "|upkeep",
        "|turn|4",
    ];
    let _ = c.handle(&lines("r-2", &turn3));
    // a foe came in: the memory ends and the switch is offered again
    let o = ask(c.handle(&request("r-2", 6, "turn", "turn_start", &t3, "")));
    assert!(legal(&o).iter().any(|&p| unpair(p).1 == to_gengar));
    assert_eq!(c.refusal_memory().2, [None, None]);
    assert!(c.anomalies().is_empty(), "{:?}", c.anomalies());
}

#[test]
fn the_last_resort_avoids_the_refused_singles() {
    let t = team(RIL_SET);
    let fake = move_action(0, 1, false);
    let mut c = core(8, 3);
    let _ = c.handle(&start("r-3", &t));
    let _ = reply(c.handle(&preview("r-3", false)));
    let _ = c.handle(&lines("r-3", &LEADS));
    let o = ask(c.handle(&request("r-3", 1, "turn", "turn_start", &turn_offer(), "")));
    // three pairs of Fake Out at their a, each refused with no position
    let at_foe = |r: u16| r < 20 && (3..5).contains(&(r % 5));
    let ranked: Vec<u16> = legal(&o).into_iter().filter(|&p| unpair(p).0 == fake && at_foe(unpair(p).1)).take(3).collect();
    assert_eq!(ranked.len(), 3);
    let _ = reply(c.answer(1, PlayerAnswer { pair: ranked[0], ranking: ranked.clone(), notes: None }));
    let order = |p: u16| {
        let (_, r) = unpair(p);
        format!(
            r#","refused":{{"orders":[{{"kind":"move","move":"fakeout","target":{{"side":"opp","pos":0}}}},{{"kind":"move","move":"{}","target":{{"side":"opp","pos":{}}}}}]}}"#,
            RIL[(r / 5) as usize],
            r % 5 - 3
        )
    };
    let mut last = None;
    for (k, &p) in ranked.iter().enumerate() {
        last = Some(reply(c.handle(&request("r-3", 2 + k as i64, "turn", "turn_start", &turn_offer(), &order(p)))));
    }
    let r = last.unwrap();
    assert_eq!(note(&r, "last_resort").and_then(|x| x.as_bool()), Some(true));
    assert_eq!(note(&r, "refusals").and_then(|x| x.as_i64()), Some(3));
    let p = note(&r, "pair").and_then(|x| x.as_i64()).unwrap() as u16;
    let (l, rr) = unpair(p);
    assert_ne!(l, fake);
    assert!(ranked.iter().all(|&x| unpair(x).1 != rr));
    // the same messages on a fresh session: the same seeded pair
    let mut c2 = core(8, 3);
    let _ = c2.handle(&start("r-3", &t));
    let _ = reply(c2.handle(&preview("r-3", false)));
    let _ = c2.handle(&lines("r-3", &LEADS));
    let _ = ask(c2.handle(&request("r-3", 1, "turn", "turn_start", &turn_offer(), "")));
    let _ = reply(c2.answer(1, PlayerAnswer { pair: ranked[0], ranking: ranked.clone(), notes: None }));
    let mut last2 = None;
    for (k, &q) in ranked.iter().enumerate() {
        last2 = Some(reply(c2.handle(&request("r-3", 2 + k as i64, "turn", "turn_start", &turn_offer(), &order(q)))));
    }
    assert_eq!(last2.unwrap().to_string(), r.to_string());
}

#[test]
fn the_offer_decides_a_lock_the_record_still_holds() {
    let t = team(CHOMP_SET);
    let leads = [
        "|switch|p1a: Incineroar|Incineroar, L50, M|202/202",
        "|switch|p1b: Garchomp|Garchomp, L50, M|185/185",
        "|switch|p2a: Garchomp|Garchomp, L50, M|100/100",
        "|switch|p2b: Ninetales-Alola|Ninetales-Alola, L50, F|100/100",
        "|",
        "|turn|1",
    ];
    let offer = |locked: bool| [pos(Some("incineroar"), &INC, &["sinistcha", "gengar"], false, false), if locked { pos(Some("garchomp"), &[], &[], true, false) } else { pos(Some("garchomp"), &CHOMP, &["sinistcha", "gengar"], false, false) }];
    let mut c = core(9, 32);
    let _ = c.handle(&start("r-4", &t));
    let _ = reply(c.handle(&preview("r-4", false)));
    let _ = c.handle(&lines("r-4", &leads));
    let o = ask(c.handle(&request("r-4", 1, "turn", "turn_start", &offer(false), "")));
    let fake = move_action(0, 1, false);
    let outrage = unpair(*legal(&o).iter().find(|&&p| unpair(p).0 == fake && unpair(p).1 / 5 == 0).unwrap()).1;
    let _ = reply(c.answer(1, PlayerAnswer { pair: pair(fake, outrage), ranking: vec![], notes: None }));
    let turn1 = [
        "|",
        "|move|p1a: Incineroar|Fake Out|p2a: Garchomp",
        "|-damage|p2a: Garchomp|88/100",
        "|cant|p2a: Garchomp|flinch",
        "|move|p1b: Garchomp|Outrage|p2a: Garchomp",
        "|-supereffective|p2a: Garchomp",
        "|-damage|p2a: Garchomp|10/100",
        "|",
        "|upkeep",
        "|turn|2",
    ];
    let _ = c.handle(&lines("r-4", &turn1));
    // the record holds the lock; the offer shows Garchomp free: the order is a move, not forced
    let o = ask(c.handle(&request("r-4", 2, "turn", "turn_start", &offer(false), "")));
    let p = *legal(&o).iter().find(|&&p| unpair(p).1 < 20 && unpair(p).1 / 5 == 1).expect("Earthquake in the mask");
    let r = reply(c.answer(2, PlayerAnswer { pair: p, ranking: vec![], notes: None }));
    let or = r.get("orders").unwrap().as_arr().unwrap();
    assert_eq!(or[1].get("kind").and_then(|k| k.as_str()), Some("move"));
    assert_eq!(or[1].get("move").and_then(|k| k.as_str()), Some("earthquake"));
    // the offer shows the lock: forced, with the move the lines showed
    let mut c = core(9, 32);
    let _ = c.handle(&start("r-4", &t));
    let _ = reply(c.handle(&preview("r-4", false)));
    let _ = c.handle(&lines("r-4", &leads));
    let _ = ask(c.handle(&request("r-4", 1, "turn", "turn_start", &offer(false), "")));
    let _ = reply(c.answer(1, PlayerAnswer { pair: pair(fake, outrage), ranking: vec![], notes: None }));
    let _ = c.handle(&lines("r-4", &turn1));
    let o = ask(c.handle(&request("r-4", 2, "turn", "turn_start", &offer(true), "")));
    let r = reply(c.answer(2, PlayerAnswer { pair: legal(&o)[0], ranking: vec![], notes: None }));
    let or = r.get("orders").unwrap().as_arr().unwrap();
    assert_eq!(or[1].get("kind").and_then(|k| k.as_str()), Some("forced"));
    assert_eq!(or[1].get("move").and_then(|k| k.as_str()), Some("outrage"));
}
