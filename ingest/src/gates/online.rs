//! The online reading checked on the tapes: every followed tape is fed line by line to `Follower::online` as
//! each seat, with a request at every point the offline reader gives, and the record of every decision is
//! compared with the offline reader's (read whole, with each side's picks and mirror from the true picks).
//!
//! The online record must equal the offline record as it stood at its decision, before the offline look-ahead,
//! field by field (their side's party order apart, below). What the look-ahead adds is sorted into classes by
//! the field it fills (how a sleep ended, a drawn length, a hidden target location a later line settled, a lock
//! that ended with no line), each counted where the decision's record reads it, with its range checked; both
//! records are built with the true sheets and every differing path must be covered by its class's fill.

use super::follower::Example;
use super::TapeIn;
use crate::build::build;
use crate::follow::online::{request_points, OnlineSide, OpenError, UNSEEN};
use crate::follow::{track, DBattle, Decision, Follower, Kind, Step, Stop, Why, BROUGHT};
use crate::line::{parse, Line};
use crate::picks;
use cg_engine::sim::data::{conds, Status, NO_OVERRIDES};
use cg_engine::sim::state::Winner;
use std::collections::BTreeMap;

/// The look-ahead classes of the online reading, and what they fill.
pub const SLEEP_TURNS: &str = "sleep_turns";
pub const DRAWN_TURNS: &str = "drawn_turns";
pub const TLOC: &str = "tloc";
pub const LOCK: &str = "lock";
/// Look-ahead fields of the offline reader with no class of the online reading (still counted as differences).
pub const FLINCH_LATER: &str = "flinch shown later in the turn";
pub const PP_LATER: &str = "Pressure charges settled by later uses";
pub const CLASSES: [&str; 4] = [SLEEP_TURNS, DRAWN_TURNS, TLOC, LOCK];
/// The same fields holding entries the decision does not read (a flinch of a later turn, a later use's charge
/// with no doubt at the decision): the record still differs.
pub const FLINCH_OTHER: &str = "flinch shown later, entries of another turn";
pub const PP_OTHER: &str = "Pressure charges settled by later uses, entries with no doubt at the decision";
pub const UNCLASSED: [&str; 4] = [FLINCH_LATER, PP_LATER, FLINCH_OTHER, PP_OTHER];

/// Counts by name (merged by adding).
#[derive(Clone, Debug, Default)]
pub struct OnlineCounts {
    pub n: BTreeMap<String, usize>,
}

impl OnlineCounts {
    pub fn merge(&mut self, o: OnlineCounts) {
        for (k, v) in o.n {
            *self.n.entry(k).or_default() += v;
        }
    }
    pub fn get(&self, k: &str) -> usize {
        self.n.get(k).copied().unwrap_or(0)
    }
    fn add(&mut self, k: impl Into<String>, v: usize) {
        *self.n.entry(k.into()).or_default() += v;
    }
}

/// The fewest tapes and seat decisions a whole run on the tapes reads.
pub const MIN_TAPES: usize = 1_900;
pub const MIN_DECISIONS: usize = 50_000;

// count names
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
pub const ROWS: [&str; 6] = [REQ_BEFORE_BLANK, REQ_AFTER_BLANK, ROW_THEIRS_THEN_TURN, ROW_BOTH, ROW_REVIVAL, ROW_MID];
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
pub const BUILD_ERRORS: &str = "build errors";
pub const STATE_OUTSIDE: &str = "built State paths differing outside the classes";
pub const RESULT_GIVEN: &str = "reads whose result line was given to the end of the reading, not fed";
pub const OWN_SCALE: &str = "lines showing our HP on another scale than first shown";
pub const THEIR_NOT_PERCENT: &str = "lines showing their HP out of a maximum other than 100";
pub const ORDER_UNSEEN: &str = "their party order while a member of theirs is unseen";
pub const ORDER_SEEN: &str = "their party order differing with all four seen, at the positions on the field, or among the members seen";
pub const NOT_READ: &str = "records whose look-ahead differences are not read at the decision";
pub const LOOKAHEAD: &str = "records with a look-ahead difference";

/// The class (or unclassed name) of a State path's exemption key, as the state section names it.
fn class_of(key: &str) -> Option<&'static str> {
    use crate::build::*;
    let tl = [TLOC_NOT_SHOWN, TLOC_DRAWN, TLOC_KEPT, COMMANDING_DRAW, TWO_TURN_HIDDEN, RANDOM_LOCK, RECHARGE_LOCK];
    if key == fill_text(SLEEP_LEAST) {
        Some(SLEEP_TURNS)
    } else if key == fill_text(DRAWN_LEAST) {
        Some(DRAWN_TURNS)
    } else if tl.iter().any(|r| key == fill_text(r)) {
        Some(TLOC)
    } else if key == fill_text(LOCK_GONE) || key == fill_text(LOCK_STOPPED) {
        Some(LOCK)
    } else if key == fill_text(PRESSURE_UNSEEN) {
        Some(PP_LATER)
    } else if key == super::state::EXEMPT_FLINCH_LEAVING {
        Some(FLINCH_LATER)
    } else {
        None
    }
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

/// Their party order of the online record set to the offline one (in the record and in every record it holds:
/// turn-start records and speed snapshots); `Some(all seen)` when it differed.
fn mask_order(on: &mut DBattle, off: &DBattle, th: usize) -> Option<bool> {
    let mut differed = None;
    mask_into(on, off, th, &mut differed);
    differed
}

fn mask_into(x: &mut DBattle, y: &DBattle, th: usize, differed: &mut Option<bool>) {
    use std::sync::Arc;
    if x.sides[th].t.order != y.sides[th].t.order {
        let (a, b) = (&x.sides[th].t.order, &y.sides[th].t.order);
        let all = !a.contains(&UNSEEN);
        // the Pokémon on the field stand first in both, and the members seen stand in the same order
        let field = a.get(..2) == b.get(..2);
        let seen: Vec<u8> = a.iter().copied().filter(|&r| r != UNSEEN).collect();
        let kept: Vec<u8> = b.iter().copied().filter(|r| seen.contains(r)).collect();
        *differed = Some(differed.unwrap_or(false) || all || !field || seen != kept);
        x.sides[th].t.order = y.sides[th].t.order.clone();
    }
    let mut nested = |a: &mut Option<Arc<DBattle>>, b: &Option<Arc<DBattle>>| {
        if let (Some(a), Some(b)) = (a.as_mut(), b.as_ref()) {
            if **a != **b {
                mask_into(Arc::make_mut(a), b, th, differed);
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
            mask_into(Arc::make_mut(&mut a.1), &b.1, th, differed);
        }
    }
}

/// The look-ahead differences of one decision's record (offline, before and after the look-ahead), by class:
/// (read at the decision, not applicable, out of range); and whether any field differed at all.
fn lookahead(raw: &DBattle, set: &DBattle) -> (BTreeMap<&'static str, usize>, usize, usize, bool) {
    let mut read: BTreeMap<&'static str, usize> = BTreeMap::new();
    let (mut na, mut oor) = (0, 0);
    let any = raw != set;
    let new = |v: &[(u32, i8, bool)], ep: u32| !v.iter().any(|d| d.0 == ep);
    // volatiles in the record, by their number
    let vols: Vec<&crate::follow::VolRecord> = raw.sides.iter().flat_map(|s| s.mons.iter().flat_map(|m| m.volatiles.iter())).collect();
    for d in &set.t.drawn {
        if !new(&raw.t.drawn, d.0) {
            continue;
        }
        match vols.iter().find(|v| v.ep == d.0 && crate::build::DRAWN.contains(&v.c)) {
            // a lock's length: whether it is still on, which a later line settles (it may have ended with no
            // line); never below the uses seen
            Some(v) if v.c == conds::LOCKEDMOVE => {
                *read.entry(LOCK).or_default() += 1;
                if d.1 < v.n {
                    oor += 1;
                }
            }
            // the drawn number is never below the smallest the lines so far had not ruled out
            Some(v) => {
                *read.entry(DRAWN_TURNS).or_default() += 1;
                if track::least_of(v).map_or(true, |least| d.1 < least) {
                    oor += 1;
                }
            }
            None => {}
        }
    }
    for x in &set.t.lock_open {
        if raw.t.lock_open.iter().any(|y| y.0 == x.0) {
            continue;
        }
        if vols.iter().any(|v| v.ep == x.0 && v.c == conds::LOCKEDMOVE) {
            *read.entry(LOCK).or_default() += 1;
        }
    }
    for x in &set.t.flinched {
        if !raw.t.flinched.contains(x) {
            *read.entry(if x.1 == raw.turn { FLINCH_LATER } else { FLINCH_OTHER }).or_default() += 1;
        }
    }
    for s in 0..2 {
        for (m, n) in raw.sides[s].mons.iter().zip(&set.sides[s].mons) {
            let (t, u) = (&m.t, &n.t);
            let asleep = m.status == Status::Slp || (m.status == Status::None && t.faint_time == Status::Slp);
            for w in &u.wakes {
                if t.wakes.iter().any(|x| x.0 == w.0) || w.0 != t.sleep_ep {
                    continue;
                }
                if !asleep {
                    na += 1;
                } else {
                    *read.entry(SLEEP_TURNS).or_default() += 1;
                }
            }
            for x in &u.tloc_settled {
                if t.tloc_settled.iter().any(|y| y.0 == x.0) || x.0 != t.tloc_ep {
                    continue;
                }
                if t.tloc_unknown.is_none() && t.tloc_watch.abs.is_empty() {
                    na += 1;
                } else {
                    *read.entry(TLOC).or_default() += 1;
                    // a location: a foe's (+1, +2) or the own side's (-1, -2)
                    if x.1 == 0 || x.1.abs() > 2 {
                        oor += 1;
                    }
                }
            }
            // a use with a hidden target that may have been the ally, whose Pressure point a later use of the same
            // move can give back
            let ally = track::AbNow::Is(cg_engine::sim::data::AbilityId::NONE);
            let doubt = t.charges.iter().any(|c| c.restore.is_none() && c.unseen.contains(&ally) && u.charges_later.iter().any(|l| l.mv == c.mv));
            if t.charges_later != u.charges_later {
                *read.entry(if doubt { PP_LATER } else { PP_OTHER }).or_default() += 1;
            }
        }
    }
    // the turn-start records it holds are settled the same way
    for (x, y) in raw.starts.iter().zip(&set.starts) {
        if x.0 == y.0 && *x.1 != *y.1 {
            let (r, n, o, _) = lookahead(&x.1, &y.1);
            for (k, v) in r {
                *read.entry(k).or_default() += v;
            }
            na += n;
            oor += o;
        }
    }
    (read, na, oor, any)
}

/// The class values of a build of the online record, worked out again here from the record's own bounds:
/// sleep turns from the attempts so far (two or more turns, Early Bird counting twice), a drawn length from its
/// lower bound and the uses so far, a hidden target location as the record's fill and a real location. Returns
/// (values checked, values that are not the rule's).
fn class_values(rec: &DBattle, b: &crate::build::Built, picks: &[[u8; BROUGHT]; 2], teams: [&[cg_engine::sim::MonSpec]; 2]) -> (usize, usize) {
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

/// The online reading of one followed tape, as each seat.
pub fn check(t: &TapeIn, c: &mut OnlineCounts, ex: Example) {
    let lines: Vec<Line> = t.logs.iter().flatten().filter_map(|x| parse(x).ok()).collect();
    check_game(t.label, &lines, t.picks, [&t.teams[0], &t.teams[1]], &[0, 1], c, ex);
}

/// The online reading of one game's lines as each seat of `seats`, against the offline reading with the picks
/// as played (`played`: each side's four, the left lead first) and the true sheets.
pub fn check_game(label: &str, lines: &[Line], played: [[u8; BROUGHT]; 2], teams: [&[cg_engine::sim::MonSpec]; 2], seats: &[usize], c: &mut OnlineCounts, ex: Example) {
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
        let mut at: Vec<(usize, Kind, usize)> = Vec::new();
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
            at.push((place, p.kind, p.at_line));
        }
        for w in off.windows(2) {
            let (a, b) = (w[0].0, w[1].0);
            if a.kind != Kind::Turn && a.asked == [seat == 1, seat == 0] && b.kind == Kind::Turn {
                c.add(ROW_THEIRS_THEN_TURN, 1);
            }
        }
        let mut on = Follower::online(OnlineSide { side: seat as u8, brought: played[seat] });
        on.keep_records();
        let mut next = 0;
        let mut stopped = false;
        let mut open_due = |on: &mut Follower, fed: usize, c: &mut OnlineCounts, ex: Example| {
            while let Some(&(place, kind, line)) = at.get(next).filter(|x| x.0 == fed) {
                next += 1;
                match on.open(kind) {
                    Ok(o) if o.kind == kind && o.at_line == line => {}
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
            match mask_order(&mut rec, oraw, th) {
                Some(true) => {
                    c.add(ORDER_SEEN, 1);
                    ex("online their order, all seen or on the field".into(), label.clone());
                }
                Some(false) => c.add(ORDER_UNSEEN, 1),
                None => {}
            }
            if rec != *oraw {
                c.add(RECORD_OUTSIDE, 1);
                let (x, y) = (format!("{:?}", rec), format!("{:?}", oraw));
                let i = x.bytes().zip(y.bytes()).position(|(p, q)| p != q).unwrap_or(0);
                let cut = |s: &str| s.get(i.saturating_sub(120)..(i + 60).min(s.len())).unwrap_or("").to_string();
                ex("online record differs".into(), format!("{}: {}
  online  {}
  offline {}", label, first_field(&rec, oraw), cut(&x), cut(&y)));
                continue;
            }
            let (read, na, oor, any) = lookahead(oraw, oset);
            if !any {
                continue;
            }
            c.add(LOOKAHEAD, 1);
            if read.keys().all(|k| *k == FLINCH_OTHER || *k == PP_OTHER) {
                c.add(NOT_READ, 1);
            }
            for (k, n) in &read {
                c.add(format!("record {}", k), (*n > 0) as usize);
            }
            c.add(NOT_APPLICABLE, na);
            c.add(OUT_OF_RANGE, oor);
            if na + oor > 0 {
                ex("online class check".into(), format!("{}: not applicable {} out of range {} read {:?} drawn online {:?} offline {:?}", label, na, oor, read, oraw.t.drawn, oset.t.drawn));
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
            let (n, wrong) = class_values(&rec, &a, &order, teams);
            c.add(CLASS_VALUES, n);
            c.add(CLASS_VALUE_WRONG, wrong);
            if wrong > 0 {
                ex("online class value".into(), format!("{}: {} of {} values not the rule's", label, wrong, n));
            }
            let all = crate::diff::all_diffs(&a.state, &b.state);
            if all.is_empty() {
                continue;
            }
            let (mut exempt, mut proposed, mut outside) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
            let mid = (odec.kind == Kind::MidReplace).then_some(&b.state);
            let rest = super::state::classify(all, &a.fills, &mut exempt, &mut proposed, &mut outside, mid, &a.state, &b.state);
            // a lock taken as ended is the offline build's fill
            let locks: Vec<crate::build::Fill> = b.fills.iter().filter(|f| f.rule == crate::build::LOCK_GONE || f.rule == crate::build::LOCK_STOPPED).cloned().collect();
            let mut out2 = BTreeMap::new();
            let rest = super::state::classify(rest, &locks, &mut exempt, &mut proposed, &mut out2, mid, &a.state, &b.state);
            for (key, n) in exempt {
                match class_of(&key) {
                    Some(cl) => c.add(format!("state {}", cl), n),
                    None => {
                        c.add(STATE_OUTSIDE, n);
                        ex("online state outside".into(), format!("{}: {}", label, key));
                    }
                }
            }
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
                r
            } else {
                rest
            };
            // a drawn length or a flinch to come: the condition on in one build only, and the trap flag it sets
            let only = |d: &crate::diff::Diff, cs: &[cg_engine::sim::data::Cond]| {
                d.field == "pos.volatiles" && cs.iter().any(|&x| {
                    let one = format!("{:?}", vec![x]);
                    (d.a == "[]" && d.b == one) || (d.a == one && d.b == "[]")
                })
            };
            let mut rest = rest;
            for (cl, cs, flag) in [(DRAWN_TURNS, vec![conds::PARTIALLYTRAPPED, conds::CONFUSION], true), (FLINCH_LATER, vec![conds::FLINCH], false)] {
                if read.contains_key(cl) {
                    let (l, r): (Vec<_>, Vec<_>) = rest.into_iter().partition(|d| only(d, &cs) || (flag && d.field == "mon.trapped"));
                    c.add(format!("state {}", cl), l.len());
                    rest = r;
                }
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
    let zero = [UNPLACED, REFUSED, OFFLINE_STOPPED, NO_PICKS, MISMATCH, KIND_DIFFERS, COUNT_DIFFERS, DECISION_DIFFERS, RECORD_OUTSIDE, MIRROR_DIFFERS, RESULT_DIFFERS, NOT_APPLICABLE, CLASS_VALUE_WRONG, OUT_OF_RANGE, BUILD_ERRORS, STATE_OUTSIDE, ORDER_SEEN, OWN_SCALE];
    let mut bad = 0;
    for k in zero {
        v.push(format!("ONLINE {} {} (must be 0)", k, g(k)));
        bad += g(k);
    }
    // the tapes show both sides' HP exact; a game written as the phone shows it gives theirs as a percent
    if unit == "tape" {
        v.push(format!("ONLINE {} {} (the tapes show exact HP)", THEIR_NOT_PERCENT, g(THEIR_NOT_PERCENT)));
    } else {
        v.push(format!("ONLINE {} {} (must be 0)", THEIR_NOT_PERCENT, g(THEIR_NOT_PERCENT)));
        bad += g(THEIR_NOT_PERCENT);
    }
    v.push(format!("ONLINE records with a look-ahead difference {}; of them not read at their decision {}", g(LOOKAHEAD), g(NOT_READ)));
    v.push("ONLINE classes of the online reading: records that differ, built State paths that differ".into());
    for k in CLASSES {
        v.push(format!("  class {:14} records {:6} paths {:6}", k, g(&format!("record {}", k)), g(&format!("state {}", k))));
    }
    v.push("ONLINE differences with no class of the online reading (look-ahead fields, their members bound late; still counted):".into());
    for k in UNCLASSED {
        let (r, p) = (g(&format!("record {}", k)), g(&format!("state {}", k)));
        v.push(format!("  {} records {} paths {} (must be 0)", k, r, p));
        bad += r + p;
    }
    // compared after it is set to the offline order (the members not seen are not known online)
    v.push(format!("  {} records {} (must be 0)", ORDER_UNSEEN, g(ORDER_UNSEEN)));
    bad += g(ORDER_UNSEEN);
    v.push("ONLINE cases that must occur (each at least 1):".into());
    for k in ROWS {
        let n = g(k);
        v.push(format!("  {} {}{}", k, n, if n == 0 { " (below 1)" } else { "" }));
        bad += (n == 0) as usize;
    }
    v.push(format!("ONLINE failures {} (must be 0)", bad));
    (v, bad)
}
