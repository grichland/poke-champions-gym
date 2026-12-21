//! The doubles `tower` player (PROJECT.md DD11), modelled on the singles tower: rules in order, the
//! first that fires wins. It reads the seat's view, the decision's mask and, at the right position,
//! the left position's choice this turn (`Decision::partner`). Deterministic; never answers outside
//! the mask.
//!
//! - DT-1 one legal action: it. DT-2 preview: four of six by summed matchup against the opponent's six,
//!   the two best leading. DT-3 replace: the bench member with the best matchup against the foes on the field.
//!
//! A turn, per position (with Mega offered only the Mega variants are candidates):
//! - DT-4 Fake Out on the first turn out, at the foe that threatens most (not one the partner Fake Outs).
//! - DT-5 Protect family when the hits the foes are expected to aim at it (each foe's biggest expected hit
//!   over both own actives) knock it out and one of those foes moves first; never twice in a row.
//! - DT-6 a KO by the estimate, counting the partner's chosen damage: priority moves first, then the KO on
//!   the foe that threatens more; no spread move that hits the ally hard unless it is immune or protecting.
//! - DT-7 Tailwind (not up, no Trick Room, the side slower); DT-8 Trick Room (not up, the side slower).
//! - DT-9 Follow Me / Rage Powder when the partner sets up or is frail. DT-10 Helping Hand when the partner
//!   attacks and this one has no good attack. DT-11 Wide Guard / Quick Guard against a seen spread / priority user.
//! - DT-12 at high HP with no KO near: ally support (Heal Pulse, Pollen Puff on a hurt ally, Coaching,
//!   Decorate) when it has no good attack, then major status (never into an immune or statused target),
//!   setup, screens.
//! - DT-13 the best attack by expected damage share (capped at what the foe has left after the partner's
//!   hit; spread moves count both foes minus the ally; self-KO, recharge and charge turns cost).
//! - DT-14 a switch when no move is useful and a bench member does better. DT-15 the best move left.

use super::layout::{decode, preview_action, DKind, TurnAction, MEGA0, N_TURN, PASS, SWITCH0};
use super::max_damage::{field_view, fighter};
use super::view::{DView, Did, ItemSeen};
use super::{Decision, DoublesPlayer};
use crate::estimate::{estimate_mode, priority, Mode};
use crate::lists::{self, class};
use crate::view::{grounded, outspeeds, speed, Fighter, FieldView};
use crate::Rng;
use cg_engine::sim::data::*;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

/// DT-12: status and setup only at this HP fraction or above.
pub const HIGH_HP: f32 = 0.7;
/// DT-10: an attack below this expected share is not a good attack.
pub const WEAK_ATTACK: f32 = 0.2;
/// DT-9: an ally below this HP fraction is frail.
pub const FRAIL: f32 = 0.4;
/// DT-12: an ally below this HP fraction is worth healing.
pub const HURT: f32 = 0.5;
/// DT-6/DT-13: a spread hit on the ally at or above this fraction is a hard hit.
pub const ALLY_HARD: f32 = 0.35;
/// DT-13: extra cost of knocking out the ally.
pub const ALLY_KO: f32 = 0.5;
/// DT-13: cost of fainting by its own move, on top of the HP it has left.
pub const SELF_KO: f32 = 0.25;
/// DT-13: factor on moves that need a recharge or a charge turn.
pub const SLOW_MOVE: f32 = 0.5;
/// DT-12: setup stops at this stage of the raised stats.
pub const SETUP_CAP: i8 = 2;
/// DT-14: below this best share no move is useful.
pub const USELESS: f32 = 0.05;
/// DT-14: a bench member must beat the active's matchup by this much.
pub const SWITCH_MARGIN: f32 = 0.25;
/// Matchup: bonus for moving first.
pub const SPEED_BONUS: f32 = 0.1;

/// The rules, in the order they are tried.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// DT-1: one legal action.
    Single,
    /// DT-2: team preview.
    Preview,
    /// DT-3: a replacement.
    Replace,
    /// DT-4: Fake Out.
    FakeOut,
    /// DT-5: the Protect family.
    Protect,
    /// DT-6: a KO.
    Ko,
    /// DT-7: Tailwind.
    Tailwind,
    /// DT-8: Trick Room.
    TrickRoom,
    /// DT-9: Follow Me / Rage Powder.
    Redirect,
    /// DT-10: Helping Hand.
    HelpingHand,
    /// DT-11: Wide Guard / Quick Guard.
    Guard,
    /// DT-12: ally support.
    Support,
    /// DT-12: a major status.
    Status,
    /// DT-12: setup.
    Setup,
    /// DT-12: screens.
    Screen,
    /// DT-13: the best attack.
    Attack,
    /// DT-14: a switch.
    Switch,
    /// DT-15: the best move left (or the first legal action).
    Fallback,
}

/// The rule names, in [`Rule`] order.
pub const RULE_NAMES: [&str; 18] = [
    "single", "preview", "replace", "fake_out", "protect", "ko", "tailwind", "trick_room", "redirect", "helping_hand", "guard", "support", "status", "setup",
    "screen", "attack", "switch", "fallback",
];

#[allow(clippy::declare_interior_mutable_const)]
const ZERO: AtomicU64 = AtomicU64::new(0);
/// Process-wide rule counters, by [`Rule`] index.
static FIRED: [AtomicU64; 18] = [ZERO; 18];

/// How often each rule fired in this process (every tower instance together).
pub fn fired() -> Vec<(&'static str, u64)> {
    RULE_NAMES.iter().zip(FIRED.iter()).map(|(n, c)| (*n, c.load(Ordering::Relaxed))).collect()
}

/// Zeroes the process-wide rule counters.
pub fn reset_fired() {
    for c in &FIRED {
        c.store(0, Ordering::Relaxed);
    }
}

/// Moves that fail outside a condition the view can check.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Need {
    FirstTurn,
    UserAsleep,
    TargetAsleep,
    TargetPriority,
    TargetItem,
    Terrain,
    UserFire,
    UserElectric,
    Never,
}

const NEEDS: [(&str, Need); 12] = [
    ("fakeout", Need::FirstTurn),
    ("firstimpression", Need::FirstTurn),
    ("snore", Need::UserAsleep),
    ("sleeptalk", Need::UserAsleep),
    ("dreameater", Need::TargetAsleep),
    ("upperhand", Need::TargetPriority),
    ("poltergeist", Need::TargetItem),
    ("steelroller", Need::Terrain),
    ("burnup", Need::UserFire),
    ("doubleshock", Need::UserElectric),
    ("belch", Need::Never),
    ("focuspunch", Need::Never),
];

/// Abilities that block a major status, as shown.
const STATUS_IMMUNE: [(&str, Status); 12] = [
    ("limber", Status::Par),
    ("insomnia", Status::Slp),
    ("vitalspirit", Status::Slp),
    ("sweetveil", Status::Slp),
    ("waterveil", Status::Brn),
    ("waterbubble", Status::Brn),
    ("thermalexchange", Status::Brn),
    ("immunity", Status::Psn),
    ("pastelveil", Status::Psn),
    ("magmaarmor", Status::Frz),
    ("purifyingsalt", Status::None),
    ("comatose", Status::None),
];

/// Abilities that turn status moves away whatever the status.
const STATUS_BLOCK: [&str; 3] = ["goodasgold", "magicbounce", "leafguard"];

/// Ally moves worth using on a partner (DT-12), by what they need.
#[derive(Clone, Copy, PartialEq, Eq)]
enum AllyUse {
    Heal,
    BoostPhysical,
    BoostAny,
}

const ALLY_MOVES: [(&str, AllyUse); 5] =
    [("healpulse", AllyUse::Heal), ("pollenpuff", AllyUse::Heal), ("floralhealing", AllyUse::Heal), ("coaching", AllyUse::BoostPhysical), ("decorate", AllyUse::BoostAny)];

fn need_of(mv: MoveId) -> Option<Need> {
    let id = mv.data().id;
    NEEDS.iter().find(|x| x.0 == id).map(|x| x.1)
}

fn ally_use(mv: MoveId) -> Option<AllyUse> {
    let id = mv.data().id;
    ALLY_MOVES.iter().find(|x| x.0 == id).map(|x| x.1)
}

/// Protect, Detect, Spiky Shield and the like (stalling moves on the user, Endure left out).
pub fn is_protect(mv: MoveId) -> bool {
    let d = mv.data();
    d.stalling_move && d.target == Target::Self_ && d.id != "endure"
}

fn is_id(mv: MoveId, id: &str) -> bool {
    !mv.is_none() && mv.data().id == id
}

fn damaging(mv: MoveId) -> bool {
    !mv.is_none() && mv.data().category != Category::Status
}

fn spread(t: Target) -> bool {
    matches!(t, Target::AllAdjacentFoes | Target::AllAdjacent)
}

/// A stand-in move per type and category (physical, special) for a foe's unseen moves: accurate, single
/// target, no drawback, power nearest 80.
fn proxies() -> &'static [[MoveId; 2]; 18] {
    static P: OnceLock<[[MoveId; 2]; 18]> = OnceLock::new();
    P.get_or_init(|| {
        let mut out = [[MoveId(0); 2]; 18];
        for (i, d) in MOVES.iter().enumerate() {
            let t = d.ty as usize;
            if i == 0 || t >= 18 || d.category == Category::Status {
                continue;
            }
            let ok = matches!(d.target, Target::Normal | Target::Any | Target::AdjacentFoe)
                && (d.accuracy == 100 || d.accuracy == ACC_ALWAYS)
                && d.multihit == (0, 0)
                && d.selfdestruct == SelfDestruct::No
                && d.flags & (flag::RECHARGE | flag::CHARGE) == 0
                && d.priority == 0
                && (60..=100).contains(&d.base_power)
                && d.damage == FixedDamage::None
                && d.ohko == Ohko::No;
            if !ok {
                continue;
            }
            let c = (d.category == Category::Special) as usize;
            let cur = out[t][c];
            if cur.0 == 0 || (d.base_power as i32 - 80).abs() < (cur.data().base_power as i32 - 80).abs() {
                out[t][c] = MoveId(i as u16);
            }
        }
        out
    })
}

fn exp(field: &FieldView, atk: &Fighter, mv: MoveId, def: &Fighter, spread: bool) -> f32 {
    estimate_mode(field, atk, mv, def, None, Mode { doubles: true, spread }).expected()
}

/// A foe's moves for its threat: those shown, plus a STAB stand-in per type while fewer than four are shown.
fn foe_moves(v: &DView, r: usize) -> Vec<MoveId> {
    let m = &v.sides[1].mons[r];
    let mut out: Vec<MoveId> = m.moves().iter().copied().filter(|&x| damaging(x)).collect();
    if (m.nmoves as usize) < 4 {
        let b = m.form.data().base_stats;
        let c = (b[3] > b[1]) as usize;
        for t in m.types {
            if (t as usize) < 18 {
                let p = proxies()[t as usize][c];
                if p.0 != 0 && !out.contains(&p) {
                    out.push(p);
                }
            }
        }
    }
    out
}

/// The most a foe is expected to deal to `def` in one hit.
fn threat_on(field: &FieldView, foe: &Fighter, moves: &[MoveId], def: &Fighter) -> f32 {
    moves.iter().map(|&mv| exp(field, foe, mv, def, spread(mv.data().target))).fold(0.0, f32::max)
}

fn best_attack(field: &FieldView, atk: &Fighter, moves: &[MoveId], def: &Fighter) -> f32 {
    moves.iter().filter(|&&m| damaging(m) && need_of(m).map_or(true, |n| n == Need::FirstTurn)).map(|&mv| exp(field, atk, mv, def, false)).fold(0.0, f32::max)
}

/// One Pokémon against one foe: the share of the foe's HP it takes per hit (1 at most) less the share of its
/// own HP the foe takes, plus a bonus for moving first. `hp`: own and foe HP fractions.
fn matchup(v: &DView, field: &FieldView, own: usize, foe: usize, hp: (f32, f32)) -> f32 {
    let me = fighter(v, 0, own, false);
    let f = fighter(v, 1, foe, false);
    let off = (best_attack(field, &me, &v.sides[0].mons[own].moves, &f) / hp.1.max(0.01)).min(1.0);
    let def = (threat_on(field, &f, &foe_moves(v, foe), &me) / hp.0.max(0.01)).min(1.0);
    off - def + if outspeeds(&me, &f, field) { SPEED_BONUS } else { 0.0 }
}

fn hp_of(v: &DView, rel: usize, r: usize) -> f32 {
    v.sides[rel].mons[r].hp_pct / 100.0
}

/// Foes to weigh a replacement against: on the field, else every one seen and standing, else all six.
fn foes_to_face(v: &DView) -> Vec<usize> {
    let s = &v.sides[1];
    let on: Vec<usize> = (0..6).filter(|&r| s.mons[r].active() && !s.mons[r].fainted).collect();
    if !on.is_empty() {
        return on;
    }
    let seen: Vec<usize> = (0..6).filter(|&r| s.mons[r].brought && !s.mons[r].fainted).collect();
    if !seen.is_empty() {
        return seen;
    }
    (0..6).collect()
}

/// The own roster index in brought slot `slot`.
fn roster_of_slot(v: &DView, slot: u8) -> Option<usize> {
    v.sides[0].mons.iter().position(|m| m.slot == slot as i8)
}

/// It has not moved since it came in: it neither moved nor was stopped last turn.
fn first_turn_out(v: &DView, r: usize) -> bool {
    !matches!(v.sides[0].last[r], Did::Move { .. } | Did::Cant { .. })
}

fn used_last(v: &DView, r: usize, f: impl Fn(MoveId) -> bool) -> bool {
    matches!(v.sides[0].last[r], Did::Move { mv, .. } if f(mv))
}

/// What the left position chose this turn, as the right position reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Partner {
    Move { mv: MoveId, loc: i8, mega: bool },
    /// the roster index coming in
    Switch(usize),
    Pass,
}

struct Foe {
    r: usize,
    pos: usize,
    hp: f32,
    f: Fighter,
    /// what it is expected to take off the own actives in one turn (each capped at its HP), summed
    threat: f32,
    /// its best expected hit on the Pokémon choosing
    on_me: f32,
    /// what it is expected to deal to the Pokémon choosing with the move a damage maximiser would pick
    /// (its biggest expected hit over both own actives, a spread move counting both)
    aimed: f32,
    moves: Vec<MoveId>,
}

/// The expected damage on `me` of the move and target that deal the most over `me` and `ally`.
fn aimed_at(field: &FieldView, foe: &Fighter, moves: &[MoveId], me: &Fighter, ally: Option<&Fighter>) -> f32 {
    let mut best = (0.0f32, 0.0f32);
    for &mv in moves {
        if spread(mv.data().target) && ally.is_some() {
            let (a, b) = (exp(field, foe, mv, me, true), exp(field, foe, mv, ally.unwrap(), true));
            if a + b > best.0 {
                best = (a + b, a);
            }
            continue;
        }
        let a = exp(field, foe, mv, me, false);
        if a > best.0 {
            best = (a, a);
        }
        if let Some(al) = ally {
            let b = exp(field, foe, mv, al, false);
            if b > best.0 {
                best = (b, 0.0);
            }
        }
    }
    best.1
}

/// One candidate move action: action, target location, move.
#[derive(Clone, Copy)]
struct Cand {
    a: u16,
    loc: i8,
    mv: MoveId,
}

/// A damaging candidate's outcome by the estimate.
struct Hits {
    /// expected share taken off the foes, capped at what each has left
    share: f32,
    /// foes (indices into `foes`) it is expected to knock out
    kos: Vec<usize>,
    ally_hard: bool,
    score: f32,
}

struct Turn<'a> {
    v: &'a DView,
    field: FieldView,
    pos: usize,
    me: usize,
    atk: Fighter,
    hp: f32,
    /// the Pokémon at the ally position after this turn's switches: roster, fighter, HP
    ally: Option<(usize, Fighter, f32)>,
    ally_protects: bool,
    partner: Option<Partner>,
    foes: Vec<Foe>,
    /// what the partner's chosen move is expected to take off each foe (by index into `foes`)
    partner_dmg: Vec<f32>,
    cands: Vec<Cand>,
    first_turn: bool,
}

impl<'a> Turn<'a> {
    fn new(v: &'a DView, d: &Decision, me: usize) -> Turn<'a> {
        let pos = d.pos as usize;
        let field = field_view(v);
        let mega = (MEGA0..SWITCH0).any(|a| d.mask[a as usize]);
        let atk = fighter(v, 0, me, mega);
        let moves = v.sides[0].mons[me].moves;
        let mut cands = Vec::new();
        for a in 0..N_TURN as u16 {
            if !d.mask[a as usize] {
                continue;
            }
            if let Some(TurnAction::Move { slot, loc, mega: m }) = decode(a) {
                if m == mega {
                    cands.push(Cand { a, loc, mv: moves[slot as usize] });
                }
            }
        }
        let partner = d.partner.and_then(|a| {
            Some(match decode(a)? {
                TurnAction::Move { slot, loc, mega } => {
                    let ar = v.own_at(1 - pos)?;
                    Partner::Move { mv: v.sides[0].mons[ar].moves[slot as usize], loc, mega }
                }
                TurnAction::Switch(s) => Partner::Switch(roster_of_slot(v, s)?),
                TurnAction::Pass => Partner::Pass,
            })
        });
        let ally_now = v.own_at(1 - pos).filter(|&r| !v.sides[0].mons[r].fainted);
        let (ally, ally_mega) = match partner {
            Some(Partner::Switch(r)) => (Some(r), false),
            Some(Partner::Move { mega, .. }) => (ally_now, mega),
            _ => (ally_now, false),
        };
        let ally = ally.map(|r| (r, fighter(v, 0, r, ally_mega), hp_of(v, 0, r)));
        let ally_protects = matches!(partner, Some(Partner::Move { mv, .. }) if is_protect(mv));
        let mut foes: Vec<Foe> = Vec::new();
        for r in 0..6 {
            let m = &v.sides[1].mons[r];
            if !m.active() || m.fainted {
                continue;
            }
            let f = fighter(v, 1, r, false);
            let moves = foe_moves(v, r);
            let on_me = threat_on(&field, &f, &moves, &atk);
            let mut threat = on_me.min(hp_of(v, 0, me));
            if let Some((_, af, ah)) = ally {
                threat += threat_on(&field, &f, &moves, &af).min(ah);
            }
            let aimed = aimed_at(&field, &f, &moves, &atk, ally.as_ref().map(|a| &a.1));
            foes.push(Foe { r, pos: m.position as usize, hp: m.hp_pct / 100.0, f, threat, on_me, aimed, moves });
        }
        let mut t = Turn { v, field, pos, me, atk, hp: hp_of(v, 0, me), ally, ally_protects, partner, partner_dmg: vec![0.0; foes.len()], foes, cands, first_turn: first_turn_out(v, me) };
        t.partner_dmg = t.partner_damage();
        t
    }

    fn foe_at(&self, loc: i8) -> Option<usize> {
        if loc <= 0 {
            return None;
        }
        let p = (loc - 1) as usize;
        self.foes.iter().position(|f| f.pos == p)
    }

    /// The foe a single-target move at `loc` lands on (the other foe when that position is empty).
    fn lands_on(&self, loc: i8) -> Option<usize> {
        self.foe_at(loc).or(if self.foes.len() == 1 { Some(0) } else { None })
    }

    fn ally_loc(&self) -> i8 {
        -((1 - self.pos) as i8 + 1)
    }

    fn partner_damage(&self) -> Vec<f32> {
        let mut out = vec![0.0; self.foes.len()];
        let Some(Partner::Move { mv, loc, mega }) = self.partner else { return out };
        let Some(ar) = self.v.own_at(1 - self.pos) else { return out };
        if !damaging(mv) || self.foes.is_empty() {
            return out;
        }
        let atk = fighter(self.v, 0, ar, mega);
        let t = mv.data().target;
        if loc > 0 {
            if let Some(i) = self.lands_on(loc) {
                out[i] = exp(&self.field, &atk, mv, &self.foes[i].f, false);
            }
        } else if spread(t) {
            let n = self.foes.len() + (t == Target::AllAdjacent) as usize;
            for (i, f) in self.foes.iter().enumerate() {
                out[i] = exp(&self.field, &atk, mv, &f.f, n > 1);
            }
        }
        out
    }

    fn left(&self, i: usize) -> f32 {
        (self.foes[i].hp - self.partner_dmg[i]).max(0.0)
    }

    /// Whether a move can work on this foe (or at all, for `None`) by what the view shows.
    fn works(&self, mv: MoveId, foe: Option<usize>) -> bool {
        let me = &self.v.sides[0].mons[self.me];
        if let Some(n) = need_of(mv) {
            let ok = match n {
                Need::FirstTurn => self.first_turn,
                Need::UserAsleep => me.status == Status::Slp,
                Need::TargetAsleep => foe.map_or(false, |i| self.foes[i].f.status == Status::Slp),
                Need::TargetPriority => foe.map_or(false, |i| self.foes[i].moves.iter().any(|&m| damaging(m) && priority(&self.foes[i].f, m, &self.field) > 0)),
                Need::TargetItem => foe.map_or(false, |i| self.v.sides[1].mons[self.foes[i].r].item != ItemSeen::Gone),
                Need::Terrain => self.field.terrain.is_some(),
                Need::UserFire => self.atk.has_type(Type::Fire),
                Need::UserElectric => self.atk.has_type(Type::Electric),
                Need::Never => false,
            };
            if !ok {
                return false;
            }
        }
        if let Some(i) = foe {
            if priority(&self.atk, mv, &self.field) > 0 && self.field.terrain_is("psychicterrain") && grounded(&self.foes[i].f, &self.field) {
                return false;
            }
        }
        true
    }

    /// The outcome of a damaging candidate; None for a status move, one aimed at its own side, one that
    /// cannot work, or nothing to hit.
    fn hits(&self, c: &Cand) -> Option<Hits> {
        let mv = c.mv;
        if !damaging(mv) || c.loc < 0 || self.foes.is_empty() {
            return None;
        }
        let d = mv.data();
        // (foe index, expected, weight)
        let mut on: Vec<(usize, f32, f32)> = Vec::with_capacity(2);
        let mut ally_exp = 0.0;
        let mut ally_hit = false;
        if c.loc > 0 {
            let i = self.lands_on(c.loc)?;
            if !self.works(mv, Some(i)) {
                return None;
            }
            on.push((i, exp(&self.field, &self.atk, mv, &self.foes[i].f, false), 1.0));
        } else if spread(d.target) {
            if !self.works(mv, None) {
                return None;
            }
            ally_hit = d.target == Target::AllAdjacent && self.ally.is_some() && !self.ally_protects;
            let n = self.foes.len() + (d.target == Target::AllAdjacent && self.ally.is_some()) as usize;
            for (i, f) in self.foes.iter().enumerate() {
                on.push((i, exp(&self.field, &self.atk, mv, &f.f, n > 1), 1.0));
            }
            if ally_hit {
                let (_, af, _) = self.ally.as_ref().unwrap();
                ally_exp = exp(&self.field, &self.atk, mv, af, n > 1);
            }
        } else {
            if !self.works(mv, None) {
                return None;
            }
            let w = 1.0 / self.foes.len() as f32;
            for (i, f) in self.foes.iter().enumerate() {
                on.push((i, exp(&self.field, &self.atk, mv, &f.f, false), w));
            }
        }
        let share: f32 = on.iter().map(|&(i, e, w)| w * e.min(self.left(i))).sum();
        let random = on.iter().any(|x| x.2 < 1.0);
        let ko_each: Vec<usize> = on.iter().filter(|&&(i, e, _)| self.left(i) > 0.0 && e >= self.left(i)).map(|x| x.0).collect();
        // a move at a random foe knocks out only when it would knock out either
        let kos = if random && ko_each.len() < on.len() { Vec::new() } else { ko_each };
        let ally_hp = self.ally.as_ref().map_or(1.0, |a| a.2);
        let ally_hard = ally_hit && (ally_exp >= ALLY_HARD || ally_exp >= ally_hp);
        let mut score = share;
        if ally_hit {
            score -= ally_exp.min(ally_hp) + if ally_exp >= ally_hp { ALLY_KO } else { 0.0 };
        }
        if d.selfdestruct != SelfDestruct::No {
            score -= self.hp + SELF_KO;
        }
        let all_out = !on.is_empty() && kos.len() == on.len();
        let slow = d.flags & flag::RECHARGE != 0 || (d.flags & flag::CHARGE != 0 && !self.charge_free(mv));
        if slow && !all_out {
            score *= SLOW_MOVE;
        }
        Some(Hits { share, kos, ally_hard, score })
    }

    /// A charge move that fires at once: Solar Beam in sun, a Power Herb held.
    fn charge_free(&self, mv: MoveId) -> bool {
        let id = mv.data().id;
        (matches!(id, "solarbeam" | "solarblade") && self.field.sun()) || self.atk.it() == "powerherb" || (id == "electroshot" && self.field.rain())
    }

    fn with(&self, f: impl Fn(MoveId) -> bool) -> Vec<Cand> {
        self.cands.iter().copied().filter(|c| f(c.mv)).collect()
    }

    fn partner_uses(&self, f: impl Fn(MoveId) -> bool) -> bool {
        matches!(self.partner, Some(Partner::Move { mv, .. }) if f(mv))
    }

    /// The side is slower: foes outspeed own actives in more pairs than the other way round.
    fn slower(&self) -> bool {
        let mut own = vec![self.atk];
        if let Some((_, af, _)) = self.ally {
            own.push(af);
        }
        let (mut theirs, mut ours) = (0, 0);
        let plain = FieldView { trick_room: false, ..self.field };
        for o in &own {
            for f in &self.foes {
                let (a, b) = (speed(o, &plain), speed(&f.f, &plain));
                if b > a {
                    theirs += 1;
                } else if a > b {
                    ours += 1;
                }
            }
        }
        theirs > ours
    }

    fn ko_near(&self) -> bool {
        self.foes.iter().any(|f| f.on_me >= self.hp)
    }

    /// The foe index of the first legal foe location of a candidate list, best by `key`.
    fn best_at_foe(&self, cs: &[Cand], key: impl Fn(usize) -> f32, ok: impl Fn(&Cand, usize) -> bool) -> Option<u16> {
        let mut best: Option<(f32, u16)> = None;
        for c in cs {
            let Some(i) = self.foe_at(c.loc) else { continue };
            if !ok(c, i) {
                continue;
            }
            let k = key(i);
            if best.map_or(true, |(b, _)| k > b) {
                best = Some((k, c.a));
            }
        }
        best.map(|x| x.1)
    }

    /// The action of a candidate list aimed at the ally if any, else at no target, else the first.
    fn at_ally_or_self(&self, cs: &[Cand]) -> Option<u16> {
        let al = self.ally_loc();
        cs.iter().find(|c| c.loc == al).or_else(|| cs.iter().find(|c| c.loc == 0)).or_else(|| cs.iter().find(|c| c.loc >= 0)).map(|c| c.a)
    }

    fn fake_out(&self) -> Option<u16> {
        if !self.first_turn {
            return None;
        }
        let cs = self.with(|m| is_id(m, "fakeout"));
        let taken = |i: usize| matches!(self.partner, Some(Partner::Move { mv, loc, .. }) if is_id(mv, "fakeout") && self.lands_on(loc) == Some(i));
        self.best_at_foe(
            &cs,
            |i| self.foes[i].threat,
            |c, i| {
                let f = &self.foes[i];
                !taken(i) && f.f.ab() != "innerfocus" && self.works(c.mv, Some(i)) && exp(&self.field, &self.atk, c.mv, &f.f, false) > 0.0
            },
        )
    }

    fn protect(&self, scored: &[(Cand, Hits)]) -> Option<u16> {
        let cs = self.with(is_protect);
        if cs.is_empty() || used_last(self.v, self.me, is_protect) {
            return None;
        }
        let first = |f: &Foe| !outspeeds(&self.atk, &f.f, &self.field);
        // the hits aimed at it knock it out and one of those foes moves first
        let lethal: Vec<usize> = (0..self.foes.len()).filter(|&i| self.foes[i].aimed > 0.0).collect();
        let total: f32 = lethal.iter().map(|&i| self.foes[i].aimed).sum();
        if total < self.hp || !lethal.iter().any(|&i| first(&self.foes[i])) {
            return None;
        }
        // a priority KO on every lethal foe beats hiding
        let prio_ko = |i: usize| scored.iter().any(|(c, h)| h.kos.contains(&i) && priority(&self.atk, c.mv, &self.field) > 0);
        if lethal.iter().all(|&i| prio_ko(i)) {
            return None;
        }
        Some(cs[0].a)
    }

    fn ko(&self, scored: &[(Cand, Hits)]) -> Option<u16> {
        let mut best: Option<((bool, f32, usize, f32), u16)> = None;
        for (c, h) in scored {
            if h.kos.is_empty() || h.ally_hard || (c.mv.data().selfdestruct != SelfDestruct::No && h.kos.len() < 2 && self.hp >= SELF_KO) {
                continue;
            }
            let prio = priority(&self.atk, c.mv, &self.field) > 0;
            let threat = h.kos.iter().map(|&i| self.foes[i].threat).fold(0.0, f32::max);
            let k = (prio, threat, h.kos.len(), h.score);
            let better = match &best {
                None => true,
                Some((b, _)) => k.partial_cmp(b) == Some(std::cmp::Ordering::Greater),
            };
            if better {
                best = Some((k, c.a));
            }
        }
        best.map(|x| x.1)
    }

    fn tailwind(&self) -> Option<u16> {
        let cs = self.with(|m| is_id(m, "tailwind"));
        if cs.is_empty() || self.field.screens[0][3] || self.field.trick_room || self.partner_uses(|m| is_id(m, "tailwind")) || !self.slower() {
            return None;
        }
        self.at_ally_or_self(&cs)
    }

    fn trick_room(&self) -> Option<u16> {
        let cs = self.with(|m| is_id(m, "trickroom"));
        if cs.is_empty() || self.field.trick_room || self.partner_uses(|m| is_id(m, "trickroom")) || !self.slower() {
            return None;
        }
        self.at_ally_or_self(&cs)
    }

    fn redirect(&self) -> Option<u16> {
        let cs = self.with(|m| is_id(m, "followme") || is_id(m, "ragepowder"));
        let Some((ar, af, ah)) = self.ally else { return None };
        if cs.is_empty() || self.hp < HURT || self.ko_near() || self.partner_uses(|m| is_id(m, "followme") || is_id(m, "ragepowder")) {
            return None;
        }
        let setting_up = self.partner_uses(|m| lists::is(m, class::SETUP) || is_id(m, "tailwind") || is_id(m, "trickroom"));
        let threatened = self.foes.iter().any(|f| threat_on(&self.field, &f.f, &f.moves, &af) >= ah);
        let frail = ah < FRAIL || threatened;
        if !(setting_up || frail) || self.v.sides[0].mons[ar].fainted {
            return None;
        }
        // powder: Grass types and Overcoat ignore Rage Powder
        let powder_ok = self.foes.iter().any(|f| !f.f.has_type(Type::Grass) && f.f.ab() != "overcoat");
        cs.iter().find(|c| !is_id(c.mv, "ragepowder") || powder_ok).map(|c| c.a)
    }

    fn helping_hand(&self, best: f32) -> Option<u16> {
        let cs = self.with(|m| is_id(m, "helpinghand"));
        let Some((ar, af, _)) = self.ally else { return None };
        if cs.is_empty() || best >= WEAK_ATTACK {
            return None;
        }
        let attacks = match self.partner {
            Some(Partner::Move { mv, .. }) => damaging(mv),
            Some(_) => false,
            None => self.foes.iter().any(|f| best_attack(&self.field, &af, &self.v.sides[0].mons[ar].moves, &f.f) >= 0.3),
        };
        if !attacks {
            return None;
        }
        self.at_ally_or_self(&cs)
    }

    fn guard(&self) -> Option<u16> {
        let seen_spread = self.foes.iter().any(|f| self.v.sides[1].mons[f.r].moves().iter().any(|&m| damaging(m) && spread(m.data().target)));
        let seen_prio = self.foes.iter().any(|f| self.v.sides[1].mons[f.r].moves().iter().any(|&m| damaging(m) && priority(&f.f, m, &self.field) > 0));
        for (id, seen) in [("wideguard", seen_spread), ("quickguard", seen_prio)] {
            if !seen || used_last(self.v, self.me, |m| is_id(m, id)) || self.partner_uses(|m| is_id(m, id)) {
                continue;
            }
            if let Some(c) = self.cands.iter().find(|c| is_id(c.mv, id)) {
                return Some(c.a);
            }
        }
        None
    }

    fn support(&self) -> Option<u16> {
        let Some((ar, af, ah)) = self.ally else { return None };
        if matches!(self.partner, Some(Partner::Switch(_))) {
            return None;
        }
        let al = self.ally_loc();
        let am = &self.v.sides[0].mons[ar];
        for c in &self.cands {
            let Some(u) = ally_use(c.mv) else { continue };
            let target_ok = c.loc == al || (c.loc == 0 && c.mv.data().target == Target::AllySide);
            if !target_ok {
                continue;
            }
            let ok = match u {
                AllyUse::Heal => ah < HURT && !(is_id(c.mv, "pollenpuff") && af.ab() == "bulletproof"),
                AllyUse::BoostPhysical => am.moves().iter().any(|&m| damaging(m) && m.data().category == Category::Physical) && af.boosts[0] < SETUP_CAP,
                AllyUse::BoostAny => am.moves().iter().any(|&m| damaging(m)) && af.boosts[0].max(af.boosts[2]) < SETUP_CAP,
            };
            if ok {
                return Some(c.a);
            }
        }
        None
    }

    /// Whether a major status from `mv` can land on foe `i`.
    fn status_lands(&self, mv: MoveId, i: usize) -> bool {
        let d = mv.data();
        let f = &self.foes[i].f;
        let st = d.status;
        if f.status != Status::None || self.field.screens[1][4] {
            return false;
        }
        let ab = f.ab();
        if STATUS_BLOCK.contains(&ab) || STATUS_IMMUNE.iter().any(|&(a, s)| a == ab && (s == st || s == Status::None)) {
            return false;
        }
        if d.flags & flag::POWDER != 0 && (f.has_type(Type::Grass) || ab == "overcoat" || f.it() == "safetygoggles") {
            return false;
        }
        if self.atk.ab() == "prankster" && f.has_type(Type::Dark) {
            return false;
        }
        if grounded(f, &self.field) && (self.field.terrain_is("mistyterrain") || (st == Status::Slp && self.field.terrain_is("electricterrain"))) {
            return false;
        }
        if !d.ignore_immunity && !f.types.iter().all(|&t| type_affects(d.ty, t)) {
            return false;
        }
        match st {
            Status::Par => !f.has_type(Type::Electric),
            Status::Brn => !f.has_type(Type::Fire),
            Status::Psn | Status::Tox => !(f.has_type(Type::Poison) || f.has_type(Type::Steel)) || self.atk.ab() == "corrosion",
            Status::Frz => !f.has_type(Type::Ice),
            Status::Slp => true,
            Status::None => false,
        }
    }

    /// Whether the status is worth it on that foe: paralysis on a faster foe, a burn on a physical one.
    fn status_useful(&self, st: Status, i: usize) -> bool {
        let f = &self.foes[i].f;
        match st {
            Status::Par => outspeeds(f, &self.atk, &self.field),
            Status::Brn => f.stats[1] >= f.stats[3],
            _ => true,
        }
    }

    fn status(&self) -> Option<u16> {
        let cs = self.with(|m| !m.is_none() && m.data().category == Category::Status && m.data().status != Status::None && lists::is(m, class::INFLICT));
        self.best_at_foe(&cs, |i| self.foes[i].threat, |c, i| self.status_lands(c.mv, i) && self.status_useful(c.mv.data().status, i))
    }

    fn setup(&self) -> Option<u16> {
        let me = &self.v.sides[0].mons[self.me];
        let phys = me.moves().iter().any(|&m| damaging(m) && m.data().category == Category::Physical);
        let spec = me.moves().iter().any(|&m| damaging(m) && m.data().category == Category::Special);
        for c in &self.cands {
            if !lists::is(c.mv, class::SETUP) || c.loc < 0 && c.loc != -(self.pos as i8 + 1) {
                continue;
            }
            if is_id(c.mv, "bellydrum") && self.hp < 0.9 {
                continue;
            }
            let r = lists::raised(c.mv);
            let useful = (r[0] && phys) || (r[2] && spec) || (r[4] && (phys || spec));
            let room = (0..7).filter(|&k| r[k]).any(|k| self.atk.boosts[k] < SETUP_CAP);
            if useful && room {
                return Some(c.a);
            }
        }
        None
    }

    fn screen(&self) -> Option<u16> {
        let (mut phys, mut spec) = (0u32, 0u32);
        for f in &self.foes {
            phys += f.f.stats[1] as u32;
            spec += f.f.stats[3] as u32;
        }
        let want = |id: &str| match id {
            "reflect" => phys >= spec,
            "lightscreen" => spec >= phys,
            "auroraveil" => self.field.snow(),
            _ => false,
        };
        for c in &self.cands {
            let d = c.mv.data();
            if !lists::is(c.mv, class::SCREEN) || self.v.sides[0].has_cond(d.side_condition) || !want(d.id) {
                continue;
            }
            return Some(c.a);
        }
        None
    }

    /// DT-14: switch to the bench member with the best matchup when it beats the active's by a margin.
    fn switch(&self, d: &Decision) -> Option<u16> {
        let face: Vec<usize> = self.foes.iter().map(|f| f.r).collect();
        if face.is_empty() {
            return None;
        }
        let sum = |own: usize| -> f32 { self.foes.iter().map(|f| matchup(self.v, &self.field, own, f.r, (hp_of(self.v, 0, own), f.hp))).sum() };
        let now = sum(self.me);
        let mut best: Option<(f32, u16)> = None;
        for s in 0..4u16 {
            let a = SWITCH0 + s;
            if !d.mask[a as usize] {
                continue;
            }
            let Some(r) = roster_of_slot(self.v, s as u8) else { continue };
            let m = sum(r);
            if best.map_or(true, |(b, _)| m > b) {
                best = Some((m, a));
            }
        }
        best.filter(|&(m, _)| m > now + SWITCH_MARGIN).map(|x| x.1)
    }
}

/// Counts one firing of `r`.
fn hit(r: Rule) {
    FIRED[r as usize].fetch_add(1, Ordering::Relaxed);
}

/// DT-4 to DT-15 for one position's turn decision.
fn choose_turn(v: &DView, d: &Decision) -> (u16, Rule) {
    let legal: Vec<u16> = (0..N_TURN as u16).filter(|&a| d.mask[a as usize]).collect();
    if legal.len() <= 1 {
        return (legal.first().copied().unwrap_or(PASS), Rule::Single);
    }
    let Some(me) = v.own_at(d.pos as usize) else { return (legal[0], Rule::Fallback) };
    let t = Turn::new(v, d, me);
    if let Some(a) = t.fake_out() {
        return (a, Rule::FakeOut);
    }
    let scored: Vec<(Cand, Hits)> = t.cands.iter().filter_map(|c| t.hits(c).map(|h| (*c, h))).collect();
    if let Some(a) = t.protect(&scored) {
        return (a, Rule::Protect);
    }
    if let Some(a) = t.ko(&scored) {
        return (a, Rule::Ko);
    }
    if let Some(a) = t.tailwind() {
        return (a, Rule::Tailwind);
    }
    if let Some(a) = t.trick_room() {
        return (a, Rule::TrickRoom);
    }
    if let Some(a) = t.redirect() {
        return (a, Rule::Redirect);
    }
    let mut best: Option<(f32, u16)> = None;
    for (c, h) in &scored {
        if h.ally_hard {
            continue;
        }
        if best.map_or(true, |(b, _)| h.score > b) {
            best = Some((h.score, c.a));
        }
    }
    let best_share = scored.iter().filter(|(_, h)| !h.ally_hard).map(|(_, h)| h.share).fold(0.0, f32::max);
    if let Some(a) = t.helping_hand(best_share) {
        return (a, Rule::HelpingHand);
    }
    if let Some(a) = t.guard() {
        return (a, Rule::Guard);
    }
    if t.hp >= HIGH_HP && !t.ko_near() {
        if let Some(a) = (best_share < WEAK_ATTACK).then(|| t.support()).flatten() {
            return (a, Rule::Support);
        }
        if let Some(a) = t.status() {
            return (a, Rule::Status);
        }
        if let Some(a) = t.setup() {
            return (a, Rule::Setup);
        }
        if let Some(a) = t.screen() {
            return (a, Rule::Screen);
        }
    }
    if let Some((s, a)) = best {
        if s >= USELESS {
            return (a, Rule::Attack);
        }
    }
    if let Some(a) = t.switch(d) {
        return (a, Rule::Switch);
    }
    if let Some((_, a)) = best {
        return (a, Rule::Fallback);
    }
    // nothing damaging: a move not aimed at the ally, else anything legal
    let a = legal.iter().copied().find(|&a| matches!(decode(a), Some(TurnAction::Move { loc, .. }) if loc >= 0)).unwrap_or(legal[0]);
    (a, Rule::Fallback)
}

/// DT-3: the replacement with the best matchup against the foes to face.
fn choose_replace(v: &DView, d: &Decision) -> (u16, Rule) {
    let legal: Vec<u16> = (0..N_TURN as u16).filter(|&a| d.mask[a as usize]).collect();
    if legal.len() <= 1 {
        return (legal.first().copied().unwrap_or(PASS), Rule::Single);
    }
    let field = field_view(v);
    let face = foes_to_face(v);
    let mut best: Option<(f32, u16)> = None;
    for s in 0..4u16 {
        let a = SWITCH0 + s;
        if !d.mask[a as usize] {
            continue;
        }
        let Some(r) = roster_of_slot(v, s as u8) else { continue };
        let m: f32 = face.iter().map(|&f| matchup(v, &field, r, f, (hp_of(v, 0, r), hp_of(v, 1, f).max(0.01)))).sum();
        if best.map_or(true, |(b, _)| m > b) {
            best = Some((m, a));
        }
    }
    (best.map(|x| x.1).unwrap_or(legal[0]), Rule::Replace)
}

/// DT-2: the four picks (two leads first) by summed matchup against the opponent's six.
pub fn preview_picks(v: &DView) -> [u8; 4] {
    let field = FieldView::default();
    let mut scored: Vec<(f32, usize)> = (0..6).map(|i| ((0..6).map(|f| matchup(v, &field, i, f, (1.0, 1.0))).sum(), i)).collect();
    scored.sort_by(|x, y| y.0.partial_cmp(&x.0).unwrap_or(std::cmp::Ordering::Equal).then(x.1.cmp(&y.1)));
    [scored[0].1 as u8, scored[1].1 as u8, scored[2].1 as u8, scored[3].1 as u8]
}

/// The action and the rule that chose it.
pub fn decide(v: &DView, d: &Decision) -> (u16, Rule) {
    match d.kind {
        DKind::Preview => (preview_action(preview_picks(v)).unwrap_or(0), Rule::Preview),
        DKind::Turn => choose_turn(v, d),
        DKind::Replace => choose_replace(v, d),
    }
}

/// The doubles `tower` player (see the module header).
#[derive(Default, Clone, Copy, Debug)]
pub struct TowerDoubles;

impl DoublesPlayer for TowerDoubles {
    fn name(&self) -> &'static str {
        "tower"
    }
    fn choose(&mut self, v: &DView, d: &Decision, _rng: &mut Rng) -> u16 {
        let (a, r) = decide(v, d);
        // Never outside the mask.
        let a = if (a as usize) < d.mask.len() && d.mask[a as usize] { a } else { d.first_legal().unwrap_or(PASS) };
        hit(r);
        a
    }
}
