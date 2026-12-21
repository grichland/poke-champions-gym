//! The seven style playbooks, checked in order after the common core; the first rule that applies
//! gives the action. Every rule chooses only among options C3 and C4 allow. Numbers in the comments
//! are the rules of the style's playbook.

#[allow(unused_imports)]
use super::look::{before, ko_chance, likely_moves, stage_ratio, Pred, LIKELY, LOSING, POSSIBLE};
use super::{turns_left, Ctx, Kind};
use battle::track::is_protect;
#[allow(unused_imports)]
use battle::{Act, Battle, ItemState, Side, Who};
use cg_engine::sim::data::*;
#[allow(unused_imports)]
use players::estimate::{priority, Estimator};
use players::lists::{self, class};
use players::pilots::foe_last;
#[allow(unused_imports)]
use players::threat::left;
#[allow(unused_imports)]
use players::view::{has_vol, speed, Fighter};


/// The rule names of a style's playbook.
pub fn rules(k: Kind) -> &'static [&'static str] {
    match k {
        Kind::Stall => super::stall::RULES,
        Kind::Pivot => super::pivot::RULES,
        Kind::Sweeper => super::sweeper::RULES,
        Kind::Substitute => super::substitute::RULES,
        Kind::Status => super::status::RULES,
        Kind::Screens => super::screens::RULES,
        Kind::TrickRoom => super::trickroom::RULES,
    }
}

/// Calls one style file's hook: `hook!(kind, name(args))`.
macro_rules! hook {
    ($k:expr, $f:ident($($a:expr),*)) => {
        match $k {
            Kind::Stall => super::stall::$f($($a),*),
            Kind::Pivot => super::pivot::$f($($a),*),
            Kind::Sweeper => super::sweeper::$f($($a),*),
            Kind::Substitute => super::substitute::$f($($a),*),
            Kind::Status => super::status::$f($($a),*),
            Kind::Screens => super::screens::$f($($a),*),
            Kind::TrickRoom => super::trickroom::$f($($a),*),
        }
    };
}
pub(super) use hook;

/// Moves that switch the user out after acting.
pub const PIVOTS: [&str; 5] = ["uturn", "voltswitch", "flipturn", "partingshot", "chillyreception"];
/// Moves that force the target out.
pub const PHAZES: [&str; 4] = ["roar", "whirlwind", "dragontail", "circlethrow"];
/// Moves that clear stat changes.
pub const HAZES: [&str; 2] = ["haze", "clearsmog"];
/// The playbooks' setup moves; any other self-boosting status move that raises Attack, Special
/// Attack or Speed counts too.
pub const SETUP: [&str; 11] = ["dragondance", "swordsdance", "quiverdance", "nastyplot", "calmmind", "shellsmash", "bulkup", "coil", "shiftgear", "bellydrum", "noretreat"];
/// Moves that put the target to sleep (Yawn a turn later).
pub const SLEEP: [&str; 4] = ["spore", "sleeppowder", "hypnosis", "yawn"];
/// Moves that paralyse.
pub const PARALYSIS: [&str; 4] = ["thunderwave", "glare", "nuzzle", "stunspore"];

/// A rule's choice: action, rule name, the rule's own number for the audit.
pub type Pick = Option<(usize, &'static str, f32)>;

/// The style's playbook on one decision: the first rule that applies, if any.
pub fn play(c: &mut Ctx) -> Pick {
    let r = match c.kind {
        Kind::Stall => super::stall::stall(c),
        Kind::Pivot => super::pivot::pivot(c),
        Kind::Sweeper => super::sweeper::sweeper(c),
        Kind::Substitute => super::substitute::substitute(c),
        Kind::Status => super::status::status(c),
        Kind::Screens => super::screens::screens(c),
        Kind::TrickRoom => super::trickroom::trickroom(c),
    };
    r
}

/// A self-boosting status move a sweeper sets up with.
pub fn is_setup(mv: MoveId) -> bool {
    let d = mv.data();
    if SETUP.contains(&d.id) {
        return true;
    }
    lists::is(mv, class::SETUP) && d.boosts.map_or(false, |b| b[0] > 0 || b[2] > 0 || b[4] > 0)
}

/// Stages a setup move adds (Belly Drum: to +6 Attack).
pub(super) fn boosts_of(mv: MoveId, cur: &[i8; 7]) -> [i8; 7] {
    let d = mv.data();
    if d.id == "bellydrum" {
        let mut r = [0; 7];
        r[0] = 6 - cur[0];
        return r;
    }
    d.boosts.unwrap_or([0; 7])
}

/// HP fraction a recovery move gives back now.
pub(super) fn heal_of(c: &Ctx, mv: MoveId) -> f32 {
    let d = mv.data();
    let f = &c.est.field;
    match d.id {
        "synthesis" | "moonlight" | "morningsun" => {
            if f.sun() {
                2.0 / 3.0
            } else if f.weather.is_some() {
                0.25
            } else {
                0.5
            }
        }
        "rest" => 1.0 - c.k.hp,
        "strengthsap" => {
            let t = Fighter::opp(c.b, c.k.foe.slot as usize);
            let me = Fighter::own(c.b, c.k.me.slot as usize, false);
            (t.stats[1] as f32 * stage_ratio(0, t.boosts[0]) / me.max_hp() as f32).min(1.0)
        }
        _ if d.heal.1 > 0 => d.heal.0 as f32 / d.heal.1 as f32,
        _ => 0.0,
    }
}

pub(super) fn recovery(c: &Ctx) -> Option<usize> {
    c.find_by(|o| (lists::is(o.mv, class::RECOVERY) && o.mv.data().id != "wish") || o.mv.data().id == "strengthsap")
}

/// The Pokémon on the field used a status move last turn, or we predict a switch.
pub(super) fn foe_passive(c: &Ctx) -> bool {
    // a Pokémon that has just come in (after a faint or a switch) has shown nothing: not passive
    let last = c.b.side(Side::Opp).last;
    let same = last.mon.is_some() && last.mon == c.b.side(Side::Opp).active.slot;
    matches!(c.k.pred, Pred::Switch(_)) || (same && matches!(foe_last(c.b), Some(Some((_, true)))))
}

/// Their active attacks physically: by its revealed attacks, else by its higher attacking base
/// stat.
pub(super) fn foe_physical(c: &Ctx) -> bool {
    let rev: Vec<&super::look::FoeMove> = c.k.foes.iter().filter(|f| f.revealed).collect();
    if !rev.is_empty() {
        return rev.iter().filter(|f| f.physical).count() * 2 >= rev.len();
    }
    let f = Fighter::opp(c.b, c.k.foe.slot as usize);
    let bs = f.form.data().base_stats;
    bs[1] >= bs[3]
}

pub(super) fn foe_item(c: &Ctx) -> Option<&'static str> {
    match c.b.mon(c.k.foe).item {
        ItemState::Held(i) => Some(i.id()),
        _ => None,
    }
}
pub(super) fn foe_ability(c: &Ctx) -> Option<&'static str> {
    c.b.mon(c.k.foe).ability.map(|a| a.id())
}
pub(super) fn own_item(c: &Ctx) -> Option<&'static str> {
    match c.b.mon(c.k.me).item {
        ItemState::Held(i) => Some(i.id()),
        _ => None,
    }
}
pub(super) fn foe_setup_threat(c: &Ctx) -> bool {
    c.k.foe_status.iter().any(|&m| is_setup(m)) || c.b.side(Side::Opp).active.boosts[..5].iter().any(|&x| x > 0)
}
pub(super) fn foe_status(c: &Ctx) -> Status {
    c.b.mon(c.k.foe).status
}
pub(super) fn streak(c: &Ctx) -> u8 {
    c.b.track.sides[0].stall_streak
}
pub(super) fn protect(c: &Ctx) -> Option<usize> {
    c.find_by(|o| is_protect(o.mv))
}
pub(super) fn ok_pivot(c: &Ctx) -> bool {
    c.k.entries.iter().any(|e| e.hazard < 0.25)
}
pub(super) fn id_of(c: &Ctx, i: usize) -> &'static str {
    c.k.opts[i].mv.data().id
}

/// What a style adds to a replacement's matchup score (each style's `entry_bonus`).
pub fn entry_bonus(kind: Kind, b: &Battle, est: &mut Estimator, foe: Who, slot: u8) -> f32 {
    hook!(kind, entry_bonus(b, est, foe, slot))
}

/// The best KO chance of their likely moves on our member `x` from its current HP.
pub(super) fn their_ko(b: &Battle, est: &mut Estimator, foe: Who, x: Who) -> f32 {
    let mut best = 0.0f32;
    for (m, _) in likely_moves(b, foe) {
        best = best.max(ko_chance(b, est, foe, false, m, x, 1.0, None));
    }
    best
}

/// Our member's set has a move passing `f`.
pub(super) fn set_has(b: &Battle, slot: u8, f: impl Fn(MoveId) -> bool) -> bool {
    b.sets[slot as usize].moves.iter().flatten().any(|&m| f(m))
}

/// One of our screens has two or more turns left.
pub(super) fn screens_on(b: &Battle) -> bool {
    ["reflect", "lightscreen", "auroraveil"].iter().any(|id| turns_left(b, Side::Own, id, 5).map_or(false, |t| t >= 2))
}

/// Their revealed phaze, Haze or Unaware: no setup without the KO.
pub(super) fn anti_setup(c: &Ctx) -> bool {
    let b = c.b;
    b.mon(c.k.foe).moves.iter().flatten().any(|m| PHAZES.contains(&m.data().id) || HAZES.contains(&m.data().id)) || foe_ability(c) == Some("unaware")
}

/// Sub-up conditions of the substitute playbook's rule 1 (with rule 5).
pub(super) fn sub_ok(c: &Ctx) -> bool {
    let k = c.k;
    let breaker = foe_ability(c) == Some("infiltrator") || k.foes.iter().any(|f| f.revealed && (f.mv.data().has_flag(flag::SOUND) || (f.mv.data().multihit.1 > 1 && f.exp >= 0.25)));
    !breaker && k.hp > 0.25 && (k.t < 0.25 || (k.first >= 1.0 && foe_passive(c)))
}

/// A move the style's rules say not to use now, for tower's fallback choice (each style's
/// `denied`).
pub fn denied(c: &mut Ctx, a: usize) -> bool {
    let Some(i) = c.k.opts.iter().position(|o| o.a == a) else { return false };
    hook!(c.kind, denied(c, i))
}

/// The shared setup restriction (sweeper 1, 5): Shell Smash or Belly Drum below full HP, a revealed
/// phaze, Haze or Unaware, or their KO chance after the boost 0.25 or more.
pub(super) fn setup_denied(c: &mut Ctx, i: usize) -> bool {
    let o = c.k.opts[i];
    if matches!(o.mv.data().id, "shellsmash" | "bellydrum") && c.k.hp < 0.999 {
        return true;
    }
    anti_setup(c) || super::sweeper::ko_after_setup(c, i) >= POSSIBLE
}
