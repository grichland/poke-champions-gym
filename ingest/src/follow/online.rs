//! The online reading: lines fed one at a time as the game shows them, a request opened now and then, and the
//! record of each decision read when it is asked. Nothing waits for later lines: what the offline reader takes
//! from them (how a sleep ended, a drawn length, a hidden target location a later line shows, a lock that ended
//! with no line) is left out of the record, and the builder takes its fills there.
//!
//! Our four are given as played. Their members are bound to brought slots as they come out; their leads are
//! bound in roster order once both are seen, and the lines read until then are read again with their side
//! mirrored when the leads stood against roster order, so that the record is in the game's orientation from
//! the first decision on.

use super::*;

/// A brought slot of theirs whose member has not come out yet.
pub const UNSEEN: u8 = u8::MAX;

/// The locks other than a rampage that hold a Pokémon to one action (a recharge, a charging move, Uproar).
const LOCKS: [Cond; 3] = [conds::MUSTRECHARGE, conds::TWOTURNMOVE, conds::UPROAR];

/// Our side of an online reading: the side (0 for `p1`) and the four brought as played (the Pokémon at the
/// left lead position first, then the right, then the other two in any order), roster indexes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OnlineSide {
    pub side: u8,
    pub brought: [u8; BROUGHT],
}

/// A request the reader opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opened {
    /// The kind the lines show (for a replace: at the end of the turn when `upkeep` was read, else in its middle).
    pub kind: Kind,
    pub turn: u32,
    pub asked_ours: bool,
    /// The kind asked for is the kind the lines show.
    pub agrees_with_hint: bool,
    /// The lines fed when the request stands.
    pub at_line: usize,
}

/// Why a request was not opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenError {
    /// The reader stopped at an earlier line.
    Stopped(Stop),
    /// The lines read so far do not stand at a decision of ours of that kind (not a stop).
    Mismatch,
}

/// Where a seat is asked in a game read whole by the offline reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequestPoint {
    /// The index of the decision among the game's decisions.
    pub decision: usize,
    pub kind: Kind,
    pub turn: u32,
    /// The lines fed when the request stands (`Decision::at_line`).
    pub at_line: usize,
    /// The log shows no choice for either position of the seat (no Pokémon able to act, commanding, locked or
    /// recharging): the game shows no action screen there.
    pub no_choice: bool,
}

/// The request points of a seat: every turn decision, and every replace that asks the seat and was played (a
/// replace still owed when the log ends is not asked: the game ended first).
pub fn request_points(steps: &[Step], seat: usize) -> Vec<RequestPoint> {
    let mut out = Vec::new();
    for (k, d) in steps.iter().filter_map(|s| s.decision.as_ref()).enumerate() {
        let asked = match d.kind {
            Kind::Turn => true,
            _ => d.asked[seat] && d.played,
        };
        if !asked {
            continue;
        }
        let quiet = |l: &Label| l.choice == Choice::Pass || matches!(l.why, Why::Locked | Why::Commander | Why::Empty);
        let no_choice = d.kind == Kind::Turn && d.played && d.labels[seat].iter().all(quiet);
        out.push(RequestPoint { decision: k, kind: d.kind, turn: d.turn, at_line: d.at_line, no_choice });
    }
    out
}

#[derive(Default)]
pub(super) struct Online {
    own: usize,
    own_mirror: bool,
    /// The lines fed while their leads are not both seen (read again when the leads are known).
    held: Vec<Line>,
    holding: bool,
    their_leads: [Option<u8>; 2],
    their_mirror: Option<bool>,
    /// The turn line was read.
    started: bool,
    /// Their side's party-order swaps, in order (entrant, the one it replaced).
    swaps: Vec<(u8, u8)>,
    /// A request opened a replace before its blank line: that blank is the replace's own.
    pub(super) swallow_blank: bool,
    /// The last decision made and its record at that moment.
    last: Option<(usize, DBattle)>,
    /// The decision the last request opened, and the lines fed then.
    claimed: Option<(usize, usize)>,
    keep: bool,
    kept: Vec<(usize, DBattle)>,
    result: Option<Winner>,
    /// The HP scale each of our Pokémon was first shown with, and the lines that showed another.
    own_scale: [Option<u16>; ROSTER],
    own_scale_changed: usize,
    their_not_percent: usize,
    /// Offers of a locked position where the record believed no lock.
    lock_not_believed: usize,
    /// Locks the record believed that an offer ended.
    locks_ended: usize,
    /// Rampage locks the record's fill ended at their smallest length that an offer kept on.
    locks_kept: usize,
    /// Offers of a free position where the record believed a recharge, a charging move or Uproar.
    other_lock_not_offered: usize,
}

impl Follower {
    /// An online reading for our side: theirs is bound as it comes out.
    pub fn online(own: OnlineSide) -> Follower {
        let side = (own.side as usize).min(1);
        let b = own.brought;
        let mirror = b[0] > b[1];
        let mut rest = [b[2], b[3]];
        rest.sort_unstable();
        let mut picks = [[UNSEEN; BROUGHT]; 2];
        picks[side] = [b[0].min(b[1]), b[0].max(b[1]), rest[0], rest[1]];
        let mut swap = [false; 2];
        swap[side] = mirror;
        let mut f = Follower::new_mirrored(picks, swap);
        f.online = Some(Box::new(Online { own: side, own_mirror: mirror, holding: true, ..Default::default() }));
        f
    }

    fn on(&mut self) -> &mut Online {
        self.online.as_mut().expect("an online reading")
    }

    /// Before a line is read online: their slots are bound as members come out, and their leads, once both are
    /// seen, decide their side's orientation. `true` when the line was read by a new reading of the lines so far.
    pub(super) fn online_before(&mut self, l: &Line) -> Result<bool, Stop> {
        let on = self.on();
        let th = 1 - on.own;
        if on.holding {
            on.held.push(l.clone());
        }
        if matches!(l, Line::Turn(_)) {
            on.started = true;
            // the leads were never both seen: nothing to read again
            on.holding = false;
            on.held.clear();
        }
        let Line::Switch { kind: SwitchKind::Switch | SwitchKind::Drag, who, .. } = l else { return Ok(false) };
        if who.side as usize != th {
            return Ok(false);
        }
        let r = self.entrant(th, l)?;
        let on = self.on();
        if !on.started && on.their_mirror.is_none() {
            if let Some(p) = who.pos.filter(|&p| (p as usize) < POSITIONS) {
                on.their_leads[p as usize] = Some(r);
            }
            if let [Some(a), Some(b)] = on.their_leads {
                if a != b {
                    self.relabel_theirs(a, b)?;
                    return Ok(true);
                }
            }
        }
        self.bind_theirs(th, r)?;
        Ok(false)
    }

    /// Both their leads are seen (`a` at position a, `b` at b, as played): the lines so far are read again with
    /// the leads bound in roster order and their side mirrored when `a` is the later roster member.
    fn relabel_theirs(&mut self, a: u8, b: u8) -> Result<(), Stop> {
        let on = self.on();
        let (own, own_mirror, keep, leads) = (on.own, on.own_mirror, on.keep, on.their_leads);
        let held = std::mem::take(&mut on.held);
        let th = 1 - own;
        let mirror = a > b;
        let mut picks = self.picks;
        picks[th] = [a.min(b), a.max(b), UNSEEN, UNSEEN];
        let mut swap = self.swap;
        swap[th] = mirror;
        let mut g = Follower::new_mirrored(picks, swap);
        g.online = Some(Box::new(Online { own, own_mirror, keep, their_leads: leads, their_mirror: Some(mirror), ..Default::default() }));
        for x in &held {
            g.feed(x)?;
        }
        *self = g;
        Ok(())
    }

    /// A member of theirs that came out takes the next free brought slot; a fifth one cannot be placed.
    fn bind_theirs(&mut self, side: usize, r: u8) -> Result<(), Stop> {
        if (r as usize) >= ROSTER || self.slot_of[side][r as usize].is_some() {
            return Ok(());
        }
        let Some(k) = self.picks[side].iter().position(|&x| x == UNSEEN) else {
            return Err(self.unplaced(format!("a fifth member of p{} came out", side + 1)));
        };
        self.picks[side][k] = r;
        self.slot_of[side][r as usize] = Some(k as u8);
        self.their_order();
        Ok(())
    }

    /// A party-order swap at a switch: on their side (online) it is kept and the order rebuilt at once; `true`
    /// when it was taken so.
    pub(super) fn online_swap(&mut self, side: usize, r: u8, o: u8) -> bool {
        match self.online.as_mut() {
            Some(on) if side != on.own => {
                on.swaps.push((r, o));
                self.their_order();
                true
            }
            _ => false,
        }
    }

    /// Their party order rebuilt from their leads, the other members seen in roster order and the swaps since (a
    /// member not seen yet stands as `UNSEEN`).
    fn their_order(&mut self) {
        let on = self.on();
        let th = 1 - on.own;
        let swaps = on.swaps.clone();
        if self.battle.sides[th].t.order.is_empty() {
            return;
        }
        let p = self.picks[th];
        let mut order: Vec<u8> = p[..2].to_vec();
        let mut rest: Vec<u8> = p[2..].iter().copied().filter(|&r| r != UNSEEN).collect();
        rest.sort_unstable();
        order.extend(rest);
        order.resize(BROUGHT, UNSEEN);
        for (r, o) in swaps {
            if let (Some(i), Some(j)) = (order.iter().position(|&x| x == r), order.iter().position(|&x| x == o)) {
                order.swap(i, j);
            }
        }
        self.battle.sides[th].t.order = order;
    }

    /// After a line read online. Our side's HP keeps the scale it was first shown with: a line that shows another
    /// is counted and read on the first scale (a percent filled for the first maximum, an exact value turned into
    /// its percent), so the record never mixes the two within one Pokémon. Their HP is shown as a percent: a line
    /// that shows another maximum is counted (the record keeps what it showed).
    pub(super) fn online_after(&mut self, l: &Line) {
        let own = self.on().own;
        let their_hp = match l {
            Line::Switch { who, hp: Some(h), .. } => Some((who.side, h.hp)),
            Line::Damage(h) | Line::Heal(h) | Line::SetHp(h) => Some((h.who.side, h.hp.hp)),
            _ => None,
        };
        if let Some((side, Hp::Value { max, .. })) = their_hp {
            if side as usize != own && max != 100 {
                self.on().their_not_percent += 1;
            }
        }
        let first = self.on().own_scale;
        let mut changed = 0;
        for (r, m) in self.battle.sides[own].mons.iter_mut().enumerate().take(ROSTER) {
            let Some((hp, max)) = m.hp.filter(|_| !m.fainted) else { continue };
            let Some(s) = first[r].filter(|&s| s != max) else { continue };
            changed += 1;
            // the percent the line shows, then that percent on the first scale
            let (v, color) = match crate::hp::public(hp, max) {
                Hp::Value { hp, color, .. } if max != 100 => (hp, color),
                _ => (hp, m.hp_color),
            };
            if s == 100 {
                m.hp = Some((v, 100));
                m.hp_color = color;
            } else {
                m.hp = Some((crate::hp::fill(v, color, s), s));
                m.hp_color = None;
            }
        }
        let shown: Vec<Option<u16>> = self.battle.sides[own].mons.iter().map(|m| m.hp.map(|h| h.1).filter(|_| !m.fainted)).collect();
        let on = self.on();
        on.own_scale_changed += changed;
        for (r, m) in shown.into_iter().enumerate().take(ROSTER) {
            if on.own_scale[r].is_none() {
                on.own_scale[r] = m;
            }
        }
    }

    /// Lines that showed one of our Pokémon's HP on another scale than it was first shown with (read on the first
    /// scale).
    pub fn own_hp_scale_changes(&self) -> usize {
        self.online.as_ref().map_or(0, |o| o.own_scale_changed)
    }

    /// Lines that showed their HP out of a maximum other than 100 (their HP is a percent; the tapes show it exact).
    pub fn their_hp_not_percent(&self) -> usize {
        self.online.as_ref().map_or(0, |o| o.their_not_percent)
    }

    /// A decision was made: online its record is kept as the record of the request that asks it.
    pub(super) fn online_decision(&mut self, d: usize, rec: &DBattle) {
        let on = self.on();
        if on.keep {
            on.kept.push((d, rec.clone()));
        }
        on.last = Some((d, rec.clone()));
    }

    /// A request of ours. A turn is opened right after its `turn` line (only `-message` lines since); a replace
    /// after the lines it answers and before the `switch` lines that follow: it takes the blank line already held,
    /// or else the next blank line is its own, so that the lines that follow make no second decision. A request
    /// that comes elsewhere is `Mismatch`, and the reading goes on.
    pub fn open(&mut self, kind: Kind) -> Result<Opened, OpenError> {
        if let Some(s) = &self.stopped {
            return Err(OpenError::Stopped(s.clone()));
        }
        let Some(own) = self.online.as_ref().map(|o| o.own) else { return Err(OpenError::Mismatch) };
        if kind == Kind::Turn {
            let d = self.turn_dec.filter(|_| self.fresh_turn && self.open == self.turn_dec && self.step_lines == self.msg_lines && !self.held_blank);
            let Some(d) = d else { return Err(OpenError::Mismatch) };
            let fed = self.fed;
            self.on().claimed = Some((d, fed));
            let dec = &self.decisions[d];
            return Ok(Opened { kind: Kind::Turn, turn: dec.turn, asked_ours: dec.asked[own], agrees_with_hint: true, at_line: dec.at_line });
        }
        // the same replace asked again, with no line between
        if let Some((d, _)) = self.online.as_ref().and_then(|o| o.claimed).filter(|&(d, fed)| fed == self.fed && self.decisions[d].kind != Kind::Turn) {
            let dec = &self.decisions[d];
            return Ok(Opened { kind: dec.kind, turn: dec.turn, asked_ours: true, agrees_with_hint: dec.kind == kind, at_line: dec.at_line });
        }
        // a fainted Pokémon of ours to replace after the turn, or one on its way out (a pivot move, an item or an
        // ability that switches it out, Revival Blessing)
        let found = if self.upkeep { Kind::EndReplace } else { Kind::MidReplace };
        let needed = (found == Kind::EndReplace && self.end_replace_sides()[own]) || self.mid_replace_ours(own);
        if !needed {
            return Err(OpenError::Mismatch);
        }
        if self.held_blank {
            self.held_blank = false;
            self.replace_starts();
            for h in std::mem::take(&mut self.held_lines) {
                if let Err(s) = self.feed_inner(&h) {
                    self.stopped = Some(s.clone());
                    return Err(OpenError::Stopped(s));
                }
            }
        } else {
            self.held_at = self.fed;
            self.replace_starts();
            self.on().swallow_blank = true;
        }
        let Some(d) = self.replace_dec else { return Err(OpenError::Mismatch) };
        self.decisions[d].asked[own] = true;
        let fed = self.fed;
        self.on().claimed = Some((d, fed));
        let dec = &self.decisions[d];
        Ok(Opened { kind: dec.kind, turn: dec.turn, asked_ours: true, agrees_with_hint: dec.kind == kind, at_line: dec.at_line })
    }

    /// A Pokémon of ours is on its way out in the middle of the turn (a pivot move, an item or an ability that
    /// switches it out, Revival Blessing) and the side has one to send.
    fn mid_replace_ours(&self, own: usize) -> bool {
        let sd = &self.battle.sides[own];
        self.battle.t.leaving.iter().any(|&((s, r), mv)| {
            if s as usize != own {
                return false;
            }
            if mv == moves::REVIVALBLESSING {
                return self.picks[own].iter().any(|&b| sd.mons.get(b as usize).map_or(false, |m| m.fainted));
            }
            !sd.mons[r as usize].fainted && self.bench(own) > 0
        })
    }

    /// The game ended: the result line (none for an unknown result) is read, then the log is closed as `finish`
    /// closes it (a turn with no line since its `turn` line was never played; a replace still owed is kept).
    pub fn finish_online(&mut self, result: Option<Winner>) -> Result<(), Stop> {
        let w = result.unwrap_or_default();
        if let Some(on) = self.online.as_mut() {
            on.result = Some(w);
        }
        let line = match w {
            Winner::Side(s) => Some(Line::Win(format!("p{}", s + 1))),
            Winner::Tie => Some(Line::Tie),
            Winner::None => None,
        };
        if let Some(l) = line {
            self.feed(&l)?;
        }
        self.finish()
    }

    /// A reading step run so that no panic escapes: a panic stops the reader as a line it cannot place, with a
    /// fixed text.
    pub fn read_guarded<T>(&mut self, f: impl FnOnce(&mut Follower) -> Result<T, Stop>) -> Result<T, Stop> {
        if let Some(s) = &self.stopped {
            return Err(s.clone());
        }
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(self))) {
            Ok(r) => r,
            Err(_) => {
                let s = Stop::Unplaced { turn: self.battle.turn, why: "an internal error of the reader".into() };
                self.stopped = Some(s.clone());
                Err(s)
            }
        }
    }

    /// What the request shows of our two positions' locks (index 0 for `a`, as the game shows the positions):
    /// called after `open` and before `record()` is read. `Some(false)` ends a rampage lock the record of the
    /// opened decision believes on; `Some(true)` keeps on a rampage the record's fill ended at its smallest
    /// length, its drawn number the uses seen plus one; `Some(true)` where the record believes no lock is counted
    /// (`lock_not_believed`) and changes nothing; `None` leaves the belief. Only that record changes. A free
    /// offer where the record believes a recharge, a charging move or Uproar is counted and changes nothing.
    pub fn offer_locks(&mut self, ours: [Option<bool>; 2]) {
        let Some(on) = self.online.as_mut() else { return };
        let (own, mirror) = (on.own, on.own_mirror as usize);
        let Some((d, rec)) = on.last.as_mut() else { return };
        let (mut ended, mut kept, mut not_believed, mut other) = (0, 0, 0, 0);
        for (p, offer) in ours.iter().enumerate() {
            let Some(locked) = *offer else { continue };
            let Some(r) = rec.sides[own].at[p ^ mirror] else { continue };
            let Some(m) = rec.sides[own].mons.get(r as usize).filter(|m| !m.fainted) else { continue };
            let n_of = |v: &VolRecord| rec.t.drawn.iter().find(|x| x.0 == v.ep).map_or_else(|| track::least_of(v).unwrap_or(0), |x| x.1);
            let rampage = m.volatiles.iter().find(|v| v.c == conds::LOCKEDMOVE && v.n < n_of(v)).copied();
            let over = m.volatiles.iter().find(|v| v.c == conds::LOCKEDMOVE && v.n >= n_of(v)).copied();
            match (locked, rampage) {
                // still on past the smallest length the fill took: one use more than seen
                (true, None) if over.is_some() => {
                    let v = over.unwrap();
                    let e = (v.ep, v.n + 1, true);
                    match rec.t.drawn.iter_mut().find(|x| x.0 == v.ep) {
                        Some(x) => *x = e,
                        None => rec.t.drawn.push(e),
                    }
                    kept += 1;
                }
                // the lock ended on its last use: its drawn number is the uses seen
                (false, Some(v)) => {
                    let e = (v.ep, v.n, false);
                    match rec.t.drawn.iter_mut().find(|x| x.0 == v.ep) {
                        Some(x) => *x = e,
                        None => rec.t.drawn.push(e),
                    }
                    ended += 1;
                }
                (true, None) if !m.volatiles.iter().any(|v| LOCKS.contains(&v.c)) => not_believed += 1,
                (false, None) if m.volatiles.iter().any(|v| LOCKS.contains(&v.c)) => other += 1,
                _ => {}
            }
        }
        // the kept record is the one read, whatever changed
        let (d, rec) = (*d, rec.clone());
        if let Some(k) = on.kept.iter_mut().rev().find(|k| k.0 == d) {
            k.1 = rec;
        }
        on.locks_ended += ended;
        on.locks_kept += kept;
        on.lock_not_believed += not_believed;
        on.other_lock_not_offered += other;
    }

    /// Free offers of a position where the record believed a recharge, a charging move or Uproar.
    pub fn other_lock_not_offered(&self) -> usize {
        self.online.as_ref().map_or(0, |o| o.other_lock_not_offered)
    }

    /// Offers of a locked position where the record believed no lock.
    pub fn lock_not_believed(&self) -> usize {
        self.online.as_ref().map_or(0, |o| o.lock_not_believed)
    }

    /// Locks the record believed that an offer ended.
    pub fn locks_ended_by_offer(&self) -> usize {
        self.online.as_ref().map_or(0, |o| o.locks_ended)
    }

    /// Rampage locks the record's fill ended at their smallest length that an offer kept on.
    pub fn locks_kept_by_offer(&self) -> usize {
        self.online.as_ref().map_or(0, |o| o.locks_kept)
    }

    /// The result `finish_online` wrote (`Winner::None`: no line); `None` before it ran.
    pub fn result(&self) -> Option<Winner> {
        self.online.as_ref().and_then(|o| o.result)
    }

    /// The record of the last decision made (the one a request opens), as it stood then.
    pub fn record(&self) -> Option<&DBattle> {
        self.online.as_ref().and_then(|o| o.last.as_ref()).map(|x| &x.1)
    }

    /// The last decision made, as it stands now.
    pub fn decision(&self) -> Option<&Decision> {
        self.online.as_ref().and_then(|o| o.last.as_ref()).map(|x| &self.decisions[x.0])
    }

    /// The number of lines fed so far.
    pub fn lines_fed(&self) -> usize {
        self.fed
    }

    /// Their side is read mirrored (their leads stood against roster order); `None` before both leads were seen.
    pub fn their_mirror(&self) -> Option<bool> {
        self.online.as_ref().and_then(|o| o.their_mirror)
    }

    /// Our side is read mirrored (the leads given stand against roster order); `None` for an offline reading.
    pub fn own_mirror(&self) -> Option<bool> {
        self.online.as_ref().map(|o| o.own_mirror)
    }

    /// Keep every decision's record as it was made (for checks), to be taken with `take_records`.
    pub fn keep_records(&mut self) {
        if let Some(on) = self.online.as_mut() {
            on.keep = true;
        }
    }

    /// The decisions made since the last call, each as it stands now with its record as it was made.
    pub fn take_records(&mut self) -> Vec<(Decision, DBattle)> {
        let Some(on) = self.online.as_mut() else { return Vec::new() };
        let kept = std::mem::take(&mut on.kept);
        kept.into_iter().map(|(d, r)| (self.decisions[d].clone(), r)).collect()
    }
}

#[cfg(test)]
mod tests;
