//! The `contract --replies` check of `doubles_session_check`: every `example reply` of the contract file is
//! the reply the session core writes for a case played through it.
//!
//! Each reply example, in the order of the file, has one case: messages of made-up battles (our team is the one
//! the file's first `battle_start` example gives, theirs a made-up team of the same species as its preview), a
//! scripted player that returns the example's own `notes.pair` (or fails, or is never called), and the board of
//! the true sheets. The reply to the case's last message must equal the example as JSON (key order aside).

use battle::json::Json;
use env::doubles::live::board::{cg_order, TruthBoard};
use env::doubles::live::message::read_json;
use env::doubles::live::session::{LiveConfig, LiveCore, PlayerAnswer, Step};
use env::ruleset::Ruleset;
use env::teams::{mon_spec, Json as SetJson};
use std::time::Instant;

/// Their made-up sheets, in the order of the file's `opp_preview`.
const THEIRS: &str = r#"[
 {"species":"garchomp","item":"yacheberry","ability":"roughskin","moves":["earthquake","rockslide","dragonclaw","protect"],"nature":"jolly","evs":{"hp":2,"atk":32,"spe":32},"gender":"M"},
 {"species":"ninetalesalola","item":"lightclay","ability":"snowwarning","moves":["moonblast","blizzard","auroraveil","protect"],"nature":"timid","evs":{"hp":2,"spa":32,"spe":32},"gender":"F"},
 {"species":"excadrill","item":"focussash","ability":"moldbreaker","moves":["highhorsepower","ironhead","rockslide","protect"],"nature":"adamant","evs":{"hp":2,"atk":32,"spe":32},"gender":"M"},
 {"species":"corviknight","item":"leftovers","ability":"mirrorarmor","moves":["bravebird","bulkup","roost","tailwind"],"nature":"impish","evs":{"hp":32,"def":32,"spd":2},"gender":"M"},
 {"species":"arcaninehisui","item":"charcoal","ability":"intimidate","moves":["flareblitz","rockslide","extremespeed","protect"],"nature":"adamant","evs":{"hp":2,"atk":32,"spe":32},"gender":"M"},
 {"species":"glimmora","item":"sitrusberry","ability":"toxicdebris","moves":["meteorbeam","sludgebomb","earthpower","spikyshield"],"nature":"modest","evs":{"hp":2,"spa":32,"spe":32},"gender":"F"}]"#;

/// The names the lines show, by species id.
const SHOWN: [(&str, &str); 12] = [
    ("incineroar", "Incineroar"),
    ("rillaboom", "Rillaboom"),
    ("sinistcha", "Sinistcha"),
    ("whimsicott", "Whimsicott"),
    ("kingambit", "Kingambit"),
    ("gengar", "Gengar"),
    ("garchomp", "Garchomp"),
    ("ninetalesalola", "Ninetales-Alola"),
    ("excadrill", "Excadrill"),
    ("corviknight", "Corviknight"),
    ("arcaninehisui", "Arcanine-Hisui"),
    ("glimmora", "Glimmora"),
];

pub struct Report {
    pub examples: usize,
    pub played: usize,
    /// (line of the example, what differs)
    pub differing: Vec<(usize, String)>,
    pub no_case: usize,
    pub cases_left: usize,
    pub stopped: Option<(usize, usize)>,
}

impl Report {
    pub fn failures(&self) -> Vec<String> {
        let mut f = vec![];
        for (k, v) in [("differing reply examples", self.differing.len()), ("reply examples with no case", self.no_case), ("cases with no reply example", self.cases_left)] {
            if v > 0 {
                f.push(format!("{} {}", k, v));
            }
        }
        f
    }
}

/// `(line of the opening fence, body)` of every `example reply` block.
fn reply_blocks(text: &str) -> Vec<(usize, String)> {
    let mut out = vec![];
    let mut cur: Option<(usize, String)> = None;
    for (i, l) in text.lines().enumerate() {
        let l = l.trim_end_matches('\r');
        match &mut cur {
            None if l.trim() == "```example reply" => cur = Some((i + 1, String::new())),
            None => {}
            Some(_) if l.trim() == "```" => out.push(cur.take().unwrap()),
            Some((_, b)) => {
                b.push_str(l);
                b.push('\n');
            }
        }
    }
    out
}

/// The `own_team` and `opp_preview` of the first `battle_start` example, as JSON text.
fn team_of(text: &str) -> Option<(String, String)> {
    let mut body = String::new();
    let mut inside = false;
    for l in text.lines() {
        let l = l.trim_end_matches('\r');
        if !inside && l.trim() == "```example ok" {
            inside = true;
            body.clear();
        } else if inside && l.trim() == "```" {
            inside = false;
            if let Ok(j) = read_json(&body) {
                if j.get("type").and_then(|t| t.as_str()) == Some("battle_start") {
                    return Some((j.get("own_team")?.to_string(), j.get("opp_preview")?.to_string()));
                }
            }
        } else if inside {
            body.push_str(l);
            body.push('\n');
        }
    }
    None
}

#[derive(Clone, Copy, PartialEq)]
enum Player {
    /// returns the example's `notes.pair`
    Example,
    /// returns a pair outside the mask
    Fails,
    /// returns the lowest pair of the mask
    First,
    /// returns a pair outside the mask, ranked before the example's `notes.pair`
    Ranked,
}

struct Case {
    seat: u8,
    /// ours as played, theirs as played
    four: [[u8; 4]; 2],
    msgs: Vec<String>,
    player: Player,
    /// what the player's `notes` holds
    model: Option<String>,
    /// the picks a picker call returns
    picks: [u8; 4],
    /// after the messages: requests refused this many times, each with the orders of the reply before
    refuse: usize,
    /// the last message is a request whose player call is still running when this message comes
    while_open: Option<String>,
}

struct Kit {
    team: String,
    preview: String,
    /// (id, shown, gender, max HP) of ours
    ours: Vec<(String, String, Option<String>, i64)>,
}

impl Kit {
    fn start(&self, tag: &str, seat: u8, picks: Option<[u8; 4]>) -> String {
        let p = picks.map_or(String::new(), |p| format!(r#","picks":[{},{},{},{}]"#, p[0], p[1], p[2], p[3]));
        format!(r#"{{"v":"0.1","battle":"{}","type":"battle_start","seat":{},"own_team":{},"opp_preview":{}{}}}"#, tag, seat, self.team, self.preview, p)
    }

    /// A switch line of our roster member `i` at `pos` (0 `a`, 1 `b`), HP full unless given.
    fn ours_in(&self, seat: u8, i: usize, pos: usize, hp: Option<i64>) -> String {
        let (_, shown, g, max) = &self.ours[i];
        let g = g.as_ref().map_or(String::new(), |g| format!(", {}", g));
        format!("|switch|p{}{}: {}|{}, L50{}|{}/{}", seat + 1, ['a', 'b'][pos], shown, shown, g, hp.unwrap_or(*max), max)
    }

    fn theirs_in(&self, seat: u8, id: &str, pos: usize) -> String {
        let s = shown(id);
        let theirs = SetJson::parse(THEIRS).unwrap();
        let g = theirs.as_arr().unwrap().iter().find(|t| t.get("species").and_then(|x| x.as_str()) == Some(id)).and_then(|t| t.get("gender").and_then(|x| x.as_str()).map(str::to_string));
        let g = g.map_or(String::new(), |g| format!(", {}", g));
        format!("|switch|p{}{}: {}|{}, L50{}|100/100", 2 - seat, ['a', 'b'][pos], s, s, g)
    }
}

trait ReplyOf {
    fn reply(self) -> Json;
}

impl ReplyOf for Step {
    /// The reply of a step that needs no further call (`null` otherwise).
    fn reply(self) -> Json {
        match self {
            Step::Reply(r) => r,
            _ => Json::Null,
        }
    }
}

fn shown(id: &str) -> &'static str {
    SHOWN.iter().find(|(i, _)| *i == id).map_or("Missingno", |(_, s)| s)
}

fn lines_msg(tag: &str, ls: &[String]) -> String {
    let q: Vec<String> = ls.iter().map(|l| Json::from(l.as_str()).to_string()).collect();
    format!(r#"{{"v":"0.1","battle":"{}","type":"lines","lines":[{}]}}"#, tag, q.join(","))
}

fn preview_msg(tag: &str) -> String {
    format!(r#"{{"v":"0.1","battle":"{}","type":"preview_request","deadline_ms":45000}}"#, tag)
}

fn pos(mon: Option<&str>, moves: &[&str], switches: &[&str], mega: bool, locked: bool, pass: bool) -> String {
    let q = |v: &[&str]| v.iter().map(|x| format!("{:?}", x)).collect::<Vec<_>>().join(",");
    format!(r#"{{"mon":{},"moves":[{}],"switches":[{}],"mega":{},"locked":{},"pass":{}}}"#, mon.map_or("null".into(), |m| format!("{:?}", m)), q(moves), q(switches), mega, locked, pass)
}

fn request(tag: &str, seq: i64, kind: &str, when: &str, offer: Option<[String; 2]>, extra: &str) -> String {
    let o = offer.map_or(String::new(), |[a, b]| format!(r#","offer":{{"positions":[{},{}]}}"#, a, b));
    format!(r#"{{"v":"0.1","battle":"{}","type":"decision_request","seq":{},"kind":"{}","when":"{}"{}{}}}"#, tag, seq, kind, when, o, extra)
}

/// The lines that close a quiet turn and open turn `n`.
fn next_turn(n: u32) -> Vec<String> {
    vec!["|".into(), "|upkeep".into(), format!("|turn|{}", n)]
}

/// Quiet turns from the turn after `from` to `to`.
fn quiet(from: u32, to: u32) -> Vec<String> {
    (from + 1..=to).flat_map(next_turn).collect()
}

const INC: [&str; 4] = ["fakeout", "flareblitz", "throatchop", "partingshot"];
const RIL: [&str; 4] = ["grassyglide", "fakeout", "woodhammer", "highhorsepower"];
const WHI: [&str; 4] = ["moonblast", "tailwind", "encore", "protect"];
const GEN: [&str; 4] = ["protect", "perishsong", "shadowball", "sludgebomb"];

/// The cases, one per reply example in the order of the file.
fn cases(k: &Kit) -> Vec<Case> {
    let base = |seat: u8, four: [u8; 4], msgs: Vec<String>| Case { seat, four: [four, [0, 1, 2, 3]], msgs, player: Player::Example, model: None, picks: four, refuse: 0, while_open: None };
    // b-0001: our seat p1, leads Incineroar and Rillaboom (picks 0, 1, 2, 5 from the picker), their Garchomp and
    // Ninetales-Alola
    let t1 = "b-0001";
    let leads1 = |k: &Kit| -> Vec<String> {
        let mut v = vec![k.ours_in(0, 0, 0, None), k.ours_in(0, 1, 1, None), k.theirs_in(0, "garchomp", 0), k.theirs_in(0, "ninetalesalola", 1)];
        v.extend(["|".to_string(), "|turn|1".to_string()]);
        v
    };
    let open1 = |k: &Kit| vec![k.start(t1, 0, Some([0, 1, 2, 5])), preview_msg(t1), lines_msg(t1, &leads1(k))];
    let offer1 = || Some([pos(Some("incineroar"), &INC, &["sinistcha", "gengar"], false, false, false), pos(Some("rillaboom"), &RIL, &["sinistcha", "gengar"], false, false, false)]);
    let mut out = vec![];

    // a turn answer with two targeted moves
    let mut m = open1(k);
    m.push(request(t1, 1, "turn", "turn_start", offer1(), r#","deadline_ms":12000"#));
    out.push(base(0, [0, 1, 2, 5], m));

    // a move with no target and a switch: Whimsicott and Kingambit lead, turn 2, no offer
    let t3 = "b-0003";
    let mut l = vec![k.ours_in(0, 3, 0, None), k.ours_in(0, 4, 1, None), k.theirs_in(0, "garchomp", 0), k.theirs_in(0, "ninetalesalola", 1), "|".into(), "|turn|1".into()];
    l.extend(quiet(1, 2));
    let m = vec![k.start(t3, 0, Some([3, 4, 0, 2])), preview_msg(t3), lines_msg(t3, &l), request(t3, 2, "turn", "turn_start", None, "")];
    out.push(base(0, [3, 4, 0, 2], m));

    // a move at the ally and a Mega move: Whimsicott and Gengar lead, turn 3
    let t5 = "b-0005";
    let mut l = vec![k.ours_in(0, 3, 0, None), k.ours_in(0, 5, 1, None), k.theirs_in(0, "garchomp", 0), k.theirs_in(0, "ninetalesalola", 1), "|".into(), "|turn|1".into()];
    l.extend(quiet(1, 3));
    let of = Some([pos(Some("whimsicott"), &WHI, &["incineroar", "rillaboom"], false, false, false), pos(Some("gengar"), &GEN, &["incineroar", "rillaboom"], true, false, false)]);
    let m = vec![k.start(t5, 0, Some([3, 5, 0, 1])), preview_msg(t5), lines_msg(t5, &l), request(t5, 3, "turn", "turn_start", of, r#","deadline_ms":12000"#)];
    let mut c = base(0, [3, 5, 0, 1], m);
    c.model = Some(r#"{"fallback":false,"ms":7.4}"#.into());
    out.push(c);

    // a locked position with its move and a pass: our right position is empty (Rillaboom, Sinistcha and Gengar
    // fainted on turns 1 to 3) and Incineroar used Flare Blitz on turn 3
    let mut m = open1(k);
    let mut seq = 1;
    for (t, gone, next) in [(1u32, "Rillaboom", Some(2usize)), (2, "Sinistcha", Some(5)), (3, "Gengar", None)] {
        let mut l = vec!["|".to_string()];
        if t == 3 {
            l.extend(["|move|p1a: Incineroar|Flare Blitz|p2a: Garchomp".into(), "|-damage|p2a: Garchomp|60/100".into()]);
        }
        l.extend([format!("|move|p2a: Garchomp|Rock Slide|p1b: {}", gone), format!("|-damage|p1b: {}|0 fnt", gone), format!("|faint|p1b: {}", gone), "|".into(), "|upkeep".into()]);
        match next {
            Some(i) => {
                m.push(lines_msg(t1, &l));
                let name = k.ours[i].0.clone();
                m.push(request(t1, seq, "replace", "end_of_turn", Some([pos(Some("incineroar"), &[], &[], false, false, true), pos(None, &[], &[name.as_str()], false, false, false)]), ""));
                seq += 1;
                m.push(lines_msg(t1, &["|".into(), k.ours_in(0, i, 1, None), "|".into(), "|upkeep".into(), format!("|turn|{}", t + 1)]));
            }
            None => {
                l.push(format!("|turn|{}", t + 1));
                m.push(lines_msg(t1, &l));
            }
        }
    }
    m.push(request(t1, 4, "turn", "turn_start", Some([pos(Some("incineroar"), &[], &[], false, true, false), pos(None, &[], &[], false, false, true)]), ""));
    out.push(base(0, [0, 1, 2, 5], m));

    // a locked position with no move known, and a move: Incineroar must recharge on turn 5
    let mut m = open1(k);
    let mut l = quiet(1, 4);
    l.extend(["|".into(), "|-mustrecharge|p1a: Incineroar".into(), "|".into(), "|upkeep".into(), "|turn|5".into()]);
    m.push(lines_msg(t1, &l));
    m.push(request(t1, 5, "turn", "turn_start", Some([pos(Some("incineroar"), &[], &[], false, true, false), pos(Some("rillaboom"), &RIL, &["sinistcha", "gengar"], false, false, false)]), ""));
    out.push(base(0, [0, 1, 2, 5], m));

    // a replace answer: Rillaboom fainted at the end of turn 6
    let mut m = open1(k);
    let mut l = quiet(1, 6);
    l.extend(["|".into(), "|move|p2a: Garchomp|Rock Slide|p1a: Incineroar".into(), "|-damage|p1b: Rillaboom|0 fnt".into(), "|faint|p1b: Rillaboom".into(), "|".into(), "|upkeep".into()]);
    m.push(lines_msg(t1, &l));
    m.push(request(t1, 7, "replace", "end_of_turn", Some([pos(Some("incineroar"), &[], &[], false, false, true), pos(None, &[], &["sinistcha", "gengar"], false, false, false)]), r#","deadline_ms":12000"#));
    out.push(base(0, [0, 1, 2, 5], m));

    // picks from the picker
    out.push(base(0, [0, 1, 2, 5], vec![k.start(t1, 0, None), preview_msg(t1)]));

    // picks given, our seat p2, against roster order
    let t2 = "b-0002";
    out.push(base(1, [1, 0, 5, 2], vec![k.start(t2, 1, Some([1, 0, 5, 2])), preview_msg(t2)]));

    // a repeat, with a player note
    let mut m = open1(k);
    m.push(request(t1, 1, "turn", "turn_start", offer1(), r#","deadline_ms":12000"#));
    m.push(request(t1, 1, "turn", "turn_start", offer1(), r#","deadline_ms":12000"#));
    let mut c = base(0, [0, 1, 2, 5], m);
    c.player = Player::Ranked;
    c.model = Some(format!(r#"{{"text":"{}"}}"#, "x".repeat(20_000)));
    out.push(c);

    // a replayed request without `played`, in a session that restarted: the controller sent two header lines,
    // turn 1 has no `upkeep` line, a request of seq 1 came again after seq 2, and the offer of turn 4 shows Incineroar
    // free where the lines left it to recharge
    let mut first = vec!["|gametype|doubles".to_string(), "|gen|9".into()];
    first.extend(leads1(k));
    let t1_lines: Vec<String> = ["|", "|move|p1a: Incineroar|Fake Out|p2a: Garchomp", "|-damage|p2a: Garchomp|88/100", "|cant|p2a: Garchomp|flinch", "|move|p1b: Rillaboom|Wood Hammer|p2b: Ninetales-Alola", "|-damage|p2b: Ninetales-Alola|30/100", "|", "|turn|2"].iter().map(|x| x.to_string()).collect();
    let mut to_four = quiet(2, 3);
    to_four.extend(["|".into(), "|-mustrecharge|p1a: Incineroar".into(), "|".into(), "|upkeep".into(), "|turn|4".into()]);
    let mut l = quiet(4, 6);
    l.extend(["|".into(), "|move|p2a: Garchomp|Rock Slide|p1a: Incineroar".into(), "|-damage|p1b: Rillaboom|0 fnt".into(), "|faint|p1b: Rillaboom".into(), "|".into(), "|upkeep".into()]);
    let played = r#","replay":true,"played":{"orders":[{"kind":"move","move":"fakeout","target":{"side":"opp","pos":0},"mega":false},{"kind":"move","move":"woodhammer","target":{"side":"opp","pos":1},"mega":false}]}"#;
    let m = vec![
        k.start(t1, 0, Some([0, 1, 2, 5])),
        format!(r#"{{"v":"0.1","battle":"{}","type":"preview_request","replay":true,"played":{{"picks":[0,1,2,5]}}}}"#, t1),
        lines_msg(t1, &first),
        request(t1, 1, "turn", "turn_start", None, played),
        lines_msg(t1, &t1_lines),
        request(t1, 2, "turn", "turn_start", None, r#","replay":true"#),
        request(t1, 1, "turn", "turn_start", None, played),
        lines_msg(t1, &to_four),
        request(t1, 4, "turn", "turn_start", offer1(), r#","replay":true"#),
        lines_msg(t1, &l),
        request(t1, 7, "replace", "end_of_turn", None, r#","replay":true"#),
    ];
    out.push(base(0, [0, 1, 2, 5], m));

    // a replayed request with `played`
    let mut m = vec![k.start(t1, 0, Some([0, 1, 2, 5])), preview_msg(t1), lines_msg(t1, &leads1(k))];
    m.push(request(t1, 1, "turn", "turn_start", None, r#","replay":true,"played":{"orders":[{"kind":"move","move":"fakeout","target":{"side":"opp","pos":0},"mega":false},{"kind":"move","move":"woodhammer","target":{"side":"opp","pos":1},"mega":false}]}"#));
    out.push(base(0, [0, 1, 2, 5], m));

    // an early replace answered from the offer
    let mut m = open1(k);
    m.push(request(t1, 9, "replace", "end_of_turn", Some([pos(Some("incineroar"), &[], &[], false, false, true), pos(None, &[], &["sinistcha", "gengar"], false, false, false)]), ""));
    out.push(base(0, [0, 1, 2, 5], m));

    // the refusal loop runs out on turn 10
    let mut m = open1(k);
    m.push(lines_msg(t1, &quiet(1, 10)));
    m.push(request(t1, 12, "turn", "turn_start", offer1(), ""));
    let mut c = base(0, [0, 1, 2, 5], m);
    c.player = Player::First;
    c.refuse = 32;
    out.push(c);

    // the player fails on turn 11
    let mut m = open1(k);
    m.push(lines_msg(t1, &quiet(1, 11)));
    m.push(request(t1, 13, "turn", "turn_start", offer1(), ""));
    let mut c = base(0, [0, 1, 2, 5], m);
    c.player = Player::Fails;
    out.push(c);

    // an early replace with no offer, the second of the battle
    let mut m = open1(k);
    m.push(request(t1, 13, "replace", "end_of_turn", None, ""));
    m.push(request(t1, 14, "replace", "end_of_turn", None, ""));
    out.push(base(0, [0, 1, 2, 5], m));

    // a request of a battle cut by a line it cannot place: a switch to Kingambit, which was not brought
    let mut m = open1(k);
    let mut l = quiet(1, 8);
    l.extend(["|".into(), k.ours_in(0, 4, 1, None), "|".into(), "|upkeep".into(), "|turn|9".into()]);
    m.push(lines_msg(t1, &l));
    m.push(request(t1, 15, "turn", "turn_start", offer1(), ""));
    out.push(base(0, [0, 1, 2, 5], m));

    // a preview request of a battle cut at the header: an own sheet with no stat points
    let t7 = "b-0007";
    let mut team = read_json(&k.team).unwrap();
    if let Json::Arr(v) = &mut team {
        if let Json::Obj(o) = &mut v[0] {
            o.remove("points");
        }
    }
    let start = format!(r#"{{"v":"0.1","battle":"{}","type":"battle_start","seat":0,"own_team":{},"opp_preview":{}}}"#, t7, team.to_string(), k.preview);
    out.push(base(0, [0, 1, 2, 5], vec![start, preview_msg(t7)]));

    // a stale request
    let mut m = open1(k);
    m.push(request(t1, 2, "turn", "turn_start", offer1(), ""));
    m.push(request(t1, 1, "turn", "turn_start", offer1(), ""));
    out.push(base(0, [0, 1, 2, 5], m));

    // the status of a battle under way: an offer that leaves no pair, then the request that follows
    let mut m = open1(k);
    m.push(request(t1, 1, "turn", "turn_start", offer1(), ""));
    // the lines show another choice than the one answered: a correction
    let mut l = vec!["|".to_string(), "|move|p1a: Incineroar|Throat Chop|p2a: Garchomp".into(), "|-damage|p2a: Garchomp|80/100".into()];
    l.extend(["|move|p1b: Rillaboom|High Horse Power|p2b: Ninetales-Alola".into(), "|-damage|p2b: Ninetales-Alola|40/100".into()]);
    l.extend(next_turn(2));
    m.push(lines_msg(t1, &l));
    m.push(request(t1, 2, "turn", "turn_start", Some([pos(Some("incineroar"), &["notamove"], &[], false, false, false), pos(Some("rillaboom"), &[], &[], false, false, false)]), ""));
    m.push(lines_msg(t1, &quiet(2, 6)));
    m.push(request(t1, 7, "turn", "turn_start", offer1(), ""));
    let mut c = base(0, [0, 1, 2, 5], m);
    c.while_open = Some(r#"{"v":"0.1","type":"status"}"#.into());
    out.push(c);

    // the status of a finished battle cut by Ally Switch, sent again once from the start
    let t4 = "b-0004";
    let mut l = vec![k.ours_in(0, 0, 0, None), k.ours_in(0, 1, 1, None), k.theirs_in(0, "ninetalesalola", 0), k.theirs_in(0, "garchomp", 1), "|".into(), "|turn|1".into()];
    l.extend(quiet(1, 8));
    l.extend(["|".into(), "|move|p1a: Incineroar|Ally Switch|p1a: Incineroar".into(), "|swap|p1a: Incineroar|1|[from] move: Ally Switch".into()]);
    let mut m = vec![k.start(t4, 0, Some([0, 1, 2, 5])), preview_msg(t4), lines_msg(t4, &l)];
    m.extend(m.clone());
    m.push(format!(r#"{{"v":"0.1","battle":"{}","type":"battle_end","result":"win"}}"#, t4));
    m.push(format!(r#"{{"v":"0.1","type":"status","battle":"{}"}}"#, t4));
    let mut c = base(0, [0, 1, 2, 5], m);
    c.four[1] = [1, 0, 2, 3];
    out.push(c);

    // the status with no battle held
    out.push(base(0, [0, 1, 2, 5], vec![r#"{"v":"0.1","type":"status"}"#.into()]));

    // an error
    out.push(base(0, [0, 1, 2, 5], vec![r#"{"v":"0.1","battle":"b-0001","type":"decision_request","seq":8,"kind":"replace"}"#.into()]));
    out
}

/// The true sheets as the board: ours from the file's team (stat points as the sheet's points), theirs made up.
fn board(k: &Kit, rs: &Ruleset, seat: u8, four: [[u8; 4]; 2]) -> Result<TruthBoard, String> {
    let ours: Vec<_> = read_json(&k.team)
        .map_err(|e| e.to_string())?
        .as_arr()
        .ok_or("no team")?
        .iter()
        .map(|s| {
            let mut s = s.clone();
            if let Some(p) = s.get("points").cloned() {
                s.set("evs", p);
            }
            SetJson::parse(&s.to_string()).and_then(|x| mon_spec(&x))
        })
        .collect::<Result<_, _>>()?;
    let theirs: Vec<_> = SetJson::parse(THEIRS)?.as_arr().ok_or("no team")?.iter().map(mon_spec).collect::<Result<_, _>>()?;
    let mut teams = [ours, theirs];
    let mut order = [cg_order(four[0]), cg_order(four[1])];
    if seat == 1 {
        teams.swap(0, 1);
        order.swap(0, 1);
    }
    Ok(TruthBoard { teams, order, overrides: rs.overrides.clone() })
}

/// Plays one case: the reply to its last message (`null` for none), and the session's cut and anomaly words.
fn play(k: &Kit, rs: &Ruleset, ruleset: &str, c: &Case, want: &Json) -> Result<(Json, String), String> {
    let mut cfg = LiveConfig::new(ruleset);
    cfg.seed = 1;
    cfg.player = "random".into();
    let mut core = LiveCore::new(cfg, Box::new(board(k, rs, c.seat, c.four)?))?;
    let example_pair = want.get("notes").and_then(|n| n.get("pair")).and_then(|p| p.as_i64()).unwrap_or(0) as u16;
    let n = c.msgs.len();
    let drive = |core: &mut LiveCore, msg: &str, i: usize| -> Json {
        let mut step = core.handle_text(msg);
        loop {
            step = match step {
                Step::None => return Json::Null,
                Step::Reply(r) => return r,
                Step::AskPicks { .. } => core.answer_picks(c.picks, Json::Null),
                Step::Ask(_) if i + 1 == n && c.while_open.is_some() => return core.handle_text(c.while_open.as_deref().unwrap_or("")).reply(),
                Step::Ask(o) => {
                    let first = o.mask.iter().position(|x| *x == 1).unwrap_or(0) as u16;
                    let p = match c.player {
                        // a request before the example's own is answered with the first pair
                        Player::Example if o.mask.get(example_pair as usize) == Some(&1) => example_pair,
                        Player::Example | Player::First => first,
                        Player::Fails | Player::Ranked => o.mask.iter().position(|x| *x == 0).unwrap_or(0) as u16,
                    };
                    let ranking = if c.player == Player::Ranked { vec![example_pair] } else { vec![] };
                    let notes = c.model.as_deref().map(|m| read_json(m).unwrap());
                    core.answer(o.seq, PlayerAnswer { pair: p, ranking, notes })
                }
            }
        }
    };
    let mut last = Json::Null;
    for (i, m) in c.msgs.iter().enumerate() {
        last = drive(&mut core, m, i);
    }
    let tag = read_json(c.msgs.last().unwrap()).ok().and_then(|j| j.get("battle").and_then(|b| b.as_str()).map(str::to_string)).unwrap_or_default();
    for _ in 0..c.refuse {
        let seq = last.get("seq").and_then(|s| s.as_i64()).ok_or("no seq to refuse")?;
        let orders = last.get("orders").ok_or("no orders to refuse")?.to_string();
        let msg = format!(r#"{{"v":"0.1","battle":"{}","type":"decision_request","seq":{},"kind":"turn","when":"turn_start","refused":{{"orders":{}}}}}"#, tag, seq + 1, orders);
        last = drive(&mut core, &msg, usize::MAX - 1);
    }
    let seen = core.anomalies().iter().map(|(s, _, w)| format!("{}:{}", s, w)).collect::<Vec<_>>().join(",");
    let cut = core.status(None).get("status").and_then(|x| x.get("cut")).map_or("null".into(), |x| x.to_string());
    Ok((last, format!("session cut {}, anomalies [{}]", cut, seen)))
}

/// The keys at which two JSON values differ, as paths.
fn diff(a: &Json, b: &Json, path: &str, out: &mut Vec<String>) {
    match (a, b) {
        (Json::Obj(x), Json::Obj(y)) => {
            for k in x.keys().chain(y.keys()).collect::<std::collections::BTreeSet<_>>() {
                let p = if path.is_empty() { k.clone() } else { format!("{}.{}", path, k) };
                match (x.get(k), y.get(k)) {
                    (Some(u), Some(v)) => diff(u, v, &p, out),
                    (Some(u), None) => out.push(format!("{} only in the example ({})", p, u.to_string())),
                    (None, Some(v)) => out.push(format!("{} only in the session's reply ({})", p, v.to_string())),
                    (None, None) => {}
                }
            }
        }
        (Json::Arr(x), Json::Arr(y)) if x.len() == y.len() => {
            for (i, (u, v)) in x.iter().zip(y).enumerate() {
                diff(u, v, &format!("{}[{}]", path, i), out);
            }
        }
        _ if a == b => {}
        _ => out.push(format!("{}: example {}, session {}", if path.is_empty() { "the reply" } else { path }, a.to_string(), b.to_string())),
    }
}

pub fn run(text: &str, rs: &Ruleset, ruleset: &str, t0: Instant, cap_seconds: f64) -> Report {
    let blocks = reply_blocks(text);
    let mut r = Report { examples: blocks.len(), played: 0, differing: vec![], no_case: 0, cases_left: 0, stopped: None };
    let Some((team, preview)) = team_of(text) else {
        r.no_case = blocks.len();
        return r;
    };
    let ours = read_json(&team)
        .ok()
        .and_then(|t| t.as_arr().cloned())
        .unwrap_or_default()
        .iter()
        .map(|s| {
            let id = s.get("species").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let g = s.get("gender").and_then(|x| x.as_str()).map(str::to_string);
            let hp = s.get("stats").and_then(|x| x.get("hp")).and_then(|x| x.as_i64()).unwrap_or(100);
            (id.clone(), shown(&id).to_string(), g, hp)
        })
        .collect();
    let kit = Kit { team, preview, ours };
    let cs = cases(&kit);
    r.no_case = blocks.len().saturating_sub(cs.len());
    r.cases_left = cs.len().saturating_sub(blocks.len());
    for (i, ((line, body), c)) in blocks.iter().zip(&cs).enumerate() {
        if t0.elapsed().as_secs_f64() > cap_seconds {
            r.stopped = Some((i, i));
            return r;
        }
        let want = match read_json(body.trim()) {
            Ok(j) => j,
            Err(e) => {
                r.differing.push((*line, format!("the example is not JSON: {}", e)));
                continue;
            }
        };
        r.played += 1;
        match play(&kit, rs, ruleset, c, &want) {
            Ok((got, seen)) => {
                let mut d = vec![];
                diff(&want, &got, "", &mut d);
                if !d.is_empty() {
                    r.differing.push((*line, format!("{} ({}; the session's reply {})", d.join("; "), seen, got.to_string())));
                }
            }
            Err(e) => r.differing.push((*line, format!("the case did not run: {}", e))),
        }
    }
    r
}

pub fn text(r: &Report, title: &str) -> String {
    let mut s = format!("{}\n", title);
    s.push_str(&format!("reply examples {}, played {}\n", r.examples, r.played));
    for (line, d) in &r.differing {
        s.push_str(&format!("  example at line {}: {}\n", line, d));
    }
    s.push_str("must be 0:\n");
    for (k, v) in [("differing reply examples", r.differing.len()), ("reply examples with no case", r.no_case), ("cases with no reply example", r.cases_left)] {
        s.push_str(&format!("  {:<32} {}\n", k, v));
    }
    s
}

/// The section's run: exit 0 a pass, 1 a differing example, 2 stopped or a ruleset that does not load.
pub fn main(text: &str, ruleset: Option<&str>, shown: &str, t0: Instant, seconds: f64) -> i32 {
    let name = ruleset.unwrap_or(env::ruleset::DEFAULT_DOUBLES);
    let rs = match Ruleset::load(name) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("doubles_session_check: {}", e);
            return 2;
        }
    };
    let r = run(text, &rs, name, t0, seconds);
    print!("{}", self::text(&r, &format!("doubles_session_check section contract --replies, file {}, max-seconds {}", shown, seconds)));
    println!("time {:.2} s", t0.elapsed().as_secs_f64());
    if let Some((done, next)) = r.stopped {
        println!("STOPPED after {} examples, next example index {}: not a pass", done, next);
        return 2;
    }
    let f = r.failures();
    if f.is_empty() {
        println!("PASS");
        0
    } else {
        println!("FAIL: {}", f.join(", "));
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contract() -> String {
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../contracts/LIVE-DOUBLES.md")).unwrap()
    }

    fn rs() -> Ruleset {
        Ruleset::load(env::ruleset::DEFAULT_DOUBLES).unwrap()
    }

    #[test]
    fn every_reply_example_has_a_case_and_the_cases_play() {
        let text = contract();
        let r = run(&text, &rs(), env::ruleset::DEFAULT_DOUBLES, Instant::now(), 600.0);
        assert!(r.examples >= 20);
        assert_eq!((r.no_case, r.cases_left), (0, 0));
        assert_eq!(r.played, r.examples);
        // the one example that differs holds the lock count, which needs the reader's offer entry point
        for (_, d) in &r.differing {
            assert!(d.starts_with("notes.lock_corrections only in the example"), "{}", d);
        }
    }

    #[test]
    fn a_changed_example_is_found() {
        let text = contract().replacen(r#""pair":808,"legal":98,"#, r#""pair":808,"legal":99,"#, 1);
        let r = run(&text, &rs(), env::ruleset::DEFAULT_DOUBLES, Instant::now(), 600.0);
        assert!(r.differing.iter().any(|(_, d)| d.starts_with("notes.legal: example 99, session 98")), "{:?}", r.differing);
        // an example with an order of another move
        let text = contract().replacen(r#"{"kind":"move","move":"protect","mega":false},{"kind":"switch","mon":"sinistcha"}"#, r#"{"kind":"move","move":"protect","mega":false},{"kind":"switch","mon":"incineroar"}"#, 1);
        let r = run(&text, &rs(), env::ruleset::DEFAULT_DOUBLES, Instant::now(), 600.0);
        assert!(r.differing.iter().any(|(_, d)| d.contains("orders[1].mon")), "{:?}", r.differing);
    }

    #[test]
    fn a_missing_example_or_case_is_counted() {
        let text = contract();
        let cut = text.replacen("```example reply\nnull\n```", "", 1);
        assert_ne!(cut, text);
        let r = run(&cut, &rs(), env::ruleset::DEFAULT_DOUBLES, Instant::now(), 600.0);
        assert_eq!(r.cases_left, 1);
    }
}
