//! The State builder: an engine State of an ordinary doubles game waiting at a decision, from the public
//! record at that decision, the two team sheets and the picks.
//!
//! An error of `build` starts with a class word up to the first colon and holds no text of a line:
//! - `start`: the engine refused to start a game on the sheets and picks;
//! - `roster`: the record holds another number of members than the sheet;
//! - `picks`: a Pokémon on the field is not among the picks.
//!
//! The same for a member's turn-start flags built from an earlier turn start, with that turn after the text.

use crate::follow::track::{AbNow, Dealt, SubDealt, TlocUnknown, Xform};
use crate::write::details_name;
use cg_engine::sim::calc::stat_from_points;
use crate::follow::{DBattle, Decision, ItemState, Kind, Picks, BROUGHT, POSITIONS};
use cg_engine::sim::battle::{order, Sim, NO_SIDE};
use cg_engine::sim::data::*;
use cg_engine::sim::options::{build_mon_under, MonSpec};
use cg_engine::sim::outcome::Seeded;
use cg_engine::sim::state::*;

/// A value the builder set by a rule of the table of what a public log cannot show, with where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fill {
    /// The rule of `FILL_RULES` that set the value.
    pub rule: &'static str,
    /// The side the value is on.
    pub side: u8,
    /// Brought slot, or position for a position's field.
    pub at: u8,
    /// The move slot, for a fill of one move's PP; the brought slot of the position's Pokémon, for a lock's.
    pub mv: Option<u8>,
    /// How far the filled value may lie above the engine's, and below it (a PP fill's doubt).
    pub bound: (u8, u8),
    /// The largest engine value the fill stands for (a hit on a Substitute: the Substitute's HP); for a failed
    /// item swap, the effect order when it was used; for a drawn location, 1 when a commanding Pokémon on the
    /// foe side kept every line of the move from showing it.
    pub cap: u16,
}

impl Fill {
    /// A fill by `rule` at `side`, `at`, with no move slot, bound or cap. Panics when `rule` is not
    /// in `FILL_RULES`.
    pub fn new(rule: &'static str, side: u8, at: u8) -> Fill {
        assert!(FILL_RULES.iter().any(|r| r.0 == rule), "a fill rule not in the list: {}", rule);
        Fill { rule, side, at, mv: None, bound: (0, 0), cap: 0 }
    }
}

/// A move action's target location the log did not show and no later line of the move settled: the first foe
/// standing when it was used, in the log's frame.
pub const TLOC_NOT_SHOWN: &str = "tloc_not_shown";
/// A move action's target location the engine drew among two foes: the first foe standing, in the log's frame.
pub const TLOC_DRAWN: &str = "tloc_drawn";

/// A hidden target location that a later locked or instructed move line used again without showing it: the
/// same fill, past the move line that ends the plain exemption.
pub const TLOC_KEPT: &str = "tloc_kept";

/// The move and trap flags of a Pokémon off the field: the engine keeps them from its last turn start on the
/// field and reads them nowhere until it is back and they are set again.
pub const STALE_FLAGS: &str = "stale_flags";

/// A move whose target the log did not show, with Pressure on some of the Pokémon it could have been aimed at:
/// a point more is taken when every foe standing has it. The PP of that move slot for the rest of the game,
/// within one point per such use.
pub const PRESSURE_UNSEEN: &str = "pressure_unseen";

/// The HP a Substitute lost to a hit is not in a log: the attacker's last damage, except a first hit that broke
/// it (a quarter of the holder's maximum HP).
pub const SUB_DEALT: &str = "sub_dealt";

/// A failed Trick or Switcheroo whose target the log did not show, with more than one Pokémon it could have
/// been aimed at and different outcomes: taken as aimed at the one foe whose item could be taken, if one. The
/// rank spread it causes in the ability and item orders of the candidates' sides.
pub const TRICK_UNSEEN: &str = "trick_unseen";

/// A substitute that has taken a hit: its HP is not followed.
pub const SUB_HIT: &str = "sub_hit";

/// A charging move's first turn whose target the log did not show and whose firing line did not settle it
/// (it never fired, or another Pokémon could have been the one named): its kept location and the Pokémon it
/// was aimed at are taken from the choice's location as the record knows it.
pub const TWO_TURN_HIDDEN: &str = "two_turn_hidden";

/// Turns left of confusion, a locked move or a partial trap when the log never shows the end: from the
/// smallest length it has not ruled out.
pub const DRAWN_LEAST: &str = "drawn_least";

/// Sleep turns left when the log never shows the wake: the smallest number it has not ruled out.
pub const SLEEP_LEAST: &str = "sleep_least";

/// A damage amount a percent log does not show exactly (`mon.attacked.damage`, `mon.last_damage`,
/// `mon.hurt_this_turn`): the difference of the filled HP before and after the hit (at least 1), or the filled
/// HP after it.
pub const DAMAGE_PERCENT: &str = "damage_percent";

/// An exact HP the log shows as a percent: the lower middle of the HP values of this build that show it (a
/// colour letter narrows them first); below the exact point when none does.
pub const HP_PERCENT: &str = "hp_percent";

/// The queue at a replace in the middle of a turn: the Residual action only.
pub const MID_QUEUE: &str = "mid_queue";

/// Speed-order numbers and caches the engine rebuilds: as the engine sets them from the built State.
pub const ENGINE_CACHE: &str = "engine_cache";

/// A rampage use by a Pokémon already confused whose next action was a hit in confusion or a `cant` line: no
/// line shows whether the lock was still on. Taken as ended on that use (the smallest length the log has not
/// ruled out); the lock and the options that follow from it, until the next move line or until it leaves.
pub const LOCK_STOPPED: &str = "lock_stopped";
/// The same lock when its user fainted, was forced out or saw the game end before its next action: taken as
/// ended; the lock volatile and the options parts a lock sets, until it leaves or the game ends.
pub const LOCK_GONE: &str = "lock_gone";

/// A status move with no target shown that failed on its user where a Pokémon it could reach stood behind a
/// Substitute: read as the Substitute's block (a success), its result of last turn.
pub const STATUS_BLOCK_UNSEEN: &str = "status_block_unseen";

/// Every rule of the builder's table of what a public log cannot show: its id (the `Fill.rule` it gives) and
/// its text.
pub const FILL_RULES: &[(&str, &str)] = &[
    (TLOC_NOT_SHOWN, "a move's target location not shown"),
    (TLOC_DRAWN, "a move's target location drawn at random among two foes"),
    (TLOC_KEPT, "a hidden target location used again by a later move line that did not show it"),
    (STALE_FLAGS, "turn-start flags of a Pokémon off the field"),
    (PRESSURE_UNSEEN, "Pressure on a hidden target"),
    (SUB_DEALT, "the HP a Substitute lost to a hit, which the log does not show"),
    (TRICK_UNSEEN, "failed item swap with a hidden target"),
    (SUB_HIT, "Substitute's HP after it was made"),
    (TWO_TURN_HIDDEN, "a charging move's location and target not shown"),
    (DRAWN_LEAST, "turns left of a drawn condition, the smallest the log has not ruled out"),
    (SLEEP_LEAST, "sleep turns left, the smallest the log has not ruled out"),
    (DAMAGE_PERCENT, "damage amount in a percent log"),
    (HP_PERCENT, "an HP shown as a percent: the lower middle of the values of the build that show it"),
    (MID_QUEUE, "the queue at a replace in the middle of a turn: the Residual action only"),
    (ENGINE_CACHE, "speed-order numbers and caches: as the engine sets them from the built State"),
    (LOCK_STOPPED, "a rampage use by an already confused Pokémon whose next action is a hit in confusion or a cant"),
    (LOCK_GONE, "a rampage use by an already confused Pokémon that fainted, was forced out or saw the game end before its next action"),
    (STATUS_BLOCK_UNSEEN, "a status move with no target shown that failed on its user, read as blocked by a Substitute"),
];

/// The text of a rule id of `FILL_RULES` or `GATE_CASES` (the id itself when it is neither).
pub fn fill_text(id: &str) -> &str {
    FILL_RULES.iter().chain(GATE_CASES).find(|r| r.0 == id).map_or(id, |r| r.1)
}

/// One row of the exempt table: a rule of `FILL_RULES`, the State fields its value may differ in, and the
/// columns of the open observation those fields reach (empty: read by no observation column).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Exempt {
    pub rule: &'static str,
    pub fields: &'static [&'static str],
    pub columns: &'static [&'static str],
    /// How the fields reach those columns, or why they reach none.
    pub how: &'static str,
}

/// The locked own position's row of `actions`: where the engine keeps a locked move's target.
const LOCKED_ROW: &[&str] = &["actions.damage", "actions.damage_max", "actions.effectiveness", "actions.aim"];

/// The mask, the locked row's target, and the accuracy, category and type of the move a lock keeps.
const LOCK_ACTIONS: &[&str] = &["mask", "actions.aim", "actions.accuracy", "actions.category", "actions.type"];

/// The builder's exempt table with the observation columns each exempt field reaches.
pub const EXEMPT_TABLE: &[Exempt] = &[
    Exempt {
        rule: TLOC_NOT_SHOWN,
        fields: &["mon.last_move_tloc"],
        columns: LOCKED_ROW,
        how: "read as the kept target of a locked move at its next use (the view's kept location, in that position's row of actions), as an instructed move's target when it is not 0, and as a charging move's kept location when the charge starts",
    },
    Exempt { rule: TLOC_DRAWN, fields: &["mon.last_move_tloc"], columns: LOCKED_ROW, how: "as for a target location not shown" },
    Exempt { rule: TLOC_KEPT, fields: &["mon.last_move_tloc"], columns: LOCKED_ROW, how: "as for a target location not shown" },
    Exempt {
        rule: TWO_TURN_HIDDEN,
        fields: &["vol.data", "vol.source"],
        columns: LOCKED_ROW,
        how: "the two-turn state's stored location is the kept target of the charging move's second turn; its source is read by no column",
    },
    Exempt {
        rule: STALE_FLAGS,
        fields: &["mon.moves.disabled", "mon.moves.disabled_hidden", "mon.trapped", "mon.trap_hidden"],
        columns: &[],
        how: "not read: the options are made for Pokémon on the field only, and the flags are set again when it comes back",
    },
    Exempt {
        rule: PRESSURE_UNSEEN,
        fields: &["mon.moves.pp"],
        columns: &["rows.moves.pp"],
        how: "the PP share of that move slot in the Pokémon's row (own side, and the other side in the open view); a slot whose PP is 0 on one side only would also change the pair mask, which the options gate compares with no exemption",
    },
    Exempt { rule: TRICK_UNSEEN, fields: &["mon.item_order", "mon.ab_order"], columns: &[], how: "not read: ranks of the speed order of effects" },
    Exempt { rule: SUB_HIT, fields: &["vol.hp"], columns: &[], how: "not read: the views keep a Substitute's presence, not its HP" },
    Exempt { rule: SUB_DEALT, fields: &["mon.last_damage"], columns: &[], how: "not read by the views" },
    Exempt {
        rule: DRAWN_LEAST,
        fields: &["vol.duration", "vol.data"],
        columns: &[],
        how: "not read: the views keep which conditions stand, not their turns left; the lock itself (the condition's presence) is exact",
    },
    Exempt { rule: SLEEP_LEAST, fields: &["mon.status_time"], columns: &[], how: "not read: the views keep the status, not its turns" },
    Exempt {
        rule: DAMAGE_PERCENT,
        fields: &["mon.attacked.damage", "mon.last_damage", "mon.hurt_this_turn"],
        columns: &[],
        how: "not read by the views",
    },
    Exempt {
        rule: HP_PERCENT,
        fields: &["mon.hp"],
        columns: &[
            "rows.hp",
            "positions.best_hit",
            "actions.damage",
            "actions.damage_max",
            "actions.switch_hit",
            "actions.switch_taken",
            "rows.moves.power",
            "actions.power",
        ],
        how: "the HP share, and the damage shares of the current HP; move power where the move's power reads HP",
    },
    Exempt {
        rule: LOCK_STOPPED,
        fields: &["pos.volatiles", "mon.trapped", "mon.moves.disabled", "options"],
        columns: &["mask", "actions.aim"],
        how: "the lock's presence decides the pair mask (the locked move only, no switch) and the locked row of actions",
    },
    Exempt {
        rule: LOCK_GONE,
        fields: &["pos.volatiles", "options"],
        columns: LOCK_ACTIONS,
        how: "the lock's presence decides the pair mask (the five options parts a lock sets: moves, targets, mega, switches, trapped), the locked row of actions, and the accuracy, category and type columns the locked move sets",
    },
    Exempt { rule: MID_QUEUE, fields: &["queue"], columns: &[], how: "not read: the decision's kind comes from whether the turn is unfinished, which the Residual action alone decides" },
    Exempt { rule: ENGINE_CACHE, fields: &["mon.speed"], columns: &[], how: "not read: the views compute speed from stats, boosts and conditions" },
    Exempt {
        rule: STATUS_BLOCK_UNSEEN,
        fields: &["mon.move_last_turn_result"],
        columns: &[],
        how: "not read by the views; the engine reads it for Stomping Tantrum's and Temper Flare's power and the Metronome item's count",
    },
    Exempt {
        rule: RANDOM_LOCK,
        fields: &["mon.last_move_tloc"],
        columns: LOCKED_ROW,
        how: "a hidden location under a lock in both States whose target the engine draws again at each use (not read by that draw unless the user has Stalwart or Propeller Tail); the view's kept location still reaches the locked row",
    },
    Exempt {
        rule: RECHARGE_LOCK,
        fields: &["mon.last_move_tloc"],
        columns: &[],
        how: "a hidden location while both States hold the recharge turn: the recharge hits no one, and its options are the one forced action",
    },
    Exempt {
        rule: TRAP_CONVENTION,
        fields: &["options.hidden_switches", "options.trapped"],
        columns: &["mask"],
        how: "the engine gives a trap by an ability not yet revealed as hidden switches at the last position in play and as the trap elsewhere; compared per side, which Pokémon is trapped is `mon.trapped` in the state paths",
    },
    Exempt {
        rule: IMPRISON_CONVENTION,
        fields: &["options.hidden_moves"],
        columns: &["mask"],
        how: "the engine gives a move Imprison disables, not yet revealed, as a hidden move entry at the last position in play and as a disabled move elsewhere; compared per side, the move entry itself is compared, and which moves are disabled is `mon.moves.disabled` in the state paths",
    },
    Exempt {
        rule: COMMANDING_DRAW,
        fields: &["mon.last_move_tloc"],
        columns: LOCKED_ROW,
        how: "the location the next use of the lock reads (Stalwart, Propeller Tail); the view's kept location reaches the locked row",
    },
];

/// Cases the gates name inside a rule of `FILL_RULES` (they set no value of their own, so they are not in that
/// list): a hidden location under a random-target lock or a recharge turn, and where the hidden-trap entries
/// are told.
pub const RANDOM_LOCK: &str = "random_lock";
/// Gate case: a recharge turn's stored location, the move before it not shown.
pub const RECHARGE_LOCK: &str = "recharge_lock";
/// Gate case: where the hidden-trap entries are told.
pub const TRAP_CONVENTION: &str = "trap_convention";
/// Where Imprison's hidden move entries are told: the last position in play, as for the hidden-trap entries.
pub const IMPRISON_CONVENTION: &str = "imprison_convention";
/// A random-target lock's stored location that Stalwart or Propeller Tail reads, drawn while a commanding
/// Pokémon stood on the foe side so that no line showed the Pokémon at the location drawn.
pub const COMMANDING_DRAW: &str = "commanding_draw";
/// Every gate case with its description.
pub const GATE_CASES: &[(&str, &str)] = &[
    (RANDOM_LOCK, "a random-target lock's stored location"),
    (RECHARGE_LOCK, "a recharge turn's stored location, the move before it not shown"),
    (TRAP_CONVENTION, "hidden-trap entries compared per side (the last position in play is a convention)"),
    (IMPRISON_CONVENTION, "Imprison's hidden moves compared per side (the last position in play is a convention)"),
    (COMMANDING_DRAW, "a random-target lock's stored location read by Stalwart or Propeller Tail, drawn with a commanding Pokémon on the foe side and no line showing the target"),
];

/// The values a filled damage amount stands for: the field, the Pokémon (side, brought slot), the hit entry for
/// `mon.attacked.damage`, and the range of engine values the two logged percents allow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Range {
    pub field: &'static str,
    pub side: u8,
    pub slot: u8,
    pub index: u8,
    pub lo: u16,
    pub hi: u16,
}

/// A built State and the values in it set by a rule.
#[derive(Clone, Debug)]
pub struct Built {
    pub state: State,
    pub fills: Vec<Fill>,
    /// The damage amounts filled from a percent log, with what the log allows of each.
    pub ranges: Vec<Range>,
}

/// The engine HP of a shown HP for a maximum of `maxhp`, with the range of values that show it.
fn shown_hp(v: u16, color: Option<char>, maxhp: u16) -> (u16, (u16, u16)) {
    if v == 0 {
        return (0, (0, 0));
    }
    // exactly one HP: a hit survived so
    if color == Some('1') {
        return (1, (1, 1));
    }
    let f = crate::hp::fill(v, color, maxhp);
    (f, crate::hp::values(v, color, maxhp).unwrap_or((f, f)))
}

/// A hit's damage as engine HP, for the hit Pokémon's maximum `maxhp`, with the range of amounts the two shown
/// HP allow when the log shows a percent (None where it shows HP exactly).
pub fn amount(d: &Dealt, maxhp: u16) -> (u16, Option<(u16, u16)>) {
    if d.max == 0 {
        return (0, None);
    }
    if d.max == maxhp {
        return (d.before.saturating_sub(d.after), None);
    }
    let (b, (blo, bhi)) = shown_hp(d.before, d.before_color, maxhp);
    let (a, (alo, ahi)) = shown_hp(d.after, d.after_color, maxhp);
    // at exactly one HP before and after: the hit took nothing
    if d.before_color == Some('1') && d.after_color == Some('1') {
        return (0, Some((0, 0)));
    }
    // a damaging hit took at least one HP
    (b.saturating_sub(a).max(1), Some((blo.saturating_sub(ahi).max(1), bhi.saturating_sub(alo).max(1))))
}

/// The HP left after a hit, as engine HP, with its range when the log shows a percent.
pub fn hp_after(d: &Dealt, maxhp: u16) -> (u16, Option<(u16, u16)>) {
    if d.max == 0 || d.max == maxhp {
        return (d.after, None);
    }
    let (a, r) = shown_hp(d.after, d.after_color, maxhp);
    (a, Some(r))
}

/// The class words an error of `build` starts with.
pub const ERR_START: &str = "start";
/// Error class: the record holds another number of members than the sheet.
pub const ERR_ROSTER: &str = "roster";
/// Error class: a Pokémon on the field is not among the picks.
pub const ERR_PICKS: &str = "picks";
/// Every error class.
pub const ERR_CLASSES: [&str; 3] = [ERR_START, ERR_ROSTER, ERR_PICKS];

/// The engine State at a decision.
pub fn build(rec: &DBattle, teams: [&[MonSpec]; 2], picks: &Picks, dec: &Decision, ov: &Overrides) -> Result<Built, String> {
    let mut o = Seeded::new(0);
    let start = State::start_doubles_under(teams, *picks, &mut o, None, ov).map_err(|e| format!("{}: {}", ERR_START, e))?;
    let mut st = start;
    let mut fills = Vec::new();
    let mut ranges = Vec::new();
    for side in 0..2 {
        if rec.sides[side].mons.len() != teams[side].len() {
            return Err(format!("{}: p{} the record holds {} members, the sheet {}", ERR_ROSTER, side + 1, rec.sides[side].mons.len(), teams[side].len()));
        }
        for slot in 0..BROUGHT {
            let r = picks[side][slot] as usize;
            let m = build_mon(rec, teams, picks, side, r, ov, &mut fills, &mut ranges);
            st.sides[side].mons[slot] = m;
        }
        let sr = &rec.sides[side];
        let sd = &mut st.sides[side];
        sd.active = [NO_SLOT; MAX_ACTIVE];
        for pos in 0..POSITIONS {
            if let Some(r) = sr.at[pos] {
                let slot = slot_of(picks, side, r as usize).ok_or_else(|| format!("{}: a Pokémon at a position is not among the picks", ERR_PICKS))?;
                sd.active[pos] = slot as u8;
                let m = &mut sd.mons[slot];
                // revived where it fainted: it stands there, not active
                let on = !m.fainted && !sr.mons[r as usize].t.inactive;
                m.is_active = on;
                m.is_started = on;
            }
        }
        sd.total_fainted = sr.t.faints;
        sd.pokemon_left = BROUGHT as u8 - sd.mons[..BROUGHT].iter().filter(|m| m.fainted).count() as u8;
        sd.fainted_this_turn = sr.t.faint_this;
        sd.fainted_last_turn = sr.t.faint_last;
        for (i, &r) in sr.t.order.iter().enumerate().take(BROUGHT) {
            if let Some(slot) = slot_of(picks, side, r as usize) {
                sd.order[i] = slot as u8;
            }
        }
        sd.mega_spent = sr.mega_spent;
        if sr.mega_spent {
            for m in sd.mons.iter_mut() {
                m.can_mega = None;
            }
        }
        sd.pos = [Position::default(); MAX_ACTIVE];
        sd.conds = [SideCond::default(); MAX_SIDE_CONDS];
        sd.nconds = 0;
        for c in sr.conds.iter().take(MAX_SIDE_CONDS) {
            let by = sr.t.cond_by.iter().find(|x| x.0 == c.c).and_then(|x| x.1);
            let base = c.c.data().duration as i8;
            let item = sr.t.cond_item.iter().find(|x| x.0 == c.c).map_or(ItemState::Unknown, |x| x.1);
            let clay = (c.c == conds::REFLECT || c.c == conds::LIGHTSCREEN || c.c == conds::AURORAVEIL) && by.map_or(false, |b| held_then(item, teams, b) == items::LIGHTCLAY);
            let full = if clay { 8 } else { base };
            let duration = if full > 0 { full - residuals(rec.turn, c.since, dec.kind) } else { 0 };
            let order = sr.t.cond_orders.iter().find(|x| x.0 == c.c).map_or(0, |x| x.1.min(u16::MAX as u32) as u16);
            let source = by.and_then(|b| slot_of(picks, b.0 as usize, b.1 as usize).map(|s| b.0 * 4 + s as u8)).unwrap_or(NO_MON);
            let n = sd.nconds as usize;
            sd.conds[n] = SideCond { id: c.c, layers: c.layers, duration, order, data: 0, source, turn: 0 };
            sd.nconds += 1;
        }
    }
    st.turn = rec.turn as u16;
    st.mid_turn = dec.kind != Kind::Turn;
    st.queue.clear();
    // a replace in the middle of a turn: the move actions still queued, then the Residual action
    if dec.kind == Kind::MidReplace {
        mid_queue(rec, teams, picks, dec, ov, &mut st, &mut fills);
    }
    st.nfaints = 0;
    // the active Pokémon: none once a move has begun, but a foreseen attack's hit leaves its user and target
    st.active_pokemon = NO_MON;
    st.active_target = if rec.t.moved_once { NO_MON } else { 0 };
    let code = |m: (u8, u8)| slot_of(picks, m.0 as usize, m.1 as usize).map(|s| m.0 * 4 + s as u8);
    if let Some((u, t)) = rec.t.future_hit {
        if let (Some(a), Some(b)) = (code(u), code(t)) {
            st.active_pokemon = a;
            st.active_target = b;
        }
    }
    st.active_move = MoveId::NONE;
    st.last_move = rec.t.last_move.unwrap_or(MoveId::NONE);
    st.field = Field::default();
    // a use the Choice lock stopped before it began made no active move of its own
    let stopped: usize = (0..2)
        .map(|side| rec.sides[side].mons.iter().enumerate().map(|(r, m)| m.t.charges.iter().filter(|c| lock_failed(c, teams, side, r)).count()).sum::<usize>())
        .sum();
    st.active_uid = rec.t.uid.wrapping_sub(stopped as u32);
    if let Some((w, since)) = rec.weather {
        let base = w.data().duration as i8;
        let rock = match w {
            c if c == conds::RAINDANCE => items::DAMPROCK,
            c if c == conds::SUNNYDAY => items::HEATROCK,
            c if c == conds::SANDSTORM => items::SMOOTHROCK,
            c if c == conds::SNOWSCAPE || c == conds::HAIL => items::ICYROCK,
            _ => ItemId::NONE,
        };
        let full = if base > 0 && !rock.is_none() && rec.t.weather_by.map_or(false, |b| held_then(rec.t.weather_item, teams, b) == rock) { 8 } else { base };
        st.field.weather = FieldCond { id: w, duration: if full > 0 { full - residuals(rec.turn, since, dec.kind) } else { 0 }, targeted: false };
    }
    if let Some((t, since)) = rec.terrain {
        let base = t.data().duration as i8;
        let full = if base > 0 && rec.t.terrain_by.map_or(false, |b| held_then(rec.t.terrain_item, teams, b) == items::TERRAINEXTENDER) { 8 } else { base };
        st.field.terrain = FieldCond { id: t, duration: if full > 0 { full - residuals(rec.turn, since, dec.kind) } else { 0 }, targeted: false };
    }
    for &(c, since) in rec.rooms.iter().take(MAX_PSEUDO) {
        let base = c.data().duration as i8;
        let n = st.field.npseudo as usize;
        st.field.pseudo[n] = FieldCond { id: c, duration: if base > 0 { base - residuals(rec.turn, since, dec.kind) } else { 0 }, targeted: false };
        st.field.npseudo += 1;
    }
    st.effect_order = rec.t.order.min(u16::MAX as u32) as u16;
    // forms the log shows, abilities, types and Transform, and the speeds the engine keeps
    {
        let mut sim = Sim::new(&mut st, &mut o);
        for side in 0..2 {
            for slot in 0..BROUGHT {
                let r = picks[side][slot] as usize;
                let mr = &rec.sides[side].mons[r];
                let t = &mr.t;
                let on = mr.position.is_some() && !mr.fainted;
                let set_sp = sim.s.sides[side].mons[slot].set_species;
                let base = lasting_form(mr).filter(|b| details_name(*b) != details_name(set_sp));
                let xform = t.xform.filter(|_| on && mr.transformed.is_some());
                let now = match (on, xform) {
                    (true, Some(x)) => x.form,
                    (true, None) if mr.form.0 != 0 => mr.form,
                    _ => base.unwrap_or(set_sp),
                };
                if xform.is_some() || details_name(now) != details_name(sim.s.sides[side].mons[slot].species) {
                    sim.set_species(side, slot, now);
                }
                if let Some(b) = base {
                    let m = &mut sim.s.sides[side].mons[slot];
                    m.base_species = b;
                    let lost = m.maxhp - m.hp;
                    sim.update_max_hp(side, slot);
                    let m = &mut sim.s.sides[side].mons[slot];
                    if !m.fainted {
                        m.hp = match mr.hp {
                            Some((hp, max)) if max == m.maxhp => hp,
                            Some((hp, _)) => crate::hp::fill(hp, mr.hp_color, m.maxhp),
                            None => m.maxhp.saturating_sub(lost).max(1),
                        };
                    }
                }
                let own = own_ability(rec, teams, side, r);
                let m = &mut sim.s.sides[side].mons[slot];
                m.base_ability = own;
                m.ability = match t.ab_now {
                    Some(a) if on => ability_of(teams, a),
                    _ => own,
                };
                if let Some(x) = xform {
                    transform(m, x, ov, t, teams, (side, r, slot as u8), &mut fills);
                }
                if let (true, Some(ts)) = (on, t.types) {
                    m.types = ts.types;
                    m.ntypes = ts.n;
                    m.added_type = ts.added;
                }
                ability_state(m, mr, on, teams);
            }
        }
        // Guard Split and Power Split: the two stats averaged in order, Speed Swap: the speeds swapped (each
        // Pokémon's own stats again after it left or changed form), kept while each stays on the field in the
        // same form
        let mut work: Vec<((u8, u8), u32, [u16; 5])> = Vec::new();
        for &(mv, (a, ea, fa), (b, eb, fb)) in &rec.t.splits {
            let (i, j) = if mv == moves::GUARDSPLIT { (1, 3) } else { (0, 2) };
            let at = |x: (u8, u8)| slot_of(picks, x.0 as usize, x.1 as usize);
            let (Some(sa), Some(sb)) = (at(a), at(b)) else { continue };
            let mut now = |x: (u8, u8), e: u32, form: SpeciesId, s: usize| -> usize {
                // the stats it had in its form then: the built ones while it holds that form
                let m = &sim.s.sides[x.0 as usize].mons[s];
                let stats = if m.species == form { m.stats } else { form_stats(m, form) };
                match work.iter().position(|w| w.0 == x) {
                    Some(n) if work[n].1 == e => n,
                    Some(n) => {
                        work[n] = (x, e, stats);
                        n
                    }
                    None => {
                        work.push((x, e, stats));
                        work.len() - 1
                    }
                }
            };
            let na = now(a, ea, fa, sa);
            let nb = now(b, eb, fb, sb);
            if mv == moves::SPEEDSWAP {
                let (x, y) = (work[na].2[4], work[nb].2[4]);
                work[na].2[4] = y;
                work[nb].2[4] = x;
                continue;
            }
            for k in [i, j] {
                let v = ((work[na].2[k] as u32 + work[nb].2[k] as u32) / 2) as u16;
                work[na].2[k] = v;
                work[nb].2[k] = v;
            }
        }
        for (x, e, stats) in work {
            let r = &rec.sides[x.0 as usize].mons[x.1 as usize];
            if let (true, Some(s)) = (r.t.stat_sets == e && r.position.is_some() && !r.fainted, slot_of(picks, x.0 as usize, x.1 as usize)) {
                sim.s.sides[x.0 as usize].mons[s].stats = stats;
            }
        }
        trick_orders(rec, picks, &mut sim.s, &mut fills);
        symbiosis_orders(rec, teams, picks, &mut sim.s);
        volatiles(rec, teams, picks, ov, dec.kind, sim.s, &mut fills);
        if dec.kind == Kind::MidReplace {
            sure_flinch(rec, picks, sim.s);
        }
        sim.update_speed();
        // the speeds the engine set last: each built from the record as it was then (a switch-in's own, else the
        // last for all); one that left since has its form's stat (leaving resets the form)
        let then = rec.t.speed_rec.as_ref().and_then(|x| build(x, teams, picks, dec, ov).ok().map(|b| (x, b)));
        for side in 0..2 {
            for slot in 0..BROUGHT {
                let r = picks[side][slot] as usize;
                let now = &rec.sides[side].mons[r];
                let on = now.position.is_some() && !now.fainted;
                let m = &mut sim.s.sides[side].mons[slot];
                if let (true, Some(x)) = (on, &now.t.speed_in) {
                    if let Ok(b) = build(x, teams, picks, dec, ov) {
                        m.speed = b.state.sides[side].mons[slot].speed;
                    }
                    continue;
                }
                let Some((x, b)) = &then else { continue };
                let was = &x.sides[side].mons[r];
                let was_on = was.position.is_some() && !was.fainted;
                if on && was_on && was.t.entries == now.t.entries {
                    m.speed = b.state.sides[side].mons[slot].speed;
                } else if was_on || was.t.entries != now.t.entries {
                    m.speed = m.stats[4] as i32;
                }
            }
        }
    }
    slot_conds(rec, picks, &mut st);
    // the flags of the turn start; a replace keeps those set at the last turn start each Pokémon stood at,
    // and its volatiles (no turn start ran)
    let vols: Vec<_> = st.sides.iter().map(|s| s.pos.iter().map(|x| (x.volatiles, x.nvolatiles)).collect::<Vec<_>>()).collect();
    st.turn_start_flags();
    if dec.kind != Kind::Turn {
        for (side, v) in vols.iter().enumerate() {
            for (pos, &(a, n)) in v.iter().enumerate() {
                st.sides[side].pos[pos].volatiles = a;
                st.sides[side].pos[pos].nvolatiles = n;
            }
        }
    }
    // a room's handler state names a target once a handler ran on a Pokémon: at a move, and Gravity's at a
    // turn start
    for (i, &(c, since)) in rec.rooms.iter().take(st.field.npseudo as usize).enumerate() {
        let x = &mut st.field.pseudo[i];
        if c == conds::GRAVITY {
            x.targeted = since < rec.turn || dec.kind == Kind::Turn || rec.t.room_used.contains(&c);
        } else if c == conds::WONDERROOM {
            x.targeted = rec.t.room_used.contains(&c);
        }
    }
    if dec.kind != Kind::Turn {
        start_flags(rec, teams, picks, dec, ov, &mut st)?;
        replace_request(&mut st, dec, rec, picks);
    }
    off_field_flags(rec, teams, picks, dec, ov, &mut st)?;
    for side in 0..2 {
        for slot in 0..BROUGHT {
            if st.sides[side].pos_of_slot(slot).is_none() {
                fills.push(Fill::new(STALE_FLAGS, side as u8, slot as u8));
            }
        }
    }
    Ok(Built { state: st, fills, ranges })
}

/// In the middle of a turn: a Pokémon a move that always flinches hurt this turn keeps its flinch, unless its
/// ability stops it; so does one a later line shows flinched this turn, hurt already by a move that can flinch.
fn sure_flinch(rec: &DBattle, picks: &Picks, st: &mut State) {
    for side in 0..2 {
        for pos in 0..POSITIONS {
            let Some(r) = rec.alive_at(side, pos) else { continue };
            let t = &rec.sides[side].mons[r as usize].t;
            let shown = || t.flinch_hit.filter(|x| x.1 == rec.turn && rec.t.flinched.contains(&((side as u8, r), rec.turn)));
            let Some((by, turn)) = t.sure_flinch.filter(|x| x.1 == rec.turn).or_else(shown) else { continue };
            let (Some(slot), Some(bs)) = (slot_of(picks, side, r as usize), slot_of(picks, by.0 as usize, by.1 as usize)) else { continue };
            let ab = st.sides[side].mons[slot].ability;
            let x = &mut st.sides[side].pos[pos];
            let has = x.volatiles[..x.nvolatiles as usize].iter().any(|v| v.id == conds::FLINCH);
            if turn != rec.turn || has || ab == abilities::INNERFOCUS || ab == abilities::SHIELDDUST || (x.nvolatiles as usize) >= MAX_VOLATILES {
                continue;
            }
            x.volatiles[x.nvolatiles as usize] = Volatile { id: conds::FLINCH, duration: 1, source: by.0 * 4 + bs as u8, ..Default::default() };
            x.nvolatiles += 1;
        }
    }
}

/// The conditions with a drawn length whose turns left are taken from the look-ahead, in the order a
/// `DRAWN_LEAST` fill names them (`at` is the position plus twice the index here).
pub const DRAWN: [Cond; 3] = [conds::CONFUSION, conds::LOCKEDMOVE, conds::PARTIALLYTRAPPED];

/// The volatiles of the Pokémon on the field, from the record, as the engine keeps them.
fn volatiles(rec: &DBattle, teams: [&[MonSpec]; 2], picks: &Picks, ov: &Overrides, kind: Kind, st: &mut State, fills: &mut Vec<Fill>) {
    let code = |m: (u8, u8)| slot_of(picks, m.0 as usize, m.1 as usize).map_or(NO_MON, |s| m.0 * 4 + s as u8);
    for side in 0..2 {
        let sr = &rec.sides[side];
        for pos in 0..POSITIONS {
            let Some(r) = sr.at[pos] else { continue };
            let mr = &sr.mons[r as usize];
            if mr.fainted {
                continue;
            }
            let Some(slot) = slot_of(picks, side, r as usize) else { continue };
            let me = side as u8 * 4 + slot as u8;
            let (ability, item, tloc, grass) = {
                let m = &st.sides[side].mons[slot];
                let grass = m.types[..(m.ntypes as usize).min(2)].contains(&Type::Grass) || m.added_type == Type::Grass;
                (m.ability, m.item, m.last_move_tloc, grass)
            };
            let mut out: Vec<Volatile> = Vec::new();
            // a charging move that fired this turn keeps its two-turn state until the residual
            let mut vols = mr.volatiles.clone();
            if let (Kind::MidReplace, Some((t, i, v))) = (kind, mr.t.fired) {
                if t == rec.turn && !vols.iter().any(|x| x.c == conds::TWOTURNMOVE) {
                    vols.insert(i.min(vols.len()), v);
                }
            }
            // a charging move's first turn: the location it keeps (settled by the line that fires it, else its
            // choice's) and the Pokémon there, which caused its state
            let two = vols.iter().find(|v| v.c == conds::TWOTURNMOVE).map(|v| {
                let loc = rec.t.drawn.iter().find(|d| d.0 == v.ep).map_or(tloc, |d| d.1);
                // the Pokémon that stood there at the charge (when the record kept them), else now
                let stood = if v.stood == [[None; 2]; 2] { [rec.sides[0].at, rec.sides[1].at] } else { v.stood };
                // a foe that fell before the charge: the move went at the other one
                let at = match loc {
                    x if x > 0 => stood[1 - side][x as usize - 1].or(stood[1 - side][2 - x as usize]).map(|r| (1 - side as u8, r)),
                    x if x < 0 => stood[side][(-x) as usize - 1].map(|r| (side as u8, r)),
                    _ => None,
                };
                if !rec.t.drawn.iter().any(|d| d.0 == v.ep) && v.source.is_none() {
                    fills.push(Fill::new(TWO_TURN_HIDDEN, side as u8, pos as u8));
                }
                // a foe's Follow Me or Rage Powder of the charge turn took the move when the sheets let it
                let tracks = v.mv.data().tracks_target || ability == abilities::STALWART || ability == abilities::PROPELLERTAIL;
                let single = !matches!(v.mv.data().target, Target::All | Target::FoeSide | Target::AllySide | Target::AllyTeam | Target::AllAdjacent | Target::AllAdjacentFoes | Target::Allies);
                let redirect = v.redirect.filter(|&(_, powder)| {
                    let immune = grass || ability == abilities::OVERCOAT;
                    single && !tracks && !(powder && immune)
                });
                (loc, redirect.map(|x| x.0).or(v.source).or(at), v.mv)
            });
            for v in &vols {
                // a condition kept only with an ability or an item (a Choice lock: any Choice item)
                let item_ok = match v.if_item {
                    ItemId::NONE => true,
                    // a lock whose Choice item was lost this turn stays until the turn start
                    _ if v.c == conds::CHOICELOCK => {
                        item.data().is_choice
                            || v.lost.map_or(false, |(t, before)| {
                                let before = if before == ItemId::NONE { teams[side][r as usize].item } else { before };
                                kind != Kind::Turn && t == rec.turn && before.data().is_choice
                            })
                    }
                    // the Metronome item's count stays after its item is lost, to the holder's next move
                    i if v.c == conds::METRONOME => {
                        i == item || v.lost.map_or(false, |(_, before)| (if before == ItemId::NONE { teams[side][r as usize].item } else { before }) == i)
                    }
                    i => i == item,
                };
                if (v.if_ability != AbilityId::NONE && v.if_ability != ability) || !item_ok {
                    continue;
                }
                let source = v.source.map_or(me, code);
                let mut x = Volatile { id: v.c, duration: v.dur, counter: v.counter, mv: v.mv, source, data: v.data, data2: v.data2, data3: v.data3, ..Default::default() };
                // a drawn length: from the look-ahead, else the smallest the log has not ruled out
                if let Some(k) = DRAWN.iter().position(|&c| c == v.c) {
                    let (n, least) = rec.t.drawn.iter().find(|d| d.0 == v.ep).map_or_else(|| (crate::follow::track::least_of(v).unwrap_or(0), true), |d| (d.1, d.2));
                    if least {
                        fills.push(Fill::new(DRAWN_LEAST, side as u8, (pos + 2 * k) as u8));
                    }
                    match v.c {
                        c if c == conds::CONFUSION => x.data = n - v.n,
                        c if c == conds::LOCKEDMOVE => {
                            // the lock ended on its last use
                            if v.n >= n {
                                // begun while confused and no line shows its end
                                let open = rec.t.lock_open.iter().find(|x| x.0 == v.ep).map(|x| x.1);
                                let rule = match open {
                                    Some(crate::follow::track::LOCK_NEXT_STOPPED) => Some(LOCK_STOPPED),
                                    Some(crate::follow::track::LOCK_GONE_FIRST) => Some(LOCK_GONE),
                                    _ => None,
                                };
                                if let (true, true, Some(rule)) = (least, v.quiet, rule) {
                                    fills.push(Fill { mv: Some(slot as u8), ..Fill::new(rule, side as u8, pos as u8) });
                                }
                                continue;
                            }
                            x.data = n - v.res;
                        }
                        _ => {
                            x.duration = n - v.res;
                            let band = v.source.map_or(false, |s| held(rec, teams, s) == items::BINDINGBAND);
                            x.data = if band { 6 } else { 8 };
                        }
                    }
                }
                if let Some((loc, src, mv)) = two {
                    if v.c == conds::TWOTURNMOVE || Cond::from_id(mv.id()) == Some(v.c) {
                        x.source = src.map_or(me, code);
                    }
                    if v.c == conds::TWOTURNMOVE {
                        x.data = loc;
                    }
                }
                // a trap and its trapper are linked; the trapper keeps a bit for each Pokémon it traps
                if v.c == conds::TRAPPED && v.source.is_some() {
                    x.linked = true;
                }
                if v.c == conds::TRAPPER {
                    x.linked = true;
                    let mut bits = 0u8;
                    for s in 0..2 {
                        for q in 0..POSITIONS {
                            let Some(o) = rec.alive_at(s, q) else { continue };
                            let traps = rec.sides[s].mons[o as usize].volatiles.iter().any(|t| t.c == conds::TRAPPED && t.source == Some((side as u8, r)));
                            if traps {
                                bits |= 1 << (code((s as u8, o)) & 7);
                            }
                        }
                    }
                    x.data = bits as i8;
                }
                // Substitute: full when made, from its maker's HP (one handed on by Baton Pass or Shed Tail keeps
                // the maker as its source); its later HP is not followed
                if v.c == conds::SUBSTITUTE {
                    let maker = v.source.filter(|s| s.0 as usize == side).map_or(r as usize, |s| s.1 as usize);
                    x.hp = 2 * (teams_maxhp(teams, side, maker, ov) / 4) as i16;
                    if mr.t.sub_hit {
                        fills.push(Fill::new(SUB_HIT, side as u8, pos as u8));
                    }
                }
                out.push(x);
            }
            let x = &mut st.sides[side].pos[pos];
            x.clear_vols();
            for v in out.into_iter().take(MAX_VOLATILES) {
                x.volatiles[x.nvolatiles as usize] = v;
                x.nvolatiles += 1;
            }
        }
    }
}

/// Residual phases run since a condition started in turn `since` (0: before the first turn).
fn residuals(turn: u32, since: u32, kind: Kind) -> i8 {
    // set after this turn's residual: none has passed yet
    if since > turn {
        return 0;
    }
    let n = turn.saturating_sub(since.max(1)) + (kind == Kind::EndReplace) as u32;
    n.min(100) as i8
}

/// The item a roster member holds now: as the log shows it, else the sheet's.
fn held(rec: &DBattle, teams: [&[MonSpec]; 2], m: (u8, u8)) -> ItemId {
    match rec.sides[m.0 as usize].mons[m.1 as usize].item {
        ItemState::Held(i) => i,
        ItemState::Gone(_) => ItemId::NONE,
        ItemState::Unknown => teams[m.0 as usize][m.1 as usize].item,
    }
}

/// The item a Pokémon held when the record showed `item` for it: an item not yet shown is the sheet's.
fn held_then(item: ItemState, teams: [&[MonSpec]; 2], m: (u8, u8)) -> ItemId {
    match item {
        ItemState::Held(i) => i,
        ItemState::Gone(_) => ItemId::NONE,
        ItemState::Unknown => teams[m.0 as usize][m.1 as usize].item,
    }
}

fn teams_maxhp(teams: [&[MonSpec]; 2], side: usize, r: usize, ov: &Overrides) -> u16 {
    build_mon_under(&teams[side][r], ov).maxhp
}

/// The brought slot of a roster member.
/// The queue at a replace in the middle of a turn: the move actions the rest of the turn shows still queued, as
/// the engine resolved them at the start of the move action before the replace, in its order, then the
/// Residual action. With no reading of the rest of the turn (a log cut there), the Residual action alone.
/// An action whose move no line shows (its Pokémon fainted, was stopped or left first) keeps no move.
fn mid_queue(rec: &DBattle, teams: [&[MonSpec]; 2], picks: &Picks, dec: &Decision, ov: &Overrides, st: &mut State, fills: &mut Vec<Fill>) {
    use crate::follow::{Aim, Choice};
    let residual = Action { kind: ActionKind::Residual, order: order::RESIDUAL, side: NO_SIDE, speed: 1, ..Default::default() };
    let q = rec.t.mid_id.and_then(|id| rec.t.mid_queues.iter().find(|q| q.0 == id));
    let then = q.and_then(|_| rec.t.speed_rec.as_ref()).and_then(|x| build(x, teams, picks, dec, ov).ok());
    let (Some((_, acts)), Some(then)) = (q, then) else {
        st.queue.push(residual);
        fills.push(Fill::new(MID_QUEUE, 0, 0));
        return;
    };
    let mut then = then.state;
    let mut o = Seeded::new(0);
    let mut out: Vec<Action> = Vec::new();
    // the action that asked for the replace: a Pokémon that fainted before it acted had its action run (with no
    // line) before this one when it sorts first (its move not shown: priority taken as 0)
    let actor = rec.t.actor.and_then(|(s, r)| {
        let slot = slot_of(picks, s as usize, r as usize)?;
        let mv = rec.sides[s as usize].mons[r as usize].last_move?;
        let m = &then.sides[s as usize].mons[slot];
        let (pr, _) = move_priority(&then, m, mv, false, 0);
        Some((pr, Sim::new(&mut then, &mut o).action_speed(s as usize, slot)))
    });
    for a in acts {
        let side = a.m.0 as usize;
        let Some(slot) = slot_of(picks, side, a.m.1 as usize) else { continue };
        let p = (side, slot);
        let Some(pos) = then.pos_of(p) else { continue };
        let m = &then.sides[side].mons[slot];
        let index_of = |mv: MoveId| if mv == moves::STRUGGLE { cg_engine::sim::battle::STRUGGLE } else { m.moves().iter().position(|x| x.id == mv).map_or(cg_engine::sim::battle::NOSLOT, |i| i as u8) };
        let lock = then.locked_move(p);
        let (index, mv, aim, mega) = match (lock, a.choice) {
            (Some(l), _) if l.is_none() => (cg_engine::sim::battle::RECHARGE, MoveId::NONE, 0, false),
            (Some(l), _) => {
                let two = then.sides[side].pos[pos].volatiles.iter().take(then.sides[side].pos[pos].nvolatiles as usize).find(|v| v.id == conds::TWOTURNMOVE).map_or(0, |v| v.data);
                (index_of(l), l, if two != 0 { two } else { m.last_move_tloc }, false)
            }
            (None, Choice::Move { mv, aim, mega }) => (index_of(mv), mv, if let Aim::At(x) = aim { x } else { 0 }, mega),
            // no line shows the move
            _ => (cg_engine::sim::battle::NOSLOT, MoveId::NONE, 0, false),
        };
        let ghost = m.has_type(Type::Ghost);
        let curse_self = mv == moves::CURSE && !ghost;
        let am = if index == cg_engine::sim::battle::STRUGGLE { moves::STRUGGLE } else { mv };
        let d = am.data();
        let status = d.category == Category::Status && index != cg_engine::sim::battle::RECHARGE;
        // resolveAction's location for a move with none chosen: the first foe standing where the engine would
        // draw again at use, the user for its own side's moves
        let mut tloc = aim;
        if tloc == 0 && index != cg_engine::sim::battle::RECHARGE && !mv.is_none() {
            let t = if curse_self { Target::Self_ } else { d.target };
            // the first foe standing in the log's order of positions
            let fs = 1 - side;
            let first = (0..2).map(|lp| rec.log_pos(fs, lp)).filter_map(|q| then.at(fs, q)).find(|&f| {
                let pf = &then.sides[f.0].pos[then.pos_of(f).unwrap_or(0)];
                then.sides[f.0].mons[f.1].hp > 0 && !pf.volatiles[..pf.nvolatiles as usize].iter().any(|v| v.id == conds::COMMANDING)
            });
            let pick = match t {
                Target::Self_ | Target::All | Target::AllySide | Target::AllyTeam | Target::AdjacentAllyOrSelf => Some(p),
                Target::AdjacentAlly => then.adjacent_allies(p).iter().find(|&x| x != p),
                Target::Allies => Some(p),
                _ => first.or_else(|| then.at(fs, rec.log_pos(fs, 0))),
            };
            tloc = pick.and_then(|x| then.loc_of(p, x)).unwrap_or(0);
        }
        // originalTarget: the Pokémon at that location when the choices were made
        let orig = if tloc == 0 {
            NO_MON
        } else {
            let (s2, pos2) = if tloc < 0 { (side, (-tloc - 1) as usize) } else { (1 - side, (tloc - 1) as usize) };
            a.at.get(s2).and_then(|x| x.get(pos2)).copied().flatten().and_then(|r| slot_of(picks, s2, r as usize)).map_or(NO_MON, |s| (s2 * 4 + s) as u8)
        };
        // fractional priority: Quick Claw or Quick Draw shown, else Stall, else Mycelium Might on a status move
        let ab = m.ability;
        let frac: i8 = if a.quick {
            1
        } else if ab == abilities::STALL || (ab == abilities::MYCELIUMMIGHT && status) {
            -1
        } else {
            0
        };
        let (pr, prankster) = move_priority(&then, m, am, index == cg_engine::sim::battle::RECHARGE, frac);
        let speed = Sim::new(&mut then, &mut o).action_speed(side, slot);
        // one that fainted before the action began ran its action first (popped) when it sorted ahead (a tie's
        // draw is not shown: taken as behind); one standing then that did not act sorted behind and stays queued
        let fell = rec.sides[side].mons[a.m.1 as usize].fainted && !a.acted && mv.is_none();
        let fell_before = fell && rec.t.speed_rec.as_ref().map_or(false, |x| x.sides[side].mons.get(a.m.1 as usize).map_or(false, |m| m.fainted));
        if let (true, Some(x)) = (fell_before, actor) {
            if (pr, speed) > x {
                continue;
            }
        }
        let mega = mega && index != cg_engine::sim::battle::STRUGGLE && index != cg_engine::sim::battle::RECHARGE;
        out.push(Action { kind: ActionKind::Move, order: order::MOVE, priority: pr, speed, side: side as u8, slot: slot as u8, move_index: index, mv, mega, frac, prankster, tloc, orig_target: orig, curse_self, ..Default::default() });
    }
    // the engine's order: priority, then speed; ties as the rest of the turn ran them
    out.sort_by(|x, y| (y.priority, y.speed).cmp(&(x.priority, x.speed)));
    for x in out {
        st.queue.push(x);
    }
    st.queue.push(residual);
}

/// A move action's priority in tenths as the engine resolves it (the abilities that change it, Grassy Glide), and
/// whether Prankster raised it.
fn move_priority(st: &State, m: &Mon, mv: MoveId, recharge: bool, frac: i8) -> (i16, bool) {
    let d = mv.data();
    let status = d.category == Category::Status && !recharge;
    let mut pr = d.priority as i16;
    if mv == moves::GRASSYGLIDE && st.field.terrain.id == conds::GRASSYTERRAIN {
        pr += 1;
    }
    let ab = m.ability;
    let mut prankster = false;
    if ab == abilities::PRANKSTER && status {
        pr += 1;
        prankster = true;
    } else if ab == abilities::GALEWINGS && d.ty == Type::Flying && m.hp == m.maxhp {
        pr += 1;
    } else if ab == abilities::TRIAGE && d.flags & flag::HEAL != 0 {
        pr += 3;
    }
    (pr * 10 + frac as i16, prankster)
}

fn slot_of(picks: &Picks, side: usize, r: usize) -> Option<usize> {
    picks[side].iter().position(|&x| x as usize == r)
}

/// The form a Pokémon returns to on switching: its Mega form, or a lasting form the log showed.
fn lasting_form(mr: &crate::follow::MonRecord) -> Option<SpeciesId> {
    if mr.mega {
        Some(mr.t.base_form.unwrap_or(mr.form))
    } else {
        mr.t.base_form
    }
}

/// A Pokémon's own ability: its Mega form's or a lasting form's (Disguise's and Ice Face's keep theirs), else
/// its sheet's.
fn own_ability(rec: &DBattle, teams: [&[MonSpec]; 2], side: usize, r: usize) -> AbilityId {
    let mr = &rec.sides[side].mons[r];
    match lasting_form(mr) {
        Some(f) if mr.mega || !matches!(f.id(), "mimikyubusted" | "eiscue" | "eiscuenoice") => f.data().abilities[0],
        _ => teams[side][r].ability,
    }
}

fn ability_of(teams: [&[MonSpec]; 2], a: AbNow) -> AbilityId {
    match a {
        AbNow::Is(x) => x,
        AbNow::Sheet((s, r)) => teams[s as usize][r as usize].ability,
    }
}

/// A Mega Stone that the Pokémon in a slot can use: it cannot be taken from it or given to it.
fn stone_of(st: &State, i: ItemId, x: usize, s: usize) -> bool {
    let d = i.data();
    if d.mega_stone.is_empty() {
        return false;
    }
    let bs = st.sides[x].mons[s].base_species;
    if i == items::MEOWSTICITE || i == items::FLOETTITE {
        return d.mega_stone.iter().any(|&(from, to)| from == bs || to == bs);
    }
    let base = bs.data().base_species;
    d.mega_stone.iter().any(|&(from, _)| from.data().base_species == base)
}

/// Symbiosis on an ally that used an item with no HP left: the holder's item, when it can be taken, goes back
/// with no order (unless a later order replaced it).
fn symbiosis_orders(rec: &DBattle, teams: [&[MonSpec]; 2], picks: &Picks, st: &mut State) {
    for b in &rec.t.symbiosis_back {
        let (h, stamp) = (b.holder, b.stamp);
        let Some(s) = slot_of(picks, h.0 as usize, h.1 as usize) else { continue };
        let i = st.sides[h.0 as usize].mons[s].item;
        let later = rec.sides[h.0 as usize].mons[h.1 as usize].t.item_order != stamp;
        if ability_of(teams, b.ab) == abilities::SYMBIOSIS && i != ItemId::NONE && !stone_of(st, i, h.0 as usize, s) && !later {
            st.sides[h.0 as usize].mons[s].item_order = 0;
        }
    }
}

/// A Trick that failed when it took the items: each taken item is put back with no order. The user's item is
/// taken unless a stone holds it; the target is the one the failure allows (a stone held, a stone it would
/// get, or no item on either side).
fn trick_orders(rec: &DBattle, picks: &Picks, st: &mut State, fills: &mut Vec<Fill>) {
    #[derive(PartialEq)]
    enum Take {
        No,
        Blocked,
        Item(ItemId),
    }
    let slot = |x: (u8, u8)| slot_of(picks, x.0 as usize, x.1 as usize);
    let stone = stone_of;
    let take = |st: &State, x: usize, s: usize| {
        let i = st.sides[x].mons[s].item;
        if i == ItemId::NONE {
            Take::No
        } else if stone(st, i, x, s) {
            Take::Blocked
        } else {
            Take::Item(i)
        }
    };
    let current = |x: (u8, u8), stamp: u32| rec.sides[x.0 as usize].mons[x.1 as usize].t.item_order == stamp;
    for tr in &rec.t.tricks {
        let (u, ustamp) = tr.user;
        let Some(us) = slot(u) else { continue };
        let mine = take(st, u.0 as usize, us);
        let fails = |st: &State, t: (u8, u8), ts: usize| {
            let yours = take(st, t.0 as usize, ts);
            yours == Take::Blocked
                || mine == Take::Blocked
                || (yours == Take::No && mine == Take::No)
                || matches!(mine, Take::Item(i) if stone(st, i, t.0 as usize, ts))
                || matches!(yours, Take::Item(j) if stone(st, j, u.0 as usize, us))
        };
        let can: Vec<((u8, u8), u32, usize, bool)> = tr
            .cands
            .iter()
            .filter_map(|&(t, stamp)| slot(t).map(|ts| (t, stamp, ts)))
            .filter(|&(t, _, ts)| fails(st, t, ts))
            .map(|(t, stamp, ts)| (t, stamp, ts, matches!(take(st, t.0 as usize, ts), Take::Item(_))))
            .collect();
        if can.is_empty() {
            continue;
        }
        if matches!(mine, Take::Item(_)) && current(u, ustamp) {
            st.sides[u.0 as usize].mons[us].item_order = 0;
        }
        match can.as_slice() {
            [(t, stamp, ts, true)] => {
                if current(*t, *stamp) {
                    st.sides[t.0 as usize].mons[*ts].item_order = 0;
                }
            }
            _ if can.iter().any(|c| c.3) => {
                for c in can.iter().filter(|c| c.3) {
                    fills.push(Fill { cap: tr.at.min(u16::MAX as u32) as u16, ..Fill::new(TRICK_UNSEEN, c.0 .0, c.2 as u8) });
                }
                // taken as aimed at the one foe whose item could be taken, when there is one
                let foes: Vec<_> = can.iter().filter(|c| c.3 && c.0 .0 != u.0).collect();
                if let [(t, stamp, ts, _)] = foes.as_slice() {
                    if current(*t, *stamp) {
                        st.sides[t.0 as usize].mons[*ts].item_order = 0;
                    }
                }
            }
            _ => {}
        }
    }
}

/// A use that failed on the Choice lock: a move other than the first, with no target shown, while a Choice
/// item was held.
fn lock_failed(c: &crate::follow::track::Charge, teams: [&[MonSpec]; 2], side: usize, r: usize) -> bool {
    let Some(is) = c.lock_fail else { return false };
    let item = match is {
        ItemState::Held(i) => i,
        ItemState::Gone(_) => ItemId::NONE,
        ItemState::Unknown => teams[side][r].item,
    };
    matches!(item, items::CHOICEBAND | items::CHOICESPECS | items::CHOICESCARF)
}

/// The Pressure point a use with a hidden target pays: (foes it could have met, of them with Pressure, the ally
/// could have been the target). The point is taken when every foe standing has Pressure.
fn unseen_pressure(c: &crate::follow::track::Charge, teams: [&[MonSpec]; 2]) -> (usize, usize, bool) {
    let ally = c.unseen.contains(&AbNow::Is(AbilityId::NONE));
    let foes = c.unseen.iter().filter(|&&a| a != AbNow::Is(AbilityId::NONE));
    let (n, p) = foes.fold((0, 0), |(n, p), &a| (n + 1, p + (ability_of(teams, a) == abilities::PRESSURE) as usize));
    (n, p, ally)
}

/// Pressure points taken on a hidden target that a later use of the same slot rules out: with them the slot
/// would have had no PP left for that use, so the target was the ally. Each is given back, latest first, as
/// many as the use needs; (charge index, settled), settled when every such point before that use had to be
/// given back. Charge indexes run over `t.charges` then `t.charges_later`; own move slots only.
fn pressure_given_back(t: &crate::follow::track::MonTrack, start: &[MoveSlot; 4], teams: [&[MonSpec]; 2], side: usize, r: usize) -> Vec<(usize, bool)> {
    // (charge index, move slot, charge) of the own slots' charges
    let all: Vec<(usize, usize, &crate::follow::track::Charge)> = t
        .charges
        .iter()
        .chain(t.charges_later.iter())
        .enumerate()
        .filter(|(_, c)| !c.transformed && !lock_failed(c, teams, side, r))
        .filter_map(|(j, c)| start.iter().position(|ms| ms.id == c.mv && ms.id != MoveId::NONE).map(|i| (j, i, c)))
        .collect();
    // the charges whose point the fill takes though the ally could have been the target
    let doubt: Vec<usize> = all
        .iter()
        .filter(|(_, _, c)| c.restore.is_none() && matches!(unseen_pressure(c, teams), (n, p, true) if p > 0 && p == n))
        .map(|x| x.0)
        .collect();
    if doubt.is_empty() {
        return Vec::new();
    }
    // the first use (after `from`, not in `skip`) whose slot has no PP left for it, with the points in `back`
    // given back; PP never goes below 0
    let first_short = |back: &[usize], skip: &[usize]| -> Option<(usize, usize)> {
        let mut pp: [i32; 4] = [0; 4];
        for i in 0..4 {
            pp[i] = start[i].pp as i32;
        }
        for &(j, i, c) in &all {
            if let Some(ab) = c.restore {
                let add = if ability_of(teams, ab) == abilities::RIPEN { 20 } else { 10 };
                pp[i] = (pp[i] + add).min(start[i].max_pp as i32);
                continue;
            }
            if c.base >= 1 && c.marks_used && pp[i] < 1 && !skip.contains(&j) {
                return Some((j, i));
            }
            let (n, p, _) = unseen_pressure(c, teams);
            let unseen = (p > 0 && p == n && !back.contains(&j)) as i32;
            let cost = c.base as i32 + c.against.iter().filter(|&&a| ability_of(teams, a) == abilities::PRESSURE).count() as i32 + unseen;
            pp[i] = (pp[i] - cost).max(0);
        }
        None
    };
    let mut back: Vec<usize> = Vec::new();
    let mut settled: Vec<usize> = Vec::new();
    let mut skip: Vec<usize> = Vec::new();
    while let Some((j, i)) = first_short(&back, &skip) {
        let open: Vec<usize> = doubt.iter().copied().filter(|&k| k < j && all.iter().any(|x| x.0 == k && x.1 == i) && !back.contains(&k)).collect();
        let before = back.len();
        let mut fixed = false;
        for &k in open.iter().rev() {
            back.push(k);
            if first_short(&back, &skip).map_or(true, |x| x.0 != j) {
                fixed = true;
                break;
            }
        }
        if !fixed {
            // no fill of these points explains the use: left as it was
            back.truncate(before);
            skip.push(j);
            continue;
        }
        // every point the fill took before the use had to be given back: each settled
        let mine: Vec<usize> = doubt.iter().copied().filter(|&k| k < j && all.iter().any(|x| x.0 == k && x.1 == i)).collect();
        if mine.iter().all(|k| back.contains(k)) {
            settled.extend(mine.into_iter().filter(|k| !settled.contains(k)).collect::<Vec<_>>());
        }
    }
    back.iter().map(|&k| (k, settled.contains(&k))).collect()
}

/// One charge on the move slots: PP taken (with Pressure), given back (Leppa Berry), or none (a Choice
/// lock failure); `used` marks the slot.
#[allow(clippy::too_many_arguments)]
fn pay(moves: &mut [MoveSlot; 4], c: &crate::follow::track::Charge, used: bool, teams: [&[MonSpec]; 2], side: usize, r: usize, slot: u8, fills: &mut Vec<Fill>) {
    pay_back(moves, c, used, None, teams, side, r, slot, fills)
}

/// `pay`, with `back`: the Pressure point of a hidden target is not taken, a later use having ruled it out
/// (true: settled exactly).
#[allow(clippy::too_many_arguments)]
fn pay_back(moves: &mut [MoveSlot; 4], c: &crate::follow::track::Charge, used: bool, back: Option<bool>, teams: [&[MonSpec]; 2], side: usize, r: usize, slot: u8, fills: &mut Vec<Fill>) {
    if lock_failed(c, teams, side, r) {
        return;
    }
    let Some(i) = moves.iter().position(|ms| ms.id == c.mv) else { return };
    let ms = &mut moves[i];
    if let Some(ab) = c.restore {
        let add = if ability_of(teams, ab) == abilities::RIPEN { 20 } else { 10 };
        ms.pp = (ms.pp as u16 + add).min(ms.max_pp as u16) as u8;
        return;
    }
    let mut extra = c.against.iter().filter(|&&a| ability_of(teams, a) == abilities::PRESSURE).count() as u8;
    // a target not shown: Pressure taken when every foe standing has it (the ally, if it could be the
    // target, pays none)
    let (n, p, ally) = unseen_pressure(c, teams);
    if p > 0 && p == n && back.is_none() {
        extra += 1;
    }
    // the doubt stays with the slot for the rest of the game: a point not taken (some foe without Pressure,
    // or given back with others that could have been), or one taken that the ally as target would not have
    // cost
    if p > 0 && (p < n || ally) && back != Some(true) {
        let bound = if p < n || back.is_some() { (1, 0) } else { (0, 1) };
        fills.push(Fill { mv: Some(i as u8), bound, ..Fill::new(PRESSURE_UNSEEN, side as u8, slot) });
    }
    ms.pp = ms.pp.saturating_sub(c.base.saturating_add(extra));
    if c.marks_used && used {
        ms.used = true;
    }
}

/// The stats other than HP of `m` in form `form`.
fn form_stats(m: &Mon, form: SpeciesId) -> [u16; 5] {
    let d = form.data();
    let stats = [Stat::Atk, Stat::Def, Stat::Spa, Stat::Spd, Stat::Spe];
    stats.map(|st| stat_from_points(d.base_stats[st as usize], m.evs[st as usize], st, m.nature))
}

/// Transform's copy: the target's form, types, stats in that form, moves with at most 5 PP (less the uses
/// made since), the own move slots kept as they were.
fn transform(m: &mut Mon, x: Xform, ov: &Overrides, t: &crate::follow::track::MonTrack, teams: [&[MonSpec]; 2], (side, r, slot): (usize, usize, u8), fills: &mut Vec<Fill>) {
    let tm = build_mon_under(&teams[x.into.0 as usize][x.into.1 as usize], ov);
    let d = x.form.data();
    let stats = [Stat::Atk, Stat::Def, Stat::Spa, Stat::Spd, Stat::Spe];
    for (i, st) in stats.iter().enumerate() {
        m.stats[i] = stat_from_points(d.base_stats[*st as usize], tm.evs[*st as usize], *st, tm.nature);
    }
    m.transformed = true;
    m.types = x.types.types;
    m.ntypes = x.types.n;
    m.added_type = x.types.added;
    let mut slots = [MoveSlot::default(); 4];
    for i in 0..tm.nmoves as usize {
        let id = tm.moves[i].id;
        let pp = id.data().pp.min(5);
        slots[i] = MoveSlot { id, pp, max_pp: pp, ..Default::default() };
    }
    m.nmoves = tm.nmoves;
    m.moves = slots;
    let k = t.xform_charges.unwrap_or(t.charges.len());
    for c in t.charges[k..].iter().filter(|c| c.transformed) {
        pay(&mut m.moves, c, true, teams, side, r, slot, fills);
    }
}

/// The ability state the lines and the sheet settle: the bits shown, Berserk's wait after a hit,
/// Trace still looking, Gorilla Tactics' move.
fn ability_state(m: &mut Mon, mr: &crate::follow::MonRecord, on: bool, teams: [&[MonSpec]; 2]) {
    use cg_engine::sim::abilities::abf;
    let t = &mr.t;
    let mut f = t.ab_flags;
    if t.pend.map_or(false, |a| matches!(ability_of(teams, a), abilities::BERSERK | abilities::ANGERSHELL)) {
        f |= abf::PENDING;
    }
    // Trace starts looking on entering, and again when a line or a Mega Evolution made it the ability
    if t.entries > 0 && ((!t.ab_changed && m.base_ability == abilities::TRACE) || (t.ab_changed && t.ab_now.or(t.ab_gone).map_or(false, |a| ability_of(teams, a) == abilities::TRACE))) {
        f |= abf::SEEK;
    }
    m.ab_flags = f;
    m.ab_battle = t.ab_battle;
    m.ab_data = t.ab_data;
    if let (abilities::CUDCHEW, Some((berry, n, _))) = (m.ability, t.cud) {
        m.ab_data = berry.0 as i16;
        m.ab_count = n;
    }
    if on && m.ability == abilities::GORILLATACTICS {
        m.ab_data = t.first_used.filter(|&mv| mv != moves::STRUGGLE).map_or(0, |mv| mv.0 as i16);
    }
}

/// The type a move took when it was used, as the engine's type changes set it: Struggle has none; the move's
/// own rules (Weather Ball, Terrain Pulse, Aura Wheel, Raging Bull); the user's ability; Electrify.
fn used_type(mv: MoveId, c: &crate::follow::track::UsedCtx, teams: [&[MonSpec]; 2], (side, r): (usize, usize)) -> Type {
    if mv == moves::STRUGGLE {
        return Type::Typeless;
    }
    let ab = ability_of(teams, c.ability);
    let item = match c.item {
        ItemState::Held(i) => i,
        ItemState::Gone(_) => ItemId::NONE,
        ItemState::Unknown => teams[side][r].item,
    };
    let mut ty = mv.data().ty;
    match mv {
        x if x == moves::AURAWHEEL => ty = if c.form.id() == "morpekohangry" { Type::Dark } else { Type::Electric },
        x if x == moves::WEATHERBALL => {
            let mut w = if c.no_weather { None } else { c.weather };
            if ab == abilities::MEGASOL {
                w = Some(conds::SUNNYDAY);
            }
            ty = match w {
                Some(x) if x == conds::SUNNYDAY || x == conds::DESOLATELAND => Type::Fire,
                Some(x) if x == conds::RAINDANCE || x == conds::PRIMORDIALSEA => Type::Water,
                Some(x) if x == conds::SANDSTORM => Type::Rock,
                Some(x) if x == conds::HAIL || x == conds::SNOWSCAPE => Type::Ice,
                _ => ty,
            };
        }
        x if x == moves::TERRAINPULSE => {
            let flying = c.types.types[..c.types.n as usize].contains(&Type::Flying);
            let grounded = c.gravity || item == items::IRONBALL || !(flying || ab == abilities::LEVITATE || item == items::AIRBALLOON);
            if grounded {
                ty = match c.terrain {
                    Some(x) if x == conds::ELECTRICTERRAIN => Type::Electric,
                    Some(x) if x == conds::GRASSYTERRAIN => Type::Grass,
                    Some(x) if x == conds::MISTYTERRAIN => Type::Fairy,
                    Some(x) if x == conds::PSYCHICTERRAIN => Type::Psychic,
                    _ => ty,
                };
            }
        }
        x if x == moves::RAGINGBULL => {
            ty = match c.form.data().name {
                "Tauros-Paldea-Combat" => Type::Fighting,
                "Tauros-Paldea-Blaze" => Type::Fire,
                "Tauros-Paldea-Aqua" => Type::Water,
                _ => ty,
            };
        }
        _ => {}
    }
    const NO_MODIFY: [&str; 7] = ["judgment", "multiattack", "naturalgift", "revelationdance", "technoblast", "terrainpulse", "weatherball"];
    let to = match ab {
        a if a == abilities::AERILATE => Some(Type::Flying),
        a if a == abilities::PIXILATE => Some(Type::Fairy),
        a if a == abilities::REFRIGERATE => Some(Type::Ice),
        a if a == abilities::GALVANIZE => Some(Type::Electric),
        a if a == abilities::DRAGONIZE => Some(Type::Dragon),
        _ => None,
    };
    if ab == abilities::NORMALIZE && !["hiddenpower", "judgment", "multiattack", "naturalgift", "revelationdance", "struggle", "technoblast", "terrainpulse", "weatherball"].contains(&mv.id()) {
        ty = Type::Normal;
    } else if ab == abilities::LIQUIDVOICE && mv.data().has_flag(flag::SOUND) {
        ty = Type::Water;
    } else if let (Some(to), true) = (to, ty == Type::Normal && !NO_MODIFY.contains(&mv.id())) {
        ty = to;
    }
    if c.electrified {
        ty = Type::Electric;
    }
    ty
}

/// One brought Pokémon.
#[allow(clippy::too_many_arguments)]
fn build_mon(rec: &DBattle, teams: [&[MonSpec]; 2], picks: &Picks, side: usize, r: usize, ov: &Overrides, fills: &mut Vec<Fill>, ranges: &mut Vec<Range>) -> Mon {
    let mr = &rec.sides[side].mons[r];
    let t = &mr.t;
    let mut m = build_mon_under(&teams[side][r], ov);
    if let Some((hp, max)) = mr.hp {
        m.hp = if max == m.maxhp { hp } else { crate::hp::fill(hp, mr.hp_color, m.maxhp) };
    }
    m.fainted = mr.fainted;
    m.faint_queued = mr.fainted;
    if m.fainted {
        m.hp = 0;
    }
    // a fainted Pokémon keeps its status at its position until its side's replacement check
    m.status = if mr.fainted { t.faint_status } else { mr.status };
    m.tox_stage = t.tox;
    let slot = slot_of(picks, side, r).unwrap_or(0) as u8;
    // sleep and freeze turns stay on a Pokémon that fainted in them
    let timed = if mr.status != Status::None { mr.status } else { t.faint_time };
    match timed {
        Status::Slp => {
            let step = |a: &AbNow| if ability_of(teams, *a) == abilities::EARLYBIRD { 2i8 } else { 1 };
            let done: i8 = t.sleep_tries.iter().map(step).sum();
            let wake = t.wakes.iter().find(|w| w.0 == t.sleep_ep).map(|w| {
                let all: i8 = w.1.iter().map(step).sum();
                (all - w.1.last().map_or(0, step), all)
            });
            let start = match wake {
                // the turns the sleep began with: past the attempts before the waking one, reached by it
                _ if t.sleep_rest => 3,
                Some((before, all)) => [2, 3].into_iter().find(|&n| n > before && n <= all).unwrap_or(all.clamp(2, 3)),
                None => {
                    fills.push(Fill::new(SLEEP_LEAST, side as u8, slot));
                    (2i8).max(done + 1)
                }
            };
            m.status_time = start - done;
        }
        Status::Frz => m.status_time = 3 - t.frz_tries as i8,
        _ if t.rest_cured => m.status_time = 3,
        _ => {}
    }
    match mr.item {
        ItemState::Held(i) => m.item = i,
        ItemState::Gone(_) => m.item = ItemId::NONE,
        ItemState::Unknown => {}
    }
    m.last_item = t.last_item.unwrap_or(ItemId::NONE);
    m.ate_berry = t.ate_berry;
    m.used_item_this_turn = t.used_item;
    m.stats_raised_this_turn = t.raised;
    m.stats_lowered_this_turn = t.lowered;
    // PP: each charge, with a point more for each foe with Pressure it was aimed at; the own slots as they
    // were at the last Transform are kept apart (with the used marks of that stint)
    let back = pressure_given_back(t, &m.moves, teams, side, r);
    let back_of = |j: usize| back.iter().find(|x| x.0 == j).map(|x| x.1);
    if let Some(k) = t.xform_charges {
        let mut base = m.moves;
        let mut none = Vec::new();
        for (j, c) in t.charges[..k].iter().enumerate().filter(|(_, c)| !c.transformed) {
            pay_back(&mut base, c, c.entry == t.xform_entry, back_of(j), teams, side, r, slot, &mut none);
        }
        m.base_moves = base;
    }
    for (j, c) in t.charges.iter().enumerate().filter(|(_, c)| !c.transformed) {
        pay_back(&mut m.moves, c, c.entry == t.entries, back_of(j), teams, side, r, slot, fills);
    }
    m.newly_switched = !t.settled;
    m.active_turns = t.turns;
    m.active_move_actions = t.actions;
    m.being_called_back = t.called_back;
    m.last_move = t.last_move.unwrap_or(MoveId::NONE);
    m.last_move_used = t.last_used.unwrap_or(MoveId::NONE);
    m.last_move_used_type = match (t.last_used, t.used_ctx) {
        (Some(mv), Some(c)) => used_type(mv, &c, teams, (side, r)),
        (Some(mv), None) => mv.data().ty,
        _ => Type::Typeless,
    };
    m.move_this_turn = t.this_turn.unwrap_or(MoveId::NONE);
    // a hidden location is never left at 0: the fixed rule's location, unless a later line settled it
    m.last_move_tloc = match (t.tloc, t.tloc_unknown) {
        (Some(x), _) => x,
        (None, Some(_)) => t.tloc_fill,
        (None, None) => 0,
    };
    let settled = t.tloc_settled.iter().find(|x| x.0 == t.tloc_ep).map(|x| x.1);
    let keeps = |a: AbNow| matches!(ability_of(teams, a), abilities::STALWART | abilities::PROPELLERTAIL);
    let kept_shown = t.tloc_watch.shown.filter(|_| t.tloc_watch.user.map_or(false, keeps));
    // past the next move line the hidden value is no longer under the exemption
    let hidden = |rule: &'static str| Fill::new(if t.tloc_kept { TLOC_KEPT } else { rule }, side as u8, slot);
    match t.tloc_unknown {
        Some(TlocUnknown::NotShown) if settled.is_some() => m.last_move_tloc = settled.unwrap_or(0),
        Some(TlocUnknown::NotShown) => fills.push(hidden(TLOC_NOT_SHOWN)),
        // drawn: a user whose sheet keeps its target hit the Pokémon at the location drawn, which its line showed
        // or the next locked line showed it
        Some(TlocUnknown::Drawn) => match kept_shown.or(settled.filter(|_| t.tloc_watch.user.map_or(false, keeps))) {
            Some(v) => m.last_move_tloc = v,
            None => fills.push(Fill { cap: t.tloc_watch.commanding as u16, ..hidden(TLOC_DRAWN) }),
        },
        // taken as the first foe: a Pokémon whose sheet gives Stalwart or Propeller Tail made the engine draw it
        None if t.tloc_watch.abs.iter().any(|&a| keeps(a)) => match kept_shown.or(settled.filter(|_| t.tloc_watch.user.map_or(false, keeps))).or(t.tloc_watch.alt) {
            Some(v) => m.last_move_tloc = v,
            None => fills.push(Fill { cap: t.tloc_watch.commanding as u16, ..Fill::new(TLOC_DRAWN, side as u8, slot) }),
        },
        None => {}
    }
    m.move_this_turn_result = t.this_result;
    m.move_last_turn_result = t.last_result;
    if t.last_sub_read && t.last_result == MoveResult::True {
        fills.push(Fill::new(STATUS_BLOCK_UNSEEN, side as u8, slot));
    }
    m.times_attacked = t.times_attacked;
    // damage amounts in engine HP, each by the maximum HP of the Pokémon it was taken from
    let mut range = |field: &'static str, index: u8, r: Option<(u16, u16)>| {
        if let Some((lo, hi)) = r {
            ranges.push(Range { field, side: side as u8, slot, index, lo, hi });
        }
    };
    let of_max = |d: &Dealt| teams_maxhp(teams, d.of.0 as usize, d.of.1 as usize, ov);
    let (v, r) = amount(&t.last_damage, of_max(&t.last_damage));
    m.last_damage = v;
    range("mon.last_damage", 0, r);
    // a hit on a Substitute: all of one not hit before, else not shown
    match t.sub_dealt {
        Some(SubDealt::Full((hs, hr))) => m.last_damage = teams_maxhp(teams, hs as usize, hr as usize, ov) / 4,
        // the engine makes a Substitute of a quarter of the holder's maximum HP, rounded down
        Some(SubDealt::Unknown((hs, hr))) => fills.push(Fill { cap: teams_maxhp(teams, hs as usize, hr as usize, ov) / 4, ..Fill::new(SUB_DEALT, side as u8, slot) }),
        None => {}
    }
    m.hurt_this_turn = t.hurt.map(|h| {
        let (v, r) = hp_after(&h, m.maxhp);
        range("mon.hurt_this_turn", 0, r);
        v
    });
    m.nattacked = t.attacked.len().min(MAX_ATTACKS) as u8;
    for (i, h) in t.attacked.iter().take(MAX_ATTACKS).enumerate() {
        let src = slot_of(picks, h.source.0 as usize, h.source.1 as usize).unwrap_or(0) as u8;
        let (v, r) = amount(&h.damage, m.maxhp);
        range("mon.attacked.damage", i as u8, r);
        m.attacked[i] = Attack { source: h.source.0 * 4 + src, damage: v, numeric: h.numeric, this_turn: h.this_turn, pos: h.pos };
    }
    m.ab_order = t.ab_order.min(u16::MAX as u32) as u16;
    m.item_order = if m.item == ItemId::NONE { 0 } else { t.item_order.min(u16::MAX as u32) as u16 };
    if mr.position.is_some() {
        m.boosts = mr.boosts;
    }
    // the revival clears the flag and keeps its move until the user leaves
    if t.revived {
        m.switch_flag_move = moves::REVIVALBLESSING;
    }
    m
}

/// At a replace, the turn-start flags of each Pokémon on the field: those of the State built at the last turn
/// start it stood on the field, or none set if it has stood at none.
fn start_flags(rec: &DBattle, teams: [&[MonSpec]; 2], picks: &Picks, dec: &Decision, ov: &Overrides, st: &mut State) -> Result<(), String> {
    let mut built: Vec<(u32, State)> = Vec::new();
    for side in 0..2 {
        for pos in 0..MAX_ACTIVE {
            let Some(slot) = st.sides[side].slot_at(pos) else { continue };
            let start = rec.starts.iter().find(|((s, r), _)| *s as usize == side && slot_of(picks, side, *r as usize) == Some(slot));
            let m = &mut st.sides[side].mons[slot];
            let Some((_, a)) = start else {
                for ms in m.moves.iter_mut() {
                    ms.disabled = false;
                    ms.disabled_hidden = false;
                }
                m.trapped = false;
                m.trap_hidden = false;
                continue;
            };
            if !built.iter().any(|x| x.0 == a.turn) {
                let d = Decision { kind: Kind::Turn, turn: a.turn, ..dec.clone() };
                let b = build(a, teams, picks, &d, ov).map_err(|e| format!("{} (at the turn start of turn {})", e, a.turn))?;
                built.push((a.turn, b.state));
            }
            let from = &built.iter().find(|x| x.0 == a.turn).unwrap().1.sides[side].mons[slot];
            let m = &mut st.sides[side].mons[slot];
            // a transformed Pokémon that fainted took its own moves back, with their own flags
            let own = m.base_moves;
            let flags = if from.transformed && m.fainted { &own } else { &from.moves };
            for (x, y) in m.moves.iter_mut().zip(flags.iter()) {
                x.disabled = y.disabled;
                x.disabled_hidden = y.disabled_hidden;
            }
            m.trapped = from.trapped;
            m.trap_hidden = from.trap_hidden;
        }
    }
    Ok(())
}

/// The turn-start flags of each Pokémon off the field: those of the State built at the last turn start it
/// stood on the field (the engine leaves them as they were when it left); untouched if it has stood at none.
fn off_field_flags(rec: &DBattle, teams: [&[MonSpec]; 2], picks: &Picks, dec: &Decision, ov: &Overrides, st: &mut State) -> Result<(), String> {
    let mut built: Vec<(u32, State)> = Vec::new();
    for ((side, r), a) in &rec.starts {
        let (side, r) = (*side as usize, *r as usize);
        let Some(slot) = slot_of(picks, side, r) else { continue };
        if st.sides[side].pos_of_slot(slot).is_some() || a.sides[side].at.iter().flatten().all(|x| *x as usize != r) {
            continue;
        }
        if !built.iter().any(|x| x.0 == a.turn) {
            let d = Decision { kind: Kind::Turn, turn: a.turn, ..dec.clone() };
            let b = build(a, teams, picks, &d, ov).map_err(|e| format!("{} (at the turn start of turn {})", e, a.turn))?;
            built.push((a.turn, b.state));
        }
        let from = &built.iter().find(|x| x.0 == a.turn).unwrap().1.sides[side].mons[slot];
        // a transformed Pokémon took its own moves back on leaving: their flags are not the copied ones
        if from.transformed {
            continue;
        }
        let m = &mut st.sides[side].mons[slot];
        for (x, y) in m.moves.iter_mut().zip(from.moves.iter()) {
            x.disabled = y.disabled;
            x.disabled_hidden = y.disabled_hidden;
        }
        m.trapped = from.trapped;
        m.trap_hidden = from.trap_hidden;
    }
    Ok(())
}

/// The conditions on each position, as the engine sets them: Wish keeps the heal (half the setter's HP) and
/// its turn count, Future Sight its move and the turn it hits.
fn slot_conds(rec: &DBattle, picks: &Picks, st: &mut State) {
    for x in &rec.t.slots {
        let Some(src) = slot_of(picks, x.src.0 as usize, x.src.1 as usize) else { continue };
        let maxhp = st.sides[x.src.0 as usize].mons[src].maxhp;
        let turn = x.since as u16;
        let mut c = SideCond { id: x.c, duration: x.c.data().duration as i8, source: x.src.0 * 4 + src as u8, ..Default::default() };
        if x.c == conds::WISH {
            c.data = (maxhp / 2).max(1) as i16;
            c.turn = turn.wrapping_sub(1) % 255;
        } else if x.c == conds::FUTUREMOVE {
            c.data = moves::FUTURESIGHT.0 as i16;
            c.turn = turn.wrapping_add(1);
        }
        let at = &mut st.sides[x.side as usize].pos[x.pos as usize];
        if (at.nslot_conds as usize) < MAX_SLOT_CONDS {
            at.slot_conds[at.nslot_conds as usize] = c;
            at.nslot_conds += 1;
        }
    }
}

/// The request of a replace decision: the sides asked switch. The flagged Pokémon are those leaving, with the
/// move that sends them, and at the turn's end also those fainted at a position.
fn replace_request(st: &mut State, dec: &Decision, rec: &DBattle, picks: &Picks) {
    st.request = Request::Switch;
    for side in 0..2 {
        let sd = &mut st.sides[side];
        sd.revealed = 0;
        sd.request = if dec.asked[side] { Request::Switch } else { Request::Wait };
        if !dec.asked[side] {
            continue;
        }
        if dec.kind == Kind::EndReplace {
            for pos in 0..MAX_ACTIVE {
                if let Some(slot) = sd.slot_at(pos) {
                    if sd.mons[slot].fainted {
                        sd.mons[slot].switch_flag = true;
                        // a pivot move's flag was set before its user fell (Rocky Helmet after U-turn)
                        if let Some(&(_, mv)) = rec.t.fainted_pivots.iter().find(|x| x.0 .0 as usize == side && slot_of(picks, side, x.0 .1 as usize) == Some(slot)) {
                            sd.mons[slot].switch_flag_move = mv;
                        }
                    }
                }
            }
        }
        // the leaving ones (in the residual: Emergency Exit), with the move that sends them
        for &((s, r), mv) in &rec.t.leaving {
            let Some(slot) = slot_of(picks, s as usize, r as usize).filter(|_| s as usize == side) else { continue };
            if sd.mons[slot].fainted || sd.pos_of_slot(slot).is_none() {
                continue;
            }
            let m = &mut sd.mons[slot];
            m.switch_flag = true;
            m.switch_flag_move = mv;
            // the pursuit check before a switch marks it (Revival Blessing skips the check)
            m.skip_pursuit = mv != moves::REVIVALBLESSING;
        }
    }
}

#[cfg(test)]
mod tests;
