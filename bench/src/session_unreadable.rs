//! A part of section REFUSE: refusals whose orders cannot be mapped to a pair (a move or a Pokémon our sheet
//! does not hold). A made-up battle on the offer-only test board, once per seed: each such refusal must count
//! toward the limit, take the pair it answers out of the mask (no pair is given twice in the decision), carry its
//! `order_unreadable` anomaly, and the limit must end in a last-resort pair.

use battle::json::Json;
use env::doubles::live::board::TestOfferBoard;
use env::doubles::live::message::read_json;
use env::doubles::live::session::{LiveConfig, LiveCore, PlayerAnswer, Step, MAX_REFUSALS};
use env::ruleset::DEFAULT_DOUBLES;
use players::doubles::layout::N_PAIRS;
use players::Rng;
use std::collections::{BTreeMap, BTreeSet};

pub const RUNS: &str = "unreadable-refusal runs (a made-up battle on the offer-only test board)";
pub const SENT: &str = "unreadable refusals sent";
pub const AGAIN: &str = "replies to unreadable refusals with a pair already given in the decision";
pub const NO_LIMIT: &str = "unreadable-refusal runs not ended by a last-resort pair at the limit";
pub const COUNT_BAD: &str = "replies to unreadable refusals with another refusal count than sent";
pub const ANOM_BAD: &str = "unreadable-refusal runs whose anomalies are not one order_unreadable per refusal";
pub const MUST_BE_0: [&str; 4] = [AGAIN, NO_LIMIT, COUNT_BAD, ANOM_BAD];

const TEAM: &str = r#"[
 {"species":"incineroar","item":"sitrusberry","ability":"intimidate","moves":["fakeout","flareblitz","throatchop","partingshot"],"nature":"impish","points":{"hp":32,"atk":0,"def":32,"spa":0,"spd":2,"spe":0},"stats":{"hp":202,"atk":135,"def":156,"spa":90,"spd":112,"spe":80}},
 {"species":"rillaboom","item":"miracleseed","ability":"grassysurge","moves":["grassyglide","fakeout","woodhammer","highhorsepower"],"nature":"adamant","points":{"hp":32,"atk":32,"def":0,"spa":0,"spd":2,"spe":0},"stats":{"hp":207,"atk":194,"def":110,"spa":72,"spd":92,"spe":105}},
 {"species":"sinistcha","item":"kasibberry","ability":"hospitality","moves":["matchagotcha","lifedew","ragepowder","shadowball"],"nature":"bold","points":{"hp":29,"atk":0,"def":14,"spa":0,"spd":23,"spe":0},"stats":{"hp":175,"atk":72,"def":154,"spa":141,"spd":123,"spe":90}},
 {"species":"whimsicott","item":"focussash","ability":"prankster","moves":["moonblast","tailwind","encore","protect"],"nature":"timid","points":{"hp":2,"atk":0,"def":0,"spa":32,"spd":0,"spe":32},"stats":{"hp":137,"atk":78,"def":105,"spa":129,"spd":95,"spe":184}},
 {"species":"kingambit","item":"lifeorb","ability":"defiant","moves":["kowtowcleave","suckerpunch","swordsdance","protect"],"nature":"adamant","points":{"hp":32,"atk":32,"def":0,"spa":0,"spd":2,"spe":0},"stats":{"hp":207,"atk":205,"def":140,"spa":72,"spd":107,"spe":70}},
 {"species":"gengar","item":"gengarite","ability":"cursedbody","moves":["protect","perishsong","shadowball","sludgebomb"],"nature":"modest","points":{"hp":2,"atk":0,"def":0,"spa":32,"spd":0,"spe":32},"stats":{"hp":137,"atk":76,"def":80,"spa":200,"spd":95,"spe":162}}]"#;
const PREVIEW: &str = r#"["garchomp","ninetalesalola","excadrill","corviknight","arcaninehisui","glimmora"]"#;
const LEADS: &str = r#"["|switch|p1a: Incineroar|Incineroar, L50|202/202","|switch|p1b: Rillaboom|Rillaboom, L50|207/207","|switch|p2a: Garchomp|Garchomp, L50|100/100","|switch|p2b: Ninetales-Alola|Ninetales-Alola, L50|100/100","|","|turn|1"]"#;
const OFFER: &str = r#"{"positions":[{"mon":"incineroar","moves":["fakeout","flareblitz","throatchop","partingshot"],"switches":["sinistcha","gengar"],"mega":false,"locked":false,"pass":false},{"mon":"rillaboom","moves":["grassyglide","fakeout","woodhammer","highhorsepower"],"switches":["sinistcha","gengar"],"mega":false,"locked":false,"pass":false}]}"#;
/// Orders our sheet cannot hold: a move none of ours has, a switch to one of theirs.
const UNREADABLE: [&str; 2] = [
    r#"[{"kind":"move","move":"earthquake","target":{"side":"opp","pos":0}},{"kind":"pass"}]"#,
    r#"[{"kind":"move","move":"fakeout","target":{"side":"opp","pos":0}},{"kind":"switch","mon":"garchomp"}]"#,
];

fn j(t: &str) -> Json {
    read_json(t).expect("a made-up message")
}

fn request(seq: i64, refused: Option<&str>) -> Json {
    let rf = refused.map_or(String::new(), |o| format!(r#","refused":{{"orders":{}}}"#, o));
    j(&format!(r#"{{"v":"0.1","battle":"u-1","type":"decision_request","seq":{},"kind":"turn","when":"turn_start","offer":{}{}}}"#, seq, OFFER, rf))
}

/// A seeded pair of the mask and a short seeded ranking.
fn answer(mask: &[u8; N_PAIRS], rng: &mut Rng) -> PlayerAnswer {
    let legal: Vec<u16> = (0..N_PAIRS as u16).filter(|&p| mask[p as usize] == 1).collect();
    let mut ranking: Vec<u16> = (0..3.min(legal.len())).map(|_| legal[rng.below(legal.len())]).collect();
    ranking.dedup();
    PlayerAnswer { pair: ranking.first().copied().unwrap_or(N_PAIRS as u16), ranking, notes: None }
}

fn add(c: &mut BTreeMap<String, usize>, k: &str, n: usize) {
    *c.entry(k.to_string()).or_default() += n;
}

/// One run per seed.
pub fn run(seeds: u64, c: &mut BTreeMap<String, usize>) {
    for s in 0..seeds {
        add(c, RUNS, 1);
        let mut cfg = LiveConfig::new(DEFAULT_DOUBLES);
        cfg.seed = s;
        cfg.player = "seeded".into();
        let Ok(mut core) = LiveCore::new(cfg, Box::new(TestOfferBoard)) else {
            add(c, NO_LIMIT, 1);
            continue;
        };
        let mut rng = Rng::new(s ^ 0x756e_7265);
        let _ = core.handle(&j(&format!(r#"{{"v":"0.1","battle":"u-1","type":"battle_start","seat":0,"own_team":{},"opp_preview":{},"picks":[0,1,2,5]}}"#, TEAM, PREVIEW)));
        let _ = core.handle(&j(r#"{"v":"0.1","battle":"u-1","type":"preview_request"}"#));
        let _ = core.handle(&j(&format!(r#"{{"v":"0.1","battle":"u-1","type":"lines","lines":{}}}"#, LEADS)));
        let mut step = core.handle(&request(1, None));
        let mut given: BTreeSet<u16> = BTreeSet::new();
        let mut ended = false;
        for k in 0..=MAX_REFUSALS {
            // the player is asked as often as the session asks it
            while let Step::Ask(o) = &step {
                let seq = o.seq;
                let a = answer(&o.mask, &mut rng);
                step = core.answer(seq, a);
            }
            let Step::Reply(r) = &step else {
                add(c, NO_LIMIT, 1);
                break;
            };
            let notes = r.get("notes").cloned().unwrap_or(Json::Null);
            if let Some(p) = notes.get("pair").and_then(|x| x.as_i64()) {
                if !given.insert(p as u16) {
                    add(c, AGAIN, 1);
                }
            }
            let refusals = notes.get("refusals").and_then(|x| x.as_i64()).unwrap_or(0) as usize;
            if refusals != k {
                add(c, COUNT_BAD, 1);
            }
            let last = notes.get("last_resort").and_then(|x| x.as_bool()) == Some(true);
            if last || k == MAX_REFUSALS {
                ended = last && k == MAX_REFUSALS;
                break;
            }
            add(c, SENT, 1);
            step = core.handle(&request(2 + k as i64, Some(UNREADABLE[k % 2])));
        }
        if !ended {
            add(c, NO_LIMIT, 1);
        }
        let an = core.anomalies();
        if an.len() != MAX_REFUSALS || an.iter().any(|(src, _, w)| src != "session" || w != "order_unreadable") {
            add(c, ANOM_BAD, 1);
        }
    }
}
