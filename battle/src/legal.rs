//! The legal action set of our side, derived from the Battle alone by one rule that training and live
//! play share (PROJECT.md "Observation features").
//!
//! Action layout (`N_ACTIONS` = 11):
//! - 0..=3: move slot 0..=3 of the active Pokémon, in the set's order (its copied moves while
//!   transformed).
//! - 4..=7: the same move with Mega Evolution.
//! - 8..=10: switch to `picks[0..=2]`, the three Pokémon brought, lead first. The active one is never
//!   legal.
//!
//! When the active Pokémon must Struggle, recharge, or continue a locked or charged move that is not in
//! its slots, action 0 is the only legal action and `Legal::forced` names the move it stands for.
//!
//! The set reflects only what the Battle holds. A restriction the Battle cannot know (an unrevealed
//! trapping ability, for example) is found when the game refuses the choice; the refusal is recorded in
//! `Battle::refused` and the action leaves the set.

use crate::event::{Order, ReqKind, Side};
use crate::items;
use crate::state::*;
use cg_engine::sim::data::*;

/// What action 0 stands for when the active Pokémon has no choice of move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Forced {
    /// No move slot is usable.
    Struggle,
    /// The turn after a move that must recharge.
    Recharge,
    /// A locked or charged move that is not in the Pokémon's move slots.
    Move(MoveId),
}

/// The legal action set for one request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Legal {
    /// `mask[a]` is true when action `a` of the module's action layout may be chosen.
    pub mask: [bool; N_ACTIONS],
    /// The move action 0 stands for, when it is not the move in slot 0.
    pub forced: Option<Forced>,
    /// Switching is blocked: by a trap the Battle knows of, or because the Pokémon must recharge or
    /// continue a locked or charged move.
    pub trapped: bool,
    /// Mega Evolution is available: actions 4..=7 are legal wherever 0..=3 are.
    pub can_mega: bool,
}

impl Legal {
    /// Returns the number of legal actions.
    pub fn count(&self) -> usize {
        self.mask.iter().filter(|x| **x).count()
    }
}

/// Returns the volatile condition with Showdown id `id` on the active Pokémon, if it has it.
fn has_vol(a: &Active, id: &str) -> Option<Vol> {
    a.vols.iter().flatten().find(|v| v.cond.id() == id).copied()
}

/// Returns whether `w` is on the ground, the test Arena Trap needs. Gravity, a working Iron Ball, Smack
/// Down and Ingrain ground it whatever else holds; otherwise a Flying type, Levitate, a working Air
/// Balloon or Magnet Rise keeps it off the ground.
fn grounded(b: &Battle, w: Who) -> bool {
    let a = &b.side(w.side).active;
    let mon = b.mon(w);
    let held = |id: &str| matches!(mon.item, ItemState::Held(i) if i.id() == id) && !ignores_item(b, w);
    if b.field.rooms[R_GRAVITY].is_some() || held("ironball") || has_vol(a, "smackdown").is_some() || has_vol(a, "ingrain").is_some() {
        return true;
    }
    let flying = b.types(w).map_or(false, |t| t.contains(&Type::Flying));
    let levitate = mon.ability.map(|x| x.id()) == Some("levitate");
    !(flying || levitate || held("airballoon") || has_vol(a, "magnetrise").is_some())
}

/// Returns whether the held item of `w` has no effect now: Magic Room is up, or its ability is a Klutz
/// that is not suppressed (by Gastro Acid or a Neutralizing Gas on the field). The engine applies the
/// same test.
pub fn ignores_item(b: &Battle, w: Who) -> bool {
    b.field.rooms[R_MAGICROOM].is_some() || (b.mon(w).ability.map(|x| x.id()) == Some("klutz") && !ability_suppressed(b, w))
}

/// Returns whether the ability of `w` is suppressed as far as the Battle shows: Gastro Acid on it while
/// it is on the field, or the Neutralizing Gas of another active Pokémon that is not itself under Gastro
/// Acid.
fn ability_suppressed(b: &Battle, w: Who) -> bool {
    let gastro = |s: Side| has_vol(&b.side(s).active, "gastroacid").is_some();
    let on_field = b.active(w.side) == Some(w);
    if on_field && gastro(w.side) {
        return true;
    }
    [Side::Own, Side::Opp].iter().any(|&s| b.active(s).map_or(false, |x| x != w && b.mon(x).ability.map(|a| a.id()) == Some("neutralizinggas") && !gastro(s)))
}

/// Returns whether Last Resort cannot be chosen. In Champions the move is disabled while it would fail:
/// the Pokémon has fewer than two moves, or another of its moves has had no PP taken since it entered
/// (`used[j]` is false for slot `j`; see `Active::used`).
///
/// `all_known` says that `moves` is the whole set (our own Pokémon, or an opposing one whose true set is
/// given). When it is false only the revealed moves count and an empty slot blocks nothing.
pub fn last_resort_blocked(moves: &[Option<MoveId>; 4], used: &[bool; 4], all_known: bool) -> bool {
    let n = moves.iter().flatten().count();
    (all_known && n < 2) || (0..4).any(|j| matches!(moves[j], Some(x) if x.id() != "lastresort" && !used[j]))
}

/// Returns whether a held Assault Vest disables `mv`: every status move except Me First.
pub fn vest_blocks(mv: MoveId) -> bool {
    mv.data().category == Category::Status && mv.id() != "mefirst"
}

/// Returns whether our active Pokémon cannot switch because of something the Battle shows: a trapping
/// condition (a trapping move, No Retreat, Ingrain, a binding move, Octolock), Fairy Lock, or a revealed
/// Shadow Tag, Arena Trap or Magnet Pull on the opposing active Pokémon. A Ghost type, a working Shed
/// Shell and Run Away escape all of them.
pub fn trapped(b: &Battle) -> bool {
    let Some(w) = b.active(Side::Own) else { return false };
    let a = &b.side(Side::Own).active;
    let mon = b.mon(w);
    if b.types(w).map_or(false, |t| t.contains(&Type::Ghost)) {
        return false;
    }
    if matches!(mon.item, ItemState::Held(i) if i.id() == "shedshell") && !ignores_item(b, w) {
        return false;
    }
    // In Champions, Run Away escapes every trap.
    if mon.ability.map(|x| x.id()) == Some("runaway") {
        return false;
    }
    if ["trapped", "noretreat", "ingrain"].iter().any(|id| has_vol(a, id).is_some()) {
        return true;
    }
    let foe = b.active(Side::Opp);
    if a.trapped_by.is_some() && a.trapped_by == foe {
        return true;
    }
    for id in ["partiallytrapped", "octolock"] {
        if let Some(v) = has_vol(a, id) {
            if v.by.is_none() || v.by == foe {
                return true;
            }
        }
    }
    if b.field.rooms[R_FAIRYLOCK].map_or(false, |f| b.turn <= f.start.saturating_add(1)) {
        return true;
    }
    if let Some(f) = foe {
        match b.mon(f).ability.map(|x| x.id()) {
            Some("shadowtag") => return mon.ability.map(|x| x.id()) != Some("shadowtag"),
            Some("arenatrap") => return grounded(b, w),
            Some("magnetpull") => return b.types(w).map_or(false, |t| t.contains(&Type::Steel)),
            _ => {}
        }
    }
    false
}

/// Returns the moves of our active Pokémon per slot: the copied moves while it is transformed, else the
/// moves of its set.
fn own_moves(b: &Battle, w: Who) -> [Option<MoveId>; 4] {
    let a = &b.side(Side::Own).active;
    if a.transformed.is_some() {
        a.t_moves
    } else {
        b.mon(w).moves
    }
}

/// Returns whether Disable bars `mv`.
fn disabled(a: &Active, mv: MoveId) -> bool {
    has_vol(a, "disable").map_or(false, |v| v.detail == VolDetail::Move(mv))
}

/// Returns whether Encore bars `mv`: it is not the encored move, and the Pokémon still has that move.
fn encored_off(b: &Battle, w: Who, a: &Active, mv: MoveId) -> bool {
    match has_vol(a, "encore").map(|v| v.detail) {
        Some(VolDetail::Move(e)) => e != mv && own_moves(b, w).contains(&Some(e)),
        _ => false,
    }
}

/// Returns whether Taunt bars `mv`: every status move.
fn taunted(a: &Active, mv: MoveId) -> bool {
    has_vol(a, "taunt").is_some() && mv.data().category == Category::Status
}

/// Returns whether Torment bars `mv`: the move used last, unless that was Struggle.
fn tormented(a: &Active, mv: MoveId) -> bool {
    has_vol(a, "torment").is_some() && a.last_move == Some(mv) && mv != moves::STRUGGLE
}

/// Returns whether the opposing active Pokémon's Imprison seals `mv`: a move it is known to have, or any
/// move when ours has transformed into it.
fn imprisoned(b: &Battle, a: &Active, mv: MoveId) -> bool {
    let Some(f) = b.active(Side::Opp) else { return false };
    let oa = &b.side(Side::Opp).active;
    let theirs = if oa.transformed.is_some() { oa.t_moves } else { b.mon(f).moves };
    // Transformed into the imprisoner, every move we have is one of its moves.
    let copied = a.transformed.is_some() && oa.transformed.is_none() && a.transformed == b.mon(f).form.or(b.mon(f).species);
    has_vol(oa, "imprison").is_some() && (theirs.contains(&Some(mv)) || copied)
}

/// Returns whether a working Choice item or Gorilla Tactics bars `mv`: the Pokémon is locked into another
/// move that it still has.
fn choice_locked(b: &Battle, w: Who, a: &Active, mv: MoveId) -> bool {
    let Some(lock) = a.choice_lock else { return false };
    let mon = b.mon(w);
    let choice = matches!(mon.item, ItemState::Held(i) if i.data().is_choice) && !ignores_item(b, w);
    let gorilla = mon.ability.map(|x| x.id()) == Some("gorillatactics");
    (choice || gorilla) && lock != mv && own_moves(b, w).contains(&Some(lock))
}

/// Returns the restriction on our active Pokémon's move `mv` that the game's move list does not show,
/// if there is one: `disable`, `encore`, `taunt`, `torment`, `imprison` or `choice`. The game lists such
/// a move like any other and refuses it only when it is chosen. The first of these that applies is
/// returned, whatever else also bars the move; `None` when none applies or the Pokémon lacks the move.
pub fn unshown_restriction(b: &Battle, mv: MoveId) -> Option<&'static str> {
    let w = b.active(Side::Own)?;
    if !own_moves(b, w).contains(&Some(mv)) {
        return None;
    }
    let a = &b.side(Side::Own).active;
    if disabled(a, mv) {
        Some("disable")
    } else if encored_off(b, w, a, mv) {
        Some("encore")
    } else if taunted(a, mv) {
        Some("taunt")
    } else if tormented(a, mv) {
        Some("torment")
    } else if imprisoned(b, a, mv) {
        Some("imprison")
    } else if choice_locked(b, w, a, mv) {
        Some("choice")
    } else {
        None
    }
}

/// Returns why move slot `slot` (0..=3) of our active Pokémon cannot be chosen, as a short English
/// label, or `None` when it is usable. The label `refused` marks a slot the game refused at this request.
pub fn move_blocked(b: &Battle, slot: usize) -> Option<&'static str> {
    let w = b.active(Side::Own)?;
    let a = &b.side(Side::Own).active;
    let mon = b.mon(w);
    let Some(mv) = own_moves(b, w)[slot] else { return Some("no move") };
    let d = mv.data();
    if b.pp_left(w)[slot] == Some(0) {
        return Some("no PP");
    }
    if b.refused[slot] {
        return Some("refused");
    }
    if disabled(a, mv) {
        return Some("Disable");
    }
    if encored_off(b, w, a, mv) {
        return Some("Encore");
    }
    if taunted(a, mv) {
        return Some("Taunt");
    }
    if matches!(mon.item, ItemState::Held(i) if i.id() == "assaultvest") && !ignores_item(b, w) && vest_blocks(mv) {
        return Some("Assault Vest");
    }
    if tormented(a, mv) {
        return Some("Torment");
    }
    if has_vol(a, "healblock").is_some() && d.has_flag(flag::HEAL) {
        return Some("Heal Block");
    }
    if has_vol(a, "throatchop").is_some() && d.has_flag(flag::SOUND) {
        return Some("Throat Chop");
    }
    if b.field.rooms[R_GRAVITY].is_some() && d.has_flag(flag::GRAVITY) {
        return Some("Gravity");
    }
    if imprisoned(b, a, mv) {
        return Some("Imprison");
    }
    if choice_locked(b, w, a, mv) {
        return Some("Choice lock");
    }
    if d.has_flag(flag::CANTUSETWICE) && a.last_move == Some(mv) {
        return Some("used last turn");
    }
    // In Champions, Fake Out and First Impression can be chosen only for the first move action after
    // entering.
    if (mv.id() == "fakeout" || mv.id() == "firstimpression") && a.move_actions > 0 {
        return Some("not the first action");
    }
    if mv.id() == "lastresort" && last_resort_blocked(&own_moves(b, w), &a.used, true) {
        return Some("Last Resort");
    }
    None
}

/// Returns the legal actions for a request of kind `kind`, from the Battle only. A `Replace` request
/// allows switches only (after our Revival Blessing: the fainted Pokémon that may come back); a `Turn`
/// request allows the usable moves, their Mega Evolution variants and, unless trapped, the switches.
pub fn legal(b: &Battle, kind: ReqKind) -> Legal {
    let mut out = Legal::default();
    let own = b.side(Side::Own);
    let mut active_slot = own.active.slot;
    if kind == ReqKind::Replace {
        // A replacement asked before the rows of its turn (contracts/LIVE.md section 5, rule 18): the
        // Pokémon our switch this turn named is the one on the field, though no row has shown it yet.
        if let Some(x) = b.ctx.own_switch.filter(|&x| own.now.act == Act::None && active_slot != Some(x)) {
            active_slot = Some(x);
        }
    }
    let can_switch_to = |i: usize| -> bool {
        match b.picks[i] {
            Some(p) => Some(p) != active_slot && !own.team[p as usize].fainted && !b.refused[8 + i],
            None => false,
        }
    };
    if kind == ReqKind::Replace && b.ctx.unread {
        return stale_replace(b);
    }
    if kind == ReqKind::Replace {
        // After our Revival Blessing the choice is which fainted Pokémon comes back.
        let reviving = own.active.slot.is_some() && !own.active.out && own.now.mv.map_or(false, |m| m.id() == "revivalblessing");
        for i in 0..3 {
            out.mask[8 + i] = if reviving {
                b.picks[i].map_or(false, |p| own.team[p as usize].fainted && !b.refused[8 + i])
            } else {
                can_switch_to(i)
            };
        }
        return out;
    }
    let Some(w) = b.active(Side::Own) else {
        // No Pokémon on the field: only a replacement can be chosen.
        for i in 0..3 {
            out.mask[8 + i] = can_switch_to(i);
        }
        return out;
    };
    let a = &own.active;
    let moves = own_moves(b, w);
    let prev_turn = b.turn.saturating_sub(1);
    let locked = match a.lock {
        Lock::Recharge { turn } if turn == prev_turn => Some(Forced::Recharge),
        Lock::Charging { mv: Some(mv), turn, .. } if turn == prev_turn => Some(Forced::Move(mv)),
        // A charge row that named no move: it is our only charging move, if exactly one slot has one.
        Lock::Charging { mv: None, turn, .. } if turn == prev_turn => {
            let mut c = moves.iter().flatten().filter(|m| m.data().has_flag(flag::CHARGE));
            match (c.next(), c.next()) {
                (Some(&m), None) => Some(Forced::Move(m)),
                _ => None,
            }
        }
        Lock::Locked { mv, .. } => Some(Forced::Move(mv)),
        _ => None,
    };
    if let Some(f) = locked {
        out.trapped = true;
        match f {
            Forced::Move(mv) if moves.contains(&Some(mv)) => {
                let i = moves.iter().position(|m| *m == Some(mv)).unwrap();
                out.mask[i] = true;
            }
            f => {
                out.mask[0] = true;
                out.forced = Some(f);
            }
        }
        return out;
    }
    for i in 0..4 {
        out.mask[i] = move_blocked(b, i).is_none();
    }
    if !out.mask[..4].iter().any(|x| *x) {
        out.mask[0] = true;
        out.forced = Some(Forced::Struggle);
    } else {
        let mon = b.mon(w);
        out.can_mega = !own.mega_used
            && !mon.mega
            && match (mon.item, mon.form) {
                (ItemState::Held(it), Some(f)) => items::mega_form(it, f).is_some(),
                _ => false,
            };
        if out.can_mega {
            for i in 0..4 {
                out.mask[4 + i] = out.mask[i];
            }
        }
    }
    out.trapped = trapped(b);
    if !out.trapped {
        for i in 0..3 {
            out.mask[8 + i] = can_switch_to(i);
        }
    }
    out
}

/// Returns the team slot of the Pokémon that a `replace` request replaces when it is asked before any
/// row of its turn: the one our last replacement brought in, else the one our switch this turn named,
/// else the active one.
pub fn on_field(b: &Battle) -> Option<u8> {
    let own = b.side(Side::Own);
    b.ctx.sent_in.or(b.ctx.own_switch.filter(|_| own.now.act == Act::None)).or(own.active.slot)
}

/// Returns the legal set of a `replace` request asked before the rows of its turn (contracts/LIVE.md
/// section 5, rule 18): every brought Pokémon not known to have fainted, except the one on the field.
///
/// A Pokémon that fainted in the unread rows (a second replacement in the same turn) is offered and the
/// game refuses it. After our Revival Blessing the fainted ones are offered too: the request may be the
/// revival's choice or a replacement before we moved, and the game refuses the wrong one. With no one
/// else to offer, the one on the field is offered; with none of those either (all refused at this
/// screen), every one not known to have fainted is offered. A refusal holds for its own replace screen
/// and a `retry` of it, not for a new one.
fn stale_replace(b: &Battle) -> Legal {
    let mut out = Legal::default();
    let own = b.side(Side::Own);
    let field = on_field(b);
    let revival = b.ctx.own_choice == Some(moves::REVIVALBLESSING);
    let open = |i: usize| b.picks[i].map_or(false, |p| !b.refused[8 + i] && (revival || !own.team[p as usize].fainted));
    for i in 0..3 {
        out.mask[8 + i] = open(i) && b.picks[i] != field;
    }
    // The game asks, so someone can come in. With no one else, the one taken to be on the field was
    // dragged out in the unread rows (Red Card, Roar, Dragon Tail).
    if !out.mask[8..].iter().any(|x| *x) {
        for i in 0..3 {
            out.mask[8 + i] = open(i);
        }
    }
    // The set is never empty: every brought Pokémon not known to have fainted (any of them, after our
    // Revival Blessing).
    if !out.mask[8..].iter().any(|x| *x) {
        for i in 0..3 {
            out.mask[8 + i] = b.picks[i].map_or(false, |p| revival || !own.team[p as usize].fainted);
        }
    }
    out
}

/// Returns whether `l` is the set of a `replace` request asked before the rows of its turn: no move is
/// legal and no row has been read since our turn's answer. The Pokémon the Battle has on the field may
/// then have fainted or be leaving.
pub fn replace_unread(b: &Battle, l: &Legal) -> bool {
    b.ctx.unread && !l.mask[..8].iter().any(|x| *x)
}

/// Returns the `Order` that action `action` stands for, or `None` when the action is out of range or
/// not legal in `l`. A forced action 0 gives the forced move (`struggle`, `recharge` or the locked move).
pub fn order_for(b: &Battle, l: &Legal, action: usize) -> Option<Order> {
    if action >= N_ACTIONS || !l.mask[action] {
        return None;
    }
    if action >= 8 {
        let p = b.picks[action - 8]?;
        return Some(Order::Switch { mon: b.side(Side::Own).team[p as usize].species?.id().to_string() });
    }
    if action == 0 {
        match l.forced {
            Some(Forced::Struggle) => return Some(Order::Move { mv: "struggle".into(), mega: false }),
            Some(Forced::Recharge) => return Some(Order::Move { mv: "recharge".into(), mega: false }),
            Some(Forced::Move(mv)) => return Some(Order::Move { mv: mv.id().into(), mega: false }),
            None => {}
        }
    }
    let w = b.active(Side::Own)?;
    let mv = own_moves(b, w)[action % 4]?;
    Some(Order::Move { mv: mv.id().into(), mega: action >= 4 })
}
