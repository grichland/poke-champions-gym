//! The builder's checks on one tape, against the engine's replay of it: the built State at every decision
//! field by field (with the table's classes), and the tape's snapshot of it as the rig compares it.

use super::follower::{Example, TapeIn};
use crate::build::build;
use crate::diff::all_diffs;
use crate::follow::Step;
use crate::follow::Kind;
use cg_engine::sim::data::NO_OVERRIDES;
use cg_engine::sim::doubles::{DSideOptions, PosKind, PosOptions};
use cg_engine::sim::data::conds;
use cg_engine::sim::state::{ActionKind, State};
use rig::doubles::{first_diff, snapshot, step_rows};
use rig::json::Json;
use std::collections::BTreeMap;

/// The play check's sample: a tape is in it when this hash of its name, seeded, falls in the first quarter.
pub const PLAY_SEED: u64 = 0x9e37_79b9_7f4a_7c15;

fn in_play_sample(label: &str) -> bool {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ PLAY_SEED;
    for b in label.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h % 4 == 0
}

#[derive(Clone, Debug, Default)]
/// The counts of the builder's checks, summed over tapes.
pub struct StateCounts {
    pub decisions: usize,
    pub built: usize,
    pub build_errors: usize,
    /// Decisions with no difference outside the exemptions.
    pub equal: usize,
    /// Differing paths by field: mismatches, and those under an exemption.
    pub by_field: BTreeMap<String, usize>,
    pub exempt: BTreeMap<String, usize>,
    /// Differing paths under a proposed rule (still mismatches).
    pub proposed: BTreeMap<String, usize>,
    /// Paths at a fill whose exemption did not hold (outside its condition or bound; still mismatches).
    pub outside: BTreeMap<String, usize>,
    pub play_outside: BTreeMap<String, usize>,
    /// Fills of a hidden target location that left no real location (-2, -1, 1, 2) in the built State.
    pub tloc_placeholder: usize,
    /// Options: positions compared, and differing parts by name.
    pub opt_positions: usize,
    pub opt_equal: usize,
    pub opt_by_field: BTreeMap<String, usize>,
    /// Options parts at a position a fill names (a lock no line settles), by the fill's name.
    pub opt_exempt: BTreeMap<String, usize>,
    /// Showdown's request as a second oracle: parts compared and differing, for the built State and (to
    /// check the projection) for the engine's own
    pub oracle_compared: usize,
    pub oracle_built: BTreeMap<String, usize>,
    pub oracle_truth: BTreeMap<String, usize>,
    /// Request parts that differ only by a fill, by the fill's exemption.
    pub oracle_exempt: BTreeMap<String, usize>,
    /// Request entries of a move the options hold disabled by a hidden effect, compared as Showdown shows them
    /// (usable), for the built State and the engine's own.
    pub oracle_hidden_built: usize,
    pub oracle_hidden_truth: usize,
    /// Positions of the request not compared, by reason.
    pub oracle_skipped: BTreeMap<String, usize>,
    /// Decisions the Follower gave with no record (none is built or compared).
    pub no_record: usize,
    /// Play: tapes in the sample, steps played and equal, mid-turn replaces skipped, step errors, paths.
    pub play_tapes: usize,
    pub play_steps: usize,
    pub play_equal: usize,
    pub play_skipped_mid: usize,
    pub play_errors: usize,
    pub play_by_field: BTreeMap<String, usize>,
    pub play_exempt: BTreeMap<String, usize>,
    pub play_proposed: BTreeMap<String, usize>,
    /// The rig's snapshot of the built State against the engine's: equal, and disagreeing with `all_diffs`
    /// (the snapshot differs where no path does).
    pub snap_equal: usize,
    pub snap_disagree: usize,
    /// Repeat: tapes read twice, and those whose steps, records or built States differ.
    pub repeat_tapes: usize,
    pub repeat_differ: usize,
    /// Each fill rule of the builder: times it set a value, and times that value equalled the engine's.
    pub fill_rules: BTreeMap<String, (usize, usize)>,
    /// HP shown as a percent: Pokémon checked, and those whose fill came from no value of the build
    pub hp_checked: usize,
    pub hp_empty_fill: usize,
    /// Damage amounts filled from a percent log: checked against what the two logged percents allow, and the
    /// engine's amount outside that range.
    pub damage_checked: usize,
    pub damage_outside: usize,
}

/// The table's exemptions: a rule and the fields it covers. `mon.speed` is exempt only where every input of
/// speed is equal (`speed_inputs_differ`).
pub const EXEMPT: [(&str, &str); 1] = [("speed-order numbers set by the engine from the built State, every input of speed equal", "mon.speed")];

/// The fields of a Pokémon that speed is computed from.
const SPEED_INPUTS: [&str; 10] = ["mon.stats", "mon.boosts", "mon.status", "mon.item", "mon.ability", "mon.ab_flags", "mon.ab_data", "mon.species", "mon.transformed", "mon.is_active"];

/// An input of the speed at `at` (a Pokémon's place) differs: its own fields, a volatile or side condition of
/// its side, or the field.
fn speed_inputs_differ(all: &[crate::diff::Diff], at: &str) -> bool {
    let side = at.split(' ').next().unwrap_or("");
    all.iter().any(|d| {
        (SPEED_INPUTS.contains(&d.field) && (d.at == at || d.at.starts_with(&format!("{} ", at))))
            || ((d.field.starts_with("vol.") || d.field == "pos.volatiles" || d.field.starts_with("side.conds")) && d.at.split(' ').next() == Some(side))
            || d.field.starts_with("field.")
    })
}

/// The table's rule for the queue at a replace in the middle of a turn: Residual only.
pub const EXEMPT_MID_QUEUE: &str = "the queue at a replace in the middle of a turn (Residual only; Residual queued in both)";
/// A flinch on a Pokémon that leaves at a replace in the middle of a turn: no line shows it, and it has no
/// effect because the Pokémon leaves.
pub const EXEMPT_FLINCH_LEAVING: &str = "a flinch on a Pokémon that leaves at a replace in the middle of a turn";
/// A side condition's order made after a failed item swap with a hidden target, in a game where that fill was
/// made: its rank follows the fill.
pub const EXEMPT_ORDER_AFTER_SWAP: &str = "a side condition's order made after a failed item swap with a hidden target";
/// An ability or item order made after a failed item swap with a hidden target, outside the fill's own side:
/// its rank follows the place of the swap's unknown stamp, so it is compared by its order against every known
/// entry (the candidates' item orders left out). Equal so: counted on its own line, not a mismatch.
pub const RELATIVE_AFTER_SWAP: &str = "an ability or item order made after a failed item swap with a hidden target, on the other side, compared by the relative order of the known entries";
/// The same where a known entry stands in another order against it (a mismatch, must be 0).
pub const OUT_KNOWN_ORDER: &str = "a known pair of effect orders in another relative order after a failed item swap with a hidden target";
/// The turn-start flags a lock sets (the trap, the other moves disabled) under a rampage lock taken as ended
/// whose user fainted, was forced out or saw the game end first: exempt with the lock, counted by flag.
pub fn gone_flag_name(field: &str) -> String {
    let flag = if field == "mon.trapped" { "trapped" } else { "disabled" };
    format!("{}, flag {}", crate::build::fill_text(crate::build::LOCK_GONE), flag)
}
/// The table's rule for Substitute: full when made, exempt afterwards.
pub const EXEMPT_SUB_HP: &str = crate::build::SUB_HIT;

/// The table's exemptions set by a rule of the builder at a Pokémon's brought slot, with the field each
/// covers there. A hidden target location runs to the Pokémon's next move line (the engine never resets it);
/// the turn-start flags only while the Pokémon is off the field.
pub const EXEMPT_FILLS: [(&str, &str); 8] = [
    (crate::build::TLOC_NOT_SHOWN, "mon.last_move_tloc"),
    (crate::build::TLOC_DRAWN, "mon.last_move_tloc"),
    (crate::build::TLOC_KEPT, "mon.last_move_tloc"),
    (crate::build::STALE_FLAGS, "mon.moves.disabled"),
    (crate::build::STALE_FLAGS, "mon.moves.disabled_hidden"),
    (crate::build::STALE_FLAGS, "mon.trapped"),
    (crate::build::STALE_FLAGS, "mon.trap_hidden"),
    (crate::build::SUB_DEALT, "mon.last_damage"),
];

/// The location of a lock whose target the engine draws again at each use (a rampage, Uproar): the draw does
/// not read it unless the user has Stalwart or Propeller Tail.
pub const TLOC_RANDOM_LOCK: &str = crate::build::RANDOM_LOCK;
/// The same location during a recharge turn: the recharge hits no one.
pub const TLOC_RECHARGE: &str = crate::build::RECHARGE_LOCK;
/// The same location when the user has Stalwart or Propeller Tail: the draw reads it, so it is no exemption.
pub const TLOC_LOCK_READ: &str = "a random-target lock's stored location, read by Stalwart or Propeller Tail";

/// Where a fill's exemption did not hold, by case (these paths stay mismatches).
pub const OUT_LOCK_ONE: &str = "a hidden location under a lock in one State only";
pub const OUT_LOCK_READS: &str = "a hidden location under a lock whose next use reads it";
pub const OUT_STALE_ON: &str = "turn-start flags of a Pokémon on the field in a State compared";
pub const OUT_LEAST_ABOVE: &str = "a smallest-not-ruled-out fill above the engine's value";
pub const OUT_PP_BOUND: &str = "a PP fill outside its bound (one point per use with a hidden target)";
pub const OUT_SPEED_SAME: &str = "a speed the builder's own update gives as the engine stored it";
pub const OUT_MID_QUEUE: &str = "the queue at a replace in the middle of a turn with no reading of the rest of the turn, Residual not alone in both";
/// A queue entry at a replace in the middle of a turn whose move no line of the rest of the turn shows.
pub const QUEUE_UNSHOWN: &str = "a queued move action at a replace in the middle of a turn that no later line shows (its move, location and priority)";
pub const OUT_SUB_BOUND: &str = "a Substitute hit's damage outside its bound (1 to the Substitute's HP)";

/// The lock on the Pokémon at a brought slot, as the engine reads the stored location at its next use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lock {
    /// A recharge turn.
    Recharge,
    /// A target drawn again at each use; whether the user's ability makes the draw read the stored location.
    Random(bool),
    /// A charging move whose own kept location is set (the stored one is not read).
    Charge,
    /// Any other lock: the next use reads the stored location.
    Reads,
}

fn lock_of(st: &State, side: usize, slot: usize) -> Option<Lock> {
    let pos = st.sides[side].pos_of_slot(slot)?;
    let mv = st.locked_move((side, slot))?;
    if mv.is_none() {
        return Some(Lock::Recharge);
    }
    if mv.data().target == cg_engine::sim::data::Target::RandomNormal || mv == cg_engine::sim::data::moves::UPROAR {
        let ab = st.sides[side].mons[slot].ability;
        return Some(Lock::Random(ab == cg_engine::sim::data::abilities::STALWART || ab == cg_engine::sim::data::abilities::PROPELLERTAIL));
    }
    let p = &st.sides[side].pos[pos];
    if p.volatiles[..p.nvolatiles as usize].iter().any(|v| v.id == conds::TWOTURNMOVE && v.data != 0) {
        return Some(Lock::Charge);
    }
    Some(Lock::Reads)
}

/// The Pokémon at a brought slot is off the field.
fn off_field(st: &State, side: usize, slot: usize) -> bool {
    st.sides[side].pos_of_slot(slot).is_none()
}

/// A volatile at a position is a charging move's: its two-turn state, or the move's own condition.
fn charge_vol(at: &str) -> bool {
    let id = at.rsplit(' ').next().unwrap_or("");
    id == conds::TWOTURNMOVE.id() || cg_engine::sim::data::MoveId::from_id(id).map_or(false, |m| m.data().has_flag(cg_engine::sim::data::flag::CHARGE))
}

impl StateCounts {
    /// Adds another tally's counts.
    pub fn merge(&mut self, o: StateCounts) {
        self.decisions += o.decisions;
        self.built += o.built;
        self.build_errors += o.build_errors;
        self.equal += o.equal;
        for (k, v) in o.by_field {
            *self.by_field.entry(k).or_default() += v;
        }
        for (k, v) in o.exempt {
            *self.exempt.entry(k).or_default() += v;
        }
        for (k, v) in o.proposed {
            *self.proposed.entry(k).or_default() += v;
        }
        add(&mut self.outside, o.outside);
        add(&mut self.play_outside, o.play_outside);
        self.tloc_placeholder += o.tloc_placeholder;
        self.opt_positions += o.opt_positions;
        self.opt_equal += o.opt_equal;
        add(&mut self.opt_by_field, o.opt_by_field);
        add(&mut self.opt_exempt, o.opt_exempt);
        self.oracle_compared += o.oracle_compared;
        add(&mut self.oracle_built, o.oracle_built);
        add(&mut self.oracle_truth, o.oracle_truth);
        add(&mut self.oracle_exempt, o.oracle_exempt);
        self.oracle_hidden_built += o.oracle_hidden_built;
        self.oracle_hidden_truth += o.oracle_hidden_truth;
        add(&mut self.oracle_skipped, o.oracle_skipped);
        self.no_record += o.no_record;
        self.play_tapes += o.play_tapes;
        self.play_steps += o.play_steps;
        self.play_equal += o.play_equal;
        self.play_skipped_mid += o.play_skipped_mid;
        self.play_errors += o.play_errors;
        add(&mut self.play_by_field, o.play_by_field);
        add(&mut self.play_exempt, o.play_exempt);
        add(&mut self.play_proposed, o.play_proposed);
        self.snap_equal += o.snap_equal;
        self.snap_disagree += o.snap_disagree;
        self.repeat_tapes += o.repeat_tapes;
        self.repeat_differ += o.repeat_differ;
        for (k, (a, b)) in o.fill_rules {
            let e = self.fill_rules.entry(k).or_default();
            e.0 += a;
            e.1 += b;
        }
        self.hp_checked += o.hp_checked;
        self.hp_empty_fill += o.hp_empty_fill;
        self.damage_checked += o.damage_checked;
        self.damage_outside += o.damage_outside;
    }
    /// Every count of the built-State comparison that must be 0.
    pub fn mismatches(&self) -> usize {
        self.by_field.values().sum::<usize>() + self.build_errors + self.no_record + self.damage_outside + self.tloc_placeholder
    }
    /// Options differing between the built State and the engine's.
    pub fn opt_mismatches(&self) -> usize {
        self.opt_by_field.values().sum::<usize>()
    }
    /// Showdown request parts differing from the built State's.
    pub fn oracle_mismatches(&self) -> usize {
        self.oracle_built.values().sum::<usize>()
    }
    /// Steps played from the built State that differ from the engine's, and step errors.
    pub fn play_mismatches(&self) -> usize {
        self.play_by_field.values().sum::<usize>() + self.play_errors
    }
}

fn add(a: &mut BTreeMap<String, usize>, b: BTreeMap<String, usize>) {
    for (k, v) in b {
        *a.entry(k).or_default() += v;
    }
}

/// Differences sorted into the table's exemptions, proposals (still counted) and mismatches.
/// `a` is the built State and `b` the one it is compared with; a fill's exemption holds only while both
/// States allow it and inside its bound. Where it does not, the path stays a mismatch and is counted in
/// `outside` by case.
#[allow(clippy::too_many_arguments)]
pub fn classify(all: Vec<crate::diff::Diff>, fills: &[crate::build::Fill], exempt: &mut BTreeMap<String, usize>, proposed: &mut BTreeMap<String, usize>, outside: &mut BTreeMap<String, usize>, mid: Option<&State>, a: &State, b: &State) -> Vec<crate::diff::Diff> {
    use crate::build::{DRAWN_LEAST, PRESSURE_UNSEEN, SLEEP_LEAST, STALE_FLAGS};
    let mut out = Vec::new();
    let residual = |s: &State| s.queue.as_slice().iter().any(|x| x.kind == ActionKind::Residual);
    let all_ref = all.clone();
    let mut ex = |k: &str| *exempt.entry(k.to_string()).or_default() += 1;
    let mut off = |k: &str| *outside.entry(k.to_string()).or_default() += 1;
    let num = |x: &str| x.trim().parse::<i64>().ok();
    for d in all {
        if let Some(b) = mid {
            // only where the builder had no reading of the rest of the turn
            if d.field.starts_with("queue.") && residual(a) && residual(b) && fills.iter().any(|f| f.rule == crate::build::MID_QUEUE) {
                ex(EXEMPT_MID_QUEUE);
                continue;
            }
            if d.field == "pos.volatiles" && d.a == "[]" && d.b == format!("{:?}", [conds::FLINCH]) && leaving_at(a, &d.at) && leaving_at(b, &d.at) {
                ex(EXEMPT_FLINCH_LEAVING);
                continue;
            }
        }
        // an order made after a failed item swap with a hidden target: its rank follows the swap's fill
        let swap = fills.iter().filter(|f| f.rule == crate::build::TRICK_UNSEEN).map(|f| f.cap).min();
        let after_swap = swap.map_or(false, |s| order_value(&d.a).map_or(false, |v| v > s) && order_value(&d.b).map_or(false, |v| v > s));
        if d.field == "side.conds.order" && after_swap {
            ex(EXEMPT_ORDER_AFTER_SWAP);
            continue;
        }
        let cov: Vec<&crate::build::Fill> = fills.iter().filter(|f| fill_covers(f, &d)).collect();
        // on the other side, compared by the relative order of the known entries (the swap's unknown stamp left
        // out)
        if cov.is_empty() && (d.field == "mon.ab_order" || d.field == "mon.item_order") && after_swap {
            if known_order_same(a, b, &d, fills) {
                ex(RELATIVE_AFTER_SWAP);
                continue;
            }
            off(OUT_KNOWN_ORDER);
            out.push(d);
            continue;
        }
        let gone_flags = (d.field == "mon.trapped" || d.field == "mon.moves.disabled")
            && fills.iter().any(|f| f.rule == crate::build::LOCK_GONE && f.mv.map_or(false, |k| at_fill(&d.at, f.side, k)));
        // exempt with the lock taken as ended, by flag
        if cov.is_empty() && gone_flags {
            ex(&gone_flag_name(d.field));
            continue;
        }
        if let Some(f) = cov.first() {
            let (side, slot) = (f.side as usize, f.at as usize);
            match f.rule {
                r if r == STALE_FLAGS => {
                    if off_field(a, side, slot) && off_field(b, side, slot) {
                        ex(crate::build::fill_text(r));
                    } else {
                        off(OUT_STALE_ON);
                        out.push(d);
                    }
                }
                _ if d.field == "mon.last_move_tloc" => match (lock_of(a, side, slot), lock_of(b, side, slot)) {
                    (None, None) | (Some(Lock::Charge), Some(Lock::Charge)) => ex(crate::build::fill_text(f.rule)),
                    (Some(Lock::Recharge), Some(Lock::Recharge)) => ex(crate::build::fill_text(TLOC_RECHARGE)),
                    (Some(Lock::Random(false)), Some(Lock::Random(false))) => ex(crate::build::fill_text(TLOC_RANDOM_LOCK)),
                    // drawn while a commanding Pokémon on the foe side kept every line from showing it
                    (Some(Lock::Random(true)), Some(Lock::Random(true))) if f.cap == 1 && (f.rule == crate::build::TLOC_DRAWN || f.rule == crate::build::TLOC_KEPT) => {
                        ex(crate::build::fill_text(crate::build::COMMANDING_DRAW))
                    }
                    (Some(Lock::Random(true)), Some(Lock::Random(true))) => {
                        *proposed.entry(TLOC_LOCK_READ.to_string()).or_default() += 1;
                        out.push(d);
                    }
                    (Some(x), Some(y)) if x == y => {
                        off(OUT_LOCK_READS);
                        out.push(d);
                    }
                    _ => {
                        off(OUT_LOCK_ONE);
                        out.push(d);
                    }
                },
                // the smallest not ruled out: the engine's value is never below it
                r if r == DRAWN_LEAST || r == SLEEP_LEAST => match (num(&d.a), num(&d.b)) {
                    (Some(x), Some(y)) if x <= y => ex(crate::build::fill_text(r)),
                    _ => {
                        off(OUT_LEAST_ABOVE);
                        out.push(d);
                    }
                },
                // one point per use with a hidden target, either way as each use allows
                r if r == PRESSURE_UNSEEN => {
                    let (above, below) = cov.iter().fold((0i64, 0i64), |(x, y), f| (x + f.bound.0 as i64, y + f.bound.1 as i64));
                    match (num(&d.a), num(&d.b)) {
                        (Some(x), Some(y)) if x - y <= above && y - x <= below => ex(crate::build::fill_text(r)),
                        _ => {
                            off(OUT_PP_BOUND);
                            out.push(d);
                        }
                    }
                }
                // what a hit on a Substitute took: at least 1, at most the Substitute's HP
                r if r == crate::build::MID_QUEUE => {
                    off(OUT_MID_QUEUE);
                    out.push(d);
                }
                r if r == crate::build::SUB_DEALT => match num(&d.b) {
                    Some(y) if y >= 1 && y <= f.cap as i64 => ex(crate::build::fill_text(r)),
                    _ => {
                        off(OUT_SUB_BOUND);
                        out.push(d);
                    }
                },
                r => ex(crate::build::fill_text(r)),
            }
            continue;
        }
        if let Some((rule, _)) = EXEMPT.iter().find(|e| e.1 == d.field && !speed_inputs_differ(&all_ref, &d.at)) {
            // only where the builder's own update gives another number than the engine stored
            if own_speed(a, &d.at).map_or(false, |v| Some(v) != num(&d.b)) {
                ex(rule);
                continue;
            }
            off(OUT_SPEED_SAME);
        }
        out.push(d);
    }
    out
}

/// An effect order's place (`d`) stands against every other known order in the same relative order in both
/// States; the item orders of a failed item swap's candidates are the swap's unknown stamps, left out.
fn known_order_same(a: &State, b: &State, d: &crate::diff::Diff, fills: &[crate::build::Fill]) -> bool {
    let unknown: Vec<String> = fills.iter().filter(|f| f.rule == crate::build::TRICK_UNSEEN).map(|f| format!("p{} slot {}", f.side + 1, f.at)).collect();
    let (x, y) = (crate::diff::orders(a), crate::diff::orders(b));
    if x.len() != y.len() || x.iter().zip(&y).any(|(p, q)| p.0 != q.0 || p.1 != q.1) {
        return false;
    }
    let Some(i) = x.iter().position(|e| e.0 == d.field && e.1 == d.at) else { return false };
    (0..x.len()).filter(|&j| j != i && !(x[j].0 == "mon.item_order" && unknown.contains(&x[j].1))).all(|j| x[i].2.cmp(&x[j].2) == y[i].2.cmp(&y[j].2))
}

/// The number of an order compared by rank (`rank R (V)`).
fn order_value(s: &str) -> Option<u16> {
    s.rsplit('(').next()?.strip_suffix(')')?.parse().ok()
}

/// The Pokémon at a position (`p<side> pos <a|b>`) of a State is flagged to leave.
fn leaving_at(st: &State, at: &str) -> bool {
    let mut w = at.split(' ');
    let side = match w.next().and_then(|s| s.strip_prefix('p')).and_then(|s| s.parse::<usize>().ok()) {
        Some(s @ 1..=2) => s - 1,
        _ => return false,
    };
    let pos = match (w.next(), w.next(), w.next()) {
        (Some("pos"), Some("a"), None) => 0,
        (Some("pos"), Some("b"), None) => 1,
        _ => return false,
    };
    st.sides[side].slot_at(pos).map_or(false, |s| st.sides[side].mons[s].switch_flag)
}

/// The speed the engine's own update gives the Pokémon at a place (`p<side> slot <k>`) of a State.
fn own_speed(st: &State, at: &str) -> Option<i64> {
    let mut w = at.split(' ');
    let side = w.next()?.strip_prefix('p')?.parse::<usize>().ok()?.checked_sub(1)?;
    let slot = match (w.next(), w.next()) {
        (Some("slot"), Some(k)) => k.parse::<usize>().ok()?,
        _ => return None,
    };
    let mut copy = *st;
    let mut o = cg_engine::sim::outcome::Seeded::new(0);
    cg_engine::sim::battle::Sim::new(&mut copy, &mut o).update_speed();
    Some(copy.sides.get(side)?.mons.get(slot)?.speed as i64)
}

/// A difference is at a value a fill rule set (the place and field the rule covers).
fn fill_covers(f: &crate::build::Fill, d: &crate::diff::Diff) -> bool {
    let at_pos = || d.at.starts_with(&format!("p{} pos {} ", f.side + 1, ["a", "b"][f.at as usize & 1]));
    match f.rule {
        r if r == EXEMPT_SUB_HP => d.field == "vol.hp" && d.at.ends_with(conds::SUBSTITUTE.id()) && at_pos(),
        // the drawn length: a partial trap's turns left, the count of confusion and of a lock
        r if r == crate::build::DRAWN_LEAST => d.field == (if f.at / 2 == 2 { "vol.duration" } else { "vol.data" }) && at_drawn(&d.at, f.side, f.at),
        r if r == crate::build::SLEEP_LEAST => d.field == "mon.status_time" && at_fill(&d.at, f.side, f.at),
        r if r == crate::build::MID_QUEUE => d.field.starts_with("queue."),
        r if r == crate::build::STATUS_BLOCK_UNSEEN => d.field == "mon.move_last_turn_result" && at_fill(&d.at, f.side, f.at),
        // the PP of one move slot
        r if r == crate::build::PRESSURE_UNSEEN => d.field == "mon.moves.pp" && f.mv.map_or(false, |i| d.at == format!("p{} slot {} move {}", f.side + 1, f.at, i)),
        // the rank spread of the ability and item orders on the candidate's side
        r if r == crate::build::TRICK_UNSEEN => (d.field == "mon.item_order" || d.field == "mon.ab_order") && d.at.starts_with(&format!("p{} slot ", f.side + 1)),
        // the stored location and the Pokémon aimed at, of the two-turn state and the move's own condition
        r if r == crate::build::TWO_TURN_HIDDEN => (d.field == "vol.data" || d.field == "vol.source") && at_pos() && charge_vol(&d.at),
        // a lock no line settles: the lock alone in the position's list, and the flags that follow from it
        r if r == crate::build::LOCK_STOPPED || r == crate::build::LOCK_GONE => {
            let lock = format!("{:?}", vec![conds::LOCKEDMOVE]);
            let only_lock = (d.a == "[]" && d.b == lock) || (d.a == lock && d.b == "[]");
            let here = d.at == format!("p{} pos {}", f.side + 1, ["a", "b"][f.at as usize & 1]);
            let flags = r == crate::build::LOCK_STOPPED && (d.field == "mon.trapped" || d.field == "mon.moves.disabled") && f.mv.map_or(false, |k| at_fill(&d.at, f.side, k));
            (d.field == "pos.volatiles" && here && only_lock) || flags
        }
        _ => EXEMPT_FILLS.iter().any(|(r, field)| *r == f.rule && *field == d.field) && at_fill(&d.at, f.side, f.at),
    }
}

/// The fills of a hidden target location whose built value is no real location: the stored location of a
/// Pokémon, or the kept location of a charging move's two-turn state.
pub(crate) fn placeholders(b: &crate::build::Built) -> Vec<String> {
    use crate::build::{TLOC_DRAWN, TLOC_KEPT, TLOC_NOT_SHOWN, TWO_TURN_HIDDEN};
    let real = |x: i8| matches!(x, -2 | -1 | 1 | 2);
    let mut out = Vec::new();
    for f in &b.fills {
        let sd = &b.state.sides[f.side as usize];
        if [TLOC_NOT_SHOWN, TLOC_DRAWN, TLOC_KEPT].contains(&f.rule) {
            let v = sd.mons[f.at as usize].last_move_tloc;
            if !real(v) {
                out.push(format!("p{} slot {}: {}", f.side + 1, f.at, v));
            }
        } else if f.rule == TWO_TURN_HIDDEN {
            let p = &sd.pos[f.at as usize & 1];
            for v in p.volatiles[..p.nvolatiles as usize].iter().filter(|v| v.id == conds::TWOTURNMOVE && !real(v.data)) {
                out.push(format!("p{} pos {} two-turn: {}", f.side + 1, ["a", "b"][f.at as usize & 1], v.data));
            }
        }
    }
    out
}

/// Each fill counted, and counted right when no difference is at the value it set.
fn count_fills(fills: &[crate::build::Fill], raw: &[crate::diff::Diff], c: &mut StateCounts) {
    for f in fills {
        let e = c.fill_rules.entry(crate::build::fill_text(f.rule).to_string()).or_default();
        e.0 += 1;
        if !raw.iter().any(|d| fill_covers(f, d)) {
            e.1 += 1;
        }
    }
}

/// The HP of a log that shows percents: each brought Pokémon's built HP shows the engine's percent under
/// the floor rule and is the fill of that percent. Any other HP is a difference of its own field; the plain
/// HP paths are replaced by it.
pub fn public_hp(built: &State, truth: &State, raw: Vec<crate::diff::Diff>, c: &mut StateCounts) -> Vec<crate::diff::Diff> {
    use crate::line::Hp;
    let mut out: Vec<crate::diff::Diff> = raw.into_iter().filter(|d| d.field != "mon.hp").collect();
    for side in 0..2 {
        for k in 0..truth.team_n as usize {
            let (b, e) = (&built.sides[side].mons[k], &truth.sides[side].mons[k]);
            c.hp_checked += 1;
            let shown = crate::hp::public(e.hp, e.maxhp);
            let ok = match shown {
                Hp::Fainted => b.hp == 0,
                Hp::Value { hp, color, .. } => {
                    c.hp_empty_fill += crate::hp::fill_is_empty(hp, color, b.maxhp) as usize;
                    crate::hp::public(b.hp, b.maxhp) == shown && b.hp == crate::hp::fill(hp, color, b.maxhp)
                }
            };
            if !ok {
                out.push(crate::diff::Diff { field: "mon.hp (shown percent and fill)", at: format!("p{} slot {}", side + 1, k), a: b.hp.to_string(), b: format!("{} ({:?})", e.hp, shown) });
            }
        }
    }
    out
}

/// The damage amounts of a log that shows percents: each filled amount's engine value must lie in the range the
/// two logged percents allow; where it does, a difference at it is exempt by name.
pub fn percent_damage(built: &crate::build::Built, truth: &State, raw: Vec<crate::diff::Diff>, c: &mut StateCounts, ex: Example, label: &str) -> Vec<crate::diff::Diff> {
    let mut inside: Vec<(&'static str, String)> = Vec::new();
    for r in &built.ranges {
        let m = &truth.sides[r.side as usize].mons[r.slot as usize];
        let v = match r.field {
            "mon.last_damage" => Some(m.last_damage),
            "mon.hurt_this_turn" => m.hurt_this_turn,
            _ => (r.index < m.nattacked).then(|| m.attacked[r.index as usize].damage),
        };
        let Some(v) = v else { continue };
        let at = match r.field {
            "mon.attacked.damage" => format!("p{} slot {} attack {}", r.side + 1, r.slot, r.index),
            _ => format!("p{} slot {}", r.side + 1, r.slot),
        };
        c.damage_checked += 1;
        if (r.lo..=r.hi).contains(&v) {
            inside.push((r.field, at));
        } else {
            c.damage_outside += 1;
            ex("damage amount outside the logged percents".into(), format!("{} {} {}: engine {} allowed {}..={}", label, at, r.field, v, r.lo, r.hi));
        }
    }
    let mut out = Vec::new();
    for d in raw {
        if inside.iter().any(|(f, at)| *f == d.field && *at == d.at) {
            *c.exempt.entry(crate::build::fill_text(crate::build::DAMAGE_PERCENT).to_string()).or_default() += 1;
        } else {
            out.push(d);
        }
    }
    out
}

/// The options parts a lock sets at its position (`State::doubles_options`: the locked move alone with no
/// target to choose and no Mega Evolution, and the trap a lock makes, which takes the switches).
const LOCK_PARTS: [&str; 5] = ["moves", "targets", "mega", "switches", "trapped"];

/// The options of two States compared part by part at every position. At a position where the built State's
/// lock is a fill (a rampage use by a Pokémon already confused, its next action stopped or never come), the
/// parts that follow from the lock (`LOCK_PARTS`) are that fill's exemption, counted by its name and the part.
#[cfg(test)]
pub(crate) fn options(a: &[DSideOptions; 2], b: &[DSideOptions; 2], c: &mut StateCounts, fills: &[crate::build::Fill]) -> Vec<String> {
    options_pp(a, b, c, fills, None)
}

/// The built State with each move slot's PP that a Pressure-on-a-hidden-target fill set put at the compared
/// State's value, where the difference lies inside the fill's bound (`None` when no such PP differs). The
/// fill stands only where no later use of the move settled it.
pub(crate) fn pp_settled(a: &State, b: &State, fills: &[crate::build::Fill]) -> Option<State> {
    use crate::build::PRESSURE_UNSEEN;
    let mut x = *a;
    let mut any = false;
    let mut done: Vec<(u8, u8, u8)> = Vec::new();
    for f in fills.iter().filter(|f| f.rule == PRESSURE_UNSEEN) {
        let Some(i) = f.mv else { continue };
        if done.contains(&(f.side, f.at, i)) {
            continue;
        }
        done.push((f.side, f.at, i));
        let same = fills.iter().filter(|g| g.rule == PRESSURE_UNSEEN && (g.side, g.at, g.mv) == (f.side, f.at, f.mv));
        let (above, below) = same.fold((0i64, 0i64), |(p, q), g| (p + g.bound.0 as i64, q + g.bound.1 as i64));
        let (s, k, i) = (f.side as usize, f.at as usize, i as usize);
        let (Some(ma), Some(mb)) = (a.sides[s].mons.get(k), b.sides[s].mons.get(k)) else { continue };
        let (pa, pb) = (ma.moves[i].pp as i64, mb.moves[i].pp as i64);
        if pa != pb && pa - pb <= above && pb - pa <= below {
            x.sides[s].mons[k].moves[i].pp = mb.moves[i].pp;
            any = true;
        }
    }
    any.then_some(x)
}

/// The options parts a Pressure-on-a-hidden-target fill causes alone: named by the fill and the part.
pub fn pressure_part_name(part: &str) -> String {
    format!("{}, part {}", crate::build::fill_text(crate::build::PRESSURE_UNSEEN), part)
}

/// `options`, with `settled` the built State's options with its filled PP put at the compared State's
/// (`pp_settled`): a position that differs and is equal so differs only by that PP, and each differing part is
/// the fill's exemption, counted by part.
pub(crate) fn options_pp(a: &[DSideOptions; 2], b: &[DSideOptions; 2], c: &mut StateCounts, fills: &[crate::build::Fill], settled: Option<&[DSideOptions; 2]>) -> Vec<String> {
    let mut parts = Vec::new();
    for side in 0..2 {
        if a[side].kind != b[side].kind || a[side].need != b[side].need {
            parts.push(format!("p{} kind", side + 1));
            *c.opt_by_field.entry("kind".into()).or_default() += 1;
        }
        for pos in 0..2 {
            c.opt_positions += 1;
            let (x, y): (&PosOptions, &PosOptions) = (&a[side].pos[pos], &b[side].pos[pos]);
            let checks: [(&str, bool); 11] = [
                ("pos kind", x.kind == y.kind),
                ("moves", x.moves == y.moves),
                ("struggle", x.struggle == y.struggle),
                ("forced", x.forced == y.forced),
                ("targets", x.targets == y.targets),
                ("mega", x.mega == y.mega),
                ("switches", x.switches == y.switches),
                ("trapped", x.trapped == y.trapped),
                ("hidden switches", x.hidden_switches == y.hidden_switches),
                ("hidden moves", x.hidden_moves == y.hidden_moves),
                ("pass", x.pass == y.pass),
            ];
            let lock_fill = fills.iter().find(|f| (f.rule == crate::build::LOCK_STOPPED || f.rule == crate::build::LOCK_GONE) && f.side as usize == side && f.at as usize == pos);
            let pp_only = lock_fill.is_none() && x != y && settled.map_or(false, |s| s[side].pos[pos] == *y);
            let mut same = true;
            for (k, ok) in checks {
                if let (false, Some(f), true) = (ok, lock_fill, LOCK_PARTS.contains(&k)) {
                    *c.opt_exempt.entry(format!("{}, part {}", crate::build::fill_text(f.rule), k)).or_default() += 1;
                    continue;
                }
                if !ok && pp_only {
                    *c.opt_exempt.entry(pressure_part_name(k)).or_default() += 1;
                    continue;
                }
                if !ok {
                    same = false;
                    *c.opt_by_field.entry(k.into()).or_default() += 1;
                    parts.push(format!("p{} pos {} {}: built {:?} truth {:?}", side + 1, ["a", "b"][pos], k, x, y));
                }
            }
            if same {
                c.opt_equal += 1;
            }
        }
    }
    parts
}

/// Showdown's request at a turn decision against a State's options: each active position's moves
/// (disabled, PP), Mega Evolution and the trap. The parts that differ, and the positions not compared with
/// the reason.
/// A PP difference at a move slot whose PP the builder filled (Pressure on a hidden target), where the engine's
/// own State agrees with the request, is that fill's exemption (`exempt`, counted by its name).
/// A move disabled by a hidden effect (Imprison, not told to the last position in play) is shown usable by
/// Showdown, as the options' hidden entry says; the last number counts those entries.
fn oracle(req: &Json, st: &State, opts: &[DSideOptions; 2], exempt: Option<(&[crate::build::Fill], &State)>) -> (usize, Vec<String>, Vec<&'static str>, usize) {
    let mut n = 0;
    let mut out = Vec::new();
    let mut skipped = Vec::new();
    let mut hidden = 0;
    // the options with the filled PP put at the engine's (inside the fill's bound), and the engine's own
    let settled = exempt.and_then(|(fills, truth)| Some((pp_settled(st, truth, fills)?.doubles_options(), truth.doubles_options())));
    for (side, sid) in ["p1", "p2"].iter().enumerate() {
        let Some(active) = req.get(sid).and_then(|r| r.get("active")).and_then(Json::as_arr) else { continue };
        for (pos, a) in active.iter().enumerate().take(2) {
            let Some(slot) = st.sides[side].slot_at(pos) else {
                skipped.push("no Pokémon at the position");
                continue;
            };
            let m = &st.sides[side].mons[slot];
            let o = &opts[side].pos[pos];
            // a fainted Pokémon with none to replace it keeps its entry; it passes
            if m.fainted {
                skipped.push("a fainted Pokémon (it passes)");
                continue;
            }
            if o.kind != PosKind::Move {
                skipped.push("not a move position");
                continue;
            }
            let Some(ms) = a.get("moves").and_then(Json::as_arr) else {
                skipped.push("no moves in the request");
                continue;
            };
            // a locked move or Struggle shows one entry: its flags are not the slots'
            if ms.len() != m.nmoves as usize {
                skipped.push("a locked move or Struggle (one entry)");
                continue;
            }
            for (i, mj) in ms.iter().enumerate() {
                n += 2;
                let disabled = matches!(mj.get("disabled"), Some(Json::Bool(true)));
                // a move disabled by a hidden effect (Imprison) shows as usable where it is not told
                hidden += o.hidden_moves[i] as usize;
                if disabled == (o.moves[i] || o.hidden_moves[i]) {
                    // only the filled PP makes it differ, and the engine's own options agree with the request
                    let usable = |x: &PosOptions| x.moves[i] || x.hidden_moves[i];
                    let pp_only = settled.as_ref().map_or(false, |(s, t)| disabled != usable(&s[side].pos[pos]) && disabled != usable(&t[side].pos[pos]));
                    out.push(if pp_only { format!("exempt {}", pressure_part_name("disabled")) } else { "disabled".into() });
                }
                if let Some(pp) = mj.get("pp").and_then(Json::as_i64) {
                    if pp != m.moves[i].pp as i64 {
                        // inside the fill's bound, with the engine's own State agreeing with the request
                        let filled = exempt.map_or(false, |(fills, truth)| {
                            let at = fills.iter().filter(|f| f.rule == crate::build::PRESSURE_UNSEEN && f.side as usize == side && f.at as usize == slot && f.mv == Some(i as u8));
                            let (above, below) = at.fold((0i64, 0i64), |(x, y), f| (x + f.bound.0 as i64, y + f.bound.1 as i64));
                            let built = m.moves[i].pp as i64;
                            truth.sides[side].mons[slot].moves[i].pp as i64 == pp && (above > 0 || below > 0) && built - pp <= above && pp - built <= below
                        });
                        out.push(if filled { format!("exempt {}", crate::build::fill_text(crate::build::PRESSURE_UNSEEN)) } else { "pp".into() });
                    }
                }
            }
            n += 2;
            let mega = matches!(a.get("canMegaEvo"), Some(Json::Bool(true)));
            if mega != o.mega {
                out.push("canMegaEvo".into());
            }
            let trapped = matches!(a.get("trapped"), Some(Json::Bool(true)));
            if trapped != o.trapped {
                out.push("trapped".into());
            }
        }
    }
    (n, out, skipped, hidden)
}

/// The same log read twice: identical steps, records and built States.
pub fn repeat(t: &TapeIn, first: &[Step], second: Option<&[Step]>, c: &mut StateCounts, ex: Example) {
    c.repeat_tapes += 1;
    let same_steps = second == Some(first);
    let teams = [t.teams[0].as_slice(), t.teams[1].as_slice()];
    let same_states = second.map_or(false, |sec| {
        first.iter().zip(sec).all(|(a, b)| match (&a.decision, &a.record, &b.decision, &b.record) {
            (Some(d1), Some(r1), Some(d2), Some(r2)) => {
                let x = build(r1, teams, &t.picks, d1, &NO_OVERRIDES).map(|b| b.state);
                let y = build(r2, teams, &t.picks, d2, &NO_OVERRIDES).map(|b| b.state);
                x == y
            }
            _ => true,
        })
    });
    if !(same_steps && same_states) {
        c.repeat_differ += 1;
        ex("repeat differs".into(), format!("{}: steps equal {} states equal {}", t.label, same_steps, same_states));
    }
}

/// A difference's place is the drawn condition a fill names (its position, and the condition by its index in
/// the builder's list).
fn at_drawn(at: &str, side: u8, fill_at: u8) -> bool {
    let (pos, k) = (fill_at as usize % 2, fill_at as usize / 2);
    let Some(c) = crate::build::DRAWN.get(k) else { return false };
    at == format!("p{} pos {} {}", side + 1, ["a", "b"][pos], c.id())
}

/// A difference's place is at a fill's brought slot.
fn at_fill(at: &str, side: u8, slot: u8) -> bool {
    let p = format!("p{} slot {}", side + 1, slot);
    at == p || at.starts_with(&format!("{} ", p))
}

/// The engine's State at each of the Follower's decisions: before each step, and after the last one for a
/// decision never played.
fn truths<'a>(t: &'a TapeIn) -> Vec<&'a State> {
    let mut v: Vec<&State> = t.steps.iter().map(|e| &e.before).collect();
    if t.capped {
        v.push(t.steps.last().map_or(t.start, |e| &e.after));
    }
    v
}

/// Runs the builder's checks on one tape: the built State at every decision against the engine's,
/// its options, Showdown's request, and (for a tape in the play sample) a step played from it.
pub fn check(t: &TapeIn, fsteps: &[Step], c: &mut StateCounts, ex: Example) {
    let teams = [t.teams[0].as_slice(), t.teams[1].as_slice()];
    let sampled = t.play && in_play_sample(t.label);
    c.play_tapes += sampled as usize;
    for (k, truth) in truths(t).into_iter().enumerate() {
        let (Some(dec), Some(rec)) = (fsteps.get(k + 1).and_then(|fs| fs.decision.as_ref()), fsteps.get(k + 1).and_then(|fs| fs.record.as_ref())) else {
            c.no_record += 1;
            ex("state decision with no record".into(), format!("{} decision {}", t.label, k));
            continue;
        };
        c.decisions += 1;
        let label = format!("{} decision {} ({:?} turn {})", t.label, k, dec.kind, dec.turn);
        let built = match build(rec, teams, &t.picks, dec, &NO_OVERRIDES) {
            Ok(b) => b,
            Err(e) => {
                c.build_errors += 1;
                ex("state build error".into(), format!("{}: {}", label, e));
                continue;
            }
        };
        c.built += 1;
        // INGEST_STATE_DUMP=<text>: the move-history fields of every Pokémon, built and true, at decisions whose
        // label holds the text
        if std::env::var("INGEST_STATE_DUMP").map_or(false, |d| !d.is_empty() && label.contains(&d)) {
            for side in 0..2 {
                for (slot, (x, y)) in built.state.sides[side].mons.iter().zip(truth.sides[side].mons.iter()).enumerate().take(4) {
                    let f = |m: &cg_engine::sim::state::Mon| format!("{:?} res {:?}/{:?} hurt {:?} last_damage {} times {} actions {} tloc {} orders ab {} item {}", m.attacks(), m.move_this_turn_result, m.move_last_turn_result, m.hurt_this_turn, m.last_damage, m.times_attacked, m.active_move_actions, m.last_move_tloc, m.ab_order, m.item_order);
                    ex("state dump".into(), format!("{} p{} slot {}
  built {}
  truth {}", label, side + 1, slot, f(x), f(y)));
                }
            }
            let g = |s: &State| {
                let conds: Vec<String> = s.sides.iter().enumerate().flat_map(|(i, sd)| sd.conds().iter().map(move |c| format!("p{} {} {}", i + 1, c.id.id(), c.order))).collect();
                format!("uid {} active {} target {} effect order {} side orders {:?}", s.active_uid, s.active_pokemon, s.active_target, s.effect_order, conds)
            };
            ex("state dump".into(), format!("{}
  built {}
  truth {}
  fills {:?}", label, g(&built.state), g(truth), built.fills));
        }
        let raw = all_diffs(&built.state, truth);
        let raw = if t.public { public_hp(&built.state, truth, raw, c) } else { raw };
        let raw = if t.public { percent_damage(&built, truth, raw, c, ex, &label) } else { raw };
        count_fills(&built.fills, &raw, c);
        // the snapshot as the rig compares it: it must agree with the paths
        // with HP shown as a percent, the HP has its own rule above: the snapshot takes the engine's
        let mut snap_b = built.state;
        if t.public {
            for side in 0..2 {
                for k in 0..truth.team_n as usize {
                    snap_b.sides[side].mons[k].hp = truth.sides[side].mons[k].hp;
                }
            }
        }
        let snap_differs = first_diff(&snapshot(&snap_b), &snapshot(truth), "").is_some();
        c.snap_equal += !snap_differs as usize;
        // the snapshot reads a part of the State: a snapshot difference must be a path difference
        if snap_differs && raw.is_empty() {
            c.snap_disagree += 1;
            ex("snapshot disagrees".into(), format!("{}: snapshot differs {} paths {}", label, snap_differs, raw.len()));
        }
        let mid = (dec.kind == Kind::MidReplace).then_some(truth);
        let (proposed_before, outside_before) = (c.proposed.values().sum::<usize>(), c.outside.values().sum::<usize>());
        let diffs = classify(raw, &built.fills, &mut c.exempt, &mut c.proposed, &mut c.outside, mid, &built.state, truth);
        // queued actions whose move no later line shows (still mismatches)
        let unshown = |at: &str| at.strip_prefix("action ").and_then(|i| i.parse::<usize>().ok()).and_then(|i| built.state.queue.as_slice().get(i).copied()).map_or(false, |x| x.kind == ActionKind::Move && x.mv.is_none());
        let n = diffs.iter().filter(|d| d.field.starts_with("queue.") && unshown(&d.at)).count();
        if n > 0 {
            *c.proposed.entry(QUEUE_UNSHOWN.to_string()).or_default() += n;
        }
        if c.proposed.values().sum::<usize>() > proposed_before || c.outside.values().sum::<usize>() > outside_before {
            for d in diffs.iter().filter(|d| d.field == "mon.last_move_tloc" || d.field == "mon.last_damage" || d.field == "mon.moves.pp" || d.field.starts_with("vol.")) {
                ex(format!("state proposed or outside {}", d.field), format!("{} {}: built {} truth {}", label, d.at, d.a, d.b));
            }
        }
        // a hidden location is a real one, never a placeholder
        for p in placeholders(&built) {
            c.tloc_placeholder += 1;
            ex("hidden location left as a placeholder".into(), format!("{} {}", label, p));
        }
        // options, with Showdown's request as a second oracle at turn decisions
        let (ob, ot) = (built.state.doubles_options(), truth.doubles_options());
        let settled = pp_settled(&built.state, truth, &built.fills).map(|s| s.doubles_options());
        for p in options_pp(&ob, &ot, c, &built.fills, settled.as_ref()).into_iter().take(1) {
            ex("options differ".into(), format!("{} {}", label, p));
        }
        if let (Kind::Turn, Some(rec)) = (dec.kind, t.recs.get(k)) {
            if let Some(req) = rec.get("showdown") {
                let (n, bad, skipped, hidden) = oracle(req, &built.state, &ob, Some((&built.fills, truth)));
                let (_, bad_t, _, hidden_t) = oracle(req, truth, &ot, None);
                c.oracle_compared += n;
                c.oracle_hidden_built += hidden;
                c.oracle_hidden_truth += hidden_t;
                for k in skipped {
                    *c.oracle_skipped.entry(k.to_string()).or_default() += 1;
                }
                for b in &bad {
                    match b.strip_prefix("exempt ") {
                        Some(rule) => *c.oracle_exempt.entry(rule.to_string()).or_default() += 1,
                        None => *c.oracle_built.entry(b.clone()).or_default() += 1,
                    }
                }
                let bad: Vec<&String> = bad.iter().filter(|b| !b.starts_with("exempt ")).collect();
                for b in bad_t {
                    *c.oracle_truth.entry(b).or_default() += 1;
                }
                if let Some(b) = bad.first() {
                    ex(format!("oracle {}", b), label.clone());
                }
            }
        }
        // play: a step from the built State with the tape's choices and forced outcomes
        if sampled {
            if dec.kind == Kind::MidReplace {
                c.play_skipped_mid += 1;
            } else if let (Some(rec), Some(e)) = (t.recs.get(k), t.steps.get(k)) {
                let mut next = built.state;
                let choices = rec.get("choices").cloned().unwrap_or_else(Json::obj);
                let events = rec.get("events").cloned().unwrap_or(Json::Arr(vec![]));
                c.play_steps += 1;
                match step_rows(&mut next, &choices, &events, None) {
                    Err(err) => {
                        c.play_errors += 1;
                        ex("play step error".into(), format!("{}: {}", label, err));
                    }
                    Ok(()) => {
                        let pd = classify(all_diffs(&next, &e.after), &built.fills, &mut c.play_exempt, &mut c.play_proposed, &mut c.play_outside, None, &next, &e.after);
                        if pd.is_empty() {
                            c.play_equal += 1;
                        }
                        for d in &pd {
                            *c.play_by_field.entry(d.field.to_string()).or_default() += 1;
                        }
                        if let Some(d) = pd.first() {
                            ex(format!("play {}", d.field), format!("{} {}: built {} truth {}", label, d.at, d.a, d.b));
                        }
                    }
                }
            }
        }
        if diffs.is_empty() {
            c.equal += 1;
        }
        let mut seen: Vec<&str> = Vec::new();
        for d in &diffs {
            *c.by_field.entry(d.field.to_string()).or_default() += 1;
            if !seen.contains(&d.field) {
                seen.push(d.field);
                ex(format!("state {}", d.field), format!("{} {}: built {} truth {}", label, d.at, d.a, d.b));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::Diff;

    fn d(field: &'static str, at: &str) -> Diff {
        Diff { field, at: at.into(), a: "1".into(), b: "2".into() }
    }

    #[test]
    fn speed_is_exempt_only_where_every_input_of_speed_is_equal() {
        let at = "p1 slot 0";
        assert!(!speed_inputs_differ(&[d("mon.speed", at)], at));
        assert!(speed_inputs_differ(&[d("mon.speed", at), d("mon.boosts", at)], at));
        assert!(speed_inputs_differ(&[d("mon.item", at)], at));
        assert!(!speed_inputs_differ(&[d("mon.boosts", "p1 slot 1")], at));
        assert!(speed_inputs_differ(&[d("side.conds", "p1 tailwind")], at));
        assert!(!speed_inputs_differ(&[d("side.conds", "p2 tailwind")], at));
        assert!(speed_inputs_differ(&[d("vol.duration", "p1 pos a slowstart")], at));
        assert!(speed_inputs_differ(&[d("field.weather", "")], at));
    }

    #[test]
    fn the_accepted_rules_exempt_their_fields_at_their_pokemon_only() {
        use crate::build::{Fill, STALE_FLAGS, TLOC_NOT_SHOWN};
        let fills = [Fill::new(TLOC_NOT_SHOWN, 0, 1), Fill::new(STALE_FLAGS, 1, 2)];
        let all = vec![d("mon.last_move_tloc", "p1 slot 1"), d("mon.last_move_tloc", "p1 slot 0"), d("mon.moves.disabled", "p2 slot 2 move 0"), d("mon.trapped", "p2 slot 3")];
        let (mut ex, mut pr) = (BTreeMap::new(), BTreeMap::new());
        let st = State::default();
        let out = classify(all, &fills, &mut ex, &mut pr, &mut BTreeMap::new(), None, &st, &st);
        assert_eq!(out.iter().map(|x| x.at.as_str()).collect::<Vec<_>>(), ["p1 slot 0", "p2 slot 3"]);
        assert_eq!(ex.get(crate::build::fill_text(TLOC_NOT_SHOWN)), Some(&1));
        assert_eq!(ex.get(crate::build::fill_text(STALE_FLAGS)), Some(&1));
    }

    #[test]
    fn a_flinch_is_exempt_only_on_a_pokemon_leaving_at_a_mid_turn_replace() {
        let mut a = State { active_n: 2, team_n: 4, ..State::default() };
        for sd in a.sides.iter_mut() {
            sd.active = [0, 1];
        }
        a.sides[0].mons[0].switch_flag = true;
        let flinch = |at: &str| Diff { field: "pos.volatiles", at: at.into(), a: "[]".into(), b: format!("{:?}", [conds::FLINCH]) };
        let (mut ex, mut pr) = (BTreeMap::new(), BTreeMap::new());
        let out = classify(vec![flinch("p1 pos a"), flinch("p1 pos b")], &[], &mut ex, &mut pr, &mut BTreeMap::new(), Some(&a), &a, &a);
        assert_eq!(out.iter().map(|x| x.at.as_str()).collect::<Vec<_>>(), ["p1 pos b"]);
        assert_eq!(ex.get(EXEMPT_FLINCH_LEAVING), Some(&1));
        // not at a replace in the middle of a turn: no exemption
        assert_eq!(classify(vec![flinch("p1 pos a")], &[], &mut ex, &mut pr, &mut BTreeMap::new(), None, &a, &a).len(), 1);
    }

    #[test]
    fn a_lock_names_the_hidden_location_and_the_flags_are_exempt_only_off_the_field() {
        use crate::build::{Fill, STALE_FLAGS, TLOC_DRAWN};
        use cg_engine::sim::data::{abilities, moves};
        let mut a = State { active_n: 2, team_n: 4, ..State::default() };
        for sd in a.sides.iter_mut() {
            sd.active = [0, 1];
        }
        let fills = [Fill::new(TLOC_DRAWN, 0, 1), Fill::new(STALE_FLAGS, 1, 3)];
        let all = || vec![d("mon.last_move_tloc", "p1 slot 1"), d("mon.trapped", "p2 slot 3")];
        // no lock, slot 3 off the field in both: both exempt under their own rules
        let (mut ex, mut pr) = (BTreeMap::new(), BTreeMap::new());
        assert!(classify(all(), &fills, &mut ex, &mut pr, &mut BTreeMap::new(), None, &a, &a).is_empty());
        assert_eq!(ex.get(crate::build::fill_text(TLOC_DRAWN)), Some(&1));
        // a rampage lock at the position of slot 1 in the other State only: no exemption; slot 3 on the field
        let mut b = a;
        let lock = |st: &mut State, mv| {
            let p = &mut st.sides[0].pos[1];
            p.volatiles[0].id = conds::LOCKEDMOVE;
            p.volatiles[0].mv = mv;
            p.nvolatiles = 1;
        };
        lock(&mut b, moves::OUTRAGE);
        b.sides[1].active = [0, 3];
        let (mut ex, mut pr, mut out_c) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let out = classify(all(), &fills, &mut ex, &mut pr, &mut out_c, None, &a, &b);
        assert_eq!(out.iter().map(|x| x.field).collect::<Vec<_>>(), ["mon.last_move_tloc", "mon.trapped"]);
        assert_eq!((out_c.get(OUT_LOCK_ONE), out_c.get(OUT_STALE_ON)), (Some(&1), Some(&1)));
        // the same lock in both: its own name
        let mut a2 = a;
        lock(&mut a2, moves::OUTRAGE);
        let (mut ex, mut pr) = (BTreeMap::new(), BTreeMap::new());
        let out = classify(all(), &fills, &mut ex, &mut pr, &mut BTreeMap::new(), None, &a2, &b);
        assert_eq!(out.iter().map(|x| x.field).collect::<Vec<_>>(), ["mon.trapped"]);
        assert_eq!(ex.get(crate::build::fill_text(TLOC_RANDOM_LOCK)), Some(&1));
        // a lock whose next use reads the stored location: no exemption
        let (mut a3, mut b3) = (a, b);
        lock(&mut a3, moves::SOLARBEAM);
        lock(&mut b3, moves::SOLARBEAM);
        let (mut ex, mut pr, mut out_c) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let out = classify(all(), &fills, &mut ex, &mut pr, &mut out_c, None, &a3, &b3);
        assert_eq!(out.len(), 2);
        assert_eq!(out_c.get(OUT_LOCK_READS), Some(&1));
        // a recharge turn in both: its own name
        let (mut a4, mut b4) = (a, b);
        for st in [&mut a4, &mut b4] {
            let p = &mut st.sides[0].pos[1];
            p.volatiles[0].id = conds::MUSTRECHARGE;
            p.nvolatiles = 1;
        }
        let (mut ex, mut pr) = (BTreeMap::new(), BTreeMap::new());
        classify(all(), &fills, &mut ex, &mut pr, &mut BTreeMap::new(), None, &a4, &b4);
        assert_eq!(ex.get(crate::build::fill_text(TLOC_RECHARGE)), Some(&1));
        // the user has Stalwart: the draw reads the location, no exemption
        a2.sides[0].mons[1].ability = abilities::STALWART;
        b.sides[0].mons[1].ability = abilities::STALWART;
        let (mut ex, mut pr) = (BTreeMap::new(), BTreeMap::new());
        let out = classify(all(), &fills, &mut ex, &mut pr, &mut BTreeMap::new(), None, &a2, &b);
        assert_eq!(out.len(), 2);
        assert!(ex.is_empty());
        assert_eq!(pr.get(TLOC_LOCK_READ), Some(&1));
    }

    #[test]
    fn the_least_fills_hold_only_at_or_below_the_engine_and_the_pp_fill_inside_its_bound() {
        use crate::build::{Fill, DRAWN_LEAST, PRESSURE_UNSEEN, SLEEP_LEAST};
        let st = State::default();
        let v = |field: &'static str, at: &str, a: i64, b: i64| Diff { field, at: at.into(), a: a.to_string(), b: b.to_string() };
        // a confusion's count (index 0) at p1 pos a, a partial trap's (index 2) at p2 pos b
        let fills = [
            Fill::new(SLEEP_LEAST, 0, 1),
            Fill::new(DRAWN_LEAST, 0, 0),
            Fill::new(DRAWN_LEAST, 1, 1 + 4),
            Fill { mv: Some(0), bound: (1, 0), ..Fill::new(PRESSURE_UNSEEN, 1, 0) },
            Fill { mv: Some(0), bound: (1, 0), ..Fill::new(PRESSURE_UNSEEN, 1, 0) },
            Fill { mv: Some(1), bound: (0, 1), ..Fill::new(PRESSURE_UNSEEN, 1, 0) },
        ];
        let all = vec![
            v("mon.status_time", "p1 slot 1", 2, 3),
            v("mon.status_time", "p1 slot 1", 3, 2),
            v("vol.data", "p1 pos a confusion", 1, 2),
            v("vol.duration", "p1 pos a confusion", 1, 2),
            v("vol.duration", "p2 pos b partiallytrapped", 2, 4),
            v("vol.data", "p2 pos b partiallytrapped", 6, 8),
            v("mon.moves.pp", "p2 slot 0 move 0", 10, 8),
            v("mon.moves.pp", "p2 slot 0 move 0", 10, 7),
            v("mon.moves.pp", "p2 slot 0 move 0", 9, 10),
            v("mon.moves.pp", "p2 slot 0 move 1", 9, 10),
            v("mon.moves.pp", "p2 slot 0 move 1", 10, 9),
        ];
        let (mut ex, mut pr, mut out_c) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let out = classify(all, &fills, &mut ex, &mut pr, &mut out_c, None, &st, &st);
        let left: Vec<(&str, &str, &str)> = out.iter().map(|x| (x.field, x.at.as_str(), x.a.as_str())).collect();
        assert_eq!(
            left,
            [
                ("mon.status_time", "p1 slot 1", "3"),
                ("vol.duration", "p1 pos a confusion", "1"),
                ("vol.data", "p2 pos b partiallytrapped", "6"),
                ("mon.moves.pp", "p2 slot 0 move 0", "10"),
                ("mon.moves.pp", "p2 slot 0 move 0", "9"),
                ("mon.moves.pp", "p2 slot 0 move 1", "10"),
            ]
        );
        assert_eq!((out_c.get(OUT_LEAST_ABOVE), out_c.get(OUT_PP_BOUND)), (Some(&1), Some(&3)));
    }

    #[test]
    fn a_speed_is_exempt_only_where_the_builders_own_update_gives_another_number() {
        let mut st = State { active_n: 2, team_n: 4, ..State::default() };
        st.sides[0].active = [0, 1];
        let own = own_speed(&st, "p1 slot 0").unwrap();
        let (mut ex, mut pr, mut out_c) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let same = Diff { field: "mon.speed", at: "p1 slot 0".into(), a: "1".into(), b: own.to_string() };
        let other = Diff { field: "mon.speed", at: "p1 slot 0".into(), a: "1".into(), b: (own + 7).to_string() };
        let out = classify(vec![same, other], &[], &mut ex, &mut pr, &mut out_c, None, &st, &st);
        assert_eq!(out.len(), 1);
        assert_eq!(out_c.get(OUT_SPEED_SAME), Some(&1));
        assert_eq!(ex.values().sum::<usize>(), 1);
        assert_eq!(own_speed(&st, "p1 pos a"), None);
    }

    #[test]
    fn a_hidden_location_left_at_zero_is_a_placeholder() {
        use crate::build::{Built, Fill, TLOC_NOT_SHOWN};
        let mut b = Built { state: State::default(), fills: vec![Fill::new(TLOC_NOT_SHOWN, 1, 2)], ranges: vec![] };
        assert_eq!(placeholders(&b).len(), 1);
        b.state.sides[1].mons[2].last_move_tloc = -1;
        assert!(placeholders(&b).is_empty());
        assert_eq!(crate::build::fill_text(TLOC_RANDOM_LOCK), "a random-target lock's stored location");
        assert_eq!(crate::build::fill_text(crate::build::TRAP_CONVENTION), super::super::mirrored::TRAP_CONVENTION);
    }

    #[test]
    fn the_named_fills_cover_their_own_places_only() {
        use crate::build::{Fill, PRESSURE_UNSEEN, SUB_DEALT, TRICK_UNSEEN, TWO_TURN_HIDDEN};
        let st = State::default();
        let fills = [
            Fill { mv: Some(2), bound: (0, 1), ..Fill::new(PRESSURE_UNSEEN, 0, 1) },
            Fill::new(TRICK_UNSEEN, 1, 0),
            Fill::new(TWO_TURN_HIDDEN, 0, 1),
            Fill { cap: 40, ..Fill::new(SUB_DEALT, 1, 2) },
        ];
        let all = vec![
            d("mon.moves.pp", "p1 slot 1 move 2"),
            d("mon.moves.pp", "p1 slot 1 move 0"),
            d("mon.item_order", "p2 slot 3"),
            d("mon.ab_order", "p2 slot 1"),
            d("mon.item_order", "p1 slot 0"),
            d("vol.data", "p1 pos b twoturnmove"),
            d("vol.source", "p1 pos b fly"),
            d("vol.data", "p1 pos b confusion"),
            d("mon.last_damage", "p2 slot 2"),
            d("mon.last_damage", "p2 slot 1"),
        ];
        let (mut ex, mut pr) = (BTreeMap::new(), BTreeMap::new());
        let out = classify(all, &fills, &mut ex, &mut pr, &mut BTreeMap::new(), None, &st, &st);
        let left: Vec<(&str, &str)> = out.iter().map(|x| (x.field, x.at.as_str())).collect();
        assert_eq!(left, [("mon.moves.pp", "p1 slot 1 move 0"), ("mon.item_order", "p1 slot 0"), ("vol.data", "p1 pos b confusion"), ("mon.last_damage", "p2 slot 1")]);
        assert_eq!((ex.get(crate::build::fill_text(PRESSURE_UNSEEN)), ex.get(crate::build::fill_text(TRICK_UNSEEN)), ex.get(crate::build::fill_text(TWO_TURN_HIDDEN)), ex.get(crate::build::fill_text(SUB_DEALT))), (Some(&1), Some(&2), Some(&2), Some(&1)));
        assert!(pr.is_empty());
    }

    #[test]
    fn a_substitute_hit_fill_holds_only_from_one_to_the_substitutes_hp() {
        use crate::build::{Fill, SUB_DEALT};
        let st = State::default();
        let fills = [Fill { cap: 40, ..Fill::new(SUB_DEALT, 1, 2) }];
        let v = |b: i64| Diff { field: "mon.last_damage", at: "p2 slot 2".into(), a: "0".into(), b: b.to_string() };
        let (mut ex, mut pr, mut out_c) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let out = classify(vec![v(1), v(40), v(0), v(41)], &fills, &mut ex, &mut pr, &mut out_c, None, &st, &st);
        assert_eq!(out.iter().map(|x| x.b.as_str()).collect::<Vec<_>>(), ["0", "41"]);
        assert_eq!(ex.get(crate::build::fill_text(SUB_DEALT)), Some(&2));
        assert_eq!(out_c.get(OUT_SUB_BOUND), Some(&2));
    }

    #[test]
    fn a_side_order_made_after_a_failed_hidden_item_swap_is_exempt_and_other_orders_are_compared_by_relative_order() {
        use crate::build::{Fill, TRICK_UNSEEN};
        let st = State::default();
        let o = |field: &'static str, at: &str, a: u16, b: u16| Diff { field, at: at.into(), a: format!("rank 3 ({})", a), b: format!("rank 2 ({})", b) };
        let all = || vec![o("side.conds.order", "p1 reflect", 20, 20), o("side.conds.order", "p1 tailwind", 9, 9), o("mon.ab_order", "p1 slot 3", 14, 14), o("mon.item_order", "p2 slot 1", 14, 14)];
        // no swap in the game: every order counts
        let (mut ex, mut pr) = (BTreeMap::new(), BTreeMap::new());
        assert_eq!(classify(all(), &[], &mut ex, &mut pr, &mut BTreeMap::new(), None, &st, &st).len(), 4);
        // a swap at order 13 whose fill is on side 2: the side order made after it is exempt, the one before
        // counts; the ability order on side 1 is proposed and still counts; side 2's is the fill's own
        let fills = [Fill { cap: 13, ..Fill::new(TRICK_UNSEEN, 1, 1) }];
        let (mut ex, mut pr, mut out_c) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let out = classify(all(), &fills, &mut ex, &mut pr, &mut out_c, None, &st, &st);
        assert_eq!(out.iter().map(|x| x.at.as_str()).collect::<Vec<_>>(), ["p1 tailwind", "p1 slot 3"]);
        assert_eq!(ex.get(EXEMPT_ORDER_AFTER_SWAP), Some(&1));
        // the ability order on side 1 has no known place in these States to compare by: it counts
        assert_eq!(out_c.get(OUT_KNOWN_ORDER), Some(&1));
        assert_eq!(ex.get(crate::build::fill_text(TRICK_UNSEEN)), Some(&1));
    }

    #[test]
    fn the_request_oracle_counts_the_positions_it_does_not_compare() {
        let mut st = State { active_n: 2, team_n: 4, ..State::default() };
        st.sides[0].active = [0, 1];
        st.sides[0].mons[1].fainted = true;
        st.sides[0].mons[0].nmoves = 4;
        let opts = st.doubles_options();
        let req = Json::parse(r#"{"p1":{"active":[{"moves":[{"move":"Outrage","pp":5}]},{"moves":[]}]}}"#).unwrap();
        let (n, _, skipped, _) = oracle(&req, &st, &opts, None);
        assert_eq!(n, 0);
        assert_eq!(skipped.len(), 2);
    }

    #[test]
    fn the_request_oracle_reads_a_move_disabled_by_a_hidden_effect_as_shown_usable() {
        let mut st = State { active_n: 2, team_n: 4, ..State::default() };
        st.sides[0].active = [0, 1];
        st.sides[0].mons[0].nmoves = 1;
        st.sides[0].mons[0].moves[0].pp = 5;
        let mut opts = [DSideOptions::default(), DSideOptions::default()];
        opts[0].pos[0].kind = PosKind::Move;
        opts[0].pos[0].hidden_moves[0] = true;
        let req = Json::parse(r#"{"p1":{"active":[{"moves":[{"move":"Round","pp":5,"disabled":false}]}]}}"#).unwrap();
        let (_, bad, _, hidden) = oracle(&req, &st, &opts, None);
        assert!(bad.is_empty());
        assert_eq!(hidden, 1);
        // shown disabled while the options hide it: a mismatch
        let shown = Json::parse(r#"{"p1":{"active":[{"moves":[{"move":"Round","pp":5,"disabled":true}]}]}}"#).unwrap();
        assert_eq!(oracle(&shown, &st, &opts, None).1, vec!["disabled".to_string()]);
        // not hidden: the request must show it disabled
        opts[0].pos[0].hidden_moves[0] = false;
        let (_, bad, _, hidden) = oracle(&req, &st, &opts, None);
        assert_eq!((bad, hidden), (vec!["disabled".to_string()], 0));
    }

    #[test]
    fn a_stopped_lock_fill_exempts_only_the_options_parts_a_lock_sets() {
        use crate::build::{Fill, LOCK_STOPPED};
        let (mut a, b) = ([DSideOptions::default(); 2], [DSideOptions::default(); 2]);
        a[0].pos[1].moves[0] = true;
        a[0].pos[1].trapped = true;
        a[0].pos[1].hidden_moves[2] = true;
        a[1].pos[0].moves[0] = true;
        let fills = [Fill::new(LOCK_STOPPED, 0, 1)];
        let mut c = StateCounts::default();
        let parts = options(&a, &b, &mut c, &fills);
        // the lock's own parts at its position are exempt by part; a hidden move there and the other side count
        let name = crate::build::fill_text(LOCK_STOPPED);
        assert_eq!(c.opt_exempt.get(&format!("{}, part moves", name)), Some(&1));
        assert_eq!(c.opt_exempt.get(&format!("{}, part trapped", name)), Some(&1));
        assert_eq!(c.opt_exempt.len(), 2);
        assert_eq!(c.opt_by_field.get("hidden moves"), Some(&1));
        assert_eq!(c.opt_by_field.get("moves"), Some(&1));
        assert_eq!(parts.len(), 2);
    }

    #[test]
    fn a_lock_left_open_by_a_user_gone_exempts_the_five_lock_parts_by_its_own_name() {
        use crate::build::{Fill, LOCK_GONE};
        let (mut a, b) = ([DSideOptions::default(); 2], [DSideOptions::default(); 2]);
        a[1].pos[0].moves[1] = true;
        a[1].pos[0].targets[1] = 13;
        a[1].pos[0].mega = true;
        a[1].pos[0].switches[2] = true;
        a[1].pos[0].trapped = true;
        a[1].pos[0].struggle = true;
        a[1].pos[1].moves[0] = true;
        let fills = [Fill { mv: Some(0), ..Fill::new(LOCK_GONE, 1, 0) }];
        let mut c = StateCounts::default();
        let parts = options(&a, &b, &mut c, &fills);
        let name = crate::build::fill_text(LOCK_GONE);
        for k in LOCK_PARTS {
            assert_eq!(c.opt_exempt.get(&format!("{}, part {}", name, k)), Some(&1), "{}", k);
        }
        assert_eq!(c.opt_exempt.len(), 5);
        // a part a lock does not set, and the other position, still count
        assert_eq!(c.opt_by_field.get("struggle"), Some(&1));
        assert_eq!(c.opt_by_field.get("moves"), Some(&1));
        assert_eq!(parts.len(), 2);
    }

    /// A State with one Pokémon on each side holding four moves of 5 PP.
    fn pp_state() -> State {
        let mut st = State { active_n: 2, team_n: 4, ..State::default() };
        for s in 0..2 {
            st.sides[s].active = [0, 1];
            st.sides[s].request = cg_engine::sim::state::Request::Move;
            st.sides[s].mons[0].nmoves = 4;
            for (i, ms) in st.sides[s].mons[0].moves.iter_mut().enumerate() {
                ms.id = cg_engine::sim::data::MoveId(1 + i as u16);
                ms.pp = 5;
                ms.max_pp = 5;
            }
        }
        st
    }

    #[test]
    fn a_pp_filled_by_pressure_on_a_hidden_target_is_settled_only_inside_its_bound() {
        use crate::build::{Fill, PRESSURE_UNSEEN};
        let (mut a, mut b) = (pp_state(), pp_state());
        a.sides[1].mons[0].moves[2].pp = 1;
        b.sides[1].mons[0].moves[2].pp = 0;
        let up = [Fill { mv: Some(2), bound: (1, 0), ..Fill::new(PRESSURE_UNSEEN, 1, 0) }];
        let x = pp_settled(&a, &b, &up).expect("inside the bound");
        assert_eq!(x.sides[1].mons[0].moves[2].pp, 0);
        assert_eq!(all_diffs(&x, &b).len(), 0);
        // the bound points the other way, another slot's fill, no fill, or two points off: nothing settled
        let down = [Fill { mv: Some(2), bound: (0, 1), ..Fill::new(PRESSURE_UNSEEN, 1, 0) }];
        let other = [Fill { mv: Some(1), bound: (1, 0), ..Fill::new(PRESSURE_UNSEEN, 1, 0) }];
        assert!(pp_settled(&a, &b, &down).is_none());
        assert!(pp_settled(&a, &b, &other).is_none());
        assert!(pp_settled(&a, &b, &[]).is_none());
        a.sides[1].mons[0].moves[2].pp = 2;
        assert!(pp_settled(&a, &b, &up).is_none());
        // two uses' fills add their bounds
        assert!(pp_settled(&a, &b, &[up[0].clone(), up[0].clone()]).is_some());
    }

    #[test]
    fn an_options_difference_caused_only_by_the_filled_pp_is_exempt_by_part() {
        use crate::build::{Fill, PRESSURE_UNSEEN};
        let (mut a, mut b) = (pp_state(), pp_state());
        a.sides[1].mons[0].moves[2].pp = 1;
        b.sides[1].mons[0].moves[2].pp = 0;
        let fills = [Fill { mv: Some(2), bound: (1, 0), ..Fill::new(PRESSURE_UNSEEN, 1, 0) }];
        let (mut oa, mut ob) = ([DSideOptions::default(); 2], [DSideOptions::default(); 2]);
        oa[1].pos[0].moves = [true; 4];
        ob[1].pos[0].moves = [true, true, false, true];
        oa[1].pos[0].targets[2] = 13;
        let mut settled = oa;
        settled[1].pos[0].moves[2] = false;
        settled[1].pos[0].targets[2] = 0;
        let mut c = StateCounts::default();
        let parts = options_pp(&oa, &ob, &mut c, &fills, Some(&settled));
        assert!(parts.is_empty());
        assert_eq!(c.opt_exempt.get(&pressure_part_name("moves")), Some(&1));
        assert_eq!(c.opt_exempt.get(&pressure_part_name("targets")), Some(&1));
        assert_eq!(c.opt_exempt.len(), 2);
        // another cause beside the PP at that position: every part counts
        oa[1].pos[0].mega = true;
        settled[1].pos[0].mega = true;
        let mut c = StateCounts::default();
        let parts = options_pp(&oa, &ob, &mut c, &fills, Some(&settled));
        assert_eq!((parts.len(), c.opt_exempt.len()), (3, 0));
        // with no settled options nothing is exempt
        let mut c = StateCounts::default();
        assert_eq!(options(&oa, &ob, &mut c, &fills).len(), 3);
        // the request: a move shown disabled at 0 PP, the built State at 1 inside the bound
        let req = Json::parse(r#"{"p2":{"active":[{"moves":[{"move":"A","pp":5,"disabled":false},{"move":"B","pp":5,"disabled":false},{"move":"C","pp":0,"disabled":true},{"move":"D","pp":5,"disabled":false}]}]}}"#).unwrap();
        let (n, bad, _, _) = oracle(&req, &a, &a.doubles_options(), Some((&fills, &b)));
        assert!(n > 0);
        assert!(bad.contains(&format!("exempt {}", pressure_part_name("disabled"))), "{:?}", bad);
        assert!(!bad.contains(&"disabled".to_string()), "{:?}", bad);
        let (_, bad, _, _) = oracle(&req, &a, &a.doubles_options(), Some((&[], &b)));
        assert!(bad.contains(&"disabled".to_string()), "{:?}", bad);
    }

    #[test]
    fn the_flags_of_a_lock_left_open_by_a_user_gone_are_exempt_by_flag_and_nothing_else_of_it() {
        use crate::build::{Fill, LOCK_GONE};
        let st = State::default();
        let fills = [Fill { mv: Some(2), ..Fill::new(LOCK_GONE, 1, 0) }];
        let all = vec![
            d("mon.trapped", "p2 slot 2"),
            d("mon.moves.disabled", "p2 slot 2 move 1"),
            d("mon.moves.disabled", "p2 slot 2 move 3"),
            d("mon.trapped", "p2 slot 1"),
            d("mon.trap_hidden", "p2 slot 2"),
            d("mon.moves.pp", "p2 slot 2 move 1"),
            d("mon.trapped", "p1 slot 2"),
        ];
        let (mut ex, mut pr) = (BTreeMap::new(), BTreeMap::new());
        let out = classify(all, &fills, &mut ex, &mut pr, &mut BTreeMap::new(), None, &st, &st);
        assert_eq!(ex.get(&gone_flag_name("mon.trapped")), Some(&1));
        assert_eq!(ex.get(&gone_flag_name("mon.moves.disabled")), Some(&2));
        assert_eq!(ex.len(), 2);
        assert!(pr.is_empty());
        // another Pokémon's flag, another field of the same Pokémon, the other side's slot: still mismatches
        let left: Vec<(&str, &str)> = out.iter().map(|x| (x.field, x.at.as_str())).collect();
        assert_eq!(left, vec![("mon.trapped", "p2 slot 1"), ("mon.trap_hidden", "p2 slot 2"), ("mon.moves.pp", "p2 slot 2 move 1"), ("mon.trapped", "p1 slot 2")]);
        assert!(gone_flag_name("mon.trapped").ends_with(", flag trapped"));
        assert!(gone_flag_name("mon.moves.disabled").ends_with(", flag disabled"));
    }

    #[test]
    fn orders_after_a_failed_swap_on_the_other_side_are_compared_by_the_relative_order_of_the_known_entries() {
        use crate::build::{Fill, TRICK_UNSEEN};
        // the swap at order 10; its candidate (side 1, slot 0) keeps its stamp in one State and loses it in the
        // other, which moves the ranks of the orders made after it on side 0
        let mut a = State::default();
        a.team_n = 2;
        let (s0, s1) = (0usize, 1usize);
        a.sides[s0].mons[0].item_order = 12;
        a.sides[s0].mons[1].ab_order = 14;
        a.sides[s1].mons[0].item_order = 11;
        a.sides[s1].mons[1].item_order = 3;
        a.effect_order = 20;
        let mut b = a;
        b.sides[s1].mons[0].item_order = 0;
        let fills = [Fill { cap: 10, ..Fill::new(TRICK_UNSEEN, 1, 0) }];
        let diffs: Vec<Diff> = crate::diff::all_diffs(&a, &b).into_iter().filter(|x| x.at.starts_with("p1 ")).collect();
        assert!(!diffs.is_empty());
        let (mut ex, mut pr, mut out_c) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let out = classify(diffs.clone(), &fills, &mut ex, &mut pr, &mut out_c, None, &a, &b);
        assert!(out.is_empty(), "{:?}", out);
        assert_eq!(ex.get(RELATIVE_AFTER_SWAP), Some(&diffs.len()));
        // a known pair in another order: a mismatch on its own line
        let mut c = b;
        c.sides[s0].mons[0].item_order = 15;
        let diffs: Vec<Diff> = crate::diff::all_diffs(&a, &c).into_iter().filter(|x| x.at.starts_with("p1 ")).collect();
        let (mut ex, mut out_c) = (BTreeMap::new(), BTreeMap::new());
        let out = classify(diffs, &fills, &mut ex, &mut pr, &mut out_c, None, &a, &c);
        assert!(!out.is_empty());
        assert!(out_c.get(OUT_KNOWN_ORDER).copied().unwrap_or(0) > 0);
        // with no swap in the game the orders are compared by rank as before
        let (mut ex, mut out_c) = (BTreeMap::new(), BTreeMap::new());
        let diffs: Vec<Diff> = crate::diff::all_diffs(&a, &b).into_iter().filter(|x| x.at.starts_with("p1 ")).collect();
        assert_eq!(classify(diffs.clone(), &[], &mut ex, &mut pr, &mut out_c, None, &a, &b).len(), diffs.len());
        assert!(ex.is_empty());
    }
}
