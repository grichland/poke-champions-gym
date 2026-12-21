//! Set coherence: warnings for a set whose nature, stat points or item contradict its moves (a
//! Modest Bellibolt with no Sp. Atk points on a bulky spread, Attack points on a Foul Play set, a
//! Choice Scarf with Stealth Rock). They are warnings of the team check (`Ruleset::check_team`,
//! kinds starting with "warning"): the team is still accepted. Pools read from battles guess
//! natures and stat points, and lookahead draws opposing builds from them, so such sets are worth
//! finding; tools/pools/check_export.py reports them for a pool file. tools/data/check_team.py has
//! the same rules (its tests compare the two checkers kind by kind).
//!
//! Which stat a damaging move uses: Physical moves Attack, Special moves Sp. Atk (Psyshock and the
//! like hit Defence but still use Sp. Atk), Body Press Defence; Photon Geyser and Shell Side Arm
//! the higher attacking stat (either counts as used; neither is in the Reg M-D tables). Foul Play
//! (the target's Attack), fixed and counter damage (Seismic Toss, Night Shade, Super Fang,
//! Endeavor, Final Gambit, Counter, Mirror Coat, Metal Burst, Comeuppance, ...) and OHKO moves use
//! none of the set's stats.
//!
//! Rules, each its own kind (the message starts with the species id):
//!   K_RAISES_UNUSED     the nature raises Attack or Sp. Atk and no damaging move uses it
//!   K_RAISES_NO_POINTS  the nature raises an attacking stat that has 0 points while the other attacking stat
//!                       has 16 or more, or while HP + Def + Sp. Def hold 60 or more (a bulky spread that a
//!                       defensive nature would serve); not when a setup move raises that stat, and not for a
//!                       Speed-lowering nature with 0 Speed points (Trick Room: Brave, Quiet)
//!   K_LOWERS_ONLY       every damaging move uses one stat (Attack, Sp. Atk, or Defence for Body Press) and the
//!                       nature lowers it; only judged when one of those moves has 60 or more base power (or a
//!                       variable one): a support set's one weak attack (Infestation, Icy Wind, Quick Attack)
//!                       does not decide its nature
//!   K_POINTS_UNUSED     16 or more points in Attack or Sp. Atk and no damaging move uses it
//!   K_NO_INVESTMENT     damaging moves whose stats (Attack, Sp. Atk, Defence for Body Press) all have fewer
//!                       than 16 points, no nature raising them and no setup move raising them, and fewer than
//!                       32 points in HP + Def + Sp. Def: the points went nowhere useful (a broken spread)
//!   K_CHOICE_STATUS     Choice Band / Specs / Scarf with a status move, except Trick and Switcheroo (the item
//!                       goes away), Healing Wish, Lunar Dance, Memento and Parting Shot (the user leaves) and
//!                       Transform (a Choice Scarf Ditto)
//!   K_VEST_STATUS       Assault Vest with a status move (it cannot be selected)
//! The move rules (K_RAISES_UNUSED, K_LOWERS_ONLY, K_POINTS_UNUSED, K_NO_INVESTMENT) judge only sets with the
//! ruleset's full move count, every move known: a further move could use the stat. Point rules need `evs`.
//!
//! Deliberately not flagged:
//!   - Speed: a Brave / Quiet / Relaxed / Sassy nature with 0 Speed points (Trick Room) and any Speed spread;
//!   - support sets (Leftovers, recovery, status moves) with a defensive nature and no attacking points
//!     (a Calm Bellibolt with Parabolic Charge, a Bold Rotom-Wash with Volt Switch), and a nature lowering the
//!     stat of weak attacks only (a Careful Toxapex with Infestation); the nature raising a stat no move uses,
//!     or points in one, are still flagged;
//!   - a points total under 66 on its own (repair_spreads.py's H4 judges under 60; K_NO_INVESTMENT catches a
//!     spread whose points went nowhere);
//!   - mixed attackers whose nature lowers the stat of their minority moves (a Modest set with Sucker Punch):
//!     tools/pools/repair_spreads.py's H5 judges those for a 3+ / 1 split, this check does not;
//!   - attacking points under 16, and points in a stat a move uses however few;
//!   - Ditto (Transform or Imposter): its stats are copied, its nature and points do not matter;
//!   - points over 32 in a stat or over 66 in all: errors of the team check already ("stat points ...").

use cg_engine::sim::data::{to_id, Category, FixedDamage, MoveId, Ohko, Stat, Target, NATURES};

/// Warning kind: see `K_RAISES_UNUSED` in the module documentation.
pub const K_RAISES_UNUSED: &str = "warning: nature raises an attacking stat no move uses";
/// Warning kind: see `K_RAISES_NO_POINTS` in the module documentation.
pub const K_RAISES_NO_POINTS: &str = "warning: nature raises an attacking stat with no points";
/// Warning kind: see `K_LOWERS_ONLY` in the module documentation.
pub const K_LOWERS_ONLY: &str = "warning: nature lowers the only attacking stat";
/// Warning kind: see `K_POINTS_UNUSED` in the module documentation.
pub const K_POINTS_UNUSED: &str = "warning: points in an attacking stat no move uses";
/// Warning kind: see `K_NO_INVESTMENT` in the module documentation.
pub const K_NO_INVESTMENT: &str = "warning: attacks with no investment";
/// Warning kind: see `K_CHOICE_STATUS` in the module documentation.
pub const K_CHOICE_STATUS: &str = "warning: Choice item with status moves";
/// Warning kind: see `K_VEST_STATUS` in the module documentation.
pub const K_VEST_STATUS: &str = "warning: Assault Vest with status moves";
/// Every coherence kind, in the order a set's warnings come.
pub const KINDS: [&str; 7] = [K_CHOICE_STATUS, K_VEST_STATUS, K_RAISES_UNUSED, K_RAISES_NO_POINTS, K_LOWERS_ONLY, K_POINTS_UNUSED, K_NO_INVESTMENT];

/// Points that count as investing in a stat.
pub const INVESTED: f64 = 16.0;
/// HP + Def + Sp. Def points of a bulky spread (K_RAISES_NO_POINTS).
pub const BULKY: f64 = 60.0;
/// HP + Def + Sp. Def points below which a set has no defensive investment (K_NO_INVESTMENT).
pub const NO_BULK: f64 = 32.0;
/// Base power from which an attack decides the nature (K_LOWERS_ONLY); 0 is a variable power.
pub const REAL_ATTACK_BP: u16 = 60;

/// Damaging moves that use none of the user's stats (beyond what the move tables mark: Foul Play's
/// target Attack, fixed damage, OHKO).
pub const NO_OWN_STAT: [&str; 17] = [
    "foulplay", "seismictoss", "nightshade", "superfang", "ruination", "endeavor", "finalgambit", "counter", "mirrorcoat", "metalburst", "comeuppance",
    "naturesmadness", "psywave", "bide", "guardianofalola", "dragonrage", "sonicboom",
];
/// Damaging moves that use the higher of Attack and Sp. Atk.
pub const EITHER_STAT: [&str; 3] = ["photongeyser", "shellsidearm", "lightthatburnsthesky"];
/// Setup moves whose boosts the move tables do not hold (custom handlers), with the stats they
/// raise.
pub const SETUP_EXTRA: [(&str, &[Use]); 4] = [("bellydrum", &[Use::Atk]), ("filletaway", &[Use::Atk, Use::Spa]), ("curse", &[Use::Atk, Use::Def]), ("stockpile", &[Use::Def])];
/// The Choice items (ids).
pub const CHOICE_ITEMS: [&str; 3] = ["choiceband", "choicespecs", "choicescarf"];
/// Status moves a Choice-locked set still means to use.
pub const CHOICE_OK: [&str; 7] = ["trick", "switcheroo", "healingwish", "lunardance", "memento", "partingshot", "transform"];

/// The stat a damaging move uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    /// Attack
    Atk,
    /// Special Attack
    Spa,
    /// Body Press
    Def,
}

impl Use {
    /// Index in a set's `evs` (hp, atk, def, spa, spd, spe).
    fn ev(self) -> usize {
        match self {
            Use::Atk => 1,
            Use::Def => 2,
            Use::Spa => 3,
        }
    }
    /// Index in a move's boosts (atk, def, spa, ...).
    fn boost(self) -> usize {
        match self {
            Use::Atk => 0,
            Use::Def => 1,
            Use::Spa => 2,
        }
    }
    fn stat(self) -> Stat {
        match self {
            Use::Atk => Stat::Atk,
            Use::Def => Stat::Def,
            Use::Spa => Stat::Spa,
        }
    }
    fn name(self) -> &'static str {
        ["atk", "def", "spa"][self.boost()]
    }
}

/// What a move counts as: None for status moves and damaging moves using no own stat; `Some(None)`
/// for a move using the higher attacking stat.
fn uses(m: MoveId) -> Option<Option<Use>> {
    let d = m.data();
    let id = m.id();
    if d.category == Category::Status || NO_OWN_STAT.contains(&id) || d.damage != FixedDamage::None || d.ohko != Ohko::No || d.offensive_pokemon_target {
        return None;
    }
    if EITHER_STAT.contains(&id) {
        return Some(None);
    }
    Some(Some(match (d.override_offensive_stat, d.category) {
        (Some(Stat::Def), _) => Use::Def,
        (_, Category::Physical) => Use::Atk,
        _ => Use::Spa,
    }))
}

/// Whether a move raises the user's stat `u` (a self-targeted status move's boosts, a move's sure
/// self boost, or one of `SETUP_EXTRA`).
fn sets_up(m: MoveId, u: Use) -> bool {
    let d = m.data();
    let own = d.category == Category::Status && d.target == Target::Self_;
    let up = |b: Option<[i8; 7]>| b.is_some_and(|b| b[u.boost()] > 0);
    (own && up(d.boosts)) || up(d.self_boost) || SETUP_EXTRA.iter().any(|(id, v)| *id == m.id() && v.contains(&u))
}

/// The coherence warnings of one set, as (kind, message). `moves` are move ids as written (unknown
/// ones skipped, and they make the set incomplete); `nature` an index in `NATURES`; `evs` the stat
/// points (hp, atk, def, spa, spd, spe) when the set states them; `max_moves` the ruleset's move
/// count.
pub fn set_warnings(species: &str, item: &str, ability: &str, moves: &[String], nature: Option<u8>, evs: Option<[f64; 6]>, max_moves: usize) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    let known: Vec<MoveId> = moves.iter().filter_map(|m| MoveId::from_id(m).filter(|x| !x.is_none())).collect();
    let item = to_id(item);
    let list = |v: &[MoveId]| v.iter().map(|m| m.id()).collect::<Vec<_>>().join(",");
    let status: Vec<MoveId> = known.iter().copied().filter(|m| m.data().category == Category::Status).collect();
    if CHOICE_ITEMS.contains(&item.as_str()) {
        let bad: Vec<MoveId> = status.iter().copied().filter(|m| !CHOICE_OK.contains(&m.id())).collect();
        if !bad.is_empty() {
            out.push((K_CHOICE_STATUS, format!("{} {}: {}", species, item, list(&bad))));
        }
    }
    if item == "assaultvest" && !status.is_empty() {
        out.push((K_VEST_STATUS, format!("{} {}: {}", species, item, list(&status))));
    }
    if known.iter().any(|m| m.id() == "transform") || to_id(ability) == "imposter" {
        return out;
    }
    let complete = moves.len() >= max_moves && known.len() == moves.len();
    let used: Vec<Option<Use>> = known.iter().filter_map(|&m| uses(m)).collect();
    let either = used.contains(&None);
    let uses_stat = |u: Use| either || used.contains(&Some(u));
    let setup = |u: Use| known.iter().any(|&m| sets_up(m, u));
    let ev = evs.unwrap_or([0.0; 6]);
    let bulk = ev[0] + ev[2] + ev[4];
    let nat = nature.and_then(|n| NATURES.get(n as usize));
    let plus = nat.and_then(|n| [Use::Atk, Use::Spa].into_iter().find(|u| n.plus == Some(u.stat())));
    if let (Some(n), Some(x)) = (nat, plus) {
        let other = if x == Use::Atk { Use::Spa } else { Use::Atk };
        let trick_room = n.minus == Some(Stat::Spe) && ev[5] == 0.0;
        if complete && !uses_stat(x) {
            let cat = if x == Use::Atk { "physical" } else { "special" };
            out.push((K_RAISES_UNUSED, format!("{} {}: no {} move ({})", species, n.name, cat, list(&known))));
        } else if evs.is_some() && ev[x.ev()] == 0.0 && (ev[other.ev()] >= INVESTED || bulk >= BULKY) && !trick_room && !setup(x) {
            out.push((K_RAISES_NO_POINTS, format!("{} {}: {}=0, {}={}, hp+def+spd={}", species, n.name, x.name(), other.name(), ev[other.ev()], bulk)));
        }
    }
    if let (Some(n), true) = (nat, complete) {
        let only: Vec<Use> = [Use::Atk, Use::Spa, Use::Def].into_iter().filter(|u| used.contains(&Some(*u))).collect();
        let real = known.iter().any(|&m| uses(m).flatten().is_some() && (m.data().base_power == 0 || m.data().base_power >= REAL_ATTACK_BP));
        if !either && only.len() == 1 && n.minus == Some(only[0].stat()) && real {
            out.push((K_LOWERS_ONLY, format!("{} {}: lowers {} ({})", species, n.name, only[0].name(), list(&known))));
        }
    }
    if evs.is_some() && complete {
        for x in [Use::Atk, Use::Spa] {
            if ev[x.ev()] >= INVESTED && !uses_stat(x) {
                out.push((K_POINTS_UNUSED, format!("{} {}={}: no move uses it ({})", species, x.name(), ev[x.ev()], list(&known))));
            }
        }
    }
    if evs.is_some() && complete && !used.is_empty() {
        let stats: Vec<Use> = if used.iter().any(|u| u.is_some()) {
            [Use::Atk, Use::Spa, Use::Def].into_iter().filter(|u| used.contains(&Some(*u))).collect()
        } else {
            vec![Use::Atk, Use::Spa]
        };
        let idle = |u: Use| ev[u.ev()] < INVESTED && !nat.is_some_and(|n| n.plus == Some(u.stat())) && !setup(u);
        if stats.iter().all(|&u| idle(u)) && bulk < NO_BULK {
            let pts: Vec<String> = stats.iter().map(|u| format!("{}={}", u.name(), ev[u.ev()])).collect();
            let nn = nat.map_or("no nature", |n| n.name);
            out.push((K_NO_INVESTMENT, format!("{} {}: {}, hp+def+spd={}", species, nn, pts.join(" "), bulk)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use cg_engine::sim::data::nature_from_id;

    /// The kinds for a set: moves by name, a nature, points as (hp, atk, def, spa, spd, spe).
    fn kinds(item: &str, ability: &str, moves: &[&str], nature: &str, evs: [f64; 6]) -> Vec<&'static str> {
        let m: Vec<String> = moves.iter().map(|x| to_id(x)).collect();
        set_warnings("x", item, ability, &m, nature_from_id(&to_id(nature)), Some(evs), 4).into_iter().map(|w| w.0).collect()
    }
    const NONE: [&str; 0] = [];

    #[test]
    fn nature_raises_an_unused_stat() {
        let moves = ["Expanding Force", "Trick Room", "Yawn", "Psychic Terrain"];
        assert_eq!(kinds("Leftovers", "", &moves, "Quiet", [32.0, 0.0, 32.0, 2.0, 0.0, 0.0]), NONE);
        assert_eq!(kinds("Leftovers", "", &moves, "Brave", [32.0, 0.0, 32.0, 2.0, 0.0, 0.0]), [K_RAISES_UNUSED]);
        // Body Press uses Defence: an Attack nature is unused, a Defence one is the point
        let press = ["Body Press", "Iron Defense", "Roost", "Stealth Rock"];
        assert_eq!(kinds("Leftovers", "", &press, "Bold", [32.0, 0.0, 32.0, 0.0, 2.0, 0.0]), NONE);
        assert_eq!(kinds("Leftovers", "", &press, "Adamant", [32.0, 0.0, 32.0, 0.0, 2.0, 0.0]), [K_RAISES_UNUSED]);
        // a set of fewer moves is not judged by its moves
        assert_eq!(kinds("Leftovers", "", &moves[..3], "Brave", [32.0, 0.0, 32.0, 2.0, 0.0, 0.0]), NONE);
    }

    #[test]
    fn nature_raises_a_stat_with_no_points() {
        let moves = ["Sucker Punch", "Volt Switch", "Parabolic Charge", "Soak"];
        // a Bellibolt seen on the ladder: Modest, 0 Sp. Atk, all points in HP and Sp. Def
        assert_eq!(kinds("Leftovers", "", &moves, "Modest", [32.0, 0.0, 2.0, 0.0, 32.0, 0.0]), [K_RAISES_NO_POINTS]);
        assert_eq!(kinds("Leftovers", "", &moves, "Modest", [32.0, 0.0, 2.0, 32.0, 0.0, 0.0]), NONE);
        assert_eq!(kinds("Leftovers", "", &moves, "Calm", [32.0, 0.0, 2.0, 0.0, 32.0, 0.0]), NONE);
        // Attack invested under a Modest nature
        let mixed = ["Close Combat", "Flamethrower", "U-turn", "Knock Off"];
        assert_eq!(kinds("Life Orb", "", &mixed, "Modest", [2.0, 32.0, 0.0, 0.0, 0.0, 32.0]), [K_RAISES_NO_POINTS]);
        assert_eq!(kinds("Life Orb", "", &mixed, "Naive", [2.0, 32.0, 0.0, 0.0, 0.0, 32.0]), NONE);
        // Trick Room: Quiet with 0 Speed and a bulky spread; a setup move raising the stat
        let tr = ["Trick Room", "Psychic", "Shadow Ball", "Protect"];
        assert_eq!(kinds("Leftovers", "", &tr, "Quiet", [32.0, 0.0, 32.0, 0.0, 2.0, 0.0]), NONE);
        assert_eq!(kinds("Leftovers", "", &tr, "Quiet", [32.0, 0.0, 30.0, 0.0, 2.0, 2.0]), [K_RAISES_NO_POINTS]);
        let qd = ["Quiver Dance", "Fiery Dance", "Bug Buzz", "Morning Sun"];
        assert_eq!(kinds("Leftovers", "", &qd, "Modest", [32.0, 0.0, 32.0, 0.0, 0.0, 2.0]), NONE);
    }

    #[test]
    fn nature_lowers_the_only_attacking_stat() {
        let moves = ["Rock Slide", "Toxic", "Protect", "Toxic Spikes"];
        assert_eq!(kinds("Leftovers", "", &moves, "Impish", [32.0, 0.0, 32.0, 0.0, 2.0, 0.0]), NONE);
        assert_eq!(kinds("Leftovers", "", &moves, "Bold", [32.0, 0.0, 32.0, 0.0, 2.0, 0.0]), [K_LOWERS_ONLY]);
        // one weak attack does not decide a support set's nature
        let pex = ["Baneful Bunker", "Recover", "Toxic", "Infestation"];
        assert_eq!(kinds("Black Sludge", "", &pex, "Careful", [32.0, 0.0, 2.0, 0.0, 32.0, 0.0]), NONE);
        // Body Press: a nature lowering Defence
        let press = ["Body Press", "Iron Defense", "Roost", "Stealth Rock"];
        assert_eq!(kinds("Leftovers", "", &press, "Lonely", [32.0, 0.0, 32.0, 0.0, 2.0, 0.0]), [K_RAISES_UNUSED, K_LOWERS_ONLY]);
        // Foul Play uses the target's Attack: a nature lowering Attack is right
        let foul = ["Foul Play", "Wish", "Protect", "Toxic"];
        assert_eq!(kinds("Leftovers", "", &foul, "Calm", [32.0, 0.0, 2.0, 0.0, 32.0, 0.0]), NONE);
    }

    #[test]
    fn points_in_an_unused_stat() {
        let foul = ["Foul Play", "Wish", "Protect", "Toxic"];
        assert_eq!(kinds("Leftovers", "", &foul, "Calm", [32.0, 0.0, 2.0, 0.0, 32.0, 0.0]), NONE);
        assert_eq!(kinds("Leftovers", "", &foul, "Calm", [32.0, 32.0, 2.0, 0.0, 0.0, 0.0]), [K_POINTS_UNUSED]);
        let press = ["Body Press", "Iron Defense", "Shed Tail", "Stealth Rock"];
        assert_eq!(kinds("Leftovers", "", &press, "Impish", [32.0, 32.0, 2.0, 0.0, 0.0, 0.0]), [K_POINTS_UNUSED]);
        assert_eq!(kinds("Leftovers", "", &press, "Impish", [32.0, 0.0, 32.0, 0.0, 2.0, 0.0]), NONE);
        // Psyshock is special: Sp. Atk points are used
        let shock = ["Psyshock", "Calm Mind", "Recover", "Shadow Ball"];
        assert_eq!(kinds("Leftovers", "", &shock, "Timid", [2.0, 0.0, 0.0, 32.0, 0.0, 32.0]), NONE);
        assert_eq!(kinds("Leftovers", "", &shock, "Timid", [2.0, 32.0, 0.0, 0.0, 0.0, 32.0]), [K_POINTS_UNUSED]);
        let nocm = ["Psyshock", "Thunderbolt", "Recover", "Shadow Ball"];
        assert_eq!(kinds("Leftovers", "", &nocm, "Timid", [2.0, 32.0, 0.0, 0.0, 0.0, 32.0]), [K_POINTS_UNUSED, K_NO_INVESTMENT]);
    }

    #[test]
    fn attacks_with_no_investment() {
        let moves = ["Brave Bird", "Close Combat", "Final Gambit", "Blaze Kick"];
        assert_eq!(kinds("Choice Scarf", "", &moves, "Jolly", [2.0, 32.0, 0.0, 0.0, 0.0, 32.0]), NONE);
        assert_eq!(kinds("Choice Scarf", "", &moves, "Jolly", [27.0, 7.0, 0.0, 0.0, 0.0, 32.0]), [K_NO_INVESTMENT]);
        assert_eq!(kinds("Choice Scarf", "", &moves, "Adamant", [27.0, 7.0, 0.0, 0.0, 0.0, 32.0]), NONE);
        assert_eq!(kinds("Choice Scarf", "", &moves, "Jolly", [32.0, 0.0, 32.0, 0.0, 0.0, 2.0]), NONE);
        // a setup move
        let dd = ["Dragon Dance", "Waterfall", "Earthquake", "Protect"];
        assert_eq!(kinds("Leftovers", "", &dd, "Jolly", [27.0, 7.0, 0.0, 0.0, 0.0, 32.0]), NONE);
    }

    #[test]
    fn choice_and_assault_vest_with_status_moves() {
        let moves = ["Earthquake", "Dragon Claw", "Stealth Rock", "Stone Edge"];
        let ev = [2.0, 32.0, 0.0, 0.0, 0.0, 32.0];
        assert_eq!(kinds("Choice Scarf", "", &moves, "Jolly", ev), [K_CHOICE_STATUS]);
        assert_eq!(kinds("Life Orb", "", &moves, "Jolly", ev), NONE);
        let trick = ["Earthquake", "Dragon Claw", "Trick", "Stone Edge"];
        assert_eq!(kinds("Choice Scarf", "", &trick, "Jolly", ev), NONE);
        assert_eq!(kinds("Choice Band", "", &["Transform"], "Jolly", ev), NONE);
        assert_eq!(kinds("Assault Vest", "", &moves, "Jolly", ev), [K_VEST_STATUS]);
        assert_eq!(kinds("Assault Vest", "", &["Earthquake", "Dragon Claw", "Fire Fang", "Stone Edge"], "Jolly", ev), NONE);
        assert_eq!(kinds("Assault Vest", "", &trick, "Jolly", ev), [K_VEST_STATUS]);
        // Ditto: nature and points are not judged
        assert_eq!(kinds("Choice Scarf", "Imposter", &["Transform"], "Adamant", [32.0, 0.0, 32.0, 2.0, 0.0, 0.0]), NONE);
    }
}
