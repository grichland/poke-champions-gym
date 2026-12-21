//! The picks of each side read from the whole log, and the games the reader refuses.
//!
//! A side's four are the members that stood on the field (a `drag` counts) and, when fewer than four came out,
//! the first members never seen in roster order (completed). Their brought slots: the leads in roster order,
//! then the other two in roster order, a completed member wherever roster order puts it. A side whose leads
//! stood the other way round than roster order is mirrored.

use crate::follow::{is_illusion_user, species_named, Refusal, BROUGHT, ROSTER};
use crate::line::{Line, SwitchKind};
use cg_engine::sim::data::SpeciesId;

/// One side's picks as read from the log.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Picks {
    /// Roster index by brought slot: the leads in roster order, then the other two in roster order.
    pub order: [u8; BROUGHT],
    /// The leads stood the other way round (position a held the later roster member).
    pub mirror: bool,
    /// By brought slot: a member that never came out (completed).
    pub completed: [bool; BROUGHT],
    /// The leads as they stood (positions a and b).
    pub leads: [u8; 2],
    /// How many members came out.
    pub seen: u8,
}

impl Picks {
    /// The brought slots as the game numbered them: the leads at positions a and b, then the others.
    pub fn as_played(&self) -> [u8; BROUGHT] {
        let mut o = self.order;
        if self.mirror {
            o.swap(0, 1);
        }
        o
    }
}

/// The roster of each side as the `poke` lines show it, and a refusal when one holds an Illusion user.
pub fn rosters(lines: &[Line]) -> Result<[Vec<SpeciesId>; 2], Refusal> {
    let mut r: [Vec<SpeciesId>; 2] = [vec![], vec![]];
    for l in lines {
        if let Line::Poke { side, details, .. } = l {
            if let (Some(sp), true) = (species_named(&details.species), (*side as usize) < 2) {
                if is_illusion_user(sp) {
                    return Err(Refusal::Illusion);
                }
                if r[*side as usize].len() < ROSTER {
                    r[*side as usize].push(sp);
                }
            }
        }
    }
    Ok(r)
}

/// Why a log is refused before it is followed: an Illusion user on a roster, Ally Switch used (a `swap`
/// line), or an Illusion seen (a `replace` line).
pub fn refusal(lines: &[Line]) -> Option<Refusal> {
    if let Err(r) = rosters(lines) {
        return Some(r);
    }
    for l in lines {
        match l {
            Line::Swap { .. } => return Some(Refusal::AllySwitch),
            Line::Switch { kind: SwitchKind::Replace, .. } => return Some(Refusal::Illusion),
            _ => {}
        }
    }
    None
}

/// Each side's picks from the whole log.
pub fn infer(lines: &[Line]) -> Result<[Picks; 2], Refusal> {
    infer_given(lines, None)
}

/// Why `with_true` gives no picks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WithTrueError {
    /// The log is refused as `infer` refuses it.
    Refused(Refusal),
    /// A member that came out is not among the four given (or the four given are not four members of the
    /// roster).
    NotAmongTrue,
}

/// `infer` with each side's four members given (roster indexes, in any order): the members never seen are the
/// ones given, and every member that came out must be among them.
pub fn with_true(lines: &[Line], true_picks: &[[u8; BROUGHT]; 2]) -> Result<[Picks; 2], WithTrueError> {
    let (came, _) = came_out(lines).map_err(WithTrueError::Refused)?;
    let rosters = rosters(lines).map_err(WithTrueError::Refused)?;
    for side in 0..2 {
        let t = &true_picks[side];
        let distinct = (0..BROUGHT).all(|i| !t[..i].contains(&t[i]));
        if !distinct || t.iter().any(|&r| r as usize >= rosters[side].len()) || came[side].iter().any(|r| !t.contains(r)) {
            return Err(WithTrueError::NotAmongTrue);
        }
    }
    infer_given(lines, Some(true_picks)).map_err(WithTrueError::Refused)
}

/// The members of each side that stood on the field (a `drag` counts), in the order they first came out, and
/// the leads by position (roster indexes).
pub fn came_out(lines: &[Line]) -> Result<([Vec<u8>; 2], [[Option<u8>; 2]; 2]), Refusal> {
    if let Some(r) = refusal(lines) {
        return Err(r);
    }
    let rosters = rosters(lines)?;
    let mut came: [Vec<u8>; 2] = [vec![], vec![]];
    let mut leads: [[Option<u8>; 2]; 2] = [[None; 2]; 2];
    let mut started = false;
    for l in lines {
        match l {
            Line::Turn(_) => started = true,
            Line::Switch { kind: SwitchKind::Switch | SwitchKind::Drag, who, details, .. } => {
                let side = who.side as usize;
                if side >= 2 {
                    continue;
                }
                let Some(sp) = species_named(&details.species) else { continue };
                let root = |s: SpeciesId| s.data().mega_from.map_or(s.data().base_species, |m| m.data().base_species);
                let Some(r) = rosters[side].iter().position(|&x| x == sp || root(x) == root(sp)) else { continue };
                let r = r as u8;
                if !came[side].contains(&r) {
                    came[side].push(r);
                }
                if !started {
                    if let Some(pos) = who.pos.filter(|&p| p < 2) {
                        leads[side][pos as usize] = Some(r);
                    }
                }
            }
            _ => {}
        }
    }
    Ok((came, leads))
}

/// `infer` with the members each side brought given (roster indexes): the members never seen are completed
/// from them, in roster order, before any other. The slots after the leads hold the other members in roster
/// order, a completed one wherever roster order puts it.
pub fn infer_given(lines: &[Line], brought: Option<&[[u8; BROUGHT]; 2]>) -> Result<[Picks; 2], Refusal> {
    let (came, leads) = came_out(lines)?;
    let rosters = rosters(lines)?;
    let mut out = [Picks::default(); 2];
    for side in 0..2 {
        let mut p = Picks::default();
        let (a, b) = (leads[side][0], leads[side][1]);
        let mut order: Vec<u8> = Vec::with_capacity(BROUGHT);
        match (a, b) {
            (Some(a), Some(b)) if a != b => {
                p.mirror = a > b;
                p.leads = [a, b];
                order.push(a.min(b));
                order.push(a.max(b));
            }
            (Some(x), _) | (None, Some(x)) => {
                p.leads = [x, x];
                order.push(x);
            }
            (None, None) => {}
        }
        let nleads = order.len();
        let mut others: Vec<u8> = came[side].iter().copied().filter(|r| !order.contains(r)).collect();
        others.sort_unstable();
        order.extend(others);
        order.truncate(BROUGHT);
        p.seen = order.len() as u8;
        let seen = order.clone();
        if let Some(b) = brought {
            let mut rest: Vec<u8> = b[side].iter().copied().filter(|r| !order.contains(r)).collect();
            rest.sort_unstable();
            for r in rest {
                if order.len() < BROUGHT {
                    order.push(r);
                }
            }
        }
        let n = rosters[side].len() as u8;
        let mut k = 0u8;
        while order.len() < BROUGHT && k < n.max(BROUGHT as u8) {
            if !order.contains(&k) {
                order.push(k);
            }
            k += 1;
        }
        order[nleads..].sort_unstable();
        for (i, r) in order.iter().enumerate().take(BROUGHT) {
            p.order[i] = *r;
            p.completed[i] = !seen.contains(r);
        }
        out[side] = p;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::line::parse;

    fn lines(t: &[&str]) -> Vec<Line> {
        t.iter().map(|x| parse(x).unwrap()).collect()
    }

    const HEAD: [&str; 12] = [
        "|poke|p1|Garchomp, L50, M|",
        "|poke|p1|Kingambit, L50, M|",
        "|poke|p1|Gholdengo, L50|",
        "|poke|p1|Primarina, L50, F|",
        "|poke|p1|Dondozo, L50, M|",
        "|poke|p1|Tatsugiri, L50, F|",
        "|poke|p2|Incineroar, L50, M|",
        "|poke|p2|Gengar, L50, F|",
        "|poke|p2|Dragonite, L50, M|",
        "|poke|p2|Sinistcha, L50|",
        "|poke|p2|Talonflame, L50, M|",
        "|poke|p2|Pelipper, L50, F|",
    ];

    #[test]
    fn leads_others_completion_and_mirror() {
        let mut t: Vec<&str> = HEAD.to_vec();
        t.extend([
            "|start",
            "|switch|p1a: Gholdengo|Gholdengo, L50|163/163",
            "|switch|p1b: Garchomp|Garchomp, L50, M|183/183",
            "|switch|p2a: Incineroar|Incineroar, L50, M|170/170",
            "|switch|p2b: Talonflame|Talonflame, L50, M|153/153",
            "|turn|1",
            "|",
            "|switch|p1a: Tatsugiri|Tatsugiri, L50, F|144/144",
            "|drag|p2a: Pelipper|Pelipper, L50, F|167/167",
            "|turn|2",
        ]);
        let p = infer(&lines(&t)).unwrap();
        // side 1: leads Gholdengo (2) at a and Garchomp (0) at b stood against roster order
        // the other two in roster order: the completed Kingambit (1) before Tatsugiri (5)
        assert_eq!(p[0].order, [0, 2, 1, 5]);
        assert!(p[0].mirror);
        assert_eq!(p[0].leads, [2, 0]);
        assert_eq!(p[0].as_played(), [2, 0, 1, 5]);
        assert_eq!(p[0].completed, [false, false, true, false]);
        assert_eq!(p[0].seen, 3);
        // side 2: a dragged member stood on the field
        assert_eq!(p[1].order, [0, 4, 1, 5]);
        assert!(!p[1].mirror);
        assert_eq!(p[1].completed, [false, false, true, false]);
    }

    #[test]
    fn a_completed_member_stands_where_roster_order_puts_it() {
        let mut t: Vec<&str> = HEAD.to_vec();
        t.extend([
            "|start",
            "|switch|p1a: Garchomp|Garchomp, L50, M|183/183",
            "|switch|p1b: Gholdengo|Gholdengo, L50|163/163",
            "|switch|p2a: Incineroar|Incineroar, L50, M|170/170",
            "|switch|p2b: Gengar|Gengar, L50, F|130/130",
            "|turn|1",
            "|",
            "|switch|p1a: Kingambit|Kingambit, L50, M|175/175",
            "|switch|p2b: Pelipper|Pelipper, L50, F|167/167",
            "|turn|2",
        ]);
        let p = infer(&lines(&t)).unwrap();
        // side 1: Kingambit (1) came out, the completed Primarina (3) is at slot 3
        assert_eq!(p[0].order, [0, 2, 1, 3]);
        assert_eq!(p[0].completed, [false, false, false, true]);
        // side 2: Pelipper (5) came out, the completed Dragonite (2) is at slot 2
        assert_eq!(p[1].order, [0, 1, 2, 5]);
        assert_eq!(p[1].completed, [false, false, true, false]);
        assert!(!p[0].mirror && !p[1].mirror);
        // nobody but the leads came out: both others completed, in roster order
        let short: Vec<&str> = t[..17].to_vec();
        let p = infer(&lines(&short)).unwrap();
        assert_eq!(p[0].order, [0, 2, 1, 3]);
        assert_eq!(p[0].completed, [false, false, true, true]);
        assert_eq!(p[0].seen, 2);
    }

    #[test]
    fn the_true_picks_fill_the_members_never_seen() {
        let mut t: Vec<&str> = HEAD.to_vec();
        t.extend([
            "|start",
            "|switch|p1a: Gholdengo|Gholdengo, L50|163/163",
            "|switch|p1b: Garchomp|Garchomp, L50, M|183/183",
            "|switch|p2a: Incineroar|Incineroar, L50, M|170/170",
            "|switch|p2b: Talonflame|Talonflame, L50, M|153/153",
            "|turn|1",
            "|",
            "|switch|p1a: Tatsugiri|Tatsugiri, L50, F|144/144",
            "|turn|2",
        ]);
        let l = lines(&t);
        let p = with_true(&l, &[[2, 0, 5, 4], [0, 4, 3, 2]]).unwrap();
        assert_eq!(p[0].order, [0, 2, 4, 5]);
        assert_eq!(p[0].completed, [false, false, true, false]);
        assert!(p[0].mirror);
        assert_eq!(p[0].leads, [2, 0]);
        assert_eq!(p[0].seen, 3);
        assert_eq!(p[1].order, [0, 4, 2, 3]);
        assert_eq!(p[1].completed, [false, false, true, true]);
        // with every member seen and the leads in roster order, the engine's own order
        assert_eq!(with_true(&l, &[[0, 2, 1, 5], [0, 4, 2, 3]]).unwrap()[0].order, [0, 2, 1, 5]);
        // Tatsugiri came out but is not among the four given
        assert_eq!(with_true(&l, &[[2, 0, 1, 4], [0, 4, 3, 2]]), Err(WithTrueError::NotAmongTrue));
        // four given that are not four roster members
        assert_eq!(with_true(&l, &[[2, 0, 5, 5], [0, 4, 3, 2]]), Err(WithTrueError::NotAmongTrue));
        assert_eq!(with_true(&l, &[[2, 0, 5, 9], [0, 4, 3, 2]]), Err(WithTrueError::NotAmongTrue));
        let mut r: Vec<&str> = HEAD.to_vec();
        r.extend(["|start", "|swap|p1b: Gholdengo|1|[from] move: Ally Switch"]);
        assert_eq!(with_true(&lines(&r), &[[0, 1, 2, 3]; 2]), Err(WithTrueError::Refused(Refusal::AllySwitch)));
    }

    #[test]
    fn members_never_seen_are_completed_from_those_given() {
        let mut t: Vec<&str> = HEAD.to_vec();
        t.extend([
            "|start",
            "|switch|p1a: Gholdengo|Gholdengo, L50|163/163",
            "|switch|p1b: Garchomp|Garchomp, L50, M|183/183",
            "|switch|p2a: Incineroar|Incineroar, L50, M|170/170",
            "|switch|p2b: Talonflame|Talonflame, L50, M|153/153",
            "|turn|1",
        ]);
        let p = infer_given(&lines(&t), Some(&[[2, 0, 5, 3], [0, 4, 1, 2]])).unwrap();
        assert_eq!(p[0].order, [0, 2, 3, 5]);
        assert_eq!(p[0].completed, [false, false, true, true]);
        assert_eq!(p[1].order, [0, 4, 1, 2]);
        assert_eq!(infer(&lines(&t)).unwrap()[0].order, [0, 2, 1, 3]);
    }

    #[test]
    fn refusals() {
        let mut t: Vec<&str> = HEAD.to_vec();
        t[5] = "|poke|p1|Zoroark-Hisui, L50, M|";
        assert_eq!(infer(&lines(&t)), Err(Refusal::Illusion));
        let mut t: Vec<&str> = HEAD.to_vec();
        t.extend(["|start", "|switch|p1a: Gholdengo|Gholdengo, L50|163/163", "|swap|p1b: Gholdengo|1|[from] move: Ally Switch"]);
        assert_eq!(infer(&lines(&t)), Err(Refusal::AllySwitch));
        assert_eq!(refusal(&lines(&t)), Some(Refusal::AllySwitch));
        assert_eq!(refusal(&lines(&HEAD)), None);
    }
}
