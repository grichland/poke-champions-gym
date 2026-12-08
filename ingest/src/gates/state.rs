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
pub struct StateCounts {
    pub decisions: usize,
    pub built: usize,
    pub build_errors: usize,
    /// decisions with no difference outside the exemptions
    pub equal: usize,
    /// differing paths by field: mismatches, and those under an exemption
    pub by_field: BTreeMap<String, usize>,
    pub exempt: BTreeMap<String, usize>,
    /// differing paths under a proposed rule (still mismatches)
    pub proposed: BTreeMap<String, usize>,
    /// paths at a fill whose exemption did not hold (outside its condition or bound; still mismatches)
    pub outside: BTreeMap<String, usize>,
    pub play_outside: BTreeMap<String, usize>,
    /// fills of a hidden target location that left no real location (-2, -1, 1, 2) in the built State
    pub tloc_placeholder: usize,
    /// options: positions compared, and differing parts by name
    pub opt_positions: usize,
    pub opt_equal: usize,
    pub opt_by_field: BTreeMap<String, usize>,
    /// Showdown's request as a second oracle: parts compared and differing, for the built State and (to
    /// check the projection) for the engine's own
    pub oracle_compared: usize,
    pub oracle_built: BTreeMap<String, usize>,
    pub oracle_truth: BTreeMap<String, usize>,
    /// request parts that differ only by a fill, by the fill's exemption
    pub oracle_exempt: BTreeMap<String, usize>,
    /// positions of the request not compared, by reason
    pub oracle_skipped: BTreeMap<String, usize>,
    /// decisions the Follower gave with no record (none is built or compared)
    pub no_record: usize,
    /// play: tapes in the sample, steps played and equal, mid-turn replaces skipped, step errors, paths
    pub play_tapes: usize,
    pub play_steps: usize,
    pub play_equal: usize,
    pub play_skipped_mid: usize,
    pub play_errors: usize,
    pub play_by_field: BTreeMap<String, usize>,
    pub play_exempt: BTreeMap<String, usize>,
    pub play_proposed: BTreeMap<String, usize>,
    /// the rig's snapshot of the built State against the engine's: equal, and disagreeing with `all_diffs`
    /// (the snapshot differs where no path does)
    pub snap_equal: usize,
    pub snap_disagree: usize,
    /// repeat: tapes read twice, and those whose steps, records or built States differ
    pub repeat_tapes: usize,
    pub repeat_differ: usize,
    /// each fill rule of the builder: times it set a value, and times that value equalled the engine's
    pub fill_rules: BTreeMap<String, (usize, usize)>,
    /// HP shown as a percent: Pokémon checked, and those whose fill came from no value of the build
    pub hp_checked: usize,
    pub hp_empty_fill: usize,
    /// damage amounts filled from a percent log: checked against what the two logged percents allow, and the
    /// engine's amount outside that range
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

/// The lock on the Pokémon at a brought slot, as the engine reads the stored location at its next use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lock {
    /// a recharge turn
    Recharge,
    /// a target drawn again at each use; whether the user's ability makes the draw read the stored location
    Random(bool),
    /// a charging move whose own kept location is set (the stored one is not read)
    Charge,
    /// any other lock: the next use reads the stored location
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
        self.oracle_compared += o.oracle_compared;
        add(&mut self.oracle_built, o.oracle_built);
        add(&mut self.oracle_truth, o.oracle_truth);
        add(&mut self.oracle_exempt, o.oracle_exempt);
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
    pub fn mismatches(&self) -> usize {
        self.by_field.values().sum::<usize>() + self.build_errors + self.no_record + self.damage_outside + self.tloc_placeholder
    }
    pub fn opt_mismatches(&self) -> usize {
        self.opt_by_field.values().sum::<usize>()
    }
    pub fn oracle_mismatches(&self) -> usize {
        self.oracle_built.values().sum::<usize>()
    }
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
pub(crate) fn classify(all: Vec<crate::diff::Diff>, fills: &[crate::build::Fill], exempt: &mut BTreeMap<String, usize>, proposed: &mut BTreeMap<String, usize>, outside: &mut BTreeMap<String, usize>, mid: Option<&State>, a: &State, b: &State) -> Vec<crate::diff::Diff> {
    use crate::build::{DRAWN_LEAST, PRESSURE_UNSEEN, SLEEP_LEAST, STALE_FLAGS};
    let mut out = Vec::new();
    let residual = |s: &State| s.queue.as_slice().iter().any(|x| x.kind == ActionKind::Residual);
    let all_ref = all.clone();
    let mut ex = |k: &str| *exempt.entry(k.to_string()).or_default() += 1;
    let mut off = |k: &str| *outside.entry(k.to_string()).or_default() += 1;
    let num = |x: &str| x.trim().parse::<i64>().ok();
    for d in all {
        if let Some(b) = mid {
            if d.field.starts_with("queue.") && residual(a) && residual(b) {
                ex(EXEMPT_MID_QUEUE);
                continue;
            }
        }
        let cov: Vec<&crate::build::Fill> = fills.iter().filter(|f| fill_covers(f, &d)).collect();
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
        // the PP of one move slot
        r if r == crate::build::PRESSURE_UNSEEN => d.field == "mon.moves.pp" && f.mv.map_or(false, |i| d.at == format!("p{} slot {} move {}", f.side + 1, f.at, i)),
        // the rank spread of the ability and item orders on the candidate's side
        r if r == crate::build::TRICK_UNSEEN => (d.field == "mon.item_order" || d.field == "mon.ab_order") && d.at.starts_with(&format!("p{} slot ", f.side + 1)),
        // the stored location and the Pokémon aimed at, of the two-turn state and the move's own condition
        r if r == crate::build::TWO_TURN_HIDDEN => (d.field == "vol.data" || d.field == "vol.source") && at_pos() && charge_vol(&d.at),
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
fn public_hp(built: &State, truth: &State, raw: Vec<crate::diff::Diff>, c: &mut StateCounts) -> Vec<crate::diff::Diff> {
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
fn percent_damage(built: &crate::build::Built, truth: &State, raw: Vec<crate::diff::Diff>, c: &mut StateCounts, ex: Example, label: &str) -> Vec<crate::diff::Diff> {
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

/// The options of two States compared part by part at every position.
pub(crate) fn options(a: &[DSideOptions; 2], b: &[DSideOptions; 2], c: &mut StateCounts) -> Vec<String> {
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
            let mut same = true;
            for (k, ok) in checks {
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
fn oracle(req: &Json, st: &State, opts: &[DSideOptions; 2], exempt: Option<(&[crate::build::Fill], &State)>) -> (usize, Vec<String>, Vec<&'static str>) {
    let mut n = 0;
    let mut out = Vec::new();
    let mut skipped = Vec::new();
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
                if disabled == o.moves[i] {
                    out.push("disabled".into());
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
    (n, out, skipped)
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
            let g = |s: &State| format!("uid {} active {} target {}", s.active_uid, s.active_pokemon, s.active_target);
            ex("state dump".into(), format!("{}
  built {}
  truth {}", label, g(&built.state), g(truth)));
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
        let diffs = classify(raw, &built.fills, &mut c.exempt, &mut c.proposed, &mut c.outside, mid, &built.state, truth);
        // a hidden location is a real one, never a placeholder
        for p in placeholders(&built) {
            c.tloc_placeholder += 1;
            ex("hidden location left as a placeholder".into(), format!("{} {}", label, p));
        }
        // options, with Showdown's request as a second oracle at turn decisions
        let (ob, ot) = (built.state.doubles_options(), truth.doubles_options());
        for p in options(&ob, &ot, c).into_iter().take(1) {
            ex("options differ".into(), format!("{} {}", label, p));
        }
        if let (Kind::Turn, Some(rec)) = (dec.kind, t.recs.get(k)) {
            if let Some(req) = rec.get("showdown") {
                let (n, bad, skipped) = oracle(req, &built.state, &ob, Some((&built.fills, truth)));
                let (_, bad_t, _) = oracle(req, truth, &ot, None);
                c.oracle_compared += n;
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
            Fill::new(SUB_DEALT, 1, 2),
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
    fn the_request_oracle_counts_the_positions_it_does_not_compare() {
        let mut st = State { active_n: 2, team_n: 4, ..State::default() };
        st.sides[0].active = [0, 1];
        st.sides[0].mons[1].fainted = true;
        st.sides[0].mons[0].nmoves = 4;
        let opts = st.doubles_options();
        let req = Json::parse(r#"{"p1":{"active":[{"moves":[{"move":"Outrage","pp":5}]},{"moves":[]}]}}"#).unwrap();
        let (n, _, skipped) = oracle(&req, &st, &opts, None);
        assert_eq!(n, 0);
        assert_eq!(skipped.len(), 2);
    }
}
