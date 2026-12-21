//! What one seat of a doubles game knows (PROJECT.md DD6): its own side in full; of the opponent the six species at
//! preview, the Pokémon seen so far and, for each, the moves, item and ability the game has shown, its form,
//! HP as a percentage, status, boosts, the volatiles the game shows and its position; the field with the
//! turn each condition was seen to start; what each Pokémon did in the last turn. Kept by the environment
//! from the State (what the game shows of it at any time) and the log rows of each step. No belief
//! tracking: unknown opposing stats follow the singles players' fixed rule (neutral nature, no stat points).
//!
//! Illusion: an opposing Pokémon that enters disguised (`disguised_as`) is shown as the Pokémon it imitates
//! (that one's row: seen, on the field, with the HP, status and boosts the game shows); what it shows while
//! disguised goes to that row. When the disguise breaks, that row is put back as it was and the Illusion
//! user becomes seen, with what it showed while disguised. A disguised Pokémon that faints is shown as the
//! one it imitated fainting.
//!
//! An open view (`preview_open`, perfect information) fills both teams from their sets and reads every
//! seen Pokémon of either side from the State, on the field or not; a member of the other side not yet
//! seen keeps its preview fill. It applies no disguise and also keeps the open-only `DMon` facts.

use crate::view::{build_stats, neutral_stats};
use cg_engine::sim::battle::STRUGGLE;
use cg_engine::sim::data::*;
use cg_engine::sim::doubles::chooses_target;
use cg_engine::sim::log::{vol_start_show, Fx, ItemWhat, Row, SideWhat, VolShow, Who};
use cg_engine::sim::options::MonSpec;
use cg_engine::sim::state::{State, MAX_ACTIVE, MAX_TEAM};

/// Team size at preview.
pub const ROSTER: usize = 6;
/// Volatiles kept per Pokémon on the field.
pub const MAX_VOLS: usize = 12;
/// Side conditions, rooms and remembered start turns kept per scope.
pub const MAX_CONDS: usize = 12;

/// An item as the seat knows it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ItemSeen {
    /// Not shown yet.
    #[default]
    Unknown,
    /// Holds this item.
    Held(ItemId),
    /// Known to hold nothing (own without an item, or used up, eaten, knocked off).
    Gone,
}

/// What a Pokémon did in a turn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Did {
    /// Nothing seen.
    #[default]
    Nothing,
    /// A move; `target` its target as (0 own side / 1 opponent, roster index).
    Move { mv: MoveId, target: Option<(u8, u8)> },
    /// Came in by its side's choice.
    Switch,
    /// Could not move (`why` as the row gives it).
    Cant { why: Fx, mv: MoveId },
}

/// One Pokémon as the seat knows it. Roster index = its place in the team at preview.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DMon {
    /// as at preview
    pub species: SpeciesId,
    /// as shown now (Mega, other forms, Transform)
    pub form: SpeciesId,
    /// own: picked; opponent: seen in play
    pub brought: bool,
    /// own: brought slot (switch action 40 + slot); -1 not brought or opponent
    pub slot: i8,
    /// 0 left, 1 right; -1 not on the field
    pub position: i8,
    /// own only (0 for the opponent)
    pub hp: u16,
    /// own only (0 for the opponent)
    pub maxhp: u16,
    /// percent: own exact, opponent as the game shows it (whole, rounded up)
    pub hp_pct: f32,
    /// fainted
    pub fainted: bool,
    /// major status as shown
    pub status: Status,
    /// shown types now on the field; the form's otherwise
    pub types: [Type; 2],
    /// hp, atk, def, spa, spd, spe: own exact, opponent by the fixed rule for its form
    pub stats: [u16; 6],
    /// own: the move slots now; opponent: the moves shown, in the order shown
    pub moves: [MoveId; 4],
    /// how many entries of `moves` are used
    pub nmoves: u8,
    /// own only: PP left and the slot's maximum (a ruleset's PP change and Transform included)
    pub pp: [u8; 4],
    /// own only: each slot's maximum PP
    pub max_pp: [u8; 4],
    /// the item as known
    pub item: ItemSeen,
    /// own, or shown; None when unknown
    pub ability: Option<AbilityId>,
    /// it has Mega Evolved
    pub mega: bool,
    /// on the field only
    pub boosts: [i8; 7],
    /// volatiles shown, on the field only; the first `nvols` are used
    pub vols: [Cond; MAX_VOLS],
    /// how many entries of `vols` are used
    pub nvols: u8,
    // written in an open view only (default otherwise)
    /// on the field, not fainted, and no move tried since it came in (a first-turn move works)
    pub first_turn: bool,
    /// on the field: protecting moves that worked in a row as the engine counts them (1..3; 0 none)
    pub protect_run: u8,
    /// own, locked into a move of its slots: the target location the engine keeps (0 none or no target)
    pub kept_loc: i8,
    /// the game's own flag: the Mega form it can still Mega Evolve into
    pub can_mega: Option<SpeciesId>,
    /// own: the set's nature and stat points (Mega form stats)
    pub nature: u8,
    /// own: the set's stat points (hp, atk, def, spa, spd, spe)
    pub evs: [u8; 6],
}

impl DMon {
    /// The moves known.
    pub fn moves(&self) -> &[MoveId] {
        &self.moves[..self.nmoves as usize]
    }
    /// The volatiles shown.
    pub fn vols(&self) -> &[Cond] {
        &self.vols[..self.nvols as usize]
    }
    /// It is on the field.
    pub fn active(&self) -> bool {
        self.position >= 0
    }
    /// Adds a shown move, once, up to four.
    fn reveal_move(&mut self, mv: MoveId) {
        if mv.is_none() || self.moves().contains(&mv) || self.nmoves as usize >= 4 {
            return;
        }
        self.moves[self.nmoves as usize] = mv;
        self.nmoves += 1;
    }
}

/// A condition with what it holds and the turn it was seen to start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CondSeen {
    /// The condition (NONE for an empty entry).
    pub c: Cond,
    /// Layers (hazards), else 0 or 1.
    pub layers: u8,
    /// The turn it was seen to start.
    pub since: u16,
}

/// Start turns of conditions shown by rows, kept until the condition is gone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Since {
    e: [(Cond, u16); MAX_CONDS],
    n: u8,
}

impl Since {
    fn set(&mut self, c: Cond, t: u16) {
        self.remove(c);
        if (self.n as usize) < MAX_CONDS {
            self.e[self.n as usize] = (c, t);
            self.n += 1;
        }
    }
    fn get(&self, c: Cond) -> Option<u16> {
        self.e[..self.n as usize].iter().find(|x| x.0 == c).map(|x| x.1)
    }
    fn remove(&mut self, c: Cond) {
        let n = self.n as usize;
        if let Some(i) = self.e[..n].iter().position(|x| x.0 == c) {
            self.e.copy_within(i + 1..n, i);
            self.n -= 1;
        }
    }
    /// keeps only the conditions in `keep`
    fn retain(&mut self, keep: &[Cond]) {
        let mut out = Since::default();
        for &(c, t) in &self.e[..self.n as usize] {
            if keep.contains(&c) {
                out.set(c, t);
            }
        }
        *self = out;
    }
}

/// One side as the seat knows it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DSideView {
    /// by roster index
    pub mons: [DMon; ROSTER],
    /// side conditions (Reflect, Tailwind, hazards, ...)
    pub conds: [CondSeen; MAX_CONDS],
    /// how many entries of `conds` are used
    pub nconds: u8,
    /// per position: Wish, Future Sight, Healing Wish, Revival Blessing
    pub slot_conds: [[Cond; 4]; MAX_ACTIVE],
    /// the side has Mega Evolved this game
    pub mega_used: bool,
    /// what each Pokémon did in the last turn played, by roster index
    pub last: [Did; ROSTER],
    /// which Pokémon Mega Evolved in the last turn played, by roster index
    pub last_mega: [bool; ROSTER],
    since: Since,
}

impl DSideView {
    /// The side conditions up.
    pub fn conds(&self) -> &[CondSeen] {
        &self.conds[..self.nconds as usize]
    }
    /// The roster index standing at a position.
    pub fn at(&self, pos: usize) -> Option<usize> {
        self.mons.iter().position(|m| m.position == pos as i8)
    }
    /// Side condition `c` is up.
    pub fn has_cond(&self, c: Cond) -> bool {
        self.conds().iter().any(|x| x.c == c)
    }
}

/// One seat's view of a doubles game. `sides[0]` is its own side, `sides[1]` the opponent's.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DView {
    /// The seat (0 or 1).
    pub seat: u8,
    /// Perfect information (`preview_open`): the other side is read as the own side is, without
    /// disguise.
    pub open: bool,
    /// The turn number.
    pub turn: u16,
    /// Own side, then the opponent's.
    pub sides: [DSideView; 2],
    /// The weather (`c` NONE when there is none).
    pub weather: CondSeen,
    /// The terrain (`c` NONE when there is none).
    pub terrain: CondSeen,
    /// Trick Room, Gravity, Magic Room, Wonder Room, ...
    pub rooms: [CondSeen; 5],
    /// How many entries of `rooms` are used.
    pub nrooms: u8,
    /// engine slot -> roster index, by side (0 own, 1 opponent); -1 not seen
    roster_of: [[i8; MAX_TEAM]; 2],
    /// a Pokémon transformed since it came in (its moves then are not its own), by side and engine slot
    transformed: [[bool; MAX_TEAM]; 2],
    field_since: Since,
    /// what each Pokémon did in the turn being played, by side and roster index
    cur: [[Did; ROSTER]; 2],
    cur_mega: [[bool; ROSTER]; 2],
    /// opposing Pokémon on the field under Illusion, by engine slot
    disguise: [Disguise; MAX_TEAM],
}

/// An opposing Illusion user shown as another: that one's roster index and its row before the disguise.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Disguise {
    on: bool,
    as_roster: u8,
    before: DMon,
}

/// The engine slot the Pokémon of `side` at engine slot `slot`, which entered during the step that wrote
/// `rows`, is shown as under Illusion: the last Pokémon after it in its side's party order that has not
/// fainted (Showdown's onBeforeSwitchIn), read from the State after the step. Only while the disguise was
/// up: it still is, the rows end it, or it fainted; and only when that Pokémon is not on the field itself.
pub fn disguised_as(s: &State, side: usize, slot: usize, rows: &[Row]) -> Option<usize> {
    let sd = &s.sides[side];
    let m = &sd.mons[slot];
    if m.base_ability != abilities::ILLUSION || sd.pos_of_slot(slot).is_none() {
        return None;
    }
    let ended = |r: &Row| matches!(*r, Row::VolatileEnd { p, by: Fx::Ability(a), .. } if a == abilities::ILLUSION && p == (side as u8, slot as u8));
    if !(m.illusion || m.fainted || rows.iter().any(ended)) {
        return None;
    }
    let order = s.order(side);
    let i = order.iter().position(|&x| x as usize == slot)?;
    let t = order[i + 1..].iter().rev().map(|&x| x as usize).find(|&x| !sd.mons[x].fainted)?;
    sd.pos_of_slot(t).is_none().then_some(t)
}

/// The opponent's HP as the game shows it: a whole percent, rounded up, 0 only when fainted and 100 only
/// when full.
pub fn opp_pct(hp: u16, max: u16) -> f32 {
    if hp == 0 || max == 0 {
        return 0.0;
    }
    let p = ((hp as u64 * 100 + max as u64 - 1) / max as u64).max(1);
    if p >= 100 && hp < max {
        99.0
    } else {
        p.min(100) as f32
    }
}

fn form_types(sp: SpeciesId) -> [Type; 2] {
    sp.data().types
}

/// A Pokémon's row from its set, as at team preview.
fn fill_set(m: &mut DMon, s: &MonSpec) {
    m.species = s.species;
    m.form = s.species;
    m.slot = -1;
    m.position = -1;
    m.stats = build_stats(s.species, s.nature, s.evs);
    m.hp = m.stats[0];
    m.maxhp = m.stats[0];
    m.hp_pct = 100.0;
    m.types = form_types(s.species);
    m.moves = s.moves;
    m.nmoves = s.nmoves;
    m.item = if s.item.is_none() { ItemSeen::Gone } else { ItemSeen::Held(s.item) };
    m.ability = Some(s.ability);
    for k in 0..s.nmoves as usize {
        m.pp[k] = s.moves[k].data().max_pp;
        m.max_pp[k] = m.pp[k];
    }
}

/// The move slot of a locked Pokémon's move `mv` (`State::locked_move`) at position `pos` and the target
/// location the engine keeps: the two-turn move's own location, else the last one used; 0 for a move that
/// takes none. None when its slots lack the move.
pub fn kept_target(s: &State, side: usize, pos: usize, slot: usize, mv: MoveId) -> Option<(u8, i8)> {
    let sd = &s.sides[side];
    let m = &sd.mons[slot];
    let i = m.moves().iter().position(|ms| ms.id == mv && !mv.is_none())?;
    let kept = sd.pos[pos].vol(conds::TWOTURNMOVE).map(|v| v.data).filter(|&l| l != 0).unwrap_or(m.last_move_tloc);
    let loc = if chooses_target(mv.data().target) && (-2..=2).contains(&kept) { kept } else { 0 };
    Some((i as u8, loc))
}

/// The engine's run of protecting moves from its counter (3, 9, 27 and more).
fn protect_run(counter: i16) -> u8 {
    match counter {
        c if c >= 27 => 3,
        c if c >= 9 => 2,
        _ => 1,
    }
}

/// Abilities whose HP row is on their holder while `of` names another Pokémon (the move's user, the Fling
/// user, the attacker that made it eat a resist Berry). Other abilities' rows name their holder in `of`
/// (Hospitality, Rough Skin, Liquid Ooze) or name no one.
fn row_on_holder(a: AbilityId) -> bool {
    use abilities as A;
    matches!(a, A::WATERABSORB | A::VOLTABSORB | A::DRYSKIN | A::EARTHEATER | A::CHEEKPOUCH)
}

impl DView {
    /// The view at team preview: own team in full, the opponent's six species.
    pub fn preview(seat: u8, own: &[MonSpec; ROSTER], opp: &[MonSpec; ROSTER]) -> DView {
        let mut v = DView { seat, roster_of: [[-1; MAX_TEAM]; 2], ..DView::default() };
        for (i, s) in own.iter().enumerate() {
            fill_set(&mut v.sides[0].mons[i], s);
        }
        for (i, s) in opp.iter().enumerate() {
            let m = &mut v.sides[1].mons[i];
            m.species = s.species;
            m.form = s.species;
            m.slot = -1;
            m.position = -1;
            m.stats = neutral_stats(s.species);
            m.hp_pct = 100.0;
            m.types = form_types(s.species);
        }
        v
    }

    /// The open view at team preview: both teams in full from their sets. A member of the other side is
    /// read from the State once it has been seen; until then its row stays this fill.
    pub fn preview_open(seat: u8, own: &[MonSpec; ROSTER], opp: &[MonSpec; ROSTER]) -> DView {
        let mut v = DView::preview(seat, own, opp);
        v.open = true;
        for (rel, team) in [(0, own), (1, opp)] {
            for (i, s) in team.iter().enumerate() {
                let m = &mut v.sides[rel].mons[i];
                fill_set(m, s);
                // the engine's canMegaEvo at the start
                m.can_mega = s.item.data().mega_stone.iter().find(|(from, _)| *from == s.species).map(|(_, to)| *to);
                if rel == 0 {
                    m.nature = s.nature;
                    m.evs = s.evs;
                }
            }
        }
        v
    }

    /// The game started: own picks (roster indices by brought slot) and the leads' rows.
    pub fn start(&mut self, s: &State, own_picks: [u8; 4], opp_picks: [u8; 4], rows: &[Row]) {
        for (slot, &r) in own_picks.iter().enumerate() {
            self.roster_of[0][slot] = r as i8;
            let m = &mut self.sides[0].mons[r as usize];
            m.brought = true;
            m.slot = slot as i8;
        }
        self.update(s, opp_picks, rows);
    }

    fn rel(&self, side: u8) -> usize {
        (side != self.seat) as usize
    }

    /// The roster index of a Pokémon a row names (under Illusion, the one it is shown as); an opposing one
    /// becomes seen.
    fn roster(&mut self, w: Who, opp_picks: &[u8; 4]) -> (usize, usize) {
        let rel = self.rel(w.0);
        let slot = w.1 as usize % MAX_TEAM;
        if rel == 1 && self.disguise[slot].on {
            return (1, self.disguise[slot].as_roster as usize);
        }
        if self.roster_of[rel][slot] < 0 {
            // only the opponent's: own slots are known from the start
            let r = opp_picks[slot];
            self.roster_of[rel][slot] = r as i8;
            self.sides[rel].mons[r as usize].brought = true;
        }
        (rel, self.roster_of[rel][slot] as usize)
    }

    fn mon(&mut self, w: Who, opp_picks: &[u8; 4]) -> &mut DMon {
        let (rel, r) = self.roster(w, opp_picks);
        &mut self.sides[rel].mons[r]
    }

    /// The holder named by a row's cause: `of` when the row names one, else the Pokémon itself.
    fn holder(p: Who, of: Option<Who>) -> Who {
        of.unwrap_or(p)
    }

    fn set_item(&mut self, w: Who, it: ItemSeen, op: &[u8; 4]) {
        let rel = self.rel(w.0);
        let m = self.mon(w, op);
        if rel == 1 {
            m.item = it;
        }
    }

    fn set_ability(&mut self, w: Who, ab: AbilityId, op: &[u8; 4]) {
        let rel = self.rel(w.0);
        let m = self.mon(w, op);
        if rel == 1 {
            m.ability = Some(ab);
        }
    }

    fn reveal(&mut self, w: Who, mv: MoveId, op: &[u8; 4]) {
        let rel = self.rel(w.0);
        if rel == 0 || mv.is_none() || mv == moves::STRUGGLE || self.transformed[rel][w.1 as usize % MAX_TEAM] {
            return;
        }
        self.mon(w, op).reveal_move(mv);
    }

    fn did(&mut self, w: Who, d: Did, op: &[u8; 4]) {
        let (rel, r) = self.roster(w, op);
        if self.cur[rel][r] == Did::Nothing {
            self.cur[rel][r] = d;
        }
    }

    /// One step's rows, then what the State shows now. `opp_picks`: the opponent's roster index by brought
    /// slot, read only for a Pokémon a row has just shown.
    pub fn update(&mut self, s: &State, opp_picks: [u8; 4], rows: &[Row]) {
        let op = &opp_picks;
        for r in rows {
            self.row(s, r, op, rows);
        }
        self.refresh(s);
    }

    fn row(&mut self, s: &State, r: &Row, op: &[u8; 4], rows: &[Row]) {
        let t = self.turn;
        match *r {
            Row::Turn(n) => {
                self.turn = n;
                for rel in 0..2 {
                    self.sides[rel].last = self.cur[rel];
                    self.sides[rel].last_mega = self.cur_mega[rel];
                }
                self.cur = Default::default();
                self.cur_mega = Default::default();
            }
            Row::Enter { p, forced } => {
                let rel = self.rel(p.0);
                self.transformed[rel][p.1 as usize % MAX_TEAM] = false;
                if rel == 1 && !self.open {
                    self.disguise_on(s, p, op, rows);
                }
                if !forced {
                    self.did(p, Did::Switch, op);
                } else {
                    self.roster(p, op);
                }
            }
            Row::Withdraw { p, .. } => {
                let rel = self.rel(p.0);
                self.transformed[rel][p.1 as usize % MAX_TEAM] = false;
                let d = &mut self.disguise[p.1 as usize % MAX_TEAM];
                if rel == 1 && d.on {
                    // it leaves as what it was shown as
                    d.on = false;
                    let m = &mut self.sides[1].mons[d.as_roster as usize];
                    m.position = -1;
                    m.nvols = 0;
                    m.boosts = [0; 7];
                    m.types = form_types(m.form);
                }
            }
            Row::VolatileEnd { p, by: Fx::Ability(a), .. } if a == abilities::ILLUSION => {
                if self.rel(p.0) == 1 {
                    self.disguise_off(p, op);
                }
                self.set_ability(p, a, op);
            }
            Row::Move { p, mv, target, called_by, .. } => {
                if called_by == Fx::None {
                    self.reveal(p, mv, op);
                }
                let tg = target.map(|w| {
                    let (rel, r) = self.roster(w, op);
                    (rel as u8, r as u8)
                });
                self.did(p, Did::Move { mv, target: tg }, op);
            }
            Row::Prepare { p, mv } => {
                self.reveal(p, mv, op);
                self.did(p, Did::Move { mv, target: None }, op);
            }
            Row::Cant { p, why, mv } => {
                if mv != STRUGGLE_ID {
                    self.reveal(p, mv, op);
                }
                self.did(p, Did::Cant { why, mv }, op);
            }
            Row::Volatile { p, c, detail, .. } => {
                if let cg_engine::sim::log::Detail::Move(mv) = detail {
                    if c == conds::DISABLE || c == conds::ENCORE {
                        self.reveal(p, mv, op);
                    }
                }
                self.roster(p, op);
            }
            Row::Pp { p, mv, .. } => self.reveal(p, mv, op),
            // Skill Swap between foes shows both abilities (Showdown's -activate names them)
            Row::Once { p: Some(u), fx: Fx::Move(mv), of: Some(t) } if mv == moves::SKILLSWAP && u.0 != t.0 => {
                for w in [u, t] {
                    let ab = s.sides[w.0 as usize].mons[w.1 as usize % MAX_TEAM].ability;
                    self.set_ability(w, ab, op);
                }
            }
            Row::Hp { p, before, after, cause, of } => {
                self.roster(p, op);
                match cause {
                    // an item that healed is the healed one's (Shell Bell's row names the Pokémon hit)
                    Fx::Item(i) if after > before => self.set_item(p, ItemSeen::Held(i), op),
                    Fx::Item(i) => self.set_item(Self::holder(p, of), ItemSeen::Held(i), op),
                    Fx::Ability(a) if row_on_holder(a) => self.set_ability(p, a, op),
                    Fx::Ability(a) => self.set_ability(Self::holder(p, of), a, op),
                    _ => {}
                }
            }
            Row::Status { p, st, by, of, .. } => {
                self.mon(p, op).status = st;
                match by {
                    Fx::Item(i) => self.set_item(Self::holder(p, of), ItemSeen::Held(i), op),
                    Fx::Ability(a) => self.set_ability(Self::holder(p, of), a, op),
                    _ => {}
                }
            }
            Row::Cure { p, by, .. } => {
                self.mon(p, op).status = Status::None;
                if let Fx::Item(i) = by {
                    self.set_item(p, ItemSeen::Held(i), op);
                }
            }
            Row::Boost { p, by, .. } => {
                self.roster(p, op);
                if let Fx::Item(i) = by {
                    self.set_item(p, ItemSeen::Held(i), op);
                }
            }
            Row::Ability { p, ab, .. } => self.set_ability(p, ab, op),
            Row::AbilityChange { p, to, .. } => self.set_ability(p, to, op),
            Row::Item { p, item, what, .. } => {
                let it = match what {
                    ItemWhat::Used | ItemWhat::Removed => ItemSeen::Gone,
                    ItemWhat::Activated | ItemWhat::Received | ItemWhat::Found => ItemSeen::Held(item),
                };
                self.set_item(p, it, op);
            }
            Row::MegaStone { p, stone } => self.set_item(p, ItemSeen::Held(stone), op),
            Row::Mega { p, form } => {
                let (rel, r) = self.roster(p, op);
                self.cur_mega[rel][r] = true;
                let m = self.mon(p, op);
                m.mega = true;
                if rel == 1 {
                    let ab = form.data().abilities[0];
                    if ab.0 != 0 {
                        m.ability = Some(ab);
                    }
                }
                self.sides[rel].mega_used = true;
            }
            Row::Transform { p, .. } => {
                let rel = self.rel(p.0);
                self.transformed[rel][p.1 as usize % MAX_TEAM] = true;
            }
            Row::Weather { w, by, of } => {
                if !w.is_none() {
                    self.field_since.set(w, t);
                }
                if let (Fx::Ability(a), Some(h)) = (by, of) {
                    self.set_ability(h, a, op);
                }
            }
            Row::Field { c, start, by, of } => {
                if start {
                    self.field_since.set(c, t);
                } else {
                    self.field_since.remove(c);
                }
                if let (Fx::Ability(a), Some(h)) = (by, of) {
                    self.set_ability(h, a, op);
                }
            }
            Row::Side { side, c, what, .. } => {
                let rel = self.rel(side);
                match what {
                    SideWhat::Start => self.sides[rel].since.set(c, t),
                    SideWhat::End => self.sides[rel].since.remove(c),
                    SideWhat::Acted => {}
                }
            }
            _ => {}
        }
    }

    /// What the State shows now: HP, status, forms, positions, boosts, shown volatiles, the field.
    fn refresh(&mut self, s: &State) {
        let open = self.open;
        for side in 0..2usize {
            let rel = self.rel(side as u8);
            let sd = &s.sides[side];
            let shown_as = |d: &Disguise| d.on.then_some(d.as_roster as i8);
            let claimed: [Option<i8>; MAX_TEAM] = std::array::from_fn(|k| if rel == 1 { shown_as(&self.disguise[k]) } else { None });
            for slot in 0..s.team_n as usize {
                let disguised = claimed[slot];
                let r = disguised.unwrap_or(self.roster_of[rel][slot]);
                if r < 0 || (disguised.is_none() && claimed.contains(&Some(r))) {
                    continue;
                }
                let m = &sd.mons[slot];
                let pos = sd.pos_of_slot(slot);
                if disguised.is_some() && pos.is_none() {
                    // off the field: shown leaving (or fainted) as what it imitated
                    self.disguise[slot].on = false;
                }
                let v = &mut self.sides[rel].mons[r as usize];
                v.position = pos.map_or(-1, |p| p as i8);
                // an opposing Pokémon off the field shows what it showed when it left (Regenerator heals
                // unseen); its status changes only by the rows that show it
                if rel == 1 && pos.is_none() && !m.fainted && !open {
                    v.nvols = 0;
                    v.boosts = [0; 7];
                    v.types = form_types(v.form);
                    continue;
                }
                v.fainted = m.fainted;
                v.status = m.status;
                if disguised.is_none() {
                    v.form = m.species;
                }
                if open {
                    let on = pos.filter(|_| !m.fainted);
                    v.first_turn = on.is_some() && m.active_move_actions == 0;
                    v.protect_run = on.and_then(|p| sd.pos[p].vol(conds::STALL)).map_or(0, |x| protect_run(x.counter));
                    let kept = if rel == 0 { on.and_then(|p| s.locked_move((side, slot)).and_then(|mv| kept_target(s, side, p, slot, mv))) } else { None };
                    v.kept_loc = kept.map_or(0, |k| k.1);
                    v.can_mega = m.can_mega;
                }
                if rel == 0 || open {
                    v.hp = m.hp;
                    v.maxhp = m.maxhp;
                    v.hp_pct = if m.maxhp == 0 { 0.0 } else { m.hp as f32 * 100.0 / m.maxhp as f32 };
                    v.stats = [m.maxhp, m.stats[0], m.stats[1], m.stats[2], m.stats[3], m.stats[4]];
                    v.nmoves = m.nmoves;
                    for k in 0..4 {
                        v.moves[k] = m.moves[k].id;
                        v.pp[k] = m.moves[k].pp;
                        v.max_pp[k] = m.moves[k].max_pp;
                    }
                    v.item = if m.item.is_none() { ItemSeen::Gone } else { ItemSeen::Held(m.item) };
                    v.ability = Some(m.ability);
                    v.mega = m.species.data().is_mega;
                } else {
                    v.hp_pct = opp_pct(m.hp, m.maxhp);
                    v.stats = neutral_stats(v.form);
                }
                v.nvols = 0;
                match pos {
                    Some(p) => {
                        v.boosts = m.boosts;
                        let mut ty = [Type::Typeless; 2];
                        ty[..m.ntypes as usize].copy_from_slice(&m.types[..m.ntypes as usize]);
                        v.types = if disguised.is_some() { form_types(v.form) } else { ty };
                        for x in sd.pos[p].volatiles() {
                            // Commander's activation shows both sides of it; it ends when Dondozo faints
                            let shown = vol_start_show(x.id) != VolShow::Silent || x.id == conds::COMMANDING || x.id == conds::COMMANDED;
                            if shown && (v.nvols as usize) < MAX_VOLS {
                                v.vols[v.nvols as usize] = x.id;
                                v.nvols += 1;
                            }
                        }
                    }
                    None => {
                        v.boosts = [0; 7];
                        v.types = form_types(v.form);
                    }
                }
            }
            let turn = self.turn;
            let sv = &mut self.sides[rel];
            // an open view: the game's own record only (a listed Mega species of an unseen member is not read)
            sv.mega_used = sv.mega_used || sd.mega_spent || (!open && sd.mons[..s.team_n as usize].iter().any(|m| m.species.data().is_mega));
            let ids: Vec<Cond> = sd.conds().iter().map(|c| c.id).collect();
            sv.since.retain(&ids);
            sv.nconds = 0;
            for c in sd.conds() {
                if (sv.nconds as usize) < MAX_CONDS {
                    let since = match sv.since.get(c.id) {
                        Some(t) => t,
                        None => {
                            sv.since.set(c.id, turn);
                            turn
                        }
                    };
                    sv.conds[sv.nconds as usize] = CondSeen { c: c.id, layers: c.layers, since };
                    sv.nconds += 1;
                }
            }
            for p in 0..MAX_ACTIVE {
                let mut out = [Cond::default(); 4];
                for (k, c) in sd.pos[p].slot_conds().iter().take(4).enumerate() {
                    out[k] = c.id;
                }
                sv.slot_conds[p] = out;
            }
        }
        let f = &s.field;
        let mut present: Vec<Cond> = Vec::with_capacity(8);
        for c in [f.weather.id, f.terrain.id] {
            if !c.is_none() {
                present.push(c);
            }
        }
        for x in &f.pseudo[..f.npseudo as usize] {
            present.push(x.id);
        }
        self.field_since.retain(&present);
        let turn = self.turn;
        let seen = |c: Cond, fs: &mut Since| -> CondSeen {
            if c.is_none() {
                return CondSeen::default();
            }
            let since = fs.get(c).unwrap_or_else(|| {
                fs.set(c, turn);
                turn
            });
            CondSeen { c, layers: 0, since }
        };
        self.weather = seen(f.weather.id, &mut self.field_since);
        self.terrain = seen(f.terrain.id, &mut self.field_since);
        self.nrooms = 0;
        for x in &f.pseudo[..(f.npseudo as usize).min(5)] {
            self.rooms[self.nrooms as usize] = seen(x.id, &mut self.field_since);
            self.nrooms += 1;
        }
        for k in self.nrooms as usize..5 {
            self.rooms[k] = CondSeen::default();
        }
    }

    /// An opposing Pokémon enters: under Illusion it is shown as the Pokémon it imitates.
    fn disguise_on(&mut self, s: &State, p: Who, op: &[u8; 4], rows: &[Row]) {
        let slot = p.1 as usize % MAX_TEAM;
        self.disguise[slot].on = false;
        // the imitated Pokémon itself comes in: the one already on the field under its name is found out
        for k in 0..MAX_TEAM {
            if self.disguise[k].on && self.disguise[k].as_roster == op[slot] {
                self.disguise_off((p.0, k as u8), op);
            }
        }
        let Some(t) = disguised_as(s, p.0 as usize, slot, rows) else { return };
        let r = op[t] as usize;
        self.disguise[slot] = Disguise { on: true, as_roster: r as u8, before: self.sides[1].mons[r] };
        self.sides[1].mons[r].brought = true;
    }

    /// The disguise breaks: the imitated Pokémon's row is put back, and what was shown under its name goes
    /// to the Illusion user, now seen.
    fn disguise_off(&mut self, p: Who, op: &[u8; 4]) {
        let slot = p.1 as usize % MAX_TEAM;
        let d = self.disguise[slot];
        if !d.on {
            return;
        }
        self.disguise[slot].on = false;
        let x = d.as_roster as usize;
        let shown = self.sides[1].mons[x];
        self.sides[1].mons[x] = d.before;
        let (_, z) = self.roster(p, op);
        let zm = &mut self.sides[1].mons[z];
        for &mv in shown.moves() {
            if !d.before.moves().contains(&mv) {
                zm.reveal_move(mv);
            }
        }
        if shown.item != d.before.item {
            zm.item = shown.item;
        }
        if shown.ability != d.before.ability {
            zm.ability = shown.ability;
        }
        zm.status = shown.status;
        if self.cur[1][x] != Did::Nothing {
            self.cur[1][z] = self.cur[1][x];
            self.cur[1][x] = Did::Nothing;
        }
    }

    /// The rooms and field-wide conditions up.
    pub fn rooms(&self) -> &[CondSeen] {
        &self.rooms[..self.nrooms as usize]
    }

    /// Room `c` is up.
    pub fn has_room(&self, c: Cond) -> bool {
        self.rooms().iter().any(|x| x.c == c)
    }

    /// The own roster index at a position.
    pub fn own_at(&self, pos: usize) -> Option<usize> {
        self.sides[0].at(pos)
    }

    /// The opponent's roster index at a position.
    pub fn opp_at(&self, pos: usize) -> Option<usize> {
        self.sides[1].at(pos)
    }
}

const STRUGGLE_ID: MoveId = moves::STRUGGLE;
const _: u8 = STRUGGLE;
