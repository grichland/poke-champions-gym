//! Relabelling a doubles game into the frame of picks read from its log: each side's brought slots renumbered
//! to the read order, and positions a and b exchanged on a mirrored side (with every target location that
//! names them). The same relabelling applies to log text, engine States, rows, options and choices, so that a
//! game read with inferred picks and mirroring can be compared with the engine's own.

use crate::follow::BROUGHT;
use crate::picks::Picks;
use cg_engine::sim::data::conds;
use cg_engine::sim::doubles::{DSideOptions, PosChoice, LOCS};
use cg_engine::sim::log::{Row, Who};
use cg_engine::sim::state::{ActionKind, State, MAX_ACTIVE, NO_MON, NO_SLOT};

/// A slot renumbering and a position exchange per side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Relabel {
    /// New brought slot by old brought slot.
    pub perm: [[u8; BROUGHT]; 2],
    /// Positions a and b exchanged.
    pub swap: [bool; 2],
}

impl Default for Relabel {
    fn default() -> Relabel {
        Relabel { perm: [[0, 1, 2, 3]; 2], swap: [false; 2] }
    }
}

impl Relabel {
    /// From the engine's picks (roster index by slot, leads at positions a and b) to the picks read from the
    /// log. An engine slot whose member the read does not hold takes the read slots left, in order.
    pub fn new(engine: &[[u8; BROUGHT]; 2], read: &[Picks; 2]) -> Relabel {
        let mut perm = [[0u8; BROUGHT]; 2];
        for side in 0..2 {
            let order = read[side].order;
            let mut used = [false; BROUGHT];
            let mut found = [None; BROUGHT];
            for k in 0..BROUGHT {
                if let Some(i) = order.iter().position(|&r| r == engine[side][k]).filter(|&i| !used[i]) {
                    used[i] = true;
                    found[k] = Some(i as u8);
                }
            }
            for k in 0..BROUGHT {
                perm[side][k] = match found[k] {
                    Some(i) => i,
                    None => {
                        let i = (0..BROUGHT).find(|&i| !used[i]).unwrap_or(k);
                        used[i] = true;
                        i as u8
                    }
                };
            }
        }
        Relabel { perm, swap: [read[0].mirror, read[1].mirror] }
    }

    /// The party order of a game's start (its slots in turn, the actives first) relabelled: the place each
    /// read slot holds in it.
    fn start_order(&self, side: usize, act: usize) -> [u8; BROUGHT] {
        let mut o = [0u8; BROUGHT];
        for (i, x) in o.iter_mut().enumerate() {
            let from = if i < act { self.pos(side, i) } else { i };
            *x = self.slot(side, from as u8);
        }
        o
    }

    /// Whether the relabelling changes nothing.
    pub fn is_identity(&self) -> bool {
        *self == Relabel::default()
    }

    /// A side's brought slot in the new frame (other values unchanged).
    pub fn slot(&self, side: usize, slot: u8) -> u8 {
        if (slot as usize) < BROUGHT && side < 2 {
            self.perm[side][slot as usize]
        } else {
            slot
        }
    }

    /// A side's position in the new frame: a and b exchanged on a mirrored side.
    pub fn pos(&self, side: usize, pos: usize) -> usize {
        if side < 2 && self.swap[side] && pos < 2 {
            1 - pos
        } else {
            pos
        }
    }

    /// A Pokémon code (side * 4 + slot).
    pub fn code(&self, c: u8) -> u8 {
        if c == NO_MON {
            return c;
        }
        let (side, slot) = ((c / 4) as usize, c % 4);
        (side as u8) * 4 + self.slot(side, slot)
    }

    /// A Pokémon (side, slot) in the new frame.
    pub fn who(&self, p: Who) -> Who {
        (p.0, self.slot(p.0 as usize, p.1))
    }

    /// A target location seen from a Pokémon of `side`: -1, -2 its own positions, +1, +2 the foe's.
    pub fn loc(&self, side: usize, loc: i8) -> i8 {
        if loc == 0 || side >= 2 {
            return loc;
        }
        let at = if loc < 0 { side } else { 1 - side };
        let a = loc.unsigned_abs() as usize;
        if a > 2 || !self.swap[at] {
            return loc;
        }
        let b = (3 - a) as i8;
        if loc < 0 {
            -b
        } else {
            b
        }
    }

    /// One log line: the position letter of each ident of a mirrored side exchanged (`p1a` and `p1b`).
    pub fn line(&self, text: &str) -> String {
        let b = text.as_bytes();
        let mut out = b.to_vec();
        for i in 0..b.len().saturating_sub(2) {
            let before_ok = i == 0 || matches!(b[i - 1], b'|' | b' ' | b',');
            let after_ok = i + 3 == b.len() || matches!(b[i + 3], b':' | b',' | b'|' | b' ');
            if b[i] == b'p' && before_ok && after_ok && matches!(b[i + 1], b'1' | b'2') && matches!(b[i + 2], b'a' | b'b') {
                if self.swap[(b[i + 1] - b'1') as usize] {
                    out[i + 2] = if b[i + 2] == b'a' { b'b' } else { b'a' };
                }
            }
        }
        String::from_utf8(out).unwrap_or_else(|_| text.to_string())
    }

    /// A State: slots renumbered, positions exchanged, and every Pokémon code and location inside it.
    pub fn state(&self, s: &State) -> State {
        let mut o = *s;
        let n = (s.team_n as usize).min(BROUGHT);
        let act = (s.active_n as usize).min(MAX_ACTIVE);
        for side in 0..2 {
            let src = &s.sides[side];
            let dst = &mut o.sides[side];
            for k in 0..n {
                dst.mons[self.slot(side, k as u8) as usize] = src.mons[k];
            }
            for p in 0..act {
                let np = self.pos(side, p);
                dst.active[np] = if src.active[p] == NO_SLOT { NO_SLOT } else { self.slot(side, src.active[p]) };
                dst.pos[np] = src.pos[p];
            }
            for i in 0..src.order.len() {
                let from = if i < act { self.pos(side, i) } else { i };
                let x = src.order[from];
                dst.order[i] = if x == NO_SLOT { NO_SLOT } else { self.slot(side, x) };
            }
            // the party order as if the game had started in the read's order (its slots in turn) and made the
            // same switches: each switch exchanges two Pokémon in the list, so the list is the relabelled one
            // read through the place each slot held at the start
            let start = self.start_order(side, act);
            let now = dst.order;
            for i in 0..n {
                if let Some(k) = start[..n].iter().position(|&x| x as usize == i) {
                    dst.order[i] = now[k];
                }
            }
        }
        for side in 0..2 {
            for k in 0..n {
                let m = &mut o.sides[side].mons[k];
                for a in m.attacked.iter_mut().take(m.nattacked as usize) {
                    if a.source != NO_MON {
                        a.pos = self.pos((a.source / 4) as usize, a.pos as usize) as u8;
                    }
                    a.source = self.code(a.source);
                }
                m.last_move_tloc = self.loc(side, m.last_move_tloc);
            }
            for p in 0..act {
                let pos = &mut o.sides[side].pos[p];
                let nv = pos.nvolatiles as usize;
                for v in pos.volatiles.iter_mut().take(nv) {
                    if v.id == conds::TWOTURNMOVE {
                        v.data = self.loc(side, v.data);
                    } else if (v.id == conds::COUNTER || v.id == conds::MIRRORCOAT) && (1..=2).contains(&v.data) {
                        v.data = self.pos(1 - side, v.data as usize - 1) as i8 + 1;
                    } else if v.id == conds::LEECHSEED && v.source != NO_MON && (0..2).contains(&v.data) {
                        v.data = self.pos((v.source / 4) as usize, v.data as usize) as i8;
                    } else if v.id == conds::TRAPPER && s.active_n > 1 {
                        let bits = v.data as u8;
                        let mut nb = 0u8;
                        for b in 0..8u8 {
                            if bits & (1 << b) != 0 {
                                nb |= 1 << self.code(b);
                            }
                        }
                        v.data = nb as i8;
                    }
                    v.source = self.code(v.source);
                }
                let nsc = pos.nslot_conds as usize;
                for c in pos.slot_conds.iter_mut().take(nsc) {
                    c.source = self.code(c.source);
                }
            }
            let nc = o.sides[side].nconds as usize;
            for c in o.sides[side].conds.iter_mut().take(nc) {
                c.source = self.code(c.source);
            }
        }
        for f in o.faint_queue.iter_mut().take(s.nfaints as usize) {
            f.slot = self.slot(f.side as usize, f.slot);
            f.source = self.code(f.source);
        }
        for a in o.queue.as_mut_slice() {
            if !a.has_pokemon() {
                continue;
            }
            let side = a.side as usize;
            let switch_like = matches!(a.kind, ActionKind::Switch | ActionKind::InstaSwitch | ActionKind::RunSwitch | ActionKind::RevivalBlessing);
            if switch_like {
                a.target = self.slot(side, a.target);
            }
            a.slot = self.slot(side, a.slot);
            a.tloc = self.loc(side, a.tloc);
            a.orig_target = self.code(a.orig_target);
        }
        // both are 0 until the game's first move sets them: that 0 names no Pokémon
        if s.active_uid > 0 {
            o.active_pokemon = self.code(s.active_pokemon);
            o.active_target = self.code(s.active_target);
        }
        o
    }

    /// An engine row: every Pokémon renumbered, and the position of a swap.
    pub fn row(&self, r: &Row) -> Row {
        let w = |p: Who| self.who(p);
        let ow = |p: Option<Who>| p.map(|x| self.who(x));
        match *r {
            Row::Turn(n) => Row::Turn(n),
            Row::Enter { p, forced } => Row::Enter { p: w(p), forced },
            Row::Withdraw { p, pivot } => Row::Withdraw { p: w(p), pivot },
            Row::Move { p, mv, target, called_by, priority } => Row::Move { p: w(p), mv, target: ow(target), called_by, priority },
            Row::Prepare { p, mv } => Row::Prepare { p: w(p), mv },
            Row::Cant { p, why, mv } => Row::Cant { p: w(p), why, mv },
            Row::Protect { p, by } => Row::Protect { p: w(p), by },
            Row::Miss { p, by } => Row::Miss { p: w(p), by: w(by) },
            Row::Fail { p, why } => Row::Fail { p: ow(p), why },
            Row::Result { how, p } => Row::Result { how, p: ow(p) },
            Row::Hits { n, p } => Row::Hits { n, p: w(p) },
            Row::Crit { p } => Row::Crit { p: w(p) },
            Row::Hp { p, before, after, cause, of } => Row::Hp { p: w(p), before, after, cause, of: ow(of) },
            Row::Faint { p } => Row::Faint { p: w(p) },
            Row::Status { p, st, by, of, rest } => Row::Status { p: w(p), st, by, of: ow(of), rest },
            Row::Cure { p, st, by } => Row::Cure { p: w(p), st, by },
            Row::Volatile { p, c, detail, by, of } => Row::Volatile { p: w(p), c, detail, by, of: ow(of) },
            Row::VolatileEnd { p, c, by } => Row::VolatileEnd { p: w(p), c, by },
            Row::VolatileActed { p, c, detail, of } => Row::VolatileActed { p: w(p), c, detail, of: ow(of) },
            Row::Boost { p, by_stat, by } => Row::Boost { p: w(p), by_stat, by },
            Row::BoostLimit { p, stats, up, by } => Row::BoostLimit { p: w(p), stats, up, by },
            Row::BoostReset { p, what, of, by } => Row::BoostReset { p: ow(p), what, of: ow(of), by },
            Row::Blocked { p, by, what } => Row::Blocked { p: ow(p), by, what },
            Row::Ability { p, ab, of } => Row::Ability { p: w(p), ab, of: ow(of) },
            Row::AbilityChange { p, from, to, by } => Row::AbilityChange { p: w(p), from, to, by },
            Row::Item { p, item, what, of, by } => Row::Item { p: w(p), item, what, of: ow(of), by },
            Row::MegaStone { p, stone } => Row::MegaStone { p: w(p), stone },
            Row::Mega { p, form } => Row::Mega { p: w(p), form },
            Row::Form { p, form, by } => Row::Form { p: w(p), form, by },
            Row::Transform { p, into } => Row::Transform { p: w(p), into: w(into) },
            Row::Types { p, types, lost, added, by } => Row::Types { p: w(p), types, lost, added, by },
            Row::Weather { w: c, by, of } => Row::Weather { w: c, by, of: ow(of) },
            Row::Field { c, start, by, of } => Row::Field { c, start, by, of: ow(of) },
            Row::Side { side, c, what, p, by } => Row::Side { side, c, what, p: ow(p), by },
            Row::Once { p, fx, of } => Row::Once { p: ow(p), fx, of: ow(of) },
            Row::Pp { p, mv, lost, by } => Row::Pp { p: w(p), mv, lost, by },
            Row::Revive { p } => Row::Revive { p: w(p) },
            Row::Swap { p, pos, by } => Row::Swap { p: w(p), pos: self.pos(p.0 as usize, pos as usize) as u8, by },
            Row::End { winner } => Row::End { winner },
        }
    }

    /// One position's choice made by a Pokémon of `side`.
    pub fn choice(&self, side: usize, c: PosChoice) -> PosChoice {
        match c {
            PosChoice::Move { index, mega, target } => PosChoice::Move { index, mega, target: self.loc(side, target) },
            PosChoice::Switch(s) => PosChoice::Switch(self.slot(side, s)),
            PosChoice::Pass => PosChoice::Pass,
        }
    }

    /// A step's choices: positions exchanged and each choice relabelled.
    pub fn chosen(&self, cs: &[Option<[PosChoice; MAX_ACTIVE]>; 2]) -> [Option<[PosChoice; MAX_ACTIVE]>; 2] {
        let mut out = *cs;
        for side in 0..2 {
            if let Some(c) = cs[side] {
                let mut n = c;
                for p in 0..MAX_ACTIVE {
                    n[self.pos(side, p)] = self.choice(side, c[p]);
                }
                out[side] = Some(n);
            }
        }
        out
    }

    /// Both sides' options: positions exchanged, switches renumbered, target locations relabelled.
    pub fn options(&self, o: &[DSideOptions; 2]) -> [DSideOptions; 2] {
        let mut out = *o;
        for side in 0..2 {
            for p in 0..MAX_ACTIVE {
                let mut po = o[side].pos[p];
                let (sw, hs) = (po.switches, po.hidden_switches);
                for k in 0..BROUGHT {
                    let n = self.slot(side, k as u8) as usize;
                    po.switches[n] = sw[k];
                    po.hidden_switches[n] = hs[k];
                }
                for t in po.targets.iter_mut() {
                    let mut nb = 0u8;
                    for (k, &loc) in LOCS.iter().enumerate() {
                        if *t & (1 << k) != 0 {
                            let nl = self.loc(side, loc);
                            nb |= 1 << LOCS.iter().position(|&x| x == nl).unwrap_or(k);
                        }
                    }
                    *t = nb;
                }
                out[side].pos[self.pos(side, p)] = po;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picks(order: [u8; 4], mirror: bool) -> Picks {
        Picks { order, mirror, ..Default::default() }
    }

    #[test]
    fn a_mirrored_side_exchanges_its_position_letters_only() {
        let r = Relabel { perm: [[1, 0, 2, 3], [0, 1, 2, 3]], swap: [true, false] };
        assert_eq!(r.line("|move|p1a: Garchomp|Rock Slide|p2b: Kingambit|[spread] p2a,p2b,p1b"), "|move|p1b: Garchomp|Rock Slide|p2b: Kingambit|[spread] p2a,p2b,p1a");
        assert_eq!(r.line("|-activate|p2a: Incineroar|move: Protect|[of] p1b: Garchomp"), "|-activate|p2a: Incineroar|move: Protect|[of] p1a: Garchomp");
        assert_eq!(r.line("|poke|p1|Garchomp, L50, M|"), "|poke|p1|Garchomp, L50, M|");
        assert_eq!(r.line("|switch|p1a: P1able|P1able, L50|100/100"), "|switch|p1b: P1able|P1able, L50|100/100");
    }

    #[test]
    fn locations_slots_and_choices_follow_the_exchange() {
        // the engine brought roster 4 at a and 1 at b, then 0 and 5; the read puts 1, 4, 0, 5 and mirrors
        let r = Relabel::new(&[[4, 1, 5, 0], [0, 1, 2, 3]], &[picks([1, 4, 0, 5], true), picks([0, 1, 2, 3], false)]);
        assert_eq!(r.perm[0], [1, 0, 3, 2]);
        assert_eq!(r.swap, [true, false]);
        // side 1's own locations exchange; its foe's do not
        assert_eq!((r.loc(0, -1), r.loc(0, -2), r.loc(0, 1), r.loc(0, 2)), (-2, -1, 1, 2));
        // side 2 aims at side 1's positions, which exchange
        assert_eq!((r.loc(1, 1), r.loc(1, 2), r.loc(1, -1)), (2, 1, -1));
        assert_eq!(r.code(0), 1);
        assert_eq!(r.code(5), 5);
        assert_eq!(r.code(NO_MON), NO_MON);
        let cs = [Some([PosChoice::Move { index: 2, mega: true, target: -2 }, PosChoice::Switch(2)]), Some([PosChoice::Move { index: 0, mega: false, target: 1 }, PosChoice::Pass])];
        let out = r.chosen(&cs);
        assert_eq!(out[0], Some([PosChoice::Switch(3), PosChoice::Move { index: 2, mega: true, target: -1 }]));
        assert_eq!(out[1], Some([PosChoice::Move { index: 0, mega: false, target: 2 }, PosChoice::Pass]));
        // an engine slot the read does not hold takes the slot left
        let r = Relabel::new(&[[0, 1, 2, 3], [0, 1, 2, 3]], &[picks([0, 1, 2, 5], false), picks([0, 1, 2, 3], false)]);
        assert_eq!(r.perm[0], [0, 1, 2, 3]);
    }

    #[test]
    fn the_party_order_is_the_one_of_a_game_started_in_the_reads_order() {
        // the read keeps the leads and puts the engine's last two the other way round
        let r = Relabel { perm: [[0, 1, 3, 2], [0, 1, 2, 3]], swap: [false, false] };
        let mut s = State { active_n: 2, team_n: 4, ..Default::default() };
        for side in 0..2 {
            s.sides[side].active = [0, 1];
            s.sides[side].order = [0, 1, 2, 3];
        }
        // the engine's slot 2 came in at a: the engine's list [2, 1, 0, 3]
        s.sides[0].active = [2, 1];
        s.sides[0].order = [2, 1, 0, 3];
        // the read's slot 3 came in at a in a list that started [0, 1, 2, 3]
        let t = r.state(&s);
        assert_eq!(t.sides[0].active[..2], [3, 1]);
        assert_eq!(t.sides[0].order[..4], [3, 1, 2, 0]);
        assert_eq!(t.sides[1].order[..4], [0, 1, 2, 3]);
    }

    #[test]
    fn a_state_relabelled_twice_by_an_exchange_is_the_same_state() {
        let r = Relabel { perm: [[1, 0, 2, 3], [1, 0, 3, 2]], swap: [true, true] };
        let mut s = State { active_n: 2, team_n: 4, ..Default::default() };
        for side in 0..2 {
            s.sides[side].active = [0, 1];
            s.sides[side].order = [0, 1, 2, 3];
            for k in 0..4 {
                s.sides[side].mons[k].hp = (side * 10 + k) as u16;
            }
        }
        s.sides[0].mons[2].last_move_tloc = 2;
        s.sides[0].pos[0].nvolatiles = 1;
        s.sides[0].pos[0].volatiles[0].id = conds::TWOTURNMOVE;
        s.sides[0].pos[0].volatiles[0].data = -1;
        s.sides[0].pos[0].volatiles[0].source = 4;
        s.active_pokemon = 6;
        s.active_uid = 1;
        let t = r.state(&s);
        assert_eq!(t.sides[0].mons[1].hp, 0);
        assert_eq!(t.sides[1].mons[2].hp, 13);
        assert_eq!(t.sides[0].mons[2].last_move_tloc, 1);
        assert_eq!(t.sides[0].pos[1].volatiles[0].data, -2);
        assert_eq!(t.sides[0].pos[1].volatiles[0].source, 5);
        assert_eq!(t.active_pokemon, 7);
        assert_eq!(r.state(&t), s);
    }
}
