//! The damage check (0.9.0.dev13, `worlds::Checks::damage`): whether a candidate build of an opposing
//! Pokemon could have dealt or taken the HP a hit showed (`battle::facts_damage`), by CG's damage estimate
//! (`players::estimate::estimate_mode`) over the whole roll range (`ROLL_MIN`..`ROLL_MAX`), in the hit's
//! context with the candidate's stats (nature and points on the form it had then), item and ability where the
//! battle had not shown them.
//!
//! - Taken by ours (their hit): the HP is exact; it fits when a roll gives it (a KO or an endured hit: when
//!   the highest roll reaches it).
//! - Taken by theirs (our hit): the percent before and after, each within one point either way (the game's
//!   rounding), at the candidate's max HP; it fits when a roll falls in that range (KO or endured: the highest
//!   roll reaches the least it took).
//! - No verdict (`None`): a critical hit; a move whose power, type or effectiveness follows a rule the
//!   estimate does not (`move_checked`); an ability or item of either Pokemon whose effect on the hit it
//!   does not follow (`PASS_ATTACKER` and `attacker_passes`, `PASS_TARGET`, `PASS_FIELD`, `PASS_ITEMS`: Parental Bond, Liquid
//!   Voice on a sound move, Disguise, the Ruin abilities, Protosynthesis, Eviolite, Champions' Aura Guard and Fire Mane,
//!   ...); a target whose last move was Glaive Rush, that used Roost this turn, is charging a two-turn move
//!   (Dig, Dive, Fly), or with raised evasion against a move that doubles on Minimize; our Pokemon in a form
//!   whose stats the Battle only approximates (a Mega whose nature and points were not read); a pinch ability (Blaze, Torrent, Overgrow, Swarm, Defeatist) within two
//!   points of its threshold; Knock Off into a held Mega Stone or an item that does not act (Klutz, Magic
//!   Room: Knock Off still reads it); a Mega Sol user's move under a weather or its Weather Ball. Facade
//!   while asleep is taken at its plain power.
//!
//! Soft by default: each fact a build fails multiplies its share of the draws by `SOFT`
//! (`worlds::Strata`); `Checks::damage_hard` excludes it instead (`Exclusion::Damage`). When no candidate that
//! passes the other checks fits every fact, the notes name `damage` dropped for that Pokemon (hard: nothing
//! excluded; soft: the factor still counts the facts each fails).

use battle::facts_damage::{df, dv, DSide, DamageFact};
use battle::{Battle, ItemState, Side, Who};
use cg_engine::sim::data::*;
use cg_engine::sim::MonSpec;
use players::estimate::{estimate_mode, Mode};
use players::view::{build_stats, own_form_stats, vf, Fighter, FieldView};

/// What a build that fails a damage fact keeps of its share of the draws (per fact failed).
pub const SOFT: f64 = 0.05;

/// Abilities of the attacker whose effect on its hit the estimate does not follow (or that make one hit not
/// the rule's), on every hit. Those that act only on some hits are in `attacker_passes` (fix18, 9 Dec 2026);
/// Sniper (crits only: no crit has a verdict), Battery and Power Spot (an ally's moves, never the holder's),
/// Plus and Minus (an ally with either: none in singles) are left out, as the engine gives a singles hit nothing
/// from them.
pub const PASS_ATTACKER: [&str; 16] = [
    "eelevate", "analytic", "stakeout", "supremeoverlord", "protosynthesis", "quarkdrive", "rivalry", "neuroforce", "orichalcumpulse", "hadronengine", "flowergift", "parentalbond", "protean", "libero", "stancechange", "slowstart",
];

/// Whether the move may be of type `ty` when used: its own type, or a type a handler of its own sets
/// (Weather Ball, Terrain Pulse, ...).
fn may_be(mv: MoveId, ty: Type) -> bool {
    let d = mv.data();
    d.ty == ty || d.handlers.contains(&"onModifyType")
}

/// The attacker's ability `ab` acts on this hit in a way the estimate does not follow (see `PASS_ATTACKER`;
/// the engine's handlers, `engine/src/sim/abilities.rs`): Liquid Voice only on a sound move that is not
/// already Water (it makes it Water); Steely Spirit on a Steel move; Fire Mane on a Fire move; Electromorphosis
/// and Wind Power through the Charge they give, on an Electric move; Piercing Drill on a contact move (through
/// Protect); Merciless into a poisoned target (its crit). Every other hit of theirs has a verdict.
fn attacker_passes(ab: &str, mv: MoveId, target: Status) -> bool {
    let d = mv.data();
    match ab {
        "liquidvoice" => d.flags & flag::SOUND != 0 && d.ty != Type::Water,
        "steelyspirit" => may_be(mv, Type::Steel),
        "firemane" => may_be(mv, Type::Fire),
        "electromorphosis" | "windpower" => may_be(mv, Type::Electric),
        "piercingdrill" => d.flags & flag::CONTACT != 0,
        "merciless" => matches!(target, Status::Psn | Status::Tox),
        _ => PASS_ATTACKER.contains(&ab),
    }
}

/// Abilities of the target whose effect on the hit the estimate does not follow.
pub const PASS_TARGET: [&str; 9] = ["auraguard", "protosynthesis", "quarkdrive", "marvelscale", "grasspelt", "disguise", "iceface", "flowergift", "stancechange"];

/// Abilities that act on every Pokemon on the field (either side's).
pub const PASS_FIELD: [&str; 9] = ["swordofruin", "beadsofruin", "tabletsofruin", "vesselofruin", "fairyaura", "darkaura", "aurabreak", "cloudnine", "airlock"];

/// Abilities of the attacker that make the target's ability not act on its moves.
pub const MOLD_BREAKERS: [&str; 3] = ["moldbreaker", "teravolt", "turboblaze"];

/// Items whose effect on a hit the estimate does not follow.
pub const PASS_ITEMS: [&str; 12] = ["eviolite", "lightball", "thickclub", "punchingglove", "metronome", "souldew", "adamantorb", "lustrousorb", "griseousorb", "adamantcrystal", "lustrousglobe", "griseouscore"];

/// Moves with a power, type or effectiveness rule of their own that the estimate follows.
const MOVES_OK: [&str; 20] = [
    "facade", "venoshock", "barbbarrage", "hex", "powertrip", "storedpower", "grassknot", "lowkick", "heatcrash", "heavyslam", "blizzard", "thunder", "hurricane", "tripleaxel", "freezedry",
    "weatherball", "solarbeam", "solarblade", "expandingforce", "knockoff",
];

/// Handlers that change a move's power, type, effectiveness or damage.
const POWER_HANDLERS: [&str; 7] = ["basePowerCallback", "onBasePower", "onModifyMove", "damageCallback", "onModifyType", "onEffectiveness", "onPrepareHit"];

/// The move's damage follows the estimate's rules: no handler of its own that changes power, type,
/// effectiveness or damage, or one the estimate follows (`MOVES_OK`).
pub fn move_checked(mv: MoveId) -> bool {
    let d = mv.data();
    !d.handlers.iter().any(|h| POWER_HANDLERS.contains(h)) || MOVES_OK.contains(&d.id)
}

fn vols(s: &DSide) -> u16 {
    let mut v = 0;
    for (bit, f) in [(dv::MAGNETRISE, vf::MAGNETRISE), (dv::SMACKDOWN, vf::SMACKDOWN), (dv::INGRAIN, vf::INGRAIN), (dv::CHARGE, vf::CHARGE), (dv::FLASHFIRE, vf::FLASHFIRE)] {
        if s.vols & bit != 0 {
            v |= f;
        }
    }
    v
}

fn field_of(f: &DamageFact) -> FieldView {
    let mut v = FieldView { weather: (f.weather != Cond::NONE).then_some(f.weather), terrain: (f.terrain != Cond::NONE).then_some(f.terrain), ..FieldView::default() };
    v.gravity = f.flags & df::GRAVITY != 0;
    v.wonder_room = f.flags & df::WONDER_ROOM != 0;
    // the target's side: ours when they hit
    let side = if f.by_them { 0 } else { 1 };
    for i in 0..3 {
        v.screens[side][i] = f.screens & (1 << i) != 0;
    }
    v
}

/// The item that acts and whether it holds none.
fn item_of(st: ItemState, candidate: ItemId, ability: Option<AbilityId>, magic_room: bool) -> (Option<ItemId>, bool) {
    let held = match st {
        ItemState::Held(i) => i,
        ItemState::Unknown => candidate,
        ItemState::Gone(_) => return (None, true),
    };
    if held.is_none() {
        return (None, true);
    }
    let klutz = ability == Some(abilities::KLUTZ) && !held.data().ignore_klutz;
    (if magic_room || klutz { None } else { Some(held) }, false)
}

/// Ours as the hit found it (stats from our set on the form it had).
fn own_fighter(b: &Battle, f: &DamageFact) -> Fighter {
    let s = &f.own;
    let (item, no_item) = item_of(s.item, ItemId::NONE, s.ability, f.flags & df::MAGIC_ROOM != 0);
    Fighter {
        side: Side::Own,
        who: Some(Who { side: Side::Own, slot: f.own_slot }),
        form: s.form,
        types: s.types,
        stats: own_form_stats(b, f.own_slot as usize % 6, s.form),
        boosts: s.boosts,
        ability: s.ability,
        item,
        no_item,
        status: s.status,
        hp: s.hp as f32,
        vols: vols(s),
        active: true,
    }
}

/// Theirs with candidate build `c`: what the battle had shown then, the rest the build's (a Mega form's own
/// ability over the build's).
fn opp_fighter(f: &DamageFact, slot: u8, c: &MonSpec) -> Fighter {
    let s = &f.opp;
    let fd = s.form.data();
    let mega_ab = (fd.is_mega && fd.abilities[0].0 != 0).then_some(fd.abilities[0]);
    let ability = s.ability.or(mega_ab).or(Some(c.ability));
    let (item, no_item) = item_of(s.item, c.item, ability, f.flags & df::MAGIC_ROOM != 0);
    Fighter {
        side: Side::Opp,
        who: Some(Who { side: Side::Opp, slot }),
        form: s.form,
        types: s.types,
        stats: build_stats(s.form, c.nature, c.evs),
        boosts: s.boosts,
        ability,
        item,
        no_item,
        status: s.status,
        hp: s.hp as f32,
        vols: vols(s),
        active: true,
    }
}

/// HP points within percent `p` shown (one point either way) of `max`: (least, most).
fn band(p: u16, max: i64) -> (i64, i64) {
    if p == 0 {
        return (0, 0);
    }
    let p = p as i64;
    (((p - 1) * max / 100).max(1), (((p + 1) * max + 99) / 100).min(max))
}

/// The HP the target took as far as the fact shows: (least, most; most None when only a lower bound).
fn taken(f: &DamageFact, def_max: u32) -> (i64, Option<i64>) {
    let capped = f.flags & df::CAPPED != 0;
    if f.by_them {
        let d = f.before as i64 - f.after as i64;
        return (d, (!capped).then_some(d));
    }
    let m = def_max as i64;
    let (b0, b1) = band(f.before, m);
    let (a0, a1) = band(f.after, m);
    ((b0 - a1).max(0), (!capped).then_some(b1 - a0))
}

/// Whether candidate build `c` of opposing preview index `slot` could have dealt or taken the hit of fact
/// `f` (Battle `b` for our set); None when the check gives no verdict (see the header).
pub fn fits(b: &Battle, f: &DamageFact, slot: u8, c: &MonSpec) -> Option<bool> {
    range(b, f, slot, c).map(|(min, max, lo, hi)| max as i64 >= lo && hi.map_or(true, |hi| min as i64 <= hi))
}

/// The check's numbers: the estimate's lowest and highest roll, and the HP the target took (least, most; no
/// most for a lower bound); None without a verdict.
pub fn range(b: &Battle, f: &DamageFact, slot: u8, c: &MonSpec) -> Option<(u32, u32, i64, Option<i64>)> {
    if f.flags & df::CRIT != 0 || !move_checked(f.mv) {
        return None;
    }
    // the target's Glaive Rush (double damage) or Roost this turn (its Flying type gone): not in the estimate
    let target = if f.by_them { &f.own } else { &f.opp };
    if target.vols & (dv::GLAIVE | dv::ROOST | dv::AWAY) != 0 {
        return None;
    }
    // a move that doubles against a Minimized target, with the target's evasion raised: it may be Minimized
    if f.mv.data().flags & flag::MINIMIZE != 0 && target.boosts[B_EVA] > 0 {
        return None;
    }
    // our stats in a Mega form when our nature and points were not read: only approximate
    let set = &b.sets[f.own_slot as usize % 6];
    if set.stats[0] == 0 || (f.own.form != set.species && (set.nature.is_none() || set.points.is_none())) {
        return None;
    }
    let ours = own_fighter(b, f);
    let theirs = opp_fighter(f, slot, c);
    let (atk, mut def) = if f.by_them { (theirs, ours) } else { (ours, theirs) };
    // Mold Breaker and its kind, and moves that ignore abilities: the target's ability does not act
    if MOLD_BREAKERS.contains(&atk.ab()) || f.mv.data().ignore_ability {
        def.ability = None;
    }
    for x in [&atk, &def] {
        if PASS_FIELD.contains(&x.ab()) || PASS_ITEMS.contains(&x.it()) {
            return None;
        }
    }
    if attacker_passes(atk.ab(), f.mv, def.status) || PASS_TARGET.contains(&def.ab()) {
        return None;
    }
    // a pinch ability near its threshold: the percent the Battle holds cannot place it
    let near = |t: f32| (atk.hp - t).abs() <= 2.0;
    match atk.ab() {
        "blaze" | "torrent" | "overgrow" | "swarm" if near(100.0 / 3.0) => return None,
        "defeatist" if near(50.0) => return None,
        _ => {}
    }
    // Knock Off reads the item held, whether it acts or not (Klutz, Magic Room), and none it cannot remove
    if f.mv == moves::KNOCKOFF {
        let held = if f.by_them { f.own.item } else { f.opp.item };
        let held = match held {
            ItemState::Held(i) => Some(i),
            ItemState::Unknown => Some(c.item).filter(|i| !i.is_none()),
            ItemState::Gone(_) => None,
        };
        if held != def.item || held.map_or(false, |i| !i.data().mega_stone.is_empty()) {
            return None;
        }
    }
    // Mega Sol: its moves as in the sun, whatever the weather (Weather Ball, the snow's Defence for an Ice
    // target): not in the estimate's field
    if atk.ab() == "megasol" && (f.mv == moves::WEATHERBALL || f.weather != Cond::NONE) {
        return None;
    }
    // Facade's power is not doubled by sleep (the estimate's rule doubles it for any status)
    let mut atk = atk;
    if f.mv == moves::FACADE && atk.status == Status::Slp {
        atk.status = Status::None;
    }
    let field = field_of(f);
    let h = estimate_mode(&field, &atk, f.mv, &def, None, Mode::default());
    let (lo, hi) = taken(f, def.max_hp());
    Some((h.min, h.max, lo, hi))
}

/// How many of the damage facts `facts` of preview index `slot` build `c` fails.
pub fn failures(b: &Battle, facts: &[DamageFact], slot: u8, c: &MonSpec) -> u32 {
    facts.iter().filter(|f| fits(b, f, slot, c) == Some(false)).count() as u32
}

/// The share of the 16 damage rolls (85% to 100%) with which candidate build `c` of opposing preview index
/// `slot` gives the hit of fact `f` (`range`; the rolls laid evenly between the estimate's lowest and highest,
/// rounded down); None without a verdict. A hit the range fits by its ends only counts one roll.
pub fn roll_share(b: &Battle, f: &DamageFact, slot: u8, c: &MonSpec) -> Option<f64> {
    let (min, max, lo, hi) = range(b, f, slot, c)?;
    let fits = max as i64 >= lo && hi.map_or(true, |hi| min as i64 <= hi);
    if !fits {
        return Some(0.0);
    }
    let n = (0..16)
        .filter(|&r| {
            let d = min as i64 + ((max as i64 - min as i64) * r) / 15;
            d >= lo && hi.map_or(true, |hi| d <= hi)
        })
        .count();
    Some(n.max(1) as f64 / 16.0)
}

/// `Checks::likelihood`: the factor on candidate `c`'s count in the draws from the damage facts `facts`, the
/// product over the facts with a verdict of its roll share (`roll_share`), each at least `SOFT` (a fact it
/// fails counts `SOFT`, as without the option).
pub fn likelihood(b: &Battle, facts: &[DamageFact], slot: u8, c: &MonSpec) -> f64 {
    facts.iter().filter_map(|f| roll_share(b, f, slot, c)).map(|x| x.max(SOFT)).product()
}

/// `Checks::choices` (world-accuracy branch, 14 Dec 2026; off by default): how well build `c` of opposing
/// preview index `slot` explains the moves it chose, a stand-in for an opponent policy. For each damage fact
/// where it hit ours (`by_them`, the newest `DAMAGE_SLOTS` per Pokemon) with a verdict (`range`), the
/// estimate's mean damage of each move of the build against ours as the hit found it, as a share of the HP ours
/// had (at most 1), a status move counted as good as the move chosen; the chance of the move chosen under a
/// softmax with `beta` over the build's moves. The product over those facts (1 with none).
pub fn choice_likelihood(b: &Battle, facts: &[DamageFact], slot: u8, c: &MonSpec, beta: f64) -> f64 {
    let mut out = 1.0;
    for f in facts.iter().filter(|f| f.by_them) {
        if range(b, f, slot, c).is_none() || f.before == 0 {
            continue;
        }
        let ours = own_fighter(b, f);
        let theirs = opp_fighter(f, slot, c);
        let field = field_of(f);
        let hp = f.before as f64;
        let value = |mv: MoveId| -> Option<f64> {
            if mv.data().category == Category::Status {
                return None;
            }
            let mut def = ours;
            if MOLD_BREAKERS.contains(&theirs.ab()) || mv.data().ignore_ability {
                def.ability = None;
            }
            let h = estimate_mode(&field, &theirs, mv, &def, None, Mode::default());
            let mean = (h.min as f64 + h.max as f64) / 2.0 * (h.hits.max(1.0) as f64) * h.accuracy.clamp(0.0, 1.0) as f64;
            Some((mean / hp).min(1.0))
        };
        let Some(chosen) = value(f.mv) else { continue };
        let moves = &c.moves[..(c.nmoves as usize).min(4)];
        let mut z = 0.0;
        for &m in moves {
            let v = if m == f.mv { chosen } else { value(m).unwrap_or(chosen) };
            z += (beta * (v - chosen)).exp();
        }
        if !moves.contains(&f.mv) {
            z += 1.0;
        }
        out *= 1.0 / z.max(1.0);
    }
    out
}
