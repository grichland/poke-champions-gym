//! Section REFUSE: the refusal loop and the hidden-trap memory on the simulator. Engine games (`--teams`, more
//! than once) are played in the per-seat slot, our seat by the session core and the other seat by the built-in
//! random player. The lines of each step are written as the game goes (our side exact, theirs a percent) and
//! sent before each of our requests. The reference board is the slot's own offered options (the screen's view,
//! hidden choices included); the offer is made from the same options. The game's verdict is the slot's true
//! options: a pair outside their pair mask is refused, and the next request carries `refused` (with `position`
//! in half of the games). The player ranks first the pairs the game will refuse (it reads the true options
//! through a side channel), so every hidden choice is tried.
//!
//! What the checks can catch: the mask handed to the player is compared with the board's offered mask less the
//! refused pairs, the removed singles and the remembered traps as this tool keeps them; since the offer is made
//! from the same options, the mask can only differ through the session's own loop and memory (or a leak of the
//! true options). A tenth of the units with a refusal are played again on a session rebuilt from the whole
//! message list (replayed requests marked, the refused ones without `played`): every later reply and the memory
//! must equal the uninterrupted session's.
//!
//! Both sides are brought with the leads and the bench in roster order, so the game's letters are CG's order (a
//! mirrored side is checked by the replay section and the session's tests). Refusals whose orders cannot be
//! read are checked on a made-up battle (`session_unreadable`).

use crate::session_replay::{offer_json, set_json, Map};
use battle::json::Json;
use cg_engine::sim::MonSpec;
use env::doubles::layout::{pair, pair_mask, unpair, DKind, N_PAIRS, N_TURN};
use env::doubles::live::board::{slot_moves, Reference, Versioner, VersionsInput};
use env::doubles::live::reply::{check_reply, ReplyKind};
use env::doubles::live::session::{LiveConfig, LiveCore, PlayerAnswer, Step, MAX_REFUSALS};
use env::doubles::{builtin_pair, DConfig, DCounters, DCtx, DSlot};
use env::ruleset::{GameType, Ruleset, DEFAULT_DOUBLES};
use env::teams::{mix, Team, TeamPool};
use ingest::follow::is_illusion_user;
use ingest::line::Line;
use ingest::write::{HpMode, Writer};
use players::doubles::by_name;
use players::doubles::layout::{PASS, SWITCH0};
use players::Rng;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// The fewest of a whole run: games, decisions with a hidden choice, of them with a hidden trap switch and with
/// a hidden Imprison move.
pub const MIN_GAMES: usize = 1_000;
pub const MIN_UNITS: usize = 300;
pub const MIN_TRAP: usize = 100;
pub const MIN_IMPRISON: usize = 20;
/// Runs of the made-up battle with refusals whose orders cannot be read (`session_unreadable`).
const UNREADABLE_RUNS: u64 = 64;

pub struct Args {
    pub teams: Vec<String>,
    pub games: usize,
    pub first: usize,
    pub seed: u64,
    pub threads: usize,
    pub ruleset: Option<String>,
    /// a deliberate break: `a` the session given the true options as its board (the true mask handed out),
    /// `b` each reply after a refusal swapped for the refused one, `c` this tool's memory never ending
    pub brk: Option<String>,
}

type Counts = BTreeMap<String, usize>;

/// An example of a failing count: where it stands (no line text).
fn ex(c: &mut Counts, kind: &str, here: &str) {
    add(c, &format!("example {}: {}", kind, here), 1);
}

fn add(c: &mut Counts, k: &str, n: usize) {
    *c.entry(k.to_string()).or_default() += n;
}

// counted
const GAMES: &str = "games played";
const ILLUSION: &str = "games with an Illusion user (the session cuts them at the header), counted apart";
const NO_DECISION: &str = "games that end before any decision is asked, counted apart";
const DECISIONS: &str = "our decisions";
const UNITS: &str = "decisions with a hidden choice (offered mask differs from the true one)";
const UNITS_TRAP: &str = "of them with a hidden trap switch";
const UNITS_IMPRISON: &str = "of them with a hidden Imprison move";
const REFUSALS: &str = "refusals sent";
const WITH_POSITION: &str = "refusals sent with a position";
const LAST_RESORT: &str = "decisions that fell to a last-resort pair";
const MEM_SET: &str = "traps remembered by this tool";
const MEM_HELD: &str = "requests where a remembered trap held";
const MEM_ENDED: &str = "remembered traps that ended (a foe left or came in)";
const RESTARTS: &str = "units played again on a rebuilt session";
const RETRIES: &str = "retries sent";
const ASKS: &str = "masks handed to the player";
const REFUSED_GAMES: &str = "games the reader refuses (Ally Switch used: cut by the contract), counted apart";
// must be 0
pub const FINAL_BAD: &str = "decisions whose final answer is not in the true pair mask";
pub const UNRESOLVED: &str = "decisions not resolved within max_refusals";
pub const TWICE: &str = "pairs offered twice in one decision";
pub const MASK_BAD: &str = "masks handed to the player that differ from the board's offered mask less refusals and memory";
pub const LEAK: &str = "masks handed to the player holding a pair outside the board's offered mask";
pub const NO_ORDERS: &str = "replies with no orders";
pub const BAD_REPLY: &str = "replies not as the contract says";
pub const PAIR_DIFF: &str = "replies whose orders map to another pair than notes.pair";
pub const RETRY_BAD: &str = "retries answered with another seq, other orders or another refusal count";
pub const RESTART_DIFF: &str = "replies after a rebuild that differ from the uninterrupted session's";
pub const MEM_DIFF: &str = "rebuilt sessions whose refused, removed or trapped differ";
pub const ANOMALIES: &str = "anomalies at the end";
pub const END_BAD: &str = "games whose status after battle_end is not ended and closed";
pub const CUTS: &str = "games cut";
pub const PANICS: &str = "games whose play panicked";
pub const CUT_REPLY_BAD: &str = "requests of a cut battle answered other than with a cut reply";
const MUST_BE_0: [&str; 16] = [FINAL_BAD, UNRESOLVED, TWICE, MASK_BAD, LEAK, NO_ORDERS, BAD_REPLY, PAIR_DIFF, RETRY_BAD, RESTART_DIFF, MEM_DIFF, ANOMALIES, END_BAD, CUTS, CUT_REPLY_BAD, PANICS];

/// The board a request's mask comes from: the slot's offered options, set by the tool before each request.
#[derive(Clone, Default)]
struct Cell(Arc<Mutex<Option<Reference>>>);

impl Cell {
    fn set(&self, r: &Reference) {
        *self.0.lock().unwrap() = Some(r.clone());
    }
}

struct SlotBoard(Cell);

impl Versioner for SlotBoard {
    fn reference(&self, _input: &VersionsInput) -> Result<Reference, String> {
        self.0 .0.lock().unwrap().clone().ok_or_else(|| "no board".to_string())
    }
    fn name(&self) -> &'static str {
        "slot"
    }
}

fn new_core(ruleset: &str, seed: u64, max_refusals: usize) -> Result<(LiveCore, Cell), String> {
    let cell = Cell::default();
    let mut cfg = LiveConfig::new(ruleset);
    cfg.seed = seed;
    cfg.player = "trap_seeker".into();
    cfg.max_refusals = max_refusals;
    Ok((LiveCore::new(cfg, Box::new(SlotBoard(cell.clone())))?, cell))
}

/// The test player: the pairs of the mask the game will refuse first, then the rest, each part in a seeded
/// order; the first of them as its pair. The same mask gives the same answer.
pub fn seek(mask: &[u8; N_PAIRS], truth: &[bool; N_PAIRS], seed: u64) -> PlayerAnswer {
    let mut legal: Vec<u16> = (0..N_PAIRS as u16).filter(|&p| mask[p as usize] == 1).collect();
    let mut rng = Rng::new(seed);
    let keys: Vec<u64> = (0..N_PAIRS).map(|_| rng.next_u64()).collect();
    legal.sort_by_key(|&p| (truth[p as usize], keys[p as usize]));
    PlayerAnswer { pair: legal.first().copied().unwrap_or(N_PAIRS as u16), ranking: legal, notes: None }
}

/// Where a refused pair is wrong: the position whose single no true pair holds (None: both, or the pair only).
pub fn refused_position(p: u16, truth: &[bool; N_PAIRS]) -> Option<u8> {
    let (l, r) = unpair(p);
    let left_ok = (0..N_TURN as u16).any(|x| truth[pair(l, x) as usize]);
    let right_ok = (0..N_TURN as u16).any(|x| truth[pair(x, r) as usize]);
    match (left_ok, right_ok) {
        (false, _) => Some(0),
        (true, false) => Some(1),
        _ => None,
    }
}

fn msg(tag: &str, typ: &str) -> Json {
    let mut m = Json::obj();
    m.set("v", "0.1");
    m.set("battle", tag);
    m.set("type", typ);
    m
}

/// A message sent to the session, with what its replay after a rebuild needs.
#[derive(Clone)]
enum Sent {
    Plain(Json),
    /// a decision request: its board, and the orders the game took (None: refused, or not known)
    Req { msg: Json, board: Reference, took: Option<Json> },
}

/// A session and its board; the replies it gave and the masks it handed out for the last message.
struct One {
    core: LiveCore,
    cell: Cell,
}

impl One {
    /// One message; the reply, and the masks the player was handed on the way.
    fn send(&mut self, m: &Json, truth: &[bool; N_PAIRS], seed: u64) -> (Option<Json>, Vec<Box<[u8; N_PAIRS]>>) {
        let mut s = self.core.handle(m);
        let mut asks = Vec::new();
        let out = loop {
            match s {
                Step::Reply(r) => break Some(r),
                Step::None | Step::AskPicks { .. } => break None,
                Step::Ask(o) => {
                    asks.push(o.mask.clone());
                    let a = seek(&o.mask, truth, seed);
                    s = self.core.answer(o.seq, a);
                }
            }
        };
        self.core.take_events();
        (out, asks)
    }
}

/// The run of one game: the session, a rebuilt one after a restart, the messages sent.
struct Game<'a> {
    a: One,
    b: Option<One>,
    sent: Vec<Sent>,
    ruleset: &'a str,
    seed: u64,
    c: &'a mut Counts,
}

impl Game<'_> {
    /// A message to the session (and to the rebuilt one, whose reply must be the same).
    fn send(&mut self, m: Json, board: Option<&Reference>, truth: &[bool; N_PAIRS], seed: u64) -> (Option<Json>, Vec<Box<[u8; N_PAIRS]>>) {
        if let Some(r) = board {
            self.a.cell.set(r);
        }
        let (ra, asks) = self.a.send(&m, truth, seed);
        if let Some(b) = self.b.as_mut() {
            if let Some(r) = board {
                b.cell.set(r);
            }
            let (rb, _) = b.send(&m, truth, seed);
            if ra.as_ref().map(Json::to_string) != rb.as_ref().map(Json::to_string) {
                add(self.c, RESTART_DIFF, 1);
            }
            if self.a.core.refusal_memory() != b.core.refusal_memory() {
                add(self.c, MEM_DIFF, 1);
            }
        }
        self.sent.push(match board {
            Some(r) => Sent::Req { msg: m, board: r.clone(), took: None },
            None => Sent::Plain(m),
        });
        (ra, asks)
    }

    /// The session dropped and rebuilt from every message sent so far, answered requests replayed.
    fn rebuild(&mut self, truth: &[bool; N_PAIRS], seed: u64) -> Result<(), String> {
        let (core, cell) = new_core(self.ruleset, self.seed, self.a.core.config().max_refusals)?;
        let mut b = One { core, cell };
        for s in &self.sent {
            match s {
                Sent::Plain(m) => {
                    let mut m = m.clone();
                    if m.get("type").and_then(|t| t.as_str()) == Some("preview_request") {
                        m.set("replay", true);
                    }
                    b.send(&m, truth, seed);
                }
                Sent::Req { msg, board, took } => {
                    let mut m = msg.clone();
                    m.set("replay", true);
                    if let Some(o) = took {
                        let mut p = Json::obj();
                        p.set("orders", o.clone());
                        m.set("played", p);
                    }
                    b.cell.set(board);
                    b.send(&m, truth, seed);
                }
            }
        }
        self.b = Some(b);
        Ok(())
    }

    fn took(&mut self, orders: &Json) {
        if let Some(Sent::Req { took, .. }) = self.sent.last_mut() {
            *took = Some(orders.clone());
        }
    }
}

/// Their Pokémon on the field (roster indices, not fainted).
fn foes(slot: &DSlot, side: usize) -> BTreeSet<u8> {
    let sd = &slot.state.sides[side];
    (0..2).filter_map(|p| sd.slot_at(p)).filter(|&k| !sd.mons[k].fainted).filter_map(|k| slot.picks[side].map(|pk| pk[k])).collect()
}

/// Four distinct roster members: the two leads, then the two in the back, each pair ascending.
fn sorted_four(rng: &mut Rng) -> [u8; 4] {
    let mut r: [u8; 6] = [0, 1, 2, 3, 4, 5];
    for k in 0..4 {
        let j = k + rng.below(6 - k);
        r.swap(k, j);
    }
    [r[0].min(r[1]), r[0].max(r[1]), r[2].min(r[3]), r[2].max(r[3])]
}

/// The lines a controller sends: from the first lead `switch` on, without the result line (CG writes it).
fn sendable(ls: &[Line], started: &mut bool) -> Vec<String> {
    let mut out = Vec::new();
    for l in ls {
        if l.is_ignored() || matches!(l, Line::Win(_) | Line::Tie) {
            continue;
        }
        if !*started {
            if !matches!(l, Line::Switch { .. }) {
                continue;
            }
            *started = true;
        }
        out.push(l.to_string());
    }
    out
}

/// One game; the counts go to `c`.
fn game(args: &Args, i: usize, teams: &[Team], pool: &TeamPool, ruleset: &str, c: &mut Counts) {
    let mut rng = Rng::new(mix(mix(args.seed, 0x7265_6675), i as u64));
    let (ta, tb) = (rng.below(teams.len()), rng.below(teams.len()));
    let picks = [sorted_four(&mut rng), sorted_four(&mut rng)];
    let ours = i % 2;
    let with_position = (i / 2) % 2 == 0;
    let two = [teams[ta], teams[tb]];
    if two.iter().flatten().any(|s| is_illusion_user(s.species)) {
        add(c, ILLUSION, 1);
        return;
    }
    let cfg = DConfig { games: 1, seed: args.seed, max_steps: 300, stop_on_unimplemented: true };
    let mut counters = DCounters::default();
    let mut cx = DCtx { cfg: &cfg, pool, c: &mut counters };
    let Ok(mut slot) = DSlot::seat_with_recorder(&mut cx, 0, two, [ta, tb], picks, mix(args.seed, i as u64), ["random", "random"]) else {
        add(c, NO_DECISION, 1);
        return;
    };
    slot.keep_end = true;
    add(c, GAMES, 1);
    let (core, cell) = match new_core(ruleset, args.seed, MAX_REFUSALS) {
        Ok(x) => x,
        Err(_) => {
            add(c, PANICS, 1);
            return;
        }
    };
    let tag = format!("rf-{}", i);
    let own: &[MonSpec] = &two[ours];
    let mut g = Game { a: One { core, cell }, b: None, sent: Vec::new(), ruleset, seed: args.seed, c };
    let none = [false; N_PAIRS];
    let mut start = msg(&tag, "battle_start");
    start.set("seat", ours as i64);
    // the stats the game shows (`stats.hp` is the maximum of our HP lines), for the four brought; zeros else
    let shown = |m: &MonSpec| {
        let mut s = set_json(m);
        if let Some(x) = slot.state.sides[ours].mons.iter().find(|x| x.set_species == m.species) {
            let mut st = Json::obj();
            for (k, v) in ["hp", "atk", "def", "spa", "spd", "spe"].iter().zip(std::iter::once(x.base_maxhp).chain(x.stats)) {
                st.set(k, v as i64);
            }
            s.set("stats", st);
        }
        s
    };
    start.set("own_team", Json::Arr(own.iter().map(shown).collect()));
    start.set("opp_preview", Json::Arr(two[1 - ours].iter().map(|s| Json::from(s.species.id())).collect()));
    start.set("picks", Json::Arr(picks[ours].iter().map(|&x| Json::from(x as i64)).collect()));
    g.send(start, None, &none, 0);
    g.send(msg(&tag, "preview_request"), None, &none, 0);
    let mut w = Writer::new([&two[0][..], &two[1][..]], picks, HpMode::Mixed(ours as u8));
    let mut started = false;
    let mut pending: Vec<String> = Vec::new();
    let mut written = 0usize;
    if let Some(t) = slot.trace.0.as_ref() {
        pending = sendable(&w.start(&t.start.0, &t.start.1), &mut started);
    }
    let mut other = by_name("random").expect("the random player");
    let mut seq: i64 = 0;
    // the trap remembered at each position: their Pokémon on the field then, and the single
    let mut mem: [Option<(BTreeSet<u8>, u16)>; 2] = [None, None];
    let mut decision = 0u64;
    loop {
        if let Some(t) = slot.trace.0.as_ref() {
            for s in &t.steps[written..] {
                pending.extend(sendable(&w.step(&s.choices, &s.rows, &s.after), &mut started));
            }
            written = t.steps.len();
        }
        if slot.ended {
            break;
        }
        let seat = slot.pending.seat as usize;
        if seat != ours {
            let p = builtin_pair(other.as_mut(), 0, &slot, mix(args.seed, i as u64));
            if slot.act_pair(&mut cx, p).is_some() {
                continue;
            }
            continue;
        }
        decision += 1;
        add(g.c, DECISIONS, 1);
        if !pending.is_empty() {
            let mut m = msg(&tag, "lines");
            m.set("lines", Json::Arr(pending.drain(..).map(Json::from).collect()));
            g.send(m, None, &none, 0);
        }
        let (opts, truth) = (slot.opts[seat], slot.truth[seat]);
        let (om, tm) = (pair_mask(&opts), pair_mask(&truth));
        let turn_kind = slot.pending.kind == DKind::Turn;
        let status = g.a.core.status(None);
        let cut_why = status.get("status").and_then(|s| s.get("cut")).and_then(|c| c.get("why")).and_then(|w| w.as_str()).map(str::to_string);
        if let Some(why) = cut_why {
            // a cut battle: every request gets a reply with no orders and the controller acts alone
            add(g.c, &format!("decisions after a cut ({}), the controller acting alone", why), 1);
            seq += 1;
            let mut req = msg(&tag, "decision_request");
            req.set("seq", seq);
            req.set("kind", if turn_kind { "turn" } else { "replace" });
            req.set("when", if turn_kind { "turn_start" } else if slot.state.turn_unfinished() { "mid_turn" } else { "end_of_turn" });
            let (rep, asks) = g.send(req, None, &tm, 0);
            if !asks.is_empty() || !rep.as_ref().map_or(false, |r| matches!(check_reply(r), Ok(ReplyKind::Cut))) {
                add(g.c, CUT_REPLY_BAD, 1);
            }
            let Some(p) = (0..N_PAIRS as u16).find(|&x| tm[x as usize]) else { break };
            if slot.act_pair(&mut cx, p).is_some() {
                continue;
            }
            continue;
        }
        let unit = om != tm;
        if unit {
            add(g.c, UNITS, 1);
            add(g.c, UNITS_TRAP, truth.pos.iter().any(|p| p.hidden_switches.iter().any(|x| *x)) as usize);
            add(g.c, UNITS_IMPRISON, truth.pos.iter().any(|p| p.hidden_moves.iter().any(|x| *x)) as usize);
        }
        let when = if turn_kind {
            "turn_start"
        } else if slot.state.turn_unfinished() {
            "mid_turn"
        } else {
            "end_of_turn"
        };
        let moves = slot_moves(&slot.state, seat);
        let here = format!("game {} decision {} turn {} {}", i, decision, slot.state.turn, when);
        let sd = &slot.state.sides[seat];
        let at: [Option<u8>; 2] = std::array::from_fn(|p| sd.slot_at(p).map(|k| picks[seat][k]));
        let brk = args.brk.as_deref();
        let board = Reference { opts: if brk == Some("a") { truth } else { opts }, state_turn: slot.state.turn as u32, moves: moves.clone() };
        let offer = offer_json(&opts, own, picks[seat], at, &moves, false);
        let map = Map { team: own, moves: &moves, order: picks[seat], at, own_mirror: false, their_mirror: false };
        // the memory ends when their Pokémon on the field change
        let now = foes(&slot, 1 - seat);
        for m in mem.iter_mut() {
            if brk != Some("c") && m.as_ref().map_or(false, |(f, _)| *f != now) {
                *m = None;
                add(g.c, MEM_ENDED, 1);
            }
        }
        let mut expected = om;
        if turn_kind {
            for (p, m) in mem.iter().enumerate() {
                let Some((_, s)) = m else { continue };
                add(g.c, MEM_HELD, 1);
                for x in 0..N_PAIRS as u16 {
                    let (l, r) = unpair(x);
                    if (p == 0 && l == *s) || (p == 1 && r == *s) {
                        expected[x as usize] = false;
                    }
                }
            }
        }
        let pseed = mix(mix(args.seed, i as u64), decision);
        // a seeded tenth of the units is played again on a rebuilt session after its first refusal
        let restart_here = unit && mix(pseed, 0x7265_6275) % 10 == 0;
        let (mut refused, mut offered): (BTreeSet<u16>, BTreeSet<u16>) = Default::default();
        let mut removed: [BTreeSet<u16>; 2] = Default::default();
        seq += 1;
        let mut req = msg(&tag, "decision_request");
        req.set("seq", seq);
        req.set("kind", if turn_kind { "turn" } else { "replace" });
        req.set("when", when);
        req.set("offer", offer.clone());
        let mut nref = 0usize;
        let mut first = true;
        let mut final_pair = None;
        let mut last_reply: Option<Json> = None;
        let mut first_refused: Option<Json> = None;
        loop {
            let (mut rep, asks) = g.send(req.clone(), Some(&board), &tm, pseed);
            if let (Some("b"), Some(first)) = (brk, &first_refused) {
                rep = Some(first.clone());
            }
            let now_mask = |x: usize| {
                let (l, r) = unpair(x as u16);
                expected[x] && !refused.contains(&(x as u16)) && !removed[0].contains(&l) && !removed[1].contains(&r)
            };
            for m in &asks {
                add(g.c, ASKS, 1);
                if (0..N_PAIRS).any(|x| (m[x] == 1) != now_mask(x)) {
                    add(g.c, MASK_BAD, 1);
                    ex(g.c, MASK_BAD, &here);
                }
                if (0..N_PAIRS).any(|x| m[x] == 1 && !om[x]) {
                    add(g.c, LEAK, 1);
                }
            }
            if first && asks.is_empty() && (0..N_PAIRS).filter(|&x| now_mask(x)).count() != 1 {
                // answered without the player: only a mask of one pair may be
                add(g.c, MASK_BAD, 1);
                ex(g.c, MASK_BAD, &here);
            }
            first = false;
            let Some(r) = rep else {
                add(g.c, NO_ORDERS, 1);
                break;
            };
            if !matches!(check_reply(&r), Ok(ReplyKind::Orders)) {
                add(g.c, BAD_REPLY, 1);
            }
            let Some(orders) = r.get("orders").and_then(|o| o.as_arr()).cloned() else {
                add(g.c, NO_ORDERS, 1);
                break;
            };
            let notes = r.get("notes").cloned().unwrap_or(Json::Null);
            let mut scratch = BTreeMap::new();
            let Some(p) = map.pair(&orders, &om, &mut scratch) else {
                add(g.c, PAIR_DIFF, 1);
                ex(g.c, PAIR_DIFF, &here);
                break;
            };
            if notes.get("pair").and_then(|x| x.as_i64()) != Some(p as i64) {
                add(g.c, PAIR_DIFF, 1);
                ex(g.c, PAIR_DIFF, &here);
            }
            if !offered.insert(p) {
                add(g.c, TWICE, 1);
            }
            if notes.get("last_resort").and_then(|x| x.as_bool()) == Some(true) {
                add(g.c, LAST_RESORT, 1);
            }
            last_reply = Some(r.clone());
            if tm[p as usize] {
                g.took(&Json::Arr(orders));
                final_pair = Some(p);
                break;
            }
            nref += 1;
            if nref > MAX_REFUSALS {
                add(g.c, UNRESOLVED, 1);
                break;
            }
            add(g.c, REFUSALS, 1);
            refused.insert(p);
            first_refused.get_or_insert_with(|| r.clone());
            let pos = refused_position(p, &tm).filter(|_| with_position);
            let mut rf = Json::obj();
            rf.set("orders", Json::Arr(orders));
            if let Some(q) = pos {
                add(g.c, WITH_POSITION, 1);
                rf.set("position", q as i64);
                let (l, r) = unpair(p);
                let single = if q == 0 { l } else { r };
                if single != PASS {
                    removed[q as usize].insert(single);
                    if turn_kind && (SWITCH0..PASS).contains(&single) {
                        mem[q as usize] = Some((now.clone(), single));
                        add(g.c, MEM_SET, 1);
                    }
                }
            }
            seq += 1;
            req = msg(&tag, "decision_request");
            req.set("seq", seq);
            req.set("kind", if turn_kind { "turn" } else { "replace" });
            req.set("when", when);
            req.set("offer", offer.clone());
            req.set("refused", rf);
            if nref == 1 && restart_here {
                add(g.c, RESTARTS, 1);
                if g.rebuild(&tm, pseed).is_err() {
                    add(g.c, PANICS, 1);
                }
            }
        }
        add(g.c, &format!("refusals in a decision with a hidden choice: {}", nref.min(99)), unit as usize);
        let p = match final_pair {
            Some(p) => p,
            None => {
                add(g.c, FINAL_BAD, 1);
                match (0..N_PAIRS as u16).find(|&x| tm[x as usize]) {
                    Some(x) => x,
                    None => break,
                }
            }
        };
        // a retry: the reply before, under the new seq, not a refusal
        if rng.below(10) == 0 {
            if let Some(prev) = &last_reply {
                add(g.c, RETRIES, 1);
                seq += 1;
                let mut m = msg(&tag, "decision_request");
                m.set("seq", seq);
                m.set("kind", if turn_kind { "turn" } else { "replace" });
                m.set("when", when);
                m.set("offer", offer.clone());
                m.set("retry", true);
                let (rep, _) = g.send(m, Some(&board), &tm, pseed);
                let same = rep.as_ref().map_or(false, |r| {
                    r.get("seq").and_then(|s| s.as_i64()) == Some(seq)
                        && r.get("orders").map(Json::to_string) == prev.get("orders").map(Json::to_string)
                        && r.get("notes").and_then(|n| n.get("refusals")).map(Json::to_string) == prev.get("notes").and_then(|n| n.get("refusals")).map(Json::to_string)
                });
                if !same {
                    add(g.c, RETRY_BAD, 1);
                }
                if let Some(o) = rep.as_ref().and_then(|r| r.get("orders")).cloned() {
                    g.took(&o);
                }
            }
        }
        if slot.act_pair(&mut cx, p).is_some() {
            continue;
        }
    }
    if !pending.is_empty() {
        let mut m = msg(&tag, "lines");
        m.set("lines", Json::Arr(pending.drain(..).map(Json::from).collect()));
        g.send(m, None, &none, 0);
    }
    let result = match slot.state.winner {
        cg_engine::sim::state::Winner::Side(x) if slot.state.ended => {
            if x as usize == ours {
                "win"
            } else {
                "loss"
            }
        }
        cg_engine::sim::state::Winner::Tie if slot.state.ended => "tie",
        _ => "unknown",
    };
    let mut end = msg(&tag, "battle_end");
    end.set("result", result);
    g.send(end, None, &none, 0);
    // a game the reader refuses (Ally Switch used) is cut by the contract: counted apart, with its one anomaly
    let mut refused_game = false;
    for one in std::iter::once(&g.a).chain(g.b.as_ref()) {
        let s = one.core.status(None);
        let s = s.get("status").cloned().unwrap_or(Json::Null);
        if s.get("ended").and_then(|x| x.as_bool()) != Some(true) || !s.get("open_request").map_or(false, Json::is_null) {
            add(g.c, END_BAD, 1);
        }
        let why = s.get("cut").and_then(|c| c.get("why")).and_then(|w| w.as_str()).map(str::to_string);
        match why {
            None => {}
            Some(w) if w.starts_with("refused:") => refused_game = true,
            Some(_) => {
                add(g.c, CUTS, 1);
                ex(g.c, CUTS, &format!("game {}", i));
            }
        }
    }
    if refused_game {
        add(g.c, REFUSED_GAMES, 1);
    }
    for (src, _, what) in g.a.core.anomalies() {
        let word = what.split(' ').next().unwrap_or("").to_string();
        if refused_game && src == "reader" && word == "refused" {
            continue;
        }
        add(g.c, ANOMALIES, 1);
        add(g.c, &format!("anomaly {}: {}", src, word), 1);
        ex(g.c, ANOMALIES, &format!("game {} {} {}", i, src, word));
    }
}

/// The teams of the files as the ruleset accepts them; the counts kept and left out by file.
fn load(args: &Args, rs: &Arc<Ruleset>) -> Result<(TeamPool, Vec<(String, usize, usize)>), String> {
    let mut pool: Option<TeamPool> = None;
    let mut by = Vec::new();
    for f in &args.teams {
        let name = Path::new(f).file_name().map_or(String::new(), |n| n.to_string_lossy().to_string());
        let text = std::fs::read_to_string(f).map_err(|_| format!("cannot read the team file {}", name))?;
        let p = TeamPool::read_under(&text, Some(rs.clone())).map_err(|e| format!("{}: {}", name, e))?;
        by.push((name, p.teams.len(), p.file_count - p.teams.len()));
        match pool.as_mut() {
            None => pool = Some(p),
            Some(all) => all.teams.extend(p.teams.iter().copied()),
        }
    }
    Ok((pool.ok_or("no team file")?, by))
}

fn quantile(hist: &BTreeMap<usize, usize>, q: f64) -> usize {
    let n: usize = hist.values().sum();
    let mut seen = 0;
    for (k, v) in hist {
        seen += v;
        if seen as f64 >= q * n as f64 {
            return *k;
        }
    }
    0
}

/// The section; returns the exit code.
pub fn run(args: &Args, t0: Instant, seconds: f64) -> i32 {
    if args.teams.is_empty() {
        eprintln!("doubles_session_check: --section refuse needs --teams");
        return 2;
    }
    let rs_name = args.ruleset.clone().unwrap_or_else(|| DEFAULT_DOUBLES.to_string());
    let rs = match Ruleset::load(&rs_name).and_then(|r| r.require(GameType::Doubles).map(|_| r)) {
        Ok(r) => Arc::new(r),
        Err(e) => {
            eprintln!("doubles_session_check: the ruleset: {}", e);
            return 2;
        }
    };
    let (pool, by) = match load(args, &rs) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("doubles_session_check: {}", e);
            return 2;
        }
    };
    if pool.teams.len() < 2 {
        eprintln!("doubles_session_check: fewer than two teams the ruleset accepts");
        return 2;
    }
    let (from, end) = (args.first, args.first + args.games);
    let next = AtomicUsize::new(from);
    let stopped = AtomicBool::new(false);
    let total: Mutex<Counts> = Mutex::new(Counts::new());
    let done: Mutex<Vec<usize>> = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..args.threads.max(1) {
            s.spawn(|| {
                let (mut mine, mut fin) = (Counts::new(), Vec::new());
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
                    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| game(args, k, &pool.teams, &pool, &rs_name, &mut one))).is_err() {
                        one = Counts::new();
                        add(&mut one, PANICS, 1);
                    }
                    for (key, v) in one {
                        *mine.entry(key).or_default() += v;
                    }
                    fin.push(k);
                }
                let mut t = total.lock().unwrap();
                for (key, v) in mine {
                    *t.entry(key).or_default() += v;
                }
                done.lock().unwrap().extend(fin);
            });
        }
    });
    let mut d = done.into_inner().unwrap();
    d.sort_unstable();
    let in_row = d.iter().enumerate().take_while(|(i, k)| **k == from + i).count();
    let mut c = total.into_inner().unwrap();
    crate::session_unreadable::run(UNREADABLE_RUNS, &mut c);
    let get = |k: &str| c.get(k).copied().unwrap_or(0);
    let which = if args.ruleset.is_some() { "the one given" } else { "the default doubles one" };
    println!("doubles_session_check section refuse, ruleset {}, games {}..{}, seed {}, threads {}, max_refusals {}", which, from, end, args.seed, args.threads, MAX_REFUSALS);
    if let Some(b) = &args.brk {
        println!("  deliberate break {}: must fail", b);
    }
    for (name, kept, left) in &by {
        println!("  teams from {}: {} kept, {} the ruleset does not accept (not drawn)", name, kept, left);
    }
    println!("counted:");
    for (k, v) in &c {
        if k.starts_with("decisions after a cut") {
            println!("  {}: {}", k, v);
        }
    }
    for k in [GAMES, ILLUSION, REFUSED_GAMES, NO_DECISION, DECISIONS, UNITS, UNITS_TRAP, UNITS_IMPRISON, REFUSALS, WITH_POSITION, LAST_RESORT, MEM_SET, MEM_HELD, MEM_ENDED, ASKS, RESTARTS, RETRIES, crate::session_unreadable::RUNS, crate::session_unreadable::SENT] {
        println!("  {}: {}", k, get(k));
    }
    let mut hist: BTreeMap<usize, usize> = BTreeMap::new();
    for (k, v) in &c {
        if let Some(n) = k.strip_prefix("refusals in a decision with a hidden choice: ") {
            hist.insert(n.parse().unwrap_or(0), *v);
        }
    }
    let n: usize = hist.values().sum();
    let mean = if n > 0 { hist.iter().map(|(k, v)| k * v).sum::<usize>() as f64 / n as f64 } else { 0.0 };
    println!("  refusals per decision with a hidden choice: mean {:.2}, p90 {}, max {}", mean, quantile(&hist, 0.9), hist.keys().next_back().copied().unwrap_or(0));
    for (k, v) in &c {
        if k.starts_with("anomaly ") {
            println!("  {}: {}", k, v);
        }
    }
    println!("must be 0:");
    let mut fails: Vec<String> = Vec::new();
    for k in MUST_BE_0.iter().chain(&crate::session_unreadable::MUST_BE_0).copied() {
        println!("  {}: {}", k, get(k));
        if get(k) > 0 {
            fails.push(k.to_string());
            let pre = format!("example {}: ", k);
            for (e, _) in c.iter().filter(|(e, _)| e.starts_with(&pre)).take(5) {
                println!("    at {}", &e[pre.len()..]);
            }
        }
    }
    if args.games >= MIN_GAMES {
        for (k, min) in [(GAMES, MIN_GAMES), (UNITS, MIN_UNITS), (UNITS_TRAP, MIN_TRAP), (UNITS_IMPRISON, MIN_IMPRISON)] {
            println!("  {} {} against a minimum of {}", k, get(k), min);
            if get(k) < min {
                fails.push(format!("{} below {}", k, min));
            }
        }
    }
    println!("time {:.2} s", t0.elapsed().as_secs_f64());
    if stopped.load(Ordering::Relaxed) || in_row < end - from {
        println!("STOPPED after {} games, next game index {}: not a pass", in_row, from + in_row);
        return 2;
    }
    if fails.is_empty() {
        println!("PASS");
        0
    } else {
        println!("FAIL: {}", fails.join(", "));
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_seeker_ranks_refused_pairs_first() {
        let mut mask = [0u8; N_PAIRS];
        let mut truth = [false; N_PAIRS];
        for p in [3u16, 50, 700, 1200] {
            mask[p as usize] = 1;
        }
        truth[50] = true;
        truth[1200] = true;
        let a = seek(&mask, &truth, 9);
        assert!(!truth[a.pair as usize]);
        assert_eq!(a.ranking.len(), 4);
        assert!(a.ranking[..2].iter().all(|&p| !truth[p as usize]));
        // the same mask less a pair: the same order of what is left
        mask[a.pair as usize] = 0;
        let b = seek(&mask, &truth, 9);
        assert_eq!(b.ranking, a.ranking[1..].to_vec());
    }

    #[test]
    fn the_position_is_the_one_no_true_pair_holds() {
        let mut truth = [false; N_PAIRS];
        truth[pair(2, 7) as usize] = true;
        truth[pair(3, 7) as usize] = true;
        // left 41 is never legal: the left position
        assert_eq!(refused_position(pair(41, 7), &truth), Some(0));
        // right 42 is never legal: the right position
        assert_eq!(refused_position(pair(2, 42), &truth), Some(1));
        // both singles legal, the pair not
        truth[pair(2, 8) as usize] = true;
        assert_eq!(refused_position(pair(3, 8), &truth), None);
    }
}
