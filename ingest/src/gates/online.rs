//! The online reading checked on the tapes: every followed tape is fed line by line to `Follower::online` as
//! each seat, with a request at every point the offline reader gives, and the record of every decision is
//! compared with the offline reader's (read whole, with each side's picks and mirror from the true picks).
//!
//! The online record must equal the offline record as it stood at its decision, before the offline look-ahead,
//! field by field (their side's party order apart, below). What the look-ahead adds is sorted into classes by
//! the field it fills (how a sleep ended, a drawn length, a hidden target location a later line settled, a lock
//! that ended with no line, a flinch a later line shows, a Pressure point a later use gives back), each counted
//! where the decision's record reads it, with its value and range checked; both records are built with the true
//! sheets and every differing path must be covered by its class's fill. Entries the decision does not read are
//! look-ahead storage: a build without them must be equal. At turn requests the reader is told our locks as the
//! request shows them (`Follower::offer_locks`).

use super::follower::Example;
use super::TapeIn;
use crate::build::build;
use crate::follow::online::{request_points, OnlineSide, OpenError, UNSEEN};
use crate::follow::{track, DBattle, Decision, Follower, Kind, Step, Stop, Why, BROUGHT};
use crate::line::{parse, Line};
use crate::picks;
use cg_engine::sim::data::{conds, Status, NO_OVERRIDES};
use cg_engine::sim::state::{Action, Queue, Winner};
use rig::json::Json;
use std::collections::BTreeMap;

/// Look-ahead class: how a sleep ended (the turns it lasted).
pub const SLEEP_TURNS: &str = "sleep_turns";
/// Look-ahead class: a drawn length of a timed volatile.
pub const DRAWN_TURNS: &str = "drawn_turns";
/// Look-ahead class: a hidden target location that a later line settled.
pub const TLOC: &str = "tloc";
/// Look-ahead class: a lock that ended with no line.
pub const LOCK: &str = "lock";
/// The four look-ahead classes of the online reading.
pub const CLASSES: [&str; 4] = [SLEEP_TURNS, DRAWN_TURNS, TLOC, LOCK];
/// Their party order while a member of theirs is unseen at the decision.
pub const ORDER_UNSEEN: &str = "their_order_unseen";
/// A flinch a later line of the same turn shows.
pub const FLINCH_LATER: &str = "flinch_later";
/// Pressure points on a hidden target that later uses of the move give back.
pub const PP_LATER: &str = "pressure_later";
/// The other classes of the online reading.
pub const MORE_CLASSES: [&str; 3] = [ORDER_UNSEEN, FLINCH_LATER, PP_LATER];
/// The move actions still queued at a replace in the middle of a turn: online the same Pokémon are queued with
/// the choices the lines so far show; offline the rest of the turn shows them. Exempt only inside the value
/// bound (`mid_queue_bound`), counted by field.
pub const MID_QUEUE_LATER: &str = "mid_queue_later";
/// Queue paths at a replace in the middle of a turn outside the value bound (other Pokémon queued, or a shown
/// choice's entry or order that differs).
pub const MID_QUEUE_OTHER: &str = "queue paths at a replace in the middle of a turn whose online queue holds other Pokémon or another shown entry";
/// Look-ahead storage: entries the decision does not read (a flinch of another turn, a later use's charge with no
/// doubt at the decision, a wake of a later sleep, a location settled for a later move, the drawn length or
/// lock end of a volatile the record does not hold), masked in the record comparison; a built State path from
/// them must be 0.
pub const FLINCH_OTHER: &str = "flinch entries of another turn";
/// Look-ahead storage: Pressure charges of later uses.
pub const PP_OTHER: &str = "Pressure charges of later uses with no doubt at the decision";
/// Look-ahead storage: wakes of another sleep.
pub const WAKE_OTHER: &str = "wakes of another sleep";
/// Look-ahead storage: settled locations of another move.
pub const TLOC_OTHER: &str = "settled locations of another move";
/// Look-ahead storage: drawn lengths and lock ends of volatiles the record does not hold.
pub const DRAWN_OTHER: &str = "drawn lengths and lock ends of volatiles the record does not hold";
/// Every look-ahead storage name.
pub const STORAGE: [&str; 5] = [FLINCH_OTHER, PP_OTHER, WAKE_OTHER, TLOC_OTHER, DRAWN_OTHER];

/// Counts by name (merged by adding).
#[derive(Clone, Debug, Default)]
pub struct OnlineCounts {
    /// Count by name.
    pub n: BTreeMap<String, usize>,
}

impl OnlineCounts {
    /// Adds another tally's counts.
    pub fn merge(&mut self, o: OnlineCounts) {
        for (k, v) in o.n {
            *self.n.entry(k).or_default() += v;
        }
    }
    /// The count of `k` (0 when never counted).
    pub fn get(&self, k: &str) -> usize {
        self.n.get(k).copied().unwrap_or(0)
    }
    fn add(&mut self, k: impl Into<String>, v: usize) {
        *self.n.entry(k.into()).or_default() += v;
    }
}

/// The fewest tapes a whole run on the tapes reads.
pub const MIN_TAPES: usize = 1_900;
/// The fewest seat decisions a whole run on the tapes reads.
pub const MIN_DECISIONS: usize = 50_000;

// Counter names: each constant's value is the label its count is printed under.
pub const UNITS: &str = "units read";
pub const TAPES: &str = "tapes read";
pub const LINES: &str = "lines fed";
pub const DECISIONS: &str = "decisions compared";
pub const REQ_TURN: &str = "requests turn";
pub const REQ_END: &str = "requests end-of-turn replace";
pub const REQ_MID: &str = "requests mid-turn replace";
pub const REQ_BEFORE_BLANK: &str = "replace requests before their blank line";
pub const REQ_AFTER_BLANK: &str = "replace requests after their blank line";
pub const ROW_THEIRS_THEN_TURN: &str = "a replace of theirs alone followed at once by our turn request";
pub const ROW_BOTH: &str = "both seats replacing at once, ours requested";
pub const ROW_REVIVAL: &str = "a Revival Blessing replace requested";
pub const ROW_MID: &str = "a mid-turn replace requested";
/// The replace-request situations counted, in printing order.
pub const ROWS: [&str; 6] = [REQ_BEFORE_BLANK, REQ_AFTER_BLANK, ROW_THEIRS_THEN_TURN, ROW_BOTH, ROW_REVIVAL, ROW_MID];
/// Engine games whose teams hold Revival Blessing (with none, its replace cannot occur on a team file).
pub const REVIVAL_TEAMS: &str = "games whose teams hold Revival Blessing";
pub const UNPLACED: &str = "unplaced lines";
pub const REFUSED: &str = "refused online";
pub const OFFLINE_STOPPED: &str = "offline read stopped";
pub const NO_PICKS: &str = "true picks not read";
pub const MISMATCH: &str = "requests the online reader does not agree with";
pub const KIND_DIFFERS: &str = "requests opened as another kind or at another line";
pub const COUNT_DIFFERS: &str = "reads with another number of decisions";
pub const DECISION_DIFFERS: &str = "decisions differing (kind, turn, asked, played, labels, line)";
pub const RECORD_OUTSIDE: &str = "records differing outside the classes";
pub const MIRROR_DIFFERS: &str = "their mirror differing from the offline flag";
pub const RESULT_DIFFERS: &str = "reads whose end and winner differ from the offline read";
pub const NOT_APPLICABLE: &str = "class differences where the class is not applicable";
pub const CLASS_VALUES: &str = "class values of the online build worked out again from the record";
pub const CLASS_VALUE_WRONG: &str = "class values of the online build that are not the fill rule on the record's own bounds";
pub const OUT_OF_RANGE: &str = "offline class values outside the range the fill can be wrong in";
pub const OVER_DRAWN: &str = "offline drawn lengths above the longest the condition draws";
pub const BUILD_ERRORS: &str = "build errors";
pub const STATE_OUTSIDE: &str = "built State paths differing outside the classes";
pub const RESULT_GIVEN: &str = "reads whose result line was given to the end of the reading, not fed";
pub const OWN_SCALE: &str = "lines showing our HP on another scale than first shown";
pub const THEIR_NOT_PERCENT: &str = "lines showing their HP out of a maximum other than 100";
pub const NOT_READ: &str = "records whose look-ahead differences are not read at the decision";
pub const LOOKAHEAD: &str = "records with a look-ahead difference";
// Counter names of the checks of each class of the online reading.
pub const ORDER_ALL_SEEN: &str = "their_order_unseen used where all four of theirs are seen";
pub const ORDER_RELATIVE: &str = "their_order_unseen with the members seen in another relative order";
pub const ORDER_FIELD: &str = "their_order_unseen with the positions on the field differing";
pub const FLINCH_VALUES: &str = "flinch_later online values checked";
pub const FLINCH_VALUE_WRONG: &str = "flinch_later online values that are not 'not flinched'";
pub const FLINCH_RANGE: &str = "flinch_later offline values checked";
pub const FLINCH_UNEXPLAINED: &str = "flinch_later offline values not explained by a later flinch line of the same turn for that Pokémon";
pub const FLINCH_PATH_OUT: &str = "flinch_later built State paths outside the exemptions for a flinch at a replace in the middle of a turn (on a Pokémon that leaves; flinch_later_midturn)";
pub const PP_VALUES: &str = "pressure_later online values checked";
pub const PP_VALUE_WRONG: &str = "pressure_later online values that are not the fill without later lines (every doubtful point charged)";
pub const PP_RANGE: &str = "pressure_later offline values checked";
pub const PP_OUT_RANGE: &str = "pressure_later offline PP used above the online value or below it less the slot's doubtful points";
pub const PP_PATH_OUT: &str = "pressure_later built State paths outside the Pressure fill's bound";
// Counter names of our locks as the request shows them.
pub const OFFERS: &str = "turn requests with our locks offered";
pub const OFFER_ENDED: &str = "locks the record believed that an offer ended";
pub const OFFER_NOT_BELIEVED: &str = "offers of a lock the record did not believe (lock_not_believed)";
pub const OFFER_UNCONFIRMED: &str = "locks an offer ended that the offline look-ahead does not end there";
pub const LOCK_OURS: &str = "lock ours offered";
pub const LOCK_AGREE: &str = "lock entries of ours where the request and both records agree whether it is on, counted as a drawn length";
pub const OFFER_OTHER: &str = "free offers where the record believed a recharge, a charging move or Uproar";
pub const OFFER_KEPT: &str = "locks the record's fill ended at their smallest length that an offer kept on";
/// A lock of ours the request shows on that the offline record ended under one of its own named fills: counted
/// under that fill's name.
pub const KEPT_FILL: &str = "lock kept on by the request, ended offline by the fill";
/// A flinch to come at a mid-turn replace on a Pokémon that stays on the field, the later flinch line of the same
/// turn shown: the flinch volatile only.
pub const FLINCH_MIDTURN: &str = "flinch_later_midturn";

/// The longest length the engine draws for a drawn condition (confusion two to five turns, a rampage two or
/// three uses, partial trapping five or six turns as counted).
fn drawn_most(c: cg_engine::sim::data::Cond) -> Option<i8> {
    match c {
        c if c == conds::CONFUSION => Some(5),
        c if c == conds::LOCKEDMOVE => Some(3),
        c if c == conds::PARTIALLYTRAPPED => Some(6),
        _ => None,
    }
}

/// What a request shows of each side's two positions' locks (positions as the game shows them; `None`: no moves
/// shown there), at one decision.
pub type Offers = [[Option<bool>; 2]; 2];

/// The locks a Showdown request shows: a position whose moves are one entry with no PP and no disabled flag (a
/// locked move, a recharge, a charging move's second turn; not Struggle) is locked.
pub fn request_offers(req: &Json) -> Offers {
    let mut o = [[None; 2]; 2];
    for (side, sid) in ["p1", "p2"].iter().enumerate() {
        let Some(active) = req.get(sid).and_then(|r| r.get("active")).and_then(Json::as_arr) else { continue };
        for (pos, a) in active.iter().enumerate().take(2) {
            let Some(ms) = a.get("moves").and_then(Json::as_arr).filter(|m| !m.is_empty()) else { continue };
            let e = &ms[0];
            let locked = ms.len() == 1 && e.get("pp").is_none() && e.get("disabled").is_none() && e.get("id").and_then(Json::as_str) != Some("struggle");
            o[side][pos] = Some(locked);
        }
    }
    o
}

/// The class (or storage name) of a State path's exemption key, as the state section names it.
fn class_of(key: &str) -> Option<&'static str> {
    use crate::build::*;
    let tl = [TLOC_NOT_SHOWN, TLOC_DRAWN, TLOC_KEPT, COMMANDING_DRAW, TWO_TURN_HIDDEN, RANDOM_LOCK, RECHARGE_LOCK];
    let gone_flags = [super::state::gone_flag_name("mon.trapped"), super::state::gone_flag_name("mon.moves.disabled")];
    if key == fill_text(SLEEP_LEAST) {
        Some(SLEEP_TURNS)
    } else if key == fill_text(DRAWN_LEAST) {
        Some(DRAWN_TURNS)
    } else if tl.iter().any(|r| key == fill_text(r)) {
        Some(TLOC)
    } else if key == fill_text(LOCK_GONE) || key == fill_text(LOCK_STOPPED) || gone_flags.iter().any(|g| g == key) {
        Some(LOCK)
    } else if key == fill_text(PRESSURE_UNSEEN) {
        Some(PP_LATER)
    } else if key == super::state::EXEMPT_FLINCH_LEAVING {
        Some(FLINCH_LATER)
    } else if key == super::state::EXEMPT_MID_QUEUE {
        Some(MID_QUEUE_LATER)
    } else {
        None
    }
}

/// A record's own queue at a replace in the middle of a turn.
fn own_queue(r: &DBattle) -> Option<&Vec<track::MidAct>> {
    r.t.mid_id.and_then(|id| r.t.mid_queues.iter().find(|q| q.0 == id)).map(|q| &q.1)
}

/// The online record's queue at a replace in the middle of a turn is the offline one less what later lines
/// show: the same Pokémon queued, each online choice the offline one or not yet known.
pub(super) fn mid_queue_later(on: &DBattle, off: &DBattle) -> bool {
    let (Some(a), Some(b)) = (own_queue(on), own_queue(off)) else { return false };
    let (mut ma, mut mb): (Vec<(u8, u8)>, Vec<(u8, u8)>) = (a.iter().map(|x| x.m).collect(), b.iter().map(|x| x.m).collect());
    ma.sort();
    mb.sort();
    let unknown = |c: &crate::follow::Choice| matches!(c, crate::follow::Choice::AnyMove { .. } | crate::follow::Choice::Any);
    ma == mb && a.iter().all(|x| b.iter().find(|y| y.m == x.m).map_or(false, |y| x.choice == y.choice || unknown(&x.choice)))
}

/// The fields of two queue entries that differ, by their State path names.
fn action_fields(a: &Action, b: &Action) -> Vec<&'static str> {
    let f = [
        ("queue.kind", a.kind != b.kind),
        ("queue.order", a.order != b.order),
        ("queue.priority", a.priority != b.priority),
        ("queue.speed", a.speed != b.speed),
        ("queue.sub_order", a.sub_order != b.sub_order),
        ("queue.side", a.side != b.side),
        ("queue.slot", a.slot != b.slot),
        ("queue.target", a.target != b.target),
        ("queue.move_index", a.move_index != b.move_index),
        ("queue.mv", a.mv != b.mv),
        ("queue.mega", a.mega != b.mega),
        ("queue.source_effect", a.source_effect != b.source_effect),
        ("queue.frac", a.frac != b.frac),
        ("queue.prankster", a.prankster != b.prankster),
        ("queue.tloc", a.tloc != b.tloc),
        ("queue.orig_target", a.orig_target != b.orig_target),
        ("queue.curse_self", a.curse_self != b.curse_self),
    ];
    f.iter().filter(|x| x.1).map(|x| x.0).collect()
}

/// The value bound on the queue at a replace in the middle of a turn: `mid_queue_later` holds, the built queues
/// hold the same entries, each entry of a shown choice (and each entry with no Pokémon) equals the offline one,
/// and the shown entries keep their order. Gives the fields that differ in entries of a choice not yet shown, one
/// per field and entry; `None`: outside the bound, the queue paths fail.
pub(super) fn mid_queue_bound(on: &DBattle, off: &DBattle, qa: &Queue, qb: &Queue, picks: &[[u8; BROUGHT]; 2]) -> Option<Vec<&'static str>> {
    if !mid_queue_later(on, off) {
        return None;
    }
    let acts = own_queue(on)?;
    let unknown = |c: &crate::follow::Choice| matches!(c, crate::follow::Choice::AnyMove { .. } | crate::follow::Choice::Any);
    let hidden = |x: &Action| {
        x.has_pokemon() && acts.iter().any(|m| m.m.0 == x.side && picks[x.side as usize].iter().position(|&r| r == m.m.1) == Some(x.slot as usize) && unknown(&m.choice))
    };
    // an entry's key: a hidden choice's entries by Pokémon only, the others with their kind; then which of them
    let key = |q: &[Action], i: usize| {
        let same = |x: &Action, y: &Action| x.side == y.side && x.slot == y.slot && (hidden(x) || x.kind == y.kind);
        let k = q[..i].iter().filter(|x| same(x, &q[i])).count();
        (hidden(&q[i]), (!hidden(&q[i])).then_some(q[i].kind), q[i].side, q[i].slot, k)
    };
    let (la, lb) = (qa.as_slice(), qb.as_slice());
    if la.len() != lb.len() {
        return None;
    }
    let ka: Vec<_> = (0..la.len()).map(|i| key(la, i)).collect();
    let kb: Vec<_> = (0..lb.len()).map(|i| key(lb, i)).collect();
    let mut fields = Vec::new();
    let mut shown = Vec::new();
    for (i, x) in la.iter().enumerate() {
        let y = &lb[kb.iter().position(|k| *k == ka[i])?];
        if ka[i].0 {
            fields.extend(action_fields(x, y));
        } else if x != y {
            return None;
        } else {
            shown.push(ka[i]);
        }
    }
    let shown_off: Vec<_> = kb.iter().filter(|k| shown.contains(k)).copied().collect();
    (shown == shown_off).then_some(fields)
}

/// The class a State path's exemption key counts in at a decision: a flinch or Pressure path only where the
/// decision's record reads that class.
fn class_read(key: &str, read: &BTreeMap<&'static str, usize>) -> Option<&'static str> {
    class_of(key).filter(|cl| ![FLINCH_LATER, PP_LATER].contains(cl) || read.contains_key(cl))
}

/// The first field two records differ in (a path in words, no values).
fn first_field(a: &DBattle, b: &DBattle) -> String {
    for s in 0..2 {
        let (x, y) = (&a.sides[s], &b.sides[s]);
        for (r, (m, n)) in x.mons.iter().zip(&y.mons).enumerate() {
            if m != n {
                let part = if m.t != n.t {
                    "t"
                } else if m.shown != n.shown {
                    "shown"
                } else {
                    "fields"
                };
                return format!("sides[{}].mons[{}].{}", s, r, part);
            }
        }
        if x.at != y.at {
            return format!("sides[{}].at", s);
        }
        if x != y {
            return format!("sides[{}] other", s);
        }
    }
    if a.t != b.t {
        return "t".into();
    }
    if a.starts.len() != b.starts.len() {
        return "starts (number)".into();
    }
    for (i, (x, y)) in a.starts.iter().zip(&b.starts).enumerate() {
        if x.0 != y.0 || *x.1 != *y.1 {
            return format!("starts[{}] {}", i, first_field(&x.1, &y.1));
        }
    }
    "battle fields".into()
}

/// How their party order of an online record differed from the offline one, here or in a record it holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct OrderDiff {
    differed: bool,
    /// All four of theirs were seen.
    all_seen: bool,
    /// The members seen stand in another relative order.
    relative: bool,
    /// The Pokémon on the field do not stand first in the same places.
    field: bool,
}

/// Their party order of the online record set to the offline one (in the record and in every record it holds:
/// turn-start records and speed snapshots), and how it differed.
fn mask_order(on: &mut DBattle, off: &DBattle, th: usize) -> OrderDiff {
    let mut d = OrderDiff::default();
    mask_into(on, off, th, &mut d);
    d
}

fn mask_into(x: &mut DBattle, y: &DBattle, th: usize, d: &mut OrderDiff) {
    use std::sync::Arc;
    if x.sides[th].t.order != y.sides[th].t.order {
        let (a, b) = (&x.sides[th].t.order, &y.sides[th].t.order);
        let seen: Vec<u8> = a.iter().copied().filter(|&r| r != UNSEEN).collect();
        let kept: Vec<u8> = b.iter().copied().filter(|r| seen.contains(r)).collect();
        d.differed = true;
        d.all_seen |= !a.contains(&UNSEEN);
        d.field |= a.get(..2) != b.get(..2);
        d.relative |= seen != kept;
        x.sides[th].t.order = y.sides[th].t.order.clone();
    }
    let mut nested = |a: &mut Option<Arc<DBattle>>, b: &Option<Arc<DBattle>>| {
        if let (Some(a), Some(b)) = (a.as_mut(), b.as_ref()) {
            if **a != **b {
                mask_into(Arc::make_mut(a), b, th, d);
            }
        }
    };
    nested(&mut x.t.speed_rec, &y.t.speed_rec);
    for s in 0..2 {
        for (m, n) in x.sides[s].mons.iter_mut().zip(&y.sides[s].mons) {
            nested(&mut m.t.speed_in, &n.t.speed_in);
        }
    }
    for (a, b) in x.starts.iter_mut().zip(&y.starts) {
        if a.0 == b.0 && *a.1 != *b.1 {
            mask_into(Arc::make_mut(&mut a.1), &b.1, th, d);
        }
    }
}

/// The drawn numbers an offer of ours set in the online record (entries the offline record at the decision does
/// not hold, at a rampage lock of our side): (number, its value, whether the offer kept the lock on) for each.
fn offer_entries(on: &DBattle, raw: &DBattle, own: usize) -> Vec<(u32, i8, bool)> {
    let ours = |ep: u32| on.sides[own].mons.iter().any(|m| m.volatiles.iter().any(|v| v.ep == ep && v.c == conds::LOCKEDMOVE));
    on.t.drawn.iter().filter(|d| !raw.t.drawn.contains(d) && ours(d.0)).copied().collect()
}

/// The online record with the offer's drawn numbers put back as the offline record at the decision has them.
fn without_offers(on: &DBattle, raw: &DBattle, offered: &[(u32, i8, bool)]) -> DBattle {
    let mut x = on.clone();
    x.t.drawn = on
        .t
        .drawn
        .iter()
        .filter_map(|d| match offered.iter().any(|o| o.0 == d.0) {
            true => raw.t.drawn.iter().find(|y| y.0 == d.0).copied(),
            false => Some(*d),
        })
        .collect();
    x
}

/// A Pokémon's Pressure points on a hidden target that a later use of the same move may give back: a use whose
/// target the log did not show, that may have been the ally.
fn pp_doubt(t: &track::MonTrack, u: &track::MonTrack) -> bool {
    let ally = track::AbNow::Is(cg_engine::sim::data::AbilityId::NONE);
    t.charges.iter().any(|c| c.restore.is_none() && c.unseen.contains(&ally) && u.charges_later.iter().any(|l| l.mv == c.mv))
}

/// The look-ahead differences of one decision's record against the offline record after the look-ahead.
#[derive(Default)]
struct Look {
    /// By class: the entries read at the decision.
    read: BTreeMap<&'static str, usize>,
    /// Differences where the class is not applicable, and offline values outside the range.
    na: usize,
    oor: usize,
    /// Offline drawn lengths above the longest the condition draws.
    over: usize,
    any: bool,
    /// Lock entries of our side at a position whose lock an offer told.
    lock_ours: usize,
    /// What each of them is: the lock as the request, the online and the offline record hold it.
    lock_kinds: Vec<String>,
    /// Lock entries of ours where the request and both records agree whether it is on: a drawn length.
    lock_agree: usize,
    /// Locks of ours the request kept on that the offline record ended under its own fill: the fill's rule.
    kept_fill: Vec<&'static str>,
    /// The flinches of the decision's turn a later line shows (Pokémon, turn).
    flinches: Vec<((u8, u8), u32)>,
}

/// The look-ahead differences of one decision's record (`raw`: the online record, which is the offline one before
/// the look-ahead with our offered locks; `set`: the offline one after it). `offer`: our locks as offered, by
/// position of the record.
fn lookahead(raw: &DBattle, set: &DBattle, own: usize, offer: [Option<bool>; 2]) -> Look {
    lookahead_kept(raw, set, own, offer, &[])
}

/// `lookahead`, with `kept` the numbers of our locks an offer kept on past the fill (their drawn number in `raw`
/// is the offer's: the uses seen plus one).
fn lookahead_kept(raw: &DBattle, set: &DBattle, own: usize, offer: [Option<bool>; 2], kept: &[u32]) -> Look {
    let mut l = Look { any: raw != set, ..Default::default() };
    let new = |v: &[(u32, i8, bool)], ep: u32| !v.iter().any(|d| d.0 == ep);
    // volatiles in the record, by their number, with the Pokémon
    let vols: Vec<(usize, u8, &crate::follow::VolRecord)> = raw
        .sides
        .iter()
        .enumerate()
        .flat_map(|(s, sd)| sd.mons.iter().enumerate().flat_map(move |(r, m)| m.volatiles.iter().map(move |v| (s, r as u8, v))))
        .collect();
    // our Pokémon stands where the request told its lock
    let offered = |s: usize, r: u8| s == own && (0..2).any(|p| raw.sides[s].at[p] == Some(r) && offer[p].is_some());
    let told = |s: usize, r: u8| (0..2).find(|&p| raw.sides[s].at[p] == Some(r)).and_then(|p| offer[p]);
    // a lock of ours where the request told it: the request, the online and the offline belief, and why the
    // offline record left it open
    let kind = |s: usize, r: u8, v: &crate::follow::VolRecord| {
        let on = |b: bool| if b { "on" } else { "ended" };
        let online = raw.t.drawn.iter().find(|d| d.0 == v.ep).map_or_else(|| track::least_of(v).unwrap_or(0), |d| d.1);
        let offline = set.t.drawn.iter().find(|d| d.0 == v.ep).map_or(online, |d| d.1);
        let open = match set.t.lock_open.iter().find(|x| x.0 == v.ep).map(|x| x.1) {
            Some(track::LOCK_NEXT_STOPPED) => ", its user's next action stopped",
            Some(track::LOCK_GONE_FIRST) => ", its user gone first",
            _ => "",
        };
        let (q, x, y) = (told(s, r) == Some(true), v.n < online, v.n < offline);
        (q == x && x == y, format!("request {} online {} offline {}{}", on(q), on(x), on(y), open))
    };
    for d in &set.t.drawn {
        if !new(&raw.t.drawn, d.0) {
            continue;
        }
        let held = vols.iter().find(|x| x.2.ep == d.0 && crate::build::DRAWN.contains(&x.2.c)).copied();
        if let Some((_, _, v)) = held {
            if drawn_most(v.c).map_or(false, |most| d.1 > most) {
                l.over += 1;
            }
        }
        match held {
            // a lock's length: whether it is still on, which a later line settles (it may have ended with no
            // line); never below the uses seen. Where the request told it on and both records hold it on, only
            // its length is left: a drawn length.
            Some((s, r, v)) if v.c == conds::LOCKEDMOVE => {
                let (agree, what) = kind(s, r, v);
                if offered(s, r) && agree {
                    *l.read.entry(DRAWN_TURNS).or_default() += 1;
                    l.lock_agree += 1;
                    // on: never below the smallest the lines so far leave; ended: at the uses seen
                    let least = track::least_of(v);
                    let on = least.map_or(false, |n| v.n < n);
                    if (on && least.map_or(true, |n| d.1 < n)) || (!on && d.1 < v.n) {
                        l.oor += 1;
                    }
                } else {
                    *l.read.entry(LOCK).or_default() += 1;
                    if offered(s, r) {
                        l.lock_ours += 1;
                        l.lock_kinds.push(what);
                    }
                    if d.1 < v.n {
                        l.oor += 1;
                    }
                }
            }
            // the drawn number is never below the smallest the lines so far had not ruled out
            Some((_, _, v)) => {
                *l.read.entry(DRAWN_TURNS).or_default() += 1;
                if track::least_of(v).map_or(true, |least| d.1 < least) {
                    l.oor += 1;
                }
            }
            // a charging move's location the line that fired it settled: a hidden location (a real one)
            None if charging(raw, d.0) => {
                *l.read.entry(TLOC).or_default() += 1;
                if d.1 == 0 || d.1.abs() > 2 {
                    l.oor += 1;
                }
            }
            // a volatile the record does not hold at the decision: storage
            None => *l.read.entry(DRAWN_OTHER).or_default() += 1,
        }
    }
    // a lock of ours the request kept on: the offline length (on), or its end under the offline record's fill
    for &ep in kept {
        let Some(&(s, r, v)) = vols.iter().find(|x| x.2.ep == ep && x.2.c == conds::LOCKEDMOVE) else { continue };
        if !offered(s, r) || told(s, r) != Some(true) {
            continue;
        }
        let Some(&e) = raw.t.drawn.iter().find(|d| d.0 == ep) else { continue };
        let d = set.t.drawn.iter().find(|d| d.0 == ep).copied();
        if d == Some(e) {
            continue;
        }
        let off = d.map_or_else(|| track::least_of(v).unwrap_or(0), |d| d.1);
        if v.n < off {
            // on in both: a drawn length, never below the offer's
            *l.read.entry(DRAWN_TURNS).or_default() += 1;
            l.lock_agree += 1;
            if off < e.1 {
                l.oor += 1;
            }
            continue;
        }
        let rule = match set.t.lock_open.iter().find(|x| x.0 == ep).map(|x| x.1) {
            Some(track::LOCK_NEXT_STOPPED) => Some(crate::build::LOCK_STOPPED),
            Some(track::LOCK_GONE_FIRST) => Some(crate::build::LOCK_GONE),
            _ => None,
        };
        match rule {
            Some(rule) => l.kept_fill.push(rule),
            None => {
                *l.read.entry(LOCK).or_default() += 1;
                l.lock_ours += 1;
                l.lock_kinds.push("request on online on offline ended".into());
            }
        }
    }
    for x in &set.t.lock_open {
        if raw.t.lock_open.iter().any(|y| y.0 == x.0) || kept.contains(&x.0) {
            continue;
        }
        let held = vols.iter().find(|v| v.2.ep == x.0 && v.2.c == conds::LOCKEDMOVE);
        if held.is_none() {
            *l.read.entry(DRAWN_OTHER).or_default() += 1;
        }
        if let Some(&(s, r, v)) = held {
            // a lock an offer ended
            if offered(s, r) && raw.t.drawn.iter().any(|d| d.0 == x.0 && !d.2) {
                continue;
            }
            let (agree, what) = kind(s, r, v);
            if offered(s, r) && agree {
                *l.read.entry(DRAWN_TURNS).or_default() += 1;
                l.lock_agree += 1;
                continue;
            }
            *l.read.entry(LOCK).or_default() += 1;
            if offered(s, r) {
                l.lock_ours += 1;
                l.lock_kinds.push(what);
            }
        }
    }
    for x in &set.t.flinched {
        if !raw.t.flinched.contains(x) {
            if x.1 == raw.turn {
                *l.read.entry(FLINCH_LATER).or_default() += 1;
                l.flinches.push(*x);
            } else {
                *l.read.entry(FLINCH_OTHER).or_default() += 1;
            }
        }
    }
    for s in 0..2 {
        for (m, n) in raw.sides[s].mons.iter().zip(&set.sides[s].mons) {
            let (t, u) = (&m.t, &n.t);
            let asleep = m.status == Status::Slp || (m.status == Status::None && t.faint_time == Status::Slp);
            for w in &u.wakes {
                if t.wakes.iter().any(|x| x.0 == w.0) {
                    continue;
                }
                if w.0 != t.sleep_ep {
                    *l.read.entry(WAKE_OTHER).or_default() += 1;
                    continue;
                }
                if !asleep {
                    l.na += 1;
                } else {
                    *l.read.entry(SLEEP_TURNS).or_default() += 1;
                }
            }
            for x in &u.tloc_settled {
                if t.tloc_settled.iter().any(|y| y.0 == x.0) {
                    continue;
                }
                if x.0 != t.tloc_ep {
                    *l.read.entry(TLOC_OTHER).or_default() += 1;
                    continue;
                }
                if t.tloc_unknown.is_none() && t.tloc_watch.abs.is_empty() {
                    l.na += 1;
                } else {
                    *l.read.entry(TLOC).or_default() += 1;
                    // a location: a foe's (+1, +2) or the own side's (-1, -2)
                    if x.1 == 0 || x.1.abs() > 2 {
                        l.oor += 1;
                    }
                }
            }
            if t.charges_later != u.charges_later {
                *l.read.entry(if pp_doubt(t, u) { PP_LATER } else { PP_OTHER }).or_default() += 1;
            }
        }
    }
    // the turn-start records it holds are settled the same way
    for (x, y) in raw.starts.iter().zip(&set.starts) {
        if x.0 == y.0 && *x.1 != *y.1 {
            let k = lookahead(&x.1, &y.1, own, [None; 2]);
            for (key, v) in k.read {
                *l.read.entry(key).or_default() += v;
            }
            l.na += k.na;
            l.oor += k.oor;
            l.over += k.over;
        }
    }
    l
}

/// A charging move's two-turn state numbered `ep` that the record holds (on a Pokémon, or fired this turn).
fn charging(raw: &DBattle, ep: u32) -> bool {
    raw.sides.iter().flat_map(|sd| &sd.mons).any(|m| m.volatiles.iter().chain(m.t.fired.as_ref().map(|f| &f.2)).any(|v| v.ep == ep && v.c == conds::TWOTURNMOVE))
}

/// The offline record after the look-ahead with one kind of its storage (a `STORAGE` name) taken out, as the
/// record at the decision has it.
fn strip_storage(set: &DBattle, raw: &DBattle, kind: &str) -> DBattle {
    let mut x = set.clone();
    if kind == FLINCH_OTHER {
        x.t.flinched.retain(|f| raw.t.flinched.contains(f) || f.1 == raw.turn);
    }
    if kind == DRAWN_OTHER {
        let held = |ep: u32, lock: bool| raw.sides.iter().flat_map(|sd| &sd.mons).flat_map(|m| &m.volatiles).any(|v| v.ep == ep && if lock { v.c == conds::LOCKEDMOVE } else { crate::build::DRAWN.contains(&v.c) });
        x.t.drawn.retain(|d| raw.t.drawn.iter().any(|y| y.0 == d.0) || held(d.0, false) || charging(raw, d.0));
        x.t.lock_open.retain(|d| raw.t.lock_open.iter().any(|y| y.0 == d.0) || held(d.0, true));
    }
    for s in 0..2 {
        for (m, n) in x.sides[s].mons.iter_mut().zip(&raw.sides[s].mons) {
            if kind == PP_OTHER && m.t.charges_later != n.t.charges_later && !pp_doubt(&n.t, &m.t) {
                m.t.charges_later = n.t.charges_later.clone();
            }
            if kind == WAKE_OTHER {
                m.t.wakes.retain(|w| n.t.wakes.iter().any(|y| y.0 == w.0) || w.0 == n.t.sleep_ep);
            }
            if kind == TLOC_OTHER {
                m.t.tloc_settled.retain(|w| n.t.tloc_settled.iter().any(|y| y.0 == w.0) || w.0 == n.t.tloc_ep);
            }
        }
    }
    for (a, b) in x.starts.iter_mut().zip(&raw.starts) {
        if a.0 == b.0 && *a.1 != *b.1 {
            a.1 = std::sync::Arc::new(strip_storage(&a.1, &b.1, kind));
        }
    }
    x
}

/// A flinch line of the Pokémon `m` (side, roster index) read at or after line `from` and before the next turn
/// line; `at` gives each record position's Pokémon of the side and `mirror` the side's reading.
fn flinch_shown(lines: &[Line], from: usize, m: (u8, u8), at: [Option<u8>; 2], mirror: bool) -> bool {
    lines.get(from..).unwrap_or(&[]).iter().take_while(|l| !matches!(l, Line::Turn(_))).any(|l| match l {
        Line::Cant { who, reason, .. } if reason == "flinch" && who.side == m.0 => who.pos.map_or(false, |p| at.get((p ^ mirror as u8) as usize).copied().flatten() == Some(m.1)),
        _ => false,
    })
}

/// A flinch path of the built State in `flinch_later_midturn`: at a replace in the middle of a turn, on the Pokémon
/// standing at that position in the offline record, with a flinch of this turn that a later flinch line of the
/// turn shows.
fn flinch_midturn(d: &crate::diff::Diff, kind: Kind, oraw: &DBattle, flinches: &[((u8, u8), u32)], lines: &[Line], at_line: usize, mirror: [bool; 2]) -> bool {
    if kind != Kind::MidReplace {
        return false;
    }
    let mut w = d.at.split(' ');
    let (Some(sd), Some("pos"), Some(p)) = (w.next(), w.next(), w.next()) else { return false };
    let side = match sd {
        "p1" => 0usize,
        "p2" => 1,
        _ => return false,
    };
    let pos = match p {
        "a" => 0usize,
        "b" => 1,
        _ => return false,
    };
    let Some(r) = oraw.sides[side].at[pos] else { return false };
    let m = (side as u8, r);
    flinches.iter().any(|f| f.0 == m && f.1 == oraw.turn) && flinch_shown(lines, at_line, m, oraw.sides[side].at, mirror[side])
}

/// The PP a move slot of a Pokémon has from its charges in the record alone, every point a hidden target may
/// have cost charged: the use and the foes with Pressure it was aimed at, a point more where every foe standing
/// with the target not shown has Pressure; a Leppa Berry gives back; a Choice lock's failed use takes none.
fn pp_charged(t: &track::MonTrack, mv: cg_engine::sim::data::MoveId, max: u8, teams: [&[cg_engine::sim::MonSpec]; 2], own: (usize, usize)) -> u8 {
    use cg_engine::sim::data::{abilities, items, AbilityId, ItemId};
    let ab = |a: &track::AbNow| match *a {
        track::AbNow::Is(x) => x,
        track::AbNow::Sheet((s, q)) => teams[s as usize][q as usize].ability,
    };
    let pressure = |a: &&track::AbNow| ab(a) == abilities::PRESSURE;
    let mut pp = max as i32;
    for c in t.charges.iter().filter(|c| !c.transformed && c.mv == mv) {
        let item = match c.lock_fail {
            Some(crate::follow::ItemState::Held(i)) => i,
            Some(crate::follow::ItemState::Unknown) => teams[own.0][own.1].item,
            _ => ItemId::NONE,
        };
        if matches!(item, items::CHOICEBAND | items::CHOICESPECS | items::CHOICESCARF) {
            continue;
        }
        if let Some(a) = &c.restore {
            pp = (pp + if ab(a) == abilities::RIPEN { 20 } else { 10 }).min(max as i32);
            continue;
        }
        let foes: Vec<&track::AbNow> = c.unseen.iter().filter(|a| **a != track::AbNow::Is(AbilityId::NONE)).collect();
        let hidden = (!foes.is_empty() && foes.iter().all(pressure)) as i32;
        pp = (pp - (c.base as i32 + c.against.iter().filter(pressure).count() as i32 + hidden)).max(0);
    }
    pp as u8
}

/// The points a hidden target may have cost a move slot that the ally as target would not have: uses whose
/// target was not shown, that could have been the ally, with every foe standing holding Pressure.
fn pp_doubtful(t: &track::MonTrack, mv: cg_engine::sim::data::MoveId, teams: [&[cg_engine::sim::MonSpec]; 2]) -> i64 {
    use cg_engine::sim::data::{abilities, AbilityId};
    let none = track::AbNow::Is(AbilityId::NONE);
    let ab = |a: &track::AbNow| match *a {
        track::AbNow::Is(x) => x,
        track::AbNow::Sheet((s, q)) => teams[s as usize][q as usize].ability,
    };
    t.charges
        .iter()
        .filter(|c| !c.transformed && c.mv == mv && c.restore.is_none() && c.unseen.contains(&none))
        .filter(|c| {
            let foes: Vec<&track::AbNow> = c.unseen.iter().filter(|a| **a != none).collect();
            !foes.is_empty() && foes.iter().all(|a| ab(a) == abilities::PRESSURE)
        })
        .count() as i64
}

/// The class values of a build of the online record, worked out again here from the record's own bounds:
/// sleep turns from the attempts so far (two or more turns, Early Bird counting twice), a drawn length from its
/// lower bound and the uses so far (a lock an offer kept on: the uses seen plus one, `kept`), a hidden target
/// location as the record's fill and a real location. Returns (values checked, values that are not the rule's).
fn class_values(rec: &DBattle, b: &crate::build::Built, picks: &[[u8; BROUGHT]; 2], teams: [&[cg_engine::sim::MonSpec]; 2], kept: &[u32]) -> (usize, usize) {
    use crate::build::{DRAWN, DRAWN_LEAST, SLEEP_LEAST, TLOC_DRAWN, TLOC_KEPT, TLOC_NOT_SHOWN};
    use cg_engine::sim::data::abilities;
    let (mut n, mut bad) = (0, 0);
    let roster = |side: usize, slot: u8| picks[side].get(slot as usize).copied().filter(|&r| (r as usize) < rec.sides[side].mons.len());
    for f in &b.fills {
        let side = f.side as usize;
        if f.rule == SLEEP_LEAST {
            let Some(r) = roster(side, f.at) else { continue };
            let t = &rec.sides[side].mons[r as usize].t;
            let ab = |a: &track::AbNow| match *a {
                track::AbNow::Is(x) => x,
                track::AbNow::Sheet((s, q)) => teams[s as usize][q as usize].ability,
            };
            let done: i8 = t.sleep_tries.iter().map(|a| if ab(a) == abilities::EARLYBIRD { 2 } else { 1 }).sum();
            let want = (2i8).max(done + 1) - done;
            n += 1;
            bad += (b.state.sides[side].mons[f.at as usize].status_time != want) as usize;
        } else if f.rule == DRAWN_LEAST {
            let (pos, k) = (f.at as usize % 2, f.at as usize / 2);
            let (Some(&c), Some(r)) = (DRAWN.get(k), rec.sides[side].at.get(pos).copied().flatten()) else { continue };
            let Some(v) = rec.sides[side].mons[r as usize].volatiles.iter().find(|v| v.c == c) else { continue };
            // the smallest number the lines so far leave: the lower bound, past the uses or turns already seen
            let least = if c == conds::CONFUSION {
                v.lo.max(v.n + 1)
            } else if c == conds::LOCKEDMOVE && kept.contains(&v.ep) {
                v.n + 1
            } else if c == conds::LOCKEDMOVE {
                v.lo.max(v.n + !v.quiet as i8).min(3)
            } else {
                v.lo.max(v.res + 1).min(6)
            };
            let p = &b.state.sides[side].pos[pos];
            let built = p.volatiles[..p.nvolatiles as usize].iter().find(|x| x.id == c);
            let ok = match built {
                Some(x) if c == conds::CONFUSION => x.data == least - v.n,
                Some(x) if c == conds::LOCKEDMOVE => v.n < least && x.data == least - v.res,
                // a lock on its last use is over
                None if c == conds::LOCKEDMOVE => v.n >= least,
                Some(x) => x.duration == least - v.res,
                None => false,
            };
            n += 1;
            bad += !ok as usize;
        } else if [TLOC_NOT_SHOWN, TLOC_DRAWN, TLOC_KEPT].contains(&f.rule) {
            let Some(r) = roster(side, f.at) else { continue };
            let t = &rec.sides[side].mons[r as usize].t;
            let want = t.tloc.unwrap_or(t.tloc_fill);
            let got = b.state.sides[side].mons[f.at as usize].last_move_tloc;
            n += 1;
            bad += (got != want || got == 0 || got.abs() > 2) as usize;
        }
    }
    (n, bad)
}

/// The online reading of one followed tape, as each seat, with our locks offered at each turn request as the
/// tape's Showdown request shows them.
pub fn check(t: &TapeIn, c: &mut OnlineCounts, ex: Example) {
    let lines: Vec<Line> = t.logs.iter().flatten().filter_map(|x| parse(x).ok()).collect();
    let offers: Vec<Option<Offers>> = t.recs.iter().map(|r| r.get("showdown").map(request_offers)).collect();
    check_game_offers(t.label, &lines, t.picks, [&t.teams[0], &t.teams[1]], &[0, 1], &offers, c, ex);
}

/// The online reading of one game's lines as each seat of `seats`, against the offline reading with the picks
/// as played (`played`: each side's four, the left lead first) and the true sheets; no locks offered.
pub fn check_game(label: &str, lines: &[Line], played: [[u8; BROUGHT]; 2], teams: [&[cg_engine::sim::MonSpec]; 2], seats: &[usize], c: &mut OnlineCounts, ex: Example) {
    check_game_offers(label, lines, played, teams, seats, &[], c, ex)
}

/// `check_game`, with `offers[k]` what the request at the game's decision `k` shows of the locks (positions as
/// the game shows them): each seat's turn request is told its own side's.
#[allow(clippy::too_many_arguments)]
pub fn check_game_offers(label: &str, lines: &[Line], played: [[u8; BROUGHT]; 2], teams: [&[cg_engine::sim::MonSpec]; 2], seats: &[usize], offers: &[Option<Offers>], c: &mut OnlineCounts, ex: Example) {
    let pk = match picks::with_true(lines, &played) {
        Ok(p) => p,
        Err(_) => {
            c.add(NO_PICKS, 1);
            ex("online true picks not read".into(), label.to_string());
            return;
        }
    };
    let order = [pk[0].order, pk[1].order];
    let mut f = Follower::new_mirrored(order, [pk[0].mirror, pk[1].mirror]);
    let mut stop = lines.iter().find_map(|l| f.feed(l).err());
    if stop.is_none() {
        stop = f.finish().err();
    }
    if let Some(s) = stop {
        c.add(OFFLINE_STOPPED, 1);
        ex("online offline read stopped".into(), format!("{}: {:?}", label, s));
        return;
    }
    let raw: Vec<Step> = f.take_steps_unsettled();
    let mut set = raw.clone();
    track::settle_steps(&mut set, &f.battle);
    let off: Vec<(&Decision, &DBattle, &DBattle)> = raw
        .iter()
        .zip(&set)
        .filter_map(|(a, b)| Some((a.decision.as_ref()?, a.record.as_ref()?, b.record.as_ref()?)))
        .collect();
    c.add(TAPES, 1);
    // the result line at the end is given as the session gives it at the battle's end, not fed
    let (feed, result) = match (lines.split_last(), f.battle.winner) {
        (Some((Line::Win(_), rest)), Some(w)) => (rest, Some(Winner::Side(w))),
        (Some((Line::Tie, rest)), _) => (rest, Some(Winner::Tie)),
        _ => (lines, None),
    };
    for &seat in seats.iter().filter(|&&s| s < 2) {
        let th = 1 - seat;
        c.add(UNITS, 1);
        let points = request_points(&raw, seat);
        // each request's place: a replace alternately before and after its blank line
        let mut at: Vec<(usize, Kind, usize, usize)> = Vec::new();
        let mut nrep = 0;
        for p in &points {
            let mut place = p.at_line;
            if p.kind != Kind::Turn {
                let after = nrep % 2 == 1 && matches!(lines.get(p.at_line), Some(Line::Blank));
                nrep += 1;
                c.add(if after { REQ_AFTER_BLANK } else { REQ_BEFORE_BLANK }, 1);
                place += after as usize;
                let (d, _, _) = off[p.decision];
                if d.asked == [true, true] {
                    c.add(ROW_BOTH, 1);
                }
                if d.labels[seat].iter().any(|l| l.why == Why::Revived) {
                    c.add(ROW_REVIVAL, 1);
                }
                if p.kind == Kind::MidReplace {
                    c.add(ROW_MID, 1);
                }
            }
            c.add(
                match p.kind {
                    Kind::Turn => REQ_TURN,
                    Kind::EndReplace => REQ_END,
                    Kind::MidReplace => REQ_MID,
                },
                1,
            );
            at.push((place, p.kind, p.at_line, p.decision));
        }
        for w in off.windows(2) {
            let (a, b) = (w[0].0, w[1].0);
            if a.kind != Kind::Turn && a.asked == [seat == 1, seat == 0] && b.kind == Kind::Turn {
                c.add(ROW_THEIRS_THEN_TURN, 1);
            }
        }
        let mut on = Follower::online(OnlineSide { side: seat as u8, brought: played[seat] });
        on.keep_records();
        let own_mirror = on.own_mirror().unwrap_or(false) as usize;
        // our locks as offered at each decision, by position of the record
        let mut told: BTreeMap<usize, [Option<bool>; 2]> = BTreeMap::new();
        let mut next = 0;
        let mut stopped = false;
        let mut open_due = |on: &mut Follower, fed: usize, c: &mut OnlineCounts, ex: Example| {
            while let Some(&(place, kind, line, dec)) = at.get(next).filter(|x| x.0 == fed) {
                next += 1;
                match on.open(kind) {
                    Ok(o) if o.kind == kind && o.at_line == line => {
                        if let (Kind::Turn, Some(Some(o))) = (kind, offers.get(dec)) {
                            on.offer_locks(o[seat]);
                            c.add(OFFERS, 1);
                            told.insert(dec, [o[seat][own_mirror], o[seat][1 - own_mirror]]);
                        }
                    }
                    Ok(o) => {
                        c.add(KIND_DIFFERS, 1);
                        ex("online request opened as another kind".into(), format!("{} seat {} line {}: {:?} opened {:?} at {}", label, seat, place, kind, o.kind, o.at_line));
                    }
                    Err(OpenError::Mismatch) => {
                        c.add(MISMATCH, 1);
                        let kinds: Vec<&str> = lines[place.saturating_sub(6)..(place + 3).min(lines.len())].iter().map(|l| l.kind()).collect();
                        ex("online request mismatch".into(), format!("{} seat {} line {}: {:?}; kinds around {:?}", label, seat, place, kind, kinds));
                    }
                    Err(OpenError::Stopped(_)) => {}
                }
            }
        };
        for (i, l) in feed.iter().enumerate() {
            open_due(&mut on, i, c, &mut *ex);
            if let Err(s) = on.feed(l) {
                match s {
                    Stop::Refused(_) => c.add(REFUSED, 1),
                    Stop::Unplaced { turn, why } => {
                        c.add(UNPLACED, 1);
                        ex("online unplaced line".into(), format!("{} seat {} turn {}: {}", label, seat, turn, why));
                    }
                }
                stopped = true;
                break;
            }
            c.add(LINES, 1);
        }
        if stopped {
            continue;
        }
        open_due(&mut on, feed.len(), c, &mut *ex);
        c.add(RESULT_GIVEN, result.is_some() as usize);
        if let Err(s) = on.finish_online(result) {
            c.add(UNPLACED, 1);
            ex("online unplaced line".into(), format!("{} seat {} at the end: {:?}", label, seat, s));
            continue;
        }
        c.add(OWN_SCALE, on.own_hp_scale_changes());
        c.add(THEIR_NOT_PERCENT, on.their_hp_not_percent());
        c.add(OFFER_ENDED, on.locks_ended_by_offer());
        c.add(OFFER_NOT_BELIEVED, on.lock_not_believed());
        c.add(OFFER_OTHER, on.other_lock_not_offered());
        c.add(OFFER_KEPT, on.locks_kept_by_offer());
        if on.their_mirror() != Some(pk[th].mirror) {
            c.add(MIRROR_DIFFERS, 1);
            ex("online their mirror".into(), format!("{} seat {}: {:?} offline {}", label, seat, on.their_mirror(), pk[th].mirror));
        }
        let mine = on.take_records();
        if mine.len() != off.len() {
            c.add(COUNT_DIFFERS, 1);
            ex("online decision count".into(), format!("{} seat {}: online {} offline {}", label, seat, mine.len(), off.len()));
            continue;
        }
        for (k, ((dec, mut rec), (odec, oraw, oset))) in mine.into_iter().zip(off.iter().copied()).enumerate() {
            c.add(DECISIONS, 1);
            let label = format!("{} seat {} decision {} ({:?} turn {})", label, seat, k, odec.kind, odec.turn);
            if dec != *odec {
                c.add(DECISION_DIFFERS, 1);
                ex("online decision differs".into(), label.clone());
            }
            let unmasked = rec.clone();
            let od = mask_order(&mut rec, oraw, th);
            if od.differed {
                c.add(format!("record {}", ORDER_UNSEEN), 1);
                c.add(ORDER_ALL_SEEN, od.all_seen as usize);
                c.add(ORDER_RELATIVE, od.relative as usize);
                c.add(ORDER_FIELD, od.field as usize);
                if od.all_seen || od.relative || od.field {
                    ex("online their order, all seen, in another relative order or on the field".into(), format!("{}: {:?}", label, od));
                }
            }
            // our locks an offer ended: each must be the offline look-ahead's own end; masked in the comparison
            let offered = offer_entries(&rec, oraw, seat);
            // our locks an offer kept on past the fill: checked against the offline look-ahead below
            let kept: Vec<u32> = offered.iter().filter(|o| o.2).map(|o| o.0).collect();
            for &(ep, n, _) in offered.iter().filter(|o| !o.2) {
                if oset.t.drawn.iter().find(|d| d.0 == ep).map(|d| d.1) != Some(n) {
                    c.add(OFFER_UNCONFIRMED, 1);
                    ex("online offer not confirmed".into(), format!("{}: ended at {} offline {:?}", label, n, oset.t.drawn.iter().find(|d| d.0 == ep)));
                }
            }
            let cmp = if offered.is_empty() { rec.clone() } else { without_offers(&rec, oraw, &offered) };
            if cmp != *oraw {
                c.add(RECORD_OUTSIDE, 1);
                let (x, y) = (format!("{:?}", cmp), format!("{:?}", oraw));
                let i = x.bytes().zip(y.bytes()).position(|(p, q)| p != q).unwrap_or(0);
                let cut = |s: &str| s.get(i.saturating_sub(120)..(i + 60).min(s.len())).unwrap_or("").to_string();
                ex("online record differs".into(), format!("{}: {}
  online  {}
  offline {}", label, first_field(&cmp, oraw), cut(&x), cut(&y)));
            }
            let offer = told.get(&k).copied().unwrap_or([None; 2]);
            let look = lookahead_kept(&rec, oset, seat, offer, &kept);
            let read = &look.read;
            // their order in a build: the online record as read against the same record with the offline order
            let order_paths = |a: &DBattle, b: &DBattle| match (build(a, teams, &order, odec, &NO_OVERRIDES), build(b, teams, &order, odec, &NO_OVERRIDES)) {
                (Ok(x), Ok(y)) => Some(crate::diff::all_diffs(&x.state, &y.state).len()),
                _ => None,
            };
            if od.differed {
                match order_paths(&unmasked, &rec) {
                    Some(n) => c.add(format!("state {}", ORDER_UNSEEN), n),
                    None => {
                        c.add(BUILD_ERRORS, 1);
                        ex("online build error".into(), format!("{}: with their order as read", label));
                    }
                }
            }
            if !look.any {
                continue;
            }
            c.add(LOOKAHEAD, 1);
            if read.keys().all(|k| STORAGE.contains(k)) {
                c.add(NOT_READ, 1);
            }
            for (k, n) in read {
                c.add(format!("record {}", k), (*n > 0) as usize);
            }
            c.add(format!("record {}", MID_QUEUE_LATER), (own_queue(oset).is_some() && own_queue(oset) != own_queue(&rec)) as usize);
            c.add(format!("record {}", LOCK_OURS), (look.lock_ours > 0) as usize);
            for rule in &look.kept_fill {
                c.add(format!("record {} {}", KEPT_FILL, crate::build::fill_text(rule)), 1);
            }
            c.add(LOCK_AGREE, look.lock_agree);
            for k in &look.lock_kinds {
                c.add(format!("{} entry: {}", LOCK_OURS, k), 1);
            }
            c.add(NOT_APPLICABLE, look.na);
            c.add(OUT_OF_RANGE, look.oor);
            c.add(OVER_DRAWN, look.over);
            if look.na + look.oor + look.over > 0 {
                ex("online class check".into(), format!("{}: not applicable {} out of range {} above the longest {} read {:?} drawn online {:?} offline {:?}", label, look.na, look.oor, look.over, read, rec.t.drawn, oset.t.drawn));
            }
            if look.lock_ours > 0 {
                ex("online lock of ours where an offer was given".into(), format!("{}: offer {:?} drawn online {:?} offline {:?} lock_open {:?}", label, offer, rec.t.drawn, oset.t.drawn, oset.t.lock_open));
            }
            // a flinch of this turn: online it is not known; offline a later flinch line of the turn shows it
            for &(m, turn) in &look.flinches {
                c.add(FLINCH_VALUES, 1);
                c.add(FLINCH_VALUE_WRONG, rec.t.flinched.contains(&(m, turn)) as usize);
                c.add(FLINCH_RANGE, 1);
                if !flinch_shown(lines, odec.at_line, m, oraw.sides[m.0 as usize].at, pk[m.0 as usize].mirror) {
                    c.add(FLINCH_UNEXPLAINED, 1);
                    ex("online flinch not explained".into(), format!("{}: p{} roster {}", label, m.0 + 1, m.1));
                }
            }
            // both records built with the true sheets: every differing path is its class's fill
            let (a, b) = match (build(&rec, teams, &order, odec, &NO_OVERRIDES), build(oset, teams, &order, odec, &NO_OVERRIDES)) {
                (Ok(a), Ok(b)) => (a, b),
                (x, y) => {
                    c.add(BUILD_ERRORS, 1);
                    ex("online build error".into(), format!("{}: {:?} {:?}", label, x.err(), y.err()));
                    continue;
                }
            };
            // the storage taken out of the offline record changes no path of its build
            for name in STORAGE {
                if !read.contains_key(name) {
                    continue;
                }
                match build(&strip_storage(oset, &rec, name), teams, &order, odec, &NO_OVERRIDES) {
                    Ok(s) => {
                        let d = crate::diff::all_diffs(&s.state, &b.state);
                        c.add(format!("state {}", name), d.len());
                        if !d.is_empty() {
                            let first: Vec<String> = d.iter().take(3).map(|x| format!("{} at {}: without {} with {}", x.field, x.at, x.a, x.b)).collect();
                            ex("online storage path".into(), format!("{}: {} paths {}: {:?}", label, name, d.len(), first));
                        }
                    }
                    Err(e) => {
                        c.add(BUILD_ERRORS, 1);
                        ex("online build error".into(), format!("{}: without {}: {}", label, name, e));
                    }
                }
            }
            let (n, wrong) = class_values(&rec, &a, &order, teams, &kept);
            c.add(CLASS_VALUES, n);
            c.add(CLASS_VALUE_WRONG, wrong);
            if wrong > 0 {
                ex("online class value".into(), format!("{}: {} of {} values not the rule's", label, wrong, n));
            }
            // the PP of each slot the Pressure fill set online: the fill without later lines, and the offline PP
            // inside what the slot's doubtful points allow
            let mut done: Vec<(u8, u8, u8)> = Vec::new();
            for fl in a.fills.iter().filter(|x| x.rule == crate::build::PRESSURE_UNSEEN) {
                let Some(i) = fl.mv else { continue };
                if done.contains(&(fl.side, fl.at, i)) {
                    continue;
                }
                done.push((fl.side, fl.at, i));
                let (side, slot, i) = (fl.side as usize, fl.at as usize, i as usize);
                let Some(r) = order[side].get(slot).map(|&r| r as usize).filter(|&r| r < rec.sides[side].mons.len()) else { continue };
                let t = &rec.sides[side].mons[r].t;
                let ms = a.state.sides[side].mons[slot].moves[i];
                let want = pp_charged(t, ms.id, ms.max_pp, teams, (side, r));
                c.add(PP_VALUES, 1);
                if want != ms.pp {
                    c.add(PP_VALUE_WRONG, 1);
                    ex("online pressure value".into(), format!("{}: p{} slot {} move {}: built {} rule {}", label, side + 1, slot, i, ms.pp, want));
                }
                let (pa, pb) = (ms.pp as i64, b.state.sides[side].mons[slot].moves[i].pp as i64);
                c.add(PP_RANGE, 1);
                if pb < pa || pb > pa + pp_doubtful(t, ms.id, teams) {
                    c.add(PP_OUT_RANGE, 1);
                    ex("online pressure range".into(), format!("{}: p{} slot {} move {}: online {} offline {} doubtful {}", label, side + 1, slot, i, pa, pb, pp_doubtful(t, ms.id, teams)));
                }
            }
            let all = crate::diff::all_diffs(&a.state, &b.state);
            if all.is_empty() {
                continue;
            }
            // the queue at a replace in the middle of a turn: inside the value bound only the entries of a choice
            // not yet shown differ (counted by field); outside it the queue paths fail
            let bound = if odec.kind == Kind::MidReplace { mid_queue_bound(&rec, oset, &a.state.queue, &b.state.queue, &order) } else { None };
            let all = if let Some(fields) = bound {
                let (q, r): (Vec<_>, Vec<_>) = all.into_iter().partition(|d| d.field.starts_with("queue."));
                c.add(format!("state {}", MID_QUEUE_LATER), q.len());
                for f in fields {
                    c.add(format!("{} field {}", MID_QUEUE_LATER, f), 1);
                }
                r
            } else {
                if odec.kind == Kind::MidReplace {
                    c.add(MID_QUEUE_OTHER, all.iter().filter(|d| d.field.starts_with("queue.")).count());
                }
                all
            };
            let (n_all, first): (usize, Vec<String>) = (all.len(), all.iter().take(4).map(|d| format!("{} at {}", d.field, d.at)).collect());
            let (mut exempt, mut proposed, mut outside) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
            let mid = (odec.kind == Kind::MidReplace).then_some(&b.state);
            let rest = super::state::classify(all, &a.fills, &mut exempt, &mut proposed, &mut outside, mid, &a.state, &b.state);
            // a lock taken as ended is the offline build's fill; where the request kept that lock of ours on, its
            // paths count under the fill's name
            let kept_at = |f: &crate::build::Fill| {
                f.side as usize == seat
                    && oset.sides[seat].at.get(f.at as usize).copied().flatten().map_or(false, |r| oset.sides[seat].mons[r as usize].volatiles.iter().any(|v| v.c == conds::LOCKEDMOVE && kept.contains(&v.ep)))
            };
            let is_lock = |f: &&crate::build::Fill| f.rule == crate::build::LOCK_GONE || f.rule == crate::build::LOCK_STOPPED;
            let (by_kept, locks): (Vec<crate::build::Fill>, Vec<crate::build::Fill>) = b.fills.iter().filter(is_lock).cloned().partition(|f| kept_at(f));
            let mut out2 = BTreeMap::new();
            let mut exempt_kept = BTreeMap::new();
            let rest = super::state::classify(rest, &by_kept, &mut exempt_kept, &mut proposed, &mut out2, mid, &a.state, &b.state);
            if !look.kept_fill.is_empty() {
                let fl: Vec<(&str, u8, u8)> = b.fills.iter().filter(|f| is_lock(f)).map(|f| (f.rule, f.side, f.at)).collect();
                ex("online lock kept on by the request, ended offline by the fill".into(), format!("{}: {:?} paths {}: {:?}; offline lock fills {:?} under the name {:?}", label, look.kept_fill, n_all, first, fl, exempt_kept));
            }
            for (key, n) in exempt_kept {
                c.add(format!("state {} {}", KEPT_FILL, key), n);
            }
            let rest = super::state::classify(rest, &locks, &mut exempt, &mut proposed, &mut out2, mid, &a.state, &b.state);
            for (key, n) in exempt {
                match class_read(&key, read) {
                    Some(cl) => c.add(format!("state {}", cl), n),
                    None => {
                        c.add(STATE_OUTSIDE, n);
                        ex("online state outside".into(), format!("{}: {}", label, key));
                    }
                }
            }
            let ours = format!("p{} ", seat + 1);
            // a lock on in one build only (a later line showed it ended, or still on): the lock alone in the
            // position's list, its count, and the flags it sets
            let lock = format!("{:?}", vec![conds::LOCKEDMOVE]);
            let lock_here = |d: &crate::diff::Diff| d.field == "pos.volatiles" && ((d.a == "[]" && d.b == lock) || (d.a == lock && d.b == "[]"));
            let lock_sides: Vec<String> = rest.iter().filter(|d| lock_here(d)).map(|d| d.at.split(' ').next().unwrap_or("").to_string()).collect();
            let of_lock = |d: &crate::diff::Diff| {
                let side_ok = lock_sides.iter().any(|s| d.at.starts_with(&format!("{} ", s)));
                lock_here(d) || (side_ok && matches!(d.field, "mon.trapped" | "mon.moves.disabled")) || ((d.field == "vol.data" || d.field == "vol.duration") && d.at.ends_with(conds::LOCKEDMOVE.id()))
            };
            let rest: Vec<crate::diff::Diff> = if read.contains_key(LOCK) {
                let (l, r): (Vec<_>, Vec<_>) = rest.into_iter().partition(|d| of_lock(d));
                c.add(format!("state {}", LOCK), l.len());
                if offer.iter().any(|o| o.is_some()) {
                    c.add(format!("state {}", LOCK_OURS), l.iter().filter(|d| d.at.starts_with(&ours)).count());
                }
                r
            } else {
                rest
            };
            // a drawn length to come: the condition on in one build only, and the trap flag it sets
            let only = |d: &crate::diff::Diff, cs: &[cg_engine::sim::data::Cond]| {
                d.field == "pos.volatiles" && cs.iter().any(|&x| {
                    let one = format!("{:?}", vec![x]);
                    (d.a == "[]" && d.b == one) || (d.a == one && d.b == "[]")
                })
            };
            let mut rest = rest;
            if read.contains_key(DRAWN_TURNS) {
                let (l, r): (Vec<_>, Vec<_>) = rest.into_iter().partition(|d| only(d, &[conds::PARTIALLYTRAPPED, conds::CONFUSION]) || d.field == "mon.trapped");
                c.add(format!("state {}", DRAWN_TURNS), l.len());
                rest = r;
            }
            // a flinch to come at a position that does not leave: at a mid-turn replace, its own named exemption
            // where a later flinch line of the turn shows it on the Pokémon standing there; else a failure
            if read.contains_key(FLINCH_LATER) {
                let (l, r): (Vec<_>, Vec<_>) = rest.into_iter().partition(|d| only(d, &[conds::FLINCH]));
                let mirror = [pk[0].mirror, pk[1].mirror];
                let (mid_ok, l): (Vec<_>, Vec<_>) = l.into_iter().partition(|d| flinch_midturn(d, odec.kind, oraw, &look.flinches, lines, odec.at_line, mirror));
                c.add(format!("state {}", FLINCH_MIDTURN), mid_ok.len());
                c.add(FLINCH_PATH_OUT, l.len());
                for d in l.iter().take(3) {
                    ex("online flinch path outside".into(), format!("{}: {} at {}: online {} offline {}", label, d.field, d.at, d.a, d.b));
                }
                rest = r;
            }
            // a PP of a slot the Pressure fill set, outside the fill's bound
            if outside.contains_key(super::state::OUT_PP_BOUND) {
                let filled = |d: &crate::diff::Diff| d.field == "mon.moves.pp" && a.fills.iter().any(|f| f.rule == crate::build::PRESSURE_UNSEEN && f.mv.map_or(false, |i| d.at == format!("p{} slot {} move {}", f.side + 1, f.at, i)));
                let (l, r): (Vec<_>, Vec<_>) = rest.into_iter().partition(|d| filled(d));
                c.add(PP_PATH_OUT, l.len());
                for d in l.iter().take(3) {
                    ex("online pressure path outside".into(), format!("{}: {} at {}: online {} offline {}", label, d.field, d.at, d.a, d.b));
                }
                rest = r;
            }
            // a hidden location a later line settled, under a lock on in one build only: the online value is the
            // location fill (its fill stands at that Pokémon)
            if read.contains_key(TLOC) {
                use crate::build::{TLOC_DRAWN, TLOC_KEPT, TLOC_NOT_SHOWN};
                let filled = |d: &crate::diff::Diff| {
                    d.field == "mon.last_move_tloc" && a.fills.iter().any(|f| [TLOC_NOT_SHOWN, TLOC_DRAWN, TLOC_KEPT].contains(&f.rule) && d.at == format!("p{} slot {}", f.side + 1, f.at))
                };
                let (l, r): (Vec<_>, Vec<_>) = rest.into_iter().partition(|d| filled(d));
                c.add(format!("state {}", TLOC), l.len());
                rest = r;
            }
            let left = rest.len();
            if left > 0 {
                c.add(STATE_OUTSIDE, left);
                for d in rest.iter().take(3) {
                    ex("online state outside".into(), format!("{}: {} at {}: online {} offline {}; record classes {:?}", label, d.field, d.at, d.a, d.b, read));
                }
            }
        }
        if (on.battle.ended, on.battle.winner) != (f.battle.ended, f.battle.winner) {
            c.add(RESULT_DIFFERS, 1);
            ex("online result".into(), format!("{} seat {}", label, seat));
        }
    }
}

/// The section's lines and its must-be-0 total.
pub fn report(c: &OnlineCounts) -> (Vec<String>, usize) {
    report_as(c, "tape")
}

/// The section's lines with `unit` naming what was read whole (a tape, a game).
pub fn report_as(c: &OnlineCounts, unit: &str) -> (Vec<String>, usize) {
    let mut v = Vec::new();
    let g = |k: &str| c.get(k);
    v.push(format!("ONLINE {}s read {} units read (a {} as one seat) {} lines fed {}", unit, g(TAPES), unit, g(UNITS), g(LINES)));
    v.push(format!("ONLINE requests: turn {} end-of-turn replace {} mid-turn replace {}; decisions compared {}", g(REQ_TURN), g(REQ_END), g(REQ_MID), g(DECISIONS)));
    if unit == "tape" {
        // a run in parts is judged on the parts added up
        let met = g(TAPES) >= MIN_TAPES && g(DECISIONS) >= MIN_DECISIONS;
        v.push(format!("ONLINE minimum of a whole run: tapes {} decisions compared {}: {}", MIN_TAPES, MIN_DECISIONS, if met { "met" } else { "below (a part, or not a pass)" }));
    }
    v.push(format!("ONLINE {} {}", CLASS_VALUES, g(CLASS_VALUES)));
    v.push(format!("ONLINE {} {}", RESULT_GIVEN, g(RESULT_GIVEN)));
    let zero = [UNPLACED, REFUSED, OFFLINE_STOPPED, NO_PICKS, MISMATCH, KIND_DIFFERS, COUNT_DIFFERS, DECISION_DIFFERS, RECORD_OUTSIDE, MIRROR_DIFFERS, RESULT_DIFFERS, NOT_APPLICABLE, CLASS_VALUE_WRONG, OUT_OF_RANGE, OVER_DRAWN, BUILD_ERRORS, STATE_OUTSIDE, OWN_SCALE];
    let mut bad = 0;
    for k in zero {
        v.push(format!("ONLINE {} {} (must be 0)", k, g(k)));
        bad += g(k);
    }
    // the tapes show both sides' HP exact; a game written in the in-game form gives theirs as a percent
    if unit == "tape" {
        v.push(format!("ONLINE {} {} (the tapes show exact HP)", THEIR_NOT_PERCENT, g(THEIR_NOT_PERCENT)));
    } else {
        v.push(format!("ONLINE {} {} (must be 0)", THEIR_NOT_PERCENT, g(THEIR_NOT_PERCENT)));
        bad += g(THEIR_NOT_PERCENT);
    }
    v.push(format!("ONLINE records with a look-ahead difference {}; of them not read at their decision {}", g(LOOKAHEAD), g(NOT_READ)));
    v.push("ONLINE classes of the online reading: records that differ, built State paths that differ".into());
    for k in CLASSES.iter().chain(MORE_CLASSES.iter()) {
        v.push(format!("  class {:18} records {:6} paths {:6}", k, g(&format!("record {}", k)), g(&format!("state {}", k))));
    }
    // inside the value bound: the fields of entries of a choice not yet shown
    let mq = g(&format!("state {}", MID_QUEUE_LATER));
    v.push(format!("  class {} (value bound) records {} paths {}", MID_QUEUE_LATER, g(&format!("record {}", MID_QUEUE_LATER)), mq));
    let prefix = format!("{} field ", MID_QUEUE_LATER);
    for (k, n) in c.n.iter().filter_map(|(k, n)| Some((k.strip_prefix(&prefix)?, n))) {
        v.push(format!("    entries of a choice not yet shown, field {} {}", k, n));
    }
    v.push(format!("  outside the bound (in the failures): {} {}", MID_QUEUE_OTHER, g(MID_QUEUE_OTHER)));
    v.push("ONLINE checks of the classes (each must be 0):".into());
    let checks: [(&str, Option<&str>); 8] = [
        (ORDER_ALL_SEEN, None),
        (ORDER_RELATIVE, None),
        (ORDER_FIELD, None),
        (FLINCH_VALUE_WRONG, Some(FLINCH_VALUES)),
        (FLINCH_UNEXPLAINED, Some(FLINCH_RANGE)),
        (FLINCH_PATH_OUT, None),
        (PP_VALUE_WRONG, Some(PP_VALUES)),
        (PP_OUT_RANGE, Some(PP_RANGE)),
    ];
    for (k, of) in checks.iter().chain([(PP_PATH_OUT, None)].iter()) {
        match of {
            Some(n) => v.push(format!("  {} {} of {} (must be 0)", k, g(k), g(n))),
            None => v.push(format!("  {} {} (must be 0)", k, g(k))),
        }
        bad += g(k);
        if *k == FLINCH_PATH_OUT {
            v.push(format!("  {} (exempt by name: the flinch volatile of a Pokémon that stays on the field at a replace in the middle of a turn, its later flinch line of the turn shown): paths {}", FLINCH_MIDTURN, g(&format!("state {}", FLINCH_MIDTURN))));
        }
    }
    v.push("ONLINE look-ahead storage, masked in the record comparison: records holding it, built State paths from it".into());
    for k in STORAGE {
        let (r, p) = (g(&format!("record {}", k)), g(&format!("state {}", k)));
        v.push(format!("  {} records {} paths {} (paths must be 0)", k, r, p));
        bad += p;
    }
    let (lr, lp) = (g(&format!("record {}", LOCK_OURS)), g(&format!("state {}", LOCK_OURS)));
    v.push(format!("ONLINE our locks offered as the request shows them: {} {}; {} {}; {} {}", OFFERS, g(OFFERS), OFFER_ENDED, g(OFFER_ENDED), OFFER_NOT_BELIEVED, g(OFFER_NOT_BELIEVED)));
    v.push(format!("  {} {} (must be 0)", OFFER_UNCONFIRMED, g(OFFER_UNCONFIRMED)));
    v.push(format!("  {} {} (must be 0)", OFFER_OTHER, g(OFFER_OTHER)));
    v.push(format!("  {} {}", LOCK_AGREE, g(LOCK_AGREE)));
    v.push(format!("  {} {}", OFFER_KEPT, g(OFFER_KEPT)));
    // the entries and the paths, under the name of the offline fill they fall in
    for rule in [crate::build::LOCK_STOPPED, crate::build::LOCK_GONE] {
        let t = crate::build::fill_text(rule);
        v.push(format!("  lock entries of ours the request shows on that the offline record ended under its own fill: {} records {}", t, g(&format!("record {} {}", KEPT_FILL, t))));
    }
    let prefix = format!("state {} ", KEPT_FILL);
    for (k, n) in c.n.iter().filter_map(|(k, n)| Some((k.strip_prefix(&prefix)?, n))) {
        v.push(format!("    their built State paths: {} paths {}", k, n));
    }
    v.push(format!("  class lock on our side where an offer was given: records {} paths {} (must be 0)", lr, lp));
    let prefix = format!("{} entry: ", LOCK_OURS);
    for (k, n) in c.n.iter().filter_map(|(k, n)| Some((k.strip_prefix(&prefix)?, n))) {
        v.push(format!("    of the lock entries: {} {}", k, n));
    }
    bad += g(OFFER_UNCONFIRMED) + g(OFFER_OTHER) + lr + lp;
    v.push("ONLINE cases that must occur (each at least 1):".into());
    for k in ROWS {
        let n = g(k);
        // on engine games a Revival Blessing replace can occur only where a team holds the move
        if unit != "tape" && k == ROW_REVIVAL && g(REVIVAL_TEAMS) == 0 {
            v.push(format!("  {} {} (no team of the file holds the move: a case of the tapes only)", k, n));
            continue;
        }
        v.push(format!("  {} {}{}", k, n, if n == 0 { " (below 1)" } else { "" }));
        bad += (n == 0) as usize;
    }
    v.push(format!("ONLINE failures {} (must be 0)", bad));
    (v, bad)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_shows_a_lock_as_one_entry_with_no_pp_and_struggle_as_none() {
        let req = Json::parse(
            r#"{"p1":{"active":[{"moves":[{"move":"Outrage","id":"outrage"}],"trapped":true},{"moves":[{"move":"Protect","id":"protect","pp":10,"maxpp":10,"target":"self","disabled":false}]}]},
                "p2":{"active":[{"moves":[{"move":"Struggle","id":"struggle","target":"randomNormal","disabled":false}]},{"moves":[]}]}}"#,
        )
        .unwrap();
        assert_eq!(request_offers(&req), [[Some(true), Some(false)], [Some(false), None]]);
        assert_eq!(request_offers(&Json::parse("{}").unwrap()), [[None; 2]; 2]);
    }

    #[test]
    fn a_flinch_is_explained_only_by_its_own_flinch_line_before_the_next_turn() {
        let lines: Vec<Line> = ["|", "|cant|p2a: Sinistcha|flinch", "|cant|p2b: Incineroar|par", "|upkeep", "|turn|3", "|cant|p2b: Incineroar|flinch"].iter().map(|x| parse(x).unwrap()).collect();
        // Sinistcha (roster 1) at a, Incineroar (roster 0) at b
        let at = [Some(1), Some(0)];
        assert!(flinch_shown(&lines, 0, (1, 1), at, false));
        assert!(!flinch_shown(&lines, 0, (1, 0), at, false));
        assert!(!flinch_shown(&lines, 2, (1, 1), at, false));
        // the side read mirrored: the line's a is the record's b
        assert!(flinch_shown(&lines, 0, (1, 0), at, true));
    }

    #[test]
    fn a_flinch_path_at_a_mid_turn_replace_is_exempt_only_with_its_later_flinch_line() {
        let with = ["|", "|cant|p2a: Sinistcha|flinch", "|upkeep", "|turn|3"];
        let without = ["|", "|cant|p2a: Sinistcha|par", "|upkeep", "|turn|3"];
        let lines = |x: &[&str]| -> Vec<Line> { x.iter().map(|l| parse(l).unwrap()).collect() };
        let mut oraw = DBattle::default();
        for s in 0..2 {
            oraw.sides[s].mons = vec![Default::default(), Default::default()];
        }
        // Sinistcha (roster 1) at a, Incineroar (roster 0) at b
        oraw.sides[1].at = [Some(1), Some(0)];
        oraw.turn = 2;
        let d = crate::diff::Diff { field: "pos.volatiles", at: "p2 pos a".into(), a: "[]".into(), b: format!("{:?}", [conds::FLINCH]) };
        let this_turn = [((1u8, 1u8), 2u32)];
        assert!(flinch_midturn(&d, Kind::MidReplace, &oraw, &this_turn, &lines(&with), 0, [false; 2]));
        // no later flinch line, a decision of another kind, a flinch of another turn or Pokémon
        assert!(!flinch_midturn(&d, Kind::MidReplace, &oraw, &this_turn, &lines(&without), 0, [false; 2]));
        assert!(!flinch_midturn(&d, Kind::Turn, &oraw, &this_turn, &lines(&with), 0, [false; 2]));
        assert!(!flinch_midturn(&d, Kind::MidReplace, &oraw, &[((1, 1), 1)], &lines(&with), 0, [false; 2]));
        assert!(!flinch_midturn(&d, Kind::MidReplace, &oraw, &[((1, 0), 2)], &lines(&with), 0, [false; 2]));
        // the flinch line before the decision's line, or only in the next turn: absent, the path fails
        assert!(!flinch_midturn(&d, Kind::MidReplace, &oraw, &this_turn, &lines(&with), 2, [false; 2]));
        let next_turn = ["|", "|upkeep", "|turn|3", "|cant|p2a: Sinistcha|flinch"];
        assert!(!flinch_midturn(&d, Kind::MidReplace, &oraw, &this_turn, &lines(&next_turn), 0, [false; 2]));
        // the flinch line names the other position
        let other = ["|", "|cant|p2b: Incineroar|flinch", "|upkeep", "|turn|3"];
        assert!(!flinch_midturn(&d, Kind::MidReplace, &oraw, &this_turn, &lines(&other), 0, [false; 2]));
    }

    /// A record at a replace in the middle of a turn whose own queue holds `acts` (Pokémon, choice).
    fn queued(acts: &[((u8, u8), crate::follow::Choice)]) -> DBattle {
        let mut r = DBattle::default();
        r.t.mid_id = Some(3);
        let q = acts.iter().map(|&(m, choice)| track::MidAct { m, pos: m.1, choice, acted: false, quick: false, at: [[Some(0), Some(1)]; 2] }).collect();
        r.t.mid_queues.push((3, q));
        r
    }

    #[test]
    fn the_online_queue_is_the_offline_one_less_what_later_lines_show_and_nothing_else() {
        use crate::follow::{Aim, Choice};
        let mv = |n: &str| Choice::Move { mv: crate::follow::move_named(n).unwrap(), aim: Aim::At(1), mega: false };
        let unknown = Choice::AnyMove { mega: Some(false) };
        let off = queued(&[((1, 1), mv("Knock Off")), ((0, 1), mv("Protect"))]);
        // the same Pokémon, in another order, each choice unknown or the offline one
        assert!(mid_queue_later(&queued(&[((0, 1), mv("Protect")), ((1, 1), unknown)]), &off));
        assert!(mid_queue_later(&queued(&[((1, 1), unknown), ((0, 1), unknown)]), &off));
        // another Pokémon queued, one missing or one more
        assert!(!mid_queue_later(&queued(&[((1, 0), unknown), ((0, 1), unknown)]), &off));
        assert!(!mid_queue_later(&queued(&[((1, 1), unknown)]), &off));
        assert!(!mid_queue_later(&queued(&[((1, 1), unknown), ((0, 1), unknown), ((1, 0), unknown)]), &off));
        // a known choice that is not the offline one
        assert!(!mid_queue_later(&queued(&[((1, 1), unknown), ((0, 1), mv("Earthquake"))]), &off));
        // no queue of its own on either side
        assert!(!mid_queue_later(&DBattle::default(), &off));
    }

    /// Picks with each roster member at its own slot, and a queue of move entries (side, slot, move, speed).
    fn bound_case(q: &[(u8, u8, &str, i32)]) -> ([[u8; BROUGHT]; 2], Queue) {
        let mut picks = [[0u8; BROUGHT]; 2];
        for s in 0..2 {
            for i in 0..BROUGHT {
                picks[s][i] = i as u8;
            }
        }
        let mut out = Queue::default();
        for &(side, slot, mv, speed) in q {
            out.push(Action { kind: cg_engine::sim::state::ActionKind::Move, side, slot, mv: crate::follow::move_named(mv).unwrap(), speed, ..Default::default() });
        }
        (picks, out)
    }

    #[test]
    fn the_queue_bound_exempts_only_the_fields_of_a_choice_not_yet_shown() {
        use crate::follow::{Aim, Choice};
        let mv = |n: &str| Choice::Move { mv: crate::follow::move_named(n).unwrap(), aim: Aim::At(1), mega: false };
        let unknown = Choice::AnyMove { mega: Some(false) };
        let off = queued(&[((1, 1), mv("Knock Off")), ((0, 1), mv("Protect"))]);
        let on = queued(&[((1, 1), unknown), ((0, 1), mv("Protect"))]);
        let (picks, qb) = bound_case(&[(0, 1, "Protect", 90), (1, 1, "Knock Off", 50)]);
        // the hidden choice's move and speed differ, and it now sorts first: its fields only
        let (_, qa) = bound_case(&[(1, 1, "Iron Head", 120), (0, 1, "Protect", 90)]);
        assert_eq!(mid_queue_bound(&on, &off, &qa, &qb, &picks), Some(vec!["queue.speed", "queue.mv"]));
    }

    #[test]
    fn the_queue_bound_fails_where_the_queued_pokemon_differ() {
        use crate::follow::{Aim, Choice};
        let mv = |n: &str| Choice::Move { mv: crate::follow::move_named(n).unwrap(), aim: Aim::At(1), mega: false };
        let unknown = Choice::AnyMove { mega: Some(false) };
        let off = queued(&[((1, 1), mv("Knock Off")), ((0, 1), mv("Protect"))]);
        let on = queued(&[((1, 1), unknown), ((0, 1), mv("Protect"))]);
        let (picks, qb) = bound_case(&[(0, 1, "Protect", 90), (1, 1, "Knock Off", 50)]);
        // the built queue holds another Pokémon than the offline one
        let (_, qa) = bound_case(&[(0, 1, "Protect", 90), (1, 0, "Knock Off", 50)]);
        assert_eq!(mid_queue_bound(&on, &off, &qa, &qb, &picks), None);
        // the records queue other Pokémon
        let on2 = queued(&[((1, 0), unknown), ((0, 1), mv("Protect"))]);
        assert_eq!(mid_queue_bound(&on2, &off, &qb, &qb, &picks), None);
    }

    #[test]
    fn the_queue_bound_fails_where_a_shown_choice_differs() {
        use crate::follow::{Aim, Choice};
        let mv = |n: &str| Choice::Move { mv: crate::follow::move_named(n).unwrap(), aim: Aim::At(1), mega: false };
        let unknown = Choice::AnyMove { mega: Some(false) };
        let off = queued(&[((1, 1), mv("Knock Off")), ((0, 1), mv("Protect"))]);
        let on = queued(&[((1, 1), unknown), ((0, 1), mv("Protect"))]);
        let (picks, qb) = bound_case(&[(0, 1, "Protect", 90), (1, 1, "Knock Off", 50)]);
        // the shown choice's entry has another speed
        let (_, qa) = bound_case(&[(0, 1, "Protect", 80), (1, 1, "Knock Off", 50)]);
        assert_eq!(mid_queue_bound(&on, &off, &qa, &qb, &picks), None);
        // the shown choice's entry has another priority
        let (_, mut qa) = bound_case(&[(0, 1, "Protect", 90), (1, 1, "Knock Off", 50)]);
        qa.list[0].priority = 40;
        assert_eq!(mid_queue_bound(&on, &off, &qa, &qb, &picks), None);
        // two shown choices in another order
        let both = queued(&[((1, 1), mv("Knock Off")), ((0, 1), mv("Protect"))]);
        let (_, qa) = bound_case(&[(1, 1, "Knock Off", 50), (0, 1, "Protect", 90)]);
        assert_eq!(mid_queue_bound(&both, &off, &qa, &qb, &picks), None);
        // the record's shown choice differs
        let on3 = queued(&[((1, 1), unknown), ((0, 1), mv("Earthquake"))]);
        assert_eq!(mid_queue_bound(&on3, &off, &qb, &qb, &picks), None);
    }

    /// A record with our roster member 0 at position a holding `v`; the offline one after the look-ahead with
    /// `drawn` added.
    fn with_vol(v: crate::follow::VolRecord, drawn: &[(u32, i8, bool)]) -> (DBattle, DBattle) {
        let mut raw = DBattle::default();
        for s in 0..2 {
            raw.sides[s].mons = vec![Default::default(), Default::default()];
            raw.sides[s].at = [Some(0), Some(1)];
        }
        raw.sides[0].mons[0].volatiles.push(v);
        let mut set = raw.clone();
        set.t.drawn.extend_from_slice(drawn);
        (raw, set)
    }

    fn rampage(n: i8, ep: u32) -> crate::follow::VolRecord {
        crate::follow::VolRecord { c: conds::LOCKEDMOVE, n, lo: 2, ep, ..Default::default() }
    }

    #[test]
    fn a_lock_of_ours_the_request_and_both_records_hold_on_is_a_drawn_length() {
        // one use seen; both records hold it on for a third use; the request shows it on
        let (raw, set) = with_vol(rampage(1, 7), &[(7, 3, false)]);
        let l = lookahead(&raw, &set, 0, [Some(true), None]);
        assert_eq!((l.read.get(DRAWN_TURNS), l.read.get(LOCK)), (Some(&1), None));
        assert_eq!((l.lock_agree, l.lock_ours, l.oor, l.over), (1, 0, 0, 0));
        // the request shows it ended: still a lock record of ours, not a drawn length
        let l = lookahead(&raw, &set, 0, [Some(false), None]);
        assert_eq!((l.read.get(DRAWN_TURNS), l.read.get(LOCK)), (None, Some(&1)));
        assert_eq!((l.lock_agree, l.lock_ours), (0, 1));
        assert_eq!(l.lock_kinds, vec!["request ended online on offline on".to_string()]);
        // no offer at that position: a lock record, not ours
        let l = lookahead(&raw, &set, 0, [None, Some(true)]);
        assert_eq!((l.read.get(LOCK), l.lock_agree, l.lock_ours), (Some(&1), 0, 0));
    }

    #[test]
    fn an_offline_drawn_length_above_the_longest_draw_is_counted() {
        let (raw, set) = with_vol(rampage(1, 7), &[(7, 4, false)]);
        assert_eq!(lookahead(&raw, &set, 0, [Some(true), None]).over, 1);
        assert_eq!(lookahead(&raw, &set, 0, [None; 2]).over, 1);
        let conf = |d: i8| {
            let (raw, set) = with_vol(crate::follow::VolRecord { c: conds::CONFUSION, n: 1, lo: 2, ep: 8, ..Default::default() }, &[(8, d, false)]);
            let l = lookahead(&raw, &set, 0, [None; 2]);
            (l.read.get(DRAWN_TURNS).copied(), l.over)
        };
        assert_eq!(conf(5), (Some(1), 0));
        assert_eq!(conf(6), (Some(1), 1));
    }

    #[test]
    fn storage_of_later_volatiles_wakes_and_locations_is_named_and_taken_out() {
        // a drawn length of a volatile the record does not hold
        let (raw, mut set) = with_vol(rampage(1, 7), &[(99, 2, true)]);
        set.t.lock_open.push((99, track::LOCK_GONE_FIRST));
        let l = lookahead(&raw, &set, 0, [None; 2]);
        assert_eq!((l.read.get(DRAWN_OTHER), l.read.len()), (Some(&2), 1));
        assert_eq!(strip_storage(&set, &raw, DRAWN_OTHER), raw);
        // a charging move's location settled by the line that fired it is read: a hidden location
        let two = crate::follow::VolRecord { c: conds::TWOTURNMOVE, ep: 9, ..Default::default() };
        let (raw, set) = with_vol(two, &[(9, 1, false)]);
        let l = lookahead(&raw, &set, 0, [None; 2]);
        assert_eq!((l.read.get(TLOC), l.read.get(DRAWN_OTHER), l.oor), (Some(&1), None, 0));
        assert_eq!(strip_storage(&set, &raw, DRAWN_OTHER), set);
        // a wake of a later sleep and a location settled for a later move
        let (raw, mut set) = with_vol(rampage(1, 7), &[]);
        set.sides[1].mons[0].t.wakes.push((5, vec![]));
        set.sides[1].mons[0].t.tloc_settled.push((6, 1));
        let l = lookahead(&raw, &set, 0, [None; 2]);
        assert_eq!((l.read.get(WAKE_OTHER), l.read.get(TLOC_OTHER), l.read.len()), (Some(&1), Some(&1), 2));
        assert_eq!(strip_storage(&strip_storage(&set, &raw, WAKE_OTHER), &raw, TLOC_OTHER), raw);
        assert_ne!(strip_storage(&set, &raw, WAKE_OTHER), raw);
    }

    #[test]
    fn a_flinch_or_pressure_path_counts_in_its_class_only_where_the_record_reads_it() {
        let flinch = super::super::state::EXEMPT_FLINCH_LEAVING;
        let pressure = crate::build::fill_text(crate::build::PRESSURE_UNSEEN);
        let none = BTreeMap::new();
        assert_eq!((class_read(flinch, &none), class_read(pressure, &none)), (None, None));
        let read: BTreeMap<&'static str, usize> = [(FLINCH_LATER, 1), (PP_LATER, 1)].into_iter().collect();
        assert_eq!((class_read(flinch, &read), class_read(pressure, &read)), (Some(FLINCH_LATER), Some(PP_LATER)));
        // the other classes as before
        assert_eq!(class_read(crate::build::fill_text(crate::build::SLEEP_LEAST), &none), Some(SLEEP_TURNS));
    }
}
