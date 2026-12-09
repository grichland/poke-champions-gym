//! Section REPLAY: the games of a set played through the session core as a controller sends them, with the
//! true sheets as the reference board (the versions are not built yet). Each unit (a game and one seat) gets
//! `battle_start` with the picks as played, `preview_request`, the lines in seeded chunks from the first
//! `switch` line, a `decision_request` at each request point of its seat (with the offer read from the offline
//! State when asked), the last lines and `battle_end`. Our answers do not change the game; each is checked:
//! the reply against the contract, its orders mapped back to a pair by this driver's own mapping, the pair in
//! the mask, the seq rules (repeat, stale, retry), a restart in a tenth of the units, the result.

use crate::session_reader::strip_colour;
use battle::json::Json;
use cg_engine::sim::data::{Overrides, NATURES};
use cg_engine::sim::MonSpec;
use env::doubles::live::board::{cg_order, slot_moves, SlotMoves, TruthBoard};
use env::doubles::live::reply::{check_reply, ReplyKind};
use env::doubles::live::session::{LiveConfig, LiveCore, PlayerAnswer, Step};
use env::doubles::offered;
use env::doubles::replays::read_set_dir;
use env::ruleset::{GameType, Ruleset};
use env::teams::{mix, TeamPool};
use ingest::build::build;
use ingest::follow::online::request_points;
use ingest::follow::{Follower, Kind as DecKind};
use ingest::game::Record;
use ingest::line::{parse, Line};
use ingest::picks;
use players::doubles::layout::{move_action, pair, pair_mask, N_PAIRS, N_TURN, PASS, SWITCH0};
use players::Rng;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

pub struct Args {
    pub set: Option<String>,
    pub first: usize,
    pub games: Option<usize>,
    pub seed: u64,
    pub threads: usize,
    pub offer: bool,
    pub strip: bool,
    /// a second play of each unit with the game's own header lines sent first, compared with the first
    pub header: bool,
    /// `random` or `first`
    pub player: String,
    /// the agreement checks: a mask that differs from the offline offered mask is a failure
    pub agree: bool,
}

/// The fewest requests of a whole run on the set, by kind.
const MIN_TURN: usize = 8_000;
const MIN_END: usize = 1_500;
const MIN_MID: usize = 150;

type Counts = BTreeMap<&'static str, usize>;

// counted
const UNITS: &str = "units played";
const UNITS_MIRRORED: &str = "units with our side mirrored";
const THEIR_MIRRORED: &str = "units with their side mirrored";
const RESTARTED: &str = "units restarted";
const REFUSED_GAMES: &str = "games the reader refuses (Illusion, Ally Switch), counted apart";
const REQ_TURN: &str = "turn requests";
const REQ_END: &str = "end-of-turn replace requests";
const REQ_MID: &str = "mid-turn replace requests";
const NO_SCREEN: &str = "request points with no action screen (not sent)";
const ASKED: &str = "requests the player was asked";
const SINGLES: &str = "requests answered with one legal pair";
const SRC_OFFER: &str = "replies with mask_source offer";
const SRC_DERIVED: &str = "replies with mask_source derived";
const REPEATS: &str = "repeated seqs sent";
const STALES: &str = "stale seqs sent";
const RETRIES: &str = "retries sent";
const MASK_DIFF: &str = "asked requests whose mask differs from the offline offered mask (counted, the look-ahead classes not separated)";
const SINGLE_DIFF: &str = "single answers where the offline offered mask holds more than one pair (counted)";
const TRANSFORMED: &str = "requests with a transformed Pokémon of ours on the field";
const MOVES_FOE: &str = "orders checked: moves at a foe";
const MOVES_ALLY: &str = "orders checked: moves at an ally";
const MOVES_NONE: &str = "orders checked: moves with no target";
const FORCED_N: &str = "orders checked: forced";
const SWITCHES: &str = "orders checked: switches";
const PASSES: &str = "orders checked: passes";
const OWN_HP_PERCENT: &str = "HP lines of ours read as a percent (counted)";
const HEADER_UNITS: &str = "units played again with the game's own header lines";
const COLOUR_UNITS: &str = "units played again with the colour letters kept";
const COLOUR_DIFF_IN_PLAY: &str = "replies that differ from the coloured run where an HP of 20 or 50 is in play (counted)";
// must be 0
const NO_TEAM: &str = "games whose team number is not a team of the set";
const NO_PICKS: &str = "games whose picks or offline reading fail";
const BAD_REPLY: &str = "replies not as the contract says";
const NO_REPLY: &str = "requests with no reply";
const WRONG_SEQ: &str = "replies with another seq";
const NOT_ORDERS: &str = "replies with no orders (last resort, cut)";
const PAIR_DIFF: &str = "replies whose orders map to another pair than notes.pair";
const PAIR_OUT: &str = "replies whose pair is not 1 in the mask handed to the player";
const PAIR_DIFF_MIRRORED: &str = "of these in mirrored units";
const ONE_ASKED: &str = "players asked with one legal pair";
const REPEAT_BAD: &str = "repeated seqs that asked the player or answered differently";
const STALE_BAD: &str = "stale seqs answered";
const RETRY_BAD: &str = "retries answered with another seq or other orders";
const RESTART_DIFF: &str = "replies after a restart that differ from the uninterrupted run";
const END_BAD: &str = "units whose status after battle_end is not ended, closed and clean";
const RESULT_BAD: &str = "units whose reader result differs from the game's winner";
const ANOMALIES: &str = "anomalies at the end (reader, session, versions, python, internal)";
const CUTS: &str = "units cut";
const UNPLACED: &str = "unplaced lines";
const UNPARSED: &str = "unparsed lines";
const PANICS: &str = "units whose play panicked";
const HEADER_DIFF: &str = "replies with the game's own header lines that differ from the synthesized header";
const HEADER_COUNT_BAD: &str = "replies whose header_lines differs from the lines of a header kind sent";
const COLOUR_DIFF: &str = "replies that differ from the coloured run where no HP of 20 or 50 is in play";
const THEIR_HP_SCALE: &str = "HP lines of theirs out of a maximum other than 100";

const MUST_BE_0: [&str; 24] = [
    NO_TEAM, NO_PICKS, BAD_REPLY, NO_REPLY, WRONG_SEQ, NOT_ORDERS, PAIR_DIFF, PAIR_OUT, ONE_ASKED, REPEAT_BAD, STALE_BAD, RETRY_BAD, RESTART_DIFF, END_BAD, RESULT_BAD, ANOMALIES, CUTS, UNPLACED, UNPARSED, PANICS, HEADER_DIFF,
    HEADER_COUNT_BAD, COLOUR_DIFF, THEIR_HP_SCALE,
];

/// A reply as text with one note taken out.
fn without_note(text: &str, key: &str) -> String {
    match env::doubles::live::message::read_json(text) {
        Ok(Json::Obj(mut o)) => {
            if let Some(Json::Obj(n)) = o.get_mut("notes") {
                n.remove(key);
            }
            Json::Obj(o).to_string()
        }
        _ => text.to_string(),
    }
}

fn add(c: &mut Counts, k: &'static str, n: usize) {
    *c.entry(k).or_default() += n;
}

fn msg(tag: &str, typ: &str) -> Json {
    let mut m = Json::obj();
    m.set("v", "0.1");
    m.set("battle", tag);
    m.set("type", typ);
    m
}

fn ints(v: &[u8]) -> Json {
    Json::Arr(v.iter().map(|&x| Json::from(x as i64)).collect())
}

fn strs(v: &[String]) -> Json {
    Json::Arr(v.iter().map(|x| Json::from(x.as_str())).collect())
}

/// A set as `battle_start.own_team` holds it (the stats the game shows are not known here: zeros).
pub(crate) fn set_json(m: &MonSpec) -> Json {
    let mut s = Json::obj();
    s.set("species", m.species.id());
    if m.item != cg_engine::sim::data::ItemId::NONE {
        s.set("item", m.item.id());
    }
    s.set("ability", m.ability.id());
    s.set("moves", Json::Arr(m.moves[..m.nmoves as usize].iter().map(|x| Json::from(x.id())).collect()));
    s.set("nature", NATURES[m.nature as usize].id);
    let keys = ["hp", "atk", "def", "spa", "spd", "spe"];
    let (mut p, mut st) = (Json::obj(), Json::obj());
    for (i, k) in keys.iter().enumerate() {
        p.set(k, m.evs[i] as i64);
        st.set(k, 0i64);
    }
    s.set("points", p);
    s.set("stats", st);
    match m.gender {
        1 => s.set("gender", "M"),
        2 => s.set("gender", "F"),
        _ => {}
    }
    s
}

/// The offer the screen shows, from the offline State's offered options (positions in the game's letters).
pub(crate) fn offer_json(opts: &cg_engine::sim::doubles::DSideOptions, team: &[MonSpec], order: [u8; 4], at: [Option<u8>; 2], moves: &SlotMoves, own_mirror: bool) -> Json {
    use cg_engine::sim::doubles::PosKind;
    let mut pos = vec![Json::Null, Json::Null];
    for p in 0..2 {
        let po = &opts.pos[p];
        let mut o = Json::obj();
        o.set("mon", at[p].map_or(Json::Null, |r| Json::from(team[r as usize].species.id())));
        let moves: Vec<String> = if po.kind == PosKind::Move && po.forced.is_none() && !po.struggle {
            (0..4).filter(|&i| po.moves[i]).filter_map(|i| moves[p].as_ref().map(|m| m[i].clone())).filter(|m| !m.is_empty()).collect()
        } else {
            vec![]
        };
        let switches: Vec<String> = (0..4).filter(|&k| po.switches[k]).map(|k| team[order[k] as usize].species.id().to_string()).collect();
        o.set("moves", strs(&moves));
        o.set("switches", strs(&switches));
        o.set("mega", po.mega);
        o.set("locked", po.kind == PosKind::Move && (po.forced.is_some() || po.struggle));
        o.set("pass", po.kind == PosKind::Pass || po.pass);
        pos[p ^ own_mirror as usize] = o;
    }
    let mut j = Json::obj();
    j.set("positions", Json::Arr(pos));
    j
}

/// The driver's own mapping: two orders in the game's letters to a pair (CG's order). `mask`: the singles a
/// forced order may stand for.
pub(crate) struct Map<'a> {
    pub(crate) team: &'a [MonSpec],
    pub(crate) moves: &'a SlotMoves,
    pub(crate) order: [u8; 4],
    pub(crate) at: [Option<u8>; 2],
    pub(crate) own_mirror: bool,
    pub(crate) their_mirror: bool,
}

impl Map<'_> {
    pub(crate) fn pair(&self, orders: &[Json], mask: &[bool; N_PAIRS], c: &mut Counts) -> Option<u16> {
        let mut s = [0u16; 2];
        for (g, o) in orders.iter().enumerate() {
            let p = g ^ self.own_mirror as usize;
            s[p] = match o.get("kind")?.as_str()? {
                "pass" => {
                    add(c, PASSES, 1);
                    PASS
                }
                "switch" => {
                    add(c, SWITCHES, 1);
                    let mon = o.get("mon")?.as_str()?;
                    let k = self.order.iter().position(|&r| self.team[r as usize].species.id() == mon)?;
                    SWITCH0 + k as u16
                }
                "forced" => {
                    add(c, FORCED_N, 1);
                    let singles: Vec<u16> = (0..SWITCH0).filter(|&a| (0..N_TURN as u16).any(|b| mask[if p == 0 { pair(a, b) } else { pair(b, a) } as usize])).collect();
                    if singles.len() == 1 {
                        singles[0]
                    } else {
                        2
                    }
                }
                "move" => {
                    self.at[p]?;
                    let mv = o.get("move")?.as_str()?;
                    let slot = self.moves[p].as_ref()?.iter().position(|m| m == mv)?;
                    let mega = o.get("mega").and_then(|m| m.as_bool()).unwrap_or(false);
                    let loc: i8 = match o.get("target") {
                        None => {
                            add(c, MOVES_NONE, 1);
                            0
                        }
                        Some(t) => {
                            let q = t.get("pos")?.as_i64()? as usize;
                            match t.get("side")?.as_str()? {
                                "opp" => {
                                    add(c, MOVES_FOE, 1);
                                    1 + (q ^ self.their_mirror as usize) as i8
                                }
                                _ => {
                                    add(c, MOVES_ALLY, 1);
                                    -1 - (q ^ self.own_mirror as usize) as i8
                                }
                            }
                        }
                    };
                    move_action(slot as u8, loc, mega)
                }
                _ => return None,
            };
        }
        Some(pair(s[0], s[1]))
    }
}

/// One request the unit sends: where it stands, its message, the driver's mask and mapping inputs.
struct Point {
    at_line: usize,
    blank_first: bool,
    kind: DecKind,
    msg: Json,
    mask: Box<[bool; N_PAIRS]>,
    at: [Option<u8>; 2],
    /// the offline State's moves in the slots of each position
    moves: SlotMoves,
}

/// The player of the driver: a seeded pair of the mask (`random`) or the lowest (`first`).
fn choose(args: &Args, unit_seed: u64, seq: i64, mask: &[u8; N_PAIRS]) -> PlayerAnswer {
    let legal: Vec<u16> = (0..N_PAIRS as u16).filter(|&p| mask[p as usize] == 1).collect();
    if legal.is_empty() {
        return PlayerAnswer { pair: N_PAIRS as u16, ranking: vec![], notes: None };
    }
    let p = if args.player == "first" { legal[0] } else { legal[Rng::new(mix(unit_seed, seq as u64)).below(legal.len())] };
    PlayerAnswer { pair: p, ranking: legal, notes: None }
}

/// Plays one unit; the replies of the requests by seq. `restart`: drop the session before this request index
/// and send everything again, answered requests replayed.
#[allow(clippy::too_many_arguments)]
fn play(args: &Args, gi: usize, texts: &[String], lines: &[Line], teams: [&[MonSpec]; 2], played: [[u8; 4]; 2], seat: usize, pts: &[Point], ov: &Overrides, ruleset: &str, opp: &[String], res: (i8, bool, bool), restart: Option<usize>, header: Option<&[String]>, c: &mut Counts) -> BTreeMap<i64, String> {
    let tag = format!("g{}-s{}", gi, seat);
    let unit_seed = mix(mix(args.seed, gi as u64), seat as u64);
    let mut rng = Rng::new(mix(unit_seed, 7));
    let mk = || {
        let board = TruthBoard { teams: [teams[0].to_vec(), teams[1].to_vec()], order: [cg_order(played[0]), cg_order(played[1])], overrides: ov.clone() };
        let mut cfg = LiveConfig::new(ruleset);
        cfg.seed = args.seed;
        cfg.player = args.player.clone();
        LiveCore::new(cfg, Box::new(board))
    };
    let Ok(mut core) = mk() else {
        add(c, PANICS, 1);
        return BTreeMap::new();
    };
    let own_mirror = played[seat][0] > played[seat][1];
    let mut sent: Vec<Json> = Vec::new();
    let mut out: BTreeMap<i64, String> = BTreeMap::new();
    let mut start = msg(&tag, "battle_start");
    start.set("seat", seat as i64);
    start.set("own_team", Json::Arr(teams[seat].iter().map(set_json).collect()));
    start.set("opp_preview", strs(opp));
    start.set("picks", ints(&played[seat]));
    let _ = core.handle(&start);
    sent.push(start);
    let pv = msg(&tag, "preview_request");
    let r = reply_of(core.handle(&pv));
    if r.as_ref().and_then(|r| r.get("picks")).map(|p| p.to_string()) != Some(ints(&played[seat]).to_string()) {
        add(c, BAD_REPLY, 1);
    }
    sent.push(pv);
    if let Some(h) = header {
        let mut m = msg(&tag, "lines");
        m.set("lines", strs(h));
        let _ = core.handle(&m);
        sent.push(m);
    }
    let first_switch = lines.iter().position(|l| matches!(l, Line::Switch { .. })).unwrap_or(lines.len());
    let last = lines.iter().rposition(|l| !matches!(l, Line::Win(_) | Line::Tie)).map_or(0, |i| i + 1);
    let mut fed = first_switch;
    let send_lines = |core: &mut LiveCore, upto: usize, fed: &mut usize, rng: &mut Rng, sent: &mut Vec<Json>| {
        while *fed < upto {
            let n = (1 + rng.below(8)).min(upto - *fed);
            let mut m = msg(&tag, "lines");
            m.set("lines", strs(&texts[*fed..*fed + n]));
            let _ = core.handle(&m);
            sent.push(m);
            *fed += n;
        }
    };
    for (i, p) in pts.iter().enumerate() {
        if restart == Some(i) {
            add(c, RESTARTED, 1);
            let Ok(mut fresh) = mk() else { return out };
            for m in &sent {
                let mut m = m.clone();
                match m.get("type").and_then(|t| t.as_str()) {
                    Some("preview_request") => {
                        m.set("replay", true);
                        let mut pl = Json::obj();
                        pl.set("picks", ints(&played[seat]));
                        m.set("played", pl);
                    }
                    Some("decision_request") => {
                        let seq = m.get("seq").and_then(|s| s.as_i64()).unwrap_or(-1);
                        m.set("replay", true);
                        if let Some(o) = out.get(&seq).and_then(|t| env::doubles::live::message::read_json(t).ok()).and_then(|r| r.get("orders").cloned()) {
                            let mut pl = Json::obj();
                            pl.set("orders", o);
                            m.set("played", pl);
                        }
                    }
                    _ => {}
                }
                let _ = fresh.handle(&m);
            }
            let _ = fresh.take_events();
            core = fresh;
        }
        let upto = p.at_line + p.blank_first as usize;
        send_lines(&mut core, upto.min(last), &mut fed, &mut rng, &mut sent);
        let seq = p.msg.get("seq").and_then(|s| s.as_i64()).unwrap();
        add(c, if p.kind == DecKind::Turn { REQ_TURN } else if p.kind == DecKind::EndReplace { REQ_END } else { REQ_MID }, 1);
        let map = Map { team: teams[seat], moves: &p.moves, order: cg_order(played[seat]), at: p.at, own_mirror, their_mirror: played[1 - seat][0] > played[1 - seat][1] };
        let mut handed: Option<Box<[u8; N_PAIRS]>> = None;
        let step = match core.handle(&p.msg) {
            Step::Ask(o) => {
                add(c, ASKED, 1);
                let n = o.mask.iter().filter(|x| **x == 1).count();
                if n == 1 {
                    add(c, ONE_ASKED, 1);
                }
                if o.mask.iter().zip(p.mask.iter()).any(|(a, b)| (*a == 1) != *b) {
                    add(c, MASK_DIFF, 1);
                }
                let a = choose(args, unit_seed, seq, &o.mask);
                handed = Some(o.mask.clone());
                core.answer(o.seq, a)
            }
            s => s,
        };
        sent.push(p.msg.clone());
        let Some(r) = reply_of(step) else {
            add(c, NO_REPLY, 1);
            continue;
        };
        let text = r.to_string();
        match check_reply(&r) {
            Ok(ReplyKind::Orders) => {}
            Ok(_) => add(c, NOT_ORDERS, 1),
            Err(e) => {
                add(c, BAD_REPLY, 1);
                debug(&format!("bad reply game {} seat {} seq {}: {}", gi, seat, seq, e));
            }
        }
        if r.get("seq").and_then(|s| s.as_i64()) != Some(seq) {
            add(c, WRONG_SEQ, 1);
        }
        let notes = r.get("notes");
        match notes.and_then(|n| n.get("mask_source")).and_then(|s| s.as_str()) {
            Some("offer") => add(c, SRC_OFFER, 1),
            Some("derived") => add(c, SRC_DERIVED, 1),
            _ => {}
        }
        let single = notes.and_then(|n| n.get("single")).and_then(|s| s.as_bool()) == Some(true);
        if single {
            add(c, SINGLES, 1);
            if p.mask.iter().filter(|x| **x).count() > 1 {
                add(c, SINGLE_DIFF, 1);
            }
        }
        if let Some(orders) = r.get("orders").and_then(|o| o.as_arr()) {
            let ref_mask: Box<[bool; N_PAIRS]> = match &handed {
                Some(m) => {
                    let mut b = Box::new([false; N_PAIRS]);
                    for (x, y) in b.iter_mut().zip(m.iter()) {
                        *x = *y == 1;
                    }
                    b
                }
                None => p.mask.clone(),
            };
            let got = map.pair(orders, &ref_mask, c);
            let said = notes.and_then(|n| n.get("pair")).and_then(|x| x.as_i64()).map(|x| x as u16);
            if got.is_none() || (said.is_some() && got != said) {
                add(c, PAIR_DIFF, 1);
                debug(&format!("pair differs game {} seat {} seq {}: {:?} vs {:?}, kinds {:?}, mirrored {}", gi, seat, seq, got, said, shape(orders), own_mirror));
                if own_mirror {
                    add(c, PAIR_DIFF_MIRRORED, 1);
                }
            }
            if let (Some(g), Some(m)) = (got, &handed) {
                if m[g as usize] != 1 {
                    add(c, PAIR_OUT, 1);
                    debug(&format!("pair outside game {} seat {} seq {}: {} kinds {:?}", gi, seat, seq, g, shape(orders)));
                }
            }
        }
        out.insert(seq, text.clone());
        // the same seq again, then an older one, then a retry under a new seq
        if rng.below(8) == 0 {
            add(c, REPEATS, 1);
            match core.handle(&p.msg) {
                Step::Reply(r2) if r2.get("orders").map(|o| o.to_string()) == r.get("orders").map(|o| o.to_string()) && r2.get("notes").and_then(|n| n.get("repeated")).is_some() => {}
                _ => add(c, REPEAT_BAD, 1),
            }
            add(c, STALES, 1);
            let mut old = p.msg.clone();
            old.set("seq", seq - 1);
            if !matches!(core.handle(&old), Step::None) {
                add(c, STALE_BAD, 1);
            }
            // part of the message list a restart sends again (the stale count is in later notes)
            sent.push(old);
        }
        if rng.below(8) == 0 {
            add(c, RETRIES, 1);
            let mut rt = msg(&tag, "decision_request");
            rt.set("seq", seq + 1);
            rt.set("kind", p.msg.get("kind").cloned().unwrap_or(Json::Null));
            rt.set("when", p.msg.get("when").cloned().unwrap_or(Json::Null));
            rt.set("retry", true);
            match core.handle(&rt) {
                Step::Reply(r3) if r3.get("seq").and_then(|s| s.as_i64()) == Some(seq + 1) && r3.get("orders").map(|o| o.to_string()) == r.get("orders").map(|o| o.to_string()) => {}
                _ => add(c, RETRY_BAD, 1),
            }
        }
    }
    send_lines(&mut core, last, &mut fed, &mut rng, &mut sent);
    // the result: ours by the game's winner and end
    let (result, want) = match res {
        (w, _, _) if w == seat as i8 => (if res.1 { "forfeit" } else { "win" }, if seat == 0 { "p1" } else { "p2" }),
        (w, _, _) if w == 1 - seat as i8 => ("loss", if seat == 0 { "p2" } else { "p1" }),
        (_, _, true) => ("tie", "tie"),
        _ => ("unknown", "none"),
    };
    let mut end = msg(&tag, "battle_end");
    end.set("result", result);
    let _ = core.handle(&end);
    let st = core.status(None);
    let s = st.get("status").unwrap();
    let clean = s.get("ended").and_then(|x| x.as_bool()) == Some(true) && s.get("open_request").map_or(false, Json::is_null);
    if !clean {
        add(c, END_BAD, 1);
    }
    if s.get("reader").and_then(|r| r.get("result")).and_then(|x| x.as_str()) != Some(want) {
        add(c, RESULT_BAD, 1);
    }
    add(c, ANOMALIES, core.anomalies().len());
    let (own_pct, their_scale) = core.hp_counts();
    add(c, OWN_HP_PERCENT, own_pct);
    add(c, THEIR_HP_SCALE, their_scale);
    if !s.get("cut").map_or(true, Json::is_null) {
        add(c, CUTS, 1);
    }
    let rd = s.get("reader").unwrap();
    add(c, UNPLACED, rd.get("unplaced").and_then(|x| x.as_i64()).unwrap_or(0) as usize);
    add(c, UNPARSED, rd.get("unparsed").and_then(|x| x.as_i64()).unwrap_or(0) as usize);
    out
}

/// A note for a failure when `CG_REPLAY_DEBUG` is set: indices, pairs and order shapes only, never a game's text.
fn debug(what: &str) {
    if std::env::var_os("CG_REPLAY_DEBUG").is_some() {
        eprintln!("{}", what);
    }
}

/// The kinds and target sides of orders, without their moves or Pokémon.
fn shape(orders: &[Json]) -> Vec<String> {
    orders
        .iter()
        .map(|o| {
            let k = o.get("kind").and_then(|k| k.as_str()).unwrap_or("?");
            let t = o.get("target").map_or(String::new(), |t| format!(" {}{}", t.get("side").and_then(|x| x.as_str()).unwrap_or("?"), t.get("pos").and_then(|x| x.as_i64()).unwrap_or(-1)));
            let m = if o.get("mega").and_then(|x| x.as_bool()) == Some(true) { " mega" } else { "" };
            format!("{}{}{}", k, t, m)
        })
        .collect()
}

fn reply_of(s: Step) -> Option<Json> {
    match s {
        Step::Reply(r) => Some(r),
        _ => None,
    }
}

/// The units of one game: both seats, each with its request points read offline.
#[allow(clippy::too_many_arguments)]
/// Whether a Pokémon's latest HP shown before line `upto` is a 20 or a 50 with a colour letter.
fn in_play_at(lines: &[Line], texts: &[String], upto: usize) -> bool {
    let mut last: BTreeMap<(u8, String), bool> = BTreeMap::new();
    for (l, t) in lines.iter().zip(texts).take(upto) {
        let who = match l {
            Line::Damage(h) | Line::Heal(h) | Line::SetHp(h) => &h.who,
            Line::Switch { who, hp: Some(_), .. } => who,
            _ => continue,
        };
        last.insert((who.side, who.name.clone()), strip_colour(t).1 > 0);
    }
    last.values().any(|x| *x)
}

fn game(args: &Args, gi: usize, rec: &Record, pool: &TeamPool, inverse: &[usize], ov: &Overrides, ruleset: &str, c: &mut Counts) {
    let team = |k: u32| inverse.get(k as usize).copied().filter(|&x| x != usize::MAX);
    let (Some(a), Some(b)) = (team(rec.teams[0]), team(rec.teams[1])) else {
        add(c, NO_TEAM, 1);
        return;
    };
    let Ok(lines) = rec.lines.iter().map(|x| parse(x)).collect::<Result<Vec<Line>, _>>() else {
        add(c, UNPARSED, 1);
        return;
    };
    if picks::refusal(&lines).is_some() {
        add(c, REFUSED_GAMES, 1);
        return;
    }
    let Ok(pk) = picks::infer(&lines) else {
        add(c, NO_PICKS, 1);
        return;
    };
    let played = [pk[0].as_played(), pk[1].as_played()];
    let teams: [&[MonSpec]; 2] = [&pool.teams[a][..], &pool.teams[b][..]];
    let order = [cg_order(played[0]), cg_order(played[1])];
    let mut f = Follower::new_mirrored([pk[0].order, pk[1].order], [pk[0].mirror, pk[1].mirror]);
    for l in &lines {
        if f.feed(l).is_err() {
            add(c, NO_PICKS, 1);
            return;
        }
    }
    if f.finish().is_err() {
        add(c, NO_PICKS, 1);
        return;
    }
    let steps = f.take_steps_unsettled();
    let decs: Vec<&ingest::follow::Step> = steps.iter().filter(|s| s.decision.is_some()).collect();
    let texts: Vec<String> = if args.strip { rec.lines.iter().map(|x| strip_colour(x).0).collect() } else { rec.lines.clone() };
    let opp_of = |side: u8| -> Vec<String> {
        lines
            .iter()
            .filter_map(|l| match l {
                Line::Poke { side: s, details, .. } if *s == side => Some(cg_engine::sim::data::to_id(&details.species)),
                _ => None,
            })
            .collect()
    };
    for seat in 0..2usize {
        let mut rng = Rng::new(mix(mix(args.seed, gi as u64), 100 + seat as u64));
        let mut pts = Vec::new();
        let mut seq = 0i64;
        for rp in request_points(&steps, seat) {
            if rp.no_choice {
                add(c, NO_SCREEN, 1);
                continue;
            }
            let st = decs[rp.decision];
            let (Some(d), Some(r)) = (&st.decision, &st.record) else { continue };
            let Ok(bt) = build(r, teams, &order, d, ov) else {
                add(c, NO_PICKS, 1);
                return;
            };
            let opts = offered(&bt.state, seat, &bt.state.doubles_options()[seat]);
            let at = r.sides[seat].at;
            let moves = slot_moves(&bt.state, seat);
            if at.iter().flatten().any(|&x| r.sides[seat].mons.get(x as usize).map_or(false, |m| m.transformed.is_some())) {
                add(c, TRANSFORMED, 1);
            }
            seq += 2;
            let mut m = msg(&format!("g{}-s{}", gi, seat), "decision_request");
            m.set("seq", seq);
            m.set("kind", if rp.kind == DecKind::Turn { "turn" } else { "replace" });
            m.set("when", match rp.kind {
                DecKind::Turn => "turn_start",
                DecKind::EndReplace => "end_of_turn",
                DecKind::MidReplace => "mid_turn",
            });
            if args.offer {
                m.set("offer", offer_json(&opts, teams[seat], order[seat], at, &moves, played[seat][0] > played[seat][1]));
            }
            let blank_first = rp.kind != DecKind::Turn && matches!(lines.get(rp.at_line), Some(Line::Blank)) && rng.below(2) == 0;
            pts.push(Point { at_line: rp.at_line, blank_first, kind: rp.kind, msg: m, mask: Box::new(pair_mask(&opts)), at, moves });
        }
        let opp = opp_of(1 - seat as u8);
        add(c, UNITS, 1);
        if played[seat][0] > played[seat][1] {
            add(c, UNITS_MIRRORED, 1);
        }
        if pk[1 - seat].mirror {
            add(c, THEIR_MIRRORED, 1);
        }
        let restart = (rng.below(10) == 0 && !pts.is_empty()).then(|| rng.below(pts.len()));
        let ruleset_name = ruleset;
        let res = (rec.winner, rec.end == 1, lines.iter().any(|l| matches!(l, Line::Tie)));
        let whole = play(args, gi, &texts, &lines, teams, played, seat, &pts, ov, ruleset_name, &opp, res, None, None, c);
        if args.header {
            let first_switch = lines.iter().position(|l| matches!(l, Line::Switch { .. })).unwrap_or(lines.len());
            let head = &texts[..first_switch];
            let head_kinds = head.iter().filter(|t| env::doubles::live::message::is_header(t)).count();
            let with_head = play(args, gi, &texts, &lines, teams, played, seat, &pts, ov, ruleset_name, &opp, res, None, Some(head), &mut Counts::new());
            add(c, HEADER_UNITS, 1);
            for (s, t) in &whole {
                let h = with_head.get(s);
                if h.map(|h| without_note(h, "header_lines")) != Some(without_note(t, "header_lines")) {
                    add(c, HEADER_DIFF, 1);
                    debug(&format!("header run differs game {} seat {} seq {}", gi, seat, s));
                }
                let said = h.and_then(|h| env::doubles::live::message::read_json(h).ok()).and_then(|j| j.get("notes").and_then(|n| n.get("header_lines")).and_then(|x| x.as_i64()));
                if h.map_or(false, |h| h.contains("\"orders\"")) && said != Some(head_kinds as i64) {
                    add(c, HEADER_COUNT_BAD, 1);
                }
            }
        }
        if args.strip {
            let coloured = play(args, gi, &rec.lines, &lines, teams, played, seat, &pts, ov, ruleset_name, &opp, res, None, None, &mut Counts::new());
            add(c, COLOUR_UNITS, 1);
            for p in &pts {
                let s = p.msg.get("seq").and_then(|x| x.as_i64()).unwrap_or(-1);
                if whole.get(&s) != coloured.get(&s) {
                    if in_play_at(&lines, &rec.lines, p.at_line) {
                        add(c, COLOUR_DIFF_IN_PLAY, 1);
                    } else {
                        add(c, COLOUR_DIFF, 1);
                        debug(&format!("colour run differs game {} seat {} seq {}", gi, seat, s));
                    }
                }
            }
        }
        if let Some(k) = restart {
            let mut scratch = Counts::new();
            let again = play(args, gi, &texts, &lines, teams, played, seat, &pts, ov, ruleset_name, &opp, res, Some(k), None, &mut scratch);
            add(c, RESTARTED, scratch.get(RESTARTED).copied().unwrap_or(0));
            let later: Vec<i64> = pts[k..].iter().filter_map(|p| p.msg.get("seq").and_then(|s| s.as_i64())).collect();
            for s in later {
                if whole.get(&s) != again.get(&s) {
                    add(c, RESTART_DIFF, 1);
                    let notes = |x: Option<&String>| x.and_then(|t| env::doubles::live::message::read_json(t).ok()).and_then(|j| j.get("notes").cloned()).map(|n| n.to_string());
                    debug(&format!("restart differs game {} seat {} seq {} after {}: {:?} vs {:?}", gi, seat, s, k, notes(whole.get(&s)), notes(again.get(&s))));
                }
            }
        }
    }
}

pub fn run(args: &Args, t0: Instant, seconds: f64) -> i32 {
    std::panic::set_hook(Box::new(|_| eprintln!("panic")));
    let Some(dir) = args.set.as_deref() else {
        eprintln!("doubles_session_check: --section replay needs --set");
        return 2;
    };
    let set = match read_set_dir(Path::new(dir)) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("doubles_session_check: the set cannot be read: {}", e.split(':').next().unwrap_or(""));
            return 2;
        }
    };
    let Some(rs_name) = set.ruleset.clone() else {
        eprintln!("doubles_session_check: the set names no ruleset");
        return 2;
    };
    let rs = match Ruleset::load(&rs_name).and_then(|r| r.require(GameType::Doubles).map(|_| r)) {
        Ok(r) => std::sync::Arc::new(r),
        Err(e) => {
            eprintln!("doubles_session_check: the set's ruleset: {}", e);
            return 2;
        }
    };
    let ov = rs.overrides.clone();
    let pool = match TeamPool::read_under(&set.teams_json, Some(rs)) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("doubles_session_check: the set's teams: {}", e);
            return 2;
        }
    };
    let mut inverse = vec![usize::MAX; pool.file_count];
    for (k, &f) in pool.file_index.iter().enumerate() {
        inverse[f] = k;
    }
    let n = set.games.len();
    let from = args.first.min(n);
    let end = args.games.map_or(n, |g| from.saturating_add(g).min(n));
    if from >= end {
        eprintln!("doubles_session_check: no game from {} (the set holds {})", from, n);
        return 2;
    }
    let next = AtomicUsize::new(from);
    let stopped = AtomicBool::new(false);
    let total: Mutex<Counts> = Mutex::new(Counts::new());
    let done: Mutex<Vec<usize>> = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..args.threads.max(1) {
            s.spawn(|| {
                let mut mine = Counts::new();
                let mut fin = Vec::new();
                loop {
                    if t0.elapsed().as_secs_f64() >= seconds {
                        stopped.store(true, Ordering::Relaxed);
                        break;
                    }
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    if k >= end {
                        break;
                    }
                    let mut one = Counts::new();
                    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| game(args, k, &set.games[k], &pool, &inverse, &ov, &rs_name, &mut one))).is_err() {
                        one = Counts::new();
                        add(&mut one, PANICS, 1);
                    }
                    for (k2, v) in one {
                        add(&mut mine, k2, v);
                    }
                    fin.push(k);
                }
                let mut t = total.lock().unwrap();
                for (k2, v) in mine {
                    add(&mut t, k2, v);
                }
                done.lock().unwrap().extend(fin);
            });
        }
    });
    let t = total.into_inner().unwrap();
    let mut d = done.into_inner().unwrap();
    d.sort_unstable();
    let in_row = d.iter().enumerate().take_while(|(i, k)| **k == from + i).count();
    let g = |k: &str| t.get(k).copied().unwrap_or(0);
    println!(
        "REPLAY source set <set>: games {} to {} of {}; threads {}; player {}; {}{}",
        from,
        end - 1,
        n,
        args.threads,
        args.player,
        if args.offer { "offer from the offline State" } else { "no offer" },
        if args.strip { "; colour letters taken off" } else { "" }
    );
    if args.header {
        println!("REPLAY each unit played again with the game's own header lines");
    }
    let mut bad = 0;
    if args.agree {
        // every differing pair fails here, so no cause (a look-ahead class, a locked move) is split out
        for k in [MASK_DIFF, SINGLE_DIFF] {
            println!("REPLAY {} {} (must be 0 in the agreement checks)", k, g(k));
            bad += g(k);
        }
    }
    for k in [
        UNITS, UNITS_MIRRORED, THEIR_MIRRORED, RESTARTED, REFUSED_GAMES, REQ_TURN, REQ_END, REQ_MID, NO_SCREEN, TRANSFORMED, ASKED, SINGLES, SRC_OFFER, SRC_DERIVED, REPEATS, STALES, RETRIES, MASK_DIFF, SINGLE_DIFF, MOVES_FOE,
        MOVES_ALLY, MOVES_NONE, FORCED_N, SWITCHES, PASSES, OWN_HP_PERCENT, HEADER_UNITS, COLOUR_UNITS, COLOUR_DIFF_IN_PLAY,
    ] {
        println!("REPLAY {} {}", k, g(k));
    }
    for k in MUST_BE_0 {
        println!("REPLAY {} {} (must be 0)", k, g(k));
        bad += g(k);
        if k == PAIR_DIFF {
            println!("REPLAY   {} {}", PAIR_DIFF_MIRRORED, g(PAIR_DIFF_MIRRORED));
        }
    }
    let whole = from == 0 && end == n;
    let met = g(REQ_TURN) >= MIN_TURN && g(REQ_END) >= MIN_END && g(REQ_MID) >= MIN_MID;
    println!(
        "REPLAY minimum of a whole run: turn {} end-of-turn {} mid-turn {}: {} {} {}: {}",
        MIN_TURN,
        MIN_END,
        MIN_MID,
        g(REQ_TURN),
        g(REQ_END),
        g(REQ_MID),
        if met { "met" } else if whole { "below" } else { "below (a part: the parts add up)" }
    );
    if whole && !met {
        bad += 1;
    }
    println!("REPLAY failures {} (must be 0)", bad);
    println!("time {:.2} s", t0.elapsed().as_secs_f64());
    if stopped.load(Ordering::Relaxed) || in_row < end - from {
        println!("STOPPED after {} games, next game index {}: not a pass", in_row, from + in_row);
        return 2;
    }
    if bad == 0 {
        println!("PASS");
        0
    } else {
        println!("FAIL");
        1
    }
}
